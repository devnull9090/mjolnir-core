//! Dump raw vertices of one of a lightmap BSP's vertex buffers:
//! `cargo run -p blam-cache --release --example h3_vbdump -- <map> <buffer> [count]`.
use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let index: usize = a[2].parse().unwrap();
    let n: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(6);
    let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("Lbsp");
    let view = cache.resource_of(l, "render_geometry_api_resource_definition").unwrap().unwrap();
    let root = view.root().unwrap();
    let def = root.block(0x18, 12).get(index).unwrap().pointer(0).unwrap();
    let (count, decl, stride) = (def.u32(0), def.i16(4), def.i16(6));
    println!("buffer {index}: {count} vertices, declaration {decl}, stride {stride}");
    for v in def.data(8).chunks_exact(stride as usize).take(n) {
        println!("  {}", v.chunks(4).map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>()).collect::<Vec<_>>().join(" "));
    }
}
