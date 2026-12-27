"""Tests for ce_material_spec.py's choice of master.

    python -m unittest discover -s tools/level -p "test_*.py"
"""
import json
import os
import pathlib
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
    def test_cloud_fade_keeps_the_mask_and_signed_rotation_without_a_white_flash(self):
        stage = {"map": {"file": "bolt.png"}, "rotation_animation_center": [.5, .5],
                 "rotation_animation_function": 6, "rotation_animation_period": 35,
                 "rotation_animation_scale": -360, "flags": 12}
        shader = {"h2_template": "sky_two_add_clouds_clamped", "h2_additive_fade": 0.0,
                  "tag": {"flags": 4, "framebuffer_blend_function": 3,
                          "maps": [stage, {"map": {"file": "mask.png"}}]}}
        entry = {"scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.chicago(entry, shader, lambda f: f, lambda f: None)
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_TransparentAddTwoSided"))
        self.assertEqual(entry["textures"], {"Map0": "bolt.png", "Map1": "mask.png"})
        self.assertEqual(entry["vectors"]["Stage0RAnim"], [6, 35, 0, -360])
        self.assertEqual(entry["vectors"]["Stage0Misc"], [0, .5, .5, 12])
        self.assertEqual(entry["vectors"]["Tint"], [0, 0, 0, 1])

        del shader["h2_additive_fade"]
        ordinary = {"scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.chicago(ordinary, shader, lambda f: f, lambda f: None)
        self.assertNotIn("Tint", ordinary["vectors"])

    def test_h2_glass_with_back_faces_draws_once_per_pass(self):
        tag = {"flags": 12, "diffuse_map": {"file": "window.png"}}
        h2 = {"h2_template": "two_alpha_env_illum", "tag": tag}
        for shader, paired, side in [(h2, True, ""), (h2, False, "TwoSided"),
                                     ({"tag": tag}, True, "TwoSided")]:
            for name, master in [("reflection", "Reflection"), ("tint", "Tint"), (None, "Diffuse")]:
                entry = {"scalars": {}, "vectors": {}, "textures": {}}
                halo = {"pass": name, "has_back_faces": paired}
                ce_material_spec.glass(entry, shader, lambda f, **kw: f, lambda f: f, halo)
                self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_Glass" + master + side))
                if name == "reflection":
                    self.assertEqual(entry["scalars"]["GlassFlags"], 12 if side else 8)
        self.assertEqual(tag["flags"], 12)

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
        self.assertEqual(entry["vectors"]["FoamScale"], [1.0, 1.0, 1.0, 1.0])
        self.assertEqual(entry["vectors"]["FoamScroll"], [0.0, 0.0, 0.0, 0.0])

        river_entry = {"scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.water(river_entry, s, tex, cube, {"pass": "water", "uv_meters_per_unit": [642.59, 640.32]})
        self.assertGreater(river_entry["vectors"]["WaveScale"][0], 100.0)
        self.assertEqual(river_entry["vectors"]["FoamScale"], [1.0, 1.0, 1.0, 1.0])
        self.assertEqual(river_entry["vectors"]["FoamScroll"], [0.0, 0.0, 0.0, 0.0])

    def test_glossy_h3_sculpture_lifts_surface_metal_and_strength(self):
        entry = {"parent": ce_material_spec.master("M_CE_Environment"), "vectors": {}, "scalars": {}, "textures": {}}
        ir_mat = {
            "pbr": {"roughness_estimate": 0.0, "metallic_estimate": 0.0, "specular_level": 0.35},
            "classic": {"h3_lighting": {"roughness": 0.0, "normal_power": 197.1, "glancing_power": 197.1}},
        }
        self.assertTrue(ce_material_spec.apply_ue5_pbr_hints(entry, ir_mat))
        self.assertGreaterEqual(entry["vectors"]["Surface"][0], 0.75)
        self.assertGreaterEqual(entry["vectors"]["SurfaceMetal"][0], 0.45)

    def test_gen4_material_skips_synthetic_surface_override(self):
        entry = {
            "parent": ce_material_spec.master("M_CE_Environment"),
            "vectors": {},
            "scalars": {"Gen4Material": 1.0, "Gen4Roughness": 0.9},
            "textures": {},
        }
        ir_mat = {"pbr": {"roughness_estimate": 0.2, "metallic_estimate": 0.8}}
        self.assertFalse(ce_material_spec.apply_ue5_pbr_hints(entry, ir_mat))
        self.assertNotIn("Surface", entry["vectors"])

    def test_gen4_material_wires_material_color_except_terrain(self):
        tex = lambda n: n
        entry = {"parent": ce_material_spec.master("M_CE_Environment"), "scalars": {}, "vectors": {}, "textures": {}}
        s = {"material_color": [0.56, 0.56, 0.56], "gen4_material": {"metallic": 0.55, "roughness": 0.38}}
        ce_material_spec.gen4_material_params(entry, s, None, {}, tex)
        self.assertEqual(entry["vectors"]["MaterialColor"], [0.56, 0.56, 0.56, 1.0])

        terr = {"parent": ce_material_spec.master("M_CE_EnvironmentTerrain"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.gen4_material_params(terr, s, None, {}, tex)
        self.assertNotIn("MaterialColor", terr["vectors"])

    def test_register_color_grading_lut_emits_lut_flag(self):
        import tempfile
        with tempfile.TemporaryDirectory() as td:
            tex_dir = os.path.join(td, "textures")
            os.makedirs(tex_dir, exist_ok=True)
            lut_name = "environments_shared_valhalla_lut__lut.png"
            with open(os.path.join(tex_dir, lut_name), "wb") as f:
                f.write(b"\x89PNG\r\n\x1a\n")
            with open(os.path.join(td, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({"atmosphere_ext": {"color_grading_lut": lut_name}}, f)
            textures = {}
            asset = ce_material_spec.register_color_grading_lut(td, tex_dir, textures)
            expected = ce_material_spec.asset_name("T_", os.path.splitext(lut_name)[0])
            self.assertEqual(asset, expected)
            self.assertTrue(textures[expected]["lut"])

    def test_reach_water_routes_to_h3_water_with_ripple_cubemap_and_scroll(self):
        tex = lambda n: f"/Tex/{n}" if n else None
        cube = lambda faces: f"/Cube/{faces[0]}" if faces else None
        entry = {"name": "M_Creek", "scalars": {}, "vectors": {}, "textures": {}}
        s = {
            "shader_class": "swat",
            "h3_water": {
                "water_diffuse": [0.01, 0.02, 0.02],
                "watercolor_texture": "ca_bcreek_river_color.png",
                "watercolor_coefficient": 0.2,
                "water_murkiness": 30.0,
                "bankalpha_depth": 0.22,
                "fresnel_coefficient": 0.01,
                "fresnel_exponent": 2.5,
                "reflection_coefficient": 0.1,
                "sunspot_cut": 0.15,
                "slope_range": [1.0, 1.0],
                "wave_slope_scale": [15.0, 5.0],
                "ripple_map": "wave_new_slope_water__ripple.png",
            },
            "h3_scrolls": {"wave_slope_array": {"u": [1.0, 0.08], "v": [1.0, 0.11]}},
            "reflection": {"cube_map": ["c0.png", "c1.png", "c2.png", "c3.png", "c4.png", "c5.png"]},
            "tag": {"flags": 1, "reflection_map": {"faces": ["c0.png", "c1.png", "c2.png", "c3.png", "c4.png", "c5.png"]}},
        }
        ce_material_spec.water(entry, s, tex, cube, {"sky": False})
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_H3Water"))
        self.assertEqual(entry["textures"]["RippleMap0"], "/Tex/wave_new_slope_water__ripple.png")
        self.assertEqual(entry["textures"]["ReflectionCube"], "/Cube/c0.png")
        self.assertEqual(entry["textures"]["WatercolorTex"], "/Tex/ca_bcreek_river_color.png")
        self.assertAlmostEqual(entry["vectors"]["WaveScroll"][0], 0.08, places=5)
        self.assertAlmostEqual(entry["vectors"]["WaveScroll"][1], 0.11, places=5)

    def test_reach_glass_converts_linear_tint_to_srgb_and_preserves_xforms(self):
        tex = lambda n: f"/Tex/{n}" if n else None
        cube = lambda faces: f"/Cube/{faces[0]}" if faces else None
        entry = {"name": "M_ReachGlass", "scalars": {}, "vectors": {}, "textures": {}}
        s = {
            "reflection": {"cube_map": ["f0.png", "f1.png", "f2.png", "f3.png", "f4.png", "f5.png"]},
            "bump": {"map": "glass_bump.png", "scale": 2.0},
        }
        rgh = {
            "kind": "glass",
            "tint": [0.25, 0.5, 0.75, 1.0],
            "base_map": "glass_dif.png",
            "base_xform": [2.0, 3.0, 0.1, 0.2],
            "detail_map": "glass_det.png",
            "detail_xform": [4.0, 5.0, 0.0, 0.0],
            "opacity_fresnel_coefficient": 0.8,
            "opacity_fresnel_bias": 0.1,
            "env_specular_contribution": 1.0,
        }
        ce_material_spec.reach_glass(entry, s, rgh, tex, cube, {})
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_ReachGlass"))
        self.assertEqual(entry["vectors"]["Stage0Xform"], [2.0, 3.0, 0.1, 0.2])
        self.assertEqual(entry["vectors"]["Stage1Xform"], [4.0, 5.0, 0.0, 0.0])
        self.assertEqual(entry["textures"]["ReflectionCube"], "/Cube/f0.png")
        self.assertAlmostEqual(entry["vectors"]["Tint"][0], 0.25 ** (1.0 / 2.2), places=5)
        self.assertAlmostEqual(entry["vectors"]["Tint"][1], 0.5 ** (1.0 / 2.2), places=5)
        self.assertAlmostEqual(entry["scalars"]["ReflPara"], 0.8, places=5)
        self.assertAlmostEqual(entry["scalars"]["ReflPerp"], 0.30, places=5)

    def test_reach_hologram_xforms_standin_filter_and_distinct_overlay(self):
        tex = lambda n: f"/Tex/{n}" if n else None
        cube = lambda faces: f"/Cube/{faces[0]}" if faces else None
        # `color_black` standin filtered out
        self.assertTrue(ce_material_spec._is_reach_standin_tex("shaders_default_bitmaps_bitmaps_color_black.png"))
        self.assertFalse(ce_material_spec._is_reach_standin_tex("shaders_default_bitmaps_bitmaps_dither_pattern.png"))

        # multilayer_additive with ov_tex == si_tex keeps M_CE_H3Holo with real xforms
        same_entry = {"name": "M_HoloSame", "scalars": {}, "vectors": {}, "textures": {}}
        rgh_same = {
            "kind": "hologram",
            "blend_mode": 1,
            "self_illum_mode": "multilayer_additive",
            "self_illum_map": "screen.png",
            "self_illum_xform": [2.0, 4.0, 0.25, 0.5],
            "overlay_map": "screen.png",
            "warp_map": "dither_pattern.png",
            "warp_xform": [8.0, 8.0, 0.0, 0.0],
        }
        ce_material_spec.reach_hologram(same_entry, {}, rgh_same, tex, cube)
        self.assertEqual(same_entry["parent"], ce_material_spec.master("M_CE_H3Holo"))
        self.assertEqual(same_entry["vectors"]["Xform"], [2.0, 4.0, 0.25, 0.5])
        self.assertEqual(same_entry["vectors"]["XformWarp"], [8.0, 8.0, 0.0, 0.0])

        # multilayer_additive with distinct ov_tex AND zero scroll routes to multi-stage retaining ov_tex + ov_det_tex
        dist_entry = {"name": "M_HoloDist", "scalars": {}, "vectors": {}, "textures": {}}
        rgh_dist = {
            "kind": "hologram",
            "blend_mode": 1,
            "self_illum_mode": "multilayer_additive",
            "self_illum_map": "tech_illum.png",
            "self_illum_xform": [1.0, 1.0, 0.0, 0.0],
            "overlay_map": "scanline.png",
            "overlay_xform": [1.0, 6.0, 0.0, 0.0],
            "overlay_detail_map": "noise.png",
            "overlay_detail_xform": [1.0, 3.0, 39.9, 1.9],
            "scanline_scroll": [0.0, 0.0],
        }
        ce_material_spec.reach_hologram(dist_entry, {}, rgh_dist, tex, cube)
        self.assertEqual(dist_entry["parent"], ce_material_spec.master("M_CE_TransparentAddTwoSided"))
        self.assertEqual(dist_entry["textures"]["Map0"], "/Tex/tech_illum.png")
        self.assertEqual(dist_entry["textures"]["Map1"], "/Tex/scanline.png")
        self.assertEqual(dist_entry["textures"]["Map2"], "/Tex/noise.png")
        self.assertEqual(dist_entry["vectors"]["Stage1Xform"], [1.0, 6.0, 0.0, 0.0])
        self.assertEqual(dist_entry["vectors"]["Stage2Xform"], [1.0, 3.0, 39.9, 1.9])

    def test_dual_vmf_binds_tangent_direction_and_guards_emissive(self):
        tex = lambda n, **kw: f"/Tex/{n}" if n else None
        cube = lambda faces: None
        s = {
            "shader_class": "shad",
            "base_map": "cliff_d.png",
            "detail": {},
            "fogged": True,
            "dual_vmf": True,
        }
        entry = {"name": "M_Cliff_lm1", "scalars": {}, "vectors": {}, "textures": {}}
        halo = {
            "material": "cliff",
            "lightmap_index": 1,
            "lightmap_texture": "h4_lightmap_0.png",
            "dual_vmf_direction_texture": "h4_lightmap_0_dir.png",
        }
        entry["textures"]["Lightmap"] = tex(halo["lightmap_texture"], lightmap=True)
        ce_material_spec.gen4_material_params(entry, s, None, halo, tex)
        self.assertEqual(entry["scalars"]["DualVMF"], 1.0)
        self.assertEqual(entry["textures"]["Lightmap"], "/Tex/h4_lightmap_0.png")
        self.assertEqual(entry["textures"]["H3Dominant"], "/Tex/h4_lightmap_0_dir.png")
        self.assertEqual(entry["scalars"]["HasH3Dominant"], 1.0)

        standin_entry = {"parent": ce_material_spec.master("M_CE_Environment"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.gen4_material_params(
            standin_entry,
            {"gen4_material": {"emissive_map": "shaders_default_bitmaps_bitmaps_default_diff.png", "emissive_intensity": 3.0}},
            None,
            {},
            tex,
        )
        self.assertNotIn("Gen4Emissive", standin_entry["textures"])
        self.assertNotIn("HasGen4Emissive", standin_entry["scalars"])
        self.assertEqual(standin_entry["scalars"]["Gen4EmissiveIntensity"], 0.0)

        self_illum_entry = {
            "parent": ce_material_spec.master("M_CE_Environment"),
            "scalars": {"HasSelfIllum": 1.0},
            "vectors": {},
            "textures": {},
        }
        ce_material_spec.gen4_material_params(
            self_illum_entry,
            {"gen4_material": {"emissive_map": "real_light_emissive.png", "emissive_intensity": 4.5}},
            None,
            {},
            tex,
        )
        self.assertNotIn("Gen4Emissive", self_illum_entry["textures"])
        self.assertEqual(self_illum_entry["scalars"]["Gen4EmissiveIntensity"], 0.0)

    def test_unlit_bump_is_a_custom_edition_maps_own(self):
        own = {"bump": {"map": "rock_bump.png", "map_owned": True}, "specular": {"brightness": 0.0}}
        self.assertTrue(ce_material_spec.unlit_bump(own))
        self.assertTrue(ce_material_spec.unlit_bump({**own, "shader_flags": 2}))
        shared = {"map": "rock_bump.png", "map_owned": False}
        for kept in ({"bump": shared}, {"bump": {"map": "rock_bump.png"}}, {"bump": {}}, {},
                     {"shader_flags": 1}, {"specular": {"brightness": 0.5}},
                     {"reflection": {"perp_brightness": 0.0, "para_brightness": 0.2}}):
            self.assertFalse(ce_material_spec.unlit_bump({**own, **kept} if kept else {}), kept)

    def test_wave_c_parameter_contracts_and_holo_overlay_and_joints_door_split(self):
        repo_root = pathlib.Path(__file__).resolve().parents[2]
        masters_src = (repo_root / "unreal" / "MJOLNIRMaterials" / "Scripts" / "build_ce_materials.py").read_text(encoding="utf-8")

        def _slice(start_marker, end_marker):
            i = masters_src.index(start_marker)
            j = masters_src.index(end_marker, i)
            return masters_src[i:j]

        env_slice = _slice("def build_environment(", "def device_offset(")
        masked_slice = _slice("if masked:", "elif land:")
        terrain_non_opt_slice = _slice("def opt_shared_tex(", "bake_obj =")
        trans_slice = _slice("def build_transparent(", "def build_water(")
        holo_slice = _slice("def build_h3_holo(", "def build_hidden(")
        plasma_slice = _slice("def build_h3_plasma(", "H3_HOLO_CODE =")
        tex = lambda n, **kw: f"/Tex/{n}" if n else None

        # 1. H2 specialized opaque & transparent + scroll routing + pre-populated Has* flip
        env_entry = {
            "parent": ce_material_spec.master("M_CE_Environment"),
            "scalars": {"HasPrimary": 0.0, "HasBump": 0.0, "HasSelfIllum": 0.0},
            "vectors": {},
            "textures": {},
        }
        ce_material_spec.h2_specialized_options(
            env_entry,
            {
                "h2_specialized": {
                    "option": "emblem_flag",
                    "base_map": "flag_b.png",
                    "bump_map": "flag_n.png",
                    "detail_map": "flag_d.png",
                    "self_illum": "flag_si.png",
                    "pixel_color0": [1.0, 0.2, 0.1, 1.0],
                    "pixel_color1": [0.1, 0.4, 1.0, 1.0],
                },
                "h2_scrolls": {"detail": {"u": [2.0, 1.0], "v": [1.0, 0.0]}},
            },
            tex,
            halo={},
        )
        self.assertEqual(env_entry["scalars"]["H2Specialized"], 1.0)
        self.assertEqual(env_entry["scalars"]["H2EmblemFlag"], 1.0)
        self.assertEqual(env_entry["scalars"]["HasPrimary"], 1.0)
        self.assertEqual(env_entry["scalars"]["HasBump"], 1.0)
        self.assertEqual(env_entry["scalars"]["HasSelfIllum"], 1.0)
        self.assertEqual(env_entry["textures"]["Primary"], "/Tex/flag_d.png")
        self.assertNotIn("H2MeterActiveCamo", env_entry["scalars"])
        self.assertIn("H3DetailScroll", env_entry["vectors"])
        for pname in (list(env_entry["scalars"]) + list(env_entry["vectors"]) + list(env_entry["textures"])):
            self.assertIn(f'"{pname}"', env_slice, f"dead env parameter: {pname}")

        # incident_share keeps HasBump off even when bump_map fills a missing slot
        share_entry = {
            "parent": ce_material_spec.master("M_CE_Environment"),
            "scalars": {"HasBump": 0.0},
            "vectors": {},
            "textures": {},
        }
        ce_material_spec.h2_specialized_options(
            share_entry,
            {"h2_specialized": {"option": "emblem_flag", "bump_map": "flag_n.png"}},
            tex,
            halo={"incident_share": True},
        )
        self.assertEqual(share_entry["scalars"]["HasBump"], 0.0)

        tr_entry = {"parent": ce_material_spec.master("M_CE_TransparentAlpha"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h2_specialized_options(
            tr_entry,
            {
                "h2_specialized": {
                    "option": "meter_active_camo",
                    "base_map": "camo_b.png",
                    "mask_map": "camo_m.png",
                    "pixel_color0": [0.2, 0.8, 1.0, 1.0],
                }
            },
            tex,
        )
        self.assertEqual(tr_entry["scalars"]["H2MeterActiveCamo"], 1.0)
        self.assertNotIn("H2EmblemFlag", tr_entry["scalars"])
        for pname in (list(tr_entry["scalars"]) + list(tr_entry["vectors"]) + list(tr_entry["textures"])):
            if pname in ("Map0", "Map1", "Map2", "Map3"):
                self.assertIn('f"Map{i}"', trans_slice, f"missing dynamic slot for {pname}")
            else:
                self.assertIn(f'"{pname}"', trans_slice, f"dead transparent parameter: {pname}")

        # 2. H3Holo overlay & detail_blend contract + zero H3Holo* leak on H3Plasma
        holo_entry = {"parent": ce_material_spec.master("M_CE_H3Holo"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_holo(
            holo_entry,
            {
                "map": {"file": "holo_base.png"},
                "detail_blend": True,
                "overlay": {"mode": "multiply_and_additive_detail", "file": "holo_ov.png", "xform": [2, 2, 0, 0], "scroll": [0.1, 0.0]},
            },
            tex,
        )
        self.assertEqual(holo_entry["scalars"]["H3HoloDetailBlend"], 1.0)
        self.assertEqual(holo_entry["scalars"]["HasH3HoloOverlay"], 1.0)
        self.assertEqual(holo_entry["scalars"]["H3HoloOverlayMode"], 2.0)
        self.assertEqual(holo_entry["textures"]["H3HoloOverlay"], "/Tex/holo_ov.png")
        for pname in (list(holo_entry["scalars"]) + list(holo_entry["vectors"]) + list(holo_entry["textures"])):
            self.assertIn(f'"{pname}"', holo_slice, f"dead holo parameter: {pname}")

        plasma_entry = {"parent": ce_material_spec.master("M_CE_H3Plasma"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_plasma(
            plasma_entry,
            {
                "noise_a": {"file": "na.png"},
                "detail_blend": True,
                "overlay": {"mode": "multiply", "file": "ov.png"},
            },
            tex,
        )
        for pname in (list(plasma_entry["scalars"]) + list(plasma_entry["vectors"]) + list(plasma_entry["textures"])):
            self.assertFalse(pname.startswith("H3Holo") or pname == "HasH3HoloOverlay", f"leaked H3Holo param on plasma: {pname}")
            self.assertIn(f'"{pname}"', plasma_slice, f"dead plasma parameter: {pname}")

        # 3. Cross-master isolation on h3_specialized_options
        rich_h3 = {
            "h3_lit_alpha_blend_hard_cut": {"cut_threshold": 0.4},
            "h3_change_color": {"colors": [[1, 0, 0], [0, 1, 0]], "mask_map": "cc_m.png"},
            "h3_chameleon": {"fresnel_power": 2.5, "color0": [1, 0, 0], "color1": [0, 0, 1]},
            "h3_organism": {"subsurface_coeff": 0.5, "subsurface_tint": [0.8, 0.2, 0.2]},
            "h3_lighting": {
                "pbr_maps": True,
                "roughness": 0.35,
                "material_texture": {"file": "mat.png"},
                "spec_tint_map": {"file": "spec.png"},
                "rim_fresnel": {"coefficient": 0.5, "power": 2.0, "albedo_blend": 0.3, "color": [1, 1, 1]},
            },
            "h3_holo_detail_blend": True,
            "h3_holo_overlay": {"mode": "multiply"},
        }
        tr_iso = {"parent": ce_material_spec.master("M_CE_TransparentAlphaTwoSided"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_specialized_options(tr_iso, rich_h3, tex)
        self.assertEqual(tr_iso["scalars"], {})
        self.assertEqual(tr_iso["vectors"], {})
        self.assertEqual(tr_iso["textures"], {})

        env_unmasked = {"parent": ce_material_spec.master("M_CE_Environment"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_specialized_options(env_unmasked, rich_h3, tex)
        self.assertNotIn("H3LitAlphaHardCut", env_unmasked["scalars"])
        self.assertNotIn("OpacityMaskClipValue", env_unmasked["scalars"])
        self.assertNotIn("H3HoloDetailBlend", env_unmasked["scalars"])
        for pname in (list(env_unmasked["scalars"]) + list(env_unmasked["vectors"]) + list(env_unmasked["textures"])):
            self.assertIn(f'"{pname}"', env_slice, f"dead env parameter: {pname}")

        env_masked = {"parent": ce_material_spec.master("M_CE_EnvironmentMasked"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_specialized_options(env_masked, rich_h3, tex)
        self.assertEqual(env_masked["scalars"]["H3LitAlphaHardCut"], 1.0)
        self.assertIn(f'"H3LitAlphaHardCut"', masked_slice)
        self.assertIn(f'"OpacityMaskClipValue"', masked_slice)

        env_terrain = {"parent": ce_material_spec.master("M_CE_EnvironmentTerrain"), "scalars": {}, "vectors": {}, "textures": {}}
        ce_material_spec.h3_specialized_options(env_terrain, rich_h3, tex)
        for absent in ("H3MaterialTex", "H3MaterialTexXform", "H3SpecTintMap", "H3SpecTintXform", "H3ChangeColorMask", "H3ChangeColorMaskXform"):
            self.assertNotIn(absent, env_terrain["textures"])
            self.assertNotIn(absent, env_terrain["vectors"])
            self.assertIn(f'"{absent}"', terrain_non_opt_slice)

        # 3. Reach/Gen4 dominant-weight JOINTS_0 door node extraction in merge_ce_scene
        import merge_ce_scene
        import numpy as np
        pos = np.array([[0, 0, 0], [1, 0, 0], [0, 1, 0]], dtype=np.float32)
        nrm = np.tile([0.0, 1.0, 0.0], (3, 1)).astype(np.float32)
        joints = np.array([[0, 0, 0, 1], [0, 0, 0, 2], [0, 0, 0, 5]], dtype=np.uint8)
        weights = np.array([[0, 0, 0, 255], [0, 0, 0, 255], [0, 0, 0, 255]], dtype=np.uint8)
        indices = np.array([0, 1, 2], dtype=np.uint16)
        buf = pos.tobytes() + nrm.tobytes() + joints.tobytes() + weights.tobytes() + indices.tobytes()
        o1 = pos.nbytes
        o2 = o1 + nrm.nbytes
        o3 = o2 + joints.nbytes
        o4 = o3 + weights.nbytes
        g = {
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "JOINTS_0": 2, "WEIGHTS_0": 3}, "indices": 4}]}],
            "materials": [{"name": "door_mat"}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": pos.nbytes},
                {"buffer": 0, "byteOffset": o1, "byteLength": nrm.nbytes},
                {"buffer": 0, "byteOffset": o2, "byteLength": joints.nbytes},
                {"buffer": 0, "byteOffset": o3, "byteLength": weights.nbytes},
                {"buffer": 0, "byteOffset": o4, "byteLength": indices.nbytes},
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5121, "count": 3, "type": "VEC4"},
                {"bufferView": 3, "componentType": 5121, "count": 3, "type": "VEC4"},
                {"bufferView": 4, "componentType": 5123, "count": 3, "type": "SCALAR"},
            ],
        }
        prims = merge_ce_scene.primitives(g, buf)
        self.assertEqual(prims[0]["joint"].tolist(), [1, 2, 5])

    def test_gen4_material_params_avoids_dead_keys_and_transparent_masters(self):
        entry_env = {"parent": "/Game/MJOLNIR/CE/M_CE_Environment", "scalars": {}, "vectors": {}, "textures": {}}
        s = {
            "shader_class": "senv",
            "gen4_material": {
                "albedo_map": "alb.png",
                "normal_map": "nrm.png",
                "control_map": "ctrl.png",
                "detail_map": "det.png",
                "emissive_map": "em.png",
                "emissive_intensity": 2.5,
                "metallic": 0.4,
                "roughness": 0.35,
            },
            "dual_vmf": True,
        }
        ce_material_spec.gen4_material_params(entry_env, s, None, {"dual_vmf_direction_texture": "dom.png"}, lambda p, **_: p)
        for dead in ("Gen4Albedo", "Gen4Normal", "Gen4Detail"):
            self.assertNotIn(dead, entry_env["textures"])
        self.assertEqual(entry_env["textures"]["Gen4Control"], "ctrl.png")
        self.assertEqual(entry_env["textures"]["Gen4Emissive"], "em.png")
        self.assertEqual(entry_env["textures"]["H3Dominant"], "dom.png")

        # Verify main() does NOT stamp Gen4/DualVMF parameters onto M_CE_Transparent*.
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "bsp"), exist_ok=True)
            os.makedirs(os.path.join(tmp, "textures"), exist_ok=True)
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump({"source": "halo2a_mcc"}, fh)
            with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as fh:
                json.dump({"trans_shader": {"shader": {
                    "shader_class": "schi",
                    "maps": [],
                    "blend": 2,
                    "two_sided": True,
                    "dual_vmf": True,
                    "gen4_material": {"albedo_map": "a.png", "roughness": 0.2, "emissive_intensity": 1.0},
                }}}, fh)
            with open(os.path.join(tmp, "bsp", "bsp_0.gltf"), "w", encoding="utf-8") as fh:
                json.dump({
                    "materials": [{"name": "glass_slot__lm0", "extras": {"halo": {"material": "trans_shader", "lightmap_index": 0}}}],
                    "meshes": [], "nodes": [], "accessors": [], "bufferViews": [],
                }, fh)
            out_spec = os.path.join(tmp, "spec.json")
            ce_material_spec.main_args_for_test = None
            old_argv = sys.argv
            try:
                sys.argv = ["ce_material_spec.py", tmp, "T", out_spec, os.path.join(tmp, "bsp", "bsp_0.gltf")]
                ce_material_spec.main()
            finally:
                sys.argv = old_argv
            spec = json.load(open(out_spec, encoding="utf-8"))
            mat_entry = spec["materials"][0]
            self.assertTrue(mat_entry["parent"].endswith("M_CE_Transparent") or "Transparent" in mat_entry["parent"])
            for k in ("Gen4Material", "DualVMF", "HasLightmapUVXform"):
                self.assertNotIn(k, mat_entry["scalars"])
            self.assertNotIn("Gen4Albedo", mat_entry["textures"])


if __name__ == "__main__":
    unittest.main()
