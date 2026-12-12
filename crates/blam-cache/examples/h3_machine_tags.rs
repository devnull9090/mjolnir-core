//! Print the device fields, model references and collision BSPs of an MCC
//! Halo 3 map's machine and control tags:
//! `cargo run -p blam-cache --release --example h3_machine_tags -- <map>`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    for g in [b"mach", b"ctrl"] {
        let tags: Vec<u32> = cache.map.tags.iter().filter(|t| t.group == Group::new(g) && t.offset.is_some()).map(|t| t.datum).collect();
        for d in tags {
            let t = cache.tag(d).unwrap();
            let r = t.root;
            let snd = |o: usize| r.tagref(o).map(|t| t.name().rsplit('\\').next().unwrap_or("").to_string()).unwrap_or_default();
            println!("{} {}", t.group().name(), t.name());
            println!("  device flags {:#x} power {} {} position {} {} depowered {} {} lightmap {:#x} delay {} radius {}",
                r.u32(0xF8), r.f32(0xFC), r.f32(0x100), r.f32(0x104), r.f32(0x108), r.f32(0x10C), r.f32(0x110), r.u16(0x114), r.f32(0x178), r.f32(0x18C));
            println!("  sounds open {:?} close {:?} opened {:?} closed {:?} depowered {:?} repowered {:?}", snd(0x118), snd(0x128), snd(0x138), snd(0x148), snd(0x158), snd(0x168));
            if g == b"mach" {
                println!("  machine type {} flags {:#x} +0x194 {} ({:#x}) occlusion {} {} +0x1A0 {:#x} path {}",
                    r.i16(0x190), r.u16(0x192), r.f32(0x194), r.u32(0x194), r.f32(0x198), r.f32(0x19C), r.u32(0x1A0), r.i16(0x1A4));
            } else {
                println!("  control type {} triggers {} call {} on {:?} off {:?} deny {:?}", r.i16(0x190), r.i16(0x192), r.f32(0x194), snd(0x19C), snd(0x1AC), snd(0x1BC));
            }
            let Some(hlmt) = r.tagref(0x34) else { continue };
            let name = |o: usize| hlmt.root.tagref(o).map(|t| format!("{} {}", t.group().name(), t.name())).unwrap_or_default();
            println!("  hlmt {}: 0x00 {} | 0x10 {} | 0x20 {} | 0x30 {}", hlmt.name(), name(0), name(0x10), name(0x20), name(0x30));
            if let Some(coll) = hlmt.root.tagref(0x10) {
                for reg in coll.root.block(0x20, 0x10).iter() {
                    for perm in reg.block(4, 0x28).iter() {
                        for b in perm.block(4, 0x64).iter() {
                            println!("    coll {}/{} bsp node {} surfaces {} vertices {}", reg.sid(0), perm.sid(0), b.i16(0), b.at(4).block(0x3C, 12).count, b.at(4).block(0x54, 16).count);
                        }
                    }
                }
            }
        }
    }
}
