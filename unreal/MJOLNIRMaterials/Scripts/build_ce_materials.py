"""Build the master materials that draw converted Halo CE surfaces the way the
original renderer did.

    UnrealEditor-Cmd.exe Meteorite.uproject -run=pythonscript -script=Scripts/build_ce_materials.py

Writes, under /Game/MJOLNIR/CE:
  M_CE_Environment        shader_environment, opaque
  M_CE_EnvironmentMasked  the same, alpha tested (the bump map's alpha for a
                          shader_environment, the base map's for an object)
  M_CE_EnvironmentMaskedTwoSided   ... drawn from both sides (foliage)
  M_CE_TransparentAdd     shader_transparent_chicago(_extended), drawn additively
  M_CE_TransparentAlpha   ... alpha blended
  M_CE_TransparentMul     ... multiplied into the frame
  M_CE_Water              shader_transparent_water: a rippling, view-tinted
                          reflection, added into the frame
  T_CE_White, T_CE_Grey, T_CE_Flat, T_CE_BlackCube   what an absent map samples
and PAL_MJOLNIR_CE, _Sounds and _Levels, the labels that put those folders in chunk 988:
the cook's container is pakchunk988, and its shader library is named after
the game's project and that chunk (Meteorite_Chunk988), which is what makes
the game open it when the container mounts.

Only materials and textures are cooked: the fork serializes material
instances and parameter collections differently from stock, so an instance
cooked here crashes the game's loader (docs/re/fork_renderer.md). The level
loader makes a dynamic instance of these masters per mesh slot instead, from
the parameters tools/level/ce_material_spec.py lists.

The light is CE's: CE lit its levels with baked lightmaps, sampled here on
UV1, and the game runs with r.AllowStaticLighting=0 so it would bake none of
its own. The opaque masters are lit only so objects can shadow them: a share
of the baked colour is drawn as the level's sun (SUN_WEIGHT_CODE), and, for
the game's own lights, the base colour can be topped up to its sunlit share
(DYNAMIC_ALBEDO_CODE); the transparent ones are unlit. The shading is CE's fixed-function math (docs/ce_map_conversion.md,
"Materials"), done in the bitmaps' own gamma space as the hardware did, then
divided by the display gain, decoded to linear and divided by the camera's
exposure (EyeAdaptationInverse). The level's post-process volume (spawned by
the loader) fixes the exposure and turns the filmic curve and local exposure
off, so on a converted map's own world nothing is left between material and
screen and `DisplayGain` is 1. (Inside B40's world the game's colour
correction multiplied the shown sRGB colour by about 0.6, which `DisplayGain`
used to undo: docs/re/fork_renderer.md.) CE's colours reach the screen as CE
drew them. There
are no static switches: one shader map per parent.
"""
import math
import os
import struct
import zlib

import unreal

ROOT = "/Game/MJOLNIR/CE"
# A trial build of the masters (MJ_CE_ROOT=/Game/MJOLNIR/CETrial
# MJ_CE_CHUNK=983) goes in a folder and chunk of its own, labelled alone, so
# the runtime pack's 988 is left as it is; it builds only the environment
# masters, and MJOLNIRLevelLoader picks them up with
# `mjolnir_terrain_shadows lightmap` or `mjolnir_terrain_lights on`.
TRIAL_ROOT = os.environ.get("MJ_CE_ROOT")
LIBRARY_ONLY = os.environ.get("MJ_CE_LIBRARY") == "1"
if TRIAL_ROOT:
    ROOT = TRIAL_ROOT.rstrip("/")
CHUNK = int(os.environ.get("MJ_CE_CHUNK", "988"))
# The game-detail experiment (GAME_DETAIL_CODE) is in trial builds only.
GAME_DETAIL = bool(TRIAL_ROOT)

# What happens to the shown sRGB colour after the material. Inside B40's world
# the game's colour correction scaled it by 0.6 (docs/re/fork_renderer.md);
# a converted map runs on a world of its own (since 2026-09-11), where the
# path is identity: a debug view of 1.0 shows 255 and a lightmap of 0.91
# shows 0.91. At 0.6 every CE surface drew 1/0.6 too bright, and Death
# Island's base came out white where MCC draws it grey (2026-10-08).
DISPLAY_GAIN = 1.0

assets = unreal.AssetToolsHelpers.get_asset_tools()
mel = unreal.MaterialEditingLibrary
eal = unreal.EditorAssetLibrary


def link(src, pin, dst, dst_pin):
    """connect_material_expressions, failing loudly: a pin name that does
    not exist would otherwise leave the input silently unconnected."""
    if not mel.connect_material_expressions(src, pin, dst, dst_pin):
        raise RuntimeError(f"cannot connect {src.get_name()}.{pin!r} -> {dst.get_name()}.{dst_pin!r}")


def fresh(path, name, cls, factory):
    full = f"{path}/{name}"
    if eal.does_asset_exist(full):
        eal.delete_asset(full)
    return assets.create_asset(name, path, cls, factory)


def set_blend(m, blend):
    """The material's blend mode. A multiply is not Unreal's Modulate: the
    game renders translucency into separate targets, and the modulate
    target is never composited, so a Modulate material drew nothing in any
    translucency pass (Sandbox's block glyph strips; back only with
    r.SeparateTranslucency 0). It is premultiplied alpha instead
    (multiply_by), with no fog of Unreal's own: the frame it darkens is
    already fogged. Reading the scene colour behind the surface would keep
    a coloured factor's hue, but in the game's separate pass it reads
    black."""
    if blend == unreal.BlendMode.BLEND_MODULATE:
        m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ALPHA_COMPOSITE)
        m.set_editor_property("use_translucency_vertex_fog", False)
    else:
        m.set_editor_property("blend_mode", blend)


MULTIPLY_CODE = r"""
return 1.0 - saturate(dot(max(F, 0.0), float3(0.2126, 0.7152, 0.0722)));
"""


def multiply_by(g, factor):
    """A multiply's output (set_blend): black at opacity 1 - the factor's
    luminance, which premultiplied blending turns into frame x luminance.
    Exact for a grey factor (CE's and Halo 3's multiply decals and glyphs);
    a coloured one (tinted glass) darkens by its luminance without its hue,
    and a factor above 1 (a double multiply's bright half) leaves the frame
    as it is."""
    black = g.node(unreal.MaterialExpressionConstant3Vector, x=-100, constant=unreal.LinearColor(0, 0, 0, 1))
    mel.connect_material_property(black, "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    a = g.custom(MULTIPLY_CODE, [("F", factor, "")], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1,
                 description="CE multiply as premultiplied alpha")
    mel.connect_material_property(a, "", unreal.MaterialProperty.MP_OPACITY)


# --- default textures -------------------------------------------------------

def write_png(path, rgba, size=4):
    """A size x size PNG of one colour, written without any imaging library."""
    write_png_rows(path, [bytes(rgba) * size] * size, size)


def write_png_rows(path, rows, width):
    """An RGBA8 PNG from its rows of bytes, without any imaging library."""
    raw = zlib.compress(b"".join(b"\0" + r for r in rows))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", struct.pack(">IIBBBBB", width, len(rows), 8, 6, 0, 0, 0)))
        f.write(chunk(b"IDAT", raw))
        f.write(chunk(b"IEND", b""))


# Where Halo 3's tone curve reaches white: its final composite draws
# 1.0041494 t - 0.15 t^3 of the exposed light t and stops at this knee,
# where the cubic's slope is zero and its value 1.
H3_DISPLAY_WHITE = 1.4938016  # tools/level/gen_ce_level.py takes the same value
# What the tone curve leaves MCC's colour grading table at when the map's
# camera FX does not grade (the table's last texel), and the code MCC's
# screen then sits below an sRGB encode by: h3_display_lut_rows.
H3_GRADE_TOP = 15.0 / 16.0
H3_BLACK_OFFSET = 1.0 / 16.0


def h3_display_lut_rows():
    """Halo 3 MCC's display response as an Unreal colour grading LUT (16
    slices of 16 x 16 side by side: red across a slice, green down it, blue
    by slice). Unreal looks the table up with the sRGB-encoded colour and
    shows what it holds, so each texel holds MCC's screen code for the
    linear colour its coordinates encode.

    Per channel, with x the exposed light (1 at the screen's white, which
    is the texel's coordinate: our light over H3_DISPLAY_WHITE):

    - the tone curve, 1.5 x - 0.5 x^3 with x held at 1. Read from the
      running game's composite constants (2026-12-05); it is the engine's
      own cubic, 1.0041494 t - 0.15 t^3, in units of its knee. The hue,
      saturation and contrast steps before it were all at identity.
    - the colour grading table. MCC builds it from the camera FX tag and,
      with grading off there (every map but one), fills a plain ramp whose
      16 texels hold 0 to 15/16, so the curve leaves at H3_GRADE_TOP of
      itself (h3 scenario.rs `grading`). Both tables the running game
      held on Guardian were read and are that ramp.
    - an sRGB encode, less H3_BLACK_OFFSET. These two are measured, not
      read (2026-12-04): a material's diffuse coefficient was stepped in
      the running game over a held view and three surfaces whose light
      keeps fixed ratios were read off the screen at each step, which
      cancels the auto exposure. With the ramp before it and no gain of
      its own, an sRGB encode with about 1/16 taken off keeps those
      ratios to 2% over a 250 times range of light (the offset's best
      fit is 0.055 to 0.0625) and puts the screen's white at code 232,
      where the lit world piles up in MCC's frames. A plain encode, an
      offset before the encode and a 1.95 or 2.2 power miss one or the
      other unless given a free gain. Where MCC takes the offset off is
      not found, so H3_BLACK_OFFSET is a fitted value. It is why the shade is crushed (black below
      0.4% of white) and why a tinted shade leaves more saturated than
      its light."""
    def srgb_to_linear(s):
        return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4

    def srgb_from_linear(v):
        return 12.92 * v if v <= 0.0031308 else 1.055 * v ** (1.0 / 2.4) - 0.055

    def shown(i):
        x = min(srgb_to_linear(i / 15.0), 1.0)
        y = srgb_from_linear(H3_GRADE_TOP * (1.5 * x - 0.5 * x ** 3)) - H3_BLACK_OFFSET
        return int(round(min(max(y, 0.0), 1.0) * 255.0))

    table = [shown(i) for i in range(16)]
    rows = []
    for g in range(16):
        row = bytearray()
        for b in range(16):
            for r in range(16):
                row += bytes((table[r], table[g], table[b], 255))
        rows.append(bytes(row))
    return rows


def write_cube_dds(path, faces_bgra, size):
    """An uncompressed BGRA8 cube map DDS; `faces_bgra` in D3D face order
    (+X, -X, +Y, -Y, +Z, -Z). tools/level/ce_material_spec.py writes the
    levels' cube maps the same way."""
    header = struct.pack(
        "<4sIIIIIII44sIIIIIIIIIIIII12x",
        b"DDS ", 124, 0x1007, size, size, size * 4, 0, 0, b"\0" * 44,
        32, 0x41, 0, 32, 0x00FF0000, 0x0000FF00, 0x000000FF, 0xFF000000,
        0x1008, 0xFE00, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(header)
        for face in faces_bgra:
            f.write(face)


def import_texture(file, dest, name):
    task = unreal.AssetImportTask()
    task.set_editor_property("filename", file)
    task.set_editor_property("destination_path", dest)
    task.set_editor_property("destination_name", name)
    task.set_editor_property("replace_existing", True)
    task.set_editor_property("automated", True)
    task.set_editor_property("save", False)
    assets.import_asset_tasks([task])
    return unreal.load_asset(f"{dest}/{name}")


def ce_texture_settings(tex, lightmap=False):
    """CE bitmaps hold gamma-space values the math uses as they are: no sRGB
    decode, and no block compression on top of the original's (BGRA8)."""
    tex.set_editor_property("srgb", False)
    tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_VECTOR_DISPLACEMENTMAP)
    tex.set_editor_property("never_stream", True)
    if lightmap:
        # Charts sit next to each other on a page: no mips to bleed across
        # them, and no wrap.
        tex.set_editor_property("mip_gen_settings", unreal.TextureMipGenSettings.TMGS_NO_MIPMAPS)
        tex.set_editor_property("address_x", unreal.TextureAddress.TA_CLAMP)
        tex.set_editor_property("address_y", unreal.TextureAddress.TA_CLAMP)


def build_defaults(*, glow_folder=None):
    scratch = os.path.join(unreal.Paths.project_saved_dir(), "ce_defaults")
    os.makedirs(scratch, exist_ok=True)
    out = {}
    for name, rgba in (("T_CE_White", (255, 255, 255, 255)), ("T_CE_Grey", (128, 128, 128, 255)),
                       ("T_CE_Flat", (128, 128, 255, 255))):
        # A map-owned glow graph must bind its own sampler defaults as
        # well. Keep these inside the same label as the graph.
        leaf = name.replace("T_CE_", "T_H2_Prop") if glow_folder else name
        file = os.path.join(scratch, leaf + ".png")
        write_png(file, rgba)
        tex = import_texture(file, glow_folder or ROOT, leaf)
        ce_texture_settings(tex)
        eal.save_loaded_asset(tex)
        out[name] = tex
    if glow_folder:
        return out
    file = os.path.join(scratch, "T_CE_BlackCube.dds")
    write_cube_dds(file, [bytes((0, 0, 0, 255)) * 16] * 6, 4)
    cube = import_texture(file, ROOT, "T_CE_BlackCube")
    ce_texture_settings(cube)
    eal.save_loaded_asset(cube)
    out["T_CE_BlackCube"] = cube
    # A cube of one white, for a sky light that is one colour of light all
    # round (MJOLNIRLevelLoader environment.skylight.cubemap): a Halo 3
    # map's, which the level file colours from its lightmap's probes.
    file = os.path.join(scratch, "T_CE_WhiteCube.dds")
    write_cube_dds(file, [bytes((255, 255, 255, 255)) * 16] * 6, 4)
    cube = import_texture(file, ROOT, "T_CE_WhiteCube")
    ce_texture_settings(cube)
    eal.save_loaded_asset(cube)
    out["T_CE_WhiteCube"] = cube
    # Halo 3 maps' display curve (MJOLNIRLevelLoader environment.post
    # color_grading_lut): read as it is stored, one texel per entry.
    file = os.path.join(scratch, "T_H3_DisplayLUT.png")
    write_png_rows(file, h3_display_lut_rows(), 256)
    lut = import_texture(file, ROOT, "T_H3_DisplayLUT")
    ce_texture_settings(lut)
    lut.set_editor_property("mip_gen_settings", unreal.TextureMipGenSettings.TMGS_NO_MIPMAPS)
    lut.set_editor_property("lod_group", unreal.TextureGroup.TEXTUREGROUP_COLOR_LOOKUP_TABLE)
    lut.set_editor_property("address_x", unreal.TextureAddress.TA_CLAMP)
    lut.set_editor_property("address_y", unreal.TextureAddress.TA_CLAMP)
    eal.save_loaded_asset(lut)
    out["T_H3_DisplayLUT"] = lut
    return out


# --- graph helpers ----------------------------------------------------------

class Graph:
    def __init__(self, material, parameter_defaults=None):
        self.m = material
        self.y = 0
        self.parameter_defaults = parameter_defaults or {}

    def node(self, cls, x=-1400, **props):
        e = mel.create_material_expression(self.m, cls, x, self.y)
        self.y += 140
        for k, v in props.items():
            e.set_editor_property(k, v)
        return e

    def scalar(self, name, default=0.0):
        default = self.parameter_defaults.get("scalars", {}).get(name, default)
        return self.node(unreal.MaterialExpressionScalarParameter, parameter_name=name, default_value=default)

    def vector(self, name, default=(1.0, 1.0, 1.0, 1.0)):
        default = self.parameter_defaults.get("vectors", {}).get(name, default)
        return self.node(unreal.MaterialExpressionVectorParameter, parameter_name=name,
                         default_value=unreal.LinearColor(*default))

    def vector4(self, name, default):
        """A vector parameter as a float4 (its default output is the RGB
        three; the alpha comes from its own pin)."""
        v = self.vector(name, default)
        a = self.node(unreal.MaterialExpressionAppendVector, x=-1200)
        link(v, "", a, "A")
        link(v, "A", a, "B")
        return a

    def uv(self, index, scale_param=None, default_scale=1.0):
        tc = self.node(unreal.MaterialExpressionTextureCoordinate, x=-2000, coordinate_index=index)
        if not scale_param:
            return tc
        s = self.scalar(scale_param, default_scale)
        mul = self.node(unreal.MaterialExpressionMultiply, x=-1700)
        link(tc, "", mul, "A")
        link(s, "", mul, "B")
        return mul

    def texture(self, name, default, uvs, sampler=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR):
        default = self.parameter_defaults.get("textures", {}).get(name, default)
        t = self.node(unreal.MaterialExpressionTextureSampleParameter2D, x=-1100, parameter_name=name,
                      texture=default, sampler_type=sampler)
        link(uvs, "", t, "UVs")
        return t

    def cube(self, name, default, direction):
        t = self.node(unreal.MaterialExpressionTextureSampleParameterCube, x=-1100, parameter_name=name,
                      texture=default, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
        link(direction, "", t, "UVs")
        return t

    def custom(self, code, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT3, description="CE"):
        c = self.node(unreal.MaterialExpressionCustom, x=-500, code=code, output_type=output, description=description)
        ins = []
        for name, _src, _pin in inputs:
            ci = unreal.CustomInput()
            ci.set_editor_property("input_name", name)
            ins.append(ci)
        c.set_editor_property("inputs", ins)
        for name, src, pin in inputs:
            link(src, pin, c, name)
        return c

    def mask(self, src, r=False, g=False, b=False, a=False):
        m = self.node(unreal.MaterialExpressionComponentMask, x=-200, r=r, g=g, b=b, a=a)
        link(src, "", m, "")
        return m

    def to_screen(self, linear, cancel=None):
        """Divides by the camera's exposure, so `linear` is the value the
        tonemapper receives however the game's auto exposure moves.
        `ExposureCancel` 0 leaves the value to the camera instead: a Halo 3
        map's frame is exposed by Unreal's auto exposure, between the
        bounds its camera FX tag gives (tools/level/gen_ce_level.py)."""
        e = self.node(unreal.MaterialExpressionEyeAdaptationInverse, x=-100)
        # The inputs are the LightValueInput and AlphaInput properties;
        # their pin names are the properties' display names.
        if cancel is None:
            cancel = self.scalar("ExposureCancel", 1.0)
        if not any(mel.connect_material_expressions(cancel, "", e, pin)
                   for pin in ("Alpha Input", "AlphaInput", "Alpha")):
            raise RuntimeError("EyeAdaptationInverse: no alpha pin")
        for pin in ("Light Value Input", "LightValueInput", "Light Value", "LightValue"):
            if mel.connect_material_expressions(linear, "", e, pin):
                return e
        raise RuntimeError("EyeAdaptationInverse: no light value pin")

    def illum_exposure(self, glow=None, always_light=False):
        """Halo 3's share of the exposure for self-illumination, as a
        factor on a glow in linear light. The engine exposes what glows by
        fewer stops than what is lit: by (stops - offset) x scale + offset,
        the offset and scale from the camera FX tag, so the factor on a
        glow is 2^((scale - 1) x (stops - offset)). The stops are read off
        the camera: `IllumExposureRef` times the inverse of its multiplier
        is 2^(offset - stops) (tools/level/gen_ce_level.py h3_exposure).
        `IllumExposureScale` 1 (the default) is no change. `glow` gates it
        (a scalar, 1 where the surface's colour is a glow).

        The factor also carries `IllumUnit` (1 off a Halo 3 map): what one
        unit of Halo 3's light is in the frame's. A lit surface's light
        arrives as the lightmap page's (0.6 of the irradiance, where Halo
        3's shader takes the irradiance over pi), so a glow, which the tag
        gives in Halo 3's own units, is multiplied up to match
        (gen_ce_level.py h3_illum_exposure). `always_light` applies the
        unit whatever `glow` says (a light volume or particle is light
        under every blend)."""
        one = self.node(unreal.MaterialExpressionConstant3Vector, x=-300, constant=unreal.LinearColor(1, 1, 1, 1))
        e = self.node(unreal.MaterialExpressionEyeAdaptationInverse, x=-200)
        on = self.node(unreal.MaterialExpressionConstant, x=-300, r=1.0)
        if not any(mel.connect_material_expressions(on, "", e, pin)
                   for pin in ("Alpha Input", "AlphaInput", "Alpha")):
            raise RuntimeError("EyeAdaptationInverse: no alpha pin")
        if not any(mel.connect_material_expressions(one, "", e, pin)
                   for pin in ("Light Value Input", "LightValueInput", "Light Value", "LightValue")):
            raise RuntimeError("EyeAdaptationInverse: no light value pin")
        inputs = [("Inv", e, ""), ("Ref", self.scalar("IllumExposureRef", 1.0), ""),
                  ("Scale", self.scalar("IllumExposureScale", 1.0), ""),
                  ("Unit", self.scalar("IllumUnit", 1.0), "")]
        code = "return Unit * pow(max(Inv.x * Ref, 1e-12), 1.0 - Scale);"
        if glow is not None:
            inputs.append(("Glow", glow, ""))
            unit = "Unit" if always_light else "lerp(1.0, Unit, saturate(Glow))"
            code = "return %s * pow(max(Inv.x * Ref, 1e-12), (1.0 - Scale) * saturate(Glow));" % unit
        return self.custom(code, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT1,
                           description="H3 self-illumination exposure")

    def times(self, a, b):
        m = self.node(unreal.MaterialExpressionMultiply, x=-150)
        link(a, "", m, "A")
        link(b, "", m, "B")
        return m


# CE's periodic functions (self-illumination and UV animation) as 0..1:
# one, zero, cosine (and variable period), diagonal wave (and variable),
# slide (and variable), noise, jitter, wander, spark
# (docs/ce_map_conversion.md, "Periodic functions"). Cosine is
# 0.5 + 0.5 cos 2 pi x, 1 at x = 0; diagonal is a triangle from 0 at x = 0;
# slide is frac(x). The variable-period forms use their nominal period, and
# noise, jitter and wander a smooth value noise at different rates (4, 8
# and 1 a period: jitter as a new random value 30 times a period strobed
# Damnation's volume lights, 0.6 s, at 50 Hz, 2026-10-09). Spark
# rises over the first 35% of the period and decays over the rest: a hard
# on/off blip made Gephyrophobia's energy ropes flash every 5 s where CE's
# pulse (2026-10-02).
#
# Their input is (time + phase) / period, phase in seconds. A negative period
# runs the function backwards (Damnation's and Timberland's waterfalls slide
# with periods of -2 s and -6 s); a zero period counts as 1.
WAVE = r"""
#define CE_HASH(n) frac(sin(n) * 43758.5453)
#define CE_VNOISE(x) lerp(CE_HASH(floor(x)), CE_HASH(floor(x) + 1.0), smoothstep(0.0, 1.0, frac(x)))
#define CE_WAVE(fn, x) ((fn) < 0.5 ? 1.0 : (fn) < 1.5 ? 0.0 : (fn) < 3.5 ? 0.5 + 0.5 * cos(6.2831853 * (x))     : (fn) < 5.5 ? 1.0 - abs(2.0 * frac(x) - 1.0) : (fn) < 7.5 ? frac(x) : (fn) < 8.5 ? CE_VNOISE((x) * 4.0)     : (fn) < 9.5 ? CE_VNOISE((x) * 8.0) : (fn) < 10.5 ? CE_VNOISE(x)     : (frac(x) < 0.35 ? smoothstep(0.0, 0.35, frac(x)) : 1.0 - smoothstep(0.35, 1.0, frac(x))))
#define CE_PHASE(anim, t) (((t) + (anim).z) / (abs((anim).y) > 1e-6 ? (anim).y : 1.0))
"""

WAVE_END = r"""
#undef CE_HASH
#undef CE_VNOISE
#undef CE_WAVE
#undef CE_PHASE
"""

SRGB_TO_LINEAR = r"""
frame /= DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return lerp(hi, lo, step(frame, 0.04045)) * Exposure;
"""

# Tangent-space bump normal, flat when there is no bump map or it is used as
# a specular mask.
NORMAL_CODE = r"""
if (HasBump < 0.5 || BumpIsSpecMask > 0.5) return float3(0, 0, 1);
float3 N = Bump.rgb * 2.0 - 1.0;
return N * rsqrt(max(dot(N, N), 1e-8));
"""

# The reflection lookup direction, in CE's world space (Unreal's with y
# mirrored): the eye vector reflected about the bump normal, or about the
# vertex normal for a flat cube map; CE's cube maps are in D3D face order.
REFLECT_CODE = r"""
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float3 N = Flat > 0.5 ? VertexN : BumpN;
N *= rsqrt(max(dot(N, N), 1e-8));
float3 R = 2.0 * dot(N, E) * N - E;
return float3(R.x, -R.y, R.z);
"""

# The fixed-function passes of shader_environment, in one function. Inputs are
# raw (gamma-space) texels; `frame` is the colour CE would leave in the frame,
# still in gamma space, decoded to linear at the end.
#   texture pass: base, then the primary/secondary detail blend (by the base
#     alpha for blended types, by the secondary map's alpha for normal ones),
#     then the micro detail; functions 0 = 2BD, 1 = BD, 2 = B + 2D - 1, each
#     stage clamped as the combiners clamp their unsigned inputs;
#   lightmap pass: lightmap * material colour * mix(1, N.L, incident weight)
#     plus self-illumination (primary/secondary/plasma, each animating
#     between its off and on colour), clamped;
#   frame = lightmap pass * texture pass (no 2x);
#   specular lightmap (flag "lightmap") and the cube map reflection
#     (mix(c^8, c, tint) * brightness, tint and brightness between their
#     parallel and perpendicular values by the squared view term): added,
#     masked by the frame alpha (bump alpha * the texture pass's mask);
#   atmospheric fog over the result.
# Absent maps behave as neutral for their function (grey for the biased
# ones, white for multiply).
TEXTURE_PASS_CODE = r"""
float neutralD = (Func > 0.5 && Func < 1.5) ? 1.0 : 0.5;
float3 P = HasPrimary > 0.5 ? Primary.rgb : neutralD.xxx;
float3 Q = HasSecondary > 0.5 ? Secondary.rgb : neutralD.xxx;
float Pa = HasPrimary > 0.5 ? Primary.a : 1.0;
float Qa = HasSecondary > 0.5 ? Secondary.a : 1.0;
float pick = Type > 0.5 ? Base.a : Qa;
float3 D = lerp(Q, P, pick);
// shader_model (ModelShader): the multipurpose map's masks, in the PC
// order: r auxiliary, g self-illumination, b reflection, a change colour.
// Without a map nothing is masked off the reflection and nothing else is on.
float4 MP = HasMulti > 0.5 ? Multi : float4(0.0, 0.0, 1.0, 0.0);
bool model = ModelShader > 0.5;
if (model)
{
    // The detail mask: none, then reflection, self-illumination, change
    // colour and auxiliary, each inverted and plain.
    float dm = DetailMask;
    float mk = dm < 0.5 ? 1.0 : dm < 1.5 ? 1.0 - MP.b : dm < 2.5 ? MP.b : dm < 3.5 ? 1.0 - MP.g
        : dm < 4.5 ? MP.g : dm < 5.5 ? 1.0 - MP.a : dm < 6.5 ? MP.a : dm < 7.5 ? 1.0 - MP.r : MP.r;
    D = lerp(neutralD.xxx, P, mk);
}
float3 B = Base.rgb;
float3 R = Func < 0.5 ? 2.0 * B * D : (Func < 1.5 ? B * D : B + 2.0 * D - 1.0);
R = saturate(R);
float neutralM = (MicroFunc > 0.5 && MicroFunc < 1.5) ? 1.0 : 0.5;
float3 M = HasMicro > 0.5 ? Micro.rgb : neutralM.xxx;
float3 T = MicroFunc < 0.5 ? 2.0 * R * M : (MicroFunc < 1.5 ? R * M : R + 2.0 * M - 1.0);
T = saturate(T);
"""

# Halo 3's terrain shader (M_CE_EnvironmentTerrain): the blend map's four
# channels weigh four materials, each its base map times its detail map
# (the detail at Halo 3's 2^2.2 in linear light), summed by weight and
# tinted. The result stands in for the environment's base map, with the
# weight of the specular materials as its alpha (the specular mask), so
# everything after the texture pass is the environment's own.
TERRAIN_CODE = r"""
float4 w = W * On;
float s = w.r + w.g + w.b + w.a;
float on = On.r + On.g + On.b + On.a;
w = s > 1e-4 ? w / s : On / max(on, 1.0);
float3 c = 0.0.xxx;
c += w.r * (HasBase.r > 0.5 ? pow(L0, 2.2) : 1.0.xxx) * (HasDetail.r > 0.5 ? pow(D0, 2.2) * 4.59479 : 1.0.xxx);
c += w.g * (HasBase.g > 0.5 ? pow(L1, 2.2) : 1.0.xxx) * (HasDetail.g > 0.5 ? pow(D1, 2.2) * 4.59479 : 1.0.xxx);
c += w.b * (HasBase.b > 0.5 ? pow(L2, 2.2) : 1.0.xxx) * (HasDetail.b > 0.5 ? pow(D2, 2.2) * 4.59479 : 1.0.xxx);
c += w.a * (HasBase.a > 0.5 ? pow(L3, 2.2) : 1.0.xxx) * (HasDetail.a > 0.5 ? pow(D3, 2.2) * 4.59479 : 1.0.xxx);
return float4(pow(saturate(c * Tint), 1.0 / 2.2), dot(w, Spec));
"""

# Per-layer blended tangent-space normal maps for M_CE_EnvironmentTerrain.
# Falls back verbatim to Fallback when TerrainHasBump is all zeros so existing
# maps cooked with a single Bump map render byte-for-byte identically.
TERRAIN_BUMP_CODE = r"""
float4 w = W * On;
float s = w.r + w.g + w.b + w.a;
float on = On.r + On.g + On.b + On.a;
w = s > 1e-4 ? w / s : On / max(on, 1.0);
if (dot(HasBump, On) < 0.5) return Fallback;
float3 n = 0.0.xxx;
float a = 0.0;
n += w.r * (HasBump.r > 0.5 ? (B0.rgb * 2.0 - 1.0) : float3(0.0, 0.0, 1.0));
n += w.g * (HasBump.g > 0.5 ? (B1.rgb * 2.0 - 1.0) : float3(0.0, 0.0, 1.0));
n += w.b * (HasBump.b > 0.5 ? (B2.rgb * 2.0 - 1.0) : float3(0.0, 0.0, 1.0));
n += w.a * (HasBump.a > 0.5 ? (B3.rgb * 2.0 - 1.0) : float3(0.0, 0.0, 1.0));
a += w.r * (HasBump.r > 0.5 ? B0.a : 1.0);
a += w.g * (HasBump.g > 0.5 ? B1.a : 1.0);
a += w.b * (HasBump.b > 0.5 ? B2.a : 1.0);
a += w.a * (HasBump.a > 0.5 ? B3.a : 1.0);
float nl = length(n);
n = nl > 1e-4 ? n / nl : float3(0.0, 0.0, 1.0);
return float4(n * 0.5 + 0.5, saturate(a));
"""

# Halo 3's atmosphere on a surface that names its own setting (a sky
# shader: tools/level/ce_material_spec.py `h3_atmosphere_vectors`), as MCC's
# compiled vertex shaders work it out from the seven constants the engine
# packs from the `skya` setting. With d the distance to the eye plus the
# setting's bias (world units, never past its maximum thickness), h the
# heights of the eye and the surface above its sea level and H a height
# scale, the path through each gas is d H (e^(-h_surface / H) - e^(-h_eye /
# H)) / (h_eye - h_surface); the surface's colour is left times
# e^(-(Rayleigh coefficient x its path + Mie coefficient x its path)), and
# what the air scatters in is (Rayleigh term (1 + cos^2) + Mie term (1 + g
# + 2 g cos)^-1.5) x the sun's colour over the summed coefficients x what
# the first took away, cos between the ray to the eye and the sun.
# H3Atm0: the sun's direction (Unreal's axes), the distance bias.
# H3Atm1: the sun's colour over the summed coefficients, at the frame's
#         scale (0.6 pi a unit of radiance); the maximum thickness.
# H3Atm2: the Rayleigh coefficient, 1 + g.  H3Atm3: the Mie one, sea level.
# H3Atm4: the Rayleigh colour term, its height scale.
# H3Atm5: the Mie colour term (times 1 - g^2), its height scale.
# H3Atm6: 2 g, centimetres a world unit, unused, 1 when the surface has one.
H3_ATMOSPHERE = r"""
float3 atmE = 1.0.xxx;
float3 atmI = 0.0.xxx;
if (H3Atm6.w > 0.5)
{
    float wu = max(H3Atm6.y, 1.0);
    float3 av = (AtmC - AtmW) / wu;
    float ad = length(av);
    float ac = dot(av / max(ad, 1e-6), H3Atm0.xyz);
    ad = min(max(ad + H3Atm0.w, 0.0), H3Atm1.w);
    float hc = max(AtmC.z / wu - H3Atm3.w, 0.0);
    float hp = max(AtmW.z / wu - H3Atm3.w, 0.0);
    float dh = hc - hp;
    float HR = max(H3Atm4.w, 1e-3);
    float HM = max(H3Atm5.w, 1e-3);
    float sR, sM;
    if (dh * dh > 0.001)
    {
        sR = ad * HR * (exp(-hp / HR) - exp(-hc / HR)) / dh;
        sM = ad * HM * (exp(-hp / HM) - exp(-hc / HM)) / dh;
    }
    else
    {
        sR = ad * exp(-hc / HR);
        sM = ad * exp(-hc / HM);
    }
    atmE = exp(-(H3Atm2.xyz * sR + H3Atm3.xyz * sM));
    float3 ph = H3Atm4.xyz * (1.0 + ac * ac) + H3Atm5.xyz * pow(max(H3Atm2.w + H3Atm6.x * ac, 1e-4), -1.5);
    atmI = ph * H3Atm1.xyz * (1.0 - atmE);
}
"""

ENVIRONMENT_CODE = WAVE + TEXTURE_PASS_CODE + r"""
// The specular mask: normal base.a * lerp(secondary.a, primary.a,
// secondary.a), blended lerp(secondary.a, primary.a, base.a), blended base
// specular base.a.
float specMask = Type < 0.5 ? Base.a * lerp(Qa, Pa, Qa) : Type < 1.5 ? lerp(Qa, Pa, Base.a) : Base.a;
specMask *= HasMicro > 0.5 ? Micro.a : 1.0;

bool bumpIsMask = BumpIsSpecMask > 0.5;
float3 N = BumpN;
float3 L = Incident.rgb * 2.0 - 1.0;
L *= rsqrt(max(dot(L, L), 1e-8));
// Halo 3's (IncidentRaw): L is the dominant light's own direction, which
// the specular lobe below aims along; the bump turns against it leaned to
// within 30 degrees of the normal (blam-cache lighting::bump_light, whose
// unbumped term the page was divided by).
float3 Lb = L;
if (IncidentRaw > 0.5)
{
    float2 side = L.xy;
    float sl = length(side);
    float tilt = min(acos(clamp(L.z, -1.0, 1.0)), 0.5235988);
    Lb = sl > 1e-5 ? float3(side / sl * sin(tilt), cos(tilt)) : float3(0.0, 0.0, 1.0);
}
float bumpTerm = lerp(1.0, saturate(dot(N, Lb)), IncidentWeight);
float3 lm = HasLightmap > 0.5 ? Lightmap.rgb : 1.0.xxx;
// The level's baked corners (lightmap_bake: red, on the lightmap's UVs),
// which CE's lightmaps are too coarse to hold.
if (HasBake > 0.5)
{
    lm *= pow(saturate(BakeRange.z), BakeAO);
}

float3 S = 0.0.xxx;
if (HasSelfIllum > 0.5)
{
    float3 primary = lerp(SelfOff0, SelfOn0, CE_WAVE(SelfAnim0.x, CE_PHASE(SelfAnim0, Time)));
    float3 secondary = lerp(SelfOff1, SelfOn1, CE_WAVE(SelfAnim1.x, CE_PHASE(SelfAnim1, Time)));
    // Plasma: a sharp ridge where the animated value meets the map's
    // alpha; its off colour is added whatever the ridge.
    float plasma = CE_WAVE(SelfAnim2.x, CE_PHASE(SelfAnim2, Time));
    float pr = 1.0 - 2.0 * abs(plasma - SelfIllum.a);
    pr *= pr;
    float q = pr * pr >= 0.5 ? (2.0 * pr * pr - 1.0) * (2.0 * pr * pr - 1.0) : 0.0;
    S = SelfIllum.r * primary + SelfIllum.g * secondary + SelfIllum.b * (q * SelfOn2 + SelfOff2);
}
// Halo 2's self-illumination pass: the glow map's colour times channel 0,
// added over the lit, fogged surface rather than lit with it (its light
// fixtures are black where they glow).
float3 G = 0.0.xxx;
if (HasSelfIllum > 0.5 && SelfIllumAdd > 0.5)
{
    float3 glowGain = lerp(SelfOff0, SelfOn0, CE_WAVE(SelfAnim0.x, CE_PHASE(SelfAnim0, Time)));
    // Halo 3 (H3Hdr): its glow in linear light, at the tag's own intensity
    // (blam-cache h3 shader, MAX_GLOW); added to the frame below in linear
    // light too, at a glow's share of the exposure (IllumExposure, 1 off
    // a Halo 3 map).
    G = H3Hdr > 0.5 ? pow(saturate(SelfIllum.rgb), 2.2) * max(glowGain, 0.0) * IllumExposure
                    : saturate(SelfIllum.rgb * glowGain);
    S = 0.0.xxx;
}
if (model && HasModelSelfIllum > 0.5)
    S = MP.g * lerp(SelfOff1, SelfOn1, CE_WAVE(SelfAnim1.x, CE_PHASE(SelfAnim1, Time)))
        * (HasSICC > 0.5 ? SICC.rgb : 1.0.xxx);
if (Gen4Material > 0.5 && HasGen4Emissive > 0.5 && Gen4EmissiveIntensity > 0.0)
    G += pow(saturate(Gen4Emissive.rgb), 2.2) * Gen4EmissiveIntensity;
if (H2Specialized > 0.5 && H2ScopeScreen > 0.5)
    S = max(S, saturate(Base.rgb * H2PixelColor0.rgb));
// Halo 3's BSP (IncidentRaw). The dominant light: the lightmap's own texel
// by texel where the level has the page (HasH3Dominant; DomL already in
// tangent space), else the vertices'.
float w = saturate(IncidentWeight);
float3 Lh = L;
if (HasH3Dominant > 0.5)
{
    Lh = DomL * rsqrt(max(dot(DomL, DomL), 1e-8));
    w = saturate(DomW);
}
// The baked light before the page's division by the flat bump term (the
// normal leaned to within 30 degrees of the dominant light).
// The page sits under white by blam-cache's PAGE_HEADROOM (0.866), so
// its division by the flat bump term never clips; divided back out here.
float3 Ld = pow(saturate(lm * lerp(1.0, max(Lh.z, 0.8660254), w) / 0.8660254), 2.2);
// The page holds E (1 - e^(-0.6 m)) / m, m E's brightest channel
// (blam-cache lit_scale), a shoulder that keeps a sunlit wall within 8 bits;
// its brightest channel is 1 - e^(-0.6 m), so the light is brought back to
// 0.6 E exactly. Left on, the shoulder drew Guardian's sunlit pillars at
// under half of MCC's while the shade matched.
float Yv = min(max(Ld.r, max(Ld.g, Ld.b)), 0.95);
float unshoulder = Yv > 1e-4 ? -log(1.0 - Yv) / Yv : 1.0;
Ld *= unshoulder;
// Halo 3's own split (HasH3Intensity), for every surface of the level: the
// dominant light's colour Ip comes from the lightmap texel by texel; the
// ambient is the page's light less what that light gives this face through
// the probe (its constant, linear and rebuilt quadratic terms: 1/4, c/2 and
// 5/32 (3c^2 - 1) of it, c its angle to the face), and the light itself
// shines 0.281 pi of its colour along the bumped normal. With the light
// left in the page, faces turned from Guardian's sun kept a tenth of it
// and its shaded stone stood grey where MCC's is near black.
bool exact = IncidentRaw > 0.5 && HasH3Intensity > 0.5 && !model;
float3 Ip = 0.0.xxx;
float3 Eres = 0.0.xxx;
float3 h3Light = 0.0.xxx;
if (exact)
{
    Ip = pow(saturate(H3Intensity.rgb), 2.2) * 4.0 * unshoulder;
    float c = clamp(Lh.z, -1.0, 1.0);
    Eres = max(Ld - Ip * (0.25 + 0.5 * c + 0.15625 * (3.0 * c * c - 1.0)), 0.0);
    // Halo 3 turns the probe's whole linear term with the bumped normal,
    // not the dominant light's alone. The page holds that term at the flat
    // normal; its size along the dominant light, B, follows from the
    // directional share w (b / (a + b), blam-cache bump_light) as
    // w (Ld - Q) / (1 - w + w c), Q the rebuilt quadratic. The light's own
    // half of it (0.5 Ip) is in its lobe already. On Guardian, where the
    // dominant light carries most of the probe, it adds about a tenth to
    // the walls' relief.
    float3 B = w * max(Ld - Ip * 0.15625 * (3.0 * c * c - 1.0), 0.0) / max(1.0 - w + w * c, 0.1);
    h3Light = max(Eres + max(B - 0.5 * Ip, 0.0) * (dot(N, Lh) - c), 0.0) + 0.8828 * Ip * saturate(dot(N, Lh));
}
float3 lit = exact ? pow(h3Light, 1.0 / 2.2) * MaterialColor + S : lm * MaterialColor * bumpTerm + S;
if (DualVMF > 0.5 && HasLightmap > 0.5 && !model)
{
    float3 vmfRad = pow(saturate(Lightmap.rgb), 2.2);
    float vmfSplit = clamp(Lightmap.a, 0.0, 1.0);
    float3 dTanRaw = DomLTan * 2.0 - 1.0;
    float3 dir0 = (HasH3Dominant > 0.5 && dot(dTanRaw, dTanRaw) > 1e-4 && dTanRaw.z > 0.05)
        ? normalize(dTanRaw)
        : float3(0.0, 0.0, 1.0);
    float3 dir1Raw = float3(-dir0.x, -dir0.y, max(dir0.z, 0.25));
    float3 dir1 = normalize(dir1Raw);
    float c0 = clamp(dot(N, dir0), -1.0, 1.0);
    float c1 = clamp(dot(N, dir1), -1.0, 1.0);
    float cf0 = clamp(dir0.z, -1.0, 1.0);
    float cf1 = clamp(dir1.z, -1.0, 1.0);
    float w0 = 0.25 + 0.75 * vmfSplit;
    float w1 = (0.25 + 0.75 * (1.0 - vmfSplit)) * 0.65;
    float r0 = saturate(lerp(saturate(c0 * 0.65 + 0.35), saturate(c0), 0.4375) * (0.35 + 0.65 * exp(3.5 * (c0 - 1.0))));
    float r1 = saturate(lerp(saturate(c1 * 0.65 + 0.35), saturate(c1), 0.1875) * (0.35 + 0.65 * exp(1.5 * (c1 - 1.0))));
    float rf0 = saturate(lerp(saturate(cf0 * 0.65 + 0.35), saturate(cf0), 0.4375) * (0.35 + 0.65 * exp(3.5 * (cf0 - 1.0))));
    float rf1 = saturate(lerp(saturate(cf1 * 0.65 + 0.35), saturate(cf1), 0.1875) * (0.35 + 0.65 * exp(1.5 * (cf1 - 1.0))));
    float rBump = w0 * r0 + w1 * r1;
    float rFlat = max(w0 * rf0 + w1 * rf1, 1e-3);
    float aoVmf = HasBake > 0.5 ? clamp(BakeRange.z, 0.0, 2.0) : 1.0;
    float3 vmfDiff = vmfRad * (rBump / rFlat) * aoVmf;
    lit = pow(max(vmfDiff, 0.0), 1.0 / 2.2) * MaterialColor + S;
}
// A Halo 3 placed object (H3ObjectLight): its page texel is its brightest
// light under the same shoulder as the BSP pages' (on the brightest
// channel, tools/level/merge_ce_scene.py h3_page_peak), taken back off
// here as it is for Ld above; bumpTerm is the vertex's share of it, on the
// page's gamma. Left on, the shoulder held Sandbox's sunlit Forge blocks
// to a fraction of the sand they stand on.
if (H3ObjectLight > 0.5 && !exact)
{
    float3 pl = pow(saturate(lm), 2.2);
    float ym = min(max(pl.r, max(pl.g, pl.b)), 0.95);
    lit = lm * pow(ym > 1e-4 ? -log(1.0 - ym) / ym : 1.0, 1.0 / 2.2) * MaterialColor * bumpTerm + S;
    // Where the mesh carries each vertex's own light (its third and fourth
    // coordinates: red and green, then blue and a 2 that marks them;
    // merge_ce_scene.py), that light as it is, at the pages' 0.6: one
    // texel's colour cannot redden the faces turned to a base's light and
    // leave the rest pale. A mesh without them reads its lightmap
    // coordinate there, which is never over 1.
    if (ObjLightB.y > 1.5)
        lit = pow(max(0.6 * float3(ObjLightRG.xy, ObjLightB.x), 0.0), 1.0 / 2.2) * MaterialColor + S;
}
// An object's change colour tints its light (self-illumination included)
// where the multipurpose map's alpha says.
if (model && ModelCC > 0.5)
    lit *= lerp(1.0.xxx, ObjCC.rgb, MP.a);
float3 light = exact || H3ObjectLight > 0.5 ? max(lit, 0.0) : saturate(lit);
// "Detail after reflection" leaves the detail for last.
bool detailAfter = model && DetailAfter > 0.5;
float3 ccTint = 1.0.xxx;
if (H3HasChangeColor > 0.5)
{
    int ch = (int)clamp(H3ChangeColorChannels, 0.0, 4.0);
    if (ch >= 1) ccTint *= lerp(1.0.xxx, H3ChangeColor0, H3ChangeColorMask.r);
    if (ch >= 2) ccTint *= lerp(1.0.xxx, H3ChangeColor1, H3ChangeColorMask.g);
    if (ch >= 3) ccTint *= lerp(1.0.xxx, H3ChangeColor2, H3ChangeColorMask.b);
    if (ch >= 4) ccTint *= lerp(1.0.xxx, H3ChangeColor3, H3ChangeColorMask.a);
}
if (H3Chameleon > 0.5)
{
    float ndv = saturate(dot(normalize(BumpN), normalize(Eye)));
    float fres = pow(1.0 - ndv, max(H3ChameleonPower, 0.5));
    float3 chamTint = lerp(H3ChameleonColor0, H3ChameleonColor1, fres);
    ccTint *= lerp(1.0.xxx, chamTint, saturate(0.5 + 0.5 * fres));
}
if (H3Organism > 0.5)
{
    ccTint *= lerp(1.0.xxx, H3OrganismTint, saturate(H3OrganismCoeff * 0.5));
}
if (H2Specialized > 0.5)
{
    if (H2EmblemFlag > 0.5)
        ccTint *= lerp(H2PixelColor0.rgb, H2PixelColor1.rgb, Base.a);
    if (H2ActiveCamoOpaque > 0.5)
    {
        float fresCamo = pow(1.0 - saturate(dot(normalize(BumpN), normalize(Eye))), 3.0);
        ccTint *= lerp(1.0.xxx, H2PixelColor0.rgb, fresCamo * 0.75);
    }
}
float3 frame = light * (detailAfter ? B : T) * ccTint;

float frameAlpha = (HasBump > 0.5 ? Bump.a : 1.0) * specMask;
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
// Halo 3's two-lobe Phong (H3Lighting; MCC's static per-pixel pixel shader,
// docs/h3_map_conversion.md "Shaders"). The page's light splits into an
// ambient part and a dominant light along L (its directional share w);
// the bump turns against the dominant light alone, and the specular, the
// lightmap's light along the reflection and the cube are added to the
// diffuse in linear light. MCC's light before albedo is the page's over
// 0.6 pi; its terms are drawn here at our diffuse's scale (x 0.6 pi / 0.8).
bool h3 = H3Lighting > 0.5 && IncidentRaw > 0.5 && !model;
if (h3)
{
    float3 albL = pow(saturate(T), 2.2);
    // The probe's irradiance is a + b (n . d) with w = b / (a + b); without
    // the intensity page MCC's split is guessed from it: the dominant light
    // (1.5 b at normal incidence: a lone light's own constant term goes
    // with it) and the ambient left over (a - 0.5 b), so a lone light has
    // no ambient at all. T = a + b, from the page's light at this normal.
    const float toMcc = 1.0 / (0.6 * 3.14159265);
    const float fromMcc = 0.6 * 3.14159265 / 0.8;
    float3 lightL, Am, Dm;
    float anti = 1.0;
    if (exact)
    {
        lightL = h3Light;
        Am = Eres * toMcc;
        Dm = Ip / 0.6;
        // The highlight fades by what is left of the probe without the
        // dominant light (alpha), as Halo 3's anti-shadow control has it.
        anti = pow(saturate(1.0 - H3Intensity.a), 100.0 * H3AntiShadow);
    }
    else
    {
        float3 T3 = Ld / max(1.0 - w + w * saturate(Lh.z), 0.1);
        float3 Aw = max(1.0 - 1.5 * w, 0.0) * T3;
        float3 Dw = 1.5 * w * T3;
        lightL = Aw + Dw * saturate(dot(N, Lh));
        Am = Aw * toMcc;
        Dm = Dw * toMcc / 0.281;
    }
    float3 diffuseL = albL * pow(max(pow(lightL, 1.0 / 2.2) * MaterialColor + S, 0.0), 2.2);
    float3 V = Eye * rsqrt(max(dot(Eye, Eye), 1e-8));
    float nv = saturate(dot(N, V));
    float fr = pow(1.0 - nv, H3Fresnel);
    float P = lerp(H3NormalPower, H3GlancingPower, fr);
    float3 tint = H3CookTorrance > 0.5
        ? lerp(lerp(H3NormalTint, albL, H3TintBlend), 1.0.xxx, fr) * H3GlancingTint
        : lerp(lerp(H3NormalTint, H3GlancingTint, fr), albL, H3TintBlend);
    if (H3PbrMaps > 0.5)
    {
        float rMap = clamp(H3MaterialTex.g, 0.05, 1.0);
        P = clamp(0.27291 * pow(rMap, -2.1973), 1.0, 4096.0);
        tint *= H3SpecTintMap.rgb;
        diffuseL *= saturate(1.0 - H3MaterialTex.r);
    }
    float3 Rv = 2.0 * nv * N - V;
    float rl = dot(Rv, Lh);
    // The anti-shadow weighs the ambient left once the dominant light is
    // taken out of the probe (its own constant term, 0.282 of it, too),
    // over the dominant light: w is b / (a + b) of the irradiance, so the
    // probe's constant over its linear part is 1.1547 (1 - w) / w and that
    // residual is 0.5642 (1 - w) / w - 0.282, nothing for a lone light.
    // Counted with the dominant light's own constant, Guardian's walls
    // dimmed their lobe to a twentieth and showed no highlight. (Without
    // the intensity page only; with it, alpha holds the exact share.)
    if (!exact)
    {
        float a = max(0.5642 * (1.0 - w) / max(w, 1e-3) - 0.282, 0.0);
        anti = pow(saturate(1.0 - a * a / ((0.282 + a) * (0.282 + a) + 0.2387)), 100.0 * H3AntiShadow);
    }
    float3 analytic = Dm * tint * pow(saturate(rl), P) * (P + 1.0) / 6.2831853 * anti;
    // The area term (and the cube's weight) reads the whole probe, the
    // dominant light's share of it included: 0.423 of its constant less
    // 0.381 of its linear terms along the reflection.
    // MCC's pixel shader takes the constant part from the red channel
    // alone, for all three (its scalar L0): under a cyan light the sheen
    // is that much weaker in green and blue.
    float3 shr = (1.5 * Am.r + 0.1194 * Dm.r).xxx + 0.1859 * Dm * rl;
    // The mask goes as the square of the albedo's alpha in MCC: on
    // Guardian's ramp, a detail alpha of 0.98 drew 3.4 times the sheen of
    // the map's own (mean 0.49) and 0.165 drew 0.03 of 0.98's. Taken as
    // it is, flat metal shone some twice MCC's.
    float mask = H3NoMask > 0.5 ? 1.0 : specMask * specMask;
    float3 specL = mask * H3SpecCoef * (H3Analytic * analytic + H3Area * max(tint * shr, 0.0));
    if (H3RimFresnelCoef > 0.0)
    {
        float rimF = pow(1.0 - nv, max(H3RimFresnelPower, 0.01)) * H3RimFresnelCoef;
        specL += max(lerp(H3RimFresnelColor, albL, saturate(H3RimFresnelAlbedoBlend)), 0.0) * Dm * rimF * mask;
    }
    // The cube holds radiance times the tint, contribution and coefficient
    // (and blam-cache's LEVEL_CUBE_LIGHT), drawn at ReflPerp.
    float3 envL = 0.0.xxx;
    if (HasReflection > 0.5)
        envL = pow(saturate(Cube.rgb), 2.2) * pow(max(ReflPerp, 1.0), 2.2) * H3CubeScale * mask * max(tint * shr, 0.001);
    frame = pow(max(diffuseL + (specL + envL) * fromMcc, 0.0), 1.0 / 2.2);
}
if (SpecLightmap > 0.5 && !h3)
{
    float3 Et = Eye * rsqrt(max(dot(Eye, Eye), 1e-8));
    float ne = dot(N, Et);
    float3 Rv = 2.0 * ne * N - Et;
    float rl = saturate(dot(Rv, L));
    float lobe = ExtraShiny > 0.5 ? pow(rl, 32.0) : pow(rl, 8.0);
    float3 spec = lerp(SpecParallel, SpecPerpendicular, saturate(ne)) * SpecBrightness
        * (0.5 * (lm.r + lm.g + lm.b)) * saturate(8.0 * L.z) * saturate(8.0 * Et.z) * lobe;
    spec *= Overbright > 0.5 ? 2.0 : 1.0;
    if (bumpIsMask && HasBump > 0.5) spec *= Bump.rgb;
    frame += saturate(spec) * frameAlpha;
}
if (HasReflection > 0.5 && !h3)
{
    float3 Vn = VertexN * rsqrt(max(dot(VertexN, VertexN), 1e-8));
    float3 Bn = BumpW * rsqrt(max(dot(BumpW, BumpW), 1e-8));
    float ndv = (ReflectFlat > 0.5 && HasBump > 0.5 && !bumpIsMask) ? saturate(dot(E, Bn)) : saturate(dot(Vn, E));
    float v = ndv * ndv;
    float3 c = Cube.rgb;
    float3 c8 = c * c; c8 *= c8; c8 *= c8;
    float3 refl = H2LinearRefl > 0.5
        ? c * lerp(ReflPara, ReflPerp, ndv)
        : lerp(c8, c, lerp(SpecParallel, SpecPerpendicular, v)) * lerp(ReflPara, ReflPerp, v);
    if (bumpIsMask && HasBump > 0.5) refl *= Bump.rgb;
    float reflMask = frameAlpha;
    // The reflection lightmap mask: reflections dim in dark lightmap areas.
    // Halo 2 `lightmap_tex_env` DXBC (lines 91-101) evaluates `dp3(lm_raw, 0.752941)`
    // BEFORE doubling diffuse (`add r1, r1, r1`); because `h2/render.rs` stages
    // pre-doubled lightmaps (`LIGHTMAP_GAIN = 2.0`), dividing by 2 yields `0.376471`.
    if (!model && HasLightmap > 0.5 && LightmapReflScale < 1.0)
    {
        float lmLuma = H2LinearRefl > 0.5
            ? saturate(dot(lm, float3(0.376471, 0.376471, 0.376471)))
            : saturate(dot(lm, float3(0.502, 0.690, 0.314)));
        reflMask *= lerp(LightmapReflScale, 1.0, lmLuma);
    }
    if (model)
    {
        // shader_model: the cube colour as it is, times the tint and
        // brightness between parallel and perpendicular, masked by the
        // multipurpose map, faded out between the falloff and cutoff
        // distances.
        refl = c * lerp(SpecParallel * ReflPara, SpecPerpendicular * ReflPerp, v);
        reflMask = MP.b;
        if (ReflCutoff > 0.0)
            reflMask *= saturate((Depth - ReflCutoff) / min(ReflFalloff - ReflCutoff, -1.0));
    }
    // A placed object's reflection takes the light around it (CE's
    // per-object reflection tint, in the object lighting page).
    if (ObjectPage > 0.5) refl *= ObjTint.rgb;
    frame += saturate(refl) * reflMask;
}
// Halo 3 (H3Hdr) draws past white, to its display curve and bloom; CE's
// frame stops at 1.
bool hdr = H3Hdr > 0.5;
frame = hdr ? max(frame, 0.0) : saturate(frame);
if (detailAfter)
    frame = saturate(Func < 0.5 ? 2.0 * frame * D : (Func < 1.5 ? frame * D : frame + 2.0 * D - 1.0));
frame = lerp(frame, FogColor, FogAmount);
""" + H3_ATMOSPHERE + r"""
if (H3Atm6.w > 0.5)
    frame = pow(pow(max(frame, 0.0), 2.2) * atmE + atmI, 1.0 / 2.2);
// A Halo 3 frame is light to the 1/2.2 so far, and leaves as light. Sent
// through the sRGB decode below, the mismatch lifted the darks (x1.7 at
// 0.005, x1.2 at 0.02), and a dark panel beside a light one read flat and
// washed out next to MCC's.
// It is scaled here in linear light and returned: DisplayGain is a
// display-space divisor (the 1/2.2 power of the light's scale), and
// dividing an sRGB code by it cut the darks by 1.7 where it cut the rest
// by 3.2 (sRGB's linear toe), so the darks stood near twice too bright
// and the dimmest channel most of all: Guardian's cyan shade went grey.
float3 hdrL = pow(max(frame, 0.0), 2.2) + G * atmE;
if (hdr)
    return hdrL * pow(max(DisplayGain, 1e-4), -2.2) * Exposure;
frame = saturate(frame + G);
""" + SRGB_TO_LINEAR + WAVE_END

# A transparent map's texture coordinates (chicago and generic maps, and the
# shader_model base map). CE's texture-animation transform: u, v and rotation
# channels each animate as scale * wave(function, (t + phase) / period); the
# map's u/v scale applies to the incoming UV first, offsets and animation are
# added unscaled about the rotation centre c, and the rotation (map rotation
# plus its animation, in degrees) turns about c:
#   uv' = R(theta) ((su u, sv v) + (offset - c + anim)) + c
# Misc is (map rotation in degrees, centre u, centre v, map flags); map flags
# bit 2 / 3 clamp u / v. Map 0 alone: chicago flag bit 3 (first map is in
# screenspace) takes the screen position for UV, and bit 6 (scale first map
# with distance) multiplies its scale by the view depth in world units.
STAGE_UV_CODE = WAVE + r"""
float2 src = UV;
float2 scale = Xform.xy;
if (First > 0.5)
{
    int cf = (int)ChicagoFlags;
    if (cf & 8) src = Parameters.SvPosition.xy * View.ViewSizeAndInvSize.zw;
    if (cf & 64) scale *= Depth / 304.8;
}
float2 c = Misc.yz;
float2 anim = float2(UAnim.w * CE_WAVE(UAnim.x, CE_PHASE(UAnim, Time)),
                     VAnim.w * CE_WAVE(VAnim.x, CE_PHASE(VAnim, Time)));
float theta = radians(Misc.x + RAnim.w * CE_WAVE(RAnim.x, CE_PHASE(RAnim, Time)));
float2 p = src * scale + Xform.zw - c + anim;
float s = sin(theta), co = cos(theta);
float2 uv = float2(co * p.x - s * p.y, s * p.x + co * p.y) + c;
int mf = (int)Misc.w;
if (mf & 4) uv.x = clamp(uv.x, 0.0005, 0.9995);
if (mf & 8) uv.y = clamp(uv.y, 0.0005, 0.9995);
return uv;
""" + WAVE_END

# A chicago map 0 that is a cube map (first map type 1-3): the lookup
# direction, in CE's world space (Unreal's with y mirrored): 1 the eye vector
# reflected about the vertex normal, 2 from the object's origin to the
# surface, 3 from the camera to the surface.
FIRST_CUBE_CODE = r"""
float3 d;
if (Type < 1.5)
{
    float3 E = normalize(Cam);
    float3 N = normalize(VertexN);
    d = 2.0 * dot(N, E) * N - E;
}
else if (Type < 2.5) d = WorldPos - ObjectPos;
else d = WorldPos - CameraPos;
return float3(d.x, -d.y, d.z);
"""

# shader_transparent_chicago's colour and alpha chain (docs/ce_map_conversion.md,
# "Transparent shaders"). Map 0 starts the result; map k is folded in with
# map k-1's colour and alpha functions, so the last map's functions are never
# used: current, next map, multiply, double multiply, add, add signed current
# (next + 2 current - 1), add signed next (current + 2 next - 1), subtract
# current (next - current), subtract next (current - next), blend by the
# current or next map's alpha (and inverse). Map k-1's "alpha replicate"
# (map flag bit 1) reads the next map's alpha for its colour. A register read
# clamps to 0..1 at every stage.
#
# Then CE's fade stage, which takes each blend function to its neutral value
# as F goes to 0: the framebuffer fade (1 none, 1 - |N.V| fading when
# perpendicular, |N.V| when parallel), the atmospheric fog (queued
# transparents fade out in fog rather than taking its colour) and the alpha
# test (chicago flag bit 0: alpha must exceed 127/255). Alpha blend scales
# alpha, multiply and component min go to 1, double multiply to 0.5, add,
# subtract and component max scale the colour, alpha-multiply add both.
TRANSPARENT_CODE = r"""
float4 maps[4] = { M0, M1, M2, M3 };
float flags[4] = { S0.w, S1.w, S2.w, S3.w };
if (FirstType > 0.5) maps[0] = Cube;
float4 cur = saturate(maps[0]);
int count = (int)Count;
// MCC's shader_transparent_generic in place of the chicago chain (GENERIC_CODE).
if (GenCount > 0.5) { cur = saturate(Gen); count = 0; }
[unroll] for (int i = 0; i < 3; ++i)
{
    if (i + 1 >= count) break;
    float4 nxt = saturate(maps[i + 1]);
    float3 nc = ((int)flags[i] & 2) ? nxt.aaa : nxt.rgb;
    float cf = Fn[i], af = AFn[i];
    float3 c = cf < 0.5 ? cur.rgb : cf < 1.5 ? nc : cf < 2.5 ? cur.rgb * nc : cf < 3.5 ? 2.0 * cur.rgb * nc
        : cf < 4.5 ? cur.rgb + nc : cf < 5.5 ? nc + 2.0 * cur.rgb - 1.0 : cf < 6.5 ? cur.rgb + 2.0 * nc - 1.0
        : cf < 7.5 ? nc - cur.rgb : cf < 8.5 ? cur.rgb - nc : cf < 9.5 ? lerp(cur.rgb, nc, cur.a)
        : cf < 10.5 ? lerp(nc, cur.rgb, cur.a) : cf < 11.5 ? lerp(cur.rgb, nc, nxt.a) : lerp(nc, cur.rgb, nxt.a);
    float a = af < 0.5 ? cur.a : af < 1.5 ? nxt.a : af < 2.5 ? cur.a * nxt.a : af < 3.5 ? 2.0 * cur.a * nxt.a
        : af < 4.5 ? cur.a + nxt.a : af < 5.5 ? nxt.a + 2.0 * cur.a - 1.0 : af < 6.5 ? cur.a + 2.0 * nxt.a - 1.0
        : af < 7.5 ? nxt.a - cur.a : af < 8.5 ? cur.a - nxt.a : af < 9.5 ? lerp(cur.a, nxt.a, cur.a)
        : af < 10.5 ? lerp(nxt.a, cur.a, cur.a) : af < 11.5 ? lerp(cur.a, nxt.a, nxt.a) : lerp(nxt.a, cur.a, nxt.a);
    cur = saturate(float4(c, a));
}
float3 frame = cur.rgb * Tint;
if (H2Specialized > 0.5)
{
    if (H2MeterActiveCamo > 0.5)
        frame *= lerp(H2PixelColor0.rgb, H2PixelColor1.rgb, cur.a);
    if (H2WaypointEmblem > 0.5)
        frame *= lerp(H2PixelColor1.rgb, H2PixelColor0.rgb, cur.a);
}
float alpha = cur.a;

float F = 1.0;
float ndv = abs(dot(normalize(VertexN), normalize(Cam)));
if (FadeMode > 0.5) F = FadeMode < 1.5 ? 1.0 - ndv : ndv;
F *= 1.0 - FogAmount;
// CE's planar fog fades a transparent out as the atmospheric fog does
// (PLANAR_FOG_CODE).
F *= 1.0 - PlanarF;
if (((int)ChicagoFlags & 1) && alpha <= 127.0 / 255.0) F = 0.0;
int blend = (int)Blend;
if (blend == 0) alpha *= F;
else if (blend == 1 || blend == 5) frame = lerp(1.0.xxx, frame, F);
else if (blend == 2) frame = lerp(0.5.xxx, frame, F);
else if (blend == 7) { frame *= F; alpha *= F; }
else frame *= F;
frame *= Premultiply > 0.5 ? alpha : 1.0;
// Halo 3's atmosphere: an alpha blended surface is dimmed and takes the
// air's light as an opaque one does; any other is only dimmed.
""" + H3_ATMOSPHERE + r"""
if (H3Atm6.w > 0.5 && blend != 1 && blend != 2 && blend != 5)
{
    float3 fl = pow(max(frame, 0.0), 2.2) * atmE;
    if (blend == 0) fl += atmI * (Premultiply > 0.5 ? alpha : 1.0);
    frame = pow(fl, 1.0 / 2.2);
}

frame = max(frame, 0.0) / DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return float4(lerp(hi, lo, step(frame, 0.04045)) * Exposure, alpha);
"""

# shader_transparent_generic: the Xbox's register combiners, which the PC port
# replaced with chicago shaders; MCC's tags keep them (tools/level/mcc_tags.py,
# docs/ce_map_conversion.md "MCC's generic shaders"). A port of MCC's
# transparent_generic_shader.psh with the stages as parameters instead of
# compiled in. Registers R: t0-t3 (the maps), v0 (0, 0, 0, 1: no fog or fade
# here), v1 (|N.V| x3, 1 - |N.V|: CE's fade terms), r0 (alpha starts as t0's,
# as on the Xbox), r1, c0 and c1 (the stage's constants). Each stage reads
# four colour and four alpha inputs, each through its input mapping, forms
# A*B (or A.B) and C*D (or C.D) and their sum or mux (by r0's alpha), clamps,
# applies its output mapping and writes the three results to the registers
# its outputs name. The result is r0.
#
# Per stage s: GenCI/GenAI the colour and alpha inputs (input + 32 *
# mapping, inputs a-d); GenCO (ab output + 16 * ab function, cd output + 16 *
# cd function, ab-cd output, output mapping); GenAO (ab, cd and ab-cd
# outputs, output mapping); GenK0/GenK0Hi colour 0's animation bounds, RGBA;
# GenK1 colour 1; GenKA (colour 0's periodic function, its period, stage
# flags: 1 colour mux, 2 alpha mux).
GENERIC_STAGES = 7
GENERIC_CODE = WAVE + r"""
#define CEG_IN(v, m) ((m) == 0 ? max(v, 0.0) : (m) == 1 ? 1.0 - saturate(v) : (m) == 2 ? 2.0 * max(v, 0.0) - 1.0 \
    : (m) == 3 ? -2.0 * max(v, 0.0) + 1.0 : (m) == 4 ? max(v, 0.0) - 0.5 : (m) == 5 ? 0.5 - max(v, 0.0) \
    : (m) == 6 ? (v) : -(v))
#define CEG_OUT(v, m) ((m) == 1 ? (v) * 0.5 : (m) == 2 ? (v) * 2.0 : (m) == 3 ? (v) * 4.0 \
    : (m) == 4 ? (v) - 0.5 : (m) == 5 ? ((v) - 0.5) * 2.0 : (v))
// An output register's index in R, or -1 for discard.
#define CEG_REG(o) ((o) == 1 ? 6 : (o) == 2 ? 7 : (o) == 3 ? 4 : (o) == 4 ? 5 : (o) >= 5 && (o) <= 8 ? (o) - 5 : -1)
float4 CI[7] = { CI0, CI1, CI2, CI3, CI4, CI5, CI6 };
float4 AI[7] = { AI0, AI1, AI2, AI3, AI4, AI5, AI6 };
float4 CO[7] = { CO0, CO1, CO2, CO3, CO4, CO5, CO6 };
float4 AO[7] = { AO0, AO1, AO2, AO3, AO4, AO5, AO6 };
float4 K0[7] = { K00, K01, K02, K03, K04, K05, K06 };
float4 KH[7] = { KH0, KH1, KH2, KH3, KH4, KH5, KH6 };
float4 K1[7] = { K10, K11, K12, K13, K14, K15, K16 };
float4 KA[7] = { KA0, KA1, KA2, KA3, KA4, KA5, KA6 };
float4 t0 = FirstType > 0.5 ? Cube : M0;
float ndv = abs(dot(normalize(VertexN), normalize(Cam)));
float4 R[10] = { t0, M1, M2, M3, float4(0, 0, 0, 1), float4(ndv.xxx, 1.0 - ndv),
                 float4(0, 0, 0, t0.a), 0.0.xxxx, 0.0.xxxx, 0.0.xxxx };
int n = (int)GenCount;
[loop] for (int s = 0; s < 7; ++s)
{
    if (s >= n) break;
    float4 ka = KA[s];
    R[8] = lerp(K0[s], KH[s], CE_WAVE(ka.x, ka.y > 1e-6 ? Time / ka.y : 0.0));
    R[9] = K1[s];
    float3 cv[4];
    float av[4];
    [unroll] for (int k = 0; k < 4; ++k)
    {
        int id = (int)fmod(CI[s][k], 32.0), m = (int)(CI[s][k] / 32.0);
        float3 x = id == 0 ? 0.0.xxx : id == 1 ? 1.0.xxx : id == 2 ? 0.5.xxx : id == 3 ? -1.0.xxx
            : id == 4 ? -0.5.xxx : id <= 14 ? R[clamp(id - 5, 0, 9)].rgb : R[clamp(id - 15, 0, 9)].aaa;
        cv[k] = CEG_IN(x, m);
        int ida = (int)fmod(AI[s][k], 32.0), ma = (int)(AI[s][k] / 32.0);
        float y = ida == 0 ? 0.0 : ida == 1 ? 1.0 : ida == 2 ? 0.5 : ida == 3 ? -1.0 : ida == 4 ? -0.5
            : ida <= 14 ? R[clamp(ida - 5, 0, 9)].a : R[clamp(ida - 15, 0, 9)].b;
        av[k] = CEG_IN(y, ma);
    }
    int flags = (int)ka.z;
    int abo = (int)fmod(CO[s].x, 16.0), abf = (int)(CO[s].x / 16.0);
    int cdo = (int)fmod(CO[s].y, 16.0), cdf = (int)(CO[s].y / 16.0);
    int sumo = (int)CO[s].z, cm = (int)CO[s].w;
    float3 ab = abf == 1 ? dot(cv[0], cv[1]).xxx : clamp(cv[0] * cv[1], -1.0, 1.0);
    float3 cd = cdf == 1 ? dot(cv[2], cv[3]).xxx : clamp(cv[2] * cv[3], -1.0, 1.0);
    float3 abcd = clamp((flags & 1) ? (R[6].a >= 0.5 ? cd : ab) : ab + cd, -1.0, 1.0);
    ab = CEG_OUT(ab, cm); cd = CEG_OUT(cd, cm); abcd = CEG_OUT(abcd, cm);
    float aab = clamp(av[0] * av[1], -1.0, 1.0), acd = clamp(av[2] * av[3], -1.0, 1.0);
    float aabcd = clamp((flags & 2) ? (R[6].a >= 0.5 ? acd : aab) : aab + acd, -1.0, 1.0);
    int am = (int)AO[s].w;
    aab = CEG_OUT(aab, am); acd = CEG_OUT(acd, am); aabcd = CEG_OUT(aabcd, am);
    int r;
    r = CEG_REG(abo); if (r >= 0) R[r].rgb = ab;
    r = CEG_REG(cdo); if (r >= 0) R[r].rgb = cd;
    r = CEG_REG(sumo); if (r >= 0) R[r].rgb = abcd;
    r = CEG_REG((int)AO[s].x); if (r >= 0) R[r].a = aab;
    r = CEG_REG((int)AO[s].y); if (r >= 0) R[r].a = acd;
    r = CEG_REG((int)AO[s].z); if (r >= 0) R[r].a = aabcd;
}
#undef CEG_IN
#undef CEG_OUT
#undef CEG_REG
return R[6];
""" + WAVE_END


# Object shadows on a baked level. CE's colour T (what reaches the screen, the
# lightmap's sun included) is split in two: most of it stays emissive, and a
# share w is drawn as real sun light, base colour T*w*pi / (I * N.L * colour)
# lit by the level's directional light. Where the sun reaches, the two add up
# to T exactly; where a vehicle or a player blocks it, the share drops out and
# the shadow shows. AO 0 keeps the sky light and bounce off it, so nothing
# else changes. w fades out where the surface turns from the sun, and is
# capped so the base colour stays within 1. MJOLNIRLevelLoader sets the sun
# parameters from the level's environment.
#
# The lightmap already has the level's own shadows, so a share taken out
# where CE had none of its sun darkens them a second time (an object's shadow
# reaching through a platform, or the terrain casting at all). LightmapSun is
# the level's lightmap luminance in CE's shadow (x) and in its sun (y),
# measured from the lightmaps (tools/level/gen_ce_level.py): a texel near the
# shadow level gives up nothing, one in the sun gives up what takes it down to
# the shadow level, so an object's shadow is as dark as a baked one beside
# it. The lightmaps are gamma-space values; the colour is linear, hence the
# 2.2. Left at zero, the share is ShadowStrength everywhere, as before.
SUN_WEIGHT_CODE = r"""
float3 screen = max(Screen.rgb, 1e-4);
float ndl = saturate(dot(normalize(N), normalize(SunDir)));
float3 denom = max(SunIlluminance * ndl * SunColor.rgb, 1e-4);
float3 room = denom / (screen * 3.14159265);
float w = ShadowStrength * saturate(ndl * 4.0);
if (HasLightmap > 0.5 && LightmapSun.y > LightmapSun.x)
{
    float l = max(dot(Lightmap.rgb, float3(0.2126, 0.7152, 0.0722)), 1e-4);
    // Where the sun reached, traced (lightmap_bake: green) when the level
    // has it, else guessed from the lightmap's brightness, which takes lamp
    // light for sun.
    // With the terrain's shadow copy (SunVisBake), only where the whole
    // neighbourhood is in the sun (BakeRange.x, BAKE_RANGE_CODE): the copy's
    // sharp shadow edges and the bake's texel steps do not meet, and a share
    // taken out between them left black slivers (Blood Gulch's base wall,
    // 2026-10-05).
    float sunlit = HasBake > 0.5 ? (SunVisBake > 0.5 ? BakeRange.x : Bake.g)
        : smoothstep(0.5, 0.9, (l - LightmapSun.x) / (LightmapSun.y - LightmapSun.x));
    w = min(w, sunlit * (1.0 - pow(saturate(LightmapSun.x / l), 2.2)));
}
return min(w, min(room.r, min(room.g, room.b)));
"""

# CE's sun at a world position, from the level's sun mask (lightmap_bake's
# <stem>_sunmask, CE's lightmap luminance on the topmost upward surface per
# metre): 0 where CE had shade, 1 where it had sun, by the same guess the sun
# share makes from a lightmap (LightmapSun's shadow and sunlit levels); 1 off
# the mask or without one. The level's sun takes it as its light function
# (M_CE_SunLight), so objects stand in CE's shade, which is metres wide and
# soft where the traced geometry has none; the environment masters read it to
# know how much sun really reaches them.
SUN_MASK_CODE = r"""
if (HasSunMask < 0.5 || LightmapSun.y <= LightmapSun.x) return 1.0;
float2 uv = (WorldPos.xy - SunMaskXform.xy) * SunMaskXform.zw;
if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) return 1.0;
// Through a 3 x 3 tent a cell apart: bilinear alone, between 1 m cells and
// sharpened by the smoothstep below, drew a shadow's edge as scallops
// (Blood Gulch's base, 2026-10-06).
uint mw, mh;
SunMask.GetDimensions(mw, mh);
float2 cell = 1.0 / float2(max(mw, 1u), max(mh, 1u));
float4 m = 0.0.xxxx;
float mwt = 0.0;
[unroll] for (int i = -1; i <= 1; ++i)
[unroll] for (int j = -1; j <= 1; ++j)
{
    float4 t = Texture2DSampleLevel(SunMask, SunMaskSampler, uv + float2(i, j) * cell, 0.0);
    float wt = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0) * t.g;
    m += t * wt;
    mwt += wt;
}
if (mwt < 0.5) return 1.0;
m /= mwt;
// 0.15-0.55 of the way from shade to sun: a sunlit face CE drew dimmer
// than open ground (Blood Gulch's base roof, about halfway) is still sun.
return smoothstep(0.15, 0.55, (m.r - LightmapSun.x) / (LightmapSun.y - LightmapSun.x));
"""


def sun_mask_node(g, white):
    """SUN_MASK_CODE's node: the mask texture and its placement as
    parameters (MJOLNIRLevelLoader sets them, and LightmapSun)."""
    mask = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="SunMask",
                  texture=white, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    return g.custom(SUN_MASK_CODE, [
        ("WorldPos", g.node(unreal.MaterialExpressionWorldPosition), ""), ("SunMask", mask, ""),
        ("SunMaskXform", g.vector4("SunMaskXform", (0, 0, 0, 0)), ""),
        ("HasSunMask", g.scalar("HasSunMask", 0.0), ""),
        ("LightmapSun", g.vector("LightmapSun", (0.0, 0.0, 0.0, 0.0)), ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="CE sun mask")


# The least and the most sun visibility (the bake's G) in a 3 x 3 texel
# neighbourhood, BakeMargin texels apart: CE's sun and shade with their
# edges pulled in by about that much. And the corners' occlusion (R) through
# a 3 x 3 tent a texel apart: unfiltered, a crease's darkest line followed
# the texels' steps and came out toothed (Blood Gulch's cliffs).
BAKE_RANGE_CODE = r"""
uint w, h;
Bake.GetDimensions(w, h);
float2 texel = 1.0 / float2(max(w, 1u), max(h, 1u));
float2 t = BakeMargin * texel;
// Only taps in this texel's chart (the bake's alpha, lightmap_bake
// chart_ids): a tap in the chart packed beside it on the page read another
// surface's values and drew the chart's edge as a line (Blood Gulch's
// cliffs, 2026-10-06). A bake without charts has 1 everywhere.
float id = Texture2DSampleLevel(Bake, BakeSampler, UV, 0.0).a;
float lo = 1.0, hi = 0.0, ao = 0.0, aw = 0.0;
[unroll] for (int i = -1; i <= 1; ++i)
[unroll] for (int j = -1; j <= 1; ++j)
{
    float4 s = Texture2DSampleLevel(Bake, BakeSampler, UV + float2(i, j) * t, 0.0);
    if (abs(s.a - id) < 0.5 / 255.0)
    {
        lo = min(lo, s.g);
        hi = max(hi, s.g);
    }
    float4 a = Texture2DSampleLevel(Bake, BakeSampler, UV + float2(i, j) * texel, 0.0);
    if (abs(a.a - id) < 0.5 / 255.0)
    {
        float tent = (i == 0 ? 2.0 : 1.0) * (j == 0 ? 2.0 : 1.0);
        ao += tent * a.r;
        aw += tent;
    }
}
if (hi < lo) { lo = hi = Texture2DSampleLevel(Bake, BakeSampler, UV, 0.0).g; }
return float4(lo, hi, aw > 0.0 ? ao / aw : 1.0, 0.0);
"""

# The terrain's debug view (DebugView, MJOLNIRLevelLoader's
# `mjolnir_terrain_debug`): one layer of the light, as a display value.
#  1 CE's lightmap  2 baked corners  3 the bake's sky visibility
#  4 the bake's sun visibility  5 the sun mask  6 the sun share drawn as
#  Unreal sun  7 the headlight top-up  8 the base colour Unreal lights
#  9 the bake's charts  (10 Unreal's light alone, 11 CE's alone: below)
DEBUG_CODE = r"""
int m = (int)round(DebugView);
float3 v = 0.0.xxx;
if (m == 1) v = Lightmap.rgb;
else if (m == 2) v = pow(saturate(BakeRange.z), BakeAO).xxx;
else if (m == 3) v = Bake.bbb;
else if (m == 4) v = Bake.ggg;
else if (m == 5) v = SunMaskS.xxx;
else if (m == 6) v = float3(saturate(W * SunMaskS), 0.0, 0.0);
else if (m == 12) v = SunShare.rgb;
else if (m == 14) v = Full.rgb;
else if (m == 15) v = Amb.rgb;
else if (m == 7) v = sqrt(saturate(Dyn.rgb));
else if (m == 8) v = sqrt(saturate(Base.rgb));
else if (m == 9)
{
    float a = Bake.a * 255.0;
    v = frac(float3(a * 0.137, a * 0.291, a * 0.453));
}
return pow(saturate(v), 2.2);
"""

SUN_BASE_CODE = r"""
float ndl = saturate(dot(normalize(N), normalize(SunDir)));
float3 denom = max(SunIlluminance * ndl * SunColor.rgb, 1e-4);
return saturate(Screen.rgb * W * 3.14159265 / denom);
"""

# W is the share the sun really draws: the base colour's share (SUN_WEIGHT_CODE)
# times the sun mask, which the level sun's light function applies too.
SUN_EMISSIVE_CODE = r"""
float3 e = Screen.rgb * (1.0 - W * SunMaskS);
// The sun's light on the dynamic albedo (DYNAMIC_ALBEDO_CODE) comes back out.
return max(e - Dyn.rgb * SunIlluminance * SunColor.rgb * Dyn.a / 3.14159265, 0.0);
"""

# Dynamic lights on a baked level. Every Unreal light multiplies the base
# colour, which holds only the sun's share (SUN_BASE_CODE): about the
# surface's colour where CE had sun, nothing where it had shade, so a
# headlight, muzzle flash or explosion lit only the sunny ground. This tops
# the base colour up to what the sun share would be if CE had the pixel in
# full sun: its colour taken to the lightmap's sunlit level (LightmapSun),
# shared as at that level, so a beam crossing from sun into shade keeps one
# strength (DynamicAlbedo scales it; 0 leaves the material as it was). Before
# 2026-10-06 the target was the texture's albedo, about twice the sunlit
# share, and the beam jumped where the top-up began.
#
# The sun must not light the top-up beyond what the emissive gives back.
# With the terrain's shadow copy (SunVisBake) and a bake: where the bake has
# shade all round (BakeRange.y) the copy keeps the sun off and nothing comes
# back; where it has sun the sun reaches as far as the sun mask lets it
# (SunMaskS) and the emissive gives that back, which caps the top-up; in
# between, by the bake's sun visibility there. Without the copy the sun reaches everywhere the
# surface faces it. Either way the level is unchanged where no other light
# falls. Returns the top-up and, in alpha, the sun's N.L times visibility on
# it.
DYNAMIC_ALBEDO_CODE = r"""
if (DynamicAlbedo <= 0.0 || HasLightmap < 0.5 || LightmapSun.y <= LightmapSun.x) return 0.0.xxxx;
float ndl = saturate(dot(normalize(N), normalize(SunDir)));
float l = max(dot(Lightmap.rgb, float3(0.2126, 0.7152, 0.0722)), 0.5 * LightmapSun.x);
float gain = pow(LightmapSun.y / l, 2.2);
float wFull = ShadowStrength * (1.0 - pow(saturate(LightmapSun.x / LightmapSun.y), 2.2));
float3 full = saturate(Screen.rgb * gain * wFull * 3.14159265
    / max(SunIlluminance * max(ndl, 0.3) * SunColor.rgb, 1e-4));
float3 a = max(full * DynamicAlbedo - Base.rgb, 0.0);
float lo = 1.0, hi = 1.0;
if (SunVisBake > 0.5)
{
    // Shade by the bake's own value, so no band is left without a top-up
    // (a black line along every shadow edge under a headlight, Blood
    // Gulch's base doorways, 2026-10-06). Sun only where the neighbourhood
    // has it all round (BakeRange.x), as the sun share has: by the bake's
    // own value, the light given back where the copy's shadow and the
    // bake's disagree left a dark line along a wall's foot (the base ramps).
    if (HasBake > 0.5) { lo = BakeRange.x; hi = saturate(Bake.g); }
    else lo = hi = smoothstep(0.5, 0.9, (l - LightmapSun.x) / (LightmapSun.y - LightmapSun.x));
}
float3 need = a * lo * SunIlluminance * SunMaskS * ndl * SunColor.rgb / 3.14159265;
float3 left = max(Screen.rgb * (1.0 - W * SunMaskS), 0.0);
float k = 1.0;
if (need.r > left.r) k = min(k, left.r / need.r);
if (need.g > left.g) k = min(k, left.g / need.g);
if (need.b > left.b) k = min(k, left.b / need.b);
float shade = SunVisBake > 0.5 ? 1.0 - hi : 0.0;
float sun = lo * k;
// The band between (the bake has sun here, but not all round): no sun share
// either (SUN_WEIGHT_CODE), so without a top-up of its own a headlight drew
// it as a black line. Nothing is given back for it, so where the sun does
// reach it would show as a bright strip (Blood Gulch's ramps, 2026-10-06):
// it fades out as much as the sun mask lets the sun fall on it, so it lives
// in CE's shade, where headlights matter, and leaves sunlit ground alone.
float band = max(hi - lo, 0.0) * (1.0 - SunMaskS * saturate(ndl * 1.5));
float share = shade + sun + band;
return float4(a * share, share > 0.0 ? sun * SunMaskS * ndl / share : 0.0);
"""


# Unreal-lit terrain (UnrealLit 1, MJOLNIRLevelLoader `mjolnir_terrain_lights
# unreal`): Unreal draws all the direct light, the sun, headlights, flashes
# and explosions alike, over the surface's own colour, and CE's lightmap
# keeps only its ambient light (the sky's fill, the bounce, its lamps).
#
# The colour (SUNLIT_CODE) is CE's texture pass as CE drew it in full sun:
# A x (lightmap sunlit level x material colour), its display gain undone and
# decoded, as screen colour, over the sun the material is told of
# (SunIlluminance) and flat ground's N.L, times AlbedoGain (0.5: the
# renderer's response is twice what the material assumes), so flat sunlit
# ground matches CE, and Unreal's own N.L, with CE's bump map as the normal,
# shades the rest.
#
# The emissive (UNREAL_AMBIENT_CODE) is CE's colour less what Unreal's sun
# adds unshadowed, so in the sun the frame is CE's; and never below CE's
# ambient: CE's colour with the lightmap taken
# down to what CE's sun did not give: where the lightmap is at its sunlit
# level, to its shadow level (LightmapSun.x, times AmbientGain); where it is
# darker (shade, a base interior's lamps), as it is; judged from the lightmap
# alone, not the bake, which knows shadows CE's coarse lightmap never held
# (by the bake, a cliff face Unreal shades but CE lit kept CE's full sun as
# its ambient and showed flat and bright, 2026-10-06). The baked corners stay
# in it, as ambient occlusion should. The terrain takes no Unreal sky or bounce
# light (ambient occlusion 0), which would count the ambient twice; its
# emissive still bounces onto everything else through Lumen.
SUNLIT_CODE = TEXTURE_PASS_CODE + r"""
float3 A = (model && DetailAfter > 0.5) ? B : T;
if (HasSunShare > 0.5)
{
    // The sun's part of CE's frame, per channel: the texture pass at the
    // solver's ambient page with the sky's sun (SunCE, colour x power) put
    // back at this texel's N.L, clamped as tool.exe clamps, less the pass at
    // the ambient page alone. Per channel because the lightmap adds in its
    // own space and the screen does not (a luma share drew a grey sun over a
    // blue ambient). The environment pass is not used for it: its bump
    // modulation against the baked incident direction darkens flat ground's
    // sun share by a third under a 40 degree sun (Blood Gulch, 2026-10-08).
    // N.L no lower than 0.3 (UNREAL_BASE_CODE divides by the same): this is
    // the colour every Unreal light multiplies, and at the texel's own N.L
    // a face turned from the sun had none, so headlights stopped at a hard
    // line on Death Island's cliffs (2026-10-08).
    float3 amb = saturate(SunShare.rgb);
    float cosl = max(dot(normalize(N), normalize(SunDir)), 0.3);
    float3 full = amb + SunCE.rgb * cosl;
    float mx = max(full.r, max(full.g, full.b));
    if (mx > 1.0) full /= mx;
    full = saturate(full);
    float3 f1 = saturate(A * saturate(full * MaterialColor)) / DisplayGain;
    float3 f0 = saturate(A * saturate(amb * MaterialColor)) / DisplayGain;
    float3 s1 = lerp(pow((f1 + 0.055) / 1.055, 2.4), f1 / 12.92, step(f1, 0.04045));
    float3 s0 = lerp(pow((f0 + 0.055) / 1.055, 2.4), f0 / 12.92, step(f0, 0.04045));
    return max(s1 - s0, 0.0) * Exposure;
}
// The lightmap level the surface takes in full sun: its own where the bake
// has it in the sun (CE drew some sunlit faces darker than others: the base
// roof at ~0.6 against the open ground's 0.97), the level's sunlit level
// where the bake has shade (there CE's lightmap holds no sun to go by).
// Taking the level's everywhere drew the roof nearly white (2026-10-06).
bool levels = LightmapSun.y > LightmapSun.x;
float l = HasLightmap > 0.5 ? max(dot(Lightmap.rgb, float3(0.2126, 0.7152, 0.0722)), 1e-4) : 1.0;
float reach = HasBake > 0.5 ? saturate(Bake.g) : 1.0;
// Where CE had sun (its own lightmap, as the sun mask judges it), its
// brightness there; where CE had shade, the level's sunlit level, for the
// headlights (the level's sun is masked off there, M_CE_SunLight).
float ceSun = levels ? smoothstep(0.15, 0.55, (l - LightmapSun.x) / (LightmapSun.y - LightmapSun.x)) : 1.0;
float level = levels ? lerp(LightmapSun.y, max(l, LightmapSun.x), ceSun * reach) : 1.0;
float shadeL = LightmapSun.x;
float3 frame = saturate(A * saturate(level * MaterialColor)) / DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
// Only the sun's part of it: CE's ambient (its shadow level) stays CE's.
float share = levels ? 1.0 - pow(saturate(shadeL / level), 2.2) : 1.0;
return lerp(hi, lo, step(frame, 0.04045)) * Exposure * share;
"""

UNREAL_BASE_CODE = r"""
if (ObjectPage > 0.5) return 0.0.xxx;
float flat = max(normalize(SunDir).z, 0.3);
// With the solver's shares the sunlit colour already holds this texel's
// own N.L (the share was solved with it), so that is what Unreal's N.L
// must cancel, not flat ground's; no lower than the 0.3 SUNLIT_CODE took
// it at, so a face turned from the sun keeps its colour for the other
// lights (Unreal's sun adds nothing there by its own N.L).
if (HasSunShare > 0.5) flat = max(dot(normalize(N), normalize(SunDir)), 0.3);
return saturate(Sunlit.rgb * 3.14159265 / max(SunIlluminance * flat * SunColor.rgb, 1e-4) * AlbedoGain);
"""

UNREAL_AMBIENT_CODE = r"""
if (HasLightmap < 0.5) return Screen.rgb;
// A placed object (ObjectPage) draws CE's own lighting for it: the light
// sampled under it from the lightmap, the tree's soft shadow and all, shaded
// by its incident direction (merge_ce_scene.py). Unreal's sun does not
// light it (UNREAL_BASE_CODE): CE never shadowed scenery dynamically, and
// under the terrain copy's shadows a boulder under a tree drew half bright
// and half black, and boughs shadowed each other black (Danger Canyon,
// 2026-10-08).
if (ObjectPage > 0.5) return Screen.rgb;
if (HasSunShare > 0.5)
{
    // CE's frame drawn from the texel's light without the sun (Ambient:
    // the texture pass over the solver's ambient page): CE's ambient, fill
    // and bounce, which no shadow edge crosses. Unreal's sun and the terrain
    // copy's shadows draw the rest, so the lightmap's own shadow edge (its
    // texels, bilinear, scalloped at any scale) never shows inside the
    // crisp one (Blood Gulch's base roof, 2026-10-08).
    return Ambient.rgb * AmbientGain;
}
float l = max(dot(Lightmap.rgb, float3(0.2126, 0.7152, 0.0722)), 1e-4);
// CE's shade is brighter the less sky a surface sees (its radiosity): on
// Blood Gulch the lightmap in shade has a median of 0.18 open to the sky and
// 0.53 enclosed, against its shadow level of 0.19 (2026-10-06), so the level
// is scaled by the bake's sky visibility from x 2.8 down to x 1.
float skyShade = HasBake > 0.5 ? lerp(2.8, 1.0, smoothstep(0.05, 0.6, Bake.b)) : 1.0;
float global = LightmapSun.y > LightmapSun.x ? LightmapSun.x * skyShade : l;
// In the open, CE's shadow level, so a shadow on open sunlit ground is as
// dark as CE's shadows are.
float shadeOpen = global * AmbientGain;

// In the open, CE's ambient is its shade (what SUNLIT_CODE left out).
float3 floorO = Screen.rgb * pow(saturate(min(l, shadeOpen) / l), 2.2);
// What Unreal's sun adds here when nothing shadows it (SunResponse: the
// renderer's measured response, 2026-10-06: base colour x SunIlluminance / pi
// reaches the screen at about twice that), and CE's colour beyond it: in the
// sun the two add up to CE's frame exactly, steep faces and all; in Unreal's
// shadow the sun's part is gone, down to CE's shade.
float ndl = saturate(dot(normalize(N), normalize(SunDir)));
float flat = max(normalize(SunDir).z, 0.3);
float3 direct = saturate(Sunlit.rgb * 3.14159265 / max(SunIlluminance * flat * SunColor.rgb, 1e-4) * AlbedoGain)
    * SunIlluminance * ndl * SunColor.rgb / 3.14159265 * SunResponse * SunMaskS;
float3 open = max(Screen.rgb - direct, floorO);
// Where the geometry keeps the sun out (the bake's sun visibility), Unreal
// adds no sun and CE's colour stays as CE drew it, its lamps and its leaks
// alike (the lip under Blood Gulch's overhang). Until 2026-10-07 a leak next
// to CE's shade was taken down to that shade, judged from the darkest
// lightmap texel within two; but a page packs CE's charts edge to edge and
// many cliff triangles are charts of their own, so read across a chart's
// edge it took an unrelated surface's shade (Danger Canyon's cliffs: an L
// and a line along chart edges), and kept inside the chart it changed at
// every seam (whole triangles stepped dark). Knowing CE's shade nearby needs
// a neighbourhood on the surface, not on the page.
float reach = HasBake > 0.5 ? saturate(Bake.g) : 1.0;
return lerp(Screen.rgb, open, reach);
"""

# True UE5 Lumen-lit PBR path (`LumenLit 1`, `--render-mode ue5`):
# - `LUMEN_BASE_CODE`: pure linear PBR albedo from the original Halo texture pass
#   (CE base/detail/micro, Halo 2, Halo 3 base/detail, and 4-layer Halo 3 terrain)
#   clamped <= 0.85 for stable multi-bounce Lumen GI, with the authored specular
#   mask packed into alpha.
# - `LUMEN_EMISSIVE_CODE`: strictly true self-illumination (lights, glowing trims,
#   plasma strips) scaled by `LumenEmissiveGain`; zero on walls/terrain/rocks so
#   deferred bullet-hole decals, shadows, and Lumen GI operate at full fidelity.
# - `LUMEN_PBR_CODE`: routes tangent-space normals (including 4-layer terrain bump
#   and structure relief), tag-driven Roughness/Specular/Metallic, and baked AO
#   (unlocking Lumen SkyLight and indirect GI instead of AO = 0).
LUMEN_BASE_CODE = TEXTURE_PASS_CODE + r"""
float3 A = (model && DetailAfter > 0.5) ? B : T;
if (model && ModelCC > 0.5)
    A = lerp(A, A * ObjCC.rgb, MP.a);
if (H3HasChangeColor > 0.5)
{
    int ch = (int)clamp(H3ChangeColorChannels, 0.0, 4.0);
    if (ch >= 1) A *= lerp(1.0.xxx, H3ChangeColor0, H3ChangeColorMask.r);
    if (ch >= 2) A *= lerp(1.0.xxx, H3ChangeColor1, H3ChangeColorMask.g);
    if (ch >= 3) A *= lerp(1.0.xxx, H3ChangeColor2, H3ChangeColorMask.b);
    if (ch >= 4) A *= lerp(1.0.xxx, H3ChangeColor3, H3ChangeColorMask.a);
}
if (H3Chameleon > 0.5)
{
    float ndv = saturate(dot(normalize(BumpN), normalize(Eye)));
    float fres = pow(1.0 - ndv, max(H3ChameleonPower, 0.5));
    float3 chamTint = lerp(H3ChameleonColor0, H3ChameleonColor1, fres);
    A = lerp(A, A * chamTint, saturate(0.5 + 0.5 * fres));
}
if (H3Organism > 0.5)
{
    A = lerp(A, A * H3OrganismTint, saturate(H3OrganismCoeff * 0.5));
}
if (H2Specialized > 0.5)
{
    if (H2EmblemFlag > 0.5)
        A *= lerp(H2PixelColor0.rgb, H2PixelColor1.rgb, Base.a);
    if (H2ActiveCamoOpaque > 0.5)
    {
        float fresCamo = pow(1.0 - saturate(dot(normalize(BumpN), normalize(Eye))), 3.0);
        A *= lerp(1.0.xxx, H2PixelColor0.rgb, fresCamo * 0.75);
    }
}
float3 lin = pow(saturate(A * MaterialColor), 2.2);
float specMask = H3Lighting > 0.5
    ? (H3NoMask > 0.5 ? 1.0 : Base.a)
    : (model ? MP.b : (Type < 0.5 ? Base.a * lerp(Qa, Pa, Qa) : Type < 1.5 ? lerp(Qa, Pa, Base.a) : Base.a));
return float4(min(lin, 0.85.xxx), saturate(specMask));
"""

LUMEN_EMISSIVE_CODE = WAVE + r"""
float3 glow = 0.0.xxx;
if (HasSelfIllum > 0.5)
{
    if (SelfIllumAdd > 0.5)
    {
        float3 g = lerp(SelfOff0, SelfOn0, CE_WAVE(SelfAnim0.x, CE_PHASE(SelfAnim0, Time)));
        glow = pow(saturate(SelfIllum.rgb), 2.2) * max(g, 0.0);
    }
    else
    {
        float3 p = lerp(SelfOff0, SelfOn0, CE_WAVE(SelfAnim0.x, CE_PHASE(SelfAnim0, Time)));
        float3 s = lerp(SelfOff1, SelfOn1, CE_WAVE(SelfAnim1.x, CE_PHASE(SelfAnim1, Time)));
        float pl = CE_WAVE(SelfAnim2.x, CE_PHASE(SelfAnim2, Time));
        float pr = 1.0 - 2.0 * abs(pl - SelfIllum.a);
        pr *= pr;
        float q = pr * pr >= 0.5 ? (2.0 * pr * pr - 1.0) * (2.0 * pr * pr - 1.0) : 0.0;
        float3 c = SelfIllum.r * p + SelfIllum.g * s + SelfIllum.b * (q * SelfOn2 + SelfOff2);
        glow = pow(max(c, 0.0), 2.2);
    }
}
else if (ModelShader > 0.5 && HasModelSelfIllum > 0.5)
{
    float4 MP = HasMulti > 0.5 ? Multi : float4(0.0, 0.0, 1.0, 0.0);
    float3 c = MP.g * lerp(SelfOff1, SelfOn1, CE_WAVE(SelfAnim1.x, CE_PHASE(SelfAnim1, Time)))
             * (HasSICC > 0.5 ? SICC.rgb : 1.0.xxx);
    glow = pow(max(c, 0.0), 2.2);
}
if (Gen4Material > 0.5 && HasGen4Emissive > 0.5 && Gen4EmissiveIntensity > 0.0)
    glow += pow(saturate(Gen4Emissive.rgb), 2.2) * Gen4EmissiveIntensity;
if (H2Specialized > 0.5 && H2ScopeScreen > 0.5)
    glow += pow(saturate(Base.rgb * H2PixelColor0.rgb), 2.2);
return glow * max(LumenEmissiveGain, 0.0);
""" + WAVE_END

LUMEN_PBR_CODE = r"""
if (LumenLit < 0.5)
{
    Rough = SurfRough;
    Spec = SurfSpec;
    Metal = SurfMetal;
    AO = 0.0;
    return UnrealLit > 0.5 ? SurfN : float3(0.0, 0.0, 1.0);
}
AO = HasBake > 0.5 ? lerp(1.0, pow(saturate(BakeRange.z), max(BakeAO * 0.5, 0.2)), 0.72) : 1.0;
if (Surface.x > 0.0)
{
    Rough = SurfRough;
    Spec = max(SurfSpec, 0.42);
    Metal = SurfMetal;
    return SurfN;
}
if (Gen4Material > 0.5)
{
    Rough = clamp(Gen4Roughness * max(Gen4Control.g, 0.25), 0.04, 1.0);
    Spec = 0.5;
    Metal = saturate(Gen4Metallic * Gen4Control.b);
    return BumpN;
}
float specW = saturate(SpecMask * max(SpecBrightness, H3Lighting > 0.5 ? H3SpecCoef : 0.0));
if (H3PbrMaps > 0.5)
{
    Rough = clamp(H3MaterialTex.g, 0.05, 1.0);
    Spec = lerp(0.32, 0.56, saturate(H3MaterialTex.r * SpecMask));
    Metal = 0.0;
    return BumpN;
}
float glossRough = clamp(1.0 - 0.13 * log2(max(H3NormalPower, 2.0)), 0.28, 0.85);
Rough = lerp(0.88, glossRough, specW);
Spec = lerp(0.32, 0.52, specW);
Metal = 0.0;
return BumpN;
"""


def sun_split(g, screen, lightmap, has_lightmap, bake, has_bake, bake_range, sun_mask, dynamic=True,
              sunlit=None, bump_n=None, sunshare=None, has_sunshare=None, ambient=None, debug_extra=None,
              lumen_lit=None, lumen_base=None, lumen_emissive=None, lumen_pbr=None):
    """Connects `screen` (the colour to_screen made) to emissive and base
    colour, split for object shadows (SUN_WEIGHT_CODE), with the base colour
    topped up for the other lights (DYNAMIC_ALBEDO_CODE) when `dynamic`.
    `bake_range` is BAKE_RANGE_CODE's node, `sun_mask` SUN_MASK_CODE's. With
    `sunlit` (SUNLIT_CODE's node, to_screen) and `bump_n`, UnrealLit switches
    the terrain to Unreal's direct light (UNREAL_BASE_CODE)."""
    n = g.node(unreal.MaterialExpressionVertexNormalWS)
    sun = [("SunDir", g.vector("SunDir", (0.0, 0.0, 1.0, 0.0)), ""),
           ("SunColor", g.vector("SunColor", (1.0, 1.0, 1.0, 1.0)), ""),
           ("SunIlluminance", g.scalar("SunIlluminance", 8.0), ""),
           ("ShadowStrength", g.scalar("ShadowStrength", 0.0), "")]
    mask = [("SunMaskS", sun_mask, "")]
    if sunshare is None:
        sunshare = g.node(unreal.MaterialExpressionConstant4Vector, x=-300, constant=unreal.LinearColor(0.0, 0.0, 0.0, 0.0))
    if has_sunshare is None:
        has_sunshare = g.node(unreal.MaterialExpressionConstant, x=-300, r=0.0)
    baked = [("Lightmap", lightmap, "RGB"), ("HasLightmap", has_lightmap, ""),
             ("LightmapSun", g.vector("LightmapSun", (0.0, 0.0, 0.0, 0.0)), ""),
             ("Bake", bake, "RGBA"), ("HasBake", has_bake, ""), ("BakeRange", bake_range, ""),
             ("SunVisBake", g.scalar("SunVisBake", 0.0), ""),
             ("SunShare", sunshare, "RGBA"), ("HasSunShare", has_sunshare, "")]
    w = g.custom(SUN_WEIGHT_CODE, [("Screen", screen, ""), ("N", n, "")] + sun + baked,
                 output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="CE sun share")
    base = g.custom(SUN_BASE_CODE, [("Screen", screen, ""), ("N", n, ""), ("W", w, "")] + sun,
                    description="CE sun base colour")
    if dynamic:
        dyn = g.custom(DYNAMIC_ALBEDO_CODE, [
            ("Screen", screen, ""), ("W", w, ""), ("N", n, ""), ("Base", base, ""),
            ("DynamicAlbedo", g.scalar("DynamicAlbedo", 0.0), ""),
        ] + sun + baked + mask, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="CE dynamic albedo")
        topped = g.custom("return saturate(Base.rgb + Dyn.rgb);", [("Base", base, ""), ("Dyn", dyn, "")],
                          description="CE base colour")
    else:
        dyn = g.node(unreal.MaterialExpressionConstant4Vector, x=-300, constant=unreal.LinearColor(0.0, 0.0, 0.0, 0.0))
        topped = base
    emissive = g.custom(SUN_EMISSIVE_CODE, [("Screen", screen, ""), ("W", w, ""), ("Dyn", dyn, "")] + sun[1:3] + mask,
                        description="CE baked share")
    if sunlit is not None:
        unreal_lit = g.scalar("UnrealLit", 0.0)
        albedo_gain = g.scalar("AlbedoGain", 0.5)
        u_base = g.custom(UNREAL_BASE_CODE, [("Sunlit", sunlit, ""), ("AlbedoGain", albedo_gain, ""), ("N", n, ""),
                                             ("HasSunShare", has_sunshare, ""), ("ObjectPage", g.scalar("ObjectPage", 0.0), "")]
                          + sun[:3], description="Unreal-lit base colour")
        if ambient is None:
            ambient = screen
        u_amb = g.custom(UNREAL_AMBIENT_CODE, [("Screen", screen, ""), ("AmbientGain", g.scalar("AmbientGain", 1.0), ""),
                         ("Sunlit", sunlit, ""), ("N", n, ""), ("AlbedoGain", albedo_gain, ""),
                         ("SunResponse", g.scalar("SunResponse", 2.0), ""), ("Ambient", ambient, ""),
                         ("ObjectPage", g.scalar("ObjectPage", 0.0), "")]
                         + baked + sun[:3] + mask, description="Unreal-lit ambient")
        pick = "return U > 0.5 ? A.rgb : B.rgb;"
        topped = g.custom(pick, [("U", unreal_lit, ""), ("A", u_base, ""), ("B", topped, "")], description="base, by mode")
        emissive = g.custom(pick, [("U", unreal_lit, ""), ("A", u_amb, ""), ("B", emissive, "")],
                            description="emissive, by mode")
        if lumen_pbr is None:
            normal = g.custom("return U > 0.5 ? N.rgb : float3(0, 0, 1);", [("U", unreal_lit, ""), ("N", bump_n, "")],
                              description="CE bump normal, Unreal-lit only")
            mel.connect_material_property(normal, "", unreal.MaterialProperty.MP_NORMAL)
    # CE's planar fog over the whole surface (PLANAR_FOG_CODE): the colour CE
    # draws fades to the fog's (as screen colour, like every CE colour), and
    # the share Unreal's lights draw fades with it.
    pf = planar_fog_node(g)
    fog_screen = g.to_screen(g.custom("float3 frame = PlanarFogColor.rgb;\n" + SRGB_TO_LINEAR, [
        ("PlanarFogColor", g.vector("PlanarFogColor", (0.0, 0.0, 0.0, 1.0)), ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""), ("Exposure", g.scalar("Exposure", 1.0), ""),
    ], description="CE planar fog colour"))
    emissive = g.custom("return E.rgb * (1.0 - P) + C.rgb * P;", [("E", emissive, ""), ("P", pf, ""), ("C", fog_screen, "")],
                        description="CE planar fog over the emissive")
    topped = g.custom("return B.rgb * (1.0 - P);", [("B", topped, ""), ("P", pf, "")],
                      description="CE planar fog over the lit share")
    if lumen_lit is not None and lumen_base is not None and lumen_emissive is not None:
        topped = g.custom("return L > 0.5 ? A.rgb : B.rgb;",
                          [("L", lumen_lit, ""), ("A", lumen_base, ""), ("B", topped, "")],
                          description="Lumen-lit PBR base colour")
        emissive = g.custom("return L > 0.5 ? A.rgb : B.rgb;",
                            [("L", lumen_lit, ""), ("A", lumen_emissive, ""), ("B", emissive, "")],
                            description="Lumen-lit self-illumination")
    debug_view = g.scalar("DebugView", 0.0)
    debug = g.to_screen(g.custom(DEBUG_CODE, [
        ("DebugView", debug_view, ""), ("Lightmap", lightmap, "RGB"), ("Bake", bake, "RGBA"),
        ("BakeRange", bake_range, ""), ("BakeAO", g.scalar("BakeAO", 1.0), ""),
        ("W", w, ""), ("Dyn", dyn, ""), ("Base", topped, ""), ("SunShare", sunshare, "RGBA"),
    ] + mask + (debug_extra or [("Full", g.node(unreal.MaterialExpressionConstant4Vector, x=-300, constant=unreal.LinearColor(0.0, 0.0, 0.0, 0.0)), ""),
                                ("Amb", g.node(unreal.MaterialExpressionConstant4Vector, x=-300, constant=unreal.LinearColor(0.0, 0.0, 0.0, 0.0)), "")]),
    description="CE debug view"))
    # 10: Unreal's light alone (the base colour, no emissive); 11: CE's
    # alone (the emissive, no base colour).
    emissive = g.custom("""
int m = (int)round(DebugView);
return m == 0 || m == 11 ? E.rgb : (m == 10 ? 0.0.xxx : D.rgb);
""", [("DebugView", debug_view, ""), ("E", emissive, ""), ("D", debug, "")], description="CE debug emissive")
    topped = g.custom("""
int m = (int)round(DebugView);
return m == 0 || m == 10 ? B.rgb : 0.0.xxx;
""", [("DebugView", debug_view, ""), ("B", topped, "")], description="CE debug base")
    mel.connect_material_property(emissive, "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(topped, "", unreal.MaterialProperty.MP_BASE_COLOR)
    if lumen_pbr is not None:
        mel.connect_material_property(lumen_pbr, "", unreal.MaterialProperty.MP_NORMAL)
        mel.connect_material_property(lumen_pbr, "Rough", unreal.MaterialProperty.MP_ROUGHNESS)
        mel.connect_material_property(lumen_pbr, "Spec", unreal.MaterialProperty.MP_SPECULAR)
        mel.connect_material_property(lumen_pbr, "Metal", unreal.MaterialProperty.MP_METALLIC)
        mel.connect_material_property(lumen_pbr, "AO", unreal.MaterialProperty.MP_AMBIENT_OCCLUSION)
    else:
        for prop, value in ((unreal.MaterialProperty.MP_SPECULAR, 0.0), (unreal.MaterialProperty.MP_METALLIC, 0.0),
                            (unreal.MaterialProperty.MP_ROUGHNESS, 1.0), (unreal.MaterialProperty.MP_AMBIENT_OCCLUSION, 0.0)):
            c = g.node(unreal.MaterialExpressionConstant, x=-300, r=value)
            mel.connect_material_property(c, "", prop)


def build_sun_light(defaults):
    """M_CE_SunLight: the level sun's light function, CE's sun from the sun
    mask (SUN_MASK_CODE)."""
    m = fresh(ROOT, "M_CE_SunLight", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("material_domain", unreal.MaterialDomain.MD_LIGHT_FUNCTION)
    g = Graph(m)
    s = sun_mask_node(g, defaults["T_CE_White"])
    mel.connect_material_property(s, "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


def build_linear_copy(defaults):
    """M_CE_LinearCopy: MJOLNIRLevelLoader draws a PNG it imported at runtime
    (ImportFileAsTexture2D, always sRGB) into a linear render target through
    this, re-encoding what the sampler decoded, so the target holds the
    file's own bytes. Drawn as it was, a bake page's 128 arrived as 55 and
    every runtime bake and sun mask read too dark (2026-10-06)."""
    m = fresh(ROOT, "M_CE_LinearCopy", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("material_domain", unreal.MaterialDomain.MD_UI)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_OPAQUE)
    g = Graph(m)
    # The default must be sRGB too, as the runtime imports are (a Color
    # sampler over T_CE_White does not compile).
    srgb_default = unreal.load_asset("/Engine/EngineResources/DefaultTexture.DefaultTexture")
    t = g.node(unreal.MaterialExpressionTextureSampleParameter2D, x=-1100, parameter_name="Src",
               texture=srgb_default, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_COLOR)
    link(g.node(unreal.MaterialExpressionTextureCoordinate, x=-1400), "", t, "UVs")
    c = g.custom(r"""
float3 c = saturate(C.rgb);
float3 lo = c * 12.92;
float3 hi = 1.055 * pow(c, 1.0 / 2.4) - 0.055;
return lerp(hi, lo, step(c, 0.0031308));
""", [("C", t, "RGBA")], description="sRGB encode")
    mel.connect_material_property(c, "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# CE's planar fog (docs/ce_map_conversion.md, "Planar fog"; tools/level/ce_fog.py):
# below a plane (Damnation's shaft, Gephyrophobia's chasm, the water of Battle
# Creek, Chill Out and Death Island) a colour thickens with the point's depth
# under the plane (x, against the fog's opaque depth) and its distance from
# the eye (y, against the opaque distance), as MCC's environment_fog shaders
# do it: A = (1 - min((1-x)^2 + (1-y)^2, 1))^2 with the eye above the fog,
# B = (1 - (1-y)^2)^2 with it inside, mixed by the eye's own depth, times the
# maximum density. PlanarFogPlane is (normal, offset) in Unreal cm, the fog
# below it; PlanarFogParams (maximum density, opaque distance cm, opaque
# depth cm, on). Returns Pf, the fog's share of the pixel.
PLANAR_FOG_CODE = r"""
if (PlanarFogParams.w < 0.5) return 0.0;
float3 n = PlanarFogPlane.xyz;
float depth = max(PlanarFogPlane.w - dot(n, WorldPos), 0.0);
float eyeDepth = max(PlanarFogPlane.w - dot(n, CameraPos), 0.0);
float x = saturate(depth / max(PlanarFogParams.z, 1.0));
float y = saturate(distance(WorldPos, CameraPos) / max(PlanarFogParams.y, 1.0));
float ex = 1.0 - x, ey = 1.0 - y;
float a = 1.0 - min(ex * ex + ey * ey, 1.0);
a *= a;
float b = 1.0 - ey * ey;
b *= b;
float eye = saturate(eyeDepth / max(PlanarFogParams.z, 1.0));
return saturate((eye * (b - a) + a) * PlanarFogParams.x);
"""


def planar_fog_node(g):
    """PLANAR_FOG_CODE's node, Pf."""
    return g.custom(PLANAR_FOG_CODE, [
        ("PlanarFogPlane", g.vector4("PlanarFogPlane", (0, 0, 1, 0)), ""),
        ("PlanarFogParams", g.vector4("PlanarFogParams", (0, 1, 1, 0)), ""),
        ("WorldPos", g.node(unreal.MaterialExpressionWorldPosition), ""),
        ("CameraPos", g.node(unreal.MaterialExpressionCameraPositionWS), ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="CE planar fog")


def atmosphere_inputs(g):
    """H3_ATMOSPHERE's inputs: the surface's and the eye's positions and
    the seven constants (all zero: no atmosphere)."""
    return ([("AtmW", g.node(unreal.MaterialExpressionWorldPosition), ""),
             ("AtmC", g.node(unreal.MaterialExpressionCameraPositionWS), "")]
            + [(f"H3Atm{i}", g.vector4(f"H3Atm{i}", (0, 0, 0, 0)), "") for i in range(7)])


DISTANCE_FOG_CODE = r"""
if (Density <= 0.0) return 0.0;
float t = saturate((Depth - NearCm) / max(FarCm - NearCm, 1.0));
if (Curve > 0.5)
    t = 0.5 - 0.5 * cos(3.14159265 * t);
return Density * t;
"""


def fog_inputs(g):
    # Halo 2's gradient is a half cosine. Older specs keep the linear ramp.
    depth = g.node(unreal.MaterialExpressionPixelDepth)
    amount = g.custom(DISTANCE_FOG_CODE, [
        ("Depth", depth, ""), ("NearCm", g.scalar("FogStart", 0.0), ""),
        ("FarCm", g.scalar("FogOpaque", 1.0), ""), ("Density", g.scalar("FogDensity", 0.0), ""),
        ("Curve", g.scalar("FogCurve", 0.0), ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="Atmospheric fog")
    return [("Depth", depth, ""), ("FogColor", g.vector("FogColor", (0, 0, 0, 1)), ""),
            ("FogAmount", amount, "")]


# Game detail (trial builds, an experiment, 2026-10-11): a surface's detail
# maps can be the game's own Megascans surfaces (Campaign Evolved's B30 beach:
# its sand and grass) instead of CE's. The loader sets GamePrimary and
# GameSecondary (albedo), GamePrimaryN and GameSecondaryN (normal maps) and
# GameDetail 1 on the slots it picks. The albedo is sampled on world xy
# (GameTile cm a tile; a second, rotated and larger sample blended in over a
# smooth noise so the tiles don't repeat), taken to CE's gamma space and
# divided by its own mean (its last mip): a detail map averaging 0.5, which
# CE's blend doubles onto the base map, so the base map keeps the level's
# colours and the game's surface gives the grain. GameDetailStrength scales
# it about 0.5. CE's alpha (the detail's specular mask, and what picks
# primary or secondary) is kept from CE's own map.
#
# GamePrimaryKeep and GameSecondaryKeep (0..1) are how much of that CE
# colour stays, each detail map's own (B30's grass is a desaturated albedo
# for tinting, and lost Death Island's green at 0.2; its sand did best at
# that): at 0 the surface
# is the game's own albedo (times GameAlbedoGain), the detail map worked
# back from it (the colour over twice the base map, as CE's blend doubles
# it onto the base). Death Island's base map is a texel or two a metre over
# the whole island, and its painted blotches came through as smears on the
# new sand (2026-10-11). Sand within GameWet.y cm above GameWet.x (the sea,
# cm; 0 off) is wet: darker by GameWet.z, fading out over the band.
# GamePrimaryW / GamePrimaryWN (HasGamePrimaryW), the primary detail's
# rippled surface, takes over in a band from the sea up to GameRipple.x cm
# above it, its edge wandering GameRipple.y cm (B30's LL_RippledSand along
# its waterline).
# GamePrimaryB / GameSecondaryB, when set (HasGamePrimaryB), is a second
# surface blended in over patches tens of metres across (a plain sand
# looked flat over a whole beach).
GAME_NOISE = r"""
#define GD_HASH(p) frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453)
#define GD_NOISE(p) lerp(lerp(GD_HASH(floor(p)), GD_HASH(floor(p) + float2(1, 0)), smoothstep(0, 1, frac(p).x)), \
    lerp(GD_HASH(floor(p) + float2(0, 1)), GD_HASH(floor(p) + float2(1, 1)), smoothstep(0, 1, frac(p).x)), smoothstep(0, 1, frac(p).y))
float2 uv = World.xy / max(Tile, 1.0);
float2 uv2 = float2(uv.x * 0.8 - uv.y * 0.6, uv.x * 0.6 + uv.y * 0.8) * 0.37 + 0.31;
float w = smoothstep(0.25, 0.75, GD_NOISE(uv * 0.21));
// The rippled band above the sea (GameRipple: top cm above GameWet.x, the
// sea, and how far the edge wanders, cm), for the primary detail only.
float rh = World.z - Wet.x;
float rtop = Ripple.x + (GD_NOISE(uv * 0.6 + 7.1) - 0.5) * 2.0 * Ripple.y;
float rw = (Wet.x != 0.0 && HasW > 0.5) ? 1.0 - smoothstep(rtop - Ripple.y, rtop + Ripple.y, rh) : 0.0;
"""
GAME_DETAIL_CODE = r"""
if (GameDetail < 0.5 || Has < 0.5) return Ce;
""" + GAME_NOISE + r"""
float3 a = lerp(Texture2DSample(Tex, TexSampler, uv).rgb, Texture2DSample(Tex, TexSampler, uv2).rgb, w);
float3 mean = Texture2DSampleLevel(Tex, TexSampler, float2(0.5, 0.5), 13.0).rgb;
if (Primary > 0.5 && rw > 0.0)
{
    float2 ru = uv * 1.3 + 0.17;
    a = lerp(a, Texture2DSample(TexW, TexWSampler, ru).rgb, rw);
    mean = lerp(mean, Texture2DSampleLevel(TexW, TexWSampler, float2(0.5, 0.5), 13.0).rgb, rw);
}
if (HasB > 0.5)
{
    // A second surface over patches tens of metres across.
    float wb = smoothstep(0.35, 0.65, GD_NOISE(uv * 0.07 + 3.7));
    a = lerp(a, Texture2DSample(TexB, TexBSampler, uv * 0.83 + 0.5).rgb, wb);
    mean = lerp(mean, Texture2DSampleLevel(TexB, TexBSampler, float2(0.5, 0.5), 13.0).rgb, wb);
}
float3 ag = pow(max(a, 1e-4), 1.0 / 2.2);
float3 d = 0.5 * ag / max(pow(max(mean, 1e-4), 1.0 / 2.2), 1e-3);
d = lerp(0.5.xxx, d, Strength);
float3 own = ag * AlbedoGain * 0.5 / max(Base.rgb, 0.02);
d = lerp(own, d, saturate(BaseKeep));
if (Wet.x != 0.0)
    d *= lerp(1.0 - Wet.z, 1.0, smoothstep(Wet.x, Wet.x + max(Wet.y, 1.0), World.z));
return float4(max(d, 0.0), Ce.a);
#undef GD_NOISE
#undef GD_HASH
"""
# The game surfaces' normal maps (two channels, BC5) on the same world
# mapping, picked like the detail maps (base alpha for a blended shader,
# else the secondary's alpha), in world space (the tile's u along x, v
# along y); the graph takes it to tangent space (GAME_BUMP_CODE).
GAME_NORMAL_CODE = r"""
if (GameDetail < 0.5) return float3(0, 0, 1);
""" + GAME_NOISE + r"""
float2 p = lerp(Texture2DSample(PN, PNSampler, uv).rg, Texture2DSample(PN, PNSampler, uv2).rg, w) * 2.0 - 1.0;
if (rw > 0.0)
    p = lerp(p, Texture2DSample(PWN, PWNSampler, uv * 1.3 + 0.17).rg * 2.0 - 1.0, rw);
float2 s = lerp(Texture2DSample(SN, SNSampler, uv).rg, Texture2DSample(SN, SNSampler, uv2).rg, w) * 2.0 - 1.0;
float pick = Type > 0.5 ? Base.a : Qa;
float2 xy = lerp(HasS > 0.5 ? s : 0.0.xx, HasP > 0.5 ? p : 0.0.xx, pick) * Strength;
return normalize(float3(xy.x, -xy.y, 1.0));
#undef GD_NOISE
#undef GD_HASH
"""
# CE's bump normal (tangent space), tilted by the game surface's.
GAME_BUMP_CODE = r"""
if (GameDetail < 0.5) return CeN;
return normalize(CeN + float3(GameN.xy, 0.0));
"""


FOOT_CODE = r"""
// x: the print's depth here (the footprint map's tread height, as drawn);
// y, z: its slope, for the normal. Faded out towards the square's edge.
if (Strength <= 0.0) return float4(0.0, 0.0, 0.0, 0.0);
float2 uv = (W.xy - R.xy) / R.zw + 0.5;
float edge = saturate(min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)) * 20.0);
if (edge <= 0.0) return float4(0.0, 0.0, 0.0, 0.0);
float d = Texture2DSampleLevel(Foot, FootSampler, uv, 0).r;
float l = Texture2DSampleLevel(Foot, FootSampler, uv - float2(Texel, 0.0), 0).r;
float r = Texture2DSampleLevel(Foot, FootSampler, uv + float2(Texel, 0.0), 0).r;
float b = Texture2DSampleLevel(Foot, FootSampler, uv - float2(0.0, Texel), 0).r;
float t = Texture2DSampleLevel(Foot, FootSampler, uv + float2(0.0, Texel), 0).r;
float k = Strength * edge;
return float4(d * k, (l - r) * k, (b - t) * k, 0.0);
"""

LAND_CUT_CODE = r"""
float m = AlphaTest > 0.5 ? Pick : 1.0;
if (LandCut < 0.5) return m;
float2 uv = (W.xy - R.xy) / R.zw;
if (any(uv < 0.0) || any(uv > 1.0)) return m;
// A texel a landscape vertex: vertex i of N sits at texel centre (i + 0.5) / N.
// Grown by Grow texels (the mask's most over a 3 x 3 spread): the mesh runs
// under the landscape's edge a metre or two, so a low view past that edge
// meets mesh, not the void under the landscape. At 1 quad the landscape's
// lift (8 cm) left a see-through seam at a base's door (Blood Gulch,
// 2026-10-12).
float2 c = (uv * (N - 1.0) + 0.5) / N;
float g = Grow / N;
float h = 0.0;
[unroll] for (int i = -1; i <= 1; i++)
    [unroll] for (int j = -1; j <= 1; j++)
        h = max(h, Texture2DSampleLevel(Mask, MaskSampler, c + float2(i, j) * g, 0).r);
// Short of half (Edge), so the mesh overlaps the landscape's edge (the
// landscape sits a few cm over it) rather than leaving pinholes where their
// interpolations, and the landscape's LODs, differ.
return m * saturate((h - Edge) * 100.0);
"""


# A structure's surface under Unreal's light (Surface.x on: a slot
# tools/level/upgrade_ce_map.py marks, the bases and their metal): CE drew
# its panels flat and matte, the seams and plates only in the texture. The
# normal comes from the base map's own relief (its luminance as a height,
# central differences a texel apart, Surface.y strength) and the micro
# detail's, over CE's bump map; seams (dark in the base) are rougher than
# plate; the Forerunner kit's scratch mask (Wear, world space, Surface.w)
# wears the plate brighter and smoother.
# Metal (SurfaceMetal: metallic, iridescence, scratch tile cm, plate
# roughness): bare metal as the game's Forerunner kit has it
# (/Game/Env/HS/FR/Gen +MLIP_FR_Gen_Metal: roughness 0.38, its greeble map
# T_FR_Gen_Metal_01_ORHG's fine scratches in the roughness and a touch of
# relief, wear 0.5-0.6, iridescence at 0.4), over CE's panel pattern, which
# keeps the map's look: the kit's own flat tints on CE's flat geometry would
# draw blank walls. With SurfaceMetal.z 0 the old scratch mask (Wear's .r).
# Roughness (Surface.z the plate's) and specular are the material's again
# (0 and 1 otherwise, CE's matte). Texture2DSample only (the hit shaders).
SURFACE_CODE = r"""
Rough = 1.0;
Spec = 0.0;
Wear = 0.0;
Metal = 0.0;
if (Surface.x <= 0.0) return BumpN;
float2 t = Texel.xy;
float3 lw = float3(0.299, 0.587, 0.114);
float c  = dot(Texture2DSample(BaseT, BaseTSampler, UV).rgb, lw);
float hx = dot(Texture2DSample(BaseT, BaseTSampler, UV + float2(t.x, 0)).rgb, lw)
         - dot(Texture2DSample(BaseT, BaseTSampler, UV - float2(t.x, 0)).rgb, lw);
float hy = dot(Texture2DSample(BaseT, BaseTSampler, UV + float2(0, t.y)).rgb, lw)
         - dot(Texture2DSample(BaseT, BaseTSampler, UV - float2(0, t.y)).rgb, lw);
float2 mt = Texel.zw;
float mx = dot(Texture2DSample(MicroT, MicroTSampler, MUV + float2(mt.x, 0)).rgb, lw)
         - dot(Texture2DSample(MicroT, MicroTSampler, MUV - float2(mt.x, 0)).rgb, lw);
float my = dot(Texture2DSample(MicroT, MicroTSampler, MUV + float2(0, mt.y)).rgb, lw)
         - dot(Texture2DSample(MicroT, MicroTSampler, MUV - float2(0, mt.y)).rgb, lw);
float2 slope = -float2(hx, hy) * Surface.y - float2(mx, my) * Surface.y * 0.35 * HasMicro;
float3 n = normalize(float3(BumpN.xy + slope, BumpN.z));
// Wear: the kit's scratches over the plate, from the side the wall faces.
float3 nw = normalize(Nw);
float3 bw = pow(abs(nw), 4.0); bw /= max(bw.x + bw.y + bw.z, 1e-4);
float kit = SurfaceMetal.z;
float T = kit > 0.0 ? kit : 140.0;
float4 sx = Texture2DSample(WearT, WearTSampler, W.yz / T);
float4 sy = Texture2DSample(WearT, WearTSampler, W.xz / T);
float4 sz = Texture2DSample(WearT, WearTSampler, W.xy / T);
float4 sm = sx * bw.x + sy * bw.y + sz * bw.z;
float seam = 1.0 - smoothstep(0.08, 0.3, c);
float grain = 0.0;
if (kit > 0.0)
{
    // The kit's greeble map: roughness in .g (mean ~0.28; scratches bright),
    // height in .b. Scratches a little brighter and rougher, the relief a
    // touch (its "Greeble - Normal Strength" 0.1).
    grain = sm.g - 0.28;
    Wear = saturate(grain * 2.5) * Surface.w;
    float2 gt = float2(1.0 / 2048.0, 1.0 / 2048.0);
    float3 ax = abs(nw);
    float2 guv = ax.z > max(ax.x, ax.y) ? W.xy / T : (ax.x > ax.y ? W.yz / T : W.xz / T);
    float gx = Texture2DSample(WearT, WearTSampler, guv + float2(gt.x, 0)).b
             - Texture2DSample(WearT, WearTSampler, guv - float2(gt.x, 0)).b;
    float gy = Texture2DSample(WearT, WearTSampler, guv + float2(0, gt.y)).b
             - Texture2DSample(WearT, WearTSampler, guv - float2(0, gt.y)).b;
    n = normalize(n + float3(-gx, -gy, 0.0) * 0.6);
}
else
{
    Wear = saturate(sm.r * 1.6 - 0.25) * Surface.w;
}
// Paint stays matte: on a saturated base the sheen reflected the grey sky
// over it and Yoyorast's red trim drew rust (2026-10-12). Bare metal (grey
// in CE's map) takes the sheen.
float3 bc = Texture2DSample(BaseT, BaseTSampler, UV).rgb;
float mxc = max(bc.r, max(bc.g, bc.b));
float paint = smoothstep(0.15, 0.4, (mxc - min(bc.r, min(bc.g, bc.b))) / max(mxc, 1e-3));
if (kit > 0.0)
{
    float plate = SurfaceMetal.w + grain * 0.35 + Wear * 0.15;
    Rough = saturate(lerp(lerp(plate, 0.8, seam), 0.95, paint));
    Spec = 0.5 * Surface.x * (1.0 - paint);
    Metal = SurfaceMetal.x * Surface.x * (1.0 - paint) * (1.0 - seam * 0.7);
}
else
{
    Rough = saturate(lerp(lerp(Surface.z, 0.85, seam) - Wear * 0.25, 0.95, paint));
    Spec = 0.35 * Surface.x * (1.0 - paint);
    Metal = SurfaceMetal.x * Surface.x * (1.0 - paint) * (1.0 - seam * 0.7);
}
return n;
"""

# Wear into the base colour (Surface as SURFACE_CODE): the scratched plate
# brighter. (Weathering streaks, 45 cm columns darkened floor to ceiling at
# random, drew as black shadows down Sidewinder's walls, 2026-10-13: gone.)
SURFACE_BASE_CODE = r"""
if (Surface.x <= 0.0) return B;
float4 o = B;
float kit = SurfaceMetal.z;
o.rgb = lerp(o.rgb, saturate(o.rgb * 1.35 + 0.06), Wear * (kit > 0.0 ? 0.25 : 0.6));
// The kit's iridescence (thin film, "Thickness" 0.05): a faint shift of
// hue with the angle the plate is seen at, on bare metal only.
if (kit > 0.0 && SurfaceMetal.y > 0.0)
{
    float3 bc = o.rgb;
    float mxc = max(bc.r, max(bc.g, bc.b));
    float paint = smoothstep(0.15, 0.4, (mxc - min(bc.r, min(bc.g, bc.b))) / max(mxc, 1e-3));
    float3 v = normalize(Cam - W);
    float ndv = saturate(abs(dot(normalize(Nw), v)));
    float ph = (1.0 - ndv) * 1.6;
    float3 film = 0.5 + 0.5 * cos(6.2832 * (ph + float3(0.0, 0.33, 0.67)));
    float lum = dot(bc, float3(0.299, 0.587, 0.114));
    o.rgb = lerp(bc, film * lum * 1.15, SurfaceMetal.y * 0.35 * (1.0 - paint));
}
return o;
"""


def build_environment(name, masked, defaults, two_sided=False, land=False, offset=None, terrain=False):
    """`offset(g, m)`, when given, wires a World Position Offset into the
    graph before it compiles (build_flag_cloth.py).

    `terrain`: Halo 3's terrain master (TERRAIN_CODE). Its Base is the
    blend map; Layer0-3 and Detail0-3 are the four materials' base and
    detail maps, each at its own scale of the blend map's coordinates.

    `land`: the landscape master (tools/level/build_landscape.py). A
    landscape has no CE texture coordinates, so its base and lightmap UVs
    both come from world XY over the landscape's rectangle (LandRect: x, y,
    width, height in cm), and its Base, Lightmap, Bake and SunShare are the
    bakes build_landscape.py writes over that rectangle."""
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    # Lit, for object shadows (SUN_WEIGHT_CODE); with ShadowStrength 0 the
    # output is the unlit one.
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    m.set_editor_property("two_sided", two_sided)
    if masked:
        m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
        # CE's alpha reference is 0x7F with a GREATER test: 128/255 and up
        # pass, which is exactly UE's discard below 0.5 for 8-bit alpha.
        m.set_editor_property("opacity_mask_clip_value", 0.5)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    white, grey, flat = defaults["T_CE_White"], defaults["T_CE_Grey"], defaults["T_CE_Flat"]
    if land:
        land_uv = g.custom("return (W.xy - R.xy) / R.zw;", [
            ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
            ("R", g.vector4("LandRect", (0.0, 0.0, 50400.0, 50400.0)), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="landscape uv")

    def uv(index):
        """A CE texture coordinate: the mesh's, or the landscape's world UV."""
        return land_uv if land else g.uv(index)

    # The base UV, transformed as CE does every pass of the surface: an
    # environment's texture scrolling (BaseUAnim/BaseVAnim, no phase), a
    # model's map scale and u, v and rotation animation (STAGE_UV_CODE). The
    # detail, micro, bump and self-illumination maps scale the transformed UV.
    time0 = g.node(unreal.MaterialExpressionTime)
    zero = g.node(unreal.MaterialExpressionConstant, x=-1900, r=0.0)
    uv0 = g.custom(STAGE_UV_CODE, [
        ("UV", uv(0), ""), ("Time", time0, ""), ("Depth", zero, ""),
        ("Xform", g.vector4("BaseXform", (1, 1, 0, 0)), ""),
        ("UAnim", g.vector4("BaseUAnim", (1, 0, 0, 0)), ""),
        ("VAnim", g.vector4("BaseVAnim", (1, 0, 0, 0)), ""),
        ("RAnim", g.vector4("BaseRAnim", (1, 0, 0, 0)), ""),
        ("Misc", g.vector4("BaseMisc", (0, 0, 0, 0)), ""), ("First", zero, ""), ("ChicagoFlags", zero, ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="CE base uv")

    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    eye = g.node(unreal.MaterialExpressionTransform, x=-1100,
                 transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                 transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_TANGENT)
    link(cam, "", eye, "")
    if not terrain and not land:
        # Exact DXBC Halo 3 opaque parallax
        # (`shaders\shader_templates\_0_2_0_1_1_2_0_0_1_0_0_0_0` simple &
        # `_0_1_1_1_1_2_0_0_2_0_0_0_0` interpolated): samples `height_map.g`
        # (green channel) in height-map UV space (`par_uv0`), performs 1-step
        # or 2-step root-finding in height-map UV space, then divides the shift
        # by `ParallaxXform.xy` back into base `UV` space.
        par_xform = g.vector4("ParallaxXform", (1, 1, 0, 0))
        par_scale = g.scalar("ParallaxScale", 0.0)
        par_has = g.scalar("HasParallax", 0.0)
        par_mode = g.scalar("ParallaxMode", 0.0)
        par_uv0 = g.custom(STAGE_UV_CODE, [
            ("UV", uv0, ""), ("Time", time0, ""), ("Depth", zero, ""),
            ("Xform", par_xform, ""),
            ("UAnim", g.vector4("ParallaxUAnim", (1, 0, 0, 0)), ""),
            ("VAnim", g.vector4("ParallaxVAnim", (1, 0, 0, 0)), ""),
            ("RAnim", g.vector4("ParallaxRAnim", (1, 0, 0, 0)), ""),
            ("Misc", g.vector4("ParallaxMisc", (0, 0, 0, 0)), ""), ("First", zero, ""), ("ChicagoFlags", zero, ""),
        ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 opaque parallax uv0")
        par_h0 = g.texture("ParallaxMap", grey, par_uv0)
        par_h0.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        par_uv1 = g.custom("return UV + (P.g - 0.5) * S * E.xy;",
                           [("UV", par_uv0, ""), ("P", par_h0, "RGBA"), ("S", par_scale, ""), ("E", eye, "")],
                           output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 opaque parallax uv1")
        par_h1 = g.texture("ParallaxMap", grey, par_uv1)
        par_h1.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        uv0 = g.custom(
            "if (H < 0.5) return UV;\n"
            "float2 invX = float2(abs(X.x) > 1e-4 ? 1.0 / X.x : 1.0, abs(X.y) > 1e-4 ? 1.0 / X.y : 1.0);\n"
            "float h0 = (P0.g - 0.5) * S;\n"
            "float2 step1 = h0 * E.xy;\n"
            "if (M < 0.5) return UV + step1 * invX;\n"
            "float h1 = (P1.g - 0.5) * S;\n"
            "float ray1 = E.z * h0;\n"
            "float d0 = h0 - ray1;\n"
            "float d1 = h1 - ray1;\n"
            "float denom = h0 + ray1 - h1;\n"
            "float2 deltaInt = abs(denom) > 1e-5 ? (h0 / denom) * step1 : step1;\n"
            "float2 deltaS2 = step1 + d1 * E.xy;\n"
            "return UV + ((d0 * d1 < 0.0) ? deltaInt : deltaS2) * invX;\n",
            [("UV", uv0, ""), ("P0", par_h0, "RGBA"), ("P1", par_h1, "RGBA"),
             ("X", par_xform, ""), ("S", par_scale, ""), ("E", eye, ""), ("H", par_has, ""), ("M", par_mode, "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 opaque parallax")

    gen4_mat = g.scalar("Gen4Material", 0.0)
    uv0 = g.custom(
        "return G > 0.5 ? (UV + Time * Scr.xy) : UV;",
        [("UV", uv0, ""), ("Time", time0, ""), ("Scr", g.vector4("Gen4UVScroll", (0, 0, 0, 0)), ""),
         ("G", gen4_mat, "")],
        output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="Gen4 UV scroll",
    )

    h3_detail_scroll = g.vector4("H3DetailScroll", (0, 0, 0, 0))
    h3_bump_scroll = g.vector4("H3BumpScroll", (0, 0, 0, 0))
    h3_alpha_scroll = g.vector4("H3AlphaScroll", (0, 0, 0, 0))

    def scaled(scale, aspect=None, scroll_vec=None, scroll_zw=False):
        """The base UV times a map's scale, its v also times `aspect` (a
        detail map's v scale or rescale), plus optional Halo 3 per-layer scroll."""
        inputs = [("UV", uv0, ""), ("S", g.scalar(scale, 1.0), "")]
        inputs.append(("A", g.scalar(aspect, 1.0) if aspect else g.node(unreal.MaterialExpressionConstant, x=-1900, r=1.0), ""))
        if scroll_vec is not None:
            inputs += [("Time", time0, ""), ("Scr", scroll_vec, "")]
            swiz = "Scr.zw" if scroll_zw else "Scr.xy"
            return g.custom(f"return UV * float2(S, S * A) + Time * {swiz};", inputs,
                            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"CE {scale} uv")
        return g.custom("return UV * float2(S, S * A);", inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                        description=f"CE {scale} uv")

    base = g.texture("Base", white, uv0)
    base_pin = "RGBA"
    raw_base_tex = base
    if land:
        # Footprints (MJOLNIRLevelLoader Footprints): the players' steps drawn
        # into a render target (FootRT) over a square around the local player
        # (FootRect: centre x, y, size cm). The print darkens the ground and
        # bends its normal; off by default (FootStrength 0).
        foot = g.custom(FOOT_CODE, [
            ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
            ("R", g.vector4("FootRect", (0.0, 0.0, 4096.0, 4096.0)), ""),
            ("Foot", g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="FootRT",
                            texture=grey, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR), ""),
            ("Texel", g.scalar("FootTexel", 1.0 / 2048.0), ""),
            ("Strength", g.scalar("FootStrength", 0.0), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="footprints")
        base = g.custom("return float4(B.rgb * (1.0 - Dark * F.x), B.a);",
                        [("B", base, "RGBA"), ("F", foot, ""), ("Dark", g.scalar("FootDark", 0.45), "")],
                        output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="footprint shade")
        base_pin = ""
    raw_blend = base
    raw_blend_pin = base_pin
    terrain_on = None
    terrain_layer_fn = None
    if terrain:
        def layer(kind, i, default):
            t = g.texture(f"{kind}{i}", default, scaled(f"{kind}{i}Scale", f"{kind}{i}Aspect"))
            # One shared wrapping sampler for all layer maps: with their own the
            # master passes the sixteen a pixel shader may hold.
            t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
            return t
        terrain_layer_fn = layer
        terrain_on = g.vector4("TerrainOn", (1, 0, 0, 0))
        base = g.custom(TERRAIN_CODE, [("W", raw_blend, raw_blend_pin)]
                        + [(f"L{i}", layer("Layer", i, white), "RGB") for i in range(4)]
                        + [(f"D{i}", layer("Detail", i, grey), "RGB") for i in range(4)]
                        + [("On", terrain_on, ""),
                           ("HasBase", g.vector4("TerrainHasBase", (0, 0, 0, 0)), ""),
                           ("HasDetail", g.vector4("TerrainHasDetail", (0, 0, 0, 0)), ""),
                           ("Spec", g.vector4("TerrainSpec", (0, 0, 0, 0)), ""),
                           ("Tint", g.vector("TerrainTint", (1, 1, 1, 1)), "")],
                        output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="H3 terrain layers")
        base_pin = ""
    primary = g.texture("Primary", grey, scaled("PrimaryScale", "PrimaryAspect", h3_detail_scroll, False))
    secondary = g.texture("Secondary", grey, scaled("SecondaryScale", "SecondaryAspect", h3_detail_scroll, True))
    micro = g.texture("Micro", grey, scaled("MicroScale", "MicroAspect", h3_detail_scroll, True))
    bump = g.texture("Bump", flat, scaled("BumpScale", None, h3_bump_scroll, False))
    bump_pin = "RGBA"
    if terrain:
        bump = g.custom(TERRAIN_BUMP_CODE, [("W", raw_blend, raw_blend_pin), ("Fallback", bump, "RGBA"),
                                            ("On", terrain_on, ""),
                                            ("HasBump", g.vector4("TerrainHasBump", (0, 0, 0, 0)), "")]
                        + [(f"B{i}", terrain_layer_fn("Bump", i, flat), "RGBA") for i in range(4)],
                        output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="H3 terrain bump layers")
        bump_pin = ""
    elif not land:
        frost_uv_mask = g.custom(
            "return UV / max(Div.xy, 1.0);",
            [("UV", uv0, ""), ("Div", g.vector4("Gen4FrostMaskDiv", (1, 1, 1, 1)), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
            description="Gen4 frost mask uv",
        )
        frost_uv_tile = g.custom(
            "return UV * Tile.xy;",
            [("UV", uv0, ""), ("Tile", g.vector4("Gen4FrostTiling", (4, 4, 0, 0)), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
            description="Gen4 frost tile uv",
        )
        frost_mask = g.texture("Gen4FrostMask", white, frost_uv_mask)
        frost_mask.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        frost_albedo = g.texture("Gen4FrostAlbedo", white, frost_uv_tile)
        frost_albedo.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        frost_normal = g.texture("Gen4FrostNormal", flat, frost_uv_tile)
        frost_normal.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        frost_weight = g.custom(
            "return Over > 0.5 ? saturate(M.r * Strength) : 0.0;",
            [("Over", g.scalar("Gen4FrostOverlay", 0.0), ""), ("M", frost_mask, "RGBA"),
             ("Strength", g.scalar("Gen4FrostStrength", 0.65), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT1,
            description="Gen4 frost weight",
        )
        base = g.custom(
            "return lerp(B, float4(F.rgb, B.a), W);",
            [("B", base, base_pin), ("F", frost_albedo, "RGBA"), ("W", frost_weight, "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
            description="Gen4 frost albedo",
        )
        base_pin = ""
        bump = g.custom(
            "return lerp(B, float4(N.rgb, B.a), W);",
            [("B", bump, bump_pin), ("N", frost_normal, "RGBA"), ("W", frost_weight, "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
            description="Gen4 frost bump",
        )
        bump_pin = ""
    raw_uv1 = uv(1)
    lm_uv = g.custom(
        "return H > 0.5 ? (UV * X.xy + X.zw) : UV;",
        [("UV", raw_uv1, ""), ("X", g.vector4("LightmapUVXform", (1, 1, 0, 0)), ""),
         ("H", g.scalar("HasLightmapUVXform", 0.0), "")],
        output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="Lightmap UV chart xform",
    )
    lightmap = g.texture("Lightmap", white, lm_uv)
    # tools: crates/ue-texture/examples/lightmap_bake.rs, on the same UVs.
    bake = g.texture("Bake", white, lm_uv)
    # Its full size only (as BAKE_RANGE_CODE reads it): the bake dilates its
    # charts six texels, then leaves the gutter white (open, sunlit), and the
    # smaller mips averaged that white into the charts' edges, a speckled
    # band of sun visibility along indoor creases (the `sunvis` debug view,
    # Sidewinder, 2026-10-14).
    bake.set_editor_property("mip_value_mode", unreal.TextureMipValueMode.TMVM_MIP_LEVEL)
    bake.set_editor_property("const_mip_value", 0)
    has_bake = g.scalar("HasBake", 0.0)
    # The solver's sun shares on the lightmap's UVs (ce_material_spec.py
    # SunShare, from `mjolnir level lightmaps`): R the sun's share of the
    # texel's light, G its share with the sun unblocked.
    sunshare = g.texture("SunShare", white, lm_uv)
    has_sunshare = g.scalar("HasSunShare", 0.0)
    # Halo 3's dominant light per lightmap texel (blam-cache h3 stage,
    # h3_dominant_0.png: the direction in Halo axes, its share in alpha),
    # brought into the frame the environment code works in: Halo's y is
    # Unreal's -y, then world to tangent as the eye vector is.
    h3_dominant = g.texture("H3Dominant", white, lm_uv)
    h3_dom_world = g.custom("float3 v = D.rgb * 2.0 - 1.0; return float3(v.x, -v.y, v.z);",
                            [("D", h3_dominant, "RGB")], description="H3 dominant light, world")
    h3_dom_l = g.node(unreal.MaterialExpressionTransform, x=-800,
                      transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                      transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_TANGENT)
    link(h3_dom_world, "", h3_dom_l, "")
    # And its colour on the page's scale (h3_intensity_0.png, over
    # INTENSITY_HEADROOM, gamma 2.2), what is left of the probe without it in
    # alpha.
    h3_intensity = g.texture("H3Intensity", white, lm_uv)
    # A placed object's lightmap is its block of the object lighting page
    # (tools/level/merge_ce_scene.py): its light in the first of eight
    # columns, its reflection tint in the second, change colours A-D in the
    # third to sixth. These read the same texture beside the first.
    obj_tint = g.texture("Lightmap", white, g.custom("return UV + float2(0.125, 0.0);", [("UV", lm_uv, "")],
                                                      output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                                                      description="object reflection tint"))
    obj_cc = g.texture("Lightmap", white, g.custom("return UV + float2(CCOffset, 0.0);",
                                                    [("UV", lm_uv, ""), ("CCOffset", g.scalar("CCOffset", 0.25), "")],
                                                    output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                                                    description="object change colour"))
    # shader_model's multipurpose map (read only with HasMulti).
    multi = g.texture("Multipurpose", white, uv0)
    illum_uv = scaled("SelfIllumScale", None, h3_bump_scroll, True)
    self_illum_map = g.texture("SelfIllumMap", white, illum_uv)
    # Halo 3's scrolling glow detail (illum_detail with an animated detail
    # map): a second map on the glow's coordinates at IllumDetailXform,
    # sliding in u and v as the base does, its colour multiplied into the
    # glow's. Without it (HasIllumDetail 0) the glow is the map alone.
    illum_detail_uv = g.custom(STAGE_UV_CODE, [
        ("UV", illum_uv, ""), ("Time", time0, ""), ("Depth", zero, ""),
        ("Xform", g.vector4("IllumDetailXform", (1, 1, 0, 0)), ""),
        ("UAnim", g.vector4("IllumDetailUAnim", (1, 0, 0, 0)), ""),
        ("VAnim", g.vector4("IllumDetailVAnim", (1, 0, 0, 0)), ""),
        ("RAnim", g.vector4("IllumDetailRAnim", (1, 0, 0, 0)), ""),
        ("Misc", g.vector4("IllumDetailMisc", (0, 0, 0, 0)), ""), ("First", zero, ""), ("ChicagoFlags", zero, ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 glow detail uv")
    illum_detail = g.texture("SelfIllumDetail", white, illum_detail_uv)
    self_illum = g.custom("return float4(S.rgb * (H > 0.5 ? D.rgb : 1.0), S.a);",
                          [("S", self_illum_map, "RGBA"), ("D", illum_detail, "RGBA"),
                           ("H", g.scalar("HasIllumDetail", 0.0), "")],
                          output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="H3 glow x detail")
    # A model's self-illumination colour source: a change colour of the
    # object lighting page, like CCOffset's.
    si_cc = g.texture("Lightmap", white, g.custom("return UV + float2(SICCOffset, 0.0);",
                                                   [("UV", lm_uv, ""), ("SICCOffset", g.scalar("SICCOffset", 0.25), "")],
                                                   output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                                                   description="object self-illumination colour"))
    vc = g.node(unreal.MaterialExpressionVertexColor)
    has_bump = g.scalar("HasBump", 0.0)
    bump_is_mask = g.scalar("BumpIsSpecMask", 0.0)
    bump_n = g.custom(NORMAL_CODE, [("Bump", bump, bump_pin), ("HasBump", has_bump, ""),
                                    ("BumpIsSpecMask", bump_is_mask, "")], description="CE bump normal")
    primary_in, secondary_in = (primary, "RGBA"), (secondary, "RGBA")
    if GAME_DETAIL:
        world = g.node(unreal.MaterialExpressionWorldPosition, x=-2000)
        tile = g.scalar("GameTile", 300.0)
        game_on = g.scalar("GameDetail", 0.0)
        strength = g.scalar("GameDetailStrength", 1.0)
        albedo_gain = g.scalar("GameAlbedoGain", 1.0)
        wet = g.vector4("GameWet", (0.0, 60.0, 0.35, 0.0))
        ripple = g.vector4("GameRipple", (120.0, 40.0, 0.0, 0.0))
        has_ripple = g.scalar("HasGamePrimaryW", 0.0)
        ripple_albedo = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="GamePrimaryW",
                               texture=unreal.load_asset("/Engine/EngineResources/DefaultTexture"),
                               sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_COLOR)
        albedo_default = unreal.load_asset("/Engine/EngineResources/DefaultTexture")
        normal_default = unreal.load_asset("/Engine/EngineMaterials/DefaultNormal")

        def game_texture(pname, default, sampler):
            return g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name=pname,
                          texture=default, sampler_type=sampler)

        detail = []
        for ce, pname in ((primary, "GamePrimary"), (secondary, "GameSecondary")):
            detail.append(g.custom(GAME_DETAIL_CODE, [
                ("Ce", ce, "RGBA"), ("Tex", game_texture(pname, albedo_default, unreal.MaterialSamplerType.SAMPLERTYPE_COLOR), ""),
                ("World", world, ""), ("Tile", tile, ""), ("GameDetail", game_on, ""),
                ("Has", g.scalar("Has" + pname, 0.0), ""), ("Strength", strength, ""),
                ("Base", base, base_pin), ("BaseKeep", g.scalar(pname + "Keep", 1.0), ""),
                ("AlbedoGain", albedo_gain, ""), ("Wet", wet, ""),
                ("TexB", game_texture(pname + "B", albedo_default, unreal.MaterialSamplerType.SAMPLERTYPE_COLOR), ""),
                ("HasB", g.scalar("Has" + pname + "B", 0.0), ""),
                ("Primary", g.node(unreal.MaterialExpressionConstant, x=-1900, r=1.0 if pname == "GamePrimary" else 0.0), ""),
                ("TexW", ripple_albedo, ""), ("HasW", has_ripple, ""), ("Ripple", ripple, "")],
                output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description=f"game detail {pname}"))
        primary_in, secondary_in = (detail[0], ""), (detail[1], "")
        game_w = g.custom(GAME_NORMAL_CODE, [
            ("PN", game_texture("GamePrimaryN", normal_default, unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL), ""),
            ("SN", game_texture("GameSecondaryN", normal_default, unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL), ""),
            ("World", world, ""), ("Tile", tile, ""), ("GameDetail", game_on, ""),
            ("Base", base, base_pin), ("Qa", secondary, "A"), ("Type", g.scalar("Type", 0.0), ""),
            ("HasP", g.scalar("HasGamePrimary", 0.0), ""), ("HasS", g.scalar("HasGameSecondary", 0.0), ""),
            ("Strength", g.scalar("GameNormalStrength", 1.0), ""),
            ("PWN", game_texture("GamePrimaryWN", normal_default, unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL), ""),
            ("HasW", has_ripple, ""), ("Ripple", ripple, ""), ("Wet", wet, "")], description="game detail normal")
        game_t = g.node(unreal.MaterialExpressionTransform, x=-800,
                        transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                        transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_TANGENT)
        link(game_w, "", game_t, "")
        bump_n = g.custom(GAME_BUMP_CODE, [("CeN", bump_n, ""), ("GameN", game_t, ""), ("GameDetail", game_on, "")],
                          description="CE bump normal with game detail")
    bump_w = g.node(unreal.MaterialExpressionTransform, x=-800,
                    transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_TANGENT,
                    transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_WORLD)
    if land:
        bump_n = g.custom("float3 n = N; n.xy += F.yz * Relief; return normalize(n);",
                          [("N", bump_n, ""), ("F", foot, ""), ("Relief", g.scalar("FootRelief", 1.0), "")],
                          description="footprint normal")
    # Structures (SURFACE_CODE): relief from the base map, roughness, wear.
    surface = g.vector4("Surface", (0.0, 3.0, 0.45, 0.6))
    surface_metal = g.vector4("SurfaceMetal", (0.0, 0.0, 0.0, 0.38))
    world_pos = g.node(unreal.MaterialExpressionWorldPosition, x=-2000)
    nw_vertex = g.node(unreal.MaterialExpressionVertexNormalWS)
    base_t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="Base", texture=white,
                    sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_COLOR)
    micro_t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="Micro", texture=grey,
                     sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_COLOR)
    wear_t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="SurfaceWear",
                    texture=defaults["T_CE_Grey"], sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    surf = g.custom(SURFACE_CODE, [
        ("BumpN", bump_n, ""), ("BaseT", base_t, ""), ("UV", uv0, ""), ("MicroT", micro_t, ""),
        ("MUV", scaled("MicroScale", "MicroAspect", h3_detail_scroll, True), ""), ("HasMicro", g.scalar("HasMicro", 0.0), ""),
        ("Texel", g.vector4("SurfaceTexel", (1.0 / 256.0, 1.0 / 256.0, 1.0 / 128.0, 1.0 / 128.0)), ""),
        ("Surface", surface, ""), ("W", world_pos, ""), ("Nw", nw_vertex, ""), ("WearT", wear_t, ""),
        ("SurfaceMetal", surface_metal, "")],
        description="structure surface")
    outs = []
    for oname in ("Rough", "Spec", "Wear", "Metal"):
        o = unreal.CustomOutput()
        o.set_editor_property("output_name", oname)
        o.set_editor_property("output_type", unreal.CustomMaterialOutputType.CMOT_FLOAT1)
        outs.append(o)
    surf.set_editor_property("additional_outputs", outs)
    raw_bump_n = bump_n
    bump_n = surf
    base_tex = raw_base_tex
    base = g.custom(SURFACE_BASE_CODE, [("B", base, base_pin), ("Surface", surface, ""), ("W", world_pos, ""),
                                        ("Nw", nw_vertex, ""), ("Wear", surf, "Wear"),
                                        ("SurfaceMetal", surface_metal, ""),
                                        ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), "")],
                    output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="structure wear")
    base_pin = ""
    link(bump_n, "", bump_w, "")
    vertex_n = g.node(unreal.MaterialExpressionVertexNormalWS)
    reflect_flat = g.scalar("ReflectFlat", 0.0)
    direction = g.custom(REFLECT_CODE, [("Cam", cam, ""), ("BumpN", bump_w, ""), ("VertexN", vertex_n, ""),
                                        ("Flat", reflect_flat, "")], description="CE reflection vector")
    cube = g.cube("ReflectionCube", defaults["T_CE_BlackCube"], direction)
    time = g.node(unreal.MaterialExpressionTime)

    inputs = [
        ("Base", base, base_pin), ("Primary", *primary_in), ("Secondary", *secondary_in),
        ("Micro", micro, "RGBA"), ("Bump", bump, bump_pin), ("Lightmap", lightmap, "RGBA"),
        ("SelfIllum", self_illum, ""), ("Incident", vc, ""), ("IncidentWeight", vc, "A"),
        ("Multi", multi, "RGBA"), ("ObjTint", obj_tint, "RGBA"), ("ObjCC", obj_cc, "RGBA"),
        ("SICC", si_cc, "RGBA"), ("HasSICC", g.scalar("HasSICC", 0.0), ""),
        ("LightmapReflScale", g.scalar("LightmapReflScale", 1.0), ""),
        ("Eye", eye, ""), ("Cam", cam, ""), ("BumpN", bump_n, ""), ("BumpW", bump_w, ""),
        ("VertexN", vertex_n, ""), ("Cube", cube, "RGB"), ("Time", time, ""),
        ("HasBump", has_bump, ""), ("BumpIsSpecMask", bump_is_mask, ""), ("ReflectFlat", reflect_flat, ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""), ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
        ("IllumExposure", g.illum_exposure(), ""),
    ] + fog_inputs(g) + atmosphere_inputs(g)
    has_lightmap = g.scalar("HasLightmap", 0.0)
    inputs.append(("HasLightmap", has_lightmap, ""))
    inputs += [("Bake", bake, "RGBA"), ("HasBake", has_bake, ""), ("BakeAO", g.scalar("BakeAO", 1.0), ""),
               ("SunShare", sunshare, "RGBA"), ("HasSunShare", has_sunshare, ""),
               ("DomL", h3_dom_l, ""), ("DomLTan", h3_dominant, "RGB"), ("DomW", h3_dominant, "A"),
               ("HasH3Dominant", g.scalar("HasH3Dominant", 0.0), ""),
               ("H3Intensity", h3_intensity, "RGBA"), ("HasH3Intensity", g.scalar("HasH3Intensity", 0.0), ""),
               ("ObjLightRG", uv(2), ""), ("ObjLightB", uv(3), "")]
    for pname, default in (("Type", 0.0), ("Func", 0.0), ("MicroFunc", 0.0), ("HasPrimary", 0.0),
                           ("HasSecondary", 0.0), ("HasMicro", 0.0),
                           ("HasSelfIllum", 0.0), ("SpecLightmap", 0.0), ("ExtraShiny", 0.0),
                           ("Overbright", 0.0), ("SpecBrightness", 0.0), ("HasReflection", 0.0),
                           ("ReflPerp", 0.0), ("ReflPara", 0.0), ("H2LinearRefl", 0.0), ("HasMulti", 0.0), ("ModelShader", 0.0),
                           ("DetailMask", 0.0), ("DetailAfter", 0.0), ("ModelCC", 0.0),
                           ("HasModelSelfIllum", 0.0), ("ObjectPage", 0.0), ("ReflFalloff", 0.0),
                           ("ReflCutoff", 0.0), ("SelfIllumAdd", 0.0), ("IncidentRaw", 0.0), ("H3Hdr", 0.0), ("H3ObjectLight", 0.0),
                           ("H3Lighting", 0.0), ("H3CookTorrance", 0.0), ("H3NormalPower", 30.0), ("H3GlancingPower", 10.0),
                           ("H3Fresnel", 5.0), ("H3TintBlend", 0.0), ("H3AntiShadow", 0.0),
                           ("H3Analytic", 0.5), ("H3Area", 0.05), ("H3SpecCoef", 1.0), ("H3NoMask", 0.0),
                           ("H3CubeScale", 1.0),
                           ("DualVMF", 0.0), ("Gen4Metallic", 0.0), ("Gen4Roughness", 0.5),
                           ("Gen4EmissiveIntensity", 0.0), ("HasGen4Emissive", 0.0), ("H3PbrMaps", 0.0),
                           ("H3RimFresnelCoef", 0.0), ("H3RimFresnelPower", 1.0), ("H3RimFresnelAlbedoBlend", 0.0),
                           ("H3HasChangeColor", 0.0), ("H3ChangeColorChannels", 0.0),
                           ("H3Chameleon", 0.0), ("H3ChameleonPower", 2.0),
                           ("H3Organism", 0.0), ("H3OrganismCoeff", 0.35),
                           ("H2Specialized", 0.0), ("H2ActiveCamoOpaque", 0.0),
                           ("H2ScopeScreen", 0.0), ("H2EmblemFlag", 0.0)):
        inputs.append((pname, g.scalar(pname, default), ""))
    inputs.append(("Gen4Material", gen4_mat, ""))
    for pname, default in (("MaterialColor", (1, 1, 1, 1)), ("SpecParallel", (1, 1, 1, 1)),
                           ("SpecPerpendicular", (1, 1, 1, 1)),
                           ("H3NormalTint", (1, 1, 1, 1)), ("H3GlancingTint", (1, 1, 1, 1)),
                           ("H3RimFresnelColor", (1, 1, 1, 1)),
                           ("H3ChameleonColor0", (1, 1, 1, 1)), ("H3ChameleonColor1", (1, 1, 1, 1)),
                           ("H3OrganismTint", (0.85, 0.35, 0.25, 1)),
                           ("H3ChangeColor0", (1, 1, 1, 1)), ("H3ChangeColor1", (1, 1, 1, 1)),
                           ("H3ChangeColor2", (1, 1, 1, 1)), ("H3ChangeColor3", (1, 1, 1, 1)),
                           ("H2PixelColor0", (1, 1, 1, 1)), ("H2PixelColor1", (1, 1, 1, 1)),
                           ("SelfOn0", (0, 0, 0, 1)), ("SelfOff0", (0, 0, 0, 1)), ("SelfAnim0", (0, 0, 0, 0)),
                           ("SelfOn1", (0, 0, 0, 1)), ("SelfOff1", (0, 0, 0, 1)), ("SelfAnim1", (0, 0, 0, 0)),
                           ("SelfOn2", (0, 0, 0, 1)), ("SelfOff2", (0, 0, 0, 1)), ("SelfAnim2", (0, 0, 0, 0))):
        # Animation vectors are (function, period, phase, -); their RGBA pin
        # keeps all four.
        node = g.vector4(pname, default) if pname.startswith("SelfAnim") else g.vector(pname, default)
        inputs.append((pname, node, ""))
    # Extra shared-sampler textures (skipped on terrain=True to preserve SM5 16-sampler budget).
    def opt_shared_tex(in_name, tname, default_tex, uvs, fallback_rgba):
        if terrain:
            c4 = g.node(unreal.MaterialExpressionConstant4Vector, x=-300, constant=unreal.LinearColor(*fallback_rgba))
            inputs.append((in_name, c4, ""))
        else:
            t = g.texture(tname, default_tex, uvs)
            t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
            inputs.append((in_name, t, "RGBA"))

    def xform_uv(vec_name, scroll_node=None):
        xv = g.vector4(vec_name, (1, 1, 0, 0))
        if scroll_node is not None:
            return g.custom("return UV * X.xy + X.zw + Time * Scr.zw;",
                            [("UV", uv0, ""), ("X", xv, ""), ("Time", time0, ""), ("Scr", scroll_node, "")],
                            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"{vec_name} uv")
        return g.custom("return UV * X.xy + X.zw;", [("UV", uv0, ""), ("X", xv, "")],
                        output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"{vec_name} uv")

    opt_shared_tex("Gen4Control", "Gen4Control", white, uv0, (1.0, 0.85, 0.0, 1.0))
    opt_shared_tex("Gen4Emissive", "Gen4Emissive", defaults["T_CE_White"], uv0, (0.0, 0.0, 0.0, 1.0))
    opt_shared_tex("H3MaterialTex", "H3MaterialTex", grey, xform_uv("H3MaterialTexXform"), (0.5, 0.5, 0.0, 1.0))
    opt_shared_tex("H3SpecTintMap", "H3SpecTintMap", white, xform_uv("H3SpecTintXform"), (1.0, 1.0, 1.0, 1.0))
    opt_shared_tex("H3ChangeColorMask", "H3ChangeColorMask", white, xform_uv("H3ChangeColorMaskXform", h3_alpha_scroll), (1.0, 1.0, 1.0, 1.0))
    bake_obj = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="Bake",
                      texture=white, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    bake_range = g.custom(BAKE_RANGE_CODE, [("Bake", bake_obj, ""), ("UV", lm_uv, ""),
                                            ("BakeMargin", g.scalar("BakeMargin", 1.5), "")],
                          output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="CE bake neighbourhood")
    inputs.append(("BakeRange", bake_range, ""))
    c = g.custom(ENVIRONMENT_CODE, inputs, description="CE shader_environment")
    by_name = {name: (src, pin) for name, src, pin in inputs}
    sunlit = g.to_screen(g.custom(SUNLIT_CODE, [(name, *by_name[name]) for name in (
        "Base", "Primary", "Secondary", "Micro", "Multi", "Type", "Func", "MicroFunc", "HasPrimary",
        "HasSecondary", "HasMicro", "HasMulti", "ModelShader", "DetailMask", "DetailAfter", "MaterialColor",
        "DisplayGain", "Exposure", "Lightmap", "HasLightmap", "Bake", "HasBake", "SunShare", "HasSunShare")]
        + [("LightmapSun", g.vector("LightmapSun", (0.0, 0.0, 0.0, 0.0)), ""),
           ("N", vertex_n, ""),
           ("SunDir", g.vector("SunDir", (0.0, 0.0, 1.0, 0.0)), ""),
           ("SunCE", g.vector("SunCE", (0.0, 0.0, 0.0, 0.0)), "")],
        description="CE sunlit colour"))
    # The same pass over the solver's ambient page (SunShare.rgb: the
    # texel's light without the sun): CE's frame as it is in the sun's
    # shadow, the terrain's emissive under Unreal's sun (UNREAL_AMBIENT_CODE).
    amb_raw = g.custom(ENVIRONMENT_CODE,
                       [(name, (sunshare if name == "Lightmap" else src), pin) for name, src, pin in inputs],
                       description="CE shader_environment, ambient")
    ambient = g.to_screen(amb_raw)
    lumen_lit = g.scalar("LumenLit", 0.0)
    lumen_base = g.custom(LUMEN_BASE_CODE, [(name, *by_name[name]) for name in (
        "Base", "Primary", "Secondary", "Micro", "Multi", "ObjCC",
        "Type", "Func", "MicroFunc", "HasPrimary", "HasSecondary", "HasMicro", "HasMulti",
        "ModelShader", "DetailMask", "DetailAfter", "ModelCC", "MaterialColor",
        "H3Lighting", "H3NoMask",
        "H3HasChangeColor", "H3ChangeColorChannels", "H3ChangeColorMask",
        "H3ChangeColor0", "H3ChangeColor1", "H3ChangeColor2", "H3ChangeColor3",
        "H3Chameleon", "H3ChameleonPower", "H3ChameleonColor0", "H3ChameleonColor1",
        "H3Organism", "H3OrganismCoeff", "H3OrganismTint",
        "H2Specialized", "H2EmblemFlag", "H2ActiveCamoOpaque", "H2PixelColor0", "H2PixelColor1",
        "BumpN", "Eye")],
        output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="Lumen PBR albedo and spec mask")
    lumen_emissive = g.custom(LUMEN_EMISSIVE_CODE, [(name, *by_name[name]) for name in (
        "Base", "SelfIllum", "Multi", "SICC", "Time",
        "HasSelfIllum", "SelfIllumAdd", "ModelShader", "HasModelSelfIllum", "HasMulti", "HasSICC",
        "SelfOn0", "SelfOff0", "SelfAnim0", "SelfOn1", "SelfOff1", "SelfAnim1",
        "SelfOn2", "SelfOff2", "SelfAnim2",
        "Gen4Material", "HasGen4Emissive", "Gen4EmissiveIntensity", "Gen4Emissive",
        "H2Specialized", "H2ScopeScreen", "H2PixelColor0")]
        + [("LumenEmissiveGain", g.scalar("LumenEmissiveGain", 65.0), "")],
        description="Lumen self-illumination")
    lumen_pbr = g.custom(LUMEN_PBR_CODE, [
        ("LumenLit", lumen_lit, ""), ("Surface", surface, ""),
        ("SurfN", surf, ""), ("SurfRough", surf, "Rough"), ("SurfSpec", surf, "Spec"), ("SurfMetal", surf, "Metal"),
        ("BumpN", raw_bump_n, ""), ("UnrealLit", g.scalar("UnrealLit", 0.0), ""),
        ("SpecMask", g.mask(lumen_base, a=True), ""),
        ("SpecBrightness", *by_name["SpecBrightness"]),
        ("H3Lighting", *by_name["H3Lighting"]),
        ("H3SpecCoef", *by_name["H3SpecCoef"]),
        ("H3NormalPower", *by_name["H3NormalPower"]),
        ("Gen4Material", *by_name["Gen4Material"]),
        ("Gen4Metallic", *by_name["Gen4Metallic"]),
        ("Gen4Roughness", *by_name["Gen4Roughness"]),
        ("Gen4Control", *by_name["Gen4Control"]),
        ("H3PbrMaps", *by_name["H3PbrMaps"]),
        ("H3MaterialTex", *by_name["H3MaterialTex"]),
        ("HasBake", has_bake, ""), ("BakeRange", bake_range, ""),
        ("BakeAO", *by_name["BakeAO"]),
    ], description="Lumen PBR outputs")
    pbr_outs = []
    for oname in ("Rough", "Spec", "Metal", "AO"):
        o = unreal.CustomOutput()
        o.set_editor_property("output_name", oname)
        o.set_editor_property("output_type", unreal.CustomMaterialOutputType.CMOT_FLOAT1)
        pbr_outs.append(o)
    lumen_pbr.set_editor_property("additional_outputs", pbr_outs)
    sun_split(g, g.to_screen(c), lightmap, has_lightmap, bake, has_bake, bake_range, sun_mask_node(g, white),
              sunlit=sunlit, bump_n=bump_n, sunshare=sunshare, has_sunshare=has_sunshare, ambient=ambient,
              debug_extra=[("Full", sunlit, ""), ("Amb", amb_raw, "")],
              lumen_lit=lumen_lit, lumen_base=lumen_base, lumen_emissive=lumen_emissive, lumen_pbr=lumen_pbr)
    if masked:
        # shader_environment tests the bump map's alpha; object shaders the
        # base map's (AlphaFromBase 1).
        pick = g.node(unreal.MaterialExpressionLinearInterpolate, x=-300)
        if bump_pin == "RGBA":
            link(bump, "A", pick, "A")
        else:
            bump_a = g.custom("return B.a;", [("B", bump, bump_pin)],
                              output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="bump alpha")
            link(bump_a, "", pick, "A")
        link(base_tex, "A", pick, "B")
        link(g.scalar("AlphaFromBase", 0.0), "", pick, "Alpha")
        pick_cut = g.custom(
            "return H > 0.5 ? saturate(P - C + 0.5) : P;",
            [("P", pick, ""), ("H", g.scalar("H3LitAlphaHardCut", 0.0), ""),
             ("C", g.scalar("OpacityMaskClipValue", 0.5), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="H3 lit alpha hard cut",
        )
        # A ground slot a Landscape draws (MJOLNIRLevelLoader, LandCut 1,
        # AlphaTest 0): the mesh keeps only the landscape's holes, from the
        # same hole mask over the same rectangle (build_landscape.py
        # landmask.png, a texel a landscape vertex), so the two meet.
        mask = g.custom(LAND_CUT_CODE, [
            ("Pick", pick_cut, ""), ("AlphaTest", g.scalar("AlphaTest", 1.0), ""),
            ("LandCut", g.scalar("LandCut", 0.0), ""),
            ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
            ("R", g.vector4("LandRect", (0.0, 0.0, 50400.0, 50400.0)), ""),
            ("N", g.scalar("LandMaskSize", 505.0), ""),
            ("Edge", g.scalar("LandCutEdge", 0.25), ""),
            ("Grow", g.scalar("LandCutGrow", 1.5), ""),
            ("Mask", g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="LandMask",
                            texture=defaults["T_CE_White"],
                            sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="landscape cut")
        mel.connect_material_property(mask, "", unreal.MaterialProperty.MP_OPACITY_MASK)
    elif land:
        # The landscape's holes (its visibility layer, build_landscape.py):
        # where the ground is a cliff or a plateau's overhanging lip, the
        # terrain mesh draws it.
        m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
        m.set_editor_property("opacity_mask_clip_value", 0.5)
        holes = g.node(unreal.MaterialExpressionLandscapeVisibilityMask, x=-300)
        mel.connect_material_property(holes, "", unreal.MaterialProperty.MP_OPACITY_MASK)
    if offset:
        # A World Position Offset of the caller's (build_flag_cloth.py: the
        # CTF flag's cloth), wired before the material compiles.
        offset(g, m)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A chicago decal (flag bit 1) is drawn with a depth bias over the surface it
# lies on. Not reproduced: sampling scene depth from these translucent
# materials crashed the game as they loaded (2026-10-04), and this editor's
# Python cannot connect world position offset.
# A machine's moving part (docs/ce_map_conversion.md, "Machines"): the
# device position animation moves one node, and the merged geometry hung on
# it is drawn moved, as a World Position Offset. DeviceMotion is (scale at
# the first frame, scale at the last, period in seconds, position): a gear
# runs its position from 0 to 1 over the period and starts again; a period
# of 0 holds it at the position. The node's offset runs from DeviceT0 to
# DeviceT1 (centimetres), its scale about DevicePivot, all from its rest
# pose, which the mesh holds.
DEVICE_WPO_CODE = r"""
float p = Motion.z > 0.0 ? frac(Time / Motion.z + Motion.w) : Motion.w;
float s = lerp(Motion.x, Motion.y, p);
return (WorldPos - Pivot.xyz) * (s - 1.0) + lerp(T0.xyz, T1.xyz, p);
"""


def device_offset(g, m):
    """Wire the device motion into the material's World Position Offset.
    Python cannot reach that input (MaterialProperty leaves it out): the
    project's MjolnirUIBuilder plugin connects it."""
    wpo = g.custom(DEVICE_WPO_CODE, [
        ("WorldPos", g.node(unreal.MaterialExpressionWorldPosition), ""),
        ("Time", g.node(unreal.MaterialExpressionTime), ""),
        ("Pivot", g.vector("DevicePivot", (0, 0, 0, 0)), ""),
        ("T0", g.vector("DeviceT0", (0, 0, 0, 0)), ""),
        ("T1", g.vector("DeviceT1", (0, 0, 0, 0)), ""),
        ("Motion", g.vector4("DeviceMotion", (1, 1, 0, 0)), ""),
    ], description="CE device position")
    if not unreal.MjolnirUIBuilderLibrary.connect_world_position_offset(m, wpo, ""):
        raise RuntimeError(f"cannot connect World Position Offset on {m.get_name()}")


# CE draws the sky around the camera: it moves with the eye, and only turns.
# Ours is a mesh kilometres out around the CE sky's origin (merge_ce_scene.py:
# the BSP's box centre, 525 m under Gephyrophobia's bridge, in its chasm),
# and seen from anywhere but that origin its layers part: the ring's strips
# and rails are quads at different depths that line up from the origin only.
# SkyFollow 1 (the spec's sky sections) moves the vertices with the camera,
# the origin onto the eye; SkyOrigin is the CE origin from the actor, in cm.
SKY_WPO_CODE = r"""
return SkyFollow * (CameraPos - (ActorPos + SkyOrigin.xyz));
"""


def sky_offset(g, m):
    """Wire SKY_WPO_CODE into the material's World Position Offset (through
    the MjolnirUIBuilder plugin, as device_offset)."""
    wpo = g.custom(SKY_WPO_CODE, [
        ("SkyFollow", g.scalar("SkyFollow", 0.0), ""),
        ("CameraPos", g.node(unreal.MaterialExpressionCameraPositionWS), ""),
        ("ActorPos", g.node(unreal.MaterialExpressionActorPositionWS), ""),
        ("SkyOrigin", g.vector4("SkyOrigin", (0, 0, 0, 0)), ""),
    ], description="CE sky around the camera")
    if not unreal.MjolnirUIBuilderLibrary.connect_world_position_offset(m, wpo, ""):
        raise RuntimeError(f"cannot connect World Position Offset on {m.get_name()}")


def build_transparent(name, blend, defaults, two_sided=False, device=False, parameter_defaults=None):
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    set_blend(m, blend)
    m.set_editor_property("two_sided", two_sided)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m, parameter_defaults)
    uv0 = g.uv(0)
    time = g.node(unreal.MaterialExpressionTime)
    depth = g.node(unreal.MaterialExpressionPixelDepth)
    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    vertex_n = g.node(unreal.MaterialExpressionVertexNormalWS)
    world_pos = g.node(unreal.MaterialExpressionWorldPosition)
    camera_pos = g.node(unreal.MaterialExpressionCameraPositionWS)
    object_pos = g.node(unreal.MaterialExpressionObjectPositionWS)
    chicago_flags = g.scalar("ChicagoFlags", 0.0)
    first_type = g.scalar("FirstMapType", 0.0)
    # Halo 3's parallax (HasParallax): every stage's coordinates shifted
    # along the eye, in tangent space, by the height map's height about its
    # middle times ParallaxScale. The height map slides as a stage does, so
    # a scrolling one makes the surface churn (a sky fog plane).
    eye_ts = g.node(unreal.MaterialExpressionTransform, x=-2100,
                    transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                    transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_TANGENT)
    link(cam, "", eye_ts, "")
    no_first = g.node(unreal.MaterialExpressionConstant, x=-1900, r=0.0)
    par_xform = g.vector4("ParallaxXform", (1, 1, 0, 0))
    parallax_uv = g.custom(STAGE_UV_CODE, [
        ("UV", uv0, ""), ("Time", time, ""), ("Depth", depth, ""),
        ("Xform", par_xform, ""),
        ("UAnim", g.vector4("ParallaxUAnim", (1, 0, 0, 0)), ""),
        ("VAnim", g.vector4("ParallaxVAnim", (1, 0, 0, 0)), ""),
        ("RAnim", g.vector4("ParallaxRAnim", (1, 0, 0, 0)), ""),
        ("Misc", g.vector4("ParallaxMisc", (0, 0, 0, 0)), ""), ("First", no_first, ""),
        ("ChicagoFlags", chicago_flags, ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 parallax height uv")
    par_scale = g.scalar("ParallaxScale", 0.0)
    par_has = g.scalar("HasParallax", 0.0)
    par_mode = g.scalar("ParallaxMode", 0.0)
    height = g.texture("ParallaxMap", defaults["T_CE_Grey"], parallax_uv)
    height.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
    parallax_uv1 = g.custom("return UV + (P.g - 0.5) * S * E.xy;",
                            [("UV", parallax_uv, ""), ("P", height, "RGBA"), ("S", par_scale, ""), ("E", eye_ts, "")],
                            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 parallax uv1")
    height1 = g.texture("ParallaxMap", defaults["T_CE_Grey"], parallax_uv1)
    height1.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
    # Exact DXBC `height_map.g` (green channel) + 1-step simple / 2-step interpolated parallax
    # (`shaders\shader_templates\_0_2_0_1_1_2_0_0_1_0_0_0_0` & `_0_1_1_1_1_2_0_0_2_0_0_0_0`).
    uv0 = g.custom(
        "if (H < 0.5) return UV;\n"
        "float2 invX = float2(abs(X.x) > 1e-4 ? 1.0 / X.x : 1.0, abs(X.y) > 1e-4 ? 1.0 / X.y : 1.0);\n"
        "float h0 = (P0.g - 0.5) * S;\n"
        "float2 step1 = h0 * E.xy;\n"
        "if (M < 0.5) return UV + step1 * invX;\n"
        "float h1 = (P1.g - 0.5) * S;\n"
        "float ray1 = E.z * h0;\n"
        "float d0 = h0 - ray1;\n"
        "float d1 = h1 - ray1;\n"
        "float denom = h0 + ray1 - h1;\n"
        "float2 deltaInt = abs(denom) > 1e-5 ? (h0 / denom) * step1 : step1;\n"
        "float2 deltaS2 = step1 + d1 * E.xy;\n"
        "return UV + ((d0 * d1 < 0.0) ? deltaInt : deltaS2) * invX;\n",
        [("UV", uv0, ""), ("P0", height, "RGBA"), ("P1", height1, "RGBA"),
         ("X", par_xform, ""), ("S", par_scale, ""), ("E", eye_ts, ""), ("H", par_has, ""), ("M", par_mode, "")],
        output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 parallax uv")
    samples, miscs = [], []
    for i in range(4):
        misc = g.vector4(f"Stage{i}Misc", (0, 0, 0, 0))
        miscs.append(misc)
        first = g.node(unreal.MaterialExpressionConstant, x=-1900, r=1.0 if i == 0 else 0.0)
        uv = g.custom(STAGE_UV_CODE, [
            ("UV", uv0, ""), ("Time", time, ""), ("Depth", depth, ""),
            ("Xform", g.vector4(f"Stage{i}Xform", (1, 1, 0, 0)), ""),
            ("UAnim", g.vector4(f"Stage{i}UAnim", (1, 0, 0, 0)), ""),
            ("VAnim", g.vector4(f"Stage{i}VAnim", (1, 0, 0, 0)), ""),
            ("RAnim", g.vector4(f"Stage{i}RAnim", (1, 0, 0, 0)), ""),
            ("Misc", misc, ""), ("First", first, ""), ("ChicagoFlags", chicago_flags, ""),
        ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"CE stage {i} uv")
        samples.append(g.texture(f"Map{i}", defaults["T_CE_White"], uv))
    direction = g.custom(FIRST_CUBE_CODE, [("Type", first_type, ""), ("Cam", cam, ""), ("VertexN", vertex_n, ""),
                                           ("WorldPos", world_pos, ""), ("ObjectPos", object_pos, ""),
                                           ("CameraPos", camera_pos, "")], description="CE first map cube direction")
    cube = g.cube("Map0Cube", defaults["T_CE_BlackCube"], direction)
    # MCC's shader_transparent_generic (GENERIC_CODE): GenericStages > 0 takes
    # the place of the chicago chain.
    gen_count = g.scalar("GenericStages", 0.0)
    gen_inputs = [(f"M{i}", s, "RGBA") for i, s in enumerate(samples)]
    gen_inputs += [("Cube", cube, "RGBA"), ("FirstType", first_type, ""), ("GenCount", gen_count, ""),
                   ("Time", time, ""), ("VertexN", vertex_n, ""), ("Cam", cam, "")]
    for prefix, param, default in (("CI", "GenCI", (0, 0, 0, 0)), ("AI", "GenAI", (0, 0, 0, 0)),
                                   ("CO", "GenCO", (0, 0, 0, 0)), ("AO", "GenAO", (0, 0, 0, 0)),
                                   ("K0", "GenK0", (0, 0, 0, 0)), ("KH", "GenK0Hi", (0, 0, 0, 0)),
                                   ("K1", "GenK1", (0, 0, 0, 0)), ("KA", "GenKA", (0, 0, 0, 0))):
        for s in range(GENERIC_STAGES):
            gen_inputs.append((f"{prefix}{s}", g.vector4(f"{param}{s}", default), ""))
    gen = g.custom(GENERIC_CODE, gen_inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                   description="CE shader_transparent_generic")
    inputs = [(f"M{i}", s, "RGBA") for i, s in enumerate(samples)]
    inputs += [(f"S{i}", misc, "") for i, misc in enumerate(miscs)]
    inputs += [("Gen", gen, ""), ("GenCount", gen_count, ""), ("PlanarF", planar_fog_node(g), "")]
    inputs += [("Cube", cube, "RGBA"), ("FirstType", first_type, ""),
               ("Fn", g.vector4("StageColorFunctions", (0, 0, 0, 0)), ""),
               ("AFn", g.vector4("StageAlphaFunctions", (0, 0, 0, 0)), ""),
               ("Count", g.scalar("StageCount", 1.0), ""), ("Tint", g.vector("Tint"), ""),
               ("Premultiply", g.scalar("Premultiply", 0.0), ""),
               ("Blend", g.scalar("BlendFunction", 0.0), ""), ("FadeMode", g.scalar("FadeMode", 0.0), ""),
               ("ChicagoFlags", chicago_flags, ""), ("VertexN", vertex_n, ""), ("Cam", cam, ""),
               ("H2Specialized", g.scalar("H2Specialized", 0.0), ""),
               ("H2MeterActiveCamo", g.scalar("H2MeterActiveCamo", 0.0), ""),
               ("H2WaypointEmblem", g.scalar("H2WaypointEmblem", 0.0), ""),
               ("H2PixelColor0", g.vector("H2PixelColor0", (1, 1, 1, 1)), ""),
               ("H2PixelColor1", g.vector("H2PixelColor1", (1, 1, 1, 1)), "")]
    # Multiplying into the frame is not exposed: the result is a factor.
    modulate = blend == unreal.BlendMode.BLEND_MODULATE
    inputs.append(("Exposure", g.scalar("Exposure" if not modulate else "Unity", 1.0), ""))
    # A multiply blend's result is a factor on the frame, not a colour shown.
    inputs.append(("DisplayGain", g.scalar("DisplayGain" if not modulate else "UnityGain",
                                           DISPLAY_GAIN if not modulate else 1.0), ""))
    inputs += fog_inputs(g) + atmosphere_inputs(g)
    c = g.custom(TRANSPARENT_CODE, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                 description="CE shader_transparent_chicago")
    rgb = g.mask(c, r=True, g=True, b=True)
    if modulate:
        multiply_by(g, rgb)
    else:
        # A Halo 3 surface that only glows (H3Glow 1: a halogram) takes
        # the glow's share of the exposure.
        rgb = g.times(rgb, g.illum_exposure(g.scalar("H3Glow", 0.0)))
        mel.connect_material_property(g.to_screen(rgb), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    if blend == unreal.BlendMode.BLEND_TRANSLUCENT:
        mel.connect_material_property(g.mask(c, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    if device:
        device_offset(g, m)
    else:
        sky_offset(g, m)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# shader_transparent_water (docs/ce_map_conversion.md, "Water"), as CE's
# renderer draws it:
# - the ripple normal: up to four ripple layers, ripple k at
#   repeats_k * uv_b + t * velocity_k (cos, sin)(angle_k) + offset_k on the
#   surface's bump UV uv_b = ripple scale * uv + t * velocity (cos, sin)(angle),
#   blended by contribution (pairs 0+1 and 2+3, then the pairs by their sums)
#   and faded towards flat by mip level (ripple mipmap levels, fade factor,
#   detail bias);
# - the reflection: the cube map along the eye reflected about that normal,
#   lerp(c^8, c, tint), the tint between the parallel and perpendicular tint
#   by how squarely the camera looks down on the water (once per draw in CE:
#   the camera's forward vector against the surface normal);
# - flag 0 (base map alpha modulates reflection): times base alpha and the
#   brightness between parallel and perpendicular by the view angle;
# - flag 2 (atmospheric fog): times 1 - fog.
# It is added into the frame (sky water replaces it: M_CE_WaterSky). Flag 1
# (base map colour modulates background) is a pass of its own before this
# one: M_CE_WaterBackground, on a copy of the surface (merge_ce_scene.py).
WATER_UV_CODE = r"""
float2 ub = UV * Global.z + Time * Global.y * float2(cos(Global.x), sin(Global.x));
return ub * Ripple.w + Time * Ripple.z * float2(cos(Ripple.y), sin(Ripple.y)) + Offset.xy;
"""

WATER_NORMAL_CODE = r"""
float4 c = float4(R0c.x, R1c.x, R2c.x, R3c.x);
if (c.x + c.y <= 0.0) c.y = 1.0;
if (c.z + c.w <= 0.0) c.w = 1.0;
float3 n0 = R0.rgb * 2.0 - 1.0, n1 = R1.rgb * 2.0 - 1.0, n2 = R2.rgb * 2.0 - 1.0, n3 = R3.rgb * 2.0 - 1.0;
float3 P = (c.x * n0 + c.y * n1) / (c.x + c.y);
float3 Q = (c.z * n2 + c.w * n3) / (c.z + c.w);
float wP = (c.z + c.w) / (c.x + c.y + c.z + c.w);
float3 n = lerp(P, Q, wP);
// The generated ripple map's mip level here, faded towards flat.
float2 ub = UV * Global.z;
float2 fp = max(abs(ddx(ub)), abs(ddy(ub))) * 128.0;
float levels = clamp(Mip.x, 1.0, 4.0);
float lod = clamp(log2(max(max(fp.x, fp.y), 1e-6)) - Mip.z, 0.0, levels - 1.0);
if (levels > 1.0) n = lerp(n, float3(0.0, 0.0, 1.0), lod / (levels - 1.0) * Mip.y);
return n * rsqrt(max(dot(n, n), 1e-8));
"""

WATER_REFLECT_CODE = r"""
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float3 R = 2.0 * dot(N, E) * N - E;
return float3(R.x, -R.y, R.z);
"""

WATER_CODE = r"""
float3 Nv = normalize(VertexN);
float r = saturate(-dot(View.ViewForward, Nv));
float3 tint = lerp(ParaTint.rgb, PerpTint.rgb, r);
float3 c = Cube.rgb;
float3 c8 = c * c; c8 *= c8; c8 *= c8;
float3 frame = lerp(c8, c, tint);
int flags = (int)Flags;
if (flags & 1)
{
    float f = saturate(dot(Nv, normalize(Cam)));
    frame *= Base.a * lerp(ParaBrightness, PerpBrightness, f);
}
if (flags & 4)
    frame *= 1.0 - FogAmount;
frame = max(frame, 0.0) / DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return float4(lerp(hi, lo, step(frame, 0.04045)) * Exposure, 1.0);
"""

# Water flag 1, base map colour modulates background: the frame times the
# base map's colour (clamped UV), faded towards white by the fog with flag 2.
WATER_BACKGROUND_CODE = r"""
float3 k = Base.rgb;
if ((int)Flags & 4)
    k = lerp(k, 1.0.xxx, FogAmount);
// A factor on the linear frame: CE multiplied the gamma-space one.
float3 lo = k / 12.92;
float3 hi = pow((k + 0.055) / 1.055, 2.4);
return lerp(hi, lo, step(k, 0.04045));
"""


def build_water(defaults, name="M_CE_Water", blend=unreal.BlendMode.BLEND_ADDITIVE):
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", blend)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    time = g.node(unreal.MaterialExpressionTime)
    glob = g.vector4("RippleGlobal", (0, 0, 1, 0))
    samples, contribs = [], []
    for k in range(4):
        ripple = g.vector4(f"Ripple{k}", (0, 0, 0, 1))
        uv = g.custom(WATER_UV_CODE, [("UV", uv0, ""), ("Time", time, ""), ("Global", glob, ""),
                                      ("Ripple", ripple, ""), ("Offset", g.vector4(f"Ripple{k}Offset", (0, 0, 0, 0)), "")],
                      output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"CE ripple {k} uv")
        samples.append(g.texture(f"RippleMap{k}", defaults["T_CE_Flat"], uv))
        contribs.append(ripple)
    inputs = [(f"R{k}", s, "RGBA") for k, s in enumerate(samples)]
    inputs += [(f"R{k}c", c, "") for k, c in enumerate(contribs)]
    inputs += [("UV", uv0, ""), ("Global", glob, ""), ("Mip", g.vector4("RippleMip", (1, 0, 0, 0)), "")]
    n = g.custom(WATER_NORMAL_CODE, inputs, description="CE ripple normal")
    nw = g.node(unreal.MaterialExpressionTransform, x=-800,
                transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_TANGENT,
                transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_WORLD)
    link(n, "", nw, "")
    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    direction = g.custom(WATER_REFLECT_CODE, [("Cam", cam, ""), ("N", nw, "")], description="CE water reflection")
    cube = g.cube("ReflectionCube", defaults["T_CE_BlackCube"], direction)
    # The base map is clamped: one map across the surface.
    clamped = g.custom("return saturate(UV);", [("UV", uv0, "")], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                       description="CE water base uv")
    base = g.texture("Base", defaults["T_CE_White"], clamped)
    vertex_n = g.node(unreal.MaterialExpressionVertexNormalWS)
    inputs = [("Cam", cam, ""), ("VertexN", vertex_n, ""), ("Cube", cube, "RGB"), ("Base", base, "RGBA"),
              ("PerpBrightness", g.scalar("PerpBrightness", 0.3), ""),
              ("ParaBrightness", g.scalar("ParaBrightness", 1.0), ""),
              ("PerpTint", g.vector("PerpTint"), ""), ("ParaTint", g.vector("ParaTint"), ""),
              ("Flags", g.scalar("WaterFlags", 0.0), ""),
              ("Exposure", g.scalar("Exposure", 1.0), ""), ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), "")]
    inputs += fog_inputs(g)
    c = g.custom(WATER_CODE, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                 description="CE shader_transparent_water")
    mel.connect_material_property(g.to_screen(g.mask(c, r=True, g=True, b=True)), "",
                                  unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    sky_offset(g, m)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# Halo 3 shader_water (`rmw`, M_CE_H3Water): true tag-driven Beer-Lambert depth
# absorption (`water_murkiness`, `water_diffuse`, `watercolor_coefficient`,
# `watercolor_texture`), smooth shoreline feathering (`bankalpha_infuence_depth`),
# dual scrolling ripple normals (`wave_slope_array`, `slope_range`,
# `detail_slope_scale`, `detail_slope_steepness`), Fresnel sky/cubemap
# reflection (`fresnel_coefficient`), directional sunspot sparkles
# (`sunspot_cut`), and shoreline/chop foam (`foam_texture`,
# `foam_texture_detail`, `foam_height`, `foam_pow`). Uses `UV1` pre-baked by
# `refine_water_gltf.py` (`x` = shore distance m, `y` = riverbed depth m).
H3_WATER_NORMAL_CODE = r"""
float3 n0 = R0.rgb * 2.0 - 1.0;
float3 n1 = R1.rgb * 2.0 - 1.0;
float2 s = max(SlopeParams.xy, 0.02.xx);
float ds = max(SlopeParams.z, 0.0);
float2 xy = (n0.xy + n1.xy * ds) * s;
float3 n = float3(xy, 1.0);
return n * rsqrt(max(dot(n, n), 1e-8));
"""

H3_WATER_REFLECT_CODE = r"""
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float3 R = 2.0 * dot(N, E) * N - E;
// Exact DXBC horizon clamp (`shaders\water_templates\_0_1_1_1_1_0_1_3`): R.z = abs(R.z).
return float3(R.x, R.y * CubeFlipY, abs(R.z));
"""

H3_WATER_CODE = r"""
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float3 N = normalize(WorldN);
float3 S = normalize(SunDir.xyz);
float shoreM = max(ShoreUV.x, 0.0);
float depthM = max(ShoreUV.y, 0.0);
float depthWU = depthM / 3.048;

// Halo 3 bankalpha (smooth shoreline feathering), Beer-Lambert absorption,
// and exact DXBC `refraction_extinct_distance` camera-distance extinction
// (`shaders\water_templates\_0_1_1_1_1_0_1_3`: `saturate(1 - view_dist / extinct_dist)`).
float bankAlpha = saturate(depthWU / max(DepthParams.y, 0.005));
float extinct = DepthParams.w > 0.0 ? saturate(1.0 - (Depth / 304.8) / DepthParams.w) : 1.0;
float murk = 1.0 - exp(-depthWU * max(DepthParams.x, 0.01)) * extinct;

// Water body diffuse colour from `water_diffuse` & optional `watercolor_texture`,
// including Halo 3 DXBC `saturate(N.z) * water_diffuse` ambient surface fill.
float3 wDiff = max(WaterDiffuse.rgb, 0.0) * max(DepthParams.z, 0.0);
if (Flags.x > 0.5)
{
    float3 wTex = pow(saturate(WatercolorTex.rgb), 2.2) * max(DepthParams.z, 0.0);
    wDiff = lerp(wDiff, wTex, 0.45);
}
float ndl = saturate(dot(N, S));
float3 waterBody = wDiff * (SkyTint.rgb * 0.85 + SunColor.rgb * (0.25 + 0.75 * ndl) * 0.65);
float3 waterDiffuseFill = max(WaterDiffuse.rgb, 0.0) * saturate(N.z) * SkyTint.rgb * 0.35;

// Exact DXBC Schlick Fresnel curve (`shaders\water_templates\_0_1_1_1_1_0_1_3`, default exponent 2.5).
float ndv = saturate(dot(N, E));
float fresnelExp = FresnelParams.w > 0.05 ? FresnelParams.w : 2.5;
float fresnel = saturate(FresnelParams.x + (1.0 - FresnelParams.x) * pow(1.0 - ndv, fresnelExp));
float3 refl = max(Cube.rgb, 0.0) * ReflTint.rgb * max(FresnelParams.y, 0.0);

// Sunspot specular highlights driven by `sunspot_cut`.
float3 H = normalize(E + S);
float sunCut = clamp(FresnelParams.z, 0.001, 0.25);
float sunspot = smoothstep(1.0 - sunCut, 1.0, saturate(dot(N, H))) * SunColor.rgb * 1.4;

// Shoreline & chop foam from `foam_texture` + `foam_texture_detail`.
// Halo 3 foam bitmaps carry the froth mask in alpha and foam colour in RGB.
float foam = 0.0;
float3 foamTint = 1.0.xxx;
if (Flags.y > 0.5)
{
    float fPat = FoamTex.a * 0.65 + (Flags.z > 0.5 ? FoamDetailTex.a * 0.55 : FoamTex.a * 0.35);
    fPat = pow(saturate(fPat), max(FoamParams.y * 0.5, 0.5));
    float shoreBand = (1.0 - smoothstep(0.05, 1.05, shoreM)) * smoothstep(0.0, 0.07, depthM);
    float chopBand = saturate((1.0 - saturate(TangentN.z)) * 16.0);
    foam = saturate((shoreBand * 0.85 + chopBand * 0.45) * FoamParams.x * fPat);
    foamTint = pow(saturate(FoamTex.rgb), 2.2);
}
float3 foamCol = foamTint * (SkyTint.rgb * 0.70 + SunColor.rgb * 0.45) * 0.92;

float3 col = lerp(waterBody, refl, fresnel) + waterDiffuseFill + sunspot;
col = lerp(col, foamCol, foam);

// Atmospheric distance fog.
if (FogAmount > 0.0)
{
    float3 fogLin = pow(saturate(FogColor.rgb), 2.2);
    col = lerp(col, fogLin, FogAmount);
}

// Map Halo 3 linear radiance to UE5 frame exposure identically to M_CE_Water.
float3 frame = pow(max(col, 0.0), 1.0 / 2.2) / max(DisplayGain, 1e-4);
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
float3 outRgb = lerp(hi, lo, step(frame, 0.04045)) * Exposure;
float outAlpha = saturate((lerp(murk, 1.0, fresnel * 0.72) + foam * 0.85) * bankAlpha);
return float4(outRgb, outAlpha);
"""


def build_h3_water(defaults):
    """M_CE_H3Water: Halo 3 `rmw` water shader with depth absorption, bank
    alpha feathering, dual scrolling wave ripples, Fresnel sky reflection,
    sunspot highlights, and shoreline/rapids foam."""
    m = fresh(ROOT, "M_CE_H3Water", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_TRANSLUCENT)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    uv1 = g.uv(1)
    time = g.node(unreal.MaterialExpressionTime)

    wave_scale = g.vector4("WaveScale", (2.0, 2.0, 6.0, 4.0))
    wave_scroll = g.vector4("WaveScroll", (0.12, 0.02, 0.22, -0.06))
    r0_uv = g.custom("return UV * S.xy + Time * V.xy;", [("UV", uv0, ""), ("Time", time, ""), ("S", wave_scale, ""), ("V", wave_scroll, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 water ripple0 uv")
    r1_uv = g.custom("return UV * S.zw + Time * V.zw;", [("UV", uv0, ""), ("Time", time, ""), ("S", wave_scale, ""), ("V", wave_scroll, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 water ripple1 uv")
    r0 = g.texture("RippleMap0", defaults["T_CE_Flat"], r0_uv)
    r1 = g.texture("RippleMap1", defaults["T_CE_Flat"], r1_uv)
    n_tan = g.custom(H3_WATER_NORMAL_CODE, [
        ("R0", r0, "RGBA"), ("R1", r1, "RGBA"),
        ("SlopeParams", g.vector4("SlopeParams", (0.5, 0.4, 0.5, 0.0)), ""),
    ], description="H3 water tangent normal")
    nw = g.node(unreal.MaterialExpressionTransform, x=-800,
                transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_TANGENT,
                transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_WORLD)
    link(n_tan, "", nw, "")

    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    refl_dir = g.custom(H3_WATER_REFLECT_CODE, [
        ("Cam", cam, ""), ("N", nw, ""), ("CubeFlipY", g.scalar("CubeFlipY", -1.0), ""),
    ], description="H3 water reflection dir")
    cube = g.cube("ReflectionCube", defaults["T_CE_WhiteCube"], refl_dir)

    wc_tex = g.texture("WatercolorTex", defaults["T_CE_White"], uv0)

    foam_scale = g.vector4("FoamScale", (2.0, 1.0, 3.0, 1.5))
    foam_scroll = g.vector4("FoamScroll", (0.14, 0.0, 0.24, 0.04))
    f0_uv = g.custom("return UV * S.xy + Time * V.xy;", [("UV", uv0, ""), ("Time", time, ""), ("S", foam_scale, ""), ("V", foam_scroll, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 foam uv")
    f1_uv = g.custom("return UV * S.zw + Time * V.zw;", [("UV", uv0, ""), ("Time", time, ""), ("S", foam_scale, ""), ("V", foam_scroll, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 foam detail uv")
    foam_tex = g.texture("FoamTex", defaults["T_CE_White"], f0_uv)
    foam_detail = g.texture("FoamDetailTex", defaults["T_CE_White"], f1_uv)

    inputs = [
        ("Cam", cam, ""), ("WorldN", nw, ""), ("TangentN", n_tan, ""), ("ShoreUV", uv1, ""),
        ("Cube", cube, "RGB"), ("WatercolorTex", wc_tex, "RGB"),
        ("FoamTex", foam_tex, "RGBA"), ("FoamDetailTex", foam_detail, "RGBA"),
        ("WaterDiffuse", g.vector4("WaterDiffuse", (0.0667, 0.1137, 0.1373, 1.0)), ""),
        ("DepthParams", g.vector4("DepthParams", (3.0, 0.22, 1.0, 0.0)), ""),
        ("FresnelParams", g.vector4("FresnelParams", (0.1, 0.85, 0.01, 2.5)), ""),
        ("FoamParams", g.vector4("FoamParams", (0.5, 2.0, 0.0, 0.0)), ""),
        ("Flags", g.vector4("H3WaterFlags", (0.0, 0.0, 0.0, 0.0)), ""),
        ("SunDir", g.vector4("SunDir", (0.4, 0.4, 0.8, 0.0)), ""),
        ("SunColor", g.vector4("SunColor", (1.0, 0.96, 0.9, 1.0)), ""),
        ("SkyTint", g.vector4("SkyTint", (0.55, 0.68, 0.88, 1.0)), ""),
        ("ReflTint", g.vector4("ReflTint", (1.0, 1.0, 1.0, 1.0)), ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
    ] + fog_inputs(g)
    c = g.custom(H3_WATER_CODE, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                 description="Halo 3 rmw water")
    mel.connect_material_property(g.to_screen(g.mask(c, r=True, g=True, b=True)), "",
                                  unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(g.mask(c, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


def build_water_background(defaults):
    m = fresh(ROOT, "M_CE_WaterBackground", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    set_blend(m, unreal.BlendMode.BLEND_MODULATE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    clamped = g.custom("return saturate(UV);", [("UV", g.uv(0), "")], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
                       description="CE water base uv")
    base = g.texture("Base", defaults["T_CE_White"], clamped)
    inputs = [("Base", base, "RGBA"), ("Flags", g.scalar("WaterFlags", 0.0), "")] + fog_inputs(g)
    c = g.custom(WATER_BACKGROUND_CODE, inputs, description="CE water background")
    multiply_by(g, c)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# shader_transparent_glass (docs/ce_map_conversion.md, "Glass"): three passes
# in CE's order, each a master of its own on a copy of the surface
# (merge_ce_scene.py `with_passes`):
# - tint (M_CE_GlassTint, multiply): the frame times background tint map x
#   tint colour, when either is set;
# - reflection (M_CE_GlassReflection, add): the cube map along the eye
#   reflected about the bump normal (bumped cube map) or the vertex normal
#   (flat; also a bumped type with no bump map or with "bump map is specular
#   mask"), lerp(c^8, c, tint) x brightness, tint and brightness between
#   parallel and perpendicular by x^2, x the normal against the camera's
#   forward vector; times the bump map's colour with "bump map is specular
#   mask";
# - diffuse (M_CE_GlassDiffuse, alpha blend): 2 x diffuse x detail x the
#   surface's light (its lightmap), alpha diffuse.a x detail.a.
# Fog fades each towards its blend's neutral value, as CE's per-vertex fade
# does. Flag bit 2 (two-sided) is a master variant.
GLASS_TINT_CODE = r"""
float3 k = Tint.rgb * TintColor.rgb;
k = lerp(k, 1.0.xxx, FogAmount);
float3 lo = k / 12.92;
float3 hi = pow((k + 0.055) / 1.055, 2.4);
return lerp(hi, lo, step(k, 0.04045));
"""

GLASS_DIRECTION_CODE = r"""
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float3 N = Type < 0.5 ? normalize(BumpN) : normalize(VertexN);
float3 R = 2.0 * dot(N, E) * N - E;
return float3(R.x, -R.y, R.z);
"""

GLASS_REFLECTION_CODE = r"""
float3 N = Type < 0.5 ? normalize(BumpN) : normalize(VertexN);
float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));
float x = abs(dot(N, E));
x *= x;
float3 tint = lerp(ParaTint.rgb, PerpTint.rgb, x);
float bright = lerp(ParaBrightness, PerpBrightness, x);
float3 c = Cube.rgb;
float3 c8 = c * c; c8 *= c8; c8 *= c8;
float3 frame = lerp(c8, c, tint) * bright;
// A Halo 3 level cube, weighted by the light page (display values multiply
// as the linear ones do).
if (ReflectionLit > 0.5) frame *= Lightmap.rgb * LightmapGain;
if ((int)Flags & 8) frame *= Bump.rgb;
frame *= 1.0 - FogAmount;
frame = max(frame, 0.0) / DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return lerp(hi, lo, step(frame, 0.04045)) * Exposure;
"""

GLASS_DIFFUSE_CODE = r"""
float3 light = HasLightmap > 0.5 ? Lightmap.rgb * LightmapGain : 1.0.xxx;
float3 frame = saturate(2.0 * Diffuse.rgb * Detail.rgb * light);
float alpha = Diffuse.a * Detail.a;
if (HasSelfIllum > 0.5)
{
    frame = saturate(frame + SelfIllum.rgb);
    alpha = max(alpha, SelfIllum.a);
}
alpha *= 1.0 - FogAmount;
frame = frame / DisplayGain;
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return float4(lerp(hi, lo, step(frame, 0.04045)) * Exposure, alpha);
"""


def glass_material(name, blend, two_sided):
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    set_blend(m, blend)
    m.set_editor_property("two_sided", two_sided)
    m.set_editor_property("used_with_static_lighting", False)
    return m, Graph(m)


def build_glass(defaults, two_sided):
    side = "TwoSided" if two_sided else ""
    white, grey, flat = defaults["T_CE_White"], defaults["T_CE_Grey"], defaults["T_CE_Flat"]

    m, g = glass_material(f"M_CE_GlassTint{side}", unreal.BlendMode.BLEND_MODULATE, two_sided)
    tint = g.texture("TintMap", white, g.uv(0, "TintScale"))
    c = g.custom(GLASS_TINT_CODE, [("Tint", tint, "RGBA"), ("TintColor", g.vector("TintColor"), "")] + fog_inputs(g),
                 description="CE glass tint")
    multiply_by(g, c)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)

    m, g = glass_material(f"M_CE_GlassReflection{side}", unreal.BlendMode.BLEND_ADDITIVE, two_sided)
    bump = g.texture("Bump", flat, g.uv(0, "BumpScale"))
    flags = g.scalar("GlassFlags", 0.0)
    bump_n = g.custom(NORMAL_CODE, [("Bump", bump, "RGBA"), ("HasBump", g.scalar("HasBump", 0.0), ""),
                                    ("BumpIsSpecMask", g.node(unreal.MaterialExpressionConstant, x=-1900, r=0.0), "")],
                      description="CE bump normal")
    bump_w = g.node(unreal.MaterialExpressionTransform, x=-800,
                    transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_TANGENT,
                    transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_WORLD)
    link(bump_n, "", bump_w, "")
    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    vertex_n = g.node(unreal.MaterialExpressionVertexNormalWS)
    rtype = g.scalar("ReflectionType", 1.0)
    direction = g.custom(GLASS_DIRECTION_CODE, [("Cam", cam, ""), ("BumpN", bump_w, ""), ("VertexN", vertex_n, ""),
                                                ("Type", rtype, "")], description="CE glass reflection vector")
    cube = g.cube("ReflectionCube", defaults["T_CE_BlackCube"], direction)
    lightmap = g.texture("Lightmap", white, g.uv(1))
    inputs = [("Cam", cam, ""), ("Cube", cube, "RGB"), ("Bump", bump, "RGBA"), ("BumpN", bump_w, ""), ("VertexN", vertex_n, ""),
              ("Type", rtype, ""), ("Flags", flags, ""),
              ("Lightmap", lightmap, "RGBA"), ("ReflectionLit", g.scalar("ReflectionLit", 0.0), ""),
              ("LightmapGain", g.scalar("LightmapGain", 1.0), ""),
              ("PerpBrightness", g.scalar("PerpBrightness", 0.0), ""),
              ("ParaBrightness", g.scalar("ParaBrightness", 0.0), ""),
              ("PerpTint", g.vector("PerpTint"), ""), ("ParaTint", g.vector("ParaTint"), ""),
              ("Exposure", g.scalar("Exposure", 1.0), ""),
              ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), "")] + fog_inputs(g)
    c = g.custom(GLASS_REFLECTION_CODE, inputs, description="CE glass reflection")
    mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)

    m, g = glass_material(f"M_CE_GlassDiffuse{side}", unreal.BlendMode.BLEND_TRANSLUCENT, two_sided)
    diffuse = g.texture("Diffuse", white, g.uv(0, "DiffuseScale"))
    detail = g.texture("Detail", grey, g.uv(0, "DetailScale"))
    self_illum = g.texture("SelfIllum", white, g.uv(0, "SelfIllumScale"))
    lightmap = g.texture("Lightmap", white, g.uv(1))
    inputs = [("Diffuse", diffuse, "RGBA"), ("Detail", detail, "RGBA"), ("SelfIllum", self_illum, "RGBA"),
              ("HasSelfIllum", g.scalar("HasSelfIllum", 0.0), ""), ("Lightmap", lightmap, "RGBA"),
              ("HasLightmap", g.scalar("HasLightmap", 0.0), ""),
              ("Exposure", g.scalar("Exposure", 1.0), ""),
              ("LightmapGain", g.scalar("LightmapGain", 1.0), ""),
              ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), "")] + fog_inputs(g)
    c = g.custom(GLASS_DIFFUSE_CODE, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                 description="CE glass diffuse")
    mel.connect_material_property(g.to_screen(g.mask(c, r=True, g=True, b=True)), "",
                                  unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(g.mask(c, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


REACH_GLASS_CODE = r"""
float4 maps[3] = { M0, M1, M2 };
float4 cur = saturate(maps[0]);
int count = min((int)StageCount, 3);
[unroll] for (int i = 0; i < 2; ++i)
{
    if (i + 1 >= count) break;
    float4 nxt = saturate(maps[i + 1]);
    float cf = Fn[i], af = AFn[i];
    float3 c = cf < 0.5 ? cur.rgb : cf < 1.5 ? nxt.rgb : cf < 2.5 ? cur.rgb * nxt.rgb : cf < 3.5 ? 2.0 * cur.rgb * nxt.rgb
        : cf < 4.5 ? cur.rgb + nxt.rgb : cf < 5.5 ? nxt.rgb + 2.0 * cur.rgb - 1.0 : cf < 6.5 ? cur.rgb + 2.0 * nxt.rgb - 1.0
        : cf < 7.5 ? nxt.rgb - cur.rgb : cf < 8.5 ? cur.rgb - nxt.rgb : cf < 9.5 ? lerp(cur.rgb, nxt.rgb, cur.a)
        : cf < 10.5 ? lerp(nxt.rgb, cur.rgb, cur.a) : cf < 11.5 ? lerp(cur.rgb, nxt.rgb, nxt.a) : lerp(nxt.rgb, cur.rgb, nxt.a);
    float a = af < 0.5 ? cur.a : af < 1.5 ? nxt.a : af < 2.5 ? cur.a * nxt.a : af < 3.5 ? 2.0 * cur.a * nxt.a
        : af < 4.5 ? cur.a + nxt.a : af < 5.5 ? nxt.a + 2.0 * cur.a - 1.0 : af < 6.5 ? cur.a + 2.0 * nxt.a - 1.0
        : af < 7.5 ? nxt.a - cur.a : af < 8.5 ? cur.a - nxt.a : af < 9.5 ? lerp(cur.a, nxt.a, cur.a)
        : af < 10.5 ? lerp(nxt.a, cur.a, cur.a) : af < 11.5 ? lerp(cur.a, nxt.a, nxt.a) : lerp(nxt.a, cur.a, nxt.a);
    cur = saturate(float4(c, a));
}
float3 N = normalize(WorldN);
float3 E = normalize(Cam);
float fres = pow(1.0 - saturate(abs(dot(N, E))), max(FresnelPower, 0.25));
float refl_w = lerp(ReflPerp, ReflPara, fres);
float3 frame = cur.rgb * Tint.rgb + Cube.rgb * refl_w;
float alpha = cur.a;
if (FadeMode > 0.5) alpha = saturate(alpha + refl_w * (1.0 - alpha));
frame = lerp(frame, FogColor.rgb, FogAmount);
frame = max(frame, 0.0) / max(DisplayGain, 1e-4);
float3 lo = frame / 12.92;
float3 hi = pow((frame + 0.055) / 1.055, 2.4);
return float4(lerp(hi, lo, step(frame, 0.04045)) * Exposure, saturate(alpha));
"""


def build_reach_glass(defaults):
    """M_CE_ReachGlass: Reach `rmgl` translucent glass with bump refraction,
    stage tint/detail blending, Fresnel cube reflection, and Exposure."""
    m = fresh(ROOT, "M_CE_ReachGlass", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    set_blend(m, unreal.BlendMode.BLEND_TRANSLUCENT)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    bump = g.texture("Bump", defaults["T_CE_Flat"], g.uv(0, "BumpScale"))
    refract = g.scalar("RefractionScale", 0.02)
    ruv = g.custom(
        "return UV + (Bump.rg * 2.0 - 1.0) * Scale;",
        [("UV", uv0, ""), ("Bump", bump, "RGBA"), ("Scale", refract, "")],
        output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
        description="Reach glass refracted uv",
    )
    samples = []
    for i in range(3):
        suv = g.custom(
            "return UV * X.xy + X.zw;",
            [("UV", ruv, ""), ("X", g.vector4(f"Stage{i}Xform", (1, 1, 0, 0)), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT2,
            description=f"Reach glass stage {i} uv",
        )
        samples.append(g.texture(f"Map{i}", defaults["T_CE_White"], suv))
    has_bump = g.node(unreal.MaterialExpressionConstant, x=-1900, r=1.0)
    no_mask = g.node(unreal.MaterialExpressionConstant, x=-1900, r=0.0)
    bump_n = g.custom(
        NORMAL_CODE,
        [("Bump", bump, "RGBA"), ("HasBump", has_bump, ""), ("BumpIsSpecMask", no_mask, "")],
        description="Reach glass bump normal",
    )
    bump_w = g.node(
        unreal.MaterialExpressionTransform,
        x=-800,
        transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_TANGENT,
        transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_WORLD,
    )
    link(bump_n, "", bump_w, "")
    cam = g.node(unreal.MaterialExpressionCameraVectorWS)
    direction = g.custom(
        "float3 E = Cam * rsqrt(max(dot(Cam, Cam), 1e-8));\n"
        "float3 N = normalize(BumpN);\n"
        "float3 R = 2.0 * dot(N, E) * N - E;\n"
        "return float3(R.x, -R.y, R.z);\n",
        [("Cam", cam, ""), ("BumpN", bump_w, "")],
        description="Reach glass reflection vector",
    )
    cube = g.cube("ReflectionCube", defaults["T_CE_BlackCube"], direction)
    inputs = [(f"M{i}", s, "RGBA") for i, s in enumerate(samples)] + [
        ("Fn", g.vector4("StageColorFunctions", (0, 0, 0, 0)), ""),
        ("AFn", g.vector4("StageAlphaFunctions", (0, 0, 0, 0)), ""),
        ("StageCount", g.scalar("StageCount", 1.0), ""),
        ("Tint", g.vector("Tint", (1.0, 1.0, 1.0, 1.0)), ""),
        ("FadeMode", g.scalar("FadeMode", 1.0), ""),
        ("FresnelPower", g.scalar("FresnelPower", 3.0), ""),
        ("ReflPerp", g.scalar("ReflPerp", 0.25), ""),
        ("ReflPara", g.scalar("ReflPara", 1.0), ""),
        ("Cube", cube, "RGBA"),
        ("WorldN", bump_w, ""),
        ("Cam", cam, ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""),
    ] + fog_inputs(g)
    c = g.custom(REACH_GLASS_CODE, inputs, output=unreal.CustomMaterialOutputType.CMOT_FLOAT4,
                 description="Reach glass")
    mel.connect_material_property(g.to_screen(g.mask(c, r=True, g=True, b=True)), "",
                                  unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(g.mask(c, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A CE lens flare (a light's glow, e.g. a base beacon's): the flare bitmap
# drawn facing the camera, added into the frame. The loader puts it on
# /Engine/BasicShapes/Sphere at the light's marker, scaled to the flare's
# radius: each pixel of the sphere takes the flare texel at its offset from
# the centre across the view direction, over the sphere's radius, so the
# sprite reads the same from every side while walls still hide it.
FLARE_UV_CODE = """
float3 right = normalize(cross(float3(0, 0, 1), V));
float3 up = cross(V, right);
float2 uv = float2(dot(D, right), -dot(D, up)) / max(Radius, 0.001);
return uv * 0.5 / max(Shape.xy, 0.0001) + 0.5;
"""

# The view depth at the emitter is shared by every pixel in the glow.
# Computing it in the material gives split-screen views their own fade.
FLARE_FADE_CODE = """
if (any(Shape.xy < 1.0) && (any(UV < 0.0) || any(UV > 1.0))) return 0.0;
if (Shape.z == Shape.w) return 1.0;
float depth = dot(ToEmitter, View.ViewForward);
return saturate((Shape.w - depth) / (Shape.w - Shape.z));
"""


def build_flare(defaults):
    m = fresh(ROOT, "M_CE_Flare", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    world = g.node(unreal.MaterialExpressionWorldPosition, x=-2200)
    centre = g.node(unreal.MaterialExpressionObjectPositionWS, x=-2200)
    d = g.node(unreal.MaterialExpressionSubtract, x=-2000)
    link(world, "", d, "A")
    link(centre, "", d, "B")
    # The direction to the camera gives the sprite's right and up (it only
    # degenerates looking straight down on a flare).
    view = g.node(unreal.MaterialExpressionCameraVectorWS, x=-2000)
    radius = g.node(unreal.MaterialExpressionObjectRadius, x=-2000)
    shape = g.vector4("FlareShape", (1.0, 1.0, 0.0, 0.0))
    uv = g.custom(FLARE_UV_CODE, [("D", d, ""), ("V", view, ""), ("Radius", radius, ""), ("Shape", shape, "")],
                  output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="CE flare uv")
    to_emitter = g.node(unreal.MaterialExpressionSubtract, x=-1600)
    link(centre, "", to_emitter, "A")
    link(g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), "", to_emitter, "B")
    fade = g.custom(FLARE_FADE_CODE, [("ToEmitter", to_emitter, ""), ("Shape", shape, ""), ("UV", uv, "")],
                    output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="Flare distance and aspect")
    tex = g.texture("Flare", defaults["T_CE_White"], uv)
    tint = g.vector("Tint")
    gain = g.scalar("Brightness", DISPLAY_GAIN)
    # `Pulse` (function, period s, phase s): the light's object function
    # (a beacon's 1 s cosine), CE's WAVE on the material's own clock. The
    # loader set Brightness from Lua 25 times a second for every flare
    # (MJOLNIRLevelLoader updatePulses); function 0 (the default) is CE's
    # "one", a steady flare.
    pulse = g.custom(WAVE + "float k = CE_WAVE(Pulse.x, CE_PHASE(Pulse, Time));" + WAVE_END + "return k;",
                     [("Pulse", g.vector("Pulse", (0.0, 1.0, 0.0, 0.0)), ""),
                      ("Time", g.node(unreal.MaterialExpressionTime, x=-2000), "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="CE flare pulse")
    pulsed = g.node(unreal.MaterialExpressionMultiply, x=-300)
    link(gain, "", pulsed, "A")
    link(pulse, "", pulsed, "B")
    gain = g.node(unreal.MaterialExpressionMultiply, x=-200)
    link(pulsed, "", gain, "A")
    link(fade, "", gain, "B")
    rgb = g.mask(tex, r=True, g=True, b=True)
    mul = g.node(unreal.MaterialExpressionMultiply, x=-300)
    link(rgb, "", mul, "A")
    link(tint, "", mul, "B")
    out = g.node(unreal.MaterialExpressionMultiply, x=-150)
    link(mul, "", out, "A")
    link(gain, "", out, "B")
    # H2 pictures and tint are display colours. Exposure hid even the
    # centre of District's red beacons. Keep older flares in scene units.
    display = g.scalar("FlareDisplay", 0.0)
    linear = g.custom("if (Display < 0.5) return Glow;\n"
                      "float3 frame = max(Glow, 0.0); float DisplayGain = 1, Exposure = 1;\n" + SRGB_TO_LINEAR,
                      [("Display", display, ""), ("Glow", out, "")], description="Flare display colour")
    mel.connect_material_property(g.to_screen(linear, cancel=display), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A sky light is a direction. Project it separately in each player's
# viewport. Every reflection samples visibility at the light, including
# those on the other side of the screen centre.
H2_SUN_PROJECTION = r"""
float ahead = dot(Source, View.ViewForward);
float2 ray = float2(dot(Source, View.ViewRight), dot(Source, View.ViewUp)) / max(ahead, 0.0001);
float2 sunUV = 0.5 + ray * float2(0.5 * View.ViewToClip[0][0], -0.5 * View.ViewToClip[1][1]);
"""

H2_SUN_OFFSET = H2_SUN_PROJECTION + r"""
if (ahead <= 0.0 || any(sunUV < 0.0) || any(sunUV > 1.0))
    return ToCamera - 1000.0 * View.ViewForward;
float2 sprite = ray * Shape.z + (UV - 0.5) * float2(2.0, -2.0) * Shape.xy;
return ToCamera + 1000.0 * (View.ViewForward + sprite.x * View.ViewRight + sprite.y * View.ViewUp);
"""


def build_h2_sun_flare(default_texture, folder=ROOT):
    m = fresh(folder, "M_H2_SunFlare", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    m.set_editor_property("use_translucency_vertex_fog", False)
    m.set_editor_property("disable_depth_test", True)
    g = Graph(m)
    # Subtract positions before the custom node to retain world precision.
    delta = g.node(unreal.MaterialExpressionSubtract, x=-1700)
    link(g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), "", delta, "A")
    link(g.node(unreal.MaterialExpressionWorldPosition, x=-2000), "", delta, "B")
    source = g.vector("SourceDirection", (0.0, 0.0, 1.0, 0.0))
    uv = g.uv(0)
    offset = g.custom(H2_SUN_OFFSET, [
        ("ToCamera", delta, ""), ("Source", source, ""), ("UV", uv, ""),
        ("Shape", g.vector("FlareShape", (1.0, 1.0, 1.0, 0.0)), ""),
    ], description="Project a reflection along the sun axis")
    if not unreal.MjolnirUIBuilderLibrary.connect_world_position_offset(m, offset, ""):
        raise RuntimeError("sun flare: cannot connect world position offset")
    at = g.custom(H2_SUN_PROJECTION + "return saturate(sunUV);", [("Source", source, "")],
                  output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="Sun in this viewport")
    depth = g.node(unreal.MaterialExpressionSceneDepth, x=-400,
                   input_mode=unreal.MaterialSceneAttributeInputMode.COORDINATES)
    link(at, "", depth, "")
    tex = g.texture("Flare", default_texture, uv)
    # Converted skies start 3 km out. A nearer opaque surface at the
    # source hides the entire chain, even over a clear patch of sky.
    linear = g.custom("float3 frame = max(0.0, Picture.rgb * Tint * Brightness) * step(100000.0, Depth);\n"
                      "float DisplayGain = 1, Exposure = 1;\n" + SRGB_TO_LINEAR,
                      [("Picture", tex, ""), ("Tint", g.vector("Tint"), ""),
                       ("Brightness", g.scalar("Brightness", 1.0), ""), ("Depth", depth, "")],
                      description="Visible sun reflection in display colour")
    mel.connect_material_property(g.to_screen(linear), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# What chunk 988 (the CE runtime pack's container) holds: the masters and the
# shared textures (CE), the event sounds (Sounds), and maps converted before
# per-map chunks (Levels). Each is labelled on its own: a label at
# /Game/MJOLNIR also claimed every /Game/MJOLNIR/Maps/<CODE>, whose own label
# (build_ce_level.py) did not keep its map out, so 988 carried every map a
# second time (214 MB, 2026-10-01).
LABELLED = ("CE", "Sounds", "Levels")


def build_label():
    if eal.does_asset_exist("/Game/MJOLNIR/PAL_MJOLNIR"):
        eal.delete_asset("/Game/MJOLNIR/PAL_MJOLNIR")
    folders = [ROOT.rsplit("/", 1)[-1]] if TRIAL_ROOT else LABELLED
    for folder in folders:
        label = fresh(f"/Game/MJOLNIR/{folder}", f"PAL_MJOLNIR_{folder}", unreal.PrimaryAssetLabel,
                      unreal.DataAssetFactory())
        rules = label.get_editor_property("rules")
        rules.set_editor_property("chunk_id", CHUNK)
        rules.set_editor_property("apply_recursively", True)
        rules.set_editor_property("cook_rule", unreal.PrimaryAssetCookRule.ALWAYS_COOK)
        label.set_editor_property("rules", rules)
        label.set_editor_property("label_assets_in_my_directory", True)
        eal.save_loaded_asset(label)


if not LIBRARY_ONLY:
    build_label()
    defaults = build_defaults()
    if eal.does_asset_exist(f"{ROOT}/MPC_CE"):
        eal.delete_asset(f"{ROOT}/MPC_CE")
    build_environment("M_CE_Environment", False, defaults)
    build_environment("M_CE_EnvironmentMasked", True, defaults)
    build_environment("M_CE_EnvironmentMaskedTwoSided", True, defaults, two_sided=True)
    # shader_model's two-sided flag on an opaque (not alpha-tested) model.
    build_environment("M_CE_EnvironmentTwoSided", False, defaults, two_sided=True)
    # Halo 3's terrain shader: four blended materials.
    build_environment("M_CE_EnvironmentTerrain", False, defaults, terrain=True)
    build_sun_light(defaults)
    build_linear_copy(defaults)

LAND_PBR_CODE = r"""
// The ground as Campaign Evolved's B30 draws it: the game's Megascans
// surfaces, lit by Unreal (no CE lightmap). Layers: the flat sand, rippled
// sand in a band above the sea, ground grass where CE's base map says grass
// (its alpha: 1 sand, 0 grass), the wet edge of the sea. Each surface is
// read twice, the second turned and scaled, and the two blended by a slow
// noise so no tile repeats. Footprints (FootRT) shade as dents: their slope
// bends the normal, their depth occludes.
#define LP_HASH(p) frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453)
#define LP_NOISE(p) lerp(lerp(LP_HASH(floor(p)), LP_HASH(floor(p) + float2(1, 0)), smoothstep(0, 1, frac(p).x)), \
    lerp(LP_HASH(floor(p) + float2(0, 1)), LP_HASH(floor(p) + float2(1, 1)), smoothstep(0, 1, frac(p).x)), smoothstep(0, 1, frac(p).y))
#define LP_ROT(uv, k) (float2((uv).x * 0.8 - (uv).y * 0.6, (uv).x * 0.6 + (uv).y * 0.8) * (k) + 0.31)
#define LP_NRM(T, S, a, b, w) (lerp(Texture2DSample(T, S, a).rg, Texture2DSample(T, S, b).rg, w) * 2.0 - 1.0)

// Alpine2 only: three randomly offset/quarter-turned tiles at triangle-grid
// vertices. Cubic barycentrics meet continuously on edges. Explicit gradients
// come from unjittered UVs, never the discontinuous hash/vertex selection.
struct LPStochastic
{
    static float2 turn(float2 p, int r)
    {
        if (r == 1) return float2(-p.y, p.x);
        if (r == 2) return -p;
        if (r == 3) return float2(p.y, -p.x);
        return p;
    }
    static float4 tileBlend(Texture2D tex, SamplerState smp, float2 uv, float2 gx, float2 gy, bool normalMap)
    {
        float2 base = floor(uv), f = frac(uv);
        bool upper = f.x + f.y > 1.0;
        float2 v0 = base + (upper ? 1.0.xx : 0.0.xx);
        float2 v1 = base + float2(1, 0), v2 = base + float2(0, 1);
        float3 weights = upper ? float3(f.x+f.y-1.0, 1.0-f.y, 1.0-f.x)
                               : float3(1.0-f.x-f.y, f.x, f.y);
        weights = weights*weights*weights;
        weights /= max(dot(weights, 1.0.xxx), 1e-6);
        float4 result = 0.0;
        // A biased mip-average must not rotate into a new geometric tilt in
        // each tile. Remove that DC slope; fade sub-pixel perturbations using
        // the unjittered footprint, while preserving the actual vertex normal.
        float normalDetail = 1.0-smoothstep(.08,.45,max(length(gx),length(gy)));
        [branch] if(normalMap && normalDetail<=0.0) return float4(0,0,1,1);
        float2 meanNormal = normalMap ? Texture2DSampleLevel(tex,smp,.5.xx,13).rg*2.0-1.0 : 0.0.xx;
        [unroll] for (int i=0; i<3; ++i)
        {
            float2 vertex = i == 0 ? v0 : (i == 1 ? v1 : v2);
            float2 hash = frac(sin(float2(dot(vertex, float2(127.1,311.7)),
                                         dot(vertex, float2(269.5,183.3))))*43758.5453);
            int rotation = (int)floor(hash.x*4.0);
            float4 value = Texture2DSampleGrad(tex, smp, turn(uv, rotation)+hash,
                                                turn(gx, rotation), turn(gy, rotation));
            if (normalMap) value.rg = turn(value.rg*2.0-1.0-meanNormal, (4-rotation)%4)*normalDetail;
            result += value*weights[i];
        }
        return result;
    }
    static float3 rockColour(Texture2D tex, SamplerState smp, float2 uv, float2 gx, float2 gy)
    {
        // Coherent fractures at23m survive the aerial view; the6.5m scan
        // still supplies nearby grain. Once finer grain is subpixel use its
        // real mean, not an aliased triangle-grid blend of mip averages.
        float footprint=max(length(gx),length(gy));
        float3 fine=Texture2DSampleLevel(tex,smp,.5.xx,13).rgb;
        [branch] if(footprint<.28)
            fine=tileBlend(tex,smp,uv,gx,gy,false).rgb;
        float3 broad=tileBlend(tex,smp,uv*.28+17.3,gx*.28,gy*.28,false).rgb;
        float3 average=Texture2DSampleLevel(tex,smp,.5.xx,13).rgb;
        return fine*clamp(broad/max(average,1e-3),.45,1.70);
    }
};

// The deformation map's centre from the game's globals (FootFromMPC).
if (FootFromMpc > 0.5) FootRect.xy = FootMpc.xy;
float2 luv = (W.xy - LandRect.xy) / LandRect.zw;
// The landscape reads the bakes over its rectangle; the terrain mesh
// (MeshUV) its own base map and lightmap page by its own UVs, which hold the
// right layer where a plateau overhangs the beach (the bakes hold the lower).
float4 ce = Texture2DSample(Base, BaseSampler, MeshUV > 0.5 ? TC0 : luv);
// Explicit Alpine mode2 stores terrain-derived rock/snow/soil in Base RGB;
// alpha still carries the unchanged road mask. Never interpret these masks
// as CE colour/green vegetation. Mode0/1 retain their previous format.
float3 geology = ce.rgb;
if (Alpine.w > 1.5) ce.rgb = 0.533.xxx;
float4 ecology = float4(.35,0,0,.25);
float4 surfaceDetail = 0.0;
if (Alpine.w > 1.5 && EcologyInfo.x > .5)
    ecology = Texture2DSample(Ecology,EcologySampler,luv);
if (Alpine.w > 1.5 && SurfaceDataInfo.x > .5)
    surfaceDetail = Texture2DSample(SurfaceData,SurfaceDataSampler,luv);
// Ice (Ice: darkness from, to, flattening, strength; off at 0): where CE's
// base map is painted dark, as Ice Fields' frozen pond is (a blue-black
// shape with feathered edges on its snow), glassy ice in IceColor (tint,
// roughness), feathered as CE painted it. Taken before plain sand greys
// the colour out.
float ice = Ice.w > 0.0 ? smoothstep(Ice.x, Ice.y, 1.0 - dot(ce.rgb, float3(0.299, 0.587, 0.114))) * Ice.w : 0.0;
if (Plain > 0.5) ce = float4(0.533, 0.533, 0.533, 1.0); // plain sand, no tint
float cellNoise = LP_NOISE(W.xy / max(Tiles.w, 1.0));
float w = smoothstep(0.25, 0.75, cellNoise);

// Layer weights.
float grass = smoothstep(Mix.x, Mix.y, 1.0 - ce.a + (LP_NOISE(W.xy / 180.0) - 0.5) * 0.25);
// Ground CE paints green is grass too, whatever its alpha says (Death
// Island's mossy boulder top, its banks): green over red and blue, as
// scatter_foliage.py's "green" rule reads the base map.
grass = max(grass, smoothstep(0.03, 0.10, ce.g - max(ce.r, ce.b)));
// Banks are grass (Slope: normal z where grass starts, where it is all
// grass, strength): CE's base map split a steep bank into sand and grass
// stripes, smeared down the slope by the world mapping; the original drew
// it green, and sand does not lie on a 45 degree bank.
// The normal's z wanders by a two-scale noise (metres, then a hand
// across): the landscape's normal is linear over each 1 m triangle, so a
// plain threshold cut the bank's grass along triangle edges in a sawtooth
// (Blood Gulch, 2026-10-12).
float rag2 = LP_NOISE(W.xy / 160.0 + 1.7) * 0.65 + LP_NOISE(W.xy / 45.0 + 6.2) * 0.35 - 0.5;
float bankZ = normalize(Nw).z + rag2 * 0.14;
grass = max(grass, smoothstep(Slope.x, Slope.y, bankZ) * Slope.z);
if (Alpine.w > 1.5 && EcologyInfo.x > .5)
{
    // Irregular shoulders stay inside the existing feather; this never
    // repaints Base alpha or narrows the native road/vehicle geometry.
    float shoulder = ce.a*(1.0-ce.a)*4.0;
    float breakup = LP_NOISE(W.xy/650.0+7.3)*.6 + LP_NOISE(W.xy/180.0+21.7)*.4;
    grass = saturate(grass + (breakup-.5)*shoulder*.65);
    float soilOpening = smoothstep(.13,.43,ecology.b);
    float litterOpening = smoothstep(.40,.88,ecology.g)*.18;
    grass *= 1.0-max(soilOpening*.85,litterOpening);
}
// Alpine meadow/soil patches have a persistent world-space shape at every
// viewing distance. They only wear through existing grass, so painted roads
// and aprons remain clear. Warped 25..95 m patches avoid a regular noise grid.
float alpinePatch = 0.5;
float2 alpineWarp = 0.0;
if (Alpine.w > 0.0)
{
    float2 patchWarp = float2(LP_NOISE(W.xy / 13000.0 + 7.1),
                             LP_NOISE(W.xy / 13000.0 + 31.7)) - 0.5;
    float2 patchPos = W.xy + patchWarp * 5500.0;
    alpinePatch = LP_NOISE(patchPos / 9500.0 + 13.7) * 0.65
                + LP_NOISE(patchPos / 2500.0 + 31.2) * 0.35;
    if (Alpine.w > 1.5)
    {
        alpinePatch = saturate(alpinePatch - geology.b * 0.35);
        grass *= 1.0 - geology.b * 0.8;
    }
    else grass *= 1.0 - smoothstep(0.48, 0.76, 1.0 - alpinePatch) * 0.72;
    // Under one metre of slow UV distortion breaks the repeating path
    // stones without moving footprints, world geometry or the road mask.
    alpineWarp = (float2(LP_NOISE(W.xy / 1700.0 + 3.1),
                        LP_NOISE(W.xy / 1700.0 + 27.6)) - 0.5) * 180.0;
}
float h = W.z - Sea.x; // cm over the sea
float hasSea = Sea.w > 0.5 ? 1.0 : 0.0;
float rtop = Sea.y * (0.75 + 0.5 * LP_NOISE(W.xy / 900.0 + 3.1));
float ripple = hasSea * (1.0 - grass) * (1.0 - smoothstep(rtop * 0.7, rtop, h));
float wet = hasSea * (1.0 - smoothstep(0.0, Sea.z, h));
// Inland the sand turns to earth (Inland: from, to cm over the sea, ragged
// cm, strength): a beach is sand by the water and packed dirt up the hill;
// a map with no sea (Blood Gulch) is earth throughout. The edge is ragged by
// a noise metres across, so the change wanders as a real one does.
float inland = 0.0;
if (Inland.w > 0.0)
{
    float wander = (LP_NOISE(W.xy / 1100.0 + 2.7) * 0.7 + LP_NOISE(W.xy / 260.0 + 8.3) * 0.3 - 0.5) * Inland.z;
    inland = (hasSea > 0.5 ? smoothstep(Inland.x, Inland.y, h + wander) : 1.0) * Inland.w * (1.0 - ripple);
}

// Depth (Par: sand depth cm, footprint depth cm, fade distance cm, steps):
// the sand's and the ripples' displacement maps and the footprints as one
// height field, the view ray marched down through it (parallax occlusion),
// so ripples and prints stand in relief at a low angle. In world XY, the
// landscape's tangent frame; near the camera only.
float2 P = W.xy;
PDO = 0.0;
float parD = (Par.x + Par.y) * (1.0 - grass) * (1.0 - smoothstep(Par.z * 0.5, Par.z, length(Cam - W)))
            * (1.0 - 0.7 * inland) // packed earth stands in less relief than sand
            * (1.0 - Ice.z * ice); // ice is a sheet, not drifts
if (parD > 0.05 && Par.w >= 1.0)
{
    float3 V = normalize(Cam - W);
    float2 ray = -V.xy / max(V.z, 0.2) * parD; // xy travel down the whole depth
    float2 s0 = W.xy / max(Tiles.x, 1.0), s1 = LP_ROT(s0, 0.43);
    float2 r0 = W.xy / max(Tiles.y, 1.0), r1 = LP_ROT(r0, 0.61);
    float2 s0x = ddx(s0), s0y = ddy(s0), s1x = ddx(s1), s1y = ddy(s1);
    float2 r0x = ddx(r0), r0y = ddy(r0), r1x = ddx(r1), r1y = ddy(r1);
    // Prints only on ground that faces up (FOOT_UP): the print map is by
    // world xy, and Ice Fields' cave ceilings took the prints of the floor
    // under them (2026-10-13).
    float footOn = Foot.x > 0.0 ? smoothstep(0.35, 0.6, normalize(Nw).z) : 0.0;
    // The prints softened (four taps 2.5 texels out): the game's boot map has
    // a sharp outline, which the ray stood up as a wall; B30's sink in from
    // a soft edge.
    float2 fb = Foot.z * 2.5;
    #define LP_FOOT(f) (0.25 * (Texture2DSampleLevel(FootRT, FootRTSampler, (f) + fb, 0).r + Texture2DSampleLevel(FootRT, FootRTSampler, (f) - fb, 0).r + Texture2DSampleLevel(FootRT, FootRTSampler, (f) + float2(fb.x, -fb.y), 0).r + Texture2DSampleLevel(FootRT, FootRTSampler, (f) + float2(-fb.x, fb.y), 0).r))
    #define LP_H(q) ((lerp(lerp(Texture2DSampleGrad(SandO, SandOSampler, s0 + (q) / max(Tiles.x, 1.0), s0x, s0y).b,         Texture2DSampleGrad(SandO, SandOSampler, s1 + LP_ROT((q) / max(Tiles.x, 1.0), 0.43) - 0.31, s1x, s1y).b, w),         lerp(Texture2DSampleGrad(RipO, RipOSampler, r0 + (q) / max(Tiles.y, 1.0), r0x, r0y).b,         Texture2DSampleGrad(RipO, RipOSampler, r1 + LP_ROT((q) / max(Tiles.y, 1.0), 0.61) - 0.31, r1x, r1y).b, w), ripple) * Par.x         + (1.0 - footOn * LP_FOOT((W.xy + (q) - FootRect.xy) / FootRect.zw + 0.5)) * Par.y)         / max(Par.x + Par.y, 1e-3))
    int steps = (int)min(Par.w, 32.0);
    float layer = 1.0 / steps;
    float cur = 1.0, hgt = LP_H(float2(0.0, 0.0)), prevH = hgt, prevC = 1.0;
    float2 off = 0.0;
    [loop] for (int i = 0; i < steps && hgt < cur; i++)
    {
        prevH = hgt; prevC = cur;
        cur -= layer;
        off = ray * (1.0 - cur);
        hgt = LP_H(off);
    }
    // Between the last two steps, where the ray met the surface.
    float a = prevC - prevH, b = cur - hgt;
    float t = saturate(a / max(a - b, 1e-4));
    float sunk = 1.0 - lerp(prevC, cur, t);
    P = W.xy + ray * sunk;
    // The depth the sand is drawn at (pixel depth offset, view depth): rocks
    // and boots meet the sand where it shows, not on the flat surface above
    // it, which cut them off at a plane they seemed to float on.
    PDO = sunk * parD / max(V.z, 0.2) * max(dot(-V, View.ViewForward), 0.0);
    #undef LP_H
    #undef LP_FOOT
}

float2 pDx = ddx(P), pDy = ddy(P);
float3 wDx = ddx(W), wDy = ddy(W);
// Alpine2 samples only its active meadow/path layers. All legacy maps keep
// their existing texture recipe and two-tap behavior below.
float3 sandA = 0.0; float2 sandN = 0.0;
float4 sandO = float4(1.0, 0.85, 0.5, 0.0);
[branch] if (Alpine.w > 1.5)
{
    [branch] if (grass < 0.998)
    {
        float2 uv = P / max(Tiles.x, 1.0);
        float4 sd = surfaceDetail;
        float lateral = abs((sd.b*2.0-1.0)*SurfaceDataInfo.y);
        // Traffic bands wander and break where runoff/deposits collect.
        // World-stable variation avoids a discontinuous dot(position,tangent)
        // phase at curved-road segment joins. The signed distance stays exact.
        float drift = (LP_NOISE(W.xy/1900.0+13.1)-.5)*110.0;
        float wearPatch = LP_NOISE(W.xy/3100.0+27.9)*.65+LP_NOISE(W.xy/730.0+5.2)*.35;
        float width = lerp(65.0,115.0,ecology.a);
        float wheels = max(exp(-pow((lateral-280.0-drift)/width,2.0)),
                           exp(-pow((lateral-510.0-drift)/width,2.0)))*sd.a;
        wheels *= smoothstep(.22,.65,wearPatch)*(1.0-ecology.a*.5);
        float shoulderGravel = smoothstep(650.0,1150.0,lateral)*sd.a;
        float gravel = saturate(.28+wheels*.38+shoulderGravel*.28+(wearPatch-.5)*.22);
        gravel *= 1.0-ecology.g*.55;
        float3 earth = LPStochastic::tileBlend(SandD, SandDSampler, uv, pDx/max(Tiles.x,1.0), pDy/max(Tiles.x,1.0), false).rgb;
        float3 stone = LPStochastic::tileBlend(MidD, MidDSampler, uv*0.74+13.7, pDx*0.74/max(Tiles.x,1.0), pDy*0.74/max(Tiles.x,1.0), false).rgb;
        sandA = lerp(earth, stone, gravel)*SandTint.rgb;
        // Native path colour at18m supplies coherent erosion/deposition
        // mottling after small pebbles mip away; it changes no geometry.
        float3 roadMacro=LPStochastic::tileBlend(SandD,SandDSampler,P/1800.0+41.2,pDx/1800.0,pDy/1800.0,false).rgb;
        float3 roadMean=Texture2DSampleLevel(SandD,SandDSampler,.5.xx,13).rgb;
        sandA*=lerp(1.0.xxx,clamp(roadMacro/max(roadMean,1e-3),.55,1.55),.42);
        sandN = lerp(LPStochastic::tileBlend(SandN, SandNSampler, uv, pDx/max(Tiles.x,1.0), pDy/max(Tiles.x,1.0), true).rg,
                     LPStochastic::tileBlend(MidN, MidNSampler, uv*0.74+13.7, pDx*0.74/max(Tiles.x,1.0), pDy*0.74/max(Tiles.x,1.0), true).rg, gravel);
        sandO = lerp(LPStochastic::tileBlend(SandO, SandOSampler, uv, pDx/max(Tiles.x,1.0), pDy/max(Tiles.x,1.0), false),
                     LPStochastic::tileBlend(MidO, MidOSampler, uv*0.74+13.7, pDx*0.74/max(Tiles.x,1.0), pDy*0.74/max(Tiles.x,1.0), false), gravel);
        sandA *= (1.0-wheels*.12)*lerp(1.02,.76,ecology.r*ecology.g);
        sandN *= 1.0-wheels*0.30;
    }
}
else
{
// Sand, flat and rippled.
float2 su = (P + alpineWarp) / max(Tiles.x, 1.0); float2 su2 = LP_ROT(su, 0.43);
sandA = lerp(Texture2DSample(SandD, SandDSampler, su).rgb, Texture2DSample(SandD, SandDSampler, su2).rgb, w);
sandN = LP_NRM(SandN, SandNSampler, su, su2, w);
sandO = lerp(Texture2DSample(SandO, SandOSampler, su), Texture2DSample(SandO, SandOSampler, su2), w);
// A second sand (B30's darker beach sand) over patches tens of metres
// across, and the grain's contrast raised (Look.y): at dusk the light is
// flat and the sand's own colour has to carry it.
float2 bu = (P + alpineWarp) / max(Tiles.x * 1.3, 1.0) + 0.43;
float bw = smoothstep(0.3, 0.7, LP_NOISE(W.xy / 2400.0 + 5.3)) * Look.w;
float3 sandB = Texture2DSample(SandBD, SandBDSampler, bu).rgb;
float2 sandBN = Texture2DSample(SandBN, SandBNSampler, bu).rg * 2.0 - 1.0;
float3 sandMean = Texture2DSampleLevel(SandD, SandDSampler, float2(0.5, 0.5), 13.0).rgb;
sandA = max(sandMean + (sandA - sandMean) * Look.y, 0.0);
sandA = lerp(sandA, sandB, bw) * SandTint.rgb;
sandN = lerp(sandN, sandBN, bw);
// Far sand (Macro: strength, far start and end cm, scale): the same sand
// read Macro.w times larger, its colour against its mean over the whole
// beach (light and dark drifts tens of metres across), and in the distance
// its normal in place of the fine one, which mips away to nothing there.
float farW = smoothstep(Macro.y, Macro.z, length(Cam - W));
if (Macro.x > 0.0)
{
    float2 mu = P / max(Tiles.x * Macro.w, 1.0) + 0.27;
    float2 mu2 = LP_ROT(mu, 0.37);
    float3 mA = lerp(Texture2DSample(SandD, SandDSampler, mu).rgb, Texture2DSample(SandD, SandDSampler, mu2).rgb, 0.5);
    float3 rel = clamp(mA / max(sandMean, 1e-3), 0.6, 1.5);
    sandA *= lerp(1.0.xxx, rel, Macro.x * (0.35 + 0.65 * farW));
    sandN = lerp(sandN, LP_NRM(SandN, SandNSampler, mu, mu2, 0.5) * 1.5, farW * Macro.x);
}
if (Alpine.w > 0.0)
{
    // Keep nearby gravel legible; in long views sub-pixel stones should not
    // form a repeated checker. Broad soil variation survives the mild fade.
    float pathFar = smoothstep(8000.0, 35000.0, length(Cam - W));
    float pathPatch = LP_NOISE((W.xy + alpineWarp) / 3700.0 + 19.3);
    float3 pathMean = sandMean * SandTint.rgb
                   * lerp(float3(0.83, 0.87, 0.88), float3(1.13, 1.08, 0.98), pathPatch);
    sandA = lerp(sandA, pathMean, pathFar * 0.35);
    sandN *= lerp(1.0, 0.55, pathFar);
}
}
float2 ru = P / max(Tiles.y, 1.0); float2 ru2 = LP_ROT(ru, 0.61);
float3 ripA = lerp(Texture2DSample(RipD, RipDSampler, ru).rgb, Texture2DSample(RipD, RipDSampler, ru2).rgb, w) * SandTint.rgb;
float2 ripN = LP_NRM(RipN, RipNSampler, ru, ru2, w);
float4 ripO = lerp(Texture2DSample(RipO, RipOSampler, ru), Texture2DSample(RipO, RipOSampler, ru2), w);
// Earth inland (DirtD: packed earth; MidD: sandy gravel, in the band where
// sand gives way and in patches; GravD: gravel in patches; Dirt: the sandy
// patches' share, the gravel's share, the patch cell cm, sandy share inland).
// Sampled only where there is earth.
float3 dirtA = 0.0; float2 dirtN = 0.0; float4 dirtO = float4(1.0, 0.8, 0.5, 0.0);
float dirtW = inland;
[branch] if (inland > 0.002)
{
    float2 du = P / max(Tiles.x * 1.6, 1.0) + 0.17; float2 du2 = LP_ROT(du, 0.47);
    dirtA = lerp(Texture2DSample(DirtD, DirtDSampler, du).rgb, Texture2DSample(DirtD, DirtDSampler, du2).rgb, w);
    dirtN = LP_NRM(DirtN, DirtNSampler, du, du2, w);
    dirtO = lerp(Texture2DSample(DirtO, DirtOSampler, du), Texture2DSample(DirtO, DirtOSampler, du2), w);
    // Sandy gravel: peaking where sand turns to earth, and in patches.
    float band = saturate(inland * (1.0 - inland) * 4.0) * Dirt.x;
    float pn = LP_NOISE(W.xy / max(Dirt.z, 1.0) + 4.4);
    float midW = max(band, smoothstep(0.55, 0.75, pn) * Dirt.w * inland);
    if (midW > 0.002)
    {
        float2 mu = P / max(Tiles.x * 1.2, 1.0) + 0.61;
        dirtA = lerp(dirtA, Texture2DSample(MidD, MidDSampler, mu).rgb, midW);
        dirtN = lerp(dirtN, Texture2DSample(MidN, MidNSampler, mu).rg * 2.0 - 1.0, midW);
        dirtO = lerp(dirtO, Texture2DSample(MidO, MidOSampler, mu), midW);
    }
    // Gravel over the earth in patches of their own.
    float gn = LP_NOISE(W.xy / max(Dirt.z * 0.7, 1.0) + 9.1);
    float gravW = smoothstep(0.6, 0.78, gn) * Dirt.y;
    if (gravW > 0.002)
    {
        float2 vu = P / max(Tiles.x * 0.9, 1.0) + 0.29;
        dirtA = lerp(dirtA, Texture2DSample(GravD, GravDSampler, vu).rgb, gravW);
        dirtN = lerp(dirtN, Texture2DSample(GravN, GravNSampler, vu).rg * 2.0 - 1.0, gravW);
        dirtO = lerp(dirtO, Texture2DSample(GravO, GravOSampler, vu), gravW);
    }
    dirtA *= DirtTint.rgb;
}
float3 grA = 0.0; float2 grN = 0.0;
float4 grO = float4(1.0, 0.5, 0.95, 0.0);
[branch] if (Alpine.w > 1.5)
{
    [branch] if (grass > 0.002)
    {
        float2 uv = P / max(Tiles.z, 1.0);
        grA = LPStochastic::tileBlend(GrassD, GrassDSampler, uv, pDx/max(Tiles.z,1.0), pDy/max(Tiles.z,1.0), false).rgb*GrassTint.rgb;
        grN = LPStochastic::tileBlend(GrassN, GrassNSampler, uv, pDx/max(Tiles.z,1.0), pDy/max(Tiles.z,1.0), true).rg;
        grO = LPStochastic::tileBlend(GrassO, GrassOSampler, uv, pDx/max(Tiles.z,1.0), pDy/max(Tiles.z,1.0), false);
        // A native meadow scan at 29m gives natural broad turf mottling;
        // it remains visible after fine grass mips out, with no fixed tile.
        float3 macroGrass = LPStochastic::tileBlend(GrassD, GrassDSampler, P/2900.0+31.7, pDx/2900.0, pDy/2900.0, false).rgb;
        float3 meanGrass = Texture2DSampleLevel(GrassD, GrassDSampler, float2(.5,.5), 13).rgb;
        float3 variation = clamp(macroGrass/max(meanGrass,1e-3), 0.55, 1.50);
        // The native "Desat" scan still averages R=.371/G=.273/B=.173.
        // Neutralize65% of that yellow cast before the authored green tint;
        // retain local scan colour. The same balance is used at the apron seam.
        float meanLuma = dot(meanGrass,float3(.2126,.7152,.0722));
        grA *= lerp(1.0.xxx,meanLuma/max(meanGrass,1e-3),.65);
        grA *= lerp(1.0.xxx, variation, 0.48);
        grA *= lerp(float3(.78,.92,.82), float3(1.02,1.08,.94), alpinePatch);
        if (EcologyInfo.x > .5)
        {
            // Drainage and real canopy density define broad coherent turf,
            // not arbitrary brown noise; the native scan supplies fine grain.
            grA *= lerp(float3(1.10,1.03,.84),float3(.62,.88,.72),ecology.r);
            grA *= lerp(1.0,.72,ecology.g);
        }
        grN *= lerp(1.0, .65, smoothstep(10000,40000,length(Cam-W)));
    }
}
else
{
// Grass ground.
float2 gu = (P + alpineWarp) / max(Tiles.z, 1.0); float2 gu2 = LP_ROT(gu, 0.53);
grA = lerp(Texture2DSample(GrassD, GrassDSampler, gu).rgb, Texture2DSample(GrassD, GrassDSampler, gu2).rgb, w) * GrassTint.rgb;
grN = LP_NRM(GrassN, GrassNSampler, gu, gu2, w);
grO = lerp(Texture2DSample(GrassO, GrassOSampler, gu), Texture2DSample(GrassO, GrassOSampler, gu2), w);

// Alpine meadows remain readable from the Pelican: the metre-scale ground
// texture otherwise forms a regular dark/light carpet at hundreds of metres.
// Retain most of its distant detail alongside broad vegetation/soil patches.
// Replacing 80% by one mip-average had made the whole valley uniformly olive.
// Soften distant micro normals without erasing them. Other map
// looks retain their existing material while Alpine.w is zero.
if (Alpine.w > 0.0)
{
    float meadowFar = smoothstep(8000.0, 35000.0, length(Cam - W));
    float3 meadowMean = Texture2DSampleLevel(GrassD, GrassDSampler, float2(0.5, 0.5), 13.0).rgb * GrassTint.rgb;
    grA = lerp(grA, meadowMean, meadowFar * 0.25)
        * lerp(float3(0.79, 0.90, 0.78), float3(1.19, 1.10, 0.91), alpinePatch);
    grN *= lerp(1.0, 0.55, meadowFar);
}

}
// Where the ground meets a wall (the edge map, edge_bake): at a lip the
// grass wears through to earth in ragged patches; at a foot the sand is
// damper and darker and shaded where it meets the rock.
float lip = 0.0, foot = 0.0;
if (EdgeLook.w > 0.5)
{
    float4 ed = Edge.SampleLevel(EdgeSampler, luv, 0);
    // Only on ground that lies flat: on a bank or a boulder's top (the mesh's
    // ground beside a lip) the wear striped the grass with sand.
    float flat = smoothstep(0.85, 0.95, bankZ);
    lip = ed.g * flat; foot = ed.b;
}
grass *= 1.0 - lip * EdgeLook.x * smoothstep(0.25, 0.75, LP_NOISE(W.xy / 120.0 + 7.1));
// (Earth's ORHG: occlusion, roughness, height; the sand's ORDp alike.)
float3 albedo = lerp(lerp(lerp(sandA, ripA, ripple), dirtA, dirtW), grA, grass);
float2 nxy = lerp(lerp(lerp(sandN, ripN, ripple), dirtN, dirtW), grN, grass);
float rough = lerp(lerp(lerp(sandO.g, ripO.g, ripple), dirtO.g, dirtW), grO.b, grass);
float ao = lerp(lerp(lerp(sandO.r, ripO.r, ripple), dirtO.r, dirtW), grO.r, grass);

// CE's own colour, a little: the map's paths and patches.
float3 cel = pow(max(ce.rgb, 1e-3), 2.2);
float cell = max(dot(cel, float3(0.2126, 0.7152, 0.0722)), 1e-3);
// On grass no more than 1.15x: CE's pale path paint bleeding into a grass
// bank lifted the grass ground nearly white (Blood Gulch, 2026-10-12).
albedo *= lerp(1.0.xxx, clamp(cel / max(Mix.w, 1e-3), 0.5, lerp(1.8, 1.15, grass)), Mix.z);

// CE's baked light as occlusion (Look.z): the lightmap relative to its
// sunlit level, softened; it keeps the shade CE's lighting gave (trees,
// cliff feet) where Unreal's sky light alone is flat.
if (Look.z > 0.0 && LMLevels.y > LMLevels.x)
{
    float lm = dot(Texture2DSample(LM, LMSampler, MeshUV > 0.5 ? TC1 : luv).rgb, float3(0.2126, 0.7152, 0.0722));
    float occ = saturate((lm - LMLevels.x * 0.5) / max(LMLevels.y - LMLevels.x * 0.5, 1e-3));
    ao *= lerp(1.0, 0.35 + 0.65 * occ, Look.z);
}
nxy *= Look.x;
albedo *= lerp(1.0.xxx, float3(0.8, 0.68, 0.55), lip * EdgeLook.y * (1.0 - grass));
albedo *= 1.0 - foot * 0.15;
rough = lerp(rough, rough * 0.85, foot);
ao *= 1.0 - foot * EdgeLook.z;

// The wet edge: darker and glossier.
albedo *= lerp(1.0, Sea.z > 0.0 ? WetLook.x : 1.0, wet);
rough = lerp(rough, WetLook.y, wet);
// The ice: the snow's pattern faded out by Ice.z (to a flat 0.8, about
// the snow's mean: tinted snow still read as snow, 2026-10-13), tinted,
// glassy and flatter.
albedo = lerp(albedo, lerp(albedo, 0.8.xxx, Ice.z) * IceColor.rgb, ice);
rough = lerp(rough, IceColor.a, ice);
nxy *= 1.0 - Ice.z * ice;

// Footprints.
if (Foot.x > 0.0)
{
    float2 fuv = (P - FootRect.xy) / FootRect.zw + 0.5;
    float edge = saturate(min(min(fuv.x, 1.0 - fuv.x), min(fuv.y, 1.0 - fuv.y)) * 20.0);
    if (edge > 0.0)
    {
        // Slopes over 3 texels: as soft as the parallax's prints.
        float t = Foot.z * 3.0;
        float d = Texture2DSampleLevel(FootRT, FootRTSampler, fuv, 0).r;
        float dl = Texture2DSampleLevel(FootRT, FootRTSampler, fuv - float2(t, 0.0), 0).r;
        float dr = Texture2DSampleLevel(FootRT, FootRTSampler, fuv + float2(t, 0.0), 0).r;
        float db = Texture2DSampleLevel(FootRT, FootRTSampler, fuv - float2(0.0, t), 0).r;
        float dt = Texture2DSampleLevel(FootRT, FootRTSampler, fuv + float2(0.0, t), 0).r;
        float k = Foot.x * edge * smoothstep(0.35, 0.6, normalize(Nw).z);
        nxy += float2(dr - dl, dt - db) * Foot.y * k;
        ao *= 1.0 - Foot.w * d * k;
        rough = lerp(rough, rough * 0.85, d * k);
    }
}

Normal = normalize(float3(nxy.x, -nxy.y, 1.0));
Emissive = 0.0;

// Steep ground is rock (Steep: normal z where it is all rock, where it
// starts, tile cm, strength): a beach shader CE ran up a wall (Death
// Island's) drew sand on it, black in the shade. The cliffs' rock
// (M_CE_CliffPBR's grain), from three sides, with their fill light.
// A face near upright is rock whatever its vertex normal says: a mesh's
// ground carries normals smoothed with the floor below, and such a bank
// read as a gentle slope, its snow drawn from above in long streaks
// (Containment, 2026-11-17). Only near upright: the face's slope is one
// value a triangle, and on every slope it turned each triangle of a coarse
// snowfield to rock or snow on its own, a field of facets.
float3 nv = normalize(Nw);
float3 nf = normalize(cross(ddy(W), ddx(W)));
nf = dot(nf, nv) < 0.0 ? -nf : nf;
float upright = smoothstep(0.5, 0.25, nf.z);
// Projected by the face where it is steeper (the rock's three sides).
float3 nw = normalize(lerp(nv, nf, saturate((nv.z - nf.z) * 4.0) * upright));
if (Steep.w > 0.0 && (nv.z < Steep.y || upright > 0.0 || (Alpine.w > 1.5 && geology.r > 0.001)))
{
    float rag = LP_NOISE(float2(W.x + W.y, W.z) / 90.0);
    float st = max(smoothstep(Steep.y, Steep.x, nv.z + (rag - 0.5) * 0.25), upright) * Steep.w;
    // An alpine level's rock follows broad outcrops, or its baked geology (Alpine.w 2).
    if (Alpine.w > 0.0)
    {
        float outcrop = LP_NOISE(W.xy / 1800.0 + 4.1) * 0.7
                      + LP_NOISE(W.xy / 500.0 + 8.2) * 0.3;
        st = smoothstep(Steep.y, Steep.x, nv.z + (outcrop - 0.5) * 0.08) * Steep.w;
    }
    if (Alpine.w > 1.5) st = saturate(geology.r) * Steep.w;
    float3 sg = float3(nw.x < 0 ? -1.0 : 1.0, nw.y < 0 ? -1.0 : 1.0, nw.z < 0 ? -1.0 : 1.0);
    float3 bw = pow(abs(nw), 4.0);
    bw /= max(bw.x + bw.y + bw.z, 1e-4);
    float2 ux = float2(W.z * sg.x, W.y) / Steep.z, uy = float2(W.x * sg.y, W.z) / Steep.z, uz = float2(-W.x * sg.z, W.y) / Steep.z;
    float3 rA = 0.0, tx = float3(0,0,1), ty = tx, tz = tx;
    [branch] if (Alpine.w > 1.5)
    {
        // Skip negligible projections. Each remaining projection uses three
        // continuous stochastic samples and correctly unrotated normals.
        [branch] if (bw.x > .001)
        {
            rA += LPStochastic::rockColour(RockD, RockDSampler, ux, float2(wDx.z*sg.x,wDx.y)/Steep.z, float2(wDy.z*sg.x,wDy.y)/Steep.z)*bw.x;
            tx.xy = LPStochastic::tileBlend(RockN, RockNSampler, ux, float2(wDx.z*sg.x,wDx.y)/Steep.z, float2(wDy.z*sg.x,wDy.y)/Steep.z, true).rg;
        }
        [branch] if (bw.y > .001)
        {
            rA += LPStochastic::rockColour(RockD, RockDSampler, uy, float2(wDx.x*sg.y,wDx.z)/Steep.z, float2(wDy.x*sg.y,wDy.z)/Steep.z)*bw.y;
            ty.xy = LPStochastic::tileBlend(RockN, RockNSampler, uy, float2(wDx.x*sg.y,wDx.z)/Steep.z, float2(wDy.x*sg.y,wDy.z)/Steep.z, true).rg;
        }
        [branch] if (bw.z > .001)
        {
            rA += LPStochastic::rockColour(RockD, RockDSampler, uz, float2(-wDx.x*sg.z,wDx.y)/Steep.z, float2(-wDy.x*sg.z,wDy.y)/Steep.z)*bw.z;
            tz.xy = LPStochastic::tileBlend(RockN, RockNSampler, uz, float2(-wDx.x*sg.z,wDx.y)/Steep.z, float2(-wDy.x*sg.z,wDy.y)/Steep.z, true).rg;
        }
    }
    else
    {
    rA = Texture2DSample(RockD, RockDSampler, ux).rgb * bw.x + Texture2DSample(RockD, RockDSampler, uy).rgb * bw.y
              + Texture2DSample(RockD, RockDSampler, uz).rgb * bw.z;
    if (Alpine.w > 0.0)
    {
        float3 broadRock = Texture2DSample(RockD, RockDSampler, ux * 0.31 + 0.27).rgb * bw.x
                         + Texture2DSample(RockD, RockDSampler, uy * 0.31 + 0.27).rgb * bw.y
                         + Texture2DSample(RockD, RockDSampler, uz * 0.31 + 0.27).rgb * bw.z;
        rA = lerp(rA, broadRock, 0.32);
    }
    tx = float3(Texture2DSample(RockN, RockNSampler, ux).rg * 2.0 - 1.0, 1.0);
    ty = float3(Texture2DSample(RockN, RockNSampler, uy).rg * 2.0 - 1.0, 1.0);
    tz = float3(Texture2DSample(RockN, RockNSampler, uz).rg * 2.0 - 1.0, 1.0);
    }
    // Shaded about the smooth normal: the face's own (nf) drew each
    // triangle of a bank as its own flat facet.
    tx = float3(tx.xy + nv.zy, abs(nv.x) * tx.z);
    ty = float3(ty.xy + nv.xz, abs(nv.y) * ty.z);
    tz = float3(tz.xy + nv.xy, abs(nv.z) * tz.z);
    tx.z *= sg.x; ty.z *= sg.y; tz.z *= sg.z;
    float3 rN = normalize(tx.zyx * bw.x + ty.xzy * bw.y + tz.xyz * bw.z);
    // World to the surface's tangent space (TangentToWorld is orthonormal).
    float3 rT = normalize(mul(Parameters.TangentToWorld, rN));
    float3 rMean = Texture2DSampleLevel(RockD, RockDSampler, float2(0.5, 0.5), 13.0).rgb;
    float3 rock = rMean * RockTint.rgb * max(1.0 + (rA / max(rMean, 1e-3) - 1.0) * 1.3, 0.0);
    // In CE's colour as the ground around it: grey rock on Blood Gulch's red
    // banks drew pale, nearly white patches (2026-10-12).
    rock *= lerp(1.0.xxx, clamp(cel / max(Mix.w, 1e-3), 0.5, 1.5), Mix.z);
    albedo = lerp(albedo, rock, st);
    Normal = normalize(lerp(Normal, rT, st));
    rough = lerp(rough, 0.8, st);
}
// Optional alpine snow uses the otherwise unused ripple textures. Heights
// are centimetres; the default strength is zero for all existing maps.
if (Alpine.w > 0.0)
{
    float snowRag = LP_NOISE(W.xy / 5200.0 + 3.7) * 0.7
                  + LP_NOISE(W.xy / 1400.0 + 9.2) * 0.3;
    float snowline = W.z + (snowRag - 0.5) * Alpine.z;
    float snow = smoothstep(Alpine.x, max(Alpine.x + 1.0, Alpine.y), snowline)
               * smoothstep(0.45, 0.85, nw.z) * saturate(Alpine.w);
    // Gaea deposits/flow and runtime concavity control retained snow. The
    // mask already applies slope/height/road exclusions; no broad cap remains.
    if (Alpine.w > 1.5) snow = saturate(geology.g);
    float2 suv = W.xy / 450.0;
    float3 snowD = Texture2DSample(RipD, RipDSampler, suv).rgb;
    float2 snowRG = Texture2DSample(RipN, RipNSampler, suv).rg * 2.0 - 1.0;
    float3 snowN = normalize(float3(snowRG.x, -snowRG.y, sqrt(saturate(1.0 - dot(snowRG, snowRG)))));
    albedo = lerp(albedo, snowD, snow);
    Normal = normalize(lerp(Normal, snowN, snow * 0.75));
    rough = lerp(rough, 0.88, snow);
}
// The fill on every face that leans (the sand's bounce): under an
// overhanging lip, the sand between the rock's ragged edge took none and
// went black in the shadow.
// Flat ground takes a share of it too (Slope.w): a cliff's shadow on the
// sand was lit by the sky alone, CE's deep blue, and drew a navy band.
{
    float lean = Steep.w > 0.0 ? max(saturate((0.95 - nv.z) * 2.0), 0.0) : 0.0;
    float share = max(lean * (0.75 - 0.35 * nv.z), Slope.w);
    Emissive = max(albedo, 0.0) * Fill.rgb * Fill.a * saturate(ao) * share;
}

// Grass is a diffuse surface: its ORHG roughness (about 0.7) still drew a
// sheen at Blood Gulch's low sun, the turf near white from across the
// valley (2026-10-12). Earth and sand keep their own.
Rough = saturate(lerp(rough, max(rough, 0.92), grass));
// Specular: grass all but matte (a slope lit from behind it by a low sun
// still drew a white sheen at the engine's 0.5, Blood Gulch, 2026-10-12);
// earth and sand a little.
// (At 0 Unreal's Fresnel drops its grazing term too: saturate(50 x F0).)
Spec = lerp(0.3, 0.0, grass);
AO = saturate(ao);
return max(albedo, 0.0);
#undef LP_HASH
#undef LP_NOISE
#undef LP_ROT
#undef LP_NRM
"""


GROUND_CUT_CODE = r"""
// The terrain mesh's ground under a landscape: only the landscape's holes
// (its hole mask, a texel a vertex), so the two meet in one look.
float2 uv = (W.xy - R.xy) / R.zw;
if (any(uv < 0.0) || any(uv > 1.0)) return 1.0;
// Grown by Grow texels (the mask's most over a 3 x 3 spread): the mesh runs
// under the landscape's edge a metre or two, so a low view past that edge
// meets mesh, not the void under the landscape. At 1 quad the landscape's
// lift (8 cm) left a see-through seam at a base's door (Blood Gulch,
// 2026-10-12).
float2 c = (uv * (N - 1.0) + 0.5) / N;
float g = Grow / N;
float h = 0.0;
[unroll] for (int i = -1; i <= 1; i++)
    [unroll] for (int j = -1; j <= 1; j++)
        h = max(h, Texture2DSampleLevel(Mask, MaskSampler, c + float2(i, j) * g, 0).r);
return saturate((h - Edge) * 100.0);
"""


# The game's deformation globals (HaloLandscapeDeformations'
# MPC_DeformationGlobals, as `mjolnir ue get` reads it from the game): the
# names and defaults in the game's order, and its GUIDs. A cooked material
# finds a collection's values by the collection's StateId and reads them at
# offsets fixed by this order, so the stand-in matches both. It is never
# cooked (Config/DefaultGame.ini): in game the reference is the game's own.
DEFORM_GLOBALS = "/HaloLandscapeDeformations/Toolkit"
DEFORM_STATE = "7c58bf3eb2f3fe40ac74d15ab4e2b472"
DEFORM_SCALARS = [
    ("DeformationWPtoUVScale", 0.000195, "d4df17f027bebc45918df34f464d8317"),
    ("MaxDeformationHeight", 30.0, "700534e2ad6c534cac978bc7fa1b211b"),
    ("NormalStrength", 1.0, "3aa8d257c3beec4ca057468a4de22509"),
    ("DeformationMaskMidPoint", 1.0, "fa13fd0fa4e50f4fa437b6810bb21b30"),
    ("NormalShiftStep", 0.0002, "8497caf8f504754c8aa03e131420a037"),
    ("LODWorldNormalShiftStep", 3.0, "39ef9a90e7b1894f92ca1e45c991110f"),
    ("MeltingMaskDefaultValue", 0.0, "a4d47e3916c8c24abbd98c86e3ff4531"),
    ("DeformationIsEnabled", 1.0, "0250c368426df64fbef56005000c62af"),
    ("DeformationMaskIsEnabled", 1.0, "3cad558008888e40b85fe33188060cf0"),
    ("MeltingMaskIsEnabled", 1.0, "55167b2c7addc34bb5e833175c13ed09"),
    ("UseRVTForOutsideDeformations", 1.0, "0e72e44516733e488fb5cba22a65ef04"),
    ("DeformationFadeRadius", 0.1, "2940e3725a876a4b809c1d2de080e14e"),
    ("MeltingFadeRadius", 0.1, "64916e4d44081841b6e1f82f90588c61"),
]
DEFORM_VECTORS = [("DeformationCenterWP", (0.0, 0.0, 0.0, 0.0), "1147289e10441146a3e73d1f5cf73c4e")]


def deform_globals():
    """The stand-in MPC_DeformationGlobals (Plugins/HaloLandscapeDeformations)."""
    # Kept, not made afresh: the masters built before point at it.
    path = f"{DEFORM_GLOBALS}/MPC_DeformationGlobals"
    # Scanned first: on a fresh copy of the project the registry had not
    # reached the plugin yet, create_asset met the file on disk and its
    # overwrite prompt crashed the unattended editor (2026-10-18).
    unreal.AssetRegistryHelpers.get_asset_registry().scan_paths_synchronous([DEFORM_GLOBALS], True)
    mpc =unreal.load_asset(path) if eal.does_asset_exist(path) else assets.create_asset(
        "MPC_DeformationGlobals", DEFORM_GLOBALS, unreal.MaterialParameterCollection,
        unreal.MaterialParameterCollectionFactoryNew())
    scalars = []
    for name, value, _ in DEFORM_SCALARS:
        p = unreal.CollectionScalarParameter()
        p.set_editor_property("parameter_name", name)
        p.set_editor_property("default_value", value)
        scalars.append(p)
    vectors = []
    for name, value, _ in DEFORM_VECTORS:
        p = unreal.CollectionVectorParameter()
        p.set_editor_property("parameter_name", name)
        p.set_editor_property("default_value", unreal.LinearColor(*value))
        vectors.append(p)
    mpc.set_editor_property("scalar_parameters", scalars)
    mpc.set_editor_property("vector_parameters", vectors)
    # Last: any edit makes the collection a new StateId.
    if not unreal.MjolnirUIBuilderLibrary.set_collection_ids(
            mpc, DEFORM_STATE, [i for _, _, i in DEFORM_SCALARS], [i for _, _, i in DEFORM_VECTORS]):
        raise RuntimeError("could not give the deformation globals the game's ids")
    eal.save_loaded_asset(mpc)
    return mpc


def build_landscape_pbr(defaults, name="M_CE_LandscapePBR", land=True, deform=None):
    """M_CE_LandscapePBR: a converted map's landscape drawn as B30's beach is
    (LAND_PBR_CODE): Unreal-lit Megascans layers, masked by the landscape's
    holes. MJOLNIRLevelLoader sets every texture (the game's own, which this
    project does not have) and the layer and sea parameters at runtime.
    land=False (M_CE_GroundPBR): the same ground for the terrain mesh's ground
    slots, drawn only in the landscape's holes."""
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
    m.set_editor_property("opacity_mask_clip_value", 0.5)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    white, grey, flat = defaults["T_CE_White"], defaults["T_CE_Grey"], defaults["T_CE_Flat"]

    def tex(name, default, sampler):
        return (name, g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name=name,
                             texture=default, sampler_type=sampler), "")

    colour, normal, linear = (unreal.MaterialSamplerType.SAMPLERTYPE_COLOR,
                              unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL,
                              unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    albedo_default = unreal.load_asset("/Engine/EngineResources/DefaultTexture")
    normal_default = unreal.load_asset("/Engine/EngineMaterials/DefaultNormal")
    edge_tex = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="LandEdge",
                      texture=white, sampler_type=linear)
    edge_tex.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    rock_d = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="RockD",
                    texture=albedo_default, sampler_type=colour)
    rock_n = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="RockN",
                    texture=normal_default, sampler_type=normal)
    for t in (rock_d, rock_n):
        t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
    surface_data = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100,
                          parameter_name="SurfaceData", texture=white, sampler_type=linear)
    surface_data.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    ecology_data = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100,
                          parameter_name="Ecology", texture=white, sampler_type=linear)
    ecology_data.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    inputs = [
        ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
        tex("Base", white, linear),
        ("SurfaceData", surface_data, ""),
        ("SurfaceDataInfo", g.vector4("SurfaceDataInfo", (0.0, 1600.0, 0.0, 0.0)), ""),
        ("Ecology", ecology_data, ""),
        ("EcologyInfo", g.vector4("EcologyInfo", (0.0, 0.0, 0.0, 0.0)), ""),
        ("LandRect", g.vector4("LandRect", (0.0, 0.0, 50400.0, 50400.0)), ""),
        tex("SandD", albedo_default, colour), tex("SandN", normal_default, normal), tex("SandO", white, linear),
        tex("RipD", albedo_default, colour), tex("RipN", normal_default, normal), tex("RipO", white, linear),
        tex("GrassD", albedo_default, colour), tex("GrassN", normal_default, normal), tex("GrassO", white, linear),
        ("GrassTint", g.vector4("GrassTint", (1.0, 1.0, 1.0, 1.0)), ""),
        # Tiles: cm a tile of sand, ripples, grass; the anti-tiling noise's cell.
        ("Tiles", g.vector4("LandTiles", (250.0, 250.0, 300.0, 700.0)), ""),
        # Sea: its height (cm), the ripple band and wet band (cm over it), has sea.
        ("Sea", g.vector4("LandSea", (0.0, 150.0, 40.0, 0.0)), ""),
        # Mix: grass share edges (lo, hi), CE colour strength, CE colour's mean.
        ("Mix", g.vector4("LandMix", (0.35, 0.65, 0.25, 0.25)), ""),
        ("WetLook", g.vector4("LandWet", (0.6, 0.35, 0.0, 0.0)), ""),
        tex("SandBD", albedo_default, colour), tex("SandBN", normal_default, normal),
        # Earth inland (LAND_PBR_CODE: Inland, Dirt): packed earth, sandy
        # gravel, gravel; off while Inland.w is 0.
        tex("DirtD", albedo_default, colour), tex("DirtN", normal_default, normal), tex("DirtO", white, linear),
        tex("MidD", albedo_default, colour), tex("MidN", normal_default, normal), tex("MidO", white, linear),
        tex("GravD", albedo_default, colour), tex("GravN", normal_default, normal), tex("GravO", white, linear),
        ("Inland", g.vector4("LandInland", (250.0, 700.0, 300.0, 0.0)), ""),
        ("Dirt", g.vector4("LandDirt", (0.8, 0.35, 1800.0, 0.3)), ""),
        ("DirtTint", g.vector4("DirtTint", (1.0, 1.0, 1.0, 1.0)), ""),
        ("SandTint", g.vector4("SandTint", (1.0, 1.0, 1.0, 1.0)), ""),
        # Look: normal strength, grain contrast, CE shading as occlusion, second sand.
        ("Look", g.vector4("LandLook", (1.5, 1.6, 0.6, 0.7)), ""),
        tex("LM", white, linear),
        # LMLevels: the lightmap's shadow and sunlit levels (the loader's LightmapSun).
        ("LMLevels", g.vector4("LandLMLevels", (0.0, 0.0, 0.0, 0.0)), ""),
        ("TC0", g.uv(0), ""), ("TC1", g.uv(1), ""),
        ("MeshUV", g.scalar("MeshUV", 0.0), ""), ("Plain", g.scalar("PlainSand", 0.0), ""),
        tex("FootRT", grey, linear),
        ("FootRect", g.vector4("FootRect", (0.0, 0.0, 4096.0, 4096.0)), ""),
        # FootFromMPC 1: the deformation map's centre straight from the
        # game's globals (DeformationCenterWP), as the campaign's own ground
        # reads it, in place of FootRect's, which the loader had to follow
        # from Lua every time the manager moved its map.
        ("FootMpc", g.node(unreal.MaterialExpressionCollectionParameter, x=-2000, collection=deform,
                           parameter_name="DeformationCenterWP") if deform else g.vector4("FootMpcNone", (0.0, 0.0, 0.0, 0.0)), ""),
        ("FootFromMpc", g.scalar("FootFromMPC", 0.0), ""),
        # Foot: strength, relief, texel, occlusion.
        ("Foot", g.vector4("FootParams", (0.0, 4.0, 1.0 / 4096.0, 0.6)), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), ""),
        # Par: parallax depth of the sand (cm), of the footprints (cm), the
        # distance it fades out by (cm), ray steps; 0 depth is off.
        ("Par", g.vector4("LandParallax", (0.0, 0.0, 2500.0, 12.0)), ""),
        # Macro: far sand's strength, where it takes over (cm from, to), scale.
        ("Macro", g.vector4("LandMacro", (0.0, 1500.0, 6000.0, 9.0)), ""),
        # The edge map (edge_bake) over LandRect, by the shared clamped sampler
        # (the landscape master is at its own samplers' limit).
        ("Edge", edge_tex, ""),
        # Steep faces in the cliffs' rock (shared samplers: the landscape
        # master is at its own samplers' limit).
        ("Nw", g.node(unreal.MaterialExpressionVertexNormalWS, x=-2000), ""),
        ("RockD", rock_d, ""), ("RockN", rock_n, ""),
        ("RockTint", g.vector4("RockTint", (1.0, 1.0, 1.0, 1.0)), ""),
        # Steep: normal z where all rock, where rock starts, tile cm, strength.
        ("Steep", g.vector4("GroundSteep", (0.45, 0.75, 250.0, 0.0)), ""),
        # Slope: normal z where banks start to be grass, all grass, strength,
        # and the cliffs' fill's share on flat ground.
        ("Slope", g.vector4("GroundSlope", (0.92, 0.8, 0.0, 0.0)), ""),
        ("Fill", g.vector4("CliffFill", (1.0, 0.8, 0.62, 0.0)), ""),
        # EdgeLook: grass worn at a lip, earth tint there, foot shade, on.
        ("EdgeLook", g.vector4("LandEdgeLook", (0.0, 0.0, 0.0, 0.0)), ""),
        # Ice: where CE's base is dark (from, to darkness), flattening,
        # strength (0: off); IceColor: its tint and roughness.
        ("Ice", g.vector4("LandIce", (0.35, 0.75, 0.7, 0.0)), ""),
        ("IceColor", g.vector4("LandIceColor", (0.6, 0.75, 1.0, 0.03)), ""),
        ("Alpine", g.vector4("LandAlpine", (30000.0, 35500.0, 2500.0, 0.0)), ""),
    ]
    c = g.custom(LAND_PBR_CODE, inputs, description="B30 ground")
    outs = []
    for name, kind in (("Normal", unreal.CustomMaterialOutputType.CMOT_FLOAT3),
                       ("Rough", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("AO", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("PDO", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("Spec", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("Emissive", unreal.CustomMaterialOutputType.CMOT_FLOAT3)):
        o = unreal.CustomOutput()
        o.set_editor_property("output_name", name)
        o.set_editor_property("output_type", kind)
        outs.append(o)
    c.set_editor_property("additional_outputs", outs)
    mel.connect_material_property(c, "", unreal.MaterialProperty.MP_BASE_COLOR)
    mel.connect_material_property(c, "Normal", unreal.MaterialProperty.MP_NORMAL)
    mel.connect_material_property(c, "Emissive", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(c, "Rough", unreal.MaterialProperty.MP_ROUGHNESS)
    mel.connect_material_property(c, "AO", unreal.MaterialProperty.MP_AMBIENT_OCCLUSION)
    # Python's MaterialProperty has no Pixel Depth Offset (the plugin's does).
    unreal.MjolnirUIBuilderLibrary.connect_pixel_depth_offset(m, c, "PDO")
    mel.connect_material_property(c, "Spec", unreal.MaterialProperty.MP_SPECULAR)
    if land:
        holes = g.node(unreal.MaterialExpressionLandscapeVisibilityMask, x=-300)
    else:
        holes = g.custom(GROUND_CUT_CODE, [
            ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
            ("R", g.vector4("LandRect", (0.0, 0.0, 50400.0, 50400.0)), ""),
            ("N", g.scalar("LandMaskSize", 505.0), ""),
            ("Edge", g.scalar("LandCutEdge", 0.25), ""),
            ("Grow", g.scalar("LandCutGrow", 1.5), ""),
            ("Mask", g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="LandMask",
                            texture=white, sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR), "")],
            output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="landscape cut")
    mel.connect_material_property(holes, "", unreal.MaterialProperty.MP_OPACITY_MASK)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


ALPINE_APRON_CODE = r"""
// Render-only surrounding mountains. Absolute world centimetres, never the
// normalized mesh's local coordinates. An optional clamped Landscape geology
// sample matches only the first150m outside its edge; outer relief keeps its
// own slope/altitude material. RGB masks are linear UNORM, never gamma colours.
// Shared native surfaces are supplied by runtime_decor, as for Land.pbr.
struct LPStochastic
{
    static float2 turn(float2 p, int r)
    {
        if (r == 1) return float2(-p.y, p.x);
        if (r == 2) return -p;
        if (r == 3) return float2(p.y, -p.x);
        return p;
    }
    static float4 tileBlend(Texture2D tex, SamplerState smp, float2 uv, float2 gx, float2 gy, bool normalMap)
    {
        float2 base = floor(uv), f = frac(uv);
        bool upper = f.x + f.y > 1.0;
        float2 v0 = base + (upper ? 1.0.xx : 0.0.xx);
        float2 v1 = base + float2(1, 0), v2 = base + float2(0, 1);
        float3 weights = upper ? float3(f.x+f.y-1.0, 1.0-f.y, 1.0-f.x)
                               : float3(1.0-f.x-f.y, f.x, f.y);
        weights = weights*weights*weights;
        weights /= max(dot(weights, 1.0.xxx), 1e-6);
        float4 result = 0.0;
        // A biased mip-average must not rotate into a new geometric tilt in
        // each tile. Remove that DC slope; fade sub-pixel perturbations using
        // the unjittered footprint, while preserving the actual vertex normal.
        float normalDetail = 1.0-smoothstep(.08,.45,max(length(gx),length(gy)));
        [branch] if(normalMap && normalDetail<=0.0) return float4(0,0,1,1);
        float2 meanNormal = normalMap ? Texture2DSampleLevel(tex,smp,.5.xx,13).rg*2.0-1.0 : 0.0.xx;
        [unroll] for (int i=0; i<3; ++i)
        {
            float2 vertex = i == 0 ? v0 : (i == 1 ? v1 : v2);
            float2 hash = frac(sin(float2(dot(vertex, float2(127.1,311.7)),
                                         dot(vertex, float2(269.5,183.3))))*43758.5453);
            int rotation = (int)floor(hash.x*4.0);
            float4 value = Texture2DSampleGrad(tex, smp, turn(uv, rotation)+hash,
                                                turn(gx, rotation), turn(gy, rotation));
            if (normalMap) value.rg = turn(value.rg*2.0-1.0-meanNormal, (4-rotation)%4)*normalDetail;
            result += value*weights[i];
        }
        return result;
    }
    static float3 rockColour(Texture2D tex, SamplerState smp, float2 uv, float2 gx, float2 gy)
    {
        // Coherent fractures at23m survive the aerial view; the6.5m scan
        // still supplies nearby grain. Once finer grain is subpixel use its
        // real mean, not an aliased triangle-grid blend of mip averages.
        float footprint=max(length(gx),length(gy));
        float3 fine=Texture2DSampleLevel(tex,smp,.5.xx,13).rgb;
        [branch] if(footprint<.28)
            fine=tileBlend(tex,smp,uv,gx,gy,false).rgb;
        float3 broad=tileBlend(tex,smp,uv*.28+17.3,gx*.28,gy*.28,false).rgb;
        float3 average=Texture2DSampleLevel(tex,smp,.5.xx,13).rgb;
        return fine*clamp(broad/max(average,1e-3),.45,1.70);
    }
};

struct AP
{
    static float noise(float2 p)
    {
        float2 i = floor(p), f = frac(p);
        f = f * f * (3.0 - 2.0 * f);
        float a = frac(sin(dot(i, float2(127.1, 311.7))) * 43758.5453);
        float b = frac(sin(dot(i + float2(1, 0), float2(127.1, 311.7))) * 43758.5453);
        float c = frac(sin(dot(i + float2(0, 1), float2(127.1, 311.7))) * 43758.5453);
        float d = frac(sin(dot(i + float2(1, 1), float2(127.1, 311.7))) * 43758.5453);
        return lerp(lerp(a, b, f.x), lerp(c, d, f.x), f.y);
    }
    static float3 tri(Texture2D T, SamplerState S, float2 ux, float2 uy, float2 uz, float3 bw)
    {
        float3 result=0;
        float2 ax=ddx(ux),ay=ddy(ux),bx=ddx(uy),by=ddy(uy),cx=ddx(uz),cy=ddy(uz);
        [branch] if(bw.x>.001) result+=LPStochastic::rockColour(T,S,ux,ax,ay)*bw.x;
        [branch] if(bw.y>.001) result+=LPStochastic::rockColour(T,S,uy,bx,by)*bw.y;
        [branch] if(bw.z>.001) result+=LPStochastic::rockColour(T,S,uz,cx,cy)*bw.z;
        return result;
    }
    static float3 triN(Texture2D T, SamplerState S, float2 ux, float2 uy, float2 uz,
                       float3 bw, float3 n, float3 sg)
    {
        float3 tx=float3(0,0,1),ty=tx,tz=tx;
        float2 ax=ddx(ux),ay=ddy(ux),bx=ddx(uy),by=ddy(uy),cx=ddx(uz),cy=ddy(uz);
        [branch] if(bw.x>.001) tx.xy=LPStochastic::tileBlend(T,S,ux,ax,ay,true).rg;
        [branch] if(bw.y>.001) ty.xy=LPStochastic::tileBlend(T,S,uy,bx,by,true).rg;
        [branch] if(bw.z>.001) tz.xy=LPStochastic::tileBlend(T,S,uz,cx,cy,true).rg;
        tx = float3(tx.xy + n.zy, abs(n.x) * tx.z);
        ty = float3(ty.xy + n.xz, abs(n.y) * ty.z);
        tz = float3(tz.xy + n.xy, abs(n.z) * tz.z);
        tx.z *= sg.x; ty.z *= sg.y; tz.z *= sg.z;
        return normalize(tx.zyx * bw.x + ty.xzy * bw.y + tz.xyz * bw.z);
    }
};
float3 nw = normalize(Nw);
float3 sg = float3(nw.x < 0 ? -1.0 : 1.0, nw.y < 0 ? -1.0 : 1.0, nw.z < 0 ? -1.0 : 1.0);
float3 bw = pow(abs(nw), 4.0);
bw /= max(bw.x + bw.y + bw.z, 1e-4);
float2 outside = max(abs(W.xy - Extent.xy) - Extent.zw, 0.0);
float seamDistance = length(outside);
float seamWeight = saturate(GeologyBlend.w) * (1.0 - smoothstep(GeologyBlend.x,
                   max(GeologyBlend.x + 1.0, GeologyBlend.y), seamDistance));
// Exact LPW convention: UE worldXY, origin at rectangle minimum. The texture
// and shared sampler clamp, preserving the same unbounded UV derivatives as
// the Landscape at the seam. No authoring-Y flip is applied a second time.
float2 geologyUV = (W.xy - GeologyRect.xy) / max(GeologyRect.zw, 1.0.xx);
float4 edgeGeology = Texture2DSample(Geology, GeologySampler, geologyUV);
float4 fieldGeology=float4(0,0,0,.35);
if(FieldInfo.x>.5)
{
    float2 fieldUV=(W.xy-FieldRect.xy)/max(FieldRect.zw,1.0.xx);
    fieldGeology=Texture2DSample(Field,FieldSampler,fieldUV);
}
float4 edgeEcology=float4(.35,0,0,.25);
if(EcologyInfo.x>.5) edgeEcology=Texture2DSample(Ecology,EcologySampler,geologyUV);
float2 patchWarp = float2(AP::noise(W.xy / 13000.0 + 7.1), AP::noise(W.xy / 13000.0 + 31.7)) - 0.5;
float2 patchPos = W.xy + patchWarp * 5500.0;
float patch = AP::noise(patchPos / 9500.0 + 13.7) * 0.65 + AP::noise(patchPos / 2500.0 + 31.2) * 0.35;
float grass = 1.0 - smoothstep(0.48, 0.76, 1.0 - patch) * 0.72;
float edgeGrass = smoothstep(GeologyMix.x, GeologyMix.y,
                  1.0 - edgeGeology.a + (AP::noise(W.xy / 180.0) - 0.5) * 0.25)
                * (1.0 - saturate(edgeGeology.b) * GeologyMix.z);
if(EcologyInfo.x>.5)
    edgeGrass*=1.0-max(smoothstep(.13,.43,edgeEcology.b)*.85,smoothstep(.40,.88,edgeEcology.g)*.18);
// Explicit real8km geology replaces generic outer noise only when bound.
if(FieldInfo.x>.5) grass=1.0-saturate(fieldGeology.b);
grass = lerp(grass, edgeGrass, seamWeight);
patch = lerp(patch, saturate(patch - edgeGeology.b * 0.35), seamWeight);
if(FieldInfo.x>.5) patch=lerp(fieldGeology.a,patch,seamWeight);
float2 warp = (float2(AP::noise(W.xy / 1700.0 + 3.1), AP::noise(W.xy / 1700.0 + 27.6)) - 0.5) * 180.0;
float cell = smoothstep(0.25, 0.75, AP::noise(W.xy / 1100.0));
float2 uv = W.xy/max(Tiles.x,1.0), pDx=ddx(W.xy), pDy=ddy(W.xy);
float3 grA = LPStochastic::tileBlend(GrassD,GrassDSampler,uv,pDx/max(Tiles.x,1.0),pDy/max(Tiles.x,1.0),false).rgb*GrassTint.rgb;
float2 grN = LPStochastic::tileBlend(GrassN,GrassNSampler,uv,pDx/max(Tiles.x,1.0),pDy/max(Tiles.x,1.0),true).rg;
float3 macroGrass = LPStochastic::tileBlend(GrassD,GrassDSampler,W.xy/2900.0+31.7,pDx/2900.0,pDy/2900.0,false).rgb;
float3 meanGrass = Texture2DSampleLevel(GrassD,GrassDSampler,float2(.5,.5),13).rgb;
float meanLuma = dot(meanGrass,float3(.2126,.7152,.0722));
grA *= lerp(1.0.xxx,meanLuma/max(meanGrass,1e-3),.65);
grA *= lerp(1.0.xxx,clamp(macroGrass/max(meanGrass,1e-3),.55,1.50),.48);
grA *= lerp(float3(.78,.92,.82),float3(1.02,1.08,.94),patch);
if(EcologyInfo.x>.5)
{
    float3 ecoTint=lerp(float3(1.10,1.03,.84),float3(.62,.88,.72),edgeEcology.r)*lerp(1.0,.72,edgeEcology.g);
    grA*=lerp(1.0.xxx,ecoTint,seamWeight);
    if(FieldInfo.x>.5)
        grA*=lerp(lerp(float3(1.10,1.03,.84),float3(.62,.88,.72),fieldGeology.a),1.0.xxx,seamWeight);
}
grN *= lerp(1.0,.65,smoothstep(10000,40000,length(Cam-W)));
float2 su = (W.xy + warp) / max(Tiles.y, 1.0);
float2 su2 = float2(su.x * 0.8 - su.y * 0.6, su.x * 0.6 + su.y * 0.8) * 0.43 + 0.31;
float3 soil = lerp(Texture2DSample(SoilD, SoilDSampler, su).rgb,
                  Texture2DSample(SoilD, SoilDSampler, su2).rgb, cell) * SoilTint.rgb;
float2 soilN = lerp(Texture2DSample(SoilN, SoilNSampler, su).rg,
                   Texture2DSample(SoilN, SoilNSampler, su2).rg, cell) * 2.0 - 1.0;
float3 albedo = lerp(soil, grA, grass);
float2 nxy = lerp(soilN, grN, grass) * 1.2;
Normal = normalize(float3(nxy.x, -nxy.y, 1.0));
float outcrop = AP::noise(W.xy / 1800.0 + 4.1) * 0.7 + AP::noise(W.xy / 500.0 + 8.2) * 0.3;
float stone = smoothstep(Steep.y, Steep.x, nw.z + (outcrop - 0.5) * 0.08) * saturate(Steep.w);
if(FieldInfo.x>.5) stone=saturate(fieldGeology.r);
stone = lerp(stone, saturate(edgeGeology.r) * saturate(Steep.w), seamWeight);
float2 ux = float2(W.z * sg.x, W.y) / max(Tiles.z, 1.0);
float2 uy = float2(W.x * sg.y, W.z) / max(Tiles.z, 1.0);
float2 uz = float2(-W.x * sg.z, W.y) / max(Tiles.z, 1.0);
float3 rock = AP::tri(RockD, RockDSampler, ux, uy, uz, bw);
float3 rockMean = Texture2DSampleLevel(RockD, RockDSampler, float2(0.5, 0.5), 13.0).rgb;
rock = rockMean * RockTint.rgb * max(1.0 + (rock / max(rockMean, 1e-3) - 1.0) * 1.3, 0.0);
float3 rockN = AP::triN(RockN, RockNSampler, ux, uy, uz, bw, nw, sg);
albedo = lerp(albedo, rock, stone);
Normal = normalize(lerp(Normal, normalize(mul(Parameters.TangentToWorld, rockN)), stone));
// Exact near threshold at the +/-1km seam; outer peaks can reach834m.
// Raise the distant snowline smoothly instead of whitening all low valleys.
float outer = smoothstep(FarSnow.z, max(FarSnow.z + 1.0, FarSnow.w), max(outside.x, outside.y));
float2 snowRange = lerp(Alpine.xy, FarSnow.xy, outer);
float snowRag = AP::noise(W.xy / 5200.0 + 3.7) * 0.7 + AP::noise(W.xy / 1400.0 + 9.2) * 0.3;
float snow = smoothstep(snowRange.x, max(snowRange.x + 1.0, snowRange.y), W.z + (snowRag - 0.5) * Alpine.z)
           * smoothstep(0.45, 0.85, nw.z) * saturate(Alpine.w);
// The relocated ridge belt must retain visible granite rather than become a
// solid white altitude cap. This opt-in outer retention is world-space and
// cannot alter the exact geology weight at the fixed boundary.
float retained = AP::noise(W.xy / max(SnowRetention.x, 1.0) + 41.2) * 0.7
               + AP::noise(W.xy / max(SnowRetention.y, 1.0) + 17.9) * 0.3;
snow *= lerp(1.0, smoothstep(SnowRetention.z, SnowRetention.z + 0.30, retained), saturate(SnowRetention.w));
if(FieldInfo.x>.5) snow=saturate(fieldGeology.g);
snow = lerp(snow, saturate(edgeGeology.g), seamWeight);
float2 suv = W.xy / max(Tiles.w, 1.0);
float3 snowD = Texture2DSample(SnowD, SnowDSampler, suv).rgb;
float2 snowRG = Texture2DSample(SnowN, SnowNSampler, suv).rg * 2.0 - 1.0;
float3 snowN = normalize(float3(snowRG.x, -snowRG.y, sqrt(saturate(1.0 - dot(snowRG, snowRG)))));
albedo = lerp(albedo, snowD, snow);
Normal = normalize(lerp(Normal, snowN, snow * 0.75));
Rough = lerp(lerp(0.92, 0.8, stone), 0.88, snow);
Spec = lerp(lerp(0.05, 0.22, stone), 0.18, snow);
return max(albedo, 0.0);
"""


# Reuse the exact tested stochastic kernel; this small master deliberately
# has no Landscape/biome inputs or layered-material vertex-mask assumptions.
PWR_ROCK_CODE = LAND_PBR_CODE[LAND_PBR_CODE.index("struct LPStochastic"):
                            LAND_PBR_CODE.index("// The deformation map")] + r"""
float3 nw=normalize(Nw);
float3 bw=pow(abs(nw),4.0);bw/=max(dot(bw,1.0.xxx),1e-5);
float tile=max(RockParams.x,100.0);
float2 ux=W.yz/tile,uy=W.xz/tile,uz=W.xy/tile;
float3 dx=ddx(W),dy=ddy(W),color=0;
float3 tx=float3(0,0,1),ty=tx,tz=tx;
[branch] if(bw.x>.001)
{
    color+=LPStochastic::rockColour(RockD,RockDSampler,ux,dx.yz/tile,dy.yz/tile)*bw.x;
    tx.xy=LPStochastic::tileBlend(RockN,RockNSampler,ux,dx.yz/tile,dy.yz/tile,true).rg*RockParams.z;
}
[branch] if(bw.y>.001)
{
    color+=LPStochastic::rockColour(RockD,RockDSampler,uy,dx.xz/tile,dy.xz/tile)*bw.y;
    ty.xy=LPStochastic::tileBlend(RockN,RockNSampler,uy,dx.xz/tile,dy.xz/tile,true).rg*RockParams.z;
}
[branch] if(bw.z>.001)
{
    color+=LPStochastic::rockColour(RockD,RockDSampler,uz,dx.xy/tile,dy.xy/tile)*bw.z;
    tz.xy=LPStochastic::tileBlend(RockN,RockNSampler,uz,dx.xy/tile,dy.xy/tile,true).rg*RockParams.z;
}
// Lift each sampled tangent perturbation into its projection's WORLD axes,
// then remove the geometric normal component. A flat map returns Nw exactly
// for every face orientation (including negative axes). The graph explicitly
// disables tangent-space normals, so Unreal applies no second transform.
float3 gradient=float3(0,tx.x,tx.y)*bw.x+float3(ty.x,0,ty.y)*bw.y+float3(tz.x,tz.y,0)*bw.z;
gradient-=nw*dot(gradient,nw);
Normal=normalize(nw+gradient);
Rough=clamp(RockParams.y,.65,.95);
return color*RockTint.rgb;
"""


def build_pwr_rock(defaults):
    m=fresh(ROOT,"M_CE_PWRRock",unreal.Material,unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model",unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    m.set_editor_property("used_with_nanite",True)
    m.set_editor_property("used_with_instanced_static_meshes",True)
    m.set_editor_property("used_with_static_lighting",False)
    m.set_editor_property("tangent_space_normal",False)
    g=Graph(m)
    inputs=[("W",g.node(unreal.MaterialExpressionWorldPosition,x=-2000),""),
            ("Nw",g.node(unreal.MaterialExpressionVertexNormalWS,x=-2000),""),
            ("RockTint",g.vector4("RockTint",(.8,.83,.84,1)),""),
            ("RockParams",g.vector4("RockParams",(650,.85,.75,0)),"")]
    for parameter,path,sampler in (("RockD","/Engine/EngineResources/DefaultTexture",unreal.MaterialSamplerType.SAMPLERTYPE_COLOR),
                                   ("RockN","/Engine/EngineMaterials/DefaultNormal",unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL)):
        texture=g.node(unreal.MaterialExpressionTextureObjectParameter,x=-1100,parameter_name=parameter,
                       texture=unreal.load_asset(path),sampler_type=sampler)
        texture.set_editor_property("sampler_source",unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        inputs.append((parameter,texture,""))
    c=g.custom(PWR_ROCK_CODE,inputs,description="PWR granite world projection")
    outputs=[]
    for name,kind in (("Normal",unreal.CustomMaterialOutputType.CMOT_FLOAT3),("Rough",unreal.CustomMaterialOutputType.CMOT_FLOAT1)):
        output=unreal.CustomOutput();output.set_editor_property("output_name",name);output.set_editor_property("output_type",kind);outputs.append(output)
    c.set_editor_property("additional_outputs",outputs)
    for pin,prop in (("",unreal.MaterialProperty.MP_BASE_COLOR),("Normal",unreal.MaterialProperty.MP_NORMAL),("Rough",unreal.MaterialProperty.MP_ROUGHNESS)):
        mel.connect_material_property(c,pin,prop)
    mel.recompile_material(m);eal.save_loaded_asset(m)


PWR_PAVING_CODE = r"""
// Native Diagonal maps, linear data, metre-scale world projection. This
// generated-geometry material has no vertex colour, COH, frost or wet inputs.
struct PWRPanel
{
    static float4 layout(float2 p, float2 size, float jointWidth, float4 pattern)
    {
        // Original staggered chamfered alloy plates. Cell identity varies
        // finish, while inset seams and triangular service panels provide
        // architecture-scale detail independent of the native fine scan.
        float row=floor(p.y/size.y);
        float2 q=p-float2(fmod(abs(row),2.0)*size.x*.5,0);
        float2 id=floor(q/size);
        float2 local=(frac(q/size)-.5)*size;
        float2 halfSize=size*.5;
        float bevel=clamp(pattern.x,0.0,min(size.x,size.y)*.05);
        float edge=min(min(halfSize.x-abs(local.x),halfSize.y-abs(local.y)),
                       (halfSize.x+halfSize.y-bevel-abs(local.x)-abs(local.y))*.70710678);
        float aa=max(max(length(ddx(p)),length(ddy(p))),1.0);
        float seam=1.0-smoothstep(jointWidth*.5-aa,jointWidth*.5+aa,edge);
        float inset=1.0-smoothstep(2.0-aa,2.0+aa,abs(edge-65.0));
        float hash=frac(sin(dot(id,float2(127.1,311.7)))*43758.5453);
        float variation=clamp(pattern.y,0.0,.03);
        float plate=lerp(1.0-variation,1.0+variation,hash);
        inset*=step(.72,hash);
        float service=1.0-smoothstep(2.0-aa,2.0+aa,abs(local.y-size.y*.26));
        service*=1.0-smoothstep(size.x*.18-aa,size.x*.18+aa,abs(local.x));
        service*=step(1.0-saturate(pattern.w),hash)*(1.0-seam);
        return float4(plate,seam,inset,service);
    }
};
float3 nw=normalize(Nw);
float3 weights=pow(abs(nw),8.0);
weights/=max(dot(weights,1.0.xxx),1e-5);
float tile=max(Paving.x,100.0);
float2 ux=W.yz/tile, uy=W.xz/tile, uz=float2(W.x,-W.y)/tile;
float4 data=Texture2DSample(PanelData,PanelDataSampler,ux)*weights.x
           +Texture2DSample(PanelData,PanelDataSampler,uy)*weights.y
           +Texture2DSample(PanelData,PanelDataSampler,uz)*weights.z;
float2 nx=Texture2DSample(PanelNormal,PanelNormalSampler,ux).rg*2.0-1.0;
float2 ny=Texture2DSample(PanelNormal,PanelNormalSampler,uy).rg*2.0-1.0;
float2 nz=Texture2DSample(PanelNormal,PanelNormalSampler,uz).rg*2.0-1.0;
float3 gradient=float3(0,nx.x,nx.y)*weights.x
               +float3(ny.x,0,ny.y)*weights.y
               +float3(nz.x,-nz.y,0)*weights.z;
gradient-=nw*dot(gradient,nw);
Normal=normalize(nw+gradient*Paving.w);
float2 panelSize=max(PanelLayout.xy,100.0.xx);
float4 plates=PWRPanel::layout(W.yz,panelSize,PanelLayout.z,Pattern)*weights.x
             +PWRPanel::layout(W.xz,panelSize,PanelLayout.z,Pattern)*weights.y
             +PWRPanel::layout(float2(W.x,-W.y),panelSize,PanelLayout.z,Pattern)*weights.z;
float seams=saturate(plates.g*PanelLayout.w);
float inset=saturate(plates.b*PanelLayout.w);
// ORHG: native red occlusion, green roughness, blue height. Height does
// not displace the existing collision/floor. Roughness cannot fall below .65.
Rough=clamp(Paving.y+(data.g-0.5)*0.12+seams*.12+inset*.03,0.65,0.90);
AO=lerp(1.0,data.r,0.35)*(1.0-seams*.25);
Metal=saturate(Paving.z)*(1.0-seams*.75);
float3 alloy=Tint.rgb*lerp(.94,1.04,data.g)*lerp(1.0,plates.r,PanelLayout.w);
alloy*=1.0-inset*.08-plates.a*PanelLayout.w*.06;
return alloy*(1.0-seams*clamp(Pattern.z,0.0,.25));
"""


def paving_graphic_code():
    """Keep the original shader byte-identical when the optional atlas is absent."""
    old = "return alloy*(1.0-seams*clamp(Pattern.z,0.0,.25));"
    if PWR_PAVING_CODE.count(old) != 1:
        raise RuntimeError("PWR paving graphic insertion point changed")
    return PWR_PAVING_CODE.replace(old, r"""
// Original albedo only: native fine normal/ORHG above remain unchanged.
// Texture uses mirrored addressing, so the imperfect source borders cannot
// create wrap discontinuities. There is no invented height or albedo-derived AO.
float graphicTile=max(Graphic.x,100.0);
float3 graphic=Texture2DSample(PanelGraphic,PanelGraphicSampler,W.yz/graphicTile).rgb*weights.x
              +Texture2DSample(PanelGraphic,PanelGraphicSampler,W.xz/graphicTile).rgb*weights.y
              +Texture2DSample(PanelGraphic,PanelGraphicSampler,float2(W.x,-W.y)/graphicTile).rgb*weights.z;
float graphicWeight=saturate(Graphic.y)*saturate(Graphic.z);
float3 finish=clamp(graphic/max(Graphic.w,.01),.28.xxx,1.6.xxx);
alloy*=lerp(1.0.xxx,finish,graphicWeight);
float graphicRough=clamp(Paving.y+(data.g-.5)*.12+seams*.10+inset*.02,.50,.82);
Rough=lerp(Rough,graphicRough,graphicWeight);
return alloy*(1.0-seams*clamp(Pattern.z,0.0,.25));
""")


def import_pwr_paving_graphic():
    """An explicit manifest opts into the unchanged image and UE build resize."""
    manifest = os.environ.get("MJ_PWR_PAVING_GRAPHIC", "")
    if not manifest:
        return None
    import sys
    import json
    sys.path.insert(0, os.path.abspath(os.path.join(os.path.dirname(__file__), "../../../tools/level")))
    from pwr_paving_graphic import load_graphic_manifest, digest
    source, spec = load_graphic_manifest(manifest)
    tex = import_texture(str(source), ROOT, "T_PWR_PavingGraphic")
    settings = {"srgb": True, "virtual_texture_streaming": False,
                "compression_settings": unreal.TextureCompressionSettings.TC_BC7,
                "power_of_two_mode": unreal.TexturePowerOfTwoSetting.RESIZE_TO_SPECIFIC_RESOLUTION,
                "resize_during_build_x": 1024, "resize_during_build_y": 1024,
                "mip_gen_settings": unreal.TextureMipGenSettings.TMGS_FROM_TEXTURE_GROUP,
                "address_x": unreal.TextureAddress.TA_MIRROR,
                "address_y": unreal.TextureAddress.TA_MIRROR,
                "lod_bias": 0, "max_texture_size": 1024, "never_stream": False}
    for key, value in settings.items():
        tex.set_editor_property(key, value)
    for key, expected in settings.items():
        if tex.get_editor_property(key) != expected:
            raise RuntimeError("Paving graphic import property differs: " + key)
    eal.save_loaded_asset(tex)
    readback = os.environ.get("MJ_PWR_PAVING_GRAPHIC_READBACK", "")
    if readback:
        report = {"schema": "pwr-paving-graphic-editor-v1", "manifest": os.path.abspath(manifest),
                  "manifest_sha256": digest(manifest), "source_sha256": digest(source),
                  "source_dimensions": spec["source"]["dimensions"], "build": spec["build"],
                  "package": tex.get_path_name(),
                  "properties": {key: str(tex.get_editor_property(key)) for key in settings},
                  "scope": "Saved source/import settings only; final cooked dimensions and mips require readback"}
        os.makedirs(os.path.dirname(os.path.abspath(readback)), exist_ok=True)
        with open(readback, "w", encoding="utf-8") as stream:
            json.dump(report, stream, indent=2)
            stream.write("\n")
    return tex


def build_pwr_paving(defaults):
    """Explicit PWR material from exported native textures; no layered MIC."""
    folder = os.environ.get("MJ_PWR_PAVING_TEXTURES", os.path.abspath(os.path.join(
        os.path.dirname(__file__), "../../../out/pwr/visual-v5/paving-materials-v3/textures")))
    files = [("PanelNormal", "diagonal-normal.png", "T_PWR_PavingNormal", True),
             ("PanelData", "diagonal-orhg.png", "T_PWR_PavingData", False)]
    if not all(os.path.isfile(os.path.join(folder,row[1])) for row in files):
        unreal.log_warning("PWR paving texture exports absent; optional PWR material skipped")
        return
    textures = {}
    for parameter, file, name, normal in files:
        tex = import_texture(os.path.join(folder,file), ROOT, name)
        tex.set_editor_property("srgb", False)
        tex.set_editor_property("virtual_texture_streaming", False)
        tex.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_NORMALMAP if normal
                                else unreal.TextureCompressionSettings.TC_MASKS)
        tex.set_editor_property("flip_green_channel", False) # exported UE/DirectX normal remains UE
        tex.set_editor_property("mip_gen_settings", unreal.TextureMipGenSettings.TMGS_FROM_TEXTURE_GROUP)
        eal.save_loaded_asset(tex)
        textures[parameter] = tex
    graphic = import_pwr_paving_graphic()
    if graphic is not None:
        textures["PanelGraphic"] = graphic
    m = fresh(ROOT, "M_CE_PWRPaving", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    m.set_editor_property("used_with_nanite", True)
    m.set_editor_property("used_with_static_lighting", False)
    m.set_editor_property("tangent_space_normal", False)
    g = Graph(m)
    inputs = [("W", g.node(unreal.MaterialExpressionWorldPosition,x=-2000),""),
              ("Nw",g.node(unreal.MaterialExpressionVertexNormalWS,x=-2000),""),
              ("Tint",g.vector4("PavingTint",(.38,.40,.38,1)),""),
              ("Paving",g.vector4("PavingParams",(400,.74,.25,.35)),""),
              ("PanelLayout",g.vector4("PavingLayout",(2400,3600,3.5,1)),""),
              ("Pattern",g.vector4("PavingPattern",(30,.03,.18,.25)),"")]
    if graphic is not None:
        inputs.append(("Graphic",g.vector4("PavingGraphic",(1200,0,1,.19)),""))
    for parameter, texture in textures.items():
        sampler = (unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL if parameter=="PanelNormal" else
                   unreal.MaterialSamplerType.SAMPLERTYPE_COLOR if parameter=="PanelGraphic" else
                   unreal.MaterialSamplerType.SAMPLERTYPE_MASKS)
        t = g.node(unreal.MaterialExpressionTextureObjectParameter,x=-1100,parameter_name=parameter,
                   texture=texture,sampler_type=sampler)
        t.set_editor_property("sampler_source",unreal.SamplerSourceMode.SSM_FROM_TEXTURE_ASSET if parameter=="PanelGraphic"
                              else unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        inputs.append((parameter,t,""))
    c = g.custom(paving_graphic_code() if graphic is not None else PWR_PAVING_CODE,inputs,
                 description="matte PWR alloy; native Diagonal maps and optional original albedo")
    outputs=[]
    for name,kind in (("Normal",unreal.CustomMaterialOutputType.CMOT_FLOAT3),("Rough",unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                      ("AO",unreal.CustomMaterialOutputType.CMOT_FLOAT1),("Metal",unreal.CustomMaterialOutputType.CMOT_FLOAT1)):
        output=unreal.CustomOutput();output.set_editor_property("output_name",name);output.set_editor_property("output_type",kind)
        outputs.append(output)
    c.set_editor_property("additional_outputs",outputs)
    for pin,prop in (("",unreal.MaterialProperty.MP_BASE_COLOR),("Normal",unreal.MaterialProperty.MP_NORMAL),
                     ("Rough",unreal.MaterialProperty.MP_ROUGHNESS),("AO",unreal.MaterialProperty.MP_AMBIENT_OCCLUSION),
                     ("Metal",unreal.MaterialProperty.MP_METALLIC)):
        mel.connect_material_property(c,pin,prop)
    mel.recompile_material(m);eal.save_loaded_asset(m)


def build_alpine_apron(defaults):
    """PWR's opaque world-space apron; runtime supplies native stock textures.

    Optional linear/clamped geology weights bridge the fixed Landscape edge.
    No visibility mask, object-local projection, displacement or emissive fill.
    """
    m = fresh(ROOT, "M_CE_AlpineApron", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    m.set_editor_property("used_with_nanite", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    albedo_default = unreal.load_asset("/Engine/EngineResources/DefaultTexture")
    normal_default = unreal.load_asset("/Engine/EngineMaterials/DefaultNormal")
    inputs = [("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
              ("Nw", g.node(unreal.MaterialExpressionVertexNormalWS, x=-2000), ""),
              ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), "")]
    geology = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100,
                     parameter_name="ApronGeology", texture=defaults["T_CE_White"],
                     sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    geology.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    inputs.append(("Geology", geology, ""))
    ecology = g.node(unreal.MaterialExpressionTextureObjectParameter,x=-1100,
                     parameter_name="ApronEcology",texture=defaults["T_CE_White"],
                     sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    ecology.set_editor_property("sampler_source",unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    inputs.append(("Ecology",ecology,""))
    inputs.append(("EcologyInfo",g.vector4("ApronEcologyInfo",(0,0,0,0)),""))
    field_file=os.environ.get("MJ_PWR_APRON_FIELD","")
    field_texture=defaults["T_CE_White"]
    if os.path.isfile(field_file):
        field_texture=import_texture(field_file,ROOT,"T_PWR_ApronField")
        field_texture.set_editor_property("srgb",False)
        field_texture.set_editor_property("virtual_texture_streaming",False)
        field_texture.set_editor_property("compression_settings",unreal.TextureCompressionSettings.TC_VECTOR_DISPLACEMENTMAP)
        field_texture.set_editor_property("mip_gen_settings",unreal.TextureMipGenSettings.TMGS_FROM_TEXTURE_GROUP)
        eal.save_loaded_asset(field_texture)
    field_node=g.node(unreal.MaterialExpressionTextureObjectParameter,x=-1100,
                      parameter_name="ApronField",texture=field_texture,
                      sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    field_node.set_editor_property("sampler_source",unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS)
    inputs.append(("Field",field_node,""))
    inputs.append(("FieldInfo",g.vector4("ApronFieldInfo",(0,0,0,0)),""))
    inputs.append(("FieldRect",g.vector4("ApronFieldRect",(-400000,-400000,800000,800000)),""))

    for stem in ("Grass", "Soil", "Rock", "Snow"):
        for suffix, default, sampler in (("D", albedo_default, unreal.MaterialSamplerType.SAMPLERTYPE_COLOR),
                                         ("N", normal_default, unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL)):
            name = stem + suffix
            t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name=name,
                       texture=default, sampler_type=sampler)
            t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
            inputs.append((name, t, ""))
    for name, param, value in (
            ("GrassTint", "GrassTint", (0.40, 0.62, 0.36, 1.0)),
            ("SoilTint", "SoilTint", (0.70, 0.68, 0.61, 1.0)),
            ("RockTint", "RockTint", (0.80, 0.83, 0.84, 1.0)),
            ("Tiles", "ApronTiles", (240.0, 220.0, 650.0, 450.0)),
            ("Steep", "GroundSteep", (0.72, 0.94, 650.0, 1.0)),
            ("Alpine", "LandAlpine", (19000.0, 27000.0, 1800.0, 1.0)),
            ("Extent", "ApronExtent", (0.0, 0.0, 100000.0, 100000.0)),
            ("GeologyRect", "ApronGeologyRect", (-100000.0, -100000.0, 200000.0, 200000.0)),
            ("GeologyBlend", "ApronGeologyBlend", (0.0, 15000.0, 0.72, 0.0)),
            ("GeologyMix", "ApronGeologyMix", (0.20, 0.75, 0.80, 0.65)),
            ("SnowRetention", "ApronSnowRetention", (6500.0, 1800.0, 0.40, 0.0)),
            ("FarSnow", "ApronFarSnow", (35000.0, 65000.0, 100000.0, 250000.0))):
        inputs.append((name, g.vector4(param, value), ""))
    c = g.custom(ALPINE_APRON_CODE, inputs, description="world-space alpine surround")
    outs = []
    for name, kind in (("Normal", unreal.CustomMaterialOutputType.CMOT_FLOAT3),
                       ("Rough", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("Spec", unreal.CustomMaterialOutputType.CMOT_FLOAT1)):
        o = unreal.CustomOutput()
        o.set_editor_property("output_name", name)
        o.set_editor_property("output_type", kind)
        outs.append(o)
    c.set_editor_property("additional_outputs", outs)
    mel.connect_material_property(c, "", unreal.MaterialProperty.MP_BASE_COLOR)
    mel.connect_material_property(c, "Normal", unreal.MaterialProperty.MP_NORMAL)
    mel.connect_material_property(c, "Rough", unreal.MaterialProperty.MP_ROUGHNESS)
    mel.connect_material_property(c, "Spec", unreal.MaterialProperty.MP_SPECULAR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


CLIFF_PBR_CODE = r"""
// A converted map's cliffs drawn in the game's own rock (M_CE_CliffPBR).
// (Textures through Texture2DSample, never .Sample(): the ray tracing hit
// shaders cannot take derivatives, and the macro samples a level there.)
//
// CE's cliff base map is a 1024 x 256 strip stretched over 20 m walls, so
// the rock comes from Megascans surfaces mapped from three sides in world
// space (triplanar: nothing stretches on a vertical face), at two scales
// (RockA, the grain; RockB over metres, which breaks up CE's flat facets),
// lit by Unreal as the B30 ground is. CE's colours stay as a little banding
// (Look.y), its lightmap as soft occlusion (Look.z).
//
// Where the wall meets the ground it blends into it, from the landscape's
// edge map (build_landscape.py edge_bake: R the ground's height at the top
// of the wall, A at its foot, over EdgeRange): under the lip the plateau's
// grass runs over the edge as turf with a ragged hem, then a band of bare
// earth, then moss and water stains run down the rock; at the foot the sand
// banks up against it and the rock darkens where it meets it.
struct CLF
{
    static float noise(float2 p)
    {
        float2 i = floor(p), f = frac(p);
        f = f * f * (3.0 - 2.0 * f);
        float a = frac(sin(dot(i, float2(127.1, 311.7))) * 43758.5453);
        float b = frac(sin(dot(i + float2(1, 0), float2(127.1, 311.7))) * 43758.5453);
        float c = frac(sin(dot(i + float2(0, 1), float2(127.1, 311.7))) * 43758.5453);
        float d = frac(sin(dot(i + float2(1, 1), float2(127.1, 311.7))) * 43758.5453);
        return lerp(lerp(a, b, f.x), lerp(c, d, f.x), f.y);
    }
    // The three projections of world position W at T cm a tile, mirrored so
    // no face reads backwards.
    static void uvs(float3 W, float3 sgn, float T, out float2 ux, out float2 uy, out float2 uz)
    {
        ux = float2(W.z * sgn.x, W.y) / T;
        uy = float2(W.x * sgn.y, W.z) / T;
        uz = float2(-W.x * sgn.z, W.y) / T;
    }
    static float4 tri(Texture2D D, SamplerState S, float2 ux, float2 uy, float2 uz, float3 bw)
    {
        return Texture2DSample(D, S, ux) * bw.x + Texture2DSample(D, S, uy) * bw.y + Texture2DSample(D, S, uz) * bw.z;
    }
    // A normal map from three sides, whiteout-blended onto the surface's
    // normal n (Golus), in world space; k scales its slopes.
    static float3 triN(Texture2D N, SamplerState S, float2 ux, float2 uy, float2 uz, float3 bw, float3 n,
                       float3 sgn, float k)
    {
        float3 tx = float3((Texture2DSample(N, S, ux).rg * 2.0 - 1.0) * k, 1.0);
        float3 ty = float3((Texture2DSample(N, S, uy).rg * 2.0 - 1.0) * k, 1.0);
        float3 tz = float3((Texture2DSample(N, S, uz).rg * 2.0 - 1.0) * k, 1.0);
        tx = float3(tx.xy + n.zy, abs(n.x) * tx.z);
        ty = float3(ty.xy + n.xz, abs(n.y) * ty.z);
        tz = float3(tz.xy + n.xy, abs(n.z) * tz.z);
        tx.z *= sgn.x; ty.z *= sgn.y; tz.z *= sgn.z;
        return normalize(tx.zyx * bw.x + ty.xzy * bw.y + tz.xyz * bw.z);
    }
    // No visible repeat (Quilez's texture variation): a slow noise over the
    // tile coordinates picks, per region, a random offset of the tile, and
    // where the noise steps to the next offset the two blend along the
    // rock's own features (the colour difference). A whole cliff of one
    // Megascans tile read as a grid of the same boulders (2026-10-12).
    // The blend has no weight at a step, so the quad derivatives jumping
    // there leave no seam; no ddx, so the ray tracing hit shaders compile.
    // V: amount (0 plain tiling), noise frequency (per tile), steps.
    static void vary(float2 uv, float3 V, out float2 oa, out float2 ob, out float f)
    {
        float k = noise(uv * V.y) * V.z;
        float i = floor(k);
        f = frac(k);
        oa = frac(sin(float2(i, i + 0.37) * float2(127.1, 311.7)) * 43758.5453) * V.x;
        ob = frac(sin(float2(i + 1.0, i + 1.37) * float2(127.1, 311.7)) * 43758.5453) * V.x;
    }
    // One projection of a surface (albedo, ORHG, normal xy in -1..1), varied.
    static void one(Texture2D D, SamplerState DS, Texture2D O, SamplerState OS, Texture2D N, SamplerState NS,
                    float2 uv, float3 V, out float3 d, out float4 o, out float2 nxy)
    {
        float2 oa, ob; float f;
        vary(uv, V, oa, ob, f);
        float3 da = Texture2DSample(D, DS, uv + oa).rgb;
        float3 db = Texture2DSample(D, DS, uv + ob).rgb;
        float w = smoothstep(0.2, 0.8, f - 0.15 * dot(da - db, 1.0.xxx));
        d = lerp(da, db, w);
        o = lerp(Texture2DSample(O, OS, uv + oa), Texture2DSample(O, OS, uv + ob), w);
        nxy = lerp(Texture2DSample(N, NS, uv + oa).rg, Texture2DSample(N, NS, uv + ob).rg, w) * 2.0 - 1.0;
    }
    // A surface from three sides, varied; a side under 2% of the blend is
    // skipped (most of a wall faces one way) and the rest renormalised.
    static void rock(Texture2D D, SamplerState DS, Texture2D O, SamplerState OS, Texture2D N, SamplerState NS,
                     float2 ux, float2 uy, float2 uz, float3 bw, float3 n, float3 sgn, float k, float3 V,
                     out float3 d, out float4 o, out float3 nw)
    {
        float3 dx = 0, dy = 0, dz = 0;
        float4 ox = 0, oy = 0, oz = 0;
        float2 nx = 0, ny = 0, nz = 0;
        float3 w = bw * step(0.02, bw);
        w /= max(w.x + w.y + w.z, 1e-4);
        [branch] if (w.x > 0.0) one(D, DS, O, OS, N, NS, ux, V, dx, ox, nx);
        [branch] if (w.y > 0.0) one(D, DS, O, OS, N, NS, uy, V, dy, oy, ny);
        [branch] if (w.z > 0.0) one(D, DS, O, OS, N, NS, uz, V, dz, oz, nz);
        d = dx * w.x + dy * w.y + dz * w.z;
        o = ox * w.x + oy * w.y + oz * w.z;
        float3 tx = float3(nx * k, 1.0), ty = float3(ny * k, 1.0), tz = float3(nz * k, 1.0);
        tx = float3(tx.xy + n.zy, abs(n.x) * tx.z);
        ty = float3(ty.xy + n.xz, abs(n.y) * ty.z);
        tz = float3(tz.xy + n.xy, abs(n.z) * tz.z);
        tx.z *= sgn.x; ty.z *= sgn.y; tz.z *= sgn.z;
        nw = normalize(tx.zyx * w.x + ty.xzy * w.y + tz.xyz * w.z);
    }
};

float3 n = normalize(Nw);
float3 sgn = float3(n.x < 0 ? -1.0 : 1.0, n.y < 0 ? -1.0 : 1.0, n.z < 0 ? -1.0 : 1.0);
float3 bw = pow(abs(n), Tiles.w);
bw /= max(bw.x + bw.y + bw.z, 1e-4);

float2 ux, uy, uz;
float3 aA, aB, nA, nB;
float4 oA, oB;
CLF::uvs(W, sgn, Tiles.x, ux, uy, uz);
CLF::rock(RockAD, RockADSampler, RockAO, RockAOSampler, RockAN, RockANSampler, ux, uy, uz, bw, n, sgn, Look.x,
          Vary.xyz, aA, oA, nA);
// The large rock's variation on a noise of its own (offset), so the two
// scales do not step together.
CLF::uvs(W, sgn, Tiles.y, ux, uy, uz);
CLF::rock(RockBD, RockBDSampler, RockBO, RockBOSampler, RockBN, RockBNSampler, ux + 17.3, uy + 17.3, uz + 17.3,
          bw, n, sgn, Look.x, Vary.xyz, aB, oB, nB);

// The large rock over patches, the fine one in between, its shapes (normal)
// always under the grain's.
float patch = smoothstep(0.35, 0.65, CLF::noise(W.xy / Tiles.z + W.z / (Tiles.z * 1.7))) * Mix.x;
float3 meanA = Texture2DSampleLevel(RockAD, RockADSampler, float2(0.5, 0.5), 13.0).rgb;
float3 meanB = Texture2DSampleLevel(RockBD, RockBDSampler, float2(0.5, 0.5), 13.0).rgb;
float3 rel = lerp(aA / max(meanA, 1e-3), aB / max(meanB, 1e-3), patch);
// Far away the large rock read three times larger takes over (Far: from,
// to cm), so the grain's repeat does not show across a whole cliff face.
float far = smoothstep(Far.x, Far.y, length(Cam - W));
if (far > 0.0)
{
    CLF::uvs(W, sgn, Tiles.y * 3.0, ux, uy, uz);
    float3 aF = CLF::tri(RockBD, RockBDSampler, ux, uy, uz, bw).rgb;
    rel = lerp(rel, aF / max(meanB, 1e-3), far * 0.7);
}
rel = max(1.0 + (rel - 1.0) * Look.w, 0.0);
// Weathering: streaks running down the face metres wide, darker and lighter
// (Far.z strength), as rain and salt leave them.
float wx = (W.x + W.y) / 350.0 + n.x * 2.0;
float streaks = CLF::noise(float2(wx, W.z / 2500.0)) * 0.65 + CLF::noise(float2(wx * 3.1, W.z / 900.0)) * 0.35;
rel *= lerp(1.0, 0.7 + 0.55 * streaks, Far.z);
float3 Nr = normalize(nA + (nB - n) * Mix.y);

// CE's colour (its base map by its own UVs, gamma), as a little banding;
// RockTint the rest.
float3 ce = pow(max(Texture2DSample(Base, BaseSampler, TC0).rgb, 1e-3), 2.2);
float3 rockCol = lerp(lerp(meanA, meanB, patch) * RockTint.rgb, ce * Mix.z, Look.y);
float3 albedo = rockCol * rel;
// Roughness into RoughR's range: the surfaces' ORHG green read glossy (wet
// black patches in the shade).
float rough = lerp(RoughR.x, RoughR.y, lerp(oA.g, oB.g, patch));
float ao = lerp(oA.r, oB.r, patch);

// Where the wall meets the ground.
float turf = 0.0, soil = 0.0, streak = 0.0, sand = 0.0, contact = 0.0;
float rag = CLF::noise(float2((W.x + W.y) / 80.0, W.z / 60.0)) * 0.6 + CLF::noise(float2((W.x - W.y) / 23.0, W.z / 19.0)) * 0.4;
if (EdgeRange.y > EdgeRange.x)
{
    float4 e = Texture2DSampleLevel(Edge, EdgeSampler, (W.xy - EdgeRect.xy) / EdgeRect.zw, 0);
    float below = lerp(EdgeRange.x, EdgeRange.y, e.r) - W.z;   // cm under the lip
    float above = W.z - lerp(EdgeRange.x, EdgeRange.y, e.a);   // cm over the foot
    // A wall reaching above all the ground near it (a stack's crown) has no lip.
    // No lip within reach (R 0: a wall leaning back from the ground under
    // it), no drape; a wall reaching above its lip (a stack's crown) neither.
    // Only up to 60 cm above the lip: a wall rising from a plateau (a tower
    // over its lip) took turf as green slabs metres up.
    float lipOn = smoothstep(-60.0, -15.0, below) * step(0.004, e.r);
    // Only where the lip map is flat: where it ramps from a plateau's texel
    // to a low one, "just under the lip" is a contour running straight down
    // a tall face, and the soil, turf and stains drew it as a hairline the
    // height of the wall (Zanzibar's boulders, 2026-11-14).
    {
        float ew, eh;
        Edge.GetDimensions(ew, eh);
        float2 euv = (W.xy - EdgeRect.xy) / EdgeRect.zw;
        float ex = Texture2DSampleLevel(Edge, EdgeSampler, euv + float2(1.0 / ew, 0.0), 0).r;
        float ey = Texture2DSampleLevel(Edge, EdgeSampler, euv + float2(0.0, 1.0 / eh), 0).r;
        float ex2 = Texture2DSampleLevel(Edge, EdgeSampler, euv - float2(1.0 / ew, 0.0), 0).r;
        float ey2 = Texture2DSampleLevel(Edge, EdgeSampler, euv - float2(0.0, 1.0 / eh), 0).r;
        float lipStep = max(max(abs(ex - e.r), abs(ey - e.r)), max(abs(ex2 - e.r), abs(ey2 - e.r)))
                        * (EdgeRange.y - EdgeRange.x);
        lipOn *= 1.0 - smoothstep(60.0, 150.0, lipStep);
    }
    float t = Drape.x * (0.3 + 1.4 * rag);
    // Only on a wall (steep) right under an edge (the lip mask): a sloping
    // rock face crossing the lip's height drew the rim as a green hairline.
    float wallness = 1.0 - smoothstep(0.45, 0.7, n.z);
    turf = (1.0 - smoothstep(t * 0.7, t, below)) * lipOn * wallness * smoothstep(0.25, 0.6, e.g);
    float d = Drape.y * (0.4 + 1.2 * rag);
    soil = (1.0 - smoothstep(d * 0.5, d, below)) * lipOn * (1.0 - turf);
    // Stains: runs straight down from the lip, fading over Drape.z.
    float run = CLF::noise(float2((W.x + W.y) / 38.0 + n.x * 3.0, W.z / 1400.0));
    streak = smoothstep(0.55, 0.9, run) * (1.0 - smoothstep(0.0, Drape.z, below)) * step(0.0, below) * lipOn
             * (1.0 - turf - soil);
    // The foot: sand banked against the rock, ragged, and contact shade;
    // only where the foot is well under the lip (a wall's top, the beach
    // too far out for the map, read its own plateau as the foot and was
    // painted as sand).
    float footOn = smoothstep(150.0, 300.0, below + above) * step(0.004, e.a) * step(0.004, e.r);
    float sb = Foot.x * (0.4 + 1.2 * rag);
    sand = (1.0 - smoothstep(sb * 0.6, sb, above)) * footOn;
    contact = (1.0 - smoothstep(0.0, Foot.y, above)) * footOn;
}
// Grass on ledges that look up (a boulder's top is all grass; a ledge
// part-way, its edge ragged), by the surface's own normal, not the rock's
// bumps (with them, every up-facing seam of the rock drew a green hairline).
// (Ledge.x 0: a structure's wall, whose floors are not ledges of turf.)
turf = max(turf, smoothstep(0.7, 0.88, n.z + (rag - 0.5) * 0.2) * Ledge.x);
// Rock, not turf, where CE's light is all but gone (its lightmap's
// luminance, gamma 0.12 to 0.3, linear about 0.01 to 0.07): a tunnel's
// floor, where the scatter grows no grass under the roof (scatter_foliage
// CoverGrid; the game's grass, lit by Unreal alone, stood black), and
// Death Island's tunnel floor read as a bare lawn (2026-10-15). (Soil there,
// lit by Unreal alone, was a flat near-black like water; at gamma 0.26 to
// 0.53 dusk-side ledges lost their turf too.)
if (LMLevels.y > LMLevels.x && CladLight.a < 1.5)
{
    float lmT = dot(Texture2DSample(LM, LMSampler, TC1).rgb, float3(0.2126, 0.7152, 0.0722));
    turf *= smoothstep(0.12, 0.3, lmT);
}
turf *= Drape.w; soil *= Drape.w; streak *= Drape.w; sand *= Foot.w;

if (turf + soil > 0.002)
{
    CLF::uvs(W, sgn, 300.0, ux, uy, uz);
    float3 gA = CLF::tri(GrassD, GrassDSampler, ux, uy, uz, bw).rgb * GrassTint.rgb;
    float3 gN = CLF::triN(GrassN, GrassNSampler, ux, uy, uz, bw, n, sgn, 1.0);
    CLF::uvs(W, sgn, 250.0, ux, uy, uz);
    float3 sA = CLF::tri(SoilD, SoilDSampler, ux, uy, uz, bw).rgb;
    float4 sO = CLF::tri(SoilO, SoilOSampler, ux, uy, uz, bw);
    float3 sN = CLF::triN(SoilN, SoilNSampler, ux, uy, uz, bw, n, sgn, 1.0);
    albedo = lerp(lerp(albedo, sA, soil), gA, turf);
    Nr = normalize(lerp(lerp(Nr, sN, soil), gN, turf));
    rough = lerp(lerp(rough, lerp(RoughR.x, RoughR.y, sO.g), soil), 0.85, turf);
    ao = lerp(lerp(ao, sO.r, soil), ao * 0.9, turf);
}
// Stains: darker, a little green, rougher where moss holds.
albedo *= lerp(1.0.xxx, float3(0.55, 0.6, 0.45), streak);
// The foot: the beach's own sand over the rock, on banks only (a flat
// colour on a vertical face read as a pale, featureless patch), and the
// shade where the two meet.
sand *= smoothstep(0.2, 0.5, n.z);
if (sand > 0.002)
{
    CLF::uvs(W, sgn, 250.0, ux, uy, uz);
    float3 sA = CLF::tri(SandD, SandDSampler, ux, uy, uz, bw).rgb * SandCol.rgb;
    albedo = lerp(albedo, sA, sand);
}
Nr = normalize(lerp(Nr, n, sand * 0.7));
rough = lerp(rough, 0.9, sand);
ao *= 1.0 - Foot.z * contact;

// CE's baked light: as occlusion (overhangs and clefts keep their shade),
// and its colour (CETint.x): the original's dusk light, purple in the shade
// and warm in the sun, which CE's own surfaces beside the rock (the bases,
// the arch) still carry. Its chroma only, so Unreal's sun still shades.
float occ = 1.0;
float3 ceLight = 1.0.xxx;
// A cladding rock with its own CE light (CladLight.a 2: scatter_foliage's
// lightmap sample where it sits, as custom primitive data 0..2) is shaded
// as the wall under it is, colour and shade; one colour a group (the k-means
// centre) left rocks in a wall's shade lit and tinted blue (2026-10-13).
bool cladLM = CladLight.a > 1.5;
if (LMLevels.y > LMLevels.x)
{
    if (BakeAO.x > 0.0) ao *= pow(saturate(Texture2DSample(Bake, BakeSampler, TC1).r), BakeAO.x);
    float3 lmc = cladLM ? CladLM : Texture2DSample(LM, LMSampler, TC1).rgb;
    float lm = dot(lmc, float3(0.2126, 0.7152, 0.0722));
    occ = saturate((lm - LMLevels.x * 0.5) / max(LMLevels.y - LMLevels.x * 0.5, 1e-3));
    ao *= lerp(1.0, 0.3 + 0.7 * occ, Look.z);
    float3 lin = pow(max(lmc, 1e-3), 2.2);
    ceLight = clamp(lin / max(dot(lin, float3(0.2126, 0.7152, 0.0722)), 1e-3), 0.4, 2.0);
}
// A cladding rock (scatter_foliage's cladding: a mesh actor, no lightmap
// page) takes the CE light of the walls it sits on from its group
// (CladLight: rgb, negative when none). (Not instance data: this game's
// renderer drew our materials black on instanced meshes.)
if (CladLight.r >= 0.0 && !cladLM)
{
    ceLight = clamp(CladLight.rgb, 0.4, 2.0);
}
albedo *= lerp(1.0.xxx, ceLight, CETint.x);
// No albedo over 0.9: CE's light colour can lift a channel past 1, and Lumen
// bounced such a surface into a runaway orange flood over the whole scene
// (3,000 cladding rocks, 2026-10-12).
albedo = min(albedo, 0.9);

// Wet rock just over the sea.
if (Sea.w > 0.5)
{
    float wet = 1.0 - smoothstep(0.0, Sea.z, W.z - Sea.x);
    albedo *= lerp(1.0, 0.55, wet);
    rough = lerp(rough, 0.3, wet);
}

// Fill (Fill.rgb x Fill.a): the light the sunlit sand throws back onto the
// rock. This scene's sky light alone left a wall in shade black, where CE's
// lightmap had lit it; strongest on faces that look out and down, a little
// of CE's shade in it.
// FillDir: the fill's share on a wall, and its change towards faces that
// look up (negative: towards faces that look down, a bounce off the sand;
// on rocks part-way up a wall that lit their undersides brighter than the
// wall, 2026-10-13).
float facing = max(FillDir.x + FillDir.y * Nr.z, 0.0);
Emissive = max(albedo, 0.0) * Fill.rgb * Fill.a * facing * ao * lerp(1.0, 0.5 + 0.5 * occ, Look.z);
// The fill is emissive, so nothing occludes it: no screen-space or Lumen
// occlusion darkens a corner it lights (Zanzibar's walls, 2026-11-12).
// FillDir.z: how far it follows the map's own baked shade (the lightmap's
// corners and overhangs), FillDir.w that shade's power (0: 1).
Emissive *= lerp(1.0, pow(occ, FillDir.w > 0.0 ? FillDir.w : 1.0), FillDir.z);
// BakeAO.y: the fill only where the sky does not reach, from the bake's B
// (sky visibility, 1 open): with a real sky light (the sun lighting the
// atmosphere), Lumen lights the open walls and the fill keeps the rooms
// it cannot (Zanzibar, 2026-11-13). 0: the fill everywhere.
if (BakeAO.y > 0.0) Emissive *= saturate(1.0 - Texture2DSample(Bake, BakeSampler, TC1).b * BakeAO.y);
// Indoors (Indoor.x: the loader's cliff.indoor gain times the scene's light
// scale): CE's lightmap is the light, as CE drew it (lightmap times colour,
// linear). A tunnel has no sun, and lit by Unreal alone (a few placed
// lights, no fill) Rat Race's rock went near black (2026-10-17).
if (Indoor.x > 0.0)
{
    float3 lmLin = pow(max(Texture2DSample(LM, LMSampler, TC1).rgb, 1e-4), 2.2);
    Emissive += max(albedo, 0.0) * lmLin * Indoor.x * ao;
}

Normal = Nr;
Rough = saturate(rough);
AO = saturate(ao);
return max(albedo, 0.0);
"""


# Nanite tessellation's height for M_CE_CliffTess: the cliff rock's own
# height maps (ORHG blue) sampled as M_CE_CliffPBR samples their colour
# (CLF::uvs, CLF::vary, the same Tiles and Vary), so bumps sit under their
# own shading. The large rock leads (the grain's three-metre tile as height
# read as spikes). VC is the vertex colour: tools/level/cliff_mesh.py's
# distance from the cliffs' border, so nothing moves where the wall meets
# the ground. Disp: amount (0..1 of the material's magnitude), cm per mip
# step. Out 0..1 about the DisplacementScaling centre (0.5). Explicit mips:
# displacement runs in the rasterizer, with no derivatives.
CLIFF_DISPLACE_CODE = r"""
struct CLD
{
    static float noise(float2 p)
    {
        float2 i = floor(p), f = frac(p);
        f = f * f * (3.0 - 2.0 * f);
        float a = frac(sin(dot(i, float2(127.1, 311.7))) * 43758.5453);
        float b = frac(sin(dot(i + float2(1, 0), float2(127.1, 311.7))) * 43758.5453);
        float c = frac(sin(dot(i + float2(0, 1), float2(127.1, 311.7))) * 43758.5453);
        float d = frac(sin(dot(i + float2(1, 1), float2(127.1, 311.7))) * 43758.5453);
        return lerp(lerp(a, b, f.x), lerp(c, d, f.x), f.y);
    }
    static float h(Texture2D O, SamplerState S, float2 uv, float3 V, float mip)
    {
        float k = noise(uv * V.y) * V.z;
        float i = floor(k), f = frac(k);
        float2 oa = frac(sin(float2(i, i + 0.37) * float2(127.1, 311.7)) * 43758.5453) * V.x;
        float2 ob = frac(sin(float2(i + 1.0, i + 1.37) * float2(127.1, 311.7)) * 43758.5453) * V.x;
        float w = smoothstep(0.2, 0.8, f);
        return lerp(Texture2DSampleLevel(O, S, uv + oa, mip).b, Texture2DSampleLevel(O, S, uv + ob, mip).b, w);
    }
    static float tri(Texture2D O, SamplerState S, float3 W, float3 sgn, float3 bw, float T, float off, float3 V,
                     float mip)
    {
        float2 ux = float2(W.z * sgn.x, W.y) / T + off;
        float2 uy = float2(W.x * sgn.y, W.z) / T + off;
        float2 uz = float2(-W.x * sgn.z, W.y) / T + off;
        return h(O, S, ux, V, mip) * bw.x + h(O, S, uy, V, mip) * bw.y + h(O, S, uz, V, mip) * bw.z;
    }
};
float3 n = normalize(Nw);
float3 sgn = float3(n.x < 0 ? -1.0 : 1.0, n.y < 0 ? -1.0 : 1.0, n.z < 0 ? -1.0 : 1.0);
float3 bw = pow(abs(n), Tiles.w);
bw /= max(bw.x + bw.y + bw.z, 1e-4);
float mip = clamp(log2(max(length(Cam - W), 1.0) / max(Disp.y, 1.0)), 0.0, 10.0);
float hA = CLD::tri(RockAO, RockAOSampler, W, sgn, bw, Tiles.x, 0.0, Vary.xyz, mip);
float hB = CLD::tri(RockBO, RockBOSampler, W, sgn, bw, Tiles.y, 17.3, Vary.xyz, mip);
float hgt = lerp(hA, hB, 0.7);
return 0.5 + (hgt - 0.5) * Disp.x * saturate(VC.r);
"""


def cpd3(g):
    """Custom primitive data 0, 1 and 2 as a float3: a vector parameter
    reading the component's data (5.5 has no node of its own for it)."""
    return g.node(unreal.MaterialExpressionVectorParameter, x=-2000, parameter_name="CladLMData",
                  default_value=unreal.LinearColor(1.0, 1.0, 1.0, 1.0), use_custom_primitive_data=True,
                  primitive_data_index=0)


def build_cliff_pbr(defaults, name="M_CE_CliffPBR", tessellate=False, shade_uv=False):
    """M_CE_CliffPBR (CLIFF_PBR_CODE): a converted map's cliff slots in the
    game's own rock, triplanar and lit by Unreal. MJOLNIRLevelLoader sets the
    rock surfaces (game textures) and each slot's own base map and lightmap
    page at runtime (Land.cliffs).

    With `tessellate`, M_CE_CliffTess: the same, for the cliffs as a Nanite
    mesh of their own (tools/level/cliff_mesh.py), displaced by the rock's
    height (CLIFF_DISPLACE_CODE), up to 50 cm either way (CliffDisp.x 1)."""
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_DEFAULT_LIT)
    # The cladding rocks, B30's Uluwatu meshes, are Nanite (a cooked game
    # cannot add a usage flag at runtime).
    m.set_editor_property("used_with_nanite", True)
    m.set_editor_property("used_with_static_lighting", False)
    m.set_editor_property("two_sided", True)
    g = Graph(m)
    white = defaults["T_CE_White"]
    colour, normal, linear = (unreal.MaterialSamplerType.SAMPLERTYPE_COLOR,
                              unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL,
                              unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    albedo_default = unreal.load_asset("/Engine/EngineResources/DefaultTexture")
    normal_default = unreal.load_asset("/Engine/EngineMaterials/DefaultNormal")

    def tex(name, default, sampler):
        # Shared samplers (wrap, or clamp for the edge map): the master is
        # past the 16 a material may have of its own.
        t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name=name,
                   texture=default, sampler_type=sampler)
        t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_CLAMP_WORLD_GROUP_SETTINGS
                              if name == "Edge" else unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        return (name, t, "")

    # The tessellated cliffs (`shade_uv`) shade by CE's own normals (UV2,
    # UV3; their vertex normals are welded for displacement, cliff_mesh.py),
    # the mesh unrotated at the origin, so object space is world space.
    if shade_uv:
        nxy = g.uv(2)
        nz = g.node(unreal.MaterialExpressionComponentMask, x=-1900, r=True)
        link(g.uv(3), "", nz, "")
        shade_n = g.node(unreal.MaterialExpressionAppendVector, x=-1800)
        link(nxy, "", shade_n, "A")
        link(nz, "", shade_n, "B")
    else:
        shade_n = g.node(unreal.MaterialExpressionVertexNormalWS, x=-2000)
    inputs = [
        ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
        ("Nw", shade_n, ""),
        tex("Base", white, linear), ("TC0", g.uv(0), ""), ("TC1", g.uv(1), ""),
        tex("RockAD", albedo_default, colour), tex("RockAN", normal_default, normal), tex("RockAO", white, linear),
        tex("RockBD", albedo_default, colour), tex("RockBN", normal_default, normal), tex("RockBO", white, linear),
        tex("GrassD", albedo_default, colour), tex("GrassN", normal_default, normal),
        tex("SoilD", albedo_default, colour), tex("SoilN", normal_default, normal), tex("SoilO", white, linear),
        ("GrassTint", g.vector4("GrassTint", (1.0, 1.0, 1.0, 1.0)), ""),
        ("RockTint", g.vector4("RockTint", (1.0, 1.0, 1.0, 1.0)), ""),
        # The landscape's edge map (edge_bake), its rectangle and height range
        # (cm; off while the range is empty).
        tex("Edge", white, linear),
        ("EdgeRect", g.vector4("EdgeRect", (0.0, 0.0, 50400.0, 50400.0)), ""),
        ("EdgeRange", g.vector4("EdgeRange", (0.0, 0.0, 0.0, 0.0)), ""),
        # Drape: turf and earth depth under the lip, stain length (cm), strength.
        ("Drape", g.vector4("CliffDrape", (30.0, 70.0, 700.0, 1.0)), ""),
        # Ledge: turf on every surface that looks up (1: a cliff's ledges).
        ("Ledge", g.vector4("CliffLedge", (1.0, 0.0, 0.0, 0.0)), ""),
        # Foot: sand bank height, contact shade height (cm), shade, strength.
        ("Foot", g.vector4("CliffFoot", (45.0, 150.0, 0.45, 1.0)), ""),
        # The foot's sand: the beach's albedo, tinted.
        tex("SandD", albedo_default, colour),
        ("SandCol", g.vector4("CliffSand", (1.0, 1.0, 1.0, 1.0)), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), ""),
        # Far: the large rock takes over from, to (cm); weathering streaks.
        ("Far", g.vector4("CliffFar", (2500.0, 9000.0, 0.6, 0.0)), ""),
        # CETint: CE's light colour's share.
        ("CETint", g.vector4("CliffCETint", (0.0, 0.0, 0.0, 0.0)), ""),
        ("CladLight", g.vector4("CladLight", (-1.0, -1.0, -1.0, 0.0)), ""),
        # Tiles: cm a tile of the grain rock and of the large rock, the patch
        # noise's cell, triplanar blend sharpness.
        ("Tiles", g.vector4("CliffTiles", (300.0, 1200.0, 2500.0, 4.0)), ""),
        # Mix: the large rock's share of colour, of shape, CE colour gain, moss.
        ("Mix", g.vector4("CliffMix", (0.6, 1.0, 1.0, 1.0)), ""),
        # Look: normal strength, CE colour share, CE shade as occlusion, grain
        # contrast.
        ("Look", g.vector4("CliffLook", (1.0, 0.7, 0.6, 1.0)), ""),
        tex("LM", white, linear),
        # The conversion's baked corners (lightmap_bake: red, on the
        # lightmap's UVs) and their power (BakeAO.x; 0 off): a structure's
        # steps and inside corners, which its lightmap is too coarse to hold.
        tex("Bake", white, linear),
        ("BakeAO", g.vector4("CliffBakeAO", (0.0, 0.0, 0.0, 0.0)), ""),
        ("LMLevels", g.vector4("LandLMLevels", (0.0, 0.0, 0.0, 0.0)), ""),
        ("Sea", g.vector4("LandSea", (0.0, 150.0, 40.0, 0.0)), ""),
        # Rough: the range the surfaces' roughness maps to.
        ("RoughR", g.vector4("CliffRough", (0.6, 1.0, 0.0, 0.0)), ""),
        # Vary: tile variation amount (0 plain tiling), its noise frequency
        # per tile, steps over the noise's range (CLF::vary).
        ("Vary", g.vector4("CliffVary", (1.0, 0.35, 6.0, 0.0)), ""),
        # Fill: the bounce light's colour and strength (scene units).
        ("Fill", g.vector4("CliffFill", (1.0, 0.8, 0.62, 0.0)), ""),
        # FillDir: the fill on a wall, its change with the normal's z.
        ("FillDir", g.vector4("CliffFillDir", (0.75, -0.35, 0.0, 0.0)), ""),
        # Indoor: CE's lightmap as the light, its gain (scene units; 0 off).
        ("Indoor", g.vector4("CliffIndoor", (0.0, 0.0, 0.0, 0.0)), ""),
        # A cladding rock's own CE light (custom primitive data 0..2, gamma),
        # used when CladLight.a is 2.
        ("CladLM", cpd3(g), ""),
    ]
    c = g.custom(CLIFF_PBR_CODE, inputs, description="cliff rock")
    outs = []
    for name, kind in (("Normal", unreal.CustomMaterialOutputType.CMOT_FLOAT3),
                       ("Rough", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("AO", unreal.CustomMaterialOutputType.CMOT_FLOAT1),
                       ("Emissive", unreal.CustomMaterialOutputType.CMOT_FLOAT3)):
        o = unreal.CustomOutput()
        o.set_editor_property("output_name", name)
        o.set_editor_property("output_type", kind)
        outs.append(o)
    c.set_editor_property("additional_outputs", outs)
    mel.connect_material_property(c, "", unreal.MaterialProperty.MP_BASE_COLOR)
    mel.connect_material_property(c, "Emissive", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    # The normal is worked out in world space; the material takes tangent space.
    tangent = g.node(unreal.MaterialExpressionTransform, x=-300,
                     transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                     transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_TANGENT)
    link(c, "Normal", tangent, "")
    mel.connect_material_property(tangent, "", unreal.MaterialProperty.MP_NORMAL)
    mel.connect_material_property(c, "Rough", unreal.MaterialProperty.MP_ROUGHNESS)
    mel.connect_material_property(c, "AO", unreal.MaterialProperty.MP_AMBIENT_OCCLUSION)
    mel.connect_material_property(g.node(unreal.MaterialExpressionConstant, x=-300, r=0.5), "",
                                  unreal.MaterialProperty.MP_SPECULAR)
    if tessellate:
        m.set_editor_property("enable_tessellation", True)
        m.set_editor_property("displacement_scaling", unreal.DisplacementScaling(magnitude=100.0, center=0.5))
        named = {n: (src, pin) for n, src, pin in inputs}
        # Heights by the welded normal (the shading one differs either side
        # of a crease, which would open it).
        d = g.custom(CLIFF_DISPLACE_CODE, [
            ("W", *named["W"]), ("Nw", g.node(unreal.MaterialExpressionVertexNormalWS, x=-2000), ""),
            ("Cam", *named["Cam"]),
            ("RockAO", *named["RockAO"]), ("RockBO", *named["RockBO"]),
            ("Tiles", *named["Tiles"]), ("Vary", *named["Vary"]),
            ("VC", g.node(unreal.MaterialExpressionVertexColor, x=-2000), ""),
            # Amount (0..1 of 100 cm, about the centre), cm per mip step.
            ("Disp", g.vector4("CliffDisp", (0.6, 400.0, 0.0, 0.0)), ""),
        ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="cliff displacement")
        if not unreal.MjolnirUIBuilderLibrary.connect_displacement(m, d, ""):
            unreal.log_error(f"MJOLNIR: {name}: displacement not connected")
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# shader_transparent_plasma (M_CE_Plasma), as MCC draws it
# (HCEEK/shaders/fx/transparent_plasma.psh, vsh/transparent_plasma_m.vsh):
# two volume noise maps, each at the surface's position in world units times
# its noise map scale, drifting along its animation direction once a period;
# their luminance (b) and alpha differenced into the plasma's veins; the tint
# between the parallel and the perpendicular colour (each times its
# brightness) by how squarely the surface faces the eye; added into the frame.
# The volumes are 2D atlases (mcc_tags.volume_atlas: slices as tiles with a
# wrapped border, Atlas = tile w, h, columns, slices), blended between
# slices here. Explicit levels: no derivatives in the ray tracing shaders.
PLASMA_CODE = r"""
struct PLS
{
    static float4 vol(Texture2D T, SamplerState S, float3 p, float4 A)
    {
        float cols = max(A.z, 1.0), d = max(A.w, 1.0);
        float rows = ceil(d / cols);
        float2 tile = A.xy + 2.0;
        float2 size = float2(cols, rows) * tile;
        p = frac(p);
        float z = p.z * d - 0.5;
        float z0 = floor(z), f = z - z0;
        float s0 = fmod(z0 + d, d), s1 = fmod(z0 + 1.0 + d, d);
        float2 inner = 1.0 + p.xy * A.xy;
        float2 c0 = (float2(fmod(s0, cols), floor(s0 / cols)) * tile + inner) / size;
        float2 c1 = (float2(fmod(s1, cols), floor(s1 / cols)) * tile + inner) / size;
        return lerp(Texture2DSampleLevel(T, S, c0, 0), Texture2DSampleLevel(T, S, c1, 0), f);
    }
};
float3 P = W / 304.8;
float3 pa = P * NoiseA.x + NoiseADir.xyz * (Time / max(abs(NoiseA.y), 1e-3)) * sign(NoiseA.y + 1e-6);
float3 pb = P * NoiseB.x + NoiseBDir.xyz * (Time / max(abs(NoiseB.y), 1e-3)) * sign(NoiseB.y + 1e-6);
float4 t0 = PLS::vol(NoiseAMap, NoiseAMapSampler, pa, AtlasA);
float4 t1 = PLS::vol(NoiseBMap, NoiseBMapSampler, pb, AtlasB);
float i1 = saturate(t0.b + 0.5 - t1.b);
float i2 = saturate(t1.a + 0.5 - t0.a);
float pl = i1 < 0.5 ? i1 : i2;
pl = saturate(pl * pl * 4.0);
float att = pl < 0.5 ? 0.0 : pow(2.0 * pl - 1.0, 2.0);
float ne = abs(dot(normalize(N), normalize(Cam - W)));
float3 tint = saturate(Para.rgb + ne * (Perp.rgb - Para.rgb));
float3 col = saturate(pl * tint + att * 0.5) * pl * pl;
return col * Bright.x * Exposure * DisplayGain;
"""


def build_plasma(defaults):
    """M_CE_Plasma (PLASMA_CODE): additive, unlit, two-sided. Its noise maps
    default to the plasma shield noise atlas (MJ_PLASMA_NOISE, written by
    mcc_tags.volume_atlas from MCC's tag), the one CE's plasma shaders use."""
    m = fresh(ROOT, "M_CE_Plasma", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    noise = defaults["T_CE_White"]
    atlas = os.environ.get("MJ_PLASMA_NOISE")
    if atlas and os.path.exists(atlas):
        noise = import_texture(atlas, ROOT, "T_CE_PlasmaNoise")
        # Raw values (the shader differences them), no compression, no mips
        # (the atlas's tiles would bleed into each other), wrapping.
        noise.set_editor_property("srgb", False)
        noise.set_editor_property("compression_settings", unreal.TextureCompressionSettings.TC_VECTOR_DISPLACEMENTMAP)
        noise.set_editor_property("mip_gen_settings", unreal.TextureMipGenSettings.TMGS_NO_MIPMAPS)
        noise.set_editor_property("never_stream", True)
        eal.save_loaded_asset(noise)
    else:
        unreal.log_warning("MJOLNIR: no MJ_PLASMA_NOISE; M_CE_Plasma's noise defaults to white")

    def tex(name):
        t = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name=name, texture=noise,
                   sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
        t.set_editor_property("sampler_source", unreal.SamplerSourceMode.SSM_WRAP_WORLD_GROUP_SETTINGS)
        return (name, t, "")

    atlas_default = (32.0, 32.0, 8.0, 32.0)
    inputs = [
        ("W", g.node(unreal.MaterialExpressionWorldPosition, x=-2000), ""),
        ("N", g.node(unreal.MaterialExpressionVertexNormalWS, x=-2000), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS, x=-2000), ""),
        ("Time", g.node(unreal.MaterialExpressionTime, x=-2000), ""),
        tex("NoiseAMap"), tex("NoiseBMap"),
        # Scale (a world unit's share of the volume), period (s).
        ("NoiseA", g.vector4("PlasmaNoiseA", (1.0, 1.0, 0.0, 0.0)), ""),
        ("NoiseB", g.vector4("PlasmaNoiseB", (1.0, 1.0, 0.0, 0.0)), ""),
        ("NoiseADir", g.vector4("PlasmaNoiseADir", (0.0, 0.0, 0.0, 0.0)), ""),
        ("NoiseBDir", g.vector4("PlasmaNoiseBDir", (0.0, 0.0, 0.0, 0.0)), ""),
        ("AtlasA", g.vector4("PlasmaAtlasA", atlas_default), ""),
        ("AtlasB", g.vector4("PlasmaAtlasB", atlas_default), ""),
        # Each tint colour times its brightness.
        ("Perp", g.vector4("PlasmaPerpendicular", (0.0, 0.45, 0.9, 1.0)), ""),
        ("Para", g.vector4("PlasmaParallel", (0.3, 0.65, 1.0, 1.0)), ""),
        ("Bright", g.vector4("PlasmaBrightness", (1.0, 0.0, 0.0, 0.0)), ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
    ]
    c = g.custom(PLASMA_CODE, inputs, description="CE shader_transparent_plasma")
    mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


H2_PROP_GLOW_CODE = WAVE + r"""
if (HasSelfIllum < 0.5 || SelfIllumAdd < 0.5) return 0.0.xxx;
float3 tint = GlowTint.rgb;
if (GlowDriver > 0.5)
{
    float drive = GlowDriver < 1.5 ? Time : (GlowDriver < 2.5 ? saturate(Health) : GlowInput);
    float w = CE_WAVE(GlowWave.x, drive * GlowWave.y + GlowWave.z);
    tint = lerp(tint, GlowEnd.rgb, saturate(lerp(GlowRange.x, GlowRange.y, w)));
}
return Glow.rgb * tint * GlowBrightness * (1.0 - saturate(Charred));
""" + WAVE_END


PROP_GLOW_CODE = r"""
// A prop's glow: its self-illumination map, brighter than CE drew it, with
// an optional pulse (GlowPulse: depth 0..1, period seconds) and a fusion
// look (Fusion: band count, band speed /s, band depth 0..1; FusionHaze). Energy
// bands run up the map's V (a fusion coil's core stands on it), the lines
// flicker and spark a little, and a haze of the glow's own colour fills the
// dark between them, as if the whole core held light behind its glass.
if (HasSelfIllum < 0.5) return 0.0.xxx;
float pulse = 1.0 - GlowPulse.x * 0.5 * (1.0 + sin(6.2831853 * Time / max(GlowPulse.y, 0.05)));
float3 g = Glow.rgb * GlowTint.rgb;
// H2Glow: Halo 2's plasma illumination (tex_bump_plasma_one_channel_illum,
// a fusion coil's core): the map is a one-channel mask, lit by a colour that
// runs from the damaged colour (H2Damaged) to the healthy one (H2Healthy)
// with the object's health (Health 0..1, set by props.lua), flickering
// harder as it falls. Orange whole, pink-red shot, as Halo 2 draws it.
if (H2Glow > 0.5)
{
    float h = saturate(Health);
    float m = max(Glow.r, Glow.g);
    float hurt = 1.0 - h;
    float jitter = 1.0 - hurt * 0.35 * (0.5 + 0.5 * sin(Time * 31.0) * sin(Time * 17.0 + 0.7));
    g = m * lerp(H2Damaged.rgb, H2Healthy.rgb, h) * jitter * (1.0 + hurt * 0.6);
}
float band = 0.5 + 0.5 * sin(6.2831853 * (UV.y * Fusion.x + Time * Fusion.y));
band = lerp(1.0, 0.35 + 1.3 * band * band, Fusion.z);
float flicker = 0.92 + 0.08 * sin(Time * 37.0) * sin(Time * 23.0 + 1.3);
float2 cell = floor(UV * float2(12.0, 40.0)) + floor(Time * 9.0);
float spark = frac(sin(dot(cell, float2(12.9898, 78.233))) * 43758.5453) > 0.96 ? 1.8 : 1.0;
float3 haze = HazeColor.rgb * FusionHaze * (0.6 + 0.4 * band);
// Charred (a destroyed prop, props.lua): the glow is out.
return (g * band * flicker * spark + haze) * GlowBrightness * pulse * (1.0 - saturate(Charred));
"""

# A destroyed prop, burnt (Charred 0..1, set by props.lua when the crate dies):
# the colour sinks to soot with a little of the base's own pattern left in
# it, so it does not read as a flat black cut-out. (Mottling from square noise
# cells read as a checkerboard, 2026-11-15.)
PROP_CHAR_CODE = r"""
float l = dot(C, float3(0.3, 0.59, 0.11));
float3 soot = float3(0.014, 0.012, 0.010) + l * float3(0.09, 0.08, 0.07);
return lerp(C, soot, saturate(Charred));
"""


def build_prop_lit(defaults, *, glow_folder=None):
    """M_CE_PropLit: a converted prop that moves (MJOLNIRLevelLoader props.lua,
    upgrade_ce_map.py `physics_props`), lit by Unreal: the sun, Lumen's sky and
    bounce, and shadows as it tumbles. M_CE_Environment draws a placed
    object's light as emissive, sampled where it was placed (ObjectPage): a
    knocked-over drum stayed evenly bright wherever it went and cast that
    light round it through Lumen as a halo (Zanzibar, 2026-11-15). The base
    map times CE's detail map (twice, as CE blends it), the bump map as the
    normal, and the self-illumination map as the only emissive (GlowBrightness,
    GlowTint, GlowPulse): a fusion coil's core glows and lights its
    surroundings. The colour is made linear (pow 2.2) after CE's blend: CE
    bitmaps and their redrawn copies are imported without sRGB, and read as
    linear the props drew pale and washed out. Takes M_CE_Environment's parameter names, so a slot's
    material spec moves over by its parent alone."""
    # props.lua recognizes this leaf for Health and Charred on older
    # installs. Map packages and CETrial still have separate full paths.
    m = fresh(glow_folder or ROOT, "M_CE_PropLit", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    white, grey, flat = defaults["T_CE_White"], defaults["T_CE_Grey"], defaults["T_CE_Flat"]
    uv0 = g.uv(0)

    def scaled(name):
        mul = g.node(unreal.MaterialExpressionMultiply, x=-1700)
        link(uv0, "", mul, "A")
        link(g.scalar(name, 1.0), "", mul, "B")
        return mul

    base = g.texture("Base", white, uv0)
    primary = g.texture("Primary", grey, scaled("PrimaryScale"))
    glow = g.texture("SelfIllumMap", white, scaled("SelfIllumScale"))
    has_glow = g.scalar("HasSelfIllum", 0.0)
    # CE bitmaps are read as gamma values (no sRGB decode): blended as CE did,
    # then made linear for Unreal's lighting, or the colour washes out pale.
    # Under the glow's lines the surface goes dark (GlowDarken), so the
    # emissive's colour shows and not the base map's white (the coil core).
    colour = g.custom("float3 d = HasPrimary > 0.5 ? P.rgb * 2.0 : 1.0.xxx;\n"
                      "float m = HasSelfIllum > 0.5 ? saturate(max(G.r, max(G.g, G.b)) * 2.0) : 0.0;\n"
                      "return pow(saturate(B.rgb * d * Gain), 2.2) * lerp(1.0, 1.0 - Darken, m);",
                      [("B", base, "RGBA"), ("P", primary, "RGBA"), ("HasPrimary", g.scalar("HasPrimary", 0.0), ""),
                       ("Gain", g.scalar("AlbedoGain", 1.0), ""), ("G", glow, "RGBA"), ("HasSelfIllum", has_glow, ""),
                       ("Darken", g.scalar("GlowDarken", 0.9), "")], description="prop colour")
    charred = g.scalar("Charred", 0.0)
    colour = g.custom(PROP_CHAR_CODE, [("C", colour, ""), ("Charred", charred, "")],
                      description="prop char")
    rough = g.custom("return lerp(R, 0.95, saturate(Charred));",
                     [("R", g.scalar("Roughness", 0.55), ""), ("Charred", charred, "")], description="prop roughness")
    bump = g.texture("Bump", flat, scaled("BumpScale"))
    normal = g.custom(NORMAL_CODE, [("Bump", bump, "RGBA"), ("HasBump", g.scalar("HasBump", 0.0), ""),
                                    ("BumpIsSpecMask", g.scalar("BumpIsSpecMask", 0.0), "")], description="prop normal")
    if glow_folder:
        emissive = g.custom(H2_PROP_GLOW_CODE, [
            ("Glow", glow, "RGBA"), ("HasSelfIllum", has_glow, ""), ("Charred", charred, ""),
            ("GlowTint", g.vector("GlowTint", (1.0, 1.0, 1.0, 1.0)), ""),
            ("GlowBrightness", g.scalar("GlowBrightness", 8.0), ""),
            ("SelfIllumAdd", g.scalar("SelfIllumAdd", 0.0), ""),
            ("GlowDriver", g.scalar("GlowDriver", 0.0), ""), ("GlowInput", g.scalar("GlowInput", 0.0), ""),
            ("GlowEnd", g.vector("GlowEnd", (1.0, 1.0, 1.0, 1.0)), ""),
            ("GlowWave", g.vector("GlowWave", (0.0, 1.0, 0.0, 0.0)), ""),
            ("GlowRange", g.vector("GlowRange", (0.0, 1.0, 0.0, 0.0)), ""),
            ("Health", g.scalar("Health", 1.0), ""),
            ("Time", g.node(unreal.MaterialExpressionTime, x=-2000), "")], description="H2 prop glow")
    else:
        emissive = g.custom(PROP_GLOW_CODE, [
            ("Glow", glow, "RGBA"), ("HasSelfIllum", has_glow, ""), ("UV", uv0, ""),
            ("GlowTint", g.vector("GlowTint", (1.0, 1.0, 1.0, 1.0)), ""), ("GlowBrightness", g.scalar("GlowBrightness", 8.0), ""),
            ("GlowPulse", g.vector("GlowPulse", (0.0, 1.0, 0.0, 0.0)), ""),
            ("Fusion", g.vector("Fusion", (3.0, 0.5, 0.0, 0.0)), ""), ("FusionHaze", g.scalar("FusionHaze", 0.0), ""),
            ("HazeColor", g.vector("HazeColor", (0.08, 0.39, 0.0, 1.0)), ""), ("Charred", charred, ""),
            ("H2Glow", g.scalar("H2Glow", 0.0), ""), ("Health", g.scalar("Health", 1.0), ""),
            ("H2Healthy", g.vector("H2Healthy", (1.0, 0.56, 0.17, 1.0)), ""),
            ("H2Damaged", g.vector("H2Damaged", (1.0, 0.53, 0.53, 1.0)), ""),
            ("Time", g.node(unreal.MaterialExpressionTime, x=-2000), "")], description="prop glow")
    mel.connect_material_property(colour, "", unreal.MaterialProperty.MP_BASE_COLOR)
    mel.connect_material_property(normal, "", unreal.MaterialProperty.MP_NORMAL)
    mel.connect_material_property(emissive, "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.connect_material_property(rough, "", unreal.MaterialProperty.MP_ROUGHNESS)
    mel.connect_material_property(g.scalar("Metallic", 0.0), "", unreal.MaterialProperty.MP_METALLIC)
    mel.connect_material_property(g.scalar("Specular", 0.4), "", unreal.MaterialProperty.MP_SPECULAR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


def build_prop_overlay(defaults):
    """M_CE_PropOverlay: a moving prop's Halo 2 `overlay` pass (the military
    crates' stencils: MKT1 EMERGENCY FOOD on a packing crate), 2 x base
    multiplied over what lies under it. The converted level bakes the
    multiply into a darkening alpha copy (`__overlay`), which drops every
    texel that brightens: a stencil whose text is brighter than neutral grey
    drew nothing on the crates (Zanzibar, 2026-11-15). Modulate blend, so it
    brightens as well as darkens; the factor is made linear (CE's maps are
    read as gamma values); drawn before depth of field (the after-DOF
    translucency pass drew Zanzibar's multiplies as nothing)."""
    # A modulate blend drew nothing on Zanzibar in either translucency pass
    # (OverlayStrength 0.2 left the crate unchanged, 2026-11-15): the stencil
    # is paint, so it is drawn as a masked, lit surface, its colour where it
    # brightens past neutral grey (the text and markings; 2x of a 0.5..1 map
    # over the crate's own colour) and cut away elsewhere.
    m = fresh(ROOT, "M_CE_PropOverlay", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    base = g.texture("Map0", defaults["T_CE_Grey"], g.uv(0))
    paint = g.custom("return pow(saturate(B.rgb * Strength), 2.2);",
                     [("B", base, "RGBA"), ("Strength", g.scalar("OverlayStrength", 1.0), "")], description="paint")
    mask = g.custom("float lift = max(B.r, max(B.g, B.b)) * 2.0 - 1.0;\nreturn saturate((lift - Cut) * 8.0);",
                    [("B", base, "RGBA"), ("Cut", g.scalar("OverlayCut", 0.12), "")], description="paint mask")
    mel.connect_material_property(paint, "", unreal.MaterialProperty.MP_BASE_COLOR)
    mel.connect_material_property(mask, "", unreal.MaterialProperty.MP_OPACITY_MASK)
    mel.connect_material_property(g.scalar("OverlayRoughness", 0.7), "", unreal.MaterialProperty.MP_ROUGHNESS)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A light volume card (blam-cache h3 stage, `stage_light_volumes`) turned
# about the volume's axis, its vertex normal, to face the camera: the way to
# its point on the axis (TEXCOORD_2, TEXCOORD_3.x, Unreal cm) and its offset
# across (TEXCOORD_3.y), as merge_ce_scene.py writes them. As Halo 3's light
# volume vertex shader does, the card is lerp(thickness, profile length, s)
# long, s the sine of the angle between the view and the axis (staged at the
# profile length; UV0's fraction is the way along it).
LIGHT_VOLUME_WPO_CODE = r"""
float3 D = float3(UV2.x, UV2.y, UV3.x);
float across = UV3.y;
float3 A = normalize(N);
float3 V = Cam - (W + D);
float3 shift = float3(0.0, 0.0, 0.0);
if (PLen > 0.0)
{
    float vl = length(V);
    float s = vl > 1.0 ? length(cross(V / vl, A)) : 1.0;
    float along = (frac(UV.y) - 0.001) / 0.998 * 2.0 - 1.0;
    shift = A * along * 0.5 * (lerp(Thick, PLen, s) - PLen);
}
V -= A * dot(V, A);
float l = length(V);
if (l < 1.0) return float3(0.0, 0.0, 0.0);
return D - A * dot(D, A) + cross(A, V / l) * across + shift;
"""

# Halo 3's light volume alpha by the view: (ratio + s (1 - ratio)) over how
# many cards overlap along the axis there, min(card length / (s x profile
# distance), profiles). 1 for a volume staged without its profile length.
LIGHT_VOLUME_VIEW_CODE = r"""
if (PLen <= 0.0) return 1.0;
float3 A = normalize(N);
float3 V = normalize(P - Cam);
float s = length(cross(V, A));
float len = lerp(Thick, PLen, s);
float overlap = min(len / max(s * Dist, 1e-3), max(Profiles, 1.0));
return (Ratio + s * (1.0 - Ratio)) / max(overlap, 1e-3);
"""

# The card's texel of the ramp (V's whole part is the card) and its own
# place on the glow map (V's fraction).
LIGHT_VOLUME_UV_CODE = r"""
float card = floor(UV.y);
return Ramp > 0.5 ? float2((card + 0.5) / max(Profiles, 1.0), 0.5) : float2(UV.x, UV.y - card);
"""

# Halo 3's light volume pixel: the glow map's colour times the profile's,
# added at the map's alpha times the profile's. The ramp holds the light
# as it is (no sRGB); the glow map is gamma-encoded as every staged bitmap.
# Halo 3's vertex shader exposes the colour as a glow (`IllumExposure`,
# Graph.illum_exposure) and the camera does the rest: the light goes out at
# the loader's light scale (DisplayGain, as the environment master's glow).
LIGHT_VOLUME_CODE = r"""
float3 glow = pow(saturate(Glow.rgb), 2.2);
return glow * Glow.a * Ramp.rgb * Ramp.a * View * Gain * pow(max(DisplayGain, 1e-4), -2.2) * IllumExposure;
"""


def build_light_volume(defaults):
    """M_CE_LightVolume: a Halo 3 light volume's cards, added to the frame
    unlit, each turned to face the camera (ce_material_spec.py light_volume)."""
    m = fresh(ROOT, "M_CE_LightVolume", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    profiles = g.scalar("Profiles", 1.0)
    uvs = []
    for ramp in (0.0, 1.0):
        uvs.append(g.custom(LIGHT_VOLUME_UV_CODE, [
            ("UV", uv0, ""), ("Profiles", profiles, ""),
            ("Ramp", g.node(unreal.MaterialExpressionConstant, x=-1900, r=ramp), ""),
        ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="light volume uv"))
    glow = g.texture("Base", defaults["T_CE_White"], uvs[0])
    ramp = g.texture("Ramp", defaults["T_CE_White"], uvs[1])
    plen, thick = g.scalar("ProfileLength", 0.0), g.scalar("Thickness", 0.0)
    cam = g.node(unreal.MaterialExpressionCameraPositionWS)
    normal = g.node(unreal.MaterialExpressionVertexNormalWS)
    view = g.custom(LIGHT_VOLUME_VIEW_CODE, [
        ("N", normal, ""), ("P", g.node(unreal.MaterialExpressionWorldPosition), ""), ("Cam", cam, ""),
        ("PLen", plen, ""), ("Thick", thick, ""), ("Dist", g.scalar("ProfileDistance", 0.0), ""),
        ("Profiles", profiles, ""), ("Ratio", g.scalar("BrightnessRatio", 1.0), ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="light volume view")
    c = g.custom(LIGHT_VOLUME_CODE, [("Glow", glow, "RGBA"), ("Ramp", ramp, "RGBA"), ("View", view, ""),
                                     ("Gain", g.scalar("Gain", 0.31), ""),
                                     ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
                                     ("IllumExposure", g.illum_exposure(g.scalar("H3Glow", 0.0), always_light=True), "")],
                 description="light volume")
    mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    wpo = g.custom(LIGHT_VOLUME_WPO_CODE, [
        ("UV", uv0, ""),
        ("UV2", g.node(unreal.MaterialExpressionTextureCoordinate, coordinate_index=2), ""),
        ("UV3", g.node(unreal.MaterialExpressionTextureCoordinate, coordinate_index=3), ""),
        ("N", normal, ""),
        ("W", g.node(unreal.MaterialExpressionWorldPosition,
                     world_position_shader_offset=unreal.WorldPositionIncludedOffsets.WPT_EXCLUDE_ALL_SHADER_OFFSETS), ""),
        ("Cam", cam, ""), ("PLen", plen, ""), ("Thick", thick, ""),
    ], description="light volume card facing the camera")
    if not unreal.MjolnirUIBuilderLibrary.connect_world_position_offset(m, wpo, ""):
        raise RuntimeError("cannot connect World Position Offset on M_CE_LightVolume")
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A Halo 3 particle card (blam-cache h3 stage, `particle_cards`): every
# corner sits at the emitter, its normal the emitter's direction, UV0 (corner
# u, corner v + 2 x the card's number). Card k lives `life` seconds (picked
# by k), staggered by k over the cards, and starts again each cycle with new
# picks: a speed, a size, a start off the axis within the radius and a
# heading within the cone. The corner sits in the particle tag's sprite
# rectangle (Sprite: left, bottom, width, height, in sizes; its x times the
# aspect), and samples the sprite's frame in the bitmap (Frame). Billboard 2
# lays the card along its heading (x along it), turned about it to the
# camera; the rest face the camera.
PARTICLE_PICKS = r"""
#define H3H(x) frac(sin((x) * 12.9898 + 78.233) * 43758.5453)
float k = floor(UV.y * 0.5);
float life = max(lerp(Life.x, Life.y, H3H(k + 0.13)), 0.01);
float t = Time / life + k / max(Count, 1.0) + H3H(k + 0.71);
float cycle = floor(t);
float age = t - cycle;
float s = k * 17.0 + cycle * 3.1;
"""

PARTICLE_WPO_CODE = PARTICLE_PICKS + r"""
float2 c = Sprite.xy + float2(UV.x, UV.y - 2.0 * k) * Sprite.zw;
float3 A = normalize(N);
float3 T = normalize(abs(A.z) < 0.9 ? cross(A, float3(0.0, 0.0, 1.0)) : cross(A, float3(1.0, 0.0, 0.0)));
float3 B = cross(A, T);
float cone = lerp(Cone.x, Cone.y, H3H(s + 0.2));
float az = H3H(s + 0.3) * 6.2831853;
float3 D = normalize(A * cos(cone) + (T * cos(az) + B * sin(az)) * sin(cone));
float az2 = H3H(s + 0.5) * 6.2831853;
float tSec = age * life;
float3 al = lerp(AccelLo.xyz, AccelHi.xyz, H3H(s + 0.9));
float3 acc = A * al.x + T * al.y + B * al.z;
float3 P = W + (T * cos(az2) + B * sin(az2)) * lerp(Radius.x, Radius.y, H3H(s + 0.4))
         + D * lerp(Speed.x, Speed.y, H3H(s + 0.1)) * tSec
         + 0.5 * acc * (tSec * tSec / (1.0 + 0.6 * tSec));
float a3 = age * 3.0;
float grow = a3 < 1.0 ? lerp(SizeCurve.x, SizeCurve.y, a3)
           : a3 < 2.0 ? lerp(SizeCurve.y, SizeCurve.z, a3 - 1.0) : lerp(SizeCurve.z, SizeCurve.w, saturate(a3 - 2.0));
float size = lerp(Size.x, Size.y, H3H(s + 0.6)) * grow;
float3 V = normalize(Cam - P);
float3 X, Y;
if (abs(Billboard - 2.0) < 0.5)
{
    X = D;
    Y = cross(D, V);
    Y = dot(Y, Y) > 1e-6 ? normalize(Y) : T;
}
else
{
    X = cross(float3(0.0, 0.0, 1.0), V);
    X = dot(X, X) > 1e-6 ? normalize(X) : float3(1.0, 0.0, 0.0);
    Y = cross(V, X);
}
return P + (X * c.x * Aspect + Y * c.y) * size - W;
#undef H3H
"""

# The card's age (0 at birth, 1 at death) and its alpha pick.
PARTICLE_AGE_CODE = PARTICLE_PICKS + r"""
float2 r = float2(age, lerp(AlphaRange.x, AlphaRange.y, H3H(s + 0.8)));
#undef H3H
return r;
"""

# The sprite (gamma-encoded, as every staged bitmap) times its alpha (the
# alpha map's for a sprite-alpha particle), the ramp's colour and alpha at
# the card's age (linear), the alpha pick and the particle's own colour and
# gain, added to the frame. Halo 3's vertex shader exposes an added
# particle as a glow (`IllumExposure`, Graph.illum_exposure, by `H3Glow`)
# and the camera does the rest (DisplayGain, as the light volume's).
PARTICLE_CODE = r"""
float a = HasAlphaMap > 0.5 ? (CombineAlpha > 0.5 ? Sprite.a * AlphaMap.a : AlphaMap.a) : Sprite.a;
return pow(saturate(Sprite.rgb), 2.2) * a * Ramp.rgb * Ramp.a * Age.y * Colour.rgb * Gain
     * pow(max(DisplayGain, 1e-4), -2.2) * IllumExposure;
"""

PARTICLE_ALPHA_CODE = r"""
float a = HasAlphaMap > 0.5 ? (CombineAlpha > 0.5 ? Sprite.a * AlphaMap.a : AlphaMap.a) : Sprite.a;
float ra = saturate(Ramp.a * Age.y * AlphaPeak);
if (BlackPoint > 0.5)
    a = saturate((a - (1.0 - ra)) / max(ra, 0.05)) * ra;
else
    a = saturate(a * ra);
float3 rgb = pow(saturate(Sprite.rgb), 2.2) * Ramp.rgb * Colour.rgb * Intensity
           * pow(max(DisplayGain, 1e-4), -2.2) * IllumExposure;
return float4(rgb, a);
"""


def build_h3_particle(defaults, name="M_CE_H3Particle", blend=unreal.BlendMode.BLEND_ADDITIVE):
    """M_CE_H3Particle / M_CE_H3ParticleAlpha: a Halo 3 particle emitter's
    cards (additive or alpha-blended), moved and turned by age
    (ce_material_spec.py h3_particle)."""
    alpha_mode = blend == unreal.BlendMode.BLEND_TRANSLUCENT
    m = fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", blend)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    time = g.node(unreal.MaterialExpressionTime)
    life, count = g.vector4("Life", (1, 1, 0, 0)), g.scalar("Count", 1.0)
    age = g.custom(PARTICLE_AGE_CODE, [
        ("UV", uv0, ""), ("Time", time, ""), ("Life", life, ""), ("Count", count, ""),
        ("AlphaRange", g.vector4("AlphaRange", (1, 1, 0, 0)), ""),
    ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="particle age")
    sprite_uv = g.custom("return saturate(F.xy + float2(UV.x, UV.y - 2.0 * floor(UV.y * 0.5)) * F.zw);",
                         [("UV", uv0, ""), ("F", g.vector4("Frame", (0, 0, 1, 1)), "")],
                         output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="particle sprite uv")
    ramp_uv = g.custom("return float2(Age.x * (31.0 / 32.0) + 0.5 / 32.0, 0.5);", [("Age", age, "")],
                       output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="particle ramp uv")
    sprite = g.texture("Base", defaults["T_CE_White"], sprite_uv)
    alpha_map = g.texture("AlphaMap", defaults["T_CE_White"], sprite_uv)
    ramp = g.texture("Ramp", defaults["T_CE_White"], ramp_uv)
    if alpha_mode:
        c = g.custom(PARTICLE_ALPHA_CODE, [
            ("Sprite", sprite, "RGBA"), ("AlphaMap", alpha_map, "RGBA"),
            ("HasAlphaMap", g.scalar("HasAlphaMap", 0.0), ""),
            ("CombineAlpha", g.scalar("CombineAlpha", 0.0), ""),
            ("BlackPoint", g.scalar("BlackPoint", 0.0), ""),
            ("AlphaPeak", g.scalar("AlphaPeak", 1.0), ""),
            ("Intensity", g.scalar("Intensity", 1.0), ""),
            ("Ramp", ramp, "RGBA"), ("Age", age, ""), ("Colour", g.vector4("Colour", (1, 1, 1, 1)), ""),
            ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
            ("IllumExposure", g.illum_exposure(g.scalar("H3Glow", 0.0), always_light=True), ""),
        ], output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="alpha particle")
        mel.connect_material_property(g.to_screen(g.mask(c, r=True, g=True, b=True)), "",
                                      unreal.MaterialProperty.MP_EMISSIVE_COLOR)
        mel.connect_material_property(g.mask(c, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    else:
        c = g.custom(PARTICLE_CODE, [
            ("Sprite", sprite, "RGBA"), ("AlphaMap", alpha_map, "RGBA"),
            ("HasAlphaMap", g.scalar("HasAlphaMap", 0.0), ""),
            ("CombineAlpha", g.scalar("CombineAlpha", 0.0), ""),
            ("Ramp", ramp, "RGBA"), ("Age", age, ""), ("Colour", g.vector4("Colour", (1, 1, 1, 1)), ""),
            ("Gain", g.scalar("Gain", 0.31), ""),
            ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
            ("IllumExposure", g.illum_exposure(g.scalar("H3Glow", 0.0), always_light=True), ""),
        ], description="particle")
        mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    wpo = g.custom(PARTICLE_WPO_CODE, [
        ("UV", uv0, ""), ("Time", time, ""), ("Life", life, ""), ("Count", count, ""),
        ("N", g.node(unreal.MaterialExpressionVertexNormalWS), ""),
        ("W", g.node(unreal.MaterialExpressionWorldPosition,
                     world_position_shader_offset=unreal.WorldPositionIncludedOffsets.WPT_EXCLUDE_ALL_SHADER_OFFSETS), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraPositionWS), ""),
        ("Speed", g.vector4("Speed", (0, 0, 0, 0)), ""), ("Size", g.vector4("Size", (10, 10, 0, 0)), ""),
        ("AccelLo", g.vector4("AccelLo", (0, 0, 0, 0)), ""), ("AccelHi", g.vector4("AccelHi", (0, 0, 0, 0)), ""),
        ("Radius", g.vector4("Radius", (0, 0, 0, 0)), ""), ("Cone", g.vector4("Cone", (0, 0, 0, 0)), ""),
        ("SizeCurve", g.vector4("SizeCurve", (1, 1, 1, 1)), ""),
        ("Billboard", g.scalar("Billboard", 0.0), ""), ("Aspect", g.scalar("Aspect", 1.0), ""),
        ("Sprite", g.vector4("Sprite", (-1, -1, 2, 2)), ""),
    ], description="particle card")
    if not unreal.MjolnirUIBuilderLibrary.connect_world_position_offset(m, wpo, ""):
        raise RuntimeError(f"cannot connect World Position Offset on {name}")
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# A Halo 3 plasma map's coordinate: its transform, then its scroll (u, v
# per second) from there.
H3_PLASMA_UV_CODE = r"""
return UV * X.xy + X.zw + S.xy * Time;
"""

# Halo 3's plasma glow, as MCC's compiled pixel shader draws it: the two
# noises' difference banded three ways (each band 1 - |a - b| raised to its
# thinness, the narrower subtracted from the wider), each band in its own
# colour (linear, its alpha already in), times the mask's alpha and the
# intensity. A halogram adds its overlay map in its colour after the bands,
# and its edge fade tints the whole from the edge tint to the centre tint by
# |N.V|^power. It is added in the frame's linear light, which the masters
# take to the screen through DisplayGain as the environment master's glow.
H3_PLASMA_CODE = r"""
float d = saturate(1.0 - abs(A.r - B.r));
float medium = pow(d, max(Thin.x, 0.0));
float sharp = pow(d, max(Thin.y, 0.0));
float wide = pow(d, max(Thin.z, 0.0));
float3 glow = ColorSharp * sharp + ColorMedium * (medium - sharp) + ColorWide * (wide - medium);
glow = max(glow, 0.0) * M.a * Intensity;
if (OverlayMode > 0.5) glow *= O.rgb * OverlayColor;
else glow += O.rgb * OverlayColor;
if (EdgeFade > 0.5)
    glow *= lerp(FadeEdge, FadeCentre, pow(abs(dot(normalize(VertexN), normalize(Cam))), max(FadePower, 0.0)));
float3 frame = pow(glow, 1.0 / 2.2);
""" + SRGB_TO_LINEAR


def build_h3_plasma(defaults):
    """M_CE_H3Plasma: a Halo 3 plasma glow (ce_material_spec.py h3_plasma),
    added to the frame unlit, two-sided."""
    m = fresh(ROOT, "M_CE_H3Plasma", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    time = g.node(unreal.MaterialExpressionTime)
    samples = {}
    for name, xform, scroll in (("NoiseA", "XformA", "ScrollA"), ("NoiseB", "XformB", "ScrollB"),
                                ("Mask", "XformM", "ScrollM"), ("Overlay", "XformO", "ScrollO")):
        uv = g.custom(H3_PLASMA_UV_CODE, [("UV", uv0, ""), ("Time", time, ""),
                                          ("X", g.vector4(xform, (1.0, 1.0, 0.0, 0.0)), ""),
                                          ("S", g.vector4(scroll, (0.0, 0.0, 0.0, 0.0)), "")],
                      output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description=f"H3 plasma {name} uv")
        samples[name] = g.texture(name, defaults["T_CE_White"], uv)
    c = g.custom(H3_PLASMA_CODE, [
        ("A", samples["NoiseA"], "RGBA"), ("B", samples["NoiseB"], "RGBA"), ("M", samples["Mask"], "RGBA"),
        ("O", samples["Overlay"], "RGBA"),
        ("OverlayColor", g.vector("OverlayColor", (0.0, 0.0, 0.0, 1.0)), ""),
        ("OverlayMode", g.scalar("OverlayMode", 0.0), ""),
        ("EdgeFade", g.scalar("EdgeFade", 0.0), ""),
        ("FadeCentre", g.vector("FadeCentre", (1.0, 1.0, 1.0, 1.0)), ""),
        ("FadeEdge", g.vector("FadeEdge", (0.0, 0.0, 0.0, 1.0)), ""),
        ("FadePower", g.scalar("FadePower", 1.0), ""),
        ("VertexN", g.node(unreal.MaterialExpressionVertexNormalWS), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraVectorWS), ""),
        ("ColorMedium", g.vector("ColorMedium", (0.0, 0.0, 0.0, 1.0)), ""),
        ("ColorSharp", g.vector("ColorSharp", (0.0, 0.0, 0.0, 1.0)), ""),
        ("ColorWide", g.vector("ColorWide", (0.0, 0.0, 0.0, 1.0)), ""),
        ("Thin", g.vector4("Thinness", (16.0, 32.0, 4.0, 0.0)), ""),
        ("Intensity", g.scalar("Intensity", 1.0), ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""),
    ], description="H3 plasma")
    c = g.times(c, g.illum_exposure())
    mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


# Halo 3's layered hologram (self-illumination `multilayer_additive`), as
# MCC's compiled pixel shader draws it: 4 x LayerCount samples of the map,
# each a step further along the eye (the eye's direction in the surface's
# own u and v, times the map's scale and the layer depth, u also times the
# aspect ratio, over the sample count), each weighted `darken` times the
# one before; their sum over the sample count, raised to the contrast,
# times the colour (already times the intensity). Seen square on the
# samples coincide; from any angle a thin line is spread over the steps
# and the contrast leaves little of it, so the outlines thin out and
# ghost as the view turns. The warp map shifts the coordinate first. The
# surface's u and v directions come from the screen derivatives, so the
# mesh needs no tangents.
H3_HOLO_CODE = r"""
float2 uv0 = (UV + Warp.rg * WarpAmount.xy) * X.xy + X.zw + S.xy * Time;
float2 gx = ddx(UV) * X.xy, gy = ddy(UV) * X.xy;
float3 dp1 = ddx(P), dp2 = ddy(P);
float2 du1 = ddx(UV), du2 = ddy(UV);
float3 Ng = cross(dp1, dp2);
float3 p2 = cross(dp2, Ng), p1 = cross(Ng, dp1);
float3 T = p2 * du1.x + p1 * du2.x, B = p2 * du1.y + p1 * du2.y;
T *= rsqrt(max(dot(T, T), 1e-30));
B *= rsqrt(max(dot(B, B), 1e-30));
float3 V = normalize(Cam);
int n = 4 * (int)clamp(Layer.w + 0.5, 1.0, 4.0);
float2 shift = float2(dot(T, V) * Shape.x, dot(B, V)) * X.xy * Layer.x / (float)n;
float3 sum = 0.0;
float w = 1.0;
for (int i = 0; i < n; i++)
{
    float3 c = Texture2DSampleGrad(Map, MapSampler, uv0 - shift * (float)i, gx, gy).rgb;
    sum += w * pow(saturate(c), 2.2);
    w *= Shape.y;
}
float3 glow = pow(max(sum / (float)n, 0.0), max(Layer.y, 0.0)) * Colour.rgb;
if (DetailBlend > 0.5)
    glow = pow(max(glow, 0.0), 1.15);
if (HasOverlay > 0.5)
{
    float3 ov = pow(saturate(Overlay.rgb), 2.2);
    int ovMode = (int)clamp(OverlayMode + 0.5, 0.0, 2.0);
    if (ovMode == 1) glow *= ov;
    else if (ovMode == 2) glow = glow * ov + ov * 0.5;
    else glow += ov;
}
if (EdgeFade > 0.5)
    glow *= lerp(FadeEdge, FadeCentre, pow(abs(dot(normalize(VertexN), V)), max(FadePower, 0.0)));
float3 frame = pow(max(glow, 0.0), 1.0 / 2.2);
""" + SRGB_TO_LINEAR


def build_h3_holo(defaults):
    """M_CE_H3Holo: a Halo 3 layered hologram (ce_material_spec.py
    h3_holo), added to the frame unlit, two-sided."""
    m = fresh(ROOT, "M_CE_H3Holo", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_ADDITIVE)
    m.set_editor_property("two_sided", True)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    uv0 = g.uv(0)
    warp_uv = g.custom("return UV * X.xy + X.zw;", [("UV", uv0, ""), ("X", g.vector4("XformWarp", (1.0, 1.0, 0.0, 0.0)), "")],
                       output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 hologram warp uv")
    warp = g.texture("Warp", defaults["T_CE_White"], warp_uv)
    ov_uv = g.custom("return UV * X.xy + X.zw + S.xy * Time;",
                     [("UV", uv0, ""), ("X", g.vector4("H3HoloOverlayXform", (1.0, 1.0, 0.0, 0.0)), ""),
                      ("S", g.vector4("H3HoloOverlayScroll", (0.0, 0.0, 0.0, 0.0)), ""),
                      ("Time", g.node(unreal.MaterialExpressionTime), "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT2, description="H3 hologram overlay uv")
    overlay = g.texture("H3HoloOverlay", defaults["T_CE_White"], ov_uv)
    tex = g.node(unreal.MaterialExpressionTextureObjectParameter, x=-1100, parameter_name="Map",
                 texture=defaults["T_CE_White"], sampler_type=unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR)
    c = g.custom(H3_HOLO_CODE, [
        ("UV", uv0, ""), ("Time", g.node(unreal.MaterialExpressionTime), ""), ("Map", tex, ""),
        ("Warp", warp, "RGBA"), ("WarpAmount", g.vector4("WarpAmount", (0.0, 0.0, 0.0, 0.0)), ""),
        ("Overlay", overlay, "RGBA"), ("HasOverlay", g.scalar("HasH3HoloOverlay", 0.0), ""),
        ("OverlayMode", g.scalar("H3HoloOverlayMode", 0.0), ""),
        ("DetailBlend", g.scalar("H3HoloDetailBlend", 0.0), ""),
        ("X", g.vector4("Xform", (1.0, 1.0, 0.0, 0.0)), ""), ("S", g.vector4("Scroll", (0.0, 0.0, 0.0, 0.0)), ""),
        # depth, contrast, unused, layers of four
        ("Layer", g.vector4("Layer", (0.0, 1.0, 0.0, 1.0)), ""),
        # aspect ratio, depth darken
        ("Shape", g.vector4("Shape", (1.0, 1.0, 0.0, 0.0)), ""),
        ("Colour", g.vector("Colour", (1.0, 1.0, 1.0, 1.0)), ""),
        ("EdgeFade", g.scalar("EdgeFade", 0.0), ""),
        ("FadeCentre", g.vector("FadeCentre", (1.0, 1.0, 1.0, 1.0)), ""),
        ("FadeEdge", g.vector("FadeEdge", (0.0, 0.0, 0.0, 1.0)), ""),
        ("FadePower", g.scalar("FadePower", 1.0), ""),
        ("VertexN", g.node(unreal.MaterialExpressionVertexNormalWS), ""),
        ("Cam", g.node(unreal.MaterialExpressionCameraVectorWS), ""),
        ("P", g.node(unreal.MaterialExpressionWorldPosition), ""),
        ("DisplayGain", g.scalar("DisplayGain", DISPLAY_GAIN), ""),
        ("Exposure", g.scalar("Exposure", 1.0), ""),
    ], description="H3 hologram")
    c = g.times(c, g.illum_exposure())
    mel.connect_material_property(g.to_screen(c), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


def build_hidden():
    """M_CE_Hidden: draws nothing, casts nothing. A terrain slot whose CE
    scenery B30's own assets replace (tools/level/scenery_swap.py) points
    at it: the scenery is baked into the terrain mesh, a slot a shader."""
    m = fresh(ROOT, "M_CE_Hidden", unreal.Material, unreal.MaterialFactoryNew())
    m.set_editor_property("blend_mode", unreal.BlendMode.BLEND_MASKED)
    m.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    m.set_editor_property("used_with_static_lighting", False)
    g = Graph(m)
    mel.connect_material_property(g.node(unreal.MaterialExpressionConstant, x=-300, r=0.0), "",
                                  unreal.MaterialProperty.MP_OPACITY_MASK)
    mel.recompile_material(m)
    eal.save_loaded_asset(m)


if LIBRARY_ONLY:
    pass  # Forge reuses these graph builders under its own asset namespace.
elif TRIAL_ROOT:
    build_hidden()
    build_environment("M_CE_Landscape", False, defaults, land=True)
    deform = deform_globals()
    build_landscape_pbr(defaults, deform=deform)
    build_landscape_pbr(defaults, "M_CE_GroundPBR", land=False, deform=deform)
    build_alpine_apron(defaults)
    build_pwr_paving(defaults)
    build_pwr_rock(defaults)
    # The flares with their pulse in the material (upgrade_ce_map.py
    # bake_pulses points a remastered map's flares here).
    build_flare(defaults)
    build_cliff_pbr(defaults)
    build_cliff_pbr(defaults, "M_CE_CliffTess", tessellate=True, shade_uv=True)
    # The cladding rocks' master (clad_materials.py parents every clad MIC
    # here): their own vertex normals, NOT tessellated. Their displacement
    # (upgrade_ce_map.py TESS["clad_disp"]) is 0 on every map, so Nanite
    # tessellated them to move nothing: about 2 ms of a GTX 1080 Ti's frame
    # on Coagulation (2026-11-27). The name stays so published MICs keep
    # their parent; tessellate again only with a clad_disp above 0.
    build_cliff_pbr(defaults, "M_CE_CladTess")
    # Until the runtime pack carries it (MJOLNIRLevelLoader falls back here).
    build_plasma(defaults)
    # Converted props that move (physics_props): lit by Unreal.
    build_prop_lit(defaults)
    build_prop_overlay(defaults)
    # MJOLNIRLevelLoader takes only the environment masters from a trial
    # build (TRIAL_MASTERS); the rest stay the runtime pack's.
    unreal.log("MJOLNIR CE trial materials built")
else:
    # Every framebuffer blend, one- and two-sided (chicago flag bit 2: 38 stock
    # shaders, the teleporter fields).
    for blend_name, blend_mode in (("Add", unreal.BlendMode.BLEND_ADDITIVE),
                                   ("Alpha", unreal.BlendMode.BLEND_TRANSLUCENT),
                                   ("Mul", unreal.BlendMode.BLEND_MODULATE)):
        for two_sided in (False, True):
            for device in (False, True):
                build_transparent(f"M_CE_Transparent{blend_name}{'TwoSided' if two_sided else ''}"
                                  f"{'Device' if device else ''}",
                                  blend_mode, defaults, two_sided=two_sided, device=device)
    build_water(defaults)
    # Sky water replaces the frame rather than adding to it.
    build_water(defaults, "M_CE_WaterSky", unreal.BlendMode.BLEND_OPAQUE)
    build_h3_water(defaults)
    build_water_background(defaults)
    for two_sided in (False, True):
        build_glass(defaults, two_sided)
    build_flare(defaults)
    build_h2_sun_flare(defaults["T_CE_White"])
    build_plasma(defaults)
    build_light_volume(defaults)
    build_h3_particle(defaults)
    build_h3_particle(defaults, "M_CE_H3ParticleAlpha", unreal.BlendMode.BLEND_TRANSLUCENT)
    build_h3_plasma(defaults)
    build_h3_holo(defaults)
    build_reach_glass(defaults)
    unreal.log("MJOLNIR CE materials built")
