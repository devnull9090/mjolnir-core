"""Automatic remaster configuration for any converted Halo map.

Bridges Stage 1 (`tools/level/convert_ce_map.sh`, supporting Halo CE, MCC Halo 1,
Halo 2, Halo 3, Halo: Reach, Halo 4, and H2A MP) with Stage 2
(`tools/level/upgrade_ce_map.py`: UE5 Landscape, Nanite tessellated cliffs,
cooked cladding materials, remastered B30/B40/A30 boulders/trees/plants,
rebuilt Havok collision, baked world foliage / UE5 PCG, Forerunner metal PBR,
CE atmospheric haze, volumetric clouds, placed lights, and Lumen cells).

Known stock scenarios inherit their proven visual recipe from
`tools/level/ce_upgrade_maps.json` (biome, ground/cliff shaders, landscape look,
rock set, pebble tints, clouds, haze) while targeting the freshly converted
output directory under an isolated landscape codename and chunk number.

Unlisted maps (Halo 1/2/3/Reach/4 or custom maps) derive their ground shaders,
cliff shaders, biome, rock palette, landscape look, and indoor/outdoor mode
directly from `materials.spec.json` and `scene.gltf`.
"""
from __future__ import annotations

import copy
import hashlib
import json
import os
from pathlib import Path
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_CONFIG = os.path.join(HERE, "ce_upgrade_maps.json")

VOLUMETRIC_CLOUDS = {
    "bottom": 3.0,
    "height": 3.0,
    "material": "/Game/ArtTools/LightingTemplate/MI_VolumetricCloud_01.MI_VolumetricCloud_01",
}

# Curated visual keys safe to inherit from a known scenario recipe in
# `ce_upgrade_maps.json`. Legacy machine-local paths (`conversion`, `scene`,
# `base_level`, `netgame_level`, `mesh_container`, `extra_containers`, `hub`,
# `redrawn`, `h2_map`, etc.) are intentionally excluded so fresh local
# conversions stay self-contained and never collide with hub installs.
CURATED_VISUAL_KEYS = (
    "shaders",
    "ground_also",
    "ground_looks",
    "real_base",
    "landscape_square",
    "cliff_shaders",
    "cliff_uv",
    "cliff_smooth",
    "cliff_look",
    "cliff_scalars",
    "cliff",
    "details",
    "tints",
    "foliage_extra",
    "foliage_ceiling",
    "foliage_scale",
    "foliage_density",
    "foliage_cluster",
    "rocks",
    "biome",
    "tess",
    "weather",
    "haze",
    "haze_look",
    "environment",
    "sea",
    "structure_metal",
    "structure_surfaces",
    "detail_fill",
    "instance_swap",
    "hide_materials",
    "indoor",
    "components",
    "min_z",
    "water",
    "rivers",
    "waterfalls",
    "flux",
    "horizon",
    "light_gain",
    "bake_foliage",
    "lumen_chunks",
    "remove_scenery",
    "tree_variant",
)

GROUND_TOKENS = (
    "ground", "terrain", "beach", "sand", "grass", "snow", "meadow",
    "valley", "dirt", "soil", "mud", "tundra", "underwater",
)
CLIFF_TOKENS = (
    "cliff", "rock_wall", "canyon", "crag", "mesa", "rock_face",
    "cliff_blend", "rock_medium",
)
NON_GROUND_TOKENS = (
    "__sky", "__lmobj", "__decal", "h3decal_", "metal", "panel", "tech",
    "steel", "plate", "concrete", "forerunner", "base_", "wall", "floor",
    "glass", "water", "stream", "river", "waterfall", "fog", "light",
    "billboard", "portal", "teleporter", "shield", "crate", "door",
    "cliff", "rock_wall", "distant", "sky_terrain", "airport_terrain",
    "vista", "planter", "lowres_",
)
SNOW_TOKENS = ("snow", "ice", "glacial", "tundra", "frost", "winter", "avalanche", "sidewinder")
DESERT_TOKENS = ("blood_ground", "coag", "desert", "canyon", "gulch", "sandtrap", "shrine", "mesa", "arid", "red_rock")
COAST_TOKENS = ("beach", "island", "coast", "ocean", "shore", "zanzibar", "deathbeach", "trop")
ALPINE_VALLEY_TOKENS = ("riverworld", "valhalla", "waterfall", "vahalla")
INDOOR_SCENARIOS = {
    "20_sword_slayer", "ca_lockout", "lockout", "ca_tower", "wraparound", "ca_warlock",
    "ca_basin", "ca_deadlycrossing", "ca_dropoff", "ca_highrise", "ca_port", "ca_rattler",
    "ca_spiderweb", "ca_warhouse", "dlc01_engine", "dlc01_factory", "dlc_dejewel",
    "dlc_dejunkyard", "zd_02_grind", "ca_forge_skybox01", "ca_forge_skybox02", "ca_forge_skybox03",
}
GEN4_ALPINE_SCENARIOS = ("riverworld", "z11_valhalla", "ca_canyon", "ca_redoubt", "z05_cliffside", "ca_sanctuary", "ca_ascension")
GEN4_DESERT_SCENARIOS = (
    "ca_gore_valley", "ca_blood_cavern", "ca_coagulation", "ca_blood_crash",
    "ca_creeper", "ca_forge_bonanza", "ca_forge_erosion", "ca_forge_ravine",
)
GEN4_COASTAL_SCENARIOS = ("ca_relic", "ca_zanzibar", "dlc_forge_island")

BASE36 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"


def _to_base36(value: int, width: int) -> str:
    chars = []
    n = max(0, int(value))
    for _ in range(width):
        chars.append(BASE36[n % 36])
        n //= 36
    return "".join(reversed(chars))


def _reserved_landscapes_and_chunks(config_doc: dict) -> tuple[set[str], set[int]]:
    landscapes = set()
    chunks = set(range(966, 1011))
    for key, entry in config_doc.items():
        if key.startswith("_") or not isinstance(entry, dict):
            continue
        if isinstance(entry.get("landscape"), str):
            landscapes.add(entry["landscape"].upper())
        if isinstance(entry.get("chunk"), int):
            chunks.add(entry["chunk"])
    return landscapes, chunks


def allocate_landscape_code(code: str, reserved: set[str]) -> str:
    """Deterministic 3-character uppercase landscape codename (`Lxx`) that never
    collides with `code` or any existing map's landscape world."""
    code_u = code.upper()
    digest = hashlib.sha1(f"mjolnir-landscape:{code_u}".encode("utf-8")).digest()
    seed = int.from_bytes(digest[:4], "big")
    for offset in range(36 * 36):
        cand = "L" + _to_base36((seed + offset) % (36 * 36), 2)
        if cand != code_u and cand not in reserved:
            return cand
    raise RuntimeError(f"exhausted landscape codenames for {code_u}")


def allocate_landscape_chunk(code: str, reserved: set[int], spec_chunk: int | None = None) -> int:
    """Deterministic landscape chunk ID in 60000..89998 — disjoint from hub
    chunks (966..1010), every map's own cook chunk (`10000 + int(code, 36)` in
    `10000..56655`), and well below `HUB_NUMBER_MAX` (4,999,999)."""
    code_u = code.upper()
    avoid = set(reserved)
    if spec_chunk is not None:
        avoid.add(int(spec_chunk))
    avoid.add(10000 + int(code_u, 36))
    base = 60000 + (int(code_u, 36) % 29999)
    for offset in range(29999):
        cand = 60000 + ((base - 60000 + offset) % 29999)
        if cand not in avoid:
            return cand
    raise RuntimeError(f"exhausted landscape chunk IDs for {code_u}")


def _discover_conversion_files(conv_dir: str) -> tuple[str, str, str, dict, dict]:
    """Return `(level_file, sbsp_file, scenario_name, spec, manifest)`."""
    conv = Path(conv_dir)
    if not conv.is_dir():
        raise FileNotFoundError(f"conversion directory does not exist: {conv_dir}")
    spec_path = conv / "materials.spec.json"
    if not spec_path.is_file():
        raise FileNotFoundError(f"missing materials.spec.json in {conv_dir}")
    spec = json.loads(spec_path.read_text(encoding="utf-8"))

    manifest_path = conv / "staging" / "manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8")) if manifest_path.is_file() else {}

    # Prefer `<manifest.map>.level.json` if present, otherwise the first plain
    # `<name>.level.json` (excluding `.moved.` and `.netgame.`).
    levels = sorted(
        p.name for p in conv.glob("*.level.json")
        if ".moved." not in p.name and ".netgame." not in p.name
    )
    if not levels:
        raise FileNotFoundError(f"no <name>.level.json found in {conv_dir}")
    preferred = f"{str(manifest.get('map') or '').strip()}.level.json"
    level_file = preferred if preferred in levels else levels[0]
    stem = level_file[:-len(".level.json")]

    sbsp_file = f"{stem}.sbsp"
    if not (conv / sbsp_file).is_file():
        sbsps = sorted(p.name for p in conv.glob("*.sbsp"))
        if not sbsps:
            raise FileNotFoundError(f"no <name>.sbsp found in {conv_dir}")
        sbsp_file = sbsps[0]

    level_doc = json.loads((conv / level_file).read_text(encoding="utf-8"))
    scenario_name = str(level_doc.get("name") or manifest.get("map") or stem).strip().lower()
    return level_file, sbsp_file, scenario_name, spec, manifest


def _slot_areas(conv_dir: str) -> dict[str, float]:
    """Compute approximate world surface area (m^2) per glTF material name."""
    gltf_path = Path(conv_dir) / "scene.gltf"
    if not gltf_path.is_file():
        return {}
    try:
        import numpy as np
        if HERE not in sys.path:
            sys.path.insert(0, HERE)
        from refine_water_gltf import read_accessor
    except Exception:
        return {}
    doc = json.loads(gltf_path.read_text(encoding="utf-8"))
    buffers = doc.get("buffers") or []
    materials = doc.get("materials") or []
    if not buffers or not buffers[0].get("uri"):
        return {}
    bin_path = gltf_path.parent / buffers[0]["uri"]
    if not bin_path.is_file():
        return {}
    data = bin_path.read_bytes()
    areas: dict[str, float] = {}
    for mesh in doc.get("meshes") or []:
        for prim in mesh.get("primitives") or []:
            mat_idx = prim.get("material")
            attrs = prim.get("attributes") or {}
            if mat_idx is None or not (0 <= mat_idx < len(materials)):
                continue
            if "POSITION" not in attrs or "indices" not in prim:
                continue
            mat_name = str(materials[mat_idx].get("name") or "").lower()
            pos = read_accessor(doc, data, attrs["POSITION"]).astype(np.float64)
            idx = read_accessor(doc, data, prim["indices"]).reshape(-1, 3)
            tris = pos[idx]
            cross = np.cross(tris[:, 1] - tris[:, 0], tris[:, 2] - tris[:, 0])
            area = float(0.5 * np.linalg.norm(cross, axis=1).sum())
            areas[mat_name] = areas.get(mat_name, 0.0) + area
    return areas


def _strip_lm_suffix(pattern: str) -> str:
    name = pattern.rstrip("$").lower()
    idx = name.rfind("__lm")
    return name[:idx] if idx > 0 else name


def _detect_shaders_and_biome(conv_dir: str, spec: dict, manifest: dict) -> dict:
    """Auto-detect ground shaders, cliff shaders, details, and biome from
    `materials.spec.json` and `scene.gltf`."""
    areas = _slot_areas(conv_dir)
    slots = spec.get("slots") or []
    scenario_name = str(manifest.get("map") or "").strip().lower()
    ground_scores: dict[str, float] = {}
    cliff_scores: dict[str, float] = {}
    all_natural_tokens: list[str] = []
    grass_primary_details: set[str] = set()
    has_water_mesh = False
    has_h2_billboard = False

    for slot in slots:
        pat = str(slot.get("pattern") or "").rstrip("$").lower()
        mat = slot.get("material") or {}
        parent = str(mat.get("parent") or "").rsplit("/", 1)[-1]
        tex = mat.get("textures") or {}
        scalars = mat.get("scalars") or {}
        if "M_H2_Billboard" in parent:
            has_h2_billboard = True
        if "M_CE_Water" in parent or "M_CE_H3Water" in parent or "M_CE_Ocean" in parent:
            if "fountain" not in pat:
                has_water_mesh = True
        if not parent.startswith("M_CE_Environment"):
            continue
        if any(tok in pat for tok in ("__sky", "__lmobj", "__decal", "h3decal_")):
            continue

        primary = str(tex.get("Primary") or "").rsplit(".", 1)[-1].lower()
        secondary = str(tex.get("Secondary") or "").rsplit(".", 1)[-1].lower()
        base = str(tex.get("Base") or "").rsplit(".", 1)[-1].lower()
        layer_texs = [
            str(tex.get(f"{kind}{i}") or "").rsplit(".", 1)[-1].lower()
            for i in range(4)
            for kind in ("Layer", "Detail")
            if tex.get(f"{kind}{i}")
        ]
        base_is_blend = base.endswith("_blend") or "_blend_" in base
        stem = _strip_lm_suffix(pat)
        area = areas.get(pat, 1.0)
        blob = " ".join(
            part for part in ([stem, "" if base_is_blend else base, primary, secondary] + layer_texs) if part
        )

        # Cliff detection first: explicit `detail_cliff` detail map, or shader
        # name carrying cliff tokens (ignoring splat blend-mask names like
        # Halo 3's `T_cliff_snow_distant_blend` on ground terrain, and skybox
        # vista cliffs like `ca_lockout_icecliff_vista_opaque`).
        is_sky_or_vista = any(tok in stem for tok in ("distant", "vista", "sky_terrain"))
        is_cliff = (not is_sky_or_vista) and (
            ("detail_cliff" in primary)
            or any(tok in stem for tok in CLIFF_TOKENS)
            or (not base_is_blend and not any(g in stem for g in ("ground", "terrain", "beach", "meadow"))
                and any(tok in base for tok in CLIFF_TOKENS))
        )
        if is_cliff:
            cliff_scores[stem] = cliff_scores.get(stem, 0.0) + area
            all_natural_tokens.append(blob)
            continue

        # Ground detection: blended terrain or natural ground/sand/grass/snow/beach shader
        is_blended = float(scalars.get("Type") or 0.0) > 0.5 or parent.split(".", 1)[0] == "M_CE_EnvironmentTerrain"
        has_ground_detail = any(
            tok in t
            for t in ([primary, secondary] + layer_texs)
            for tok in ("detail_sand", "detail_grass", "detail_ground", "detail_snow", "grass", "sand", "dirt", "snow")
        )
        has_ground_name = any(tok in stem or (not base_is_blend and tok in base) for tok in GROUND_TOKENS)
        # Do not let map-name words like "river" in `riverworld_ground` or
        # "water" in `waterworks_ground` exclude explicit terrain/ground shaders.
        water_only_tokens = {"water", "stream", "river", "waterfall"}
        is_excluded = any(
            tok in stem and not (has_ground_name and tok in water_only_tokens)
            for tok in NON_GROUND_TOKENS
        ) or "lake_deep" in stem
        if not is_excluded and ((is_blended and (has_ground_detail or has_ground_name)) or has_ground_name):
            ground_scores[stem] = ground_scores.get(stem, 0.0) + area
            all_natural_tokens.append(blob)
            if is_blended and primary and any(g in primary for g in ("grass", "weeds", "turf")) and not any(s in primary for s in ("sand", "dirt")):
                grass_primary_details.add(primary.removeprefix("t_"))

    if not ground_scores or scenario_name in INDOOR_SCENARIOS:
        cfg: dict = {"indoor": True, "structure_metal": True}
        if cliff_scores and scenario_name != "20_sword_slayer":
            cfg["cliff_shaders"] = [k for k, _ in sorted(cliff_scores.items(), key=lambda kv: -kv[1])[:6]]
        else:
            # Cliff-less indoor maps (e.g. Longest, Wizard, Midship, The Pit,
            # Sword Base) must disable cliff tessellation so build_cliffs() /
            # owned_map_cook do not abort on `no cliff slots`.
            cfg["tess"] = False
        return cfg

    ranked_ground = [k for k, _ in sorted(ground_scores.items(), key=lambda kv: -kv[1])]
    # Keep the dominant ground shader plus secondary shaders (allow snow/transition
    # patches down to 2% area on alpine valleys; 10% elsewhere).
    top_area = ground_scores[ranked_ground[0]]
    corpus = " ".join(all_natural_tokens).lower()
    valley_corpus = f"{corpus} {scenario_name}".lower()
    is_alpine_valley = any(tok in valley_corpus for tok in ALPINE_VALLEY_TOKENS)
    min_share = 0.02 if is_alpine_valley else 0.10
    shaders = [ranked_ground[0]] + [
        k for k in ranked_ground[1:4] if ground_scores[k] >= top_area * min_share
    ]
    cliff_shaders = [k for k, _ in sorted(cliff_scores.items(), key=lambda kv: -kv[1])[:6]]

    snow_hits = sum(corpus.count(tok) for tok in SNOW_TOKENS)
    grass_hits = sum(corpus.count(tok) for tok in ("grass", "meadow", "turf", "moss"))
    desert_hits = sum(corpus.count(tok) for tok in DESERT_TOKENS)
    coast_hits = sum(corpus.count(tok) for tok in COAST_TOKENS)

    if (is_alpine_valley and coast_hits == 0) or (snow_hits >= 1 and grass_hits >= 1 and coast_hits == 0 and desert_hits == 0):
        look, rocks = "LRV", "beach"
        cfg = {
            "shaders": shaders,
            "look": look,
            "rocks": rocks,
            "bake_foliage": True,
            "haze": "ce",
            "structure_metal": True,
            "sea": False,
            "environment": {
                "skylight": {"lower": [0.24, 0.28, 0.22]},
                "post": {"exposure_bias": -0.5},
                "clouds": dict(VOLUMETRIC_CLOUDS),
            },
        }
    elif snow_hits > max(desert_hits, coast_hits) and snow_hits >= 2:
        biome, look, rocks = "snow", "LSW", "snow"
        cfg = {
            "shaders": shaders,
            "look": look,
            "biome": biome,
            "rocks": rocks,
            "tess": False,
            "bake_foliage": True,
            "haze": "ce",
            "environment": {"skylight": {"lower": [0.55, 0.58, 0.62]}, "post": {"exposure_bias": -0.5}},
        }
    elif desert_hits > coast_hits and desert_hits >= 1:
        biome, look, rocks = "desert", "LBG", "desert"
        cfg = {
            "shaders": shaders,
            "look": look,
            "biome": biome,
            "rocks": rocks,
            "bake_foliage": True,
            "haze": "ce",
            "tints": {
                "pebbles": "0.62,0.42,0.32:Albedo Tint",
                "stones": "0.62,0.42,0.32:Albedo Tint",
            },
            "environment": {
                "skylight": {"lower": [0.32, 0.22, 0.16]},
                "post": {"exposure_bias": -0.5},
                "clouds": dict(VOLUMETRIC_CLOUDS),
            },
        }
    elif coast_hits >= 1 or has_water_mesh:
        biome, look, rocks = "coast", "LTS", "beach"
        cfg = {
            "shaders": shaders,
            "look": look,
            "biome": biome,
            "rocks": rocks,
            "bake_foliage": True,
            "haze": "ce",
            "tints": {
                "pebbles": "0.8,0.7,0.6:Albedo Tint",
                "stones": "0.8,0.7,0.6:Albedo Tint",
            },
            "environment": {
                "skylight": {"lower": [0.3, 0.27, 0.2]},
                "post": {"exposure_bias": -0.5},
            },
        }
    else:
        look, rocks = "LTT", "beach"
        cfg = {
            "shaders": shaders,
            "look": look,
            "rocks": rocks,
            "bake_foliage": True,
            "haze": "ce",
            "environment": {
                "skylight": {"lower": [0.26, 0.28, 0.22]},
                "post": {"exposure_bias": -0.4},
                "clouds": dict(VOLUMETRIC_CLOUDS),
            },
        }

    if cliff_shaders:
        cfg["cliff_shaders"] = cliff_shaders
    else:
        cfg["tess"] = False
    if grass_primary_details:
        cfg["details"] = {d: "grass" for d in sorted(grass_primary_details)}
    if has_h2_billboard:
        cfg["hide_materials"] = ["M_H2_Billboard"]
    if not has_water_mesh:
        cfg["sea"] = False
    return cfg


def _apply_multigame_tuning(scenario_name: str, source_game: str, spec: dict, m: dict) -> None:
    """Apply verified multi-game remaster presets & safeguards across Halo 3,
    Halo Reach, Halo 4 (`halo4/maps/*.map`), and H2A (`groundhog/maps/*.map`)."""
    sc = scenario_name.strip().lower()
    if sc in GEN4_ALPINE_SCENARIOS:
        m["indoor"] = False
        m["look"] = "LRV"
        m["rocks"] = "beach"
        m.pop("biome", None)
        m["sea"] = False
        m["bake_foliage"] = True
        m["haze"] = "ce"
        m["structure_metal"] = True
        if sc == "riverworld":
            # Ensure snow/water transition terrain slots stay included alongside primary ground.
            existing = list(m.get("shaders") or [])
            for extra in ("riverworld_ground", "riverworld_ground_snow", "riverworld_ground_water", "riverworld_ground_cliff"):
                if _spec_has_shader(spec, extra) and extra not in existing and len(existing) < 4:
                    existing.append(extra)
            if existing:
                m["shaders"] = existing
        # Never hide river water or waterfall meshes in auto-remaster mode.
        if m.get("hide_materials"):
            m["hide_materials"] = [
                h for h in m["hide_materials"]
                if not any(tok in str(h).lower() for tok in ("water", "river", "fall"))
            ]
            if not m["hide_materials"]:
                m.pop("hide_materials", None)
    elif sc in GEN4_DESERT_SCENARIOS:
        m["indoor"] = False
        m["biome"] = "desert"
        m["look"] = "LBG"
        m["rocks"] = "desert"
        m["sea"] = False
        m["bake_foliage"] = True
        m["haze"] = "ce"
        m["structure_metal"] = True
    elif sc in GEN4_COASTAL_SCENARIOS:
        m["indoor"] = False
        m.pop("biome", None)
        m["look"] = "ZAN"
        m["rocks"] = "beach"
        m["bake_foliage"] = True
        m["haze"] = "ce"
        m["structure_metal"] = True
    elif sc == "ca_lockout":
        m["indoor"] = True
        m["structure_metal"] = True
        m["biome"] = "snow"
        m["rocks"] = "snow"
        if not m.get("cliff_shaders"):
            m["tess"] = False
        for k in ("shaders", "landscape", "sea", "bake_foliage"):
            m.pop(k, None)
    elif sc in INDOOR_SCENARIOS or (source_game == "haloreach_mcc" and m.get("indoor")):
        m["indoor"] = True
        m["structure_metal"] = True
        if not m.get("cliff_shaders"):
            m["tess"] = False
        if sc == "20_sword_slayer":
            m["tess"] = False
            m.pop("cliff_shaders", None)
        for k in ("shaders", "landscape", "sea", "bake_foliage"):
            m.pop(k, None)


def _match_curated_recipe(scenario_name: str, source_game: str, config_doc: dict) -> tuple[str, dict] | tuple[None, None]:
    """Match a freshly converted scenario name to a curated recipe in
    `ce_upgrade_maps.json` (preferring same-game recipes when two games share a
    map name like `beavercreek` or `coagulation`/`bloodgulch`)."""
    target = scenario_name.strip().lower()
    is_h2 = source_game == "halo2_mcc"
    matches = []
    for key, entry in config_doc.items():
        if key.startswith("_") or not isinstance(entry, dict):
            continue
        lv = str(entry.get("level") or "").lower()
        stem = lv[:-len(".level.json")] if lv.endswith(".level.json") else lv
        if stem == target:
            entry_is_h2 = bool(entry.get("h2_map") or str(entry.get("hub", "")).startswith("h2-"))
            matches.append((0 if entry_is_h2 == is_h2 else 1, key, entry))
    if not matches:
        return None, None
    matches.sort(key=lambda item: item[0])
    _, key, entry = matches[0]
    return key, entry


def _spec_has_shader(spec: dict, token: str) -> bool:
    t = token.lower()
    return any(t in str(s.get("pattern") or "").lower() for s in spec.get("slots") or [])


def _spec_has_texture(spec: dict, token: str) -> bool:
    t = token.lower()
    for s in spec.get("slots") or []:
        tex = (s.get("material") or {}).get("textures") or {}
        if any(t in str(v).lower() for v in tex.values()):
            return True
    return False


def _rewrite_map_asset_paths(obj, src_code: str, dst_code: str):
    """Rewrite inherited `/Game/MJOLNIR/Maps/<src_code>/` asset references to
    `/Game/MJOLNIR/Maps/<dst_code>/` so a fresh map never depends on another
    hub map's container."""
    old = f"/Game/MJOLNIR/Maps/{src_code.upper()}/"
    new = f"/Game/MJOLNIR/Maps/{dst_code.upper()}/"
    if isinstance(obj, str):
        return obj.replace(old, new)
    if isinstance(obj, list):
        return [_rewrite_map_asset_paths(v, src_code, dst_code) for v in obj]
    if isinstance(obj, dict):
        return {k: _rewrite_map_asset_paths(v, src_code, dst_code) for k, v in obj.items()}
    return obj


def _prune_missing_map_textures(obj, dst_code: str, spec: dict):
    """When `spec["textures"]` is populated, drop any inherited map-local
    `/Game/MJOLNIR/Maps/<dst_code>/Textures/...` parameter whose texture was
    not actually produced by this conversion."""
    spec_textures = spec.get("textures") or []
    if not spec_textures:
        return obj
    known_names = set()
    for t in spec_textures:
        if isinstance(t, dict):
            n = str(t.get("name") or t.get("asset") or t.get("object") or "").rsplit("/", 1)[-1].split(".")[0]
            if n:
                known_names.add(n.lower())
        elif isinstance(t, str):
            known_names.add(t.rsplit("/", 1)[-1].split(".")[0].lower())
    for s in spec.get("slots") or []:
        for v in ((s.get("material") or {}).get("textures") or {}).values():
            if isinstance(v, str):
                known_names.add(v.rsplit("/", 1)[-1].split(".")[0].lower())
    prefix = f"/Game/MJOLNIR/Maps/{dst_code.upper()}/Textures/"
    if isinstance(obj, dict):
        out = {}
        for k, v in obj.items():
            if isinstance(v, str) and v.startswith(prefix):
                leaf = v.rsplit("/", 1)[-1].split(".")[0].lower()
                if leaf not in known_names:
                    continue
            out[k] = _prune_missing_map_textures(v, dst_code, spec)
        return out
    if isinstance(obj, list):
        return [_prune_missing_map_textures(v, dst_code, spec) for v in obj]
    return obj


def _spec_has_cliff_detail(spec: dict) -> bool:
    for s in spec.get("slots") or []:
        tex = (s.get("material") or {}).get("textures") or {}
        if "detail_cliff" in str(tex.get("Primary") or "").lower():
            return True
    return False


def derive_remaster_config(
    code: str,
    conversion_dir: str,
    *,
    config_path: str = DEFAULT_CONFIG,
    landscape: str | None = None,
    chunk: int | None = None,
    lumen_chunks: int | None = None,
    map_mesh_chunk: bool = True,
    pcg_foliage: str | None = None,
    pcg_trees: str | None = None,
    biome_override: str | None = None,
) -> dict:
    """Synthesize a complete `upgrade_ce_map.py` map config dict for any
    Stage-1 conversion directory without modifying `ce_upgrade_maps.json`."""
    code_u = code.strip().upper()
    if len(code_u) != 3 or not code_u.isascii() or not code_u.isalnum():
        raise ValueError(f"remaster code must be 3 ASCII alphanumeric characters, got {code!r}")

    level_file, sbsp_file, scenario_name, spec, manifest = _discover_conversion_files(conversion_dir)
    source_game = str(manifest.get("source") or "halo_ce").lower()
    config_doc = json.loads(Path(config_path).read_text(encoding="utf-8")) if os.path.isfile(config_path) else {}
    reserved_land, reserved_chunks = _reserved_landscapes_and_chunks(config_doc)

    curated_key, curated = _match_curated_recipe(scenario_name, source_game, config_doc)
    if curated is not None:
        m = {k: copy.deepcopy(curated[k]) for k in CURATED_VISUAL_KEYS if k in curated}
        if curated_key and curated_key.upper() != code_u:
            for path_key in ("rivers", "horizon", "water", "waterfalls", "flux", "environment", "cliff"):
                if path_key in m:
                    m[path_key] = _rewrite_map_asset_paths(m[path_key], curated_key, code_u)
                    m[path_key] = _prune_missing_map_textures(m[path_key], code_u, spec)
        if isinstance(curated.get("landscape"), str):
            m["look"] = curated["landscape"].upper()
        # Validate curated shaders against this conversion's materials.spec.json
        if m.get("shaders"):
            valid_shaders = [s for s in m["shaders"] if _spec_has_shader(spec, s)]
            if valid_shaders:
                m["shaders"] = valid_shaders
            else:
                detected = _detect_shaders_and_biome(conversion_dir, spec, manifest)
                m.update(detected)
        if m.get("cliff_shaders"):
            valid_cliffs = [s for s in m["cliff_shaders"] if _spec_has_shader(spec, s)]
            if valid_cliffs:
                m["cliff_shaders"] = valid_cliffs
            else:
                m.pop("cliff_shaders", None)
        if m.get("tess") is not False and not m.get("cliff_shaders") and not _spec_has_cliff_detail(spec):
            m["tess"] = False
        if m.get("rivers"):
            toks = (m["rivers"] or {}).get("textures") or []
            if not any(_spec_has_texture(spec, t) for t in toks):
                m.pop("rivers", None)
                m.pop("flux", None)
        if m.get("waterfalls"):
            toks = (m["waterfalls"] or {}).get("hide") or []
            if not any(_spec_has_texture(spec, t) for t in toks):
                m.pop("waterfalls", None)
        m["_preset"] = curated_key
    else:
        m = _detect_shaders_and_biome(conversion_dir, spec, manifest)
        _apply_multigame_tuning(scenario_name, source_game, spec, m)
        m["_preset"] = "auto"

    if biome_override:
        bo = biome_override.strip().lower()
        has_cliffs = bool(m.get("cliff_shaders") or _spec_has_cliff_detail(spec))
        if bo == "snow":
            m.update({"biome": "snow", "rocks": "snow", "look": "LSW", "tess": False})
        elif bo == "desert":
            m.update({"biome": "desert", "rocks": "desert", "look": "LBG"})
            if has_cliffs:
                m.pop("tess", None)
        elif bo == "coast":
            m.update({"biome": "coast", "rocks": "beach", "look": "LTS"})
            if has_cliffs:
                m.pop("tess", None)
        elif bo == "temperate":
            m.update({"rocks": "beach", "look": "LTT"})
            m.pop("biome", None)
            if has_cliffs:
                m.pop("tess", None)
        elif bo == "indoor":
            m["indoor"] = True

    conv_abs = os.path.abspath(conversion_dir).replace("\\", "/")
    m["conversion"] = conv_abs
    m["level"] = level_file
    m["sbsp"] = sbsp_file
    if source_game == "halo2_mcc" and (Path(conversion_dir) / "staging" / "materials.json").is_file():
        m["h2_staging"] = os.path.abspath(os.path.join(conversion_dir, "staging")).replace("\\", "/")
    if m.get("detail_fill") and spec.get("textures"):
        known_tex = {
            str(t.get("name") if isinstance(t, dict) else t).rsplit("/", 1)[-1].split(".")[0].lower()
            for t in spec.get("textures") or []
        }
        kept_fill = [r for r in m["detail_fill"] if str(r.get("detail") or "").lower() in known_tex]
        if kept_fill:
            m["detail_fill"] = kept_fill
        else:
            m.pop("detail_fill", None)
    m["map_mesh_chunk"] = bool(map_mesh_chunk) and not m.get("indoor")

    if not m.get("indoor"):
        land_code = (landscape.strip().upper() if landscape else allocate_landscape_code(code_u, reserved_land))
        if len(land_code) != 3 or not land_code.isascii() or not land_code.isalnum():
            raise ValueError(f"landscape code must be 3 ASCII alphanumeric characters, got {land_code!r}")
        m["landscape"] = land_code
        m["chunk"] = int(chunk) if chunk is not None else allocate_landscape_chunk(
            code_u, reserved_chunks, spec_chunk=spec.get("chunk")
        )
        m.setdefault("bake_foliage", True)
        m.setdefault("haze", "ce")
    else:
        if chunk is not None:
            m["chunk"] = int(chunk)

    if lumen_chunks is not None:
        if lumen_chunks > 0:
            m["lumen_chunks"] = int(lumen_chunks)
        else:
            m.pop("lumen_chunks", None)

    if pcg_foliage:
        m["pcg_foliage"] = pcg_foliage
    if pcg_trees:
        m["pcg_trees"] = pcg_trees

    # Auto-remaster does not fail when a brand-new map has no starting equipment
    # (for instance custom maps or protected maps); conversions that DO have
    # starting_equipment keep it untouched in netgame_level().
    m.setdefault("no_netgame", "fresh local auto-remaster conversion")
    return m
