"""Map-level Halo 2 sun flare ownership and import checks without an editor."""
import ast
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import ce_material_spec
from cooked_map_container import cooked_map_container
from gen_ce_level import h2_sun_flares


class SunCook(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        (self.path / "textures").mkdir()
        (self.path / "textures/sun_2.png").touch()
        (self.path / "textures/ghost.png").touch()
        (self.path / "textures/hidden.png").touch()
        (self.path / "materials.json").write_text("{}")
        (self.path / "scene.gltf").write_text('{"materials":[]}')
        part = {"bitmap": "sun_2.png", "scale_by_distance": True, "radius": [1], "brightness": [1]}
        self.parts = [dict(part, bitmap="hidden.png", radius=[0]), part, dict(part, bitmap="ghost.png")]
        self.sky = {"kind": "sky", "lights": [
            {"yaw": 0, "pitch": 1, "lens_flare": {"reflections": self.parts}}]}
        self.placement = {"entries": [self.sky]}

    def spec(self, code="XYZ", source="halo2_mcc"):
        dst = self.path / "materials.spec.json"
        (self.path / "manifest.json").write_text(json.dumps({"source": source}))
        (self.path / "placement.json").write_text(json.dumps(self.placement))
        args = ["ce_material_spec.py", str(self.path), "map", str(dst), str(self.path / "scene.gltf")]
        if code:
            args.extend(["--code", code])
        with patch.object(sys, "argv", args):
            ce_material_spec.main()
        return json.loads(dst.read_text())

    def test_uses_map_master_and_number_for_each_sky_picture(self):
        spec = self.spec()
        self.assertEqual(spec["h2_sun_flare"], "T_sun_n2")
        root = "/Game/MJOLNIR/Maps/XYZ"
        flares = h2_sun_flares(self.placement, root + "/Textures", list, spec)
        self.assertEqual([e["materials"][0]["textures"]["Flare"] for e in flares],
                         [root + "/Textures/T_sun_n2.T_sun_n2", root + "/Textures/T_ghost.T_ghost"])
        for e in flares:
            self.assertEqual(e["materials"][0]["parent"], root + "/Materials/M_H2_SunFlare.M_H2_SunFlare")
        with self.assertRaisesRegex(ValueError, "another map"):
            h2_sun_flares(self.placement, "/Game/MJOLNIR/Maps/ABC/Textures", list, spec)
        chunk = ce_material_spec.cook_chunk("XYZ")
        files = {"MJOLNIR/Maps/XYZ/Materials/M_H2_SunFlare", "MJOLNIR/Maps/XYZ/Textures/T_sun_n2",
                 f"ShaderArchive-Meteorite_Chunk{chunk}-PCD3D_SM6-PCD3D_SM6"}
        with patch("machine_instances.listing", return_value=files) as listing:
            path = cooked_map_container(self.path, "XYZ", staged="paks")
            listing.assert_called_once_with("paks", f"pakchunk{chunk}-")
            self.assertEqual(path.name, f"pakchunk{chunk}-MJOLNIRCOOK-XYZ_P")
            for asset in files:
                listing.return_value = files - {asset}
                with self.assertRaisesRegex(ValueError, "Missing sun flare"):
                    cooked_map_container(self.path, "XYZ", staged="paks")

    def test_remaster_keeps_shader_number_even_beside_an_old_985_refresh(self):
        from pack_remastered import map_cook_source
        self.spec()
        work = self.path / "work"
        work.mkdir()
        (work / "pakchunk985-MJOLNIRCOOK-XYZ_P.utoc").touch()
        conv = cooked_map_container(self.path, "XYZ")
        config = {"conversion": self.path}
        self.assertEqual(map_cook_source("XYZ", config, work, "cache"), str(conv))
        (work / f"{conv.name}.utoc").touch()
        self.assertEqual(map_cook_source("XYZ", config, work, "cache"), str(work / conv.name))

    def test_inactive_sky_other_games_and_uncoded_maps_keep_their_cook(self):
        for source in ("halo1_mcc", "halo3_mcc"):
            self.assertNotIn("h2_sun_flare", self.spec(source=source))
        self.assertNotIn("h2_sun_flare", self.spec(code=None))
        self.sky["sky_fog"] = {"density": 1}
        self.assertNotIn("h2_sun_flare", self.spec())
        self.assertEqual(cooked_map_container(self.path, "XYZ").name, "pakchunk985-MJOLNIRCOOK-XYZ_P")

    def test_a_missing_visible_picture_fails_before_cooking(self):
        (self.path / "textures/ghost.png").unlink()
        with self.assertRaisesRegex(ValueError, "ghost.png"):
            self.spec()

    def test_editor_import_reuses_only_the_graph_and_map_texture(self):
        file = HERE.parents[1] / "unreal/MJOLNIRMaterials/Scripts/build_ce_level.py"
        fn = next(n for n in ast.parse(file.read_text(encoding="utf-8")).body
                  if isinstance(n, ast.FunctionDef) and n.name == "build_map_materials")
        editor = MagicMock()
        editor.Paths.convert_relative_path_to_full.return_value = "project"
        ns = {"unreal": editor, "os": os}
        exec(compile(ast.Module(body=[fn], type_ignores=[]), str(file), "exec"), ns)
        build = ns["build_map_materials"]
        graph = MagicMock()

        def library(path):
            self.assertEqual(os.environ["MJ_CE_LIBRARY"], "1")
            self.assertEqual(Path(path), Path("project/Scripts/build_ce_materials.py"))
            return {"build_h2_sun_flare": graph}

        with patch("runpy.run_path", side_effect=library), patch.dict(os.environ, MJ_CE_LIBRARY="0"):
            build({}, {}, "folder")
            graph.assert_not_called()
            spec = self.spec()
            texture = object()
            build(spec, {"T_sun_n2": texture}, "folder")
            graph.assert_called_once_with(texture, "folder")
            self.assertEqual(os.environ["MJ_CE_LIBRARY"], "0")
            with self.assertRaisesRegex(RuntimeError, "T_sun_n2"):
                build(spec, {}, "folder")


if __name__ == "__main__":
    unittest.main()
