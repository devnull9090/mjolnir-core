#!/usr/bin/env python3
"""Unit tests for Wave 2 runtime wiring: trigger volumes, device groups/object names,
starting profiles fallback, and H1/H2 scenario script extraction."""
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


class RuntimeWiringTests(unittest.TestCase):
    def test_runtime_trigger_volumes_accept_h1_h2_pos_and_preserve_obb_under_y_flip(self):
        # 45 deg rotated box in Blam XY plane around canvas shift.
        s = math.sqrt(0.5)
        delta = (1.0, -2.0, 0.5)

        def to_ue(v):
            return [
                round((v[0] - delta[0]) * 304.8, 2),
                round(-(v[1] - delta[1]) * 304.8, 2),
                round((v[2] - delta[2]) * 304.8, 2),
            ]

        placement = {
            "trigger_volumes": [
                {
                    "name": "tv_gate",
                    "object_name_index": -1,
                    "pos": [10.0, 4.0, 1.0],
                    "forward": [s, s, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [2.0, 4.0, 3.0],
                },
                {
                    "name": "kill_sharks",
                    "object_name_index": -1,
                    "pos": [0.0, 0.0, -5.0],
                    "forward": [1.0, 0.0, 0.0],
                    "up": [0.0, 0.0, 1.0],
                    "extents": [5.0, 5.0, 2.0],
                    "is_kill": True,
                },
            ]
        }
        rt = gen_ce_level.staged_runtime_trigger_volumes(placement, to_ue)
        self.assertEqual(len(rt), 2)
        tv = rt[0]
        self.assertEqual(tv["name"], "tv_gate")
        self.assertEqual(tv["shape"], "box")
        self.assertEqual(tv["extents"], [round(2.0 * 304.8, 2), round(4.0 * 304.8, 2), round(3.0 * 304.8, 2)])

        # Point at center of OBB in Blam space: pos + 1.0*fwd + 2.0*left + 1.5*up
        # where left = up x fwd = (-s, s, 0).
        p_in_b = [10.0 + 1.0 * s - 2.0 * s, 4.0 + 1.0 * s + 2.0 * s, 2.5]
        p_ue = to_ue(p_in_b)
        d = [p_ue[k] - tv["pos"][k] for k in range(3)]
        pf = sum(d[k] * tv["forward"][k] for k in range(3))
        pl = sum(d[k] * tv["left"][k] for k in range(3))
        pu = sum(d[k] * tv["up"][k] for k in range(3))
        self.assertGreater(pf, 0.0)
        self.assertLess(pf, tv["extents"][0])
        self.assertGreater(pl, 0.0)
        self.assertLess(pl, tv["extents"][1])
        self.assertGreater(pu, 0.0)
        self.assertLess(pu, tv["extents"][2])

        # Also check strict 5-key blam.trigger_volumes helper accepts H1/H2 "pos".
        blam_tvs = gen_ce_level.staged_trigger_volumes(placement, to_ue)
        self.assertEqual(len(blam_tvs), 1)
        self.assertEqual(blam_tvs[0]["name"], "tv_gate")
        self.assertEqual(set(blam_tvs[0].keys()), {"name", "pos", "forward", "up", "extents"})
        self.assertEqual(len(gen_ce_level.staged_trigger_volumes(placement, to_ue, include_kill_safe=True)), 2)

    def test_device_groups_and_object_names_merge_dedup_after_doors(self):
        placement = {
            "device_groups": [
                {"name": "gate", "initial_value": 0.0, "flags": 1},
                {"name": "extra_switch_group_longer_than_31_chars_trimmed", "initial_value": 1.0, "flags": 0},
            ],
            "object_names": [
                {"name": "unclaimed_name"},
                {"name": "door_1"},
            ],
            "entries": [
                {"kind": "scenery", "object_name": "unclaimed_name"},
            ],
        }
        level = {
            "blam": {
                "device_groups": [{"name": "gate", "initial_value": 0.0, "flags": 0}],
                "objects": [{"name": "door_1"}],
                "vehicles": [{"name": "hog--1"}, {"name": "hog_1"}],
            }
        }
        groups, names = gen_ce_level.staged_device_groups_and_names(placement, level)
        self.assertEqual(len(groups), 2)
        self.assertEqual(groups[0]["name"], "gate")
        self.assertLessEqual(len(groups[1]["name"]), 31)
        self.assertEqual(set(groups[1].keys()), {"name", "initial_value", "flags"})
        # Claimed names only (never unclaimed_name); 1-to-1 fold distinguishes hog--1 vs hog_1.
        self.assertEqual(names, ["hog--1", "hog_1", "door_1"])

    def test_starting_profile_kits_fallback_when_no_mp_equipment(self):
        with tempfile.TemporaryDirectory() as tmp:
            placement = {
                "starting_profiles": [
                    {
                        "name": "chief_start",
                        "primary_weapon": "objects\\weapons\\rifle\\battle_rifle\\battle_rifle",
                        "secondary_weapon": "objects\\weapons\\pistol\\magnum\\magnum",
                        "frag_grenades": 2,
                        "plasma_grenades": 1,
                        "starting_shield_modifier": 1.5,
                    }
                ]
            }
            wmap = {
                "objects/weapons/rifle/battle_rifle/battle_rifle": "battle_rifle",
                "objects/weapons/pistol/magnum/magnum": "magnum",
            }
            profiles, fallback = gen_ce_level.starting_profile_kits(
                placement, tmp, lambda _cat, asset: wmap.get(asset), [], True
            )
            self.assertEqual(len(profiles), 1)
            self.assertEqual(profiles[0]["starting_shield_modifier"], 1.5)
            self.assertEqual(len(fallback), 1)
            self.assertEqual(fallback[0]["weapons"], ["battle_rifle", "magnum"])
            self.assertTrue(fallback[0]["profile"])

    def test_scenario_scripts_and_wire_translated_hsc(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "translated.hsc"), "w", encoding="utf-8") as f:
                f.write("(script startup intro (fade_in 0 0 0 15))\n")
            with open(os.path.join(tmp, "scripts.json"), "w", encoding="utf-8") as f:
                json.dump({
                    "engine": "halo2_mcc",
                    "scripts": [
                        {
                            "name": "intro",
                            "script_type": "startup",
                            "body_hsc": "(begin (fade_in 0 0 0 30) (object_create hog_1))",
                            "opcodes_used": ["fade_in", "object_create"],
                        },
                        {
                            "name": "helper_static",
                            "script_type": "static",
                            "body_hsc": "(if (volume_test_objects tv_static (players)) (device_set_position gate 1))",
                            "opcodes_used": ["volume_test_objects", "device_set_position"],
                        },
                        {
                            "name": "open_base",
                            "script_type": "dormant",
                            "body_hsc": "(if (volume_test_objects tv_gate (players)) (begin (device_set_position gate 1) (switch_bsp 1)))",
                            "opcodes_used": ["volume_test_objects", "device_set_position", "switch_bsp"],
                        },
                        {
                            "name": "close_base",
                            "script_type": "continuous",
                            "body_hsc": "(if (not (volume_test_objects tv_gate (players))) (device_set_position gate 0))",
                            "opcodes_used": ["volume_test_objects", "device_set_position"],
                        },
                    ],
                }, f)

            sc = gen_ce_level.staged_scenario_scripts(tmp)
            self.assertEqual(sc["engine"], "halo2_mcc")
            self.assertEqual([a["action"] for a in sc["startup"]], ["fade_in", "object_create"])
            self.assertEqual(sc["startup"][0]["ticks"], 30)
            self.assertEqual(len(sc["on_volume_enter"]), 1)
            self.assertEqual(sc["on_volume_enter"][0]["volume"], "tv_gate")
            self.assertTrue(sc["on_volume_enter"][0]["once"])
            self.assertEqual([a["action"] for a in sc["on_volume_enter"][0]["actions"]], ["device_set_position", "switch_bsp"])
            self.assertEqual(len(sc["on_volume_exit"]), 1)
            self.assertEqual(sc["on_volume_exit"][0]["volume"], "tv_gate")
            self.assertFalse(sc["on_volume_exit"][0]["once"])
            self.assertEqual(sc["on_volume_exit"][0]["actions"][0]["value"], 0.0)

            out_lvl = os.path.join(tmp, "out", "ZAN.level.json")
            level = {"blam": {"clear": {}}}
            wired = gen_ce_level.wire_scenario_script(level, tmp, {}, out_lvl, "ZAN", "auto")
            self.assertEqual(wired, "zan.hsc")
            self.assertEqual(level["blam"]["script"], "zan.hsc")
            self.assertTrue(level["blam"]["clear"]["scripts"])
            self.assertTrue(os.path.isfile(os.path.join(tmp, "out", "zan.hsc")))


if __name__ == "__main__":
    unittest.main()
