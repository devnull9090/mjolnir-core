"""Check a Halo 2 pack's Assault markers and HUD against the MCC conversion.

The label alone is ambiguous. Starts and the return plane also use
ctf_spawn_none. Only spawn orders 110 through 115 belong to Assault.
"""
import json
import math
from pathlib import Path
import re

import ce_objectives


def order(item):
    return int(item["set"]["multiplayer data.spawn order"])


def is_point(item):
    fields = item.get("set") or {}
    return (fields.get(ce_objectives.LABEL) == "ctf_spawn_none"
            and "multiplayer data.spawn order" in fields and 110 <= order(item) <= 115)


def kinds(level):
    """The shared CTF label cannot tell a missing Assault site from a start."""
    for item in (level.get("blam") or {}).get("objects") or []:
        if is_point(item):
            yield ("assault", order(item)), f"Assault marker {order(item)}"
    ctf = level.get("ctf") or {}
    for key in ("assault_stands", "assault_red", "assault_blue"):
        if ctf.get(key):
            yield ("ctf", key), f"HUD data in `ctf.{key}`"


def expected(root, level):
    root = Path(root)
    stage = root / "staging"
    manifest = json.loads((stage / "manifest.json").read_bytes())
    name = manifest["map_name"]
    if not (re.fullmatch(r"[A-Za-z0-9_]+", name) and name == level["name"]
            and manifest["source"] == "halo2_mcc" and manifest["game"] == level["game"] == "halo2"
            and manifest["map_type"] == "Multiplayer"):
        raise ValueError("expected the matching multiplayer Halo 2 MCC conversion")
    flags = json.loads((stage / "placement.json").read_bytes())["netgame_flags"]
    if len(flags) != manifest["placements"]["netgame_flags"]:
        raise ValueError("incomplete Halo 2 objective staging")
    for flag in flags:
        if flag["type"] not in ("CtfFlag", "AssaultBombSpawn", "AssaultBombReturn"):
            continue
        if (any(type(flag.get(k)) is not int for k in ("team", "identifier", "variant_mask"))
                or len(flag["pos"]) != 3
                or not all(math.isfinite(v) for v in (*flag["pos"], flag["facing"]))):
            raise ValueError("incomplete Halo 2 objective staging")
    delta = json.loads((root / f"{name}.sbsp.transform.json").read_bytes())["delta"]
    if len(delta) != 3 or not all(math.isfinite(v) for v in delta):
        raise ValueError("expected three finite offsets")

    def to_ue(pos):
        cm = ce_objectives.CM_PER_WORLD_UNIT
        return [round((pos[i] + delta[i]) * scale, 1) for i, scale in enumerate((cm, -cm, cm))]

    def yaw(facing):
        return round(-math.degrees(facing), 1)

    # Remasters can have a different origin. Prove the transform against
    # both shipped stands before accepting any translated Assault points.
    stands = [{"team": ("red", "blue")[f["team"]], "pos": to_ue(f["pos"]), "yaw": yaw(f["facing"])}
              for f in flags if f["type"] == "CtfFlag" and f["team"] in (0, 1)]
    if sorted(s["team"] for s in stands) != ["blue", "red"] or stands != level["ctf"]["stands"]:
        raise ValueError("staged CTF stands do not match the pack")
    markers, info, _ = ce_objectives.h2_assault_points(flags, to_ue, yaw, "0x4")
    if not markers:
        raise ValueError("missing an Assault pickup or plant site")
    return markers, info


def check(level, markers, info):
    placed = [o for o in level["blam"]["objects"] if is_point(o)]
    if sorted(placed, key=order) != sorted(markers, key=order):
        raise ValueError("missing, duplicate or conflicting Assault scenario markers")
    for key, value in info.items():
        if level["ctf"].get(key) != value:
            raise ValueError(f"missing or conflicting ctf.{key}")
    return len(placed)
