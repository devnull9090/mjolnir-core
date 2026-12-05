//! Which frame a map's per-vertex light is stored in: for each vertex-lit
//! instance, how often the light's dominant direction faces the vertex
//! normal taken in world space (the instance's rotation applied) and in
//! the mesh's own space. Light cannot reach a face from behind, so the
//! right frame has the larger share:
//! `cargo run -p blam-cache --release --example h3_vertex_light_frame -- <map>`.

use std::path::Path;

use blam_cache::h3::lighting::{self, InstanceLight};
use blam_cache::h3::{geometry, Cache, Group};

fn main() {
    let path = std::env::args().nth(1).expect("usage: h3_vertex_light_frame <map>");
    let mut cache = Cache::open(Path::new(&path), None).expect("opening the map");
    let sbsp = cache.first(Group::new(b"sbsp")).map(|t| t.datum()).expect("no sbsp");
    let l = cache.first(Group::new(b"Lbsp")).map(|t| t.datum()).expect("no Lbsp");
    let light = lighting::read(&mut cache, l).expect("reading the light");
    let bsp = geometry::bsp(&mut cache, sbsp, Some(l)).expect("reading the bsp");
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (mut world, mut local, mut n, mut rotated) = (0usize, 0usize, 0usize, 0usize);
    for (i, inst) in bsp.instances.iter().enumerate() {
        let Some(InstanceLight::Vertices(sh)) = light.instances.get(i) else { continue };
        let Some(mesh) = bsp.meshes.get(inst.mesh) else { continue };
        if (inst.axes[0][0] - 1.0).abs() > 0.01 {
            rotated += 1;
        } else {
            continue;
        }
        for (v, s) in mesh.vertices.iter().zip(sh) {
            let d = lighting::dominant(s);
            let nl = v.normal;
            let nw: [f32; 3] = std::array::from_fn(|k| nl[0] * inst.axes[0][k] + nl[1] * inst.axes[1][k] + nl[2] * inst.axes[2][k]);
            world += (dot(d, nw) > 0.0) as usize;
            local += (dot(d, nl) > 0.0) as usize;
            n += 1;
        }
    }
    println!("rotated vertex-lit instances {rotated}, vertices {n}");
    println!("  dominant faces the world-space normal  {:.1}%", 100.0 * world as f32 / n.max(1) as f32);
    println!("  dominant faces the mesh-space normal   {:.1}%", 100.0 * local as f32 / n.max(1) as f32);
}
