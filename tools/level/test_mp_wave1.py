#!/usr/bin/env python3
"""Unit tests for Wave MP-1: placements, 3D angles, decals, teleporters, and doors."""
import json
import math
import os
import subprocess
import sys
import tempfile
import unittest

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import h2_door_machines
import merge_ce_scene


def _write_simple_gltf(path, bin_name, pos, nrm, idx, mat_name="wall"):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    blob = bytearray()
    views, accessors = [], []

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

    uv = np.zeros((len(pos), 2), dtype=np.float32)
    attrs = {
        "POSITION": add(pos.astype(np.float32), "VEC3", 5126, 34962),
        "NORMAL": add(nrm.astype(np.float32), "VEC3", 5126, 34962),
        "TEXCOORD_0": add(uv, "VEC2", 5126, 34962),
        "TEXCOORD_1": add(uv, "VEC2", 5126, 34962),
        "_INCIDENT": add(nrm.astype(np.float32), "VEC3", 5126, 34962),
    }
    i_acc = add(idx.astype(np.uint32), "SCALAR", 5125, 34963)
    with open(os.path.join(os.path.dirname(path), bin_name), "wb") as fh:
        fh.write(blob)
    doc = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": attrs, "indices": i_acc, "material": 0, "mode": 4}]}],
        "materials": [{"name": mat_name, "extras": {"halo": {"shader_class": "senv"}}}],
        "buffers": [{"uri": bin_name, "byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(doc, fh)


class MpWave1Tests(unittest.TestCase):
    def test_merge_scene_keeps_crates_controls_scale_and_unit_decal_normals(self):
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "textures"), exist_ok=True)
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump({"source": "haloreach_mcc", "bsps": [{"index": 0, "lightmap_pages": []}]}, fh)
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as fh:
                json.dump({}, fh)

            bsp_pos = np.array([[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]])
            bsp_nrm = np.array([[0.0, 1.0, 0.0]] * 3)
            _write_simple_gltf(os.path.join(tmp, "bsp", "bsp_0.gltf"), "bsp_0.bin", bsp_pos, bsp_nrm, np.array([0, 1, 2]))

            obj_pos = np.array([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
            obj_nrm = np.array([[0.0, 0.0, 1.0]] * 3)
            _write_simple_gltf(os.path.join(tmp, "models", "crate.gltf"), "crate.bin", obj_pos, obj_nrm, np.array([0, 1, 2]), "crate_mat")
            _write_simple_gltf(os.path.join(tmp, "models", "ctrl.gltf"), "ctrl.bin", obj_pos, obj_nrm, np.array([0, 1, 2]), "ctrl_mat")

            with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "entries": [
                        {"kind": "crate", "asset": "crate_a", "model": "models/crate.gltf", "pos": [1.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0], "scale": 2.5},
                        {"kind": "control", "asset": "ctrl_a", "model": "models/ctrl.gltf", "pos": [2.0, 0.0, 0.0], "rot": [0.0, 0.0, 0.0], "scale": 1.0},
                    ],
                    "decals": [{
                        "pos": [1.0, -1.0, 0.0],
                        "radius": 0.5,
                        "aspect": 1.0,
                        "texture": "decal.png",
                        "up": [0.0, 0.0, 1.0],
                        "left": [0.0, 1.0, 0.0],
                        "blend_function": 0,
                    }],
                }, fh)

            out_gltf = os.path.join(tmp, "scene.gltf")
            trans_gltf = os.path.join(tmp, "scene_translucent.gltf")
            subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, out_gltf,
                            "--translucent", trans_gltf],
                           capture_output=True, text=True, check=True)
            g, buf = merge_ce_scene.load_gltf(out_gltf)
            mat_names = {m["name"] for m in g["materials"]}
            self.assertIn("crate_mat__lmobj", mat_names)
            self.assertIn("ctrl_mat__lmobj", mat_names)

            # Check non-decorator scale=2.5 took effect on crate positions
            prims = merge_ce_scene.primitives(g, buf)
            crate_prim = next(p for p in prims if p["material"] == "crate_mat__lmobj")
            self.assertGreater(float(np.max(crate_prim["pos"][:, 0]) - np.min(crate_prim["pos"][:, 0])), 2.0)

            # Check H3 decal normal is unit length (not scaled by 3.048)
            g_dec, buf_dec = merge_ce_scene.load_gltf(os.path.join(tmp, "scene_translucent.gltf"))
            dec_prims = merge_ce_scene.primitives(g_dec, buf_dec)
            h3dec = next(p for p in dec_prims if p["material"].startswith("h3decal_"))
            norms = np.linalg.norm(h3dec["nrm"], axis=1)
            self.assertTrue(np.allclose(norms, 1.0, atol=1e-4), norms)

    def test_gen_ce_level_two_way_teleporters_and_equipment_yaw(self):
        with tempfile.TemporaryDirectory() as tmp:
            staging = os.path.join(tmp, "staging")
            os.makedirs(staging, exist_ok=True)
            with open(os.path.join(staging, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump({"source": "haloreach_mcc"}, fh)
            with open(os.path.join(staging, "placement.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "player_starts": [{"pos": [0.0, 0.0, 1.0], "facing": 0.0, "team": 0}],
                    "netgame_flags": [
                        # Channel 0 single-channel two-way pair (pad A & pad B)
                        {"type": "TeleportFrom", "pos": [1.0, 2.0, 0.0], "facing": 0.5, "channel": 0},
                        {"type": "TeleportTo", "pos": [1.0, 2.0, 0.0], "facing": 0.5, "channel": 0},
                        {"type": "TeleportFrom", "pos": [20.0, 2.0, 0.0], "facing": 2.5, "channel": 0},
                        {"type": "TeleportTo", "pos": [20.0, 2.0, 0.0], "facing": 2.5, "channel": 0},
                        # Channel 3 distinct one-way teleporter (tests channel != 0)
                        {"type": "TeleportFrom", "pos": [5.0, 5.0, 0.0], "facing": 0.0, "channel": 3},
                        {"type": "TeleportTo", "pos": [15.0, 5.0, 0.0], "facing": 0.0, "channel": 3},
                    ],
                    "entries": [
                        {
                            "kind": "equipment",
                            "asset": "objects\\weapons\\grenade\\frag_grenade\\frag_grenade",
                            "pos": [3.0, 0.0, 0.0],
                            "rot": [math.pi / 4.0, 0.0, 0.0],
                            "levitate": True,
                        }
                    ],
                }, fh)
            transform = os.path.join(tmp, "map.sbsp.transform.json")
            with open(transform, "w", encoding="utf-8") as fh:
                json.dump({
                    "canvas": "B40", "bsp_tag": "BSP", "bsp_index": 8,
                    "scenario_bsp_index": 0, "own_bsp": True, "delta": [0.0, 0.0, 0.0],
                    "world_bounds": {"min": [-50.0, -50.0, -10.0], "max": [50.0, 50.0, 20.0]},
                }, fh)
            out_level = os.path.join(tmp, "mp.level.json")
            subprocess.run([sys.executable, os.path.join(HERE, "gen_ce_level.py"), staging, transform, out_level],
                           capture_output=True, text=True, check=True)
            with open(out_level, encoding="utf-8") as fh:
                doc = json.load(fh)
            scenery = doc["blam"]["objects"]
            two_ways = [o for o in scenery if o["tag"].endswith("teleporter_2way")]
            senders = [o for o in scenery if o["tag"].endswith("teleporter_sender")]
            recvs = [o for o in scenery if o["tag"].endswith("teleporter_receiver")]
            self.assertEqual(len(two_ways), 2)
            self.assertEqual(len(senders), 1)
            self.assertEqual(len(recvs), 1)
            self.assertNotEqual(two_ways[0]["set"]["multiplayer data.teleporter channel"],
                                senders[0]["set"]["multiplayer data.teleporter channel"])
            eqs = doc["blam"]["equipment"]
            self.assertEqual(len(eqs), 1)
            self.assertAlmostEqual(eqs[0]["yaw"], -45.0, places=2)

    def test_door_machines_preserve_3d_tilt(self):
        rot = [0.7, 0.35, -0.2]
        frot = h2_door_machines._ue_frotator_from_halo(rot)
        self.assertGreater(abs(frot[0]), 1.0)
        self.assertGreater(abs(frot[2]), 1.0)
        r_ue = h2_door_machines._halo_rot_to_ue_matrix(h2_door_machines._halo_rot_matrix(rot))
        self.assertAlmostEqual(float(np.linalg.det(r_ue)), 1.0, places=5)


if __name__ == "__main__":
    unittest.main()
