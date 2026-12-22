import contextlib
import gzip
import hashlib
import io
from pathlib import Path
import runpy
import subprocess
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile


HERE = Path(__file__).resolve().parent
GUARD = HERE / "check-privacy.py"
guard = runpy.run_path(str(GUARD))
Audit = guard["Audit"]
inspect_bytes = guard["inspect_bytes"]
ACCOUNT = "sample-profile"
LOCAL = "\\".join(("D:", "Users", ACCOUNT, "capture.wav"))


class PublicationTests(unittest.TestCase):
    def test_absolute_paths_and_account_fields(self):
        for value in (
            LOCAL, LOCAL.replace("\\", "\\\\"), LOCAL.replace("\\", r"\u005c"),
            LOCAL.replace("\\", "%255C"), "/".join(("", "home", ACCOUNT, "source.wav")),
            "/".join(("", "Users", ACCOUNT, "Documents")),
            "\\".join(("\\", "server", "media", "clips")),
            "@".join(("", "x64", ACCOUNT, "computer")), "DESKTOP-" + "1234567",
            '"discord_id": "' + "9" * 18 + '"',
        ):
            for encoding in ("utf8", "utf-16-le", "utf-16-be"):
                with self.subTest(encoding=encoding, example=value):
                    self.assertIsNotNone(inspect_bytes(b"\0" + value.encode(encoding), "item"))

    def test_distinguishes_adjacent_constants_from_wide_build_paths(self):
        constants = b"setOpaque:\0/rustc/" + b"a" * 40 + b"/library/core/file.rs"
        self.assertIsNone(inspect_bytes(constants, "cli", True))
        for value in ("\\".join(("X:", "workspace", "project", "file")),
                      "\\".join(("H:", "LocalProject", "src", "file.cpp"))):
            for encoding in ("utf8", "utf-16-le", "utf-16-be", "utf-32-le", "utf-32-be"):
                for sep in ("\\", "%255C"):
                    with self.subTest(encoding=encoding, separator=sep):
                        path = value.replace("\\", sep).encode(encoding)
                        for pad in (b"", b"\0", b"\0\0", b"\0\0\0"):
                            self.assertEqual(inspect_bytes(constants + pad + path, "cli", True),
                                             "build path")

    def test_workshop_and_game_paths(self):
        for value in (b"/Game/_Prototyping/Users/Artist/example",
                      b'"RelativeFilename" : "../../../../SourceArt/Shot.fbx"',
                      b"https://example.org/dev/builds/project"):
            self.assertIsNone(inspect_bytes(value, "x.uasset", False, True))
        for value in (b"MovieSceneMetaData_Author",
                      b'"LastSavedBy": "example"', b'"RelativeFilename":"external/asset"'):
            self.assertEqual(inspect_bytes(value, "x.uasset", False, True), "editor metadata")

    def test_crossing_scan_windows(self):
        size = guard["WINDOW"]
        for encoding in ("utf8", "utf-16-be"):
            raw = b"\0" * (size - 5) + LOCAL.encode(encoding)
            self.assertEqual(inspect_bytes(raw, ""), "profile path")

    def test_virtual_next_build_root_is_scoped_to_framework_chunks(self):
        name = "assets/_next/static/chunks/dependency.js"
        virtual = b'="/ROOT' + b'/node_modules/.pnpm/next@16/node_modules/next"'
        self.assertIsNone(inspect_bytes(virtual, name, True))
        self.assertEqual(inspect_bytes(virtual.lower(), name, True), "profile path")
        self.assertEqual(inspect_bytes(virtual, "data.txt", True), "profile path")
        self.assertEqual(inspect_bytes(virtual + LOCAL.encode(), name, True), "profile path")

    def test_reviewed_runtime_is_limited_to_exact_staged_and_packaged_members(self):
        checkout = b"\\".join((b"D:", b"a", b"RE-UE4SS", b"RE-UE4SS", b"deps", b"source.cpp"))
        cargo = b"\\".join((b"C:", b"Users", b"runneradmin", b".cargo", b"registry", b"src",
                            b"index.crates.io-1949cf8c6b5b557f", b"crate", b"lib.rs"))
        icon = b"\x0elaptop-" b"medical\x05pager"
        symbol = b"@x86" b"@v1_17@asmjit@@"
        runtime = b"\0".join((checkout, cargo, icon, symbol))
        files = {"dwmapi.dll": checkout, "ue4ss/UE4SS.dll": runtime}
        pins = {name: hashlib.sha256(raw).hexdigest() for name, raw in files.items()}

        def package(entries, comment=b""):
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as z:
                z.comment = comment
                for name, data in entries.items():
                    z.writestr(name, data)
            return stream.getvalue()

        def check(name, data, blocked):
            audit = Audit()
            log = io.StringIO()
            with contextlib.redirect_stderr(log):
                audit.check(name, data, True)
            self.assertEqual(bool(audit.failures), blocked, name)
            self.assertNotIn(ACCOUNT, log.getvalue())
            self.assertNotIn("runneradmin", log.getvalue())
            return audit.count

        archive = package(files)
        check("dist/runtime.zip", archive, True)  # Real pins must reject these stand-ins.
        with patch.dict(guard["UE4SS_PINS"], pins):
            for name, data in files.items():
                check("stage/" + name, data, False)
                check("stage/" + name, data + b"\0", True)
                check("other/" + name, data, True)
            self.assertEqual(check("dist/runtime.zip", archive, False), 3)
            check("dist/other.zip", archive, True)
            check("runtime.zip", package({"renamed.dll": runtime}), True)
            check("runtime.zip", package({"dwmapi.dll": runtime}), True)
            check("runtime.zip", package({"runtime.zip": archive}), True)
            check("runtime.zip", package({**files, "config.ini": LOCAL.encode("utf-16-le")}), True)
            check("runtime.zip", package({**files, LOCAL: b"clean"}), True)
            check("runtime.zip", package(files, LOCAL.encode()), True)
            with patch.dict(Audit.check.__globals__, TERMS=[b"runneradmin"]):
                check("dist/runtime.zip", archive, True)

    def test_reviewed_runtime_still_checks_other_strings_in_the_same_file(self):
        name = "ue4ss/UE4SS.dll"
        prefix = b"\\".join((b"D:", b"a", b"RE-UE4SS", b"RE-UE4SS", b"source.cpp"))
        for extra in (LOCAL.encode(), LOCAL.encode("utf-16-be"), b"@x86" b"@user@host",
                      b"LAPTOP-" b"1234567", b"\\".join((b"C:", b"Users", b"runneradmin", b"private"))):
            data = prefix + b"\0" + extra
            with patch.dict(guard["UE4SS_PINS"], {name: hashlib.sha256(data).hexdigest()}):
                audit = Audit()
                with contextlib.redirect_stderr(io.StringIO()):
                    audit.check("stage/" + name, data, True)
                self.assertEqual(audit.failures, 1)

    def test_unsupported_data_and_archived_paths_are_private(self):
        audit = Audit()
        log = io.StringIO()
        raw = io.BytesIO()
        with zipfile.ZipFile(raw, "w", zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("collection.json.gz", gzip.compress(LOCAL.encode()))
        with contextlib.redirect_stderr(log):
            audit.check(ACCOUNT + ".zip", raw.getvalue(), True)
            audit.check(ACCOUNT + ".dmp", b"private", True)
        self.assertEqual(audit.failures, 2)
        self.assertNotIn(ACCOUNT, log.getvalue())
        self.assertNotIn("collection.json", log.getvalue())
        with self.assertRaises(zipfile.BadZipFile):
            audit.check("invalid.zip", b"\x00", True)
        with self.assertRaises(ValueError):
            audit.check("invalid.blend", b"\x00", True)

    def test_image_metadata_and_bytes_after_image(self):
        png = b"\x89PNG\r\n\x1a\n"
        end = b"\x00" * 4 + b"IEND" + b"\xaeB\x60\x82"
        meta = guard["image_metadata"]
        self.assertIsNotNone(meta(png + end + b"tail", ".png"))
        self.assertIsNotNone(meta(png + b"\0\0\0\0iTXt\0\0\0\0" + end, ".png"))
        self.assertIsNotNone(meta(b"\xff\xd8\xff\xfe\0\x06text\xff\xd9", ".jpg"))
        self.assertIsNotNone(meta(b"author\0string\0\4\0\0\0text", ".exr"))

    def test_msi_requires_the_full_pinned_stream_and_keeps_neighboring_bytes(self):
        mask = guard["mask_pinned_msi_stream"]
        image = bytearray(512 * 5)
        image[:8] = bytes.fromhex("d0cf11e0a1b11ae1")
        image[30:32] = (9).to_bytes(2, "little")
        image[44:48] = (1).to_bytes(4, "little")
        image[76:80] = (1).to_bytes(4, "little")
        image[1024:1028] = (2).to_bytes(4, "little")
        image[1032:1036] = (0xfffffffe).to_bytes(4, "little")
        stream = bytes.fromhex("4d5a90000300000004000000ffff") + b"a" * 650
        image[512:1024] = stream[:512]
        image[1536:1536 + len(stream) - 512] = stream[512:]
        image[1720:1720 + len(LOCAL)] = LOCAL.encode()
        digest = hashlib.sha256(stream).hexdigest()
        masked = mask(bytes(image), len(stream), digest)
        self.assertEqual(masked[512:1024], b" " * 512)
        self.assertEqual(masked[1024:1536], image[1024:1536])
        self.assertEqual(masked[1536 + len(stream) - 512:], image[1536 + len(stream) - 512:])
        self.assertEqual(inspect_bytes(masked, "item", True), "profile path")
        for offset in (520, 1540, 1032, 1024, 76, 44, 30):
            altered = bytearray(image)
            altered[offset] ^= 1
            self.assertEqual(mask(bytes(altered), len(stream), digest), altered)

    def test_archive_owner_and_mode(self):
        pack = runpy.run_path(str(HERE / "portable-tar.py"))
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp) / "cli"
            stage.mkdir()
            binary = stage / "tool"
            binary.write_bytes(b"data")
            binary.chmod(0o755)
            pack["write"](stage)
            with tarfile.open(str(stage) + ".tar.gz") as package:
                entry = package.getmember("cli/tool")
                self.assertEqual((entry.uname, entry.gname, entry.uid, entry.gid), ("", "", 0, 0))
                if sys.platform != "win32":
                    self.assertTrue(entry.mode & 0o111)
                self.assertEqual(package.extractfile(entry).read(), b"data")

    def test_temporary_exposure_inside_a_push_and_staged_edits(self):
        with tempfile.TemporaryDirectory() as tmp:
            def git(*args):
                return subprocess.check_output(["git", "-c", "user.name=Example",
                                                "-c", "user.email=noreply@example.org",
                                                *args], cwd=tmp, stderr=subprocess.DEVNULL).decode().strip()

            def verify(*args):
                return subprocess.run([sys.executable, str(GUARD), "--root", tmp, *args],
                                      capture_output=True, text=True)

            git("init", "-q")
            git("commit", "--allow-empty", "-qm", "Base")
            base = git("rev-parse", "HEAD")
            path = Path(tmp) / "film.txt"
            path.write_bytes(LOCAL.encode())
            git("add", "film.txt")
            path.write_bytes(b"clean")
            self.assertEqual(verify("--tracked").returncode, 0)
            self.assertEqual(verify("--staged").returncode, 1)
            git("commit", "-qm", "First")
            git("add", "film.txt")
            git("commit", "-qm", "Second")
            self.assertEqual(verify("--staged").returncode, 0)
            checked = verify("--tracked", "--base", base)
            self.assertEqual(checked.returncode, 1)
            self.assertIn("profile path", checked.stderr)
            self.assertNotIn(ACCOUNT, checked.stderr)
            tip = git("rev-parse", "HEAD")
            hook = subprocess.run([sys.executable, str(GUARD), "--root", tmp, "--pre-push"],
                                  input=f"HEAD {tip} refs/heads/test {base}\n",
                                  capture_output=True, text=True)
            self.assertEqual(hook.returncode, 1)
            self.assertIn("profile path", hook.stderr)
            self.assertNotIn(ACCOUNT, hook.stderr)


if __name__ == "__main__":
    unittest.main()
