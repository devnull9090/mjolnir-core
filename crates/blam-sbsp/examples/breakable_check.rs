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
//! * the key table (`structure_physics`) has the pane, once an instance.
//!
//!   cargo run -p blam-sbsp --example breakable_check -- <sbsp payload>...
use blam_tag::blockedit::find_block;
use std::collections::{BTreeMap, BTreeSet};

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
    t.sets = sets.len();
    t.panes = sets.values().map(|p| p.len()).sum();
    t.largest = sets.values().map(|p| p.len()).max().unwrap_or(0);
    t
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
