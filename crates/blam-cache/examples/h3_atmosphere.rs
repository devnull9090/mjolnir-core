//! Print an MCC Halo 3 map's atmosphere (`skya`) settings:
//! `cargo run -p blam-cache --release --example h3_atmosphere -- <map>...`.

use std::path::Path;

use blam_cache::h3::{scenario, Cache};

fn main() {
    for path in std::env::args().skip(1) {
        let cache = Cache::open(Path::new(&path), None).expect("open");
        let Some(skya) = scenario::atmosphere(&cache) else {
            println!("{path}: no atmosphere");
            continue;
        };
        let r = skya.root;
        println!(
            "{}: {} flags {:#x} falloff {} start {} exp {}",
            cache.map.name, skya.name(), r.u16(0), r.f32(0x20), r.f32(0x24), r.f32(0x28)
        );
        for (i, s) in r.block(0x34, 0xA4).iter().enumerate() {
            println!(
                "  [{i}] {} flags {:#x} pitch {:.1} yaw {:.1} color {:?} intensity {} sea {} rayleigh h {} mie h {} ray x{} mie x{} phase {} desat {} bias {} max thick {} sheet {} weight {}",
                s.sid(4), s.u16(0), s.f32(8), s.f32(0x0C), s.vec3(0x10), s.f32(0x1C), s.f32(0x20), s.f32(0x24), s.f32(0x28),
                s.f32(0x2C), s.f32(0x30), s.f32(0x34), s.f32(0x38), s.f32(0x3C), s.f32(0x40), s.f32(0x74), s.f32(0x9C)
            );
            println!("      raw 0x34..0x80 {:?}", (0x34..0x80).step_by(4).map(|o| s.f32(o)).collect::<Vec<_>>());
            println!("      beta_m {:?} beta_p {:?} wind {:?} weather {:?}", s.vec3(0x44), s.vec3(0x50), s.vec3(0x80), s.tagref(0x8C).map(|t| t.name().to_string())
            );
        }
    }
}
