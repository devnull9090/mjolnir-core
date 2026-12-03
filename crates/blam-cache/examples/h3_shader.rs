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
    let args: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_shader <map> [count] [name filter] [--json]");
        std::process::exit(2);
    };
    let count: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let filter = args.get(2).map(|s| s.as_str()).unwrap_or("");
    let cache = Cache::open(Path::new(path), None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let mut read: Vec<Shader> = Vec::new();
    let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for t in &cache.map.tags {
        if !bitmap::is_render_method(t.group) || t.offset.is_none() {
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
