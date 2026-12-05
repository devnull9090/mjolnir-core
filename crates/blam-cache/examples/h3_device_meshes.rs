//! Each machine's render model meshes (vertex type and node):
//! `cargo run -p blam-cache --release --example h3_device_meshes -- <map>...`.

use std::path::Path;

use blam_cache::h3::{model, Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let mut cache = Cache::open(Path::new(&path), None).expect("open");
        let modes: Vec<(String, u32)> = cache
            .map
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"mach") && t.offset.is_some())
            .filter_map(|t| {
                let m = cache.tag(t.datum)?.root.tagref(0x34)?.root.tagref(0)?;
                Some((t.name.clone(), m.datum()))
            })
            .collect();
        for (name, m) in modes {
            match model::read(&mut cache, m) {
                Ok(md) => {
                    let ms: Vec<String> = md
                        .meshes
                        .iter()
                        .map(|x| {
                            let mut used: Vec<u8> = x.skin.iter().map(|s| s.0[0]).collect();
                            used.sort();
                            used.dedup();
                            let w: Vec<u8> = x.skin.iter().take(3).map(|s| s.1[0]).collect();
                            format!("t{}n{}v{} decl{:?} nodes{:?} w{:?}", x.vertex_type, x.node, x.vertices.len(), x.declaration, used, w)
                        })
                        .collect();
                    println!("{name}: {}", ms.join(" "));
                }
                Err(e) => println!("{name}: {e}"),
            }
        }
    }
}
