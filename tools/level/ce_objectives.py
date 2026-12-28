#!/usr/bin/env python3
"""King, Oddball and Race placements from a level's own CE netgame markers.

gen_ce_level.py keeps CE's HillFlag, OddballSpawn and RaceTrack flags in the
level's `markers`. This turns them into what blam-megalo's King, Oddball and
Race variants look for: invisible scenery labelled `koth_hill`, `oddball_spawn`
and `race_flag`.

A CE hill is a polygon: its corners are the HillFlags that share a team index,
and that index is the hill's number. The simulation's boundaries are simple
shapes, so each hill becomes a cylinder of the polygon's area around its
centre, tall enough for every corner. Hills rotate in team index order, which
the script reads from each object's spawn order.

Identified Halo 2 flags instead describe curved outlines and separate
height limits. Fit each outline with a scoring box or cylinder.

CE reads a hill's first 12 flags in tag order and no more, and `markers` keeps
tag order, so a CE map's hill uses those 12. One flag alone is a 2 by 2 wu
square around it.

A race track is its RaceTrack flags in team index order. Indices have gaps
(Derelict skips 9, Longest has no 0), so spawn order is the sorted rank, 0 to
n-1, and the script walks ranks. A checkpoint is a cylinder; a map has one
radius for all of them, small enough that two flags in a row never overlap.

Run on a level already converted, this replaces its placements and rewrites
its `modes`, so a map gains the modes without a new conversion:

    python tools/level/ce_objectives.py path/to/map.level.json
"""
import argparse
import copy
import json
import math
import statistics
from collections import defaultdict
from pathlib import Path

# Invisible scenery with a multiplayer block (tools/level/build_ctf_flag.sh).
MARKER_SCENERY = r"objects\multi\ctf\flag_stand"
HILL_LABEL = "koth_hill"
BALL_LABEL = "oddball_spawn"
# A single-ball map has no sequence to walk. A 40 here opts in to the
# matching return rule in the shared Oddball and Team Oddball variants.
H2_BALL_SECONDS = 40
RACE_LABEL = "race_flag"
HEALTH_LABEL = "ce_health_pack"
LABEL = "multiplayer data.megalo label"
# The spawn search takes any scenery with a multiplayer block whose owner team
# is the player's, or neutral: it never asks for a spawn location (sim
# 0x2f84e0). Neutral markers and health pack spots took most of Prisoner's
# respawns. No game type plays an eighth team.
MARKER_TEAM = "eighth party"
TELEPORTERS = "objects\\multi\\teleporters\\"


def is_teleporter(o):
    return o.get("group") == "scenery" and o.get("tag", "").startswith(TELEPORTERS)


def park(level):
    """A copy of a level with every teleporter end (sender, receiver, two-way)
    on the eighth team, and how many ends that moved. With no team, an end is
    team 0's: red respawned on pads (#346)."""
    level = copy.deepcopy(level)
    moved = 0
    for o in (level.get("blam") or {}).get("objects") or []:
        if is_teleporter(o) and (o.get("set") or {}).get("multiplayer data.owner team") != MARKER_TEAM:
            o.setdefault("set", {})["multiplayer data.owner team"] = MARKER_TEAM
            moved += 1
    return level, moved


# CE's teleporter channels, by index: a teleport flag's team index.
CHANNELS = ("alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
            "kilo", "lima", "mike", "november", "oscar", "papa", "quebec", "romeo", "sierra", "tango",
            "uniform", "victor", "whiskey", "xray", "yankee", "zulu")
CHANNEL = "multiplayer data.teleporter channel"
PAD_RADIUS = "multiplayer data.boundary width or radius"
LEGACY_PAD_RADIUS = 0.35
H2_TELEPORTER_RADIUS = 0.5


def refresh_pad(game, item):
    """Update the old generated cylinder on a Halo 2 rebake. Leave custom
    bounds and the pairing, orientation and landing correction alone."""
    if str(game).lower() not in ("halo2", "halo2_mcc") or not is_teleporter(item):
        return
    values = item.get("set") or {}
    if (CHANNEL in values and values.get("multiplayer data.boundary shape") == "cylinder"
            and values.get(PAD_RADIUS) == str(LEGACY_PAD_RADIUS)):
        values[PAD_RADIUS] = str(H2_TELEPORTER_RADIUS)


def drop_teleporters(level, channels):
    """A copy of a level without the teleporters of these channels (names,
    as CHANNELS): both ends' objects and their teleport flags, and how many
    objects went. A channel the level does not have is an error."""
    want = {c.lower() for c in channels}
    unknown = want - set(CHANNELS)
    if unknown:
        raise ValueError(f"unknown teleporter channel(s) {sorted(unknown)}")
    level = copy.deepcopy(level)
    blam = level.get("blam") or {}
    objects = blam.get("objects") or []
    keep = [o for o in objects if not (is_teleporter(o) and (o.get("set") or {}).get(CHANNEL, "").lower() in want)]
    found = {(o.get("set") or {}).get(CHANNEL, "").lower() for o in objects if o not in keep}
    if want - found:
        raise ValueError(f"no teleporter on channel(s) {sorted(want - found)}")
    blam["objects"] = keep
    teams = {CHANNELS.index(c) for c in want}
    level["markers"] = [mk for mk in level.get("markers") or []
                        if not (mk.get("type") in ("teleport_from", "teleport_to") and mk.get("team") in teams)]
    return level, len(objects) - len(keep)


CM_PER_WORLD_UNIT = 304.8
CAPTURE_RADIUS = 1.0   # world units
H2_NEUTRAL_MODES = ("neutral_flag", "neutral_bomb")
# A polygon needs this many corners. One flag is CE's square (below); a map
# whose only HillFlag is a stray one, as Night-Lockout's, still has no hill.
HILL_MIN_CORNERS = 3
# find_netgame_flags stops at MAXIMUM_HILL_POINTS, in tag order. Halo 2's
# hills are another engine's, so they keep every corner.
HILL_MAX_FLAGS = 12
# king.c: one flag gives corners 1 wu either way of it.
HILL_LONE_FLAG_HALF = 1.0    # world units
# A hill stays big enough to stand in and reaches above its highest corner by
# a Spartan's jump.
HILL_MIN_RADIUS = 0.5    # world units
HILL_HEADROOM = 1.5
HILL_FOOTROOM = 0.5
# CE touches at 1.5 wu on foot and 2.5 wu in a vehicle (race.c); one boundary
# has to serve both, so it starts at 6 m and shrinks until flags in a row, the
# closing leg included, are two radii apart. Flags stacked on two floors stand
# 5 m apart at the least (Derelict), so the height stays under that: a racer
# on one floor never touches the flag on the other. CE has no height limit in
# a vehicle, but no vehicle track stacks its flags that tightly.
RACE_RADIUS = 600.0      # cm
RACE_MIN_RADIUS = 250.0  # cm
RACE_TOP = 1.5           # world units
RACE_BOTTOM = 1.0


def _hull(points):
    """The convex hull of (x, y) points, in order (Andrew's monotone chain)."""
    points = sorted(set(points))
    if len(points) < 3:
        return points

    def half(seq):
        out = []
        for p in seq:
            while len(out) >= 2 and ((out[-1][0] - out[-2][0]) * (p[1] - out[-2][1])
                                     - (out[-1][1] - out[-2][1]) * (p[0] - out[-2][0])) <= 0:
                out.pop()
            out.append(p)
        return out[:-1]

    return half(points) + half(reversed(points))


def _area_and_centre(hull):
    """A polygon's area and centroid; the corners' mean if it has no area."""
    twice = cx = cy = 0.0
    for (x0, y0), (x1, y1) in zip(hull, hull[1:] + hull[:1]):
        cross = x0 * y1 - x1 * y0
        twice += cross
        cx += (x0 + x1) * cross
        cy += (y0 + y1) * cross
    if abs(twice) < 1e-6:
        return 0.0, (sum(p[0] for p in hull) / len(hull), sum(p[1] for p in hull) / len(hull))
    return abs(twice) / 2, (cx / (3 * twice), cy / (3 * twice))


def fit_hill(corners):
    """The cylinder for one hill's corners (Unreal cm): centre (cm), then its
    radius, height above and depth below in world units."""
    area, (x, y) = _area_and_centre(_hull([(c[0], c[1]) for c in corners]))
    radius = max(math.sqrt(area / math.pi) / CM_PER_WORLD_UNIT, HILL_MIN_RADIUS)
    low, high = min(c[2] for c in corners), max(c[2] for c in corners)
    return ([round(x, 3), round(y, 3), round(low, 3)], round(radius, 4),
            round((high - low) / CM_PER_WORLD_UNIT + HILL_HEADROOM, 4), HILL_FOOTROOM)


def _outline(corners):
    """32 points along a Halo 2 hill, in marker order. Each pair controls
    one cubic arc between the midpoints of the gaps to adjacent pairs."""
    arcs = len(corners) // 2
    points = []
    for i in range(arcs):
        a, b = corners[i * 2:i * 2 + 2]
        prev, nxt = corners[i * 2 - 1], corners[(i * 2 + 2) % len(corners)]
        count = 32 * (i + 1) // arcs - 32 * i // arcs
        for j in range(count):
            t = j / count
            u = 1 - t
            points.append(tuple(u**3 * (prev[k] + a[k]) / 2 + 3 * u*u*t * a[k]
                                + 3 * u*t*t * b[k] + t**3 * (b[k] + nxt[k]) / 2
                                for k in (0, 1)))
    return points


def _overlap(points, area, sides, size):
    """Intersection over union with a convex shape. Clip the outline
    against each face (unit normal x, y and distance from the origin)."""
    for nx, ny, distance in sides:
        clipped = []
        x, y = points[-1]
        start = nx * x + ny * y - distance
        for a, b in points:
            end = nx * a + ny * b - distance
            if (end > 0) != (start > 0):
                t = start / (start - end)
                clipped.append((x + t * (a - x), y + t * (b - y)))
            if end <= 0:
                clipped.append((a, b))
            x, y, start = a, b, end
        if len(clipped) < 3:
            return 0
        points = clipped
    shared, _ = _area_and_centre(points)
    return shared / (area + size - shared)


def _box(points):
    """The minimum-area enclosing rectangle lies along a hull edge."""
    hull = _hull(points)
    best = None
    for (x, y), (a, b) in zip(hull, hull[1:] + hull[:1]):
        angle = math.atan2(b - y, a - x) % (math.pi / 2)
        c, s = math.cos(angle), math.sin(angle)
        u = [px * c + py * s for px, py in points]
        v = [py * c - px * s for px, py in points]
        w, h = (max(u) - min(u)) / 2, (max(v) - min(v)) / 2
        if best is None or 4 * w * h < best[0]:
            best = 4 * w * h, angle, min(u) + w, min(v) + h, w, h
    return best


def _fit_outline(points):
    """Choose between an equal-area circle and a turned box. Return centre,
    radius or half extents, and yaw, in Unreal cm and degrees."""
    area, (x, y) = _area_and_centre(points)
    if area < 1e-6:
        return None
    radius = math.sqrt(area / math.pi)
    # A 64-sided approximation is sufficient to rank the circle.
    sides = ((math.cos(i * math.tau / 64), math.sin(i * math.tau / 64),
              radius * math.cos(math.pi / 64)) for i in range(64))
    score = _overlap([(px - x, py - y) for px, py in points], area, sides, area)
    fit = x, y, radius, 0, 0
    _, angle, u, v, w, h = _box(points)
    c, s = math.cos(angle), math.sin(angle)
    local = [(px * c + py * s - u, py * c - px * s - v) for px, py in points]
    # Trim each side independently. A hill with a tapered end can have
    # most of its area in just one half of the enclosing box.
    def quality(faces):
        right, left, up, down = faces
        sides = [(1, 0, right), (-1, 0, left), (0, 1, up), (0, -1, down)]
        return _overlap(local, area, sides, (right + left) * (up + down))

    extents = [w, w, h, h]
    faces = extents.copy()
    best = quality(faces)
    for step in (0.25, 0.125, 0.0625, 0.03125, 0.015625, 0.0078125):
        for i, extent in enumerate(extents):
            start = faces[i]
            for delta in (-step, step):
                candidate = faces.copy()
                candidate[i] = start + delta * extent
                if candidate[i] <= extent:
                    value = quality(candidate)
                    if value > best:
                        faces, best = candidate, value
    if best <= score:
        return fit
    right, left, up, down = faces
    u += (right - left) / 2
    v += (up - down) / 2
    return u*c - v*s, u*s + v*c, (right + left) / 2, (up + down) / 2, math.degrees(angle)


def _marker_object(pos, label, order, radius, top, bottom):
    return {
        "tag": MARKER_SCENERY,
        "group": "scenery",
        "pos": pos,
        "rot": [0, 0, 0],
        "set": {
            LABEL: label,
            "multiplayer data.owner team": MARKER_TEAM,
            "multiplayer data.spawn order": f"{order}",
            "multiplayer data.boundary shape": "cylinder",
            "multiplayer data.boundary width or radius": f"{radius}",
            "multiplayer data.boundary positive height": f"{top}",
            "multiplayer data.boundary negative height": f"{bottom}",
        },
    }


def h2_fall_markers(z, bounds, offset_z, hidden):
    """Two copies of the return plane, one visible in each pair of modes.
    Reuse labels already in the variants so a map loses no vehicle filters.
    The spawn order distinguishes the box from both starts and live balls.
    """
    if not z or not math.isfinite(z):
        return []
    lo, hi = bounds["min"], bounds["max"]
    # The scenario bounds include the canvas translation and the margin.
    # Place the top just below the reset height (the test is strict).
    top_z = (z + offset_z) * CM_PER_WORLD_UNIT
    pos = [round((lo[0] + hi[0]) * CM_PER_WORLD_UNIT / 2, 1),
           round(-(lo[1] + hi[1]) * CM_PER_WORLD_UNIT / 2, 1),
           (math.ceil(top_z * 10) - 1) / 10]
    width = round(hi[0] - lo[0] + 2, 4)
    length = round(hi[1] - lo[1] + 2, 4)
    depth = round(max(1, z + offset_z - lo[2]) + 1, 4)
    markers = []
    for label in ("ctf_spawn_none", "oddball_ball"):
        obj = _marker_object(pos, label, 101, width, 0, depth)
        obj["set"].update({
            "multiplayer data.spawn flags": hidden,
            "multiplayer data.boundary shape": "box",
            "multiplayer data.boundary box length": str(length),
        })
        markers.append(obj)
    return markers


def _h2_pickup(start, order, to_ue, yaw_ue):
    pos, yaw = to_ue(start["pos"]), yaw_ue(start["facing"])
    marker = _marker_object(pos, "ctf_spawn_none", order, 0.5, 0.9, 0.1)
    marker["rot"][1] = yaw
    return marker, {"pos": pos, "yaw": yaw}


def h2_assault_points(flags, to_ue, yaw_ue, hidden):
    """One-sided Assault. A side takes the objective at its own pickup
    to either post at the other base. All geometry is in world units."""
    def points(kind, side, order):
        return [f for f in flags if f["type"] == kind and f["team"] == side
                and f.get("identifier", 0) == order and (f.get("variant_mask", 0) & 2)]

    markers, homes, used = [], [], []
    info = {"assault_stands": homes}
    for side, team in enumerate(("red", "blue")):
        spawns = points("AssaultBombSpawn", side, 0)
        posts = points("AssaultBombReturn", side, 0)
        # One map has only a multi-bomb pickup for one team. Our variant
        # swaps roles at the same bases, so use that team's flag if needed.
        if not spawns:
            spawns = points("CtfFlag", side, 0)
        if not spawns or not posts:
            return [], {}, []
        start = spawns[0]
        if start["type"] == "AssaultBombSpawn":
            used.append(start)
        pickup, home = _h2_pickup(start, 110 + side, to_ue, yaw_ue)
        markers.append(pickup)
        # The defenders retain ownership of the object to keep its pickup
        # permissions and colour. The loader pins it by that colour.
        homes.append({"team": ("blue", "red")[side], **home})
        goals = info["assault_" + team] = []
        for index, post in enumerate(posts[:2]):
            used.append(post)
            x, y, z = post["pos"]
            radius, top, bottom = 0.5, 0.9, 0.1
            for corner in points("AssaultBombReturn", side, index + 1):
                used.append(corner)
                a, b, c = corner["pos"]
                radius = max(radius, math.hypot(a - x, b - y))
                top = max(top, 0.9 + c - z)
                bottom = max(bottom, 0.1 + z - c)
            pos = to_ue(post["pos"])
            order = 112 + 2 * index + side
            markers.append(_marker_object(pos, "ctf_spawn_none", order,
                                          round(radius, 5), round(top, 5), round(bottom, 5)))
            goals.append([*pos, round(radius * CM_PER_WORLD_UNIT, 1)])
    for obj in markers:
        obj["set"]["multiplayer data.spawn flags"] = hidden
    return markers, info, used


def h2_ctf_points(flags, to_ue, yaw_ue, hidden):
    """Keep the existing Assault layout, then add each complete neutral
    layout. A flag scores at the carrier's own return point. A bomb uses
    the opponent's Assault cylinders only when the geometry matches."""
    markers, info, used = h2_assault_points(flags, to_ue, yaw_ue, hidden)
    neutral = [f for f in flags if type(f.get("variant_mask")) is int and f["variant_mask"] & 4
               and type(f.get("identifier")) is int and type(f.get("team")) is int]

    def one(kind, side):
        rows = [f for f in neutral if f["type"] == kind and f["team"] == side and f["identifier"] == 0]
        return rows[0] if len(rows) == 1 else None

    def sites(rows):
        # Pair alternate posts with their extent markers by identifier.
        # Keep tag order within each group, including the two centres.
        return sorted(((f["team"], f.get("identifier", -1), f["pos"]) for f in rows
                       if f["type"] == "AssaultBombReturn"), key=lambda r: r[:2])

    flag, bomb = one("CtfFlag", 8), one("AssaultBombSpawn", 8)
    posts = [one("CtfFlagReturn", side) for side in (0, 1)]
    bomb_posts = [f for f in neutral if f["type"] == "AssaultBombReturn" and f["team"] in (0, 1)]
    shared_posts = bool(markers) and sites(bomb_posts) == sites(used)
    extra = []
    if flag and all(posts):
        origin, info["neutral_flag"] = _h2_pickup(flag, 116, to_ue, yaw_ue)
        extra.append(origin)
        used.append(flag)
    if bomb and shared_posts:
        origin, info["neutral_bomb"] = _h2_pickup(bomb, 117, to_ue, yaw_ue)
        extra.append(origin)
        used.append(bomb)
        used.extend(f for f in bomb_posts if f not in used)
    if "neutral_flag" in info:
        for side, team in enumerate(("red", "blue")):
            pos = to_ue(posts[side]["pos"])
            goal = _marker_object(pos, "ctf_spawn_none", 118 + side, CAPTURE_RADIUS, 0, 0)
            goal["set"]["multiplayer data.boundary shape"] = "sphere"
            extra.append(goal)
            info["neutral_flag_" + team] = [[*pos, round(CAPTURE_RADIUS * CM_PER_WORLD_UNIT, 1)]]
            used.append(posts[side])
    for obj in extra:
        obj["set"]["multiplayer data.spawn flags"] = hidden
    return markers + extra, info, used


def _lone_flag_corners(pos):
    """CE's square around a hill of one flag (cm)."""
    half = HILL_LONE_FLAG_HALF * CM_PER_WORLD_UNIT
    return [[pos[0] + dx, pos[1] + dy, pos[2]] for dx in (-half, half) for dy in (-half, half)]


def _hills(markers, max_flags):
    """Each hill's corners, in team index order."""
    hills = defaultdict(list)
    for m in markers:
        if m["type"] == "hill":
            hills[m["team"]].append(m["pos"])
    if not any(len(c) >= HILL_MIN_CORNERS for c in hills.values()):
        return []
    ordered = []
    for team in sorted(hills):
        corners = hills[team][:max_flags]
        if len(corners) == 1:
            ordered.append(_lone_flag_corners(corners[0]))
        elif len(corners) >= HILL_MIN_CORNERS:
            ordered.append(corners)
    return ordered


def _halo2_hills(markers):
    """A marker's identifier separates outline controls from height limits.
    An older pack with no identifiers must keep its original cylinders."""
    by_index = defaultdict(list)
    for m in markers:
        if m["type"] == "hill":
            by_index[m["team"]].append(m)
    hills = []
    for index in sorted(by_index):
        group = by_index[index]
        corners = [m["pos"] for m in group if m["identifier"] == 0][:16]
        if len(corners) < 4:
            continue
        corners = corners[:len(corners) // 2 * 2]
        fit = _fit_outline(_outline(corners))
        if fit is None:
            continue
        x, y, hw, hh, yaw = fit
        heights = [m["pos"] for m in group if m["identifier"] == 1][:8]
        z = [p[2] for p in corners + heights]
        # Draw the wall near the playable surface, even on bridges where
        # a separate height marker extends the scoring volume below it.
        surface = round(statistics.median(p[2] for p in corners), 3)
        pos = [round(x, 3), round(y, 3), surface]
        # The target counts a biped even if just its head reaches the
        # boundary. Put the floor on the lowest flag.
        top = round((max(z) - surface) / CM_PER_WORLD_UNIT + 0.8, 4)
        bottom = round((surface - min(z)) / CM_PER_WORLD_UNIT, 4)
        # Width follows local X. Both box dimensions are full lengths.
        width = (2 * hw if hh else hw) / CM_PER_WORLD_UNIT
        obj = _marker_object(pos, HILL_LABEL, len(hills), round(width, 4), top, bottom)
        if hh:
            obj["set"]["multiplayer data.boundary shape"] = "box"
            obj["set"]["multiplayer data.boundary box length"] = str(round(2 * hh / CM_PER_WORLD_UNIT, 4))
            obj["rot"][1] = round(yaw, 4)
        hills.append(obj)
    return hills


def _identified(markers):
    hills = [m for m in markers if m["type"] == "hill"]
    return bool(hills) and all("identifier" in m for m in hills)


def write_hills(level, objects, halo2):
    """Keep the four-number list for older HUDs. New HUDs also know the
    half extents along and across the object, yaw and heights above and
    below the surface. Distances are in cm and yaw in degrees."""
    hills = [o for o in objects if o["set"].get(LABEL) == HILL_LABEL]
    level.pop("koth_hills", None)
    level.pop("koth_bounds", None)
    if not hills:
        return
    level["koth_hills"] = hill_list(hills)
    if halo2 and _identified(level["markers"]):
        bounds = []
        for o in sorted(hills, key=lambda h: int(h["set"]["multiplayer data.spawn order"])):
            fields = o["set"]
            hx = hy = 0
            if fields["multiplayer data.boundary shape"] == "box":
                hx = float(fields["multiplayer data.boundary width or radius"]) * CM_PER_WORLD_UNIT / 2
                hy = float(fields["multiplayer data.boundary box length"]) * CM_PER_WORLD_UNIT / 2
            top = float(fields["multiplayer data.boundary positive height"]) * CM_PER_WORLD_UNIT
            bottom = float(fields["multiplayer data.boundary negative height"]) * CM_PER_WORLD_UNIT
            bounds.append([round(hx, 1), round(hy, 1), o["rot"][1], round(top, 1), round(bottom, 1)])
        level["koth_bounds"] = bounds


def race_radius(track):
    """One checkpoint radius for a track's flags (cm positions in rank order),
    in world units."""
    closest = min(math.dist(a, b) for a, b in zip(track, track[1:] + track[:1]))
    return round(min(max(closest / 2, RACE_MIN_RADIUS), RACE_RADIUS) / CM_PER_WORLD_UNIT, 4)


def _race_track(markers):
    """A track's flags in rank order; a track needs two."""
    flags = sorted((m for m in markers if m["type"] == "race_track"), key=lambda m: m["team"])
    teams = [m["team"] for m in flags]
    if len(set(teams)) != len(teams):
        raise ValueError(f"two race flags share an index: {teams}")
    return [m["pos"] for m in flags] if len(flags) >= 2 else []


def objective_objects(markers, hill_flags=HILL_MAX_FLAGS, *, halo2=False):
    """The level objects for a level's markers, and the modes they allow.
    `hill_flags` is how many of a hill's flags count, None for all of them."""
    objects, modes = [], []
    if halo2 and _identified(markers):
        objects.extend(_halo2_hills(markers))
    else:
        for order, corners in enumerate(_hills(markers, hill_flags)):
            pos, radius, top, bottom = fit_hill(corners)
            objects.append(_marker_object(pos, HILL_LABEL, order, radius, top, bottom))
    if objects:
        modes.append("koth")
    balls = [m for m in markers if m["type"] == "oddball"]
    if halo2:
        # Halo 2 assigns flags in scenario order, one per ball. Our variant
        # has one ball. Keep the rest in markers for later multi-ball games.
        balls = balls[:1]
    for m in sorted(balls, key=lambda b: b["team"]):
        if halo2:
            home = _marker_object(m["pos"], BALL_LABEL, H2_BALL_SECONDS, 0.5, 0, 0)
            home["set"]["multiplayer data.boundary shape"] = "sphere"
            objects.append(home)
        else:
            objects.append(_marker_object(m["pos"], BALL_LABEL, 0, 1, 1, 0.5))
    if balls:
        modes.append("oddball")
    track = _race_track(markers)
    if track:
        radius = race_radius(track)
        for rank, pos in enumerate(track):
            objects.append(_marker_object(pos, RACE_LABEL, rank, radius, RACE_TOP, RACE_BOTTOM))
        modes.append("race")
    return objects, modes


def _in_order(objects, label):
    """Each object with a label as x, y, z and radius in Unreal cm, by spawn
    order."""
    found = [o for o in objects if o["set"].get(LABEL) == label]
    found.sort(key=lambda o: int(o["set"]["multiplayer data.spawn order"]))
    rows = []
    for obj in found:
        fields = obj["set"]
        radius = float(fields["multiplayer data.boundary width or radius"])
        if fields.get("multiplayer data.boundary shape") == "box":
            radius = math.sqrt(radius * float(fields["multiplayer data.boundary box length"]) / math.pi)
        rows.append([*obj["pos"], round(radius * CM_PER_WORLD_UNIT, 1)])
    return rows


def hill_list(objects):
    """What MJOLNIRHud's hill marker reads, in rotation order."""
    return _in_order(objects, HILL_LABEL)


def race_list(objects):
    """What MJOLNIRHud's checkpoint marker reads, by rank."""
    return _in_order(objects, RACE_LABEL)


def hill_flags_for(game):
    """How many flags of a hill count on a map from this game."""
    base = str(game or "").lower().removesuffix("_mcc")
    return None if base in ("halo2", "halo2a", "halo3", "haloreach", "halo4") else HILL_MAX_FLAGS


def apply(level, race=True):
    """Put a level's objective placements and modes in place. Idempotent.
    `race` False leaves a track out, for a map whose track its vehicles can't
    drive: Coldsnap's flies, with a 7 km closing leg."""
    objects = level["blam"]["objects"]
    objects[:] = [o for o in objects if o.get("set", {}).get(LABEL) not in (HILL_LABEL, BALL_LABEL, RACE_LABEL)]
    game = level.get("game")
    for o in objects:
        refresh_pad(game, o)
        if o.get("set", {}).get(LABEL) == HEALTH_LABEL:
            o["set"]["multiplayer data.owner team"] = MARKER_TEAM
    halo2 = str(game).lower() in ("halo2", "halo2_mcc")
    added, modes = objective_objects(level.get("markers") or [], hill_flags_for(game), halo2=halo2)
    if not race:
        added = [o for o in added if o["set"][LABEL] != RACE_LABEL]
        modes = [m for m in modes if m != "race"]
    objects.extend(added)
    # Fresh conversions and neutral upgrades both put the authored neutral
    # modes after King, Oddball and Race. Keep only those already present.
    current = level.get("modes", ["slayer"])
    neutral = H2_NEUTRAL_MODES if halo2 else ()
    keep = [m for m in current if m not in ("koth", "oddball", "race", *neutral)]
    level["modes"] = keep + modes + [m for m in current if m in neutral]
    write_hills(level, added, halo2)
    level.pop("race_flags", None)
    if "race" in modes:
        level["race_flags"] = race_list(added)
    return level


def settle(level, race=True):
    """A level with its objectives as `apply` gives them, and whether that
    changed anything. A level already right comes back as it is, its objects
    in their own order: `apply` puts the objectives last, and a level
    converted with them has its machines after them."""
    new = apply(copy.deepcopy(level), race)

    def placed(lv):
        return sorted(json.dumps(o, sort_keys=True) for o in lv["blam"]["objects"])

    same = (all(level.get(k) == new.get(k) for k in ("modes", "koth_hills", "koth_bounds", "race_flags"))
            and placed(level) == placed(new))
    return (level, False) if same else (new, True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("level", type=Path)
    args = parser.parse_args()
    level = apply(json.loads(args.level.read_text(encoding="utf-8")))
    args.level.write_text(json.dumps(level, indent=2) + "\n", encoding="utf-8")
    print(f"{args.level}: modes {level['modes']}, "
          f"{sum(o.get('set', {}).get(LABEL) == HILL_LABEL for o in level['blam']['objects'])} hills, "
          f"{sum(o.get('set', {}).get(LABEL) == BALL_LABEL for o in level['blam']['objects'])} ball spawns, "
          f"{sum(o.get('set', {}).get(LABEL) == RACE_LABEL for o in level['blam']['objects'])} race flags")


if __name__ == "__main__":
    main()
