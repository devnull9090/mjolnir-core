"""Unit tests for auto-remaster config synthesis and Stage-1 UE5 reconciliation."""
import copy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import remaster_auto
import upgrade_ce_map as upgrade


def _write_fake_conversion(root: Path, name: str, source: str, slots: list[dict], chunk: int = 25028):
    (root / "staging").mkdir(parents=True, exist_ok=True)
    (root / "staging" / "manifest.json").write_text(
        json.dumps({"source": source, "map": name}), encoding="utf-8"
    )
    (root / "materials.spec.json").write_text(
        json.dumps({"chunk": chunk, "root": f"/Game/MJOLNIR/Maps/{name[:3].upper()}", "slots": slots, "textures": []}),
        encoding="utf-8",
    )
    (root / f"{name}.level.json").write_text(
        json.dumps({"schema_version": 1, "name": name, "decor": [], "environment": {}}),
        encoding="utf-8",
    )
    (root / f"{name}.sbsp").write_bytes(b"SBSP")


class RemasterAutoTest(unittest.TestCase):
    def test_bloodgulch_inherits_curated_bgl_remaster_with_isolated_landscape(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = Path(tmp) / "BLG"
            slots = [
                {
                    "pattern": "levels_test_bloodgulch_shaders_blood_ground__lm1$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/BLG/Textures/T_blood_ground.T_blood_ground",
                            "Primary": "/Game/MJOLNIR/Maps/BLG/Textures/T_detail_sand.T_detail_sand",
                            "Secondary": "/Game/MJOLNIR/Maps/BLG/Textures/T_detail_grass.T_detail_grass",
                        },
                        "scalars": {"Type": 1.0},
                    },
                },
                {
                    "pattern": "levels_test_bloodgulch_shaders_cap_cliff01b__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/BLG/Textures/T_blood_cliff_rock.T_blood_cliff_rock",
                            "Primary": "/Game/MJOLNIR/Maps/BLG/Textures/T_detail_cliff_rock.T_detail_cliff_rock",
                        },
                        "scalars": {"Type": 0.0},
                    },
                },
            ]
            _write_fake_conversion(conv, "bloodgulch", "halo1_mcc", slots, chunk=25028)
            cfg = remaster_auto.derive_remaster_config("BLG", str(conv), lumen_chunks=1500)
            self.assertEqual(cfg["_preset"], "BGL")
            self.assertEqual(cfg["look"], "LBG")
            self.assertNotEqual(cfg["landscape"], "LBG")
            self.assertNotEqual(cfg["landscape"], "BLG")
            self.assertEqual(len(cfg["landscape"]), 3)
            self.assertNotIn(cfg["chunk"], {978, 983, 988, 25028})
            self.assertEqual(cfg["shaders"], ["blood_ground"])
            self.assertEqual(cfg["rocks"], "desert")
            self.assertTrue(cfg["bake_foliage"])
            self.assertTrue(cfg["map_mesh_chunk"])
            self.assertEqual(cfg["haze"], "ce")
            self.assertEqual(cfg["lumen_chunks"], 1500)
            self.assertIn("clouds", cfg["environment"])
            self.assertEqual(cfg["environment"]["skylight"]["lower"], [0.32, 0.22, 0.16])
            self.assertNotIn("hub", cfg)
            self.assertNotIn("redrawn", cfg)

    def test_unlisted_halo3_terrain_does_not_misclassify_blend_textures(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = Path(tmp) / "RVW"
            slots = [
                {
                    "pattern": "riverworld_ground__lm1$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_cliff_snow_distant_blend.T_cliff_snow_distant_blend"},
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "riverworld_cliff_blend__lm1$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_riverworld_cliff_blend.T_riverworld_cliff_blend"},
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "riverworld_water_rough__lm1$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water",
                        "textures": {},
                    },
                },
            ]
            _write_fake_conversion(conv, "riverworld", "halo3_mcc", slots, chunk=46148)
            cfg = remaster_auto.derive_remaster_config("RVW", str(conv))
            self.assertEqual(cfg["_preset"], "auto")
            self.assertFalse(cfg.get("indoor"))
            self.assertIn("riverworld_ground", cfg["shaders"])
            self.assertIn("riverworld_cliff_blend", cfg["cliff_shaders"])
            self.assertNotEqual(cfg.get("biome"), "snow")

    def test_indoor_map_auto_detected_without_landscape(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = Path(tmp) / "LCK"
            slots = [
                {
                    "pattern": "forerunner_metal_floor__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/LCK/Textures/T_metal_floor.T_metal_floor"},
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "lockout_cliff_rock_snow__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/LCK/Textures/T_cliff_rock.T_cliff_rock"},
                        "scalars": {"Type": 0.0},
                    },
                },
            ]
            _write_fake_conversion(conv, "lockout", "halo2_mcc", slots, chunk=37676)
            cfg = remaster_auto.derive_remaster_config("LCK", str(conv))
            self.assertTrue(cfg["indoor"])
            self.assertFalse(cfg["map_mesh_chunk"])
            self.assertIn("lockout_cliff_rock_snow", cfg["cliff_shaders"])

    def test_allocations_never_collide_with_reserved_hub_tables(self):
        cfg_doc = json.loads(Path(remaster_auto.DEFAULT_CONFIG).read_text(encoding="utf-8"))
        reserved_land, reserved_chunks = remaster_auto._reserved_landscapes_and_chunks(cfg_doc)
        for i in range(50):
            code = f"M{remaster_auto._to_base36(i, 2)}"
            land = remaster_auto.allocate_landscape_code(code, reserved_land)
            chunk = remaster_auto.allocate_landscape_chunk(code, reserved_chunks, spec_chunk=10000 + int(code, 36))
            self.assertNotIn(land, reserved_land)
            self.assertNotEqual(land, code)
            self.assertNotIn(chunk, reserved_chunks)
            self.assertNotEqual(chunk, 10000 + int(code, 36))
            self.assertTrue(60000 <= chunk < 90000)

    def test_cliffless_indoor_and_outdoor_maps_disable_tessellation(self):
        with tempfile.TemporaryDirectory() as tmp:
            # Unlisted cliff-less indoor arena (e.g. Longest / Midship / The Pit)
            indoor_conv = Path(tmp) / "LNG"
            _write_fake_conversion(
                indoor_conv,
                "longest",
                "halo1_mcc",
                [
                    {
                        "pattern": "forerunner_metal_wall__lm0$",
                        "material": {
                            "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                            "textures": {"Base": "/Game/MJOLNIR/Maps/LNG/Textures/T_metal.T_metal"},
                            "scalars": {"Type": 0.0},
                        },
                    }
                ],
                chunk=27000,
            )
            cfg_in = remaster_auto.derive_remaster_config("LNG", str(indoor_conv))
            self.assertTrue(cfg_in["indoor"])
            self.assertIs(cfg_in["tess"], False)

            # Unlisted outdoor map with ground shader but zero cliff shaders
            out_conv = Path(tmp) / "FLD"
            _write_fake_conversion(
                out_conv,
                "openfield",
                "halo3_mcc",
                [
                    {
                        "pattern": "meadow_ground__lm1$",
                        "material": {
                            "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                            "textures": {"Base": "/Game/MJOLNIR/Maps/FLD/Textures/T_grass_ground.T_grass_ground"},
                            "scalars": {"Type": 1.0},
                        },
                    }
                ],
                chunk=28000,
            )
            cfg_out = remaster_auto.derive_remaster_config("FLD", str(out_conv))
            self.assertFalse(cfg_out.get("indoor"))
            self.assertIs(cfg_out["tess"], False)

    def test_curated_asset_paths_rewritten_to_target_map_code(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = Path(tmp) / "TM2"
            slots = [
                {
                    "pattern": "timberland_ground__lm1$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/TM2/Textures/T_timberland_ground.T_timberland_ground",
                            "Primary": "/Game/MJOLNIR/Maps/TM2/Textures/T_detail_grass.T_detail_grass",
                        },
                        "scalars": {"Type": 1.0},
                    },
                },
                {
                    "pattern": "timberland_cliff__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/TM2/Textures/T_cliff.T_cliff",
                            "Primary": "/Game/MJOLNIR/Maps/TM2/Textures/T_detail_cliff_rock.T_detail_cliff_rock",
                        },
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "river_water__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_TransparentAlpha.M_CE_TransparentAlpha",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/TM2/Textures/T_levels_test_timberland_bitmaps_timberland_stream.T_levels_test_timberland_bitmaps_timberland_stream",
                        },
                    },
                },
            ]
            _write_fake_conversion(conv, "timberland", "halo1_mcc", slots, chunk=48000)
            cfg = remaster_auto.derive_remaster_config("TM2", str(conv))
            self.assertEqual(cfg["_preset"], "TMB")
            dumped = json.dumps(cfg)
            self.assertNotIn("/Game/MJOLNIR/Maps/TMB/", dumped)
            self.assertIn("rivers", cfg)
            self.assertIn("/Game/MJOLNIR/Maps/TM2/", json.dumps(cfg["rivers"]))

    def test_cli_path_resolves_windows_exe_suffix(self):
        from unittest import mock

        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "mjolnir.exe"
            exe.write_bytes(b"MZ")
            stem = str(Path(tmp) / "mjolnir")
            with mock.patch.dict(os.environ, {"MJOLNIR": stem}):
                self.assertEqual(upgrade.cli_path(), stem + ".exe")

    def test_halo2_zanzibar_inherits_pbr_surfaces_detail_fill_lumen_and_h2_staging(self):
        with tempfile.TemporaryDirectory() as tmp:
            conv = Path(tmp) / "ZB2"
            slots = [
                {
                    "pattern": "zanzibar_ground_dirt__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/ZB2/Textures/T_dirt.T_dirt"},
                        "scalars": {"Type": 1.0},
                    },
                },
                {
                    "pattern": "zanzibar_ground_beach__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/ZB2/Textures/T_beach.T_beach"},
                        "scalars": {"Type": 1.0},
                    },
                },
                {
                    "pattern": "zanzibar_cliff1__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/ZB2/Textures/T_cliff.T_cliff"},
                        "scalars": {"Type": 0.0},
                    },
                },
            ]
            _write_fake_conversion(conv, "zanzibar", "halo2_mcc", slots, chunk=45500)
            (conv / "staging" / "materials.json").write_text("{}", encoding="utf-8")
            cfg = remaster_auto.derive_remaster_config("ZB2", str(conv))
            self.assertEqual(cfg["_preset"], "ZAN")
            self.assertEqual(cfg["look"], "LZN")
            self.assertEqual(cfg["lumen_chunks"], 1000)
            self.assertEqual(cfg["biome"], "coast")
            self.assertTrue(cfg.get("structure_surfaces"))
            self.assertTrue(cfg.get("detail_fill"))
            self.assertTrue(cfg.get("flux", {}).get("coast"))
            self.assertTrue(cfg.get("h2_staging", "").endswith("/staging"))

    def test_main_lua_lumen_cells_zeroes_ground_and_structure_cliff_fill(self):
        lua = (Path(HERE).parent.parent / "mods" / "MJOLNIRLevelLoader" / "Scripts" / "main.lua").read_text(encoding="utf-8")
        self.assertIn("for _, list in ipairs({ Land.structureMids or {}, Land.groundMids or {} }) do", lua)


class Ue5RemasterReconciliationTest(unittest.TestCase):
    def test_reconcile_restores_atmosphere_skylight_and_radiosity_structures(self):
        level = {
            "render_mode": "ue5",
            "landscape": {"pbr": {"base": "/Game/T_LandBase.T_LandBase"}},
            "environment": {
                "atmosphere": True,
                "sun": {"intensity": 6.8, "ce_light": [1.5, 1.5, 1.3]},
                "skylight": {
                    "intensity": 1.65,
                    "color": [0.85, 0.9, 1.0],
                    "lower": [0.32, 0.22, 0.16],
                    "cubemap": {
                        "texture": "/Game/MJOLNIR/CE/T_CE_WhiteCube.T_CE_WhiteCube",
                        "intensity": 422.4,
                    },
                },
                "post": {"tone_curve": 1.0, "exposure_bias": -0.5},
            },
            "decor": [
                {
                    "id": "bloodgulch_terrain",
                    "materials": [
                        {
                            "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                            "scalars": {"LumenLit": 1.0, "LumenEmissiveGain": 65.0, "HasLightmap": 1.0, "HasSunShare": 1.0},
                        },
                        {
                            "parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                            "scalars": {"LumenLit": 1.0, "LumenEmissiveGain": 65.0, "HasLightmap": 0.0, "HasSunShare": 0.0},
                        },
                    ],
                }
            ],
        }
        m = {"environment": {"skylight": {"lower": [0.32, 0.22, 0.16]}, "post": {"exposure_bias": -0.5}}}
        self.assertTrue(upgrade.reconcile_ue5_environment(level, m))
        self.assertNotIn("cubemap", level["environment"]["skylight"])
        self.assertEqual(level["environment"]["skylight"]["intensity"], 3.0)
        self.assertEqual(level["environment"]["sun"]["intensity"], 8.0)
        self.assertEqual(level["environment"]["post"]["tone_curve"], 0.0)
        reset = upgrade.reconcile_ue5_materials(level, m)
        self.assertEqual(reset, 1)
        self.assertEqual(level["decor"][0]["materials"][0]["scalars"]["LumenLit"], 0.0)
        self.assertNotIn("LumenEmissiveGain", level["decor"][0]["materials"][0]["scalars"])
        # Unlightmapped slot stays untouched
        self.assertEqual(level["decor"][0]["materials"][1]["scalars"]["LumenLit"], 1.0)

    def test_reconcile_leaves_classic_and_h3_sky_env_untouched(self):
        classic = {
            "landscape": {"pbr": {}},
            "environment": {"sun": {"intensity": 8.0}, "skylight": {"intensity": 3.0}},
            "decor": [],
        }
        before = copy.deepcopy(classic)
        self.assertFalse(upgrade.reconcile_ue5_environment(classic, {}))
        self.assertEqual(upgrade.reconcile_ue5_materials(classic, {}), 0)
        self.assertEqual(classic, before)

        h3 = {
            "render_mode": "ue5",
            "landscape": {"pbr": {}},
            "environment": {
                "atmosphere": True,
                "sun": {"intensity": 6.8},
                "skylight": {"cubemap": {"texture": "/Game/MJOLNIR/Maps/RVW/Textures/TC_h3_sky_env.TC_h3_sky_env", "intensity": 1000.0}},
                "post": {"tone_curve": 1.0},
            },
            "decor": [],
        }
        self.assertFalse(upgrade.reconcile_ue5_environment(h3, {}))
        self.assertIn("cubemap", h3["environment"]["skylight"])

    def test_dev_install_container_aliases_mismatched_owned_cook_source_chunk(self):
        from unittest import mock

        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "work"
            snap = work / "owned-cook-abc123"
            snap.mkdir(parents=True)
            base = snap / "pakchunk985-MJOLNIRCOOK-BLG_P"
            (snap / "pakchunk985-MJOLNIRCOOK-BLG_P.utoc").write_bytes(b"UTOC")
            (snap / "pakchunk985-MJOLNIRCOOK-BLG_P.ucas").write_bytes(b"UCAS")
            (work / "owned-cook.json").write_text(
                json.dumps({"source_chunk": 25028, "chunk": 985}), encoding="utf-8"
            )

            seen = []

            def fake_run(cmd):
                # Verify aliased files exist with source_chunk while install runs
                idx = cmd.index("--source") if "--source" in cmd else 3
                seen.append((list(cmd), Path(cmd[idx] + ".utoc").is_file(), Path(cmd[idx] + ".ucas").is_file()))
                return "installed"

            with mock.patch.object(upgrade, "run", side_effect=fake_run):
                out = upgrade._dev_install_container("mjolnir.exe", "Paks", str(base), "MJOLNIRCOOK-BLG")
            self.assertEqual(out, "installed")
            self.assertEqual(len(seen), 1)
            cmd, has_utoc, has_ucas = seen[0]
            self.assertTrue(has_utoc and has_ucas)
            self.assertTrue(any("pakchunk25028-MJOLNIRCOOK-BLG_P" in arg for arg in cmd))

            # Matching chunk passes original path straight through without aliasing
            (work / "owned-cook.json").write_text(
                json.dumps({"source_chunk": 985, "chunk": 985}), encoding="utf-8"
            )
            seen.clear()
            with mock.patch.object(upgrade, "run", side_effect=fake_run):
                upgrade._dev_install_container("mjolnir.exe", "Paks", str(base), "MJOLNIRCOOK-BLG")
            self.assertEqual(len(seen), 1)
            self.assertIn(str(base), seen[0][0])


if __name__ == "__main__":
    unittest.main()
