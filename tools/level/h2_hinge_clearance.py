"""Keep an upright panel free of a tightly fitting static ledge at its pivot."""

from copy import deepcopy
from pathlib import Path

import numpy as np

from merge_ce_collision import ce_rotation, load_collision_arrays


# In world units. A rear gap below 3 cm caused the released hinge to bind
# on a floor edge. A little over 6 cm let both panels swing under load.
CLEARANCE = 0.020
TOLERANCE = 1e-5


def _panel(rig):
    """Return the dynamic box and its hinge axes in body space. Only a
    single, one-way, initially locked hinge attached to a fixed support
    is eligible. Curved hulls and multiple linked bodies stay untouched."""
    if len(rig.get("joints", [])) != 1:
        return None
    joint = rig["joints"][0]
    bodies = {b["node"]: b for b in rig["bodies"]}
    body, support = bodies.get(joint["a"]), bodies.get(joint["b"])
    if (not body or body["motion"] != 2 or body["shape"][0] != 4
            or not support or support["motion"] != 5 or not rig["edges"][joint["edge"]]["rigid"]
            or any(b["motion"] != 5 for b in bodies.values() if b is not body)
            or sum(b["shape"] == body["shape"] for b in bodies.values()) != 1):
        return None
    if joint["min"] == 0 and joint["max"] >= 90:
        sign = -1
    elif joint["max"] == 0 and joint["min"] <= -90:
        sign = 1
    else:
        return None
    shape = rig["polyhedra"][body["shape"][1]]
    if shape["vertices"] != 8 or len(shape["planes"]) != 6 or shape["radius"] != 0:
        return None
    raw = np.asarray(shape["vectors"]).transpose(0, 2, 1).reshape(-1, 3)[:8]
    origin = np.asarray(joint["frame_a"]["position"])
    axis = np.rint(joint["frame_a"]["up"])
    if not np.allclose(axis, joint["frame_a"]["up"], atol=TOLERANCE):
        return None
    span = np.eye(3)[np.argmax(shape["half"])]
    if span @ (np.asarray(shape["center"]) - origin) < 0:
        span = -span
    if axis @ span or axis @ axis != 1:
        return None
    # Local X opens into the gap, Y is the axle and Z runs along the panel.
    axes = np.column_stack([sign * np.cross(axis, span), axis, span])
    points = (raw - origin) @ axes
    lo, hi = points.min(0), points.max(0)
    corners = np.where(points < (lo + hi) / 2, lo, hi)
    if (not np.allclose(points, corners, atol=TOLERANCE) or len(np.unique(corners, axis=0)) != 8
            or abs(hi[0]) > TOLERANCE or abs(lo[2]) > TOLERANCE
            or not CLEARANCE < -lo[0] < hi[1] - lo[1] < hi[2]):
        return None
    return shape, origin, axes, points


def contact_bevel(staging, rig, entries):
    """Measure any BSP lip behind the bottom edge across all placements.
    A shared tag must clear the closest such edge. The source rig remains
    intact in the plan so the remaster can compare it to fresh staging."""
    from h2_jointed import frames
    panel = _panel(rig)
    if panel is None:
        return None
    _, origin, axes, points = panel
    lo, hi = points.min(0), points.max(0)
    rot, pos = frames(rig["nodes"])[rig["joints"][0]["a"]]
    reach = 0
    for path in Path(staging, "bsp").glob("collision_*.json"):
        _, _, data = load_collision_arrays(staging, path)
        if not data["edges"]:
            continue
        vertices = np.asarray(data["vertices"])[:, :3]
        edges = np.asarray(data["edges"])[:, :2]
        for e in entries:
            placement = np.asarray(ce_rotation(*e["rot"]))
            basis = placement @ rot @ axes
            if basis[2, 2] < 0.9999:
                continue
            pivot = placement @ (rot @ origin + pos) + e["pos"]
            local = ((vertices - pivot) @ basis)[edges]
            a, b = local.min(1), local.max(1)
            gap = lo[0] - b[:, 0]
            near = ((a[:, 1] <= lo[1]) & (b[:, 1] >= hi[1]) & (b[:, 2] > 0)
                    & (b[:, 2] < -lo[0]) & (gap > 0) & (gap < CLEARANCE)
                    & (b[:, 0] - a[:, 0] < TOLERANCE) & (b[:, 2] - a[:, 2] < TOLERANCE))
            for index in np.flatnonzero(near):
                # Ignore seams through a flat floor. An exposed edge has a
                # walkable plane and a face pointing into the gap.
                faces = data["edges"][index][4:6]
                if min(faces) < 0:
                    continue
                indices = [data["surfaces"][face][0] for face in faces]
                normals = [np.asarray(data["planes"][n & 0x7fffffff][:3]) * (-1 if n < 0 else 1)
                           for n in indices]
                local_normals = np.asarray(normals) @ basis
                if local_normals[:, 0].max() < 0.99 or local_normals[:, 2].max() < 0.99:
                    continue
                # A shallow 1:3 bevel. In the XZ cross section the plane
                # X + Z/3 = minX + reach must clear the lip by CLEARANCE.
                need = CLEARANCE * np.hypot(1, 1 / 3) + b[index, 2] / 3 - gap[index]
                reach = max(reach, float(need))
    if not reach:
        return None
    # Round outwards to the next 0.002 world units (about 6 mm).
    cut = np.ceil(np.array([reach, 3 * reach]) * 500) / 500
    if cut[0] >= -lo[0] / 2 or cut[1] >= hi[2] / 20:
        return None
    return cut.tolist()


def beveled_rig(rig, cut):
    """Clip only the physical corner. Keep mass, inertia, bounds, marker,
    projectile targets and render geometry at their authored values."""
    result = deepcopy(rig)
    panel = _panel(result)
    if panel is None:
        raise ValueError("incompatible panel clearance plan")
    shape, origin, axes, points = panel
    a, b = cut
    lo, hi = points.min(0), points.max(0)
    if not (0 < a < -lo[0] / 2 and 0 < b < hi[2] / 20):
        raise ValueError("unsafe panel clearance dimensions")
    corner = (points[:, 0] < lo[0] + TOLERANCE) & (points[:, 2] < lo[2] + TOLERANCE)
    rim = points[corner].copy()
    rim[:, 0] = lo[0] + a
    points[corner, 2] = lo[2] + b
    # The packed vertex arrays are four-wide. Duplicate the last pair
    # for padding outside the ten counted vertices.
    vertices = np.vstack([points, rim, rim]) @ axes.T + origin
    normal = axes @ np.array([-b, 0, -a]) / np.hypot(a, b)
    shape["planes"].append([*normal, -float(normal @ vertices[8])])
    shape["vertices"] = 10
    shape["vectors"] = vertices.reshape(-1, 4, 3).transpose(0, 2, 1).tolist()
    shape["volume"] -= a * b * (hi[1] - lo[1]) / 2
    return result
