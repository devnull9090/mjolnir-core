#!/usr/bin/env python3
"""Write a converted CE map's terrain meshes and the level-file entries that
spawn them.

    build_terrain_meshes.py --paks <Paks> --spec <materials.spec.json> --out <dir> --name <map>
        --offset x,y,z --fallback </Game/...> --container <name> [--examples <dir>] [--repo <dir>]
        [--heightfield runtime-master.json]
        <scene.gltf>=<donor>=</Game/new/package/Path> [<scene_translucent.gltf>=<donor>=</Game/...>]

Each mesh is a shipped basic shape's mesh rewritten with the map's geometry
(`mesh_rewrite`, docs/ue_mesh_write.md) and renamed to a package of the
map's own, so any number of maps install side by side; `package_add` puts
all of one map's meshes in one container (`--container`, e.g.
`pakchunk986-MJOLNIRMESH-BGL_P`). The loader finds the new packages by their
soft path. Each mesh's sections get one material slot per glTF material, the
runtime materials the spec lists for them.

A rewritten mesh keeps its donor's one material slot, and Unreal decides
which passes a mesh takes part in from that slot alone. The first mesh (the
opaque terrain and scenery) leaves slot 0 to `--fallback`, an opaque
material. Any later mesh (the transparent sections) gives slot 0 to its first
section, so the mesh is drawn in the translucency pass.

CE water (M_CE_Water sections) leaves the translucent mesh for one of its
own, `SM_<map>_Water`, built last so the other meshes keep their ids. Slot 0
deciding the passes is why: the loader can draw that water as the game's
ocean (MJOLNIRLevelLoader `mjolnir_water`), a Single Layer Water material,
and Unreal draws it as water only on a mesh whose slot 0 is water too. On
the translucent mesh it was drawn unlit, and giving slot 0 the ocean there
took the glass, teleporter fields and shore foam out of the translucency
pass (Death Island, 2026-10-10). The water is refined first
(refine_water_gltf.py) into triangles small enough to carry the ocean's
waves, densest over the playable area (`--placement`, the staging's
placement.json), then given each vertex's distance to the shore and the
sea floor's depth (bake_shore, into TEXCOORD_1).
With --heightfield, the verified master replaces the coarse CE floor and each
water vertex keeps its own surface elevation when deriving depth/shore data.

Writes `<out>/terrain.json`: a list of decor entries, one per mesh, for
gen_ce_level.py --terrain.

With --sea (a Halo 3 map), water that lies flat at the water's lowest level
is a sea: it becomes a mesh of its own after the water's, `SM_<map>_Sea`,
whose entry carries `flux_sea` (the level in glTF metres and the rectangle
it covers), and gen_ce_level.py puts Fluid Flux's coast over it. Water above
that level (a lake, the river down to the sea) stays the water mesh.

An opt-in native-detail job is appended after generated water so established
terrain IDs stay stable. Its entry requests dynamic shadow casting because the
complementary detail never reached CE's bake. For TST this is about 145k
triangles: actual shadow behavior, acne, lighting and FPS require game testing.
"""
import argparse
import json
import os
import re
import subprocess
import sys

import machine_instances
from refine_water_gltf import bake_shore, playable_area, refine_file

WATER_PARENTS = (
    "/Game/MJOLNIR/CE/M_CE_Water.M_CE_Water",
    "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water",
)
# After the sky (-100), before the rest of the translucency: CE's shore foam
# and wave masks are drawn over the water.
WATER_SORT_PRIORITY = -50


def gltf_subset(src, dst, keep):
    """Write `dst`, the glTF `src` with only the primitives whose material name
    `keep` accepts, its materials pruned and renumbered. The buffers stay
    where they are: `dst` sits beside `src`, so their URIs still resolve.
    Returns the number of primitives kept."""
    with open(src, encoding="utf-8") as fh:
        doc = json.load(fh)
    names = [m["name"] for m in doc.get("materials", [])]
    for mesh in doc.get("meshes", []):
        mesh["primitives"] = [p for p in mesh.get("primitives", [])
                              if "material" in p and keep(names[p["material"]])]
    used = sorted({p["material"] for m in doc.get("meshes", []) for p in m["primitives"]})
    renumber = {old: new for new, old in enumerate(used)}
    doc["materials"] = [doc["materials"][i] for i in used]
    for mesh in doc.get("meshes", []):
        for p in mesh["primitives"]:
            p["material"] = renumber[p["material"]]
    with open(dst, "w", encoding="utf-8") as fh:
        json.dump(doc, fh)
    return sum(len(m["primitives"]) for m in doc.get("meshes", []))


def _job_bsp_indices(gltf_path):
    if not os.path.isfile(gltf_path):
        return []
    with open(gltf_path, encoding="utf-8") as fh:
        doc = json.load(fh)
    idxs = set()
    for m in doc.get("materials", []):
        b = (m.get("extras") or {}).get("halo", {}).get("bsp_index")
        if isinstance(b, int):
            idxs.add(b)
    return sorted(idxs)


def split_multi_bsp_jobs(jobs):
    """Split any glTF job spanning multiple `extras.halo.bsp_index` values into per-BSP jobs.

    Returns `(expanded_jobs, bsp_by_package, opaque_packages)`:
    - Untagged scenery/decorator materials (`bsp_index` omitted) stay on BSP `0`.
    - When `jobs[0]` (the opaque terrain job) splits, all of its per-BSP packages are
      returned in `opaque_packages` so every split opaque BSP keeps slot 0's `--fallback`.
    """
    expanded = []
    bsp_by_package = {}
    opaque_packages = set()
    for job_idx, job in enumerate(jobs):
        gltf, donor, package = job
        bsps = _job_bsp_indices(gltf)
        if any(b > 0 for b in bsps) and 0 not in bsps:
            bsps = sorted(set(bsps) | {0})
        if len(bsps) <= 1:
            if len(bsps) == 1:
                bsp_by_package[package] = bsps[0]
            if job_idx == 0:
                opaque_packages.add(package)
            expanded.append(job)
            continue
        base = gltf[: -len(".gltf")] if gltf.endswith(".gltf") else gltf
        with open(gltf, encoding="utf-8") as fh:
            doc = json.load(fh)
        mat_bsp = {
            m["name"]: ((m.get("extras") or {}).get("halo", {}).get("bsp_index")
                        if isinstance((m.get("extras") or {}).get("halo", {}).get("bsp_index"), int)
                        else 0)
            for m in doc.get("materials", [])
        }
        for bsp_idx in bsps:
            sub_gltf = f"{base}_bsp{bsp_idx}.gltf"
            sub_pkg = f"{package}_BSP{bsp_idx}"
            if gltf_subset(gltf, sub_gltf, lambda n, bi=bsp_idx: mat_bsp.get(n, 0) == bi):
                expanded.append([sub_gltf, donor, sub_pkg])
                bsp_by_package[sub_pkg] = bsp_idx
                if job_idx == 0:
                    opaque_packages.add(sub_pkg)
    return expanded, bsp_by_package, opaque_packages


SEA_FLAT = 0.05


def split_sea(src, sea_dst, rest_dst):
    """Split the water glTF `src` into the triangles lying flat at its lowest
    level (`sea_dst`) and the rest (`rest_dst`), each with a buffer of its own
    holding only the vertices it uses. Returns the sea's level (glTF metres),
    its rectangle [x0, z0, x1, z1] and how many triangles went each way, or
    None when no triangle is flat at the lowest level. Flat: every corner
    within SEA_FLAT metres of the lowest vertex (riverworld's sea is authored
    2 cm uneven)."""
    import numpy as np
    with open(src, encoding="utf-8") as _fh:
        doc = json.load(_fh)
    folder = os.path.dirname(os.path.abspath(src))
    with open(os.path.join(folder, doc["buffers"][0]["uri"]), "rb") as _fh:
        data = _fh.read()
    width = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
    kinds = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2", 5125: "<u4", 5126: "<f4"}

    def read(index):
        acc = doc["accessors"][index]
        view = doc["bufferViews"][acc["bufferView"]]
        kind = np.dtype(kinds[acc["componentType"]])
        size = kind.itemsize * width[acc["type"]]
        stride = view.get("byteStride") or size
        at = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        raw = np.frombuffer(data, dtype=np.uint8, count=(acc["count"] - 1) * stride + size, offset=at)
        rows = np.lib.stride_tricks.as_strided(raw, (acc["count"], size), (stride, 1)).copy()
        return rows.view(kind).reshape(acc["count"], width[acc["type"]])

    prims = [(p, read(p["attributes"]["POSITION"]), read(p["indices"]).reshape(-1, 3).astype(np.int64))
             for m in doc["meshes"] for p in m["primitives"]]
    if not prims:
        return None
    lowest = min(float(pos[:, 1].min()) for _, pos, _ in prims)
    flat = [(np.abs(pos[:, 1] - lowest) < SEA_FLAT)[tris].all(axis=1) for _, pos, tris in prims]
    counts = [int(sum(f.sum() for f in flat)), int(sum((~f).sum() for f in flat))]
    if counts[0] == 0:
        return None
    rect = None
    for (_, pos, tris), f in zip(prims, flat):
        used = pos[np.unique(tris[f])]
        if len(used):
            r = [float(used[:, 0].min()), float(used[:, 2].min()), float(used[:, 0].max()), float(used[:, 2].max())]
            rect = r if rect is None else [min(rect[0], r[0]), min(rect[1], r[1]), max(rect[2], r[2]), max(rect[3], r[3])]

    def write(dst, pick):
        out = json.loads(json.dumps(doc))
        blob = bytearray()
        views, accessors = [], []

        def add(rows, like, target=None):
            while len(blob) % 4:
                blob.append(0)
            views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": rows.nbytes,
                          **({"target": target} if target else {})})
            blob.extend(rows.tobytes())
            acc = {"bufferView": len(views) - 1, "componentType": like["componentType"], "count": len(rows),
                   "type": like["type"], **({"normalized": True} if like.get("normalized") else {})}
            if like["type"] == "VEC3" and like["componentType"] == 5126 and len(rows):
                acc["min"], acc["max"] = rows.min(axis=0).tolist(), rows.max(axis=0).tolist()
            accessors.append(acc)
            return len(accessors) - 1

        n = 0
        for mesh in out["meshes"]:
            kept = []
            for prim in mesh["primitives"]:
                _, _, tris = prims[n]
                tris = tris[pick(flat[n])]
                n += 1
                if not len(tris):
                    continue
                used, remap = np.unique(tris, return_inverse=True)
                for name, index in prim["attributes"].items():
                    prim["attributes"][name] = add(np.ascontiguousarray(read(index)[used]), doc["accessors"][index], 34962)
                prim["indices"] = add(remap.reshape(-1).astype("<u4"), {"componentType": 5125, "type": "SCALAR"}, 34963)
                kept.append(prim)
            mesh["primitives"] = kept
        name = os.path.splitext(os.path.basename(dst))[0] + ".bin"
        out["buffers"] = [{"uri": name, "byteLength": len(blob)}]
        out["bufferViews"], out["accessors"] = views, accessors
        with open(os.path.join(os.path.dirname(os.path.abspath(dst)), name), "wb") as _fh:
            _fh.write(bytes(blob))
        with open(dst, "w", encoding="utf-8") as _fh:
            json.dump(out, _fh)

    write(sea_dst, lambda f: f)
    if counts[1]:
        write(rest_dst, lambda f: ~f)
    names = [m.get("name", "") for m in doc.get("materials", [])]
    materials = sorted({names[p["material"]] for (p, _, _), f in zip(prims, flat) if f.any() and "material" in p})
    return {"level": lowest, "rect": rect, "sea": counts[0], "rest": counts[1], "materials": materials}


def append_native_detail_jobs(jobs, water_jobs, native_details):
    """Append opt-in detail after auto-water so established mesh IDs stay fixed."""
    result = list(jobs) + list(water_jobs)
    for value in native_details:
        parts = value.split("=")
        if len(parts) != 3 or not all(parts):
            raise ValueError("--native-detail needs <gltf>=<donor>=</Game/package>")
        if not parts[2].startswith("/Game/"):
            raise ValueError("--native-detail package must be under /Game/")
        if any(job[2] == parts[2] for job in result):
            raise ValueError("--native-detail package duplicates an existing mesh job")
        result.append(parts)
    return result


def cast_shadow_for_job(package, native_details):
    """Only optional native detail requests unbaked dynamic shadows."""
    return package in {value.split("=")[2] for value in native_details}


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--paks", required=True)
    ap.add_argument("--spec", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--name", required=True)
    ap.add_argument("--offset", default="0,0,0")
    ap.add_argument("--fallback", required=True, help="opaque material for the first mesh's slot 0")
    ap.add_argument("--container", required=True, help="container base name for the map's meshes")
    ap.add_argument("--placement", help="the staging's placement.json: where the water is refined most")
    ap.add_argument("--water-near", type=float, default=4.0, help="water edge length over the playable area, m")
    ap.add_argument("--water-growth", type=float, default=0.08, help="water edge length added per metre beyond it")
    ap.add_argument("--heightfield", help="verified pre-offset master terrain for local water depth/shore UVs")
    ap.add_argument("--sea", action="store_true",
                    help="water flat at its lowest level becomes a mesh of its own (SM_<map>_Sea) for Fluid Flux's coast")
    ap.add_argument("--native-detail", action="append", default=[],
                    help="extra <gltf>=<donor>=</Game/package>, appended after generated water")
    ap.add_argument("--machine-instances", metavar="FILE",
                    help="the parts of moving machines name cooked material instances (machine_instances.py), "
                         "listed in FILE for the editor; only when the map's cook runs")
    ap.add_argument("--instance-root", metavar="/Game/FOLDER",
                    help="the folder of those instances (default: MachineMaterials under the map's own folder); "
                         "an upgraded map's are in a folder its landscape's cook labels (upgrade_ce_map.py)")
    ap.add_argument("--machine-part", action="append", default=[], metavar="/Game/PACKAGE",
                    help="a mesh that is a moving machine's part though no motion or door file lies beside its "
                         "glTF (h2_physics_props.py's door parts)")
    ap.add_argument("--split-bsp", action="store_true",
                    help="split multi-BSP terrain/translucent glTF jobs per `extras.halo.bsp_index`")
    here = os.path.dirname(os.path.abspath(__file__))
    repo = os.path.normpath(os.path.join(here, "..", ".."))
    ap.add_argument("--repo", default=repo)
    ap.add_argument("--examples", default=os.path.join(repo, "target", "release", "examples"))
    ap.add_argument("meshes", nargs="+", help="<gltf>=<donor path substring>=</Game/new/package/Path>")
    a = ap.parse_args()

    with open(a.spec, encoding="utf-8") as fh:
        spec = json.load(fh)
    by_pattern = {s["pattern"]: s for s in spec["slots"]}
    entries, added = [], []
    exe = lambda n: os.path.join(a.examples, n + (".exe" if os.name == "nt" else ""))

    def is_water(name):
        s = by_pattern.get(name.lower() + "$")
        return bool(s) and s["material"].get("parent") in WATER_PARENTS

    # The translucent mesh's water becomes a mesh of its own, built last.
    jobs = [mesh.split("=") for mesh in a.meshes]
    water_jobs = []
    seas = {}
    for job in jobs:
        gltf, _, package = job
        if not (package.endswith("_Translucent") and os.path.isfile(gltf)):
            continue
        base = gltf[: -len(".gltf")]
        if gltf_subset(gltf, base + "_water.gltf", is_water):
            gltf_subset(gltf, base + "_nowater.gltf", lambda n: not is_water(n))
            job[0] = base + "_nowater.gltf"
            stem = package[: -len("_Translucent")]
            parts = [(base + "_water", stem + "_Water")]
            open_sea = split_sea(base + "_water.gltf", base + "_sea.gltf", base + "_inland.gltf") if a.sea else None
            if open_sea:
                print(f"water: {open_sea['sea']} triangle(s) flat at the lowest level ({open_sea['level']:.2f} m) are "
                      f"the sea, {open_sea['rest']} above it stay the water")
                seas[stem + "_Sea"] = {"level": open_sea["level"], "rect": open_sea["rect"]}
                # The sea's waves as its shaders' tags have them (world units).
                waves = [by_pattern[n.lower() + "$"].get("h3_wave_height") for n in open_sea["materials"]
                         if n.lower() + "$" in by_pattern]
                if any(w is not None for w in waves):
                    seas[stem + "_Sea"]["wave_height"] = max(w for w in waves if w is not None)
                parts = ([(base + "_inland", stem + "_Water")] if open_sea["rest"] else []) + [(base + "_sea", stem + "_Sea")]
            for part, part_package in parts:
                center, radius = playable_area(a.placement) if a.placement else (None, None)
                before, after, center, radius = refine_file(part + ".gltf", part + "_dense.gltf",
                                                            a.water_near, a.water_growth, center, radius)
                print(f"water: {before} -> {after} triangle(s), {a.water_near} m within {radius:.0f} m "
                      f"of ({center[0]:.0f}, {center[1]:.0f})")
                # Shore distance and sea-floor depth per vertex, for M_CE_Ocean's
                # swell damping and shore waves; the first mesh is the terrain.
                sea, _, shallow, n = bake_shore(part + "_dense.gltf", jobs[0][0], heightfield=a.heightfield)
                surface = "local water elevations / master terrain" if sea is None else f"sea level {sea:.2f} m"
                print(f"water: shore baked, {surface}, {shallow} of {n} vertices over < 3 m of water")
                water_jobs.append([part + "_dense.gltf", "basicshapes/cube", part_package])
    jobs = append_native_detail_jobs(jobs, water_jobs, a.native_detail)
    bsp_by_package = {}
    opaque_packages = {jobs[0][2]} if jobs else set()
    if a.split_bsp:
        jobs, bsp_by_package, opaque_packages = split_multi_bsp_jobs(jobs)
        for sub_pkg, bsp_idx in bsp_by_package.items():
            base_pkg = re.sub(r"_BSP\d+$", "", sub_pkg)
            if base_pkg in seas and sub_pkg not in seas:
                seas[sub_pkg] = seas[base_pkg]
    instances = []
    instance_folder = a.instance_root or f"{jobs[0][2].rsplit('/', 1)[0]}/{machine_instances.FOLDER}"

    for k, (gltf, donor, package) in enumerate(jobs):
        is_opaque = package in opaque_packages
        leaf = package.rsplit("/", 1)[-1]
        uasset = os.path.join(a.out, f"{leaf}.uasset")
        with open(gltf, encoding="utf-8") as fh:
            doc = json.load(fh)
        if not is_opaque and not any(m.get("primitives") for m in doc.get("meshes", [])):
            # An indoor map (Chill Out) has no sky, a map without glass or
            # teleporter fields no translucent pieces: no mesh to build.
            print(f"{leaf}: {os.path.basename(gltf)} is empty, skipped")
            continue
        names = [m["name"] for m in doc.get("materials", [])]
        slot_names = [n for n in names if n.lower() + "$" in by_pattern]
        slots = [by_pattern[n.lower() + "$"] for n in slot_names]
        # Breakable glass sheets (split_breakable_glass.py): each sheet's
        # slots and box, which the level loader hides when the game breaks it.
        sheets = {}
        for m in doc.get("materials", []):
            b = m.get("extras", {}).get("halo", {}).get("breakable")
            if b and m["name"] in slot_names:
                sheet = sheets.setdefault(b["sheet"], {"sheet": b["sheet"], "instance": b["instance"], "set": b["set"],
                                                        "min": b["min"], "max": b["max"], "slots": []})
                if "panes" in b:
                    sheet["panes"] = b["panes"]
                sheet["slots"].append(slot_names.index(m["name"]) + (1 if is_opaque else 0))
        args = [exe("mesh_rewrite"), a.paks, donor, gltf, uasset, "--offset", a.offset, "--lightmap-uvs",
                "--rename", package]
        motion = gltf[: -len(".gltf")] + ".motion.json"
        door = gltf[: -len(".gltf")] + ".door.json"
        # A moving machine's part wears cooked instances in real slots
        # (machine_instances.py): no material for the loader to set.
        cooked = bool(a.machine_instances) and not is_opaque and (
            os.path.isfile(motion) or os.path.isfile(door) or package in a.machine_part)
        materials = []
        if is_opaque:
            args += ["--material", f"Terrain={a.fallback}=*"]
            materials.append(a.fallback + "." + a.fallback.rsplit("/", 1)[-1])
        for j, s in enumerate(slots):
            # On a non-opaque mesh the first section claims slot 0 ("*").
            pattern = s["pattern"] + ("|*" if not is_opaque and j == 0 else "")
            if cooked:
                target = machine_instances.slot(s["material"], instance_folder, leaf, j, instances)
            else:
                target = s["material"]["parent"]
                materials.append(s["material"])
            args += ["--material", f"s_{s['name']}={target}={pattern}"]
        if cooked:
            args.append("--asset-imports")
        # The slot list goes through a response file: hundreds of slots
        # (Coldsnap) pass Windows' 32K command line.
        rsp = os.path.join(a.out, f"{leaf}.args")
        with open(rsp, "w", encoding="utf-8") as f:
            f.write("\n".join(args[9:]) + "\n")
        log = subprocess.run(args[:9] + ["@" + rsp], cwd=a.repo, capture_output=True, text=True)
        with open(os.path.join(a.out, f"{leaf}.log"), "w", encoding="utf-8") as fh:
            fh.write(log.stdout + log.stderr)
        if log.returncode != 0 or "MISMATCH" in log.stdout:
            sys.exit(f"mesh_rewrite failed for {gltf}:\n{(log.stdout + log.stderr)[-2000:]}")
        for line in log.stdout.splitlines():
            if re.search(r"SPAWN|MATCHES|slot 0|renamed", line):
                print(line)
        m = re.search(r"SPAWN: location \(([-\d.]+), ([-\d.]+), ([-\d.]+)\) cm, uniform scale ([\d.]+)", log.stdout)
        x, y, z, sc = map(float, m.groups())
        added += ["--package", f"{package}={uasset}"]
        entry = {"id": f"{a.name}_terrain" + (f"_{k}" if k else ""),
                 "mesh": f"{package}.{leaf}",
                 "pos": [x, y, z], "scale": [sc, sc, sc], "materials": materials,
                 # Existing meshes retain their baked-lightmap behavior. The
                 # optional facility detail bypassed that bake and requests
                 # the actor's real shadows; validate cost/quality in game.
                 "cast_shadow": cast_shadow_for_job(package, a.native_detail)}
        if sheets:
            entry["breakables"] = [sheets[s] for s in sorted(sheets)]
        if os.path.isfile(motion):
            # A turning machine (merge_ce_scene.py --machines): the level
            # loader turns it about its pivot by the keys.
            with open(motion, encoding="utf-8") as fh:
                entry["motion"] = json.load(fh)
        if os.path.isfile(door):
            # A moving Halo 2 machine's part (merge_ce_scene.py --doors): an
            # id of its own, which gen_ce_level.py --doors names in the
            # level's `doors` for the loader to attach to its machine.
            with open(door, encoding="utf-8") as fh:
                part = json.load(fh)
            # Even cooked instances need the slot number and object
            # input for the lights driven by a moving device.
            glow_slots = [{"slot": j, "input": curve["input"]} for j, slot in enumerate(slots)
                          if slot["material"].get("h2_prop_glow")
                          and (curve := slot["material"].get("h2_glow")) and curve.get("input")]
            if glow_slots:
                part["glow_slots"] = glow_slots
            entry["door_part"] = part
            entry["id"] = f"{a.name}_door{part['entry']}_{leaf.lower()}"
        if package in bsp_by_package:
            entry["bsp_index"] = bsp_by_package[package]
        if re.search(r"_Sky(?:_BSP\d+)?$", leaf):
            # Drawn before every other translucent thing, as CE's sky is.
            entry["sort_priority"] = -100
        elif re.search(r"_(?:Water|Sea)(?:_BSP\d+)?$", leaf):
            entry["sort_priority"] = WATER_SORT_PRIORITY
        if package in seas:
            entry["flux_sea"] = seas[package]
        entries.append(entry)

    po = subprocess.run([exe("package_add"), a.paks, a.out, "--name", a.container] + added,
                        capture_output=True, text=True)
    print(po.stdout.strip())
    if po.returncode != 0:
        sys.exit(f"package_add failed:\n{po.stderr[-2000:]}")
    with open(os.path.join(a.out, "terrain.json"), "w", encoding="utf-8") as fh:
        json.dump(entries, fh, indent=2)
    if a.machine_instances:
        machine_instances.plan(instance_folder, instances, a.machine_instances)
    print(f"{len(entries)} terrain mesh(es) in {a.container} -> {os.path.join(a.out, 'terrain.json')}")


if __name__ == "__main__":
    main()
