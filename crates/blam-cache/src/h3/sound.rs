//! An MCC Halo 3 map's sound, staged as the Halo 2 stager stages one
//! (`crate::h2::sound`: `sounds_out/sounds.json` and `sounds_out/sounds/`),
//! so tools/level/build_ce_sounds.py, `gen_ce_level.py --sounds` and
//! MJOLNIRLevelLoader play it with no Halo 3 code of their own: the BSP's
//! background loops by cluster, the sound scenery, the loops placed objects
//! carry, and one-shots asked for by id ([`Sounds::sound`]).
//!
//! The samples are not in the maps. MCC keeps every Halo 3 sound in FMOD
//! banks beside the maps' folder (`halo3/fmod/pc/sfx.fsb`, one bank per
//! language for dialogue), each an FSB5 file with a `.info` index beside
//! it: 0x118 bytes an entry, in subsong order, `u32 id, u32 size, u32
//! channels, u32 2, 8 bytes, 256-byte source path`. A sound's permutations
//! name their entries by that id. Banks are FMOD's own Vorbis, which only
//! vgmstream decodes; it runs as an external program (`MJ_VGMSTREAM`, or
//! `vgmstream-cli` on the PATH) and writes 16-bit WAV.
//!
//! Layouts, measured on guardian and zanzibar (MCC moved several fields
//! against the Xbox build):
//!
//! - `snd!` (0x24): flags u16 0x00, class i8 0x02, pitch range count i8
//!   0x03, codec index i16 0x04, first pitch range i16 0x06, playback index
//!   i16 0x0C, scale index i16 0x0E, maximum play time ms i32 0x14, the
//!   resource handle 0x18. Its indices are into the map's one `ugh!`.
//! - `ugh!`: a u32 first, then blocks: codecs 0x04 (3 bytes), playback
//!   parameters 0x10 (0x44: minimum and maximum distance 0x0C and 0x10,
//!   gain dB 0x1C, pitch bounds i16 x 2 in cents 0x24), scale modifiers
//!   0x1C, import names 0x28, pitch parameters 0x34, pitch ranges 0x40 (0x0C:
//!   u32 at 0x08, the first permutation in its low 20 bits and the count in
//!   the next 6), permutations 0x4C (0x14: the Xbox build's 16 bytes, then
//!   the bank entry's id at 0x10).
//! - `lsnd` (0x40): minimum and maximum distance 0x0C and 0x10, tracks 0x28
//!   (0x90: gain dB 0x08, fade in and out 0x0C and 0x10, start / loop / end
//!   / alternate loop / alternate end references 0x14, 0x24, 0x34, 0x44,
//!   0x54), detail sounds 0x34 (0x3C: sound 0x04, random period bounds
//!   0x14, yaw / pitch / distance bounds 0x24, 0x2C, 0x34).
//! - An object's attachments at 0xBC (0x20: reference 0x00, marker string
//!   id 0x10, primary scale string id 0x18): sound scenery (`ssce`) holds
//!   its loop there.
//! - Scenario sound scenery +0x180 (0x70 each: palette i16 0x00, position
//!   0x08, rotation 0x14, distance override bounds 0x5C and 0x60) from the
//!   palette +0x18C; placed scenery +0xB4 (0xB4), machines +0x138 (0x88) and
//!   crates +0x5BC (0xB0) with their palettes 12 bytes on.
//! - `sbsp`: background sound palette +0x118 (0x54: name string id 0x00,
//!   sound environment reference 0x04, the `lsnd` 0x1C, an inside-cluster
//!   loop 0x2C, cutoff distance 0x3C); clusters +0xC4 (0x118: bounds 0x00,
//!   background sound index i16 0x1C). Guardian's 26 clusters name its two
//!   (outdoor, under the canopy), zanzibar's its six.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::h3::{Cache, Group, Struct, Tag};
use crate::Error;

const UGH: Group = Group::new(b"ugh!");
const LSND: Group = Group::new(b"lsnd");
const SND: Group = Group::new(b"snd!");
const SNDE: Group = Group::new(b"snde");
/// The banks, searched in this order for a permutation's id.
const BANKS: [&str; 2] = ["sfx.fsb", "english.fsb"];

/// dB to a linear gain.
fn linear(db: f32) -> f32 {
    if db.is_finite() { 10f32.powf(db / 20.0) } else { 1.0 }
}

/// A name as ce_sounds.py's `safe` makes it.
fn safe(path: &str) -> String {
    path.replace(['\\', ' ', '.'], "_").to_lowercase()
}

/// A bank's `.info`: each entry's id to (subsong, 1-based; source path).
pub fn bank_index(info: &[u8]) -> HashMap<u32, (usize, String)> {
    info.chunks_exact(0x118)
        .enumerate()
        .map(|(i, e)| {
            let id = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let p = &e[0x18..];
            let n = p.iter().position(|&c| c == 0).unwrap_or(p.len());
            (id, (i + 1, String::from_utf8_lossy(&p[..n]).into_owned()))
        })
        .collect()
}

/// 16-bit PCM WAV: (rate, channels, samples).
fn read_wav(bytes: &[u8]) -> Option<(u32, u16, Vec<i16>)> {
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut fmt, mut data) = (12usize, None, None);
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = bytes.get(at + 8..(at + 8 + size).min(bytes.len()))?;
        match id {
            b"fmt " if body.len() >= 16 => {
                let channels = u16::from_le_bytes([body[2], body[3]]);
                let rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                let bits = u16::from_le_bytes([body[14], body[15]]);
                fmt = (bits == 16).then_some((rate, channels));
            }
            b"data" => data = Some(body.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()),
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    let (rate, channels) = fmt?;
    Some((rate, channels, data?))
}

/// Four or six channels (quad: front left, front right, rear left, rear
/// right; 5.1: front left, right, centre, LFE, rear left, right) folded to
/// stereo, which the level's sound player takes; mono and stereo as they
/// are.
fn to_stereo(samples: Vec<i16>, channels: u16) -> (Vec<i16>, u16) {
    let n = channels as usize;
    if n <= 2 {
        return (samples, channels);
    }
    let mut out = Vec::with_capacity(samples.len() / n * 2);
    for f in samples.chunks_exact(n) {
        let v = |k: usize| f.get(k).copied().unwrap_or(0) as f32;
        let (l, r) = match n {
            6 => (v(0) + 0.707 * v(2) + 0.707 * v(4), v(1) + 0.707 * v(2) + 0.707 * v(5)),
            _ => {
                let (mut l, mut r) = (0.0, 0.0);
                for k in 0..n {
                    if k % 2 == 0 { l += v(k) } else { r += v(k) }
                }
                (l, r)
            }
        };
        let scale = 2.0 / n as f32;
        out.push((l * scale).round().clamp(-32768.0, 32767.0) as i16);
        out.push((r * scale).round().clamp(-32768.0, 32767.0) as i16);
    }
    (out, 2)
}

fn wav(pcm: &[i16], rate: u32, channels: u16) -> Vec<u8> {
    let data = (pcm.len() * 2) as u32;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * channels as u32 * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for s in pcm {
        out.extend(s.to_le_bytes());
    }
    out
}

/// Where tools/voice/fsb_clips.py looks for vgmstream by default.
const VOICE_TOOLS_VGMSTREAM: &str = r"D:\hce-voice\tools\vgmstream\vgmstream-cli.exe";

/// The vgmstream command line program: `MJ_VGMSTREAM`, else on the PATH,
/// else where the voice tools keep it.
fn vgmstream() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("MJ_VGMSTREAM").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let exe = if cfg!(windows) { "vgmstream-cli.exe" } else { "vgmstream-cli" };
    std::env::var_os("PATH")
        .and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(exe)).find(|p| p.is_file()))
        .or_else(|| Some(PathBuf::from(VOICE_TOOLS_VGMSTREAM)).filter(|p| cfg!(windows) && p.is_file()))
}

/// One bank: its file and index.
struct Bank {
    path: PathBuf,
    index: HashMap<u32, (usize, String)>,
}

/// A permutation as decoded.
struct Pcm {
    rate: u32,
    channels: u16,
    samples: Vec<i16>,
}

/// The map's sound as it is staged: every `snd!` asked for written once,
/// every `lsnd` read once.
pub struct Sounds<'c> {
    out: PathBuf,
    banks: Vec<Bank>,
    tool: Option<PathBuf>,
    gestalt: Option<Struct<'c>>,
    /// Each sound class: (maximum sounds per tag, minimum and maximum
    /// distance), which a sound's playback falls back to.
    classes: Vec<(i16, f32, f32)>,
    zones: Vec<Value>,
    sound_environments: BTreeMap<String, Value>,
    sounds: BTreeMap<String, Value>,
    loops: BTreeMap<String, Value>,
    emitters: Vec<Value>,
    background: Vec<String>,
    pub notes: Vec<String>,
}

impl<'c> Sounds<'c> {
    /// `out` is the staging's `sounds_out`; the banks are looked for in
    /// `fmod/pc` beside the maps' folder, or in `MJ_H3_FMOD`.
    pub fn new(cache: &'c Cache, out: &Path) -> Sounds<'c> {
        let mut notes = Vec::new();
        let dir = std::env::var_os("MJ_H3_FMOD").map(PathBuf::from).unwrap_or_else(|| {
            cache.map.path.parent().and_then(Path::parent).map(|p| p.join("fmod").join("pc")).unwrap_or_default()
        });
        let mut banks = Vec::new();
        for name in BANKS {
            let path = dir.join(name);
            match std::fs::read(dir.join(format!("{name}.info"))) {
                Ok(info) => banks.push(Bank { path, index: bank_index(&info) }),
                Err(e) => notes.push(format!("sound bank {}: {e}", path.display())),
            }
        }
        let tool = vgmstream();
        if tool.is_none() {
            notes.push("vgmstream-cli not found (set MJ_VGMSTREAM): no Halo 3 sound decoded".into());
        }
        let gestalt = cache.first(UGH).map(|t| t.root);
        if gestalt.is_none() {
            notes.push("no sound gestalt (ugh!) in the map".into());
        }
        // Sound classes (`sncl`, 0x98 each): maximum sounds per tag i16
        // 0x00, minimum and maximum distance 0x3C and 0x40. The gains in
        // the MCC tag (-64 dB on the ambient classes at 0x10) do not read
        // as the Xbox build's and are left out.
        let classes = cache
            .first(Group::new(b"sncl"))
            .map(|c| c.root.block(0, 0x98).iter().map(|e| (e.i16(0), e.f32(0x3C), e.f32(0x40))).collect())
            .unwrap_or_default();
        Sounds {
            classes,
            out: out.to_path_buf(),
            banks,
            tool,
            gestalt,
            zones: Vec::new(),
            sound_environments: BTreeMap::new(),
            sounds: BTreeMap::new(),
            loops: BTreeMap::new(),
            emitters: Vec::new(),
            background: Vec::new(),
            notes,
        }
    }

    fn clean(v: f32, default: f32) -> f32 {
        if v.is_finite() { v } else { default }
    }

    /// Record a `snde` acoustic reverb preset into `sound_environments`.
    pub fn sound_env(&mut self, tag: &Tag<'c>) -> String {
        let path = tag.name().to_string();
        if self.sound_environments.contains_key(&path) {
            return path;
        }
        let r = tag.root;
        self.sound_environments.insert(
            path.clone(),
            json!({
                "tag_path": path,
                "room_intensity": Self::clean(r.f32(0x00), 0.0),
                "room_intensity_hf": Self::clean(r.f32(0x04), 0.0),
                "decay_time": Self::clean(r.f32(0x0C), 1.49),
                "decay_hf_ratio": Self::clean(r.f32(0x10), 0.83),
                "reflections_intensity": Self::clean(r.f32(0x14), 0.0),
                "reflections_delay": Self::clean(r.f32(0x18), 0.007),
                "reverb_intensity": Self::clean(r.f32(0x1C), 0.0),
                "reverb_delay": Self::clean(r.f32(0x20), 0.011),
                "diffusion": Self::clean(r.f32(0x24), 100.0),
                "density": Self::clean(r.f32(0x28), 100.0),
                "hf_reference": Self::clean(r.f32(0x2C), 5000.0),
            }),
        );
        path
    }

    /// The bank entries (bank, subsong, source path) of a `snd!`'s
    /// permutations, every pitch range's in order.
    pub fn permutations(&self, tag: &Tag<'_>) -> Vec<(usize, usize, String)> {
        let Some(g) = self.gestalt else { return Vec::new() };
        let root = tag.root;
        let ranges = g.block(0x40, 0x0C);
        let perms = g.block(0x4C, 0x14);
        let first = root.i16(0x06).max(0) as usize;
        let mut out = Vec::new();
        for r in first..first + root.u8(0x03).max(1) as usize {
            let Some(range) = ranges.get(r) else { continue };
            let info = range.u32(0x08);
            let (p0, n) = ((info & 0xF_FFFF) as usize, ((info >> 20) & 0x3F) as usize);
            for p in p0..p0 + n {
                let Some(perm) = perms.get(p) else { continue };
                let id = perm.u32(0x10);
                if let Some((b, (sub, path))) =
                    self.banks.iter().enumerate().find_map(|(b, bank)| bank.index.get(&id).map(|e| (b, e)))
                {
                    out.push((b, *sub, path.clone()));
                }
            }
        }
        out
    }

    fn decode(&mut self, bank: usize, subsong: usize, scratch: &Path) -> Option<Pcm> {
        let tool = self.tool.as_ref()?;
        let path = &self.banks[bank].path;
        let out = Command::new(tool)
            .arg("-s")
            .arg(subsong.to_string())
            .arg("-o")
            .arg(scratch)
            .arg(path)
            .output()
            .ok()?;
        if !out.status.success() {
            self.notes.push(format!("vgmstream failed on subsong {subsong} of {}", path.display()));
            return None;
        }
        let bytes = std::fs::read(scratch).ok()?;
        let (rate, channels, samples) = read_wav(&bytes)?;
        let (samples, channels) = to_stereo(samples, channels);
        Some(Pcm { rate, channels, samples })
    }

    /// Stage a `snd!`: as a loop (its permutations joined into one
    /// `<name>_loop.wav`, as the Halo 2 stager does) or as one-shots (one
    /// `<name>_v<k>.wav` a permutation). Its path, or `None` with a note.
    pub fn sound(&mut self, tag: &Tag<'_>, looped: bool) -> Option<String> {
        let path = tag.name().to_string();
        if let Some(e) = self.sounds.get(&path) {
            if !looped || e.get("loop").is_some() {
                return Some(path);
            }
        }
        let g = self.gestalt?;
        let root = tag.root;
        let entries = self.permutations(tag);
        if entries.is_empty() {
            self.notes.push(format!("{path}: no permutation in the sound banks"));
            return None;
        }
        let dir = self.out.join("sounds");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.notes.push(format!("{}: {e}", dir.display()));
            return None;
        }
        let name = safe(&path);
        let scratch = dir.join(format!("{name}.decode.wav"));
        let mut read = Vec::new();
        for (bank, sub, _) in &entries {
            if let Some(p) = self.decode(*bank, *sub, &scratch) {
                read.push(p);
            }
        }
        let _ = std::fs::remove_file(&scratch);
        let Some(first) = read.first() else {
            self.notes.push(format!("{path}: no permutation decoded"));
            return None;
        };
        let (rate, channels) = (first.rate, first.channels);
        read.retain(|p| p.rate == rate && p.channels == channels);
        let (mut min, mut max, mut gain_db, mut cents) = (0.0, 0.0, 0.0, 0.0);
        if let Some(p) = usize::try_from(root.i16(0x0C)).ok().and_then(|i| g.block(0x10, 0x44).get(i)) {
            (min, max, gain_db) = (p.f32(0x0C), p.f32(0x10), p.f32(0x1C));
            cents = (p.i16(0x24) as f32 + p.i16(0x26) as f32) / 2.0;
        }
        // No distances of its own: the class's (zanzibar's wind loop).
        let class = root.u8(0x02) as i8;
        let (max_instances, class_min, class_max) =
            usize::try_from(class).ok().and_then(|c| self.classes.get(c)).copied().unwrap_or((0, 0.0, 0.0));
        if min <= 0.0 && max <= 0.0 {
            (min, max) = (class_min, class_max);
        }
        let mut entry = self.sounds.remove(&path).unwrap_or_else(|| {
            json!({
                "rate": rate, "channels": channels, "compression": "fsb5_vorbis", "class": class,
                "min_distance": min, "max_distance": max,
                "gain": linear(gain_db), "pitch": 2f32.powf(cents / 1200.0),
                "class_gain_db": 0.0, "max_instances": max_instances,
                "h3_sources": entries.iter().map(|e| e.2.clone()).collect::<Vec<_>>(),
                "files": [],
            })
        });
        let mut write = |file: String, pcm: Vec<i16>| -> bool {
            if let Err(e) = std::fs::write(dir.join(&file), wav(&pcm, rate, channels)) {
                self.notes.push(format!("{path}: {e}"));
                return false;
            }
            if let Some(files) = entry["files"].as_array_mut() {
                files.push(json!(file));
            }
            true
        };
        if looped {
            let file = format!("{name}_loop.wav");
            if !write(file.clone(), read.iter().flat_map(|p| p.samples.iter().copied()).collect()) {
                return None;
            }
            entry["loop"] = json!(file);
        } else {
            for (k, p) in read.into_iter().enumerate() {
                if !write(format!("{name}_v{k}.wav"), p.samples) {
                    return None;
                }
            }
        }
        self.sounds.insert(path.clone(), entry);
        Some(path)
    }

    fn follow(&self, s: Struct<'c>, off: usize, group: Group) -> Option<Tag<'c>> {
        s.tagref(off).filter(|t| t.group() == group)
    }

    /// Read a `lsnd` and stage each track's loop. Its path.
    pub fn looping(&mut self, tag: &Tag<'c>) -> String {
        let path = tag.name().to_string();
        if self.loops.contains_key(&path) {
            return path;
        }
        let root = tag.root;
        let name = |t: Option<Tag<'_>>| t.map(|t| json!(t.name())).unwrap_or(Value::Null);
        let mut tracks = Vec::new();
        for t in root.block(0x28, 0x90).iter() {
            let looped = self.follow(t, 0x24, SND).and_then(|s| self.sound(&s, true)).map(Value::from).unwrap_or(Value::Null);
            tracks.push(json!({
                "gain": linear(t.f32(0x08)), "fade_in": t.f32(0x0C), "fade_out": t.f32(0x10),
                "start": name(self.follow(t, 0x14, SND)), "loop": looped,
                "end": name(self.follow(t, 0x34, SND)), "alternate_loop": name(self.follow(t, 0x44, SND)),
                "output_effect": t.u16(0x64),
            }));
        }
        let mut details = Vec::new();
        for d in root.block(0x34, 0x3C).iter() {
            let sound = self.follow(d, 0x04, SND).and_then(|s| self.sound(&s, false)).map(Value::from).unwrap_or(Value::Null);
            details.push(json!({
                "sound": sound,
                "period": [d.f32(0x14), d.f32(0x18)],
                "yaw": [d.f32(0x24), d.f32(0x28)], "pitch": [d.f32(0x2C), d.f32(0x30)],
                "distance": [d.f32(0x34), d.f32(0x38)],
            }));
        }
        self.loops.insert(path.clone(), json!({
            "min_distance": root.f32(0x0C), "max_distance": root.f32(0x10), "tracks": tracks, "details": details,
        }));
        path
    }

    /// The looping sounds an object carries (its attachments), as emitters
    /// at its origin. One a function scales is left out: it sounds only
    /// while the object drives it.
    pub fn object(&mut self, object: &Tag<'c>, pos: [f32; 3], rot: [f32; 3]) {
        for a in object.root.block(0xBC, 0x20).iter() {
            let Some(t) = self.follow(a, 0x00, LSND) else { continue };
            let scale = a.sid(0x18);
            if !scale.is_empty() {
                self.notes.push(format!("{} on {}: scaled by {scale}, not played", t.name(), object.name()));
                continue;
            }
            let sound = self.looping(&t);
            self.emitters.push(json!({"pos": pos, "rot": rot, "sound": sound, "attached_to": object.name(),
                                      "marker": a.sid(0x10)}));
        }
    }

    /// The scenario's sound scenery and the loops its placed scenery,
    /// machines and crates carry, and the BSP's background loops by
    /// cluster.
    pub fn scenario(&mut self, scnr: &Tag<'c>, sbsp: Option<&Tag<'c>>) {
        let r = scnr.root;
        let palette = r.block(0x18C, 0x10);
        for s in r.block(0x180, 0x70).iter() {
            let Some(ssce) = usize::try_from(s.i16(0x00)).ok().and_then(|i| palette.get(i)).and_then(|p| p.tagref(0x00)) else {
                continue;
            };
            let before = self.emitters.len();
            self.object(&ssce, s.vec3(0x08), s.vec3(0x14));
            let (lo, hi) = (s.f32(0x5C), s.f32(0x60));
            if hi > 0.0 && hi.is_finite() {
                for e in &mut self.emitters[before..] {
                    e["distance"] = json!([lo, hi]);
                }
            }
        }
        for (at, size) in [(0xB4usize, 0xB4usize), (0x138, 0x88), (0x5BC, 0xB0)] {
            let palette = r.block(at + 12, 0x10);
            for p in r.block(at, size).iter() {
                let Some(object) = usize::try_from(p.i16(0x00)).ok().and_then(|i| palette.get(i)).and_then(|p| p.tagref(0x00)) else {
                    continue;
                };
                self.object(&object, p.vec3(0x08), p.vec3(0x14));
            }
        }
        let Some(sbsp) = sbsp else { return };
        let palette = sbsp.root.block(0x118, 0x54);
        for (cluster, c) in sbsp.root.block(0xC4, 0x118).iter().enumerate() {
            let Some(pal_idx) = usize::try_from(c.i16(0x1C)).ok() else { continue };
            let Some(entry) = palette.get(pal_idx) else { continue };
            let senv = self.follow(entry, 0x04, SNDE).map(|s| self.sound_env(&s));
            let path = self.follow(entry, 0x1C, LSND).map(|t| self.looping(&t));
            if path.is_none() && senv.is_none() {
                continue;
            }
            let b: Vec<f32> = (0..6).map(|k| c.f32(4 * k)).collect();
            if b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6) {
                self.zones.push(json!({
                    "cluster": cluster,
                    "min": [b[0], b[2], b[4]],
                    "max": [b[1], b[3], b[5]],
                    "sound": path,
                    "sound_environment": senv,
                }));
            }
            if let Some(p) = path {
                if !self.background.contains(&p) {
                    self.background.push(p);
                }
            }
        }
    }

    /// Write `sounds.json`; the number of sounds staged.
    pub fn finish(self) -> Result<(usize, Vec<String>), Error> {
        if self.sounds.is_empty() && self.sound_environments.is_empty() && self.zones.is_empty() && self.emitters.is_empty() {
            return Ok((0, self.notes));
        }
        std::fs::create_dir_all(&self.out).map_err(|e| Error::Io(self.out.clone(), e))?;
        let manifest = json!({
            "source": "halo3_mcc",
            "emitters": self.emitters,
            "background": self.background,
            "background_zones": self.zones,
            "sound_environments": self.sound_environments,
            "loops": self.loops,
            "sounds": self.sounds,
        });
        let path = self.out.join("sounds.json");
        let text = serde_json::to_string_pretty(&manifest).map_err(|e| Error::Format(e.to_string()))?;
        std::fs::write(&path, text).map_err(|e| Error::Io(path, e))?;
        Ok((manifest["sounds"].as_object().map(|o| o.len()).unwrap_or(0), self.notes))
    }
}

/// Stage the map's scenario and background sound into `dir/sounds_out`;
/// notes for the summary.
pub fn stage(cache: &Cache, dir: &Path, placement: &mut Value) -> Result<Vec<String>, Error> {
    let Some(scnr) = cache.first(Group::new(b"scnr")) else { return Ok(Vec::new()) };
    let bsps = crate::h3::scenario::structure_bsps(cache);
    let mut sounds = Sounds::new(cache, &dir.join("sounds_out"));
    if bsps.is_empty() {
        sounds.scenario(&scnr, None);
    } else {
        for (i, (sbsp, _)) in bsps.iter().enumerate() {
            if i == 0 {
                sounds.scenario(&scnr, Some(sbsp));
            } else {
                // Additional BSPs contribute cluster zones & snde presets.
                let palette = sbsp.root.block(0x118, 0x54);
                for (cluster, c) in sbsp.root.block(0xC4, 0x118).iter().enumerate() {
                    let Some(pal_idx) = usize::try_from(c.i16(0x1C)).ok() else { continue };
                    let Some(entry) = palette.get(pal_idx) else { continue };
                    let senv = sounds.follow(entry, 0x04, SNDE).map(|s| sounds.sound_env(&s));
                    let path = sounds.follow(entry, 0x1C, LSND).map(|t| sounds.looping(&t));
                    if path.is_none() && senv.is_none() {
                        continue;
                    }
                    let b: Vec<f32> = (0..6).map(|k| c.f32(4 * k)).collect();
                    if b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6) {
                        sounds.zones.push(json!({
                            "cluster": cluster,
                            "bsp_index": i,
                            "min": [b[0], b[2], b[4]],
                            "max": [b[1], b[3], b[5]],
                            "sound": path,
                            "sound_environment": senv,
                        }));
                    }
                    if let Some(p) = path {
                        if !sounds.background.contains(&p) {
                            sounds.background.push(p);
                        }
                    }
                }
            }
        }
    }
    devices(cache, &mut sounds, placement);
    let (staged, mut notes) = sounds.finish()?;
    if staged > 0 {
        notes.push(format!("{staged} sound(s) -> sounds_out/sounds.json"));
    }
    Ok(notes)
}

/// The devices' sounds as one-shots, in the fields the Halo 2 stager
/// writes, so `h2_door_machines.py` and the loader play them the same way:
/// a door's (`h2_door.h3_sounds`, by tag path) into `h2_door.sounds`, and a
/// control's press sound into `h2_device.press_sound`. A control presses
/// with its device "open" sound (+0x118), or failing that its "on" sound
/// (+0x19C).
fn devices<'c>(cache: &'c Cache, sounds: &mut Sounds<'c>, placement: &mut Value) {
    let mut by_name: HashMap<(String, Group), u32> = HashMap::new();
    for e in &cache.map.tags {
        if e.group == Group::new(b"snd!") || e.group == Group::new(b"ctrl") {
            if let Some(t) = cache.tag(e.datum) {
                by_name.insert((t.name().to_string(), e.group), e.datum);
            }
        }
    }
    let find = |name: &str, g: &[u8; 4]| by_name.get(&(name.to_string(), Group::new(g))).and_then(|&d| cache.tag(d));
    for e in placement["entries"].as_array_mut().into_iter().flatten() {
        if let Some(paths) = e.pointer("/h2_door/h3_sounds").and_then(Value::as_object).cloned() {
            for (key, path) in paths {
                if let Some(id) = path.as_str().and_then(|p| find(p, b"snd!")).and_then(|t| sounds.sound(&t, false)) {
                    e["h2_door"]["sounds"][key] = json!(id);
                }
            }
        }
        if e["tag_class"] == "ctrl" && e.get("h2_device").is_some() {
            let press = e["asset"]
                .as_str()
                .and_then(|a| find(a, b"ctrl"))
                .and_then(|c| c.root.tagref(0x118).or_else(|| c.root.tagref(0x19C)))
                .and_then(|t| sounds.sound(&t, false));
            if let Some(id) = press {
                e["h2_device"]["press_sound"] = json!(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_entries_are_0x118_bytes_in_subsong_order() {
        let mut info = vec![0u8; 0x118 * 2];
        info[0..4].copy_from_slice(&0x2071_32B0u32.to_le_bytes());
        info[0x18..0x1D].copy_from_slice(b"a.aif");
        info[0x118..0x11C].copy_from_slice(&7u32.to_le_bytes());
        let idx = bank_index(&info);
        assert_eq!(idx[&0x2071_32B0], (1, "a.aif".to_string()));
        assert_eq!(idx[&7].0, 2);
    }

    #[test]
    fn quad_folds_to_stereo() {
        let (s, ch) = to_stereo(vec![100, 200, 300, 400], 4);
        assert_eq!((s, ch), (vec![200, 300], 2));
        assert_eq!(to_stereo(vec![1, 2], 2), (vec![1, 2], 2));
    }

    #[test]
    fn wav_round_trips() {
        let pcm = vec![1i16, -2, 3, -4];
        let (rate, ch, s) = read_wav(&wav(&pcm, 44100, 2)).unwrap();
        assert_eq!((rate, ch, s), (44100, 2, pcm));
    }
}
