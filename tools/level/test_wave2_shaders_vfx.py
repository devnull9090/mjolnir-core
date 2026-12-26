"""Wave 2 Track E Python tests (`G5.2`, `G5.3`, `G5.4`, `G6.2`)."""

import json
import math
import os
import tempfile
import unittest

import sys

sys.path.insert(0, os.path.dirname(__file__))

import ce_material_spec
import vfx_niagara_map


class Wave2ShadersVfxTests(unittest.TestCase):
    def test_gen4_material_and_lightmap_uv_routing(self):
        with tempfile.TemporaryDirectory() as tmp:
            tex_dir = os.path.join(tmp, "textures")
            os.makedirs(tex_dir, exist_ok=True)
            for name in ("alb.png", "nrm.png", "ctrl.png", "det.png", "emi.png", "cc_mask.png", "mt.png", "st.png"):
                with open(os.path.join(tex_dir, name), "wb") as f:
                    f.write(b"\x89PNG\r\n\x1a\n")

            gltf = {
                "materials": [
                    {
                        "name": "g4_panel",
                        "alphaMode": "OPAQUE",
                        "extras": {"halo": {"material": "g4_panel", "lightmap_uv_xform": [0.25, 0.5, 0.25, 0.0]}},
                    },
                    {
                        "name": "h3_pbr_rim",
                        "alphaMode": "MASK",
                        "extras": {"halo": {"material": "h3_pbr_rim", "incident_raw": True}},
                    },
                    {
                        "name": "h2_shield",
                        "alphaMode": "BLEND",
                        "extras": {"halo": {"material": "h2_shield"}},
                    },
                    {
                        "name": "h2_scope",
                        "alphaMode": "OPAQUE",
                        "extras": {"halo": {"material": "h2_scope"}},
                    },
                ]
            }
            scene_path = os.path.join(tmp, "scene.gltf")
            with open(scene_path, "w", encoding="utf-8") as f:
                json.dump(gltf, f)

            materials_json = {
                "g4_panel": {
                    "alpha_mode": "OPAQUE",
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "alb.png",
                        "detail": {},
                        "fogged": True,
                        "dual_vmf": True,
                        "gen4_material": {
                            "shader_path": "shaders/material_shaders/materials/srf_pbr_forerunner",
                            "albedo_map": "alb.png",
                            "normal_map": "nrm.png",
                            "control_map": "ctrl.png",
                            "detail_map": "det.png",
                            "emissive_map": "emi.png",
                            "metallic": 0.85,
                            "roughness": 0.30,
                            "emissive_intensity": 2.5,
                            "uv_scroll": [0.1, -0.2],
                            "lightmap_uv_scale_offset": [0.25, 0.5, 0.25, 0.0],
                        },
                    },
                },
                "h3_pbr_rim": {
                    "alpha_mode": "MASK",
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "alb.png",
                        "detail": {},
                        "fogged": True,
                        "h3_lit_alpha_blend": True,
                        "h3_lit_alpha_blend_hard_cut": {"cut_threshold": 0.5, "alpha_mode": "MASK"},
                        "h3_soft_fade": {"scale": 2.5},
                        "h3_change_color": {
                            "mode": "two_change_color",
                            "channels": 2,
                            "dynamic": True,
                            "mask_map": "cc_mask.png",
                            "mask_xform": [1.0, 1.0, 0.0, 0.0],
                            "colors": [[0.2, 0.4, 0.8], [0.9, 0.2, 0.1]],
                        },
                        "h3_scrolls": {
                            "detail_map": {"u": [2.0, 1.0, 0.0], "v": None},
                            "alpha_map": {"u": [4.0, 2.0, 0.0], "v": None},
                        },
                        "h3_lighting": {
                            "model": "cook_torrance_rim_fresnel",
                            "cook_torrance": True,
                            "pbr_maps": True,
                            "roughness": 0.35,
                            "normal_power": 12.0,
                            "glancing_power": 12.0,
                            "fresnel_steepness": 5.0,
                            "tint_blend": 0.2,
                            "anti_shadow": 0.0,
                            "analytical": 0.6,
                            "area": 0.1,
                            "coefficient": 0.9,
                            "no_mask": False,
                            "normal_tint": [0.5, 0.5, 0.5],
                            "glancing_tint": [0.9, 0.9, 0.9],
                            "material_texture": {"file": "mt.png", "xform": [1.0, 1.0, 0.0, 0.0]},
                            "spec_tint_map": {"file": "st.png", "xform": [1.0, 1.0, 0.0, 0.0]},
                            "rim_fresnel": {
                                "coefficient": 0.45,
                                "color": [0.3, 0.6, 1.0],
                                "power": 3.0,
                                "albedo_blend": 0.25,
                            },
                        },
                    },
                },
                "h2_shield": {
                    "alpha_mode": "BLEND",
                    "shader": {
                        "shader_class": "schi",
                        "h2_template": "plasma_shield_change_color",
                        "fogged": False,
                        "h2_plasma": {
                            "template": "plasma_shield_change_color",
                            "change_color": True,
                            "noise_a": {"file": "alb.png", "xform": [1, 1, 0, 0], "scroll": [0.2, 0.0]},
                            "noise_b": {"file": "det.png", "xform": [1, 1, 0, 0], "scroll": [0.0, 0.1]},
                            "base": {"file": "nrm.png", "xform": [1, 1, 0, 0], "scroll": [0.0, 0.0]},
                            "mask": {"file": "ctrl.png", "xform": [1, 1, 0, 0], "scroll": [0.0, 0.0]},
                            "color0": [0.1, 0.4, 1.0],
                            "color1": [0.2, 0.8, 1.0],
                            "color3": [1.0, 1.0, 1.0],
                            "fade": 0.75,
                        },
                    },
                },
                "h2_scope": {
                    "alpha_mode": "OPAQUE",
                    "shader": {
                        "shader_class": "shad",
                        "shader_type": 0,
                        "h2_template": "scope",
                        "base_map": "alb.png",
                        "detail": {},
                        "self_illum": {},
                        "specular": {"flags": 0, "brightness": 0.0},
                        "h2_specialized": {
                            "option": "scope",
                            "base_map": "alb.png",
                        },
                        "h2_scrolls": {
                            "detail": {"u": [2.0, 1.0, 0.0], "v": None},
                        },
                    },
                },
            }
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as f:
                json.dump(materials_json, f)

            spec_path = os.path.join(tmp, "spec.json")
            orig_argv = list(sys.argv)
            try:
                sys.argv = ["ce_material_spec.py", "--render-mode", "ue5", tmp, "valhalla_test", spec_path, scene_path]
                ce_material_spec.main()
            finally:
                sys.argv = orig_argv

            with open(spec_path, encoding="utf-8") as f:
                spec = json.load(f)

            by_name = {m["name"]: m for m in spec["materials"]}

            # G5.2 + G5.3 Gen 4 checks
            g4 = by_name[ce_material_spec.asset_name("", "g4_panel")]
            self.assertEqual(g4["scalars"]["Gen4Material"], 1.0)
            self.assertAlmostEqual(g4["scalars"]["Gen4Metallic"], 0.85, places=4)
            self.assertAlmostEqual(g4["scalars"]["Gen4Roughness"], 0.30, places=4)
            self.assertEqual(g4["scalars"]["DualVMF"], 1.0)
            self.assertEqual(g4["scalars"]["HasLightmapUVXform"], 1.0)
            self.assertEqual(g4["vectors"]["LightmapUVXform"], [0.25, 0.5, 0.25, 0.0])
            self.assertEqual(g4["vectors"]["Gen4UVScroll"], [0.1, -0.2, 0.0, 0.0])
            self.assertIn("Gen4Control", g4["textures"])
            self.assertIn("Gen4Emissive", g4["textures"])

            # G5.4 H3 checks (and soft_fade strictly excluded!)
            h3m = by_name[ce_material_spec.asset_name("", "h3_pbr_rim")]
            self.assertEqual(h3m["scalars"]["H3PbrMaps"], 1.0)
            self.assertEqual(h3m["scalars"]["H3LitAlphaHardCut"], 1.0)
            self.assertAlmostEqual(h3m["scalars"]["OpacityMaskClipValue"], 0.5, places=4)
            self.assertEqual(h3m["scalars"]["H3HasChangeColor"], 1.0)
            self.assertEqual(h3m["scalars"]["H3ChangeColorChannels"], 2.0)
            self.assertIn("H3ChangeColorMask", h3m["textures"])
            self.assertIn("H3MaterialTex", h3m["textures"])
            self.assertIn("H3SpecTintMap", h3m["textures"])
            self.assertAlmostEqual(h3m["scalars"]["H3RimFresnelCoef"], 0.45, places=4)
            self.assertEqual(h3m["vectors"]["H3AlphaScroll"], [0.5, 0.0, 0.0, 0.0])
            # soft_fade must NOT be wired into UE5 params (fork SceneDepth crash guard)
            for k in list(h3m["scalars"]) + list(h3m["vectors"]):
                self.assertNotIn("softfade", k.lower())
                self.assertNotIn("scenedepth", k.lower())

            # G5.4 H2 specialized checks
            shld = by_name[ce_material_spec.asset_name("", "h2_shield")]
            self.assertEqual(shld["scalars"]["PlasmaChangeColor"], 1.0)
            self.assertIn("Base", shld["textures"])
            scp = by_name[ce_material_spec.asset_name("", "h2_scope")]
            self.assertEqual(scp["scalars"]["H2Specialized"], 1.0)
            self.assertEqual(scp["scalars"]["H2ScopeScreen"], 1.0)
            self.assertEqual(scp["vectors"]["H3DetailScroll"], [0.5, 0.0, 0.0, 0.0])

    def test_dual_vmf_hlsl_include_integrity(self):
        ush = os.path.abspath(
            os.path.join(
                os.path.dirname(__file__),
                "..",
                "..",
                "unreal",
                "MJOLNIRMaterials",
                "Scripts",
                "dual_vmf_decode.ush",
            )
        )
        with open(ush, encoding="utf-8") as f:
            text = f.read()
        self.assertIn("#ifndef MJOLNIR_DUAL_VMF_DECODE_USH", text)
        self.assertIn("DecodeDualVmfBasis", text)
        self.assertIn("EvaluateDualVmfLighting", text)
        self.assertIn("isfinite", text)

    def test_vfx_niagara_mapping_all_presets_and_sanitization(self):
        samples = [
            {"source_name": "fx/water/waterfall_mist", "tag_class": "effe", "world_pos_wu": [1.0, 2.0, 3.0]},
            {"source_name": "fx/steam/vent_steam", "tag_class": "prt3"},
            {"source_name": "fx/electric/spark_burst", "tag_class": "prt3"},
            {"source_name": "fx/teleporter/grav_lift_beam", "tag_class": "beam"},
            {"source_name": "fx/trails/energy_ribbon", "tag_class": "cntl"},
            {"source_name": "fx/flares/sun_lens_flare", "tag_class": "ltvl"},
            {"source_name": "fx/boom/grenade_explosion", "tag_class": "effe", "spawn_rate": float("nan"), "scale_hint": -10.0},
        ]
        manifest = vfx_niagara_map.build_niagara_manifest(samples)
        self.assertEqual(manifest["emitter_count"], 7)
        expected = {
            "NS_CE_Waterfall",
            "NS_CE_Steam",
            "NS_CE_Sparks",
            "NS_CE_TeleporterBeam",
            "NS_CE_EnergyRibbon",
            "NS_CE_LensFlare",
            "NS_CE_Explosion",
        }
        self.assertEqual(set(manifest["templates_used"]), expected)

        wf = next(e for e in manifest["emitters"] if e["template"] == "NS_CE_Waterfall")
        self.assertAlmostEqual(wf["position_cm"][0], 304.8, places=3)
        self.assertAlmostEqual(wf["position_cm"][1], -609.6, places=3)
        self.assertAlmostEqual(wf["position_cm"][2], 914.4, places=3)

        boom = next(e for e in manifest["emitters"] if e["template"] == "NS_CE_Explosion")
        self.assertTrue(math.isfinite(boom["params"]["SpawnRate"]))
        self.assertGreaterEqual(boom["params"]["SpriteScale"], 0.05)

    def test_vfx_dedup_unplaced_filter_and_cap(self):
        many = [
            {"source_name": "fx/steam/unplaced_catalog", "tag_class": "prt3"},  # filtered when filter_unplaced=True
            {"source_name": "fx/sparks/placed_0", "tag_class": "prt3", "position_cm": [10.0, 20.0, 30.0]},
            {"source_name": "fx/sparks/placed_0_dup", "tag_class": "prt3", "position_cm": [10.2, 19.9, 30.1]},
        ]
        many.extend(
            {"source_name": f"fx/sparks/p_{i}", "tag_class": "prt3", "position_cm": [float(i * 500), 0.0, 0.0]}
            for i in range(1, 70)
        )
        m = vfx_niagara_map.build_niagara_manifest(many, filter_unplaced=True)
        self.assertEqual(m["emitter_count"], vfx_niagara_map.MAX_EMITTERS_PER_MAP)
        self.assertNotIn("fx/steam/unplaced_catalog", [e["source_name"] for e in m["emitters"]])
        self.assertEqual(m["emitters"][0]["source_name"], "fx/sparks/placed_0")

    def test_vfx_null_suggestion_draws_nothing(self):
        # Halo 2's two-way teleporter: its motes sit in a folder named
        # waterworks, and the stager says with a null that no system is near.
        path = "effects\\scenarios\\objects\\multi\\waterworks\\2way_teleporter\\plasma_drift"
        placed = {"tag_class": "effe", "tag_path": path, "source_name": path, "position_cm": [1.0, 2.0, 3.0], "world_placed": True}
        null = vfx_niagara_map.build_niagara_manifest([dict(placed, suggested_niagara=None)], filter_unplaced=True)
        self.assertEqual(null["emitters"], [])
        # No key, as Halo 3 stages: the words still choose.
        words = vfx_niagara_map.build_niagara_manifest([placed], filter_unplaced=True)
        self.assertEqual(words["templates_used"], ["NS_CE_TeleporterBeam"])


if __name__ == "__main__":
    unittest.main()
