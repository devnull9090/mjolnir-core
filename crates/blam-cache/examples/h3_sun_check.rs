//! Compare a map's atmosphere sun angles with the lightmap's dominant
//! light: `cargo run -p blam-cache --release --example h3_sun_check -- <map>...`.

use std::path::Path;

use blam_cache::h3::lighting;
use blam_cache::h3::{scenario, Cache, Group};

fn main() {
    for path in std::env::args().skip(1) {
        let mut cache = Cache::open(Path::new(&path), None).expect("open");
        let (pitch, yaw) = scenario::atmosphere(&cache)
            .and_then(|s| s.root.block(0x34, 0xA4).get(0).map(|e| (e.f32(8), e.f32(0x0C))))
            .unwrap_or((0.0, 0.0));
        let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("Lbsp");
        let light = lighting::read(&mut cache, l).expect("read");
        let mut sum = [0.0f64; 3];
        for s in light.texels.iter().flatten() {
            let d = lighting::dominant(s);
            let w = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f64;
            if w > 0.0 {
                for k in 0..3 {
                    sum[k] += d[k] as f64;
                }
            }
        }
        let n = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
        let d = sum.map(|v| v / n);
        // The strongest directional texels alone: where the sun reaches.
        let mut all: Vec<[f32; 3]> = light.texels.iter().flatten().map(lighting::dominant).collect();
        all.sort_by(|a, b| {
            let m = |v: &[f32; 3]| v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
            m(b).total_cmp(&m(a))
        });
        let mut top = [0.0f64; 3];
        for v in all.iter().take((all.len() / 50).max(1)) {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            for k in 0..3 {
                top[k] += (v[k] / l) as f64;
            }
        }
        let tn = (top[0] * top[0] + top[1] * top[1] + top[2] * top[2]).sqrt().max(1e-12);
        let t = top.map(|v| v / tn);
        println!(
            "{}: atmosphere pitch {pitch} yaw {yaw}; lightmap dominant azimuth {:.1} elevation {:.1}; strongest 2%: azimuth {:.1} elevation {:.1}",
            cache.map.name,
            d[1].atan2(d[0]).to_degrees(),
            d[2].asin().to_degrees(),
            t[1].atan2(t[0]).to_degrees(),
            t[2].asin().to_degrees()
        );
    }
}
