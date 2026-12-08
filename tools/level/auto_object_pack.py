#!/usr/bin/env python3
"""Automated custom object synthesizer for HCE (`vehi`, `weap`, `bipd`, `eqip`, `proj`).

Reads a staged object metadata JSON (produced from Halo 1/2/3/Reach/4 extraction
or custom DCC staging), selects the closest shipped HCE donor profile, maps
markers, seats, physics, wheels, and weapon/projectile links, emits a
`mjolnir jmad retarget` spec + input when skeleton/animation data is present,
and generates ordered `mjolnir new-tag --spec-json` synthesis specs:

    1. physics_model
    2. collision_model
    3. model
    4. model_animation_graph (when animations/skeleton are staged)
    5. primary object tag (vehicle / weapon / biped / equipment / projectile)

Supports `--dry-run` (default: writes all specs and execution plan without
invoking `mjolnir`) and `--execute` (runs `mjolnir jmad retarget` and
`mjolnir new-tag --spec-json` in order).
"""
import argparse
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
DONORS_DIR = os.path.join(HERE, "data", "donors")
DEFAULT_MJOLNIR = os.path.join(
    REPO,
    "target",
    "release",
    "mjolnir.exe" if os.name == "nt" else "mjolnir",
)

CLASS_INFO = {
    "vehi": {
        "group": "vehicle",
        "fourcc": "vehi",
        "model_field": "unit.object.model",
        "radius_field": "unit.object.bounding radius",
        "default_asset_ref": "/Game/Blueprints/CVW/BPC_StaticMesh.BPC_StaticMesh_C",
    },
    "weap": {
        "group": "weapon",
        "fourcc": "weap",
        "model_field": "item.object.model",
        "radius_field": "item.object.bounding radius",
        "default_asset_ref": "/Game/Blueprints/CVW/BPC_StaticMesh.BPC_StaticMesh_C",
    },
    "bipd": {
        "group": "biped",
        "fourcc": "bipd",
        "model_field": "unit.object.model",
        "radius_field": "unit.object.bounding radius",
        "default_asset_ref": None,
    },
    "eqip": {
        "group": "equipment",
        "fourcc": "eqip",
        "model_field": "item.object.model",
        "radius_field": "item.object.bounding radius",
        "default_asset_ref": None,
    },
    "proj": {
        "group": "projectile",
        "fourcc": "proj",
        "model_field": "object.model",
        "radius_field": "object.bounding radius",
        "default_asset_ref": None,
    },
}

CLASS_ALIASES = {
    "vehi": "vehi",
    "vehicle": "vehi",
    "weap": "weap",
    "weapon": "weap",
    "bipd": "bipd",
    "biped": "bipd",
    "eqip": "eqip",
    "equipment": "eqip",
    "proj": "proj",
    "projectile": "proj",
}

BUILTIN_DONORS = {
    "assault_rifle": {
        "class": "weap",
        "tag": "human/assault_rifle/assault_rifle",
        "primary": "assault_rifle-weapon",
        "model": "assault_rifle-model",
        "collision": "assault_rifle-collision_model",
        "physics": "assault_rifle-physics_model",
        "jmad": "assault_rifle-model_animation_graph",
        "markers": ["primary_trigger", "magazine", "eject", "flashlight"],
        "chassis": "ce",
    },
    "pistol": {
        "class": "weap",
        "tag": "human/pistol/pistol",
        "primary": "pistol-weapon",
        "model": "pistol-model",
        "collision": "pistol-collision_model",
        "physics": "pistol-physics_model",
        "jmad": "pistol-model_animation_graph",
        "markers": ["primary_trigger", "magazine", "eject"],
        "chassis": "ce",
    },
    "rocket_launcher": {
        "class": "weap",
        "tag": "human/rocket_launcher/rocket_launcher",
        "primary": "rocket_launcher-weapon",
        "model": "rocket_launcher-model",
        "collision": "rocket_launcher-collision_model",
        "physics": "rocket_launcher-physics_model",
        "jmad": "rocket_launcher-model_animation_graph",
        "markers": ["primary_trigger", "exhaust"],
        "chassis": "ce",
    },
    "plasma_rifle": {
        "class": "weap",
        "tag": "covenant/plasma_rifle/plasma_rifle",
        "primary": "plasma_rifle-weapon",
        "model": "plasma_rifle-model",
        "collision": "plasma_rifle-collision_model",
        "physics": "plasma_rifle-physics_model",
        "jmad": "plasma_rifle-model_animation_graph",
        "markers": ["primary_trigger"],
        "chassis": "ce",
    },
    "marine": {
        "class": "bipd",
        "tag": "characters/marine/marine",
        "primary": "marine-biped",
        "model": "marine-model",
        "collision": "marine-collision_model",
        "physics": "marine-physics_model",
        "jmad": "marine-model_animation_graph",
        "markers": ["head", "body", "left_hand", "right_hand", "left_foot", "right_foot"],
        "chassis": "ce",
    },
    "spartan": {
        "class": "bipd",
        "tag": "characters/cyborg/cyborg",
        "primary": "cyborg-biped",
        "model": "cyborg-model",
        "collision": "cyborg-collision_model",
        "physics": "cyborg-physics_model",
        "jmad": "spartans-model_animation_graph",
        "markers": ["head", "body", "left_hand", "right_hand", "left_foot", "right_foot"],
        "chassis": "ce",
    },
    "elite": {
        "class": "bipd",
        "tag": "characters/elite/elite",
        "primary": "elite-biped",
        "model": "elite-model",
        "collision": "elite-collision_model",
        "physics": "elite-physics_model",
        "jmad": "elite-model_animation_graph",
        "markers": ["head", "body", "left_hand", "right_hand"],
        "chassis": "ce",
    },
    "frag_grenade": {
        "class": "eqip",
        "tag": "weapons/frag_grenade/frag_grenade",
        "primary": "frag_grenade-equipment",
        "model": "frag_grenade-model",
        "collision": "frag_grenade-collision_model",
        "physics": "frag_grenade-physics_model",
        "jmad": "frag_grenade-model_animation_graph",
        "markers": ["root"],
        "chassis": "ce",
    },
    "plasma_grenade": {
        "class": "eqip",
        "tag": "weapons/plasma_grenade/plasma_grenade",
        "primary": "plasma_grenade-equipment",
        "model": "plasma_grenade-model",
        "collision": "plasma_grenade-collision_model",
        "physics": "plasma_grenade-physics_model",
        "jmad": "plasma_grenade-model_animation_graph",
        "markers": ["root"],
        "chassis": "ce",
    },
    "powerup": {
        "class": "eqip",
        "tag": "powerups/active_camouflage/active_camouflage",
        "primary": "active_camouflage-equipment",
        "model": "active_camouflage-model",
        "collision": "active_camouflage-collision_model",
        "physics": "active_camouflage-physics_model",
        "jmad": None,
        "markers": ["root"],
        "chassis": "ce",
    },
    "bullet": {
        "class": "proj",
        "tag": "weapons/assault_rifle/bullet",
        "primary": "bullet-projectile",
        "model": "bullet-model",
        "collision": "bullet-collision_model",
        "physics": "bullet-physics_model",
        "jmad": None,
        "markers": ["tail"],
        "chassis": "stock",
    },
    "rocket": {
        "class": "proj",
        "tag": "weapons/rocket_launcher/rocket",
        "primary": "rocket-projectile",
        "model": "rocket-model",
        "collision": "rocket-collision_model",
        "physics": "rocket-physics_model",
        "jmad": None,
        "markers": ["tail", "exhaust"],
        "chassis": "ce",
    },
    "plasma_bolt": {
        "class": "proj",
        "tag": "weapons/plasma_rifle/bolt",
        "primary": "bolt-projectile",
        "model": "bolt-model",
        "collision": "bolt-collision_model",
        "physics": "bolt-physics_model",
        "jmad": None,
        "markers": ["tail"],
        "chassis": "stock",
    },
}

WHEEL_ALIASES = {
    "lf": ("lf_tire", "fl_tire", "lf_wheel", "fl_wheel", "wheel_front_left", "vh_wheel_front_left"),
    "rf": ("rf_tire", "fr_tire", "rf_wheel", "fr_wheel", "wheel_front_right", "vh_wheel_front_right"),
    "lb": ("lb_tire", "bl_tire", "rl_tire", "lb_wheel", "bl_wheel", "wheel_back_left", "vh_wheel_back_left"),
    "rb": ("rb_tire", "br_tire", "rr_tire", "rb_wheel", "br_wheel", "wheel_back_right", "vh_wheel_back_right"),
}


def normalize_tag_class(raw: str) -> str:
    """Normalize a tag class or group name to one of `vehi`, `weap`, `bipd`, `eqip`, `proj`."""
    if not isinstance(raw, str):
        raise ValueError(f"tag_class must be a string, got {type(raw).__name__}")
    key = raw.strip().lower()
    if key not in CLASS_ALIASES:
        raise ValueError(
            f"unsupported tag_class {raw!r}; expected one of {sorted(CLASS_INFO)}"
        )
    return CLASS_ALIASES[key]


def validate_tag_path(tag_path: str) -> str:
    """Validate and normalize a target Halo tag path, rejecting path traversal and rooted paths."""
    if not isinstance(tag_path, str) or not tag_path.strip():
        raise ValueError("tag_path must be a non-empty string")
    raw = tag_path.strip()
    if raw.startswith("/") or raw.startswith("\\"):
        raise ValueError(f"tag_path must not start with '/' or '\\\\': {tag_path!r}")
    if ".." in raw.replace("\\", "/").split("/"):
        raise ValueError(f"tag_path must not contain '..' traversal segments: {tag_path!r}")
    if ".." in raw:
        raise ValueError(f"tag_path must not contain '..': {tag_path!r}")
    segments = [s.strip() for s in raw.replace("\\", "/").split("/") if s.strip()]
    if not segments:
        raise ValueError(f"tag_path has no valid segments: {tag_path!r}")
    for seg in segments:
        if seg in (".", ".."):
            raise ValueError(f"invalid tag_path segment {seg!r} in {tag_path!r}")
        if any(ord(c) < 0x20 or ord(c) > 0x7E or c in (".", ":", '"') for c in seg):
            raise ValueError(f"invalid character in tag_path segment {seg!r}")
    return "/".join(segments)


def _load_donor_file(name: str, donors_dir: str) -> dict | None:
    path = os.path.join(donors_dir, f"{name}.json")
    if os.path.isfile(path):
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        data.setdefault("name", name)
        return data
    return None


def _node_names(meta: dict) -> list[str]:
    nodes = meta.get("skeleton") if meta.get("skeleton") is not None else meta.get("nodes", [])
    out = []
    for n in nodes:
        if isinstance(n, str):
            out.append(n)
        elif isinstance(n, dict) and "name" in n:
            out.append(str(n["name"]))
    return out


def _marker_names(meta: dict) -> list[str]:
    markers = meta.get("markers") or []
    out = []
    if isinstance(markers, dict):
        return [str(k) for k in markers.keys()]
    for m in markers:
        if isinstance(m, str):
            out.append(m)
        elif isinstance(m, dict) and "name" in m:
            out.append(str(m["name"]))
    return out


def _has_wheels(meta: dict) -> bool:
    names = {n.lower().removeprefix("frame ") for n in _node_names(meta) + _marker_names(meta)}
    for aliases in WHEEL_ALIASES.values():
        if any(a in names for a in aliases):
            return True
    physics = meta.get("physics") or {}
    return bool(physics.get("wheels"))


def select_donor(meta: dict, donors_dir: str = DONORS_DIR) -> dict:
    """Select the closest shipped HCE donor profile for the staged object metadata."""
    cls = normalize_tag_class(meta.get("tag_class", ""))
    explicit = meta.get("donor")
    if explicit:
        loaded = _load_donor_file(str(explicit), donors_dir)
        if loaded is not None:
            loaded.setdefault("class", cls)
            return loaded
        if str(explicit) in BUILTIN_DONORS:
            d = dict(BUILTIN_DONORS[str(explicit)])
            d.setdefault("name", str(explicit))
            return d
        raise ValueError(f"unknown donor profile {explicit!r}")

    physics = meta.get("physics") or {}
    phys_kind = str(physics.get("kind") or physics.get("type") or "").strip().lower()
    hint = f"{meta.get('tag_path', '')} {meta.get('name', '')} {phys_kind}".lower()

    if cls == "vehi":
        is_flying = (
            bool(meta.get("flying"))
            or phys_kind in ("flying", "air", "fighter", "alien_fighter", "banshee", "hornet", "pelican")
            or ("banshee" in hint and not _has_wheels(meta))
        )
        if not is_flying and (_has_wheels(meta) or phys_kind in ("jeep", "wheeled", "ground", "human_jeep", "")):
            donor_name = "warthog"
        else:
            donor_name = "banshee"
        loaded = _load_donor_file(donor_name, donors_dir)
        if loaded is not None:
            loaded.setdefault("class", "vehi")
            return loaded
        return {
            "name": donor_name,
            "class": "vehi",
            "tag": "human/warthog/warthog" if donor_name == "warthog" else "covenant/banshee/banshee",
            "vehicle": "warthog/warthog-vehicle" if donor_name == "warthog" else "covenant/banshee/banshee-vehicle",
            "wheels": {"markers": {}} if donor_name == "warthog" else None,
            "chassis": "ce" if donor_name == "warthog" else "stock",
            "physics": "jeep" if donor_name == "warthog" else "alien_fighter",
        }

    if cls == "weap":
        if any(k in hint for k in ("rocket", "launcher", "spnkr", "fuel_rod")):
            key = "rocket_launcher"
        elif any(k in hint for k in ("plasma", "needler", "covenant")):
            key = "plasma_rifle"
        elif any(k in hint for k in ("pistol", "magnum")):
            key = "pistol"
        else:
            key = "assault_rifle"
        return {"name": key, **BUILTIN_DONORS[key]}

    if cls == "bipd":
        if any(k in hint for k in ("spartan", "cyborg", "chief", "mc")):
            key = "spartan"
        elif any(k in hint for k in ("elite", "sangheili")):
            key = "elite"
        else:
            key = "marine"
        return {"name": key, **BUILTIN_DONORS[key]}

    if cls == "eqip":
        if "plasma" in hint:
            key = "plasma_grenade"
        elif any(k in hint for k in ("camo", "overshield", "powerup", "health")):
            key = "powerup"
        else:
            key = "frag_grenade"
        return {"name": key, **BUILTIN_DONORS[key]}

    if cls == "proj":
        if any(k in hint for k in ("rocket", "missile", "mortar")):
            key = "rocket"
        elif any(k in hint for k in ("plasma", "bolt", "needle")):
            key = "plasma_bolt"
        else:
            key = "bullet"
        return {"name": key, **BUILTIN_DONORS[key]}

    raise ValueError(f"cannot select donor for tag_class {cls!r}")


def _donor_base(donor: dict) -> dict:
    """Resolve donor tag substrings for each group."""
    if "tag" in donor and "primary" not in donor:
        tag = donor["tag"]
        leaf = tag.rsplit("/", 1)[-1]
        return {
            "primary": donor.get("vehicle", f"{leaf}-vehicle"),
            "model": f"{tag}-model",
            "collision": f"{tag}-collision_model",
            "physics": f"{tag}-physics_model",
            "jmad": f"{tag}-model_animation_graph",
        }
    return {
        "primary": donor["primary"],
        "model": donor["model"],
        "collision": donor["collision"],
        "physics": donor["physics"],
        "jmad": donor.get("jmad"),
    }


def map_wheels(meta: dict, donor: dict) -> dict[str, dict]:
    """Map staged wheel nodes/markers to donor wheel markers (`lf`, `rf`, `lb`, `rb`)."""
    wheels_cfg = donor.get("wheels")
    if not wheels_cfg:
        return {}
    donor_markers = wheels_cfg.get("markers") or {
        "lf": "vh_wheel_front_left",
        "rf": "vh_wheel_front_right",
        "lb": "vh_wheel_back_left",
        "rb": "vh_wheel_back_right",
    }
    staged_pos: dict[str, list[float]] = {}
    for item in (meta.get("nodes") or []) + (meta.get("skeleton") or []) + (meta.get("markers") or []):
        if isinstance(item, dict) and "name" in item:
            t = item.get("translation") or item.get("position")
            if isinstance(t, (list, tuple)) and len(t) == 3:
                key = str(item["name"]).strip().lower().removeprefix("frame ")
                staged_pos[key] = [float(c) for c in t]
    physics_wheels = (meta.get("physics") or {}).get("wheels") or {}
    mapped: dict[str, dict] = {}
    for side, marker in donor_markers.items():
        pos = physics_wheels.get(side)
        if pos is None:
            for alias in WHEEL_ALIASES.get(side, ()):
                if alias in staged_pos:
                    pos = staged_pos[alias]
                    break
        if pos is not None:
            mapped[side] = {
                "donor_marker": marker,
                "translation": [float(c) for c in pos[:3]],
            }
    return mapped


def map_markers(meta: dict, donor: dict) -> list[dict]:
    """Map staged markers onto canonical donor marker records."""
    raw = meta.get("markers") or []
    out: list[dict] = []
    if isinstance(raw, dict):
        items = [{"name": k, "translation": v} for k, v in raw.items()]
    else:
        items = [m for m in raw if isinstance(m, dict) and "name" in m]

    wheel_map = map_wheels(meta, donor)
    wheel_by_alias: dict[str, str] = {}
    for side, info in wheel_map.items():
        for alias in WHEEL_ALIASES.get(side, ()):
            wheel_by_alias[alias] = info["donor_marker"]

    for idx, m in enumerate(items):
        src_name = str(m["name"]).strip()
        norm = src_name.lower().removeprefix("frame ")
        target_name = wheel_by_alias.get(norm, src_name)
        t = m.get("translation") or m.get("position") or [0.0, 0.0, 0.0]
        r = m.get("rotation") or [0.0, 0.0, 0.0, 1.0]
        out.append({
            "index": idx,
            "source_name": src_name,
            "target_name": target_name,
            "node": m.get("node"),
            "translation": [float(c) for c in t[:3]],
            "rotation": [float(c) for c in r[:4]],
        })
    return out


def map_seats(meta: dict, donor: dict) -> tuple[list[dict], list[str]]:
    """Map staged seat definitions into donor seat records and `new-tag` `--set` strings."""
    cls = normalize_tag_class(meta.get("tag_class", ""))
    if cls not in ("vehi", "bipd"):
        return [], []
    seats = meta.get("seats") or []
    donor_seats = donor.get("seats") or []
    mapped: list[dict] = []
    sets: list[str] = []
    for i, seat in enumerate(seats):
        if not isinstance(seat, dict):
            continue
        donor_marker = donor_seats[i]["marker"] if i < len(donor_seats) else None
        label = seat.get("label") or seat.get("animation_mode")
        marker = seat.get("marker") or donor_marker
        enter_marker = seat.get("enter_marker")
        flags = seat.get("flags")
        if label:
            sets.append(f"unit.seats[{i}].label={label}")
        if marker:
            sets.append(f"unit.seats[{i}].marker name={marker}")
        if enter_marker:
            sets.append(f"unit.seats[{i}].entry marker name={enter_marker}")
        if flags is not None:
            sets.append(f"unit.seats[{i}].flags={flags}")
        mapped.append({
            "index": i,
            "label": label,
            "marker": marker,
            "enter_marker": enter_marker,
        })
    return mapped, sets


def map_physics(meta: dict, donor: dict) -> dict[str, list[str]]:
    """Map staged physics properties into `physics_model`, `collision_model`, and primary tag sets."""
    cls = normalize_tag_class(meta.get("tag_class", ""))
    phys = meta.get("physics") or {}
    phmo_sets: list[str] = []
    coll_sets: list[str] = []
    primary_sets: list[str] = []

    if phys.get("mass") is not None:
        phmo_sets.append(f"mass={float(phys['mass']):g}")
    if isinstance(phys.get("center_of_mass"), (list, tuple)) and len(phys["center_of_mass"]) == 3:
        com = [float(c) for c in phys["center_of_mass"]]
        phmo_sets.append(f"center of mass=({com[0]:.6f}, {com[1]:.6f}, {com[2]:.6f})")
    if phys.get("bounding_radius") is not None:
        primary_sets.append(f"{CLASS_INFO[cls]['radius_field']}={float(phys['bounding_radius']):g}")

    if cls == "vehi":
        if phys.get("max_speed") is not None:
            if donor.get("physics") == "alien_fighter":
                primary_sets.append(
                    f"physics types.type-alien_fighter[0].maximum forward speed={float(phys['max_speed']):g}"
                )
            else:
                primary_sets.append(
                    f"havok vehicle physics.maximum forward speed={float(phys['max_speed']):g}"
                )
        if phys.get("acceleration") is not None and donor.get("physics") == "alien_fighter":
            primary_sets.append(
                f"physics types.type-alien_fighter[0].maximum forward acceleration={float(phys['acceleration']):g}"
            )
    elif cls == "bipd":
        if phys.get("jump_velocity") is not None:
            primary_sets.append(f"jump velocity={float(phys['jump_velocity']):g}")
        if phys.get("standing_camera_height") is not None:
            primary_sets.append(f"standing camera height={float(phys['standing_camera_height']):g}")
    elif cls == "proj":
        if phys.get("initial_velocity") is not None:
            primary_sets.append(f"initial velocity={float(phys['initial_velocity']):g}")
        if phys.get("final_velocity") is not None:
            primary_sets.append(f"final velocity={float(phys['final_velocity']):g}")
        if phys.get("gravity_scale") is not None:
            primary_sets.append(f"gravity scale={float(phys['gravity_scale']):g}")
        if phys.get("lifespan") is not None:
            primary_sets.append(f"maximum lifespan={float(phys['lifespan']):g}")
    elif cls == "eqip":
        if phys.get("duration") is not None:
            primary_sets.append(f"duration={float(phys['duration']):g}")

    if phys.get("pathfinding_sphere_radius") is not None:
        coll_sets.append(f"pathfinding spheres[0].radius={float(phys['pathfinding_sphere_radius']):g}")

    return {"phmo": phmo_sets, "coll": coll_sets, "primary": primary_sets}


def map_weapons_and_projectiles(meta: dict) -> list[str]:
    """Map weapon and projectile references onto primary object tag `--set` lines."""
    cls = normalize_tag_class(meta.get("tag_class", ""))
    sets: list[str] = []
    weapons = meta.get("weapons") or []
    projectiles = meta.get("projectiles") or []

    for i, w in enumerate(weapons):
        path = w.get("tag_path") if isinstance(w, dict) else w
        if path:
            norm = validate_tag_path(str(path)).replace("/", "\\")
            if cls in ("vehi", "bipd"):
                sets.append(f"weapons[{i}].weapon=weap:{norm}")

    for i, p in enumerate(projectiles):
        path = p.get("tag_path") if isinstance(p, dict) else p
        if path:
            norm = validate_tag_path(str(path)).replace("/", "\\")
            if cls == "weap":
                sets.append(f"barrels[{i}].projectile=proj:{norm}")
            elif cls == "proj":
                sets.append(f"detonation.effect=effe:{norm}")

    if cls == "weap":
        if meta.get("magazine_rounds") is not None:
            sets.append(f"magazines[0].rounds loaded maximum={int(meta['magazine_rounds'])}")
        if meta.get("fire_rate") is not None:
            sets.append(f"barrels[0].rounds per second=({float(meta['fire_rate']):g}, {float(meta['fire_rate']):g})")
    return sets


def build_jmad_retarget_bundle(meta: dict) -> tuple[dict | None, dict | None]:
    """Build `(StagedAnimationInput, RetargetOptions)` JSON payloads if skeleton/animations exist."""
    raw_skel = meta.get("skeleton") if meta.get("skeleton") is not None else meta.get("nodes") or []
    raw_anims = meta.get("animations") or []
    if not raw_skel and not raw_anims:
        return None, None

    skeleton = []
    for n in raw_skel:
        if isinstance(n, str):
            skeleton.append({"name": n, "parent": None})
        elif isinstance(n, dict) and "name" in n:
            entry: dict = {
                "name": str(n["name"]),
                "parent": n.get("parent"),
            }
            if n.get("translation") is not None:
                entry["translation"] = [float(c) for c in n["translation"][:3]]
            if n.get("rotation") is not None:
                entry["rotation"] = [float(c) for c in n["rotation"][:4]]
            if n.get("scale") is not None:
                entry["scale"] = float(n["scale"])
            skeleton.append(entry)

    clips = []
    for c in raw_anims:
        if not isinstance(c, dict) or "name" not in c:
            continue
        clips.append({
            "name": str(c["name"]),
            "frames": int(c.get("frames", 1)),
            "nodes": c.get("nodes") or {},
            "frame_events": c.get("frame_events") or [],
        })

    staged_input = {
        "source_game": meta.get("source_game"),
        "skeleton": skeleton,
        "clips": clips,
    }
    opts = {
        "rename_map": meta.get("rename_map") or {},
        "clip_map": meta.get("clip_map") or {},
        "reencode_all": bool(meta.get("reencode_all", False)),
        "keep_unmatched_donor_nodes": bool(meta.get("keep_unmatched_donor_nodes", True)),
        "add_missing_source_nodes": bool(meta.get("add_missing_source_nodes", False)),
    }
    return staged_input, opts


def synthesize_object_plan(
    meta: dict,
    out_dir: str,
    donors_dir: str = DONORS_DIR,
    donor_jmad: str | None = None,
    mjolnir: str = DEFAULT_MJOLNIR,
) -> dict:
    """Build ordered `jmad retarget` and `new-tag --spec-json` synthesis specs for an object."""
    cls = normalize_tag_class(meta.get("tag_class", ""))
    tag_path = validate_tag_path(meta.get("tag_path", ""))
    leaf = tag_path.rsplit("/", 1)[-1]
    code = re.sub(r"[^A-Za-z0-9]", "", str(meta.get("code") or "CUST").upper()) or "CUST"

    donor = select_donor(meta, donors_dir=donors_dir)
    base = _donor_base(donor)
    info = CLASS_INFO[cls]
    blam_path = tag_path.replace("/", "\\")

    wheels = map_wheels(meta, donor)
    markers = map_markers(meta, donor)
    seats, seat_sets = map_seats(meta, donor)
    phys_sets = map_physics(meta, donor)
    wpn_sets = map_weapons_and_projectiles(meta)
    staged_input, retarget_opts = build_jmad_retarget_bundle(meta)

    specs_dir = os.path.join(out_dir, "specs")
    jmad_dir = os.path.join(out_dir, "jmad")

    retarget_step = None
    retargeted_jmad_payload = None
    if staged_input is not None and base.get("jmad"):
        retarget_input_path = os.path.join(jmad_dir, "retarget_input.json")
        retarget_map_path = os.path.join(jmad_dir, "retarget_map.json")
        retarget_report_path = os.path.join(jmad_dir, "retarget_report.json")
        retargeted_jmad_payload = os.path.join(jmad_dir, f"{leaf}.model_animation_graph")
        cmd = [
            mjolnir,
            "jmad",
            "retarget",
            donor_jmad or "<donor.model_animation_graph>",
            "--input",
            retarget_input_path,
            "--out",
            retargeted_jmad_payload,
            "--map-json",
            retarget_map_path,
            "--report",
            retarget_report_path,
        ]
        if retarget_opts and retarget_opts.get("add_missing_source_nodes"):
            cmd.append("--add-nodes")
        if retarget_opts and retarget_opts.get("reencode_all"):
            cmd.append("--reencode")
        retarget_step = {
            "input_path": retarget_input_path,
            "map_path": retarget_map_path,
            "report_path": retarget_report_path,
            "out_path": retargeted_jmad_payload,
            "input_json": staged_input,
            "map_json": retarget_opts,
            "donor_jmad": donor_jmad,
            "command": cmd,
        }

    # Ordered new-tag synthesis specs:
    # 1. physics_model -> 2. collision_model -> 3. model -> 4. model_animation_graph -> 5. primary
    new_tag_steps: list[dict] = []

    phmo_spec = {
        "group": "physics_model",
        "from": base["physics"],
        "to": tag_path,
        "sets": phys_sets["phmo"],
        "grafts": [],
        "keeps": [],
        "resizes": [],
        "asset_reference": None,
        "payload": meta.get("physics_payload"),
        "name": f"pakchunk996-MJOLNIR{code}-{leaf}_phmo",
    }
    new_tag_steps.append({
        "order": 1,
        "group": "physics_model",
        "spec_path": os.path.join(specs_dir, "01_physics_model.json"),
        "spec": phmo_spec,
    })

    coll_spec = {
        "group": "collision_model",
        "from": base["collision"],
        "to": tag_path,
        "sets": phys_sets["coll"],
        "grafts": [],
        "keeps": [],
        "resizes": [],
        "asset_reference": None,
        "payload": meta.get("collision_payload"),
        "name": f"pakchunk996-MJOLNIR{code}-{leaf}_coll",
    }
    new_tag_steps.append({
        "order": 2,
        "group": "collision_model",
        "spec_path": os.path.join(specs_dir, "02_collision_model.json"),
        "spec": coll_spec,
    })

    model_sets = [
        f"collision model=coll:{blam_path}",
        f"physics_model=phmo:{blam_path}",
    ]
    if retarget_step is not None:
        model_sets.append(f"animation=jmad:{blam_path}")
    model_spec = {
        "group": "model",
        "from": base["model"],
        "to": tag_path,
        "sets": model_sets,
        "grafts": [],
        "keeps": [],
        "resizes": [],
        "asset_reference": None,
        "payload": meta.get("model_payload"),
        "name": f"pakchunk996-MJOLNIR{code}-{leaf}_hlmt",
    }
    new_tag_steps.append({
        "order": 3,
        "group": "model",
        "spec_path": os.path.join(specs_dir, "03_model.json"),
        "spec": model_spec,
    })

    if retarget_step is not None and base.get("jmad"):
        jmad_spec = {
            "group": "model_animation_graph",
            "from": base["jmad"],
            "to": tag_path,
            "sets": [],
            "grafts": [],
            "keeps": [],
            "resizes": [],
            "asset_reference": None,
            "payload": retargeted_jmad_payload,
            "name": f"pakchunk996-MJOLNIR{code}-{leaf}_jmad",
        }
        new_tag_steps.append({
            "order": 4,
            "group": "model_animation_graph",
            "spec_path": os.path.join(specs_dir, "04_model_animation_graph.json"),
            "spec": jmad_spec,
        })

    primary_sets = [f"{info['model_field']}=hlmt:{blam_path}"]
    primary_sets.extend(phys_sets["primary"])
    primary_sets.extend(seat_sets)
    primary_sets.extend(wpn_sets)
    primary_sets.extend(str(s) for s in (meta.get("extra_sets") or []))

    asset_ref = meta.get("asset_reference")
    if asset_ref is None and meta.get("actor"):
        asset_ref = str(meta["actor"])
    if asset_ref is None:
        asset_ref = info["default_asset_ref"]

    primary_spec = {
        "group": info["group"],
        "from": base["primary"],
        "to": tag_path,
        "sets": primary_sets,
        "grafts": list(meta.get("grafts") or []),
        "keeps": list(meta.get("keeps") or []),
        "resizes": list(meta.get("resizes") or []),
        "asset_reference": asset_ref,
        "payload": meta.get("primary_payload"),
        "name": f"pakchunk996-MJOLNIR{code}-{leaf}_{cls}",
    }
    new_tag_steps.append({
        "order": 5,
        "group": info["group"],
        "spec_path": os.path.join(specs_dir, f"05_{info['group']}.json"),
        "spec": primary_spec,
    })

    for step in new_tag_steps:
        step["command"] = [
            mjolnir,
            "new-tag",
            "--spec-json",
            step["spec_path"],
            "--out-dir",
            out_dir,
        ]

    return {
        "tag_class": cls,
        "group": info["group"],
        "tag_path": tag_path,
        "donor": donor,
        "wheels": wheels,
        "markers": markers,
        "seats": seats,
        "retarget": retarget_step,
        "new_tag_steps": new_tag_steps,
    }


def write_plan_artifacts(plan: dict, out_dir: str) -> list[str]:
    """Write retarget JSONs, ordered `new-tag` spec JSONs, and `synthesis_plan.json`."""
    os.makedirs(out_dir, exist_ok=True)
    written: list[str] = []

    retarget = plan.get("retarget")
    if retarget is not None:
        os.makedirs(os.path.dirname(retarget["input_path"]), exist_ok=True)
        with open(retarget["input_path"], "w", encoding="utf-8", newline="\n") as f:
            json.dump(retarget["input_json"], f, indent=2)
            f.write("\n")
        written.append(retarget["input_path"])
        with open(retarget["map_path"], "w", encoding="utf-8", newline="\n") as f:
            json.dump(retarget["map_json"], f, indent=2)
            f.write("\n")
        written.append(retarget["map_path"])

    for step in plan["new_tag_steps"]:
        os.makedirs(os.path.dirname(step["spec_path"]), exist_ok=True)
        with open(step["spec_path"], "w", encoding="utf-8", newline="\n") as f:
            json.dump(step["spec"], f, indent=2)
            f.write("\n")
        written.append(step["spec_path"])

    plan_path = os.path.join(out_dir, "synthesis_plan.json")
    with open(plan_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(plan, f, indent=2)
        f.write("\n")
    written.append(plan_path)
    return written


def execute_plan(plan: dict, paks: str | None = None, install_test: bool = False) -> None:
    """Execute `mjolnir jmad retarget` (if needed) and ordered `mjolnir new-tag` commands."""
    env = dict(os.environ, MSYS_NO_PATHCONV="1")
    if paks:
        env["HCE_PAKS"] = paks

    retarget = plan.get("retarget")
    if retarget is not None:
        if not retarget.get("donor_jmad"):
            raise ValueError("--donor-jmad is required when executing a plan with animations/skeleton")
        res = subprocess.run(retarget["command"], env=env, text=True, capture_output=True)
        if res.returncode != 0:
            raise RuntimeError(f"jmad retarget failed:\n{res.stdout}\n{res.stderr}")

    for step in plan["new_tag_steps"]:
        cmd = list(step["command"])
        if paks:
            cmd.extend(["--paks", paks])
        if install_test:
            cmd.append("--install-test")
        res = subprocess.run(cmd, env=env, text=True, capture_output=True)
        if res.returncode != 0:
            raise RuntimeError(f"new-tag ({step['group']}) failed:\n{res.stdout}\n{res.stderr}")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("metadata", help="Staged object metadata JSON")
    ap.add_argument("--out-dir", required=True, help="Output directory for specs and containers")
    ap.add_argument("--donor-jmad", help="Path to extracted donor .model_animation_graph for retargeting")
    ap.add_argument("--paks", help="Game Meteorite/Content/Paks directory (or HCE_PAKS env)")
    ap.add_argument("--mjolnir", default=DEFAULT_MJOLNIR, help="Path to mjolnir executable")
    ap.add_argument("--install-test", action="store_true", help="Pass --install-test to mjolnir new-tag")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--dry-run", action="store_true", help="Write spec artifacts without invoking mjolnir (default)")
    mode.add_argument("--execute", action="store_true", help="Execute jmad retarget and ordered new-tag synthesis")
    args = ap.parse_args(argv)

    with open(args.metadata, "r", encoding="utf-8") as f:
        meta = json.load(f)

    plan = synthesize_object_plan(
        meta,
        out_dir=os.path.abspath(args.out_dir),
        donor_jmad=args.donor_jmad,
        mjolnir=args.mjolnir,
    )
    written = write_plan_artifacts(plan, os.path.abspath(args.out_dir))
    print(f"synthesized {plan['tag_class']} ({plan['group']}) -> {plan['tag_path']} using donor {plan['donor']['name']}")
    print(f"wrote {len(written)} artifact(s) in {args.out_dir}")

    if args.execute:
        execute_plan(plan, paks=args.paks or os.environ.get("HCE_PAKS"), install_test=args.install_test)
        print("execution complete")
    else:
        print("dry-run complete (pass --execute to invoke mjolnir)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
