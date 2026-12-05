//! For every machine and control of every map given, the animations its
//! graph has and each one's codecs and data sizes:
//! `cargo run -p blam-cache --release --example h3_device_census -- <map>...`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let mut cache = Cache::open(Path::new(&path), None).expect("open");
        let graphs: Vec<(String, String, u32)> = cache
            .map
            .tags
            .iter()
            .filter(|t| (t.group == Group::new(b"mach") || t.group == Group::new(b"ctrl")) && t.offset.is_some())
            .filter_map(|t| {
                let tag = cache.tag(t.datum)?;
                let jmad = tag.root.tagref(0x34)?.root.tagref(0x20)?;
                Some((tag.group().name(), tag.name().to_string(), jmad.datum()))
            })
            .collect();
        for (group, name, g) in graphs {
            let (anims, groups) = {
                let t = cache.tag(g).unwrap();
                let anims: Vec<(String, i16, i16, i16)> =
                    t.root.block(0x50, 0x88).iter().map(|e| (e.sid(0).to_string(), e.i16(0x10), e.i16(0x28), e.i16(0x2A))).collect();
                let groups: Vec<u32> = t.root.block(0xF8, 0x0C).iter().map(|e| e.u32(4)).collect();
                (anims, groups)
            };
            let mut parts = Vec::new();
            for (an, frames, grp, mem) in anims {
                let Some(&handle) = groups.get(grp.max(0) as usize) else { continue };
                let Ok(view) = cache.resource((handle & 0xFFFF) as usize) else { continue };
                let Some(m) = view.root().and_then(|r| r.block(0, 0x30).get(mem.max(0) as usize)) else { continue };
                let d = m.data(0x1C);
                let def = m.i16(0x12).max(0) as usize;
                let sc = if def > 0 { d.first().copied().unwrap_or(255) } else { 255 };
                let ac = d.get(def).copied().unwrap_or(255);
                let counts = d.get(def + 1..def + 4).map(|c| format!("{}/{}/{}", c[0], c[1], c[2])).unwrap_or_default();
                parts.push(format!("{an}[f{frames} static {}:{} anim {ac}:{counts} sflags {} mv {} pill {}]",
                    if sc == 255 { "-".into() } else { sc.to_string() }, def, m.u8(0xC) as i8, m.i16(0xE), m.i16(0x10)));
            }
            println!("{} {group} {name}: {}", cache.map.name, parts.join(" "));
        }
    }
}
