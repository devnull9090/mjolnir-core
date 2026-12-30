#!/usr/bin/env python3
"""Give published hub maps the source map's netgame equipment as its tags
have it: the starting equipment, each pickup under its own type and in the
game types that place it, and Halo 2's vehicle respawn times. Rebakes the
scenario and packs the next release of the same listing. Publishes nothing:
the packs stay in <out> until someone uploads them.

    python tools/level/add_netgame.py <pack.mjolnir>... --levels <dir> --paks <Paks> [--version-bump minor] [--sign]

<dir> holds `<CODE>.level.json` for each pack: the level tools/level/
gen_ce_level.py writes today from a fresh staging of the source map and the
conversion's own transform (Halo 2: `mjolnir cache stage`; CE: the
conversion's staging with ce_starting_equipment.py's sidecar). Only its
netgame lanes are taken; everything a later tool gave the published pack
(objectives, lifts, teleporter teams, bots, devices) stays as shipped:

- Missing `blam.named_locations` are added for matching maps and player starts.
  An existing set stays untouched.
- `blam.weapons` and `blam.equipment` are replaced;
- `blam.vehicles` keeps the shipped rows and takes only the fresh spawn and
  abandonment times, and only when the rows are the same kinds one for one;
- the generated player starts and their spawn scenery are refreshed together.
  Halo 2 spawn zones can renumber the sets that pickups share with starts.
  Keep the labels of any retained pickups when replacing only the starts.
- `starting_equipment` and `generic_equipment` are added;
- `random_items` and the random item spots among `blam.objects` (the
  pickups drawn from an item collection of several items) are replaced.

Use --spawns-only to leave the shipped equipment, vehicles and kits alone.
The script stops if anything else would change, or skips the pack if it
already equals the result. The rebake and the pack go through
add_objectives.repack: the map container's other packages must come out byte
for byte, and the new pack may differ from the old only in that container,
the level file, the bots' starts and the new ordinary point if needed.
"""
import argparse
import collections
import copy
import json
import os
import sys

import add_objectives
import h2_spawns
import runtime_needs
from add_bots import BOTS, CLI, EXTRACT, REPO
from gen_ce_level import HIDE_UNLESS_REQUIRED, RANDOM_ITEM_LABEL, SPAWN_SCENERY

SPAWN = "multiplayer data.spawn time"
ABANDON = "multiplayer data.abandonment time"
# What this script may write at the top of a level file and in `blam`.
LEVEL_KEYS = {"spawn_sets", "starting_equipment", "generic_equipment", "random_items"}
BLAM_KEYS = {"weapons", "equipment", "vehicles", "named_locations"}
LABEL = "multiplayer data.megalo label"
FLAGS = "multiplayer data.spawn flags"
OWNER = "multiplayer data.owner team"


def random_spot(o):
    return (o.get("set") or {}).get(LABEL) == RANDOM_ITEM_LABEL


def is_spawn(row):
    tag = row.get("tag")
    return row.get("group") == "scenery" and (tag == SPAWN_SCENERY or h2_spawns.is_respawn(tag))


def refresh_starts(level, fresh, removed):
    """Update only converter-owned starts. Return a reason to stop on a
    different transform, a custom placement, or an unreviewed removal."""
    old, new = level["blam"], fresh["blam"]
    before, after = ([r for r in b.get("objects", []) if is_spawn(r)] for b in (old, new))
    if not before and not after and not removed:
        return None
    if (not before or not after or not level.get("name") or level["name"] != fresh.get("name")
            or level.get("game", "halo1") != fresh.get("game", "halo1")):
        return "expected the same map with player spawn scenery in both levels"
    for data, rows in ((level, before), (fresh, after)):
        b = data["blam"]
        labels = {s["label"] for s in data.get("spawn_sets", []) if s.get("families")}
        # The converter writes the spawns first. Do not shuffle custom
        # scenery or discard hand-authored placement fields on a rebuild.
        if b["objects"][:len(rows)] != rows:
            return "player spawns are interleaved with other scenery"
        for row in rows:
            values = row.get("set", {})
            if (set(row) != {"tag", "group", "pos", "rot", "set"}
                    or set(values) - {LABEL, FLAGS, OWNER}
                    or values.get(OWNER) != "neutral" or values.get(FLAGS) not in (None, HIDE_UNLESS_REQUIRED)
                    or len(row["pos"]) != 3 or len(row["rot"]) != 3 or any(row["rot"][::2])):
                return "custom player spawn placement, review before replacing it"
            tag = values.get(LABEL)
            if tag not in ("ctf_spawn_red", "ctf_spawn_blue", "ctf_spawn_none"):
                if tag not in labels or FLAGS not in values:
                    return f"unresolved or visible player spawn set {tag}"
        # A split CTF/non-CTF placement still has just one player start.
        points = {(tuple(r["pos"]), r["rot"][1]) for r in rows}
        starts = b.get("player_starts", [])
        if (any(set(r) != {"pos", "yaw"} for r in starts) or len(points) != len(starts)
                or points != {(tuple(r["pos"]), r["yaw"]) for r in starts}):
            return "player starts do not match the spawn scenery"
    missing = [r for r in old["player_starts"] if r not in new["player_starts"]]
    if missing != removed:
        return f"unexpected player starts removed or moved (check the transform): {missing}"
    old["player_starts"] = copy.deepcopy(new["player_starts"])
    old["objects"][:len(before)] = copy.deepcopy(after)
    return None


def zone_sets(level, fresh, spawns_only):
    """The new Halo 2 starts may add or remove a filter before the pickup
    filters. Keep the meaning of labels on the rows we are leaving alone."""
    old_sets, new_sets = level.get("spawn_sets", []), fresh.get("spawn_sets", [])
    blam = level["blam"]
    retained = [r for r in blam["objects"] if not is_spawn(r) and (spawns_only or not random_spot(r))]
    retained.extend(blam.get("vehicles", []))
    if spawns_only:
        retained.extend(blam.get("weapons", []))
        retained.extend(blam.get("equipment", []))
    occupied = {r.get("set", {}).get(LABEL) for r in retained}
    keep = [s for s in old_sets if s["label"] in occupied]
    if not spawns_only:
        # Both pickups and starts take their fresh labels, so an unrelated
        # object that depends on a changed set still needs manual review.
        if any(s not in new_sets for s in keep):
            return None
        return new_sets

    starts = [r["set"] for r in blam["objects"] if is_spawn(r)]
    used = {s[LABEL] for s in starts}
    names = {tuple(s["families"]): s["label"] for s in keep}
    rename = {}
    for s in new_sets:
        if s["label"] not in used:
            continue
        key = tuple(s["families"])
        if key not in names:
            i = 0
            while f"spawn_set_{i}" in occupied:
                i += 1
            names[key] = f"spawn_set_{i}"
            occupied.add(names[key])
            keep.append({**s, "label": names[key]})
        rename[s["label"]] = names[key]
    for row in starts:
        row[LABEL] = rename.get(row[LABEL], row[LABEL])
    return keep


def splice(shipped, fresh, *, spawns_only=False, removed=None):
    """`shipped` with `fresh`'s netgame lanes, or (None, why)."""
    level = copy.deepcopy(shipped)
    blam, new = level["blam"], fresh["blam"]
    old_sets, new_sets = shipped.get("spawn_sets", []), fresh.get("spawn_sets", [])
    why = refresh_starts(level, fresh, removed or [])
    if why:
        return None, why
    if new_sets[: len(old_sets)] != old_sets:
        zoned = level.get("game") == "halo2" and any(
            is_spawn(r) and h2_spawns.is_respawn(r.get("tag")) for r in blam.get("objects", []))
        aligned = zone_sets(level, fresh, spawns_only) if zoned else None
        if aligned is None:
            return None, f"the shipped spawn sets {old_sets} are not the first of the fresh ones {new_sets}"
        new_sets = aligned
    elif spawns_only:
        # New spawn labels precede the pickup-only sets in gen_ce_level.
        # Do not introduce filters for pickups we are not installing.
        used = {r["set"][LABEL] for r in blam.get("objects", []) if is_spawn(r)}
        new_sets = old_sets + [s for s in new_sets[len(old_sets):] if s["label"] in used]
    if new_sets:
        level["spawn_sets"] = copy.deepcopy(new_sets)
    elif old_sets:
        level.pop("spawn_sets", None)
    if spawns_only:
        return level, None
    # Older conversions lack the callout table. Keep hand-authored regions
    # and take new ones only from a conversion with the same player starts.
    if new.get("named_locations") and "named_locations" not in blam:
        anchors = [p for p in shipped["blam"].get("player_starts", []) if p not in (removed or [])]
        if (not shipped.get("name") or shipped["name"] != fresh.get("name")
                or shipped.get("game") != fresh.get("game")
                or not anchors or any(p not in new.get("player_starts", []) for p in anchors)):
            return None, "cannot align named locations without matching map and player starts"
        blam["named_locations"] = copy.deepcopy(new["named_locations"])
    blam["weapons"] = copy.deepcopy(new.get("weapons", []))
    blam["equipment"] = copy.deepcopy(new.get("equipment", []))
    # The vehicles are the conversion's rows in its order when they are the
    # same kinds one for one; a published pack may have moved one by hand
    # (Zanzibar's turret), which keeps its place and takes the times.
    kind = lambda v: (v.get("type"), v.get("tag"))
    old_vehicles, new_vehicles = blam.get("vehicles", []), new.get("vehicles", [])
    if [kind(v) for v in old_vehicles] == [kind(v) for v in new_vehicles]:
        for mine, theirs in zip(old_vehicles, new_vehicles):
            for key in (SPAWN, ABANDON):
                if key in theirs.get("set", {}):
                    mine.setdefault("set", {})[key] = theirs["set"][key]
    elif old_vehicles or new_vehicles:
        print("  note: the shipped vehicles are not the conversion's, so their respawn times stay as shipped", flush=True)
    # The fresh level must be this pack's own conversion: every pickup the
    # pack ships is still where the fresh level puts one (a level made with
    # another transform would move them all). Only across the ground: a
    # newer gen_ce_level may start a pickup higher (its slope lift).
    # A fixed pickup the fresh level draws at random stands where its spot does.
    spot = lambda r: tuple(round(v) for v in r.get("pos", ())[:2])
    fresh_spots = {spot(r) for lane in ("weapons", "equipment") for r in new.get(lane, [])}
    fresh_spots |= {spot(o) for o in new.get("objects", []) if random_spot(o)}
    old_pickups = [r for lane in ("weapons", "equipment") for r in shipped["blam"].get(lane, [])]
    old_pickups.extend(o for o in shipped["blam"].get("objects", []) if random_spot(o))
    moved = [r for r in old_pickups if spot(r) not in fresh_spots]
    if moved:
        return None, (f"{len(moved)} shipped pickup(s) are nowhere in the fresh level (first: {moved[0]}): "
                      "it is not this pack's conversion")
    for key in ("starting_equipment", "generic_equipment"):
        if fresh.get(key):
            level[key] = copy.deepcopy(fresh[key])
    # The random item spots and their groups go together: a spot's spawn
    # order is its group's number. Disjoint mode families may share a slot.
    spots = [copy.deepcopy(o) for o in new.get("objects", []) if random_spot(o)]
    if spots or any(random_spot(o) for o in blam.get("objects", [])):
        blam["objects"] = [o for o in blam.get("objects", []) if not random_spot(o)] + spots
    level.pop("random_items", None)
    if fresh.get("random_items"):
        level["random_items"] = copy.deepcopy(fresh["random_items"])
    return level, None


def rest(level, spawns_only=False):
    """A level less what splice may write."""
    skip = {"spawn_sets"} if spawns_only else LEVEL_KEYS
    out = {k: v for k, v in level.items() if k not in skip}
    out["blam"] = {k: v for k, v in level["blam"].items() if k != "player_starts" and (spawns_only or k not in BLAM_KEYS)}
    out["blam"]["objects"] = [r for r in level["blam"].get("objects", [])
                              if not is_spawn(r) and (spawns_only or not random_spot(r))]
    if spawns_only:
        return out
    out["blam"]["vehicles"] = [{**v, "set": {k: x for k, x in v.get("set", {}).items() if k not in (SPAWN, ABANDON)}}
                               for v in level["blam"].get("vehicles", [])]
    return out


def counts(rows):
    return dict(sorted(collections.Counter(r.get("type") or r.get("tag") for r in rows).items()))


def one(pack, a, bots):
    p = add_objectives.Pack(pack, a)
    path = os.path.join(a.levels, f"{p.code}.level.json")
    if not os.path.exists(path):
        sys.exit(f"{p.code}: no {path}")
    with open(path, encoding="utf-8") as stream:
        fresh = json.load(stream)
    level, why = splice(p.level, fresh, spawns_only=a.spawns_only, removed=a.removed_starts)
    if level is None:
        sys.exit(f"{p.code}: {why}")
    if level == p.level:
        print(f"== {p.code}: already up to date", flush=True)
        return None
    if rest(level, a.spawns_only) != rest(p.level, a.spawns_only):
        sys.exit(f"{p.code}: more than the netgame lanes would change")
    # Random item groups may name object types the pack's runtime range is
    # too old for; said here, before the summary and the bake.
    runtime_needs.check(level, p.runtime, p.code)
    print(f"== {p.code} ({p.slug}) {p.manifest['version']} -> {p.version}", flush=True)
    for description, data in (("old", p.level), ("new", level)):
        points = [r for r in data["blam"].get("objects", []) if is_spawn(r)]
        print(f"  {description}: {len(points)} player spawns, {sum(FLAGS in r['set'] for r in points)} hidden", flush=True)
    if a.spawns_only:
        return add_objectives.repack(p, level, a, bots)
    for lane in ("weapons", "equipment"):
        was, now = counts(p.level["blam"].get(lane, [])), counts(level["blam"][lane])
        if was != now:
            print(f"  {lane}: {was}\n  {' ' * len(lane)}  -> {now}", flush=True)
    hidden = sum(1 for lane in ("weapons", "equipment") for r in level["blam"][lane]
                 if "multiplayer data.megalo label" in r.get("set", {}))
    if hidden:
        print(f"  {hidden} pickup(s) in some game types only; sets {level.get('spawn_sets')}", flush=True)
    for kit in level.get("starting_equipment", []):
        print(f"  kit for {', '.join(kit['families'])}: {' + '.join(kit['weapons']) or 'no weapon'}, "
              f"{kit['frag_grenades']} frag, {kit['plasma_grenades']} plasma"
              f"{' (the scenario profile)' if kit.get('profile') else ''}", flush=True)
    return add_objectives.repack(p, level, a, bots)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("packs", nargs="+")
    ap.add_argument("--levels", required=True, help="the folder of fresh <CODE>.level.json files")
    ap.add_argument("--spawns-only", action="store_true", help="refresh player starts without changing equipment")
    ap.add_argument("--removed-starts", help="JSON list of reviewed player_starts to remove, in shipped order (one map)")
    ap.add_argument("--version", help="the new version (one map); else --version-bump of each pack's")
    ap.add_argument("--version-bump", choices=("major", "minor", "patch"), default="minor")
    ap.add_argument("--runtime", help="the runtime pack range; else the pack's own")
    ap.add_argument("--work", default="C:/haloce/ce_conversions/netgame/work")
    ap.add_argument("--out", default="C:/haloce/ce_conversions/netgame/packs")
    ap.add_argument("--paks", default=os.environ.get("HCE_PAKS"))
    ap.add_argument("--sign", action="store_true", help="sign with this machine's device key")
    ap.add_argument("--bake-only", action="store_true", help="rebake and check, pack nothing")
    a = ap.parse_args()
    a.packs = [os.path.abspath(p) for p in a.packs]
    a.levels, a.work, a.out = os.path.abspath(a.levels), os.path.abspath(a.work), os.path.abspath(a.out)
    if not a.paks:
        sys.exit("set HCE_PAKS or pass --paks")
    a.paks = os.path.abspath(a.paks)
    if a.version and len(a.packs) > 1:
        sys.exit("--version takes one pack")
    if a.removed_starts:
        if len(a.packs) != 1:
            sys.exit("--removed-starts takes one pack")
        with open(a.removed_starts, encoding="utf-8") as stream:
            a.removed_starts = json.load(stream)
        if not isinstance(a.removed_starts, list):
            sys.exit("--removed-starts expects a JSON list of player_starts")
    # The bake reads defs/ from the working folder.
    os.chdir(REPO)
    for tool in (CLI, EXTRACT):
        if not os.path.exists(tool):
            sys.exit(f"no {tool}: set MJOLNIR or EXTRACT_FILE")
    with open(BOTS, encoding="utf-8") as stream:
        bots = {k: v for k, v in json.load(stream).items() if not k.startswith("_")}
    failed = []
    for pack in a.packs:
        try:
            one(pack, a, bots)
        except SystemExit as e:
            print(f"  FAILED: {e}", flush=True)
            failed.append(os.path.basename(pack))
    if failed:
        sys.exit(f"{len(failed)} failed: {failed}")


if __name__ == "__main__":
    main()
