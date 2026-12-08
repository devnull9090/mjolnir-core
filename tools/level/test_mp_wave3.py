#!/usr/bin/env python3
"""Unit tests for Wave MP-3: H1 senv/smet, H3 change_color/pbr/rmtr/lighting, Reach/Gen4 glass UV & masters."""
import json
import os
import pathlib
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import ce_material_spec


def _run_spec(materials, extra_halo=None):
    with tempfile.TemporaryDirectory() as td:
        tex_dir = os.path.join(td, "textures")
        os.makedirs(tex_dir)
        for name in ("base.png", "bump.png", "det.png", "ccmask.png", "env.png"):
            open(os.path.join(tex_dir, name), "wb").close()
        with open(os.path.join(td, "materials.json"), "w", encoding="utf-8") as f:
            json.dump(materials, f)
        gltf_mats = []
        for k in materials:
            halo = {"material": k}
            if extra_halo and k in extra_halo:
                halo.update(extra_halo[k])
            gltf_mats.append({"name": k, "extras": {"halo": halo}})
        scene = os.path.join(td, "scene.gltf")
        with open(scene, "w", encoding="utf-8") as f:
            json.dump({"materials": gltf_mats}, f)
        dest = os.path.join(td, "spec.json")
        argv = sys.argv
        sys.argv = ["ce_material_spec.py", td, "test", dest, scene]
        try:
            ce_material_spec.main()
        finally:
            sys.argv = argv
        with open(dest, "r", encoding="utf-8") as f:
            return json.load(f)


class WaveMp3ShadersAndGlassTests(unittest.TestCase):
    def test_h1_senv_alpha_from_base_and_smet_routing(self):
        spec = _run_spec(
            {
                "h1_grate_nobump": {
                    "alpha_mode": "MASK",
                    "double_sided": False,
                    "shader": {
                        "shader_class": "senv",
                        "shader_flags": 1,
                        "base_map": "base.png",
                        "detail": {},
                        "bump": {},
                    },
                },
                "h1_grate_withbump": {
                    "alpha_mode": "MASK",
                    "double_sided": False,
                    "shader": {
                        "shader_class": "senv",
                        "shader_flags": 1,
                        "base_map": "base.png",
                        "detail": {},
                        "bump": {"map": "bump.png", "scale": 1.0},
                    },
                },
                "h1_meter": {
                    "alpha_mode": "BLEND",
                    "double_sided": True,
                    "shader": {
                        "shader_class": "smet",
                        "shader_flags": 4,
                        "framebuffer_blend_function": 3,
                        "base_map": "base.png",
                        "chicago_stages": [{"map": "base.png", "u_scale": 1.0, "v_scale": 1.0}],
                        "meter": {"gradient_max": [0.2, 0.8, 1.0], "tint": [1.0, 1.0, 1.0]},
                    },
                },
            }
        )
        by_name = {m["name"]: m for m in spec["materials"]}
        self.assertEqual(by_name["h1_grate_nobump"]["scalars"].get("AlphaFromBase"), 1.0)
        self.assertNotIn("AlphaFromBase", by_name["h1_grate_withbump"]["scalars"])
        self.assertEqual(by_name["h1_meter"]["parent"], "/Game/MJOLNIR/CE/M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided")
        self.assertEqual(by_name["h1_meter"]["vectors"]["Tint"], [0.2, 0.8, 1.0, 1.0])

    def test_h3_baked_change_color_rmtr_scrolls_and_object_lighting_scalars(self):
        spec = _run_spec(
            {
                "h3_baked_cc": {
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "base.png",
                        "detail": {},
                        "h3_change_color": {
                            "baked": True,
                            "colors": [[0.8, 0.2, 0.2]],
                            "mask_map": "ccmask.png",
                        },
                        "h3_lighting": {
                            "cook_torrance": True,
                            "roughness": 0.35,
                            "normal_power": 18.0,
                            "glancing_power": 18.0,
                            "coefficient": 0.75,
                        },
                    }
                },
                "h3_unbaked_cc": {
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "base.png",
                        "detail": {},
                        "h3_change_color": {
                            "colors": [[0.2, 0.8, 0.2]],
                            "mask_map": "ccmask.png",
                        },
                    }
                },
                "h3_terrain_scroll": {
                    "shader": {
                        "shader_class": "shad",
                        "base_map": "base.png",
                        "detail": {},
                        "h3_terrain": {"layers": [{"base_map": "base.png"}], "tint": [1.0, 1.0, 1.0], "weightiest": 0},
                        "h3_scrolls": {"bump_map": {"u": [1.0, 0.25], "v": [1.0, 0.0]}},
                    }
                },
            }
        )
        by_name = {m["name"]: m for m in spec["materials"]}
        self.assertNotIn("H3HasChangeColor", by_name["h3_baked_cc"]["scalars"])
        self.assertEqual(by_name["h3_baked_cc"]["scalars"].get("H3NormalPower"), 18.0)
        self.assertEqual(by_name["h3_baked_cc"]["scalars"].get("H3SpecCoef"), 0.75)
        self.assertEqual(by_name["h3_baked_cc"]["scalars"].get("H3CookTorrance"), 1.0)
        self.assertNotIn("H3Roughness", by_name["h3_baked_cc"]["scalars"])
        self.assertNotIn("H3Lighting", by_name["h3_baked_cc"]["scalars"])
        self.assertEqual(by_name["h3_unbaked_cc"]["scalars"].get("H3HasChangeColor"), 1.0)
        self.assertEqual(by_name["h3_terrain_scroll"]["vectors"].get("H3BumpScroll"), [0.25, 0.0, 0.0, 0.0])

    def test_reach_base_uv_baked_glass_and_gen4_glass_routing(self):
        spec = _run_spec(
            {
                "reach_glass_scaled": {
                    "shader": {
                        "shader_class": "shad",
                        "reach_group": "rmgl",
                        "base_uv_baked": True,
                        "base_map": "base.png",
                        "detail": {"primary": "det.png", "primary_scale": 2.0, "primary_aspect": 1.0},
                        "reach_glass_holo": {
                            "kind": "glass",
                            "base_map": "base.png",
                            "base_xform": [4.0, 2.0, 0.0, 0.0],
                            "detail_map": "det.png",
                            "detail_xform": [8.0, 4.0, 0.0, 0.0],
                        },
                    }
                },
                "gen4_glass_mat": {
                    "shader": {
                        "shader_class": "shad",
                        "reach_group": "rmgl",
                        "base_map": "base.png",
                        "base_uv_baked": True,
                        "base_uv_scale": [2.0, 2.0],
                        "reach_glass_holo": {
                            "kind": "glass",
                            "base_map": "base.png",
                            "tint": [0.5, 0.7, 0.85, 0.35],
                        },
                    }
                },
                "reach_holo_standin_base": {
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "base_uv_baked": True,
                        "base_uv_scale": [4.0, 2.0],
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 1,
                            "self_illum_map": "det.png",
                            "self_illum_xform": [8.0, 4.0, 0.0, 0.0],
                        },
                    }
                },
                "reach_holo_mul": {
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 2,
                            "self_illum_mode": "off",
                            "base_map": "base.png",
                        },
                    }
                },
                "reach_holo_double_mul": {
                    "shader": {
                        "shader_class": "schi",
                        "reach_group": "rmhg",
                        "reach_glass_holo": {
                            "kind": "hologram",
                            "blend_mode": 4,
                            "self_illum_mode": "off",
                            "base_map": "base.png",
                        },
                    }
                },
            }
        )
        by_name = {m["name"]: m for m in spec["materials"]}
        rg = by_name["reach_glass_scaled"]
        self.assertEqual(rg["parent"], "/Game/MJOLNIR/CE/M_CE_ReachGlass.M_CE_ReachGlass")
        self.assertEqual(rg["vectors"]["Stage0Xform"], [1.0, 1.0, 0.0, 0.0])
        self.assertEqual(rg["vectors"]["Stage1Xform"], [2.0, 2.0, 0.0, 0.0])
        for dead in ("Stage0UAnim", "Stage0VAnim", "Stage0RAnim", "Stage0Misc"):
            self.assertNotIn(dead, rg["vectors"])
        for dead_sc in ("ChicagoFlags", "BlendFunction"):
            self.assertNotIn(dead_sc, rg["scalars"])
        self.assertEqual(by_name["gen4_glass_mat"]["parent"], "/Game/MJOLNIR/CE/M_CE_ReachGlass.M_CE_ReachGlass")
        self.assertEqual(by_name["reach_holo_standin_base"]["vectors"]["Stage0Xform"], [2.0, 2.0, 0.0, 0.0])
        self.assertEqual(by_name["reach_holo_mul"]["parent"], "/Game/MJOLNIR/CE/M_CE_TransparentMulTwoSided.M_CE_TransparentMulTwoSided")
        self.assertNotIn("H3Glow", by_name["reach_holo_mul"]["scalars"])
        self.assertNotIn("Exposure", by_name["reach_holo_mul"]["scalars"])
        self.assertEqual(by_name["reach_holo_double_mul"]["parent"], "/Game/MJOLNIR/CE/M_CE_TransparentMulTwoSided.M_CE_TransparentMulTwoSided")
        self.assertNotIn("H3Glow", by_name["reach_holo_double_mul"]["scalars"])
        self.assertNotIn("Exposure", by_name["reach_holo_double_mul"]["scalars"])

    def test_build_ce_materials_shader_hlsl_fixes(self):
        src = pathlib.Path(ROOT, "unreal/MJOLNIRMaterials/Scripts/build_ce_materials.py").read_text(encoding="utf-8")
        self.assertIn("float x = abs(dot(N, E));", src)
        self.assertIn('("Cam", cam, ""), ("Cube", cube, "RGB")', src)
        self.assertIn("P = clamp(0.27291 * pow(rMap, -2.1973), 1.0, 4096.0);", src)
        self.assertIn("diffuseL *= saturate(1.0 - H3MaterialTex.r);", src)
        self.assertIn("Spec = lerp(0.32, 0.56, saturate(H3MaterialTex.r * SpecMask));", src)
        self.assertIn("Rough = clamp(H3MaterialTex.g, 0.05, 1.0);", src)

    def test_h2_plasma_parameters_exist_in_build_h2_materials(self):
        h2_src = pathlib.Path(ROOT, "unreal/MJOLNIRMaterials/Scripts/build_h2_materials.py").read_text(encoding="utf-8")
        for tpl in ("plasma_alpha", "plasma_mask_offset", "plasma_shield", "plasma_shield_change_color", "overshield"):
            entry = {"textures": {}, "vectors": {}, "scalars": {}}
            p = {
                "template": tpl,
                "noise_a": {"file": "na.png", "xform": [1.0, 1.0, 0.0, 0.0], "scroll": [0.1, 0.0]},
                "noise_b": {"file": "nb.png", "xform": [1.0, 1.0, 0.0, 0.0], "scroll": [0.0, 0.1]},
                "mask": {"file": "mk.png", "xform": [1.0, 1.0, 0.0, 0.0], "scroll": [0.0, 0.0]},
                "base": {"file": "bs.png", "xform": [2.0, 2.0, 0.0, 0.0], "scroll": [0.2, 0.0]},
                "color0": [1.0, 0.5, 0.2],
                "color1": [0.1, 0.2, 0.3],
                "color3": [1.0, 1.0, 1.0],
                "fade": 0.4,
                "change_color": tpl == "plasma_shield_change_color",
            }
            ce_material_spec.h2_plasma(entry, p, lambda f: f"T_{f}" if f else None)
            for k in list(entry["textures"]) + list(entry["vectors"]) + list(entry["scalars"]):
                self.assertIn(f'"{k}"', h2_src, f"M_H2_PlasmaAlpha missing {k} for {tpl}")

    def test_gen4_terrain_excludes_gen4_control_and_gen4_emissive(self):
        spec = _run_spec({
            "gen4_terr": {
                "alpha_mode": "OPAQUE",
                "double_sided": False,
                "shader": {
                    "shader_class": "senv",
                    "shader_flags": 0,
                    "base_map": "base.png",
                    "detail": {},
                    "bump": {},
                    "h3_terrain": {"on": True, "layers": []},
                    "gen4_material": {
                        "control_map": "det.png",
                        "emissive_map": "bump.png",
                        "emissive_intensity": 2.5,
                    },
                },
            }
        })
        m = {m["name"]: m for m in spec["materials"]}["gen4_terr"]
        self.assertTrue(m["parent"].endswith("M_CE_EnvironmentTerrain"))
        self.assertNotIn("Gen4Control", m["textures"])
        self.assertNotIn("Gen4Emissive", m["textures"])
        self.assertNotIn("HasGen4Emissive", m["scalars"])
        self.assertEqual(m["scalars"]["Gen4EmissiveIntensity"], 0.0)


if __name__ == "__main__":
    unittest.main()
