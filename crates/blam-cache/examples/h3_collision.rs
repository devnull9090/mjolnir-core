//! Read an MCC Halo 3 map's structure BSP collision and check it:
//! `cargo run -p blam-cache --release --example h3_collision -- <map>... [--materials]`.
//!
//! For each map: table counts, instances, the material names, whether every
//! index is in range and every polygon lies on its plane, and a walk of the
//! tree: a point just in front of each sampled surface must reach a leaf
//! that references the surface's plane.

use std::collections::BTreeMap;
use std::path::Path;

use blam_cache::h2::collision::Collision;
use blam_cache::h3::collision::{self, BspCollision};
use blam_cache::h3::{Cache, Group};

const FLAG: u32 = 0x8000_0000;

/// Index checks over the first `surfaces` surfaces and everything they and
/// the tree reach; returns the number of bad references.
fn range_errors(c: &Collision, bsp_surfaces: usize) -> usize {
    let mut bad = 0;
    let child_ok = |v: i32, nodes: usize, leaves: usize| {
        v == -1 || if v as u32 & FLAG != 0 { ((v as u32 & !FLAG) as usize) < leaves } else { (v as usize) < nodes }
    };
    for n in &c.bsp3d_nodes {
        bad += (n[0] < 0 || n[0] as usize >= c.planes.len()) as usize;
        bad += !child_ok(n[1], c.bsp3d_nodes.len(), c.leaves.len()) as usize;
        bad += !child_ok(n[2], c.bsp3d_nodes.len(), c.leaves.len()) as usize;
    }
    for &(_, count, first) in &c.leaves {
        if count > 0 {
            bad += (first < 0 || first as usize + count as usize > c.bsp2d_references.len()) as usize;
        }
    }
    for r in &c.bsp2d_references {
        bad += ((r[0] as u32 & !FLAG) as usize >= c.planes.len()) as usize;
        bad += !child_ok(r[1], c.bsp2d_nodes.len(), bsp_surfaces) as usize;
    }
    for (_, l, r) in &c.bsp2d_nodes {
        bad += !child_ok(*l, c.bsp2d_nodes.len(), bsp_surfaces) as usize;
        bad += !child_ok(*r, c.bsp2d_nodes.len(), bsp_surfaces) as usize;
    }
    for &(plane, edge, ..) in &c.surfaces {
        bad += ((plane as u32 & !FLAG) as usize >= c.planes.len()) as usize;
        bad += (edge < 0 || edge as usize >= c.edges.len()) as usize;
    }
    for e in &c.edges {
        bad += (e[0] < 0 || e[0] as usize >= c.vertices.len()) as usize;
        bad += (e[1] < 0 || e[1] as usize >= c.vertices.len()) as usize;
        bad += (e[2] < 0 || e[2] as usize >= c.edges.len()) as usize;
        bad += (e[3] >= c.edges.len() as i32) as usize;
        bad += (e[4] < 0 || e[4] as usize >= c.surfaces.len()) as usize;
        bad += (e[5] >= c.surfaces.len() as i32) as usize;
    }
    for (p, e) in &c.vertices {
        bad += p.iter().any(|v| !v.is_finite()) as usize;
        bad += (*e >= c.edges.len() as i32) as usize;
    }
    bad
}

/// The leaf a point falls in, descending the 3D tree.
fn leaf_of(c: &Collision, p: [f32; 3]) -> Option<usize> {
    let mut node = 0i32;
    for _ in 0..4096 {
        if node == -1 {
            return None;
        }
        if node as u32 & FLAG != 0 {
            return Some((node as u32 & !FLAG) as usize);
        }
        let n = c.bsp3d_nodes.get(node as usize)?;
        let pl = c.planes.get(n[0] as usize)?;
        let side = pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2] - pl[3];
        node = if side >= 0.0 { n[2] } else { n[1] };
    }
    None
}

fn report(path: &str, show_materials: bool) -> Result<(), blam_cache::Error> {
    let mut cache = Cache::open(Path::new(path), None)?;
    let name = cache.map.name.clone();
    let Some(sbsp) = cache.first(Group::new(b"sbsp")).map(|t| t.datum()) else {
        println!("{name}: no sbsp");
        return Ok(());
    };
    let BspCollision { collision: c, bsp_surfaces, instances, instance_surfaces, materials, world_bounds, notes } =
        collision::read(&mut cache, sbsp)?;
    let [n3, planes, leaves, refs, n2, surfaces, edges, vertices] = c.counts();
    println!(
        "{name}: bsp3d {n3}, planes {planes}, leaves {leaves}, refs {refs}, bsp2d {n2}, surfaces {surfaces} ({bsp_surfaces} BSP + {instance_surfaces} from {instances} instances), edges {edges}, vertices {vertices}"
    );

    // Polygons close and lie on their planes; vertices sit in the tag's bounds.
    let (mut open, mut worst, mut flags) = (0usize, 0f32, BTreeMap::<u8, usize>::new());
    let (mut worst_at, mut far) = (0usize, 0usize);
    let mut uses = vec![0usize; materials.len()];
    let mut no_material = 0usize;
    for (s, &(plane, _, f, _, material)) in c.surfaces.iter().enumerate() {
        if s < bsp_surfaces {
            *flags.entry(f).or_default() += 1;
        }
        match usize::try_from(material).ok().and_then(|m| uses.get_mut(m)) {
            Some(u) => *u += 1,
            None => no_material += 1,
        }
        let poly = c.polygon(s);
        if poly.len() < 3 {
            open += 1;
            continue;
        }
        let pl = c.planes[(plane as u32 & !FLAG) as usize];
        let mut off = 0f32;
        for v in poly {
            off = off.max((pl[0] * v[0] + pl[1] * v[1] + pl[2] * v[2] - pl[3]).abs());
        }
        far += (off > 0.01) as usize;
        if off > worst {
            (worst, worst_at) = (off, s);
        }
    }
    let (lo, hi) = world_bounds;
    let outside = c.vertices[..]
        .iter()
        .filter(|(p, _)| (0..3).any(|k| p[k] < lo[k] - 0.5 || p[k] > hi[k] + 0.5))
        .count();
    println!(
        "  checks: {} bad index(es), {open} open polygon(s), worst plane distance {worst:.5} wu (surface {worst_at}; {far} over 0.01), {outside} of {vertices} vertices outside the tag's bounds {lo:?}..{hi:?}",
        range_errors(&c, bsp_surfaces)
    );
    println!("  BSP surface flags: {flags:?}");

    // Walk: just in front of each BSP surface's centroid, the tree must give
    // a leaf that references the surface's plane.
    let (mut tried, mut reached, mut found) = (0, 0, 0);
    for s in (0..bsp_surfaces).step_by((bsp_surfaces / 2000).max(1)) {
        let poly = c.polygon(s);
        if poly.len() < 3 {
            continue;
        }
        let (plane, ..) = c.surfaces[s];
        let index = (plane as u32 & !FLAG) as usize;
        let pl = c.planes[index];
        let sign = if plane as u32 & FLAG != 0 { -1.0 } else { 1.0 };
        let n = poly.len() as f32;
        let centre: [f32; 3] = std::array::from_fn(|k| poly.iter().map(|v| v[k]).sum::<f32>() / n + sign * pl[k] * 0.002);
        tried += 1;
        let Some(leaf) = leaf_of(&c, centre) else { continue };
        reached += 1;
        let (_, count, first) = c.leaves[leaf];
        let refs = &c.bsp2d_references[first.max(0) as usize..(first.max(0) as usize + count.max(0) as usize)];
        found += refs.iter().any(|r| (r[0] as u32 & !FLAG) as usize == index) as usize;
    }
    println!("  walk: {tried} surfaces sampled, {reached} reached a leaf, {found} of those leaves reference the surface's plane");

    let mut by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for (m, n) in materials.iter().zip(&uses) {
        *by_name.entry(m.global_material.as_str()).or_default() += n;
    }
    println!("  {} materials ({no_material} surfaces with none): {by_name:?}", materials.len());
    if show_materials {
        for (i, m) in materials.iter().enumerate() {
            println!("    {i:3} {:<28} {} {} ({} surfaces)", m.global_material, m.shader_group, m.shader_path, uses[i]);
        }
    }
    for n in notes {
        println!("  note: {n}");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let show = args.iter().any(|a| a == "--materials");
    for path in args.iter().filter(|a| !a.starts_with("--")) {
        if let Err(e) = report(path, show) {
            println!("{path}: {e}");
        }
    }
}
