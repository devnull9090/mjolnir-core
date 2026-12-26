#!/usr/bin/env python3
"""Keep a Halo 2 map's planar fog to the clusters its BSP puts in the fog.

    split_planar_fog.py <staging> <scene.gltf> [<gltf> ...] [--props <plan.json>]

In Halo 2 a cluster can name a plane or be wholly in a fog from the
palette. `mjolnir cache stage` writes their `clusters` to fog.json under
`planes` and `volumes`, with each collision BSP leaf's cluster as
`leaf_clusters`. Headlong's plane is its harbour's water surface.
Only the harbour is in the fog, and dry rooms elsewhere whose floors sit
below the water's height drew its murk, opaque a world unit away. Ascension
puts every cluster in its cloud deck and is left as it is.

Each triangle's cluster is that of the leaf the collision BSP finds a little
in front of its centre (else behind it, a little farther either way, or just
above it). A triangle in a cluster that is not in the fog moves into a
primitive of its own whose material is a copy of its own named with
`__nofog` before its lightmap suffix (`<shader>__nofog__lm<k>`,
`<shader>__nofog__lmobj`, which the bake and the props read at the end), with
`halo.planar_fog = false` in its extras: ce_material_spec.py leaves the
planar fog out of it. A triangle in a second region has a `__fog1` copy
with `halo.fog_region = 1`. Region indices count planes then whole volumes.
A triangle no leaf claims (faces sealed in the solid,
the backdrop outside the collision BSP) keeps its fog only inside the box of
a cluster in the fog (`cluster_bounds`). Materials left with no triangle are
dropped, except those a prop's mesh names.

`--props`: a breakable prop type (h2_breakable_props.py's plan) is a mesh of
its own in its own space, drawn at every placement. Its materials take the
matching copies if every placement shares a region and the scene has them.

The glTFs are rewritten in place with shared vertices and new index lists.
A map without any fog or with one region covering every cluster stays as is.
"""
import argparse
import json
import os
import re
import struct
import sys

import numpy as np

from split_breakable_glass import WU_M, accessor, add_indices, load
from ce_material_spec import fog_regions

NUDGE = 0.05          # world units off a surface to find the leaf in front of it
UP = np.array([0.0, 0.0, 0.25])   # then above it (a floor sunk into the solid)
TAIL = "__reflection"


def region_name(name, region):
    """Insert the region before the lightmap suffix, which the
    bake, gen_ce_level.py, scatter_foliage.py and the props read at the end
    of the shader's name (`__lm<k>`, `__lmobj`), else before `__reflection`,
    else at the end."""
    suffix = "__nofog" if region < 0 else f"__fog{region}"
    m = re.search(r"__lm(?:\d+|obj)(?=__|$)", name)
    if m:
        return f"{name[:m.start()]}{suffix}{name[m.start():]}"
    if name.endswith(TAIL):
        return f"{name[:-len(TAIL)]}{suffix}{TAIL}"
    return f"{name}{suffix}"


def set_region(mat, region):
    mat["name"] = region_name(mat.get("name", "material"), region)
    halo = mat.setdefault("extras", {}).setdefault("halo", {})
    if region < 0:
        halo["planar_fog"] = False
    else:
        halo["fog_region"] = region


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
    regions = fog_regions(a.staging)
    # The collision tree below belongs to BSP 0. Keep material indices
    # in file order even if other BSPs have planes before its volumes.
    layers = [(i, p) for i, p in enumerate(regions) if p.get("bsp_index", 0) == 0]
    fog = layers[0][1] if layers else {}
    if "leaf_clusters" not in fog:
        print("planar fog: no Halo 2 fog region with clusters")
        return
    if layers[0][0] == 0 and len(fog["clusters"]) >= fog["cluster_count"]:
        print(f"planar fog: all {fog['cluster_count']} clusters are in the fog")
        return
    leaf_cluster = np.asarray(fog["leaf_clusters"], np.int64)
    by_cluster = np.full(fog["cluster_count"] + 1, -1, np.int64)
    for i, p in layers:
        by_cluster[p["clusters"]] = i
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
    # A jointed prop has a mesh per node, all sharing the placement list.
    props = [{**t, **part} for t in plan.get("types", []) for part in t.get("meshes", [{}])]
    protected = set()
    for t in props:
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
                region = by_cluster[np.clip(cl, -1, len(by_cluster) - 1)]
                for i, p in layers:
                    for b in p.get("cluster_bounds", []):
                        inside = ((c[:, 0] >= b[0]) & (c[:, 0] <= b[1]) & (c[:, 1] >= b[2]) & (c[:, 1] <= b[3])
                                  & (c[:, 2] >= b[4]) & (c[:, 2] <= b[5]))
                        region[stray & inside] = i
                total += len(idx)
                lost += int(stray.sum())
                if not region.any():
                    out.append(prim)
                    continue
                keep = idx[region == 0]
                if len(keep):
                    rest = dict(prim)
                    rest["indices"] = add_indices(doc, bins, keep.reshape(-1))
                    out.append(rest)
                for target in np.unique(region).tolist():
                    if target == 0:
                        continue
                    key = prim["material"], target
                    if key not in copies:
                        mat = json.loads(json.dumps(doc["materials"][prim["material"]]))
                        set_region(mat, target)
                        doc["materials"].append(mat)
                        copies[key] = len(doc["materials"]) - 1
                    part = dict(prim)
                    part["material"] = copies[key]
                    indices = idx[region == target]
                    part["indices"] = add_indices(doc, bins, indices.reshape(-1))
                    out.append(part)
                    changed += len(indices)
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
        print(f"  {os.path.basename(path)}: {changed} triangle(s) reassigned in {len(copies)} material copy(ies), "
              f"{pruned} material(s) left with no triangle dropped")

    if props:
        entries = json.load(open(os.path.join(a.staging, "placement.json"), encoding="utf-8"))["entries"]
        for t in props:
            pts = np.array([entries[n]["pos"] for n in t["placements"]], np.float64) + [0.0, 0.0, 0.1]
            cl = clusters_at(pts) if len(pts) else np.zeros(0, np.int64)
            targets = set(by_cluster[np.clip(cl, -1, len(by_cluster) - 1)].tolist())
            if (cl < 0).any() or len(targets) != 1 or 0 in targets:
                continue
            target = targets.pop()
            doc, bins = load(t["gltf"])
            renamed = 0
            for mat in doc["materials"]:
                new = region_name(mat.get("name", ""), target)
                if new in names:
                    set_region(mat, target)
                    renamed += 1
            if renamed:
                json.dump(doc, open(t["gltf"], "w", encoding="utf-8"))
            print(f"  {t['leaf']}: {renamed} of {len(doc['materials'])} materials reassigned")
    print(f"planar fog covers {np.count_nonzero(by_cluster >= 0)} of {fog['cluster_count']} clusters, "
          f"{moved} of {total} triangles reassigned ({lost} without a leaf used cluster bounds)")


if __name__ == "__main__":
    sys.exit(main())
