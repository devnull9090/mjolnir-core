//! Print an MCC Halo 3 map's device groups, machines and controls:
//! `cargo run -p blam-cache --release --example h3_devices -- <map> [raw]`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let raw = a.get(2).is_some();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let scnr = cache.first(Group::new(b"scnr")).expect("scenario");
    let r = scnr.root;
    let groups = r.block(0x12C, 0x28);
    let machines = r.block(0x138, 0x88);
    let mpal = r.block(0x144, 0x10);
    let controls = r.block(0x168, 0x78);
    let cpal = r.block(0x174, 0x10);
    println!("{}: {} device groups, {} machines ({} palette), {} controls ({} palette) [raw counts: groups {} machines {} controls {}]",
        cache.map.name, groups.count, machines.count, mpal.count, controls.count, cpal.count, r.u32(0x12C), r.u32(0x138), r.u32(0x168));
    for (i, g) in groups.iter().enumerate() {
        let name: String = g.bytes(0, 32).iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        println!("  group {i}: {name} initial {} flags {:#x}", g.f32(0x20), g.u16(0x24));
    }
    for (label, block, pal) in [("machine", machines, mpal), ("control", controls, cpal)] {
        for (i, m) in block.iter().enumerate() {
            let tag = pal.get(m.i16(0).max(0) as usize).and_then(|p| p.tagref(0));
            println!("  {label} {i}: {} pos {:?} rot {:?} groups power {} position {} device flags {:#x} flags {:#x}",
                tag.map(|t| t.name().to_string()).unwrap_or_default(), m.vec3(8), m.vec3(0x14), m.i16(0x6C), m.i16(0x6E), m.u32(0x70), m.u32(0x74));
            if raw {
                let b: Vec<String> = m.bytes(0x40, 0x48).chunks(4).map(|c| format!("{:02x?}", c)).collect();
                println!("     +0x40: {}", b.join(" "));
            }
        }
    }
}
