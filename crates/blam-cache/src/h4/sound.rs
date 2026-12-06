//! Gen 4 (Halo 4 MCC / Halo 2: Anniversary MP) Wwise `snd!`, `sbnk`, `lsnd`,
//! `snde`, `AKPK` `.pck` container TOC, and `sounds.json` manifest extraction (`G6.1`).
//!
//! Verified on live MCC `z11_valhalla.map`, `ca_ascension.map`, and
//! `halo4/sound/pc/sfxbank.pck`:
//! - `snd!`: `wwise_short_id: u32 @ +0x0C`, `max_distance: f32 @ +0x18`,
//!   `sbnk` TagRef `@ +0x28`.
//! - `sbnk`: Wwise soundbank event/bank entry blocks `@ +0x0C`, `+0x30`, `+0x54`.
//! - `lsnd`: `max_distance: f32 @ +0x20`, `tracks` block `@ +0x24`.
//! - `snde`: acoustic reverb floats (`decay_time @ +0x08`, `reverb_intensity @ +0x1C`).
//! - `sbsp`: `clusters @ +0x154` (stride `0x80`), `sound_env_palette @ +0x1B4`
//!   (stride `0x98`: `snde @ +0x04`).
//! - `AKPK` `.pck` packs: `magic="AKPK"`, `hdr_size @ 0x04`, `lang_map_size @ 0x0C`,
//!   `bank_lut_size @ 0x10`, `stream_lut_size @ 0x14`, 20-byte LUT entries
//!   `(id, block_size, size, start_block, lang_id)`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::detect::Game;
use crate::h4::cache::{i16_at, u32_at, CacheFile, TagEntry};
use crate::h4::Group;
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
    pub room_intensity: f32,
    pub room_intensity_hf: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections_delay: f32,
    pub reverb_intensity: f32,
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

/// Parse a Gen 4 `snde` reverb tag.
pub fn inspect_snde(map: &CacheFile, snde_datum: u32) -> Option<SoundEnvironment> {
    let entry = map.entry(snde_datum)?;
    if entry.group != SNDE {
        return None;
    }
    let off = entry.offset?;
    Some(SoundEnvironment {
        tag_path: tag_label(entry),
        room_intensity: clean_f32(f32_at(&map.data, off).unwrap_or(0.0), 0.0),
        room_intensity_hf: clean_f32(f32_at(&map.data, off + 0x04).unwrap_or(0.0), 0.0),
        decay_time: clean_f32(f32_at(&map.data, off + 0x08).unwrap_or(1.0), 1.0),
        decay_hf_ratio: clean_f32(f32_at(&map.data, off + 0x0C).unwrap_or(0.83), 0.83),
        reflections_delay: clean_f32(f32_at(&map.data, off + 0x14).unwrap_or(0.007), 0.007),
        reverb_intensity: clean_f32(f32_at(&map.data, off + 0x1C).unwrap_or(0.0), 0.0),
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

/// Parse a Gen 4 `lsnd` tag.
pub fn inspect_lsnd(map: &CacheFile, lsnd_datum: u32) -> Option<LoopSpec> {
    let entry = map.entry(lsnd_datum)?;
    if entry.group != LSND {
        return None;
    }
    let off = entry.offset?;
    let max_distance = clean_f32(f32_at(&map.data, off + 0x20).unwrap_or(20.0), 20.0);
    let mut track_count = 0usize;
    let mut tracks = Vec::new();
    if let Some((tc, tp)) = map.block_checked(off + 0x24, 0x3C) {
        track_count = tc;
        for i in 0..tc {
            let to = tp + i * 0x3C;
            if let Some(name) = u32_at(&map.data, to).and_then(|id| map.string_id(id)) {
                tracks.push(name);
            }
        }
    }
    Some(LoopSpec {
        tag_path: tag_label(entry),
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

    if let Some(sbsp_off) = map.singleton(Group::new(b"sbsp")).and_then(|t| t.offset) {
        let palette: Vec<(Option<String>, Option<String>)> = map
            .block_checked(sbsp_off + 0x1B4, STRIDE_BSP_SOUND_PALETTE)
            .map(|(pc, pp)| {
                (0..pc)
                    .map(|i| {
                        let po = pp + i * STRIDE_BSP_SOUND_PALETTE;
                        let snde = follow_tag(map, po + 0x04, SNDE).map(tag_label);
                        let lsnd = follow_tag(map, po + 0x20, LSND).map(tag_label);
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
