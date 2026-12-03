//! Find which tags hold references to a group: every `<group>` reference
//! (fourcc, 8 bytes, datum of such a tag) in the map's tag data, by the tag
//! whose data it falls in:
//! `cargo run -p blam-cache --release --example h3_ref_scan -- <map> <group> [holder group]`.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use blam_cache::h3::{Cache, Group};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let cache = Cache::open(Path::new(&a[1]), None).expect("open");
    let g = a[2].as_bytes();
    let group = Group::new(&[g[0], g[1], g[2], g[3]]);
    let holder = a.get(3).cloned().unwrap_or_default();
    let datums: HashSet<u32> = cache.map.tags.iter().filter(|t| t.group == group).map(|t| t.datum).collect();
    let mut starts: Vec<(usize, &str, String)> =
        cache.map.tags.iter().filter_map(|t| t.offset.map(|o| (o, t.name.as_str(), t.group.name()))).collect();
    starts.sort();
    let data = &cache.map.data;
    let code = group.0.to_le_bytes();
    let mut by: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut at = 0;
    while let Some(p) = data[at..].windows(4).position(|w| w == code) {
        let o = at + p;
        at = o + 1;
        if o + 16 > data.len() {
            break;
        }
        let datum = u32::from_le_bytes(data[o + 12..o + 16].try_into().unwrap());
        if !datums.contains(&datum) {
            continue;
        }
        let i = starts.partition_point(|s| s.0 <= o);
        if i == 0 {
            continue;
        }
        let (start, name, gname) = &starts[i - 1];
        if !holder.is_empty() && gname != &holder {
            continue;
        }
        by.entry(format!("{gname} {name}")).or_default().push(o - start);
    }
    // With a holder group: where each reference sits against that tag's
    // blocks (block field offset, element start, count).
    if let Some(t) = cache.map.tags.iter().find(|t| t.group.name() == holder) {
        if let Some(root) = cache.tag(t.datum).map(|t| t.root) {
            let mut at = 0;
            while let Some(p) = data[at..].windows(4).position(|w| w == code) {
                let o = at + p;
                at = o + 1;
                if o + 16 > data.len() || !datums.contains(&u32::from_le_bytes(data[o + 12..o + 16].try_into().unwrap())) {
                    continue;
                }
                for off in (0..0x800).step_by(4) {
                    let n = root.u32(off) as usize;
                    if n == 0 || n > 100_000 {
                        continue;
                    }
                    let Some(start) = cache.map.offset(root.u32(off + 4)) else { continue };
                    if o >= start && o < start + n * 0x400 {
                        println!("ref at {o:#x}: block +{off:#x} (count {n}) element start {start:#x}, {:#x} in", o - start);
                    }
                }
            }
        }
    }
    for (k, v) in by.iter().take(60) {
        println!("{k}: {} at {:x?}", v.len(), &v[..v.len().min(8)]);
    }
    println!("{} holders", by.len());
}
