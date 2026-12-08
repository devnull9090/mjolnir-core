//! Bitmap tags and their texture resources, and the shaders that name them.
//!
//! Measured on the installed MCC maps (guardian and zanzibar, build of
//! Dec 21 2023); what is a guess says so.
//!
//! # Bitmaps
//!
//! A `bitm` tag has a block of images at +0x60 (0x38 bytes each) and, at
//! +0x8C, one 8-byte resource handle per image: the low 16 bits index the
//! zone tag's resources (0xFFFFFFFF where the image has no pixels in this
//! map). An image element: `bitm` signature, u16 width, u16 height, u8
//! depth, u8 flags, u16 type at 0x0A (0 2D, 2 cube, 3 array), u16 format
//! at 0x0C, u16 flags at 0x0E, u8 count of levels below the first at 0x14,
//! u8 curve at 0x15.
//!
//! The resource is of the type named `bitmap_texture_interop_resource`. Its
//! root holds one pointer to a 0x38-byte description at the start of the
//! control data:
//!
//! | offset | field |
//! |---|---|
//! | 0x00 | data reference: pixels in the primary page |
//! | 0x14 | data reference: pixels in the secondary page (often empty) |
//! | 0x28 | u16 width, u16 height |
//! | 0x2C | u8 depth (array layers), u8 level count (all of them) |
//! | 0x2E | u8 type (0 2D, 2 cube, 3 array) |
//! | 0x2F | u8, 1 when the largest level is the secondary data |
//! | 0x30 | u32 DXGI format, the layout the bytes are really in |
//! | 0x34 | u8 the tag's format number, u8 curve, u16 flags |
//!
//! The DXGI number is what decoding goes by: it also says whether the
//! texture is sRGB. Seen: 10 (RGBA16F), 51 (R8G8 signed), 61 (R8), 65 (A8),
//! 71/72 (BC1), 74/75 (BC2), 77/78 (BC3), 84 (BC5 signed), 87/91 (BGRA8),
//! 115 (BGRA4). The width and height repeat the tag's (all 2,317 decoded
//! images on guardian agree); the description's are the ones used. Fifteen
//! guardian images name a resource with no control data at all: their
//! pixels are not in the map, and [`decode`] says so.
//!
//! Levels run largest first with no padding; a block-compressed level is
//! never smaller than one block. When the secondary data is present it is
//! the largest level alone and the primary data starts at the second.
//! A cube map is stored level-major: the six faces of a level together,
//! then the next level (seen on a 64-pixel BGRA cube: read face-major the
//! faces come out sheared). An array is stored layer-major: each layer's
//! whole chain, then the next layer (seen on a three-layer BGRA array).
//! Which stored cube face is which axis is not checked; Halo 2's MCC cubes
//! store +X, +Y, -X, -Y, +Z, -Z.
//!
//! # Shaders
//!
//! Every render method tag (`rmsh`, `rmtr`, `rmhg`, `rmd `, `rmw `, `rmfl`
//! and the rest of the family) opens with the same 0x40 bytes:
//!
//! | offset | field |
//! |---|---|
//! | 0x00 | tag reference: the definition (`rmdf`) |
//! | 0x10 | block of i16: the option chosen in each of the definition's categories |
//! | 0x28 | block: the compiled shader (0x84 bytes; one element) |
//!
//! and what follows depends on the group: an `rmsh` or `rmfl` has its global
//! material's string id at 0x40, an `rmtr` (terrain) four of them at
//! 0x40-0x4C, one per blended material (`base_map_m_0` to `_m_3`; an unused
//! one is 0). The other groups carry no material there.
//! The compiled element: tag reference to the template (`rmt2`) at 0x00,
//! block of textures at 0x10 (0x1C each: bitmap tag reference, i16 image
//! index at 0x10, u8 at 0x12 and 0x13 (sampler address and filter modes,
//! not decoded), u8 at 0x16: the index of the real constant holding this
//! texture's scale x, scale y, offset x, offset y), block of real constants
//! at 0x1C (four floats each).
//!
//! The template keeps the parameter names, in the same order as the values:
//! string id blocks at 0x48 (real constants), 0x54 (integers), 0x60
//! (booleans) and 0x6C (textures). A texture's own name is also the name of
//! its transform constant. The definition's categories are a block at 0x10
//! (0x18 each: name string id, block of options at 0x04, 0x1C each, opening
//! with the option's name). All of these are filled in MCC's caches.
//! The integer and boolean values are not read.

use serde_json::{json, Value};

pub use crate::h2::bitmap::{write_png, Image};
use crate::h3::{Cache, Group, RStruct, Struct, Tag};
use crate::Error;

/// One image of a `bitm` tag, as the tag records it.
#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// 0 2D, 2 cube, 3 array.
    pub kind: u16,
    /// The tag's format number ([`format_name`]).
    pub format: u16,
    pub flags: u16,
    /// Levels below the first.
    pub mipmaps: u32,
    pub curve: u8,
    /// The image's entry in the map's resources, if it has pixels here.
    pub resource: Option<usize>,
}

/// The tag format numbers seen in the maps.
pub fn format_name(format: u16) -> &'static str {
    match format {
        0 => "a8",
        1 => "y8",
        9 => "a4r4g4b4",
        11 => "a8r8g8b8",
        14 => "dxt1",
        15 => "dxt3",
        16 => "dxt5",
        22 => "v8u8",
        25 => "abgrfp16",
        33 => "dxn",
        _ => "unknown",
    }
}

/// The images of a `bitm` tag.
pub fn infos(tag: &Tag<'_>) -> Vec<Info> {
    let images = tag.root.block(0x60, 0x38);
    let handles = tag.root.block(0x8C, 8);
    images
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let handle = handles.get(i).map(|h| h.u32(0)).unwrap_or(u32::MAX);
            Info {
                width: e.u16(4) as u32,
                height: e.u16(6) as u32,
                depth: e.u8(8) as u32,
                kind: e.u16(0x0A),
                format: e.u16(0x0C),
                flags: e.u16(0x0E),
                mipmaps: e.u8(0x14) as u32,
                curve: e.u8(0x15),
                resource: (handle != u32::MAX).then_some((handle & 0xFFFF) as usize),
            }
        })
        .collect()
}

/// A decoded image: its largest level, one [`Image`] per layer (one for a
/// 2D bitmap, six for a cube in stored order, one per layer of an array).
#[derive(Debug, Clone)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    /// 0 2D, 2 cube, 3 array.
    pub kind: u8,
    /// Levels the resource holds.
    pub levels: u32,
    /// The DXGI format the pixels were stored in.
    pub dxgi: u32,
    pub srgb: bool,
    pub layers: Vec<Image>,
}

/// BC2 and BC3 blocks with every colour block put in four-colour order.
///
/// These formats always interpolate four colours; only BC1 reads endpoints
/// in ascending order as three colours and black. The decoder applies BC1's
/// rule to all three, which blackens such texels (over half of guardian's
/// lightmap). Swapping the endpoints and each texel's index (0 with 1, 2
/// with 3) gives the same four colours in the order the decoder expects.
fn four_colour(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    for block in out.chunks_exact_mut(16) {
        let (c0, c1) = (u16::from_le_bytes([block[8], block[9]]), u16::from_le_bytes([block[10], block[11]]));
        if c0 > c1 {
            continue;
        }
        block[8..10].copy_from_slice(&c1.to_le_bytes());
        block[10..12].copy_from_slice(&c0.to_le_bytes());
        for b in &mut block[12..16] {
            // Equal endpoints: every index names the one colour.
            *b = if c0 == c1 { 0 } else { *b ^ 0x55 };
        }
    }
    out
}

/// A DXGI format's short name, for reports.
pub fn dxgi_name(dxgi: u32) -> &'static str {
    match dxgi {
        2 => "rgba32f",
        10 => "rgba16f",
        11 => "rgba16",
        13 => "rgba16_snorm",
        24 => "r10g10b10a2",
        28 | 29 => "rgba8",
        31 => "rgba8_snorm",
        35 => "r16g16",
        49 => "r8g8",
        51 => "r8g8_snorm",
        54 => "r16f",
        56 => "r16",
        61 => "r8",
        65 => "a8",
        71 | 72 => "bc1",
        74 | 75 => "bc2",
        77 | 78 => "bc3",
        80 => "bc4",
        81 => "bc4_snorm",
        83 => "bc5",
        84 => "bc5_snorm",
        85 => "b5g6r5",
        86 => "b5g5r5a1",
        87 | 91 => "bgra8",
        88 | 93 => "bgrx8",
        95 | 96 => "bc6h",
        98 | 99 => "bc7",
        115 => "bgra4",
        _ => "unknown",
    }
}

fn is_srgb(dxgi: u32) -> bool {
    matches!(dxgi, 29 | 72 | 75 | 78 | 91 | 93 | 99)
}

/// Whether `h3::bitmap` decodes this DXGI format id.
pub fn is_supported_dxgi(dxgi: u32) -> bool {
    level_bytes(dxgi, 4, 4).is_some()
}

/// Bytes of one level of a format, or `None` for a format not decoded.
fn level_bytes(dxgi: u32, w: u32, h: u32) -> Option<usize> {
    let (w, h) = (w.max(1) as usize, h.max(1) as usize);
    let blocks = w.div_ceil(4) * h.div_ceil(4);
    Some(match dxgi {
        10 => w * h * 8,
        28 | 29 | 87 | 91 | 88 | 93 => w * h * 4,
        49 | 51 | 56 | 85 | 86 | 115 => w * h * 2,
        61 | 65 => w * h,
        71 | 72 | 80 | 81 => blocks * 8,
        74 | 75 | 77 | 78 | 83 | 84 | 95 | 96 | 98 | 99 => blocks * 16,
        _ => return None,
    })
}

fn half(bits: u16) -> f32 {
    let (s, e, m) = ((bits >> 15) & 1, (bits >> 10) & 31, (bits & 1023) as f32);
    let v = match e {
        0 => m / 1024.0 * 2f32.powi(-14),
        31 => f32::MAX,
        e => (1.0 + m / 1024.0) * 2f32.powi(e as i32 - 15),
    };
    if s == 1 { -v } else { v }
}

/// One BC4 block's sixteen values, -1..1 when signed and 0..1 otherwise.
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
    let bits = b[2..8].iter().enumerate().fold(0u64, |a, (i, &v)| a | (v as u64) << (8 * i));
    std::array::from_fn(|i| pal[((bits >> (3 * i)) & 7) as usize])
}

fn unit(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// A two-channel normal as an RGB one: blue rebuilt from the unit length.
fn normal(x: f32, y: f32) -> [u8; 4] {
    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
    [unit(x * 0.5 + 0.5), unit(y * 0.5 + 0.5), unit(z * 0.5 + 0.5), 255]
}

/// Decode one level to RGBA8. `data` is exactly the level's bytes.
fn decode_level(dxgi: u32, w: u32, h: u32, data: &[u8]) -> Result<Vec<u8>, Error> {
    let n = (w * h) as usize;
    let mut rgba = vec![0u8; n * 4];
    let mut px = |i: usize, c: [u8; 4]| rgba[i * 4..i * 4 + 4].copy_from_slice(&c);
    let u16le = |i: usize| u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]) as u32;
    let (bw, bh) = (w.div_ceil(4) as usize * 4, h.div_ceil(4) as usize * 4);
    match dxgi {
        10 => (0..n).for_each(|i| {
            let c = |k: usize| unit(half(u16::from_le_bytes([data[i * 8 + k * 2], data[i * 8 + k * 2 + 1]])));
            px(i, [c(0), c(1), c(2), c(3)])
        }),
        28 | 29 => (0..n).for_each(|i| px(i, [data[i * 4], data[i * 4 + 1], data[i * 4 + 2], data[i * 4 + 3]])),
        87 | 91 => (0..n).for_each(|i| px(i, [data[i * 4 + 2], data[i * 4 + 1], data[i * 4], data[i * 4 + 3]])),
        88 | 93 => (0..n).for_each(|i| px(i, [data[i * 4 + 2], data[i * 4 + 1], data[i * 4], 255])),
        // Luminance and alpha, as the tag's a8y8.
        49 => (0..n).for_each(|i| px(i, [data[i * 2], data[i * 2], data[i * 2], data[i * 2 + 1]])),
        51 => (0..n).for_each(|i| {
            let c = |v: u8| (v as i8).max(-127) as f32 / 127.0;
            px(i, normal(c(data[i * 2]), c(data[i * 2 + 1])))
        }),
        56 => (0..n).for_each(|i| {
            let v = (u16le(i) >> 8) as u8;
            px(i, [v, v, v, 255])
        }),
        61 => (0..n).for_each(|i| px(i, [data[i], data[i], data[i], 255])),
        65 => (0..n).for_each(|i| px(i, [255, 255, 255, data[i]])),
        85 => (0..n).for_each(|i| {
            let v = u16le(i);
            px(i, [((v >> 11) * 255 / 31) as u8, (((v >> 5) & 63) * 255 / 63) as u8, ((v & 31) * 255 / 31) as u8, 255])
        }),
        86 => (0..n).for_each(|i| {
            let v = u16le(i);
            let c = |s: u32| (((v >> s) & 31) * 255 / 31) as u8;
            px(i, [c(10), c(5), c(0), if v & 0x8000 != 0 { 255 } else { 0 }])
        }),
        115 => (0..n).for_each(|i| {
            let v = u16le(i);
            let c = |s: u32| (((v >> s) & 15) * 17) as u8;
            px(i, [c(8), c(4), c(0), c(12)])
        }),
        80 | 81 | 83 | 84 => {
            let (signed, two) = (dxgi == 81 || dxgi == 84, dxgi >= 83);
            let size = if two { 16 } else { 8 };
            for by in 0..bh / 4 {
                for bx in 0..bw / 4 {
                    let b = &data[(by * (bw / 4) + bx) * size..][..size];
                    let r = bc4_block(&b[..8], signed);
                    let g = if two { bc4_block(&b[8..16], signed) } else { [0.0; 16] };
                    for k in 0..16 {
                        let (x, y) = (bx * 4 + k % 4, by * 4 + k / 4);
                        if x >= w as usize || y >= h as usize {
                            continue;
                        }
                        let c = match (two, signed) {
                            (true, true) => normal(r[k], g[k]),
                            (true, false) => normal(r[k] * 2.0 - 1.0, g[k] * 2.0 - 1.0),
                            (false, true) => [unit(r[k] * 0.5 + 0.5); 4],
                            (false, false) => [unit(r[k]); 4],
                        };
                        px(y * w as usize + x, [c[0], c[1], c[2], 255]);
                    }
                }
            }
        }
        71 | 72 | 74 | 75 | 77 | 78 | 95 | 96 | 98 | 99 => {
            let mut out = vec![0u32; bw * bh];
            let r = match dxgi {
                // BC1 with its one-bit alpha, as D3D samples it.
                71 | 72 => texture2ddecoder::decode_bc1a(data, bw, bh, &mut out),
                74 | 75 => texture2ddecoder::decode_bc2(&four_colour(data), bw, bh, &mut out),
                77 | 78 => texture2ddecoder::decode_bc3(&four_colour(data), bw, bh, &mut out),
                95 => texture2ddecoder::decode_bc6_unsigned(data, bw, bh, &mut out),
                96 => texture2ddecoder::decode_bc6_signed(data, bw, bh, &mut out),
                _ => texture2ddecoder::decode_bc7(data, bw, bh, &mut out),
            };
            r.map_err(|e| Error::Format(format!("{}: {e}", dxgi_name(dxgi))))?;
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let c = out[y * bw + x];
                    px(y * w as usize + x, [(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8]);
                }
            }
        }
        f => return Err(Error::Unsupported(format!("DXGI format {f}"))),
    }
    Ok(rgba)
}

/// What a texture resource's description says, before any pixel is decoded.
#[derive(Debug, Clone, Copy)]
pub struct Description {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub levels: u32,
    pub kind: u8,
    pub dxgi: u32,
    pub primary_bytes: usize,
    pub secondary_bytes: usize,
}

fn description<'a>(view: &'a crate::h3::ResourceView) -> Result<(Description, RStruct<'a>), Error> {
    let def = view
        .root()
        .and_then(|r| r.pointer(0))
        .filter(|d| d.bytes(0, 0x38).len() == 0x38)
        .ok_or_else(|| Error::Format("the texture resource has no description (its pixels are not in this map)".into()))?;
    let d = Description {
        width: def.u16(0x28) as u32,
        height: def.u16(0x2A) as u32,
        depth: def.u8(0x2C) as u32,
        levels: def.u8(0x2D) as u32,
        kind: def.u8(0x2E),
        dxgi: def.u32(0x30),
        primary_bytes: def.data(0).len(),
        secondary_bytes: def.data(0x14).len(),
    };
    Ok((d, def))
}

/// The description of image `image` of the `bitm` tag `datum` (cheap next
/// to [`decode`], but it still reads the resource's pages).
pub fn describe(cache: &mut Cache, datum: u32, image: usize) -> Result<Description, Error> {
    let index = resource_index(cache, datum, image)?;
    let view = cache.resource(index)?;
    Ok(description(&view)?.0)
}

/// Header-only description of image `image` of `bitm` tag `datum`, reading
/// only the uncompressed `zone` control struct (no page I/O or DEFLATE).
pub fn describe_header(cache: &Cache, datum: u32, image: usize) -> Result<Description, Error> {
    let index = resource_index(cache, datum, image)?;
    let view = cache.resource_control(index)?;
    let def = view
        .root()
        .and_then(|r| r.pointer(0))
        .filter(|d| d.bytes(0, 0x38).len() == 0x38)
        .ok_or_else(|| Error::Format("the texture resource has no description".into()))?;
    Ok(Description {
        width: def.u16(0x28) as u32,
        height: def.u16(0x2A) as u32,
        depth: def.u8(0x2C) as u32,
        levels: def.u8(0x2D) as u32,
        kind: def.u8(0x2E),
        dxgi: def.u32(0x30),
        primary_bytes: def.u32(0) as usize,
        secondary_bytes: def.u32(0x14) as usize,
    })
}

fn resource_index(cache: &Cache, datum: u32, image: usize) -> Result<usize, Error> {
    let tag = cache.tag(datum).filter(|t| t.group() == Group::new(b"bitm")).ok_or_else(|| Error::Format(format!("{datum:08x} is not a bitmap in the map")))?;
    let info = *infos(&tag).get(image).ok_or_else(|| Error::Format(format!("{} has no image {image}", tag.name())))?;
    info.resource.ok_or_else(|| Error::Format(format!("{} image {image} has no pixels in this map", tag.name())))
}

/// Decode image `image` of the `bitm` tag `datum`: the largest level of
/// every layer. (The tag is named by datum, not by a [`Tag`], because a
/// `Tag` borrows the cache that reading a page has to change.)
pub fn decode(cache: &mut Cache, datum: u32, image: usize) -> Result<Bitmap, Error> {
    let index = resource_index(cache, datum, image)?;
    let view = cache.resource(index)?;
    let (d, def) = description(&view)?;
    if d.width == 0 || d.height == 0 || d.width > 16384 || d.height > 16384 {
        return Err(Error::Format(format!("a {}x{} texture", d.width, d.height)));
    }
    let size = level_bytes(d.dxgi, d.width, d.height)
        .ok_or_else(|| Error::Unsupported(format!("DXGI format {} ({})", d.dxgi, dxgi_name(d.dxgi))))?;
    let layers = match d.kind {
        2 => 6,
        3 => d.depth.max(1) as usize,
        0 => 1,
        k => return Err(Error::Unsupported(format!("texture type {k}"))),
    };
    let (primary, secondary) = (def.data(0), def.data(0x14));
    // Where layer `i`'s largest level starts. The secondary data, when
    // there is any, is that level alone for every layer (for an array this
    // layout is assumed, none was seen); otherwise a cube's faces sit side
    // by side and an array's layers are each a whole chain apart.
    let (data, step) = if !secondary.is_empty() {
        (secondary, size)
    } else if d.kind == 3 {
        (primary, primary.len() / layers)
    } else {
        (primary, size)
    };
    let mut out = Vec::with_capacity(layers);
    for i in 0..layers {
        let bytes = data.get(i * step..i * step + size).ok_or_else(|| {
            Error::Format(format!("{} bytes of pixels for {layers} layer(s) of {size} ({}x{} {})", data.len(), d.width, d.height, dxgi_name(d.dxgi)))
        })?;
        out.push(Image { width: d.width, height: d.height, rgba: decode_level(d.dxgi, d.width, d.height, bytes)? });
    }
    Ok(Bitmap { width: d.width, height: d.height, kind: d.kind, levels: d.levels, dxgi: d.dxgi, srgb: is_srgb(d.dxgi), layers: out })
}

/// Every stored level of a 2D image, largest first (a cube or array is
/// refused). Levels the resource does not hold are left out.
pub fn decode_levels(cache: &mut Cache, datum: u32, image: usize) -> Result<Vec<Image>, Error> {
    let index = resource_index(cache, datum, image)?;
    let view = cache.resource(index)?;
    let (d, def) = description(&view)?;
    if d.kind != 0 {
        return Err(Error::Unsupported(format!("levels of texture type {}", d.kind)));
    }
    let (primary, secondary) = (def.data(0), def.data(0x14));
    let mut out = Vec::new();
    let (mut w, mut h, mut at) = (d.width, d.height, 0usize);
    for level in 0..d.levels.max(1) {
        let size = level_bytes(d.dxgi, w, h)
            .ok_or_else(|| Error::Unsupported(format!("DXGI format {} ({})", d.dxgi, dxgi_name(d.dxgi))))?;
        let bytes = if level == 0 && !secondary.is_empty() {
            secondary.get(..size)
        } else {
            let b = primary.get(at..at + size);
            at += size;
            b
        };
        let Some(bytes) = bytes else { break };
        out.push(Image { width: w, height: h, rgba: decode_level(d.dxgi, w, h, bytes)? });
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    Ok(out)
}

/// One texture parameter of a shader.
#[derive(Debug, Clone)]
pub struct ShaderTexture {
    /// The parameter's name (`base_map`, `bump_map`, ...).
    pub name: String,
    /// The bitmap tag's path (empty when the reference is null or the tag
    /// is not in the map).
    pub bitmap: String,
    pub bitmap_datum: Option<u32>,
    /// Which image of the tag.
    pub image: i16,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

/// A render method tag read by name.
#[derive(Debug, Clone)]
pub struct Shader {
    /// The tag's group (`rmsh`, `rmtr`, ...).
    pub group: String,
    pub name: String,
    /// The definition tag's path (`shaders\shader`).
    pub definition: String,
    pub template: String,
    /// (category, option) in the definition's order, `("albedo",
    /// "detail_blend")`. An option the definition does not list is given
    /// as its number.
    pub options: Vec<(String, String)>,
    pub textures: Vec<ShaderTexture>,
    /// Real constants by name; a texture's transform is here too, under the
    /// texture's name.
    pub constants: Vec<(String, [f32; 4])>,
    /// The global material an `rmsh` or `rmfl` names, or a terrain's
    /// first (empty for the other groups, or when unset).
    pub material: String,
    /// Every global material the tag names: one for `rmsh` and `rmfl`, a
    /// terrain's four in the order of its blended materials (unused ones
    /// empty).
    pub materials: Vec<String>,
    /// The compiled shader's blend mode (postprocess +0x68) and flags
    /// (+0x6C; bit 1 is set only on alpha-tested shaders, about half of them:
    /// the `alpha_test` option is the test).
    pub blend_mode: u32,
    pub flags: u32,
    /// The render method's own flags (root +0x34, u16) and atmosphere
    /// setting (+0x38, an index into the `skya` tag's settings): with bit 1
    /// the surface is drawn through that setting instead of the view's,
    /// with bit 0 through none. Sky shaders set them (riverworld's dome
    /// and clouds name `haze_skydome`, its sun ring none).
    pub method_flags: u16,
    pub atmosphere: i32,
    /// The animated parameters the compiled passes route to real constants.
    pub animations: Vec<Animation>,
}

/// An animated parameter routed to a real constant: the constant's name,
/// what it drives (0 value, 1 colour, 2 uniform scale, 3 scale x, 4 scale
/// y, 5 translation x, 6 translation y, 7 frame, 8 alpha), its period in
/// seconds and its function data (read by `super::shader::slide`).
#[derive(Debug, Clone)]
pub struct Animation {
    pub constant: String,
    pub kind: u32,
    /// Whether an object or scenario input drives it rather than time.
    pub driven: bool,
    pub period: f32,
    pub function: Vec<u8>,
}

impl Shader {
    pub fn option(&self, category: &str) -> Option<&str> {
        self.options.iter().find(|(c, _)| c == category).map(|(_, o)| o.as_str())
    }
    pub fn texture(&self, name: &str) -> Option<&ShaderTexture> {
        self.textures.iter().find(|t| t.name == name)
    }
    pub fn constant(&self, name: &str) -> Option<[f32; 4]> {
        self.constants.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
    pub fn to_json(&self) -> Value {
        json!({
            "group": self.group,
            "name": self.name,
            "definition": self.definition,
            "template": self.template,
            "material": self.material,
            "materials": self.materials,
            "options": self.options.iter().map(|(c, o)| (c.clone(), json!(o))).collect::<serde_json::Map<_, _>>(),
            "textures": self.textures.iter().map(|t| json!({
                "name": t.name, "bitmap": t.bitmap, "image": t.image, "scale": t.scale, "offset": t.offset,
            })).collect::<Vec<_>>(),
            "constants": self.constants.iter().map(|(n, v)| (n.clone(), json!(v))).collect::<serde_json::Map<_, _>>(),
        })
    }
}

/// Whether a group is one of the render method family (all share the
/// leading layout [`shader`] reads).
pub fn is_render_method(group: Group) -> bool {
    let n = group.name();
    n.starts_with("rm") && !matches!(n.as_str(), "rmdf" | "rmt2" | "rmop" | "rmb" | "rmgl")
}

fn names(s: Struct<'_>, off: usize) -> Vec<String> {
    s.block(off, 4).iter().map(|e| e.sid(0).to_string()).collect()
}

/// Read a render method tag: its options, textures and constants by name.
/// `None` when the tag has no compiled shader or its template is not in
/// the map.
pub fn shader(_cache: &Cache, tag: &Tag<'_>) -> Option<Shader> {
    render_method(tag.root, &tag.group().name(), tag.name())
}

/// Read a render method laid out at `root`: a render method tag's root,
/// or one held inside another tag (a decal system's decals carry their
/// own). `group` and `name` say whose it is.
pub fn render_method(root: Struct<'_>, group: &str, name: &str) -> Option<Shader> {
    let compiled = root.block(0x28, 0x84).get(0)?;
    let template = compiled.tagref(0)?;
    let real_names = names(template.root, 0x48);
    let texture_names = names(template.root, 0x6C);

    let reals: Vec<[f32; 4]> =
        compiled.block(0x1C, 16).iter().map(|e| [e.f32(0), e.f32(4), e.f32(8), e.f32(12)]).collect();
    let constants: Vec<(String, [f32; 4])> =
        reals.iter().enumerate().map(|(i, v)| (real_names.get(i).cloned().unwrap_or_else(|| format!("real_{i}")), *v)).collect();
    let textures = compiled
        .block(0x10, 0x1C)
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let bitmap = e.tagref(0);
            let xform = reals.get(e.u8(0x16) as usize).copied().unwrap_or([1.0, 1.0, 0.0, 0.0]);
            ShaderTexture {
                name: texture_names.get(i).cloned().unwrap_or_else(|| format!("texture_{i}")),
                bitmap: bitmap.map(|b| b.name().to_string()).unwrap_or_default(),
                bitmap_datum: bitmap.map(|b| b.datum()),
                image: e.i16(0x10),
                scale: [xform[0], xform[1]],
                offset: [xform[2], xform[3]],
            }
        })
        .collect();

    let definition = root.tagref(0);
    let categories: Vec<(String, Vec<String>)> = definition
        .map(|d| {
            d.root
                .block(0x10, 0x18)
                .iter()
                .map(|c| (c.sid(0).to_string(), c.block(4, 0x1C).iter().map(|o| o.sid(0).to_string()).collect()))
                .collect()
        })
        .unwrap_or_default();
    let options = root
        .block(0x10, 2)
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let choice = e.i16(0);
            match categories.get(i) {
                Some((category, list)) => (
                    category.clone(),
                    usize::try_from(choice).ok().and_then(|c| list.get(c)).cloned().unwrap_or_else(|| choice.to_string()),
                ),
                None => (format!("category_{i}"), choice.to_string()),
            }
        })
        .collect();

    let materials: Vec<String> = match group {
        "rmsh" | "rmfl" => vec![root.sid(0x40).to_string()],
        "rmtr" => (0..4).map(|i| root.sid(0x40 + i * 4).to_string()).collect(),
        _ => Vec::new(),
    };
    // The compiled passes' routes (+0x44 passes of three packed u16
    // ranges: textures, vertex constants, pixel constants, each count << 10
    // | first; +0x50 routes of 4 bytes: u16 register, u8 animation, u8
    // target) and the animations they name (+0x5C, 0x24 each: u32 type,
    // string id input, string id range, f32 period, function data).
    let animated = compiled.block(0x5C, 0x24);
    let routes = compiled.block(0x50, 4);
    let mut seen = std::collections::BTreeSet::new();
    let mut animations = Vec::new();
    for pass in compiled.block(0x44, 6).iter() {
        for range in [pass.u16(2), pass.u16(4)] {
            let (first, count) = ((range & 0x3FF) as usize, (range >> 10) as usize);
            for i in first..first + count {
                let Some(r) = routes.get(i) else { continue };
                let (param, target) = (r.u8(2) as usize, r.u8(3) as usize);
                if !seen.insert((param, target)) {
                    continue;
                }
                let Some(a) = animated.get(param) else { continue };
                animations.push(Animation {
                    constant: constants.get(target).map(|(n, _)| n.clone()).unwrap_or_else(|| format!("real_{target}")),
                    kind: a.u32(0),
                    driven: a.u32(4) != 0 || a.u32(8) != 0,
                    period: a.f32(0x0C),
                    function: a.data(0x10).to_vec(),
                });
            }
        }
    }
    Some(Shader {
        group: group.to_string(),
        name: name.to_string(),
        definition: definition.map(|d| d.name().to_string()).unwrap_or_default(),
        template: template.name().to_string(),
        options,
        textures,
        constants,
        material: materials.first().cloned().unwrap_or_default(),
        materials,
        blend_mode: compiled.u32(0x68),
        flags: compiled.u32(0x6C),
        method_flags: root.u16(0x34),
        atmosphere: root.u32(0x38) as i32,
        animations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level's size: whole blocks for the compressed formats, never less
    /// than one (a 64-pixel BC1 chain of seven levels is 0xAB8 bytes).
    #[test]
    fn levels_are_sized_in_whole_blocks() {
        let chain: usize = (0..7).map(|l| level_bytes(71, 64 >> l, 64 >> l).unwrap()).sum();
        assert_eq!(chain, 0xAB8);
        assert_eq!(level_bytes(84, 128, 128), Some(0x4000));
        assert_eq!(level_bytes(87, 1, 1), Some(4));
        assert_eq!(level_bytes(999, 4, 4), None);
    }

    /// A signed BC4 block whose endpoints are -127 and 127 with every index
    /// 0 reads -1; index 1 reads 1.
    #[test]
    fn signed_bc4_blocks_span_minus_one_to_one() {
        let mut b = [0x81u8, 0x7F, 0, 0, 0, 0, 0, 0];
        assert!(bc4_block(&b, true).iter().all(|&v| v == -1.0));
        b[2..8].copy_from_slice(&[0x49, 0x92, 0x24, 0x49, 0x92, 0x24]);
        assert!(bc4_block(&b, true).iter().all(|&v| v == 1.0));
        assert_eq!(normal(0.0, 0.0), [128, 128, 255, 255]);
    }

    #[test]
    fn halves_decode() {
        assert_eq!(half(0x3C00), 1.0);
        assert_eq!(half(0x0000), 0.0);
        assert_eq!(half(0xC000), -2.0);
    }

    #[test]
    fn describe_header_reads_control_without_pages_and_handles_edge_cases() {
        use std::collections::HashMap;
        use std::path::PathBuf;
        use crate::h3::cache::{CacheFile, Resource, TagEntry, HEADER_SIZE};

        // Construct a minimal synthetic Halo 3 CacheFile holding 1 bitm tag + 2 resources
        // (resource 0: valid 0x38 descriptor; resource 1: truncated 0x10 descriptor).
        let mut data = vec![0u8; HEADER_SIZE + 0x400];
        data[0..4].copy_from_slice(b"daeh");
        data[4..8].copy_from_slice(&13u32.to_le_bytes());
        data[0x0C] = 2; // Halo 3
        // Put tag section + bitm tag at HEADER_SIZE + 0x00, control blob at HEADER_SIZE + 0x200.
        let tag_off = HEADER_SIZE;
        let bitm_images_off = HEADER_SIZE + 0x100;
        let bitm_hw_off = HEADER_SIZE + 0x180;
        let ctrl_base = HEADER_SIZE + 0x200;

        // Tag virtual addressing: virtual_base = 0, tag_section = 0, tag pointers stored >> 2.
        // bitm + 0x60: images block (count=2, stride=0x38, ptr=bitm_images_off >> 2)
        data[tag_off + 0x60..tag_off + 0x64].copy_from_slice(&2u32.to_le_bytes());
        data[tag_off + 0x64..tag_off + 0x68].copy_from_slice(&((bitm_images_off >> 2) as u32).to_le_bytes());
        // bitm + 0x8C: hardware resources block (count=2, stride=8, ptr=bitm_hw_off >> 2)
        data[tag_off + 0x8C..tag_off + 0x90].copy_from_slice(&2u32.to_le_bytes());
        data[tag_off + 0x90..tag_off + 0x94].copy_from_slice(&((bitm_hw_off >> 2) as u32).to_le_bytes());
        // Two 0x38-byte image entries
        for i in 0..2 {
            let e = bitm_images_off + i * 0x38;
            data[e..e + 4].copy_from_slice(b"mtib");
            data[e + 4..e + 6].copy_from_slice(&256u16.to_le_bytes());
            data[e + 6..e + 8].copy_from_slice(&128u16.to_le_bytes());
        }
        // Two 8-byte hardware resource handles (resource 0 and resource 1)
        data[bitm_hw_off..bitm_hw_off + 4].copy_from_slice(&0u32.to_le_bytes());
        data[bitm_hw_off + 8..bitm_hw_off + 12].copy_from_slice(&1u32.to_le_bytes());

        // Control blob for resource 0 (offset 0, size 0x48):
        // root struct at control+0 has pointer fixup at 0 -> control+0x10 (Area::Control = 1 << 29 = 0x2000_0000).
        let d0 = ctrl_base + 0x10;
        data[d0..d0 + 4].copy_from_slice(&4096u32.to_le_bytes()); // primary_bytes
        data[d0 + 0x14..d0 + 0x18].copy_from_slice(&16384u32.to_le_bytes()); // secondary_bytes
        data[d0 + 0x28..d0 + 0x2A].copy_from_slice(&512u16.to_le_bytes()); // width
        data[d0 + 0x2A..d0 + 0x2C].copy_from_slice(&256u16.to_le_bytes()); // height
        data[d0 + 0x2C] = 1; // depth
        data[d0 + 0x2D] = 9; // levels
        data[d0 + 0x2E] = 2; // kind (cube)
        data[d0 + 0x30..d0 + 0x34].copy_from_slice(&78u32.to_le_bytes()); // DXGI BC3_SRGB

        let total_len = data.len() as u32;
        let mut file = CacheFile::from_image(PathBuf::from("test.map"), data).unwrap();
        file.tag_section = 0;
        file.tag_section_size = total_len;
        file.virtual_base = 0;
        file.set_test_control(ctrl_base, 0x100);
        file.tags.push(TagEntry {
            group: Group::new(b"bitm"),
            datum: 0x0001_0000,
            offset: Some(tag_off),
            name: "test\\tex".into(),
        });
        file.resources.push(Resource {
            owner: Some(0x0001_0000),
            owner_group: Group::new(b"bitm"),
            kind: Some(0),
            control_offset: 0,
            control_size: 0x48,
            flags: 0,
            segment: Some(0), // segment missing -> proves describe_header never touches pages!
            root: 0x2000_0000,
            fixups: vec![(0, 0x2000_0010)],
            interops: Vec::new(),
        });
        file.resources.push(Resource {
            owner: Some(0x0001_0000),
            owner_group: Group::new(b"bitm"),
            kind: Some(0),
            control_offset: 0x60,
            control_size: 0x10, // truncated (< 0x38)
            flags: 0,
            segment: None,
            root: 0x2000_0000,
            fixups: vec![(0, 0x2000_0004)],
            interops: Vec::new(),
        });
        // Verify overflow safety on control() directly via a resource with u32::MAX offset.
        let oob_res = Resource {
            owner: None,
            owner_group: Group::new(b"bitm"),
            kind: None,
            control_offset: u32::MAX,
            control_size: 16,
            flags: 0,
            segment: None,
            root: 0,
            fixups: Vec::new(),
            interops: Vec::new(),
        };
        assert!(file.control(&oob_res).is_empty());

        let cache = Cache {
            map: file,
            dir: PathBuf::new(),
            shared: HashMap::new(),
            recent: Vec::new(),
        };
        // End-to-end describe_header on valid resource 0 (zero page I/O even with segment: Some(0)).
        let desc = describe_header(&cache, 0x0001_0000, 0).unwrap();
        assert_eq!((desc.width, desc.height, desc.depth, desc.levels, desc.kind, desc.dxgi), (512, 256, 1, 9, 2, 78));
        assert_eq!((desc.primary_bytes, desc.secondary_bytes), (4096, 16384));
        // Resource 1 has truncated control data -> describe_header must error cleanly.
        assert!(describe_header(&cache, 0x0001_0000, 1).is_err());
        // Out-of-range resource index must error cleanly.
        assert!(cache.resource_control(99).is_err());
    }
}
