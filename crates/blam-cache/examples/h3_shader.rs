//! Print an MCC Halo 3 map's shaders by parameter name:
//! `cargo run -p blam-cache --release --example h3_shader -- <map> [count] [name filter] [--json]`.
//!
//! Lists `count` render method tags spread across the map (all with a count
//! of 0), then a census: tags per group, how many read, and how often each
//! option and texture name occurs.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::bitmap::{self, Shader};
use blam_cache::h3::Cache;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let as_json = args.iter().any(|a| a == "--json");
    let include_prt3 = args.iter().any(|a| a == "--prt3");
    let dump_effe = args.iter().any(|a| a == "--effe");
    let args: Vec<&String> = args.iter().filter(|a| *a != "--json" && *a != "--prt3" && *a != "--effe").collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_shader <map> [count] [name filter] [--json] [--prt3] [--effe]");
        std::process::exit(2);
    };
    let count: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let filter = args.get(2).map(|s| s.as_str()).unwrap_or("");
    let cache = Cache::open(Path::new(path), None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    if dump_effe {
        for t in &cache.map.tags {
            if t.group != blam_cache::h3::Group::new(b"effe") || t.offset.is_none() {
                continue;
            }
            let Some(tag) = cache.tag(t.datum) else { continue };
            if !tag.name().contains(filter) {
                continue;
            }
            println!("effe {}", tag.name());
            for (ei, ev) in tag.root.block(0x2C, 0x44).iter().enumerate() {
                for (si, sys) in ev.block(0x38, 0x5C).iter().enumerate() {
                    let pname = sys.tagref(0x04).map(|p| p.name().to_string()).unwrap_or_default();
                    let pmov = sys.tagref(0x34).map(|p| p.name().to_string());
                    println!("  ev[{ei}] sys[{si}] prt3={pname} pmov={pmov:?} flags=0x{:x}", sys.u32(0x18));
                    for (mi, em) in sys.block(0x4C, 0x2F0).iter().enumerate() {
                        let shape = em.u16(0x08);
                        let off0 = em.vec3(0x18 + 0x20);
                        let off1 = em.vec3(0x18 + 0x2C);
                        let dir0 = em.vec3(0x50 + 0x20);
                        let acc0 = em.vec3(0x188 + 0x20);
                        let acc1 = em.vec3(0x188 + 0x2C);
                        let acc_fl = em.u8(0x188 + 0x1C);
                        let acc_in = (em.u8(0x188), em.u8(0x189), em.data(0x188 + 4).first().copied());
                        let acc_c = em.f32(0x188 + 0x18);
                        let vel_c = em.f32(0x1C0 + 0x18);
                        let rate_c = em.f32(0x128 + 0x18);
                        let life_c = em.f32(0x148 + 0x18);
                        println!("    em[{mi}] shape={shape} off={off0:?}..{off1:?} dir={dir0:?} acc={acc0:?}..{acc1:?} (fl=0x{acc_fl:x} in={acc_in:?} c={acc_c}) vel_c={vel_c} rate_c={rate_c} life_c={life_c}");
                    }
                }
            }
        }
        return;
    }
    let mut read: Vec<Shader> = Vec::new();
    let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for t in &cache.map.tags {
        if t.offset.is_none() {
            continue;
        }
        if include_prt3 && t.group == blam_cache::h3::Group::new(b"prt3") {
            let g = groups.entry("prt3".to_string()).or_default();
            g.0 += 1;
            if let Some(s) = cache.tag(t.datum).and_then(|tag| bitmap::render_method(tag.root.at(0x3C), "prt3", tag.name())) {
                g.1 += 1;
                read.push(s);
            }
            continue;
        }
        if !bitmap::is_render_method(t.group) {
            continue;
        }
        let g = groups.entry(t.group.name()).or_default();
        g.0 += 1;
        if let Some(s) = cache.tag(t.datum).and_then(|tag| bitmap::shader(&cache, &tag)) {
            g.1 += 1;
            read.push(s);
        }
    }
    let shown: Vec<&Shader> = read.iter().filter(|s| s.name.contains(filter)).collect();
    let step = if count == 0 { 1 } else { (shown.len() / count).max(1) };
    for s in shown.iter().step_by(step).take(if count == 0 { usize::MAX } else { count }) {
        if as_json {
            println!("{}", serde_json::to_string_pretty(&s.to_json()).unwrap());
            continue;
        }
        println!("{} {}", s.group, s.name);
        println!("  definition {}  template {}  materials {:?}", s.definition, s.template, s.materials);
        let options: Vec<String> = s.options.iter().map(|(c, o)| format!("{c}={o}")).collect();
        println!("  options  {}", options.join(", "));
        for t in &s.textures {
            println!("  texture  {:<22} {} [{}]  scale {:?} offset {:?}", t.name, t.bitmap, t.image, t.scale, t.offset);
        }
        for (n, v) in s.constants.iter().filter(|(n, _)| s.texture(n).is_none()) {
            println!("  constant {n:<34} {v:?}");
        }
    }
    println!("{}:", cache.map.name);
    for (g, (all, ok)) in &groups {
        println!("  {g}: {ok} of {all} read");
    }
    let mut textures: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut options: BTreeMap<String, usize> = BTreeMap::new();
    for s in &read {
        for t in &s.textures {
            let e = textures.entry(&t.name).or_default();
            e.0 += 1;
            e.1 += usize::from(t.bitmap.is_empty());
        }
        for (c, o) in &s.options {
            *options.entry(format!("{} {c}={o}", s.group)).or_default() += 1;
        }
    }
    println!("texture parameters (uses, of which with no bitmap in the map):");
    for (n, (uses, missing)) in &textures {
        println!("  {n:<34} {uses:>5} {missing:>5}");
    }
    println!("options:");
    for (o, n) in &options {
        println!("  {o:<60} {n:>5}");
    }
}
