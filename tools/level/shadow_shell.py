"""A converted map's shadow shell: its walls again, a little behind themselves.

    python tools/level/shadow_shell.py <level.json> <scene.gltf> <out.json> [--swap swap.json] [--depth 20]

CE's level is one-sided planes with nothing behind them, and the loader's
terrain shadow copy (MJOLNIRLevelLoader spawnShadowProxy) casts exactly
those planes. Where two walls meet in a room's inside corner, the sun's way
out passes through the neighbouring wall at no distance at all, inside the
shadow map's bias, and nothing else stands behind it: a lit sliver ran down
every inside corner of Sidewinder's rooms, crawling with the shadow map's
dither (2026-10-14; a hidden block 10 cm behind one wall put it out).

So every solid terrain triangle again, moved back along its own normal (into
the solid it faces away from), with a strip across the back of each inside
corner where the two moved faces part by `--depth` cm, or by under half the distance
to the nearest surface behind it, so a thin wall's copy never stands out in
the room beyond. The copy is added to the proxy, not swapped for it (the
moved faces open at convex edges; the planes themselves still close them).
Left out: the slots a landscape cuts (the landscape casts the ground), the
masked ones (grates and ladders keep their pattern), anything not on the CE
environment masters (plasma) and the CE boulders a swap hides.

Writes build_ce_cliffs.py's mesh spec (built as SM_<CODE>_ShadowShell,
Unreal cm at the origin, one section, not Nanite).
"""
import argparse
import json
import math
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
CELL = 100.0  # cm: spatial grid cell for the exact ray-segment behind-test


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("level")
    ap.add_argument("scene")
    ap.add_argument("out")
    ap.add_argument("--swap", help="scenery_swap.py's swap.json: its hidden slots are left out")
    ap.add_argument("--depth", type=float, default=20.0, help="cm behind each face")
    ap.add_argument("--min", type=float, default=3.0, help="cm: faces with less room behind are left out")
    ap.add_argument("--offset", default="0,0,0", help="Unreal cm offset x,y,z added to vertex positions")
    ap.add_argument("--focus-margin", type=float, default=6000.0,
                    help="cm margin around playable starts/vehicles/weapons/objects for shadow backing (0 = whole scene)")
    ap.add_argument("--material", default="/Game/MJOLNIR/CE/M_CE_Environment",
                    help="placeholder Unreal material path for build_ce_cliffs.py")
    a = ap.parse_args()
    sys.path.insert(0, HERE)
    from refine_water_gltf import read_accessor

    level = json.load(open(a.level, encoding="utf-8"))
    terrain = next(i for i in level["decor"] if str(i.get("id", "")).endswith("_terrain"))
    mats = terrain.get("materials") or []
    cut = set(((level.get("landscape") or {}).get("cut") or {}).get("slots") or [])
    hide = json.load(open(a.swap, encoding="utf-8")).get("hide", []) if a.swap and os.path.exists(a.swap) else []

    def solid(slot):
        m = mats[slot] if 0 <= slot < len(mats) else None
        if not isinstance(m, dict) or m in hide or slot in cut:
            return False
        parent = str(m.get("parent") or "")
        # Authored surface-library masters are opaque Default Lit materials.
        # Their hulls need the same sealed shadow backing as CE metal.
        return (("M_CE_Environment" in parent and "Masked" not in parent)
                or "/SurfaceMaterials/M_Authored_" in parent)

    off = np.array([float(v) for v in a.offset.split(",")], dtype=np.float64)
    doc = json.load(open(a.scene, encoding="utf-8"))
    data = open(os.path.join(os.path.dirname(a.scene), doc["buffers"][0]["uri"]), "rb").read()
    allt, keep = [], []
    for mesh in doc["meshes"]:
        for p in mesh["primitives"]:
            att = p["attributes"]
            P = read_accessor(doc, data, att["POSITION"]).astype(np.float64)[:, [0, 2, 1]] * 100.0 + off
            N = read_accessor(doc, data, att["NORMAL"]).astype(np.float64)[:, [0, 2, 1]]
            idx = read_accessor(doc, data, p["indices"]).reshape(-1, 3).astype(np.int64)
            tri = P[idx]
            allt.append(tri)
            if solid(p["material"] + 1):
                keep.append((tri, N[idx].sum(1)))
    if not keep:
        sys.exit("no solid terrain slots")
    allt = np.concatenate(allt)
    tris = np.concatenate([k[0] for k in keep])
    vn = np.concatenate([k[1] for k in keep])
    if a.focus_margin > 0:
        from structure_chunks import playable_focus_box
        focus = playable_focus_box(level, a.focus_margin)
        if focus is not None:
            fx0, fy0, fx1, fy1 = focus
            pad = max(a.depth * 4.0, 200.0)
            tri_lo, tri_hi = tris.min(1), tris.max(1)
            keep_mask = ((tri_hi[:, 0] >= fx0) & (tri_lo[:, 0] <= fx1)
                         & (tri_hi[:, 1] >= fy0) & (tri_lo[:, 1] <= fy1))
            if keep_mask.any():
                tris = tris[keep_mask]
                vn = vn[keep_mask]
                all_lo, all_hi = allt.min(1), allt.max(1)
                all_mask = ((all_hi[:, 0] >= fx0 - pad) & (all_lo[:, 0] <= fx1 + pad)
                            & (all_hi[:, 1] >= fy0 - pad) & (all_lo[:, 1] <= fy1 + pad))
                if all_mask.any():
                    allt = allt[all_mask]

    # Face normals, turned to agree with the exported (playable-side) normals.
    n = np.cross(tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0])
    ln = np.linalg.norm(n, axis=1)
    good = ln > 1e-6
    tris, vn, n, ln = tris[good], vn[good], n[good], ln[good]
    n /= ln[:, None]
    n[(n * vn).sum(1) < 0] *= -1.0

    # Two-level spatial hash (100 cm fine + 1000 cm coarse) so large walls never
    # flood the fine grid OR force a global overflow scan on every triangle.
    COARSE = CELL * 10.0
    lo_all = allt.min(1)
    hi_all = allt.max(1)
    c0_all = np.floor(lo_all / CELL).astype(np.int64)
    c1_all = np.floor(hi_all / CELL).astype(np.int64)
    grid = {}
    coarse = {}
    overflow = []
    spans = (c1_all - c0_all + 1)
    small_axis = (spans <= 64).all(1)
    for i in range(len(allt)):
        if small_axis[i] and int(spans[i, 0]) * int(spans[i, 1]) * int(spans[i, 2]) <= 64:
            x0, y0, z0 = int(c0_all[i, 0]), int(c0_all[i, 1]), int(c0_all[i, 2])
            x1, y1, z1 = int(c1_all[i, 0]), int(c1_all[i, 1]), int(c1_all[i, 2])
            for x in range(x0, x1 + 1):
                for y in range(y0, y1 + 1):
                    for z in range(z0, z1 + 1):
                        grid.setdefault((x, y, z), []).append(i)
        else:
            cx0, cy0, cz0 = math.floor(lo_all[i, 0] / COARSE), math.floor(lo_all[i, 1] / COARSE), math.floor(lo_all[i, 2] / COARSE)
            cx1, cy1, cz1 = math.floor(hi_all[i, 0] / COARSE), math.floor(hi_all[i, 1] / COARSE), math.floor(hi_all[i, 2] / COARSE)
            sx, sy, sz = cx1 - cx0 + 1, cy1 - cy0 + 1, cz1 - cz0 + 1
            if sx <= 128 and sy <= 128 and sz <= 128 and sx * sy * sz <= 128:
                for x in range(cx0, cx1 + 1):
                    for y in range(cy0, cy1 + 1):
                        for z in range(cz0, cz1 + 1):
                            coarse.setdefault((x, y, z), []).append(i)
            else:
                overflow.append(i)
    grid_np = {k: np.asarray(v, dtype=np.int32) for k, v in grid.items()}
    coarse_np = {k: np.asarray(v, dtype=np.int32) for k, v in coarse.items()}
    overflow_np = np.asarray(overflow, dtype=np.int32) if overflow else None
    del grid, coarse

    A = allt[:, 0]
    E1 = allt[:, 1] - A
    E2 = allt[:, 2] - A
    reach = a.depth / 0.45

    def collect_cells(table, scale, origins, ends, rlo, rhi, parts):
        """Append arrays from `table` (hashed by `floor(v / scale)`) for the 4 rays.

        Uses the exact `/ scale` division matching insertion (no reciprocal ulp drift),
        and falls back from the combined 4-ray AABB to the 4 individual ray AABBs when
        the combined box spans > 32 cells (e.g., large sloped canyon triangles).
        """
        x0, y0, z0 = math.floor(rlo[0] / scale), math.floor(rlo[1] / scale), math.floor(rlo[2] / scale)
        x1, y1, z1 = math.floor(rhi[0] / scale), math.floor(rhi[1] / scale), math.floor(rhi[2] / scale)
        if x0 == x1 and y0 == y1 and z0 == z1:
            arr = table.get((x0, y0, z0))
            if arr is not None:
                parts.append(arr)
            return
        sx, sy, sz = x1 - x0 + 1, y1 - y0 + 1, z1 - z0 + 1
        if sx <= 32 and sy <= 32 and sz <= 32 and sx * sy * sz <= 32:
            for x in range(x0, x1 + 1):
                for y in range(y0, y1 + 1):
                    for z in range(z0, z1 + 1):
                        arr = table.get((x, y, z))
                        if arr is not None:
                            parts.append(arr)
            return
        seen = set()
        for m in range(4):
            o, e = origins[m], ends[m]
            rx0 = math.floor((o[0] if o[0] < e[0] else e[0]) / scale)
            ry0 = math.floor((o[1] if o[1] < e[1] else e[1]) / scale)
            rz0 = math.floor((o[2] if o[2] < e[2] else e[2]) / scale)
            rx1 = math.floor((o[0] if o[0] > e[0] else e[0]) / scale)
            ry1 = math.floor((o[1] if o[1] > e[1] else e[1]) / scale)
            rz1 = math.floor((o[2] if o[2] > e[2] else e[2]) / scale)
            for x in range(rx0, rx1 + 1):
                for y in range(ry0, ry1 + 1):
                    for z in range(rz0, rz1 + 1):
                        cell = (x, y, z)
                        if cell not in seen:
                            seen.add(cell)
                            arr = table.get(cell)
                            if arr is not None:
                                parts.append(arr)

    def behind_four(origins, d):
        """Minimum distance along unit direction `d` across all 4 `origins` within `reach` (cm)."""
        ends = origins + d * reach
        rlo = np.minimum(origins.min(0), ends.min(0))
        rhi = np.maximum(origins.max(0), ends.max(0))
        parts = []
        if grid_np:
            collect_cells(grid_np, CELL, origins, ends, rlo, rhi, parts)
        if coarse_np:
            collect_cells(coarse_np, COARSE, origins, ends, rlo, rhi, parts)
        if overflow_np is not None:
            parts.append(overflow_np)
        if not parts:
            return reach
        cand = parts[0] if len(parts) == 1 else np.unique(np.concatenate(parts))
        # Exact AABB prefilter against the 4-ray bundle envelope before Moller-Trumbore.
        lo_c = lo_all[cand]
        hi_c = hi_all[cand]
        m_box = (
            (hi_c[:, 0] >= rlo[0]) & (lo_c[:, 0] <= rhi[0])
            & (hi_c[:, 1] >= rlo[1]) & (lo_c[:, 1] <= rhi[1])
            & (hi_c[:, 2] >= rlo[2]) & (lo_c[:, 2] <= rhi[2])
        )
        if not m_box.any():
            return reach
        cand = cand[m_box]
        a_ = A[cand]
        e1 = E1[cand]
        e2 = E2[cand]
        pv = np.cross(d, e2)
        det = (e1 * pv).sum(1)
        ok = np.abs(det) > 1e-9
        if not ok.any():
            return reach
        if not ok.all():
            a_, e1, e2, pv, det = a_[ok], e1[ok], e2[ok], pv[ok], det[ok]
        inv = 1.0 / det
        best = reach
        for m in range(4):
            s = origins[m] - a_
            u = (s * pv).sum(1) * inv
            mu = (u >= 0.0) & (u <= 1.0)
            if not mu.any():
                continue
            s_u = s[mu]
            e1_u = e1[mu]
            e2_u = e2[mu]
            inv_u = inv[mu]
            u_u = u[mu]
            qv = np.cross(s_u, e1_u)
            v = (qv * d).sum(1) * inv_u
            mv = (v >= 0.0) & (u_u + v <= 1.0)
            if not mv.any():
                continue
            t = (e2_u[mv] * qv[mv]).sum(1) * inv_u[mv]
            hit = (t > 0.5) & (t < best)
            if hit.any():
                best = float(t[hit].min())
        return best

    out_tris = []
    depth_of = np.zeros(len(tris))
    centroids = tris.mean(1)
    # Precompute all 4 test origins per triangle: centroid + 3 inset corners + 0.1*d.
    origins_all = np.empty((len(tris), 4, 3), dtype=np.float64)
    origins_all[:, 0, :] = centroids
    origins_all[:, 1:, :] = tris + (centroids[:, None, :] - tris) * 0.15
    origins_all -= n[:, None, :] * 0.1
    for i in range(len(tris)):
        d = -n[i]
        room = behind_four(origins_all[i], d)
        depth = min(a.depth, 0.45 * room)
        if depth < a.min:
            continue
        out_tris.append(tris[i] + d * depth)
        depth_of[i] = depth
    if not out_tris:
        sys.exit("no faces with room behind them")
    depths = depth_of[depth_of > 0]
    # Inside corners: the two faces moved back part, leaving a wedge open
    # behind the crease, and a sun coming in across the corner went through
    # it (the floor's foot, the bends of Sidewinder's rooms). A strip from
    # one face's moved edge to the other's closes it; it lies behind both
    # faces, in the solid the corner turns about.
    key = lambda q: (round(q[0], 1), round(q[1], 1), round(q[2], 1))
    edges = {}
    for i, tri in enumerate(tris):
        for k in range(3):
            e = tuple(sorted((key(tri[k]), key(tri[(k + 1) % 3]))))
            edges.setdefault(e, []).append(i)
    fillers = 0
    for e, faces in edges.items():
        if len(faces) != 2:
            continue
        i, j = faces
        if depth_of[i] <= 0 and depth_of[j] <= 0:
            continue
        if abs(n[i] @ n[j]) > 0.98:
            continue
        p0, p1 = np.array(e[0]), np.array(e[1])
        if (tris[j].mean(0) - p0) @ n[i] <= 0:
            continue  # convex: the moved faces meet inside the solid already
        oi, oj = -n[i] * depth_of[i], -n[j] * depth_of[j]
        out_tris.append(np.array([p0 + oi, p1 + oi, p1 + oj]))
        out_tris.append(np.array([p0 + oi, p1 + oj, p0 + oj]))
        fillers += 1
    shell = np.stack(out_tris)
    corners = shell.reshape(-1, 3)
    # One normal a corner, the face's own: the shell is never drawn.
    m = np.cross(shell[:, 1] - shell[:, 0], shell[:, 2] - shell[:, 0])
    m /= np.maximum(np.linalg.norm(m, axis=1, keepdims=True), 1e-9)
    normals = np.repeat(m, 3, axis=0)
    count = len(corners)
    out = {
        "positions": corners.round(2).tolist(),
        "normals": normals.round(4).tolist(),
        "indices": list(range(count)),
        "uv0": [[0.0, 0.0]] * count,
        "uv1": [[0.0, 0.0]] * count,
        "sections": [0] * (count // 3),
        "slots": [0],
        "weight": [1.0] * count,
        "nanite": False,
        "material": a.material,
    }
    json.dump(out, open(a.out, "w", encoding="utf-8"))
    dep = np.array(depths)
    print(f"{len(dep)} shell triangle(s) of {len(tris)} solid ({len(tris) - len(dep)} without room behind) and "
          f"{fillers} inside corner(s) closed; depth {dep.min():.1f}..{dep.max():.1f} cm, "
          f"{int((dep < a.depth).sum())} clamped")


if __name__ == "__main__":
    main()
