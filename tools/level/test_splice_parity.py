"""Hermetic unit tests for tools/level/splice_parity.py."""
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import splice_parity  # noqa: E402


def _make_remastered_level():
    return {
        "name": "zanzibar",
        "game": "halo2",
        "canvas": {"scenario": "B40", "origin": [0, 0, 0]},
        "landscape": {"material": "/Game/MJOLNIR/Landscape/ZAN/M_ZAN.M_ZAN", "pbr": {"foot_mpc": True}},
        "foliage": {"baked": True, "centre": [100.0, 200.0], "groups": [{"name": "grass"}]},
        "flux": {"coast": {"res": 256, "cell": 100.0, "water": 0.0}},
        "environment": {"sun": {"intensity": 6.0}, "fog": {"density": 0.01}},
        "lights": [{"pos": [10.0, 20.0, 30.0], "intensity": 400.0}],
        "dress": [{"actor_class": "BP_Coil", "mesh": "/Game/MJOLNIR/Coil.Coil"}],
        "decor": [
            {
                "id": "zan_terrain",
                "mesh": "/Game/MJOLNIR/Maps/ZAN/SM_ZAN_Terrain.SM_ZAN_Terrain",
                "pos": [123.0, -456.0, 78.0],
                "materials": [{"parent": "/Game/MJOLNIR/CE/M_CE_Env.M_CE_Env"}],
            },
            {
                "id": "flare_0",
                "mesh": "/Game/MJOLNIR/CE/SM_Flare.SM_Flare",
                "pulse": {"param": "Brightness", "function": 2, "period": 1.5},
                "materials": [{"parent": "/Game/MJOLNIR/CE/M_CE_Flare.M_CE_Flare"}],
            },
        ],
        "blam": {
            "world_bounds": [{"bsp": 0, "min": [-15.0, -25.0, -5.0], "max": [15.0, 25.0, 25.0]}],
            "player_starts": [{"pos": [304.8, -609.6, 304.8], "yaw": 0.0}],
        },
    }


def _write_synthetic_staging(root, *, offset_wu=(0.0, 0.0, 0.0)):
    dx, dy, dz = offset_wu
    os.makedirs(os.path.join(root, "bsp"), exist_ok=True)
    placement = {
        "rotation_convention": "h2",
        "player_starts": [{"pos": [1.0 - dx, 2.0 - dy, 0.0], "facing": 0.0}],
        "device_groups": [{"name": "zan_gate", "initial_value": 0.0, "flags": 1}],
        "trigger_volumes": [
            {
                "index": 0,
                "name": "kill_water",
                "position": [0.0, 0.0, -2.0],
                "forward": [1.0, 0.0, 0.0],
                "up": [0.0, 0.0, 1.0],
                "extents": [10.0, 10.0, 2.0],
                "is_kill": True,
                "is_safe": False,
            },
            {
                "index": 1,
                "name": "bsp_switch_vol",
                "position": [5.0, 0.0, 1.0],
                "forward": [1.0, 0.0, 0.0],
                "up": [0.0, 0.0, 1.0],
                "extents": [2.0, 2.0, 2.0],
                "is_kill": False,
                "is_safe": False,
            },
        ],
        "soft_ceilings": [
            {
                "name": "soft_ceil_0",
                "kind": "soft_ceiling",
                "planes": [[0.0, 0.0, 1.0, 20.0]],
            }
        ],
        "vfx_descriptors": [
            {
                "id": "steam_0",
                "source_name": "effects\\objects\\weapons\\melee\\energy_blade\\blade_on",
                "tag_class": "effe",
                "pos": [2.0, 3.0, 1.0],
                "sprite_texture": "effects\\bitmaps\\energy\\glow_blade",
            }
        ],
        "starting_profiles": [
            {
                "name": "default_prof",
                "primary_weapon": "objects\\weapons\\rifle\\battle_rifle\\battle_rifle",
                "secondary_weapon": "objects\\weapons\\pistol\\magnum\\magnum",
                "frag_grenades": 2,
                "plasma_grenades": 1,
            }
        ],
    }
    clusters = {
        "bsp_index": 0,
        "clusters": [
            {"index": 0, "bsp_index": 0, "portals": [0], "bounds_min": [-10.0, -10.0, 0.0], "bounds_max": [10.0, 10.0, 10.0]},
        ],
        "portals": [
            {"index": 0, "bsp_index": 0, "cluster_a": 0, "cluster_b": 1, "flags": 0},
        ],
    }
    zone_sets = {
        "initial_zone_set": 0,
        "zone_sets": [{"index": 0, "name": "default", "bsp_mask": 1}],
        "bsps": [{"index": 0, "name": "main", "world_bounds": {"min": [-10.0 - dx, -20.0 - dy, 0.0 - dz], "max": [10.0 - dx, 20.0 - dy, 20.0 - dz]}}],
        "seams": [],
    }
    scripts = {
        "engine": "halo2_mcc",
        "scripts": [
            {"name": "open_gate", "script_type": "dormant", "body_hsc": "(if (volume_test_objects bsp_switch_vol (players)) (device_set_position zan_gate 1))"},
        ],
    }
    ai_squads = {
        "engine": "halo2_mcc",
        "squads": [{"name": "sq_0", "team": "covenant", "spawn_points": [[1.0, 2.0, 0.0]]}],
    }
    cinematics = {
        "camera_points": [{"name": "cam_0", "pos": [0.0, 0.0, 2.0]}],
        "flags": [],
    }
    for rel, obj in (
        ("placement.json", placement),
        (os.path.join("bsp", "clusters_0.json"), clusters),
        ("zone_sets.json", zone_sets),
        ("scripts.json", scripts),
        ("ai_squads.json", ai_squads),
        ("cinematics.json", cinematics),
    ):
        with open(os.path.join(root, rel), "w", encoding="utf-8", newline="\n") as fh:
            json.dump(obj, fh)


class SpliceParityTests(unittest.TestCase):
    def test_h2_flight_limits_follow_the_map_transform(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_synthetic_staging(tmp, offset_wu=(2.0, -4.0, 5.0))
            limits = {"units": "halo_wu", "floor": -5, "ceiling": 11, "radius": 40, "center": [1, 2, 3]}
            manifest = {"source": "halo2_mcc", "bsps": [{"index": 0, "flight_limits": limits}]}
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as fh:
                json.dump(manifest, fh)
            level = _make_remastered_level()
            result = splice_parity.splice_parity(level, tmp)
            self.assertEqual(result["spliced"]["flight_limits"], 1)
            self.assertEqual(level["flight_limits"], {
                "floor": 0, "ceiling": 4876.8, "radius": 12192, "center": [914.4, 609.6, 2438.4],
            })
            self.assertNotIn("kill_floor", level)
            level = _make_remastered_level()
            level["game"] = "halo2a"
            splice_parity.splice_parity(level, tmp)
            self.assertNotIn("flight_limits", level)

    def test_h2_flight_limits_require_one_bsp_and_known_units(self):
        convert = splice_parity.gen_ce_level.h2_flight_limits
        bounds = {"units": "halo_wu", "floor": 0, "ceiling": 15, "radius": 4, "center": [0, 0, float("nan")]}
        stage = {"source": "halo2_mcc", "bsps": [{"flight_limits": bounds}]}
        self.assertEqual(convert(stage, lambda p: [0, 0, p[2] * 304.8]), {"ceiling": 4572})
        self.assertIsNone(convert(dict(stage, source="halo3_mcc"), None))
        self.assertIsNone(convert(dict(stage, bsps=stage["bsps"] * 2), None))
        bounds["units"] = "cm"
        self.assertIsNone(convert(stage, None))

    def test_preserves_remaster_visual_keys_and_splices_parity(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_synthetic_staging(tmp)
            lvl = _make_remastered_level()
            snapshot_visual = json.loads(json.dumps({
                k: lvl[k] for k in ("landscape", "foliage", "flux", "environment", "lights", "dress")
            }))

            res = splice_parity.splice_parity(
                lvl, tmp, bake_flare_pulses=True, include_blam_trigger_volumes=True
            )
            self.assertEqual(res["delta"], [0.0, 0.0, 0.0])
            self.assertEqual(res["min_spawn_residual_wu"], 0.0)
            self.assertEqual(res["baked_pulses"], 1)

            for k, orig in snapshot_visual.items():
                self.assertEqual(lvl[k], orig, f"remaster key mutated: {k}")

            self.assertEqual(lvl["decor"][0]["mesh"], "/Game/MJOLNIR/Maps/ZAN/SM_ZAN_Terrain.SM_ZAN_Terrain")
            self.assertNotIn("pulse", lvl["decor"][1])
            self.assertEqual(lvl["decor"][1]["materials"][0]["parent"], "/Game/MJOLNIR/CETrial/M_CE_Flare.M_CE_Flare")
            self.assertEqual(lvl["decor"][1]["materials"][0]["vectors"]["Pulse"], [2.0, 1.5, 0.0, 0.0])

            self.assertEqual(len(lvl["kill_volumes"]), 1)
            self.assertEqual(len(lvl["trigger_volumes"]), 2)
            self.assertEqual(len(lvl["soft_ceilings"]), 1)
            self.assertEqual(lvl["soft_ceilings"][0]["planes"][0], [0.0, 0.0, 1.0, 6096.0])
            self.assertEqual(len(lvl["cluster_graph"]["clusters"]), 1)
            self.assertEqual(len(lvl["zone_sets"]["zone_sets"]), 1)
            self.assertEqual(len(lvl["niagara_fx"]["emitters"]), 1)
            self.assertEqual(len(lvl["scenario_scripts"]["on_volume_enter"]), 1)
            self.assertEqual(len(lvl["starting_profiles"]), 1)
            self.assertEqual(len(lvl["cinematics"]["camera_points"]), 1)
            self.assertEqual(lvl["ai_encounters"]["squads"][0]["spawn_points"][0], [304.8, -609.6, 0.0])
            self.assertEqual(lvl["blam"]["device_groups"][0]["name"], "zan_gate")
            self.assertEqual(len(lvl["blam"]["trigger_volumes"]), 1)
            self.assertEqual(lvl["blam"]["trigger_volumes"][0]["name"], "bsp_switch_vol")

    def test_overwrite_flag_respects_existing_fields(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_synthetic_staging(tmp)
            lvl = _make_remastered_level()
            lvl["kill_volumes"] = [{"name": "custom_keep", "shape": "box"}]
            lvl["blam"]["device_groups"] = [{"name": "existing_group", "initial_value": 0.5, "flags": 0}]

            splice_parity.splice_parity(lvl, tmp, overwrite=False)
            self.assertEqual(lvl["kill_volumes"][0]["name"], "custom_keep")
            self.assertEqual(lvl["blam"]["device_groups"], [{"name": "existing_group", "initial_value": 0.5, "flags": 0}])

            splice_parity.splice_parity(lvl, tmp, overwrite=True)
            self.assertEqual(lvl["kill_volumes"][0]["name"], "kill_water")
            self.assertEqual(lvl["blam"]["device_groups"][0]["name"], "zan_gate")

    def test_infer_nonzero_delta(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_synthetic_staging(tmp, offset_wu=(2.5, -4.0, 1.5))
            lvl = _make_remastered_level()
            res = splice_parity.splice_parity(lvl, tmp)
            self.assertEqual(res["delta"], [2.5, -4.0, 1.5])
            self.assertEqual(res["min_spawn_residual_wu"], 0.0)

    def test_infer_pure_z_delta(self):
        with tempfile.TemporaryDirectory() as tmp:
            _write_synthetic_staging(tmp, offset_wu=(0.0, 0.0, 3.0))
            lvl = _make_remastered_level()
            res = splice_parity.splice_parity(lvl, tmp)
            self.assertEqual(res["delta"], [0.0, 0.0, 3.0])
            self.assertEqual(res["min_spawn_residual_wu"], 0.0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
