//! Print an MCC Halo 3 scenario's placements as the conversion pipeline's
//! `placement.json`:
//! `cargo run -p blam-cache --example h3_placements -- <map> [--json]`.
//!
//! Without `--json` it prints the counts per kind, the structure BSPs, and a
//! line per player start, netgame flag, vehicle and pickup.

use std::path::Path;

use blam_cache::h3::{scenario, Cache};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_placements <map> [--json]");
        std::process::exit(2);
    };
    let cache = match Cache::open(Path::new(path), None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let v = match scenario::placements(&cache) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if args.iter().any(|a| a == "--json") {
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }
    println!("{}", cache.map.scenario);
    for (sbsp, lbsp) in scenario::structure_bsps(&cache) {
        println!("  bsp {} (lightmap {})", sbsp.name(), lbsp.map_or("none", |l| l.name()));
    }
    println!("  counts {}", v["counts"]);
    for n in v["notes"].as_array().into_iter().flatten() {
        println!("  note: {}", n.as_str().unwrap_or(""));
    }
    let short = |s: &serde_json::Value| s.as_str().unwrap_or("").rsplit('\\').next().unwrap_or("").to_string();
    let games = |s: &serde_json::Value| -> String {
        s.as_array().into_iter().flatten().filter_map(|g| g.as_str()).filter(|g| *g != "None").collect::<Vec<_>>().join("+")
    };
    for s in v["player_starts"].as_array().into_iter().flatten() {
        println!(
            "  start team {} (h3 {}) {} {} {} at {}",
            s["team"], s["h3_team"], s["spawn_types"][0].as_str().unwrap_or(""), games(&s["game_types"]), s["symmetry"].as_str().unwrap_or(""), s["pos"]
        );
    }
    for f in v["netgame_flags"].as_array().into_iter().flatten() {
        println!(
            "  flag {} team {} id {} {} {} at {} ({})",
            f["type"].as_str().unwrap_or(""), f["team"], f["identifier"], games(&f["game_types"]), f["symmetry"].as_str().unwrap_or(""), f["pos"], short(&f["asset"])
        );
    }
    for e in v["entries"].as_array().into_iter().flatten() {
        let kind = e["kind"].as_str().unwrap_or("");
        if kind == "scenery" {
            continue;
        }
        println!(
            "  {kind} {} team {} every {} s at {} model {}",
            e["asset"].as_str().unwrap_or(""), e["team"], e["spawn_time"], e["pos"], short(&e["render_model"])
        );
    }
    let props = v["entries"].as_array().into_iter().flatten().filter(|e| e["kind"] == "scenery").count();
    let unmodelled =
        v["entries"].as_array().into_iter().flatten().filter(|e| e["kind"] == "scenery" && e["render_model"].is_null()).count();
    println!("  {props} prop(s), {unmodelled} without a render model");
    println!("  starting equipment {}", v["starting_equipment"]);
}
