//! Print an MCC Halo 3 map's placed decals and the decal systems they
//! name: `cargo run -p blam-cache --release --example h3_decals -- <map> [count]`.

use std::path::Path;

use blam_cache::h3::{bitmap, Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let show: usize = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    let scnr = cache.first(Group::new(b"scnr")).expect("scenario");
    let decals = scnr.root.block(0x348, 0x24);
    let palette = scnr.root.block(0x354, 0x10);
    println!("{} decals, {} palette entries", decals.count, palette.count);
    for (i, d) in decals.iter().take(show).enumerate() {
        let raw: Vec<String> = d.bytes(0, 0x24).chunks(4).map(|c| format!("{:02x?}", c)).collect();
        println!(
            "decal {i}: palette {} flags {:#06x} q {:?} pos {:?} scale {}  raw {}",
            d.i16(0), d.u16(2), [d.f32(4), d.f32(8), d.f32(12), d.f32(16)], d.vec3(0x14), d.f32(0x20), raw.join(" ")
        );
    }
    for (i, p) in palette.iter().enumerate() {
        let Some(decs) = p.tagref(0) else {
            println!("palette {i}: unset");
            continue;
        };
        let defs = decs.root.block(0x14, 0x74);
        println!(
            "palette {i}: {} ({}) flags {:#x} near {} far {} radius max {} decals {}",
            decs.name(), decs.group().name(), decs.root.u32(0), decs.root.f32(0x0C), decs.root.f32(0x10), decs.root.f32(0x20), defs.count
        );
        for d in defs.iter() {
            let method = d.at(8);
            let def = method.tagref(0).map(|t| t.name().to_string()).unwrap_or_default();
            let sh = bitmap::render_method(method, "decal", decs.name());
            println!(
                "  {} flags {:#x} radius {}..{} aspect {} definition {def} options {:?} textures {:?}",
                d.sid(0), d.u32(4), d.f32(0x48), d.f32(0x4C), d.f32(0x70),
                sh.as_ref().map(|s| s.options.clone()).unwrap_or_default(),
                sh.as_ref().map(|s| s.textures.iter().map(|t| (t.name.clone(), t.bitmap.clone())).collect::<Vec<_>>()).unwrap_or_default()
            );
        }
    }
}
