//! Halo 4 and Halo 2: Anniversary multiplayer (`bitm`) hardware-resource
//! inspection and DXGI top-mip RGBA8 decoding.
//!
//! Gen 4 `bitm` tags store submap headers at `+0x7C` (stride `0x30`) and
//! hardware resource handles at `+0xA8` (stride `8`). Each `zone` control struct
//! (`bitmap_texture_interop_resource`, `0x5C` bytes) carries up to three
//! streaming tiers:
//! - `+0x00`: primary data (`Area::Primary`, low-res mips)
//! - `+0x14`: secondary data (`Area::Secondary`, mid-res mips)
//! - `+0x28`: tertiary data (`Area::Tertiary`, high-res top mip)
//! - `+0x3C`: `width: u16`, `+0x3E`: `height: u16`, `+0x4C`: `dxgi_format: u32`.

use crate::h2::Group;
use crate::reach::bitmap as reach_bitmap;
use crate::Error;

use super::cache::{u16_at, u32_at, CacheFile};
use super::Cache;

pub use crate::h2::bitmap::Image;

/// Maximum texture edge accepted before allocating decode buffers.
const MAX_TEXTURE_DIM: u32 = 16_384;

/// Bitmap compression curve value Gen 4 / Gen 3 uses for linear-light textures.
pub const CURVE_LINEAR: u8 = 3;

/// Metadata for one Gen 4 `bitm` submap entry.
#[derive(Debug, Clone, Copy)]
pub struct Submap {
    pub index: usize,
    pub width: u16,
    pub height: u16,
    pub depth: u16,
    pub mipmaps: u8,
    pub curve: u8,
    pub resource_index: Option<usize>,
}

/// Decoded Gen 4 `bitmap_texture_interop_resource` summary (`0x5C` bytes).
#[derive(Debug, Clone, Copy)]
pub struct BitmapInterop {
    pub width: u16,
    pub height: u16,
    pub depth: u8,
    pub mipmaps: u8,
    pub kind: u8,
    pub dxgi_format: u32,
    pub primary_size: u32,
    pub secondary_size: u32,
    pub tertiary_size: u32,
}

/// List submaps and hardware resource handles of a Gen 4 `bitm` tag.
pub fn submaps(map: &CacheFile, bitm_datum: u32) -> Result<Vec<Submap>, Error> {
    let entry = map
        .entry(bitm_datum)
        .ok_or_else(|| Error::Format(format!("Gen 4 bitm datum {bitm_datum:#x} not found")))?;
    if entry.group != Group::new(b"bitm") {
        return Err(Error::Format(format!(
            "datum {bitm_datum:#x} is {:?}, expected 'bitm'",
            entry.group
        )));
    }
    let root = entry
        .offset
        .ok_or_else(|| Error::Format(format!("Gen 4 bitm datum {bitm_datum:#x} is unloaded")))?;
    let (sub_cnt, sub_off) = map
        .block_checked(root + 0x7C, 0x30)
        .unwrap_or((0, 0));
    let (hw_cnt, hw_off) = map
        .block_checked(root + 0xA8, 8)
        .unwrap_or((0, 0));

    let mut out = Vec::with_capacity(sub_cnt);
    for i in 0..sub_cnt {
        let s = sub_off + i * 0x30;
        let width = u16_at(&map.data, s).unwrap_or(0);
        let height = u16_at(&map.data, s + 0x02).unwrap_or(0);
        let depth = u16_at(&map.data, s + 0x04).unwrap_or(1);
        let mipmaps = map.data.get(s + 0x10).copied().unwrap_or(1);
        let curve = map.data.get(s + 0x11).copied().unwrap_or(0);
        let resource_index = if i < hw_cnt {
            u32_at(&map.data, hw_off + i * 8)
                .filter(|&h| h != u32::MAX)
                .map(|h| (h & 0xFFFF) as usize)
        } else {
            None
        };
        out.push(Submap {
            index: i,
            width,
            height,
            depth,
            mipmaps,
            curve,
            resource_index,
        });
    }
    Ok(out)
}

/// Inspect the `bitmap_texture_interop_resource` header for `bitm_datum[submap_index]`
/// without inflating any resource pages.
pub fn inspect_interop(
    cache: &Cache,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<(usize, BitmapInterop), Error> {
    let subs = submaps(&cache.map, bitm_datum)?;
    let sub = subs.get(submap_index).ok_or_else(|| {
        Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x} has no submap {submap_index}"
        ))
    })?;
    let res_idx = sub.resource_index.ok_or_else(|| {
        Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x}[{submap_index}] has no hardware resource"
        ))
    })?;
    let meta = cache.resource_meta(res_idx)?;
    let interop = BitmapInterop {
        width: meta.u16(0x3C).unwrap_or(sub.width),
        height: meta.u16(0x3E).unwrap_or(sub.height),
        depth: meta.control.get(0x40).copied().unwrap_or(1),
        mipmaps: meta.control.get(0x41).copied().unwrap_or(sub.mipmaps),
        kind: meta.control.get(0x42).copied().unwrap_or(0),
        dxgi_format: meta.u32(0x4C).ok_or_else(|| {
            Error::Format(format!(
                "Gen 4 bitm {bitm_datum:#x} resource {res_idx} missing DXGI format"
            ))
        })?,
        primary_size: meta.u32(0x00).unwrap_or(0),
        secondary_size: meta.u32(0x14).unwrap_or(0),
        tertiary_size: meta.u32(0x28).unwrap_or(0),
    };
    Ok((res_idx, interop))
}

/// Whether a DXGI format already stores gamma-encoded sRGB color values.
pub fn is_srgb_dxgi(dxgi: u32) -> bool {
    matches!(dxgi, 29 | 72 | 75 | 78 | 91 | 93 | 99)
}

fn select_top_mip_tier(
    interop: &BitmapInterop,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<usize, Error> {
    if interop.tertiary_size > 0 {
        Ok(0x28)
    } else if interop.secondary_size > 0 {
        Ok(0x14)
    } else if interop.primary_size > 0 {
        Ok(0x00)
    } else {
        Err(Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x}[{submap_index}] has no populated mip tier"
        )))
    }
}

/// Decode the highest-resolution available mip of `bitm_datum[submap_index]`
/// together with its `(curve, dxgi_format)` metadata.
///
/// Only the tier holding the top mip (`tertiary` > `secondary` > `primary`) is
/// inflated from disk.
pub fn decode_top_mip_with_meta(
    cache: &mut Cache,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<(Image, u8, u32), Error> {
    let subs = submaps(&cache.map, bitm_datum)?;
    let sub = subs.get(submap_index).ok_or_else(|| {
        Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x} has no submap {submap_index}"
        ))
    })?;
    let curve = sub.curve;
    let (res_idx, interop) = inspect_interop(cache, bitm_datum, submap_index)?;
    let w = u32::from(interop.width);
    let h = u32::from(interop.height);
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!(
            "invalid Gen 4 bitmap dimensions {w}x{h}"
        )));
    }
    let tier_off = select_top_mip_tier(&interop, bitm_datum, submap_index)?;
    let raw = cache
        .read_resource_data(res_idx, tier_off)?
        .ok_or_else(|| {
            Error::Format(format!(
                "Gen 4 bitm {bitm_datum:#x}[{submap_index}] tier @{tier_off:#x} has no fixup"
            ))
        })?;
    let img = decode_dxgi(&raw, w, h, interop.dxgi_format)?;
    Ok((img, curve, interop.dxgi_format))
}

/// Unfold a raw 16x16x16 3D LUT texture (`Z=B`, `Y=G`, `X=R`) into UE5's `256x16`
/// horizontal slice strip (`ColorLookupTable` RGBA8).
fn unfold_3d_lut_strip(raw: &[u8], dxgi: u32) -> Result<Image, Error> {
    const N: usize = 16;
    if raw.len() < N * N * N * 4 {
        return Err(Error::Format(format!(
            "Gen 4 3D LUT buffer too short ({} < {})",
            raw.len(),
            N * N * N * 4
        )));
    }
    let bgra = match dxgi {
        87 | 91 => true,
        28 | 29 => false,
        _ => {
            return Err(Error::Unsupported(format!(
                "unsupported Gen 4 3D LUT DXGI format {dxgi}"
            )))
        }
    };
    let mut rgba = vec![0u8; 256 * 16 * 4];
    for g in 0..N {
        for b in 0..N {
            for r in 0..N {
                let src = (b * 256 + g * 16 + r) * 4;
                let dst = (g * 256 + b * 16 + r) * 4;
                let (rr, gg, bb) = if bgra {
                    (raw[src + 2], raw[src + 1], raw[src])
                } else {
                    (raw[src], raw[src + 1], raw[src + 2])
                };
                rgba[dst] = rr;
                rgba[dst + 1] = gg;
                rgba[dst + 2] = bb;
                rgba[dst + 3] = 255;
            }
        }
    }
    Ok(Image {
        width: 256,
        height: 16,
        rgba,
    })
}

/// Decode a Gen 4 16x16x16 3D color-grading LUT bitmap into UE5's `256x16` RGBA8 strip.
pub fn decode_3d_lut_strip(
    cache: &mut Cache,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<Image, Error> {
    let (res_idx, interop) = inspect_interop(cache, bitm_datum, submap_index)?;
    if interop.width != 16 || interop.height != 16 || interop.depth != 16 {
        return Err(Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x}[{submap_index}] is {}x{}x{}, expected 16x16x16 LUT",
            interop.width, interop.height, interop.depth
        )));
    }
    let tier_off = select_top_mip_tier(&interop, bitm_datum, submap_index)?;
    let raw = cache
        .read_resource_data(res_idx, tier_off)?
        .ok_or_else(|| {
            Error::Format(format!(
                "Gen 4 bitm {bitm_datum:#x}[{submap_index}] tier @{tier_off:#x} has no fixup"
            ))
        })?;
    unfold_3d_lut_strip(&raw, interop.dxgi_format)
}

/// Decode the highest-resolution available mip of `bitm_datum[submap_index]` to RGBA8.
///
/// Only the tier holding the top mip (`tertiary` > `secondary` > `primary`) is
/// inflated from disk.
pub fn decode_top_mip(
    cache: &mut Cache,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<Image, Error> {
    decode_top_mip_with_meta(cache, bitm_datum, submap_index).map(|(img, _, _)| img)
}

/// Decode all 6 cubemap faces of `bitm_datum[submap_index]` in D3D11 order
/// (`+X, -X, +Y, -Y, +Z, -Z`), together with `(curve, dxgi_format)`.
pub fn decode_cubemap_top_mip(
    cache: &mut Cache,
    bitm_datum: u32,
    submap_index: usize,
) -> Result<([Image; 6], u8, u32), Error> {
    let subs = submaps(&cache.map, bitm_datum)?;
    let sub = subs.get(submap_index).ok_or_else(|| {
        Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x} has no submap {submap_index}"
        ))
    })?;
    let curve = sub.curve;
    let (res_idx, interop) = inspect_interop(cache, bitm_datum, submap_index)?;
    let w = u32::from(interop.width);
    let h = u32::from(interop.height);
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!(
            "invalid Gen 4 cubemap dimensions {w}x{h}"
        )));
    }
    if interop.kind != 2 && interop.depth != 6 && sub.depth != 6 {
        return Err(Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x}[{submap_index}] is not a cubemap (kind={}, depth={})",
            interop.kind, interop.depth
        )));
    }
    let tiers = [
        (0x28usize, interop.tertiary_size),
        (0x14usize, interop.secondary_size),
        (0x00usize, interop.primary_size),
    ];
    let mut last_err: Option<Error> = None;
    for (tier_off, size) in tiers {
        if size == 0 {
            continue;
        }
        let Ok(Some(raw)) = cache.read_resource_data(res_idx, tier_off) else {
            continue;
        };
        match decode_dxgi_cubemap_faces(&raw, w, h, interop.dxgi_format) {
            Ok(faces) => return Ok((faces, curve, interop.dxgi_format)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        Error::Format(format!(
            "Gen 4 bitm {bitm_datum:#x}[{submap_index}] has no decodable cubemap tier"
        ))
    }))
}

/// Whether `h4::bitmap::decode_dxgi` decodes this DXGI format id.
pub fn is_supported_dxgi(dxgi: u32) -> bool {
    reach_bitmap::is_supported_dxgi(dxgi)
}

/// Re-export of MCC's binary-proven Blam -> D3D11 cubemap face remap (`[0, 2, 1, 3, 4, 5]`,
/// verified at `halo4.dll DAT_180d60bc0` and `groundhog.dll DAT_180d63370`).
pub use reach_bitmap::CUBE_STORED_FOR_D3D;

/// Decode 6 contiguous cubemap faces into D3D11 face order (`+X, -X, +Y, -Y, +Z, -Z`).
pub fn decode_dxgi_cubemap_faces(
    raw: &[u8],
    w: u32,
    h: u32,
    dxgi: u32,
) -> Result<[Image; 6], Error> {
    reach_bitmap::decode_dxgi_cubemap_faces(raw, w, h, dxgi)
}

/// Decode a Gen 4 DXGI mip surface into RGBA8 via the unified MCC DXGI decoder
/// in [`reach_bitmap::decode_dxgi`] (all 36 supported MCC DXGI format IDs
/// including HDR float, 16-bit UNORM/SNORM, R10G10B10A2, R8G8/R16G16,
/// B5G6R5/B5G5R5A1/B4G4R4A4, and BC1–BC7).
pub fn decode_dxgi(raw: &[u8], w: u32, h: u32, dxgi: u32) -> Result<Image, Error> {
    reach_bitmap::decode_dxgi(raw, w, h, dxgi).map_err(|e| match e {
        Error::Unsupported(_) => {
            Error::Unsupported(format!("unsupported Gen 4 DXGI bitmap format {dxgi}"))
        }
        err => err,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_dxgi_formats_match_d3d11_srgb_ids() {
        assert!(is_srgb_dxgi(72)); // BC1_UNORM_SRGB
        assert!(is_srgb_dxgi(78)); // BC3_UNORM_SRGB
        assert!(is_srgb_dxgi(99)); // BC7_UNORM_SRGB
        assert!(!is_srgb_dxgi(71)); // BC1_UNORM (linear)
        assert!(!is_srgb_dxgi(77)); // BC3_UNORM (linear)
        assert!(!is_srgb_dxgi(87)); // B8G8R8A8_UNORM (linear)
        assert_eq!(CURVE_LINEAR, 3);
    }

    #[test]
    fn unfold_3d_lut_strip_maps_bgra8_axes_into_256x16_ue5_strip() {
        let mut raw = vec![0u8; 16 * 16 * 16 * 4];
        let set_vox = |buf: &mut [u8], r: usize, g: usize, b: usize, px: [u8; 4]| {
            let i = (b * 256 + g * 16 + r) * 4;
            buf[i..i + 4].copy_from_slice(&px);
        };
        // DXGI 87 (BGRA8): [B, G, R, A]
        set_vox(&mut raw, 15, 0, 0, [0, 0, 254, 76]);
        set_vox(&mut raw, 0, 15, 0, [0, 254, 0, 149]);
        set_vox(&mut raw, 0, 0, 15, [254, 0, 0, 29]);

        let img = unfold_3d_lut_strip(&raw, 87).expect("unfold BGRA8 LUT");
        assert_eq!(img.width, 256);
        assert_eq!(img.height, 16);
        let px_at = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 256 + x) * 4;
            img.rgba[i..i + 4].try_into().unwrap()
        };
        assert_eq!(px_at(15, 0), [254, 0, 0, 255]);
        assert_eq!(px_at(0, 15), [0, 254, 0, 255]);
        assert_eq!(px_at(240, 0), [0, 0, 254, 255]);
    }
}
