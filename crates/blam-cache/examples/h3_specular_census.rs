//! The specular a map's opaque shaders (`rmsh`) ask for:
//! `cargo run -p blam-cache --release --example h3_specular_census -- <map> [name part]`.
//!
//! Counts shaders by (material model, specular mask, environment mapping),
//! and with a name part lists the matching shaders with their specular
//! constants.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::{bitmap, Cache};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_specular_census <map> [name part]");
        std::process::exit(2);
    };
    let part = args.get(1);
    let cache = Cache::open(Path::new(path), None).expect("opening the map");
    let mut counts: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for t in &cache.map.tags {
        if !bitmap::is_render_method(t.group) || t.offset.is_none() {
            continue;
        }
        let Some(sh) = cache.tag(t.datum).and_then(|tag| bitmap::shader(&cache, &tag)) else { continue };
        if sh.group != "rmsh" || sh.blend_mode != 0 {
            continue;
        }
        let o = |c: &str| sh.option(c).unwrap_or("-").to_string();
        *counts.entry((o("material_model"), o("specular_mask"), o("environment_mapping"))).or_default() += 1;
        if part.is_some_and(|p| sh.name.contains(p.as_str())) {
            let c = |n: &str| sh.constant(n).map(|v| format!("{:.3?}", v)).unwrap_or("-".into());
            println!(
                "{}: {} / {} / {}\n  specular_coefficient {} roughness {} analytical {} area {} env {} specular_tint {} fresnel_color {} env_tint {}",
                sh.name,
                o("material_model"),
                o("specular_mask"),
                o("environment_mapping"),
                c("specular_coefficient"),
                c("roughness"),
                c("analytical_specular_contribution"),
                c("area_specular_contribution"),
                c("environment_map_specular_contribution"),
                c("specular_tint"),
                c("fresnel_color"),
                c("env_tint_color"),
            );
        }
    }
    for ((model, mask, env), n) in counts {
        println!("{n:4}  {model} / {mask} / {env}");
    }
}
