#!/usr/bin/env python3
"""Describe a staged CE map's materials for the Unreal project to build.

    ce_material_spec.py <staging dir> <map name> <spec.json> [scene.gltf ...] [--code CODE]
                        [--bake DIR] [--lightmaps DIR] [--prop-plan FILE]
                        [--surface-library JSON] [--authored-extra-gltf FILE]

With --lightmaps, a lightmap page is taken from that directory (`mjolnir
level lightmaps`: the shipped page's name at a multiple of its size) when it
is there, and from the staging otherwise.

With --code, the map's packages go under /Game/MJOLNIR/Maps/<CODE> and cook
into a chunk of their own (`cook_chunk`), which a map pack ships as
MJOLNIRCOOK-<CODE> (docs/map_distribution.md); a code is unique on the hub,
so two packs never claim the same package. Without it, the older
/Game/MJOLNIR/Levels/<map name>, cooked with the shared chunk 988.

Reads the halo2ue staging (materials.json, textures/, and bsp/bsp_0.gltf or
the scene tools/level/merge_ce_scene.py made from it, scenery and sky
included) and
writes the spec unreal/MJOLNIRMaterials/Scripts/build_ce_level.py consumes (every bitmap
a surface samples, lightmap pages included, to import and cook), and one
material per glTF material, i.e. per (shader, lightmap page), since the page
is a texture parameter. Each is a parent - one of the masters
Scripts/build_ce_materials.py makes - and the parameters that carry the CE
shader's fields over one to one (docs/ce_map_conversion.md, "Materials").
They are not cooked as instances (the fork's material instance serialization
differs from stock): the level loader makes each a dynamic instance.

Bitmaps import from the DDS halo2ue-export writes beside each PNG when there
is one: it holds the bitmap's own mip chain, and CE's detail maps fade their
smaller levels to neutral grey, which a regenerated chain would not.

The spec also lists the mesh slots in slot order: `{"name": <slot name>,
"pattern": "<gltf material>$", "material": <runtime material>}`, for
mesh_rewrite's --material and the level file.

`--authored-extra-gltf` adds a separate native render-only mesh's slots from
its explicit authored `extras.halo.tag_path` values. It requires the surface
library and never substitutes guessed CE shader data for an unknown tag.
"""
import copy
import glob
import json
import math
import os
import re
import struct
import sys

CE = "/Game/MJOLNIR/CE"

# The baked corners' strength (lightmap_bake's ambient occlusion, a power on
# the lightmap: 0 none, 1 as traced). Blood Gulch was approved at 2.5 and
# found a little dark across the maps (2026-10-04); with lightmap_bake's knee
# and curve (2026-10-06), 2.0 turned Blood Gulch's base interiors black at
# the wall foot, and 1.4 was chosen there.
BAKE_AO = 1.4

# shader_transparent_* framebuffer blend functions: alpha blend, multiply,
# double multiply, add, subtract, component min, component max, alpha-multiply
# add. Unreal has no subtract/min/max blend; those fall back to alpha blending.
BLEND_PARENTS = {0: "Alpha", 1: "Mul", 2: "Mul", 3: "Add", 4: "Alpha", 5: "Alpha", 6: "Alpha", 7: "Add"}


WU_TO_CM = 304.8


def write_cube_dds(path, faces):
    """An uncompressed BGRA8 cube map DDS from six face PNGs in D3D face order
    (+X, -X, +Y, -Y, +Z, -Z), the order CE's cube map data uses. Unreal
    imports it as a TextureCube."""
    from PIL import Image
    imgs = [Image.open(f).convert("RGBA") for f in faces]
    size = imgs[0].size[0]
    # 128 bytes (mcc_tags.write_bitmap): 12 more bytes of padding shifted
    # every face 3 texels, the next face's first texels showing at its end.
    header = struct.pack(
        "<4sIIIIIII44sIIIIIIIIIIIII",
        b"DDS ", 124, 0x1007, size, size, size * 4, 0, 0, bytes(44),
        32, 0x41, 0, 32, 0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000,
        0x1008, 0xFE00, 0, 0, 0)
    assert len(header) == 128
    with open(path, "wb") as f:
        f.write(header)
        for im in imgs:
            r, g, b, a = im.resize((size, size)).split()
            f.write(Image.merge("RGBA", (b, g, r, a)).tobytes())


def sky_fog(staging):
    """The map's atmospheric fog as material parameters (cm), or {}: the
    scenario sky's outdoor fog, or sky 0's indoor fog where no cluster draws
    a sky (ce_fog.py's fog.json), as CE fogs those (Chill Out)."""
    try:
        with open(os.path.join(staging, "fog.json"), encoding="utf-8") as _fh:
            cefog = json.load(_fh)
    except (OSError, ValueError):
        cefog = {}
    indoor = cefog.get("indoor_fog")
    if cefog.get("sky_clusters") == 0 and indoor:
        if indoor.get("max_density", 0) <= 0:
            return {}
        return {"scalars": {"FogDensity": indoor["max_density"],
                            "FogStart": indoor["start_distance"] * WU_TO_CM,
                            "FogOpaque": indoor["opaque_distance"] * WU_TO_CM},
                "vectors": {"FogColor": list(indoor["color"]) + [1.0]}}
    try:
        with open(os.path.join(staging, "placement.json"), encoding="utf-8") as _fh:
            placement = json.load(_fh)
    except FileNotFoundError:
        return {}
    for e in placement.get("entries", []):
        fog = e.get("outdoor_fog") if e.get("kind") == "sky" else None
        if fog and fog.get("max_density", 0) > 0:
            return {"scalars": {"FogDensity": fog["max_density"],
                                "FogStart": fog["start_distance"] * WU_TO_CM,
                                "FogOpaque": fog["opaque_distance"] * WU_TO_CM},
                    "vectors": {"FogColor": list(fog["color"]) + [1.0]},
                    # Halo 3's atmosphere fogs the sky object as any other
                    # (its dome is a plain lit grey the scattering colours);
                    # CE's fog leaves the sky out.
                    "fogs_sky": bool(fog.get("fogs_sky")),
                    "sky_density": fog.get("sky_density", fog["max_density"])}
    return {}


def h3_atmosphere_vectors(staging, index, delta):
    """A Halo 3 atmosphere setting (the sky entry's `h3_atmospheres`, by its
    index in the `skya` tag) as the masters' H3Atm0..6 (H3_ATMOSPHERE in
    build_ce_materials.py), or None: no such setting, one turned off, or
    one whose sun is the sky model's light (not read).

    The engine's constants, with the sun's direction in Unreal's axes, the
    sea level moved with the map and the scattered light at the frame's
    scale: a surface of albedo a under irradiance E has radiance a E / pi
    in Halo 3 and is drawn at 0.6 a E here (the light pages' exposure), so a
    unit of radiance is 0.6 pi."""
    try:
        with open(os.path.join(staging, "placement.json"), encoding="utf-8") as _fh:
            placement = json.load(_fh)
    except FileNotFoundError:
        return None
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None)
    settings = (sky or {}).get("h3_atmospheres") or []
    if not isinstance(index, int) or not 0 <= index < len(settings):
        return None
    s = settings[index]
    if not s.get("on") or not s.get("sun_colour"):
        return None
    g = s["sun_phase"]
    total = [r + m for r, m in zip(s["rayleigh"], s["mie"])]
    if min(total) <= 1e-9:
        return None
    gain = 0.6 * math.pi
    d = s["sun_direction"]
    return {
        "H3Atm0": [d[0], -d[1], d[2], s["distance_bias"]],
        "H3Atm1": [gain * c / t for c, t in zip(s["sun_colour"], total)] + [s["max_thickness"]],
        "H3Atm2": list(s["rayleigh"]) + [1.0 + g],
        "H3Atm3": list(s["mie"]) + [s["sea_level"] + delta[2]],
        "H3Atm4": list(s["rayleigh_colour"]) + [s["rayleigh_height"]],
        "H3Atm5": [c * (1.0 - g * g) for c in s["mie_colour"]] + [s["mie_height"]],
        "H3Atm6": [2.0 * g, WU_TO_CM, 0.0, 1.0],
    }


def fog_regions(staging):
    """Material region indices shared with split_planar_fog. The first
    plane stays the default for scenes without an explicit region."""
    try:
        with open(os.path.join(staging, "fog.json"), encoding="utf-8") as _fh:
            doc = json.load(_fh)
    except FileNotFoundError:
        return []
    return (doc.get("planes") or []) + (doc.get("volumes") or [])


def fog_parameters(p, delta):
    """Surface fog in Unreal centimetres. A zero normal gives both
    surface and eye full depth everywhere, leaving only distance fade."""
    if "plane" in p:
        i, j, k, d = p["plane"]
        n = [i, -j, k]
        p0 = [(i * d + delta[0]) * WU_TO_CM, -(j * d + delta[1]) * WU_TO_CM, (k * d + delta[2]) * WU_TO_CM]
        plane = n + [sum(a * b for a, b in zip(n, p0))]
    else:
        plane = [0.0, 0.0, 0.0, max(1.0, p["opaque_depth"] * WU_TO_CM)]
    return {"PlanarFogPlane": plane,
            "PlanarFogColor": list(p["color"]) + [1.0],
            "PlanarFogParams": [p["max_density"], max(p["opaque_distance"], 1e-3) * WU_TO_CM,
                                max(p["opaque_depth"], 1e-3) * WU_TO_CM, 1.0]}


def master(name):
    return f"{CE}/{name}.{name}"


def asset_name(prefix, stem):
    """A package-safe asset name. A trailing `_<digits>` is how Unreal writes
    an FName's instance number, so `T_x_1` is stored as `T_x` number 2, and
    the game's package lookup does not find such a package by its path (every
    lightmap page past the first went missing); `_n<digits>` keeps it a plain
    name."""
    name = prefix + re.sub(r"[^A-Za-z0-9_]", "_", stem)
    return re.sub(r"_(\d+)$", r"_n\1", name)


def h2_sun_reflections(placement):
    """The sky light pictures used by both the level and its material cook."""
    sky = next((e for e in placement.get("entries", []) if e.get("kind") == "sky"), None) or {}
    transmission = 1.0 - min(1.0, max(0.0, (sky.get("sky_fog") or {}).get("density", 0.0)))
    if not transmission:
        return
    for light in sky.get("lights") or []:
        flare = light.get("lens_flare") or {}
        for part in flare.get("reflections", []):
            if not part.get("bitmap") or not part.get("scale_by_distance"):
                continue
            radius = part["radius"][-1]
            brightness = part["brightness"][-1] * transmission
            if radius > 0 and brightness > 0:
                yield light, flare, part, radius, brightness


def cook_chunk(code):
    """The cook chunk of a map's own packages: one per code, never 988 (the
    masters and their shader library) or a shipped chunk."""
    # TST has authored shaders. Published launchers recognize 9xx MJOLNIR
    # containers, so reserve an unused chunk until general chunk IDs are supported.
    if code.upper() == "TST":
        return 968
    return 10000 + int(code, 36)


# What CE samples for a bitmap a shader leaves empty: rasterizer\default 2d's
# white bitmap (#1; #0 black, #2 grey, #3 flat normal), the runtime pack's
# T_CE_White. A shader_model with a self-illumination colour and no
# multipurpose map glows over all of it: MCC's ShaderModel lights by
# saturate(light + multipurpose.g * colour), and Bungie's sirens carry only
# a colour (Yoyorast's and Wizard's drew white, 2026-10-13).
DEFAULT_WHITE = "/Game/MJOLNIR/CE/T_CE_White.T_CE_White"


def model_shader(entry, s, texture):
    """shader_model's own terms on the environment master (ModelShader): the
    multipurpose map's masks (PC order: r auxiliary, g self-illumination,
    b reflection, a change colour), the detail mask, "detail after
    reflection" (flag bit 0), the object's change colour, the animated
    self-illumination colour and the reflection's distance fade. The
    reflection's tints and brightnesses come through the shared specular and
    reflection fields."""
    model = s.get("model") or {}
    sc, vec = entry["scalars"], entry["vectors"]
    sc["ModelShader"] = 1.0
    multi = texture(model.get("multipurpose"))
    si = model.get("self_illum") or {}
    if not multi and (any(si.get("lower") or []) or any(si.get("upper") or [])):
        multi = DEFAULT_WHITE
    if multi:
        entry["textures"]["Multipurpose"] = multi
        sc["HasMulti"] = 1.0
    sc["DetailMask"] = float(model.get("detail_mask", 0))
    sc["DetailAfter"] = 1.0 if s.get("shader_flags", 0) & 1 else 0.0
    source = model.get("change_color_source", 0)
    if 1 <= source <= 4:
        sc["ModelCC"] = 1.0
        # Columns 2-5 of the object lighting page hold change colours A-D.
        sc["CCOffset"] = (1 + source) / 8.0
    lower, upper = si.get("lower") or [0, 0, 0], si.get("upper") or [0, 0, 0]
    if multi and (any(lower) or any(upper)):
        sc["HasModelSelfIllum"] = 1.0
        vec["SelfOff1"] = list(lower) + [1.0]
        vec["SelfOn1"] = list(upper) + [1.0]
        vec["SelfAnim1"] = [si.get("function", 0), si.get("period", 1.0), 0.0, 0.0]
    if model.get("reflection_cutoff"):
        # World units to centimetres, as the master's pixel depth reads.
        sc["ReflFalloff"] = model.get("reflection_falloff", 0.0) * 304.8
        sc["ReflCutoff"] = model["reflection_cutoff"] * 304.8


def environment_tag(entry, s, cls):
    """The shader_environment and shader_model fields beyond the summary
    (halo2ue's `tag`, docs/ce_map_conversion.md, "Materials"): the base UV
    transform (an environment's texture scrolling; a model's map scale and
    u, v and rotation animation), the material colour, the detail maps'
    rescale and v scale, the reflection's lightmap brightness mask and a
    model's self-illumination colour source."""
    t = s.get("tag")
    if not t:
        return
    sc, vec = entry["scalars"], entry["vectors"]
    if cls == "senv":
        # Texture scrolling: no phase, no source, base-map repeats.
        vec["BaseUAnim"] = [t.get("u_animation_function", 0), t.get("u_animation_period", 0.0), 0.0,
                            t.get("u_animation_scale", 0.0)]
        vec["BaseVAnim"] = [t.get("v_animation_function", 0), t.get("v_animation_period", 0.0), 0.0,
                            t.get("v_animation_scale", 0.0)]
        mc = t.get("material_color") or [1.0, 1.0, 1.0]
        vec["MaterialColor"] = list(mc) + [1.0]
        # Diffuse flag bit 0, "rescale detail maps": each detail scale also
        # takes the base map's size over its own, per axis.
        base = t.get("base_map") or {}
        for key, param in (("primary_detail_map", "Primary"), ("secondary_detail_map", "Secondary"),
                           ("micro_detail_map", "Micro")):
            det = t.get(key) or {}
            if t.get("diffuse_flags", 0) & 1 and base.get("width") and det.get("width"):
                u = base["width"] / det["width"]
                v = base["height"] / det["height"]
                sc[f"{param}Scale"] = sc.get(f"{param}Scale", 1.0) * u
                sc[f"{param}Aspect"] = v / u
        # Reflections dim in dark lightmap areas below this scale.
        lbs = t.get("lightmap_brightness_scale", 1.0)
        if 0.0 <= lbs < 1.0:
            sc["LightmapReflScale"] = lbs
    elif cls == "soso":
        vec["BaseXform"] = [t.get("map_u_scale") or 1.0, t.get("map_v_scale") or 1.0, 0.0, 0.0]
        for axis, key in (("U", "u"), ("V", "v"), ("R", "rotation")):
            vec[f"Base{axis}Anim"] = [t.get(f"{key}_animation_function", 0), t.get(f"{key}_animation_period", 0.0),
                                      t.get(f"{key}_animation_phase", 0.0), t.get(f"{key}_animation_scale", 0.0)]
        centre = t.get("rotation_animation_center") or [0.0, 0.0]
        vec["BaseMisc"] = [0.0, centre[0], centre[1], 0.0]
        if t.get("detail_map_v_scale"):
            sc["PrimaryAspect"] = t["detail_map_v_scale"]
        # The self-illumination colour takes a change colour (A-D).
        source = t.get("self_illumination_color_source", 0)
        if 1 <= source <= 4 and sc.get("HasModelSelfIllum"):
            sc["SICCOffset"] = (1 + source) / 8.0
            sc["HasSICC"] = 1.0


def glass(entry, s, texture, cube, halo):
    """shader_transparent_glass (docs/ce_map_conversion.md, "Glass"): the pass
    this copy of the surface draws (merge_ce_scene.py `extra_passes`): tint
    (multiply), reflection (add), or the surface itself, the diffuse pass
    (alpha blend; nothing when the shader has no diffuse or detail map).
    Flag bit 2 (two-sided) picks the master variant."""
    t = s["tag"]
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    flags = t.get("flags", 0)
    # Halo 2 glass defaults to two-sided. On a sheet with authored backs
    # that would blend both the diffuse and reflection passes twice.
    if s.get("h2_template") and halo.get("has_back_faces"):
        flags &= ~4
    side = "TwoSided" if flags & 4 else ""
    pas = halo.get("pass")
    if pas == "tint":
        entry["parent"] = master(f"M_CE_GlassTint{side}")
        tm = texture((t.get("background_tint_map") or {}).get("file"))
        if tm:
            tex["TintMap"] = tm
        sc["TintScale"] = t.get("background_tint_map_scale") or 1.0
        vec["TintColor"] = list(t.get("background_tint_color") or [1, 1, 1]) + [1.0]
        return
    if pas == "reflection":
        entry["parent"] = master(f"M_CE_GlassReflection{side}")
        cube_map = cube((t.get("reflection_map") or {}).get("faces"))
        if cube_map:
            tex["ReflectionCube"] = cube_map
        bump = texture((t.get("bump_map") or {}).get("file"))
        if bump:
            tex["Bump"] = bump
            sc["HasBump"] = 1.0
        sc["BumpScale"] = t.get("bump_map_scale") or 1.0
        sc["GlassFlags"] = float(flags)
        # A bumped cube map draws flat without a bump map, or when the bump
        # map is a specular mask; a dynamic mirror (2) has no mirror here.
        rtype = t.get("reflection_type", 0)
        sc["ReflectionType"] = 0.0 if rtype == 0 and bump and not flags & 8 else 1.0
        sc["PerpBrightness"] = t.get("perpendicular_brightness", 0.0)
        sc["ParaBrightness"] = t.get("parallel_brightness", 0.0)
        vec["PerpTint"] = list(t.get("perpendicular_tint_color") or [1, 1, 1]) + [1.0]
        vec["ParaTint"] = list(t.get("parallel_tint_color") or [1, 1, 1]) + [1.0]
        # A Halo 3 level cube (blam-cache shader.rs glass): the reflection
        # weighted by the light page under it, as Halo 3 weights it.
        lm = texture(halo.get("lightmap_texture"), lightmap=True) if t.get("reflection_lit") else None
        if lm:
            tex["Lightmap"] = lm
            sc["ReflectionLit"] = 1.0
            if halo.get("lightmap_gain"):
                sc["LightmapGain"] = float(halo["lightmap_gain"])
        return
    diffuse = texture((t.get("diffuse_map") or {}).get("file"))
    detail = texture((t.get("diffuse_detail_map") or {}).get("file"))
    if not diffuse and not detail:
        entry["parent"] = master(f"M_CE_TransparentAdd{side}")
        vec["Tint"] = [0.0, 0.0, 0.0, 1.0]
        return
    entry["parent"] = master(f"M_CE_GlassDiffuse{side}")
    if diffuse:
        tex["Diffuse"] = diffuse
    if detail:
        tex["Detail"] = detail
    sc["DiffuseScale"] = t.get("diffuse_map_scale") or 1.0
    sc["DetailScale"] = t.get("diffuse_detail_map_scale") or 1.0
    si = s.get("self_illum") or {}
    si_tex = texture(si.get("map"))
    if si_tex:
        tex["SelfIllum"] = si_tex
        sc["HasSelfIllum"] = 1.0
        sc["SelfIllumScale"] = float(si.get("map_scale") or 1.0)
    lm = texture(halo.get("lightmap_texture"), lightmap=True)
    if lm:
        tex["Lightmap"] = lm
        sc["HasLightmap"] = 1.0
        # A Halo 3 page sits under white (blam-cache lighting::PAGE_HEADROOM);
        # this master reads it raw, so it multiplies that back.
        if halo.get("lightmap_gain"):
            sc["LightmapGain"] = float(halo["lightmap_gain"])


def water(entry, s, texture, cube, halo, sky_env_cube=None, sky_sun=None, sky_tint=None):
    """shader_transparent_water (CE) and Halo 3 `rmw` (`h3_water`):
    - Halo 3 non-sky water carrying `h3_water` uses `M_CE_H3Water`: depth
      absorption (`water_murkiness`, `water_diffuse`, `watercolor_texture`),
      smooth bank alpha (`bankalpha_depth`), dual scrolling wave ripples
      (`wave_slope_array`), Fresnel sky/cubemap reflection, sunspot highlights,
      and shoreline/chop foam (`foam_texture`, `foam_texture_detail`).
    - CE / Halo 2 water (and sky water) keeps `M_CE_Water` / `M_CE_WaterSky` /
      `M_CE_WaterBackground` unchanged."""
    t = s.get("tag") or {}
    w = s.get("water") or {}
    h3w = s.get("h3_water")
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    flags = t.get("flags", w.get("flags", 0))
    base = texture((t.get("base_map") or {}).get("file") or s.get("base_map"))
    if base:
        tex["Base"] = base
    if halo.get("pass") == "background":
        entry["parent"] = master("M_CE_WaterBackground")
        sc["WaterFlags"] = float(flags)
        return
    sky = bool(halo.get("sky"))
    if h3w and not sky:
        entry["parent"] = master("M_CE_H3Water")
        ripple = texture(h3w.get("ripple_map"))
        if ripple:
            tex["RippleMap0"] = ripple
            tex["RippleMap1"] = ripple
        if sky_env_cube:
            tex["ReflectionCube"] = sky_env_cube
            sc["CubeFlipY"] = 1.0
        else:
            faces = (t.get("reflection_map") or {}).get("faces") or (s.get("reflection") or {}).get("cube_map")
            cube_map = cube(faces)
            if cube_map:
                tex["ReflectionCube"] = cube_map
                sc["CubeFlipY"] = -1.0
            else:
                tex["ReflectionCube"] = "/Game/MJOLNIR/CE/T_CE_WhiteCube.T_CE_WhiteCube"
                sc["CubeFlipY"] = 1.0
        wc_tex = texture(h3w.get("watercolor_texture"))
        if wc_tex:
            tex["WatercolorTex"] = wc_tex
        foam_tex = texture(h3w.get("foam_texture"))
        if foam_tex:
            tex["FoamTex"] = foam_tex
        foam_det = texture(h3w.get("foam_texture_detail"))
        if foam_det:
            tex["FoamDetailTex"] = foam_det
        wd = list(h3w.get("water_diffuse") or [0.0667, 0.1137, 0.1373])[:3]
        vec["WaterDiffuse"] = [float(wd[0]), float(wd[1]), float(wd[2]), 1.0]
        # Calibrated to match Halo 3's lightmap-exposed valley floor: clear
        # shallow riverbanks transitioning smoothly into deep sapphire/teal
        # pools, sleek flowing ripples, and crisp dark-mirror Fresnel sky
        # reflections without pastel milky over-exposure.
        raw_extinct = h3w.get("refraction_extinct_distance")
        extinct_dist = float(raw_extinct) if (raw_extinct is not None and float(raw_extinct) > 0.0) else 0.0
        vec["DepthParams"] = [
            float(h3w.get("water_murkiness", 3.0)) * 0.72,
            max(float(h3w.get("bankalpha_depth", 0.22)) * 1.35, 0.28),
            float(h3w.get("watercolor_coefficient", 1.0)) * 0.50,
            extinct_dist,
        ]
        fresnel = max(0.02, min(0.95, float(h3w.get("fresnel_coefficient", 0.1)) * 0.60))
        refl_k = min(float(h3w.get("reflection_coefficient", 0.85)) * 0.72, 0.75)
        sunspot = max(0.004, float(h3w.get("sunspot_cut", 0.01)) * 1.4)
        vec["FresnelParams"] = [fresnel, refl_k, sunspot, float(h3w.get("fresnel_exponent", 2.5))]
        if sky_env_cube or (t.get("reflection_map") or {}).get("faces") or (s.get("reflection") or {}).get("cube_map"):
            vec["ReflTint"] = [0.78, 0.90, 1.08, 1.0]
        else:
            vec["ReflTint"] = [0.24, 0.36, 0.52, 1.0]
        vec["SunColor"] = [1.25, 1.22, 1.15, 1.0]
        vec["FoamParams"] = [
            float(h3w.get("foam_height", 0.5)) * 1.35,
            max(float(h3w.get("foam_pow", 2.0)) * 0.75, 1.0),
            0.0,
            0.0,
        ]
        sr = list(h3w.get("slope_range") or [0.5, 0.4])
        vec["SlopeParams"] = [
            float(sr[0]) * 0.40,
            float(sr[1]) * 0.40,
            float(h3w.get("detail_slope_steepness", 0.5)) * 1.1,
            0.0,
        ]
        ws = list(h3w.get("wave_slope_scale") or [2.0, 2.0])
        uv_m = (halo or {}).get("uv_meters_per_unit")
        if isinstance(uv_m, (list, tuple)) and len(uv_m) >= 2 and max(float(uv_m[0]), float(uv_m[1])) > 25.0:
            # Whole-basin water meshes pack the entire river/lake into [0..1] UVs
            # (>25 m/UV); scale wave repeats world-metrically to ~4.5 m primary chop.
            ws_avg = max(0.5, (float(ws[0]) + float(ws[1])) * 0.5)
            period_m = max(1.8, min(6.5, 4.5 * (1.4 / ws_avg)))
            u0 = max(float(ws[0]) * 2.5, float(uv_m[0]) / period_m)
            v0 = max(float(ws[1]) * 2.5, float(uv_m[1]) / period_m)
            vec["WaveScale"] = [round(u0, 3), round(v0, 3), round(u0 * 2.4, 3), round(v0 * 2.1, 3)]
        else:
            vec["WaveScale"] = [float(ws[0]) * 2.5, float(ws[1]) * 2.5, float(ws[0]) * 6.5, float(ws[1]) * 5.5]
        h3s = s.get("h3_scrolls") or {}

        def _track_rate(name, fallback_u, fallback_v):
            tr = h3s.get(name)
            if not isinstance(tr, dict):
                return fallback_u, fallback_v
            u, v = tr.get("u"), tr.get("v")
            ru = (float(u[1]) / float(u[0])) if (u and abs(float(u[0])) > 1e-6) else 0.0
            rv = (float(v[1]) / float(v[0])) if (v and abs(float(v[0])) > 1e-6) else 0.0
            return ru, rv

        wu, wv = _track_rate("wave_slope_array", 0.14, 0.02)
        if isinstance(h3s.get("wave_slope_array"), dict):
            vec["WaveScroll"] = [wu, wv, wu * 1.8, wv * -1.4]
        else:
            vec["WaveScroll"] = [0.14, 0.02, 0.26, -0.05]
        fs = list(h3w.get("foam_scale") or [2.0, 1.0])
        fds = list(h3w.get("foam_detail_scale") or [3.0, 1.5])
        foam_raw = str(h3w.get("foam_texture") or "").strip().lower()
        wc_raw = str(h3w.get("watercolor_texture") or "").strip().lower()
        if foam_raw and foam_raw == wc_raw:
            # Whole-basin painted diffuse+foam map matches BSP UV layout 1:1; lock
            # transform and scroll so shoreline/rapids foam stays anchored to banks.
            vec["FoamScale"] = [1.0, 1.0, 1.0, 1.0]
            vec["FoamScroll"] = [0.0, 0.0, 0.0, 0.0]
        else:
            if isinstance(uv_m, (list, tuple)) and len(uv_m) >= 2 and max(float(uv_m[0]), float(uv_m[1])) > 25.0:
                fu0 = max(float(fs[0]), float(uv_m[0]) / 6.0)
                fv0 = max(float(fs[1]), float(uv_m[1]) / 6.0)
                vec["FoamScale"] = [round(fu0, 3), round(fv0, 3), round(fu0 * 1.5, 3), round(fv0 * 1.5, 3)]
            else:
                vec["FoamScale"] = [float(fs[0]), float(fs[1]), float(fds[0]), float(fds[1])]
            f0u, f0v = _track_rate("foam_texture", 0.14, 0.0)
            f1u, f1v = _track_rate("foam_texture_detail", 0.24, 0.04)
            vec["FoamScroll"] = [f0u, f0v, f1u, f1v]
        vec["H3WaterFlags"] = [
            1.0 if wc_tex else 0.0,
            1.0 if foam_tex else 0.0,
            1.0 if foam_det else 0.0,
            0.0,
        ]
        if sky_sun and len(sky_sun) >= 3:
            vec["SunDir"] = [float(sky_sun[0]), float(sky_sun[1]), float(sky_sun[2]), 0.0]
        else:
            vec.setdefault("SunDir", [0.55, -0.45, 0.70, 0.0])
        if sky_tint and len(sky_tint) >= 3:
            vec["SkyTint"] = [float(sky_tint[0]), float(sky_tint[1]), float(sky_tint[2]), 1.0]
        else:
            vec.setdefault("SkyTint", [0.42, 0.56, 0.72, 1.0])
        return
    entry["parent"] = master("M_CE_WaterSky" if sky else "M_CE_Water")
    # Sky water replaces the frame: no base alpha mask (that pass writes
    # only the destination alpha the reflection would have blended by).
    sc["WaterFlags"] = float(flags & ~1 if sky else flags)
    faces = (t.get("reflection_map") or {}).get("faces") or (s.get("reflection") or {}).get("cube_map")
    cube_map = cube(faces)
    if cube_map:
        tex["ReflectionCube"] = cube_map
    sc["PerpBrightness"] = t.get("view_perpendicular_brightness", w.get("view_perp_brightness", 0.3))
    sc["ParaBrightness"] = t.get("view_parallel_brightness", w.get("view_para_brightness", 1.0))
    vec["PerpTint"] = list(t.get("view_perpendicular_tint_color") or w.get("view_perp_tint") or [1, 1, 1]) + [1.0]
    vec["ParaTint"] = list(t.get("view_parallel_tint_color") or w.get("view_para_tint") or [1, 1, 1]) + [1.0]
    vec["RippleGlobal"] = [t.get("ripple_animation_angle", w.get("ripple_animation_angle", 0.0)),
                           t.get("ripple_animation_velocity", w.get("ripple_animation_velocity", 0.0)),
                           t.get("ripple_scale") or w.get("ripple_scale") or 1.0, 0.0]
    vec["RippleMip"] = [float(min(max(t.get("ripple_mipmap_levels", 1), 1), 4)),
                        t.get("ripple_mipmap_fade_factor", 0.0), t.get("ripple_mipmap_detail_bias", 0.0), 0.0]
    ripples = t.get("ripples") or []
    files = t.get("ripple_map_files") or {}
    if not ripples:
        ripples = [{"contribution_factor": 1.0, "map_repeats": 1, "map_index": 0}]
        files = {"0": {"file": w.get("ripple_map")}}
    for k, r in enumerate(ripples[:4]):
        vec[f"Ripple{k}"] = [r.get("contribution_factor", 0.0), r.get("animation_angle", 0.0),
                             r.get("animation_velocity", 0.0), float(max(r.get("map_repeats", 1), 1))]
        off = r.get("map_offset") or [0.0, 0.0]
        vec[f"Ripple{k}Offset"] = [off[0], off[1], 0.0, 0.0]
        f = (files.get(str(max(r.get("map_index", 0), 0))) or {}).get("file")
        rt = texture(f)
        if rt:
            tex[f"RippleMap{k}"] = rt


# Halo 2's plasma_alpha as its compiled shader draws it (the translucent
# mesh; unreal/MJOLNIRMaterials/Scripts/build_h2_materials.py's master, chunk 981 beside the runtime pack).
H2_PLASMA_ALPHA = "/Game/MJOLNIR/H2/M_H2_PlasmaAlpha.M_H2_PlasmaAlpha"
# Halo 2's camera-facing sprites (Coagulation's grass): the environment
# master, masked and two-sided, turning each card about its axis to face the
# camera (build_h2_materials.py, chunk 981; the way to each vertex's pivot
# and its offset across ride TEXCOORD_2 and _3, merge_ce_scene.py).
H2_BILLBOARD = "/Game/MJOLNIR/H2/M_H2_Billboard.M_H2_Billboard"


def light_volume(entry, s, texture):
    """A Halo 3 light volume (blam-cache h3 stage, `light_volume`) on
    M_CE_LightVolume: its glow map, and its ramp of a texel per card (colour,
    and alpha times intensity over `peak`)."""
    lv = s.get("light_volume") or {}
    entry["parent"] = master("M_CE_LightVolume")
    glow = texture(s.get("base_map"))
    if glow:
        entry["textures"]["Base"] = glow
    ramp = texture(lv.get("ramp"), lightmap=True)
    if ramp:
        entry["textures"]["Ramp"] = ramp
    entry["scalars"]["Profiles"] = float(lv.get("profiles") or 1)
    # Halo 3's light volume vertex shader multiplies the colour by the
    # exposure a glow takes (the camera FX tag's, gen_ce_level.py
    # h3_illum_exposure) under every blend mode but `multiply`, so the
    # camera exposes it like the level and `H3Glow` takes the glow's share.
    entry["scalars"]["Gain"] = float(lv.get("peak") or 1.0)
    entry["scalars"]["H3Glow"] = 1.0 if lv.get("glow_exposure", True) else 0.0
    # How the master sizes and dims each card by the view (Halo 3's light
    # volume vertex shader; light_volume.rs): centimetres, and the ratio.
    if lv.get("profile_length"):
        sc = entry["scalars"]
        sc["ProfileLength"] = float(lv["profile_length"]) * H3_WU_CM
        sc["ProfileDistance"] = float(lv.get("profile_distance") or 0.0) * H3_WU_CM
        sc["Thickness"] = float(lv.get("thickness") or 0.0) * H3_WU_CM
        sc["BrightnessRatio"] = float(lv.get("brightness_ratio") or 1.0)


# Halo 3's world units in Unreal centimetres.
H3_WU_CM = 304.8

def h3_decal(entry, d, texture):
    """A Halo 3 decal's mesh (merge_ce_scene.py decal_prims) on the
    transparent masters, as gen_ce_level.py's decal quads were: its bitmap
    (a multiply baked to black over the darkening as alpha) alpha blended,
    or added. The mesh carries the texture coordinates, so the stage
    transform is the identity."""
    add = int(d.get("blend_function") or 0) == 3
    entry["parent"] = master("M_CE_TransparentAddTwoSided" if add else "M_CE_TransparentAlphaTwoSided")
    t = texture(d.get("texture"))
    if t:
        entry["textures"]["Map0"] = t
    entry["scalars"].update({"StageCount": 1, "ChicagoFlags": 0.0, "BlendFunction": 3.0 if add else 0.0,
                             "FadeMode": 0.0})
    entry["vectors"].update({"Stage0Xform": [1.0, 1.0, 0.0, 0.0], "StageColorFunctions": [0, 0.0, 0.0, 0.0],
                             "StageAlphaFunctions": [0, 0.0, 0.0, 0.0]})


def h3_particle(entry, s, texture):
    """A Halo 3 particle emitter's cards (blam-cache h3 stage, `particle`) on
    M_CE_H3Particle (additive) or M_CE_H3ParticleAlpha (alpha-blended): its
    sprite (and optional alpha map), its ramp of colour and alpha over life,
    and the ranges the master picks each particle's life, speed, size, start
    and heading from (world units to centimetres, degrees to radians)."""
    p = s.get("particle") or {}
    additive = bool(p.get("additive", True))
    entry["parent"] = master("M_CE_H3Particle" if additive else "M_CE_H3ParticleAlpha")
    tex, sc, vec = entry["textures"], entry["scalars"], entry["vectors"]
    sprite = texture(s.get("base_map"))
    if sprite:
        tex["Base"] = sprite
    alpha = texture(p.get("alpha_map"))
    if alpha:
        tex["AlphaMap"] = alpha
        sc["HasAlphaMap"] = 1.0
    sc["CombineAlpha"] = 1.0 if p.get("combine_alpha") else 0.0
    if not additive:
        sc["BlackPoint"] = 1.0 if p.get("black_point") else 0.0
        sc["AlphaPeak"] = float(p.get("alpha_peak") if p.get("alpha_peak") is not None else min(1.0, float(p.get("gain") or 1.0)))
        sc["Intensity"] = float(p.get("intensity") if p.get("intensity") is not None else 1.0)
    ramp = texture(p.get("ramp"), lightmap=True)
    if ramp:
        tex["Ramp"] = ramp
    sc["Count"] = float(p.get("count") or 1)
    sc["Billboard"] = float(p.get("billboard") or 0)
    sc["Aspect"] = float(p.get("aspect") or 1.0)
    # Halo 3's particle vertex shader multiplies the colour by the exposure:
    # a glow's share of it (`H3Glow`, gen_ce_level.py h3_illum_exposure) for
    # the `additive` and `add_src_times_srcalpha` blends, all of it for the
    # rest. The camera exposes it like the level.
    sc["Gain"] = float(p.get("gain") or 1.0)
    sc["H3Glow"] = 1.0 if p.get("glow_exposure", True) else 0.0
    sc["Additive"] = 1.0 if p.get("additive", True) else 0.0

    def pair(key, k=1.0):
        v = p.get(key) or [0.0, 0.0]
        return [float(v[0]) * k, float(v[1]) * k, 0.0, 0.0]
    vec["Life"] = pair("life")
    vec["Speed"] = pair("speed", H3_WU_CM)
    al = list(p.get("accel_lo") or [0.0, 0.0, 0.0])[:3]
    ah = list(p.get("accel_hi") or [0.0, 0.0, 0.0])[:3]
    vec["AccelLo"] = [float(al[0]) * H3_WU_CM, float(al[1]) * H3_WU_CM, float(al[2]) * H3_WU_CM, 0.0]
    vec["AccelHi"] = [float(ah[0]) * H3_WU_CM, float(ah[1]) * H3_WU_CM, float(ah[2]) * H3_WU_CM, 0.0]
    vec["Size"] = pair("size", H3_WU_CM)
    vec["Radius"] = pair("radius", H3_WU_CM)
    vec["Cone"] = pair("cone", math.pi / 180.0)
    vec["AlphaRange"] = pair("alpha")
    vec["SizeCurve"] = [float(v) for v in (p.get("size_curve") or [1, 1, 1, 1])]
    vec["Colour"] = list(p.get("colour") or [1, 1, 1]) + [1.0]
    # The card's corners in sizes and the sprite's frame in the bitmap.
    vec["Sprite"] = [float(v) for v in (p.get("sprite") or [-1, -1, 2, 2])]
    vec["Frame"] = [float(v) for v in (p.get("frame") or [0, 0, 1, 1])]


def h3_plasma(entry, p, texture):
    """A Halo 3 plasma glow (blam-cache h3 shader, `h3_plasma`) on
    M_CE_H3Plasma: the two noise maps and the mask with their transforms and
    scrolls, the three bands' colours (linear) and thinness, and the
    intensity. The chicago parameters stay beside them: MJOLNIRLevelLoader
    draws them on the additive master where the runtime pack lacks this one."""
    entry["parent"] = master("M_CE_H3Plasma")
    for key, (tex, xform, scroll) in {"noise_a": ("NoiseA", "XformA", "ScrollA"),
                                      "noise_b": ("NoiseB", "XformB", "ScrollB"),
                                      "mask": ("Mask", "XformM", "ScrollM")}.items():
        m = p.get(key) or {}
        t = texture(m.get("file"))
        if t:
            entry["textures"][tex] = t
        entry["vectors"][xform] = list(m.get("xform") or [1.0, 1.0, 0.0, 0.0])
        entry["vectors"][scroll] = list(m.get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
    for key, name in (("medium", "ColorMedium"), ("sharp", "ColorSharp"), ("wide", "ColorWide")):
        entry["vectors"][name] = list(p.get(key) or [0.0, 0.0, 0.0]) + [1.0]
    thin = list(p.get("thinness") or [16.0, 32.0, 4.0])
    entry["vectors"]["Thinness"] = thin[:3] + [0.0]
    entry["scalars"]["Intensity"] = float(p.get("intensity") or 1.0)
    # A halogram's overlay (`additive`, `additive_detail`, `multiply`) and edge fade.
    o = p.get("overlay") or {}
    t = texture((o.get("map") or {}).get("file"))
    if t:
        entry["textures"]["Overlay"] = t
        entry["vectors"]["XformO"] = list(o["map"].get("xform") or [1.0, 1.0, 0.0, 0.0])
        entry["vectors"]["ScrollO"] = list(o["map"].get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
        entry["vectors"]["OverlayColor"] = list(o.get("colour") or [0.0, 0.0, 0.0]) + [1.0]
        entry["scalars"]["OverlayMode"] = 1.0 if o.get("mode") == "multiply" else 0.0
    fade = p.get("edge_fade")
    entry["scalars"]["EdgeFade"] = 1.0 if fade else 0.0
    if fade:
        entry["vectors"]["FadeCentre"] = list(fade.get("centre") or [1.0, 1.0, 1.0]) + [1.0]
        entry["vectors"]["FadeEdge"] = list(fade.get("edge") or [0.0, 0.0, 0.0]) + [1.0]
        entry["scalars"]["FadePower"] = float(fade.get("power") or 1.0)


def h3_holo(entry, p, texture):
    """A Halo 3 layered hologram (blam-cache h3 shader, `h3_holo`) on
    M_CE_H3Holo: the glow map with its transform and scroll, the warp, the
    layers' depth, contrast, count, darkening and aspect ratio, and the
    colour (linear, times the intensity). The chicago parameters stay
    beside them: MJOLNIRLevelLoader draws the baked map on the additive
    master where the runtime pack lacks this one."""
    m = p.get("map") or {}
    t = texture(m.get("file"))
    if not t:
        return
    entry["parent"] = master("M_CE_H3Holo")
    entry["textures"]["Map"] = t
    entry["vectors"]["Xform"] = list(m.get("xform") or [1.0, 1.0, 0.0, 0.0])
    entry["vectors"]["Scroll"] = list(m.get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
    w = p.get("warp") or {}
    wt = texture(w.get("file"))
    if wt:
        entry["textures"]["Warp"] = wt
        entry["vectors"]["XformWarp"] = list(w.get("xform") or [1.0, 1.0, 0.0, 0.0])
        entry["vectors"]["WarpAmount"] = list(p.get("warp_amount") or [0.0, 0.0]) + [0.0, 0.0]
    entry["vectors"]["Layer"] = [float(p.get("depth") or 0.0), float(p.get("contrast") or 1.0), 0.0,
                                 float(p.get("layers_of_4") or 1.0)]
    entry["vectors"]["Shape"] = [float(p.get("aspect") or 1.0), float(p.get("darken", 1.0)), 0.0, 0.0]
    entry["vectors"]["Colour"] = list(p.get("colour") or [1.0, 1.0, 1.0]) + [1.0]
    fade = p.get("edge_fade")
    entry["scalars"]["EdgeFade"] = 1.0 if fade else 0.0
    if fade:
        entry["vectors"]["FadeCentre"] = list(fade.get("centre") or [1.0, 1.0, 1.0]) + [1.0]
        entry["vectors"]["FadeEdge"] = list(fade.get("edge") or [0.0, 0.0, 0.0]) + [1.0]
        entry["scalars"]["FadePower"] = float(fade.get("power") or 1.0)
    if p.get("detail_blend"):
        entry["scalars"]["H3HoloDetailBlend"] = 1.0
    ov = p.get("overlay")
    if isinstance(ov, dict):
        ov_t = texture(ov.get("file"))
        if ov_t:
            entry["textures"]["H3HoloOverlay"] = ov_t
            entry["scalars"]["HasH3HoloOverlay"] = 1.0
            entry["vectors"]["H3HoloOverlayXform"] = list(ov.get("xform") or [1.0, 1.0, 0.0, 0.0])
            entry["vectors"]["H3HoloOverlayScroll"] = list(ov.get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
            ov_mode = str(ov.get("mode") or "")
            entry["scalars"]["H3HoloOverlayMode"] = (
                2.0 if ov_mode == "multiply_and_additive_detail" else (1.0 if ov_mode == "multiply" else 0.0)
            )


def h2_plasma(entry, p, texture):
    """An M_H2_PlasmaAlpha instance from a Halo 2 staging's `h2_plasma`: the
    noise and mask maps with their transforms and scrolls, the colours and
    the fade weight."""
    entry["parent"] = H2_PLASMA_ALPHA
    for key, (tex, xform, scroll) in {"noise_a": ("NoiseA", "XformA", "ScrollA"),
                                      "noise_b": ("NoiseB", "XformB", "ScrollB"),
                                      "mask": ("Mask", "XformM", "ScrollM")}.items():
        m = p.get(key) or {}
        t = texture(m.get("file"))
        if t:
            entry["textures"][tex] = t
        entry["vectors"][xform] = list(m.get("xform") or [1.0, 1.0, 0.0, 0.0])
        entry["vectors"][scroll] = list(m.get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
    base_m = p.get("base") or {}
    base_t = texture(base_m.get("file"))
    if base_t:
        entry["textures"]["Base"] = base_t
        entry["vectors"]["XformBase"] = list(base_m.get("xform") or [1.0, 1.0, 0.0, 0.0])
        entry["vectors"]["ScrollBase"] = list(base_m.get("scroll") or [0.0, 0.0]) + [0.0, 0.0]
    for key, name in (("color0", "Color0"), ("color1", "Color1"), ("color3", "Color3")):
        entry["vectors"][name] = list(p.get(key) or [0.0, 0.0, 0.0]) + [1.0]
    entry["scalars"]["Fade"] = float(p.get("fade") or 0.0)
    if p.get("change_color"):
        entry["scalars"]["PlasmaChangeColor"] = 1.0
    tpl_name = str(p.get("template") or "")
    if tpl_name == "plasma_mask_offset":
        entry["scalars"]["H2PlasmaMaskOffset"] = 1.0
    elif tpl_name in ("plasma_shield", "plasma_shield_change_color", "overshield"):
        entry["scalars"]["H2PlasmaShield"] = 1.0
        if tpl_name == "overshield":
            entry["scalars"]["H2Overshield"] = 1.0


def h3_parallax(entry, p, texture):
    """A Halo 3 surface's parallax (blam-cache h3 shader, `h3_parallax`): the
    height map (green channel) at its own transform, sliding as a stage does,
    shifts texture coordinates along the tangent-space eye vector by
    `(height.g - 0.5) * scale` (`simple` 1-step or `interpolated` 2-step)."""
    height = texture(p.get("map"))
    if not height:
        return
    sc, vec = entry["scalars"], entry["vectors"]
    entry["textures"]["ParallaxMap"] = height
    sc["HasParallax"] = 1.0
    sc["ParallaxScale"] = float(p.get("scale", 0.1))
    sc["ParallaxMode"] = 1.0 if p.get("mode") == "interpolated" else 0.0
    vec["ParallaxXform"] = [float(v) for v in p.get("xform") or [1, 1, 0, 0]]
    for axis, key in (("u", "ParallaxUAnim"), ("v", "ParallaxVAnim")):
        m = (p.get("scroll") or {}).get(axis)
        if m:
            vec[key] = [6, float(m[0]), float(m[2]), float(m[1])]


def h3_opaque_scrolls(entry, scrolls, shader_type=0):
    """Wire Halo 3 non-base opaque UV scroll tracks (`detail_map`, `detail_map2`,
    `bump_map`, `self_illum_map`) onto `M_CE_Environment*` (`H3DetailScroll`,
    `H3BumpScroll`).

    When `shader_type == 1` (`detail_blend`), `Primary` holds `detail_map2`
    and `Secondary` holds `detail_map` (`Micro` is unused), so `.xy` scrolls
    `detail_map2` and `.zw` scrolls `detail_map`. Otherwise `.xy` scrolls
    `detail_map` (`Primary`) and `.zw` scrolls `detail_map2` (`Micro`)."""
    if not isinstance(scrolls, dict):
        return

    def rate(name):
        tr = scrolls.get(name) or {}
        out = [0.0, 0.0]
        for idx, ax in enumerate(("u", "v")):
            m = tr.get(ax)
            if m and abs(float(m[0])) > 1e-6:
                out[idx] = float(m[1]) / float(m[0])
        return out

    def rate_any(*names):
        for name in names:
            r = rate(name)
            if any(abs(v) > 1e-6 for v in r):
                return r
        return [0.0, 0.0]

    d1 = rate_any("detail_map", "noise_map_a", "color_mask_map")
    d2 = rate_any("detail_map2", "noise_map_b", "self_illum_detail_map_m_1")
    xy, zw = (d2, d1) if int(shader_type or 0) == 1 else (d1, d2)
    if any(abs(v) > 1e-6 for v in xy + zw):
        entry["vectors"]["H3DetailScroll"] = [xy[0], xy[1], zw[0], zw[1]]
    bp = rate_any("bump_map", "bump_detail_map", "bump_map_m_2", "bump_map_m_3",
                  "detail_bump_m_0", "detail_bump_m_1", "detail_bump_m_2")
    si = rate_any("self_illum_map", "overlay_map")
    if any(abs(v) > 1e-6 for v in bp + si):
        entry["vectors"]["H3BumpScroll"] = [bp[0], bp[1], si[0], si[1]]
    al = rate_any("alpha_map", "alpha_test_map")
    cc = rate_any("change_color_map", "wave_displacement_array")
    if any(abs(v) > 1e-6 for v in al + cc):
        entry["vectors"]["H3AlphaScroll"] = [al[0], al[1], cc[0], cc[1]]


def h3_specialized_options(entry, s, texture):
    """Wire remaining Halo 3 specialized shader options (`cook_torrance_pbr_maps`,
    `cook_torrance_rim_fresnel`, `lit_alpha_blend_hard_cut`, dynamic change-color,
    `chameleon*`, `organism`, and `rmhg` overlay/detail_blend).

    Explicitly excludes `soft_fade` (`h3_soft_fade`): `SceneDepth` crashes the
    engine fork and must never be wired into UE5 material parameters.
    """
    sc = entry.setdefault("scalars", {})
    vec = entry.setdefault("vectors", {})
    tex = entry.setdefault("textures", {})
    parent = str(entry.get("parent") or "")
    is_env = not parent or "M_CE_Environment" in parent
    is_masked = not parent or "M_CE_EnvironmentMasked" in parent
    is_terrain = "M_CE_EnvironmentTerrain" in parent
    is_holo = not parent or "M_CE_H3Holo" in parent

    # Lit alpha blend hard cut (`blend_mode == 3`, 0.5 alpha cut; M_CE_EnvironmentMasked* only).
    if is_masked and (s.get("h3_lit_alpha_blend") or s.get("h3_lit_alpha_blend_hard_cut")):
        hc = s.get("h3_lit_alpha_blend_hard_cut") or {}
        sc["H3LitAlphaHardCut"] = 1.0
        sc["OpacityMaskClipValue"] = max(0.01, min(0.99, float(hc.get("cut_threshold", 0.5))))

    if is_env:
        # Dynamic change-color parameters (`two_change_color`, `four_change_color`, `change_color`).
        cc = s.get("h3_change_color")
        if isinstance(cc, dict) and not cc.get("baked"):
            colors = cc.get("colors") or []
            sc["H3HasChangeColor"] = 1.0
            sc["H3ChangeColorChannels"] = float(len(colors))
            for idx, col in enumerate(colors[:4]):
                if isinstance(col, (list, tuple)) and len(col) >= 3:
                    vec[f"H3ChangeColor{idx}"] = [float(col[0]), float(col[1]), float(col[2]), 1.0]
            if not is_terrain:
                cc_mask = texture(cc.get("mask_map"))
                if cc_mask:
                    tex["H3ChangeColorMask"] = cc_mask
                    vec["H3ChangeColorMaskXform"] = [float(v) for v in (cc.get("mask_xform") or [1, 1, 0, 0])]

        # View-dependent iridescent chameleon albedo (`chameleon`, `chameleon_masked`, `chameleon_albedo_masked`).
        cham = s.get("h3_chameleon")
        if isinstance(cham, dict):
            sc["H3Chameleon"] = 1.0
            sc["H3ChameleonPower"] = max(0.1, float(cham.get("fresnel_power", 2.0)))
            c0 = cham.get("color0") or [1.0, 1.0, 1.0]
            c1 = cham.get("color1") or c0
            vec["H3ChameleonColor0"] = [float(c0[0]), float(c0[1]), float(c0[2]), 1.0]
            vec["H3ChameleonColor1"] = [float(c1[0]), float(c1[1]), float(c1[2]), 1.0]

        # Organism subsurface scattering tint (`material_model=organism`).
        org = s.get("h3_organism")
        if isinstance(org, dict):
            sc["H3Organism"] = 1.0
            sc["H3OrganismCoeff"] = max(0.0, min(1.0, float(org.get("subsurface_coeff", 0.35))))
            st_col = org.get("subsurface_tint") or [0.85, 0.35, 0.25]
            vec["H3OrganismTint"] = [float(st_col[0]), float(st_col[1]), float(st_col[2]), 1.0]

    # Hologram detail_blend / overlay metadata (M_CE_H3Holo only).
    if is_holo:
        if s.get("h3_holo_detail_blend"):
            sc["H3HoloDetailBlend"] = 1.0
        hov = s.get("h3_holo_overlay")
        if isinstance(hov, dict):
            ov_mode = str(hov.get("mode") or "")
            sc["H3HoloOverlayMode"] = 2.0 if ov_mode == "multiply_and_additive_detail" else (1.0 if ov_mode == "multiply" else 0.0)

    if is_env:
        h3l = s.get("h3_lighting")
        if isinstance(h3l, dict):
            if h3l.get("pbr_maps") or h3l.get("material_texture"):
                sc["H3PbrMaps"] = 1.0
                if not is_terrain:
                    mt = h3l.get("material_texture") or {}
                    mt_tex = texture(mt.get("file"))
                    if mt_tex:
                        tex["H3MaterialTex"] = mt_tex
                        vec["H3MaterialTexXform"] = [float(v) for v in (mt.get("xform") or [1, 1, 0, 0])]
                    st_map = h3l.get("spec_tint_map") or {}
                    st_tex = texture(st_map.get("file"))
                    if st_tex:
                        tex["H3SpecTintMap"] = st_tex
                        vec["H3SpecTintXform"] = [float(v) for v in (st_map.get("xform") or [1, 1, 0, 0])]
            rim = h3l.get("rim_fresnel")
            if isinstance(rim, dict):
                sc["H3RimFresnelCoef"] = float(rim.get("coefficient", 0.0))
                sc["H3RimFresnelPower"] = float(rim.get("power", 1.0))
                sc["H3RimFresnelAlbedoBlend"] = float(rim.get("albedo_blend", 0.0))
                rc = rim.get("color") or [1.0, 1.0, 1.0]
                vec["H3RimFresnelColor"] = [float(rc[0]), float(rc[1]), float(rc[2]), 1.0]


def h2_specialized_options(entry, s, texture, halo=None):
    """Wire Halo 2 specialized shader options and non-base UV scrolls onto
    matching `M_CE_Environment*` or `M_CE_Transparent*` master parameters."""
    sc = entry.setdefault("scalars", {})
    vec = entry.setdefault("vectors", {})
    tex = entry.setdefault("textures", {})
    parent = str(entry.get("parent") or "")
    is_env = not parent or "M_CE_Environment" in parent
    is_trans = not parent or "M_CE_Transparent" in parent

    spec = s.get("h2_specialized")
    if isinstance(spec, dict) and (is_env or is_trans):
        opt = str(spec.get("option") or "")
        sc["H2Specialized"] = 1.0
        if is_env:
            for field, key in (("base_map", "Base"), ("bump_map", "Bump"),
                               ("detail_map", "Primary"), ("self_illum", "SelfIllumMap")):
                t = texture(spec.get(field))
                if t and key not in tex:
                    tex[key] = t
                    if key == "Primary":
                        sc["HasPrimary"] = 1.0
                    elif key == "Bump" and not (halo or {}).get("incident_share"):
                        sc["HasBump"] = 1.0
                    elif key == "SelfIllumMap":
                        sc["HasSelfIllum"] = 1.0
            if opt == "active_camo_opaque":
                sc["H2ActiveCamoOpaque"] = 1.0
            elif opt == "scope":
                sc["H2ScopeScreen"] = 1.0
            elif opt == "emblem_flag":
                sc["H2EmblemFlag"] = 1.0
        if is_trans:
            for field, key in (("base_map", "Map0"), ("mask_map", "Map1"),
                               ("detail_map", "Map1"), ("self_illum", "Map0")):
                t = texture(spec.get(field))
                if t:
                    tex.setdefault(key, t)
            if opt == "meter_active_camo":
                sc["H2MeterActiveCamo"] = 1.0
            elif opt == "waypoint_emblem":
                sc["H2WaypointEmblem"] = 1.0
        for idx, key in ((0, "H2PixelColor0"), (1, "H2PixelColor1")):
            pc = spec.get(f"pixel_color{idx}")
            if isinstance(pc, (list, tuple)) and len(pc) >= 3:
                a = float(pc[3]) if len(pc) >= 4 else 1.0
                vec[key] = [float(pc[0]), float(pc[1]), float(pc[2]), a]

    scrolls = s.get("h2_scrolls")
    if isinstance(scrolls, dict) and is_env:
        def _rate(name):
            tr = scrolls.get(name) or {}
            out = [0.0, 0.0]
            for idx, ax in enumerate(("u", "v")):
                m = tr.get(ax)
                if m and abs(float(m[0])) > 1e-6:
                    out[idx] = float(m[1]) / float(m[0])
            return out

        d1 = _rate("detail")
        d2 = _rate("detail2")
        if any(abs(v) > 1e-6 for v in d1 + d2):
            vec.setdefault("H3DetailScroll", [d1[0], d1[1], d2[0], d2[1]])
        bp = _rate("bump")
        si = _rate("self_illum")
        if any(abs(v) > 1e-6 for v in bp + si):
            vec.setdefault("H3BumpScroll", [bp[0], bp[1], si[0], si[1]])


def gen4_material_params(entry, s, ir_mat, halo, texture):
    """Route Gen 4 `mat `/`mats` typed roles, UV scroll, Dual-VMF flag, and
    lightmap UV chart transforms cleanly into UE5 material parameters."""
    sc = entry.setdefault("scalars", {})
    vec = entry.setdefault("vectors", {})
    tex = entry.setdefault("textures", {})

    is_terrain_mat = str(entry.get("parent", "")).endswith("M_CE_EnvironmentTerrain") or bool(s.get("h3_terrain"))
    classic = (ir_mat or {}).get("classic") or {}
    gen4 = s.get("gen4_material") or classic.get("gen4_material")
    if isinstance(gen4, dict):
        sc["Gen4Material"] = 1.0
        if not is_terrain_mat:
            mc = s.get("material_color")
            if isinstance(mc, (list, tuple)) and len(mc) >= 3 and "MaterialColor" not in vec:
                vec["MaterialColor"] = [round(max(0.0, min(1.0, float(c))), 4) for c in mc[:3]] + [1.0]
        if is_terrain_mat:
            sc["Gen4Metallic"] = 0.0
            sc["Gen4Roughness"] = max(0.75, float(gen4.get("roughness", 0.85)))
        else:
            sc["Gen4Metallic"] = max(0.0, min(1.0, float(gen4.get("metallic", 0.0))))
            sc["Gen4Roughness"] = max(0.04, min(1.0, float(gen4.get("roughness", 0.5))))
        sc["Gen4EmissiveIntensity"] = max(0.0, float(gen4.get("emissive_intensity", 0.0)))
        scroll = gen4.get("uv_scroll") or [0.0, 0.0]
        if len(scroll) >= 2 and (abs(float(scroll[0])) > 1e-6 or abs(float(scroll[1])) > 1e-6):
            vec["Gen4UVScroll"] = [float(scroll[0]), float(scroll[1]), 0.0, 0.0]
        for field, key in (("control_map", "Gen4Control"), ("emissive_map", "Gen4Emissive")):
            raw_name = gen4.get(field)
            if key == "Gen4Control":
                low = str(raw_name or "").lower()
                if is_terrain_mat or any(tok in low for tok in ("_blend", "_blnd", "blendmap", "splat")):
                    continue
            if key == "Gen4Emissive":
                low_em = str(raw_name or "").lower()
                if is_terrain_mat or sc.get("HasSelfIllum", 0.0) > 0.5 or any(
                    tok in low_em
                    for tok in ("default_diff", "color_white", "color_black", "alpha_white", "gray_50_percent")
                ):
                    sc["Gen4EmissiveIntensity"] = 0.0
                    continue
            t = texture(raw_name)
            if t:
                tex[key] = t
                if key == "Gen4Emissive":
                    sc["HasGen4Emissive"] = 1.0
        if sc.get("HasGen4Emissive", 0.0) <= 0.5:
            sc["Gen4EmissiveIntensity"] = 0.0

    frost = s.get("gen4_frost") or classic.get("gen4_frost")
    if isinstance(frost, dict) and not is_terrain_mat:
        sc["Gen4FrostOverlay"] = 1.0
        sc["Gen4FrostStrength"] = max(0.0, min(1.0, float(frost.get("strength", 0.65))))
        tiling = frost.get("frost_tiling") or [4.0, 4.0]
        bs = frost.get("base_scale") or [1.0, 1.0]
        vec["Gen4FrostTiling"] = [float(tiling[0]), float(tiling[1]), 0.0, 0.0]
        vec["Gen4FrostMaskDiv"] = [max(1.0, abs(float(bs[0]))), max(1.0, abs(float(bs[1]))), 1.0, 1.0]
        for field, key in (("mask_map", "Gen4FrostMask"),
                           ("frost_albedo", "Gen4FrostAlbedo"),
                           ("frost_normal", "Gen4FrostNormal")):
            t = texture(frost.get(field))
            if t:
                tex[key] = t

    if s.get("dual_vmf") or classic.get("dual_vmf"):
        sc["DualVMF"] = 1.0
        if not halo.get("incident_raw") and halo.get("dual_vmf_direction_texture"):
            dom = texture(halo.get("dual_vmf_direction_texture"), lightmap=True)
            if dom:
                tex["H3Dominant"] = dom
                sc["HasH3Dominant"] = 1.0

    xform = (
        s.get("lightmap_uv_scale_offset")
        or (gen4.get("lightmap_uv_scale_offset") if isinstance(gen4, dict) else None)
        or (ir_mat or {}).get("lightmap_uv_xform")
        or (halo or {}).get("lightmap_uv_xform")
    )
    if isinstance(xform, (list, tuple)) and len(xform) == 4:
        xf = [float(v) for v in xform]
        is_identity = (
            abs(xf[0] - 1.0) < 1e-6 and abs(xf[1] - 1.0) < 1e-6
            and abs(xf[2]) < 1e-6 and abs(xf[3]) < 1e-6
        )
        if not is_identity or isinstance(gen4, dict):
            vec["LightmapUVXform"] = xf
            sc["HasLightmapUVXform"] = 1.0


def _is_reach_standin_tex(name):
    if not name:
        return True
    low = str(name).lower()
    return any(tok in low for tok in ("gray_50_percent", "default_detail", "color_black"))


def _xf(val, default):
    if isinstance(val, (list, tuple)) and len(val) >= 4:
        return [float(val[0]), float(val[1]), float(val[2]), float(val[3])]
    if isinstance(val, (list, tuple)) and len(val) >= 2:
        return [float(val[0]), float(val[1]), 0.0, 0.0]
    return list(default)


def _scroll_anim_vec(rate):
    if abs(rate) <= 1e-6:
        return [0.0, 0.0, 0.0, 0.0]
    return [6.0, 1.0 / abs(rate), 0.0, 1.0 if rate > 0.0 else -1.0]


def reach_glass(entry, s, rgh, texture, cube, halo, enable_pbr=False):
    """Route Reach `rmgl` shaders to `M_CE_ReachGlass` (with runtime fallback
    to `M_CE_TransparentAlphaTwoSided`), binding glass tint, opacity, Fresnel,
    detail, and reflection/refraction parameters."""
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    entry["parent"] = master("M_CE_ReachGlass")

    base_file = rgh.get("base_map") or s.get("base_map")
    detail_file = rgh.get("detail_map") or (s.get("detail") or {}).get("primary")
    mask_file = rgh.get("mask_map")
    bump_file = rgh.get("bump_map") or (s.get("bump") or {}).get("map")
    refl_faces = (s.get("reflection") or {}).get("cube_map")

    base_t = texture(base_file)
    detail_t = texture(detail_file) if (detail_file and not _is_reach_standin_tex(detail_file)) else None
    mask_t = texture(mask_file) if (mask_file and not _is_reach_standin_tex(mask_file)) else None

    base_uv_baked = bool(s.get("base_uv_baked"))
    raw_base_xf = _xf(rgh.get("base_xform"), [1.0, 1.0, 0.0, 0.0])
    baked_uv_scale = s.get("base_uv_scale") or [1.0, 1.0]
    if base_uv_baked:
        bsx = float(baked_uv_scale[0]) if rgh.get("base_xform") is None and len(baked_uv_scale) >= 2 and abs(float(baked_uv_scale[0])) > 1e-6 else (raw_base_xf[0] if abs(raw_base_xf[0]) > 1e-6 else 1.0)
        bsy = float(baked_uv_scale[1]) if rgh.get("base_xform") is None and len(baked_uv_scale) >= 2 and abs(float(baked_uv_scale[1])) > 1e-6 else (raw_base_xf[1] if abs(raw_base_xf[1]) > 1e-6 else 1.0)
        base_xf = [1.0, 1.0, raw_base_xf[2], raw_base_xf[3]]
    else:
        bsx, bsy = 1.0, 1.0
        base_xf = raw_base_xf
    stages = [("Map0", base_t or DEFAULT_WHITE, base_xf, 0.0, 0.0)]
    if detail_t:
        det = s.get("detail") or {}
        dsx = float(det.get("primary_scale") or 1.0)
        dsy = dsx * float(det.get("primary_aspect") or 1.0)
        raw_det = rgh.get("detail_xform")
        if raw_det is not None:
            det_xf = _xf(raw_det, [dsx, dsy, 0.0, 0.0])
            if base_uv_baked:
                det_xf = [det_xf[0] / bsx, det_xf[1] / bsy, det_xf[2], det_xf[3]]
        else:
            det_xf = [dsx, dsy, 0.0, 0.0]
        stages.append(("Map1", detail_t, det_xf, 3.0, 2.0))
    if mask_t and len(stages) < 4:
        mask_xf = _xf(rgh.get("mask_xform"), [1.0, 1.0, 0.0, 0.0])
        if base_uv_baked and rgh.get("mask_xform") is not None:
            mask_xf = [mask_xf[0] / bsx, mask_xf[1] / bsy, mask_xf[2], mask_xf[3]]
        stages.append((f"Map{len(stages)}", mask_t, mask_xf, 2.0, 2.0))

    color_fns, alpha_fns = [0.0] * 4, [0.0] * 4
    for i, (param, tval, xform, cf, af) in enumerate(stages):
        tex[param] = tval
        vec[f"Stage{i}Xform"] = xform
        if i > 0:
            color_fns[i - 1] = cf
            alpha_fns[i - 1] = af
    vec["StageColorFunctions"] = color_fns
    vec["StageAlphaFunctions"] = alpha_fns
    sc["StageCount"] = float(len(stages))

    raw_tint = list(rgh.get("tint") or [1.0, 1.0, 1.0, 1.0])
    # Reach `albedo_color` is stored in linear space; `M_CE_ReachGlass` applies `pow(..., 2.4)` to `Tint`.
    vec["Tint"] = [max(0.0, float(raw_tint[k])) ** (1.0 / 2.2) for k in range(3)] + [1.0]
    alpha_src = str(rgh.get("alpha_blend_source") or "")
    sc["FadeMode"] = 0.0 if alpha_src == "from_albedo_alpha_without_fresnel" else 1.0
    fp = rgh.get("fresnel_power")
    if fp is None:
        fp = rgh.get("fresnel_steepness")
    sc["FresnelPower"] = float(fp if fp is not None else 3.0)
    rs = rgh.get("refraction_scale")
    sc["RefractionScale"] = float(rs if rs is not None else (0.05 if bump_file else 0.02))
    esc = rgh.get("env_specular_contribution")
    env_spec = float(esc if esc is not None else 1.0)
    ofc = float(rgh.get("opacity_fresnel_coefficient") if rgh.get("opacity_fresnel_coefficient") is not None else 1.0)
    ofb = float(rgh.get("opacity_fresnel_bias") if rgh.get("opacity_fresnel_bias") is not None else 0.0)
    sc["ReflPerp"] = 0.0 if env_spec <= 0.0 else max(0.05, min(1.0, (0.25 + 0.5 * max(0.0, ofb)) * env_spec))
    sc["ReflPara"] = 0.0 if env_spec <= 0.0 else max(0.15, min(1.5, max(0.25, ofc) * env_spec))
    sc["Exposure"] = 1.5 if enable_pbr else 1.0
    if bump_file:
        bt = texture(bump_file)
        if bt:
            tex["Bump"] = bt
            sc["BumpScale"] = float((s.get("bump") or {}).get("scale") or _xf(rgh.get("bump_xform"), [1.0, 1.0, 0.0, 0.0])[0])
    if refl_faces:
        cm = cube(refl_faces)
        if cm:
            tex["ReflectionCube"] = cm


def reach_hologram(entry, s, rgh, texture, cube, enable_pbr=False):
    """Route Reach `rmhg` holograms cleanly to `M_CE_H3Holo`, `M_CE_H3Plasma`,
    or `M_CE_TransparentAddTwoSided` with overlay/mask textures, scanline
    scroll, and HDR `Exposure`."""
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    si = s.get("self_illum") or {}

    si_file = rgh.get("self_illum_map") or si.get("map")
    ov_file = rgh.get("overlay_map")
    ov_det_file = rgh.get("overlay_detail_map")
    mask_file = rgh.get("mask_map")
    warp_file = rgh.get("warp_map")
    base_file = rgh.get("base_map") or s.get("base_map")
    det_file = rgh.get("detail_map") or (s.get("detail") or {}).get("primary")

    si_tex = texture(si_file) if (si_file and not _is_reach_standin_tex(si_file)) else None
    ov_tex = texture(ov_file) if (ov_file and not _is_reach_standin_tex(ov_file)) else None
    ov_det_tex = texture(ov_det_file) if (ov_det_file and not _is_reach_standin_tex(ov_det_file)) else None
    mask_tex = texture(mask_file) if (mask_file and not _is_reach_standin_tex(mask_file)) else None
    warp_tex = texture(warp_file) if (warp_file and not _is_reach_standin_tex(warp_file)) else None
    base_tex = texture(base_file) if (base_file and not _is_reach_standin_tex(base_file)) else None
    det_tex = texture(det_file) if (det_file and not _is_reach_standin_tex(det_file)) else None

    base_uv_baked = bool(s.get("base_uv_baked"))
    raw_base_xf = _xf(rgh.get("base_xform"), [1.0, 1.0, 0.0, 0.0])
    baked_uv_scale = s.get("base_uv_scale") or [1.0, 1.0]
    bsx = (
        float(baked_uv_scale[0])
        if base_uv_baked and rgh.get("base_xform") is None and len(baked_uv_scale) >= 2 and abs(float(baked_uv_scale[0])) > 1e-6
        else (raw_base_xf[0] if base_uv_baked and abs(raw_base_xf[0]) > 1e-6 else 1.0)
    )
    bsy = (
        float(baked_uv_scale[1])
        if base_uv_baked and rgh.get("base_xform") is None and len(baked_uv_scale) >= 2 and abs(float(baked_uv_scale[1])) > 1e-6
        else (raw_base_xf[1] if base_uv_baked and abs(raw_base_xf[1]) > 1e-6 else 1.0)
    )

    def _rel_xf(raw, fallback):
        xf = _xf(raw, fallback)
        if base_uv_baked and raw is not None:
            return [xf[0] / bsx, xf[1] / bsy, xf[2], xf[3]]
        return xf

    si_xf = _rel_xf(rgh.get("self_illum_xform"), [1.0, 1.0, 0.0, 0.0])
    ov_xf = _rel_xf(rgh.get("overlay_xform"), [1.0, 1.0, 0.0, 0.0])
    ov_det_xf = _rel_xf(rgh.get("overlay_detail_xform"), [1.0, 1.0, 0.0, 0.0])
    mask_xf = _rel_xf(rgh.get("mask_xform"), [1.0, 1.0, 0.0, 0.0])
    warp_xf = _rel_xf(rgh.get("warp_xform"), [1.0, 1.0, 0.0, 0.0])
    base_xf = [1.0, 1.0, raw_base_xf[2], raw_base_xf[3]] if base_uv_baked else raw_base_xf
    det_xf = _rel_xf(rgh.get("detail_xform"), [1.0, 1.0, 0.0, 0.0])
    na_xf = _xf(rgh.get("noise_a_xform"), [1.0, 1.0, 0.0, 0.0])
    nb_xf = _xf(rgh.get("noise_b_xform"), [1.0, 1.0, 0.0, 0.0])

    if rgh and ("emissive_intensity" in rgh or "tint" in rgh):
        raw_rgb = [max(0.0, float(v)) for v in (rgh.get("tint") or [1.0, 1.0, 1.0])[:3]]
        intensity = max(0.0, float(rgh.get("emissive_intensity") if rgh.get("emissive_intensity") is not None else 1.0))
    else:
        raw_rgb = [max(0.0, float(v)) for v in (si.get("on_color") or [1.0, 1.0, 1.0])[:3]]
        intensity = 1.0
    peak = max(raw_rgb) if raw_rgb else 0.0
    if peak > 1.0:
        norm_rgb = [c / peak for c in raw_rgb]
        intensity *= peak
    else:
        norm_rgb = raw_rgb if peak > 1e-4 else [1.0, 1.0, 1.0]
    hdr_exposure = round(max(1.0, min(intensity, 16.0)) * (1.25 if enable_pbr else 1.0), 3)

    scan_scroll = [float(v) for v in (rgh.get("scanline_scroll") or [0.0, 0.0])[:2]]
    si_scroll = [float(v) for v in (rgh.get("self_illum_scroll") or [0.0, 0.0])[:2]]
    scan_speed = float(rgh.get("scanline_speed") or 0.0)
    if abs(scan_scroll[0]) <= 1e-6 and abs(scan_scroll[1]) <= 1e-6 and abs(scan_speed) > 1e-6:
        scan_scroll = [0.0, scan_speed]

    si_mode = str(rgh.get("self_illum_mode") or "")
    has_distinct_overlay = bool(ov_tex and ov_tex != si_tex)

    if si_mode in ("plasma", "palettized_plasma", "palettized_plasma_change_color"):
        na = texture(rgh.get("noise_map_a"))
        nb = texture(rgh.get("noise_map_b"))
        mk = mask_tex or texture(rgh.get("mask_map"))
        if na and nb and mk:
            entry["parent"] = master("M_CE_H3Plasma")
            for k, tval in (("NoiseA", na), ("NoiseB", nb), ("Mask", mk)):
                tex[k] = tval
            vec["XformA"] = na_xf
            vec["XformB"] = nb_xf
            vec["XformM"] = mask_xf
            for sk in ("ScrollA", "ScrollB", "ScrollM"):
                vec[sk] = [0.0, 0.0, 0.0, 0.0]
            if ov_tex:
                tex["Overlay"] = ov_tex
                vec["XformO"] = ov_xf
                vec["ScrollO"] = [scan_scroll[0], scan_scroll[1], 0.0, 0.0]
                ov_t = [float(v) for v in (rgh.get("overlay_tint") or [1.0, 1.0, 1.0])[:3]]
                ovi = rgh.get("overlay_intensity")
                ov_i = float(ovi if ovi is not None else 1.0)
                vec["OverlayColor"] = [ov_t[0] * ov_i, ov_t[1] * ov_i, ov_t[2] * ov_i, 1.0]
                sc["OverlayMode"] = 1.0 if rgh.get("overlay_mode") == "multiply" else 0.0
            gain = min(max(intensity, 1.0), 16.0)
            col = [norm_rgb[0] * gain, norm_rgb[1] * gain, norm_rgb[2] * gain, 1.0]
            vec["ColorMedium"] = col
            vec["ColorSharp"] = col
            vec["ColorWide"] = [norm_rgb[0] * gain * 0.5, norm_rgb[1] * gain * 0.5, norm_rgb[2] * gain * 0.5, 1.0]
            vec["Thinness"] = [16.0, 32.0, 4.0, 0.0]
            sc["Intensity"] = gain
            sc["Exposure"] = hdr_exposure
            return

    if si_mode == "multilayer_additive" and si_tex and not has_distinct_overlay:
        entry["parent"] = master("M_CE_H3Holo")
        tex["Map"] = si_tex
        vec["Xform"] = si_xf
        vec["Scroll"] = [si_scroll[0], si_scroll[1], 0.0, 0.0]
        if warp_tex:
            tex["Warp"] = warp_tex
            vec["XformWarp"] = warp_xf
            wa = [float(v) for v in (rgh.get("warp_amount") or [0.0, 0.0])[:2]]
            vec["WarpAmount"] = [wa[0], wa[1], 0.0, 0.0]
        vec["Layer"] = [
            float(rgh.get("layer_depth") or 0.07),
            float(rgh.get("layer_contrast") or 1.0),
            0.0,
            min(4.0, max(1.0, float(rgh.get("layers_of_4") or 4.0))),
        ]
        vec["Shape"] = [
            float(rgh.get("texcoord_aspect_ratio") or 1.0),
            float(rgh.get("depth_darken") if rgh.get("depth_darken") is not None else 0.95),
            0.0,
            0.0,
        ]
        gain = min(max(intensity, 1.0), 16.0)
        vec["Colour"] = [norm_rgb[0] * gain, norm_rgb[1] * gain, norm_rgb[2] * gain, 1.0]
        efp = float(rgh.get("edge_fade_power") or 0.0)
        sc["EdgeFade"] = 1.0 if efp > 0.0 else 0.0
        if efp > 0.0:
            vec["FadeCentre"] = [float(v) for v in (rgh.get("edge_fade_center_tint") or [1, 1, 1])[:3]] + [1.0]
            vec["FadeEdge"] = [float(v) for v in (rgh.get("edge_fade_edge_tint") or [0, 0, 0])[:3]] + [1.0]
            sc["FadePower"] = efp
        sc["Exposure"] = hdr_exposure
        return

    bm = rgh.get("blend_mode")
    if bm == 2:
        parent_name, ce_blend = "M_CE_TransparentMulTwoSided", 1.0
    elif bm == 4:
        parent_name, ce_blend = "M_CE_TransparentMulTwoSided", 2.0
    elif bm == 3 and si_mode == "off":
        parent_name, ce_blend = "M_CE_TransparentAlphaTwoSided", 0.0
    else:
        parent_name, ce_blend = "M_CE_TransparentAddTwoSided", 3.0
    entry["parent"] = master(parent_name)

    primary = si_tex or ov_tex or base_tex or texture(s.get("base_map"))
    stages = []
    if primary:
        if primary == si_tex:
            p_xf, p_scroll = si_xf, si_scroll
        elif primary == ov_tex:
            p_xf, p_scroll = ov_xf, scan_scroll
        else:
            p_xf, p_scroll = base_xf, scan_scroll
        stages.append((primary, p_xf, p_scroll, 0.0, 0.0))
    if ov_tex and ov_tex != primary:
        ov_fn = 2.0 if rgh.get("overlay_mode") == "multiply" else 4.0
        stages.append((ov_tex, ov_xf, scan_scroll, ov_fn, 2.0 if ov_fn == 2.0 else 4.0))
    if ov_det_tex and ov_det_tex != primary and len(stages) < 4:
        stages.append((ov_det_tex, ov_det_xf, scan_scroll, 3.0, 2.0))
    elif det_tex and det_tex != primary and len(stages) < 4:
        stages.append((det_tex, det_xf, [0.0, 0.0], 3.0, 2.0))
    if mask_tex and mask_tex != primary and len(stages) < 4:
        stages.append((mask_tex, mask_xf, [0.0, 0.0], 2.0, 2.0))
    if not stages:
        stages.append((DEFAULT_WHITE, [1.0, 1.0, 0.0, 0.0], [0.0, 0.0], 0.0, 0.0))

    color_fns, alpha_fns = [0.0] * 4, [0.0] * 4
    for i, (tval, xform, scroll_xy, cf, af) in enumerate(stages):
        tex[f"Map{i}"] = tval
        vec[f"Stage{i}Xform"] = xform
        vec[f"Stage{i}UAnim"] = _scroll_anim_vec(scroll_xy[0])
        vec[f"Stage{i}VAnim"] = _scroll_anim_vec(scroll_xy[1])
        vec[f"Stage{i}RAnim"] = [0.0, 0.0, 0.0, 0.0]
        vec[f"Stage{i}Misc"] = [0.0, 0.0, 0.0, 0.0]
        if i > 0:
            color_fns[i - 1] = cf
            alpha_fns[i - 1] = af
    vec["StageColorFunctions"] = color_fns
    vec["StageAlphaFunctions"] = alpha_fns
    sc["StageCount"] = float(len(stages))
    sc["ChicagoFlags"] = 4.0
    sc["BlendFunction"] = ce_blend
    sc["FadeMode"] = 2.0 if float(rgh.get("edge_fade_power") or 0.0) > 0.0 else 0.0
    vec["Tint"] = [2.0, 2.0, 2.0, 1.0] if ce_blend == 2.0 else [norm_rgb[0], norm_rgb[1], norm_rgb[2], 1.0]
    if ce_blend not in (1.0, 2.0):
        sc["H3Glow"] = 1.0
        sc["Exposure"] = hdr_exposure


def stencil_shader(shader, image):
    """Select the staged overlay for a static prop without changing other
    instances of the same shader."""
    frames = shader.get("h2_stencils") or []
    if not 0 <= image < len(frames):
        raise ValueError(f"Missing stencil image {image} for {shader.get('tag_path')}")
    png = frames[image]["overlay"]
    selected = copy.deepcopy(shader)
    selected["base_map"] = selected["tag"]["maps"][0]["map"]["file"] = png
    return selected


def chicago(entry, s, texture, cube):
    """shader_transparent_chicago(_extended) on the transparent masters, every
    field of the tag (halo2ue's `tag`, docs/ce_map_conversion.md,
    "Transparent shaders"): each map with its transform, animation and flags,
    the colour/alpha chain, the first map type, the framebuffer blend and
    fade, the alpha-test, decal and two-sided flags. An extended shader draws
    its four-stage maps, or its two-stage ones when it has none. A map with
    no bitmap keeps its place (CE binds a white default)."""
    t = s.get("tag") or {}
    blend = t.get("framebuffer_blend_function", s.get("framebuffer_blend_function", 0))
    # A staging from before halo2ue wrote `tag` has the flags as shader_flags.
    flags = t.get("flags", s.get("shader_flags", 0))
    # Two-sided (bit 2) is a master variant: an instance cannot change it.
    variant = "TwoSided" if flags & 4 else ""
    entry["parent"] = master(f"M_CE_Transparent{BLEND_PARENTS.get(blend, 'Alpha')}{variant}")
    maps = t.get("maps") or t.get("four_stage_maps") or t.get("two_stage_maps") or []
    if not t:
        # A staging from before halo2ue wrote `tag`: its stage summary.
        for st in s.get("chicago_stages") or []:
            u, v = st.get("u_animation") or [0, 0, 0, 0], st.get("v_animation") or [0, 0, 0, 0]
            maps.append({"map": {"file": st.get("map")}, "color_function": st.get("color_function", 0),
                         "alpha_function": st.get("alpha_function", 0),
                         "map_u_scale": st.get("u_scale"), "map_v_scale": st.get("v_scale"),
                         "map_u_offset": st.get("u_offset", 0.0), "map_v_offset": st.get("v_offset", 0.0),
                         "map_rotation": st.get("rotation", 0.0),
                         "u_animation_function": u[0], "u_animation_period": u[1],
                         "u_animation_phase": u[2], "u_animation_scale": u[3],
                         "v_animation_function": v[0], "v_animation_period": v[1],
                         "v_animation_phase": v[2], "v_animation_scale": v[3]})
    maps = maps[:4]
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    if not maps:
        maps = [{"map": {"file": s.get("base_map")}}]
    functions, alpha_functions = [0.0] * 4, [0.0] * 4
    for i, m in enumerate(maps):
        tex[f"Map{i}"] = texture((m.get("map") or {}).get("file"))
        vec[f"Stage{i}Xform"] = [m.get("map_u_scale") or 1.0, m.get("map_v_scale") or 1.0,
                                 m.get("map_u_offset", 0.0), m.get("map_v_offset", 0.0)]
        for axis, key in (("U", "u"), ("V", "v"), ("R", "rotation")):
            vec[f"Stage{i}{axis}Anim"] = [m.get(f"{key}_animation_function", 0), m.get(f"{key}_animation_period", 0.0),
                                          m.get(f"{key}_animation_phase", 0.0), m.get(f"{key}_animation_scale", 0.0)]
        centre = m.get("rotation_animation_center") or [0.0, 0.0]
        mf = int(m.get("flags", 0))
        if t.get("is_generic") or t.get("stages"):
            # Remap `sotr` `GENERIC_MAP` flags (bits 0..2: unfiltered, u-clamp, v-clamp)
            # into `CHICAGO_MAP` layout (bit 0 unfiltered, bit 2 u-clamp, bit 3 v-clamp)
            # so `sotr` -> `chicago` fallbacks never set `alpha_replicate` (bit 1).
            mf = (mf & 1) | ((mf & 6) << 1)
        vec[f"Stage{i}Misc"] = [m.get("map_rotation", 0.0), centre[0], centre[1], float(mf)]
        functions[i] = m.get("color_function", 0)
        alpha_functions[i] = m.get("alpha_function", 0)
    vec["StageColorFunctions"] = functions
    vec["StageAlphaFunctions"] = alpha_functions
    sc["StageCount"] = len(maps)
    sc["ChicagoFlags"] = float(flags)
    sc["BlendFunction"] = float(blend)
    sc["FadeMode"] = float(t.get("framebuffer_fade_mode", 0))
    first = t.get("first_map_type", 0)
    if first:
        cube_map = cube((maps[0].get("map") or {}).get("faces"))
        if cube_map:
            sc["FirstMapType"] = float(first)
            tex["Map0Cube"] = cube_map
    if blend == 2:
        vec["Tint"] = [2.0, 2.0, 2.0, 1.0]
    if blend == 7:
        sc["Premultiply"] = 1.0
    # Keep the real cloud textures bound when the additive layer is dark
    # at rest. A missing texture otherwise samples the master's white map.
    if blend == 3 and s.get("h2_additive_fade") == 0:
        vec["Tint"] = [0.0, 0.0, 0.0, 1.0]
    if not any(tex.get(f"Map{i}") for i in range(len(maps))) and not tex.get("Map0Cube"):
        # No bitmap on any map (Danger Canyon's white_light: a null
        # reference). CE draws nothing there; the master's default white map
        # made it a solid white box. A zero tint adds nothing, and the
        # additive master keeps it out of the alpha.
        entry["parent"] = master(f"M_CE_TransparentAdd{variant}")
        sc["BlendFunction"] = 3.0
        vec["Tint"] = [0.0, 0.0, 0.0, 1.0]
    for k in [k for k, v in tex.items() if not v]:
        del tex[k]


def argb_to_rgba(c):
    """A tag's ARGB colour (a, r, g, b) as RGBA."""
    c = list(c or [0.0, 0.0, 0.0, 0.0])
    return [c[1], c[2], c[3], c[0]]


# The noise every stock plasma shader uses, which M_CE_Plasma carries itself
# (build_ce_materials.py build_plasma, MJ_PLASMA_NOISE).
PLASMA_DEFAULT_NOISE = "characters\\elite\\bitmaps\\plasma shield noise"


def plasma(entry, s, textures_dir, texture):
    """shader_transparent_plasma on M_CE_Plasma: its tints and brightness,
    and each noise map's scale, period and drift (halo2ue's shader `tag`).
    A noise map other than the master's own goes in as a volume atlas: MCC's
    tag where the HEK has it (mcc_tags.volume_atlas), else halo2ue's export,
    one slice, its border wrapped."""
    import numpy as np
    from PIL import Image
    t = s["tag"]
    entry["parent"] = master("M_CE_Plasma")
    vec = entry["vectors"]

    def tint(key):
        c = list(t.get(f"{key}_tint_color") or [1, 1, 1])
        b = t.get(f"{key}_brightness", 1.0)
        return [c[0] * b, c[1] * b, c[2] * b, 1.0]

    vec["PlasmaPerpendicular"] = tint("perpendicular")
    vec["PlasmaParallel"] = tint("parallel")
    for which, prefix in (("A", "primary"), ("B", "secondary")):
        vec[f"PlasmaNoise{which}"] = [t.get(f"{prefix}_noise_map_scale", 1.0),
                                      t.get(f"{prefix}_animation_period", 1.0), 0.0, 0.0]
        vec[f"PlasmaNoise{which}Dir"] = list(t.get(f"{prefix}_animation_direction") or [0, 0, 0]) + [0.0]
        ref = t.get(f"{prefix}_noise_map") or {}
        path = ref.get("path") or ""
        if not path or path.lower() == PLASMA_DEFAULT_NOISE:
            continue
        import mcc_tags
        stem = mcc_tags.stem_for(path) + "_volume"
        info = mcc_tags.volume_atlas(path, os.path.join(textures_dir, stem + ".png"))
        if not info and ref.get("file") and os.path.exists(os.path.join(textures_dir, ref["file"])):
            img = np.asarray(Image.open(os.path.join(textures_dir, ref["file"])).convert("RGBA"))
            Image.fromarray(np.pad(img, ((1, 1), (1, 1), (0, 0)), mode="wrap"), "RGBA").save(
                os.path.join(textures_dir, stem + ".png"))
            info = {"file": stem + ".png", "tile": [img.shape[1], img.shape[0]], "cols": 1, "depth": 1}
        if info:
            entry["textures"][f"Noise{which}Map"] = texture(info["file"])
            vec[f"PlasmaAtlas{which}"] = [info["tile"][0], info["tile"][1], info["cols"], info["depth"]]


def _apply_generic_combiner(entry, t, files, texture):
    """Populate `M_CE_Transparent*` `GENERIC_CODE` combiner stage parameters from
    a parsed `sotr` tag dict `t` and staged map filenames `files`."""
    blend = t.get("framebuffer_blend_function", 0)
    flags = t.get("flags", 0)
    variant = "TwoSided" if flags & 4 else ""
    entry["parent"] = master(f"M_CE_Transparent{BLEND_PARENTS.get(blend, 'Alpha')}{variant}")
    sc, vec, tex = entry["scalars"], entry["vectors"], entry["textures"]
    maps = (t.get("maps") or [])[:4]
    for i, (m, png) in enumerate(zip(maps, files)):
        if png:
            tex[f"Map{i}"] = texture(png)
        vec[f"Stage{i}Xform"] = [m.get("map_u_scale") or 1.0, m.get("map_v_scale") or 1.0,
                                 m.get("map_u_offset", 0.0), m.get("map_v_offset", 0.0)]
        for axis, key in (("U", "u"), ("V", "v"), ("R", "rotation")):
            vec[f"Stage{i}{axis}Anim"] = [m.get(f"{key}_animation_function", 0), m.get(f"{key}_animation_period", 0.0),
                                          m.get(f"{key}_animation_phase", 0.0), m.get(f"{key}_animation_scale", 0.0)]
        centre = m.get("rotation_animation_center") or [0.0, 0.0]
        # A generic map's flags are unfiltered, u-clamped, v-clamped (bits
        # 0-2); the masters read a chicago map's (clamps at bits 2 and 3).
        mf = m.get("flags", 0)
        vec[f"Stage{i}Misc"] = [m.get("map_rotation", 0.0), centre[0], centre[1],
                                float((mf & 1) | ((mf & 6) << 1))]
    stages = t["stages"][:7]
    for s_idx, st in enumerate(stages):
        packed = lambda kind: [float(st[f"{kind}_input_{x}"] + 32 * st[f"{kind}_input_{x}_mapping"]) for x in "abcd"]
        vec[f"GenCI{s_idx}"] = packed("color")
        vec[f"GenAI{s_idx}"] = packed("alpha")
        vec[f"GenCO{s_idx}"] = [float(st["color_output_ab"] + 16 * st["color_output_ab_function"]),
                                float(st["color_output_cd"] + 16 * st["color_output_cd_function"]),
                                float(st["color_output_ab_cd_mux_sum"]), float(st["color_output_mapping"])]
        vec[f"GenAO{s_idx}"] = [float(st["alpha_output_ab"]), float(st["alpha_output_cd"]),
                                float(st["alpha_output_ab_cd_mux_sum"]), float(st["alpha_output_mapping"])]
        vec[f"GenK0{s_idx}"] = argb_to_rgba(st["color0_animation_lower_bound"])
        vec[f"GenK0Hi{s_idx}"] = argb_to_rgba(st["color0_animation_upper_bound"])
        vec[f"GenK1{s_idx}"] = argb_to_rgba(st["color1"])
        vec[f"GenKA{s_idx}"] = [float(st["color0_animation_function"]), st["color0_animation_period"],
                                float(st["flags"]), 0.0]
    sc["GenericStages"] = float(len(stages))
    sc["StageCount"] = float(len(maps))
    sc["ChicagoFlags"] = float(flags)
    sc["BlendFunction"] = float(blend)
    # MCC's generic pixel shader applies no framebuffer fade of its own; a
    # stage that wants one reads v1.
    sc["FadeMode"] = 0.0
    if blend == 2:
        vec["Tint"] = [2.0, 2.0, 2.0, 1.0]
    if blend == 7:
        sc["Premultiply"] = 1.0
    for k in [k for k, v in tex.items() if not v]:
        del tex[k]
    return True


def generic_from_tag(entry, t, texture):
    """Consume an embedded `sotr` register-combiner tag directly from
    `materials.json` (staged by `blam-cache::h1::shader` from MCC `.map` caches)
    without requiring HCEEK tags on disk."""
    if os.environ.get("MCC_GENERIC", "1") == "0":
        return False
    if not isinstance(t, dict) or not t.get("stages") or t.get("first_map_type", 0):
        return False
    if any(st.get("color0_source") for st in t["stages"]):
        return False
    maps = (t.get("maps") or [])[:4]
    files = [((m.get("map") or {}).get("file")) for m in maps]
    # Decline cleanly if any referenced bitmap failed to stage/resolve.
    for png in files:
        if png and not texture(png):
            return False
    return _apply_generic_combiner(entry, t, files, texture)


def generic(entry, tag_path, texture, textures_dir):
    """MCC's shader_transparent_generic for a chicago shader the PC port made
    of it (mcc_tags.py; docs/ce_map_conversion.md, "MCC's generic shaders"),
    on the same transparent masters (GENERIC_CODE): each map's bitmap from
    MCC's tags (exported beside the map's own as `mcc_...`), transform and
    animation as a chicago map's, and every combiner stage. False, and the
    entry untouched, when MCC has no such shader or a map's bitmap cannot be
    exported (a cube map, a missing tag): the chicago shader is drawn."""
    import mcc_tags
    if os.environ.get("MCC_GENERIC", "1") == "0" or not tag_path:
        return False
    try:
        t = mcc_tags.generic_shader(tag_path)
    except (OSError, ValueError, struct.error) as e:
        print(f"  MCC generic {tag_path}: {e}", file=sys.stderr)
        return False
    if not t or not t.get("stages") or t.get("first_map_type", 0):
        return False
    # A stage whose colour 0 follows one of the object's functions (source A-D
    # out: the field generator's shield, the power-ups, the holo controls)
    # needs the object's live state, which the material cannot read: drawn
    # without it the shield came out white or red where Halo PC's chicago
    # stand-in and MCC both draw it purple (Gephyrophobia, 2026-10-09). The
    # chicago shader is drawn instead.
    if any(st.get("color0_source") for st in t["stages"]):
        return False
    maps = (t.get("maps") or [])[:4]
    files = []
    for m in maps:
        ref = (m.get("map") or {}).get("path")
        if not ref:
            files.append(None)
            continue
        # Written every run, so a fix to the writer reaches a rebuild.
        png = mcc_tags.write_bitmap(ref, textures_dir, mcc_tags.stem_for(ref))
        if not png:
            print(f"  MCC generic {tag_path}: bitmap {ref} not exported, drawn as chicago", file=sys.stderr)
            return False
        files.append(png)
    return _apply_generic_combiner(entry, t, files, texture)


def device(entry, motion, part, mesh, delta):
    """A machine's moving part (merge_ce_scene.py device_motion) on the
    device variant of its master: the motion in Unreal centimetres, and the
    bounds scale its mesh needs to stay drawn wherever the part goes (a
    World Position Offset moves it outside the mesh's own bounds). `part`
    and `mesh` are the glTF boxes (min, max) of the part and of its mesh."""
    def ue(v, offset=True):
        # glTF metres (x, y, z) are Unreal (x, z, y) x 100; the map's own
        # move (its sbsp transform's delta, CE world units) on positions.
        out = [v[0] * 100.0, v[2] * 100.0, v[1] * 100.0]
        if offset:
            out = [out[0] + delta[0] * 304.8, out[1] - delta[1] * 304.8, out[2] + delta[2] * 304.8]
        return out
    entry["parent"] = master(entry["parent"].rsplit(".", 1)[-1] + "Device")
    vec = entry["vectors"]
    vec["DevicePivot"] = ue(motion["pivot"]) + [0.0]
    vec["DeviceT0"] = ue(motion["t0"], False) + [0.0]
    vec["DeviceT1"] = ue(motion["t1"], False) + [0.0]
    vec["DeviceMotion"] = [motion["s0"], motion["s1"], motion["period"], motion["position"]]
    pivot = [motion["pivot"][i] for i in range(3)]
    lo, hi = [list(v) for v in mesh]
    for sc in (motion["s0"], motion["s1"], 1.0):
        for t in (motion["t0"], motion["t1"]):
            for corner in (part[0], part[1]):
                for i in range(3):
                    v = pivot[i] + (corner[i] - pivot[i]) * sc + t[i]
                    lo[i], hi[i] = min(lo[i], v), max(hi[i], v)
    centre = [(a + b) / 2 for a, b in zip(*mesh)]
    half = [max((b - a) / 2, 1.0) for a, b in zip(*mesh)]
    need = max(max(c - l, h - c) / e for c, l, h, e in zip(centre, lo, hi, half))
    entry["bounds_scale"] = round(max(1.0, need) + 0.05, 2)


def gltf_boxes(scene):
    """Each material's box and the whole mesh's, glTF metres, from the
    POSITION accessors' bounds."""
    with open(scene, encoding="utf-8") as _fh:
        g = json.load(_fh)
    boxes, lo, hi = {}, [math.inf] * 3, [-math.inf] * 3
    for mesh in g.get("meshes", []):
        for prim in mesh["primitives"]:
            acc = g["accessors"][prim["attributes"]["POSITION"]]
            if "min" not in acc:
                continue
            name = g["materials"][prim["material"]]["name"] if "material" in prim else None
            b = boxes.setdefault(name, [[math.inf] * 3, [-math.inf] * 3])
            for i in range(3):
                b[0][i], b[1][i] = min(b[0][i], acc["min"][i]), max(b[1][i], acc["max"][i])
                lo[i], hi[i] = min(lo[i], acc["min"][i]), max(hi[i], acc["max"][i])
    return boxes, (lo, hi)


def add_authored_extra_slots(path, library, materials, slots, gltf_materials):
    """Add explicit, validated native-only roles before applying the palette.

    These faces bypass CE's BSP, so their shaders need not occur in the CE
    staging's materials.json. They still must name an exact map-owned tag and
    have a real primitive; unreferenced or unknown materials cannot make the
    palette's required-role check pass. Existing CE slots are never replaced.
    """
    if not library:
        raise ValueError("--authored-extra-gltf requires --surface-library")
    from authored_surfaces import load_library
    by_tag = {entry['tag'] for entry in load_library(library).values()}
    with open(path, encoding='utf-8') as stream:
        extra = json.load(stream)
    extra_materials = extra.get('materials') if isinstance(extra, dict) else None
    meshes = extra.get('meshes') if isinstance(extra, dict) else None
    if not isinstance(extra_materials, list) or not extra_materials or not isinstance(meshes, list):
        raise ValueError('Authored extra glTF needs materials and meshes')
    used = set()
    for mesh in meshes:
        if not isinstance(mesh, dict) or not isinstance(mesh.get('primitives'), list):
            raise ValueError('Invalid authored extra glTF mesh')
        for primitive in mesh['primitives']:
            index = primitive.get('material') if isinstance(primitive, dict) else None
            if type(index) is not int or not 0 <= index < len(extra_materials):
                raise ValueError('Authored extra primitive has no valid material')
            used.add(index)
    if used != set(range(len(extra_materials))):
        raise ValueError('Every authored extra material must be used by a primitive')

    names = {str(mat.get('name', '')).lower() for mat in gltf_materials}
    slot_names = {str(slot.get('name', '')).lower() for slot in slots}
    pending = []
    for mat in extra_materials:
        if not isinstance(mat, dict):
            raise ValueError('Invalid authored extra material')
        name = mat.get('name')
        if not isinstance(name, str) or not re.fullmatch(r'[A-Za-z][A-Za-z0-9_]*', name):
            raise ValueError('Authored extra material needs a safe, nonempty name')
        key = name.lower()
        slot_name = asset_name('', name)
        if key in names or slot_name.lower() in slot_names:
            raise ValueError('Authored extra material name collides with another slot: ' + name)
        extras = mat.get('extras')
        halo = extras.get('halo') if isinstance(extras, dict) else None
        tag = halo.get('tag_path') if isinstance(halo, dict) else None
        if not isinstance(tag, str) or tag.replace(chr(92), '/').lower() not in by_tag:
            raise ValueError('Authored extra material must name an exact library tag: ' + name)
        names.add(key)
        slot_names.add(slot_name.lower())
        pending.append((mat, name, slot_name))

    # Validate the complete input before changing any existing list.
    for mat, name, slot_name in pending:
        gltf_materials.append(mat)
        materials.append({'name': slot_name})
        slots.append({'name': slot_name, 'pattern': name.lower() + '$', 'material': {}})


def load_stage_ir_materials(staging):
    """Load optional typed dual-path `stage_ir.json` material table, indexed by
    both material key and normalized tag_path, or {} when absent."""
    ir_path = os.path.join(staging, "stage_ir.json")
    if not os.path.exists(ir_path):
        return {}, {}
    with open(ir_path, encoding="utf-8") as _fh:
        doc = json.load(_fh)
    by_key = doc.get("materials") or {}
    by_tag = {}
    for m in by_key.values():
        tp = m.get("tag_path")
        if tp:
            by_tag[tp.replace("\\", "/").lower()] = m
    return by_key, by_tag


def apply_ue5_pbr_hints(entry, ir_mat):
    """Apply opt-in UE5 PBR surface response (`Surface` / `SurfaceMetal` on
    M_CE_Environment*) from `stage_ir.json`'s typed `MaterialIr.pbr`.

    Leaves classic defaults untouched unless `--pbr` or `--render-mode ue5` is
    explicitly enabled, and never overwrites an existing `Surface` override."""
    if not ir_mat:
        return False
    leaf = str(entry.get("parent", "")).rsplit(".", 1)[-1]
    # Exclude M_CE_EnvironmentTerrain (its Base is the RGBA splat mask) and
    # M_CE_EnvironmentMaskedTwoSided (alpha-tested foliage/pine needles stay matte).
    if not leaf.startswith("M_CE_Environment") or leaf in ("M_CE_EnvironmentTerrain", "M_CE_EnvironmentMaskedTwoSided"):
        return False
    pbr = ir_mat.get("pbr") or {}
    vecs = entry.setdefault("vectors", {})
    if "Surface" in vecs:
        return False
    if float((entry.get("scalars") or {}).get("Gen4Material", 0.0)) > 0.5:
        return False
    classic = ir_mat.get("classic") or {}
    h3l = (classic.get("h3_lighting") or {})
    gen4 = (classic.get("gen4_material") or {})
    raw_rough = (
        gen4.get("roughness") if isinstance(gen4, dict) and gen4.get("roughness") is not None
        else h3l.get("roughness") if isinstance(h3l, dict) and h3l.get("roughness") is not None
        else pbr.get("roughness_estimate", 0.8)
    )
    raw_metal = (
        gen4.get("metallic") if isinstance(gen4, dict) and gen4.get("metallic") is not None
        else pbr.get("metallic_estimate", 0.0)
    )
    rough = max(0.05, min(1.0, float(raw_rough)))
    metal = max(0.0, min(1.0, float(raw_metal)))
    spec = max(0.0, min(1.0, float(pbr.get("specular_level", 0.35))))
    # Glossy high-specular h3_lighting materials (e.g. Reach atrium chrome/stone sculptures
    # with roughness <= 0.15 and sharp Fresnel powers >= 50) lose metallic reflection when
    # SurfaceMetal stays near zero on a dark diffuse map. Lift metallic/coat response so
    # Lumen planar/screen reflections catch their silhouette instead of reading flat black.
    spec_power = max(
        float((h3l.get("normal_power") if isinstance(h3l, dict) else None) or 0.0),
        float((h3l.get("glancing_power") if isinstance(h3l, dict) else None) or 0.0),
    )
    if rough <= 0.15 and spec_power >= 50.0:
        metal = max(metal, 0.45)
    # Surface = (on/strength, relief_slope, base_roughness, wear_amount)
    # SurfaceMetal = (metallic, iridescence, kit_tile_cm=0, plate_roughness)
    on_strength = max(0.25, min(1.0, spec * 1.4 + metal * 0.5))
    if rough <= 0.15 and spec_power >= 50.0:
        on_strength = max(on_strength, 0.75)
    relief = 2.2
    wear = 0.25 if metal >= 0.35 else 0.1
    vecs["Surface"] = [round(on_strength, 3), relief, round(rough, 3), wear]
    vecs["SurfaceMetal"] = [round(metal, 3), 0.0, 0.0, round(rough, 3)]
    return True


def _read_atmo_lut(path):
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8") as _fh:
        doc = json.load(_fh)
    atmo = doc.get("atmosphere_ext") or (doc.get("lighting") or {}).get("atmosphere_ext") or {}
    return atmo.get("color_grading_lut")


def register_color_grading_lut(staging, textures_dir, textures):
    """Register a staged Gen 4 cfxs 3D color-grading LUT strip (`__lut.png`) for UE5 LUT cooking."""
    lut_png = _read_atmo_lut(os.path.join(staging, "manifest.json")) or _read_atmo_lut(
        os.path.join(staging, "stage_ir.json")
    )
    if not lut_png:
        return None
    lut_path = os.path.join(textures_dir, lut_png)
    if not os.path.exists(lut_path):
        return None
    t = asset_name("T_", os.path.splitext(lut_png)[0])
    textures.setdefault(t, {"file": os.path.abspath(lut_path), "name": t, "lut": True})
    return t


def default_bsp_scenes(staging):
    """Return active initial-zone-set `bsp/bsp_{i}.gltf` files for standalone material spec generation."""
    bsp_dir = os.path.join(staging, "bsp")
    zs_path = os.path.join(staging, "zone_sets.json")
    if os.path.exists(zs_path):
        try:
            with open(zs_path, encoding="utf-8") as _fh:
                doc = json.load(_fh)
        except (OSError, ValueError):
            doc = {}
        sets = doc.get("zone_sets") or []
        init_idx = doc.get("initial_zone_set", 0)
        chosen = next((z for z in sets if isinstance(z, dict) and z.get("index") == init_idx), None)
        if chosen is None and sets:
            chosen = sets[0]
        raw = []
        if isinstance(chosen, dict):
            if chosen.get("bsp_indices"):
                raw = [int(i) for i in chosen["bsp_indices"]]
            elif chosen.get("bsp_mask") is not None:
                mask = int(chosen["bsp_mask"])
                count = len(doc.get("bsps") or []) or 64
                raw = [i for i in range(count) if (mask >> i) & 1]
        paths = [os.path.join(bsp_dir, f"bsp_{i}.gltf")
                 for i in dict.fromkeys(raw) if os.path.exists(os.path.join(bsp_dir, f"bsp_{i}.gltf"))]
        if paths:
            return paths
    return [os.path.join(bsp_dir, "bsp_0.gltf")]


def unlit_bump(s):
    """Whether an environment shader's bump map is one Custom Edition never
    lit, to be left out.

    Xbox and MCC darken the lightmap by the bump; Custom Edition does not, and
    shows a bump only under dynamic lights (flashlights, plasma, a light a
    scenery object carries: Night-Lockout's panel seams show in its lamp-lit
    rooms and not on its sunlit walls). A bump the map carries
    itself (`map_owned`, blam-cache h1 bitmap.rs) was made there, so its author
    never saw it on the baked light: Mystic's cave rock, a steep noisy one,
    drew at a third of its brightness, and Unreal's sun caught single texels
    of it as white specks (2026-12-22). A bump from the game's shared bitmaps
    is Bungie's, made for the Xbox, and stays, as on every stock map. So does
    one whose alpha the surface needs: a cutout, or a specular or reflection
    mask. The cost: Unreal lights a surface with one normal, so dynamic lights
    lose the bump here as well."""
    bump = s.get("bump") or {}
    refl = s.get("reflection") or {}
    shiny = (s.get("specular") or {}).get("brightness", 0) > 0 or refl.get("perp_brightness", 0) > 0 or \
        refl.get("para_brightness", 0) > 0
    return bool(bump.get("map_owned")) and not s.get("shader_flags", 0) & 1 and not shiny


def register_prop_glow(spec, machine_names, prop_types=()):
    """Only moving slots can use the extra graph. A static object page
    can share its shader name with a prop, but keeps its baked parent."""
    from prop_lit import uses_additive_glow

    patterns = {name.lower() + "$" for name in machine_names}
    for prop in prop_types:
        for mesh in prop.get("meshes") or [prop]:
            with open(mesh["gltf"], encoding="utf-8") as f:
                patterns.update(m["name"].lower() + "$" for m in json.load(f)["materials"])
    root = spec["root"]
    textures = {t["name"] for t in spec["textures"]}
    images = set()
    for slot in spec["slots"]:
        material = slot["material"]
        if slot["pattern"] not in patterns or not uses_additive_glow(material):
            continue
        path = material["textures"]["SelfIllumMap"]
        image = path.rsplit(".", 1)[-1]
        if image not in textures or path != f"{root}/Textures/{image}.{image}":
            raise ValueError(f"Missing map-owned prop glow texture: {path}")
        images.add(image)
        material["h2_prop_glow"] = f"{root}/Materials/M_CE_PropLit.M_CE_PropLit"
    if images:
        spec["h2_prop_glow"] = sorted(images)


def main():
    args = sys.argv[1:]
    prop_plan = None
    if "--prop-plan" in args:
        i = args.index("--prop-plan")
        prop_plan = args[i + 1]
        del args[i:i + 2]
    render_mode = "classic"
    if "--render-mode" in args:
        i = args.index("--render-mode")
        if i + 1 >= len(args):
            raise ValueError("--render-mode requires classic or ue5")
        render_mode = args[i + 1].strip().lower()
        if render_mode not in ("classic", "ue5"):
            raise ValueError(f"unsupported --render-mode {render_mode!r} (expected classic or ue5)")
        del args[i:i + 2]
    enable_pbr = render_mode == "ue5"
    if "--pbr" in args:
        enable_pbr = True
        args.remove("--pbr")
    surface_library = None
    if "--surface-library" in args:
        i = args.index("--surface-library")
        surface_library = args[i + 1]
        del args[i:i + 2]
    authored_extra = None
    if '--authored-extra-gltf' in args:
        if args.count('--authored-extra-gltf') != 1:
            raise ValueError('Specify --authored-extra-gltf at most once')
        i = args.index('--authored-extra-gltf')
        if i + 1 >= len(args):
            raise ValueError('--authored-extra-gltf needs a file')
        authored_extra = args[i + 1]
        del args[i:i + 2]
        if not surface_library:
            raise ValueError('--authored-extra-gltf requires --surface-library')
    code = None
    if "--code" in args:
        i = args.index("--code")
        code = args[i + 1].upper()
        del args[i:i + 2]
    bake_dir = None
    if "--bake" in args:
        i = args.index("--bake")
        bake_dir = args[i + 1]
        del args[i:i + 2]
    lightmaps_dir = None
    if "--lightmaps" in args:
        i = args.index("--lightmaps")
        lightmaps_dir = args[i + 1]
        del args[i:i + 2]
    staging, name, dest = args[0:3]
    explicit_scenes = bool(args[3:])
    scenes = args[3:] or default_bsp_scenes(staging)
    textures_dir = os.path.join(staging, "textures")
    # The materials of every mesh, each once, in mesh then slot order.
    gltf = {"materials": []}
    seen_names = set()
    machine_names = set()
    boxes = {}
    for scene in scenes:
        parts, mesh_box = gltf_boxes(scene)
        bsp_suffix = ""
        if not explicit_scenes:
            base = os.path.basename(scene)
            if base.startswith("bsp_") and base.endswith(".gltf"):
                try:
                    if int(base[4:-5]) > 0:
                        bsp_suffix = f"__bsp{base[4:-5]}"
                except ValueError:
                    pass
        with open(scene, encoding="utf-8") as _fh:
            scene_mats = json.load(_fh)["materials"]
        if any(os.path.isfile(os.path.splitext(scene)[0] + suffix) for suffix in (".motion.json", ".door.json")):
            machine_names.update(m["name"] for m in scene_mats)
        for m in scene_mats:
            m = dict(m)
            raw_name = m["name"]
            if bsp_suffix and not raw_name.endswith(bsp_suffix):
                halo_extras = (m.get("extras") or {}).get("halo") or {}
                if halo_extras.get("lightmap_texture") or halo_extras.get("lightmap_index") is not None:
                    m["name"] = f"{raw_name}{bsp_suffix}"
            if m["name"] not in seen_names:
                seen_names.add(m["name"])
                gltf["materials"].append(m)
                if raw_name in parts:
                    boxes[m["name"]] = (parts[raw_name], mesh_box)
    # The map's own move, CE world units (convert_ce_map.sh writes the
    # transform beside the spec): machines' pivots are world positions.
    delta = [0.0, 0.0, 0.0]
    transform = os.path.join(os.path.dirname(os.path.abspath(dest)), f"{name}.sbsp.transform.json")
    if os.path.exists(transform):
        with open(transform, encoding="utf-8") as _fh:
            delta = json.load(_fh).get("delta", delta)
    with open(os.path.join(staging, "materials.json"), encoding="utf-8") as _fh:
        shaders = json.load(_fh)
    ir_by_key, ir_by_tag = load_stage_ir_materials(staging)
    pbr_applied = 0
    manifest_path = os.path.join(staging, "manifest.json")
    if os.path.exists(manifest_path):
        with open(manifest_path, encoding="utf-8") as _fh:
            source = json.load(_fh).get("source")
    else:
        source = None
    is_h3 = source == "halo3_mcc"
    root =f"/Game/MJOLNIR/Maps/{code}" if code else f"/Game/MJOLNIR/Levels/{asset_name('', name)}"

    textures = {}
    fog = sky_fog(staging)
    if source == "halo2_mcc" and fog:
        fog["scalars"]["FogCurve"] = 1.0
    planar = [fog_parameters(region, delta) for region in fog_regions(staging)]
    # SKY_WPO_CODE moves a dome with the eye. A fixed backdrop uses a
    # negative offset to keep world parallax at a safe depth.
    sky_follow = 1.0
    sky_origin = os.path.join(os.path.dirname(os.path.abspath(dest)), "scene_sky.origin.json")
    if os.path.exists(sky_origin):
        with open(sky_origin, encoding="utf-8") as _fh:
            sky_motion = json.load(_fh)
            sky_origin = sky_motion["sky_origin_cm"]
            sky_follow = sky_motion.get("sky_follow", sky_follow)
    else:
        sky_origin = None
    cubes_dir = os.path.join(os.path.dirname(os.path.abspath(dest)), "cubes")

    def cube(faces):
        """A cube map's asset name, its six faces written as one DDS."""
        if not faces or len(faces) != 6:
            return None
        paths = [os.path.join(textures_dir, f) for f in faces]
        if not all(os.path.exists(p) for p in paths):
            return None
        stem = re.sub(r"__face0$", "", os.path.splitext(faces[0])[0])
        t = asset_name("TC_", stem)
        if t not in textures:
            os.makedirs(cubes_dir, exist_ok=True)
            dds = os.path.join(cubes_dir, t + ".dds")
            write_cube_dds(dds, paths)
            textures[t] = {"file": dds, "name": t, "lightmap": False, "cube": True}
        return t

    lightmap_png = {}

    def texture(png, lightmap=False):
        """The asset name a bitmap imports as, or None if it was not staged."""
        if not png:
            return None
        path = os.path.join(textures_dir, png)
        if lightmap and lightmaps_dir and os.path.exists(os.path.join(lightmaps_dir, png)):
            path = os.path.join(lightmaps_dir, png)
            lightmap_png[asset_name("T_", os.path.splitext(png)[0])] = png
        if not os.path.exists(path):
            print(f"  missing {png}", file=sys.stderr)
            return None
        t = asset_name("T_", os.path.splitext(png)[0])
        mips = os.path.splitext(path)[0] + ".dds"
        if not lightmap and os.path.exists(mips):
            textures.setdefault(t, {"file": os.path.abspath(mips), "name": t, "lightmap": False, "mips": True})
        else:
            textures.setdefault(t, {"file": os.path.abspath(path), "name": t, "lightmap": lightmap})
        return t

    def sunshare(lightmap):
        """The sun's shares that go with a solved lightmap page (`mjolnir
        level lightmaps`: <page>_sunshare.png beside it), as a texture of its
        own, or None. The masters then draw CE's ambient and bounce and leave
        every sun shadow on the terrain to Unreal (HasSunShare)."""
        png = lightmap_png.get(lightmap)
        if not png or not lightmaps_dir:
            return None
        path = os.path.join(lightmaps_dir, os.path.splitext(png)[0] + "_sunshare.png")
        if not os.path.exists(path):
            return None
        t = lightmap + "_sunshare"
        textures.setdefault(t, {"file": os.path.abspath(path), "name": t, "lightmap": True})
        return t

    def baked(lightmap):
        """The bake that goes with a lightmap page (lightmap_bake names its
        output for the page's texture), as a texture of its own, or None."""
        png = os.path.join(bake_dir, lightmap + ".png") if bake_dir and lightmap else None
        if not png or not os.path.exists(png):
            return None
        t = lightmap + "_bake"
        textures.setdefault(t, {"file": os.path.abspath(png), "name": t, "bake": True})
        return t

    # Pre-read placement.json for Halo 3 baked sky environment cubemap and sun
    # direction so M_CE_H3Water and gen_ce_level.py can reference TC_h3_sky_env.
    placement_path = os.path.join(staging, "placement.json")
    if os.path.exists(placement_path):
        with open(placement_path, encoding="utf-8") as _fh:
            placement_doc = json.load(_fh)
    else:
        placement_doc = {}
    h3_sky_env = None
    h3_sky_env_cube = None
    h3_sky_sun = None
    h3_sky_tint = None
    for e in placement_doc.get("entries", []):
        if e.get("kind") == "sky":
            env_info = e.get("h3_sky_env")
            if isinstance(env_info, dict) and env_info.get("faces"):
                h3_sky_env_cube = cube(env_info["faces"])
                if h3_sky_env_cube:
                    h3_sky_env = {**env_info, "asset": f"{root}/Textures/{h3_sky_env_cube}.{h3_sky_env_cube}"}
                    um = env_info.get("upper_mean")
                    if um and len(um) >= 3:
                        ul = max(float(env_info.get("upper_luma") or 1.0), 1e-4)
                        h3_sky_tint = [min(float(c) / ul, 2.0) * 0.34 for c in um[:3]]
            sky_lights = e.get("lights", [])
            ext_lights = [
                sl for sl in sky_lights
                if sl.get("affects_exteriors", True) and float(sl.get("power", 1.0)) > 0.0
            ]
            for sl in (ext_lights or sky_lights):
                d = sl.get("direction")
                if d and len(d) >= 3:
                    h3_sky_sun = [float(d[0]), -float(d[1]), float(d[2])]
                    break
                if "pitch" in sl and "yaw" in sl:
                    p, y = float(sl["pitch"]), float(sl["yaw"])
                    cp = math.cos(p)
                    h3_sky_sun = [cp * math.cos(y), -cp * math.sin(y), math.sin(p)]
                    break
            if h3_sky_sun is None:
                for atm in e.get("h3_atmospheres", []):
                    d = atm.get("sun_direction")
                    if d and len(d) >= 3:
                        # Halo -> UE direction (y negated)
                        h3_sky_sun = [float(d[0]), -float(d[1]), float(d[2])]
                        break
            break

    stencils = set()
    stencil_paint = {}

    def register_stencil(png):
        image = texture(png)
        if not image:
            raise ValueError(f"Missing stencil texture {png}")
        stencils.add(image)
        return f"{root}/Textures/{image}.{image}"

    materials, slots = [], []
    for mat in gltf["materials"]:
        halo = mat.get("extras", {}).get("halo", {})
        mat_info = shaders.get(halo.get("material", ""), {})
        s = mat_info.get("shader")
        if source == "halo2_mcc" and ("h2_stencil" in halo or (s or {}).get("h2_stencils")):
            s = stencil_shader(s or {}, halo.get("h2_stencil", 0))
            overlay = register_stencil(s["base_map"])
            if code and s.get("h2_template") == "overlay":
                # The darkening-only copy drops the bright part of a double
                # multiply. Opaque source images can use the same paint
                # master as moving props. Preserve alpha-bearing labels.
                from PIL import Image
                raw = s["h2_stencils"][halo.get("h2_stencil", 0)]["raw"]
                with Image.open(os.path.join(textures_dir, raw)) as image:
                    if image.convert("RGBA").getchannel("A").getextrema() == (255, 255):
                        stencil_paint[overlay] = register_stencil(raw)
        if halo.get("decal") and halo["decal"].get("lit"):
            # A Halo 3 decal that replaces the surface's colour before it is
            # lit (merge_ce_scene.py decal_prims): an alpha-tested surface of
            # its own on the lightmap page under it, so it takes that
            # surface's light. Unlit, Guardian's roots drew the brown of
            # their bitmap where MCC's are dark green in the shade's light.
            s = {"shader_class": "shad", "base_map": halo["decal"]["texture"], "detail": {}, "fogged": True}
            mat_info = {"alpha_mode": "MASK"}
        elif halo.get("decal"):
            # A Halo 3 decal's mesh (merge_ce_scene.py decal_prims).
            s = {"shader_class": "h3decal", "fogged": True}
        if s is None:
            continue
        mi = asset_name("", mat["name"])
        cls = s["shader_class"]
        entry = {"name": mi, "scalars": {}, "vectors": {}, "textures": {}}
        rgh = s.get("reach_glass_holo") or s.get("glass_holo") or {}
        if not rgh and enable_pbr:
            tp = str(s.get("tag_path") or halo.get("tag_path") or "").replace("\\", "/").lower()
            ir_mat_gh = ir_by_key.get(halo.get("material") or "") or ir_by_tag.get(tp)
            rgh = ((ir_mat_gh or {}).get("classic") or {}).get("reach_glass_holo") or {}
        reach_group = s.get("reach_group")
        if (rgh.get("kind") == "glass" or reach_group == "rmgl") and not (
            cls == "sgla" and s.get("tag") and halo.get("pass")
        ):
            reach_glass(entry, s, rgh, texture, cube, halo, enable_pbr=enable_pbr)
        elif (rgh.get("kind") == "hologram" or reach_group == "rmhg") and not (
            cls == "schi" and (s.get("h3_holo") or s.get("h3_plasma"))
        ):
            reach_hologram(entry, s, rgh, texture, cube, enable_pbr=enable_pbr)
        elif cls == "schi" and s.get("h2_plasma"):
            h2_plasma(entry, s["h2_plasma"], texture)
        elif cls in ("schi", "scex"):
            # Embedded MCC `sotr` stages first, then external HCEEK `generic`,
            # else standard `chicago`.
            if not generic_from_tag(entry, s.get("tag"), texture) and not generic(
                entry, mat_info.get("tag_path") or s.get("tag_path"), texture, textures_dir
            ):
                chicago(entry, s, texture, cube)
            if s.get("h3_plasma"):
                h3_plasma(entry, s["h3_plasma"], texture)
            if s.get("h3_holo"):
                h3_holo(entry, s["h3_holo"], texture)
            if s.get("h3_glow") and "M_CE_TransparentMul" not in str(entry.get("parent", "")):
                # The whole colour is a glow: it takes a glow's share of
                # the exposure (gen_ce_level.py h3_illum_exposure).
                entry["scalars"]["H3Glow"] = 1.0
            if s.get("h3_parallax"):
                h3_parallax(entry, s["h3_parallax"], texture)
            if is_h3 or any(k in s for k in ("h3_lighting", "h3_lit_alpha_blend", "h3_lit_alpha_blend_hard_cut", "h3_change_color", "h3_chameleon", "h3_organism", "h3_holo_overlay", "h3_holo_detail_blend")):
                h3_specialized_options(entry, s, texture)
            if s.get("h2_template"):
                h2_specialized_options(entry, s, texture, halo=halo)
        elif cls == "swat":
            water(entry, s, texture, cube, halo, sky_env_cube=h3_sky_env_cube, sky_sun=h3_sky_sun, sky_tint=h3_sky_tint)
        elif cls == "sgla" and s.get("tag"):
            glass(entry, s, texture, cube, halo)
        elif cls == "spla" and s.get("tag"):
            plasma(entry, s, textures_dir, texture)
        elif cls == "ltvl":
            light_volume(entry, s, texture)
        elif cls == "h3prt":
            h3_particle(entry, s, texture)
        elif cls == "smet":
            chicago(entry, s, texture, cube)
            meter = s.get("meter") or {}
            col_m = meter.get("gradient_max") or meter.get("tint")
            if isinstance(col_m, list) and len(col_m) >= 3 and any(float(c) > 0.0 for c in col_m[:3]):
                entry["vectors"]["Tint"] = [float(col_m[0]), float(col_m[1]), float(col_m[2]), 1.0]
        elif cls == "h3decal":
            h3_decal(entry, halo["decal"], texture)
        else:
            flags = s.get("shader_flags", 0)
            if cls == "senv":
                # Alpha tested on the bump map's alpha (falling back to base alpha when no bump map is bound).
                entry["parent"] = master(f"M_CE_Environment{'Masked' if flags & 1 else ''}")
                if (flags & 1) and not (s.get("bump") or {}).get("map"):
                    entry["scalars"]["AlphaFromBase"] = 1.0
            else:
                # Object shaders (soso, scenery): alpha tested on the base
                # map's alpha, and often two-sided (foliage). Their flag bits
                # mean other things, so none of the senv flag reads below
                # apply.
                masked = mat_info.get("alpha_mode") == "MASK"
                two_sided = mat_info.get("double_sided")
                entry["parent"] = master("M_CE_Environment" + ("Masked" if masked else "") +
                                         ("TwoSided" if two_sided else ""))
                if masked:
                    entry["scalars"]["AlphaFromBase"] = 1.0
                flags = 0
            d = s["detail"]
            bump = s.get("bump") or {}
            spec = s.get("specular") or {}
            si = s.get("self_illum") or {}
            maps = {
                "Base": texture(s["base_map"]),
                "Primary": texture(d.get("primary")),
                "Secondary": texture(d.get("secondary")),
                "Micro": texture(d.get("micro")),
                "Bump": None if cls == "senv" and unlit_bump(s) else texture(bump.get("map")),
                "Lightmap": texture(halo.get("lightmap_texture"), lightmap=True),
                "SelfIllumMap": texture(si.get("map")),
            }
            entry["textures"] = {k: v for k, v in maps.items() if v}
            bake = baked(maps["Lightmap"])
            if bake:
                entry["textures"]["Bake"] = bake
                entry["scalars"]["HasBake"] = 1.0
                entry["scalars"]["BakeAO"] = BAKE_AO
            share = sunshare(maps["Lightmap"])
            if share:
                entry["textures"]["SunShare"] = share
                entry["scalars"]["HasSunShare"] = 1.0
            sc = entry["scalars"]
            sc["Type"] = s.get("shader_type", 0)
            sc["Func"] = d.get("function", 0)
            sc["MicroFunc"] = d.get("micro_function", 0)
            sc["PrimaryScale"] = d.get("primary_scale") or 1.0
            sc["SecondaryScale"] = d.get("secondary_scale") or 1.0
            sc["MicroScale"] = d.get("micro_scale") or 1.0
            # A map tiled more along v than u (Halo 3's per-axis transforms).
            for key, param in (("primary_aspect", "PrimaryAspect"), ("secondary_aspect", "SecondaryAspect"),
                               ("micro_aspect", "MicroAspect")):
                if d.get(key) and abs(d[key] - 1.0) > 1e-4:
                    sc[param] = d[key]
            sc["BumpScale"] = bump.get("scale") or 1.0
            sc["SelfIllumScale"] = si.get("map_scale") or 1.0
            for key, param in (("Primary", "HasPrimary"), ("Secondary", "HasSecondary"), ("Micro", "HasMicro"),
                               ("Bump", "HasBump"), ("Lightmap", "HasLightmap"), ("SelfIllumMap", "HasSelfIllum")):
                sc[param] = 1.0 if maps[key] else 0.0
            # Halo 3's terrain (blam-cache h3 shader.rs `terrain`): the
            # base map is the blend map, and each of the four materials
            # brings its base and detail maps at their own scales
            # (M_CE_EnvironmentTerrain, build_ce_materials.py TERRAIN_CODE).
            terrain = s.get("h3_terrain")
            if terrain:
                entry["parent"] = master("M_CE_EnvironmentTerrain")
                layers = (terrain.get("layers") or [])[:4]
                has_base, has_detail, has_bump = [0.0] * 4, [0.0] * 4, [0.0] * 4
                for i, layer in enumerate(layers):
                    for kind, key, has in (("Layer", "base", has_base),
                                           ("Detail", "detail", has_detail),
                                           ("Bump", "bump", has_bump)):
                        t = texture(layer.get(key)) if layer.get("on") else None
                        if not t:
                            continue
                        entry["textures"][f"{kind}{i}"] = t
                        has[i] = 1.0
                        sc[f"{kind}{i}Scale"] = layer.get(f"{key}_scale") or 1.0
                        aspect = layer.get(f"{key}_aspect")
                        if aspect and abs(aspect - 1.0) > 1e-4:
                            sc[f"{kind}{i}Aspect"] = aspect
                on = [1.0 if l.get("on") else 0.0 for l in layers] + [0.0] * (4 - len(layers))
                vectors = entry.setdefault("vectors", {})
                vectors["TerrainOn"] = on
                vectors["TerrainHasBase"] = has_base
                vectors["TerrainHasDetail"] = has_detail
                if any(v > 0.5 for v in has_bump):
                    vectors["TerrainHasBump"] = has_bump
                    sc["HasBump"] = 1.0
                vectors["TerrainSpec"] = [1.0 if l.get("specular") else 0.0 for l in layers] + [0.0] * (4 - len(layers))
                vectors["TerrainTint"] = list(terrain.get("tint") or [1.0, 1.0, 1.0]) + [1.0]
            sc["BumpIsSpecMask"] = 1.0 if flags & 2 else 0.0
            sf = spec.get("flags", 0)
            sc["Overbright"] = 1.0 if sf & 1 else 0.0
            sc["ExtraShiny"] = 1.0 if sf & 2 else 0.0
            sc["SpecLightmap"] = 1.0 if sf & 4 else 0.0
            # A Halo 2 placed object (lit from the object lighting page)
            # has no incident direction per texel to aim the lobe with: a
            # flat face takes one direction and the whole face saturates
            # (Turf's dumpster end drew solid white, 2026-11-10). Halo 2's
            # specular stays on the BSP until objects carry one.
            if s.get("h2_template") and halo.get("lightmap_index") == "objects":
                sc["SpecLightmap"] = 0.0
            # The same for the bump: an object lit from the page whose
            # incident direction is its vertex's share of the light, tilted
            # off the normal (merge_ce_scene.py), has N.L near 0 wherever the
            # share is low, and a bump there flips each texel between lit
            # and dark. Sandbox's Forge blocks drew their sides as black
            # streaks (2026-12-03); with the bump off they match MCC's.
            if halo.get("incident_share") and sc.get("HasBump"):
                sc["HasBump"] = 0.0
            # A Halo 3 placed object: its page texel is its brightest light
            # under the BSP pages' shoulder (merge_ce_scene.py h3_page_peak),
            # which the master takes back off.
            if halo.get("h3_object_light"):
                sc["H3ObjectLight"] = 1.0
            # Halo 3's BSP (blam-cache h3 stage, `incident_raw`): the incident
            # direction is the dominant light's own, which the master leans
            # towards the normal for the bump alone.
            if halo.get("incident_raw"):
                sc["IncidentRaw"] = 1.0
                # The dominant light texel by texel (`dominant_texture`, on
                # the lightmap's coordinates), in place of the vertices', and
                # its colour (`intensity_texture`): with both, every surface's
                # diffuse splits the light as Halo 3 does, the dominant light
                # from that colour and the ambient from what is left.
                dom = texture(halo.get("dominant_texture"), lightmap=True)
                if dom:
                    entry["textures"]["H3Dominant"] = dom
                    sc["HasH3Dominant"] = 1.0
                inten = texture(halo.get("intensity_texture"), lightmap=True)
                if dom and inten:
                    entry["textures"]["H3Intensity"] = inten
                    sc["HasH3Intensity"] = 1.0
            # Halo 3 / Reach lighting models: always forward roughness/specular constants for
            # `LUMEN_PBR_CODE` / PBR hints on objects too, while gating `H3Lighting` on `incident_raw`.
            h3l = s.get("h3_lighting")
            if h3l:
                for key, param in (("normal_power", "H3NormalPower"), ("glancing_power", "H3GlancingPower"),
                                   ("coefficient", "H3SpecCoef")):
                    if key in h3l:
                        sc[param] = float(h3l.get(key, 0.0))
                if h3l.get("cook_torrance"):
                    sc["H3CookTorrance"] = 1.0
                if halo.get("incident_raw"):
                    sc["H3Lighting"] = 1.0
                    sc["H3CookTorrance"] = 1.0 if h3l.get("cook_torrance") else 0.0
                    for key, param in (("fresnel_steepness", "H3Fresnel"), ("tint_blend", "H3TintBlend"),
                                       ("anti_shadow", "H3AntiShadow"), ("analytical", "H3Analytic"),
                                       ("area", "H3Area")):
                        sc[param] = float(h3l.get(key, 0.0))
                    sc["H3NoMask"] = 1.0 if h3l.get("no_mask") else 0.0
                    vec_h3 = entry["vectors"]
                    vec_h3["H3NormalTint"] = list(h3l.get("normal_tint") or [1, 1, 1]) + [1.0]
                    vec_h3["H3GlancingTint"] = list(h3l.get("glancing_tint") or [1, 1, 1]) + [1.0]
                    cube_scale = (s.get("reflection") or {}).get("h3_cube_scale")
                    if cube_scale is not None:
                        sc["H3CubeScale"] = float(cube_scale)
            sc["SpecBrightness"] = spec.get("brightness", 0.0)
            vec = entry["vectors"]
            vec["SpecPerpendicular"] = list(spec.get("perpendicular_color") or [1, 1, 1]) + [1.0]
            vec["SpecParallel"] = list(spec.get("parallel_color") or [1, 1, 1]) + [1.0]
            # A Halo 2 opaque shader's animated base map (mjolnir cache
            # stage: `base_scroll`, [period, repeats, phase] a slide in u and
            # in v): Zanzibar's rotating_metal under the spindle grate scrolls
            # once every 2 s, Halo 2's turning drum. As CE's environment
            # scrolling: a slide (6) of `repeats` a period.
            bs = s.get("base_scroll") or {}
            for axis, key in (("u", "BaseUAnim"), ("v", "BaseVAnim")):
                m = bs.get(axis)
                if m:
                    vec[key] = [6, float(m[0]), float(m[2]), float(m[1])]
            if s.get("h3_parallax") and not terrain:
                h3_parallax(entry, s["h3_parallax"], texture)
            if s.get("h3_scrolls"):
                h3_opaque_scrolls(entry, s["h3_scrolls"], shader_type=s.get("shader_type", 0))
            if is_h3 or any(k in s for k in ("h3_lighting", "h3_lit_alpha_blend", "h3_lit_alpha_blend_hard_cut", "h3_change_color", "h3_chameleon", "h3_organism", "h3_holo_overlay", "h3_holo_detail_blend")):
                h3_specialized_options(entry, s, texture)
            if s.get("h2_template"):
                h2_specialized_options(entry, s, texture, halo=halo)
            if maps["SelfIllumMap"]:
                for i, ch in enumerate(si.get("channels") or [{"on": si.get("on_color", [0, 0, 0])}]):
                    vec[f"SelfOn{i}"] = list(ch.get("on", [0, 0, 0])) + [1.0]
                    vec[f"SelfOff{i}"] = list(ch.get("off", [0, 0, 0])) + [1.0]
                    vec[f"SelfAnim{i}"] = [ch.get("function", 0), ch.get("period", 0.0), ch.get("phase", 0.0), 0.0]
                if si.get("additive"):
                    # Halo 2's self-illumination pass: the glow map's colour
                    # times channel 0, added over the lit surface.
                    sc["SelfIllumAdd"] = 1.0
                # Halo 3's scrolling glow detail (mjolnir cache stage:
                # `self_illum.detail`): its own map, multiplied into the
                # glow at its transform on the glow's coordinates, sliding
                # as BaseUAnim does.
                det = si.get("detail") or {}
                det_map = texture(det.get("map"))
                if det_map:
                    entry["textures"]["SelfIllumDetail"] = det_map
                    sc["HasIllumDetail"] = 1.0
                    vec["IllumDetailXform"] = [float(v) for v in det.get("xform") or [1, 1, 0, 0]]
                    for axis, key in (("u", "IllumDetailUAnim"), ("v", "IllumDetailVAnim")):
                        m = (det.get("scroll") or {}).get(axis)
                        if m:
                            vec[key] = [6, float(m[0]), float(m[2]), float(m[1])]
            refl = s.get("reflection") or {}
            cube_map = cube(refl.get("cube_map"))
            if cube_map and (refl.get("perp_brightness", 0) > 0 or refl.get("para_brightness", 0) > 0):
                maps["ReflectionCube"] = cube_map
                entry["textures"]["ReflectionCube"] = cube_map
                sc["HasReflection"] = 1.0
                sc["ReflPerp"] = refl.get("perp_brightness", 0.0)
                sc["ReflPara"] = refl.get("para_brightness", 0.0)
                # A flat cube map, or a bumped type without a usable bump map.
                flat = refl.get("type") == 1 or not maps["Bump"] or flags & 2
                sc["ReflectFlat"] = 1.0 if flat else 0.0
                # Halo 2's reflections dim with the light (a staging's own
                # scale; CE's comes through environment_tag).
                lbs = refl.get("lightmap_brightness_scale")
                if lbs is not None and 0.0 <= lbs < 1.0:
                    sc["LightmapReflScale"] = lbs
                if refl.get("h2_linear_refl"):
                    sc["H2LinearRefl"] = 1.0
            # A Halo 2 shader with a change colour carries shader_model's
            # terms (`model`); only a placed object has the colour.
            if cls == "soso" or (s.get("model") and halo.get("lightmap_index") == "objects"):
                model_shader(entry, s, texture)
            environment_tag(entry, s, cls)
        if halo.get("billboard") and entry.get("parent", "").rsplit(".", 1)[-1].startswith("M_CE_Environment"):
            entry["parent"] = H2_BILLBOARD
            entry["scalars"]["AlphaFromBase"] = 1.0
        motion = halo.get("device")
        leaf = entry.get("parent", "").rsplit(".", 1)[-1]
        if motion and leaf.startswith("M_CE_Transparent") and mat["name"] in boxes:
            device(entry, motion, *boxes[mat["name"]], delta)
        elif motion:
            print(f"  {mat['name']}: a moving machine part on {entry.get('parent')}, drawn still", file=sys.stderr)
        if halo.get("lightmap_index") == "objects":
            # A placed object: its light, reflection tint and change colours
            # are its block of the object lighting page (merge_ce_scene.py).
            entry["scalars"]["ObjectPage"] = 1.0
        if halo.get("sky") and sky_origin and leaf.startswith(("M_CE_Transparent", "M_CE_WaterSky")):
            entry["scalars"]["SkyFollow"] = sky_follow
            entry["vectors"]["SkyOrigin"] = sky_origin + [0.0]
        # A Halo 3 surface that names its own atmosphere (a sky shader's
        # flags): drawn through that setting by the masters that work it
        # out (H3_ATMOSPHERE), or through none; not through the level's fog.
        own_atm = s.get("h3_atmosphere") if halo.get("sky") else None
        atm_vectors = None
        if (own_atm and not own_atm.get("off") and "Generic" not in leaf
                and leaf.startswith(("M_CE_Environment", "M_CE_Transparent"))):
            atm_vectors = h3_atmosphere_vectors(staging, own_atm.get("setting"), delta)
        if atm_vectors:
            entry["vectors"].update(atm_vectors)
        elif own_atm and own_atm.get("off"):
            pass
        elif (not halo.get("sky") or fog.get("fogs_sky")) and s.get("fogged", True):
            # CE fogs the level, not its sky (nor, in a Halo 2 staging, the
            # transparents whose compiled shaders have no fog: `fogged`).
            entry["scalars"].update(fog.get("scalars", {}))
            if halo.get("sky"):
                entry["scalars"]["FogDensity"] = fog["sky_density"]
            entry["vectors"].update(fog.get("vectors", {}))
            # The planar fog (ce_fog.py): the masters that draw it, but not
            # the surfaces of the clusters a Halo 2 BSP keeps out of the fog
            # (split_planar_fog.py's `__nofog` copies).
            if leaf.startswith(("M_CE_Environment", "M_CE_Transparent", "M_H2_Billboard")) \
                    and halo.get("planar_fog", True) and not halo.get("sky"):
                if planar:
                    entry["vectors"].update(planar[halo.get("fog_region", 0)])
        # Halo 3 draws to a high dynamic range target: a surface's light and
        # glow can pass white and reach the display curve and bloom, where
        # CE's 8-bit frame stops at 1. Without it Guardian's ceiling lights
        # topped out at 0.7 of white (the display scale times MCC's curve)
        # and drew grey where MCC's shine.
        if is_h3 and str(entry.get("parent", "")).rsplit("/", 1)[-1].startswith("M_CE_Environment"):
            entry["scalars"]["H3Hdr"] = 1.0
        elif is_h3:
            # Masters without it saturate the glow in display terms: keep
            # their gain where an 8-bit frame can show it.
            for k in ("SelfOn0", "SelfOff0"):
                if k in entry["vectors"]:
                    entry["vectors"][k] = [min(c, 4.0) for c in entry["vectors"][k][:3]] + entry["vectors"][k][3:]
        tp_norm = str(s.get("tag_path") or halo.get("tag_path") or "").replace("\\", "/").lower()
        ir_mat = ir_by_key.get(halo.get("material") or "") or ir_by_tag.get(tp_norm)
        if leaf.startswith("M_CE_Environment"):
            gen4_material_params(entry, s, ir_mat, halo, texture)
        if enable_pbr:
            if apply_ue5_pbr_hints(entry, ir_mat):
                pbr_applied += 1
        if render_mode == "ue5" and leaf.startswith("M_CE_Environment"):
            if halo.get("sky"):
                # Sky backdrop stays unlit emissive; zero AlbedoGain & ShadowStrength prevent
                # SUN_WEIGHT_CODE from diverting 90% of sky brightness into zeroed BaseColor,
                # and non-H3 domes get an ACES Exposure lift so dark sky gradients stay vivid.
                entry["scalars"]["AlbedoGain"] = 0.0
                entry["scalars"]["ShadowStrength"] = 0.0
                if not is_h3:
                    entry["scalars"].setdefault("Exposure", 2.8)
            else:
                entry["scalars"]["LumenLit"] = 1.0
                entry["scalars"]["LumenEmissiveGain"] = 65.0
                if leaf == "M_CE_EnvironmentMaskedTwoSided":
                    entry["scalars"]["BakeAO"] = 0.4
                if (leaf == "M_CE_EnvironmentTerrain"
                        and any(v > 0.5 for v in (entry.get("vectors") or {}).get("TerrainSpec") or [])):
                    entry["scalars"]["SpecBrightness"] = max(float(entry["scalars"].get("SpecBrightness", 0.0)), 0.75)
        # (An object path is a texture of the masters' own: DEFAULT_WHITE.)
        entry["textures"] = {k: v if v.startswith("/") else f"{root}/Textures/{v}.{v}"
                             for k, v in entry["textures"].items() if v}
        runtime = {k: entry[k] for k in ("parent", "textures", "scalars", "vectors", "bounds_scale") if entry.get(k)}
        if s.get("h2_template") and entry.get("scalars", {}).get("SelfIllumAdd"):
            channels = (s.get("self_illum") or {}).get("channels") or []
            if channels and channels[0].get("prop_curve"):
                runtime["h2_glow"] = channels[0]["prop_curve"]
        materials.append(entry)
        slots.append({"name": mi, "pattern": mat["name"].lower() + "$", "material": runtime})
        if s.get("h3_wave_height") is not None:
            # A Halo 3 water's wave height (world units), for the sea Fluid
            # Flux draws in its place (build_terrain_meshes.py --sea).
            slots[-1]["h3_wave_height"] = float(s["h3_wave_height"])

    # Cook the maps' lens pictures for placed lights (M_CE_Flare) and
    # sky lights (M_H2_SunFlare), including each reflection's own frame.
    if os.path.exists(placement_path):
        for e in placement_doc.get("entries", []):
            for light in e.get("lights", []):
                for r in (light.get("lens_flare") or {}).get("reflections", []):
                    texture(r.get("bitmap"))
        # Staged decals (Halo 1 / Halo 2 / Halo 3 `placement.decals` carrying a
        # staged `texture` bitmap): gen_ce_level.py draws each on a quad with
        # the transparent alpha master over its cooked bitmap.
        for d in placement_doc.get("decals", []):
            if d.get("texture"):
                texture(d.get("texture"))

    # lightmap_bake's sun mask (<page 0>_sunmask.png): cooked with the map,
    # read by M_CE_SunLight through the level's environment.sun_mask
    # (gen_ce_level.py).
    for png in sorted(glob.glob(os.path.join(bake_dir, "*_sunmask.png"))) if bake_dir else []:
        t = os.path.splitext(os.path.basename(png))[0]
        textures.setdefault(t, {"file": os.path.abspath(png), "name": t, "sunmask": True})

    register_color_grading_lut(staging, textures_dir, textures)

    if authored_extra:
        add_authored_extra_slots(authored_extra, surface_library, materials, slots, gltf['materials'])
    authored = {}
    if surface_library:
        from authored_surfaces import apply_library
        authored = apply_library(surface_library, root, materials, slots, gltf["materials"], textures)
    prop_types = []
    if source == "halo2_mcc" and prop_plan:
        # M_CE_PropOverlay multiplies the original image. These textures
        # are used by the prop's dress, outside the merged scene's slots.
        with open(prop_plan, encoding="utf-8") as f:
            prop_types = json.load(f)["types"]
        for prop in prop_types:
            for n in prop.get("placements", []):
                for frame in placement_doc["entries"][n].get("h2_stencils", {}).values():
                    register_stencil(frame["raw"])
    out_doc = {"root": root, "chunk": cook_chunk(code) if code else None,
               "authored_surfaces": authored,
               "textures": list(textures.values()), "materials": materials, "slots": slots}
    if code and source == "halo2_mcc":
        register_prop_glow(out_doc, machine_names, prop_types)
        if stencils:
            out_doc["h2_stencil_textures"] = sorted(stencils)
        if stencil_paint:
            out_doc["h2_stencil_paint"] = stencil_paint
        for _, _, part, _, _ in h2_sun_reflections(placement_doc):
            image = asset_name("T_", os.path.splitext(part["bitmap"])[0])
            if image not in textures:
                raise ValueError(f"Missing sun flare texture: {part['bitmap']}")
            # The first picture is the map master's texture default. Each
            # reflection overrides it with its own picture in the level.
            out_doc.setdefault("h2_sun_flare", image)
    if h3_sky_env:
        out_doc["h3_sky_env"] = h3_sky_env
    if render_mode != "classic" or enable_pbr:
        out_doc["render_mode"] = render_mode
        out_doc["pbr_overrides"] = pbr_applied
    with open(dest, "w", encoding="utf-8") as _fh:
        json.dump(out_doc, _fh, indent=1)
    print(f"{name}: {len(textures)} texture(s), {len(materials)} material(s) -> {dest}")


if __name__ == "__main__":
    main()
