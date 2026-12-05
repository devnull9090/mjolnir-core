//! How bright a map's lightmap is for objects: per texel, the irradiance
//! facing the dominant light and facing away from it, as percentiles.
//! `cargo run -p blam-cache --release --example h3_object_light -- <map>...`.

use std::path::Path;

use blam_cache::h3::lighting;
use blam_cache::h3::{Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let mut cache = Cache::open(Path::new(&path), None).expect("open");
        let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("Lbsp");
        let light = lighting::read(&mut cache, l).expect("read");
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let (mut toward, mut away) = (Vec::new(), Vec::new());
        for s in light.texels.iter().flatten() {
            let d = lighting::dominant(s);
            toward.push(luma(lighting::irradiance(s, d)));
            away.push(luma(lighting::irradiance(s, d.map(|v| -v))));
        }
        let pct = |v: &mut Vec<f32>, p: f32| {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v.get(((v.len() as f32 - 1.0) * p) as usize).copied().unwrap_or(0.0)
        };
        println!(
            "{}: {} texels; toward p50 {:.3} p90 {:.3}; away p50 {:.3} p90 {:.3}",
            cache.map.name,
            toward.len(),
            pct(&mut toward, 0.5),
            pct(&mut toward, 0.9),
            pct(&mut away, 0.5),
            pct(&mut away, 0.9)
        );
    }
}
