"""The stage as the game will show it, for judging it without the game.

    blender --background --factory-startup --python preview.py -- <pictures' folder> <out.npy>
        [--size 1344x756] [--move x,y,z] [--samples 48] [--cpu] [--figures folder] [--without band,glow]
        [--lights name=factor,...] [--look name=value,...] [--band r,g,b] [--part left,right,bottom,top]

The materials do here what build_podium_stage.py's do in Unreal, and only the
lamps' direct light is counted, so nothing on the picture is a favour of the
path tracer. The result is scene light; develop.py turns it into a picture.
"""
import math
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).parent))
import nodes  # noqa: E402
import podium_scene  # noqa: E402
import stage  # noqa: E402
from stage import LOOK  # noqa: E402

GIVEN = sys.argv[sys.argv.index("--") + 1:]
WORK, OUT = Path(GIVEN[0]), Path(GIVEN[1])


def option(name, default):
    return GIVEN[GIVEN.index(name) + 1] if name in GIVEN else default


WIDTH, HEIGHT = (int(n) for n in option("--size", "1344x756").split("x"))
MOVE = tuple(float(n) for n in option("--move", "0,0,0").split(","))
WITHOUT = option("--without", "").split(",")
LIT = dict(pair.split("=") for pair in option("--lights", "").split(",") if pair)
LOOK.update({name: float(value) for name, value in (pair.split("=") for pair in option("--look", "").split(",") if pair)})
TEAM = [float(n) for n in option("--band", "").split(",") if n] or LOOK["band_colour"]

# The game's lamps (mods/MJOLNIRHud/Scripts/podium_stage.lua LIGHTS), in stage
# space (cm). Strength is candela at an exposure of 1, which is that table's
# power over 265; `on` says which of the figures (f) and the deck (d) a lamp
# lights; `gloss` is Unreal's specular scale. The sun's lamp stands where the
# picture has the sun; the deck already mirrors that, so the lamp adds little
# gloss of its own.
LAMPS = {
    "key": dict(at=(520, 380, 380), aim=(-70, 10, 110), strength=226, colour=(1.0, 0.93, 0.84), cone=34, size=26, on="f"),
    "fill": dict(at=(600, -330, 100), aim=(-90, -20, 95), strength=49, colour=(0.80, 0.90, 1.0), cone=40, size=60, on="f"),
    "sun": dict(at=(-760, 192, 326), aim=(-60, 10, 60), strength=226, colour=(0.62, 0.84, 1.0), cone=36, size=10, on="fd", gloss=0.12),
    "rim": dict(at=(-430, -560, 300), aim=(-90, -40, 110), strength=264, colour=(0.55, 0.78, 1.0), cone=38, size=16, on="f"),
    # Low, under the camera: it finds the ledge, the railings and the rib and
    # passes over the floor.
    "deck": dict(at=(700, 0, 22), aim=(-300, 0, 60), strength=98, colour=(0.74, 0.88, 1.0), cone=56, size=30, on="d", shadow=False),
}


def picture(name, path=None, array=None, linear=True):
    """An image from a file, or from numbers whose first row is the top one."""
    if path is not None:
        made = bpy.data.images.load(str(path))
    else:
        height, width, channels = array.shape
        full = np.ones((height, width, 4), np.float32)
        full[..., :channels] = array
        made = bpy.data.images.new(name, width, height, alpha=False, float_buffer=True)
        made.colorspace_settings.name = "Non-Color"
        made.pixels.foreach_set(full[::-1].ravel())
        made.update()
        made.pack()
    if linear:
        made.colorspace_settings.name = "Non-Color"
    return made


def sample(g, image, at, extension="REPEAT", interpolation="Linear"):
    node = g.node("ShaderNodeTexImage", image=image, extension=extension, interpolation=interpolation)
    g.join(at, node.inputs["Vector"])
    return nodes.Vector(g, node.outputs["Color"])


def unlit(name, build, see_through=False):
    """A material that only gives light off, straight to the camera."""
    made = bpy.data.materials.new(name)
    made.use_nodes = True
    tree = made.node_tree
    tree.nodes.clear()
    g = nodes.Graph(tree)
    out = tree.nodes.new("ShaderNodeOutputMaterial")
    colour, cover = build(g)
    give = tree.nodes.new("ShaderNodeEmission")
    g.join(colour, give.inputs["Color"])
    last = give.outputs[0]
    if see_through:
        clear = tree.nodes.new("ShaderNodeBsdfTransparent")
        g.join(g.mix(cover, (1.0, 1.0, 1.0), (0.0, 0.0, 0.0)) if cover is not None else (1.0, 1.0, 1.0), clear.inputs["Color"])
        both = tree.nodes.new("ShaderNodeAddShader")
        tree.links.new(last, both.inputs[0])
        tree.links.new(clear.outputs[0], both.inputs[1])
        last = both.outputs[0]
    tree.links.new(last, out.inputs[0])
    made.cycles.emission_sampling = "NONE"
    return made


def only_seen(made):
    """In the picture, but neither lighting nor shading anything."""
    made.visible_diffuse = made.visible_glossy = made.visible_shadow = made.visible_transmission = False


def deck_material(figures):
    made, g, shader = nodes.material("deck")
    made.cycles.emission_sampling = "NONE"
    detail = g.out(g.node("ShaderNodeUVMap", uv_map="detail"), "UV")
    floor = g.out(g.node("ShaderNodeUVMap", uv_map="floor"), "UV")
    parts = g.node("ShaderNodeAttribute", attribute_name="parts")
    openness, wear, shade = g.out(parts, "Color").parts()
    bare = nodes.Value(g, parts.outputs["Alpha"])
    rough, light, bite = sample(g, picture("mask", WORK / "T_MJPodiumDeckMask.png"), detail).parts()
    nx, ny, nz = sample(g, picture("normal", WORK / "T_MJPodiumDeckNormal.png"), detail).parts()
    daylight, mirrored, _ = sample(g, picture("floor map", WORK / "T_MJPodiumDeckFloor.png"), floor, "EXTEND").parts()

    relief = LOOK["relief"] / 8.0
    bent = g.vector((nx * 2 - 1) * relief * 0.5 + 0.5, (1 - ny * 2) * relief * 0.5 + 0.5, nz)
    tilt = g.node("ShaderNodeNormalMap", uv_map="detail")
    g.join(bent, tilt.inputs["Color"])
    normal = nodes.Vector(g, tilt.outputs[0])

    # Worn edges show steel through the finish, in patches.
    worn = (wear * 1.35 + bite - 0.85).ramp(0.0, 0.55)
    steel = bare.max(worn)
    tone = (0.45 + shade * 1.1) * (0.35 + light * 1.3)
    base = g.mix(steel, LOOK["paint"], LOOK["steel"]) * tone
    metal = steel * 0.65 + 0.35
    geometry = g.node("ShaderNodeNewGeometry")
    flip = (1.0, -1.0, 1.0)
    at = g.out(geometry, "Position") * (100.0, -100.0, 100.0)
    px, py, pz = at.parts()
    gloss = ((pz - 1.5) / 1.5).clamp()          # 1 on what stands, 0 on the floor
    smoothness = (rough + 0.10 * (1 - shade) - steel * 0.10).max(gloss * 0.34 + 0.12).min(0.9)
    # The floor's light is nearly all its own, worked out below. Seen from this
    # low, a lamp behind the figures would turn it white, and the key light
    # that a figure needs would turn it grey: it takes no gloss from a lamp and
    # little of the light. It is lightest round the figures.
    cx, cy, wide = stage.POOL
    dx, dy = (px - cx) / wide, (py - cy) / wide
    pool = g.math("EXPONENT", (dx * dx + dy * dy) * -1.0)
    g.join(base * (gloss + (1 - gloss) * (1 - steel) * (pool * 0.21 + 0.09)), shader.inputs["Base Color"])
    g.join(metal * gloss, shader.inputs["Metallic"])
    g.join(gloss * 0.5, shader.inputs["Specular IOR Level"])
    g.join(smoothness, shader.inputs["Roughness"])
    g.join(normal, shader.inputs["Normal"])

    # The mirrored backdrop.
    eye = g.out(geometry, "Incoming") * flip
    n = normal * flip
    away = n * (n.dot(eye) * 2.0) - eye
    right, up, ahead = (tuple(float(c) for c in a) for a in stage.axes())
    from_eye = at - stage.CAMERA
    along = away.dot(ahead)
    reach = (stage.SCREEN - from_eye.dot(ahead)) / along.max(0.02)
    u = (from_eye.dot(right) + away.dot(right) * reach) / stage.SCREEN
    v = (from_eye.dot(up) + away.dot(up) * reach) / stage.SCREEN
    s = (u / stage.SHEEN_REACH * 0.5 + 0.5).max(0.004).min(0.996)
    t = 1.0 - ((stage.SHEEN_TOP - v) / (stage.SHEEN_TOP - stage.SHEEN_BOTTOM)).max(0.008).min(0.992)
    smear = picture("sheen", WORK / "T_MJPodiumSheen.png")
    sharp = sample(g, smear, g.vector(s * 0.5, t, 0.0), "EXTEND")
    dull = sample(g, smear, g.vector(s * 0.5 + 0.5, t, 0.0), "EXTEND")
    seen = g.mix(smoothness.ramp(0.18, 0.55), sharp, dull) * along.ramp(0.05, 0.25)
    # The figures stand in the way of what the floor mirrors, and in the light
    # of the picture's sun. From this low only their legs do, two for each.
    def legs(to_x, to_y, way_x, way_y, wide, soft, spread, fade):
        """How much of a figure's legs lies that way, and how far off they are."""
        off = to_x * way_x + to_y * way_y
        beside = ((to_x * way_y - to_y * way_x).abs() - 24.0).abs()
        there = 1.0 - ((beside - wide) / (soft + off.max(0.0) * spread)).clamp()
        return there * off.ramp(-30.0, 0.0) * g.math("EXPONENT", off.max(0.0) / -fade), off

    ax, ay, az = away.parts()
    level = (ax * ax + ay * ay).max(1e-4) ** 0.5
    sx, sy = stage.sunward()
    free = sunlit = g.math("ADD", 1.0, 0.0)
    for present, (fx, fy, _) in zip(figures, stage.FIGURES):
        tx, ty = fx - px, fy - py
        body, off = legs(tx, ty, ax / level, ay / level, 9.0, 7.0, 0.16, 500.0)
        free = free * (1.0 - body * (pz + off * az / level).ramp(225.0, 150.0) * present)
        dark, _ = legs(tx, ty, sx, sy, 10.0, 6.0, 0.09, 260.0)
        sunlit = sunlit * (1.0 - dark * 0.85 * present)
    seen = seen * (openness.ramp(0.1, 0.8) * mirrored * free * (0.55 + light * 0.9) * LOOK["sheen"]) * LOOK["sheen_colour"]
    # Polished steel glints in the sun, the more the nearer to it the eye sees
    # the spot.
    deep = from_eye.dot(ahead).max(1.0)
    gx, gy = from_eye.dot(right) / deep - stage.SUN[0], from_eye.dot(up) / deep - stage.SUN[1]
    glint = bare * bare * gloss * g.math("EXPONENT", (gx * gx + gy * gy) ** 0.5 / -0.145) * LOOK["glint"]
    even = pool * sunlit * LOOK["floor_light"] * (1 - gloss) + LOOK["ambient"] * (1.0 + glint)
    glow = seen + base * (openness * daylight * even) * LOOK["ambient_colour"]
    g.join(glow, shader.inputs["Emission Color"])
    shader.inputs["Emission Strength"].default_value = 1.0
    return made


def build_stage(figures):
    meshes = stage.read_meshes(WORK / "podium_meshes.json.gz")["meshes"]
    deck = podium_scene.mesh_object("deck", meshes["SM_MJPodiumDeck"])
    deck.data.materials.append(deck_material(figures))

    def space(g):
        at = g.out(g.node("ShaderNodeUVMap", uv_map="detail"), "UV")
        node = g.node("ShaderNodeTexImage", image=picture("space", WORK / "T_MJPodiumSpace.png", linear=False), extension="EXTEND")
        g.join(at, node.inputs["Vector"])
        return nodes.Vector(g, node.outputs["Color"]) * stage.PEAK, None
    screen = podium_scene.mesh_object("space", meshes["SM_MJPodiumSpace"])
    screen.data.materials.append(unlit("space", space))
    only_seen(screen)

    if "glow" not in WITHOUT:
        import glow
        us = (np.arange(4480) + 0.5) / 4480 * 2.24 - 1.12
        vs = 0.50 - (np.arange(1120) + 0.5) / 1120 * 1.12
        light = glow.glow(*np.meshgrid(us, vs))
        flare = podium_scene.mesh_object("glow", meshes["SM_MJPodiumGlow"])

        def shine(g):
            x, y, _ = g.out(g.node("ShaderNodeUVMap", uv_map="detail"), "UV").parts()
            # The sheet's coordinates count from the sun; loading turned its rows over (1 - y).
            u, v = x + stage.SUN[0], (1 - y) + stage.SUN[1]
            return sample(g, picture("glare", array=light), g.vector((u + 1.12) / 2.24, 1 - (0.50 - v) / 1.12, 0.0), "EXTEND"), None
        flare.data.materials.append(unlit("glow", shine, True))
        only_seen(flare)

    if "band" not in WITHOUT:
        def stripe(g):
            along, down, _ = g.out(g.node("ShaderNodeUVMap", uv_map="detail"), "UV").parts()
            down = 1 - down
            turn = (along * 2 - 1) * 1.0123
            middle = g.math("EXPONENT", (turn + 0.03) * (turn + 0.03) * -7.7)
            lift = 0.60 + middle * 0.40
            line = (1 - (down / 0.0085).clamp()) + (1 - ((1 - down) / 0.0085).clamp()) * 0.8
            colour = g.vector(*stage.band_tone(TEAM)) * (lift * (1 + line * 0.55))
            cover = ((1 + line * 0.17) * LOOK["band_opacity"]).min(1.0)
            return colour * cover, cover
        stripe_mesh = podium_scene.mesh_object("band", meshes["SM_MJPodiumBand"])
        stripe_mesh.data.materials.append(unlit("band", stripe, True))
        only_seen(stripe_mesh)
    return deck


def lamps(figures, deck):
    groups = {}
    for key, objects in (("f", figures), ("d", [deck])):
        groups[key] = bpy.data.collections.new("lit " + key)
        for each in objects:
            groups[key].objects.link(each)
    both = bpy.data.collections.new("lit fd")
    for each in [*figures, deck]:
        both.objects.link(each)
    groups["fd"] = both
    for name, lamp in LAMPS.items():
        if lamp["on"] == "f" and not figures:       # an empty group would mean everything
            continue
        # A lamp with less gloss is two here: one gives all of its light, the
        # other only what a matt surface returns.
        gloss = lamp.get("gloss", 1.0)
        for share, glossy in ((gloss, True), (1 - gloss, False)):
            if share <= 0:
                continue
            light = bpy.data.lights.new(name, "SPOT")
            light.energy = 4 * math.pi * lamp["strength"] * float(LIT.get(name, 1)) * share
            light.color = lamp["colour"]
            light.spot_size, light.spot_blend = math.radians(2 * lamp["cone"]), 0.6
            light.shadow_soft_size = lamp["size"] / 100
            light.use_shadow = lamp.get("shadow", True)
            made = bpy.data.objects.new(name, light)
            at, aim = (Vector(podium_scene.where(p)) for p in (lamp["at"], lamp["aim"]))
            made.location = at
            made.rotation_euler = (aim - at).to_track_quat("-Z", "Y").to_euler()
            made.visible_glossy = glossy
            bpy.context.scene.collection.objects.link(made)
            made.light_linking.receiver_collection = groups[lamp["on"]]


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    nodes.gpu(scene, int(option("--samples", "48")))
    if "--cpu" in GIVEN:
        scene.cycles.device = "CPU"
    scene.cycles.max_bounces = 0
    scene.cycles.transparent_max_bounces = 8
    scene.cycles.use_denoising = False
    nodes.sky(scene, 0.0)
    folder = option("--figures", "")
    figures = []
    present = (0.0, 0.0, 0.0)
    if folder:
        import preview_figures
        figures = preview_figures.stand(Path(folder))
        present = (1.0, 1.0, 1.0)
    deck = build_stage(present)
    lamps(figures, deck)
    podium_scene.camera(WIDTH, HEIGHT, MOVE)
    if "--part" in GIVEN:                       # a piece of the picture, 0 to 1, for a look at full size
        scene.render.use_border = scene.render.use_crop_to_border = True
        (scene.render.border_min_x, scene.render.border_max_x, scene.render.border_min_y,
         scene.render.border_max_y) = (float(n) for n in option("--part", "").split(","))
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_depth = "32"
    path = OUT.with_suffix(".exr")
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)
    taken = bpy.data.images.load(str(path))
    taken.colorspace_settings.name = "Non-Color"
    pixels = np.empty(len(taken.pixels), np.float32)
    taken.pixels.foreach_get(pixels)
    np.save(OUT, pixels.reshape(taken.size[1], taken.size[0], -1)[::-1, :, :3].astype(np.float32))
    path.unlink()
    print("MJOLNIR preview", OUT, flush=True)


main()
