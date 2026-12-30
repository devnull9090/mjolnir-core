import copy
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from add_named_locations import read_source, updated_level
from add_netgame import splice
from gen_ce_level import staged_named_locations, to_ue_from
from h2_remaster import check_assembly


class NamedLocations(unittest.TestCase):
    def setUp(self):
        self.data = {
            "names": ["unused", "a", "a", "b"],
            "labels": {"a": {"en": "Top", "es-419": "Arriba"}, "b": {"en": "Floor"}},
            "volumes": [
                {"key": key, "height": 2, "sink": -0.5,
                 "points": [[0, 0, 0, 1, 2], [1, 0, 0, 3, 4], [1, 2, 3, 5, 6]]}
                for key in ("b", "a", "b")
            ],
        }
        self.source = {"game": "haloreach", "name": "x", "named_locations": self.data}
        self.level = {"name": "x", "game": "haloreach", "blam": {
            "objects": [], "player_starts": [{"pos": [0, 0, 0]}], "weapons": [], "equipment": [],
        }}
        self.transform = {"delta": [2, 1, -4]}

    def convert(self):
        return staged_named_locations(self.source, to_ue_from(self.transform))

    def test_saved_probe_works_without_cli_or_generator(self):
        with TemporaryDirectory() as tmp:
            old, probe, transform, new = (Path(tmp) / f"{s}.json" for s in ("old", "probe", "delta", "new"))
            self.source["hill_points"] = []
            for path, data in ((old, self.level), (probe, self.source), (transform, self.transform)):
                path.write_text(json.dumps(data), encoding="utf-8")
            script = Path(__file__).resolve().with_name("add_named_locations.py")
            command = [sys.executable, "-I", script, old, probe, "--cli", "missing-cli", "--out", new]
            run = subprocess.run(command, cwd=tmp, capture_output=True)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn(b"original --transform", run.stderr)
            self.assertFalse(new.exists())
            subprocess.run(command + ["--transform", transform], cwd=tmp, capture_output=True, check=True)
            self.assertEqual(json.loads(new.read_bytes()), updated_level(self.level, self.source, self.transform))
            self.assertEqual(json.loads(old.read_bytes()), self.level)

    def test_saved_probe_rejects_level_file(self):
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "wrong.json"
            path.write_text(json.dumps(self.level), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "cache locations"):
                read_source(path, "missing-cli")

    def test_order_coordinates_and_negative_sink(self):
        source = copy.deepcopy(self.source)
        places = self.convert()
        self.assertEqual(places["names"], ["unused", "a", "a", "b"])
        self.assertEqual(places["labels"]["a"]["es-419"], "Arriba")
        self.assertEqual([v["key"] for v in places["volumes"]], ["b", "a", "b"])
        row = places["volumes"][0]
        self.assertEqual(row["points"][2], [914.4, -914.4, -304.8, 5, 6])
        self.assertEqual((row["height"], row["sink"]), (609.6, -152.4))
        self.assertEqual(self.source, source)

    def test_missing_or_incomplete_join(self):
        self.assertIsNone(staged_named_locations({"trigger_volumes": [1]}, lambda _: None))
        self.data["labels"]["a"] = {"en": "  "}
        self.data["volumes"].append({"key": "b", "points": []})
        self.assertEqual(len(self.convert()["volumes"]), 2)
        self.data["names"].remove("b")
        self.assertIsNone(self.convert())

    def test_limits_include_unused_slots(self):
        self.data["names"].extend(["filler"] * 251)
        self.assertEqual(len(self.convert()["names"]), 255)
        self.data["names"].append("too many")
        with self.assertRaisesRegex(ValueError, "limits"):
            self.convert()

    def test_remaster_must_preserve_places_and_later_fields(self):
        self.level["landscape"] = {"mesh": "terrain"}
        updated = updated_level(self.level, self.source, self.transform)
        self.assertEqual(updated["landscape"], self.level["landscape"])
        check_assembly("TST", {}, updated, copy.deepcopy(updated))
        with self.assertRaisesRegex(SystemExit, "named_locations"):
            check_assembly("TST", {}, updated, self.level)

    def test_h2_alignment_and_exact_radius(self):
        self.level.update(game="halo2", markers=[{"type": "hill", "pos": [914.4, -914.4, -304.8]}])
        self.source.update(game="halo2", hill_points=[[1, 2, 3]])
        self.data.update(volumes=[], territories=[
            {"id": 1, "key": "b", "markers": [[1, 2, 3], [0, 0, 0]], "radius": 2, "above": 1, "below": 0.5},
        ])
        with self.assertRaisesRegex(ValueError, "hill locations"):
            updated_level(self.level, self.source)
        result = updated_level(self.level, self.source, self.transform)
        region = result["blam"].pop("named_locations")["territories"][0]
        self.assertEqual(region["markers"][0], self.level["markers"][0]["pos"])
        self.assertEqual((region["radius"], region["above"], region["below"]), (609.6, 304.8, 152.4))
        self.assertEqual(result, self.level)

    def test_backfill_refuses_mismatches_and_keeps_authored_regions(self):
        self.level["canvas"] = {"scenario": "B40"}
        with self.assertRaisesRegex(ValueError, "different canvas"):
            updated_level(self.level, self.source, dict(self.transform, canvas="C10"))
        with self.assertRaisesRegex(ValueError, "transform"):
            updated_level(self.level, self.source)
        for transform in ({}, {"delta": [1, 2]}, {"delta": [1, float("inf"), 3]}):
            with self.assertRaisesRegex(ValueError, "transform"):
                updated_level(self.level, self.source, transform)
        with self.assertRaisesRegex(ValueError, "differs"):
            updated_level(self.level, dict(self.source, name="y"), self.transform)
        fresh = updated_level(self.level, self.source, self.transform)
        with self.assertRaisesRegex(ValueError, "already"):
            updated_level(fresh, self.source, self.transform)
        merged, why = splice(self.level, fresh)
        self.assertIsNone(why)
        self.assertEqual(merged, fresh)
        merged["blam"]["named_locations"]["labels"]["a"]["en"] = "Authored"
        self.assertEqual(splice(merged, fresh)[0], merged)
        self.assertEqual(splice(self.level, fresh, spawns_only=True)[0], self.level)
        self.assertIsNone(splice(self.level, dict(fresh, name="y"))[0])
        changed = copy.deepcopy(fresh)
        changed["blam"].pop("player_starts")
        self.assertIsNone(splice(self.level, changed)[0])
        changed = copy.deepcopy(self.level)
        changed["blam"]["player_starts"].append({"pos": [0, 10, 0]})
        self.assertIsNone(splice(changed, fresh)[0])


if __name__ == "__main__":
    unittest.main()
