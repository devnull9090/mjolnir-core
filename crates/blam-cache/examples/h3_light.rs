//! Print a map's decoded baked light: the atlas's coefficient ranges and
//! irradiance facing up, and the per-vertex light's:
//! `cargo run -p blam-cache --release --example h3_light -- <map>`.

use std::path::Path;

use blam_cache::h3::lighting::{self, InstanceLight};
use blam_cache::h3::{Cache, Group};

fn pct(mut v: Vec<f32>) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(f32::total_cmp);
    [0.05, 0.25, 0.5, 0.75, 0.95, 0.99].iter().map(|p| format!("{:.3}", v[((v.len() - 1) as f32 * p) as usize])).collect::<Vec<_>>().join(" ")
}

fn main() {
    let path = std::env::args().nth(1).expect("map");
    let mut cache = Cache::open(Path::new(&path), None).expect("open");
    let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("Lbsp");
    let light = lighting::read(&mut cache, l).expect("read");
    for n in &light.notes {
        println!("note: {n}");
    }
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let lit: Vec<_> = light.texels.iter().flatten().collect();
    println!("atlas {}x{}, {} lit texels", light.width, light.height, lit.len());
    println!("  c0 luma      {}", pct(lit.iter().map(|s| luma(s[0])).collect()));
    println!("  E(dominant)  {}", pct(lit.iter().map(|s| luma(lighting::irradiance(s, lighting::dominant(s)))).collect()));
    println!("  E(up)        {}", pct(lit.iter().map(|s| luma(lighting::irradiance(s, [0.0, 0.0, 1.0]))).collect()));
    let mut kinds = [0; 3];
    let mut verts = Vec::new();
    let mut ups = Vec::new();
    for i in &light.instances {
        match i {
            InstanceLight::Atlas(_) => kinds[0] += 1,
            InstanceLight::Vertices(v) => {
                kinds[1] += 1;
                verts.extend(v.iter().map(|s| luma(lighting::irradiance(s, lighting::dominant(s)))));
                ups.extend(v.iter().map(|s| s[0][0]));
            }
            InstanceLight::None => kinds[2] += 1,
        }
    }
    println!("instances: {} atlas, {} per vertex, {} none", kinds[0], kinds[1], kinds[2]);
    println!("  vertex E(dominant) {}", pct(verts));
    println!("  vertex c0 red      {}", pct(ups));
    // Atlas instances: their meshes' vertex counts, and the per-instance
    // lightmap coordinate buffers' counts.
    let sbsp = cache.first(Group::new(b"sbsp")).map(|t| t.datum()).unwrap();
    let bsp = blam_cache::h3::geometry::bsp(&mut cache, sbsp, Some(l)).unwrap();
    let atlas: Vec<(usize, usize, usize, bool)> = light.instances.iter().enumerate()
        .filter(|(_, k)| matches!(k, InstanceLight::Atlas(_)))
        .map(|(i, _)| { let m = bsp.instances[i].mesh; (i, m, bsp.meshes[m].vertices.len(), !bsp.meshes[m].lightmap_uv.is_empty()) }).collect();
    println!("atlas instances (instance, mesh, vertices, own uv): {atlas:?}");
    let view = cache.resource_of(l, "render_geometry_api_resource_definition").unwrap().unwrap();
    let root = view.root().unwrap();
    let tag = cache.tag(l).unwrap();
    let per: Vec<(i16, u32)> = tag.root.at(0x130).block(0x70, 16).iter().map(|e| {
        let vb = e.i16(12);
        let n = usize::try_from(vb).ok().and_then(|v| root.block(0x18, 12).get(v)).and_then(|d| d.pointer(0)).map(|d| d.u32(0)).unwrap_or(0);
        (vb, n)
    }).collect();
    println!("per-instance lightmap uv buffers (vb, count): {per:?}");
}

#[allow(dead_code)]
fn unused() {}
