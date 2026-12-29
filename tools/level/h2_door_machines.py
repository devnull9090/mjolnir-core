"""The simulation's own machines for a Halo 2 machine that moves in parts (a
door, a platform or a gear of several parts: Zanzibar's house gate,
Containment's base gates, Triplicate's garage gates and train), so its
collision moves with it, every player in the match sees it move, and Unreal
moves its meshes with no script.

The Blam simulation does all collision and networking. Each of the machine's
collision BSPs (crate::h2::door; the staged `h2_door.collision` BSPs, one a
node) becomes a device machine with tags of its own: animation, collision,
physics, model and machine, written into the layout of B40's elevator family,
whose Unreal class draws it. A moving node with just a convex physics
shape keeps it, even without a collision BSP. A node with neither still
gets a machine to carry its mesh. The machine's
root follows its node exactly, turning and sliding as the node does at every
frame of Halo 2's motion (`h2_machines.pose_resource`), so a ramp that swings
about its hinge and a bar that rides a sliding lock are one machine each.
Nodes that never move but have collision get one too, so a door's frame
collides. The machine tag's behaviour is Halo 2's (`machine_sets`): a door
opens by itself within its activation radius, a gear runs round by itself, a
platform goes where its device group sends it. A control of the same
position group (Zanzibar's keypad) becomes B40's switch panel; the machines
and the control share one device group, so a player pressing the control
moves the machine in the simulation, for every player.

A machine's tags are built once a Halo 2 tag, however often it is placed.
Each placement's machines stand on a small grid about its origin, `SPACING`
wu apart (`spot`), every machine of the map on a cell of its own: close
enough that a door's parts measure its activation radius from nearly one
point, apart enough that the level loader (doors.lua) tells them apart by
where they stand. It attaches each node's meshes to its machine once, and
Unreal carries the meshes from then on.

The game hides a machine's actor while the player cannot see it (`bHidden`;
FlyCam is not the player's view) and poses it again, at its present
position, as soon as the player can: a part that seems stuck in a FlyCam
shot is that, not a fault (docs/h2_map_conversion.md).
"""
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile

import numpy as np

from ce_machines import CONTROL_DONOR
from h2_lift_cycle import lift_cycle

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "ce_scripts"))
import ce_scenario  # noqa: E402
from h2_machines import (DONOR, DONOR_CLASS, matrix_quat, mesh_list_edits, physics_args, pose_resource,  # noqa: E402
                         slabs, write_actor_container)

# wu between a placement's machines (15 cm), on a grid about its origin.
SPACING = 0.05
WU_CM = 304.8


# Cells a grid row and column: 64 cells a layer, within 0.18 wu (53 cm) of
# the origin; a 65th machine starts a layer SPACING higher.
GRID = 8


def spot(i):
    """The origin of a map's machine number i in its placement's space: a
    cell of a grid about the origin, `SPACING` apart. Numbered across every
    machine tag of the map, so two Halo 2 tags placed at one point (a train
    and its deathball, 3 cm apart on Triplicate) never put machines on one
    spot: they had, and the loader bound one actor twice and left the
    other's elevator mesh riding the train's nose (2026-11-15)."""
    layer, cell = divmod(i, GRID * GRID)
    row, col = divmod(cell, GRID)
    return np.array([(col - (GRID - 1) / 2) * SPACING, (row - (GRID - 1) / 2) * SPACING, layer * SPACING])
# Halo 2 machine type (mach 0x11C).
DOOR, PLATFORM, GEAR = 0, 1, 2


def quat_matrix(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def node_matrices(door, frame):
    """Object-space (CE world units) 4x4 matrices of every node at a frame: a
    sliding key is an offset added to the default translation, a node not
    sliding keeps its default (crate::h2::door)."""
    out = []
    for i, nd in enumerate(door["nodes"]):
        tr, rq = door["poses"][frame][i]
        d0 = np.array(nd["t"], dtype=float)
        tl = d0 if np.allclose(tr, nd["t"]) else d0 + np.array(tr, dtype=float)
        m = np.eye(4)
        m[:3, :3] = quat_matrix(rq)
        m[:3, 3] = tl
        out.append(m if nd["parent"] < 0 else out[nd["parent"]] @ m)
    return out


def machine_sets(kind, seconds, *, circuit=False):
    """--set arguments that give a machine tag Halo 2's behaviour (`kind`:
    the staged `h2_door.machine`): a door opens by itself when a unit comes
    within its automatic activation radius and closes after its open time; a
    gear runs its position round by itself; a platform goes where its device
    group sends it (the donor's own type)."""
    # A multi-step gear has a much smaller compiled rate. Keep the precision
    # of the original per-step duration over the full circuit.
    digits = 9 if circuit else 6
    sets = ["--set", f"device.position transition time={1.0 / max(seconds, 0.1):.{digits}f}"]
    if kind.get("type") == GEAR:
        sets += ["--set", "type=gear"]
    elif kind.get("type") == DOOR:
        sets += ["--set", "type=0", "--set", f"door open time={float(kind.get('door_open_time') or 0.0):.3f}",
                 "--set", f"device.automatic activation radius={float(kind.get('automatic_radius') or 0.0):.3f}"]
        # The source and destination both store compiled rates. Copy the
        # acceleration directly, even though the field is named "time".
        # Older staging and other games leave the donor fields alone.
        for key, field in (("position_acceleration", "position acceleration time"),
                           ("depowered_speed", "depowered position transition time"),
                           ("depowered_acceleration", "depowered position acceleration time"),
                           ("delay_seconds", "delay time")):
            value = kind.get(key)
            if value is not None and np.isfinite(value) and value >= 0:
                sets += ["--set", f"device.{field}={value}"]
    return sets


def placement_flags(entry):
    """The placement's own device and machine flags, as Halo 2 placed it
    (the staged `h2_device`), for every machine built from it. The
    simulation's bits are Halo 2's: device 1 initially open, 2 initially
    off, 8 position reversed; machine 1 does not operate automatically,
    0x20 does not close automatically. A door with no activation radius
    opens for any unit within its bounding radius unless bit 1 says
    otherwise: Containment's base gates, which only their switches move,
    stood open (2026-11-16)."""
    dev = entry.get("h2_device") or {}
    out = {}
    if dev.get("device_flags") is not None:
        out["device data.flags"] = hex(int(dev["device_flags"]))
    if dev.get("machine_flags") is not None:
        out["machine data.flags"] = hex(int(dev["machine_flags"]))
    return out


def control_sets(control):
    """--set arguments that make a control tag do what Halo 2's does (the
    staged `h2_device.control`): type 0 toggles its group, 1 only turns it
    on, 2 only off, 3 sets it to the call value; the simulation's `type` has
    the same four in the same order. Containment's gate switches are type 1:
    a press with the gate open does nothing, and the gate shuts by itself.
    None for a staging without it (Halo 3's): the donor's, a toggle."""
    kind = (control.get("h2_device") or {}).get("control")
    if not kind:
        return []
    return ["--set", f"type={int(kind['type'])}", "--set", f"triggers when={int(kind['trigger'])}",
            "--set", f"call value={float(kind['call_value']):g}"]


def group_name(device, key, code, cache):
    """The simulation's device group for a device's `key` group (position or
    power), by its number in the scenario: Halo 2's own name where the staging gives
    it (Zanzibar's `gate`), which gen_ce_level.py also knows it by, so the
    level has the group once and a script naming it moves these machines.
    Without a name (Halo 3's staging), or with one another group of the map
    took, `<code>_group<n>`."""
    number = device.get(f"{key}_group", -1)
    names = cache.setdefault("group_names", {})
    if number not in names:
        name = str(device.get(f"{key}_group_name") or "").strip()[:31]
        names[number] = name if name and name not in names.values() else f"{code.lower()}_group{number}"
    return names[number]


def rest_matrices(door):
    """Object-space matrices of every node at the render model's rest pose,
    where the scene's part meshes are drawn (merge_ce_scene.py --doors)."""
    out = []
    for nd in door["nodes"]:
        m = np.eye(4)
        m[:3, :3] = quat_matrix(nd["r"])
        m[:3, 3] = nd["t"]
        out.append(m if nd["parent"] < 0 else out[nd["parent"]] @ m)
    return out


def moving_parts(door, frames, rest):
    """(node, collision BSP or None) for each machine to build: one a
    collision BSP, and one a node that moves (or stands away from `rest`,
    the pose it moves from) without collision."""
    parts = [(c["node"], c["bsp"]) for c in door.get("collision") or []]
    with_collision = {n for n, _ in parts}
    parts += [(n, None) for n in range(len(door["nodes"])) if n not in with_collision
              and any(not np.allclose(f[n], rest[n], atol=1e-4) for f in frames)]
    return parts


def root_frames(frames, n, origin, rest):
    """The root's (quaternion, translation) at every frame for node n of a
    machine standing at `origin` (object space): it moves machine-local
    points as the node moves the object's (node_f rest^-1, `rest` the
    node's rest pose matrix), shifted to the machine's origin."""
    shift = np.eye(4)
    shift[:3, 3] = origin
    shift_i = np.linalg.inv(shift)
    rest_i = np.linalg.inv(rest)
    out = []
    for f in frames:
        m = shift_i @ f[n] @ rest_i @ shift
        out.append((matrix_quat(m[:3, :3]), m[:3, 3].tolist()))
    return out


def physics_for_parts(door, parts):
    """A physics-only solid belongs on its existing moving part."""
    if door.get("collision"):
        return None
    physics = door.get("physics_shape")
    if physics and (physics["node"], None) not in parts:
        raise ValueError("machine physics has no moving node")
    if physics and physics["name"] != door["nodes"][physics["node"]]["name"]:
        raise ValueError("machine physics node name mismatch")
    return physics


def convex_collision(shape):
    """Build a closed node-local collision BSP from the source solid.

    The front of each outward plane is empty. The back goes on to the
    next plane, ending inside the solid. Each empty leaf refers to one
    face. Build both directions of each edge from the same two vertices.
    """
    from merge_ce_collision import FORMATS

    points = np.asarray(shape["vectors"]).transpose(0, 2, 1).reshape(-1, 3)[:shape["vertices"]]
    planes = np.asarray(shape["planes"])
    count = len(planes)
    # Bound the depth of the plane chain. A closed convex polyhedron of F
    # faces can have at most 2F - 4 vertices.
    if not 4 <= count <= 512 or len(points) > 2 * count - 4:
        raise ValueError("unsupported machine collision hull")
    nodes, leaves, refs, surfaces, edges = [], [], [], [], []
    starts = [None] * len(points)
    directed = {}

    def leaf(index):
        return -(1 << 31) + index

    for i, plane in enumerate(planes):
        normal = plane[:3]
        distance = points @ normal + plane[3]
        face = np.flatnonzero(np.abs(distance) < 1e-4)
        if not 3 <= len(face) <= 64 or np.max(distance) > 1e-4:
            raise ValueError("invalid machine collision plane")
        # Order each plane's vertices counterclockwise about the centroid.
        local = points[face] - np.mean(points[face], axis=0)
        angles = np.arctan2(local @ np.cross(normal, local[0]), local @ local[0])
        ring = face[np.argsort(angles)].tolist()
        xyz = points[ring]
        sides = np.roll(xyz, -1, axis=0) - xyz
        if not np.all(np.cross(sides, np.roll(sides, -1, axis=0)) @ normal > 0):
            raise ValueError("invalid machine collision face")
        loop = []
        for a, b in zip(ring, ring[1:] + ring[:1]):
            if (a, b) in directed:
                raise ValueError("duplicate machine collision edge")
            if (b, a) in directed:
                edge = directed[b, a]
                edges[edge][5] = i
            else:
                edge = len(edges)
                edges.append([a, b, -1, -1, i, -1])
            directed[a, b] = edge
            starts[a] = edge
            loop.append(edge)
        for current, following in zip(loop, loop[1:] + loop[:1]):
            edge = edges[current]
            edge[2 if edge[4] == i else 3] = following
        surfaces.append((i, loop[0], 0, -1, 0))
        # Order leaves from the innermost plane out.
        outside = count - 1 - i
        nodes.append((i, i + 1 if i + 1 < count else -1, leaf(outside)))
        leaves.append((0, 1, i))
        refs.append((outside, leaf(outside)))

    if None in starts or any(-1 in edge for edge in edges) or len(points) - len(edges) + count != 2:
        raise ValueError("machine collision hull is not closed")
    vertices = [(*point, start) for point, start in zip(points, starts)]
    # Havok uses n.p + d = 0. A BSP plane stores n.p = distance.
    rows = (nodes, [(*row[:3], -row[3]) for row in planes], leaves, refs, [], surfaces, edges, vertices)
    return {"arrays": [(len(seq), b"".join(struct.pack(FORMATS[name], *row) for row in seq))
                       for (name, _), seq in zip(ce_scenario.BSP_ARRAYS, rows)]}


def machine_convex(physics, rest, platform_t):
    """Carry a physics-only machine's solid in the animated root's frame.

    The source vertices and planes are node-local. Transform the vertices
    and the plane equations together, including the grid-cell offset.
    Both donor bodies use the same solid as in the BSP-backed case.
    """
    from h2_joint_tags import shape_edits

    shape = dict(physics["shape"], material=0)
    rotation = rest[:3, :3]
    offset = np.asarray(platform_t)
    groups = np.asarray(shape["vectors"])
    planes = np.asarray(shape["planes"])
    count = shape["vertices"]
    if (not 4 <= count <= 2 * len(planes) - 4 or groups.shape != ((count + 3) // 4, 3, 4)
            or not 4 <= len(planes) <= 512 or planes.shape != (len(planes), 4)
            or not np.isfinite(groups).all() or not np.isfinite(planes).all()
            or not np.allclose(np.linalg.norm(planes[:, :3], axis=1), 1, atol=1e-4)
            or not np.isfinite(shape["radius"]) or shape["radius"] < 0):
        raise ValueError("invalid machine convex shape")
    groups = rotation @ groups + offset[:, None]
    vertices = groups.transpose(0, 2, 1).reshape(-1, 3)[:count]
    normals = planes[:, :3] @ rotation.T
    distances = planes[:, 3] - normals @ offset
    if any(np.max(vertices @ normal + d) > 1e-4 for normal, d in zip(normals, distances)):
        raise ValueError("machine vertex outside convex shape")
    shape.update(vectors=groups.tolist(), planes=np.column_stack((normals, distances)).tolist(),
                 center=((vertices.max(axis=0) + vertices.min(axis=0)) / 2).tolist(),
                 half=(np.ptp(vertices, axis=0) / 2).tolist())
    # Discard the donor platform's unused list and its references to other
    # polyhedra. Its original material 1 is a lift phantom, so use slot 0.
    args = ["--keep", "lists=", "--keep", "list shapes=", "--keep", "mopps="]
    material = physics["game_material"]
    sets = [f"materials[0].name={material}", f"materials[0].global material name={material}"]
    shape_edits({"boxes": [], "polyhedra": [shape], "children": []}, args, sets)
    radius = np.linalg.norm(vertices, axis=1).max() + shape["radius"]
    for i in (0, 1):
        sets += [f"rigid bodies[{i}].shape reference.shape type=polyhedron",
                 f"rigid bodies[{i}].shape reference.shape=#0", f"rigid bodies[{i}].bounding sphere radius={radius:.6f}"]
    return vertices, args, sets


def build_tags(fresh_dir, entry, code, out, mjolnir, prefix, first=0):
    """The machine tags of one Halo 2 machine tag, its machines on grid cells
    from `first` (`spot`). Returns [{tag, node, origin, root, containers}]."""
    door = entry["h2_door"]
    nodes = door["nodes"]
    kind = door.get("machine") or {"type": PLATFORM}
    frames = [node_matrices(door, f) for f in range(len(door["poses"]))]
    leaf = entry["asset"].split("\\")[-1]
    work = tempfile.mkdtemp(prefix="h2door_")

    def run(*args):
        return subprocess.run([mjolnir, *args], check=True, capture_output=True, text=True).stdout

    run("extract", "--out", work, "--group", "model_animation_graph", "--filter", DONOR)
    graph = next(os.path.join(dp, f) for dp, _, fs in os.walk(work) for f in fs
                 if f.endswith(".model_animation_graph"))
    with open(graph, "rb") as stream:
        donor = stream.read()
    built = []
    # Where each part moves from. A door staged with `"anchor": "rest"`
    # (Halo 2's and Halo 3's, whose animations are added to the rest pose:
    # Bunkerworld's tunnel doors are modelled open and close at position 0,
    # Terminal's garage gate starts 0.3 degrees from its rest pose) moves from
    # the rest pose its mesh is drawn in; any other from frame 0.
    rests = rest_matrices(door) if door.get("anchor") == "rest" else frames[0]
    parts = moving_parts(door, frames, rests)
    physics = physics_for_parts(door, parts)
    cycle = lift_cycle(fresh_dir, entry, parts, frames, rests, ce_scenario) if kind.get("type") == GEAR else None
    seconds = door["seconds"] * len(cycle.nodes) if cycle else door["seconds"]
    for k, (n, bsp) in enumerate(parts):
        rest = rests[n]
        origin = spot(first + k)
        root = cycle.root(nodes[n]["name"]) if cycle else root_frames(frames, n, origin, rest)
        platform_q = matrix_quat(rest[:3, :3])
        platform_t = (rest[:3, 3] - origin).tolist()
        base = os.path.join(work, f"g{k}")
        tag = f"objects\\mjolnir\\{code.lower()}\\{leaf}_{nodes[n]['name']}_{k}"

        def name(g, k=k):
            return f"pakchunk986-MJOLNIRMACH-{code}-{prefix}G{k}{g}"

        with open(base + ".jmad", "wb") as stream:
            stream.write(pose_resource(donor, platform_q, platform_t, root))
        run("new-tag", "--group", "model_animation_graph", "--from", DONOR, "--to", tag, "--payload", base + ".jmad",
            "--set", f"definitions.animations[0].shared animation data[0].frame count={len(root)}",
            "--out-dir", out, "--name", name("J"))
        groups, surfaces = "JH", 0
        tris = np.array([platform_t])
        solid = physics and physics["node"] == n
        if bsp:
            with open(os.path.join(fresh_dir, bsp), encoding="utf-8") as stream:
                bsp_json = json.load(stream)
            shutil.copyfile(os.path.join(fresh_dir, os.path.dirname(bsp), os.path.basename(bsp_json["bin"])),
                            base + ".bsp.bin")
            bsp_json["bin"] = os.path.basename(base) + ".bsp.bin"
            with open(base + ".bsp.json", "w", encoding="utf-8") as stream:
                json.dump(bsp_json, stream)
            surfaces = bsp_json["counts"].get("surfaces")
            # Physics boxes lying in the BSP's own faces (a box over its
            # bounds filled a barred gate's gaps and a ramp's whole swing; a
            # grid of boxes made a ramp a stair no one could walk up, #496),
            # in the root's space at rest: under the platform.
            tris = np.array(ce_scenario.triangles(ce_scenario.read_bsp(base + ".bsp.json")), dtype=float).reshape(-1, 3)
            tris = tris @ rest[:3, :3].T + np.array(platform_t)
            pargs = physics_args(slabs(tris.reshape(-1).tolist()))
            edits = [v for f, v in zip(pargs[::2], pargs[1::2]) if f == "--set"]
            args = [x for f, v in zip(pargs[::2], pargs[1::2]) if f == "--resize" for x in (f, v)]
        elif solid:
            # The target needs both references for player contact. Keep
            # the BSP on the platform node and the physics in root space.
            tris, args, edits = machine_convex(physics, rest, platform_t)
            hull = convex_collision(physics["shape"])
            ce_scenario.write_bsp(hull, base)
            surfaces = hull["arrays"][5][0]
        if bsp or solid:
            run("level", "machine-collision", base + ".bsp.json", "--donor", DONOR, "--out", base + ".coll")
            run("new-tag", "--group", "collision_model", "--from", DONOR, "--to", tag, "--payload", base + ".coll",
                "--out-dir", out, "--name", name("C"))
            with open(base + ".sets", "w", encoding="utf-8") as stream:
                stream.write("\n".join(edits))
            run("new-tag", "--group", "physics_model", "--from", DONOR, "--to", tag, *args,
                "--set-file", base + ".sets", "--out-dir", out, "--name", name("P"))
            run("new-tag", "--group", "model", "--from", DONOR, "--to", tag,
                "--set", f"animation=jmad:{tag}", "--set", f"physics_model=phmo:{tag}",
                "--set", f"collision model=coll:{tag}", "--out-dir", out, "--name", name("H"))
            groups = "JCPH"
        else:
            run("new-tag", "--group", "model", "--from", DONOR, "--to", tag,
                "--set", f"animation=jmad:{tag}", "--set", "physics_model=none",
                "--set", "collision model=none", "--out-dir", out, "--name", name("H"))
        # Bounds over the whole motion. The machine tag itself is each
        # placement's (`build`): it names the placement's own actor.
        reach = max(float(np.linalg.norm(quat_matrix(q) @ cn + np.array(t))) for q, t in root for cn in tris)
        m_sets = [*machine_sets(kind, seconds, circuit=bool(cycle)), "--set", f"device.object.model=hlmt:{tag}"]
        built.append({"tag": tag, "node": nodes[n]["name"], "origin": origin.tolist(), "root": root,
                      "containers": [name(g) for g in groups], "m_sets": m_sets, "m_name": name("M"),
                      "reach": max(reach, 1.0), "cycle": cycle})
        turn = 2 * np.degrees(np.arccos(min(1.0, abs(root[-1][0][3]))))
        contact = f"{surfaces or 'no'} collision surfaces"
        print(f"  machine {k}: {nodes[n]['name']} slides {[round(v, 3) for v in root[-1][1]]} wu, turns {turn:.0f} deg, "
              f"{contact}, machine type {kind.get('type')}")
    return built


def _halo_rot_matrix(rot):
    yaw, pitch, roll = (float(rot[0]), float(rot[1]), float(rot[2])) if len(rot) >= 3 else (float(rot[0]), 0.0, 0.0)
    cy, sy = np.cos(yaw), np.sin(yaw)
    cp, sp = np.cos(pitch), np.sin(pitch)
    cr, sr = np.cos(roll), np.sin(roll)
    rz = np.array([[cy, -sy, 0.0], [sy, cy, 0.0], [0.0, 0.0, 1.0]])
    ry = np.array([[cp, 0.0, -sp], [0.0, 1.0, 0.0], [sp, 0.0, cp]])
    rx = np.array([[1.0, 0.0, 0.0], [0.0, cr, -sr], [0.0, sr, cr]])
    return rx @ ry @ rz


def _halo_rot_to_ue_matrix(r_halo):
    s = np.diag([1.0, -1.0, 1.0])
    return s @ r_halo @ s


def _ue_frotator_from_halo(rot):
    r_ue = _halo_rot_to_ue_matrix(_halo_rot_matrix(rot))
    x, y, z = r_ue[:, 0], r_ue[:, 1], r_ue[:, 2]
    pitch = float(np.degrees(np.arcsin(max(-1.0, min(1.0, x[2])))))
    if (1.0 - abs(x[2])) < 1e-5:
        yaw = float(np.degrees(np.arctan2(-y[0], y[1])))
        roll = 0.0
    else:
        yaw = float(np.degrees(np.arctan2(x[1], x[0])))
        roll = float(np.degrees(np.arctan2(-y[2], z[2])))
    return [round(pitch, 3), round(yaw, 3), round(roll, 3)]


def build(fresh_dir, entry, controls, code, out, mjolnir, cache=None, delta=(0.0, 0.0, 0.0)):
    """Machines, control and device group for one placed machine. `cache` (a
    dict shared across a map's placements) keeps each Halo 2 tag's machine
    tags, built once; each placement places them again at its own spot.
    `delta` (wu) moves every position as a conversion moves its map
    (`level collision`'s transform). Returns {"machines": [...], "control":
    ..., "blam": {"objects": [...], "device_groups": [...]}}."""
    cache = {} if cache is None else cache
    tags_of = cache.setdefault("tags", {})
    asset = entry["asset"]
    if asset not in tags_of:
        first = sum(len(t) for t in tags_of.values())
        tags_of[asset] = build_tags(fresh_dir, entry, code, out, mjolnir, f"D{len(tags_of)}" if tags_of else "", first)
    tags = tags_of[asset]
    pos = np.array(entry["pos"], dtype=float) + np.array(delta, dtype=float)
    rot3 = entry.get("rot") or [0.0, 0.0, 0.0]
    yaw = float(rot3[0])
    rz = _halo_rot_matrix(rot3)
    rot_ue = _ue_frotator_from_halo(rot3)
    r_ue_mat = _halo_rot_to_ue_matrix(rz).tolist()

    def ue(v):
        return [round(float(v[0]) * WU_CM, 2), round(-float(v[1]) * WU_CM, 2), round(float(v[2]) * WU_CM, 2)]

    # Halo 2's position group (device 0x36): every machine and control of
    # one number moves together (Containment's gate and its switch share 0),
    # so it is one device group of the simulation's (`group_name`).
    grp = (entry.get("h2_device") or {}).get("position_group", -1)
    # Each placed machine's own machine tag (its shared animation, collision,
    # physics and model under it) names an actor of its own: the elevator
    # Blueprint wearing the placement's part (`write_actors`), so Unreal
    # draws and moves the part, and nothing has to hide B40's elevator.
    placed = cache.setdefault("placed", {})
    pa = placed.get(asset, 0)
    placed[asset] = pa + 1
    machines, objects, groups = [], [], []

    def join(obj, owner):
        """Put a placement in its staging entry's device groups, and each
        group on the map once."""
        dev = owner.get("h2_device") or {}
        for key in ("position", "power"):
            # A power group is carried where the staging names it, which only
            # Halo 2's does: Gemini's high lift takes its power and its
            # position from one group, `lift_power`, which starts at 1.
            if dev.get(f"{key}_group", -1) < 0 or (key == "power" and not dev.get("power_group_name")):
                continue
            name = group_name(dev, key, code, cache)
            obj[f"{key}_group"] = name
            if name in cache.setdefault("groups", set()):
                continue
            cache["groups"].add(name)
            # The scenario's own starting value and flags, as staged (`device_groups`,
            # Halo 3's `h3_device_groups`): Zanzibar's gate and Bunkerworld's base
            # groups change only once, flag bit 0, so they stay open.
            own = (owner.get("h3_device_groups") or owner.get("device_groups") or {}).get(key)
            if own is None and dev.get(f"{key}_group_name"):
                sys.exit(f"{asset}: its {key} group {name!r} has no starting value; this staging is older than "
                         "the reader, so run `mjolnir cache stage` again")
            own = own or {}
            groups.append({"name": name, "initial_value": float(own.get("initial") or 0.0),
                           "flags": int(own.get("flags") or 0)})

    for t in tags:
        at_cm = ue(pos + rz @ np.array(t["origin"]))
        index = cache.setdefault("actors", 0)
        cache["actors"] = index + 1
        actor = f"/Game/MJOLNIR/Maps/{code}/Machines/BP_{code}_Machine{index}"
        m_tag = t["tag"] + (f"_p{pa}" if pa else "")
        m_name = t["m_name"] + (str(pa) if pa else "")
        # One bounding radius for all of a placement's machines, the largest
        # reach: the game culls an object it judges too small at its
        # distance (Zanzibar's gate parts hid between 20 and 45 wu from the
        # player, and a hidden actor draws nothing), and Halo 2 culls the
        # machine as one object, so its parts appear and go together.
        radius = max(x["reach"] for x in tags)
        if t.get("cycle"):
            # Round outwards so the entire return path stays in bounds.
            radius = np.ceil(radius * 1000) / 1000
        subprocess.run([mjolnir, "new-tag", "--group", "device_machine", "--from", DONOR, "--to", m_tag, *t["m_sets"],
                        "--set", f"device.object.bounding radius={radius:.3f}",
                        "--asset-reference", actor, "--out-dir", out, "--name", m_name],
                       check=True, capture_output=True, text=True,
                       env=dict(os.environ, MSYS2_ARG_CONV_EXCL="*"))
        machines.append({"tag": m_tag, "class": actor.rsplit("/", 1)[1] + "_C", "actor": actor, "node": t["node"],
                         "at_cm": at_cm, "yaw_ue": round(-float(np.degrees(yaw)), 4), "rot_ue": rot_ue,
                         "r_ue_mat": r_ue_mat,
                         "travel_cm": ue(rz @ np.array(t["root"][-1][1])),
                         "containers": t["containers"] + [m_name, f"pakchunk987-MJOLNIRACT-{code}"]})
        obj = {"tag": m_tag, "group": "machines", "pos": at_cm, "rot": rot_ue}
        # A device group only where Halo 2 gives the machine one (a position
        # group: a control or a script moves it); a gear, or a door that opens
        # by itself, has none.
        join(obj, entry)
        obj["set"] = placement_flags(entry)
        objects.append(obj)
    # Its controls: each control of the same position group becomes B40's
    # switch panel, placed once however many machines share the group: one
    # tag for each kind of press on the map (`control_sets`), the first
    # `control`, then `control1`. `control` is the first control, for the
    # loader (its press sound, its panel hidden), with every container its
    # group's controls need, for the packs.
    control = None
    for ctl in (c for c in controls if grp >= 0 and (c.get("h2_device") or {}).get("position_group") == grp):
        if not machines:
            break
        sets, made = control_sets(ctl), cache.setdefault("control_tags", {})
        if tuple(sets) not in made:
            n = len(made) or ""
            tag, ck = f"objects\\mjolnir\\{code.lower()}\\control{n}", f"pakchunk986-MJOLNIRMACH-{code}-GK{n}"
            subprocess.run([mjolnir, "new-tag", "--group", "device_control", "--from", CONTROL_DONOR, "--to", tag,
                            "--set", "action string=activate_device", *sets, "--out-dir", out, "--name", ck],
                           check=True, capture_output=True, text=True)
            made[tuple(sets)] = (tag, ck)
        tag, ck = made[tuple(sets)]
        at = [round(c, 1) for c in ue(np.array(ctl["pos"], dtype=float) + np.array(delta, dtype=float))]
        control = control or {"tag": tag, "containers": [], "at_cm": at}
        if ck not in control["containers"]:
            control["containers"].append(ck)
        if tuple(at) not in cache.setdefault("placed_controls", set()):
            cache["placed_controls"].add(tuple(at))
            obj = {"tag": tag, "group": "controls", "pos": at,
                   "rot": _ue_frotator_from_halo(ctl.get("rot") or [0.0, 0.0, 0.0])}
            join(obj, ctl)
            objects.append(obj)
    result = {"machines": machines, "control": control, "blam": {"objects": objects, "device_groups": groups}}
    door = entry.get("h2_door") or {}
    cycle = tags[0].get("cycle") if tags else None
    if cycle:
        result["seconds"] = door["seconds"] * len(cycle.nodes)
    if door.get("cues"):
        cues = cycle.cues(door["cues"]) if cycle else door["cues"]
        result["cues"] = []
        for c in cues:
            marker = ue(pos + rz @ c["offset"])
            cue = {"phase": c["phase"], "sound": c["sound"], "node": c.get("node"), "pos": marker}
            if "attachment_delta" in c:
                shift = (rz @ c["attachment_delta"]) * [WU_CM, -WU_CM, WU_CM]
                cue["attach_pos"] = (marker + shift).round(3).tolist()
            result["cues"].append(cue)
        result["cyclic"] = (door.get("machine") or {}).get("type") == GEAR
    return result


def actor_edits(machine, items):
    """vehicle_actor edits that make the elevator Blueprint wear a placed
    machine's part meshes (h2_machines.mesh_list_edits), its actor turned by
    the placement's full 3D orientation (falling back to yaw)."""
    if "r_ue_mat" in machine:
        rot = machine["r_ue_mat"]
    else:
        psi = np.radians(machine["yaw_ue"])
        rot = [[np.cos(psi), -np.sin(psi), 0.0], [np.sin(psi), np.cos(psi), 0.0], [0.0, 0.0, 1.0]]
    return mesh_list_edits(items, machine["at_cm"], rot)


def write_actors(doors, items, code, out, paks, examples):
    """Every placed machine's actor (`build`'s `actor`): B40's elevator
    Blueprint cloned to wear the machine's part meshes, into
    pakchunk987-MJOLNIRACT-<CODE>_P in `out` (h2_machines
    write_actor_container). `items`: decor entries by id (mesh, pos, scale),
    whose ids the doors' `parts` name. Each node's meshes go on the first
    machine of that node."""
    actors = []
    for door in doors:
        worn = set()
        for m in door["machines"]:
            mine = [] if m["node"] in worn else [items[p["id"]] for p in door.get("parts") or []
                                                if p["node"] == m["node"] and p["id"] in items]
            worn.add(m["node"])
            actors.append((m["actor"], actor_edits(m, mine)))
    name = f"pakchunk987-MJOLNIRACT-{code}_P"
    count = write_actor_container(actors, name, out, paks, examples)
    if count:
        print(f"  {count} machine actor(s) -> {os.path.join(out, name)}")
    return name if count else None


def main():
    """A fresh conversion's machines (tools/level/convert_ce_map.sh):

        h2_door_machines.py <staging> <CODE> <out dir> --transform <sbsp.transform.json> [--mjolnir PATH]

    builds every staged `h2_door` placement's machines into <out dir> (their
    containers beside h2_machines.py's, installed with them) and writes
    <out dir>/doors.json: one record a placement, by its staging entry, for
    gen_ce_level.py --doors (the machines and controls it places, the device
    groups, and the level loader's `doors`)."""
    import argparse
    if len(sys.argv) > 1 and sys.argv[1] == "actors":
        # h2_door_machines.py actors <doors.json> <terrain.json> <CODE> <out dir> --paks P --examples E
        # Once build_terrain_meshes.py has placed the part meshes: each
        # machine's actor wearing its part (`write_actors`).
        ap = argparse.ArgumentParser(prog="h2_door_machines.py actors")
        ap.add_argument("doors")
        ap.add_argument("terrain")
        ap.add_argument("code")
        ap.add_argument("out")
        ap.add_argument("--paks", default=os.environ.get("HCE_PAKS"))
        ap.add_argument("--examples", required=True)
        a = ap.parse_args(sys.argv[2:])
        doors = json.load(open(a.doors, encoding="utf-8"))
        terrain = json.load(open(a.terrain, encoding="utf-8"))
        terrain = terrain if isinstance(terrain, list) else [terrain]
        for door in doors:
            door["parts"] = [{"id": t["id"], "node": t["door_part"]["node"]} for t in terrain
                             if (t.get("door_part") or {}).get("entry") == door["entry"]]
        write_actors(doors, {t["id"]: t for t in terrain if t.get("id")}, a.code, a.out, a.paks, a.examples)
        return
    ap = argparse.ArgumentParser(description=main.__doc__.strip().splitlines()[0])
    ap.add_argument("staging")
    ap.add_argument("code")
    ap.add_argument("out")
    ap.add_argument("--transform", required=True, help="the conversion's <name>.sbsp.transform.json (its delta)")
    ap.add_argument("--mjolnir", default=os.environ.get("MJOLNIR", "mjolnir"))
    a = ap.parse_args()
    placement = json.load(open(os.path.join(a.staging, "placement.json"), encoding="utf-8"))
    delta = json.load(open(a.transform, encoding="utf-8"))["delta"]
    controls = [e for e in placement["entries"] if e.get("tag_class") == "ctrl"]
    os.makedirs(a.out, exist_ok=True)
    cache, doors = {}, []
    for index, e in enumerate(placement["entries"]):
        if "h2_door" not in e:
            continue
        built = build(a.staging, e, controls, a.code, a.out, a.mjolnir, cache, delta)
        if not built["machines"]:
            continue
        grp = (e.get("h2_device") or {}).get("position_group", -1)
        ctl = next((c for c in controls if grp >= 0 and (c.get("h2_device") or {}).get("position_group") == grp), None)
        pos = [c + d for c, d in zip(e["pos"], delta)]
        doors.append({"entry": index, "asset": e["asset"], "seconds": built.get("seconds", e["h2_door"]["seconds"]),
                      "sounds": e["h2_door"].get("sounds") or e["h2_door"].get("h3_sounds") or {},
                      **({"glow_inputs": e["h2_glow_inputs"]} if e.get("h2_glow_inputs") else {}),
                      "press_sound": ((ctl or {}).get("h2_device") or {}).get("press_sound"),
                      "at_cm": [round(pos[0] * WU_CM, 1), round(-pos[1] * WU_CM, 1), round(pos[2] * WU_CM, 1)],
                      **({"control_cm": built["control"]["at_cm"], "sim_control": built["control"]}
                         if built["control"] else {}),
                      "machines": built["machines"], "blam": built["blam"]})
        if built.get("cues"):
            doors[-1].update(cues=built["cues"], cyclic=built["cyclic"])
    json.dump(doors, open(os.path.join(a.out, "doors.json"), "w", encoding="utf-8"), indent=1)
    print(f"  {len(doors)} moving machine placement(s), {sum(len(d['machines']) for d in doors)} machine(s) "
          f"-> {os.path.join(a.out, 'doors.json')}")


if __name__ == "__main__":
    main()
