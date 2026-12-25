"""Exercise the shipping DLL on synthetic saves, with no game, account or network."""
import ctypes
import json
import os
from pathlib import Path
import shutil
from struct import pack, pack_into
import subprocess
import sys
from tempfile import TemporaryDirectory


def stream():
    data = bytearray(0x20400)
    for at, tag in [(0, b"_blf"), (0x30, b"chdr"), (0x210, b"flmh"), (0x1F1F0, b"flmd")]:
        data[at:at + 4] = tag
    pack_into("<I", data, 0x32C, 5400)
    pack_into("<H", data, 0x7BE, 60)
    pack_into("<I", data, 0x1708, 2)
    path = b"levels\\halo1\\solo\\sur_plagueship\\sur_plagueship"
    data[0x7F8:0x7F8 + len(path)] = path
    pack_into("<I", data, 0x1F1F4, len(data) - 21 - 0x1F1F4)
    data[-21:-17] = b"_eof"
    return data


def archive(raw):
    # Literal Oodle blocks, with the EOF in the second block.
    size = 128 * 1024
    parts = [raw[i:i + size] for i in range(0, len(raw), size)]
    payload = b"".join(b"\xcc\x06" + p for p in parts)
    return (
        b"HceSvFlm" + pack("<IQ", 1, len(raw)) + b"wrapper-only\0"
        + bytes.fromhex("c1 83 2a 9e 22 22 22 22")
        + pack("<QBQQ", size, 2, len(payload), len(raw))
        + b"".join(pack("<QQ", len(p) + 2, len(p)) for p in parts)
        + payload
    )


def exercise(root):
    game = root / "Meteorite"
    active = game / "Saved_Test/PersistentDownloadDir/SavedFilms"
    default = game / "Saved/PersistentDownloadDir/SavedFilms"
    old = game / "Saved/BlamData/autosave"
    packaged = (root / "Packages/Microsoft.198377053870B_8wekyb3d8bbwe/LocalCache/Local"
                / "Meteorite/Saved/PersistentDownloadDir/SavedFilms")
    for folder in (active, default, old, packaged):
        folder.mkdir(parents=True)
    raw = stream()
    good = archive(raw)
    film = active / "Test Film.FILMHCE"
    film.write_bytes(good)
    (default / film.name).write_bytes(b"shadowed by active profile")
    (old / "hub.film").write_bytes(raw)
    (packaged / "packaged.filmhce").write_bytes(good)
    (default / "partial.filmhce").write_bytes(good[:-1])
    for suffix in [".film-unreal", ".filmhce.tmp", ".filmhce.bookmarks.json", ".filmhce.uploaded.json"]:
        (default / ("ignore" + suffix)).write_bytes(good)
    broken = default / "no-end.filmhce"
    damaged = raw.copy()
    damaged[-21:-17] = b"oops"
    broken.write_bytes(archive(damaged))

    launcher = root / "com.devnull9090.mjolnir-launcher"
    launcher.mkdir()
    (launcher / "hub_state.json").write_text(json.dumps({"installed": [
        {"slug": "foundry", "version": "0.2.0", "deps": [{"slug": "mjolnir-ce-runtime", "range": "^1"}]},
        {"slug": "mjolnir-ce-runtime", "version": "1.37.0"}]}))
    stamp = {"v": 1, "map": "BGL", "game_type": "slayer", "settings": "bots=0", "runtime": "1.36.1"}
    Path(f"{film}.match.json").write_text(json.dumps(stamp))
    (old / "hub.film").write_bytes(raw + b"\n#MJOLNIR-MATCH " + json.dumps(stamp).encode() + b"\n")

    dll = ctypes.CDLL(str(root / "mjolnir_theater.dll"))
    dll.mjolnir_theater_exec_cmd.restype = None

    def command(line):
        (root / "theater_cmd.txt").write_text(line + "\n", encoding="mbcs")
        dll.mjolnir_theater_exec_cmd()

    command("list_films")
    index = json.loads((root / "theater_films.json").read_text(encoding="mbcs"))
    items = {row["film_name"]: row for row in index["films"]}
    assert len(items) == index["count"] == 5
    assert not items["partial.filmhce"]["valid"]
    assert items["hub.film"]["valid"] and items["packaged.filmhce"]["valid"]
    assert index["runtime"] == "1.37.0"
    assert items["hub.film"]["runtime"] == items[film.name]["runtime"] == "1.36.1"
    assert items["packaged.filmhce"]["runtime"] == ""
    row = items[film.name]
    assert row["valid"] and Path(row["path"]) == film
    assert row["map_code"] == "SUR_PLAGUESHIP" and row["engine_index"] == 2
    assert row["duration_ms"] == 90000 and row["recorded"] and not row["players"]
    command(f'play_film "{film}"')
    staged, = root.glob("MJOLNIR-*.film")
    assert staged.read_bytes() == raw
    command("cancel_play")
    assert not staged.exists() and film.read_bytes() == good
    assert items[broken.name]["valid"]  # browsing reads only the first block
    command(f'play_film "{broken}"')
    assert not list(root.glob("MJOLNIR-*.film"))
    assert film.read_bytes() == good and broken.read_bytes() == archive(damaged)

    # Enumeration order and the order of save folders must not hide the
    # newest recording. The game renders this index across multiple pages.
    for i in range(70):
        path = (active if i < 68 else packaged) / f"large-{i:02}.filmhce"
        path.write_bytes(good)
        stamp = 2_000_000_000 + i
        os.utime(path, (stamp, stamp))
    command("list_films")
    index = json.loads((root / "theater_films.json").read_text(encoding="mbcs"))
    assert index["count"] == 64
    assert [row["film_name"] for row in index["films"]] == [
        f"large-{i:02}.filmhce" for i in range(69, 5, -1)
    ]
    assert all(row["valid"] for row in index["films"])


if __name__ == "__main__":
    if len(sys.argv) == 1:
        # Isolate the DLL's working files and unload it before removing the directory.
        # Again under a user name that is not ASCII, as the ANSI paths carry it.
        for prefix in ("tmp", "Jos\u00e9"):
            with TemporaryDirectory(prefix=prefix) as folder:
                dll = Path(__file__).resolve().parents[2] / "mods/MJOLNIRTheater/native/mjolnir_theater.dll"
                shutil.copy(dll, folder)
                subprocess.run([sys.executable, __file__, "-saveddirsuffix=Test", folder], check=True,
                               env=dict(os.environ, LOCALAPPDATA=folder, APPDATA=folder, TEMP=folder, TMP=folder))
        print("Theater archive discovery, staging, cancellation and corruption checks passed")
    elif len(sys.argv) == 3 and sys.argv[1] == "-saveddirsuffix=Test" and sys.argv[2] == os.environ["LOCALAPPDATA"]:
        exercise(Path(sys.argv[2]))
    else:
        raise SystemExit("Run this test without arguments.")
