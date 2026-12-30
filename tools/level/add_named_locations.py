"""Add map-local HUD places to an older conversion without restaging assets.

python tools/level/add_named_locations.py level.json source.map --out updated.level.json
The source can also be the JSON saved by `mjolnir cache locations source.map`.
For a shifted conversion, also supply --transform <map>.sbsp.transform.json.
A new file is written. The source level, game files and packs stay untouched.
"""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess


def to_ue_from(transform):
    """Source world units to canvas-relative centimetres for a BSP transplant."""
    delta = transform.get("delta") if isinstance(transform, dict) else None
    if not isinstance(delta, (list, tuple)) or len(delta) != 3 or not all(
            type(x) in (int, float) and math.isfinite(x) for x in delta):
        raise ValueError("BSP transform needs three finite delta coordinates")

    def to_ue(p):
        x, y, z = p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]
        return [round(x * 304.8, 1), round(-y * 304.8, 1), round(z * 304.8, 1)]
    return to_ue


def staged_named_locations(placement, to_ue):
    """Keep source order, including duplicate/unused name slots. The first
    containing footprint wins. H2 objectives keep their exact cylinders."""
    source = placement.get("named_locations")
    if not source:
        return None
    names = source["names"]
    labels = source["labels"]
    used = {}
    volumes, territories = [], []

    def resolved(row):
        key = row["key"]
        text = labels.get(key, {})
        if not key or key not in names or not text.get("en", "").strip():
            return False
        used[key] = text
        return True

    for row in source.get("volumes", []):
        if len(row["points"]) < 3 or not resolved(row):
            continue
        # Only xyz is a position. Preserve both normal angles in Blam space.
        points = [to_ue(p[:3]) + p[3:] for p in row["points"]]
        volumes.append({"key": row["key"], "points": points,
                        "height": row["height"] * 304.8, "sink": row["sink"] * 304.8})
    for row in source.get("territories", []):
        if not row["markers"] or not resolved(row):
            continue
        territories.append({"key": row["key"], "id": row["id"],
                            "markers": [to_ue(p) for p in row["markers"]],
                            **{k: row[k] * 304.8 for k in ("radius", "below", "above")}})
    if not volumes and not territories:
        return None
    if len(names) > 255 or len(volumes) + len(territories) > 128 or any(len(v["points"]) > 32 for v in volumes):
        raise ValueError("named locations exceed the scenario limits (255 names, 128 regions, 32 points)")
    result = {"names": names, "labels": used, "volumes": volumes}
    if territories:
        result["territories"] = territories
    return result


def read_source(path, cli):
    """A saved probe uses the same source coordinates and checks as a live read."""
    if path.suffix.lower() == ".json":
        data = path.read_bytes()
    else:
        data = subprocess.check_output([cli, "cache", "locations", path])
    source = json.loads(data)
    if not (isinstance(source, dict) and source.get("name") and source.get("game")
            and isinstance(source.get("hill_points"), list)
            and isinstance(source.get("named_locations"), dict)):
        raise ValueError("expected JSON from mjolnir cache locations")
    return source


def updated_level(level, source, transform=None):
    """Return a copy with only the new block, or None for an unnamed map."""
    if not level.get("name") or (level["name"], level.get("game")) != (source["name"], source["game"]):
        raise ValueError("map name or source game differs from the converted level")
    if "named_locations" in level["blam"]:
        raise ValueError("this level already has named locations")
    to_ue = to_ue_from({"delta": [0, 0, 0]} if transform is None else transform)
    locations = staged_named_locations(source, to_ue)
    if not locations:
        return None

    # A BSP transplant can move the map. Check all retained hill markers,
    # which keep the source order and have no pickup or player lift.
    if transform and transform.get("canvas"):
        canvas = level.get("canvas", {}).get("scenario", "")
        if transform["canvas"].upper() != canvas.upper():
            raise ValueError("BSP transform names a different canvas")
    hills = source.get("hill_points", [])
    if hills:
        existing = [row["pos"] for row in level.get("markers", []) if row["type"] == "hill"]
        if [to_ue(p) for p in hills] != existing:
            raise ValueError("hill locations differ, check the map and its BSP transform")
    elif transform is None:
        raise ValueError("this map needs the original --transform to place its callouts")
    return {**level, "blam": {**level["blam"], "named_locations": locations}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("level", type=Path)
    parser.add_argument("source", type=Path, help="MCC .map or saved cache locations .json")
    parser.add_argument("--transform", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--cli", default=os.environ.get("MJOLNIR", "mjolnir"))
    args = parser.parse_args()
    try:
        source = read_source(args.source, args.cli)
        level = json.loads(args.level.read_bytes())
        transform = json.loads(args.transform.read_bytes()) if args.transform else None
        updated = updated_level(level, source, transform)
        if not updated:
            print("No resolved places, keeping the original level.")
            return
        data = json.dumps(updated, allow_nan=False, indent=2) + "\n"
        with args.out.open("x", encoding="utf-8") as output:
            output.write(data)
    except FileExistsError:
        parser.error(f"refusing to overwrite {args.out}")
    except (ValueError, OSError, KeyError, IndexError, TypeError, AttributeError,
            subprocess.CalledProcessError) as exc:
        parser.error(str(exc))
    places = updated["blam"]["named_locations"]
    print(f"{args.out}: {len(places['volumes'])} polygons, {len(places.get('territories', []))} territories")


if __name__ == "__main__":
    main()
