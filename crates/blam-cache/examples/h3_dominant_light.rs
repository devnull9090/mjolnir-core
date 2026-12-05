//! A map's dominant light colour against its linear light, atlas and per
//! vertex: `cargo run -p blam-cache --release --example h3_dominant_light -- <map>`.
//!
//! For each lit sample: the dominant colour's luminance over the constant
//! term's, both colours' chromaticity, and the irradiance a face towards
//! the light gets with and without the quadratic band.

use std::path::Path;

use blam_cache::h3::lighting::{self, InstanceLight, Sh};
use blam_cache::h3::{Cache, Group};

fn pct(mut v: Vec<f32>) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(f32::total_cmp);
    [0.05, 0.25, 0.5, 0.75, 0.95].iter().map(|p| format!("{:.3}", v[((v.len() - 1) as f32 * p) as usize])).collect::<Vec<_>>().join(" ")
}

fn report(what: &str, s: &[&Sh]) {
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let chroma = |c: [f32; 3]| {
        let t = (c[0] + c[1] + c[2]).max(1e-6);
        c.map(|v| v / t)
    };
    let mean = |f: &dyn Fn(&Sh) -> [f32; 3]| -> [f32; 3] {
        let n = s.len().max(1) as f32;
        std::array::from_fn(|k| s.iter().map(|x| f(x)[k]).sum::<f32>() / n)
    };
    println!("{what}: {} samples", s.len());
    println!("  dominant / constant luma   {}", pct(s.iter().map(|x| luma(x[4]) / luma(x[0]).max(1e-6)).collect()));
    println!("  constant chroma (mean)     {:.3?}", chroma(mean(&|x| x[0])));
    println!("  dominant chroma (mean)     {:.3?}", chroma(mean(&|x| x[4])));
    let lin = |x: &Sh| {
        let mut l = *x;
        l[4] = [0.0; 3];
        l
    };
    let toward = |x: &Sh| lighting::irradiance(x, lighting::dominant(x));
    let across = |x: &Sh| {
        let d = lighting::dominant(x);
        let a = if d[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let c = [d[1] * a[2] - d[2] * a[1], d[2] * a[0] - d[0] * a[2], d[0] * a[1] - d[1] * a[0]];
        let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
        lighting::irradiance(x, c.map(|v| v / l))
    };
    println!("  toward: full / linear      {}", pct(s.iter().map(|x| luma(toward(x)) / luma(toward(&lin(x))).max(1e-6)).collect()));
    println!("  across: full / linear      {}", pct(s.iter().map(|x| luma(across(x)) / luma(across(&lin(x))).max(1e-6)).collect()));
    println!("  toward chroma full {:.3?} linear {:.3?}", chroma(mean(&toward)), chroma(mean(&|x| toward(&lin(x)))));
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: h3_dominant_light <map>");
    let mut cache = Cache::open(Path::new(&path), None).expect("opening the map");
    let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("no lightmap BSP");
    let light = lighting::read(&mut cache, l).expect("reading the light");
    for n in &light.notes {
        println!("note: {n}");
    }
    report("atlas", &light.texels.iter().flatten().collect::<Vec<_>>());
    let verts: Vec<&Sh> = light.instances.iter().flat_map(|i| match i {
        InstanceLight::Vertices(v) => v.iter().collect(),
        _ => Vec::new(),
    }).collect();
    let len = |c: [f32; 3]| (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    println!("per vertex: first packed vector length {}", pct(verts.iter().map(|x| len(x[4])).collect()));
    println!("  its smallest component       {}", pct(verts.iter().map(|x| x[4].iter().copied().fold(f32::MAX, f32::min)).collect()));
    println!("  its dot with the linear direction {}", pct(verts.iter().map(|x| {
        let d = lighting::dominant(x);
        (x[4][0] * d[0] + x[4][1] * d[1] + x[4][2] * d[2]) / len(x[4]).max(1e-6)
    }).collect()));
    report("per vertex (first vector as colour)", &verts);
}
