"""What a map pack lacks that the release it replaces has.

    python tools/level/release_loss.py <old.mjolnir> <new.mjolnir>

For a migration from legacy Halo 2 start labels, add --h2-conversion DIR
to compare the candidate against the completed conversion's MCC placement,
spawn zones and BSP transform. Leave it off to see the raw label losses.

Add --h2-decals DIR to check the candidate's scenario decals against a
fresh Halo 2 conversion (staging/, scene.gltf and its buffers, and the
BSP transform). This catches a stale conversion even when both packs have
the same bug. It checks the transforms and texture references in the level.
Check the actual cooked pictures in game.

For Halo 2 Assault, use --h2-assault DIR with the matching conversion to
check scenario marker positions, scoring boundaries and HUD points even
when both releases have the old flag stands. Check the bake in game too.
Use --h2-neutral DIR to include both neutral modes in the same check.

A rebuild starts from a conversion, and a map's later work may have gone into
its published pack alone: its King, Oddball and Race placements, its scripted
devices, a custom vehicle. Such a rebuild packs without them and nothing says
so. The 2026-11-18 rebuild shipped eleven maps without three game types, and
Yoyorast without its gates, buttons, Mongooses and script.

This compares kinds, not counts: a release may place fewer of something, but
when the old release has a kind of thing and the new one has none, that kind
is named. The kinds:

- a game type in `modes`;
- a top-level key of the level file, or a key of its `blam` (the bake's lanes:
  `script`, `trigger_volumes`, `object_names`, ...);
- a group of `blam.objects` (`machines`, `controls`, `crates`), a Megalo label
  among them (`koth_hill`), and a team a label's objects stand on (health
  pack spots on the eighth team);
- each Halo 2 Assault or neutral objective marker's reserved order and HUD data;
- a vehicle's own tag;
- a type of weapon or pickup placed (`battle_rifle`: a rebuild through a
  stale tag map turns a map's battle rifles back into assault rifles), and
  pickups placed in some game types only. A type a random item spot can draw
  is placed too, when the level has a spot of its group (an object labelled
  `random_item` whose spawn order is the group's `order`): a rebuild that
  turns a fixed pickup into such a spot has not lost it, nor its limit to
  some game types when the group is `limited` as the pickup was;
- a file under `map/` (`map/vehicle_sounds.json`), or a folder of them;
- a family of containers: `MJOLNIRMACH`, `MJOLNIRVMESH`, ... (a container's
  name less its chunk number and the map's code).

Nothing here is a map's name or a tag's: whatever the old release holds is
what the new one is asked for. Exits 1 when something is lost.
"""
import argparse
import json
from pathlib import Path
import re
import sys
import zipfile

LABEL = "multiplayer data.megalo label"
TEAM = "multiplayer data.owner team"
ORDER = "multiplayer data.spawn order"
RANDOM_ITEM_LABEL = "random_item"   # gen_ce_level.py
# A shipped level names its bots only when they are its own; the squads a
# pack plays are in map/bots.json, which is a file like any other here.
UNCOMPARED_BLAM = {"bots"}


def family(member):
    """A container's family: `content/pakchunk986-MJOLNIRMACH-YOY-0C_P.utoc`
    is MJOLNIRMACH. None for a member that is no container."""
    m = re.match(r"(?:content/)?pakchunk\d+-([A-Za-z0-9]+)[-_].*\.(?:utoc|ucas)$", member)
    return m.group(1) if m else None


def map_entry(member):
    """A `map/` member as the file it is, or the folder it is in."""
    if not member.startswith("map/"):
        return None
    rest = member[len("map/"):]
    return f"map/{rest.split('/', 1)[0]}/" if "/" in rest else member


def kinds(names, level):
    """Every kind of thing a release holds, as {kind: a phrase for it}."""
    out = {}
    for mode in level.get("modes") or []:
        out[("mode", mode)] = f"the game type {mode}"
    for key in level:
        out[("level", key)] = f"`{key}` in the level file"
    if level.get("game") == "halo2":
        import h2_assault
        out.update(h2_assault.kinds(level))
    blam = level.get("blam") or {}
    for key in blam:
        if key not in UNCOMPARED_BLAM:
            out[("blam", key)] = f"`blam.{key}`"
    for o in blam.get("objects") or []:
        group = o.get("group")
        if group:
            out[("group", group)] = f"{group} in `blam.objects`"
        label = (o.get("set") or {}).get(LABEL)
        if label:
            out[("label", label)] = f"objects labelled {label}"
            team = (o.get("set") or {}).get(TEAM)
            if team:
                out[("team", label, team)] = f"{label} objects on the team `{team}`"
    for v in blam.get("vehicles") or []:
        if v.get("tag"):
            out[("vehicle", v["tag"])] = f"the vehicle {v['tag']}"
    for lane, what in (("weapons", "weapon"), ("equipment", "pickup")):
        for row in blam.get(lane) or []:
            kind = row.get("type") or row.get("tag")
            if kind:
                out[(lane, kind)] = f"the {what} {kind}"
            if (row.get("set") or {}).get(LABEL):
                out[("limited", lane)] = f"{lane} placed in some game types only"
    # A random item group places its items only where a spot draws from it.
    spots = {str((o.get("set") or {}).get(ORDER)) for o in blam.get("objects") or []
             if (o.get("set") or {}).get(LABEL) == RANDOM_ITEM_LABEL}
    for group in level.get("random_items") or []:
        if str(group.get("order")) not in spots:
            continue
        for item in group.get("items") or []:
            lane = item.get("section")
            if lane in ("weapons", "equipment") and item.get("type"):
                out[(lane, item["type"])] = f"the {'weapon' if lane == 'weapons' else 'pickup'} {item['type']}"
                if group.get("limited"):
                    out[("limited", lane)] = f"{lane} placed in some game types only"
    for name in names:
        entry = map_entry(name)
        if entry:
            out[("file", entry)] = entry
        fam = family(name)
        if fam:
            out[("containers", fam)] = f"{fam} containers"
    return out


def lost(old_names, old_level, new_names, new_level, *, h2_conversion=None):
    """What the new release has none of and the old one has, as phrases."""
    old, new = kinds(old_names, old_level), kinds(new_names, new_level)
    # A label with no objects left is one loss, not one per team it stood on.
    gone = {k for k in old if k not in new}
    gone = {k for k in gone if not (k[0] == "team" and ("label", k[1]) in gone)}
    errors = []
    if h2_conversion is not None:
        from h2_spawn_migration import migration

        try:
            gone -= migration(h2_conversion, old_level, new_level, new_names)
        except (OSError, KeyError, TypeError, ValueError, IndexError, ArithmeticError) as exc:
            # Keep the original losses as well as the reason the proof failed.
            errors.append(f"Halo 2 spawn migration failed: {exc}")
    return errors + sorted(old[k] for k in gone)


def pack(path):
    """A pack's member names and its level file."""
    with zipfile.ZipFile(path) as z:
        return z.namelist(), json.loads(z.read("map/level.json"))


def h2_decal_updates(root, level):
    """Match by placement ID. Return only the stale transform fields on each quad.

    Validate the entire set, including the pictures, before handing back any edits.
    A matching pose gets an empty dict so we can count and preserve it.
    """
    from gen_ce_level import decal_decor, h2_decal_warning
    from b30_collision import rotator_matrix
    import numpy as np

    root = Path(root)
    stage = root / "staging"
    manifest = json.loads((stage / "manifest.json").read_bytes())
    name = manifest["map_name"]
    if not (re.fullmatch(r"[A-Za-z0-9_]+", name) and name == level["name"]
            and manifest["source"] == "halo2_mcc" and manifest["game"] == level["game"] == "halo2"):
        raise ValueError("expected the matching Halo 2 MCC conversion")
    placement = json.loads((stage / "placement.json").read_bytes())
    if len(placement["decals"]) != manifest["placements"]["decals"]:
        raise ValueError("incomplete Halo 2 decal staging")
    warning = h2_decal_warning(placement)
    if warning:
        raise ValueError(warning)

    # Use the same scene as the converter. A placement without a nearby
    # surface can be omitted, so compare by placement ID, not list position.
    scene = root / "scene.gltf"
    if not scene.is_file():
        raise ValueError("expected scene.gltf in the conversion directory")
    delta = json.loads((root / f"{name}.sbsp.transform.json").read_bytes())["delta"]
    if len(delta) != 3 or not np.isfinite(delta).all():
        raise ValueError("expected three finite BSP offsets")
    drawn = decal_decor(placement, scene, "/Textures", delta)
    actual = {}
    updates = {}
    for item in level.get("decor") or []:
        if not isinstance(item, dict) or not str(item.get("id", "")).startswith("h2_decal_"):
            continue
        key = item["id"]
        if key in actual:
            raise ValueError(f"duplicate decal {key}")
        actual[key] = item
    for expected in drawn:
        key = expected["id"]
        item = actual.pop(key, None)
        if item is None:
            raise ValueError(f"missing decal {key}")
        if item.get("mesh") != expected["mesh"]:
            raise ValueError(f"{key} needs the decal quad")
        for field in ("scale", "pos", "rot"):
            for quad in (item, expected):
                value = quad.get(field)
                if not isinstance(value, list) or len(value) != 3 or not np.isfinite(value).all():
                    raise ValueError(f"{key} needs three finite values for {field}")
        edits = {field: expected[field] for field in ("scale", "pos") if item[field] != expected[field]}
        # The same pose can have different Euler angles, e.g. at a vertical wall.
        actual_axes = rotator_matrix(*item["rot"])
        expected_axes = rotator_matrix(*expected["rot"])
        if not np.allclose(actual_axes, expected_axes, atol=1e-6, rtol=0):
            edits["rot"] = expected["rot"]
        # Remaster materials change the mount and slot but retain the texture name.
        texture = expected["materials"][0]["textures"]["Map0"].rsplit("/", 1)[-1]
        first = (item.get("materials") or [{}])[0]
        slots = first.get("textures") or {}
        if not any(str(slots.get(slot, "")).rsplit("/", 1)[-1] == texture for slot in ("Map0", "Base")):
            raise ValueError(f"{key} needs texture {texture}")
        updates[key] = edits
    if actual:
        raise ValueError(f"unexpected decal {next(iter(actual))}")
    return updates


def check_h2_decals(root, level):
    """Check the packed quads independently of the conversion's level JSON."""
    updates = h2_decal_updates(root, level)
    for key, edits in updates.items():
        if edits:
            field = next(iter(edits))
            what = "rotation" if field == "rot" else field
            raise ValueError(f"{key} has the wrong {what}, expected {edits[field]}")
    return len(updates)


def check_h2_assault(root, level, *, neutral=False):
    """Compare the shipped level with the MCC flags and BSP transform."""
    import h2_assault
    return h2_assault.check(level, *h2_assault.expected(root, level, neutral=neutral))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old")
    parser.add_argument("new")
    parser.add_argument("--h2-conversion", metavar="DIR", help="verify a migration to Halo 2 spawn zones")
    parser.add_argument("--h2-decals", metavar="DIR", help="check projected decals against a fresh Halo 2 conversion")
    h2 = parser.add_mutually_exclusive_group()
    h2.add_argument("--h2-assault", metavar="DIR", help="check Assault points against a fresh Halo 2 conversion")
    h2.add_argument("--h2-neutral", metavar="DIR", help="check Assault and neutral points, HUD and neutral modes")
    args = parser.parse_args()
    candidate = pack(args.new)
    missing = lost(*pack(args.old), *candidate, h2_conversion=args.h2_conversion)
    if args.h2_assault or args.h2_neutral:
        what = "Assault and neutral" if args.h2_neutral else "Assault"
        try:
            count = check_h2_assault(args.h2_neutral or args.h2_assault, candidate[1], neutral=bool(args.h2_neutral))
        except (OSError, KeyError, TypeError, ValueError, IndexError, ArithmeticError, AttributeError) as exc:
            missing.append(f"Halo 2 {what} check failed: {exc}")
        else:
            print(f"verified {count} Halo 2 {what} markers and their HUD data")
    if args.h2_decals:
        try:
            count = check_h2_decals(args.h2_decals, candidate[1])
        except (OSError, KeyError, TypeError, ValueError, IndexError, ArithmeticError, AttributeError) as exc:
            missing.append(f"Halo 2 decal check failed: {exc}")
        else:
            print(f"verified {count} projected Halo 2 {'decal' if count == 1 else 'decals'}")
    for line in missing:
        print(f"lost: {line}")
    if missing:
        sys.exit(1)
    if args.h2_conversion:
        print("verified Halo 2 player starts and zone scores")
    print("nothing lost")


if __name__ == "__main__":
    main()
