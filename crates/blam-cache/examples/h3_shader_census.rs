//! Census of the render methods a folder of MCC Halo 3 maps uses:
//! `cargo run -p blam-cache --release --example h3_shader_census -- <maps folder> [group]`.
//!
//! For each render method group: how many distinct tags, on how many maps;
//! each category's options with their counts; the texture parameter names;
//! the compiled blend modes; and the animated parameters by what they drive.
//! With a group, the tags of that group are listed with their options.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use blam_cache::h3::bitmap;
use blam_cache::h3::Cache;

#[derive(Default)]
struct Group {
    tags: BTreeSet<String>,
    maps: BTreeSet<String>,
    options: BTreeMap<(String, String), usize>,
    textures: BTreeMap<String, usize>,
    constants: BTreeMap<String, usize>,
    blend: BTreeMap<u32, usize>,
    animations: BTreeMap<String, usize>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(dir) = args.first() else {
        eprintln!("usage: h3_shader_census <maps folder> [group]");
        std::process::exit(2);
    };
    let only = args.get(1);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    let mut maps: Vec<_> = std::fs::read_dir(dir).expect("maps folder").flatten().map(|e| e.path()).collect();
    maps.sort();
    for path in maps {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        if path.extension().and_then(|e| e.to_str()) != Some("map") || name == "shared" || name == "campaign" {
            continue;
        }
        let Ok(mut cache) = Cache::open(Path::new(&path), None) else { continue };
        // Bitmaps whose texels H3_DUMP prints once the tags are walked.
        let mut probe: Vec<(String, u32)> = Vec::new();
        for t in &cache.map.tags {
            if !bitmap::is_render_method(t.group) || t.offset.is_none() {
                continue;
            }
            let Some(sh) = cache.tag(t.datum).and_then(|tag| bitmap::shader(&cache, &tag)) else { continue };
            let g = groups.entry(sh.group.clone()).or_default();
            g.maps.insert(name.clone());
            if !g.tags.insert(sh.name.clone()) {
                continue;
            }
            for (c, o) in &sh.options {
                *g.options.entry((c.clone(), o.clone())).or_default() += 1;
            }
            let texture_names: BTreeSet<&str> = sh.textures.iter().map(|t| t.name.as_str()).collect();
            for (c, _) in sh.constants.iter().filter(|(c, _)| !texture_names.contains(c.as_str())) {
                *g.constants.entry(c.clone()).or_default() += 1;
            }
            for tx in &sh.textures {
                *g.textures.entry(tx.name.clone()).or_default() += 1;
            }
            *g.blend.entry(sh.blend_mode).or_default() += 1;
            // The alpha test option against the compiled flag (bit 1), by
            // blend mode.
            if let Some(o) = sh.option("alpha_test") {
                let key = format!("alpha_test {o}, flag bit 1 {}, blend {}", (sh.flags >> 1) & 1, sh.blend_mode);
                *g.animations.entry(key).or_default() += 1;
            }
            // Where an alpha-tested shader cuts: its base map's alpha, or a
            // map of its own.
            if let Some(cut) = sh.texture("alpha_test_map").filter(|_| sh.flags & 2 != 0) {
                let same = sh.texture("base_map").is_some_and(|b| b.bitmap == cut.bitmap && b.scale == cut.scale);
                let key = if same { "alpha test on the base map" } else if cut.bitmap.contains("default_bitmaps") { "alpha test on a default map" } else { "alpha test on its own map" };
                *g.animations.entry(key.to_string()).or_default() += 1;
            }
            for a in &sh.animations {
                let f = a.function.first().copied().unwrap_or(255);
                let wave = if f == 3 { a.function.get(0x20).copied().unwrap_or(255) as i32 } else { -1 };
                *g.animations.entry(format!("{} kind {} fn {f} wave {wave}{}", a.constant, a.kind, if a.driven { " driven" } else { "" })).or_default() += 1;
            }
            // H3_DUMP=<text>: the textures, constants and each animated
            // parameter's function bytes of the tags whose path contains
            // the text.
            if let Ok(want) = std::env::var("H3_DUMP") {
                if sh.name.contains(&want) {
                    for t in &sh.textures {
                        println!("{} {} = {} [{}] {:?} {:?}", sh.name, t.name, t.bitmap, t.image, t.scale, t.offset);
                        if let Some(d) = t.bitmap_datum {
                            probe.push((format!("{} {}", sh.name, t.name), d));
                        }
                    }
                    for (c, v) in &sh.constants {
                        println!("{} {c} = {v:?}", sh.name);
                    }
                    for a in &sh.animations {
                        let hex: Vec<String> = a.function.iter().map(|b| format!("{b:02x}")).collect();
                        println!("{} {} kind {} period {} driven {}: {}", sh.name, a.constant, a.kind, a.period, a.driven, hex.join(""));
                    }
                }
            }
            if only == Some(&sh.group) {
                let opts: Vec<String> = sh.options.iter().filter(|(_, o)| o != "off" && o != "none").map(|(c, o)| format!("{c}={o}")).collect();
                listed.insert(sh.name.clone(), format!("[{name}] blend {} {}", sh.blend_mode, opts.join(" ")));
            }
        }
        // Each dumped texture's channel means and alpha range.
        for (label, d) in probe {
            match bitmap::decode(&mut cache, d, 0) {
                Ok(b) => {
                    let img = &b.layers[0];
                    let n = (img.rgba.len() / 4).max(1) as f64;
                    let mean: Vec<String> = (0..4).map(|k| format!("{:.0}", img.rgba.iter().skip(k).step_by(4).map(|&v| v as f64).sum::<f64>() / n)).collect();
                    let (lo, hi) = img.rgba.iter().skip(3).step_by(4).fold((255u8, 0u8), |(l, h), &a| (l.min(a), h.max(a)));
                    println!("{label} texels {}x{} {} mean rgba {} alpha {lo}-{hi}", img.width, img.height, bitmap::dxgi_name(b.dxgi), mean.join(" "));
                }
                Err(e) => println!("{label} texels: {e}"),
            }
        }
    }
    for (name, g) in &groups {
        println!("{name}: {} tags on {} maps", g.tags.len(), g.maps.len());
        let mut by_cat: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for ((c, o), n) in &g.options {
            by_cat.entry(c).or_default().push(format!("{o} {n}"));
        }
        for (c, os) in by_cat {
            println!("  {c}: {}", os.join(", "));
        }
        let tx: Vec<String> = g.textures.iter().map(|(t, n)| format!("{t} {n}")).collect();
        println!("  textures: {}", tx.join(", "));
        let cs: Vec<String> = g.constants.iter().map(|(t, n)| format!("{t} {n}")).collect();
        println!("  constants: {}", cs.join(", "));
        let bl: Vec<String> = g.blend.iter().map(|(b, n)| format!("{b}:{n}")).collect();
        println!("  compiled blend modes: {}", bl.join(", "));
        for (a, n) in &g.animations {
            println!("  animated {a}: {n}");
        }
    }
    for (n, l) in &listed {
        println!("{n} {l}");
    }
}
