"""Tests for ce_material_spec.py's choice of master.

    python -m unittest discover -s tools/level -p "test_*.py"
"""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ce_material_spec  # noqa: E402


def chicago(flags, blend, base_map="shield.png"):
    # halo2ue writes double_sided true for every transparent shader, so it is
    # set on both kinds here: the choice must follow the shader's own flag.
    return {"alpha_mode": "BLEND", "double_sided": True,
            "shader": {"shader_class": "schi", "shader_flags": flags,
                       "framebuffer_blend_function": blend, "base_map": base_map,
                       "chicago_stages": [{"map": base_map}] if base_map else []}}


class CookChunkTest(unittest.TestCase):
    def test_tst_shader_chunk_is_compatible_with_published_launcher(self):
        self.assertEqual(ce_material_spec.cook_chunk("TST"), 968)
        self.assertEqual(ce_material_spec.cook_chunk("BGL"), 10000 + int("BGL", 36))


class TransparentMasterTest(unittest.TestCase):
    def spec(self, shaders):
        """Run the spec over one staging whose glTF has a material per shader;
        the parents by material name."""
        with tempfile.TemporaryDirectory() as staging:
            os.makedirs(os.path.join(staging, "textures"))
            open(os.path.join(staging, "textures", "shield.png"), "wb").close()
            with open(os.path.join(staging, "materials.json"), "w", encoding="utf-8") as f:
                json.dump(shaders, f)
            scene = os.path.join(staging, "scene.gltf")
            with open(scene, "w", encoding="utf-8") as f:
                json.dump({"materials": [{"name": k, "extras": {"halo": {"material": k}}} for k in shaders]}, f)
            dest = os.path.join(staging, "spec.json")
            argv = sys.argv
            sys.argv = ["ce_material_spec.py", staging, "test", dest, scene]
            try:
                ce_material_spec.main()
            finally:
                sys.argv = argv
            with open(dest, encoding="utf-8") as f:
                spec = json.load(f)
        return {m["name"]: m["parent"] for m in spec["materials"]}

    def test_two_sided_flag_picks_two_sided_master(self):
        parents = self.spec({
            "generator_shield": chicago(4, 3),       # c_field_generator: two-sided, add
            "arrow": chicago(0, 3),                  # one-sided, add
            "decal_alpha": chicago(2, 0),            # decal bit only, alpha blend
            "glass_mul": chicago(4 | 2, 1),          # two-sided, multiply
            "white_light": chicago(4, 0, base_map=None),  # no bitmap: zero-tint add
        })
        m = ce_material_spec.master
        self.assertEqual(parents["generator_shield"], m("M_CE_TransparentAddTwoSided"))
        self.assertEqual(parents["arrow"], m("M_CE_TransparentAdd"))
        self.assertEqual(parents["decal_alpha"], m("M_CE_TransparentAlpha"))
        self.assertEqual(parents["glass_mul"], m("M_CE_TransparentMulTwoSided"))
        self.assertEqual(parents["white_light"], m("M_CE_TransparentAddTwoSided"))


class Wave6MaterialParamsTest(unittest.TestCase):
    def test_gen4_terrain_excludes_blendmap_and_wires_frost(self):
        tex = lambda n: n
        terrain_entry = {"parent": "/Game/MJOLNIR/CE/M_CE_EnvironmentTerrain.M_CE_EnvironmentTerrain", "scalars": {}, "vectors": {}, "textures": {}}
        s_terr = {"gen4_material": {"metallic": 1.0, "roughness": 0.4, "control_map": "sky_terrain01_blendmap.png"}}
        ce_material_spec.gen4_material_params(terrain_entry, s_terr, None, {}, tex)
        self.assertEqual(terrain_entry["scalars"]["Gen4Metallic"], 0.0)
        self.assertGreaterEqual(terrain_entry["scalars"]["Gen4Roughness"], 0.75)
        self.assertNotIn("Gen4Control", terrain_entry["textures"])

        frost_entry = {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment", "scalars": {}, "vectors": {}, "textures": {}}
        s_frost = {
            "gen4_material": {"metallic": 0.1, "roughness": 0.5, "control_map": "wall_blend.png"},
            "gen4_frost": {
                "mask_map": "wall_frost_mask.png",
                "frost_albedo": "ice_frost.png",
                "frost_normal": "ice_frost_n.png",
                "frost_tiling": [6.0, 6.0],
                "base_scale": [8.0, 8.0],
                "strength": 0.65,
            },
        }
        ce_material_spec.gen4_material_params(frost_entry, s_frost, None, {}, tex)
        self.assertNotIn("Gen4Control", frost_entry["textures"])
        self.assertEqual(frost_entry["scalars"]["Gen4FrostOverlay"], 1.0)
        self.assertEqual(frost_entry["textures"]["Gen4FrostMask"], "wall_frost_mask.png")
        self.assertEqual(frost_entry["vectors"]["Gen4FrostTiling"], [6.0, 6.0, 0.0, 0.0])

    def test_h3_chameleon_organism_and_soft_fade_never_wired(self):
        tex = lambda n: n
        entry = {"scalars": {}, "vectors": {}, "textures": {}}
        s = {
            "h3_chameleon": {"color0": [0.9, 0.2, 0.1], "color1": [0.1, 0.5, 0.9], "fresnel_power": 3.0},
            "h3_organism": {"subsurface_coeff": 0.5, "subsurface_tint": [0.8, 0.3, 0.2]},
            "h3_soft_fade": {"scale": 2.0},
        }
        ce_material_spec.h3_specialized_options(entry, s, tex)
        self.assertEqual(entry["scalars"]["H3Chameleon"], 1.0)
        self.assertEqual(entry["scalars"]["H3Organism"], 1.0)
        self.assertNotIn("SoftFade", str(entry))
        self.assertNotIn("SceneDepth", str(entry))

    def test_gen4_water_routes_h3_water_with_sky_fallback_cube_and_ripples(self):
        tex = lambda n: n
        cube = lambda faces: None
        entry = {"scalars": {}, "vectors": {}, "textures": {}}
        s = {
            "shader_class": "swat",
            "water": {"flags": 0},
            "h3_water": {
                "ripple_map": "__gen4_water_ripple.png",
                "watercolor_texture": "valhalla_river_diffuse.png",
                "foam_texture": "valhalla_river_diffuse.png",
                "water_diffuse": [0.03, 0.11, 0.18],
                "wave_slope_scale": [3.5, 3.5],
            },
            "h3_scrolls": {"wave_slope_array": {"u": [1.0, 0.12, 0.0], "v": [1.0, 0.03, 0.0]}},
        }
        ce_material_spec.water(entry, s, tex, cube, {"pass": "water"})
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_H3Water"))
        self.assertEqual(entry["textures"]["RippleMap0"], "__gen4_water_ripple.png")
        self.assertEqual(entry["textures"]["WatercolorTex"], "valhalla_river_diffuse.png")
        self.assertEqual(entry["textures"]["ReflectionCube"], "/Game/MJOLNIR/CE/T_CE_WhiteCube.T_CE_WhiteCube")
        self.assertIn("SkyTint", entry["vectors"])
        self.assertAlmostEqual(entry["vectors"]["WaveScroll"][0], 0.12, places=4)

    def test_glossy_h3_sculpture_lifts_surface_metal_and_strength(self):
        entry = {"parent": ce_material_spec.master("M_CE_Environment"), "vectors": {}, "scalars": {}, "textures": {}}
        ir_mat = {
            "pbr": {"roughness_estimate": 0.0, "metallic_estimate": 0.0, "specular_level": 0.35},
            "classic": {"h3_lighting": {"roughness": 0.0, "normal_power": 197.1, "glancing_power": 197.1}},
        }
        self.assertTrue(ce_material_spec.apply_ue5_pbr_hints(entry, ir_mat))
        self.assertGreaterEqual(entry["vectors"]["Surface"][0], 0.75)
        self.assertGreaterEqual(entry["vectors"]["SurfaceMetal"][0], 0.45)


if __name__ == "__main__":
    unittest.main()
