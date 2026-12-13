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
    path.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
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
        let Some(e) = i.checked_mul(12).and_then(|o| index_off.checked_add(o)) else {
            break;
        };
        let Some(rec) = e.checked_add(12).and_then(|end| bytes.get(e..end)) else {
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
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    pub loop_file: Option<String>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternate_loop: Option<String>,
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
    /// The Halo 1 looping sound tag has a maximum distance and no minimum:
    /// left out, so a loop's samples keep their own (the level generator
    /// takes a loop's bounds only when it has both).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_distance: Option<f32>,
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
    /// Emit `sounds.json` matching `h2`/`h3` manifest schema (`"halo1_mcc"` source).
    pub fn to_sounds_json(&self) -> Value {
        self.to_sounds_json_for("halo1_mcc")
    }

    /// Emit `sounds.json` with an explicit `"source"` identifier (`"halo1_mcc"` or `"halo1_classic"`).
    pub fn to_sounds_json_for(&self, source: &str) -> Value {
        json!({
            "source": source,
            "emitters": self.emitters,
            "background": self.background,
            "background_zones": self.background_zones,
            "sound_environments": self.sound_environments,
            "loops": self.loops,
            "sounds": self.sounds,
        })
    }
}

struct CePermPart<'a> {
    compression: u16,
    next: u16,
    data: &'a [u8],
}

fn write_ce_chains(
    stem: &str,
    rate: u32,
    channels: u16,
    chains: Vec<Vec<CePermPart<'_>>>,
    write_loop: bool,
    sounds_dir: &Path,
) -> Result<(Vec<String>, Option<String>), Error> {
    let mut files = Vec::new();
    let mut joined_pcm: Vec<i16> = Vec::new();
    let mut first_ogg: Option<String> = None;

    for (k, chain) in chains.into_iter().enumerate() {
        let Some(first) = chain.first() else {
            continue;
        };
        if first.compression == 3 {
            let rel = format!("sounds/{stem}_v{k}.ogg");
            let mut ogg = Vec::new();
            for part in chain {
                ogg.extend_from_slice(part.data);
            }
            if !ogg.is_empty() {
                let dst = sounds_dir.join(format!("{stem}_v{k}.ogg"));
                std::fs::write(&dst, ogg).map_err(|e| Error::Io(dst, e))?;
                if first_ogg.is_none() {
                    first_ogg = Some(rel.clone());
                }
                files.push(rel);
            }
            continue;
        }
        let mut pcm: Vec<i16> = Vec::new();
        let mut supported = true;
        for part in chain {
            match part.compression {
                0 => {
                    for pair in part.data.chunks_exact(2) {
                        pcm.push(i16::from_le_bytes([pair[0], pair[1]]));
                    }
                }
                1 => pcm.extend(decode_xbox_adpcm(part.data, channels)),
                _ => {
                    supported = false;
                    break;
                }
            }
        }
        if supported && !pcm.is_empty() {
            let rel = format!("sounds/{stem}_v{k}.wav");
            let dst = sounds_dir.join(format!("{stem}_v{k}.wav"));
            write_wav_pcm16(&dst, rate, channels, &pcm)?;
            files.push(rel);
            if write_loop {
                joined_pcm.extend_from_slice(&pcm);
            }
        }
    }

    let loop_file = if write_loop {
        if !joined_pcm.is_empty() {
            let rel = format!("sounds/{stem}_loop.wav");
            let dst = sounds_dir.join(format!("{stem}_loop.wav"));
            write_wav_pcm16(&dst, rate, channels, &joined_pcm)?;
            Some(rel)
        } else {
            first_ogg
        }
    } else {
        None
    };

    Ok((files, loop_file))
}

fn chain_permutations<'a>(
    raw: Vec<CePermPart<'a>>,
    actual: usize,
) -> Vec<Vec<CePermPart<'a>>> {
    let count = raw.len();
    if count == 0 {
        return Vec::new();
    }
    let starts = if actual == 0 { count } else { actual.min(count) };
    let mut chains = Vec::with_capacity(starts);
    for k in 0..starts {
        let mut chain = Vec::new();
        let mut seen = BTreeSet::new();
        let mut cur = k;
        while cur != 0xFFFF && cur < count && seen.insert(cur) {
            let p = &raw[cur];
            chain.push(CePermPart {
                compression: p.compression,
                next: p.next,
                data: p.data,
            });
            cur = usize::from(p.next);
        }
        if !chain.is_empty() {
            chains.push(chain);
        }
    }
    chains
}

fn u16_le_at(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_le_at(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Extract classic CE `.wav`/`.ogg` audio for all referenced sounds plus inline custom `snd!` tags.
///
/// Updates [`SoundSpec::files`] with the exact files emitted under `sounds_out_dir/sounds/`
/// and returns `(extracted_tag_count, missing_external_count)`.
pub fn stage_ce_sounds(
    map: &CacheFile,
    sounds_map_path: Option<&Path>,
    manifest: &mut SoundManifest,
    sounds_out_dir: &Path,
) -> Result<(usize, usize), Error> {
    let sounds_sub = sounds_out_dir.join("sounds");
    std::fs::create_dir_all(&sounds_sub).map_err(|e| Error::Io(sounds_sub.clone(), e))?;

    let sounds_bytes = if let Some(p) = sounds_map_path.filter(|p| p.is_file()) {
        Some(std::fs::read(p).map_err(|e| Error::Io(p.to_path_buf(), e))?)
    } else {
        None
    };

    let ce_index: BTreeMap<String, (u32, u32)> = if let Some(ref sb) = sounds_bytes {
        parse_ce_sounds_map_index(sb)?
            .into_iter()
            .filter(|e| !e.path.ends_with("__permutations"))
            .map(|e| (e.path.to_ascii_lowercase(), (e.offset, e.size)))
            .collect()
    } else {
        BTreeMap::new()
    };

    // Ensure every inline custom `snd!` tag in the `.map` is also represented in `manifest.sounds`.
    for t in &map.tags {
        if t.group == SND && !t.externally_indexed && !manifest.sounds.contains_key(&t.name) {
            if let Some(spec) = inspect_snd(map, t.datum) {
                manifest.sounds.insert(t.name.clone(), spec);
            }
        }
    }

    let mut looped_paths: BTreeSet<String> = BTreeSet::new();
    for ls in manifest.loops.values() {
        for tr in &ls.tracks {
            if let Some(ref s) = tr.loop_sound {
                looped_paths.insert(s.to_ascii_lowercase());
            }
            if let Some(ref s) = tr.alternate_loop {
                looped_paths.insert(s.to_ascii_lowercase());
            }
        }
    }

    let mut extracted = 0usize;
    let mut missing_external = 0usize;
    let map_by_name: BTreeMap<String, usize> = map
        .tags
        .iter()
        .enumerate()
        .filter(|(_, t)| t.group == SND)
        .map(|(i, t)| (t.name.to_ascii_lowercase(), i))
        .collect();

    for (tag_path, spec) in manifest.sounds.iter_mut() {
        spec.files.clear();
        spec.loop_file = None;
        let stem = safe_stem(tag_path);
        let key = tag_path.to_ascii_lowercase();
        let write_loop = looped_paths.contains(&key);
        let entry = map_by_name.get(&key).and_then(|&i| map.tags.get(i));

        // Prefer inline `.map` extraction whenever the tag is inline (`!externally_indexed`).
        if let Some(t) = entry.filter(|e| !e.externally_indexed) {
            if let Some((_, s)) = map.tag(t.datum) {
                let pr_blk = s.block(0x98, 0x48);
                let mut chains = Vec::new();
                if let Some(pr0) = pr_blk.get(0) {
                    let actual = usize::from(pr0.u16(0x2C));
                    let perms = pr0.block(0x3C, 0x7C);
                    let mut raw = Vec::with_capacity(perms.count);
                    for p in perms.iter() {
                        let comp = p.u16(0x28);
                        let next = p.u16(0x2A);
                        let dsize = p.u32(0x40) as usize;
                        let doff = p.u32(0x48) as usize;
                        let data = doff
                            .checked_add(dsize)
                            .and_then(|end| map.data.get(doff..end))
                            .unwrap_or(&[]);
                        if !data.is_empty() {
                            raw.push(CePermPart {
                                compression: comp,
                                next,
                                data,
                            });
                        }
                    }
                    chains = chain_permutations(raw, actual);
                }
                if !chains.is_empty() {
                    let (emitted, loop_file) = write_ce_chains(
                        &stem,
                        spec.rate,
                        spec.channels,
                        chains,
                        write_loop,
                        &sounds_sub,
                    )?;
                    if !emitted.is_empty() {
                        spec.files = emitted;
                        spec.loop_file = loop_file;
                        extracted += 1;
                        continue;
                    }
                }
            }
        }

        // Otherwise extract from companion `sounds.map`.
        if let (Some(sb), Some(&(off, size))) = (sounds_bytes.as_ref(), ce_index.get(&key)) {
            let start = off as usize;
            let end = start.saturating_add(size as usize);
            if let Some(tag_blob) = sb.get(start..end) {
                const SND_MAIN: usize = 0xA4;
                const SND_PITCH: usize = 0x48;
                const SND_PERM: usize = 0x7C;
                let rate = if u16_le_at(tag_blob, 0x06) == Some(1) {
                    44100
                } else {
                    22050
                };
                let channels = if u16_le_at(tag_blob, 0x6C) == Some(1) {
                    2
                } else {
                    1
                };
                let raw_pitch = u32_le_at(tag_blob, 0x98).unwrap_or(0) as usize;
                let max_pitch = tag_blob.len().saturating_sub(SND_MAIN) / SND_PITCH;
                let n_pitch = raw_pitch.min(max_pitch).min(64);
                let mut at = SND_MAIN.saturating_add(n_pitch.saturating_mul(SND_PITCH));
                let mut first_range = None;
                for p in 0..n_pitch {
                    let Some(pr) = p.checked_mul(SND_PITCH).and_then(|o| SND_MAIN.checked_add(o)) else {
                        break;
                    };
                    if pr.checked_add(SND_PITCH).is_none_or(|end| end > tag_blob.len()) {
                        break;
                    }
                    let actual = usize::from(u16_le_at(tag_blob, pr + 0x2C).unwrap_or(0));
                    let count = u32_le_at(tag_blob, pr + 0x3C).unwrap_or(0) as usize;
                    if p == 0 {
                        first_range = Some((actual, at, count));
                    }
                    at = at.saturating_add(count.saturating_mul(SND_PERM));
                }
                if let Some((actual, perm_start, count)) = first_range {
                    let max_perms = tag_blob.len().saturating_sub(perm_start) / SND_PERM;
                    let safe_count = count.min(max_perms).min(MAX_LST_ENTRIES);
                    let mut raw = Vec::with_capacity(safe_count);
                    for k in 0..safe_count {
                        let Some(e) = k.checked_mul(SND_PERM).and_then(|o| perm_start.checked_add(o)) else {
                            break;
                        };
                        if e.checked_add(SND_PERM).is_none_or(|end| end > tag_blob.len()) {
                            break;
                        }
                        let comp = u16_le_at(tag_blob, e + 0x28).unwrap_or(0);
                        let next = u16_le_at(tag_blob, e + 0x2A).unwrap_or(0xFFFF);
                        let dsize = u32_le_at(tag_blob, e + 0x40).unwrap_or(0) as usize;
                        let doff = u32_le_at(tag_blob, e + 0x48).unwrap_or(0) as usize;
                        let data = doff
                            .checked_add(dsize)
                            .and_then(|end| sb.get(doff..end))
                            .unwrap_or(&[]);
                        if !data.is_empty() {
                            raw.push(CePermPart {
                                compression: comp,
                                next,
                                data,
                            });
                        }
                    }
                    let chains = chain_permutations(raw, actual);
                    if !chains.is_empty() {
                        let (emitted, loop_file) = write_ce_chains(
                            &stem,
                            rate,
                            channels,
                            chains,
                            write_loop,
                            &sounds_sub,
                        )?;
                        if !emitted.is_empty() {
                            spec.files = emitted;
                            spec.loop_file = loop_file;
                            extracted += 1;
                            continue;
                        }
                    }
                }
            }
        } else if entry.is_some_and(|e| e.externally_indexed) || entry.is_none() {
            missing_external += 1;
        }
    }

    Ok((extracted, missing_external))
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
    if map.header.is_mcc {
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
        loop_file: None,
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

    // Proven against H1 CE `lsnd` layout (`ce_sounds.py` & retail `sidewinder.map`):
    // `tracks` (`+0x3C`, stride `0xA0`): `start` @ `+0x30`, `loop` @ `+0x40`,
    // `end` @ `+0x50`, `alternate_loop` @ `+0x80`.
    let tracks = s
        .block(0x3C, 0xA0)
        .iter()
        .map(|t| LoopTrackSpec {
            gain: clean_f32(t.f32(0x04), 1.0),
            fade_in: clean_f32(t.f32(0x08), 0.0),
            fade_out: clean_f32(t.f32(0x0C), 0.0),
            start: resolve_snd(t.tagref(0x30)),
            loop_sound: resolve_snd(t.tagref(0x40)),
            end: resolve_snd(t.tagref(0x50)),
            alternate_loop: resolve_snd(t.tagref(0x80)),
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
        min_distance: None,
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
                    // At each instance of its marker on the object's model,
                    // as the placement's `sounds` offsets have it (Infinity's
                    // beam loop sits on the beam flare, 6.5 wu up the beam);
                    // at the object's origin when the model has no such marker.
                    let offsets: Vec<[f32; 3]> = obj
                        .tagref(0x28)
                        .map(|md| crate::h1::stage::h1_marker_local_transforms(map, md.datum, &marker))
                        .unwrap_or_default()
                        .into_iter()
                        .map(|(offset, _)| offset)
                        .collect();
                    let offsets = if offsets.is_empty() { vec![[0.0; 3]] } else { offsets };
                    for offset in offsets {
                        emitters.push(EmitterSpec {
                            pos: crate::h1::cinematic::halo_offset_to_world(pos, rot, offset),
                            rot,
                            sound: path.clone(),
                            attached_to: oe.name.clone(),
                            marker: marker.clone(),
                        });
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use crate::h1::cache::CacheFile;

    #[test]
    fn safe_stem_strips_windows_illegal_chars_and_stage_ce_sounds_exports_inline_ogg_and_pcm() {
        assert_eq!(safe_stem(r"sound\test\<zteam>:foo?.bar!"), "sound_test__zteam__foo__bar_");

        // Build minimal inline CE cache containing one PCM16 snd! and one Ogg snd!.
        let index_off = 0x800usize;
        let vbase = 0x4044_0000u32;
        let tags_size = 40 + 2 * 32;
        let names_rel = tags_size;
        let names = b"sound\\custom\\pcm_sfx\0sound\\custom\\ogg_sfx\0";
        let snd0_rel = (names_rel + names.len() + 3) & !3;
        let pr0_rel = snd0_rel + 0xA4;
        let pm0_rel = pr0_rel + 0x48;
        let snd1_rel = pm0_rel + 0x7C;
        let pr1_rel = snd1_rel + 0xA4;
        let pm1_rel = pr1_rel + 0x48;
        let pcm_rel = pm1_rel + 0x7C;
        let pcm_bytes = [0x10u8, 0x00, 0x20, 0x00, 0x30, 0x00, 0x40, 0x00];
        let ogg_rel = pcm_rel + pcm_bytes.len();
        let ogg_bytes = b"OggS\x00\x02dummy_vorbis";
        let meta_size = ogg_rel + ogg_bytes.len();

        let mut buf = vec![0u8; index_off + meta_size];
        let total_len = buf.len() as u32;
        buf[0..4].copy_from_slice(b"daeh");
        buf[4..8].copy_from_slice(&609u32.to_le_bytes());
        buf[8..12].copy_from_slice(&total_len.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&(index_off as u32).to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&(meta_size as u32).to_le_bytes());
        buf[0x7FC..0x800].copy_from_slice(b"toof");

        let tag_arr_va = vbase + 40;
        buf[index_off..index_off + 4].copy_from_slice(&tag_arr_va.to_le_bytes());
        buf[index_off + 8..index_off + 12].copy_from_slice(&0xE174_0000u32.to_le_bytes());
        buf[index_off + 12..index_off + 16].copy_from_slice(&2u32.to_le_bytes());
        buf[index_off + 36..index_off + 40].copy_from_slice(b"sgat");
        buf[index_off + names_rel..index_off + names_rel + names.len()].copy_from_slice(names);

        let write_snd = |b: &mut [u8],
                         idx: usize,
                         datum: u32,
                         n_off: usize,
                         snd_r: usize,
                         pr_r: usize,
                         pm_r: usize,
                         comp: u16,
                         payload_off: usize,
                         payload_len: usize| {
            let te = index_off + 40 + idx * 32;
            b[te..te + 4].copy_from_slice(b"!dns");
            b[te + 12..te + 16].copy_from_slice(&datum.to_le_bytes());
            b[te + 16..te + 20].copy_from_slice(&(vbase + (names_rel + n_off) as u32).to_le_bytes());
            b[te + 20..te + 24].copy_from_slice(&(vbase + snd_r as u32).to_le_bytes());

            let s = index_off + snd_r;
            b[s + 6..s + 8].copy_from_slice(&1u16.to_le_bytes()); // 44100 Hz
            b[s + 0x98..s + 0x9C].copy_from_slice(&1u32.to_le_bytes());
            b[s + 0x9C..s + 0xA0].copy_from_slice(&(vbase + pr_r as u32).to_le_bytes());

            let p = index_off + pr_r;
            b[p + 0x2C..p + 0x2E].copy_from_slice(&1u16.to_le_bytes());
            b[p + 0x3C..p + 0x40].copy_from_slice(&1u32.to_le_bytes());
            b[p + 0x40..p + 0x44].copy_from_slice(&(vbase + pm_r as u32).to_le_bytes());

            let m = index_off + pm_r;
            b[m + 0x28..m + 0x2A].copy_from_slice(&comp.to_le_bytes());
            b[m + 0x2A..m + 0x2C].copy_from_slice(&0xFFFFu16.to_le_bytes());
            b[m + 0x40..m + 0x44].copy_from_slice(&(payload_len as u32).to_le_bytes());
            b[m + 0x48..m + 0x4C].copy_from_slice(&((index_off + payload_off) as u32).to_le_bytes());
        };

        buf[index_off + pcm_rel..index_off + pcm_rel + pcm_bytes.len()].copy_from_slice(&pcm_bytes);
        buf[index_off + ogg_rel..index_off + ogg_rel + ogg_bytes.len()].copy_from_slice(ogg_bytes);
        write_snd(&mut buf, 0, 0xE174_0000, 0, snd0_rel, pr0_rel, pm0_rel, 0, pcm_rel, pcm_bytes.len());
        write_snd(&mut buf, 1, 0xE175_0001, 21, snd1_rel, pr1_rel, pm1_rel, 3, ogg_rel, ogg_bytes.len());

        let map = CacheFile::from_bytes("snd_test.map".into(), buf).expect("parse snd map");
        let mut manifest = SoundManifest {
            emitters: Vec::new(),
            background: Vec::new(),
            background_zones: Vec::new(),
            sound_environments: BTreeMap::new(),
            loops: BTreeMap::new(),
            sounds: BTreeMap::new(),
        };
        let tmp = std::env::temp_dir().join("blam_cache_test_ce_sounds");
        let _ = std::fs::remove_dir_all(&tmp);
        let (extracted, missing) = stage_ce_sounds(&map, None, &mut manifest, &tmp).expect("stage ce sounds");
        assert_eq!(extracted, 2);
        assert_eq!(missing, 0);
        assert!(tmp.join("sounds/sound_custom_pcm_sfx_v0.wav").is_file());
        assert!(tmp.join("sounds/sound_custom_ogg_sfx_v0.ogg").is_file());
        assert_eq!(manifest.sounds["sound\\custom\\pcm_sfx"].files, vec!["sounds/sound_custom_pcm_sfx_v0.wav"]);
        assert_eq!(manifest.sounds["sound\\custom\\ogg_sfx"].files, vec!["sounds/sound_custom_ogg_sfx_v0.ogg"]);

        // Now mark `sound\custom\pcm_sfx` as a loop track and verify `*_loop.wav` emission + clearance on missing external sound.
        manifest.loops.insert(
            "sound\\custom\\loop_test".into(),
            LoopSpec {
                tag_path: "sound\\custom\\loop_test".into(),
                min_distance: None,
                max_distance: 20.0,
                tracks: vec![LoopTrackSpec {
                    gain: 1.0,
                    fade_in: 0.0,
                    fade_out: 0.0,
                    start: None,
                    loop_sound: Some("sound\\custom\\pcm_sfx".into()),
                    end: None,
                    alternate_loop: None,
                }],
                details: Vec::new(),
            },
        );
        manifest.sounds.insert(
            "sound\\missing\\ext".into(),
            SoundSpec {
                tag_path: "sound\\missing\\ext".into(),
                rate: 22050,
                channels: 1,
                compression: 1,
                class: 0,
                min_distance: 1.0,
                max_distance: 10.0,
                gain: 1.0,
                pitch: 1.0,
                files: vec!["sounds/should_be_cleared_0_0.wav".into()],
                loop_file: None,
            },
        );
        let (ex2, miss2) = stage_ce_sounds(&map, None, &mut manifest, &tmp).expect("stage loop + missing");
        assert_eq!(ex2, 2);
        assert_eq!(miss2, 1);
        assert!(tmp.join("sounds/sound_custom_pcm_sfx_loop.wav").is_file());
        assert_eq!(
            manifest.sounds["sound\\custom\\pcm_sfx"].loop_file.as_deref(),
            Some("sounds/sound_custom_pcm_sfx_loop.wav")
        );
        assert!(manifest.sounds["sound\\missing\\ext"].files.is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn malformed_ce_sounds_counts_never_overflow_or_oom() {
        let mut hdr = vec![0u8; 32];
        hdr[0..4].copy_from_slice(&2u32.to_le_bytes());
        hdr[4..8].copy_from_slice(&16u32.to_le_bytes());
        hdr[8..12].copy_from_slice(&0xFFFF_FFFCu32.to_le_bytes());
        hdr[12..16].copy_from_slice(&4u32.to_le_bytes());
        let entries = parse_ce_sounds_map_index(&hdr).expect("index parse handles near-max offset safely");
        assert!(entries.is_empty());
    }
}
