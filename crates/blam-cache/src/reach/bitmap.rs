//! MCC Halo: Reach `bitm` tag metadata and DXGI `bitmap_texture_interop_resource`
//! pixel extraction/decoding.

use crate::h2::bitmap::Image;
use crate::reach::cache::{u16_at, u32_at};
use crate::reach::{Cache, CacheFile, Group};
use crate::Error;

const MAX_TEXTURE_DIM: u32 = 16_384;

/// One submap described inside a Reach `bitm` tag (`bitm + 0x7C`, stride `0x38`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubmapInfo {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub kind: u16,
    pub format: u16,
    pub flags: u16,
    pub mipmap_count: u8,
    pub resource_index: Option<usize>,
}

/// Decoded interop header from a `bitmap_texture_interop_resource` control blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceDescriptor {
    pub width: u32,
    pub height: u32,
    pub depth: u8,
    pub levels: u8,
    pub kind: u8,
    pub high_res_in_secondary: bool,
    pub dxgi_format: u32,
}

/// List all submap entries and hardware resource indices for Reach `bitm` tag `datum`.
pub fn submaps(map: &CacheFile, datum: u32) -> Vec<SubmapInfo> {
    let Some(base) = map
        .entry(datum)
        .filter(|e| e.group == Group::new(b"bitm"))
        .and_then(|e| e.offset)
    else {
        return Vec::new();
    };
    let (n, at) = map.block(base.saturating_add(0x7C), 0x38);
    let (hn, hat) = map.block(base.saturating_add(0xA8), 8);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = at + i * 0x38;
        let resource_index = if i < hn {
            let handle = u32_at(&map.data, hat + i * 8).unwrap_or(u32::MAX);
            (handle != u32::MAX).then_some((handle & 0xFFFF) as usize)
        } else {
            None
        };
        out.push(SubmapInfo {
            width: u32::from(u16_at(&map.data, e).unwrap_or(0)),
            height: u32::from(u16_at(&map.data, e + 2).unwrap_or(0)),
            depth: u32::from(map.data.get(e + 4).copied().unwrap_or(1)).max(1),
            kind: u16_at(&map.data, e + 6).unwrap_or(0),
            format: u16_at(&map.data, e + 8).unwrap_or(0),
            flags: u16_at(&map.data, e + 10).unwrap_or(0),
            mipmap_count: map.data.get(e + 16).copied().unwrap_or(0),
            resource_index,
        });
    }
    out
}

/// Read a Reach `bitmap_texture_interop_resource` header without decoding pixels
/// or inflating resource pages.
pub fn read_resource_descriptor(cache: &Cache, res_idx: usize) -> Result<ResourceDescriptor, Error> {
    let view = cache.resource_control(res_idx)?;
    let root = view
        .root()
        .ok_or_else(|| Error::Format(format!("Reach bitm resource {res_idx} has no root struct")))?;
    let desc_s = root.pointer(0).unwrap_or_else(|| root.at(0));
    if desc_s.bytes(0, 0x38).len() < 0x38 {
        return Err(Error::Format(format!(
            "Reach bitm resource {res_idx} descriptor truncated"
        )));
    }
    let width = u32::from(desc_s.u16(0x28));
    let height = u32::from(desc_s.u16(0x2A));
    if width == 0 || height == 0 || width > MAX_TEXTURE_DIM || height > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!(
            "Reach bitm resource {res_idx} has invalid dimensions {width}x{height}"
        )));
    }
    Ok(ResourceDescriptor {
        width,
        height,
        depth: desc_s.u8(0x2C).max(1),
        levels: desc_s.u8(0x2D).max(1),
        kind: desc_s.u8(0x2E),
        high_res_in_secondary: desc_s.u8(0x2F) != 0,
        dxgi_format: desc_s.u32(0x34),
    })
}

/// Inspect and decode the top mip of Reach `bitm` submap `index` via its `zone`
/// `bitmap_texture_interop_resource` (decompressing local or companion `shared.map`
/// DEFLATE pages on demand).
/// Extract descriptor metadata and the active mip pixel slice for a Reach `bitm` submap.
fn read_submap_pixels(
    cache: &mut Cache,
    datum: u32,
    index: usize,
) -> Result<(ResourceDescriptor, Vec<u8>), Error> {
    let subs = submaps(&cache.map, datum);
    let sub = *subs
        .get(index)
        .ok_or_else(|| Error::Format(format!("Reach bitm submap {index} out of range ({})", subs.len())))?;
    let res_idx = sub
        .resource_index
        .ok_or_else(|| Error::Format(format!("Reach bitm submap {index} has no hardware resource")))?;

    let view = cache.resource(res_idx)?;
    let root = view
        .root()
        .ok_or_else(|| Error::Format(format!("Reach bitm resource {res_idx} has no root struct")))?;
    let desc_s = root.pointer(0).unwrap_or_else(|| root.at(0));
    if desc_s.bytes(0, 0x38).len() < 0x38 {
        return Err(Error::Format(format!(
            "Reach bitm resource {res_idx} descriptor truncated"
        )));
    }
    let width = u32::from(desc_s.u16(0x28));
    let height = u32::from(desc_s.u16(0x2A));
    if width == 0 || height == 0 || width > MAX_TEXTURE_DIM || height > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!(
            "Reach bitm resource {res_idx} has invalid dimensions {width}x{height}"
        )));
    }
    let desc = ResourceDescriptor {
        width,
        height,
        depth: desc_s.u8(0x2C).max(1),
        levels: desc_s.u8(0x2D).max(1),
        kind: desc_s.u8(0x2E),
        high_res_in_secondary: desc_s.u8(0x2F) != 0,
        dxgi_format: desc_s.u32(0x34),
    };

    let primary = desc_s.data(0x00);
    let secondary = desc_s.data(0x14);
    let pixels = if desc.high_res_in_secondary {
        if secondary.is_empty() {
            return Err(Error::Format(format!(
                "Reach bitm resource {res_idx} marks high-res mip in secondary page, but secondary data is empty"
            )));
        }
        secondary
    } else if !primary.is_empty() {
        primary
    } else if !secondary.is_empty() {
        secondary
    } else {
        return Err(Error::Format(format!(
            "Reach bitm resource {res_idx} has no primary or secondary pixel bytes"
        )));
    };
    Ok((desc, pixels.to_vec()))
}

pub fn decode_top_mip(cache: &mut Cache, datum: u32, index: usize) -> Result<(ResourceDescriptor, Image), Error> {
    let (desc, pixels) = read_submap_pixels(cache, datum, index)?;
    let img = decode_dxgi(&pixels, desc.width, desc.height, desc.dxgi_format)?;
    Ok((desc, img))
}

/// Decode the top mip level of all 6 faces of a Reach cubemap (`kind == 2`),
/// reordered from Blam stored face order into D3D11 order (`+X,-X,+Y,-Y,+Z,-Z`).
///
/// Reach MCC cubemaps store mips in mip-major layout (`[face0..face5]_mip0`
/// followed by smaller mips) when multiple levels are packed in `primary`,
/// so `face_step == top_face_bytes`.
pub fn decode_top_mip_cubemap(
    cache: &mut Cache,
    datum: u32,
    index: usize,
) -> Result<(ResourceDescriptor, [Image; 6]), Error> {
    let (desc, pixels) = read_submap_pixels(cache, datum, index)?;
    if desc.kind != 2 {
        return Err(Error::Unsupported(format!(
            "Reach bitm submap {index} has kind {} (expected cubemap kind 2)",
            desc.kind
        )));
    }
    let wu = usize::try_from(desc.width).map_err(|_| Error::Format("width overflow".into()))?;
    let hu = usize::try_from(desc.height).map_err(|_| Error::Format("height overflow".into()))?;
    let face_bytes = required_input_bytes(desc.dxgi_format, wu, hu)?;
    let faces = decode_dxgi_cubemap_faces_strided(
        &pixels,
        desc.width,
        desc.height,
        desc.dxgi_format,
        face_bytes,
    )?;
    Ok((desc, faces))
}

/// Normalize BC2/BC3 colour blocks so `c0 > c1` (workaround for `texture2ddecoder`
/// applying BC1's 3-colour+black mode when `c0 <= c1`, matching `h3::bitmap`).
fn four_colour(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(16) {
        let c0 = u16::from_le_bytes([block[8], block[9]]);
        let c1 = u16::from_le_bytes([block[10], block[11]]);
        if c0 > c1 {
            continue;
        }
        block[8..10].copy_from_slice(&c1.to_le_bytes());
        block[10..12].copy_from_slice(&c0.to_le_bytes());
        for b in &mut block[12..16] {
            *b = if c0 == c1 { 0 } else { *b ^ 0x55 };
        }
    }
    out
}

/// Decode one BC4 8-byte block to 16 floats (`-1..=1` when `signed`, `0..=1` otherwise).
fn bc4_block(b: &[u8], signed: bool) -> [f32; 16] {
    let (e0, e1) = if signed {
        ((b[0] as i8).max(-127) as f32 / 127.0, (b[1] as i8).max(-127) as f32 / 127.0)
    } else {
        (b[0] as f32 / 255.0, b[1] as f32 / 255.0)
    };
    let first_larger = if signed { (b[0] as i8) > (b[1] as i8) } else { b[0] > b[1] };
    let mut pal = [e0, e1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    if first_larger {
        for i in 1..7 {
            pal[i + 1] = (e0 * (7 - i) as f32 + e1 * i as f32) / 7.0;
        }
    } else {
        for i in 1..5 {
            pal[i + 1] = (e0 * (5 - i) as f32 + e1 * i as f32) / 5.0;
        }
        pal[6] = if signed { -1.0 } else { 0.0 };
        pal[7] = 1.0;
    }
    let bits = b[2..8]
        .iter()
        .enumerate()
        .fold(0u64, |acc, (i, &v)| acc | (u64::from(v) << (8 * i)));
    std::array::from_fn(|i| pal[((bits >> (3 * i)) & 7) as usize])
}

fn snorm8(v: u8) -> f32 {
    let s = v as i8;
    if s == i8::MIN {
        -1.0
    } else {
        f32::from(s) / 127.0
    }
}

fn snorm16(v: u16) -> f32 {
    let s = v as i16;
    if s == i16::MIN {
        -1.0
    } else {
        f32::from(s) / 32767.0
    }
}

fn unorm16_u8(v: u16) -> u8 {
    ((u32::from(v) * 255 + 32767) / 65535) as u8
}

/// D3D11 cubemap face order from Blam stored face order (`+X, +Y, -X, -Y, +Z, -Z`
/// -> `+X, -X, +Y, -Y, +Z, -Z`), binary-proven from:
/// - `haloreach.dll`: `FUN_18028a14c` reading `DAT_180a34440`
/// - `halo4.dll`: `FUN_180389c30` reading `DAT_180d60bc0`
/// - `groundhog.dll`: `FUN_180389750` reading `DAT_180d63370`
pub const CUBE_STORED_FOR_D3D: [usize; 6] = [0, 2, 1, 3, 4, 5];

fn unit_u8(v: f32) -> u8 {
    if v.is_nan() {
        return 0;
    }
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Reconstruct tangent-space RGB normal `(x, y, sqrt(1 - x^2 - y^2))` into RGBA8.
fn normal_rgba(x: f32, y: f32) -> [u8; 4] {
    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
    [unit_u8(x * 0.5 + 0.5), unit_u8(y * 0.5 + 0.5), unit_u8(z * 0.5 + 0.5), 255]
}

pub(crate) fn required_input_bytes(dxgi: u32, wu: usize, hu: usize) -> Result<usize, Error> {
    let px = wu.checked_mul(hu).ok_or_else(|| Error::Format("pixel count overflow".into()))?;
    let blocks = wu
        .div_ceil(4)
        .checked_mul(hu.div_ceil(4))
        .ok_or_else(|| Error::Format("BC block count overflow".into()))?;
    match dxgi {
        61 | 65 => Ok(px),
        49 | 51 | 54 | 56 | 85 | 86 | 115 => {
            px.checked_mul(2).ok_or_else(|| Error::Format("byte size overflow".into()))
        }
        24 | 28 | 29 | 31 | 35 | 87 | 88 | 91 | 93 => {
            px.checked_mul(4).ok_or_else(|| Error::Format("byte size overflow".into()))
        }
        10 | 11 | 13 => {
            px.checked_mul(8).ok_or_else(|| Error::Format("byte size overflow".into()))
        }
        2 => px.checked_mul(16).ok_or_else(|| Error::Format("byte size overflow".into())),
        71 | 72 | 80 | 81 => {
            blocks.checked_mul(8).ok_or_else(|| Error::Format("BC byte size overflow".into()))
        }
        74 | 75 | 77 | 78 | 83 | 84 | 95 | 96 | 98 | 99 => {
            blocks.checked_mul(16).ok_or_else(|| Error::Format("BC byte size overflow".into()))
        }
        other => Err(Error::Unsupported(format!(
            "unsupported DXGI bitmap format {other}"
        ))),
    }
}

/// Whether `reach::bitmap::decode_dxgi` decodes this DXGI format id.
pub fn is_supported_dxgi(dxgi: u32) -> bool {
    required_input_bytes(dxgi, 4, 4).is_ok()
}

/// Decode one DXGI mip surface (all 36 supported MCC DXGI format IDs across
/// Halo 3, Reach, Halo 4, and Halo 2: Anniversary MP) into RGBA8, validating
/// dimensions, format, and input buffer length before allocating any output memory.
pub fn decode_dxgi(raw: &[u8], w: u32, h: u32, dxgi: u32) -> Result<Image, Error> {
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!("invalid bitmap dimensions {w}x{h}")));
    }
    let wu = usize::try_from(w).map_err(|_| Error::Format("width overflow".into()))?;
    let hu = usize::try_from(h).map_err(|_| Error::Format("height overflow".into()))?;
    let need = required_input_bytes(dxgi, wu, hu)?;
    if raw.len() < need {
        return Err(Error::Format(format!(
            "DXGI {dxgi} bitmap {w}x{h} truncated ({} < {need})",
            raw.len()
        )));
    }
    let px_count = wu.checked_mul(hu).ok_or_else(|| Error::Format("pixel count overflow".into()))?;
    let rgba_len = px_count.checked_mul(4).ok_or_else(|| Error::Format("rgba len overflow".into()))?;
    let slice = &raw[..need];
    let mut rgba = vec![255u8; rgba_len];

    match dxgi {
        // DXGI_FORMAT_R32G32B32A32_FLOAT (2)
        2 => {
            for (i, c) in slice.chunks_exact(16).enumerate() {
                let f = |k: usize| f32::from_le_bytes(c[k * 4..k * 4 + 4].try_into().unwrap());
                rgba[i * 4] = unit_u8(f(0));
                rgba[i * 4 + 1] = unit_u8(f(1));
                rgba[i * 4 + 2] = unit_u8(f(2));
                rgba[i * 4 + 3] = unit_u8(f(3));
            }
        }
        // DXGI_FORMAT_R16G16B16A16_FLOAT (10)
        10 => {
            for (i, c) in slice.chunks_exact(8).enumerate() {
                let h16 = |k: usize| crate::h3::lighting::decode_f16(u16::from_le_bytes([c[k * 2], c[k * 2 + 1]]));
                rgba[i * 4] = unit_u8(h16(0));
                rgba[i * 4 + 1] = unit_u8(h16(1));
                rgba[i * 4 + 2] = unit_u8(h16(2));
                rgba[i * 4 + 3] = unit_u8(h16(3));
            }
        }
        // DXGI_FORMAT_R16G16B16A16_UNORM (11)
        11 => {
            for (i, c) in slice.chunks_exact(8).enumerate() {
                let u16c = |k: usize| unorm16_u8(u16::from_le_bytes([c[k * 2], c[k * 2 + 1]]));
                rgba[i * 4] = u16c(0);
                rgba[i * 4 + 1] = u16c(1);
                rgba[i * 4 + 2] = u16c(2);
                rgba[i * 4 + 3] = u16c(3);
            }
        }
        // DXGI_FORMAT_R16G16B16A16_SNORM (13)
        13 => {
            for (i, c) in slice.chunks_exact(8).enumerate() {
                let s16c = |k: usize| unit_u8(snorm16(u16::from_le_bytes([c[k * 2], c[k * 2 + 1]])) * 0.5 + 0.5);
                rgba[i * 4] = s16c(0);
                rgba[i * 4 + 1] = s16c(1);
                rgba[i * 4 + 2] = s16c(2);
                rgba[i * 4 + 3] = s16c(3);
            }
        }
        // DXGI_FORMAT_R10G10B10A2_UNORM (24)
        24 => {
            for (i, c) in slice.chunks_exact(4).enumerate() {
                let v = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                rgba[i * 4] = (((v & 0x3FF) * 255 + 511) / 1023) as u8;
                rgba[i * 4 + 1] = ((((v >> 10) & 0x3FF) * 255 + 511) / 1023) as u8;
                rgba[i * 4 + 2] = ((((v >> 20) & 0x3FF) * 255 + 511) / 1023) as u8;
                rgba[i * 4 + 3] = (((v >> 30) & 0x3) * 85) as u8;
            }
        }
        // DXGI_FORMAT_R8G8B8A8_UNORM / _SRGB (28, 29)
        28 | 29 => rgba.copy_from_slice(slice),
        // DXGI_FORMAT_R8G8B8A8_SNORM (31)
        31 => {
            for (i, c) in slice.chunks_exact(4).enumerate() {
                rgba[i * 4] = unit_u8(snorm8(c[0]) * 0.5 + 0.5);
                rgba[i * 4 + 1] = unit_u8(snorm8(c[1]) * 0.5 + 0.5);
                rgba[i * 4 + 2] = unit_u8(snorm8(c[2]) * 0.5 + 0.5);
                rgba[i * 4 + 3] = unit_u8(snorm8(c[3]) * 0.5 + 0.5);
            }
        }
        // DXGI_FORMAT_R16G16_UNORM (35)
        35 => {
            for (i, c) in slice.chunks_exact(4).enumerate() {
                rgba[i * 4] = unorm16_u8(u16::from_le_bytes([c[0], c[1]]));
                rgba[i * 4 + 1] = unorm16_u8(u16::from_le_bytes([c[2], c[3]]));
                rgba[i * 4 + 2] = 0;
            }
        }
        // DXGI_FORMAT_R8G8_UNORM (49): MCC maps Blam `A8Y8` (format=3, verified on
        // live Reach UI/CHUD bitmaps and matching `h3/bitmap.rs`) as [Y, A] -> [Y, Y, Y, A].
        // DXGI_FORMAT_R8G8_SNORM (51): 2-channel tangent-space normal with reconstructed +Z.
        49 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                rgba[i * 4] = c[0];
                rgba[i * 4 + 1] = c[0];
                rgba[i * 4 + 2] = c[0];
                rgba[i * 4 + 3] = c[1];
            }
        }
        51 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let px = normal_rgba(snorm8(c[0]), snorm8(c[1]));
                rgba[i * 4..i * 4 + 4].copy_from_slice(&px);
            }
        }
        // DXGI_FORMAT_R16_FLOAT (54) & DXGI_FORMAT_R16_UNORM (56)
        54 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let v = unit_u8(crate::h3::lighting::decode_f16(u16::from_le_bytes([c[0], c[1]])));
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
            }
        }
        56 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let v = unorm16_u8(u16::from_le_bytes([c[0], c[1]]));
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
            }
        }
        // DXGI_FORMAT_R8_UNORM (61) & DXGI_FORMAT_A8_UNORM (65)
        61 => {
            for (i, &v) in slice.iter().enumerate() {
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
            }
        }
        65 => {
            for (i, &a) in slice.iter().enumerate() {
                rgba[i * 4 + 3] = a;
            }
        }
        // DXGI_FORMAT_B5G6R5_UNORM (85)
        85 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let v = u32::from(u16::from_le_bytes([c[0], c[1]]));
                rgba[i * 4] = ((((v >> 11) & 31) * 255 + 15) / 31) as u8;
                rgba[i * 4 + 1] = ((((v >> 5) & 63) * 255 + 31) / 63) as u8;
                rgba[i * 4 + 2] = (((v & 31) * 255 + 15) / 31) as u8;
            }
        }
        // DXGI_FORMAT_B5G5R5A1_UNORM (86)
        86 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let v = u32::from(u16::from_le_bytes([c[0], c[1]]));
                rgba[i * 4] = ((((v >> 10) & 31) * 255 + 15) / 31) as u8;
                rgba[i * 4 + 1] = ((((v >> 5) & 31) * 255 + 15) / 31) as u8;
                rgba[i * 4 + 2] = (((v & 31) * 255 + 15) / 31) as u8;
                rgba[i * 4 + 3] = if v & 0x8000 != 0 { 255 } else { 0 };
            }
        }
        // DXGI_FORMAT_B8G8R8A8_UNORM / _SRGB & _B8G8R8X8_UNORM / _SRGB (87, 88, 91, 93)
        87 | 88 | 91 | 93 => {
            let opaque = matches!(dxgi, 88 | 93);
            for (i, p) in slice.chunks_exact(4).enumerate() {
                rgba[i * 4] = p[2];
                rgba[i * 4 + 1] = p[1];
                rgba[i * 4 + 2] = p[0];
                rgba[i * 4 + 3] = if opaque { 255 } else { p[3] };
            }
        }
        // DXGI_FORMAT_B4G4R4A4_UNORM (115)
        115 => {
            for (i, c) in slice.chunks_exact(2).enumerate() {
                let v = u32::from(u16::from_le_bytes([c[0], c[1]]));
                rgba[i * 4] = (((v >> 8) & 15) * 17) as u8;
                rgba[i * 4 + 1] = (((v >> 4) & 15) * 17) as u8;
                rgba[i * 4 + 2] = ((v & 15) * 17) as u8;
                rgba[i * 4 + 3] = (((v >> 12) & 15) * 17) as u8;
            }
        }
        // BC4 / BC5 UNORM & SNORM (80, 81, 83, 84)
        80 | 81 | 83 | 84 => {
            let signed = matches!(dxgi, 81 | 84);
            let two_channel = matches!(dxgi, 83 | 84);
            let stride = if two_channel { 16usize } else { 8usize };
            let bx_count = wu.div_ceil(4);
            let by_count = hu.div_ceil(4);
            for by in 0..by_count {
                for bx in 0..bx_count {
                    let off = (by * bx_count + bx) * stride;
                    let b = &slice[off..off + stride];
                    let r = bc4_block(&b[..8], signed);
                    let g = if two_channel { bc4_block(&b[8..16], signed) } else { [0.0; 16] };
                    for k in 0..16 {
                        let x = bx * 4 + (k % 4);
                        let y = by * 4 + (k / 4);
                        if x >= wu || y >= hu {
                            continue;
                        }
                        let c = match (two_channel, signed) {
                            (true, true) => normal_rgba(r[k], g[k]),
                            (true, false) => normal_rgba(r[k] * 2.0 - 1.0, g[k] * 2.0 - 1.0),
                            (false, true) => {
                                let v = unit_u8(r[k] * 0.5 + 0.5);
                                [v, v, v, 255]
                            }
                            (false, false) => {
                                let v = unit_u8(r[k]);
                                [v, v, v, 255]
                            }
                        };
                        let dst = (y * wu + x) * 4;
                        rgba[dst..dst + 4].copy_from_slice(&c);
                    }
                }
            }
        }
        // BC1 / BC2 / BC3 / BC6H / BC7 (71, 72, 74, 75, 77, 78, 95, 96, 98, 99)
        71 | 72 | 74 | 75 | 77 | 78 | 95 | 96 | 98 | 99 => {
            let pw = wu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC width overflow".into()))?;
            let ph = hu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC height overflow".into()))?;
            let pcount = pw.checked_mul(ph).ok_or_else(|| Error::Format("BC pixel count overflow".into()))?;
            let mut u32_buf = vec![0u32; pcount];
            let res = match dxgi {
                71 | 72 => texture2ddecoder::decode_bc1a(slice, pw, ph, &mut u32_buf),
                74 | 75 => texture2ddecoder::decode_bc2(&four_colour(slice), pw, ph, &mut u32_buf),
                77 | 78 => texture2ddecoder::decode_bc3(&four_colour(slice), pw, ph, &mut u32_buf),
                95 => texture2ddecoder::decode_bc6_unsigned(slice, pw, ph, &mut u32_buf),
                96 => texture2ddecoder::decode_bc6_signed(slice, pw, ph, &mut u32_buf),
                _ => texture2ddecoder::decode_bc7(slice, pw, ph, &mut u32_buf),
            };
            res.map_err(|e| Error::Format(format!("DXGI {dxgi} decode failed: {e}")))?;
            for y in 0..hu {
                for x in 0..wu {
                    let px = u32_buf[y * pw + x];
                    let dst = (y * wu + x) * 4;
                    rgba[dst] = ((px >> 16) & 0xFF) as u8;
                    rgba[dst + 1] = ((px >> 8) & 0xFF) as u8;
                    rgba[dst + 2] = (px & 0xFF) as u8;
                    rgba[dst + 3] = ((px >> 24) & 0xFF) as u8;
                }
            }
        }
        _ => unreachable!("required_input_bytes rejects unsupported DXGI formats"),
    }
    Ok(Image { width: w, height: h, rgba })
}

/// Decode 6 Blam-ordered cubemap faces (`+X, +Y, -X, -Y, +Z, -Z`) spaced by
/// `face_step` bytes into D3D11 face order (`+X, -X, +Y, -Y, +Z, -Z`) via
/// [`CUBE_STORED_FOR_D3D`].
pub fn decode_dxgi_cubemap_faces_strided(
    raw: &[u8],
    w: u32,
    h: u32,
    dxgi: u32,
    face_step: usize,
) -> Result<[Image; 6], Error> {
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!("invalid cubemap dimensions {w}x{h}")));
    }
    let wu = usize::try_from(w).map_err(|_| Error::Format("width overflow".into()))?;
    let hu = usize::try_from(h).map_err(|_| Error::Format("height overflow".into()))?;
    let face_bytes = required_input_bytes(dxgi, wu, hu)?;
    if face_step < face_bytes {
        return Err(Error::Format(format!(
            "DXGI {dxgi} cubemap face_step {face_step} < face_bytes {face_bytes}"
        )));
    }
    let total = 5usize
        .checked_mul(face_step)
        .and_then(|o| o.checked_add(face_bytes))
        .ok_or_else(|| Error::Format("cubemap byte size overflow".into()))?;
    if raw.len() < total {
        return Err(Error::Format(format!(
            "DXGI {dxgi} cubemap {w}x{h} truncated ({} < {total})",
            raw.len()
        )));
    }
    let mut stored: Vec<Image> = Vec::with_capacity(6);
    for f in 0..6 {
        let start = f * face_step;
        stored.push(decode_dxgi(&raw[start..start + face_bytes], w, h, dxgi)?);
    }
    Ok(std::array::from_fn(|d3d| stored[CUBE_STORED_FOR_D3D[d3d]].clone()))
}

/// Decode 6 contiguous Blam-ordered cubemap faces (`+X, +Y, -X, -Y, +Z, -Z`)
/// into D3D11 face order (`+X, -X, +Y, -Y, +Z, -Z`) via [`CUBE_STORED_FOR_D3D`].
pub fn decode_dxgi_cubemap_faces(
    raw: &[u8],
    w: u32,
    h: u32,
    dxgi: u32,
) -> Result<[Image; 6], Error> {
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!("invalid cubemap dimensions {w}x{h}")));
    }
    let wu = usize::try_from(w).map_err(|_| Error::Format("width overflow".into()))?;
    let hu = usize::try_from(h).map_err(|_| Error::Format("height overflow".into()))?;
    let face_bytes = required_input_bytes(dxgi, wu, hu)?;
    decode_dxgi_cubemap_faces_strided(raw, w, h, dxgi, face_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::Group;
    use crate::reach::cache::{CacheFile, Resource, HEADER_SIZE};
    use std::path::PathBuf;

    fn synthetic_reach_cache(control_blob: &[u8], resources: Vec<Resource>) -> Cache {
        let mut data = vec![0u8; HEADER_SIZE + 0x400];
        data[0..4].copy_from_slice(b"daeh");
        data[4..8].copy_from_slice(&13u32.to_le_bytes());
        data[0x0C] = 6; // Halo: Reach MCC
        // Set tag_section_size small so pointer_base stays valid.
        let tag_size: u32 = 0x400;
        data[0x4EC..0x4F0].copy_from_slice(&0u32.to_le_bytes()); // tag_section raw_off
        data[0x4F0..0x4F4].copy_from_slice(&tag_size.to_le_bytes()); // tag_section size
        // Place control blob right after HEADER_SIZE and wire a minimal `zone` tag?
        // Instead verify `CacheFile::from_image` + `resource_control` + `read_resource_descriptor`
        // by embedding a minimal `zone` tag in tag_section (at offset HEADER_SIZE).
        let mut file = CacheFile::from_image(PathBuf::from("reach_test.map"), data).unwrap();
        let ctrl_off = file.data.len();
        file.data.extend_from_slice(control_blob);
        file.set_test_control(ctrl_off, control_blob.len());
        file.resources = resources;
        Cache::from_map(file)
    }

    #[test]
    fn read_resource_descriptor_handles_valid_truncated_invalid_dims_and_oob() {
        let mut ctrl = vec![0u8; 0x100];
        // Resource 0 @ 0x00..0x48: root @ 0x00 points to descriptor @ 0x10 (512x256 DXGI 84 BC5_SNORM).
        ctrl[0x10 + 0x28..0x10 + 0x2A].copy_from_slice(&512u16.to_le_bytes());
        ctrl[0x10 + 0x2A..0x10 + 0x2C].copy_from_slice(&256u16.to_le_bytes());
        ctrl[0x10 + 0x2C] = 1;
        ctrl[0x10 + 0x2D] = 8;
        ctrl[0x10 + 0x2E] = 0;
        ctrl[0x10 + 0x2F] = 1;
        ctrl[0x10 + 0x34..0x10 + 0x38].copy_from_slice(&84u32.to_le_bytes());

        // Resource 1 @ 0x50..0x60: truncated (< 0x38 bytes).
        // Resource 2 @ 0x70..0xB8: invalid 0x0 dimensions.
        let mk_res = |off: u32, size: u32, fixups: Vec<(u32, u32)>| Resource {
            owner: None,
            owner_group: Group::new(b"bitm"),
            kind: Some(0),
            control_offset: off,
            control_size: size,
            flags: 0,
            segment: Some(0), // no segment table -> proves zero page I/O!
            root: 0x2000_0000,
            fixups,
            interops: Vec::new(),
        };
        let cache = synthetic_reach_cache(
            &ctrl,
            vec![
                mk_res(0x00, 0x48, vec![(0, 0x2000_0010)]),
                mk_res(0x50, 0x10, vec![]),
                mk_res(0x70, 0x48, vec![(0, 0x2000_0010)]),
            ],
        );

        let desc = read_resource_descriptor(&cache, 0).unwrap();
        assert_eq!(desc.width, 512);
        assert_eq!(desc.height, 256);
        assert_eq!(desc.dxgi_format, 84);
        assert!(desc.high_res_in_secondary);

        assert!(read_resource_descriptor(&cache, 1).is_err(), "truncated descriptor must error");
        assert!(read_resource_descriptor(&cache, 2).is_err(), "zero-dim descriptor must error");
        assert!(read_resource_descriptor(&cache, 99).is_err(), "out-of-range resource must error");
    }

    #[test]
    fn decode_dxgi_covers_all_13_batch5_formats_and_edge_cases() {
        // 2: R32G32B32A32_FLOAT (incl. NaN -> 0, +INF / >1 -> 255)
        let mut f32_px = Vec::new();
        for v in [0.5f32, f32::INFINITY, f32::NAN, 1.0] {
            f32_px.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(decode_dxgi(&f32_px, 1, 1, 2).unwrap().rgba, vec![128, 255, 0, 255]);

        // 10: R16G16B16A16_FLOAT (0.0, 0.5, 1.0, 1.0)
        let mut f16_px = Vec::new();
        for bits in [0x0000u16, 0x3800, 0x3C00, 0x3C00] {
            f16_px.extend_from_slice(&bits.to_le_bytes());
        }
        assert_eq!(decode_dxgi(&f16_px, 1, 1, 10).unwrap().rgba, vec![0, 128, 255, 255]);

        // 11: R16G16B16A16_UNORM
        let mut u16_px = Vec::new();
        for v in [0u16, 32768, 65535, 65535] {
            u16_px.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(decode_dxgi(&u16_px, 1, 1, 11).unwrap().rgba, vec![0, 128, 255, 255]);

        // 13: R16G16B16A16_SNORM (-32768 -> -1 -> 0, 0 -> 128, 32767 -> 255)
        let mut s16_px = Vec::new();
        for v in [i16::MIN, 0, i16::MAX, i16::MAX] {
            s16_px.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(decode_dxgi(&s16_px, 1, 1, 13).unwrap().rgba, vec![0, 128, 255, 255]);

        // 24: R10G10B10A2_UNORM (r=1023, g=512, b=0, a=2 -> 170)
        let p24: u32 = 1023 | (512 << 10) | (2 << 30);
        assert_eq!(decode_dxgi(&p24.to_le_bytes(), 1, 1, 24).unwrap().rgba, vec![255, 128, 0, 170]);

        // 31: R8G8B8A8_SNORM
        assert_eq!(decode_dxgi(&[0x80, 0x00, 0x7F, 0x7F], 1, 1, 31).unwrap().rgba, vec![0, 128, 255, 255]);

        // 35: R16G16_UNORM
        let mut rg16 = Vec::new();
        rg16.extend_from_slice(&65535u16.to_le_bytes());
        rg16.extend_from_slice(&32768u16.to_le_bytes());
        assert_eq!(decode_dxgi(&rg16, 1, 1, 35).unwrap().rgba, vec![255, 128, 0, 255]);

        // 49: R8G8_UNORM (`A8Y8` luminance-alpha: [y, y, y, a]) & 51: R8G8_SNORM (flat normal -> (128, 128, 255, 255))
        assert_eq!(decode_dxgi(&[64, 192], 1, 1, 49).unwrap().rgba, vec![64, 64, 64, 192]);
        assert_eq!(decode_dxgi(&[0, 0], 1, 1, 51).unwrap().rgba, vec![128, 128, 255, 255]);

        // 54: R16_FLOAT (0.5 -> 128) & 56: R16_UNORM (65535 -> 255)
        assert_eq!(decode_dxgi(&0x3800u16.to_le_bytes(), 1, 1, 54).unwrap().rgba, vec![128, 128, 128, 255]);
        assert_eq!(decode_dxgi(&65535u16.to_le_bytes(), 1, 1, 56).unwrap().rgba, vec![255, 255, 255, 255]);

        // 85: B5G6R5_UNORM (pure red = 0xF800), 86: B5G5R5A1_UNORM (pure green + a=1 = 0x83E0), 115: B4G4R4A4_UNORM
        assert_eq!(decode_dxgi(&0xF800u16.to_le_bytes(), 1, 1, 85).unwrap().rgba, vec![255, 0, 0, 255]);
        assert_eq!(decode_dxgi(&0x83E0u16.to_le_bytes(), 1, 1, 86).unwrap().rgba, vec![0, 255, 0, 255]);
        assert_eq!(decode_dxgi(&0x8F40u16.to_le_bytes(), 1, 1, 115).unwrap().rgba, vec![255, 68, 0, 136]);

        // 95/96: BC6H_UF16 / BC6H_SF16 & 98/99: BC7_UNORM / BC7_UNORM_SRGB (16-byte 4x4 block)
        let zero_block = [0u8; 16];
        assert_eq!(decode_dxgi(&zero_block, 4, 4, 95).unwrap().rgba.len(), 64);
        assert_eq!(decode_dxgi(&zero_block, 4, 4, 96).unwrap().rgba.len(), 64);
        assert_eq!(decode_dxgi(&zero_block, 4, 4, 98).unwrap().rgba.len(), 64);
        assert_eq!(decode_dxgi(&zero_block, 4, 4, 99).unwrap().rgba.len(), 64);
        assert!(decode_dxgi(&[0u8; 8], 4, 4, 95).is_err());
        assert!(decode_dxgi(&[0u8; 8], 4, 4, 98).is_err());

        // Cubemap face reorder `[0, 2, 1, 3, 4, 5]` (Blam -> D3D11 order) & strided stepping
        let mut cube_raw = Vec::new();
        for face in 0u8..6 {
            cube_raw.extend_from_slice(&[face, 0, 0, 255]);
        }
        let faces = decode_dxgi_cubemap_faces(&cube_raw, 1, 1, 28).unwrap();
        let order: Vec<u8> = faces.iter().map(|f| f.rgba[0]).collect();
        assert_eq!(order, vec![0, 2, 1, 3, 4, 5]);

        let mut strided = Vec::new();
        for face in 0u8..6 {
            strided.extend_from_slice(&[face, 10, 20, 255]);
            strided.extend_from_slice(&[99, 99, 99, 99]); // trailing mip padding
        }
        let sfaces = decode_dxgi_cubemap_faces_strided(&strided, 1, 1, 28, 8).unwrap();
        let sorder: Vec<u8> = sfaces.iter().map(|f| f.rgba[0]).collect();
        assert_eq!(sorder, vec![0, 2, 1, 3, 4, 5]);
        assert!(decode_dxgi_cubemap_faces_strided(&strided, 1, 1, 28, 2).is_err());

        // Truncation & unknown format rejected cleanly
        assert!(decode_dxgi(&[0u8; 4], 1, 1, 2).is_err());
        assert!(decode_dxgi(&[0u8; 16], 1, 1, 999).is_err());
    }

    #[test]
    fn optional_live_decode_top_mip_cubemap() {
        let cases = [
            (
                r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\haloreach\maps\cex_beaver_creek.map",
                "levels\\dlc\\cex_beaver_creek\\bitmaps\\cubemap_creek",
            ),
            (
                r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\haloreach\maps\20_sword_slayer.map",
                "levels\\solo\\m20\\bitmaps\\m20_atrium_cubemap",
            ),
        ];
        for (map_str, tag_name) in cases {
            let p = std::path::Path::new(map_str);
            if !p.exists() {
                continue;
            }
            let mut cache = Cache::open(p, None).expect("open reach map");
            let datum = cache
                .map
                .tags
                .iter()
                .find(|t| t.group.name() == "bitm" && t.name == tag_name)
                .map(|t| t.datum)
                .expect("cubemap bitm datum");
            let (desc, faces) = decode_top_mip_cubemap(&mut cache, datum, 0).expect("decode cubemap");
            assert_eq!(desc.kind, 2);
            for (i, face) in faces.iter().enumerate() {
                assert_eq!(face.width, desc.width);
                assert_eq!(face.height, desc.height);
                assert!(
                    face.rgba.iter().any(|&b| b != 0),
                    "{tag_name} face {i} is unexpectedly all zeros"
                );
            }
        }
    }
}
