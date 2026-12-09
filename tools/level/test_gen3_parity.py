#!/usr/bin/env python3
"""Regression tests for Halo 3, Halo: Reach, and Halo 4 parity in tag maps,
gen_ce_level.py, vfx_niagara_map.py, ce_objectives.py, and splice_parity.py."""

import json
import math
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import ce_objectives  # noqa: E402
import gen_ce_level  # noqa: E402
import splice_parity  # noqa: E402
import vfx_niagara_map  # noqa: E402


def _write_json(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        json.dump(data, fh, indent=2)
        fh.write("\n")


class Gen3ParityTests(unittest.TestCase):
    def test_tag_maps_exist_and_cover_core_reach_h4_assets(self):
        for rel, expected in (
            (gen_ce_level.H3_TAG_MAP, {
                ("vehicles", "objects/vehicles/covenant/storm_wraith/storm_wraith"): ["wraith"],
                ("markers", "AssaultBombSpawn"): "assault_bomb",
            }),
            (gen_ce_level.REACH_TAG_MAP, {
                ("vehicles", "objects/vehicles/falcon/falcon"): ["banshee"],
                ("weapons", "objects/weapons/rifle/dmr/dmr"): ["battle_rifle", "assault_rifle"],
                ("equipment", "objects/weapons/grenade/plasma_grenade/plasma_grenade"): ["plasma_grenade"],
                ("markers", "HillFlag"): "hill",
            }),
            (gen_ce_level.H4_TAG_MAP, {
                ("vehicles", "objects/vehicles/human/storm_mantis/storm_mantis"): ["scorpion"],
                ("weapons", "objects/weapons/rifle/storm_light_rifle/storm_light_rifle"): ["battle_rifle", "assault_rifle"],
                ("equipment", "objects/equipment/storm_overshield/storm_overshield"): ["overshield"],
                ("markers", "CtfFlag"): "ctf_flag",
            }),
        ):
            self.assertTrue(os.path.isfile(rel), rel)
            with open(rel, encoding="utf-8") as fh:
                doc = json.load(fh)
            for (sec, key), want in expected.items():
                self.assertEqual(doc[sec][key], want)

    def test_soft_ceilings_triangles_preserve_plane_equation(self):
        def to_ue(p):
            return [round(p[0] * 304.8, 1), round(-p[1] * 304.8, 1), round(p[2] * 304.8, 1)]

        placement = {
            "soft_ceilings": [{
                "name": "slip_ramp",
                "kind": "slip_surface",
                "planes": [[0.0, 0.70710678, 0.70710678, 0.70710678]],
                "triangles": [[
                    1.0, 0.0, 1.0,
                    0.0, 1.0, 0.0,
                    2.0, 1.0, 0.0,
                    0.0, 0.70710678, 0.70710678, 0.70710678,
                ]],
            }]
        }
        ceils = gen_ce_level.staged_soft_ceilings(placement, to_ue)
        self.assertEqual(len(ceils), 1)
        self.assertEqual(ceils[0]["kind"], "slip_surface")
        tri = ceils[0]["triangles"][0]
        self.assertEqual(len(tri), 13)
        # Normal Y is flipped under to_ue; point on plane v0=(1,0,1) satisfies n_ue . v0_ue - d_ue ~= 0
        self.assertLess(tri[10], -0.7)
        sd_v0 = tri[9] * tri[0] + tri[10] * tri[1] + tri[11] * tri[2] - tri[12]
        self.assertAlmostEqual(sd_v0, 0.0, delta=0.2)

    def test_snde_gain_uses_db_scale_for_h3_reach_h4(self):
        with tempfile.TemporaryDirectory() as tmp:
            for src in ("halo3_mcc", "haloreach_mcc", "halo4_mcc"):
                _write_json(os.path.join(tmp, "sounds_out", "sounds.json"), {
                    "source": src,
                    "background_zones": [{
                        "cluster": 0,
                        "bsp_index": 0,
                        "sound_environment": "arena",
                        "min": [-5.0, -5.0, -5.0],
                        "max": [5.0, 5.0, 5.0],
                    }],
                    "sound_environments": {
                        "arena": {
                            "room_intensity": 0.0,
                            "room_intensity_hf": -6.0,
                            "reflections_intensity": -12.0,
                            "reverb_intensity": 0.0,
                        }
                    },
                })
                cg = gen_ce_level.staged_cluster_graph(tmp, {}, lambda p: [p[0] * 304.8, -p[1] * 304.8, p[2] * 304.8])
                envs = cg["sound_environments"]
                self.assertEqual(len(envs), 1, src)
                self.assertAlmostEqual(envs[0]["gain"], 1.0, places=3, msg=src)
                self.assertAlmostEqual(envs[0]["gain_hf"], 0.5012, places=3, msg=src)

    def test_scenario_scripts_and_cinematics_delta_preservation(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_json(os.path.join(tmp, "scripts.json"), {
                "engine": "haloreach_mcc",
                "scripts": [
                    {
                        "name": "startup_seq",
                        "script_type": "startup",
                        "body_hsc": "(begin (switch_zone_set zs_upper) (device_set_position_immediate door_1 1.0) (ai_place sq_cov))",
                    },
                    {
                        "name": "trig_seq",
                        "script_type": "continuous",
                        "body_hsc": "(if (volume_test_players tv_pit) (object_create hog_1))",
                    },
                ],
            })
            _write_json(os.path.join(tmp, "cinematics.json"), {
                "camera_points": [{"name": "intro_cam", "position": [10.0, 2.0, 3.0], "fov_deg": 78.0}],
                "flags": [{"name": "flag_a", "position": [1.0, -2.0, 0.5]}],
            })
            sc = gen_ce_level.staged_scenario_scripts(tmp)
            actions = [a["action"] for a in sc["startup"]]
            self.assertEqual(actions, ["switch_zone_set", "device_set_position_immediate", "ai_place"])
            self.assertEqual(sc["on_volume_enter"][0]["volume"], "tv_pit")

            cin = gen_ce_level.staged_cinematics(
                tmp,
                delta=[5.0, -1.0, 2.0],
                to_ue=lambda p: [round((p[0] + 5.0) * 304.8, 1), round(-(p[1] - 1.0) * 304.8, 1), round((p[2] + 2.0) * 304.8, 1)],
            )
            self.assertEqual(cin["camera_points"][0]["position"], [15.0, 1.0, 5.0])
            self.assertEqual(cin["camera_points"][0]["position_cm"], [4572.0, -304.8, 1524.0])
            self.assertEqual(cin["flags"][0]["position"], [6.0, -3.0, 2.5])

    def test_spawn_seconds_and_vfx_priority_and_splice_parity_gen3(self):
        self.assertEqual(gen_ce_level.spawn_seconds({"spawn_time": None, "mp_filter": {"spawn_time": 120}}), 120)
        self.assertEqual(gen_ce_level.spawn_time({"mp_filter": {"spawn_time": -1}}, 0), "0")

        descs = [
            {"id": f"steam_{i}", "source_name": "effects/ambient/dust_mote", "world_pos_wu": [float(i + 1), 0.0, 0.0]}
            for i in range(60)
        ] + [
            {"id": "mc_beam", "source_name": "fx/mancannon_lift", "world_pos_wu": [99.0, 0.0, 0.0]},
        ]
        manifest = vfx_niagara_map.build_niagara_manifest(descs)
        self.assertEqual(manifest["emitter_count"], vfx_niagara_map.MAX_EMITTERS_PER_MAP)
        self.assertEqual(manifest["emitters"][0]["id"], "mc_beam")
        self.assertEqual(manifest["emitters"][0]["template"], "NS_CE_TeleporterBeam")

        with tempfile.TemporaryDirectory() as tmp:
            h3_dir = os.path.join(tmp, "h3")
            reach_dir = os.path.join(tmp, "reach")
            h4_dir = os.path.join(tmp, "h4")
            for d, fname in ((h3_dir, "guardian.map"), (reach_dir, "20_sword_slayer.map"), (h4_dir, "ca_basin.map")):
                os.makedirs(d, exist_ok=True)
                open(os.path.join(d, fname), "wb").close()
            self.assertTrue(
                splice_parity.resolve_mcc_map_path("GRD", {"game": "halo3"}, None, None, h3_dir=h3_dir).endswith("guardian.map")
            )
            self.assertIsNone(
                splice_parity.resolve_mcc_map_path("ICE", {"name": "icefields"}, None, None, h3_dir=h3_dir)
            )
            self.assertIsNone(
                splice_parity.resolve_mcc_map_path("ICE", {"game": "halo3_mcc"}, h3_dir, h3_dir, h3_dir=None)
            )
            self.assertIsNone(
                splice_parity.resolve_mcc_map_path("FND", {"game": "halo3_mcc"}, h3_dir, h3_dir, h3_dir=None)
            )
            self.assertTrue(
                splice_parity.resolve_mcc_map_path("SWD", {"game": "haloreach"}, None, None, reach_dir=reach_dir).endswith("20_sword_slayer.map")
            )
            self.assertTrue(
                splice_parity.resolve_mcc_map_path("BSN", {"game": "halo4"}, None, None, h4_dir=h4_dir).endswith("ca_basin.map")
            )
            open(os.path.join(h4_dir, "z11_valhalla.map"), "wb").close()
            self.assertTrue(
                splice_parity.resolve_mcc_map_path("V4H", {"game": "halo4"}, None, None, h4_dir=h4_dir).endswith("z11_valhalla.map")
            )
            h2a_dir = os.path.join(tmp, "h2a")
            os.makedirs(h2a_dir, exist_ok=True)
            open(os.path.join(h2a_dir, "ca_lockout.map"), "wb").close()
            self.assertTrue(
                splice_parity.resolve_mcc_map_path("L2A", {"game": "halo2a"}, None, None, h2a_dir=h2a_dir).endswith("ca_lockout.map")
            )

            stage = os.path.join(tmp, "stage")
            _write_json(os.path.join(stage, "manifest.json"), {"source": "haloreach_mcc"})
            _write_json(os.path.join(stage, "placement.json"), {
                "player_starts": [{"pos": [1.0, 2.0, 3.0], "facing": 0.0, "team": 0}],
                "entries": [],
                "soft_ceilings": [{
                    "name": "slip",
                    "kind": "slip_surface",
                    "triangles": [[0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0]],
                }],
                "lifts": [{
                    "asset": "mancannon",
                    "pos": [0.0, 0.0, 0.0],
                    "rot": [0.0, 0.0, 0.0],
                    "phantoms": [{
                        "origin": [0.0, 0.0, 0.0],
                        "forward": [1.0, 0.0, 0.0],
                        "direction": [10.0, 5.0],
                        "axis": [0.0, 0.0],
                        "center": [0.0, 0.0],
                        "negates_gravity": True,
                        "shape": {
                            "bounds": [[0.0, 0.0, 0.0], 2.0],
                            "pill": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                            "radius": 1.0,
                        },
                    }],
                }],
            })
            _write_json(os.path.join(stage, "scripts.json"), {
                "engine": "haloreach_mcc",
                "scripts": [{"name": "init", "script_type": "startup", "body_hsc": "(switch_zone_set zs_1)"}],
            })
            level = {
                "game": "haloreach",
                "canvas": {"origin": [0.0, 0.0, 0.0]},
                "blam": {"player_starts": [{"pos": [304.8, -609.6, 914.4], "yaw": 0.0}], "objects": []},
            }
            res = splice_parity.splice_parity(level, stage)
            self.assertEqual(res["spliced"]["lifts"], 1)
            self.assertIn("triangles", level["soft_ceilings"][0])
            self.assertEqual(level["scenario_scripts"]["startup"][0]["action"], "switch_zone_set")
            self.assertEqual(ce_objectives.hill_flags_for("haloreach"), None)
            self.assertEqual(ce_objectives.hill_flags_for("halo3_mcc"), None)
            wx = gen_ce_level.sky_and_weather(
                {"entries": [], "weather": [{"name": "snow_fallling", "palette": [{"index": 0, "tag_path": "snow_fallling"}], "systems": [{"system": "snow_fallling"}]}]},
                tmp,
                None,
            )
            self.assertIn("weather", wx)


if __name__ == "__main__":
    unittest.main()
