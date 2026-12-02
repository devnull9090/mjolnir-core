//! Print a map's fog planes and each BSP cluster's bounds and the bytes after
//! them (sky, media, visible sky, atmospheric fog, planar fog designator,
//! visible fog plane), marking the clusters whose bounds hold a point. The
//! designator says which clusters are in the planar fog (stage.rs
//! `planar_fog`): Headlong puts only its harbour (cluster 7) in it.
//!
//!   cargo run --release -p blam-cache --example h2_cluster_fog -- <map> [x y z]
use blam_cache::h2::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(std::path::Path::new(&a[1]), None).expect("open map");
    let p: Option<[f32; 3]> = if a.len() > 4 { Some([a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap()]) } else { None };
    let sbsp = Group::new(b"sbsp");
    for e in cache.map.tags.iter().filter(|e| e.group == sbsp && e.address.is_some()) {
        let Some(t) = cache.tag(&cache.map, e.datum) else { continue };
        for (i, f) in t.root.block(0x64, 0x1C).iter().enumerate() {
            println!("fog plane {i}: fog {} material {} plane {:?} {}", f.i16(0), f.i16(2), f.vec3(4), f.f32(0x10));
        }
        let mut counts = std::collections::BTreeMap::new();
        for (i, c) in t.root.block(0x9C, 0xB0).iter().enumerate() {
            let b: Vec<f32> = (0..6).map(|k| c.f32(0x54 + 4 * k)).collect();
            let bytes: Vec<i8> = (0..6).map(|k| c.u8(0x6C + k) as i8).collect();
            *counts.entry((bytes[4], bytes[5])).or_insert(0) += 1;
            let inside = p.map(|p| p[0] >= b[0] && p[0] <= b[1] && p[1] >= b[2] && p[1] <= b[3] && p[2] >= b[4] && p[2] <= b[5]).unwrap_or(false);
            println!("{i:3} x {:.1}..{:.1} y {:.1}..{:.1} z {:.1}..{:.1} sky {} media {} vsky {} atmo {} designator {} visible_plane {} bg {} {}",
                b[0], b[1], b[2], b[3], b[4], b[5], bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], c.i16(0x72), if inside { "<-- point" } else { "" });
        }
        println!("(designator, visible plane) -> clusters: {counts:?}");
    }
}
