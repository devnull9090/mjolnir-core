//! Dump the floats around a render model's sky probe: `cargo run -p
//! blam-cache --release --example h3_sky_probe -- <map> <mode name filter>`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let mut args = std::env::args().skip(1);
    let cache = Cache::open(Path::new(&args.next().expect("map")), None).expect("open");
    let filter = args.next().unwrap_or_else(|| "sky".into());
    if let Some(a) = blam_cache::h3::scenario::atmosphere(&cache) {
        for (i, s) in a.root.block(0x34, 0xA4).iter().enumerate() {
            println!("skya setting {i}: flags {:#x} sea {} hR {} hM {} g {} bias {} max distance {} betaR {:?} betaM {:?}",
                s.u16(0), s.f32(0x20), s.f32(0x24), s.f32(0x28), s.f32(0x34), s.f32(0x3C), s.f32(0x40), s.vec3(0x44), s.vec3(0x50));
        }
    }
    for e in cache.map.tags.iter().filter(|t| t.group == Group::new(b"mode")) {
        let Some(t) = cache.tag(e.datum) else { continue };
        if !t.name().contains(&filter) {
            continue;
        }
        println!("{}", t.name());
        let r = t.root;
        for off in (0xD0..0x1C0).step_by(4) {
            print!("{:>10.4}{}", r.f32(off), if (off - 0xD0) % 32 == 28 { format!("   <- +{:#x}\n", off - 28) } else { String::new() });
        }
        let lights = r.block(0xE8, 0x1C);
        println!("lights block +0xE8: {} entries", lights.count);
        if std::env::var("JSON").is_ok() {
            let sh: Vec<Vec<f32>> = (0..3).map(|c| (0..16).map(|k| r.f32(0xF4 + c * 0x40 + k * 4)).collect()).collect();
            let ls: Vec<Vec<f32>> = lights.iter().map(|l| { let mut v = l.vec3(0).to_vec(); v.extend(l.vec3(0x0C)); v.push(l.f32(0x18)); v }).collect();
            println!("JSON {}", serde_json::json!({"sh": sh, "lights": ls}));
            continue;
        }
        for l in lights.iter() {
            println!("  dir {:?} colour {:?} intensity {}", l.vec3(0), l.vec3(0x0C), l.f32(0x18));
        }
    }
}
