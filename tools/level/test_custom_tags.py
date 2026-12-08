#!/usr/bin/env python3
"""Unit tests for Wave E non-CE tag map coverage, --custom-tag-map overlay, and custom tag passthrough."""
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))


class CustomTagMapTests(unittest.TestCase):
    def test_h3_tag_map_targets_valid_palette_keys_and_drops_security_camera(self):
        tm = json.load(open(os.path.join(ROOT, "defs", "level", "h3-tag-map.json"), encoding="utf-8"))
        pal = json.load(open(os.path.join(ROOT, "defs", "level", "palette-map.json"), encoding="utf-8"))
        for sec in ("vehicles", "weapons", "equipment"):
            valid = set(pal[sec].keys())
            for asset, cands in tm[sec].items():
                self.assertIsInstance(cands, list, f"{sec}:{asset} must be list")
                for c in cands:
                    self.assertIn(c, valid, f"{sec}:{asset} -> {c} missing from palette-map.json")
        self.assertEqual(
            tm["vehicles"]["objects/props/human/oni/security_camera_interior/security_camera_interior"],
            [],
        )

    def test_custom_tag_map_overlay_and_passthrough(self):
        with tempfile.TemporaryDirectory() as tmp:
            staging = os.path.join(tmp, "staging")
            os.makedirs(staging, exist_ok=True)
            json.dump({"source": "haloreach_mcc"}, open(os.path.join(staging, "manifest.json"), "w", encoding="utf-8"))
            json.dump({
                "player_starts": [{"pos": [0.0, 0.0, 1.0], "facing": 0.0, "team": 0}],
                "netgame_flags": [],
                "entries": [
                    {
                        "kind": "vehicle",
                        "asset": "objects\\vehicles\\human\\falcon\\falcon",
                        "pos": [2.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                        "spawn_flags": 1,
                    },
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\rifle\\railgun\\railgun",
                        "pos": [4.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                    },
                    {
                        "kind": "weapon",
                        "asset": "objects\\weapons\\rifle\\dmr\\dmr",
                        "pos": [6.0, 0.0, 1.0],
                        "rot": [0.0, 0.0, 0.0],
                    },
                ],
            }, open(os.path.join(staging, "placement.json"), "w", encoding="utf-8"))
            transform = os.path.join(tmp, "map.sbsp.transform.json")
            with open(transform, "w", encoding="utf-8") as fh:
                json.dump({
                    "canvas": "B40",
                    "bsp_tag": "BSP_01_1_Start",
                    "bsp_index": 8,
                    "scenario_bsp_index": 0,
                    "own_bsp": True,
                    "delta": [0.0, 0.0, 0.0],
                    "world_bounds": {"min": [-10.0, -10.0, -5.0], "max": [10.0, 10.0, 10.0]},
                }, fh)
            custom_map = os.path.join(tmp, "custom_map.json")
            json.dump({
                "vehicles": {
                    "objects\\vehicles\\human\\falcon\\falcon": {
                        "type": "warthog",
                        "tag": "vehicles\\custom\\falcon",
                    }
                },
                "weapons": {
                    "objects/weapons/rifle/railgun/railgun": [
                        {"type": "custom_railgun", "tag": "weapons\\custom\\railgun"}
                    ]
                },
            }, open(custom_map, "w", encoding="utf-8"))

            out_level = os.path.join(tmp, "custom.level.json")
            subprocess.run(
                [sys.executable, os.path.join(HERE, "gen_ce_level.py"), staging, transform, out_level,
                 "--custom-tag-map", custom_map],
                capture_output=True, text=True, check=True,
            )
            with open(out_level, encoding="utf-8") as fh:
                doc = json.load(fh)
            vehs = doc["blam"]["vehicles"]
            weaps = doc["blam"]["weapons"]
            self.assertEqual(len(vehs), 1)
            self.assertEqual(vehs[0]["type"], "warthog")
            self.assertEqual(vehs[0]["tag"], "vehicles\\custom\\falcon")
            self.assertNotIn("custom_tag", vehs[0])
            self.assertEqual(len(weaps), 2)
            rail = next(w for w in weaps if w["type"] == "custom_railgun")
            self.assertEqual(rail["tag"], "weapons\\custom\\railgun")
            self.assertNotIn("custom_tag", rail)
            dmr = next(w for w in weaps if w["type"] == "battle_rifle")
            self.assertNotIn("tag", dmr)
            self.assertNotIn("custom_tag", dmr)

            mjolnir = os.path.join(ROOT, "target", "release", "mjolnir.exe")
            if not os.path.exists(mjolnir):
                mjolnir = os.path.join(ROOT, "target", "release", "mjolnir")
            if os.path.exists(mjolnir):
                subprocess.run([mjolnir, "level", "validate", out_level],
                               capture_output=True, text=True, check=True)


if __name__ == "__main__":
    unittest.main()
