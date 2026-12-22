//! Halo 1 `bitm` tag decoder supporting both internal map pixels and companion
//! `bitmaps.map` storage (`flags & 0x100`), 2D textures, mip chains, and 6-face
//! cubemaps.

use crate::h1::cache::Struct;
use crate::h1::Cache;
use crate::h2::bitmap::Image;
use crate::Error;

/// Decoded Halo 1 `bitmap_data` entry (`0x30` bytes inside `bitm + 0x60`).
#[derive(Debug, Clone, Copy)]
pub struct SubmapInfo {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// `0` = 2D, `1` = 3D, `2` = CubeMap.
    pub kind: u16,
    pub format: u16,
    pub flags: u16,
    pub mipmap_count: u16,
    pub pixels_offset: u32,
    pub pixels_size: u32,
}

impl SubmapInfo {
    pub fn is_external(self) -> bool {
        self.flags & 0x100 != 0
    }

    pub fn is_cubemap(self) -> bool {
        self.kind == 2
    }
}

fn with_bitm_root<T>(cache: &Cache, datum: u32, f: impl FnOnce(Struct<'_>) -> T) -> Option<T> {
    let entry = cache.map.entry(datum)?;
    if !cache.map.header.is_mcc
        && entry.externally_indexed
        && entry.data_va < cache.map.virtual_base
    {
        let raw = cache
            .bitmaps
            .as_ref()?
            .entry_bytes(entry.data_va as usize)
            .ok()?;
        let root = Struct {
            data: &raw,
            base_va: 0,
            base_offset: 0,
            at: 0,
        };
        return Some(f(root));
    }
    cache.map.tag(datum).map(|(_, root)| f(root))
}

/// Whether a Custom Edition map carries this bitmap itself, rather than taking
/// it from the game's shared `bitmaps.map`: its author's own, made for Custom
/// Edition. Stock maps take every bitmap from there. Always false for MCC.
pub fn map_owned(cache: &Cache, datum: u32) -> bool {
    !cache.map.header.is_mcc && cache.map.entry(datum).is_some_and(|e| !e.externally_indexed)
}

/// Read all submap descriptors from a Halo 1 `bitm` tag.
pub fn submaps(cache: &Cache, datum: u32) -> Vec<SubmapInfo> {
    with_bitm_root(cache, datum, |root| {
        let mut out = Vec::new();
        for b in root.block(0x60, 0x30).iter() {
            out.push(SubmapInfo {
                width: u32::from(b.u16(0x04)),
                height: u32::from(b.u16(0x06)),
                depth: u32::from(b.u16(0x08)).max(1),
                kind: b.u16(0x0A),
                format: b.u16(0x0C),
                flags: b.u16(0x0E),
                mipmap_count: b.u16(0x14),
                pixels_offset: b.u32(0x18),
                pixels_size: b.u32(0x1C),
            });
        }
        out
    })
    .unwrap_or_default()
}

/// Whether this Halo 1 bitmap fades its mipmaps toward neutral grey
/// (`bitm + 0x08` `detail_fade_factor > 0`, typical on CE detail maps).
pub fn has_faded_mips(cache: &Cache, datum: u32) -> bool {
    with_bitm_root(cache, datum, |root| {
        let f = root.f32(0x08);
        f.is_finite() && f > 0.0
    })
    .unwrap_or(false)
}

/// Whether `h1::bitmap` decodes this Halo 1 bitmap format id.
pub fn is_supported_format(format: u16) -> bool {
    level_byte_size(4, 4, format).is_some()
}

/// Human-readable Halo 1 `bitm` format name for census/diagnostic output.
pub fn format_name(format: u16) -> &'static str {
    match format {
        0 => "a8",
        1 => "y8",
        2 => "ay8",
        3 => "a8y8",
        6 => "r5g6b5",
        8 => "a1r5g5b5",
        9 => "a4r4g4b4",
        10 => "x8r8g8b8",
        11 => "a8r8g8b8",
        14 => "dxt1",
        15 => "dxt3",
        16 => "dxt5",
        17 => "p8_bump",
        _ => "unknown",
    }
}

fn level_byte_size(w: u32, h: u32, format: u16) -> Option<usize> {
    let (w, h) = (usize::try_from(w.max(1)).ok()?, usize::try_from(h.max(1)).ok()?);
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    match format {
        0..=2 | 17 => w.checked_mul(h),                             // A8, Y8, AY8, P8_BUMP
        3 | 6 | 8 | 9 => w.checked_mul(h)?.checked_mul(2),          // A8Y8, R5G6B5, A1R5G5B5, A4R4G4B4
        10 | 11 => w.checked_mul(h)?.checked_mul(4),                // X8R8G8B8, A8R8G8B8
        14 => bw.checked_mul(bh)?.checked_mul(8),                   // DXT1 (BC1)
        15 | 16 => bw.checked_mul(bh)?.checked_mul(16),             // DXT3 (BC2), DXT5 (BC3)
        _ => None,
    }
}

/// Halo 1 `P8_BUMP` (format 17) 256-entry tangent-space hemisphere normal table.
///
/// Indices `0..=248` cover the symmetric 19×19 clipped-octagon grid
/// `(ix, iy) ∈ [-9..=9]^2` with `|ix| + |iy| <= 11`, quadratically spaced so
/// index `124` is the exact flat normal `(128, 128, 255, 255)`. Indices
/// `249..=254` are zeroed and index `255` is the transparent flat normal
/// `(128, 128, 255, 0)`.
pub(crate) fn p8_bump_palette() -> &'static [[u8; 4]; 256] {
    static PALETTE: std::sync::OnceLock<[[u8; 4]; 256]> = std::sync::OnceLock::new();
    PALETTE.get_or_init(|| {
        let mut table = [[0u8; 4]; 256];
        let mut idx = 0usize;
        for iy in -9i32..=9 {
            for ix in -9i32..=9 {
                if ix.abs() + iy.abs() > 11 {
                    continue;
                }
                let u = (ix * ix.abs()) as f32 / 101.0;
                let v = (iy * iy.abs()) as f32 / 101.0;
                let z = (1.0 - u * u - v * v).max(0.0).sqrt();
                let r = (128.0 + u * 127.5).floor().clamp(0.0, 255.0) as u8;
                let g = (128.0 + v * 127.5).floor().clamp(0.0, 255.0) as u8;
                let b = ((z * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
                table[idx] = [r, g, b, 255];
                idx += 1;
            }
        }
        table[124] = [128, 128, 255, 255];
        table[255] = [128, 128, 255, 0];
        table
    })
}

fn decode_surface(raw: &[u8], w: u32, h: u32, format: u16) -> Result<Image, Error> {
    let (wu, hu) = (w.max(1) as usize, h.max(1) as usize);
    let expected = level_byte_size(w, h, format)
        .ok_or_else(|| Error::Unsupported(format!("unsupported Halo 1 bitmap format {format}")))?;
    if raw.len() < expected {
        return Err(Error::Format(format!(
            "bitmap surface {w}x{h} fmt {format} truncated ({} < {expected})",
            raw.len()
        )));
    }
    let rgba_len = wu
        .checked_mul(hu)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| Error::Format("bitmap dimensions overflow".into()))?;
    let slice = &raw[..expected];
    let mut rgba = vec![255u8; rgba_len];
    match format {
        0 => {
            // A8
            for (i, &a) in slice.iter().enumerate() {
                rgba[i * 4 + 3] = a;
            }
        }
        1 => {
            // Y8
            for (i, &y) in slice.iter().enumerate() {
                rgba[i * 4] = y;
                rgba[i * 4 + 1] = y;
                rgba[i * 4 + 2] = y;
            }
        }
        2 => {
            // AY8
            for (i, &v) in slice.iter().enumerate() {
                rgba[i * 4] = v;
                rgba[i * 4 + 1] = v;
                rgba[i * 4 + 2] = v;
                rgba[i * 4 + 3] = v;
            }
        }
        3 => {
            // A8Y8
            for (i, pair) in slice.chunks_exact(2).enumerate() {
                rgba[i * 4] = pair[0];
                rgba[i * 4 + 1] = pair[0];
                rgba[i * 4 + 2] = pair[0];
                rgba[i * 4 + 3] = pair[1];
            }
        }
        6 => {
            // R5G6B5
            for (i, pair) in slice.chunks_exact(2).enumerate() {
                let v = u16::from_le_bytes([pair[0], pair[1]]);
                rgba[i * 4] = (((v >> 11) & 0x1F) * 255 / 31) as u8;
                rgba[i * 4 + 1] = (((v >> 5) & 0x3F) * 255 / 63) as u8;
                rgba[i * 4 + 2] = ((v & 0x1F) * 255 / 31) as u8;
            }
        }
        8 => {
            // A1R5G5B5
            for (i, pair) in slice.chunks_exact(2).enumerate() {
                let v = u16::from_le_bytes([pair[0], pair[1]]);
                rgba[i * 4] = (((v >> 10) & 0x1F) * 255 / 31) as u8;
                rgba[i * 4 + 1] = (((v >> 5) & 0x1F) * 255 / 31) as u8;
                rgba[i * 4 + 2] = ((v & 0x1F) * 255 / 31) as u8;
                rgba[i * 4 + 3] = if (v >> 15) != 0 { 255 } else { 0 };
            }
        }
        9 => {
            // A4R4G4B4
            for (i, pair) in slice.chunks_exact(2).enumerate() {
                let v = u16::from_le_bytes([pair[0], pair[1]]);
                rgba[i * 4] = (((v >> 8) & 0xF) * 17) as u8;
                rgba[i * 4 + 1] = (((v >> 4) & 0xF) * 17) as u8;
                rgba[i * 4 + 2] = ((v & 0xF) * 17) as u8;
                rgba[i * 4 + 3] = (((v >> 12) & 0xF) * 17) as u8;
            }
        }
        10 | 11 => {
            // X8R8G8B8 / A8R8G8B8 (BGRA little-endian)
            for (i, px) in slice.chunks_exact(4).enumerate() {
                rgba[i * 4] = px[2];
                rgba[i * 4 + 1] = px[1];
                rgba[i * 4 + 2] = px[0];
                rgba[i * 4 + 3] = if format == 10 { 255 } else { px[3] };
            }
        }
        14..=16 => {
            // Decode BC1-3 onto 4x4 block-padded dimensions and crop to (wu, hu),
            // preserving 1-bit DXT1 alpha via decode_bc1a (matching h2::bitmap).
            let pw = wu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC width overflow".into()))?;
            let ph = hu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC height overflow".into()))?;
            let pcount = pw.checked_mul(ph).ok_or_else(|| Error::Format("BC buffer overflow".into()))?;
            let mut u32_buf = vec![0u32; pcount];
            let res = match format {
                14 => texture2ddecoder::decode_bc1a(slice, pw, ph, &mut u32_buf),
                15 => texture2ddecoder::decode_bc2(slice, pw, ph, &mut u32_buf),
                _ => texture2ddecoder::decode_bc3(slice, pw, ph, &mut u32_buf),
            };
            res.map_err(|e| Error::Format(format!("BC decode failed: {e}")))?;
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
        17 => {
            // P8_BUMP: 8-bit palette-indexed tangent-space hemisphere normal map.
            let pal = p8_bump_palette();
            for (i, &idx) in slice.iter().enumerate() {
                let c = pal[usize::from(idx)];
                rgba[i * 4..i * 4 + 4].copy_from_slice(&c);
            }
        }
        _ => return Err(Error::Unsupported(format!("unsupported Halo 1 bitmap format {format}"))),
    }
    Ok(Image { width: w.max(1), height: h.max(1), rgba })
}

fn read_raw_pixels(cache: &mut Cache, info: SubmapInfo) -> Result<Vec<u8>, Error> {
    let sz = info.pixels_size as usize;
    let off = info.pixels_offset as usize;
    if info.is_external() {
        let Some(bm) = cache.bitmaps.as_mut() else {
            return Err(Error::Format(
                "external Halo 1 bitmap requires companion bitmaps.map".into(),
            ));
        };
        bm.read_slice(u64::from(info.pixels_offset), sz)
    } else {
        let end = off
            .checked_add(sz)
            .ok_or_else(|| Error::Format("internal bitmap slice overflow".into()))?;
        cache
            .map
            .data
            .get(off..end)
            .map(|s| s.to_vec())
            .ok_or_else(|| Error::Format(format!("internal bitmap {off:#x}..{end:#x} out of bounds")))
    }
}

/// Decode mip 0 (or all mip levels when `all_mips` is true) of submap `index`.
pub fn decode_2d(cache: &mut Cache, datum: u32, index: usize, all_mips: bool) -> Result<Vec<Image>, Error> {
    let list = submaps(cache, datum);
    let info = *list
        .get(index)
        .ok_or_else(|| Error::Format(format!("bitmap submap {index} out of range ({})", list.len())))?;
    let raw = read_raw_pixels(cache, info)?;
    let max_mips = if all_mips {
        usize::from(info.mipmap_count).saturating_add(1)
    } else {
        1
    };
    let mut out = Vec::with_capacity(max_mips);
    let (mut w, mut h, mut cursor) = (info.width.max(1), info.height.max(1), 0usize);
    for _ in 0..max_mips {
        let Some(step) = level_byte_size(w, h, info.format) else {
            break;
        };
        let Some(next) = cursor.checked_add(step) else {
            break;
        };
        if next > raw.len() {
            break;
        }
        out.push(decode_surface(&raw[cursor..next], w, h, info.format)?);
        cursor = next;
        if w == 1 && h == 1 {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    if out.is_empty() {
        return Err(Error::Format("no bitmap mip levels decoded".into()));
    }
    Ok(out)
}

/// Decode a Halo 1 cubemap into 6 face images in D3D order (+X, -X, +Y, -Y, +Z, -Z).
///
/// Halo 1 MCC stores cubemaps **mip-major** (all 6 faces of mip 0 contiguously,
/// then mip 1, etc.) in stored face order `[+X, +Y, -X, -Y, +Z, -Z]` (matching
/// `h2::bitmap::decode_cube`, verified on `rasterizer\vector normalization`).
pub fn decode_cube(cache: &mut Cache, datum: u32, index: usize) -> Result<Vec<Image>, Error> {
    let list = submaps(cache, datum);
    let info = *list
        .get(index)
        .ok_or_else(|| Error::Format(format!("cubemap submap {index} out of range")))?;
    if !info.is_cubemap() {
        return Err(Error::Format(format!(
            "bitmap submap {index} is kind {}, expected cubemap (2)",
            info.kind
        )));
    }
    let raw = read_raw_pixels(cache, info)?;
    let mip0 = level_byte_size(info.width, info.height, info.format)
        .ok_or_else(|| Error::Unsupported(format!("unsupported cubemap format {}", info.format)))?;
    if mip0 == 0 {
        return Err(Error::Format("cubemap mip0 byte size is zero".into()));
    }

    const STORED_FOR_D3D: [usize; 6] = [0, 2, 1, 3, 4, 5];
    let mut faces = Vec::with_capacity(6);
    for stored_face in STORED_FOR_D3D {
        let start = stored_face
            .checked_mul(mip0)
            .ok_or_else(|| Error::Format("cubemap face offset overflow".into()))?;
        let end = start
            .checked_add(mip0)
            .ok_or_else(|| Error::Format("cubemap face end overflow".into()))?;
        if end > raw.len() {
            return Err(Error::Format(format!(
                "cubemap face {stored_face} truncated ({end} > {})",
                raw.len()
            )));
        }
        faces.push(decode_surface(&raw[start..end], info.width, info.height, info.format)?);
    }
    Ok(faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p8_bump_decodes_flat_and_transparent_normals() {
        let raw = [124u8, 255, 0, 248];
        let img = decode_surface(&raw, 2, 2, 17).unwrap();
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        // Index 124 = flat tangent-space normal (0, 0, +1), opaque.
        assert_eq!(&img.rgba[0..4], &[128, 128, 255, 255]);
        // Index 255 = flat normal with alpha 0.
        assert_eq!(&img.rgba[4..8], &[128, 128, 255, 0]);
        // Indices 0 and 248 are symmetric opposite corners of the clipped-octagon hemisphere.
        assert_eq!(img.rgba[11], 255);
        assert_eq!(img.rgba[15], 255);
        assert!(img.rgba[8] < 128 && img.rgba[12] > 128);
        assert!(img.rgba[9] < 128 && img.rgba[13] > 128);
        assert!(img.rgba[10] > 180 && img.rgba[14] > 180);
    }
}
