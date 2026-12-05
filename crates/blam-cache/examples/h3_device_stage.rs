//! Stage only the devices of MCC Halo 3 maps (crate::h3::device) into
//! `<out>/<map>` and print what each machine and control carries:
//! `cargo run -p blam-cache --release --example h3_device_stage -- <out> <map>...`.

use std::path::Path;

use blam_cache::h3::{device, scenario, Cache};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let out = Path::new(&a[1]);
    for path in &a[2..] {
        let mut cache = Cache::open(Path::new(path), None).expect("open");
        let dir = out.join(&cache.map.name);
        std::fs::create_dir_all(dir.join("collision")).unwrap();
        let mut placement = scenario::placements(&mut cache).expect("placements");
        let mut notes = Vec::new();
        let (moving, doors) = device::stage(&mut cache, &mut placement, &dir, &mut notes).expect("devices");
        println!("== {} moving {moving} doors {doors}", cache.map.name);
        std::fs::write(dir.join("placement.json"), serde_json::to_string_pretty(&placement).unwrap()).unwrap();
        for e in placement["entries"].as_array().unwrap() {
            let class = e["tag_class"].as_str().unwrap_or("");
            if class != "mach" && class != "ctrl" {
                continue;
            }
            let what = if let Some(d) = e.get("h2_door") {
                let moved: usize = {
                    let poses = d["poses"].as_array().unwrap();
                    let (first, last) = (&poses[0], &poses[poses.len() - 1]);
                    first.as_array().unwrap().iter().zip(last.as_array().unwrap()).filter(|(x, y)| x != y).count()
                };
                format!(
                    "door type {} frames {} s {:.2} nodes {} moved {} bsps {} sounds {}",
                    d["machine"]["type"], d["frames"], d["seconds"].as_f64().unwrap_or(0.0),
                    d["nodes"].as_array().map_or(0, |n| n.len()), moved,
                    d["collision"].as_array().map_or(0, |n| n.len()), d["h3_sounds"]
                )
            } else if let Some(m) = e.get("h2_motion") {
                format!("gear period {} axis {} keys {} bsp {}", m["period"], m["axis"], m["keys"].as_array().map_or(0, |k| k.len()), m["bsp"])
            } else {
                "still".into()
            };
            println!(
                "  {class} {} games {} dev {} groups {} : {what}",
                e["asset"].as_str().unwrap_or("").rsplit('\\').next().unwrap_or(""),
                e["game_types"], e["h2_device"], e["h3_device_groups"]
            );
        }
        for n in notes {
            println!("  note: {n}");
        }
    }
}
