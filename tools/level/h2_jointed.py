"""Build a damage-released hinge as a single synchronized crate.

The model and the physics tags own the damage response and joints. This
module builds the matching skeleton, per-node collision and render meshes.
All three use the same model node indices. No scripted movement is needed.
"""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np

import merge_ce_scene as scene
from h2_physics_props import camel

# These names exist on the game's shipped rigs. The model, skeleton,
# physics, collision and synchronized meshes must agree on each index.
NODE_NAMES = ("root", "platform", "arma1", "arma2")
REGION_NAMES = ("default", "body", "head")


def bone_bindings(rig):
    """Map the moving chain onto B40's animated Root and Platform bones.
    Unused node names are unique across the simulation tags. Fixed supports
    are children of the stationary base and use its accumulated rest pose."""
    nodes = rig["nodes"]
    if not 1 <= len(nodes) <= len(NODE_NAMES):
        raise ValueError("the animated donor has no attachment for this assembly")
    moving = sorted(b["node"] for b in rig["bodies"] if b["motion"] == 2)
    if (not 1 <= len(moving) <= 2 or moving[0] <= 0 or moving[-1] >= len(nodes)
            or [nodes[i]["parent"] for i in moving] != [0] + moving[:-1]):
        raise ValueError("expected one or two moving nodes in a chain below the fixed base")
    if any(nodes[i]["parent"] in moving for i in range(1, len(nodes)) if i not in moving):
        raise ValueError("expected all fixed supports on the stationary base")
    if len(moving) == 2:
        # Both driven bones are spoken for. An implicit stationary parent
        # may only replace a source base that has identity at rest.
        rot, pos = frames(nodes)[0]
        if not np.allclose(rot, np.eye(3), atol=1e-6) or not np.allclose(pos, 0, atol=1e-6):
            raise ValueError("expected an identity base above the moving chain")
    leaders = [0] + moving if len(moving) == 1 else moving
    names = list(NODE_NAMES[:len(nodes)])
    for k, n in enumerate(leaders):
        swap = names.index(NODE_NAMES[k])
        names[swap], names[n] = names[n], names[swap]
    base = names[0] if 0 in leaders else "elevator_world"
    return names, [name if i in moving else base for i, name in enumerate(names)]


def frames(nodes):
    """Each model node's rest frame in Halo axes and world units."""
    rest = []
    for i, n in enumerate(nodes):
        p = n["parent"]
        if not (-1 <= p < i) or (p < 0) != (i == 0):
            raise ValueError("expected a single rooted model with parents before children")
        q = np.array(n["rotation"], dtype=float)
        if q.shape != (4,) or not np.isclose(q @ q, 1, atol=1e-5):
            raise ValueError(f"invalid node {i} rotation")
        r = scene.quat_matrix(q)
        t = np.array(n["position"], dtype=float)
        if t.shape != (3,) or not np.isfinite(t).all():
            raise ValueError(f"invalid node {i} transform")
        if p >= 0:
            a, b = rest[p]
            r, t = a @ r, a @ t + b
        rest.append((r, t))
    return rest


def split_mesh(g, buf, nodes):
    """Undo the rest transform once. The actor will attach each part to
    that bone, whose pose already includes the rest transform."""
    rest, parents = scene.node_rest(g)
    swap = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]])
    for i, (rot, pos) in enumerate(frames(nodes)):
        if i not in rest or parents.get(i, -1) != nodes[i]["parent"]:
            raise ValueError(f"model and mesh hierarchies differ on node {i}")
        r, t = rest[i]
        if (not np.allclose(r, swap @ rot @ swap.T, atol=1e-5)
                or not np.allclose(t, scene.ce_to_gltf(pos), atol=1e-5)):
            raise ValueError(f"model and mesh rest pose differ on node {i}")
    parts = {}
    for p in scene.primitives(g, buf):
        if p["node"] is None:
            raise ValueError("jointed prop requires rigid vertex nodes")
        if any(p[k] is None for k in ("tan", "uv1", "inc")):
            raise ValueError("jointed prop requires a freshly staged render mesh")
        tris = p["idx"].reshape(-1, 3)
        which = p["node"][tris]
        if np.any(which != which[:, :1]):
            raise ValueError("jointed prop contains a triangle spanning multiple nodes")
        for n in np.unique(which):
            if not 0 <= n < len(nodes):
                raise ValueError(f"invalid mesh node {n}")
            r, t = rest[n]
            used, indices = np.unique(tris[which[:, 0] == n].ravel(), return_inverse=True)
            q = {k: p[k][used] for k in ("pos", "nrm", "uv0", "uv1", "tan", "inc")}
            q["pos"] = (q["pos"] - t) @ r
            q["nrm"] = q["nrm"] @ r
            q["tan"][:, :3] = q["tan"][:, :3] @ r
            q["inc"] = q["inc"] @ r
            q["idx"] = indices.astype(np.uint32)
            q["material"] = p["material"] + "__lmobj"
            q["extras"] = p["extras"]
            parts.setdefault(int(n), []).append(q)
    if not parts:
        raise ValueError("jointed prop contains no mesh")
    return parts


def plan_type(staging, out, code, entry, index, leaf):
    from merge_ce_collision import load_collision_arrays
    rig = entry["h2_jointed"]
    nodes = rig["nodes"]
    if entry.get("tag_class") != "bloc" or not entry.get("model"):
        raise ValueError(f"expected a staged crate model for {leaf}")
    if not 1 <= len(nodes) <= len(NODE_NAMES) or not 1 <= len(rig["collision"]) <= len(REGION_NAMES):
        raise ValueError(f"unsupported hinge rig for {leaf}")
    bone_bindings(rig)
    # Ensure that the collision writer's one material per region keeps
    # every face's damage section. Never silently combine hit targets.
    collision = []
    for i, part in enumerate(rig["collision"]):
        path = (Path(staging) / part["bsp"]).resolve()
        _, _, arrays = load_collision_arrays(staging, path)
        materials = {face[4] for face in arrays["surfaces"]}
        if (not 0 <= part["node"] < len(nodes) or not 0 <= part["material"] < len(rig["materials"])
                or materials != {part["material"]}):
            raise ValueError(f"invalid node or mixed damage sections on {leaf} region {i}")
        collision.append({"region": i, "node": part["node"], "material": part["material"],
                          "bsp": path.as_posix()})
    g, buf = scene.load_gltf(os.path.join(staging, entry["model"]))
    parts = split_mesh(g, buf, nodes)
    if len(parts) != len(collision) or set(parts) != {p["node"] for p in collision}:
        raise ValueError(f"expected one mesh per collision region on {leaf}")
    meshes = []
    stem = f"{code}_{camel(leaf)}"
    os.makedirs(out, exist_ok=True)
    for n, prims in sorted(parts.items()):
        path = Path(out) / f"{leaf}_n{n}.gltf"
        scene.write_gltf(prims, str(path))
        meshes.append({"mesh": f"SM_{stem}_N{n}", "node": n, "gltf": path.as_posix(), "donor": "basicshapes/cube"})
    return {"asset": entry["asset"], "leaf": leaf, "placements": [index], "model": entry["model"],
            "actor": f"/Game/MJOLNIR/Maps/{code}/Machines/BP_{stem}", "meshes": meshes,
            "jointed": rig, "parts": collision}


def field_sets(rig):
    """Matching region, hierarchy and material tables. The skeleton's
    runtime poses are parent-relative. Inverses are in model space."""
    nodes = rig["nodes"]
    names, _ = bone_bindings(rig)
    common, skel, coll = [], [], []
    for i in range(len(rig["collision"])):
        common += [f'regions[{i}].name="{REGION_NAMES[i]}"', f'regions[{i}].permutations[0].name="default"']
    for i, mat in enumerate(rig["materials"]):
        coll.append(f'materials[{i}].name="{mat["game_material"]}"')

    def link(ids):
        return f"#{ids[0]}" if ids else "none"

    def vec(v):
        return "(" + ", ".join(f"{k:.9g}" for k in v) + ")"

    for i, (rot, pos) in enumerate(frames(nodes)):
        p, n = f"nodes[{i}]", nodes[i]
        children = [j for j, row in enumerate(nodes) if row["parent"] == i]
        following = [j for j, row in enumerate(nodes) if row["parent"] == n["parent"] and j > i]
        common += [f'{p}.name="{names[i]}"', f'{p}.parent node={link([n["parent"]] if i else [])}',
                   f"{p}.first child node={link(children)}", f"{p}.next sibling node={link(following)}"]
        runtime = f"runtime node orientations[{i}]"
        skel += [f'{p}.default translation={vec(n["position"])}', f'{p}.default rotation={vec(n["rotation"])}',
                 f'{runtime}.translation={vec(n["position"])}', f'{runtime}.rotation={vec(n["rotation"])}',
                 f"{p}.inverse position={vec(-rot.T @ pos)}"]
        for axis, row in zip(("forward", "left", "up"), rot):
            skel.append(f"{p}.inverse {axis}={vec(row)}")
    return common + skel, common + coll


def animation_spec(rig):
    """A matching graph makes the engine publish simulation poses to the
    actor. Its two identical frames only describe the rest pose. Havok
    still owns motion, release timing and contact on every moving node."""
    names, _ = bone_bindings(rig)
    nodes = []
    pose = {}
    for i, source in enumerate(rig["nodes"]):
        name = names[i]
        pose[name] = {"rotation": source["rotation"], "translation": source["position"]}
        node = {"name": name, **pose[name], "scale": 1.0}
        if source["parent"] != -1:
            node["parent"] = names[source["parent"]]
        nodes.append(node)
    return {"reencode": True, "nodes": nodes,
            "animations": [{"name": "device:position", "frames": 2, "nodes": pose}]}


def build_animation(rig, tag, base, machines, paks, cli):
    from h2_machines import DONOR
    from physics_prop_tags import run
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        spec = root / "pose.json"
        payload = root / "pose.jmad"
        spec.write_text(json.dumps(animation_spec(rig)), encoding="utf-8")
        run(cli, "extract", "--paks", paks, "--out", tmp, "--group", "model_animation_graph", "--filter", DONOR)
        donor, = root.rglob("*.model_animation_graph")
        run(cli, "jmad", "rewrite", str(donor), "--spec", str(spec), "--out", str(payload))
        run(cli, "new-tag", "--paks", paks, "--group", "model_animation_graph", "--from", DONOR, "--to", tag,
            "--payload", str(payload), "--out-dir", machines, "--name", base + "-J")


def build_geometry(t, tag, base, machines, paks, cli):
    """Resize the crate donor in isolation before replacing its collision
    BSPs. Each gets a separate moving node and its own damage material."""
    from physics_prop_tags import DONOR, run
    rig = t["jointed"]
    skel, coll = field_sets(rig)
    nodes = len(rig["nodes"])
    common = ["--resize", f"nodes={nodes}", "--resize", f"regions={len(t['parts'])}"]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        plan = root / "plan.json"
        payload = root / "crate.coll"
        sets = root / "fields.txt"
        plan.write_text(json.dumps({"parts": t["parts"]}), encoding="utf-8")
        sets.write_text("\n".join(coll), encoding="utf-8")
        run(cli, "new-tag", "--paks", paks, "--group", "collision_model", "--from", DONOR, "--to", tag,
            *common, "--resize", f'materials={len(rig["materials"])}', "--resize", "pathfinding spheres=0",
            "--set-file", str(sets), "--out-dir", tmp, "--name", base + "-L")
        run(cli, "level", "machine-collision", "--paks", tmp, "--donor", tag.replace("\\", "/"),
            "--plan", str(plan), "--out", str(payload))
        run(cli, "new-tag", "--paks", paks, "--group", "collision_model", "--from", DONOR, "--to", tag,
            "--payload", str(payload), "--out-dir", machines, "--name", base + "-L")
        sets.write_text("\n".join(skel), encoding="utf-8")
        run(cli, "new-tag", "--paks", paks, "--group", "skeleton_model", "--from", DONOR, "--to", tag,
            *common, "--resize", f"runtime node orientations={nodes}", "--resize", "marker groups=0",
            "--set-file", str(sets), "--out-dir", machines, "--name", base + "-S")


def build_tags(t, tag, base, code, machines, paks, cli):
    with tempfile.TemporaryDirectory() as tmp:
        rig = Path(tmp) / "rig.json"
        assembly = t["jointed"]
        if t.get("hinge_clearance"):
            from h2_hinge_clearance import beveled_rig
            assembly = beveled_rig(assembly, t["hinge_clearance"])
        rig.write_text(json.dumps(assembly), encoding="utf-8")
        subprocess.run([sys.executable, str(Path(__file__).with_name("physics_prop_tags.py")),
                        "--paks", paks, "--out", machines, "--tag", tag, "--name", base, "--cli", cli,
                        "--blueprint", t["actor"], "--jointed", str(rig)], check=True,
                       env=dict(os.environ, MSYS2_ARG_CONV_EXCL="*"))
    build_geometry(t, tag, base, machines, paks, cli)
    build_animation(t["jointed"], tag, base, machines, paks, cli)
    return {"asset": t["asset"], "crate": tag, "placements": t["placements"], "jointed": True,
            "meshes": [mesh_path(code, part) for part in t["meshes"]],
            "tags": [f"{base}-{suffix}_P" for suffix in "PHCLSJA"]}


def mesh_path(code, part):
    return f"/Game/MJOLNIR/Maps/{code}/{part['mesh']}.{part['mesh']}"


def actor_edits(t, code, terrain, offset):
    from h2_machines import mesh_list_edits
    rig = t["jointed"]
    names, bones = bone_bindings(rig)
    rest = frames(rig["nodes"])
    # Damage may hide one support independently. Keep one mesh per
    # region, retaining collision order even when node order differs.
    edits = []
    for i in range(1, len(t["parts"])):
        edits.append(f"0|RuntimeRegions{{default}}|@clone={REGION_NAMES[i]}")
    by_node = {m["node"]: terrain[mesh_path(code, m)] for m in t["meshes"]}
    for part in t["parts"]:
        n = part["node"]
        region = REGION_NAMES[part["region"]]
        at, rotation = offset, np.eye(3)
        if names[n] != bones[n]:
            # A fixed part has no driven bone of its own. Compose its
            # original frame into the attachment in Unreal axes and cm.
            parent_r, parent_t = rest[0] if bones[n] == names[0] else (np.eye(3), np.zeros(3))
            r, pos = rest[n]
            axes = np.diag([1., -1., 1.])
            rotation = (axes @ parent_r.T @ r @ axes).T
            at = np.asarray(offset) - rotation @ axes @ parent_r.T @ (pos - parent_t) * 304.8
        edits += mesh_list_edits([by_node[n]], at, rotation, bones=[bones[n]], region=region)
    return edits


def actors(plan, terrain, transform, code, machines, paks, examples):
    from h2_breakable_props import tag_base
    from h2_machines import DONOR_ACTOR, write_actor_container
    by_mesh = {item["mesh"]: item for item in terrain}
    x, y, z = transform["delta"]
    offset = [x * 304.8, -y * 304.8, z * 304.8]
    for t in plan["types"]:
        if t.get("jointed"):
            edits = actor_edits(t, code, by_mesh, offset)
            name = tag_base(code, t["leaf"]) + "-A_P"
            write_actor_container([(t["actor"], edits)], name, machines, paks, examples, donor=DONOR_ACTOR)


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description="Build per-node synchronized actors for jointed props")
    parser.add_argument("plan", type=Path)
    parser.add_argument("terrain", type=Path)
    parser.add_argument("transform", type=Path)
    parser.add_argument("code")
    parser.add_argument("machines")
    parser.add_argument("--paks", required=True)
    parser.add_argument("--examples", required=True)
    args = parser.parse_args()
    actors(json.loads(args.plan.read_bytes()), json.loads(args.terrain.read_bytes()),
           json.loads(args.transform.read_bytes()), args.code, args.machines, args.paks, args.examples)
