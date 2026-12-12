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


class MultiGameAndTerrainSplatTest(unittest.TestCase):
    def test_build_landscape_four_layer_splat_compositing(self):
        import struct
        import subprocess
        import numpy as np
        from PIL import Image
        import build_landscape

        with tempfile.TemporaryDirectory() as tmp:
            td = Path(tmp)
            # 4x2 splat texture: left half pure Red (Layer0 grass), right half pure Blue (Layer2 snow).
            splat = np.zeros((2, 4, 4), dtype=np.uint8)
            splat[:, :2, 0] = 255
            splat[:, 2:, 2] = 255
            Image.fromarray(splat, "RGBA").save(td / "splat.png")

            def solid_png(name, rgba):
                arr = np.full((4, 4, 4), rgba, dtype=np.uint8)
                p = td / name
                Image.fromarray(arr, "RGBA").save(p)
                return str(p)

            l0 = solid_png("l0_grass.png", (30, 150, 40, 255))
            l1 = solid_png("l1_dirt.png", (140, 100, 60, 255))
            l2 = solid_png("l2_snow.png", (230, 235, 245, 255))
            l3 = solid_png("l3_rock.png", (110, 110, 115, 255))
            # Neutral mid-grey detail (~186) so DETAIL_GAIN * (186/255)^2.2 ~ 1.0
            d0 = solid_png("d0_detail_grass.png", (186, 186, 186, 255))

            # Build flat 63m x 63m glTF quad in CE metres (y up): x in [0, 63], z in [0, 63], y=0.
            verts = [(0.0, 0.0, 0.0), (63.0, 0.0, 0.0), (63.0, 0.0, 63.0), (0.0, 0.0, 63.0)]
            uvs = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            idx = [0, 1, 2, 0, 2, 3]
            pos_b = b"".join(struct.pack("<3f", *v) for v in verts)
            uv_b = b"".join(struct.pack("<2f", *u) for u in uvs)
            idx_b = b"".join(struct.pack("<I", i) for i in idx)
            buf = pos_b + uv_b + idx_b
            (td / "scene.bin").write_bytes(buf)
            gltf_path = td / "scene.gltf"
            gltf_path.write_text(json.dumps({
                "asset": {"version": "2.0"},
                "buffers": [{"uri": "scene.bin", "byteLength": len(buf)}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": len(pos_b)},
                    {"buffer": 0, "byteOffset": len(pos_b), "byteLength": len(uv_b)},
                    {"buffer": 0, "byteOffset": len(pos_b) + len(uv_b), "byteLength": len(idx_b)},
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2"},
                    {"bufferView": 2, "componentType": 5125, "count": 6, "type": "SCALAR"},
                ],
                "materials": [{"name": "riverworld_ground__lm0"}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2, "material": 0}]}],
            }), encoding="utf-8")

            spec_path = td / "materials.spec.json"
            spec_path.write_text(json.dumps({
                "textures": [
                    {"name": "T_splat", "file": str(td / "splat.png")},
                    {"name": "T_l0_grass", "file": l0},
                    {"name": "T_l1_dirt", "file": l1},
                    {"name": "T_l2_snow", "file": l2},
                    {"name": "T_l3_rock", "file": l3},
                    {"name": "T_d0_detail_grass", "file": d0},
                ],
                "slots": [{
                    "pattern": "riverworld_ground__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_splat.T_splat",
                            "Layer0": "/Game/MJOLNIR/Maps/RVW/Textures/T_l0_grass.T_l0_grass",
                            "Layer1": "/Game/MJOLNIR/Maps/RVW/Textures/T_l1_dirt.T_l1_dirt",
                            "Layer2": "/Game/MJOLNIR/Maps/RVW/Textures/T_l2_snow.T_l2_snow",
                            "Layer3": "/Game/MJOLNIR/Maps/RVW/Textures/T_l3_rock.T_l3_rock",
                            "Detail0": "/Game/MJOLNIR/Maps/RVW/Textures/T_d0_detail_grass.T_d0_detail_grass",
                        },
                        "scalars": {"Type": 0.0, "Layer0Scale": 1.0, "Detail0Scale": 4.0},
                        "vectors": {"TerrainOn": [1.0, 1.0, 1.0, 1.0], "TerrainTint": [1.0, 1.0, 1.0, 1.0]},
                    },
                }],
            }), encoding="utf-8")

            out_dir = td / "land_out"
            subprocess.run(
                [sys.executable, str(Path(HERE) / "build_landscape.py"),
                 str(gltf_path), str(spec_path), str(out_dir),
                 "--shader", "riverworld_ground", "--texture", "32", "--components", "1", "--look", "LRV", "--name", "LRV"],
                check=True,
            )
            base_out = np.asarray(Image.open(out_dir / "base.png").convert("RGBA"))
            self.assertEqual(base_out.shape, (32, 32, 4))
            # Left quarter (pure R=255 in splat) must be green grass (NOT red) and alpha ~ 0 (grass mask)!
            left_px = base_out[16, 4]
            self.assertGreater(int(left_px[1]), int(left_px[0]) + 80)
            self.assertLess(int(left_px[3]), 15)
            # Right quarter (pure B=255 in splat) must be bright snow (NOT blue) and alpha ~ 255 (non-grass)!
            right_px = base_out[16, 27]
            self.assertGreater(int(right_px[0]), 200)
            self.assertGreater(int(right_px[1]), 200)
            self.assertGreater(int(right_px[2]), 210)
            self.assertGreater(int(right_px[3]), 240)
            land_doc = json.loads((out_dir / "landscape.json").read_text(encoding="utf-8"))
            self.assertEqual(land_doc["pbr"]["sea"], [0, 0])

            # Also verify `terrain_layers` in glTF material extras works cleanly via extract_terrain_config.
            gltf_mat = {
                "name": "reach_rmtr__lm0",
                "extras": {"halo": {"terrain_layers": [
                    {"on": True, "base": l0, "base_scale": 2.0},
                    {"on": True, "base": l1, "base_scale": 2.0},
                ]}},
            }
            cfg = build_landscape.extract_terrain_config({"material": {"textures": {}, "scalars": {}, "vectors": {}}}, {}, gltf_mat=gltf_mat)
            self.assertIsNotNone(cfg)
            self.assertEqual(cfg["on"], (1.0, 1.0, 0.0, 0.0))

    def test_multigame_remaster_rvw_swd_z11_valhalla_ca_lockout(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            # 1. Halo 3 riverworld (Valhalla alpine valley: snow+grass+waterfall+river intact, no coastal beach)
            rvw = root / "RVW"
            _write_fake_conversion(rvw, "riverworld", "halo3_mcc", [
                {
                    "pattern": "riverworld_ground__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_riverworld_blend.T_riverworld_blend",
                            "Layer0": "/Game/MJOLNIR/Maps/RVW/Textures/T_valhalla_grass.T_valhalla_grass",
                            "Layer1": "/Game/MJOLNIR/Maps/RVW/Textures/T_valhalla_dirt.T_valhalla_dirt",
                        },
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "riverworld_ground_snow__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {
                            "Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_riverworld_snow_blend.T_riverworld_snow_blend",
                            "Layer0": "/Game/MJOLNIR/Maps/RVW/Textures/T_valhalla_snow.T_valhalla_snow",
                        },
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "riverworld_cliff_blend__lm0$",
                    "material": {
                        "parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain",
                        "textures": {"Base": "/Game/MJOLNIR/Maps/RVW/Textures/T_riverworld_cliff_blend.T_riverworld_cliff_blend"},
                        "scalars": {"Type": 0.0},
                    },
                },
                {
                    "pattern": "riverworld_water_rough__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water", "textures": {}},
                },
                {
                    "pattern": "vahalla_waterfall__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_TransparentAlphaTwoSided.M_CE_TransparentAlphaTwoSided", "textures": {}},
                },
            ], chunk=46148)
            cfg_rvw = remaster_auto.derive_remaster_config("RVW", str(rvw))
            self.assertFalse(cfg_rvw.get("indoor"))
            self.assertEqual(cfg_rvw["look"], "LRV")
            self.assertEqual(cfg_rvw["rocks"], "beach")
            self.assertNotIn("biome", cfg_rvw)
            self.assertIs(cfg_rvw["sea"], False)
            self.assertTrue(cfg_rvw["structure_metal"])
            self.assertIn("riverworld_ground", cfg_rvw["shaders"])
            self.assertIn("riverworld_ground_snow", cfg_rvw["shaders"])
            self.assertIn("riverworld_cliff_blend", cfg_rvw["cliff_shaders"])

            # 2. Reach 20_sword_slayer (Sword Base: indoor PBR structure without forced outdoor Landscape)
            swd = root / "SWD"
            _write_fake_conversion(swd, "20_sword_slayer", "haloreach_mcc", [
                {
                    "pattern": "marble_oni_floor_a_01__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_marble"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "m20_atrium_planter_grass__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_grass"}, "scalars": {"Type": 1.0}},
                },
                {
                    "pattern": "airport_terrain__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_sky"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "m20_ground_lowres_grassybits__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain", "textures": {"Base": "T_bg"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "m20_005_oni_fountain_water__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water", "textures": {}},
                },
                {
                    "pattern": "m20_cliffrocks_a_bsp_040_1__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain", "textures": {"Base": "T_cliff"}, "scalars": {"Type": 0.0}},
                },
            ], chunk=47000)
            cfg_swd = remaster_auto.derive_remaster_config("SWD", str(swd))
            self.assertTrue(cfg_swd["indoor"])
            self.assertFalse(cfg_swd["map_mesh_chunk"])
            self.assertTrue(cfg_swd["structure_metal"])
            self.assertIs(cfg_swd["tess"], False)
            self.assertNotIn("shaders", cfg_swd)
            self.assertNotIn("landscape", cfg_swd)

            # 3. Halo 4 z11_valhalla
            z11 = root / "Z11"
            _write_fake_conversion(z11, "z11_valhalla", "halo4_mcc", [
                {
                    "pattern": "valhalla_terrain__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_valhalla_terrain"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "valhalla_cliff_tile__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_valhalla_cliff"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "valhalla_water_river__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water", "textures": {}},
                },
                {
                    "pattern": "valhalla_water_falls__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_TransparentAlphaTwoSided.M_CE_TransparentAlphaTwoSided", "textures": {}},
                },
            ], chunk=48000)
            cfg_z11 = remaster_auto.derive_remaster_config("Z11", str(z11))
            self.assertFalse(cfg_z11.get("indoor"))
            self.assertEqual(cfg_z11["look"], "LRV")
            self.assertIs(cfg_z11["sea"], False)
            self.assertNotIn("biome", cfg_z11)
            self.assertIn("valhalla_terrain", cfg_z11["shaders"])
            self.assertIn("valhalla_cliff_tile", cfg_z11["cliff_shaders"])
            self.assertTrue(cfg_z11["structure_metal"])

            # 4. H2A ca_lockout (Lockdown: indoor Forerunner facility, skybox terrain/vista excluded)
            cal = root / "CAL"
            _write_fake_conversion(cal, "ca_lockout", "halo2a_mcc", [
                {
                    "pattern": "ca_lockout_floors_forerunner_trim02_floorblend__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_floor"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "ca_lockout_sky_terrain_mountain01__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_sky_mtn"}, "scalars": {"Type": 0.0}},
                },
                {
                    "pattern": "ca_lockout_icecliff_vista_opaque__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_vista_cliff"}, "scalars": {"Type": 0.0}},
                },
            ], chunk=49000)
            cfg_cal = remaster_auto.derive_remaster_config("CAL", str(cal))
            self.assertTrue(cfg_cal["indoor"])
            self.assertFalse(cfg_cal["map_mesh_chunk"])
            self.assertTrue(cfg_cal["structure_metal"])
            self.assertEqual(cfg_cal["biome"], "snow")
            self.assertEqual(cfg_cal["rocks"], "snow")
            self.assertIs(cfg_cal["tess"], False)
            self.assertNotIn("shaders", cfg_cal)
            self.assertNotIn("landscape", cfg_cal)

            # 5. Multi-map Gen 4 H4 + H2A presets (ca_coagulation desert, ca_zanzibar coastal, wraparound indoor)
            cog = root / "COG"
            _write_fake_conversion(cog, "ca_coagulation", "halo2a_mcc", [
                {
                    "pattern": "coag_terrain__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain", "textures": {"Base": "T_coag_sand"}, "scalars": {}},
                },
            ], chunk=50000)
            cfg_cog = remaster_auto.derive_remaster_config("COG", str(cog))
            self.assertFalse(cfg_cog.get("indoor"))
            self.assertEqual(cfg_cog["biome"], "desert")
            self.assertEqual(cfg_cog["look"], "LBG")
            self.assertIn("coag_terrain", cfg_cog["shaders"])

            zn2 = root / "ZN2"
            _write_fake_conversion(zn2, "ca_zanzibar", "halo2a_mcc", [
                {
                    "pattern": "zanzibar_beach_sand__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain", "textures": {"Base": "T_zan_sand"}, "scalars": {}},
                },
            ], chunk=51000)
            cfg_zn2 = remaster_auto.derive_remaster_config("ZN2", str(zn2))
            self.assertEqual(cfg_zn2["look"], "ZAN")
            self.assertEqual(cfg_zn2["rocks"], "beach")

            wrp = root / "WRP"
            _write_fake_conversion(wrp, "wraparound", "halo4_mcc", [
                {
                    "pattern": "forerunner_deck__lm0$",
                    "material": {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "textures": {"Base": "T_deck"}, "scalars": {"Type": 0.0}},
                },
            ], chunk=52000)
            cfg_wrp = remaster_auto.derive_remaster_config("WRP", str(wrp))
            self.assertTrue(cfg_wrp["indoor"])
            self.assertTrue(cfg_wrp["structure_metal"])
            self.assertIs(cfg_wrp["tess"], False)


if __name__ == "__main__":
    unittest.main()
