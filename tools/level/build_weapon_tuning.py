#!/usr/bin/env python3
"""Pack the weapon tuning of defs/tuning/weapons.json as tag overrides.

    HCE_PAKS=".../Meteorite/Content/Paks" python tools/level/build_weapon_tuning.py <out dir>
    python tools/level/build_weapon_tuning.py --check

Each entry becomes `pakchunk990-MJOLNIRTUNE-<name>_P`, an override of one of
the game's own tags. Every map loads that tag, so no map is rebuilt, and a
saved film replays with the values its match had as long as the same runtime
pack is installed. Campaign and Firefight load it too.

A field is packed only while the game's tag reads its `shipped` value: after
a game update that changed one, the build stops and says which. --check does
that comparison and writes nothing. tools/level/build_ce_runtime.sh runs this
for the CE runtime pack. To try one container in the game, use `mjolnir dev
install <out dir>/<name>.utoc`: it adds the `.pak` a container needs to mount.
"""
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
CLI = os.environ.get("MJOLNIR", os.path.join(REPO, "target", "release", "mjolnir.exe"))
TABLE = os.path.join(REPO, "defs", "tuning", "weapons.json")


def same(shown, wanted):
    """Whether a value as `mjolnir values` shows it is the table's: flags show
    their names before the word (`a | b (0x2002)`)."""
    shown, wanted = str(shown).strip(), str(wanted).strip()
    word = re.search(r"\((0x[0-9a-fA-F]+)\)$", shown)
    if word and wanted.lower().startswith("0x"):
        return int(word.group(1), 16) == int(wanted, 16)
    return shown == wanted


def differences(entry, values, side):
    """The entry's fields that do not read their `side` value, as text."""
    return [f"{name}: {values.get(name)!r}, not {want[side]!r}"
            for name, want in entry["fields"].items() if not same(values.get(name), want[side])]


def is_tag(path, entry):
    """Whether a container path is the entry's own tag."""
    return path.replace("\\", "/").lower().endswith(f"/tags/{entry['tag']}-{entry['group']}.ubulk".lower())


def pack_command(entry, out):
    cmd = [CLI, "pack", "--group", entry["group"], "--tag", entry["tag"], "--out-dir", out,
           "--name", f"pakchunk990-MJOLNIRTUNE-{entry['name']}_P"]
    for name, want in entry["fields"].items():
        cmd += ["--set", f"{name}={want['tuned']}"]
    return cmd


def run(cmd, what):
    done = subprocess.run(cmd, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"{what}: {done.stdout[-600:]}\n{done.stderr[-600:]}")
    return done.stdout


def shipped_values(entry):
    """The tag's root fields as shown, from the shipped containers."""
    out = run([CLI, "values", "--group", entry["group"], "--tag", entry["tag"], "--json"], entry["name"])
    data = json.loads(out)
    # --tag takes the first path that contains the text.
    if not is_tag(data["path"], entry):
        sys.exit(f"{entry['name']}: {entry['tag']} selects {data['path']}")
    return {n["name"]: n.get("value") for n in data["fields"] if "value" in n}


def main():
    args = [a for a in sys.argv[1:] if a != "--check"]
    check = "--check" in sys.argv[1:]
    paks = os.environ.get("HCE_PAKS")
    if not paks:
        sys.exit("set HCE_PAKS")
    if not args and not check:
        sys.exit("name the folder to write to, or pass --check")
    with open(TABLE, encoding="utf-8") as stream:
        table = json.load(stream)["tags"]
    for entry in table:
        wrong = differences(entry, shipped_values(entry), "shipped")
        if wrong:
            sys.exit(f"{entry['name']}: the game's tag has changed, so its tuning needs another look\n  "
                     + "\n  ".join(wrong))
    for entry in table:
        if not check:
            run(pack_command(entry, args[0]), entry["name"])
        print(f"pakchunk990-MJOLNIRTUNE-{entry['name']}_P: "
              + ", ".join(f"{n} {w['shipped']} -> {w['tuned']}" for n, w in entry["fields"].items()))


if __name__ == "__main__":
    main()
