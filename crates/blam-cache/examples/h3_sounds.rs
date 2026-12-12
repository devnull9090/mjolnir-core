//! Check an MCC Halo 3 map's sounds against the FMOD banks: every `snd!`'s
//! permutations found by id, with the source paths they name:
//! `cargo run -p blam-cache --release --example h3_sounds -- <map> [filter]`.

use std::path::Path;

use blam_cache::h3::sound::Sounds;
use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let filter = a.get(2).cloned().unwrap_or_default();
    let tmp = std::env::temp_dir().join("h3_sounds_check");
    let sounds = Sounds::new(&cache, &tmp);
    for n in &sounds.notes {
        println!("note: {n}");
    }
    let (mut total, mut found, mut mismatched) = (0, 0, 0);
    let mut shown = 0;
    for t in cache.map.tags.iter().filter(|t| t.group == Group::new(b"snd!")) {
        let Some(tag) = cache.tag(t.datum) else { continue };
        total += 1;
        let perms = sounds.permutations(&tag);
        if perms.is_empty() {
            continue;
        }
        found += 1;
        // The bank's source path should sit under the tag's own path.
        let tag_dir = t.name.to_lowercase();
        let ok = perms.iter().all(|p| p.2.to_lowercase().replace("data\\", "").starts_with(&tag_dir));
        if !ok {
            mismatched += 1;
        }
        if (!filter.is_empty() && t.name.contains(&filter) && shown < 20) || (!ok && mismatched <= 5) {
            shown += 1;
            println!("{} {}: {:?}", if ok { "ok" } else { "MISMATCH" }, t.name, perms.iter().map(|p| (p.0, p.1, p.2.as_str())).collect::<Vec<_>>());
        }
    }
    println!("{total} snd!, {found} with bank entries, {mismatched} whose sources lie elsewhere");
    // The playback parameters' raw elements, to check their stride.
    if let Some(g) = cache.first(Group::new(b"ugh!")) {
        let size: usize = std::env::var("PB").ok().and_then(|s| s.parse().ok()).unwrap_or(0x44);
        for (i, p) in g.root.block(0x10, size).iter().enumerate().take(8) {
            let f: Vec<String> = (0..size / 4).map(|k| format!("{:.3}", p.f32(4 * k))).collect();
            println!("playback {i}: flags {:#x} {}", p.u32(0), f.join(" "));
        }
        if let Some(c) = cache.first(Group::new(b"sncl")) {
            let size: usize = std::env::var("CL").ok().and_then(|s| s.parse().ok()).unwrap_or(0x98);
            for (i, e) in c.root.block(0, size).iter().enumerate() {
                println!("class {i}: max/tag {} gain {:.1} distance offset {:.1} silence {:.1} attack {:.1} min {:.1} max {:.1} scale {:.1}..{:.1}",
                    e.i16(0), e.f32(0x10), e.f32(0x30), e.f32(0x34), e.f32(0x38), e.f32(0x3C), e.f32(0x40), e.f32(0x44), e.f32(0x48));
            }
        }
        for t in cache.map.tags.iter().filter(|t| t.group == Group::new(b"snd!") && t.name.contains(&filter)).take(10) {
            let r = cache.tag(t.datum).unwrap().root;
            println!("{}: playback {} scale {} class {} codec {}", t.name, r.i16(0x0C), r.i16(0x0E), r.u8(2) as i8, r.i16(4));
        }
    }
}
