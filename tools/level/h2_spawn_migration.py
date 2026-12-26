"""Prove the narrow upgrade from legacy Halo 2 spawn labels to scored zones.

Only a map where every source position now serves every non-CTF family
can retire its old player-only filters this way. Never infer equivalence
from the number of points or from labels reused by a return volume.
If a remaining pickup moves down in the label pool, prove its placement
and modes against both the existing release and the staged map.
"""
import json
import math
from pathlib import Path
import re

import h2_spawns

START = r"objects\multi\spawning\player_spawn"
FAMILIES = {"slayer", "oddball", "king", "race", "juggernaut"}
LABEL = "multiplayer data.megalo label"
TEAM = "multiplayer data.owner team"
FLAGS = "multiplayer data.spawn flags"
NONE = "ctf_spawn_none"


def require(test, message):
    if not test:
        raise ValueError(message)


def load(path):
    return json.loads(path.read_bytes())


def point(start, delta, lift=1):
    """Default one-world-unit start lift, reflected Y, cm and degrees."""
    x, y, z = start["pos"]
    dx, dy, dz = delta
    pos = [round((x + dx) * 304.8, 1), round(-(y + dy) * 304.8, 1), round((z + lift + dz) * 304.8, 1)]
    return pos, round(-math.degrees(start["facing"]), 1)


def scenery(tag, pos, yaw, label, hidden):
    fields = {TEAM: "neutral", LABEL: label}
    if hidden:
        fields[FLAGS] = "0x4"
    return {"group": "scenery", "tag": tag, "pos": pos, "rot": [0, yaw, 0], "set": fields}


def fixed_pickup(placement, delta, lane, row, families):
    """Require one direct, unambiguous staged pickup with the same mode and timer."""
    from gen_ce_level import ITEM_LIFT, item_families, spawn_time

    entries = (e for e in placement["entries"] if e["kind"] == "netgame_equipment")
    matches = []
    for i, entry in enumerate(entries):
        permutations = entry.get("collection_permutations") or []
        if (entry.get("tag_class") != {"weapons": "weap", "equipment": "eqip"}[lane]
                or entry["asset"].split("\\")[-1] != row["type"]
                or entry.get("model") or entry.get("levitate")
                or (permutations and [p["asset"] for p in permutations] != [entry["asset"]])):
            continue
        pos, yaw = point({"pos": entry["pos"], "facing": entry["rot"][0]}, delta, ITEM_LIFT)
        if (pos == row["pos"] and yaw == row["yaw"] and item_families(entry["game_types"], True) == set(families)
                and row["set"]["multiplayer data.spawn time"] == spawn_time(entry, i)):
            matches.append(i)
    require(len(matches) == 1, "pickup differs from staged placement")
    return matches[0]


def pickup_sets(old_sets, new_sets, retired, before, after, placement, delta):
    """Removing player-only sets can shift the remaining pickup labels down."""
    require(len({s["label"] for s in old_sets}) == len(old_sets), "duplicate legacy spawn set")
    kept = [s for s in old_sets if s["label"] not in retired]
    moved = {}
    if kept != new_sets:
        require(all(s["label"] == f"spawn_set_{i}" for i, s in enumerate(old_sets))
                and new_sets == [dict(s, label=f"spawn_set_{i}") for i, s in enumerate(kept)],
                "unrelated spawn set changed")
        moved = {a["label"]: b for a, b in zip(kept, new_sets) if a != b}
    affected = retired | moved.keys() | {NONE}
    for blam in (before, after):
        for row in blam.get("vehicles") or []:
            require((row.get("set") or {}).get(LABEL) not in affected, "spawn label filters a vehicle")
    used, sources = set(), set()
    for lane in ("weapons", "equipment"):
        expected = {}
        for index, row in enumerate(before.get(lane) or []):
            fields = row.get("set") or {}
            label = fields.get(LABEL)
            if label not in affected:
                continue
            require(label in moved and fields.get(FLAGS) == "0x4", "spawn label filters another pickup")
            require(moved[label]["families"], "empty pickup filter")
            source = fixed_pickup(placement, delta, lane, row, moved[label]["families"])
            require(source not in sources, "staged pickup used twice")
            sources.add(source)
            expected[index] = dict(row, set={**fields, LABEL: moved[label]["label"]})
            used.add(label)
        actual = {i: row for i, row in enumerate(after.get(lane) or [])
                  if (row.get("set") or {}).get(LABEL) in affected}
        require(expected == actual, "renumbered pickup changed")
    require(used == moved.keys(), "renumbered set has no pickup")
    return set(moved)


def migration(root, old, new, names):
    """Return only the kinds that the staged and packed starts prove replaced."""
    root = Path(root)
    manifest = load(root / "staging" / "manifest.json")
    name = manifest["map_name"]
    require(re.fullmatch(r"[a-zA-Z0-9_]+", name) and name == old["name"] == new["name"]
            and manifest["game"] == old["game"] == new["game"] == "halo2"
            and manifest["source"] == "halo2_mcc" and manifest["map_type"] == "Multiplayer",
            "expected matching Halo 2 MCC multiplayer maps")
    registration, = root.glob("*.registration.json")
    registered = load(registration)
    code = registered["code"]
    require(re.fullmatch(r"[A-Z0-9]{3}", code) and registration.name == code + ".registration.json"
            and registered["title"] == old["title"] == new["title"], "wrong map registration")
    stem = f"content/pakchunk986-MJOLNIRMACH-{code}-RESPAWN_P"
    require(all(stem + ext in names for ext in (".utoc", ".ucas")), "missing map respawn tag")

    placement = load(root / "staging" / "placement.json")
    starts = placement["player_starts"]
    zones = placement["spawn_zones"]
    require(starts and manifest["placements"]["player_starts"] == len(starts)
            and zones["initial"] and zones["respawn"], "incomplete spawn staging")
    delta = load(root / (name + ".sbsp.transform.json"))["delta"]
    # A legacy variant may have picked a different member of a repeated
    # position. Accept it only when its exact point AND facing are staged.
    source = {}
    for start in starts:
        pos, yaw = point(start, delta)
        source[tuple(pos), yaw] = tuple(round(x, 2) for x in start["pos"])

    before, after = old["blam"], new["blam"]
    wanted, objects, teams = [], [], {}
    respawn = h2_spawns.respawn_tag(code)
    for start, opening, ordinary, modes in h2_spawns.candidates(starts, zones, FAMILIES):
        require(modes == FAMILIES, "not every start is shared across modes")
        pos, yaw = point(start, delta)
        wanted.append({"pos": pos, "yaw": yaw})
        teams[source[tuple(pos), yaw]] = set(ordinary)
        for team in opening:
            objects.append(scenery(START, pos, yaw, "ctf_spawn_" + team, True))
        # An ordinary point with neither team still serves every non-CTF mode.
        for i, team in enumerate(ordinary or ["none"]):
            objects.append(scenery(respawn, pos, yaw, "ctf_spawn_" + team, i > 0))
    require(len(teams) == len(wanted) and after["player_starts"] == wanted, "source positions or facings differ")
    placed = [o for o in after["objects"] if o.get("tag") == START or h2_spawns.is_respawn(o.get("tag"))]
    require(placed == objects, "packed initial or respawn objects disagree with zone scores")

    old_sets = old.get("spawn_sets") or []
    new_sets = new.get("spawn_sets") or []
    player_labels = {row["set"][LABEL] for row in before["objects"] if row.get("tag") == START}
    retired = {s["label"] for s in old_sets if s["label"] in player_labels}
    moved = pickup_sets(old_sets, new_sets, retired, before, after, placement, delta)
    for s in old_sets:
        if s["label"] in retired:
            require(re.fullmatch(r"spawn_set_\d+", s["label"]) and s["families"]
                    and set(s["families"]) <= FAMILIES, "unexpected legacy spawn set")
    legacy = {(tuple(row["pos"]), row["yaw"]) for row in before["player_starts"]}
    require(legacy and len(legacy) == len(before["player_starts"]) and legacy <= source.keys(),
            "legacy position or facing missing from source")
    require(len({source[k] for k in legacy}) == len(legacy), "distinct legacy starts would collapse")
    seen, used = set(), set()
    for row in before["objects"]:
        fields = row.get("set") or {}
        label = fields.get(LABEL)
        if row.get("tag") != START:
            require(label not in retired and label not in moved and label != NONE
                    and not h2_spawns.is_respawn(row.get("tag")),
                    "legacy label or tag belongs to a different object")
            continue
        pos, yaw = row["pos"], row["rot"][1]
        key = tuple(pos), yaw
        require(key in legacy and row == scenery(START, pos, yaw, label, FLAGS in fields), "nonstandard legacy start")
        seen.add(key)
        if label in retired or label == NONE:
            require((FLAGS in fields) == (label in retired), "unexpected legacy spawn visibility")
            used.add(label)
        else:
            require(label in {"ctf_spawn_" + t for t in teams[source[key]]}, "lost a team's respawn")
    require(seen == legacy and retired <= used, "legacy start or filter has no matching point")
    for row in after["objects"]:
        fields = row.get("set") or {}
        require(fields.get(LABEL) not in moved, "pickup label on unrelated object")
        if fields.get(LABEL) in used and row.get("tag") != respawn:
            # Scored neutral respawns were checked above. Allow the CTF return plane too.
            require(fields[LABEL] == NONE and row.get("tag") == r"objects\multi\ctf\flag_stand"
                    and fields.get(TEAM) == "eighth party" and fields.get("multiplayer data.spawn order") == "101"
                    and fields.get(FLAGS) == "0x4" and fields.get("multiplayer data.boundary shape") == "box",
                    "retired spawn label reused by another object")

    covered = {("team", label, "neutral") for label in used}
    covered.update(("label", label) for label in used)
    if retired and not new_sets:
        covered.add(("level", "spawn_sets"))
    return covered
