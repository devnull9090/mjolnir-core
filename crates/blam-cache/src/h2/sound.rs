//! A Halo 2 MCC map's sound, staged as tools/level/ce_sounds.py stages a
//! Custom Edition map's (`sounds_out/sounds.json` and `sounds_out/sounds/`),
//! so the importer (unreal/MJOLNIRMaterials/Scripts/build_ce_sounds.py), the
//! level generator (`gen_ce_level.py --sounds`) and MJOLNIRLevelLoader play
//! it as they play CE's: the BSP's background loops, the sound scenery, the
//! loops placed objects carry, and the one-shots a turning machine's
//! animation raises (Ascension's antennas).
//!
//! The samples are not in the maps: they sit in headerless `sounds_*.dat`
//! files beside them, which the tags index by absolute offset.
//!
//! - `snd!` (0x1C): flags u16 0x00 (0x0800 plays only in remastered mode),
//!   class u8 0x02, codec index i8 0x03, playback index i16 0x06, first
//!   pitch range i16 0x08, pitch range count i8 0x0A. Its indices are into
//!   the `ugh!` (sound gestalt) of the cache file that holds the `snd!`.
//! - `ugh!` blocks: codecs 0x00 (3 bytes: rate 0 22050, 1 44100, 2 32000,
//!   3 48000; encoding 0 mono, 1 stereo; compression 0 big-endian PCM,
//!   1 Xbox ADPCM, 3 little-endian PCM, 4 WMA, 5 Opus), playback 0x08 (0x38:
//!   minimum and maximum distance 0x00 and 0x04 in world units, gain dB
//!   0x10, signed random gain range dB 0x14, random pitch bounds i16 x 2
//!   in cents 0x18), pitch ranges 0x28
//!   (0x0C: first permutation i16 0x08, count i16 0x0A), permutations 0x30
//!   (0x10: signed dB byte at 0x04, per language {u32 PCM bytes, i16 first chunk, i16 chunk count}
//!   at 0x08) and permutation chunks 0x60 (one block per language, 0x10
//!   each: i32 offset in the .dat, u32 size in the low 24 bits).
//! - The .dat: `sounds_remastered.dat` for a remastered-only sound,
//!   `sounds_en.dat` for a class the sound classes tag marks multilingual
//!   (`sound\sound_classes`, 0x78 each, internal flag bit 7 at 0x08),
//!   `sounds_neutral.dat` otherwise. The rule held for every chunk of
//!   shared, Ascension and Lockout.
//! - Loudness (halo2.dll 0x6e5bd0): a sound plays at its playback gain plus
//!   a class gain, in dB. The class gain runs from the class's lower bound
//!   (f32 0x20) plus the sound's scale lower bound to the class's upper
//!   bound (0x24) plus the scale's upper, by the scale the sound is played
//!   at (0x76ec60, mode 1); a loop nothing drives plays at scale 1, the
//!   upper end. The scale is the gestalt's block 0x10 (0x14 each: gain
//!   modifier bounds dB 0x00 and 0x04, pitch bounds i16 cents 0x08 and
//!   0x0A) at the `snd!`'s i8 0x0B. The class
//!   also caps how many of one sound play at once (i16 0x00, "max sounds
//!   per tag"; 4 for the ambient and device classes).
//! - Opus (48 kHz): a chunk is `[i16 length][packet]` repeated, the last
//!   length stored negative. A permutation's chunks are one stream. The
//!   packets go into an Ogg Opus file as they are (RFC 7845), which the
//!   editor's sound factory imports: no decoder here.
//! - Xbox ADPCM: 36-byte blocks per channel, 65 samples each, decoded to
//!   16-bit WAV as ce_sounds.py does.
//! - `lsnd` (0x34): distance bounds 0x14, tracks 0x24 (0x58: gain dB 0x08,
//!   fade in and out 0x0C and 0x10, in / loop / out / alternate loop /
//!   alternate out references 0x14, 0x1C, 0x24, 0x2C, 0x34), detail sounds
//!   0x2C (0x34: sound 0x04, random period 0x0C, flags 0x18, yaw / pitch /
//!   distance bounds 0x1C, 0x24, 0x2C).
//!
//! The research behind the layouts (every Opus decode matched its tag's byte
//! count, every chunk its file) is in docs/h2_cache_format.md, "Sound".

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::h1::sound::SoundEnvironment;
use crate::h2::{Block, Cache, Group, Struct, Tag};
use crate::Error;

const UGH: Group = Group::new(b"ugh!");
const SNCL: Group = Group::new(b"sncl");
const REMASTERED_ONLY: u16 = 0x0800;
/// Classes the sound classes tag marks multilingual, when it cannot be read.
const MULTILINGUAL: [usize; 7] = [19, 44, 45, 46, 47, 48, 53];

/// dB to a linear gain.
fn linear(db: f32) -> f32 {
    if db.is_finite() { 10f32.powf(db / 20.0) } else { 1.0 }
}

/// A name as ce_sounds.py's `safe` makes it.
fn safe(path: &str) -> String {
    path.replace(['\\', ' ', '.'], "_").to_lowercase()
}

/// The Ogg page CRC (polynomial 0x04C11DB7, unreflected, initial 0).
fn ogg_crc(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04C1_1DB7 } else { crc << 1 };
        }
    }
    crc
}

fn ogg_page(serial: u32, sequence: u32, granule: u64, packets: &[&[u8]], flags: u8) -> Vec<u8> {
    let mut lacing = Vec::new();
    for p in packets {
        lacing.extend(std::iter::repeat(255u8).take(p.len() / 255));
        lacing.push((p.len() % 255) as u8);
    }
    let mut page = b"OggS".to_vec();
    page.push(0);
    page.push(flags);
    page.extend(granule.to_le_bytes());
    page.extend(serial.to_le_bytes());
    page.extend(sequence.to_le_bytes());
    page.extend([0u8; 4]);
    page.push(lacing.len() as u8);
    page.extend(lacing);
    for p in packets {
        page.extend_from_slice(p);
    }
    let crc = ogg_crc(&page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
    page
}

/// Samples (at 48 kHz) an Opus packet decodes to, from its TOC byte.
fn opus_samples(packet: &[u8]) -> u64 {
    let Some(&toc) = packet.first() else { return 0 };
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][(config & 3) as usize],
        12..=15 => [480, 960][(config & 1) as usize],
        _ => [120, 240, 480, 960][(config & 3) as usize],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map(|b| (b & 0x3F) as u64).unwrap_or(1),
    };
    frame * frames
}

/// Opus packets in an Ogg Opus file (RFC 7845): the identification and
/// comment headers, then the packets, at most 255 lacing values a page,
/// each page's granule position the samples decoded through it.
pub fn ogg_opus(packets: &[Vec<u8>], channels: u8, serial: u32) -> Vec<u8> {
    ogg_opus_with_gain(packets, channels, serial, 0)
}

fn ogg_opus_with_gain(packets: &[Vec<u8>], channels: u8, serial: u32, gain_db: i8) -> Vec<u8> {
    let mut head = b"OpusHead".to_vec();
    head.extend([1, channels]);
    head.extend(0u16.to_le_bytes()); // pre-skip: the tag's lengths count every sample
    head.extend(48_000u32.to_le_bytes());
    head.extend((i16::from(gain_db) * 256).to_le_bytes()); // signed Q8.8 dB
    head.push(0); // mapping family 0: mono or stereo
    let mut tags = b"OpusTags".to_vec();
    tags.extend(7u32.to_le_bytes());
    tags.extend(b"MJOLNIR");
    tags.extend(0u32.to_le_bytes());
    let mut out = ogg_page(serial, 0, 0, &[&head], 2);
    out.extend(ogg_page(serial, 1, 0, &[&tags], 0));
    let (mut sequence, mut granule, mut i) = (2u32, 0u64, 0usize);
    while i < packets.len() {
        let (mut group, mut lacing) = (Vec::new(), 0usize);
        while i < packets.len() && lacing + packets[i].len() / 255 < 255 {
            lacing += packets[i].len() / 255 + 1;
            granule += opus_samples(&packets[i]);
            group.push(packets[i].as_slice());
            i += 1;
        }
        let last = i >= packets.len();
        out.extend(ogg_page(serial, sequence, granule, &group, if last { 4 } else { 0 }));
        sequence += 1;
    }
    out
}

/// A chunk's Opus packets: `[i16 length][packet]` until a negative length.
fn opus_packets(data: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 2 <= data.len() {
        let n = i16::from_le_bytes([data[at], data[at + 1]]);
        let len = n.unsigned_abs() as usize;
        if len == 0 || at + 2 + len > data.len() {
            return None;
        }
        out.push(data[at + 2..at + 2 + len].to_vec());
        at += 2 + len;
        if n < 0 {
            return (at == data.len()).then_some(out);
        }
    }
    None
}

const IMA_STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
const IMA_INDEX: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

/// Xbox IMA ADPCM to interleaved 16-bit PCM: per channel a 4-byte header
/// (the first sample, the step index) and 32 bytes of nibbles in 4-byte
/// words interleaved across the channels, 65 samples a block.
fn xbox_adpcm(data: &[u8], channels: usize) -> Vec<i16> {
    let block = 36 * channels;
    let mut out = Vec::with_capacity(data.len() / block * 65 * channels);
    for b0 in (0..data.len() / block).map(|k| k * block) {
        let mut chans: Vec<Vec<i16>> = Vec::with_capacity(channels);
        for c in 0..channels {
            let h = b0 + 4 * c;
            let mut pred = i16::from_le_bytes([data[h], data[h + 1]]) as i32;
            let mut idx = (data[h + 2] as i32).clamp(0, 88);
            let mut samples = vec![pred as i16];
            for w in 0..8 {
                let at = b0 + 4 * channels + (w * channels + c) * 4;
                for &byte in &data[at..at + 4] {
                    for nib in [byte & 0x0F, byte >> 4] {
                        let step = IMA_STEPS[idx as usize];
                        let mut diff = step >> 3;
                        if nib & 1 != 0 { diff += step >> 2; }
                        if nib & 2 != 0 { diff += step >> 1; }
                        if nib & 4 != 0 { diff += step; }
                        if nib & 8 != 0 { diff = -diff; }
                        pred = (pred + diff).clamp(-32768, 32767);
                        idx = (idx + IMA_INDEX[nib as usize]).clamp(0, 88);
                        samples.push(pred as i16);
                    }
                }
            }
            chans.push(samples);
        }
        for i in 0..65 {
            for ch in &chans {
                out.push(ch[i]);
            }
        }
    }
    out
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

/// One permutation's samples as read: Opus packets, or PCM.
enum Samples {
    Opus(Vec<Vec<u8>>, i8),
    Pcm(Vec<i16>),
}

/// The globals' sound block refers to the remastered table first,
/// then the classic one. Tag order does not identify either table.
fn sound_classes(cache: &Cache) -> [Option<Block<'_>>; 2] {
    let file = cache.shared.as_ref().unwrap_or(&cache.map);
    let refs = file
        .tags
        .iter()
        .find(|e| e.group == Group::new(b"matg") && e.address.is_some())
        .and_then(|e| cache.tag(file, e.datum))
        .and_then(|t| t.root.block(0xC0, 0x24).get(0));
    let mut tables = file.tags.iter().filter(|e| e.group == SNCL && e.address.is_some());
    let single = tables.next().filter(|_| tables.next().is_none()).and_then(|e| cache.tag(file, e.datum));
    [8, 0].map(|offset| {
        refs.and_then(|r| r.tagref(offset))
            .and_then(|r| cache.follow(r))
            .filter(|tag| tag.group() == SNCL)
            .or(single)
            .map(|table| table.root.block(0, 0x78))
    })
}

/// The gain bounds and pitch at scale 1. The index is a signed byte
/// and -1 means no adjustment, even if the gestalt has other scales.
fn sound_scale(gestalt: Struct<'_>, index: i8) -> ([f32; 2], f32) {
    usize::try_from(index)
        .ok()
        .and_then(|i| gestalt.block(0x10, 0x14).get(i))
        .map_or(([0.0; 2], 0.0), |s| ([s.f32(0), s.f32(0x04)], f32::from(s.i16(0x0A))))
}

/// Keep the endpoints for one-shots. Loops still use the midpoint.
/// The gain adjustment is sampled between zero and the signed dB value.
fn playback_variation(playback: Option<Struct<'_>>, scale_pitch: f32) -> ([f32; 2], f32) {
    let Some(p) = playback else { return ([scale_pitch; 2], 0.0) };
    let cents = [0x18, 0x1A].map(|off| f32::from(p.i16(off)) + scale_pitch);
    let db = p.f32(0x14);
    (cents, if db.is_finite() { db } else { 0.0 })
}

/// A placement can override both angles and the gain outside the cone.
/// The mixer receives a packed direction (11/11/10) and 16-bit angles.
/// Preserve those steps even for a hard cutoff close to a right angle.
fn scenery_cone(s: Struct<'_>) -> Option<Value> {
    use std::f32::consts::PI;
    let (inner, outer, db) = (s.f32(0x44), s.f32(0x48), s.f32(0x4C));
    let rot = s.vec3(0x14);
    if s.u32(0x34) != 0 || ![inner, outer, db].into_iter().chain(rot).all(f32::is_finite)
        || inner <= 0.0 || outer < inner || db >= 0.0
    {
        return None;
    }
    let angle = |r: f32| (r.min(PI) / (PI / 65535.0)).round_ties_even() * PI / 65535.0;
    let (inner, outer) = (angle(inner), angle(outer));
    let [x, y, z] = crate::h2::stage::rotate_euler(rot, [1.0, 0.0, 0.0]);
    let component = |v: f32, steps: f32| {
        let n = ((v.clamp(-1.0, 1.0) + 1.0) / (2.0 / steps)).round_ties_even();
        (2.0 * n - steps) / steps
    };
    let forward = [component(x, 2047.0), component(y, 2047.0), component(z, 1023.0)];
    let length = forward.iter().map(|v| v * v).sum::<f32>().sqrt();
    Some(json!({
        "forward": forward.map(|v| v / length),
        "inner": inner, "outer": if outer - inner < 0.0001 { inner } else { outer },
        "gain": linear(db.max(-64.0)),
    }))
}

/// Apply the signed gain before joining a loop. Adjacent permutations
/// can have different gains, including within the same pitch range.
fn adjust_pcm(samples: &mut [i16], gain_db: i8) {
    if gain_db != 0 {
        let gain = linear(f32::from(gain_db));
        for sample in samples {
            *sample = (f32::from(*sample) * gain).round() as i16;
        }
    }
}

/// The map's sound as it is staged: every `snd!` asked for written once,
/// every `lsnd` read once plus any upgrade for a weather zone.
pub struct Sounds<'c> {
    cache: &'c Cache,
    /// Where the `sounds_*.dat` files are (the maps' folder).
    dats: PathBuf,
    out: PathBuf,
    /// Classic and remastered class tables in the shared sound globals.
    classes: [Option<Block<'c>>; 2],
    /// The BSP clusters' bounds and the background loop each plays.
    zones: Vec<Value>,
    open: BTreeMap<PathBuf, Option<File>>,
    sounds: BTreeMap<String, Value>,
    sound_environments: BTreeMap<String, SoundEnvironment>,
    loops: BTreeMap<String, Value>,
    weather_loops: BTreeSet<String>,
    emitters: Vec<Value>,
    background: Vec<String>,
    pub notes: Vec<String>,
}

impl<'c> Sounds<'c> {
    /// `out` is the staging's `sounds_out`.
    pub fn new(cache: &'c Cache, out: &Path) -> Sounds<'c> {
        let dats = cache.map.path.parent().map(Path::to_path_buf).unwrap_or_default();
        Sounds {
            cache,
            dats,
            out: out.to_path_buf(),
            classes: sound_classes(cache),
            zones: Vec::new(),
            open: BTreeMap::new(),
            sounds: BTreeMap::new(),
            sound_environments: BTreeMap::new(),
            loops: BTreeMap::new(),
            weather_loops: BTreeSet::new(),
            emitters: Vec::new(),
            background: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn read(&mut self, dat: &Path, offset: i32, size: usize) -> Option<Vec<u8>> {
        let f = self.open.entry(dat.to_path_buf()).or_insert_with(|| File::open(dat).ok()).as_mut()?;
        f.seek(SeekFrom::Start(u64::try_from(offset).ok()?)).ok()?;
        let mut buf = vec![0u8; size];
        f.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    /// Stage a `snd!`: as a loop (its permutations joined into one
    /// `<name>_loop` file, as CE plays a loop's permutations back to back)
    /// or as one-shots (one `<name>_v<k>` file a permutation). Its path, or
    /// `None` with a note.
    pub fn sound(&mut self, tag: &Tag<'_>, looped: bool) -> Option<String> {
        let path = tag.name().to_string();
        if let Some(e) = self.sounds.get(&path) {
            if !looped || e.get("loop").is_some() {
                return Some(path);
            }
        }
        let root = tag.root;
        let (flags, class) = (root.u16(0x00), root.u8(0x02) as usize);
        let gestalt = tag
            .file
            .tags
            .iter()
            .find(|e| e.group == UGH && e.address.is_some())
            .and_then(|e| self.cache.tag(tag.file, e.datum));
        let Some(g) = gestalt else {
            self.notes.push(format!("{path}: no sound gestalt in {}", tag.file.path.display()));
            return None;
        };
        let g = g.root;
        let codec = g.block(0x00, 3).get(root.u8(0x03) as i8 as usize)?;
        let rate = [22050, 44100, 32000, 48000].get(codec.u8(0) as usize).copied().unwrap_or(22050);
        let channels: u16 = match codec.u8(1) {
            0 => 1,
            1 => 2,
            n => {
                self.notes.push(format!("{path}: encoding {n} (mono and stereo only)"));
                return None;
            }
        };
        let compression = codec.u8(2);
        let playback = usize::try_from(root.i16(0x06)).ok().and_then(|i| g.block(0x08, 0x38).get(i));
        let (mut min, mut max, gain_db) =
            playback.map_or((0.0, 0.0, 0.0), |p| (p.f32(0x00), p.f32(0x04), p.f32(0x10)));
        // Resolve each distance independently. Ambient tracks normally
        // use the high gain bound. Cluster overrides need both endpoints.
        let remastered = flags & REMASTERED_ONLY != 0;
        let table = self.classes[usize::from(remastered)].and_then(|t| t.get(class));
        let max_instances = table.map_or(0, |c| c.i16(0));
        if let Some(c) = table {
            if flags & 0x1000 != 0 {
                min = c.f32(0x18);
            }
            if flags & 0x2000 != 0 {
                max = c.f32(0x1C);
            }
        }
        let (scale_db, scale_pitch) = sound_scale(g, root.u8(0x0B) as i8);
        let (pitch_cents, gain_range_db) = playback_variation(playback, scale_pitch);
        let cents = (pitch_cents[0] + pitch_cents[1]) / 2.0;
        let class_gain_db = table.map_or(0.0, |c| c.f32(0x24)) + scale_db[1];
        let zero_db = table.map_or(0.0, |c| c.f32(0x20)) + scale_db[0];
        let dat = self.dats.join(if remastered {
            "sounds_remastered.dat"
        } else if table.map_or_else(|| MULTILINGUAL.contains(&class), |c| c.u16(8) & 0x80 != 0) {
            "sounds_en.dat"
        } else {
            "sounds_neutral.dat"
        });
        let chunks = g.block(0x60, 8).get(0).map(|l| l.block(0x00, 0x10));
        let ranges = g.block(0x28, 0x0C);
        let perms = g.block(0x30, 0x10);
        let first = root.i16(0x08).max(0) as usize;
        let mut read: Vec<Samples> = Vec::new();
        for r in first..first + root.u8(0x0A) as usize {
            let Some(range) = ranges.get(r) else { continue };
            let p0 = range.i16(0x08).max(0) as usize;
            for p in p0..p0 + range.i16(0x0A).max(0) as usize {
                let Some(perm) = perms.get(p) else { continue };
                let Some(language) = perm.block(0x08, 8).get(0) else { continue };
                let permutation_db = perm.u8(0x04) as i8;
                let (c0, n) = (language.i16(0x04).max(0) as usize, language.i16(0x06).max(0) as usize);
                let mut packets = Vec::new();
                let mut pcm = Vec::new();
                for q in c0..c0 + n {
                    let Some(chunk) = chunks.and_then(|c| c.get(q)) else { continue };
                    let Some(data) = self.read(&dat, chunk.u32(0) as i32, (chunk.u32(4) & 0x00FF_FFFF) as usize) else {
                        self.notes.push(format!("{path}: chunk {q} not in {}", dat.display()));
                        return None;
                    };
                    match compression {
                        5 => match opus_packets(&data) {
                            Some(p) => packets.extend(p),
                            None => {
                                self.notes.push(format!("{path}: chunk {q} is not an Opus packet chain"));
                                return None;
                            }
                        },
                        1 => pcm.extend(xbox_adpcm(&data, channels as usize)),
                        3 => pcm.extend(data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]))),
                        0 => pcm.extend(data.chunks_exact(2).map(|b| i16::from_be_bytes([b[0], b[1]]))),
                        c => {
                            self.notes.push(format!("{path}: compression {c} (WMA) is not read"));
                            return None;
                        }
                    }
                }
                if compression == 5 {
                    read.push(Samples::Opus(packets, permutation_db));
                } else {
                    adjust_pcm(&mut pcm, permutation_db);
                    read.push(Samples::Pcm(pcm));
                }
            }
        }
        if read.is_empty() {
            self.notes.push(format!("{path}: no permutations"));
            return None;
        }
        let dir = self.out.join("sounds");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.notes.push(format!("{}: {e}", dir.display()));
            return None;
        }
        let name = safe(&path);
        let serial = name.bytes().fold(0x4D4A_4F4Cu32, |h, b| h.rotate_left(5) ^ b as u32);
        let ext = if compression == 5 { "opus" } else { "wav" };
        let mut write = |file: &str, samples: &[&Samples]| -> std::io::Result<()> {
            let bytes = match samples.first() {
                Some(Samples::Opus(_, gain)) => {
                    // One Opus stream has one output gain. None of the
                    // multiplayer maps mix gains within a joined Opus loop.
                    if samples.iter().any(|s| matches!(s, Samples::Opus(_, other) if other != gain)) {
                        self.notes.push(format!("{path}: joined Opus loop has mixed gains, using its first gain"));
                    }
                    let all: Vec<Vec<u8>> = samples
                        .iter()
                        .flat_map(|s| match s { Samples::Opus(p, _) => p.clone(), Samples::Pcm(_) => Vec::new() })
                        .collect();
                    ogg_opus_with_gain(&all, channels as u8, serial, *gain)
                }
                _ => {
                    let all: Vec<i16> = samples
                        .iter()
                        .flat_map(|s| match s { Samples::Pcm(p) => p.clone(), Samples::Opus(_, _) => Vec::new() })
                        .collect();
                    wav(&all, rate, channels)
                }
            };
            std::fs::write(dir.join(file), bytes)
        };
        let mut entry = self.sounds.remove(&path).unwrap_or_else(|| {
            json!({
                "rate": if compression == 5 { 48000 } else { rate }, "channels": channels,
                "compression": compression, "class": class,
                "min_distance": min, "max_distance": max,
                "gain": linear(gain_db + class_gain_db), "pitch": 2f32.powf(cents / 1200.0),
                "pitch_cents": pitch_cents, "gain_range_db": gain_range_db,
                "gain_at_zero": linear(gain_db + zero_db),
                "class_gain_db": class_gain_db, "max_instances": max_instances,
                "files": [],
            })
        });
        let result = if looped {
            let file = format!("{name}_loop.{ext}");
            let r = write(&file, &read.iter().collect::<Vec<_>>());
            entry["loop"] = json!(file);
            if let Some(files) = entry["files"].as_array_mut() {
                files.push(json!(file));
            }
            r
        } else {
            let mut r = Ok(());
            for (k, s) in read.iter().enumerate() {
                let file = format!("{name}_v{k}.{ext}");
                r = r.and(write(&file, &[s]));
                if let Some(files) = entry["files"].as_array_mut() {
                    files.push(json!(file));
                }
            }
            r
        };
        if let Err(e) = result {
            self.notes.push(format!("{path}: {e}"));
            return None;
        }
        self.sounds.insert(path.clone(), entry);
        Some(path)
    }

    /// Read a `lsnd` and stage each track's loop. Its path.
    pub fn looping(&mut self, tag: &Tag<'_>) -> String {
        self.stage_loop(tag, false)
    }

    fn stage_loop(&mut self, tag: &Tag<'_>, weather: bool) -> String {
        let path = tag.name().to_string();
        // The dry version may already have been requested by a placed
        // sound. A weather zone also needs the alternate audio files.
        let needs_alternates = weather && self.weather_loops.insert(path.clone());
        if self.loops.contains_key(&path) && !needs_alternates {
            return path;
        }
        let root = tag.root;
        let mut follow = |s: Struct<'_>, off: usize, looped: bool, stage: bool| -> Value {
            let Some(t) = s.tagref(off).and_then(|r| self.cache.follow(r)) else { return Value::Null };
            match stage {
                true => self.sound(&t, looped).map(Value::from).unwrap_or(Value::Null),
                false => json!(t.name()),
            }
        };
        let mut tracks = Vec::new();
        for t in root.block(0x24, 0x58).iter() {
            tracks.push(json!({
                "gain": linear(t.f32(0x08)), "fade_in": t.f32(0x0C), "fade_out": t.f32(0x10),
                "start": follow(t, 0x14, false, false), "loop": follow(t, 0x1C, true, true),
                "end": follow(t, 0x24, false, false), "alternate_loop": follow(t, 0x2C, true, weather),
                "output_effect": t.i16(0x3C),
            }));
        }
        // Detail sounds: one-shots the loop plays at random times, yaws,
        // pitches and distances (Zanzibar's waves, gulls and horn), staged
        // as one-shots for the loader to play (gen_ce_level ambient_sounds).
        let mut details = Vec::new();
        for d in root.block(0x2C, 0x34).iter() {
            details.push(json!({
                "sound": follow(d, 0x04, false, true),
                "period": [d.f32(0x0C), d.f32(0x10)],
                "immediate": d.u32(0x18) & 4 != 0,
                "yaw": [d.f32(0x1C), d.f32(0x20)], "pitch": [d.f32(0x24), d.f32(0x28)],
                "distance": [d.f32(0x2C), d.f32(0x30)],
            }));
        }
        let (lo, hi) = (root.f32(0x14), root.f32(0x18));
        self.loops.insert(path.clone(), json!({
            "min_distance": lo, "max_distance": hi, "tracks": tracks, "details": details,
        }));
        path
    }

    /// The looping sounds an object carries (object attachments, +0x94:
    /// 0x18 each, reference 0x00, marker 0x08, primary scale function
    /// 0x10), placed at the resolved marker world position (or origin if the
    /// marker is empty/absent). One its function scales is left out: it sounds
    /// only while the object drives it (the jump pads' launch loop,
    /// `phantom_power`, at 200 world units).
    pub fn object(&mut self, object: &Tag<'_>, pos: [f32; 3], rot: [f32; 3]) {
        self.object_scaled(object, pos, rot, 1.0);
    }

    /// As [`Sounds::object`], resolving marker offsets with placement `scale`.
    pub fn object_scaled(&mut self, object: &Tag<'_>, pos: [f32; 3], rot: [f32; 3], scale: f32) {
        self.placed_object(object, pos, rot, scale, None);
    }

    /// A machine's placement index and marker node identify the part that
    /// moves the sound. Two placements of the same tag can move separately.
    pub(super) fn placed_object(&mut self, object: &Tag<'_>, pos: [f32; 3], rot: [f32; 3], scale: f32, machine: Option<usize>) {
        for a in object.root.block(0x94, 0x18).iter() {
            let Some(t) = a.tagref(0x00).filter(|r| r.group == Group::new(b"lsnd")).and_then(|r| self.cache.follow(r)) else {
                continue;
            };
            let scale_fn = a.sid(0x10);
            if !scale_fn.is_empty() {
                self.notes.push(format!("{} on {}: scaled by {scale_fn}, not played", t.name(), object.name()));
                continue;
            }
            let marker = a.sid(0x08);
            let locals = crate::h2::stage::marker_instances(self.cache, object, marker, scale);
            let sound = self.looping(&t);
            let mut emit = |world_pos: [f32; 3], node: Option<&str>| {
                let mut e = json!({"pos": world_pos, "rot": rot, "sound": sound, "attached_to": object.name(), "marker": marker});
                if let (Some(index), Some(name)) = (machine, node.filter(|n| !n.is_empty())) {
                    e["machine_entry"] = json!(index);
                    e["node"] = json!(name);
                }
                self.emitters.push(e);
            };
            if locals.is_empty() {
                emit(pos, None);
            }
            for (local, _, node) in locals {
                let off = crate::h2::stage::rotate_euler(rot, local);
                emit([pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]], node);
            }
        }
    }

    fn snde(&mut self, tag: &Tag<'_>) -> String {
        let path = tag.name().to_string();
        if !self.sound_environments.contains_key(&path) {
            let s = tag.root;
            let clean = |v: f32, d: f32| if v.is_finite() { v } else { d };
            self.sound_environments.insert(
                path.clone(),
                SoundEnvironment {
                    tag_path: path.clone(),
                    priority: s.i16(0x04),
                    room_intensity: clean(s.f32(0x08), 0.0),
                    room_intensity_hf: clean(s.f32(0x0C), 0.0),
                    room_rolloff: clean(s.f32(0x10), 0.0),
                    decay_time: clean(s.f32(0x14), 1.49),
                    decay_hf_ratio: clean(s.f32(0x18), 0.83),
                    reflections_intensity: clean(s.f32(0x1C), 0.0),
                    reflections_delay: clean(s.f32(0x20), 0.007),
                    reverb_intensity: clean(s.f32(0x24), 0.0),
                    reverb_delay: clean(s.f32(0x28), 0.011),
                    diffusion: clean(s.f32(0x2C), 100.0),
                    density: clean(s.f32(0x30), 100.0),
                    hf_reference: clean(s.f32(0x34), 5000.0),
                },
            );
        }
        path
    }

    /// Stage the scenario's placed `sound_scenery` (`scnr + 0xD8` / `+0xE0`).
    pub fn scenario_scenery(&mut self, scnr: &Tag<'_>) {
        let palette = scnr.root.block(0xE0, 0x28);
        for s in scnr.root.block(0xD8, 0x50).iter() {
            let Some(ssce) = usize::try_from(s.i16(0x00))
                .ok()
                .and_then(|i| palette.get(i))
                .and_then(|p| p.tagref(0x00))
                .and_then(|r| self.cache.follow(r))
            else {
                continue;
            };
            let before = self.emitters.len();
            self.object(&ssce, s.vec3(0x08), s.vec3(0x14));
            let (lo, hi) = (s.f32(0x3C), s.f32(0x40));
            let cone = scenery_cone(s);
            for e in &mut self.emitters[before..] {
                if hi > 0.0 {
                    e["distance"] = json!([lo, hi]);
                }
                // Named markers can have their own orientation.
                if let Some(c) = cone.as_ref().filter(|_| e["marker"] == "") {
                    e["cone"] = c.clone();
                }
            }
        }
    }

    /// Stage one BSP's cluster background loops (`sbsp + 0xD4`, `cluster + 0x72`)
    /// and `snde` acoustic reverb environments (`sbsp + 0xDC`, `cluster + 0x74`).
    pub fn bsp(&mut self, sbsp: &Tag<'_>, bsp_idx: usize) {
        let bg_pal = sbsp.root.block(0xD4, 0x64);
        let env_pal = sbsp.root.block(0xDC, 0x48);
        for (ci, c) in sbsp.root.block(0x9C, 0xB0).iter().enumerate() {
            let bg = usize::try_from(c.i16(0x72)).ok().and_then(|i| bg_pal.get(i));
            let flags = bg.map_or(0, |p| p.u32(0x48));
            let scale = bg.filter(|_| flags & 1 != 0).map_or(1.0, |p| p.f32(0x4C));
            let fade = bg.map_or(0.0, |p| p.f32(0x58));
            let weather = flags & 8 != 0;
            let sound = bg.and_then(|p| p.tagref(0x20))
                .and_then(|r| self.cache.follow(r))
                .map(|t| {
                    let path = self.stage_loop(&t, weather);
                    if !self.background.contains(&path) {
                        self.background.push(path.clone());
                    }
                    path
                });
            let sound_env = usize::try_from(c.i16(0x74))
                .ok()
                .and_then(|i| env_pal.get(i))
                .and_then(|p| p.tagref(0x20))
                .and_then(|r| self.cache.follow(r))
                .map(|t| self.snde(&t));
            // Keep silent clusters, including palette entries with a
            // null loop. Omitting the box leaks a neighbour's bed.
            // The cluster's bounds (x, y and z ranges at 0x54): the loader
            // plays the loop/environment of the cluster the camera is in.
            let b: Vec<f32> = (0..6).map(|k| c.f32(0x54 + 4 * k)).collect();
            if b.iter().all(|v| v.is_finite() && v.abs() < 1.0e6) {
                self.zones.push(json!({
                    "bsp_index": bsp_idx,
                    "cluster": ci,
                    "min": [b[0], b[2], b[4]],
                    "max": [b[1], b[3], b[5]],
                    "sound": sound,
                    "sound_environment": sound_env,
                    "scale": if scale.is_finite() { scale.clamp(0.0, 1.0) } else { 1.0 },
                    "fade": if fade.is_finite() && fade > 0.0 { fade } else { 2.0 },
                    "weather": weather,
                }));
            }
        }
    }

    /// Stage scenario sound scenery and BSP 0's cluster background loops/environments.
    pub fn scenario(&mut self, scnr: &Tag<'_>, sbsp: &Tag<'_>) {
        self.scenario_scenery(scnr);
        self.bsp(sbsp, 0);
    }

    /// Write `sounds.json`; the number of sounds staged.
    pub fn finish(self) -> Result<(usize, Vec<String>), Error> {
        if self.sounds.is_empty() && self.sound_environments.is_empty() && self.zones.is_empty() {
            return Ok((0, self.notes));
        }
        let manifest = json!({
            "source": "halo2_mcc",
            "class_tables": self.classes[0].is_some(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_tables_follow_the_two_globals_references() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (_, globals) = map.tag(b"matg", "globals", 0xD0);
        let refs = map.block(globals + 0xC0, 1, 0x24);
        for (off, gain) in [(0, -7f32), (8, -4f32)] {
            let (id, root) = map.tag(b"sncl", &format!("table{off}"), 8);
            let row = map.block(root, 1, 0x78);
            map.tagref(refs + off, b"sncl", id);
            map.put(row + 0x24, &gain.to_le_bytes());
        }
        let cache = map.open();
        let bounds = sound_classes(&cache).map(|table| table.unwrap().get(0).unwrap().f32(0x24));
        assert_eq!(bounds, [-4.0, -7.0]);
    }

    #[test]
    fn sound_scenery_keeps_cones_independent_of_distance_overrides() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (scenario, root) = map.tag(b"scnr", "map", 0xE8);
        let (object, ssce) = map.tag(b"ssce", "speaker", 0xA0);
        let (track, _) = map.tag(b"lsnd", "tone", 0x34);
        let palette = map.block(root + 0xE0, 1, 0x28);
        map.tagref(palette, b"ssce", object);
        let attachment = map.block(ssce + 0x94, 1, 0x18);
        map.tagref(attachment, b"lsnd", track);
        let rows = map.block(root + 0xD8, 6, 0x50);
        for i in 0..6 {
            let at = rows + i * 0x50;
            let a = 90f32.to_radians();
            let outer = [a, 120f32.to_radians(), a, a, f32::NAN, 0.0][i];
            let db = [-64f32, -3.0, 0.0, -64.0, -5.0, -5.0][i];
            map.u32s(at + 0x14, &[a.to_bits()]);
            map.u32s(at + 0x44, &[a.to_bits(), outer.to_bits(), db.to_bits()]);
        }
        map.u32s(rows + 0x50 + 0x3C, &[2f32.to_bits(), 8f32.to_bits()]);
        map.u32s(rows + 3 * 0x50 + 0x34, &[1, 2f32.to_bits()]);
        let cache = map.open();
        let mut stage = Sounds::new(&cache, Path::new("."));
        stage.scenario_scenery(&cache.tag(&cache.map, scenario).unwrap());
        let placements = &stage.emitters;
        assert_eq!(placements.len(), 6);
        assert!(placements[0].get("distance").is_none());
        let cone = &placements[0]["cone"];
        assert_eq!(cone["inner"], cone["outer"]);
        assert!(cone["inner"].as_f64().unwrap() > std::f64::consts::FRAC_PI_2);
        assert!(cone["forward"][1].as_f64().unwrap() > 0.999);
        assert_eq!(cone["gain"], json!(linear(-64.0)));
        assert_eq!(placements[1]["distance"], json!([2.0, 8.0]));
        assert_eq!(placements[1]["cone"]["gain"], json!(linear(-3.0)));
        assert!(placements[2..].iter().all(|e| e.get("cone").is_none()));
    }

    #[test]
    fn background_zones_keep_silence_and_only_use_enabled_scale_fields() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (bsp, root) = map.tag(b"sbsp", "rooms", 0xF0);
        let (loop_id, _) = map.tag(b"lsnd", "ambience", 0x34);
        let palette = map.block(root + 0xD4, 2, 0x64);
        let clusters = map.block(root + 0x9C, 3, 0xB0);
        for i in 0..3 {
            map.put(clusters + i * 0xB0 + 0x72, &([0i16, 1, -1][i]).to_le_bytes());
            if i < 2 {
                map.tagref(palette + i * 0x64 + 0x20, b"lsnd", loop_id);
            }
        }
        map.u32s(palette + 0x48, &[9, 0.4f32.to_bits()]);
        map.put(palette + 0x58, &0.5f32.to_le_bytes());
        let cache = map.open();
        let mut staged = Sounds::new(&cache, Path::new("."));
        staged.bsp(&cache.tag(&cache.map, bsp).unwrap(), 0);
        assert_eq!(staged.background, ["ambience"]);
        assert_eq!(staged.zones.len(), 3);
        assert_eq!(staged.zones[0]["weather"], true);
        assert_eq!(staged.zones[0]["scale"], json!(0.4f32));
        assert_eq!(staged.zones[0]["fade"], 0.5);
        assert_eq!(staged.zones[1]["scale"], 1.0);
        assert_eq!(staged.zones[1]["fade"], 2.0);
        assert!(staged.zones[2]["sound"].is_null());
    }

    #[test]
    fn sound_scale_uses_upper_bounds_and_signed_cents() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (id, root) = map.tag(b"ugh!", "sounds", 0x68);
        let scale = map.block(root + 0x10, 2, 0x14) + 0x14;
        map.put(scale + 4, &(-3f32).to_le_bytes());
        map.put(scale + 8, &200i16.to_le_bytes());
        map.put(scale + 10, &(-1200i16).to_le_bytes());
        let cache = map.open();
        let gestalt = cache.tag(&cache.map, id).unwrap().root;
        assert_eq!(sound_scale(gestalt, -1), ([0.0, 0.0], 0.0));
        assert_eq!(sound_scale(gestalt, 2), ([0.0, 0.0], 0.0));
        let (db, cents) = sound_scale(gestalt, 1);
        assert_eq!((db, 2f32.powf(cents / 1200.0)), ([0.0, -3.0], 0.5));
    }

    #[test]
    fn details_keep_the_first_play_flag_and_signed_playback_ranges() {
        let mut map = crate::h2::testmap::TestMap::new();
        let (id, root) = map.tag(b"lsnd", "wind", 0x34);
        let rows = map.block(root + 0x2C, 2, 0x34);
        for (i, flags) in [3, 4].into_iter().enumerate() {
            let at = rows + i * 0x34;
            map.tagref(at + 4, b"snd!", u32::MAX);
            map.u32s(at + 0x14, &[(-9f32).to_bits(), flags, (-0.5f32).to_bits(), 1f32.to_bits()]);
        }
        let (ugh, root) = map.tag(b"ugh!", "sounds", 0x68);
        let row = map.block(root + 8, 1, 0x38);
        map.put(row + 0x14, &(-6f32).to_le_bytes());
        map.put(row + 0x18, &(-500i16).to_le_bytes());
        map.put(row + 0x1A, &(-1200i16).to_le_bytes());
        let cache = map.open();
        let mut staged = Sounds::new(&cache, Path::new("."));
        staged.looping(&cache.tag(&cache.map, id).unwrap());
        let details = &staged.loops["wind"]["details"];
        assert_eq!(details[0]["immediate"], false);
        assert_eq!(details[1]["immediate"], true);
        assert_eq!(details[1]["yaw"], json!([-0.5, 1.0]));
        let p = cache.tag(&cache.map, ugh).unwrap().root.block(8, 0x38).get(0);
        assert_eq!(playback_variation(p, 300.0), ([-200.0, -900.0], -6.0));
        assert_eq!(playback_variation(None, -100.0), ([-100.0; 2], 0.0));
    }

    #[test]
    fn permutation_gain_is_signed_and_local_to_each_sample_block() {
        let mut pcm = [16_000, -16_000, 1_000, -1_000, i16::MAX, i16::MIN];
        adjust_pcm(&mut pcm[..2], -6);
        adjust_pcm(&mut pcm[2..4], 0);
        adjust_pcm(&mut pcm[4..], 6);
        assert_eq!(pcm, [8019, -8019, 1000, -1000, i16::MAX, i16::MIN]);
        let packets = vec![vec![0xE8, 0, 0]];
        let ogg = ogg_opus_with_gain(&packets, 1, 11, -9);
        assert_eq!(&ogg[28 + 16..28 + 18], &(-9i16 * 256).to_le_bytes());
        assert!(ogg.ends_with(&packets[0]));
    }

    /// The page CRC of RFC 3533 (an empty page's known value) and an Ogg
    /// Opus file's shape: two header pages, then the audio with its
    /// granule at the samples decoded and the last page flagged.
    #[test]
    fn opus_packets_go_into_ogg_as_they_are() {
        assert_eq!(ogg_crc(b"123456789"), 0x89A1_897F);
        // Ascension's antennas: CELT fullband, 5 ms, mono (0xE8).
        let packets: Vec<Vec<u8>> = (0..600).map(|k| vec![0xE8, k as u8, 0x55]).collect();
        let ogg = ogg_opus(&packets, 1, 7);
        assert_eq!(&ogg[0..4], b"OggS");
        assert_eq!(&ogg[28..36], b"OpusHead");
        let mut pages = Vec::new();
        let mut at = 0;
        while at < ogg.len() {
            let n = ogg[at + 26] as usize;
            let body: usize = ogg[at + 27..at + 27 + n].iter().map(|&b| b as usize).sum();
            pages.push((ogg[at + 5], u64::from_le_bytes(ogg[at + 6..at + 14].try_into().unwrap())));
            at += 27 + n + body;
        }
        assert_eq!(at, ogg.len());
        assert_eq!(pages.len(), 2 + 3);
        assert_eq!(*pages.last().unwrap(), (4, 600 * 240));
        assert_eq!(opus_samples(&[0xEC]), 240);
        assert_eq!(opus_samples(&[0xF9]), 960 * 2);
    }

    #[test]
    fn opus_chunks_end_on_a_negative_length() {
        let chunk = [3u8, 0, 0xE8, 0xFF, 0xFE, 0xFE, 0xFF, 0xE8, 1];
        assert_eq!(opus_packets(&chunk), Some(vec![vec![0xE8, 0xFF, 0xFE], vec![0xE8, 1]]));
        assert_eq!(opus_packets(&chunk[..7]), None);
    }

    #[test]
    fn adpcm_blocks_decode_to_65_samples() {
        let mut block = vec![0u8; 36];
        block[0..2].copy_from_slice(&100i16.to_le_bytes());
        let pcm = xbox_adpcm(&block, 1);
        assert_eq!(pcm.len(), 65);
        assert_eq!(pcm[0], 100);
        assert_eq!(safe(r"sound\ambience\ascension\ascension"), "sound_ambience_ascension_ascension");
        assert!((linear(-6.0) - 0.501).abs() < 1e-3);
    }
}

#[derive(Debug, Clone)]
pub struct SoundPreview {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// Decode a Halo 2 `snd!` tag's first permutation into an in-memory playable WAV or Ogg Opus stream.
pub fn decode_preview(cache: &Cache, tag: &Tag<'_>) -> Result<SoundPreview, Error> {
    let dats = cache.map.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let root = tag.root;
    let (flags, class) = (root.u16(0x00), root.u8(0x02) as usize);
    let gestalt = tag
        .file
        .tags
        .iter()
        .find(|e| e.group == UGH && e.address.is_some())
        .and_then(|e| cache.tag(tag.file, e.datum))
        .ok_or_else(|| Error::Format("no sound gestalt (ugh!) in cache".into()))?;
    let g = gestalt.root;
    let codec = g
        .block(0x00, 3)
        .get(root.u8(0x03) as i8 as usize)
        .ok_or_else(|| Error::Format("missing codec entry".into()))?;
    let rate = [22050, 44100, 32000, 48000]
        .get(codec.u8(0) as usize)
        .copied()
        .unwrap_or(22050);
    let channels: u16 = match codec.u8(1) {
        0 => 1,
        1 => 2,
        n => return Err(Error::Unsupported(format!("unsupported sound encoding {n}"))),
    };
    let compression = codec.u8(2);
    let dat_name = if flags & REMASTERED_ONLY != 0 {
        "sounds_remastered.dat"
    } else if MULTILINGUAL.contains(&class) {
        "sounds_en.dat"
    } else {
        "sounds_neutral.dat"
    };
    let dat_path = dats.join(dat_name);
    let mut f = File::open(&dat_path).map_err(|e| Error::Io(dat_path.clone(), e))?;
    let chunks = g
        .block(0x60, 8)
        .get(0)
        .map(|l| l.block(0x00, 0x10))
        .ok_or_else(|| Error::Format("no sound chunk table".into()))?;
    let ranges = g.block(0x28, 0x0C);
    let perms = g.block(0x30, 0x10);
    let first = root.i16(0x08).max(0) as usize;
    let range = ranges
        .get(first)
        .ok_or_else(|| Error::Format("sound has no pitch ranges".into()))?;
    let p0 = range.i16(0x08).max(0) as usize;
    let language = perms
        .get(p0)
        .and_then(|perm| perm.block(0x08, 8).get(0))
        .ok_or_else(|| Error::Format("sound permutation has no language entry".into()))?;
    let (c0, n) = (
        language.i16(0x04).max(0) as usize,
        language.i16(0x06).max(0) as usize,
    );
    let mut packets = Vec::new();
    let mut pcm = Vec::new();
    for q in c0..c0 + n {
        let Some(chunk) = chunks.get(q) else { continue };
        let offset = u64::try_from(chunk.u32(0) as i32)
            .map_err(|_| Error::Format("negative sound chunk offset".into()))?;
        let size = (chunk.u32(4) & 0x00FF_FFFF) as usize;
        f.seek(SeekFrom::Start(offset))
            .map_err(|e| Error::Io(dat_path.clone(), e))?;
        let mut data = vec![0u8; size];
        f.read_exact(&mut data)
            .map_err(|e| Error::Io(dat_path.clone(), e))?;
        match compression {
            5 => {
                let p = opus_packets(&data)
                    .ok_or_else(|| Error::Format("corrupt Opus packet chain".into()))?;
                packets.extend(p);
            }
            1 => pcm.extend(xbox_adpcm(&data, channels as usize)),
            3 => pcm.extend(data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]))),
            0 => pcm.extend(data.chunks_exact(2).map(|b| i16::from_be_bytes([b[0], b[1]]))),
            c => return Err(Error::Unsupported(format!("compression {c} not decodable"))),
        }
    }
    let (codec_name, sample_rate, mime, bytes) = match compression {
        5 => ("Opus", 48_000, "audio/ogg", ogg_opus(&packets, channels as u8, 0x4D4A_4F4C)),
        1 => ("Xbox ADPCM", rate, "audio/wav", wav(&pcm, rate, channels)),
        3 => ("PCM LE", rate, "audio/wav", wav(&pcm, rate, channels)),
        0 => ("PCM BE", rate, "audio/wav", wav(&pcm, rate, channels)),
        c => return Err(Error::Unsupported(format!("compression {c} not decodable"))),
    };
    Ok(SoundPreview {
        codec: codec_name.to_string(),
        sample_rate,
        channels,
        mime: mime.to_string(),
        bytes,
    })
}
