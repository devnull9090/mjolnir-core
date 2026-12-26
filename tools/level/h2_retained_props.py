"""Keep an earlier Halo 2 remaster's loose crates across a fresh conversion.

The old staging's entry numbers cannot identify objects after restaging.
Only the released level supplies the old crate tags and positions. The new
staging supplies their models, bodies, masses, damage responses and indices.
"""
from collections import Counter
import json
import math
from pathlib import Path


def crate_tag(code, leaf):
    return "\\".join(["objects", "mjolnir", code.lower(), leaf, leaf])


def previous_crates(staging, level_file, code):
    manifest = json.loads((Path(staging) / "manifest.json").read_text(encoding="utf-8"))
    level = json.loads(Path(level_file).read_text(encoding="utf-8"))
    if (manifest.get("source") != "halo2_mcc" or level.get("game") != "halo2"
            or not level.get("name") or level["name"] != manifest.get("map_name")):
        raise SystemExit("retained props require a previous Halo 2 level from the same map")
    crates = [o for o in level["blam"]["objects"] if o.get("group") == "crates"]
    if not crates or any(o.get("tag") != crate_tag(code, o.get("tag", "").split("\\")[-1]) for o in crates):
        raise SystemExit(f"expected generated crate tags for {code} in the previous level")
    return crates


def placement_key(entry, code, delta, foot=0.0):
    from gen_ce_level import PROP_LIFT

    x, y, z = entry["pos"]
    pos = tuple(round((v + d) * k, 1) for v, d, k in zip(
        [x, y, z + foot + PROP_LIFT], delta, (304.8, -304.8, 304.8)))
    return crate_tag(code, entry["asset"].split("\\")[-1]), pos


def retained(entries, code, crates, delta):
    """Only previously movable crates. Joints and break responses have their own handling."""
    targets = Counter((o["tag"], tuple(o["pos"])) for o in crates)
    keep = set()
    for i, e in enumerate(entries):
        ph = e.get("h2_physics") or {}
        if (e.get("tag_class") != "bloc" or not e.get("model") or e.get("h2_damage")
                or ph.get("bodies") != 1 or ph.get("constraints") != 0
                or not math.isfinite(ph["mass"]) or ph["mass"] <= 0):
            continue
        spot = placement_key(e, code, delta)
        if targets[spot]:
            keep.add(i)
            targets[spot] -= 1
    return keep


def verify_positions(crates, types, entries, code, removed_file=None, delta=(0, 0, 0)):
    """Match the generated placements once each, in the previous level's centimetres.

    The old remaster's loose props keep their model origins. Breakable props
    have a separate foot offset in the conversion. A dropped record must
    exactly match one reviewed for removal, including rotation and flags.
    """
    planned = Counter()
    tags = set()
    for t in types:
        if t.get("jointed"):
            continue
        tag = crate_tag(code, t["leaf"])
        if tag in tags:
            raise SystemExit(f"ambiguous retained crate tag {tag}")
        tags.add(tag)
        foot = t["bottom"] if t["vitality"] else 0.0
        for index in t["placements"]:
            planned[placement_key(entries[index], code, delta, foot)] += 1
    missing = []
    for crate in crates:
        key = (crate["tag"], tuple(crate["pos"]))
        if planned[key]:
            planned[key] -= 1
        else:
            missing.append(crate)
    reviewed = [] if not removed_file else json.loads(Path(removed_file).read_text(encoding="utf-8"))
    if missing != reviewed:
        raise SystemExit(f"retained crates differ from reviewed removals. Missing from the new plan: {json.dumps(missing)}")
