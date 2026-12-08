#!/usr/bin/env python3
"""Unit tests for tools/level/import_skinned_anims.py (stock Python 3 mode + mocked UE cook)."""
import json
import math
import os
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import import_skinned_anims as ISA  # noqa: E402


def _pack_floats(values):
    return struct.pack(f"<{len(values)}f", *values)


def _pack_u16(values):
    return struct.pack(f"<{len(values)}H", *values)


def _pack_u8(values):
    return struct.pack(f"<{len(values)}B", *values)


def _identity_mat4():
    return [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]


def build_valid_skinned_gltf(
    directory,
    filename="crane.gltf",
    *,
    weights=None,
    joints=None,
    ibm_values=None,
    anim_times=None,
    anim_rotations=None,
    interpolation="LINEAR",
    use_u8_weights=False,
    as_glb=False,
):
    """Create a valid minimal skinned glTF 2.0 (or GLB) file with 2 joints and 1 animation."""
    positions = [
        0.0, 0.0, 0.0,
        1.0, 0.0, 0.0,
        0.0, 1.0, 0.0,
    ]
    if joints is None:
        joints = [0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0]
    if weights is None:
        if use_u8_weights:
            weights = [255, 0, 0, 0, 255, 0, 0, 0, 128, 127, 0, 0]
        else:
            weights = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0]
    if ibm_values is None:
        ibm_values = _identity_mat4() + _identity_mat4()
    if anim_times is None:
        anim_times = [0.0, 0.5, 1.0]
    if anim_rotations is None:
        if interpolation == "CUBICSPLINE":
            anim_rotations = [0.0, 0.0, 0.0, 1.0] * (len(anim_times) * 3)
        else:
            anim_rotations = [0.0, 0.0, 0.0, 1.0] * len(anim_times)

    chunks = []
    views = []
    accessors = []

    def add_view(raw_bytes, acc_type, comp_type, count, normalized=False):
        while len(b"".join(chunks)) % 4 != 0:
            chunks.append(b"\x00")
        offset = sum(len(c) for c in chunks)
        chunks.append(raw_bytes)
        v_idx = len(views)
        views.append({"buffer": 0, "byteOffset": offset, "byteLength": len(raw_bytes)})
        acc = {
            "bufferView": v_idx,
            "componentType": comp_type,
            "count": count,
            "type": acc_type,
        }
        if normalized:
            acc["normalized"] = True
        a_idx = len(accessors)
        accessors.append(acc)
        return a_idx

    pos_acc = add_view(_pack_floats(positions), "VEC3", 5126, 3)
    jnt_acc = add_view(_pack_u16(joints), "VEC4", 5123, 3)
    if use_u8_weights:
        wgt_acc = add_view(_pack_u8(weights), "VEC4", 5121, 3, normalized=True)
    else:
        wgt_acc = add_view(_pack_floats(weights), "VEC4", 5126, 3)
    ibm_acc = add_view(_pack_floats(ibm_values), "MAT4", 5126, len(ibm_values) // 16)
    time_acc = add_view(_pack_floats(anim_times), "SCALAR", 5126, len(anim_times))
    rot_acc = add_view(_pack_floats(anim_rotations), "VEC4", 5126, len(anim_rotations) // 4)

    bin_bytes = b"".join(chunks)
    stem = os.path.splitext(filename)[0]
    bin_name = f"{stem}.bin"

    doc = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0, 2]}],
        "nodes": [
            {"name": "root_bone", "children": [1]},
            {"name": "arm_bone"},
            {"name": "mesh_node", "mesh": 0, "skin": 0},
        ],
        "meshes": [
            {
                "name": stem,
                "primitives": [
                    {
                        "attributes": {
                            "POSITION": pos_acc,
                            "JOINTS_0": jnt_acc,
                            "WEIGHTS_0": wgt_acc,
                        }
                    }
                ],
            }
        ],
        "skins": [
            {
                "name": f"{stem}_skin",
                "joints": [0, 1],
                "skeleton": 0,
                "inverseBindMatrices": ibm_acc,
            }
        ],
        "animations": [
            {
                "name": "device:position",
                "samplers": [
                    {
                        "input": time_acc,
                        "interpolation": interpolation,
                        "output": rot_acc,
                    }
                ],
                "channels": [
                    {"sampler": 0, "target": {"node": 1, "path": "rotation"}}
                ],
            }
        ],
        "buffers": [{"byteLength": len(bin_bytes)}],
        "bufferViews": views,
        "accessors": accessors,
    }

    out_path = os.path.join(directory, filename)
    if as_glb:
        json_bytes = json.dumps(doc, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4 != 0:
            json_bytes += b" "
        while len(bin_bytes) % 4 != 0:
            bin_bytes += b"\x00"
        total = 12 + 8 + len(json_bytes) + 8 + len(bin_bytes)
        glb = (
            struct.pack("<III", ISA.GLB_MAGIC, ISA.GLB_VERSION, total)
            + struct.pack("<II", len(json_bytes), ISA.GLB_CHUNK_JSON)
            + json_bytes
            + struct.pack("<II", len(bin_bytes), ISA.GLB_CHUNK_BIN)
            + bin_bytes
        )
        with open(out_path, "wb") as f:
            f.write(glb)
    else:
        doc["buffers"][0]["uri"] = bin_name
        with open(os.path.join(directory, bin_name), "wb") as bf:
            bf.write(bin_bytes)
        with open(out_path, "w", encoding="utf-8", newline="\n") as gf:
            json.dump(doc, gf, indent=2)
    return out_path, doc


class ValidationTests(unittest.TestCase):
    def test_valid_gltf_and_glb_pass(self):
        with tempfile.TemporaryDirectory() as tmp:
            gltf_path, _ = build_valid_skinned_gltf(tmp, "crane.gltf")
            res = ISA.validate_gltf_skinned(gltf_path)
            self.assertTrue(res["is_skinned"])
            self.assertEqual(res["skins"][0]["joint_count"], 2)
            self.assertEqual(res["animations"][0]["duration"], 1.0)

            glb_path, _ = build_valid_skinned_gltf(tmp, "crane.glb", as_glb=True, use_u8_weights=True)
            res_glb = ISA.validate_gltf_skinned(glb_path)
            self.assertTrue(res_glb["is_skinned"])
            self.assertEqual(res_glb["animations"][0]["name"], "device:position")

    def test_skeleton_cycle_detection(self):
        # Self-parent cycle
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_node_hierarchy({"nodes": [{"name": "a", "children": [0]}]})

        # Two-node cycle
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_node_hierarchy({
                "nodes": [
                    {"name": "a", "children": [1]},
                    {"name": "b", "children": [0]},
                ]
            })

        # Disconnected 3-node cycle
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_node_hierarchy({
                "nodes": [
                    {"name": "root"},
                    {"name": "c1", "children": [2]},
                    {"name": "c2", "children": [3]},
                    {"name": "c3", "children": [1]},
                ]
            })

        # Multi-parent node
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_node_hierarchy({
                "nodes": [
                    {"name": "p1", "children": [2]},
                    {"name": "p2", "children": [2]},
                    {"name": "child"},
                ]
            })

    def test_invalid_skin_joint_indices_rejected(self):
        doc = {
            "nodes": [{"name": "root"}],
            "skins": [{"joints": [0, 5]}],
        }
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_skins(doc, [])

        doc_dup = {
            "nodes": [{"name": "root"}, {"name": "b"}],
            "skins": [{"joints": [0, 0]}],
        }
        with self.assertRaises(ISA.SkinnedValidationError):
            ISA.validate_skins(doc_dup, [])

    def test_non_finite_inverse_bind_matrices_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad_ibm = _identity_mat4() + [float("nan")] + _identity_mat4()[1:]
            gltf_path, _ = build_valid_skinned_gltf(tmp, "bad_ibm.gltf", ibm_values=bad_ibm)
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(gltf_path)

            short_ibm = _identity_mat4()
            short_path, _ = build_valid_skinned_gltf(tmp, "short_ibm.gltf", ibm_values=short_ibm)
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(short_path)

    def test_weight_normalization_and_joint_bounds_checked(self):
        with tempfile.TemporaryDirectory() as tmp:
            # Sum < 1.0
            low_path, _ = build_valid_skinned_gltf(
                tmp, "low_w.gltf",
                weights=[0.5, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(low_path)

            # Sum > 1.0
            high_path, _ = build_valid_skinned_gltf(
                tmp, "high_w.gltf",
                weights=[0.8, 0.8, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(high_path)

            # Negative weight
            neg_path, _ = build_valid_skinned_gltf(
                tmp, "neg_w.gltf",
                weights=[1.5, -0.5, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(neg_path)

            # Joint index out of skin.joints range (>= 2)
            oob_j_path, _ = build_valid_skinned_gltf(
                tmp, "oob_j.gltf",
                joints=[0, 0, 0, 0, 2, 0, 0, 0, 0, 1, 0, 0],
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(oob_j_path)

    def test_sampler_time_output_counts_and_cubicspline(self):
        with tempfile.TemporaryDirectory() as tmp:
            # Mismatched LINEAR counts (3 times vs 2 rotations)
            bad_anim_path, _ = build_valid_skinned_gltf(
                tmp, "bad_anim.gltf",
                anim_times=[0.0, 0.5, 1.0],
                anim_rotations=[0.0, 0.0, 0.0, 1.0] * 2,
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(bad_anim_path)

            # Non-monotonic timestamps
            bad_time_path, _ = build_valid_skinned_gltf(
                tmp, "bad_time.gltf",
                anim_times=[0.0, 1.0, 0.5],
                anim_rotations=[0.0, 0.0, 0.0, 1.0] * 3,
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(bad_time_path)

            # Valid CUBICSPLINE (3 * N outputs)
            cubic_ok, _ = build_valid_skinned_gltf(
                tmp, "cubic_ok.gltf",
                anim_times=[0.0, 0.5, 1.0],
                interpolation="CUBICSPLINE",
            )
            res = ISA.validate_gltf_skinned(cubic_ok)
            self.assertEqual(res["animations"][0]["frame_count"], 3)

            # Invalid CUBICSPLINE (only N outputs)
            cubic_bad, _ = build_valid_skinned_gltf(
                tmp, "cubic_bad.gltf",
                anim_times=[0.0, 0.5, 1.0],
                anim_rotations=[0.0, 0.0, 0.0, 1.0] * 3,
                interpolation="CUBICSPLINE",
            )
            with self.assertRaises(ISA.SkinnedValidationError):
                ISA.validate_gltf_skinned(cubic_bad)


class StagingPlanAndEmissionTests(unittest.TestCase):
    def test_manifest_emission_and_frame_events(self):
        with tempfile.TemporaryDirectory() as tmp:
            models_dir = os.path.join(tmp, "models")
            os.makedirs(models_dir)
            build_valid_skinned_gltf(models_dir, "crane.gltf")

            # Add a non-skeletal glTF that must be skipped cleanly.
            with open(os.path.join(models_dir, "rock.gltf"), "w", encoding="utf-8", newline="\n") as f:
                json.dump({"asset": {"version": "2.0"}, "nodes": [{"name": "rock"}]}, f)

            manifest = {
                "game": "halo2",
                "map_name": "zanzibar",
                "models": [
                    {"tag_path": "scenarios\\objects\\multi\\zanzibar\\crane\\crane", "gltf": "models/crane.gltf", "skeletal": True},
                    {"tag_path": "scenarios\\scenery\\rock", "gltf": "models/rock.gltf", "skeletal": False},
                ],
                "animation_graphs": [
                    {
                        "tag_path": "scenarios\\objects\\multi\\zanzibar\\crane\\crane",
                        "node_count": 2,
                        "animation_count": 2,
                        "frame_event_count": 4,
                        "has_rigid_node_skin": True,
                        "clips": [
                            {
                                "name": "device:position",
                                "anim_type": 0,
                                "frame_count": 31,
                                "fps": 30.0,
                                "events": [
                                    {"kind": "Sound", "frame": 0, "time_sec": 0.0, "reference_index": 0, "tag_path": "sound\\crane_start"},
                                    {"kind": "effect", "frame": 15, "time_sec": 0.5, "reference_index": 1, "tag_path": "effects\\spark", "marker": "tip"},
                                ],
                            },
                            {
                                "name": "stand fixed idle",
                                "anim_type": 0,
                                "frame_count": 60,
                                "fps": 30.0,
                                "events": [
                                    {"kind": "left_foot", "frame": 10, "time_sec": 0.333333, "reference_index": -1},
                                    {"kind": "RightFoot", "frame": 40, "time_sec": 1.333333, "reference_index": -1},
                                ],
                            },
                        ],
                    }
                ],
            }
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8", newline="\n") as f:
                json.dump(manifest, f)

            out_json = os.path.join(tmp, "out", "skinned_anims.json")
            rc = ISA.main(["--staging", tmp, "--code", "znz", "--out", out_json])
            self.assertEqual(rc, 0)
            self.assertTrue(os.path.isfile(out_json))

            with open(out_json, "r", encoding="utf-8") as f:
                emitted = json.load(f)

            self.assertEqual(emitted["code"], "ZNZ")
            self.assertEqual(emitted["ue_root"], "/Game/MJOLNIR/Maps/ZNZ/Anims")
            self.assertEqual(len(emitted["assets"]), 1)

            asset = emitted["assets"][0]
            self.assertEqual(asset["gltf"], "models/crane.gltf")
            self.assertEqual(asset["skeletal_mesh"], "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane.SK_crane")
            self.assertEqual(asset["skeleton"], "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SKEL_crane.SKEL_crane")
            self.assertTrue(asset["has_rigid_node_skin"])
            self.assertEqual(len(asset["clips"]), 2)

            dev_clip, idle_clip = asset["clips"]
            self.assertEqual(dev_clip["name"], "device:position")
            self.assertFalse(dev_clip["loop"])
            self.assertEqual(dev_clip["fps"], 30.0)
            self.assertEqual(dev_clip["ue_asset"], "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/AS_crane_device_position.AS_crane_device_position")
            self.assertEqual([e["kind"] for e in dev_clip["events"]], ["Sound", "Effect"])
            self.assertEqual(dev_clip["events"][1]["marker"], "tip")

            self.assertEqual(idle_clip["name"], "stand fixed idle")
            self.assertTrue(idle_clip["loop"])
            self.assertEqual([e["kind"] for e in idle_clip["events"]], ["LeftFoot", "RightFoot"])
            self.assertAlmostEqual(idle_clip["duration"], 59.0 / 30.0, places=5)

    def test_mocked_ue_editor_cook(self):
        class FakeSkeletalMesh:
            def __init__(self):
                self.props = {}

            def set_editor_property(self, k, v):
                self.props[k] = v

        class FakeAnimSequence:
            pass

        class FakeAssetImportTask:
            def __init__(self):
                self.props = {}

            def set_editor_property(self, k, v):
                self.props[k] = v

        class FakeLabel:
            def __init__(self):
                self.props = {"rules": FakeRules()}

            def get_editor_property(self, k):
                return self.props[k]

            def set_editor_property(self, k, v):
                self.props[k] = v

        class FakeRules:
            def __init__(self):
                self.props = {}

            def set_editor_property(self, k, v):
                self.props[k] = v

        class FakeEAL:
            def __init__(self):
                self.assets = {}
                self.saved = []
                self.renamed = []

            def does_directory_exist(self, _):
                return False

            def does_asset_exist(self, path):
                return path in self.assets

            def delete_asset(self, path):
                self.assets.pop(path, None)

            def load_asset(self, path):
                return self.assets.get(path)

            def rename_asset(self, src, dst):
                self.renamed.append((src, dst))
                self.assets[dst] = self.assets.pop(src)

            def save_loaded_asset(self, obj, _prompt=False):
                self.saved.append(obj)
                return True

            def save_asset(self, path, _prompt=False):
                self.saved.append(path)
                return True

            def list_assets(self, folder, recursive=True):
                return [p for p in self.assets if p.startswith(folder + "/")]

        class FakeTools:
            def __init__(self, eal):
                self.eal = eal
                self.tasks = []

            def create_asset(self, name, path, _cls, _factory):
                lbl = FakeLabel()
                self.eal.assets[f"{path}/{name}"] = lbl
                return lbl

            def import_asset_tasks(self, tasks):
                self.tasks.extend(tasks)
                for t in tasks:
                    dst = t.props["destination_path"]
                    name = t.props["destination_name"]
                    self.eal.assets[f"{dst}/{name}"] = FakeSkeletalMesh()
                    self.eal.assets[f"{dst}/{name}_Skeleton"] = object()
                    self.eal.assets[f"{dst}/device_position"] = FakeAnimSequence()

        eal = FakeEAL()
        tools = FakeTools(eal)

        class FakeUnreal:
            SkeletalMesh = FakeSkeletalMesh
            AnimSequence = FakeAnimSequence
            AssetImportTask = FakeAssetImportTask
            PrimaryAssetLabel = FakeLabel
            DataAssetFactory = lambda: object()  # noqa: E731
            EditorAssetLibrary = eal

            class PrimaryAssetCookRule:
                ALWAYS_COOK = 1

            class AssetToolsHelpers:
                @staticmethod
                def get_asset_tools():
                    return tools

        with tempfile.TemporaryDirectory() as tmp:
            models_dir = os.path.join(tmp, "models")
            os.makedirs(models_dir)
            build_valid_skinned_gltf(models_dir, "crane.gltf")
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8", newline="\n") as f:
                json.dump({"map_name": "zanzibar", "animation_graphs": []}, f)
            plan = ISA.build_skinned_plan(tmp, code="ZNZ")
            summary = ISA.cook_skinned_assets(plan, staging_dir=tmp, chunk=975, unreal_module=FakeUnreal)

            self.assertEqual(summary["cooked_meshes"], ["/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane"])
            self.assertEqual(summary["cooked_skeletons"], ["/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SKEL_crane"])
            self.assertEqual(summary["cooked_anims"], ["/Game/MJOLNIR/Maps/ZNZ/Anims/crane/AS_crane_device_position"])
            self.assertIn(
                ("/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane_Skeleton", "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SKEL_crane"),
                eal.renamed,
            )


if __name__ == "__main__":
    unittest.main()
