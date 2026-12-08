//! The Master Chief Collection's Halo 3 and Halo 4, read so a view of a
//! converted map can be matched against the original. The writes are
//! `teleport` (moves the local player's biped), `face` / `tilt` (turns its
//! view), and `hold_camera` / `move_held` / `release_camera` (places and flies
//! a detached static camera with no HUD or first-person weapon).
//!
//! MCC loads each game as a module of `MCC-Win64-Shipping.exe`; Halo 3 is
//! `halo3.dll` and Halo 4 is `halo4.dll`. Both keep their per-game tables in
//! Blam data arrays reached through the module's static TLS block, found by
//! array name (`actor`, `object`, `players`) without signatures.

use crate::gamestate::TlsDirectory;
use crate::tagtable::Memory;
use crate::{Error, Process, Result};

pub const MCC_EXE: &str = "MCC-Win64-Shipping.exe";
pub const HALO3_DLL: &str = "halo3.dll";
pub const HALO4_DLL: &str = "halo4.dll";
/// World units from a standing biped's origin to its camera (Halo 3).
pub const EYE_HEIGHT: f32 = 0.62;
/// World units from a standing biped's origin to its camera (Halo 4).
pub const HALO4_EYE_HEIGHT: f32 = 0.579;

const MAGIC: &[u8; 4] = b"@t@d";
const H3_HEADER_MAGIC: usize = 0x2C;
const H4_HEADER_MAGIC: usize = 0x28;

// Halo 4 offsets & RVAs (measured live on Halo 4 MCC Ragnarok):
const H4_BIPED_ORIGIN: u64 = 0x64;
const H4_UNIT_LOOK: usize = 0x4E0;
const H4_PLAYER_UNIT_HANDLE: usize = 0x2C;
const H4_TLS_PLAYER_CONTROL: u64 = 0x0B0;
const H4_PLAYER_CONTROL_UNIT: u64 = 0x120;
const H4_PLAYER_CONTROL_YAW: u64 = 0x138;
const H4_TLS_DIRECTORS: u64 = 0x150;
const H4_DIRECTOR_SLOT_OFFSET: u64 = 0x740;
const H4_TLS_CAMERA_SCRIPTED: u64 = 0x568;
const H4_TLS_OBSERVER: u64 = 0x680;
const H4_OBSERVER_EYE: usize = 0x15C;
const H4_GAME_DIRECTOR_VTABLE: u64 = 0xD2_92C0;
const H4_FIRST_PERSON_CAMERA_VTABLE: u64 = 0xCF_77F8;
const H4_STATIC_CAMERA_VTABLE: u64 = 0xD4_F198;
const H4_HUD_GLOBALS_PTR: u64 = 0x496_9D28;
const H4_HUD_SHOWN_MASK: u64 = 0x2A38;
const H4_FOV_SETTING: u64 = 0x496_9640;
const H4_RENDER_FOV_SCALE: f32 = 0.785;

/// Which MCC title module is loaded in the attached process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MccGame {
    Halo3,
    Halo4,
}

impl MccGame {
    /// Short lowercase identifier for JSON output (`"halo3"` / `"halo4"`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Halo3 => "halo3",
            Self::Halo4 => "halo4",
        }
    }

    /// Simulation DLL filename loaded inside MCC.
    pub fn dll(self) -> &'static str {
        match self {
            Self::Halo3 => HALO3_DLL,
            Self::Halo4 => HALO4_DLL,
        }
    }

    /// Standing eye height above the biped origin (Halo world units).
    pub fn eye_height(self) -> f32 {
        match self {
            Self::Halo3 => EYE_HEIGHT,
            Self::Halo4 => HALO4_EYE_HEIGHT,
        }
    }

    /// Byte offset of world-space origin `[f32; 3]` on a live biped object.
    pub fn biped_origin_offset(self) -> u64 {
        match self {
            Self::Halo3 => 0x50,
            Self::Halo4 => H4_BIPED_ORIGIN,
        }
    }

    /// Ratio of rendered 4:3 vertical FOV to MCC's setting-derived 4:3 vertical angle.
    pub fn render_fov_scale(self) -> f32 {
        match self {
            Self::Halo3 => RENDER_FOV_SCALE,
            Self::Halo4 => H4_RENDER_FOV_SCALE,
        }
    }
}

/// Detect which supported MCC engine (`halo3.dll` or `halo4.dll`) is loaded.
pub fn detect_game(p: &Process) -> Result<MccGame> {
    if p.module_info(HALO3_DLL).is_ok() {
        return Ok(MccGame::Halo3);
    }
    if p.module_info(HALO4_DLL).is_ok() {
        return Ok(MccGame::Halo4);
    }
    Err(Error::Layout {
        what: "MCC game state",
        detail: format!("neither {HALO3_DLL} nor {HALO4_DLL} is loaded: start a Halo 3 or Halo 4 match in MCC"),
    })
}

/// What the local player sees, in Halo world units and axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The camera: the biped's origin raised by `eye_height` (or live observer eye).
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
    Error::Layout { what: "MCC game state", detail }
}

/// One named data array in a TLS block.
struct Array {
    name: String,
    elements: u64,
    size: u64,
    first_unallocated: u64,
}

fn read_array(m: &impl Memory, at: u64) -> Option<Array> {
    let h = m.read(at, 0x60).ok()?;
    let i32_at = |o: usize| i32::from_le_bytes(h[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(h[o..o + 8].try_into().unwrap());
    let (size, first, elements) = if &h[H3_HEADER_MAGIC..H3_HEADER_MAGIC + 4] == MAGIC {
        (i32_at(0x24), i32_at(0x3C), u64_at(0x48))
    } else if &h[H4_HEADER_MAGIC..H4_HEADER_MAGIC + 4] == MAGIC {
        (i32_at(0x20), i32_at(0x44), u64_at(0x50))
    } else {
        return None;
    };
    let end = h[..0x20].iter().position(|&c| c == 0)?;
    if !(1..=0x10_0000).contains(&size) || !(0..=0x1_0000).contains(&first) {
        return None;
    }
    Some(Array {
        name: String::from_utf8_lossy(&h[..end]).into_owned(),
        elements,
        size: size as u64,
        first_unallocated: first as u64,
    })
}

/// The simulation thread's detected game, module base, TLS block address, and arrays.
fn simulation_block(p: &Process) -> Result<(MccGame, u64, u64, Vec<Array>)> {
    let game = detect_game(p)?;
    let module = p.module_info(game.dll())?;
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
            return Ok((game, module.base, block, arrays));
        }
    }
    Err(layout("no thread's TLS block holds the actor, object and players arrays: is a game (not the menu) running?".into()))
}

/// Where a float near `value` sits in the first 0x4000 bytes behind each
/// pointer of the simulation thread's TLS block: (TLS slot, pointer, address).
pub fn find_f32(p: &Process, value: f32, tol: f32) -> Result<Vec<(usize, u64, u64)>> {
    let game = detect_game(p)?;
    let module = p.module_info(game.dll())?;
    let tls = TlsDirectory::read(p, module.base)?;
    let index = p.u32(tls.index_address)?;
    let mut hits = Vec::new();
    for t in p.threads()? {
        let Ok(slots) = p.u64(t.teb + 0x58) else { continue };
        let Ok(block) = p.u64(slots + 8 * u64::from(index)) else { continue };
        let Ok(bytes) = p.read(block, tls.block_size as usize) else { continue };
        let ptrs: Vec<u64> = bytes.chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap())).collect();
        if !ptrs.iter().any(|&ptr| read_array(p, ptr).is_some_and(|a| a.name == "actor")) {
            continue;
        }
        for (slot, &ptr) in ptrs.iter().enumerate() {
            if !(0x10000..0x7fff_ffff_ffff).contains(&ptr) {
                continue;
            }
            let Ok(b) = p.read(ptr, 0x4000) else { continue };
            for (k, w) in b.chunks_exact(4).enumerate() {
                let v = f32::from_le_bytes(w.try_into().unwrap());
                if (v - value).abs() < tol {
                    hits.push((slot, ptr, ptr + 4 * k as u64));
                }
            }
        }
        break;
    }
    Ok(hits)
}

fn vec3(b: &[u8], o: usize) -> [f32; 3] {
    std::array::from_fn(|k| f32::from_le_bytes(b[o + 4 * k..o + 4 * k + 4].try_into().unwrap()))
}

fn player_unit_handle(p: &Process, game: MccGame, players: &Array) -> Result<u32> {
    let off = match game {
        MccGame::Halo3 => 0x28,
        MccGame::Halo4 => H4_PLAYER_UNIT_HANDLE,
    };
    let unit = (0..players.first_unallocated)
        .filter_map(|i| p.read(players.elements + i * players.size, 0x38).ok())
        .find(|e| u16::from_le_bytes([e[0], e[1]]) != 0)
        .map(|e| u32::from_le_bytes(e[off..off + 4].try_into().unwrap()))
        .ok_or_else(|| layout("no player is in the game".into()))?;
    if unit == u32::MAX {
        return Err(layout("the player has no unit (dead or not yet spawned)".into()));
    }
    Ok(unit)
}

fn player_object_in(p: &Process, game: MccGame, arrays: &[Array]) -> Result<(u32, u64)> {
    let find = |name: &str| arrays.iter().find(|a| a.name == name).ok_or_else(|| layout(format!("no `{name}` array")));
    let (players, objects) = (find("players")?, find("object")?);
    let unit = player_unit_handle(p, game, players)?;
    let index = u64::from(unit & 0xFFFF);
    let element = p.read(objects.elements + index * objects.size, objects.size as usize)?;
    if u16::from_le_bytes([element[0], element[1]]) != (unit >> 16) as u16 {
        return Err(layout(format!("object {index} does not carry the player's unit handle {unit:#x}")));
    }
    Ok((unit, u64::from_le_bytes(element[0x10..0x18].try_into().unwrap())))
}

/// The first local player's biped: its object's address.
pub fn player_object(p: &Process) -> Result<u64> {
    let (game, _, _, arrays) = simulation_block(p)?;
    player_object_in(p, game, &arrays).map(|(_, obj)| obj)
}

/// Move the local player's biped so its camera stands at `eye`.
pub fn teleport(p: &Process, eye: [f32; 3]) -> Result<()> {
    let (game, _, _, arrays) = simulation_block(p)?;
    let (_, object) = player_object_in(p, game, &arrays)?;
    let origin = [eye[0], eye[1], eye[2] - game.eye_height()];
    let bytes: Vec<u8> = origin.iter().flat_map(|v| v.to_le_bytes()).collect();
    p.write(object + game.biped_origin_offset(), &bytes)
}

/// Where the first local player's view heading (radians, from +x towards
/// +y) is kept past Halo 3's `players` array's elements.
const CONTROL_YAW: u64 = 0x32CC;

/// Turn the local player's view to heading `yaw` (radians), level. The
/// heading slot is checked against the view first, so a build with another
/// layout is refused rather than written into.
pub fn face(p: &Process, yaw: f32) -> Result<()> {
    let at = control_slot(p)?;
    let held = f32::from_le_bytes(p.read(at, 4)?.try_into().unwrap());
    let look = pose(p)?.look;
    let seen = look[1].atan2(look[0]);
    let off = (held - seen).rem_euclid(std::f32::consts::TAU);
    if off.min(std::f32::consts::TAU - off) > 0.02 {
        return Err(layout(format!("the heading slot holds {held}, not the view's {seen}: another layout")));
    }
    p.write(at, &yaw.to_le_bytes())
}

/// Tilt the local player's view to `pitch` (radians, up positive). The
/// pitch follows the heading slot; it is checked against the view first,
/// like the heading.
pub fn tilt(p: &Process, pitch: f32) -> Result<()> {
    let at = control_slot(p)? + 4;
    let held = f32::from_le_bytes(p.read(at, 4)?.try_into().unwrap());
    let seen = pose(p)?.look[2].clamp(-1.0, 1.0).asin();
    if (held - seen).abs() > 0.02 {
        return Err(layout(format!("the pitch slot holds {held}, not the view's {seen}: another layout")));
    }
    p.write(at, &pitch.to_le_bytes())
}

/// The first local player's view.
pub fn pose(p: &Process) -> Result<Pose> {
    let (game, _, block, arrays) = simulation_block(p)?;
    let (_, object) = player_object_in(p, game, &arrays)?;
    match game {
        MccGame::Halo3 => {
            let o = p.read(object, 0x1C0)?;
            let origin = vec3(&o, 0x50);
            let look = vec3(&o, 0x1AC);
            let len = (look[0] * look[0] + look[1] * look[1] + look[2] * look[2]).sqrt();
            if !(0.9..1.1).contains(&len) {
                return Err(layout(format!("the unit's looking vector {look:?} is not a unit vector")));
            }
            Ok(Pose { eye: [origin[0], origin[1], origin[2] + EYE_HEIGHT], look, origin })
        }
        MccGame::Halo4 => {
            let o = p.read(object, 0x4F0)?;
            let origin = vec3(&o, H4_BIPED_ORIGIN as usize);
            let look = vec3(&o, H4_UNIT_LOOK);
            let len = (look[0] * look[0] + look[1] * look[1] + look[2] * look[2]).sqrt();
            if !(0.9..1.1).contains(&len) {
                return Err(layout(format!("the unit's looking vector {look:?} is not a unit vector")));
            }
            let fallback_eye = [origin[0], origin[1], origin[2] + HALO4_EYE_HEIGHT];
            // Read the renderer's exact standing/crouched eye position from observer_globals when
            // it tracks near the player biped; fall back to `origin + HALO4_EYE_HEIGHT` otherwise.
            let eye = p
                .u64(block + H4_TLS_OBSERVER)
                .ok()
                .filter(|&obs| obs != 0)
                .and_then(|obs| p.read(obs + H4_OBSERVER_EYE as u64, 12).ok())
                .map(|b| vec3(&b, 0))
                .filter(|e| {
                    let dx = e[0] - origin[0];
                    let dy = e[1] - origin[1];
                    let dz = e[2] - origin[2];
                    dx * dx + dy * dy + dz * dz < 2.25
                })
                .unwrap_or(fallback_eye);
            Ok(Pose { eye, look, origin })
        }
    }
}

// The local user's director and camera (Halo 3 and Halo 4 MCC).
const TLS_DIRECTORS: u64 = 0x188;
const TLS_CAMERA_SCRIPTED: u64 = 0x450;
const TLS_HUD: u64 = 0x220;
const HUD_SHOWN: u64 = 0x144;
const GAME_DIRECTOR_VTABLE: u64 = 0x7F_B5B0;
const STATIC_CAMERA_VTABLE: u64 = 0x7F_B8F0;
const FIRST_PERSON_CAMERA_VTABLE: u64 = 0x79_61D0;
const STATIC_PERSPECTIVE: i32 = 3;
const STATIC_MODE: i32 = 5;
const FOV_SETTING: u64 = 0x2D3_ED70 + 0x74;
const RENDER_FOV_SCALE: f32 = 0.785;

/// The vertical angle (degrees) MCC Halo 3 renders for its field of view setting `fov`.
pub fn rendered_vertical_fov(fov: f32) -> f32 {
    rendered_vertical_fov_for(MccGame::Halo3, fov)
}

/// The Halo 3 setting (degrees) that renders vertical angle `vertical` (degrees).
pub fn fov_setting_for_vertical(vertical: f32) -> f32 {
    fov_setting_for_vertical_in(MccGame::Halo3, vertical)
}

/// Vertical FOV (degrees) rendered by `game` for MCC horizontal FOV setting `fov` (degrees).
pub fn rendered_vertical_fov_for(game: MccGame, fov: f32) -> f32 {
    let v43 = 2.0 * ((fov.to_radians() / 2.0).tan() * 0.75).atan();
    (game.render_fov_scale() * v43).to_degrees()
}

/// MCC horizontal FOV setting (degrees) in `game` that renders vertical angle `vertical` (degrees).
pub fn fov_setting_for_vertical_in(game: MccGame, vertical: f32) -> f32 {
    (2.0 * ((4.0 / 3.0) * (vertical.to_radians() / (2.0 * game.render_fov_scale())).tan()).atan()).to_degrees()
}

/// Vertical angle (degrees) matching Unreal horizontal FOV `hfov_deg` at viewport `aspect`.
pub fn unreal_hfov_to_vertical(hfov_deg: f32, aspect: f32) -> f32 {
    let a = if aspect > 0.1 { aspect } else { 16.0 / 9.0 };
    (2.0 * ((hfov_deg.to_radians() / 2.0).tan() / a).atan()).to_degrees()
}

/// Unreal horizontal FOV (degrees) at viewport `aspect` matching vertical angle `vfov_deg`.
pub fn vertical_to_unreal_hfov(vfov_deg: f32, aspect: f32) -> f32 {
    let a = if aspect > 0.1 { aspect } else { 16.0 / 9.0 };
    (2.0 * ((vfov_deg.to_radians() / 2.0).tan() * a).atan()).to_degrees()
}

fn director(p: &Process) -> Result<(MccGame, u64, u64, u64)> {
    let (game, base, block, _) = simulation_block(p)?;
    let (tls_dir, expected_vt) = match game {
        MccGame::Halo3 => (TLS_DIRECTORS, GAME_DIRECTOR_VTABLE),
        MccGame::Halo4 => (H4_TLS_DIRECTORS, H4_GAME_DIRECTOR_VTABLE),
    };
    let table = p.u64(block + tls_dir)?;
    if p.u64(table)? != base + expected_vt {
        return Err(layout(format!("user 0's director at {table:#x} is not the game director: another layout")));
    }
    Ok((game, base, block, table))
}

fn static_and_first_person_vtables(game: MccGame, base: u64) -> (u64, u64) {
    match game {
        MccGame::Halo3 => (base + STATIC_CAMERA_VTABLE, base + FIRST_PERSON_CAMERA_VTABLE),
        MccGame::Halo4 => (base + H4_STATIC_CAMERA_VTABLE, base + H4_FIRST_PERSON_CAMERA_VTABLE),
    }
}

fn is_scripted_camera(p: &Process, game: MccGame, block: u64) -> Result<(u64, bool)> {
    match game {
        MccGame::Halo3 => {
            let ptr = p.u64(block + TLS_CAMERA_SCRIPTED)?;
            Ok((ptr, p.read(ptr, 1)?[0] != 0))
        }
        MccGame::Halo4 => {
            let ptr = p.u64(block + H4_TLS_CAMERA_SCRIPTED)?;
            Ok((ptr, (p.u32(ptr)? & 1) != 0))
        }
    }
}

/// Hold the local player's view on a still camera at `eye` (Halo world
/// units), heading `yaw` and `pitch` (radians), with no HUD and no
/// first-person weapon.
pub fn hold_camera(p: &Process, eye: [f32; 3], yaw: f32, pitch: f32) -> Result<()> {
    let (game, base, block, d) = director(p)?;
    let camera = p.u64(d + 8)?;
    let (static_vt, fp_vt) = static_and_first_person_vtables(game, base);
    if camera != static_vt && camera != fp_vt {
        return Err(layout(format!("the camera's vtable {camera:#x} is neither first person nor static: release it in game first")));
    }
    let (scripted_ptr, scripted_on) = is_scripted_camera(p, game, block)?;
    if !scripted_on {
        match game {
            MccGame::Halo3 => p.write(scripted_ptr, &[1])?,
            MccGame::Halo4 => {
                let mask = p.u32(scripted_ptr)? | 1;
                p.write(scripted_ptr, &mask.to_le_bytes())?;
            }
        }
        // Let a frame pass, so the director's update has stopped choosing.
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    match game {
        MccGame::Halo3 => {
            let pose = [eye[0], eye[1], eye[2], cy * cp, sy * cp, sp, -cy * sp, -sy * sp, cp];
            let fov = p.read(d + 0x44, 4)?;
            let body: Vec<u8> = pose.iter().flat_map(|v| v.to_le_bytes()).chain(fov).collect();
            p.suspended(|| {
                if camera != static_vt {
                    p.write(d + 0x10, &(-1i32).to_le_bytes())?;
                    p.write(d + 0x14, &[0; 8])?;
                }
                p.write(d + 0x20, &body)?;
                p.write(d + 8, &static_vt.to_le_bytes())?;
                let slot: Vec<u8> = [STATIC_PERSPECTIVE, STATIC_MODE].iter().flat_map(|v| v.to_le_bytes()).collect();
                p.write(d + 0x604, &slot)
            })?;
        }
        MccGame::Halo4 => {
            // c_static_camera reads position (+0x20), forward (+0x2C), and scalar vertical/angle FOV (+0x38).
            let fov_rad = if camera == static_vt {
                let cur = f32::from_le_bytes(p.read(d + 0x38, 4)?.try_into().unwrap());
                if (0.05..=2.8).contains(&cur) {
                    cur
                } else {
                    fov_setting(p, None)?.to_radians()
                }
            } else {
                fov_setting(p, None)?.to_radians()
            };
            let pose = [eye[0], eye[1], eye[2], cy * cp, sy * cp, sp, fov_rad];
            let body: Vec<u8> = pose.iter().flat_map(|v| v.to_le_bytes()).collect();
            p.suspended(|| {
                if camera != static_vt {
                    p.write(d + 0x10, &(-1i32).to_le_bytes())?;
                    p.write(d + 0x14, &[0; 8])?;
                }
                p.write(d + 0x20, &body)?;
                p.write(d + 8, &static_vt.to_le_bytes())?;
                let slot: Vec<u8> = [STATIC_PERSPECTIVE, STATIC_MODE].iter().flat_map(|v| v.to_le_bytes()).collect();
                p.write(d + H4_DIRECTOR_SLOT_OFFSET + 4, &slot)
            })?;
        }
    }
    show_hud(p, false)
}

/// Hand the view back to the player: the game director rebuilds the
/// first-person camera itself once the scripted bit is clear.
pub fn release_camera(p: &Process) -> Result<()> {
    let (game, _, block, _) = director(p)?;
    show_hud(p, true)?;
    let (scripted_ptr, _) = is_scripted_camera(p, game, block)?;
    match game {
        MccGame::Halo3 => p.write(scripted_ptr, &[0]),
        MccGame::Halo4 => {
            let mask = p.u32(scripted_ptr)? & !1u32;
            p.write(scripted_ptr, &mask.to_le_bytes())
        }
    }
}

fn show_hud(p: &Process, shown: bool) -> Result<()> {
    let (game, base, block, _) = director(p)?;
    match game {
        MccGame::Halo3 => p.write(p.u64(block + TLS_HUD)? + HUD_SHOWN, &[shown as u8]),
        MccGame::Halo4 => {
            let hud = p.u64(base + H4_HUD_GLOBALS_PTR)?;
            if hud == 0 {
                return Err(layout("Halo 4 HUD globals pointer is null".into()));
            }
            let at = hud + H4_HUD_SHOWN_MASK;
            let mask = p.u32(at)?;
            let next = if shown { mask | 1 } else { mask & !1 };
            p.write(at, &next.to_le_bytes())
        }
    }
}

/// MCC's field of view setting (degrees), and with `set` write it first.
/// On Halo 4, also updates the held static camera's FOV slot if currently held.
pub fn fov_setting(p: &Process, set: Option<f32>) -> Result<f32> {
    let game = detect_game(p)?;
    let module = p.module_info(game.dll())?;
    let at = module.base
        + match game {
            MccGame::Halo3 => FOV_SETTING,
            MccGame::Halo4 => H4_FOV_SETTING,
        };
    let held = f32::from_le_bytes(p.read(at, 4)?.try_into().unwrap());
    if !(1.0..=150.0).contains(&held) {
        return Err(layout(format!("the field of view setting holds {held}: another layout")));
    }
    if let Some(v) = set {
        let clamped = v.clamp(1.0, 150.0);
        p.write(at, &clamped.to_le_bytes())?;
        if game == MccGame::Halo4 {
            if let Ok(d) = held_director(p) {
                let _ = p.write(d + 0x38, &clamped.to_radians().to_le_bytes());
            }
        }
        return Ok(clamped);
    }
    Ok(held)
}

/// The director whose static camera `hold_camera` placed, for moving it
/// again many times a second (`move_held`). Refused unless the view is held.
pub fn held_director(p: &Process) -> Result<u64> {
    let (game, base, block, d) = director(p)?;
    let (_, scripted) = is_scripted_camera(p, game, block)?;
    let (static_vt, _) = static_and_first_person_vtables(game, base);
    if !scripted || p.u64(d + 8)? != static_vt {
        return Err(layout("the view is not held: hold it first".into()));
    }
    Ok(d)
}

/// Move a held camera (`held_director`) to `eye`, heading `yaw` and `pitch`
/// (radians). Unlike `hold_camera` it neither checks nor suspends, so it
/// can run every frame.
pub fn move_held(p: &Process, d: u64, eye: [f32; 3], yaw: f32, pitch: f32) -> Result<()> {
    let game = detect_game(p)?;
    let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
    match game {
        MccGame::Halo3 => {
            let pose = [eye[0], eye[1], eye[2], cy * cp, sy * cp, sp, -cy * sp, -sy * sp, cp];
            let body: Vec<u8> = pose.iter().flat_map(|v| v.to_le_bytes()).collect();
            p.write(d + 0x20, &body)
        }
        MccGame::Halo4 => {
            // Preserve Halo 4 static camera FOV scalar at d+0x38 by writing only eye + forward (24 bytes).
            let pose = [eye[0], eye[1], eye[2], cy * cp, sy * cp, sp];
            let body: Vec<u8> = pose.iter().flat_map(|v| v.to_le_bytes()).collect();
            p.write(d + 0x20, &body)
        }
    }
}

/// Where the local player's view heading and pitch are kept. The mouse keeps
/// turning them while the view is held, so a flying camera can read from them.
pub fn control_slot(p: &Process) -> Result<u64> {
    let (game, _, block, arrays) = simulation_block(p)?;
    match game {
        MccGame::Halo3 => {
            let players = arrays.iter().find(|a| a.name == "players").ok_or_else(|| layout("no `players` array".into()))?;
            Ok(players.elements + CONTROL_YAW)
        }
        MccGame::Halo4 => {
            let pc = p.u64(block + H4_TLS_PLAYER_CONTROL)?;
            if pc == 0 {
                return Err(layout("Halo 4 player_control_globals pointer is null".into()));
            }
            if let Some(players) = arrays.iter().find(|a| a.name == "players") {
                if let Ok(unit) = player_unit_handle(p, game, players) {
                    let pc_unit = p.u32(pc + H4_PLAYER_CONTROL_UNIT)?;
                    if pc_unit != unit {
                        return Err(layout(format!("player_control unit {pc_unit:#x} != player unit {unit:#x}: another layout")));
                    }
                }
            }
            Ok(pc + H4_PLAYER_CONTROL_YAW)
        }
    }
}

/// The held camera's pose, if `hold_camera` holds the view: the eye, and
/// the look along its forward vector. `None` while the player has it.
pub fn held_pose(p: &Process) -> Result<Option<Pose>> {
    let (game, base, block, d) = director(p)?;
    let (_, scripted) = is_scripted_camera(p, game, block)?;
    let (static_vt, _) = static_and_first_person_vtables(game, base);
    if !scripted || p.u64(d + 8)? != static_vt {
        return Ok(None);
    }
    let b = p.read(d + 0x20, 0x18)?;
    let eye = vec3(&b, 0);
    Ok(Some(Pose { eye, look: vec3(&b, 0xC), origin: eye }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct MockMem {
        chunks: BTreeMap<u64, Vec<u8>>,
    }

    impl Memory for MockMem {
        fn read(&self, address: u64, len: usize) -> Result<Vec<u8>> {
            let buf = self.chunks.get(&address).ok_or_else(|| Error::Layout {
                what: "mock mem",
                detail: format!("missing {address:#x}"),
            })?;
            Ok(buf[..len.min(buf.len())].to_vec())
        }
    }

    #[test]
    fn read_array_handles_both_halo3_and_halo4_headers() {
        let mut h3 = vec![0u8; 0x60];
        h3[..6].copy_from_slice(b"object");
        h3[0x24..0x28].copy_from_slice(&0x18i32.to_le_bytes());
        h3[0x2C..0x30].copy_from_slice(b"@t@d");
        h3[0x3C..0x40].copy_from_slice(&42i32.to_le_bytes());
        h3[0x48..0x50].copy_from_slice(&0x1234_5678u64.to_le_bytes());

        let mut h4 = vec![0u8; 0x60];
        h4[..7].copy_from_slice(b"players");
        h4[0x20..0x24].copy_from_slice(&0xF18i32.to_le_bytes());
        h4[0x28..0x2C].copy_from_slice(b"@t@d");
        h4[0x44..0x48].copy_from_slice(&1i32.to_le_bytes());
        h4[0x50..0x58].copy_from_slice(&0xABCD_EF00u64.to_le_bytes());

        let mem = MockMem {
            chunks: BTreeMap::from([(0x1000, h3), (0x2000, h4)]),
        };
        let a3 = read_array(&mem, 0x1000).expect("h3 array");
        assert_eq!(a3.name, "object");
        assert_eq!(a3.size, 0x18);
        assert_eq!(a3.first_unallocated, 42);
        assert_eq!(a3.elements, 0x1234_5678);

        let a4 = read_array(&mem, 0x2000).expect("h4 array");
        assert_eq!(a4.name, "players");
        assert_eq!(a4.size, 0xF18);
        assert_eq!(a4.first_unallocated, 1);
        assert_eq!(a4.elements, 0xABCD_EF00);
    }

    #[test]
    fn fov_conversions_match_halo3_and_halo4_across_16_9() {
        let h4_v = rendered_vertical_fov_for(MccGame::Halo4, 78.0);
        assert!((h4_v - 49.097).abs() < 0.05, "h4_v={h4_v}");
        let h4_ue_hfov = vertical_to_unreal_hfov(h4_v, 16.0 / 9.0);
        assert!((h4_ue_hfov - 78.15).abs() < 0.05, "h4_ue_hfov={h4_ue_hfov}");
        let back_v = unreal_hfov_to_vertical(h4_ue_hfov, 16.0 / 9.0);
        let back_setting = fov_setting_for_vertical_in(MccGame::Halo4, back_v);
        assert!((back_setting - 78.0).abs() < 0.01, "back_setting={back_setting}");

        let h3_v = rendered_vertical_fov_for(MccGame::Halo3, 78.0);
        assert!((h3_v - 49.097).abs() < 0.05, "h3_v={h3_v}");
        let h3_back = fov_setting_for_vertical_in(MccGame::Halo3, h3_v);
        assert!((h3_back - 78.0).abs() < 0.01, "h3_back={h3_back}");
    }
}
