#!/usr/bin/env python3
"""Unit tests for Wave 1 cluster graph, portals, weather polyhedra planes, H2 weather, and snde DSP math."""
import json
import math
import os
import sys
import tempfile
import unittest

TOOLS_LEVEL = os.path.dirname(os.path.abspath(__file__))
if TOOLS_LEVEL not in sys.path:
    sys.path.insert(0, TOOLS_LEVEL)

import gen_ce_level


class ClusterWeatherReverbTests(unittest.TestCase):
    def test_shared_sky_model_keeps_the_alternate_atmosphere_local_to_its_clusters(self):
        secondary = {
            "index": 1,
            "outdoor_ambient": {"color": [0.14902, 0.14902, 0.2], "power": 0.2},
            "outdoor_fog": {"color": [0.082, 0.145, 0.169], "max_density": 0.2,
                            "start_distance": 0.0, "opaque_distance": 200.0},
        }
        with tempfile.TemporaryDirectory() as tmp:
            os.mkdir(os.path.join(tmp, "bsp"))
            for bsp, count in [(0, 25), (1, 3)]:
                nodes = [{"index": i, "bounds_min": [0, 0, 0], "bounds_max": [1, 1, 1]} for i in range(count)]
                if not bsp:
                    for i in [1, 2, 10, 14, 15, 18]:
                        nodes[i]["sky_override"] = secondary
                with open(os.path.join(tmp, "bsp", f"clusters_{bsp}.json"), "w", encoding="utf-8") as f:
                    json.dump({"clusters": nodes}, f)

            for source in ("halo_ce", "halo3_mcc", "halo2_mcc"):
                with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as f:
                    json.dump({"source": source}, f)
                graph = gen_ce_level.staged_cluster_graph(tmp, {}, lambda p: p)
                picked = [(c["bsp_index"], c["index"]) for c in graph["clusters"] if "sky" in c]
                if source != "halo2_mcc":
                    self.assertNotIn("skies", graph)
                    self.assertFalse(picked)
                    continue
                self.assertEqual(picked, [(0, i) for i in [1, 2, 10, 14, 15, 18]])
                self.assertEqual(list(graph["skies"]), ["1"])
                sky = graph["skies"]["1"]
                self.assertEqual(sky["fog"], {"color": [0.082, 0.145, 0.169], "density": 0.2,
                                              "start_cm": 0.0, "opaque_cm": 60960.0})
                self.assertEqual(sky["skylight"]["color"], [0.7451, 0.7451, 1.0])
                self.assertAlmostEqual(sky["skylight"]["scale"], 0.181, delta=0.002)

    def test_bad_cluster_sky_fields_never_reach_the_renderer(self):
        make = gen_ce_level.cluster_sky_override
        fog = {"color": [0.0, 0.1, 0.1], "max_density": 0.3, "start_distance": 1.5, "opaque_distance": 20.0}
        for index in [True, 0, None, -1, "1", 0x8000]:
            self.assertIsNone(make({"index": index, "outdoor_fog": fog}))
        for change in [{"color": [0, 1]}, {"color": [1, -1, 1]}, {"max_density": 1.5},
                       {"opaque_distance": 1.5}, {"start_distance": math.nan},
                       {"opaque_distance": 1e308}, {"color": [0, 1, 10**500]}]:
            self.assertIsNone(make({"index": 1, "outdoor_fog": {**fog, **change}}))
        for bad in [None, [], {"color": [0, 0, 0], "power": 1.0}, {"color": [1, 1, 1], "power": math.inf}]:
            override = make({"index": 2, "outdoor_ambient": bad, "outdoor_fog": fog})
            self.assertNotIn("skylight", override)
            self.assertAlmostEqual(override["fog"]["start_cm"], 457.2)

    def test_blam_plane_to_ue_preserves_tilted_half_space_under_offset_and_y_flip(self):
        # Canvas delta shift + Blam Y flip.
        delta = (2.0, -3.5, 1.25)

        def to_ue(v):
            return [
                round((v[0] - delta[0]) * 304.8, 2),
                round(-(v[1] - delta[1]) * 304.8, 2),
                round((v[2] - delta[2]) * 304.8, 2),
            ]

        # Blam polyhedron plane: dot(n, p) - d <= 0 where n = normalize(3, -4, 0), d = 5.0
        nx, ny, nz = 0.6, -0.8, 0.0
        d = 5.0
        plane_ue = gen_ce_level._blam_plane_to_ue([nx, ny, nz, d], to_ue, "dot_minus_d_le_0")
        self.assertIsNotNone(plane_ue)

        # p_in: 0.6*4 - 0.8*(-1) = 3.2 <= 5.0 -> inside (dot(n_ue, p_ue) + d_ue <= 0)
        p_in = to_ue([4.0, -1.0, 0.0])
        val_in = sum(plane_ue[k] * p_in[k] for k in range(3)) + plane_ue[3]
        self.assertLessEqual(val_in, 0.0)
        self.assertAlmostEqual(val_in, (3.2 - 5.0) * 304.8, delta=2.0)

        # p_out: 0.6*10 - 0.8*(-1) = 6.8 > 5.0 -> outside (> 0)
        p_out = to_ue([10.0, -1.0, 0.0])
        val_out = sum(plane_ue[k] * p_out[k] for k in range(3)) + plane_ue[3]
        self.assertGreater(val_out, 0.0)
        self.assertAlmostEqual(val_out, (6.8 - 5.0) * 304.8, delta=2.0)

    def test_staged_cluster_graph_h2_db_snde_multi_bsp_portals_and_polyhedra(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = r"scenarios\multi\lockout\lockout"
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({"source": "halo2_mcc"}, f)
            os.makedirs(os.path.join(tmp, "bsp"), exist_ok=True)
            os.makedirs(os.path.join(tmp, "sounds_out"), exist_ok=True)
            for bsp_i in (0, 1):
                with open(os.path.join(tmp, "bsp", f"clusters_{bsp_i}.json"), "w", encoding="utf-8") as f:
                    json.dump({
                        "bsp_index": bsp_i,
                        "clusters": [{
                            "index": 0,
                            "bsp_index": bsp_i,
                            "bounds_min": [-2.0, -2.0, 0.0],
                            "bounds_max": [2.0, 2.0, 3.0],
                            "portals": [0],
                            "sound_environment": "sound\\dsp_effects\\reverbs\\cpaul_alley",
                            "weather": path if bsp_i == 0 else None,
                        }],
                        "portals": [{
                            "index": 0,
                            "bsp_index": bsp_i,
                            "cluster_a": 0,
                            "cluster_b": 1,
                            "flags": 1,
                            "centroid": [1.0, 0.0, 1.5],
                            "bounds_min": [0.9, -0.5, 0.0],
                            "bounds_max": [1.1, 0.5, 3.0],
                        }],
                    }, f)
            with open(os.path.join(tmp, "fog.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "planes": [],
                    "weather": {
                        "plane_convention": "dot_minus_d_le_0",
                        "systems": [{"system": path, "clusters": 5, "particles": [{"type": 1, "opacity": [0.05, 0.06]}]}],
                        "polyhedra": [{
                            "name": "box_mask",
                            "centre": [0.0, 0.0, 1.0],
                            "radius": 2.0,
                            "planes": [[1.0, 0.0, 0.0, 1.0]],
                        }],
                    },
                }, f)
            with open(os.path.join(tmp, "sounds_out", "sounds.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "source": "halo2_mcc",
                    "background_zones": [],
                    "sound_environments": {
                        "sound\\dsp_effects\\reverbs\\cpaul_alley": {
                            "priority": 20,
                            "room_intensity": -13.0,
                            "room_intensity_hf": -1.0,
                            "decay_time": 1.301,
                            "decay_hf_ratio": 1.37,
                            "reflections_intensity": -57.0,
                            "reflections_delay": 0.007,
                            "reverb_intensity": 2.0,
                            "reverb_delay": 0.011,
                            "diffusion": 1.0,
                            "density": 1.0,
                            "hf_reference": 5000.0,
                        }
                    },
                }, f)

            to_ue = lambda v: [round(v[0] * 304.8, 2), round(-v[1] * 304.8, 2), round(v[2] * 304.8, 2)]
            cg = gen_ce_level.staged_cluster_graph(tmp, {}, to_ue)
            self.assertEqual(len(cg["clusters"]), 2)
            self.assertEqual([c["bsp_index"] for c in cg["clusters"]], [0, 1])
            self.assertEqual(cg["clusters"][0]["weather"], path)
            self.assertNotIn("weather", cg["clusters"][1])
            self.assertEqual(len(cg["portals"]), 2)
            self.assertEqual(len(cg["weather_polyhedra"]), 1)
            se = cg["sound_environments"][0]
            self.assertAlmostEqual(se["gain"], 10 ** (-13.0 / 20.0), places=3)
            self.assertAlmostEqual(se["late_gain"], 10 ** (2.0 / 20.0), places=3)
            self.assertEqual(se["diffusion_norm"], 1.0)

            env_wx = gen_ce_level.sky_and_weather({"entries": []}, tmp, None)
            self.assertIn("weather", env_wx)
            self.assertEqual(env_wx["weather"]["source"], path)
            self.assertIn("NS_PNW_AmbientFallingSnow_System", env_wx["weather"]["system"])

    def test_h2_weather_uses_particle_type_and_opacity_even_without_fog_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({"source": "halo2_mcc"}, f)
            system = {"system": "misleading_snow_name", "clusters": 12}
            placement = {"entries": [], "weather": [{"systems": [system]}]}
            for bounds, expected in (([0.07, 0.09], 3.5355), ([0.01, 0.03], 7.0711),
                                     ([0, 0.001], 8.0), ([1, 1], 1.0)):
                system["particles"] = [{"type": 2, "opacity": bounds}]
                rain = gen_ce_level.sky_and_weather(placement, tmp)["weather"]
                self.assertIn("NS_PNW_Rain_Simple", rain["system"])
                self.assertAlmostEqual(rain["scale"], expected)
            for bounds in ([], [0, 0], [0.9, 0.2], [0, 1.5], [False, True], 1):
                system["particles"] = [{"type": 2, "opacity": bounds}]
                self.assertNotIn("weather", gen_ce_level.sky_and_weather(placement, tmp))
            for particles in ([], [{"type": 3}], [{"type": 2, "opacity": [None, 1]}]):
                system["particles"] = particles
                self.assertNotIn("weather", gen_ce_level.sky_and_weather(placement, tmp))
            system.update(clusters=0, particles=[{"type": 1}])
            self.assertNotIn("weather", gen_ce_level.sky_and_weather(placement, tmp))

    def test_legacy_ce_snow_needs_no_particle_type(self):
        with tempfile.TemporaryDirectory() as tmp:
            placement = {"entries": [], "weather": [{"palette": [{"name": "snow_fallling"}]}]}
            env = gen_ce_level.sky_and_weather(placement, tmp)
            self.assertEqual(env["weather"]["system"], gen_ce_level.WEATHER_SYSTEMS["snow"]["system"])

    def test_h1_linear_snde_gains_preserved(self):
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, "bsp"), exist_ok=True)
            os.makedirs(os.path.join(tmp, "sounds_out"), exist_ok=True)
            with open(os.path.join(tmp, "bsp", "clusters_0.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "bsp_index": 0,
                    "clusters": [{
                        "index": 0,
                        "bounds_min": [-1.0, -1.0, -1.0],
                        "bounds_max": [1.0, 1.0, 1.0],
                        "sound_environment": "sound\\sound environments\\quarry",
                    }],
                }, f)
            with open(os.path.join(tmp, "sounds_out", "sounds.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "source": "halo1_mcc",
                    "sound_environments": {
                        "sound\\sound environments\\quarry": {
                            "room_intensity": 0.316,
                            "room_intensity_hf": 0.316,
                            "reflections_intensity": 0.0,
                            "reverb_intensity": 0.1777,
                            "decay_time": 1.49,
                            "decay_hf_ratio": 0.83,
                            "density": 1.0,
                            "diffusion": 1.0,
                            "hf_reference": 5000.0,
                        }
                    },
                }, f)
            cg = gen_ce_level.staged_cluster_graph(tmp, {}, lambda v: [v[0] * 304.8, -v[1] * 304.8, v[2] * 304.8])
            se = cg["sound_environments"][0]
            self.assertAlmostEqual(se["gain"], 0.316, places=3)
            self.assertAlmostEqual(se["late_gain"], 0.1777, places=3)


if __name__ == "__main__":
    unittest.main()
