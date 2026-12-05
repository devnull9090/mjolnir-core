//! What a Halo 3 map's detail maps hold, to see what "no change" is:
//! `cargo run -p blam-cache --release --example h3_detail_census -- <map>...`.
//!
//! For every bitmap a shader names as a detail map (`detail_map`,
//! `detail_map2`, `detail_map_m_N`), prints its curve, whether its texture
//! is sRGB, and its mean value as stored and as linear light. A second
//! argument of `--param NAME` takes that parameter prefix instead.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h3::bitmap::{self, Info};
use blam_cache::h3::{Cache, Group};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let prefix = match args.iter().position(|a| a == "--param") {
        Some(i) => {
            let p = args.remove(i + 1);
            args.remove(i);
            p
        }
        None => "detail_map".to_string(),
    };
    let mut rows: BTreeMap<String, (u8, bool, f64, f64)> = BTreeMap::new();
    for path in args {
        let mut cache = Cache::open(Path::new(&path), None).expect("opening the map");
        let mut wanted: BTreeMap<u32, (String, i16)> = BTreeMap::new();
        let datums: Vec<u32> = cache.map.tags.iter().filter(|t| t.offset.is_some() && t.group != Group::new(b"bitm")).map(|t| t.datum).collect();
        for d in datums {
            let Some(tag) = cache.tag(d) else { continue };
            let Some(sh) = bitmap::shader(&cache, &tag) else { continue };
            for t in &sh.textures {
                if t.name.starts_with(prefix.as_str()) {
                    if let Some(b) = t.bitmap_datum {
                        wanted.insert(b, (t.bitmap.clone(), t.image.max(0)));
                    }
                }
            }
        }
        for (datum, (name, image)) in wanted {
            if rows.contains_key(&name) {
                continue;
            }
            let curve = cache.tag(datum).map(|t| bitmap::infos(&t)).and_then(|i: Vec<Info>| i.get(image as usize).map(|i| i.curve)).unwrap_or(255);
            let Ok(b) = bitmap::decode(&mut cache, datum, image as usize) else { continue };
            let px = &b.layers[0].rgba;
            let n = (px.len() / 4 * 3).max(1) as f64;
            let (mut raw, mut lin) = (0f64, 0f64);
            for p in px.chunks_exact(4) {
                for &v in &p[..3] {
                    let v = v as f64 / 255.0;
                    raw += v;
                    lin += v.powf(2.2);
                }
            }
            rows.insert(name, (curve, b.srgb, raw / n, lin / n));
        }
    }
    println!("curve srgb  mean  linear  bitmap");
    for (name, (curve, srgb, raw, lin)) in &rows {
        println!("{curve:5} {:5} {raw:.3}  {lin:.3}  {name}", if *srgb { "yes" } else { "no" });
    }
}
