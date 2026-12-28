#!/usr/bin/env python3
"""Add a staged CE map's scenery collision to its BSP collision.

    merge_ce_collision.py <staging dir> <out collision.json>

CE scenery (rocks, trees) collides through each object's own collision model;
a converted map has no Blam scenery to carry one, so the triangles are added
to the structure BSP's collision instead. Every scenery placement with a
staged collision model (`collision/*.json`, object space, world units) has its
triangles moved to the placement and appended as standalone surfaces: one
plane, one three-edge ring and three vertices each, marked two-sided, with a
material from that triangle's surface_materials entry. A triangle without a
material uses the scenery's name (SCENERY_MATERIALS).

Ground shaders that paint grass into sand per pixel are split: their surfaces
over grass get a grass material of their own (split_blended_ground). Every
material ends up in the output's `materials`, with the CE `material_type` or a
`game_material` that `mjolnir level collision` turns into the game's own.

No BSP leaf references them here. `mjolnir level collision --own-bsp` puts
them into the BSP tree (blam_sbsp::scenery: the leaves they pass through are
split on their planes), so queries that walk the tree, projectiles among
them, meet them, and compiles the structure's Havok MOPP with one key per
collision surface, so players and vehicles stand on and run into them.

Writes `<out>.json` and the `.bin` it names, in the staging's own layout.
"""
import json
import math
import os
import struct
import sys

ORDER_DEFAULT = ["bsp3d_nodes", "planes", "leaves", "bsp2d_references", "bsp2d_nodes", "surfaces", "edges", "vertices"]
FORMATS = {
    "bsp3d_nodes": "<iii", "planes": "<ffff", "leaves": "<Hhi", "bsp2d_references": "<ii",
    "bsp2d_nodes": "<fffii", "surfaces": "<iiBbh", "edges": "<iiiiii", "vertices": "<fffi",
}
TWO_SIDED = 1
INVISIBLE = 2


def ce_rotation(yaw, pitch, roll):
    cy, sy, cp, sp, cr, sr = math.cos(yaw), math.sin(yaw), math.cos(pitch), math.sin(pitch), math.cos(roll), math.sin(roll)
    # CE object rotation, row-major: yaw about z, then pitch and roll about
    # the world's y and x axes (merge_ce_scene.py ce_rotation, which the
    # render geometry uses: the two must agree).
    rz = [[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]]
    ry = [[cp, 0, -sp], [0, 1, 0], [sp, 0, cp]]
    rx = [[1, 0, 0], [0, cr, -sr], [0, sr, cr]]

    def mul(a, b):
        return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return mul(mul(rx, ry), rz)


# Scenery collision models carry no shader, so their material is picked by
# name: what a footstep or a bullet should sound and look like on it. The
# Covenant shield (c_field_generator) takes the Jackal shield's material: an
# energy shield made to stop small-arms fire, where energy_hologram (CE's
# "force field" type) is the hologram decoy's. Not yet confirmed in game.
SCENERY_MATERIALS = [(("field_generator", "shield", "barrier", "holo"), "energy_shield_thick_cov_jackal"),
                     (("glass", "window", "pane"), "brittle_glass"),
                     (("ice", "icicle", "glacier"), "hard_terrain_ice"),
                     (("snow",), "soft_terrain_snow"),
                     (("rock", "boulder", "stone", "cliff"), "hard_terrain_stone"),
                     (("tree", "log", "stump", "wood", "branch", "pallet", "plank"), "tough_organic_wood"),
                     (("plant", "bush", "shrub", "grass", "fern", "leaf", "vine"), "soft_organic_plant"),
                     (("metal", "steel", "crate", "barrel", "coil", "forerunner", "cov",
                       "panel", "door", "gate", "bridge", "console", "terminal", "keypad",
                       "machine", "cannon", "lift", "tower", "pillar", "antenna", "dish",
                       "generator"), "hard_metal_thick"),
                     (("sand",), "tough_terrain_sand"),
                     (("dirt", "mud", "soil"), "tough_terrain_dirt")]


def add_material(materials, game_material, shader_path):
    for m in materials:
        if m.get("game_material") == game_material and m.get("shader_path") == shader_path:
            return m["index"]
    index = len(materials)
    materials.append({"index": index, "shader_class": "", "shader_path": shader_path,
                      "datum": 4294967295, "material_type": None, "game_material": game_material})
    return index


def scenery_material(materials, asset):
    name = asset.replace("\\", "/").lower()
    for words, game in SCENERY_MATERIALS:
        if any(w in name for w in words):
            return add_material(materials, game, "scenery " + game)
    return add_material(materials, "hard_terrain_stone", "scenery hard_terrain_stone")


def surface_points(s, surfaces, edges, vertices):
    """A surface's vertices, walked round its edge ring."""
    pts, e, first = [], surfaces[s][1], surfaces[s][1]
    for _ in range(64):
        start, end, forward, reverse, left, _right = edges[e]
        if left == s:
            pts.append(vertices[start][:3])
            e = forward
        else:
            pts.append(vertices[end][:3])
            e = reverse
        if e == first or e < 0:
            break
    return pts


def split_blended_ground(staging, materials, surfaces, edges, vertices, base_idx=0):
    """CE's ground shaders paint grass into sand (or dirt) per pixel: a blended
    shader takes its secondary detail map where the base map's alpha is low.
    A collision surface has one material, so each surface of such a shader
    whose secondary detail is grass is moved to a grass copy of its material
    when the base alpha under it is mostly low. Sampled through the render
    geometry: the surface's points are found on the shader's own triangles and
    the base map is read at their UVs."""
    try:
        import numpy as np
        from PIL import Image
    except ImportError:
        return {}
    with open(os.path.join(staging, "materials.json"), encoding="utf-8") as _fh:
        shaders = json.load(_fh)
    by_path = {m["shader"].get("tag_path", "").lower(): m for m in shaders.values() if isinstance(m, dict) and "shader" in m}
    targets = {}
    for m in materials:
        sh = by_path.get(m.get("shader_path", "").lower())
        if not sh or m.get("game_material"):
            continue
        s = sh["shader"]
        detail = s.get("detail") or {}
        if s.get("shader_type", 0) >= 1 and "grass" in (detail.get("secondary") or "").lower() \
                and s.get("base_map_has_alpha") and s.get("base_map"):
            targets[m["index"]] = (sh, os.path.basename(s["base_map"]))
    if not targets:
        return {}

    gl_path = os.path.join(staging, "bsp", f"bsp_{base_idx}.gltf")
    if not os.path.exists(gl_path):
        gl_path = os.path.join(staging, "bsp", "bsp_0.gltf")
    if not os.path.exists(gl_path):
        return {}
    with open(gl_path, encoding="utf-8") as _fh:
        g = json.load(_fh)
    bufs = []
    for b in g["buffers"]:
        with open(os.path.join(os.path.dirname(gl_path), b["uri"]), "rb") as _fh:
            bufs.append(_fh.read())

    def acc(i):
        a = g["accessors"][i]
        bv = g["bufferViews"][a["bufferView"]]
        n = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[a["type"]]
        dt = {5126: "f4", 5125: "u4", 5123: "u2"}[a["componentType"]]
        arr = np.frombuffer(bufs[bv["buffer"]], dtype=dt, count=a["count"] * n,
                            offset=bv.get("byteOffset", 0) + a.get("byteOffset", 0))
        return arr.reshape(-1, n) if n > 1 else arr

    names = [m["name"] for m in g["materials"]]
    out = {}
    for ce_index, (sh, base_file) in targets.items():
        key = sh["shader"]["tag_path"].replace("\\", "_").replace(" ", "_").lower()
        tris, uvs = [], []
        for mesh in g["meshes"]:
            for p in mesh["primitives"]:
                if names[p["material"]].split("__lm")[0].lower() != key:
                    continue
                pos = acc(p["attributes"]["POSITION"]).astype(np.float64)
                # glTF (x, y up, z) metres -> CE world units (x, -z, y).
                ce = np.stack([pos[:, 0], -pos[:, 2], pos[:, 1]], axis=1) / 3.048
                idx = acc(p["indices"]).astype(np.int64).reshape(-1, 3)
                tris.append(ce[idx])
                uvs.append(acc(p["attributes"]["TEXCOORD_0"]).astype(np.float64)[idx])
        if not tris:
            continue
        T, U = np.concatenate(tris), np.concatenate(uvs)
        alpha = np.asarray(Image.open(os.path.join(staging, "textures", base_file)).convert("RGBA"))[..., 3]
        h, w = alpha.shape
        a0, e1, e2 = T[:, 0, :2], T[:, 1, :2] - T[:, 0, :2], T[:, 2, :2] - T[:, 0, :2]
        den = e1[:, 0] * e2[:, 1] - e1[:, 1] * e2[:, 0]
        ok = np.abs(den) > 1e-12

        def grass_at(pt):
            d = pt[:2] - a0
            with np.errstate(divide="ignore", invalid="ignore"):
                u = (d[:, 0] * e2[:, 1] - d[:, 1] * e2[:, 0]) / den
                v = (e1[:, 0] * d[:, 1] - e1[:, 1] * d[:, 0]) / den
            inside = ok & (u >= -1e-4) & (v >= -1e-4) & (u + v <= 1 + 1e-4)
            if not inside.any():
                return None
            zs = T[:, 0, 2] + u * (T[:, 1, 2] - T[:, 0, 2]) + v * (T[:, 2, 2] - T[:, 0, 2])
            cand = np.where(inside)[0]
            k = cand[np.argmin(np.abs(zs[cand] - pt[2]))]
            uv = U[k, 0] + u[k] * (U[k, 1] - U[k, 0]) + v[k] * (U[k, 2] - U[k, 0])
            x = int(np.floor((uv[0] % 1.0) * w)) % w
            y = int(np.floor((uv[1] % 1.0) * h)) % h
            return alpha[y, x] < 128

        grass_index = None
        grass, total = 0, 0
        for si, s in enumerate(surfaces):
            if s[4] != ce_index:
                continue
            pts = np.array(surface_points(si, surfaces, edges, vertices), dtype=np.float64)
            if len(pts) < 3:
                continue
            c = pts.mean(axis=0)
            votes = [grass_at(p) for p in [c] + [(c + q) / 2 for q in pts]]
            votes = [v for v in votes if v is not None]
            total += 1
            if votes and sum(votes) * 2 > len(votes):
                if grass_index is None:
                    grass_index = add_material(materials, "tough_terrain_grass", sh["shader"]["tag_path"])
                surfaces[si] = s[:4] + (grass_index,)
                grass += 1
        out[sh["shader"]["tag_path"]] = (grass, total)
    return out


def active_bsp_indices(staging, override=None):
    """Return active BSP indices from `--bsps` or `zone_sets.json` initial zone set."""
    bsp_dir = os.path.join(staging, "bsp")
    if override:
        indices = []
        for tok in str(override).split(","):
            tok = tok.strip()
            if not tok:
                continue
            idx = int(tok)
            if idx not in indices and os.path.exists(os.path.join(bsp_dir, f"collision_{idx}.json")):
                indices.append(idx)
        return indices or [0]

    zs_path = os.path.join(staging, "zone_sets.json")
    if os.path.exists(zs_path):
        try:
            with open(zs_path, encoding="utf-8") as _fh:
                doc = json.load(_fh)
        except (OSError, ValueError):
            doc = {}
        sets = doc.get("zone_sets") or []
        init_idx = doc.get("initial_zone_set", 0)
        chosen = next((z for z in sets if isinstance(z, dict) and z.get("index") == init_idx), None)
        if chosen is None and sets:
            chosen = sets[0]
        raw = []
        if isinstance(chosen, dict):
            if chosen.get("bsp_indices"):
                raw = [int(i) for i in chosen["bsp_indices"]]
            elif chosen.get("bsp_mask") is not None:
                mask = int(chosen["bsp_mask"])
                count = len(doc.get("bsps") or []) or 64
                raw = [i for i in range(count) if (mask >> i) & 1]
        active = [i for i in dict.fromkeys(raw) if os.path.exists(os.path.join(bsp_dir, f"collision_{i}.json"))]
        if active:
            return active
    return [0]


def load_collision_arrays(staging, json_path):
    """Load decoded collision arrays and metadata from a staged `collision_{i}.json` + `.bin`."""
    with open(json_path, encoding="utf-8") as _fh:
        meta = json.load(_fh)
    order = meta.get("array_order") or ORDER_DEFAULT
    if isinstance(order, int):
        order = ORDER_DEFAULT
    with open(os.path.join(staging, meta["bin"]), "rb") as _fh:
        data = _fh.read()
    arrays, at = {}, 0
    for name in order:
        (count,) = struct.unpack_from("<I", data, at)
        at += 4
        fmt = FORMATS[name]
        size = struct.calcsize(fmt)
        arrays[name] = [struct.unpack_from(fmt, data, at + i * size) for i in range(count)]
        at += count * size
    return meta, order, arrays


def main():
    staging, out = sys.argv[1:3]
    bsps_arg = sys.argv[sys.argv.index("--bsps") + 1] if "--bsps" in sys.argv else None
    # --skip-entries / --extra (tools/level/b30_collision.py's output): the
    # placements whose CE collision an upgraded map replaced, and the
    # triangles (CE world units) of what replaced them.
    extra = None
    if "--extra" in sys.argv:
        with open(sys.argv[sys.argv.index("--extra") + 1], encoding="utf-8") as _fh:
            extra = json.load(_fh)
    skip = set(extra.get("skip_entries", [])) if extra else set()
    # --sim-machines <machines.json>: Halo 2's turning parts made machines of
    # the simulation's own (tools/level/h2_machines.py), whose collision
    # turns with them; at rest in the BSP it would stand where the part only
    # sometimes is. A part whose machine has no collision of its own keeps
    # the BSP's.
    if "--sim-machines" in sys.argv:
        with open(sys.argv[sys.argv.index("--sim-machines") + 1], encoding="utf-8") as _fh:
            machines = json.load(_fh)
        with open(os.path.join(staging, "placement.json"), encoding="utf-8") as _fh:
            placement = json.load(_fh)
        skip |= {n for n, e in enumerate(placement["entries"]) if e.get("h2_motion") and machines.get(e.get("asset"), {}).get("collision")}
    bsp_indices = active_bsp_indices(staging, bsps_arg)
    base_idx = bsp_indices[0] if 0 not in bsp_indices else 0
    src_json = os.path.join(staging, "bsp", f"collision_{base_idx}.json")
    meta, order, arrays = load_collision_arrays(staging, src_json)

    with open(os.path.join(staging, "placement.json"), encoding="utf-8") as _fh:
        placement = json.load(_fh)
    # Placed as merge_ce_scene.py places them (ce_seat.py).
    from ce_seat import seat
    seat(placement, staging, log=lambda *_: None)
    planes, surfaces, edges, vertices = arrays["planes"], arrays["surfaces"], arrays["edges"], arrays["vertices"]
    materials = meta.setdefault("materials", [])
    split = split_blended_ground(staging, materials, surfaces, edges, vertices, base_idx=base_idx)

    def triangle_plane(tri):
        a, b, c = tri
        u = [b[k] - a[k] for k in range(3)]
        v = [c[k] - a[k] for k in range(3)]
        n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        length = math.sqrt(sum(x * x for x in n))
        if length < 1e-9:
            return None
        n = [x / length for x in n]
        return n[0], n[1], n[2], sum(n[k] * a[k] for k in range(3))

    def add_triangle_raw(tri, mat_idx, flags=TWO_SIDED, plane=None):
        if plane is None:
            plane = triangle_plane(tri)
            if plane is None:
                return False
        planes.append(plane)
        surface = len(surfaces)
        v0, e0 = len(vertices), len(edges)
        for j in range(3):
            vertices.append((tri[j][0], tri[j][1], tri[j][2], e0 + j))
        for j in range(3):
            # A ring walked from the surface's left, with nothing on the right.
            edges.append((v0 + j, v0 + (j + 1) % 3, e0 + (j + 1) % 3, -1, surface, -1))
        surfaces.append((len(planes) - 1, e0, flags, -1, mat_idx))
        return True

    cache, added, objects = {}, 0, 0
    # The BSP builder gives each run its own instances. Ordinary surfaces
    # and remaster replacements precede both at the end of the merged BSP.
    separate = {"physics_only": [], "ray_only": []}
    for n, e in enumerate(placement["entries"]):
        if (e.get("kind") not in ("scenery", "crate", "control", "machine")
                or e.get("h2_door") is not None or not e.get("collision") or n in skip):
            continue
        path = os.path.join(staging, e["collision"])
        if path not in cache:
            with open(path, encoding="utf-8") as _fh:
                cdoc = json.load(_fh)
            mode = cdoc.get("collision_mode") if meta.get("source_layout") == "h2_mcc" else None
            if mode is not None and mode not in separate:
                raise ValueError(f"unknown collision_mode {mode!r} in {path}")
            cache[path] = (cdoc["triangles"], cdoc.get("surface_flags") or [], cdoc.get("surface_materials") or [], mode)
        flat, surf_flags, surf_materials, mode = cache[path]
        r = ce_rotation(*e.get("rot", [0, 0, 0]))
        t = e["pos"]
        sc = float(e.get("scale") or 1.0)
        if not (math.isfinite(sc) and sc > 0.01 and sc < 100.0):
            sc = 1.0
        for tri_idx, i in enumerate(range(0, len(flat), 9)):
            tri = []
            for j in range(3):
                x, y, z = (c * sc for c in flat[i + 3 * j: i + 3 * j + 3])
                tri.append([r[k][0] * x + r[k][1] * y + r[k][2] * z + t[k] for k in range(3)])
            plane = triangle_plane(tri)
            if plane is None:
                continue
            # Use the source index even if a preceding triangle was degenerate.
            s_flag = (int(surf_flags[tri_idx]) & 0x0F) | TWO_SIDED if tri_idx < len(surf_flags) else TWO_SIDED
            game = surf_materials[tri_idx] if tri_idx < len(surf_materials) else None
            if mode == "physics_only":
                s_flag |= INVISIBLE
                game = "default_material"
            mat = add_material(materials, game, "scenery " + game) if game else scenery_material(materials, e.get("asset", ""))
            if mode:
                separate[mode].append((tri, mat, s_flag, plane))
            else:
                added += add_triangle_raw(tri, mat, s_flag, plane)
        objects += 1

    def add_triangle(tri, material):
        return add_triangle_raw(tri, add_material(materials, material, "scenery " + material), TWO_SIDED)

    extra_bsp_added, extra_bsp_count = 0, 0
    for bsp_idx in bsp_indices:
        if bsp_idx == base_idx:
            continue
        sub_json = os.path.join(staging, "bsp", f"collision_{bsp_idx}.json")
        if not os.path.exists(sub_json):
            continue
        sub_meta, _, sub_arrays = load_collision_arrays(staging, sub_json)
        sub_surfaces = sub_arrays.get("surfaces") or []
        if not sub_surfaces:
            print(f"  note: skipping empty BSP {bsp_idx} collision (0 surfaces)")
            continue
        extra_bsp_count += 1
        sub_edges = sub_arrays["edges"]
        sub_vertices = sub_arrays["vertices"]
        sub_mats = sub_meta.get("materials") or []
        for s_idx, surf in enumerate(sub_surfaces):
            pts = surface_points(s_idx, sub_surfaces, sub_edges, sub_vertices)
            if len(pts) < 3:
                continue
            src_mat_idx = surf[4]
            if 0 <= src_mat_idx < len(sub_mats):
                sm = sub_mats[src_mat_idx]
                gm = sm.get("game_material") or "hard_terrain_stone"
                sp = sm.get("shader_path") or f"bsp{bsp_idx}_mat_{src_mat_idx}"
                dst_mat_idx = add_material(materials, gm, sp)
                if sm.get("material_type") is not None and materials[dst_mat_idx].get("material_type") is None:
                    materials[dst_mat_idx]["material_type"] = sm["material_type"]
            else:
                dst_mat_idx = add_material(materials, "hard_terrain_stone", f"bsp{bsp_idx}_default")
            flags = int(surf[2]) | TWO_SIDED
            for k in range(1, len(pts) - 1):
                if add_triangle_raw((pts[0], pts[k], pts[k + 1]), dst_mat_idx, flags):
                    extra_bsp_added += 1
    added += extra_bsp_added

    extra_added = 0
    if extra:
        for tri, material in zip(extra["triangles"], extra["materials"]):
            extra_added += add_triangle(tri, material)
        added += extra_added
        objects += int(extra.get("objects", 0))

    for triangles in separate.values():
        for row in triangles:
            added += add_triangle_raw(*row)

    blob = bytearray()
    for name in order:
        fmt = FORMATS[name]
        blob += struct.pack("<I", len(arrays[name]))
        for rec in arrays[name]:
            blob += struct.pack(fmt, *rec)
    bin_name = os.path.splitext(os.path.basename(out))[0] + ".bin"
    out_dir = os.path.dirname(os.path.abspath(out))
    os.makedirs(out_dir, exist_ok=True)
    with open(os.path.join(out_dir, bin_name), "wb") as _fh:
        _fh.write(blob)
    meta["bin"] = bin_name
    meta["counts"] = {name: len(arrays[name]) for name in order}
    # A staging may arrive with a tail of its own (Halo 2's instanced
    # geometry, mjolnir cache stage): this script's surfaces follow it, so
    # the tail grows rather than restarting. CE stagings carry none.
    prior = meta.get("scenery_surfaces") or {}
    meta["scenery_surfaces"] = {"objects": objects + prior.get("objects", 0), "surfaces": added + prior.get("surfaces", 0),
                                "note": "standalone surfaces after the BSP's own; mjolnir level collision links them into the tree"}
    for mode, triangles in separate.items():
        if triangles:
            meta["scenery_surfaces"][mode] = len(triangles)
    with open(out, "w", encoding="utf-8") as _fh:
        json.dump(meta, _fh, indent=1)
    print(f"{objects} scenery placement(s), {len(skip)} replaced, {extra_bsp_count} extra BSP(s) ({extra_bsp_added} tris): "
          f"{added} collision surface(s) added ({extra_added} for the replacements) -> {out}")
    for name, (grass, total) in split.items():
        print(f"  {name}: {grass} of {total} surface(s) are grass")


if __name__ == "__main__":
    main()
