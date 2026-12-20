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
    /// (multiplayer), Forge or Firefight (docs/re/megalo_engine.md). CU4 and CU5.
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
    /// Where the local player in the Master Chief Collection (Halo 3 or Halo 4) is
    /// looking from (`blam_live::mcc`), as JSON: Halo world units, plus the
    /// same camera in Unreal centimetres and degrees for FlyCam. Supports
    /// Halo coordinates (`--goto`, `--yaw`, `--pitch`), Unreal FlyCam
    /// coordinates (`--ue-pos`, `--ue-yaw`, `--ue-pitch`, `--ue-fov`), and
    /// Campaign Evolved's saved `MJOLNIRFlyCam` shot files (`--map`,
    /// `--shots-file`, `--shot`, `--list-shots`, `--save-shot`).
    ///
    /// With `--hold` this places a still camera instead, with no HUD and
    /// no first-person weapon (at the given pose or the player's current
    /// camera if omitted); `--release` hands the view back.
    ///
    /// `--hold --fly` flies the held camera until End is pressed, matching
    /// MJOLNIRFlyCam: WASD move, Space/E rise, C/Q sink, Shift fast, Alt slow,
    /// ] / [ speed, Z/X zoom (R reset FOV), 1-0 / PgDn / PgUp jump saved
    /// shots, mouse or arrows look, F9 print view, F10 save shot.
    Mcc {
        #[arg(long, num_args = 3, allow_negative_numbers = true, value_names = ["X", "Y", "Z"])]
        goto: Option<Vec<f32>>,
        #[arg(long, allow_negative_numbers = true)]
        yaw: Option<f32>,
        /// Degrees, up positive (after the heading).
        #[arg(long, allow_negative_numbers = true)]
        pitch: Option<f32>,
        /// Saved shot number ("1") or name ("overview") from MJOLNIRFlyCam shots JSON.
        #[arg(long, conflicts_with_all = ["release", "goto", "ue_pos"])]
        shot: Option<String>,
        /// Map code for Campaign Evolved saved shots (MJOLNIR_FlyCam_shots_<MAP>.json).
        #[arg(long)]
        map: Option<String>,
        /// Explicit path to a MJOLNIRFlyCam shots JSON file.
        #[arg(long)]
        shots_file: Option<PathBuf>,
        /// Print all saved shots in both Unreal and Halo coordinates without attaching.
        #[arg(long)]
        list_shots: bool,
        /// Save MCC's current view into the Campaign Evolved shots JSON as <REF> (number or name).
        #[arg(long, conflicts_with = "shot")]
        save_shot: Option<String>,
        /// Unreal FlyCam position [x y z] in centimetres.
        #[arg(long, num_args = 3, allow_negative_numbers = true, value_names = ["X", "Y", "Z"], conflicts_with = "goto")]
        ue_pos: Option<Vec<f32>>,
        /// Unreal FlyCam yaw in degrees.
        #[arg(long, allow_negative_numbers = true, conflicts_with = "yaw")]
        ue_yaw: Option<f32>,
        /// Unreal FlyCam pitch in degrees.
        #[arg(long, allow_negative_numbers = true, conflicts_with = "pitch")]
        ue_pitch: Option<f32>,
        /// Unreal horizontal field of view in degrees (converted at `--aspect`).
        #[arg(long, conflicts_with_all = ["fov", "vfov"])]
        ue_fov: Option<f32>,
        /// Viewport aspect ratio used to convert Unreal horizontal FOV <-> MCC vertical FOV.
        #[arg(long, default_value_t = 16.0 / 9.0)]
        aspect: f32,
        /// Optional conversion world-unit delta [dx dy dz] applied during `to_ue` (`sbsp.transform.json`).
        #[arg(long, num_args = 3, allow_negative_numbers = true, value_names = ["DX", "DY", "DZ"])]
        delta: Option<Vec<f32>>,
        /// Optional `*.sbsp.transform.json` file supplying `delta` for Unreal <-> Halo conversion.
        #[arg(long, conflicts_with = "delta")]
        transform: Option<PathBuf>,
        #[arg(long, conflicts_with = "release")]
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
/// (x + delta.x, -(y + delta.y), z + delta.z) times 304.8.
const WU_CM: f32 = 304.8;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct FlyCamShot {
    n: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    x: f32,
    y: f32,
    z: f32,
    pitch: f32,
    yaw: f32,
    roll: f32,
    fov: f32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct FlyCamShotsFile {
    version: u32,
    map: String,
    shots: Vec<FlyCamShot>,
}

impl FlyCamShotsFile {
    fn empty(map: &str) -> Self {
        Self {
            version: 1,
            map: map.to_string(),
            shots: Vec::new(),
        }
    }

    fn decode(text: &str, map: &str) -> Result<Self> {
        if text.trim().is_empty() {
            return Ok(Self::empty(map));
        }
        let mut parsed: Self = serde_json::from_str(text).context("invalid MJOLNIRFlyCam shots JSON")?;
        if parsed.map.is_empty() {
            parsed.map = map.to_string();
        }
        parsed.shots.sort_by_key(|s| s.n);
        Ok(parsed)
    }

    fn encode_pretty_lines(&self) -> String {
        fn num(v: f32) -> String {
            let mut s = format!("{v:.4}");
            if s.contains('.') {
                while s.ends_with('0') {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
            }
            if s == "-0" {
                "0".into()
            } else {
                s
            }
        }
        let mut lines = Vec::with_capacity(self.shots.len());
        for s in &self.shots {
            let mut parts = vec![format!("\"n\": {}", s.n)];
            if let Some(ref name) = s.name {
                let escaped = serde_json::to_string(name).unwrap_or_else(|_| format!("\"{name}\""));
                parts.push(format!("\"name\": {escaped}"));
            }
            parts.push(format!("\"x\": {}", num(s.x)));
            parts.push(format!("\"y\": {}", num(s.y)));
            parts.push(format!("\"z\": {}", num(s.z)));
            parts.push(format!("\"pitch\": {}", num(s.pitch)));
            parts.push(format!("\"yaw\": {}", num(s.yaw)));
            parts.push(format!("\"roll\": {}", num(s.roll)));
            parts.push(format!("\"fov\": {}", num(s.fov)));
            lines.push(format!("    {{{}}}", parts.join(", ")));
        }
        let map_json = serde_json::to_string(&self.map).unwrap_or_else(|_| "\"\"".into());
        let body = if lines.is_empty() {
            String::new()
        } else {
            format!("{}\n", lines.join(",\n"))
        };
        format!("{{\n  \"version\": {},\n  \"map\": {map_json},\n  \"shots\": [\n{body}  ]\n}}\n", self.version)
    }

    fn find(&self, reference: &str) -> Option<&FlyCamShot> {
        if let Ok(n) = reference.parse::<u32>() {
            return self.shots.iter().find(|s| s.n == n);
        }
        self.shots.iter().find(|s| s.name.as_deref() == Some(reference))
    }

    fn neighbour(&self, from: Option<u32>, step: i32) -> Option<&FlyCamShot> {
        if self.shots.is_empty() {
            return None;
        }
        let Some(f) = from else {
            return if step < 0 { self.shots.last() } else { self.shots.first() };
        };
        if step > 0 {
            self.shots.iter().find(|s| s.n > f).or_else(|| self.shots.first())
        } else {
            self.shots.iter().rev().find(|s| s.n < f).or_else(|| self.shots.last())
        }
    }

    fn next_free(&self) -> Option<u32> {
        (1..=99).find(|n| !self.shots.iter().any(|s| s.n == *n))
    }

    fn upsert(&mut self, shot: FlyCamShot) {
        if let Some(existing) = self.shots.iter_mut().find(|s| s.n == shot.n) {
            *existing = shot;
        } else {
            self.shots.push(shot);
            self.shots.sort_by_key(|s| s.n);
        }
    }
}

fn default_shots_dir() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .context("LOCALAPPDATA is not set: pass --shots-file")?;
    Ok(base.join("Meteorite").join("Saved"))
}

fn resolve_shots_path(map: Option<&str>, shots_file: Option<&PathBuf>) -> Result<Option<(PathBuf, String)>> {
    if let Some(path) = shots_file {
        let inferred = map
            .map(|m| m.to_string())
            .or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("MJOLNIR_FlyCam_shots_"))
                    .map(|s| s.to_string())
            })
            .unwrap_or_default();
        return Ok(Some((path.clone(), inferred)));
    }
    if let Some(code) = map {
        let dir = default_shots_dir()?;
        return Ok(Some((dir.join(format!("MJOLNIR_FlyCam_shots_{code}.json")), code.to_string())));
    }
    Ok(None)
}

fn load_shots_file(path: &PathBuf, map: &str) -> Result<FlyCamShotsFile> {
    match std::fs::read_to_string(path) {
        Ok(text) => FlyCamShotsFile::decode(&text, map),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(FlyCamShotsFile::empty(map)),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

fn save_shots_file(path: &PathBuf, data: &FlyCamShotsFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, data.encode_pretty_lines())?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn unreal_to_halo_pos(pos: [f32; 3], delta: [f32; 3]) -> [f32; 3] {
    [
        pos[0] / WU_CM - delta[0],
        -pos[1] / WU_CM - delta[1],
        pos[2] / WU_CM - delta[2],
    ]
}

fn halo_to_unreal_pos(pos: [f32; 3], delta: [f32; 3]) -> [f32; 3] {
    [
        (pos[0] + delta[0]) * WU_CM,
        -(pos[1] + delta[1]) * WU_CM,
        (pos[2] + delta[2]) * WU_CM,
    ]
}

fn resolve_delta(delta: Option<&Vec<f32>>, transform: Option<&PathBuf>) -> Result<[f32; 3]> {
    if let Some(d) = delta {
        return Ok([d[0], d[1], d[2]]);
    }
    if let Some(path) = transform {
        let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
        let val: serde_json::Value = serde_json::from_str(&text).context("invalid transform JSON")?;
        if let Some(arr) = val.get("delta").and_then(|v| v.as_array()) {
            if arr.len() >= 3 {
                return Ok([
                    arr[0].as_f64().unwrap_or(0.0) as f32,
                    arr[1].as_f64().unwrap_or(0.0) as f32,
                    arr[2].as_f64().unwrap_or(0.0) as f32,
                ]);
            }
        }
    }
    Ok([0.0, 0.0, 0.0])
}

struct McCamera {
    goto: Option<Vec<f32>>,
    yaw: Option<f32>,
    pitch: Option<f32>,
    shot: Option<String>,
    map: Option<String>,
    shots_file: Option<PathBuf>,
    list_shots: bool,
    save_shot: Option<String>,
    ue_pos: Option<Vec<f32>>,
    ue_yaw: Option<f32>,
    ue_pitch: Option<f32>,
    ue_fov: Option<f32>,
    aspect: f32,
    delta: Option<Vec<f32>>,
    transform: Option<PathBuf>,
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
        shot,
        map,
        shots_file,
        list_shots,
        save_shot,
        ue_pos,
        ue_yaw,
        ue_pitch,
        ue_fov,
        aspect,
        delta,
        transform,
        hold,
        release,
        fly,
        fov,
        vfov,
    } = c;
    let delta_wu = resolve_delta(delta.as_ref(), transform.as_ref())?;
    let shots_loc = resolve_shots_path(map.as_deref(), shots_file.as_ref())?;

    if list_shots {
        let (path, map_name) = shots_loc
            .as_ref()
            .context("--list-shots requires --map <CODE> or --shots-file <PATH>")?;
        let data = load_shots_file(path, map_name)?;
        let entries: Vec<serde_json::Value> = data
            .shots
            .iter()
            .map(|s| {
                let h = unreal_to_halo_pos([s.x, s.y, s.z], delta_wu);
                serde_json::json!({
                    "n": s.n,
                    "name": s.name,
                    "unreal": { "pos": [s.x, s.y, s.z], "pitch": s.pitch, "yaw": s.yaw, "fov": s.fov },
                    "halo": { "eye": h, "yaw": -s.yaw, "pitch": s.pitch },
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "map": data.map,
                "shots_file": path,
                "shots": entries,
            })
        );
        return Ok(());
    }

    let process = match pid {
        Some(pid) => blam_live::Process::open(pid)?,
        None => blam_live::mcc::attach()?,
    };
    let game = blam_live::mcc::detect_game(&process)?;

    let mut active_shot: Option<FlyCamShot> = None;
    let mut goto_halo = goto.map(|g| [g[0], g[1], g[2]]);
    let mut yaw_deg = yaw;
    let mut pitch_deg = pitch;
    let mut desired_ue_fov = ue_fov;
    let mut hold_effective = hold;

    if let Some(up) = ue_pos {
        goto_halo = Some(unreal_to_halo_pos([up[0], up[1], up[2]], delta_wu));
    }
    if let Some(uy) = ue_yaw {
        yaw_deg = Some(-uy);
    }
    if let Some(up) = ue_pitch {
        pitch_deg = Some(up);
    }
    if let Some(ref shot_ref) = shot {
        let (path, map_name) = shots_loc
            .as_ref()
            .context("--shot requires --map <CODE> or --shots-file <PATH>")?;
        let data = load_shots_file(path, &map_name)?;
        let found = data
            .find(shot_ref)
            .cloned()
            .with_context(|| format!("shot {shot_ref:?} not found in {}", path.display()))?;
        goto_halo = Some(unreal_to_halo_pos([found.x, found.y, found.z], delta_wu));
        yaw_deg = Some(-found.yaw);
        pitch_deg = Some(found.pitch);
        desired_ue_fov = Some(found.fov);
        hold_effective = true;
        active_shot = Some(found);
    }

    let req_fov = desired_ue_fov
        .map(|hfov| blam_live::mcc::fov_setting_for_vertical_in(game, blam_live::mcc::unreal_hfov_to_vertical(hfov, aspect)))
        .or_else(|| vfov.map(|v| blam_live::mcc::fov_setting_for_vertical_in(game, v)))
        .or(fov);
    let setting = blam_live::mcc::fov_setting(&process, req_fov)?;
    let vertical_fov = blam_live::mcc::rendered_vertical_fov_for(game, setting);
    let ue_hfov = blam_live::mcc::vertical_to_unreal_hfov(vertical_fov, aspect);
    let fov_json = serde_json::json!({
        "setting": setting,
        "vertical": vertical_fov,
        "unreal_hfov": ue_hfov,
    });

    if release {
        blam_live::mcc::release_camera(&process)?;
    }
    if hold_effective {
        let current = blam_live::mcc::held_pose(&process)?
            .map(Ok)
            .unwrap_or_else(|| blam_live::mcc::pose(&process));
        let cur_pose = if goto_halo.is_none() || yaw_deg.is_none() || pitch_deg.is_none() {
            Some(current?)
        } else {
            None
        };
        let eye = goto_halo.unwrap_or_else(|| cur_pose.unwrap().eye);
        let y_deg = yaw_deg.unwrap_or_else(|| {
            let l = cur_pose.unwrap().look;
            l[1].atan2(l[0]).to_degrees()
        });
        let p_deg = pitch_deg.unwrap_or_else(|| {
            let l = cur_pose.unwrap().look;
            l[2].clamp(-1.0, 1.0).asin().to_degrees()
        });
        let (yr, pr) = (y_deg.to_radians(), p_deg.to_radians());
        blam_live::mcc::hold_camera(&process, eye, yr, pr)?;
        if fly {
            let loaded_shots = shots_loc
                .as_ref()
                .map(|(p, m)| load_shots_file(p, m))
                .transpose()?;
            return fly_held(&process, game, eye, yr, pr, setting, shots_loc, loaded_shots, delta_wu, aspect);
        }
        let look = [yr.cos() * pr.cos(), yr.sin() * pr.cos(), pr.sin()];
        let ue_out = halo_to_unreal_pos(eye, delta_wu);
        println!(
            "{}",
            serde_json::json!({
                "game": game.name(),
                "held": true,
                "halo": { "eye": eye, "look": look },
                "unreal": { "pos": ue_out, "pitch": p_deg, "yaw": -y_deg },
                "fov": fov_json,
                "shot": active_shot,
            })
        );
        return Ok(());
    }
    if let Some(g) = goto_halo {
        blam_live::mcc::teleport(&process, g)?;
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if let Some(deg) = yaw_deg {
        blam_live::mcc::face(&process, deg.to_radians())?;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if let Some(deg) = pitch_deg {
        blam_live::mcc::tilt(&process, deg.to_radians())?;
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let held = blam_live::mcc::held_pose(&process)?;
    let pose = match held {
        Some(pose) => pose,
        None => blam_live::mcc::pose(&process)?,
    };
    let [lx, ly, lz] = pose.look;
    // Unreal's y runs the other way, so its yaw is Halo's negated.
    let ue_y = (-ly).atan2(lx).to_degrees();
    let ue_p = lz.clamp(-1.0, 1.0).asin().to_degrees();
    let ue_out = halo_to_unreal_pos(pose.eye, delta_wu);

    let mut saved_shot: Option<FlyCamShot> = None;
    if let Some(save_ref) = save_shot {
        let (path, map_name) = shots_loc
            .as_ref()
            .context("--save-shot requires --map <CODE> or --shots-file <PATH>")?;
        let mut data = load_shots_file(path, &map_name)?;
        let (n, name) = if let Ok(num) = save_ref.parse::<u32>() {
            let existing_name = data.find(&save_ref).and_then(|s| s.name.clone());
            (num, existing_name)
        } else if let Some(existing) = data.find(&save_ref) {
            (existing.n, Some(save_ref))
        } else {
            let n = data.next_free().context("all 99 FlyCam shot slots are full")?;
            (n, Some(save_ref))
        };
        let entry = FlyCamShot {
            n,
            name,
            x: ue_out[0],
            y: ue_out[1],
            z: ue_out[2],
            pitch: ue_p,
            yaw: ue_y,
            roll: 0.0,
            fov: ue_hfov,
        };
        data.upsert(entry.clone());
        save_shots_file(path, &data)?;
        saved_shot = Some(entry);
    }

    println!(
        "{}",
        serde_json::json!({
            "game": game.name(),
            "halo": { "eye": pose.eye, "look": pose.look, "origin": pose.origin },
            "unreal": { "pos": ue_out, "pitch": ue_p, "yaw": ue_y },
            "fov": fov_json,
            "held": held.is_some(),
            "shot": saved_shot.or(active_shot),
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

/// Fly MCC's held camera with keyboard, mouse look, FOV zoom, and saved
/// Campaign Evolved `MJOLNIRFlyCam` shot recall/saving (`LiveCommand::Mcc`).
#[allow(clippy::too_many_arguments)]
fn fly_held(
    process: &blam_live::Process,
    game: blam_live::mcc::MccGame,
    mut eye: [f32; 3],
    mut yaw: f32,
    mut pitch: f32,
    mut cur_fov: f32,
    shots_loc: Option<(PathBuf, String)>,
    mut shots_data: Option<FlyCamShotsFile>,
    delta_wu: [f32; 3],
    aspect: f32,
) -> Result<()> {
    use std::time::{Duration, Instant};
    const W: i32 = 0x57;
    const A: i32 = 0x41;
    const S: i32 = 0x53;
    const D: i32 = 0x44;
    const E: i32 = 0x45;
    const Q: i32 = 0x51;
    const C: i32 = 0x43;
    const Z: i32 = 0x5A;
    const X: i32 = 0x58;
    const R: i32 = 0x52;
    const SPACE: i32 = 0x20;
    const SHIFT: i32 = 0x10;
    const LALT: i32 = 0xA4;
    const PGUP: i32 = 0x21;
    const PGDN: i32 = 0x22;
    const LEFT: i32 = 0x25;
    const UP: i32 = 0x26;
    const RIGHT: i32 = 0x27;
    const DOWN: i32 = 0x28;
    const END: i32 = 0x23;
    const F9: i32 = 0x78;
    const F10: i32 = 0x79;
    const FASTER: i32 = 0xDD; // ]
    const SLOWER: i32 = 0xDB; // [
    let d = blam_live::mcc::held_director(process)?;
    let slot = blam_live::mcc::control_slot(process)?;
    let origin_off = game.biped_origin_offset();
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
    write_angles(process, yaw, pitch)?;
    let mut written = (yaw, pitch);
    let planted = blam_live::mcc::player_object(process)
        .ok()
        .and_then(|o| process.read(o + origin_off, 12).ok().map(|b| (o, b)));
    let mut speed: f32 = 2.0;
    let (mut f9, mut f10, mut faster, mut slower) = (false, false, false, false);
    let (mut pgup, mut pgdn, mut r_prev) = (false, false, false);
    let mut digits_prev = [false; 10];
    let mut active_shot_n: Option<u32> = None;
    eprintln!("flying MCC ({}) camera: WASD move, Space/E up, C/Q down, Z/X zoom, R reset FOV, 1-0/PgDn/PgUp shots, ] [ speed, F9 print, F10 save shot, End stop", game.name());
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(8));
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        let Ok(seen) = angles(process) else { break };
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

            let zoom = axis(X, Z);
            if zoom.abs() > 0.0 {
                cur_fov = (cur_fov * (0.9 * zoom * dt).exp()).clamp(5.0, 150.0);
                let _ = blam_live::mcc::fov_setting(process, Some(cur_fov));
            }
            if edge(keys::down(R), &mut r_prev) {
                cur_fov = 78.0;
                let _ = blam_live::mcc::fov_setting(process, Some(cur_fov));
                eprintln!("fov reset {cur_fov:.1}");
            }

            let mut jump_to: Option<FlyCamShot> = None;
            if let Some(ref data) = shots_data {
                for slot_idx in 0..10usize {
                    let vk = if slot_idx == 9 { 0x30 } else { 0x31 + slot_idx as i32 };
                    if edge(keys::down(vk), &mut digits_prev[slot_idx]) {
                        let ref_str = (slot_idx + 1).to_string();
                        if let Some(s) = data.find(&ref_str) {
                            jump_to = Some(s.clone());
                        }
                    }
                }
                if edge(keys::down(PGDN), &mut pgdn) {
                    if let Some(s) = data.neighbour(active_shot_n, 1) {
                        jump_to = Some(s.clone());
                    }
                }
                if edge(keys::down(PGUP), &mut pgup) {
                    if let Some(s) = data.neighbour(active_shot_n, -1) {
                        jump_to = Some(s.clone());
                    }
                }
            }
            if let Some(s) = jump_to {
                eye = unreal_to_halo_pos([s.x, s.y, s.z], delta_wu);
                yaw = (-s.yaw).to_radians();
                pitch = s.pitch.to_radians();
                cur_fov = blam_live::mcc::fov_setting_for_vertical_in(
                    game,
                    blam_live::mcc::unreal_hfov_to_vertical(s.fov, aspect),
                )
                .clamp(5.0, 150.0);
                let _ = blam_live::mcc::fov_setting(process, Some(cur_fov));
                active_shot_n = Some(s.n);
                eprintln!("shot {}: {} ({:.1} deg FOV)", s.n, s.name.as_deref().unwrap_or(""), cur_fov);
            }

            if edge(keys::down(F9), &mut f9) {
                println!("{}", view_line(eye, yaw, pitch));
            }
            if edge(keys::down(F10), &mut f10) {
                if let (Some((ref path, ref map_name)), Some(ref mut data)) = (&shots_loc, &mut shots_data) {
                    if let Some(n) = data.next_free() {
                        let ue = halo_to_unreal_pos(eye, delta_wu);
                        let vf = blam_live::mcc::rendered_vertical_fov_for(game, cur_fov);
                        let hfov = blam_live::mcc::vertical_to_unreal_hfov(vf, aspect);
                        let s = FlyCamShot {
                            n,
                            name: None,
                            x: ue[0],
                            y: ue[1],
                            z: ue[2],
                            pitch: pitch.to_degrees(),
                            yaw: -yaw.to_degrees(),
                            roll: 0.0,
                            fov: hfov,
                        };
                        data.upsert(s);
                        let _ = save_shots_file(path, data);
                        active_shot_n = Some(n);
                        eprintln!("saved shot {n} -> {}", path.display());
                    } else {
                        eprintln!("all 99 shot slots are full in {}", map_name);
                    }
                }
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
            let _ = process.write(*o + origin_off, b);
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
        shot,
        map,
        shots_file,
        list_shots,
        save_shot,
        ue_pos,
        ue_yaw,
        ue_pitch,
        ue_fov,
        aspect,
        delta,
        transform,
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
                shot,
                map,
                shots_file,
                list_shots,
                save_shot,
                ue_pos,
                ue_yaw,
                ue_pitch,
                ue_fov,
                aspect,
                delta,
                transform,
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

/// One reversible byte-patch site in `HaloSimulation_tag_release.dll`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EnginePatchSite {
    rva: u64,
    shipped: &'static [u8],
    skipped: &'static [u8],
    what: &'static str,
}

/// Build-specific RVAs and byte patches for `mjolnir live engine`
/// (`docs/re/megalo_engine.md`).
#[derive(Debug, Clone, Copy)]
struct EngineOffsets {
    name: &'static str,
    /// The sim thread's TLS block holds a pointer to the game-engine globals here.
    tls_engine_globals: u64,
    /// The running engine's index in the globals.
    engine_index: u64,
    /// The score block: 16 players of 8 bytes, then 8 teams of 8 bytes.
    scores: u64,
    /// `game_engines[5]`: slot 0 empty, then one engine object per index.
    engine_table: u64,
    /// Campaign-path engine-index `mov` instruction inside the load-map handler.
    launch_engine_mov: u64,
    /// Byte offset of the immediate engine index within `launch_engine_bytes`.
    launch_engine_imm_offset: usize,
    launch_engine_bytes: &'static [u8],
    /// The map-variant gate on a multiplayer session launch.
    map_variant_gate: &'static [EnginePatchSite],
    /// The game engine's zone-set handler reset branch.
    map_variant_reset: &'static [EnginePatchSite],
    /// `(index, name, engine object RVA, vtable RVA)`.
    engines: [(u32, &'static str, u64, u64); 4],
}

const ENGINE_CU4: EngineOffsets = EngineOffsets {
    name: "CU4",
    tls_engine_globals: 0x38,
    engine_index: 0x846c,
    scores: 0x32c0,
    engine_table: 0xbd5210,
    // In load-map handler (`0xf650`): `mov r8d, 3` feeding `0x21c4f0`.
    launch_engine_mov: 0xf6db,
    launch_engine_imm_offset: 2,
    launch_engine_bytes: &[0x41, 0xb8, 0x03, 0x00, 0x00, 0x00],
    map_variant_gate: &[
        // Session readiness (0x55a2a0), mask 0x8001813e0 -> 0x8000813e0 (drop bit 20).
        EnginePatchSite {
            rva: 0x55af56,
            shipped: &[0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00],
            skipped: &[0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00],
            what: "session readiness: map variant not required",
        },
        // Options from session (0x55e1c0): `je 0x55e8fa` -> `je 0x55e8fd`.
        EnginePatchSite {
            rva: 0x55e8c7,
            shipped: &[0x74, 0x31],
            skipped: &[0x74, 0x34],
            what: "options builder: no map variant is not a failure",
        },
        // In-game session step (0x55c730) -> 0x45b160: same bit-20 edit.
        EnginePatchSite {
            rva: 0x45b1a3,
            shipped: &[0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00],
            skipped: &[0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00],
            what: "in-game parameter check: map variant not required",
        },
    ],
    // Zone-set handler (`0x2ad2d0`): `je 0x2ad31a` -> `jmp 0x2ad31a`.
    map_variant_reset: &[EnginePatchSite {
        rva: 0x2ad2e2,
        shipped: &[0x74, 0x36],
        skipped: &[0xeb, 0x36],
        what: "zone-set switch: map variant kept",
    }],
    engines: [
        (1, "sandbox (Forge)", 0xbd52d0, 0x85d740),
        (2, "Megalo (multiplayer)", 0xc7a7b8, 0x85dae8),
        (3, "campaign", 0x9cbdc0, 0x855b48),
        (4, "survival (Firefight)", 0x9b1f78, 0x845388),
    ],
};

const ENGINE_CU5: EngineOffsets = EngineOffsets {
    name: "CU5",
    tls_engine_globals: 0x38,
    engine_index: 0x846c,
    scores: 0x32c0,
    engine_table: 0xba2460,
    // In load-map handler (`0xfc10`): `mov edx, 3` feeding `0x220830` when `[rbx+0x5b] == 3`.
    launch_engine_mov: 0xfdff,
    launch_engine_imm_offset: 1,
    launch_engine_bytes: &[0xba, 0x03, 0x00, 0x00, 0x00],
    map_variant_gate: &[
        // Load-map handler (`0xfc30`): skip CU5's `case 2` Megalo overrides (`je 0x10000fee0` -> 6-byte NOP).
        EnginePatchSite {
            rva: 0xfe20,
            shipped: &[0x0f, 0x84, 0xba, 0x00, 0x00, 0x00],
            skipped: &[0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00],
            what: "map load: skip campaign-struct Megalo overrides",
        },
        // Session readiness (`0x55b980`), 32-bit mask `0x80060be0` -> `0x80020be0` (drop bit 18).
        EnginePatchSite {
            rva: 0x55c686,
            shipped: &[0xb8, 0xe0, 0x0b, 0x06, 0x80],
            skipped: &[0xb8, 0xe0, 0x0b, 0x02, 0x80],
            what: "session readiness: map variant not required",
        },
        // Options from session (`0x560440`): `je 0x560945` -> `je 0x560948`.
        EnginePatchSite {
            rva: 0x56090f,
            shipped: &[0x74, 0x34],
            skipped: &[0x74, 0x37],
            what: "options builder: no map variant is not a failure",
        },
        // In-game session step (`0x469980`): `mov edx, 0x80060be0` -> `0x80020be0` (drop bit 18).
        EnginePatchSite {
            rva: 0x4699cf,
            shipped: &[0xba, 0xe0, 0x0b, 0x06, 0x80],
            skipped: &[0xba, 0xe0, 0x0b, 0x02, 0x80],
            what: "in-game parameter check: map variant not required",
        },
    ],
    // Zone-set handler (`0x29bf30` / entry `0x29c7c0`): `je 0x29c80a` -> `jmp 0x29c80a`.
    map_variant_reset: &[EnginePatchSite {
        rva: 0x29c7d2,
        shipped: &[0x74, 0x36],
        skipped: &[0xeb, 0x36],
        what: "zone-set switch: map variant kept",
    }],
    engines: [
        (1, "sandbox (Forge)", 0xba84a8, 0x869a28),
        (2, "Megalo (multiplayer)", 0xc46bd8, 0x869dd8),
        (3, "campaign", 0x9d1578, 0x85ec80),
        (4, "survival (Firefight)", 0x9b8660, 0x840c00),
    ],
};

fn engine_offsets(profile: &tagtable::Profile) -> Result<&'static EngineOffsets> {
    // Hotfixes can retain the CU label even when engine code moves.
    if profile
        .dll_sha256
        .eq_ignore_ascii_case(tagtable::CU5.dll_sha256)
    {
        Ok(&ENGINE_CU5)
    } else if profile
        .dll_sha256
        .eq_ignore_ascii_case(tagtable::CU4.dll_sha256)
    {
        Ok(&ENGINE_CU4)
    } else {
        anyhow::bail!(
            "no verified engine diagnostic offsets for {}",
            profile.label
        );
    }
}

fn engine(
    process: &blam_live::Process,
    attached: tagtable::Attached,
    launch: Option<u8>,
    gate: Option<&str>,
    reset: Option<&str>,
) -> Result<()> {
    use blam_live::tagtable::Memory;
    let offsets = engine_offsets(attached.profile)?;
    let base = attached.base;
    let mov = base + offsets.launch_engine_mov;
    let now = process.read(mov, offsets.launch_engine_bytes.len())?;
    let mut expect = offsets.launch_engine_bytes.to_vec();
    let launch_now = now[offsets.launch_engine_imm_offset];
    expect[offsets.launch_engine_imm_offset] = launch_now;
    if now != expect || !(1..=4).contains(&launch_now) {
        anyhow::bail!(
            "the load-map handler's bytes at +{:#x} are {} — not the {} `mov`",
            offsets.launch_engine_mov,
            now.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
            offsets.name,
        );
    }
    if let Some(n) = launch {
        process.write_code(mov + offsets.launch_engine_imm_offset as u64, &[n])?;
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
        (offsets.map_variant_gate, gate, "map-variant gate"),
        (offsets.map_variant_reset, reset, "map-variant reset"),
    ];
    for (patches, choice, label) in sets {
        for site in patches {
            let rva = site.rva;
            let now = process.read(base + rva, site.shipped.len())?;
            let state = if now == site.shipped {
                "kept (as shipped)"
            } else if now == site.skipped {
                "SKIPPED"
            } else {
                anyhow::bail!(
                    "bytes at +{rva:#x} are neither the shipped nor the patched form: {now:02x?}"
                );
            };
            match choice {
                Some("skip") if now != site.skipped => {
                    process.write_code(base + rva, site.skipped)?;
                    println!("{label} +{rva:#x}: skipped ({})", site.what);
                }
                Some("keep") if now != site.shipped => {
                    process.write_code(base + rva, site.shipped)?;
                    println!("{label} +{rva:#x}: restored ({})", site.what);
                }
                _ => println!("{label} +{rva:#x}: {state} ({})", site.what),
            }
        }
    }
    let gs = GameState::attach(process)?;
    println!("sim thread {} TLS block {:#x}", gs.tid, gs.block);
    // The table is static: check it first, so a wrong reading of the globals
    // cannot be mistaken for a wrong table.
    for (i, name, object, vtable) in offsets.engines {
        let at = process.u64(base + offsets.engine_table + 8 * u64::from(i))?;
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
    let globals = process.u64(gs.block + offsets.tls_engine_globals)?;
    println!("game engine globals {globals:#x}");
    if globals == 0 {
        println!("  none allocated (no game in progress)");
        return Ok(());
    }
    let index = process.u32(globals + offsets.engine_index)?;
    let name = offsets
        .engines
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
        let s = row(offsets.scores + 0x80 + t * 8)?;
        println!("team {t} score {} / {}, rounds won {}", s[0], s[1], s[2]);
    }
    for p in 0..4u64 {
        let s = row(offsets.scores + p * 8)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flycam_shots_json_roundtrips_and_resolves_by_number_or_name() {
        let raw = r#"{
  "version": 1,
  "map": "RVW",
  "shots": [
    {"n": 1, "name": "overview", "x": 27085.6745, "y": 16206.6545, "z": 1045.7546, "pitch": -9.0358, "yaw": -118.5945, "roll": 0, "fov": 78.18},
    {"n": 7, "x": 22747.9449, "y": 49686.5904, "z": 2580.801, "pitch": -10.1179, "yaw": -77.3751, "roll": 0, "fov": 76.5683}
  ]
}"#;
        let doc = FlyCamShotsFile::decode(raw, "RVW").unwrap();
        assert_eq!(doc.shots.len(), 2);
        assert_eq!(doc.find("overview").unwrap().n, 1);
        assert_eq!(doc.find("7").unwrap().n, 7);
        assert_eq!(doc.neighbour(Some(1), 1).unwrap().n, 7);
        assert_eq!(doc.neighbour(Some(1), -1).unwrap().n, 7);
        let reencoded = doc.encode_pretty_lines();
        let reparsed = FlyCamShotsFile::decode(&reencoded, "RVW").unwrap();
        assert_eq!(reparsed, doc);
    }

    #[test]
    fn unreal_halo_coordinate_roundtrip_respects_delta() {
        let halo = [123.079f32, 88.365, 9.261];
        let delta = [10.0, -5.0, 2.0];
        let ue = halo_to_unreal_pos(halo, delta);
        let back = unreal_to_halo_pos(ue, delta);
        for (a, b) in halo.iter().zip(back.iter()) {
            assert!((a - b).abs() < 1e-4, "halo={halo:?} back={back:?}");
        }
    }

    #[test]
    fn engine_offsets_select_cu4_and_cu5_and_validate_patches() {
        let cu4 = engine_offsets(&tagtable::CU4).expect("CU4 offsets");
        let cu5 = engine_offsets(&tagtable::CU5).expect("CU5 offsets");
        assert_eq!(cu4.name, "CU4");
        assert_eq!(cu5.name, "CU5");

        for off in [cu4, cu5] {
            assert_eq!(off.tls_engine_globals, 0x38);
            assert_eq!(off.engine_index, 0x846c);
            assert_eq!(off.scores, 0x32c0);
            assert_eq!(off.launch_engine_bytes[off.launch_engine_imm_offset], 3);
            assert_eq!(off.map_variant_reset.len(), 1);
            for site in off.map_variant_gate.iter().chain(off.map_variant_reset.iter()) {
                assert_eq!(site.shipped.len(), site.skipped.len(), "{}", site.what);
                assert_ne!(site.shipped, site.skipped, "{}", site.what);
            }
            for (expected_idx, (_, _, obj, vt)) in (1u32..=4).zip(off.engines.iter()) {
                let actual_idx = off.engines[(expected_idx - 1) as usize].0;
                assert_eq!(actual_idx, expected_idx);
                assert_ne!(*obj, 0);
                assert_ne!(*vt, 0);
            }
        }

        // CU4 gate has 3 sites and drops bit 20 (0x10_0000) in 64-bit movabs masks.
        assert_eq!(cu4.map_variant_gate.len(), 3);
        assert_eq!(cu4.map_variant_gate[0].shipped[4] ^ cu4.map_variant_gate[0].skipped[4], 0x10);
        assert_eq!(cu4.map_variant_gate[2].shipped[4] ^ cu4.map_variant_gate[2].skipped[4], 0x10);
        // CU5 gate adds 0xfe20 (`case 2` Megalo override skip) and drops bit 18 (0x04_0000) in 32-bit mov masks.
        assert_eq!(cu5.map_variant_gate.len(), 4);
        assert_eq!(cu5.map_variant_gate[0].rva, 0xfe20);
        assert_eq!(cu5.map_variant_gate[1].shipped[3] ^ cu5.map_variant_gate[1].skipped[3], 0x04);
        assert_eq!(cu5.map_variant_gate[3].shipped[3] ^ cu5.map_variant_gate[3].skipped[3], 0x04);
        // Both zone-set resets convert `je +0x36` (0x74) -> `jmp +0x36` (0xeb).
        assert_eq!(cu4.map_variant_reset[0].shipped, &[0x74, 0x36]);
        assert_eq!(cu4.map_variant_reset[0].skipped, &[0xeb, 0x36]);
        assert_eq!(cu5.map_variant_reset[0].shipped, &[0x74, 0x36]);
        assert_eq!(cu5.map_variant_reset[0].skipped, &[0xeb, 0x36]);

        assert!(engine_offsets(&tagtable::CU5_HOTFIX).is_err());
        for mut unknown in [tagtable::CU4, tagtable::CU5] {
            unknown.dll_sha256 = "0000";
            assert!(engine_offsets(&unknown).is_err());
        }
    }
}
