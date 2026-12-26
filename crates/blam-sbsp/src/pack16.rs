//! Pack a CE collision BSP into the Meteorite 16-bit `collision bsp` tables.
//!
//! Element layouts, from the tag's own `blay` (dumped in
//! `defs/hce/tag-definitions.json`) and confirmed against `BSP_03_1_Chasm_old`:
//!
//! | block | bytes | layout |
//! |---|---|---|
//! | bsp3d nodes | 8 | `u16 plane`, `u24 back`, `u24 front` — `0xFFFFFF` none, bit 23 = leaf |
//! | planes | 16 | `f32 i j k d` |
//! | leaves | 8 | `u8 flags`, pad, `u16 bsp2d reference count`, `u32 first bsp2d reference` |
//! | bsp2d references | 4 | `i16 plane`, `i16 bsp2d node` — bit 15 = surface |
//! | bsp2d nodes | 16 | `f32 i j d`, `i16 left`, `i16 right` — bit 15 = surface |
//! | surfaces | 14 | `u16 plane`, `u16 first edge`, `i16 material`, `i16 breakable set`, `i16 breakable`, `u16 flags`, `u8 best-plane vertex`, pad |
//! | edges | 12 | six `u16`: start, end, forward, reverse, left surface, right surface |
//! | vertices | 16 | `f32 x y z`, `u16 first edge`, `i16 sink` |
//!
//! The bsp3d node packing was decoded from Chasm_old's 116-node shell: with
//! `0xFFFFFF` read as "none" and bit 23 as the leaf flag, every one of its 41
//! leaves is referenced exactly once and every non-root node exactly once
//! (`[plane 15][none][node 1]`, `[16][node 2][node 4]`, ...). The unreferenced
//! nodes are the roots the kd supernode points at with `0x4000_0000 | node`.
//!
//! CE plane references carry a flip bit in `0x8000_0000`; 2D references keep it
//! as the 16-bit sign, surfaces move it into the `plane negated` flag.
//!
//! Surface flags share their first four bits with CE (two sided, invisible,
//! climbable, breakable), though breakable is not carried: no breakable set is
//! written for it to name. The rest (invalid, conveyor, slip, plane negated,
//! pathfinding only) are Meteorite-only and stay clear.

use crate::ce::{Collision, Surface};
use crate::Error;

pub const NONE24: u32 = 0xff_ffff;
pub const LEAF24: u32 = 0x80_0000;
pub const SURFACE16: i16 = i16::MIN;

/// All eight tables packed, in `global_collision_bsp_struct` order (without the
/// supernodes, which CE has none of).
#[derive(Debug, Clone, Default)]
pub struct Packed {
    pub bsp3d_nodes: Vec<u8>,
    pub planes: Vec<u8>,
    pub leaves: Vec<u8>,
    pub bsp2d_references: Vec<u8>,
    pub bsp2d_nodes: Vec<u8>,
    pub surfaces: Vec<u8>,
    pub edges: Vec<u8>,
    pub vertices: Vec<u8>,
    /// Breakable surface sets the surfaces name ([`pack_breakable`]); 0 from
    /// [`pack`].
    pub breakable_sets: usize,
}

fn child24(ce: i32) -> u32 {
    if ce == -1 {
        NONE24
    } else if (ce as u32) & 0x8000_0000 != 0 {
        LEAF24 | ((ce as u32) & 0x7f_ffff)
    } else {
        (ce as u32) & 0x7f_ffff
    }
}

fn child16(ce: i32) -> i16 {
    if ce == -1 {
        -1
    } else if (ce as u32) & 0x8000_0000 != 0 {
        SURFACE16 | (((ce as u32) & 0x7fff) as i16)
    } else {
        (ce & 0x7fff) as i16
    }
}

fn u16_of(ce: i32) -> u16 {
    if ce == -1 {
        u16::MAX
    } else {
        ce as u16
    }
}

/// Map a CE material index into the Meteorite `collision materials` table.
pub trait MaterialMap {
    fn meteorite_index(&self, ce_material: i16) -> i16;
}

impl<F: Fn(i16) -> i16> MaterialMap for F {
    fn meteorite_index(&self, ce_material: i16) -> i16 {
        self(ce_material)
    }
}

/// Pack every table. `materials` remaps CE surface material indices.
pub fn pack(c: &Collision, materials: &dyn MaterialMap) -> Result<Packed, Error> {
    pack_with(c, materials, &[])
}

/// Pack every table keeping the breakable bit: each pane of breakable
/// surfaces ([`breakable_panes`]) names a set and its index in it, as the
/// shipped BSPs do (A15's cryo glass: two triangles a pane, the pane's index
/// in its set at +6, the set at +8, both triangles the same; sets of up to
/// 256, the set block's 32-byte bitfield). The caller writes
/// `breakable_sets` zeroed sets into the definition.
pub fn pack_breakable(c: &Collision, materials: &dyn MaterialMap) -> Result<Packed, Error> {
    let sets = |panes: &[Option<(u16, u16)>]| panes.iter().flatten().map(|&(set, _)| set as usize + 1).max().unwrap_or(0);
    let mut panes = breakable_panes(c);
    // The key table numbers a set in one byte. A definition with more sets
    // than that breaks by whole sheets, which are fewer. (District has the
    // most of Halo 2's multiplayer maps, 98.)
    if sets(&panes) > 256 {
        let mut whole = c.clone();
        whole.surfaces.iter_mut().for_each(|s| s.breakable = -1);
        panes = breakable_panes(&whole);
    }
    let mut p = pack_with(c, materials, &panes)?;
    p.breakable_sets = sets(&panes);
    Ok(p)
}

/// Start every polygon of numbered glass (`Surface::breakable`) at its lowest
/// corner, before the fan split. A shard in the middle of a window touches
/// only other shards, so the walk of a break never gets from its front to its
/// back; it clears the back because both faces are the same panes, polygon
/// for polygon. Triangle fans cut from the same corner keep them so, and
/// `split::fan_split_into` cuts numbered glass into nothing else. (Tombstone's
/// shard 2: 13 polygons a side, 5 of them past four corners. Cut from the
/// tag's own first edges, a shot broke the side it hit and left the other
/// solid.)
pub fn align_breakable(c: &mut Collision) {
    for i in 0..c.surfaces.len() {
        if c.surfaces[i].flags & 0x08 == 0 || c.surfaces[i].breakable == -1 {
            continue;
        }
        let corners = crate::unpack16::polygon(c, i);
        let Some(k) = (0..corners.len()).min_by_key(|&k| corner_key(corners[k])) else { continue };
        let mut e = c.surfaces[i].first_edge;
        for _ in 0..k {
            let edge = c.edges[e as usize];
            e = if edge.left == i as i32 { edge.forward } else { edge.reverse };
        }
        c.surfaces[i].first_edge = e;
    }
}

/// A corner's place, to 1/1024 wu.
pub(crate) fn corner_key(v: [f32; 3]) -> [i64; 3] {
    v.map(|x| (x * 1024.0).round() as i64)
}

/// Each breakable surface's (set, pane), as A15's cryo glass has them: a
/// pane is one polygon, its front and its mirrored back (the same corners),
/// because the simulation builds a pane's Havok shape from its seed surface
/// alone (HaloSimulation 0x3cc6a0); a set is a connected sheet of panes
/// (breakable surfaces on the same plane, compared by value either facing,
/// that share a corner), which a break floods across (0x265850). Sets past
/// 256 panes continue in the next set. `None` for the rest.
///
/// Halo 2 numbers the shards of a window (`Surface::breakable`) and breaks
/// one at a time, so surfaces of different numbers never share a set, however
/// they touch (Ivory Tower: 19 shards in 4 windows). A shard may bend:
/// surfaces of one number that share an edge are one set on any planes
/// (Headlong's shard 10). Glass without a number (-1), as all of Halo 2's
/// instanced geometry is (Turf's stairwell doors), goes by plane and corner
/// alone.
pub fn breakable_panes(c: &Collision) -> Vec<Option<(u16, u16)>> {
    let n = c.surfaces.len();
    let breakable: Vec<bool> = c.surfaces.iter().map(|s| s.flags & 0x08 != 0).collect();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut join = |a: usize, b: usize| {
        let (a, b) = (find(&mut parent, a), find(&mut parent, b));
        if a != b {
            parent[a.max(b)] = a.min(b);
        }
    };
    let key = corner_key;
    let mut by_corner: std::collections::HashMap<([i64; 4], [i64; 3], i8), usize> = std::collections::HashMap::new();
    for (i, s) in c.surfaces.iter().enumerate() {
        if !breakable[i] {
            continue;
        }
        let plane = {
            let p = &c.planes[((s.plane as u32) & 0x7fff_ffff) as usize];
            let sign = if p.n[0].abs() > 1e-4 { p.n[0].signum() } else if p.n[1].abs() > 1e-4 { p.n[1].signum() } else { p.n[2].signum() };
            [p.n[0] * sign, p.n[1] * sign, p.n[2] * sign, p.d * sign].map(|x| (x * 256.0).round() as i64)
        };
        for v in crate::unpack16::polygon(c, i) {
            match by_corner.entry((plane, key(v), s.breakable)) {
                std::collections::hash_map::Entry::Occupied(o) => join(i, *o.get()),
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(i);
                }
            }
        }
    }
    let number = |side: i32| {
        let s = usize::try_from(side).ok().and_then(|s| c.surfaces.get(s))?;
        (s.flags & 0x08 != 0 && s.breakable != -1).then_some(s.breakable)
    };
    for e in &c.edges {
        if number(e.left).is_some() && number(e.left) == number(e.right) {
            join(e.left as usize, e.right as usize);
        }
    }
    // Sheets in order of their first surface; panes in a sheet by their
    // sorted corners, in order of first surface.
    let mut sheets: Vec<usize> = Vec::new();
    let mut sheet_of: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut panes_in: Vec<std::collections::HashMap<Vec<[i64; 3]>, usize>> = Vec::new();
    let mut raw: Vec<Option<(usize, usize)>> = vec![None; n];
    for i in 0..n {
        if !breakable[i] {
            continue;
        }
        let r = find(&mut parent, i);
        let sheet = *sheet_of.entry(r).or_insert_with(|| {
            sheets.push(r);
            panes_in.push(std::collections::HashMap::new());
            sheets.len() - 1
        });
        let mut corners: Vec<[i64; 3]> = crate::unpack16::polygon(c, i).into_iter().map(key).collect();
        corners.sort();
        let next = panes_in[sheet].len();
        let pane = *panes_in[sheet].entry(corners).or_insert(next);
        raw[i] = Some((sheet, pane));
    }
    // A sheet past 256 panes takes further sets.
    let mut first_set = Vec::with_capacity(panes_in.len());
    let mut next_set = 0usize;
    for p in &panes_in {
        first_set.push(next_set);
        next_set += p.len().div_ceil(256).max(1);
    }
    raw.into_iter()
        .map(|r| r.map(|(sheet, pane)| ((first_set[sheet] + pane / 256) as u16, (pane % 256) as u16)))
        .collect()
}

/// For each open edge of a breakable surface (one side "none"): whether the
/// surface is its left side, and the breakable surface to name on the open
/// side ([`pack_with`]).
fn stitch_breakable(c: &Collision, panes: &[Option<(u16, u16)>]) -> std::collections::HashMap<usize, (bool, usize)> {
    let mut out = std::collections::HashMap::new();
    if panes.iter().all(|p| p.is_none()) {
        return out;
    }
    let key = |v: [f32; 3]| v.map(|x| (x * 1024.0).round() as i64);
    let corner = |vi: i32| key(c.vertices[vi as usize].point);
    let normal = |s: usize| {
        let p = c.planes[((c.surfaces[s].plane as u32) & 0x7fff_ffff) as usize];
        let flip = (c.surfaces[s].plane as u32) & 0x8000_0000 != 0;
        if flip { [-p.n[0], -p.n[1], -p.n[2]] } else { p.n }
    };
    // Every breakable surface by the corners of each of its edges.
    let mut by_edge: std::collections::HashMap<([i64; 3], [i64; 3]), Vec<usize>> = std::collections::HashMap::new();
    let ends = |e: &crate::ce::Edge| {
        let (a, b) = (corner(e.start), corner(e.end));
        if a <= b { (a, b) } else { (b, a) }
    };
    for e in &c.edges {
        for side in [e.left, e.right] {
            if let Ok(s) = usize::try_from(side) {
                if panes.get(s).copied().flatten().is_some() {
                    let list = by_edge.entry(ends(e)).or_default();
                    if !list.contains(&s) {
                        list.push(s);
                    }
                }
            }
        }
    }
    for (i, e) in c.edges.iter().enumerate() {
        let (side, open_left) = match (usize::try_from(e.left), usize::try_from(e.right)) {
            (Ok(l), Err(_)) => (l, false),
            (Err(_), Ok(r)) => (r, true),
            _ => continue,
        };
        if panes.get(side).copied().flatten().is_none() {
            continue;
        }
        let n = normal(side);
        let others: Vec<usize> = by_edge.get(&ends(e)).map(|l| l.iter().copied().filter(|&o| o != side).collect()).unwrap_or_default();
        let dot = |o: usize| { let m = normal(o); n[0] * m[0] + n[1] * m[1] + n[2] * m[2] };
        let pick = others.iter().copied().find(|&o| dot(o) > 0.99).or_else(|| others.iter().copied().find(|&o| dot(o) < -0.99));
        if let Some(o) = pick {
            out.insert(i, (!open_left, o));
        }
    }
    out
}

/// Breakable surfaces with an edge that [`stitch_breakable`] cannot close.
pub(crate) fn one_faced(c: &Collision) -> Vec<usize> {
    let panes = breakable_panes(c);
    let closed = stitch_breakable(c, &panes);
    let mut out: Vec<usize> = (c.edges.iter().enumerate())
        .filter(|(i, e)| (e.left == -1 || e.right == -1) && !closed.contains_key(i))
        .filter_map(|(_, e)| usize::try_from(e.left.max(e.right)).ok())
        .filter(|&s| panes.get(s).copied().flatten().is_some())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn pack_with(c: &Collision, materials: &dyn MaterialMap, panes: &[Option<(u16, u16)>]) -> Result<Packed, Error> {
    c.fits_16bit()?;
    let mut p = Packed::default();

    for n in &c.bsp3d_nodes {
        let word: u64 = (n.plane as u16 as u64)
            | ((child24(n.back) as u64) << 16)
            | ((child24(n.front) as u64) << 40);
        p.bsp3d_nodes.extend_from_slice(&word.to_le_bytes());
    }
    for pl in &c.planes {
        for v in pl.n.iter().chain(std::iter::once(&pl.d)) {
            p.planes.extend_from_slice(&v.to_le_bytes());
        }
    }
    for l in &c.leaves {
        p.leaves.push((l.flags & 0xff) as u8);
        p.leaves.push(0);
        p.leaves
            .extend_from_slice(&(l.reference_count.max(0) as u16).to_le_bytes());
        p.leaves
            .extend_from_slice(&(l.first_reference as u32).to_le_bytes());
    }
    for r in &c.bsp2d_references {
        p.bsp2d_references
            .extend_from_slice(&plane16(r.plane).to_le_bytes());
        p.bsp2d_references
            .extend_from_slice(&child16(r.node).to_le_bytes());
    }
    for n in &c.bsp2d_nodes {
        for v in &n.plane {
            p.bsp2d_nodes.extend_from_slice(&v.to_le_bytes());
        }
        p.bsp2d_nodes
            .extend_from_slice(&child16(n.left).to_le_bytes());
        p.bsp2d_nodes
            .extend_from_slice(&child16(n.right).to_le_bytes());
    }
    for (i, s) in c.surfaces.iter().enumerate() {
        let mut b = surface16(s, materials);
        if let Some(Some((set, pane))) = panes.get(i) {
            b[6..8].copy_from_slice(&(*pane as i16).to_le_bytes());
            b[8..10].copy_from_slice(&(*set as i16).to_le_bytes());
            let flags = u16::from_le_bytes([b[10], b[11]]) | 0x08;
            b[10..12].copy_from_slice(&flags.to_le_bytes());
        }
        p.surfaces.extend_from_slice(&b);
    }
    // A breakable pane is closed, as shipped glass is (A15's cryo panes: each
    // triangle twice, front and back on the same plane negated, every edge
    // naming a real surface): the simulation's break flood fill
    // (HaloSimulation 0x265850) reads the surface across every edge, and
    // across "none" (0xFFFF) it read past the table and crashed (Turf's
    // standalone glass triangles, 2026-11-10); with a stand-in neighbour
    // instead the pane did not stop a player. Each open edge of a breakable
    // surface names the breakable surface across the same two corners: one
    // facing the same way if there is one (the other half of a quad), else
    // the mirrored face. `crate::glass` gives a pane with one face the other,
    // so an edge that still names none is a bad table: better no map than one
    // that crashes on a shot.
    let open_partner = stitch_breakable(c, panes);
    for (i, e) in c.edges.iter().enumerate() {
        let (left, right) = match open_partner.get(&i) {
            Some(&(side_left, other)) if side_left => (e.left, other as i32),
            Some(&(_, other)) => (other as i32, e.right),
            None => (e.left, e.right),
        };
        let pane = |s: i32| usize::try_from(s).is_ok_and(|s| panes.get(s).copied().flatten().is_some());
        if (left == -1 && pane(right)) || (right == -1 && pane(left)) {
            return Err(Error::Staging(format!(
                "edge {i} of breakable surface {} names no surface on its other side",
                left.max(right)
            )));
        }
        for v in [e.start, e.end, e.forward, e.reverse, left, right] {
            p.edges.extend_from_slice(&u16_of(v).to_le_bytes());
        }
    }
    for v in &c.vertices {
        for x in &v.point {
            p.vertices.extend_from_slice(&x.to_le_bytes());
        }
        p.vertices
            .extend_from_slice(&u16_of(v.first_edge).to_le_bytes());
        p.vertices.extend_from_slice(&0i16.to_le_bytes());
    }
    Ok(p)
}

/// A CE plane reference keeps its flip bit (`0x8000_0000`, "the surface lies
/// on the back of the plane") as the sign bit of the 16-bit field: Chasm_old's
/// 2D references carry one such `-32768` (plane 0, negated).
fn plane16(ce: i32) -> i16 {
    let idx = ((ce as u32) & 0x7fff) as i16;
    if (ce as u32) & 0x8000_0000 != 0 {
        idx | i16::MIN
    } else {
        idx
    }
}

/// Meteorite surfaces name the plane unsigned and carry the flip as the
/// `plane negated` flag (bit 7), which is what Chasm_old's one negated
/// surface shows.
const PLANE_NEGATED: u16 = 0x80;

fn surface16(s: &Surface, materials: &dyn MaterialMap) -> [u8; 14] {
    let mut b = [0u8; 14];
    let negated = (s.plane as u32) & 0x8000_0000 != 0;
    b[0..2].copy_from_slice(&(((s.plane as u32) & 0x7fff) as u16).to_le_bytes());
    b[2..4].copy_from_slice(&u16_of(s.first_edge).to_le_bytes());
    b[4..6].copy_from_slice(&materials.meteorite_index(s.material).to_le_bytes());
    b[6..8].copy_from_slice(&(-1i16).to_le_bytes());
    b[8..10].copy_from_slice(&(-1i16).to_le_bytes());
    // CE bits 0..3 line up with Meteorite's first four flag options, but the
    // breakable bit (3) is dropped: the set and index above are written as -1,
    // and of the 122 shipped BSPs' 34,189,419 surfaces all 8,968 with the bit
    // name a set.
    let mut flags = (s.flags & 0x07) as u16;
    if negated {
        flags |= PLANE_NEGATED;
    }
    b[10..12].copy_from_slice(&flags.to_le_bytes());
    b[12] = 0;
    b[13] = 0;
    b
}

/// Which two world axes a 3D plane's 2D BSP works in, and in what order.
///
/// Determined from shipped data (`examples/roundtrip16.rs`): drop the axis the
/// normal is largest along, keep the other two in cyclic order when that
/// component is positive and swapped when it is negative. Scored 100% of
/// vertex checks on three definitions and 99.5% on the world shell; every
/// other candidate sat near chance.
///
/// This is the frame of a *plain* reference. A 2D reference whose plane index
/// carries the sign bit swaps the pair: use [`reference_axes`] for anything
/// that walks a 2D tree from its reference.
pub fn projection_axes(n: [f32; 3]) -> (usize, usize) {
    // `max_by` returns the LAST of equal maxima, so a tie between |x|, |y| and
    // |z| drops z before y before x: the engine's own z > y > x tie-break.
    // Do not replace this with a loop that keeps the first maximum.
    let a = (0..3)
        .max_by(|&i, &j| n[i].abs().partial_cmp(&n[j].abs()).unwrap())
        .unwrap();
    let (p, q) = ((a + 1) % 3, (a + 2) % 3);
    if n[a] > 0.0 {
        (p, q)
    } else {
        (q, p)
    }
}

/// The projection a 2D tree is built in, given the reference that reaches it.
///
/// A negated reference (sign bit set: the leaf sits on the back of the plane)
/// sees the plane from the other side, which flips the orientation of the
/// projected axes: the same as [`projection_axes`] of the negated normal. On
/// shipped definitions (`examples/probe_residual.rs`, `BSP_01_1_Start` def 5)
/// the unsigned frame puts 90 of 320 vertex checks on the wrong side and this
/// one none.
pub fn reference_axes(n: [f32; 3], negated: bool) -> (usize, usize) {
    let (u, v) = projection_axes(n);
    if negated {
        (v, u)
    } else {
        (u, v)
    }
}

/// The 3D plane a 2D node's split lines live in, and whether the reference
/// that reaches the node is negated. Together they fix the node's projection
/// ([`NodeFrame::axes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeFrame {
    pub plane: usize,
    pub negated: bool,
}

impl NodeFrame {
    pub fn axes(&self, c: &Collision) -> (usize, usize) {
        reference_axes(c.planes[self.plane].n, self.negated)
    }
}

/// The frame of each 2D node, found by walking down from every 2D reference.
/// A node unreachable from any reference maps to `None`. The first reference
/// to reach a node wins; the CE Blood Gulch shell and every shipped
/// `BSP_01_1_Start` definition have no 2D subtree reached under both signs.
pub fn node_frames(c: &Collision) -> Vec<Option<NodeFrame>> {
    let mut owner = vec![None; c.bsp2d_nodes.len()];
    for r in &c.bsp2d_references {
        let frame = NodeFrame {
            plane: (r.plane as u32 & 0x7fff) as usize,
            negated: (r.plane as u32) & 0x8000_0000 != 0,
        };
        let mut stack = vec![r.node];
        while let Some(child) = stack.pop() {
            if child == -1 || (child as u32) & 0x8000_0000 != 0 {
                continue;
            }
            let i = child as usize;
            if i >= owner.len() || owner[i].is_some() {
                continue;
            }
            owner[i] = Some(frame);
            stack.push(c.bsp2d_nodes[i].left);
            stack.push(c.bsp2d_nodes[i].right);
        }
    }
    owner
}

/// The 3D plane each 2D node belongs to (without the reference's sign; see
/// [`node_frames`] for the projection).
pub fn node_planes(c: &Collision) -> Vec<Option<usize>> {
    node_frames(c)
        .into_iter()
        .map(|f| f.map(|f| f.plane))
        .collect()
}

/// Translate the whole BSP by `delta` (world units) without touching its
/// topology: vertices move, a plane `n·x = d` becomes `n·x = d + n·t`, and
/// each 2D split line `i·u + j·v = d` — which lives in the projection of its
/// parent 3D plane, as its reference sees it — becomes `d + i·t[u] + j·t[v]`.
/// An earlier version left the 2D lines alone, which put every surface on the
/// wrong side of its splits after any sideways move; that is why transplanted
/// shells and definitions let the pawn through. A later one ignored the
/// reference's sign and so moved lines under negated references along the
/// swapped axes.
pub fn translate(c: &mut Collision, delta: [f32; 3]) {
    for v in &mut c.vertices {
        for a in 0..3 {
            v.point[a] += delta[a];
        }
    }
    for p in &mut c.planes {
        p.d += p.n[0] * delta[0] + p.n[1] * delta[1] + p.n[2] * delta[2];
    }
    let frames = node_frames(c);
    for (i, frame) in frames.iter().enumerate() {
        let Some(frame) = frame else { continue };
        let (u, v) = frame.axes(c);
        let node = &mut c.bsp2d_nodes[i];
        node.plane[2] += node.plane[0] * delta[u] + node.plane[1] * delta[v];
    }
}

/// The effective normal each 2D node's lines live under: its owning 3D
/// plane's normal, negated when the 2D reference that reaches it is.
fn node_normals(c: &Collision) -> Vec<Option<[f32; 3]>> {
    let mut owner = vec![None; c.bsp2d_nodes.len()];
    for r in &c.bsp2d_references {
        let Some(plane) = c.planes.get((r.plane as u32 & 0x7fff_ffff) as usize) else {
            continue;
        };
        let n = if (r.plane as u32) & 0x8000_0000 != 0 {
            [-plane.n[0], -plane.n[1], -plane.n[2]]
        } else {
            plane.n
        };
        let mut stack = vec![r.node];
        while let Some(child) = stack.pop() {
            if child == -1 || (child as u32) & 0x8000_0000 != 0 {
                continue;
            }
            let i = child as usize;
            if i >= owner.len() || owner[i].is_some() {
                continue;
            }
            owner[i] = Some(n);
            stack.push(c.bsp2d_nodes[i].left);
            stack.push(c.bsp2d_nodes[i].right);
        }
    }
    owner
}

/// Place a BSP in the world by an instance frame: `world = pos + scale *
/// (x*forward + y*left + z*up)`, for frames whose axes are each a signed world
/// axis (quarter-turn rotations, mirrors), which is what shipped instances
/// use. Exact, like [`translate`]: vertices and 3D planes transform, and each
/// 2D split line is rewritten for its plane's new projection. Under such a
/// frame local axis k becomes world axis `perm[k]` with sign `sign[k]`, so a
/// line `a*p[u] + b*p[v] = c` keeps its sides with its coefficients permuted
/// and signed and `c` scaled and shifted by the position.
pub fn transform(
    c: &mut Collision,
    forward: [f32; 3],
    left: [f32; 3],
    up: [f32; 3],
    scale: f32,
    pos: [f32; 3],
) -> Result<(), Error> {
    let axes = [forward, left, up];
    let mut perm = [0usize; 3];
    let mut sign = [0f32; 3];
    for k in 0..3 {
        let (j, v) = (0..3)
            .map(|j| (j, axes[k][j]))
            .max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap())
            .unwrap();
        if (v.abs() - 1.0).abs() > 1e-4 || (0..3).any(|o| o != j && axes[k][o].abs() > 1e-4) {
            return Err(Error::Other(format!(
                "frame axis {k} {:?} is not a signed world axis",
                axes[k]
            )));
        }
        perm[k] = j;
        sign[k] = v.signum();
    }
    let rot = |p: [f32; 3]| {
        let mut w = [0f32; 3];
        for k in 0..3 {
            w[perm[k]] += sign[k] * p[k];
        }
        w
    };
    let normals = node_normals(c);
    for (i, node) in c.bsp2d_nodes.iter_mut().enumerate() {
        let Some(n) = normals[i] else { continue };
        let (u, v) = projection_axes(n);
        let (u2, v2) = projection_axes(rot(n));
        let (a, b, d) = (node.plane[0], node.plane[1], node.plane[2]);
        let (au, bv) = (a * sign[u], b * sign[v]);
        let (a2, b2) = if perm[u] == u2 && perm[v] == v2 {
            (au, bv)
        } else if perm[u] == v2 && perm[v] == u2 {
            (bv, au)
        } else {
            return Err(Error::Other(format!(
                "2D node {i}: projection axes do not map"
            )));
        };
        node.plane = [a2, b2, d * scale + au * pos[perm[u]] + bv * pos[perm[v]]];
    }
    for v in &mut c.vertices {
        let w = rot(v.point);
        v.point = [
            pos[0] + scale * w[0],
            pos[1] + scale * w[1],
            pos[2] + scale * w[2],
        ];
    }
    for p in &mut c.planes {
        let n = rot(p.n);
        p.d = scale * p.d + n[0] * pos[0] + n[1] * pos[1] + n[2] * pos[2];
        p.n = n;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// One plane (z = 1), one 2D split on it (x = 0.5 in its projection), and
    /// four vertices on the plane either side of the split.
    fn split_square() -> Collision {
        use crate::ce::{Bsp2dNode, Bsp2dReference, Plane, Vertex};
        let v = |x: f32, y: f32| Vertex {
            point: [x, y, 1.0],
            first_edge: 0,
        };
        Collision {
            planes: vec![Plane {
                n: [0.0, 0.0, 1.0],
                d: 1.0,
            }],
            bsp2d_references: vec![Bsp2dReference { plane: 0, node: 0 }],
            bsp2d_nodes: vec![Bsp2dNode {
                plane: [1.0, 0.0, 0.5],
                left: 0x8000_0000u32 as i32,
                right: 0x8000_0001u32 as i32,
            }],
            vertices: vec![v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)],
            ..Default::default()
        }
    }

    /// One horizontal plane, one 2D split under it, reached by a reference
    /// that is plain or negated.
    fn one_split(negated: bool) -> Collision {
        use crate::ce::{Bsp2dNode, Bsp2dReference, Plane};
        Collision {
            planes: vec![Plane {
                n: [0.0, 0.0, 1.0],
                d: 0.0,
            }],
            bsp2d_references: vec![Bsp2dReference {
                plane: if negated { 0x8000_0000u32 as i32 } else { 0 },
                node: 0,
            }],
            bsp2d_nodes: vec![Bsp2dNode {
                // i·u + j·v = d with (i, j) = (1, 0): the first projected axis
                // is 0.
                plane: [1.0, 0.0, 0.0],
                left: 0x8000_0000u32 as i32,
                right: 0x8000_0001u32 as i32,
            }],
            ..Default::default()
        }
    }

    fn sides(c: &Collision) -> Vec<bool> {
        let n = &c.bsp2d_nodes[0];
        let (u, v) = projection_axes(c.planes[0].n);
        c.vertices
            .iter()
            .map(|x| n.plane[0] * x.point[u] + n.plane[1] * x.point[v] - n.plane[2] > 0.0)
            .collect()
    }

    /// A frame transform keeps every vertex on its side of every 2D split and
    /// on its plane, for quarter turns about each axis and mirrors, scaled and
    /// moved — the frames shipped instances use.
    #[test]
    fn transform_keeps_2d_sides_and_planes() {
        let before = sides(&split_square());
        let frames: [([f32; 3], [f32; 3], [f32; 3]); 4] = [
            ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), // quarter turn about z (instance 763)
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]), // quarter turn about x
            ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), // quarter turn about y
            ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]), // mirror in x
        ];
        for (f, l, u) in frames {
            let mut c = split_square();
            transform(&mut c, f, l, u, 0.328_084, [44.8, 67.14, 48.17]).unwrap();
            assert_eq!(sides(&c), before, "frame {f:?} {l:?} {u:?}");
            let p = &c.planes[0];
            for v in &c.vertices {
                let d = p.n[0] * v.point[0] + p.n[1] * v.point[1] + p.n[2] * v.point[2] - p.d;
                assert!(d.abs() < 1e-4, "vertex {:?} is {d} off its plane", v.point);
            }
        }
    }

    #[test]
    fn transform_refuses_a_frame_that_is_not_axis_aligned() {
        let mut c = split_square();
        let r = transform(
            &mut c,
            [0.7071, 0.7071, 0.0],
            [-0.7071, 0.7071, 0.0],
            [0.0, 0.0, 1.0],
            1.0,
            [0.0; 3],
        );
        assert!(r.is_err());
    }

    #[test]
    fn a_negated_reference_swaps_the_projection() {
        assert_eq!(reference_axes([0.0, 0.0, 1.0], false), (0, 1));
        assert_eq!(reference_axes([0.0, 0.0, 1.0], true), (1, 0));
        assert_eq!(
            reference_axes([0.0, 0.0, 1.0], true),
            projection_axes([0.0, 0.0, -1.0])
        );
        let frames = node_frames(&one_split(true));
        assert_eq!(
            frames,
            vec![Some(NodeFrame {
                plane: 0,
                negated: true
            })]
        );
    }

    #[test]
    fn translate_moves_a_split_along_its_references_axes() {
        // Plain: u = x, so the line x = 0 moves to x = 5.
        let mut c = one_split(false);
        translate(&mut c, [5.0, 7.0, 0.0]);
        assert_eq!(c.bsp2d_nodes[0].plane[2], 5.0);
        // Negated: u = y, so the same coefficients describe y = 0, which moves
        // to y = 7. Before the reference sign was folded in this gave 5.
        let mut c = one_split(true);
        translate(&mut c, [5.0, 7.0, 0.0]);
        assert_eq!(c.bsp2d_nodes[0].plane[2], 7.0);
    }

    #[test]
    fn ties_drop_z_then_y() {
        // |x| = |y| = |z|: z is dropped. |x| = |y| > |z|: y is dropped.
        assert_eq!(projection_axes([1.0, 1.0, 1.0]), (0, 1));
        assert_eq!(projection_axes([1.0, 1.0, 0.5]), (2, 0));
        assert_eq!(projection_axes([1.0, 0.5, 1.0]), (0, 1));
    }

    #[test]
    fn node_packing_matches_chasm_old() {
        // node 0 of Chasm_old: plane 15, back none, front node 1.
        let c = Collision {
            bsp3d_nodes: vec![crate::ce::Bsp3dNode {
                plane: 15,
                back: -1,
                front: 1,
            }],
            ..Default::default()
        };
        let p = pack(&c, &|m| m).unwrap();
        let word = u64::from_le_bytes(p.bsp3d_nodes[..8].try_into().unwrap());
        assert_eq!(word, 0x000001ffffff000f);
    }

    #[test]
    fn leaf_children_carry_bit_23() {
        let c = Collision {
            bsp3d_nodes: vec![crate::ce::Bsp3dNode {
                plane: 17,
                back: -1,
                front: 0x8000_0000u32 as i32,
            }],
            ..Default::default()
        };
        let p = pack(&c, &|m| m).unwrap();
        let word = u64::from_le_bytes(p.bsp3d_nodes[..8].try_into().unwrap());
        assert_eq!(word, 0x800000ffffff0011);
    }

    #[test]
    fn plane_flip_becomes_sign_or_flag() {
        assert_eq!(plane16(0x8000_0000u32 as i32), -32768);
        assert_eq!(plane16(7), 7);
        let s = Surface {
            plane: 0x8000_0005u32 as i32,
            first_edge: 0,
            flags: 1,
            breakable: -1,
            material: 0,
        };
        let b = surface16(&s, &|m| m);
        assert_eq!(u16::from_le_bytes([b[0], b[1]]), 5);
        assert_eq!(u16::from_le_bytes([b[10], b[11]]), 0x81);

        // Two-sided and breakable: the breakable bit has no set to name, so it
        // is not carried.
        let b = surface16(&Surface { flags: 0x9, ..s }, &|m| m);
        assert_eq!(u16::from_le_bytes([b[10], b[11]]), 0x81);
    }

    #[test]
    fn surface_references_keep_the_sign_bit() {
        assert_eq!(child16(0x8000_0018u32 as i32), -32744);
        assert_eq!(child16(3), 3);
        assert_eq!(child16(-1), -1);
    }

    #[test]
    fn pack_breakable_preserves_breakable_and_climbable_flags_and_sets() {
        use crate::ce::{Edge, Plane, Vertex};
        let mut c = Collision {
            planes: vec![
                Plane { n: [0.0, 0.0, 1.0], d: 0.0 },
                Plane { n: [1.0, 0.0, 0.0], d: 1.0 },
            ],
            vertices: vec![
                Vertex { point: [0.0, 0.0, 0.0], first_edge: 0 },
                Vertex { point: [1.0, 0.0, 0.0], first_edge: 1 },
                Vertex { point: [0.0, 1.0, 0.0], first_edge: 2 },
                Vertex { point: [1.0, 0.0, 1.0], first_edge: 3 },
                Vertex { point: [1.0, 1.0, 1.0], first_edge: 4 },
                Vertex { point: [1.0, 0.0, 2.0], first_edge: 5 },
            ],
            edges: vec![
                Edge { start: 0, end: 1, forward: 1, reverse: -1, left: 0, right: -1 },
                Edge { start: 1, end: 2, forward: 2, reverse: -1, left: 0, right: -1 },
                Edge { start: 2, end: 0, forward: 0, reverse: -1, left: 0, right: -1 },
                Edge { start: 3, end: 4, forward: 4, reverse: -1, left: 1, right: -1 },
                Edge { start: 4, end: 5, forward: 5, reverse: -1, left: 1, right: -1 },
                Edge { start: 5, end: 3, forward: 3, reverse: -1, left: 1, right: -1 },
                Edge { start: 1, end: 0, forward: 7, reverse: -1, left: 2, right: -1 },
                Edge { start: 0, end: 2, forward: 8, reverse: -1, left: 2, right: -1 },
                Edge { start: 2, end: 1, forward: 6, reverse: -1, left: 2, right: -1 },
            ],
            surfaces: vec![
                // Surface 0: breakable + two-sided + invisible + negated plane.
                Surface {
                    plane: 0x8000_0000u32 as i32,
                    first_edge: 0,
                    flags: 0x0b,
                    breakable: -1,
                    material: 2,
                },
                // Surface 1: climbable ladder (not breakable).
                Surface {
                    plane: 1,
                    first_edge: 3,
                    flags: 0x05,
                    breakable: -1,
                    material: 5,
                },
                // Surface 2: the back of surface 0, which closes its edges.
                Surface {
                    plane: 0,
                    first_edge: 6,
                    flags: 0x0b,
                    breakable: -1,
                    material: 2,
                },
            ],
            ..Default::default()
        };
        let p = pack_breakable(&c, &|m| m + 10).unwrap();
        assert_eq!(p.breakable_sets, 1);
        let s0 = &p.surfaces[0..14];
        assert_eq!(i16::from_le_bytes([s0[4], s0[5]]), 12);
        assert_eq!(i16::from_le_bytes([s0[6], s0[7]]), 0); // pane 0
        assert_eq!(i16::from_le_bytes([s0[8], s0[9]]), 0); // set 0
        assert_eq!(u16::from_le_bytes([s0[10], s0[11]]), 0x8b); // two_sided | invisible | breakable | negated

        let s1 = &p.surfaces[14..28];
        assert_eq!(i16::from_le_bytes([s1[4], s1[5]]), 15);
        assert_eq!(i16::from_le_bytes([s1[6], s1[7]]), -1);
        assert_eq!(i16::from_le_bytes([s1[8], s1[9]]), -1);
        assert_eq!(u16::from_le_bytes([s1[10], s1[11]]), 0x05); // two_sided | climbable

        // Plain pack() keeps climbable but drops breakable.
        let plain = pack(&c, &|m| m).unwrap();
        assert_eq!(plain.breakable_sets, 0);
        assert_eq!(u16::from_le_bytes([plain.surfaces[10], plain.surfaces[11]]), 0x83);
        assert_eq!(u16::from_le_bytes([plain.surfaces[24], plain.surfaces[25]]), 0x05);
        let _ = &mut c;
    }

    /// A polygon of a map's glass: its surface, Halo 2's number for it, its
    /// plane and whether it faces the back of it, its corners in the tag's
    /// order from its first edge, and the surface across each edge (0 for the
    /// wall, or for a shard left out here).
    pub(crate) type Shard = (i32, i8, i32, bool, &'static [[f32; 3]], &'static [i32]);

    /// Headlong's shards 30 and 35: neighbours in one window. Shard 30 only
    /// touches the wall and other shards, so its two faces share no edge.
    pub(crate) const TOUCHING: (&[crate::ce::Plane], &[Shard]) = (&[crate::ce::Plane { n: [0.0, 1.0, 0.0], d: 9.6 }], &[
        (6967, 30, 0, false, &[[-15.5, 9.6, 7.85], [-15.4625, 9.6, 7.9994], [-15.3743, 9.6, 7.9714], [-15.0665, 9.6, 6.9528], [-15.4657, 9.6, 7.2848]], &[0, 0, 6987, 7009, 0]),
        (6968, 30, 0, true, &[[-15.4625, 9.6, 7.9994], [-15.5, 9.6, 7.85], [-15.4657, 9.6, 7.2848], [-15.0665, 9.6, 6.9528], [-15.3743, 9.6, 7.9714]], &[0, 0, 7010, 6988, 0]),
        (6987, 30, 0, false, &[[-15.3743, 9.6, 7.9714], [-15.2922, 9.6, 8.05], [-15.1345, 9.6, 7.8535], [-15.0201, 9.6, 7.3907], [-15.0665, 9.6, 6.9528]], &[0, 0, 0, 0, 6967]),
        (6988, 30, 0, true, &[[-15.2922, 9.6, 8.05], [-15.3743, 9.6, 7.9714], [-15.0665, 9.6, 6.9528], [-15.0201, 9.6, 7.3907], [-15.1345, 9.6, 7.8535]], &[0, 6968, 0, 0, 0]),
        (7005, 35, 0, false, &[[-15.3938, 9.6, 6.4501], [-15.4682, 9.6, 6.5156], [-15.4475, 9.6, 6.7023], [-14.9886, 9.6, 6.4501]], &[0, 0, 7009, 7006]),
        (7006, 35, 0, true, &[[-15.4682, 9.6, 6.5156], [-15.3938, 9.6, 6.4501], [-14.9886, 9.6, 6.4501], [-15.4475, 9.6, 6.7023]], &[0, 7005, 7010, 0]),
        (7009, 35, 0, false, &[[-15.4475, 9.6, 6.7023], [-15.5, 9.6, 6.769], [-15.5, 9.6, 7.1448], [-15.4657, 9.6, 7.2848], [-15.0665, 9.6, 6.9528], [-14.9886, 9.6, 6.4501]], &[0, 7010, 0, 6967, 0, 7005]),
        (7010, 35, 0, true, &[[-15.5, 9.6, 6.769], [-15.4475, 9.6, 6.7023], [-14.9886, 9.6, 6.4501], [-15.0665, 9.6, 6.9528], [-15.4657, 9.6, 7.2848], [-15.5, 9.6, 7.1448]], &[0, 7006, 0, 6968, 0, 7009]),
    ]);

    /// Headlong's shard 10: one number over four planes.
    pub(crate) const BENT: (&[crate::ce::Plane], &[Shard]) = (&[
        crate::ce::Plane { n: [0.0, 1.0, 0.0], d: -5.3471 },
        crate::ce::Plane { n: [-0.0625, 0.9819, -0.179], d: -6.0188 },
        crate::ce::Plane { n: [0.3983, 0.8966, -0.1936], d: -13.979 },
        crate::ce::Plane { n: [-0.0746, 0.8638, 0.4982], d: 1.8979 },
    ], &[
        (4899, 10, 0, false, &[[-17.6125, -5.347, 10.4421], [-17.9297, -5.347, 10.5529], [-17.9727, -5.347, 10.7015], [-17.8396, -5.347, 10.753], [-17.2444, -5.347, 10.753], [-17.2334, -5.347, 10.6698], [-17.369, -5.347, 10.572]], &[4911, 0, 0, 4900, 0, 0, 4901]),
        (4900, 10, 0, true, &[[-17.9297, -5.347, 10.5529], [-17.6125, -5.347, 10.4421], [-17.369, -5.347, 10.572], [-17.2334, -5.347, 10.6698], [-17.2444, -5.347, 10.753], [-17.8396, -5.347, 10.753], [-17.9727, -5.347, 10.7015]], &[4912, 4902, 0, 0, 4899, 0, 0]),
        (4901, 10, 0, false, &[[-17.6125, -5.347, 10.4421], [-17.369, -5.347, 10.572], [-17.4204, -5.347, 10.4316], [-17.5191, -5.347, 10.4127]], &[4899, 0, 0, 0]),
        (4902, 10, 0, true, &[[-17.6125, -5.347, 10.4421], [-17.5191, -5.347, 10.4127], [-17.4204, -5.347, 10.4316], [-17.369, -5.347, 10.572]], &[0, 0, 0, 4900]),
        (4911, 10, 1, false, &[[-17.9297, -5.347, 10.5529], [-17.6125, -5.347, 10.4421], [-17.9377, -5.3695, 10.4324]], &[4899, 4967, 4963]),
        (4912, 10, 1, true, &[[-17.6125, -5.347, 10.4421], [-17.9297, -5.347, 10.5529], [-17.9377, -5.3695, 10.4324]], &[4900, 4964, 4968]),
        (4963, 10, 2, false, &[[-17.9297, -5.347, 10.5529], [-17.9377, -5.3695, 10.4324], [-17.9955, -5.347, 10.4176]], &[4911, 0, 0]),
        (4964, 10, 2, true, &[[-17.9377, -5.3695, 10.4324], [-17.9297, -5.347, 10.5529], [-17.9955, -5.347, 10.4176]], &[4912, 0, 0]),
        (4967, 10, 3, false, &[[-17.9377, -5.3695, 10.4324], [-17.6125, -5.347, 10.4421], [-17.8964, -5.347, 10.3996]], &[4911, 0, 0]),
        (4968, 10, 3, true, &[[-17.6125, -5.347, 10.4421], [-17.9377, -5.3695, 10.4324], [-17.8964, -5.347, 10.3996]], &[4912, 0, 0]),
    ]);

    /// The polygons as a collision BSP's tables: surface 0 the wall, then one
    /// a row, each edge shared by the two surfaces the tag has on it.
    pub(crate) fn window((planes, rows): (&[crate::ce::Plane], &[Shard])) -> Collision {
        use crate::ce::{Edge, Vertex};
        let mut c = Collision { planes: planes.to_vec(), ..Default::default() };
        c.surfaces.push(Surface { plane: 0, first_edge: -1, flags: 0, breakable: -1, material: 0 });
        let vertex = |c: &mut Collision, p: [f32; 3]| {
            c.vertices.iter().position(|v| v.point == p).unwrap_or_else(|| {
                c.vertices.push(Vertex { point: p, first_edge: 0 });
                c.vertices.len() - 1
            }) as i32
        };
        let mut own: Vec<Vec<usize>> = Vec::new();
        for (r, &(_, number, plane, back, corners, across)) in rows.iter().enumerate() {
            let s = r as i32 + 1;
            let mut edges = Vec::new();
            for (k, &other) in across.iter().enumerate() {
                let (a, b) = (vertex(&mut c, corners[k]), vertex(&mut c, corners[(k + 1) % corners.len()]));
                let o = rows[..r].iter().position(|q| q.0 == other);
                let made = o.and_then(|o| own[o].iter().copied().find(|&e| c.edges[e].start == b && c.edges[e].end == a && c.edges[e].right == -1));
                edges.push(match made {
                    Some(e) => {
                        c.edges[e].right = s;
                        e
                    }
                    None => {
                        let wall = if other == 0 { 0 } else { -1 };
                        c.edges.push(Edge { start: a, end: b, forward: -1, reverse: -1, left: s, right: wall });
                        c.edges.len() - 1
                    }
                });
            }
            for (k, &e) in edges.iter().enumerate() {
                let next = edges[(k + 1) % edges.len()] as i32;
                if c.edges[e].left == s { c.edges[e].forward = next } else { c.edges[e].reverse = next }
            }
            c.surfaces.push(Surface {
                plane: plane | if back { 0x8000_0000u32 as i32 } else { 0 },
                first_edge: edges[0] as i32,
                flags: 0x09,
                breakable: number,
                material: 54,
            });
            own.push(edges);
        }
        assert!(c.edges.iter().all(|e| e.left >= 0 && e.right >= 0), "a window is closed");
        c
    }

    /// The sets of a packed window and, for each surface of one, how many of
    /// its set's panes a break there clears: the simulation's walk, across
    /// every edge into surfaces of the same set (HaloSimulation 0x266450).
    pub(crate) fn breaks(p: &Packed) -> (usize, Vec<(usize, usize)>) {
        let at = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
        let name = |s: usize| (at(&p.surfaces, s * 14 + 8), at(&p.surfaces, s * 14 + 6));
        let n = p.surfaces.len() / 14;
        let mut out = Vec::new();
        for start in (0..n).filter(|&s| name(s).0 != 0xffff) {
            let set = name(start).0;
            let (mut seen, mut stack) = (vec![start], vec![start]);
            while let Some(s) = stack.pop() {
                let first = at(&p.surfaces, s * 14 + 2);
                let mut e = first;
                loop {
                    let right = at(&p.edges, e * 12 + 10) == s;
                    let other = at(&p.edges, e * 12 + if right { 8 } else { 10 });
                    assert!(other < n, "the walk reads surface {other} of {n}");
                    if name(other).0 == set && !seen.contains(&other) {
                        seen.push(other);
                        stack.push(other);
                    }
                    e = at(&p.edges, e * 12 + if right { 6 } else { 4 });
                    if e == first {
                        break;
                    }
                }
            }
            let distinct = |of: &mut dyn Iterator<Item = usize>| of.map(|s| name(s).1).collect::<std::collections::BTreeSet<_>>().len();
            out.push((distinct(&mut seen.iter().copied()), distinct(&mut (0..n).filter(|&s| name(s).0 == set))));
        }
        (p.breakable_sets, out)
    }

    #[test]
    fn touching_shards_break_one_at_a_time() {
        let c = window(TOUCHING);
        let panes = breakable_panes(&c);
        let sets: Vec<u16> = panes[1..].iter().map(|p| p.unwrap().0).collect();
        assert_eq!(sets, [0, 0, 0, 0, 1, 1, 1, 1]);

        // Without Halo 2's numbers (its instanced glass has none) the two are
        // one sheet, as they touch in one plane.
        let mut plain = c.clone();
        plain.surfaces.iter_mut().for_each(|s| s.breakable = -1);
        assert_eq!(breakable_panes(&plain)[1..].iter().map(|p| p.unwrap().0).max(), Some(0));
    }

    #[test]
    fn a_shards_break_clears_both_its_faces() {
        let mut c = window(TOUCHING);
        align_breakable(&mut c);
        crate::split::fan_split_fit(&mut c, 4);
        let (sets, walks) = breaks(&pack_breakable(&c, &|m| m).unwrap());
        assert_eq!(sets, 2);
        assert!(walks.iter().all(|(reached, all)| reached == all), "{walks:?}");
    }

    #[test]
    fn a_level_cut_into_quads_still_breaks_both_faces() {
        // A level past the 16-bit tables as triangles is cut into quads. The
        // glass is not: a five-cornered face and its back, cut into a quad
        // and a triangle each, would share no pane.
        let mut c = window(TOUCHING);
        align_breakable(&mut c);
        crate::split::fan_split_into(&mut c, 4, 4);
        let (sets, walks) = breaks(&pack_breakable(&c, &|m| m).unwrap());
        assert_eq!(sets, 2);
        assert!(walks.iter().all(|(reached, all)| reached == all), "{walks:?}");
    }

    #[test]
    fn a_shard_that_bends_is_one_set() {
        let mut c = window(BENT);
        assert_eq!(breakable_panes(&c)[1..].iter().map(|p| p.unwrap().0).max(), Some(0));
        align_breakable(&mut c);
        crate::split::fan_split_fit(&mut c, 4);
        let (sets, walks) = breaks(&pack_breakable(&c, &|m| m).unwrap());
        assert_eq!(sets, 1);
        assert!(walks.iter().all(|(reached, all)| reached == all), "{walks:?}");
    }

    #[test]
    fn numbered_glass_with_no_neighbour_does_not_pack() {
        let mut c = window(TOUCHING);
        // Shard 30's edge to the wall, its other side lost.
        let e = c.edges.iter().position(|e| e.left == 1 && e.right == 0).unwrap();
        c.edges[e].right = -1;
        // Its mirrored face closes the edge, as it does glass without a number.
        assert!(pack_breakable(&c, &|m| m).is_ok());
        for back in [2, 4] {
            c.surfaces[back].flags = 0x01;
        }
        assert!(pack_breakable(&c, &|m| m).is_err());
    }

    #[test]
    fn more_sets_than_a_byte_holds_break_by_the_sheet() {
        // Shard 35's first polygon, 300 times in a row, corner to corner.
        let mut c = window((TOUCHING.0, &[(1, 0, 0, false, TOUCHING.1[4].4, &[0, 0, 0, 0])]));
        let (surface, edges, vertices) = (c.surfaces[1], c.edges.clone(), c.vertices.clone());
        let step = vertices[3].point[0] - vertices[0].point[0];
        for k in 1..300 {
            let (s, e, v) = (c.surfaces.len() as i32, c.edges.len() as i32, c.vertices.len() as i32);
            c.surfaces.push(Surface { first_edge: e, breakable: (k % 2) as i8, ..surface });
            c.edges.extend(edges.iter().map(|q| crate::ce::Edge { start: q.start + v, end: q.end + v, forward: q.forward + e, left: s, ..*q }));
            c.vertices.extend(vertices.iter().map(|q| crate::ce::Vertex { point: [q.point[0] + step * k as f32, q.point[1], q.point[2]], ..*q }));
        }
        assert_eq!(breakable_panes(&c).iter().flatten().map(|p| p.0).max(), Some(299));
        // One sheet of 300 panes: two sets, as a set holds 256.
        assert_eq!(pack_breakable(&c, &|m| m).unwrap().breakable_sets, 2);
    }
}
