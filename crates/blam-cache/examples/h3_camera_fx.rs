//! Print each map's camera FX settings (`cfxs`, scenario +0x660): the
//! exposure, bloom and colour fields as floats, one line per field:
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
        for (name, at, n) in [
            ("exposure (flags) value max_change interp min max target history", 0x00, 8),
            ("sensitivity", 0x20, 2),
            ("white_point", 0x28, 2),
            ("bloom_intensity", 0x30, 4),
            ("bloom_threshold", 0x40, 4),
            ("bloom_brightness", 0x50, 4),
            ("color_balance", 0x60, 4),
            ("color_contrast", 0x70, 4),
            ("color_saturation", 0x80, 4),
            ("p144", 0x90, 4),
            ("p160", 0xA0, 4),
            ("p176", 0xB0, 4),
            ("p192 (word)", 0xC0, 1),
            ("exposure_offset", 0xC4, 4),
            ("exposure_scale", 0xD4, 4),
        ] {
            let flags = r.u16(at);
            let vals: Vec<String> = (1..n).map(|k| format!("{:.4}", r.f32(at + 4 * k))).collect();
            println!("  {:<62} flags {:#06x} {}", name, flags, vals.join(" "));
        }
    }
}
