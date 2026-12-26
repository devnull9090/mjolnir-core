//! Fan-split collision polygons with more than `max` vertices.
//!
//! Every shipped Meteorite definition is triangles and quads (surveyed on
//! `BSP_01_1_Start`: 3,152 + 53, 398 + 26, 46 + 6); classic CE collision
//! carries convex polygons of up to eight. With correct 2D data the simulation
//! reaches those surfaces and dies, so they are split before packing. The
//! winged-edge tables are rewired for the pieces, and each 2D leaf that named
//! the polygon becomes a chain of 2D nodes along the fan's diagonals so a
//! point in the old polygon still resolves to exactly one piece.

use crate::ce::{Bsp2dNode, Bsp2dReference, Bsp3dNode, Collision, Edge, Leaf, Surface, Vertex};
use crate::pack16::{node_frames, reference_axes};
use crate::Error;

const SURFACE_FLAG: u32 = 0x8000_0000;

/// One polygon as the walker sees it: vertex indices and the edge index that
/// carries each step, in loop order.
pub(crate) struct Loop {
    pub(crate) verts: Vec<i32>,
    edges: Vec<usize>,
}

pub(crate) fn walk(c: &Collision, s: usize) -> Option<Loop> {
    let surface = c.surfaces.get(s)?;
    if surface.first_edge < 0 {
        return None;
    }
    let first = surface.first_edge as usize;
    let mut e = first;
    let mut verts = Vec::new();
    let mut edges = Vec::new();
    for _ in 0..256 {
        let edge = c.edges.get(e)?;
        let (v, next) = if edge.left == s as i32 {
            (edge.start, edge.forward)
        } else {
            (edge.end, edge.reverse)
        };
        verts.push(v);
        edges.push(e);
        if next < 0 {
            return None;
        }
        e = next as usize;
        if e == first {
            break;
        }
    }
    Some(Loop { verts, edges })
}

/// Set the next-edge pointer on the side of `edge` that `owner` traverses.
fn set_next(edge: &mut Edge, owner: i32, next: i32, old_owner: i32) {
    if edge.left == old_owner {
        edge.left = owner;
        edge.forward = next;
    } else {
        edge.right = owner;
        edge.reverse = next;
    }
}

/// Append the chain of 2D nodes that splits a fan's pieces along its
/// diagonals, in the projection `(u, w)`, and return its root. `v` is the
/// polygon, `ks` the fan steps and `pieces` the surfaces of
/// [`fan_split_into`].
fn fan_chain(
    c: &mut Collision,
    v: &[i32],
    ks: &[usize],
    pieces: &[i32],
    (u, w): (usize, usize),
) -> i32 {
    let m = pieces.len();
    let proj = |c: &Collision, vi: i32| -> [f32; 2] {
        let p = c.vertices[vi as usize].point;
        [p[u], p[w]]
    };
    let p0 = proj(c, v[0]);
    // Build from the far end so each node's "rest" child already exists.
    let mut rest: i32 = (SURFACE_FLAG | pieces[m - 1] as u32) as i32; // last piece
    for j in (1..m).rev() {
        let pk = proj(c, v[ks[j]]);
        let dir = [pk[0] - p0[0], pk[1] - p0[1]];
        let len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(1e-9);
        let nrm = [dir[1] / len, -dir[0] / len];
        let d = nrm[0] * p0[0] + nrm[1] * p0[1];
        let near = (SURFACE_FLAG | pieces[j - 1] as u32) as i32;
        // A vertex of piece j-1 off the diagonal.
        let far_vertex = proj(c, v[ks[j] - 1]);
        let side = nrm[0] * far_vertex[0] + nrm[1] * far_vertex[1] - d;
        // Right child is the positive side of the line.
        let (left, right) = if side > 0.0 {
            (rest, near)
        } else {
            (near, rest)
        };
        let node = c.bsp2d_nodes.len() as i32;
        c.bsp2d_nodes.push(Bsp2dNode {
            plane: [nrm[0], nrm[1], d],
            left,
            right,
        });
        rest = node;
    }
    rest
}

/// Split every polygon with more than `max` vertices into triangles. Returns
/// how many were split and how many 2D references/leaves were rewritten.
pub fn fan_split(c: &mut Collision, max: usize) -> (usize, usize) {
    fan_split_into(c, max, 3)
}

/// [`fan_split`] into triangles when the result fits the 16-bit tables, into
/// quads (shipped definitions carry those too) when it does not: Coldsnap's
/// BSP is 35,173 surfaces as triangles and 32,257 as quads, under the 32,767
/// limit. Maps that fit split exactly as before.
pub fn fan_split_fit(c: &mut Collision, max: usize) -> (usize, usize) {
    let mut tri = c.clone();
    let r = fan_split(&mut tri, max);
    if tri.fits_16bit().is_ok() || max < 4 {
        *c = tri;
        return r;
    }
    fan_split_into(c, max, 4)
}

/// Split every polygon with more than `max` vertices into a fan of convex
/// pieces of at most `piece` vertices (3 or more), all sharing the polygon's
/// first vertex. Returns how many were split and how many 2D
/// references/leaves were rewritten.
pub fn fan_split_into(c: &mut Collision, max: usize, piece: usize) -> (usize, usize) {
    let piece = piece.max(3);
    let mut split_count = 0;
    let mut rewired = 0;
    let original_surfaces = c.surfaces.len();
    // A split leaves every node that exists now under the reference it had,
    // and the nodes it adds only name pieces of polygons already split, so
    // these frames hold for the whole loop and only these nodes need rewiring.
    let frames = node_frames(c);

    for s in 0..original_surfaces {
        let Some(lp) = walk(c, s) else { continue };
        let n = lp.verts.len();
        if n <= max {
            continue;
        }
        split_count += 1;
        let template: Surface = c.surfaces[s];
        // Numbered glass is cut into triangles whatever the rest is: its
        // front and its back are one pane a piece (`pack16::align_breakable`),
        // and fans of quads run the other way round do not match.
        let piece = if template.flags & 0x08 != 0 && template.breakable != -1 { 3 } else { piece };
        let v = &lp.verts;
        let e = &lp.edges;

        // Piece j is (v0, v_ks[j], ..., v_ks[j+1]): `piece - 2` fan steps
        // each, the last one whatever is left. Edge e[i] carries v_i -> v_i+1.
        let mut ks = vec![1usize];
        while *ks.last().unwrap() < n - 1 {
            let k = *ks.last().unwrap();
            ks.push((k + piece - 2).min(n - 1));
        }
        let m = ks.len() - 1;
        // Piece 0 keeps index s.
        let mut pieces: Vec<i32> = vec![s as i32];
        for _ in 1..m {
            pieces.push(c.surfaces.len() as i32);
            c.surfaces.push(template);
        }
        // Diagonal j (j = 1..m) runs v0 -> v_ks[j]; piece j has it on the
        // left, piece j-1 on the right.
        let mut diag: Vec<i32> = vec![-1]; // index by j
        for j in 1..m {
            diag.push(c.edges.len() as i32);
            c.edges.push(Edge {
                start: v[0],
                end: v[ks[j]],
                forward: -1,
                reverse: -1,
                left: pieces[j],
                right: pieces[j - 1],
            });
        }

        for j in 0..m {
            let p = pieces[j];
            let opening = if j == 0 { e[0] as i32 } else { diag[j] };
            let closing = if j == m - 1 {
                e[n - 1] as i32
            } else {
                diag[j + 1]
            };
            // opening -> e[ks[j]] .. e[ks[j+1]-1] -> closing -> opening.
            let mut seq = vec![opening];
            seq.extend((ks[j]..ks[j + 1]).map(|i| e[i] as i32));
            seq.push(closing);
            for (q, &edge) in seq.iter().enumerate() {
                let next = seq[(q + 1) % seq.len()];
                if j > 0 && q == 0 {
                    // Diagonal j, traversed start->end by piece j: its left side.
                    c.edges[edge as usize].forward = next;
                } else if j + 1 < m && q == seq.len() - 1 {
                    // Diagonal j+1, traversed end->start by piece j: its right side.
                    c.edges[edge as usize].reverse = next;
                } else {
                    set_next(&mut c.edges[edge as usize], p, next, s as i32);
                }
            }
            c.surfaces[p as usize].first_edge = opening;
        }

        // The 2D side: a chain of split lines along the diagonals. A 2D tree
        // is read in the frame of the reference that reaches it, and a
        // negated reference swaps the projected axes, so the chain is built
        // once per sign the polygon is reached under, and each reacher is
        // pointed at the chain in its own frame.
        let plane_index = (template.plane as u32 & 0x7fff) as usize;
        let normal = c.planes[plane_index].n;
        let target = (SURFACE_FLAG | s as u32) as i32;
        let mut signs: Vec<bool> = Vec::new();
        for r in &c.bsp2d_references {
            if r.node == target {
                signs.push((r.plane as u32) & SURFACE_FLAG != 0);
            }
        }
        for (i, node) in c.bsp2d_nodes[..frames.len()].iter().enumerate() {
            if node.left == target || node.right == target {
                signs.push(frames[i].is_some_and(|f| f.negated));
            }
        }
        signs.sort_unstable();
        signs.dedup();
        if signs.is_empty() {
            signs.push(false);
        }
        let mut roots = [None, None];
        for &negated in &signs {
            let axes = reference_axes(normal, negated);
            roots[negated as usize] = Some(fan_chain(c, v, &ks, &pieces, axes));
        }
        let root_for = |negated: bool| {
            roots[negated as usize]
                .or(roots[!negated as usize])
                .unwrap()
        };
        for r in &mut c.bsp2d_references {
            if r.node == target {
                r.node = root_for((r.plane as u32) & SURFACE_FLAG != 0);
                rewired += 1;
            }
        }
        for (i, node) in c.bsp2d_nodes[..frames.len()].iter_mut().enumerate() {
            let negated = frames[i].is_some_and(|f| f.negated);
            if node.left == target {
                node.left = root_for(negated);
                rewired += 1;
            }
            if node.right == target {
                node.right = root_for(negated);
                rewired += 1;
            }
        }
    }
    (split_count, rewired)
}

/// Move the standalone surfaces `first..` out of `c` into collisions of at
/// most `max` surfaces each.
///
/// They are the scenery `tools/level/merge_ce_collision.py` appends after a
/// staged BSP's own surfaces: polygons the BSP tree never reaches, each with
/// its own plane, edge ring and vertices, appended after the BSP's. Havok
/// reaches them through a MOPP over the surfaces; projectiles walk the tree,
/// so each piece gets one in which every point is open space and every
/// surface is reachable ([`crate::scenery::link`]). (A child of "none" is
/// solid: pieces built that way put the whole map inside solid scenery, and
/// every player who moved was killed by the guardians, Danger Canyon
/// 2026-10-01.) A piece whose tree would overflow the 16-bit tables takes
/// fewer surfaces. What stays in `c` is the BSP as staged, its tables cut back
/// to what its own tree and surfaces use. Fails if the surfaces are not such
/// a tail.
pub fn split_standalone(
    c: &mut Collision,
    first: usize,
    max: usize,
) -> Result<Vec<Collision>, Error> {
    let total = c.surfaces.len();
    if first > total || max == 0 {
        return Err(Error::Staging(format!(
            "no standalone surfaces from {first} of {total}"
        )));
    }
    let mut loops = Vec::with_capacity(total - first);
    for s in first..total {
        let l = walk(c, s).ok_or_else(|| {
            Error::Staging(format!("standalone surface {s} has no closed edge ring"))
        })?;
        loops.push(l);
    }

    // Where the tail starts in each table: the lowest index any standalone
    // surface uses.
    let plane_of = |p: i32| (p as u32 & 0x7fff_ffff) as usize;
    let cut_planes = c.surfaces[first..]
        .iter()
        .map(|s| plane_of(s.plane))
        .min()
        .unwrap_or(c.planes.len());
    let cut_edges = loops
        .iter()
        .flat_map(|l| l.edges.iter().copied())
        .min()
        .unwrap_or(c.edges.len());
    let cut_vertices = loops
        .iter()
        .flat_map(|l| l.verts.iter().map(|&v| v as usize))
        .min()
        .unwrap_or(c.vertices.len());

    // What the BSP itself uses must sit below the cuts.
    let max_plane = c
        .bsp3d_nodes
        .iter()
        .map(|n| plane_of(n.plane))
        .chain(c.bsp2d_references.iter().map(|r| plane_of(r.plane)))
        .chain(c.surfaces[..first].iter().map(|s| plane_of(s.plane)))
        .max();
    let max_edge = c.surfaces[..first]
        .iter()
        .map(|s| s.first_edge.max(0) as usize)
        .chain(
            c.edges[..cut_edges.min(c.edges.len())]
                .iter()
                .flat_map(|e| [e.forward, e.reverse])
                .filter(|&e| e >= 0)
                .map(|e| e as usize),
        )
        .max();
    let max_vertex = c.edges[..cut_edges.min(c.edges.len())]
        .iter()
        .flat_map(|e| [e.start, e.end])
        .filter(|&v| v >= 0)
        .map(|v| v as usize)
        .max();
    if max_plane.is_some_and(|p| p >= cut_planes)
        || max_edge.is_some_and(|e| e >= cut_edges)
        || max_vertex.is_some_and(|v| v >= cut_vertices)
    {
        return Err(Error::Staging(format!(
            "surfaces {first}..{total} are not a standalone tail (planes from {cut_planes}, edges from {cut_edges}, vertices from {cut_vertices})"
        )));
    }
    let items: Vec<(Surface, &Loop)> = c.surfaces[first..].iter().copied().zip(&loops).collect();
    let pieces = pieces_of(c, &items, max)?;
    c.surfaces.truncate(first);
    c.planes.truncate(cut_planes);
    c.edges.truncate(cut_edges);
    c.vertices.truncate(cut_vertices);
    Ok(pieces)
}

/// Every surface a tree child reaches, through its leaves' 2D references.
fn surfaces_under(c: &Collision, child: i32, out: &mut std::collections::BTreeSet<usize>) {
    fn in_2d(c: &Collision, node: i32, out: &mut std::collections::BTreeSet<usize>) {
        if node == -1 {
        } else if node < 0 {
            out.insert((node as u32 & !SURFACE_FLAG) as usize);
        } else if let Some(n) = c.bsp2d_nodes.get(node as usize) {
            in_2d(c, n.left, out);
            in_2d(c, n.right, out);
        }
    }
    let mut work = vec![child];
    while let Some(k) = work.pop() {
        if k == -1 {
        } else if k < 0 {
            let leaf = c.leaves[(k as u32 & !SURFACE_FLAG) as usize];
            let first = leaf.first_reference.max(0) as usize;
            for r in &c.bsp2d_references[first..first + leaf.reference_count.max(0) as usize] {
                in_2d(c, r.node, out);
            }
        } else {
            let n = c.bsp3d_nodes[k as usize];
            work.extend([n.front, n.back]);
        }
    }
}

/// Every surface the tree of `c` reaches from its root.
pub(crate) fn surfaces_reached(c: &Collision) -> std::collections::BTreeSet<usize> {
    let mut out = std::collections::BTreeSet::new();
    if !c.bsp3d_nodes.is_empty() {
        surfaces_under(c, 0, &mut out);
    }
    out
}

/// Mark every surface reached from `root`, optionally skipping one branch
/// `(skip_node, skip_front)` as if it were an empty open leaf. Returns how
/// many distinct surfaces were marked during this call.
fn mark_surfaces(
    c: &Collision,
    root: i32,
    skip: Option<(usize, bool)>,
    seen: &mut [u32],
    stamp: u32,
    work: &mut Vec<i32>,
    work2d: &mut Vec<i32>,
) -> usize {
    let mut count = 0usize;
    work.clear();
    work.push(root);
    while let Some(k) = work.pop() {
        if k == -1 {
            continue;
        }
        if k < 0 {
            let leaf = c.leaves[(k as u32 & !SURFACE_FLAG) as usize];
            let first = leaf.first_reference.max(0) as usize;
            for r in &c.bsp2d_references[first..first + leaf.reference_count.max(0) as usize] {
                work2d.clear();
                work2d.push(r.node);
                while let Some(n2) = work2d.pop() {
                    if n2 == -1 {
                        continue;
                    }
                    if n2 < 0 {
                        let s = (n2 as u32 & !SURFACE_FLAG) as usize;
                        if let Some(slot) = seen.get_mut(s) {
                            if *slot != stamp {
                                *slot = stamp;
                                count += 1;
                            }
                        }
                    } else if let Some(node) = c.bsp2d_nodes.get(n2 as usize) {
                        work2d.push(node.left);
                        work2d.push(node.right);
                    }
                }
            }
        } else {
            let idx = k as usize;
            let n = c.bsp3d_nodes[idx];
            if skip != Some((idx, true)) {
                work.push(n.front);
            }
            if skip != Some((idx, false)) {
                work.push(n.back);
            }
        }
    }
    count
}

fn nodes_under(c: &Collision, root: i32) -> usize {
    let mut count = 0usize;
    let mut work = vec![root];
    while let Some(k) = work.pop() {
        if k >= 0 {
            count += 1;
            let n = c.bsp3d_nodes[k as usize];
            work.push(n.front);
            work.push(n.back);
        }
    }
    count
}

/// `c` with only what its tree reaches from the root: reachable 3D nodes
/// (with root `0` kept at `0`), reachable leaves and their references, the 2D
/// nodes and surfaces under them, those surfaces' edges, and only the planes
/// referenced by kept 3D nodes, 2D references, and surfaces. Vertices stay
/// when they already fit the 16-bit table (so bounds stay unchanged); past
/// `0xfffe`, unreferenced vertices are pruned while preserving bounds.
pub(crate) fn compact(c: &Collision) -> Collision {
    fn copy_2d(
        c: &Collision,
        node: i32,
        surface_map: &[i32],
        out: &mut Vec<Bsp2dNode>,
    ) -> i32 {
        if node == -1 {
            -1
        } else if node < 0 {
            let s = (node as u32 & !SURFACE_FLAG) as usize;
            (SURFACE_FLAG | surface_map[s] as u32) as i32
        } else {
            let n = c.bsp2d_nodes[node as usize];
            let at = out.len();
            out.push(n);
            let (left, right) = (
                copy_2d(c, n.left, surface_map, out),
                copy_2d(c, n.right, surface_map, out),
            );
            (out[at].left, out[at].right) = (left, right);
            at as i32
        }
    }

    if c.bsp3d_nodes.is_empty() {
        return Collision::default();
    }

    // Collect reachable bsp3d_nodes (keeping root 0 at index 0) and leaves.
    let mut node_map = vec![-1i32; c.bsp3d_nodes.len()];
    let mut kept_nodes = Vec::new();
    let mut leaf_map = vec![-1i32; c.leaves.len()];
    let mut kept_leaves = Vec::new();
    let mut work = vec![0i32];
    while let Some(k) = work.pop() {
        if k == -1 {
            continue;
        }
        if k < 0 {
            let l = (k as u32 & !SURFACE_FLAG) as usize;
            if leaf_map[l] == -1 {
                leaf_map[l] = kept_leaves.len() as i32;
                kept_leaves.push(l);
            }
        } else {
            let idx = k as usize;
            if node_map[idx] == -1 {
                node_map[idx] = kept_nodes.len() as i32;
                kept_nodes.push(idx);
                let n = c.bsp3d_nodes[idx];
                work.push(n.back);
                work.push(n.front);
            }
        }
    }

    let mut used = std::collections::BTreeSet::new();
    surfaces_under(c, 0, &mut used);
    let mut surface_map = vec![-1i32; c.surfaces.len()];
    for (new_s, &old_s) in used.iter().enumerate() {
        surface_map[old_s] = new_s as i32;
    }

    let mut edge_map = vec![-1i32; c.edges.len()];
    let mut kept_edges = Vec::new();
    for &s in &used {
        if let Some(l) = walk(c, s) {
            for e in l.edges {
                if edge_map[e] == -1 {
                    edge_map[e] = kept_edges.len() as i32;
                    kept_edges.push(e);
                }
            }
        }
    }

    let mut out = Collision::default();
    for &old_l in &kept_leaves {
        let leaf = c.leaves[old_l];
        let (first, count) = (
            leaf.first_reference.max(0) as usize,
            leaf.reference_count.max(0) as usize,
        );
        let new_first = out.bsp2d_references.len() as i32;
        for r in &c.bsp2d_references[first..first + count] {
            let node = copy_2d(c, r.node, &surface_map, &mut out.bsp2d_nodes);
            out.bsp2d_references.push(Bsp2dReference {
                plane: r.plane,
                node,
            });
        }
        out.leaves.push(Leaf {
            flags: leaf.flags,
            reference_count: count as i16,
            first_reference: if count == 0 { -1 } else { new_first },
        });
    }

    let remap_child = |ch: i32| -> i32 {
        if ch == -1 {
            -1
        } else if ch < 0 {
            leaf_child(leaf_map[(ch as u32 & !SURFACE_FLAG) as usize] as u32)
        } else {
            node_map[ch as usize]
        }
    };
    out.bsp3d_nodes.reserve(kept_nodes.len());
    for &old_k in &kept_nodes {
        let n = c.bsp3d_nodes[old_k];
        out.bsp3d_nodes.push(Bsp3dNode {
            plane: n.plane,
            back: remap_child(n.back),
            front: remap_child(n.front),
        });
    }

    let side = |s: i32| {
        if s >= 0 {
            surface_map.get(s as usize).copied().unwrap_or(-1)
        } else {
            -1
        }
    };
    let link = |e: i32| {
        if e >= 0 {
            edge_map.get(e as usize).copied().unwrap_or(-1)
        } else {
            -1
        }
    };

    out.edges.reserve(kept_edges.len());
    for &old_e in &kept_edges {
        let e = c.edges[old_e];
        out.edges.push(Edge {
            forward: link(e.forward),
            reverse: link(e.reverse),
            left: side(e.left),
            right: side(e.right),
            ..e
        });
    }
    out.surfaces = used
        .iter()
        .map(|&s| Surface {
            first_edge: link(c.surfaces[s].first_edge),
            ..c.surfaces[s]
        })
        .collect();

    // Prune and remap planes across bsp3d_nodes, bsp2d_references, and surfaces.
    let mut plane_map = vec![-1i32; c.planes.len()];
    let mut remap_plane = |p: i32| -> i32 {
        if p == -1 {
            return -1;
        }
        let idx = (p as u32 & !SURFACE_FLAG) as usize;
        if plane_map[idx] == -1 {
            plane_map[idx] = out.planes.len() as i32;
            out.planes.push(c.planes[idx]);
        }
        ((p as u32 & SURFACE_FLAG) | (plane_map[idx] as u32)) as i32
    };
    for n in &mut out.bsp3d_nodes {
        n.plane = remap_plane(n.plane);
    }
    for r in &mut out.bsp2d_references {
        r.plane = remap_plane(r.plane);
    }
    for s in &mut out.surfaces {
        s.plane = remap_plane(s.plane);
    }

    // Keep vertices intact when already under the 16-bit limit so bounds (and
    // existing shell tests) stay identical; prune unused vertices only when the
    // table exceeds 0xfffe, preserving bounds with up to two corner vertices.
    if c.vertices.len() <= 0xfffe {
        out.vertices = c.vertices.clone();
        for v in &mut out.vertices {
            v.first_edge = link(v.first_edge);
        }
    } else {
        let orig_bounds = c.bounds();
        let mut vert_map = vec![-1i32; c.vertices.len()];
        for e in &mut out.edges {
            for vi in [&mut e.start, &mut e.end] {
                let old_v = *vi as usize;
                if vert_map[old_v] == -1 {
                    vert_map[old_v] = out.vertices.len() as i32;
                    let mut v = c.vertices[old_v];
                    v.first_edge = link(v.first_edge);
                    out.vertices.push(v);
                }
                *vi = vert_map[old_v];
            }
        }
        if let Some(ob) = orig_bounds {
            let need_corners = match out.bounds() {
                Some(nb) => {
                    let need_min = (0..3).any(|a| nb.min[a] > ob.min[a]);
                    let need_max = (0..3).any(|a| nb.max[a] < ob.max[a]);
                    usize::from(need_min) + usize::from(need_max)
                }
                None => 2,
            };
            if out.vertices.len() + need_corners <= 0xfffe {
                let nb = out.bounds();
                if nb.is_none_or(|b| (0..3).any(|a| b.min[a] > ob.min[a])) {
                    out.vertices.push(Vertex {
                        point: ob.min,
                        first_edge: -1,
                    });
                }
                if nb.is_none_or(|b| (0..3).any(|a| b.max[a] < ob.max[a])) {
                    out.vertices.push(Vertex {
                        point: ob.max,
                        first_edge: -1,
                    });
                }
            }
        }
    }

    // Recompute `first_edge` for any kept vertex whose original `first_edge`
    // was shed while another kept edge still references it.
    for (ei, e) in out.edges.iter().enumerate() {
        for vi in [e.start, e.end] {
            if let Ok(idx) = usize::try_from(vi) {
                if let Some(v) = out.vertices.get_mut(idx) {
                    if v.first_edge < 0 {
                        v.first_edge = ei as i32;
                    }
                }
            }
        }
    }

    out
}

fn table_footprint(c: &Collision) -> usize {
    c.bsp3d_nodes.len()
        + c.planes.len()
        + c.leaves.len()
        + c.bsp2d_references.len()
        + c.bsp2d_nodes.len()
        + c.surfaces.len()
        + c.edges.len()
        + c.vertices.len()
}

/// Pick a `(parent, front)` branch to replace with an open leaf, returning the
/// freed surface indices. Prefers a ~1/6 cut of `surfaces`, falling back to the
/// sibling or ancestors if a cut would free zero surfaces.
fn pick_cut(c: &Collision) -> (usize, bool, Vec<usize>) {
    let total = c.surfaces.len();
    let want = (total / 6).max(1);
    let mut seen = vec![0u32; total];
    let mut stamp = 0u32;
    let mut work = Vec::new();
    let mut work2d = Vec::new();
    let mut path = Vec::new();

    let mut parent = 0usize;
    let mut front;
    loop {
        let n = c.bsp3d_nodes[parent];
        let (f, b) = if total == 0 {
            (nodes_under(c, n.front), nodes_under(c, n.back))
        } else {
            stamp += 1;
            let f = mark_surfaces(c, n.front, None, &mut seen, stamp, &mut work, &mut work2d);
            stamp += 1;
            let b = mark_surfaces(c, n.back, None, &mut seen, stamp, &mut work, &mut work2d);
            (f, b)
        };
        front = f >= b;
        let (bigger, child) = if front { (f, n.front) } else { (b, n.back) };
        path.push((parent, front));
        if child < 0 || bigger / 2 < want {
            break;
        }
        parent = child as usize;
    }

    if total == 0 {
        return (parent, front, Vec::new());
    }

    let mut try_cut = |node: usize, side: bool| -> Option<Vec<usize>> {
        stamp += 1;
        let kept = mark_surfaces(
            c,
            0,
            Some((node, side)),
            &mut seen,
            stamp,
            &mut work,
            &mut work2d,
        );
        if kept < total {
            Some((0..total).filter(|&s| seen[s] != stamp).collect())
        } else {
            None
        }
    };

    for &(node, side) in path.iter().rev() {
        if let Some(freed) = try_cut(node, side) {
            return (node, side, freed);
        }
        if let Some(freed) = try_cut(node, !side) {
            return (node, !side, freed);
        }
    }
    (parent, front, Vec::new())
}

/// Bring a BSP too big for the 16-bit tables under them: cut subtrees out of
/// `c` until `fits` holds, each cut region becoming open space, and return the
/// surfaces that left as standalone pieces of at most `max` surfaces, which
/// have trees of their own as scenery does. Precipice and Sanctuary Final are
/// 37,000 to 40,000 surfaces against a limit of 32,767.
///
/// A piece's surfaces are two-sided: nothing behind them is solid any more,
/// so a player meets them as a shell through the MOPP and a bullet through
/// the tree. A surface another leaf still reaches stays in the BSP as well.
/// Glass goes first, whole ([`crate::glass::take`]).
pub fn shed(
    c: &mut Collision,
    max: usize,
    fits: impl Fn(&Collision) -> bool,
) -> Result<Vec<Collision>, Error> {
    let mut pieces = if fits(c) { Vec::new() } else { crate::glass::take(c)? };
    while !fits(c) {
        if c.bsp3d_nodes.is_empty() {
            return Err(Error::Staging("cannot shed from an empty bsp3d tree".into()));
        }
        let before_footprint = table_footprint(c);
        let (parent, front, freed) = pick_cut(c);
        let mut loops = Vec::new();
        for s in freed {
            if let Some(l) = walk(c, s) {
                loops.push((
                    Surface {
                        flags: c.surfaces[s].flags | 1,
                        ..c.surfaces[s]
                    },
                    l,
                ));
            }
        }
        if !loops.is_empty() {
            let items: Vec<(Surface, &Loop)> = loops.iter().map(|(s, l)| (*s, l)).collect();
            pieces.extend(pieces_of(c, &items, max)?);
        }
        let open = c.leaves.len() as u32;
        c.leaves.push(Leaf {
            flags: 0,
            reference_count: 0,
            first_reference: 0,
        });
        let node = &mut c.bsp3d_nodes[parent];
        if front {
            node.front = leaf_child(open);
        } else {
            node.back = leaf_child(open);
        }
        let compacted = compact(c);
        if loops.is_empty() && table_footprint(&compacted) >= before_footprint {
            return Err(Error::Staging("a cut freed no surfaces".into()));
        }
        *c = compacted;
    }
    Ok(pieces)
}

/// Leaf `l` as a bsp3d child (`0x8000_0000 | leaf`).
const fn leaf_child(l: u32) -> i32 {
    (0x8000_0000 | l) as i32
}

/// One piece holding `items` (surfaces of `c` and their edge loops), with a
/// tree that reaches every one: a root on the first surface's plane between
/// two open leaves, and each surface linked in from there.
fn piece_of(c: &Collision, items: &[(Surface, &Loop)]) -> Collision {
    let plane_of = |p: i32| (p as u32 & 0x7fff_ffff) as usize;
    let mut piece = Collision {
        bsp3d_nodes: vec![Bsp3dNode {
            plane: 0,
            back: leaf_child(0),
            front: leaf_child(1),
        }],
        leaves: vec![
            Leaf {
                flags: 0,
                reference_count: 0,
                first_reference: 0,
            };
            2
        ],
        ..Default::default()
    };
    for (s, l) in items {
        let surface = piece.surfaces.len() as i32;
        let plane = piece.planes.len() as i32;
        piece.planes.push(c.planes[plane_of(s.plane)]);
        let (v0, e0, n) = (
            piece.vertices.len() as i32,
            piece.edges.len() as i32,
            l.verts.len() as i32,
        );
        for (j, &v) in l.verts.iter().enumerate() {
            piece.vertices.push(Vertex {
                point: c.vertices[v as usize].point,
                first_edge: e0 + j as i32,
            });
        }
        for j in 0..n {
            // A ring walked from the surface's left, as the merge writes it.
            piece.edges.push(Edge {
                start: v0 + j,
                end: v0 + (j + 1) % n,
                forward: e0 + (j + 1) % n,
                reverse: -1,
                left: surface,
                right: -1,
            });
        }
        piece.surfaces.push(Surface {
            plane: plane | (s.plane & i32::MIN),
            first_edge: e0,
            ..*s
        });
    }
    crate::scenery::link(&mut piece, 0);
    piece
}

/// Surfaces `which` of `c` as standalone pieces of at most `max`, each with
/// a tree of its own ([`pieces_of`]). One with no closed ring is left out.
pub(crate) fn pieces(c: &Collision, which: &[usize], max: usize) -> Result<Vec<Collision>, Error> {
    let loops: Vec<(Surface, Loop)> = which.iter().filter_map(|&s| Some((c.surfaces[s], walk(c, s)?))).collect();
    let items: Vec<(Surface, &Loop)> = loops.iter().map(|(s, l)| (*s, l)).collect();
    pieces_of(c, &items, max)
}

/// Drop the vertices no edge names, the rest in their order.
pub(crate) fn drop_loose_vertices(c: &mut Collision) {
    let mut map = vec![-1i32; c.vertices.len()];
    for e in &c.edges {
        for v in [e.start, e.end] {
            map[v as usize] = 0;
        }
    }
    let mut next = 0;
    for m in map.iter_mut().filter(|m| **m == 0) {
        *m = next;
        next += 1;
    }
    let mut old = 0;
    c.vertices.retain(|_| {
        old += 1;
        map[old - 1] >= 0
    });
    for e in &mut c.edges {
        (e.start, e.end) = (map[e.start as usize], map[e.end as usize]);
    }
}

/// Whether the packed tables hold `piece` once its larger polygons are cut to
/// four corners. A piece with glass must then still have at most `max`
/// surfaces, or its broken panes stop players ([`crate::glass`]).
fn piece_fits(piece: &Collision, slice: &[(Surface, &Loop)], max: usize) -> Result<(), Error> {
    piece.fits_16bit()?;
    if slice.iter().any(|(_, l)| l.verts.len() > 4) {
        let mut check = piece.clone();
        fan_split_fit(&mut check, 4);
        check.fits_16bit()?;
        let n = check.surfaces.len();
        if n > max && slice.iter().any(|(s, _)| crate::glass::breaks(s)) {
            return Err(Error::Staging(format!("{n} surfaces with glass among them, past {max}")));
        }
    }
    Ok(())
}

/// Build `items` into pieces of at most `max` surfaces, in order, each as
/// full as its tree lets it be: a piece whose tree overflows the 16-bit
/// tables takes the longest run that fits, found by bisection to within
/// 1/32. (Linked, Danger Canyon's trees take ~28 2D references a triangle,
/// so the reference table, not the surface count, sets a piece's size.)
fn pieces_of(
    c: &Collision,
    items: &[(Surface, &Loop)],
    max: usize,
) -> Result<Vec<Collision>, Error> {
    let mut out = Vec::new();
    let mut rest = items;
    while !rest.is_empty() {
        let n = rest.len().min(max);
        let piece = piece_of(c, &rest[..n]);
        let (piece, n) = match piece_fits(&piece, &rest[..n], max) {
            Ok(()) => (piece, n),
            Err(why) => {
                // `lo` surfaces fit (its piece is `best`), `hi` do not.
                let (mut lo, mut hi, mut best) = (0, n, None);
                while hi - lo > (hi / 32).max(1) {
                    let mid = (lo + hi) / 2;
                    let p = piece_of(c, &rest[..mid]);
                    if piece_fits(&p, &rest[..mid], max).is_ok() {
                        (lo, best) = (mid, Some(p));
                    } else {
                        hi = mid;
                    }
                }
                match best {
                    Some(p) => (p, lo),
                    None if hi == 1 => return Err(why),
                    None => {
                        let p = piece_of(c, &rest[..1]);
                        piece_fits(&p, &rest[..1], max)?;
                        (p, 1)
                    }
                }
            }
        };
        out.push(piece);
        rest = &rest[n..];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ce::Plane;

    /// A BSP over the limit gives up its glass before anything is cut, both
    /// faces of a pane in one piece; one that fits keeps it.
    #[test]
    fn glass_leaves_a_bsp_that_is_too_big_whole() {
        use crate::glass::{breaks, tests::glazed};
        let whole = glazed();
        let mut c = whole.clone();
        assert!(shed(&mut c, 8192, |c| c.surfaces.len() <= whole.surfaces.len()).unwrap().is_empty());
        assert!(c.surfaces.iter().any(breaks));

        let pieces = shed(&mut c, 8192, |c| c.surfaces.len() < whole.surfaces.len()).unwrap();
        assert_eq!((pieces.len(), pieces[0].surfaces.len(), c.surfaces.len()), (1, 4, whole.surfaces.len() - 4));
        assert!(!c.surfaces.iter().any(breaks));
        assert_eq!(crate::pack16::pack_breakable(&pieces[0], &|m| m).unwrap().breakable_sets, 2);
    }

    /// Five-cornered surfaces, which go into the packed tables as three
    /// triangles each.
    #[test]
    fn a_piece_with_glass_keeps_to_the_limit_once_it_is_cut() {
        for (flags, want) in [(0x08, vec![2, 2]), (0, vec![4])] {
            let mut c = Collision::default();
            for k in 0..4 {
                let (v, e, s) = (c.vertices.len() as i32, c.edges.len() as i32, c.surfaces.len() as i32);
                c.planes.push(Plane { n: [0.0, 0.0, 1.0], d: k as f32 });
                for (j, p) in [[0.0, 0.0], [2.0, 0.0], [3.0, 1.0], [2.0, 2.0], [0.0, 2.0]].iter().enumerate() {
                    let next = (j as i32 + 1) % 5;
                    c.vertices.push(Vertex { point: [p[0], p[1], k as f32], first_edge: e + j as i32 });
                    c.edges.push(Edge { start: v + j as i32, end: v + next, forward: e + next, reverse: -1, left: s, right: -1 });
                }
                c.surfaces.push(Surface { plane: k, first_edge: e, flags, breakable: -1, material: 0 });
            }
            let got = pieces(&c, &[0, 1, 2, 3], 6).unwrap();
            assert_eq!(got.iter().map(|p| p.surfaces.len()).collect::<Vec<_>>(), want);
        }
    }

    /// A one-triangle BSP with two standalone triangles after it.
    fn with_tail() -> Collision {
        let mut c = Collision::default();
        for k in 0..3 {
            let base = c.vertices.len() as i32;
            let e0 = c.edges.len() as i32;
            let s = c.surfaces.len() as i32;
            c.planes.push(Plane {
                n: [0.0, 0.0, 1.0],
                d: k as f32,
            });
            for j in 0..3 {
                c.vertices.push(Vertex {
                    point: [j as f32, (j % 2) as f32, k as f32],
                    first_edge: e0 + j,
                });
                c.edges.push(Edge {
                    start: base + j,
                    end: base + (j + 1) % 3,
                    forward: e0 + (j + 1) % 3,
                    reverse: -1,
                    left: s,
                    right: -1,
                });
            }
            c.surfaces.push(Surface {
                plane: k,
                first_edge: e0,
                flags: 1,
                breakable: -1,
                material: k as i16,
            });
        }
        c.bsp3d_nodes.push(Bsp3dNode {
            plane: 0,
            back: -1,
            front: -1,
        });
        c
    }

    #[test]
    fn the_tail_moves_out_in_pieces() {
        let mut c = with_tail();
        let pieces = split_standalone(&mut c, 1, 1).unwrap();
        assert_eq!(
            (
                c.surfaces.len(),
                c.planes.len(),
                c.edges.len(),
                c.vertices.len()
            ),
            (1, 1, 3, 3)
        );
        assert_eq!(pieces.len(), 2);
        let p = &pieces[1];
        assert_eq!(
            (
                p.surfaces.len(),
                p.planes.len(),
                p.edges.len(),
                p.vertices.len()
            ),
            (1, 1, 3, 3)
        );
        assert_eq!(p.surfaces[0].material, 2);
        assert_eq!(p.planes[0].d, 2.0);
        assert_eq!(p.vertices[0].point, [0.0, 0.0, 2.0]);
        // Open space on both sides of the root, on the surface's plane:
        // never solid, and the surface is named from both leaves, positive
        // in front and negated behind.
        assert_eq!(
            (p.bsp3d_nodes[0].back, p.bsp3d_nodes[0].front),
            (leaf_child(0), leaf_child(1))
        );
        assert_eq!(p.leaves.len(), 2);
        let names = |l: usize| {
            let lf = p.leaves[l];
            assert_eq!(lf.flags & 1, 1);
            p.bsp2d_references[lf.first_reference as usize..][..lf.reference_count as usize]
                .iter()
                .map(|r| (r.plane as u32, r.node as u32))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), vec![(0x8000_0000, 0x8000_0000)]);
        assert_eq!(names(1), vec![(0, 0x8000_0000)]);
        assert!(p.fits_16bit().is_ok());
    }

    /// A ray through a piece's triangle hits it, from either side; beside
    /// it, nothing.
    #[test]
    fn a_ray_meets_scenery_in_its_piece() {
        use crate::scenery::tests::{add_polygon, ray};
        let mut c = with_tail();
        add_polygon(
            &mut c,
            &[[5.0, 0.0, 0.0], [5.0, 1.0, 0.0], [5.0, 0.0, 1.0]],
            1,
        );
        let pieces = split_standalone(&mut c, 1, 8).unwrap();
        assert_eq!(pieces.len(), 1);
        let p = &pieces[0];
        let hit = ray(p, [4.0, 0.2, 0.2], [6.0, 0.2, 0.2]).expect("hit");
        assert_eq!(hit.surface, 2);
        assert!((hit.t - 0.5).abs() < 1e-4);
        assert_eq!(
            ray(p, [6.0, 0.2, 0.2], [4.0, 0.2, 0.2]).map(|h| h.surface),
            Some(2)
        );
        assert!(ray(p, [4.0, 0.9, 0.9], [6.0, 0.9, 0.9]).is_none());
        // Down through the flat triangles at z 1 and 2.
        let hit = ray(p, [0.9, 0.5, 3.0], [0.9, 0.5, -1.0]).expect("down");
        assert_eq!(hit.surface, 1);
    }

    #[test]
    fn surfaces_the_tree_uses_are_not_a_tail() {
        let mut c = with_tail();
        c.bsp3d_nodes[0].plane = 2;
        assert!(split_standalone(&mut c, 1, 8).is_err());
    }

    /// One convex octagon on z = 0, as a leaf's only 2D reference.
    fn octagon() -> Collision {
        use crate::ce::Bsp2dReference;
        let mut c = Collision::default();
        c.planes.push(Plane {
            n: [0.0, 0.0, 1.0],
            d: 0.0,
        });
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0;
            c.vertices.push(Vertex {
                point: [10.0 * a.cos(), 10.0 * a.sin(), 0.0],
                first_edge: i,
            });
            c.edges.push(Edge {
                start: i,
                end: (i + 1) % 8,
                forward: (i + 1) % 8,
                reverse: -1,
                left: 0,
                right: -1,
            });
        }
        c.surfaces.push(Surface {
            plane: 0,
            first_edge: 0,
            flags: 0,
            breakable: -1,
            material: 0,
        });
        c.bsp2d_references.push(Bsp2dReference {
            plane: 0,
            node: SURFACE_FLAG as i32,
        });
        c.leaves.push(Leaf {
            flags: 0,
            reference_count: 1,
            first_reference: 0,
        });
        c
    }

    /// Every piece is a closed loop of at most `piece` vertices, and the 2D
    /// chain sends each piece's centroid to that piece.
    fn check_fan(piece: usize, expect: usize) {
        let mut c = octagon();
        assert_eq!(fan_split_into(&mut c, 4, piece), (1, 1));
        assert_eq!(c.surfaces.len(), expect);
        let mut corners = 0;
        for s in 0..c.surfaces.len() {
            let lp = walk(&c, s).expect("closed loop");
            assert!(
                lp.verts.len() >= 3 && lp.verts.len() <= piece,
                "piece {s}: {:?}",
                lp.verts
            );
            corners += lp.verts.len();
            let mut m = [0.0f32; 3];
            for &v in &lp.verts {
                for k in 0..3 {
                    m[k] += c.vertices[v as usize].point[k] / lp.verts.len() as f32;
                }
            }
            assert_eq!(
                crate::raytest::leaf_surface(&c, 0, 0, m),
                Some(s),
                "centroid of piece {s}"
            );
        }
        // n + 2 * diagonals corners in all.
        assert_eq!(corners, 8 + 2 * (expect - 1));
    }

    #[test]
    fn an_octagon_fans_into_triangles() {
        check_fan(3, 6);
    }

    #[test]
    fn an_octagon_fans_into_quads() {
        check_fan(4, 3);
    }

    /// Walk a 2D tree from `node` in the frame of a reference with this sign:
    /// the right child is the positive side of a line.
    fn resolve(c: &Collision, mut node: i32, negated: bool, p: [f32; 3]) -> usize {
        let (u, w) = reference_axes(c.planes[0].n, negated);
        while (node as u32) & SURFACE_FLAG == 0 {
            let n = &c.bsp2d_nodes[node as usize];
            let side = n.plane[0] * p[u] + n.plane[1] * p[w] - n.plane[2];
            node = if side > 0.0 { n.right } else { n.left };
        }
        (node as u32 & !SURFACE_FLAG) as usize
    }

    /// Each piece's centroid, with the surface index of the piece.
    fn centroids(c: &Collision) -> Vec<([f32; 3], usize)> {
        (0..c.surfaces.len())
            .map(|s| {
                let lp = walk(c, s).expect("closed loop");
                let mut m = [0.0f32; 3];
                for &v in &lp.verts {
                    for k in 0..3 {
                        m[k] += c.vertices[v as usize].point[k] / lp.verts.len() as f32;
                    }
                }
                (m, s)
            })
            .collect()
    }

    #[test]
    fn a_negated_reference_gets_a_chain_in_its_own_frame() {
        for piece in [3, 4] {
            let mut c = octagon();
            c.bsp2d_references[0].plane = SURFACE_FLAG as i32;
            assert_eq!(fan_split_into(&mut c, 4, piece), (1, 1));
            let root = c.bsp2d_references[0].node;
            for (p, s) in centroids(&c) {
                assert_eq!(resolve(&c, root, true, p), s, "piece size {piece}, {p:?}");
            }
        }
    }

    #[test]
    fn a_polygon_reached_under_both_signs_gets_a_chain_for_each() {
        for (piece, pieces) in [(3, 6), (4, 3)] {
            let mut c = octagon();
            c.bsp2d_references.push(Bsp2dReference {
                plane: SURFACE_FLAG as i32,
                node: SURFACE_FLAG as i32,
            });
            assert_eq!(fan_split_into(&mut c, 4, piece), (1, 2));
            assert_eq!(c.bsp2d_nodes.len(), 2 * (pieces - 1), "a chain per frame");
            let (plain, negated) = (c.bsp2d_references[0].node, c.bsp2d_references[1].node);
            assert_ne!(plain, negated);
            for (p, s) in centroids(&c) {
                assert_eq!(resolve(&c, plain, false, p), s, "plain, {p:?}");
                assert_eq!(resolve(&c, negated, true, p), s, "negated, {p:?}");
            }
        }
    }

    /// A 2D node that names the polygon points at the chain in the frame of
    /// the reference above it.
    #[test]
    fn a_node_under_a_negated_reference_gets_the_chain_in_its_frame() {
        let mut c = octagon();
        c.bsp2d_references[0] = Bsp2dReference {
            plane: SURFACE_FLAG as i32,
            node: 0,
        };
        c.bsp2d_nodes.push(Bsp2dNode {
            plane: [1.0, 0.0, -100.0],
            left: -1,
            right: SURFACE_FLAG as i32,
        });
        assert_eq!(fan_split_into(&mut c, 4, 3), (1, 1));
        for (p, s) in centroids(&c) {
            assert_eq!(resolve(&c, 0, true, p), s, "{p:?}");
        }
    }
}

#[cfg(test)]
mod shed_tests {
    use super::*;
    use crate::ce::Plane;

    /// Two triangles, one in each of a root's leaves.
    fn two_leaves() -> Collision {
        let mut c = Collision::default();
        c.planes.push(Plane {
            n: [1.0, 0.0, 0.0],
            d: 0.0,
        });
        for k in 0..2 {
            let (s, v0, e0) = (k as i32, c.vertices.len() as i32, c.edges.len() as i32);
            let x = if k == 0 { 1.0 } else { -1.0 };
            for j in 0..3 {
                c.vertices.push(Vertex {
                    point: [x, j as f32, (j % 2) as f32],
                    first_edge: e0 + j,
                });
                c.edges.push(Edge {
                    start: v0 + j,
                    end: v0 + (j + 1) % 3,
                    forward: e0 + (j + 1) % 3,
                    reverse: -1,
                    left: s,
                    right: -1,
                });
            }
            c.surfaces.push(Surface {
                plane: 0,
                first_edge: e0,
                flags: 0,
                breakable: -1,
                material: k as i16,
            });
            c.bsp2d_references.push(Bsp2dReference {
                plane: 0,
                node: (SURFACE_FLAG | k as u32) as i32,
            });
            c.leaves.push(Leaf {
                flags: 0,
                reference_count: 1,
                first_reference: k as i32,
            });
        }
        c.bsp3d_nodes.push(Bsp3dNode {
            plane: 0,
            front: leaf_child(0),
            back: leaf_child(1),
        });
        c
    }

    #[test]
    fn a_cut_leaves_open_space_and_a_two_sided_piece() {
        let mut c = two_leaves();
        let pieces = shed(&mut c, 8, |c| c.surfaces.len() < 2).unwrap();
        assert_eq!(c.surfaces.len(), 1);
        assert_eq!(c.edges.len(), 3);
        assert_eq!(c.bsp2d_references.len(), 1);
        assert_eq!(c.vertices.len(), 6, "the bounds stay");
        assert!(walk(&c, 0).is_some());
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].surfaces.len(), 1);
        assert_eq!(pieces[0].surfaces[0].flags & 1, 1);
        let n = c.bsp3d_nodes[0];
        let leaf = |k: i32| c.leaves[(k as u32 & !SURFACE_FLAG) as usize];
        let (kept, open) = if leaf(n.front).reference_count == 1 {
            (n.front, n.back)
        } else {
            (n.back, n.front)
        };
        assert_eq!(leaf(kept).first_reference, 0);
        assert_eq!(leaf(open).reference_count, 0);
    }

    #[test]
    fn a_bsp_that_fits_is_untouched() {
        let mut c = two_leaves();
        assert!(shed(&mut c, 8, |_| true).unwrap().is_empty());
        assert_eq!(c.surfaces.len(), 2);
    }

    #[test]
    fn oversized_bsp_sheds_and_compacts_every_table() {
        // 36,000 disjoint surfaces (35,999 triangles + 1 pentagon) under a
        // 71,999-node balanced binary tree with 108,000+ planes, edges, and
        // vertices.
        const SURFS: usize = 36_000;
        const EMPTY_LEAVES: usize = 36_000;
        let mut c = Collision::default();

        for i in 0..SURFS {
            let x = (i % 200) as f32 * 2.0;
            let y = (i / 200) as f32 * 2.0;
            let z = (i % 97) as f32 * 0.5 + (i / 97) as f32 * 0.03;
            let nverts = if i == 0 { 5 } else { 3 };
            let v0 = c.vertices.len() as i32;
            let e0 = c.edges.len() as i32;
            let p_idx = c.planes.len() as i32;
            c.planes.push(Plane {
                n: [0.0, 0.0, 1.0],
                d: z,
            });
            for j in 0..nverts {
                let ang = j as f32 * std::f32::consts::TAU / nverts as f32;
                c.vertices.push(Vertex {
                    point: [x + 0.4 * ang.cos(), y + 0.4 * ang.sin(), z],
                    first_edge: e0 + j as i32,
                });
                c.edges.push(Edge {
                    start: v0 + j as i32,
                    end: v0 + ((j + 1) % nverts) as i32,
                    forward: e0 + ((j + 1) % nverts) as i32,
                    reverse: -1,
                    left: i as i32,
                    right: -1,
                });
            }
            c.surfaces.push(Surface {
                plane: p_idx,
                first_edge: e0,
                flags: 0,
                breakable: -1,
                material: (i % 7) as i16,
            });
            let r_idx = c.bsp2d_references.len() as i32;
            c.bsp2d_references.push(Bsp2dReference {
                plane: p_idx,
                node: (SURFACE_FLAG | i as u32) as i32,
            });
            c.leaves.push(Leaf {
                flags: 0,
                reference_count: 1,
                first_reference: r_idx,
            });
        }
        for _ in 0..EMPTY_LEAVES {
            c.leaves.push(Leaf {
                flags: 0,
                reference_count: 0,
                first_reference: -1,
            });
        }

        // Build a balanced binary tree over all 72,000 leaves (71,999 internal
        // nodes) and re-index top-down so root is node 0.
        let mut children: Vec<i32> = (0..(SURFS + EMPTY_LEAVES) as u32).map(leaf_child).collect();
        while children.len() > 1 {
            let mut next = Vec::with_capacity(children.len().div_ceil(2));
            for pair in children.chunks(2) {
                if pair.len() == 2 {
                    let p_idx = c.planes.len() as i32;
                    c.planes.push(Plane {
                        n: [1.0, 0.0, 0.0],
                        d: p_idx as f32,
                    });
                    let node_idx = c.bsp3d_nodes.len() as i32;
                    c.bsp3d_nodes.push(Bsp3dNode {
                        plane: p_idx,
                        back: pair[0],
                        front: pair[1],
                    });
                    next.push(node_idx);
                } else {
                    next.push(pair[0]);
                }
            }
            children = next;
        }
        let n_base = c.bsp3d_nodes.len();
        assert_eq!(children[0] as usize, n_base - 1);
        let remap = |ch: i32| -> i32 {
            if ch < 0 {
                ch
            } else {
                (n_base - 1 - ch as usize) as i32
            }
        };
        let mut ordered = Vec::with_capacity(n_base);
        for k in (0..n_base).rev() {
            let n = c.bsp3d_nodes[k];
            ordered.push(Bsp3dNode {
                plane: n.plane,
                back: remap(n.back),
                front: remap(n.front),
            });
        }
        c.bsp3d_nodes = ordered;

        assert!(c.bsp3d_nodes.len() > 70_000);
        assert!(c.planes.len() > 70_000);
        assert!(c.surfaces.len() > 35_000);
        assert!(c.edges.len() > 100_000);
        assert!(c.vertices.len() > 100_000);
        assert!(c.fits_16bit().is_err());

        let orig_bounds = c.bounds().unwrap();
        let pieces = shed(&mut c, 8192, |col| {
            let mut chk = col.clone();
            fan_split_fit(&mut chk, 4);
            chk.fits_16bit().is_ok()
        })
        .unwrap();

        assert!(!pieces.is_empty());
        assert!(c.bsp3d_nodes.len() < 70_000, "dead nodes must be pruned");
        assert!(c.planes.len() <= 0xffff, "dead planes must be pruned");
        assert!(c.vertices.len() <= 0xfffe, "vertices must fit 16-bit");
        let new_bounds = c.bounds().unwrap();
        assert_eq!(new_bounds.min, orig_bounds.min);
        assert_eq!(new_bounds.max, orig_bounds.max);

        // Verify base BSP has zero orphaned nodes/leaves.
        let mut node_refs = vec![0usize; c.bsp3d_nodes.len()];
        let mut leaf_refs = vec![0usize; c.leaves.len()];
        for n in &c.bsp3d_nodes {
            for ch in [n.back, n.front] {
                if ch == -1 {
                    continue;
                }
                if ch < 0 {
                    leaf_refs[(ch as u32 & !SURFACE_FLAG) as usize] += 1;
                } else {
                    node_refs[ch as usize] += 1;
                }
            }
        }
        assert_eq!(node_refs[0], 0);
        assert!(node_refs[1..].iter().all(|&r| r == 1));
        assert!(leaf_refs.iter().all(|&r| r == 1));

        let tri_count = |col: &Collision| -> usize {
            (0..col.surfaces.len())
                .map(|s| walk(col, s).unwrap().verts.len() - 2)
                .sum()
        };

        fan_split_fit(&mut c, 4);
        assert!(c.fits_16bit().is_ok());
        assert!(crate::pack16::pack(&c, &|m| m).is_ok());
        let mut total_tris = tri_count(&c);

        for mut p in pieces {
            fan_split_fit(&mut p, 4);
            assert!(p.fits_16bit().is_ok());
            assert!(crate::pack16::pack(&p, &|m| m).is_ok());
            total_tris += tri_count(&p);
        }
        // 35,999 triangles + 1 pentagon (3 triangles) = 36,002 triangles total.
        assert_eq!(total_tris, 36_002);
    }

    #[test]
    fn shared_surface_cut_falls_back_to_ancestor_without_error() {
        // Leaf 0 has surface 0; leaf 1 has surface 0 and surface 1; leaf 2 has
        // only surface 0 (nested under node 1). Cutting leaf 2 alone would free
        // 0 surfaces because leaf 0/1 also reference surface 0.
        let mut c = two_leaves();
        // Add leaf 2 referencing surface 0, and attach under node 1.
        c.bsp2d_references.push(Bsp2dReference {
            plane: 0,
            node: SURFACE_FLAG as i32,
        });
        c.leaves.push(Leaf {
            flags: 0,
            reference_count: 1,
            first_reference: 2,
        });
        c.bsp3d_nodes.push(Bsp3dNode {
            plane: 0,
            front: leaf_child(1),
            back: leaf_child(2),
        });
        c.bsp3d_nodes[0].back = 1;
        let pieces = shed(&mut c, 8, |col| col.surfaces.len() < 2).unwrap();
        assert_eq!(c.surfaces.len(), 1);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].surfaces.len(), 1);
    }

    #[test]
    fn compact_recomputes_boundary_vertex_first_edge_when_original_shed() {
        // In `two_leaves()`, surface 0 owns edges 0..3 / vertices 0..3 and
        // surface 1 owns edges 3..6 / vertices 3..6.
        // Point kept surface 1's vertex 3 at shed edge 0, push an unreferenced
        // extra vertex pointing at shed edge 0, and drop leaf 0.
        let mut c = two_leaves();
        c.vertices[3].first_edge = 0;
        c.vertices.push(Vertex {
            point: [9.0, 9.0, 9.0],
            first_edge: 0,
        });
        c.bsp3d_nodes[0].front = -1;
        let compacted = compact(&c);
        // Vertex 3 is referenced by kept edges; `first_edge` must point to an incident kept edge.
        let fe = compacted.vertices[3].first_edge;
        assert!(fe >= 0, "expected valid incident edge for boundary vertex, got {fe}");
        let e = compacted.edges[fe as usize];
        assert!(e.start == 3 || e.end == 3);
        // Unreferenced extra vertex whose old first_edge was shed must become -1, not 0.
        assert_eq!(compacted.vertices.last().unwrap().first_edge, -1);
    }
}
