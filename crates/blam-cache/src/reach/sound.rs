//! Halo: Reach MCC sound, soundscape, reverb, FSB5 `.fsb.info` bank index,
//! and `sounds.json` manifest extraction (`G6.1`).
//!
//! Verified on live MCC `20_sword_slayer.map` and `haloreach/fmod/pc/*.fsb.info`:
//! - `ugh!` (`sound_cache_file_gestalt`): `codecs @ +0x04` (stride `3`),
//!   `playback @ +0x10` (stride `0x54`: `min_dist @ +0x0C`, `max_dist @ +0x10`,
//!   `gain_db @ +0x1C`, `pitch_bounds @ +0x24`), `scales @ +0x1C` (stride `0x14`),
//!   `pitch_ranges @ +0x4C` (stride `0x0C`: encoded `first_perm`/`count @ +0x08`),
//!   `permutations @ +0x58` (stride `0x18`: FSB5 bank ID `u32 @ +0x14`).
//! - `snd!`: `flags: u16 @ 0x00`, `class: i8 @ 0x02`, `pitch_range_count: u8 @ 0x03`,
//!   `codec_idx: i16 @ 0x04`, `first_pitch_range: i16 @ 0x06`,
//!   `playback_idx: i16 @ 0x0C`, `scale_idx: i16 @ 0x0E`.
//! - `lsnd`: `min_distance @ +0x0C`, `max_distance @ +0x10`,
//!   `tracks @ +0x20` (`snd! @ +0x1C`), `details @ +0x2C`.
//! - `snde`: `room_intensity @ +0x00`, `room_intensity_hf @ +0x04`,
//!   `decay_time @ +0x0C`, `decay_hf_ratio @ +0x10`, `reflections_delay @ +0x18`,
//!   `reverb_intensity @ +0x1C`, `reverb_delay @ +0x20`, `diffusion @ +0x24`,
//!   `density @ +0x28`, `hf_reference @ +0x2C`.
//! - `sbsp`: `clusters @ +0x138` (stride `0x8C`: bounds `0..0x18`,
//!   `bg_sound_idx: i16 @ +0x1C`), `sound_env_palette @ +0x18C` (stride `0x78`:
//!   `snde @ +0x04`, `lsnd @ +0x20`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::reach::cache::{i16_at, u32_at, CacheFile, TagEntry};
use crate::reach::Group;
use crate::Error;

const UGH: Group = Group::new(b"ugh!");
const SNCL: Group = Group::new(b"sncl");
const SND: Group = Group::new(b"snd!");
const LSND: Group = Group::new(b"lsnd");
const SNDE: Group = Group::new(b"snde");

const STRIDE_CODEC: usize = 3;
const STRIDE_PLAYBACK: usize = 0x54;
const STRIDE_PITCH_RANGE: usize = 0x0C;
const STRIDE_PERMUTATION: usize = 0x18;
const STRIDE_CLUSTER: usize = 0x8C;
const STRIDE_BSP_SOUND_PALETTE: usize = 0x78;
const STRIDE_ATTACHMENT: usize = 0x20;
const STRIDE_FSB_INFO: usize = 0x118;

fn f32_at(data: &[u8], off: usize) -> Option<f32> {
    u32_at(data, off).map(f32::from_bits)
}

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn db_to_linear(db: f32) -> f32 {
    if db.is_finite() { 10f32.powf(db / 20.0) } else { 1.0 }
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

/// Parse an FMOD `*.fsb.info` companion table (`0x118` bytes/entry) mapping
/// permutation ID -> `(1-based subsong index, original asset path)`.
pub fn parse_fsb_info(bytes: &[u8]) -> HashMap<u32, (usize, String)> {
    bytes
        .chunks_exact(STRIDE_FSB_INFO)
        .enumerate()
        .map(|(i, e)| {
            let id = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let raw_path = &e[0x18..];
            let nul = raw_path.iter().position(|&c| c == 0).unwrap_or(raw_path.len());
            (id, (i + 1, String::from_utf8_lossy(&raw_path[..nul]).into_owned()))
        })
        .collect()
}

/// Acoustic reverb preset from a Reach `snde` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundEnvironment {
    pub tag_path: String,
    pub room_intensity_mb: f32,
    pub room_intensity_hf_mb: f32,
    pub room_intensity: f32,
    pub room_intensity_hf: f32,
    pub reflections_intensity: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections_delay: f32,
    pub reverb_intensity: f32,
    pub reverb_delay: f32,
    pub diffusion: f32,
    pub density: f32,
    pub hf_reference: f32,
}

/// Extracted Reach `snd!` metadata resolved against `ugh!` + `sncl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundSpec {
    pub tag_path: String,
    pub rate: u32,
    pub channels: u16,
    pub compression: u8,
    pub class: i8,
    pub min_distance: f32,
    pub max_distance: f32,
    pub gain: f32,
    pub pitch: f32,
    pub permutation_ids: Vec<u32>,
    pub files: Vec<String>,
}

/// Track inside a Reach `lsnd` looping soundscape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopTrackSpec {
    pub name: String,
    pub sound: Option<String>,
    #[serde(rename = "loop")]
    pub r#loop: Option<String>,
}

/// Looping soundscape extracted from a Reach `lsnd` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopSpec {
    pub tag_path: String,
    pub min_distance: f32,
    pub max_distance: f32,
    pub tracks: Vec<LoopTrackSpec>,
}

/// Placed emitter from scenario `ssce` or object `lsnd` attachments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmitterSpec {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub sound: String,
    pub attached_to: String,
    pub marker: String,
}

/// BSP cluster background soundscape & reverb environment zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundZoneSpec {
    pub cluster: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub sound: Option<String>,
    pub sound_environment: Option<String>,
}

/// Full Halo: Reach sound manifest matching `h2`/`h3` `sounds.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundManifest {
    pub emitters: Vec<EmitterSpec>,
    pub background: Vec<String>,
    pub background_zones: Vec<BackgroundZoneSpec>,
    pub sound_environments: BTreeMap<String, SoundEnvironment>,
    pub loops: BTreeMap<String, LoopSpec>,
    pub sounds: BTreeMap<String, SoundSpec>,
}

impl SoundManifest {
    /// Emit `sounds.json` matching `h2`/`h3` manifest schema.
    pub fn to_sounds_json(&self) -> Value {
        json!({
            "source": "haloreach_mcc",
            "emitters": self.emitters,
            "background": self.background,
            "background_zones": self.background_zones,
            "sound_environments": self.sound_environments,
            "loops": self.loops,
            "sounds": self.sounds,
        })
    }
}

/// Extract a Reach `snde` reverb tag.
pub fn inspect_snde(map: &CacheFile, snde_datum: u32) -> Option<SoundEnvironment> {
    let entry = map.entry(snde_datum)?;
    if entry.group != SNDE {
        return None;
    }
    let off = entry.offset?;
    let ri = clean_f32(f32_at(&map.data, off).unwrap_or(0.0), 0.0);
    let rihf = clean_f32(f32_at(&map.data, off + 0x04).unwrap_or(0.0), 0.0);
    let refl_i = clean_f32(f32_at(&map.data, off + 0x14).unwrap_or(0.0), 0.0);
    Some(SoundEnvironment {
        tag_path: entry.name.clone(),
        room_intensity_mb: ri,
        room_intensity_hf_mb: rihf,
        room_intensity: ri,
        room_intensity_hf: rihf,
        reflections_intensity: refl_i,
        decay_time: clean_f32(f32_at(&map.data, off + 0x0C).unwrap_or(1.49), 1.49),
        decay_hf_ratio: clean_f32(f32_at(&map.data, off + 0x10).unwrap_or(0.83), 0.83),
        reflections_delay: clean_f32(f32_at(&map.data, off + 0x18).unwrap_or(0.007), 0.007),
        reverb_intensity: clean_f32(f32_at(&map.data, off + 0x1C).unwrap_or(0.0), 0.0),
        reverb_delay: clean_f32(f32_at(&map.data, off + 0x20).unwrap_or(0.011), 0.011),
        diffusion: clean_f32(f32_at(&map.data, off + 0x24).unwrap_or(100.0), 100.0),
        density: clean_f32(f32_at(&map.data, off + 0x28).unwrap_or(100.0), 100.0),
        hf_reference: clean_f32(f32_at(&map.data, off + 0x2C).unwrap_or(5000.0), 5000.0),
    })
}

/// Extract a Reach `snd!` tag using the map's `ugh!` gestalt and `sncl` defaults.
pub fn inspect_snd(map: &CacheFile, snd_datum: u32) -> Option<SoundSpec> {
    let entry = map.entry(snd_datum)?;
    if entry.group != SND {
        return None;
    }
    let off = entry.offset?;
    let class = map.data.get(off + 0x02).copied().unwrap_or(0) as i8;
    let pr_count = map.data.get(off + 0x03).copied().unwrap_or(0) as usize;
    let codec_idx = i16_at(&map.data, off + 0x04).unwrap_or(-1);
    let first_pr = i16_at(&map.data, off + 0x06).unwrap_or(-1);
    let pb_idx = i16_at(&map.data, off + 0x0C).unwrap_or(-1);

    let mut rate = 44100u32;
    let mut channels = 1u16;
    let mut compression = 0u8;
    let mut min_distance = 1.0f32;
    let mut max_distance = 25.0f32;
    let mut gain = 1.0f32;
    let mut pitch = 1.0f32;
    let mut permutation_ids = Vec::new();

    if let Some(ugh_off) = map.first(UGH).and_then(|t| t.offset) {
        if let Ok(ci) = usize::try_from(codec_idx) {
            let (cc, cp) = map.block(ugh_off + 0x04, STRIDE_CODEC);
            if ci < cc {
                let co = cp + ci * STRIDE_CODEC;
                let sr_type = map.data.get(co).copied().unwrap_or(1);
                let enc = map.data.get(co + 1).copied().unwrap_or(0);
                compression = map.data.get(co + 2).copied().unwrap_or(0);
                rate = match sr_type {
                    0 => 22050,
                    1 => 44100,
                    2 => 32000,
                    _ => 48000,
                };
                channels = if enc == 1 { 2 } else { 1 };
            }
        }
        if let Ok(pi) = usize::try_from(pb_idx) {
            let (pbc, pbp) = map.block(ugh_off + 0x10, STRIDE_PLAYBACK);
            if pi < pbc {
                let po = pbp + pi * STRIDE_PLAYBACK;
                let lo = clean_f32(f32_at(&map.data, po + 0x0C).unwrap_or(0.0), 0.0);
                let hi = clean_f32(f32_at(&map.data, po + 0x10).unwrap_or(0.0), 0.0);
                if hi > 0.0 {
                    min_distance = lo;
                    max_distance = hi;
                }
                gain = db_to_linear(f32_at(&map.data, po + 0x1C).unwrap_or(0.0));
                let cents_lo = i16_at(&map.data, po + 0x24).unwrap_or(0) as f32;
                let cents_hi = i16_at(&map.data, po + 0x26).unwrap_or(0) as f32;
                let avg_cents = 0.5 * (cents_lo + cents_hi);
                pitch = 2f32.powf(avg_cents / 1200.0);
            }
        }
        if let Ok(start_pr) = usize::try_from(first_pr) {
            let (prc, prp) = map.block(ugh_off + 0x4C, STRIDE_PITCH_RANGE);
            let (pmc, pmp) = map.block(ugh_off + 0x58, STRIDE_PERMUTATION);
            for k in 0..pr_count {
                let ri = start_pr + k;
                if ri >= prc {
                    break;
                }
                let encoded = u32_at(&map.data, prp + ri * STRIDE_PITCH_RANGE + 0x08).unwrap_or(0);
                let first_perm = (encoded & 0xFFFFF) as usize;
                let perm_cnt = ((encoded >> 26) & 0x3F).max(1) as usize;
                for pi in first_perm..(first_perm + perm_cnt).min(pmc) {
                    if let Some(id) = u32_at(&map.data, pmp + pi * STRIDE_PERMUTATION + 0x14) {
                        if id != 0 {
                            permutation_ids.push(id);
                        }
                    }
                }
            }
        }
    }

    if max_distance <= 0.0 {
        if let Some(sncl_off) = map.first(SNCL).and_then(|t| t.offset) {
            if let Ok(ci) = usize::try_from(class) {
                let (cc, cp) = map.block(sncl_off, 0x68);
                if ci < cc {
                    let lo = clean_f32(f32_at(&map.data, cp + ci * 0x68 + 0x1C).unwrap_or(1.0), 1.0);
                    let hi = clean_f32(f32_at(&map.data, cp + ci * 0x68 + 0x20).unwrap_or(25.0), 25.0);
                    if hi > 0.0 {
                        min_distance = lo;
                        max_distance = hi;
                    }
                }
            }
        }
    }

    let stem = safe_stem(&entry.name);
    let files = if permutation_ids.is_empty() {
        vec![format!("sounds/{stem}_0.wav")]
    } else {
        (0..permutation_ids.len())
            .map(|i| format!("sounds/{stem}_{i}.wav"))
            .collect()
    };

    Some(SoundSpec {
        tag_path: entry.name.clone(),
        rate,
        channels,
        compression,
        class,
        min_distance,
        max_distance,
        gain,
        pitch,
        permutation_ids,
        files,
    })
}

/// Extract a Reach `lsnd` looping soundscape and its referenced `snd!` tags.
pub fn inspect_lsnd(
    map: &CacheFile,
    lsnd_datum: u32,
    sounds: &mut BTreeMap<String, SoundSpec>,
) -> Option<LoopSpec> {
    let entry = map.entry(lsnd_datum)?;
    if entry.group != LSND {
        return None;
    }
    let off = entry.offset?;
    let min_distance = clean_f32(f32_at(&map.data, off + 0x0C).unwrap_or(0.0), 0.0);
    let max_distance = clean_f32(f32_at(&map.data, off + 0x10).unwrap_or(20.0), 20.0);

    let (tc, tp) = map.block(off + 0x20, 0x90);
    let mut tracks = Vec::with_capacity(tc);
    for i in 0..tc {
        let to = tp + i * 0x90;
        let name = u32_at(&map.data, to)
            .map(|id| map.string(id).to_string())
            .unwrap_or_default();
        let sound = follow_tag(map, to + 0x1C, SND).and_then(|se| {
            let spec = inspect_snd(map, se.datum)?;
            let p = spec.tag_path.clone();
            sounds.entry(p.clone()).or_insert(spec);
            Some(p)
        });
        tracks.push(LoopTrackSpec { name, sound: sound.clone(), r#loop: sound });
    }

    Some(LoopSpec {
        tag_path: entry.name.clone(),
        min_distance,
        max_distance,
        tracks,
    })
}

/// Collect soundscapes, spot emitters, and `snde` presets from a Reach map.
pub fn extract_manifest(map: &CacheFile) -> SoundManifest {
    let mut sounds = BTreeMap::new();
    let mut loops = BTreeMap::new();
    let mut sound_environments = BTreeMap::new();
    let mut emitters = Vec::new();
    let mut background_set = BTreeSet::new();
    let mut background_zones = Vec::new();

    for t in &map.tags {
        if t.offset.is_none() {
            continue;
        }
        if t.group == SNDE {
            if let Some(env) = inspect_snde(map, t.datum) {
                sound_environments.insert(env.tag_path.clone(), env);
            }
        } else if t.group == LSND {
            if let Some(lp) = inspect_lsnd(map, t.datum, &mut sounds) {
                loops.insert(lp.tag_path.clone(), lp);
            }
        } else if t.group == SND {
            if let Some(sp) = inspect_snd(map, t.datum) {
                sounds.insert(sp.tag_path.clone(), sp);
            }
        }
    }

    if let Some(scnr_off) = map.first(Group::new(b"scnr")).and_then(|t| t.offset) {
        for &(list_rel, stride, pal_rel) in &[
            (0x0FCusize, 0xDCusize, 0x108usize),
            (0x180usize, 0xE4usize, 0x18Cusize),
            (0x600usize, 0xD8usize, 0x60Cusize),
        ] {
            let (pc, pp) = map.block(scnr_off + pal_rel, 0x20);
            let palette: Vec<Option<u32>> = (0..pc)
                .map(|i| map.tagref(pp + i * 0x20).map(|(_, d)| d))
                .collect();
            let (nc, np) = map.block(scnr_off + list_rel, stride);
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
                let (ac, ap) = map.block(obj_off + 0x104, STRIDE_ATTACHMENT);
                for a in 0..ac {
                    let ao = ap + a * STRIDE_ATTACHMENT;
                    let Some(lp_entry) = follow_tag(map, ao, LSND) else {
                        continue;
                    };
                    if let Some(lp) = inspect_lsnd(map, lp_entry.datum, &mut sounds) {
                        let path = lp.tag_path.clone();
                        loops.entry(path.clone()).or_insert(lp);
                        let marker = u32_at(&map.data, ao + 0x10)
                            .map(|id| map.string(id).to_string())
                            .unwrap_or_default();
                        emitters.push(EmitterSpec {
                            pos,
                            rot,
                            sound: path,
                            attached_to: obj_entry.name.clone(),
                            marker,
                        });
                    }
                }
            }
        }
    }

    for sbsp_off in map.tags.iter().filter(|t| t.group == Group::new(b"sbsp")).filter_map(|t| t.offset) {
        let (pc, pp) = map.block(sbsp_off + 0x18C, STRIDE_BSP_SOUND_PALETTE);
        let palette: Vec<(Option<String>, Option<String>)> = (0..pc)
            .map(|i| {
                let po = pp + i * STRIDE_BSP_SOUND_PALETTE;
                let snde = follow_tag(map, po + 0x04, SNDE).map(|e| e.name.clone());
                let lsnd = follow_tag(map, po + 0x20, LSND).map(|e| e.name.clone());
                (lsnd, snde)
            })
            .collect();

        let (cc, cp) = map.block(sbsp_off + 0x138, STRIDE_CLUSTER);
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

    SoundManifest {
        emitters,
        background: background_set.into_iter().collect(),
        background_zones,
        sound_environments,
        loops,
        sounds,
    }
}
