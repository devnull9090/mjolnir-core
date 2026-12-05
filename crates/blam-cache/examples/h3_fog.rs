//! Print the fog the stage derives from each map's atmosphere:
//! `cargo run -p blam-cache --release --example h3_fog -- <map>...`.

use std::path::Path;

use blam_cache::h3::{scenario, Cache};

fn main() {
    for path in std::env::args().skip(1) {
        let cache = Cache::open(Path::new(&path), None).expect("open");
        let Ok(p) = scenario::placements(&cache) else { continue };
        let sky = p["entries"].as_array().and_then(|e| e.iter().find(|e| e["kind"] == "sky")).cloned().unwrap_or_default();
        let a = &sky["h3_atmosphere"];
        println!(
            "{:14} height {:7.1} sea {:6.1} opaque {:10.1} fog {}",
            cache.map.name,
            a["height"].as_f64().unwrap_or(0.0),
            a["sea_level"].as_f64().unwrap_or(0.0),
            a["opaque_distance"].as_f64().unwrap_or(f64::INFINITY),
            sky["outdoor_fog"]
        );
    }
}
