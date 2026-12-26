"""A hinge's collision, projectile target, visible part and spawn stay together."""

import contextlib
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
import h2_jointed as hinge  # noqa: E402
from gen_ce_level import add_physics_props  # noqa: E402
from h2_breakable_props import plan  # noqa: E402


def node(parent, at, rotation=(0, 0, 0, 1)):
    return {"parent": parent, "position": at, "rotation": rotation}


def triangle():
    return {"pos": np.array([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]),
            "nrm": np.tile([0., 0., 1.], (3, 1)), "tan": np.tile([1., 0., 0., 1.], (3, 1)),
            "uv0": np.zeros((3, 2)), "uv1": np.zeros((3, 2)), "inc": np.eye(3),
            "node": np.array([1, 1, 1]), "idx": np.arange(3), "material": "steel", "extras": {}}


class HingeMeshes(unittest.TestCase):
    def test_rest_pose_is_removed_once_even_with_a_rotated_parent(self):
        q = 2 ** -0.5
        nodes = [node(-1, [1, 0, 0], (0, 0, q, q)), node(0, [1, 0, 0])]
        g = {"nodes": [{"translation": [3.048, 0, 0], "rotation": [0, q, 0, q], "children": [1]},
                       {"translation": [3.048, 0, 0]}]}
        prim = triangle()
        rot, at = hinge.scene.node_rest(g)[0][1]
        prim["pos"] = prim["pos"] @ rot.T + at
        for attr in ("nrm", "tan", "inc"):
            prim[attr][:, :3] = prim[attr][:, :3] @ rot.T
        with patch.object(hinge.scene, "primitives", return_value=[prim]):
            part = hinge.split_mesh(g, b"", nodes)[1][0]
        for attr in ("pos", "nrm", "tan", "inc", "idx"):
            np.testing.assert_allclose(part[attr], triangle()[attr], atol=1e-6)
        self.assertEqual(part["material"], "steel__lmobj")
        bad = [nodes[0], node(0, [0, 0, 0])]
        with self.assertRaisesRegex(ValueError, "rest pose"):
            hinge.split_mesh(g, b"", bad)

    def test_mixed_triangles_are_never_silently_attached_to_one_bone(self):
        prim = triangle()
        prim["node"][0] = 0
        nodes = [node(-1, [0, 0, 0]), node(0, [0, 0, 0])]
        with patch.object(hinge.scene, "primitives", return_value=[prim]):
            with self.assertRaisesRegex(ValueError, "spanning"):
                hinge.split_mesh({"nodes": [{"children": [1]}, {}]}, b"", nodes)

    def test_region_order_can_differ_from_node_order(self):
        rig = {"nodes": [node(-1, [0, 0, 0])] + [node(p, [0, 0, 0]) for p in (0, 0, 1)],
               "bodies": [{"node": n, "motion": 2} for n in (1, 3)]}
        kind = {"jointed": rig, "parts": [{"region": i, "node": n} for i, n in enumerate((1, 3, 2))],
                "meshes": [{"mesh": f"Piece{n}", "node": n} for n in (1, 2, 3)]}
        terrain = {}
        for part in kind["meshes"]:
            name = hinge.mesh_path("TST", part)
            terrain[name] = {"mesh": name, "pos": [3, -3, 5]}
        edits = hinge.actor_edits(kind, "TST", terrain, [1, -1, 2])
        self.assertIn("0|RuntimeRegions{default}|@clone=head", edits)
        for region, n, bone in (("default", 1, "root"), ("body", 3, "platform"), ("head", 2, "elevator_world")):
            p = f"0|RuntimeRegions{{{region}}}.Permutations{{default}}.StaticMeshes[0]"
            self.assertIn(f"{p}.Asset|/Game/MJOLNIR/Maps/TST/Piece{n}.Piece{n}", edits)
            self.assertIn(f"{p}.ParentBoneName|{bone}", edits)
            self.assertIn(f"{p}.Transform.Translation|2.000,-2.000,3.000", edits)

    def test_matching_graph_holds_parent_relative_rest_pose(self):
        rig = {"nodes": [node(-1, [0, 0, 0]), node(0, [0, 0, 1], (0, 1, 0, 0)),
                         node(0, [0.5, 0, 0]), node(1, [2, 0, 0])],
               "bodies": [{"node": n, "motion": 2} for n in (3, 1)]}
        spec = hinge.animation_spec(rig)
        graph = spec["nodes"]
        self.assertEqual([n["name"] for n in graph], ["arma2", "root", "arma1", "platform"])
        self.assertNotIn("parent", graph[0])
        self.assertEqual(graph[3]["parent"], "root")
        animation, = spec["animations"]
        self.assertEqual(animation["name"], "device:position")
        self.assertEqual(animation["frames"], 2)
        for named, source in zip(graph, rig["nodes"]):
            self.assertEqual(animation["nodes"][named["name"]],
                             {"translation": source["position"], "rotation": source["rotation"]})
        rig["nodes"][0]["position"] = [2, 0, 0]
        with self.assertRaisesRegex(ValueError, "identity base"):
            hinge.animation_spec(rig)

    def test_static_attachment_applies_rest_pose_in_unreal_axes(self):
        z = 2 ** -0.5
        rig = {"nodes": [node(-1, [4, 0, 0], (0, 0, 1, 0)), node(0, [0, 0, 0]),
                         node(0, [0, 1, 2], (0, 0, z, z))],
               "bodies": [{"motion": 2, "node": 1}, {"motion": 5, "node": 2}]}
        kind = {"parts": [{"region": 0, "node": 1}, {"region": 1, "node": 2}],
                "meshes": [{"mesh": "Deck", "node": 1}, {"mesh": "Support", "node": 2}],
                "jointed": rig}
        terrain = {}
        for part in kind["meshes"]:
            name = hinge.mesh_path("TST", part)
            terrain[name] = {"mesh": name, "pos": [3, -3, 5], "scale": [2, 2, 2]}
        edits = hinge.actor_edits(kind, "TST", terrain, [1, -1, 2])
        p = "0|RuntimeRegions{body}.Permutations{default}.StaticMeshes[0]"
        self.assertIn(f"{p}.ParentBoneName|root", edits)
        self.assertIn(f"{p}.Transform.Translation|-2.000,-306.800,612.600", edits)
        self.assertIn(f"{p}.Transform.Scale3D|2.00000,2.00000,2.00000", edits)
        self.assertIn("0|RuntimeRegions{default}.Permutations{default}.StaticMeshes[0].ParentBoneName|platform", edits)

    def test_unrepresented_moving_chain_fails_before_suppressing_static_mesh(self):
        rig = {"nodes": [node(-1, [0, 0, 0])] + [node(0, [0, 0, 0])] * 3}
        for movers in ([], [0], [1, 2], [1, 2, 3]):
            rig["bodies"] = [{"motion": 2, "node": i} for i in movers]
            with self.assertRaisesRegex(ValueError, "moving nodes"):
                hinge.bone_bindings(rig)
        rig["bodies"] = [{"motion": 2, "node": 1}]
        rig["nodes"][2] = node(1, [0, 0, 0])
        with self.assertRaisesRegex(ValueError, "fixed supports"):
            hinge.bone_bindings(rig)

    def test_collision_and_skeleton_agree_on_hierarchy(self):
        rig = {"nodes": [node(-1, [0, 0, 0]), node(0, [1, 0, 0]), node(0, [0, 2, 0]), node(1, [0, 0, 3])],
               "bodies": [{"node": n, "motion": 2} for n in (1, 3)],
               "materials": [{"game_material": "wood"}, {"game_material": "metal"}], "collision": [{}, {}, {}]}
        skel, coll = hinge.field_sets(rig)
        for table in skel, coll:
            self.assertIn('nodes[1].name="root"', table)
            self.assertIn('nodes[3].name="platform"', table)
            self.assertIn("nodes[1].next sibling node=#2", table)
            self.assertIn("nodes[1].first child node=#3", table)
            self.assertIn("nodes[3].parent node=#1", table)
            self.assertIn('regions[2].name="head"', table)
        self.assertIn("nodes[3].inverse position=(-1, 0, -3)", skel)
        self.assertIn("runtime node orientations[3].translation=(0, 0, 3)", skel)
        self.assertIn('materials[1].name="metal"', coll)


class HingePlan(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.out = self.root / "props"
        self.rig = {"nodes": [node(-1, [0, 0, 0]), node(0, [0, 0, 0])],
                    "bodies": [{"node": 1, "motion": 2}],
                    "collision": [{"node": 1, "material": 0, "bsp": "target.json"}],
                    "materials": [{"game_material": "steel"}]}
        entry = {"tag_class": "bloc", "asset": "props/bridge", "model": "bridge.gltf", "h2_jointed": self.rig}
        self.entries = [{"asset": "props/fence"}, {**entry, "pos": [1, 2, 3]}, {**entry, "pos": [2, 3, 4]}]
        (self.root / "placement.json").write_text(json.dumps({"entries": self.entries}), encoding="utf-8")

    def test_opt_in_creates_one_mesh_for_two_live_bridges_and_skips_both_static_copies(self):
        g = {"nodes": [{"children": [1]}, {}]}
        surfaces = {"surfaces": [[0, 0, 0, 0, 0]]}
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(plan(self.root, self.out, "TST")["skip_entries"], [])
            with patch.object(hinge.scene, "load_gltf", return_value=(g, b"")), \
                    patch.object(hinge.scene, "primitives", return_value=[triangle()]), \
                    patch("merge_ce_collision.load_collision_arrays", return_value=(None, None, surfaces)):
                doc = plan(self.root, self.out, "TST", jointed=True)
        self.assertEqual(doc["skip_entries"], [1, 2])
        self.assertEqual(json.loads((self.out / "collision.json").read_bytes())["skip_entries"], [1, 2])
        self.assertEqual(len(doc["types"]), 1)
        self.assertEqual(len(doc["types"][0]["meshes"]), 1)
        self.assertEqual(doc["types"][0]["placements"], [1, 2])

    def test_jointed_build_includes_an_animation_graph_for_the_moving_actor(self):
        kind = {"jointed": self.rig, "actor": "/Game/MJOLNIR/Maps/TST/Machines/BP_Deck",
                "asset": "props/bridge", "placements": [1], "meshes": [{"mesh": "Deck"}]}
        with patch.object(hinge.subprocess, "run"), patch.object(hinge, "build_geometry"), \
                patch.object(hinge, "build_animation") as build:
            built = hinge.build_tags(kind, "tag", "base", "TST", "out", "paks", "cli")
        build.assert_called_once_with(self.rig, "tag", "base", "out", "paks", "cli")
        self.assertEqual(built["tags"], [f"base-{suffix}_P" for suffix in "PHCLSJA"])

    def test_refuse_to_redirect_shots_from_a_second_material(self):
        surfaces = {"surfaces": [[0, 0, 0, 0, 0], [0, 0, 0, 0, 1]]}
        with patch("merge_ce_collision.load_collision_arrays", return_value=(None, None, surfaces)):
            with self.assertRaisesRegex(ValueError, "mixed damage sections"):
                plan(self.root, self.out, "TST", jointed=True)

    def test_exact_pivot_and_no_second_mesh_or_lua_dressing(self):
        path = self.root / "props.json"
        spec = {"jointed": True, "placements": [1, 2], "meshes": ["latch", "bridge"], "crate": "hinge"}
        path.write_text(json.dumps([spec]), encoding="utf-8")
        decor = [{"mesh": name} for name in ("latch", "bridge", "building")]
        level = {"blam": {"objects": []}}
        add_physics_props(level, decor, path, {"entries": self.entries}, lambda xyz: xyz, None, [0, 0, 0])
        self.assertNotIn("dress", level)
        self.assertEqual(decor, [{"mesh": "building"}])
        self.assertEqual([obj["pos"] for obj in level["blam"]["objects"]], [[1, 2, 3], [2, 3, 4]])
        with self.assertRaisesRegex(SystemExit, "mesh missing"):
            add_physics_props(level, decor, path, {"entries": self.entries}, lambda xyz: xyz, None, [0, 0, 0])


if __name__ == "__main__":
    unittest.main()
