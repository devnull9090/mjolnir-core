"""Keep a rider on the same solid across the stages of a looping lift.

The source moves several plates one step per cycle. The destination binds
each plate to a separate machine, so wrapping a step carries the rider
backwards. Follow each plate around the same circuit instead. Only use the
return route if the map collision tree proves it is outside playable space.
"""
from dataclasses import dataclass
from itertools import repeat
import json
from pathlib import Path

import numpy as np


EPS = 1e-5


@dataclass
class LiftCycle:
    nodes: list
    centers: np.ndarray
    tracks: np.ndarray

    def root(self, node):
        i = self.nodes.index(node)
        path = np.roll(self.tracks, -i, axis=0).reshape(-1, 3)
        return [((0., 0., 0., 1.), (p - self.centers[i]).tolist()) for p in path]

    def cues(self, cues):
        """Rebind each marker to the plate playing its role on this step."""
        count = len(self.nodes)
        for step in range(count):
            for cue in cues:
                item = dict(cue, phase=(step + cue["phase"]) / count)
                if cue.get("node") in self.nodes:
                    old = self.nodes.index(cue["node"])
                    new = (old - step) % count
                    item["node"] = self.nodes[new]
                    # Only the socket follows the new plate. Without a
                    # machine the sound still belongs at the same landing.
                    if new != old:
                        item["attachment_delta"] = self.centers[new] - self.centers[old]
                yield item


def _chain(paths, span):
    """Order the four roles by matching the ends of the support tracks."""
    links = [(i, j) for i, a in enumerate(paths) for j, b in enumerate(paths)
             if i != j and np.linalg.norm(a[-1] - b[0]) < EPS]
    if len(links) != 3 or any(len(set(side)) != 3 for side in zip(*links)):
        return None
    successor = dict(links)
    first, = set(range(4)) - set(successor.values())
    order = [first]
    while order[-1] in successor:
        order.append(successor[order[-1]])
    if len(order) != 4:
        return None

    tracks = paths[order]
    # An inlet, two straight rises, then retraction under the upper floor.
    # All four parts must finish moving before the last four hold frames.
    last = tracks[:, -5]
    if (np.max(np.abs(tracks[:, -4:] - last[:, None])) > EPS
            or np.any(np.linalg.norm(last - tracks[:, -6], axis=1) < EPS)
            or np.max(np.ptp(tracks[1:3, :, :2], axis=1)) > EPS
            or np.any(np.diff(tracks[:3, :, 2]) < -EPS)
            or np.any(last[:3, 2] - tracks[:3, 0, 2] <= span[2])
            or np.ptp(tracks[3, :, 2]) > EPS):
        return None
    departure = last[3] - tracks[3, 0]
    axis = np.argmax(np.abs(departure[:2]))
    sign = np.sign(departure[axis])
    if (abs(departure[axis]) <= span[axis]
            or np.ptp(tracks[3, :, 1 - axis]) > EPS
            or np.any(sign * np.diff(tracks[3, :, axis]) < -EPS)):
        return None

    # Continue a plate width plus its thickness into the wall. Spend the
    # remaining keys descending behind it and returning below the inlet.
    tracks[:3, -4:] = tracks[1:, 0, None]
    inlet, end = tracks[0, 0], last[3]
    wall = end.copy()
    wall[axis] = round(end[axis] + sign * (span[axis] + span[2]), 3)
    middle = wall.copy()
    middle[2] = (end[2] + inlet[2]) / 2
    bottom = inlet.copy()
    bottom[axis] = wall[axis]
    tracks[3, -4:] = [wall, middle, bottom, inlet]
    return order, tracks


def _solid(nodes, planes, lo, hi, budget, depth=0):
    """Prove the entire box lies on solid (-1) branches of the room BSP.

    Visit both children when a plane cuts the box. At an ambiguous leaf,
    splitting the box bounds the overestimate from earlier cutting planes.
    A small unresolved box rejects the proposed route.
    """
    center, half = (lo + hi) / 2, (hi - lo) / 2
    stack = [0]
    while stack:
        index = stack.pop()
        if index == -1:
            continue
        if not next(budget, False) or index >= len(nodes):
            return False
        if index < 0:
            if depth >= 18:
                return False
            axis = np.argmax(half)
            left, right = hi.copy(), lo.copy()
            left[axis] = right[axis] = center[axis]
            return (_solid(nodes, planes, lo, left, budget, depth + 1)
                    and _solid(nodes, planes, right, hi, budget, depth + 1))
        plane, back, front = nodes[index]
        if (plane & 0x7fffffff) >= len(planes):
            return False
        p = planes[plane & 0x7fffffff]
        if not np.isfinite(p).all() or not p[:3].any():
            return False
        distance = p[:3] @ center - p[3]
        if plane < 0:
            distance = -distance
        radius = abs(p[:3]) @ half
        if distance >= -radius:
            stack.append(front)
        if distance <= radius:
            stack.append(back)
    return True


def _concealed(room, shift, tracks, span, budget):
    """Require solid walls around the descent and floors over both slots."""
    nodes = np.frombuffer(room["arrays"][0][1], dtype="<i4").reshape(-1, 3)
    planes = np.frombuffer(room["arrays"][1][1], dtype="<f4").reshape(-1, 4)
    if not len(nodes) or not len(planes) or np.shape(shift) != (3,) or not np.isfinite(shift).all():
        return False
    end, wall, middle, bottom, inlet = tracks[-1, -5:] + shift
    half = span / 2
    down = np.array([0., 0., half[2]])
    for a, b in ((wall, middle), (middle, bottom)):
        if not _solid(nodes, planes, np.minimum(a, b) - down - half, np.maximum(a, b) - down + half, budget):
            return False
    # A floor must span the full horizontal sweep above a return slot.
    # Allow a narrow seam along the outside edge of the plate.
    edge = np.array([half[0] - .001, half[1] - .001, 0.])
    for a, b in ((end, wall), (bottom, inlet)):
        lo, hi = np.minimum(a, b) - edge, np.maximum(a, b) + edge
        # A covered bridge with an open underside is not a return slot.
        if not _solid(nodes, planes, lo - down * 2.25, hi - down * 2.25, budget):
            return False
        if not any(_solid(nodes, planes, lo + down * f, hi + down * f, budget) for f in (.25, .5, 1., 1.5)):
            return False
    return True


def lift_cycle(folder, entry, parts, frames, rests, scenario):
    """Recognize only interchangeable, translating Halo 2 gear platforms."""
    door = entry["h2_door"]
    # The packed animation's frame count is a signed 16-bit field.
    if (len(parts) != 4 or len(frames) < 6 or len(frames) * 4 > 32767 or not all(bsp for _, bsp in parts)
            or door.get("anchor") != "rest" or not np.isfinite(door["seconds"]) or door["seconds"] <= 0):
        return None
    folder = Path(folder)
    if not (folder / "manifest.json").is_file():
        return None
    manifest = json.loads((folder / "manifest.json").read_bytes())
    rooms = manifest.get("bsps", [])
    if manifest.get("game") != "halo2" or len(rooms) != 1 or not rooms[0].get("collision"):
        return None
    names, paths = [], []
    shape = None
    for n, filename in parts:
        track = np.array([frame[n] for frame in frames])
        if (not np.allclose(track[:, :3, :3], np.eye(3), atol=1e-6, rtol=0)
                or not np.allclose(track[0], rests[n], atol=EPS, rtol=0)):
            return None
        bsp = scenario.read_bsp(folder / filename)
        triangles = np.array(scenario.triangles(bsp))
        if not len(triangles) or not np.isfinite(triangles).all():
            return None
        low, high = triangles.min(axis=(0, 1)), triangles.max(axis=(0, 1))
        top = (low + high) / 2
        top[2] = high[2]
        # Compare complete faces and their material/flags, relative to each
        # plate's top. The model pivots need not be at the same corner.
        surfaces = bsp["arrays"][5][1]
        signature = ((triangles - top).round(5), np.frombuffer(surfaces, dtype="u1").reshape(-1, 12)[:, 8:])
        if shape is None:
            shape, span = signature, (high - low).round(5)
            if span[2] <= 0 or min(span[:2]) <= max(.002, span[2]):
                return None
        elif not all(np.array_equal(a, b) for a, b in zip(shape, signature)):
            return None
        names.append(door["nodes"][n]["name"])
        paths.append(track[:, :3, 3] + top)
    if len(set(names)) != 4 or not np.isfinite(paths).all():
        return None
    chain = _chain(np.array(paths), span)
    if chain is None:
        return None
    order, tracks = chain
    # The converter reuses one set of motion tags for every placement.
    # All must have the same clearance. The room test uses world axes.
    placements = json.loads((folder / "placement.json").read_bytes())["entries"]
    copies = [e for e in placements if e.get("asset") == entry["asset"]]
    room = scenario.read_bsp(folder / rooms[0]["collision"])
    if not copies:
        return None
    # Share a bounded traversal across subdivisions and placements, including
    # staging with a broken plane index or a cycle in the room's child links.
    budget = repeat(True, 32768)
    for copy in copies:
        dev = copy.get("h2_device") or {}
        if (any(copy.get("rot") or ()) or dev.get("power_group", -1) >= 0 or dev.get("position_group", -1) >= 0
                or not _concealed(room, copy["pos"], tracks, span, budget)):
            return None
    return LiftCycle([names[i] for i in order], tracks[:, 0], tracks)
