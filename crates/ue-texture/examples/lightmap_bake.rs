//! Bake what a converted CE level's lightmaps leave out, one texture per
//! lightmap page, on the same UVs.
//!
//! ```text
//! cargo run --release -p ue-texture --example lightmap_bake -- \
//!     <scene.gltf> <lightmap page 0.png> <out dir> \
//!     [--max-size 2048] [--max-scale 16] [--ao-radius 1.0] [--ao-rays 48] \
//!     [--sun-rays 8] [--threads <cores>] [--ao-smooth 0] [--ao-knee 0.85]
//!     [--ao-curve 1.3] [--sun-mask-cell 1.0] [--sun x,y,z]
//! ```
//!
//! CE lit its levels with radiosity lightmaps of a few metres a texel, so the
//! seams where a wall meets the floor are as bright as the open floor, and an
//! Unreal object shadow cannot tell a CE shadow from lamp light (the base
//! interiors are bright from their lights, not the sun). Per texel, traced
//! against the level's own geometry (`merge_ce_scene.py`'s scene: the BSP and
//! the scenery placed on it):
//!
//! - R: ambient occlusion, how open the texel is within `--ao-radius`
//!   (cosine-weighted, hits weighted by closeness), 1 = open, optionally
//!   smoothed over the surface within `--ao-smooth` metres, then divided by
//!   `--ao-knee` (capped at 1) and raised to `--ao-curve`, so mild folds read
//!   as open and real corners keep their darkness;
//! - G: sun visibility, the share of `--sun-rays` rays inside a 1 degree cone
//!   around the sun that leave the level, 1 = in the sun;
//! - B: sky visibility, the share of `--sky-rays` cosine-weighted rays that
//!   leave the level, smoothed over `--sky-fine` m of surface.
//! - A: the texel's chart (chart_ids, 1-255; 0 none), so the masters'
//!   filters never reach into a neighbouring chart.
//!
//! The sun is CE's own, from the lightmap vertices' incident directions over
//! flat ground (as `tools/level/gen_ce_level.py` finds it for the Unreal
//! sun). A page is baked at a multiple of its lightmap's size, the largest
//! that keeps it within `--max-size` and `--max-scale`: the lightmaps are far
//! too coarse to hold a corner. Pages are named for the glTF materials' `__lmN`
//! suffix: page N is `<page 0 stem>_N.png` beside page 0, or the Nth file
//! of `--pages a.png,b.png,...` (Halo 3's stagings); the output is named
//! for the cooked lightmap texture it goes with (`T_<stem>`, `T_<stem>_nN`).
//! glTF units are metres, y up.
//!
//! `--gi` bakes instead the light a surface gets from everything but the
//! sun itself, for a remaster that keeps Unreal's sun and its shadows:
//! R = the sky (cosine-weighted rays that leave the level, times
//! `--gi-sky`) plus one bounce (rays that hit a surface bring back
//! `--gi-albedo` times that surface's light: the sun where it reaches it,
//! cosine-weighted, plus the sky it faces), smoothed over `--gi-smooth`
//! metres of surface and scaled so the `--gi-ref` quantile is 1 (plus
//! `--gi-floor`), as `<page asset>_gi.png`. G and B are the sun and sky
//! visibility, A the charts, as always. `--gi-pages 1,2,3` bakes only those
//! pages; `--gi-texel` (metres) picks each page's scale from its surface's
//! size, up to `--max-size`. Its own random stream: without `--gi` nothing
//! changes.

use std::path::{Path, PathBuf};

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 {
        mul(a, 1.0 / l)
    } else {
        [0.0, 1.0, 0.0]
    }
}

// --- glTF ---------------------------------------------------------------

struct Gltf {
    doc: serde_json::Value,
    bin: Vec<u8>,
}

impl Gltf {
    fn load(path: &Path) -> Gltf {
        let doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).expect("read glTF")).expect("parse glTF");
        let uri = doc["buffers"][0]["uri"].as_str().expect("buffer uri");
        let bin = std::fs::read(path.parent().unwrap().join(uri)).expect("read glTF buffer");
        Gltf { doc, bin }
    }

    fn view(&self, index: usize) -> (usize, usize, usize, u64) {
        let acc = &self.doc["accessors"][index];
        let count = acc["count"].as_u64().unwrap() as usize;
        let view = &self.doc["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
        let base = view["byteOffset"].as_u64().unwrap_or(0) as usize
            + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().unwrap_or(0) as usize;
        (count, base, stride, acc["componentType"].as_u64().unwrap())
    }

    fn floats(&self, index: usize, comps: usize) -> Vec<f32> {
        let (count, base, stride, _) = self.view(index);
        let step = if stride > 0 { stride } else { comps * 4 };
        let mut out = Vec::with_capacity(count * comps);
        for i in 0..count {
            for c in 0..comps {
                let at = base + i * step + c * 4;
                out.push(f32::from_le_bytes(self.bin[at..at + 4].try_into().unwrap()));
            }
        }
        out
    }

    fn indices(&self, index: usize) -> Vec<u32> {
        let (count, base, _, kind) = self.view(index);
        (0..count)
            .map(|i| match kind {
                5125 => u32::from_le_bytes(self.bin[base + i * 4..base + i * 4 + 4].try_into().unwrap()),
                5123 => u16::from_le_bytes(self.bin[base + i * 2..base + i * 2 + 2].try_into().unwrap()) as u32,
                5121 => self.bin[base + i] as u32,
                k => panic!("index component type {k}"),
            })
            .collect()
    }
}

// --- BVH ----------------------------------------------------------------

struct Node {
    min: V3,
    max: V3,
    /// Leaf: first triangle; inner: right child (left is the next node).
    index: u32,
    /// Leaf: triangle count; inner: 0.
    count: u32,
}

struct Bvh {
    nodes: Vec<Node>,
    tris: Vec<[V3; 3]>,
}

impl Bvh {
    fn build(mut tris: Vec<[V3; 3]>) -> Bvh {
        let mut nodes = Vec::new();
        let n = tris.len();
        Self::split(&mut tris, 0, n, &mut nodes);
        Bvh { nodes, tris }
    }

    fn split(tris: &mut [[V3; 3]], first: usize, end: usize, nodes: &mut Vec<Node>) -> usize {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        for t in &tris[first..end] {
            for v in t {
                for k in 0..3 {
                    min[k] = min[k].min(v[k]);
                    max[k] = max[k].max(v[k]);
                }
            }
        }
        let me = nodes.len();
        nodes.push(Node { min, max, index: first as u32, count: (end - first) as u32 });
        if end - first <= 4 {
            return me;
        }
        let ext = sub(max, min);
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] { 0 } else if ext[1] >= ext[2] { 1 } else { 2 };
        let centre = |t: &[V3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
        tris[first..end].sort_by(|a, b| centre(a).partial_cmp(&centre(b)).unwrap());
        let mid = (first + end) / 2;
        Self::split(tris, first, mid, nodes);
        let right = Self::split(tris, mid, end, nodes);
        nodes[me].index = right as u32;
        nodes[me].count = 0;
        me
    }

    /// Whether anything lies along `o + t d` for `t` in (0, `tmax`); the
    /// nearest hit's `t` when `nearest`.
    fn hit(&self, o: V3, d: V3, tmax: f32, nearest: bool) -> Option<f32> {
        self.hit_id(o, d, tmax, nearest).map(|(t, _)| t)
    }

    /// As `hit`, with the triangle hit.
    fn hit_id(&self, o: V3, d: V3, tmax: f32, nearest: bool) -> Option<(f32, usize)> {
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut best = tmax;
        let mut found = false;
        let mut which = 0usize;
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            let mut t0 = 0.0f32;
            let mut t1 = best;
            for k in 0..3 {
                let a = (node.min[k] - o[k]) * inv[k];
                let b = (node.max[k] - o[k]) * inv[k];
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
            if t0 > t1 {
                continue;
            }
            if node.count > 0 {
                for (k, tri) in self.tris[node.index as usize..(node.index + node.count) as usize].iter().enumerate() {
                    // Moller-Trumbore, both faces.
                    let e1 = sub(tri[1], tri[0]);
                    let e2 = sub(tri[2], tri[0]);
                    let p = cross(d, e2);
                    let det = dot(e1, p);
                    if det.abs() < 1e-12 {
                        continue;
                    }
                    let inv_det = 1.0 / det;
                    let s = sub(o, tri[0]);
                    let u = dot(s, p) * inv_det;
                    if !(0.0..=1.0).contains(&u) {
                        continue;
                    }
                    let q = cross(s, e1);
                    let v = dot(d, q) * inv_det;
                    if v < 0.0 || u + v > 1.0 {
                        continue;
                    }
                    let t = dot(e2, q) * inv_det;
                    if t > 1e-5 && t < best {
                        if !nearest {
                            return Some((t, node.index as usize + k));
                        }
                        best = t;
                        found = true;
                        which = node.index as usize + k;
                    }
                }
            } else {
                let me = stack[sp] as usize;
                stack[sp] = (me + 1) as u32;
                stack[sp + 1] = node.index;
                sp += 2;
            }
        }
        found.then_some((best, which))
    }
}

// --- sampling -----------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// An orthonormal frame around `n`.
fn frame(n: V3) -> (V3, V3) {
    let a = if n[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let t = norm(cross(a, n));
    (t, cross(n, t))
}

struct Sample {
    pixel: usize,
    p: V3,
    face: V3,
}

struct Settings {
    ao_radius: f32,
    ao_rays: usize,
    sun_rays: usize,
    sky_rays: usize,
    sun: V3,
}

/// (ao, sun visibility) for one texel.
fn bake(bvh: &Bvh, s: &Sample, cfg: &Settings, rng: &mut Rng) -> (f32, f32, f32) {
    // Off the surface along its own face, so the ray never meets the
    // triangle it starts on.
    let o = add(s.p, mul(s.face, 0.02));
    // The hemisphere is the face's own: CE's vertex normals are smoothed
    // across corners, and a tilted one sends rays into the surface (streaks
    // along every seam, varying vertex to vertex).
    let (t, b) = frame(s.face);
    let side = (cfg.ao_rays as f32).sqrt().ceil() as usize;
    let mut occluded = 0.0;
    let mut rays = 0;
    for i in 0..side {
        for j in 0..side {
            if rays == cfg.ao_rays {
                break;
            }
            rays += 1;
            // Cosine-weighted, stratified.
            let u1 = (i as f32 + rng.next()) / side as f32;
            let u2 = (j as f32 + rng.next()) / side as f32;
            let r = u1.sqrt();
            let phi = std::f32::consts::TAU * u2;
            let z = (1.0 - u1).max(0.0).sqrt();
            let d = norm(add(add(mul(t, r * phi.cos()), mul(b, r * phi.sin())), mul(s.face, z)));
            if dot(d, s.face) <= 0.0 {
                occluded += 1.0;
                continue;
            }
            if let Some(hit) = bvh.hit(o, d, cfg.ao_radius, true) {
                occluded += 1.0 - hit / cfg.ao_radius;
            }
        }
    }
    let ao = 1.0 - occluded / rays as f32;

    let mut lit = 0;
    if dot(s.face, cfg.sun) > 0.0 {
        let (st, sb) = frame(cfg.sun);
        let cone = 1.0f32.to_radians().tan();
        for _ in 0..cfg.sun_rays {
            let r = rng.next().sqrt() * cone;
            let phi = std::f32::consts::TAU * rng.next();
            let d = norm(add(cfg.sun, add(mul(st, r * phi.cos()), mul(sb, r * phi.sin()))));
            if bvh.hit(o, d, 1e5, false).is_none() {
                lit += 1;
            }
        }
    }
    // Sky visibility: cosine-weighted about the face, the share of rays that
    // leave the level at any distance.
    let mut open = 0;
    let (ft, fb) = frame(s.face);
    for _ in 0..cfg.sky_rays {
        let (u1, u2) = (rng.next(), rng.next());
        let r = u1.sqrt();
        let phi = std::f32::consts::TAU * u2;
        let z = (1.0 - u1).max(0.0).sqrt();
        let d = norm(add(add(mul(ft, r * phi.cos()), mul(fb, r * phi.sin())), mul(s.face, z)));
        if bvh.hit(o, d, 1e5, false).is_none() {
            open += 1;
        }
    }
    let sky = if cfg.sky_rays > 0 { open as f32 / cfg.sky_rays as f32 } else { 1.0 };
    (ao, lit as f32 / cfg.sun_rays as f32, sky)
}

struct Gi {
    rays: usize,
    sky: f32,
    albedo: f32,
}

/// `--gi`: (sky and one bounce, sun visibility, sky visibility) for one
/// texel. The sun is Unreal's, so it is not in the first value.
fn gi(bvh: &Bvh, s: &Sample, cfg: &Settings, g: &Gi, rng: &mut Rng) -> (f32, f32, f32) {
    let o = add(s.p, mul(s.face, 0.02));
    let (t, b) = frame(s.face);
    let side = (g.rays as f32).sqrt().ceil() as usize;
    let (mut open, mut bounce, mut rays) = (0usize, 0.0f32, 0usize);
    for i in 0..side {
        for j in 0..side {
            if rays == g.rays {
                break;
            }
            rays += 1;
            let u1 = (i as f32 + rng.next()) / side as f32;
            let u2 = (j as f32 + rng.next()) / side as f32;
            let r = u1.sqrt();
            let phi = std::f32::consts::TAU * u2;
            let z = (1.0 - u1).max(0.0).sqrt();
            let d = norm(add(add(mul(t, r * phi.cos()), mul(b, r * phi.sin())), mul(s.face, z)));
            match bvh.hit_id(o, d, 1e5, true) {
                None => open += 1,
                Some((dist, k)) => {
                    let tri = &bvh.tris[k];
                    let mut n = norm(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0])));
                    if dot(n, d) > 0.0 {
                        n = mul(n, -1.0);
                    }
                    let hp = add(add(o, mul(d, dist)), mul(n, 0.02));
                    // The surface hit: the sun where it reaches it, and the
                    // sky it faces (not traced: a second bounce's worth).
                    let mut light = g.sky * (0.5 + 0.5 * n[1]);
                    let c = dot(n, cfg.sun);
                    if c > 0.0 && bvh.hit(hp, cfg.sun, 1e5, false).is_none() {
                        light += c;
                    }
                    bounce += g.albedo * light;
                }
            }
        }
    }
    let sky = open as f32 / rays.max(1) as f32;
    let lit = if dot(s.face, cfg.sun) > 0.0 && bvh.hit(o, cfg.sun, 1e5, false).is_none() { 1.0 } else { 0.0 };
    (g.sky * sky + bounce / rays.max(1) as f32, lit, sky)
}

/// The covered texels' charts, 4-connected islands of a page, as alpha
/// values 1..=255 spread so that neighbouring charts differ; 0 is no chart.
fn chart_ids(have: &[bool], w: usize, h: usize) -> Vec<u8> {
    let mut label = vec![0u32; w * h];
    let mut next = 0u32;
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !have[start] || label[start] != 0 {
            continue;
        }
        next += 1;
        label[start] = next;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if have[j] && label[j] == 0 {
                    label[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 { visit(i - 1); }
            if x + 1 < w { visit(i + 1); }
            if y > 0 { visit(i - w); }
            if y + 1 < h { visit(i + w); }
        }
    }
    label
        .iter()
        .map(|&l| if l == 0 { 0 } else { (1 + (l.wrapping_mul(97) % 255)) as u8 })
        .collect()
}

/// One lightmap page, baked and not yet written.
struct Baked {
    page: usize,
    name: String,
    lw: usize,
    lh: usize,
    scale: usize,
    w: usize,
    h: usize,
    samples: Vec<Sample>,
    /// (pixel, ao, sun visibility), in `samples`' order.
    results: Vec<(usize, f32, f32)>,
    /// Sky visibility, in the same order.
    sky: Vec<f32>,
    secs: f32,
}

/// The corners' occlusion averaged over the surface around each texel, in
/// world space: a Gaussian out to `radius`, across facets and pages alike,
/// leaving out surfaces that face away (the far side of a thin wall). Traced
/// per texel, the occlusion steps at every fold of a low-poly cliff, and
/// texels of ~0.4 m against a 1 m radius drew a crease's darkest line as
/// teeth (Blood Gulch, 2026-10-05); CE smoothed its own shading over the
/// same facets. Only surfaces within 45 degrees of each other blend.
/// Returns the texels smoothed.
fn smooth_ao(baked: &mut [Baked], radius: f32, threads: usize) -> usize {
    let pts: Vec<(V3, V3, f32)> = baked
        .iter()
        .flat_map(|b| b.samples.iter().zip(&b.results).map(|(s, r)| (s.p, s.face, r.1)))
        .collect();
    let smoothed = world_blur(&pts, radius, threads);
    let mut k = 0;
    for b in baked.iter_mut() {
        for r in b.results.iter_mut() {
            r.1 = smoothed[k];
            k += 1;
        }
    }
    k
}

/// Each point's value averaged over the points around it in world space: a
/// Gaussian out to `radius`, over surfaces within 45 degrees of its own (so
/// a wall does not take a floor's values, nor the far side of a thin wall
/// its near side's), across facets and pages alike.
fn world_blur(pts: &[(V3, V3, f32)], radius: f32, threads: usize) -> Vec<f32> {
    use std::collections::HashMap;
    let key = |p: V3| ((p[0] / radius).floor() as i32, (p[1] / radius).floor() as i32, (p[2] / radius).floor() as i32);
    let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
    for (i, pt) in pts.iter().enumerate() {
        grid.entry(key(pt.0)).or_default().push(i as u32);
    }
    let two_sigma2 = 2.0 * (radius * 0.5) * (radius * 0.5);
    let chunk = pts.len().div_ceil(threads.max(1)).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..pts.len())
            .collect::<Vec<_>>()
            .chunks(chunk)
            .map(|part| {
                let part = part.to_vec();
                let grid = &grid;
                scope.spawn(move || {
                    part.iter()
                        .map(|&i| {
                            let (p, n, own) = pts[i];
                            let (kx, ky, kz) = key(p);
                            let (mut sum, mut wsum) = (0.0f32, 0.0f32);
                            for dx in -1..=1 {
                                for dy in -1..=1 {
                                    for dz in -1..=1 {
                                        let Some(cell) = grid.get(&(kx + dx, ky + dy, kz + dz)) else { continue };
                                        let step = (cell.len() / 64).max(1);
                                        for &j in cell.iter().step_by(step) {
                                            let (q, m, v) = pts[j as usize];
                                            let d = sub(q, p);
                                            let d2 = dot(d, d);
                                            if d2 > radius * radius || dot(m, n) < 0.707 {
                                                continue;
                                            }
                                            let wt = (-d2 / two_sigma2).exp();
                                            sum += wt * v;
                                            wsum += wt;
                                        }
                                    }
                                }
                            }
                            if wsum > 0.0 { sum / wsum } else { own }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}


fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The cooked lightmap texture's name for a page stem, as
/// `tools/level/ce_material_spec.py`'s `asset_name` makes it: `T_`, anything
/// outside `[A-Za-z0-9_]` as `_`, and a trailing `_<digits>` as `_n<digits>`
/// (Unreal would read it as an FName instance number).
fn asset_name(stem: &str) -> String {
    let name: String = format!("T_{stem}")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    match name.rsplit_once('_') {
        Some((head, digits)) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{head}_n{digits}")
        }
        _ => name,
    }
}

fn read_png_size(path: &Path) -> Option<(usize, usize)> {
    let decoder = png::Decoder::new(std::fs::File::open(path).ok()?);
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    Some((info.width as usize, info.height as usize))
}

fn parse_lm_index(name: &str) -> Option<usize> {
    let (_, tail) = name.rsplit_once("__lm")?;
    let digits = tail.split("__bsp").next()?;
    digits.parse::<usize>().ok()
}

fn resolve_receiver_page(
    mat: &serde_json::Value,
    stem: &str,
    named: &[String],
    page_by_stem: &mut std::collections::HashMap<String, usize>,
    page_names: &mut std::collections::BTreeMap<usize, String>,
) -> Option<usize> {
    let local_page = parse_lm_index(mat["name"].as_str()?)?;
    let tex_stem = mat["extras"]["halo"]["lightmap_texture"]
        .as_str()
        .filter(|s| !s.is_empty())
        .and_then(|s| Path::new(s).file_stem())
        .and_then(|s| s.to_str())
        .map(str::to_string);
    if let Some(tex_stem) = tex_stem {
        if let Some(&idx) = page_by_stem.get(&tex_stem) {
            return Some(idx);
        }
        let idx = if named.is_empty() && !page_names.contains_key(&local_page) {
            local_page
        } else {
            page_names.keys().next_back().map_or(0, |k| k + 1)
        };
        page_by_stem.insert(tex_stem.clone(), idx);
        page_names.insert(idx, tex_stem);
        return Some(idx);
    }
    let fallback_name = named
        .get(local_page)
        .filter(|n| !n.is_empty())
        .cloned()
        .unwrap_or_else(|| if local_page == 0 { stem.to_string() } else { format!("{stem}_{local_page}") });
    if let Some(&idx) = page_by_stem.get(&fallback_name) {
        return Some(idx);
    }
    let idx = if !page_names.contains_key(&local_page) {
        local_page
    } else {
        page_names.keys().next_back().map_or(0, |k| k + 1)
    };
    page_by_stem.insert(fallback_name.clone(), idx);
    page_names.insert(idx, fallback_name);
    Some(idx)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: lightmap_bake <scene.gltf> <lightmap page 0.png> <out dir> [options]");
        std::process::exit(2);
    }
    let gltf = Gltf::load(Path::new(&args[1]));
    let page0 = PathBuf::from(&args[2]);
    let out = PathBuf::from(&args[3]);
    std::fs::create_dir_all(&out).expect("out dir");
    let stem = page0.file_stem().unwrap().to_string_lossy().to_string();
    let dir = page0.parent().unwrap().to_path_buf();
    // `--pages a.png,b.png,...` names page N's file outright (beside page
    // 0), for a staging whose pages do not follow the `<stem>_N` pattern:
    // Halo 3's are h3_flat_light, h3_lightmap_0 and h3_vertex_light, and
    // multi-BSP maps also emit per-BSP pages such as h4_lightmap_1 or
    // h3_flat_light_1.
    let named: Vec<String> = args
        .iter()
        .position(|a| a == "--pages")
        .and_then(|i| args.get(i + 1))
        .map(|l| l.split(',').map(|f| Path::new(f.trim()).file_stem().unwrap_or_default().to_string_lossy().to_string()).collect())
        .unwrap_or_default();
    let mut page_by_stem = std::collections::HashMap::new();
    let mut page_names = std::collections::BTreeMap::new();
    for (i, n) in named.iter().enumerate() {
        if !n.is_empty() {
            page_by_stem.entry(n.clone()).or_insert(i);
            page_names.entry(i).or_insert_with(|| n.clone());
        }
    }
    let max_size: usize = arg(&args, "--max-size", 2048);
    let max_scale: usize = arg(&args, "--max-scale", 16);
    // Every core by default: the trace is most of a conversion's time.
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(6);
    let threads: usize = arg(&args, "--threads", cores).max(1);
    // `--sun-mask-only`: no trace and no bake pages, only the sun mask, from
    // the pages in `--sun-mask-pages` (default: page 0's folder) at whatever
    // size they are (sharpen_lightmap.py's, at the bake's resolution).
    let mask_only = args.iter().any(|a| a == "--sun-mask-only");
    let force_cpu = args.iter().any(|a| a == "--cpu");
    let mask_pages: Option<PathBuf> =
        args.iter().position(|a| a == "--sun-mask-pages").and_then(|i| args.get(i + 1)).map(PathBuf::from);

    // Every triangle occludes; the ones on a lightmap page are also baked.
    struct Receiver {
        page: usize,
        p: [V3; 3],
        n: [V3; 3],
        uv: [[f32; 2]; 3],
    }
    let mut tris = Vec::new();
    let mut receivers = Vec::new();
    let mut sun_sum = [0.0f32; 3];
    // The box over every position, as mesh_rewrite bounds the mesh: the
    // spawned terrain sits at its centre (SunMask's frame).
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for mesh in gltf.doc["meshes"].as_array().unwrap() {
        for prim in mesh["primitives"].as_array().unwrap() {
            let at = &prim["attributes"];
            let pos = gltf.floats(at["POSITION"].as_u64().unwrap() as usize, 3);
            for v in pos.chunks_exact(3) {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            let nrm = at["NORMAL"].as_u64().map(|i| gltf.floats(i as usize, 3));
            let idx = gltf.indices(prim["indices"].as_u64().unwrap() as usize);
            let v = |i: u32| -> V3 { let i = i as usize * 3; [pos[i], pos[i + 1], pos[i + 2]] };
            let page = prim["material"]
                .as_u64()
                .and_then(|m| gltf.doc["materials"].get(m as usize))
                .and_then(|mat| resolve_receiver_page(mat, &stem, &named, &mut page_by_stem, &mut page_names));
            let uv1 = at["TEXCOORD_1"].as_u64().map(|i| gltf.floats(i as usize, 2));
            if let (Some(inc), Some(n)) = (at["_INCIDENT"].as_u64(), &nrm) {
                let inc = gltf.floats(inc as usize, 3);
                for i in 0..pos.len() / 3 {
                    let d = [inc[i * 3], inc[i * 3 + 1], inc[i * 3 + 2]];
                    if n[i * 3 + 1] > 0.95 && dot(d, d).sqrt() > 0.5 {
                        sun_sum = add(sun_sum, d);
                    }
                }
            }
            for t in idx.chunks_exact(3) {
                let p = [v(t[0]), v(t[1]), v(t[2])];
                tris.push(p);
                if let (Some(page), Some(uv1), Some(n)) = (page, &uv1, &nrm) {
                    let nv = |i: u32| -> V3 { let i = i as usize * 3; [n[i], n[i + 1], n[i + 2]] };
                    let uv = |i: u32| -> [f32; 2] { let i = i as usize * 2; [uv1[i], uv1[i + 1]] };
                    receivers.push(Receiver {
                        page,
                        p,
                        n: [nv(t[0]), nv(t[1]), nv(t[2])],
                        uv: [uv(t[0]), uv(t[1]), uv(t[2])],
                    });
                }
            }
        }
    }
    // `--sun x,y,z`: the direction towards the sun in glTF space (metres, y
    // up), e.g. from the sky tag's own sun. Without it, the lightmap
    // vertices' incident directions over flat ground, which blend the sun
    // with the sky's fill and sit far too steep (Danger Canyon 87 against
    // the sky tag's 35 degrees, 2026-10-07).
    let sun = match args.iter().position(|a| a == "--sun").and_then(|i| args.get(i + 1)) {
        Some(v) => {
            let c: Vec<f32> = v.split(',').map(|x| x.trim().parse().expect("--sun x,y,z")).collect();
            assert!(c.len() == 3, "--sun takes x,y,z");
            norm([c[0], c[1], c[2]])
        }
        None => norm(sun_sum),
    };
    println!("{} triangle(s), {} on lightmap pages; sun (towards) {:?}", tris.len(), receivers.len(), sun);
    let cfg = Settings {
        ao_radius: arg(&args, "--ao-radius", 1.0),
        ao_rays: arg(&args, "--ao-rays", 48),
        sun_rays: arg(&args, "--sun-rays", 8),
        sky_rays: arg(&args, "--sky-rays", 128),
        sun,
    };
    #[cfg(feature = "gpu")]
    let gpu = if mask_only || force_cpu {
        None
    } else {
        match gpu_rt::Gpu::new(&tris) {
            Ok(g) => {
                println!("lightmap_bake: rays on {}", g.name);
                Some(g)
            }
            Err(e) => {
                println!("lightmap_bake: CPU fallback ({e})");
                None
            }
        }
    };
    #[cfg(not(feature = "gpu"))]
    let gpu: Option<()> = {
        let _ = force_cpu;
        None
    };
    let bvh = if mask_only || gpu.is_some() {
        None
    } else {
        Some(Bvh::build(tris))
    };

    let mut pages: Vec<usize> = receivers.iter().map(|r| r.page).collect();
    pages.sort();
    pages.dedup();
    let gi_mode = args.iter().any(|a| a == "--gi");
    let gi_cfg = Gi {
        rays: arg(&args, "--gi-rays", 128),
        sky: arg(&args, "--gi-sky", 0.35),
        albedo: arg(&args, "--gi-albedo", 0.4),
    };
    let gi_texel: f32 = arg(&args, "--gi-texel", 0.0);
    if let Some(list) = args.iter().position(|a| a == "--gi-pages").and_then(|i| args.get(i + 1)) {
        let keep: Vec<usize> = list.split(',').map(|x| x.trim().parse().expect("--gi-pages 1,2,3")).collect();
        pages.retain(|p| keep.contains(p));
    }
    let mut baked = Vec::new();
    for page in pages {
        let name = page_names
            .get(&page)
            .cloned()
            .unwrap_or_else(|| if page == 0 { stem.clone() } else { format!("{stem}_{page}") });
        let Some((lw, lh)) = read_png_size(&dir.join(format!("{name}.png"))) else {
            println!("page {page}: no {name}.png, skipped");
            continue;
        };
        let mut scale = (max_size / lw.max(lh)).clamp(1, max_scale);
        if gi_mode && gi_texel > 0.0 {
            // The page's own texel size on its surface (area over UV area).
            let (mut area, mut uv_area) = (0.0f64, 0.0f64);
            for r in receivers.iter().filter(|r| r.page == page) {
                let c = cross(sub(r.p[1], r.p[0]), sub(r.p[2], r.p[0]));
                area += 0.5 * dot(c, c).sqrt() as f64;
                let a = [r.uv[1][0] - r.uv[0][0], r.uv[1][1] - r.uv[0][1]];
                let b2 = [r.uv[2][0] - r.uv[0][0], r.uv[2][1] - r.uv[0][1]];
                uv_area += 0.5 * (a[0] * b2[1] - a[1] * b2[0]).abs() as f64;
            }
            let texel = if uv_area > 0.0 { (area / (uv_area * (lw * lh) as f64)).sqrt() as f32 } else { 0.0 };
            scale = ((texel / gi_texel).ceil() as usize).clamp(1, (max_size / lw.max(lh)).max(1));
        }
        let (w, h) = (lw * scale, lh * scale);

        // Rasterise the page's triangles in UV space, one sample per texel
        // centre they cover.
        let mut taken = vec![false; w * h];
        let mut samples = Vec::new();
        for r in receivers.iter().filter(|r| r.page == page) {
            let px: Vec<[f32; 2]> = r.uv.iter().map(|uv| [uv[0] * w as f32, uv[1] * h as f32]).collect();
            let area = (px[1][0] - px[0][0]) * (px[2][1] - px[0][1]) - (px[2][0] - px[0][0]) * (px[1][1] - px[0][1]);
            if area.abs() < 1e-12 {
                continue;
            }
            let face0 = norm(cross(sub(r.p[1], r.p[0]), sub(r.p[2], r.p[0])));
            let avg = add(add(r.n[0], r.n[1]), r.n[2]);
            let face = if dot(face0, avg) < 0.0 { mul(face0, -1.0) } else { face0 };
            let x0 = px.iter().map(|p| p[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let x1 = (px.iter().map(|p| p[0]).fold(f32::MIN, f32::max).ceil() as usize).min(w);
            let y0 = px.iter().map(|p| p[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let y1 = (px.iter().map(|p| p[1]).fold(f32::MIN, f32::max).ceil() as usize).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((px[1][0] - cx) * (px[2][1] - cy) - (px[2][0] - cx) * (px[1][1] - cy)) / area;
                    let w1 = ((px[2][0] - cx) * (px[0][1] - cy) - (px[0][0] - cx) * (px[2][1] - cy)) / area;
                    let w2 = 1.0 - w0 - w1;
                    let e = -1e-4;
                    if w0 < e || w1 < e || w2 < e || taken[y * w + x] {
                        continue;
                    }
                    taken[y * w + x] = true;
                    let p = add(add(mul(r.p[0], w0), mul(r.p[1], w1)), mul(r.p[2], w2));
                    samples.push(Sample { pixel: y * w + x, p, face });
                }
            }
        }

        let started = std::time::Instant::now();
        if mask_only {
            baked.push(Baked { page, name, lw, lh, scale, w, h, samples, results: Vec::new(), sky: Vec::new(), secs: 0.0 });
            continue;
        }
        #[cfg(feature = "gpu")]
        let gpu_full = gpu.as_ref().map(|g| g.trace_samples(&samples, page, &cfg, &gi_cfg, gi_mode));
        #[cfg(not(feature = "gpu"))]
        let gpu_full: Option<Result<Vec<(usize, f32, f32, f32)>, String>> = None;
        let full: Vec<(usize, f32, f32, f32)> = match gpu_full {
            Some(res) => res.expect("GPU ray trace"),
            None => {
                let bvh = bvh.as_ref().expect("CPU BVH");
                // Small batches handed out as threads come free: texels in open
                // ground trace far faster than ones in a corner, so equal shares
                // left most threads idle waiting on the slowest. Each texel seeds
                // its own stream, so the result does not depend on who traced it.
                let batch = 256;
                let next = std::sync::atomic::AtomicUsize::new(0);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = (0..threads)
                        .map(|_| {
                            let cfg = &cfg;
                            let gi_cfg = &gi_cfg;
                            let samples = &samples;
                            let next = &next;
                            scope.spawn(move || {
                                let mut done = Vec::new();
                                loop {
                                    let start = next.fetch_add(batch, std::sync::atomic::Ordering::Relaxed);
                                    if start >= samples.len() {
                                        break;
                                    }
                                    let part = &samples[start..(start + batch).min(samples.len())];
                                    done.extend(part.iter().enumerate()
                                    .map(|(i, s)| {
                                        // Seeded per texel, so neighbours never share
                                        // a run of the sequence.
                                        let mut seed = (s.pixel as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                                            ^ ((page as u64) << 48);
                                        seed ^= seed >> 31;
                                        let mut rng = Rng(seed | 1);
                                        let (ao, vis, sky) = if gi_mode {
                                            let mut rng = Rng((seed ^ 0xD1B5_4A32_D192_ED03) | 1);
                                            gi(bvh, s, cfg, gi_cfg, &mut rng)
                                        } else {
                                            bake(bvh, s, cfg, &mut rng)
                                        };
                                        (start + i, (s.pixel, ao, vis, sky))
                                    }));
                                }
                                done
                            })
                        })
                        .collect();
                    // Back in sample order, as the rest reads them.
                    let mut all: Vec<(usize, (usize, f32, f32, f32))> =
                        handles.into_iter().flat_map(|h| h.join().unwrap()).collect();
                    all.sort_unstable_by_key(|r| r.0);
                    all.into_iter().map(|r| r.1).collect()
                })
            }
        };
        let results: Vec<(usize, f32, f32)> = full.iter().map(|r| (r.0, r.1, r.2)).collect();
        let sky: Vec<f32> = full.iter().map(|r| r.3).collect();
        baked.push(Baked { page, name, lw, lh, scale, w, h, samples, results, sky, secs: started.elapsed().as_secs_f32() });
    }

    // Off by default: smoothed over the AO radius, a wall's foot lost the
    // darkness it had and drew dashes (Blood Gulch, 2026-10-06), and the
    // knee and the masters' 3 x 3 tent already take the cliffs' facets out.
    // B is the sky visibility itself, smoothed against the rays' noise
    // (`--sky-fine`). The masters tell a coarse lightmap's sun leak (an open
    // face) from lamp light (an interior) by it.
    if cfg.sky_rays > 0 && !mask_only {
        let pts: Vec<(V3, V3, f32)> = baked
            .iter()
            .flat_map(|b| b.samples.iter().zip(&b.sky).map(|(s, &v)| (s.p, s.face, v)))
            .collect();
        let smooth = world_blur(&pts, arg(&args, "--sky-fine", 0.5), threads);
        let mut k = 0;
        for b in baked.iter_mut() {
            for v in b.sky.iter_mut() {
                *v = smooth[k];
                k += 1;
            }
        }
    }
    // `--gi`: the light smoothed over the surface around each texel against
    // the rays' noise, then scaled so its `--gi-ref` quantile is 1.
    if gi_mode && !mask_only {
        let pts: Vec<(V3, V3, f32)> = baked
            .iter()
            .flat_map(|b| b.samples.iter().zip(&b.results).map(|(s, r)| (s.p, s.face, r.1)))
            .collect();
        let smooth = world_blur(&pts, arg(&args, "--gi-smooth", 0.3), threads);
        let mut sorted = smooth.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let q: f32 = arg(&args, "--gi-ref", 0.95);
        let reference = sorted.get(((sorted.len() as f32 - 1.0) * q) as usize).copied().unwrap_or(1.0).max(1e-4);
        let floor: f32 = arg(&args, "--gi-floor", 0.0);
        let mut k = 0;
        for b in baked.iter_mut() {
            for r in b.results.iter_mut() {
                r.1 = floor + (1.0 - floor) * (smooth[k] / reference).min(1.0);
                k += 1;
            }
        }
        println!("gi: {} texel(s), the {q} quantile {reference:.3} -> 1, floor {floor}", sorted.len());
    }
    let ao_smooth: f32 = if gi_mode { 0.0 } else { arg(&args, "--ao-smooth", 0.0) };
    if ao_smooth > 0.0 {
        let started = std::time::Instant::now();
        let n = smooth_ao(&mut baked, ao_smooth, threads);
        println!("ao smoothed over {ao_smooth} across {n} texel(s), {:.1}s", started.elapsed().as_secs_f32());
    }
    // The knee: occlusion down to it counts as open. A mild fold between two
    // facets of a cliff (20-40 degrees) occludes 10-20% at its edge, which the
    // masters' corner strength turned into a dark line along every fold, the
    // cliffs drawn as their triangles; CE never darkened those. Corners that
    // close in (a wall's foot, a crevice) go well below it and keep theirs.
    // Past the knee, `--ao-curve` takes real corners back down to the
    // darkness they had before it (the knee alone lightened a wall's foot
    // from 0.5 to 0.59): (0.5 / 0.85)^1.3 = 0.50.
    let ao_knee: f32 = arg(&args, "--ao-knee", 0.85);
    let ao_curve: f32 = arg(&args, "--ao-curve", 1.3);
    if ao_knee > 0.0 && ao_knee < 1.0 && !gi_mode {
        for b in baked.iter_mut() {
            for r in b.results.iter_mut() {
                r.1 = (r.1 / ao_knee).min(1.0).powf(ao_curve);
            }
        }
    }

    // The sun's visibility from the lightmap solver (`<page>_sunvis.png`
    // beside the pages, `mjolnir level lightmaps`): the same rays that lit
    // the page, antialiased over its supersamples, so the masters' Unreal
    // sun share and the lightmap's shadow share one edge. Our own trace is
    // a hard per-texel test, and its stair-stepped edge against the shadow
    // proxy's darkened a sliver twice (Blood Gulch base roof, 2026-10-08).
    for b in baked.iter_mut().filter(|_| !mask_only && !gi_mode) {
        let file = dir.join(format!("{}_sunvis.png", b.name));
        let Some((sw, rgb)) = read_png_rgb(&file) else { continue };
        let sh = rgb.len() / 3 / sw.max(1);
        if sw == 0 || sh == 0 {
            continue;
        }
        let at = |x: usize, y: usize| rgb[(y.min(sh - 1) * sw + x.min(sw - 1)) * 3] as f32 / 255.0;
        for r in b.results.iter_mut() {
            let (x, y) = (r.0 % b.w, r.0 / b.w);
            let u = (x as f32 + 0.5) / b.w as f32 * sw as f32 - 0.5;
            let v = (y as f32 + 0.5) / b.h as f32 * sh as f32 - 0.5;
            let (x0, y0) = (u.floor().max(0.0) as usize, v.floor().max(0.0) as usize);
            let (fx, fy) = ((u - x0 as f32).clamp(0.0, 1.0), (v - y0 as f32).clamp(0.0, 1.0));
            let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
            let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
            r.2 = top * (1.0 - fy) + bottom * fy;
        }
        println!("page {}: sun visibility from {}", b.page, file.display());
    }

    for b in baked.iter().filter(|_| !mask_only) {
        let Baked { page, ref name, lw, lh, scale, w, h, ref results, secs, .. } = *b;
        let detail = &b.sky;

        // RGBA, then dilate covered texels outwards so bilinear filtering at
        // a chart's edge never reads an empty texel. A: the texel's chart,
        // so the masters' filters stay inside it (chart_ids).
        let mut rgba = vec![0u8; w * h * 4];
        let mut have = vec![false; w * h];
        for (k, (pixel, ao, vis)) in results.iter().enumerate() {
            let at = pixel * 4;
            rgba[at] = (ao.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[at + 1] = (vis.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba[at + 2] = (detail[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            have[*pixel] = true;
        }
        let ids = chart_ids(&have, w, h);
        for i in 0..w * h {
            rgba[i * 4 + 3] = ids[i];
        }
        // Bilinear filtering reaches one texel past a chart, the masters'
        // 3 x 3 filters a few more: a gutter texel takes one chart's values
        // only (the first neighbour's), never an average of two charts.
        for _ in 0..6 {
            let prev = have.clone();
            let src = rgba.clone();
            for y in 0..h {
                for x in 0..w {
                    if prev[y * w + x] {
                        continue;
                    }
                    let (mut r, mut g, mut bl, mut n, mut id) = (0u32, 0u32, 0u32, 0u32, 0u8);
                    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let q = ny as usize * w + nx as usize;
                        if prev[q] && (n == 0 || src[q * 4 + 3] == id) {
                            id = src[q * 4 + 3];
                            r += src[q * 4] as u32;
                            g += src[q * 4 + 1] as u32;
                            bl += src[q * 4 + 2] as u32;
                            n += 1;
                        }
                    }
                    if n > 0 {
                        let at = (y * w + x) * 4;
                        rgba[at] = (r / n) as u8;
                        rgba[at + 1] = (g / n) as u8;
                        rgba[at + 2] = (bl / n) as u8;
                        rgba[at + 3] = id;
                        have[y * w + x] = true;
                    }
                }
            }
        }
        for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
            if !have[i] {
                // Open, sunlit, CE's sky: and chart 0, which no chart is.
                px.copy_from_slice(&[255, 255, 255, 0]);
            }
        }

        let file = out.join(format!("{}{}.png", asset_name(&name), if gi_mode { "_gi" } else { "" }));
        let mut enc = png::Encoder::new(std::fs::File::create(&file).expect("create png"), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        let mean = |k: usize| {
            results.iter().map(|r| if k == 0 { r.1 } else { r.2 }).sum::<f32>() / results.len().max(1) as f32
        };
        println!(
            "page {page:2} {lw}x{lh} -> {w}x{h} (x{scale}): {} texel(s), ao {:.2}, sun {:.2}, {:.1}s -> {}",
            results.len(),
            mean(0),
            mean(1),
            secs,
            file.display()
        );
    }

    let cell: f32 = if gi_mode { 0.0 } else { arg(&args, "--sun-mask-cell", 1.0) };
    if cell > 0.0 {
        let centre = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
        sun_mask(&baked, mask_pages.as_deref().unwrap_or(&dir), &out, &asset_name(&stem), centre, cell);
    }
}

/// CE's light seen from above (`<stem>_sunmask.png` and `.json`): per cell
/// of `cell` metres, the lightmap's luminance on the topmost surface that
/// faces up, in R (gamma space, as the lightmap holds it), G 255 where a
/// surface covered the cell or its neighbours filled it. The JSON places it
/// in Unreal centimetres, x and y relative to the spawned terrain (the box
/// centre: glTF (x, y, z) is Unreal (x, z, y) times 100). MJOLNIRLevelLoader
/// puts it on the level's sun as a light function, so the sun leaves alone
/// what CE drew in shade: its lightmaps hold shadows metres wide and soft,
/// which the traced geometry knows nothing of, and a player in Blood Gulch's
/// side passages stood in full sun on ground CE had dark (2026-10-05).
fn sun_mask(baked: &[Baked], dir: &Path, out: &Path, stem: &str, centre: V3, cell: f32) {
    let mut cm = cell * 100.0;
    let mut pts: Vec<(f32, f32, f32, f32)> = Vec::new();
    for b in baked {
        let file = dir.join(format!("{}.png", b.name));
        let Some((lw, rgb)) = read_png_rgb(&file) else {
            println!("sun mask: no {}, page {} left out", file.display(), b.page);
            continue;
        };
        // The page at its own size: CE's, or a sharpened one at the bake's.
        let lh = rgb.len() / 3 / lw.max(1);
        for s in &b.samples {
            if s.face[1] < 0.3 {
                continue;
            }
            let (x, y) = (s.pixel % b.w, s.pixel / b.w);
            let (lx, ly) = ((x * lw / b.w).min(lw - 1), (y * lh / b.h).min(lh - 1));
            let at = (ly * lw + lx) * 3;
            let l = (0.2126 * rgb[at] as f32 + 0.7152 * rgb[at + 1] as f32 + 0.0722 * rgb[at + 2] as f32) / 255.0;
            pts.push((
                (s.p[0] - centre[0]) * 100.0,
                (s.p[2] - centre[2]) * 100.0,
                (s.p[1] - centre[1]) * 100.0,
                l,
            ));
        }
    }
    if pts.is_empty() {
        println!("sun mask: no up-facing surface, none written");
        return;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &pts {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    const MAX_SUNMASK_DIM: f32 = 2048.0;
    let span = (x1 - x0).max(y1 - y0);
    if span / cm > MAX_SUNMASK_DIM {
        cm = (span / MAX_SUNMASK_DIM).ceil();
    }
    let (w, h) = (((x1 - x0) / cm).ceil() as usize + 1, ((y1 - y0) / cm).ceil() as usize + 1);
    let mut top = vec![(f32::MIN, 1.0f32); w * h];
    for p in &pts {
        let (ix, iy) = (((p.0 - x0) / cm) as usize, ((p.1 - y0) / cm) as usize);
        let c = &mut top[iy * w + ix];
        if p.2 > c.0 {
            *c = (p.2, p.3);
        }
    }
    let mut have: Vec<bool> = top.iter().map(|c| c.0 > f32::MIN).collect();
    let mut l: Vec<f32> = top.iter().map(|c| c.1).collect();
    // Gaps between samples (a cell finer than a texel, steep ground) take
    // their neighbours' light.
    for _ in 0..3 {
        let (prev, src) = (have.clone(), l.clone());
        for y in 0..h {
            for x in 0..w {
                if prev[y * w + x] {
                    continue;
                }
                let (mut sum, mut n) = (0.0, 0);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && prev[ny as usize * w + nx as usize] {
                        sum += src[ny as usize * w + nx as usize];
                        n += 1;
                    }
                }
                if n > 0 {
                    l[y * w + x] = sum / n as f32;
                    have[y * w + x] = true;
                }
            }
        }
    }
    let mut rgba = vec![0u8; w * h * 4];
    for i in 0..w * h {
        rgba[i * 4] = (l[i].clamp(0.0, 1.0) * 255.0).round() as u8;
        rgba[i * 4 + 1] = if have[i] { 255 } else { 0 };
        rgba[i * 4 + 3] = 255;
    }
    let png_file = out.join(format!("{stem}_sunmask.png"));
    let mut enc = png::Encoder::new(std::fs::File::create(&png_file).expect("create png"), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    let json = format!(
        "{{
  \"cell_cm\": {cm},
  \"width\": {w},
  \"height\": {h},
  \"min\": [{x0:.1}, {y0:.1}]
}}
"
    );
    std::fs::write(out.join(format!("{stem}_sunmask.json")), json).expect("write json");
    println!("sun mask {w}x{h} at {cell} m from {} surface texel(s) -> {}", pts.len(), png_file.display());
}

fn read_png_rgb(path: &Path) -> Option<(usize, Vec<u8>)> {
    let decoder = png::Decoder::new(std::fs::File::open(path).ok()?);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        _ => return None,
    };
    if info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in buf[..w * h * ch].chunks_exact(ch) {
        match ch {
            1 | 2 => rgb.extend_from_slice(&[px[0], px[0], px[0]]),
            _ => rgb.extend_from_slice(&px[..3]),
        }
    }
    Some((w, rgb))
}

#[cfg(feature = "gpu")]
mod gpu_rt {
    use super::{cross, norm, sub, Gi, Sample, Settings, V3};
    use wgpu::util::DeviceExt;

    const CHUNK: usize = 65536;

    #[repr(C)]
    #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
    struct GpuSample {
        px: f32,
        py: f32,
        pz: f32,
        seed_lo: u32,
        fx: f32,
        fy: f32,
        fz: f32,
        seed_hi: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
    struct Params {
        count: u32,
        ao_rays: u32,
        ao_side: u32,
        sun_rays: u32,
        sky_rays: u32,
        gi_rays: u32,
        gi_side: u32,
        mode: u32,
        sun_x: f32,
        sun_y: f32,
        sun_z: f32,
        ao_radius: f32,
        sun_cone: f32,
        gi_sky: f32,
        gi_albedo: f32,
        pad: u32,
    }

    pub struct Gpu {
        device: wgpu::Device,
        queue: wgpu::Queue,
        pub name: String,
        pipeline: wgpu::ComputePipeline,
        bind_group_base: wgpu::BindGroup,
        samples_buf: wgpu::Buffer,
        out_buf: wgpu::Buffer,
        readback_buf: wgpu::Buffer,
        params_buf: wgpu::Buffer,
        _blas: wgpu::Blas,
        _tlas: wgpu::Tlas,
    }

    const SHADER: &str = r#"
enable wgpu_ray_query;

struct GpuSample {
    px: f32,
    py: f32,
    pz: f32,
    seed_lo: u32,
    fx: f32,
    fy: f32,
    fz: f32,
    seed_hi: u32,
}

struct Params {
    count: u32,
    ao_rays: u32,
    ao_side: u32,
    sun_rays: u32,
    sky_rays: u32,
    gi_rays: u32,
    gi_side: u32,
    mode: u32,
    sun_x: f32,
    sun_y: f32,
    sun_z: f32,
    ao_radius: f32,
    sun_cone: f32,
    gi_sky: f32,
    gi_albedo: f32,
    pad: u32,
}

@group(0) @binding(0) var bvh_tlas: acceleration_structure;
@group(0) @binding(1) var<storage, read> tri_normals: array<vec4f>;
@group(0) @binding(2) var<storage, read> samples: array<GpuSample>;
@group(0) @binding(3) var<storage, read_write> results: array<vec4f>;
@group(0) @binding(4) var<uniform> params: Params;

const TAU: f32 = 6.283185307179586;

fn norm3(a: vec3f) -> vec3f {
    let l = length(a);
    return select(vec3f(0.0, 1.0, 0.0), a * (1.0 / l), l > 1e-12);
}

struct Basis {
    t: vec3f,
    b: vec3f,
}

fn make_frame(n: vec3f) -> Basis {
    let a = select(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), abs(n.x) > 0.9);
    let t = norm3(cross(a, n));
    return Basis(t, cross(n, t));
}

fn shl64(v: vec2<u32>, k: u32) -> vec2<u32> {
    return vec2<u32>(v.x << k, (v.y << k) | (v.x >> (32u - k)));
}

fn shr64(v: vec2<u32>, k: u32) -> vec2<u32> {
    return vec2<u32>((v.x >> k) | (v.y << (32u - k)), v.y >> k);
}

fn rng_next(st: ptr<function, vec2<u32>>) -> f32 {
    var x = *st;
    x = x ^ shl64(x, 13u);
    x = x ^ shr64(x, 7u);
    x = x ^ shl64(x, 17u);
    *st = x;
    return f32(x.y >> 8u) / 16777216.0;
}

struct Hit {
    found: bool,
    t: f32,
    prim: u32,
}

fn trace_closest(o: vec3f, d: vec3f, tmax: f32) -> Hit {
    if (tmax <= 1e-5) {
        return Hit(false, tmax, 0u);
    }
    var rq: ray_query;
    rayQueryInitialize(&rq, bvh_tlas, RayDesc(0u, 0xFFu, 1e-5, tmax, o, d));
    while (rayQueryProceed(&rq)) {}
    let inter = rayQueryGetCommittedIntersection(&rq);
    if (inter.kind == RAY_QUERY_INTERSECTION_NONE) {
        return Hit(false, tmax, 0u);
    }
    return Hit(true, inter.t, inter.primitive_index);
}

fn trace_any(o: vec3f, d: vec3f, tmax: f32) -> bool {
    if (tmax <= 1e-5) {
        return false;
    }
    var rq: ray_query;
    rayQueryInitialize(&rq, bvh_tlas, RayDesc(RAY_FLAG_TERMINATE_ON_FIRST_HIT, 0xFFu, 1e-5, tmax, o, d));
    while (rayQueryProceed(&rq)) {}
    return rayQueryGetCommittedIntersection(&rq).kind != RAY_QUERY_INTERSECTION_NONE;
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wg: vec3u, @builtin(num_workgroups) groups: vec3u, @builtin(local_invocation_index) lane: u32) {
    let idx = (wg.y * groups.x + wg.x) * 64u + lane;
    if (idx >= params.count) {
        return;
    }
    let s = samples[idx];
    let p = vec3f(s.px, s.py, s.pz);
    let face = vec3f(s.fx, s.fy, s.fz);
    let o = p + face * 0.02;
    let sun = vec3f(params.sun_x, params.sun_y, params.sun_z);
    let fb = make_frame(face);
    var rng = vec2<u32>(s.seed_lo, s.seed_hi);

    if (params.mode == 1u) {
        var open = 0u;
        var bounce = 0.0;
        var rays = 0u;
        let side = params.gi_side;
        for (var i = 0u; i < side; i++) {
            for (var j = 0u; j < side; j++) {
                if (rays == params.gi_rays) {
                    break;
                }
                rays++;
                let u1 = (f32(i) + rng_next(&rng)) / f32(side);
                let u2 = (f32(j) + rng_next(&rng)) / f32(side);
                let r = sqrt(u1);
                let phi = TAU * u2;
                let z = sqrt(max(1.0 - u1, 0.0));
                let d = norm3(fb.t * (r * cos(phi)) + fb.b * (r * sin(phi)) + face * z);
                let h = trace_closest(o, d, 1e5);
                if (!h.found) {
                    open++;
                } else {
                    var n = tri_normals[h.prim].xyz;
                    if (dot(n, d) > 0.0) {
                        n = -n;
                    }
                    let hp = o + d * h.t + n * 0.02;
                    var light = params.gi_sky * (0.5 + 0.5 * n.y);
                    let c = dot(n, sun);
                    if (c > 0.0 && !trace_any(hp, sun, 1e5)) {
                        light += c;
                    }
                    bounce += params.gi_albedo * light;
                }
            }
        }
        let sky = f32(open) / f32(max(rays, 1u));
        let lit = select(0.0, 1.0, dot(face, sun) > 0.0 && !trace_any(o, sun, 1e5));
        results[idx] = vec4f(params.gi_sky * sky + bounce / f32(max(rays, 1u)), lit, sky, 0.0);
        return;
    }

    var occluded = 0.0;
    var rays = 0u;
    let ao_side = params.ao_side;
    for (var i = 0u; i < ao_side; i++) {
        for (var j = 0u; j < ao_side; j++) {
            if (rays == params.ao_rays) {
                break;
            }
            rays++;
            let u1 = (f32(i) + rng_next(&rng)) / f32(ao_side);
            let u2 = (f32(j) + rng_next(&rng)) / f32(ao_side);
            let r = sqrt(u1);
            let phi = TAU * u2;
            let z = sqrt(max(1.0 - u1, 0.0));
            let d = norm3(fb.t * (r * cos(phi)) + fb.b * (r * sin(phi)) + face * z);
            if (dot(d, face) <= 0.0) {
                occluded += 1.0;
                continue;
            }
            let h = trace_closest(o, d, params.ao_radius);
            if (h.found) {
                occluded += 1.0 - h.t / params.ao_radius;
            }
        }
    }
    let ao = select(1.0, 1.0 - occluded / f32(max(rays, 1u)), rays > 0u);

    var lit = 0u;
    if (dot(face, sun) > 0.0 && params.sun_rays > 0u) {
        let sb = make_frame(sun);
        for (var k = 0u; k < params.sun_rays; k++) {
            let r = sqrt(rng_next(&rng)) * params.sun_cone;
            let phi = TAU * rng_next(&rng);
            let d = norm3(sun + sb.t * (r * cos(phi)) + sb.b * (r * sin(phi)));
            if (!trace_any(o, d, 1e5)) {
                lit++;
            }
        }
    }

    var open = 0u;
    for (var k = 0u; k < params.sky_rays; k++) {
        let u1 = rng_next(&rng);
        let u2 = rng_next(&rng);
        let r = sqrt(u1);
        let phi = TAU * u2;
        let z = sqrt(max(1.0 - u1, 0.0));
        let d = norm3(fb.t * (r * cos(phi)) + fb.b * (r * sin(phi)) + face * z);
        if (!trace_any(o, d, 1e5)) {
            open++;
        }
    }
    let sky = select(1.0, f32(open) / f32(params.sky_rays), params.sky_rays > 0u);
    let vis = f32(lit) / f32(max(params.sun_rays, 1u));
    results[idx] = vec4f(ao, vis, sky, 0.0);
}
"#;

    impl Gpu {
        pub fn new(tris: &[[V3; 3]]) -> Result<Self, String> {
            if tris.is_empty() {
                return Err("no triangles".into());
            }
            let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
            let backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12 | wgpu::Backends::METAL;
            desc.backends = backends;
            let instance = wgpu::Instance::new(desc);
            let adapters = pollster::block_on(instance.enumerate_adapters(backends));
            let rank = |a: &wgpu::Adapter| {
                let info = a.get_info();
                let kind = match info.device_type {
                    wgpu::DeviceType::DiscreteGpu => 0,
                    wgpu::DeviceType::IntegratedGpu => 1,
                    wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => 2,
                    wgpu::DeviceType::Cpu => 9,
                };
                let backend = match info.backend {
                    wgpu::Backend::Vulkan | wgpu::Backend::Metal => 0,
                    _ => 1,
                };
                (kind, backend)
            };
            let adapter = adapters
                .into_iter()
                .filter(|a| rank(a).0 < 9)
                .min_by_key(rank)
                .ok_or_else(|| "no GPU adapter".to_string())?;
            let info = adapter.get_info();
            if !adapter.features().contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY) {
                return Err(format!("{}: no ray queries", info.name));
            }
            let name = format!("{} ({:?}, driver {}, ray tracing hardware)", info.name, info.backend, info.driver_info);
            let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("lightmap_bake"),
                required_features: wgpu::Features::EXPERIMENTAL_RAY_QUERY,
                required_limits: adapter.limits(),
                experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
                ..Default::default()
            }))
            .map_err(|e| format!("{name}: {e}"))?;

            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("lightmap_bake.wgsl"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("lightmap_bake"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::AccelerationStructure { vertex_return: false },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                        count: None,
                    },
                ],
            });
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("lightmap_bake"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("lightmap_bake"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            });

            let mut verts: Vec<[f32; 3]> = Vec::with_capacity(tris.len() * 3);
            let mut normals: Vec<[f32; 4]> = Vec::with_capacity(tris.len());
            for t in tris {
                verts.extend_from_slice(t);
                let n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])));
                normals.push([n[0], n[1], n[2], 0.0]);
            }
            let size_desc = wgpu::BlasTriangleGeometrySizeDescriptor {
                vertex_format: wgpu::VertexFormat::Float32x3,
                vertex_count: verts.len() as u32,
                index_format: None,
                index_count: None,
                flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
            };
            let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tris"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::BLAS_INPUT,
            });
            let nbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tri_normals"),
                contents: bytemuck::cast_slice(&normals),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let blas = device.create_blas(
                &wgpu::CreateBlasDescriptor {
                    label: Some("scene"),
                    flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                    update_mode: wgpu::AccelerationStructureUpdateMode::Build,
                },
                wgpu::BlasGeometrySizeDescriptors::Triangles { descriptors: vec![size_desc.clone()] },
            );
            let mut tlas = device.create_tlas(&wgpu::CreateTlasDescriptor {
                label: Some("scene"),
                max_instances: 1,
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            });
            *tlas.get_mut_single(0).ok_or("tlas instance")? = Some(wgpu::TlasInstance::new(
                &blas,
                [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                0,
                0xff,
            ));
            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("as build") });
            let entry = wgpu::BlasBuildEntry {
                blas: &blas,
                geometry: wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
                    size: &size_desc,
                    vertex_buffer: &vbuf,
                    first_vertex: 0,
                    vertex_stride: 12,
                    index_buffer: None,
                    first_index: None,
                    transform_buffer: None,
                    transform_buffer_offset: None,
                }]),
            };
            enc.build_acceleration_structures(std::iter::once(&entry), std::iter::once(&tlas));
            queue.submit([enc.finish()]);

            let samples_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("samples"),
                size: (CHUNK * std::mem::size_of::<GpuSample>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let out_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("results"),
                size: (CHUNK * 16) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: (CHUNK * 16) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let params_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("params"),
                size: std::mem::size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group_base = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("lightmap_bake"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: tlas.as_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: nbuf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: samples_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: out_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 4, resource: params_buf.as_entire_binding() },
                ],
            });

            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            if let Some(err) = pollster::block_on(scope.pop()) {
                return Err(format!("{name}: {err}"));
            }
            Ok(Gpu {
                device,
                queue,
                name,
                pipeline,
                bind_group_base,
                samples_buf,
                out_buf,
                readback_buf,
                params_buf,
                _blas: blas,
                _tlas: tlas,
            })
        }

        pub fn trace_samples(
            &self,
            samples: &[Sample],
            page: usize,
            cfg: &Settings,
            gi_cfg: &Gi,
            gi_mode: bool,
        ) -> Result<Vec<(usize, f32, f32, f32)>, String> {
            let mut out = Vec::with_capacity(samples.len());
            if samples.is_empty() {
                return Ok(out);
            }
            let ao_side = (cfg.ao_rays as f32).sqrt().ceil() as u32;
            let gi_side = (gi_cfg.rays as f32).sqrt().ceil() as u32;
            let sun_cone = 1.0f32.to_radians().tan();
            for chunk in samples.chunks(CHUNK) {
                let packed: Vec<GpuSample> = chunk
                    .iter()
                    .map(|s| {
                        let mut seed = (s.pixel as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            ^ ((page as u64) << 48);
                        seed ^= seed >> 31;
                        if gi_mode {
                            seed ^= 0xD1B5_4A32_D192_ED03;
                        }
                        seed |= 1;
                        GpuSample {
                            px: s.p[0],
                            py: s.p[1],
                            pz: s.p[2],
                            seed_lo: seed as u32,
                            fx: s.face[0],
                            fy: s.face[1],
                            fz: s.face[2],
                            seed_hi: (seed >> 32) as u32,
                        }
                    })
                    .collect();
                let params = Params {
                    count: chunk.len() as u32,
                    ao_rays: cfg.ao_rays as u32,
                    ao_side,
                    sun_rays: cfg.sun_rays as u32,
                    sky_rays: cfg.sky_rays as u32,
                    gi_rays: gi_cfg.rays as u32,
                    gi_side,
                    mode: u32::from(gi_mode),
                    sun_x: cfg.sun[0],
                    sun_y: cfg.sun[1],
                    sun_z: cfg.sun[2],
                    ao_radius: cfg.ao_radius,
                    sun_cone,
                    gi_sky: gi_cfg.sky,
                    gi_albedo: gi_cfg.albedo,
                    pad: 0,
                };
                self.queue.write_buffer(&self.samples_buf, 0, bytemuck::cast_slice(&packed));
                self.queue.write_buffer(&self.params_buf, 0, bytemuck::bytes_of(&params));
                let groups = chunk.len().div_ceil(64);
                let gx = groups.min(65535) as u32;
                let gy = groups.div_ceil(groups.min(65535)) as u32;
                let bytes = (chunk.len() * 16) as u64;
                let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("trace") });
                {
                    let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("trace"), timestamp_writes: None });
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &self.bind_group_base, &[]);
                    pass.dispatch_workgroups(gx, gy, 1);
                }
                enc.copy_buffer_to_buffer(&self.out_buf, 0, &self.readback_buf, 0, bytes);
                self.queue.submit([enc.finish()]);
                let slice = self.readback_buf.slice(..bytes);
                let (tx, rx) = std::sync::mpsc::channel();
                slice.map_async(wgpu::MapMode::Read, move |r| {
                    let _ = tx.send(r);
                });
                self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU: {e}"))?;
                rx.recv().map_err(|e| format!("GPU readback: {e}"))?.map_err(|e| format!("GPU readback: {e}"))?;
                {
                    let view = slice.get_mapped_range().map_err(|e| format!("GPU readback: {e}"))?;
                    let floats: &[f32] = bytemuck::cast_slice(&view);
                    for (s, c) in chunk.iter().zip(floats.chunks_exact(4)) {
                        out.push((s.pixel, c[0], c[1], c[2]));
                    }
                }
                self.readback_buf.unmap();
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::{BTreeMap, HashMap};

    #[test]
    fn parse_lm_index_handles_multi_bsp_suffixes_and_skips_objects() {
        assert_eq!(parse_lm_index("floor__lm0"), Some(0));
        assert_eq!(parse_lm_index("mountain__lm1__bsp1"), Some(1));
        assert_eq!(parse_lm_index("vista__lm12__bsp3"), Some(12));
        assert_eq!(parse_lm_index("crate__lmobj"), None);
        assert_eq!(parse_lm_index("sky_dome"), None);
    }

    #[test]
    fn resolve_receiver_page_distinguishes_per_bsp_pages_across_h4_h3_and_legacy() {
        // Multi-BSP H4 / H2A: both BSP 0 and BSP 1 reuse local __lm1 for distinct textures,
        // while sharing __lm0 -> h4_flat_light.
        let named = vec![
            "h4_flat_light".to_string(),
            "h4_lightmap_0".to_string(),
            "h4_lightmap_1".to_string(),
        ];
        let mut by_stem: HashMap<String, usize> = named
            .iter()
            .enumerate()
            .map(|(i, s)| (s.clone(), i))
            .collect();
        let mut names: BTreeMap<usize, String> = named
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.clone()))
            .collect();

        let p0_flat = resolve_receiver_page(
            &json!({"name": "a__lm0", "extras": {"halo": {"lightmap_texture": "h4_flat_light.png"}}}),
            "h4_flat_light",
            &named,
            &mut by_stem,
            &mut names,
        );
        let p0_lm1 = resolve_receiver_page(
            &json!({"name": "b__lm1", "extras": {"halo": {"lightmap_texture": "h4_lightmap_0.png"}}}),
            "h4_flat_light",
            &named,
            &mut by_stem,
            &mut names,
        );
        let p1_flat = resolve_receiver_page(
            &json!({"name": "c__lm0__bsp1", "extras": {"halo": {"lightmap_texture": "h4_flat_light.png"}}}),
            "h4_flat_light",
            &named,
            &mut by_stem,
            &mut names,
        );
        let p1_lm1 = resolve_receiver_page(
            &json!({"name": "mountain__lm1__bsp1", "extras": {"halo": {"lightmap_texture": "h4_lightmap_1.png"}}}),
            "h4_flat_light",
            &named,
            &mut by_stem,
            &mut names,
        );
        assert_eq!(p0_flat, Some(0));
        assert_eq!(p0_lm1, Some(1));
        assert_eq!(p1_flat, Some(0));
        assert_eq!(p1_lm1, Some(2));

        // Multi-BSP Halo 3: BSP 0 and BSP 1 both use local __lm0 for h3_flat_light vs h3_flat_light_1.
        let h3_named = vec![
            "h3_flat_light".to_string(),
            "h3_lightmap_0".to_string(),
            "h3_flat_light_1".to_string(),
        ];
        let mut h3_by_stem: HashMap<String, usize> = h3_named
            .iter()
            .enumerate()
            .map(|(i, s)| (s.clone(), i))
            .collect();
        let mut h3_names: BTreeMap<usize, String> = h3_named
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.clone()))
            .collect();
        assert_eq!(
            resolve_receiver_page(
                &json!({"name": "m0__lm0", "extras": {"halo": {"lightmap_texture": "h3_flat_light.png"}}}),
                "h3_flat_light",
                &h3_named,
                &mut h3_by_stem,
                &mut h3_names,
            ),
            Some(0)
        );
        assert_eq!(
            resolve_receiver_page(
                &json!({"name": "m1__lm0__bsp1", "extras": {"halo": {"lightmap_texture": "h3_flat_light_1.png"}}}),
                "h3_flat_light",
                &h3_named,
                &mut h3_by_stem,
                &mut h3_names,
            ),
            Some(2)
        );

        // Legacy glTF without extras.halo.lightmap_texture.
        let mut leg_by_stem = HashMap::new();
        let mut leg_names = BTreeMap::new();
        assert_eq!(
            resolve_receiver_page(&json!({"name": "w__lm0"}), "lightmap", &[], &mut leg_by_stem, &mut leg_names),
            Some(0)
        );
        assert_eq!(
            resolve_receiver_page(&json!({"name": "w__lm1"}), "lightmap", &[], &mut leg_by_stem, &mut leg_names),
            Some(1)
        );
        assert_eq!(leg_names.get(&0).map(String::as_str), Some("lightmap"));
        assert_eq!(leg_names.get(&1).map(String::as_str), Some("lightmap_1"));
    }

    #[cfg(feature = "gpu")]
    #[test]
    fn gpu_rt_matches_cpu_bake_and_gi() {
        // Box corner: floor + vertical wall + overhead occluder.
        let tris = vec![
            [[-5.0, 0.0, -5.0], [5.0, 0.0, -5.0], [5.0, 0.0, 5.0]],
            [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [-5.0, 0.0, 5.0]],
            [[0.0, 0.0, -3.0], [0.0, 3.0, -3.0], [0.0, 3.0, 3.0]],
            [[0.0, 0.0, -3.0], [0.0, 3.0, 3.0], [0.0, 0.0, 3.0]],
            [[-2.0, 2.0, -2.0], [0.0, 2.0, -2.0], [0.0, 2.0, 2.0]],
        ];
        let Ok(gpu) = gpu_rt::Gpu::new(&tris) else {
            return;
        };
        let bvh = Bvh::build(tris);
        let cfg = Settings {
            ao_radius: 1.5,
            ao_rays: 64,
            sun_rays: 8,
            sky_rays: 64,
            sun: norm([0.6, 0.7, 0.3]),
        };
        let gi_cfg = Gi { rays: 64, sky: 0.35, albedo: 0.4 };
        let samples = vec![
            Sample { pixel: 1, p: [-0.25, 0.0, 0.0], face: [0.0, 1.0, 0.0] },
            Sample { pixel: 42, p: [-1.2, 0.0, 0.5], face: [0.0, 1.0, 0.0] },
            Sample { pixel: 105, p: [3.0, 0.0, 0.0], face: [0.0, 1.0, 0.0] },
        ];
        for &gi_mode in &[false, true] {
            let gpu_res = gpu.trace_samples(&samples, 2, &cfg, &gi_cfg, gi_mode).unwrap();
            for (idx, s) in samples.iter().enumerate() {
                let mut seed = (s.pixel as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (2u64 << 48);
                seed ^= seed >> 31;
                let (cao, cvis, csky) = if gi_mode {
                    let mut rng = Rng((seed ^ 0xD1B5_4A32_D192_ED03) | 1);
                    gi(&bvh, s, &cfg, &gi_cfg, &mut rng)
                } else {
                    let mut rng = Rng(seed | 1);
                    bake(&bvh, s, &cfg, &mut rng)
                };
                let (gpx, gao, gvis, gsky) = gpu_res[idx];
                assert_eq!(gpx, s.pixel);
                assert!((gao - cao).abs() < 2e-3, "gi={gi_mode} px={gpx} ao gpu={gao} cpu={cao}");
                assert!((gvis - cvis).abs() < 2e-3, "gi={gi_mode} px={gpx} vis gpu={gvis} cpu={cvis}");
                assert!((gsky - csky).abs() < 2e-3, "gi={gi_mode} px={gpx} sky gpu={gsky} cpu={csky}");
            }
        }
    }
}
