#!/usr/bin/env python3
"""Unit tests for tools/level/auto_object_pack.py (Wave 3 Track C, G3.4)."""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import auto_object_pack as aop  # noqa: E402


class TestAutoObjectPack(unittest.TestCase):
    def test_vehi_wheeled_selects_warthog_maps_wheels_seats_and_jmad_retarget(self):
        meta = {
            "tag_class": "vehi",
            "tag_path": "objects/custom/mongoose_mk2",
            "code": "MNG",
            "source_game": "h1",
            "skeleton": [
                {"name": "frame hull", "parent": None},
                {"name": "frame lf_tire", "parent": "frame hull", "translation": [1.1, 0.7, 0.2]},
                {"name": "frame rf_tire", "parent": "frame hull", "translation": [1.1, -0.7, 0.2]},
                {"name": "frame lb_tire", "parent": "frame hull", "translation": [-1.1, 0.7, 0.2]},
                {"name": "frame rb_tire", "parent": "frame hull", "translation": [-1.1, -0.7, 0.2]},
            ],
            "markers": [
                {"name": "driver", "translation": [-0.2, 0.0, 0.6]},
                {"name": "passenger", "translation": [-0.6, 0.0, 0.7]},
            ],
            "seats": [
                {"label": "ghost_d", "marker": "driver", "enter_marker": "driver_enter"},
            ],
            "physics": {
                "mass": 450.0,
                "center_of_mass": [0.0, 0.0, 0.2],
                "max_speed": 14.5,
                "bounding_radius": 1.6,
            },
            "animations": [
                {
                    "name": "idle",
                    "frames": 2,
                    "nodes": {
                        "frame lf_tire": {
                            "rotation": [[0.0, 0.0, 0.0, 1.0], [0.0, 0.1, 0.0, 0.995]]
                        }
                    },
                }
            ],
        }

        with tempfile.TemporaryDirectory() as tmp:
            plan = aop.synthesize_object_plan(meta, out_dir=tmp)
            self.assertEqual(plan["donor"]["name"], "warthog")
            self.assertEqual(
                set(plan["wheels"].keys()),
                {"lf", "rf", "lb", "rb"},
            )
            self.assertEqual(plan["wheels"]["lf"]["donor_marker"], "vh_wheel_front_left")
            self.assertIsNotNone(plan["retarget"])
            self.assertEqual(
                [s["group"] for s in plan["new_tag_steps"]],
                ["physics_model", "collision_model", "model", "model_animation_graph", "vehicle"],
            )
            primary_sets = plan["new_tag_steps"][-1]["spec"]["sets"]
            self.assertIn(r"unit.object.model=hlmt:objects\custom\mongoose_mk2", primary_sets)
            self.assertIn("unit.seats[0].label=ghost_d", primary_sets)
            self.assertIn("havok vehicle physics.maximum forward speed=14.5", primary_sets)

    def test_vehi_flying_selects_banshee_without_wheels(self):
        meta = {
            "tag_class": "vehicle",
            "tag_path": r"objects\custom\wasp",
            "physics": {"kind": "flying", "mass": 900.0, "max_speed": 22.0, "acceleration": 8.5},
            "seats": [{"label": "banshee_d"}],
            "weapons": [{"tag_path": "objects/custom/wasp_gun"}],
        }
        with tempfile.TemporaryDirectory() as tmp:
            plan = aop.synthesize_object_plan(meta, out_dir=tmp)
            self.assertEqual(plan["tag_class"], "vehi")
            self.assertEqual(plan["donor"]["name"], "banshee")
            self.assertEqual(plan["wheels"], {})
            self.assertIsNone(plan["retarget"])
            self.assertEqual(
                [s["group"] for s in plan["new_tag_steps"]],
                ["physics_model", "collision_model", "model", "vehicle"],
            )
            primary_sets = plan["new_tag_steps"][-1]["spec"]["sets"]
            self.assertIn("physics types.type-alien_fighter[0].maximum forward speed=22", primary_sets)
            self.assertIn(r"weapons[0].weapon=weap:objects\custom\wasp_gun", primary_sets)

    def test_weap_bipd_eqip_proj_classes(self):
        cases = [
            (
                "weap",
                "weapon",
                {
                    "tag_class": "weap",
                    "tag_path": "objects/custom/br55",
                    "skeleton": [{"name": "frame gun", "parent": None}],
                    "animations": [{"name": "first_person:idle", "frames": 1, "nodes": {}}],
                    "projectiles": ["objects/custom/br_bullet"],
                    "magazine_rounds": 36,
                    "fire_rate": 15.0,
                },
                r"item.object.model=hlmt:objects\custom\br55",
            ),
            (
                "bipd",
                "biped",
                {
                    "tag_class": "bipd",
                    "tag_path": "objects/custom/odst_spartan",
                    "skeleton": [{"name": "Bip01 Pelvis", "parent": None}],
                    "animations": [{"name": "stand:idle", "frames": 1, "nodes": {}}],
                    "seats": [{"label": "stand", "marker": "head"}],
                    "physics": {"jump_velocity": 4.2, "standing_camera_height": 0.62},
                    "weapons": ["objects/custom/br55"],
                },
                r"unit.object.model=hlmt:objects\custom\odst_spartan",
            ),
            (
                "eqip",
                "equipment",
                {
                    "tag_class": "eqip",
                    "tag_path": "objects/custom/plasma_orb",
                    "markers": [{"name": "root", "translation": [0.0, 0.0, 0.1]}],
                    "physics": {"duration": 12.0, "bounding_radius": 0.3},
                },
                r"item.object.model=hlmt:objects\custom\plasma_orb",
            ),
            (
                "proj",
                "projectile",
                {
                    "tag_class": "proj",
                    "tag_path": "objects/custom/spnkr_missile",
                    "physics": {"initial_velocity": 30.0, "final_velocity": 45.0, "gravity_scale": 0.0, "lifespan": 5.0},
                    "projectiles": ["effects/custom/boom"],
                },
                r"object.model=hlmt:objects\custom\spnkr_missile",
            ),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            for cls, group, meta, expected_model_set in cases:
                out_sub = os.path.join(tmp, cls)
                plan = aop.synthesize_object_plan(meta, out_dir=out_sub)
                self.assertEqual(plan["tag_class"], cls)
                self.assertEqual(plan["group"], group)
                primary = plan["new_tag_steps"][-1]["spec"]
                self.assertEqual(primary["group"], group)
                self.assertIn(expected_model_set, primary["sets"])

    def test_rejects_path_traversal_and_invalid_classes(self):
        for bad_path in ["", "../escape", "objects/../escape", "/leading/slash", r"\leading\backslash", "bad:colon"]:
            with self.assertRaises(ValueError):
                aop.validate_tag_path(bad_path)
        with self.assertRaises(ValueError):
            aop.normalize_tag_class("scenery")

    def test_dry_run_cli_emits_valid_spec_and_retarget_artifacts(self):
        meta = {
            "tag_class": "weap",
            "tag_path": "objects/custom/smg_mk1",
            "code": "SMG",
            "source_game": "h2",
            "skeleton": [{"name": "frame gun", "parent": None}],
            "animations": [{"name": "idle", "frames": 2, "nodes": {}}],
            "add_missing_source_nodes": True,
        }
        with tempfile.TemporaryDirectory() as tmp:
            meta_path = os.path.join(tmp, "meta.json")
            out_dir = os.path.join(tmp, "out")
            with open(meta_path, "w", encoding="utf-8", newline="\n") as f:
                json.dump(meta, f)

            rc = aop.main([meta_path, "--out-dir", out_dir, "--dry-run"])
            self.assertEqual(rc, 0)

            plan_path = os.path.join(out_dir, "synthesis_plan.json")
            self.assertTrue(os.path.isfile(plan_path))
            with open(plan_path, "r", encoding="utf-8") as f:
                plan = json.load(f)

            self.assertTrue(os.path.isfile(plan["retarget"]["input_path"]))
            self.assertTrue(os.path.isfile(plan["retarget"]["map_path"]))
            with open(plan["retarget"]["map_path"], "r", encoding="utf-8") as f:
                retarget_map = json.load(f)
            self.assertTrue(retarget_map["add_missing_source_nodes"])

            for step in plan["new_tag_steps"]:
                self.assertTrue(os.path.isfile(step["spec_path"]))
                with open(step["spec_path"], "r", encoding="utf-8") as f:
                    spec = json.load(f)
                self.assertEqual(spec["group"], step["group"])
                self.assertEqual(spec["to"], "objects/custom/smg_mk1")


if __name__ == "__main__":
    unittest.main()
