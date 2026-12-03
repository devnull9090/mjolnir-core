//! Count the DXT3 and DXT5 texels of an MCC Halo 2 map's bitmaps that a
//! BC1-style reading of the colour block gets wrong:
//! `cargo run -p blam-cache --release --example h2_bc_census -- <map> [show]`.
//!
//! DXT3 and DXT5 always interpolate four colours. A decoder that applies
//! DXT1's rule reads a block whose first endpoint is not the greater as
//! three colours and black, so index 3 turns black and index 2 moves to the
//! midpoint. This counts, on each bitmap's largest level, the texels with
//! index 3 in such a block whose endpoints differ from black.

use std::path::Path;

use blam_cache::h2::{bitmap, Cache, Group, Struct, Tag};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let show: usize = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(15);
    let Some(textures) = cache.textures.as_ref() else {
        eprintln!("no textures.dat beside the map");
        std::process::exit(1);
    };
    let mut rows: Vec<(f64, usize, String, u32, u32, u16)> = Vec::new();
    let (mut bitmaps, mut hit, mut texels, mut black) = (0usize, 0usize, 0u64, 0u64);
    // Blocks whose first endpoint is the greater, equal, or the lesser.
    let mut order = [0u64; 3];
    for file in std::iter::once(&cache.map).chain(cache.shared.as_ref()) {
        for e in file.tags.iter().filter(|e| e.group == Group::new(b"bitm")) {
            let Some(at) = e.address.and_then(|x| file.offset(x)) else { continue };
            let tag = Tag { file, entry: e, root: Struct { file, at } };
            for (i, info) in bitmap::infos(&tag).iter().enumerate() {
                if info.format != 15 && info.format != 16 {
                    continue;
                }
                let Ok(data) = bitmap::read_entry(textures, info.offset, info.size) else { continue };
                let blocks = (info.width.div_ceil(4) * info.height.div_ceil(4)) as usize;
                let Some(level) = data.get(..blocks * 16) else { continue };
                bitmaps += 1;
                let mut wrong = 0u64;
                for b in level.chunks_exact(16) {
                    let (c0, c1) = (u16::from_le_bytes([b[8], b[9]]), u16::from_le_bytes([b[10], b[11]]));
                    order[match c0.cmp(&c1) {
                        std::cmp::Ordering::Greater => 0,
                        std::cmp::Ordering::Equal => 1,
                        std::cmp::Ordering::Less => 2,
                    }] += 1;
                    if c0 > c1 || (c0 == 0 && c1 == 0) {
                        continue;
                    }
                    let bits = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
                    wrong += (0..16).filter(|k| (bits >> (k * 2)) & 3 == 3).count() as u64;
                }
                texels += blocks as u64 * 16;
                black += wrong;
                if wrong > 0 {
                    hit += 1;
                    rows.push((wrong as f64 / (blocks * 16) as f64, i, tag.name().to_string(), info.width, info.height, info.format));
                }
            }
        }
    }
    println!(
        "{}: {bitmaps} DXT3/DXT5 bitmaps, {hit} with texels read black; {black} of {texels} texels ({:.2}%)",
        a[1].rsplit(['\\', '/']).next().unwrap_or(&a[1]),
        black as f64 * 100.0 / texels.max(1) as f64
    );
    println!("  colour blocks: {} first endpoint greater, {} equal, {} lesser", order[0], order[1], order[2]);
    rows.sort_by(|x, y| y.0.total_cmp(&x.0));
    for (share, i, name, w, h, f) in rows.iter().take(show) {
        println!("  {:5.1}%  {name} [{i}] {w}x{h} format {f}", share * 100.0);
    }
}
