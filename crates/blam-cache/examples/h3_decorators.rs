//! List a Halo 3 map's decorators and check the decode:
//! `cargo run -p blam-cache --release --example h3_decorators -- <map>... [--json <out>]`.
//!
//! Per structure BSP: each decorator set (tag, model, texture, variants and
//! their vertex counts) with its placement count, then checks that the
//! placements are read right:
//!
//! - every placement inside its group's bounding sphere, and every group's
//!   records tiling its buffer;
//! - every variant within the set's model, and each group's running
//!   variant counts matching its records;
//! - per set, the scale (|q|^2) spread, the distance from each placement to
//!   the nearest collision surface, and how its model's +z turns: against
//!   world up and the nearest surface's normal (median cosine), for the
//!   quaternion read as stored (x, y, z, w) and with x and z swapped;
//! - how well the groups' radii fit their instances with the scale applied
//!   (and without).
//!
//! With `--json <out>` (one map) it writes the sets and placements.

use std::path::Path;

use blam_cache::h3::decorator::{self, Placement, Set};
use blam_cache::h3::{collision, Cache, Group};
use serde_json::{json, Value};

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// Closest point on triangle `t` to `p`.
fn closest(p: [f32; 3], t: &[[f32; 3]; 3]) -> [f32; 3] {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [a[0] + v * ab[0], a[1] + v * ab[1], a[2] + v * ab[2]];
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [a[0] + w * ac[0], a[1] + w * ac[1], a[2] + w * ac[2]];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [b[0] + w * (c[0] - b[0]), b[1] + w * (c[1] - b[1]), b[2] + w * (c[2] - b[2])];
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
}

struct Tri {
    v: [[f32; 3]; 3],
    lo: [f32; 3],
    hi: [f32; 3],
    n: [f32; 3],
}

/// Distance to and normal of the nearest triangle (brute force with a box
/// test; a few seconds at most on the maps measured).
fn nearest(p: [f32; 3], tris: &[Tri]) -> (f32, [f32; 3]) {
    let mut best = (f32::MAX, [0.0, 0.0, 1.0]);
    for t in tris {
        let dx: [f32; 3] = std::array::from_fn(|k| (t.lo[k] - p[k]).max(p[k] - t.hi[k]).max(0.0));
        if len(dx) >= best.0 {
            continue;
        }
        let d = len(sub(closest(p, &t.v), p));
        if d < best.0 {
            best = (d, t.n);
        }
    }
    best
}

fn quantiles(mut v: Vec<f32>) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f32| v[((v.len() - 1) as f32 * f).round() as usize];
    format!("min {:.3} p10 {:.3} median {:.3} p90 {:.3} max {:.3}", q(0.0), q(0.1), q(0.5), q(0.9), q(1.0))
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn report(cache: &mut Cache, sbsp: u32, name: &str) -> Option<(Vec<Set>, Vec<Placement>)> {
    let groups = decorator::groups(cache, sbsp).ok()?;
    let placements = match decorator::placements(cache, sbsp) {
        Ok(p) => p,
        Err(e) => {
            println!("{name}: {e}");
            return None;
        }
    };
    let sets = decorator::sets(cache, sbsp).unwrap_or_default();
    println!("{name}: {} sets, {} groups, {} placements", sets.len(), groups.len(), placements.len());
    if placements.is_empty() && sets.is_empty() {
        return Some((sets, placements));
    }
    for (i, s) in sets.iter().enumerate() {
        let n = placements.iter().filter(|p| p.set == i).count();
        let verts: Vec<usize> = s.variants.iter().map(|v| v.positions.len()).collect();
        let tris: Vec<usize> = s.variants.iter().map(|v| v.triangles.len()).collect();
        println!("  set {i}: {} ({n} placements)", s.tag);
        println!(
            "    model {}  texture {}",
            s.model.as_deref().unwrap_or("-"),
            s.texture.as_deref().unwrap_or("-")
        );
        println!(
            "    flags {:#04x} render type {} fade {}..{} early cull {}  dctr+0x1C {}  {} variants, verts {verts:?} triangles {tris:?}",
            s.flags, s.render_type, s.fade_start, s.fade_end, s.early_cull, s.variant_count, s.variants.len()
        );
        for n in &s.notes {
            println!("    note: {n}");
        }
    }

    // The records and the groups.
    let mut inside = 0;
    let mut variant_ok = 0;
    let mut ends_ok = (0, 0);
    let mut at = 0;
    for g in &groups {
        let ps = &placements[at..at + g.count];
        at += g.count;
        inside += ps.iter().filter(|p| len(sub(p.position, g.centre)) <= g.radius * 1.0001 + 1e-4).count();
        let nvar = sets.get(g.set).map(|s| s.variants.len()).unwrap_or(0);
        variant_ok += ps.iter().filter(|p| (p.variant as usize) < nvar).count();
        if !g.variant_ends.is_empty() {
            ends_ok.1 += 1;
            let want: Vec<u16> =
                (0..g.variant_ends.len()).map(|k| ps.iter().filter(|p| p.variant as usize <= k).count() as u16).collect();
            if want == g.variant_ends {
                ends_ok.0 += 1;
            }
        }
    }
    println!(
        "  {inside}/{} inside their group's sphere; {variant_ok} with a variant the model has; running variant counts match in {}/{} groups",
        placements.len(),
        ends_ok.0,
        ends_ok.1
    );
    let mut per_buffer: std::collections::BTreeMap<usize, Vec<(usize, usize)>> = Default::default();
    for g in &groups {
        per_buffer.entry(g.buffer).or_default().push((g.offset / 16, g.count));
    }
    for (b, mut r) in per_buffer {
        r.sort();
        let covered: usize = r.iter().map(|x| x.1).sum();
        let gaps = r.windows(2).filter(|w| w[0].0 + w[0].1 != w[1].0).count();
        let end = r.last().map(|x| x.0 + x.1).unwrap_or(0);
        println!("  buffer {b}: groups cover {covered} records up to {end}, {gaps} gaps/overlaps");
    }

    // Group radius fit: the furthest instance extent from the centre over
    // the radius, with and without the scale.
    let model_radius: Vec<Vec<f32>> = sets
        .iter()
        .map(|s| s.variants.iter().map(|v| v.positions.iter().map(|&p| len(p)).fold(0.0, f32::max)).collect())
        .collect();
    let (mut fit_scaled, mut fit_unit) = (Vec::new(), Vec::new());
    let mut at = 0;
    for g in &groups {
        let ps = &placements[at..at + g.count];
        at += g.count;
        if ps.is_empty() || g.radius <= 0.0 {
            continue;
        }
        let r = |p: &Placement| model_radius.get(p.set).and_then(|v| v.get(p.variant as usize)).copied().unwrap_or(0.0);
        let far = |s: &dyn Fn(&Placement) -> f32| ps.iter().map(|p| len(sub(p.position, g.centre)) + s(p) * r(p)).fold(0.0, f32::max);
        fit_scaled.push(far(&|p| p.scale) / g.radius);
        fit_unit.push(far(&|_| 1.0) / g.radius);
    }
    println!("  group radius fit (furthest extent / radius), scaled: {}", quantiles(fit_scaled));
    println!("  group radius fit, unscaled: {}", quantiles(fit_unit));
    // The same per set, under three scale laws: |q|^2 (stored), |q| and 1.
    // The law the radii were built with sits just under 1 at its worst group.
    let mut at = 0;
    let mut per_set: Vec<[Vec<f32>; 4]> = vec![Default::default(); sets.len()];
    for g in &groups {
        let ps = &placements[at..at + g.count];
        at += g.count;
        if ps.is_empty() || g.radius <= 0.0 || g.set >= sets.len() {
            continue;
        }
        let r = |p: &Placement| model_radius.get(p.set).and_then(|v| v.get(p.variant as usize)).copied().unwrap_or(0.0);
        let far = |s: &dyn Fn(&Placement) -> f32| ps.iter().map(|p| len(sub(p.position, g.centre)) + s(p) * r(p)).fold(0.0, f32::max);
        let e = &mut per_set[g.set];
        e[0].push(far(&|p| p.scale) / g.radius);
        e[1].push(far(&|p| p.scale.sqrt()) / g.radius);
        e[2].push(far(&|_| 1.0) / g.radius);
        e[3].extend(ps.iter().map(|p| p.scale));
    }
    for (i, e) in per_set.iter().enumerate() {
        if e[0].is_empty() {
            continue;
        }
        let mx = |v: &Vec<f32>| v.iter().copied().fold(0.0f32, f32::max);
        let mut sc = e[3].clone();
        sc.sort_by(f32::total_cmp);
        let s = &sets[i];
        println!(
            "  set {i} fit max |q|^2 {:.3}  |q| {:.3}  1 {:.3}  median scale {:.2}  model r {:.2}  flags {:#x} type {}  {}",
            mx(&e[0]), mx(&e[1]), mx(&e[2]), sc[sc.len() / 2],
            model_radius[i].iter().copied().fold(0.0f32, f32::max), s.flags, s.render_type, s.tag
        );
    }

    // Surfaces.
    let coll = match collision::read(cache, sbsp) {
        Ok(c) => c,
        Err(e) => {
            println!("  no collision to measure against: {e}");
            return Some((sets, placements));
        }
    };
    let mut tris = Vec::new();
    for s in 0..coll.collision.surfaces.len() {
        let pts = coll.collision.polygon(s);
        for k in 1..pts.len().saturating_sub(1) {
            let v = [pts[0], pts[k], pts[k + 1]];
            let n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
            let l = len(n);
            if l < 1e-9 {
                continue;
            }
            let lo = std::array::from_fn(|i| v.iter().map(|p| p[i]).fold(f32::MAX, f32::min));
            let hi = std::array::from_fn(|i| v.iter().map(|p| p[i]).fold(f32::MIN, f32::max));
            tris.push(Tri { v, lo, hi, n: n.map(|c| c / l) });
        }
    }
    println!("  {} collision triangles", tris.len());
    for (i, s) in sets.iter().enumerate() {
        let ps: Vec<&Placement> = placements.iter().filter(|p| p.set == i).collect();
        if ps.is_empty() {
            continue;
        }
        let mut dist = Vec::new();
        let mut up = [Vec::new(), Vec::new()];
        let mut normal = [Vec::new(), Vec::new()];
        for p in &ps {
            let (d, n) = nearest(p.position, &tris);
            dist.push(d);
            let r = p.rotation;
            for (k, q) in [r, [r[2], r[1], r[0], r[3]]].into_iter().enumerate() {
                let z = decorator::rotate(q, [0.0, 0.0, 1.0]);
                up[k].push(z[2]);
                // Collision normals may face either way on two-sided
                // surfaces; compare the axis.
                normal[k].push(dot(z, n).abs());
            }
        }
        println!("  set {i} ({}):", s.tag.rsplit('\\').next().unwrap_or(""));
        println!("    scale: {}", quantiles(ps.iter().map(|p| p.scale).collect()));
        println!("    distance to surface: {}", quantiles(dist.clone()));
        println!(
            "    within 0.05 wu: {:.1}%, 0.25 wu: {:.1}%",
            dist.iter().filter(|&&d| d <= 0.05).count() as f32 * 100.0 / dist.len() as f32,
            dist.iter().filter(|&&d| d <= 0.25).count() as f32 * 100.0 / dist.len() as f32
        );
        for (k, label) in ["as stored", "x/z swapped"].iter().enumerate() {
            println!(
                "    +z {label}: up cosine median {:.3} (>0.7: {:.1}%), |cos| to surface normal median {:.3} (>0.9: {:.1}%)",
                median(up[k].clone()),
                up[k].iter().filter(|&&c| c > 0.7).count() as f32 * 100.0 / up[k].len() as f32,
                median(normal[k].clone()),
                normal[k].iter().filter(|&&c| c > 0.9).count() as f32 * 100.0 / normal[k].len() as f32
            );
        }
    }
    Some((sets, placements))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut maps = Vec::new();
    let mut json_out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--json" {
            json_out = it.next().cloned();
        } else {
            maps.push(a.clone());
        }
    }
    if maps.is_empty() {
        eprintln!("usage: h3_decorators <map>... [--json <out>]");
        std::process::exit(2);
    }
    let mut doc = Vec::new();
    for path in &maps {
        let mut cache = match Cache::open(Path::new(path), None) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{path}: {e}");
                continue;
            }
        };
        let bsps: Vec<(u32, String)> = cache
            .map
            .tags
            .iter()
            .filter(|t| t.group == Group::new(b"sbsp") && t.offset.is_some())
            .map(|t| (t.datum, t.name.clone()))
            .collect();
        for (datum, name) in bsps {
            let Some((sets, placements)) = report(&mut cache, datum, &name) else { continue };
            if json_out.is_none() {
                continue;
            }
            let sets: Vec<Value> = sets
                .iter()
                .map(|s| {
                    json!({
                        "tag": s.tag, "model": s.model, "texture": s.texture, "flags": s.flags,
                        "render_type": s.render_type, "fade_start": s.fade_start, "fade_end": s.fade_end,
                        "early_cull": s.early_cull, "constants": s.constants,
                        "variants": s.variants.iter().map(|v| json!({
                            "positions": v.positions, "uvs": v.uvs, "normals": v.normals, "triangles": v.triangles,
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            let placements: Vec<Value> = placements
                .iter()
                .map(|p| {
                    json!({
                        "set": p.set, "variant": p.variant, "position": p.position, "rotation": p.rotation,
                        "scale": p.scale, "colour": p.colour, "light": p.light(), "wind": p.wind, "cluster": p.cluster,
                    })
                })
                .collect();
            doc.push(json!({ "map": cache.map.name, "sbsp": name, "sets": sets, "placements": placements }));
        }
    }
    if let Some(out) = json_out {
        let text = serde_json::to_string(&doc).expect("serialising");
        std::fs::write(&out, text).unwrap_or_else(|e| {
            eprintln!("{out}: {e}");
            std::process::exit(1);
        });
        println!("wrote {out}");
    }
}
