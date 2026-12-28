#!/usr/bin/env python3
"""Unit tests for Wave D multi-BSP scene merge, collision merge, and zone-set level export."""
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest

import numpy as np
from PIL import Image

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import ce_material_spec
import gen_ce_level
import merge_ce_collision
import merge_ce_scene


def _write_gltf(path, bin_name, positions, normals, uv0, uv1, inc, indices, mat_name, mat_extras):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    blob = bytearray()
    views = []
    accessors = []

    def add(arr, typ, comp, target=None):
        arr = np.ascontiguousarray(arr)
        while len(blob) % 4:
            blob.append(0)
        off = len(blob)
        blob.extend(arr.tobytes())
        v = {"buffer": 0, "byteOffset": off, "byteLength": arr.nbytes}
        if target:
            v["target"] = target
        views.append(v)
        acc = {"bufferView": len(views) - 1, "componentType": comp, "count": len(arr), "type": typ}
        if typ == "VEC3" and comp == 5126:
            acc["min"] = arr.min(axis=0).tolist()
            acc["max"] = arr.max(axis=0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    attrs = {
        "POSITION": add(positions.astype(np.float32), "VEC3", 5126, 34962),
        "NORMAL": add(normals.astype(np.float32), "VEC3", 5126, 34962),
        "TEXCOORD_0": add(uv0.astype(np.float32), "VEC2", 5126, 34962),
        "TEXCOORD_1": add(uv1.astype(np.float32), "VEC2", 5126, 34962),
        "_INCIDENT": add(inc.astype(np.float32), "VEC3", 5126, 34962),
    }
    idx_acc = add(indices.astype(np.uint32), "SCALAR", 5125, 34963)
    with open(os.path.join(os.path.dirname(path), bin_name), "wb") as f:
        f.write(blob)
    doc = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "bsp"}],
        "meshes": [{"name": "bsp", "primitives": [{"attributes": attrs, "indices": idx_acc, "material": 0, "mode": 4}]}],
        "materials": [{"name": mat_name, "extras": {"halo": mat_extras}}],
        "buffers": [{"uri": bin_name, "byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    with open(path, "w", encoding="utf-8") as f:
        json.dump(doc, f)


def _write_collision(staging, bsp_idx, triangles, materials):
    bsp_dir = os.path.join(staging, "bsp")
    os.makedirs(bsp_dir, exist_ok=True)
    planes, surfaces, edges, vertices = [], [], [], []
    for t_idx, (a, b, c) in enumerate(triangles):
        u = np.subtract(b, a)
        v = np.subtract(c, a)
        n = np.cross(u, v)
        n = n / max(float(np.linalg.norm(n)), 1e-9)
        plane = len(planes)
        planes.append((float(n[0]), float(n[1]), float(n[2]), float(np.dot(n, a))))
        v0 = len(vertices)
        e0 = len(edges)
        for j, pt in enumerate((a, b, c)):
            vertices.append((float(pt[0]), float(pt[1]), float(pt[2]), e0 + j))
        for j in range(3):
            edges.append((v0 + j, v0 + (j + 1) % 3, e0 + (j + 1) % 3, -1, t_idx, -1))
        surfaces.append((plane, e0, 1, -1, 0))
    arrays = {
        "bsp3d_nodes": [],
        "planes": planes,
        "leaves": [],
        "bsp2d_references": [],
        "bsp2d_nodes": [],
        "surfaces": surfaces,
        "edges": edges,
        "vertices": vertices,
    }
    blob = bytearray()
    for name in merge_ce_collision.ORDER_DEFAULT:
        fmt = merge_ce_collision.FORMATS[name]
        blob += struct.pack("<I", len(arrays[name]))
        for rec in arrays[name]:
            blob += struct.pack(fmt, *rec)
    bin_rel = f"bsp/collision_{bsp_idx}.bin"
    with open(os.path.join(staging, bin_rel), "wb") as f:
        f.write(blob)
    meta = {
        "bin": bin_rel,
        "array_order": merge_ce_collision.ORDER_DEFAULT,
        "counts": {name: len(arrays[name]) for name in merge_ce_collision.ORDER_DEFAULT},
        "materials": materials,
    }
    with open(os.path.join(bsp_dir, f"collision_{bsp_idx}.json"), "w", encoding="utf-8") as f:
        json.dump(meta, f)


class MultiBspPipelineTests(unittest.TestCase):
    def test_merge_collision_keeps_h2_body_and_shot_surfaces_separate(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_collision(tmp, 0, [], [])
            tri = [0, 0, 0, 1, 0, 0, 0, 1, 0]
            entries = [{"kind": "scenery", "asset": "panel", "pos": [x, 0, 0], "collision": f"{k}.json"}
                       for x, k in enumerate(["pad", "box", "solid", "box", "pad"])]
            docs = {
                "materials": {}, "placement": {"entries": entries},
                "solid": {"triangles": tri},
                "box": {"triangles": tri, "collision_mode": "physics_only"},
                "pad": {"triangles": [0] * 9 + tri, "collision_mode": "ray_only",
                        "surface_materials": ["unused", "hard_metal_thin"]},
                "extra": {"triangles": [[[7, 0, 0], [7, 1, 0], [7, 0, 1]]],
                          "materials": ["soft_organic_plant"], "skip_entries": [3]},
            }
            for name, doc in docs.items():
                with open(os.path.join(tmp, name + ".json"), "w", encoding="utf-8") as stream:
                    json.dump(doc, stream)
            source = os.path.join(tmp, "bsp", "collision_0.json")
            with open(source, encoding="utf-8") as stream:
                src = json.load(stream)
            for layout in ["h2_mcc", "h3_mcc", ""]:
                with open(source, "w", encoding="utf-8") as stream:
                    json.dump(dict(src, source_layout=layout), stream)
                out = os.path.join(tmp, "merged.json")
                subprocess.run([sys.executable, merge_ce_collision.__file__, tmp, out,
                                "--extra", os.path.join(tmp, "extra.json")], check=True, capture_output=True)
                meta, _, arrays = merge_ce_collision.load_collision_arrays(tmp, out)
                tail = meta["scenery_surfaces"]
                self.assertEqual(tail["surfaces"], 5)
                xs = [v[0] for v in arrays["vertices"][::3]]
                if layout == "h2_mcc":
                    self.assertEqual(xs, [2, 7, 1, 0, 4])
                    self.assertEqual((tail["physics_only"], tail["ray_only"]), (1, 2))
                    self.assertEqual([s[2] for s in arrays["surfaces"]], [1, 1, 3, 1, 1])
                    self.assertEqual([meta["materials"][s[4]]["game_material"] for s in arrays["surfaces"][2:]],
                                     ["default_material", "hard_metal_thin", "hard_metal_thin"])
                else:
                    self.assertEqual(xs, [0, 1, 2, 4, 7])
                    self.assertNotIn("physics_only", tail)
                    self.assertNotIn("ray_only", tail)
            with open(source, "w", encoding="utf-8") as stream:
                json.dump(dict(src, source_layout="h2_mcc"), stream)
            with open(os.path.join(tmp, "pad.json"), "w", encoding="utf-8") as stream:
                json.dump({"triangles": tri, "collision_mode": "unknown"}, stream)
            result = subprocess.run([sys.executable, merge_ce_collision.__file__, tmp, out],
                                    text=True, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("unknown collision_mode", result.stderr)

    def test_prop_materials_stay_with_source_triangles_across_degenerate_faces(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_collision(tmp, 0, [], [])
            tri = [0, 0, 0, 1, 0, 0, 0, 1, 0]
            prop = {"triangles": tri + [0] * 9 + tri * 3,
                    "surface_materials": ["hard_metal_thin", "brittle", "tough_inorganic_rubber", None],
                    "surface_flags": [0, 0, 4, 0, 0]}
            placement = {"entries": [{"kind": "scenery", "asset": "panel_truck", "pos": [0, 0, 0],
                                      "collision": "prop.json"}]}
            for name, doc in [("materials", {}), ("placement", placement), ("prop", prop)]:
                with open(os.path.join(tmp, name + ".json"), "w", encoding="utf-8") as f:
                    json.dump(doc, f)
            out = os.path.join(tmp, "collision_scene.json")
            subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_collision.py"), tmp, out],
                           capture_output=True, check=True)
            meta, _, arrays = merge_ce_collision.load_collision_arrays(tmp, out)
            surfaces = arrays["surfaces"]
            self.assertEqual([s[2] for s in surfaces], [1, 5, 1, 1])
            # A missing or null name alone falls back to the asset name ("pane").
            self.assertEqual([meta["materials"][s[4]]["game_material"] for s in surfaces],
                             ["hard_metal_thin", "tough_inorganic_rubber", "brittle_glass", "brittle_glass"])

    def test_merge_scene_respects_initial_zone_set_and_disambiguates_lightmaps(self):
        with tempfile.TemporaryDirectory() as tmp:
            tex_dir = os.path.join(tmp, "textures")
            os.makedirs(tex_dir, exist_ok=True)
            Image.new("RGB", (4, 4), (255, 0, 0)).save(os.path.join(tex_dir, "h4_lightmap_0.png"))
            Image.new("RGB", (4, 4), (0, 255, 0)).save(os.path.join(tex_dir, "h4_lightmap_2.png"))

            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as f:
                json.dump({"levels\\test\\wall": {"shader": {"shader_class": "senv", "base_map": "h4_lightmap_0.png"}}}, f)
            with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as f:
                json.dump({"entries": []}, f)
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "bsps": [{"index": 0}, {"index": 1}, {"index": 2}],
                    "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 0b101, "bsp_indices": [0, 2]}],
                    "initial_zone_set": 0,
                    "seams": [],
                }, f)

            pos0 = np.array([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]])
            pos1 = np.array([[50.0, 0.0, 0.0], [52.0, 0.0, 0.0], [50.0, 0.0, 2.0]])
            pos2 = np.array([[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [10.0, 0.0, 2.0]])
            nrm = np.array([[0.0, 1.0, 0.0]] * 3)
            uv = np.array([[0.5, 0.5]] * 3)
            idx = np.array([0, 1, 2])
            _write_gltf(os.path.join(tmp, "bsp", "bsp_0.gltf"), "bsp_0.bin", pos0, nrm, uv, uv, nrm, idx,
                        "wall__lm0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "h4_lightmap_0.png"})
            _write_gltf(os.path.join(tmp, "bsp", "bsp_1.gltf"), "bsp_1.bin", pos1, nrm, uv, uv, nrm, idx,
                        "hidden_wall__lm0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "h4_lightmap_0.png"})
            _write_gltf(os.path.join(tmp, "bsp", "bsp_2.gltf"), "bsp_2.bin", pos2, nrm, uv, uv, nrm, idx,
                        "wall__lm0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "h4_lightmap_2.png"})

            out_gltf = os.path.join(tmp, "scene.gltf")
            res = subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, out_gltf],
                                 capture_output=True, text=True, check=True)
            with open(out_gltf, encoding="utf-8") as _fh:
                doc = json.load(_fh)
            mat_names = [m["name"] for m in doc["materials"]]
            self.assertEqual(mat_names, ["wall__lm0", "wall__lm0__bsp2"], res.stdout)
            lm_textures = [m["extras"]["halo"]["lightmap_texture"] for m in doc["materials"]]
            self.assertEqual(lm_textures, ["h4_lightmap_0.png", "h4_lightmap_2.png"])
            self.assertEqual(doc["materials"][1]["extras"]["halo"]["bsp_index"], 2)

            g_out, buf_out = merge_ce_scene.load_gltf(out_gltf)
            prims = merge_ce_scene.primitives(g_out, buf_out)
            ground = merge_ce_scene.Ground(prims)
            hit0 = ground.sample(np.array([0.4, 1.0, 0.4]))
            hit2 = ground.sample(np.array([10.4, 1.0, 0.4]))
            self.assertEqual(hit0["page"], ("name", "h4_lightmap_0.png"))
            self.assertEqual(hit2["page"], ("name", "h4_lightmap_2.png"))

            standalone = ce_material_spec.default_bsp_scenes(tmp)
            self.assertEqual([os.path.basename(p) for p in standalone], ["bsp_0.gltf", "bsp_2.gltf"])

    def test_merge_collision_merges_active_bsps_and_skips_empty_vista(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as f:
                json.dump({}, f)
            with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as f:
                json.dump({"entries": []}, f)
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "bsps": [{"index": 0}, {"index": 1}, {"index": 2}, {"index": 3}],
                    "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 0b0111, "bsp_indices": [0, 1, 2]}],
                    "initial_zone_set": 0,
                    "seams": [],
                }, f)

            mat0 = [{"index": 0, "shader_class": "shad", "shader_path": "levels\\a\\floor", "datum": 1, "material_type": 0, "game_material": "hard_metal_thick"}]
            mat2 = [{"index": 0, "shader_class": "shad", "shader_path": "levels\\a\\shared_deck", "datum": 2, "material_type": 2, "game_material": "hard_terrain_stone"}]
            mat3 = [{"index": 0, "shader_class": "shad", "shader_path": "levels\\a\\hidden", "datum": 3, "material_type": 0, "game_material": "soft_organic_plant"}]
            _write_collision(tmp, 0, [([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])], mat0)
            _write_collision(tmp, 1, [], [])  # visual-only vista BSP
            _write_collision(tmp, 2, [([5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.0, 1.0, 0.0])], mat2)
            _write_collision(tmp, 3, [([9.0, 0.0, 0.0], [10.0, 0.0, 0.0], [9.0, 1.0, 0.0])], mat3)

            out_json = os.path.join(tmp, "collision_scene.json")
            res = subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_collision.py"), tmp, out_json],
                                 capture_output=True, text=True, check=True)
            with open(out_json, encoding="utf-8") as _fh:
                meta = json.load(_fh)
            self.assertEqual(meta["counts"]["surfaces"], 2, res.stdout)
            self.assertEqual(meta["scenery_surfaces"]["surfaces"], 1)
            shader_paths = [m["shader_path"] for m in meta["materials"]]
            self.assertIn("levels\\a\\shared_deck", shader_paths)
            self.assertNotIn("levels\\a\\hidden", shader_paths)

    def test_staged_zone_sets_converts_bsp_and_seam_bounds_to_cm(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "bsps": [{
                        "index": 0,
                        "tag_path": "levels\\test\\bsp0",
                        "world_mesh": "/Game/Maps/T/T_0",
                        "world_bounds": {"min": [-1.0, -2.0, 0.0], "max": [3.0, 4.0, 5.0], "units": "wu"},
                    }],
                    "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 1, "bsp_indices": [0]}],
                    "seams": [{
                        "index": 0, "name": "seam0", "from_zone": 0, "to_zone": 0,
                        "bounds_min": [0.0, 1.0, 0.0], "bounds_max": [1.0, 2.0, 1.0],
                    }],
                    "initial_zone_set": 0,
                }, f)

            to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
            zs = gen_ce_level.staged_zone_sets(tmp, to_ue)
            self.assertEqual(zs["bsps"][0]["world_mesh"], "/Game/Maps/T/T_0")
            self.assertEqual(zs["bsps"][0]["world_bounds_cm"]["min"], [-304.8, -1219.2, 0.0])
            self.assertEqual(zs["bsps"][0]["world_bounds_cm"]["max"], [914.4, 609.6, 1524.0])
            self.assertEqual(zs["seams"][0]["bounds_min_cm"], [0.0, -609.6, 0.0])

    def test_structure_chunks_caps_outer_cells_and_shadow_shell_clips_backdrop(self):
        with tempfile.TemporaryDirectory() as tmp:
            # Build 2 playable room triangles inside [0..10m] plus 100 outer mountain ring tris across +-20 km.
            pts = [
                [0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0],
                [4.0, 4.0, 0.0], [4.0, 4.0, 4.0], [8.0, 4.0, 0.0],
            ]
            nrms = [[0.0, 1.0, 0.0]] * 6
            idx_list = [0, 1, 2, 3, 4, 5]
            for gx in range(-20000, 20001, 4000):
                for gz in range(-20000, 20001, 4000):
                    if -500 <= gx <= 500 and -500 <= gz <= 500:
                        continue
                    b = len(pts)
                    pts.extend([[float(gx), 0.0, float(gz)], [float(gx + 50), 0.0, float(gz)], [float(gx), 0.0, float(gz + 50)]])
                    nrms.extend([[0.0, 1.0, 0.0]] * 3)
                    idx_list.extend([b, b + 1, b + 2])
            pos = np.asarray(pts, dtype=np.float32)
            nrm = np.asarray(nrms, dtype=np.float32)
            uv = np.zeros((len(pos), 2), dtype=np.float32)
            inc = np.tile([0.0, 1.0, 0.0], (len(pos), 1)).astype(np.float32)
            idx = np.asarray(idx_list, dtype=np.uint32)
            scene_gltf = os.path.join(tmp, "scene.gltf")
            _write_gltf(scene_gltf, "scene.bin", pos, nrm, uv, uv, inc, idx,
                        "mat0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "lm.png"})
            # Add valid TANGENT attribute needed by structure_chunks.py.
            with open(scene_gltf, encoding="utf-8") as _fh:
                gdoc = json.load(_fh)
            tan = np.tile([1.0, 0.0, 0.0, 1.0], (len(pos), 1)).astype(np.float32).tobytes()
            bpath = os.path.join(tmp, "scene.bin")
            with open(bpath, "ab") as bf:
                off = bf.tell()
                bf.write(tan)
            gdoc["buffers"][0]["byteLength"] += len(tan)
            gdoc["bufferViews"].append({"buffer": 0, "byteOffset": off, "byteLength": len(tan), "target": 34962})
            gdoc["accessors"].append({"bufferView": len(gdoc["bufferViews"]) - 1, "componentType": 5126, "count": len(pos), "type": "VEC4"})
            gdoc["meshes"][0]["primitives"][0]["attributes"]["TANGENT"] = len(gdoc["accessors"]) - 1
            with open(scene_gltf, "w", encoding="utf-8") as _fh:
                json.dump(gdoc, _fh)

            level_json = os.path.join(tmp, "test.level.json")
            with open(level_json, "w", encoding="utf-8") as _fh:
                json.dump({
                    "decor": [{
                        "id": "test_terrain",
                        "materials": [
                            "/Game/Fallback.Fallback",
                            {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment"},
                        ],
                    }],
                    "blam": {"player_starts": [{"pos": [200.0, -200.0, 50.0]}]},
                }, _fh)

            cells_dir = os.path.join(tmp, "lumen_cells")
            sc = subprocess.run(
                [sys.executable, os.path.join(HERE, "structure_chunks.py"), level_json, scene_gltf, cells_dir,
                 "--cell", "3000", "--outer-cell", "25000", "--max-outer-cells", "16", "--code", "TST"],
                capture_output=True, text=True, check=True,
            )
            cell_files = glob_cells = [f for f in os.listdir(cells_dir) if f.endswith(".json")]
            outer_files = [f for f in glob_cells if "_OX" in f]
            self.assertLessEqual(len(outer_files), 16, sc.stderr)
            kept_tris = 0
            for f in cell_files:
                with open(os.path.join(cells_dir, f), encoding="utf-8") as _fh:
                    kept_tris += len(json.load(_fh)["indices"]) // 3
            self.assertEqual(kept_tris, len(idx_list) // 3)

            shell_json = os.path.join(tmp, "shadow_shell.json")
            ss = subprocess.run(
                [sys.executable, os.path.join(HERE, "shadow_shell.py"), level_json, scene_gltf, shell_json],
                capture_output=True, text=True, check=True,
            )
            with open(shell_json, encoding="utf-8") as _fh:
                sh_doc = json.load(_fh)
            self.assertEqual(len(sh_doc["indices"]) // 3, 2, ss.stdout)

    def test_nonzero_initial_bsp_suffix_parity_and_multi_bsp_lightmap_sun(self):
        with tempfile.TemporaryDirectory() as tmp:
            tex_dir = os.path.join(tmp, "textures")
            os.makedirs(tex_dir, exist_ok=True)
            Image.new("RGB", (4, 4), (10, 200, 10)).save(os.path.join(tex_dir, "h4_lightmap_1.png"))
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump({"source": "halo4_mcc", "bsps": [
                    {"index": 0, "lightmap_pages": ["h4_lightmap_0.png"]},
                    {"index": 1, "lightmap_pages": ["h4_lightmap_1.png"]},
                ]}, fh)
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as fh:
                json.dump({"levels\\test\\wall": {"shader": {"shader_class": "senv", "base_map": "h4_lightmap_1.png", "detail": {}}}}, fh)
            with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as fh:
                json.dump({"entries": []}, fh)
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "bsps": [{"index": 0}, {"index": 1}],
                    "zone_sets": [{"index": 0, "name": "alt", "bsp_mask": 0b10, "bsp_indices": [1]}],
                    "initial_zone_set": 0,
                    "seams": [],
                }, fh)
            pos = np.array([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]])
            nrm = np.array([[0.0, 1.0, 0.0]] * 3)
            uv = np.array([[0.5, 0.5]] * 3)
            idx = np.array([0, 1, 2])
            _write_gltf(os.path.join(tmp, "bsp", "bsp_0.gltf"), "bsp_0.bin", pos, nrm, uv, uv, nrm, idx,
                        "wall__lm0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "h4_lightmap_0.png"})
            _write_gltf(os.path.join(tmp, "bsp", "bsp_1.gltf"), "bsp_1.bin", pos, nrm, uv, uv, nrm, idx,
                        "wall__lm0", {"material": "levels\\test\\wall", "lightmap_index": 0, "lightmap_texture": "h4_lightmap_1.png"})

            out_gltf = os.path.join(tmp, "scene.gltf")
            subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, out_gltf],
                           capture_output=True, text=True, check=True)
            with open(out_gltf, encoding="utf-8") as _fh:
                merged_doc = json.load(_fh)
            out_spec = os.path.join(tmp, "standalone.spec.json")
            old_argv = sys.argv
            try:
                sys.argv = ["ce_material_spec.py", tmp, "TST", out_spec]
                ce_material_spec.main()
            finally:
                sys.argv = old_argv
            with open(out_spec, encoding="utf-8") as _fh:
                spec_doc = json.load(_fh)
            self.assertEqual([m["name"] for m in merged_doc["materials"]], ["wall__lm0__bsp1"])
            self.assertEqual([m["name"] for m in spec_doc["materials"]], ["wall__lm0__bsp1"])

    def test_multi_bsp_lightmap_bake_and_lightmap_sun(self):
        repo_root = os.path.abspath(os.path.join(HERE, "..", ".."))
        bake_exe = os.path.join(repo_root, "target", "release", "examples", "lightmap_bake.exe")
        if not os.path.exists(bake_exe):
            bake_exe = os.path.join(repo_root, "target", "release", "examples", "lightmap_bake")
        with tempfile.TemporaryDirectory() as tmp:
            tex_dir = os.path.join(tmp, "textures")
            bake_dir = os.path.join(tmp, "bake")
            os.makedirs(tex_dir, exist_ok=True)
            os.makedirs(bake_dir, exist_ok=True)
            # Distinct per-BSP pages, both tagged with local __lm1 in their BSP glTFs.
            Image.new("RGB", (16, 16), (40, 40, 40)).save(os.path.join(tex_dir, "h4_lightmap_0.png"))
            lm1 = Image.new("RGB", (16, 16), (220, 220, 220))
            for y in range(16):
                for x in range(8):
                    lm1.putpixel((x, y), (30, 30, 30))
            lm1.save(os.path.join(tex_dir, "h4_lightmap_1.png"))
            # Synthetic bake for lightmap_sun test (G=0 left shadow, G=255 right sunlit)
            bk1 = Image.new("RGBA", (16, 16), (255, 255, 255, 255))
            for y in range(16):
                for x in range(8):
                    bk1.putpixel((x, y), (255, 0, 255, 255))
            bk1.save(os.path.join(bake_dir, "T_h4_lightmap_n1.png"))

            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump({"source": "halo4_mcc", "bsps": [
                    {"index": 0, "lightmap_pages": ["h4_lightmap_0.png"]},
                    {"index": 1, "lightmap_pages": ["h4_hidden.png"]},
                    {"index": 2, "lightmap_pages": ["h4_lightmap_1.png"]},
                ]}, fh)
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "bsps": [{"index": 0}, {"index": 1}, {"index": 2}],
                    "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 0b101, "bsp_indices": [0, 2]}],
                    "initial_zone_set": 0,
                    "seams": [],
                }, fh)
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as fh:
                json.dump({"levels\\test\\wall": {"shader": {"shader_class": "senv", "base_map": "h4_lightmap_0.png", "detail": {}}}}, fh)
            with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as fh:
                json.dump({"entries": []}, fh)

            # Build 60 vertices in left shadow and 60 in right sunlit on BSP 2 (__lm1__bsp2).
            nrm0 = np.array([[0.0, 1.0, 0.0]] * 3)
            uv0 = np.array([[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]])
            _write_gltf(os.path.join(tmp, "bsp", "bsp_0.gltf"), "bsp_0.bin",
                        np.array([[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 4.0]]),
                        nrm0, uv0, uv0, nrm0, np.array([0, 1, 2]),
                        "wall__lm1", {"material": "levels\\test\\wall", "lightmap_index": 1, "lightmap_texture": "h4_lightmap_0.png"})

            pts = []
            for t in range(40):
                x0 = 10.0 if t < 20 else 20.0
                z0 = float(t % 20)
                pts.extend([[x0, 0.0, z0], [x0 + 1.0, 0.0, z0], [x0, 0.0, z0 + 0.8]])
            pos2 = np.array(pts)
            uv2 = np.array([[0.25, 0.5]] * 60 + [[0.75, 0.5]] * 60)
            nrm2 = np.array([[0.0, 1.0, 0.0]] * 120)
            idx2 = np.arange(120)
            _write_gltf(os.path.join(tmp, "bsp", "bsp_2.gltf"), "bsp_2.bin",
                        pos2, nrm2, uv2, uv2, nrm2, idx2,
                        "wall__lm1", {"material": "levels\\test\\wall", "lightmap_index": 1, "lightmap_texture": "h4_lightmap_1.png"})

            out_gltf = os.path.join(tmp, "scene.gltf")
            subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, out_gltf],
                           capture_output=True, text=True, check=True)
            sun_info = gen_ce_level.lightmap_sun(out_gltf, tmp, bake_dir, sun=[0.0, 1.0, 0.0])
            self.assertIsNotNone(sun_info)
            self.assertIsNotNone(sun_info["levels"])
            self.assertLess(sun_info["levels"][0], 0.2)
            self.assertGreater(sun_info["levels"][1], 0.7)

            bake_out2 = os.path.join(tmp, "bake2")
            subprocess.run([
                bake_exe, out_gltf, os.path.join(tex_dir, "h4_lightmap_0.png"), bake_out2,
                "--pages", "h4_lightmap_0.png,h4_lightmap_1.png",
                "--ao-rays", "4", "--sky-rays", "4", "--sun-rays", "2", "--sun", "0,1,0",
            ], capture_output=True, text=True, check=True)
            self.assertTrue(os.path.exists(os.path.join(bake_out2, "T_h4_lightmap_n0.png")))
            self.assertTrue(os.path.exists(os.path.join(bake_out2, "T_h4_lightmap_n1.png")))

    def test_staged_zone_sets_seams_decor_linking_and_ai_encounters(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "zone_sets.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "bsps": [
                        {"index": 0, "tag_path": "levels\\b40\\b40_a", "world_bounds": {"min": [0, 0, 0], "max": [10, 10, 5]}},
                        {"index": 1, "tag_path": "levels\\b40\\b40_b", "world_bounds": {"min": [10, 0, 0], "max": [20, 10, 5]}},
                    ],
                    "zone_sets": [
                        {"index": 0, "name": "default", "bsp_mask": 1, "bsp_indices": [0]},
                        {"index": 1, "name": "bsp_1", "bsp_mask": 2, "bsp_indices": [1]},
                    ],
                    "initial_zone_set": 0,
                    "seams": [
                        {
                            "index": 0,
                            "name": "switch_0_to_1",
                            "trigger_volume": 0,
                            "from_zone": 0,
                            "to_zone": 1,
                            "bsp_a": 0,
                            "bsp_b": 1,
                            "bounds_min": [9.0, -2.0, 0.0],
                            "bounds_max": [11.0, 2.0, 3.0],
                        }
                    ],
                }, fh)
            decor = [
                {"id": "b40_terrain_0", "mesh": "/Game/MJOLNIR/Levels/b40/SM_b40_bsp0.SM_b40_bsp0", "bsp_index": 0},
                {"id": "b40_terrain_1", "mesh": "/Game/MJOLNIR/Levels/b40/SM_b40_bsp1.SM_b40_bsp1"},
                {"id": "b40_terrain_1_water", "mesh": "/Game/MJOLNIR/Levels/b40/SM_b40_bsp1_water.SM_b40_bsp1_water", "bsp_index": 1},
            ]
            to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
            yaw_ue = lambda r: round(-np.degrees(r[0]), 1)

            zs = gen_ce_level.staged_zone_sets(tmp, to_ue, decor=decor)
            self.assertIsNotNone(zs)
            self.assertEqual(zs["bsps"][0]["decor_mesh"], "SM_b40_bsp0")
            self.assertEqual(zs["bsps"][0]["decor_meshes"], ["SM_b40_bsp0", "b40_terrain_0"])
            self.assertEqual(zs["bsps"][1]["decor_mesh"], "SM_b40_bsp1")
            self.assertEqual(zs["bsps"][1]["decor_meshes"], [
                "SM_b40_bsp1", "b40_terrain_1", "SM_b40_bsp1_water", "b40_terrain_1_water"
            ])
            seam = zs["seams"][0]
            self.assertEqual(seam["from_zone"], 0)
            self.assertEqual(seam["to_zone"], 1)
            self.assertEqual(seam["bounds_min_cm"], [2743.2, -609.6, 0.0])
            self.assertEqual(seam["bounds_max_cm"], [3352.8, 609.6, 914.4])
            self.assertEqual(seam["bounds_min_wu"], [9.0, -2.0, 0.0])

            with open(os.path.join(tmp, "ai_squads.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "engine": "halo1",
                    "map_name": "b40",
                    "characters": [{"index": 0, "tag_path": "characters\\elite\\elite", "display_name": "elite"}],
                    "squad_groups": [{"index": 0, "name": "grp0", "parent_index": -1, "initial_orders": 0}],
                    "squads": [{"index": 0, "name": "sq0", "spawn_points": [[1.0, 2.0, 0.5]]}],
                    "zones": [{
                        "index": 0,
                        "name": "enc0",
                        "areas": [{"index": 0, "name": "a0", "center": [2.0, -1.0, 0.0], "radius": 3.0}],
                        "firing_positions": [{"position": [4.0, 1.0, 0.0], "facing_rad": [np.pi / 2, 0.0]}],
                    }],
                    "objectives": [],
                    "point_sets": [{"index": 0, "name": "ps0", "bsp_index": 0, "points": [[0.0, 1.0, 2.0]], "point_names": ["p0"]}],
                }, fh)
            ai_out = gen_ce_level.staged_ai_encounters(tmp, to_ue, yaw_ue)
            self.assertIsNotNone(ai_out)
            self.assertEqual(ai_out["units"], "ue_cm")
            self.assertEqual(ai_out["squads"][0]["spawn_points"], [[304.8, -609.6, 152.4]])
            self.assertEqual(ai_out["zones"][0]["areas"][0]["center"], [609.6, 304.8, 0.0])
            self.assertAlmostEqual(ai_out["zones"][0]["areas"][0]["radius_cm"], 914.4, places=1)
            self.assertEqual(ai_out["zones"][0]["firing_positions"][0]["position"], [1219.2, -304.8, 0.0])
            self.assertEqual(ai_out["zones"][0]["firing_positions"][0]["yaw_deg"], -90.0)
            self.assertEqual(ai_out["point_sets"][0]["points"], [[0.0, -304.8, 609.6]])

    def test_split_multi_bsp_terrain_jobs(self):
        import build_terrain_meshes
        with tempfile.TemporaryDirectory() as tmp:
            scene = os.path.join(tmp, "scene.gltf")
            water = os.path.join(tmp, "scene_water.gltf")
            with open(scene, "w", encoding="utf-8") as fh:
                json.dump({
                    "asset": {"version": "2.0"},
                    "meshes": [{"primitives": [
                        {"material": 0, "mode": 4},
                        {"material": 1, "mode": 4},
                        {"material": 2, "mode": 4},
                    ]}],
                    "materials": [
                        {"name": "mat_bsp0_untagged", "extras": {"halo": {"shader_class": "senv"}}},
                        {"name": "mat_scenery_untagged", "extras": {"halo": {}}},
                        {"name": "mat_bsp2", "extras": {"halo": {"bsp_index": 2}}},
                    ],
                }, fh)
            with open(water, "w", encoding="utf-8") as fh:
                json.dump({
                    "asset": {"version": "2.0"},
                    "meshes": [{"primitives": [{"material": 0, "mode": 4}, {"material": 1, "mode": 4}]}],
                    "materials": [
                        {"name": "w0", "extras": {"halo": {"bsp_index": 0}}},
                        {"name": "w2", "extras": {"halo": {"bsp_index": 2}}},
                    ],
                }, fh)
            jobs, by_pkg, opaque_pkgs = build_terrain_meshes.split_multi_bsp_jobs([
                [scene, "cube", "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain"],
                [water, "cube", "/Game/MJOLNIR/Levels/b40/SM_B40_Water"],
            ])
            self.assertEqual(len(jobs), 4)
            self.assertEqual(jobs[0][2], "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP0")
            self.assertEqual(jobs[1][2], "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP2")
            self.assertEqual(jobs[2][2], "/Game/MJOLNIR/Levels/b40/SM_B40_Water_BSP0")
            self.assertEqual(jobs[3][2], "/Game/MJOLNIR/Levels/b40/SM_B40_Water_BSP2")
            self.assertEqual(opaque_pkgs, {
                "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP0",
                "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP2",
            })
            self.assertEqual(by_pkg, {
                "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP0": 0,
                "/Game/MJOLNIR/Levels/b40/SM_B40_Terrain_BSP2": 2,
                "/Game/MJOLNIR/Levels/b40/SM_B40_Water_BSP0": 0,
                "/Game/MJOLNIR/Levels/b40/SM_B40_Water_BSP2": 2,
            })
            with open(os.path.join(tmp, "scene_bsp0.gltf"), encoding="utf-8") as fh:
                b0_mats = [m["name"] for m in json.load(fh)["materials"]]
            with open(os.path.join(tmp, "scene_bsp2.gltf"), encoding="utf-8") as fh:
                b2_mats = [m["name"] for m in json.load(fh)["materials"]]
            self.assertEqual(b0_mats, ["mat_bsp0_untagged", "mat_scenery_untagged"])
            self.assertEqual(b2_mats, ["mat_bsp2"])


if __name__ == "__main__":
    unittest.main()
