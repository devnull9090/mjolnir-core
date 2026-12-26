#!/usr/bin/env python3
"""Build the simulation's own machines for a Halo 2 map's turning parts
(Ascension's antennas, Zanzibar's wheels, Foundation's fans), so their
collision turns with them.

    h2_machines.py <staging> <CODE> <out dir> [--mjolnir PATH]

The Blam simulation does all collision and never reads Unreal geometry, and
its structure BSP cannot move: collision baked at rest stood where an arm
only sometimes is, and players walked through the arm everywhere else. A
device machine moves its collision with its animation, so each turning part
becomes one, cloned from B40's elevator (machine, model, collision model,
physics model and animation graph, whose nodes and Havok layouts agree):

- animation graph: the elevator's, its one animation rewritten to turn the
  root node by the part's keys about the part's axis, every frame stored
  with codec 3 (the format the shipped turning props use) beside the
  static pose, the node flags, the uncompressed copy and the object-space
  frames the resource carries (`turn_resource`);
- collision model: the part's own Halo 2 collision BSP (staged by
  `mjolnir cache stage` as `collision/<part>.bsp.json`), packed with its
  Havok MOPP by `mjolnir level machine-collision`;
- physics model: boxes lying in the part's own collision faces (`slabs`).
  Players, vehicles and grenades meet only these (the collision model
  serves the simulation's own line tests), so a box that stood proud of a
  face was what a player stood on, and a hole in them was a hole in the
  part. The elevator's lift phantom goes with it;
- machine: a gear running its position from 0 to 1 at 1 / period, as Halo
  2's does. The engine stores the "position transition time" as that rate.

Each tag is a container of its own, `pakchunk986-MJOLNIRMACH-<CODE>-<k><g>`,
under `objects\\mjolnir\\<code>\\`. `machines.json` maps each part's tag path
to its machine's for tools/level/gen_ce_level.py (--machines), which places
the machines and has the level loader ride each part's mesh on its
machine's Unreal actor (`motion.follow`).
"""
import argparse
import json
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile

DONOR = "elevator_a/elevator_a_b40"
# The Unreal class the donor machine binds, which the level loader finds.
DONOR_CLASS = "BP_ElevatorAB40_C"


def quat(axis, deg):
    h = math.radians(deg) / 2
    s = math.sin(h)
    return (axis[0] * s, axis[1] * s, axis[2] * s, math.cos(h))


def qmul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz)


def qrot(q, v):
    x, y, z, w = q
    uv = (y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0])
    uuv = (y * uv[2] - z * uv[1], z * uv[0] - x * uv[2], x * uv[1] - y * uv[0])
    return tuple(v[k] + 2 * (w * uv[k] + uuv[k]) for k in range(3))


# Seconds between stored frames.
FRAME_STEP = 0.1


def frames_of(turn):
    """The turn as evenly spaced frames, one every FRAME_STEP, each the
    angle the keys give at that time. This engine shows a gear at frame
    position x N, held at the last frame (Halo 2 used N - 1): frame f is the
    angle at f / N of the period, and the hold at the end of each turn is
    one step. Five frames of Zanzibar's wheel made it turn a whole circle
    in 24 s of its 30 and stop for 6."""
    keys = turn["keys"]
    period = turn["period"]
    n = max(2, min(1000, int(math.ceil(period / FRAME_STEP))))

    def at(t):
        for (t0, a0), (t1, a1) in zip(keys, keys[1:]):
            if t0 <= t <= t1:
                return a0 + (a1 - a0) * (t - t0) / (t1 - t0) if t1 > t0 else a1
        return keys[-1][1]
    return [at(period * f / n) for f in range(n)]


def turn_resource(donor, axis, angles):
    """The donor animation graph (two nodes, root and platform, one
    animation) with its one resource member rewritten: the root turns by
    `angles` (degrees about `axis`, frame f at f / N of the turn).
    The member's segments, in order: static pose (codec 1), animated data
    (codec 3), static and animated node flags (rotation, translation,
    scale), per-frame root movement, the animated data uncompressed (codec
    2), object-space frames (node-major) and the object-space node mask;
    their sizes, the member's data size and every section that encloses
    the data grow with it."""
    b = bytearray(donor)
    n = len(angles)
    j = b.find(b"lbgt", b.find(b"crgt"))
    e = j + 20
    old_sizes = struct.unpack_from("<17i", b, e + 12)
    old_size = struct.unpack_from("<I", b, e + 80)[0]
    d = b.find(b"adgt", j)
    blob_at = d + 12
    f0 = bytes(b[blob_at:blob_at + old_sizes[0]])
    rot1 = struct.unpack_from("<4h", f0, 0x28)
    trans1 = struct.unpack_from("<3f", f0, 0x30)
    qs = [quat(axis, a) for a in angles]

    def i16q(q):
        norm = math.sqrt(sum(c * c for c in q))
        return tuple(int(round(c / norm * 32767)) for c in q)

    static = struct.pack("<4B2f5I", 1, 1, 2, 2, 0.0, 0.0, 0x28, 0x28 + 24, 0, 0, 0)
    static += struct.pack("<4h", *rot1) + struct.pack("<3f", 0.0, 0.0, 0.0) + struct.pack("<3f", *trans1)
    static += struct.pack("<2f", 1.0, 1.0)
    anim = struct.pack("<4B2f5I", 3, 1, 0, 0, 0.0, 1.0, 0x20 + 8 * n, 0x20 + 8 * n, 8 * n, 12 * n, 4 * n)
    anim += b"".join(struct.pack("<4h", *i16q(q)) for q in qs)
    unc = struct.pack("<4B2f5I", 2, 1, 0, 0, 0.0, 0.0, 0x20 + 16 * n, 0x20 + 16 * n, 16 * n, 12 * n, 4 * n)
    unc += b"".join(struct.pack("<4f", *q) for q in qs)
    r1 = tuple(c / 32767 for c in rot1)
    osp = struct.pack("<HH", 2, n)
    osp += b"".join(struct.pack("<4f3ff", *q, 0.0, 0.0, 0.0, 1.0) for q in qs)
    osp += b"".join(struct.pack("<4f3ff", *qmul(q, r1), *qrot(q, trans1), 1.0) for q in qs)
    seg = {0: static, 1: anim, 2: struct.pack("<3I", 0b10, 0b11, 0b11), 3: struct.pack("<3I", 0b01, 0, 0),
           5: b"\0" * (12 * n), 6: unc, 13: osp, 15: struct.pack("<I", 0b11) + b"\0" * 28}
    sizes = [len(seg.get(i, b"")) for i in range(17)]
    blob = b"".join(seg[i] for i in sorted(seg))
    delta = len(blob) - old_size
    struct.pack_into("<h", b, e + 8, n)
    struct.pack_into("<17i", b, e + 12, *sizes)
    struct.pack_into("<I", b, e + 80, len(blob))
    end = blob_at + old_size
    for magic in (b"tadb", b"lbgt", b"tsgt", b"crgt", b"adgt"):
        p = -1
        while True:
            p = b.find(magic, p + 1)
            if p < 0 or p > blob_at:
                break
            v, s = struct.unpack_from("<II", b, p + 4)
            if p + 12 + s == end:
                struct.pack_into("<I", b, p + 8, s + delta)
                if magic == b"tsgt" and v == s:
                    struct.pack_into("<I", b, p + 4, s + delta)
    total = struct.unpack_from("<I", b, 0x48)[0]
    struct.pack_into("<I", b, 0x48, total + delta)
    b[blob_at:end] = blob
    return bytes(b)


def matrix_quat(m):
    """A rotation matrix's quaternion (x, y, z, w), the convention of qrot
    and merge_ce_scene.quat_matrix."""
    t = m[0][0] + m[1][1] + m[2][2]
    if t > 0:
        s = math.sqrt(t + 1.0) * 2
        q = ((m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s)
    elif m[0][0] > m[1][1] and m[0][0] > m[2][2]:
        s = math.sqrt(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2
        q = (0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s)
    elif m[1][1] > m[2][2]:
        s = math.sqrt(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2
        q = ((m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s)
    else:
        s = math.sqrt(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2
        q = ((m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s)
    n = math.sqrt(sum(c * c for c in q))
    return tuple(c / n for c in q)


def pose_resource(donor, platform_q, platform_t, frames):
    """The donor animation graph with its one member rewritten for any rigid
    motion: the root turns and slides by `frames` (one (quaternion,
    translation) a frame, wu, the root's transform in the object), and the
    platform (node 1, which the collision hangs on) sits at `platform_q`,
    `platform_t` under it. Both root tracks are animated (codec 3, one
    rotating and one sliding node), so a part that swings about a pivot
    away from the root (a door's ramp) or slides and turns at once is one
    machine. Segments as `turn_resource` lists them."""
    b = bytearray(donor)
    n = len(frames)
    j = b.find(b"lbgt", b.find(b"crgt"))
    e = j + 20
    old_size = struct.unpack_from("<I", b, e + 80)[0]
    d = b.find(b"adgt", j)
    blob_at = d + 12
    # Keys keep one hemisphere, so no frame interpolates the long way round.
    qs, last = [], None
    for q, _ in frames:
        q = tuple(float(c) for c in q)
        if last is not None and sum(a * c for a, c in zip(q, last)) < 0:
            q = tuple(-c for c in q)
        qs.append(q)
        last = q
    ts = [tuple(float(c) for c in t) for _, t in frames]

    def i16q(q):
        norm = math.sqrt(sum(c * c for c in q))
        return tuple(int(round(c / norm * 32767)) for c in q)

    static = struct.pack("<4B2f5I", 1, 1, 1, 2, 0.0, 0.0, 0x28, 0x28 + 12, 0, 0, 0)
    static += struct.pack("<4h", *i16q(platform_q)) + struct.pack("<3f", *platform_t) + struct.pack("<2f", 1.0, 1.0)
    rot = b"".join(struct.pack("<4h", *i16q(q)) for q in qs)
    tr = b"".join(struct.pack("<3f", *t) for t in ts)
    anim = struct.pack("<4B2f5I", 3, 1, 1, 0, 0.0, 1.0, 0x20 + 8 * n, 0x20 + 20 * n, 8 * n, 12 * n, 4 * n) + rot + tr
    unc = struct.pack("<4B2f5I", 2, 1, 1, 0, 0.0, 0.0, 0x20 + 16 * n, 0x20 + 28 * n, 16 * n, 12 * n, 4 * n)
    unc += b"".join(struct.pack("<4f", *q) for q in qs) + tr
    osp = struct.pack("<HH", 2, n)
    osp += b"".join(struct.pack("<4f3ff", *q, *t, 1.0) for q, t in zip(qs, ts))
    osp += b"".join(struct.pack("<4f3ff", *qmul(q, platform_q), *(a + c for a, c in zip(qrot(q, platform_t), t)), 1.0)
                    for q, t in zip(qs, ts))
    seg = {0: static, 1: anim, 2: struct.pack("<3I", 0b10, 0b10, 0b11), 3: struct.pack("<3I", 0b01, 0b01, 0),
           5: b"\0" * (12 * n), 6: unc, 13: osp, 15: struct.pack("<I", 0b11) + b"\0" * 28}
    sizes = [len(seg.get(i, b"")) for i in range(17)]
    blob = b"".join(seg[i] for i in sorted(seg))
    delta = len(blob) - old_size
    struct.pack_into("<h", b, e + 8, n)
    struct.pack_into("<17i", b, e + 12, *sizes)
    struct.pack_into("<I", b, e + 80, len(blob))
    end = blob_at + old_size
    for magic in (b"tadb", b"lbgt", b"tsgt", b"crgt", b"adgt"):
        p = -1
        while True:
            p = b.find(magic, p + 1)
            if p < 0 or p > blob_at:
                break
            v, s = struct.unpack_from("<II", b, p + 4)
            if p + 12 + s == end:
                struct.pack_into("<I", b, p + 8, s + delta)
                if magic == b"tsgt" and v == s:
                    struct.pack_into("<I", b, p + 4, s + delta)
    total = struct.unpack_from("<I", b, 0x48)[0]
    struct.pack_into("<I", b, 0x48, total + delta)
    b[blob_at:end] = blob
    return bytes(b)


def boxes(triangles, cell=0.25, limit=200):
    """Boxes over a triangle mesh (world units): the cells of a grid the
    triangles pass through, merged greedily along x, then y, then z. The
    grid coarsens until there are at most `limit` boxes."""
    tris = [triangles[i:i + 9] for i in range(0, len(triangles), 9)]
    pts = [(t[k], t[k + 1], t[k + 2]) for t in tris for k in (0, 3, 6)]
    lo = [min(p[k] for p in pts) for k in range(3)]
    while True:
        cells = set()
        for t in tris:
            a, b, c = (t[0:3], t[3:6], t[6:9])
            span = max(max(abs(a[k] - b[k]), abs(a[k] - c[k]), abs(b[k] - c[k])) for k in range(3))
            steps = max(1, int(math.ceil(span / (cell * 0.5))))
            for i in range(steps + 1):
                for j in range(steps + 1 - i):
                    u, v = i / steps, j / steps
                    p = [a[k] + u * (b[k] - a[k]) + v * (c[k] - a[k]) for k in range(3)]
                    cells.add(tuple(int(math.floor((p[k] - lo[k]) / cell)) for k in range(3)))
        out = []
        left = set(cells)
        for c in sorted(cells):
            if c not in left:
                continue
            x1 = c[0]
            while (x1 + 1, c[1], c[2]) in left:
                x1 += 1
            y1 = c[1]
            while all((x, y1 + 1, c[2]) in left for x in range(c[0], x1 + 1)):
                y1 += 1
            z1 = c[2]
            while all((x, y, z1 + 1) in left for x in range(c[0], x1 + 1) for y in range(c[1], y1 + 1)):
                z1 += 1
            for x in range(c[0], x1 + 1):
                for y in range(c[1], y1 + 1):
                    for z in range(c[2], z1 + 1):
                        left.discard((x, y, z))
            mn = [lo[0] + c[0] * cell, lo[1] + c[1] * cell, lo[2] + c[2] * cell]
            mx = [lo[0] + (x1 + 1) * cell, lo[1] + (y1 + 1) * cell, lo[2] + (z1 + 1) * cell]
            out.append({"center": [(mn[k] + mx[k]) / 2 for k in range(3)],
                        "half": [(mx[k] - mn[k]) / 2 for k in range(3)]})
        if len(out) <= limit:
            return out
        cell *= 1.5


# Physics model shapes that lie in a mesh's own faces (`slabs`).
# How far a slab reaches in behind its face, at most (wu); less where the
# part is thinner.
SLAB_DEPTH = 0.25
# Band height across a face that is not a rectangle (wu), at least three
# bands a face: a triangle's bands cover (k - 1) / k of it, and the part
# left is notches along its slanting edges. A face players stand on (its
# normal within 45 degrees of up) gets bands half as high, so no notch in
# it holds a foot (0.35 left 0.23 wu holes in Triplicate's train tops).
SLAB_BAND = 0.35
# At most this many boxes a part (the boxes block holds 1024); past it the
# bands widen, and past that the grid (`boxes`).
SLAB_LIMIT = 400
# The donor box's Havok convex radius: a shell round the box, so a slab's
# half extents stop this short of the face.
SLAB_RADIUS = 0.0164
IDENTITY = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])


def _sub(a, b):
    return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


def _unit(a):
    n = math.sqrt(_dot(a, a))
    return [c / n for c in a] if n > 1e-12 else None


def _hull2(pts):
    """Convex hull of 2D points, counter-clockwise (monotone chain)."""
    pts = sorted(set((round(x, 6), round(y, 6)) for x, y in pts))
    if len(pts) < 3:
        return pts

    def turn(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    lower, upper = [], []
    for p in pts:
        while len(lower) >= 2 and turn(lower[-2], lower[-1], p) <= 1e-12:
            lower.pop()
        lower.append(p)
    for p in reversed(pts):
        while len(upper) >= 2 and turn(upper[-2], upper[-1], p) <= 1e-12:
            upper.pop()
        upper.append(p)
    return lower[:-1] + upper[:-1]


def _area2(poly):
    """Area of a simple 2D polygon (shoelace)."""
    return abs(sum(poly[i][0] * poly[i - 1][1] - poly[i - 1][0] * poly[i][1] for i in range(len(poly)))) / 2


def _min_rect_axis(hull):
    """(cos, sin) of the direction of the smallest rectangle round a convex
    2D polygon, which has a side along one of its edges."""
    best, axis = None, (1.0, 0.0)
    for i in range(len(hull)):
        ex, ey = hull[i][0] - hull[i - 1][0], hull[i][1] - hull[i - 1][1]
        length = math.hypot(ex, ey)
        if length < 1e-9:
            continue
        c, s = ex / length, ey / length
        xs = [p[0] * c + p[1] * s for p in hull]
        ys = [p[1] * c - p[0] * s for p in hull]
        area = (max(xs) - min(xs)) * (max(ys) - min(ys))
        if best is None or area < best - 1e-12:
            best, axis = area, (c, s)
    return axis


def _section(poly, y, eps=1e-7):
    """(x0, x1) where the line at height y crosses a convex 2D polygon; a
    corner within `eps` of the line counts as on it."""
    xs = []
    for i in range(len(poly)):
        (x0, y0), (x1, y1) = poly[i - 1], poly[i]
        if abs(y1 - y) <= eps:
            xs.append(x1)
        elif abs(y0 - y) > eps and (y0 - y) * (y1 - y) < 0:
            xs.append(x0 + (y - y0) / (y1 - y0) * (x1 - x0))
    return (min(xs), max(xs)) if xs else None


def _bands(poly, band):
    """Rectangles inside a convex 2D polygon: one, if a rectangle fills it;
    else bands across its height, each only as wide as the polygon is at
    both of its edges, which a convex polygon contains (so no band reaches
    outside the face)."""
    ys = [p[1] for p in poly]
    lo, hi = min(ys), max(ys)
    area = _area2(poly)

    # Each band's width is read a hair inside its edges: a rectangle's
    # sides, turned square, still lean by a rounding step, and read at the
    # very top they met in a point, so the top band was dropped (a 0.3 wu
    # hole at the top of Containment's ramp that players fell through).
    hair = 1e-4

    def cut(k):
        out = []
        for i in range(k):
            y0, y1 = lo + (hi - lo) * i / k, lo + (hi - lo) * (i + 1) / k
            a, b = _section(poly, y0 + hair), _section(poly, y1 - hair)
            # Narrower than the shell, a band would reach past the face.
            if a and b and min(a[1], b[1]) - max(a[0], b[0]) > 2 * SLAB_RADIUS:
                out.append((max(a[0], b[0]), min(a[1], b[1]), y0, y1))
        return out

    whole = cut(1)
    if whole and (whole[0][1] - whole[0][0]) * (hi - lo) >= 0.98 * area:
        return whole
    return cut(max(3, math.ceil((hi - lo) / band - 1e-9)))


def _faces(tris):
    """The mesh's faces: (unit normal, [triangle index]) for each connected
    run of coplanar triangles (corners shared), so two coplanar bars of a
    gate stay two faces and nothing spans the gap between them."""
    planes = []
    for i, t in enumerate(tris):
        n = _unit(_cross(_sub(t[1], t[0]), _sub(t[2], t[0])))
        if n is None:
            continue
        d = _dot(n, t[0])
        for g in planes:
            if _dot(n, g[0]) > 0.9995 and abs(d - g[1]) < 0.01:
                g[2].append(i)
                break
        else:
            planes.append([n, d, [i]])
    out = []
    for n, _, idx in planes:
        parent = {i: i for i in idx}

        def find(i):
            while parent[i] != i:
                parent[i] = parent[parent[i]]
                i = parent[i]
            return i

        owner = {}
        for i in idx:
            for p in tris[i]:
                key = tuple(round(c, 4) for c in p)
                if key in owner:
                    parent[find(i)] = find(owner[key])
                else:
                    owner[key] = i
        runs = {}
        for i in idx:
            runs.setdefault(find(i), []).append(i)
        out += [(n, run) for run in runs.values()]
    return out


def _ray_hit(origin, direction, tris, skip):
    """Distance along `direction` to the nearest triangle not in `skip`."""
    best = None
    for i, (a, b, c) in enumerate(tris):
        if i in skip:
            continue
        e1, e2 = _sub(b, a), _sub(c, a)
        p = _cross(direction, e2)
        det = _dot(e1, p)
        if abs(det) < 1e-12:
            continue
        s = _sub(origin, a)
        u = _dot(s, p) / det
        if u < -1e-6 or u > 1 + 1e-6:
            continue
        q = _cross(s, e1)
        v = _dot(direction, q) / det
        if v < -1e-6 or u + v > 1 + 1e-6:
            continue
        t = _dot(e2, q) / det
        # A face's back-to-back twin (t = 0) counts: the slab stays thin.
        if t > -1e-6 and (best is None or t < best):
            best = t
    return best


def slabs(triangles, depth=SLAB_DEPTH, band=SLAB_BAND, limit=SLAB_LIMIT, *, rotation_axis=None):
    """Boxes that lie in a mesh's own faces (world units, outward winding):
    each box's top in the face, reaching `depth` in behind it (less where
    the part is thinner), turned with it (`axes`: the box's x, y and z, z
    the face's normal). A rectangular face is one box; any other face is
    bands inside its outline (`_bands`), per triangle where the face is not
    convex. Nothing stands proud of the mesh. A rectangle is covered whole;
    another face loses notches along its slanting edges, none holding a
    disc of radius over 0.12 wu on a face players stand on or 0.16 wu
    elsewhere, on any Halo 2 door or gear converted so far (a Spartan's
    capsule radius is 0.175 wu). Players and vehicles stand on these
    boxes alone (a machine with only its collision model let a player walk
    through it), and a grid of boxes over a ramp (`boxes`) was a stair of
    0.25 wu risers they could not walk up (#496). Bands widen until there
    are at most `limit` boxes; past that, the grid (Zanzibar's big wheel)."""
    tris = [(triangles[i:i + 3], triangles[i + 3:i + 6], triangles[i + 6:i + 9])
            for i in range(0, len(triangles), 9)]
    faces = _faces(tris)
    for _ in range(5):
        out = []
        for n, run in faces:
            u = _unit(_cross(n, [0.0, 0.0, 1.0])) or _unit(_cross(n, [1.0, 0.0, 0.0]))
            v = _cross(n, u)
            o = tris[run[0]][0]

            def flat(p):
                d = _sub(p, o)
                return (_dot(d, u), _dot(d, v))

            area = sum(_area2([flat(p) for p in tris[i]]) for i in run)
            hull = _hull2([flat(p) for i in run for p in tris[i]])
            pieces = [hull] if _area2(hull) <= area * 1.02 else [_hull2([flat(p) for p in tris[i]]) for i in run]
            for poly in pieces:
                if len(poly) < 3:
                    continue
                c, s = _min_rect_axis(poly)
                ax = [u[k] * c + v[k] * s for k in range(3)]
                ay = [v[k] * c - u[k] * s for k in range(3)]
                turned = [(x * c + y * s, y * c - x * s) for x, y in poly]
                for x0, x1, y0, y1 in _bands(turned, band / 2 if n[2] > 0.7 else band):
                    mid = [(x0 + x1) / 2, (y0 + y1) / 2]

                    def at(fx, fy):
                        return [o[k] + ax[k] * fx + ay[k] * fy for k in range(3)]

                    # In as far as the part allows: rays in from the band's
                    # middle and halfway to its corners.
                    reach = depth
                    back = [-c_ for c_ in n]
                    for fx, fy in [mid] + [((mid[0] + x) / 2, (mid[1] + y) / 2) for x in (x0, x1) for y in (y0, y1)]:
                        hit = _ray_hit(at(fx, fy), back, tris, set(run))
                        if hit is not None:
                            reach = min(reach, 0.9 * hit)
                    reach = max(reach, 0.02)
                    top = at(*mid)
                    out.append({"center": [top[k] - n[k] * reach / 2 for k in range(3)],
                                "half": [max((x1 - x0) / 2 - SLAB_RADIUS, 0.002),
                                         max((y1 - y0) / 2 - SLAB_RADIUS, 0.002),
                                         max(reach / 2 - SLAB_RADIUS, 0.002)],
                                "axes": [ax, ay, list(n)]})
        if len(out) <= limit:
            return out
        band *= 2
    grid = boxes(triangles, limit=limit)
    # The last grid cell can extend almost a full cell past the mesh.
    # For a turn about a grid axis that overhang sweeps a continuous
    # barrier in front of the wheel. Keep the grid between the two end
    # planes without changing its radial fit or the donor's contact skin.
    axes = [i for i, v in enumerate(rotation_axis or ()) if abs(v) > 1e-6]
    if len(axes) == 1:
        k = axes[0]
        lo, hi = min(triangles[k::3]), max(triangles[k::3])
        # Keep even a cell starting exactly on an end plane, with the
        # same minimum half extent as a face slab. Leave flat parts alone.
        if hi - lo >= 0.004:
            for box in grid:
                c, h = box["center"][k], box["half"][k]
                start = max(lo, min(c - h, hi - 0.004))
                end = min(hi, max(c + h, lo + 0.004))
                box["center"][k] = (start + end) / 2
                box["half"][k] = (end - start) / 2
    return grid


def box_reach(b):
    """How far a box reaches from its centre along x, y and z, its convex
    radius included."""
    axes = b.get("axes") or IDENTITY
    return [sum(abs(axes[r][k]) * (b["half"][r] + SLAB_RADIUS) for r in range(3)) for k in range(3)]


def physics_args(box_list):
    """new-tag arguments that make the donor physics model the boxes, in
    one list both its rigid bodies use (the donor's platform mopp and lift
    phantom go unused). A box's `axes` (its x, y and z) are the convex
    transform's rotation i, j and k; a box without them is square to the
    root."""
    n = len(box_list)
    args = ["--resize", f"boxes={n}", "--resize", f"list shapes={n}"]
    lo = [min(b["center"][k] - box_reach(b)[k] for b in box_list) for k in range(3)]
    hi = [max(b["center"][k] + box_reach(b)[k] for b in box_list) for k in range(3)]
    for k, b in enumerate(box_list):
        (cx, cy, cz), (hx, hy, hz) = b["center"], b["half"]
        args += ["--set", f"boxes[{k}].base.material=#0",
                 "--set", f"boxes[{k}].base.volume={8 * hx * hy * hz:.6f}",
                 "--set", f"boxes[{k}].half extents=({hx:.5f}, {hy:.5f}, {hz:.5f})",
                 "--set", f"boxes[{k}].havok w half extents={hx:.5f}",
                 "--set", f"boxes[{k}].convex transform shape.translation=({cx:.5f}, {cy:.5f}, {cz:.5f})"]
        for name, axis in zip("ijk", b.get("axes") or IDENTITY):
            args += ["--set", f"boxes[{k}].convex transform shape.rotation {name}="
                              f"({axis[0]:.6f}, {axis[1]:.6f}, {axis[2]:.6f})"]
        args += ["--set", f"list shapes[{k}].shape reference.shape type=box",
                 "--set", f"list shapes[{k}].shape reference.shape=#{k}",
                 "--set", f"list shapes[{k}].num child shapes={n}"]
    radius = max(math.dist((0, 0, 0), (x, y, z)) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2]))
    args += ["--set", f"lists[0].child shapes size={n}",
             "--set", f"lists[0].child shapes capacity={-2 ** 31 + n}",
             "--set", "lists[0].aabb half extents=({:.5f}, {:.5f}, {:.5f})".format(*[(hi[k] - lo[k]) / 2 for k in range(3)]),
             "--set", "lists[0].aabb center=({:.5f}, {:.5f}, {:.5f})".format(*[(hi[k] + lo[k]) / 2 for k in range(3)])]
    for r in (0, 1):
        args += ["--set", f"rigid bodies[{r}].shape reference.shape type=list",
                 "--set", f"rigid bodies[{r}].shape reference.shape=#0",
                 "--set", f"rigid bodies[{r}].bounding sphere radius={radius:.4f}"]
    return args


# The shipped Blueprint each machine's actor is cloned from: its mesh list
# (BlamMeshSynchronizationComponent RuntimeRegions) then names the part.
DONOR_ACTOR = "BP_ElevatorAB40"
# glTF axes -> Unreal's (merge_ce_scene's glTF metres: x, y up, -CE y).
GLTF_UE = [[1, 0, 0], [0, 0, 1], [0, 1, 0]]


def mesh_list_edits(items, at_cm, rot, *, bones=None, region="default"):
    """vehicle_actor edits that make the elevator Blueprint wear `items`
    (decor entries with mesh, pos, scale: world-aligned meshes standing at
    rest), each on bone `Root` (the simulation's root node, which carries
    the part) at its rest offset from the actor. `rot`: the actor's rotation
    in Unreal's axes (3x3, columns its axes), so the offsets and the mesh's
    rotation undo it. A rig can give a bone per mesh in node-local space."""
    base = f"RuntimeRegions{{{region}}}.Permutations{{default}}"
    edits = [f"0|{base}.StaticMeshes|@len={len(items)}"]
    inv = [[rot[j][i] for j in range(3)] for i in range(3)]
    q = matrix_quat(inv)
    for i, item in enumerate(items):
        d = [item["pos"][k] - at_cm[k] for k in range(3)]
        local = [sum(inv[r][c] * d[c] for c in range(3)) for r in range(3)]
        sc = item.get("scale") or [1.0, 1.0, 1.0]
        bone = bones[i] if bones is not None else "Root"
        pth = f"{base}.StaticMeshes[{i}]"
        edits += [f"0|{pth}.Asset|{item['mesh']}", f"0|{pth}.Class|/Script/Engine.StaticMeshComponent",
                  f"0|{pth}.ParentBoneName|{bone}", f"0|{pth}.MaterialOverrides|@len=0", f"0|{pth}.ComponentTags|@len=0",
                  f"0|{pth}.Transform.Translation|{local[0]:.3f},{local[1]:.3f},{local[2]:.3f}",
                  f"0|{pth}.Transform.Rotation|{q[0]:.6f},{q[1]:.6f},{q[2]:.6f},{q[3]:.6f}",
                  f"0|{pth}.Transform.Scale3D|{sc[0]:.5f},{sc[1]:.5f},{sc[2]:.5f}"]
    return edits


def write_actor_container(actors, name, out, paks, examples, *, donor=DONOR_ACTOR):
    """Clone a Blueprint (by default B40's elevator) per actor into the
    container `name` (with the .pak stub the game mounts it beside) in
    `out`, by crates/ue-asset/examples/vehicle_actor.rs, which renames the
    package, its generated class and default object. Returns the count."""
    if not actors:
        return 0
    work = tempfile.mkdtemp(prefix="h2actors_")
    env = dict(os.environ, MSYS2_ARG_CONV_EXCL="*")
    packages = []
    for actor, edits in actors:
        leaf_ = actor.rsplit("/", 1)[1]
        path = os.path.join(work, leaf_ + ".edits.txt")
        open(path, "w", encoding="utf-8").write("\n".join(edits) + "\n")
        uasset = os.path.join(work, leaf_ + ".uasset")
        subprocess.run([os.path.join(examples, "vehicle_actor.exe"), paks, donor, actor, uasset, "@" + path],
                       check=True, capture_output=True, text=True, env=env)
        packages += ["--package", f"{actor}={uasset}"]
    subprocess.run([os.path.join(examples, "package_add.exe"), paks, out, "--name", name, *packages],
                   check=True, capture_output=True, text=True, env=env)
    shutil.copyfile(os.path.join(paks, "pakchunk115-Windows.pak"), os.path.join(out, name + ".pak"))
    return len(actors)


def leaf(path):
    return path.replace("\\", "/").rsplit("/", 1)[-1].lower().replace(" ", "_")


def actors_main(argv):
    """h2_machines.py actors <staging> <machines.json> <terrain.json> <CODE> <out dir>
    --transform <sbsp.transform.json> --paks P --examples E

    Each placed gear's actor (machines.json `placements`) wearing its part
    meshes (terrain.json entries whose `motion.entry` is the placement), at
    the placement's full rotation, into pakchunk987-MJOLNIRGEAR-<CODE>_P."""
    import numpy as np
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from merge_ce_scene import ce_rotation
    ap = argparse.ArgumentParser(prog="h2_machines.py actors")
    for x in ("staging", "machines", "terrain", "code", "out"):
        ap.add_argument(x)
    ap.add_argument("--transform", required=True)
    ap.add_argument("--paks", default=os.environ.get("HCE_PAKS"))
    ap.add_argument("--examples", required=True)
    a = ap.parse_args(argv)
    placement = json.load(open(os.path.join(a.staging, "placement.json"), encoding="utf-8"))
    manifest = json.load(open(a.machines, encoding="utf-8"))
    terrain = json.load(open(a.terrain, encoding="utf-8"))
    terrain = terrain if isinstance(terrain, list) else [terrain]
    delta = json.load(open(a.transform, encoding="utf-8"))["delta"]
    q = np.array(GLTF_UE, dtype=float)
    actors = []
    for asset, m in manifest.items():
        for n, pl in (m.get("placements") or {}).items():
            e = placement["entries"][int(n)]
            p = [e["pos"][k] + delta[k] for k in range(3)]
            at = [p[0] * 304.8, -p[1] * 304.8, p[2] * 304.8]
            rot = (q @ ce_rotation(*(e.get("rot") or [0.0, 0.0, 0.0])) @ q.T).tolist()
            items = [t for t in terrain if (t.get("motion") or {}).get("entry") == int(n)]
            actors.append((pl["actor"], mesh_list_edits(items, at, rot)))
    name = f"pakchunk987-MJOLNIRGEAR-{a.code.upper()}_P"
    count = write_actor_container(actors, name, a.out, a.paks, a.examples)
    print(f"  {count} gear actor(s) -> {os.path.join(a.out, name)}")


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "actors":
        return actors_main(sys.argv[2:])
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("staging")
    ap.add_argument("code")
    ap.add_argument("out")
    ap.add_argument("--mjolnir", default=os.environ.get("MJOLNIR", "target/release/mjolnir"))
    a = ap.parse_args()
    code = a.code.upper()
    placement = json.load(open(os.path.join(a.staging, "placement.json"), encoding="utf-8"))
    parts = {}
    for e in placement["entries"]:
        m = e.get("h2_motion")
        if m and e["asset"] not in parts:
            parts[e["asset"]] = e
    os.makedirs(a.out, exist_ok=True)
    manifest = {}
    actor_paths = []
    if parts:
        work = tempfile.mkdtemp(prefix="h2mach_")
        run = lambda *args: subprocess.run([a.mjolnir, *args], check=True, capture_output=True, text=True).stdout
        run("extract", "--out", work, "--group", "model_animation_graph", "--filter", DONOR)
        donor_jmad = next(os.path.join(dp, f) for dp, _, fs in os.walk(work) for f in fs
                          if f.endswith(".model_animation_graph"))
        donor = open(donor_jmad, "rb").read()
        for k, (asset, e) in enumerate(sorted(parts.items())):
            m = e["h2_motion"]
            tag = f"objects\\mjolnir\\{code.lower()}\\{leaf(asset)}"
            name = lambda g: f"pakchunk986-MJOLNIRMACH-{code}-{k}{g}"
            axis = m["axis"] if isinstance(m.get("axis"), list) else [0.0, 0.0, 1.0]
            angles = frames_of(m)
            payload = os.path.join(work, f"{k}.jmad")
            open(payload, "wb").write(turn_resource(donor, axis, angles))
            run("new-tag", "--group", "model_animation_graph", "--from", DONOR, "--to", tag, "--payload", payload,
                "--set", f"definitions.animations[0].shared animation data[0].frame count={len(angles)}",
                "--out-dir", a.out, "--name", name("J"))
            radius = 3.0
            groups = "JH"
            if m.get("bsp") and e.get("collision"):
                coll = os.path.join(work, f"{k}.coll")
                run("level", "machine-collision", os.path.join(a.staging, m["bsp"]), "--donor", DONOR, "--out", coll)
                run("new-tag", "--group", "collision_model", "--from", DONOR, "--to", tag, "--payload", coll,
                    "--out-dir", a.out, "--name", name("C"))
                tris = json.load(open(os.path.join(a.staging, e["collision"]), encoding="utf-8"))["triangles"]
                pargs = physics_args(slabs(tris, rotation_axis=axis))
                sets = os.path.join(work, f"{k}.sets")
                # Hundreds of boxes outgrow a command line (Zanzibar's wheel).
                open(sets, "w", encoding="utf-8").write("\n".join(v for f, v in zip(pargs[::2], pargs[1::2]) if f == "--set"))
                resizes = [x for f, v in zip(pargs[::2], pargs[1::2]) if f == "--resize" for x in (f, v)]
                run("new-tag", "--group", "physics_model", "--from", DONOR, "--to", tag, *resizes, "--set-file", sets,
                    "--out-dir", a.out, "--name", name("P"))
                run("new-tag", "--group", "model", "--from", DONOR, "--to", tag,
                    "--set", f"animation=jmad:{tag}", "--set", f"physics_model=phmo:{tag}",
                    "--set", f"collision model=coll:{tag}", "--out-dir", a.out, "--name", name("H"))
                groups = "JCPH"
                # The part's reach from its origin, for the game's distance
                # culling: a hidden actor draws nothing.
                radius = max(1.0, max(math.dist((0, 0, 0), tris[i:i + 3]) for i in range(0, len(tris), 3)))
            else:
                # A turning part with no collision of its own (none staged):
                # a machine all the same, which carries its mesh.
                run("new-tag", "--group", "model", "--from", DONOR, "--to", tag,
                    "--set", f"animation=jmad:{tag}", "--set", "physics_model=none",
                    "--set", "collision model=none", "--out-dir", a.out, "--name", name("H"))
            # The machine tag is each placement's: it names the placement's
            # own actor (`actors`), the elevator Blueprint wearing its part.
            placements = {}
            for n, pe in enumerate(placement["entries"]):
                if pe.get("asset") != asset or not pe.get("h2_motion"):
                    continue
                pa = len(placements)
                actor = f"/Game/MJOLNIR/Maps/{code}/Machines/BP_{code}_Gear{len(actor_paths)}"
                actor_paths.append(actor)
                m_tag = tag + (f"_p{pa}" if pa else "")
                m_name = name("M") + (str(pa) if pa else "")
                subprocess.run([a.mjolnir, "new-tag", "--group", "device_machine", "--from", DONOR, "--to", m_tag,
                                "--set", "type=gear", "--set", f"device.position transition time={1.0 / m['period']:.6f}",
                                "--set", f"device.object.bounding radius={radius:.3f}",
                                "--set", f"device.object.model=hlmt:{tag}", "--asset-reference", actor,
                                "--out-dir", a.out, "--name", m_name],
                               check=True, capture_output=True, text=True, env=dict(os.environ, MSYS2_ARG_CONV_EXCL="*"))
                placements[str(n)] = {"tag": m_tag, "actor": actor, "class": actor.rsplit("/", 1)[1] + "_C"}
            manifest[asset] = {"tag": tag, "class": DONOR_CLASS, "frames": len(angles), "placements": placements,
                               "collision": groups == "JCPH"}
            print(f"  machine {k}: {asset} -> {tag} ({len(angles)} frames over {m['period']:g} s, "
                  f"{len(placements)} placement(s), {'collision' if groups == 'JCPH' else 'no collision'})")
    json.dump(manifest, open(os.path.join(a.out, "machines.json"), "w", encoding="utf-8"), indent=1)
    print(f"{len(manifest)} machine(s) -> {os.path.join(a.out, 'machines.json')}")


if __name__ == "__main__":
    main()
