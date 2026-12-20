"""Unit tests for `tools/pe/port_all.py` multi-variant pattern collection and evaluation."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS_DIR / "pe"))

import port_all  # noqa: E402


class _FakeImageContext:
    def __init__(self, text_hay: bytes, text_base: int = 0x1000) -> None:
        self.text_hay = text_hay
        self.text_base = text_base
        self.img = bytearray(text_base) + bytearray(text_hay) + bytearray(64)


class PortAllPatternTests(unittest.TestCase):
    def test_parse_c_short_patterns_single_and_multi(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p_single = Path(tmp) / "single.c"
            p_single.write_text(
                "static const short pattern[] = { 0x48, 0x8B, -1, 0xC3 /* ret */ };\n",
                encoding="utf-8",
            )
            res_single = port_all.parse_c_short_patterns(p_single)
            self.assertEqual(len(res_single), 1)
            self.assertEqual(res_single[0]["variant"], "pattern")
            self.assertEqual(res_single[0]["pattern"], [0x48, 0x8B, None, 0xC3])

            p_multi = Path(tmp) / "multi.c"
            p_multi.write_text(
                "static const short pattern_cu4[] = { 0x55, 0x48, -1 };\n"
                "static const short pattern_cu5[] = { 0x53, 0x48, 0x83 };\n",
                encoding="utf-8",
            )
            res_multi = port_all.parse_c_short_patterns(p_multi)
            self.assertEqual([v["variant"] for v in res_multi], ["pattern_cu4", "pattern_cu5"])
            self.assertEqual(res_multi[1]["pattern"], [0x53, 0x48, 0x83])

            p_none = Path(tmp) / "none.c"
            p_none.write_text("int x = 1;\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                port_all.parse_c_short_patterns(p_none)

    def test_collect_patterns_includes_cu5_variants_and_stolen(self) -> None:
        items = port_all.collect_patterns("steam")
        by_name = {item["name"]: item for item in items}

        for name in ("flycam.ReadInput", "test_input.ReadInput", "forge.ReadInput"):
            self.assertIn(name, by_name)
            variants = {v["variant"] for v in by_name[name]["variants"]}
            self.assertGreaterEqual(len(variants), 2)

        main_tick = by_name["SCAN_MAIN_TICK (main tick)"]
        stolen_by_var = {v["variant"]: v["stolen"] for v in main_tick["variants"]}
        self.assertEqual(stolen_by_var["MAIN_TICK"], 18)
        self.assertEqual(stolen_by_var["MAIN_TICK_CU5"], 21)

        load_map = by_name["LOAD_MAP"]
        load_stolen = {v["variant"]: v["stolen"] for v in load_map["variants"]}
        self.assertEqual(load_stolen["LOAD_MAP"], 18)
        self.assertEqual(load_stolen["LOAD_MAP_CU5"], 16)

    def test_evaluate_pattern_item_multi_variant(self) -> None:
        # Plant only the CU5 variant uniquely inside fake .text
        ctx = _FakeImageContext(b"\x90" * 16 + b"\x48\x83\xEC\x28\xC3" + b"\x90" * 16, text_base=0x1000)
        item = {
            "group": "native_exe",
            "name": "test.Multi",
            "target": "exe",
            "source": "test.c",
            "variants": [
                {"variant": "cu4", "pattern": [0x55, 0x48, 0x89, 0xE5], "stolen": 4},
                {"variant": "cu5", "pattern": [0x48, 0x83, 0xEC, 0x28, 0xC3], "stolen": 5},
            ],
        }
        rec, is_fail, is_bfail, is_patched = port_all.evaluate_pattern_item(ctx, item)  # type: ignore[arg-type]
        self.assertFalse(is_fail)
        self.assertFalse(is_bfail)
        self.assertFalse(is_patched)
        self.assertEqual(rec["status"], "OK")
        self.assertEqual(rec["matched_variant"], "cu5")
        self.assertEqual(rec["hits"], ["0x1010"])
        self.assertTrue(rec["stolen_check"]["exact_boundary"])

        # Patched-only with no hits
        patched_item = {
            "group": "lobby_sim",
            "name": "SCAN_MAIN_TICK_PATCHED (main tick (patched))",
            "target": "sim",
            "source": "mjolnir_lobby.c",
            "patched_only": True,
            "variants": [{"variant": "cu5", "pattern": [0xCC, 0xCC, 0xCC, 0xCC]}],
        }
        rec2, is_fail2, _, is_patched2 = port_all.evaluate_pattern_item(ctx, patched_item)  # type: ignore[arg-type]
        self.assertFalse(is_fail2)
        self.assertTrue(is_patched2)
        self.assertEqual(rec2["status"], "EXPECTED_PATCHED_ONLY")


if __name__ == "__main__":
    unittest.main()
