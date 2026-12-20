"""Unit tests for update-readiness diff tools (`console_diff`, `defs_diff`, `pe_diff`)."""

from __future__ import annotations

import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS_DIR / "diff"))
sys.path.insert(0, str(TOOLS_DIR / "pe"))

import console_diff  # noqa: E402
import defs_diff  # noqa: E402
import pe_diff  # noqa: E402
import update_gather  # noqa: E402


class UpdateGatherTests(unittest.TestCase):
    def test_field_limits_are_visible_without_changing_tag_counts(self):
        self.assertIsNone(update_gather.field_coverage_warning([]))
        self.assertIsNone(update_gather.field_coverage_warning([{}, {"truncated": False}]))
        warning = update_gather.field_coverage_warning([{}, {"truncated": True}, {"truncated": False}])
        self.assertIn("1 of 3 changed tags", warning)

    def test_port_source_must_match_manifest_pin(self):
        with tempfile.TemporaryDirectory() as d:
            store = Path(d)
            previous = store / "previous"
            previous.write_bytes(b"CU5")
            pin = hashlib.sha256(b"CU4").hexdigest().upper()
            self.assertIsNone(update_gather.manifest_source(store, previous, pin))
            stored = store / "objects" / pin[:2] / pin
            stored.parent.mkdir(parents=True)
            stored.write_bytes(b"corrupt")
            self.assertIsNone(update_gather.manifest_source(store, previous, pin))
            stored.write_bytes(b"CU4")
            self.assertEqual(update_gather.manifest_source(store, previous, pin), stored)
            previous.write_bytes(b"CU4")
            self.assertEqual(update_gather.manifest_source(store, previous, pin), previous)


class ConsoleDiffTests(unittest.TestCase):
    def _sample(self, ai_stub: bool = False, cheat_idx: int = 333) -> dict:
        fns = [
            {"name": name, "index": i, "stub": (ai_stub and name == "ai_place"), "returns": "void", "parameters": []}
            for i, name in enumerate(console_diff.RUNTIME_CRITICAL_HS)
        ]
        fns.append({"name": "cheat_all_weapons", "index": cheat_idx, "stub": True, "returns": "void", "parameters": []})
        return {
            "build": "test",
            "functions": fns,
            "globals": [{"name": "ai_render", "index": 0, "dead": False, "type": "boolean"}],
        }

    def test_detects_critical_stub_and_cheat_shift_and_additions(self) -> None:
        old = self._sample(ai_stub=False, cheat_idx=333)
        new = self._sample(ai_stub=True, cheat_idx=340)
        new["functions"].append({"name": "survival_wave_get", "index": 999, "stub": False, "returns": "short", "parameters": []})
        rep = console_diff.diff_console(old, new)
        self.assertEqual(len(rep["runtime_critical_failures"]), 1)
        self.assertEqual(rep["runtime_critical_failures"][0]["name"], "ai_place")
        self.assertEqual(rep["restored_cheats"]["cheat_all_weapons"]["old_index"], 333)
        self.assertEqual(rep["restored_cheats"]["cheat_all_weapons"]["new_index"], 340)
        self.assertEqual([f["name"] for f in rep["added_functions"]], ["survival_wave_get"])


class DefsDiffTests(unittest.TestCase):
    def test_detects_version_bump_struct_resize_and_option_addition(self) -> None:
        old = {
            "build": "cu4",
            "groups": {
                "scnr": {
                    "version": 1,
                    "tag_count": 10,
                    "structs": [
                        {
                            "name": "root",
                            "guid": "abcd",
                            "size": 16,
                            "fields": [
                                {"name": "type", "type_name": "enum", "offset": 0, "size": 2, "options": ["solo", "mp"]},
                            ],
                        }
                    ],
                }
            },
        }
        new = {
            "build": "cu5",
            "groups": {
                "scnr": {
                    "version": 2,
                    "tag_count": 20,
                    "structs": [
                        {
                            "name": "root",
                            "guid": "abcd",
                            "size": 20,
                            "fields": [
                                {"name": "type", "type_name": "enum", "offset": 0, "size": 2, "options": ["solo", "mp", "firefight"]},
                            ],
                        }
                    ],
                }
            },
        }
        rep = defs_diff.diff_defs(old, new)
        self.assertEqual(rep["version_changes"], [{"group": "scnr", "before": 1, "after": 2}])
        self.assertEqual(len(rep["schema_changes"]), 1)
        st = rep["schema_changes"][0]["structs_changed"][0]
        self.assertEqual(st["size_before"], 16)
        self.assertEqual(st["size_after"], 20)
        self.assertEqual(st["fields"]["changed"][0]["changes"]["options"]["added"], ["firefight"])


class PeDiffTests(unittest.TestCase):
    def test_rtti_and_bucket_helpers(self) -> None:
        blob = (
            b"\x00.?AVBlamFirefightGameEngine@@\x00hello_world\x00\x00"
            b"F\x00i\x00r\x00e\x00f\x00i\x00g\x00h\x00t\x00_\x00M\x00a\x00p\x00\x00\x00"
        )
        rtti = pe_diff.extract_rtti_from_bytes(blob)
        self.assertIn(".?AVBlamFirefightGameEngine@@", rtti)
        strs = pe_diff.extract_strings_from_bytes(blob, min_len=6)
        self.assertIn("Firefight_Map", strs)
        self.assertEqual(pe_diff.bucket_string("Firefight_Map"), "firefight")
        self.assertEqual(pe_diff.bucket_string("Theater_SavedFilm"), "theater")


if __name__ == "__main__":
    unittest.main()
