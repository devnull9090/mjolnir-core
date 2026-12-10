"""Unit tests for Wave 2 custom CE weapon/equipment/vehicle role inference & ce_weapon.py."""

import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import ce_weapon
import gen_ce_level


class TestWave2RoleInference(unittest.TestCase):
    def test_infer_weapon_roles_by_binary_metrics(self):
        shotgun = {
            "label": "sg",
            "uses_battery": False,
            "zoom_levels": 0,
            "magazines": [{"rounds_loaded_max": 12}],
            "triggers": [{"projectiles_per_shot": 15, "rounds_per_second_upper": 1.0}],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(shotgun, "protected/weap/tag_0001"), ["shotgun", "assault_rifle"])

        rocket = {
            "label": "",
            "uses_battery": False,
            "zoom_levels": 1,
            "magazines": [{"rounds_loaded_max": 2}],
            "triggers": [{
                "projectiles_per_shot": 1,
                "rounds_per_second_upper": 0.5,
                "projectile": {"initial_velocity": 0.4, "detonation_damage": {"radius_upper": 2.2, "damage_upper_max": 330.0}},
            }],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(rocket, "protected/weap/tag_0002"), ["rocket_launcher", "assault_rifle"])

        beam = {
            "label": "",
            "uses_battery": True,
            "zoom_levels": 2,
            "triggers": [{"projectiles_per_shot": 1, "rounds_per_second_upper": 2.0, "projectile": {"initial_velocity": 33.0}}],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(beam, "protected/weap/tag_0003"), ["beam_rifle", "sniper_rifle"])

        needler = {
            "label": "",
            "uses_battery": False,
            "zoom_levels": 0,
            "triggers": [{"projectiles_per_shot": 1, "rounds_per_second_upper": 8.0, "projectile": {"guided_angular_velocity": 1.5}}],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(needler, "protected/weap/tag_0004"), ["needler", "plasma_rifle", "assault_rifle"])

        flag = {"label": "f"}
        self.assertEqual(gen_ce_level.infer_weapon_role(flag, "protected/weap/tag_0005"), [])

        # Regression: 1x-zoom hitscan BR (e.g. cmt_snow_grove tag_1142) must classify as battle_rifle, not sniper_rifle.
        br_1x = {
            "label": "ar",
            "uses_battery": False,
            "zoom_levels": 1,
            "magazines": [{"rounds_loaded_max": 36}],
            "triggers": [{"projectiles_per_shot": 1, "rounds_per_second_upper": 3.5, "projectile": {"initial_velocity": 33.33, "impact_damage": {"damage_upper_max": 12.0}}}],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(br_1x, "protected/weap/tag_1142"), ["battle_rifle", "assault_rifle"])

        # Regression: battery launcher (`label == 'rl'`) must classify as fuel_rod_gun, even with 1x zoom / small splash.
        fuel_rl = {
            "label": "rl",
            "uses_battery": True,
            "zoom_levels": 1,
            "triggers": [{"projectiles_per_shot": 1, "rounds_per_second_upper": 1.0, "projectile": {"initial_velocity": 33.0, "detonation_damage": {"radius_upper": 0.25, "damage_upper_max": 220.0}}}],
        }
        self.assertEqual(gen_ce_level.infer_weapon_role(fuel_rl, "protected/weap/tag_2167"), ["fuel_rod_gun", "rocket_launcher"])

    def test_norm_vehicle_set_type_and_starting_kits_safety(self):
        self.assertEqual(gen_ce_level.norm(r"Weapons\Assault Rifle\C3_Assault Rifle__12"), "weapons/assault rifle/c3_assault rifle")
        self.assertEqual(gen_ce_level.norm(r"Weapons\Pistol\Pistol__p3"), "weapons/pistol/pistol")
        self.assertEqual(gen_ce_level.vehicle_set_type("vehicles/scarab/scarab", "human_jeep"), "wraith")
        self.assertEqual(gen_ce_level.vehicle_set_type("vehicles/epelican/epelican", "human_plane"), "banshee")
        self.assertEqual(gen_ce_level.vehicle_set_type("vehicles/seraphf/seraphf", "alien_fighter"), "banshee")

        # Non-trait weapons (`skull`, `custom`) must not abort explicit_traits() in starting_kits / generic_kit.
        entries = [{
            "game_types": ["AllGames"],
            "item_collections": [
                {"items": [{"asset": "weapons/ball/ball", "weight": 1.0}]},
                {"items": [{"asset": "weapons/assault rifle/assault rifle", "weight": 1.0}]},
            ],
        }]
        def fake_resolve(_sec, asset):
            return "skull" if "ball" in asset else "assault_rifle"
        kits = gen_ce_level.starting_kits(entries, False, fake_resolve, ["assault_rifle", "magnum"])
        self.assertEqual(kits[0]["weapons"], ["assault_rifle"])
        gk = gen_ce_level.generic_kit([{"asset": "weapons/ball/ball"}], fake_resolve, ["assault_rifle"], (2, 0))
        self.assertIsNone(gk)

    def test_infer_equipment_and_vehicle_roles(self):
        camo = {"powerup_type_name": "active_camouflage", "grenade_type": 0}
        self.assertEqual(gen_ce_level.infer_equipment_role(camo, "protected/eqip/tag_1"), ["active_camouflage"])
        plasma_g = {"powerup_type_name": "grenade", "grenade_type": 1}
        self.assertEqual(gen_ce_level.infer_equipment_role(plasma_g, "protected/eqip/tag_2"), ["plasma_grenade"])
        health = {"powerup_type_name": "health", "grenade_type": 0}
        self.assertEqual(gen_ce_level.infer_equipment_role(health, "protected/eqip/tag_3"), ["health_pack"])

        vtypes = {"human_jeep": ["warthog"], "human_boat": []}
        hog = {"vehicle_type_name": "human_boat", "seats": [{"is_gunner": True}, {"is_driver": True}]}
        self.assertEqual(
            gen_ce_level.infer_vehicle_role(hog, "protected/vehi/tag_4", vehicle_type="human_boat", vehicle_types_map=vtypes),
            ["warthog"],
        )

    def test_ce_weapon_summarizes_staging(self):
        with tempfile.TemporaryDirectory() as td:
            with open(os.path.join(td, "weapons.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "weapons": {
                        "weapons/assault rifle/c3_assault rifle": {
                            "tag_path": "weapons\\assault rifle\\c3_assault rifle",
                            "label": "ar",
                            "uses_battery": False,
                            "zoom_levels": 0,
                            "triggers": [{"projectiles_per_shot": 1, "rounds_per_second_upper": 15.0}],
                        }
                    },
                    "equipment": {
                        "protected/eqip/tag_01": {
                            "tag_path": "protected\\eqip\\tag_01",
                            "powerup_type_name": "overshield",
                            "powerup_time": 60.0,
                        }
                    },
                }, fh)
            with open(os.path.join(td, "placement.json"), "w", encoding="utf-8") as fh:
                json.dump({
                    "entries": [
                        {"kind": "netgame_equipment", "asset": "weapons\\assault rifle\\c3_assault rifle"},
                        {"kind": "netgame_equipment", "asset": "protected\\eqip\\tag_01"},
                    ]
                }, fh)
            out_json = os.path.join(td, "custom_objects.json")
            self.assertEqual(ce_weapon.main([td, "--out", out_json]), 0)
            with open(out_json, encoding="utf-8") as fh:
                rep = json.load(fh)
            self.assertEqual(rep["weapons"]["weapons/assault rifle/c3_assault rifle"]["roles"], ["assault_rifle"])
            self.assertEqual(rep["equipment"]["protected/eqip/tag_01"]["roles"], ["overshield"])


if __name__ == "__main__":
    unittest.main()
