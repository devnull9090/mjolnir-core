//! Print the physics models of an MCC Halo 3 map that have phantom types:
//! `cargo run -p blam-cache --release --example h3_phantoms -- <map>`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let path = std::env::args().nth(1).expect("map");
    let cache = Cache::open(Path::new(&path), None).expect("open");
    for e in cache.map.tags.iter().filter(|t| t.group == Group::new(b"phmo")) {
        let Some(t) = cache.tag(e.datum) else { continue };
        let r = t.root;
        let types = r.block(0x34, 0x68);
        if types.count == 0 {
            continue;
        }
        println!("{} types {}", t.name(), types.count);
        for ty in types.iter() {
            println!(
                "  type flags {:#x} marker {:?} align {:?} lin exp {} dead {} radial {} {} centripetal {} {} axial {} {}",
                ty.u32(0), ty.sid(0x08), ty.sid(0x0C), ty.f32(0x18), ty.f32(0x1C), ty.f32(0x20), ty.f32(0x24),
                ty.f32(0x28), ty.f32(0x2C), ty.f32(0x30), ty.f32(0x34)
            );
            let f: Vec<String> = (0x38..0x68).step_by(4).map(|k| format!("{k:x}:{}", ty.f32(k))).collect();
            println!("    tail {}", f.join(" "));
        }
        let mats = r.block(0x64, 0x10);
        for m in r.block(0x64, 1).iter().take(0) { let _ = m; }
        if let Some(first) = r.block(0x64, 1).get(0) {
            let n = r.u32(0x64) as usize;
            let raw: Vec<String> = first.bytes(0, n * 0x10).chunks(4).map(|c| format!("{:02x?}", c)).collect();
            println!("  materials x{n} (raw, 16 each guess): {}", raw.join(" "));
        }
        let _ = mats;
        for b in r.block(0x94, 0xE0).iter() {
            let f: Vec<String> = (0..0xE0 / 4).map(|k| format!("{:x}:{}", k * 4, b.f32(k * 4))).collect();
            println!("  box {:?} mat {} | {}", b.sid(0), b.i16(4), f.join(" "));
        }
        for b in r.block(0x88, 0x70).iter() {
            let f: Vec<String> = (0..0x70 / 4).map(|k| format!("{:x}:{}", k * 4, b.f32(k * 4))).collect();
            println!("  capsule {:?} mat {} | {}", b.sid(0), b.i16(4), f.join(" "));
        }
        for p in r.block(0x18C, 0x58).iter().take(0) {
            let f: Vec<String> = (0..0x58 / 4).map(|k| format!("{:x}:{:#x}", k * 4, p.u32(k * 4))).collect();
            println!("  phantom shape | {}", f.join(" "));
        }
        for off in (0x58..0x1A0).step_by(4) {
            let c = r.u32(off);
            if c > 0 && c < 10000 && r.u32(off + 4) != 0 {
                print!(" [{off:#x}]={c}");
            }
        }
        println!();
    }
}
