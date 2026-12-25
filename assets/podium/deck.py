"""The stage's meshes: deck, backdrop screen, sun glow and band.

    python deck.py <podium_meshes.json.gz>

Plain arithmetic, no modelling program: every part is a bevelled block, a
profile pushed along a line, or a flat sheet. Units, axes and pivot are the
game's (see stage.py). The file holds, for each mesh, one position, normal and
colour per vertex and the texture coordinates of each triangle's corners.

A bevel here is one strip whose edges carry the normals of the faces it joins,
so it shades as a round edge at the cost of two triangles.

What the deck's vertex colours carry, for M_MJPodiumDeck:
  red    how open the spot is to the sky (bake_deck.py fills it in)
  green  wear: 1 on edges the paint has gone from, 0 on faces
  blue   the part's own shade, so neighbouring plates differ
  alpha  how much of a part is bare, polished metal

First texture coordinates: the steel's detail tiles, one repeat for DETAIL cm.
Second: the floor's place on the floor map (FLOOR), or its blank corner.
"""
import math
import sys

import numpy as np

import stage

DETAIL = 300.0
FLOOR = (-420.0, 780.0, -830.0, 830.0)      # x from, x to, y from, y to
BLANK = (0.998, 0.002)                      # a corner of the floor map no floor lies on

# The railing leaves the ledge's end and runs out and towards the viewer.
LEDGE_X, LEDGE_Y = -406.0, 200.0
RAIL_WAY = np.array((0.705, 1.0)) / math.hypot(0.705, 1.0)
RAIL_END = 790.0                            # cm along the rail
STEP = math.hypot(0.705, 1.0)               # rail cm for one cm sideways


class Mesh:
    def __init__(self):
        self.position, self.normal, self.colour, self.first, self.second, self.triangles = [], [], [], [], [], []

    def add(self, points, normals, faces, uv, shade=0.5, wear=0.0, bare=0.0, floor=False):
        """Points with their normals, faces as corner lists (any length, convex),
        `uv` in cm across the surface for each point."""
        base = len(self.position)
        wear = np.broadcast_to(np.asarray(wear, float), (len(points),))
        bare = np.broadcast_to(np.asarray(bare, float), (len(points),))
        for k, (p, n) in enumerate(zip(points, normals)):
            n = np.asarray(n, float)
            self.position.append([float(c) for c in p])
            self.normal.append([float(c) for c in n / max(np.linalg.norm(n), 1e-9)])
            self.colour.append([1.0, float(wear[k]), float(shade), float(bare[k])])
            self.first.append([uv[k][0] / DETAIL, uv[k][1] / DETAIL])
            if floor:
                x0, x1, y0, y1 = FLOOR
                self.second.append([(p[1] - y0) / (y1 - y0), (p[0] - x0) / (x1 - x0)])
            else:
                self.second.append(list(BLANK))
        for face in faces:
            for k in range(1, len(face) - 1):
                tri = [face[0], face[k], face[k + 1]]
                a, b, c = (np.asarray(points[i], float) for i in tri)
                cross = np.cross(b - a, c - a)
                size = np.linalg.norm(cross)
                if size < 1e-7:
                    continue
                facing = sum(np.asarray(normals[i], float) for i in tri)
                # Unreal's front faces run clockwise seen from outside, which in
                # its left-handed axes is this cross product against the normal.
                if cross @ facing > 0:
                    tri = [tri[0], tri[2], tri[1]]
                self.triangles.append([base + i for i in tri])

    def data(self):
        def short(rows, digits):
            return [[round(c, digits) for c in row] for row in rows]
        return {"positions": short(self.position, 2), "normals": short(self.normal, 4), "colours": short(self.colour, 3),
                "uv0": short(self.first, 5), "uv1": short(self.second, 5), "triangles": self.triangles}


class Shades:
    """Even, repeatable variety."""

    def __init__(self, seed):
        self.rng = np.random.default_rng(seed)

    def shade(self, middle=0.5, spread=0.16):
        return float(np.clip(middle + self.rng.uniform(-spread, spread), 0, 1))

    def shift(self):
        return self.rng.uniform(0, DETAIL, 2)

    def turn(self):
        return int(self.rng.integers(0, 4))


def turned(points, turn, shift):
    """Texture cm for flat points: turned by quarters and moved, so that no two
    plates show the same scratches."""
    c, s = ((1, 0), (0, 1), (-1, 0), (0, -1))[turn]
    return [((p[0] * c - p[1] * s) + shift[0], (p[0] * s + p[1] * c) + shift[1]) for p in points]


def clip(poly, nx, ny, limit):
    """The part of a convex outline where nx*x + ny*y <= limit."""
    out = []
    for k, p in enumerate(poly):
        q = poly[(k + 1) % len(poly)]
        dp, dq = nx * p[0] + ny * p[1] - limit, nx * q[0] + ny * q[1] - limit
        if dp <= 0:
            out.append(p)
        if (dp < 0 < dq) or (dq < 0 < dp):
            t = dp / (dp - dq)
            out.append((p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t))
    return out


def area(poly):
    return 0.5 * sum(p[0] * q[1] - q[0] * p[1] for p, q in zip(poly, poly[1:] + poly[:1]))


def inset(poly, by):
    """A convex outline (counter-clockwise) with every side moved in."""
    for k in range(len(poly)):
        p, q = poly[k], poly[(k + 1) % len(poly)]
        dx, dy = q[0] - p[0], q[1] - p[1]
        length = math.hypot(dx, dy)
        if length < 1e-6:
            continue
        nx, ny = dy / length, -dx / length
        yield nx, ny, nx * p[0] + ny * p[1] - by


def shrunk(poly, by):
    out = list(poly)
    for nx, ny, limit in inset(poly, by):
        out = clip(out, nx, ny, limit)
    clean = [p for k, p in enumerate(out) if math.dist(p, out[k - 1]) > 0.05]
    return clean if len(clean) > 2 else []


def cut_corners(poly, by):
    """Corners of about a right angle cut off."""
    out = []
    for k, p in enumerate(poly):
        a, b = np.array(poly[k - 1]) - p, np.array(poly[(k + 1) % len(poly)]) - p
        la, lb = np.linalg.norm(a), np.linalg.norm(b)
        if min(la, lb) > by * 4 and abs((a / la) @ (b / lb)) < 0.75:
            out += [tuple(p + a / la * by), tuple(p + b / lb * by)]
        else:
            out.append(tuple(p))
    return out


def plate(mesh, shades, poly, top=0.0, gap=0.55, bevel=0.9, deep=1.6, corner=3.5, shade=0.5, floor=True, bare=0.0, worn=0.55):
    """A floor plate: a flat top, a worn round edge, and the side of the seam.
    The edges wear less than a railing's: the sun lies along the seams, and
    bright steel there draws them as white lines."""
    if area(poly) < 0:
        poly = poly[::-1]
    edge = shrunk(poly, gap)
    if not edge:
        return
    edge = cut_corners(edge, corner) if corner else edge
    inner = shrunk(edge, bevel)
    if len(inner) != len(edge):
        inner = [tuple(np.array(p) + (np.mean(edge, 0) - p) * 0.02) for p in edge]
    count = len(edge)
    points, normals, wear, faces = [], [], [], []
    for p in inner:
        points.append((*p, top)); normals.append((0, 0, 1)); wear.append(0.0)
    faces.append(list(range(count)))
    for k in range(count):
        n = (k + 1) % count
        dx, dy = edge[n][0] - edge[k][0], edge[n][1] - edge[k][1]
        length = max(math.hypot(dx, dy), 1e-6)
        out = (dy / length, -dx / length, 0)
        base = len(points)
        points += [(*edge[k], top - bevel * 0.7), (*edge[n], top - bevel * 0.7), (*edge[k], top - deep), (*edge[n], top - deep)]
        normals += [out] * 4
        wear += [worn, worn, 0.0, 0.0]
        faces += [[k, n, base + 1, base], [base, base + 1, base + 3, base + 2]]
    # The seam's side is unfolded outwards, so that it has room on the texture.
    flat = [(p[0] + n[0] * (top - p[2]), p[1] + n[1] * (top - p[2])) for p, n in zip(points, normals)]
    uv = turned(flat, shades.turn(), shades.shift())
    mesh.add(points, normals, faces, uv, shade, wear, bare, floor)


def block(mesh, shades, centre, half, axes=None, bevel=0.8, shade=0.5, wear=0.8, bare=0.0, skip=()):
    """A box with worn round edges. `axes` are its own three directions; faces
    named in `skip` ("+x", "-z", ...) are left out where nothing can see them."""
    axes = np.eye(3) if axes is None else np.asarray(axes, float)
    centre, half = np.asarray(centre, float), np.asarray(half, float)
    bevel = min(bevel, half.min() * 0.45)
    points, normals, uv, wears, faces, index = [], [], [], [], [], {}
    shift = shades.shift()
    for a in range(3):
        for sign in (-1, 1):
            if ("-" if sign < 0 else "+") + "xyz"[a] in skip:
                continue
            b, c = (a + 1) % 3, (a + 2) % 3
            corners = []
            for sb, sc in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                local = np.zeros(3)
                local[a], local[b], local[c] = sign * half[a], sb * (half[b] - bevel), sc * (half[c] - bevel)
                s = [0, 0, 0]
                s[a], s[b], s[c] = sign, sb, sc
                index[(a, *s)] = len(points)
                corners.append(len(points))
                points.append(centre + local @ axes)
                normals.append(sign * axes[a])
                # The longer side runs along the texture's grain.
                u, v = (local[b], local[c]) if half[b] >= half[c] else (local[c], local[b])
                uv.append((u + shift[0], v + shift[1]))
                wears.append(0.0)
            faces.append(corners)
    edges = []
    for a in range(3):
        for b in range(a + 1, 3):
            c = 3 - a - b
            for sa in (-1, 1):
                for sb in (-1, 1):
                    strip = []
                    for face, sc in ((a, -1), (a, 1), (b, 1), (b, -1)):
                        s = [0, 0, 0]
                        s[a], s[b], s[c] = sa, sb, sc
                        strip.append(index.get((face, *s)))
                    if None not in strip:
                        edges.append(strip)
    tips = []
    for sx in (-1, 1):
        for sy in (-1, 1):
            for sz in (-1, 1):
                tip = [index.get((a, sx, sy, sz)) for a in range(3)]
                if None not in tip:
                    tips.append(tip)
    mesh.add(points, normals, faces, uv, shade, wears, bare)
    # The bevels are their own vertices, so that wear stays on them, with their
    # own narrow strip of the texture.
    for strip in edges:
        size = float(np.linalg.norm(points[strip[1]] - points[strip[0]]))
        wide = float(np.linalg.norm(points[strip[2]] - points[strip[1]]))
        mesh.add([points[i] for i in strip], [normals[i] for i in strip], [[0, 1, 2, 3]],
                 [(x + shift[0], y + shift[1]) for x, y in ((0, 0), (size, 0), (size, wide), (0, wide))], shade, wear, bare)
    for tip in tips:
        mesh.add([points[i] for i in tip], [normals[i] for i in tip], [[0, 1, 2]],
                 [(x + shift[0], y + shift[1]) for x, y in ((0, 0), (bevel, 0), (0, bevel))], shade, wear, bare)


def sweep(mesh, shades, profile, start, way, length, out, shade=0.5, wear=0.8, bare=0.0, bevel=0.8, ends=(True, True),
          slope=(0.0, 0.0)):
    """A profile pushed along a level line. The profile is an open chain of
    (outwards, up) points; its inner corners get worn round edges. `slope`
    slants the ends: cm further along for each cm up."""
    start, way, out = (np.asarray(v, float) for v in (start, way, out))
    up = np.array((0.0, 0.0, 1.0))
    chain = [np.asarray(p, float) for p in profile]
    sides = []
    for p, q in zip(chain, chain[1:]):
        d = q - p
        size = np.linalg.norm(d)
        sides.append((p, q, d / size, size))
    shift = shades.shift()
    strips, walked = [], 0.0
    for k, (p, q, d, size) in enumerate(sides):
        a = p + d * min(bevel, size * 0.4) if k > 0 else p
        b = q - d * min(bevel, size * 0.4) if k < len(sides) - 1 else q
        normal = np.array((-d[1], d[0]))
        strips.append((a, b, normal, walked))
        walked += size

    def ring(point, end):
        along = (length if end else 0.0) + point[1] * slope[end]
        return start + out * point[0] + up * point[1] + way * along, along

    def strip(a, b, na, nb, va, vb, worn):
        points, uv = [], []
        for point, v in ((a, va), (b, vb)):
            for end in (0, 1):
                where, along = ring(point, end)
                points.append(where)
                uv.append((along + shift[0], v + shift[1]))
        three = lambda n: out * n[0] + up * n[1]
        mesh.add(points, [three(na)] * 2 + [three(nb)] * 2, [[0, 1, 3, 2]], uv, shade, worn, bare)

    for k, (a, b, normal, v) in enumerate(strips):
        strip(a, b, normal, normal, v, v + np.linalg.norm(b - a), 0.0)
        if k < len(strips) - 1:
            a2, _, normal2, v2 = strips[k + 1]
            strip(b, a2, normal, normal2, v2 - 0.8, v2, wear)
    for end in (0, 1):
        if ends[end]:
            points = [ring(p, end)[0] for p in chain]
            uv = [(p[0] + shift[0], p[1] + shift[1]) for p in chain]
            mesh.add(points, [way * (1 if end else -1)] * len(points), [list(range(len(points)))], uv, shade, 0.0, bare)


def bolt(mesh, shades, x, y, z=0.0, radius=1.9, height=0.45, sides=10, shade=0.6, floor=True):
    """A flush bolt head: a low cap with a round shoulder and a dimple."""
    ring = [(math.cos(2 * math.pi * k / sides), math.sin(2 * math.pi * k / sides)) for k in range(sides)]
    points, normals, wear = [], [], []
    for scale, lift, nr, nz, worn in ((1.0, 0.0, 1.0, 0.25, 0.2), (0.80, 1.0, 0.25, 1.0, 1.0), (0.45, 1.0, -0.2, 1.0, 0.5), (0.34, 0.35, -0.5, 1.0, 0.0)):
        for c, s in ring:
            points.append((x + c * radius * scale, y + s * radius * scale, z + height * lift))
            normals.append((c * nr, s * nr, nz))
            wear.append(worn)
    faces = []
    for r in range(3):
        for k in range(sides):
            n = (k + 1) % sides
            faces.append([r * sides + k, r * sides + n, (r + 1) * sides + n, (r + 1) * sides + k])
    faces.append([3 * sides + k for k in range(sides)])
    mesh.add(points, normals, faces, turned(points, 0, shades.shift()), shade, wear, 0.35, floor)


def rail_point(along, outwards, side):
    """A point `along` cm from the ledge's end on one of the railings
    (`side` 1 is the picture's left), `outwards` cm off the floor's edge."""
    x = LEDGE_X + RAIL_WAY[0] * along - RAIL_WAY[1] * outwards
    y = LEDGE_Y + RAIL_WAY[1] * along + RAIL_WAY[0] * outwards
    return x, y * side


def outline():
    """The floor: up to the ledge at the far side, the railings left and right."""
    poly = [(-900.0, -828.0), (778.0, -828.0), (778.0, 828.0), (-900.0, 828.0)]
    poly = clip(poly, -1, 0, 398.0)
    for side in (1, -1):
        # Outwards from the railing's line, across it.
        nx, ny = -RAIL_WAY[1], RAIL_WAY[0] * side
        x, y = rail_point(0, 2.5, side)
        poly = clip(poly, nx, ny, nx * x + ny * y)
    return poly


def floor(mesh, shades):
    edge = outline()
    if area(edge) < 0:
        edge = edge[::-1]

    def cell(x0, x1, y0, y1):
        poly = clip(clip(clip(clip(list(edge), -1, 0, -x0), 1, 0, x1), 0, -1, -y0), 0, 1, y1)
        return poly if len(poly) > 2 and abs(area(poly)) > 260 else None

    # Lanes of plates run towards the viewer; the middle one is the width the
    # winner stands on. Thin inlaid strips part the outer lanes.
    lanes = [(-103, 103, 119, 240), (103, 306, 5, 290), (312, 512, 150, 290), (515, 720, 20, 290), (720, 830, 120, 290)]
    for y0, y1, first, length in lanes:
        for side in ((1,) if y0 < 0 else (1, -1)):
            lo, hi = (y0, y1) if side > 0 else (-y1, -y0)
            x = first - 3 * length + (0 if side > 0 or y0 < 0 else 45)
            while x < 780:
                poly = cell(x, x + length, lo, hi)
                if poly:
                    plate(mesh, shades, poly, shade=shades.shade(0.5, 0.22))
                    fasten(mesh, shades, poly)
                x += length
    for side in (1, -1):
        for lo, hi in ((306, 308.2), (309.8, 312)):
            poly = cell(-420, 780, *((lo, hi) if side > 0 else (-hi, -lo)))
            if poly:
                plate(mesh, shades, poly, gap=0.12, bevel=0.3, corner=0, shade=0.72, bare=0.35, worn=0.2)
    # What shows down the seams.
    points = [(*p, -1.5) for p in edge]
    mesh.add(points, [(0, 0, 1)] * len(points), [list(range(len(points)))], points, 0.0)


def fasten(mesh, shades, poly):
    """Bolts and a lifting slot by a plate's corners, for corners in sight."""
    for k, p in enumerate(poly):
        a, b = np.array(poly[k - 1]) - p, np.array(poly[(k + 1) % len(poly)]) - p
        la, lb = np.linalg.norm(a), np.linalg.norm(b)
        if min(la, lb) < 70:
            continue
        a, b = a / la, b / lb
        if abs(a @ b) > 0.5:
            continue
        x, y = np.array(p) + (a + b) * 9.0
        if x > 420 or abs(y) > 520:
            continue
        bolt(mesh, shades, x, y)
        # The slot lies along the lane's side, a little further in.
        way = a if abs(a[0]) > abs(b[0]) else b
        other = b if way is a else a
        at = np.array(p) + way * 34.0 + other * 9.0
        slot(mesh, shades, at, way)


def slot(mesh, shades, at, way):
    """A shallow lifting slot: a worn rim round a dark hollow."""
    way = np.array((way[0], way[1]))
    off = np.array((-way[1], way[0]))
    rims = []
    for reach, wide, z in ((7.6, 2.0, 0.0), (6.9, 1.4, 0.32), (6.4, 1.0, 0.05)):
        rims.append([(*(at + way * sx * reach + off * sy * wide), z) for sx, sy in ((-1, -1), (1, -1), (1, 1), (-1, 1))])
    for r, (normal_out, worn) in enumerate(((1.0, 0.55), (-1.0, 0.2))):
        for k in range(4):
            n = (k + 1) % 4
            quad = [rims[r][k], rims[r][n], rims[r + 1][n], rims[r + 1][k]]
            mid = (np.array(quad[0][:2]) + np.array(quad[1][:2])) / 2 - at
            mid = mid / np.linalg.norm(mid) * normal_out
            normal = (*(mid * 0.5), 1.0)
            mesh.add(quad, [normal] * 4, [[0, 1, 2, 3]], turned(quad, 0, (0, 0)), 0.55, worn, 0.08, True)
    mesh.add(rims[2], [(0, 0, 1)] * 4, [[0, 1, 2, 3]], turned(rims[2], 0, (0, 0)), 0.0, 0.0, 0.0, True)


def ledge(mesh, shades):
    """The kerb along the far edge, with a raised, polished step in its middle."""
    way, out = (0, 1, 0), (-1, 0, 0)
    x = LEDGE_X + 5.0
    kerb = [(0.0, -2.0), (1.6, 6.6), (3.4, 8.0), (24.0, 8.0), (26.0, 6.5), (26.0, -14.0)]
    # In lengths between its joints: how open a part is to the sky is known at
    # its ends only, and the kerb's own two are hidden in the railings.
    joints = (-184, -84, 0, 84, 184)
    cuts = (-LEDGE_Y - 12, *joints, LEDGE_Y + 12)
    for a, b in zip(cuts, cuts[1:]):
        sweep(mesh, shades, kerb, (x, a, 0), way, b - a, out, shade=0.24, bare=0.12, wear=0.5, ends=(False, False))
        # The line of polished steel along its near edge that the sun picks out.
        sweep(mesh, shades, [(1.2, 6.0), (1.5, 7.0), (3.3, 8.4), (4.6, 8.0)], (x, a, 0), way, b - a, out,
              shade=0.50, bare=1.0, bevel=0.2, ends=(False, False))
    step = [(5.0, 7.6), (7.4, 12.4), (9.0, 14.0), (21.0, 14.0), (23.0, 12.0), (23.0, 7.6)]
    sweep(mesh, shades, step, (x, -168, 0), way, 336, out, shade=0.34, bare=0.18, wear=0.4, slope=(1.35, -1.35))
    # A thin inlaid strip on top of the step, and joints across the kerb.
    sweep(mesh, shades, [(11.0, 14.0), (11.2, 15.3), (13.8, 15.3), (14.0, 14.0)], (x, -138, 0), way, 276, out,
          shade=0.95, bare=1.0, bevel=0.2)
    for y in joints:
        high = 14.0 if abs(y) < 150 else 8.0
        block(mesh, shades, (x - 13.5, y, high - 3.2), (11.6, 3.4, 4.0), bevel=0.7, shade=0.35, bare=0.2, skip=("-z",))
        for dx in (-7, 7):
            bolt(mesh, shades, x - 13.5 + dx, y, high + 0.75, 1.3, 0.4, 8, floor=False)


def railing(mesh, shades, side):
    way = np.array((RAIL_WAY[0], RAIL_WAY[1] * side, 0))
    out = np.array((-RAIL_WAY[1], RAIL_WAY[0] * side, 0))
    axes = np.array((way, out, (0, 0, 1.0)))

    def at(along, outwards, z):
        return np.array((*rail_point(along, outwards, side), z))

    def run(profile, first, last, **kind):
        sweep(mesh, shades, profile, at(first, 0, 0), way, last - first, out, **kind)

    # The plinth: a scuffed kick plate, a groove, and a broad step on top. It
    # comes in lengths so that the joints show.
    joints = [-6.0, 128.0, 262.0, 396.0, 530.0, 664.0, RAIL_END]
    for a, b in zip(joints, joints[1:]):
        run([(0.0, -2.0), (0.0, 8.2), (1.2, 9.4), (5.2, 9.4), (5.2, 8.4), (6.6, 8.4), (7.2, 12.0), (8.6, 13.6), (25.0, 13.6),
             (27.0, 12.0), (27.0, -14.0)], a + 0.45, b - 0.45, shade=shades.shade(0.40, 0.10), bare=0.12)

    foot, head = 13.0 * STEP, 79.0 * STEP          # where the brace starts and where it meets the rail
    # The handrail, flat on top and undercut, with a polished inlay the eye follows.
    run([(12.6, 56.4), (11.2, 58.0), (11.2, 62.4), (12.8, 64.0), (22.2, 64.0), (23.8, 62.4), (23.8, 58.0), (22.4, 56.4),
         (12.6, 56.4)], head - 2, RAIL_END, shade=0.46, bare=0.30)
    run([(15.0, 64.0), (15.4, 64.6), (17.2, 64.6), (17.6, 64.0)], head + 6, RAIL_END, shade=0.95, bare=1.0, bevel=0.2)
    run([(14.2, 26.0), (13.4, 27.0), (13.4, 30.6), (14.4, 31.6), (20.6, 31.6), (21.6, 30.6), (21.6, 27.0), (20.8, 26.0),
         (14.2, 26.0)], foot + 21, RAIL_END, shade=0.34, bare=0.15)
    # The brace that slopes up from the ledge: its top is the brightest line on the railing.
    low, high = at(foot - 4, 17.5, 11.5), at(head + 5, 17.5, 61.0)
    lean = (high - low) / np.linalg.norm(high - low)
    over = np.cross(out, lean)
    over = over if over[2] > 0 else -over
    block(mesh, shades, (low + high) / 2, (np.linalg.norm(high - low) / 2, 6.0, 3.4), (lean, out, over), bevel=1.0,
          shade=0.36, bare=0.18, wear=0.4)
    block(mesh, shades, (low + high) / 2 + over * 3.6, (np.linalg.norm(high - low) / 2 - 5, 4.4, 1.3), (lean, out, over),
          bevel=0.3, shade=0.95, bare=1.0)
    # Posts stand in pairs with a dark panel between them.
    for middle in (171.0, 361.0, 551.0):
        middle *= STEP
        for shift in (-13.0, 13.0):
            block(mesh, shades, at(middle + shift, 17.5, 35.0), (5.4, 6.0, 22.4), axes, bevel=1.1, shade=0.12, wear=0.45, bare=0.08, skip=("+z", "-z"))
            block(mesh, shades, at(middle + shift, 11.2, 36.5), (2.4, 0.9, 15.5), axes, bevel=0.5, shade=0.04, wear=0.4, bare=0.03)
            block(mesh, shades, at(middle + shift, 17.0, 15.4), (7.2, 8.0, 2.0), axes, bevel=0.8, shade=0.24, wear=0.5, bare=0.12, skip=("-z",))
            block(mesh, shades, at(middle + shift, 17.5, 54.4), (6.8, 7.0, 2.4), axes, bevel=0.8, shade=0.22, wear=0.5, bare=0.12)
            for reach in (-4.6, 4.6):
                block(mesh, shades, at(middle + shift + reach, 10.6, 17.8), (0.9, 0.9, 0.7), axes, bevel=0.3, shade=0.7, bare=0.6, skip=("-z",))
        block(mesh, shades, at(middle, 19.0, 36.0), (8.4, 1.6, 20.0), axes, bevel=0.6, shade=0.16, bare=0.0, skip=("+x", "-x"))


def strut(mesh, shades, foot, head, side=1):
    """A rib of the hull that leans past the stage: a flat, nearly black blade
    with two fine steel lines down the edge nearer the picture's middle.
    `foot` and `head` are that edge's ends; `side` 1 has the blade on the right
    of it, as the picture sees it, and -1 on the left."""
    foot, head = np.asarray(foot, float), np.asarray(head, float)
    long = np.linalg.norm(head - foot)
    way = (head - foot) / long
    towards = np.array(stage.CAMERA) - (foot + head) / 2
    towards -= way * (towards @ way)
    towards /= np.linalg.norm(towards)
    across = np.cross(way, towards)
    across = across if (across[1] < 0) == (side > 0) else -across
    axes = np.array((way, across, towards))

    def bar(a0, a1, t0, t1, first=0.0, last=1.0, turn=0.0, joint=0.35, **kind):
        """From `a0` to `a1` cm across the blade and `t0` to `t1` towards the
        viewer, for a stretch of its length; `turn` tips it to face outwards."""
        half = (long * (last - first) / 2 - joint, (a1 - a0) / 2, (t1 - t0) / 2)
        c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        own = np.array((way, across * c - towards * s, towards * c + across * s))
        block(mesh, shades, foot + way * long * (first + last) / 2 + across * (a0 + a1) / 2 + towards * (t0 + t1) / 2, half, own, **kind)

    bar(2.0, 46.0, -11.0, -4.0, bevel=0.5, shade=0.0, wear=0.0)         # what shows down the gaps
    # The lines pale towards its foot, where the sun is nearer.
    count = max(round(long / 230), 1)
    for k in range(count):
        part = dict(first=k / count, last=(k + 1) / count, bevel=0.5)
        pale = float(np.interp((k + 0.5) / count, (0.10, 0.42), (1.0, 0.0)))
        bar(0.0, 2.3, -11.0, 1.6, shade=pale, bare=1.0, joint=0.0, skip=("+x", "-x"), **part)
        bar(4.9, 6.6, -5.0, 0.7, shade=pale * 0.85, bare=1.0, joint=0.0, skip=("+x", "-x", "-z"), **part)
        bar(7.2, 32.0, -6.0, 0.0, shade=shades.shade(0.58, 0.05), bare=0.03, wear=0.22, skip=("-z",), **part)
        bar(32.9, 46.2, -6.0, -0.8, shade=shades.shade(0.50, 0.04), bare=0.03, wear=0.22, skip=("-z",), **part)
        bar(46.0, 53.0, -9.0, -3.2, turn=34, shade=shades.shade(0.42, 0.04), bare=0.12, wear=0.22, **part)
    bar(27.0, 27.8, -0.5, 0.45, bevel=0.2, shade=0.50, wear=0.2, bare=0.10, skip=("-z",))


def deck():
    mesh, shades = Mesh(), Shades(4117)
    floor(mesh, shades)
    ledge(mesh, shades)
    for side in (1, -1):
        railing(mesh, shades, side)
    # The rib the mock-up has at the upper right, behind third place and the
    # railing: its edge runs through these two pixels, the upper one so much
    # further away as the blade grows narrower. It goes on past the top of any
    # window, and down to where the railing's foot hides its own.
    low, high = ((stage.uv_of_pixel(1035, 533), 1085.0), (stage.uv_of_pixel(1270, 0), 1490.0))
    low, high = stage.point(*low[0], low[1]), stage.point(*high[0], high[1])
    strut(mesh, shades, low - (high - low) * 0.12, low + (high - low) * 2.35)
    # And a pair further out, which only wide windows show.
    for side in (1, -1):
        strut(mesh, shades, (-290, -640 * side, -30), (-900, -1130 * side, 1150), side)
    return mesh


def sheet(across, up, place, normal, first, second=None):
    """A grid of points with texture coordinates given for each; `across` runs
    left to right in the picture and `up` top to bottom."""
    mesh = Mesh()
    for v in up:
        for u in across:
            mesh.position.append([float(c) for c in place(u, v)])
            mesh.normal.append([float(c) for c in normal(u, v)])
            mesh.colour.append([1.0, 1.0, 1.0, 1.0])
            mesh.first.append([float(c) for c in first(u, v)])
            mesh.second.append([float(c) for c in (second or first)(u, v)])
    wide = len(across)
    for j in range(len(up) - 1):
        for i in range(wide - 1):
            a, b, c, d = j * wide + i, j * wide + i + 1, (j + 1) * wide + i + 1, (j + 1) * wide + i
            for tri in ([a, b, c], [a, c, d]):
                p, q, r = (np.array(mesh.position[k]) for k in tri)
                if np.cross(q - p, r - p) @ np.array(mesh.normal[a]) > 0:
                    tri = [tri[0], tri[2], tri[1]]
                mesh.triangles.append(tri)
    return mesh


def space():
    towards = -stage.axes()[2]

    def texture(u, v):
        x, y = stage.texel_of_uv(u, v)
        return float(x) / stage.TEXTURE[0], float(y) / stage.TEXTURE[1]
    return sheet(stage.U_KNOTS, stage.V_KNOTS, lambda u, v: stage.point(u, v, stage.SCREEN), lambda u, v: towards, texture)


def glow():
    """The glare's sheet. Its texture coordinates are slopes counted from the sun."""
    towards = -stage.axes()[2]
    left, right, top, bottom = stage.U_KNOTS[0], stage.U_KNOTS[-1], stage.V_KNOTS[0], stage.V_KNOTS[-1]
    across = [left, stage.SUN[0], right]
    down = [top, stage.SUN[1], bottom]
    return sheet(across, down, lambda u, v: stage.point(u, v, stage.GLOW), lambda u, v: towards,
                 lambda u, v: (u - stage.SUN[0], v - stage.SUN[1]))


# The band stands round the camera's place like a piece of a drum, behind third
# place and in front of the railing. Its edges lie in two planes through the
# camera, so they are straight lines in the picture.
BAND_FAR, BAND_REACH = 935.0, 58.0
BAND_TOP, BAND_BOTTOM = 410, 533            # the mock-up's pixel rows


def band():
    rise = [math.radians(stage.PITCH) + math.atan(float(stage.uv_of_pixel(672, y)[1])) for y in (BAND_TOP, BAND_BOTTOM)]

    def place(along, down):
        turn = math.radians(BAND_REACH) * (2 * along - 1)
        forward, sideways = BAND_FAR * math.cos(turn), BAND_FAR * math.sin(turn)
        z = stage.CAMERA[2] + forward * math.tan(rise[0] + (rise[1] - rise[0]) * down)
        return stage.CAMERA[0] - forward, stage.CAMERA[1] - sideways, z

    def normal(along, down):
        turn = math.radians(BAND_REACH) * (2 * along - 1)
        return math.cos(turn), math.sin(turn), 0.0
    across = [k / 96 for k in range(97)]
    # Along: angle from straight ahead in units of the reach. Down: 0 to 1.
    return sheet(across, (0.0, 1.0), place, normal, lambda along, down: (along, down))


def main(path):
    meshes = {"SM_MJPodiumDeck": deck(), "SM_MJPodiumSpace": space(), "SM_MJPodiumGlow": glow(), "SM_MJPodiumBand": band()}
    out = {}
    for name, mesh in meshes.items():
        out[name] = mesh.data()
        p = np.array(mesh.position)
        print(f"MJOLNIR {name}: {len(mesh.triangles)} triangles, {len(p)} vertices, from {p.min(0).round(1).tolist()} to {p.max(0).round(1).tolist()}")
    stage.write_meshes(path, out)


if __name__ == "__main__":
    main(sys.argv[1])
