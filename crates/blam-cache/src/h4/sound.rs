//! Gen 4 (Halo 4 MCC / Halo 2: Anniversary MP) Wwise `snd!`, `sbnk`, `lsnd`,
//! `snde`, `AKPK` `.pck` container TOC, and `sounds.json` manifest extraction (`G6.1`).
//!
//! Verified on live MCC `z11_valhalla.map`, `ca_ascension.map`, and
//! `halo4/sound/pc/sfxbank.pck`:
//! - `snd!`: `wwise_short_id: u32 @ +0x0C`, `max_distance: f32 @ +0x18`,
//!   `sbnk` TagRef `@ +0x28`.
//! - `sbnk`: Wwise soundbank event/bank entry blocks `@ +0x0C`, `+0x30`, `+0x54`.
//! - `lsnd`: `max_distance: f32 @ +0x20`, `tracks` block `@ +0x24`.
//! - `snde`: 20-byte Wwise reverb tag (`preset_hash: u32 @ +0x00`, `send_gain: f32 @ +0x04`, `decay_time: f32 @ +0x08`).
//! - `sbsp`: `clusters @ +0x154` (stride `0x80`), `sound_env_palette @ +0x1B4`
//!   (stride `0x98`: `snde @ +0x04`).
//! - `AKPK` `.pck` packs: `magic="AKPK"`, `hdr_size @ 0x04`, `lang_map_size @ 0x0C`,
//!   `bank_lut_size @ 0x10`, `stream_lut_size @ 0x14`, 20-byte LUT entries
//!   `(id, block_size, size, start_block, lang_id)`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::detect::Game;
use crate::h2::Group;
use crate::h4::cache::{i16_at, u32_at, CacheFile, TagEntry};
use crate::Error;

const SND: Group = Group::new(b"snd!");
const SBNK: Group = Group::new(b"sbnk");
const LSND: Group = Group::new(b"lsnd");
const SNDE: Group = Group::new(b"snde");

const STRIDE_CLUSTER: usize = 0x80;
const STRIDE_BSP_SOUND_PALETTE: usize = 0x98;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_AKPK_ENTRY: usize = 20;
const MAX_AKPK_ENTRIES: usize = 250_000;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn tag_label(entry: &TagEntry) -> String {
    if entry.name.is_empty() {
        format!("{}_{:#010x}", entry.group.name().trim(), entry.datum)
    } else {
        entry.name.clone()
    }
}

fn safe_stem(path: &str) -> String {
    path.replace(['\\', ' ', '.'], "_").to_lowercase()
}

fn follow_tag<'a>(map: &'a CacheFile, field_off: usize, expected: Group) -> Option<&'a TagEntry> {
    let (grp, datum) = map.tagref(field_off)?;
    if grp != expected {
        return None;
    }
    let entry = map.entry(datum)?;
    (entry.group == expected && entry.offset.is_some()).then_some(entry)
}

/// Encode signed 16-bit PCM frames into a RIFF/WAVE `.wav` byte vector.
pub fn encode_wav_pcm16(sample_rate: u32, channels: u16, samples: &[i16]) -> Result<Vec<u8>, Error> {
    crate::h1::sound::encode_wav_pcm16(sample_rate, channels, samples)
}

/// Write signed 16-bit PCM frames to a `.wav` file on disk.
pub fn write_wav_pcm16(
    path: &Path,
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
) -> Result<(), Error> {
    crate::h1::sound::write_wav_pcm16(path, sample_rate, channels, samples)
}

/// One Wwise bank or stream entry inside an `AKPK` `.pck` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AkpkEntry {
    pub id: u32,
    pub block_size: u32,
    pub size: u32,
    pub start_block: u32,
    pub lang_id: u32,
}

impl AkpkEntry {
    /// Byte offset inside the `.pck` file (`start_block * block_size`).
    pub fn byte_offset(&self) -> Option<u64> {
        u64::from(self.start_block).checked_mul(u64::from(self.block_size.max(1)))
    }
}

/// Parsed Wwise `AKPK` `.pck` header + bank/stream LUTs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AkpkToc {
    pub header_size: u32,
    pub version: u32,
    pub banks: Vec<AkpkEntry>,
    pub streams: Vec<AkpkEntry>,
}

fn read_akpk_lut(bytes: &[u8], off: usize, lut_size: usize) -> Result<Vec<AkpkEntry>, Error> {
    if lut_size < 4 {
        return Ok(Vec::new());
    }
    let end = off
        .checked_add(lut_size)
        .ok_or_else(|| Error::Format("AKPK LUT offset overflow".into()))?;
    let slice = bytes
        .get(off..end)
        .ok_or_else(|| Error::Format("AKPK LUT extends beyond buffer".into()))?;
    let count = u32::from_le_bytes(slice[0..4].try_into().unwrap()) as usize;
    if count > MAX_AKPK_ENTRIES {
        return Err(Error::Format(format!(
            "AKPK entry count {count} exceeds cap {MAX_AKPK_ENTRIES}"
        )));
    }
    let needed = 4usize
        .checked_add(count.saturating_mul(STRIDE_AKPK_ENTRY))
        .ok_or_else(|| Error::Format("AKPK LUT size overflow".into()))?;
    if needed > slice.len() {
        return Err(Error::Format("AKPK LUT entries truncated".into()));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = &slice[4 + i * STRIDE_AKPK_ENTRY..4 + (i + 1) * STRIDE_AKPK_ENTRY];
        out.push(AkpkEntry {
            id: u32::from_le_bytes(e[0..4].try_into().unwrap()),
            block_size: u32::from_le_bytes(e[4..8].try_into().unwrap()),
            size: u32::from_le_bytes(e[8..12].try_into().unwrap()),
            start_block: u32::from_le_bytes(e[12..16].try_into().unwrap()),
            lang_id: u32::from_le_bytes(e[16..20].try_into().unwrap()),
        });
    }
    Ok(out)
}

/// Parse an `AKPK` `.pck` archive table of contents cleanly.
pub fn parse_akpk_toc(bytes: &[u8]) -> Result<AkpkToc, Error> {
    if bytes.len() < 0x1C || &bytes[0..4] != b"AKPK" {
        return Err(Error::Format("not a valid AKPK .pck container".into()));
    }
    let header_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let lang_map_size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bank_lut_size = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
    let stream_lut_size = u32::from_le_bytes(bytes[20..24].try_into().unwrap()) as usize;

    let bank_off = 0x1Cusize
        .checked_add(lang_map_size)
        .ok_or_else(|| Error::Format("AKPK bank LUT offset overflow".into()))?;
    let stream_off = bank_off
        .checked_add(bank_lut_size)
        .ok_or_else(|| Error::Format("AKPK stream LUT offset overflow".into()))?;

    let banks = read_akpk_lut(bytes, bank_off, bank_lut_size)?;
    let streams = read_akpk_lut(bytes, stream_off, stream_lut_size)?;
    Ok(AkpkToc {
        header_size,
        version,
        banks,
        streams,
    })
}

/// Gen 4 `sbnk` Wwise soundbank metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundbankSpec {
    pub tag_path: String,
    pub primary_ids: Vec<u32>,
    pub block_counts: [usize; 3],
}

/// Gen 4 `snde` acoustic reverb preset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundEnvironment {
    pub tag_path: String,
    #[serde(default)]
    pub wwise_preset_hash: u32,
    pub room_intensity: f32,
    pub room_intensity_hf: f32,
    #[serde(default)]
    pub reflections_intensity: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections_delay: f32,
    pub reverb_intensity: f32,
    #[serde(default = "default_snde_percent")]
    pub density: f32,
    #[serde(default = "default_snde_percent")]
    pub diffusion: f32,
    #[serde(default = "default_snde_hf_ref")]
    pub hf_reference: f32,
}

fn default_snde_percent() -> f32 {
    100.0
}

fn default_snde_hf_ref() -> f32 {
    5000.0
}

/// Gen 4 `snd!` Wwise event reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundSpec {
    pub tag_path: String,
    pub wwise_short_id: u32,
    pub soundbank: Option<String>,
    pub rate: u32,
    pub channels: u16,
    pub compression: &'static str,
    pub min_distance: f32,
    pub max_distance: f32,
    pub gain: f32,
    pub pitch: f32,
    pub files: Vec<String>,
}

/// Gen 4 `lsnd` looping soundscape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopSpec {
    pub tag_path: String,
    pub min_distance: f32,
    pub max_distance: f32,
    pub track_count: usize,
    pub tracks: Vec<String>,
}

/// Placed Gen 4 sound emitter (`ssce` / object attachments).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmitterSpec {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub sound: String,
    pub attached_to: String,
    pub marker: String,
}

/// BSP cluster ambient / reverb zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundZoneSpec {
    pub cluster: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub sound: Option<String>,
    pub sound_environment: Option<String>,
}

/// Full Gen 4 sound manifest matching `h2`/`h3` `sounds.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundManifest {
    pub game: &'static str,
    pub emitters: Vec<EmitterSpec>,
    pub background: Vec<String>,
    pub background_zones: Vec<BackgroundZoneSpec>,
    pub sound_environments: BTreeMap<String, SoundEnvironment>,
    pub soundbanks: BTreeMap<String, SoundbankSpec>,
    pub loops: BTreeMap<String, LoopSpec>,
    pub sounds: BTreeMap<String, SoundSpec>,
}

impl SoundManifest {
    /// Emit `sounds.json` matching `h2`/`h3` manifest schema.
    pub fn to_sounds_json(&self) -> Value {
        json!({
            "source": self.game,
            "emitters": self.emitters,
            "background": self.background,
            "background_zones": self.background_zones,
            "sound_environments": self.sound_environments,
            "soundbanks": self.soundbanks,
            "loops": self.loops,
            "sounds": self.sounds,
        })
    }
}

/// Parse a Gen 4 `sbnk` tag.
pub fn inspect_sbnk(map: &CacheFile, sbnk_datum: u32) -> Option<SoundbankSpec> {
    let entry = map.entry(sbnk_datum)?;
    if entry.group != SBNK {
        return None;
    }
    let off = entry.offset?;
    let mut primary_ids = Vec::new();
    let mut block_counts = [0usize; 3];
    for (idx, rel) in [0x0Cusize, 0x30, 0x54].iter().enumerate() {
        if let Some((cnt, at)) = map.block_checked(off + *rel, 0x18) {
            block_counts[idx] = cnt;
            if idx == 0 {
                for i in 0..cnt {
                    if let Some(id) = u32_at(&map.data, at + i * 0x18) {
                        if id != 0 {
                            primary_ids.push(id);
                        }
                    }
                }
            }
        }
    }
    Some(SoundbankSpec {
        tag_path: tag_label(entry),
        primary_ids,
        block_counts,
    })
}

/// Parse a Gen 4 20-byte `snde` reverb tag (`preset_hash @ +0x00`, `send_gain @ +0x04`,
/// `decay_time @ +0x08`, optional `hf_ratio @ +0x0C`). Never reads past `+0x10`.
pub fn inspect_snde(map: &CacheFile, snde_datum: u32) -> Option<SoundEnvironment> {
    let entry = map.entry(snde_datum)?;
    if entry.group != SNDE {
        return None;
    }
    let off = entry.offset?;
    let wwise_preset_hash = u32_at(&map.data, off).unwrap_or(0);
    let send_raw = clean_f32(f32_at(&map.data, off + 0x04).unwrap_or(0.0), 0.0);
    let send_gain = if (0.0..=10.0).contains(&send_raw) { send_raw } else { 0.0 };
    let room_db = if send_gain <= 0.0 {
        -100.0
    } else {
        (20.0 * send_gain.log10()).clamp(-60.0, 6.0)
    };
    let decay_raw = clean_f32(f32_at(&map.data, off + 0x08).unwrap_or(1.0), 1.0);
    let decay_time = if (0.05..=20.0).contains(&decay_raw) { decay_raw } else { 1.0 };
    let hf_raw = clean_f32(f32_at(&map.data, off + 0x0C).unwrap_or(0.83), 0.83);
    let decay_hf_ratio = if (0.1..=2.0).contains(&hf_raw) { hf_raw } else { 0.83 };
    Some(SoundEnvironment {
        tag_path: tag_label(entry),
        wwise_preset_hash,
        room_intensity: room_db,
        room_intensity_hf: 0.0,
        reflections_intensity: -100.0,
        decay_time,
        decay_hf_ratio,
        reflections_delay: 0.007,
        reverb_intensity: room_db,
        density: 100.0,
        diffusion: 100.0,
        hf_reference: 5000.0,
    })
}

/// Parse a Gen 4 `snd!` tag and link its owning `sbnk`.
pub fn inspect_snd(map: &CacheFile, snd_datum: u32) -> Option<SoundSpec> {
    let entry = map.entry(snd_datum)?;
    if entry.group != SND {
        return None;
    }
    let off = entry.offset?;
    let wwise_short_id = u32_at(&map.data, off + 0x0C).unwrap_or(0);
    let max_distance = clean_f32(f32_at(&map.data, off + 0x18).unwrap_or(25.0), 25.0);
    let soundbank = follow_tag(map, off + 0x28, SBNK).map(tag_label);
    let path = tag_label(entry);
    let stem = safe_stem(&path);

    Some(SoundSpec {
        tag_path: path,
        wwise_short_id,
        soundbank,
        rate: 48000,
        channels: 2,
        compression: "wwise_wem",
        min_distance: 1.0,
        max_distance,
        gain: 1.0,
        pitch: 1.0,
        files: vec![format!("sounds/{stem}_{wwise_short_id:08x}.wav")],
    })
}

/// Parse a Gen 4 `lsnd` tag, resolving child `snd!` TagRefs inside each track block.
pub fn inspect_lsnd(map: &CacheFile, lsnd_datum: u32) -> Option<LoopSpec> {
    let entry = map.entry(lsnd_datum)?;
    if entry.group != LSND {
        return None;
    }
    let off = entry.offset?;
    let max_distance = clean_f32(f32_at(&map.data, off + 0x20).unwrap_or(20.0), 20.0).max(0.0);
    let min_distance = clean_f32(f32_at(&map.data, off + 0x1C).unwrap_or(0.0), 0.0).clamp(0.0, max_distance);
    let mut track_count = 0usize;
    let mut tracks = Vec::new();
    let mut seen_tracks = BTreeSet::new();
    if let Some((tc, tp)) = map.block_checked(off + 0x24, 0x3C) {
        track_count = tc;
        for i in 0..tc {
            let to = tp + i * 0x3C;
            if let Some(name) = u32_at(&map.data, to).and_then(|id| map.string_id(id)) {
                if !name.is_empty() && seen_tracks.insert(name.clone()) {
                    tracks.push(name);
                }
            }
            for rel in (0x04..=0x2C).step_by(4) {
                if let Some(snd_entry) = follow_tag(map, to + rel, SND) {
                    let lbl = tag_label(snd_entry);
                    if seen_tracks.insert(lbl.clone()) {
                        tracks.push(lbl);
                    }
                }
            }
        }
    }
    Some(LoopSpec {
        tag_path: tag_label(entry),
        min_distance,
        max_distance,
        track_count,
        tracks,
    })
}

/// Collect Gen 4 `snd!`, `sbnk`, `lsnd`, `snde`, emitters, and BSP zones.
pub fn extract_manifest(map: &CacheFile) -> SoundManifest {
    let mut sounds = BTreeMap::new();
    let mut soundbanks = BTreeMap::new();
    let mut loops = BTreeMap::new();
    let mut sound_environments = BTreeMap::new();
    let mut emitters = Vec::new();
    let mut background_set = BTreeSet::new();
    let mut background_zones = Vec::new();

    for t in &map.tags {
        if t.offset.is_none() {
            continue;
        }
        if t.group == SBNK {
            if let Some(b) = inspect_sbnk(map, t.datum) {
                soundbanks.insert(b.tag_path.clone(), b);
            }
        } else if t.group == SNDE {
            if let Some(env) = inspect_snde(map, t.datum) {
                sound_environments.insert(env.tag_path.clone(), env);
            }
        } else if t.group == LSND {
            if let Some(lp) = inspect_lsnd(map, t.datum) {
                loops.insert(lp.tag_path.clone(), lp);
            }
        } else if t.group == SND {
            if let Some(sp) = inspect_snd(map, t.datum) {
                sounds.insert(sp.tag_path.clone(), sp);
            }
        }
    }

    let h2a_delta: usize = match map.game {
        Game::Halo2Anniversary => 4,
        _ => 0,
    };
    if let Some(scnr_off) = map.singleton(Group::new(b"scnr")).and_then(|t| t.offset) {
        for (list_rel, stride, pal_rel) in [
            (0x150usize, 0x17Cusize + h2a_delta, 0x15Cusize),
            (0x1D4usize, 0x184usize + h2a_delta, 0x1E0usize),
            (0x638usize, 0x178usize + h2a_delta, 0x644usize),
        ] {
            let Some((pc, pp)) = map.block_checked(scnr_off + pal_rel, 0x10) else {
                continue;
            };
            let palette: Vec<Option<u32>> = (0..pc)
                .map(|i| map.tagref(pp + i * 0x10).map(|(_, d)| d))
                .collect();
            let Some((nc, np)) = map.block_checked(scnr_off + list_rel, stride) else {
                continue;
            };
            for i in 0..nc {
                let eo = np + i * stride;
                let Ok(pi) = usize::try_from(i16_at(&map.data, eo).unwrap_or(-1)) else {
                    continue;
                };
                let Some(Some(obj_datum)) = palette.get(pi).copied() else {
                    continue;
                };
                let Some(obj_entry) = map.entry(obj_datum) else {
                    continue;
                };
                let Some(obj_off) = obj_entry.offset else {
                    continue;
                };
                let pos = [
                    clean_f32(f32_at(&map.data, eo + 0x08).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, eo + 0x0C).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, eo + 0x10).unwrap_or(0.0), 0.0),
                ];
                let rot = [
                    clean_f32(f32_at(&map.data, eo + 0x14).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, eo + 0x18).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, eo + 0x1C).unwrap_or(0.0), 0.0),
                ];
                let Some((ac, ap)) = map.block_checked(obj_off + 0x118, STRIDE_ATTACHMENT) else {
                    continue;
                };
                for a in 0..ac {
                    let ao = ap + a * STRIDE_ATTACHMENT;
                    let sound = follow_tag(map, ao, LSND)
                        .or_else(|| follow_tag(map, ao, SND))
                        .map(tag_label);
                    let Some(sound) = sound else {
                        continue;
                    };
                    let marker = u32_at(&map.data, ao + 0x10)
                        .and_then(|id| map.string_id(id))
                        .unwrap_or_default();
                    emitters.push(EmitterSpec {
                        pos,
                        rot,
                        sound,
                        attached_to: tag_label(obj_entry),
                        marker,
                    });
                }
            }
        }
    }

    for sbsp_off in map.tags_of(Group::new(b"sbsp")).filter_map(|t| t.offset) {
        let palette: Vec<(Option<String>, Option<String>)> = map
            .block_checked(sbsp_off + 0x1B4, STRIDE_BSP_SOUND_PALETTE)
            .map(|(pc, pp)| {
                (0..pc)
                    .map(|i| {
                        let po = pp + i * STRIDE_BSP_SOUND_PALETTE;
                        let snde = follow_tag(map, po + 0x04, SNDE).map(tag_label);
                        let lsnd = (0..=STRIDE_BSP_SOUND_PALETTE.saturating_sub(16))
                            .step_by(4)
                            .find_map(|rel| follow_tag(map, po + rel, LSND).map(tag_label));
                        (lsnd, snde)
                    })
                    .collect()
            })
            .unwrap_or_default();

        if let Some((cc, cp)) = map.block_checked(sbsp_off + 0x154, STRIDE_CLUSTER) {
            for cluster in 0..cc {
                let co = cp + cluster * STRIDE_CLUSTER;
                let idx = i16_at(&map.data, co + 0x1C).unwrap_or(-1);
                let Some((sound, env)) = usize::try_from(idx)
                    .ok()
                    .and_then(|u| palette.get(u).cloned())
                else {
                    continue;
                };
                if let Some(ref s) = sound {
                    background_set.insert(s.clone());
                }
                if sound.is_none() && env.is_none() {
                    continue;
                }
                let min = [
                    clean_f32(f32_at(&map.data, co).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, co + 8).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, co + 16).unwrap_or(0.0), 0.0),
                ];
                let max = [
                    clean_f32(f32_at(&map.data, co + 4).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, co + 12).unwrap_or(0.0), 0.0),
                    clean_f32(f32_at(&map.data, co + 20).unwrap_or(0.0), 0.0),
                ];
                background_zones.push(BackgroundZoneSpec {
                    cluster,
                    min,
                    max,
                    sound,
                    sound_environment: env,
                });
            }
        }
    }

    if background_set.is_empty() {
        let ext_loop = loops
            .keys()
            .find(|k| {
                let l = k.to_ascii_lowercase();
                l.contains("amb_") && (l.contains("ext_main") || l.ends_with("_ac_ext"))
            })
            .or_else(|| {
                let mut candidates: Vec<&String> = loops
                    .keys()
                    .filter(|k| {
                        let l = k.to_ascii_lowercase();
                        l.contains("\\environments\\")
                            && (l.contains("\\ambiance\\") || l.contains("\\ambience\\"))
                            && !l.contains("grif")
                            && !l.contains("griff")
                            && !l.contains("launcher")
                            && !l.contains("lift")
                            && !l.contains("damage_states")
                    })
                    .collect();
                candidates.sort();
                candidates
                    .iter()
                    .copied()
                    .find(|k| {
                        let l = k.to_ascii_lowercase();
                        l.contains("ledge_upper")
                            || l.contains("platform_upper")
                            || l.contains("outdoor")
                            || l.contains("ext")
                    })
                    .or_else(|| candidates.first().copied())
            });
        if let Some(lp) = ext_loop {
            background_set.insert(lp.clone());
        }
    }

    let game = match map.game {
        Game::Halo2Anniversary => "halo2a_mcc",
        _ => "halo4_mcc",
    };

    SoundManifest {
        game,
        emitters,
        background: background_set.into_iter().collect(),
        background_zones,
        sound_environments,
        soundbanks,
        loops,
        sounds,
    }
}

/// Summary counts returned by [`stage_gen4_audio_files`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AudioExtractionStats {
    pub pck_files_opened: usize,
    pub matched_banks: usize,
    pub matched_events: usize,
    pub decoded_wavs: usize,
    pub skipped_vorbis: usize,
}

/// Parsed subset of a Wwise `.bnk` (`BKHD`/`DIDX`/`DATA`/`HIRC`).
#[derive(Debug, Default, Clone)]
pub struct BnkContents {
    pub version: u32,
    pub media_slices: BTreeMap<u32, (usize, usize)>,
    pub event_actions: BTreeMap<u32, Vec<u32>>,
    pub action_targets: BTreeMap<u32, u32>,
    pub sound_sources: BTreeMap<u32, (u32, u8)>,
    pub container_children: BTreeMap<u32, Vec<u32>>,
}

impl BnkContents {
    /// Resolve a Wwise event short ID down to candidate `(media_id, stream_type)` pairs.
    pub fn media_for_event(&self, event_id: u32) -> Vec<(u32, u8)> {
        let mut out = Vec::new();
        let mut seen_objs = HashSet::new();
        let Some(actions) = self.event_actions.get(&event_id) else {
            return out;
        };
        let mut stack: Vec<(u32, usize)> = actions
            .iter()
            .filter_map(|aid| self.action_targets.get(aid).map(|&tid| (tid, 0)))
            .collect();
        while let Some((oid, depth)) = stack.pop() {
            if depth > 16 || !seen_objs.insert(oid) {
                continue;
            }
            if let Some(&src) = self.sound_sources.get(&oid) {
                out.push(src);
            }
            if let Some(kids) = self.container_children.get(&oid) {
                for &kid in kids {
                    stack.push((kid, depth + 1));
                }
            }
        }
        out
    }
}

fn parse_hirc_container_children(kind: u8, body: &[u8]) -> Option<Vec<u32>> {
    // Wait until a plausible child-count + ID tail inside RanSeqCntr/SwitchCntr/LayerCntr.
    // On BKHD v88 containers, the final child-ID block ends with `u32 count` followed by `4 * count` bytes.
    if !matches!(kind, 5 | 6 | 7) || body.len() < 4 {
        return None;
    }
    for n in 1usize..=64 {
        let need = 4 + 4 * n;
        if body.len() >= need {
            let at = body.len() - need;
            if let Some(cnt) = u32_at(body, at) {
                if cnt as usize == n {
                    let mut kids = Vec::with_capacity(n);
                    for i in 0..n {
                        if let Some(id) = u32_at(body, at + 4 + i * 4) {
                            kids.push(id);
                        }
                    }
                    return Some(kids);
                }
            }
        }
    }
    None
}

/// Parse a Wwise `.bnk` buffer cleanly (`BKHD`, `DIDX`, `DATA`, and `HIRC`).
pub fn parse_bnk_hirc_and_media(bnk: &[u8]) -> Result<BnkContents, Error> {
    let mut out = BnkContents::default();
    let mut at = 0usize;
    let mut data_off: Option<usize> = None;
    let mut didx_entries: Vec<(u32, usize, usize)> = Vec::new();

    while at + 8 <= bnk.len() {
        let magic = &bnk[at..at + 4];
        let size = u32_at(bnk, at + 4).unwrap_or(0) as usize;
        let body_start = at + 8;
        let body_end = body_start.saturating_add(size).min(bnk.len());
        let body = &bnk[body_start..body_end];
        match magic {
            b"BKHD" if body.len() >= 8 => {
                out.version = u32_at(body, 0).unwrap_or(0);
            }
            b"DIDX" => {
                for chunk in body.chunks_exact(12) {
                    let mid = u32::from_le_bytes(chunk[0..4].try_into().unwrap());
                    let off = u32::from_le_bytes(chunk[4..8].try_into().unwrap()) as usize;
                    let len = u32::from_le_bytes(chunk[8..12].try_into().unwrap()) as usize;
                    didx_entries.push((mid, off, len));
                }
            }
            b"DATA" => {
                data_off = Some(body_start);
            }
            b"HIRC" if body.len() >= 4 => {
                let count = (u32_at(body, 0).unwrap_or(0) as usize).min(250_000);
                let mut pos = 4usize;
                for _ in 0..count {
                    if pos + 5 > body.len() {
                        break;
                    }
                    let kind = body[pos];
                    let obj_sz = u32_at(body, pos + 1).unwrap_or(0) as usize;
                    let obj_end = pos.saturating_add(5).saturating_add(obj_sz).min(body.len());
                    if obj_end < pos + 9 {
                        break;
                    }
                    let oid = u32_at(body, pos + 5).unwrap_or(0);
                    let obody = &body[pos + 9..obj_end];
                    match kind {
                        // Event: BKHD v88 stores u32 count @ 0x00, or u8 count on >=122.
                        4 if obody.len() >= 4 => {
                            let mut aids = Vec::new();
                            let u32_cnt = u32_at(obody, 0).unwrap_or(0) as usize;
                            if u32_cnt > 0
                                && u32_cnt
                                    .checked_mul(4)
                                    .and_then(|n| n.checked_add(4))
                                    .is_some_and(|n| n <= obody.len())
                            {
                                for i in 0..u32_cnt {
                                    if let Some(a) = u32_at(obody, 4 + i * 4) {
                                        aids.push(a);
                                    }
                                }
                            } else if !obody.is_empty() {
                                let u8_cnt = obody[0] as usize;
                                if 1 + u8_cnt * 4 <= obody.len() {
                                    for i in 0..u8_cnt {
                                        if let Some(a) = u32_at(obody, 1 + i * 4) {
                                            aids.push(a);
                                        }
                                    }
                                }
                            }
                            if !aids.is_empty() {
                                out.event_actions.insert(oid, aids);
                            }
                        }
                        // Play action: +0x01 action_type (0x04 Play), +0x02..+0x06 target_id.
                        3 if obody.len() >= 6 && obody[1] == 0x04 => {
                            if let Some(tid) = u32_at(obody, 2) {
                                out.action_targets.insert(oid, tid);
                            }
                        }
                        // Sound: +0x04 stream_type, +0x08 audio/media_id.
                        2 if obody.len() >= 12 => {
                            let stream_type = obody[4];
                            if let Some(mid) = u32_at(obody, 8) {
                                if mid != 0 {
                                    out.sound_sources.insert(oid, (mid, stream_type));
                                }
                            }
                        }
                        5..=7 => {
                            if let Some(kids) = parse_hirc_container_children(kind, obody) {
                                out.container_children.insert(oid, kids);
                            }
                        }
                        _ => {}
                    }
                    pos = obj_end;
                }
            }
            _ => {}
        }
        at = body_end;
    }

    if let Some(base) = data_off {
        for (mid, rel, len) in didx_entries {
            if let Some(end) = base.checked_add(rel).and_then(|s| s.checked_add(len)) {
                if end <= bnk.len() {
                    out.media_slices.insert(mid, (base + rel, len));
                }
            }
        }
    }
    Ok(out)
}

fn decode_wwise_vorbis_to_wav(wem: &[u8]) -> Result<Vec<u8>, Error> {
    let mut last_err = None;
    for use_aotuv in [true, false] {
        for inline in [false, true] {
            let cb = if use_aotuv {
                ww2ogg::CodebookLibrary::aotuv_codebooks()
            } else {
                ww2ogg::CodebookLibrary::default_codebooks()
            };
            let Ok(cb) = cb else { continue };
            let built = ww2ogg::WwiseRiffVorbis::builder(std::io::Cursor::new(wem), cb)
                .inline_codebooks(inline)
                .build();
            let Ok(mut conv) = built else { continue };
            let mut ogg_buf = Vec::new();
            if let Err(e) = conv.generate_ogg(&mut ogg_buf) {
                last_err = Some(format!("ww2ogg generate_ogg: {e}"));
                continue;
            }
            let Ok(mut rdr) =
                lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(&ogg_buf))
            else {
                last_err = Some("lewton invalid Vorbis header".into());
                continue;
            };
            let sr = rdr.ident_hdr.audio_sample_rate;
            let ch = u16::from(rdr.ident_hdr.audio_channels);
            if sr == 0 || ch == 0 {
                continue;
            }
            let mut pcm: Vec<i16> = Vec::new();
            let mut ok = true;
            loop {
                match rdr.read_dec_packet_itl() {
                    Ok(Some(pkt)) => {
                        pcm.extend_from_slice(&pkt);
                        if pcm.len() > 32 * 1024 * 1024 {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        last_err = Some(format!("lewton vorbis decode: {e}"));
                        ok = false;
                        break;
                    }
                }
            }
            if ok && !pcm.is_empty() {
                return encode_wav_pcm16(sr, ch, &pcm);
            }
        }
    }
    Err(Error::Unsupported(last_err.unwrap_or_else(|| {
        "Wwise Vorbis (0xFFFF) decode failed across standard and aoTuV codebooks".into()
    })))
}

/// Decode a Wwise `.wem` RIFF container (`0x0001` / `0xFFFE` PCM/float, `0x0011` /
/// `0x0002` IMA/Xbox ADPCM, and `0xFFFF` Wwise Vorbis via embedded `ww2ogg` codebooks
/// + pure-Rust `lewton`) into standard 16-bit PCM RIFF/WAVE `.wav` bytes.
pub fn decode_wem_to_wav(wem: &[u8]) -> Result<Vec<u8>, Error> {
    if wem.len() < 12 || &wem[0..4] != b"RIFF" || &wem[8..12] != b"WAVE" {
        return Err(Error::Format("not a RIFF/WAVE .wem buffer".into()));
    }
    let mut at = 12usize;
    let mut fmt_body: Option<&[u8]> = None;
    let mut data_body: Option<&[u8]> = None;
    while at + 8 <= wem.len() {
        let id = &wem[at..at + 4];
        let size = u32::from_le_bytes(wem[at + 4..at + 8].try_into().unwrap()) as usize;
        let end = (at + 8).saturating_add(size).min(wem.len());
        match id {
            b"fmt " => fmt_body = Some(&wem[at + 8..end]),
            b"data" => data_body = Some(&wem[at + 8..end]),
            _ => {}
        }
        at = (at + 8).saturating_add(size + (size & 1));
    }
    let fmt = fmt_body.ok_or_else(|| Error::Format(".wem missing `fmt ` chunk".into()))?;
    let data = data_body.ok_or_else(|| Error::Format(".wem missing `data` chunk".into()))?;
    if fmt.len() < 16 {
        return Err(Error::Format(".wem `fmt ` chunk truncated".into()));
    }

    let wformat = u16::from_le_bytes([fmt[0], fmt[1]]);
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
    let sample_rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
    let bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
    let is_ieee_float = wformat == 0x0003
        || (wformat == 0xFFFE
            && fmt.len() >= 26
            && u16::from_le_bytes([fmt[24], fmt[25]]) == 3);

    match wformat {
        0xFFFF => decode_wwise_vorbis_to_wav(wem),
        0x0001 | 0x0003 | 0xFFFE => {
            let pcm16: Vec<i16> = if is_ieee_float && bits_per_sample == 32 {
                data.chunks_exact(4)
                    .map(|c| {
                        let f = f32::from_le_bytes(c.try_into().unwrap());
                        (clean_f32(f, 0.0).clamp(-1.0, 1.0) * 32767.0).round() as i16
                    })
                    .collect()
            } else {
                match bits_per_sample {
                    16 => data
                        .chunks_exact(2)
                        .map(|c| i16::from_le_bytes([c[0], c[1]]))
                        .collect(),
                    24 => data
                        .chunks_exact(3)
                        .map(|c| {
                            let s32 = (((c[2] as i8) as i32) << 16)
                                | ((c[1] as i32) << 8)
                                | (c[0] as i32);
                            (s32 >> 8) as i16
                        })
                        .collect(),
                    32 => data
                        .chunks_exact(4)
                        .map(|c| (i32::from_le_bytes(c.try_into().unwrap()) >> 16) as i16)
                        .collect(),
                    8 => data.iter().map(|&b| ((b as i16) - 128) << 8).collect(),
                    other => {
                        return Err(Error::Unsupported(format!(
                            "unsupported Wwise PCM bit depth {other}"
                        )));
                    }
                }
            };
            encode_wav_pcm16(sample_rate, channels, &pcm16)
        }
        0x0011 | 0x0002 => {
            let pcm16 = crate::h1::sound::decode_xbox_adpcm(data, channels);
            encode_wav_pcm16(sample_rate, channels, &pcm16)
        }
        other => Err(Error::Unsupported(format!(
            "unsupported Wwise .wem format tag 0x{other:04x}"
        ))),
    }
}

struct PckIndex {
    banks: HashMap<u32, (usize, u64, u32)>,
    streams: HashMap<u32, (usize, u64, u32)>,
    files: Vec<PathBuf>,
}

fn collect_gen4_pcks(map_path: Option<&Path>) -> PckIndex {
    let mut index = PckIndex {
        banks: HashMap::new(),
        streams: HashMap::new(),
        files: Vec::new(),
    };
    let Some(mp) = map_path else {
        return index;
    };
    let Some(root) = mp.parent().and_then(|d| d.parent()) else {
        return index;
    };
    let sound_pc = root.join("sound").join("pc");
    if !sound_pc.is_dir() {
        return index;
    }
    let candidates = [
        sound_pc.join("sfxbank.pck"),
        sound_pc.join("sfxbank_dlc.pck"),
        sound_pc.join("sfxstream.pck"),
        sound_pc.join("sfxstream_dlc.pck"),
        sound_pc.join("english(us)").join("soundbank.pck"),
        sound_pc.join("english(us)").join("soundstream.pck"),
        sound_pc.join("english(us)").join("dlc.pck"),
    ];
    for p in candidates {
        if !p.is_file() {
            continue;
        }
        let Ok(mut f) = File::open(&p) else { continue };
        let mut hdr = [0u8; 0x1C];
        if f.read_exact(&mut hdr).is_err() || &hdr[0..4] != b"AKPK" {
            continue;
        }
        let hdr_sz = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
        let to_read = hdr_sz.saturating_add(8).min(32 * 1024 * 1024);
        if f.seek(SeekFrom::Start(0)).is_err() {
            continue;
        }
        let mut toc_buf = vec![0u8; to_read];
        if f.read_exact(&mut toc_buf).is_err() {
            continue;
        }
        let Ok(toc) = parse_akpk_toc(&toc_buf) else {
            continue;
        };
        let file_idx = index.files.len();
        index.files.push(p);
        for b in toc.banks {
            if let Some(off) = b.byte_offset() {
                index.banks.entry(b.id).or_insert((file_idx, off, b.size));
            }
        }
        for s in toc.streams {
            if let Some(off) = s.byte_offset() {
                index.streams.entry(s.id).or_insert((file_idx, off, s.size));
            }
        }
    }
    index
}

const MAX_WEM_SLICE_BYTES: usize = 64 * 1024 * 1024;

fn read_pck_slice_from_file(f: &mut File, offset: u64, size: u32) -> Option<Vec<u8>> {
    let sz = size as usize;
    if sz == 0 || sz > MAX_WEM_SLICE_BYTES {
        return None;
    }
    let end = offset.checked_add(u64::from(size))?;
    let file_len = f.metadata().ok()?.len();
    if end > file_len {
        return None;
    }
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; sz];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn build_sound_priority_order(manifest: &SoundManifest) -> Vec<String> {
    let mut priority_paths: Vec<String> = Vec::new();
    let mut prio_set: HashSet<String> = HashSet::new();
    let mut push_loop_or_sound = |key: &str| {
        if let Some(lp) = manifest.loops.get(key) {
            for tr in &lp.tracks {
                if prio_set.insert(tr.clone()) {
                    priority_paths.push(tr.clone());
                }
            }
        }
        if manifest.sounds.contains_key(key) && prio_set.insert(key.to_string()) {
            priority_paths.push(key.to_string());
        }
    };

    // Tier 1: direct scenario emitters, background loops, and zoned background loops.
    for em in &manifest.emitters {
        push_loop_or_sound(&em.sound);
    }
    for bg in &manifest.background {
        push_loop_or_sound(bg);
    }
    for bz in &manifest.background_zones {
        if let Some(ref s) = bz.sound {
            push_loop_or_sound(s);
        }
    }

    // Tier 2: environment ambient loops (amb_ / _amb_ / ambiance / environments).
    for (k, lp) in &manifest.loops {
        let low = k.to_ascii_lowercase();
        if low.contains("amb_")
            || low.contains("_amb_")
            || low.contains("ambiance")
            || low.contains("environments")
        {
            for tr in &lp.tracks {
                if prio_set.insert(tr.clone()) {
                    priority_paths.push(tr.clone());
                }
            }
        }
    }

    // Tier 3: remaining lsnd tracks.
    for lp in manifest.loops.values() {
        for tr in &lp.tracks {
            if prio_set.insert(tr.clone()) {
                priority_paths.push(tr.clone());
            }
        }
    }

    // Tier 4: remaining general sound palette entries.
    for k in manifest.sounds.keys() {
        if prio_set.insert(k.clone()) {
            priority_paths.push(k.clone());
        }
    }

    priority_paths
}

/// Extract & decode Gen 4 Wwise PCM/ADPCM/Vorbis `.wem` audio payloads from sibling
/// MCC `.pck` packs into `<out_dir>/sounds/`, pruning missing un-decoded paths from
/// `manifest.sounds[..].files` so `build_ce_sounds.py` imports cleanly with zero missing-file errors.
pub fn stage_gen4_audio_files(
    map_path: Option<&Path>,
    manifest: &mut SoundManifest,
    out_dir: &Path,
) -> AudioExtractionStats {
    const MAX_WAVS_PER_MAP: usize = 256;
    let pck = collect_gen4_pcks(map_path);
    let mut stats = AudioExtractionStats {
        pck_files_opened: pck.files.len(),
        ..Default::default()
    };
    let mut open_pcks: Vec<Option<File>> = pck.files.iter().map(|p| File::open(p).ok()).collect();

    let sounds_dir = out_dir.join("sounds");
    let mut parsed_banks: HashMap<u32, (Vec<u8>, BnkContents)> = HashMap::new();
    let mut needed_bank_ids = BTreeSet::new();
    for sb in manifest.soundbanks.values() {
        for &pid in &sb.primary_ids {
            if pck.banks.contains_key(&pid) {
                needed_bank_ids.insert(pid);
            }
        }
    }
    // Limit bank parses to at most the map's soundbanks plus general SFX banks.
    for bank_id in needed_bank_ids {
        if let Some(&(fidx, off, sz)) = pck.banks.get(&bank_id) {
            if let Some(Some(f)) = open_pcks.get_mut(fidx) {
                if let Some(bk_bytes) = read_pck_slice_from_file(f, off, sz) {
                    if let Ok(parsed) = parse_bnk_hirc_and_media(&bk_bytes) {
                        parsed_banks.insert(bank_id, (bk_bytes, parsed));
                        stats.matched_banks += 1;
                    }
                }
            }
        }
    }

    let priority_paths = build_sound_priority_order(manifest);

    let mut bank_by_event: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&bid, (_, bnk)) in &parsed_banks {
        for &eid in bnk.event_actions.keys() {
            bank_by_event.entry(eid).or_default().push(bid);
        }
    }

    let mut failed_media: HashSet<u32> = HashSet::new();
    let mut decoded_media: HashMap<u32, String> = HashMap::new();

    for snd_key in priority_paths {
        let Some(sp) = manifest.sounds.get_mut(&snd_key) else {
            continue;
        };
        if sp.wwise_short_id == 0 {
            sp.files.clear();
            continue;
        }
        let mut decoded_rel: Option<String> = None;
        if let Some(bids) = bank_by_event.get(&sp.wwise_short_id) {
            stats.matched_events += 1;
            'outer: for &bid in bids {
                let Some((bk_bytes, bnk)) = parsed_banks.get(&bid) else {
                    continue;
                };
                for (mid, _stype) in bnk.media_for_event(sp.wwise_short_id) {
                    if let Some(existing) = decoded_media.get(&mid) {
                        decoded_rel = Some(existing.clone());
                        break 'outer;
                    }
                    if stats.decoded_wavs >= MAX_WAVS_PER_MAP || failed_media.contains(&mid) {
                        continue;
                    }
                    let wem_blob = if let Some(&(off, len)) = bnk.media_slices.get(&mid) {
                        bk_bytes.get(off..off + len).map(|s| s.to_vec())
                    } else if let Some(&(fidx, off, sz)) = pck.streams.get(&mid) {
                        open_pcks
                            .get_mut(fidx)
                            .and_then(|o| o.as_mut())
                            .and_then(|f| read_pck_slice_from_file(f, off, sz))
                    } else {
                        None
                    };
                    let Some(wem) = wem_blob else { continue };
                    match decode_wem_to_wav(&wem) {
                        Ok(wav) => {
                            let stem = safe_stem(&sp.tag_path);
                            let rel = format!("sounds/{stem}_{:08x}.wav", sp.wwise_short_id);
                            if std::fs::create_dir_all(&sounds_dir).is_ok()
                                && std::fs::write(out_dir.join(&rel), &wav).is_ok()
                            {
                                stats.decoded_wavs += 1;
                                decoded_media.insert(mid, rel.clone());
                                decoded_rel = Some(rel);
                                break 'outer;
                            }
                        }
                        Err(Error::Unsupported(_)) => {
                            failed_media.insert(mid);
                            stats.skipped_vorbis += 1;
                        }
                        Err(_) => {
                            failed_media.insert(mid);
                        }
                    }
                }
            }
        }
        match decoded_rel {
            Some(rel) => sp.files = vec![rel],
            None => sp.files.clear(),
        }
    }

    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_wem_pcm16(sample_rate: u32, channels: u16, samples: &[i16], extensible: bool) -> Vec<u8> {
        let pcm: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let fmt_tag: u16 = if extensible { 0xFFFE } else { 0x0001 };
        let fmt_len: u32 = if extensible { 40 } else { 16 };
        let ba = channels * 2;
        let br = sample_rate * u32::from(ba);
        let riff_len = 4 + 8 + fmt_len + 8 + pcm.len() as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_len.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&fmt_len.to_le_bytes());
        out.extend_from_slice(&fmt_tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&br.to_le_bytes());
        out.extend_from_slice(&ba.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        if extensible {
            out.extend_from_slice(&22u16.to_le_bytes());
            out.extend_from_slice(&16u16.to_le_bytes());
            out.extend_from_slice(&4u32.to_le_bytes());
            out.extend_from_slice(&1u16.to_le_bytes()); // KSDATAFORMAT_SUBTYPE_PCM
            out.extend_from_slice(&[0u8; 14]);
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(&pcm);
        out
    }

    #[test]
    fn parse_bnk_hirc_and_decode_wem_pcm_roundtrips_cleanly() {
        let wem = fake_wem_pcm16(48000, 1, &[120, -240, 360, -480], true);
        let media_id = 0x2331_219Eu32;
        let event_id = 0x6FDE_19CDu32;
        let action_id = 0x205F_6DE5u32;
        let sound_id = 0x2C2B_4C6Au32;

        let mut hirc = Vec::new();
        hirc.extend_from_slice(&3u32.to_le_bytes()); // 3 objects
        // Event (type 4): count=1, action_id
        hirc.push(4);
        hirc.extend_from_slice(&12u32.to_le_bytes());
        hirc.extend_from_slice(&event_id.to_le_bytes());
        hirc.extend_from_slice(&1u32.to_le_bytes());
        hirc.extend_from_slice(&action_id.to_le_bytes());
        // Action (type 3): scope=3, action_type=4 (Play), target=sound_id
        hirc.push(3);
        hirc.extend_from_slice(&10u32.to_le_bytes());
        hirc.extend_from_slice(&action_id.to_le_bytes());
        hirc.extend_from_slice(&[3, 4]);
        hirc.extend_from_slice(&sound_id.to_le_bytes());
        // Sound (type 2): plugin=0x00010001, stream_type=0, padding=0, media_id
        hirc.push(2);
        hirc.extend_from_slice(&16u32.to_le_bytes());
        hirc.extend_from_slice(&sound_id.to_le_bytes());
        hirc.extend_from_slice(&0x0001_0001u32.to_le_bytes());
        hirc.extend_from_slice(&0u32.to_le_bytes());
        hirc.extend_from_slice(&media_id.to_le_bytes());

        let mut bnk = Vec::new();
        bnk.extend_from_slice(b"BKHD");
        bnk.extend_from_slice(&8u32.to_le_bytes());
        bnk.extend_from_slice(&88u32.to_le_bytes());
        bnk.extend_from_slice(&0x115B_85Eu32.to_le_bytes());
        bnk.extend_from_slice(b"DIDX");
        bnk.extend_from_slice(&12u32.to_le_bytes());
        bnk.extend_from_slice(&media_id.to_le_bytes());
        bnk.extend_from_slice(&0u32.to_le_bytes());
        bnk.extend_from_slice(&(wem.len() as u32).to_le_bytes());
        bnk.extend_from_slice(b"DATA");
        bnk.extend_from_slice(&(wem.len() as u32).to_le_bytes());
        bnk.extend_from_slice(&wem);
        bnk.extend_from_slice(b"HIRC");
        bnk.extend_from_slice(&(hirc.len() as u32).to_le_bytes());
        bnk.extend_from_slice(&hirc);

        let parsed = parse_bnk_hirc_and_media(&bnk).unwrap();
        assert_eq!(parsed.version, 88);
        let sources = parsed.media_for_event(event_id);
        assert_eq!(sources, vec![(media_id, 0)]);
        let (off, len) = parsed.media_slices[&media_id];
        let wav = decode_wem_to_wav(&bnk[off..off + len]).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1); // standard PCM
        assert_eq!(&wav[44..], &[120i16, -240, 360, -480].into_iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<_>>()[..]);

        // Truncated/corrupt 0xFFFF Wwise Vorbis returns clean Unsupported error without panicking,
        // and out-of-bounds/oversized PCK slices are rejected before allocation.
        let mut bad_vorb = fake_wem_pcm16(48000, 1, &[0, 0], false);
        bad_vorb[20..22].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert!(matches!(decode_wem_to_wav(&bad_vorb), Err(Error::Unsupported(_))));

        let tmp_pck = std::env::temp_dir().join("blam_cache_pck_bounds_test.bin");
        std::fs::write(&tmp_pck, &[1u8; 16]).unwrap();
        let mut f = File::open(&tmp_pck).unwrap();
        assert!(read_pck_slice_from_file(&mut f, 8, 16).is_none());
        assert!(read_pck_slice_from_file(&mut f, u64::MAX - 4, 8).is_none());
        assert!(read_pck_slice_from_file(&mut f, 0, (MAX_WEM_SLICE_BYTES + 1) as u32).is_none());
        assert_eq!(read_pck_slice_from_file(&mut f, 4, 4).unwrap().len(), 4);
        let _ = std::fs::remove_file(&tmp_pck);
    }

    #[test]
    fn sound_priority_expands_lsnd_emitters_and_backgrounds_ahead_of_alphabetical_ca_sounds() {
        let mut manifest = SoundManifest {
            game: "halo4_mcc",
            emitters: Vec::new(),
            background: Vec::new(),
            background_zones: Vec::new(),
            sound_environments: BTreeMap::new(),
            soundbanks: BTreeMap::new(),
            loops: BTreeMap::new(),
            sounds: BTreeMap::new(),
        };
        manifest.emitters.push(EmitterSpec {
            pos: [1.0, 2.0, 3.0],
            rot: [0.0, 0.0, 0.0],
            sound: "sound\\environments\\valhalla\\amb_mancannon".into(),
            attached_to: "man_cannon".into(),
            marker: "launch".into(),
        });
        manifest.background.push("sound\\environments\\valhalla\\amb_ext_main".into());
        manifest.loops.insert(
            "sound\\environments\\valhalla\\amb_mancannon".into(),
            LoopSpec {
                tag_path: "sound\\environments\\valhalla\\amb_mancannon".into(),
                tracks: vec!["sound\\environments\\valhalla\\mancannon_in".into()],
                track_count: 1,
                min_distance: 1.0,
                max_distance: 20.0,
            },
        );
        manifest.loops.insert(
            "sound\\environments\\valhalla\\amb_ext_main".into(),
            LoopSpec {
                tag_path: "sound\\environments\\valhalla\\amb_ext_main".into(),
                tracks: vec!["sound\\environments\\valhalla\\wind_loop".into()],
                track_count: 1,
                min_distance: 1.0,
                max_distance: 20.0,
            },
        );
        manifest.loops.insert(
            "sound\\ca\\ca_beep_01".into(),
            LoopSpec {
                tag_path: "sound\\ca\\ca_beep_01".into(),
                tracks: vec!["sound\\ca\\ca_beep_01_start".into()],
                track_count: 1,
                min_distance: 0.5,
                max_distance: 7.0,
            },
        );
        for p in [
            "sound\\ca\\ca_beep_01_start",
            "sound\\environments\\valhalla\\mancannon_in",
            "sound\\environments\\valhalla\\wind_loop",
        ] {
            manifest.sounds.insert(
                p.into(),
                SoundSpec {
                    tag_path: p.into(),
                    wwise_short_id: 1,
                    soundbank: None,
                    rate: 48000,
                    channels: 1,
                    compression: "pcm",
                    min_distance: 1.0,
                    max_distance: 20.0,
                    gain: 0.0,
                    pitch: 1.0,
                    files: vec![],
                },
            );
        }
        let order = build_sound_priority_order(&manifest);
        assert_eq!(order[0], "sound\\environments\\valhalla\\mancannon_in");
        assert_eq!(order[1], "sound\\environments\\valhalla\\wind_loop");
        assert_eq!(order[2], "sound\\ca\\ca_beep_01_start");
    }

    #[test]
    fn optional_live_gen4_mcc_decodes_wwise_vorbis_pck_streams() {
        let pck_path = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo4\sound\pc\sfxbank.pck",
        );
        if !pck_path.is_file() {
            return;
        }
        let mut f = File::open(pck_path).unwrap();
        let mut hdr = [0u8; 0x1C];
        f.read_exact(&mut hdr).unwrap();
        let hdr_sz = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
        f.seek(SeekFrom::Start(0)).unwrap();
        let mut toc_buf = vec![0u8; (hdr_sz + 8).min(32 * 1024 * 1024)];
        f.read_exact(&mut toc_buf).unwrap();
        let toc = parse_akpk_toc(&toc_buf).unwrap();
        let mut decoded_vorbis = 0usize;
        for b in toc.banks.iter().take(15) {
            let Some(off) = b.byte_offset() else { continue };
            let Some(bk) = read_pck_slice_from_file(&mut f, off, b.size) else { continue };
            let Ok(parsed) = parse_bnk_hirc_and_media(&bk) else { continue };
            for &(moff, mlen) in parsed.media_slices.values() {
                if let Some(wem) = bk.get(moff..moff + mlen) {
                    if wem.len() >= 22 && u16::from_le_bytes([wem[20], wem[21]]) == 0xFFFF {
                        let wav = decode_wem_to_wav(wem).expect("decode live H4 0xFFFF WEM");
                        assert_eq!(&wav[0..4], b"RIFF");
                        assert!(wav.len() > 44);
                        decoded_vorbis += 1;
                        if decoded_vorbis >= 3 {
                            return;
                        }
                    }
                }
            }
        }
        assert!(decoded_vorbis >= 1, "expected at least one decoded live 0xFFFF WEM");
    }

    #[test]
    fn optional_live_gen4_snde_and_fogg_stay_physically_bounded() {
        for p in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo4\maps\ca_basin.map",
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\halo4\maps\z11_valhalla.map",
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\groundhog\maps\ca_lockout.map",
        ] {
            let path = Path::new(p);
            if !path.is_file() {
                continue;
            }
            let map = CacheFile::open(path).unwrap();
            let mut count = 0usize;
            for t in map.tags_of(SNDE) {
                if let Some(se) = inspect_snde(&map, t.datum) {
                    assert!(se.room_intensity.is_finite() && (-100.0..=20.0).contains(&se.room_intensity), "{p}: room_intensity={}", se.room_intensity);
                    assert!(se.reverb_intensity.is_finite() && (-100.0..=20.0).contains(&se.reverb_intensity));
                    assert!(se.decay_time.is_finite() && (0.05..=20.0).contains(&se.decay_time));
                    assert!(se.decay_hf_ratio.is_finite() && (0.1..=2.0).contains(&se.decay_hf_ratio));
                    count += 1;
                }
            }
            assert!(count >= 1, "expected snde tags in {p}");
            if let Some(atmo) = crate::h4::atmosphere::extract_atmosphere(&map) {
                assert!(atmo.fog_max_wu.is_finite() && atmo.fog_max_wu >= atmo.fog_start_wu, "{p}: fog_max_wu={}", atmo.fog_max_wu);
                if let Some(bh) = atmo.sky_fog_base_height_wu {
                    assert!(bh.is_finite());
                }
            }
        }
    }
}
