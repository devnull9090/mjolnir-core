"""The release gate needs positive evidence before retiring legacy spawn labels."""
import contextlib
import copy
import io
import json
import math
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from h2_spawn_migration import FLAGS, LABEL, NONE, START, TEAM
from release_loss import lost, main

RESPAWN = r"objects\mjolnir\xyz\player_respawn"
FILES = ["content/pakchunk986-MJOLNIRMACH-XYZ-RESPAWN_P" + ext for ext in (".utoc", ".ucas")]


def zone(x, team):
    return {"pos": [x, 0, 0], "inner": 1, "outer": 2, "lower": 2, "upper": 2,
            "game_mask": 8, "team_mask": team, "weight": 2, "flags": 0}


def spawn(point, label, tag=START, hidden=False):
    fields = {LABEL: label, TEAM: "neutral"}
    if hidden:
        fields[FLAGS] = "0x4"
    return {"tag": tag, "group": "scenery", "pos": list(point["pos"]), "rot": [0, point["yaw"], 0], "set": fields}


class MigrationTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "staging").mkdir()
        self.manifest = {"map_name": "example", "game": "halo2", "source": "halo2_mcc",
                         "map_type": "Multiplayer", "placements": {"player_starts": 2}}
        self.placement = {"player_starts": [{"pos": [0, 0, 0], "facing": 0}, {"pos": [10, 0, 0], "facing": math.pi / 2}],
                          "spawn_zones": {"initial": [zone(0, 1), zone(10, 2)], "respawn": [zone(0, 1), zone(10, 2)]}}
        self.write("XYZ.registration.json", {"code": "XYZ", "title": "Example"})
        self.write("example.sbsp.transform.json", {"delta": [0, 1, 0]})
        left = {"pos": [0, -304.8, 304.8], "yaw": 0}
        right = {"pos": [3048, -304.8, 304.8], "yaw": -90}
        self.old = {"name": "example", "game": "halo2", "title": "Example", "modes": ["ctf", "slayer"],
                    "blam": {"player_starts": [left, right], "objects": []}}
        self.new = copy.deepcopy(self.old)
        self.old["spawn_sets"] = [{"label": "spawn_set_0", "families": ["king", "slayer"]}]
        self.old_rows = self.old["blam"]["objects"]
        self.old_rows.extend([spawn(left, NONE), spawn(right, "spawn_set_0", hidden=True)])
        self.rows = self.new["blam"]["objects"]
        for pt, team in ((left, "red"), (right, "blue")):
            self.rows.extend([spawn(pt, "ctf_spawn_" + team, hidden=True), spawn(pt, "ctf_spawn_" + team, RESPAWN)])
        # A box used by the CTF return plane retains the label, not the old owner.
        self.rows.append({"tag": r"objects\multi\ctf\flag_stand", "group": "scenery",
                          "set": {LABEL: NONE, TEAM: "eighth party", FLAGS: "0x4", "multiplayer data.spawn order": "101",
                                  "multiplayer data.boundary shape": "box"}})

    def write(self, name, obj):
        (self.root / name).write_text(json.dumps(obj), encoding="utf-8")

    def compare(self, files=FILES):
        self.write("staging/manifest.json", self.manifest)
        self.write("staging/placement.json", self.placement)
        return lost([], self.old, files, self.new, h2_conversion=self.root)

    def rejected(self):
        problems = self.compare()
        self.assertTrue(problems[0].startswith("Halo 2 spawn migration failed"), problems)
        self.assertEqual(problems[1:], lost([], self.old, FILES, self.new))

    def test_default_is_strict_and_proof_is_opt_in(self):
        self.assertEqual(len(lost([], self.old, FILES, self.new)), 3)
        self.assertEqual(self.compare(), [])
        self.assertEqual(len(lost([], self.old, FILES, self.new)), 3)

    def test_neutral_label_can_retire_without_a_return_box(self):
        self.rows.pop()
        self.assertEqual(self.compare(), [])

    def test_duplicate_position_requires_actual_legacy_facing(self):
        self.placement["player_starts"].append({"pos": [0.004, 0, 0], "facing": math.pi})
        self.manifest["placements"]["player_starts"] += 1
        left = {"pos": [1.2, -304.8, 304.8], "yaw": -180}
        self.old["blam"]["player_starts"][0] = left
        self.old_rows[0] = spawn(left, NONE)
        self.assertEqual(self.compare(), [])
        left["yaw"] += 0.1
        self.old_rows[0] = spawn(left, NONE)
        self.rejected()

    def test_wrong_source_or_missing_local_tag(self):
        self.assertTrue(self.compare(FILES[:1]))
        self.manifest["map_name"] = "other"
        self.rejected()

    def test_legacy_label_used_by_equipment(self):
        self.old["blam"]["equipment"] = [{"type": "ammo", "set": {LABEL: "spawn_set_0"}}]
        self.rejected()

    def test_label_used_by_non_spawn(self):
        self.old_rows.append({"group": "crates", "tag": "box", "set": {LABEL: NONE, TEAM: "neutral"}})
        self.rejected()

    def test_preserve_unrelated_loss(self):
        self.old_rows.append({"group": "scenery", "tag": "hill", "set": {LABEL: "koth_hill"}})
        self.assertEqual(self.compare(), ["objects labelled koth_hill"])

    def test_missing_legacy_position_even_if_new_data_is_consistent(self):
        self.old["blam"]["player_starts"].append({"pos": [700, 0, 0], "yaw": 50})
        self.rejected()

    def test_lost_legacy_team_eligibility(self):
        self.old_rows.append(spawn(self.old["blam"]["player_starts"][0], "ctf_spawn_blue", hidden=True))
        self.rejected()

    def test_missing_start(self):
        self.new["blam"]["player_starts"].pop()
        self.rejected()

    def test_changed_start_facing(self):
        self.new["blam"]["player_starts"][1]["yaw"] = 90
        self.rejected()

    def test_changed_object_facing(self):
        self.rows[1]["rot"][1] = 10
        self.rejected()

    def test_missing_respawn_or_wrong_score(self):
        self.rows.pop(1)
        self.rejected()

    def test_changed_initial_zone(self):
        self.placement["spawn_zones"]["initial"][0]["team_mask"] = 2
        self.rejected()

    def test_changed_respawn_zone(self):
        self.placement["spawn_zones"]["respawn"][0]["weight"] = -100
        self.rejected()

    def test_non_ctf_zone_excludes_a_position(self):
        self.placement["spawn_zones"]["respawn"].append(dict(zone(0, 0), game_mask=1, weight=-4))
        self.rejected()

    def test_visible_ctf_opening(self):
        del self.rows[0]["set"][FLAGS]
        self.rejected()

    def test_no_collapsing_distinct_legacy_starts(self):
        self.placement["player_starts"].append({"pos": [0.004, 0, 0], "facing": math.pi})
        self.manifest["placements"]["player_starts"] += 1
        left = {"pos": [1.2, -304.8, 304.8], "yaw": -180}
        self.old["blam"]["player_starts"].append(left)
        self.old_rows.append(spawn(left, NONE))
        self.rejected()

    def test_retired_label_reused_on_another_object(self):
        self.rows[-1]["set"][LABEL] = "spawn_set_0"
        self.rejected()

    def test_wrong_return_box_team(self):
        self.rows[-1]["set"][TEAM] = "neutral"
        self.rejected()

    def test_malformed_conversion_is_a_failure(self):
        self.placement.pop("spawn_zones")
        self.rejected()

    def test_team_position_preserved_as_respawn(self):
        self.old_rows.append(spawn(self.old["blam"]["player_starts"][0], "ctf_spawn_red", hidden=True))
        self.assertEqual(self.compare(), [])

    def test_shared_ordinary_point_must_be_visible_exactly_once(self):
        self.placement["spawn_zones"]["respawn"][0]["team_mask"] = 3
        shared = spawn(self.old["blam"]["player_starts"][0], "ctf_spawn_blue", RESPAWN, hidden=True)
        self.rows.insert(2, shared)
        self.assertEqual(self.compare(), [])
        shared["set"].pop(FLAGS)
        self.rejected()

    def test_command_line_compares_archives_with_explicit_conversion(self):
        self.compare()
        args = ["release_loss.py"]
        for name, level in (("old", self.old), ("new", self.new)):
            path = self.root / (name + ".mjolnir")
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("map/level.json", json.dumps(level))
                for filename in FILES:
                    archive.writestr(filename, "test")
            args.append(str(path))
        with contextlib.redirect_stdout(io.StringIO()), patch("sys.argv", args):
            with self.assertRaises(SystemExit) as result:
                main()
            self.assertEqual(result.exception.code, 1)
        with contextlib.redirect_stdout(io.StringIO()) as output, patch("sys.argv", [*args, "--h2-conversion", str(self.root)]):
            main()
        self.assertIn("verified Halo 2 player starts", output.getvalue())
