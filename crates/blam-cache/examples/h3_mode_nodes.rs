//! Print a render model's nodes (name, parent, rest translation and
//! rotation) for every model whose path contains a filter:
//! `cargo run -p blam-cache --release --example h3_mode_nodes -- <map> <filter>`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    for t in cache.map.tags.iter().filter(|t| t.group == Group::new(b"mode") && t.offset.is_some() && t.name.contains(&a[2])) {
        let tag = cache.tag(t.datum).unwrap();
        println!("{}", t.name);
        for n in tag.root.block(0x30, 0x60).iter() {
            println!("  {} p{} t{:?} r{:?}", n.sid(0), n.i16(4), n.vec3(0x0C), [n.f32(0x18), n.f32(0x1C), n.f32(0x20), n.f32(0x24)]);
        }
    }
}
