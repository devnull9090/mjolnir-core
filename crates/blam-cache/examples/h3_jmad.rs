//! Print an MCC Halo 3 map's machine animation graphs: nodes, animations,
//! resource members and the codec bytes of each device animation:
//! `cargo run -p blam-cache --release --example h3_jmad -- <map> [name filter]`.

use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let filter = a.get(2).cloned().unwrap_or_default();
    let mut cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let graphs: Vec<u32> = cache.map.tags.iter().filter(|t| t.group == Group::new(b"jmad") && t.offset.is_some() && t.name.contains(&filter)).map(|t| t.datum).collect();
    for g in graphs {
        let (name, nodes, anims, groups) = {
            let t = cache.tag(g).unwrap();
            let r = t.root;
            let nodes: Vec<String> = r.block(0x14, 0x20).iter().map(|n| format!("{}(p{} c{} s{})", n.sid(0), n.i16(4), n.i16(6), n.i16(8))).collect();
            let anims: Vec<(String, i16, u8, i16, i16, u8)> = r.block(0x50, 0x88).iter().map(|e| (e.sid(0).to_string(), e.i16(0x10), e.u8(0x0F), e.i16(0x28), e.i16(0x2A), e.u8(0x12))).collect();
            let groups: Vec<(u32, u32)> = r.block(0xF8, 0x0C).iter().map(|e| (e.u32(0), e.u32(4))).collect();
            (t.name().to_string(), nodes, anims, groups)
        };
        println!("{name}: nodes {} [{}] groups {:?}", nodes.len(), nodes.join(", "), groups);
        for (an, frames, nc, grp, mem, ty) in anims {
            println!("  anim {an} frames {frames} nodes {nc} type {ty} group {grp} member {mem}");
            let Some(&(_, handle)) = groups.get(grp.max(0) as usize) else { continue };
            let Ok(view) = cache.resource((handle & 0xFFFF) as usize) else { println!("    resource unreadable"); continue };
            let Some(root) = view.root() else { continue };
            let Some(m) = root.block(0, 0x30).get(mem.max(0) as usize) else { println!("    no member"); continue };
            let d = m.data(0x1C);
            println!("    member frames {} nodes {} movement {} sizes: static flags {} animated flags {} movement {} pill {} default {} uncompressed {} compressed {} data {}",
                m.i16(8), m.u8(0xA), m.u8(0xB) as i8, m.u8(0xC) as i8, m.u8(0xD) as i8, m.i16(0xE), m.i16(0x10), m.i16(0x12), m.u32(0x14), m.u32(0x18), d.len());
            let def = m.i16(0x12).max(0) as usize;
            if !d.is_empty() {
                println!("    static codec {:02x?}", &d[..d.len().min(16)]);
                if def < d.len() {
                    println!("    animated codec {:02x?}", &d[def..d.len().min(def + 0x40)]);
                }
                println!("    tail {:02x?}", &d[d.len().saturating_sub(32)..]);
            }
        }
    }
}
