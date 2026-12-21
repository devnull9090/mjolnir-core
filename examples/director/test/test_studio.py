"""Fast staging, release and privacy checks. No game or UE installation required."""

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "studio"))
import privacy
import project


class TestStudio(unittest.TestCase):
    def setUp(self):
        self.box = tempfile.TemporaryDirectory()
        self.addCleanup(self.box.cleanup)
        env = patch.dict(
            os.environ,
            {
                "USERNAME": "LocalFixture",
                "COMPUTERNAME": "Editing-Machine-07",
                "SIGNAL_PRIVATE_TERMS": "",
            },
        )
        env.start()
        self.addCleanup(env.stop)
        self.work = Path(self.box.name)
        self.original = self.work / "Original"
        self.staged = self.work / "Copy" / "SignalStudio"
        self.output = self.work / "release.zip"
        self.original.mkdir()
        (self.original / project.PROJECT).write_bytes(project.TEMPLATE[project.PROJECT])
        for relative in project.FILES:
            path = self.original / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            cue = privacy.IMPORTS.get(relative.name)
            data = (
                json.dumps(
                    [{"RelativeFilename": "../../../../SourceArt/" + cue}]
                ).encode()
                if cue
                else b"sample"
            )
            path.write_bytes(data)

    def test_clean_settings_only_and_complete_copy(self):
        for relative in (
            "Saved/test.log",
            "Config/DefaultEngine.ini",
            "Content/Python/init_unreal.py",
            "Intermediate/test",
        ):
            path = self.original / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"LocalFixture")
        project.stage(self.original / project.PROJECT, self.staged)
        self.assertFalse((self.staged / "Content/Python/init_unreal.py").exists())
        self.assertFalse((self.staged / "Saved").exists())
        settings = self.staged / "Config/DefaultEngine.ini"
        settings.write_bytes(b"SecurityToken=placeholder")
        project.export(self.staged, self.output)
        with ZipFile(self.output) as z:
            self.assertEqual(len(z.namelist()), 30)
            self.assertEqual(
                z.read("SignalStudio/Config/DefaultEngine.ini"),
                project.TEMPLATE["Config/DefaultEngine.ini"],
            )
            self.assertTrue(
                all(
                    n.startswith("SignalStudio/") and ".." not in n
                    for n in z.namelist()
                )
            )
            self.assertTrue(all(b"LocalFixture" not in z.read(n) for n in z.namelist()))
        with self.assertRaises(FileExistsError):
            project.export(self.staged, self.output)
        self.assertEqual(
            (self.original / "Config/DefaultEngine.ini").read_bytes(), b"LocalFixture"
        )

    def test_only_game_assets_go_to_cook(self):
        project.stage(self.original, self.staged)
        kit = self.work / "kit"
        project.cook(self.staged, kit)
        found = {p.relative_to(kit) for p in kit.rglob("*") if p.is_file()}
        self.assertEqual(found, set(project.GAME))
        self.assertEqual(len(found), 20)
        with self.assertRaises(FileExistsError):
            project.cook(self.staged, kit)

    def test_scene_pair_and_release_privacy(self):
        source = self.work / "Paks"
        source.mkdir()
        destination = self.work / "scenes"
        (source / "pakchunk22051-Windows.pak").write_bytes(b"not used")
        (source / "pakchunk22051-Windows.utoc").write_bytes(b"index")
        with self.assertRaises(FileNotFoundError):
            project.scenes(source, destination)
        cas = source / "pakchunk22051-Windows.ucas"
        cas.write_bytes("LocalFixture".encode("utf-16-le"))
        with self.assertRaises(ValueError):
            project.scenes(source, destination)
        self.assertFalse(destination.exists())
        cas.write_bytes(b"cooked data")
        project.scenes(source, destination)
        self.assertEqual(
            {p.name: p.read_bytes() for p in destination.iterdir()},
            {
                "pakchunk22051-MJOLNIRSignal_P.utoc": b"index",
                "pakchunk22051-MJOLNIRSignal_P.ucas": b"cooked data",
            },
        )
        with self.assertRaises(FileExistsError):
            project.scenes(source, destination)

    def test_missing_file_and_extra_asset(self):
        extra = self.original / project.ROOT / "Signal" / "Extra.uasset"
        extra.write_bytes(b"extra")
        with self.assertRaises(ValueError):
            project.stage(self.original, self.staged)
        extra.unlink()
        (self.original / project.FILES[0]).unlink()
        with self.assertRaises(FileNotFoundError):
            project.stage(self.original, self.staged)
        self.assertFalse(self.staged.exists())

    def test_reject_linked_content_before_staging(self):
        path = self.original / project.GAME[0]
        external = self.work / "unrelated.uasset"
        external.write_bytes(b"unrelated")
        path.unlink()
        try:
            path.symlink_to(external)
        except OSError as error:
            self.skipTest(f"Symlinks unavailable on this filesystem: {error}")
        with self.assertRaisesRegex(ValueError, "Linked file"):
            project.stage(self.original, self.staged)
        self.assertFalse(self.staged.exists())

    def test_wrong_engine_version_leaves_no_output(self):
        (self.original / project.PROJECT).write_text('{"EngineAssociation":"5.6"}')
        with self.assertRaisesRegex(ValueError, "UE 5.5"):
            project.stage(self.original, self.staged)
        self.assertFalse(self.staged.exists())

    def test_bad_audio_reference_prevents_export(self):
        project.stage(self.original, self.staged)
        path = self.staged / project.ROOT / "Signal" / "S_Arrival.uasset"
        path.write_bytes(b'[{"RelativeFilename":"../elsewhere/recording.wav"}]')
        with self.assertRaisesRegex(ValueError, "unexpected source"):
            project.export(self.staged, self.output)
        self.assertFalse(self.output.exists())

    def test_detect_identifiers_without_echo(self):
        with patch.dict(
            os.environ, {"SIGNAL_PRIVATE_TERMS": "Example Team|Sample Folder"}
        ):
            for phrase in (
                "LocalFixture",
                "Editing-Machine-07",
                "MovieSceneMetaData_Author",
                "EXAMPLE TEAM",
                "Sample Folder",
                "SecurityToken=example",
                "demo@example.invalid",
                "/Users/example/original.fbx",
                "file:///example/recording.wav",
            ):
                for codec in ("utf-8", "utf-16-le", "utf-16-be"):
                    with (
                        self.subTest(phrase=phrase, codec=codec),
                        self.assertRaises(ValueError) as result,
                    ):
                        privacy.audit(
                            "sample.uasset", b"\x10" + phrase.encode(codec) + b"\0\0"
                        )
                    self.assertNotIn(phrase, str(result.exception))


if __name__ == "__main__":
    unittest.main()
