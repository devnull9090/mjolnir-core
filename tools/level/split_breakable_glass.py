#!/usr/bin/env python3
"""Give each breakable sheet of glass a mesh slot of its own.

    split_breakable_glass.py <scene.gltf> <map.sbsp.breakables.json>

`mjolnir level collision` writes each breakable sheet's (instance, set)
and box in staged world units beside the BSP. The splitter runs on the
translucent and opaque scenes. Triangles on a sheet move into a separate
primitive with a copy of their material named
`<material>__brk<k>` (before a `__reflection` suffix, which stays last), and
whose extras carry the sheet: `halo.breakable = {sheet, min, max}`, the box in
Unreal centimetres. A sheet with collision polygons (`panes`) takes only
the triangles on them. This separates interlocking shards and keeps frame
trim out of unnumbered windows too. The polygons go into the level entry,
along with the slots tools/level/build_terrain_meshes.py lists for each
sheet (`breakables`). The level loader hides the slots when the game breaks
the sheet (its break effect names the point).

The glTF is rewritten in place. A sheet's slot gets the vertices it uses, its
own copy: the mesh writer writes each slot's whole vertex list, so a shared
one would be there once a shard (District: 490,144 vertices for 19,344). A
scene with no sheet in reach is left as it is.
"""
from collections import Counter
import json
import os
import sys

import numpy as np

WU_M = 3.048          # world unit, metres (the staged glTF is in metres, +Y up)
WU_CM = 304.8         # world unit, Unreal centimetres
PAD = 0.05            # world units around a sheet's box
# World units off a sheet's own polygons. A shard's glass is drawn on
# its collision (within 0.0003 on all six maps that have shards); the glass
# Halo 2 never breaks is drawn beside it, 0.0025 off at the nearest, on
# collision that stays solid.
ON_PANE = 0.001


def load(path):
    doc = json.load(open(path, encoding="utf-8"))
    base = os.path.dirname(path)
    bins = [bytearray(open(os.path.join(base, b["uri"]), "rb").read()) for b in doc["buffers"]]
    return doc, bins


def accessor(doc, bins, i):
    a = doc["accessors"][i]
    bv = doc["bufferViews"][a["bufferView"]]
    n = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[a["type"]]
    dt = {5126: np.float32, 5125: np.uint32, 5123: np.uint16, 5121: np.uint8}[a["componentType"]]
    off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
    stride = bv.get("byteStride")
    raw = bytes(bins[bv["buffer"]])
    item = np.dtype(dt).itemsize * n
    if stride and stride != item:
        arr = np.ndarray((a["count"], n), dt, raw, off, (stride, np.dtype(dt).itemsize))
        return np.array(arr)
    arr = np.frombuffer(raw, dt, a["count"] * n, off)
    return arr.reshape(a["count"], n) if n > 1 else arr


def append(doc, bins, data, target):
    """Add bytes to buffer 0, on a 4-byte step; returns their buffer view."""
    buf = bins[0]
    while len(buf) % 4:
        buf.append(0)
    doc["bufferViews"].append({"buffer": 0, "byteOffset": len(buf), "byteLength": len(data), "target": target})
    buf.extend(data)
    return len(doc["bufferViews"]) - 1


def own_vertices(doc, bins, attributes, indices):
    """The vertices an index list uses, as attributes of their own, and the
    list renumbered to them."""
    used, renumbered = np.unique(indices, return_inverse=True)
    out = {}
    for name, i in attributes.items():
        rows = accessor(doc, bins, i)[used]
        a = {k: v for k, v in doc["accessors"][i].items() if k not in ("bufferView", "byteOffset", "min", "max")}
        raw = np.frombuffer(rows.tobytes(), np.uint8).reshape(len(rows), -1)
        size = raw.shape[1]
        raw = np.pad(raw, ((0, 0), (0, -size % 4)))  # a stride is a multiple of 4
        view = append(doc, bins, raw.tobytes(), 34962)
        if raw.shape[1] != size:
            doc["bufferViews"][view]["byteStride"] = raw.shape[1]
        a.update(bufferView=view, count=len(used))
        if name == "POSITION":
            a.update(min=rows.min(0).tolist(), max=rows.max(0).tolist())
        doc["accessors"].append(a)
        out[name] = len(doc["accessors"]) - 1
    return out, renumbered


def add_indices(doc, bins, indices):
    """Append a uint32 index list to buffer 0; returns its accessor."""
    append(doc, bins, np.asarray(indices, dtype=np.uint32).tobytes(), 34963)
    doc["accessors"].append({"bufferView": len(doc["bufferViews"]) - 1, "componentType": 5125,
                             "count": len(indices), "type": "SCALAR"})
    return len(doc["accessors"]) - 1


def sheet_name(name, k):
    tail = "__reflection"
    if name.endswith(tail):
        return f"{name[:-len(tail)]}__brk{k}{tail}"
    return f"{name}__brk{k}"


def has_back_faces(triangles):
    """Every triangle has a reverse-wound copy in this slot. Compare positions,
    since the two sides can have separate vertices, normals and UVs."""
    faces = Counter()
    for tri in triangles.tolist():
        points = list(map(tuple, tri))
        if len(set(points)) < 3:
            return False
        # Rotate the smallest corner to the front without changing winding.
        i = points.index(min(points))
        faces[tuple(points[i:] + points[:i])] += 1
    return bool(faces) and all(faces[a, c, b] == n for (a, b, c), n in faces.items())


def to_cm(p):
    """Staged world units (x, y, z) to Unreal centimetres (x, -y, z)."""
    return [round(float(p[0]) * WU_CM, 1), round(float(-p[1]) * WU_CM, 1), round(float(p[2]) * WU_CM, 1)]


def pane_distance(points, pane):
    """How far each point is from a flat convex polygon, and its normal."""
    q = np.asarray(pane, dtype=np.float64)
    along = np.roll(q, -1, axis=0) - q
    normal = np.cross(q - q[0], np.roll(q, -1, axis=0) - q[0]).sum(0)
    normal /= max(np.linalg.norm(normal), 1e-12)
    off = points[:, None, :] - q[None]
    height = off[:, 0] @ normal
    inside = np.all(np.cross(along[None], off) @ normal >= 0.0, axis=1)
    t = np.clip((off * along).sum(2) / np.maximum((along * along).sum(1), 1e-12), 0.0, 1.0)
    edge = np.linalg.norm(off - t[..., None] * along, axis=2).min(1)
    return np.where(inside, np.abs(height), edge), normal


def on_shards(sheets, centres, normals, near):
    """The polygonal sheet each triangle lies on, or -1. `near`: which sheets'
    padded boxes hold its centre."""
    which = np.full(len(centres), -1)
    best = np.full(len(centres), ON_PANE)
    for k, sheet in enumerate(sheets):
        rows = np.nonzero(near[:, k])[0]
        if not len(rows):
            continue
        for pane in sheet.get("panes") or []:
            far, normal = pane_distance(centres[rows], pane)
            hit = (far <= best[rows]) & (np.abs(normals[rows] @ normal) >= 0.5)
            which[rows[hit]] = k
            best[rows[hit]] = far[hit]
    return which


def main():
    gltf, sheets_path = sys.argv[1:3]
    sheets = json.load(open(sheets_path, encoding="utf-8")).get("sheets") or []
    if not sheets:
        print("breakable glass: no sheets")
        return
    raw_lo = np.array([s["min"] for s in sheets], dtype=np.float64)
    raw_hi = np.array([s["max"] for s in sheets], dtype=np.float64)
    lo = raw_lo - PAD
    hi = raw_hi + PAD
    extents = raw_hi - raw_lo
    thin_mask = extents.min(axis=1) < 0.15
    thin_axes = np.argmin(extents, axis=1)
    precise = np.array([bool(s.get("panes")) for s in sheets])
    doc, bins = load(gltf)
    moved = {}
    for mesh in doc["meshes"]:
        out = []
        for prim in mesh["primitives"]:
            if prim.get("mode", 4) != 4 or "material" not in prim:
                out.append(prim)
                continue
            pos = accessor(doc, bins, prim["attributes"]["POSITION"]).astype(np.float64)
            idx = accessor(doc, bins, prim["indices"]).astype(np.int64).reshape(-1, 3)
            # glTF metres, +Y up -> staged world units (x, -z, y).
            tri = pos[idx]
            tri_wu = np.stack([tri[..., 0], -tri[..., 2], tri[..., 1]], -1) / WU_M
            c = tri_wu.mean(1)
            normals = np.cross(tri_wu[:, 1] - tri_wu[:, 0], tri_wu[:, 2] - tri_wu[:, 0])
            nlen = np.linalg.norm(normals, axis=1, keepdims=True)
            nunit = np.divide(normals, np.maximum(nlen, 1e-12))
            inside = np.all((c[:, None, :] >= lo[None]) & (c[:, None, :] <= hi[None]), axis=2)
            shard = on_shards(sheets, c, nunit, inside)
            inside[:, precise] = False
            # For thin sheets (< 0.15 wu thick), reject perpendicular wall/floor triangles
            # whose normal is orthogonal to the sheet's thin normal axis.
            for sk in range(len(sheets)):
                if thin_mask[sk]:
                    inside[:, sk] &= (nlen[:, 0] > 1e-12) & (np.abs(nunit[:, thin_axes[sk]]) >= 0.5)
            which = np.where(shard >= 0, shard, np.where(inside.any(1), inside.argmax(1), -1))
            if not (which >= 0).any():
                out.append(prim)
                continue
            keep = idx[which < 0]
            if len(keep):
                rest = dict(prim)
                rest["indices"] = add_indices(doc, bins, keep.reshape(-1))
                out.append(rest)
            base = doc["materials"][prim["material"]]
            for k in sorted(set(int(w) for w in which if w >= 0)):
                mat = json.loads(json.dumps(base))
                mat["name"] = sheet_name(base.get("name", "glass"), k)
                halo = mat.setdefault("extras", {}).setdefault("halo", {})
                halo["breakable"] = {"sheet": k, "instance": sheets[k]["instance"], "set": sheets[k]["set"],
                                     "min": to_cm([sheets[k]["min"][0], sheets[k]["max"][1], sheets[k]["min"][2]]),
                                     "max": to_cm([sheets[k]["max"][0], sheets[k]["min"][1], sheets[k]["max"][2]])}
                # Recheck the new slot independently of the unsplit material.
                halo.pop("has_back_faces", None)
                if halo.get("shader_class") == "sgla" and has_back_faces(tri[which == k]):
                    halo["has_back_faces"] = True
                if precise[k]:
                    halo["breakable"]["panes"] = [[to_cm(p) for p in pane] for pane in sheets[k]["panes"]]
                doc["materials"].append(mat)
                part = dict(prim)
                part["material"] = len(doc["materials"]) - 1
                part["attributes"], own = own_vertices(doc, bins, prim["attributes"], idx[which == k].reshape(-1))
                part["indices"] = add_indices(doc, bins, own)
                out.append(part)
                moved[k] = moved.get(k, 0) + int((which == k).sum())
        mesh["primitives"] = out
    if not moved:
        print("breakable glass: no triangle on a sheet")
        return
    doc["buffers"][0]["byteLength"] = len(bins[0])
    open(os.path.join(os.path.dirname(gltf), doc["buffers"][0]["uri"]), "wb").write(bytes(bins[0]))
    json.dump(doc, open(gltf, "w", encoding="utf-8"))
    print(f"breakable glass: {sum(moved.values())} triangle(s) of {len(moved)} of {len(sheets)} sheet(s) "
          f"in slots of their own")


if __name__ == "__main__":
    main()
