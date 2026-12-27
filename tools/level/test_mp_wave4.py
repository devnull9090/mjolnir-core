#!/usr/bin/env python3
"""Unit tests for Wave MP-4: breakables, movables, object collision & volumes."""
import json
import math
import os
import struct
import subprocess
import sys
import tempfile
import unittest

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import gen_ce_level
import h2_breakable_props
import h2_door_machines
import merge_ce_collision


class WaveMp4Tests(unittest.TestCase):
    def test_fixed_glass_needs_backs_on_every_primitive_sharing_the_slot(self):
        import merge_ce_scene as merge

        tag = {"flags": 12, "perpendicular_brightness": 1, "reflection_map": {"faces": ["cube"]}}
        shaders = {"g": {"shader_class": "sgla", "shader": {"h2_template": "one_alpha_env", "tag": tag}}}
        shared = {"halo": {"material": "g", "shader_class": "sgla"}}
        front = {"pos": np.eye(3), "idx": np.array([0, 1, 2]), "material": "mixed", "extras": shared}
        both = {**front, "idx": np.array([0, 1, 2, 1, 0, 2])}
        pane = {**both, "material": "pane"}
        for prims in ([both, front, pane], [front, both, pane]):
            out = merge.with_passes(prims, shaders)
            self.assertEqual([p["extras"]["halo"].get("has_back_faces", False) for p in out],
                             [False, False, False, False, True, True])
            self.assertEqual(out[-2]["material"], "pane__reflection")
        self.assertNotIn("has_back_faces", shared["halo"])
        del shaders["g"]["shader"]["h2_template"]
        self.assertTrue(all("has_back_faces" not in p["extras"]["halo"] for p in merge.with_passes([pane], shaders)))

    def test_glass_back_faces_require_a_complete_opposite_winding(self):
        import split_breakable_glass as split

        a, b, c, d = np.eye(4, 3)
        front, back = [a, b, c], [b, a, c]  # cyclic shift, separate vertices
        self.assertTrue(split.has_back_faces(np.array([front, back, [a, d, b], [a, b, d]])))
        for partial in ([], [front], [front, [b, c, a]], [front, back, front],
                        [front, back, [a, b, d]], [front, [b, a, c + 1e-5]],
                        [[a, a, b], [b, a, a]]):
            self.assertFalse(split.has_back_faces(np.array(partial)))

    def test_sloping_ce_glass_separates_both_faces_and_leaves_the_frame(self):
        import split_breakable_glass as split

        # Two wedges of an inclined sill. Both centers fall in both boxes.
        a = np.array([[0., 0., 1.], [4., 0., 1.], [3., .1, 0.]])
        b = np.array([[0., 0., 1.], [3., .1, 0.], [1., .1, 0.]])
        frame = b + [0., .03, 0.]
        triangles = np.array([a, a[::-1], b, b[::-1], frame])
        centers = triangles.mean(axis=1)
        normals = np.cross(triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0])
        normals /= np.linalg.norm(normals, axis=1, keepdims=True)
        for order, expected in [([a, b], [0, 0, 1, 1, -1]), ([b, a], [1, 1, 0, 0, -1])]:
            lo, hi = np.min(order, axis=1), np.max(order, axis=1)
            pos = centers[:, None, :]
            near = ((pos >= lo - split.PAD) & (pos <= hi + split.PAD)).all(axis=2)
            self.assertTrue(near.all())
            sheets = [{"panes": [pane.tolist()]} for pane in order]
            result = split.on_shards(sheets, centers, normals, near)
            self.assertEqual(result.tolist(), expected)

    def test_split_breakable_glass_thin_axis_guard_skips_perpendicular_wall(self):
        # Coplanar quad at Halo Y = 1.0 (glTF Z = -3.048) + perpendicular floor at Halo Z = 0.0 (glTF Y = 0.0)
        # Halo (x, y, z) -> glTF metres (x * 3.048, z * 3.048, -y * 3.048)
        wu = 3.048
        # Coplanar vertical pane facing Y: x in [0, 1], y = 1.0, z in [0.1, 1.1]
        # Perpendicular floor touching box: x in [0, 1], y in [0.98, 1.02], z = 0.5 (normal along Z)
        verts = np.array([
            [0.0 * wu, 0.1 * wu, -1.0 * wu],
            [1.0 * wu, 0.1 * wu, -1.0 * wu],
            [1.0 * wu, 1.1 * wu, -1.0 * wu],
            [0.0 * wu, 1.1 * wu, -1.0 * wu],
            [0.0 * wu, 0.5 * wu, -0.98 * wu],
            [1.0 * wu, 0.5 * wu, -0.98 * wu],
            [1.0 * wu, 0.5 * wu, -1.02 * wu],
        ], dtype=np.float32)
        indices = np.array([0, 1, 2, 0, 2, 3, 4, 5, 6], dtype=np.uint32)
        with tempfile.TemporaryDirectory() as td:
            bin_path = os.path.join(td, "scene.bin")
            pos_bytes = verts.tobytes()
            idx_bytes = indices.tobytes()
            with open(bin_path, "wb") as f:
                f.write(pos_bytes + idx_bytes)
            doc = {
                "asset": {"version": "2.0"},
                "buffers": [{"uri": "scene.bin", "byteLength": len(pos_bytes) + len(idx_bytes)}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": len(pos_bytes)},
                    {"buffer": 0, "byteOffset": len(pos_bytes), "byteLength": len(idx_bytes), "target": 34963},
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": len(verts), "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5125, "count": len(indices), "type": "SCALAR"},
                ],
                "materials": [{"name": "grate_mat", "extras": {"halo": {}}}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0, "mode": 4}]}],
            }
            gltf = os.path.join(td, "scene.gltf")
            sheets = os.path.join(td, "test.sbsp.breakables.json")
            with open(gltf, "w", encoding="utf-8") as f:
                json.dump(doc, f)
            with open(sheets, "w", encoding="utf-8") as f:
                json.dump({"sheets": [{
                    "instance": 0, "set": 0,
                    "min": [0.0, 0.99, 0.0],
                    "max": [1.0, 1.01, 1.2],
                }]}, f)
            subprocess.run([sys.executable, os.path.join(HERE, "split_breakable_glass.py"), gltf, sheets], check=True)
            with open(gltf, encoding="utf-8") as _fh:
                out = json.load(_fh)
            prims = out["meshes"][0]["primitives"]
            self.assertEqual(len(prims), 2)
            kept_cnt = out["accessors"][prims[0]["indices"]]["count"]
            split_cnt = out["accessors"][prims[1]["indices"]]["count"]
            self.assertEqual(kept_cnt, 3, "Perpendicular floor triangle must remain unsplit")
            self.assertEqual(split_cnt, 6, "Both coplanar pane triangles must split into __brk0")
            self.assertTrue(out["materials"][1]["name"].endswith("__brk0"))

    def test_split_breakable_glass_gives_each_shard_its_own_triangles(self):
        # Two neighbours in one window of Headlong, shards 30 and 35: their
        # boxes overlap, and a sliver Halo 2 never breaks lies in one of them.
        triangles = [  # the tag's render triangles (x, z) on y = 9.6, and the shard each is of
            (30, (-15.020105, 7.390685), (-15.292243, 8.050002), (-15.134471, 7.853516)),
            (30, (-15.066528, 6.952842), (-15.374321, 7.971435), (-15.292243, 8.050002)),
            (30, (-15.499999, 7.850001), (-15.465702, 7.2848015), (-15.066528, 6.952842)),
            (35, (-15.465702, 7.2848015), (-15.499999, 7.144759), (-15.066528, 6.952842)),
            (35, (-15.499999, 7.144759), (-15.066528, 6.952842), (-14.988585, 6.4501047)),
            (35, (-15.447525, 6.7023106), (-15.468203, 6.515602), (-14.988585, 6.4501047)),
            (None, (-15.499999, 7.850001), (-15.499999, 7.144759), (-15.465702, 7.2848015)),
        ]
        shard = {
            30: [[(-15.5, 7.85), (-15.4625, 7.9994), (-15.3743, 7.9714)],
                 [(-15.5, 7.85), (-15.4657, 7.2848), (-15.0665, 6.9528)],
                 [(-15.3743, 7.9714), (-15.2922, 8.05), (-15.1345, 7.8535)],
                 [(-15.3743, 7.9714), (-15.0665, 6.9528), (-15.0201, 7.3907)],
                 [(-15.5, 7.85), (-15.3743, 7.9714), (-15.0665, 6.9528)],
                 [(-15.3743, 7.9714), (-15.1345, 7.8535), (-15.0201, 7.3907)]],
            35: [[(-15.4682, 6.5156), (-15.4475, 6.7023), (-14.9886, 6.4501), (-15.3939, 6.4501)],
                 [(-15.5, 6.769), (-15.5, 7.1448), (-15.4657, 7.2848)],
                 [(-15.5, 6.769), (-15.4475, 6.7023), (-14.9886, 6.4501)],
                 [(-15.5, 6.769), (-15.4657, 7.2848), (-15.0665, 6.9528)],
                 [(-15.5, 6.769), (-15.0665, 6.9528), (-14.9886, 6.4501)]],
        }
        sheets = [{"instance": 0, "set": number,
                   "min": [min(p[0] for q in panes for p in q), 9.6, min(p[1] for q in panes for p in q)],
                   "max": [max(p[0] for q in panes for p in q), 9.6, max(p[1] for q in panes for p in q)],
                   "panes": [[[x, 9.6, z] for x, z in q] for q in panes]} for number, panes in shard.items()]
        wu = 3.048
        # Only shard 30 has authored backs. Sharing a source material with
        # it must not change the sidedness of shard 35 or the leftover sliver.
        triangles += [(n, c, b, a) for n, a, b, c in triangles if n == 30]
        verts = np.array([[x * wu, z * wu, -9.6 * wu] for t in triangles for x, z in t[1:]], dtype=np.float32)
        with tempfile.TemporaryDirectory() as td:
            data = verts.tobytes() + np.arange(len(verts), dtype=np.uint32).tobytes()
            with open(os.path.join(td, "scene.bin"), "wb") as f:
                f.write(data)
            gltf, listed = os.path.join(td, "scene.gltf"), os.path.join(td, "test.sbsp.breakables.json")
            with open(gltf, "w", encoding="utf-8") as f:
                json.dump({
                    "asset": {"version": "2.0"}, "buffers": [{"uri": "scene.bin", "byteLength": len(data)}],
                    "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": verts.nbytes},
                                    {"buffer": 0, "byteOffset": verts.nbytes, "byteLength": 4 * len(verts)}],
                    "accessors": [{"bufferView": 0, "componentType": 5126, "count": len(verts), "type": "VEC3"},
                                  {"bufferView": 1, "componentType": 5125, "count": len(verts), "type": "SCALAR"}],
                    "materials": [{"name": "window_high_rise__reflection",
                                   "extras": {"halo": {"shader_class": "sgla", "pass": "reflection"}}}],
                    "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
                }, f)
            with open(listed, "w", encoding="utf-8") as f:
                json.dump({"sheets": sheets}, f)
            subprocess.run([sys.executable, os.path.join(HERE, "split_breakable_glass.py"), gltf, listed], check=True)
            with open(gltf, encoding="utf-8") as f:
                out = json.load(f)
            with open(os.path.join(td, "scene.bin"), "rb") as f:
                data = f.read()
        def read(accessor, kind, width):
            acc = out["accessors"][accessor]
            start = out["bufferViews"][acc["bufferView"]]["byteOffset"]
            return np.frombuffer(data, kind, acc["count"] * width, start).reshape(-1, width)

        places = {t.tobytes(): i for i, t in enumerate(verts.reshape(-1, 9))}
        got, listed = {}, {}
        for prim in out["meshes"][0]["primitives"]:
            halo = out["materials"][prim["material"]]["extras"]["halo"]
            brk = halo.get("breakable")
            self.assertEqual(halo.get("has_back_faces", False), bool(brk and brk["set"] == 30))
            points, corners = read(prim["attributes"]["POSITION"], np.float32, 3), read(prim["indices"], np.uint32, 1)[:, 0]
            for t in points[corners].reshape(-1, 9):
                got[places[t.tobytes()]] = brk["set"] if brk else None
            if brk:
                listed[brk["set"]] = brk
                # A slot's own vertices and no others: the mesh writer writes
                # each slot's whole list.
                self.assertEqual(sorted(set(corners.tolist())), list(range(len(points))))
        self.assertEqual(got, {i: t[0] for i, t in enumerate(triangles)})
        # The loader picks a shard by its polygons, in Unreal centimetres.
        self.assertEqual({k: len(v["panes"]) for k, v in listed.items()}, {30: 6, 35: 5})
        self.assertEqual(listed[35]["panes"][1],
                         [[-4724.4, -2926.1, 2063.2], [-4724.4, -2926.1, 2177.7], [-4713.9, -2926.1, 2220.4]])

    def test_a_shards_own_vertices_keep_every_attribute(self):
        import split_breakable_glass as split
        # Four vertices, of which an index list uses three: a byte colour
        # without its fourth channel needs a stride, the rest do not.
        columns = {"POSITION": (np.arange(12, dtype=np.float32).reshape(4, 3), 5126, "VEC3", {}),
                   "TEXCOORD_0": (np.arange(8, dtype=np.uint16).reshape(4, 2), 5123, "VEC2", {"normalized": True}),
                   "COLOR_0": (np.arange(12, dtype=np.uint8).reshape(4, 3), 5121, "VEC3", {"normalized": True})}
        doc, bins, attributes = {"bufferViews": [], "accessors": []}, [bytearray()], {}
        for name, (rows, component, kind, more) in columns.items():
            view = split.append(doc, bins, rows.tobytes(), 34962)
            doc["accessors"].append({"bufferView": view, "componentType": component, "count": 4, "type": kind, **more})
            attributes[name] = len(doc["accessors"]) - 1
        own, indices = split.own_vertices(doc, bins, attributes, np.array([3, 1, 0]))
        self.assertEqual(indices.tolist(), [2, 1, 0])
        for name, (rows, component, kind, more) in columns.items():
            got = doc["accessors"][own[name]]
            np.testing.assert_array_equal(split.accessor(doc, bins, own[name]), rows[[0, 1, 3]])
            self.assertEqual({k: got[k] for k in ("componentType", "count", "type", *more)},
                             {"componentType": component, "count": 3, "type": kind, **more})
        self.assertEqual(doc["bufferViews"][-1]["byteStride"], 4)
        self.assertEqual(doc["accessors"][own["POSITION"]]["max"], [9.0, 10.0, 11.0])

    def test_h2_breakable_props_accepts_scen_and_resolves_tag_path_sounds(self):
        entry = {
            "tag_class": "scen",
            "model": "models/coil.gltf",
            "h2_physics": {"bodies": 1, "constraints": 0, "mass": 450.0},
            "h2_damage": {"vitality": 15.0, "responses": [{"flags": 1, "effect": "fx/boom"}]},
        }
        self.assertTrue(h2_breakable_props.breakable(entry))
        sounds = {"sound\\materials\\glass\\glass_shatter": {"files": ["glass_1.ogg"], "gain": 0.8}}
        self.assertEqual(h2_breakable_props.resolve_sound_entry(sounds, "sound/materials/glass/glass_shatter")["gain"], 0.8)
        self.assertEqual(h2_breakable_props.resolve_sound_entry(sounds, "other/glass_shatter")["files"], ["glass_1.ogg"])

    def test_h2_door_machines_pose_deltas_do_not_double_translate(self):
        door = {
            "nodes": [{"name": "leaf", "parent": -1, "t": [2.0, 0.0, 0.0], "r": [0.0, 0.0, 0.0, 1.0]}],
            "poses": [
                [[[2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]],
                [[[0.5, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]],
            ],
        }
        f0 = h2_door_machines.node_matrices(door, 0)[0]
        f1 = h2_door_machines.node_matrices(door, 1)[0]
        self.assertTrue(np.allclose(f0[:3, 3], [2.0, 0.0, 0.0]))
        self.assertTrue(np.allclose(f1[:3, 3], [2.5, 0.0, 0.0]))

    def test_merge_ce_collision_materials_and_scale_and_flags(self):
        with tempfile.TemporaryDirectory() as td:
            os.makedirs(os.path.join(td, "bsp"))
            os.makedirs(os.path.join(td, "collision"))
            empty_bin = b"".join(struct.pack("<I", 0) for _ in range(8))
            with open(os.path.join(td, "bsp", "collision_0.bin"), "wb") as f:
                f.write(empty_bin)
            with open(os.path.join(td, "bsp", "collision_0.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "bin": "bsp/collision_0.bin",
                    "array_order": ["bsp3d_nodes", "planes", "leaves", "bsp2d_references",
                                    "bsp2d_nodes", "surfaces", "edges", "vertices"],
                    "counts": {k: 0 for k in ["bsp3d_nodes", "planes", "leaves", "bsp2d_references",
                                               "bsp2d_nodes", "surfaces", "edges", "vertices"]},
                    "materials": [],
                }, f)
            with open(os.path.join(td, "collision", "crate.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "triangles": [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
                    "surface_flags": [8],
                }, f)
            with open(os.path.join(td, "materials.json"), "w", encoding="utf-8") as f:
                json.dump({}, f)
            with open(os.path.join(td, "placement.json"), "w", encoding="utf-8") as f:
                json.dump({"entries": [
                    {"kind": "crate", "asset": "objects\\crate_metal_box", "pos": [0.0, 0.0, 0.0],
                     "rot": [0.0, 0.0, 0.0], "scale": 2.0, "collision": "collision/crate.json"},
                    {"kind": "machine", "asset": "objects\\door_gate", "pos": [5.0, 0.0, 0.0],
                     "rot": [0.0, 0.0, 0.0], "scale": 1.0, "collision": "collision/crate.json", "h2_door": {}},
                ]}, f)
            out_path = os.path.join(td, "merged.json")
            old_argv = sys.argv
            try:
                sys.argv = ["merge_ce_collision.py", td, out_path]
                merge_ce_collision.main()
            finally:
                sys.argv = old_argv
            with open(out_path, encoding="utf-8") as _fh:
                merged = json.load(_fh)
            self.assertEqual(merged["counts"]["surfaces"], 1, "Only non-door crate should merge")
            self.assertEqual(merged["materials"][0]["game_material"], "hard_metal_thick")
            # Inspect merged surface flags (bit 0 TWO_SIDED | bit 3 BREAKABLE = 9) and scaled vertices (max x == 2.0)
            with open(os.path.join(td, "merged.bin"), "rb") as _fh:
                mb = _fh.read()
            c_order = ["bsp3d_nodes", "planes", "leaves", "bsp2d_references", "bsp2d_nodes", "surfaces", "edges", "vertices"]
            sizes = [12, 16, 8, 8, 20, 12, 24, 16]
            off = 0
            verts = []
            surf_flag = 0
            for name, sz in zip(c_order, sizes):
                cnt = struct.unpack_from("<I", mb, off)[0]
                off += 4
                if name == "surfaces":
                    surf_flag = struct.unpack_from("<B", mb, off + 8)[0]
                if name == "vertices":
                    for vi in range(cnt):
                        verts.append(struct.unpack_from("<3f", mb, off + vi * 16))
                off += cnt * sz
            self.assertEqual(surf_flag, 9)
            self.assertTrue(any(abs(v[0] - 2.0) < 1e-4 for v in verts))

    def test_staged_kill_volumes_decodes_mp_object_box_cylinder_and_sphere(self):
        to_ue = lambda p: [round(p[0] * 304.8, 2), round(-p[1] * 304.8, 2), round(p[2] * 304.8, 2)]
        placement = {
            "trigger_volumes": [],
            "entries": [
                {"asset": "objects\\soft_kill_box", "pos": [1.0, 2.0, 3.0], "rot": [0.0, 0.0, 0.0],
                 "mp_filter": {"role": "kill_volume", "area_shape": "Box",
                               "area_extents": {"width": 4.0, "length": 2.0, "height": 1.0, "depth": 1.0}}},
                {"asset": "objects\\safe_cyl", "pos": [0.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0],
                 "mp_filter": {"role": "safe_volume", "area_shape": "Cylinder",
                               "area_extents": {"width": 5.0, "length": 0.0, "height": 3.0, "depth": 1.0}}},
                {"asset": "objects\\kill_sph", "pos": [2.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0],
                 "mp_filter": {"role": "kill_volume", "area_shape": "Sphere",
                               "area_extents": {"width": 2.5, "length": 0.0, "height": 0.0, "depth": 0.0}}},
            ],
        }
        vols = gen_ce_level.staged_kill_volumes(placement, to_ue)
        self.assertEqual(len(vols), 3)
        self.assertEqual(vols[0]["shape"], "box")
        self.assertTrue(vols[0]["is_kill"] and vols[0]["soft_kill"])
        self.assertAlmostEqual(vols[0]["extents"][0], 4.0 * 304.8, places=1)
        self.assertEqual(vols[1]["shape"], "cylinder")
        self.assertTrue(vols[1]["is_safe"])
        self.assertAlmostEqual(vols[1]["radius"], 5.0 * 304.8, places=1)
        self.assertEqual(vols[2]["shape"], "sphere")
        self.assertAlmostEqual(vols[2]["radius"], 2.5 * 304.8, places=1)

    def test_staged_soft_ceilings_preserves_real_plane3d_convention(self):
        to_ue = lambda p: [round(p[0] * 304.8, 2), round(-p[1] * 304.8, 2), round(p[2] * 304.8, 2)]
        placement = {
            "soft_ceilings": [
                {
                    "name": "ceiling_cap",
                    "kind": "soft_ceiling",
                    "planes": [[0.0, 0.0, -1.0, -10.0]],
                }
            ]
        }
        ceils = gen_ce_level.staged_soft_ceilings(placement, to_ue)
        self.assertEqual(len(ceils), 1)
        pl = ceils[0]["planes"][0]
        self.assertEqual(pl, [0.0, 0.0, -1.0, -3048.0])
        # Point at z = 11 wu (blocked, n.p - d <= 0); point at z = 9 wu (playable, n.p - d > 0).
        p_blk = to_ue([0.0, 0.0, 11.0])
        p_ok = to_ue([0.0, 0.0, 9.0])
        self.assertLessEqual(pl[0] * p_blk[0] + pl[1] * p_blk[1] + pl[2] * p_blk[2] - pl[3], 0.0)
        self.assertGreater(pl[0] * p_ok[0] + pl[1] * p_ok[1] + pl[2] * p_ok[2] - pl[3], 0.0)


if __name__ == "__main__":
    unittest.main()
