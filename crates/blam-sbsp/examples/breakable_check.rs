//! Check every breakable pane of built structure BSPs the way the simulation
//! walks them, one line a file; exits with 1 if any is wrong.
//!
//! The simulation breaks glass by walking a surface's edges (HaloSimulation
//! 0x266450): it reads the surface across each edge, with no test for "none",
//! and goes on into it when both name the same set. So for every surface that
//! names a set this checks that
//!
//! * its edge loop closes, and each edge names two surfaces the table has;
//! * its set is one the definition declares and fits the key table's byte,
//!   and its pane fits the set's 256 bits;
//! * the walk from it reaches every pane of its set, or part of the set would
//!   stay solid after a break;
//! * the key table (`structure_physics`) has the pane, once an instance;
//! * its definition is small enough for the simulation to test a pane for
//!   broken when a player walks into it (`blam_sbsp::glass`);
//! * nothing else is in its place: a second copy of a pane, in the shell or in
//!   another definition, would take shots for it and outlast it.
//!
//!   cargo run -p blam-sbsp --example breakable_check -- <sbsp payload>...
use blam_sbsp::{convert::MAX_SURFACE_KEYS, transplant, unpack16};
use blam_tag::blockedit::find_block;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const DEFS: &str = "resource interface.raw_resources[0].raw_items.instanced geometries definitions";
const KEYS: &str = "structure_physics.breakable surfaace key table";

fn i16_at(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}

fn u16_at(b: &[u8], o: usize) -> usize {
    u16::from_le_bytes([b[o], b[o + 1]]) as usize
}

struct Tally {
    sets: usize,
    panes: usize,
    surfaces: usize,
    keys: usize,
    largest: usize,
    errors: Vec<String>,
}

fn check(file: &[u8]) -> Tally {
    let mut t = Tally { sets: 0, panes: 0, surfaces: 0, keys: 0, largest: 0, errors: Vec::new() };
    let tag = blam_tag::TagFile::parse(file, None).expect("parse");
    let layout = tag.layout().expect("layout");
    let root = tag.read_data(&layout).expect("data");
    let get = |path: &str| -> &[u8] { find_block(&layout, file, &root, path).map(|f| f.block.elements).unwrap_or(&[]) };
    let count = |path: &str| find_block(&layout, file, &root, path).map(|f| f.block.count as usize).unwrap_or(0);

    // (definition, set) -> pane -> its surfaces.
    let mut sets: BTreeMap<(usize, i16), BTreeMap<i16, Vec<usize>>> = BTreeMap::new();
    for d in 0..count(DEFS) {
        let surfaces = get(&format!("{DEFS}[{d}].collision info.surfaces"));
        let edges = get(&format!("{DEFS}[{d}].collision info.edges"));
        let declared = count(&format!("{DEFS}[{d}].breakable surface sets"));
        let (ns, ne) = (surfaces.len() / 14, edges.len() / 12);
        let surface = |s: usize| &surfaces[s * 14..(s + 1) * 14];
        // (pane, set) of a surface: +6 and +8.
        let name = |s: usize| (i16_at(surface(s), 6), i16_at(surface(s), 8));
        let glass: Vec<usize> = (0..ns).filter(|&s| name(s).1 >= 0 || i16_at(surface(s), 10) & 8 != 0).collect();
        // The surfaces across a surface's edges, or what is wrong with them.
        let across = |s: usize| -> Result<Vec<usize>, String> {
            let first = u16_at(surface(s), 2);
            let (mut e, mut out) = (first, Vec::new());
            for _ in 0..256 {
                if e >= ne {
                    return Err(format!("edge {e} of {ne}"));
                }
                let b = &edges[e * 12..(e + 1) * 12];
                let (left, right) = (u16_at(b, 8), u16_at(b, 10));
                if left >= ns || right >= ns {
                    return Err(format!("edge {e} names surfaces {left} and {right} of {ns}"));
                }
                if left != s && right != s {
                    return Err(format!("edge {e} is not the surface's own ({left}, {right})"));
                }
                // As the simulation tells the sides: by the right surface.
                out.push(if right == s { left } else { right });
                e = u16_at(b, if right == s { 6 } else { 4 });
                if e == first {
                    return Ok(out);
                }
            }
            Err("the edge loop does not close".into())
        };
        let mut neighbours: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &s in &glass {
            t.surfaces += 1;
            let (pane, set) = name(s);
            if set < 0 || set as usize >= declared || set > u8::MAX as i16 {
                t.errors.push(format!("definition {d} surface {s}: set {set} of {declared}"));
            }
            if !(0..256).contains(&pane) {
                t.errors.push(format!("definition {d} surface {s}: pane {pane}"));
            }
            sets.entry((d, set)).or_default().entry(pane).or_default().push(s);
            match across(s) {
                Ok(n) => {
                    neighbours.insert(s, n);
                }
                Err(e) => t.errors.push(format!("definition {d} surface {s}: {e}")),
            }
        }
        for ((_, set), panes) in sets.range((d, i16::MIN)..=(d, i16::MAX)) {
            for &start in panes.values().flatten() {
                let (mut seen, mut stack) = (BTreeSet::from([start]), vec![start]);
                while let Some(s) = stack.pop() {
                    for &o in neighbours.get(&s).into_iter().flatten() {
                        if name(o).1 == *set && seen.insert(o) {
                            stack.push(o);
                        }
                    }
                }
                let reached: BTreeSet<i16> = seen.iter().map(|&s| name(s).0).collect();
                if reached.len() != panes.len() {
                    t.errors.push(format!("definition {d} set {set}: from surface {start} a break reaches {} of {} pane(s)", reached.len(), panes.len()));
                }
            }
        }
    }

    // Every instance of a definition with glass keys each of its panes once.
    let table = get(KEYS);
    let mut keyed: BTreeMap<(i16, u8, u8), i32> = BTreeMap::new();
    for e in table.chunks_exact(32) {
        t.keys += 1;
        let seed = i32::from_le_bytes(e[4..8].try_into().unwrap());
        if keyed.insert((i16_at(e, 0), e[2], e[3]), seed).is_some() {
            t.errors.push(format!("instance {} set {} pane {} is keyed twice", i16_at(e, 0), e[2], e[3]));
        }
    }
    let instances = get("instanced geometry instances");
    let ni = count("instanced geometry instances");
    let mut wanted = 0;
    for i in 0..ni {
        let size = instances.len() / ni;
        let d = i16_at(&instances[i * size..(i + 1) * size], 52) as usize;
        for (&(_, set), panes) in sets.range((d, i16::MIN)..=(d, i16::MAX)) {
            for (&pane, of) in panes {
                wanted += 1;
                match keyed.get(&(i as i16, set as u8, pane as u8)) {
                    Some(&seed) if of.contains(&(seed as usize)) => {}
                    Some(seed) => t.errors.push(format!("instance {i} set {set} pane {pane}: key names surface {seed}")),
                    None => t.errors.push(format!("instance {i} set {set} pane {pane} has no key")),
                }
            }
        }
    }
    if wanted != t.keys {
        t.errors.push(format!("{} key(s) for {wanted} pane(s)", t.keys));
    }
    let glassy: BTreeSet<usize> = sets.keys().map(|&(d, _)| d).collect();
    for &d in &glassy {
        let n = get(&format!("{DEFS}[{d}].collision info.surfaces")).len() / 14;
        if n > MAX_SURFACE_KEYS {
            t.errors.push(format!("definition {d}: glass among {n} surfaces, past {MAX_SURFACE_KEYS}: a broken pane still stops players"));
        }
    }
    if !glassy.is_empty() {
        copies(&layout, file, &root, &sets, &mut t.errors);
    }
    t.sets = sets.len();
    t.panes = sets.values().map(|p| p.len()).sum();
    t.largest = sets.values().map(|p| p.len()).max().unwrap_or(0);
    t
}

/// What takes the place of a pane: a surface on the same corners that a query
/// can meet, in the shell (what its tree names) or behind an instance (all of
/// its definition: Havok goes by the table). Its own sheet does not count: one
/// break clears that, and the two faces of shipped glass are 3 mm apart.
fn copies(
    layout: &blam_tag::Layout<'_>,
    file: &[u8],
    root: &blam_tag::data::Block<'_>,
    sets: &BTreeMap<(usize, i16), BTreeMap<i16, Vec<usize>>>,
    errors: &mut Vec<String>,
) {
    let load = |base: &str| {
        let get = |n: &str| -> &[u8] { find_block(layout, file, root, &format!("{base}.{n}")).map(|f| f.block.elements).unwrap_or(&[]) };
        let t = unpack16::Tables {
            bsp3d_nodes: get("bsp3d nodes"),
            planes: get("planes"),
            leaves: get("leaves"),
            bsp2d_references: get("bsp2d references"),
            bsp2d_nodes: get("bsp2d nodes"),
            surfaces: get("surfaces"),
            edges: get("edges"),
            vertices: get("vertices"),
        };
        unpack16::unpack(&t).expect("unpack").0
    };
    // A copy is the same numbers, but the bake lowers one of them 0.001.
    const NEAR: f32 = 0.002;
    let centre = |p: &[[f32; 3]]| [0, 1, 2].map(|k| p.iter().map(|v| v[k]).sum::<f32>() / p.len() as f32);
    let cell = |p: [f32; 3]| p.map(|x| (x * 16.0).floor() as i64);
    // Everything a query can meet, by the cell its middle is in: where it is
    // (-1 the shell, else the instance), its surface and its corners.
    type Met = (i32, usize, Vec<[f32; 3]>);
    let mut met: HashMap<[i64; 3], Vec<Met>> = HashMap::new();
    let mut add = |at: i32, s: usize, p: Vec<[f32; 3]>| {
        if p.len() > 2 {
            met.entry(cell(centre(&p))).or_default().push((at, s, p));
        }
    };
    let shell = load(transplant::SHELL);
    let mut named = BTreeSet::new();
    for l in &shell.leaves {
        let first = l.first_reference.max(0) as usize;
        for r in shell.bsp2d_references.iter().skip(first).take(l.reference_count.max(0) as usize) {
            let mut stack = vec![r.node];
            while let Some(n) = stack.pop() {
                if n >= 0 {
                    stack.extend([shell.bsp2d_nodes[n as usize].left, shell.bsp2d_nodes[n as usize].right]);
                } else if n != -1 {
                    named.insert((n as u32 & 0x7fff_ffff) as usize);
                }
            }
        }
    }
    for &s in &named {
        add(-1, s, unpack16::polygon(&shell, s));
    }
    let instances = find_block(layout, file, root, "instanced geometry instances").expect("instances").block;
    let mut placed: Vec<(i32, usize)> = Vec::new();
    for i in 0..instances.count as usize {
        let e = instances.element(i).unwrap();
        let d = i16_at(e, 52);
        if d < 0 {
            continue;
        }
        placed.push((i as i32, d as usize));
        let f = |o: usize| f32::from_le_bytes(e[o..o + 4].try_into().unwrap());
        let c = load(&transplant::definition(d as usize));
        for s in 0..c.surfaces.len() {
            let world = |p: [f32; 3]| [0, 1, 2].map(|j| f(40 + 4 * j) + f(0) * (0..3).map(|k| p[k] * f(4 + 12 * k + 4 * j)).sum::<f32>());
            add(i as i32, s, unpack16::polygon(&c, s).into_iter().map(world).collect());
        }
    }
    let covers = |a: &[[f32; 3]], b: &[[f32; 3]]| a.iter().all(|p| b.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < NEAR)));
    let same = |a: &[[f32; 3]], b: &[[f32; 3]]| a.len() == b.len() && covers(a, b) && covers(b, a);
    let panes: HashMap<(i32, usize), (i16, i16)> = placed
        .iter()
        .flat_map(|&(i, d)| {
            sets.range((d, i16::MIN)..=(d, i16::MAX)).flat_map(move |(&(_, set), panes)| {
                panes.iter().flat_map(move |(&pane, of)| of.iter().map(move |&s| ((i, s), (set, pane))))
            })
        })
        .collect();
    let by_name: HashMap<(i32, usize), &Vec<[f32; 3]>> = met.values().flatten().map(|m| ((m.0, m.1), &m.2)).collect();
    // (the pane's instance, where the copy is): the pane's surfaces that have one, and an example.
    let mut found: BTreeMap<(i32, i32), (BTreeSet<usize>, usize)> = BTreeMap::new();
    for (&(i, s), id) in &panes {
        let Some(own) = by_name.get(&(i, s)) else { continue };
        let at = cell(centre(own));
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for m in met.get(&[at[0] + x, at[1] + y, at[2] + z]).into_iter().flatten() {
                        let its_own = m.0 == i && panes.get(&(m.0, m.1)).is_some_and(|of| of.0 == id.0);
                        if !its_own && same(own, &m.2) {
                            found.entry((i, m.0)).or_insert((BTreeSet::new(), m.1)).0.insert(s);
                        }
                    }
                }
            }
        }
    }
    for ((i, at), (own, t)) in found {
        let (n, s) = (own.len(), own.first().expect("a pane"));
        let place = if at < 0 { "the shell".to_string() } else { format!("instance {at}") };
        errors.push(format!("instance {i}: {n} surface(s) of glass have a copy in {place} (surface {s}: {t})"));
    }
}

fn main() {
    let mut bad = false;
    for path in std::env::args().skip(1) {
        let file = std::fs::read(&path).expect("read");
        let t = check(&file);
        println!(
            "{path}: {} set(s), {} pane(s) (most in a set {}), {} surface(s), {} key(s): {}",
            t.sets,
            t.panes,
            t.largest,
            t.surfaces,
            t.keys,
            if t.errors.is_empty() { "sound".to_string() } else { format!("{} FAULT(S)", t.errors.len()) }
        );
        for e in t.errors.iter().take(8) {
            println!("  {e}");
        }
        bad |= !t.errors.is_empty();
    }
    std::process::exit(bad as i32);
}
