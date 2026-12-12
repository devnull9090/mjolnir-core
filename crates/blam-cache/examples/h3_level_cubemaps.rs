//! Decode a map's level cubemaps bitmap (`<name>_cubemaps`): each image's
//! size, kind and mean colour, and with an output folder each face as PNG:
//! `cargo run -p blam-cache --release --example h3_level_cubemaps -- <map> [out dir]`.

use std::path::Path;

use blam_cache::h3::{bitmap, Cache, Group};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_level_cubemaps <map> [out dir]");
        std::process::exit(2);
    };
    let out = args.get(1);
    let mut cache = Cache::open(Path::new(path), None).expect("opening the map");
    let tags: Vec<(u32, String)> = cache
        .map
        .tags
        .iter()
        .filter(|t| t.group == Group::new(b"bitm") && t.name.ends_with("_cubemaps"))
        .map(|t| (t.datum, t.name.clone()))
        .collect();
    for (datum, name) in tags {
        println!("{name}");
        for image in 0..256 {
            let Ok(b) = bitmap::decode(&mut cache, datum, image) else { break };
            let means: Vec<[u64; 3]> = b
                .layers
                .iter()
                .map(|l| {
                    let mut s = [0u64; 3];
                    for p in l.rgba.chunks_exact(4) {
                        for k in 0..3 {
                            s[k] += p[k] as u64;
                        }
                    }
                    let n = (l.rgba.len() / 4).max(1) as u64;
                    s.map(|v| v / n)
                })
                .collect();
            println!("  image {image}: {}x{} kind {} {} levels {} faces {} means {means:?}", b.width, b.height, b.kind, bitmap::dxgi_name(b.dxgi), b.levels, b.layers.len());
            if let Some(o) = out {
                std::fs::create_dir_all(o).expect("creating the output folder");
                for (f, l) in b.layers.iter().enumerate() {
                    let _ = bitmap::write_png(&Path::new(o).join(format!("cube{image}_face{f}.png")), l);
                }
            }
        }
    }
}
