//! Count an MCC Halo 3 map's BSP mesh parts by part type, and name the
//! shaders of the parts the game never draws (type 5, lightmap only):
//! `cargo run -p blam-cache --release --example h3_part_types -- <map>...`.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::{geometry, Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let mut cache = Cache::open(Path::new(&path), None).expect("open");
        let Some(sbsp) = cache.first(Group::new(b"sbsp")).map(|e| e.datum()) else { continue };
        let bsp = geometry::bsp(&mut cache, sbsp, None).expect("bsp");
        let mut kinds: BTreeMap<u8, usize> = BTreeMap::new();
        let mut hidden: BTreeMap<String, usize> = BTreeMap::new();
        for mesh in &bsp.meshes {
            for p in &mesh.parts {
                *kinds.entry(p.kind).or_default() += 1;
                if !p.is_drawn() {
                    let name = usize::try_from(p.material)
                        .ok()
                        .and_then(|m| bsp.materials.get(m))
                        .and_then(|&d| d.and_then(|d| cache.tag(d)))
                        .map_or("?".to_string(), |t| t.name().to_string());
                    *hidden.entry(name).or_default() += 1;
                }
            }
        }
        println!("{}: part types {kinds:?}", cache.map.name);
        for (name, n) in hidden {
            println!("  type 5: {n} x {name}");
        }
    }
}
