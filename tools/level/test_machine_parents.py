"""Fresh maps should not need a previous remaster to cook moving parts."""
import ast
import os
from pathlib import Path
import unittest
from unittest.mock import MagicMock, patch


ROOT = "/Game/MJOLNIR/CETrial"
FOLDER = "/Game/MJOLNIR/Maps/TST/MachineMaterials"


class MachineParents(unittest.TestCase):
    def setUp(self):
        # The commandlet's top level edits real assets. Run its helper alone.
        path = Path(__file__).with_name("ce_vehicle_instances_editor.py")
        tree = ast.parse(path.read_text(encoding="utf-8"))
        tree.body = [n for n in tree.body if getattr(n, "name", "") == "ensure_machine_parents"]
        self.editor = MagicMock()
        self.editor.Paths.convert_relative_path_to_full.return_value = "project"
        self.exists = self.editor.EditorAssetLibrary.does_asset_exist
        self.exists.return_value = False
        ns = dict(os=os, unreal=self.editor, eal=self.editor.EditorAssetLibrary)
        exec(compile(tree, str(path), "exec"), ns)
        self.ensure = ns["ensure_machine_parents"]
        self.library = {name: MagicMock() for name in (
            "build_label", "build_defaults", "build_prop_lit", "build_prop_overlay")}

    def plan(self, *names, folder=FOLDER):
        return {"folder": folder, "instances": [{"parent": f"{ROOT}/{n}.{n}"} for n in names]}

    def test_clean_project_only_builds_requested_parents_once(self):
        def load(path):
            self.assertEqual(Path(path), Path("project/Scripts/build_ce_materials.py"))
            self.assertEqual(os.environ["MJ_CE_CHUNK"], "983")
            self.assertEqual(os.environ["MJ_CE_ROOT"], ROOT)
            self.assertEqual(os.environ["MJ_CE_LIBRARY"], "1")
            return self.library

        before = dict(os.environ)
        with patch("runpy.run_path", side_effect=load):
            self.ensure(self.plan("M_CE_PropLit", "M_CE_PropLit"))
        self.assertEqual(before, dict(os.environ))
        self.library["build_label"].assert_called_once()
        self.library["build_defaults"].assert_called_once()
        self.library["build_prop_lit"].assert_called_once_with(self.library["build_defaults"].return_value)
        self.library["build_prop_overlay"].assert_not_called()

    def test_only_a_request_for_additive_light_refreshes_an_old_graph(self):
        self.exists.return_value = True
        plan = self.plan("M_CE_PropLit")
        plan["instances"][0]["scalars"] = {"SelfIllumAdd": 1.0}
        names = self.editor.MaterialEditingLibrary.get_scalar_parameter_names
        names.return_value = ["H2Glow"]
        with patch("runpy.run_path", return_value=self.library):
            self.ensure(plan)
            names.return_value = ["H2Glow", "GlowInput", "GlowDriver", "SelfIllumAdd"]
            self.ensure(plan)
        self.library["build_prop_lit"].assert_called_once()
        self.library["build_prop_overlay"].assert_not_called()

    def test_existing_label_textures_and_parent_are_reused(self):
        self.exists.side_effect = lambda p: not p.endswith("/M_CE_PropOverlay")
        with patch("runpy.run_path", return_value=self.library):
            self.ensure(self.plan("M_CE_PropLit", "M_CE_PropOverlay"))
        self.library["build_label"].assert_not_called()
        self.library["build_defaults"].assert_not_called()
        self.library["build_prop_lit"].assert_not_called()
        self.library["build_prop_overlay"].assert_called_once()
        self.assertEqual(self.editor.load_asset.call_count, 3)

    def test_plasma_uses_its_own_label_without_building_billboards(self):
        h2 = {name: MagicMock() for name in ("build_label", "build_plasma_alpha", "build_billboard")}
        plan = self.plan("M_CE_PropLit")
        plan["instances"].append({"parent": "/Game/MJOLNIR/H2/M_H2_PlasmaAlpha.M_H2_PlasmaAlpha"})
        with patch("runpy.run_path", side_effect=[h2, self.library]) as load:
            self.ensure(plan)
        self.assertEqual([Path(c.args[0]).name for c in load.call_args_list],
                         ["build_h2_materials.py", "build_ce_materials.py"])
        h2["build_label"].assert_called_once()
        h2["build_plasma_alpha"].assert_called_once()
        h2["build_billboard"].assert_not_called()
        self.library["build_prop_lit"].assert_called_once()

    def test_only_plasma_missing_reuses_existing_label(self):
        self.exists.side_effect = lambda p: not p.endswith("/M_H2_PlasmaAlpha")
        plan = self.plan()
        plan["instances"].append({"parent": "/Game/MJOLNIR/H2/M_H2_PlasmaAlpha.M_H2_PlasmaAlpha"})
        h2 = {name: MagicMock() for name in ("build_label", "build_plasma_alpha")}
        with patch("runpy.run_path", return_value=h2) as load:
            self.ensure(plan)
        load.assert_called_once()
        h2["build_label"].assert_not_called()
        h2["build_plasma_alpha"].assert_called_once()

    def test_other_workflows_and_existing_masters_do_nothing(self):
        with patch("runpy.run_path") as load:
            self.ensure(self.plan("M_CE_PropLit", folder="/Game/MJOLNIR/MachineParts/Example"))
            self.ensure(self.plan("M_CE_PropLit", folder="/Game/MJOLNIR/Maps/TST/Vehicles"))
            self.ensure(self.plan("Unknown"))
            self.exists.return_value = True
            self.ensure(self.plan("M_CE_PropLit", "M_CE_PropOverlay"))
            load.assert_not_called()

    def test_graph_error_propagates_and_restores_environment(self):
        with patch.dict(os.environ, MJ_CE_CHUNK="999"), patch("runpy.run_path", side_effect=RuntimeError):
            before = dict(os.environ)
            with self.assertRaises(RuntimeError):
                self.ensure(self.plan("M_CE_PropLit"))
            self.assertEqual(before, dict(os.environ))
