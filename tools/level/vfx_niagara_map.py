"""Map Halo VFX emitter descriptors (`effe`, `prt3`, `beam`, `cntl`, `ltvl`) onto
parameterized Unreal Engine 5 Niagara system presets (`NS_CE_*`).
"""

from __future__ import annotations

import math
from typing import Any

WU_TO_CM = 304.8

NIAGARA_TEMPLATES: dict[str, dict[str, Any]] = {
    "NS_CE_Waterfall": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_Waterfall.NS_CE_Waterfall",
        "color": [0.78, 0.90, 1.0, 0.85],
        "spawn_rate": 48.0,
        "lifetime": 2.4,
        "sprite_scale": 1.4,
        "velocity_scale": 1.25,
        "emissive_boost": 1.1,
    },
    "NS_CE_Steam": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_Steam.NS_CE_Steam",
        "color": [0.85, 0.88, 0.90, 0.55],
        "spawn_rate": 18.0,
        "lifetime": 3.2,
        "sprite_scale": 1.8,
        "velocity_scale": 0.65,
        "emissive_boost": 0.4,
    },
    "NS_CE_Sparks": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_Sparks.NS_CE_Sparks",
        "color": [1.0, 0.72, 0.28, 1.0],
        "spawn_rate": 36.0,
        "lifetime": 0.85,
        "sprite_scale": 0.65,
        "velocity_scale": 1.8,
        "emissive_boost": 4.5,
    },
    "NS_CE_TeleporterBeam": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_TeleporterBeam.NS_CE_TeleporterBeam",
        "color": [0.35, 0.80, 1.0, 0.95],
        "spawn_rate": 32.0,
        "lifetime": 1.5,
        "sprite_scale": 1.25,
        "velocity_scale": 1.5,
        "emissive_boost": 6.0,
    },
    "NS_CE_EnergyRibbon": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_EnergyRibbon.NS_CE_EnergyRibbon",
        "color": [0.45, 0.75, 1.0, 0.9],
        "spawn_rate": 24.0,
        "lifetime": 0.75,
        "sprite_scale": 1.0,
        "velocity_scale": 1.1,
        "emissive_boost": 5.0,
    },
    "NS_CE_LensFlare": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_LensFlare.NS_CE_LensFlare",
        "color": [1.0, 0.95, 0.82, 0.9],
        "spawn_rate": 1.0,
        "lifetime": 1.0,
        "sprite_scale": 1.5,
        "velocity_scale": 0.0,
        "emissive_boost": 3.5,
    },
    "NS_CE_Explosion": {
        "asset": "/Game/MJOLNIR/VFX/NS_CE_Explosion.NS_CE_Explosion",
        "color": [1.0, 0.55, 0.18, 1.0],
        "spawn_rate": 80.0,
        "lifetime": 1.25,
        "sprite_scale": 2.2,
        "velocity_scale": 2.4,
        "emissive_boost": 8.0,
    },
}


def _finite(v: Any, default: float) -> float:
    try:
        f = float(v)
        return f if math.isfinite(f) else default
    except (TypeError, ValueError):
        return default


def _clamp(v: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, v))


def _clean_vec3(raw: Any, default: list[float]) -> list[float]:
    if isinstance(raw, (list, tuple)) and len(raw) == 3:
        return [_finite(raw[i], default[i]) for i in range(3)]
    return list(default)


def _clean_rgba(raw: Any, default: list[float]) -> list[float]:
    if isinstance(raw, (list, tuple)) and len(raw) >= 3:
        r = _clamp(_finite(raw[0], default[0]), 0.0, 100.0)
        g = _clamp(_finite(raw[1], default[1]), 0.0, 100.0)
        b = _clamp(_finite(raw[2], default[2]), 0.0, 100.0)
        a = _clamp(_finite(raw[3], default[3]), 0.0, 1.0) if len(raw) >= 4 else default[3]
        return [r, g, b, a]
    return list(default)


def classify_niagara_template(descriptor: dict[str, Any]) -> str:
    """Resolve the canonical `NS_CE_*` template name for a Halo emitter descriptor."""
    suggested = descriptor.get("suggested_niagara")
    if isinstance(suggested, str) and suggested in NIAGARA_TEMPLATES:
        return suggested

    tag_class = str(descriptor.get("tag_class") or descriptor.get("group") or "").lower()
    source = str(
        descriptor.get("source_name")
        or descriptor.get("tag_path")
        or descriptor.get("name")
        or ""
    ).lower()

    if any(k in source for k in ("waterfall", "cascade", "water_fall", "splash", "mist_water")):
        return "NS_CE_Waterfall"
    if any(k in source for k in ("teleporter", "grav_lift", "tower_beam", "launchpad", "mancannon", "man_cannon", "portal")) or tag_class == "beam":
        return "NS_CE_TeleporterBeam"
    if any(k in source for k in ("lens", "flare", "flashlight", "holo")) or tag_class == "ltvl":
        return "NS_CE_LensFlare"
    if any(k in source for k in ("ribbon", "contrail", "trail", "slipstream", "shield", "barrier")) or tag_class == "cntl":
        return "NS_CE_EnergyRibbon"
    if any(k in source for k in ("explosion", "detonation", "blast", "grenade", "rocket", "fire", "flame")):
        return "NS_CE_Explosion"
    if any(k in source for k in ("spark", "electric", "plasma", "discharge", "crackle", "arc")):
        return "NS_CE_Sparks"
    return "NS_CE_Steam"


def map_vfx_descriptor(descriptor: dict[str, Any], index: int = 0) -> dict[str, Any]:
    """Convert one Halo VFX descriptor / emitter placement into a UE5 Niagara spec."""
    template = classify_niagara_template(descriptor)
    defaults = NIAGARA_TEMPLATES[template]

    source_name = str(
        descriptor.get("source_name")
        or descriptor.get("tag_path")
        or descriptor.get("name")
        or f"vfx_{index}"
    )
    tag_class = str(descriptor.get("tag_class") or descriptor.get("group") or "effe")

    if "position_cm" in descriptor:
        pos_cm = _clean_vec3(descriptor.get("position_cm"), [0.0, 0.0, 0.0])
    elif "world_pos_wu" in descriptor:
        wu = _clean_vec3(descriptor.get("world_pos_wu"), [0.0, 0.0, 0.0])
        pos_cm = [wu[0] * WU_TO_CM, -wu[1] * WU_TO_CM, wu[2] * WU_TO_CM]
    else:
        pos_cm = [0.0, 0.0, 0.0]

    rot_deg = _clean_vec3(descriptor.get("rotation_deg"), [0.0, 0.0, 0.0])
    scale_hint = _clamp(_finite(descriptor.get("scale_hint"), 1.0), 0.05, 100.0)
    raw_scale = descriptor.get("scale")
    if isinstance(raw_scale, (list, tuple)) and len(raw_scale) == 3:
        scale = [_clamp(_finite(raw_scale[i], 1.0), 0.01, 100.0) for i in range(3)]
    else:
        scale = [scale_hint, scale_hint, scale_hint]

    color = _clean_rgba(descriptor.get("color"), defaults["color"])
    spawn_rate = _clamp(_finite(descriptor.get("spawn_rate"), defaults["spawn_rate"]), 0.0, 5000.0)
    lifetime = _clamp(_finite(descriptor.get("lifetime"), defaults["lifetime"]), 0.05, 60.0)
    sprite_scale = _clamp(
        _finite(descriptor.get("sprite_scale"), defaults["sprite_scale"]) * scale_hint,
        0.05,
        100.0,
    )
    velocity_scale = _clamp(
        _finite(descriptor.get("velocity_scale"), defaults["velocity_scale"]),
        0.0,
        100.0,
    )
    emissive_boost = _clamp(
        _finite(descriptor.get("emissive_boost"), defaults["emissive_boost"]),
        0.0,
        100.0,
    )

    bitmaps = descriptor.get("bitmaps") or []
    sprite_texture = str(bitmaps[0]) if isinstance(bitmaps, list) and bitmaps else None

    return {
        "id": str(descriptor.get("id") or f"{template}_{index}"),
        "template": template,
        "system_asset": defaults["asset"],
        "source_name": source_name,
        "tag_class": tag_class,
        "instance_count": max(1, int(_finite(descriptor.get("instance_count"), 1))),
        "position_cm": pos_cm,
        "rotation_deg": rot_deg,
        "scale": scale,
        "sprite_texture": sprite_texture,
        "params": {
            "Color": color,
            "SpawnRate": spawn_rate,
            "Lifetime": lifetime,
            "SpriteScale": sprite_scale,
            "VelocityScale": velocity_scale,
            "EmissiveBoost": emissive_boost,
        },
    }


MAX_EMITTERS_PER_MAP = 48


def _is_unplaced_origin(desc: dict[str, Any], pos_cm: list[float]) -> bool:
    if desc.get("world_placed") is True:
        return False
    if desc.get("world_placed") is False:
        return True
    has_pos = any(k in desc for k in ("position_cm", "world_pos_wu", "pos"))
    if not has_pos:
        return True
    return abs(pos_cm[0]) < 1e-3 and abs(pos_cm[1]) < 1e-3 and abs(pos_cm[2]) < 1e-3


_TEMPLATE_PRIORITY = {
    "NS_CE_TeleporterBeam": 0,
    "NS_CE_EnergyRibbon": 1,
    "NS_CE_Waterfall": 2,
    "NS_CE_Explosion": 3,
    "NS_CE_Sparks": 4,
    "NS_CE_LensFlare": 5,
    "NS_CE_Steam": 6,
}


def build_niagara_manifest(
    descriptors: list[dict[str, Any]],
    *,
    max_emitters: int = MAX_EMITTERS_PER_MAP,
    filter_unplaced: bool = False,
) -> dict[str, Any]:
    """Map Halo VFX descriptors into a deduplicated, prioritized, capped UE5 Niagara spawn manifest."""
    candidates = []
    seen: set[tuple[str, int, int, int]] = set()
    limit = max(1, int(max_emitters))
    for i, desc in enumerate(descriptors):
        # A null says that no system comes near the effect (blam-cache h2
        # effect.rs reads its emitters). The other games always name one, or
        # leave the key out and go by the words above.
        if isinstance(desc, dict) and desc.get("suggested_niagara", "") is None:
            continue
        mapped = map_vfx_descriptor(desc, i)
        if isinstance(desc, dict) and (desc.get("world_placed") is False or (filter_unplaced and _is_unplaced_origin(desc, mapped["position_cm"]))):
            continue
        p = mapped["position_cm"]
        dedup_key = (mapped["template"], int(round(p[0])), int(round(p[1])), int(round(p[2])))
        if dedup_key in seen:
            continue
        seen.add(dedup_key)
        candidates.append((_TEMPLATE_PRIORITY.get(mapped["template"], 9), i, mapped))
    candidates.sort(key=lambda item: (item[0], item[1]))
    emitters = [item[2] for item in candidates[:limit]]
    templates_used = sorted({e["template"] for e in emitters})
    return {
        "schema": "mjolnir-niagara-vfx-v1",
        "emitter_count": len(emitters),
        "templates_used": templates_used,
        "emitters": emitters,
    }
