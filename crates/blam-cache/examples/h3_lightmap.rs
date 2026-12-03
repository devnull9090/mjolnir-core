//! Write an MCC Halo 3 map's lightmap arrays as PNGs, a file per layer:
//! `cargo run -p blam-cache --release --example h3_lightmap -- <map> <out dir>`.

use std::path::Path;

use blam_cache::h3::bitmap;
use blam_cache::h3::{Cache, Group};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(path), Some(out)) = (args.first(), args.get(1)) else {
        eprintln!("usage: h3_lightmap <map> <out dir>");
        std::process::exit(2);
    };
    let mut cache = Cache::open(Path::new(path), None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    std::fs::create_dir_all(out).expect("creating the output folder");
    let tags: Vec<(u32, String)> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"bitm") && t.name.contains("_lightmap_"))
        .map(|t| (t.datum, t.name.clone()))
        .collect();
    for (datum, name) in tags {
        match bitmap::decode(&mut cache, datum, 0) {
            Ok(b) => {
                println!("{name}: {}x{} kind {} {} layers {}", b.width, b.height, b.kind, bitmap::dxgi_name(b.dxgi), b.layers.len());
                let stem = name.rsplit(['\\', '/']).next().unwrap_or(&name);
                for (i, l) in b.layers.iter().enumerate() {
                    let mut sum = [0u64; 4];
                    for p in l.rgba.chunks_exact(4) {
                        for k in 0..4 {
                            sum[k] += p[k] as u64;
                        }
                    }
                    let n = (l.rgba.len() / 4).max(1) as u64;
                    println!("  layer {i}: mean rgba {:?}", sum.map(|s| s / n));
                    let _ = bitmap::write_png(&Path::new(out).join(format!("{stem}_{i}.png")), l);
                }
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
}
