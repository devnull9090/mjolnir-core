"""Regression and unit tests for Batch 2 UE5 dual-path fidelity upgrades:
- 4-layer terrain normal binding in ce_material_spec.py & build_ce_materials.py
- Opt-in --render-mode {classic,ue5} / --pbr PBR Surface/SurfaceMetal derivation
- Opt-in --lumen / --flux-water / --pcg-out and halo1_mcc support in gen_ce_level.py
- Expanded Lumen structure chunks in structure_chunks.py
"""
import json
import os
import py_compile
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

import ce_material_spec
import gen_ce_level
import structure_chunks


def _tiny_png(path: Path):
    """Write a valid 1x1 white PNG (no Pillow dependency needed)."""
    import struct
    import zlib

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0)
    idat = zlib.compress(b"\x00\xff\xff\xff\xff")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b""))


class TestDualPathUe5Pipeline(unittest.TestCase):
    def test_build_ce_materials_syntax_and_terrain_bump_guards(self):
        script = REPO / "unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py"
        py_compile.compile(str(script), doraise=True)
        src = script.read_text(encoding="utf-8")
        self.assertIn("TERRAIN_BUMP_CODE", src)
        self.assertIn("if (dot(HasBump, On) < 0.5) return Fallback;", src)
        self.assertIn("TerrainHasBump", src)
        self.assertIn("SSM_WRAP_WORLD_GROUP_SETTINGS", src)
        self.assertIn('terrain_layer_fn("Bump", i, flat)', src)
        self.assertIn("LUMEN_BASE_CODE", src)
        self.assertIn("LUMEN_EMISSIVE_CODE", src)
        self.assertIn("LUMEN_PBR_CODE", src)
        self.assertIn('g.scalar("LumenLit", 0.0)', src)
        self.assertIn('g.scalar("LumenEmissiveGain", 65.0)', src)

    def test_structure_chunks_includes_terrain_and_twosided(self):
        self.assertIn("M_CE_EnvironmentTerrain", structure_chunks.OPAQUE)
        self.assertIn("M_CE_EnvironmentTwoSided", structure_chunks.OPAQUE)
        self.assertIn("M_CE_Environment", structure_chunks.OPAQUE)
        self.assertIn("M_CE_EnvironmentMasked", structure_chunks.OPAQUE)
        self.assertIn("M_CE_EnvironmentMaskedTwoSided", structure_chunks.OPAQUE)
        self.assertIn("M_CE_TransparentAlphaTwoSided", structure_chunks.OPAQUE)
        box = structure_chunks.playable_focus_box({
            "blam": {
                "player_starts": [{"pos": [1000.0, 2000.0, 0.0]}],
                "vehicles": [{"pos": [5000.0, 8000.0, 0.0]}],
            }
        }, 500.0)
        self.assertEqual(box, (500.0, 1500.0, 5500.0, 8500.0))

    def test_ce_material_spec_four_layer_terrain_bumps_and_dual_path_pbr(self):
        with tempfile.TemporaryDirectory() as td:
            staging = Path(td) / "staging"
            (staging / "bsp").mkdir(parents=True)
            for fname in ("blend.png", "l0.png", "l1.png", "b0.png", "b1.png", "metal.png"):
                _tiny_png(staging / "textures" / fname)

            (staging / "manifest.json").write_text(json.dumps({
                "source": "halo3_mcc",
                "map_name": "valhalla_test",
                "bsps": [{"gltf": "bsp/bsp_0.gltf"}],
            }), encoding="utf-8")

            (staging / "materials.json").write_text(json.dumps({
                "ground_terrain": {
                    "tag_path": "levels\\multi\\riverworld\\shaders\\ground",
                    "shader_class": "shad",
                    "alpha_mode": "OPAQUE",
                    "double_sided": False,
                    "base_map": "blend.png",
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "blend.png",
                        "detail": {},
                        "bump": {"map": "b0.png", "scale": 4.0},
                        "specular": {"flags": 0, "brightness": 0.0},
                        "self_illum": {},
                        "h3_terrain": {
                            "tint": [1.0, 1.0, 1.0],
                            "weightiest": 0,
                            "layers": [
                                {"on": True, "base": "l0.png", "base_scale": 8.0, "base_aspect": 1.0,
                                 "bump": "b0.png", "bump_scale": 8.0, "bump_aspect": 1.0, "specular": False},
                                {"on": True, "base": "l1.png", "base_scale": 6.0, "base_aspect": 1.5,
                                 "bump": "b1.png", "bump_scale": 6.0, "bump_aspect": 1.5, "specular": True},
                                {"on": False},
                                {"on": False},
                            ],
                        },
                    },
                },
                "forerunner_wall": {
                    "tag_path": "levels\\multi\\riverworld\\shaders\\wall_metal",
                    "shader_class": "shad",
                    "alpha_mode": "OPAQUE",
                    "double_sided": False,
                    "base_map": "metal.png",
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "metal.png",
                        "detail": {},
                        "bump": {},
                        "specular": {"flags": 0, "brightness": 0.5},
                        "self_illum": {},
                    },
                },
            }), encoding="utf-8")

            (staging / "stage_ir.json").write_text(json.dumps({
                "schema_version": 1,
                "materials": {
                    "ground_terrain": {
                        "tag_path": "levels\\multi\\riverworld\\shaders\\ground",
                        "class": "terrain",
                        "pbr": {
                            "roughness_estimate": 0.9,
                            "metallic_estimate": 0.0,
                            "specular_level": 0.25,
                            "emissive_hdr_scale": 0.0,
                        },
                    },
                    "forerunner_wall": {
                        "tag_path": "levels\\multi\\riverworld\\shaders\\wall_metal",
                        "class": "opaque_environment",
                        "pbr": {
                            "roughness_estimate": 0.32,
                            "metallic_estimate": 0.85,
                            "specular_level": 0.6,
                            "emissive_hdr_scale": 0.0,
                        },
                    },
                },
            }), encoding="utf-8")

            scene_path = staging / "bsp" / "bsp_0.gltf"
            scene_path.write_text(json.dumps({
                "asset": {"version": "2.0"},
                "materials": [
                    {"name": "ground_terrain__lm0", "extras": {"halo": {"material": "ground_terrain", "shader_class": "shad"}}},
                    {"name": "forerunner_wall__lm0", "extras": {"halo": {"material": "forerunner_wall", "shader_class": "shad"}}},
                ],
                "meshes": [],
            }), encoding="utf-8")

            classic_out = Path(td) / "classic.spec.json"
            subprocess.run(
                [sys.executable, str(HERE / "ce_material_spec.py"), "--code", "TST",
                 str(staging), "valhalla_test", str(classic_out), str(scene_path)],
                check=True,
            )
            classic = json.loads(classic_out.read_text(encoding="utf-8"))
            self.assertNotIn("render_mode", classic)
            terrain_mat = classic["materials"][0]
            self.assertIn("Bump0", terrain_mat["textures"])
            self.assertIn("Bump1", terrain_mat["textures"])
            self.assertEqual(terrain_mat["vectors"]["TerrainHasBump"], [1.0, 1.0, 0.0, 0.0])
            self.assertAlmostEqual(terrain_mat["scalars"]["Bump1Scale"], 6.0)
            self.assertAlmostEqual(terrain_mat["scalars"]["Bump1Aspect"], 1.5)
            self.assertEqual(terrain_mat["scalars"]["HasBump"], 1.0)
            # Classic mode must NOT inject PBR Surface/SurfaceMetal or LumenLit.
            wall_classic = classic["materials"][1]
            self.assertNotIn("Surface", wall_classic["vectors"])
            self.assertNotIn("SurfaceMetal", wall_classic["vectors"])
            self.assertNotIn("LumenLit", wall_classic["scalars"])
            self.assertNotIn("LumenLit", terrain_mat["scalars"])

            ue5_out = Path(td) / "ue5.spec.json"
            subprocess.run(
                [sys.executable, str(HERE / "ce_material_spec.py"), "--render-mode", "ue5", "--code", "TST",
                 str(staging), "valhalla_test", str(ue5_out), str(scene_path)],
                check=True,
            )
            ue5 = json.loads(ue5_out.read_text(encoding="utf-8"))
            self.assertEqual(ue5["render_mode"], "ue5")
            self.assertEqual(ue5["pbr_overrides"], 1)
            # M_CE_EnvironmentTerrain must NOT receive Surface/SurfaceMetal (its Base is the RGBA splat map),
            # but MUST receive LumenLit=1 and SpecBrightness>=0.75 when any layer has specular=True.
            terrain_ue5 = ue5["materials"][0]
            self.assertNotIn("Surface", terrain_ue5["vectors"])
            self.assertNotIn("SurfaceMetal", terrain_ue5["vectors"])
            self.assertEqual(terrain_ue5["scalars"]["LumenLit"], 1.0)
            self.assertGreaterEqual(terrain_ue5["scalars"]["SpecBrightness"], 0.75)
            wall_ue5 = ue5["materials"][1]
            self.assertIn("Surface", wall_ue5["vectors"])
            self.assertIn("SurfaceMetal", wall_ue5["vectors"])
            self.assertEqual(wall_ue5["scalars"]["LumenLit"], 1.0)
            self.assertEqual(wall_ue5["scalars"]["LumenEmissiveGain"], 65.0)
            self.assertAlmostEqual(wall_ue5["vectors"]["Surface"][2], 0.32, places=3)
            self.assertAlmostEqual(wall_ue5["vectors"]["SurfaceMetal"][0], 0.85, places=3)
            # Masked two-sided foliage must be excluded from apply_ue5_pbr_hints.
            foliage_entry = {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentMaskedTwoSided.M_CE_EnvironmentMaskedTwoSided",
                             "scalars": {}, "vectors": {}}
            self.assertFalse(ce_material_spec.apply_ue5_pbr_hints(foliage_entry, {"pbr": {"roughness_estimate": 0.4}}))

    def test_gen_ce_level_h1_mcc_and_ue5_lumen_pcg_flux(self):
        self.assertEqual(gen_ce_level.SOURCE_GAMES["halo1_mcc"], "Halo: Combat Evolved")
        self.assertEqual(gen_ce_level.SOURCE_GAMES["halo1_classic"], "Halo: Combat Evolved")

        delta = [1.0, -2.0, 0.5]
        to_ue = lambda p: [round((p[0] + delta[0]) * 304.8, 1),
                           round(-(p[1] + delta[1]) * 304.8, 1),
                           round((p[2] + delta[2]) * 304.8, 1)]
        placement = {
            "world_unit_meters": 3.048,
            "entries": [
                {
                    "kind": "sky",
                    "outdoor_ambient": {"color": [0.7, 0.8, 0.9], "power": 0.4},
                },
                {
                    "kind": "scenery",
                    "tag_class": "dctr",
                    "decorator": True,
                    "asset": "levels\\multi\\valhalla\\grass_clump",
                    "pos": [2.0, 3.0, 1.0],
                    "basis": [[1.0, 0.0, 0.0], [0.0, 0.8, 0.6], [0.0, -0.6, 0.8]],
                },
                {
                    "kind": "scenery",
                    "asset": "scenery\\lamp",
                    "pos": [0.0, 0.0, 2.0],
                    "rot": [1.5707963267948966, 0.0, 0.0],
                    "lights": [
                        {"offset": [1.0, 0.0, 0.0], "color_rgb": [1.0, 0.8, 0.6], "intensity": 3.0, "radius": 4.0},
                        {"offset": [0.0, 0.0, 0.0], "color_rgb": [1.0, 1.0, 1.0], "intensity": 0.0, "radius": 1.0},
                    ],
                },
            ],
        }
        stage_ir = {
            "lumen_lights": [{
                "source_name": "base_lamp_0",
                "kind": "placed_light",
                "pos_wu": [2.0, 3.0, 1.0],
                "color": [0.9, 0.95, 1.0],
                "intensity": 3.0,
                "radius_wu": 4.0,
            }],
            "pcg_decorators": [{
                "source_asset": "levels\\multi\\valhalla\\grass_clump",
                "tag_class": "dctr",
                "instance_count": 1,
                "target_surface": "bsp_terrain",
                "provenance_locked": True,
            }],
            "materials": {
                "creek_water": {
                    "class": "water",
                    "pbr": {
                        # Exact crates/blam-cache/src/ir/materials.rs WaterFluxSpec schema!
                        "water_flux": {
                            "enabled": True,
                            "wave_height_m": 0.185,
                            "ripple_map": "waves.png",
                            "reflection_faces": [],
                            "recommended_master": "/Game/MJOLNIR/Water/M_CE_Ocean.M_CE_Ocean",
                        },
                    },
                }
            },
        }

        # Case 1: H1/H2 skylight (blank template intensity-only) -> enriched color & safe 0.15 sky_leak (NOT 1.0).
        level = {"schema_version": 1, "name": "bloodgulch",
                 "environment": {"skylight": {"intensity": 3.0}, "post": {}}}
        n_lights = gen_ce_level.apply_ue5_lumen(level, ".", placement, to_ue, stage_ir)
        self.assertEqual(n_lights, 1)
        self.assertEqual(level["render_mode"], "ue5")
        self.assertEqual(level["lights"][0]["pos"], to_ue([2.0, 3.0, 1.0]))
        self.assertEqual(level["lights"][0]["radius"], round(4.0 * 304.8, 1))
        # Calibrated unitless intensity (intensity=3.0 -> 3.0 * (600/256/3) = 2.344; *256 at runtime = 600).
        self.assertAlmostEqual(level["lights"][0]["intensity"], 2.344, places=3)
        self.assertEqual(level["environment"]["skylight"]["color"], [0.7, 0.8, 0.9])
        self.assertAlmostEqual(level["environment"]["post"]["sky_leak"], gen_ce_level.LUMEN_DEFAULT_SKY_LEAK)

        # Case 2: Placement fallback rotates offset by entry.rot and skips intensity == 0 flare-only light.
        level_fb = {"schema_version": 1, "name": "bg_fb", "environment": {"post": {}}}
        n_fb = gen_ce_level.apply_ue5_lumen(level_fb, ".", placement, to_ue, None)
        self.assertEqual(n_fb, 1)
        self.assertEqual(level_fb["lights"][0]["pos"], to_ue([0.0, 1.0, 2.0]))

        # Case 3: Real WaterFluxSpec wave_height_m -> dimensionless M_CE_Ocean waves & WaveAmplitude.
        applied_water = gen_ce_level.apply_flux_water_hints(level, [], stage_ir)
        self.assertTrue(applied_water)
        self.assertEqual(level["environment"]["water"]["style"], "ocean")
        self.assertAlmostEqual(level["environment"]["water"]["waves"], 0.55)
        self.assertAlmostEqual(level["environment"]["water"]["params"]["WaveAmplitude"], 0.55)
        self.assertNotIn("source", level["environment"]["water"]["params"])

        with tempfile.TemporaryDirectory() as td:
            n_pcg, cand_path, req_path = gen_ce_level.export_pcg_candidates(td, "bloodgulch", placement, delta, stage_ir)
            self.assertEqual(n_pcg, 1)
            cand = json.loads(Path(cand_path).read_text(encoding="utf-8"))
            req = json.loads(Path(req_path).read_text(encoding="utf-8"))
            self.assertEqual(cand["schema"], 1)
            self.assertEqual(cand["coordinates"], "authoring metres Z up")
            pt = cand["points"][0]
            # Verify exact right-handed Z-up metres -> MjolnirPCGLibrary (100*X, -100*Y, 100*Z) == to_ue!
            ue_from_pcg = [round(pt["position"][0] * 100.0, 1),
                           round(-pt["position"][1] * 100.0, 1),
                           round(pt["position"][2] * 100.0, 1)]
            self.assertEqual(ue_from_pcg, to_ue([2.0, 3.0, 1.0]))
            self.assertEqual(pt["normal"], [0.0, -0.6, 0.8])
            job = req["jobs"][0]
            self.assertTrue(job["graph"].startswith("/Game/MJOLNIR/PCGAuthoring/"))
            self.assertGreater(job["scale_min"], 0.0)
            self.assertLessEqual(job["scale_min"], job["scale_max"])

    def test_h3_ue5_lumen_unifies_exposure_haze_and_emissive_fixtures(self):
        import struct
        with tempfile.TemporaryDirectory() as td:
            # Build a tiny glTF with one emissive ceiling light triangle facing -Z (downward in UE = -Y in glTF).
            td_path = Path(td)
            # glTF (x, y, z) m -> UE (x, z, y) * 100 cm: triangle at y=3.0 m (UE z=300 cm), area=0.5 m^2.
            pos_bytes = struct.pack("<9f", 0.0, 3.0, 0.0, 1.0, 3.0, 0.0, 0.0, 3.0, 1.0)
            nrm_bytes = struct.pack("<9f", 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0)
            idx_bytes = struct.pack("<3I", 0, 1, 2)
            buf = pos_bytes + nrm_bytes + idx_bytes
            (td_path / "scene.bin").write_bytes(buf)
            scene_gltf = td_path / "scene.gltf"
            scene_gltf.write_text(json.dumps({
                "asset": {"version": "2.0"},
                "buffers": [{"uri": "scene.bin", "byteLength": len(buf)}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": len(pos_bytes)},
                    {"buffer": 0, "byteOffset": len(pos_bytes), "byteLength": len(nrm_bytes)},
                    {"buffer": 0, "byteOffset": len(pos_bytes) + len(nrm_bytes), "byteLength": len(idx_bytes)},
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                    {"bufferView": 2, "componentType": 5125, "count": 3, "type": "SCALAR"},
                ],
                "materials": [{"name": "light_florescent_a_illum__lm0"}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2, "material": 0}]}],
            }), encoding="utf-8")

            placement = {
                "entries": [{
                    "kind": "sky",
                    "lights": [{"affects_exteriors": True, "power": 1.0, "diameter": 1.0,
                                "yaw": 0.5, "pitch": 0.785, "color": [0.6, 0.7, 1.0]}],
                    "h3_sky_env": {"upper_luma": 0.4},
                }]
            }
            stage_ir = {
                "lumen_lights": [
                    {"source_name": "fx\\waterfall\\waterfall_base", "kind": "light_volume",
                     "pos_wu": [1.0, 2.0, 3.0], "color": [1.0, 0.95, 0.85], "intensity": 1.5, "radius_wu": 3.5},
                    {"source_name": "fx\\man_cannon\\man_cannon", "kind": "light_volume",
                     "pos_wu": [4.0, 5.0, 6.0], "color": [0.7, 0.85, 1.0], "intensity": 1.5, "radius_wu": 3.5},
                ]
            }
            level = {
                "schema_version": 1,
                "name": "riverworld",
                "environment": {
                    "light_scale": 16.0,
                    "sun": {"pitch": -45.0, "yaw": 155.0, "intensity": 8.0},
                    "skylight": {"cubemap": {"texture": "/Game/MJOLNIR/Maps/RVW/Textures/TC_h3_sky_env.TC_h3_sky_env",
                                             "intensity": 200.0, "color": [1.0, 1.0, 1.0], "below": [0.05, 0.05, 0.05]}},
                    "haze": {"color": [3.2, 4.8, 6.4], "sun": [16.0, 24.0, 32.0, 1.25, 0.0], "sun_relative": True},
                    "post": {"tone_curve": 0.0, "color_grading_lut": "/Game/MJOLNIR/CE/T_H3_DisplayLUT.T_H3_DisplayLUT",
                             "sky_leak": 1.0},
                },
                "decor": [{
                    "id": "riverworld_terrain",
                    "materials": [
                        "donor_slot_0",
                        {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
                         "scalars": {"HasSelfIllum": 1.0},
                         "vectors": {"SelfOn0": [6.0, 6.0, 6.0, 1.0]},
                         "textures": {"SelfIllumMap": "/Game/MJOLNIR/Maps/RVW/Textures/T_light_florescent_a_illum.T_light_florescent_a_illum"}},
                    ],
                }],
            }
            to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
            n = gen_ce_level.apply_ue5_lumen(level, td, placement, to_ue, stage_ir,
                                             scene=str(scene_gltf), source="halo3_mcc", code="RVW")
            # 1 man_cannon (waterfall skipped) + 1 emissive_fixture = 2 lights.
            self.assertEqual(n, 2)
            env = level["environment"]
            self.assertEqual(env["light_scale"], 256.0)
            self.assertEqual(env["sun"]["intensity"], 6.8)
            self.assertEqual(env["sun"]["color"], [1.0, 0.96, 0.91])
            self.assertAlmostEqual(env["skylight"]["cubemap"]["intensity"], round(1.65 * 256.0 / 0.4, 2), places=2)
            self.assertAlmostEqual(env["haze"]["color"][0], 3.2 * (16.0 / 256.0), places=5)
            self.assertAlmostEqual(env["haze"]["sun"][0], 16.0 * (16.0 / 256.0), places=5)
            self.assertEqual(env["post"]["tone_curve"], 1.0)
            self.assertEqual(env["post"]["exposure_bias"], -0.5)
            self.assertEqual(env["post"]["sky_leak"], 0.18)
            self.assertNotIn("color_grading_lut", env["post"])
            self.assertEqual(env["reflections"]["trace_radius"], 35000.0)
            fixture = next(l for l in level["lights"] if l["source"] == "emissive_fixture")
            # Placed +45cm along downward normal (-Z) from z=300 cm -> z=255 cm.
            self.assertAlmostEqual(fixture["pos"][2], 255.0, places=1)
            self.assertEqual(fixture["colour"], [1.0, 1.0, 1.0])

    def test_build_ce_cliffs_response_file_and_convert_sh_ue5_automation(self):
        cliffs_script = REPO / "unreal/MJOLNIRMaterials/Scripts/build_ce_cliffs.py"
        level_script = REPO / "unreal/MJOLNIRMaterials/Scripts/build_ce_level.py"
        py_compile.compile(str(cliffs_script), doraise=True)
        py_compile.compile(str(level_script), doraise=True)
        src = cliffs_script.read_text(encoding="utf-8")
        # Extract and execute `load_mesh_specs()` and `prune_stale_lumen_meshes()`
        # in an isolated namespace (no UE editor needed).
        import ast
        tree = ast.parse(src)
        fns = [n for n in tree.body if isinstance(n, ast.FunctionDef)
               and n.name in ("load_mesh_specs", "prune_stale_lumen_meshes")]
        mod = ast.Module(body=fns, type_ignores=[])
        deleted = []

        class FakeEal:
            def does_directory_exist(self, d):
                return d == "/Game/MJOLNIR/Maps/RVW/Generated"

            def list_assets(self, d, recursive=True, include_folder=False):
                return [
                    "/Game/MJOLNIR/Maps/RVW/Generated/SM_RVW_Lumen_0_0.SM_RVW_Lumen_0_0",
                    "/Game/MJOLNIR/Maps/RVW/Generated/SM_RVW_Lumen_9_9.SM_RVW_Lumen_9_9",
                    "/Game/MJOLNIR/Maps/RVW/Generated/SM_RVW_ShadowShell.SM_RVW_ShadowShell",
                    "/Game/MJOLNIR/Maps/RVW/Generated/SM_RVW_CliffTess.SM_RVW_CliffTess",
                ]

            def delete_asset(self, p):
                deleted.append(p)

        ns = {"os": os, "eal": FakeEal()}
        exec(compile(mod, str(cliffs_script), "exec"), ns)
        load_mesh_specs = ns["load_mesh_specs"]
        prune_stale_lumen_meshes = ns["prune_stale_lumen_meshes"]

        # Re-gridding keeps SM_RVW_Lumen_0_0 + SM_RVW_ShadowShell, preserves non-Lumen SM_RVW_CliffTess,
        # and deletes orphaned SM_RVW_Lumen_9_9.
        prune_stale_lumen_meshes("RVW", ["SM_RVW_Lumen_0_0", "SM_RVW_ShadowShell"])
        self.assertEqual(deleted, ["/Game/MJOLNIR/Maps/RVW/Generated/SM_RVW_Lumen_9_9"])

        with tempfile.TemporaryDirectory() as td:
            # Write with UTF-8 BOM to verify utf-8-sig strips BOM on Windows.
            resp = Path(td) / "specs.txt"
            resp.write_bytes(
                b"\xef\xbb\xbf# comment\n\nSM_TST_Lumen_0_0=C:\\tmp\\cell0.json\nSM_TST_ShadowShell=C:\\tmp\\shell.json\n"
            )
            old_env = (os.environ.get("MJ_CLIFF_MESHES"), os.environ.get("MJ_CLIFF_MESHES_FILE"))
            try:
                os.environ["MJ_CLIFF_MESHES"] = "TST=C:\\tmp\\cliff.json"
                os.environ["MJ_CLIFF_MESHES_FILE"] = str(resp)
                self.assertEqual(load_mesh_specs(), [
                    "TST=C:\\tmp\\cliff.json",
                    "SM_TST_Lumen_0_0=C:\\tmp\\cell0.json",
                    "SM_TST_ShadowShell=C:\\tmp\\shell.json",
                ])
                os.environ["MJ_CLIFF_MESHES_FILE"] = str(Path(td) / "does_not_exist.txt")
                with self.assertRaises(FileNotFoundError):
                    load_mesh_specs()
            finally:
                for k, v in zip(("MJ_CLIFF_MESHES", "MJ_CLIFF_MESHES_FILE"), old_env):
                    if v is None:
                        os.environ.pop(k, None)
                    else:
                        os.environ[k] = v

        # Classic rebuild cleanup in build_ce_level.py prevents stale UE5 Lumen meshes from leaking.
        lvl_src = level_script.read_text(encoding="utf-8")
        self.assertIn('if spec.get("render_mode") != "ue5":', lvl_src)
        self.assertIn('lumen_prefix = f"SM_{code_upper}_Lumen_"', lvl_src)
        self.assertIn('pal_path = f"/Game/MJOLNIR/CETrial/PAL_MJOLNIR_{code_upper}_Meshes"', lvl_src)

        sh = (REPO / "tools/level/convert_ce_map.sh").read_text(encoding="utf-8")
        self.assertIn('cook_classes="Material,MaterialInstanceConstant"', sh)
        self.assertIn('cook_classes="Material,MaterialInstanceConstant,StaticMesh"', sh)
        self.assertIn('code_upper="$(printf', sh)
        self.assertIn('MJ_CLIFF_MESHES=""', sh)
        self.assertIn("MJ_CLIFF_MESHES_FILE=", sh)
        self.assertIn("Saved_build_ce_cliffs.log", sh)
        self.assertIn('"MJOLNIR cliffs: built" not in log', sh)
        self.assertIn('rm -rf -- "$out/lumen_cells" "$out/shadow_shell.json"', sh)
        self.assertIn('if [ "$render_mode" = "ue5" ] && [ "$remaster" != "1" ] && [ "$cook" = "1" ]; then', sh)
        self.assertIn('--remaster)', sh)
        self.assertIn('--bin "$out/$name.foliage.bin" --offset "$delta" --no-cladding', sh)
        self.assertNotIn('--lumen-chunks 1500', sh)

    def test_batch3_embedded_sotr_generic_and_h2_linear_refl(self):
        # 1. Embedded MCC H1 `sotr` stages route through `generic_from_tag` without HCEEK on disk.
        entry = {"name": "teleporter_shield", "scalars": {}, "vectors": {}, "textures": {}}
        sotr_tag = {
            "flags": 4,
            "first_map_type": 0,
            "framebuffer_blend_function": 3,
            "maps": [{
                "flags": 3,
                "map": {"file": "shield_noise.png"},
                "map_u_scale": 2.0, "map_v_scale": 3.0,
                "map_u_offset": 0.1, "map_v_offset": 0.2,
                "map_rotation": 0.5,
                "u_animation_function": 6, "u_animation_period": 4.0, "u_animation_phase": 0.0, "u_animation_scale": 1.0,
                "v_animation_function": 0, "v_animation_period": 0.0, "v_animation_phase": 0.0, "v_animation_scale": 0.0,
                "rotation_animation_function": 0, "rotation_animation_period": 0.0, "rotation_animation_phase": 0.0, "rotation_animation_scale": 0.0,
                "rotation_animation_center": [0.5, 0.5],
            }],
            "stages": [{
                "flags": 0, "color0_source": 0, "color0_animation_function": 0, "color0_animation_period": 1.0,
                "color0_animation_lower_bound": [1.0, 0.2, 0.5, 1.0],
                "color0_animation_upper_bound": [1.0, 0.2, 0.5, 1.0],
                "color1": [1.0, 0.0, 0.0, 0.0],
                "color_input_a": 4, "color_input_a_mapping": 0,
                "color_input_b": 2, "color_input_b_mapping": 0,
                "color_input_c": 0, "color_input_c_mapping": 0,
                "color_input_d": 0, "color_input_d_mapping": 0,
                "color_output_ab": 1, "color_output_ab_function": 0,
                "color_output_cd": 0, "color_output_cd_function": 0,
                "color_output_ab_cd_mux_sum": 0, "color_output_mapping": 0,
                "alpha_input_a": 4, "alpha_input_a_mapping": 0,
                "alpha_input_b": 2, "alpha_input_b_mapping": 0,
                "alpha_input_c": 0, "alpha_input_c_mapping": 0,
                "alpha_input_d": 0, "alpha_input_d_mapping": 0,
                "alpha_output_ab": 1, "alpha_output_cd": 0,
                "alpha_output_ab_cd_mux_sum": 0, "alpha_output_mapping": 0,
            }],
        }
        ok = ce_material_spec.generic_from_tag(entry, sotr_tag, lambda f: f"T_{f}" if f else None)
        self.assertTrue(ok)
        self.assertTrue(entry["parent"].endswith("M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided"))
        self.assertEqual(entry["scalars"]["GenericStages"], 1.0)
        self.assertEqual(entry["textures"]["Map0"], "T_shield_noise.png")
        self.assertEqual(entry["vectors"]["GenK00"], [0.2, 0.5, 1.0, 1.0])

        # Stage using live object color0_source must decline and fall back to chicago,
        # AND chicago fallback must remap `sotr` GENERIC_MAP clamps (bits 1..2 -> bits 2..3).
        sotr_live = json.loads(json.dumps(sotr_tag))
        sotr_live["is_generic"] = True
        sotr_live["maps"][0]["flags"] = 6  # u-clamped + v-clamped in GENERIC_MAP
        sotr_live["stages"][0]["color0_source"] = 1
        self.assertFalse(ce_material_spec.generic_from_tag({"scalars": {}, "vectors": {}, "textures": {}}, sotr_live, lambda f: f))
        fb_entry = {"name": "fb", "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.chicago(fb_entry, {"shader_class": "schi", "tag": sotr_live}, lambda f: f"T_{f}", lambda f: None)
        self.assertEqual(fb_entry["vectors"]["Stage0Misc"][3], 12.0)

        # `MCC_GENERIC=0` disables embedded `sotr` combiner cleanly.
        old_mg = os.environ.get("MCC_GENERIC")
        try:
            os.environ["MCC_GENERIC"] = "0"
            self.assertFalse(ce_material_spec.generic_from_tag({"scalars": {}, "vectors": {}, "textures": {}}, sotr_tag, lambda f: f))
        finally:
            if old_mg is None:
                os.environ.pop("MCC_GENERIC", None)
            else:
                os.environ["MCC_GENERIC"] = old_mg

        # Untinted `sgla` with `background_tint_map: None` must NOT emit a black `tint` pass;
        # `swat` with `flags & 2` (`ocean_static` with `base_map`) must emit `"background"`.
        import merge_ce_scene
        clear_glass_passes = merge_ce_scene.extra_passes({
            "shader_class": "sgla",
            "shader": {
                "tag": {
                    "background_tint_map": None,
                    "background_tint_color": [0.0, 0.0, 0.0],
                    "reflection_map": {"faces": ["f0.png"] * 6},
                    "perpendicular_brightness": 0.25,
                    "parallel_brightness": 0.8,
                }
            },
        })
        self.assertEqual(clear_glass_passes, ["reflection"])
        ocean_passes = merge_ce_scene.extra_passes({
            "shader_class": "swat",
            "shader": {"tag": {"flags": 3}},
        })
        self.assertEqual(ocean_passes, ["background"])

        # 2. `build_ce_materials.py` wires `H2LinearRefl` safely (default 0.0, linear ndv + 0.376471 pre-doubled luma).
        mat_src = (REPO / "unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py").read_text(encoding="utf-8")
        self.assertIn('("H2LinearRefl", 0.0)', mat_src)
        self.assertIn("H2LinearRefl > 0.5", mat_src)
        self.assertIn("0.376471", mat_src)

    def test_batch4_h3_trigger_volumes_and_script_wiring(self):
        import gen_ce_level

        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        placement = {
            "trigger_volumes": [
                {"name": "tv_turret_north0", "object_name": -1, "forward": [2.0, 0.0, 0.0],
                 "up": [0.0, 0.0, 3.0], "position": [10.0, 2.0, 1.0], "extents": [5.0, 6.0, 4.0],
                 "is_kill": False, "is_safe": False},
                # Object-attached volume must be skipped for world-space `blam.trigger_volumes`.
                {"name": "attached_tv", "object_name": 3, "forward": [1.0, 0.0, 0.0],
                 "up": [0.0, 0.0, 1.0], "position": [0.0, 0.0, 0.0], "extents": [1.0, 1.0, 1.0]},
                # Kill volume must be excluded from plain blam.trigger_volumes by default.
                {"name": "kill_safety_net", "object_name": -1, "forward": [1.0, 0.0, 0.0],
                 "up": [0.0, 0.0, 1.0], "position": [0.0, 0.0, -50.0], "extents": [100.0, 100.0, 5.0],
                 "is_kill": True, "is_safe": False},
                # Degenerate (zero or collinear) basis must be rejected.
                {"name": "bad_zero_fwd", "object_name": -1, "forward": [0.0, 0.0, 0.0],
                 "up": [0.0, 0.0, 1.0], "position": [0.0, 0.0, 0.0], "extents": [1.0, 1.0, 1.0]},
                {"name": "bad_collinear", "object_name": -1, "forward": [0.0, 0.0, 1.0],
                 "up": [0.0, 0.0, -1.0], "position": [0.0, 0.0, 0.0], "extents": [1.0, 1.0, 1.0]},
                # Folded-name duplicate (spaces/hyphens/case matching blam-cli) must be deduplicated.
                {"name": "TV-Turret North0", "object_name": -1, "forward": [1.0, 0.0, 0.0],
                 "up": [0.0, 0.0, 1.0], "position": [0.0, 0.0, 0.0], "extents": [2.0, 2.0, 2.0]},
            ],
            "h3_scripts": {"hsc": "scripts/shrine.hsc"},
        }
        tvs = gen_ce_level.staged_trigger_volumes(placement, to_ue)
        self.assertEqual(len(tvs), 1)
        self.assertEqual(tvs[0]["name"], "tv_turret_north0")
        self.assertEqual(tvs[0]["pos"], [3048.0, -609.6, 304.8])
        self.assertEqual(tvs[0]["forward"], [1.0, 0.0, 0.0])
        self.assertEqual(tvs[0]["up"], [0.0, 0.0, 1.0])
        self.assertEqual(tvs[0]["extents"], [5.0, 6.0, 4.0])
        self.assertEqual(len(gen_ce_level.staged_trigger_volumes(placement, to_ue, include_kill_safe=True)), 2)

        with tempfile.TemporaryDirectory() as td:
            staging = Path(td) / "stage"
            (staging / "scripts").mkdir(parents=True)
            (staging / "scripts" / "shrine.hsc").write_text("(script startup test_main (print \"ok\"))\n", encoding="utf-8")
            out_level = Path(td) / "out" / "level.json"
            level = {"blam": {"clear": {}}}
            wired = gen_ce_level.wire_h3_script(level, str(staging), placement, str(out_level), "SHR", "auto")
            self.assertEqual(wired, "shr.hsc")
            self.assertEqual(level["blam"]["script"], "shr.hsc")
            self.assertTrue(level["blam"]["clear"]["scripts"])
            self.assertTrue((Path(td) / "out" / "shr.hsc").is_file())
            with self.assertRaises(FileNotFoundError):
                gen_ce_level.wire_h3_script(level, str(staging), placement, str(out_level), "SHR", str(Path(td) / "missing.hsc"))
            self.assertIsNone(gen_ce_level.wire_h3_script(level, str(staging), {}, str(out_level), "SHR", "auto"))

        # Verify default classic invocation does not emit trigger_volumes unless opted in.
        gen_src = (REPO / "tools/level/gen_ce_level.py").read_text(encoding="utf-8")
        self.assertIn('script_spec = getattr(a, "scenario_script", None) or a.h3_script', gen_src)
        self.assertIn("if script_spec or a.include_trigger_volumes:", gen_src)

    def test_batch6_reach_and_gen4_pipeline_wiring(self):
        import gen_ce_level
        for src_id, title in (
            ("haloreach_mcc", "Halo: Reach"),
            ("halo4_mcc", "Halo 4"),
            ("halo2a_mcc", "Halo 2: Anniversary"),
        ):
            self.assertEqual(gen_ce_level.SOURCE_GAMES[src_id], title)
            self.assertIn(src_id, gen_ce_level.CACHE_STAGED)
        sh = (REPO / "tools/level/convert_ce_map.sh").read_text(encoding="utf-8")
        self.assertIn("halo2_mcc|halo3_mcc|haloreach_mcc|halo4_mcc|halo2a_mcc) cache_staged=1", sh)
        self.assertIn('! -f "$staging/bsp/clusters_0.json"', sh)
        # flare_decor must skip sky entries that have lights but no `pos` (h1_mcc/reach/h4).
        flares = gen_ce_level.flare_decor(
            {"entries": [{"kind": "sky", "lights": [{"power": 1.0, "color": [1.0, 1.0, 1.0]}]}]},
            "/Game/MJOLNIR/Maps/BLG/Textures",
            lambda p: [p[0] * 304.8, -p[1] * 304.8, p[2] * 304.8],
        )
        self.assertEqual(flares, [])
        # spawn_plan must handle Reach/H4 starts using `team_index`, `team=None`, or missing both
        # without TypeError in sorted() and without mis-assigning neutral starts to Red (0).
        spawns, spawn_sets = gen_ce_level.spawn_plan(
            [
                {"pos": [1.0, 2.0, 3.0], "facing": 0.5, "team": None, "team_index": 1, "games": ["Ctf"]},
                {"pos": [4.0, 2.0, 3.0], "facing": 0.5, "team": None, "games": ["Ctf"]},
                {"pos": [7.0, 2.0, 3.0], "facing": 0.5, "games": ["Ctf"]},
                {"pos": [10.0, 2.0, 3.0], "facing": 0.5, "team": 0, "games": ["Ctf"]},
            ],
            halo2=True,
        )
        by_x = {s["start"]["pos"][0]: s["label"] for s in spawns}
        self.assertEqual(by_x[1.0], "ctf_spawn_blue")
        self.assertEqual(by_x[4.0], "ctf_spawn_none")
        self.assertEqual(by_x[7.0], "ctf_spawn_none")
        self.assertEqual(by_x[10.0], "ctf_spawn_red")
        self.assertEqual(spawn_sets, [])

    def test_batch6_shadow_shell_two_level_grid(self):
        import struct, subprocess
        with tempfile.TemporaryDirectory() as td:
            td_path = Path(td)
            # glTF (x, y_up, z) m -> UE (x, z, y) * 100 cm.
            verts = [
                # 1. Wall A (normal +X -> UE +X): at x=0, UE y in [0,400], z in [0,300] (fine grid)
                (0.0, 0.0, 0.0), (0.0, 0.0, 4.0), (0.0, 3.0, 4.0), (0.0, 3.0, 0.0),
                # 2. Wall B (normal +Z -> UE +Y): at UE y=0, x in [0,400], z in [0,300] (inside corner with Wall A)
                (0.0, 0.0, 0.0), (0.0, 3.0, 0.0), (4.0, 3.0, 0.0), (4.0, 0.0, 0.0),
                # 3. Thin-wall backing 4 cm behind Wall A (x=-0.04 m, normal -X -> UE -X):
                #    Wall A's -X behind-rays hit this at t=3.9 cm -> 0.45*3.9=1.755 < 3.0 cm -> Wall A rejected!
                (-0.04, 0.0, 0.0), (-0.04, 3.0, 0.0), (-0.04, 3.0, 4.0), (-0.04, 0.0, 4.0),
                # 4. Large 20m floor (normal +Y -> UE +Z) at z=0: spans >64 fine cells -> coarse grid!
                (0.0, 0.0, 0.0), (20.0, 0.0, 0.0), (20.0, 0.0, 20.0), (0.0, 0.0, 20.0),
                # 5. Raised deck 20 cm above the 20m floor (y_up=0.20 m, normal +Y -> UE +Z):
                #    Its -Z behind-rays MUST hit the coarse-grid floor at t=19.9 cm -> depth clamped to ~8.955 cm (z ~ 11.05 cm)!
                (5.0, 0.20, 5.0), (7.0, 0.20, 5.0), (7.0, 0.20, 7.0), (5.0, 0.20, 7.0),
            ]
            norms = (
                [(1.0, 0.0, 0.0)] * 4
                + [(0.0, 0.0, 1.0)] * 4
                + [(-1.0, 0.0, 0.0)] * 4
                + [(0.0, 1.0, 0.0)] * 4
                + [(0.0, 1.0, 0.0)] * 4
            )
            indices = [
                0, 1, 2, 0, 2, 3,
                4, 5, 6, 4, 6, 7,
                8, 9, 10, 8, 10, 11,
                12, 13, 14, 12, 14, 15,
                16, 17, 18, 16, 18, 19,
            ]
            pos_b = b"".join(struct.pack("<3f", *v) for v in verts)
            nrm_b = b"".join(struct.pack("<3f", *n) for n in norms)
            idx_b = b"".join(struct.pack("<I", i) for i in indices)
            buf = pos_b + nrm_b + idx_b
            (td_path / "scene.bin").write_bytes(buf)
            scene = td_path / "scene.gltf"
            scene.write_text(json.dumps({
                "asset": {"version": "2.0"},
                "buffers": [{"uri": "scene.bin", "byteLength": len(buf)}],
                "bufferViews": [
                    {"buffer": 0, "byteOffset": 0, "byteLength": len(pos_b)},
                    {"buffer": 0, "byteOffset": len(pos_b), "byteLength": len(nrm_b)},
                    {"buffer": 0, "byteOffset": len(pos_b) + len(nrm_b), "byteLength": len(idx_b)},
                ],
                "accessors": [
                    {"bufferView": 0, "componentType": 5126, "count": len(verts), "type": "VEC3"},
                    {"bufferView": 1, "componentType": 5126, "count": len(norms), "type": "VEC3"},
                    {"bufferView": 2, "componentType": 5125, "count": len(indices), "type": "SCALAR"},
                ],
                "materials": [{"name": "wall_mat"}],
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2, "material": 0}]}],
            }), encoding="utf-8")
            lvl = td_path / "test.level.json"
            lvl.write_text(json.dumps({
                "decor": [{
                    "id": "test_terrain",
                    "materials": ["slot0", {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment"}],
                }],
            }), encoding="utf-8")
            out = td_path / "shadow_shell.json"
            r = subprocess.run(
                [sys.executable, str(REPO / "tools/level/shadow_shell.py"), str(lvl), str(scene), str(out)],
                capture_output=True, text=True, check=True,
            )
            # 10 solid tris: Wall A (2) & thin backing (2) face each other across 4cm -> rejected (4 without room);
            # Wall B (2) + 20m floor (2) at full 20cm; raised deck (2) clamped by coarse-grid floor hit at ~8.96cm!
            self.assertIn("6 shell triangle(s) of 10 solid (4 without room behind)", r.stdout)
            self.assertIn("2 clamped", r.stdout)
            shell_doc = json.loads(out.read_text(encoding="utf-8"))
            # Verify the raised deck triangles (x in [500, 700], y in [500, 700]) landed at clamped z ~ 11.05 cm (not 0.0 cm).
            deck_zs = [p[2] for p in shell_doc["positions"] if 499.0 <= p[0] <= 701.0 and 499.0 <= p[1] <= 701.0 and p[2] > 0.0]
            self.assertEqual(len(deck_zs), 6)
            for z in deck_zs:
                self.assertAlmostEqual(z, 11.05, delta=0.1)

    def test_non_h3_ue5_lumen_attaches_whitecube_skylight_and_lifts_additive_decals(self):
        """Halo 1 & Halo 2 UE5 mode must attach `T_CE_WhiteCube` cubemap skylight
        (preventing pitch-black cliffs under unlit SkyAtmosphere), clamp sun to 6.8,
        unify exposure_bias=-0.5 / sky_leak=0.18, and lift additive decal Exposure."""
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]

        # Case 1: Halo 1 Blood Gulch (warm sun, blue outdoor_ambient, additive base symbol decal).
        h1_placement = {
            "entries": [{
                "kind": "sky",
                "outdoor_ambient": {"color": [0.65, 0.65, 0.85], "power": 1.0},
            }],
        }
        h1_level = {
            "schema_version": 1,
            "name": "bloodgulch",
            "environment": {
                "sun": {"pitch": -40.0, "yaw": 170.0, "intensity": 8.0, "color": [1.0, 0.965, 0.871]},
                "atmosphere": True,
                "skylight": {"intensity": 3.0, "color": [1.0, 0.965, 0.871]},
                "post": {"tone_curve": 0.0, "manual_exposure": True, "exposure_bias": 0.0},
            },
            "decor": [
                {
                    "id": "h2_decal_0",
                    "materials": [{
                        "parent": "/Game/MJOLNIR/CE/M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided",
                        "scalars": {"BlendFunction": 3.0},
                    }],
                },
                {
                    "id": "h2_decal_1",
                    "materials": [{
                        "parent": "/Game/MJOLNIR/CE/M_CE_TransparentAlphaTwoSided.M_CE_TransparentAlphaTwoSided",
                        "scalars": {"BlendFunction": 0.0},
                    }],
                },
            ],
        }
        gen_ce_level.apply_ue5_lumen(h1_level, ".", h1_placement, to_ue, None, source="halo1_mcc")
        env = h1_level["environment"]
        self.assertEqual(env["light_scale"], 256.0)
        self.assertEqual(env["sun"]["intensity"], 6.8)
        self.assertEqual(env["sun"]["source_angle"], 0.54)
        self.assertEqual(env["sun"]["shadow_normal_bias"], 2.0)
        cm = env["skylight"]["cubemap"]
        self.assertEqual(cm["texture"], gen_ce_level.H3_WHITE_CUBE)
        self.assertAlmostEqual(cm["intensity"], 1.65 * 256.0, places=2)
        self.assertGreater(cm["color"][2], cm["color"][0])  # blue sky tint from outdoor_ambient
        self.assertEqual(cm["below"], [0.32, 0.25, 0.19])  # warm desert sand bounce
        self.assertEqual(env["post"]["tone_curve"], 1.0)
        self.assertEqual(env["post"]["exposure_bias"], -0.5)
        self.assertEqual(env["post"]["sky_leak"], 0.18)
        # Additive decal gets Exposure=5.0; alpha decal stays untouched.
        self.assertEqual(h1_level["decor"][0]["materials"][0]["scalars"]["Exposure"], 5.0)
        self.assertNotIn("Exposure", h1_level["decor"][1]["materials"][0]["scalars"])

        # Case 2: Halo 2 Lockout (no outdoor_ambient, cool blue haze -> alpine cool sky & bounce).
        h2_level = {
            "schema_version": 1,
            "name": "lockout",
            "environment": {
                "sun": {"pitch": -59.3, "yaw": 102.5, "intensity": 8.0},
                "atmosphere": True,
                "skylight": {"intensity": 3.0},
                "haze": {"color": [0.22, 0.30, 0.60]},
                "post": {"tone_curve": 0.0, "manual_exposure": True, "exposure_bias": 0.0},
            },
            "decor": [],
        }
        gen_ce_level.apply_ue5_lumen(h2_level, ".", {"entries": []}, to_ue, None, source="halo2_mcc")
        cm2 = h2_level["environment"]["skylight"]["cubemap"]
        self.assertEqual(cm2["texture"], gen_ce_level.H3_WHITE_CUBE)
        self.assertGreater(cm2["color"][2], cm2["color"][0])
        self.assertEqual(cm2["below"], [0.22, 0.25, 0.29])

    def test_reach_rmgl_and_rmhg_material_specs(self):
        """Reach `rmgl` glass and `rmhg` holograms (both structured `reach_glass_holo`
        and legacy `materials.json`) must route to translucent Fresnel glass and HDR
        hologram masters with scanline scroll & overlay/mask maps, never flat grey."""
        with tempfile.TemporaryDirectory() as td:
            staging = Path(td) / "staging"
            (staging / "bsp").mkdir(parents=True)
            for fname in (
                "glass_dif.png", "glass_det.png", "glass_bump.png",
                "holo_illum.png", "scanline.png", "holo_mask.png",
                "noise_a.png", "noise_b.png", "gray_50_percent.png",
            ):
                _tiny_png(staging / "textures" / fname)

            (staging / "manifest.json").write_text(json.dumps({
                "source": "haloreach_mcc",
                "map": "20_sword_slayer",
                "bsps": [{"gltf": "bsp/bsp_0.gltf"}],
            }), encoding="utf-8")

            (staging / "materials.json").write_text(json.dumps({
                "sword_glass": {
                    "tag_path": "levels\\solo\\m20\\shaders\\m20_glass_panel_no_break",
                    "shader_class": "schi",
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "base_map": "glass_dif.png",
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmgl",
                        "base_map": "glass_dif.png",
                        "detail": {"primary": "glass_det.png", "primary_scale": 20.0, "primary_aspect": 1.0},
                        "bump": {"map": "glass_bump.png", "scale": 0.05},
                        "reach_glass_holo": {
                            "kind": "glass",
                            "blend_mode": 3,
                            "tint": [0.21, 0.34, 0.29, 2.0],
                            "refraction_scale": 0.05,
                            "fresnel_power": 3.0,
                            "env_specular_contribution": 2.0,
                            "base_map": "glass_dif.png",
                            "detail_map": "glass_det.png",
                            "bump_map": "glass_bump.png",
                            "alpha_blend_source": "from_albedo_alpha",
                        },
                    },
                },
                "sword_holo_scan": {
                    "tag_path": "levels\\solo\\m20\\shaders\\fx_m20_oni_tech_bank_a",
                    "shader_class": "schi",
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "base_map": "gray_50_percent.png",
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "base_map": "gray_50_percent.png",
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 1,
                            "tint": [0.0157, 0.5647, 1.0, 1.0],
                            "emissive_intensity": 12.0,
                            "scanline_speed": 0.3333,
                            "scanline_scroll": [0.0, 0.3333],
                            "self_illum_map": "holo_illum.png",
                            "overlay_map": "scanline.png",
                            "mask_map": "holo_mask.png",
                            "self_illum_mode": "multilayer_additive",
                            "overlay_mode": "additive_detail",
                            "edge_fade_power": 1.0,
                        },
                    },
                },
                "sword_holo_3d": {
                    "tag_path": "levels\\solo\\m20\\shaders\\fx_opcenter_roofglow",
                    "shader_class": "schi",
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "base_map": None,
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "base_map": None,
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 1,
                            "tint": [0.25, 0.5, 1.0, 1.0],
                            "emissive_intensity": 3.0,
                            "layer_depth": 0.1,
                            "layer_contrast": 1.0,
                            "layers_of_4": 4.0,
                            "depth_darken": 0.9,
                            "texcoord_aspect_ratio": 0.5,
                            "self_illum_map": "holo_illum.png",
                            "self_illum_mode": "multilayer_additive",
                        },
                    },
                },
                "sword_holo_plasma": {
                    "tag_path": "objects\\multi\\shaders\\forge_holo_cc",
                    "shader_class": "schi",
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "base_map": None,
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "base_map": None,
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 1,
                            "tint": [0.1, 0.6, 1.0, 1.0],
                            "emissive_intensity": 4.0,
                            "self_illum_mode": "palettized_plasma",
                            "noise_map_a": "noise_a.png",
                            "noise_map_b": "noise_b.png",
                            "mask_map": "holo_mask.png",
                            "overlay_map": "scanline.png",
                            "scanline_scroll": [0.0, 0.2],
                        },
                    },
                },
                "sword_holo_legacy": {
                    "tag_path": "levels\\solo\\m20\\shaders\\m20_oni_screen_changing",
                    "shader_class": "schi",
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "base_map": "gray_50_percent.png",
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "base_map": "gray_50_percent.png",
                        "framebuffer_blend_function": 0,
                        "shader_flags": 4,
                        "chicago_stages": [{"map": "gray_50_percent.png", "u_scale": 1.0, "v_scale": 1.0}],
                        "self_illum": {"map": "holo_illum.png", "map_scale": 1.0, "on_color": [0.4, 2.5, 5.0]},
                    },
                },
            }), encoding="utf-8")

            scene_path = staging / "bsp" / "bsp_0.gltf"
            scene_path.write_text(json.dumps({
                "asset": {"version": "2.0"},
                "materials": [
                    {"name": "sword_glass__lm0", "extras": {"halo": {"material": "sword_glass"}}},
                    {"name": "sword_holo_scan__lm0", "extras": {"halo": {"material": "sword_holo_scan"}}},
                    {"name": "sword_holo_3d__lm0", "extras": {"halo": {"material": "sword_holo_3d"}}},
                    {"name": "sword_holo_plasma__lm0", "extras": {"halo": {"material": "sword_holo_plasma"}}},
                    {"name": "sword_holo_legacy__lm0", "extras": {"halo": {"material": "sword_holo_legacy"}}},
                ],
                "meshes": [],
            }), encoding="utf-8")

            out_spec = Path(td) / "reach_ue5.spec.json"
            subprocess.run(
                [sys.executable, str(HERE / "ce_material_spec.py"), "--render-mode", "ue5", "--code", "SWD",
                 str(staging), "20_sword_slayer", str(out_spec), str(scene_path)],
                check=True,
            )
            doc = json.loads(out_spec.read_text(encoding="utf-8"))
            by_name = {m["name"]: m for m in doc["materials"]}

            # 1. rmgl glass
            gl = by_name["sword_glass__lm0"]
            self.assertTrue(gl["parent"].endswith("M_CE_ReachGlass.M_CE_ReachGlass"))
            self.assertIn("T_glass_dif", gl["textures"]["Map0"])
            self.assertIn("T_glass_det", gl["textures"]["Map1"])
            self.assertEqual(gl["scalars"]["FadeMode"], 1.0)
            self.assertAlmostEqual(gl["scalars"]["FresnelPower"], 3.0)
            self.assertAlmostEqual(gl["scalars"]["RefractionScale"], 0.05)
            self.assertAlmostEqual(gl["vectors"]["Tint"][1], 0.34 ** (1.0 / 2.2), places=5)
            self.assertGreater(gl["scalars"]["Exposure"], 1.0)

            # 2. rmhg scanline overlay + mask + HDR Exposure
            h_scan = by_name["sword_holo_scan__lm0"]
            self.assertTrue(h_scan["parent"].endswith("M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided"))
            self.assertIn("T_holo_illum", h_scan["textures"]["Map0"])
            self.assertIn("T_scanline", h_scan["textures"]["Map1"])
            self.assertIn("T_holo_mask", h_scan["textures"]["Map2"])
            self.assertEqual(h_scan["scalars"]["H3Glow"], 1.0)
            self.assertEqual(h_scan["scalars"]["FadeMode"], 2.0)
            self.assertEqual(h_scan["vectors"]["Stage1VAnim"][0], 6.0)
            self.assertGreaterEqual(h_scan["scalars"]["Exposure"], 12.0)

            # 3. rmhg multilayer_additive -> M_CE_H3Holo
            h_3d = by_name["sword_holo_3d__lm0"]
            self.assertTrue(h_3d["parent"].endswith("M_CE_H3Holo.M_CE_H3Holo"))
            self.assertIn("T_holo_illum", h_3d["textures"]["Map"])
            self.assertAlmostEqual(h_3d["vectors"]["Layer"][0], 0.1)
            self.assertGreaterEqual(h_3d["scalars"]["Exposure"], 3.0)

            # 4. rmhg plasma -> M_CE_H3Plasma
            h_pl = by_name["sword_holo_plasma__lm0"]
            self.assertTrue(h_pl["parent"].endswith("M_CE_H3Plasma.M_CE_H3Plasma"))
            self.assertIn("T_noise_a", h_pl["textures"]["NoiseA"])
            self.assertIn("T_noise_b", h_pl["textures"]["NoiseB"])
            self.assertIn("T_holo_mask", h_pl["textures"]["Mask"])
            self.assertIn("T_scanline", h_pl["textures"]["Overlay"])

            # 5. legacy rmhg without reach_glass_holo must ignore gray_50_percent & render self_illum additively
            h_leg = by_name["sword_holo_legacy__lm0"]
            self.assertTrue(h_leg["parent"].endswith("M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided"))
            self.assertIn("T_holo_illum", h_leg["textures"]["Map0"])
            self.assertNotIn("gray_50_percent", json.dumps(h_leg["textures"]))
            self.assertGreaterEqual(h_leg["scalars"]["Exposure"], 5.0)

    def test_staged_kill_volumes_and_soft_ceilings_transform_blam_to_ue(self):
        origin = (1.0, 2.0, 0.5)
        to_ue = lambda p: [round((p[0] - origin[0]) * 304.8, 1), round(-(p[1] - origin[1]) * 304.8, 1), round((p[2] - origin[2]) * 304.8, 1)]
        placement = {
            "trigger_volumes": [
                {
                    "name": "kill_pit",
                    "object_name": None,
                    "position": [1.0, 2.0, 0.5],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [2.0, 3.0, 4.0],
                    "is_kill": True,
                    "is_safe": False,
                },
                {
                    "name": "attached_vol",
                    "object_name": 0,
                    "position": [0.0, 0.0, 0.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [1.0, 1.0, 1.0],
                    "is_kill": True,
                    "is_safe": False,
                },
                {
                    "name": "plain_script_vol",
                    "object_name": -1,
                    "position": [0.0, 0.0, 0.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [1.0, 1.0, 1.0],
                    "is_kill": False,
                    "is_safe": False,
                },
            ],
            "soft_ceilings": [
                {
                    "name": "upper_cap",
                    "kind": "soft_ceiling",
                    "planes": [[0.0, 1.0, 0.0, 5.0]],
                }
            ],
        }
        kills = gen_ce_level.staged_kill_volumes(placement, to_ue)
        self.assertEqual(len(kills), 1)
        k = kills[0]
        self.assertEqual(k["name"], "kill_pit")
        self.assertEqual(k["pos"], [0.0, 0.0, 0.0])
        self.assertEqual(k["forward"], [1.0, 0.0, 0.0])
        # Blam left = up x forward = (0, 1, 0); reflected into UE Y becomes (0, -1, 0).
        self.assertEqual(k["left"], [0.0, -1.0, 0.0])
        self.assertEqual(k["up"], [0.0, 0.0, 1.0])
        self.assertEqual(k["extents"], [609.6, 914.4, 1219.2])
        self.assertTrue(k["is_kill"])
        self.assertFalse(k["is_safe"])

        # Verify Y-flipped soft ceiling plane `n.p - d = 0`: Blam point (1, 5, 0.5) satisfies y - 5 = 0.
        ceils = gen_ce_level.staged_soft_ceilings(placement, to_ue)
        self.assertEqual(len(ceils), 1)
        pl = ceils[0]["planes"][0]
        self.assertEqual(pl[:3], [0.0, -1.0, 0.0])
        p_ue = to_ue([1.0, 5.0, 0.5])
        self.assertAlmostEqual(pl[0] * p_ue[0] + pl[1] * p_ue[1] + pl[2] * p_ue[2] - pl[3], 0.0, places=2)


        # Verify explicit 0.0 glass/hologram scalars are preserved rather than defaulted.
        zero_glass = {"scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.reach_glass(
            zero_glass,
            {"shader_class": "schi", "base_map": "glass.png"},
            {
                "kind": "glass",
                "fresnel_power": 0.0,
                "refraction_scale": 0.0,
                "env_specular_contribution": 0.0,
            },
            lambda p: p,
            lambda c: None,
            {},
        )
        self.assertEqual(zero_glass["scalars"]["FresnelPower"], 0.0)
        self.assertEqual(zero_glass["scalars"]["RefractionScale"], 0.0)
        self.assertEqual(zero_glass["scalars"]["ReflPara"], 0.0)


class TestGenCeLevelSoundResolution(unittest.TestCase):
    def test_gen4_metadata_only_manifest_skips_missing_files_and_null_zones(self):
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        with tempfile.TemporaryDirectory() as td:
            manifest = {
                "source": "halo4_mcc",
                "background": [],
                "background_zones": [
                    {
                        "cluster": 0,
                        "min": [0.0, 0.0, 0.0],
                        "max": [10.0, 10.0, 10.0],
                        "sound": None,
                        "sound_environment": "sound\\dsp\\a81_slight_reverb",
                    }
                ],
                "emitters": [
                    {
                        "pos": [1.0, 2.0, 3.0],
                        "sound": "sound\\amb\\missing_loop",
                    }
                ],
                "loops": {
                    "sound\\amb\\missing_loop": {
                        "max_distance": 7.0,
                        "tracks": [{"loop": "sound\\amb\\missing_snd", "gain": 1.0, "fade_in": 0.5}],
                        "details": [{"sound": "sound\\amb\\missing_detail", "period": [1.0, 2.0]}],
                    }
                },
                "sounds": {
                    "sound\\amb\\missing_snd": {"loop": "sounds/missing_loop.wav", "files": ["sounds/missing_loop.wav"]},
                    "sound\\amb\\missing_detail": {"files": ["sounds/missing_detail.wav"]},
                },
            }
            Path(td, "sounds.json").write_text(json.dumps(manifest), encoding="utf-8")
            res = gen_ce_level.ambient_sounds(td, "/Game/MJOLNIR/Maps/V4H/Sounds", to_ue)
            self.assertEqual(res, {"background": [], "emitters": []})

    def test_existing_audio_files_strip_sounds_prefix_and_emit_valid_zones(self):
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        with tempfile.TemporaryDirectory() as td:
            sounds_dir = Path(td, "sounds")
            sounds_dir.mkdir(parents=True, exist_ok=True)
            (sounds_dir / "wind_loop.wav").write_bytes(b"RIFF")
            (sounds_dir / "bird.opus").write_bytes(b"OggS")
            manifest = {
                "source": "halo2_mcc",
                "background": ["wind_lsnd"],
                "background_zones": [
                    {"cluster": 0, "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, 1.0], "sound": "wind_lsnd"},
                    {"cluster": 1, "min": [1.0, 1.0, 1.0], "max": [2.0, 2.0, 2.0], "sound": None},
                ],
                "emitters": [],
                "loops": {
                    "wind_lsnd": {
                        "tracks": [{"loop": "wind_snd", "gain": 1.0, "fade_in": 0.5}],
                        "details": [{"sound": "bird_snd", "period": [2.0, 5.0]}],
                    }
                },
                "sounds": {
                    "wind_snd": {"loop": "sounds/wind_loop.wav", "files": ["sounds/wind_loop.wav"]},
                    "bird_snd": {"files": ["bird.opus"]},
                },
            }
            Path(td, "sounds.json").write_text(json.dumps(manifest), encoding="utf-8")
            res = gen_ce_level.ambient_sounds(td, "/Game/MJOLNIR/Maps/ZAN/Sounds", to_ue)
            self.assertEqual(len(res["background"]), 1)
            self.assertEqual(res["background"][0]["wave"], "/Game/MJOLNIR/Maps/ZAN/Sounds/wind_loop.wind_loop")
            self.assertEqual(res["background"][0]["set"], 0)
            self.assertEqual(len(res["details"]), 1)
            self.assertEqual(res["details"][0]["waves"], ["/Game/MJOLNIR/Maps/ZAN/Sounds/bird.bird"])
            self.assertEqual(len(res["zones"]), 1)
            self.assertEqual(res["zones"][0]["set"], 0)

    def test_gen4_atmosphere_exposure_and_ordnance_weapons(self):
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        l2a_level = {"schema_version": 1, "name": "l2a", "environment": {"post": {}}}
        l2a_ir = {
            "lighting": {
                "atmosphere_ext": {
                    "exposure_min": 0.0,
                    "exposure_max": 2.0,
                    "sky_fog_color": [0.195, 0.558, 0.638],
                    "sky_fog_base_height_wu": 6000.0,
                    "sky_fog_height_wu": 150.0,
                    "sky_fog_thickness": 0.017,
                    "sky_fog_distance_wu": 60000.0,
                    "bloom_gain": 0.55,
                    "bloom_inherent": 1.0,
                    "color_grading_lut": "ca_lockout_16_color_grading__lut.png",
                }
            }
        }
        gen_ce_level.apply_ue5_lumen(l2a_level, ".", {"entries": []}, to_ue, l2a_ir, source="halo2a_mcc", code="L2A")
        self.assertEqual(l2a_level["environment"]["post"]["exposure_bias"], -0.35)
        self.assertEqual(l2a_level["environment"]["post"]["sky_leak"], 0.24)
        self.assertEqual(l2a_level["environment"]["skylight"]["cubemap"]["below"], [0.24, 0.28, 0.34])
        self.assertNotIn("haze", l2a_level["environment"])
        self.assertAlmostEqual(l2a_level["environment"]["post"]["bloom"], 0.374, places=3)
        self.assertEqual(l2a_level["environment"]["post"]["bloom_threshold"], 0.75)
        self.assertIn("/Game/MJOLNIR/Maps/L2A/Textures/", l2a_level["environment"]["post"]["color_grading_lut"])

        v4h_level = {"schema_version": 1, "name": "v4h", "environment": {"sun": {"intensity": 6.8}, "post": {}}}
        v4h_placement = {
            "entries": [{
                "kind": "sky",
                "lights": [{"affects_exteriors": True, "power": 1.6, "pitch": 0.715, "yaw": 1.932, "color": [1.0, 0.8562, 0.7067]}],
            }]
        }
        v4h_ir = {
            "lighting": {
                "atmosphere_ext": {
                    "exposure_min": -2.0,
                    "exposure_max": 1.0,
                    "fog_density": 1.0,
                    "fog_color": [0.528, 0.660, 0.639],
                    "fog_start_wu": 3.0,
                    "sky_fog_color": [0.422, 0.919, 1.854],
                    "sky_fog_base_height_wu": 8.0,
                    "sky_fog_height_wu": 30.0,
                    "sky_fog_thickness": 0.6,
                    "sky_fog_distance_wu": 120.0,
                    "rayleigh_scatter": [3.79, 4.13, 4.20],
                    "bloom_gain": 1.25,
                    "bloom_inherent": 0.15,
                    "color_grading_lut": "valhalla_color_grading__lut.png",
                }
            }
        }
        gen_ce_level.apply_ue5_lumen(v4h_level, ".", v4h_placement, to_ue, v4h_ir, source="halo4_mcc", code="V4H")
        self.assertEqual(v4h_level["environment"]["post"]["exposure_bias"], -0.5)
        self.assertEqual(v4h_level["environment"]["post"]["sky_leak"], 0.22)
        self.assertEqual(v4h_level["environment"]["sun"]["source_angle"], 2.2)
        self.assertGreater(v4h_level["environment"]["sun"]["color"][0], v4h_level["environment"]["sun"]["color"][2])
        self.assertAlmostEqual(v4h_level["environment"]["post"]["bloom"], 0.85, places=3)
        self.assertEqual(v4h_level["environment"]["post"]["bloom_threshold"], -1.0)
        self.assertAlmostEqual(v4h_level["environment"]["post"]["bloom_size_scale"], 5.5, places=2)
        self.assertIn("/Game/MJOLNIR/Maps/V4H/Textures/", v4h_level["environment"]["post"]["color_grading_lut"])
        hz = v4h_level["environment"]["haze"]
        self.assertGreater(hz["color"][2], hz["color"][0])
        self.assertAlmostEqual(hz["density"], 0.02367, places=4)
        self.assertEqual(hz["cutoff"], 0)
        self.assertAlmostEqual(hz["max_opacity"], 0.68, places=3)
        self.assertTrue(hz["sun_relative"])

        legacy_level = {"schema_version": 1, "name": "leg", "environment": {"post": {}}}
        legacy_ir = {"lighting": {"atmosphere_ext": {"fog_density": 1.0, "fog_color": [0.528, 0.660, 0.639], "fog_start_wu": 3.0}}}
        gen_ce_level.apply_ue5_lumen(legacy_level, ".", {"entries": []}, to_ue, legacy_ir, source="halo4_mcc")
        self.assertGreaterEqual(legacy_level["environment"]["haze"]["cutoff"], 30000.0)

        h3_water_decor = [{"materials": [{"parent": "/Game/MJOLNIR/CE/M_CE_H3Water.M_CE_H3Water"}]}]
        v4h_ir_water = {"materials": {"w": {"class": "water", "pbr": {"water_flux": {"wave_height_m": 0.03}}}}}
        self.assertFalse(gen_ce_level.apply_flux_water_hints(v4h_level, h3_water_decor, v4h_ir_water))
        self.assertNotIn("water", v4h_level["environment"])

        placement = {
            "entries": [
                {"asset": "objects\\multi\\ordnance\\initial_drop_point", "pos": [1.0, 2.0, 3.0], "rot": [0.0, 0.0, 0.0], "mp_filter": {"role": "ordnance_drop"}},
                {"asset": "objects\\multi\\ordnance\\initial_drop_point", "pos": [4.0, 5.0, 6.0], "rot": [1.57, 0.0, 0.0], "mp_filter": {"role": "ordnance_drop"}},
                {"asset": "objects\\scenery\\rock", "pos": [0.0, 0.0, 0.0]},
            ]
        }
        weps = gen_ce_level.synthesize_h4_ordnance_weapons(
            placement,
            to_ue,
            yaw_ue=lambda r: round(r[0] * 57.2958, 1),
            spawn_time=lambda e, k: 30,
            pickup_flags=lambda lev: {"multiplayer data.spawn flags": 0},
            item_lift=0.2,
        )
        self.assertEqual([w["type"] for w in weps], ["sniper_rifle", "rocket_launcher"])
        self.assertEqual(weps[0]["pos"], to_ue([1.0, 2.0, 3.2]))

    def test_machine_sounds_drops_missing_and_normalizes_present(self):
        with tempfile.TemporaryDirectory() as td:
            sounds_dir = Path(td, "sounds")
            sounds_dir.mkdir(parents=True, exist_ok=True)
            (sounds_dir / "clank.wav").write_bytes(b"RIFF")
            manifest = {
                "sounds": {
                    "present_snd": {"files": ["sounds/clank.wav"], "min_distance": 1.0, "max_distance": 10.0},
                    "missing_snd": {"files": ["sounds/absent.wav"], "min_distance": 1.0, "max_distance": 10.0},
                }
            }
            Path(td, "sounds.json").write_text(json.dumps(manifest), encoding="utf-8")
            decor = [{"motion": {"events": [[0.25, "present_snd"], [0.5, "missing_snd"]]}}]
            gen_ce_level.machine_sounds(decor, td, "/Game/MJOLNIR/Maps/LCK/Sounds")
            events = decor[0]["motion"]["events"]
            self.assertEqual(len(events), 1)
            self.assertEqual(events[0]["wave"], "/Game/MJOLNIR/Maps/LCK/Sounds/clank.clank")

    def test_reach_atmosphere_haze_sun_and_bloom(self):
        to_ue = lambda p: [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]
        swd_level = {"schema_version": 1, "name": "swd", "environment": {"sun": {"intensity": 6.8}, "post": {}}}
        swd_placement = {
            "entries": [{
                "kind": "sky",
                "lights": [{"affects_exteriors": True, "power": 1.6, "pitch": 1.116, "yaw": -2.269, "color": [1.0, 0.748, 0.459]}],
            }]
        }
        swd_ir = {
            "lighting": {
                "atmosphere_ext": {
                    "exposure_min": -1.0,
                    "exposure_max": 0.5,
                    "sky_fog_color": [0.198, 0.333, 0.336],
                    "sky_fog_base_height_wu": 0.0,
                    "sky_fog_height_wu": 5555.0,
                    "sky_fog_thickness": 0.15,
                    "sky_fog_distance_wu": 1414.0,
                    "rayleigh_scatter": [6.52, 4.87, 2.99],
                    "bloom_gain": 0.3,
                    "bloom_inherent": 0.1,
                }
            }
        }
        gen_ce_level.apply_ue5_lumen(swd_level, ".", swd_placement, to_ue, swd_ir, source="haloreach_mcc", code="SWD")
        self.assertEqual(swd_level["environment"]["sun"]["source_angle"], 1.6)
        self.assertGreater(swd_level["environment"]["sun"]["color"][0], swd_level["environment"]["sun"]["color"][2])
        self.assertEqual(swd_level["environment"]["post"]["exposure_bias"], -0.2)
        self.assertEqual(swd_level["environment"]["post"]["bloom_threshold"], 0.7)
        self.assertIn("haze", swd_level["environment"])
        self.assertAlmostEqual(swd_level["environment"]["haze"]["density"], 0.00050, places=4)

        bvr_level = {"schema_version": 1, "name": "bvr", "environment": {"sun": {"intensity": 6.8}, "post": {}}}
        bvr_ir = {
            "lighting": {
                "atmosphere_ext": {
                    "exposure_min": 0.0,
                    "exposure_max": 1.8,
                    "sky_fog_color": [0.356, 0.435, 0.477],
                    "sky_fog_base_height_wu": 0.0,
                    "sky_fog_height_wu": 50.0,
                    "sky_fog_thickness": 0.5,
                    "sky_fog_distance_wu": 5000.0,
                    "bloom_gain": 0.8,
                    "bloom_inherent": 0.2,
                }
            }
        }
        gen_ce_level.apply_ue5_lumen(bvr_level, ".", {"entries": []}, to_ue, bvr_ir, source="haloreach_mcc", code="BVR")
        self.assertEqual(bvr_level["environment"]["post"]["bloom_threshold"], 0.25)
        self.assertAlmostEqual(bvr_level["environment"]["post"]["bloom"], 0.52, places=3)
        self.assertIn("haze", bvr_level["environment"])

    def test_bake_shore_sloped_river(self):
        import numpy as np
        import refine_water_gltf

        def _write_gltf(path: Path, pos: np.ndarray, idx: np.ndarray, uv1: np.ndarray | None = None):
            pos32 = pos.astype(np.float32)
            idx32 = idx.astype(np.uint32)
            pos_b = pos32.tobytes()
            idx_b = idx32.tobytes()
            blob = bytearray(pos_b)
            views = [{"buffer": 0, "byteOffset": 0, "byteLength": len(pos_b)}]
            accs = [{
                "bufferView": 0,
                "componentType": 5126,
                "count": len(pos32),
                "type": "VEC3",
                "min": pos32.min(axis=0).tolist(),
                "max": pos32.max(axis=0).tolist(),
            }]
            attrs = {"POSITION": 0}
            if uv1 is not None:
                uv32 = uv1.astype(np.float32)
                uv_b = uv32.tobytes()
                views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(uv_b)})
                accs.append({"bufferView": 1, "componentType": 5126, "count": len(uv32), "type": "VEC2"})
                attrs["TEXCOORD_1"] = 1
                blob.extend(uv_b)
            idx_bv = len(views)
            idx_acc = len(accs)
            views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(idx_b)})
            accs.append({"bufferView": idx_bv, "componentType": 5125, "count": len(idx32), "type": "SCALAR"})
            blob.extend(idx_b)
            bin_path = path.with_suffix(".bin")
            bin_path.write_bytes(bytes(blob))
            doc = {
                "asset": {"version": "2.0"},
                "buffers": [{"uri": bin_path.name, "byteLength": len(blob)}],
                "bufferViews": views,
                "accessors": accs,
                "meshes": [{"primitives": [{"attributes": attrs, "indices": idx_acc}]}],
            }
            path.write_text(json.dumps(doc), encoding="utf-8")

        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            # Terrain: riverbed slopes from y=-1.5 at z=0 to y=3.5 at z=20 (x in [-4, 4]),
            # flanked by dry banks at y=7.0 outside x in [-4, 4].
            t_pos = np.array([
                [-4.0, -1.5, 0.0], [4.0, -1.5, 0.0], [4.0, 3.5, 20.0], [-4.0, 3.5, 20.0],
                [-12.0, 7.0, 0.0], [-4.0, 7.0, 0.0], [-4.0, 7.0, 20.0], [-12.0, 7.0, 20.0],
                [4.0, 7.0, 0.0], [12.0, 7.0, 0.0], [12.0, 7.0, 20.0], [4.0, 7.0, 20.0],
            ])
            t_idx = np.array([
                0, 1, 2, 0, 2, 3,
                4, 5, 6, 4, 6, 7,
                8, 9, 10, 8, 10, 11,
            ])
            t_gltf = root / "terrain.gltf"
            _write_gltf(t_gltf, t_pos, t_idx)

            # Sloped river surface 1.5 m above the riverbed: y=0.0 at z=0 to y=5.0 at z=20.
            # Notice median(y) ~= 2.5 m, so elevated vertices at z=16..20 (y=4..5 m) exceed sea level.
            w_pos = np.array([
                [-3.0, 0.0, 0.0], [3.0, 0.0, 0.0],
                [-3.0, 2.5, 10.0], [3.0, 2.5, 10.0],
                [-3.0, 5.0, 20.0], [3.0, 5.0, 20.0],
            ])
            w_idx = np.array([0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4])
            w_gltf = root / "water.gltf"
            _write_gltf(w_gltf, w_pos, w_idx, np.zeros((len(w_pos), 2)))

            refine_water_gltf.bake_shore(str(w_gltf), str(t_gltf), cell=2.0, limit=50.0, deep=20.0)
            w_doc = json.loads(w_gltf.read_text(encoding="utf-8"))
            w_bin = (root / w_doc["buffers"][0]["uri"]).read_bytes()
            baked = refine_water_gltf.read_accessor(w_doc, w_bin, w_doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"])
            # Elevated river vertices (rows 4, 5 at y=5.0 m > median 2.5 m) must stay submerged (depth > 0.5 m).
            self.assertGreater(float(baked[4, 1]), 0.5)
            self.assertGreater(float(baked[5, 1]), 0.5)
            self.assertLess(float(baked[4, 0]), 10.0)


if __name__ == "__main__":
    unittest.main()
