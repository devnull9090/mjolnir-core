"""Map cook and compatibility guards for Halo 2 moving additive lights."""
import ast
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

import ce_material_spec as ce
from cooked_map_container import cooked_map_container
import machine_instances
from prop_lit import prop_lit, PROP_LIT

SCRIPTS = Path(__file__).resolve().parents[2] / "unreal/MJOLNIRMaterials/Scripts"
MAP = "/Game/MJOLNIR/Maps/XYZ"
MATERIALS = MAP + "/Materials"
PARENT = MATERIALS + "/M_CE_PropLit.M_CE_PropLit"
PACKAGE = "MJOLNIR/Maps/XYZ/Materials/M_CE_PropLit"
CHUNK = ce.cook_chunk("XYZ")


class PropCook(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name)
        (self.path / "textures").mkdir()
        (self.path / "textures/screen.png").touch()
        curve = {"input": "gate", "start": [0, 0, 0], "end": [0, 0, 1],
                 "wave": [6, 1, 0], "range": [0, 1]}
        shader = {"shader_class": "shad", "h2_template": "tex_bump_env_illum_combined",
                  "base_map": "screen.png", "detail": {},
                  "self_illum": {"map": "screen.png", "additive": True, "channels": [{"prop_curve": curve}]}}
        self.write("materials.json", {"glow": {"shader": shader}})
        self.write("scene.gltf", {"materials": [{"name": name, "extras": {"halo": {"material": "glow"}}}
                                                for name in ("moving", "static")]})
        self.prop = self.write("moving.gltf", {"materials": [{"name": "moving"}]})
        self.plan = self.write("plan.json", {"types": [{"gltf": self.prop}]})

    def write(self, name, data):
        target = self.path / name
        target.write_text(json.dumps(data), encoding="utf-8")
        return str(target)

    def spec(self, *, prop=False, source="halo2_mcc", code="XYZ", machine=False):
        self.write("manifest.json", {"source": source})
        dest = self.path / "materials.spec.json"
        args = ["ce_material_spec.py", str(self.path), "map", str(dest), str(self.path / "scene.gltf")]
        if code:
            args += ["--code", code]
        if machine:
            self.write("moving.door.json", {"entry": 17})
            args.append(self.prop)
        if prop:
            args += ["--prop-plan", self.plan]
        with patch.object(sys, "argv", args):
            ce.main()
        return json.loads(dest.read_text(encoding="utf-8"))

    def test_only_a_selected_moving_slot_gets_the_extra_parent(self):
        for kw in ({"prop": True}, {"machine": True}):
            spec = self.spec(**kw)
            self.assertEqual(spec["h2_prop_glow"], ["T_screen"])
            moving, static = (s["material"] for s in spec["slots"])
            self.assertEqual(moving["parent"], static["parent"])
            self.assertNotIn("h2_prop_glow", static)
            self.assertEqual(prop_lit(moving, {})["parent"], PARENT)
            self.assertEqual(prop_lit(moving, {})["scalars"]["GlowDriver"], 3)
            self.assertEqual(prop_lit(static, {})["parent"], PROP_LIT)

    def test_stationary_or_other_conversions_keep_their_original_cook(self):
        for kw in ({}, {"prop": True, "source": "halo3_mcc"}, {"prop": True, "code": None}):
            self.assertNotIn("h2_prop_glow", self.spec(**kw))
            self.assertEqual(cooked_map_container(self.path, "XYZ").name, "pakchunk985-MJOLNIRCOOK-XYZ_P")

    def test_missing_or_foreign_sampler_is_rejected(self):
        spec = self.spec()
        for code in ("ABC", "XYZ"):
            if code == "XYZ":
                spec["textures"] = []
            spec["slots"][0]["material"]["textures"]["SelfIllumMap"] = (
                f"/Game/MJOLNIR/Maps/{code}/Textures/T_screen.T_screen")
            with self.assertRaisesRegex(ValueError, "map-owned prop glow"):
                ce.register_prop_glow(spec, ["moving"])

    def test_shaders_and_all_map_inputs_ship_together(self):
        spec = self.spec(prop=True)
        files = {PACKAGE, "MJOLNIR/Maps/XYZ/Textures/T_screen",
                 f"ShaderArchive-Meteorite_Chunk{CHUNK}-PCD3D_SM6-PCD3D_SM6"}
        files.update(f"MJOLNIR/Maps/XYZ/Materials/T_H2_Prop{k}" for k in ("White", "Grey", "Flat"))
        with patch("machine_instances.listing", return_value=files) as listing:
            result = cooked_map_container(self.path, "XYZ", staged="paks")
            self.assertEqual(result.name, f"pakchunk{CHUNK}-MJOLNIRCOOK-XYZ_P")
            listing.assert_called_once_with("paks", f"pakchunk{CHUNK}-")
            with self.assertRaisesRegex(ValueError, "another map"):
                cooked_map_container(self.path, "ABC")
            spec["h2_sun_flare"] = "T_sun"
            self.write("materials.spec.json", spec)
            files.update({"MJOLNIR/Maps/XYZ/Materials/M_H2_SunFlare", "MJOLNIR/Maps/XYZ/Textures/T_sun"})
            self.assertEqual(result, cooked_map_container(self.path, "XYZ", staged="paks"))
            for missing in files:
                listing.return_value = files - {missing}
                with self.assertRaisesRegex(ValueError, "Missing"):
                    cooked_map_container(self.path, "XYZ", staged="paks")
            # The previous remaster may have a sun graph but lack the
            # prop graph even though both use this map's shader number.
            from pack_remastered import map_cook_source
            from upgrade_ce_map import map_cook_container
            work = self.path / "work"
            work.mkdir()
            (work / f"{result.name}.utoc").touch()
            for chosen in (result, work / result.name):
                listing.return_value = files - {PACKAGE} if chosen == result else files
                self.assertEqual(map_cook_source("XYZ", {"conversion": self.path}, work, "cache"), str(chosen))
                self.assertEqual(map_cook_container("XYZ", {}, {"conv": self.path, "work": work}), str(chosen))
            listing.return_value = files | {"MJOLNIR/CETrial/M_CE_PropLit"}
            with self.assertRaisesRegex(ValueError, "runtime M_CE_PropLit"):
                cooked_map_container(self.path, "XYZ", staged="paks")

    def test_machine_instance_owns_its_map_master_only(self):
        plan = {"folder": MAP + "/MachineMaterials", "instances": []}
        material = self.spec(machine=True)["slots"][0]["material"]
        pkg = machine_instances.slot(material, plan["folder"], "SM_Part", 0, plan["instances"])
        dropped = {pkg: ["ReflectionCube"]}
        check = machine_instances.check_masters
        check(plan, {PACKAGE}, set(), dropped, CHUNK)
        # props.lua recognizes health and burn state by leaf. A shared
        # slot and a map slot must still resolve different packages.
        self.assertEqual(PARENT.split(".")[-1], PROP_LIT.split(".")[-1])
        self.assertNotEqual(PARENT, PROP_LIT)
        plan["instances"].append({"parent": PROP_LIT})
        check(plan, {PACKAGE}, set(), dropped, CHUNK)
        with self.assertRaisesRegex(SystemExit, "copies"):
            check(plan, {PACKAGE, "MJOLNIR/CETrial/M_CE_PropLit"}, set(), dropped, CHUNK)
        with self.assertRaisesRegex(SystemExit, "missing machine"):
            check(plan, set(), {PACKAGE}, dropped, CHUNK)
        with self.assertRaisesRegex(SystemExit, "dropped glow"):
            check(plan, {PACKAGE}, set(), {pkg: ["GlowDriver"]}, CHUNK)
        plan["folder"] = plan["folder"].replace("XYZ", "ABC")
        with self.assertRaisesRegex(SystemExit, "wrong map"):
            check(plan, {PACKAGE}, set(), dropped, CHUNK)
        plan["folder"] = "/Game/MJOLNIR/MachineParts/Island"
        check(plan, set(), {PACKAGE}, dropped, 961)
        with self.assertRaisesRegex(SystemExit, "copies"):
            check(plan, {PACKAGE}, {PACKAGE}, dropped, 961)
        plan["instances"][0]["parent"] = PROP_LIT
        with self.assertRaisesRegex(SystemExit, "copies"):
            check(plan, {"MJOLNIR/CETrial/M_CE_PropLit"}, set(), dropped, 961)

    def test_editor_builds_only_map_defaults_and_the_additive_graph(self):
        # Execute the editor routines with graph and import calls recorded.
        # Commandlet top levels are intentionally excluded.
        env = {k: MagicMock() for k in ("unreal", "mel", "eal", "write_png", "import_texture", "Graph",
                                        "fresh", "ce_texture_settings", "link")}
        env.update(os=os, ROOT="/Game/MJOLNIR/CETrial", NORMAL_CODE="normal", PROP_CHAR_CODE="char",
                   H2_PROP_GLOW_CODE="additive", PROP_GLOW_CODE="plasma")
        env["unreal"].Paths.project_saved_dir.return_value = str(self.path)
        for script, names in (("build_ce_level.py", ["build_map_materials"]),
                              ("build_ce_materials.py", ["build_prop_lit", "build_defaults"])):
            path = SCRIPTS / script
            tree = ast.parse(path.read_text(encoding="utf-8"))
            tree.body = [n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name in names]
            exec(compile(tree, str(path), "exec"), env)
        spec = self.spec(prop=True)
        build = env["build_map_materials"]
        with patch("runpy.run_path", return_value=env) as load:
            with self.assertRaisesRegex(RuntimeError, "T_screen"):
                build(spec, {}, MATERIALS)
            load.assert_not_called()
            build(spec, {"T_screen": object()}, MATERIALS)
        self.assertEqual([c.args[1:] for c in env["import_texture"].call_args_list],
                         [(MATERIALS, f"T_H2_Prop{k}") for k in ("White", "Grey", "Flat")])
        self.assertEqual(env["fresh"].call_args.args[:2], (MATERIALS, "M_CE_PropLit"))
        graph = env["Graph"].return_value
        code, pins = graph.custom.call_args.args
        self.assertEqual(code, "additive")
        self.assertTrue({"GlowInput", "Health", "GlowDriver", "Time"} <= {pin[0] for pin in pins})
        # The same library continues to build the shared parent unchanged.
        env["build_prop_lit"]({k: object() for k in ("T_CE_White", "T_CE_Grey", "T_CE_Flat")})
        self.assertEqual(env["fresh"].call_args.args[:2], (env["ROOT"], "M_CE_PropLit"))
        code, pins = graph.custom.call_args.args
        self.assertEqual(code, "plasma")
        self.assertNotIn("GlowDriver", {pin[0] for pin in pins})
