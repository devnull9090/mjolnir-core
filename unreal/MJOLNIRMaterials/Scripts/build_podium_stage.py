"""Build the victory podium's set: the deck, the space behind it, the sun's
glare and the coloured band, in /Game/MJOLNIR/UI/Podium.

After a match MJOLNIRHud (Scripts/podium.lua) puts these four meshes high above
the map, stands the best three players on them and cuts to a camera in front.
Everything here is made by assets/podium: `python assets/podium/make.py` renders
the backdrop and works out the meshes, and its preview.py shows the whole stage
with the same material arithmetic as below. Change one, change the other.

  SM_MJPodiumDeck   lit, opaque. Pivot where first place stands, +X to the camera
  SM_MJPodiumSpace  one unlit picture, 60 m from the camera
  SM_MJPodiumGlow   additive, just in front of it
  SM_MJPodiumBand   translucent, between the figures and the railings

Parameters, for a material instance made at run time:
  Space, Glow, Band, Deck  scalar Brightness 1, scalar ExposureCancel 1
  Glow                     vector Tint (white)
  Band                     vector Color (its hue; the band is as light with any
                           of them), scalar Opacity
  Deck                     vector Figures (1 for each of the places 1, 2, 3 that
                           somebody stands on), scalar Sheen, FloorLight,
                           Ambient, Glint, Relief
What the pictures, the band and the deck's own light give off is divided by the
camera's exposure, so Brightness 1 looks as it was drawn whatever the camera
does. ExposureCancel 0 leaves them to the camera like any other glow. Lamps are
not part of this: they follow the camera's exposure. They are for the figures
and for the deck's railings; the floor takes little of them.

No label is made here. The user interface's label (build_mjolnir_ui.py
build_label) names every asset it finds under /Game/MJOLNIR/UI, so run this
first and that after it, and the podium ships in the same container.

    powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_podium_stage.py
"""
import gzip
import importlib.util
import json
import os
import subprocess
from pathlib import Path

import unreal

ROOT = "/Game/MJOLNIR/UI/Podium"
SOURCE = Path(__file__).resolve().parents[3] / "assets/podium"

# Library mode only imports the graph helpers; no CE assets or labels are built.
os.environ["MJ_CE_LIBRARY"] = "1"
module_spec = importlib.util.spec_from_file_location(
    "podium_ce_graphs", Path(__file__).with_name("build_ce_materials.py"))
ce = importlib.util.module_from_spec(module_spec)
module_spec.loader.exec_module(ce)

# ---------------------------------------------------------------- the shaders

# The same as glow.py. At counts from the sun in slopes of the camera's
# picture: x to the right, y up.
GLOW_CODE = r"""
float x = At.x, y = At.y;
float r = sqrt(x * x + y * y);
// Faint rays, more of them than the eye counts, none as long as its neighbour.
float a = atan2(y, x + 1e-6);
float rays = sin(a * 9.0 + 0.6) * sin(a * 14.0 + 2.1)
           + 0.8 * sin(a * 31.0 + 1.0) * sin(a * 5.0 + 4.0)
           + 0.7 * sin(a * 53.0 + 2.7) * sin(a * 21.0 + 0.3);
rays = 1.0 + 0.045 * rays * saturate(r / 0.03) * exp(-r / 0.35);
float fade = exp(-(r / 0.36) * (r / 0.36));
float core = 14.0 * exp(-(r / 0.0085) * (r / 0.0085));
float glare = 0.0027 * rays / (pow(max(x * x + 1.2 * y * y, 1e-10), 0.86) + 0.00036) * fade;
// The planet is dark against the sky beside it: on its face the glare is less
// than half as strong, but for the heart of it.
const float4 planet = float4(%(planet)s);
float inside = planet.w - acos(dot(normalize(float3(1.0, x + %(sun_right)s, y + %(sun_up)s)), planet.xyz));
glare *= 1.0 - 0.55 * smoothstep(0.004, 0.030, inside) * (1.0 - exp(-(r / 0.030) * (r / 0.030)));
// The flare a wide lens draws through a bright light: a flat, even bar across
// the picture with soft edges, a fierce short streak through the sun, and
// thinner ones that begin and end along the bar.
float wide = abs(x), up = abs(y);
float bar = exp(-pow(up / 0.0128, 3.0))
          * (0.18 * exp(-wide / 0.055) + (x > 0.0 ? 0.064 * exp(-pow(wide / 0.47, 4.0)) : 0.105 * exp(-wide / 0.19)));
float middle = exp(-pow(up / 0.0042, 4.0)) * (x > 0.0 ? 0.0 : 0.032 * exp(-wide / 0.60) * saturate(wide / 0.06));
float streak = exp(-(y / 0.0020) * (y / 0.0020))
             * (1.50 * exp(-pow(wide / 0.052, 4.0)) + 0.19 * smoothstep(0.0, 0.05, x) * (1.0 - smoothstep(0.235, 0.335, x)));
float below = (y + 0.0096) / 0.0021, above = (y - 0.0050) / 0.0011;
float left = (x + 0.055) / 0.050, right = (x - 0.31) / 0.055;
float thin = exp(-below * below) * 0.036 * smoothstep(0.27, 0.35, x) * (1.0 - smoothstep(0.50, 0.66, x))
           + exp(-above * above) * (0.055 * exp(-left * left) + 0.030 * exp(-right * right));
return (core * float3(1.0, 0.98, 0.94) + glare * float3(0.58, 1.0, 1.50)
        + (bar + middle + streak + thin) * float3(0.50, 0.97, 1.42)) * Tint.rgb * Brightness;
"""

# At.x runs along the band, a piece of a drum 116 degrees round; At.y is 0 on
# its upper edge and 1 on its lower one. Brightest near the middle, with a fine
# light line on each edge.
BAND_CODE = r"""
// The HUD's team colours are for words, and much brighter than a band behind
// three figures may be. Any colour gives as much light here as the mock-up's
// blue does (stage.py band_tone).
float3 hue = max(Color.rgb, 0.0);
hue *= min(0.2355 / max(dot(hue, float3(0.2126, 0.7152, 0.0722)), 1e-4), 0.50 / max(max(hue.r, max(hue.g, hue.b)), 1e-4));
float turn = (At.x * 2.0 - 1.0) * 1.0123 + 0.03;
float lift = 0.60 + 0.40 * exp(-7.7 * turn * turn);
float edge = saturate(1.0 - At.y / 0.0085) + 0.8 * saturate(1.0 - (1.0 - At.y) / 0.0085);
return float4(hue * lift * (1.0 + 0.55 * edge) * Brightness, saturate(Opacity * (1.0 + 0.17 * edge)));
"""

# How much bare steel shows, how rough it is and how light: from the detail
# tiles and the part's own numbers in its vertex colour (assets/podium/deck.py:
# red openness, green wear, blue shade, alpha bare metal). Last, how much gloss
# lamps may find: none on the floor.
STEEL_CODE = r"""
float worn = smoothstep(0.0, 0.55, Part.g * 1.35 + Mask.b - 0.85);
float steel = max(Part.a, worn);
float standing = saturate((At.z - 1.5) / 1.5);
// The game traces reflections only on what is smoother than 0.4, and coloured
// specks showed there on the railings' scratched steel. What stands on the
// floor stays duller than that, so that it looks the same whatever the
// reflections are set to. The floor takes none of the engine's: its own
// (SHEEN_CODE) goes by this number too.
float rough = clamp(Mask.r + 0.10 * (1.0 - Part.b) - steel * 0.10, lerp(0.12, 0.46, standing), 0.90);
float tone = (0.45 + Part.b * 1.1) * (0.35 + Mask.g * 1.3);
return float4(steel, rough, tone, standing);
"""

# The floor's light is nearly all its own (SHEEN_CODE). Seen from this low, a
# lamp behind the figures would turn it white, and the key light that a figure
# needs would turn it grey: it takes little of theirs, most round the figures.
LAMPLIT_CODE = r"""
float2 off = (At.xy - float2(%(pool)s)) / %(pool_reach)s;
return Base * lerp((1.0 - Steel.r) * (0.09 + 0.21 * exp(-dot(off, off))), 1.0, Steel.a);
"""

NORMAL_CODE = r"""
// The texture holds the relief eight times too steep (deck_textures.py).
return normalize(float3(Relief / 8.0 * Bump.xy, Bump.z));
"""

# What the damp steel mirrors. The camera is so low that the floor is mostly a
# rough mirror, and the light it would have to mirror is a picture on a screen
# that no reflection of the game's reaches. sheen.py worked out the smeared
# reflection for every direction a mirror ray can take; this looks it up and
# leaves out what the railings hide (the floor map's green) and what the
# figures hide: from this low only their legs, two for each. To it come a pool
# of light round the figures, with the shadows they would throw in the light of
# the picture's sun, and a trace of light for the parts no lamp finds.
SHEEN_CODE = r"""
const float3 stageEye = float3(%(camera)s);
const float3 stageRight = float3(%(right)s), stageUp = float3(%(up)s), stageAhead = float3(%(ahead)s);
float3 away = reflect(-normalize(ToEye), normalize(Bent));
float3 from = At - stageEye;
float along = dot(away, stageAhead);
float reach = (%(screen)s - dot(from, stageAhead)) / max(along, 0.02);
float2 spot = (float2(dot(from, stageRight), dot(from, stageUp))
             + float2(dot(away, stageRight), dot(away, stageUp)) * reach) / %(screen)s;
float s = clamp(spot.x / %(sheen_reach)s * 0.5 + 0.5, 0.004, 0.996) * 0.5;
float t = clamp((%(sheen_top)s - spot.y) / (%(sheen_top)s - %(sheen_bottom)s), 0.008, 0.992);
float3 sharp = Texture2DSampleLevel(Smeared, SmearedSampler, float2(s, t), 0).rgb;
float3 dull = Texture2DSampleLevel(Smeared, SmearedSampler, float2(s + 0.5, t), 0).rgb;
float3 seen = lerp(sharp, dull, smoothstep(0.18, 0.55, Steel.g)) * smoothstep(0.05, 0.25, along);

float level = sqrt(max(dot(away.xy, away.xy), 1e-4));
const float2 places[3] = { %(places)s };
const float2 sunward = float2(%(sunward)s);
float free = 1.0, sunlit = 1.0;
for (int k = 0; k < 3; k++)
{
    float2 to = places[k] - At.xy;
    float off = dot(to, away.xy) / level;
    float beside = abs(abs(to.x * away.y - to.y * away.x) / level - 24.0);
    float body = (1.0 - saturate((beside - 9.0) / (7.0 + max(off, 0.0) * 0.16)))
               * smoothstep(-30.0, 0.0, off) * exp(-max(off, 0.0) / 500.0)
               * (1.0 - smoothstep(150.0, 225.0, At.z + off * away.z / level));
    free *= 1.0 - body * Figures[k];
    off = dot(to, sunward);
    beside = abs(abs(to.x * sunward.y - to.y * sunward.x) - 24.0);
    float dark = (1.0 - saturate((beside - 10.0) / (6.0 + max(off, 0.0) * 0.09)))
               * smoothstep(-30.0, 0.0, off) * exp(-max(off, 0.0) / 260.0);
    sunlit *= 1.0 - 0.85 * dark * Figures[k];
}
seen *= smoothstep(0.1, 0.8, Part.r) * Floor.g * free * (0.55 + Mask.g * 0.9) * Sheen * SheenColor;
float2 apart = (At.xy - float2(%(pool)s)) / %(pool_reach)s;
// Polished steel glints in the sun, the more the nearer to it the eye sees the spot.
float2 seenAt = float2(dot(from, stageRight), dot(from, stageUp)) / max(dot(from, stageAhead), 1.0);
float glint = Glint * Part.a * Part.a * Steel.a * exp(length(seenAt - float2(%(sun)s)) / -0.145);
float even = Ambient * (1.0 + glint) + FloorLight * exp(-dot(apart, apart)) * sunlit * (1.0 - Steel.a);
return (seen + Base * Part.r * Floor.r * even * AmbientColor) * Brightness;
"""


# ------------------------------------------------------------------- textures

def draw_steel():
    """The steel's two textures are drawn when first wanted, not kept in the
    repository (assets/podium/.gitignore). Unreal's own Python has no numpy,
    so the machine's does it."""
    wanted = [SOURCE / "T_MJPodiumDeckNormal.png", SOURCE / "T_MJPodiumDeckMask.png"]
    if all(p.is_file() for p in wanted):
        return
    clean = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
    subprocess.run(["python", str(SOURCE / "make.py"), "steel"], env=clean, check=False)
    if not all(p.is_file() for p in wanted):
        raise FileNotFoundError("run `python assets/podium/make.py steel` first: the deck's textures are missing")


def texture(name, compression, wrap=False, srgb=False, mips=True):
    file = SOURCE / f"{name}.png"
    if not file.is_file():
        raise FileNotFoundError(f"{file} (python assets/podium/make.py makes it)")
    made = ce.import_texture(str(file), ROOT, name)
    if made is None:
        raise RuntimeError(f"{name} did not import")
    address = unreal.TextureAddress.TA_WRAP if wrap else unreal.TextureAddress.TA_CLAMP
    made.set_editor_properties({
        "srgb": srgb,
        "compression_settings": compression,
        "mip_gen_settings": unreal.TextureMipGenSettings.TMGS_SIMPLE_AVERAGE if mips
        else unreal.TextureMipGenSettings.TMGS_NO_MIPMAPS,
        "address_x": address,
        "address_y": address,
        # Seen for five seconds after a cut: a blurred start would be all of it.
        "never_stream": True,
        # The settings menu's texture quality is for the world's textures.
        "lod_group": unreal.TextureGroup.TEXTUREGROUP_UI,
    })
    ce.eal.save_loaded_asset(made)
    return made


# ------------------------------------------------------------------ materials

def master(name, blend):
    made = ce.fresh(ROOT, name, unreal.Material, unreal.MaterialFactoryNew())
    made.set_editor_property("blend_mode", blend)
    made.set_editor_property("used_with_static_lighting", False)
    return made


def unlit(name, blend):
    made = master(name, blend)
    made.set_editor_property("shading_model", unreal.MaterialShadingModel.MSM_UNLIT)
    # Flat sheets with nothing behind them to save: never missing from any side.
    made.set_editor_property("two_sided", True)
    # The stage stands above the map; the map's fog must not wash over it.
    made.set_editor_property("use_translucency_vertex_fog", False)
    return made


def listed(values):
    """Numbers as shader code has them."""
    return ", ".join("%.6f" % v for v in values)


def connect(node, pin, target):
    if not ce.mel.connect_material_property(node, pin, target):
        raise RuntimeError(f"cannot connect {node.get_name()}.{pin!r} to {target}")


def finish(material):
    ce.mel.recompile_material(material)
    if not ce.eal.save_loaded_asset(material):
        raise RuntimeError(f"{material.get_name()} did not save")
    return material


def space_material(picture, peak):
    material = unlit("M_MJPodiumSpace", unreal.BlendMode.BLEND_OPAQUE)
    g = ce.Graph(material)
    seen = g.texture("Picture", picture, g.uv(0), unreal.MaterialSamplerType.SAMPLERTYPE_COLOR)
    light = g.custom("return Picture.rgb * %.3f * Brightness;" % peak,
                     [("Picture", seen, ""), ("Brightness", g.scalar("Brightness", 1.0), "")], description="Podium space")
    connect(g.to_screen(light), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    return finish(material)


def glow_material(stage):
    material = unlit("M_MJPodiumGlow", unreal.BlendMode.BLEND_ADDITIVE)
    g = ce.Graph(material)
    light = g.custom(GLOW_CODE % {"planet": listed(stage["planet"]), "sun_right": listed(stage["sun"][:1]),
                                  "sun_up": listed(stage["sun"][1:])},
                     [("At", g.uv(0), ""), ("Tint", g.vector("Tint", (1.0, 1.0, 1.0, 1.0)), ""),
                      ("Brightness", g.scalar("Brightness", 1.0), "")], description="Podium glow")
    connect(g.to_screen(light), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    return finish(material)


def band_material(look):
    material = unlit("M_MJPodiumBand", unreal.BlendMode.BLEND_TRANSLUCENT)
    g = ce.Graph(material)
    band = g.custom(BAND_CODE, [("At", g.uv(0), ""), ("Color", g.vector("Color", (*look["band_colour"], 1.0)), ""),
                                ("Opacity", g.scalar("Opacity", look["band_opacity"]), ""),
                                ("Brightness", g.scalar("Brightness", 1.0), "")],
                    output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="Podium band")
    connect(g.to_screen(g.mask(band, r=True, g=True, b=True)), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    connect(g.mask(band, a=True), "", unreal.MaterialProperty.MP_OPACITY)
    return finish(material)


def deck_material(pictures, stage, look):
    material = master("M_MJPodiumDeck", unreal.BlendMode.BLEND_OPAQUE)
    g = ce.Graph(material)
    linear = unreal.MaterialSamplerType.SAMPLERTYPE_LINEAR_COLOR
    detail = g.uv(0)
    mask = g.texture("Mask", pictures["Mask"], detail, linear)
    bump = g.texture("Bump", pictures["Normal"], detail, unreal.MaterialSamplerType.SAMPLERTYPE_NORMAL)
    floor = g.texture("Floor", pictures["Floor"], g.uv(1), linear)
    vertex = g.node(unreal.MaterialExpressionVertexColor)
    part = g.node(unreal.MaterialExpressionAppendVector, x=-1200)
    ce.link(vertex, "", part, "A")
    ce.link(vertex, "A", part, "B")

    # The deck's light is worked out in the stage's own space, so the stage may
    # stand anywhere and face any way.
    def in_stage(source):
        turned = g.node(unreal.MaterialExpressionTransform, x=-800,
                        transform_source_type=unreal.MaterialVectorCoordTransformSource.TRANSFORMSOURCE_WORLD,
                        transform_type=unreal.MaterialVectorCoordTransform.TRANSFORM_LOCAL)
        ce.link(g.node(source), "", turned, "")
        return turned

    place = g.node(unreal.MaterialExpressionTransformPosition, x=-800,
                   transform_source_type=unreal.MaterialPositionTransformSource.TRANSFORMPOSSOURCE_WORLD,
                   transform_type=unreal.MaterialPositionTransformSource.TRANSFORMPOSSOURCE_LOCAL)
    ce.link(g.node(unreal.MaterialExpressionWorldPosition), "", place, "")
    reach, top, bottom = stage["sheen"]
    numbers = {
        "camera": listed(stage["camera"]), "right": listed(stage["right"]), "up": listed(stage["up"]),
        "ahead": listed(stage["ahead"]), "screen": "%.1f" % stage["screen"], "sheen_reach": "%.4f" % reach,
        "sheen_top": "%.4f" % top, "sheen_bottom": "%.4f" % bottom, "sunward": listed(stage["sunward"]),
        "sun": listed(stage["sun"]),
        "places": ", ".join("float2(%s)" % listed(p[:2]) for p in stage["figures"]),
        "pool": listed(stage["pool"][:2]), "pool_reach": "%.1f" % stage["pool"][2],
    }

    steel = g.custom(STEEL_CODE, [("Part", part, ""), ("Mask", mask, ""), ("At", place, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT4, description="Podium steel")
    base = g.custom("return lerp(Paint.rgb, Metal.rgb, Steel.r) * Steel.b;",
                    [("Paint", g.vector("Paint", (*look["paint"], 1.0)), ""),
                     ("Metal", g.vector("Steel", (*look["steel"], 1.0)), ""), ("Steel", steel, "")],
                    description="Podium steel's colour")
    lamplit = g.custom(LAMPLIT_CODE % numbers, [("Base", base, ""), ("Steel", steel, ""), ("At", place, "")],
                       description="Podium steel under lamps")
    metal = g.custom("return (Steel.r * 0.65 + 0.35) * Steel.a;", [("Steel", steel, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="Podium steel's metal")
    gloss = g.custom("return Steel.a * 0.5;", [("Steel", steel, "")],
                     output=unreal.CustomMaterialOutputType.CMOT_FLOAT1, description="Podium steel's gloss")
    normal = g.custom(NORMAL_CODE, [("Bump", bump, ""), ("Relief", g.scalar("Relief", look["relief"]), "")],
                      description="Podium steel's relief")
    connect(lamplit, "", unreal.MaterialProperty.MP_BASE_COLOR)
    connect(metal, "", unreal.MaterialProperty.MP_METALLIC)
    connect(gloss, "", unreal.MaterialProperty.MP_SPECULAR)
    connect(g.mask(steel, g=True), "", unreal.MaterialProperty.MP_ROUGHNESS)
    connect(normal, "", unreal.MaterialProperty.MP_NORMAL)
    connect(g.mask(part, r=True), "", unreal.MaterialProperty.MP_AMBIENT_OCCLUSION)

    smeared = g.node(unreal.MaterialExpressionTextureObjectParameter, parameter_name="Smeared",
                     texture=pictures["Sheen"], sampler_type=linear)
    light = g.custom(SHEEN_CODE % numbers, [
        ("At", place, ""), ("ToEye", in_stage(unreal.MaterialExpressionCameraVectorWS), ""),
        ("Bent", in_stage(unreal.MaterialExpressionPixelNormalWS), ""), ("Part", part, ""), ("Mask", mask, ""),
        ("Floor", floor, ""), ("Steel", steel, ""), ("Base", base, ""), ("Smeared", smeared, ""),
        ("Figures", g.vector("Figures", (1.0, 1.0, 1.0, 1.0)), ""),
        ("Sheen", g.scalar("Sheen", look["sheen"]), ""),
        ("SheenColor", g.vector("SheenColor", (*look["sheen_colour"], 1.0)), ""),
        ("FloorLight", g.scalar("FloorLight", look["floor_light"]), ""),
        ("Ambient", g.scalar("Ambient", look["ambient"]), ""), ("Glint", g.scalar("Glint", look["glint"]), ""),
        ("AmbientColor", g.vector("AmbientColor", (*look["ambient_colour"], 1.0)), ""),
        ("Brightness", g.scalar("Brightness", 1.0), ""),
    ], description="Podium sheen")
    connect(g.to_screen(light), "", unreal.MaterialProperty.MP_EMISSIVE_COLOR)
    return finish(material)


# --------------------------------------------------------------------- meshes

def static_mesh(name, data, material):
    """One of deck.py's meshes as it stands in the book: a position, normal and
    colour for each vertex, two texture coordinates for each corner."""
    mesh = ce.fresh(ROOT, name, unreal.StaticMesh, None)
    indices = [i for triangle in data["triangles"] for i in triangle]
    corners = [unreal.Vector2D(*data[layer][i]) for i in indices for layer in ("uv0", "uv1")]
    # By name: unreal.Color counts blue, green, red when they are left out.
    colours = [unreal.Color(**{c: round(v * 255) for c, v in zip("rgba", rgba)}) for rgba in data["colours"]]
    slot = "Podium"
    if not unreal.MjolnirUIBuilderLibrary.build_attributed_static_mesh(
            mesh, [unreal.Vector(*p) for p in data["positions"]], [unreal.Vector(*n) for n in data["normals"]],
            indices, corners, 2, [0] * len(data["triangles"]), [slot], colours):
        raise RuntimeError(f"{name} was not built")
    nanite = mesh.get_editor_property("nanite_settings")
    nanite.set_editor_property("enabled", False)
    slots = [s.copy() for s in mesh.get_editor_property("static_materials")]
    slots[0].set_editor_property("material_interface", material)
    mesh.set_editor_properties({"nanite_settings": nanite, "static_materials": slots, "light_map_coordinate_index": 0,
                                "light_map_resolution": 4, "has_navigation_data": False})
    body = mesh.get_editor_property("body_setup")
    collision = body.get_editor_property("default_instance").copy()
    collision.set_editor_property("collision_profile_name", "NoCollision")
    body.set_editor_properties({"never_needs_cooked_collision_data": True, "default_instance": collision,
                                "collision_trace_flag": unreal.CollisionTraceFlag.CTF_USE_SIMPLE_AS_COMPLEX})
    if not ce.eal.save_loaded_asset(mesh, only_if_is_dirty=False):
        raise RuntimeError(f"{name} did not save")

    # The set only works where it was drawn: check what came out against the book.
    bounds = mesh.get_bounds()
    low, high = bounds.origin - bounds.box_extent, bounds.origin + bounds.box_extent
    built = [[low.x, low.y, low.z], [high.x, high.y, high.z]]
    drawn = [[f(p[k] for p in data["positions"]) for k in range(3)] for f in (min, max)]
    if any(abs(a - b) > 0.1 for x, y in zip(built, drawn) for a, b in zip(x, y)):
        raise RuntimeError(f"{name} spans {built}, not {drawn}")
    if mesh.get_num_triangles(0) != len(data["triangles"]):
        raise RuntimeError(f"{name} has {mesh.get_num_triangles(0)} triangles, not {len(data['triangles'])}")
    unreal.log("MJOLNIR podium %s: %d triangles, from (%.1f, %.1f, %.1f) to (%.1f, %.1f, %.1f)" % (
        name, len(data["triangles"]), *built[0], *built[1]))
    return mesh


def build():
    with gzip.open(SOURCE / "podium_meshes.json.gz", "rt", encoding="utf-8") as file:
        book = json.load(file)
    stage, look, meshes = book["stage"], book["look"], book["meshes"]
    draw_steel()
    compression = unreal.TextureCompressionSettings
    picture = texture("T_MJPodiumSpace", compression.TC_BC7, srgb=True)
    pictures = {
        "Normal": texture("T_MJPodiumDeckNormal", compression.TC_NORMALMAP, wrap=True),
        "Mask": texture("T_MJPodiumDeckMask", compression.TC_BC7, wrap=True),
        "Floor": texture("T_MJPodiumDeckFloor", compression.TC_BC7),
        # Half floats: dark, smooth and small.
        "Sheen": texture("T_MJPodiumSheen", compression.TC_HDR, mips=False),
    }
    materials = {
        "SM_MJPodiumDeck": deck_material(pictures, stage, look),
        "SM_MJPodiumSpace": space_material(picture, stage["peak"]),
        "SM_MJPodiumGlow": glow_material(stage),
        "SM_MJPodiumBand": band_material(look),
    }
    for name, material in materials.items():
        static_mesh(name, meshes[name], material)
    total = sum(len(m["triangles"]) for m in meshes.values())
    unreal.log(f"MJOLNIR podium stage built: {len(materials)} meshes, {total} triangles, {len(pictures) + 1} textures in {ROOT}")


build()
