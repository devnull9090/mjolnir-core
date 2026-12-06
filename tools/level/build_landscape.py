#!/usr/bin/env python3
"""Turn a converted CE map's ground into an Unreal Landscape's inputs.

    build_landscape.py <scene.gltf> <materials.spec.json> <out dir> --shader deathbeach,underwater
        [--quad 100] [--components N] [--texture 1024] [--lift 8] [--offset x,y,z]
        [--heightfield master.heightfield.json]

With --heightfield, verified master samples supply geometry and physical bounds;
the CE mesh supplies material UVs only. No cliff holes or settling to that coarse
mesh are applied. Lift defaults to zero, and quad spacing fits the master extent.
heightfield.receipt.json records source hashes, quantization, source-grid error
and a diagnostic mesh comparison; native collision parity is not implied.

Campaign Evolved draws B30's beach as a Landscape (footprints, grass, real
terrain detail); a converted map draws its ground as part of one static
mesh. This takes the triangles of the ground shader (`--shader`, a substring
of the CE shader's name; Death Island's beach is `deathbeach`) and writes,
over one square of N x N landscape components of 63 quads (`--quad` cm a
quad), what unreal/MJOLNIRMaterials/Scripts/build_ce_landscape.py builds the
Landscape from:

- heights.r16: (N*63+1)^2 little-endian uint16 heights, row by row from the
  square's -y edge, 32768 the actor's z, 128 a unit of its z scale (100 cm).
  A vertex over the ground takes the ground's height (the lowest, where two
  layers overlap: a plateau's overhanging lip stays the mesh's) plus `--lift`
  cm. Off the ground is a hole (below): a vertex beside the ground takes its
  ground neighbours' mean height, so the half-drawn quads along a hole's edge
  stay level; further out, the ground's heights diffused (only distant LODs
  see them).
- holes.r8: a byte a vertex, 255 where the landscape is cut away (its
  visibility layer): off the ground; on both sides of a step of more than
  2 m between neighbouring vertices (where a plateau's lip overhangs a cliff
  that recedes under it), where two layers of ground overlap, or where the
  ground ends, grown a vertex so no half-cut quad stands up a wall or sticks
  out past one; and around any quad whose surface rides more than 15 cm over the
  ground (checked at the bakes' resolution), where the grid is too coarse for
  a sharp top (Death Island's mossy boulder). The terrain mesh draws those.
- base.png, lightmap.png, bake.png, sunshare.png: the shader's base map and
  its lightmap pages (CE's lightmap, ue-texture's bake, the solver's sun
  shares) as seen from above over the same square, `--texture` texels a
  side, for the landscape master (build_ce_materials.py M_CE_Landscape), which
  reads them by world XY (LandRect). Texels off the ground take the nearest
  ground's value.
- landmask.png: holes.r8 as a texture, for the terrain mesh's ground slots,
  which draw only the holes (`cut` in landscape.json).
- landscape.json: where the actor goes, its scale and components, the
  rectangle (LandRect), the files, and `material`: the ground slot's own
  material with the bakes (as build_ce_landscape.py imports them) in place
  of its lightmap pages, which MJOLNIRLevelLoader sets on the landscape (the
  level file's `landscape.material`).

Unreal cm: the glTF is CE in metres, y up (Unreal x = x, y = z, z = y), plus
the terrain mesh's `--offset`.
"""
import argparse
import hashlib
import json
import math
import os
import re
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from refine_water_gltf import read_accessor  # noqa: E402

QUADS = 63
STEP = 2.0  # m between neighbouring vertices: a cliff, cut out
ABOVE = 15.0  # cm the landscape may ride over the ground (beyond --lift) before it is cut
SETTLE = 40.0  # cm a vertex may come down to meet the ground before it is cut instead
BAKED = ("Base", "Lightmap", "Bake", "SunShare")
# Where build_ce_landscape.py puts the bakes (T_Land<param>): its
# MJ_LANDSCAPE_NAME's folder (--name, LTS by default, Death Island's).
FOLDER = "/Game/MJOLNIR/Landscape/LTS"


def heightfield_geometry(field, components=None, quad=None, offset=(0, 0, 0), lift=0.0):
    """Sample the immutable master directly; CE triangles never set its heights.

    The existing world builder uses square component grids. Keep the entire
    physical square, deriving spacing rather than stretching or cropping it.
    Authoring +Y becomes Unreal -Y, so Unreal row zero is the master's last row.
    """
    lo, hi = (np.asarray(v, dtype=float) for v in field.bounds_m)
    span = (hi - lo) * 100.0
    if not np.isclose(span[0], span[1], rtol=0, atol=1e-5):
        raise ValueError("Direct heightfield Landscape requires square physical bounds")
    comps = components if components is not None else max(1, round((max(field.dimensions) - 1) / QUADS))
    if isinstance(comps, bool) or int(comps) != comps or not 1 <= comps <= 64:
        raise ValueError("Landscape components must be an integer from 1 to 64")
    comps = int(comps)
    exact_quad = span[0] / (comps * QUADS)
    if quad is not None and (not math.isfinite(quad) or
                            not np.isclose(quad, exact_quad, rtol=1e-9, atol=1e-5)):
        raise ValueError(f"Landscape quad spacing {quad} conflicts with heightfield extent; "
                         f"use {exact_quad:.12g} cm or omit --quad")
    off = np.asarray(offset, dtype=float)
    if off.shape != (3,) or not np.isfinite(off).all() or not math.isfinite(lift):
        raise ValueError("Landscape offset and lift must be finite")
    size = comps * QUADS + 1
    heights = field.resample_grid((size, size))[::-1].copy() * 100.0 + off[2] + lift
    origin = np.array([lo[0] * 100.0, -hi[1] * 100.0]) + off[:2]
    policy = field.metadata.get("landscape_encoding_policy")
    if policy is not None:
        # A preserved gameplay surface must not silently move, change grid, or
        # acquire lift when it is sent through the ordinary Landscape builder.
        validate_fixed_encoding(policy)
        if (policy.get("components", comps) != comps or policy.get("size", size) != size
                or not np.isclose(policy.get("quad_cm", exact_quad), exact_quad, rtol=0, atol=1e-8)
                or not np.allclose(policy.get("origin_cm", origin), origin, rtol=0, atol=1e-8)
                or off[2] != 0 or lift != 0):
            raise ValueError("Fixed Landscape encoding conflicts with grid, transform or lift")
    report = {
        "schema": "pwr-landscape-heightfield-v1", "manifest": str(field.path),
        "manifest_sha256": field.manifest_sha256,
        "height_sha256": field.metadata["height"]["sha256"],
        "source_dimensions": list(field.dimensions), "output_dimensions": [size, size],
        "source_bounds_m": [lo.tolist(), hi.tolist()],
        "source_row_order": field.metadata["row_order"],
        "authoring_to_unreal": "[100*x, -100*y, 100*z] + offset_cm",
        "offset_cm": off.tolist(), "lift_cm": float(lift),
        "sampling": field.metadata.get("surface_interpolation", "bilinear") + "; Unreal rows run toward authoring -Y",
        "native_collision_parity": "unmeasured; coarse mesh comparison is diagnostic only",
    }
    return {"origin": origin, "side": float(span[0]), "quad": float(exact_quad),
            "components": comps, "size": size, "heights_cm": heights, "report": report}


def validate_fixed_encoding(policy):
    if not isinstance(policy, dict) or policy.get("mode") != "fixed":
        raise ValueError("Landscape encoding policy must explicitly specify mode=fixed")
    for key in ("centre_cm", "z_scale"):
        value = policy.get(key)
        if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
            raise ValueError("Fixed Landscape encoding requires finite " + key)
    if policy["z_scale"] <= 0:
        raise ValueError("Fixed Landscape encoding requires positive z_scale")
    return float(policy["centre_cm"]), float(policy["z_scale"])


def encode_master_heights(heights_cm, fixed=None):
    """Encode UE's signed 16-bit height domain without silently clipping relief."""
    heights = np.asarray(heights_cm, dtype=float)
    if not heights.size or not np.isfinite(heights).all():
        raise ValueError("Landscape heights must be finite and nonempty")
    if fixed is None:
        centre = float(np.round((heights.min() + heights.max()) / 200.0) * 100.0)
        extent = float(np.max(np.abs(heights - centre)))
        scale = max(100.0, extent * 128.0 / 32767.0)
    else:
        centre, scale = validate_fixed_encoding(fixed)
    raw = np.rint(32768.0 + (heights - centre) * 128.0 / scale)
    if raw.min() < 0 or raw.max() > 65535:
        raise ValueError("Landscape height encoding would clip")
    encoded = raw.astype("<u2")
    decoded = centre + (encoded.astype(float) - 32768.0) * scale / 128.0
    return encoded, centre, scale, {
        "height_range_m": [float(heights.min() / 100), float(heights.max() / 100)],
        "height_step_cm": scale / 128.0,
        "max_vertex_quantization_error_cm": float(np.max(np.abs(decoded - heights))),
        "clipped_samples": 0,
        "mode": "fixed" if fixed is not None else "automatic",
        "centre_cm": centre, "z_scale": scale,
    }


def coarse_mesh_comparison(master_cm, mesh_cm):
    """Measure sampled vertical disagreement; this is not a collision proof."""
    known = np.isfinite(mesh_cm)
    report = {"sample_count": int(known.sum()), "total_count": int(known.size),
              "method": "vertical difference at Landscape vertices against lowest CE ground triangle"}
    if known.any():
        error = (master_cm[known] - mesh_cm[known]) / 100.0
        report.update(max_abs_m=float(np.max(np.abs(error))),
                      p95_abs_m=float(np.percentile(np.abs(error), 95)),
                      rms_m=float(np.sqrt(np.mean(error ** 2))),
                      signed_range_m=[float(error.min()), float(error.max())])
    return report


def master_sampling_report(field, encoded, centre, z_scale, offset_z=0.0, lift=0.0):
    """Measure detail lost by resampling at every original master vertex.

    Both possible cell diagonals are measured because this offline check does
    not inspect the cooked Landscape. It is not a continuous surface bound.
    """
    terrain = ((encoded.astype(float) - 32768.0) * z_scale / 128.0
               + centre - offset_z - lift)[::-1] / 100.0
    width, height = field.dimensions
    ny, nx = terrain.shape
    x, y = np.linspace(0, nx - 1, width), np.linspace(0, ny - 1, height)
    ix, iy = np.minimum(x.astype(int), nx - 2), np.minimum(y.astype(int), ny - 2)
    tx, ty = (x - ix)[None, :], (y - iy)[:, None]
    a, b = terrain[iy[:, None], ix], terrain[iy[:, None], ix + 1]
    c, d = terrain[iy[:, None] + 1, ix], terrain[iy[:, None] + 1, ix + 1]
    bilinear = a * (1 - tx) * (1 - ty) + b * tx * (1 - ty) + c * (1 - tx) * ty + d * tx * ty
    main_diag = np.where(tx >= ty, a + (b - a) * tx + (d - b) * ty,
                         a + (d - c) * tx + (c - a) * ty)
    anti_diag = np.where(tx + ty <= 1, a + (b - a) * tx + (c - a) * ty,
                         d + (c - d) * (1 - tx) + (b - d) * (1 - ty))
    error = bilinear - field.heights_m
    return {"sample_count": width * height,
            "bilinear_max_abs_m": float(np.abs(error).max()),
            "bilinear_rms_m": float(np.sqrt(np.mean(error ** 2))),
            "either_triangle_diagonal_max_abs_m": float(max(np.abs(main_diag - field.heights_m).max(),
                                                             np.abs(anti_diag - field.heights_m).max())),
            "scope": "master vertices only; cooked triangles and native collision not inspected"}


# Each map's look over the defaults, by --name. Blood Gulch (LBG; tuned
# 2026-10-12): its paths are packed earth (Megascans trampled path, stones
# on soil in patches), not beach sand, in the original's reddish brown (its
# CE base map lit, about #af6e3d): CE's colour at 0.5 under an orange tint,
# grain contrast 1.15 (2.6 drew the busy earth texture pink); warmer shade
# (fill 0.6 on flat ground); cliffs at 0.9x CE colour (1.4x drew its red
# cliff map orange), half of it, under a grey-brown tint.
MAP_LOOKS = {
    # PWR alpine watershed: meadow floors, packed routes, granite slopes,
    # and altitude/slope controlled snow using the shipped B40 snow surfaces.
    "LPW": {
        # Meadow: A30's own wild grass and weeds (clover, litter and soil in
        # it), already green, so the tint is near neutral; the old
        # desaturated grass needed 0.4/0.62/0.36 to read as grass at all.
        "pbr": {"grass_tint": [1.0, 1.05, 0.9, 1.0],
                "sand_tint": [0.70, 0.68, 0.61, 1.0],
                "dirt_tint": [0.70, 0.65, 0.56, 1.0],
                "mix": [0.2, 0.75, 0.0, 0.25],
                "look": [1.2, 1.1, 0.1, 0.18],
                "tiles": [220, 450, 240, 1100],
                "slope": [0.92, 0.8, 0.0, 0.05],
                "macro": [0.10, 6000, 24000, 11],
                "inland": [0, 100, 0, 0.0],
                "sea_enabled": False,
                "light": {"sun": {"scale": 1.0, "tint": [1.0, 1.0, 1.0]},
                          "sky": {"scale": 1.0, "tint": [1.0, 1.0, 1.0]}},
                "dirt": [0.65, 0.18, 2400, 0.15],
                # Runtime-v5 is 48..383 m; the former 300..355 m snowline
                # and .45..82 rock blend left almost the whole valley green.
                # These remain material masks: no terrain/collision changes.
                "alpine": [19000, 27000, 1800, 1.0],
                "steep": [0.72, 0.94, 650, 1.0],
                "rock_tint": [0.8, 0.83, 0.84, 1.0],
                # The Alpine road UVs warp to suppress repeating stones;
                # only the unwarped, world-space footprints displace depth.
                "parallax": [0, 2, 2000, 8],
                "surfaces": {
                    "RockD": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_D",
                    "RockN": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_N",
                    "RipD": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_D",
                    "RipN": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_N",
                    "RipO": "Windswept_Snow_uephfgudy/T_Windswept_Snow_uephfgudy_NSVT_ORHG",
                    "SandD": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_D",
                    "SandN": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_N",
                    "SandO": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_ORHG",
                    "SandBD": "Ground_Gravel_uconcitg/T_Ground_Gravel_uconcitg_sbs_NSVT_D",
                    "SandBN": "Ground_Gravel_uconcitg/T_Ground_Gravel_uconcitg_sbs_NSVT_N",
                    # ORHG where the default grass is OHRG: the shader reads
                    # .r (occlusion) the same and floors grass roughness at
                    # 0.92, so only partial-grass edges see height as rough.
                    "GrassD": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_NSVT_D_A30",
                    "GrassN": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_and_Weeds_rm5krfp0_NSVT_N",
                    "GrassO": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_NSVT_ORHG",
                    # Tracks keep packed earth (SandD); the stone in the ruts
                    # and shoulders (MidD) is A30's stones on soil.
                    "MidD": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_A30_D",
                    "MidN": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_N",
                    "MidO": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_ORHG"}},
        "cliff": {"tint": [0.8, 0.83, 0.84, 1.0],
                  "fill": [0.86, 0.93, 1.0, 0.18],
                  "mix": [0.6, 1.2, 1.0, 1.0],
                  "look": [1.4, 0.0, 0.15, 1.1]},
    },
    # Pipeline test arena (LTT): daylight grass and pale earth, with neutral
    # grey rock. Its pond is only 18 cm below the surrounding floor, so the
    # beach's 12 m ripple band and 80 cm wet band would cover the whole arena.
    # Keep the authored beach mask, with less CE colour in the PBR surfaces;
    # the source's map-sized UVs provide the broad grass/path distribution.
    # Retail comparison (2026-10-31, TST art/forerunner-pass.md): preserve the
    # muted B30 grass colour instead of multiplying it dark olive. LandLook
    # has one normal multiplier after blending, not per-layer controls;
    # keep it near native strength and reduce the old lightmap's AO share
    # so it does not reinforce the runtime shadow. This is TST-only tuning.
    "LTT": {
        "pbr": {"grass_tint": [0.48, 0.62, 0.38, 1.0], "sand_tint": [0.78, 0.78, 0.70, 1.0],
                "dirt_tint": [0.78, 0.73, 0.62, 1.0], "mix": [0.25, 0.55, 0.15, 0.25],
                "look": [1.2, 1.3, 0.15, 0.35], "tiles": [400, 250, 300, 700],
                "sea": [15, 8], "wet": [0.75, 0.7, 0, 0],
                "inland": [30, 130, 100, 1.0], "dirt": [0.5, 0.2, 2200, 0.15],
                "slope": [0.92, 0.8, 1.0, 0.15], "macro": [0.3, 1500, 6000, 9],
                "light": {"sun": {"scale": 1.0, "tint": [1.0, 1.0, 1.0]},
                          "sky": {"scale": 1.0, "tint": [1.0, 1.0, 1.0]}}},
        # Look.y is the CE cliff colour share; the rest comes from the
        # Megascans rock and tint. A cool neutral fill avoids the beach's
        # orange bounce turning the grey wall brown.
        "cliff": {"mix": [0.6, 1.2, 1.0, 1.0], "look": [1.6, 0.25, 0.25, 1.15],
                  "tint": [0.8, 0.82, 0.82, 1.0], "ce_tint": [0.1, 0, 0, 0],
                  "fill": [0.88, 0.94, 1.0, 0.45]},
    },
    # Ice Fields (LIF, 2026-10-13; SNOW, shared with Sidewinder): B40's snow (its landscape's Megascans
    # surfaces) in place of the beach: fresh windswept snow, windswept
    # snow for the ripple band, melting snow in patches, snowy stones,
    # snow-covered grass and gravel for the earth; everything untinted, no
    # grass on the banks, no earth inland (no sea), a neutral light. Its
    # cliffs are B40's glacial rock as shipped (cliff.material: the loader
    # puts it on the cliff slots as it is).
    "LIF": {
        "pbr": {"sand_tint": [1.0, 1.0, 1.0, 1.0], "grass_tint": [1.0, 1.0, 1.0, 1.0],
                "dirt_tint": [1.0, 1.0, 1.0, 1.0], "slope": [0.92, 0.8, 0.0, 0.25], "inland": [0, 0, 0, 0.0],
                "light": {"sun": {"scale": 0.8, "tint": [1.0, 1.0, 1.0]}, "sky": {"scale": 1.0, "tint": [1.0, 1.0, 1.0]}},
                # Its frozen pond is painted into CE's base map, dark blue with
                # feathered edges: ice there (LandIce), feathered as painted;
                # CE's colour otherwise left out (the base is baked as it is).
                # More ice than snow (2026-10-13): nearly flat, a deeper blue.
                "ice": [0.35, 0.75, 0.9, 1.0], "ice_color": [0.42, 0.62, 0.95, 0.02],
                "mix": [0.35, 0.65, 0.0, 0.25],
                "surfaces": {
                    "SandD": "Fresh_Windswept_Snow_uhpjdeyn/T_Fresh_Windswept_Snow_uhpjdeyn_NSVT_D",
                    "SandN": "Fresh_Windswept_Snow_uhpjdeyn/T_Fresh_Windswept_Snow_uhpjdeyn_NSVT_N",
                    "SandO": "Fresh_Windswept_Snow_uhpjdeyn/T_Fresh_Windswept_Snow_uhpjdeyn_NSVT_ORHG",
                    "RipD": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_D",
                    "RipN": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_N",
                    "RipO": "Windswept_Snow_uephfgudy/T_Windswept_Snow_uephfgudy_NSVT_ORHG",
                    "SandBD": "Melting_Snow_uepnbikfw/T_Melting_Snow_uepnbikfw_NSVT_D",
                    "SandBN": "Melting_Snow_uepnbikfw/T_Melting_Snow_uepnbikfw_NSVT_N",
                    "GrassD": "Snow_Covered_Ground_sinjagua/T_Snow_Covered_Ground_sinjagua_NSVT_D",
                    "GrassN": "Snow_Covered_Ground_sinjagua/T_Snow_Covered_Ground_sinjagua_NSVT_N",
                    "GrassO": "Snow_Covered_Ground_sinjagua/T_Snow_Covered_Ground_sinjagua_NSVT_ORHG",
                    "DirtD": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_D",
                    "DirtN": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_N",
                    "DirtO": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_ORHG",
                    "MidD": "Snow_Covered_Grass_ueolejtn/T_Snow_Covered_Grass_ueolejtn_NSVT_D",
                    "MidN": "Snow_Covered_Grass_ueolejtn/T_Snow_Covered_Grass_ueolejtn_NSVT_N",
                    "MidO": "Snow_Covered_Grass_ueolejtn/T_Snow_Covered_Grass_ueolejtn_NSVT_ORHG",
                    "GravD": "Gravel_Natural_vglndb0g/T_Gravel_Natural_vglndb0g_4K_NSVT_D",
                    "GravN": "Gravel_Natural_vglndb0g/T_Gravel_Natural_vglndb0g_4K_NSVT_N",
                    "GravO": "Gravel_Natural_vglndb0g/T_Gravel_Natural_vglndb0g_NSVT_ORHG"}},
        # Steep ground (the rims of CE's rock pillars, drawn as the cliffs'
        # rock_a) in B40's windswept snowy stones, not the beach's brown
        # jagged rock; the shade's fill a cool snow bounce, not the sand's
        # warm one (both drew the snow tan, 2026-10-13).
        "cliff": {"material": "/Game/Env/Bio/Rock/Glacial/Materials/MIP_Rock_Glacial_Inst.MIP_Rock_Glacial_Inst",
                  "fill": [0.85, 0.92, 1.0, 1.0],
                  # The snowy stones as they are: the beach rock's warm tint
                  # drew a steep snow bank tan (Containment, 2026-11-17).
                  "tint": [1.0, 1.0, 1.0, 1.0],
                  "rock_a": {"d": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_D",
                             "n": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_N",
                             "o": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_ORHG"},
                  "rock_b": {"d": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_D",
                             "n": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_N",
                             "o": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_ORHG"}},
    },
    # (LSW, Sidewinder: below, from Ice Fields'.)
    # Yoyorast Island (LYY, 2026-10-12): its grey island rock took a purple
    # cast from CE's bluish lightmap at the dusk share; CE's light at 0.15,
    # its colour at 1.1x under a warm grey tint.
    "LYY": {
        "cliff": {"ce_tint": [0.15, 0, 0, 0], "tint": [0.85, 0.8, 0.72, 1.0], "mix": [0.6, 1.6, 1.1, 1.0]},
    },
    "LBG": {
        "pbr": {"sand_tint": [0.92, 0.84, 0.64, 1.0], "mix": [0.35, 0.65, 0.5, 0.25], "slope": [0.92, 0.8, 1.0, 0.6],
                "look": [3.0, 1.15, 0.6, 0.5], "tiles": [400, 250, 300, 700],
                "surfaces": {
                    "SandD": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_D",
                    "SandN": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_N",
                    "SandO": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_ORHG",
                    "SandBD": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_A30_D",
                    "SandBN": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_N"},
                # No sea: earth throughout, in the colour its paths had as sand.
                "inland": [0, 0, 0, 1.0], "dirt_tint": [0.92, 0.84, 0.64, 1.0]},
        "cliff": {"mix": [0.6, 1.6, 0.9, 1.0], "look": [2.2, 0.5, 0.3, 1.5], "tint": [0.85, 0.78, 0.7, 1.0]},
    },
    # Valhalla / Riverworld alpine valley (LRV): meadow grass, packed dirt tracks,
    # alpine snow/grass transitions from 4-layer splat, and granite cliffs without
    # tropical beach sand or ocean wetness.
    "LRV": {
        "pbr": {"grass_tint": [0.92, 1.02, 0.86, 1.0],
                "sand_tint": [0.76, 0.74, 0.68, 1.0],
                "dirt_tint": [0.74, 0.70, 0.62, 1.0],
                "mix": [0.25, 0.72, 0.45, 0.25],
                "look": [1.35, 1.15, 0.2, 0.25],
                "tiles": [260, 450, 260, 1000],
                "slope": [0.92, 0.8, 0.85, 0.15],
                "macro": [0.20, 4000, 18000, 10],
                "inland": [0, 100, 0, 0.25],
                "sea": [0, 0],
                "wet": [0.0, 0.8, 0, 0],
                "dirt": [0.60, 0.20, 2200, 0.18],
                "surfaces": {
                    "RockD": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_D",
                    "RockN": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_N",
                    "RipD": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_D",
                    "RipN": "Windswept_Snow_uephfgudy/T_Windswept_Snow_NSVT_N",
                    "RipO": "Windswept_Snow_uephfgudy/T_Windswept_Snow_uephfgudy_NSVT_ORHG",
                    "SandD": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_D",
                    "SandN": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_N",
                    "SandO": "Trampled_Forest_Path_ub4jdihkw/T_Trampled_Forest_Path_ub4jdihkw_NSVT_ORHG",
                    "SandBD": "Ground_Gravel_uconcitg/T_Ground_Gravel_uconcitg_sbs_NSVT_D",
                    "SandBN": "Ground_Gravel_uconcitg/T_Ground_Gravel_uconcitg_sbs_NSVT_N",
                    "GrassD": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_NSVT_D_A30",
                    "GrassN": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_and_Weeds_rm5krfp0_NSVT_N",
                    "GrassO": "Wild_Grass_and_Weeds_rm5krfp0/T_Wild_Grass_NSVT_ORHG",
                    "MidD": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_A30_D",
                    "MidN": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_N",
                    "MidO": "Stones_on_Soil_rmsijrp0/T_Soil_Stone_NSVT_ORHG"}},
        "cliff": {"tint": [0.80, 0.82, 0.84, 1.0],
                  "fill": [0.86, 0.92, 0.98, 0.25],
                  "mix": [0.6, 1.3, 1.0, 1.0],
                  "look": [1.6, 0.3, 0.2, 1.15]},
    },
}


def load_image(path):
    return np.asarray(Image.open(path).convert("RGBA"), dtype=np.float32)


DETAIL_GAIN = 4.594794
_TERRAIN_GRASS_TOKENS = ("grass", "meadow", "moss", "turf", "clover", "fern", "lawn", "foliage")
_TERRAIN_NONGRA_TOKENS = ("sand", "dirt", "mud", "rock", "cliff", "stone", "gravel", "snow", "ice", "road", "path", "soil")


def _resolve_tex_file(ref, files, base_dir=None):
    if not ref:
        return None
    s = str(ref)
    leaf = s.rsplit(".", 1)[-1]
    if leaf in files:
        return files[leaf]
    if s in files:
        return files[s]
    if os.path.isfile(s):
        return s
    if base_dir:
        for cand in (os.path.join(base_dir, s), os.path.join(base_dir, "textures", s)):
            if os.path.isfile(cand):
                return cand
    return None


def _layer_grass_hint(base_ref, detail_ref):
    blob = f"{base_ref or ''} {detail_ref or ''}".lower()
    has_grass = any(tok in blob for tok in _TERRAIN_GRASS_TOKENS)
    has_non_grass = any(tok in blob for tok in _TERRAIN_NONGRA_TOKENS)
    if has_grass and not has_non_grass:
        return 1.0
    if has_non_grass and not has_grass:
        return 0.0
    return None


def extract_terrain_config(slot, files, gltf_mat=None, base_dir=None):
    """Extract 4-layer splat compositing parameters from a `M_CE_EnvironmentTerrain`
    slot (or `terrain_layers` in glTF material extras), or `None` for plain/1-layer slots."""
    mat = (slot or {}).get("material") or {}
    parent = str(mat.get("parent") or "").rsplit(".", 1)[-1]
    tex = mat.get("textures") or {}
    sc = mat.get("scalars") or {}
    vec = mat.get("vectors") or {}
    extras = (gltf_mat or {}).get("extras") or {}
    halo = extras.get("halo") if isinstance(extras, dict) else {}
    t_layers = (halo.get("terrain_layers") if isinstance(halo, dict) else None) or (
        extras.get("terrain_layers") if isinstance(extras, dict) else None
    ) or (gltf_mat or {}).get("terrain_layers")

    is_terrain = (
        parent == "M_CE_EnvironmentTerrain"
        or "TerrainOn" in vec
        or any(f"Layer{i}" in tex for i in range(4))
        or bool(t_layers)
    )
    if not is_terrain:
        return None

    t_list = list(t_layers or [])
    raw_on = vec.get("TerrainOn")
    on = []
    layers = []
    for i in range(4):
        tl = t_list[i] if i < len(t_list) and isinstance(t_list[i], dict) else {}
        l_ref = tex.get(f"Layer{i}") or tl.get("base") or tl.get("base_map")
        d_ref = tex.get(f"Detail{i}") or tl.get("detail") or tl.get("detail_map")
        l_file = _resolve_tex_file(l_ref, files, base_dir)
        d_file = _resolve_tex_file(d_ref, files, base_dir)
        l_active = float(raw_on[i]) if raw_on and i < len(raw_on) else (
            1.0 if (l_file or d_file or tl.get("on", False)) else 0.0
        )
        on.append(l_active)
        l_su = float(sc.get(f"Layer{i}Scale") or tl.get("base_scale") or 1.0)
        l_asp = float(sc.get(f"Layer{i}Aspect") or tl.get("base_aspect") or 1.0)
        d_su = float(sc.get(f"Detail{i}Scale") or tl.get("detail_scale") or 1.0)
        d_asp = float(sc.get(f"Detail{i}Aspect") or tl.get("detail_aspect") or 1.0)
        layers.append({
            "base_file": l_file,
            "base_scale": (l_su, l_su * l_asp),
            "detail_file": d_file,
            "detail_scale": (d_su, d_su * d_asp),
            "grass_hint": _layer_grass_hint(l_ref, d_ref),
        })
    tint = [float(v) for v in (vec.get("TerrainTint") or [1.0, 1.0, 1.0])[:3]]
    return {"on": tuple(on), "tint": tuple(tint), "layers": tuple(layers)}


def composite_terrain_base(splat_rgba, uv0, terrain_cfg, image_loader):
    """Blend up to 4 terrain layers (`Layer0..3` + `Detail0..3`) using normalized
    RGBA splat weights (`R=L0, G=L1, B=L2, A=L3`, matching `TERRAIN_CODE`), and
    emit a grass coverage mask in output alpha (`0` = grass, `255` = non-grass
    for `M_CE_LandscapePBR`)."""
    n_px = len(splat_rgba)
    if n_px == 0:
        return np.zeros((0, 4), dtype=np.float32)
    on = np.asarray(terrain_cfg["on"], dtype=np.float32)
    w = (splat_rgba.astype(np.float32) / 255.0) * on[None, :]
    s = w.sum(axis=1, keepdims=True)
    on_norm = on / max(float(on.sum()), 1.0)
    w = np.where(s > 1e-4, w / np.maximum(s, 1e-4), on_norm[None, :])

    c_lin = np.zeros((n_px, 3), dtype=np.float32)
    grass_cov = np.zeros(n_px, dtype=np.float32)
    for i, layer in enumerate(terrain_cfg["layers"]):
        if on[i] <= 0.5:
            continue
        wi = w[:, i:i + 1]
        if layer["base_file"]:
            b_img = image_loader(layer["base_file"])
            b_uv = uv0 * np.array([layer["base_scale"][0], layer["base_scale"][1]], dtype=np.float64)
            b_srgb = np.clip(sample(b_img, b_uv)[:, :3] / 255.0, 0.0, 1.0)
            b_lin = np.power(b_srgb, 2.2)
        else:
            b_srgb = np.ones((n_px, 3), dtype=np.float32)
            b_lin = b_srgb
        if layer["detail_file"]:
            d_img = image_loader(layer["detail_file"])
            d_uv = uv0 * np.array([layer["detail_scale"][0], layer["detail_scale"][1]], dtype=np.float64)
            d_srgb = np.clip(sample(d_img, d_uv)[:, :3] / 255.0, 0.0, 1.0)
            d_lin = np.power(d_srgb, 2.2) * DETAIL_GAIN
        else:
            d_lin = np.ones((n_px, 3), dtype=np.float32)
        c_lin += wi * b_lin * d_lin

        gh = layer["grass_hint"]
        if gh is not None:
            grass_cov += w[:, i] * float(gh)
        else:
            green_dom = np.clip((b_srgb[:, 1] - np.maximum(b_srgb[:, 0], b_srgb[:, 2])) / 0.12, 0.0, 1.0)
            grass_cov += w[:, i] * green_dom

    tint = np.asarray(terrain_cfg["tint"], dtype=np.float32)
    rgb_srgb = np.power(np.clip(c_lin * tint[None, :], 0.0, 1.0), 1.0 / 2.2) * 255.0
    alpha = (1.0 - np.clip(grass_cov, 0.0, 1.0)) * 255.0
    return np.concatenate([rgb_srgb, alpha[:, None]], axis=1).astype(np.float32)


def sample(img, uv):
    """The image at UVs (wrapping), bilinear; img rows go with v."""
    h, w, _ = img.shape
    x = (uv[:, 0] % 1.0) * w - 0.5
    y = (uv[:, 1] % 1.0) * h - 0.5
    x0, y0 = np.floor(x).astype(int), np.floor(y).astype(int)
    tx, ty = (x - x0)[:, None], (y - y0)[:, None]
    g = lambda yy, xx: img[yy % h, xx % w]
    return (g(y0, x0) * (1 - tx) * (1 - ty) + g(y0, x0 + 1) * tx * (1 - ty)
            + g(y0 + 1, x0) * (1 - tx) * ty + g(y0 + 1, x0 + 1) * tx * ty)


def raster(tris, origin, step, size, fields, highest=False):
    """Each triangle (Unreal cm, xy over z) seen from above at the points
    origin + (i, j) * step of a size x size grid: the lowest triangle's z
    and its interpolated `fields` (per-vertex arrays, by triangle). Returns
    z (nan off the ground) and each field's grid. The lowest, because where
    a plateau's grass overhangs the beach the beach is the ground a player
    walks; taking the plateau stood a wall up in front of the cliff.
    `highest` takes the top layer instead (to find where layers overlap)."""
    z = np.full((size, size), -np.inf if highest else np.inf)
    out = [np.zeros((size, size, f.shape[-1])) for f in fields]
    for t in range(len(tris)):
        p = tris[t]
        lo = np.floor((p[:, :2].min(0) - origin) / step).astype(int)
        hi = np.ceil((p[:, :2].max(0) - origin) / step).astype(int)
        lo, hi = np.clip(lo, 0, size - 1), np.clip(hi, 0, size - 1)
        if (hi < lo).any():
            continue
        xs = origin[0] + np.arange(lo[0], hi[0] + 1) * step
        ys = origin[1] + np.arange(lo[1], hi[1] + 1) * step
        gx, gy = np.meshgrid(xs, ys)
        (x0, y0), (x1, y1), (x2, y2) = p[0, :2], p[1, :2], p[2, :2]
        d = (y1 - y2) * (x0 - x2) + (x2 - x1) * (y0 - y2)
        if abs(d) < 1e-9:
            continue
        w0 = ((y1 - y2) * (gx - x2) + (x2 - x1) * (gy - y2)) / d
        w1 = ((y2 - y0) * (gx - x2) + (x0 - x2) * (gy - y2)) / d
        w2 = 1.0 - w0 - w1
        eps = -1e-6
        inside = (w0 >= eps) & (w1 >= eps) & (w2 >= eps)
        if not inside.any():
            continue
        zz = w0 * p[0, 2] + w1 * p[1, 2] + w2 * p[2, 2]
        sub = z[lo[1]:hi[1] + 1, lo[0]:hi[0] + 1]
        take = inside & ((zz > sub) if highest else (zz < sub))
        if not take.any():
            continue
        sub[take] = zz[take]
        for f, o in zip(fields, out):
            v = f[t]
            val = w0[..., None] * v[0] + w1[..., None] * v[1] + w2[..., None] * v[2]
            o[lo[1]:hi[1] + 1, lo[0]:hi[0] + 1][take] = val[take]
    z[~np.isfinite(z)] = np.nan
    return z, out


def fill(values, mask, iterations=400):
    """Values off `mask` from their neighbours on it: pushed down a pyramid
    and pulled back up, then smoothed (mask cells stay)."""
    v = np.where(mask[..., None], values, 0.0)
    wgt = mask.astype(float)
    levels = [(v * wgt[..., None], wgt)]
    while min(levels[-1][1].shape) > 2:
        sv, sw = levels[-1]
        h, w = sw.shape
        h2, w2 = (h + 1) // 2, (w + 1) // 2
        pv = np.zeros((h2 * 2, w2 * 2, sv.shape[-1]))
        pw = np.zeros((h2 * 2, w2 * 2))
        pv[:h, :w], pw[:h, :w] = sv, sw
        levels.append((pv.reshape(h2, 2, w2, 2, -1).sum((1, 3)), pw.reshape(h2, 2, w2, 2).sum((1, 3))))
    est = None
    for sv, sw in reversed(levels):
        here = sv / np.maximum(sw, 1e-9)[..., None]
        if est is not None:
            up = np.repeat(np.repeat(est, 2, 0), 2, 1)[:sw.shape[0], :sw.shape[1]]
            here = np.where((sw > 0)[..., None], here, up)
        est = here
    out = np.where(mask[..., None], values, est)
    free = ~mask
    for _ in range(iterations):
        p = np.pad(out, ((1, 1), (1, 1), (0, 0)), mode="edge")
        avg = (p[:-2, 1:-1] + p[2:, 1:-1] + p[1:-1, :-2] + p[1:-1, 2:]) / 4.0
        out[free] = avg[free]
    return out


def shift_filter(img, radius, op):
    """`op` (np.maximum or np.minimum) of every value within `radius` texels
    (a disc), edges padded with the image's own."""
    out = img.copy()
    p = np.pad(img, radius, mode="edge")
    h, w = img.shape
    for dy in range(-radius, radius + 1):
        for dx in range(-radius, radius + 1):
            if dx * dx + dy * dy <= radius * radius:
                out = op(out, p[radius + dy:radius + dy + h, radius + dx:radius + dx + w])
    return out


def propagate(values, known, steps, op):
    """Grow `values` from the `known` texels outward `steps` texels, each new
    texel taking `op` (np.maximum or np.minimum) of its known neighbours:
    every texel near a seed learns the nearest seed's value."""
    fill_v = -np.inf if op is np.maximum else np.inf
    v = np.where(known, values, fill_v)
    k = known.copy()
    h, w = v.shape
    for _ in range(steps):
        pv = np.pad(v, 1, constant_values=fill_v)
        pk = np.pad(k, 1)
        best = np.full_like(v, fill_v)
        got = np.zeros_like(k)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dy or dx:
                    nk = pk[1 + dy:1 + dy + h, 1 + dx:1 + dx + w]
                    nv = pv[1 + dy:1 + dy + h, 1 + dx:1 + dx + w]
                    best = np.where(nk, op(best, nv), best)
                    got |= nk
        new = got & ~k
        if not new.any():
            break
        v = np.where(new, best, v)
        k |= new
    return v, k


def box_blur(img, radius):
    """A box blur `radius` texels each way, twice (near a gaussian)."""
    for _ in range(2):
        p = np.pad(img, radius, mode="edge")
        c = np.cumsum(np.cumsum(np.pad(p, ((1, 0), (1, 0))), 0), 1)
        k = 2 * radius + 1
        img = (c[k:, k:] - c[:-k, k:] - c[k:, :-k] + c[:-k, :-k]) / (k * k)
    return img


# Sidewinder (LSW, 2026-10-13): Ice Fields' snow. Its ground is a blend
# (CE's base alpha: snow, or the sandstone of the worn paths): the paths
# in B40's windswept snowy stones (the grass layer). Its ice is its own
# shader (the ponds, ground_looks), not dark paint in the base map, whose
# dark paths would have iced over: no LandIce on the ground.
import copy as _copy
MAP_LOOKS["LSW"] = _copy.deepcopy(MAP_LOOKS["LIF"])
MAP_LOOKS["LSW"]["pbr"]["ice"] = [0.35, 0.75, 0.9, 0.0]
MAP_LOOKS["LSW"]["pbr"]["surfaces"].update({
    "GrassD": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_D",
    "GrassN": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_N",
    "GrassO": "Windswept_Snowy_Stones_tdloaf1r/T_Windswept_Snowy_Stones_tdloaf1r_NSVT_ORHG"})
# Gephyrophobia (LGP, 2026-10-16): Ice Fields' snow on its plateaus and the
# chasm floor; no ice (its base map paints no pond). Without a look of its
# own it took the beach's sand and grass.
# Coagulation (LCO) is Halo 2's Blood Gulch: the same packed earth, stones
# on soil and red cliffs, so Blood Gulch's look as it stands. The default
# is Death Island's beach (grey sand, ripples, a wet band by a sea).
MAP_LOOKS["LCO"] = _copy.deepcopy(MAP_LOOKS["LBG"])
MAP_LOOKS["LGP"] = _copy.deepcopy(MAP_LOOKS["LIF"])
MAP_LOOKS["LGP"]["pbr"]["ice"] = [0.35, 0.75, 0.9, 0.0]

# Containment (LCN, Halo 2, 2026-11-16): snow with worn sandstone paths, as
# Sidewinder's ground, so Sidewinder's look (no ice: its frozen ground is no
# pond painted into the base map).
MAP_LOOKS["LCN"] = _copy.deepcopy(MAP_LOOKS["LSW"])
# Ascension (LAS, Halo 2, 2026-11-16): bare slate with pale sandstone paths
# on a mesa, dry and treeless, so Blood Gulch's packed earth and stones (as
# Coagulation, its desert biome).
MAP_LOOKS["LAS"] = _copy.deepcopy(MAP_LOOKS["LBG"])


def edge_bake(tris, centres, step, n, z_low, on, out_dir, z_high=None):
    """edge.png over the bakes' square, for where walls and ground meet:
    R the height of the ground at the top of a wall (its nearest lip's,
    within 4 m; 0 for none), over `range`; G the lip
    (ground that drops more than 2 m within 3 m), B the foot (ground a wall
    rises more than 2 m over within 3 m), both softened over metres; A the
    height of the ground at the bottom of a wall (its nearest foot's; 0 for
    none).
    M_CE_CliffPBR drapes turf, earth and moss down from the lip by R;
    M_CE_LandscapePBR wears the grass at a lip and roughens a foot."""
    z_hi = z_high
    if z_hi is None:
        z_hi, _ = raster(tris, centres, step, n, [], highest=True)
    lo_f = np.where(on, z_low, np.inf)
    hi_f = np.where(np.isfinite(z_hi), z_hi, -np.inf)
    r_edge = max(1, int(round(300.0 / step)))
    # Each wall's lip and foot heights, from the drop itself: the texels
    # where the top surface falls more than 2 m within two texels (a lip)
    # or the lowest rises as much (a foot), spread outward 4 m, so a wall
    # knows the edge right above it and the ground right below it. (The
    # highest ground within 3 m read the beach under a wall standing over
    # it, or the plateau rising behind its lip.)
    tight_lo = shift_filter(np.where(on, hi_f, np.inf), 2, np.minimum)
    tight_hi = shift_filter(np.where(on, lo_f, -np.inf), 2, np.maximum)
    lip_seed = on & (hi_f - tight_lo > 200.0)
    foot_seed = on & (tight_hi - lo_f > 200.0)
    reach = max(1, int(round(400.0 / step)))
    # A lip's height is the plateau's: the highest top surface within two
    # texels (at a 62 cm texel the drop's own texel is partway down the wall,
    # and the drape began a metre under the edge, a thin green line).
    lip_z, lip_k = propagate(shift_filter(hi_f, 2, np.maximum), lip_seed, reach, np.maximum)
    foot_z, foot_k = propagate(lo_f, foot_seed, reach, np.minimum)
    top = np.where(lip_k, lip_z, -np.inf)
    # A lip is where the top surface drops, a foot where the lowest one
    # rises: under an arch (the plateau over the beach) neither does, where
    # mixing the two had both everywhere.
    near_lo = shift_filter(np.where(on, hi_f, np.inf), r_edge, np.minimum)
    near_hi = shift_filter(np.where(on, lo_f, -np.inf), r_edge, np.maximum)
    lip = on & (hi_f - near_lo > 200.0)
    foot = on & (near_hi - lo_f > 200.0)
    soft = max(1, int(round(120.0 / step)))
    lip = np.clip(box_blur(lip.astype(float), soft) * 2.0, 0, 1)
    foot = np.clip(box_blur(foot.astype(float), soft) * 2.0, 0, 1)
    # A: the ground at the bottom of a wall (the lowest within 3 m).
    bottom = np.where(foot_k, foot_z, np.inf)
    finite = np.isfinite(top)
    fb = np.isfinite(bottom)
    # 0 is "none within reach" (the range starts a metre under the lowest):
    # a wall leaning back from the ground under it has no lip the masters
    # may drape from.
    # (Either may be empty: Gephyrophobia's rim has lips and no feet.)
    known = np.concatenate([top[finite], bottom[fb]])
    if known.size == 0:
        known = np.array([0.0])
    lo = float(known.min()) - 100.0
    hi = float(known.max())
    t = np.where(finite, (top - lo) / max(hi - lo, 1.0), 0.0)
    b = np.where(fb, (bottom - lo) / max(hi - lo, 1.0), 0.0)
    rgba = np.stack([t, lip, foot, b], -1)
    Image.fromarray(np.clip(np.round(rgba * 255), 0, 255).astype(np.uint8), "RGBA").save(
        os.path.join(out_dir, "edge.png"))
    print(f"edges: lips {(lip > 0.5).mean() * 100:.1f}%, feet {(foot > 0.5).mean() * 100:.1f}% of the square; "
          f"tops {lo / 100:.1f}..{hi / 100:.1f} m")
    return [lo, hi]


# m of deep sea the landscape runs on past the wading zone (sea_zone.py).
ZONE_MARGIN = 60.0


def load_zone(path):
    z = np.load(os.path.join(path, "zone.npz"))
    return {"meta": json.load(open(os.path.join(path, "zone.json"), encoding="utf-8")),
            "dist": z["dist"], "land": z["land"], "apron": z["apron"] if "apron" in z.files else None}


def zone_dist(zone, origin, quad, size, key="dist"):
    """The zone's metres to land (or `key`'s field) at each landscape
    vertex (inf off it)."""
    m = zone["meta"]
    ii = np.round((origin[0] + np.arange(size) * quad - m["origin"][0]) / m["cell"]).astype(int)
    jj = np.round((origin[1] + np.arange(size) * quad - m["origin"][1]) / m["cell"]).astype(int)
    ok_i, ok_j = (ii >= 0) & (ii < m["size"]), (jj >= 0) & (jj < m["size"])
    out = np.full((size, size), np.inf)
    sub = zone[key][np.ix_(np.clip(jj, 0, m["size"] - 1), np.clip(ii, 0, m["size"] - 1))]
    out[np.ix_(ok_j, ok_i)] = sub[np.ix_(ok_j, ok_i)]
    return out


def seabed(zf, sea, quad, shelf, dist_m=None, apron=None):
    """The floor under the sea shelving away from the shore: no deeper than
    it was, at least `shelf`'s depth for its distance from the nearest
    vertex at or over the sea. CE's sea floors are a flat plane (Death
    Island's a metre under the water out to the horizon), and Fluid Flux's
    shore waves break only where the floor rises to the beach: with none,
    no surf, and a swell big enough to see bared sandbars in its troughs
    (2026-10-14). The landscape only: Blam's collision is CE's own."""
    pts = [tuple(float(v) for v in p.split(":")) for p in shelf.split(",")]
    land = zf >= sea
    if not land.any():
        return zf
    # Distance (m) to the shore: the sea zone's (sea_zone.py, the same field
    # the wading wall stands on), else an 8-neighbour step a quad at a time.
    dist = np.where(land, 0.0, np.inf) if dist_m is None else np.where(land, 0.0, dist_m)
    reach = 0 if dist_m is not None else int(math.ceil(pts[-1][0] * 100.0 / quad)) + 1
    size = zf.shape[0]
    for _ in range(reach):
        pd = np.pad(dist, 1, constant_values=np.inf)
        best = dist
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dy or dx:
                    step = quad / 100.0 * (1.4142 if dy and dx else 1.0)
                    best = np.minimum(best, pd[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx] + step)
        dist = best
    depth = np.interp(np.minimum(dist, pts[-1][0]), [p[0] for p in pts], [p[1] for p in pts])
    if apron is not None:
        # `apron` (m from the structures in the sea, profile): no deeper
        # than its own shelf near them (sea_zone.py --apron).
        a_dist, a_shelf = apron
        ap = [tuple(float(v) for v in q.split(":")) for q in a_shelf.split(",")]
        a_depth = np.interp(np.minimum(a_dist, ap[-1][0]), [q[0] for q in ap], [q[1] for q in ap])
        print(f"seabed: apron over {int((a_depth < depth - 0.01).sum())} vertices")
        depth = np.minimum(depth, a_depth)
    floor = np.minimum(zf, sea - depth * 100.0)
    out = np.where(land, zf, floor)
    print(f"seabed: {int((out < zf - 1.0).sum())} vertices lowered under the sea at {sea / 100:.2f} m "
          f"(to {depth.max():.1f} m deep)")
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("gltf")
    ap.add_argument("spec")
    ap.add_argument("out")
    ap.add_argument("--shader", required=True,
                    help="substrings of the ground shaders' names, comma-separated; the first sizes the square")
    ap.add_argument("--also", default="",
                    help="substrings of shaders drawn in the ground's look on the mesh but not part of the "
                         "landscape (Ice Fields' ice patches: its ground's base map, a shinier shader), comma-separated")
    ap.add_argument("--grass-primary", default="",
                    help="detail bitmap name substrings, comma-separated, that are grass: a blended ground shader "
                         "whose PRIMARY detail is one has its base alpha flipped in the bake. The ground master "
                         "reads alpha 1 as sand, CE's order (sand first, grass second); Halo 2's Zanzibar lists "
                         "its weeds first, and its beach drew as a lawn")
    ap.add_argument("--square", default="",
                    help="shader name substrings, comma-separated, whose ground the landscape's square is drawn "
                         "around (default: the first --shader's). Zanzibar's first is its inland dirt: the square "
                         "stopped part way down the beach, and where the terrain mesh took over, 8 cm lower, the "
                         "step showed as a crack to see through")
    ap.add_argument("--real-base", action="store_true",
                    help="bake plain ground's own CE base colour, not a neutral grey (pbr.ice reads it)")
    ap.add_argument("--geology", help="optional hash-checked pwr-alpine-geology-v1 spec; encode Base RGB, preserve road alpha")
    ap.add_argument("--ecology", help="optional exact-field pwr-alpine-ecology-v1 spec; separate linear RGBA material weights")
    ap.add_argument("--surface-detail", help="LPW canonical road geometry; bake tangent/distance presentation field")
    ap.add_argument("--cliff-shaders", default="",
                    help="substrings of the cliff shaders' names, comma-separated, when their detail maps do not "
                         "say so (Sidewinder's cliffs share its ground's snow detail): cliff.slots, exact")
    ap.add_argument("--sea", type=float, help="sea level (cm): the floor under it shelves away from the shore (seabed)")
    ap.add_argument("--apron-shelf", default="",
                    help="with --zone and its apron field: depth (m) by metres from the structures in the sea, "
                         "'m:depth,...', which the seabed is no deeper than")
    ap.add_argument("--shelf", default="0:0,10:0.8,25:1.8,50:4,90:8",
                    help="the seabed's depth (m) at distances (m) from the shore, as d:depth,...")
    ap.add_argument("--zone", help="a sea_zone.py output folder: the landscape covers its land and wading zone, "
                                   "and the seabed's distance to the shore is its")
    ap.add_argument("--heightfield", help="verified pwr-heightfield-v1 manifest; direct master heights instead of CE triangles")
    ap.add_argument("--quad", type=float, help="cm a quad (mesh default 100; heightfield default fits its exact extent)")
    ap.add_argument("--min-z", type=float, help="cm: ground wholly under it is left out (stays CE's mesh)")
    ap.add_argument("--components", type=int, help="components a side (default: enough for the ground)")
    ap.add_argument("--texture", type=int, default=1024, help="bake texels a side")
    ap.add_argument("--lift", type=float, help="cm above the ground (mesh default 8; heightfield default 0)")
    ap.add_argument("--offset", default="0,0,0", help="the terrain mesh's offset (cm)")
    ap.add_argument("--name", default="LTS",
                    help="the landscape's name, one a map (build_ce_landscape.py MJ_LANDSCAPE_NAME): its bakes' folder")
    ap.add_argument("--look", default="",
                    help="optional MAP_LOOKS preset name (e.g. LBG, LIF, LSW, LTT) when the landscape codename differs")
    a = ap.parse_args()
    global FOLDER
    FOLDER = f"/Game/MJOLNIR/Landscape/{a.name}"
    off = np.array([float(v) for v in a.offset.split(",")])
    if off.shape != (3,) or not np.isfinite(off).all():
        ap.error("--offset must contain three finite centimetre values")
    a.lift = a.lift if a.lift is not None else (0.0 if a.heightfield else 8.0)
    master = None
    if a.geology and (not a.heightfield or a.name != "LPW"):
        ap.error("--geology is only supported by LPW with an exact --heightfield")
    if a.ecology and (not a.heightfield or a.name != "LPW" or not a.geology):
        ap.error("--ecology requires LPW, an exact --heightfield and Alpine2 --geology")
    if a.surface_detail and (not a.heightfield or a.name != "LPW"):
        ap.error("--surface-detail is only supported by LPW with an exact --heightfield")
    if a.heightfield:
        from heightfield import load_heightfield
        if a.sea is not None or a.zone or a.min_z is not None:
            ap.error("--heightfield cannot combine with --sea, --zone or --min-z; author changes in the master")
        field = load_heightfield(a.heightfield)
        master = heightfield_geometry(field, a.components, a.quad, off, a.lift)
        a.quad = master["quad"]
    else:
        a.quad = a.quad if a.quad is not None else 100.0
        if not math.isfinite(a.quad) or a.quad <= 0:
            ap.error("--quad must be positive finite centimetres")
    os.makedirs(a.out, exist_ok=True)

    with open(a.spec, encoding="utf-8") as stream:
        spec = json.load(stream)
    files = {t["name"]: t["file"] for t in spec["textures"]}
    shaders = [x for x in a.shader.split(",") if x]
    grass_primary = [x.lower() for x in a.grass_primary.split(",") if x]
    square = [x for x in a.square.split(",") if x] or shaders[:1]
    also = [x.lower() for x in a.also.split(",") if x]
    slots = {s["pattern"].rstrip("$"): s for s in spec["slots"] if any(x in s["pattern"] for x in shaders)}
    if not slots:
        sys.exit(f"no slot of a shader matching {a.shader!r}")
    with open(a.gltf, encoding="utf-8") as stream:
        doc = json.load(stream)
    with open(os.path.join(os.path.dirname(os.path.abspath(a.gltf)), doc["buffers"][0]["uri"]), "rb") as stream:
        data = stream.read()

    # Every ground triangle with its base UVs and its lightmap page's UVs.
    tris, uv0s, uv1s, pages, blended, firsts = [], [], [], [], [], []
    page_files = []
    page_terrain = []
    gltf_dir = os.path.dirname(os.path.abspath(a.gltf))
    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            gltf_mat = doc["materials"][prim["material"]]
            slot = slots.get(gltf_mat["name"].lower())
            if not slot:
                continue
            tex = slot["material"]["textures"]
            leaf = lambda k: files[tex[k].rsplit(".", 1)[-1]] if k in tex else None
            terrain_cfg = extract_terrain_config(slot, files, gltf_mat=gltf_mat, base_dir=gltf_dir)
            is_blended = (slot["material"].get("scalars") or {}).get("Type", 0) > 0.5 or terrain_cfg is not None
            # The last element: this slot's alpha is grass where CE's is sand.
            primary = str(tex.get("Primary", "")).lower()
            flipped = bool(grass_primary) and any(g in primary for g in grass_primary) \
                and (slot["material"].get("scalars") or {}).get("Type", 0) > 0.5
            terrain_sig = (
                (terrain_cfg["on"], terrain_cfg["tint"], tuple(
                    (l["base_file"], l["base_scale"], l["detail_file"], l["detail_scale"], l["grass_hint"])
                    for l in terrain_cfg["layers"]
                ))
                if terrain_cfg is not None else None
            )
            key = tuple(leaf(k) for k in BAKED) + (flipped, terrain_sig)
            if key not in page_files:
                page_files.append(key)
                page_terrain.append(terrain_cfg)
            pos = read_accessor(doc, data, prim["attributes"]["POSITION"]).astype(np.float64)
            pos = np.stack([pos[:, 0] * 100.0, pos[:, 2] * 100.0, pos[:, 1] * 100.0], 1) + off
            uv0 = read_accessor(doc, data, prim["attributes"]["TEXCOORD_0"]).astype(np.float64)
            uv1 = (read_accessor(doc, data, prim["attributes"]["TEXCOORD_1"]).astype(np.float64)
                   if "TEXCOORD_1" in prim["attributes"] else uv0)
            idx = read_accessor(doc, data, prim["indices"]).reshape(-1, 3)
            tris.append(pos[idx])
            uv0s.append(uv0[idx])
            uv1s.append(uv1[idx])
            pages.append(np.full(len(idx), page_files.index(key)))
            # A blended shader picks sand or grass by its base alpha; any other
            # ground (Death Island's sea floor) is plain sand.
            blended.append(np.full(len(idx), 1.0 if is_blended else 0.0))
            firsts.append(np.full(len(idx), any(x in slot["pattern"] for x in square)))
    tris, uv0s, uv1s, pages, blended, firsts = map(np.concatenate, (tris, uv0s, uv1s, pages, blended, firsts))
    if a.min_z is not None:
        # Ground wholly under `min_z` stays CE's: Gephyrophobia's snow shader
        # also floors its chasm 1.1 km down, and the landscape (the lowest
        # layer, raster) lay down there under the rim, cutting the rim's
        # snow away to a hole over the fog (2026-10-16).
        keep = tris[..., 2].max(1) >= a.min_z
        print(f"min-z: {int((~keep).sum())} ground triangle(s) under {a.min_z / 100:g} m left to CE")
        tris, uv0s, uv1s, pages, blended, firsts = (v[keep] for v in (tris, uv0s, uv1s, pages, blended, firsts))
    # The square around the first shader's ground (the sea floor runs on for
    # kilometres; the rest of it stays the mesh's).
    lo, hi = tris[firsts][..., :2].reshape(-1, 2).min(0), tris[firsts][..., :2].reshape(-1, 2).max(0)
    zone = load_zone(a.zone) if a.zone else None
    if zone:
        # Over all the land and its wading zone (sea_zone.py), out to the
        # deep water past it: Yoyorast's walkways ran on past the island's
        # ground, over the sea floor's square, and its shallows showed deep.
        r, m = zone["meta"]["land_rect"], (zone["meta"]["wade"] + ZONE_MARGIN) * 100.0
        lo, hi = np.minimum(lo, [r[0] - m, r[1] - m]), np.maximum(hi, [r[2] + m, r[3] + m])
    span = (hi - lo).max()
    comps = a.components or math.ceil(span / (QUADS * a.quad))
    side = comps * QUADS * a.quad
    origin = (lo + hi) / 2 - side / 2
    size = comps * QUADS + 1
    if master:
        origin, side, comps, size = (master[k] for k in ("origin", "side", "components", "size"))
    print(f"{len(tris)} ground triangle(s) over {len(page_files)} lightmap page(s); "
          f"{comps} x {comps} components, {side / 100:.0f} m a side from {origin.round(1).tolist()}")

    # Direct terrain bypasses the mesh-derived cliff cuts, settling and lift.
    # The mesh remains a material/UV source and a measured comparison only.
    z_scale = 100.0
    if master:
        zf = master["heights_cm"].copy()
        z = zf - a.lift
        ground = np.ones_like(z, dtype=bool)
        cliff = np.zeros_like(ground)
        cut = np.zeros_like(ground)
        mesh_z, _ = raster(tris, origin, a.quad, size, [])
        master["report"]["coarse_mesh_comparison"] = coarse_mesh_comparison(z, mesh_z)
        zc = 0.0  # Replaced by the unclipped encoder after the material bake.
    else:
        # Heights.
        z, _ = raster(tris, origin, a.quad, size, [])
        ground = np.isfinite(z)
        # Off the ground the landscape is a hole: its heights matter only for the
        # half-drawn quads along a hole's edge and for distant LODs. A vertex
        # beside the ground takes its ground neighbours' mean, so an edge quad
        # stays level with the ground (sunk, it opened a crack under the cliff
        # mesh); further out, the ground's heights diffused.
        zf = fill(np.nan_to_num(z)[..., None], ground)[..., 0]
        zg = np.pad(np.where(ground, z, 0.0), 1)
        ng = np.pad(ground.astype(float), 1)
        sums = sum(zg[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx] for dy in (-1, 0, 1) for dx in (-1, 0, 1))
        counts = sum(ng[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx] for dy in (-1, 0, 1) for dx in (-1, 0, 1))
        ring = ~ground & (counts > 0)
        zf = np.where(ground, z, np.where(ring, sums / np.maximum(counts, 1), zf)) + a.lift
        if a.sea is not None:
            apron = None
            if zone and zone.get("apron") is not None and a.apron_shelf:
                apron = (zone_dist(zone, origin, a.quad, size, "apron"), a.apron_shelf)
            zf = seabed(zf, a.sea, a.quad, a.shelf, zone_dist(zone, origin, a.quad, size) if zone else None, apron)
        lowest = np.where(ground, z, np.inf)
        highest = np.where(ground, z, -np.inf)
        pl, ph = np.pad(lowest, 1, constant_values=np.inf), np.pad(highest, 1, constant_values=-np.inf)
        n_lo = np.minimum.reduce([pl[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx]
                                  for dy in (-1, 0, 1) for dx in (-1, 0, 1) if dy or dx])
        n_hi = np.maximum.reduce([ph[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx]
                                  for dy in (-1, 0, 1) for dx in (-1, 0, 1) if dy or dx])
        step = STEP * 100.0
        cliff = ground & ((z - n_lo > step) | (n_hi - z > step))
        # Where two layers of ground overlap (a plateau's grass over the beach
        # below), the landscape can be only one: it is cut, and the mesh keeps
        # both (cut there, the mesh lost the upper one and a ridge top opened).
        ztop, _ = raster(tris, origin, a.quad, size, [], highest=True)
        layered = ground & (ztop - z > 100.0)
        cliff |= layered
        # Where the ground just ends (a plateau's edge over a wall with no beach
        # at its foot), the landscape stops a vertex short too: its last quad,
        # half drawn level towards the hole, stuck out past the wall as a lip.
        # The mesh draws the edge as CE has it.
        grow = cliff | ~ground
        pc = np.pad(grow, 1)
        cut = ~ground | np.logical_or.reduce([pc[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx]
                                             for dy in (-1, 0, 1) for dx in (-1, 0, 1)])
        # The actor's z: the ground's middle height, rounded to the metre. A
        # height is 16 bits, +-256 m about it at z scale 100 (Yoyorast's ground
        # lies at -258 m, which clipped at a fixed 0).
        zc = float(np.round((np.nanmin(z) + np.nanmax(z)) / 2.0 / 100.0) * 100.0)

    # Bakes, one texel's centre at a time over the same square.
    n = a.texture
    step = side / n
    centres = origin + step / 2
    z2, (uv0g, uv1g, pg, bg) = raster(tris, centres, step, n, [uv0s, uv1s, pages[:, None, None].repeat(3, 1),
                                                               blended[:, None, None].repeat(3, 1)])
    plain = np.isfinite(z2) & (bg[..., 0] < 0.5)
    on = np.isfinite(z2)

    # Where the landscape's surface (bilinear between its vertices, a fair
    # stand-in for its two triangles a quad) rides over the ground, cut the
    # quad: the mesh is drawn there.
    fx = (np.arange(n) + 0.5) * step / a.quad
    i0 = np.clip(np.floor(fx).astype(int), 0, size - 2)
    t = (fx - i0)

    def surface():
        return (zf[i0][:, i0] * np.outer(1 - t, 1 - t) + zf[i0][:, i0 + 1] * np.outer(1 - t, t)
                + zf[i0 + 1][:, i0] * np.outer(t, 1 - t) + zf[i0 + 1][:, i0 + 1] * np.outer(t, t))

    over = np.zeros_like(on)
    if not master:
        # First the grid settles onto the ground: where its surface rides over
        # the ground (a bank's toe, a dip a metre across), the vertices around
        # come down, up to SETTLE cm. Cut there instead, the mesh drew patches
        # whose own normals read the bank flatter, dirt notches with a hard edge
        # in a grass bank (Blood Gulch, 2026-10-12). What a vertex cannot reach
        # (a real ledge) is still cut, below.
        lowered = np.zeros_like(zf)
        keep = ground & ~cut
        for _ in range(8):
            zl = surface()
            excess = np.where(on, zl - z2 - (a.lift + ABOVE * 0.5), 0.0)
            oy, ox = np.nonzero(excess > 0.5)
            if not len(oy):
                break
            need = np.zeros_like(zf)
            for dy in (0, 1):
                for dx in (0, 1):
                    np.maximum.at(need, (i0[oy] + dy, i0[ox] + dx), excess[oy, ox] * 0.6)
            need = np.where(keep, np.minimum(need, SETTLE - lowered), 0.0)
            zf -= need
            lowered += need
        print(f"settled {int((lowered > 0.5).sum())} vertices onto the ground (up to {lowered.max():.0f} cm)")
        zl = surface()
        over = on & (zl - z2 > a.lift + ABOVE)
        oy, ox = np.nonzero(over)
        for dy in (0, 1):
            for dx in (0, 1):
                cut[i0[oy] + dy, i0[ox] + dx] = True
    holes = np.where(cut, 255, 0).astype(np.uint8)
    holes.tofile(os.path.join(a.out, "holes.r8"))
    # The lift (the landscape over the mesh where they overlap) tapers to
    # nothing at a hole's edge: a vertex beside a hole sits on the ground,
    # the next half lifted, the rest lifted whole. Lifted to its edge, the
    # landscape stood 8 cm over the mesh it met, and a view along the ground
    # (a base's door, Blood Gulch, 2026-10-12) saw under it through the step.
    near = cut.copy()
    ring = []
    for _ in range(2):
        pn = np.pad(near, 1)
        grown = np.logical_or.reduce([pn[1 + dy:size + 1 + dy, 1 + dx:size + 1 + dx]
                                      for dy in (-1, 0, 1) for dx in (-1, 0, 1)])
        ring.append(grown & ~near)
        near = grown
    share = np.ones_like(zf)
    share[cut] = 0.0  # a hole's own vertices shape the half-drawn quads at its edge
    share[ring[0]] = 0.0
    share[ring[1]] = 0.5
    zh = zf - a.lift * (1.0 - share)
    if master:
        h, zc, z_scale, quantization = encode_master_heights(zh, field.metadata.get("landscape_encoding_policy"))
        master["report"]["encoding"] = quantization
        master["report"]["heights_r16_sha256"] = hashlib.sha256(h.tobytes()).hexdigest()
        master["report"]["source_grid_error"] = master_sampling_report(field, h, zc, z_scale, off[2], a.lift)
    else:
        h = np.clip(np.round(32768 + (zh - zc) * 128.0 / 100.0), 0, 65535).astype("<u2")
    h.tofile(os.path.join(a.out, "heights.r16"))
    print(f"heights: {ground.mean() * 100:.0f}% over the ground, z {np.nanmin(z) / 100:.1f}..{np.nanmax(z) / 100:.1f} m, "
          f"lift tapered over {int(ring[0].sum() + ring[1].sum())} vertices by the holes")
    # The same mask as a texture, a texel a vertex: the terrain mesh's
    # ground slots draw only where it is cut (the masked CE master's LandCut).
    Image.fromarray(holes, "L").convert("RGBA").save(os.path.join(a.out, "landmask.png"))
    print(f"holes: {cut.mean() * 100:.0f}% of the vertices ({cliff.sum()} on cliffs or layered ground, "
          f"{over.sum()} texel(s) where the grid rode over the ground)")
    if master:
        xx, yy = np.meshgrid(centres[0] + np.arange(n) * step, centres[1] + np.arange(n) * step)
        edge_heights = field.sample((xx - off[0]) / 100.0, -(yy - off[1]) / 100.0) * 100.0 + off[2]
        edge_range = edge_bake(tris, centres, step, n, edge_heights, np.ones_like(on), a.out,
                               z_high=edge_heights)
    else:
        edge_range = edge_bake(tris, centres, step, n, z2, on, a.out)
    pg = np.round(pg[..., 0]).astype(int)
    images = {}
    written = {}
    def cached_image(path):
        if path not in images:
            images[path] = load_image(path)
        return images[path]

    for k, name in enumerate(BAKED):
        out = np.zeros((n, n, 4), np.float32)
        for pi, key in enumerate(page_files):
            f = key[k]
            if not f:
                continue
            img = cached_image(f)
            sel = on & (pg == pi)
            if sel.any():
                uv_sel = (uv0g if name == "Base" else uv1g)[sel]
                t_cfg = page_terrain[pi] if name == "Base" else None
                if t_cfg is not None:
                    splat = sample(img, uv_sel)
                    out[sel] = composite_terrain_base(splat, uv_sel, t_cfg, cached_image)
                else:
                    out[sel] = sample(img, uv_sel)
                    if name == "Base" and key[4]:
                        flip = out[sel]
                        flip[:, 3] = 255.0 - flip[:, 3]
                        out[sel] = flip
        if name == "Base" and not a.real_base:
            # Plain sand: alpha 1 (sand), and a grey that tints nothing
            # (M_CE_LandscapePBR's CE colour is relative to 0.25 linear).
            # With --real-base CE's own colour stays (the masters' ice reads
            # it: Ice Fields' pond is painted into its ground's base map).
            out[plain] = [136.0, 136.0, 136.0, 255.0]
        if master and name == "Base" and "road" in field.masks:
            # The final master, rather than old CE UV paint, owns the meadow
            # and route distribution. Coordinates match direct height import.
            mx, my = (xx - off[0]) / 100.0, -(yy - off[1]) / 100.0
            bare = np.maximum(field.sample_mask("road", mx, my), field.sample_mask("water", mx, my))
            bare = np.maximum(bare, field.sample_mask("shore", mx, my) * 0.85)
            out[..., :3] = 136.0
            out[..., 3] = np.clip(bare, 0, 1) * 255.0
        out = fill(out, on, iterations=40)
        file = name.lower() + ".png"
        Image.fromarray(np.clip(np.round(out), 0, 255).astype(np.uint8), "RGBA").save(os.path.join(a.out, file))
        written[name] = file
    rep = next(k for k in slots if shaders[0] in k)
    # The slot's own material, its page textures swapped for the bakes (and
    # their rectangle): the landscape draws with the master itself, and the
    # loader sets these at runtime. (A cooked material instance would have
    # to be retargeted to the game's layout like the world; the master
    # needs nothing.)
    material = dict(slots[rep]["material"])
    material["textures"] = {k: v for k, v in (material.get("textures") or {}).items() if k not in BAKED}
    material["textures"].update({k: f"{FOLDER}/T_Land{k}.T_Land{k}" for k in written})
    # The bake resolved the base map's UVs: CE's own transform of them (a
    # constant -1 in v on Death Island's beach, which a repeating map never
    # shows) would push the clamped bake onto its edge row.
    material["vectors"] = {k: v for k, v in (material.get("vectors") or {}).items()
                           if k not in ("BaseXform", "BaseUAnim", "BaseVAnim", "BaseRAnim", "BaseMisc")}
    material["vectors"]["LandRect"] = [float(origin[0]), float(origin[1]), side, side]
    doc_out = {
        "shader": a.shader, "slot": rep,
        "location": [float(origin[0]), float(origin[1]), zc],
        "scale": [a.quad, a.quad, z_scale],
        "components": comps, "sections": 1, "quads": QUADS,
        "heights": "heights.r16", "holes": "holes.r8", "size": size,
        "rect": [float(origin[0]), float(origin[1]), side, side],
        "textures": written, "lift": a.lift,
        "material": material,
        # The mesh slots of this ground (by their base map) give way to the
        # landscape bar its holes: the loader draws them with the masked
        # master, LandCut on.
        "cut": {"base": slots[rep]["material"]["textures"].get("Base"),
                "bases": sorted({sl["material"]["textures"]["Base"] for sl in slots.values()
                                 if "Base" in sl["material"].get("textures", {})}),
                # The terrain mesh's slots of this ground exactly (a glTF
                # material's slot is its index + 1, slot 0 the donor's): a base
                # map can be shared, and Ice Fields' ice caves, on its ground's,
                # took the sunlit snow (2026-10-13).
                # With them the slots of --also: ground the landscape leaves to
                # the mesh, in its look (CE drew Ice Fields' ice patches with its
                # ground's base map and lightmap; in CE's own shader beside the
                # landscape's snow they drew a hard seam, 2026-10-13).
                "slots": sorted(i + 1 for i, mt in enumerate(doc["materials"])
                                if mt.get("name", "").lower() in slots
                                or any(x in mt.get("name", "").lower() for x in also)),
                "mask": f"{FOLDER}/T_LandMask.T_LandMask", "size": size,
                # The mesh draws wherever a hole reaches at all: the landscape
                # cuts its own edge another way (its visibility layer), and
                # at the masters' 0.25 the two left slivers of sky between
                # them. Overlapping, the landscape rides 8 cm (--lift) above.
                "edge": 0.02,
                "rect": [float(origin[0]), float(origin[1]), side, side]},
        "masks": {"LandMask": "landmask.png", "LandEdge": "edge.png"},
        # The cliffs in the game's rock (M_CE_CliffPBR, the loader's
        # Land.cliffs): every slot whose primary detail map is a cliff's;
        # with --cliff-shaders, also cliff.slots, the terrain's slots of
        # those shaders exactly (glTF material + 1), which the loader then
        # matches instead of the detail maps.
        "cliff": {"details": sorted({sl["material"]["textures"]["Primary"].rsplit(".", 1)[-1]
                                     for sl in spec["slots"]
                                     if "detail_cliff" in sl["material"].get("textures", {}).get("Primary", "")
                                     and "Lightmap" in sl["material"].get("textures", {})}),
                  # Megascans jagged rock at 5 m and 14 m (rough rock read as a
                  # rubble wall at any scale; Jagged_Rock and the 8K shale drew
                  # far cliffs black);
                  # CE's own colour leading (look.y 0.85, at 1.4x: at 2.6x the
                  # rock went gold) under a brown tint, as the original's
                  # streaky brown walls; the fill
                  # is the sand's bounce, which this sky light alone lacks.
                  "rock_a": {"d": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_D",
                             "n": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_N",
                             "o": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_ORHG"},
                  "rock_b": {"d": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_D",
                             "n": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_N",
                             "o": "Rock_Jagged_udemcebew/T_Rock_Jagged_udemcebew_NSVT_ORHG"},
                  "tiles": [500, 1400, 2500, 4], "mix": [0.6, 1.6, 1.4, 1.0], "look": [2.2, 0.85, 0.3, 1.5], "far": [2500, 9000, 0.6, 0],
                  # CE's light colour at 0.5: some of the dusk's purple shade
                  # and warm sun, as on CE's own surfaces beside the rock.
                  "ce_tint": [0.5, 0, 0, 0],
                  "tint": [0.8, 0.66, 0.56, 1.0], "rough": [0.6, 1.0, 0, 0], "fill": [1.0, 0.8, 0.62, 1.0],
                  # Under the lip a ragged turf rim to 35 cm, no earth band (the
                  # damp soil drew black lines along every lip), stains 7 m down;
                  # at the foot only the contact shade over 1.5 m (the banked
                  # sand, foot.w, painted whole leaning walls pale).
                  "drape": [35, 35, 700, 1.0], "foot": [35, 150, 0.45, 0.0]},
        # The B30 ground (M_CE_LandscapePBR, the loader's Land.pbr): the base
        # bake says where grass grows, over the same rectangle.
        "pbr": {"base": f"{FOLDER}/T_LandBase.T_LandBase", "lightmap": f"{FOLDER}/T_LandLightmap.T_LandLightmap",
                "rect": [float(origin[0]), float(origin[1]), side, side],
                # Tuned on Death Island's dusk (2026-10-11): normals, grain
                # contrast, CE shade as occlusion, second sand; ripples to 12 m
                # over the sea (at 5 m most of the beach was flat grain; B30's
                # ripples run up it).
                # Colours matched to the original map side by side
                # (2026-10-11): sand a cool grey tint (the Megascans sand is
                # peach under the warmed light; CE's is grey beige), the grass
                # a deeper green, CE's own colour at 0.4 (mix: its grey sand and darker
                # patches from afar).
                "look": [5.0, 2.6, 0.6, 0.7], "sand_tint": [0.66, 0.74, 0.78, 1.0], "sea": [1200, 80],
                # A damp band 80 cm up from the sea, darker and a little glossy
                # (B30's waterline; 40 cm and gloss 0.35 read as a foil strip).
                "wet": [0.55, 0.55, 0, 0],
                "mix": [0.35, 0.65, 0.4, 0.25],
                # B30's ground grass ships desaturated, for its material to tint.
                "grass_tint": [0.34, 0.62, 0.2, 1.0],
                # Parallax: the sand's relief and the footprints 4 cm deep,
                # out to 25 m, 14 ray steps (Death Island at 4K: +0.2 ms GPU).
                "parallax": [4.0, 4.0, 2500, 14],
                # Where walls and ground meet (edge_bake): the ground and cliff
                # masters read it over the landscape's rectangle, its heights
                # over `range` (cm); edge_look: grass worn at a lip, earth tint
                # there, shade at a foot.
                "edge": {"texture": f"{FOLDER}/T_LandEdge.T_LandEdge", "range": edge_range,
                         "rect": [float(origin[0]), float(origin[1]), side, side]},
                "edge_look": [0.8, 0.5, 0.45],
                # Banks steeper than about 23 degrees turn grass, all grass by
                # 37 (CE's split drew stripes down them; the original is green);
                # the cliffs' fill at a quarter on flat ground (a cliff's shadow
                # on the sand was CE's deep blue sky alone, a navy band).
                "slope": [0.92, 0.8, 1.0, 0.25],
                # Far sand: drifts of the sand 9 times larger, its normal
                # taking over from 15 to 60 m.
                "macro": [0.6, 1500, 6000, 9],
                # Earth inland (2026-10-12): the sand gives way to packed
                # earth from 3 to 9 m over the sea, its edge wandering 4 m;
                # sandy gravel where the two meet and in a quarter of the
                # earth, gravel in patches 18 m across; a map with no sea is
                # earth throughout.
                "inland": [300, 900, 400, 1.0], "dirt": [0.8, 0.35, 1800, 0.25],
                "dirt_tint": [0.85, 0.8, 0.72, 1.0],
                # The level's sun and sky light, scaled and tinted (the loader,
                # as it reads the level file): a stronger sun, both a touch
                # warm against the purple dusk sky (which turned the sand
                # mauve); warmer, everything went gold beside the original.
                # Distance haze (the loader's environment.haze): a height fog
                # from 25 m, cut off at 800 m (the sky mesh). Its colour is
                # exposed by the light scale, so at 1/200 of a CE colour this
                # one darkens more than it tints; the converted maps take
                # their own CE fog instead (upgrade_ce_map.ce_haze).
                "haze": {"density": 0.02, "falloff": 0.08, "start": 2500, "cutoff": 80000,
                         "max_opacity": 0.7, "color": [0.00168, 0.00192, 0.00248]},
                "light": {"sun": {"scale": 1.5, "tint": [1.0, 1.0, 0.92]},
                          "sky": {"scale": 1.0, "tint": [1.0, 0.95, 0.85]}}},
    }
    if master:
        doc_out["heightfield"] = master["report"]
        with open(os.path.join(a.out, "heightfield.receipt.json"), "w", encoding="utf-8") as stream:
            json.dump(master["report"], stream, indent=2, allow_nan=False)
    cliff_shaders = [x.lower() for x in a.cliff_shaders.split(",") if x]
    if cliff_shaders:
        doc_out["cliff"]["slots"] = sorted(i + 1 for i, mt in enumerate(doc["materials"])
                                           if any(x in mt.get("name", "").lower() for x in cliff_shaders)
                                           and "__lmobj" not in mt.get("name", "").lower())
    # The map's own look over the defaults (tuned on Death Island's dusk).
    look_key = a.look.strip().upper() if a.look else a.name
    for section, fields in MAP_LOOKS.get(look_key, {}).items():
        doc_out[section].update(fields)
    if a.geology:
        from alpine_geology import apply_to_bake
        apply_to_bake(a.out, doc_out, a.geology, field.manifest_sha256)
    if a.surface_detail:
        from alpine_surface import apply_to_bake
        apply_to_bake(a.out, doc_out, a.surface_detail)
    if a.ecology:
        from alpine_ecology import apply_to_bake
        apply_to_bake(a.out, doc_out, a.ecology, field.manifest_sha256)
    with open(os.path.join(a.out, "landscape.json"), "w", encoding="utf-8") as stream:
        json.dump(doc_out, stream, indent=1, allow_nan=False)
    print(f"bakes {n} x {n} ({step:.0f} cm a texel), {on.mean() * 100:.0f}% on the ground -> {a.out}")


if __name__ == "__main__":
    main()
