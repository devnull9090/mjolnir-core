//! Print each map's camera FX (`cfxs`, scenario +0x660) as raw floats, by
//! offset: the exposure block and the parameters after it (each a u16 of
//! flags, then a value and its blending), for comparing maps:
//! `cargo run -p blam-cache --release --example h3_camera_fx -- <map>...`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let cache = Cache::open(Path::new(&path), None).expect("open");
        let Some(cfxs) = cache.first(Group::new(b"scnr")).and_then(|s| s.root.tagref(0x660)) else {
            println!("{}: no camera fx", cache.map.name);
            continue;
        };
        let r = cfxs.root;
        println!("{} {}", cache.map.name, cfxs.name());
        // (offset, floats after the flags): the exposure block (its bounds
        // at 0x10 and 0x14, its target at 0x18), then 16-byte parameters.
        let mut rows = vec![(0x00usize, 7usize), (0x20, 1), (0x28, 1)];
        rows.extend((0x30..0xC0).step_by(0x10).map(|o| (o, 3)));
        rows.extend([(0xC0, 0), (0xC4, 3), (0xD4, 3)]);
        for (at, n) in rows {
            let vals: Vec<String> = (1..=n).map(|k| format!("{:.4}", r.f32(at + 4 * k))).collect();
            println!("  {:#06x} flags {:#06x} {}", at, r.u16(at), vals.join(" "));
        }
    }
}
