"""Regression checks for carrying the loose crates from an earlier remaster."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import h2_breakable_props as props


class RetainedPropsTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.out = self.root / "props"
        output = redirect_stdout(StringIO())
        output.__enter__()
        self.addCleanup(output.__exit__, None, None, None)
        self.write("manifest.json", {"source": "halo2_mcc", "map_name": "test_map"})
        self.write("shape.gltf", {
            "buffers": [{"uri": "shape.bin"}], "materials": [{"name": "metal"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "accessors": [{"min": [-1, -0.762, -0.5], "max": [1, 1.524, 0.5]}],
        })
        (self.root / "shape.bin").write_bytes(b"model")
        self.body = {"bodies": 1, "constraints": 0, "mass": 450}
        self.entry = {"asset": r"props\drum", "tag_class": "bloc", "model": "shape.gltf",
                      "pos": [1, 2, 3], "h2_physics": self.body}
        self.old = {"group": "crates", "tag": r"objects\mjolnir\tst\drum\drum",
                    "pos": [304.8, -609.6, 920.5], "rot": [0, 20, 0], "set": {}}
        self.level = {"game": "halo2", "name": "test_map", "blam": {"objects": [self.old]}}

    def write(self, name, value):
        path = self.root / name
        path.write_text(json.dumps(value), encoding="utf-8")
        return path

    def plan(self, entries, keep=True, **args):
        self.write("placement.json", {"entries": entries})
        if keep:
            args["retain_props"] = self.write("old.json", self.level)
        return props.plan(self.root, str(self.out), "TST", **args)

    def tags(self):
        with patch.object(props.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, "ok")) as run:
            props.tags(self.out, self.root / "machines", "TST", "paks", "mjolnir")
        return [c.args[0] for c in run.call_args_list], json.loads(
            (self.out / "physics_props.json").read_text(encoding="utf-8"))

    def test_only_released_positions_move_and_shape_keeps_model_origin(self):
        entries = [{**self.entry, "pos": [0, 0, 0]}, self.entry, self.entry]
        self.assertEqual(self.plan(entries, keep=False)["skip_entries"], [])
        plan = self.plan(entries)
        self.assertEqual(plan["skip_entries"], [1])
        self.assertEqual(plan["types"][0]["placements"], [1])
        self.assertEqual(json.loads((self.out / "collision.json").read_text())["skip_entries"], [1])
        args, specs = self.tags()
        self.assertEqual(specs[0]["crate"], self.old["tag"])
        self.assertEqual(specs[0]["foot"], 0)
        self.assertNotIn("h2_death", specs[0])
        self.assertNotIn("death_fx", specs[0])
        cmd = args[0]
        self.assertNotIn("--die", cmd)
        self.assertNotIn("--explode", cmd)
        self.assertEqual(cmd[cmd.index("--height") + 1], "0.5000")
        self.assertEqual(cmd[cmd.index("--bottom") + 1], "-0.2500")
        self.assertEqual(cmd[cmd.index("--mass-scale") + 1], "0.5")

    def test_breakables_keep_their_foot_and_death_response(self):
        self.old["pos"][-1] = 844.3
        for blast in [False, True]:
            response = {"flags": 1, "effect": "break", "damage_effect": "blast" if blast else None}
            entry = {**self.entry, "h2_damage": {"vitality": 17, "responses": [response]}}
            plan = self.plan([entry])
            self.assertEqual(plan["types"][0]["blast"], blast)
            args, specs = self.tags()
            cmd = args[0]
            self.assertEqual(cmd[cmd.index("--explode" if blast else "--die") + 1], "17")
            self.assertEqual(cmd[cmd.index("--height") + 1], "0.7500")
            self.assertEqual(cmd[cmd.index("--bottom") + 1], "0")
            self.assertEqual(specs[0]["foot"], -0.25)
            self.assertEqual(specs[0]["h2_death"]["effect"], "break")

    def test_occluders_and_collision_drop_the_same_placement(self):
        import merge_ce_scene as merge

        self.write("collision.json", {"triangles": [0, 0, 0, 1, 0, 0, 0, 1, 0]})
        first = {**self.entry, "kind": "scenery", "collision": "collision.json"}
        entries = [first, {**first, "pos": [0, 0, 0]}]
        plan = self.plan(entries)
        moving = merge.moving_indices(plan, entries)
        self.assertEqual(moving, {0})
        target = self.root / "occluders.gltf"
        merge.write_occluders(self.root, {"entries": entries}, str(target), skip=moving)
        g, data = merge.load_gltf(str(target))
        pos = merge.accessor(g, data, g["meshes"][0]["primitives"][0]["attributes"]["POSITION"])
        self.assertEqual(len(pos), 3)
        self.assertEqual(pos[0].tolist(), [0, 0, 0])
        with self.assertRaisesRegex(SystemExit, "exclusions differ"):
            merge.moving_indices({**plan, "skip_entries": [1]}, entries)
        with self.assertRaisesRegex(SystemExit, "bad simulation prop"):
            merge.moving_indices(plan, [{"asset": "changed"}])
        with self.assertRaisesRegex(SystemExit, "bad simulation prop"):
            merge.moving_indices({**plan, "types": plan["types"] * 2}, entries)

    def test_delta_and_reordered_entries(self):
        entry = {**self.entry, "pos": [0, 4, 2]}
        self.assertEqual(self.plan([{}, {}, entry], delta=(1, -2, 1))["skip_entries"], [2])

    def test_missing_or_changed_body_does_not_silently_become_static(self):
        for override in [{"tag_class": "scen"}, {"model": None}, {"h2_physics": None},
                         {"h2_physics": {**self.body, "bodies": 2}},
                         {"h2_physics": {**self.body, "constraints": 1}},
                         {"h2_damage": {"vitality": 1, "responses": []}},
                         {"pos": [1, 1, 3]}]:
            with self.subTest(override=override), self.assertRaisesRegex(SystemExit, "reviewed removals"):
                self.plan([{**self.entry, **override}])

    def test_only_exact_reviewed_removals_and_multiplicity(self):
        other = {**self.old, "rot": [0, 90, 0]}
        self.level["blam"]["objects"].append(other)
        bad = self.write("bad.json", [self.old])
        good = self.write("good.json", [other])
        with self.assertRaisesRegex(SystemExit, "reviewed removals"):
            self.plan([self.entry], removed_props=bad)
        self.assertEqual(self.plan([self.entry], removed_props=good)["skip_entries"], [0])
        with self.assertRaisesRegex(SystemExit, "reviewed removals"):
            self.plan([self.entry, self.entry], removed_props=good)
        with self.assertRaisesRegex(SystemExit, "needs --retain"):
            self.plan([self.entry], keep=False, removed_props=good)

    def test_reject_different_game_map_or_code(self):
        with self.assertRaisesRegex(SystemExit, "same map"):
            self.write("manifest.json", {"source": "halo3_mcc", "map_name": "test_map"})
            self.plan([self.entry])
        self.write("manifest.json", {"source": "halo2_mcc", "map_name": "test_map"})
        with self.assertRaisesRegex(SystemExit, "same map"):
            self.level["name"] = "other"
            self.plan([self.entry])
        self.level["name"] = "test_map"
        self.old["tag"] = self.old["tag"].replace("tst", "abc")
        with self.assertRaisesRegex(SystemExit, "generated crate tags"):
            self.plan([self.entry])
