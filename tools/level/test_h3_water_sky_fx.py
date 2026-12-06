"""Tests for Halo 3 water (`M_CE_H3Water`), directional sky cubemap (`TC_h3_sky_env`),
tag-driven Fluid Flux coastline parameters, and alpha-blended/accelerated `prt3`
particles (`M_CE_H3ParticleAlpha`).

    python -m unittest discover -s tools/level -p "test_*.py"
"""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import build_terrain_meshes  # noqa: E402
import ce_material_spec  # noqa: E402
import gen_ce_level  # noqa: E402


class H3WaterMaterialSpecTest(unittest.TestCase):
    def _dummy_texture(self, name, **kwargs):
        return f"/Game/MJOLNIR/Maps/RVW/Textures/T_{os.path.splitext(name)[0]}.T_{os.path.splitext(name)[0]}" if name else None

    def _dummy_cube(self, faces):
        return "/Game/MJOLNIR/Maps/RVW/Textures/TC_fallback.TC_fallback" if faces else None

    def test_h3_water_routes_to_m_ce_h3water_with_tag_parameters(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        s = {
            "shader_class": "swat",
            "h3_water": {
                "ripple_map": "wave_slope__ripple.png",
                "watercolor_texture": "water_diff.png",
                "foam_texture": "water_foam.png",
                "foam_texture_detail": "water_foam.png",
                "water_diffuse": [0.0667, 0.1137, 0.1373],
                "water_murkiness": 3.0,
                "bankalpha_depth": 0.22,
                "watercolor_coefficient": 1.0,
                "fresnel_coefficient": 0.1,
                "reflection_coefficient": 0.85,
                "sunspot_cut": 0.01,
                "foam_height": 0.5,
                "foam_pow": 2.0,
                "slope_range": [0.5, 0.4],
                "detail_slope_steepness": 0.5,
                "wave_slope_scale": [2.0, 2.0],
                "foam_scale": [2.0, 1.0],
                "foam_detail_scale": [3.0, 1.5],
            },
        }
        ce_material_spec.water(
            entry, s, self._dummy_texture, self._dummy_cube, {},
            sky_env_cube="/Game/MJOLNIR/Maps/RVW/Textures/TC_h3_sky_env.TC_h3_sky_env",
            sky_sun=[0.6409, -0.2988, 0.7071],
            sky_tint=[0.22, 0.34, 0.64],
        )
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_H3Water"))
        self.assertEqual(entry["textures"]["ReflectionCube"], "/Game/MJOLNIR/Maps/RVW/Textures/TC_h3_sky_env.TC_h3_sky_env")
        self.assertEqual(entry["scalars"]["CubeFlipY"], 1.0)
        self.assertIn("RippleMap0", entry["textures"])
        self.assertIn("WatercolorTex", entry["textures"])
        self.assertIn("FoamTex", entry["textures"])
        self.assertEqual(entry["vectors"]["H3WaterFlags"], [1.0, 1.0, 1.0, 0.0])
        self.assertAlmostEqual(entry["vectors"]["SunDir"][0], 0.6409, places=4)
        self.assertAlmostEqual(entry["vectors"]["SunDir"][1], -0.2988, places=4)
        self.assertAlmostEqual(entry["vectors"]["WaterDiffuse"][2], 0.1373, places=4)

    def test_ce_and_sky_water_remain_on_legacy_masters(self):
        ce_entry = {"textures": {}, "scalars": {}, "vectors": {}}
        ce_material_spec.water(ce_entry, {"shader_class": "swat", "tag": {}}, self._dummy_texture, self._dummy_cube, {})
        self.assertEqual(ce_entry["parent"], ce_material_spec.master("M_CE_Water"))

        sky_entry = {"textures": {}, "scalars": {}, "vectors": {}}
        ce_material_spec.water(
            sky_entry,
            {"shader_class": "swat", "h3_water": {"water_murkiness": 2.0}},
            self._dummy_texture,
            self._dummy_cube,
            {"sky": True},
        )
        self.assertEqual(sky_entry["parent"], ce_material_spec.master("M_CE_WaterSky"))

    def test_build_terrain_meshes_recognises_h3_water_parent(self):
        self.assertIn(ce_material_spec.master("M_CE_Water"), build_terrain_meshes.WATER_PARENTS)
        self.assertIn(ce_material_spec.master("M_CE_H3Water"), build_terrain_meshes.WATER_PARENTS)


class H3ParticleAlphaSpecTest(unittest.TestCase):
    def _dummy_texture(self, name, **kwargs):
        return f"/Game/MJOLNIR/Maps/RVW/Textures/T_{os.path.splitext(name)[0]}.T_{os.path.splitext(name)[0]}" if name else None

    def test_alpha_blended_particle_uses_alpha_master_and_accel(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        s = {
            "base_map": "impact__pal016d.png",
            "particle": {
                "additive": False,
                "combine_alpha": True,
                "black_point": True,
                "alpha_peak": 0.35,
                "intensity": 1.0,
                "alpha_map": "impact__srgb.png",
                "ramp": "mist__ramp.png",
                "count": 50,
                "life": [2.5, 2.0],
                "speed": [0.0, 0.0],
                "accel_lo": [-4.0, 0.0, 0.0],
                "accel_hi": [-4.0, 0.0, 5.0],
                "size": [1.25, 1.875],
            },
        }
        ce_material_spec.h3_particle(entry, s, self._dummy_texture)
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_H3ParticleAlpha"))
        self.assertEqual(entry["scalars"]["CombineAlpha"], 1.0)
        self.assertEqual(entry["scalars"]["BlackPoint"], 1.0)
        self.assertAlmostEqual(entry["scalars"]["AlphaPeak"], 0.35, places=4)
        self.assertAlmostEqual(entry["scalars"]["Intensity"], 1.0, places=4)
        self.assertAlmostEqual(entry["vectors"]["AccelLo"][0], -4.0 * ce_material_spec.H3_WU_CM, places=2)
        self.assertAlmostEqual(entry["vectors"]["AccelHi"][2], 5.0 * ce_material_spec.H3_WU_CM, places=2)

    def test_additive_particle_defaults_accel_to_zero(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        s = {"base_map": "beam.png", "particle": {"additive": True, "count": 12}}
        ce_material_spec.h3_particle(entry, s, self._dummy_texture)
        self.assertEqual(entry["parent"], ce_material_spec.master("M_CE_H3Particle"))
        self.assertEqual(entry["vectors"]["AccelLo"], [0.0, 0.0, 0.0, 0.0])
        self.assertEqual(entry["vectors"]["AccelHi"], [0.0, 0.0, 0.0, 0.0])


class H3SkyEnvAndFluxCoastTest(unittest.TestCase):
    def test_flux_sea_derives_water_color_scattering_and_absorption_from_rmw(self):
        with tempfile.TemporaryDirectory() as staging:
            with open(os.path.join(staging, "materials.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "water_rough": {
                        "shader": {
                            "shader_class": "swat",
                            "h3_water": {
                                "water_diffuse": [0.0667, 0.1137, 0.1373],
                                "water_murkiness": 3.0,
                            },
                        }
                    }
                }, f)
            decor = [
                {"id": "riverworld_terrain", "mesh": "/Game/MJOLNIR/Maps/RVW/SM_RVW_Terrain"},
                {
                    "id": "riverworld_terrain_4",
                    "mesh": "/Game/MJOLNIR/Maps/RVW/SM_RVW_Sea",
                    "flux_sea": {"rect": [0.0, -50.0, 200.0, 50.0], "level": -1.13, "wave_height": 0.19},
                },
            ]
            flux = gen_ce_level.flux_sea(decor, staging)
            self.assertIsNotNone(flux)
            coast = flux["coast"]
            self.assertEqual(coast["water_color"], [0.0667, 0.1137, 0.1373])
            self.assertEqual(len(coast["scattering"]), 3)
            self.assertGreater(coast["scattering"][2], coast["scattering"][0])
            self.assertEqual(len(coast["absorption"]), 4)
            self.assertEqual(coast["absorption"][3], 3.0)

    def test_h3_skylight_uses_sky_env_cubemap_with_white_light_color(self):
        import struct
        import numpy as np
        import merge_ce_scene

        with tempfile.TemporaryDirectory() as staging:
            probes = np.zeros((2, 2, 5, 3), dtype="<f4")
            probes[:, :, 0, :] = [0.8, 0.9, 1.0]
            probes[:, :, 2, :] = [0.2, 0.25, 0.3]
            probe_path = os.path.join(staging, merge_ce_scene.H3_ATLAS_PROBES)
            with open(probe_path, "wb") as f:
                f.write(struct.pack("<II", 2, 2))
                f.write(probes.tobytes())
            placement = {
                "entries": [{
                    "kind": "sky",
                    "h3_sky_env": {
                        "faces": [f"h3_sky_env__face{i}.png" for i in range(6)],
                        "upper_mean": [0.27, 0.42, 0.78],
                        "upper_luma": 0.414,
                    },
                }]
            }
            sl_with_env = gen_ce_level.h3_skylight(staging, placement=placement, code="RVW")
            sl_fallback = gen_ce_level.h3_skylight(staging, placement=None, code="RVW")
            self.assertEqual(sl_with_env["cubemap"]["texture"], "/Game/MJOLNIR/Maps/RVW/Textures/TC_h3_sky_env.TC_h3_sky_env")
            self.assertEqual(sl_with_env["cubemap"]["color"], [1.0, 1.0, 1.0])
            self.assertAlmostEqual(
                sl_with_env["cubemap"]["intensity"],
                sl_fallback["cubemap"]["intensity"] / 0.414,
                delta=0.05,
            )
            self.assertEqual(sl_fallback["cubemap"]["texture"], gen_ce_level.H3_WHITE_CUBE)

    def test_level_loader_flux_coast_sets_tag_water_parameters(self):
        lua_path = os.path.join(
            os.path.dirname(os.path.abspath(__file__)),
            "..", "..", "mods", "MJOLNIRLevelLoader", "Scripts", "main.lua",
        )
        with open(lua_path, encoding="utf-8") as f:
            src = f.read()
        self.assertIn("SurfaceOverInstance", src)
        self.assertIn("SurfaceDistantInstance", src)
        self.assertIn('FName("WaterColor")', src)
        self.assertIn('FName("SurfaceScattering0")', src)
        self.assertIn('FName("SurfaceAbsorption0")', src)


class H3Batch2BinaryProofSpecTest(unittest.TestCase):
    def _dummy_texture(self, name, **kwargs):
        return f"/Game/MJOLNIR/Maps/RVW/Textures/T_{os.path.splitext(name)[0]}.T_{os.path.splitext(name)[0]}" if name else None

    def _dummy_cube(self, faces):
        return "/Game/MJOLNIR/Maps/RVW/Textures/TC_fallback.TC_fallback" if faces else None

    def test_h3_water_wires_extinct_distance_fresnel_exponent_and_scrolls(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        s = {
            "shader_class": "swat",
            "h3_water": {
                "ripple_map": "wave_slope__ripple.png",
                "refraction_extinct_distance": 120.0,
                "fresnel_exponent": 2.5,
            },
            "h3_scrolls": {
                "wave_slope_array": {"u": [4.0, 1.0, 0.0], "v": [10.0, -1.0, 0.0]},
                "foam_texture": {"u": [5.0, 1.0, 0.0], "v": None},
                "foam_texture_detail": {"u": None, "v": [2.0, 1.0, 0.0]},
            },
        }
        ce_material_spec.water(entry, s, self._dummy_texture, self._dummy_cube, {})
        self.assertAlmostEqual(entry["vectors"]["DepthParams"][3], 120.0, places=4)
        self.assertAlmostEqual(entry["vectors"]["FresnelParams"][3], 2.5, places=4)
        self.assertAlmostEqual(entry["vectors"]["WaveScroll"][0], 0.25, places=4)
        self.assertAlmostEqual(entry["vectors"]["WaveScroll"][1], -0.1, places=4)
        self.assertAlmostEqual(entry["vectors"]["FoamScroll"][0], 0.2, places=4)
        self.assertAlmostEqual(entry["vectors"]["FoamScroll"][1], 0.0, places=4)
        self.assertAlmostEqual(entry["vectors"]["FoamScroll"][2], 0.0, places=4)
        self.assertAlmostEqual(entry["vectors"]["FoamScroll"][3], 0.5, places=4)

    def test_h3_parallax_interpolated_and_opaque_scrolls(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        ce_material_spec.h3_parallax(
            entry,
            {"mode": "interpolated", "map": "height.png", "scale": 0.05, "xform": [2, 2, 0, 0]},
            self._dummy_texture,
        )
        self.assertEqual(entry["scalars"]["HasParallax"], 1.0)
        self.assertEqual(entry["scalars"]["ParallaxMode"], 1.0)
        self.assertAlmostEqual(entry["scalars"]["ParallaxScale"], 0.05, places=4)

        scrolls = {
            "detail_map": {"u": [2.0, 1.0, 0.0], "v": None},
            "detail_map2": {"u": None, "v": [4.0, -2.0, 0.0]},
            "bump_map": {"u": [5.0, 1.0, 0.0], "v": [5.0, 2.0, 0.0]},
            "self_illum_map": {"u": [1.0, 0.5, 0.0], "v": None},
        }
        ce_material_spec.h3_opaque_scrolls(entry, scrolls, shader_type=0)
        self.assertEqual(entry["vectors"]["H3DetailScroll"], [0.5, 0.0, 0.0, -0.5])
        self.assertEqual(entry["vectors"]["H3BumpScroll"], [0.2, 0.4, 0.5, 0.0])

        # detail_blend (shader_type=1): Primary=detail_map2 (.xy), Secondary=detail_map (.zw)
        blend_entry = {"textures": {}, "scalars": {}, "vectors": {}}
        ce_material_spec.h3_opaque_scrolls(blend_entry, scrolls, shader_type=1)
        self.assertEqual(blend_entry["vectors"]["H3DetailScroll"], [0.0, -0.5, 0.5, 0.0])

    def test_h3_plasma_sets_overlay_mode_for_multiply(self):
        entry = {"textures": {}, "scalars": {}, "vectors": {}}
        ce_material_spec.h3_plasma(
            entry,
            {
                "noise_a": {"file": "na.png"},
                "noise_b": {"file": "nb.png"},
                "mask": {"file": "m.png"},
                "overlay": {"mode": "multiply", "map": {"file": "ov.png"}, "colour": [0.5, 0.8, 1.0]},
            },
            self._dummy_texture,
        )
        self.assertEqual(entry["scalars"]["OverlayMode"], 1.0)

    def test_ue5_pbr_hints_prefer_exact_h3_roughness(self):
        entry = {"parent": ce_material_spec.master("M_CE_Environment"), "vectors": {}, "scalars": {}}
        ir_mat = {
            "pbr": {"roughness_estimate": 0.72, "metallic_estimate": 0.6, "specular_level": 0.5},
            "classic": {"h3_lighting": {"roughness": 0.18}},
        }
        applied = ce_material_spec.apply_ue5_pbr_hints(entry, ir_mat)
        self.assertTrue(applied)
        self.assertAlmostEqual(entry["vectors"]["Surface"][2], 0.18, places=3)
        self.assertAlmostEqual(entry["vectors"]["SurfaceMetal"][3], 0.18, places=3)


if __name__ == "__main__":
    unittest.main()
