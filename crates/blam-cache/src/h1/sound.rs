//! Halo 1 (MCC & Classic PC/CE) sound, soundscape, reverb, FSB5/lst.bin, and WAV
//! extraction (`G6.1`).
//!
//! Covers:
//! - Tag metadata for `snd!`, `lsnd`, and `snde` (acoustic reverb presets),
//!   plus scenario `sound_scenery` (`+0x2DC`/`+0x2E8`), object `lsnd` attachments
//!   (`+0x140`), and `sbsp` cluster background soundscapes (`+0x1FC`) and sound
//!   environments (`+0x208`).
//! - H1 MCC `sound/pc/lst/*.lst.bin` index tables and `FSB5` bank headers
//!   (`sounds_adpcm.fsb`, `sounds_stream.fsb`, `sounds_music.fsb`, etc.).
//! - Classic PC/CE `sounds.map` header/path index and inline `snd!` PCM/ADPCM
//!   WAV export helper matching `h2`/`h3` `sounds.json` manifest schema.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Group, Struct};
use crate::Error;

const SND: Group = Group::new(b"snd!");
const LSND: Group = Group::new(b"lsnd");
const SNDE: Group = Group::new(b"snde");
const MAX_LST_ENTRIES: usize = 250_000;

fn clean_f32(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

fn cstr(bytes: &[u8]) -> String {
    let nul = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..nul]).into_owned()
}

fn safe_stem(path: &str) -> String {
    path.replace(['\\', ' ', '.'], "_").to_lowercase()
}

/// Decoded PCM16 audio frame buffer ready for WAV export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmAudio {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

/// Encode mono or stereo signed 16-bit PCM frames into a RIFF/WAVE byte buffer.
pub fn encode_wav_pcm16(sample_rate: u32, channels: u16, samples: &[i16]) -> Result<Vec<u8>, Error> {
    if sample_rate == 0 || channels == 0 {
        return Err(Error::Format(format!(
            "invalid WAV format: rate={sample_rate}, channels={channels}"
        )));
    }
    let data_len = u32::try_from(samples.len().saturating_mul(2))
        .map_err(|_| Error::Format("WAV PCM buffer exceeds 4 GiB RIFF limit".into()))?;
    let riff_len = 36u32
        .checked_add(data_len)
        .ok_or_else(|| Error::Format("WAV RIFF size overflow".into()))?;
    let block_align = channels.saturating_mul(2);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));

    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

/// Write signed 16-bit PCM frames as a standard RIFF/WAVE `.wav` file.
pub fn write_wav_pcm16(
    path: &Path,
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
) -> Result<(), Error> {
    let bytes = encode_wav_pcm16(sample_rate, channels, samples)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| Error::Io(parent.to_path_buf(), e))?;
    }
    std::fs::write(path, bytes).map_err(|e| Error::Io(path.to_path_buf(), e))
}

const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

fn ima_step(nibble: u8, predictor: &mut i32, index: &mut i32) -> i16 {
    let step = IMA_STEP_TABLE[*index as usize];
    let mut diff = step >> 3;
    if (nibble & 4) != 0 {
        diff += step;
    }
    if (nibble & 2) != 0 {
        diff += step >> 1;
    }
    if (nibble & 1) != 0 {
        diff += step >> 2;
    }
    if (nibble & 8) != 0 {
        *predictor -= diff;
    } else {
        *predictor += diff;
    }
    *predictor = (*predictor).clamp(-32768, 32767);
    *index = (*index + IMA_INDEX_TABLE[(nibble & 0x0F) as usize]).clamp(0, 88);
    *predictor as i16
}

/// Decode standard Xbox / Halo 1 IMA ADPCM blocks (36 bytes per channel per 64 samples).
pub fn decode_xbox_adpcm(data: &[u8], channels: u16) -> Vec<i16> {
    let ch = usize::from(channels).max(1);
    let block_size = ch * 36;
    if block_size == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for block in data.chunks_exact(block_size) {
        let mut predictors = vec![0i32; ch];
        let mut indices = vec![0i32; ch];
        let mut chan_samples = vec![Vec::with_capacity(65); ch];
        for c in 0..ch {
            let hdr = &block[c * 4..c * 4 + 4];
            let p = i16::from_le_bytes([hdr[0], hdr[1]]) as i32;
            let idx = (hdr[2] as i32).clamp(0, 88);
            predictors[c] = p;
            indices[c] = idx;
            chan_samples[c].push(p as i16);
        }
        for group in 0..8 {
            for c in 0..ch {
                let off = ch * 4 + (group * ch + c) * 4;
                for byte in &block[off..off + 4] {
                    let s0 = ima_step(byte & 0x0F, &mut predictors[c], &mut indices[c]);
                    let s1 = ima_step((byte >> 4) & 0x0F, &mut predictors[c], &mut indices[c]);
                    chan_samples[c].push(s0);
                    chan_samples[c].push(s1);
                }
            }
        }
        let frames = chan_samples[0].len();
        for f in 0..frames {
            for c in 0..ch {
                out.push(chan_samples[c][f]);
            }
        }
    }
    out
}

/// Parsed H1 MCC `.lst.bin` mapping (`snd!` tag path -> FSB5 subsong span).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LstEntry {
    pub tag_path: String,
    pub start_subsong: u32,
    pub subsong_count: u32,
}

/// Parse an H1 MCC `sound/pc/lst/*.lst.bin` index table safely.
pub fn parse_lst_bin(bytes: &[u8]) -> Result<Vec<LstEntry>, Error> {
    if bytes.len() < 8 {
        return Err(Error::Format("H1 .lst.bin shorter than 8 bytes".into()));
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    if count > MAX_LST_ENTRIES {
        return Err(Error::Format(format!(
            "H1 .lst.bin entry count {count} exceeds limit {MAX_LST_ENTRIES}"
        )));
    }
    let mut out = Vec::with_capacity(count);
    let mut off = 8usize;
    for _ in 0..count {
        let len = bytes
            .get(off..off + 4)
            .ok_or_else(|| Error::Format("truncated H1 .lst.bin name length".into()))?;
        let slen = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
        off += 4;
        let name_end = off
            .checked_add(slen)
            .and_then(|e| e.checked_add(8))
            .ok_or_else(|| Error::Format("H1 .lst.bin entry overflow".into()))?;
        if name_end > bytes.len() {
            return Err(Error::Format("truncated H1 .lst.bin entry payload".into()));
        }
        let tag_path = String::from_utf8_lossy(&bytes[off..off + slen]).into_owned();
        off += slen;
        let start_subsong = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let subsong_count = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap());
        off += 8;
        out.push(LstEntry {
            tag_path,
            start_subsong,
            subsong_count,
        });
    }
    Ok(out)
}

/// Parsed FMOD `FSB5` container header metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fsb5Header {
    pub version: u32,
    pub num_samples: u32,
    pub sample_header_size: u32,
    pub name_table_size: u32,
    pub data_size: u32,
    pub mode: u32,
}

impl Fsb5Header {
    /// Human-readable codec label for the `FSB5` `mode` field.
    pub fn codec_name(&self) -> &'static str {
        match self.mode {
            1 => "pcm8",
            2 => "pcm16",
            3 => "pcm24",
            4 => "pcm32",
            5 => "pcm_float",
            6 => "gc_adpcm",
            7 => "ima_adpcm",
            8 => "vag",
            9 => "hevag",
            10 => "xma",
            11 => "mpeg",
            12 => "celt",
            13 => "at9",
            14 => "xwma",
            15 => "vorbis",
            _ => "unknown",
        }
    }
}

/// Parse a 28+-byte FMOD `FSB5` bank header safely.
pub fn parse_fsb5_header(bytes: &[u8]) -> Option<Fsb5Header> {
    if bytes.get(0..4)? != b"FSB5" || bytes.len() < 28 {
        return None;
    }
    Some(Fsb5Header {
        version: u32::from_le_bytes(bytes[4..8].try_into().ok()?),
        num_samples: u32::from_le_bytes(bytes[8..12].try_into().ok()?),
        sample_header_size: u32::from_le_bytes(bytes[12..16].try_into().ok()?),
        name_table_size: u32::from_le_bytes(bytes[16..20].try_into().ok()?),
        data_size: u32::from_le_bytes(bytes[20..24].try_into().ok()?),
        mode: u32::from_le_bytes(bytes[24..28].try_into().ok()?),
    })
}

/// Classic Halo PC/CE `sounds.map` tag index entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CeSoundsMapEntry {
    pub path: String,
    pub size: u32,
    pub offset: u32,
}

/// Parse tag paths and offsets from a classic Halo CE `sounds.map` buffer.
pub fn parse_ce_sounds_map_index(bytes: &[u8]) -> Result<Vec<CeSoundsMapEntry>, Error> {
    if bytes.len() < 16 {
        return Err(Error::Format("sounds.map shorter than 16 bytes".into()));
    }
    let kind = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if kind != 2 {
        return Err(Error::Format(format!(
            "unexpected sounds.map header type {kind} (expected 2)"
        )));
    }
    let names_off = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let index_off = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let count = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    if count > MAX_LST_ENTRIES {
        return Err(Error::Format("sounds.map count exceeds safety cap".into()));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = index_off.saturating_add(i * 12);
        let Some(rec) = bytes.get(e..e + 12) else {
            break;
        };
        let name_rel = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]) as usize;
        let size = u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]);
        let offset = u32::from_le_bytes([rec[8], rec[9], rec[10], rec[11]]);
        let path = bytes
            .get(names_off.saturating_add(name_rel)..)
            .map(cstr)
            .unwrap_or_default();
        out.push(CeSoundsMapEntry { path, size, offset });
    }
    Ok(out)
}

/// Acoustic reverb preset from an H1 `snde` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundEnvironment {
    pub tag_path: String,
    pub priority: i16,
    pub room_intensity: f32,
    pub room_intensity_hf: f32,
    pub room_rolloff: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections_intensity: f32,
    pub reflections_delay: f32,
    pub reverb_intensity: f32,
    pub reverb_delay: f32,
    pub diffusion: f32,
    pub density: f32,
    pub hf_reference: f32,
}

/// Metadata extracted from an H1 `snd!` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoundSpec {
    pub tag_path: String,
    pub rate: u32,
    pub channels: u16,
    pub compression: u16,
    pub class: u16,
    pub min_distance: f32,
    pub max_distance: f32,
    pub gain: f32,
    pub pitch: f32,
    pub files: Vec<String>,
}

/// Track inside an H1 `lsnd` looping soundscape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopTrackSpec {
    pub gain: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub start: Option<String>,
    #[serde(rename = "loop")]
    pub loop_sound: Option<String>,
    pub end: Option<String>,
}

/// Detail layer inside an H1 `lsnd` looping soundscape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopDetailSpec {
    pub sound: Option<String>,
    pub period: [f32; 2],
}

/// Looping soundscape extracted from an H1 `lsnd` tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopSpec {
    pub tag_path: String,
    pub min_distance: f32,
    pub max_distance: f32,
    pub tracks: Vec<LoopTrackSpec>,
    pub details: Vec<LoopDetailSpec>,
}

/// Placed emitter from `ssce` or object attachments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmitterSpec {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub sound: String,
    pub attached_to: String,
    pub marker: String,
}

/// Cluster background soundscape / reverb zone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundZoneSpec {
    pub bsp_index: usize,
    pub cluster: usize,
    pub sound: Option<String>,
    pub sound_environment: Option<String>,
}

/// Full Halo 1 sound manifest matching `h2`/`h3` `sounds.json`.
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
            "source": "halo1_mcc",
            "emitters": self.emitters,
            "background": self.background,
            "background_zones": self.background_zones,
            "sound_environments": self.sound_environments,
            "loops": self.loops,
            "sounds": self.sounds,
        })
    }
}

/// Parse an H1 `snde` tag.
pub fn inspect_snde(map: &CacheFile, snde_datum: u32) -> Option<SoundEnvironment> {
    let (entry, s) = map.tag(snde_datum)?;
    if entry.group != SNDE {
        return None;
    }
    Some(SoundEnvironment {
        tag_path: entry.name.clone(),
        priority: s.i16(0x04),
        room_intensity: clean_f32(s.f32(0x08), 0.0),
        room_intensity_hf: clean_f32(s.f32(0x0C), 0.0),
        room_rolloff: clean_f32(s.f32(0x10), 0.0),
        decay_time: clean_f32(s.f32(0x14), 1.49),
        decay_hf_ratio: clean_f32(s.f32(0x18), 0.83),
        reflections_intensity: clean_f32(s.f32(0x1C), 0.0),
        reflections_delay: clean_f32(s.f32(0x20), 0.007),
        reverb_intensity: clean_f32(s.f32(0x24), 0.0),
        reverb_delay: clean_f32(s.f32(0x28), 0.011),
        diffusion: clean_f32(s.f32(0x2C), 100.0),
        density: clean_f32(s.f32(0x30), 100.0),
        hf_reference: clean_f32(s.f32(0x34), 5000.0),
    })
}

/// Parse an H1 `snd!` tag into [`SoundSpec`].
pub fn inspect_snd(map: &CacheFile, snd_datum: u32) -> Option<SoundSpec> {
    let (entry, s) = map.tag(snd_datum)?;
    if entry.group != SND {
        return None;
    }
    let class = s.u16(0x04);
    let rate = match s.u16(0x06) {
        1 => 44100,
        _ => 22050,
    };
    let min_distance = clean_f32(s.f32(0x08), 1.0);
    let max_distance = clean_f32(s.f32(0x0C), 20.0);
    let channels = match s.u16(0x6C) {
        1 => 2,
        _ => 1,
    };
    let compression = s.u16(0x6E);
    let pr = s.block(0x98, 0x48);
    let mut files = Vec::new();
    let stem = safe_stem(&entry.name);
    for i in 0..pr.count {
        if let Some(p) = pr.get(i) {
            let perms = p.block(0x3C, 0x7C);
            for k in 0..perms.count {
                files.push(format!("sounds/{stem}_{i}_{k}.wav"));
            }
        }
    }
    if files.is_empty() {
        files.push(format!("sounds/{stem}_0_0.wav"));
    }
    Some(SoundSpec {
        tag_path: entry.name.clone(),
        rate,
        channels,
        compression,
        class,
        min_distance,
        max_distance,
        gain: 1.0,
        pitch: 1.0,
        files,
    })
}

/// Parse an H1 `lsnd` tag and collect its child `snd!` tags.
pub fn inspect_lsnd(
    map: &CacheFile,
    lsnd_datum: u32,
    sounds: &mut BTreeMap<String, SoundSpec>,
) -> Option<LoopSpec> {
    let (entry, s) = map.tag(lsnd_datum)?;
    if entry.group != LSND {
        return None;
    }
    let max_distance = clean_f32(s.f32(0x20), 20.0);
    let mut resolve_snd = |r: Option<crate::h1::cache::TagRef>| -> Option<String> {
        let tr = r?;
        if tr.group != SND {
            return None;
        }
        let spec = inspect_snd(map, tr.datum)?;
        let path = spec.tag_path.clone();
        sounds.entry(path.clone()).or_insert(spec);
        Some(path)
    };

    let tracks = s
        .block(0x3C, 0xA0)
        .iter()
        .map(|t| LoopTrackSpec {
            gain: clean_f32(t.f32(0x04), 1.0),
            fade_in: clean_f32(t.f32(0x08), 0.0),
            fade_out: clean_f32(t.f32(0x0C), 0.0),
            start: resolve_snd(t.tagref(0x58)),
            loop_sound: resolve_snd(t.tagref(0x68)),
            end: resolve_snd(t.tagref(0x78)),
        })
        .collect();

    let details = s
        .block(0x48, 0x68)
        .iter()
        .map(|d| LoopDetailSpec {
            sound: resolve_snd(d.tagref(0x00)),
            period: [clean_f32(d.f32(0x10), 1.0), clean_f32(d.f32(0x14), 5.0)],
        })
        .collect();

    Some(LoopSpec {
        tag_path: entry.name.clone(),
        min_distance: 0.0,
        max_distance,
        tracks,
        details,
    })
}

/// Collect soundscapes, spot emitters (`ssce` + attachments), and `snde` presets
/// across an entire Halo 1 map.
pub fn extract_manifest(map: &CacheFile) -> SoundManifest {
    let mut sounds = BTreeMap::new();
    let mut loops = BTreeMap::new();
    let mut sound_environments = BTreeMap::new();
    let mut emitters = Vec::new();
    let mut background_set = BTreeSet::new();
    let mut background_zones = Vec::new();

    for t in &map.tags {
        if map.tag(t.datum).is_none() {
            continue;
        }
        if t.group == SNDE {
            if let Some(env) = inspect_snde(map, t.datum) {
                sound_environments.insert(env.tag_path.clone(), env);
            }
        } else if t.group == SND {
            if let Some(spec) = inspect_snd(map, t.datum) {
                sounds.insert(spec.tag_path.clone(), spec);
            }
        } else if t.group == LSND {
            if let Some(lp) = inspect_lsnd(map, t.datum, &mut sounds) {
                loops.insert(lp.tag_path.clone(), lp);
            }
        }
    }

    if let Ok((_, scnr)) = map.scenario() {
        let mut collect_obj = |obj_datum: u32, pos: [f32; 3], rot: [f32; 3]| {
            let Some((oe, obj)) = map.tag(obj_datum) else {
                return;
            };
            for a in obj.block(0x140, 0x48).iter() {
                let Some(tr) = a.tagref(0x00) else {
                    continue;
                };
                if tr.group != LSND {
                    continue;
                }
                if let Some(lp) = inspect_lsnd(map, tr.datum, &mut sounds) {
                    let marker = a.slice(0x10, 32).map(cstr).unwrap_or_default();
                    let path = lp.tag_path.clone();
                    loops.entry(path.clone()).or_insert(lp);
                    emitters.push(EmitterSpec {
                        pos,
                        rot,
                        sound: path,
                        attached_to: oe.name.clone(),
                        marker,
                    });
                }
            }
        };

        for (inst_off, pal_off, stride) in [
            (0x210usize, 0x21Cusize, 0x48usize),
            (0x294, 0x2A0, 0x40),
            (0x2AC, 0x2B8, 0x40),
            (0x2C4, 0x2D0, 0x58),
            (0x2DC, 0x2E8, 0x28),
        ] {
            let palette: Vec<Option<u32>> = scnr
                .block(pal_off, 0x30)
                .iter()
                .map(|p| p.tagref(0x00).map(|r| r.datum))
                .collect();
            for inst in scnr.block(inst_off, stride).iter() {
                let Ok(pi) = usize::try_from(inst.i16(0x00)) else {
                    continue;
                };
                let Some(Some(obj_datum)) = palette.get(pi).copied() else {
                    continue;
                };
                let pos = inst.vec3(0x08).map(|v| clean_f32(v, 0.0));
                let rot = inst.vec3(0x14).map(|v| clean_f32(v, 0.0));
                collect_obj(obj_datum, pos, rot);
            }
        }

        // BSP cluster background sounds and sound environments across all BSPs.
        let bsp_grp = Group::new(b"sbsp");
        for (bsp_idx, b) in scnr.block(0x5A4, 0x20).iter().enumerate() {
            let bsp_size = b.u32(0x04) as usize;
            let bsp_va = b.u32(0x08);
            let bsp_off = b.u32(0x00) as usize;
            if bsp_size == 0 || bsp_off == 0 || bsp_off >= map.data.len() {
                continue;
            }
            let _ = bsp_grp;
            let hdr = Struct {
                data: &map.data,
                base_va: bsp_va,
                base_offset: bsp_off,
                at: bsp_off,
            };
            if let Some(sbsp) = map.bsp_struct(bsp_va, bsp_off, hdr.u32(0x00)) {
                // Proven live on MCC H1 `sidewinder.map`, `icefields.map`, `gephyrophobia.map`:
                // `sbsp + 0x1B4` is `weather_palette` (stride 240); `background_sound_palette`
                // sits at `sbsp + 0x1FC` (stride 116, `lsnd` @ `+0x20`) and
                // `sound_environment_palette` sits at `sbsp + 0x208` (stride 80, `snde` @ `+0x20`).
                let bg_pal: Vec<Option<String>> = sbsp
                    .block(0x1FC, 116)
                    .iter()
                    .map(|p| {
                        let tr = p.tagref(0x20)?;
                        (tr.group == LSND).then(|| map.entry(tr.datum).map(|e| e.name.clone())).flatten()
                    })
                    .collect();
                let env_pal: Vec<Option<String>> = sbsp
                    .block(0x208, 80)
                    .iter()
                    .map(|p| {
                        let tr = p.tagref(0x20)?;
                        (tr.group == SNDE).then(|| map.entry(tr.datum).map(|e| e.name.clone())).flatten()
                    })
                    .collect();
                for (ci, c) in sbsp.block(0x134, 104).iter().enumerate() {
                    let bg_idx = usize::try_from(c.i16(0x04)).ok();
                    let env_idx = usize::try_from(c.i16(0x06)).ok();
                    let sound = bg_idx.and_then(|i| bg_pal.get(i).cloned()).flatten();
                    let env = env_idx.and_then(|i| env_pal.get(i).cloned()).flatten();
                    if let Some(ref s) = sound {
                        background_set.insert(s.clone());
                    }
                    if sound.is_some() || env.is_some() {
                        background_zones.push(BackgroundZoneSpec {
                            bsp_index: bsp_idx,
                            cluster: ci,
                            sound,
                            sound_environment: env,
                        });
                    }
                }
            }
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
