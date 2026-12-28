"""The same fresh conversion supplies both the upgrade and the pack."""
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import h2_remaster


class FreshRemasterTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.conv, self.work = self.root / "conversion", self.root / "work"
        self.conf = {"level": "test.level.json", "sbsp": "test.sbsp", "conversion": "old",
                     "conversion_containers": True, "hub": "h2-test", "landscape": "LT1",
                     "vehicle_moves": {"turret": [3, 4, 5]}, "weather": "snow",
                     "scene": "scene", "mesh_container": "legacy", "netgame_level": "stale"}
        self.level = {"name": "test", "game": "halo2", "starting_equipment": [{}],
                      "blam": {"player_starts": [{}], "objects": [], "vehicles": [
                          {"pos": [1, 2, 3], "set": {"multiplayer data.megalo label": "turret"}}]}}
        self.write("test.level.json", self.level)
        self.write("staging/manifest.json", {"map_name": "test", "source": "halo2_mcc"})
        self.write("materials.spec.json", {"root": "/Game/MJOLNIR/Maps/TST"})
        self.write("test.sbsp.transform.json", {"delta": [0, 0, 0]})
        self.write("staging/placement.json", {"entries": []})
        self.write("props/plan.json", {"types": []})
        self.write("machines/machines.json", {})
        self.write("terrain.json", [])
        for ext in (".utoc", ".ucas"):
            self.write("pakchunk986-MJOLNIRMESH-TST_P" + ext, {})

    def write(self, file, data):
        path = self.conv / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(data), encoding="utf-8")
        return path

    def bind(self):
        return h2_remaster.bind("TST", self.conf, self.work, self.conv)

    def sea(self):
        return {"index": 0, "height": -3.0, "units": "halo_wu", "fov_radians": 1.1,
                "shader": "sea", "template": "water_static",
                "shoreline": {"kind": "water_edge_blend", "shaders": ["edge"]}}

    def test_configured_coast_uses_the_staged_height_before_ground_capture_and_pack(self):
        from upgrade_ce_map import flux_coast, sea_height

        sea = self.sea()
        manifest = {"source": "halo2_mcc", "map_name": "test", "bsps": [{"open_seas": [sea]}]}
        self.write("staging/manifest.json", manifest)
        self.conf["flux"] = {"coast": {"water": -903, "swell": 80, "max_ray": 1, "ground_mesh": True}}
        self.assertIs(h2_remaster.bind("TST", self.conf, self.work), self.conf)
        m = self.bind()
        self.assertEqual(m["flux"]["coast"], dict(self.conf["flux"]["coast"], water=-914.4))
        self.assertEqual(self.conf["flux"]["coast"]["water"], -903)
        self.assertEqual(m, h2_remaster.bind("TST", self.conf, self.work))
        self.assertEqual(sea_height(self.level, m), -914.4)
        land = {"rect": [0, 0, 1000, 1000]}
        coast = flux_coast(m["flux"]["coast"], land, "TST", self.level)
        old = flux_coast(self.conf["flux"]["coast"], land, "TST", self.level)
        self.assertEqual(coast, dict(old, water=-914.4))

        self.level["blam"]["vehicles"][0]["pos"] = [3, 4, 5]
        output = self.work / "TST/level.json"
        output.write_text(json.dumps(dict(self.level, flux=self.conf["flux"])), encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "assembled coast"):
            h2_remaster.bind("TST", self.conf, self.work, packing=True)
        output.write_text(json.dumps(dict(self.level, flux={"coast": coast})), encoding="utf-8")
        self.assertEqual(m, h2_remaster.bind("TST", self.conf, self.work, packing=True))
        sea["shader"] = "other"
        self.write("staging/manifest.json", manifest)
        with self.assertRaisesRegex(SystemExit, "changed remaster inputs"):
            h2_remaster.bind("TST", self.conf, self.work)

    def test_sea_metadata_never_adds_a_coast(self):
        self.write("staging/manifest.json", {"source": "halo2_mcc", "map_name": "test",
                                              "bsps": [{"open_seas": [self.sea()]}]})
        self.assertNotIn("flux", self.bind())

    def test_leave_incompatible_and_ambiguous_coast_recipes_alone(self):
        sea = self.sea()
        bsp = {"open_seas": [sea]}
        manifest = {"source": "halo2_mcc", "bsps": [bsp]}
        recipe = {"flux": {"coast": {"water": -903}}}
        transform = self.conv / "test.sbsp.transform.json"

        def height(doc=manifest, m=recipe, level=self.level):
            return h2_remaster.coast_water_cm(m, doc, level, transform)

        self.assertIsNone(height(m=dict(recipe, sea=False)))
        self.assertIsNone(height(m={"flux": {"domain": {}}}))
        self.assertIsNone(height(dict(manifest, source="halo1_mcc")))
        self.assertIsNone(height(dict(manifest, bsps=[bsp, bsp])))
        self.assertIsNone(height(dict(manifest, bsps=[{}])))
        self.assertIsNone(height(dict(manifest, bsps=[{"open_seas": [sea, sea]}])))
        for change in ({"units": "meters"}, {"height": float("nan")}, {"height": False},
                       {"shader": ""}, {"fov_radians": 0}, {"shoreline": None},
                       {"shoreline": {"kind": "projected_bitmap", "bitmap": "harbour"}}):
            with self.subTest(change=change):
                self.assertIsNone(height(dict(manifest, bsps=[{"open_seas": [dict(sea, **change)]}])))
        self.assertIsNone(height(level={"canvas": {"origin": [0, 0, 30]}}))
        self.write("test.sbsp.transform.json", {"delta": [0, 0, 3]})
        self.assertIsNone(height())

    def test_legacy_recipe_unchanged_until_explicit_selection(self):
        self.assertIs(h2_remaster.bind("TST", self.conf, self.work), self.conf)
        self.assertFalse(self.work.exists())
        m = self.bind()
        self.assertEqual(m["conversion"], str(self.conv.resolve()))
        self.assertTrue(m["map_mesh_chunk"])
        self.assertTrue(m["retain_conversion_packages"])
        self.assertEqual(m["vehicle_moves"], self.conf["vehicle_moves"])
        self.assertEqual(m["weather"], "snow")
        self.assertEqual(m["hub"], "h2-test")
        self.assertEqual(m["collision_hulls"], str((self.work / "hulls").resolve()))
        for field in ("scene", "mesh_container", "netgame_level"):
            self.assertNotIn(field, m)
            self.assertIn(field, self.conf)
        self.assertEqual(h2_remaster.bind("TST", self.conf, self.work), m)

    def test_released_foliage_density_is_kept_on_fresh_conversion(self):
        import upgrade_ce_map

        paths = {"conv": str(self.conv), "scene": str(self.conv), "land": str(self.conv),
                 "foliage": str(self.conv / "foliage"), "level": str(self.conv / "test.level.json")}

        def scatter(m):
            with patch.object(upgrade_ce_map, "run", return_value="scatter") as call:
                upgrade_ce_map.stage_foliage("TST", m, paths)
            return call.call_args.args[0]

        def cap(m):
            cmd = scatter(m)
            return cmd[cmd.index("--max-ground-area") + 1]

        self.assertNotIn("--max-ground-area", scatter(self.conf))
        self.assertEqual(cap(self.bind()), "0")
        explicit = h2_remaster.bind("TST", dict(self.conf, foliage_max_ground_area=500000),
                                    self.root / "override", self.conv)
        self.assertEqual(cap(explicit), "500000")
        for invalid in (-1, float("nan"), float("inf")):
            with self.assertRaisesRegex(ValueError, "foliage_max_ground_area"):
                scatter(dict(self.conf, foliage_max_ground_area=invalid))

    def test_no_mixed_staging_or_reuse_after_input_changes(self):
        self.write("staging/manifest.json", {"map_name": "another", "source": "halo2_mcc"})
        with self.assertRaisesRegex(SystemExit, "must match"):
            self.bind()
        self.write("staging/manifest.json", {"map_name": "test", "source": "halo2_mcc"})
        self.bind()
        self.write("pakchunk986-MJOLNIRMESH-TST_P.ucas", {"modified": True})
        with self.assertRaisesRegex(SystemExit, "changed remaster inputs"):
            h2_remaster.bind("TST", self.conf, self.work)

    def test_refuse_old_bake_or_incomplete_kit(self):
        self.write("test.level.json", {**self.level, "starting_equipment": []})
        with self.assertRaisesRegex(SystemExit, "starting kit"):
            self.bind()
        self.write("test.level.json", self.level)
        (self.work / "TST/bake").mkdir(parents=True)
        with self.assertRaisesRegex(SystemExit, "fresh --work"):
            self.bind()

    def test_legacy_crates_and_drawings_must_survive_together(self):
        self.conf.update(doors="old", extra_decor="old", physics_props="old", h2_staging="old", redrawn=True)
        self.level["doors"] = [{"machines": [{}]}]
        self.write("test.level.json", self.level)
        crate = {"group": "crates", "tag": r"objects\mjolnir\tst\box\box", "pos": [0, 0, 6.1]}
        prev = self.write("previous.json", {**self.level, "blam": {"objects": [crate]},
                                           "art": "/Game/MJOLNIR/Landscape/LT1/Up/T_Box.T_Box"})
        with patch.dict(os.environ, H2_RETAIN_PROPS=str(prev), H2_REMOVED_PROPS=""):
            with self.assertRaisesRegex(SystemExit, "Missing from the new plan"):
                self.bind()
            self.write("props/plan.json", {"types": [{"leaf": "box", "placements": [0], "vitality": None}]})
            self.write("staging/placement.json", {"entries": [{"asset": r"props\box", "pos": [0, 0, 0]}]})
            with self.assertRaisesRegex(SystemExit, "missing redrawn PNGs"):
                self.bind()
            art = self.work / "TST/redrawn"
            art.mkdir(parents=True)
            (art / "T_Box.png").write_bytes(b"image")
            m = self.bind()
        for key in ("doors", "extra_decor", "physics_props"):
            self.assertNotIn(key, m)
        self.assertEqual(m["h2_staging"], str(self.conv.resolve() / "staging"))
        self.assertEqual(h2_remaster.bind("TST", self.conf, self.work), m)

    def test_packing_stops_if_assembled_level_loses_an_object(self):
        self.bind()
        output = self.work / "TST/level.json"
        self.level["blam"]["objects"] = [{"tag": "stale"}]
        output.write_text(json.dumps(self.level), encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "assembled objects"):
            h2_remaster.bind("TST", self.conf, self.work, packing=True)

    def test_stale_turret_and_missing_door_tag_are_rejected(self):
        self.level["doors"] = [{"machines": [{"containers": ["pakchunk986-MJOLNIRMACH-TST-G1C"]}]}]
        self.write("test.level.json", self.level)
        with self.assertRaisesRegex(SystemExit, "G1C_P"):
            self.bind()
        for ext in (".utoc", ".ucas"):
            self.write("machines/pakchunk986-MJOLNIRMACH-TST-G1C_P" + ext, {})
        self.bind()
        output = self.work / "TST/level.json"
        output.write_text(json.dumps(self.level), encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "vehicle turret"):
            h2_remaster.bind("TST", self.conf, self.work, packing=True)
        self.level["blam"]["vehicles"][0]["pos"] = [3, 4, 5]
        output.write_text(json.dumps(self.level), encoding="utf-8")
        self.assertTrue(h2_remaster.bind("TST", self.conf, self.work, packing=True)["map_mesh_chunk"])

    def test_lumen_cells_need_the_owned_path_even_when_the_shared_name_exists(self):
        import owned_map_cook
        from subprocess import CompletedProcess
        cells = self.work / "TST/lumen_chunks"
        cells.mkdir(parents=True)
        name = "SM_TST_Lumen_1"
        path = cells / (name + ".json")
        path.write_text("{}", encoding="utf-8")
        found = owned_map_cook.lumen_inputs("TST", {"lumen_chunks": 1000}, cells.parent)
        self.assertEqual(found, {name: path})
        owned = f"../../../Meteorite/Content/MJOLNIR/Maps/TST/Generated/{name}.uasset"
        with patch("owned_map_cook.subprocess.run") as run:
            run.return_value = CompletedProcess([], 0, stdout=owned.replace("Maps/TST/Generated", "CETrial"))
            with self.assertRaisesRegex(ValueError, "Missing or duplicate"):
                owned_map_cook.check_lumen_cells("TST", found, self.root, 1001, "unused")
            run.return_value = CompletedProcess([], 0, stdout=owned)
            owned_map_cook.check_lumen_cells("TST", found, self.root, 1001, "unused")

    def test_gate_needs_the_staged_flags_and_the_matching_control_group(self):
        group = {"name": "entry", "flags": 1, "initial_value": 0.0}
        gate = {"h2_door": {"parts": [1]}, "h2_device": {"position_group": 0}}
        self.level["blam"].update(device_groups=[group], objects=[
            {"group": "machines", "position_group": "entry"}, {"group": "controls", "position_group": "entry"}])
        self.write("test.level.json", self.level)
        self.write("staging/placement.json", {"entries": [gate]})
        with self.assertRaisesRegex(SystemExit, "stale device group"):
            self.bind()
        gate["h2_device"]["position_group_name"] = "entry"
        gate["device_groups"] = {"position": {**group, "initial": 0.0}}
        switch = {**gate, "tag_class": "ctrl"}
        self.write("staging/placement.json", {"entries": [gate, switch], "device_groups": [group]})
        self.level["blam"]["device_groups"] = [{**group, "flags": 0}]
        self.write("test.level.json", self.level)
        with self.assertRaisesRegex(SystemExit, "stale device group"):
            self.bind()
        self.level["blam"]["device_groups"] = [group]
        self.level["blam"]["objects"][-1]["position_group"] = "other"
        self.write("test.level.json", self.level)
        with self.assertRaisesRegex(SystemExit, "missing controls"):
            self.bind()
        self.level["blam"]["objects"][-1]["position_group"] = "entry"
        self.write("test.level.json", self.level)
        self.assertTrue(self.bind()["conversion_containers"])

    def keypad(self, name="entry"):
        gate = {"name": name, "flags": 5, "initial_value": 0.0}
        other = {"name": "once", "flags": 1, "initial_value": 1.0}
        device = {"position_group": 0, "position_group_name": name}
        groups = {"position": dict(gate, initial=0.0)}
        door = {"h2_door": {"parts": [1]}, "h2_device": device, "device_groups": groups}
        switch = {"tag_class": "ctrl", "device_groups": groups,
                  "h2_device": dict(device, control={"type": 0, "trigger": 0})}
        source = [gate, other]
        self.level["blam"].update(device_groups=source, objects=[
            {"group": "machines", "position_group": name}, {"group": "controls", "position_group": name}])
        self.write("test.level.json", self.level)
        return door, switch, source

    def test_zanzibar_repeatable_keypad_changes_only_the_baked_position_group(self):
        import upgrade_ce_map

        door, switch, source = self.keypad("gate")
        self.write("staging/placement.json", {"entries": [door, switch], "device_groups": source})
        stock = h2_remaster.bind("TST", self.conf, self.root / "stock", self.conv)
        self.assertNotIn("baked_device_groups", stock)
        config = h2_remaster.read(Path(__file__).with_name("ce_upgrade_maps.json"))
        self.conf["repeatable_toggles"] = config["ZAN"]["repeatable_toggles"]
        recipe = self.bind()
        paths = upgrade_ce_map.paths("TST", dict(recipe, bots=False), str(self.work))
        level = json.loads(Path(paths["level"]).read_bytes())
        self.assertEqual(level["blam"]["device_groups"], [dict(source[0], flags=4), source[1]])
        base = self.conv / "test.level.json"
        self.assertEqual(json.loads(base.read_bytes())["blam"]["device_groups"], source)
        self.assertEqual(level["blam"]["objects"], self.level["blam"]["objects"])
        output = self.work / "TST/level.json"
        output.write_text(json.dumps(level), encoding="utf-8")
        h2_remaster.bind("TST", self.conf, self.work, packing=True)
        level["blam"]["device_groups"] = source
        output.write_text(json.dumps(level), encoding="utf-8")
        with self.assertRaisesRegex(SystemExit, "assembled device_groups"):
            h2_remaster.bind("TST", self.conf, self.work, packing=True)

    def test_repeatable_requires_a_matching_player_toggle(self):
        self.conf["repeatable_toggles"] = ["entry"]
        door, switch, source = self.keypad()

        def changed(**fields):
            return dict(switch, h2_device=dict(switch["h2_device"], **fields))

        for entries in ([door], [switch], [door, changed(position_group=-1)], [door, changed(control={})],
                        [door, changed(control={"type": 1, "trigger": 0})],
                        [door, changed(control={"type": 0, "trigger": 1})]):
            with self.subTest(entries=entries):
                self.write("staging/placement.json", {"entries": entries, "device_groups": source})
                with self.assertRaisesRegex(SystemExit, "repeatable_toggles"):
                    self.bind()

    def test_repeatable_toggle_cannot_supply_arbitrary_groups(self):
        self.conf["baked_device_groups"] = [{"name": "entry", "flags": 0}]
        with self.assertRaisesRegex(SystemExit, "derived from staging"):
            self.bind()

    def test_pack_uses_the_levels_game_without_a_staging_directory(self):
        import pack_remastered
        from subprocess import CompletedProcess

        config = self.write("config.json", {"TST": {"hub": "h2-test"}})
        dst = self.write("pack/tst.level.json", self.level).parent
        installed = {"name": "Test", "version": "1.0.0", "release_id": "old"}
        args = ["pack_remastered", "TST", "--work", str(self.work), "--out", str(self.root),
                "--version", "1.0.1", "--runtime", "^1.39.0"]
        with (patch("sys.argv", args), patch.object(pack_remastered, "CONFIG", str(config)),
              patch.object(pack_remastered, "CLI", str(config)),
              patch.object(pack_remastered, "stage", return_value=(installed, str(dst))),
              patch.object(pack_remastered, "replaced"),
              patch("pack_remastered.subprocess.run", return_value=CompletedProcess([], 1, "", "fixture")) as run):
            with self.assertRaisesRegex(SystemExit, "fixture"):
                pack_remastered.main()
        cmd = run.call_args.args[0]
        self.assertEqual(cmd[cmd.index("--game") + 1], "halo2")
        self.assertEqual(cmd[cmd.index("--slug") + 1], "h2-test")

    def test_pack_keeps_loose_pngs_for_the_fresh_cooked_decals(self):
        import pack_remastered

        def decal(index, root, name):
            texture = f"/Game/MJOLNIR/{root}/T_{name}.T_{name}"
            return {"id": f"h2_decal_{index}", "materials": [{"textures": {"Base": texture}}]}

        names = ("stripe.png", "unused.png", "stripe.png", "sign_1.png")
        self.write("staging/placement.json", {"entries": [], "decals": [{"texture": n} for n in names]})
        self.level["decor"] = [decal(0, "Maps/TST/Textures", "stripe"),
                               decal(2, "Maps/TST/Textures", "stripe"),
                               decal(3, "Landscape/LT1/Up", "sign_n1")]
        self.write("test.level.json", self.level)
        textures = self.conv / "staging/textures"
        textures.mkdir()
        for name in ("stripe.png", "sign_1.png"):
            (textures / name).write_bytes(b"fresh")
        m = self.bind()
        folder = self.work / "TST"
        (folder / "level.json").write_text(json.dumps(self.level), encoding="utf-8")
        self.write("cache/map/registration.json", {})
        self.write("cache/map/decals/stripe.png", "stale")
        with (patch.object(pack_remastered, "installed", return_value=({}, self.conv / "cache")),
              patch.object(pack_remastered, "verified_owned_cook"),
              patch.object(pack_remastered, "copy_pair")):
            _, dst = pack_remastered.stage("TST", dict(m, chunk=998, bots=False), self.work, self.root / "out")
        self.assertEqual({p.name: p.read_bytes() for p in (Path(dst) / "decals").iterdir()},
                         {"stripe.png": b"fresh", "sign_1.png": b"fresh"})

    def test_pack_only_accepts_local_matching_fresh_decal_textures(self):
        from pack_remastered import stage_h2_decals

        texture = "/Game/MJOLNIR/Maps/TST/Textures/T_sign.T_sign"
        self.level["decor"] = [{"id": "h2_decal_0", "materials": [{"textures": {"Map0": texture}}]}]
        # A legacy conversion must not need a fresh staging folder.
        stage_h2_decals("TST", self.conf, self.level, self.root)
        m = self.bind()
        for name, error in (("../sign.png", "invalid"), (r"..\sign.png", "invalid"),
                            ("sign.txt", "invalid"), ("stripe.png", "does not use"), ("sign.png", "missing")):
            self.write("staging/placement.json", {"decals": [{"texture": name}]})
            with self.subTest(name=name), self.assertRaisesRegex(SystemExit, error):
                stage_h2_decals("TST", m, self.level, self.root)
        self.assertFalse((self.root / "decals").exists())

    def test_native_spawn_tag_pair_is_required(self):
        self.level["blam"]["objects"] = [{"tag": r"objects\mjolnir\tst\player_respawn"}]
        self.write("test.level.json", self.level)
        self.write("machines/pakchunk986-MJOLNIRMACH-TST-RESPAWN_P.utoc", {})
        with self.assertRaisesRegex(SystemExit, "RESPAWN_P.ucas"):
            self.bind()


if __name__ == "__main__":
    unittest.main()
