"""Generate a level file for any classic CE map from its halo2ue export.

    python tools/level/gen_ce_level.py <staging dir> <transform.json> <out.level.json>
        [--name NAME] [--title TITLE] [--terrain terrain.json]

`transform.json` is what `mjolnir level collision` writes beside the converted
BSP: the CE-to-canvas offset, the canvas and its BSP index, and the terrain's
box in canvas space. Everything placed here moves by that same offset, so the
starts, vehicles and pickups land on the converted collision.

Player starts, vehicles, pickups and netgame markers come from the staging
export's placement.json. CE tags map to level-file types through
defs/level/ce-tag-map.json (a vehicle it does not list, through its CE
vehicle type); the first candidate the game has a type for
(defs/level/palette-map.json; the bake adds what the canvas palette lacks)
wins, and what cannot be placed is reported.

`--terrain` names a JSON object for the terrain mesh decor entry (`mesh`,
`pos`, `scale`, `materials`), as mesh_rewrite reports it
(docs/ue_mesh_write.md). Without it the map has collision but no terrain
visuals, which is enough to test a conversion by standing on it.
"""
import argparse
import collections
import glob
import json
import math
import os
import re
import struct
import sys

from add_named_locations import staged_named_locations, to_ue_from
from ce_objectives import (CAPTURE_RADIUS, H2_NEUTRAL_MODES, H2_TELEPORTER_RADIUS,
                           LEGACY_PAD_RADIUS, MARKER_TEAM, h2_ctf_points,
                           h2_fall_markers, hill_flags_for,
                           objective_objects, race_list, write_hills)
from h2_sound_events import event_group, sound_lift
from import_skinned_anims import build_skinned_plan
from vfx_niagara_map import build_niagara_manifest

ROOT = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", ".."))
TAG_MAP = os.path.join(ROOT, "defs", "level", "ce-tag-map.json")
# Halo 2 stagings (mjolnir cache stage) name Halo 2 tag paths.
H2_TAG_MAP = os.path.join(ROOT, "defs", "level", "h2-tag-map.json")
H3_TAG_MAP = os.path.join(ROOT, "defs", "level", "h3-tag-map.json")
REACH_TAG_MAP = os.path.join(ROOT, "defs", "level", "reach-tag-map.json")
H4_TAG_MAP = os.path.join(ROOT, "defs", "level", "h4-tag-map.json")
PALETTE_MAP = os.path.join(ROOT, "defs", "level", "palette-map.json")

# Per canvas: the blank level whose environment and clear list strip the
# mission to bare geometry, and the host BSP's shipped world box, which the
# widened box keeps covering (Halo wu).
CANVASES = {
    "B40": {
        "blank": os.path.join(ROOT, "examples", "levels", "blank_b40.level.json"),
        "shipped_z": (-265.2, 111.35),
    },
}

# Spawn sets (#360). Each CE start lists the game types that spawn
# players at it; a family is the game types that share a set of starts
# (MJOLNIRLevelLoader's vehicle_sets.lua maps each game type to one). Starts
# no family serves are not placed. Halo 2 uses its own spawn zones (#672).
CTF_FAMILY = "ctf"
NONCTF_FAMILIES = ("slayer", "oddball", "king", "race")
# Halo 2 has Juggernaut starts of its own; CE's Juggernaut is an Oddball ball
# type, so on a CE map it spawns where Oddball does.
H2_NONCTF_FAMILIES = NONCTF_FAMILIES + ("juggernaut",)
START_FAMILIES = {"Ctf": ("ctf",), "Slayer": ("slayer",), "Oddball": ("oddball",), "King": ("king",),
                  "Race": ("race",), "Juggernaut": ("juggernaut",)}
# A start hidden unless the variant has an object filter on its label: the
# loader adds the filters for the match's game type (`spawn_sets`).
SPAWN_SET_LABEL = "spawn_set_{}"
SPAWN_SET_POOL = 16   # `mjolnir megalo write --vehicle-label-pool` writes this many

# scenario_vehicle "multiplayer spawn flags": bits 0-3 make a vehicle part
# of Slayer's, CTF's, King's and Oddball's default set; bits 8-11 only allow
# it in a custom set. Most of a CE map's Ghosts, Banshees, Scorpions and
# rocket Warthogs are custom-set only (0xf00), so a default set leaves big
# maps nearly empty. "all" places every vehicle, as CE's "all vehicles"
# custom sets do; no stock map stacks two on one spot (the closest pair,
# Infinity's, is 1.4 wu apart).
VEHICLE_SETS = {"slayer": 1 << 0, "ctf": 1 << 1, "king": 1 << 2, "oddball": 1 << 3, "all": 0xfff}

# CE's vehicle sets per game type, decided when the match starts (docs/
# ce_map_conversion.md, "Vehicle sets"). Every vehicle is placed with the
# spawn flag "hide unless megalo required" and a Megalo label,
# `ce_<type>_<rank>`, which its counterpart on the other team shares: the
# simulation places it only if the game variant has an object filter on the
# label, with a team constraint when the two teams' sets differ (the owner
# team is CE's team index). The variant holds at most 16 filters, so a label
# per vehicle did not fit (Death Island's Slayer set alone is 16). Within a
# team, a type's vehicles rank by how many game types they are default in,
# so CE's (symmetric) default sets take few labels. The level's
# `vehicle_sets` lists every vehicle with its label, team and CE's default
# and allowed game types, and MJOLNIRLevelLoader adds the filters for the
# host's vehicle settings (default: the game type's CE default set). The
# type is CE's vehicle set category: a rocket Warthog stays "rwarthog"
# though it spawns as the chaingun Warthog (VEHICLE_VARIANTS).
VEHICLE_SET_TYPES = (("rwarthog", "rwarthog"), ("rocket", "rwarthog"), ("warthog", "warthog"),
                     ("scorpion", "scorpion"), ("ghost", "ghost"), ("banshee", "banshee"),
                     ("wraith", "wraith"), ("scarab", "wraith"),
                     ("pelican", "banshee"), ("seraph", "banshee"),
                     ("hornet", "hornet"),
                     ("brute_chopper", "brute_chopper"), ("chopper", "brute_chopper"),
                     ("falcon", "falcon"), ("revenant", "revenant"),
                     ("mantis", "mantis"), ("shade", "shade"), ("turret", "turret"))
# A custom map's aircraft (human_plane: Coldsnap's fighter-bombers, the
# community Pelicans) spawn as Banshees, so they count as Banshees.
CE_VEHICLE_TYPE_SETS = {"human_jeep": "warthog", "human_tank": "scorpion", "alien_scout": "ghost",
                        "alien_fighter": "banshee", "human_plane": "banshee", "alien_turret": "turret",
                        "human_turret": "turret", "turret": "turret"}
CE_TEAMS = {0: "red", 1: "blue"}
CE_OWNER_TEAMS = {"red": "defender", "blue": "attacker"}   # scenario owner team 0 and 1
# Megalo's fixed label pool is smaller than the loader's custom vehicle menu.
# Keep the menu type on the set, but rank all remaining types together in "other".
VEHICLE_LABEL_TYPES = frozenset(("warthog", "rwarthog", "scorpion", "ghost", "banshee", "turret", "other"))
VEHICLE_SET_RANKS = 10   # crates/blam-cli megalo.rs: labels in the variants' pool
HIDE_UNLESS_REQUIRED = "0x4"   # scenario multiplayer data spawn flags bit 2
# Staging from before halo2ue read the spawn flags: every game type, both ways.
ALL_GAME_TYPES = 0x0F0F

# Respawn times are spread over RESPAWN_SPREAD seconds, deterministic per
# object: a flat 30 s brought every vehicle and weapon the simulation had
# not placed back in the same tick, a stall long enough on Death Island
# that the simulation reset the round every ~34 s (2026-10-08).
RESPAWN_SPREAD = 11


def vehicle_set_type(asset, ce_type):
    """CE's vehicle set category for a vehicle: by tag name, else by the
    tag's vehicle type."""
    name = asset.rsplit("/", 1)[-1].rsplit("\\", 1)[-1].lower()
    for key, kind in VEHICLE_SET_TYPES:
        if key in name:
            return kind
    return CE_VEHICLE_TYPE_SETS.get(ce_type or "", "other")


def assign_vehicle_labels(vehicle_sets, vehicles):
    """The k-th vehicle of each team shares a label, with the most common defaults first."""
    ranked = collections.defaultdict(list)
    for i, vs in enumerate(vehicle_sets):
        pool = vs["type"] if vs["type"] in VEHICLE_LABEL_TYPES else "other"
        ranked[(pool, vs["team"])].append(i)
    for (pool, _team), members in ranked.items():
        members.sort(key=lambda i: (-bin(vehicle_sets[i]["default"]).count("1"), -vehicle_sets[i]["default"],
                                    -vehicle_sets[i]["allowed"], i))
        for rank, i in enumerate(members, 1):
            label = f"ce_{pool}_{min(rank, VEHICLE_SET_RANKS)}"
            vehicle_sets[i]["label"] = label
            vehicles[i]["set"]["multiplayer data.megalo label"] = label


def spread(seconds, k):
    """A respawn time spread by placement: `seconds` plus 0..RESPAWN_SPREAD-1."""
    return seconds + (k * 7) % RESPAWN_SPREAD

# Vehicles that are a model variant of a Campaign Evolved one, by source tag
# and the variant its vehicle collection names (staged_variant; None in CE,
# whose rocket Warthog is a tag of its own). Empty for now, so all of them
# spawn as the default:
# - The rocket Warthog would be the Warthog with its "rocket" turret
#   (warthog-model variants: default, gauss, troop, rocket, ...), but that
#   turret (warthog_rocket) has no Unreal actor Blueprint, so its gun was
#   invisible and its gunner vanished (playtest, 2026-10-03). Halo 2's gauss
#   Warthog (Containment, Headlong, Terminal, Zanzibar) has the same trouble:
#   warthog_gauss names no Blueprint either. The real fix points their tag
#   wrappers at the chaingun turret's Blueprint (crates/ue-asset tagwrap).
# - Halo 2's multiplayer Scorpion has a cannon of its own, and its multiplayer
#   Wraith a mortar of its own and no side guns. This game's Scorpion and Wraith models have no
#   such variant (the default, the destroyed ones and a Scorpion for
#   cinematics), so nothing stands in for either.
# The mapping code below stays so the variants can come back:
#   ("vehicles/rwarthog/rwarthog", None): "rocket"
#   ("objects/vehicles/warthog/warthog", "gauss"): "gauss"
VEHICLE_VARIANTS = {}


def staged_variant(e):
    """The model variant a vehicle placement's collection names for it, or
    None. Only Halo 2's vehicle collections name one: Containment's Warthogs
    are the `gauss` variant of the tag Coagulation places as `default`."""
    return next((p["variant"] for p in e.get("collection_permutations") or []
                 if p.get("variant") and p.get("asset") == e.get("asset")), None)

# The bake creates every placed object "at rest" (placement flag 0x20). This
# override clears it, so an object placed above the floor falls into place
# instead of hanging where it was put. On weapons and equipment the flag
# that stays marks a levitating pickup: MJOLNIR Lobby makes its map variant
# entry Fixed, so it floats where it was put (native/lobby/levitate_core.h).
NOT_AT_REST = {"object data.placement flags": "0x0"}


def pickup_flags(levitate):
    """The placement-flags override a weapon or equipment placement takes. A
    levitating pickup keeps the at-rest flag, which MJOLNIR Lobby reads as
    "hold it here"; every other one clears it and falls into place."""
    return {} if levitate else dict(NOT_AT_REST)


def tilt(rot):
    """The override that gives a placement its whole staged rotation (yaw,
    pitch and roll, the radians and order the scenario's own field takes); {}
    when it has no pitch or roll. `yaw` alone stands every object upright.
    Halo 2 tilts all 65 of its floating pickups (one of Containment's battle
    rifles floats muzzle up, pitch -42 and roll -86 degrees) and some vehicles
    (Relic's Warthog 28 degrees from upright on its dune). The bake writes
    `set` after the rotation it makes from `yaw`, and the match builds the
    object's forward and up from this field."""
    if not any(round(angle, 6) for angle in rot[1:]):
        return {}
    return {"object data.rotation": "({:.6f}, {:.6f}, {:.6f})".format(*rot)}


def _norm_key(path):
    return str(path or "").replace("\\", "/").strip().lower()


def infer_weapon_role(spec, asset=""):
    """Classify an unmapped or protected CE `weap` into CU4 weapon role candidates.

    Uses staged binary metrics (`weapons.json` from `blam-cache::h1::objects`)
    plus normalized asset name tokens so community weapons and protected maps
    map onto playable CU4 equivalents instead of dropping silently.
    """
    low = _norm_key(asset)
    leaf = low.rsplit("/", 1)[-1]
    label = str((spec or {}).get("label") or "").strip().lower()
    if label in ("b", "f") or leaf in ("ball", "flag", "bomb", "c4"):
        return []
    if "c4" in leaf.split("_") or "/c4/" in low:
        return []

    spec = spec or {}
    uses_battery = bool(spec.get("uses_battery"))
    zoom = int(spec.get("zoom_levels") or 0)
    trigs = spec.get("triggers") or []
    mags = spec.get("magazines") or []
    t0 = trigs[0] if trigs else {}
    m0 = mags[0] if mags else {}
    pps = int(t0.get("projectiles_per_shot") or 1)
    rps = max(float(t0.get("rounds_per_second_upper") or 0.0), float(t0.get("rounds_per_second_lower") or 0.0))
    mag_max = int(m0.get("rounds_loaded_max") or 0)
    proj = t0.get("projectile") or {}
    init_vel = float(proj.get("initial_velocity") or 0.0)
    guided = float(proj.get("guided_angular_velocity") or 0.0)
    det_dmg = proj.get("detonation_damage") or {}
    imp_dmg = proj.get("impact_damage") or {}
    max_rad = max(float(det_dmg.get("radius_upper") or 0.0), float(imp_dmg.get("radius_upper") or 0.0))
    max_dmg = max(
        float(det_dmg.get("damage_upper_max") or 0.0),
        float(imp_dmg.get("damage_upper_max") or 0.0),
        float(det_dmg.get("damage_lower") or 0.0),
        float(imp_dmg.get("damage_lower") or 0.0),
    )

    # Melee/flag/sword check
    if "sword" in low or (not trigs and (spec.get("flags", 0) & 0x80) == 0 and label in ("es", "sw")):
        return ["energy_sword", "assault_rifle"]
    # Explicit launcher labels & explosive splash / fuel rod cannons
    if label in ("rl", "pc", "fc") or max_rad >= 1.1 or any(
        tok in low for tok in ("rocket", "rpg", "launcher", "spnkr", "flak", "fuel_rod", "fuel rod", "plasma_cannon", "brute_shot", "bruteshot")
    ):
        if uses_battery or label in ("pc", "fc") or any(tok in low for tok in ("flak", "fuel", "plasma_cannon", "cannon")):
            return ["fuel_rod_gun", "rocket_launcher"]
        return ["rocket_launcher", "assault_rifle"]
    # Guided needle launchers
    if guided > 0.35 or "needl" in low or label == "ne":
        return ["needler", "plasma_rifle", "assault_rifle"]
    # Multi-pellet shotguns
    if pps >= 4 or "shotgun" in low or label == "sg":
        return ["shotgun", "assault_rifle"]
    # Long-range precision / multi-zoom sniper & beam rifles (high dmg single-zoom excludes hitscan BRs)
    if zoom >= 2 or "sniper" in low or "beam" in low or label == "sr" or (zoom >= 1 and max_dmg >= 65.0 and not uses_battery):
        if uses_battery or "beam" in low:
            return ["beam_rifle", "sniper_rifle"]
        return ["sniper_rifle", "battle_rifle"]
    # Energy weapons using battery charge
    if uses_battery or "plasma" in low or label in ("pp", "pr"):
        if "pistol" in low or label == "pp" or (len(trigs) >= 2 and rps <= 4.0) or (rps > 0.0 and rps <= 3.0):
            return ["plasma_pistol", "plasma_rifle"]
        return ["plasma_rifle", "plasma_pistol"]
    # Flamethrower / short-range stream
    if "flame" in low or label == "ft" or (0.0 < init_vel < 0.7 and rps >= 8.0 and not uses_battery):
        return ["flamethrower"]
    # Mid-range precision rifles (battle rifle, carbine, DMR)
    if any(tok in low for tok in ("battle", "br55", "carbine", "dmr", "rifle")) and "assault" not in low and "sniper" not in low:
        return ["battle_rifle", "assault_rifle"]
    if zoom >= 1:
        if rps <= 4.5 and 0 < mag_max <= 16:
            return ["magnum", "assault_rifle"]
        return ["battle_rifle", "assault_rifle"]
    # Pistols / magnums
    if any(tok in low for tok in ("pistol", "magnum", "deagle", "revolver", "sidearm")) or label == "hp":
        return ["magnum", "assault_rifle"]
    # High-ROF compact SMGs
    if "smg" in low or (rps >= 11.0 and 30 <= mag_max <= 64 and max_dmg <= 16.0):
        return ["smg", "assault_rifle"]
    return ["assault_rifle"]


def infer_equipment_role(spec, asset=""):
    """Classify an unmapped or protected CE `eqip` into CU4 equipment roles."""
    low = _norm_key(asset)
    spec = spec or {}
    ptype = str(spec.get("powerup_type_name") or "").lower()
    if ptype == "health" or "health" in low:
        return ["health_pack"]
    if ptype == "overshield" or "shield" in low:
        return ["overshield"]
    if ptype == "active_camouflage" or "camo" in low:
        return ["active_camouflage"]
    if ptype in ("double_speed", "full_spectrum_vision"):
        return ["overshield", "active_camouflage"]
    if ptype == "grenade" or "grenade" in low:
        if spec.get("grenade_type") == 1 or "plasma" in low:
            return ["plasma_grenade"]
        return ["frag_grenade"]
    for tok, role in (
        ("sniper", "sniper_rifle_ammo"),
        ("rocket", "rocket_launcher_ammo"),
        ("shotgun", "shotgun_ammo"),
        ("needl", "needler_ammo"),
        ("pistol", "pistol_ammo"),
        ("magnum", "pistol_ammo"),
        ("battle", "battle_rifle_ammo"),
        ("br_", "battle_rifle_ammo"),
    ):
        if tok in low:
            return [role, "assault_rifle_ammo"]
    if ptype == "none" or "ammo" in low or not ptype:
        return ["assault_rifle_ammo"]
    return []


def infer_vehicle_role(spec, asset="", vehicle_type=None, vehicle_types_map=None):
    """Classify an unmapped or protected CE `vehi` into CU4 vehicle roles."""
    vtypes = vehicle_types_map or {}
    spec = spec or {}
    vtype = vehicle_type or spec.get("vehicle_type_name")
    mapped = vtypes.get(vtype) if vtype else None
    if mapped:
        return list(mapped)
    low = _norm_key(asset)
    for tok, roles in (
        ("scorpion", ["scorpion"]),
        ("tank", ["scorpion"]),
        ("wraith", ["wraith", "scorpion"]),
        ("pelican", ["pelican", "banshee"]),
        ("phantom", ["pelican", "banshee"]),
        ("seraph", ["seraph", "banshee"]),
        ("banshee", ["banshee"]),
        ("hornet", ["banshee"]),
        ("falcon", ["banshee"]),
        ("jet", ["banshee"]),
        ("ghost", ["ghost"]),
        ("spectre", ["ghost"]),
        ("turret", ["shade"]),
        ("shade", ["shade"]),
    ):
        if tok in low:
            return roles
    seats = spec.get("seats") or []
    if len(seats) >= 2 or any(s.get("is_gunner") for s in seats):
        return ["warthog"]
    return ["ghost"]

# Vehicles that start inside the floor at CE's height: Blood Gulch's
# Banshees on the base roofs and its Scorpions were thrown on their sides
# (2026-10-01). They start this many wu higher and fall into place (not
# "create at rest", which would leave them hanging there). Every other
# vehicle starts VEHICLE_LIFT_DEFAULT higher: CE places vehicles and items
# 0.001 wu over the floor, which leaves the part below their origin in it.
VEHICLE_LIFT = {"banshee": 0.3, "scorpion": 0.3}
VEHICLE_LIFT_DEFAULT = 0.05
# Ground this many wu under a vehicle's origin is what it stands on
# (leans_with_ground): Relic's Warthog is 0.19 over its dune, Containment's
# Banshees 3.1 over the floor of the shaft they span.
VEHICLE_GROUND = 0.5

# Weapons and equipment start this many wu over their CE height and fall into
# place: created at rest at CE's height, the part of a weapon below its origin
# stayed in the floor (playtest, 2026-10-03). Levitating pickups (CE's and
# Halo 2's `levitate` flag) keep the at-rest flag at CE's height, and MJOLNIR
# Lobby holds them there (#535).
ITEM_LIFT = 0.05

# On a slope, the ground under the rest of an item stands higher than the
# ground under its origin, so an item lifted only ITEM_LIFT starts partly
# inside the hill. Death Island's shotgun spawns on a 43-degree slope. Every
# time it spawned, it was under the terrain within 0.6 s, fell through the
# single-sheet ground and was deleted below the world (2026-12-02). An item
# therefore also starts higher by the most the ground rises within its
# reach: the horizontal extent of its model (the item tag's render model,
# staged as glTF) from its origin. The ground is sampled on two rings at
# ITEM_RING_DIRECTIONS bearings. Only up-facing surfaces up to the reach (a
# 45-degree rise) plus ITEM_RISE_MARGIN above the item count, so a ceiling
# or a ledge overhead never lifts it.
ITEM_RING_DIRECTIONS = 8
ITEM_RISE_MARGIN = 0.05

# The canvas's structure designs (B40's three soft-ceiling exports) carry
# Reach's soft ceilings and soft-kill volumes for the mission's own space. A
# map on a BSP of its own keeps CE's coordinates, and Danger Canyon's spawns
# sat inside one: every player was killed by the guardians a second after
# spawning (2026-10-01). The starting zone set loads none of them. (The
# runtime field's name is misspelt in the tag definitions.)
NO_CANVAS_DESIGNS = {"zone sets[0].structure design zone flags": "0x0",
                     "zone sets[0].sruntime tructure design zone flags": "0x0"}

# A scenario trimmed to the map's own BSP (blam.single_bsp) drops the rest of
# the canvas mission too: placed beside BSP 0, its crates would spawn in the
# map, and its AI, cinematics and objectives name squads, zones and objects
# the bake has already cleared; its AI hints and script point sets name its
# other BSPs by index.
CANVAS_MISSION_BLOCKS = ["crates", "device groups", "object names", "cutscene flags",
                         "cinematics", "ai objectives", "reference frames",
                         "user interface objectives block", "ai user hint data",
                         "scripting data"]

# Respawn times, in seconds, of what CE left at its default (0 on the
# placement and on its item collection), and of every vehicle. A map variant
# object with spawn time 0 never came back: Blood Gulch's Banshees, once gone,
# stayed gone. A vehicle left away from its spawn is given back after its
# abandonment time, as CE did.
DEFAULT_RESPAWN = 30
VEHICLE_ABANDONMENT = 30

WORLD_MARGIN = 5.0

# CE player starts sit exactly on the floor (Hang 'Em High's first start is
# 50.110 over a floor at 50.109). This engine's biped origin rides well above
# its feet, so a pawn spawned at floor height starts with its capsule inside a
# one-sided floor and falls out of the bottom of the map. Starts go in this far
# above their CE height and the pawn drops onto the floor.
START_LIFT = 1.0

# The menu names of the stock CE multiplayer maps, by scenario name.
STOCK_TITLES = {
    "beavercreek": "Battle Creek", "bloodgulch": "Blood Gulch", "boardingaction": "Boarding Action",
    "carousel": "Derelict", "chillout": "Chill Out", "damnation": "Damnation",
    "dangercanyon": "Danger Canyon", "deathisland": "Death Island", "gephyrophobia": "Gephyrophobia",
    "hangemhigh": "Hang 'Em High", "icefields": "Ice Fields", "infinity": "Infinity",
    "longest": "Longest", "prisoner": "Prisoner", "putput": "Chiron TL-34", "ratrace": "Rat Race",
    "sidewinder": "Sidewinder", "timberland": "Timberland", "wizard": "Wizard",
}

# The menu names of Halo 2's multiplayer maps, by scenario name: several
# differ from the file (deltatap is Sanctuary), and beavercreek is Beaver
# Creek here, not CE's Battle Creek.
# Halo 3's multiplayer maps by the name their cache files carry.
H3_TITLES = {
    "armory": "Rat's Nest", "bunkerworld": "Standoff", "chill": "Narrows", "chillout": "Cold Storage",
    "construct": "Construct", "cyberdyne": "The Pit", "deadlock": "High Ground", "descent": "Assembly",
    "docks": "Longshore", "fortress": "Citadel", "ghosttown": "Ghost Town", "guardian": "Guardian",
    "isolation": "Isolation", "lockout": "Blackout", "midship": "Heretic", "riverworld": "Valhalla",
    "salvation": "Epitaph", "sandbox": "Sandbox", "shrine": "Sandtrap", "sidewinder": "Avalanche",
    "snowbound": "Snowbound", "spacecamp": "Orbital", "warehouse": "Foundry", "zanzibar": "Last Resort",
    "s3d_edge": "Edge", "s3d_turf": "Icebox", "s3d_waterfall": "Waterfall",
}

H2_TITLES = {
    "ascension": "Ascension", "backwash": "Backwash", "beavercreek": "Beaver Creek",
    "burial_mounds": "Burial Mounds", "coagulation": "Coagulation", "colossus": "Colossus",
    "containment": "Containment", "cyclotron": "Ivory Tower", "deltatap": "Sanctuary",
    "derelict": "Desolation", "dune": "Relic", "elongation": "Elongation", "foundation": "Foundation",
    "gemini": "Gemini", "headlong": "Headlong", "highplains": "Tombstone", "lockout": "Lockout",
    "midship": "Midship", "needle": "Uplift", "street_sweeper": "District", "triplicate": "Terminal",
    "turf": "Turf", "warlock": "Warlock", "waterworks": "Waterworks", "zanzibar": "Zanzibar",
}

REACH_TITLES = {
    "20_sword_slayer": "Sword Base", "30_settlement": "Powerhouse", "35_island": "Spire",
    "45_aftship": "Zealot", "45_launch_station": "Countdown", "50_panopticon": "Boardwalk",
    "52_ivory_tower": "Reflection", "70_boneyard": "Boneyard", "condemned": "Condemned",
    "dlc_invasion": "Breakpoint", "dlc_medium": "Tempest", "dlc_slayer": "Anchor 9",
    "forge_halo": "Forge World", "trainingpreserve": "Highlands",
    "cex_beaver_creek": "Battle Canyon", "cex_damnation": "Penance", "cex_ff_halo": "Installation 04",
    "cex_hangemhigh": "High Noon", "cex_headlong": "Breakneck", "cex_prisoner": "Solitary",
    "cex_timberland": "Ridgeline", "ff10_prototype": "Overlook", "ff20_courtyard": "Courtyard",
    "ff30_waterfront": "Waterfront", "ff45_corvette": "Corvette", "ff50_park": "Beachhead",
    "ff60_airview": "Outpost", "ff60_icecave": "Glacier", "ff70_holdout": "Holdout",
    "ff_unearthed": "Unearthed",
}

H4_TITLES = {
    "ca_basin": "Ragnarok", "ca_blood_cavern": "Abandon", "ca_blood_crash": "Exile",
    "ca_canyon": "Meltdown", "ca_creeper": "Pitfall", "ca_deadlycrossing": "Longbow",
    "ca_dropoff": "Skyline", "ca_forge_bonanza": "Impact", "ca_forge_erosion": "Erosion",
    "ca_forge_ravine": "Ravine", "ca_gore_valley": "Complex", "ca_highrise": "Solace",
    "ca_port": "Adrift", "ca_rattler": "Monolith", "ca_redoubt": "Vortex",
    "ca_spiderweb": "Daybreak", "ca_tower": "Haven", "ca_warhouse": "Harvest",
    "dlc01_engine": "Landfall", "dlc01_factory": "Outcast", "dlc_dejewel": "Shatter",
    "dlc_dejunkyard": "Wreckage", "dlc_forge_island": "Forge Island",
    "wraparound": "Wraparound", "z05_cliffside": "Vertigo", "z11_valhalla": "Ragnarok",
    "zd_02_grind": "Perdition",
}

H2A_TITLES = {
    "ca_ascension": "Zenith", "ca_coagulation": "Bloodline", "ca_forge_skybox01": "Nebula",
    "ca_forge_skybox02": "Awash", "ca_forge_skybox03": "Skyward", "ca_lockout": "Lockdown",
    "ca_relic": "Remnant", "ca_sanctuary": "Shrine", "ca_warlock": "Warlord",
    "ca_zanzibar": "Stonetown",
}

# The game a staging came from (its manifest's `source`): which tag map and
# menu names apply, and what the description says.
SOURCE_GAMES = {
    "halo_ce": "Halo: Combat Evolved",
    "halo1_classic": "Halo: Combat Evolved",
    "halo1_mcc": "Halo: Combat Evolved",
    "halo2_mcc": "Halo 2",
    "halo3_mcc": "Halo 3",
    "haloreach_mcc": "Halo: Reach",
    "halo4_mcc": "Halo 4",
    "halo2a_mcc": "Halo 2: Anniversary",
}

# Stagings `mjolnir cache stage` writes (Halo 2, Halo 3, Reach, Halo 4, H2A MCC):
# they share the cache-staged pipeline vocabulary and defaults.
CACHE_STAGED = ("halo2_mcc", "halo3_mcc", "haloreach_mcc", "halo4_mcc", "halo2a_mcc")


# Halo 2's planar fog over what no surface covers (docs/h2_map_conversion.md,
# "Planar fog"), as the loader's height fog (`environment.haze`) at the fog
# plane: density and falloff (Unreal's units) and where it starts (cm), past
# Ascension's cloud plane (1 km out), which Halo 2 draws unfogged. Tuned
# against MCC on Ascension (2026-10-22).
H2_FOG_FILL = {"density": 0.2, "falloff": 2.0, "start": 150000.0, "cutoff": 0, "max_opacity": 1.0}


def h2_fog_fill(staging, to_ue):
    """The background under a Halo 2 map's planar fog as `environment.haze`,
    or None. The masters fog each surface below the plane, as Halo 2's
    `fog_planar` pass does; Halo 2 also lays a depth copy there for its
    full-screen fog shaders, and under Ascension's island MCC draws the fog's
    colour wherever the view passes below the plane and finds no surface:
    the rocks' fogged lower ends vanish into it. Ours showed the sky's dark
    lower edge there and the rocks' ends stood out. A height fog at the plane
    in the fog's colour fills it, past the level's own surfaces. A plane that
    is not level gets none."""
    try:
        with open(os.path.join(staging, "fog.json"), encoding="utf-8") as _fh:
            planes = json.load(_fh).get("planes") or []
    except (OSError, ValueError):
        return None
    if not planes or planes[0]["plane"][2] < 0.99:
        return None
    p = planes[0]
    i, j, k, d = p["plane"]
    return {**H2_FOG_FILL, "height": to_ue([0.0, 0.0, d / k])[2],
            "color": [round(srgb_to_linear(c), 6) for c in p["color"]]}


def planar_fog_share(eye, point, dist, max_density, opaque_distance, opaque_depth):
    """CE's planar fog's share of a pixel (build_ce_materials.py
    PLANAR_FOG_CODE, in numpy): `eye` and `point` are depths under the plane
    and `dist` the distance between them, cm."""
    import numpy as np
    x = np.clip(point / opaque_depth, 0.0, 1.0)
    y = np.clip(dist / opaque_distance, 0.0, 1.0)
    above = (1.0 - np.minimum((1.0 - x) ** 2 + (1.0 - y) ** 2, 1.0)) ** 2
    inside = (1.0 - (1.0 - y) ** 2) ** 2
    return (np.clip(eye / opaque_depth, 0.0, 1.0) * (inside - above) + above) * max_density


def height_fog_share(eye, point, dist, density, falloff, max_opacity):
    """Unreal's exponential height fog's share of a pixel, the fog at the
    plane; the arguments as planar_fog_share's."""
    import numpy as np
    h = falloff / 1000.0
    rise = h * (eye - point)
    rise = np.where(np.abs(rise) < 1e-4, 1e-4, rise)
    line = density / 1000.0 * np.exp2(np.clip(h * eye, -126.0, 60.0)) * (1.0 - np.exp2(-np.clip(rise, -60.0, 126.0))) / rise
    return np.minimum(1.0 - np.exp2(-np.clip(line * dist, 0.0, 60.0)), max_opacity)


# cm: CE's standing camera (0.62 wu), and how far up the walls round what is
# placed the fog is fitted (3 wu).
FOG_EYE = 0.62 * 304.8
FOG_WALL = 3.0 * 304.8


def fit_height_fog(max_density, opaque_distance, opaque_depth, things, max_opacity=None):
    """(density, falloff, rms error) of the height fog nearest a CE planar
    fog, over the map's own views: from a player standing at anything it
    places (starts, weapons, vehicles, pickups) to the ground and walls round
    the others (`things`, heights over the plane, cm). Fitted over every
    depth alike, Mystic's fog rose over the walls above the plane that CE
    keeps clear; from its starts alone (3 of 88 inside), it closed in at
    arm's length in the cave (2026-12-22)."""
    import numpy as np
    rng = np.random.default_rng(1)
    n = 4000
    eye = -(rng.choice(np.asarray(things, float), n) + FOG_EYE)
    point = -(rng.choice(np.asarray(things, float), n) + rng.uniform(0.0, FOG_WALL, n))
    dist = np.maximum(rng.uniform(0.0, 2.0 * opaque_distance, n), np.abs(eye - point))
    want = planar_fog_share(eye, point, dist, max_density, opaque_distance, opaque_depth)
    # Both parameters scale with the fog's own size, so the search does too.
    best = None
    for density in np.geomspace(0.005, 50.0, 50) * 1000.0 / opaque_distance:
        for falloff in np.geomspace(0.05, 50.0, 40) * 1000.0 / opaque_depth:
            got = height_fog_share(eye, point, dist, density, falloff, max_opacity or max_density)
            rms = float(np.sqrt(np.mean((got - want) ** 2)))
            if best is None or rms < best[2]:
                best = (float(density), float(falloff), rms)
    return best


def ce_planar_haze(level, reach):
    """A CE map's planar fog as Unreal's height fog (`environment.haze`) where
    players spawn inside it, or None with the level as it was.

    CE fogs its models as it does the structure. Our masters fog the CE
    surfaces only, so what wears the game's materials (weapons, vehicles,
    players, the foliage and stand-in rocks) stood out of the fog: Mystic's
    grass hung in the air over ground the fog had hidden (2026-12-22). The
    height fog covers every surface; the opaque CE ones give up their own
    planar fog for it, and the transparent ones keep theirs (ce_haze).

    Only where a player start lies under the plane. A fog no one starts in
    (Damnation's shaft, Chill Out's pool, Death Island's sea) is a sheet or a
    pit seen from above, which the masters draw exactly and a height fog only
    roughly. Not over a `sky_fog` or another haze: Unreal draws one height
    fog. The map's atmospheric fog goes with it as the second layer (density
    as upgrade_ce_map.ce_haze's), since the same surfaces stood out of that
    one from afar; the two share the planar fog's colour and the higher cap.
    `reach` (cm) is the level's own extent, past which the sky is."""
    env = level.get("environment") or {}
    if env.get("sky_fog") or env.get("haze"):
        return None
    mats = [m for item in level.get("decor") or [] for m in item.get("materials") or []
            if isinstance(m, dict) and ((m.get("vectors") or {}).get("PlanarFogParams") or [0] * 4)[3] > 0.5]
    if not mats:
        return None
    v = mats[0]["vectors"]
    normal, offset = v["PlanarFogPlane"][:3], v["PlanarFogPlane"][3]
    if normal[2] < 0.99:
        return None
    blam = level.get("blam") or {}

    def over(kind):
        return [sum(a * b for a, b in zip(normal, o["pos"])) - offset for o in blam.get(kind) or [] if "pos" in o]
    eyes = over("player_starts")
    if not any(z < 0.0 for z in eyes):
        return None
    max_density, opaque_distance, opaque_depth = v["PlanarFogParams"][:3]
    air = dict(next((m["scalars"] for m in mats if (m.get("scalars") or {}).get("FogDensity")), {}))
    cap = max(max_density, air.get("FogDensity", 0.0))
    things = eyes + over("weapons") + over("vehicles") + over("equipment")
    density, falloff, rms = fit_height_fog(max_density, opaque_distance, opaque_depth, things, cap)
    for m in mats:
        if "/M_CE_Environment" in str(m.get("parent", "")):
            m["vectors"]["PlanarFogParams"] = list(m["vectors"]["PlanarFogParams"][:3]) + [0.0]
            if air:
                m["scalars"]["FogDensity"] = 0.0
    print(f"  planar fog: players start in it, drawn as height fog (density {density:.4f}, falloff {falloff:.3f}, "
          f"rms {rms:.3f} of CE's)")
    return {"density": round(density, 5), "falloff": round(falloff, 4), "start": 0.0,
            "cutoff": round(max(80000.0, reach)), "max_opacity": round(cap, 3),
            "height": round(offset / normal[2], 1),
            **({"second": {"density": round(-math.log(max(1.0 - air["FogDensity"], 0.01))
                                            / max(air.get("FogOpaque", 30480.0), 1.0) * 1000.0, 5),
                           "falloff": 0.02, "height": 0.0}} if air else {}),
            "color": [round(srgb_to_linear(c), 6) for c in v["PlanarFogColor"][:3]]}


# Halo 3 MCC's display response, which every Halo 3 frame goes through
# (MJOLNIRMaterials T_H3_DisplayLUT: per channel the engine's tone curve,
# 1.5 x - 0.5 x^3 of x = L / H3_DISPLAY_WHITE, then MCC's default grading
# ramp and an sRGB encode less 1/16; build_ce_materials.py
# h3_display_lut_rows says which parts are read and which measured).
# L is the game's light times its exposure: the camera FX tag
# bounds the exposure in stops (h3_camera exposure_min and exposure_max;
# Guardian 1.25 and 2.5) and the game moves it between them to hold the
# screen's mean near a target. Over Guardian's ten judge views MCC's frame
# is 2.5 times ours at 0.47 where it sits on the lower bound (open sky)
# and 6 times in the darkest rooms, so L = 0.49 x our light x 2^stops.
# The table is addressed by L / H3_DISPLAY_WHITE (its ceiling).
# The exposure is Unreal's own auto exposure between the tag's bounds
# (h3_exposure), so a Halo 3 map's masters do not cancel the camera
# (`ExposureCancel` 0). The fixed part, H3_DISPLAY_SCALE, is in the
# camera's bounds as well, so what Unreal lights (players, weapons,
# vehicles, fog) is exposed exactly as the level is.
# Two of these are the engine's own. Halo 3's lit pixel shader (MCC's
# compiled one) takes the lightmap's irradiance over pi, and our pages hold
# 0.6 of the irradiance (blam-cache h3 lighting EXPOSURE), so one unit of
# Halo 3's light is 0.6 pi of ours: H3_LIGHT_TO_MCC, which the ten views
# had put at 0.49. And the engine's final composite draws the cubic
# 1.0041494 t - 0.15 t^3 of the exposed light t, reaching white at
# t = 1.4938016, where the measured curve's ceiling had been put at 1.5:
# H3_DISPLAY_WHITE. (The engine exposes by 2^stops / 1.4938016 and the
# composite multiplies the knee back, so t is the light times 2^stops.)
H3_DISPLAY_WHITE = 1.4938016  # build_ce_materials.py h3_display_lut_rows
H3_PAGE_LIGHT = 0.6  # crates/blam-cache/src/h3/lighting.rs EXPOSURE
H3_LIGHT_UNIT = H3_PAGE_LIGHT * math.pi
H3_LIGHT_TO_MCC = 1.0 / H3_LIGHT_UNIT
H3_DISPLAY_SCALE = round(H3_LIGHT_TO_MCC / H3_DISPLAY_WHITE, 4)
H3_DISPLAY = {"color_grading_lut": "/Game/MJOLNIR/CE/T_H3_DisplayLUT.T_H3_DisplayLUT"}
# The exposure a map with no usable bounds is held at, and the one the
# bloom knee is placed by: the middle of Guardian's range.
H3_EXPOSURE_STOPS = 1.875
# Unreal's exposure settings for a camera multiplier of
# H3_DISPLAY_SCALE x 2^stops with the physical camera off, measured in
# game on Guardian (2026-12-05, the brightness bounds pinned together and
# stepped): the multiplier is 2^(bias - EV), EV the metered brightness
# held inside the bounds. The bias places the mean the meter aims for, so
# the bounds are the tag's stops under it. MCC aims for the tag's target
# (`target_log2`, Guardian 0.045): three Guardian frames whose exposure
# sat between the bounds held a mean L of 0.051 to 0.059, 1.22 times it.
# With Guardian's mean at 0.065, nine of its ten judge views drew within
# 0.84 to 1.38 of MCC's brightness, against 0.9 to 3.7 at one exposure.
H3_METER_PER_TARGET = 1.22
H3_METER_GREY = 0.18
# A target outside this range is taken as no auto exposure (Chill Out's
# -16.6): the map is held at the middle of its bounds.
H3_TARGET_RANGE = (-6.0, -2.0)
# The loader's light scale (docs/level_format.md `light_scale`, its
# default): it draws the sun and sky this much brighter so the game's own
# lights (muzzle flashes, headlights) keep their strength beside them. A
# camera that adapts has to meter that scene, so the masters' light
# (h3_display_gain) and the brightness bounds go up by the same factor.
H3_LIGHT_SCALE = 256.0
# What the loader scales Unreal's own sun by on a Halo 3 map
# (`environment.light_scale`), which with the sky light (H3_SKYLIGHT) is
# what lights a weapon in hand, a player or a vehicle. At the masters' 256 the assault rifle drew white on
# Sandbox and on Guardian. Set by eye on those two maps (Sandbox's rifle
# drew dark gunmetal at 25 and light at 40; Guardian's, lit mostly by the
# sky light, needed 10) and not measured against MCC: the right source is
# the light the lightmap holds where the player stands, which is not
# staged for Unreal's lights yet.
H3_UNREAL_LIGHT_SCALE = 16.0
# The sky light on a Halo 3 map when its lightmap's probes are not staged:
# one capture of the level's own sky, which is a mesh the masters draw in
# the light scale's frame already, at the strength it draws (`physical`:
# not scaled again). The loader's default, a real-time capture, sees only
# Unreal's height fog (the map's haze) and was scaled 48 times: a rifle in
# hand drew mint green on Guardian and white on Valhalla, a Banshee glowed.
H3_SKYLIGHT = {"intensity": 1.0, "physical": True, "realtime": False, "recapture_after_load": True}
# The masters' cube of one white (build_ce_materials.py), which h3_skylight
# colours.
# The share of a Halo 3 map's sky light let through whatever Lumen finds in
# the way (post.sky_leak), beside the share it traces: one to one, so a place
# Lumen finds closed in takes half of what open ground does. Traced alone, the
# sky light reached nothing under a roof and a weapon there drew black beside
# lit walls (Guardian's lower rooms, 2026-12-05); the probes there are not
# black. Unreal adds the let-through share to the traced one, so the cube is
# set to the probes' light over one plus this.
H3_SKY_LEAK = 1.0
H3_WHITE_CUBE = "/Game/MJOLNIR/CE/T_CE_WhiteCube.T_CE_WhiteCube"


def h3_skylight(staging, placement=None, code=None):
    """A Halo 3 map's sky light: the light its lightmap holds, which is
    what the engine lights a weapon in hand, a player and a vehicle by (the
    probe of the surface under them), as the mean of the atlas's probes.

    When the staging includes a baked Halo 3 directional sky cubemap
    (`h3_sky_env` from the sky model's 200 radiance samples), it is used in
    place of `T_CE_WhiteCube` with intensity compensated by `upper_luma` and
    a gentle chroma balance so dynamic objects keep the exact lightmap probe
    irradiance while glossy surfaces and Fluid Flux water reflect the map's
    authentic Halo 3 sky zenith and horizon instead of flat grey."""
    try:
        import numpy as np
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        from merge_ce_scene import h3_probes
        probes = h3_probes(staging) if staging else None
    except ImportError:
        probes = None
    if probes is None:
        return dict(H3_SKYLIGHT)
    p = np.array(probes, dtype=np.float64).reshape(-1, 5, 3)
    p = p[np.isfinite(p).all(axis=(1, 2))]
    if not len(p):
        return dict(H3_SKYLIGHT)
    y0, y1 = 0.282095, 0.488603
    # The probe's linear band along Halo's up, and the dominant light's
    # direction, as h3_object_lighting reads them.
    lin = np.stack([-p[:, 3], -p[:, 1], p[:, 2]], axis=1)
    d = lin @ np.array([0.2126, 0.7152, 0.0722])
    length = np.linalg.norm(d, axis=1)
    cz = np.where(length > 1e-6, d[:, 2] / np.maximum(length, 1e-6), 1.0)
    quad = (5.0 / 16.0 * (3.0 * cz * cz - 1.0) / 2.0)[:, None] * p[:, 4]

    def mean(sign):
        return np.maximum(math.pi * y0 * p[:, 0] + sign * 2.0 * math.pi / 3.0 * y1 * lin[:, 2] + quad, 0.0).mean(axis=0)

    up, down = mean(1.0), mean(-1.0)
    radiance = 0.6 * up * H3_LIGHT_SCALE
    peak = float(radiance.max())
    if peak <= 0.0:
        return dict(H3_SKYLIGHT)
    cube_tex = H3_WHITE_CUBE
    intensity = peak / (1.0 + H3_SKY_LEAK)
    color = [float(c) for c in radiance / peak]
    if placement and code:
        sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
        env = (sky or {}).get("h3_sky_env")
        if isinstance(env, dict) and env.get("faces") and float(env.get("upper_luma") or 0.0) > 1e-3:
            cube_tex = f"/Game/MJOLNIR/Maps/{code}/Textures/TC_h3_sky_env.TC_h3_sky_env"
            ul = float(env["upper_luma"])
            # TC_h3_sky_env already carries the map's directional sky chroma
            # from the 200 Halo 3 sky radiance samples; scale intensity by
            # 1/upper_luma and leave LightColor neutral white so glossy water
            # (Fluid Flux) reflects authentic alpine blue sky while Warthogs
            # and weapons receive calibrated natural daylight + ground bounce.
            intensity = intensity / ul
            color = [1.0, 1.0, 1.0]
    return {**H3_SKYLIGHT,
            "cubemap": {"texture": cube_tex, "intensity": round(intensity, 3),
                        "color": [round(float(c), 4) for c in color],
                        "below": [round(float(dn / u), 4) if u > 1e-6 else 0.0 for dn, u in zip(down, up)]}}


def h3_exposure(placement):
    """A Halo 3 map's exposure as `environment.post.auto_exposure`: the
    camera FX tag's bounds in stops (the sky entry's `h3_camera`,
    scenario.rs) as the brightness bounds Unreal's auto exposure moves
    between, and the bias that puts the frame's mean at the tag's target.
    A map whose tag gives no usable bounds or target is held at one
    exposure."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    cam = (sky or {}).get("h3_camera") or {}
    lo, hi, t = cam.get("exposure_min"), cam.get("exposure_max"), cam.get("target_log2")
    if not all(isinstance(v, (int, float)) and -4.0 <= v <= 8.0 for v in (lo, hi)) or hi < lo:
        lo = hi = H3_EXPOSURE_STOPS
    mean = 2.0 ** -4.474 * H3_METER_PER_TARGET
    if isinstance(t, (int, float)) and H3_TARGET_RANGE[0] <= t <= H3_TARGET_RANGE[1]:
        mean = 2.0 ** t * H3_METER_PER_TARGET
    else:
        lo = hi = (lo + hi) / 2.0
    bias = round(math.log2(mean / H3_DISPLAY_WHITE / H3_METER_GREY), 3)

    def ev(stops):
        return round(bias - stops + math.log2(H3_LIGHT_SCALE / H3_DISPLAY_SCALE), 3)

    # The brightest scene takes the least exposure: Unreal's upper
    # brightness bound is the tag's lower exposure bound.
    return {"manual_exposure": False,
            "auto_exposure": {"min_brightness": ev(hi), "max_brightness": ev(lo),
                              "bias": bias,
                              "stops": [round(lo, 3), round(hi, 3)]}}


def h3_display_gain():
    """The CE masters' `DisplayGain` on a Halo 3 map: the loader's light
    scale, as the gamma-space divisor the masters apply in linear light.
    The camera does the rest (h3_exposure): a map whose tag aims brighter
    is exposed brighter, which is the only headroom a surface has to be
    brighter than its albedo (a lightmap page cannot pass 1)."""
    return round(H3_LIGHT_SCALE ** (-1.0 / 2.2), 5)


def h3_illum_exposure(placement):
    """The masters' `IllumExposureRef` and `IllumExposureScale` on a Halo 3
    map: what its glows take of the exposure. Halo 3 exposes
    self-illumination by (stops - offset) x scale + offset stops, the
    offset and scale from the camera FX tag (the sky entry's `h3_camera`,
    scenario.rs: 0 and 0.3 on every map read, so a glow on Guardian, at
    1.25 to 2.5 stops, draws at 0.55 to 0.3 of what the full exposure
    would make it). A master reads the stops off Unreal's camera, whose
    multiplier is H3_DISPLAY_SCALE / H3_LIGHT_SCALE x 2^stops
    (h3_exposure): the reference times its inverse is 2^(offset - stops)."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    cam = (sky or {}).get("h3_camera") or {}
    offset, scale = cam.get("illum_offset"), cam.get("illum_scale")
    # A glow is in Halo 3's light units, the lit surfaces beside it in the
    # pages' (H3_LIGHT_UNIT of ours to one of Halo 3's).
    unit = {"IllumUnit": H3_LIGHT_UNIT}
    if not all(isinstance(v, (int, float)) for v in (offset, scale)) or not 0.0 <= scale <= 1.0:
        return unit
    return {**unit, "IllumExposureRef": H3_DISPLAY_SCALE / H3_LIGHT_SCALE * 2.0 ** offset,
            "IllumExposureScale": float(scale)}


def h3_bloom(placement):
    """A Halo 3 map's bloom (its camera FX, the sky entry's `h3_camera`) as
    `environment.post` keys, or nothing. Halo 3's bright pass keeps the
    light above a knee (the camera FX's `bloom_knee`, in units of its
    display's white, which sits at H3_DISPLAY_SCALE times the exposure in
    our frame)
    and adds the blurred result at `bloom_gain`. Unreal's bloom left at its
    default (no threshold) hazed the whole frame instead, about a tenth of
    the light in Guardian's shade. The small share of all light Halo 3 also
    keeps (`bloom_share`, 0.06 to 0.1) is not modelled."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    cam = (sky or {}).get("h3_camera") or {}
    knee, gain = cam.get("bloom_knee"), cam.get("bloom_gain")
    if cam.get("grading"):
        print("note: %s grades its colours (camera FX grading blocks); the display table is the ungraded one" % cam.get("tag"))
    if not all(isinstance(v, (int, float)) and 0.0 <= v <= 16.0 for v in (knee, gain)):
        return {}
    # Halo 3's bright pass works on the exposed frame, whose white is 1
    # (our frame's H3_DISPLAY_WHITE over the tone curve's knee): it keeps
    # what stands above knee x max(2^(stops x scale), 1) / 1.4938016. Read
    # live from MCC on Guardian, the pass held 1.00415 (1.5 over the knee)
    # and 0.1, the tag's knee and share. With the tag's scale at 0 the knee
    # stays put as the exposure moves; a map that scales it is placed at
    # the middle of its range (Unreal's threshold cannot follow the camera).
    scale = cam.get("bloom_stops_scale")
    lift = max(2.0 ** (H3_EXPOSURE_STOPS * scale), 1.0) if isinstance(scale, (int, float)) and 0.0 <= scale <= 4.0 else 1.0
    return {"bloom": round(gain, 3),
            "bloom_threshold": round(knee * lift / H3_DISPLAY_WHITE, 4)}


H3_EXPOSURE = 0.6  # crates/blam-cache/src/h3/lighting.rs EXPOSURE
H3_HAZE_GAIN = math.pi / H3_EXPOSURE


def flux_sea(decor, staging=None):
    """The level's `flux` for a sea (build_terrain_meshes.py --sea: the decor
    entry carrying `flux_sea`, the sea's level in glTF metres and the
    rectangle it covers), or None: Fluid Flux's coast over the sea's
    rectangle (the loader's Effects.fluxCoast, as the remasters' seas are
    drawn, upgrade_ce_map.flux_coast), the level's terrain as the ground its
    shore is found on, and the sea's own mesh hidden once the coast is up.
    When `staging/materials.json` carries Halo 3 `rmw` `h3_water` constants,
    `water_color`, `scattering`, and `absorption` are derived directly from
    `water_diffuse` and `water_murkiness`."""
    sea = next((d for d in decor if isinstance(d, dict) and d.get("flux_sea")), None)
    if not sea:
        return None
    k = sea.pop("flux_sea")
    ground = [d["id"] for d in decor if isinstance(d, dict) and str(d.get("mesh", "")).endswith("_Terrain")]
    if not ground:
        return None
    x0, y0, x1, y1 = [v * 100.0 for v in k["rect"]]
    cell = 100
    res = [int(math.ceil((x1 - x0) / cell / 32.0)) * 32, int(math.ceil((y1 - y0) / cell / 32.0)) * 32]
    coast = {"centre": [round((x0 + x1) / 2), round((y0 + y1) / 2)], "res": res, "cell": cell,
             "water": round(k["level"] * 100.0, 1), "floor": {}, "seabed": False}
    if k.get("wave_height") is not None:
        # The swell as tall as the water shader's waves (a world unit is
        # 304.8 cm), not the loader's open-ocean default.
        coast["swell"] = round(k["wave_height"] * 304.8, 1)
    if staging:
        mp = os.path.join(staging, "materials.json")
        if os.path.isfile(mp):
            try:
                with open(mp, encoding="utf-8") as mf:
                    mats = json.load(mf)
                h3w = next(
                    (m.get("shader", {}).get("h3_water") for m in mats.values()
                     if isinstance(m, dict) and isinstance(m.get("shader"), dict) and m["shader"].get("h3_water")),
                    None,
                )
                if h3w:
                    wd = [max(0.0, float(c)) for c in (h3w.get("water_diffuse") or [0.0667, 0.1137, 0.1373])[:3]]
                    murk = max(0.25, float(h3w.get("water_murkiness") or 3.0))
                    # Derive Fluid Flux WaterColor, SurfaceScattering0, and
                    # SurfaceAbsorption0 (cm extinction lengths) from the rmw tag.
                    peak = max(wd) or 0.1
                    coast["water_color"] = [round(c, 4) for c in wd]
                    coast["scattering"] = [round(min(c / peak * 0.72, 1.0), 4) for c in wd]
                    ext_cm = 304.8 / murk
                    coast["absorption"] = [
                        round(ext_cm * max(0.4, wd[0] / peak) * 1.4, 1),
                        round(ext_cm * max(0.4, wd[1] / peak) * 2.2, 1),
                        round(ext_cm * max(0.4, wd[2] / peak) * 3.1, 1),
                        round(murk, 2),
                    ]
            except (OSError, ValueError):
                pass
    return {"coast": coast, "ground": ground, "hide": [sea["id"]]}


def h3_sky_atmosphere(staging, placement, spec_path, bounds):
    """How far from the eye the level's own haze may reach (cm) when the
    sky's surfaces are drawn through atmosphere settings of their own, or
    None when none is.

    A Halo 3 sky shader can name its own `skya` setting (riverworld's dome
    and clouds: a thicker air than the level's), and the masters scatter
    that setting's light in front of each such surface themselves
    (ce_material_spec.py's H3Atm vectors). Unreal's height fog, which is the
    level's setting, must then stop short of the sky or it is fogged twice:
    it is cut off at the nearest the sky's model comes to the level's box
    (`bounds`, world units), which no surface of the level is further from
    the eye than unless the sky comes closer than the level is wide (then
    there is no such distance and the haze is left as it was)."""
    import numpy as np
    try:
        with open(spec_path, encoding="utf-8") as _fh:
            spec = json.load(_fh)
    except (OSError, ValueError):
        return None
    mats = spec.get("materials", spec) if isinstance(spec, dict) else spec
    mats = mats.values() if isinstance(mats, dict) else mats
    if not any(isinstance(m, dict) and (m.get("vectors") or {}).get("H3Atm6") for m in mats):
        return None
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    if not sky or not sky.get("model") or not bounds:
        return None
    sky["h3_sky_atmosphere"] = True
    path = os.path.join(staging, sky["model"])
    try:
        with open(path, encoding="utf-8") as _fh:
            g = json.load(_fh)
        buffers = []
        for b in g["buffers"]:
            with open(os.path.join(os.path.dirname(path), b["uri"]), "rb") as _fh:
                buffers.append(_fh.read())
    except (OSError, ValueError, KeyError):
        return None
    lo, hi = np.array(bounds["min"][:2]), np.array(bounds["max"][:2])
    nearest = None
    for mesh in g.get("meshes", []):
        for prim in mesh["primitives"]:
            acc = g["accessors"][prim["attributes"]["POSITION"]]
            view = g["bufferViews"][acc["bufferView"]]
            at = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
            stride = view.get("byteStride") or 12
            raw = np.frombuffer(buffers[view["buffer"]], dtype=np.uint8, count=(acc["count"] - 1) * stride + 12, offset=at)
            p = np.lib.stride_tricks.as_strided(raw, (acc["count"], 12), (stride, 1)).copy().view("<f4").reshape(-1, 3)
            # glTF's axes to Halo's: (x, -z, y).
            xy = np.stack([p[:, 0], -p[:, 2]], axis=1)
            gap = np.maximum(np.maximum(lo - xy, xy - hi), 0.0)
            d = float(np.sqrt((gap ** 2).sum(axis=1) + np.maximum(p[:, 1] - bounds["max"][2], 0.0) ** 2).min())
            nearest = d if nearest is None else min(nearest, d)
    wide = float(np.linalg.norm(hi - lo))
    if nearest is None or nearest <= wide:
        print(f"  the sky comes within {nearest} world units of a level {wide:.0f} wide: its haze is not cut off",
              file=sys.stderr)
        return None
    return round(nearest * WU_CM, 1)


def h3_haze(placement, to_ue, sun_intensity=8.0, cutoff=None):
    """A Halo 3 atmosphere (`skya`, the sky entry's `h3_atmosphere`) as
    `environment.haze`, or None.

    Halo 3 scatters light in the air between every surface and the eye: its
    particle (Mie) and molecule (Rayleigh) coefficients per world unit, each
    thinning by e^(-h / its height scale) above the tag's sea level. Unreal's
    height fog has two layers that thin the same way, so the Mie layer is
    the fog and the Rayleigh one its second, both anchored at the sea level.
    The fog's density and falloff are base 2 per 1000 cm, so a coefficient
    sigma per cm is sigma * 1000 / ln 2 and a height scale s cm a falloff of
    1000 / (s ln 2). The colour is the scattering's own where it is whole
    (scenario.rs's `outdoor_fog` colour, made linear), and the glow towards
    the sun is the Mie phase's forward lobe in the sun's colour. Unreal's fog
    dims every channel alike where Halo 3's dims blue first (Sandbox's Mie
    is half again as thick in blue as in red), so a far surface goes grey
    rather than brown. The opaque CE masters' own fog is turned off by the
    caller's level (upgrade_ce_map.ce_haze does the same for CE maps).
    No cutoff: Halo 3 scatters in front of its sky object too, and the haze
    is that. Cut off at the map's bounds (80000 cm on Guardian), it fogged
    the sky model's near parts and not its dome beyond, so each gap between
    Guardian's sky branches showed the bare grey dome as a pale shard in
    the hazed cyan (MCC, 2026-12-03). Sandbox's sandstorm, 2026-12-03:
    without it the dunes stood crisp to the far wall where MCC's fade into
    dark haze 50 world units out."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    atm = (sky or {}).get("h3_atmosphere")
    fog = (sky or {}).get("outdoor_fog")
    if not atm or not fog or not to_ue:
        return None
    luma = lambda v: 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
    ln2 = math.log(2.0)
    def layer(beta, scale_wu):
        sigma_cm = luma(beta) / WU_CM
        scale_cm = max(scale_wu, 0.01) * WU_CM
        return round(sigma_cm * 1000.0 / ln2, 5), round(1000.0 / (scale_cm * ln2), 5)
    mie_density, mie_falloff = layer(atm["mie"], atm["mie_height"])
    ray_density, ray_falloff = layer(atm["rayleigh"], atm["rayleigh_height"])
    if mie_density <= 0 and ray_density <= 0:
        return None
    sea_cm = to_ue([0.0, 0.0, atm["sea_level"]])[2]
    # scenario.rs gives the colour gamma 2.2 encoded; the sRGB curve read
    # it back a third too red at Guardian's levels (r/g 0.28, the sun's own
    # 0.22).
    # Halo 3's in-scatter is radiance, its lightmaps irradiance; the pages
    # hold that irradiance times lighting.rs's EXPOSURE (0.6), which is what
    # the surfaces here are drawn at. In those units the haze is pi over
    # the exposure brighter than the scattering's own colour: at that colour
    # alone Guardian's fogged trunks drew 5.3 times darker than MCC's, the
    # hue already right (MCC/ours 5.1, 5.3, 5.4 in r, g, b).
    # That fit was made with the frame at 0.47 of the light and a fixed
    # camera (Guardian's far haze then drew at 0.9-0.95 of MCC's at the
    # horizon). The camera now exposes the fog as it does the level, so
    # the colour goes in as light: over 0.47.
    color = [max(c, 0.0) ** 2.2 * H3_HAZE_GAIN / 0.47 for c in fog["color"]]
    g = max(min(atm.get("sun_phase", 0.0) or 0.0, 0.95), 0.0)
    mie_share = luma(atm["mie"]) / max(luma(atm["mie"]) + luma(atm["rayleigh"]), 1e-9)
    amp, exponent = h3_sun_lobe(g)
    # Times the level's sun intensity, which the loader divides out with
    # the light scale (`sun_relative`). An empirical fit, measured live on
    # Guardian (2026-12-04). Divided out, the glow added nothing and the haze
    # stood flat where MCC's brightens 1.6 times from the horizon up towards
    # the sun; given back, the haze came within a tenth of MCC's at two
    # headings. Why Unreal needs it is not known (docs/h3_map_conversion.md).
    glow = [c * amp * mie_share * sun_intensity for c in color]
    return {
        "color": [round(c, 6) for c in color],
        "density": mie_density, "falloff": mie_falloff, "height": round(sea_cm, 1),
        "second": {"density": ray_density, "falloff": ray_falloff, "height": round(sea_cm, 1)},
        "start": round(max(fog.get("start_distance", 0.0), 0.0) * WU_CM, 1),
        # Short of a sky drawn through its own atmosphere settings
        # (h3_sky_atmosphere).
        "cutoff": cutoff or 0, "max_opacity": round(fog.get("max_density", 0.95), 3),
        "sun": [round(c, 6) for c in glow] + [exponent, 0.0],
        # The lobe is in the fog colour's units: the loader divides out the
        # sun light's intensity, which Unreal multiplies it by.
        "sun_relative": True,
    }


def h3_sun_lobe(g):
    """Unreal's glow towards the sun (amplitude over the fog colour, and
    exponent) for a Halo 3 atmosphere of Mie phase constant `g`.

    Halo 3's Mie phase is (1 - g^2) / (1 + g - 2 g cos t)^1.5, so towards the
    sun it is ((1 + g) / (1 + g - 2 g cos t))^1.5 times its value across the
    sun (t = 90 degrees), the fog colour; Guardian's g of 0.75 gives 18.5 at
    the sun. Unreal adds amplitude x cos^exponent on top, which is fitted to
    phase - 1 by least squares over the sunward half of the sky, evenly in
    solid angle (cos t from 0 to 1): 14.9 and 4.75 on Guardian. Behind the
    sun the phase falls below the fog colour, which Unreal cannot draw."""
    if g <= 0.0:
        return 0.0, 1.0
    cs = [k / 200.0 for k in range(201)]
    want = [((1 + g) / (1 + g - 2 * g * c)) ** 1.5 - 1.0 for c in cs]
    best = None
    for step in range(4, 160):
        n = step / 4.0
        p = [c ** n for c in cs]
        amp = sum(a * b for a, b in zip(p, want)) / max(sum(a * a for a in p), 1e-12)
        err = sum((amp * a - b) ** 2 for a, b in zip(p, want))
        if best is None or err < best[0]:
            best = (err, amp, n)
    return round(best[1], 4), best[2]


def staging_source(staging):
    """The staging's `source` (halo2ue writes `halo_ce`; a staging from
    before the field existed is a CE one too)."""
    path = os.path.join(staging, "manifest.json")
    if not os.path.exists(path):
        return "halo_ce"
    with open(path, encoding="utf-8") as _fh:
        return json.load(_fh).get("source", "halo_ce")


# Maps whose CE water the loader draws as rolling, see-through water
# (M_CE_Ocean, MJOLNIRLevelLoader `environment.water`) by default, by scenario
# name: open seas, tuned on 2026-10-11. Other maps keep CE's water until
# theirs is looked at (rivers, lakes, Damnation's falls). Each with M_CE_Ocean
# parameters of its own (`params`), over CE's: Death Island's sun on its
# water at full CE glancing brightness (ParaBrightness 1) and shore foam 0.7
# washed the shallows milky white; at half, with a little more roughness and
# less chop near the shore, they are clear down to the pebbles. No crest
# foam: from the beach it drew a still, pale stripe across the sea.
OCEAN_MAPS = {
    "deathisland": {"ParaBrightness": 0.55, "ParaTint": [0.8, 0.9, 0.95, 1.0], "Roughness": 0.22,
                    "FoamAmount": 0.0, "Specular": 0.35, "NearShoreDetail": 1.5,
                    # The original's dark green sea, not a blue one.
                    "WaterColor": [0.03, 0.1, 0.07, 1.0], "PerpTint": [0.25, 0.45, 0.38, 1.0]},
    # No crest foam: from above it drew still white rings around the islands.
    "yoyorast_island_v2": {"FoamAmount": 0.0},
}

# Under a multiplayer (Megalo) engine the simulation never reads the scenario's
# player starting locations: it spawns players only at scenery whose
# multiplayer object type is "player spawn location" (15), and a first spawn
# needs the "valid initial player spawn" flag (docs/re/megalo_engine.md). No
# such scenery ships, so this one is built by `mjolnir new-tag` from the
# invisible cinematic anchor (see tools/level/README or the doc) and placed
# at every CE start, owned by the neutral team, which any player may use.
SPAWN_SCENERY = r"objects\multi\spawning\player_spawn"

# Netgame equipment and starting equipment list game types the way starts
# do, and the engines read the list alike for both (Halo 2: halo2.dll
# 0x698ff0). Halo 2 counts Assault as CTF, reads "all except CTF and race"
# as "all except CTF" (it has no Race), and never spawns an entry that lists
# no game type; a start that lists none serves every game (start_families).
ITEM_FAMILIES = {**START_FAMILIES, "Assault": (CTF_FAMILY,)}

# The starting grenades before an entry's flags apply: Halo 2 hands out two
# fragmentation grenades (halo2.dll 0x68ab10) and CE the globals' multiplayer
# spawn defaults, which the staging carries when it has them.
STARTING_GRENADES = (2, 0)
# The player traits' grenade count (docs/re/megalo_variant_format.md): 1 the
# map's default, 2 none, 3-6 one to four fragmentation, 7-10 plasma, 11-14
# of each.
TRAIT_GRENADES_MAP_DEFAULT, TRAIT_GRENADES_NONE = 1, 2
# A signed weapon trait as its byte: -2 the scenario's starting profile, -1
# no weapon.
TRAIT_WEAPON_MAP_DEFAULT, TRAIT_WEAPON_NONE = 0xFE, 0xFF


def all_families(halo2):
    return {CTF_FAMILY, *(H2_NONCTF_FAMILIES if halo2 else NONCTF_FAMILIES)}


def item_families(game_types, halo2):
    """The families a netgame equipment placement or a starting equipment
    entry is in, from the game types it lists."""
    nonctf = set(H2_NONCTF_FAMILIES if halo2 else NONCTF_FAMILIES)
    out = set()
    for g in game_types or ():
        if g == "AllGames":
            out |= {CTF_FAMILY, *nonctf}
        elif g == "AllGamesExceptCtf":
            out |= nonctf
        elif g == "AllGamesExceptCtfAndRace":
            out |= nonctf if halo2 else nonctf - {"race"}
        else:
            out |= set(ITEM_FAMILIES.get(g, ()))
    return out & all_families(halo2)


def set_label(sets, families):
    """The label of the object set that exactly `families` play with: one
    `spawn_set_<k>` per distinct set of families, shared by the spawn points
    and the pickups (`sets` maps a frozenset of families to its label)."""
    key = frozenset(families)
    if key not in sets:
        sets[key] = SPAWN_SET_LABEL.format(len(sets))
    return sets[key]


def grenade_trait(frag, plasma):
    """The player traits' grenade count for `frag` fragmentation and `plasma`
    plasma grenades. The trait counts one to four of one kind, or the same
    number of both; unequal counts of both take the larger for each."""
    frag, plasma = min(frag, 4), min(plasma, 4)
    if frag <= 0 and plasma <= 0:
        return TRAIT_GRENADES_NONE
    if plasma <= 0:
        return 2 + frag
    if frag <= 0:
        return 6 + plasma
    return 10 + max(frag, plasma)


def explicit_traits(kit, trait_weapons):
    """The base player traits that name `kit`'s weapons by their place in
    the game's multiplayer weapon list and its grenades by the trait's own
    count."""
    missing = [w for w in kit["weapons"] if w not in trait_weapons]
    if missing:
        raise SystemExit(f"starting equipment: {', '.join(missing)} not in the game's multiplayer weapon list "
                         "(defs/level/palette-map.json trait_weapons)")
    slots = [trait_weapons.index(w) for w in kit["weapons"]] + [TRAIT_WEAPON_NONE, TRAIT_WEAPON_NONE]
    return {"primary_weapon": slots[0], "secondary_weapon": slots[1],
            "grenades": grenade_trait(kit["frag_grenades"], kit["plasma_grenades"])}


NON_TRAIT_WEAPONS = frozenset({"skull", "custom"})


def generic_kit(weapons, resolve, trait_weapons, grenades):
    """The level's `generic_equipment`: CE's "generic" starting equipment,
    which its Pro game types use on every map. A generic variant skips the
    scenario's entries and the player keeps what the multiplayer biped's tag
    carries (`weapons`, staged by ce_starting_equipment.py) with the globals'
    grenades. A host chooses it in GAME SETTINGS; the loader then writes
    `traits` in place of the map kit's. None when the staging names no such
    weapons (Halo 2 has no generic kit)."""
    carried = []
    for w in weapons or ():
        kind = resolve("weapons", norm(w["asset"]))
        if kind and kind not in NON_TRAIT_WEAPONS and kind not in carried:
            carried.append(kind)
    if not carried:
        return None
    kit = {"weapons": carried[:2], "frag_grenades": grenades[0], "plasma_grenades": grenades[1]}
    kit["traits"] = explicit_traits(kit, trait_weapons)
    return kit


def starting_kits(entries, halo2, resolve, trait_weapons, grenades=STARTING_GRENADES, fallback=None):
    """The level's `starting_equipment` from the staged scenario entries: what
    a player spawns holding in each family of game types (docs/
    ce_map_conversion.md, "Starting equipment").

    An entry gives its first collection's weapon and the next collection's
    that is a different weapon; a collection of several permutations gives
    its likeliest. Its grenades are `grenades` (fragmentation, plasma) unless
    its flags say none, or plasma in place of fragmentation. A game takes the
    first entry that lists its game type, so each family keeps only the first
    entry naming it. The entry most families take is the one the bake writes
    into the scenario's starting profile (`profile`), and its `traits` tell
    the variant to use the map's profile; every other entry's `traits` name
    its weapons by their place in the game's multiplayer weapon list
    (`trait_weapons`) and its grenades by the trait's own count. `fallback`
    is what CE hands out in a game no entry lists (the first and fifth of
    its globals' weapons): the families left over take it. Halo 2 has no
    such rule, and every map of its own lists every game."""
    kits, taken = [], set()
    for e in entries or ():
        families = item_families(e.get("game_types"), halo2) - taken
        if not families:
            continue
        taken |= families
        weapons = []
        for c in e.get("item_collections") or ():
            items = c.get("items") or []
            if not items:
                continue
            best = max(items, key=lambda i: i.get("weight", 0.0))
            kind = resolve("weapons", norm(best["asset"]))
            if not kind or kind in NON_TRAIT_WEAPONS:
                # Said aloud: the player would otherwise spawn without it
                # and nothing would show why.
                print(f"starting equipment: {best['asset']} has no multiplayer trait weapon of this game's; "
                      "the kit is left without it", file=sys.stderr)
                continue
            if kind not in weapons:
                weapons.append(kind)
        weapons = weapons[:2]
        frag, plasma = grenades
        if e.get("no_grenades"):
            frag, plasma = 0, 0
        if e.get("plasma_grenades"):
            frag, plasma = 0, plasma + frag
        if isinstance(e.get("h3_grenades"), list) and len(e["h3_grenades"]) >= 2:
            # A Halo 3 starting profile counts each kind itself.
            frag, plasma = int(e["h3_grenades"][0]), int(e["h3_grenades"][1])
        kits.append({"families": sorted(families), "weapons": weapons,
                     "frag_grenades": frag, "plasma_grenades": plasma})
    left = all_families(halo2) - taken
    if fallback and left:
        weapons = []
        for w in fallback:
            kind = resolve("weapons", norm(w["asset"]))
            if kind and kind not in NON_TRAIT_WEAPONS and kind not in weapons:
                weapons.append(kind)
        kits.append({"families": sorted(left), "weapons": weapons[:2],
                     "frag_grenades": grenades[0], "plasma_grenades": grenades[1]})
    if not kits:
        return []
    # The profile kit: the one most families take, the earliest on a tie.
    profile = max(range(len(kits)), key=lambda i: (len(kits[i]["families"]), "slayer" in kits[i]["families"], -i))
    for i, kit in enumerate(kits):
        kit["profile"] = i == profile
        if kit["profile"]:
            kit["traits"] = {"primary_weapon": TRAIT_WEAPON_MAP_DEFAULT, "secondary_weapon": TRAIT_WEAPON_MAP_DEFAULT,
                             "grenades": TRAIT_GRENADES_MAP_DEFAULT}
            continue
        kit["traits"] = explicit_traits(kit, trait_weapons)
    return kits


def start_families(start, halo2):
    """The families a staged start serves (a set of NONCTF_FAMILIES and
    "ctf"). Halo 2 reads a start that lists no game type as every one
    (Containment, Relic, Sanctuary and Warlock list none on every start);
    CE's starts always list theirs."""
    nonctf = H2_NONCTF_FAMILIES if halo2 else NONCTF_FAMILIES
    kinds = [g for g in start.get("game_types", []) if g != "None"]
    if not kinds and isinstance(start.get("mp_filter"), dict):
        kinds = [g for g in start["mp_filter"].get("game_modes", []) if g != "None"]
    if halo2 and not kinds:
        kinds = ["AllGames"]
    out = set()
    for g in kinds:
        if g == "AllGames":
            out |= {CTF_FAMILY, *nonctf}
        elif g == "AllGamesExceptCtf":
            out |= set(nonctf)
        elif g == "AllGamesExceptCtfAndRace":
            out |= set(nonctf) - {"race"}
        else:
            out |= set(START_FAMILIES.get(g, ()))
    if not halo2:
        out.discard("juggernaut")
    return out


def h2_spawn_plan(placement, sets, code):
    """Initial points are CTF-only. Ordinary points can be shared with
    the other modes because only CTF assigns a team to a labelled point."""
    import h2_spawns

    respawn_tag = h2_spawns.respawn_tag(code)
    plan = []
    for start, first, ordinary, modes in h2_spawns.candidates(
            placement["player_starts"], placement["spawn_zones"], H2_NONCTF_FAMILIES):
        for team in first:
            plan.append({"start": start, "label": f"ctf_spawn_{team}", "hidden": True})
        # Exactly one ordinary copy outside CTF. For a shared point the
        # second team sees its own copy only in CTF and Assault.
        visible = modes == set(H2_NONCTF_FAMILIES)
        for i, team in enumerate(ordinary or (["none"] if visible else [])):
            plan.append({"start": start, "label": f"ctf_spawn_{team}",
                         "hidden": not visible or i > 0, "tag": respawn_tag})
        if modes and not visible:
            plan.append({"start": start, "label": set_label(sets, modes), "hidden": True, "tag": respawn_tag})
    return plan


def spawn_plan(player_starts, halo2, sets=None):
    """Where players spawn, by game type (#360). `sets`, when given, is the
    level's table of object sets (set_label), which the pickups only some
    game types place add to.

    Returns (spawns, spawn_sets): each spawn is {start, label, hidden} for a
    `player_spawn` placement at that staged start, and each spawn set is
    {label, families}. A position serving every non-CTF family is visible:
    labelled with its CTF team (red, blue, or none, which CTF parks on a team
    nobody plays; blam-megalo ctf.rs). The rest are hidden, and a hidden spawn
    exists only in a game whose variant has an object filter on its label:
    a CTF-only start keeps its `ctf_spawn_<team>` label, which the CTF and
    Assault variants filter on; a start some non-CTF families use takes a
    `spawn_set_<k>` label, whose filter the loader adds for those families. A
    start serving CTF and some of the others is both. Starts at one position
    are one spawn, serving every family any of them lists."""
    nonctf = set(H2_NONCTF_FAMILIES if halo2 else NONCTF_FAMILIES)
    pos_key = lambda s: tuple(round(v, 2) for v in s["pos"])
    served = [(s, start_families(s, halo2)) for s in player_starts]
    if not any(f for _, f in served):
        # Nothing names a game type we play: every start, as before sets,
        # with no CTF team (CTF parks them).
        served = [(s, set(nonctf)) for s in player_starts]
    def start_team(s):
        t = s.get("team")
        return s.get("team_index") if t is None else t

    def team_sort_key(sf):
        t = start_team(sf[0])
        return t if isinstance(t, int) and not isinstance(t, bool) else 999

    spots = {}
    for s, families in sorted(served, key=team_sort_key):
        if not families:
            continue
        spot = spots.setdefault(pos_key(s), {"start": s, "families": set(), "team": None})
        spot["families"] |= families
        team_val = start_team(s)
        if CTF_FAMILY in families and spot["team"] is None and team_val in CTF_TEAMS_UE:
            spot["team"] = CTF_TEAMS_UE[team_val]
    spots = list(spots.values())
    # A family no start serves spawns where Slayer does (or, with no Slayer
    # starts either, at every start some non-CTF family uses).
    every = any(nonctf <= spot["families"] for spot in spots)
    if not every:
        for family in sorted(nonctf):
            if any(family in spot["families"] for spot in spots):
                continue
            hosts = [spot for spot in spots if "slayer" in spot["families"]] or \
                    [spot for spot in spots if spot["families"] & nonctf]
            for spot in hosts:
                spot["families"].add(family)
    spawns = []
    sets = {} if sets is None else sets
    for spot in spots:
        families, team = spot["families"], spot["team"]
        ctf = CTF_FAMILY in families and team is not None
        rest = frozenset(families & nonctf)
        if rest == nonctf:
            spawns.append({"start": spot["start"], "label": f"ctf_spawn_{team or 'none'}", "hidden": False})
            continue
        if ctf:
            spawns.append({"start": spot["start"], "label": f"ctf_spawn_{team}", "hidden": True})
        if rest:
            spawns.append({"start": spot["start"], "label": set_label(sets, rest), "hidden": True})
    if len(sets) > SPAWN_SET_POOL:
        raise SystemExit(f"{len(sets)} spawn sets; the variants carry {SPAWN_SET_POOL} labels for them")
    if not any(s["label"].startswith("spawn_set_") or not s["hidden"] for s in spawns):
        # Only CTF starts: every game type uses them, as before sets.
        for s in spawns:
            s["hidden"] = False
    spawn_sets = [{"label": label, "families": sorted(rest)} for rest, label in sets.items()]
    return spawns, spawn_sets

# CE pairs a "teleport from" flag with the "teleport to" flags on its channel;
# the simulation keeps Reach's multiplayer teleporters, which move what enters
# a sender's boundary to a receiver on the same teleporter channel. Both ends
# are built by tools/level/build_spawn_point.sh. The sender's boundary is a
# short cylinder over the CE flag (CE teleporters fire as a player steps onto
# the pad); a receiver's facing is the exit direction.
TELEPORTER_SCENERY = {"TeleportFrom": r"objects\multi\teleporters\teleporter_sender",
                      "TeleportTo": r"objects\multi\teleporters\teleporter_receiver"}
# The scenario's `teleporter channel` enum. CE numbers a map's channels freely
# (Gephyrophobia's start at 2), so each map's channels are renumbered densely
# from alpha in CE order: Blood Gulch's alpha/bravo pads worked while every
# Gephyrophobia pad, on charlie to foxtrot, did nothing (2026-10-01).
TELEPORTER_CHANNELS = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
                       "india", "juliet", "kilo", "lima", "mike", "november", "oscar", "papa",
                       "quebec", "romeo", "sierra", "tango", "uniform", "victor", "whiskey",
                       "xray", "yankee", "zulu"]
TELEPORTER_RADIUS = LEGACY_PAD_RADIUS  # pairing tolerance for every game
TELEPORTER_HEIGHT = 0.6
# The simulation keeps a table of at most 32 teleporters, filled once per
# tick from the map's sender, receiver and 2-way scenery
# (HaloSimulation_tag_release.dll 0x1803e7670, CU4). Ends past the 32nd are
# never in it: they send nothing and nothing lands on them. Chiron TL-34
# placed 60 ends, so half its pads did nothing (2026-10-04).
TELEPORTER_MAX = 32
# CE has no two-way pad: a two-way teleporter is two channels whose "teleport
# from" and "teleport to" flags sit on top of each other at both pads (all of
# Chiron TL-34's, Gephyrophobia's and Sidewinder's). Each such pair of channels
# becomes one channel with a "teleporter 2way" at each pad, which both sends
# and receives: half the ends, so Chiron's 30 pads fit the 32. Built by
# tools/level/build_spawn_point.sh.
TELEPORTER_2WAY = r"objects\multi\teleporters\teleporter_2way"
# A "teleport from" flag and a "teleport to" flag make one pad when the
# landing spot is inside the sender's boundary (Chiron's are under 0.06 apart)
# and the exit faces the way players walk in, turned round, within this.
TELEPORTER_2WAY_YAW = 45.0   # degrees
# The simulation lands a player at the receiver's (or 2-way's) origin only if
# a Spartan fits there: it tests the biped's shape against the collision
# (0x1803e6ab0 -> 0x1802f7290) and otherwise skips that receiver, and a
# sender with none left raises teleporter_blocked. CE has no such test and
# puts its "teleport to" flags at the back of their alcoves: on Chiron TL-34
# every landing spot had 0.17-0.25 to the wall behind it against the
# Spartan's 0.175 radius (spartans-biped "radius"), and pads landing at 0.166
# and 0.182 never sent (2026-10-05). Each landing end moves forward along its
# exit facing, up to TELEPORTER_NUDGE_MAX, until the Spartan clears the CE
# collision by TELEPORTER_CLEARANCE over its standing height.
SPARTAN_RADIUS = 0.175          # world units
SPARTAN_HEIGHT = 0.65
SPARTAN_LIFT = 0.2              # 0x1802f7290 tests the shape this far up
TELEPORTER_CLEARANCE = 0.25     # radius plus margin
TELEPORTER_NUDGE_MAX = 0.15
TELEPORTER_NUDGE_STEP = 0.01

# Capture the Flag: a flag stand at each CE CTF flag, owned by the flag's team
# (CE team 0 is red, the scenario's "defender"; 1 blue, "attacker") and
# labelled for the CTF variant (blam-megalo ctf.rs), which makes the flag on
# it. Its boundary is the capture zone: a carrier scores by reaching it.
# Built by tools/level/build_ctf_flag.sh.
FLAG_STAND_SCENERY = r"objects\multi\ctf\flag_stand"
FLAG_STAND_LABEL = "ctf_flag_return"
CTF_TEAMS = {0: "defender", 1: "attacker"}
CTF_TEAMS_UE = {0: "red", 1: "blue"}
CAPTURE_HEIGHT = 1.5

# What the flags and stands look like: CE's own flag and flag base models
# (halo2ue), rewritten into meshes of our own by build_ce_flag_mesh.sh, which
# also prints these transforms (mesh_rewrite's SPAWN line: where the
# normalised mesh goes back to its own size and origin). Their textures come
# from tools/level/ce_flag_textures.py, cooked into the CE runtime pack by
# tools/level/build_ce_runtime.sh. The loader puts the flag on each flag's
# actor.
CTF_TEXTURES = "/Game/MJOLNIR/CE/CTF"
FLAG_MESH = {"mesh": "/Game/MJOLNIR/CTF/SM_CE_Flag.SM_CE_Flag", "pos": [2.3, 0.0, 119.6], "scale": 3.0743}
FLAG_BASE_MESH = {"mesh": "/Game/MJOLNIR/CTF/SM_CE_FlagBase.SM_CE_FlagBase", "pos": [0.0, 0.0, 7.6],
                  "scale": 1.3411}
CE_MODEL_MATERIAL = "/Game/MJOLNIR/CE/M_CE_EnvironmentMaskedTwoSided.M_CE_EnvironmentMaskedTwoSided"

# Health packs: nothing in the game heals on contact, so the Megalo variants
# do it (blam_megalo::powerups). Each CE health pack becomes a spot, invisible
# scenery labelled for the script, which makes the pack and gives it back
# after a pickup; the pack is equipment the loader dresses in CE's health
# pack mesh (build_ce_runtime.sh prints its transform). Built by
# tools/level/build_ctf_flag.sh.
HEALTH_PACK = "powerups/health pack"
HEALTH_SPOT_SCENERY = r"objects\multi\powerups\health_pack_spot"
HEALTH_SPOT_LABEL = "ce_health_pack"
HEALTH_PACK_MESH = {"mesh": "/Game/MJOLNIR/CE/Powerups/SM_CE_HealthPack.SM_CE_HealthPack",
                    "pos": [0.0, 0.0, 12.2], "scale": 0.6096}

# Random items (#469). Halo 1 and Halo 2 place a pickup from an item
# collection and draw one of its items by weight each time the spot spawns
# (Blood Gulch's shield-invisibility: active camouflage 50, over shield 50).
# A collection of several items is placed as a spot, the health pack spot's
# scenery under this label, and the variants' script makes the draw
# (blam_megalo::random_items). The spots that draw from the same items, with
# the same respawn time, in the same game types are a group; a spot's spawn
# order is its group's number (`order`, 1 on), and the level lists the groups
# (`random_items`), which MJOLNIRLevelLoader writes into the variant when a
# match starts. A variant has 8 slots, and only the groups of the game type's
# family are written, so a group takes the lowest slot no group sharing a
# family with it has: groups no family shares take the same slot.
RANDOM_ITEM_LABEL = "random_item"
RANDOM_ITEM_ORDER = "multiplayer data.spawn order"
RANDOM_ITEM_SLOTS = 8        # blam_megalo::random_items::SLOTS
RANDOM_ITEM_MAX = 4          # blam_megalo::random_items::ITEMS
RANDOM_ITEM_MAX_ORDER = 100  # blam_megalo::random_items::MAX_ORDER
RANDOM_WEIGHT_TOTAL = 10000
# The multiplayer object type list by index: a script creates an object by
# its entry, so only what the list holds can be drawn.
OBJECT_TYPES = os.path.join(ROOT, "defs", "level", "object-types.json")


def random_item_types(path=OBJECT_TYPES):
    """The object types a random item spot can draw, as {(tag group, tag
    path in lower case): index in the multiplayer object type list}."""
    with open(path, encoding="utf-8") as f:
        rows = json.load(f)["object_types"]
    out = {}
    for i, row in enumerate(rows):
        if row["index"] != i:
            raise SystemExit(f"{path}: entry {i} is out of order")
        if row.get("random_item"):
            group, tag = row["object"].split(":", 1)
            out[(group, tag.lower())] = i
    return out


def whole_weights(weights):
    """Item collection weights (floats, each above 0) as the whole numbers
    the script draws with. Weights that are whole after multiplying by 1 to
    1000 keep their ratio exactly, reduced to lowest terms: 50 and 50 are 1
    and 1, 90 and 70 are 9 and 7, 0.5 and 0.25 are 2 and 1. Anything else is
    scaled to a total of 10000 and rounded, at least 1 each, so a share is
    off by at most one part in 10000 of the draw."""
    for scale in range(1, 1001):
        scaled = [w * scale for w in weights]
        whole = [round(s) for s in scaled]
        if all(n >= 1 and abs(s - n) <= 1e-6 * n for s, n in zip(scaled, whole)):
            if sum(whole) > RANDOM_WEIGHT_TOTAL:
                break
            common = 0
            for n in whole:
                common = math.gcd(common, n)
            return [n // common for n in whole]
    total = sum(weights)
    return [max(1, round(w * RANDOM_WEIGHT_TOTAL / total)) for w in weights]


def random_items(entry, lookup):
    """What a netgame equipment placement draws from: `(items, None)`, each
    item {type, section, object_type, weight, tag_weight} in the collection's
    order, or `(None, why)` when it has to stay one fixed pickup. `(None,
    None)` is a collection that is one item anyway.

    `lookup(asset, tag_class)` resolves a permutation to `({type, section,
    object_type}, None)` or `(None, why)`. A weight of 0 or less is never
    drawn and is left out; an item listed twice counts once with both
    weights."""
    # Halo 2 and Halo 1 stage the same rows under different keys.
    perms = entry.get("collection_permutations") or entry.get("permutations") or []
    perms = [p for p in perms if isinstance(p, dict) and (p.get("weight") or 0) > 0]
    if len(perms) < 2:
        return None, None
    items = []
    for p in perms:
        found, why = lookup(p.get("asset", ""), p.get("tag_class"))
        if found is None:
            return None, f"{p.get('asset')}: {why}"
        same = next((i for i in items if i["object_type"] == found["object_type"]), None)
        if same:
            same["tag_weight"] += float(p["weight"])
        else:
            items.append(dict(found, tag_weight=float(p["weight"])))
    if len(items) < 2:
        return None, None
    if len(items) > RANDOM_ITEM_MAX:
        return None, f"{len(items)} different items; a random item spot draws from at most {RANDOM_ITEM_MAX}"
    for item, weight in zip(items, whole_weights([i["tag_weight"] for i in items])):
        item["weight"] = weight
    return items, None


def random_item_group(groups, items, seconds, families, collection=None, limited=False):
    """The group that draws `items` every `seconds` (0: once, never again) in
    `families`, added to `groups` (the level's `random_items`) if it is new:
    its `order` is the spawn order its spots carry, its `slot` the variant's
    slot it is written into. `limited` marks a group some game types do not
    play with, as a fixed pickup's label would.

    `(None, why)` when it cannot be added: the groups its families already
    play with leave it no slot (one family has all of them, or several
    families' groups between them do), or the map has more groups than a
    spawn order can number. Its spots then stay fixed pickups
    in every game type it is in, so none of them has both."""
    families = sorted(families)
    drawn = [(i["object_type"], i["weight"]) for i in items]
    for group in groups:
        if (group["families"] == families and group["respawn_seconds"] == seconds
                and [(i["object_type"], i["weight"]) for i in group["items"]] == drawn):
            return group, None
    taken = {g["slot"] for g in groups if set(g["families"]) & set(families)}
    slot = next((k for k in range(RANDOM_ITEM_SLOTS) if k not in taken), None)
    if slot is None:
        full = sorted(f for f in families
                      if sum(1 for g in groups if f in g["families"]) >= RANDOM_ITEM_SLOTS)
        if full:
            return None, (f"{', '.join(full)} already play{'s' if len(full) == 1 else ''} with {RANDOM_ITEM_SLOTS} "
                          "random item groups, as many as the variants have slots")
        # No family has all eight, but the groups of its families between
        # them do: slots are given as groups turn up and never moved.
        return None, (f"the groups {', '.join(families)} already play with have every one of the variants' "
                      f"{RANDOM_ITEM_SLOTS} slots between them")
    if len(groups) >= RANDOM_ITEM_MAX_ORDER:
        return None, f"the map already has {RANDOM_ITEM_MAX_ORDER} random item groups, as many as a spawn order numbers"
    group = {"slot": slot, "order": len(groups) + 1, "label": RANDOM_ITEM_LABEL, "families": families,
             "respawn_seconds": seconds, "items": [dict(i) for i in items]}
    if limited:
        group["limited"] = True
    if collection:
        group["collection"] = collection
    groups.append(group)
    return group, None


# Lens flares: the glow of a light a placed object carries (Danger Canyon's
# and Blood Gulch's base beacons). Each flare is a sphere at the light's
# marker drawn with M_CE_Flare, the flare bitmap facing the camera and added
# into the frame (build_ce_materials.py); the sphere's radius is the flare's.
# CE's other light terms are already in the lightmaps.
FLARE_MESH = "/Engine/BasicShapes/Sphere.Sphere"
FLARE_MATERIAL = "/Game/MJOLNIR/CE/M_CE_Flare.M_CE_Flare"
H2_SUN_MATERIAL = "/Game/MJOLNIR/CE/M_H2_SunFlare.M_H2_SunFlare"
SPHERE_RADIUS_CM = 50.0
FLARE_GAIN = 0.6   # the CE transparent masters' display gain


def ce_rotation(yaw, pitch, roll):
    """CE object rotation, row-major (as merge_ce_collision.py has it): yaw
    about z, then pitch and roll about the world's y and x axes."""
    cy, sy, cp, sp, cr, sr = (math.cos(yaw), math.sin(yaw), math.cos(pitch), math.sin(pitch),
                              math.cos(roll), math.sin(roll))
    rz = [[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]]
    ry = [[cp, 0, -sp], [0, 1, 0], [sp, 0, cp]]
    rx = [[1, 0, 0], [0, cr, -sr], [0, sr, cr]]

    def mul(a, b):
        return [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    return mul(mul(rx, ry), rz)


def h2_flight_limits(manifest, to_ue):
    """Translate a single Halo 2 BSP's aircraft bounds into level centimetres.

    All MCC multiplayer maps have one BSP. Never apply one BSP's limits to
    its neighbours. Zero means absent only in the original coordinates.
    """
    if not isinstance(manifest, dict) or manifest.get("source") != "halo2_mcc":
        return None
    bsps = manifest.get("bsps")
    if not isinstance(bsps, list) or len(bsps) != 1 or not isinstance(bsps[0], dict):
        return None
    bounds = bsps[0].get("flight_limits")
    if not isinstance(bounds, dict) or bounds.get("units") != "halo_wu":
        return None

    def valid(value):
        return type(value) in (int, float) and math.isfinite(value)

    out = {}
    for key in ("floor", "ceiling"):
        height = bounds.get(key)
        if valid(height) and height != 0:
            out[key] = to_ue([0, 0, height])[2]
    if "floor" in out and "ceiling" in out and out["floor"] >= out["ceiling"]:
        return None
    radius, center = bounds.get("radius"), bounds.get("center")
    if (valid(radius) and radius > 0 and isinstance(center, list)
            and len(center) == 3 and all(valid(v) for v in center)):
        out.update(radius=round(radius * WU_CM, 1), center=to_ue(center))
    return out or None


def _h2_lift_phantoms(phantoms):
    """Repair a crossed pair of lift and outlet capsules in object space.

    Some source materials put the outlet's push in the whole shaft and
    the upward push across its mouth. In the converted simulation that
    drives riders into a wall and then into the roof. Keep the original
    assignments unless *both* markers demonstrably fit the opposite tube.
    """
    if len(phantoms) != 2 or any("pill" not in p["shape"] for p in phantoms):
        return phantoms
    p, q = phantoms
    if p["negates_gravity"] != q["negates_gravity"] or p.get("phantom_flags") != q.get("phantom_flags"):
        return phantoms
    if not all(math.isfinite(x) and x > 0 for ph in phantoms for x in (*ph["direction"], ph["shape"]["radius"])):
        return phantoms

    def delta(p, q):
        return [a - b for a, b in zip(p, q)]

    def dot(p, q):
        return sum(a * b for a, b in zip(p, q))

    def aligned(push, tube):
        # The infinite axis of a correctly assigned marker should
        # intersect both end spheres, in either endpoint order.
        a, b = tube["pill"]
        r = tube["radius"]
        o, f = push["origin"], push["forward"]
        magnitude_sq = dot(f, f)
        if not (math.dist(a, b) > 0 and magnitude_sq > 0):
            return False
        for point in (a, b):
            v = delta(point, o)
            t = dot(v, f) / magnitude_sq
            if not math.dist(v, [t * c for c in f]) <= r:
                return False
        return True

    if aligned(p, p["shape"]) or aligned(q, q["shape"]):
        return phantoms
    if not (aligned(p, q["shape"]) and aligned(q, p["shape"])):
        return phantoms

    # The shaft starts at one marker and ends in the second capsule.
    # Stop it at the near side of the outlet. Otherwise the upward force
    # can take the rider back out of the outlet and hold them at the roof.
    for up, out in ((p, q), (q, p)):
        tube, mouth = out["shape"], up["shape"]
        r, s = tube["radius"], mouth["radius"]
        a, b = sorted(tube["pill"], key=lambda v: math.dist(v, up["origin"]))
        if not (math.dist(a, up["origin"]) <= r and math.dist(b, out["origin"]) <= s):
            continue
        c, d = mouth["pill"]
        span = delta(d, c)
        t = dot(delta(out["origin"], c), span) / dot(span, span)
        if not 0 <= t <= 1 or math.dist(delta(out["origin"], c), [t * x for x in span]) > s:
            continue
        height = math.dist(a, b)
        axis = [x / height for x in delta(b, a)]
        if dot(axis, up["forward"]) <= 0:
            continue
        length = dot(delta(out["origin"], a), axis) - r - s
        if not 0 < length < height:
            continue
        end = [x + length * component for x, component in zip(a, axis)]
        centre = [(x + y) / 2 for x, y in zip(a, end)]
        shortened = dict(tube, pill=[a, end], bounds=[centre, r + length / 2])
        return [dict(out, shape=mouth), dict(up, shape=shortened)]
    return phantoms


def h2_lifts(placement, to_ue, *, halo2=False):
    """Halo 2's lifts, jump pads and vents (placement.json `lifts`, from
    crate::h2::phantom) in Unreal space for MJOLNIRLevelLoader's lifts.lua:
    each phantom's shape (planes `n.p + d <= 0` inside, or a pill), the
    marker it pushes from and along, and its accelerations and top speeds
    in centimetres (per second, and per second squared), and a bounding
    sphere (x, y, z, radius) for the loader's nearness test."""
    out = []
    for lift in placement.get("lifts") or []:
        r = ce_rotation(*lift["rot"])
        s = lift.get("scale") or 1.0
        t = lift["pos"]

        def point(p):
            return to_ue([sum(r[k][j] * p[j] * s for j in range(3)) + t[k] for k in range(3)])

        def vector(v):
            w = [sum(r[k][j] * v[j] for j in range(3)) for k in range(3)]
            n = math.sqrt(sum(c * c for c in w)) or 1.0
            return [round(w[0] / n, 4), round(-w[1] / n, 4), round(w[2] / n, 4)]

        phantoms = lift["phantoms"]
        if halo2:
            phantoms = _h2_lift_phantoms(phantoms)
        for ph in phantoms:
            shape = ph["shape"]
            if "planes" in shape:
                planes = []
                for nx, ny, nz, d in shape["planes"]:
                    n = vector([nx, ny, nz])
                    on = point([-d * nx, -d * ny, -d * nz])   # the plane's point nearest the origin
                    planes.append(n + [round(-sum(n[k] * on[k] for k in range(3)), 1)])
                ue_shape = {"planes": planes}
            else:
                a, b = shape["pill"]
                ue_shape = {"pill": [point(a), point(b)], "radius": round(shape["radius"] * s * WU_CM, 1)}
            centre, radius = shape["bounds"]
            out.append({
                "asset": lift["asset"],
                **ue_shape,
                "bounds": point(centre) + [round(radius * s * WU_CM, 1)],
                "origin": point(ph["origin"]),
                "forward": vector(ph["forward"]),
                "center": [round(x * WU_CM, 1) for x in ph["center"]],
                "axis": [round(x * WU_CM, 1) for x in ph["axis"]],
                "direction": [round(x * WU_CM, 1) for x in ph["direction"]],
                "negates_gravity": ph["negates_gravity"],
            })
    return out


def staged_kill_volumes(placement, to_ue):
    """Reach/Gen4 kill & safe trigger volumes in Unreal cm for
    MJOLNIRLevelLoader's kill_floor.lua. Preserves the right-handed Blam box
    axes (forward, left = up x forward, up) with UE Y-reflection so
    `0 <= dot(p_ue - pos_ue, axis_ue) <= extent_cm` matches the original box,
    plus object-placed MP boundary volumes (`mp_filter.role`)."""
    out = []
    for v in placement.get("trigger_volumes") or []:
        if not isinstance(v, dict):
            continue
        is_kill = bool(v.get("is_kill")) or (
            v.get("kill_trigger_volume_index") is not None and int(v["kill_trigger_volume_index"]) >= 0
        )
        is_safe = bool(v.get("is_safe"))
        if not (is_kill or is_safe):
            continue
        obj_name = v.get("object_name") if v.get("object_name") is not None else v.get("object_name_index")
        if obj_name is not None and int(obj_name) >= 0:
            continue
        pos = v.get("position") or v.get("pos_wu") or v.get("pos")
        fwd = v.get("forward")
        up = v.get("up")
        ext = v.get("extents") or v.get("extents_wu")
        if not (pos and fwd and up and ext and len(pos) == 3 and len(fwd) == 3 and len(up) == 3 and len(ext) == 3):
            continue
        if not all(math.isfinite(float(c)) for c in (*pos, *fwd, *up, *ext)):
            continue
        if any(float(c) <= 0.0 for c in ext):
            continue
        fx, fy, fz = (float(c) for c in fwd)
        ux, uy, uz = (float(c) for c in up)
        flen = math.sqrt(fx * fx + fy * fy + fz * fz)
        ulen = math.sqrt(ux * ux + uy * uy + uz * uz)
        if flen < 1e-6 or ulen < 1e-6:
            continue
        fx, fy, fz = fx / flen, fy / flen, fz / flen
        ux, uy, uz = ux / ulen, uy / ulen, uz / ulen
        # Blam right-handed left = up x forward; orthogonalize up = forward x left.
        lx, ly, lz = uy * fz - uz * fy, uz * fx - ux * fz, ux * fy - uy * fx
        llen = math.sqrt(lx * lx + ly * ly + lz * lz)
        if llen < 1e-6:
            continue
        lx, ly, lz = lx / llen, ly / llen, lz / llen
        ux, uy, uz = fy * lz - fz * ly, fz * lx - fx * lz, fx * ly - fy * lx
        vname = str(v.get("name") or "")
        out.append({
            "name": vname,
            "shape": "box",
            "pos": to_ue([float(c) for c in pos]),
            "forward": [round(fx, 6), round(-fy, 6), round(fz, 6)],
            "left": [round(lx, 6), round(-ly, 6), round(lz, 6)],
            "up": [round(ux, 6), round(-uy, 6), round(uz, 6)],
            "extents": [round(float(e) * WU_CM, 2) for e in ext],
            "is_kill": is_kill,
            "is_safe": is_safe,
            "soft_kill": bool(v.get("soft_kill") or (is_kill and "soft" in vname.lower())),
        })

    # Object-placed Reach/Gen4 MP kill_volume / safe_volume / soft_kill_volume boundaries.
    for e in placement.get("entries") or []:
        mp = e.get("mp_filter")
        if not isinstance(mp, dict):
            continue
        role = str(mp.get("role") or "").lower()
        if role not in ("kill_volume", "safe_volume", "soft_kill_volume"):
            continue
        pos = e.get("pos")
        if not (isinstance(pos, (list, tuple)) and len(pos) == 3 and all(math.isfinite(float(c)) for c in pos)):
            continue
        px, py, pz = (float(c) for c in pos)
        ext = mp.get("area_extents")
        if isinstance(ext, dict):
            w = float(ext.get("width") or 0.0)
            l = float(ext.get("length") or 0.0)
            h = float(ext.get("height") or 0.0)
            d = float(ext.get("depth") or 0.0)
        elif isinstance(ext, (list, tuple)) and len(ext) >= 3:
            w = float(ext[0] or 0.0)
            l = float(ext[1] or 0.0)
            h = float(ext[2] or 0.0)
            d = float(ext[3] or 0.0) if len(ext) >= 4 else 0.0
        else:
            continue
        shape = str(mp.get("area_shape") or "box").lower()
        asset_name = str(e.get("asset") or role)
        vname = str(mp.get("location_name") or asset_name)
        is_kill = role in ("kill_volume", "soft_kill_volume")
        is_safe = role == "safe_volume"
        soft_kill = is_kill and (role == "soft_kill_volume" or "soft" in asset_name.lower() or "soft" in vname.lower())
        if shape in ("1", "sphere"):
            if w <= 0.0:
                continue
            out.append({
                "name": vname,
                "shape": "sphere",
                "pos": to_ue([px, py, pz]),
                "radius": round(w * WU_CM, 2),
                "is_kill": is_kill,
                "is_safe": is_safe,
                "soft_kill": soft_kill,
            })
        elif shape in ("2", "cylinder"):
            if w <= 0.0 or (h + d) <= 0.0:
                continue
            out.append({
                "name": vname,
                "shape": "cylinder",
                "pos": to_ue([px, py, pz]),
                "radius": round(w * WU_CM, 2),
                "top": round(h * WU_CM, 2),
                "bottom": round(d * WU_CM, 2),
                "is_kill": is_kill,
                "is_safe": is_safe,
                "soft_kill": soft_kill,
            })
        elif shape in ("3", "box", ""):
            if w <= 0.0 or l <= 0.0 or (h + d) <= 0.0:
                continue
            rot = e.get("rot") or [0.0, 0.0, 0.0]
            rm = ce_rotation(*(float(x) for x in rot[:3]))
            fx, fy, fz = rm[0][0], rm[1][0], rm[2][0]
            lx, ly, lz = rm[0][1], rm[1][1], rm[2][1]
            ux, uy, uz = rm[0][2], rm[1][2], rm[2][2]
            ox = px - 0.5 * w * fx - 0.5 * l * lx - d * ux
            oy = py - 0.5 * w * fy - 0.5 * l * ly - d * uy
            oz = pz - 0.5 * w * fz - 0.5 * l * lz - d * uz
            out.append({
                "name": vname,
                "shape": "box",
                "pos": to_ue([ox, oy, oz]),
                "forward": [round(fx, 6), round(-fy, 6), round(fz, 6)],
                "left": [round(lx, 6), round(-ly, 6), round(lz, 6)],
                "up": [round(ux, 6), round(-uy, 6), round(uz, 6)],
                "extents": [round(w * WU_CM, 2), round(l * WU_CM, 2), round((h + d) * WU_CM, 2)],
                "is_kill": is_kill,
                "is_safe": is_safe,
                "soft_kill": soft_kill,
            })
    return out


def staged_soft_ceilings(placement, to_ue):
    """Reach/Gen4 soft-ceiling, slip-surface & soft-kill planes/triangles
    transformed into Unreal cm using Blam's real_plane3d convention (`n.p - d = 0`, <= 0 blocked)."""
    out = []
    for c in placement.get("soft_ceilings") or []:
        if not isinstance(c, dict):
            continue
        planes = []
        for q in c.get("planes") or []:
            if not (isinstance(q, (list, tuple)) and len(q) == 4):
                continue
            if not all(math.isfinite(float(x)) for x in q):
                continue
            nx, ny, nz, d = (float(x) for x in q)
            nlen = math.sqrt(nx * nx + ny * ny + nz * nz)
            if nlen < 1e-6:
                continue
            nx, ny, nz, d = nx / nlen, ny / nlen, nz / nlen, d / nlen
            n_ue = [round(nx, 6), round(-ny, 6), round(nz, 6)]
            on = to_ue([d * nx, d * ny, d * nz])
            d_ue = round(sum(n_ue[k] * on[k] for k in range(3)), 1)
            planes.append([n_ue[0], n_ue[1], n_ue[2], d_ue])
        triangles = []
        for t in c.get("triangles") or []:
            if not (isinstance(t, (list, tuple)) and len(t) == 13):
                continue
            if not all(math.isfinite(float(x)) for x in t):
                continue
            v0 = to_ue([float(t[0]), float(t[1]), float(t[2])])
            v1 = to_ue([float(t[3]), float(t[4]), float(t[5])])
            v2 = to_ue([float(t[6]), float(t[7]), float(t[8])])
            nx, ny, nz, d = (float(t[9]), float(t[10]), float(t[11]), float(t[12]))
            nlen = math.sqrt(nx * nx + ny * ny + nz * nz)
            if nlen < 1e-6:
                continue
            nx, ny, nz, d = nx / nlen, ny / nlen, nz / nlen, d / nlen
            n_ue = [round(nx, 6), round(-ny, 6), round(nz, 6)]
            on = to_ue([d * nx, d * ny, d * nz])
            d_ue = round(sum(n_ue[k] * on[k] for k in range(3)), 1)
            triangles.append([
                round(v0[0], 2), round(v0[1], 2), round(v0[2], 2),
                round(v1[0], 2), round(v1[1], 2), round(v1[2], 2),
                round(v2[0], 2), round(v2[1], 2), round(v2[2], 2),
                n_ue[0], n_ue[1], n_ue[2], d_ue,
            ])
        if planes or triangles:
            entry = {
                "name": str(c.get("name") or ""),
                "kind": str(c.get("kind") or "soft_ceiling"),
                "planes": planes,
            }
            if triangles:
                entry["triangles"] = triangles
            out.append(entry)
    return out


def _read_optional_json(path):
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _clamp(v, lo, hi):
    return lo if v < lo else (hi if v > hi else v)


def _snde_gain(val, is_db):
    v = float(val)
    if not math.isfinite(v):
        return 0.0
    if is_db or v < 0.0:
        return 10.0 ** (_clamp(v, -100.0, 20.0) / 20.0)
    return max(0.0, v)


def _blam_plane_to_ue(plane, to_ue, convention="dot_minus_d_le_0"):
    """Transform a Blam half-space plane [nx, ny, nz, d] into UE cm matching
    clusters.lua (`dot(n_ue, p_ue) + d_ue <= 0`). Blam weather polyhedra
    store `dot(n, p) - d <= 0` (`dot_minus_d_le_0`)."""
    if not (isinstance(plane, (list, tuple)) and len(plane) >= 4):
        return None
    if not all(math.isfinite(float(c)) for c in plane[:4]):
        return None
    nx, ny, nz, d = (float(c) for c in plane[:4])
    nlen = math.sqrt(nx * nx + ny * ny + nz * nz)
    if nlen < 1e-6:
        return None
    nx, ny, nz, d = nx / nlen, ny / nlen, nz / nlen, d / nlen
    sign = -1.0 if convention == "dot_plus_d_le_0" else 1.0
    p0_blam = [sign * d * nx, sign * d * ny, sign * d * nz]
    on = to_ue(p0_blam)
    n_ue = [round(nx, 6), round(-ny, 6), round(nz, 6)]
    d_ue = round(-sum(n_ue[k] * on[k] for k in range(3)), 2)
    return [n_ue[0], n_ue[1], n_ue[2], d_ue]


def h2_sound_room_bsp(staging, zoned, zones, origin):
    """Give each collision leaf its sound zone before packing the level.

    This is the staged 3D tree, before the bake adds scenery collision.
    Children are signed, one-based indices: node (+), zone (-), or 0 for
    solid / no zone. Keep the original float32 planes in world units.
    """
    if not staging or not zones or len(zoned) != len(zones) or len(zones) > 32767:
        return None
    if len({(z["set"], z["fade"], tuple(z["levels"])) for z in zones}) == 1:
        return None
    # A second BSP needs a choice of active tree before the point query.
    by_cluster = {}
    for i, z in enumerate(zoned, 1):
        c = z.get("cluster")
        if z.get("bsp_index") != 0 or type(c) is not int or c < 0 or c in by_cluster:
            return None
        by_cluster[c] = i
    folder = os.path.join(staging, "bsp")
    graph = _read_optional_json(os.path.join(folder, "clusters_0.json"))
    leaves = graph.get("leaf_clusters") if isinstance(graph, dict) else None
    if not isinstance(leaves, list) or not leaves or any(type(c) is not int for c in leaves):
        return None
    try:
        with open(os.path.join(folder, "collision_0.bin"), "rb") as f:
            n, = struct.unpack("<I", f.read(4))
            if not 0 < n <= 32767:
                return None
            nodes = f.read(12 * n)
            m, = struct.unpack("<I", f.read(4))
            if not 0 < m <= 65536:
                return None
            planes = f.read(16 * m)
            count, = struct.unpack("<I", f.read(4))
    except (OSError, struct.error):
        return None
    if count != len(leaves) or not all(math.isfinite(v) for v, in struct.iter_unpack("<f", planes)):
        return None

    def child(c):
        if c >= 0:
            return c + 1 if c < n else 0
        leaf = c & 0x7fffffff
        if c == -1 or leaf >= count:
            return 0
        return -by_cluster.get(leaves[leaf], 0)

    # Two hex strings avoid creating a Lua table per node and per plane.
    # Only the current path is unpacked at run time.
    tree = bytearray()
    for plane, back, front in struct.iter_unpack("<iii", nodes):
        if not 0 <= plane < m:
            return None
        tree.extend(struct.pack("<Hhh", plane, child(back), child(front)))
    return {"origin": origin, "nodes": tree.hex(), "planes": planes.hex()}


def cluster_sky_override(sky):
    """A second sky sharing the main model. Keep fog in the same units and
    colour space as the distance fog in ce_material_spec. The light changes
    the sky's fill only. It must not change the baked sun or the sky mesh."""
    if (not isinstance(sky, dict) or type(sky.get("index")) is not int
            or not 0 < sky["index"] <= 0x7fff):
        return None

    def number(v):
        # These are single-precision fields in the source. Reject malformed
        # staging before computing luminance or converting world units to cm.
        return type(v) in (int, float) and abs(v) <= 3.4028235e38

    def rgb(v):
        return isinstance(v, list) and len(v) == 3 and all(number(x) and x >= 0 for x in v)

    out = {"index": sky["index"]}
    ambient = sky.get("outdoor_ambient")
    if isinstance(ambient, dict):
        color, power = ambient.get("color"), ambient.get("power")
        if rgb(color) and max(color) > 0 and number(power) and power > 0:
            out["skylight"] = {
                "color": [round(x / max(color), 5) for x in color],
                "scale": round(ambient_scale(color, power), 6),
            }
    fog = sky.get("outdoor_fog")
    if isinstance(fog, dict):
        color, opacity = fog.get("color"), fog.get("max_density")
        near, far = fog.get("start_distance"), fog.get("opaque_distance")
        if (rgb(color) and number(opacity) and 0 < opacity <= 1
                and number(near) and number(far) and 0 <= near < far):
            out["fog"] = {"color": color, "density": opacity,
                          "start_cm": near * WU_CM, "opaque_cm": far * WU_CM}
    return out if len(out) > 1 else None


def staged_cluster_graph(staging, placement, to_ue):
    """Build `cluster_graph` in Unreal cm relative to canvas origin for clusters.lua."""
    fj = _read_optional_json(os.path.join(staging, "fog.json"))
    sj = _read_optional_json(os.path.join(staging, "sounds_out", "sounds.json"))
    by_idx = {}
    portals_out = []
    skies = {}
    source = None

    def ensure(idx, bsp_idx=0):
        key = (int(bsp_idx), int(idx))
        return by_idx.setdefault(key, {"index": int(idx), "bsp_index": int(bsp_idx), "portals": []})

    cluster_files = sorted(glob.glob(os.path.join(staging, "bsp", "clusters_*.json")))
    for cpath in cluster_files:
        cj = _read_optional_json(cpath)
        if not isinstance(cj, dict):
            continue
        m_bsp = re.search(r"clusters_(\d+)\.json$", os.path.basename(cpath))
        file_bsp = int(cj.get("bsp_index", int(m_bsp.group(1)) if m_bsp else 0))
        for i, c in enumerate(cj.get("clusters") or []):
            if not isinstance(c, dict):
                continue
            idx = int(c.get("index", i))
            bsp_i = int(c.get("bsp_index", file_bsp))
            node = ensure(idx, bsp_i)
            portals = c.get("portals")
            if isinstance(portals, list):
                node["portals"] = [int(p) for p in portals if isinstance(p, (int, float))]
            if isinstance(c.get("sound_environment"), str) and c["sound_environment"]:
                node["sound_environment"] = c["sound_environment"]
            if isinstance(c.get("weather"), str) and c["weather"]:
                node["weather"] = c["weather"]
            if "sky_override" in c and source is None:
                source = staging_source(staging)
            if "sky_override" in c and source == "halo2_mcc":
                sky = cluster_sky_override(c["sky_override"])
                if sky:
                    key = str(sky.pop("index"))
                    node["sky"] = key
                    skies[key] = sky
            mn, mx = c.get("bounds_min"), c.get("bounds_max")
            if isinstance(mn, list) and isinstance(mx, list) and len(mn) >= 3 and len(mx) >= 3:
                u0, u1 = to_ue(mn[:3]), to_ue(mx[:3])
                node["bounds_min"] = [round(min(u0[k], u1[k]), 2) for k in range(3)]
                node["bounds_max"] = [round(max(u0[k], u1[k]), 2) for k in range(3)]
        for pt in cj.get("portals") or []:
            if not isinstance(pt, dict):
                continue
            p_bsp = int(pt.get("bsp_index", file_bsp))
            item = {
                "index": int(pt.get("index", len(portals_out))),
                "bsp_index": p_bsp,
                "cluster_a": int(pt.get("cluster_a", -1)),
                "cluster_b": int(pt.get("cluster_b", -1)),
                "flags": int(pt.get("flags", 0)),
            }
            if isinstance(pt.get("centroid"), list) and len(pt["centroid"]) >= 3:
                item["centroid"] = to_ue(pt["centroid"][:3])
            mn, mx = pt.get("bounds_min"), pt.get("bounds_max")
            if isinstance(mn, list) and isinstance(mx, list) and len(mn) >= 3 and len(mx) >= 3:
                u0, u1 = to_ue(mn[:3]), to_ue(mx[:3])
                item["bounds_min"] = [round(min(u0[k], u1[k]), 2) for k in range(3)]
                item["bounds_max"] = [round(max(u0[k], u1[k]), 2) for k in range(3)]
            portals_out.append(item)

    def apply_bounds_list(items, bsp_idx=0):
        for cb in items or []:
            if not isinstance(cb, dict) or "cluster" not in cb:
                continue
            mn, mx = cb.get("min"), cb.get("max")
            if isinstance(mn, list) and isinstance(mx, list) and len(mn) >= 3 and len(mx) >= 3:
                u0, u1 = to_ue(mn[:3]), to_ue(mx[:3])
                node = ensure(cb["cluster"], cb.get("bsp_index", bsp_idx))
                node["bounds_min"] = [round(min(u0[k], u1[k]), 2) for k in range(3)]
                node["bounds_max"] = [round(max(u0[k], u1[k]), 2) for k in range(3)]

    if isinstance(fj, dict):
        apply_bounds_list(fj.get("cluster_bounds"))
        for pl in fj.get("planes") or []:
            if isinstance(pl, dict):
                apply_bounds_list(pl.get("cluster_bounds"), int(pl.get("bsp_index", 0)))

    senvs = []
    if isinstance(sj, dict):
        is_db = str(sj.get("source") or "").startswith(("halo2", "halo3", "haloreach", "halo4"))
        for bz in sj.get("background_zones") or []:
            if not isinstance(bz, dict) or "cluster" not in bz:
                continue
            node = ensure(bz["cluster"], bz.get("bsp_index", 0))
            senv = bz.get("sound_environment")
            if isinstance(senv, str) and senv:
                node["sound_environment"] = senv
            mn, mx = bz.get("min"), bz.get("max")
            if "bounds_min" not in node and isinstance(mn, list) and isinstance(mx, list) and len(mn) >= 3 and len(mx) >= 3:
                u0, u1 = to_ue(mn[:3]), to_ue(mx[:3])
                node["bounds_min"] = [round(min(u0[k], u1[k]), 2) for k in range(3)]
                node["bounds_max"] = [round(max(u0[k], u1[k]), 2) for k in range(3)]
        raw_se = sj.get("sound_environments")
        if isinstance(raw_se, dict):
            for name, props in raw_se.items():
                if not isinstance(props, dict):
                    senvs.append({"name": name})
                    continue
                room_g = _snde_gain(props.get("room_intensity", 0.0), is_db)
                room_hf_g = _snde_gain(props.get("room_intensity_hf", 0.0), is_db)
                refl_g = _snde_gain(props["reflections_intensity"], is_db) if "reflections_intensity" in props else 0.0
                late_g = _snde_gain(props.get("reverb_intensity", 0.0), is_db)
                density = float(props.get("density", 1.0))
                diffusion = float(props.get("diffusion", 1.0))
                hf_ref = float(props.get("hf_reference", 5000.0)) or 5000.0
                decay = float(props.get("decay_time", 1.49))
                wet_gain = _clamp(room_g * max(late_g, refl_g, 0.35), 0.0, 1.0)
                lp_hz = _clamp(hf_ref * math.sqrt(max(room_hf_g, 1e-4)), 400.0, 20000.0)
                senvs.append({
                    "name": name,
                    **props,
                    "gain": round(_clamp(room_g, 0.0, 1.0), 4),
                    "gain_hf": round(_clamp(room_hf_g, 0.0, 1.0), 4),
                    "reflections_gain": round(_clamp(refl_g, 0.0, 3.16), 4),
                    "late_gain": round(_clamp(late_g, 0.0, 10.0), 4),
                    "density_norm": round(_clamp(density / 100.0 if density > 1.0 else density, 0.0, 1.0), 4),
                    "diffusion_norm": round(_clamp(diffusion / 100.0 if diffusion > 1.0 else diffusion, 0.0, 1.0), 4),
                    "wet_gain": round(wet_gain, 4),
                    "decay_time_s": round(_clamp(decay, 0.1, 20.0), 4),
                    "lowpass_cutoff_hz": round(lp_hz, 1),
                })
        elif isinstance(raw_se, list):
            senvs = [e for e in raw_se if isinstance(e, dict)]

    # Attach weather tag per cluster from placement["weather"] when present.
    if isinstance(placement, dict):
        for wblock in placement.get("weather") or []:
            if not isinstance(wblock, dict):
                continue
            wbsp = int(wblock.get("bsp_index", 0))
            raw_pal = wblock.get("palette")
            pal = ({int(p["index"]): (p.get("tag_path") or p.get("name"))
                    for p in raw_pal if isinstance(p, dict) and "index" in p}
                   if isinstance(raw_pal, list) else ({0: raw_pal} if isinstance(raw_pal, str) and raw_pal else {}))
            for cw in wblock.get("clusters") or []:
                if not isinstance(cw, dict) or "cluster" not in cw:
                    continue
                node = ensure(cw["cluster"], wbsp)
                wtag = pal.get(int(cw.get("weather_index", -1)))
                if isinstance(wtag, str) and wtag and "weather" not in node:
                    node["weather"] = wtag

    polys_out = []
    poly_sources = []
    if isinstance(fj, dict) and isinstance(fj.get("weather"), dict):
        conv = fj["weather"].get("plane_convention", "dot_minus_d_le_0")
        for p in fj["weather"].get("polyhedra") or []:
            poly_sources.append((p, conv))
    if not poly_sources and isinstance(placement, dict):
        for wblock in placement.get("weather") or []:
            if isinstance(wblock, dict):
                conv = wblock.get("plane_convention", "dot_minus_d_le_0")
                for p in wblock.get("polyhedra") or []:
                    poly_sources.append((p, conv))
    for i, (poly, conv) in enumerate(poly_sources):
        if not isinstance(poly, dict):
            continue
        planes = [tp for tp in (_blam_plane_to_ue(pl, to_ue, conv) for pl in (poly.get("planes") or [])) if tp]
        if not planes:
            continue
        item = {"name": str(poly.get("name") or f"weather_poly_{i}"), "planes": planes}
        if isinstance(poly.get("bsp_index"), int):
            item["bsp_index"] = poly["bsp_index"]
        ctr = poly.get("centre") or poly.get("center")
        rad = poly.get("radius")
        if isinstance(ctr, list) and len(ctr) >= 3 and isinstance(rad, (int, float)) and math.isfinite(float(rad)):
            r = abs(float(rad)) + 1.0
            u0 = to_ue([float(ctr[k]) - r for k in range(3)])
            u1 = to_ue([float(ctr[k]) + r for k in range(3)])
            item["bounds_min"] = [round(min(u0[k], u1[k]), 2) for k in range(3)]
            item["bounds_max"] = [round(max(u0[k], u1[k]), 2) for k in range(3)]
        polys_out.append(item)

    clusters_out = [by_idx[k] for k in sorted(by_idx) if "bounds_min" in by_idx[k] and "bounds_max" in by_idx[k]]
    if not clusters_out:
        return None
    return {
        "units": "ue_cm",
        "clusters": clusters_out,
        **({"skies": skies} if skies else {}),
        "portals": portals_out,
        "sound_environments": senvs,
        "weather_polyhedra": polys_out,
    }


def staged_skinned_anims(staging, code):
    """Build `skinned_anims` plan when manifest carries skeletal animation_graphs."""
    manifest = _read_optional_json(os.path.join(staging, "manifest.json")) or {}
    if not (manifest.get("animation_graphs") or []):
        return None
    plan = build_skinned_plan(staging, code=(code.upper() if code else None))
    return plan if plan.get("assets") else None


def staged_niagara_fx(placement, to_ue):
    """Map staged VFX descriptors onto parametric `niagara_fx` runtime specs."""
    descs = placement.get("vfx_descriptors") or []
    if not descs:
        return None
    norm = []
    for d in descs:
        if not isinstance(d, dict):
            continue
        item = dict(d)
        if "position_cm" not in item:
            pos_wu = item.get("pos") or item.get("world_pos_wu")
            if isinstance(pos_wu, (list, tuple)) and len(pos_wu) == 3:
                item["position_cm"] = to_ue(pos_wu)
        norm.append(item)
    if not norm:
        return None
    manifest = build_niagara_manifest(norm, filter_unplaced=True)
    return manifest if manifest.get("emitters") else None


def staged_zone_sets(staging, to_ue, decor=None):
    """Build `zone_sets` streaming metadata in Unreal cm relative to canvas origin for zonesets.lua."""
    doc = _read_optional_json(os.path.join(staging, "zone_sets.json"))
    if not isinstance(doc, dict) or not (doc.get("zone_sets") or []):
        return None
    decor_list = decor if isinstance(decor, list) else []
    bsps_out = []
    for bsp in (doc.get("bsps") or []):
        if not isinstance(bsp, dict):
            continue
        item = dict(bsp)
        wb = item.get("world_bounds")
        if isinstance(wb, dict) and "min" in wb and "max" in wb:
            item["world_bounds_wu"] = wb
            pmin = to_ue(wb["min"])
            pmax = to_ue(wb["max"])
            item["world_bounds_cm"] = {
                "min": [min(pmin[i], pmax[i]) for i in range(3)],
                "max": [max(pmin[i], pmax[i]) for i in range(3)],
                "units": "ue_cm",
            }
        idx = item.get("index")
        fog_rel = item.get("fog") or (f"bsp/fog_{idx}.json" if isinstance(idx, int) else None)
        fog_doc = _read_optional_json(os.path.join(staging, str(fog_rel))) if fog_rel else None
        if isinstance(fog_doc, dict):
            atmo = {}
            if fog_doc.get("sky_clusters") is not None:
                atmo["sky_clusters"] = fog_doc["sky_clusters"]
            if isinstance(fog_doc.get("indoor_fog"), dict):
                atmo["indoor_fog"] = fog_doc["indoor_fog"]
            if isinstance(fog_doc.get("planes"), list) and fog_doc["planes"]:
                atmo["water_planes"] = fog_doc["planes"]
            wx = fog_doc.get("weather")
            if isinstance(wx, dict) and (wx.get("systems") or []):
                atmo["weather_systems"] = wx["systems"]
            if atmo:
                item["atmosphere"] = atmo
        bsps_out.append(item)
    if decor_list and len(bsps_out) > 1:
        for item in bsps_out:
            idx = item.get("index")
            if not isinstance(idx, int):
                continue
            pat = re.compile(rf"(?:^|[_-])bsp_?{idx}(?:\b|_|\.)", re.I)
            stems = []
            seen_stems = set()

            def _add_stem(val):
                if isinstance(val, str) and val and val not in seen_stems:
                    seen_stems.add(val)
                    stems.append(val)

            if isinstance(item.get("decor_meshes"), list):
                for m in item["decor_meshes"]:
                    _add_stem(m)
            _add_stem(item.get("decor_mesh"))

            for d in decor_list:
                if not isinstance(d, dict):
                    continue
                cand_id = str(d.get("id") or "")
                cand_mesh = str(d.get("mesh") or "")
                if d.get("bsp_index") != idx and not (pat.search(cand_id) or pat.search(cand_mesh)):
                    continue
                stem = cand_mesh.rsplit("/", 1)[-1].split(".", 1)[0] if cand_mesh else ""
                if not stem:
                    stem = cand_id
                _add_stem(stem)
                if cand_id and cand_id != stem:
                    _add_stem(cand_id)

            if stems:
                item["decor_meshes"] = stems
                if not item.get("decor_mesh"):
                    item["decor_mesh"] = stems[0]
    seams_out = []
    for seam in (doc.get("seams") or []):
        if not isinstance(seam, dict):
            continue
        item = dict(seam)
        if "bounds_min_cm" not in item and "bounds_min" in item:
            item["bounds_min_wu"] = item["bounds_min"]
            item["bounds_max_wu"] = item["bounds_max"]
            bmin = to_ue(item["bounds_min"])
            bmax = to_ue(item["bounds_max"])
            cm_min = [min(bmin[i], bmax[i]) for i in range(3)]
            cm_max = [max(bmin[i], bmax[i]) for i in range(3)]
            item["bounds_min_cm"] = cm_min
            item["bounds_max_cm"] = cm_max
            item["bounds_min"] = cm_min
            item["bounds_max"] = cm_max
        seams_out.append(item)
    return {
        "units": "ue_cm",
        "bsps": bsps_out,
        "zone_sets": doc.get("zone_sets") or [],
        "seams": seams_out,
        "initial_zone_set": doc.get("initial_zone_set", 0),
    }


def staged_cinematics(staging, delta=None, to_ue=None):
    """Build `cinematics` runtime metadata for cinematics.lua (`position` stays
    in shifted Blam world units because Cinematics.blamToUePos multiplies by 304.8;
    `position_cm` is also emitted when `to_ue` is provided)."""
    doc = _read_optional_json(os.path.join(staging, "cinematics.json"))
    if not isinstance(doc, dict):
        return None
    if not any(doc.get(k) for k in ("camera_points", "flags", "recorded_animations", "lighting_refs")):
        return None
    dx, dy, dz = (float(delta[0]), float(delta[1]), float(delta[2])) if (delta and len(delta) >= 3) else (0.0, 0.0, 0.0)

    def _xform_items(items):
        out = []
        for raw in items or []:
            if not isinstance(raw, dict):
                out.append(raw)
                continue
            item = dict(raw)
            pos = item.get("position") if isinstance(item.get("position"), (list, tuple)) else item.get("pos")
            if isinstance(pos, (list, tuple)) and len(pos) >= 3 and all(math.isfinite(float(c)) for c in pos[:3]):
                p_wu = [float(pos[0]), float(pos[1]), float(pos[2])]
                item["position"] = [round(p_wu[0] + dx, 4), round(p_wu[1] + dy, 4), round(p_wu[2] + dz, 4)]
                if to_ue is not None:
                    item["position_cm"] = to_ue(p_wu)
            out.append(item)
        return out

    return {
        "camera_points": _xform_items(doc.get("camera_points")),
        "flags": _xform_items(doc.get("flags")),
        "recorded_animations": doc.get("recorded_animations") or [],
        "lighting_refs": doc.get("lighting_refs") or [],
    }


def staged_ai_encounters(staging, to_ue, yaw_ue):
    """Build `ai_encounters` runtime metadata in UE cm / degrees from staging `ai_squads.json`."""
    doc = _read_optional_json(os.path.join(staging, "ai_squads.json"))
    if not isinstance(doc, dict):
        return None
    keys = ("characters", "squad_groups", "squads", "zones", "objectives", "point_sets", "command_lists")
    if not any(doc.get(k) for k in keys):
        return None

    squads_out = []
    for sq in (doc.get("squads") or []):
        if not isinstance(sq, dict):
            continue
        item = dict(sq)
        pts = sq.get("spawn_points")
        if isinstance(pts, list):
            item["spawn_points"] = [
                to_ue(pt) for pt in pts if isinstance(pt, list) and len(pt) >= 3
            ]
        squads_out.append(item)

    zones_out = []
    for z in (doc.get("zones") or []):
        if not isinstance(z, dict):
            continue
        z_out = dict(z)
        areas_out = []
        for ar in (z.get("areas") or []):
            if not isinstance(ar, dict):
                continue
            a_out = dict(ar)
            ctr = ar.get("center")
            if isinstance(ctr, list) and len(ctr) >= 3:
                a_out["center"] = to_ue(ctr)
            rad = ar.get("radius")
            if isinstance(rad, (int, float)):
                a_out["radius_cm"] = round(float(rad) * 304.8, 1)
            areas_out.append(a_out)
        z_out["areas"] = areas_out

        fps_out = []
        for fp in (z.get("firing_positions") or []):
            if not isinstance(fp, dict):
                continue
            f_out = dict(fp)
            pos = fp.get("position")
            if isinstance(pos, list) and len(pos) >= 3:
                f_out["position"] = to_ue(pos)
            facing = fp.get("facing_rad")
            if isinstance(facing, list) and len(facing) >= 1 and isinstance(facing[0], (int, float)):
                f_out["yaw_deg"] = yaw_ue([float(facing[0]), 0.0, 0.0])
            fps_out.append(f_out)
        z_out["firing_positions"] = fps_out
        zones_out.append(z_out)

    point_sets_out = []
    for ps in (doc.get("point_sets") or []):
        if not isinstance(ps, dict):
            continue
        p_out = dict(ps)
        pts = ps.get("points")
        if isinstance(pts, list):
            p_out["points"] = [
                to_ue(pt) for pt in pts if isinstance(pt, list) and len(pt) >= 3
            ]
        point_sets_out.append(p_out)

    return {
        "units": "ue_cm",
        "engine": doc.get("engine") or "",
        "map_name": doc.get("map_name") or "",
        "characters": doc.get("characters") or [],
        "squad_groups": doc.get("squad_groups") or [],
        "squads": squads_out,
        "zones": zones_out,
        "objectives": doc.get("objectives") or [],
        "point_sets": point_sets_out,
        "command_lists": doc.get("command_lists") or [],
    }


def flare_decor(placement, texture_root, to_ue, *, halo2=False, machine_flares=None):
    """World-space sprites and, separately, markers that ride a moving node."""
    from ce_material_spec import asset_name

    out = []
    for index, e in enumerate(placement["entries"]):
        lights = e.get("lights") or []
        if not lights or e.get("kind") == "sky" or not e.get("pos"):
            continue
        r = ce_rotation(*(e.get("rot") or [0, 0, 0]))
        for light in lights:
            flare = light.get("lens_flare") or {}
            o = light.get("offset") or [0, 0, 0]
            pos = [e["pos"][k] + sum(r[k][j] * o[j] for j in range(3)) for k in range(3)]
            # The light's colour: CE's flares here carry no tint of their own.
            argb = light.get("color_lower_argb") or [0, 0, 0, 0]
            color = argb[1:4] if any(argb[1:4]) else (light.get("color_rgb") or [1, 1, 1])
            for refl in flare.get("reflections", []):
                if not refl.get("bitmap"):
                    continue
                tint = refl.get("tint_argb") or [0, 0, 0, 0]
                horizontal = flare.get("horizontal_scale", 1.0)
                if halo2:
                    # Only the central glow has a potentially non-square
                    # picture. Keep its larger axis inside the sphere.
                    vertical = flare.get("vertical_scale", 1.0)
                    if not refl.get("corona", True):
                        horizontal = vertical = 1.0
                    rgb = tint[1:4] if tint[0] > 0 else [1, 1, 1]
                    if not refl.get("ignore_light_color"):
                        rgb = [a*b for a, b in zip(rgb, color)]
                else:
                    vertical = horizontal
                    rgb = tint[1:4] if tint[0] > 0 and any(tint[1:4]) else color
                extent = max(horizontal, vertical)
                radius_cm = max(refl["radius"]) * extent * WU_CM
                if radius_cm <= 0:
                    continue
                s = round(radius_cm / SPHERE_RADIUS_CM, 4)
                t = asset_name("T_", os.path.splitext(refl["bitmap"])[0])
                brightness = max(refl.get("brightness") or [1.0])
                scalars = ({"Brightness": round(brightness, 4), "FlareDisplay": 1.0} if halo2
                           else {"Brightness": round(FLARE_GAIN * brightness, 4)})
                entry = {
                    "id": f"flare_{len(out)}",
                    "mesh": FLARE_MESH,
                    "pos": to_ue(pos),
                    "scale": [s, s, s],
                    "cast_shadow": False,
                    "materials": [{
                        "parent": FLARE_MATERIAL,
                        "textures": {"Flare": f"{texture_root}/{t}.{t}"},
                        "vectors": {"Tint": [round(c, 4) for c in rgb] + [1.0]},
                        "scalars": scalars,
                    }],
                }
                if halo2:
                    near, far = flare.get("fade_distance", [0, 0])
                    entry["materials"][0]["required"] = True
                    entry["materials"][0]["vectors"]["FlareShape"] = [
                        round(horizontal / extent, 6), round(vertical / extent, 6),
                        round(near * WU_CM, 3), round(far * WU_CM, 3),
                    ]
                # The light scaled by an object function (the beacons' 1 s
                # cosine): MJOLNIRLevelLoader scales the flare's brightness by
                # the same periodic function every frame.
                pulse = light.get("pulse")
                if pulse and pulse.get("function", 0) >= 2 and pulse.get("period", 0) > 0:
                    entry["pulse"] = {"param": "Brightness", "function": pulse["function"],
                                      "period": pulse["period"]}
                if halo2 and e.get("h2_door"):
                    # Never leave a light behind at a moving machine's
                    # initial position, even in a level without machines.
                    if machine_flares is not None and light.get("node"):
                        machine_flares.setdefault((index, light["node"]), []).append(entry)
                    continue
                out.append(entry)
    return out


DECAL_QUAD = "/Engine/BasicShapes/Plane.Plane"  # 100 cm square, facing +Z
DECAL_MATERIAL = "/Game/MJOLNIR/CE/M_CE_TransparentAlphaTwoSided.M_CE_TransparentAlphaTwoSided"
DECAL_ADD_MATERIAL = "/Game/MJOLNIR/CE/M_CE_TransparentAddTwoSided.M_CE_TransparentAddTwoSided"
DECAL_LIFT = 1.0  # cm off the surface
DECAL_CROP_GRID = 12  # samples a side when cropping a decal to its face
DECAL_CROP_DEPTH = 0.3  # m either side of the quad a surface counts as under it


def h2_sun_flares(placement, texture_root, to_ue, spec=None):
    """Pictures projected from a distant light. The staged light's yaw
    includes the sky rotation. All the pictures share its visibility."""
    from ce_material_spec import asset_name, h2_sun_reflections

    parent = H2_SUN_MATERIAL
    if spec and spec.get("h2_sun_flare"):
        if spec["root"] + "/Textures" != texture_root:
            raise ValueError("Sun flare material belongs to another map")
        parent = f"{spec['root']}/Materials/M_H2_SunFlare.M_H2_SunFlare"
    out = []
    for light, flare, part, radius, brightness in h2_sun_reflections(placement):
        yaw, pitch = light["yaw"], light["pitch"]
        source = [math.cos(pitch) * math.cos(yaw), -math.cos(pitch) * math.sin(yaw), math.sin(pitch)]
        t = asset_name("T_", os.path.splitext(part["bitmap"])[0])
        rx = ry = radius
        if part.get("corona"):
            rx *= flare.get("horizontal_scale", 1.0)
            ry *= flare.get("vertical_scale", 1.0)
        # Position 0 is on the light, 0.5 at screen centre and 1
        # opposite the light. The tint already includes its colour.
        axis = 1.0 - 2.0 * part.get("position", 0.0)
        tint = part.get("tint_argb") or [0.0]
        color = tint[1:4] if tint[0] > 0 else [1.0, 1.0, 1.0]
        out.append({
            "id": f"h2_sun_flare_{len(out)}",
            "mesh": DECAL_QUAD,
            "pos": to_ue([0, 0, 0]),
            "cast_shadow": False,
            "materials": [{
                "parent": parent,
                "required": True,
                "bounds_scale": 5000.0,
                "textures": {"Flare": f"{texture_root}/{t}.{t}"},
                "vectors": {
                    "SourceDirection": [round(n, 7) for n in source] + [0.0],
                    "FlareShape": [round(rx, 6), round(ry, 6), round(axis, 6), 0.0],
                    "Tint": [round(c, 5) for c in color] + [1.0],
                },
                "scalars": {"Brightness": round(brightness, 6), "SkyFollow": 1.0},
            }],
        })
    return out


def closest_on_triangles(p, a, b, c):
    """The closest point to p on each triangle (a, b, c: (n, 3)), as (n, 3)
    (Ericson, Real-Time Collision Detection 5.1.5, vectorised)."""
    import numpy as np
    ab, ac, ap = b - a, c - a, p - a
    d1, d2 = (ab * ap).sum(1), (ac * ap).sum(1)
    bp, cp = p - b, p - c
    d3, d4 = (ab * bp).sum(1), (ac * bp).sum(1)
    d5, d6 = (ab * cp).sum(1), (ac * cp).sum(1)
    va, vb, vc = d3 * d6 - d5 * d4, d5 * d2 - d1 * d6, d1 * d4 - d3 * d2
    den = va + vb + vc
    den = np.where(np.abs(den) > 1e-12, den, 1e-12)
    out = a + ab * (vb / den)[:, None] + ac * (vc / den)[:, None]
    safe = lambda x, y: x / np.where(np.abs(y) > 1e-12, y, 1e-12)
    cases = [
        ((d4 - d3 >= 0) & (d5 - d6 >= 0) & (va <= 0), b + (c - b) * safe(d4 - d3, (d4 - d3) + (d5 - d6))[:, None]),
        ((vb <= 0) & (d2 >= 0) & (d6 <= 0), a + ac * safe(d2, d2 - d6)[:, None]),
        ((d6 >= 0) & (d5 <= d6), c),
        ((vc <= 0) & (d1 >= 0) & (d3 <= 0), a + ab * safe(d1, d1 - d3)[:, None]),
        ((d3 >= 0) & (d4 <= d3), b),
        ((d1 <= 0) & (d2 <= 0), a),
    ]
    for mask, point in cases:
        out = np.where(mask[:, None], point, out)
    return out


def ray_hit(v0, e1, e2, origin, d):
    """The first of the triangles (corner v0, edges e1, e2) along d from
    origin: (index, metres), or (None, None)."""
    import numpy as np
    pv = np.cross(d, e2)
    det = np.einsum("ij,ij->i", e1, pv)
    ok = np.abs(det) > 1e-9
    inv = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
    tv = origin - v0
    u = np.einsum("ij,ij->i", tv, pv) * inv
    qv = np.cross(tv, e1)
    v = (qv @ d) * inv
    t = np.einsum("ij,ij->i", e2, qv) * inv
    hit = ok & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 1e-4)
    if not hit.any():
        return None, None
    k = int(np.where(hit, t, np.inf).argmin())
    return k, float(t[k])


def h2_decal_warning(placement):
    """Old stages can still be previewed, but they lost the projection in the tag."""
    missing = sum(1 for d in placement.get("decals") or [] if d.get("texture") and not d.get("projection"))
    if missing:
        noun = "decal" if missing == 1 else "decals"
        return (f"Missing projection data for {missing} Halo 2 {noun}. Size, turn or picture may be wrong. "
                "Run `mjolnir cache stage` with a CLI that exports decal projections, "
                "then rebuild the level and textures.")


def h2_decal_axis(projection, normal):
    """Picture U on a surface. Do the turn in Halo space before mirroring Y."""
    import numpy as np
    mirror = np.array([1.0, -1.0, 1.0])
    n = normal * mirror
    turn = projection.get("turn")
    if turn is None:
        v = np.asarray(projection["cast"])
        along = v - n * (v @ n)
        if np.linalg.norm(along) > 1e-6:
            return mirror * along / np.linalg.norm(along)
        # A perpendicular cast has no preferred tangent.
        turn = 0.0
    axis = np.eye(3)[np.argmin(np.abs(n))]
    tangent = n * (axis @ n) - axis
    tangent /= np.linalg.norm(tangent)
    return mirror * (math.cos(turn) * tangent + math.sin(turn) * np.cross(n, tangent))


def decal_decor(placement, scene_gltf, texture_root, delta):
    """Lay a decal quad on its surface. Halo 2 supplies the cast direction,
    turn, dimensions and registration. For older stages use the bitmap's
    aspect and the placement angles. Halo 3 uses its own projection below.
    Search the triangles whose bounds are within 3 m by true distance.
    Using triangle centres put Zanzibar's flywheel sign on the wrong face.
    """
    decals = placement.get("decals") or []
    if not decals or not scene_gltf or not os.path.exists(scene_gltf):
        return []
    import numpy as np
    from ce_material_spec import asset_name
    from upgrade_ce_map import ray_room, scene_triangles
    tris = scene_triangles({"scene": os.path.dirname(scene_gltf)})
    lo, hi = tris.min(axis=1), tris.max(axis=1)
    nrm = np.cross(tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0])
    nrm /= np.linalg.norm(nrm, axis=1, keepdims=True) + 1e-12
    unit = 3.048
    out = []
    for i, d in enumerate(decals):
        # A decal that says how it projects (Halo 3's `up` with `left`) is a
        # mesh of the surfaces it covers instead (merge_ce_scene.py).
        if not d.get("texture") or (d.get("up") and d.get("left")):
            continue
        p = [d["pos"][k] + delta[k] for k in range(3)]
        g = np.array([p[0], p[2], -p[1]]) * unit
        gap = np.maximum(np.maximum(lo - g, g - hi), 0.0)
        near = np.where(np.linalg.norm(gap, axis=1) < 3.0)[0]
        if not len(near):
            continue
        v0, e1, e2 = tris[near, 0], tris[near, 1] - tris[near, 0], tris[near, 2] - tris[near, 0]
        # Halo 3 projects a decal along minus its rotation's up (`up`, in
        # Halo axes): the first surface that way, cast from a little behind
        # the point. Snapped to the nearest surface instead, Guardian's
        # floor stains climbed the pillars beside them.
        hit = None
        up = d.get("up")
        if up:
            u = np.array([up[0], up[2], -up[1]], dtype=float)
            u /= np.linalg.norm(u) + 1e-12
            k, t = ray_hit(v0, e1, e2, g + u * 0.25, -u)
            if k is not None and t < 0.25 + 2 * float(d.get("radius") or 0.5) * unit:
                hit = (k, g + u * 0.25 - u * t, u)
        if hit:
            j, g, u = hit
            ng = nrm[near[j]]
            if float(ng @ u) < 0:
                ng = -ng
        else:
            q = closest_on_triangles(g, tris[near, 0], tris[near, 1], tris[near, 2])
            j = int(np.argmin(np.linalg.norm(q - g, axis=1)))
            ng = nrm[near[j]]
            if ray_room(v0, e1, e2, g, -ng, 0.02) > ray_room(v0, e1, e2, g, ng, 0.02):
                ng = -ng
            g = q[j]
        # Halo 3 leaves the decal off a surface turned further from its
        # projection than the decal's cull angle: Guardian's water stain
        # cast sideways at a pillar drew a dark smear over the pillar's
        # angled face, which MCC leaves clean.
        cull = float(d.get("cull_angle") or 0.0)
        if up and 0.0 < cull < 180.0 and float(np.dot(ng, u)) < math.cos(math.radians(cull)):
            continue
        n = np.array([ng[0], ng[2], ng[1]])  # Unreal axes = glTF (x, z, y)
        projection = d.get("projection")
        if projection:
            # The mark is on the side the ray enters.
            dx, dy, dz = projection["cast"]
            if n @ [dx, -dy, dz] > 0:
                n = -n
        pos = np.array([g[0], g[2], g[1]]) * 100.0 + n * DECAL_LIFT
        # A decal that says which way its bitmap's width runs (Halo 3's
        # rotation left axis, in Halo axes) lies that way on the surface.
        # Halo 3 projects along minus the rotation's up with minus its
        # forward as the projection's up, so the bitmap's u grows along
        # minus left and its v along minus forward: the plane's U runs
        # along local x and V along local y (n x x, here +forward), so x
        # takes minus left. Along plus left every Halo 3 decal turned half
        # round (Guardian's streaks dripped upward).
        left = d.get("left")
        lx = None
        if left:
            lx = -np.array([left[0], -left[1], left[2]], dtype=float)
            lx -= n * float(lx @ n)
            lx = lx / np.linalg.norm(lx) if np.linalg.norm(lx) > 1e-3 else None
        elif projection:
            lx = h2_decal_axis(projection, n)
        elif d.get("yaw") or d.get("pitch"):
            dy_rad = float(d.get("yaw") or 0) / 127.0 * math.pi
            dp_rad = float(d.get("pitch") or 0) / 127.0 * math.pi
            r_h = ce_rotation(dy_rad, dp_rad, 0.0)
            halo_neg_left = [-r_h[0][1], -r_h[1][1], -r_h[2][1]]
            lx = np.array([halo_neg_left[0], -halo_neg_left[1], halo_neg_left[2]], dtype=float)
            lx -= n * float(lx @ n)
            lx = lx / np.linalg.norm(lx) if np.linalg.norm(lx) > 1e-3 else None
        if lx is not None:
            x = lx
        elif abs(n[2]) < 0.9:
            x = np.cross(n, [0.0, 0.0, 1.0])
            x /= np.linalg.norm(x)
        else:
            x = np.array([1.0, 0.0, 0.0]) - n * n[0]
            x /= np.linalg.norm(x)
        y = np.cross(n, x)
        pitch = math.degrees(math.asin(max(-1.0, min(1.0, x[2]))))
        yaw = math.degrees(math.atan2(x[1], x[0]))
        roll = math.degrees(math.atan2(-y[2], n[2]))
        if projection:
            if math.hypot(x[0], x[1]) < 1e-6:
                yaw, roll = math.degrees(math.atan2(-y[0], y[1])), 0.0
            sx, sy = (v * unit for v in projection["size"])
            # Registration is relative to the top left. V runs against Y.
            cx, cy = projection["center"]
            pos += (cx * x - cy * y) * unit * 100.0
        else:
            size = float(d.get("radius") or 0.5) * 2 * unit
            aspect = float(d.get("aspect") or 1.0)
            sx, sy = (size, size * aspect) if aspect <= 1.0 else (size / aspect, size)
        # Halo 3 draws a decal only on the surface inside its box; a flat
        # quad bigger than the face it lies on hangs past the face's edge
        # (Guardian's 4.9 m water stain on a pillar's front smeared across
        # the air beside it). Keep the part with a surface under it (within
        # DECAL_CROP_DEPTH, so uneven ground keeps its whole decal).
        xform = [1.0, 1.0, 0.0, 0.0]
        if hit:
            xg, yg = np.array([x[0], x[2], x[1]]), np.array([y[0], y[2], y[1]])
            span = np.linalg.norm(gap, axis=1) < max(3.0, 0.75 * max(sx, sy))
            w0, w1, w2 = tris[span, 0], tris[span, 1] - tris[span, 0], tris[span, 2] - tris[span, 0]
            wn = nrm[span]
            steps = (np.arange(DECAL_CROP_GRID) + 0.5) / DECAL_CROP_GRID - 0.5
            on = np.zeros((DECAL_CROP_GRID, DECAL_CROP_GRID), dtype=bool)
            for a, fa in enumerate(steps):
                for b, fb in enumerate(steps):
                    sp = g + xg * fa * sx + yg * fb * sy + ng * DECAL_CROP_DEPTH
                    k, tt = ray_hit(w0, w1, w2, sp, -ng)
                    on[a, b] = k is not None and tt < 2 * DECAL_CROP_DEPTH and abs(float(wn[k] @ ng)) > 0.5
            if on.any() and not on.all():
                ia, ib = np.where(on.any(axis=1))[0], np.where(on.any(axis=0))[0]
                cell = 1.0 / DECAL_CROP_GRID
                ax0, ax1 = steps[ia[0]] - cell / 2, steps[ia[-1]] + cell / 2
                by0, by1 = steps[ib[0]] - cell / 2, steps[ib[-1]] + cell / 2
                cx, cy, wx, wy = (ax0 + ax1) / 2, (by0 + by1) / 2, ax1 - ax0, by1 - by0
                pos = pos + (x * cx * sx + y * cy * sy) * 100.0
                # The plane's u runs along local x, its v against local y.
                xform = [wx, wy, cx + 0.5 - wx / 2, 0.5 - cy - wy / 2]
                sx, sy = sx * wx, sy * wy
        t = asset_name("T_", os.path.splitext(d["texture"])[0])
        # Max and add layers add; multiplies come baked for alpha blending.
        blend = 3 if int(d.get("blend_function") or 0) == 3 else 0
        out.append({"id": f"h2_decal_{i}", "mesh": DECAL_QUAD,
                    "pos": [round(float(v), 1) for v in pos], "rot": [round(pitch, 2), round(yaw, 2), round(roll, 2)],
                    "scale": [round(sx, 3), round(sy, 3), 1.0], "cast_shadow": False,
                    "materials": [{"parent": DECAL_ADD_MATERIAL if blend == 3 else DECAL_MATERIAL,
                                   "textures": {"Map0": f"{texture_root}/{t}.{t}"},
                                   "scalars": {"StageCount": 1, "ChicagoFlags": 0.0, "BlendFunction": float(blend),
                                               "FadeMode": 0.0},
                                   "vectors": {"Stage0Xform": [round(float(v), 4) for v in xform],
                                               "StageColorFunctions": [0, 0.0, 0.0, 0.0],
                                               "StageAlphaFunctions": [0, 0.0, 0.0, 0.0]}}]})
    return out


def spawn_seconds(e):
    """A pickup's or vehicle's respawn time: the placement's own, else its
    collection's (`collection_spawn_time`), else `mp_filter.spawn_time`
    (Reach/H4), else None for the game's default."""
    for key in ("spawn_time", "collection_spawn_time"):
        if (e.get(key) or 0) > 0:
            return int(e[key])
    mp = e.get("mp_filter")
    if isinstance(mp, dict) and (mp.get("spawn_time") or 0) > 0:
        return int(mp["spawn_time"])
    return None


def spawn_time(e, k):
    """`multiplayer data.spawn time` of placement `e`, the `k`-th of its
    kind. Halo 2 never brings back a placement whose own time is negative
    (Uplift's two overshields), which is what a spawn time of 0 does here."""
    mp = e.get("mp_filter") if isinstance(e.get("mp_filter"), dict) else {}
    if (e.get("spawn_time") or 0) < 0 or (mp.get("spawn_time") or 0) < 0:
        return "0"
    return str(spread(spawn_seconds(e) or DEFAULT_RESPAWN, k))


def ce_model_material(texture):
    """A CE model texture on the environment master, unlit by any lightmap."""
    stem = "T_" + os.path.splitext(texture)[0]
    return {"parent": CE_MODEL_MATERIAL, "textures": {"Base": f"{CTF_TEXTURES}/{stem}.{stem}"},
            "scalars": {"HasLightmap": 0.0, "HasPrimary": 0.0, "HasSecondary": 0.0, "HasMicro": 0.0,
                        "HasBump": 0.0, "HasSelfIllum": 0.0}}


def ctf_section(stands):
    """The level's `ctf` (the loader's flag look) and the stands' flag base
    decor, from `[(team, pos, yaw)]` in Unreal centimetres and degrees. A flag
    at home is drawn exactly on its stand, facing the stand's way (the flag
    object itself settles a little off it)."""
    flag = dict(FLAG_MESH)
    flag["materials"] = {team: [ce_model_material(f"flag_{team}.png"), ce_model_material("flag.png"),
                                ce_model_material("flag.png")]
                         for team in ("red", "blue")}
    decor = []
    for team, pos, _ in stands:
        p = FLAG_BASE_MESH["pos"]
        s = FLAG_BASE_MESH["scale"]
        decor.append({"id": f"flag_base_{team}", "mesh": FLAG_BASE_MESH["mesh"],
                      "pos": [round(pos[0] + p[0], 1), round(pos[1] + p[1], 1), round(pos[2] + p[2], 1)],
                      "scale": [s, s, s],
                      "materials": [ce_model_material("flag_base_strips.png"), ce_model_material("flag_base.png"),
                                    ce_model_material("flag_base_metal.png")]})
    section = {"flag": flag, "stands": [{"team": team, "pos": pos, "yaw": yaw} for team, pos, yaw in stands]}
    return section, decor


# The Unreal sun and sky light only light what Unreal draws lit: players,
# vehicles, weapons (the CE terrain carries its own baked light). Their level
# follows the CE sky's outdoor ambient light (colour x power): the template's
# sun 8 and sky light 3 are what Blood Gulch's ambient (0.87, 0.84, 0.75) x
# 0.2 looks right with, and other maps scale from there. Their colour is the
# lightmaps' (lightmap_tint): CE lit an object by the lightmap under it, and
# the sky's ambient colour can be anything (Infinity's test sky is pure
# yellow, (0.5, 0.5, 0), and its weapons and players came out yellow).
REFERENCE_AMBIENT = 0.2 * (0.2126 * 0.871 + 0.7152 * 0.843 + 0.0722 * 0.753)


def ambient_scale(color, power):
    lum = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]
    return power * lum / REFERENCE_AMBIENT


def sky_sun(placement):
    """CE's sun from the sky tag (halo2ue's placement.json, the sky entry's
    `lights`): the exterior light with the narrowest diameter (the sky's
    fill lights are tens of degrees wide and straight up). Returns
    `{"gltf": [x, y, z] towards the sun in glTF space, "rotation": (pitch,
    yaw) for the Unreal light, "color", "power"}`, or None without one.

    CE gives a light's direction as yaw and pitch, z up: towards the sun is
    (cos p cos y, cos p sin y, sin p); glTF is (x, z, -y) of that. Checked
    against CE's own lightmaps on Danger Canyon (2026-10-07): traced sun
    shadows cover 99% of CE's dark texels with this reading, 82-91% with the
    mirrored ones, and 93% with the lightmap's incident average, which blends
    the sun with the sky's fill and sits far too steep (87 against 35
    degrees there)."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    lights = [l for l in (sky or {}).get("lights", []) if l.get("affects_exteriors") and l.get("power", 0) > 0]
    if not lights:
        return None
    l = min(lights, key=lambda l: (l.get("diameter", 0.0), -l.get("power", 0.0)))
    yaw, pitch = l["yaw"], l["pitch"]
    cx, cy, cz = math.cos(pitch) * math.cos(yaw), math.cos(pitch) * math.sin(yaw), math.sin(pitch)
    # Unreal: (x, -y, z) of CE; the light shines along its forward vector,
    # away from the sun (sun_rotation's convention).
    ue_pitch = -math.degrees(pitch)
    ue_yaw = math.degrees(math.atan2(cy, -cx))
    return {"gltf": [cx, cz, -cy], "rotation": (round(ue_pitch, 1), round(ue_yaw, 1)),
            "color": l.get("color"), "power": l.get("power")}


def sun_rotation(scene_gltf):
    """The directional light's (pitch, yaw) from CE's own lighting.

    Object shadows have to fall the way the lightmaps' shadows do. CE stores
    each lightmap vertex's incident direction (the dominant light, towards it,
    exported as _INCIDENT for the bump term); over flat, brightly lit ground
    that is the sun. A night map with no strong sun comes out overhead.
    Returns None without the data."""
    try:
        import numpy as np
    except ImportError:
        return None
    try:
        with open(scene_gltf, encoding="utf-8") as _fh:
            g = json.load(_fh)
    except OSError:
        return None
    base = os.path.dirname(scene_gltf)
    bufs = []
    for b in g["buffers"]:
        with open(os.path.join(base, b["uri"]), "rb") as _fh:
            bufs.append(_fh.read())

    def accessor(i):
        a = g["accessors"][i]
        bv = g["bufferViews"][a["bufferView"]]
        off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(bufs[bv["buffer"]], dtype="f4", count=a["count"] * 3, offset=off).reshape(-1, 3)

    total = np.zeros(3)
    for mesh in g["meshes"]:
        for prim in mesh["primitives"]:
            at = prim["attributes"]
            if "_INCIDENT" not in at or "NORMAL" not in at:
                continue
            inc = accessor(at["_INCIDENT"]).astype(np.float64)
            length = np.linalg.norm(inc, axis=1)
            flat = (accessor(at["NORMAL"])[:, 1] > 0.95) & (length > 0.5)   # glTF is y-up
            # Summed raw, so a vertex weighs by how directional its light is.
            total += inc[flat].sum(axis=0)
    if not total.any():
        return None
    gx, gy, gz = total / np.linalg.norm(total)
    towards = (gx, gz, gy)   # glTF (x, y, z) is Unreal (x, z, y), as mesh_rewrite places it
    # The light shines along its forward vector, away from the sun.
    pitch = math.degrees(math.asin(max(-1.0, min(1.0, -towards[2]))))
    yaw = math.degrees(math.atan2(-towards[1], -towards[0]))
    return round(pitch, 1), round(yaw, 1)


def lightmap_tint(staging):
    """The colour of a map's light: its lightmap pages' mean over the texels
    that are lit (luminance over 0.05) and not clipped (no channel at 1),
    scaled to a maximum of 1. None without the pages or Pillow."""
    try:
        import numpy as np
        from PIL import Image
    except ImportError:
        return None
    try:
        with open(os.path.join(staging, "manifest.json"), encoding="utf-8") as _fh:
            manifest = json.load(_fh)
    except OSError:
        return None
    total, count = np.zeros(3), 0
    for bsp in manifest.get("bsps", []):
        for page in bsp.get("lightmap_pages", []):
            path = os.path.join(staging, "textures", page)
            if not os.path.exists(path):
                continue
            a = np.asarray(Image.open(path).convert("RGB"), dtype=np.float64).reshape(-1, 3) / 255.0
            lit = (a @ [0.2126, 0.7152, 0.0722] > 0.05) & (a.max(axis=1) < 0.99)
            total += a[lit].sum(axis=0)
            count += int(lit.sum())
    if not count or total.max() <= 0:
        return None
    return [round(float(c), 3) for c in total / total.max()]


def lightmap_sun(scene_gltf, staging, bake_dir, sun=None):
    """The level's lightmap in CE's shadow and in its sun, from lightmapped
    vertices facing the sun, split by the bake's traced sun visibility
    (lightmap_bake, green: under 0.1 shadow, over 0.9 sun): `levels`, the
    luminance in each (MJOLNIRMaterials SUN_WEIGHT_CODE's LightmapSun), and
    `colour`, the sunlit lightmap's colour scaled to a maximum of 1.

    The shadow level is the lower quartile, not the median: the bake has
    lamp-lit interiors in shadow too (Blood Gulch's median 0.42, its quartile
    0.19, the level picked by eye). A texel near it gives up none of its
    colour to the Unreal sun, so an object's shadow there does not darken a
    baked one a second time. None without the scene, the bake or enough of
    either."""
    try:
        import numpy as np
        from PIL import Image
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        from ce_material_spec import asset_name
    except ImportError:
        return None
    try:
        with open(scene_gltf, encoding="utf-8") as _fh:
            g = json.load(_fh)
        with open(os.path.join(staging, "manifest.json"), encoding="utf-8") as _fh:
            bsps = json.load(_fh).get("bsps") or []
        zs_path = os.path.join(staging, "zone_sets.json")
        active = None
        if os.path.exists(zs_path):
            with open(zs_path, encoding="utf-8") as _fh:
                zs = json.load(_fh)
            sets = zs.get("zone_sets") or []
            init_idx = zs.get("initial_zone_set", 0)
            chosen = next((z for z in sets if isinstance(z, dict) and z.get("index") == init_idx), None) or (sets[0] if sets else None)
            if isinstance(chosen, dict) and chosen.get("bsp_indices"):
                active = {int(i) for i in chosen["bsp_indices"]}
        pages = list(dict.fromkeys(
            p for b in bsps
            if active is None or b.get("index") in active
            for p in (b.get("lightmap_pages") or [])
        ))
    except (OSError, KeyError, IndexError):
        return None
    if (not pages and not any(((m.get("extras") or {}).get("halo") or {}).get("lightmap_texture") for m in g.get("materials", []))) or not os.path.isdir(bake_dir or ""):
        return None
    base = os.path.dirname(scene_gltf)
    bufs = []
    for b in g["buffers"]:
        with open(os.path.join(base, b["uri"]), "rb") as _fh:
            bufs.append(_fh.read())

    def accessor(i, n):
        a = g["accessors"][i]
        bv = g["bufferViews"][a["bufferView"]]
        off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(bufs[bv["buffer"]], dtype="f4", count=a["count"] * n, offset=off).reshape(-1, n)

    images = {}

    def image(path):
        if path not in images:
            try:
                images[path] = np.asarray(Image.open(path).convert("RGB"), dtype=np.float64) / 255.0
            except OSError:
                images[path] = None
        return images[path]

    def sample(img, uv):
        h, w = img.shape[:2]
        x = np.clip((uv[:, 0] % 1.0 * w).astype(int), 0, w - 1)
        y = np.clip((uv[:, 1] % 1.0 * h).astype(int), 0, h - 1)
        return img[y, x]

    # CE's sun, as sun_rotation finds it (glTF space, towards the sun).
    total, data = np.zeros(3), []
    for mesh in g["meshes"]:
        for prim in mesh["primitives"]:
            at = prim["attributes"]
            mat = g["materials"][prim["material"]] if "material" in prim else {}
            name = mat.get("name", "")
            tail = name.rsplit("__lm", 1)
            lm_digits = tail[1].split("__bsp", 1)[0] if len(tail) == 2 else ""
            if not lm_digits.isdigit() or "TEXCOORD_1" not in at or "NORMAL" not in at:
                continue
            page_file = ((mat.get("extras") or {}).get("halo") or {}).get("lightmap_texture")
            if not page_file:
                idx = int(lm_digits)
                if idx >= len(pages):
                    continue
                page_file = pages[idx]
            n = accessor(at["NORMAL"], 3).astype(np.float64)
            if "_INCIDENT" in at:
                inc = accessor(at["_INCIDENT"], 3).astype(np.float64)
                flat = (n[:, 1] > 0.95) & (np.linalg.norm(inc, axis=1) > 0.5)
                total += inc[flat].sum(axis=0)
            data.append((page_file, n, accessor(at["TEXCOORD_1"], 2).astype(np.float64)))
    if not data or (sun is None and not total.any()):
        return None
    # The sky tag's sun when known (sky_sun), else the incident average.
    sun = np.asarray(sun, dtype=np.float64) if sun is not None else total / np.linalg.norm(total)
    shadow, sunlit, colours = [], [], []
    for page_file, n, uv in data:
        stem = os.path.splitext(page_file)[0]
        lm = image(os.path.join(staging, "textures", page_file))
        bake = image(os.path.join(bake_dir, asset_name("T_", stem) + ".png"))
        if lm is None or bake is None:
            continue
        facing = n @ sun > 0.5
        rgb = sample(lm, uv)
        lum = rgb @ [0.2126, 0.7152, 0.0722]
        vis = sample(bake, uv)[:, 1]
        shadow.append(lum[facing & (vis < 0.1)])
        sunlit.append(lum[facing & (vis > 0.9)])
        colours.append(rgb[facing & (vis > 0.9)])
    shadow = np.concatenate(shadow) if shadow else np.zeros(0)
    sunlit = np.concatenate(sunlit) if sunlit else np.zeros(0)
    if len(shadow) < 50 or len(sunlit) < 50:
        return None
    levels = [round(float(np.percentile(shadow, 25)), 3), round(float(np.median(sunlit)), 3)]
    colour = np.median(np.concatenate(colours), axis=0)
    return {"levels": levels if levels[1] > levels[0] else None,
            "colour": [round(float(c), 3) for c in colour / colour.max()] if colour.max() > 0 else None}


def sun_mask(bake, root):
    """lightmap_bake's sun mask as the level's environment.sun_mask: the
    cooked texture (ce_material_spec.py cooks it under <root>/Textures) and
    its placement relative to the terrain actor; None without one."""
    for f in sorted(glob.glob(os.path.join(bake or "", "*_sunmask.json"))):
        with open(f, encoding="utf-8") as _fh:
            spec = json.load(_fh)
        name = os.path.splitext(os.path.basename(f))[0]
        return {"texture": f"{root}/Textures/{name}.{name}", **spec}
    return None


# `--no-sun-mask`: a level whose lightmaps the solver drew (its materials
# carry the sun's shares) leaves the sun mask out: the terrain copy's shadows
# are the sun's shadows there, and the mask's metre-wide transition would
# soften every one of them.
NO_SUN_MASK = False


def environment(template, placement, scene=None, staging=None, bake=None, root=None):
    env = json.loads(json.dumps(template))
    mask = sun_mask(bake, root) if root and not NO_SUN_MASK else None
    if mask:
        env["sun_mask"] = mask
    elif NO_SUN_MASK:
        # Explicit: the loader must not fall back to a trial's mask beside it.
        env["sun_mask"] = False
    sky_light = sky_sun(placement)
    rotation = sky_light["rotation"] if sky_light else (sun_rotation(scene) if scene else None)
    if rotation:
        env.setdefault("sun", {})
        env["sun"]["pitch"], env["sun"]["yaw"] = rotation
    light = (lightmap_sun(scene, staging, bake, sun=sky_light and sky_light["gltf"])
             if scene and staging and bake else None) or {}
    if light.get("levels"):
        env.setdefault("sun", {})["lightmap_sun"] = light["levels"]
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    amb = (sky or {}).get("outdoor_ambient") or {}
    color, power = amb.get("color"), amb.get("power")
    if not color or not power:
        return env
    k = ambient_scale(color, power)
    # Where the level has a real sun, the sunlit lightmap's colour: CE lit an
    # object by the lightmap under it. Otherwise the sky's ambient colour,
    # unless that is no colour of light at all (Infinity's test sky is
    # (0.5, 0.5, 0)): then the lightmaps' average. A dim "sunlit" level is sky
    # light (Danger Canyon's 0.42 came out blue), and an indoor map's average
    # is its lamps (Longest's purple).
    sunny = (light.get("levels") or [0, 0])[1] >= 0.8
    tint = light.get("colour") if sunny else None
    if not tint:
        tint = [round(c / max(color), 3) for c in color] if max(color) > 0 else [1, 1, 1]
        if min(tint) < 0.25:
            tint = (lightmap_tint(staging) if staging else None) or tint
    env.setdefault("sun", {})
    env["sun"]["intensity"] = round(env["sun"].get("intensity", 8.0) * k, 3)
    env["sun"]["color"] = tint
    # CE's own sun (colour x power, CE lightmap units): with the solver's
    # ambient page the masters rebuild each texel's sunlit lightmap from it.
    if sky_light and sky_light.get("color") and sky_light.get("power"):
        env["sun"]["ce_light"] = [round(c * sky_light["power"], 4) for c in sky_light["color"]]
    env.setdefault("skylight", {})
    env["skylight"]["intensity"] = round(env["skylight"].get("intensity", 3.0) * k, 3)
    env["skylight"]["color"] = tint
    return env


# CE world units to centimetres.
WU_CM = 304.8

# CE weather particle systems drawn with the game's own Niagara systems
# (MJOLNIRLevelLoader updateWeather), by a word in the tag path. The PNW snow
# fills a box around its component, which the loader keeps at the camera:
# one copy at its own flake size and brightness is a steady snowfall there.
# Six copies at size 6 and brightness 50 (tuned against a static copy seen
# from afar) buried the camera in glowing flakes (Coldsnap, 2026-10-10).
WEATHER_SYSTEMS = {
    "snow": {"system": "/Game/FX/Library/Environment/PNW/Atmospherics/Snow/"
                       "NS_PNW_AmbientFallingSnow_System.NS_PNW_AmbientFallingSnow_System",
             "copies": 1, "params": {"User.Mote Brightness": 1.0, "User.Snow Size": 1.0}},
    "blizzard": {"system": "/Game/FX/Library/Environment/PNW/Atmospherics/Snow/"
                           "NS_PNW_AmbientFallingSnow_System.NS_PNW_AmbientFallingSnow_System",
                 "copies": 1, "params": {"User.Mote Brightness": 1.0, "User.Snow Size": 1.0}},
    "flurry": {"system": "/Game/FX/Library/Environment/PNW/Atmospherics/Snow/"
                         "NS_PNW_AmbientFallingSnow_System.NS_PNW_AmbientFallingSnow_System",
               "copies": 1, "params": {"User.Mote Brightness": 1.0, "User.Snow Size": 1.0}},
}


def h2_weather(system):
    """Use a particle system assigned to a cluster. The shipped maps each
    have at most one. The loader follows the camera and hides it in dry
    clusters and inside the BSP's weather exclusion volumes."""
    if not system.get("clusters"):
        return None
    for particle in system.get("particles") or []:
        kind = particle.get("type")
        if kind == 1:
            return WEATHER_SYSTEMS["snow"]
        if kind == 2:
            # The camera rain effect loads but draws no drops in converted
            # levels. Simple rain draws a fixed number with no alpha input.
            # Spread those drops over a larger area to approximate coverage.
            bounds = particle.get("opacity") or []
            if not (isinstance(bounds, list) and len(bounds) == 2 and
                    all(type(x) in (int, float) and 0 <= x <= 1 for x in bounds) and
                    bounds[0] <= bounds[1] and bounds[1] > 0):
                continue
            return {"system": "/Game/FX/Library/Environment/PNW/Atmospherics/Rain/"
                              "NS_PNW_Rain_Simple.NS_PNW_Rain_Simple",
                    "copies": 1, "scale": round(min(8.0, math.sqrt(2.0 / sum(bounds))), 4)}
    return None


def srgb_to_linear(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


# The roof map's cell (cm, half a wu) and how far above the camera a
# ceiling keeps the weather out (cm): a room's or a tunnel's, not an
# overhang's far up a cliff. Each cell is sampled at its centre: at 2 wu a
# cell whose centre fell just outside Sidewinder's facility snowed over the
# room's edge (2026-10-13).
ROOF_CELL = 152.4
ROOF_REACH = 2500.0


def weather_roofs(staging, to_ue):
    """Where the level has a roof: {cell (cm), reach (cm), cells: {"ix,iy":
    [ceiling z, cm]}}, from the CE collision BSPs' downward-facing surfaces
    with a floor below them within the reach, sampled at each cell's centre,
    in Unreal centimetres (cell ix spans [ix, ix + 1) * cell). The loader
    hides the weather while a ceiling is above the camera within the reach.
    CE stops its particles at the weather polys over a room's openings (the
    BSP's weather polyhedra, mostly single planes, not volumes); the game's
    snow fills a box about the camera and fell through Coldsnap's roofs
    (2026-10-13). None without collision."""
    tris = collision_triangles(staging)
    if not tris:
        return None
    up, down = {}, {}
    for tri in tris:
        a, b, c = (to_ue(v) for v in tri)
        u = [b[i] - a[i] for i in range(3)]
        v = [c[i] - a[i] for i in range(3)]
        nz = u[0] * v[1] - u[1] * v[0]
        n = math.sqrt((u[1] * v[2] - u[2] * v[1]) ** 2 + (u[2] * v[0] - u[0] * v[2]) ** 2 + nz * nz)
        det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        # Unreal's y is CE's flipped, which turns the winding: up is -z here.
        if n == 0 or abs(nz / n) < 0.3 or abs(det) < 1e-6:
            continue
        target = up if nz < 0 else down
        xs, ys = (a[0], b[0], c[0]), (a[1], b[1], c[1])
        for ix in range(math.floor(min(xs) / ROOF_CELL), math.floor(max(xs) / ROOF_CELL) + 1):
            px = (ix + 0.5) * ROOF_CELL
            for iy in range(math.floor(min(ys) / ROOF_CELL), math.floor(max(ys) / ROOF_CELL) + 1):
                py = (iy + 0.5) * ROOF_CELL
                w1 = ((b[1] - c[1]) * (px - c[0]) + (c[0] - b[0]) * (py - c[1])) / det
                w2 = ((c[1] - a[1]) * (px - c[0]) + (a[0] - c[0]) * (py - c[1])) / det
                if min(w1, w2, 1 - w1 - w2) < 0:
                    continue
                target.setdefault((ix, iy), []).append(w1 * a[2] + w2 * b[2] + (1 - w1 - w2) * c[2])
    cells = {}
    for key, zs in down.items():
        floors = up.get(key, [])
        keep = sorted({round(z) for z in zs if any(0 < z - f <= ROOF_REACH for f in floors)})
        if keep:
            cells[f"{key[0]},{key[1]}"] = keep
    return {"cell": ROOF_CELL, "reach": ROOF_REACH, "cells": cells}


def use_captured_fog_light(source, env):
    """A live capture of Halo 2 sky fog already contains the loader's light scale."""
    sky = env.get("skylight")
    if (source == "halo2_mcc" and env.get("sky_fog") and sky
            and sky.get("realtime") is not False and not sky.get("cubemap")):
        # Applying that scale again clips the colour on weapons and vehicles.
        sky.setdefault("physical", True)


def sky_and_weather(placement, staging, to_ue=None):
    """The level's `sky_fog` and `weather` (environment keys), as far as it has
    them. A sky with no model (Coldsnap's) is its outdoor fog's colour: the
    masters fog the level towards it in CE's display colours and reach it at
    the opaque distance, so the loader's height fog starts there, in the same
    colour made linear (the masters' SRGB_TO_LINEAR). The weather is the
    particle system most of the BSP's clusters use, with the level's roofs
    (weather_roofs, given `to_ue`). Both come from ce_fog.py's
    fog.json, and the sky fog only where a cluster draws the sky: no cluster
    of Chill Out's does, so CE never shows its sky or the sky's outdoor fog
    (its rooms take the sky's indoor fog, ce_material_spec.sky_fog).

    A Halo 2 sky is covered by its tag's own fog alone, the staged `sky_fog`
    (Backwash at density 1, Tombstone at 0.15, no other map), at that
    density. The distance fog leaves it clear however dense it is: under
    Headlong's, density 1 from 130 world units, its painted clouds show."""
    out = {}
    try:
        with open(os.path.join(staging, "fog.json"), encoding="utf-8") as _fh:
            cefog = json.load(_fh)
    except (OSError, ValueError):
        cefog = {}
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    fog = (sky or {}).get("outdoor_fog") or {}
    source = staging_source(staging)
    # A distance fog at full density: everything past its opaque distance is
    # the fog's colour.
    opaque = source in CACHE_STAGED and fog.get("max_density", 0) >= 0.99
    if source == "halo2_mcc":
        if sky and "rot" not in sky:
            print("WARNING: this staging has neither the sky's rotation nor its own fog; "
                  "run `mjolnir cache stage` again")
        own = (sky or {}).get("sky_fog") or {}
        if own.get("color") and own.get("density", 0) > 0:
            whole = own["density"] >= 0.99
            # The masters fog the level's own surfaces already, so this
            # starts past all of them, short of the sky's mesh, as the
            # planar fog's fill does: from the opaque distance, Tombstone's
            # would lie over its far walls a second time. Where both fogs
            # are whole (Backwash) it starts at the opaque distance, and what
            # wears the game's materials goes under with the ground it is on.
            out["sky_fog"] = {"color": [round(srgb_to_linear(c), 6) for c in own["color"]],
                              "start": round(fog["opaque_distance"] * WU_CM, 1) if whole and opaque else H2_FOG_FILL["start"],
                              **({} if whole else {"max_opacity": round(own["density"], 3)})}
    # Halo 3's atmosphere fogs its sky too (`fogs_sky`): what the sky
    # model leaves uncovered (below the dome's rim) is the fog's colour.
    # Not over a dome the stager coloured from the sky model's own light
    # (`sky_dome`): that is the sky as seen, atmosphere and all, and an
    # opaque fog in front of it hid it and every layer before it.
    elif (sky and fog.get("color") and fog.get("max_density", 0) > 0
            and (opaque or (fog.get("fogs_sky") and not sky.get("sky_dome") and not sky.get("h3_sky_atmosphere"))
                 or (not sky.get("model") and cefog.get("sky_clusters", 0) > 0))):
        out["sky_fog"] = {"color": [round(srgb_to_linear(c), 6) for c in fog["color"]],
                          "start": round(fog.get("opaque_distance", 0.0) * WU_CM, 1)}
    try:
        systems = cefog["weather"]["systems"]
    except (KeyError, TypeError):
        systems = []
    if not systems and isinstance(placement, dict):
        for wblock in placement.get("weather") or []:
            if not isinstance(wblock, dict):
                continue
            raw_sys = wblock.get("systems") or wblock.get("palette")
            if isinstance(raw_sys, str) and raw_sys:
                systems.append({"system": raw_sys})
            elif isinstance(raw_sys, list):
                for s in raw_sys:
                    if isinstance(s, dict):
                        sys_name = s.get("system") or s.get("tag_path") or s.get("name")
                        if isinstance(sys_name, str) and sys_name:
                            systems.append({**s, "system": sys_name})
                    elif isinstance(s, str) and s:
                        systems.append({"system": s})
    for s in systems:
        sys_str = s.get("system") or ""
        if source == "halo2_mcc":
            effect = h2_weather(s)
        else:
            effect = next((v for k, v in WEATHER_SYSTEMS.items() if k in sys_str.lower()), None)
        if effect:
            out["weather"] = {**effect, "source": sys_str}
            roofs = source != "halo2_mcc" and to_ue and weather_roofs(staging, to_ue)
            if roofs:
                out["weather"]["roofs"] = roofs
            break
        print(f"  weather {sys_str}: no Unreal system for it, left out", file=sys.stderr)
    return out


def collision_triangles(staging):
    """The CE collision BSPs' surfaces as triangles in world units, from the
    staging export's bsp/collision_N.json and .bin; [] without them."""
    tris = []
    bsp = os.path.join(staging, "bsp")
    for name in sorted(os.listdir(bsp)) if os.path.isdir(bsp) else []:
        if not re.fullmatch(r"collision_\d+\.json", name):
            continue
        with open(os.path.join(bsp, name), encoding="utf-8") as _fh:
            meta = json.load(_fh)
        with open(os.path.join(bsp, name[:-5] + ".bin"), "rb") as _fh:
            data = _fh.read()
        arrays, off = {}, 0
        for key in meta["array_order"]:
            count = struct.unpack_from("<I", data, off)[0]
            size = meta["element_sizes"][key]
            arrays[key] = (data[off + 4:off + 4 + count * size], size, count)
            off += 4 + count * size
        vb, vs, vn = arrays["vertices"]
        verts = [struct.unpack_from("<3f", vb, i * vs) for i in range(vn)]
        eb, es, en = arrays["edges"]
        edges = [struct.unpack_from("<6i", eb, i * es) for i in range(en)]
        sb, ss, sn = arrays["surfaces"]
        for si in range(sn):
            first = struct.unpack_from("<i", sb, si * ss + 4)[0]
            ring, e = [], first
            for _ in range(64):
                start, end, forward, reverse, left, _right = edges[e]
                ring.append(start if left == si else end)
                e = forward if left == si else reverse
                if e == first:
                    break
            for k in range(1, len(ring) - 1):
                tris.append((verts[ring[0]], verts[ring[k]], verts[ring[k + 1]]))
    return tris


def point_triangle_distance(p, tri):
    """Distance from p to the closest point of a triangle (Ericson, Real-Time
    Collision Detection 5.1.5)."""
    a, b, c = tri
    sub = lambda u, v: (u[0] - v[0], u[1] - v[1], u[2] - v[2])
    dot = lambda u, v: u[0] * v[0] + u[1] * v[1] + u[2] * v[2]
    at = lambda o, u, t: (o[0] + u[0] * t, o[1] + u[1] * t, o[2] + u[2] * t)
    ab, ac, ap = sub(b, a), sub(c, a), sub(p, a)
    d1, d2 = dot(ab, ap), dot(ac, ap)
    if d1 <= 0 and d2 <= 0:
        q = a
    else:
        bp = sub(p, b)
        d3, d4 = dot(ab, bp), dot(ac, bp)
        cp = sub(p, c)
        d5, d6 = dot(ab, cp), dot(ac, cp)
        vc, vb, va = d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4
        if d3 >= 0 and d4 <= d3:
            q = b
        elif d6 >= 0 and d5 <= d6:
            q = c
        elif vc <= 0 and d1 >= 0 and d3 <= 0:
            q = at(a, ab, d1 / (d1 - d3))
        elif vb <= 0 and d2 >= 0 and d6 <= 0:
            q = at(a, ac, d2 / (d2 - d6))
        elif va <= 0 and d4 - d3 >= 0 and d5 - d6 >= 0:
            q = at(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6)))
        else:
            denom = va + vb + vc
            q = at(at(a, ab, vb / denom), ac, vc / denom)
    return math.dist(p, q)


def model_reach(path, unit_meters):
    """How far a staged model (glTF, metres, y up) reaches across from its
    origin, in world units: the farthest corner of its meshes' horizontal
    bounds. 0.0 without the file or a mesh."""
    try:
        with open(path, encoding="utf-8") as _fh:
            gltf = json.load(_fh)
    except (OSError, ValueError):
        return 0.0
    bounds = [gltf["accessors"][p["attributes"]["POSITION"]]
              for m in gltf.get("meshes", []) for p in m.get("primitives", [])
              if "POSITION" in p.get("attributes", {})]
    bounds = [b for b in bounds if "min" in b and "max" in b]
    if not bounds:
        return 0.0
    lo = [min(b["min"][i] for b in bounds) for i in range(3)]
    hi = [max(b["max"][i] for b in bounds) for i in range(3)]
    return max(math.hypot(x, z) for x in (lo[0], hi[0]) for z in (lo[2], hi[2])) / unit_meters


def ground_below(tris, x, y, top):
    """The highest up-facing collision surface under (x, y) no higher than
    `top` (world units), or None."""
    best = None
    for a, b, c in tris:
        # Up-facing in CE's frame: the staged rings run anticlockwise seen
        # from the side a surface faces (weather_roofs reads them the same).
        det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        if det <= 1e-9:
            continue
        w1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / det
        w2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / det
        if min(w1, w2, 1 - w1 - w2) < -1e-9:
            continue
        z = w1 * a[2] + w2 * b[2] + (1 - w1 - w2) * c[2]
        if z <= top and (best is None or z > best):
            best = z
    return best


def ground_rise(tris, pos, reach):
    """How much higher (world units) the ground gets within `reach` of an
    item at `pos` than under its origin (ITEM_LIFT's slope term); 0.0 when
    there is no ground under the origin."""
    if reach <= 0:
        return 0.0
    top = pos[2] + reach + ITEM_RISE_MARGIN
    near = [t for t in tris
            if min(v[0] for v in t) <= pos[0] + reach and max(v[0] for v in t) >= pos[0] - reach
            and min(v[1] for v in t) <= pos[1] + reach and max(v[1] for v in t) >= pos[1] - reach
            and min(v[2] for v in t) <= top]
    under = ground_below(near, pos[0], pos[1], top)
    if under is None:
        return 0.0
    high = under
    for r in (reach / 2, reach):
        for k in range(ITEM_RING_DIRECTIONS):
            t = 2 * math.pi * k / ITEM_RING_DIRECTIONS
            z = ground_below(near, pos[0] + r * math.cos(t), pos[1] + r * math.sin(t), top)
            if z is not None and z > high:
                high = z
    return high - under


def leans_with_ground(tris, pos, rot):
    """Whether a vehicle's staged rotation (`rot`, CE radians) stands it
    closer to square on the ground under its origin than upright would.
    Halo 2 leans Burial Mounds' turrets and Relic's Warthog with their
    slopes, and started upright the first turret stood 0.18 wu inside the
    hill and the Warthog 0.10 inside its dune. It leans others over level
    ground (District's Warthog 9 degrees) or a shaft (Containment's Banshees
    32): the lift that keeps an upright vehicle clear of the floor does not
    clear those, and a Banshee that starts in the floor is thrown."""
    x, y, step = pos[0], pos[1], 0.05
    near = [t for t in tris if all(min(v[i] for v in t) <= pos[i] + step and max(v[i] for v in t) >= pos[i] - step
                                   for i in (0, 1))]
    here, east, north = (ground_below(near, x + dx, y + dy, pos[2] + VEHICLE_GROUND)
                         for dx, dy in ((0, 0), (step, 0), (0, step)))
    if None in (here, east, north) or pos[2] - here > VEHICLE_GROUND:
        return False
    # (here - east, here - north, step) points along the ground's normal, so
    # this is the staged up against it, and `step` is straight up against it.
    up = [row[2] for row in ce_rotation(*rot)]
    return up[0] * (here - east) + up[1] * (here - north) + up[2] * step > step


def landing_nudge(tris, pos, facing):
    """How far along `facing` (CE radians) a teleporter's landing spot at
    `pos` (world units, on the floor) moves so a standing Spartan clears the
    collision by TELEPORTER_CLEARANCE: forward first, then back (negative);
    the clearest spot within reach when none does, 0.0 when it already does.
    Gephyrophobia's "teleport to" flags face the narrow mouth of their pads,
    0.19-0.21 from its sides, so forward only lost room and every pad raised
    teleporter_blocked (2026-10-07); back towards the pad's middle clears."""
    reach = TELEPORTER_CLEARANCE + TELEPORTER_NUDGE_MAX + SPARTAN_LIFT + SPARTAN_HEIGHT
    near = [t for t in tris
            if all(min(v[i] for v in t) - reach <= pos[i] <= max(v[i] for v in t) + reach for i in range(3))]
    # The sim places the shape SPARTAN_LIFT above the landing spot: sample its
    # axis from there, so the floor itself is never in the way.
    heights = [SPARTAN_LIFT + SPARTAN_RADIUS + k * (SPARTAN_HEIGHT - 2 * SPARTAN_RADIUS) / 4
               for k in range(5)]
    dx, dy = math.cos(facing), math.sin(facing)
    best = (-1.0, 0.0)
    steps = round(TELEPORTER_NUDGE_MAX / TELEPORTER_NUDGE_STEP)
    for k in [*range(steps + 1), *range(-1, -steps - 1, -1)]:
        d = k * TELEPORTER_NUDGE_STEP
        axis = [(pos[0] + dx * d, pos[1] + dy * d, pos[2] + h) for h in heights]
        clear = min((point_triangle_distance(p, t) for p in axis for t in near), default=math.inf)
        if clear >= TELEPORTER_CLEARANCE:
            return d
        if clear > best[0] + 1e-6:
            best = (clear, d)
    return best[1]


# CE sound classes (sound tag +0x04): music, cinematic_music.
CE_MUSIC_CLASSES = (32, 38)


def _resolve_sound_stem(sounds_dir, file):
    """Return the imported SoundWave asset stem if an audio file exists on disk, else None."""
    if not sounds_dir or not file or not isinstance(file, str):
        return None
    norm_rel = file.replace("\\", "/").lstrip("/")
    stem = os.path.basename(os.path.splitext(norm_rel)[0])
    if not stem:
        return None
    candidates = [os.path.join(sounds_dir, norm_rel), os.path.join(sounds_dir, "sounds", norm_rel)]
    candidates.extend(os.path.join(sounds_dir, "sounds", stem + ext) for ext in (".wav", ".ogg", ".opus"))
    for cand in candidates:
        if os.path.isfile(cand):
            return stem
    return None


def h2_background_detail(detail, sound):
    """Build a one-shot relative to the listener. The authored elevation
    changes its position. Pitch in cents changes the recording's speed."""
    distance = detail["distance"]
    near = max(sound["min_distance"], 0.001)
    far = sound["max_distance"]
    # At the outer edge the ramp reaches zero. One tag has the bounds
    # reversed, so the entire interval *below* that edge is silent.
    if (near <= far and min(distance) >= far) or (near > far and max(distance) <= far):
        return None
    listener = {"immediate": detail["immediate"]}
    if any(sound["pitch_cents"]):
        listener["pitch_cents"] = sound["pitch_cents"]
    if sound["gain_range_db"]:
        listener["gain_range_db"] = sound["gain_range_db"]
    if any(distance):
        # Both games use +X forward and +Z up. Unreal reverses Y.
        listener.update(distance=[round(v * WU_CM, 2) for v in distance],
                        yaw=[-v for v in detail["yaw"]], elevation=detail["pitch"],
                        inner=round(near * WU_CM, 2), outer=round(far * WU_CM, 2),
                        stereo=sound["channels"] == 2)
    return listener


def ambient_sounds(sounds_dir, root, to_ue, staging=None, entries=(), moving=None):
    """The level's ambient sound, for MJOLNIRLevelLoader: the BSP's background
    loops (2D, map-wide) and the sound scenery (3D loops at their CE
    positions, falling off over CE's distance bounds), as the SoundWaves
    unreal/MJOLNIRMaterials/Scripts/build_ce_sounds.py imports. With the
    staging and its placement entries, an emitter the native stager wrote
    on a machine's marker moves with the machine's part (ce_sounds.py
    emitter_motion), as ce_sounds.py's own emitters do."""
    with open(os.path.join(sounds_dir, "sounds.json"), encoding="utf-8") as _fh:
        manifest = json.load(_fh)
    if staging and manifest.get("source") in ("halo1_classic", "halo1_mcc"):
        from ce_sounds import emitter_motion
        for e in manifest.get("emitters") or []:
            if not e.get("motion"):
                m = emitter_motion(staging, entries, e)
                if m:
                    e["motion"] = m

    def wave(file):
        stem = _resolve_sound_stem(sounds_dir, file)
        return f"{root}/{stem}.{stem}" if stem else None

    def loops(lsnd):
        out = []
        for raw_track in manifest["loops"].get(lsnd, {}).get("tracks", []):
            if isinstance(raw_track, str):
                track = {"loop": raw_track, "gain": 1.0, "fade_in": 0.0}
            elif isinstance(raw_track, dict):
                track = raw_track
            else:
                continue
            snd = manifest["sounds"].get(track.get("loop") or "")
            if snd and (snd.get("loop") or (snd.get("files") or [])):
                out.append((track, snd))
        return out

    halo2 = manifest.get("source") in CACHE_STAGED
    h2_classes = manifest.get("source") == "halo2_mcc" and manifest.get("class_tables")
    lift = sound_lift(manifest) if halo2 else 1.0

    def detail_sounds(lsnd, **where):
        """A looping sound's detail sounds (Halo 2's lsnd: one-shots at
        random times, each a random one of its sound's variants), for the
        loader to play: at `pos`, falling off as its emitter does, or with
        none, around the listener, in its background set."""
        out = []
        for d in manifest["loops"].get(lsnd, {}).get("details", []):
            snd = manifest["sounds"].get(d.get("sound") or "")
            if not snd or not snd.get("files"):
                continue
            waves = [w for f in snd["files"] if (w := wave(f))]
            if not waves:
                continue
            bounds = {}
            if h2_classes and "pos" in where and snd.get("max_distance", 0) > 0:
                near, far = snd["min_distance"], snd["max_distance"]
                bounds = {"inner": round(near * WU_CM, 1),
                          "falloff": round(max(far - near, 0.1) * WU_CM, 1)}
            elif h2_classes and "pos" not in where and "immediate" in d:
                listener = h2_background_detail(d, snd)
                if listener is None:
                    continue
                bounds = {"listener": listener}
            out.append({"waves": waves,
                        "gain": round(snd.get("gain", 1.0) * lift, 3),
                        "period": [round(d["period"][0], 2), round(max(d["period"]), 2)],
                        "source": d["sound"], **where, **bounds})
        return out

    def category(snd):
        """The loader scales a sound by the game's Master slider and one more:
        ambient unless the CE sound is music (classes music and
        cinematic_music), which follows the music slider."""
        return {"category": "music"} if not halo2 and snd.get("class") in CE_MUSIC_CLASSES else {}

    def tuned(track, snd):
        """The track's gain times the sound's own (Halo 2's playback gain
        and its sound class's, crate::h2::sound; CE's sounds carry none),
        and its pitch when it is not 1 (Halo 2's
        random pitch bounds, as a multiplier)."""
        out = {"gain": round(track.get("gain", 1.0) * snd.get("gain", 1.0) * lift, 3)}
        if abs(snd.get("pitch", 1.0) - 1.0) > 1e-3:
            out["pitch"] = round(snd["pitch"], 3)
        return out

    # Halo 2 plays the background of the BSP cluster the camera is in: each
    # of its loops carries the set it belongs to, and `zones` are the
    # clusters' bounds with their set (the loader fades between sets).
    bg_list = manifest.get("background") or []
    bg_index = {s: idx for idx, s in enumerate(bg_list)}
    # Only zones with bounds place a set: the Halo 1 stager names each
    # cluster's set with no box (the cluster records carry the bounds).
    zoned = [z for z in manifest.get("background_zones") or []
             if isinstance(z, dict) and isinstance(z.get("min"), list) and isinstance(z.get("max"), list)]
    has_zones = any(z.get("sound") in bg_index for z in zoned)
    zones = []
    rooms = {}
    for z in zoned:
        k = bg_index.get(z.get("sound"), -1)
        if k < 0 and not (h2_classes and has_zones):
            continue
        a, b = to_ue(z["min"]), to_ue(z["max"])
        area = {"min": [round(min(a[i], b[i]), 1) for i in range(3)],
                "max": [round(max(a[i], b[i]), 1) for i in range(3)], "set": k}
        if h2_classes:
            area.update(fade=round(z["fade"], 3), levels=[])
            rooms.setdefault(k, []).append((z, area))
        zones.append(area)

    def background_tracks(lsnd, group):
        """Share a voice across rooms that use the same track. Interpolate
        the two gain bounds in amplitude, then normalize each target to the
        loudest room for Unreal's volume envelope. Each source can use a
        different scale even within the same background set."""
        if not group:
            for track, snd in loops(lsnd):
                w = wave(snd.get("loop") or (snd.get("files") or [None])[0])
                if w:
                    yield w, track, snd, tuned(track, snd)
            return
        for track in manifest["loops"][lsnd]["tracks"]:
            primary = track.get("loop")
            alternate = track.get("alternate_loop")
            choices = [alternate if z["weather"] and alternate in manifest["sounds"] else primary
                       for z, _ in group]
            for key in dict.fromkeys(choices):
                snd = manifest["sounds"].get(key)
                w = wave(snd.get("loop")) if snd else None
                if not w:
                    continue
                lo, hi = snd["gain_at_zero"], snd["gain"]
                gains = [(lo + (hi - lo) * z["scale"]) if key == chosen else 0.0
                         for (z, _), chosen in zip(group, choices)]
                peak = max(gains)
                if peak <= 0:
                    continue
                for (_, area), gain in zip(group, gains):
                    area["levels"].append(round(gain / peak, 6))
                settings = tuned(track, snd)
                settings.update(gain=round(track["gain"] * peak * lift, 3),
                                track=len(group[0][1]["levels"]))
                yield w, track, snd, settings

    background, emitters, details = [], [], []
    for k, lsnd in enumerate(bg_list):
        details += detail_sounds(lsnd, **({"set": k} if has_zones else {}))
        for w, track, snd, settings in background_tracks(lsnd, rooms.get(k)):
            background.append({"wave": w, **settings,
                               "fade_in": round(track.get("fade_in", 0.0), 2), "source": lsnd,
                               **({"set": k} if has_zones else {}),
                               **category(snd)})
    if h2_classes and has_zones:
        # Keep the mixer's source and set for each track, even where two
        # sets play the same file. Give those tracks a single audio voice
        # with enough headroom for the loudest set.
        shared = {}
        for sound in background:
            if "track" in sound:
                shared.setdefault((sound["wave"], sound.get("pitch", 1.0)), []).append(sound)
        for voice, group in enumerate(shared.values(), 1):
            if len(group) > 1 and len({s["set"] for s in group}) == len(group):
                peak = max(s["gain"] for s in group)
                if peak > 0:
                    for sound in group:
                        sound.update(voice=voice, peak=peak)
    origin = to_ue([0.0, 0.0, 0.0])

    def vector(v):
        """A CE offset in Unreal's axes and centimetres (no translation)."""
        u = to_ue(v)
        return [round(u[k] - origin[k], 1) for k in range(3)]

    for e in manifest.get("emitters") or []:
        first_loop, first_detail = len(emitters), len(details)
        # Distance bounds: the placement's override (Halo 2's sound
        # scenery), else the looping sound's own (Halo 2's lsnd; its loops'
        # samples mostly carry none), else the sample's (CE).
        lsnd = manifest["loops"].get(e["sound"], {})
        lo, hi = e.get("distance") or (
            (lsnd["min_distance"], lsnd["max_distance"])
            if ("min_distance" in lsnd and "max_distance" in lsnd)
            else (None, None)
        )
        # Its details (Zanzibar's shore waves are nothing else), at the
        # emitter, over its own distance bounds.
        if lo is not None:
            details += detail_sounds(e["sound"], pos=to_ue(e["pos"]), inner=round(lo * WU_CM, 1),
                                     falloff=round(max(hi - lo, 0.1) * WU_CM, 1))
        for track, snd in loops(e["sound"]):
            w = wave(snd.get("loop") or (snd.get("files") or [None])[0])
            if not w:
                continue
            near = snd.get("min_distance", 1.0) if lo is None else lo
            far = snd.get("max_distance", max(near + 0.1, 20.0)) if hi is None else hi
            emitter = {"pos": to_ue(e["pos"]), "wave": w,
                       **tuned(track, snd), "fade_in": round(track.get("fade_in", 0.0), 2),
                       "inner": round(near * WU_CM, 1),
                       "falloff": round(max(far - near, 0.1) * WU_CM, 1),
                       "source": e["sound"], **category(snd)}
            # Halo 2's sound class caps how many of one sound play at once
            # (Elongation places its belt hum 100 times; four play).
            if snd.get("max_instances", 0) > 0:
                emitter["max"] = snd["max_instances"]
            m = e.get("motion")
            if m:
                # On a machine's moving part (ce_sounds.py marker_motion): the
                # loader moves the sound as the part's material moves it,
                # (pos - pivot) * (s - 1) + lerp(t0, t1, p) from its rest.
                emitter["motion"] = {"pivot": to_ue(m["pivot"]), "t0": vector(m["t0"]), "t1": vector(m["t1"]),
                                     "s0": m["s0"], "s1": m["s1"], "period": m["period"],
                                     "position": m["position"]}
            emitters.append(emitter)
        if manifest.get("source") == "halo2_mcc" and e.get("cone"):
            # Sound scenery faces along its packed forward vector. Mirror
            # Y, preserving the precision of even a one-degree transition.
            c = e["cone"]
            x, y, z = c["forward"]
            cone = {"yaw": round(math.degrees(math.atan2(-y, x)), 6),
                    "pitch": round(math.degrees(math.atan2(z, math.hypot(x, y))), 6),
                    "inner": min(180.0, round(math.degrees(c["inner"]), 6)),
                    "outer": min(180.0, round(math.degrees(c["outer"]), 6)),
                    "gain": c["gain"]}
            for part in emitters[first_loop:] + details[first_detail:]:
                part["cone"] = cone
        if moving is not None and manifest.get("source") == "halo2_mcc" and e.get("node"):
            index = e.get("machine_entry")
            # An older placement list may refer to another object here.
            if (isinstance(index, int) and 0 <= index < len(entries)
                    and entries[index].get("asset") == e.get("attached_to")):
                moving.setdefault((index, e["node"]), []).extend(
                    emitters[first_loop:] + details[first_detail:])
    room_bsp = h2_sound_room_bsp(staging, zoned, zones, origin) if h2_classes and has_zones else None
    return {"background": background, "emitters": emitters, **({"details": details} if details else {}),
            **({"zones": zones} if zones else {}), **({"room_bsp": room_bsp} if room_bsp else {})}


def add_gears(level, decor, gear_actors):
    """Halo 2's turning parts whose machines wear them (h2_machines.py
    actors: each placement's actor draws its part on its moving bone): the
    part meshes leave the decor for the level's `gears`, one a mesh, each
    with its actor's class, its materials (lit by Unreal, as a moving part
    is: prop_lit.py) and its turn (`motion`: period, keys, axis, its sounds'
    events), for the loader to dress the actor once and play the sounds."""
    from prop_lit import prop_lit
    gears = []
    for item in decor:
        motion = item.get("motion") or {}
        own = gear_actors.get(motion.get("entry"))
        if not own:
            continue
        mats = [prop_lit(m, {}) if isinstance(m, dict) else m for m in item.get("materials") or []]
        gears.append({"id": item.get("id"), "class": own["class"], "mesh": item.get("mesh"), "materials": mats,
                      "motion": {k: v for k, v in motion.items() if k != "follow"}})
    if gears:
        worn = {g["id"] for g in gears}
        decor[:] = [item for item in decor if item.get("id") not in worn]
        level["gears"] = gears
        print(f"  {len(gears)} turning part mesh(es) worn by {len(gear_actors)} machine actor(s)")


def bind_machine_attachments(door, parts, pending, moving=None):
    """Match the first machine wearing each node, as h2_door_machines
    does. Its part meshes and the markers on them share the same rest
    frame. Undo the machine's placement, including its grid offset."""
    if not pending and not moving:
        return
    worn = {p["node"] for p in parts if p.get("mesh")}
    for machine in door["machines"]:
        node = machine["node"]
        if node not in worn:
            continue
        key = (door["entry"], node)
        flares = pending.pop(key, []) if pending else []
        sounds = moving.pop(key, []) if moving else []
        if not flares and not sounds:
            continue
        rot = machine.get("r_ue_mat")
        if not rot:
            rot = ce_rotation(math.radians(machine.get("yaw_ue", 0)), 0, 0)
        def local_pos(pos):
            delta = [v - p for v, p in zip(pos, machine["at_cm"])]
            return [round(sum(x * r for x, r in zip(delta, axis)), 3) for axis in zip(*rot)]

        for i, item in enumerate(flares):
            item["id"] = f'flare_{machine["class"]}_{i}'
            item["pos"] = local_pos(item["pos"])
        if flares:
            machine["flares"] = flares
        for sound in sounds:
            sound["machine"] = {"class": machine["class"], "offset": local_pos(sound["pos"])}


def add_doors(level, decor, doors_json, sounds_dir, sound_root, machine_flares=None, moving=None):
    """Halo 2's machines that move in parts (h2_door_machines.py doors.json):
    their machines and controls into the scenario's objects, their device
    groups (one a Halo 2 position group), and the level's `doors` for the
    loader (doors.lua): each placement's machines and the decor ids of its
    part meshes (build_terrain_meshes.py `door_part`, by staging entry), and
    its sounds as waves."""
    if sounds_dir:
        with open(os.path.join(sounds_dir, "sounds.json"), encoding="utf-8") as _fh:
            manifest = json.load(_fh)
    else:
        manifest = {}

    def waves(sid):
        return event_group(manifest, [sid], sound_root,
                           lambda file: _resolve_sound_stem(sounds_dir, file), door=True)

    from prop_lit import prop_lit
    # A part that moves is lit by Unreal where it is, not by the light baked
    # where it was placed (Triplicate's trains, parked in a dark tunnel,
    # drew black all the way through the station).
    lit = 0
    for item in decor:
        if item.get("door_part") and isinstance(item.get("materials"), list):
            item["materials"] = [prop_lit(m, {}) if isinstance(m, dict) else m for m in item["materials"]]
            lit += 1
    blam = level["blam"]
    groups = blam.setdefault("device_groups", [])
    out = []
    with open(doors_json, encoding="utf-8") as _fh:
        doors_data = json.load(_fh)
    for d in doors_data:
        blam["objects"] += d["blam"]["objects"]
        for g in d["blam"]["device_groups"]:
            if not any(x["name"] == g["name"] for x in groups):
                groups.append(g)
        # Its parts are worn by its machines' actors (h2_door_machines.py
        # actors), not spawned as decor: each carries its mesh and materials
        # for the loader to dress the actor's components with.
        parts = []
        for item in decor:
            meta = item.get("door_part") or {}
            if meta.get("entry") != d["entry"]:
                continue
            part = {"id": item["id"], "node": meta["node"], "mesh": item.get("mesh"),
                    "materials": item.get("materials")}
            for slot in meta.get("glow_slots", []):
                signal = (d.get("glow_inputs") or {}).get(slot["input"])
                if signal and signal["source"] == "position":
                    part.setdefault("glow_slots", []).append({"slot": slot["slot"], "range": signal["range"]})
            parts.append(part)
        # A frame may start several one-shots on different parts. Bind
        # each to its own socket just like an intermittent sound.
        cues = []
        if moving is None:
            moving = {}
        fallbacks = []
        for cue in d.get("cues", []):
            group = waves(cue["sound"])
            if not group:
                continue
            item = {"phase": cue["phase"], "pos": cue["pos"], "group": group}
            if cue.get("node"):
                if "attach_pos" in cue:
                    # A cycling platform can play another plate's role.
                    # Resolve its socket in the carrier's own rest frame.
                    fallbacks.append((item, item["pos"]))
                    item["pos"] = cue["attach_pos"]
                moving.setdefault((d["entry"], cue["node"]), []).append(item)
            cues.append(item)
        bind_machine_attachments(d, parts, machine_flares, moving)
        for item, pos in fallbacks:
            item["pos"] = pos
        raw_snds = d.get("sounds") or d.get("h3_sounds") or {}
        sounds = {k: w for k, w in ((k, waves(v)) for k, v in raw_snds.items()) if w}
        if d.get("press_sound") and (press := waves(d["press_sound"])):
            sounds["press"] = press
        rec = {"asset": d["asset"], "seconds": d["seconds"], "at_cm": d["at_cm"], "parts": parts,
               "machines": d["machines"], "sounds": sounds}
        if cues:
            rec.update(cues=cues, cyclic=d.get("cyclic", False))
        if d.get("sim_control"):
            rec["sim_control"], rec["control_cm"] = d["sim_control"], d["control_cm"]
        out.append(rec)
    if out:
        decor[:] = [item for item in decor if not item.get("door_part")]
        level["doors"] = out
        print(f"  {len(out)} moving machine(s), {sum(len(r['machines']) for r in out)} simulation machine(s), "
              f"{sum(len(r['parts']) for r in out)} part mesh(es) ({lit} lit by Unreal), {len(groups)} device group(s)")


# World units a prop's crate starts above where the prop stands, as
# upgrade_ce_map.py's PROP_LIFT: it settles onto the floor.
PROP_LIFT = 0.02


def apply_static_stencils(decor, paint):
    """Use the selected source image after moving props leave the merged scene."""
    from prop_lit import PROP_OVERLAY
    for item in decor:
        for i, material in enumerate(item.get("materials") or []):
            if not isinstance(material, dict):
                continue
            textures = material.get("textures") or {}
            raw = paint.get(textures.get("Map0"))
            # The paint master samples UV0 directly and has no other stages.
            if not raw or len(textures) != 1 or (material.get("scalars") or {}).get("StageCount", 1) != 1:
                continue
            vectors = material.get("vectors") or {}
            if vectors.get("Stage0Xform") != [1, 1, 0, 0]:
                continue
            if any(any(vectors.get(f"Stage0{axis}Anim") or []) for axis in "UVR"):
                continue
            item["materials"][i] = {"parent": PROP_OVERLAY, "textures": {"Map0": raw}}


def add_physics_props(level, decor, props_json, placement, to_ue, yaw_ue, delta):
    """The props Halo 2's tags let players destroy (h2_breakable_props.py):
    each placement a crate in `blam.objects` (the simulation moves it, and
    kills it at Halo 2's vitality). A `dress` entry for each look gives
    the level loader (props.lua) the prop's mesh, lit by
    Unreal where it lies (prop_lit.py), the spots its crates start at, and
    its death look. The prop's mesh is not decor of its own: it was built
    into the map's mesh container in the prop's own space, so its spawn
    transform less the map's move (build_terrain_meshes.py --offset) is
    where it sits on the crate. Its copy in the merged meshes and its
    collision are already gone (convert_ce_map.sh)."""
    from prop_lit import prop_looks
    with open(props_json, encoding="utf-8") as _fh:
        specs = json.load(_fh)
    offset = [delta[0] * 304.8, -delta[1] * 304.8, delta[2] * 304.8]
    by_mesh = {item.get("mesh"): item for item in decor}
    crates, dress, meshes = [], [], set()
    for spec in specs:
        # Jointed crates carry a synchronized actor. Its meshes only
        # appear as terrain items until their offsets have been baked.
        jointed = spec.get("jointed")
        pieces = spec["meshes"] if jointed else [spec["mesh"]]
        if not pieces or not all(mesh in by_mesh for mesh in pieces):
            sys.exit(f"physics prop mesh missing from the terrain list: {pieces}")
        meshes.update(pieces)
        # The crate's origin is the prop's foot (h2_breakable_props.py
        # `foot`, world units, <= 0): the crate stands that much lower than
        # the prop's origin, and the prop is drawn that much above the crate's.
        foot = float(spec.get("foot") or 0.0)
        spawns = []
        for n in spec["placements"]:
            e = placement["entries"][n]
            x, y, z = e["pos"]
            pos = to_ue([x, y, z if jointed else z + foot + PROP_LIFT])
            r_h = ce_rotation(*(e.get("rot") or [0, 0, 0]))
            rx = [r_h[0][0], -r_h[1][0], r_h[2][0]]
            ry = [-r_h[0][1], r_h[1][1], -r_h[2][1]]
            rz = [r_h[0][2], -r_h[1][2], r_h[2][2]]
            c_pitch = math.degrees(math.asin(max(-1.0, min(1.0, rx[2]))))
            if (1.0 - abs(rx[2])) < 1e-5:
                c_yaw = math.degrees(math.atan2(-ry[0], ry[1]))
                c_roll = 0.0
            else:
                c_yaw = math.degrees(math.atan2(rx[1], rx[0]))
                c_roll = math.degrees(math.atan2(-ry[2], rz[2]))
            crates.append({"tag": spec["crate"], "group": "crates", "pos": pos,
                           "rot": [round(c_pitch, 3), round(c_yaw, 3), round(c_roll, 3)], "set": {}})
            spawns.append(pos)
        if jointed:
            continue
        item = by_mesh[spec["mesh"]]
        lift = [0.0, 0.0, -foot * 304.8]
        entries = [placement["entries"][n] for n in spec["placements"]]
        for look in prop_looks(entries, spawns, item.get("materials")):
            dress.append({"actor_class": spec["actor_class"], "mesh": spec["mesh"],
                          "pos": [round(p - o + d, 2) for p, o, d in zip(item.get("pos") or [0, 0, 0], offset, lift)],
                          "scale": item.get("scale") or 1.0, **look,
                          **({"death_fx": spec["death_fx"]} if spec.get("death_fx") else {})})
    decor[:] = [item for item in decor if item.get("mesh") not in meshes]
    level["blam"]["objects"] += crates
    if dress:
        level["dress"] = dress
    print(f"  {len(specs)} prop type(s), {len(crates)} crate(s) for the simulation")


def machine_sounds(decor, sounds_dir, root):
    """The one-shots a turning machine's animation raises (stage's
    `h2_motion.events`, [seconds, sound] through merge_ce_scene.py and
    build_terrain_meshes.py), as the waves build_ce_sounds.py imports, each
    falling off over its sound's distance bounds: the loader plays one as
    the machine's turn passes its time. A sound not staged is dropped."""
    with open(os.path.join(sounds_dir, "sounds.json"), encoding="utf-8") as _fh:
        manifest = json.load(_fh)
    for item in decor:
        events = (item.get("motion") or {}).get("events")
        if not events:
            continue
        out = []
        for t, path in events:
            snd = manifest["sounds"].get(path)
            if not snd or not snd.get("files"):
                continue
            stem = _resolve_sound_stem(sounds_dir, snd["files"][0])
            if not stem:
                continue
            near, far = snd.get("min_distance", 1.0), snd.get("max_distance", 20.0)
            out.append({"t": t, "wave": f"{root}/{stem}.{stem}", "gain": round(snd.get("gain", 1.0), 3), "source": path,
                        "inner": round(near * WU_CM, 1), "falloff": round(max(far - near, 0.1) * WU_CM, 1)})
        item["motion"]["events"] = out


def norm(asset):
    # A protected map's second copy of a stock tag comes back from halo2ue
    # as `<stock path>__p<index>` or from blam-cache as `<path>__<index>`:
    # normalize separators, dedup suffixes, and lowercase so tag-map and
    # metadata lookups are case-insensitive.
    return re.sub(r"__p?\d+$", "", str(asset or "").replace("\\", "/")).lower()


MAX_PCG_POINTS = 2_000_000
# Calibrated unitless point-light multiplier matching upgrade_ce_map.py's
# LIGHT_UNITS (600 / 256 / 3) for MJOLNIRLevelLoader when falloff == 4.0
# (bUseInverseSquaredFalloff=false, multiplied at runtime by light_scale).
LUMEN_POINT_LIGHT_UNITS = 600.0 / 256.0 / 3.0
LUMEN_DEFAULT_SKY_LEAK = 0.15


def load_stage_ir(staging):
    """Load optional typed dual-path `stage_ir.json` beside the staging, or None."""
    p = os.path.join(staging, "stage_ir.json")
    if not os.path.exists(p):
        return None
    with open(p, encoding="utf-8") as _fh:
        return json.load(_fh)


def emissive_fixture_lights(scene_gltf, decor, offset_cm=(0.0, 0.0, 0.0), max_lights=24, cell_cm=450.0, min_peak=1.5):
    """Derive soft shadowed UE5 PointLights from bright self-illuminated
    architectural fixtures in `scene.gltf` (`HasSelfIllum > 0`, `max(SelfOn0)
    >= min_peak`) so indoor bases, corridors and caves receive authentic
    fixture lighting and dynamic shadows in `--render-mode ue5`."""
    if not scene_gltf or not os.path.exists(scene_gltf):
        return []
    terrain = next((d for d in (decor or []) if isinstance(d, dict) and str(d.get("id", "")).endswith("_terrain")), None)
    if not terrain:
        return []
    emissive_slots = {}
    for slot_idx, mat in enumerate(terrain.get("materials") or []):
        if not isinstance(mat, dict):
            continue
        sc = mat.get("scalars") or {}
        vecs = mat.get("vectors") or {}
        texs = mat.get("textures") or {}
        peak = 0.0
        norm_rgb = [1.0, 1.0, 1.0]
        tex_name = f"slot_{slot_idx}"
        if float(sc.get("HasSelfIllum", 0.0)) >= 0.5:
            self_on = vecs.get("SelfOn0")
            if isinstance(self_on, list) and len(self_on) >= 3:
                rgb = [max(0.0, float(c)) for c in self_on[:3]]
                raw_peak = max(rgb)
                eff_min = min_peak if "IllumExposureScale" in sc else min(min_peak, 0.85)
                if raw_peak >= eff_min and raw_peak > 0.0:
                    peak = raw_peak
                    norm_rgb = [round(c / raw_peak, 4) for c in rgb]
                    tex_name = str(texs.get("SelfIllumMap") or tex_name).rsplit(".", 1)[-1]
        elif float(sc.get("HasGen4Emissive", 0.0)) >= 0.5:
            g4_inten = float(sc.get("Gen4EmissiveIntensity", 0.0))
            if g4_inten >= 0.5:
                tint = vecs.get("MaterialColor") or vecs.get("TintColor") or [1.0, 1.0, 1.0]
                rgb = [max(0.0, float(c)) for c in tint[:3]] if isinstance(tint, list) and len(tint) >= 3 else [1.0, 1.0, 1.0]
                rgb_peak = max(rgb)
                peak = g4_inten
                norm_rgb = [round(c / rgb_peak, 4) for c in rgb] if rgb_peak > 1e-6 else [1.0, 1.0, 1.0]
                tex_name = str(texs.get("Gen4Emissive") or tex_name).rsplit(".", 1)[-1]
        if peak <= 0.0:
            continue
        # Slot 0 on the terrain mesh is the donor fallback; glTF material index is slot_idx - 1.
        if slot_idx > 0:
            emissive_slots[slot_idx - 1] = (peak, norm_rgb, tex_name)
    if not emissive_slots:
        return []
    try:
        import numpy as np
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        from refine_water_gltf import read_accessor
    except ImportError:
        return []
    try:
        with open(scene_gltf, encoding="utf-8") as sf:
            doc = json.load(sf)
        with open(os.path.join(os.path.dirname(scene_gltf), doc["buffers"][0]["uri"]), "rb") as bf:
            data = bf.read()
    except (OSError, ValueError, KeyError):
        return []
    off = np.asarray(offset_cm, dtype=np.float64)
    buckets = {}  # (gltf_mat, gx, gy, gz) -> [area_sum, pos_sum, nrm_sum]
    for mesh in doc.get("meshes") or []:
        for prim in mesh.get("primitives") or []:
            mi = prim.get("material")
            if mi not in emissive_slots:
                continue
            att = prim.get("attributes") or {}
            if "POSITION" not in att or "NORMAL" not in att or "indices" not in prim:
                continue
            P = read_accessor(doc, data, att["POSITION"]).astype(np.float64)[:, [0, 2, 1]] * 100.0 + off
            N = read_accessor(doc, data, att["NORMAL"]).astype(np.float64)[:, [0, 2, 1]]
            idx = read_accessor(doc, data, prim["indices"]).reshape(-1, 3).astype(np.int64)
            tri = P[idx]
            fn = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
            area = 0.5 * np.linalg.norm(fn, axis=1)
            good = area > 1.0  # > 1 cm^2
            if not good.any():
                continue
            tri, fn, area = tri[good], fn[good], area[good]
            vn = N[idx[good]].sum(1)
            fn /= np.maximum(2.0 * area[:, None], 1e-6)
            fn[(fn * vn).sum(1) < 0] *= -1.0
            centres = tri.mean(1)
            for c, n_vec, a_cm2 in zip(centres, fn, area):
                key = (mi, int(math.floor(c[0] / cell_cm)), int(math.floor(c[1] / cell_cm)),
                       int(math.floor(c[2] / cell_cm)))
                b = buckets.get(key)
                if b is None:
                    buckets[key] = [float(a_cm2), c * a_cm2, n_vec * a_cm2]
                else:
                    b[0] += float(a_cm2)
                    b[1] = b[1] + c * a_cm2
                    b[2] = b[2] + n_vec * a_cm2
    # Merge adjacent buckets of the same fixture material within ~5m so a strip
    # crossing a grid plane does not produce duplicate overlapping lights.
    raw = []
    for (mi, _gx, _gy, _gz), (area_sum, pos_sum, nrm_sum) in buckets.items():
        if area_sum < 100.0:  # skip tiny < 0.01 m^2 specks
            continue
        raw.append([mi, area_sum, pos_sum / area_sum, nrm_sum])
    raw.sort(key=lambda r: -r[1])
    merged = []
    for mi, area_sum, pos, nrm_sum in raw:
        hit = None
        for m in merged:
            if m[0] == mi and float(np.linalg.norm(m[2] - pos)) < cell_cm * 1.15:
                hit = m
                break
        if hit is not None:
            tot = hit[1] + area_sum
            hit[2] = (hit[2] * hit[1] + pos * area_sum) / tot
            hit[3] = hit[3] + nrm_sum
            hit[1] = tot
        else:
            merged.append([mi, area_sum, pos.copy(), nrm_sum.copy()])
    scored = []
    for mi, area_sum, pos, nrm_sum in merged:
        peak, rgb, tex_name = emissive_slots[mi]
        nlen = float(np.linalg.norm(nrm_sum))
        n_hat = (nrm_sum / nlen) if nlen > 1e-4 else np.array([0.0, 0.0, -1.0])
        place = pos + n_hat * 45.0  # step 45 cm into the room along outward normal
        area_m2 = area_sum / 10000.0
        power = math.log2(1.0 + peak) * max(0.6, min(2.2, math.sqrt(max(area_m2, 0.05))))
        intensity = round(max(1.0, min(2.4, 0.55 * power)), 3)
        radius = round(max(1200.0, min(1900.0, 1100.0 + 300.0 * math.sqrt(max(area_m2, 0.1)))), 1)
        scored.append((power, {
            "name": f"fixture_{tex_name}_{len(scored)}",
            "pos": [round(float(v), 1) for v in place],
            "colour": rgb,
            "intensity": intensity,
            "falloff": 4.0,
            "radius": radius,
            "source_radius": 25.0,
            "shadow_distance": 6000.0,
            "source": "emissive_fixture",
        }))
    scored.sort(key=lambda pair: -pair[0])
    return [entry for _, entry in scored[:max_lights]]


def gen4_haze(ir, to_ue, cutoff_cm=55000.0, sun_intensity=6.8):
    """Build atmospheric perspective `environment.haze` from Gen 4 `atmosphere_ext`
    (`atgf`/`fogg` decoded into `stage_ir.json`)."""
    atmo = ((ir or {}).get("lighting") or {}).get("atmosphere_ext") or {}
    sky_col = atmo.get("sky_fog_color")
    sky_thick = atmo.get("sky_fog_thickness")
    sky_dist = atmo.get("sky_fog_distance_wu")
    if (
        isinstance(sky_col, (list, tuple))
        and len(sky_col) >= 3
        and max(float(c) for c in sky_col[:3]) > 1e-4
        and isinstance(sky_thick, (int, float))
        and float(sky_thick) > 0.0
        and isinstance(sky_dist, (int, float))
        and float(sky_dist) > 0.0
    ):
        sigma_cm = float(sky_thick) / (max(float(sky_dist), 10.0) * WU_CM)
        raw_density = sigma_cm * 1000.0 / math.log(2.0)
        if raw_density < 1e-5:
            return None
        density = round(min(0.045, raw_density), 6)
        comp = [max(0.0, float(c)) / (1.0 + 0.5 * max(0.0, float(c))) for c in sky_col[:3]]
        peak = max(comp)
        if peak > 1.15:
            comp = [c * (1.15 / peak) for c in comp]
        ground_col = atmo.get("fog_color")
        if (
            isinstance(ground_col, (list, tuple))
            and len(ground_col) >= 3
            and max(float(c) for c in ground_col[:3]) > 1e-4
        ):
            rgb = [
                round(0.75 * comp[i] + 0.25 * max(0.0, min(1.0, float(ground_col[i]))), 5)
                for i in range(3)
            ]
        else:
            rgb = [round(c, 5) for c in comp]
        sky_h = float(atmo.get("sky_fog_height_wu") or 100.0)
        falloff = round(max(0.015, min(0.12, 1000.0 / (max(sky_h, 10.0) * WU_CM * 2.0 * math.log(2.0)))), 5)
        base_h_wu = float(atmo.get("sky_fog_base_height_wu") or 0.0)
        height = round(max(-50000.0, min(50000.0, to_ue([0.0, 0.0, base_h_wu])[2])), 1)
        start_wu = float(atmo.get("fog_start_wu") or 0.0)
        start = round(max(1200.0, start_wu * WU_CM), 1)
        max_opacity = round(max(0.25, min(0.72, 0.35 + float(sky_thick) * 0.55)), 3)
        out = {
            "color": rgb,
            "density": density,
            "falloff": falloff,
            "height": height,
            "start": start,
            "cutoff": 0,
            "max_opacity": max_opacity,
        }
        scatter = None
        for key in ("rayleigh_scatter", "mie_scatter"):
            cand = atmo.get(key)
            if isinstance(cand, (list, tuple)) and len(cand) >= 3 and max(float(c) for c in cand[:3]) > 1e-4:
                scatter = [max(0.0, float(c)) for c in cand[:3]]
                break
        if scatter is not None:
            sc_peak = max(scatter)
            st = [c / sc_peak for c in scatter]
            out["sun"] = [
                round(rgb[i] * (0.65 + 0.35 * st[i]) * 0.40 * float(sun_intensity), 5)
                for i in range(3)
            ] + [4.0, 3000.0]
            out["sun_relative"] = True
        return out

    fog_density = atmo.get("fog_density")
    fog_color = atmo.get("fog_color")
    if not (isinstance(fog_density, (int, float)) and float(fog_density) > 0.0):
        return None
    if not (isinstance(fog_color, (list, tuple)) and len(fog_color) >= 3):
        return None
    rgb = [round(max(0.0, min(1.0, float(c))) ** 2.2 * 0.85, 5) for c in fog_color[:3]]
    if max(rgb) <= 1e-4:
        return None
    start_wu = float(atmo.get("fog_start_wu") or 0.0)
    return {
        "color": rgb,
        "density": round(max(0.003, min(0.015, float(fog_density) * 0.008)), 5),
        "falloff": 0.015,
        "height": round(to_ue([0.0, 0.0, 0.0])[2], 1),
        "start": round(max(3500.0, start_wu * WU_CM * 4.0), 1),
        "cutoff": round(max(30000.0, float(cutoff_cm)), 1),
        "max_opacity": 0.35,
    }


def apply_ue5_lumen(level, staging, placement, to_ue, ir, scene=None, source=None, code=None, offset_cm=(0.0, 0.0, 0.0)):
    """Opt-in UE5 Lumen lighting enhancements (`--lumen` or `--render-mode ue5`).

    Never alters default `classic` conversions. When enabled:
    - For Halo 3 maps (`source == "halo3_mcc"`), unifies lighting onto physical
      UE5 256-scale exposure with ACES filmic tonemapping, a physical sun +
      directional `TC_h3_sky_env` skylight, scaled distance haze, and calibrated
      `sky_leak = 0.18` so Lumen GI, deferred decals, vehicles, and weapons all
      share one lighting scale.
    - Converts staged `lumen_lights` hints (from `stage_ir.json`, or placed
      non-sky lights in `placement.json`) and bright architectural emissive
      fixtures in `scene.gltf` into calibrated UE5 cm shadowed `PointLight`s.
    - Enriches `environment["skylight"]` with sky `outdoor_ambient` color when
      absent or blank-template-only, and sets hardware RT Lumen reflection
      culling radius (`350 m`).
    - Records `level["render_mode"] = "ue5"`.
    """
    level["render_mode"] = "ue5"
    env = level.setdefault("environment", {})
    post = env.setdefault("post", {})

    if source == "halo3_mcc":
        old_scale = float(env.get("light_scale") or 256.0)
        env["light_scale"] = 256.0
        sun = env.setdefault("sun", {})
        sun["intensity"] = 6.8
        sky_l = sky_sun(placement)
        if sky_l and sky_l.get("color") and max(sky_l["color"]) > 1e-4:
            sc = [float(c) / max(sky_l["color"]) for c in sky_l["color"][:3]]
            if sc[0] >= sc[2]:
                # Warm / sunset / neutral sun: preserve authored warmth gently under ACES.
                sun["color"] = [round(0.65 * c + 0.35 * d, 4) for c, d in zip(sc, (1.0, 0.96, 0.91))]
            else:
                # Cool sky-fill tint: keep direct sunlight crisp warm daylight so cool
                # TC_h3_sky_env shadows contrast naturally against sunlit slopes.
                sun["color"] = [1.0, 0.96, 0.91]
        else:
            sun["color"] = [1.0, 0.96, 0.91]
        sun.setdefault("shadow_normal_bias", 2.0)
        sun.setdefault("source_angle", 0.54)

        cur_sky = env.get("skylight")
        if isinstance(cur_sky, dict) and isinstance(cur_sky.get("cubemap"), dict):
            cm = cur_sky["cubemap"]
            sky_entry = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
            sky_env = (sky_entry or {}).get("h3_sky_env") or {}
            uses_sky_env = "TC_h3_sky_env" in str(cm.get("texture") or "")
            ul = float(sky_env.get("upper_luma") or 0.42) if uses_sky_env else 1.0
            # ~1.65 * 256 sky radiance vs 6.8 * 256 sun gives rich ~4.1:1 outdoor contrast.
            cm["intensity"] = round(1.65 * 256.0 / max(ul, 0.05), 2)
            if uses_sky_env:
                cm["color"] = [1.0, 1.0, 1.0]
            below = cm.get("below")
            if isinstance(below, list) and len(below) >= 3:
                cm["below"] = [round(max(0.18, min(0.38, float(c))), 4) for c in below[:3]]
            else:
                cm["below"] = [0.22, 0.23, 0.19]

        haze = env.get("haze")
        if isinstance(haze, dict) and old_scale > 0.0 and abs(old_scale - 256.0) > 1e-3:
            ratio = old_scale / 256.0
            if isinstance(haze.get("color"), list) and len(haze["color"]) >= 3:
                haze["color"] = [round(float(c) * ratio, 6) for c in haze["color"][:3]]
            if isinstance(haze.get("sun"), list) and len(haze["sun"]) >= 3:
                haze["sun"] = [round(float(c) * ratio, 6) for c in haze["sun"][:3]] + list(haze["sun"][3:])

        env["post"] = {
            "tone_curve": 1.0,
            "expand_gamut": 0.0,
            "blue_correction": 0.0,
            "manual_exposure": True,
            "exposure_bias": -0.5,
            "local_exposure": 1.0,
            "bloom": 0.35,
            "bloom_threshold": 1.1,
            "sky_leak": 0.18,
        }
        post = env["post"]
        env.setdefault("reflections", {"depth_thickness": 0.03, "trace_radius": 35000.0})
    elif source is not None:
        # Unify non-Halo-3 maps (Halo 1 / Halo 2 / Halo: Reach / Gen 4) onto the
        # same physical 256-scale UE5 lighting contract as Halo 3 so `LumenLit = 1`
        # walls, cliffs, cladding rocks, weapons, and vehicles never fall back to a
        # black unlit SkyAtmosphere capture (`sun.atmosphere_sun` is false by default).
        env["light_scale"] = 256.0
        sun = env.setdefault("sun", {})
        raw_sun_int = sun.get("intensity")
        cur_sun_int = float(raw_sun_int) if raw_sun_int is not None else 6.8
        if cur_sun_int > 6.8:
            sun["intensity"] = 6.8
        sun.setdefault("shadow_normal_bias", 2.0)
        sun.setdefault("source_angle", 0.54)

        atmo = ((ir or {}).get("lighting") or {}).get("atmosphere_ext") or {}
        if source in ("halo4_mcc", "halo2a_mcc", "haloreach_mcc"):
            sky_l = sky_sun(placement)
            if not (sky_l and sky_l.get("color")):
                suns = (((ir or {}).get("lighting") or {}).get("sky") or {}).get("suns") or []
                sky_l = suns[0] if suns else None
            if sky_l and sky_l.get("color") and max(float(c) for c in sky_l["color"][:3]) > 1e-4:
                pk = max(float(c) for c in sky_l["color"][:3])
                sc = [float(c) / pk for c in sky_l["color"][:3]]
                if sc[0] >= sc[2]:
                    sun["color"] = [round(0.65 * c + 0.35 * d, 4) for c, d in zip(sc, (1.0, 0.96, 0.91))]
                else:
                    sun["color"] = [round(0.5 * c + 0.5 * d, 4) for c, d in zip(sc, (0.95, 0.97, 1.0))]
            sun["source_angle"] = 1.6 if source == "haloreach_mcc" else 2.2

        exp_min = atmo.get("exposure_min")
        exp_max = atmo.get("exposure_max")
        exp_bias = -0.5
        sky_leak = 0.18
        below_floor = None
        if source in ("halo4_mcc", "halo2a_mcc", "haloreach_mcc"):
            sky_leak = 0.22
            if source in ("halo4_mcc", "halo2a_mcc") and isinstance(exp_min, (int, float)) and float(exp_min) >= 0.0:
                # Cool / shadowed Gen 4 interiors with non-negative exposure floor (e.g. L2A).
                exp_bias = -0.35
                sky_leak = 0.24
                below_floor = [0.24, 0.28, 0.34]
            elif (isinstance(exp_min, (int, float)) and float(exp_min) >= -1.0
                  and isinstance(exp_max, (int, float)) and float(exp_max) <= 0.6):
                # Shaded Reach atriums / corridors (e.g. SWD).
                exp_bias = -0.2
                sky_leak = 0.40
                below_floor = [0.28, 0.32, 0.36]

        cur_sky = env.get("skylight")
        if not (isinstance(cur_sky, dict) and isinstance(cur_sky.get("cubemap"), dict)):
            sky_entry = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
            amb_col = ((sky_entry or {}).get("outdoor_ambient") or {}).get("color")
            haze_col = (env.get("haze") or {}).get("color")
            daylight_sky = (0.76, 0.88, 1.0)
            if isinstance(amb_col, list) and len(amb_col) >= 3 and max(float(c) for c in amb_col[:3]) > 1e-4:
                pk = max(float(c) for c in amb_col[:3])
                norm = [float(c) / pk for c in amb_col[:3]]
                sky_tint = [round(0.55 * a + 0.45 * b, 4) for a, b in zip(norm, daylight_sky)]
            elif isinstance(haze_col, list) and len(haze_col) >= 3 and max(float(c) for c in haze_col[:3]) > 1e-4:
                pk = max(float(c) for c in haze_col[:3])
                norm = [float(c) / pk for c in haze_col[:3]]
                sky_tint = [round(0.45 * a + 0.55 * b, 4) for a, b in zip(norm, daylight_sky)]
            else:
                sky_tint = list(daylight_sky)

            if isinstance(cur_sky, dict) and isinstance(cur_sky.get("lower"), list) and len(cur_sky["lower"]) >= 3:
                below = [round(max(0.18, min(0.42, float(c))), 4) for c in cur_sky["lower"][:3]]
            else:
                sun_col = sun.get("color")
                warm = (isinstance(sun_col, list) and len(sun_col) >= 3
                        and float(sun_col[0]) > float(sun_col[2]) + 0.03)
                below = [0.32, 0.25, 0.19] if warm else [0.22, 0.25, 0.29]
            if below_floor is not None:
                below = [round(max(b, fl), 4) for b, fl in zip(below, below_floor)]

            # UE5 Lumen artistic calibration constants (not Halo binary constants):
            # ~1.65 * 256 skylight vs 6.8 * 256 sun matches Valhalla's ~4.1:1 outdoor
            # contrast while keeping shaded cliffs, cladding rocks, and interiors readable.
            sky_level = 1.65
            env["skylight"] = {
                "intensity": sky_level,
                "color": sky_tint,
                "cubemap": {
                    "texture": H3_WHITE_CUBE,
                    "intensity": round(sky_level * 256.0, 2),
                    "color": sky_tint,
                    "below": below,
                },
            }
        elif below_floor is not None and isinstance(cur_sky["cubemap"].get("below"), list) and len(cur_sky["cubemap"]["below"]) >= 3:
            cur_sky["cubemap"]["below"] = [
                round(max(float(b), fl), 4) for b, fl in zip(cur_sky["cubemap"]["below"][:3], below_floor)
            ]

        post["tone_curve"] = 1.0
        post["manual_exposure"] = True
        post["exposure_bias"] = exp_bias
        post.setdefault("expand_gamut", 0.0)
        post.setdefault("blue_correction", 0.0)
        post.setdefault("local_exposure", 1.0)
        if source in ("halo4_mcc", "halo2a_mcc", "haloreach_mcc"):
            bloom_gain = atmo.get("bloom_gain")
            if isinstance(bloom_gain, (int, float)) and float(bloom_gain) > 0.0:
                bg = float(bloom_gain)
                bi = float(atmo.get("bloom_inherent") or 0.0)
                if source == "haloreach_mcc":
                    post["bloom"] = round(max(0.30, min(0.90, bg * 0.65)), 3)
                    post["bloom_threshold"] = 0.7 if bi <= 0.15 else 0.25
                    post["bloom_size_scale"] = round(max(3.2, min(5.5, 3.2 + bg * 1.5)), 2)
                else:
                    post["bloom"] = round(max(0.35, min(1.05, bg * 0.68)), 3)
                    post["bloom_threshold"] = -1.0 if (bi > 0.02 and bg >= 0.85) else 0.75
                    post["bloom_size_scale"] = round(max(3.5, min(6.0, 3.5 + bg * 1.6)), 2)
            lut_png = atmo.get("color_grading_lut")
            if isinstance(lut_png, str) and lut_png and code:
                from ce_material_spec import asset_name
                lut_name = asset_name("T_", os.path.splitext(lut_png)[0])
                post["color_grading_lut"] = f"/Game/MJOLNIR/Maps/{code.upper()}/Textures/{lut_name}.{lut_name}"
        post.setdefault("bloom", 0.35)
        post.setdefault("bloom_threshold", 1.1)
        post["sky_leak"] = sky_leak
        if source in ("halo4_mcc", "halo2a_mcc", "haloreach_mcc") and not env.get("haze"):
            g4_hz = gen4_haze(ir, to_ue, sun_intensity=float(sun.get("intensity") or 6.8))
            if g4_hz:
                env["haze"] = g4_hz
        env.setdefault("reflections", {"depth_thickness": 0.03, "trace_radius": 35000.0})

        # UE5 Lumen artistic calibration (matching upgrade_ce_map.py DECAL_EXPOSURE):
        # Halo 1 additive scenario decals (e.g. Blood Gulch base symbols, max ~148/255)
        # sit on bright Unreal-lit surfaces and need Exposure lift to stay legible.
        for item in level.get("decor") or []:
            if not isinstance(item, dict) or not str(item.get("id", "")).startswith(("h2_decal_", "ce_decal_")):
                continue
            for mat in item.get("materials") or []:
                if isinstance(mat, dict) and float((mat.get("scalars") or {}).get("BlendFunction", 0.0)) == 3.0:
                    mat.setdefault("scalars", {}).setdefault("Exposure", 5.0)

    # 1. Enrich skylight from sky outdoor_ambient when absent or blank-only.
    cur_sky = env.get("skylight")
    has_cubemap = isinstance(cur_sky, dict) and "cubemap" in cur_sky
    if not has_cubemap and (not isinstance(cur_sky, dict) or "color" not in cur_sky):
        sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
        amb = (sky or {}).get("outdoor_ambient") or {}
        if amb.get("color"):
            c = [round(max(0.0, min(1.0, float(v))), 4) for v in amb["color"][:3]]
            pwr = max(0.05, min(4.0, float(amb.get("power", 0.35))))
            env["skylight"] = {"intensity": round(pwr, 3), "color": c}
        elif not isinstance(cur_sky, dict) and (ir or {}).get("lighting", {}).get("lumen", {}).get("sun_direction_available"):
            env["skylight"] = {"intensity": 0.35, "color": [0.85, 0.9, 1.0]}
    if "skylight" in env:
        # H3 halved its cubemap intensity by (1 + H3_SKY_LEAK) in classic mode;
        # UE5 mode uses a subtle indoor Lumen leak instead of 1.0.
        post.setdefault("sky_leak", H3_SKY_LEAK if has_cubemap else LUMEN_DEFAULT_SKY_LEAK)

    def _halo_dir_to_ue_rot(dir_halo):
        dx, dy, dz = float(dir_halo[0]), -float(dir_halo[1]), float(dir_halo[2])
        n = math.sqrt(dx * dx + dy * dy + dz * dz)
        if not math.isfinite(n) or n < 1e-6:
            return [0.0, 0.0, 0.0]
        ux, uy, uz = dx / n, dy / n, dz / n
        return [
            round(math.degrees(math.asin(max(-1.0, min(1.0, uz)))), 2),
            round(math.degrees(math.atan2(uy, ux)), 2),
            0.0,
        ]

    def _normalize_light_rgb_intensity(raw_rgb_in, inten_in):
        raw_rgb = [
            max(0.0, float(c)) if math.isfinite(float(c)) else 0.0
            for c in (raw_rgb_in or [1.0, 1.0, 1.0])[:3]
        ]
        while len(raw_rgb) < 3:
            raw_rgb.append(1.0)
        peak = max(raw_rgb)
        if peak <= 0.0:
            return None, inten_in
        if peak > 1.0:
            col = [round(c / peak, 4) for c in raw_rgb]
            inten_out = inten_in * peak
        else:
            col = [round(c, 4) for c in raw_rgb]
            inten_out = inten_in
        return col, inten_out

    # 2. Emit calibrated Lumen point lights (and spotlights) from typed IR hints (or placement fallback).
    light_scale = float(env.get("light_scale") or 256.0)
    scale_adj = 256.0 / max(light_scale, 1.0)
    hints = (ir or {}).get("lumen_lights") or []
    lumen_out = []
    if hints:
        for i, h in enumerate(hints):
            pos_wu = h.get("pos_wu")
            if not (isinstance(pos_wu, list) and len(pos_wu) == 3):
                continue
            src_name = str(h.get("source_name") or "").lower()
            if h.get("kind") == "light_volume" and any(w in src_name for w in ("waterfall", "mist", "smoke", "steam", "dust", "splash")):
                continue
            inten = float(h.get("intensity", 0.0))
            if inten <= 0.0:
                continue
            col, inten = _normalize_light_rgb_intensity(h.get("color"), inten)
            if col is None:
                continue
            r_wu = max(0.5, min(60.0, float(h.get("radius_wu", 4.0))))
            inten = min(50.0, inten)
            entry_out = {
                "name": h.get("source_name") or f"lumen_light_{i}",
                "pos": to_ue(pos_wu),
                "colour": col,
                "intensity": round(inten * LUMEN_POINT_LIGHT_UNITS * scale_adj, 3),
                "falloff": 4.0,
                "radius": round(r_wu * 304.8, 1),
                "source_radius": 20.0,
                "source": f"ir/{h.get('kind', 'placed_light')}",
            }
            if h.get("kind") == "spot_light":
                outer = round(max(5.0, min(80.0, float(h.get("outer_cone_deg") or 44.0))), 2)
                inner_raw = h.get("inner_cone_deg")
                inner = round(max(0.0, min(outer - 1.0, float(inner_raw if inner_raw is not None else outer * 0.5))), 2)
                entry_out["type"] = "spot"
                entry_out["rot"] = _halo_dir_to_ue_rot(h.get("direction_halo") or [1.0, 0.0, 0.0])
                entry_out["outer_cone"] = outer
                entry_out["inner_cone"] = inner
            lumen_out.append(entry_out)
    else:
        for e in placement.get("entries", []):
            if e.get("kind") == "sky" or not e.get("pos"):
                continue
            r = ce_rotation(*(e.get("rot") or [0.0, 0.0, 0.0]))
            for li, l in enumerate(e.get("lights") or []):
                raw_inten = l.get("intensity") if "intensity" in l else l.get("power")
                if raw_inten is not None:
                    inten = float(raw_inten)
                    if inten <= 0.0:
                        continue  # skip flare-only / off light markers
                else:
                    inten = 1.0
                argb = l.get("color_lower_argb") or [0, 0, 0, 0]
                raw_col = (l.get("color_rgb")
                           or (argb[1:4] if len(argb) >= 4 and any(argb[1:4]) else None)
                           or l.get("color")
                           or [1.0, 1.0, 1.0])
                col, inten = _normalize_light_rgb_intensity(raw_col, inten)
                if col is None:
                    continue
                off = l.get("offset") or l.get("pos") or [0.0, 0.0, 0.0]
                pos_wu = [e["pos"][k] + sum(r[k][j] * off[j] for j in range(3)) for k in range(3)]
                r_wu = max(0.5, min(60.0, float(l.get("radius") or l.get("cutoff_distance") or 4.0)))
                entry_out = {
                    "name": f"{e.get('asset') or e.get('kind') or 'light'}_{li}",
                    "pos": to_ue(pos_wu),
                    "colour": col,
                    "intensity": round(min(50.0, inten) * LUMEN_POINT_LIGHT_UNITS * scale_adj, 3),
                    "falloff": 4.0,
                    "radius": round(r_wu * 304.8, 1),
                    "source_radius": 20.0,
                    "source": "placement/light",
                }
                is_spot = (
                    (l.get("h3") or {}).get("type") == 1
                    or (l.get("h2") or {}).get("type") in (2, 3)
                    or l.get("light_type") == 1
                    or l.get("type") == "spot"
                )
                if is_spot:
                    ldir = l.get("direction") or [1.0, 0.0, 0.0]
                    wdir = [sum(r[k][j] * float(ldir[j]) for j in range(3)) for k in range(3)]
                    has_half_rad = "light_type" in l
                    if l.get("outer_cone_deg"):
                        raw_outer = float(l["outer_cone_deg"])
                    elif has_half_rad and (l.get("fov_rad") or l.get("cutoff_angle")):
                        raw_outer = math.degrees(float(l.get("fov_rad") or l.get("cutoff_angle")))
                    elif (l.get("h2") or {}).get("fov_rad") or l.get("cutoff_angle") or l.get("fov_rad"):
                        raw_outer = 0.5 * math.degrees(float(
                            (l.get("h2") or {}).get("fov_rad")
                            or l.get("cutoff_angle")
                            or l.get("fov_rad")
                        ))
                    else:
                        raw_outer = 44.0
                    outer = round(max(5.0, min(80.0, raw_outer)), 2)
                    if l.get("inner_cone_deg") is not None:
                        raw_inner = float(l["inner_cone_deg"])
                    elif l.get("inner_cone_rad"):
                        raw_inner = math.degrees(float(l["inner_cone_rad"]))
                    else:
                        raw_inner = outer * 0.5
                    inner = round(max(0.0, min(outer - 1.0, raw_inner)), 2)
                    entry_out["type"] = "spot"
                    entry_out["rot"] = _halo_dir_to_ue_rot(wdir)
                    entry_out["outer_cone"] = outer
                    entry_out["inner_cone"] = inner
                lumen_out.append(entry_out)
    if scene:
        lumen_out.extend(emissive_fixture_lights(scene, level.get("decor") or [], offset_cm=offset_cm))
    if lumen_out:
        existing = [l for l in (level.get("lights") or [])
                    if not str(l.get("source", "")).startswith(("ir/", "placement/", "emissive_fixture"))]
        level["lights"] = existing + lumen_out
    return len(lumen_out)


def export_pcg_candidates(pcg_out_dir, map_name, placement, delta, ir):
    """Export offline Editor PCG candidate points & job request (`MjolnirPCGLibrary`
    contract: Blender right-handed Z-up metres, `/Game/MJOLNIR/PCGAuthoring/` graph,
    `0 < scale_min <= scale_max`, `<= 2,000,000` points)."""
    os.makedirs(pcg_out_dir, exist_ok=True)
    points = []
    unit_m = float(placement.get("world_unit_meters") or 3.048)
    for e in placement.get("entries", []):
        is_dec = bool(e.get("decorator")) or e.get("tag_class") in ("DECR", "dctr")
        if not is_dec or not isinstance(e.get("pos"), list) or len(e["pos"]) < 3:
            continue
        if len(points) >= MAX_PCG_POINTS:
            break
        p = e["pos"]
        # Authoring right-handed Z-up metres: MjolnirPCGLibrary converts to UE cm
        # via (100*X, -100*Y, 100*Z), matching to_ue(p) = ((p+delta) * (304.8, -304.8, 304.8)).
        pos_m = [round((float(p[k]) + float(delta[k])) * unit_m, 6) for k in range(3)]
        normal = [0.0, 0.0, 1.0]
        basis = e.get("basis")
        if isinstance(basis, list) and len(basis) >= 3 and isinstance(basis[2], list) and len(basis[2]) >= 3:
            up = [float(basis[2][k]) for k in range(3)]
            nlen = math.sqrt(sum(c * c for c in up))
            if nlen > 1e-5:
                normal = [round(c / nlen, 6) for c in up]
        asset = str(e.get("asset") or "decorator").replace("\\", "/")
        biome = asset.rsplit("/", 1)[-1] or "decorator"
        points.append({
            "id": len(points),
            "position": pos_m,
            "normal": normal,
            "density": 1.0,
            "biome_mask": 1,
            "kind": "decorator",
            "biome": biome,
        })
    safe_map = "".join(c if c.isalnum() or c == "_" else "_" for c in map_name.upper()).strip("_") or "MAP"
    cand_path = os.path.abspath(os.path.join(pcg_out_dir, "decorators.candidates.json"))
    out_pcg_path = os.path.abspath(os.path.join(pcg_out_dir, "decorators.pcg.json"))
    req_path = os.path.abspath(os.path.join(pcg_out_dir, "request.json"))
    cand_doc = {
        "schema": 1,
        "coordinates": "authoring metres Z up",
        "align_to_normal": True,
        "source_decorators": (ir or {}).get("pcg_decorators") or [],
        "points": points,
    }
    with open(cand_path, "w", encoding="utf-8") as f:
        json.dump(cand_doc, f, separators=(",", ":"))
    req_doc = {
        "jobs": [{
            "input": cand_path,
            "output": out_pcg_path,
            "graph": f"/Game/MJOLNIR/PCGAuthoring/{safe_map}/PCG_decorators",
            "seed": 1337,
            "scale_min": 0.85,
            "scale_max": 1.15,
        }]
    }
    with open(req_path, "w", encoding="utf-8") as f:
        json.dump(req_doc, f, indent=2)
        f.write("\n")
    return len(points), cand_path, req_path


def synthesize_h4_ordnance_weapons(placement, to_ue, yaw_ue, spawn_time, pickup_flags, item_lift=0.0):
    """Synthesize symmetric multiplayer weapon pickups from Halo 4 `initial_drop_point`
    scenery pads when a converted Gen 4 map carries zero direct `weapon_palette` entries."""
    ordnance_entries = [
        e for e in (placement or {}).get("entries", [])
        if str(e.get("asset", "")).replace("\\", "/").lower().endswith("/initial_drop_point")
        or (e.get("mp_filter") or {}).get("role") == "ordnance_drop"
    ]
    cycle = ("sniper_rifle", "rocket_launcher", "shotgun", "battle_rifle", "energy_sword")
    out = []
    for idx, e in enumerate(ordnance_entries):
        pos = [e["pos"][0], e["pos"][1], e["pos"][2] + item_lift]
        item = {
            "type": cycle[idx % len(cycle)],
            "pos": to_ue(pos),
            "yaw": yaw_ue(e.get("rot", [0, 0, 0])),
            "set": {"multiplayer data.spawn time": spawn_time(e, idx)},
        }
        item["set"].update(pickup_flags(False))
        out.append(item)
    return out


def apply_flux_water_hints(level, decor, ir):
    """Opt-in Fluid Flux / M_CE_Ocean water binding (`--flux-water` or `--render-mode ue5`)
    derived from typed `stage_ir.json` `MaterialIr.pbr.water_flux` (`WaterFluxSpec`)
    when the level does not already carry a `flux` domain, `OCEAN_MAPS` entry,
    or native `M_CE_H3Water` water materials."""
    if level.get("flux") or (level.get("environment") or {}).get("water"):
        return False
    has_h3_water = any(
        isinstance(m, dict) and str(m.get("parent", "")).endswith("M_CE_H3Water")
        for item in (decor or [])
        if isinstance(item, dict)
        for m in (item.get("materials") or [])
    )
    if has_h3_water:
        return False
    mats = (ir or {}).get("materials") or {}
    water_specs = [
        (m.get("pbr") or {}).get("water_flux")
        for m in mats.values()
        if m.get("class") == "water"
        and (m.get("pbr") or {}).get("water_flux")
        and (m.get("pbr") or {}).get("water_flux", {}).get("enabled", True)
    ]
    if not water_specs:
        return False
    w0 = water_specs[0]
    wave_m = float(w0.get("wave_height_m") or 0.0)
    # M_CE_Ocean WaveAmplitude is dimensionless wave scale (0.06..0.55), not cm.
    wave_amp = round(max(0.06, min(0.55, wave_m * 3.0)), 2) if wave_m > 0.0 else 0.25
    env = level.setdefault("environment", {})
    # Emit real MJOLNIRLevelLoader / M_CE_Ocean keys (`waves` + numeric `WaveAmplitude`).
    env["water"] = {
        "style": "ocean",
        "waves": wave_amp,
        "params": {
            "WaveAmplitude": wave_amp,
        },
    }
    return True


def staged_runtime_trigger_volumes(placement, to_ue):
    """All staged world-space & kill/safe trigger volumes in Unreal cm matching
    KillFloor.insideBox / triggers.lua (`pos`, `forward`, `left`, `up`, `extents` in cm)."""
    out, seen = [], set()
    for idx, v in enumerate(placement.get("trigger_volumes") or []):
        if not isinstance(v, dict):
            continue
        obj_name = v.get("object_name") if v.get("object_name") is not None else v.get("object_name_index")
        if obj_name is not None and int(obj_name) >= 0:
            continue
        name = str(v.get("name") or "").strip()
        folded = _fold_blam_name(name)
        if not folded or folded in seen:
            continue
        pos = v.get("position") or v.get("pos_wu") or v.get("pos")
        fwd = v.get("forward")
        up = v.get("up")
        ext = v.get("extents") or v.get("extents_wu")
        if not (pos and fwd and up and ext and len(pos) == 3 and len(fwd) == 3 and len(up) == 3 and len(ext) == 3):
            continue
        if not all(math.isfinite(float(c)) for c in (*pos, *fwd, *up, *ext)):
            continue
        if any(float(c) <= 0.0 for c in ext):
            continue
        fx, fy, fz = (float(c) for c in fwd)
        ux, uy, uz = (float(c) for c in up)
        flen = math.sqrt(fx * fx + fy * fy + fz * fz)
        ulen = math.sqrt(ux * ux + uy * uy + uz * uz)
        if flen < 1e-6 or ulen < 1e-6:
            continue
        fx, fy, fz = fx / flen, fy / flen, fz / flen
        ux, uy, uz = ux / ulen, uy / ulen, uz / ulen
        lx, ly, lz = uy * fz - uz * fy, uz * fx - ux * fz, ux * fy - uy * fx
        llen = math.sqrt(lx * lx + ly * ly + lz * lz)
        if llen < 1e-6:
            continue
        lx, ly, lz = lx / llen, ly / llen, lz / llen
        ux, uy, uz = fy * lz - fz * ly, fz * lx - fx * lz, fx * ly - fy * lx
        seen.add(folded)
        out.append({
            "index": int(v.get("index", idx)),
            "name": name,
            "shape": "box",
            "pos": to_ue([float(c) for c in pos]),
            "forward": [round(fx, 6), round(-fy, 6), round(fz, 6)],
            "left": [round(lx, 6), round(-ly, 6), round(lz, 6)],
            "up": [round(ux, 6), round(-uy, 6), round(uz, 6)],
            "extents": [round(float(c) * WU_CM, 2) for c in ext],
            "is_kill": bool(v.get("is_kill")),
            "is_safe": bool(v.get("is_safe")),
        })
    return out


def _fold_blam_name(name):
    return str(name or "").strip().lower().replace(" ", "_").replace("-", "_")


def staged_device_groups_and_names(placement, level):
    """Merge staged H1/H2 `device_groups` and claimed `blam` placement `object_names`
    into `level['blam']` without colliding with `add_doors` entries, emitting
    unclaimed names, or exceeding Blam's 31-char limit."""
    blam = level.setdefault("blam", {})
    groups = blam.setdefault("device_groups", [])
    seen_exact = {g.get("name") for g in groups if isinstance(g, dict) and g.get("name")}
    seen_g = {_fold_blam_name(g.get("name")) for g in groups if isinstance(g, dict)}
    for g in (placement or {}).get("device_groups") or []:
        if not isinstance(g, dict):
            continue
        name = str(g.get("name") or "").strip()[:31]
        folded = _fold_blam_name(name)
        if not folded or name in seen_exact or folded in seen_g:
            continue
        seen_exact.add(name)
        seen_g.add(folded)
        init_val = float(g.get("initial_value") or 0.0)
        if not math.isfinite(init_val):
            init_val = 0.0
        groups.append({
            "name": name,
            "initial_value": init_val,
            "flags": int(g.get("flags") or 0),
        })

    names = blam.setdefault("object_names", [])
    seen_n = {_fold_blam_name(n) for n in names if isinstance(n, str)}

    def add_name(raw):
        s = str(raw or "").strip()[:31]
        fn = _fold_blam_name(s)
        if fn and fn not in seen_n:
            seen_n.add(fn)
            names.append(s)

    for grp in ("vehicles", "weapons", "equipment", "objects"):
        for p in blam.get(grp) or []:
            if isinstance(p, dict) and p.get("name"):
                add_name(p["name"])
    return groups, names


def starting_profile_kits(placement, staging, resolve, trait_weapons, halo2, grenades=STARTING_GRENADES):
    """Extract scenario `starting_profiles` (H1/H2 campaign/custom profiles) and
    optional fallback `starting_equipment` kit when MP starting_equipment is absent."""
    raw = (placement or {}).get("starting_profiles")
    if not raw:
        se = _read_optional_json(os.path.join(staging, "starting_equipment.json"))
        if isinstance(se, dict):
            raw = se.get("starting_profiles")
    if not raw or not isinstance(raw, list):
        return [], []
    profiles_out = []
    fallback_kits = []
    for idx, p in enumerate(raw):
        if not isinstance(p, dict):
            continue
        prim_raw = p.get("primary_weapon")
        sec_raw = p.get("secondary_weapon")
        prim_cand = resolve("weapons", norm(prim_raw)) if prim_raw else None
        sec_cand = resolve("weapons", norm(sec_raw)) if sec_raw else None
        prim = prim_cand if (prim_cand and prim_cand not in NON_TRAIT_WEAPONS) else None
        sec = sec_cand if (sec_cand and sec_cand not in NON_TRAIT_WEAPONS) else None
        frag = int(p.get("frag_grenades", grenades[0]) or 0)
        plasma = int(p.get("plasma_grenades", grenades[1]) or 0)
        rec = {
            "index": idx,
            "name": str(p.get("name") or f"profile_{idx}"),
            "primary_weapon": prim,
            "secondary_weapon": sec,
            "primary_rounds_loaded": int(p.get("primary_rounds_loaded", 0) or 0),
            "primary_rounds_total": int(p.get("primary_rounds_total", 0) or 0),
            "secondary_rounds_loaded": int(p.get("secondary_rounds_loaded", 0) or 0),
            "secondary_rounds_total": int(p.get("secondary_rounds_total", 0) or 0),
            "frag_grenades": frag,
            "plasma_grenades": plasma,
        }
        for k in ("starting_health_modifier", "starting_shield_modifier",
                  "starting_health_damage", "starting_shield_damage"):
            if k in p and isinstance(p[k], (int, float)) and math.isfinite(float(p[k])):
                rec[k] = round(float(p[k]), 4)
        profiles_out.append(rec)
        if not fallback_kits and (prim or sec):
            weps = [w for w in (prim, sec) if w]
            if len(weps) == 2 and weps[0] == weps[1]:
                weps = [weps[0]]
            kit = {
                "families": sorted(all_families(halo2)),
                "weapons": weps,
                "frag_grenades": frag,
                "plasma_grenades": plasma,
                "profile": True,
                "traits": {
                    "primary_weapon": TRAIT_WEAPON_MAP_DEFAULT,
                    "secondary_weapon": TRAIT_WEAPON_MAP_DEFAULT,
                    "grenades": TRAIT_GRENADES_MAP_DEFAULT,
                },
            }
            fallback_kits.append(kit)
    return profiles_out, fallback_kits


_SCRIPT_VOL_NOT_RE = re.compile(r"\(\s*not\s+\(\s*volume_test_(?:objects?|players(?:_all)?)\s+([A-Za-z0-9_.\-]+)\b", re.I)
_SCRIPT_VOL_RE = re.compile(r"\(\s*volume_test_(?:objects?|players(?:_all)?)\s+([A-Za-z0-9_.\-]+)\b", re.I)
_SCRIPT_DEV_POS_RE = re.compile(r"\(\s*device_set_position\s+([A-Za-z0-9_.\-]+)\s+([-+]?\d*\.?\d+)\s*\)", re.I)
_SCRIPT_DEV_POS_IMM_RE = re.compile(r"\(\s*device_set_position_immediate\s+([A-Za-z0-9_.\-]+)\s+([-+]?\d*\.?\d+)\s*\)", re.I)
_SCRIPT_DEV_PWR_RE = re.compile(r"\(\s*device_set_power\s+([A-Za-z0-9_.\-]+)\s+([-+]?\d*\.?\d+)\s*\)", re.I)
_SCRIPT_BSP_RE = re.compile(r"\(\s*switch_bsp\s+(\d+)\s*\)", re.I)
_SCRIPT_ZONE_SET_RE = re.compile(r"\(\s*switch_zone_set\s+([A-Za-z0-9_.\-]+)\s*\)", re.I)
_SCRIPT_CREATE_RE = re.compile(r"\(\s*object_create(?:_anew)?\s+([A-Za-z0-9_.\-]+)\s*\)", re.I)
_SCRIPT_AI_PLACE_RE = re.compile(r"\(\s*ai_place\s+([A-Za-z0-9_.\-/]+)\s*\)", re.I)
_SCRIPT_AI_KILL_RE = re.compile(r"\(\s*(ai_kill|ai_erase)\s+([A-Za-z0-9_.\-/]+)\s*\)", re.I)
_SCRIPT_AI_ALLEGIANCE_RE = re.compile(r"\(\s*ai_allegiance\s+([A-Za-z0-9_.\-]+)\s+([A-Za-z0-9_.\-]+)\s*\)", re.I)
_SCRIPT_AI_MIGRATE_RE = re.compile(r"\(\s*ai_migrate\s+([A-Za-z0-9_.\-/]+)\s+([A-Za-z0-9_.\-/]+)\s*\)", re.I)
_SCRIPT_SV_SAY_RE = re.compile(r'\(\s*(?:sv_say|print)\s+"((?:[^"\\]|\\.)*)"\s*\)', re.I)
_SCRIPT_OBJ_COLL_RE = re.compile(r"\(\s*(?:object_set_collideable|object_set_physics)\s+([A-Za-z0-9_.\-]+)\s+(true|false|0|1)\s*\)", re.I)
_SCRIPT_HUD_OBJ_RE = re.compile(r'\(\s*(?:hud_set_objective_text|chud_show_screen_objective)\s+(?:"((?:[^"\\]|\\.)*)"|([^\s)]+))\s*\)', re.I)
_SCRIPT_HUD_HELP_RE = re.compile(r'\(\s*(?:hud_set_help_text|hud_set_training_text)\s+(?:"((?:[^"\\]|\\.)*)"|([^\s)]+))\s*\)', re.I)
_SCRIPT_SHOW_HUD_RE = re.compile(r"\(\s*(?:show_hud|chud_show)\s+(true|false|0|1)\s*\)", re.I)
_SCRIPT_DEV_GRP_RE = re.compile(r"\(\s*device_group_set(?:_immediate)?\s+(?:none\s+)?([A-Za-z0-9_.\-]+)\s+([-+]?\d*\.?\d+)\s*\)", re.I)
_SCRIPT_FLASH_RE = re.compile(r"\(\s*(?:unit_set_desired_flashlight_state|unit_set_integrated_flashlight)\s+(?:(\((?:[^()]|\([^()]*\))*\)|[A-Za-z0-9_.\-]+)\s+)?(true|false|0|1)\s*\)", re.I)
_SCRIPT_RIDER_EJ_RE = re.compile(r"\(\s*set\s+rider_ejection\s+(true|false|0|1)\s*\)", re.I)
_SCRIPT_FADE_RE = re.compile(
    r"\(\s*fade_in(?:\s+([-+]?\d*\.?\d+)\s+([-+]?\d*\.?\d+)\s+([-+]?\d*\.?\d+)\s+(\d+))?\b",
    re.I,
)


def _extract_script_actions(body):
    actions = []
    for m in _SCRIPT_DEV_POS_RE.finditer(body):
        actions.append((m.start(), {"action": "device_set_position", "target": m.group(1), "value": float(m.group(2))}))
    for m in _SCRIPT_DEV_POS_IMM_RE.finditer(body):
        actions.append((m.start(), {"action": "device_set_position_immediate", "target": m.group(1), "value": float(m.group(2))}))
    for m in _SCRIPT_DEV_PWR_RE.finditer(body):
        actions.append((m.start(), {"action": "device_set_power", "target": m.group(1), "value": float(m.group(2))}))
    for m in _SCRIPT_BSP_RE.finditer(body):
        actions.append((m.start(), {"action": "switch_bsp", "bsp": int(m.group(1))}))
    for m in _SCRIPT_ZONE_SET_RE.finditer(body):
        raw = m.group(1)
        zone = int(raw) if raw.isdigit() else raw
        actions.append((m.start(), {"action": "switch_zone_set", "zone": zone}))
    for m in _SCRIPT_CREATE_RE.finditer(body):
        actions.append((m.start(), {"action": "object_create", "target": m.group(1)}))
    for m in _SCRIPT_AI_PLACE_RE.finditer(body):
        actions.append((m.start(), {"action": "ai_place", "target": m.group(1)}))
    for m in _SCRIPT_AI_KILL_RE.finditer(body):
        actions.append((m.start(), {"action": m.group(1).lower(), "target": m.group(2)}))
    for m in _SCRIPT_AI_ALLEGIANCE_RE.finditer(body):
        actions.append((m.start(), {"action": "ai_allegiance", "team_a": m.group(1), "team_b": m.group(2)}))
    for m in _SCRIPT_AI_MIGRATE_RE.finditer(body):
        actions.append((m.start(), {"action": "ai_migrate", "from": m.group(1), "to": m.group(2)}))
    for m in _SCRIPT_SV_SAY_RE.finditer(body):
        actions.append((m.start(), {"action": "sv_say", "text": m.group(1)}))
    for m in _SCRIPT_OBJ_COLL_RE.finditer(body):
        val = m.group(2).lower() in ("true", "1")
        actions.append((m.start(), {"action": "object_set_collideable", "target": m.group(1), "value": val}))
    for m in _SCRIPT_HUD_OBJ_RE.finditer(body):
        actions.append((m.start(), {"action": "hud_set_objective_text", "text": m.group(1) if m.group(1) is not None else m.group(2)}))
    for m in _SCRIPT_HUD_HELP_RE.finditer(body):
        actions.append((m.start(), {"action": "hud_set_help_text", "text": m.group(1) if m.group(1) is not None else m.group(2)}))
    for m in _SCRIPT_SHOW_HUD_RE.finditer(body):
        val = m.group(1).lower() in ("true", "1")
        actions.append((m.start(), {"action": "show_hud", "value": val}))
    for m in _SCRIPT_DEV_GRP_RE.finditer(body):
        actions.append((m.start(), {"action": "device_group_set", "target": m.group(1), "value": float(m.group(2))}))
    for m in _SCRIPT_FLASH_RE.finditer(body):
        val = m.group(2).lower() in ("true", "1")
        tgt = (m.group(1) or "").strip()
        act = {"action": "unit_set_desired_flashlight_state", "value": val}
        if tgt and not tgt.startswith("("):
            act["target"] = tgt
        actions.append((m.start(), act))
    for m in _SCRIPT_RIDER_EJ_RE.finditer(body):
        val = m.group(1).lower() in ("true", "1")
        actions.append((m.start(), {"action": "rider_ejection", "value": val}))
    for m in _SCRIPT_FADE_RE.finditer(body):
        act = {"action": "fade_in"}
        if m.group(1) is not None:
            act.update({
                "r": float(m.group(1)),
                "g": float(m.group(2)),
                "b": float(m.group(3)),
                "ticks": int(m.group(4)),
            })
        actions.append((m.start(), act))
    actions.sort(key=lambda item: item[0])
    return [act for _, act in actions]


def staged_scenario_scripts(staging):
    """Build declarative `scenario_scripts` (`startup`, `on_volume_enter`,
    `on_volume_exit`, `scripts`) from staged `scripts.json` (`blam-cache`
    H1/H2/H3 HSC decompilation)."""
    doc = (_read_optional_json(os.path.join(staging, "scripts.json"))
           or _read_optional_json(os.path.join(staging, "scripts", "scripts.json")))
    if not isinstance(doc, dict):
        return None
    raw_scripts = doc.get("scripts") or []
    if not raw_scripts and not (doc.get("globals") or []):
        return None
    startup = []
    on_volume_enter = []
    on_volume_exit = []
    summary = []
    for sc in raw_scripts:
        if not isinstance(sc, dict):
            continue
        sname = str(sc.get("name") or "")
        stype = str(sc.get("script_type") or "").lower()
        body = str(sc.get("body_hsc") or sc.get("body") or "")
        actions = _extract_script_actions(body)
        summary.append({
            "name": sname,
            "script_type": stype,
            "opcodes_used": sc.get("opcodes_used") or [],
        })
        if not actions:
            continue
        if stype == "startup":
            startup.extend(actions)
        elif stype in ("continuous", "dormant"):
            neg_spans = []
            seen_exit = set()
            for mnot in _SCRIPT_VOL_NOT_RE.finditer(body):
                neg_spans.append((mnot.start(), mnot.end()))
                vname = mnot.group(1)
                fv = _fold_blam_name(vname)
                if fv and fv not in seen_exit:
                    seen_exit.add(fv)
                    on_volume_exit.append({
                        "script": sname,
                        "volume": vname,
                        "once": stype == "dormant",
                        "actions": actions,
                    })
            seen_enter = set()
            for mvol in _SCRIPT_VOL_RE.finditer(body):
                if any(s <= mvol.start() <= e for s, e in neg_spans):
                    continue
                vname = mvol.group(1)
                fv = _fold_blam_name(vname)
                if fv and fv not in seen_enter:
                    seen_enter.add(fv)
                    on_volume_enter.append({
                        "script": sname,
                        "volume": vname,
                        "once": stype == "dormant",
                        "actions": actions,
                    })
    return {
        "engine": str(doc.get("engine") or ""),
        "startup": startup,
        "on_volume_enter": on_volume_enter,
        "on_volume_exit": on_volume_exit,
        "scripts": summary,
    }


def staged_trigger_volumes(placement, to_ue, include_kill_safe=False):
    """Convert staged world-space scenario trigger volumes (Halo wu, Blam axes;
    proven in halo3.dll 0x18016f55c) into `blam.trigger_volumes` entries.
    Excludes object-attached volumes, kill/safe volumes (unless requested),
    degenerate orthonormal bases, and folded-name duplicates (matching
    `crates/blam-cli/src/level.rs` trigger volume lookup)."""
    out, seen = [], set()
    for v in placement.get("trigger_volumes") or []:
        if not isinstance(v, dict):
            continue
        obj_name = v.get("object_name") if v.get("object_name") is not None else v.get("object_name_index")
        if obj_name is not None and int(obj_name) >= 0:
            continue
        if not include_kill_safe and (v.get("is_kill") or v.get("is_safe")):
            continue
        name = str(v.get("name") or "").strip()
        folded = re.sub(r"[\s-]", "_", name.lower())
        if not folded or folded in seen:
            continue
        pos = v.get("position") or v.get("pos_wu") or v.get("pos")
        fwd = v.get("forward")
        up = v.get("up")
        ext = v.get("extents") or v.get("extents_wu")
        if not (pos and fwd and up and ext and len(pos) == 3 and len(fwd) == 3 and len(up) == 3 and len(ext) == 3):
            continue
        if not all(math.isfinite(float(c)) for c in (*pos, *fwd, *up, *ext)):
            continue
        if any(float(c) <= 0.0 for c in ext):
            continue
        fx, fy, fz = (float(c) for c in fwd)
        ux, uy, uz = (float(c) for c in up)
        flen = math.sqrt(fx * fx + fy * fy + fz * fz)
        ulen = math.sqrt(ux * ux + uy * uy + uz * uz)
        if flen < 1e-6 or ulen < 1e-6:
            continue
        fx, fy, fz = fx / flen, fy / flen, fz / flen
        ux, uy, uz = ux / ulen, uy / ulen, uz / ulen
        # Reject collinear forward/up basis (`|cross(fwd, up)| < 1e-6`).
        cx, cy, cz = fy * uz - fz * uy, fz * ux - fx * uz, fx * uy - fy * ux
        if math.sqrt(cx * cx + cy * cy + cz * cz) < 1e-6:
            continue
        seen.add(folded)
        out.append({
            "name": name,
            "pos": to_ue([float(c) for c in pos]),
            "forward": [round(fx, 6), round(fy, 6), round(fz, 6)],
            "up": [round(ux, 6), round(uy, 6), round(uz, 6)],
            "extents": [float(c) for c in ext],
        })
    return out


def wire_scenario_script(level, staging, placement, out_level_path, code, spec):
    """Wire a staged or user-provided `.hsc` script (H1/H2 `translated.hsc` or H3
    `scripts/<map>.hsc`) into `blam.script` next to `out_level_path`, enabling
    `blam.clear.scripts`. Raises `FileNotFoundError` if an explicit path is missing."""
    import shutil
    if spec == "auto":
        rel = (placement.get("h3_scripts") or {}).get("hsc")
        candidates = ([os.path.join(staging, rel)] if rel else []) + [
            os.path.join(staging, "translated.hsc"),
            os.path.join(staging, "scripts", "translated.hsc"),
        ]
        src = next((c for c in candidates if c and os.path.isfile(c)), None)
        if not src:
            print("warning: --scenario-script auto found no staged .hsc; skipping blam.script", file=sys.stderr)
            return None
    else:
        src = spec
        if not src or not os.path.isfile(src):
            raise FileNotFoundError(f"Scenario script not found: {src}")
    script_name = f"{code.lower()}.hsc"
    dst_dir = os.path.dirname(os.path.abspath(out_level_path))
    os.makedirs(dst_dir, exist_ok=True)
    dst = os.path.join(dst_dir, script_name)
    if os.path.abspath(src) != os.path.abspath(dst):
        shutil.copyfile(src, dst)
    blam = level["blam"]
    blam["script"] = script_name
    blam.setdefault("clear", {})["scripts"] = True
    return script_name


def wire_h3_script(level, staging, placement, out_level_path, code, spec):
    """Backward-compatible alias for `wire_scenario_script`."""
    return wire_scenario_script(level, staging, placement, out_level_path, code, spec)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("staging")
    ap.add_argument("transform")
    ap.add_argument("out")
    ap.add_argument("--name")
    ap.add_argument("--code", help="the map's codename: its packages live under /Game/MJOLNIR/Maps/<CODE> "
                    "(docs/map_distribution.md); without it, the older /Game/MJOLNIR/Levels/<name>")
    ap.add_argument("--title")
    ap.add_argument("--description", help="the map's description in the menus (a custom map's own; "
                    "stock maps get one built from their title and source game)")
    ap.add_argument("--tag-map", help="the tag map (default: defs/level/ce-tag-map.json, or h2-tag-map.json "
                    "for a Halo 2 staging)")
    ap.add_argument("--custom-tag-map",
                    help="optional JSON overlay mapping custom non-CE asset paths to string candidates or "
                         "{type, tag} passthrough dicts")
    ap.add_argument("--starting-equipment", help="a CE map's starting equipment, as ce_starting_equipment.py "
                    "writes it (default: the staging's starting_equipment.json)")
    ap.add_argument("--terrain", help="terrain decor entry (JSON object)")
    ap.add_argument("--foliage", help="scatter_foliage.py's out.json: the level's `foliage` (its file beside "
                                      "the level file)")
    ap.add_argument("--sounds", help="tools/level/ce_sounds.py's output directory (its sounds.json): "
                                     "the map's ambient sound, imported under <root>/Sounds")
    ap.add_argument("--machines", help="tools/level/h2_machines.py's machines.json: Halo 2's turning parts as "
                                       "machines of the simulation's own, placed where the parts are, each "
                                       "part's mesh riding its machine (motion.follow)")
    ap.add_argument("--doors", help="tools/level/h2_door_machines.py's doors.json: Halo 2's machines that move "
                                    "in parts (doors, platforms, gears of several parts), placed with their "
                                    "controls and device groups, the level loader attaching each part's mesh "
                                    "(merge_ce_scene.py --doors) to its machine")
    ap.add_argument("--physics-props", help="tools/level/h2_breakable_props.py's physics_props.json: the props "
                                            "Halo 2's tags let players destroy, each placement a crate of the "
                                            "simulation's own that the level loader draws as the prop (`dress`)")
    ap.add_argument("--scene", help="the merged scene glTF, for the sun's direction "
                                    "(default: scene.gltf beside --terrain)")
    ap.add_argument("--bake", help="lightmap_bake's output, for the lightmap levels in CE's shadow and sun "
                                   "(default: bake beside --terrain)")
    ap.add_argument("--no-sun-mask", action="store_true",
                    help="leave the sun mask out of the level (the solver's lightmaps: the terrain copy's shadows "
                         "are the sun's shadows, and the mask would soften them)")
    ap.add_argument("--no-spawn-points", action="store_true",
                    help="do not place multiplayer spawn-point scenery at the starts")
    ap.add_argument("--game-type", choices=sorted(VEHICLE_SETS), default="all",
                    help="whose default vehicle set to place (default all: every vehicle)")
    ap.add_argument("--start-lift", type=float, default=START_LIFT,
                    help=f"Halo wu to raise player starts by (default {START_LIFT})")
    ap.add_argument("--sky-sun", action="store_true",
                    help="print the sky tag's sun as 'x,y,z' towards it in glTF space (lightmap_bake --sun) "
                         "and exit; nothing when the sky has no sun")
    ap.add_argument("--render-mode", choices=("classic", "ue5"), default="classic",
                    help="classic (default, lossless Halo fidelity) or ue5 (opt-in Lumen/water enhancements)")
    ap.add_argument("--lumen", action="store_true",
                    help="emit opt-in UE5 Lumen lights and skylight hints from stage_ir.json / placement.json")
    ap.add_argument("--lumen-cells", help="directory of structure_chunks.py SM_<CODE>_Lumen_*.json cell meshes")
    ap.add_argument("--shadow-shell", help="Unreal asset path or shadow_shell.py JSON for watertight indoor shadows")
    ap.add_argument("--pcg-out", help="directory to export offline Editor PCG decorator candidates & request.json")
    ap.add_argument("--flux-water", action="store_true",
                    help="apply opt-in Fluid Flux / ocean water hints from stage_ir.json when water shaders exist")
    ap.add_argument("--h3-script",
                    help="alias for --scenario-script (wire staged Halo 3 scripts/<map>.hsc or path into blam.script)")
    ap.add_argument("--scenario-script",
                    help="wire an H1/H2/H3 .hsc script into blam.script ('auto' checks h3_scripts.hsc / translated.hsc)")
    ap.add_argument("--include-trigger-volumes", action="store_true",
                    help="opt-in: emit staged world-space trigger volumes into blam.trigger_volumes (implied by --h3-script)")
    a = ap.parse_args()
    global NO_SUN_MASK
    NO_SUN_MASK = bool(a.no_sun_mask)
    if a.sky_sun:
        with open(os.path.join(a.staging, "placement.json"), encoding="utf-8") as _fh:
            s = sky_sun(json.load(_fh))
        if s:
            print(",".join(f"{c:.6f}" for c in s["gltf"]))
        return
    scene = a.scene or (os.path.join(os.path.dirname(a.terrain), "scene.gltf") if a.terrain else None)
    bake = a.bake or (os.path.join(os.path.dirname(a.terrain), "bake") if a.terrain else None)

    with open(os.path.join(a.staging, "placement.json"), encoding="utf-8") as _fh:
        placement = json.load(_fh)
    # A seated beacon's flares go where merge_ce_scene.py put its model (ce_seat.py).
    from ce_seat import seat
    seat(placement, a.staging, log=lambda *_: None)
    with open(a.transform) as _fh:
        t = json.load(_fh)
    source = staging_source(a.staging)
    if source == "halo2_mcc":
        warning = h2_decal_warning(placement)
        if warning:
            print(f"warning: {warning}", file=sys.stderr)
    tag_map_path = a.tag_map or {
        "halo2_mcc": H2_TAG_MAP,
        "halo3_mcc": H3_TAG_MAP,
        "haloreach_mcc": REACH_TAG_MAP,
        "halo4_mcc": H4_TAG_MAP,
        "halo2a_mcc": H3_TAG_MAP,
    }.get(source, TAG_MAP)
    if not a.tag_map and source in ("haloreach_mcc", "halo4_mcc"):
        with open(H3_TAG_MAP, encoding="utf-8") as _fh:
            tag_map = json.load(_fh)
        with open(tag_map_path, encoding="utf-8") as _fh:
            game_overlay = json.load(_fh)
        for sec, entries in game_overlay.items():
            if isinstance(entries, dict) and isinstance(tag_map.get(sec), dict):
                for k, v in entries.items():
                    tag_map[sec][norm(k)] = v
    else:
        with open(tag_map_path, encoding="utf-8") as _fh:
            tag_map = json.load(_fh)
    if a.custom_tag_map:
        with open(a.custom_tag_map, encoding="utf-8") as _fh:
            overlay = json.load(_fh)
        for sec, entries in overlay.items():
            if isinstance(entries, dict) and isinstance(tag_map.get(sec), dict):
                for k, v in entries.items():
                    tag_map[sec][norm(k)] = v
    # Every type the bake knows: it adds what the canvas palette lacks.
    with open(PALETTE_MAP) as _fh:
        palette = json.load(_fh)
    canvas = t["canvas"].upper()
    if canvas not in CANVASES:
        raise SystemExit(f"no blank level known for canvas {canvas}")
    with open(CANVASES[canvas]["blank"]) as _fh:
        blank = json.load(_fh)
    delta = t["delta"]
    name = a.name or os.path.basename(os.path.normpath(a.staging))
    to_ue = to_ue_from(t)

    def yaw_ue(rot):
        yaw = rot[0] if isinstance(rot, list) else rot
        return round(-math.degrees(yaw), 1)

    dropped = collections.Counter()
    weapons_meta = {}
    equipment_meta = {}
    vehicles_meta = {}
    weapons_sidecar = os.path.join(a.staging, "weapons.json")
    if os.path.isfile(weapons_sidecar):
        try:
            with open(weapons_sidecar, encoding="utf-8") as _fh:
                _wm = json.load(_fh)
            weapons_meta = {_norm_key(k): v for k, v in (_wm.get("weapons") or {}).items()}
            equipment_meta = {_norm_key(k): v for k, v in (_wm.get("equipment") or {}).items()}
        except (OSError, ValueError) as exc:
            print(f"warning: failed to load {weapons_sidecar}: {exc}", file=sys.stderr)
    vehicles_sidecar = os.path.join(a.staging, "vehicles.json")
    if os.path.isfile(vehicles_sidecar):
        try:
            with open(vehicles_sidecar, encoding="utf-8") as _fh:
                _vm = json.load(_fh)
            vehicles_meta = {_norm_key(k): v for k, v in (_vm.get("vehicles") or {}).items()}
        except (OSError, ValueError) as exc:
            print(f"warning: failed to load {vehicles_sidecar}: {exc}", file=sys.stderr)

    def resolve_entry(section, asset, vehicle_type=None, allow_infer=False):
        candidates = tag_map[section].get(asset)
        if candidates is None:
            if section == "vehicles":
                candidates = infer_vehicle_role(
                    vehicles_meta.get(asset),
                    asset=asset,
                    vehicle_type=vehicle_type,
                    vehicle_types_map=tag_map.get("vehicle_types"),
                )
            elif section == "weapons" and (allow_infer or asset in weapons_meta or asset.startswith("weapons/")):
                candidates = infer_weapon_role(weapons_meta.get(asset), asset=asset)
            elif section == "equipment" and (allow_infer or asset in equipment_meta or asset.startswith("powerups/")):
                candidates = infer_equipment_role(equipment_meta.get(asset), asset=asset)
        if candidates is None:
            dropped[f"{asset} (unmapped)"] += 1
            return None, None
        if isinstance(candidates, dict):
            candidates = [candidates]
        for c in candidates:
            if isinstance(c, dict) and c.get("tag"):
                ctype = c.get("type") if isinstance(c.get("type"), str) and c.get("type") else "custom"
                return ctype, str(c["tag"])
            if c in palette[section]:
                return c, None
        if candidates:
            dropped[f"{asset} (no equivalent in this game)"] += 1
        return None, None

    def resolve(section, asset, vehicle_type=None):
        return resolve_entry(section, asset, vehicle_type)[0]

    # CTF assigns a team by label. Points stay neutral in other modes.
    halo2 = source in CACHE_STAGED
    object_sets = {}
    if source == "halo2_mcc" and placement.get("spawn_zones") is not None:
        plan = h2_spawn_plan(placement, object_sets, a.code or name)
    else:
        # Existing stagings have no zones. They still use the shared tag.
        player_starts = placement["player_starts"]
        if source == "halo2_mcc":
            player_starts = [dict(s, game_types=["AllGames"]) for s in player_starts]
        plan, _ = spawn_plan(player_starts, halo2, object_sets)
    seen, starts, spawns = set(), [], []
    hidden_spawns = 0
    for p in plan:
        s = p["start"]
        lifted = [s["pos"][0], s["pos"][1], s["pos"][2] + a.start_lift]
        key = tuple(round(v, 2) for v in s["pos"])
        if key not in seen:
            seen.add(key)
            starts.append({"pos": to_ue(lifted), "yaw": yaw_ue(s["facing"])})
        spawn_set = {"multiplayer data.owner team": "neutral", "multiplayer data.megalo label": p["label"]}
        if p["hidden"]:
            spawn_set["multiplayer data.spawn flags"] = HIDE_UNLESS_REQUIRED
            hidden_spawns += 1
        spawns.append({
            "tag": p.get("tag", SPAWN_SCENERY),
            "group": "scenery",
            "pos": to_ue(lifted),
            "rot": [0, yaw_ue(s["facing"]), 0],
            "set": spawn_set,
        })

    vehicles, weapons, equipment, health_spots = [], [], [], []
    random_spots, random_groups, random_kept = [], [], collections.Counter()
    object_types = random_item_types()

    def random_lookup(perm_asset, tag_class):
        """An item collection permutation as a random item: its type here
        and its entry in the multiplayer object type list, or None and why."""
        perm_asset = norm(perm_asset)
        spec = equipment_meta.get(perm_asset)
        if perm_asset == HEALTH_PACK or (spec and spec.get("powerup_type_name") == "health"):
            return None, "a health pack is placed as a health pack spot"
        if perm_asset in tag_map["weapons"]:
            section = "weapons"
        elif perm_asset in tag_map["equipment"]:
            section = "equipment"
        elif tag_class == "weap" or perm_asset in weapons_meta:
            section = "weapons"
        else:
            section = "equipment"
        kind, custom_tag = resolve_entry(section, perm_asset, allow_infer=tag_class in ("weap", "eqip"))
        if not kind:
            return None, "nothing in this game stands in for it"
        tag = custom_tag or palette[section].get(kind)
        index = object_types.get(("weap" if section == "weapons" else "eqip", str(tag or "").lower()))
        if index is None:
            return None, f"{kind} is not in the multiplayer object type list (defs/level/object-types.json)"
        return {"type": kind, "section": section, "object_type": index}, None

    vehicle_sets = []
    plain_variants = collections.Counter()
    hidden_items = 0
    ground = collision_triangles(a.staging)
    unit_meters = placement.get("world_unit_meters") or 3.048
    reaches = {}
    raised = []
    for e in placement["entries"]:
        asset = norm(e.get("asset", ""))
        if e["kind"] == "vehicle":
            # A CE scenario stacks every game type's vehicles on the same
            # spots and spawns only the set its game type selects. Staging
            # that predates the spawn-flag fix reads 0 for every vehicle.
            mp_filter = e.get("mp_filter") or {}
            if mp_filter.get("spawn_flags", 0) & 4:
                dropped[f"{asset} (hidden mode-only placement)"] += 1
                continue
            v_modes = mp_filter.get("game_modes")
            if isinstance(v_modes, list) and v_modes and not item_families(v_modes, halo2):
                dropped[f"{asset} (in no game type the game plays)"] += 1
                continue
            raw_flags = e.get("spawn_flags")
            if raw_flags:
                flags = raw_flags
            elif isinstance(v_modes, list) and v_modes:
                v_fams = item_families(v_modes, False)
                bits = sum(VEHICLE_SETS[f] for f in v_fams if f in VEHICLE_SETS)
                flags = ALL_GAME_TYPES if bits == 0xF else (bits | (bits << 8))
            else:
                flags = ALL_GAME_TYPES
            if not flags & VEHICLE_SETS[a.game_type]:
                dropped[f"{asset} (not in {a.game_type}'s vehicle set)"] += 1
                continue
            kind, custom_tag = resolve_entry("vehicles", asset, e.get("vehicle_type"))
            if kind:
                lift = VEHICLE_LIFT.get(kind, VEHICLE_LIFT_DEFAULT)
                pos = [e["pos"][0], e["pos"][1], e["pos"][2] + lift]
                set_type = vehicle_set_type(asset, e.get("vehicle_type"))
                raw_team = e.get("team") if e.get("team") is not None else mp_filter.get("team")
                team = CE_TEAMS.get(raw_team, "neutral")
                abandon = max(e.get("respawn_on_empty_time") or mp_filter.get("abandon_time") or 0, 0) or VEHICLE_ABANDONMENT
                v = {"type": kind, "pos": to_ue(pos), "yaw": yaw_ue(e["rot"]),
                     # Halo 2+ vehicles carry spawn and abandonment timers;
                     # Reach/H4 carry them on `mp_filter`.
                     "set": {"multiplayer data.spawn time": spawn_time(e, len(vehicles)),
                             "multiplayer data.abandonment time": str(abandon),
                             "multiplayer data.owner team": CE_OWNER_TEAMS.get(team, "neutral"),
                             "multiplayer data.spawn flags": HIDE_UNLESS_REQUIRED}}
                if custom_tag:
                    v["tag"] = custom_tag
                if lift:
                    v["set"].update(NOT_AT_REST)
                if source == "halo2_mcc" and tilt(e["rot"]) and leans_with_ground(ground, e["pos"], e["rot"]):
                    v["set"].update(tilt(e["rot"]))
                variant = staged_variant(e)
                if (asset, variant) in VEHICLE_VARIANTS:
                    v["set"]["permutation data.variant name"] = VEHICLE_VARIANTS[asset, variant]
                elif variant not in (None, "default"):
                    plain_variants[f"{asset} as the plain {kind}: nothing stands in for its {variant} variant"] += 1
                vehicles.append(v)
                vehicle_sets.append({"type": set_type, "team": team,
                                     "default": flags & 0xF, "allowed": (flags >> 8) & 0xF})
        elif e["kind"] in ("netgame_equipment", "weapon", "equipment"):
            eq_spec = equipment_meta.get(asset)
            if asset == HEALTH_PACK or (eq_spec and eq_spec.get("powerup_type_name") == "health"):
                health_spots.append({
                    "tag": HEALTH_SPOT_SCENERY,
                    "group": "scenery",
                    "pos": to_ue(e["pos"]),
                    "rot": [0, yaw_ue(e.get("rot", [0, 0, 0])), 0],
                    "set": {"multiplayer data.owner team": MARKER_TEAM,
                            "multiplayer data.megalo label": HEALTH_SPOT_LABEL},
                })
                continue
            mp_filter = e.get("mp_filter") or {}
            if e["kind"] != "netgame_equipment" and (mp_filter.get("spawn_flags", 0) & 4):
                dropped[f"{asset} (hidden mode-only placement)"] += 1
                continue
            # The game types that place it. Gen 3+/4 stages record them under
            # `mp_filter.game_modes` on `weapon`/`equipment` entries; older
            # stagings put `game_types` directly on `netgame_equipment`.
            raw_modes = e.get("game_types") or mp_filter.get("game_modes") or ["AllGames"]
            families = item_families(raw_modes, halo2)
            if not families:
                dropped[f"{asset} (in no game type the game plays)"] += 1
                continue
            if asset in tag_map["weapons"]:
                section = "weapons"
            elif asset in tag_map["equipment"]:
                section = "equipment"
            elif e.get("tag_class") == "weap" or asset in weapons_meta:
                section = "weapons"
            elif e.get("tag_class") == "eqip" or eq_spec is not None:
                section = "equipment"
            else:
                section = "weapons" if e["kind"] == "weapon" else "equipment"
            kind, custom_tag = resolve_entry(
                section,
                asset,
                allow_infer=(
                    e.get("tag_class") in ("weap", "eqip")
                    or e["kind"] in ("weapon", "equipment")
                ),
            )
            # A collection of several items: a spot the variant's script
            # draws at, where the fixed pickup would start. Looked at before
            # the placement's own item, which is only the likeliest of them
            # and need not resolve for the rest to. The group keeps the
            # respawn time itself, without the spread a fixed placement's
            # takes (the draws already differ), and 0 for a pickup that never
            # comes back.
            group = None
            if e["kind"] == "netgame_equipment":
                drawn, why = random_items(e, random_lookup)
                if drawn:
                    never = spawn_time(e, 0) == "0"
                    group, why = random_item_group(random_groups, drawn,
                                                   0 if never else spawn_seconds(e) or DEFAULT_RESPAWN,
                                                   families, e.get("item_collection"),
                                                   limited=families != all_families(halo2))
                if why:
                    kept = ("place the collection's likeliest item only" if kind
                            else "place nothing: its likeliest item stands for nothing in this game either")
                    random_kept[(f"{e.get('item_collection') or asset}: {why}", kept)] += 1
            if not kind and not group:
                continue
            lift = 0.0 if e.get("levitate") else ITEM_LIFT
            if lift and ground and e.get("model"):
                model = e["model"]
                if model not in reaches:
                    reaches[model] = model_reach(os.path.join(a.staging, model), unit_meters)
                rise = round(ground_rise(ground, e["pos"], reaches[model]), 3)
                if rise > 0:
                    lift += rise
                    raised.append((rise, kind or RANDOM_ITEM_LABEL, e["pos"]))
            pos = [e["pos"][0], e["pos"][1], e["pos"][2] + lift]
            if group:
                # A script-made item is not a placement, so `levitate`
                # reaches it only as the unlifted position.
                random_spots.append({
                    "tag": HEALTH_SPOT_SCENERY,
                    "group": "scenery",
                    "pos": to_ue(pos),
                    "rot": [0, yaw_ue(e.get("rot", [0, 0, 0])), 0],
                    "set": {"multiplayer data.owner team": MARKER_TEAM,
                            "multiplayer data.megalo label": RANDOM_ITEM_LABEL,
                            RANDOM_ITEM_ORDER: str(group["order"])},
                })
                continue
            item = {"type": kind, "pos": to_ue(pos), "yaw": yaw_ue(e.get("rot", [0, 0, 0]))}
            if custom_tag:
                item["tag"] = custom_tag
            item["set"] = {"multiplayer data.spawn time": spawn_time(e, len(weapons) + len(equipment))}
            item["set"].update(pickup_flags(e.get("levitate")))
            # A floating pickup stays the way it was put. One that falls
            # turns as it lands, and its lift is worked out for an upright
            # item, so it keeps the yaw alone.
            if source == "halo2_mcc" and e.get("levitate"):
                item["set"].update(tilt(e["rot"]))
            if families != all_families(halo2):
                # Placed hidden under its set's label, as the spawn points
                # only some game types use are: the loader adds the label's
                # filter in the game types that play with it.
                item["set"]["multiplayer data.megalo label"] = set_label(object_sets, families)
                item["set"]["multiplayer data.spawn flags"] = HIDE_UNLESS_REQUIRED
                hidden_items += 1
            (weapons if section == "weapons" else equipment).append(item)

    if source == "halo4_mcc" and not weapons:
        weapons.extend(
            synthesize_h4_ordnance_weapons(placement, to_ue, yaw_ue, spawn_time, pickup_flags, item_lift=ITEM_LIFT)
        )

    # The object sets, now with the pickups' beside the spawn points'.
    if len(object_sets) > SPAWN_SET_POOL:
        raise SystemExit(f"{len(object_sets)} spawn and pickup sets; the variants carry {SPAWN_SET_POOL} labels for them")
    spawn_sets = [{"label": label, "families": sorted(families)} for families, label in object_sets.items()]
    for (what, kept), n in sorted(random_kept.items()):
        print(f"random pickup {what}; {n} spot(s) {kept}", file=sys.stderr)

    # What a player spawns holding (the scenario's starting equipment). CE's
    # staging keeps it beside the placements, written from the map by
    # ce_starting_equipment.py.
    staged_kits = placement.get("starting_equipment")
    kit_grenades, kit_fallback, kit_generic = STARTING_GRENADES, None, None
    sidecar = a.starting_equipment or os.path.join(a.staging, "starting_equipment.json")
    if staged_kits is None and os.path.exists(sidecar):
        with open(sidecar, encoding="utf-8") as _fh:
            staged = json.load(_fh)
        staged_kits = staged["starting_equipment"]
        kit_grenades = tuple(staged.get("grenades", STARTING_GRENADES))
        kit_fallback = staged.get("fallback_weapons")
        kit_generic = staged.get("generic_weapons")
    kits = starting_kits(staged_kits, halo2, resolve, palette.get("trait_weapons", []), kit_grenades, kit_fallback)
    starting_profiles, profile_fallback_kits = starting_profile_kits(
        placement, a.staging, resolve, palette.get("trait_weapons", []), halo2, kit_grenades
    )
    if not kits and profile_fallback_kits:
        kits = profile_fallback_kits
    generic = generic_kit(kit_generic, resolve, palette.get("trait_weapons", []), kit_grenades)

    assign_vehicle_labels(vehicle_sets, vehicles)

    single_bsp = bool(t.get("own_bsp")) and t.get("scenario_bsp_index") == 0
    wb = t["world_bounds"]
    lo_z, hi_z = CANVASES[canvas]["shipped_z"]
    if t.get("own_bsp"):
        # The BSP is the CE map alone: its box is the terrain's, and must not
        # reach down into the canvas's other BSPs' space.
        lo_z, hi_z = wb["min"][2], wb["max"][2]
    world_bounds = {
        "bsp": t["bsp_index"],
        "min": [
            round(wb["min"][0] - WORLD_MARGIN, 2),
            round(wb["min"][1] - WORLD_MARGIN, 2),
            round(min(wb["min"][2] - WORLD_MARGIN, lo_z - WORLD_MARGIN), 2),
        ],
        "max": [
            round(wb["max"][0] + WORLD_MARGIN, 2),
            round(wb["max"][1] + WORLD_MARGIN, 2),
            round(max(wb["max"][2] + WORLD_MARGIN, hi_z + WORLD_MARGIN), 2),
        ],
    }

    def sender_yaw(f):
        yaw = yaw_ue(f["facing"])
        if f["type"] == "TeleportFrom":
            yaw = round((yaw + 360.0) % 360.0 - 180.0, 1)
        return yaw

    teleporters = []
    pads = [f for f in placement["netgame_flags"] if f["type"] in TELEPORTER_SCENERY]
    ce_channel = lambda f: f.get("channel", f.get("team", 0))
    by_channel = {}
    for f in pads:
        by_channel.setdefault(ce_channel(f), set()).add(f["type"])
    for ch, ends in sorted(by_channel.items()):
        if ends != set(TELEPORTER_SCENERY):
            print(f"warning: CE teleporter channel {ch} has only {', '.join(sorted(ends))}; it cannot teleport",
                  file=sys.stderr)

    # Two-way pads (TELEPORTER_2WAY): channels a and b, each with one flag
    # of each kind, where a's "from" sits on b's "to" and b's "from" on a's.
    def one_each(ch):
        ends = [f for f in pads if ce_channel(f) == ch]
        return len(ends) == 2 and {f["type"] for f in ends} == set(TELEPORTER_SCENERY)

    def end(ch, kind):
        return next(f for f in pads if ce_channel(f) == ch and f["type"] == kind)

    def same_pad(src, dst):
        turned = abs((sender_yaw(src) - yaw_ue(dst["facing"]) + 180.0) % 360.0 - 180.0)
        return math.dist(src["pos"], dst["pos"]) < TELEPORTER_RADIUS and turned < TELEPORTER_2WAY_YAW

    links = {}   # CE channel -> the channel key its pads end up on
    for ch_a in sorted(by_channel):
        if ch_a in links or not one_each(ch_a):
            continue
        for ch_b in sorted(by_channel):
            if ch_b <= ch_a or ch_b in links or not one_each(ch_b):
                continue
            if (same_pad(end(ch_a, "TeleportFrom"), end(ch_b, "TeleportTo"))
                    and same_pad(end(ch_b, "TeleportFrom"), end(ch_a, "TeleportTo"))):
                links[ch_a] = links[ch_b] = (ch_a, ch_b)
                break
    # Halo 3 / Reach / H4 / H2A emit two-way pads as BOTH TeleportFrom and TeleportTo
    # on the same channel at N >= 2 spatial locations (each TeleportFrom paired with a TeleportTo).
    for ch in sorted(by_channel):
        if ch in links:
            continue
        ends = [f for f in pads if ce_channel(f) == ch]
        froms = [f for f in ends if f["type"] == "TeleportFrom"]
        tos = [f for f in ends if f["type"] == "TeleportTo"]
        if len(froms) >= 2 and len(froms) == len(tos):
            paired = set()
            for src in froms:
                match = next((j for j, dst in enumerate(tos)
                              if j not in paired and math.dist(src["pos"], dst["pos"]) < TELEPORTER_RADIUS), None)
                if match is not None:
                    paired.add(match)
            if len(paired) == len(froms):
                links[ch] = (ch, "single_2way")
    for ch in by_channel:
        links.setdefault(ch, (ch,))

    # The channel is a char enum naming 26 channels, alpha to zulu. A map
    # with more numbers the rest: the field takes a raw value, and the engine
    # pairs ends by value alone (0x1803e6600 compares the byte).
    dense = {key: i for i, key in enumerate(sorted(set(links.values()), key=lambda k: (k[0], len(k), str(k))))}
    if len(dense) > 127:
        sys.exit(f"{len(dense)} teleporter channels; a char enum holds 127")
    channel_value = lambda i: TELEPORTER_CHANNELS[i] if i < len(TELEPORTER_CHANNELS) else str(i)
    collision = ground if pads else []
    nudged = []
    for f in pads:
        ch = ce_channel(f)
        two_way = len(links[ch]) == 2
        if two_way and f["type"] == "TeleportFrom":
            continue   # the pad's 2-way end stands at its "teleport to" flag
        channel = dense[links[ch]]
        pos = f["pos"]
        if f["type"] == "TeleportTo" and collision:
            d = landing_nudge(collision, pos, f["facing"])
            if d:
                pos = [pos[0] + math.cos(f["facing"]) * d, pos[1] + math.sin(f["facing"]) * d, pos[2]]
                nudged.append(abs(d))
        teleporters.append({
            "tag": TELEPORTER_2WAY if two_way else TELEPORTER_SCENERY[f["type"]],
            "group": "scenery",
            "pos": to_ue(pos),
            # Reach's teleporter keeps a player's facing relative to the
            # sender: exit = receiver + (player - sender) + 180, the sender's
            # front facing the player who walks in. CE turns the player to the
            # receiver flag's facing and its "teleport from" flags point the
            # way players walk in, so a sender turned round makes walking in
            # head-on exit as CE does. As placed, players had to walk in
            # backwards to exit the right way (2026-10-01, Gephyrophobia).
            # A 2-way end takes its "teleport to" flag's facing, which
            # same_pad checked is its "teleport from" flag's turned round.
            "rot": [0, sender_yaw(f), 0],
            "set": {
                # Left unset, a pad is owned by team 0, so in every team game
                # red respawned on teleporter pads, by the blue base too (half
                # of red's respawns on Chill Out CTF, test copies 2026-11-07,
                # #346): the respawn search takes any scenery its team owns.
                # Who may use a pad does not depend on its team (sim
                # 0x3e5820 lists teleporters of any team).
                "multiplayer data.owner team": MARKER_TEAM,
                "multiplayer data.teleporter channel": channel_value(channel),
                "multiplayer data.boundary shape": "cylinder",
                "multiplayer data.boundary width or radius": str(
                    H2_TELEPORTER_RADIUS if source == "halo2_mcc" else TELEPORTER_RADIUS),
                "multiplayer data.boundary positive height": f"{TELEPORTER_HEIGHT}",
                "multiplayer data.boundary negative height": "0.1",
            },
        })
    if nudged:
        print(f"{len(nudged)} teleporter landing spot(s) moved to fit a Spartan "
              f"(up to {max(nudged):.2f} wu)", file=sys.stderr)
    if len(teleporters) > TELEPORTER_MAX:
        print(f"warning: {len(teleporters)} teleporter ends; the simulation keeps {TELEPORTER_MAX}, "
              "and the rest do nothing", file=sys.stderr)

    flag_stands = []
    for f in placement["netgame_flags"]:
        if f["type"] != "CtfFlag" or f["team"] not in CTF_TEAMS:
            continue
        flag_stands.append({
            "tag": FLAG_STAND_SCENERY,
            "group": "scenery",
            "pos": to_ue(f["pos"]),
            "rot": [0, yaw_ue(f["facing"]), 0],
            "set": {
                "multiplayer data.megalo label": FLAG_STAND_LABEL,
                "multiplayer data.owner team": CTF_TEAMS[f["team"]],
                "multiplayer data.boundary shape": "cylinder",
                "multiplayer data.boundary width or radius": f"{CAPTURE_RADIUS}",
                "multiplayer data.boundary positive height": f"{CAPTURE_HEIGHT}",
                "multiplayer data.boundary negative height": "0.5",
            },
        })
    ctf = {f["team"] for f in placement["netgame_flags"] if f["type"] == "CtfFlag"} >= set(CTF_TEAMS)
    if not ctf:
        flag_stands = []

    points, ctf_info, used = [], {}, []
    if source == "halo2_mcc" and ctf:
        points, ctf_info, used = h2_ctf_points(
            placement["netgame_flags"], to_ue, yaw_ue, HIDE_UNLESS_REQUIRED)
    locations = staged_named_locations(placement, to_ue)
    territories = {t["id"] for t in (locations or {}).get("territories", [])}
    markers = []
    for f in placement["netgame_flags"]:
        kind = tag_map["markers"].get(f["type"])
        if kind:
            marker = {"type": kind, "team": f.get("team", f.get("team_index", 0)),
                      "pos": to_ue(f["pos"]), "yaw": yaw_ue(f["facing"])}
            if source == "halo2_mcc" and kind == "hill" and "identifier" in f:
                marker["identifier"] = f["identifier"]
            markers.append(marker)
        elif f.get("h2_type") == 10 and f.get("identifier") in territories:
            continue  # Consumed as HUD places. This does not enable Territories gameplay.
        elif f not in used:
            dropped[f"netgame flag {f['type']}"] += 1
    objectives, objective_modes = objective_objects(
        markers, hill_flags_for(source), halo2=source == "halo2_mcc")
    if source == "halo2_mcc":
        objectives.extend(points)
        objective_modes.extend(mode for mode in H2_NEUTRAL_MODES if mode in ctf_info)
        reset_z = (placement.get("spawn_zones") or {}).get("objective_reset_z")
        objectives.extend(h2_fall_markers(reset_z, world_bounds, delta[2], HIDE_UNLESS_REQUIRED))

    # Halo 2's turning parts as the simulation's own machines (h2_machines.py),
    # at the parts' places and full rotation (Zanzibar's flywheels are
    # tilted). The mesh merge_ce_scene.py wrote for each part names its
    # staging entry; it rides that machine's Unreal actor.
    if a.machines:
        with open(a.machines, encoding="utf-8") as _fh:
            machines = json.load(_fh)
    else:
        machines = {}
    sim_machines, follow, gear_actors = [], {}, {}
    for n, e in enumerate(placement["entries"]):
        m = machines.get(e.get("asset")) if e.get("h2_motion") else None
        if not m:
            continue
        rot = e.get("rot") or [0.0, 0.0, 0.0]
        # A placement's own machine tag names its own actor, which wears the
        # part (h2_machines.py actors); an older machines.json has one tag
        # for every placement and the loader rides the mesh on its actor.
        own = (m.get("placements") or {}).get(str(n))
        sim_machines.append({"tag": own["tag"] if own else m["tag"], "group": "machines", "pos": to_ue(e["pos"]),
                             "rot": [0, yaw_ue(rot), 0],
                             "set": {"object data.rotation": "({}, {}, {})".format(*rot)}})
        follow[n] = {"class": own["class"] if own else m["class"], "pos": to_ue(e["pos"])}
        if own:
            gear_actors[n] = own

    decor = []
    if a.terrain:
        with open(a.terrain) as _fh:
            terrain = json.load(_fh)
        # One entry, or several (the opaque terrain and its transparent
        # sections, which are a mesh of their own).
        for i, item in enumerate(terrain if isinstance(terrain, list) else [terrain]):
            item.setdefault("id", f"{name}_terrain" + (f"_{i}" if i else ""))
            motion = item.get("motion")
            if motion and motion.get("entry") in follow:
                motion["follow"] = follow[motion["entry"]]
            decor.append(item)
    texture_root = (f"/Game/MJOLNIR/Maps/{a.code.upper()}" if a.code else f"/Game/MJOLNIR/Levels/{name}") + "/Textures"
    machine_flares = {}
    flares = flare_decor(placement, texture_root, to_ue, halo2=source == "halo2_mcc",
                         machine_flares=machine_flares)
    decor.extend(flares)
    spec_path = os.path.join(os.path.dirname(os.path.abspath(a.transform)), "materials.spec.json")
    if source == "halo2_mcc":
        spec = None
        if a.code and os.path.isfile(spec_path):
            with open(spec_path, encoding="utf-8") as f:
                spec = json.load(f)
        decor.extend(h2_sun_flares(placement, texture_root, to_ue, spec))
    decals = decal_decor(placement, scene, texture_root, delta) if (
        source in CACHE_STAGED or source in ("halo1_mcc", "halo1_classic")
    ) else []
    decor.extend(decals)

    titles = {
        "halo2_mcc": H2_TITLES,
        "halo3_mcc": H3_TITLES,
        "haloreach_mcc": REACH_TITLES,
        "halo4_mcc": H4_TITLES,
        "halo2a_mcc": H2A_TITLES,
    }.get(source, STOCK_TITLES)
    title = a.title or titles.get(name, name)
    flux = flux_sea(decor, a.staging)
    sky_cutoff = None
    if source == "halo3_mcc":
        sky_cutoff = h3_sky_atmosphere(a.staging, placement, spec_path, t.get("world_bounds"))
    level = {
        "schema_version": 1,
        "name": name,
        "title": title,
        "description": a.description or (
            f"{title}, from {SOURCE_GAMES.get(source, 'Halo')}: its own collision, spawns, vehicles, "
            "weapons and teleporters."
            if t.get("own_bsp")
            else f"Classic CE {name}, Slayer: collision inside {canvas} BSP {t['bsp_index']} "
            f"({t['bsp_tag']}) at Halo-wu offset ({delta[0]:.2f}, {delta[1]:.2f}, {delta[2]:.2f}); "
            "spawns, vehicles and weapons from the CE scenario."
        ),
        # The game the map comes from (the menus' and the hub's game filter).
        "game": {
            "halo2_mcc": "halo2",
            "halo3_mcc": "halo3",
            "haloreach_mcc": "haloreach",
            "halo4_mcc": "halo4",
            "halo2a_mcc": "halo2a",
        }.get(source, "halo1"),
        "canvas": {"scenario": canvas, "origin": [0, 0, 0]},
        # Started under the Megalo engine by MJOLNIRLevelLoader's native half.
        "multiplayer": True,
        # Rules: MJOLNIRLevelLoader's variants/slayer.mglo (convert_ce_map.sh
        # writes it with `mjolnir megalo write --mode slayer`).
        "variant": "slayer",
        # The game types the multiplayer menu (MJOLNIRLobby) offers for the
        # map; each needs its variants/<mode>.mglo installed. CTF needs a
        # flag for each team, King a HillFlag polygon, Oddball a ball spawn,
        # Race its track. Neutral modes need their own markers. The lobby
        # derives the other variants (Team King, Rally, ...) from these.
        "modes": ["slayer"] + (["ctf"] if ctf else []) + objective_modes,
        # The terrain's materials output CE's own colours; the level's
        # post-process volume keeps everything between them and the screen
        # neutral: fixed exposure, no local exposure, no filmic curve
        # (MJOLNIRLevelLoader "post").
        "environment": {**(env := environment(blank["environment"], placement, scene, a.staging, bake,
                                              f"/Game/MJOLNIR/Maps/{a.code.upper()}" if a.code else None)),
                        **sky_and_weather(placement, a.staging, to_ue),
                        **({"haze": fill} if (fill := h2_fog_fill(a.staging, to_ue) if source in CACHE_STAGED else None)
                           else {}),
                        **({"haze": h3} if (h3 := h3_haze(placement, to_ue, (env.get("sun") or {}).get("intensity", 8.0),
                                                           sky_cutoff))
                           else {}),
                        **({"water": {"style": "ocean", **({"params": OCEAN_MAPS[name]} if OCEAN_MAPS[name] else {})}}
                           if name in OCEAN_MAPS else {}),
                        **({"light_scale": H3_UNREAL_LIGHT_SCALE, "skylight": (h3_sky := h3_skylight(a.staging, placement, a.code))}
                           if source == "halo3_mcc" else {}),
                        "post": {"tone_curve": 0.0, "expand_gamut": 0.0, "blue_correction": 0.0,
                                 "manual_exposure": True, "exposure_bias": 0.0, "local_exposure": 1.0,
                                 **({**H3_DISPLAY, **h3_exposure(placement)} if source == "halo3_mcc" else {}),
                                 **(h3_bloom(placement) if source == "halo3_mcc" else {}),
                                 **({"sky_leak": H3_SKY_LEAK}
                                    if source == "halo3_mcc" and "cubemap" in h3_sky else {})}},
        "blam": {
            "clear": ({**blank["blam"]["clear"],
                       "blocks": blank["blam"]["clear"].get("blocks", []) + CANVAS_MISSION_BLOCKS}
                      if single_bsp else blank["blam"]["clear"]),
            "player_starts": starts,
            "vehicles": vehicles,
            "weapons": weapons,
            "equipment": equipment,
            "objects": ([] if a.no_spawn_points else spawns) + teleporters + flag_stands + health_spots
                       + random_spots + objectives + sim_machines,
            "world_bounds": [world_bounds],
            # A CE multiplayer map is a multiplayer scenario. The type does not
            # gate a launch (a multiplayer-typed map still starts under the
            # campaign engine), but it is what the scenario is.
            "set": {"type": "multiplayer", **(NO_CANVAS_DESIGNS if t.get("own_bsp") else {})},
            # The multiplayer engine creates objects that carry multiplayer
            # data (weapons, vehicles, the spawn points) only through the map
            # variant, which it builds from the placements whose tags a map
            # variant palette lists.
            "map_variant": True,
            # A map on its own BSP loads that BSP alone: every other canvas
            # BSP the starting zone set keeps active claims its own space.
            "active_bsps": [t["bsp_index"]] if t.get("own_bsp") else [],
            # A BSP built for index 0 (`level collision --bsp-index 0`) is
            # the scenario's only one: the bake drops the canvas mission's
            # other BSPs, zone sets, designs and seams.
            **({"single_bsp": t["bsp_index"]} if single_bsp else {}),
        },
        "markers": markers,
        "decor": decor,
    }
    if flux:
        level["flux"] = flux
        print(f"  sea: Fluid Flux coast {flux['coast']['res']} at {flux['coast']['cell']} cm, water at "
              f"{flux['coast']['water']} cm, over {flux['hide']}")
    if source not in CACHE_STAGED:
        haze = ce_planar_haze(level, math.dist(wb["min"], wb["max"]) * WU_CM)
        if haze:
            level["environment"]["haze"] = haze
    if h3:
        # The haze fogs the opaque surfaces now; their masters' own fog
        # would take them twice. Transparent ones keep theirs (Unreal's fog
        # only darkens an additive surface).
        for item in decor:
            for mat in item.get("materials") or []:
                if (isinstance(mat, dict) and (mat.get("scalars") or {}).get("FogDensity")
                        and "/M_CE_Environment" in str(mat.get("parent", ""))):
                    mat["scalars"]["FogDensity"] = 0.0
    if source in ("halo3_mcc", "haloreach_mcc", "halo4_mcc", "halo2a_mcc") and a.render_mode == "ue5":
        # UE5 Lumen mode runs on unified 256 physical exposure + ACES filmic:
        # non-LumenLit surfaces (sky, water, waterfalls, particles, decals, glass)
        # stay at 1:1 physical brightness via DisplayGain=1 and ExposureCancel=1.
        for item in decor:
            for mat in item.get("materials") or []:
                if isinstance(mat, dict) and "/Game/MJOLNIR/CE/M_CE_" in str(mat.get("parent", "")):
                    sc = mat.setdefault("scalars", {})
                    if float(sc.get("LumenLit", 0.0)) < 0.5:
                        sc["DisplayGain"] = 1.0
                        sc["ExposureCancel"] = 1.0
                        sc["IllumUnit"] = 1.0
                        sc["IllumExposureScale"] = 1.0
    else:
        gain = h3_display_gain() if source == "halo3_mcc" else None
        illum = h3_illum_exposure(placement) if gain else None
        if gain:
            for item in decor:
                for mat in item.get("materials") or []:
                    if isinstance(mat, dict) and "/Game/MJOLNIR/CE/M_CE_" in str(mat.get("parent", "")):
                        mat.setdefault("scalars", {})["DisplayGain"] = gain
                        mat["scalars"].setdefault("ExposureCancel", 0.0)
                        mat["scalars"].update(illum or {})
    write_hills(level, objectives, source == "halo2_mcc")
    if "race" in objective_modes:
        level["race_flags"] = race_list(objectives)
    if ctf:
        # The stands need no mesh of their own: CE's own flag base scenery
        # sits at each flag and comes in with the map's scenery.
        level["ctf"], _ = ctf_section([(CTF_TEAMS_UE[f["team"]], to_ue(f["pos"]), yaw_ue(f["facing"]))
                                       for f in placement["netgame_flags"]
                                       if f["type"] == "CtfFlag" and f["team"] in CTF_TEAMS])
        level["ctf"].update(ctf_info)
    if health_spots:
        level["health_pack"] = dict(HEALTH_PACK_MESH, materials=[ce_model_material("healthpack.png")])
    if vehicle_sets:
        level["vehicle_sets"] = vehicle_sets
    if random_groups:
        # What each slot's spots draw from, for the loader to write into the
        # variant in the game types the group is in.
        level["random_items"] = random_groups
    if spawn_sets:
        # The labels of the hidden spawn points and pickups, and the
        # families each set serves; the loader adds a filter for each label
        # the match's game type is in.
        level["spawn_sets"] = spawn_sets
    if kits:
        level["starting_equipment"] = kits
    if starting_profiles:
        level["starting_profiles"] = starting_profiles
    if generic:
        level["generic_equipment"] = generic
    if a.foliage:
        with open(a.foliage, encoding="utf-8") as _fh:
            foliage = json.load(_fh)
    else:
        foliage = {}
    if foliage.get("groups"):
        # The game's grass, tufts and shore stones (scatter_foliage.py), with
        # a steady breeze for the grass (MJOLNIRLevelLoader Foliage.wind).
        level["foliage"] = {**foliage, "wind": {"dir": [0.9, 0.4], "strength": 0.4}}
    lifts = h2_lifts(placement, to_ue, halo2=source == "halo2_mcc")
    if lifts:
        level["lifts"] = lifts
    if source == "halo2_mcc":
        limits = h2_flight_limits(_read_optional_json(os.path.join(a.staging, "manifest.json")), to_ue)
        if limits:
            level["flight_limits"] = limits
    kill_vols = staged_kill_volumes(placement, to_ue)
    if kill_vols:
        level["kill_volumes"] = kill_vols
    if locations:
        level["blam"]["named_locations"] = locations
        print(f"  named locations: {len(locations['volumes'])} volumes, "
              f"{len(locations.get('territories', []))} territories, {len(locations['labels'])} labels")
    runtime_tvs = staged_runtime_trigger_volumes(placement, to_ue)
    if runtime_tvs:
        level["trigger_volumes"] = runtime_tvs
    soft_ceils = staged_soft_ceilings(placement, to_ue)
    if soft_ceils:
        level["soft_ceilings"] = soft_ceils
    clusters = staged_cluster_graph(a.staging, placement, to_ue)
    if clusters:
        level["cluster_graph"] = clusters
    skinned = staged_skinned_anims(a.staging, a.code)
    if skinned:
        level["skinned_anims"] = skinned
    niagara = staged_niagara_fx(placement, to_ue)
    if niagara:
        level["niagara_fx"] = niagara
    zone_sets = staged_zone_sets(a.staging, to_ue, decor=decor)
    if zone_sets:
        level["zone_sets"] = zone_sets
    cinematics = staged_cinematics(a.staging, delta=delta, to_ue=to_ue)
    if cinematics:
        level["cinematics"] = cinematics
    ai_encounters = staged_ai_encounters(a.staging, to_ue, yaw_ue)
    if ai_encounters:
        level["ai_encounters"] = ai_encounters
    moving_sounds = {}
    if a.sounds:
        sound_root = f"/Game/MJOLNIR/Maps/{a.code.upper()}/Sounds" if a.code else f"/Game/MJOLNIR/Levels/{name}/Sounds"
        level["environment"]["sounds"] = ambient_sounds(a.sounds, sound_root, to_ue, a.staging,
                                                       placement.get("entries") or [], moving_sounds)
        machine_sounds(decor, a.sounds, sound_root)
    if gear_actors:
        add_gears(level, decor, gear_actors)
    if a.doors:
        add_doors(level, decor, a.doors, a.sounds, sound_root if a.sounds else None, machine_flares, moving_sounds)
    if a.physics_props:
        add_physics_props(level, decor, a.physics_props, placement, to_ue, yaw_ue, delta)
    if source == "halo2_mcc" and spec and spec.get("h2_stencil_paint"):
        apply_static_stencils(decor, spec["h2_stencil_paint"])
    want_lumen = a.lumen or a.render_mode == "ue5"
    want_flux = a.flux_water or a.render_mode == "ue5"
    stage_ir = load_stage_ir(a.staging) if (want_lumen or want_flux or a.pcg_out or source in ("haloreach_mcc", "halo4_mcc", "halo2a_mcc")) else None
    if source in ("haloreach_mcc", "halo4_mcc", "halo2a_mcc") and stage_ir and not want_lumen:
        env_d = level["environment"]
        post_d = env_d.setdefault("post", {})
        atmo = ((stage_ir or {}).get("lighting") or {}).get("atmosphere_ext") or {}
        if not env_d.get("haze"):
            g4_hz = gen4_haze(stage_ir, to_ue, sun_intensity=float((env_d.get("sun") or {}).get("intensity") or 8.0))
            if g4_hz:
                env_d["haze"] = g4_hz
        bloom_gain = atmo.get("bloom_gain")
        if isinstance(bloom_gain, (int, float)) and float(bloom_gain) > 0.0:
            bg = float(bloom_gain)
            bi = float(atmo.get("bloom_inherent") or 0.0)
            post_d.setdefault("bloom", round(max(0.30, min(1.05, bg * 0.65)), 3))
            post_d.setdefault("bloom_threshold", -1.0 if (bi > 0.02 and bg >= 0.85) else 0.75)
        exp_min, exp_max = atmo.get("exposure_min"), atmo.get("exposure_max")
        if isinstance(exp_min, (int, float)) and isinstance(exp_max, (int, float)):
            if float(exp_min) >= -1.0 and float(exp_max) <= 0.6:
                post_d["exposure_bias"] = -0.2
        lut_png = atmo.get("color_grading_lut")
        if isinstance(lut_png, str) and lut_png and a.code:
            from ce_material_spec import asset_name
            lut_name = asset_name("T_", os.path.splitext(lut_png)[0])
            post_d["color_grading_lut"] = f"/Game/MJOLNIR/Maps/{a.code.upper()}/Textures/{lut_name}.{lut_name}"
        if not isinstance((env_d.get("skylight") or {}).get("cubemap"), dict):
            sky_entry = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
            amb_col = ((sky_entry or {}).get("outdoor_ambient") or {}).get("color")
            if isinstance(amb_col, list) and len(amb_col) >= 3 and max(float(c) for c in amb_col[:3]) > 1e-4:
                pk = max(float(c) for c in amb_col[:3])
                sky_d = env_d.setdefault("skylight", {})
                sky_d.setdefault("intensity", 1.65)
                sky_d["color"] = [round(float(c) / pk, 4) for c in amb_col[:3]]
    if want_lumen:
        offset_cm = (delta[0] * 304.8, -delta[1] * 304.8, delta[2] * 304.8)
        n_lumen = apply_ue5_lumen(level, a.staging, placement, to_ue, stage_ir,
                                  scene=scene, source=source, code=a.code, offset_cm=offset_cm)
        print(f"  ue5 lumen: {n_lumen} point/volume light(s), skylight={'yes' if 'skylight' in level['environment'] else 'no'}")
    use_captured_fog_light(source, level["environment"])
    if a.lumen_cells and os.path.isdir(a.lumen_cells):
        code_upper = a.code.upper() if a.code else "MAP"
        gen_root = f"/Game/MJOLNIR/Maps/{code_upper}/Generated" if a.code else "/Game/MJOLNIR/CETrial"
        cells, cell_item = [], None
        for path in sorted(glob.glob(os.path.join(a.lumen_cells, f"SM_{code_upper}_Lumen_*.json"))):
            with open(path, encoding="utf-8") as _fh:
                spec = json.load(_fh)
            stem = os.path.splitext(os.path.basename(path))[0]
            cells.append({"mesh": f"{gen_root}/{stem}.{stem}", "slots": spec["slots"]})
            cell_item = spec["item"]
        if cells and cell_item:
            level["lumen_cells"] = {"item": cell_item, "cells": cells}
            print(f"  lumen cells: {len(cells)} cell mesh(es) under {gen_root}")
    if a.shadow_shell:
        if a.shadow_shell.startswith("/"):
            shell_mesh = a.shadow_shell
        else:
            code_upper = a.code.upper() if a.code else "MAP"
            gen_root = f"/Game/MJOLNIR/Maps/{code_upper}/Generated" if a.code else "/Game/MJOLNIR/CETrial"
            shell_mesh = f"{gen_root}/SM_{code_upper}_ShadowShell.SM_{code_upper}_ShadowShell"
        level["shadow_shell"] = {"mesh": shell_mesh}
        print(f"  shadow shell: {shell_mesh}")
    if want_flux and apply_flux_water_hints(level, decor, stage_ir):
        print("  ue5 water: applied Fluid Flux / ocean parameters from stage_ir.json")
    if a.pcg_out:
        n_pcg, cand_path, req_path = export_pcg_candidates(a.pcg_out, name, placement, delta, stage_ir)
        print(f"  ue5 pcg: {n_pcg} decorator candidate(s) -> {cand_path} ({req_path})")
    script_spec = getattr(a, "scenario_script", None) or a.h3_script
    staged_device_groups_and_names(placement, level)
    sc_scripts = staged_scenario_scripts(a.staging)
    if sc_scripts:
        level["scenario_scripts"] = sc_scripts
    if script_spec or a.include_trigger_volumes:
        tvs = staged_trigger_volumes(placement, to_ue)
        if tvs:
            level["blam"]["trigger_volumes"] = tvs
            print(f"  trigger volumes: {len(tvs)} staged volume(s) -> blam.trigger_volumes")
    if script_spec:
        try:
            wired = wire_scenario_script(level, a.staging, placement, a.out, a.code or name, script_spec)
        except FileNotFoundError as exc:
            sys.exit(str(exc))
        if wired:
            print(f"  scenario script: {wired} -> blam.script")
    with open(a.out, "w") as f:
        json.dump(level, f, indent=2)
        f.write("\n")
    print(
        f"{name}: {len(starts)} starts ({len(spawns)} spawn points, {hidden_spawns} hidden, "
        f"{len(spawn_sets)} spawn and pickup sets), {len(vehicles)} vehicles, {len(weapons)} weapons, "
        f"{len(equipment)} equipment ({hidden_items} pickups in some game types only), "
        f"{len(teleporters)} teleporter ends, {len(flag_stands)} flag stands, "
        f"{len(markers)} markers, {len(decor)} decor ({len(flares)} lens flares), {len(health_spots)} health packs, "
        f"{len(random_spots)} random item spots in {len(random_groups)} group(s)"
    )
    for kit in kits:
        print(f"  starting equipment for {', '.join(kit['families'])}: {' + '.join(kit['weapons']) or 'no weapon'}, "
              f"{kit['frag_grenades']} frag, {kit['plasma_grenades']} plasma"
              f"{' (the scenario profile)' if kit['profile'] else ''}")
    if generic:
        print(f"  generic starting equipment: {' + '.join(generic['weapons'])}, {generic['frag_grenades']} frag, "
              f"{generic['plasma_grenades']} plasma")
    if raised:
        steep = max(raised)
        print(f"  {len(raised)} pickup(s) start higher on sloping ground, by up to {steep[0]:.3f} wu "
              f"({steep[1]} at {', '.join(f'{v:.1f}' for v in steep[2])})")
    for what, n in sorted(plain_variants.items()):
        print(f"  placed  {n:3} x {what}")
    for what, n in sorted(dropped.items()):
        print(f"  dropped {n:3} x {what}")


if __name__ == "__main__":
    main()
