//! A map's lightmap BSPs' coefficient scale entries, each as its six floats:
//! `cargo run -p blam-cache --release --example h3_lightmap_scales -- <map>`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let path = std::env::args().nth(1).expect("usage: h3_lightmap_scales <map>");
    let cache = Cache::open(Path::new(&path), None).expect("opening the map");
    for t in cache.map.tags.iter().filter(|t| t.group == Group::new(b"Lbsp")) {
        let Some(tag) = cache.tag(t.datum) else { continue };
        println!("{}", t.name);
        for i in 0..9 {
            let v: [f32; 6] = std::array::from_fn(|k| tag.root.f32(0x08 + i * 0x18 + 4 * k));
            println!("  {i}: {v:9.4?}");
        }
    }
}
