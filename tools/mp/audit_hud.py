"""Compare stock HUD assets and sound tags with MJOLNIR's event table, read-only.

Run from the repository root with the CLI for the build under review.
See docs/cu5_multiplayer_ui.md for interpretation and live checks.
"""

import argparse
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "iostore"))
from iostore import load_container  # noqa: E402


def stock_files(paks):
    for toc in sorted(paks.glob("pakchunk*-Windows.utoc")):
        if re.fullmatch(r"pakchunk\d+-Windows\.utoc", toc.name):
            yield from load_container(toc).files


def sound_paths(node):
    """Include permutations as well as the default sound."""
    ref = node.get("reference")
    if ref and ref["group"] == "snd!" and ref["path"]:
        yield ref["path"].replace("\\", "/").lower()
    for child in node.get("children", []):
        yield from sound_paths(child)


def audit(paks, cli):
    assets, tags = set(), set()
    for path in stock_files(paks):
        if path.endswith(".uasset"):
            assets.add(Path(path).stem)
        elif path.lower().endswith("-sound.ubulk"):
            tags.add(path.lower().split("/tags/")[-1].removesuffix("-sound.ubulk"))
    if not tags:
        raise ValueError("No stock Windows sound tags found in the Paks directory")

    data = json.loads(subprocess.check_output([
        cli, "values", "--paks", paks, "--group", "game_engine_globals", "--json", "--elements", "2000",
    ], cwd=ROOT))
    events = next(f for f in data["fields"] if f.get("block") == "game_engine_event_block")
    if len(events["children"]) != events["count"]:
        raise ValueError("Incomplete event list")
    refs = []
    shipped = defaultdict(set)
    for row in events["children"]:
        name = next(f["value"] for f in row["children"] if f["name"] == "name").strip('"')
        for path in sound_paths(row):
            refs.append(path)
            if path in tags:
                shipped[name].add(path)
    if not refs:
        raise ValueError("No sound references decoded")

    custom = json.loads((ROOT / "mods/MJOLNIRLevelLoader/events.json").read_text(encoding="utf-8"))
    # Team variants use keys like flag_scored:0. The stock ID is flag_scored.
    names = {key.partition(":")[0] for key in custom}
    return {
        "asset_counts": {
            pattern: sum(bool(re.fullmatch(pattern, asset)) for asset in assets)
            for pattern in ("T_Medals_.*", "Play_VO_SYS_default_.*_MPAnnouncer",
                            "Play_VO_SYS_default_Shared_MultiKill.*_MPAnnouncer", "WBP_PGCR_.*")
        },
        "event_rows": events["count"],
        "sound_references": len(refs),
        "references_with_stock_tags": sum(path in tags for path in refs),
        "unique_sound_paths": len(set(refs)),
        "unique_paths_with_stock_tags": len(set(refs) & tags),
        "custom_keys": len(custom),
        "custom_event_names": len(names),
        "possible_overlap": {name: sorted(shipped[name]) for name in sorted(names & shipped.keys())},
        "no_matching_stock_sound": sorted(names - shipped.keys()),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--paks", type=Path, required=True)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/mjolnir.exe")
    args = parser.parse_args()
    print(json.dumps(audit(args.paks.resolve(), args.cli.resolve()), indent=2))
