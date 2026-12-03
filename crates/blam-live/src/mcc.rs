//! The Master Chief Collection's Halo 3, read so a view of a converted map
//! can be matched against the original. The one write is `teleport`, which
//! moves the local player's biped to a point to compare from.
//!
//! MCC loads each game as a module of `MCC-Win64-Shipping.exe`; Halo 3 is
//! `halo3.dll`. Like our simulation it keeps its per-game tables in Blam
//! data arrays reached through the module's static TLS block, so they are
//! found the same way (`crate::gamestate`), by name, with no signature. Two
//! threads hold a populated block: the simulation's (it alone has `actor`)
//! and the renderer's copy. Measured 2026-12-03 on Sandbox, Steam MCC:
//!
//! | what | layout |
//! |---|---|
//! | data array header | name char[32], maximum i32 +0x20, element size i32 +0x24, `d@t@` +0x2C, first unallocated i32 +0x3C, count i32 +0x40, elements u64 +0x48 |
//! | `object` element (0x18) | salt u16 +0x00, type u8 +0x03 (0 biped), object u64 +0x10 |
//! | `players` element (0x2F8) | salt u16 +0x00, unit handle u32 +0x28, name UTF-16 +0x58 |
//! | object | origin +0x50, facing +0x5C, up +0x68 |
//! | unit | facing +0x194, aiming +0x1A0, looking +0x1AC |
//!
//! The first-person camera stands `EYE_HEIGHT` above the biped's origin
//! (0.62 measured against MCC's own camera, standing); a crouch lowers it.

use crate::gamestate::TlsDirectory;
use crate::tagtable::Memory;
use crate::{Error, Process, Result};

pub const MCC_EXE: &str = "MCC-Win64-Shipping.exe";
pub const HALO3_DLL: &str = "halo3.dll";
/// World units from a standing biped's origin to its camera.
pub const EYE_HEIGHT: f32 = 0.62;

const MAGIC: &[u8; 4] = b"@t@d";
const HEADER_MAGIC: u64 = 0x2C;

/// What the local player sees, in Halo world units and axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The camera: the biped's origin raised by `EYE_HEIGHT`.
    pub eye: [f32; 3],
    /// Unit vector the player looks along.
    pub look: [f32; 3],
    /// The biped's origin.
    pub origin: [f32; 3],
}

/// Attach to the running MCC.
pub fn attach() -> Result<Process> {
    Process::attach_exe(MCC_EXE)
}

fn layout(detail: String) -> Error {
    Error::Layout { what: "MCC Halo 3 game state", detail }
}

/// One named data array in a TLS block.
struct Array {
    name: String,
    elements: u64,
    size: u64,
    first_unallocated: u64,
}

fn read_array(m: &impl Memory, at: u64) -> Option<Array> {
    let h = m.read(at, 0x50).ok()?;
    if &h[HEADER_MAGIC as usize..HEADER_MAGIC as usize + 4] != MAGIC {
        return None;
    }
    let end = h[..0x20].iter().position(|&c| c == 0)?;
    let i32_at = |o: usize| i32::from_le_bytes(h[o..o + 4].try_into().unwrap());
    let size = i32_at(0x24);
    let first = i32_at(0x3C);
    if !(1..=0x10_0000).contains(&size) || !(0..=0x1_0000).contains(&first) {
        return None;
    }
    Some(Array {
        name: String::from_utf8_lossy(&h[..end]).into_owned(),
        elements: u64::from_le_bytes(h[0x48..0x50].try_into().unwrap()),
        size: size as u64,
        first_unallocated: first as u64,
    })
}

/// The simulation thread's arrays: the block that has `actor` and `object`.
fn simulation_arrays(p: &Process) -> Result<Vec<Array>> {
    let module = p.module_info(HALO3_DLL).map_err(|_| layout(format!("{HALO3_DLL} is not loaded: start a Halo 3 game in MCC")))?;
    let tls = TlsDirectory::read(p, module.base)?;
    let index = p.u32(tls.index_address)?;
    for t in p.threads()? {
        let Ok(slots) = p.u64(t.teb + 0x58) else { continue };
        if slots == 0 {
            continue;
        }
        let Ok(block) = p.u64(slots + 8 * u64::from(index)) else { continue };
        if block == 0 {
            continue;
        }
        let Ok(bytes) = p.read(block, tls.block_size as usize) else { continue };
        let arrays: Vec<Array> = bytes
            .chunks_exact(8)
            .map(|w| u64::from_le_bytes(w.try_into().unwrap()))
            .filter(|&ptr| ptr > 0x10000 && ptr < 0x7fff_ffff_ffff)
            .filter_map(|ptr| read_array(p, ptr))
            .collect();
        if ["actor", "object", "players"].iter().all(|n| arrays.iter().any(|a| a.name == *n)) {
            return Ok(arrays);
        }
    }
    Err(layout("no thread's TLS block holds the actor, object and players arrays: is a game (not the menu) running?".into()))
}

fn vec3(b: &[u8], o: usize) -> [f32; 3] {
    std::array::from_fn(|k| f32::from_le_bytes(b[o + 4 * k..o + 4 * k + 4].try_into().unwrap()))
}

/// The first local player's biped: its object's address.
pub fn player_object(p: &Process) -> Result<u64> {
    let arrays = simulation_arrays(p)?;
    let find = |name: &str| arrays.iter().find(|a| a.name == name).ok_or_else(|| layout(format!("no `{name}` array")));
    let (players, objects) = (find("players")?, find("object")?);
    let unit = (0..players.first_unallocated)
        .filter_map(|i| p.read(players.elements + i * players.size, 0x30).ok())
        .find(|e| u16::from_le_bytes([e[0], e[1]]) != 0)
        .map(|e| u32::from_le_bytes(e[0x28..0x2C].try_into().unwrap()))
        .ok_or_else(|| layout("no player is in the game".into()))?;
    if unit == u32::MAX {
        return Err(layout("the player has no unit (dead or not yet spawned)".into()));
    }
    let index = u64::from(unit & 0xFFFF);
    let element = p.read(objects.elements + index * objects.size, objects.size as usize)?;
    if u16::from_le_bytes([element[0], element[1]]) != (unit >> 16) as u16 {
        return Err(layout(format!("object {index} does not carry the player's unit handle {unit:#x}")));
    }
    Ok(u64::from_le_bytes(element[0x10..0x18].try_into().unwrap()))
}

/// Move the local player's biped so its camera stands at `eye`.
pub fn teleport(p: &Process, eye: [f32; 3]) -> Result<()> {
    let object = player_object(p)?;
    let origin = [eye[0], eye[1], eye[2] - EYE_HEIGHT];
    let bytes: Vec<u8> = origin.iter().flat_map(|v| v.to_le_bytes()).collect();
    p.write(object + 0x50, &bytes)
}

/// The first local player's view.
pub fn pose(p: &Process) -> Result<Pose> {
    let arrays = simulation_arrays(p)?;
    let find = |name: &str| arrays.iter().find(|a| a.name == name).ok_or_else(|| layout(format!("no `{name}` array")));
    let (players, objects) = (find("players")?, find("object")?);
    let unit = (0..players.first_unallocated)
        .filter_map(|i| p.read(players.elements + i * players.size, 0x30).ok())
        .find(|e| u16::from_le_bytes([e[0], e[1]]) != 0)
        .map(|e| u32::from_le_bytes(e[0x28..0x2C].try_into().unwrap()))
        .ok_or_else(|| layout("no player is in the game".into()))?;
    if unit == u32::MAX {
        return Err(layout("the player has no unit (dead or not yet spawned)".into()));
    }
    let index = u64::from(unit & 0xFFFF);
    let element = p.read(objects.elements + index * objects.size, objects.size as usize)?;
    if u16::from_le_bytes([element[0], element[1]]) != (unit >> 16) as u16 {
        return Err(layout(format!("object {index} does not carry the player's unit handle {unit:#x}")));
    }
    let object = u64::from_le_bytes(element[0x10..0x18].try_into().unwrap());
    let o = p.read(object, 0x1C0)?;
    let origin = vec3(&o, 0x50);
    let look = vec3(&o, 0x1AC);
    let len = (look[0] * look[0] + look[1] * look[1] + look[2] * look[2]).sqrt();
    if !(0.9..1.1).contains(&len) {
        return Err(layout(format!("the unit's looking vector {look:?} is not a unit vector")));
    }
    Ok(Pose { eye: [origin[0], origin[1], origin[2] + EYE_HEIGHT], look, origin })
}
