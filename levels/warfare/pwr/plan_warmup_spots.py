"""Choose PWR's warmup player starts on the neutral base, from the compiled collision.

Warmup used to put every player on one flag (`pwr_warmup`, beside the red home).
These spots spread them over the third base instead: the finalized site SITE, at
its front court. Every base is the same kit, and a home's court is its site plus
the policy's `home_apron_offset_m`, so the neutral base's court is found the same
way. Candidates sit on a SPACING lattice around the court. One is kept only where
the collision scene has the court's own floor under it (within FLOOR_TOLERANCE_M),
headroom above it, and nothing within CLEARANCE_M across a biped's height band.
The COUNT nearest the court are kept, nearest first, so a small lobby lands
together in the middle.

With --write they go into layout.json as `warmup_spots_m`: support floors, as
`warmup_m` and the homes are. prepare_runtime.py names them pwr_warmup_1..N at
floor + 0.8 m and generate_warfare_layout.py gives the native side their flag
positions. The single `pwr_warmup` flag stays where it was, so a map or DLL
without the spots still works.

    python levels/warfare/pwr/plan_warmup_spots.py --scene <dir with collision_scene.json/.bin> [--write]

The scene is the input of `mjolnir level collision` (halo world units), for
example a map rebuild's `physics/` folder.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
LAYOUT = HERE / "layout.json"
GEOMETRY = HERE / "terrain/final-v5/terrain.geometry.json"
POLICY = HERE / "runtime-layout-policy.json"
METRES_PER_WU = 3.048

SITE = "citadel_plateau"   # the base that belongs to neither team
COUNT = 16                 # one per player: the native side's WARFARE_PLAYERS
SPACING = 8.0              # lattice step (m); spots are at least this far apart
REACH = 4                  # lattice steps searched each way from the court
CLEARANCE_M = 3.0          # nothing in the height band this close (m)
STEP_M = 0.3               # band starts this far above the floor: a curb is not a wall
HEADROOM_M = 2.4           # band top: a standing biped and some
FLOOR_TOLERANCE_M = 0.05   # the spot's floor against the court's
SAMPLE_M = 0.125           # surface sampling for the clearance test


def scene_triangles(scene_dir: Path, low, high):
    """The collision scene's triangles whose xy bounds overlap the box, in metres.

    By bounds, not by vertex: a paved court is a few large triangles whose
    corners all lie far outside a small box."""
    doc = json.loads((scene_dir / "collision_scene.json").read_text(encoding="utf-8"))
    if doc.get("coordinate_space") != "halo_wu":
        raise ValueError("collision scene must be in halo world units")
    raw = (scene_dir / doc["bin"]).read_bytes()
    lay, at = {}, 0
    for key in doc["array_order"]:
        count = int(np.frombuffer(raw, "<u4", 1, at)[0])
        size = doc["element_sizes"][key]
        lay[key] = (at + 4, count, size)
        at += 4 + count * size
    if at != len(raw):
        raise ValueError("collision_scene.bin does not match its manifest")
    vo, vc, _ = lay["vertices"]
    verts = np.frombuffer(raw, "<f4", vc * 4, vo).reshape(vc, 4)[:, :3].astype(np.float64) * METRES_PER_WU
    eo, ec, _ = lay["edges"]
    edges = np.frombuffer(raw, "<i4", ec * 6, eo).reshape(ec, 6)
    so, sc, _ = lay["surfaces"]
    first = np.frombuffer(raw, np.dtype([("plane", "<i4"), ("edge", "<i4"), ("rest", "<u4")]), sc, so)["edge"]
    # Each surface's xy bounds: both ends of every edge belong to both its sides.
    lo = np.full((sc, 2), np.inf)
    hi = np.full((sc, 2), -np.inf)
    for side in (4, 5):
        owner = edges[:, side]
        keep = owner >= 0
        for end in (0, 1):
            xy = verts[edges[keep, end], :2]
            np.minimum.at(lo, owner[keep], xy)
            np.maximum.at(hi, owner[keep], xy)
    overlap = ((lo[:, 0] <= high[0]) & (hi[:, 0] >= low[0]) & (lo[:, 1] <= high[1]) & (hi[:, 1] >= low[1]))
    surfaces = np.nonzero(overlap)[0]
    tris = []
    for s in surfaces:
        # Walk the surface's edge ring (CE convention: left side forward).
        e, ring = first[s], []
        for _ in range(256):
            start, end, forward, reverse, left, _right = edges[e]
            ring.append(start if left == s else end)
            e = forward if left == s else reverse
            if e == first[s]:
                break
        p = verts[ring]
        tris += [(p[0], p[k], p[k + 1]) for k in range(1, len(p) - 1)]
    return np.array(tris).reshape(-1, 3, 3), hashlib.sha256(raw).hexdigest()


def vertical_hits(tris, x, y):
    """Heights where the vertical line through (x, y) meets a non-vertical triangle."""
    a, b, c = tris[:, 0], tris[:, 1], tris[:, 2]
    normal = np.cross(b - a, c - a)
    length = np.linalg.norm(normal, axis=1)
    flat = np.abs(normal[:, 2]) > 0.05 * np.maximum(length, 1e-12)   # walls cannot be stood on
    v0, v1 = (c - a)[:, :2], (b - a)[:, :2]
    v2 = np.array([x, y]) - a[:, :2]
    d00, d01, d11 = (v0 * v0).sum(1), (v0 * v1).sum(1), (v1 * v1).sum(1)
    d20, d21 = (v2 * v0).sum(1), (v2 * v1).sum(1)
    den = np.where(flat, d00 * d11 - d01 * d01, 1.0)
    u = (d11 * d20 - d01 * d21) / den
    v = (d00 * d21 - d01 * d20) / den
    hit = flat & (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
    return a[hit, 2] + u[hit] * (c - a)[hit, 2] + v[hit] * (b - a)[hit, 2]


def band_points(tris, low_z, high_z):
    """Points sampled over every triangle part inside the height band."""
    out = []
    for a, b, c in tris:
        z = (a[2], b[2], c[2])
        if max(z) < low_z or min(z) > high_z:
            continue
        n = int(math.ceil(max(np.linalg.norm(b - a), np.linalg.norm(c - a), np.linalg.norm(c - b)) / SAMPLE_M)) + 1
        i, j = np.meshgrid(np.arange(n + 1), np.arange(n + 1))
        keep = i + j <= n
        p = a + (i[keep] / n)[:, None] * (b - a) + (j[keep] / n)[:, None] * (c - a)
        out.append(p[(p[:, 2] >= low_z) & (p[:, 2] <= high_z)])
    return np.concatenate(out) if out else np.zeros((0, 3))


def plan(layout, geometry, policy, scene_dir):
    site = next((s for s in geometry["sites"] if s["id"] == SITE), None)
    if site is None:
        raise ValueError(f"finalized geometry has no site {SITE}")
    apron = policy["home_apron_offset_m"]
    court = [site["position_m"][0] + apron[0], site["position_m"][1] + apron[1]]
    extent = REACH * SPACING + CLEARANCE_M + 1
    tris, scene_sha = scene_triangles(scene_dir, [court[0] - extent, court[1] - extent],
                                      [court[0] + extent, court[1] + extent])
    terrace = float(site["terrace_z_m"])
    below = vertical_hits(tris, *court)
    below = below[below <= terrace + 3.0]
    if not below.size:
        raise ValueError(f"no floor under {SITE}'s court {court}")
    floor = float(below.max())
    blocked = band_points(tris, floor + STEP_M, floor + HEADROOM_M)
    play = layout["play_area_m"]
    taken = [layout["warmup_m"], *layout["homes_m"].values(), *layout["captures_m"]]
    # Half steps both ways: the court point is the middle of a square, not a spot.
    offsets = [((i + 0.5) * SPACING, (j + 0.5) * SPACING) for i in range(-REACH, REACH) for j in range(-REACH, REACH)]
    # Nearest first; a tie goes to the side away from the building (the apron
    # points out of the base), then west to east.
    out = math.hypot(*apron)
    offsets.sort(key=lambda o: (round(math.hypot(*o), 6), -(o[0] * apron[0] + o[1] * apron[1]) / out, o[0]))
    spots, clear, rejected = [], [], []
    for dx, dy in offsets:
        x, y = court[0] + dx, court[1] + dy
        hits = vertical_hits(tris, x, y)
        hits = hits[hits <= floor + 1.0]
        here = float(hits.max()) if hits.size else math.nan
        overhead = vertical_hits(tris, x, y)
        overhead = overhead[(overhead > here + 0.05) & (overhead <= here + HEADROOM_M)] if hits.size else overhead
        near = blocked[np.hypot(blocked[:, 0] - x, blocked[:, 1] - y) < CLEARANCE_M] if len(blocked) else blocked
        reason = None
        if not hits.size or abs(here - floor) > FLOOR_TOLERANCE_M:
            reason = "not the court floor"
        elif overhead.size:
            reason = "no headroom"
        elif len(near):
            reason = f"blocked {float(np.hypot(near[:, 0] - x, near[:, 1] - y).min()):.2f} m away"
        elif not all(play["min"][k] < (x, y, here)[k] < play["max"][k] for k in range(3)):
            reason = "outside the play area"
        elif any(math.dist((x, y), p[:2]) < SPACING for p in taken):
            reason = "on another gameplay marker"
        if reason:
            rejected.append({"pos": [x, y], "why": reason})
            continue
        spots.append([round(x, 4), round(y, 4), round(here, 4)])
        # The nearest thing in the band, for the report; past the searched
        # box (at least `extent` from the court) it reads as None.
        clear.append(round(float(np.hypot(blocked[:, 0] - x, blocked[:, 1] - y).min()), 2) if len(blocked) else None)
        if len(spots) == COUNT:
            break
    if len(spots) < COUNT:
        raise ValueError(f"only {len(spots)} of {COUNT} warmup spots fit on {SITE}'s court")
    report = {"site": SITE, "court_m": court, "court_floor_m": round(floor, 4), "spacing_m": SPACING,
              "clearance_m": CLEARANCE_M, "scene_sha256": scene_sha, "triangles": len(tris),
              "rejected_nearer": len(rejected), "nearest_obstruction_m": clear}
    return spots, report, rejected


def write_layout(spots):
    layout = json.loads(LAYOUT.read_text(encoding="utf-8-sig"))
    out = {}
    for key, value in layout.items():
        if key != "warmup_spots_m":
            out[key] = value
        if key == "warmup_m":
            out["warmup_spots_m"] = spots
    newline = "\r\n" if b"\r\n" in LAYOUT.read_bytes() else "\n"
    LAYOUT.write_text(json.dumps(out, indent=2) + "\n", encoding="utf-8", newline=newline)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--scene", type=Path, required=True, help="folder with collision_scene.json/.bin")
    parser.add_argument("--write", action="store_true", help="store the spots in layout.json")
    args = parser.parse_args()
    layout = json.loads(LAYOUT.read_text(encoding="utf-8-sig"))
    geometry = json.loads(GEOMETRY.read_text(encoding="utf-8-sig"))
    policy = json.loads(POLICY.read_text(encoding="utf-8-sig"))
    spots, report, rejected = plan(layout, geometry, policy, args.scene)
    print(json.dumps(report))
    for k, p in enumerate(spots, 1):
        print(f"pwr_warmup_{k}: {p}")
    for r in rejected:
        print("rejected", json.dumps(r))
    if args.write:
        write_layout(spots)
        print("wrote", LAYOUT)


if __name__ == "__main__":
    main()
