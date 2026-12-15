import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS_DIR))

import build_lock  # noqa: E402
import game_snapshot  # noqa: E402


class SnapshotAndLockTests(unittest.TestCase):
    def test_version_re_matches_cu_and_firefight_formats(self):
        samples = [
            ("5.5.4-2026.08.11.1121610.2-Rel-i343-Meteorite-2607-CU4", "2026.08.11.1121610.2-Rel-i343-Meteorite-2607-CU4", "5.5.4"),
            ("5.5.4-2026.12.10.1234567.1-Rel-i343-Meteorite-2612-FF1", "2026.12.10.1234567.1-Rel-i343-Meteorite-2612-FF1", "5.5.4"),
            ("5.5.4-2026.12.10.1234567.1-Rel-HS-Meteorite-2612-Firefight_HF1", "2026.12.10.1234567.1-Rel-HS-Meteorite-2612-Firefight_HF1", "5.5.4"),
        ]
        for raw, exp_build, exp_engine in samples:
            blob = raw.encode("utf-16-le")
            build, engine = build_lock.find_version_in_bytes(blob)
            self.assertEqual((build, engine), (exp_build, exp_engine))
            # Odd-byte offset UTF-16LE alignment
            build_odd, engine_odd = build_lock.find_version_in_bytes(b"\x00" + blob)
            self.assertEqual((build_odd, engine_odd), (exp_build, exp_engine))

    def test_iter_files_excludes_mod_containers_and_set_aside(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "Meteorite/Binaries/Win64/ue4ss").mkdir(parents=True)
            (root / "Meteorite/Content/Paks/LogicMods").mkdir(parents=True)
            (root / "MJOLNIR-set-aside/1234").mkdir(parents=True)

            (root / "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe").write_bytes(b"exe")
            (root / "Meteorite/Binaries/Win64/dwmapi.dll").write_bytes(b"proxy")
            (root / "Meteorite/Binaries/Win64/ue4ss/UE4SS.dll").write_bytes(b"ue4ss")
            (root / "Meteorite/Content/Paks/pakchunk0-Windows.utoc").write_bytes(b"shipped")
            (root / "Meteorite/Content/Paks/pakchunk984-MJOLNIRUI-Windows.utoc").write_bytes(b"mod-ui")
            (root / "Meteorite/Content/Paks/pakchunk996-MJOLNIRREG_P.utoc").write_bytes(b"mod-reg")
            (root / "Meteorite/Content/Paks/LogicMods/foo.pak").write_bytes(b"logic")
            (root / "MJOLNIR-set-aside/1234/other.pak").write_bytes(b"aside")

            rels = [p.relative_to(root).as_posix() for p in build_lock.iter_files(root, False)]
            self.assertEqual(
                rels,
                [
                    "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe",
                    "Meteorite/Content/Paks/pakchunk0-Windows.utoc",
                ],
            )

    def test_verify_detects_added_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "install"
            (root / "Meteorite/Binaries/Win64").mkdir(parents=True)
            (root / "Meteorite/Content/Paks").mkdir(parents=True)
            exe = root / "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe"
            exe.write_bytes("5.5.4-2026.08.11.1121610.2-Rel-i343-Meteorite-2607-CU4".encode("utf-16-le"))
            pak0 = root / "Meteorite/Content/Paks/pakchunk0-Windows.utoc"
            pak0.write_bytes(b"pak0")

            lock_path = Path(tmp) / "lock.json"
            lock = build_lock.build_lock(root, False, "2026-12-15")
            lock_path.write_text(json.dumps(lock, indent=2), encoding="utf-8")
            self.assertEqual(build_lock.verify(root, lock_path), 0)

            (root / "Meteorite/Content/Paks/pakchunk99-Windows.utoc").write_bytes(b"new-firefight-map")
            self.assertEqual(build_lock.verify(root, lock_path), 1)

    def test_snapshot_diff_against_and_clean_materialize(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            store = base / "store"
            install = base / "install"
            (install / "Meteorite/Binaries/Win64").mkdir(parents=True)
            (install / "Meteorite/Content/Paks").mkdir(parents=True)
            exe = install / "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe"
            exe.write_bytes("5.5.4-2026.08.11.1121610.2-Rel-i343-Meteorite-2607-CU4".encode("utf-16-le"))
            (install / "Meteorite/Content/Paks/old_only.utoc").write_bytes(b"old")
            (install / "Meteorite/Content/Paks/shared.utoc").write_bytes(b"shared")

            res1 = subprocess.run(
                [sys.executable, str(TOOLS_DIR / "game_snapshot.py"), "--store", str(store), "snapshot", str(install)],
                capture_output=True,
                text=True,
            )
            self.assertEqual(res1.returncode, 0, res1.stderr)

            # Simulate Firefight update: new version, removed old_only, added ff_map
            exe.write_bytes("5.5.4-2026.12.15.1300000.1-Rel-i343-Meteorite-2612-FF1".encode("utf-16-le"))
            (install / "Meteorite/Content/Paks/old_only.utoc").unlink()
            (install / "Meteorite/Content/Paks/ff_map.utoc").write_bytes(b"ff")
            diff_json = base / "diff.json"
            lock_out = base / "new.lock.json"

            res2 = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS_DIR / "game_snapshot.py"),
                    "--store",
                    str(store),
                    "snapshot",
                    str(install),
                    "--lock-out",
                    str(lock_out),
                    "--diff-against",
                    "CU4",
                    "--diff-json",
                    str(diff_json),
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(res2.returncode, 0, res2.stderr)
            report = json.loads(diff_json.read_text(encoding="utf-8"))
            self.assertEqual([x["path"] for x in report["added"]], ["Meteorite/Content/Paks/ff_map.utoc"])
            self.assertEqual([x["path"] for x in report["removed"]], ["Meteorite/Content/Paks/old_only.utoc"])

            # Materialize CU4 then --clean materialize FF1 into same dir
            mat = base / "mat"
            subprocess.run(
                [sys.executable, str(TOOLS_DIR / "game_snapshot.py"), "--store", str(store), "materialize", "CU4", str(mat), "--only", "Meteorite/Content/Paks"],
                check=True,
            )
            self.assertTrue((mat / "Meteorite/Content/Paks/old_only.utoc").is_file())
            subprocess.run(
                [sys.executable, str(TOOLS_DIR / "game_snapshot.py"), "--store", str(store), "materialize", "FF1", str(mat), "--only", "Meteorite/Content/Paks", "--clean"],
                check=True,
            )
            self.assertFalse((mat / "Meteorite/Content/Paks/old_only.utoc").exists())
            self.assertTrue((mat / "Meteorite/Content/Paks/ff_map.utoc").is_file())


if __name__ == "__main__":
    unittest.main()
