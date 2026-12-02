#!/usr/bin/env python3
"""Keep a Halo 2 map's planar fog to the clusters its BSP puts in the fog.

    split_planar_fog.py <staging> <scene.gltf> [<gltf> ...] [--props <plan.json>]

The masters fog every surface below a fog plane (ce_material_spec.py
`planar_fog`, as CE's planar fog does). In Halo 2 the fog belongs to the
clusters whose planar fog designator names the plane (`mjolnir cache stage`
writes them into fog.json as `clusters`, with each collision BSP leaf's
cluster as `leaf_clusters`). Headlong's plane is its harbour's water surface:
only the harbour is in the fog, and dry rooms elsewhere whose floors sit
below the water's height drew its murk, opaque a world unit away. Ascension
puts every cluster in its cloud deck and is left as it is.

Each triangle's cluster is that of the leaf the collision BSP finds a little
in front of its centre (else behind it, a little farther either way, or just
above it). A triangle in a cluster that is not in the fog moves into a
primitive of its own whose material is a copy of its own named with
`__nofog` before its lightmap suffix (`<shader>__nofog__lm<k>`,
`<shader>__nofog__lmobj`, which the bake and the props read at the end), with
`halo.planar_fog = false` in its extras: ce_material_spec.py leaves the
planar fog out of it. A triangle no leaf claims (faces sealed in the solid,
the backdrop outside the collision BSP) keeps its fog only inside the box of
a cluster in the fog (`cluster_bounds`). Materials left with no triangle are
dropped, except those a prop's mesh names.

`--props`: a breakable prop type (h2_breakable_props.py's plan) is a mesh of
its own in its own space, drawn at every placement. Its materials take the
`__nofog` copies when none of its placements stands in a cluster in the fog
and the scene has those copies.

The glTFs are rewritten in place; vertices are shared, only index lists are
added. A map without a fog plane, or with every cluster in its fog, is left
as it is.
"""
import argparse
import json
import os
import re
import struct
import sys

import numpy as np

from split_breakable_glass import WU_M, accessor, add_indices, load

NUDGE = 0.05          # world units off a surface to find the leaf in front of it
UP = np.array([0.0, 0.0, 0.25])   # then above it (a floor sunk into the solid)
TAIL = "__reflection"


def nofog_name(name):
    """`<shader>__nofog__lm<k>[...]`: before the lightmap suffix, which the
    bake, gen_ce_level.py, scatter_foliage.py and the props read at the end
    of the shader's name (`__lm<k>`, `__lmobj`), else before `__reflection`,
    else at the end."""
    m = re.search(r"__lm(?:\d+|obj)(?=__|$)", name)
    if m:
        return f"{name[:m.start()]}__nofog{name[m.start():]}"
    if name.endswith(TAIL):
        return f"{name[:-len(TAIL)]}__nofog{TAIL}"
    return f"{name}__nofog"


def read_bsp(staging):
    """The staged collision BSP 0's 3D nodes (plane, back, front) and planes."""
    meta = json.load(open(os.path.join(staging, "bsp", "collision_0.json"), encoding="utf-8"))
    raw = open(os.path.join(staging, meta["bin"]), "rb").read()
    n, = struct.unpack_from("<I", raw, 0)
    nodes = np.frombuffer(raw, np.int32, n * 3, 4).reshape(n, 3)
    off = 4 + n * 12
    m, = struct.unpack_from("<I", raw, off)
    planes = np.frombuffer(raw, np.float32, m * 4, off + 4).reshape(m, 4).astype(np.float64)
    return nodes, planes


def leaves_of(nodes, planes, pts):
    """Each point's leaf index (world units), or -1 where the tree says solid."""
    cur = np.zeros(len(pts), np.int64)
    out = np.full(len(pts), -2, np.int64)
    live = np.arange(len(pts))
    for _ in range(4096):
        if not len(live):
            break
        node = nodes[cur[live]]
        pl = planes[node[:, 0] & 0x7FFFFFFF]
        s = (pl[:, :3] * pts[live]).sum(1) - pl[:, 3]
        child = np.where(s >= 0.0, node[:, 2], node[:, 1]).astype(np.int64)
        solid = child == -1
        leaf = (child & 0x80000000) != 0
        leaf &= ~solid
        out[live[solid]] = -1
        out[live[leaf]] = child[leaf] & 0x7FFFFFFF
        go = ~(solid | leaf)
        cur[live[go]] = child[go]
        live = live[go]
    out[out == -2] = -1
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("staging")
    ap.add_argument("gltfs", nargs="+")
    ap.add_argument("--props")
    a = ap.parse_args()
    try:
        planes_ = json.load(open(os.path.join(a.staging, "fog.json"), encoding="utf-8")).get("planes") or []
    except FileNotFoundError:
        planes_ = []
    fog = planes_[0] if planes_ else {}
    if "leaf_clusters" not in fog:
        print("planar fog: no Halo 2 fog plane with clusters")
        return
    fogged = set(fog["clusters"])
    if len(fogged) >= fog["cluster_count"]:
        print(f"planar fog: all {fog['cluster_count']} clusters are in the fog")
        return
    leaf_cluster = np.asarray(fog["leaf_clusters"], np.int64)
    in_fog = np.zeros(fog["cluster_count"] + 1, bool)
    in_fog[list(fogged)] = True
    nodes, bsp_planes = read_bsp(a.staging)

    def clusters_at(pts):
        lf = leaves_of(nodes, bsp_planes, pts)
        ok = (lf >= 0) & (lf < len(leaf_cluster))
        cl = np.full(len(pts), -1, np.int64)
        cl[ok] = leaf_cluster[lf[ok]]
        return cl

    # The props' own material names stay in the scenes even once no triangle
    # uses them (their meshes take their slots from the scenes' materials).
    plan = json.load(open(a.props, encoding="utf-8")) if a.props and os.path.exists(a.props) else {"types": []}
    protected = set()
    for t in plan.get("types", []):
        if os.path.exists(t["gltf"]):
            protected.update(m.get("name", "") for m in json.load(open(t["gltf"], encoding="utf-8"))["materials"])

    names = set()
    total = moved = lost = 0
    for path in a.gltfs:
        if not os.path.exists(path):
            continue
        doc, bins = load(path)
        copies = {}
        changed = 0
        for mesh in doc["meshes"]:
            out = []
            for prim in mesh["primitives"]:
                if prim.get("mode", 4) != 4 or "material" not in prim:
                    out.append(prim)
                    continue
                pos = accessor(doc, bins, prim["attributes"]["POSITION"]).astype(np.float64)
                idx = accessor(doc, bins, prim["indices"]).astype(np.int64).reshape(-1, 3)
                if not len(idx):
                    out.append(prim)
                    continue
                # glTF metres, +Y up -> staged world units (x, -z, y).
                tri = pos[idx]
                tri = np.stack([tri[..., 0], -tri[..., 2], tri[..., 1]], -1) / WU_M
                c = tri.mean(1)
                nrm = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
                ln = np.linalg.norm(nrm, axis=1, keepdims=True)
                nrm = np.divide(nrm, ln, out=np.zeros_like(nrm), where=ln > 1e-12)
                cl = np.full(len(c), -1, np.int64)
                for off in (nrm * NUDGE, -nrm * NUDGE, nrm * 5 * NUDGE, -nrm * 5 * NUDGE, UP):
                    todo = cl < 0
                    if not todo.any():
                        break
                    cl[todo] = clusters_at(c[todo] + (off[todo] if off.ndim == 2 else off))
                # No leaf near (sealed faces, the backdrop outside the
                # collision BSP): in the fog only inside a fog cluster's box.
                stray = cl < 0
                boxed = np.zeros(len(c), bool)
                for b in fog.get("cluster_bounds", []):
                    boxed |= ((c[:, 0] >= b[0]) & (c[:, 0] <= b[1]) & (c[:, 1] >= b[2]) & (c[:, 1] <= b[3])
                              & (c[:, 2] >= b[4]) & (c[:, 2] <= b[5]))
                clear = np.where(stray, ~boxed, ~in_fog[np.clip(cl, 0, len(in_fog) - 1)])
                total += len(idx)
                lost += int(stray.sum())
                if not clear.any():
                    out.append(prim)
                    continue
                keep = idx[~clear]
                if len(keep):
                    rest = dict(prim)
                    rest["indices"] = add_indices(doc, bins, keep.reshape(-1))
                    out.append(rest)
                if prim["material"] not in copies:
                    mat = json.loads(json.dumps(doc["materials"][prim["material"]]))
                    mat["name"] = nofog_name(mat.get("name", "material"))
                    mat.setdefault("extras", {}).setdefault("halo", {})["planar_fog"] = False
                    doc["materials"].append(mat)
                    copies[prim["material"]] = len(doc["materials"]) - 1
                part = dict(prim)
                part["material"] = copies[prim["material"]]
                part["indices"] = add_indices(doc, bins, idx[clear].reshape(-1))
                out.append(part)
                changed += int(clear.sum())
            mesh["primitives"] = out
        pruned = 0
        if changed:
            # Materials whose every triangle moved out go, so the mesh does
            # not carry an empty slot for each.
            used = {p["material"] for m in doc["meshes"] for p in m["primitives"] if "material" in p}
            keep = [i for i, m in enumerate(doc["materials"]) if i in used or m.get("name", "") in protected]
            remap = {old: new for new, old in enumerate(keep)}
            pruned = len(doc["materials"]) - len(keep)
            doc["materials"] = [doc["materials"][i] for i in keep]
            for m in doc["meshes"]:
                for p in m["primitives"]:
                    if "material" in p:
                        p["material"] = remap[p["material"]]
        names.update(m.get("name", "") for m in doc["materials"])
        if changed:
            doc["buffers"][0]["byteLength"] = len(bins[0])
            open(os.path.join(os.path.dirname(path), doc["buffers"][0]["uri"]), "wb").write(bytes(bins[0]))
            json.dump(doc, open(path, "w", encoding="utf-8"))
        moved += changed
        print(f"  {os.path.basename(path)}: {changed} triangle(s) out of the fog in {len(copies)} material copy(ies); "
              f"{pruned} material(s) left with no triangle dropped")

    if plan.get("types"):
        entries = json.load(open(os.path.join(a.staging, "placement.json"), encoding="utf-8"))["entries"]
        for t in plan.get("types", []):
            pts = np.array([entries[n]["pos"] for n in t["placements"]], np.float64) + [0.0, 0.0, 0.1]
            cl = clusters_at(pts) if len(pts) else np.zeros(0, np.int64)
            if (cl < 0).any() or in_fog[np.clip(cl, 0, len(in_fog) - 1)].any():
                print(f"  {t['leaf']}: a placement in the fog (or in no cluster); keeps it")
                continue
            doc, bins = load(t["gltf"])
            renamed = 0
            for mat in doc["materials"]:
                new = nofog_name(mat.get("name", ""))
                if new in names:
                    mat["name"] = new
                    mat.setdefault("extras", {}).setdefault("halo", {})["planar_fog"] = False
                    renamed += 1
            if renamed:
                json.dump(doc, open(t["gltf"], "w", encoding="utf-8"))
            print(f"  {t['leaf']}: {len(pts)} placement(s) out of the fog; {renamed} of {len(doc['materials'])} "
                  f"material(s) without it")
    print(f"planar fog: {len(fogged)} of {fog['cluster_count']} clusters in it; {moved} of {total} "
          f"triangle(s) moved out of it ({lost} in no cluster went by the fog clusters' boxes)")


if __name__ == "__main__":
    sys.exit(main())
