"""Community language-pack generation and validation. Never edit the workspace."""

import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "localization"))
import catalog


class LanguagePacks(unittest.TestCase):
    def test_extractor(self):
        source = r'''
        -- L("skip.comment", "Not a message")
        local s = L("test.text", "Preserve \"quoted\" text\n{name}", { name = display })
        return L.plural("test.count", math.max(0, #players),
            "{count} USER", "{count} USERS")
        '''
        self.assertEqual(dict(catalog.lua_messages(source, Path("example.lua"))), {
            "test.text": 'Preserve "quoted" text\n{name}',
            "test.count": {"one": "{count} USER", "other": "{count} USERS"},
        })
        with self.assertRaisesRegex(ValueError, "literal"):
            list(catalog.lua_messages('L("test.key", variable)', Path("example.lua")))

    def test_invalid_translations(self):
        for template, bad in [
            ("{name} has {score}", "Puntos de {nombre}: {score}"),
            ("{name}", "{name} {name}"),
            ("Name", "{bad placeholder}"),
            ("Name", " "),
            ("Name", False),
            ("Name", "\x00"),
            ({"one": "1", "other": "{count}"}, {"one": "1"}),
            ({"one": "1", "other": "{count}"}, {"one": "1", "other": "many"}),
        ]:
            with self.subTest(value=bad), self.assertRaises(ValueError):
                catalog.validate("test.label", template, bad)
        catalog.validate("test.label", "{name} has {score}", "{score} puntos para {name}")
        with self.assertRaisesRegex(ValueError, "duplicate"):
            json.loads('{"title":"A","title":"B"}', object_pairs_hook=catalog.no_duplicates)

    def test_community_workflow(self):
        reference = catalog.english()
        self.assertEqual(reference["mode"]["mode.ctf.short"], "CTF")
        self.assertEqual(reference["mode"]["mode.warfare"], "PELICAN WARFARE")
        self.assertEqual(reference["medal"]["medal.multikill_x2"], "Double Kill")
        self.assertEqual(reference["medal"]["medal.survival_20_in_a_row"], "Killing Frenzy")
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            path = folder / "mod.json"
            manifest = catalog.read(catalog.MANIFEST)
            language = next(f for f in manifest["settings"] if f["key"] == "language")
            # Simulate a fresh project, even after contributors add more packs.
            language["options"] = language["options"][:2]
            catalog.write(path, manifest)

            def run(*args):
                with patch.object(sys, "argv", ["catalog.py", *args]), contextlib.redirect_stdout(io.StringIO()):
                    catalog.main()

            with patch.object(catalog, "MANIFEST", path), patch.object(catalog, "LOCALES", folder / "Locales"):
                run("export", str(folder / "en"))
                catalog.check_pack(folder / "en", reference)
                run("init", "es-419", "Español (Latinoamérica)")
                run("init", "fr", "Français")
                run("check")
                self.assertIn("Français", path.read_text(encoding="utf-8"))
                for code in ("auto", "en", "../fr", "fr", "es-419", "es_419"):
                    with self.assertRaises(ValueError):
                        run("init", code, "Another language")
                ui = catalog.LOCALES / "fr/ui.json"
                messages = catalog.read(ui)
                del messages["ui.back"]
                catalog.write(ui, messages)
                with self.assertRaisesRegex(ValueError, "ui.back"):
                    run("check")


if __name__ == "__main__":
    unittest.main()
