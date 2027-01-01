#!/usr/bin/env python3
"""Check the local player's position against a retail CE map immediately after spawning.

Stand still. Pipe one or more blam-players.py --json snapshots into this
command, one per line. Use the CE family (Team Slayer uses slayer, Assault
uses ctf, Juggernaut uses oddball). For CTF supply --team red or --team blue.

    python tools/remote/blam-players.py --json | python tools/level/verify_ce_spawn.py wizard.map slayer
"""
import argparse
import json
import math
import struct
import sys

from ce_starting_equipment import Map

FAMILIES = {"ctf": 1, "slayer": 2, "oddball": 3, "king": 4, "race": 5}


def starts(cache, family, team):
    """Read the original scnr player block independently of the converted level."""
    group, _, address = cache.tags[cache.scenario]
    if group != "scnr":
        raise ValueError("Missing CE scenario tag")
    count, base = cache.block(cache.off(address) + 0x354)
    mode = FAMILIES[family]
    for i in range(count):
        x, y, z, _facing, owner, _bsp, *slots = struct.unpack_from("<4f6h", cache.d, base + i * 0x34)
        if mode == 1 and owner != team:
            continue
        if (mode in slots or 12 in slots or (13 in slots and mode != 1)
                or (14 in slots and mode not in (1, 5))):
            yield i, (x, y, z)


def at_start(pos, points):
    # Converted starts are lifted one world unit. Allow for the fall and
    # a small slide on slopes (0.088 wu on Blood Gulch), keeping floors apart.
    for index, point in points:
        if math.dist(pos[:2], point[:2]) <= 0.1 and -0.1 <= pos[2] - point[2] <= 1.01:
            return index
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("map")
    parser.add_argument("family", choices=FAMILIES)
    parser.add_argument("--team", choices=("red", "blue"))
    args = parser.parse_args()
    if (args.family == "ctf") != bool(args.team):
        parser.error("Specify --team for CTF and Assault only")
    team = {"red": 0, "blue": 1}.get(args.team)
    try:
        points = list(starts(Map(args.map), args.family, team))
    except (OSError, ValueError, KeyError, struct.error) as exc:
        sys.exit(f"Cannot read CE starts from {args.map} ({exc})")
    if not points:
        sys.exit("No eligible starts in the source map")
    samples = 0
    for line in sys.stdin:
        players = json.loads(line).get("players", [])
        unit = next((p["unit_state"] for p in players if p["local_user"] == 0), None)
        if not unit:
            sys.exit("No live local player in the snapshot")
        index = at_start(unit["at"], points)
        if index is None:
            sys.exit(f"Off the {len(points)} eligible {args.family} starts at {unit['at']}")
        print(f"Matched player start #{index} at {unit['at']}")
        samples += 1
    if not samples:
        parser.error("Expected blam-players.py --json on stdin")


if __name__ == "__main__":
    main()
