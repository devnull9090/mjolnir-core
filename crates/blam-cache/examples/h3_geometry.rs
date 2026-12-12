//! Read an MCC Halo 3 map's structure BSP geometry and check it:
//! `cargo run -p blam-cache --example h3_geometry -- <map> [out.obj]`.
//!
//! Prints mesh, cluster and instance counts, the world bounds of the
//! clusters and of the placed instances (which should lie in the same
//! space), and how the triangles wind against their vertex normals. With an
//! output path it writes everything as a Wavefront OBJ in world units.

use std::io::Write;
use std::path::Path;

use blam_cache::h3::{geometry, Cache, Group};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: h3_geometry <map> [out.obj]");
        std::process::exit(2);
    };
    let mut cache = Cache::open(Path::new(path), None).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    let sbsp = cache.first(Group::new(b"sbsp")).map(|t| t.datum()).expect("no sbsp");
    let lbsp = cache.first(Group::new(b"Lbsp")).map(|t| t.datum());
    let bsp = geometry::bsp(&mut cache, sbsp, lbsp).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1);
    });
    println!(
        "{}: {} meshes, {} clusters, {} instances, {} materials",
        cache.map.name,
        bsp.meshes.len(),
        bsp.clusters.len(),
        bsp.instances.len(),
        bsp.materials.len()
    );
    for n in bsp.notes.iter().take(8) {
        println!("  note: {n}");
    }
    let mut obj = args.get(1).map(|p| std::io::BufWriter::new(std::fs::File::create(p).expect("create obj")));
    let mut base = 1usize;
    let (mut ccw, mut cw, mut triangles, mut lightmapped) = (0usize, 0usize, 0usize, 0usize);
    let mut bounds = [([f32::MAX; 3], [f32::MIN; 3]); 2];
    let identity = ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0f32; 3], 1.0f32);
    let placed = bsp
        .clusters
        .iter()
        .map(|&m| (0, m, identity))
        .chain(bsp.instances.iter().map(|i| (1, i.mesh, (i.axes, i.origin, i.scale))));
    for (kind, m, (axes, origin, scale)) in placed {
        let Some(mesh) = bsp.meshes.get(m) else { continue };
        if !mesh.lightmap_uv.is_empty() {
            lightmapped += 1;
        }
        let point = |v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|k| origin[k] + scale * (v[0] * axes[0][k] + v[1] * axes[1][k] + v[2] * axes[2][k]))
        };
        let world: Vec<[f32; 3]> = mesh.vertices.iter().map(|v| point(v.position)).collect();
        for p in &world {
            for k in 0..3 {
                bounds[kind].0[k] = bounds[kind].0[k].min(p[k]);
                bounds[kind].1[k] = bounds[kind].1[k].max(p[k]);
            }
        }
        if let Some(o) = obj.as_mut() {
            for (p, v) in world.iter().zip(&mesh.vertices) {
                writeln!(o, "v {} {} {}\nvt {} {}", p[0], p[1], p[2], v.uv[0], v.uv[1]).unwrap();
            }
        }
        for part in &mesh.parts {
            for t in mesh.triangles(part) {
                triangles += 1;
                let [a, b, c] = t.map(|i| mesh.vertices[i as usize].position);
                let (e1, e2): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
                let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                let vn = mesh.vertices[t[0] as usize].normal;
                if n[0] * vn[0] + n[1] * vn[1] + n[2] * vn[2] >= 0.0 {
                    ccw += 1;
                } else {
                    cw += 1;
                }
                if let Some(o) = obj.as_mut() {
                    let [a, b, c] = t.map(|i| i as usize + base);
                    writeln!(o, "f {a}/{a} {b}/{b} {c}/{c}").unwrap();
                }
            }
        }
        base += mesh.vertices.len();
    }
    println!("{triangles} triangles; face normal agrees with the vertex normal on {ccw}, opposes it on {cw}");
    println!("{lightmapped} placed meshes carry their own lightmap coordinates");
    println!("cluster bounds  {:?} .. {:?}", bounds[0].0, bounds[0].1);
    println!("instance bounds {:?} .. {:?}", bounds[1].0, bounds[1].1);
}
