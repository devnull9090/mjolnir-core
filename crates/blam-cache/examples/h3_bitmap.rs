//! Decode an MCC Halo 3 map's bitmaps:
//! `cargo run -p blam-cache --release --example h3_bitmap -- <map> [out dir] [per-format count]`.
//!
//! Decodes every image of every `bitm` tag and prints a census by stored
//! format and type: how many decoded, how many failed and the first reason.
//! With an output folder it writes PNGs of the first few images of each
//! format and type (a cube's or array's layers side by side).

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::bitmap::{self, Image};
use blam_cache::h3::{Cache, Group};

fn sheet(layers: &[Image]) -> Image {
    let (w, h) = (layers[0].width, layers[0].height);
    let mut rgba = vec![0u8; (w * h * 4) as usize * layers.len()];
    let row = (w * 4) as usize;
    for (i, l) in layers.iter().enumerate() {
        for y in 0..h as usize {
            let to = y * row * layers.len() + i * row;
            rgba[to..to + row].copy_from_slice(&l.rgba[y * row..(y + 1) * row]);
        }
    }
    Image { width: w * layers.len() as u32, height: h, rgba }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_bitmap <map> [out dir] [per-format count]");
        std::process::exit(2);
    };
    let out = args.get(1).map(Path::new);
    let per: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3);
    let mut cache = Cache::open(Path::new(path), None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    if let Some(o) = out {
        std::fs::create_dir_all(o).expect("creating the output folder");
    }
    let tags: Vec<(u32, String, Vec<bitmap::Info>)> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"bitm") && t.offset.is_some())
        .filter_map(|t| cache.tag(t.datum).map(|tag| (t.datum, t.name.clone(), bitmap::infos(&tag))))
        .collect();

    // (stored format, type) -> decoded, failed, first failure, written.
    let mut census: BTreeMap<(String, u8), (usize, usize, String, usize)> = BTreeMap::new();
    let (mut no_pixels, mut larger, mut images) = (0usize, 0usize, 0usize);
    for (datum, name, infos) in &tags {
        for (i, info) in infos.iter().enumerate() {
            images += 1;
            if info.resource.is_none() {
                no_pixels += 1;
                continue;
            }
            match bitmap::decode(&mut cache, *datum, i) {
                Ok(b) => {
                    if b.width > info.width || b.height > info.height {
                        larger += 1;
                    }
                    let key = (format!("{} ({}){}", bitmap::dxgi_name(b.dxgi), b.dxgi, if b.srgb { " srgb" } else { "" }), b.kind);
                    let e = census.entry(key).or_default();
                    e.0 += 1;
                    if let Some(o) = out.filter(|_| e.3 < per) {
                        e.3 += 1;
                        let stem: String = name.rsplit(['\\', '/']).next().unwrap_or(name).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                        let file = o.join(format!("{}_k{}_{stem}_{i}.png", bitmap::dxgi_name(b.dxgi), b.kind));
                        if let Err(e) = bitmap::write_png(&file, &sheet(&b.layers)) {
                            eprintln!("{e}");
                        }
                    }
                }
                Err(e) => {
                    let kind = bitmap::describe(&mut cache, *datum, i)
                        .map(|d| (format!("{} ({})", bitmap::dxgi_name(d.dxgi), d.dxgi), d.kind))
                        .unwrap_or_else(|_| ("no description".into(), 255));
                    let c = census.entry(kind).or_default();
                    c.1 += 1;
                    if c.2.is_empty() {
                        c.2 = format!("{name} [{i}]: {e}");
                    }
                }
            }
        }
    }
    println!("{}: {} bitmap tags, {images} images, {no_pixels} with no pixels in the map, {larger} stored larger than the tag says", cache.map.name, tags.len());
    let (mut ok, mut bad) = (0, 0);
    for ((format, kind), (good, failed, why, _)) in &census {
        ok += good;
        bad += failed;
        let kind = match kind { 0 => "2d", 2 => "cube", 3 => "array", _ => "?" };
        println!("  {format:<22} {kind:<5} {good:>5} decoded {failed:>4} failed  {why}");
    }
    println!("{ok} decoded, {bad} failed");
}
