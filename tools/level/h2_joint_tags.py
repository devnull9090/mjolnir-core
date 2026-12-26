"""Build the simulation tags for a crate whose damage releases a limited hinge.

The skeleton and collision builder uses the same node and region order.
Each collision part gets a separate region, even when the source model
put several bodies in one region. The simulation owns the release and all
subsequent contact. No frame-by-frame transforms are sent from the loader.
"""

import math
import re
from pathlib import Path

import numpy as np

from h2_jointed import NODE_NAMES, REGION_NAMES, bone_bindings, frames


# Templates for nested blocks absent from the multiplayer crate. Only
# their layouts are wanted. Drop the motors, effects and damage transfers.
HINGE = "elite/elite-physics_model"
BOX = "human/warthog/warthog-physics_model"
SHAPE = {2: "box", 4: "polyhedron", 14: "list", 15: "list"}
SIZE = ("default", "tiny", "small", "medium", "large", "huge", "extra huge")


def _check(condition, reason):
    if not condition:
        raise ValueError("unsupported hinged assembly: " + reason)


def validate(rig):
    """Accept only complete, unambiguous assemblies. Never lose the static
    version of a prop because one of its collision parts could not be built."""
    nodes = rig["nodes"]
    parts = rig["collision"]
    _check(1 <= len(nodes) <= len(NODE_NAMES) and 1 <= len(parts) <= len(REGION_NAMES), "rig size")
    if "acceleration_scale" in rig:
        scale = rig["acceleration_scale"]
        _check(type(scale) in (int, float) and math.isfinite(scale) and scale >= 0, "acceleration scale")
    _check(nodes[0]["parent"] == -1 and all(0 <= n["parent"] < i for i, n in enumerate(nodes[1:], 1)), "parent order")
    _check(1 <= len(rig["joints"]) < len(NODE_NAMES) and 1 <= len(rig["materials"]) <= 64, "tag limits")
    _check(all(re.fullmatch(r"[a-z0-9_]+", m["game_material"]) for m in rig["materials"]), "material name")
    _check(all(0 <= s["material"] < len(rig["materials"]) for s in rig["boxes"] + rig["polyhedra"]),
           "physics material")
    _check(len({p["node"] for p in parts}) == len(parts), "multiple collision parts on a node")
    _check(all(0 <= p["node"] < len(nodes) and 0 <= p["material"] < len(rig["materials"]) for p in parts),
           "collision part")
    active = {b["node"] for b in rig["bodies"]}
    _check(len(active) == len(rig["bodies"]) and active.issubset({p["node"] for p in parts}), "unmatched bodies")
    for b in rig["bodies"]:
        _check(b["motion"] in (2, 5) and b["mass"] > 0 and 0 <= b["size"] < len(SIZE), "motion or mass")
        kind, slot = b["shape"]
        if kind in (14, 15):
            _check(slot == 0 and rig["children"], "list")
        else:
            _check(kind in (2, 4) and 0 <= slot < len(rig["boxes" if kind == 2 else "polyhedra"]), "shape")
    for kind, slot in rig["children"]:
        _check(kind in (2, 4) and 0 <= slot < len(rig["boxes" if kind == 2 else "polyhedra"]), "list member")
    _check(sorted(e["joint"] for e in rig["edges"] if "joint" in e) == list(range(len(rig["joints"]))),
           "unmatched constraint")
    for i, hinge in enumerate(rig["joints"]):
        _check(0 <= hinge["edge"] < len(rig["edges"]), "hinge edge")
        edge = rig["edges"][hinge["edge"]]
        _check(edge.get("joint") == i and (hinge["a"], hinge["b"]) == (edge["a"], edge["b"]), "hinge nodes")
        _check(hinge["a"] in active and (hinge["b"] in active or hinge["b"] == -1), "hinge body")
        _check(hinge["min"] < hinge["max"], "hinge limits")
    d = rig["release"]
    _check(0 <= d["joint"] < len(rig["joints"]), "release target")
    _check(rig["edges"][rig["joints"][d["joint"]]["edge"]]["rigid"], "release of a free hinge")
    _check(0 <= d["section"] < d["section_count"] <= 2 and d["vitality"] > 0
           and 0 < d["fraction"] <= 1 and 0 <= d["threshold"] < 1, "damage section")
    _check(all(-1 <= i < d["section_count"] for i in
               [d["indirect"]] + [m["section"] for m in rig["materials"]]), "damage routing")
    if d["region"]:
        _check(d["state"] == 4 and sum(p["region"] == d["region"] for p in parts) == 1, "release region")


def _index(i):
    return "none" if i == -1 else f"#{i}"


def _vec(v):
    return "(" + ", ".join(f"{x:.9g}" for x in v) + ")"


def _shape_inertia(shape):
    """Center and unit-mass inertia for the target's distribution table.

    Decompose a convex solid into tetrahedra from its interior to each
    oriented face. A tetrahedron's mean outer product is the sum of its
    vertex outer products plus the outer product of their sum, over 20.
    """
    if "axes" in shape:
        axes = np.asarray(shape["axes"])
        center = np.array(shape["center"])
        cov = axes.T @ np.diag(np.square(shape["half"]) / 3) @ axes
    else:
        verts = np.asarray(shape["vectors"]).transpose(0, 2, 1).reshape(-1, 3)[:shape["vertices"]]
        mean = verts.mean(axis=0)
        vol, first, second = 0.0, np.zeros(3), np.zeros((3, 3))
        for plane in shape["planes"]:
            normal = np.array(plane[:3])
            face = verts[np.abs(verts @ normal + plane[3]) < 1e-4] - mean
            _check(len(face) >= 3, "convex face")
            flat = face - face.mean(axis=0)
            u = flat[0]
            face = face[np.argsort(np.arctan2(flat @ np.cross(normal, u), flat @ u))]
            for i in range(1, len(face) - 1):
                tri = face[[0, i, i + 1]]
                weight = abs(np.linalg.det(tri)) / 6
                total = tri.sum(axis=0)
                vol += weight
                first += weight * total / 4
                second += weight * (tri.T @ tri + np.outer(total, total)) / 20
        _check(vol > 0 and math.isclose(vol, shape["volume"], rel_tol=1e-3), "convex volume")
        center = mean + first / vol
        cov = second / vol - np.outer(first / vol, first / vol)
    return center, np.eye(3) * np.trace(cov) - cov


def shape_edits(rig, args, sets):
    """Write all solids in body-local space. The target stores every
    polyhedron's vertex groups and planes consecutively, even for a box."""
    polys, boxes, children = rig["polyhedra"], rig["boxes"], rig["children"]
    if boxes:
        args.extend(["--graft", f"boxes=physics_model:{BOX}:boxes", "--resize", f"boxes={len(boxes)}"])
    if children:
        for block in ("lists", "list shapes"):
            args.extend(["--graft", f"{block}=physics_model:{BOX}:{block}"])
        args.extend(["--resize", f"list shapes={len(children)}"])
    args.extend(["--resize", f"mass distributions={len(boxes) + len(polys)}",
                 "--resize", f"polyhedra={len(polys)}"])
    vi, pi = 0, 0
    bounds = {}
    for slot, shape in enumerate(boxes + polys):
        box = slot < len(boxes)
        i = slot if box else slot - len(boxes)
        p = f"boxes[{i}]" if box else f"polyhedra[{i}]"
        half = np.array(shape["half"])
        center = np.array(shape["center"])
        radius = shape["radius"]
        sets.extend([f"{p}.base.name=default", f"{p}.base.material=#{shape['material']}",
                     f"{p}.base.relative mass scale=1", f"{p}.base.friction={shape['friction']}",
                     f"{p}.base.restitution={shape['restitution']}", f"{p}.base.volume={shape['volume']}",
                     f"{p}.base.mass={shape['mass']}", f"{p}.base.mass distribution index={slot}"])
        c, tensor = _shape_inertia(shape)
        m = f"mass distributions[{slot}]"
        sets.append(f"{m}.center of mass={_vec(c)}")
        sets.extend(f"{m}.inertia tensor {axis}={_vec(row)}" for axis, row in zip("ijk", tensor))
        if box:
            t = p + ".convex transform shape"
            sets.extend([f"{p}.half extents={_vec(half)}", f"{p}.havok w half extents={half[0]}",
                         f"{p}.box shape.radius={radius}", f"{t}.convex.radius={radius}",
                         f"{t}.translation={_vec(center)}"])
            sets.extend(f"{t}.rotation {axis}={_vec(row)}" for axis, row in zip("ijk", shape["axes"]))
            half = np.abs(shape["axes"]).T @ half
        else:
            n, q = len(shape["vectors"]), len(shape["planes"])
            sets.extend([f"{p}.polyhedron shape.radius={radius}", f"{p}.aabb half extents={_vec(half)}",
                         f"{p}.aabb center={_vec(center)}", f"{p}.num vertices={shape['vertices']}",
                         f"{p}.four vectors size={n}", f"{p}.four vectors capacity={n - 2 ** 31}",
                         f"{p}.plane equations size={q}", f"{p}.plane equations capacity={q - 2 ** 31}"])
            for group in shape["vectors"]:
                for axis, row in zip("xyz", group):
                    v = f"polyhedron four vectors[{vi}]"
                    sets.extend([f"{v}.four vectors {axis}={_vec(row[:3])}", f"{v}.havok w four vectors {axis}={row[3]}"])
                vi += 1
            for row in shape["planes"]:
                v = f"polyhedron plane equations[{pi}]"
                sets.extend([f"{v}.plane equations={_vec(row[:3])}", f"{v}.havok w plane equations={row[3]}"])
                pi += 1
        bounds[(2 if box else 4, i)] = (center - half - radius, center + half + radius)
    args.extend(["--resize", f"polyhedron four vectors={vi}", "--resize", f"polyhedron plane equations={pi}"])
    if children:
        for i, (kind, index) in enumerate(children):
            p = f"list shapes[{i}]"
            sets.extend([f"{p}.shape reference.shape type={SHAPE[kind]}", f"{p}.shape reference.shape=#{index}",
                         f"{p}.num child shapes={len(children)}"])
        lo = np.min([bounds[tuple(k)][0] for k in children], axis=0)
        hi = np.max([bounds[tuple(k)][1] for k in children], axis=0)
        sets.extend([f"lists[0].child shapes size={len(children)}",
                     f"lists[0].child shapes capacity={len(children) - 2 ** 31}",
                     f"lists[0].aabb half extents={_vec((hi - lo) / 2)}", f"lists[0].aabb center={_vec((lo + hi) / 2)}"])


def _joint_name(index):
    # The name ties the model's release to one physical hinge. Use the
    # target's registered names in both places. Never use an asset name.
    return NODE_NAMES[index + 1]


def _anchor_frame(nodes, joint):
    """Return the second pivot in its body's space, or in model space for
    a world anchor. Halo 2 fixes a world hinge at the first body's initial
    pose. The unused second frame in the cache can even point backwards.
    The placement supplies the final transform from model space to world.
    """
    if joint["b"] != -1:
        return joint["frame_b"]
    rotation, position = frames(nodes)[joint["a"]]
    local = joint["frame_a"]
    return {"scale": local["scale"], "position": rotation @ local["position"] + position,
            **{axis: rotation @ local[axis] for axis in ("forward", "left", "up")}}


def physics(rig):
    validate(rig)
    names, _ = bone_bindings(rig)
    nodes = rig["nodes"]
    parts = rig["collision"]
    bodies = rig["bodies"]
    joints = rig["joints"]
    edges = rig["edges"]
    args = ["--graft", f"limited hinge constraints=physics_model:{HINGE}:limited hinge constraints",
            "--graft", f"node edges=physics_model:{HINGE}:node edges",
            "--keep", "node edges[0].constraints[0].limited hinge motors=",
            "--keep", "node edges=" + ",".join("0" for _ in edges),
            "--keep", "regions=" + ",".join("0" for _ in parts),
            "--resize", f"limited hinge constraints={len(joints)}", "--resize", f"nodes={len(nodes)}",
            "--resize", f"rigid bodies={len(bodies)}", "--resize", f"materials={len(rig['materials'])}"]
    sets = [f"mass={rig['mass']}", f"low freq\\. deactivation scale={rig['deactivation'][0]}",
            f"high freq\\. deactivation scale={rig['deactivation'][1]}"]
    for i, n in enumerate(nodes):
        siblings = [j for j, other in enumerate(nodes) if j > i and other["parent"] == n["parent"]]
        children = [j for j, other in enumerate(nodes) if other["parent"] == i]
        p = f"nodes[{i}]"
        sets.extend([f"{p}.name={names[i]}", f"{p}.parent={_index(n['parent'])}",
                     f"{p}.sibling={_index(siblings[0] if siblings else -1)}",
                     f"{p}.child={_index(children[0] if children else -1)}"])
    for i, mat in enumerate(rig["materials"]):
        sets.extend([f"materials[{i}].name={mat['game_material']}", f"materials[{i}].global material name={mat['game_material']}"])
    by_node = {b["node"]: i for i, b in enumerate(bodies)}
    for i, part in enumerate(parts):
        p = f"regions[{i}]"
        sets.extend([f"{p}.name={REGION_NAMES[i]}", f"{p}.permutations[0].name=default"])
        indices = p + ".permutations[0].rigid bodies"
        if part["node"] in by_node:
            sets.append(f"{indices}[0].rigid body=#{by_node[part['node']]}")
        else:
            args.extend(["--keep", indices + "="])
    region_of = {p["node"]: i for i, p in enumerate(parts)}
    for i, b in enumerate(bodies):
        p = f"rigid bodies[{i}]"
        kind, slot = b["shape"]
        motion = "fixed" if b["motion"] == 5 else "box"
        sets.extend([f"{p}.node=#{b['node']}", f"{p}.region=#{region_of[b['node']]}", f"{p}.permutattion=#0",
                     f"{p}.bouding sphere offset={_vec(b['offset'])}", f"{p}.bounding sphere radius={b['radius']}",
                     f"{p}.motion type={motion}", f"{p}.size={SIZE[b['size']]}",
                     f"{p}.inertia tensor scale={b['inertia_scale']}",
                     f"{p}.linear damping={b['linear_damping']}", f"{p}.angular damping={b['angular_damping']}",
                     f"{p}.center off mass offset={_vec(b.get('center_offset', (0, 0, 0)))}",
                     f"{p}.center of mass={_vec(b['center'])}", f"{p}.mass={b['mass']}",
                     f"{p}.shape reference.shape type={SHAPE[kind]}", f"{p}.shape reference.shape=#{slot}"])
        sets.extend(f"{p}.intertia tensor {axis}={_vec(row)}" for axis, row in zip("xyz", b["inertia"]))
    for i, edge in enumerate(edges):
        p = f"node edges[{i}]"
        sets.extend([f"{p}.node a={_index(edge['a'])}", f"{p}.node b={_index(edge['b'])}"])
        if "joint" not in edge:
            args.extend(["--keep", p + ".constraints="])
            continue
        # The two layouts assign different bits to the weld. Express the
        # semantics by name, otherwise a quiet free hinge would be locked.
        flags = [f for f, on in [("is rigid", edge["rigid"]), ("disable effects", edge["quiet"])] if on]
        c = p + ".constraints[0]"
        sets.extend([f"{c}.type=limited hinge", f"{c}.index=#{edge['joint']}",
                     f"{c}.flags={'|'.join(flags) or 'none'}", f"{c}.friction={edge['friction']}"])
    for i, joint in enumerate(joints):
        p = f"limited hinge constraints[{i}]"
        c = p + ".constraint bodies"
        # Halo 2 measures positive travel about the opposite axis. Keep
        # the frames, including the at-rest orientation, and reverse the
        # interval. Otherwise a one-way hinge can only swing backwards.
        low, high = -joint["max"] or 0, -joint["min"] or 0
        sets.extend([f"{c}.name={_joint_name(i)}", f"{c}.edge index=#{joint['edge']}",
                     f"{p}.limit friction={joint['friction']}", f"{p}.limit min angle={low}",
                     f"{p}.limit max angle={high}"])
        for side, frame in (("a", joint["frame_a"]), ("b", _anchor_frame(nodes, joint))):
            sets.extend([f"{c}.node {side}={_index(joint[side])}", f"{c}.{side} scale={frame['scale']}"])
            sets.extend(f"{c}.{side} {key}={_vec(frame[key])}" for key in ("forward", "left", "up", "position"))
    shape_edits(rig, args, sets)
    return args, sets


def radius(rig):
    # Include the farthest solid, even when the actor stays at the pivot.
    return max(math.hypot(*b["offset"]) + b["radius"] for b in rig["bodies"])


def crate_fields(rig):
    fields = [f"object.bounding radius={radius(rig)}", "object.bounding offset=(0,0,0)"]
    # Halo 2 assigns one damage impulse multiplier to a crate. The target
    # splits it into three components. Older stages keep the donor values.
    if "acceleration_scale" in rig:
        for axis in ("horizontal", "vertical", "angular"):
            fields.append(f"object.{axis} acceleration scale={rig['acceleration_scale']}")
    return [arg for field in fields for arg in ("--set", field)]


def _indirect_release(d, materials):
    """A latch with no shootable surface still responds to melee and splash.

    The target counts a melee hit as direct. Keep contact and indirect
    damage on the original metal, route direct hits to the damage section,
    and filter the bullet label on its responses. A failed label test can
    consume a threshold, so retain further opportunities at the original
    damage interval. The section has a finite response budget.
    """
    return (d["section_count"] == 1 and d["section"] == d["indirect"] == 0
            and d["fraction"] == 1 and d["threshold"] == 0 and not d["region"]
            and len(materials) == 1 and materials[0]["section"] == -1
            and materials[0]["game_material"] == "hard_metal_thin")


def model(rig, tag):
    validate(rig)
    d = rig["release"]
    parts, mats = rig["collision"], rig["materials"]
    # A single released support can own all vitality while the first
    # section has no response. The target routes crate damage through
    # section zero. Give that slot to the live support and leave the
    # other surfaces unassigned, retaining their materials and geometry.
    if (d["section_count"] == 2 and d["section"] == d["indirect"] == 1
            and d["fraction"] == 1 and d["region"]
            and all((p["region"] == d["region"]) == (mats[p["material"]]["section"] == 1)
                    for p in parts)):
        d = {**d, "section": 0, "indirect": 0, "section_count": 1}
        mats = [{**m, "section": 0 if m["section"] == 1 else -1} for m in mats]
    indirect_only = _indirect_release(d, mats)
    steps = 16 if indirect_only else 1
    s = "damage info.damage sections"
    c = "damage info.damage constraints"
    args = ["--graft", f"{s}=model:ghost-model:{s}",
            "--graft", f"{c}=model:human/warthog/warthog-model:new damage info[0].damage constraints",
            "--keep", f"{s}=" + ",".join("0" for _ in range(d["section_count"])),
            "--keep", "variants=0", "--resize", f"runtime regions={len(parts)}",
            "--resize", f"materials old={len(mats)}", "--resize", f"model materials={len(mats)}"]
    sets = [f"physics_model=phmo:{tag}", f"collision model=coll:{tag}", f"skeleton model=skel:{tag}",
            f"animation=jmad:{tag}",
            f"runtime bounding radius={radius(rig)}", "runtime bounding offset=(0,0,0)",
            f"damage info.maximum vitality={d['vitality'] * steps}", "damage info.flags=none",
            f"damage info.indirect damage section={_index(d['indirect'])}"]
    for i, part in enumerate(parts):
        p = f"runtime regions[{i}]"
        sets.extend([f"{p}.name={REGION_NAMES[i]}", f"{p}.collision region index={i}", f"{p}.physics region index={i}",
                     f"{p}.permutations[0].name=default", f"{p}.permutations[0].collision permutation index=0",
                     f"{p}.permutations[0].physics permutation index=0"])
    for i, mat in enumerate(mats):
        damage_material = "energy_shield_solid" if indirect_only else mat["game_material"]
        section = 0 if indirect_only else mat["section"]
        for block in ("model materials", "materials old"):
            p = f"{block}[{i}]"
            sets.extend([f"{p}.material name={mat['game_material']}", f"{p}.global material name={damage_material}",
                         f"{p}.damage section={_index(section)}", f"{p}.runtime collision material index={i}",
                         f"{p}.runtime damager material index={i}"])
    name = _joint_name(d["joint"])
    sets.extend([f"{c}[0].physics model constraint name={name}", f"{c}[0].damage constraint name={name}",
                 f"{c}[0].damage constraint group name={name}", f"{c}[0].group probability scale=1",
                 f"{c}[0].runtime constraint type=1", f"{c}[0].runtime constraint index={d['joint']}"])
    for i in range(d["section_count"]):
        p = f"{s}[{i}]"
        live = i == d["section"]
        args.extend(["--keep", p + ".recharge fractions=", "--keep", p + ".section damage transfers=",
                     "--keep", p + ".instant responses=" + (",".join(["2"] * steps) if live else "")])
        sets.extend([f"{p}.name={REGION_NAMES[i]}", f"{p}.flags=none",
                     f"{p}.vitality percentage={d['fraction'] if live else 0}",
                     f"{p}.stun time=0", f"{p}.recharge time=0"])
    for n in range(steps):
        r = f"{s}[{d['section']}].instant responses[{n}]"
        args.extend(["--keep", r + ".response damage transfers=", "--keep", r + ".seat eject=",
                     "--keep", r + ".region_transitions=" + ("0" if d["region"] else "")])
        threshold = 1 - (n + 1) / steps if indirect_only else d["threshold"]
        flags = "can refire" if indirect_only else "none"
        sets.extend([f"{r}.damage threshold={threshold}", f"{r}.flags={flags}",
                     f"{r}.transition effect (generic)=none", f"{r}.transition effect (specific)=none",
                     f"{r}.generic effect marker=", f"{r}.specific effect marker=",
                     f"{r}.damage effect.transition damage effect=none", f"{r}.constraint/group name={name}",
                     f"{r}.constraint damage type=loosen entire group"])
        if indirect_only:
            sets.extend([f"{r}.custom response behavior=plays if labels differ",
                         f"{r}.custom response label=bullet", f"{r}.total damage threshold={1 / steps}"])
    if indirect_only:
        sets.append(f"damage info.indirect material name={mats[0]['game_material']}")
    if d["region"]:
        i = next(i for i, part in enumerate(parts) if part["region"] == d["region"])
        # The support has no broken geometry. In the default variant
        # select no permutation once its region enters the destroyed state.
        regions = "variants[0].regions"
        args.extend(["--graft", f"{regions}=model:ghost-model:{regions}",
                     "--keep", regions + "=" + ",".join("0" for _ in parts)])
        for j in range(len(parts)):
            v = f"{regions}[{j}]"
            states = v + ".permutations[0].states"
            args.extend(["--keep", states + "=" + ("4" if j == i else "")])
            sets.extend([f"{v}.region name={REGION_NAMES[j]}", f"{v}.runtime region index={j}",
                         f"variants[0].runtime variant region indices[{j}].runtime region index={j}"])
            if j == i:
                sets.extend([f"{states}[0].permutation name=", f"{states}[0].runtime permutation index=-1",
                             f"{states}[0].state=destroyed"])
        change = r + ".region_transitions[0]"
        sets.extend([f"{change}.region={REGION_NAMES[i]}", f"{change}.runtime region index={i}", f"{change}.new state=destroyed"])
    return args, sets


def build(rig, a, base, donor, run):
    for group, suffix, plan in (("physics_model", "P", physics(rig)), ("model", "H", model(rig, a.tag))):
        args, sets = plan
        path = Path(a.out) / f"{base}-{suffix}.sets"
        path.write_text("\n".join(sets) + "\n", encoding="utf-8")
        run(a.cli, "new-tag", "--paks", a.paks, "--group", group, "--from", donor, "--to", a.tag,
            *args, "--set-file", str(path), "--out-dir", a.out, "--name", base + "-" + suffix)
