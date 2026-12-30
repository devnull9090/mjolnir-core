"""Keep one fresh Halo 2 conversion through a configured remaster and its pack.

Use an isolated --work tree. Put any previous redrawn PNGs in
<work>/<CODE>/redrawn first. Keep H2_RETAIN_PROPS and H2_REMOVED_PROPS
from the conversion for the first upgrade of an old loose-prop recipe.
The marker is private build metadata. It never goes in a map pack.
"""
import json
import math
import os
from pathlib import Path
import re

from h2_retained_props import previous_crates, verify_positions
from owned_map_cook import digest

MARKER = "h2-remaster.json"


def read(path):
    try:
        return json.loads(path.read_bytes())
    except (OSError, ValueError) as exc:
        raise SystemExit(f"Cannot read {path}: {exc}") from exc


def check_device_groups(code, placement, level):
    """Return the doors and controls verified against each scenario group."""
    staged = placement.get("device_groups") or []
    groups = {g["name"]: g for g in level["blam"].get("device_groups") or []}
    objects = level["blam"]["objects"]
    members = {}
    for i, entry in enumerate(placement["entries"]):
        if not entry.get("h2_door") and entry.get("tag_class") != "ctrl":
            continue
        device = entry.get("h2_device") or {}
        index = device.get("position_group", -1)
        if index < 0:
            continue
        own = (entry.get("device_groups") or {}).get("position") or {}
        group = staged[index] if index < len(staged) else {}
        name = group.get("name")
        if (not name or own.get("name") != name or device.get("position_group_name") != name
                or "flags" not in group or group["flags"] != own.get("flags")
                or "initial_value" not in group or group["initial_value"] != own.get("initial")
                or groups.get(name) != group):
            raise SystemExit(f"{code}: stale device group at placement {i}. Restage the MCC map and its doors together")
        kind = "controls" if entry.get("tag_class") == "ctrl" else "machines"
        if not any(o.get("group") == kind and o.get("position_group") == name for o in objects):
            raise SystemExit(f"{code}: missing {kind} for device group {name}")
        members.setdefault(name, []).append(entry)
    return members


def repeatable_groups(code, members, level, names):
    """Keep a remaster's repeatable keypads without changing the source scenario."""
    if not isinstance(names, list) or not names or not all(isinstance(n, str) and n for n in names):
        raise SystemExit(f"{code}: repeatable_toggles must list position group names")
    for name in names:
        entries = members.get(name, [])
        controls = [e["h2_device"].get("control") or {} for e in entries if e.get("tag_class") == "ctrl"]
        if (not any(e.get("h2_door") for e in entries) or not controls
                or any(c.get("type") != 0 or c.get("trigger") != 0 for c in controls)):
            raise SystemExit(f"{code}: repeatable_toggles needs a door and player toggle on {name!r}")
    # Only bit 0 prevents a second press. Preserve the starting value and every
    # other flag, including those of groups used by scripts or one-way switches.
    return [dict(g, flags=g["flags"] & ~1) if g["name"] in names else g
            for g in level["blam"]["device_groups"]]


def check_assembly(code, recipe, level, output):
    """Do not let stale remaster inputs replace gameplay at the pack step."""
    for key in ("player_starts", "device_groups", "objects", "weapons", "equipment", "named_locations"):
        expected = level["blam"].get(key)
        if key == "device_groups":
            expected = recipe.get("baked_device_groups", expected)
        if output["blam"].get(key) != expected:
            raise SystemExit(f"{code}: assembled {key} differs from the fresh conversion")
    for key in ("starting_equipment", "markers", "doors", "vehicle_sets", "scenario_scripts"):
        if output.get(key) != level.get(key):
            raise SystemExit(f"{code}: assembled {key} differs from the fresh conversion")
    # Repainting a mesh can change its materials, never its owner or transform.
    def visual_owners(entries):
        return [{k: v for k, v in row.items() if k != "materials"} for row in entries or []]

    for key in ("gears", "dress"):
        if visual_owners(output.get(key)) != visual_owners(level.get(key)):
            raise SystemExit(f"{code}: assembled {key} no longer matches the fresh conversion")
    vehicles = level["blam"].get("vehicles") or []
    actual = output["blam"].get("vehicles") or []
    if len(actual) != len(vehicles):
        raise SystemExit(f"{code}: assembled vehicle count differs from the fresh conversion")
    moves = recipe.get("vehicle_moves") or {}
    for source, placed in zip(vehicles, actual):
        label = (source.get("set") or {}).get("multiplayer data.megalo label")
        move = moves.get(label, source["pos"])
        pos = move["pos"] if isinstance(move, dict) else move
        if placed.get("pos") != pos or placed.get("type") != source.get("type"):
            raise SystemExit(f"{code}: incorrect remastered vehicle {label}")
    if recipe.get("lumen_chunks") and not (output.get("lumen_cells") or {}).get("cells"):
        raise SystemExit(f"{code}: assembled level has no generated Lumen cells")


def container_stems(code, level, conv):
    """The fresh door actors, machines, controls and respawn scenery ship together."""
    stems = {conv / f"pakchunk986-MJOLNIRMESH-{code}_P"}
    machines = conv / "machines"
    if any(o.get("tag", "").endswith("\\player_respawn") for o in level["blam"]["objects"]):
        stems.add(machines / f"pakchunk986-MJOLNIRMACH-{code}-RESPAWN_P")
    if level.get("gears"):
        stems.add(machines / f"pakchunk987-MJOLNIRGEAR-{code}_P")
    for door in level.get("doors") or []:
        for owner in (door.get("machines") or []) + [door.get("sim_control") or {}]:
            stems.update(machines / (stem + "_P") for stem in owner.get("containers") or [])
    for ext in (".utoc", ".ucas"):
        stems.update(path.with_suffix("") for path in machines.glob("pakchunk*" + ext))
    return stems


def coast_water_cm(recipe, manifest, level, transform):
    """Use the BSP height only for a remaster that already owns a coast.

    Ground capture reads the original scene coordinates. Leave translated
    builds, multiple possible surfaces and bitmap-clipped harbours to their
    existing recipes until their capture and clipping are supported.
    """
    coast = (recipe.get("flux") or {}).get("coast") or {}
    if recipe.get("sea") is False or coast.get("water") is None:
        return None
    bsps = manifest.get("bsps") or []
    if manifest.get("source") != "halo2_mcc" or len(bsps) != 1:
        return None
    seas = bsps[0].get("open_seas") or []
    if len(seas) != 1:
        return None
    sea = seas[0]
    mask = sea.get("shoreline") or {}
    if mask.get("kind") != "water_edge_blend" or not mask.get("shaders"):
        return None
    height, fov = sea.get("height"), sea.get("fov_radians")
    if (not sea.get("shader") or sea.get("units") != "halo_wu"
            or type(height) not in (int, float) or not math.isfinite(height)
            or type(fov) not in (int, float) or not 0 < fov < math.pi):
        return None
    origin = (level.get("canvas") or {}).get("origin", [0, 0, 0])
    if origin != [0, 0, 0] or read(transform).get("delta") != [0, 0, 0]:
        return None
    return round(height * 304.8, 1)


def bind(code, recipe, work, conversion=None, *, packing=False):
    """Select a conversion once, then reuse it across --stages and packing."""
    if "baked_device_groups" in recipe:
        raise SystemExit(f"{code}: baked_device_groups is derived from staging. Use repeatable_toggles")
    folder = Path(work) / code
    marker = folder / MARKER
    saved = read(marker) if marker.is_file() else None
    if not conversion and saved is None:
        if not recipe.get("map_mesh_chunk") and (folder / "owned-cook.json").is_file():
            raise SystemExit(f"{code}: missing {marker} for the map-owned cook")
        return recipe
    if not recipe.get("conversion_containers") or recipe.get("indoor"):
        raise SystemExit(f"{code}: --conversion needs a configured outdoor Halo 2 remaster")
    if saved is None and folder.exists() and any(f.name != "redrawn" for f in folder.iterdir()):
        raise SystemExit(f"{code}: choose a fresh --work directory to avoid mixing remaster bakes")
    conv = Path(conversion or saved["conversion"]).resolve()
    stage = conv / "staging"
    manifest = read(stage / "manifest.json")
    level = read(conv / recipe["level"])
    name = manifest.get("map_name")
    if (manifest.get("source") != "halo2_mcc" or level.get("game") != "halo2"
            or not name or name != level.get("name") or recipe["sbsp"] != name + ".sbsp"
            or read(conv / "materials.spec.json").get("root") != f"/Game/MJOLNIR/Maps/{code}"):
        raise SystemExit(f"{code}: conversion, staging, map and code must match")
    if not level.get("starting_equipment") or not level["blam"].get("player_starts"):
        raise SystemExit(f"{code}: missing the fresh starting kit or player starts")
    if recipe.get("doors") and not level.get("doors"):
        raise SystemExit(f"{code}: fresh level has no replacement for the old doors")
    placement = read(stage / "placement.json")
    members = check_device_groups(code, placement, level)
    plan = read(conv / "props/plan.json")
    redrawn = {f.stem: f for f in (folder / "redrawn").glob("*.png") if not f.name.endswith(".raw.png")}
    if saved is None and recipe.get("physics_props"):
        # Matching a new plan to itself cannot detect lost legacy crates.
        previous = os.environ.get("H2_RETAIN_PROPS")
        if not previous:
            raise SystemExit(f"{code}: set H2_RETAIN_PROPS to the released level.json as for the conversion")
        crates = previous_crates(stage, previous, code)
        delta = read(conv / (recipe["sbsp"] + ".transform.json"))["delta"]
        verify_positions(crates, plan["types"], placement["entries"], code,
                         os.environ.get("H2_REMOVED_PROPS"), delta)
        if recipe.get("redrawn"):
            prefix = f"/Game/MJOLNIR/Landscape/{recipe['landscape']}/Up/"
            names = set(re.findall(re.escape(prefix) + r'([^./"]+)\.', json.dumps(read(Path(previous)))))
            if names - redrawn.keys():
                raise SystemExit(f"{code}: missing redrawn PNGs in {folder / 'redrawn'}: "
                                 + ", ".join(sorted(names - redrawn.keys())))
    # Keep the map's lighting, terrain, swaps, weather and vehicle corrections.
    # The conversion already includes today's doors, netgame and prop meshes.
    overrides = {"base_level", "netgame_level", "scene", "physics_props", "extra_decor",
                 "doors", "mesh_container", "parity_staging"}
    m = {k: v for k, v in recipe.items() if k not in overrides}
    # New cliffs, shells and Lumen cells travel with this map. A partial
    # rebuild must never replace the other maps' shared CETrial chunk.
    m.update(conversion=str(conv), map_mesh_chunk=True, retain_conversion_packages=True)
    if "repeatable_toggles" in m:
        m["baked_device_groups"] = repeatable_groups(code, members, level, m["repeatable_toggles"])
    if m.get("hub"):
        # Released outdoor remasters predate the giant-map density cap.
        # Matching ground includes distant cliffs outside the playable area.
        m.setdefault("foliage_max_ground_area", 0.0)
    if not m.get("collision_hulls"):
        hulls = (Path(work) / "hulls").resolve()
        hulls.mkdir(parents=True, exist_ok=True)
        m["collision_hulls"] = str(hulls)
    if m.get("h2_staging"):
        m["h2_staging"] = str(stage)
    if m.get("h2_map") and not Path(m["h2_map"]).is_file():
        raise SystemExit(f"{code}: scenario lights need the MCC map at {m['h2_map']}")

    transform = conv / (recipe["sbsp"] + ".transform.json")
    files = [conv / recipe["level"], stage / "placement.json", conv / "props/plan.json",
             conv / "machines/machines.json", conv / "terrain.json", conv / "materials.spec.json",
             transform]
    water = coast_water_cm(m, manifest, level, transform)
    if water is not None:
        flux = m["flux"]
        m["flux"] = {**flux, "coast": {**flux["coast"], "water": water}}
        files.append(stage / "manifest.json")
    for stem in container_stems(code, level, conv):
        files.extend(stem.with_suffix(ext) for ext in (".utoc", ".ucas"))
    for path in files:
        if not path.is_file() or not path.stat().st_size:
            raise SystemExit(f"{code}: missing conversion input {path}")
    current = {"conversion": str(conv), "recipe": m,
               "inputs": {str(f.relative_to(conv)): digest(f) for f in sorted(files)},
               "redrawn": {name: digest(f) for name, f in redrawn.items()}}
    if saved is None:
        folder.mkdir(parents=True, exist_ok=True)
        marker.write_text(json.dumps(current, indent=1), encoding="utf-8")
    elif current != saved:
        raise SystemExit(f"{code}: changed remaster inputs. Use a fresh --work directory")
    if packing:
        assembled = read(folder / "level.json")
        check_assembly(code, m, level, assembled)
        if water is not None and ((assembled.get("flux") or {}).get("coast") or {}).get("water") != water:
            raise SystemExit(f"{code}: assembled coast differs from the staged sea height")
    print(f"  {code}: remaster from {conv} with generated meshes in the map's own cook")
    return m
