#!/usr/bin/env python3
"""Reproject only the Halo 2 decals in a map pack.

Pass a .mjolnir pack and the matching fresh MCC conversion (scene.gltf,
its buffers, staging and the BSP transform). Use the pack's own scene.
Keep the shipped textures, remaster materials, scripts and baked containers.
Write a new unsigned patch archive to --out only after comparing its contents.
If the quads already match, leave the pack alone and produce nothing.
"""
import argparse
import json
import os
from pathlib import Path
import re
import tempfile
import zipfile

import add_objectives
import release_loss


def corrected(root, level):
    """Share unmodified records. Preserve equivalent angles and custom fields."""
    updates = release_loss.h2_decal_updates(root, level)
    count = sum(bool(change) for change in updates.values())
    if not count:
        return level, 0
    decor = []
    for item in level["decor"]:
        edits = updates.get(item.get("id")) if isinstance(item, dict) else None
        decor.append(item | edits if edits else item)
    return level | {"decor": decor}, count


def verify(original, archive, level):
    """The manifest version and level are the only payload changes allowed."""
    with zipfile.ZipFile(archive) as candidate:
        if json.loads(candidate.read("mjolnir.json")) != (original.manifest | {"version": original.version}):
            raise ValueError("the pack metadata changed")
        if json.loads(candidate.read("map/level.json")) != level:
            raise ValueError("the packed level differs from the checked level")
        expected = set(original.names) - {"signature.json"}
        if set(candidate.namelist()) != expected or len(candidate.namelist()) != len(expected):
            raise ValueError("the archive members changed")
        for name in sorted(expected - {"mjolnir.json", "map/level.json"}):
            if not add_objectives.same_member(original.z, candidate, name):
                raise ValueError(f"{name} changed in the decal update")


def repair(pack, root, out):
    with zipfile.ZipFile(pack) as source:
        manifest = json.loads(source.read("mjolnir.json"))
        code = manifest["map"]["code"]
        if not re.fullmatch(r"[A-Z0-9]{3}", code) or manifest["map"]["game"] != "halo2":
            raise ValueError("expected a Halo 2 map pack")
        if len(source.namelist()) != len(set(source.namelist())):
            raise ValueError("duplicate archive member")
        shipped = json.loads(source.read("map/level.json"))
        level, count = corrected(root, shipped)
    if not count:
        print(f"{code}: decal transforms already match")
        return None

    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as work:
        opts = argparse.Namespace(work=work, out=work, version=None, version_bump="patch",
                                  runtime=None, bake_only=False, sign=False, paks=os.getenv("HCE_PAKS"))
        original = add_objectives.Pack(str(pack), opts)
        with original.z:
            if original.manifest != manifest or original.level != shipped:
                raise ValueError("the source pack changed during projection")
            content = Path(original.unpacked) / "content"
            bots = Path(original.unpacked) / "map" / "bots.json"
            archive = Path(add_objectives.release(original, level, opts, content, bots, bots_may_change=False))
            verify(original, archive, level)
        target = out / archive.name
        # The temporary directory is on the output volume. Expose only a
        # complete archive and never overwrite another release.
        os.link(archive, target)
    print(f"{code}: reprojected {count} decal(s) in {target}")
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pack", type=Path)
    parser.add_argument("conversion", type=Path)
    parser.add_argument("--out", type=Path, required=True, help="directory for the checked unsigned pack")
    args = parser.parse_args()
    try:
        repair(args.pack.resolve(), args.conversion.resolve(), args.out.resolve())
    except (OSError, ValueError, TypeError, KeyError, IndexError, ArithmeticError, zipfile.BadZipFile) as exc:
        parser.exit(1, f"Cannot update decals: {exc}\n")


if __name__ == "__main__":
    main()
