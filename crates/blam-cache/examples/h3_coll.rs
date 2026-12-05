//! Print an MCC Halo 3 map's collision models (`coll`) whose name holds a
//! filter: `cargo run -p blam-cache --release --example h3_coll -- <map> [filter]`.
//! Lists every 12-byte block header in the root and the first region's
//! permutations and BSPs.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cache = Cache::open(Path::new(&args[0]), None).expect("open");
    let filter = args.get(1).cloned().unwrap_or_default();
    for e in cache.map.tags.iter().filter(|t| t.group == Group::new(b"coll")) {
        let Some(t) = cache.tag(e.datum) else { continue };
        if !t.name().contains(&filter) {
            continue;
        }
        println!("{}", t.name());
        let r = t.root;
        for off in (0..0x80).step_by(4) {
            let n = r.u32(off);
            if n > 0 && n < 5000 && r.u32(off + 4) != 0 {
                println!("  +{off:#x} count {n} ptr {:#x}", r.u32(off + 4));
            }
        }
        let dump = |label: &str, s: blam_cache::h3::Struct<'_>, len: usize| {
            let w: Vec<String> = (0..len / 4).map(|k| format!("{:x}:{:08x}", k * 4, s.u32(k * 4))).collect();
            println!("  {label}: {}", w.join(" "));
        };
        if let Some(region) = r.block(0x20, 0x10).get(0) {
            dump("region", region, 0x10);
            if let Some(perm) = region.block(0x04, 0x28).get(0) {
                dump("perm", perm, 0x40);
                if let Some(bsp) = perm.block(0x04, 0x64).get(0) {
                    dump("bsp", bsp, 0x64);
                }
            }
        }
        if let Some(node) = r.block(0x38, 0x0C).get(0) {
            dump("node", node, 0x0C);
        }
    }
}
