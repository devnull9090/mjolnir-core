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
pub fn decode_top_mip(cache: &mut Cache, datum: u32, index: usize) -> Result<(ResourceDescriptor, Image), Error> {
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

    let img = decode_dxgi(pixels, desc.width, desc.height, desc.dxgi_format)?;
    Ok((desc, img))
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

fn unit_u8(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Reconstruct tangent-space RGB normal `(x, y, sqrt(1 - x^2 - y^2))` into RGBA8.
fn normal_rgba(x: f32, y: f32) -> [u8; 4] {
    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
    [unit_u8(x * 0.5 + 0.5), unit_u8(y * 0.5 + 0.5), unit_u8(z * 0.5 + 0.5), 255]
}

fn required_input_bytes(dxgi: u32, wu: usize, hu: usize) -> Result<usize, Error> {
    let px = wu.checked_mul(hu).ok_or_else(|| Error::Format("pixel count overflow".into()))?;
    let blocks = wu
        .div_ceil(4)
        .checked_mul(hu.div_ceil(4))
        .ok_or_else(|| Error::Format("BC block count overflow".into()))?;
    match dxgi {
        61 | 65 => Ok(px),
        28 | 29 | 87 | 88 | 91 | 93 => px.checked_mul(4).ok_or_else(|| Error::Format("byte size overflow".into())),
        71 | 72 | 80 | 81 => blocks.checked_mul(8).ok_or_else(|| Error::Format("BC byte size overflow".into())),
        74 | 75 | 77 | 78 | 83 | 84 => blocks.checked_mul(16).ok_or_else(|| Error::Format("BC byte size overflow".into())),
        other => Err(Error::Unsupported(format!(
            "unsupported Halo: Reach DXGI bitmap format {other}"
        ))),
    }
}

/// Whether `reach::bitmap::decode_dxgi` decodes this DXGI format id.
pub fn is_supported_dxgi(dxgi: u32) -> bool {
    required_input_bytes(dxgi, 4, 4).is_ok()
}

/// Decode one Reach DXGI mip surface into RGBA8, validating dimensions, format,
/// and input buffer length before allocating any output memory.
pub fn decode_dxgi(raw: &[u8], w: u32, h: u32, dxgi: u32) -> Result<Image, Error> {
    if w == 0 || h == 0 || w > MAX_TEXTURE_DIM || h > MAX_TEXTURE_DIM {
        return Err(Error::Format(format!("invalid Reach bitmap dimensions {w}x{h}")));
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
        28 | 29 => rgba.copy_from_slice(slice),
        87 | 88 | 91 | 93 => {
            let opaque = matches!(dxgi, 88 | 93);
            for (i, p) in slice.chunks_exact(4).enumerate() {
                rgba[i * 4] = p[2];
                rgba[i * 4 + 1] = p[1];
                rgba[i * 4 + 2] = p[0];
                rgba[i * 4 + 3] = if opaque { 255 } else { p[3] };
            }
        }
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
        71 | 72 | 74 | 75 | 77 | 78 => {
            let pw = wu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC width overflow".into()))?;
            let ph = hu.div_ceil(4).checked_mul(4).ok_or_else(|| Error::Format("BC height overflow".into()))?;
            let pcount = pw.checked_mul(ph).ok_or_else(|| Error::Format("BC pixel count overflow".into()))?;
            let mut u32_buf = vec![0u32; pcount];
            let res = match dxgi {
                71 | 72 => texture2ddecoder::decode_bc1a(slice, pw, ph, &mut u32_buf),
                74 | 75 => texture2ddecoder::decode_bc2(&four_colour(slice), pw, ph, &mut u32_buf),
                _ => texture2ddecoder::decode_bc3(&four_colour(slice), pw, ph, &mut u32_buf),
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
}
