//! Glass that breaks gets a definition of its own.
//!
//! A converted map's BSP goes into the structure BSP twice: as the world shell
//! and as the definition behind the map's own instance (`convert::convert_own`).
//! Glass must be in neither, for two reasons found on Headlong (2026-12-25):
//!
//! * **A broken pane went on stopping players.** For a body the simulation
//!   tests whether a pane is broken surface by surface, and it only takes an
//!   instance apart into surfaces when its definition has at most 8,192
//!   ([`crate::convert::MAX_SURFACE_KEYS`]). Past that the whole instance is
//!   one shape, glass and all, and a broken pane in it stays solid. Headlong's
//!   definition is 8,737 surfaces. Turf's glass (a definition of 8,192) and
//!   Ivory Tower's (4,854) let a player through once broken.
//! * **Some shots at whole glass did nothing.** The simulation tests a shot
//!   against the shell first and against the instances only up to the shell's
//!   hit, and it breaks a pane only if the surface it kept has the breakable
//!   bit, which the shell's copy has not. The two copies are a rounding apart,
//!   so which one a shot kept turned on where it was fired from: at the same
//!   three panes, none of three bursts broke one from inside the room and all
//!   three did from outside.
//!
//! In a definition of its own the same three broke from inside, a burst each,
//! and players went through the window, and through District's skylight.
//!
//! Shipped glass is the same way: in definitions alone, with no copy in the
//! shell (A15's cryo bay, 496 breakable surfaces).
//!
//! So [`part`] makes three collisions of one: the shell without the glass, the
//! ground without the glass, and the glass. The glass keeps the BSP's own tree,
//! 2D trees and edges, cut back to what names glass, so every point of a
//! window still resolves to the pane it did and shards that touch still share
//! an edge.

use crate::ce::{Collision, Edge, Leaf, Surface};
use crate::scenery::TWO_SIDED_LEAF;
use crate::convert::MAX_SURFACE_KEYS;
use crate::{pack16, split, Error};

const LEAF: u32 = 0x8000_0000;
/// Surface flag bit 0: both faces collide.
const TWO_SIDED: u8 = 0x01;
/// Surface flag bit 3: the surface breaks.
const BREAKABLE: u8 = 0x08;

/// A collision with its glass taken out ([`part`]).
#[derive(Debug, Clone)]
pub struct Parted {
    /// For the world shell: the surfaces, edges and 3D tree as they were, so its
    /// sectors and their links are the ones the map had with the glass in it (a
    /// floor's edge at a window is still the foot of a wall, not a ledge), but
    /// no 2D reference or node names a pane.
    pub shell: Collision,
    /// For the map's own definition: no glass at all. Havok goes by the
    /// surface table, so a pane left in it would stop players for good.
    pub ground: Collision,
    /// The glass alone, in open space: what the map's own tree names, by that
    /// tree, then pieces of any it does not (Havok met those by the surface
    /// table), linked as loose scenery is.
    pub glass: Vec<Collision>,
}

pub(crate) fn breaks(s: &Surface) -> bool {
    s.flags & BREAKABLE != 0
}

/// Take the glass out of `c`; `None` if it has none. The polygons come back
/// cut as the transplant cuts them ([`split::fan_split_fit`]), all three from
/// one cut, so the shell and the ground stay the same polygon for polygon.
pub fn part(c: &Collision) -> Result<Option<Parted>, Error> {
    if !c.surfaces.iter().any(breaks) {
        return Ok(None);
    }
    let cut = cut(c);
    let glass = glass_of(&cut)?;
    let ground = without_glass(&cut);
    let mut shell = cut;
    list_only(&mut shell, |s| !breaks(s));
    Ok(Some(Parted { shell, ground, glass }))
}

/// Take the glass out of `c` for good, for a BSP that is about to be cut up
/// ([`split::shed`]): a cut can part a pane's two faces, or leave one of them
/// in a piece with nothing to close its edges. Returns the glass as [`part`]
/// does.
pub(crate) fn take(c: &mut Collision) -> Result<Vec<Collision>, Error> {
    if !c.surfaces.iter().any(breaks) {
        return Ok(Vec::new());
    }
    let glass = glass_of(&cut(c))?;
    *c = without_glass(c);
    Ok(glass)
}

/// `c` with its polygons cut as the transplant cuts them.
fn cut(c: &Collision) -> Collision {
    let mut cut = c.clone();
    pack16::align_breakable(&mut cut);
    split::fan_split_fit(&mut cut, 4);
    cut
}

/// Cut every 2D reference and 2D node back to the surfaces `keep` wants, so a
/// query of `c` finds no other. The surfaces, their edges and the 3D tree
/// stay, and every point is in the leaf it was in. The references keep their
/// order, because leaves share them: linked scenery's go in pairs whose ranges
/// overlap ([`crate::scenery::link`]). Written out for each leaf, they took a
/// map near the 16-bit limit past it.
fn list_only(c: &mut Collision, keep: impl Fn(&Surface) -> bool) {
    // The child with the unwanted surfaces gone, or none if that is all of it.
    fn kept(c: &mut Collision, child: i32, keep: &impl Fn(&Surface) -> bool) -> Option<i32> {
        if child == -1 {
            return None;
        }
        if child as u32 & LEAF != 0 {
            let surface = (child as u32 & !LEAF) as usize;
            return c.surfaces.get(surface).is_some_and(keep).then_some(child);
        }
        let node = *c.bsp2d_nodes.get(child as usize)?;
        match (kept(c, node.left, keep), kept(c, node.right, keep)) {
            (Some(left), Some(right)) => {
                let n = &mut c.bsp2d_nodes[child as usize];
                (n.left, n.right) = (left, right);
                Some(child)
            }
            (one, other) => one.or(other),
        }
    }
    let range = |l: &Leaf, n: usize| {
        let first = (l.first_reference.max(0) as usize).min(n);
        first..(first + l.reference_count.max(0) as usize).min(n)
    };
    let old = std::mem::take(&mut c.bsp2d_references);
    let mut named = vec![false; old.len()];
    for l in &c.leaves {
        named[range(l, old.len())].fill(true);
    }
    // How many references stay before each, so a leaf's are still one run.
    let mut before = vec![0; old.len() + 1];
    for (i, r) in old.iter().enumerate() {
        if named[i] {
            if let Some(node) = kept(c, r.node, &keep) {
                c.bsp2d_references.push(crate::ce::Bsp2dReference { node, ..*r });
            }
        }
        before[i + 1] = c.bsp2d_references.len();
    }
    for l in &mut c.leaves {
        let r = range(l, old.len());
        let (first, count) = (before[r.start], before[r.end] - before[r.start]);
        l.first_reference = if count > 0 { first as i32 } else { -1 };
        l.reference_count = count as i16;
    }
}

/// `c` without its glass: the surfaces gone from every table, and an edge that
/// had one on a side open there. Everything else keeps its order. (Not
/// `split::compact`, which also drops what the tree does not reach and Havok
/// does.)
fn without_glass(c: &Collision) -> Collision {
    let mut out = c.clone();
    list_only(&mut out, |s| !breaks(s));

    let mut surface_map = vec![-1i32; c.surfaces.len()];
    let mut surfaces = Vec::with_capacity(c.surfaces.len());
    for (i, s) in c.surfaces.iter().enumerate() {
        if !breaks(s) {
            surface_map[i] = surfaces.len() as i32;
            surfaces.push(*s);
        }
    }
    let side = |s: i32| usize::try_from(s).ok().and_then(|s| surface_map.get(s)).copied().unwrap_or(-1);
    let was_glass = |s: i32| s >= 0 && side(s) == -1;

    // An edge goes when its last surface does.
    let mut edge_map = vec![-1i32; c.edges.len()];
    let mut edges: Vec<Edge> = Vec::with_capacity(c.edges.len());
    for (i, e) in c.edges.iter().enumerate() {
        let (left, right) = (side(e.left), side(e.right));
        if left == -1 && right == -1 && (was_glass(e.left) || was_glass(e.right)) {
            continue;
        }
        edge_map[i] = edges.len() as i32;
        edges.push(Edge { left, right, ..*e });
    }
    let link = |e: i32| usize::try_from(e).ok().and_then(|e| edge_map.get(e)).copied().unwrap_or(-1);
    for e in &mut edges {
        e.forward = if e.left == -1 { -1 } else { link(e.forward) };
        e.reverse = if e.right == -1 { -1 } else { link(e.reverse) };
    }
    for s in &mut surfaces {
        s.first_edge = link(s.first_edge);
    }
    // Every corner stays, so the bounds do, and so the shell's copy is still
    // known by its corners (`pathfinding::shell_copies`).
    for v in &mut out.vertices {
        v.first_edge = link(v.first_edge);
    }
    for (i, e) in edges.iter().enumerate() {
        for v in [e.start, e.end] {
            if let Some(v) = usize::try_from(v).ok().and_then(|v| out.vertices.get_mut(v)) {
                if v.first_edge < 0 {
                    v.first_edge = i as i32;
                }
            }
        }
    }
    // A reference names a surface itself or through 2D nodes.
    let renamed = |child: i32| {
        if child == -1 || child as u32 & LEAF == 0 {
            return child;
        }
        match side((child as u32 & !LEAF) as i32) {
            -1 => -1,
            s => (LEAF | s as u32) as i32,
        }
    };
    for r in &mut out.bsp2d_references {
        r.node = renamed(r.node);
    }
    for n in &mut out.bsp2d_nodes {
        (n.left, n.right) = (renamed(n.left), renamed(n.right));
    }
    (out.surfaces, out.edges) = (surfaces, edges);
    out
}

/// The glass of `c` alone, by `c`'s own tree. What was solid is open, as in
/// every other piece ([`split::split_standalone`]): the solid is the ground's,
/// and a second one here would hold the whole map.
fn glass_of(c: &Collision) -> Result<Vec<Collision>, Error> {
    if c.bsp3d_nodes.is_empty() {
        return Err(Error::Staging("breakable surfaces in a BSP with no tree".into()));
    }
    let mut g = c.clone();
    for s in g.surfaces.iter_mut().filter(|s| breaks(s)) {
        s.flags |= TWO_SIDED;
    }
    list_only(&mut g, breaks);
    let open = (LEAF | g.leaves.len() as u32) as i32;
    g.leaves.push(Leaf { flags: 0, reference_count: 0, first_reference: -1 });
    for l in &mut g.leaves {
        l.flags |= TWO_SIDED_LEAF;
    }
    let mut out = Vec::new();
    let reached = split::surfaces_reached(&g);
    // Of a pane with one face in the tree, `with_backs` makes the other again,
    // beside it: apart, a break would clear one and leave the other.
    let corners = |s: usize| {
        let mut k: Vec<_> = crate::unpack16::polygon(&g, s).into_iter().map(pack16::corner_key).collect();
        k.sort_unstable();
        (k, g.surfaces[s].breakable)
    };
    let there: std::collections::HashSet<_> = reached.iter().map(|&s| corners(s)).collect();
    let loose: Vec<usize> =
        (0..g.surfaces.len()).filter(|&s| breaks(&g.surfaces[s]) && !reached.contains(&s) && !there.contains(&corners(s))).collect();
    if open_up(&mut g, 0, open) != open {
        let mut own = split::compact(&g);
        split::drop_loose_vertices(&mut own);
        out.push(own);
    }
    out.extend(split::pieces(&g, &loose, MAX_SURFACE_KEYS)?);
    out.iter_mut().for_each(with_backs);
    Ok(out)
}

/// Give a pane with one face the other, the same polygon turned round. In the
/// map the wall around it closed its edges, and the wall is not in `c`; a
/// break that walks over an edge with nothing across crashes the game
/// ([`pack16::pack_breakable`]). (Interference and Headlong_PB2, two Halo 1
/// maps, have such panes; no map that shipped with a Halo game does.)
fn with_backs(c: &mut Collision) {
    for s in pack16::one_faced(c) {
        let Some(ring) = split::walk(c, s) else { continue };
        let (back, first, n) = (c.surfaces.len() as i32, c.edges.len() as i32, ring.verts.len());
        for j in 0..n {
            c.edges.push(Edge {
                start: ring.verts[n - 1 - j],
                end: ring.verts[(2 * n - 2 - j) % n],
                forward: first + ((j + 1) % n) as i32,
                reverse: -1,
                left: back,
                right: -1,
            });
        }
        let front = c.surfaces[s];
        c.surfaces.push(Surface { plane: front.plane ^ i32::MIN, first_edge: first, ..front });
    }
}

/// Make solid space under `child` the open leaf `open`, and with it every
/// subtree whose leaves name nothing. Returns the child to use instead.
fn open_up(c: &mut Collision, child: i32, open: i32) -> i32 {
    if child == -1 {
        return open;
    }
    if child as u32 & LEAF != 0 {
        let named = c.leaves.get((child as u32 & !LEAF) as usize).is_some_and(|l| l.reference_count > 0);
        return if named { child } else { open };
    }
    let n = c.bsp3d_nodes[child as usize];
    let (back, front) = (open_up(c, n.back, open), open_up(c, n.front, open));
    if back == open && front == open {
        return open;
    }
    let node = &mut c.bsp3d_nodes[child as usize];
    (node.back, node.front) = (back, front);
    child
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ce::{Bsp2dNode, Bsp2dReference, Bsp3dNode, Plane};
    use crate::pack16::{pack, pack_breakable, reference_axes, tests::window};
    use crate::raytest::tree_game;

    const fn back(q: [[f32; 3]; 4]) -> [[f32; 3]; 4] {
        [q[3], q[2], q[1], q[0]]
    }

    /// A wall of the plane y = 9.6 between two rooms, solid under z = 6: two
    /// shards of glass side by side (0 to 1 and 1 to 2 along x, numbers 0 and
    /// 1, each a front and a back) and a two-sided grating (2 to 3). The
    /// surfaces: 0 the wall, 1 and 2 the first shard, 3 and 4 the second, 5
    /// and 6 the grating.
    pub(crate) fn glazed() -> Collision {
        const fn pane(x: f32) -> [[f32; 3]; 4] {
            [[x, 9.6, 6.0], [x, 9.6, 8.0], [x + 1.0, 9.6, 8.0], [x + 1.0, 9.6, 6.0]]
        }
        const A: [[f32; 3]; 4] = pane(0.0);
        const B: [[f32; 3]; 4] = pane(1.0);
        const G: [[f32; 3]; 4] = pane(2.0);
        let planes = [Plane { n: [0.0, 1.0, 0.0], d: 9.6 }, Plane { n: [0.0, 0.0, 1.0], d: 6.0 }];
        // Fronts run left, top, right, bottom; backs right, top, left, bottom.
        let mut c = window((&planes, &[
            (1, 0, 0, false, &A, &[0, 0, 3, 0]),
            (2, 0, 0, true, &const { back(A) }, &[4, 0, 0, 0]),
            (3, 1, 0, false, &B, &[1, 0, 0, 0]),
            (4, 1, 0, true, &const { back(B) }, &[0, 0, 2, 0]),
            (5, -1, 0, false, &G, &[0; 4]),
            (6, -1, 0, true, &const { back(G) }, &[0; 4]),
        ]));
        for grating in [5, 6] {
            c.surfaces[grating].flags = TWO_SIDED;
        }
        let named = |n: u32| (LEAF | n) as i32;
        c.bsp3d_nodes = vec![
            Bsp3dNode { plane: 1, back: -1, front: 1 },
            Bsp3dNode { plane: 0, back: named(0), front: named(1) },
        ];
        c.leaves = (0..2).map(|k| Leaf { flags: TWO_SIDED_LEAF, reference_count: 1, first_reference: k }).collect();
        // Each leaf parts its three surfaces at x = 1 and x = 2; a line test
        // goes left where a 2D plane is negative.
        let mut leaf = |negated: bool, [a, b, g]: [u32; 3]| {
            let at = |x: f32| if reference_axes(planes[0].n, negated).0 == 0 { [1.0, 0.0, x] } else { [0.0, 1.0, x] };
            let first = c.bsp2d_nodes.len() as i32;
            c.bsp2d_nodes.push(Bsp2dNode { plane: at(1.0), left: named(a), right: first + 1 });
            c.bsp2d_nodes.push(Bsp2dNode { plane: at(2.0), left: named(b), right: named(g) });
            first
        };
        let (behind, front) = (leaf(true, [2, 4, 6]), leaf(false, [1, 3, 5]));
        c.bsp2d_references = vec![Bsp2dReference { plane: named(0), node: behind }, Bsp2dReference { plane: 0, node: front }];
        c
    }

    /// What a shot through (x, 9.6, 7) meets, from in front and from behind.
    fn shots(c: &Collision, x: f32) -> [Option<usize>; 2] {
        [1.0, -1.0].map(|from| tree_game(c, [x, 9.6 + from, 7.0], [0.0, -2.0 * from, 0.0]).map(|h| h.surface))
    }

    #[test]
    fn a_shot_meets_glass_in_one_place_only() {
        let c = glazed();
        assert_eq!([0.5, 1.5, 2.5].map(|x| shots(&c, x)), [[Some(1), Some(2)], [Some(3), Some(4)], [Some(5), Some(6)]]);

        let p = part(&c).unwrap().unwrap();
        // The panes are the glass definition's alone, each shot at its own.
        assert_eq!([0.5, 1.5, 2.5].map(|x| shots(&p.glass[0], x)), [[Some(0), Some(1)], [Some(2), Some(3)], [None, None]]);
        assert_eq!([0.5, 1.5, 2.5].map(|x| shots(&p.shell, x)), [[None, None], [None, None], [Some(5), Some(6)]]);
        assert_eq!([0.5, 1.5, 2.5].map(|x| shots(&p.ground, x)), [[None, None], [None, None], [Some(1), Some(2)]]);
    }

    #[test]
    fn havok_finds_no_pane_outside_the_glass() {
        let c = glazed();
        let p = part(&c).unwrap().unwrap();
        assert!(p.ground.surfaces.iter().all(|s| !breaks(s)));
        assert_eq!((p.ground.surfaces.len(), p.glass.len(), p.glass[0].surfaces.len()), (3, 1, 4));
        // What stays is the polygon it was, and its table is sound.
        for (now, was) in [(1, 5), (2, 6)] {
            assert_eq!(crate::unpack16::polygon(&p.ground, now), crate::unpack16::polygon(&c, was));
        }
        let n = p.ground.edges.len() as i32;
        assert!(p.ground.edges.iter().all(|e| e.left < 3 && e.right < 3 && e.forward < n && e.reverse < n));
        assert_eq!(p.ground.vertices.len(), c.vertices.len());
        // The shell's tables are the map's own: its sectors do not change.
        assert_eq!((p.shell.surfaces.len(), p.shell.edges.len()), (c.surfaces.len(), c.edges.len()));
    }

    #[test]
    fn shards_still_break_one_at_a_time() {
        let p = part(&glazed()).unwrap().unwrap();
        // The two shards share an edge, and an edge that met the wall names
        // the pane's other face: never "none", which the walk of a break
        // reads past the table.
        assert!(p.glass[0].edges.iter().any(|e| (e.left == 0 && e.right == 2) || (e.left == 2 && e.right == 0)));
        let packed = pack_breakable(&p.glass[0], &|m| m).unwrap();
        assert_eq!(packed.breakable_sets, 2);
        assert!(packed.edges.chunks_exact(12).all(|e| e[8..10] != [0xff; 2] && e[10..12] != [0xff; 2]));
        // Nothing breaks in what is left.
        assert_eq!(pack_breakable(&p.ground, &|m| m).unwrap().breakable_sets, 0);
    }

    /// Glass whose back does not break has nothing to close its edges with once
    /// the wall is gone, numbered or not: it gets a back, on the same pane.
    #[test]
    fn a_pane_with_one_face_gets_the_other() {
        for (numbered, sets) in [(true, 2), (false, 1)] {
            let mut c = glazed();
            for s in [2, 4] {
                (c.surfaces[s].flags, c.surfaces[s].breakable) = (TWO_SIDED, -1);
            }
            if !numbered {
                c.surfaces.iter_mut().for_each(|s| s.breakable = -1);
            }
            let p = part(&c).unwrap().unwrap();
            let g = &p.glass[0];
            assert_eq!((p.glass.len(), g.surfaces.len()), (1, 4));
            for (front, back) in [(0, 2), (1, 3)] {
                let mut turned = crate::unpack16::polygon(g, back);
                turned.reverse();
                let front_ring = crate::unpack16::polygon(g, front);
                let k = turned.iter().position(|v| *v == front_ring[0]).unwrap();
                turned.rotate_left(k);
                assert_eq!(turned, front_ring);
                assert_eq!(g.surfaces[front].plane ^ g.surfaces[back].plane, i32::MIN);
            }
            let packed = pack_breakable(g, &|m| m).unwrap();
            assert_eq!(packed.breakable_sets, sets);
            assert!(packed.edges.chunks_exact(12).all(|e| e[8..10] != [0xff; 2] && e[10..12] != [0xff; 2]));
        }
    }

    /// A pane whose back is in the map but not in its tree: one definition has
    /// both faces, so one break clears both.
    #[test]
    fn a_back_the_tree_does_not_name_stays_with_its_front() {
        let mut c = glazed();
        // The leaf behind names nothing any more.
        (c.leaves[0].reference_count, c.leaves[0].first_reference) = (0, -1);
        let p = part(&c).unwrap().unwrap();
        assert_eq!((p.glass.len(), p.glass[0].surfaces.len()), (1, 4));
        assert_eq!(pack_breakable(&p.glass[0], &|m| m).unwrap().breakable_sets, 2);
    }

    /// Two leaves whose ranges overlap go on sharing what both name.
    #[test]
    fn leaves_that_share_references_go_on_sharing() {
        let mut c = glazed();
        // Leaf 0 names the back's list; leaf 1 the front's and the wall's; leaf
        // 2 the wall's alone, and a pane's that goes.
        let (wall, pane) = ((LEAF | 0) as i32, (LEAF | 1) as i32);
        c.bsp2d_references.extend([Bsp2dReference { plane: 1, node: wall }, Bsp2dReference { plane: 0, node: pane }]);
        c.leaves[1].reference_count = 2;
        c.leaves.push(Leaf { flags: TWO_SIDED_LEAF, reference_count: 2, first_reference: 2 });
        c.bsp3d_nodes.push(Bsp3dNode { plane: 1, back: (LEAF | 1) as i32, front: (LEAF | 2) as i32 });
        c.bsp3d_nodes[1].front = 2;
        let p = part(&c).unwrap().unwrap();
        let ranges = |t: &Collision| t.leaves.iter().map(|l| (l.first_reference, l.reference_count)).collect::<Vec<_>>();
        for (t, name) in [(&p.shell, "shell"), (&p.ground, "ground")] {
            assert_eq!((t.bsp2d_references.len(), ranges(t)), (3, vec![(0, 1), (1, 2), (2, 1)]), "{name}");
        }
    }

    #[test]
    fn the_glass_holds_nothing_solid() {
        let c = glazed();
        let down = |c: &Collision| tree_game(c, [0.5, 9.0, 7.0], [0.0, 0.0, -2.0]);
        assert_eq!(crate::raytest::classify(&c, [0.5, 9.0, 5.0]), None, "solid under the floor");
        let p = part(&c).unwrap().unwrap();
        assert!(crate::raytest::classify(&p.glass[0], [0.5, 9.0, 5.0]).is_some(), "open in the glass");
        assert!(down(&p.glass[0]).is_none());
        assert_eq!(crate::raytest::classify(&p.ground, [0.5, 9.0, 5.0]), None);
        assert_eq!(crate::raytest::classify(&p.shell, [0.5, 9.0, 5.0]), None);
        // Its box is the window's, not the map's.
        let b = p.glass[0].bounds().unwrap();
        assert_eq!((b.min, b.max), ([0.0, 9.6, 6.0], [2.0, 9.6, 8.0]));
    }

    #[test]
    fn glass_the_tree_does_not_reach_gets_a_piece() {
        let mut c = glazed();
        // The second shard goes missing from both leaves.
        for n in &mut c.bsp2d_nodes {
            for child in [&mut n.left, &mut n.right] {
                if [3, 4].contains(&(*child as u32 & !LEAF)) && *child < 0 {
                    *child = -1;
                }
            }
        }
        assert_eq!(shots(&c, 1.5), [None, None]);
        let p = part(&c).unwrap().unwrap();
        assert_eq!(p.glass.iter().map(|g| g.surfaces.len()).collect::<Vec<_>>(), [2, 2]);
        assert_eq!([0.5, 1.5].map(|x| shots(&p.glass[0], x)), [[Some(0), Some(1)], [None, None]]);
        assert_eq!([0.5, 1.5].map(|x| shots(&p.glass[1], x)), [[None, None], [Some(0), Some(1)]]);
        assert_eq!(pack_breakable(&p.glass[1], &|m| m).unwrap().breakable_sets, 1);
    }

    /// `c` with a tree of one leaf that names each surface of `named`.
    fn rooted(mut c: Collision, named: std::ops::Range<usize>) -> Collision {
        c.bsp3d_nodes = vec![Bsp3dNode { plane: 0, back: LEAF as i32, front: LEAF as i32 }];
        c.leaves = vec![Leaf { flags: 0, reference_count: named.len() as i16, first_reference: if named.is_empty() { -1 } else { 0 } }];
        c.bsp2d_references = named.map(|s| Bsp2dReference { plane: c.surfaces[s].plane, node: (LEAF | s as u32) as i32 }).collect();
        c
    }

    #[test]
    fn a_shard_that_bends_stays_one_set() {
        use crate::pack16::tests::{breaks, BENT};
        let c = window(BENT);
        let n = c.surfaces.len();
        let p = part(&rooted(c, 1..n)).unwrap().unwrap();
        assert_eq!(p.glass.len(), 1);
        let (sets, walks) = breaks(&pack_breakable(&p.glass[0], &|m| m).unwrap());
        assert_eq!(sets, 1);
        assert!(walks.iter().all(|(reached, all)| reached == all), "{walks:?}");
    }

    #[test]
    fn touching_shards_stay_apart_and_a_sheet_stays_whole() {
        use crate::pack16::tests::{breaks, TOUCHING};
        for (numbered, want) in [(true, 2), (false, 1)] {
            let mut c = window(TOUCHING);
            if !numbered {
                c.surfaces.iter_mut().for_each(|s| s.breakable = -1); // --whole-glass
            }
            let n = c.surfaces.len();
            let p = part(&rooted(c, 1..n)).unwrap().unwrap();
            let (sets, walks) = breaks(&pack_breakable(&p.glass[0], &|m| m).unwrap());
            assert_eq!(sets, want);
            if numbered {
                assert!(walks.iter().all(|(reached, all)| reached == all), "{walks:?}");
            }
        }
    }

    #[test]
    fn what_no_reference_names_stays_in_the_ground() {
        let mut c = glazed();
        for n in &mut c.bsp2d_nodes {
            if n.right == (LEAF | 5) as i32 {
                n.right = -1; // the grating's front: in the table, not in the tree
            }
        }
        assert_eq!(part(&c).unwrap().unwrap().ground.surfaces.len(), 3);
    }

    #[test]
    fn a_map_without_glass_is_left_alone() {
        let mut c = glazed();
        c.surfaces.iter_mut().for_each(|s| s.flags &= !BREAKABLE);
        assert!(part(&c).unwrap().is_none());
        assert!(pack(&c, &|m| m).is_ok());
    }
}
