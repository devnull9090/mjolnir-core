"""A rebuilt pack is refused when it has none of something its last release has."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
import zipfile

import pack_remastered
import release_loss
import repair_h2_decals

LABEL = "multiplayer data.megalo label"
TEAM = "multiplayer data.owner team"


def placed(group, label=None, team=None):
    made = {"group": group, "tag": "t", "set": {}}
    if label:
        made["set"][LABEL] = label
    if team:
        made["set"][TEAM] = team
    return made


def full():
    """A release with objectives, devices, a script and a custom vehicle."""
    names = ["mjolnir.json", "map/level.json", "map/bots.json", "map/vehicle_sounds.json",
             "map/decals/a.png", "map/decals/b.png",
             "content/pakchunk997-MJOLNIRMAP-AAA_P.utoc", "content/pakchunk997-MJOLNIRMAP-AAA_P.ucas",
             "content/pakchunk986-MJOLNIRMACH-AAA-0C_P.utoc", "content/pakchunk986-MJOLNIRMACH-AAA-1C_P.utoc",
             "content/pakchunk996-MJOLNIRVVEHI-AAA_P.utoc"]
    level = {"modes": ["slayer", "ctf", "koth"], "koth_hills": [[0, 0, 0, 1]], "devices": [{"name": "gate"}],
             "blam": {"script": "aaa.hsc", "trigger_volumes": [{}], "bots": {"count": 15},
                      "objects": [placed("scenery", "koth_hill", "eighth party"),
                                  placed("scenery", "ce_health_pack", "eighth party"),
                                  placed("scenery", "ce_health_pack", "eighth party"),
                                  placed("machines"), placed("machines"), placed("controls")],
                      "vehicles": [{"type": "warthog"}, {"type": "warthog", "tag": "objects\\mjolnir\\aaa\\mongoose"}]}}
    return names, level


class ProjectedDecalTest(unittest.TestCase):
    def setUp(self):
        import numpy as np
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.stage = self.root / "staging"
        self.stage.mkdir()
        self.manifest = dict(source="halo2_mcc", map_name="example", game="halo2", placements={"decals": 2})
        self.picture = dict(pos=[0, 0, 0], texture="picture.png", aspect=2.0, radius=0.28,
                            projection=dict(size=[0.56, 1.12], center=[0, 0], cast=[1, 0, -1], turn=None))
        # Skipping a placement without a texture does not renumber the next picture.
        self.save_stage()
        (self.root / "example.sbsp.transform.json").write_text('{"delta": [0,0,0]}')
        (self.root / "scene.gltf").touch()
        wall = np.array([[[-4, 0, -4], [-4, 0, 4], [4, 0, 0]]], dtype=float)
        triangles = patch("upgrade_ce_map.scene_triangles", return_value=wall)
        triangles.start()
        self.addCleanup(triangles.stop)
        self.decal = dict(id="h2_decal_1", mesh="/Engine/BasicShapes/Plane.Plane",
                          pos=[0, 0, 1], rot=[0, 360, 0], scale=[1.707, 3.414, 1],
                          materials=[{"textures": {"Base": "/Game/Remaster/T_picture.T_picture"}}])
        self.level = dict(game="halo2", name="example", decor=[{"id": "tree"}, self.decal])

    def save_stage(self):
        (self.stage / "manifest.json").write_text(json.dumps(self.manifest))
        (self.stage / "placement.json").write_text(json.dumps({"decals": [{}, self.picture]}))

    def test_remounted_texture_and_equivalent_turn_pass(self):
        self.assertEqual(release_loss.check_h2_decals(self.root, self.level), 1)

    def test_reprojection_keeps_materials_equivalent_turns_and_the_rest_of_the_level(self):
        level = self.level | {"ctf": {"stands": [1]}, "decor": [
            self.level["decor"][0], self.decal | {"scale": [0.85, 1.7, 1], "pos": [0, 1, 1], "custom": 7}]}
        original = json.dumps(level)
        updated, count = repair_h2_decals.corrected(self.root, level)
        self.assertEqual(count, 1)
        self.assertEqual(json.dumps(level), original)
        self.assertEqual(updated, level | {"decor": [level["decor"][0], self.decal | {"custom": 7}]})
        self.assertEqual(release_loss.check_h2_decals(self.root, updated), 1)
        self.assertEqual(repair_h2_decals.corrected(self.root, updated), (updated, 0))

    def test_reprojection_repairs_a_wrong_turn_but_never_guesses_a_picture(self):
        stale = self.decal | {"rot": [0, 90, 0]}
        level = self.level | {"decor": [stale]}
        updated, count = repair_h2_decals.corrected(self.root, level)
        self.assertEqual(count, 1)
        self.assertEqual(release_loss.check_h2_decals(self.root, updated), 1)
        self.assertEqual(updated["decor"][0] | {"rot": stale["rot"]}, stale)
        for fault in ({"materials": []}, {"mesh": "plane"}, {"id": "h2_decal_2"},
                      {"pos": [0, 1]}, {"rot": [0, float("nan"), 0]}):
            with self.subTest(fault=fault), self.assertRaises(ValueError):
                repair_h2_decals.corrected(self.root, level | {"decor": [stale | fault]})
        with self.assertRaisesRegex(ValueError, "duplicate"):
            repair_h2_decals.corrected(self.root, level | {"decor": [stale, stale]})

    def test_invalid_bsp_transform_fails_before_projection(self):
        (self.root / "example.sbsp.transform.json").write_text('{"delta": [NaN,0,0]}')
        with self.assertRaisesRegex(ValueError, "finite"):
            repair_h2_decals.corrected(self.root, self.level)

    def test_matching_pack_creates_no_output(self):
        archive = self.root / "example-1.0.0.mjolnir"
        with zipfile.ZipFile(archive, "w") as output:
            output.writestr("map/level.json", json.dumps(self.level))
            output.writestr("mjolnir.json", json.dumps({"map": {"code": "TST", "game": "halo2"}}))
        target = self.root / "rebuilt"
        self.assertIsNone(repair_h2_decals.repair(archive, self.root, target))
        self.assertFalse(target.exists())

    def test_archive_comparison_rejects_unrelated_changes_and_stale_signatures(self):
        def write(name, entries):
            path = self.root / name
            with zipfile.ZipFile(path, "w") as archive:
                for k, v in entries.items():
                    archive.writestr(k, json.dumps(v))
            return path

        before = {"mjolnir.json": {"version": "1.0.0", "deps": ["runtime"]},
                  "map/level.json": {}, "signature.json": {}, "content/scenario.ucas": "data"}
        after = {"mjolnir.json": {"version": "1.0.1", "deps": ["runtime"]},
                 "map/level.json": self.level, "content/scenario.ucas": "data"}
        with zipfile.ZipFile(write("before.zip", before)) as z:
            original = SimpleNamespace(z=z, names=z.namelist(), manifest=before["mjolnir.json"], version="1.0.1")
            repair_h2_decals.verify(original, write("after.zip", after), self.level)
            for fault in ({"content/scenario.ucas": "edit"}, {"signature.json": {}}, {"map/level.json": {}},
                          {"mjolnir.json": {"version": "1.0.1"}}):
                with self.subTest(fault=fault), self.assertRaises(ValueError):
                    repair_h2_decals.verify(original, write("after.zip", after | fault), self.level)

    def test_release_check_is_opt_in_and_rejects_stale_staging(self):
        archive = self.root / "candidate.mjolnir"
        with zipfile.ZipFile(archive, "w") as output:
            output.writestr("map/level.json", json.dumps(self.level))
        args = ["release_loss.py", str(archive), str(archive)]
        with patch("sys.argv", args), contextlib.redirect_stdout(io.StringIO()) as out:
            args.extend(["--h2-decals", str(self.root)])
            release_loss.main()
            self.assertIn("verified 1 projected Halo 2 decal", out.getvalue())
            del self.picture["projection"]
            self.save_stage()
            del args[-2:]
            release_loss.main()
            args.extend(["--h2-decals", str(self.root)])
            with self.assertRaises(SystemExit) as failed:
                release_loss.main()
        self.assertEqual(failed.exception.code, 1)
        self.assertIn("Missing projection data for 1 Halo 2 decal", out.getvalue())
        self.assertIn("mjolnir cache stage", out.getvalue())

    def test_an_empty_stage_cannot_justify_a_leftover_decal(self):
        self.manifest["placements"]["decals"] = 0
        self.save_stage()
        (self.stage / "placement.json").write_text('{"decals":[]}')
        empty = self.level | {"decor": []}
        self.assertEqual(release_loss.check_h2_decals(self.root, empty), 0)
        with self.assertRaisesRegex(ValueError, "unexpected"):
            release_loss.check_h2_decals(self.root, self.level)

    def test_missing_scene_cannot_hide_expected_decals(self):
        (self.root / "scene.gltf").unlink()
        with self.assertRaisesRegex(ValueError, "scene.gltf"):
            release_loss.check_h2_decals(self.root, self.level | {"decor": []})

    def test_mismatched_map_and_incomplete_stage_are_refused(self):
        for field, value in (("game", "halo3"), ("name", "other")):
            with self.assertRaisesRegex(ValueError, "matching Halo 2"):
                release_loss.check_h2_decals(self.root, self.level | {field: value})
        self.manifest["placements"]["decals"] = 3
        self.save_stage()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            release_loss.check_h2_decals(self.root, self.level)

    def test_missing_duplicate_and_unexpected_quads_are_refused(self):
        other = self.decal | {"id": "h2_decal_0"}
        for error, items in (("missing", []), ("duplicate", [self.decal] * 2), ("unexpected", [self.decal, other])):
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                release_loss.check_h2_decals(self.root, self.level | {"decor": items})

    def test_stale_size_turn_anchor_and_picture_are_refused(self):
        for field, value, error in (("scale", [0.853, 1.707, 1], "scale"),
                                    ("rot", [0, 90, 0], "rotation"),
                                    ("pos", [0, 8, 0], "pos"),
                                    ("mesh", "/Engine/BasicShapes/Cube.Cube", "quad"),
                                    ("materials", [{"textures": {"Base": "/Game/T_other.T_other",
                                                                 "Mask": "/Game/T_picture.T_picture"}}], "texture")):
            changed = self.decal | {field: value}
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "h2_decal_1 .*" + error):
                release_loss.check_h2_decals(self.root, self.level | {"decor": [changed]})


class KindsTest(unittest.TestCase):
    def test_a_container_is_its_family(self):
        self.assertEqual(release_loss.family("content/pakchunk986-MJOLNIRMACH-YOY-0C_P.utoc"), "MJOLNIRMACH")
        self.assertEqual(release_loss.family("pakchunk978-MJOLNIRLAND-BGL_P.ucas"), "MJOLNIRLAND")
        self.assertEqual(release_loss.family("content/pakchunk981-MJOLNIRH2-Windows.utoc"), "MJOLNIRH2")
        self.assertIsNone(release_loss.family("map/level.json"))

    def test_a_map_file_is_itself_and_a_folder_is_one_thing(self):
        self.assertEqual(release_loss.map_entry("map/vehicle_sounds.json"), "map/vehicle_sounds.json")
        self.assertEqual(release_loss.map_entry("map/decals/a.png"), "map/decals/")
        self.assertIsNone(release_loss.map_entry("content/pakchunk997-MJOLNIRMAP-AAA_P.utoc"))


class LostTest(unittest.TestCase):
    def test_the_same_release_loses_nothing(self):
        self.assertEqual(release_loss.lost(*full(), *full()), [])

    def test_fewer_of_a_kind_is_no_loss(self):
        names, level = full()
        names.remove("content/pakchunk986-MJOLNIRMACH-AAA-1C_P.utoc")
        names.remove("map/decals/b.png")
        del level["blam"]["objects"][3]   # one of two machines
        del level["blam"]["objects"][2]   # one of two health spots
        self.assertEqual(release_loss.lost(*full(), names, level), [])

    def test_more_is_no_loss(self):
        names, level = full()
        names.append("content/pakchunk970-MJOLNIRROCK-AAA_P.utoc")
        level["modes"].append("race")
        level["blam"]["objects"].append(placed("crates"))
        self.assertEqual(release_loss.lost(*full(), names, level), [])

    def test_a_rebuild_from_an_old_conversion_names_each_thing_it_dropped(self):
        # What the 2026-11-18 rebuild did to Yoyorast, in small.
        names = ["mjolnir.json", "map/level.json", "map/bots.json", "map/decals/a.png",
                 "content/pakchunk997-MJOLNIRMAP-AAA_P.utoc", "content/pakchunk997-MJOLNIRMAP-AAA_P.ucas"]
        level = {"modes": ["slayer", "ctf"],
                 "blam": {"objects": [placed("scenery", "ce_health_pack", "neutral")],
                          "vehicles": [{"type": "warthog"}, {"type": "warthog"}]}}
        self.assertEqual(release_loss.lost(*full(), names, level), sorted([
            "MJOLNIRMACH containers", "MJOLNIRVVEHI containers", "`blam.script`", "`blam.trigger_volumes`",
            "`devices` in the level file", "`koth_hills` in the level file",
            "ce_health_pack objects on the team `eighth party`", "controls in `blam.objects`",
            "machines in `blam.objects`", "map/vehicle_sounds.json", "objects labelled koth_hill",
            "the game type koth", "the vehicle objects\\mjolnir\\aaa\\mongoose"]))

    def test_a_weapon_type_and_game_type_pickups_are_kinds(self):
        old = {"blam": {"weapons": [{"type": "battle_rifle"}, {"type": "smg", "set": {release_loss.LABEL: "spawn_set_0"}}],
                        "equipment": [{"type": "ammo_box"}]},
               "starting_equipment": [{"families": ["slayer"]}]}
        new = {"blam": {"weapons": [{"type": "assault_rifle"}, {"type": "smg"}], "equipment": [{"type": "ammo_box"}]}}
        self.assertEqual(release_loss.lost([], old, [], new),
                         sorted(["`starting_equipment` in the level file", "the weapon battle_rifle",
                                 "weapons placed in some game types only"]))
        self.assertEqual(release_loss.lost([], old, [], old), [])

    def test_a_shipped_level_need_not_name_its_bots(self):
        names, level = full()
        del level["blam"]["bots"]
        self.assertEqual(release_loss.lost(*full(), names, level), [])

    def test_a_label_gone_is_one_loss_not_one_a_team(self):
        names, level = full()
        level["blam"]["objects"] = [o for o in level["blam"]["objects"] if o["set"].get(LABEL) != "ce_health_pack"]
        self.assertEqual(release_loss.lost(*full(), names, level), ["objects labelled ce_health_pack"])


class RefusalTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def archive(self, name, names, level):
        path = self.root / name
        with zipfile.ZipFile(path, "w") as z:
            for n in names:
                z.writestr(n, json.dumps(level) if n == "map/level.json" else "x")
        return str(path)

    def test_a_pack_that_lost_something_is_removed(self):
        names, level = full()
        level["modes"].remove("koth")
        new = self.archive("new.mjolnir", names, level)
        with self.assertRaises(SystemExit) as stop:
            pack_remastered.refuse_losses("AAA", new, full(), [])
        self.assertIn("the game type koth", str(stop.exception))
        self.assertFalse(Path(new).exists())

    def test_a_loss_that_is_meant_goes_through(self):
        names, level = full()
        level["modes"].remove("koth")
        new = self.archive("new.mjolnir", names, level)
        pack_remastered.refuse_losses("AAA", new, full(), ["game type koth"])
        self.assertTrue(Path(new).exists())

    def test_the_release_replaced_is_the_installed_one_or_the_pack_named(self):
        names, level = full()
        cache = self.root / "cache"
        for n in names:
            # The launcher's cache holds containers beside `map/`, not under `content/`.
            at = cache / (n[len("content/"):] if n.startswith("content/") else n)
            at.parent.mkdir(parents=True, exist_ok=True)
            at.write_text(json.dumps(level) if n == "map/level.json" else "x")
        installed = pack_remastered.replaced(str(cache), None)
        self.assertEqual(installed[1], level)
        self.assertEqual(release_loss.lost(*installed, *full()), [])
        self.assertEqual(release_loss.lost(*full(), *installed), [])
        named = pack_remastered.replaced(str(cache), self.archive("old.mjolnir", names, level))
        self.assertEqual(sorted(named[0]), sorted(names))


if __name__ == "__main__":
    unittest.main()
