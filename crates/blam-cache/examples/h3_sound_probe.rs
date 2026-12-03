//! Probe an MCC Halo 3 map's sound placements: the scenario's sound
//! scenery, the BSP's background sounds and the sound gestalt's blocks:
//! `cargo run -p blam-cache --release --example h3_sound_probe -- <map> [scenery size]`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn hex(b: &[u8]) -> String {
    b.chunks(4).map(|c| c.iter().map(|x| format!("{x:02x}")).collect::<String>()).collect::<Vec<_>>().join(" ")
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let size: usize = a.get(2).and_then(|s| usize::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0x70);
    if let Some(f) = a.get(3) {
        for t in cache.map.tags.iter().filter(|t| matches!(t.group.name().as_str(), "lsnd" | "snd!" | "ssce" | "sbnk") && t.name.contains(f.as_str())) {
            println!("{} {} {:08x}", t.group.name(), t.name, t.datum);
        }
    }
    let scnr = cache.first(Group::new(b"scnr")).expect("scenario");
    let r = scnr.root;
    for (name, off) in [("machines", 0x138), ("terminals", 0x150), ("controls", 0x168), ("sound scenery", 0x180), ("giants", 0x198), ("effect scenery", 0x1B0)] {
        println!("{name} +{off:#x}: {} / palette {}", r.u32(off), r.u32(off + 12));
    }
    let palette = r.block(if size > 0x100 { 0x18C } else { 0x1BC }, 0x10);
    for (i, p) in palette.iter().enumerate() {
        let Some(t) = p.tagref(0) else { continue };
        println!("palette {i}: {} ({})", t.name(), t.group().name());
        for (k, at) in t.root.block(0xBC, 0x20).iter().enumerate() {
            println!("   attachment {k}: {:?} marker '{}' scale '{}'", at.tagref(0).map(|x| format!("{} {}", x.group().name(), x.name())), at.sid(0x10), at.sid(0x18));
        }
    }
    for sz in (0x40..0x100).step_by(4) {
        let b = r.block(0x180, sz);
        let ok = b.iter().filter(|e| (0..16).contains(&e.i16(0)) && e.vec3(8).iter().all(|v| v.is_finite() && v.abs() < 500.0) && e.vec3(8) != [0.0; 3]).count();
        if b.count > 0 && ok == b.count {
            println!("sound scenery size {sz:#x}: all {ok} sane");
        }
    }
    let ss = r.block(if size > 0x100 { 0x180 } else { 0x1B0 }, size & 0xFF);
    for (i, s) in ss.iter().enumerate().take(6) {
        println!("ssce {i}: palette {} pos {:?} rot {:?}\n   {}", s.i16(0), s.vec3(8), s.vec3(0x14), hex(s.bytes(0, size)));
    }
    if let Some(sbsp) = cache.first(Group::new(b"sbsp")) {
        let s = sbsp.root;
        for off in (0..0x400).step_by(4) {
            let n = s.u32(off);
            if n == 0 || n > 64 {
                continue;
            }
            for size in [0x64usize, 0x6C, 0x70, 0x74, 0x78, 0x80] {
                let b = s.block(off, size);
                let hits = b.iter().filter(|e| e.tagref(0x20).is_some_and(|t| t.group().name() == "lsnd")).count();
                if hits > 0 {
                    println!("sbsp +{off:#x} size {size:#x}: {} of {} name lsnd at 0x20", hits, b.count);
                }
            }
        }
        let pal = s.block(0x124, 0x74);
        for (i, p) in pal.iter().enumerate() {
            println!("bg {i}: {:?} inside {:?} cutoff {}", p.tagref(0x20).map(|t| t.name().to_string()), p.tagref(0x30).map(|t| t.name().to_string()), p.f32(0x54));
        }
        for (i, p) in s.block(0x118, 0x54).iter().enumerate() {
            println!("bg54 {i}: {}  sid '{}' ref {:?}", hex(p.bytes(0, 0x54)), p.sid(0), p.tagref(0x1C).map(|t| t.name().to_string()));
        }
        for (i, c) in s.block(0xC4, 0x118).iter().enumerate() {
            let v: Vec<i16> = (0x1C..0x34).step_by(2).map(|o| c.i16(o)).collect();
            println!("cluster {i}: {v:?}");
        }
        for off in [0xF4usize, 0x100, 0x10C, 0x118, 0x124, 0x130] { println!("sbsp count +{off:#x}: {}", s.u32(off)); }
        let mut idx = std::collections::BTreeMap::new();
        for c in s.block(0xC4, 0x118).iter() {
            *idx.entry((c.i16(0x20), c.i16(0x22))).or_insert(0) += 1;
        }
        println!("clusters by (background, environment): {idx:?}");
    }
    if let Some(g) = cache.first(Group::new(b"ugh!")) {
        for off in (0..0xC0).step_by(12) {
            println!("ugh! +{off:#x}: count {}", g.root.u32(off));
        }
    }
}
