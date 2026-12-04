//! `mjolnir live`: what the running game has loaded, read from the
//! simulation's own tables rather than a memory sweep.
//!
//! The tag module keeps a table of every loaded tag and a registry of every
//! string id it knows (`blam_live::tagtable`, `blam_live::stringid`). Both are
//! reached from globals whose addresses depend on the build, so the module is
//! hashed first and an unknown build is refused with its hash — nothing is
//! read at a guessed address. Objects and players come from the simulation
//! thread's data arrays (`blam_live::gamestate`, `blam_live::world`), which are
//! found through the module's TLS directory and name themselves.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use blam_live::gamestate::GameState;
use blam_live::stringid::StringIds;
use blam_live::tagtable::{self, LiveTags, Segments, TagTable};
use blam_live::world;
use clap::{Args, Subcommand};

#[derive(Args)]
pub struct LiveArgs {
    #[command(subcommand)]
    cmd: LiveCommand,
    /// Attach to this pid instead of finding the game automatically.
    #[arg(long, global = true)]
    pid: Option<u32>,
}

#[derive(Subcommand)]
enum LiveCommand {
    /// Which build is running, where its tag module sits, how much is loaded.
    Status,
    /// Every tag the simulation has loaded, with its handle and root address.
    Tags {
        /// Only this group four-CC, e.g. `weap`.
        #[arg(long)]
        group: Option<String>,
        /// Only paths containing this text.
        #[arg(long)]
        filter: Option<String>,
        /// Write every row as tab-separated text here instead of the console.
        #[arg(long)]
        tsv: Option<PathBuf>,
    },
    /// Every object in play: what it is, where, and how damaged.
    Objects {
        /// Only this tag group four-CC, e.g. `bipd`.
        #[arg(long)]
        group: Option<String>,
        /// Only definition paths containing this text.
        #[arg(long)]
        filter: Option<String>,
        /// Write every row as tab-separated text here instead of the console.
        #[arg(long)]
        tsv: Option<PathBuf>,
    },
    /// Every player and the unit each controls.
    Players,
    /// Exact body vitality for one salted object handle; read-only JSON.
    /// Unlike the objects table, no percentage rounding is performed.
    ObjectHealth {
        /// Exact hexadecimal handle, including its salt, e.g. 0xE2000010.
        #[arg(long)]
        handle: String,
    },
    /// The simulation's data arrays: every table it keeps per game, with how full each is.
    Arrays,
    /// Which game engine the simulation is running: campaign, Megalo
    /// (multiplayer), Forge or Firefight (docs/re/megalo_engine.md). CU4 only.
    Engine {
        /// Patch which engine the next map load asks for (the one constant in
        /// the load-map handler that is always 3, campaign): 2 is Megalo, 3
        /// puts it back. In memory only; a restart undoes it. Apply at the
        /// menu, then start a mission.
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=4))]
        launch_engine: Option<u8>,
        /// The multiplayer session launch requires a map variant, which the
        /// campaign flow never provides, so a Megalo launch is abandoned
        /// with "no map selected". `skip` drops that requirement (and the
        /// options builder's matching check) on the multiplayer branches
        /// only; `keep` restores the shipped bytes. In memory only.
        #[arg(long, value_parser = ["skip", "keep"])]
        map_variant_gate: Option<String>,
        /// The game engine's zone-set handler deletes every map-variant object
        /// and resets the map variant to default, and nothing rebuilds it;
        /// a campaign-style launch switches zone sets right after the map
        /// loads, so a multiplayer map loses its weapons and spawn points.
        /// `skip` bypasses the reset (safe for single-BSP maps); `keep`
        /// restores the shipped bytes. In memory only.
        #[arg(long, value_parser = ["skip", "keep"])]
        map_variant_reset: Option<String>,
    },
    /// Where the local player in the Master Chief Collection's Halo 3 is
    /// looking from (`blam_live::mcc`), as JSON: Halo world units, plus the
    /// same camera in Unreal centimetres and degrees for FlyCam. With
    /// `--goto X Y Z` (Halo world units, the camera's) the player's biped is
    /// moved there first; with `--yaw DEGREES` (Halo's, from +x towards +y)
    /// it is turned to look level along that heading, and with `--pitch
    /// DEGREES` tilted up (positive) or down.
    ///
    /// With `--hold` the three place a still camera instead, with no HUD and
    /// no first-person weapon (the biped, drawn from outside, is left where
    /// it stands); `--release` hands the view back to the
    /// player. `--fov` sets MCC's field of view setting (degrees) and
    /// `--vfov` the setting that renders that vertical angle.
    ///
    /// `--hold --fly` then flies the held camera until End is pressed, as
    /// FlyCam does in our game: while MCC has the focus, WASD move, Space or
    /// E rise, C or Q sink, Shift is faster and Left Alt slower, ] and [
    /// change the speed, the mouse (the player's own view) or the arrow keys
    /// look. F9 prints the pose as a judge view line. The biped is held
    /// where it stood, so the keys cannot walk it off a ledge.
    Mcc {
        #[arg(long, num_args = 3, allow_negative_numbers = true, value_names = ["X", "Y", "Z"])]
        goto: Option<Vec<f32>>,
        #[arg(long, allow_negative_numbers = true)]
        yaw: Option<f32>,
        /// Degrees, up positive (after the heading).
        #[arg(long, allow_negative_numbers = true)]
        pitch: Option<f32>,
        #[arg(long, conflicts_with = "release", requires_all = ["goto", "yaw"])]
        hold: bool,
        #[arg(long)]
        release: bool,
        #[arg(long, requires = "hold")]
        fly: bool,
        #[arg(long, conflicts_with = "vfov")]
        fov: Option<f32>,
        #[arg(long)]
        vfov: Option<f32>,
    },
    /// The string ids the running game has registered.
    StringIds {
        /// Look one name up (in any spelling the engine would accept).
        #[arg(long)]
        find: Option<String>,
        /// Write the whole registry as JSON here — the shape `defs/hce/string-ids.json` uses.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

/// A tag found in the table, with what a poke needs to reach its fields.
pub struct TableHit {
    /// Address of the root element's bytes.
    pub root: u64,
    pub handle: u32,
    pub segments: Segments,
    pub profile: &'static str,
}

/// Find a tag's root through the tag table.
///
/// `Ok(None)` means the table is not usable for this game — an unknown build
/// or no mission loaded — and the caller should fall back to the sweep. A tag
/// that is simply not loaded is `Ok(None)` too, with a note, since the sweep
/// cannot find it either but will say so in its own words.
pub fn locate_via_table(
    process: &blam_live::Process,
    group: [u8; 4],
    ubulk_path: &str,
) -> Result<Option<TableHit>> {
    let attached = match tagtable::attach(process) {
        Ok(a) => a,
        Err(blam_live::Error::UnknownBuild(sha)) => {
            println!("  table    not read: tag module {sha} has no profile; sweeping instead");
            return Ok(None);
        }
        Err(blam_live::Error::NoMission) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let table = match TagTable::open(process, attached.base, attached.profile) {
        Ok(t) => t,
        Err(blam_live::Error::NoMission) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let segments = Segments::read(process, attached.base, attached.profile)?;
    let tags = LiveTags::new(table.walk(process)?);
    let name = tagtable::from_ubulk_path(ubulk_path);
    let Some(tag) = tags.find_container(group, ubulk_path) else {
        println!(
            "  table    {} tags loaded, none is {} {name}; sweeping instead",
            tags.len(),
            String::from_utf8_lossy(&group)
        );
        return Ok(None);
    };
    let root = tag
        .root_address(&segments)
        .context("the tag is in the table but its root descriptor does not resolve")?;
    Ok(Some(TableHit {
        root,
        handle: tag.handle(),
        segments,
        profile: attached.profile.label,
    }))
}

/// World units to Unreal centimetres, as the level converter places a map:
/// x, -y, z times 304.8 (docs/h3_map_conversion.md).
const WU_CM: f32 = 304.8;

struct McCamera {
    goto: Option<Vec<f32>>,
    yaw: Option<f32>,
    pitch: Option<f32>,
    hold: bool,
    release: bool,
    fly: bool,
    fov: Option<f32>,
    vfov: Option<f32>,
}

fn mcc(pid: Option<u32>, c: McCamera) -> Result<()> {
    let McCamera {
        goto,
        yaw,
        pitch,
        hold,
        release,
        fly,
        fov,
        vfov,
    } = c;
    let process = match pid {
        Some(pid) => blam_live::Process::open(pid)?,
        None => blam_live::mcc::attach()?,
    };
    let fov = vfov.map(blam_live::mcc::fov_setting_for_vertical).or(fov);
    let setting = blam_live::mcc::fov_setting(&process, fov)?;
    let fov_json = serde_json::json!({ "setting": setting, "vertical": blam_live::mcc::rendered_vertical_fov(setting) });
    if release {
        blam_live::mcc::release_camera(&process)?;
    }
    if hold {
        let g = goto.unwrap_or_default();
        let (eye, yaw, pitch) = ([g[0], g[1], g[2]], yaw.unwrap_or(0.0), pitch.unwrap_or(0.0));
        let (yr, pr) = (yaw.to_radians(), pitch.to_radians());
        // The biped stays where it stands: parked behind the camera it
        // could step off a ledge or out of the level and die (Guardian's
        // t0low view, one unit back), and a dead player's camera cannot be
        // held. It shows only in a view that looks at it.
        blam_live::mcc::hold_camera(&process, eye, yr, pr)?;
        if fly {
            return fly_held(&process, eye, yr, pr);
        }
        let look = [yr.cos() * pr.cos(), yr.sin() * pr.cos(), pr.sin()];
        let [x, y, z] = eye;
        println!(
            "{}",
            serde_json::json!({
                "held": true,
                "halo": { "eye": eye, "look": look },
                "unreal": { "pos": [x * WU_CM, -y * WU_CM, z * WU_CM], "pitch": pitch, "yaw": -yaw },
                "fov": fov_json,
            })
        );
        return Ok(());
    }
    if let Some(g) = goto {
        blam_live::mcc::teleport(&process, [g[0], g[1], g[2]])?;
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if let Some(deg) = yaw {
        blam_live::mcc::face(&process, deg.to_radians())?;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if let Some(deg) = pitch {
        blam_live::mcc::tilt(&process, deg.to_radians())?;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let held = blam_live::mcc::held_pose(&process)?;
    let pose = match held {
        Some(pose) => pose,
        None => blam_live::mcc::pose(&process)?,
    };
    let [x, y, z] = pose.eye;
    let [lx, ly, lz] = pose.look;
    // Unreal's y runs the other way, so its yaw is Halo's negated.
    let yaw = (-ly).atan2(lx).to_degrees();
    let pitch = lz.clamp(-1.0, 1.0).asin().to_degrees();
    println!(
        "{}",
        serde_json::json!({
            "halo": { "eye": pose.eye, "look": pose.look, "origin": pose.origin },
            "unreal": { "pos": [x * WU_CM, -y * WU_CM, z * WU_CM], "pitch": pitch, "yaw": yaw },
            "fov": fov_json,
            "held": held.is_some(),
        })
    );
    Ok(())
}

/// The held camera's pose as a judge view line (`.claude/judge/views`):
/// name, Halo eye, yaw and pitch in degrees; with Unreal's for FlyCam.
fn view_line(eye: [f32; 3], yaw: f32, pitch: f32) -> String {
    let (yd, pd) = (yaw.to_degrees(), pitch.to_degrees());
    format!(
        "view {:.5} {:.5} {:.5} {yd:.4} {pd:.4}   (unreal {:.2} {:.2} {:.2} yaw {:.4} pitch {pd:.4})",
        eye[0], eye[1], eye[2], eye[0] * WU_CM, -eye[1] * WU_CM, eye[2] * WU_CM, -yd
    )
}

#[cfg(windows)]
mod keys {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, pid: *mut u32) -> u32;
    }
    pub fn down(key: i32) -> bool {
        // SAFETY: reads the system's key state; no memory is passed.
        unsafe { GetAsyncKeyState(key) as u16 & 0x8000 != 0 }
    }
    /// The process that owns the foreground window.
    pub fn focused_pid() -> u32 {
        let mut pid = 0u32;
        // SAFETY: `pid` outlives the call; a null window yields pid 0.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
        pid
    }
}

#[cfg(not(windows))]
mod keys {
    pub fn down(_: i32) -> bool {
        false
    }
    pub fn focused_pid() -> u32 {
        0
    }
}

/// Fly MCC's held camera with the keyboard and the player's own mouse look
/// (see `LiveCommand::Mcc`), from `eye` at `yaw` and `pitch` (radians).
fn fly_held(
    process: &blam_live::Process,
    mut eye: [f32; 3],
    mut yaw: f32,
    mut pitch: f32,
) -> Result<()> {
    use std::time::{Duration, Instant};
    const W: i32 = 0x57;
    const A: i32 = 0x41;
    const S: i32 = 0x53;
    const D: i32 = 0x44;
    const E: i32 = 0x45;
    const Q: i32 = 0x51;
    const C: i32 = 0x43;
    const SPACE: i32 = 0x20;
    const SHIFT: i32 = 0x10;
    const LALT: i32 = 0xA4;
    const LEFT: i32 = 0x25;
    const UP: i32 = 0x26;
    const RIGHT: i32 = 0x27;
    const DOWN: i32 = 0x28;
    const END: i32 = 0x23;
    const F9: i32 = 0x78;
    const FASTER: i32 = 0xDD; // ]
    const SLOWER: i32 = 0xDB; // [
    let d = blam_live::mcc::held_director(process)?;
    let slot = blam_live::mcc::control_slot(process)?;
    let angles = |p: &blam_live::Process| -> Result<(f32, f32)> {
        let b = p.read(slot, 8)?;
        Ok((
            f32::from_le_bytes(b[0..4].try_into().unwrap()),
            f32::from_le_bytes(b[4..8].try_into().unwrap()),
        ))
    };
    let write_angles = |p: &blam_live::Process, y: f32, pt: f32| -> Result<()> {
        let b: Vec<u8> = [y, pt].iter().flat_map(|v| v.to_le_bytes()).collect();
        Ok(p.write(slot, &b)?)
    };
    // The player's view starts where the camera looks, so the mouse turns
    // it from there.
    write_angles(process, yaw, pitch)?;
    let mut written = (yaw, pitch);
    // The biped stays put: the movement keys would otherwise walk it.
    let planted = blam_live::mcc::player_object(process)
        .ok()
        .and_then(|o| process.read(o + 0x50, 12).ok().map(|b| (o, b)));
    let mut speed: f32 = 2.0; // world units a second
    let (mut f9, mut faster, mut slower) = (false, false, false);
    eprintln!("flying MCC's camera: WASD move, Space/E up, C/Q down, Shift fast, Alt slow, ] [ speed, mouse or arrows look, F9 print view, End stop");
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(8));
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        let Ok(seen) = angles(process) else { break };
        // The mouse moved the player's view: take it.
        if (seen.0 - written.0).abs() > 1e-6 || (seen.1 - written.1).abs() > 1e-6 {
            (yaw, pitch) = seen;
        }
        if keys::focused_pid() == process.pid {
            if keys::down(END) {
                break;
            }
            let turn = 1.5 * dt;
            if keys::down(LEFT) {
                yaw += turn;
            }
            if keys::down(RIGHT) {
                yaw -= turn;
            }
            if keys::down(UP) {
                pitch += turn;
            }
            if keys::down(DOWN) {
                pitch -= turn;
            }
            pitch = pitch.clamp(-1.5, 1.5);
            let mut v = speed * dt;
            if keys::down(SHIFT) {
                v *= 4.0;
            }
            if keys::down(LALT) {
                v *= 0.25;
            }
            let axis =
                |plus: i32, minus: i32| (keys::down(plus) as i32 - keys::down(minus) as i32) as f32;
            let (fwd, right) = (axis(W, S), axis(D, A));
            let up = ((keys::down(SPACE) || keys::down(E)) as i32
                - (keys::down(C) || keys::down(Q)) as i32) as f32;
            let (sy, cy, sp, cp) = (yaw.sin(), yaw.cos(), pitch.sin(), pitch.cos());
            for (k, delta) in [
                cy * cp * fwd + sy * right,
                sy * cp * fwd - cy * right,
                sp * fwd + up,
            ]
            .into_iter()
            .enumerate()
            {
                eye[k] += delta * v;
            }
            let edge = |now: bool, was: &mut bool| {
                let e = now && !*was;
                *was = now;
                e
            };
            if edge(keys::down(F9), &mut f9) {
                println!("{}", view_line(eye, yaw, pitch));
            }
            if edge(keys::down(FASTER), &mut faster) {
                speed = (speed * 1.25).min(40.0);
                eprintln!("speed {speed:.2} wu/s");
            }
            if edge(keys::down(SLOWER), &mut slower) {
                speed = (speed / 1.25).max(0.05);
                eprintln!("speed {speed:.2} wu/s");
            }
        }
        if blam_live::mcc::move_held(process, d, eye, yaw, pitch).is_err() {
            break;
        }
        let _ = write_angles(process, yaw, pitch);
        written = (yaw, pitch);
        if let Some((o, b)) = &planted {
            let _ = process.write(*o + 0x50, b);
        }
    }
    println!("{}", view_line(eye, yaw, pitch));
    Ok(())
}

pub fn run(a: LiveArgs) -> Result<()> {
    if let LiveCommand::Mcc {
        goto,
        yaw,
        pitch,
        hold,
        release,
        fly,
        fov,
        vfov,
    } = a.cmd
    {
        return mcc(
            a.pid,
            McCamera {
                goto,
                yaw,
                pitch,
                hold,
                release,
                fly,
                fov,
                vfov,
            },
        );
    }
    let process = match a.pid {
        Some(pid) => blam_live::Process::open(pid)?,
        None => blam_live::Process::attach()?,
    };
    // The data arrays name themselves, so listing them needs no build profile.
    if let LiveCommand::Arrays = a.cmd {
        return arrays(&process);
    }
    let attached = tagtable::attach(&process)?;
    match a.cmd {
        LiveCommand::Status => status(&process, attached),
        LiveCommand::Tags { group, filter, tsv } => tags(&process, attached, group, filter, tsv),
        LiveCommand::Objects { group, filter, tsv } => {
            objects(&process, attached, group, filter, tsv)
        }
        LiveCommand::Players => players(&process, attached),
        LiveCommand::ObjectHealth { handle } => {
            let handle = u32::from_str_radix(handle.trim_start_matches("0x").trim_start_matches("0X"), 16)
                .context("--handle must be the complete hexadecimal salted object handle")?;
            let gs = GameState::attach(&process)?;
            let objects = world::objects(&process, &gs)?;
            let object = objects.iter().find(|o| o.handle == handle)
                .context("the exact salted object handle is no longer present")?;
            println!("{}", serde_json::to_string(&object_health_json(object, gs.tid)?)?);
            Ok(())
        }
        LiveCommand::Engine {
            launch_engine,
            map_variant_gate,
            map_variant_reset,
        } => engine(
            &process,
            attached,
            launch_engine,
            map_variant_gate.as_deref(),
            map_variant_reset.as_deref(),
        ),
        LiveCommand::Arrays | LiveCommand::Mcc { .. } => unreachable!("handled before attaching"),
        LiveCommand::StringIds { find, out } => string_ids(&process, attached, find, out),
    }
}

/// The loaded tags by handle, for naming what the object table points at.
fn tags_by_handle(
    process: &blam_live::Process,
    table: &TagTable,
) -> Result<HashMap<u32, tagtable::LiveTag>> {
    Ok(table
        .walk(process)?
        .into_iter()
        .map(|t| (t.handle(), t))
        .collect())
}

fn percent(fraction: Option<f32>, maximum: f32) -> String {
    match fraction {
        Some(f) if maximum > 0.0 => format!("{:.0}% of {maximum:.0}", f * 100.0),
        _ => "-".into(),
    }
}

fn object_health_json(object: &world::LiveObject, thread: u32) -> Result<serde_json::Value> {
    let fraction = object.health().context("object has no body damage section")?;
    anyhow::ensure!(fraction.is_finite() && object.max_body.is_finite(), "non-finite body vitality");
    Ok(serde_json::json!({
        "schema": "mjolnir-object-health-v1", "thread": thread,
        "handle": object.handle, "kind": object.kind.name(),
        "body_section_present": object.sections[0].present,
        "body_fraction": fraction, "body_fraction_bits": fraction.to_bits(),
        "maximum_body": object.max_body,
        "method": "LiveObject::health; unrounded native float32 section0 vitality"
    }))
}

#[cfg(test)]
mod exact_health_tests {
    use super::*;
    fn object(vitality: f32) -> world::LiveObject {
        world::LiveObject {
            index: 16, handle: 0xe2000010, kind: world::ObjectKind::Vehicle,
            flags: 0, datum: 0, datum_size: 0, tag: 0, parent: None, first_child: None, next: None,
            position: [0.0; 3], forward: [1.0, 0.0, 0.0], up: [0.0, 0.0, 1.0],
            velocity: [0.0; 3], scale: 1.0, max_body: 600.0, max_shield: 0.0,
            sections: vec![world::Section { present: true, vitality }],
        }
    }
    #[test]
    fn rounded_zero_percent_preserves_positive_native_health_in_json() {
        let object = object(0.004);
        assert_eq!(percent(object.health(), object.max_body), "0% of 600");
        let value = object_health_json(&object, 123).unwrap();
        assert!(value["body_fraction"].as_f64().unwrap() > 0.0);
        assert_eq!(value["body_fraction_bits"], 0.004f32.to_bits());
    }
    #[test]
    fn exact_zero_and_invalid_health_are_distinguishable() {
        assert_eq!(object_health_json(&object(0.0), 123).unwrap()["body_fraction"], 0.0);
        assert!(object_health_json(&object(f32::NAN), 123).is_err());
        let mut missing = object(0.0); missing.sections.clear();
        assert!(object_health_json(&missing, 123).is_err());
    }
}

/// A unit's team pair in its object datum, CU4 (`unit_get_team_index` at
/// sim+0x1bacc0 reads the first byte; `ai_set_team` writes `team | 0xff00`).
const UNIT_TEAM: u64 = 0x1ba;

/// An object's multiplayer block: its offset in the datum (`D+0x182`), and
/// in the block the multiplayer object type, the owner team and the label
/// index (docs/re/reach_game_engine.md, "Labels and map objects").
const MP_BLOCK: u64 = 0x182;
const MP_TYPE: usize = 0x11;
const MP_OWNER: usize = 0x19;
const MP_LABEL: usize = 0x84;

/// A weapon's magazine in its object datum, CU4: the rounds in reserve and,
/// four bytes on, the rounds loaded (i16 each). Found by experiment
/// (2026-11-10): an assault rifle read 144 and 31, then 27 after a burst. A
/// weapon with no magazine (plasma) does not keep counts here.
const WEAPON_RESERVE: u64 = 0x2ba;
const WEAPON_LOADED: u64 = 0x2be;
/// A unit's weapons, CU4: the slot in use (a byte) and four weapon handles.
/// With a rifle and a magnum held the byte read 1 with the magnum out and 0
/// after the switch key.
const UNIT_WEAPON_SLOT: u64 = 0x33e;
const UNIT_WEAPONS: u64 = 0x344;

fn objects(
    process: &blam_live::Process,
    attached: tagtable::Attached,
    group: Option<String>,
    filter: Option<String>,
    tsv: Option<PathBuf>,
) -> Result<()> {
    let gs = GameState::attach(process)?;
    let table = TagTable::open(process, attached.base, attached.profile)?;
    let segments = Segments::read(process, attached.base, attached.profile)?;
    let tags = tags_by_handle(process, &table)?;
    let objects = world::objects(process, &gs)?;
    let players: HashMap<u32, u32> = world::players(process, &gs)?
        .iter()
        .filter_map(|p| Some((p.unit?, p.index)))
        .collect();
    let group = group.map(|g| g.to_ascii_lowercase());
    let filter = filter.map(|f| f.to_ascii_lowercase());
    let mut shields: HashMap<u32, Option<i16>> = HashMap::new();
    let mut unnamed = 0usize;
    let mut out = String::new();
    let mut rows = 0usize;
    for o in &objects {
        let tag = tags.get(&o.tag);
        if tag.is_none() {
            unnamed += 1;
        }
        let (grp, name) = tag
            .map(|t| (t.group_str(), t.name.clone()))
            .unwrap_or_else(|| ("?".into(), format!("tag 0x{:08X}", o.tag)));
        if group
            .as_deref()
            .is_some_and(|g| !grp.eq_ignore_ascii_case(g))
            || filter
                .as_deref()
                .is_some_and(|f| !name.to_ascii_lowercase().contains(f))
        {
            continue;
        }
        let shield = if o.max_shield > 0.0 {
            let section = match shields.get(&o.tag) {
                Some(s) => *s,
                None => {
                    let s = world::shield_section(process, &table, &segments, o.tag)?;
                    shields.insert(o.tag, s);
                    s
                }
            };
            o.shield(section)
        } else {
            None
        };
        let [x, y, z] = o.position;
        // Facing in degrees about z, from the forward vector (Blam axes).
        let yaw = o.forward[1].atan2(o.forward[0]).to_degrees();
        let parent = o
            .parent
            .map(|p| format!("0x{p:08X}"))
            .unwrap_or_else(|| "-".into());
        let player = players
            .get(&o.handle)
            .map(|i| format!("player {i}"))
            .unwrap_or_default();
        // A unit's team pair, campaign team then multiplayer team (-1 for
        // none), where `unit_get_team_index` and `ai_set_team` keep it.
        let team = match o.kind {
            world::ObjectKind::Biped | world::ObjectKind::Vehicle | world::ObjectKind::Giant => {
                process
                    .read(o.datum + UNIT_TEAM, 2)
                    .map(|b| format!("team {}/{}", b[0] as i8, b[1] as i8))
                    .unwrap_or_default()
            }
            // Anything else with a multiplayer block (`D+0x182`, a u16
            // offset into the datum; docs/re/reach_game_engine.md): its
            // multiplayer object type, owner team (8 neutral, -1 none) and
            // label index, which the respawn search and Megalo's label
            // loops read.
            _ => process
                .read(o.datum + MP_BLOCK, 2)
                .ok()
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .filter(|&at| at != 0xFFFF && (at as usize) + MP_LABEL + 2 <= o.datum_size as usize)
                .and_then(|at| process.read(o.datum + u64::from(at), MP_LABEL + 2).ok())
                .map(|mp| {
                    format!(
                        "mp type {} owner {} label {}",
                        mp[MP_TYPE],
                        mp[MP_OWNER] as i8,
                        i16::from_le_bytes([mp[MP_LABEL], mp[MP_LABEL + 1]])
                    )
                })
                .unwrap_or_default(),
        };
        // Column 16: a weapon's `ammo <loaded>/<reserve>`, a biped's
        // `weapon 0x<handle>` in hand.
        let i16_at = |at: u64| {
            process
                .read(o.datum + at, 2)
                .ok()
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
        };
        let extra = match o.kind {
            world::ObjectKind::Weapon => match (i16_at(WEAPON_LOADED), i16_at(WEAPON_RESERVE)) {
                (Some(loaded), Some(reserve)) => format!("ammo {loaded}/{reserve}"),
                _ => String::new(),
            },
            world::ObjectKind::Biped => process
                .read(o.datum + UNIT_WEAPON_SLOT, 1)
                .ok()
                .filter(|slot| slot[0] < 4)
                .and_then(|slot| {
                    process
                        .read(o.datum + UNIT_WEAPONS + 4 * u64::from(slot[0]), 4)
                        .ok()
                })
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .filter(|&h| h != u32::MAX)
                .map(|h| format!("weapon 0x{h:08X}"))
                .unwrap_or_default(),
            _ => String::new(),
        };
        out.push_str(&format!(
            "{}\t0x{:08X}\t{}\t{grp}\t{name}\t{x:.2}\t{y:.2}\t{z:.2}\t{}\t{}\t{parent}\t{player}\t{yaw:.1}\t{:#x}\t{team}\t{extra}\n",
            o.index,
            o.handle,
            o.kind.name(),
            percent(o.health(), o.max_body),
            percent(shield, o.max_shield),
            o.datum,
        ));
        rows += 1;
    }
    let summary = format!(
        "{rows} of {} objects (thread {}, object array {} of {} slots)",
        objects.len(),
        gs.tid,
        objects.len(),
        gs.array(world::OBJECT_ARRAY).map_or(0, |a| a.maximum)
    );
    match tsv {
        Some(path) => {
            std::fs::write(&path, &out)?;
            println!("{summary} written to {}", path.display());
        }
        None => {
            print!("{out}");
            println!("{summary}");
        }
    }
    if unnamed > 0 {
        println!(
            "{unnamed} object(s) name a tag handle the tag table does not hold; \
             the object datum layout may have moved"
        );
    }
    Ok(())
}

/// Where the game-engine layer keeps its state, on the CU4 tag module
/// (docs/re/megalo_engine.md). Static reading only until this command.
mod engine_cu4 {
    /// The sim thread's TLS block holds a pointer to the game-engine globals here.
    pub const TLS_ENGINE_GLOBALS: u64 = 0x38;
    /// The running engine's index in the globals.
    pub const ENGINE_INDEX: u64 = 0x846c;
    /// The score block: 16 players of 8 bytes, then 8 teams of 8 bytes.
    pub const SCORES: u64 = 0x32c0;
    /// `game_engines[5]`: slot 0 empty, then one engine object per index.
    pub const ENGINE_TABLE: u64 = 0xbd5210;
    /// In the load-map handler (`0xf650`): `mov r8d, 3` feeding
    /// `0x21c4f0(&variant, has_campaign_variant ? 3 : 0)`. The immediate is
    /// at `+2`. The campaign fields are only copied in when the variant's
    /// engine is 3, and the game mode after it is derived from the engine, so
    /// this one constant is a self-consistent switch.
    pub const LAUNCH_ENGINE_MOV: u64 = 0xf6db;
    pub const LAUNCH_ENGINE_BYTES: [u8; 6] = [0x41, 0xb8, 0x03, 0x00, 0x00, 0x00];
    /// The map-variant gate on a multiplayer session launch: (RVA, shipped
    /// bytes, skipping bytes, what it is).
    pub const MAP_VARIANT_GATE: [(u64, &[u8], &[u8], &str); 3] = [
        // Session readiness (0x55a2a0), required-parameter mask for session
        // modes 3/4: `movabs rax, 0x8001813e0`; bit 20 is the map variant
        // ("no map selected"). 0x8000813e0 drops it and the map/game
        // compatibility checks behind it; the engine-matches-mode bit stays.
        (
            0x55af56,
            &[0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00],
            &[0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00],
            "session readiness: map variant not required",
        ),
        // Options from session (0x55e1c0): `je 0x55e8fa` clears the ok flag
        // when there is no map variant; `je 0x55e8fd` steps past the clear.
        (
            0x55e8c7,
            &[0x74, 0x31],
            &[0x74, 0x34],
            "options builder: no map variant is not a failure",
        ),
        // In-game session step (0x55c730) checks the required parameters again
        // through 0x45b160, with its own copy of the mask, before building the
        // options; the same bit-20 edit. The third copy (0x55d2ff) is a resync
        // that only runs once a game exists and fills the map variant in, so it
        // is left alone.
        (
            0x45b1a3,
            &[0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00],
            &[0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00],
            "in-game parameter check: map variant not required",
        ),
    ];
    /// The game engine's zone-set handler (`0x2ad2d0`): `je 0x2ad31a` skips
    /// the map-variant object delete (`0x32c820`) and reset
    /// (`0x32baf0(mv, -1)`) when there is no engine; `jmp` always skips them,
    /// keeping the handler's enter/exit counter balanced.
    pub const MAP_VARIANT_RESET: [(u64, &[u8], &[u8], &str); 1] = [(
        0x2ad2e2,
        &[0x74, 0x36],
        &[0xeb, 0x36],
        "zone-set switch: map variant kept",
    )];
    /// (index, name, engine object RVA, vtable RVA).
    pub const ENGINES: [(u32, &str, u64, u64); 4] = [
        (1, "sandbox (Forge)", 0xbd52d0, 0x85d740),
        (2, "Megalo (multiplayer)", 0xc7a7b8, 0x85dae8),
        (3, "campaign", 0x9cbdc0, 0x855b48),
        (4, "survival (Firefight)", 0x9b1f78, 0x845388),
    ];
}

fn engine(
    process: &blam_live::Process,
    attached: tagtable::Attached,
    launch: Option<u8>,
    gate: Option<&str>,
    reset: Option<&str>,
) -> Result<()> {
    use blam_live::tagtable::Memory;
    use engine_cu4::*;
    if !attached.profile.label.contains("CU4") {
        anyhow::bail!(
            "the engine offsets are CU4's; this tag module is {}",
            attached.profile.label
        );
    }
    let base = attached.base;
    let mov = base + LAUNCH_ENGINE_MOV;
    let now = process.read(mov, 6)?;
    let mut expect = LAUNCH_ENGINE_BYTES;
    let launch_now = now[2];
    expect[2] = launch_now;
    if now != expect || !(1..=4).contains(&launch_now) {
        anyhow::bail!(
            "the load-map handler's bytes at +{LAUNCH_ENGINE_MOV:#x} are {} — not the CU4 `mov r8d, <engine>`",
            now.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
        );
    }
    if let Some(n) = launch {
        process.write_code(mov + 2, &[n])?;
        println!("next map load asks for engine {n} (was {launch_now})");
    } else {
        println!(
            "next map load asks for engine {launch_now}{}",
            if launch_now == 3 {
                " (as shipped)"
            } else {
                " (PATCHED)"
            }
        );
    }
    let sets = [
        (&MAP_VARIANT_GATE[..], gate, "map-variant gate"),
        (&MAP_VARIANT_RESET[..], reset, "map-variant reset"),
    ];
    for (patches, choice, label) in sets {
        for (rva, shipped, skipping, what) in patches.iter().copied() {
            let now = process.read(base + rva, shipped.len())?;
            let state = if now == shipped {
                "kept (as shipped)"
            } else if now == skipping {
                "SKIPPED"
            } else {
                anyhow::bail!(
                    "bytes at +{rva:#x} are neither the shipped nor the patched form: {now:02x?}"
                );
            };
            match choice {
                Some("skip") if now != skipping => {
                    process.write_code(base + rva, skipping)?;
                    println!("{label} +{rva:#x}: skipped ({what})");
                }
                Some("keep") if now != shipped => {
                    process.write_code(base + rva, shipped)?;
                    println!("{label} +{rva:#x}: restored ({what})");
                }
                _ => println!("{label} +{rva:#x}: {state} ({what})"),
            }
        }
    }
    let gs = GameState::attach(process)?;
    println!("sim thread {} TLS block {:#x}", gs.tid, gs.block);
    // The table is static: check it first, so a wrong reading of the globals
    // cannot be mistaken for a wrong table.
    for (i, name, object, vtable) in ENGINES {
        let at = process.u64(base + ENGINE_TABLE + 8 * u64::from(i))?;
        let vt = process.u64(at).unwrap_or(0);
        println!(
            "  table[{i}] {:#x} (expect +{:#x}: {}), vtable +{:#x} (expect +{:#x}: {})  {name}",
            at.wrapping_sub(base),
            object,
            if at == base + object {
                "ok"
            } else {
                "MISMATCH"
            },
            vt.wrapping_sub(base),
            vtable,
            if vt == base + vtable {
                "ok"
            } else {
                "MISMATCH"
            },
        );
    }
    let globals = process.u64(gs.block + TLS_ENGINE_GLOBALS)?;
    println!("game engine globals {globals:#x}");
    if globals == 0 {
        println!("  none allocated (no game in progress)");
        return Ok(());
    }
    let index = process.u32(globals + ENGINE_INDEX)?;
    let name = ENGINES
        .iter()
        .find(|e| e.0 == index)
        .map_or("none", |e| e.1);
    println!("engine index {index}: {name}");
    // Scores (docs/re/reach_game_engine.md): player i at +i*8, team t at
    // +0x80+t*8, each three i16s; the first two are the round and game scores
    // in some order, the third rounds won. Clients hold the host's copy.
    let row = |at: u64| -> Result<[i16; 3]> {
        let b = process.read(globals + at, 6)?;
        Ok([0, 1, 2].map(|i| i16::from_le_bytes([b[2 * i], b[2 * i + 1]])))
    };
    for t in 0..2u64 {
        let s = row(SCORES + 0x80 + t * 8)?;
        println!("team {t} score {} / {}, rounds won {}", s[0], s[1], s[2]);
    }
    for p in 0..4u64 {
        let s = row(SCORES + p * 8)?;
        if s != [0, 0, 0] {
            println!("player {p} score {} / {}, rounds won {}", s[0], s[1], s[2]);
        }
    }
    if let Some(m) = gs.array("megalo_objects") {
        let m = gs.fresh(process, &m.name).unwrap_or_else(|_| m.clone());
        println!(
            "megalo_objects: valid {}, {} of {} in use",
            m.valid, m.used, m.maximum
        );
    }
    Ok(())
}

fn players(process: &blam_live::Process, attached: tagtable::Attached) -> Result<()> {
    let gs = GameState::attach(process)?;
    let table = TagTable::open(process, attached.base, attached.profile)?;
    let tags = tags_by_handle(process, &table)?;
    let objects: HashMap<u32, world::LiveObject> = world::objects(process, &gs)?
        .into_iter()
        .map(|o| (o.handle, o))
        .collect();
    let players = world::players(process, &gs)?;
    for p in &players {
        match p.unit.and_then(|u| objects.get(&u)) {
            Some(o) => {
                let name = tags.get(&o.tag).map_or("?", |t| t.name.as_str());
                let [x, y, z] = o.position;
                println!(
                    "player {}\t0x{:08X}\tteam {}\tunit 0x{:08X}\t{name}\t{x:.2}\t{y:.2}\t{z:.2}",
                    p.index, p.handle, p.team, o.handle
                );
            }
            None => println!(
                "player {}\t0x{:08X}\tteam {}\tno unit{}",
                p.index,
                p.handle,
                p.team,
                p.unit
                    .map(|u| format!(" (0x{u:08X} is not in play)"))
                    .unwrap_or_default()
            ),
        }
    }
    println!("{} player(s)", players.len());
    Ok(())
}

fn arrays(process: &blam_live::Process) -> Result<()> {
    let gs = GameState::attach(process)?;
    println!(
        "thread {}, TLS slot {}, block 0x{:X}",
        gs.tid, gs.tls_index, gs.block
    );
    for (offset, a) in &gs.arrays {
        println!(
            "+0x{offset:03X}\t{}\t{} of {}\t0x{:X} bytes each\t{}",
            a.name,
            a.used,
            a.maximum,
            a.element_size,
            if a.valid { "" } else { "not in a game" }
        );
    }
    println!("{} data arrays", gs.arrays.len());
    Ok(())
}

fn status(process: &blam_live::Process, attached: tagtable::Attached) -> Result<()> {
    println!("pid        {}", process.pid);
    println!("build      {}", attached.profile.label);
    println!("tag module {} at 0x{:X}", tagtable::TAG_DLL, attached.base);
    let segments = Segments::read(process, attached.base, attached.profile)?;
    for (i, b) in segments.bases.iter().enumerate() {
        if *b != 0 {
            println!("segment    [{i:2}] 0x{b:X}");
        }
    }
    match TagTable::open(process, attached.base, attached.profile) {
        Ok(table) => {
            let tags = table.walk(process)?;
            let resolved = tags
                .iter()
                .filter(|t| t.root_address(&segments).is_some())
                .count();
            println!(
                "tag table  0x{:X}: {} loaded of {} slots (high water {}), {resolved} with a root",
                table.address, table.used, table.maximum, table.high_water
            );
        }
        Err(blam_live::Error::NoMission) => println!("tag table  empty — no mission loaded"),
        Err(e) => return Err(e.into()),
    }
    match StringIds::read(process, attached.base, attached.profile) {
        Ok(ids) => println!("string ids {} registered", ids.len()),
        Err(blam_live::Error::NoMission) => println!("string ids registry not built yet"),
        Err(e) => return Err(e.into()),
    }
    // The game state is read without any build profile, so a failure here
    // says something about the running game rather than about this build.
    match GameState::attach(process) {
        Ok(gs) => {
            let object = gs.array(world::OBJECT_ARRAY);
            println!(
                "game state thread {}, {} data arrays; objects {}",
                gs.tid,
                gs.arrays.len(),
                match object {
                    Some(a) if a.valid => format!("{} of {}", a.used, a.maximum),
                    _ => "not in a game".into(),
                }
            );
        }
        Err(e) => println!("game state not found: {e}"),
    }
    Ok(())
}

fn tags(
    process: &blam_live::Process,
    attached: tagtable::Attached,
    group: Option<String>,
    filter: Option<String>,
    tsv: Option<PathBuf>,
) -> Result<()> {
    let table = TagTable::open(process, attached.base, attached.profile)?;
    let segments = Segments::read(process, attached.base, attached.profile)?;
    let tags = table.walk(process)?;
    let group = group.map(|g| g.to_ascii_lowercase());
    let filter = filter.map(|f| f.to_ascii_lowercase());
    let rows: Vec<_> = tags
        .iter()
        .filter(|t| {
            group
                .as_deref()
                .is_none_or(|g| t.group_str().eq_ignore_ascii_case(g))
        })
        .filter(|t| {
            filter
                .as_deref()
                .is_none_or(|f| t.name.to_ascii_lowercase().contains(f))
        })
        .collect();
    let mut out = String::new();
    for t in &rows {
        let root = t
            .root_address(&segments)
            .map(|a| format!("0x{a:X}"))
            .unwrap_or_else(|| "-".into());
        out.push_str(&format!(
            "{}\t0x{:08X}\t{}\t{}\t{root}\n",
            t.index,
            t.handle(),
            t.group_str(),
            t.name
        ));
    }
    match tsv {
        Some(path) => {
            std::fs::write(&path, &out)?;
            println!(
                "{} of {} loaded tags written to {}",
                rows.len(),
                tags.len(),
                path.display()
            );
        }
        None => {
            print!("{out}");
            println!("{} of {} loaded tags", rows.len(), tags.len());
        }
    }
    Ok(())
}

fn string_ids(
    process: &blam_live::Process,
    attached: tagtable::Attached,
    find: Option<String>,
    out: Option<PathBuf>,
) -> Result<()> {
    let ids = StringIds::read(process, attached.base, attached.profile)?;
    println!(
        "{} string ids registered ({})",
        ids.len(),
        attached.profile.label
    );
    if let Some(name) = find {
        match ids.id(&name) {
            Some(id) => println!("{name:?} = 0x{id:08X}"),
            None => println!("{name:?} is not registered in the running game"),
        }
    }
    if let Some(path) = out {
        let doc = serde_json::json!({
            "build": attached.profile.label,
            "measured": format!("live registry read from pid {}", process.pid),
            "note": "Live string_id registry of HaloSimulation_tag_release.dll. Entries are [id, name]; the 2,678 builtin ids carry set bits in the high half, every later registration is sequential from 1068. Names register as tags load, so one mission's set is a lower bound for another's.",
            "count": ids.len(),
            "ids": ids.iter().map(|(k, n)| serde_json::json!([k, n])).collect::<Vec<_>>(),
        });
        std::fs::write(&path, serde_json::to_string(&doc)?)?;
        println!("written to {}", path.display());
    }
    Ok(())
}
