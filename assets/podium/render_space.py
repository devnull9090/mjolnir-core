"""The backdrop's planet and Halo ring, rendered in Blender.

    blender --background --factory-startup --python render_space.py -- <out folder> [scale] [planet|ring] [--cpu] [--samples 20]
        [--part left,right,bottom,top]      only this part of the near view, 0 to 1, for trying a shader at full size

Writes `planet` and `ring`, each seen at two densities: `near` for what a 16:9
picture shows and `wide` for everything the backdrop covers. They are plain
linear light with coverage in the fourth channel (numpy, 16-bit float), and
compose_space.py puts them together with the sky.

The scene stands in the camera's own frame: the camera at the origin, looking
along -Z, so a thing at slopes (u, v) stands along (u, v, -1).
"""
import math
import sys
from pathlib import Path

import bpy
import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
import nodes  # noqa: E402
from stage import PLANET_AT, PLANET_EDGE, VIEWS  # noqa: E402

GIVEN = sys.argv[sys.argv.index("--") + 1:]
OUT = Path(GIVEN[0])
SCALE = float(GIVEN[1]) if len(GIVEN) > 1 else 1.0
PART = [float(n) for n in GIVEN[GIVEN.index("--part") + 1].split(",")] if "--part" in GIVEN else None
SUBJECTS = [s for s in ("planet", "ring") if s in GIVEN] or ["planet", "ring"]

PLANET_FAR = 10.0               # any distance does: its size follows from the edge

# The ring: a circle of radius 1 seen from outside it and a little off its
# plane, so that it shows as a long narrow loop. What the picture has of it is
# the far side's inner face, from behind the planet up to the loop's tip at the
# upper right, where it turns back towards us. Fitted to the mock-up's edges;
# measured with x right, y up and z into the picture.
RING_CENTRE = np.array((-0.3119, -0.2441, 1.6157))
RING_AXIS = np.array((0.5908, -0.7918, 0.1553))
RING_HALF = 0.0155              # half the band's width
RING_FROM, RING_TO = 38, 206    # the degrees of it that are made


def ring_mesh():
    """The band's cross-section swept round the circle. Its UVs run along the
    ring and across the band, both in widths of the band."""
    axis = RING_AXIS / np.linalg.norm(RING_AXIS)
    side = np.cross((0.0, 1.0, 0.0), axis)
    side /= np.linalg.norm(side)
    other = np.cross(axis, side)
    h = RING_HALF
    # (across, inwards): the floor of the band, a wall on either side of it,
    # and the hull behind, chamfered.
    wall, rim, hull = 0.12 * h, 0.050 * h, 0.40 * h
    profile = [(-h, 0.0), (h, 0.0), (h, wall * 0.75), (h + rim * 0.35, wall), (h + rim, wall), (h + rim * 1.35, wall * 0.7),
               (h + rim * 1.35, -hull * 0.55), (h * 0.72, -hull), (-h * 0.72, -hull), (-h - rim * 1.35, -hull * 0.55),
               (-h - rim * 1.35, wall * 0.7), (-h - rim, wall), (-h - rim * 0.35, wall), (-h, wall * 0.75)]
    steps = np.radians(np.linspace(RING_FROM, RING_TO, 4200))
    count = len(profile)
    verts = np.zeros((len(steps), count, 3))
    for k, (a, i) in enumerate(profile):
        verts[:, k] = (RING_CENTRE + np.outer(np.cos(steps), side) * (1 - i) + np.outer(np.sin(steps), other) * (1 - i)
                       + axis * a)
    verts[..., 2] *= -1         # Blender's camera looks down its own -Z
    faces, uvs, slots = [], [], []
    along = steps / (2 * h)
    for s in range(len(steps) - 1):
        for k in range(count):
            n = (k + 1) % count
            faces.append((s * count + k, s * count + n, (s + 1) * count + n, (s + 1) * count + k))
            a0, a1 = profile[k][0] / (2 * h), profile[n][0] / (2 * h)
            uvs += [(along[s], a0), (along[s], a1), (along[s + 1], a1), (along[s + 1], a0)]
            slots.append(0 if k == 0 else 1)
    mesh = bpy.data.meshes.new("ring")
    mesh.from_pydata(verts.reshape(-1, 3).tolist(), [], faces)
    layer = mesh.uv_layers.new(name="band")
    layer.data.foreach_set("uv", np.array(uvs, np.float32).ravel())
    mesh.polygons.foreach_set("material_index", np.array(slots, np.int32))
    mesh.update()
    return mesh


def planet_material():
    made, g, shader = nodes.material("planet")
    at = g.out(g.node("ShaderNodeTexCoord"), "Object") * (1 / math.sin(math.radians(PLANET_EDGE)) / PLANET_FAR)
    # Weather drifts in bands and curls: the place where the cloud noise is
    # looked up is itself pushed about by slower noise. Not far, or the push
    # combs the fine cloud out into hair.
    slow = (g.noise(at, 1.4, 2, 0.45, colour=True) - (0.5, 0.5, 0.5)) * 0.60
    curl = (g.noise(at + slow * 0.6, 4.6, 2, 0.45, colour=True) - (0.5, 0.5, 0.5)) * 0.10
    there = at + slow * 0.6 + curl
    system = g.noise(there, 2.6, 4, 0.50)                                   # where the weather is
    deck_ = g.noise(there + (0.0, 0.0, 5.0), 7.5, 14, 0.60)                 # its broken decks
    cells = g.noise(there + (0.0, 3.0, 0.0), 27.0, 11, 0.60)                # and the small fair-weather cloud
    body = (system + deck_ * 0.95 + cells * 0.22).ramp(1.00, 1.24)
    small = (cells + system * 0.55).ramp(0.76, 0.98) * 0.50
    thick = (body * (0.50 + cells * 0.95)).max(small * 0.8).clamp()
    veil = (system * 0.9 + deck_ * 0.5).ramp(0.62, 0.92) * 0.22
    # Land under it, dry and dark, with a coast where the height crosses zero.
    ground = g.noise(at + (3.1, 0.4, 1.7), 2.4, 15, 0.60)
    ridge = g.noise(at + (3.1, 0.4, 1.7), 11.0, 13, 0.62, kind="RIDGED_MULTIFRACTAL", offset=0.9, gain=1.5)
    land = ground.ramp(0.535, 0.555)
    soil = g.mix(g.noise(at, 9.0, 12, 0.66).ramp(0.36, 0.64), (0.036, 0.048, 0.040), (0.115, 0.098, 0.078))
    soil = g.mix(ridge.ramp(0.7, 2.2) * 0.55, soil, (0.20, 0.19, 0.18))
    sea = g.mix(ground.ramp(0.36, 0.545), (0.008, 0.026, 0.060), (0.020, 0.090, 0.120))
    surface = g.mix(land, sea, soil)
    colour = g.mix(veil, surface, (0.46, 0.58, 0.72))
    colour = g.mix(thick, colour, (0.78, 0.84, 0.90))
    g.join(colour, shader.inputs["Base Color"])
    # Towering cloud throws a little relief; seas gleam, but only just.
    height = thick * (0.55 + deck_ * 0.6 + cells * 0.55)
    g.join(g.bump(height, 0.75, 0.022), shader.inputs["Normal"])
    g.join(g.mix((thick * 3 + land).clamp(), (0.42,) * 3, (0.95,) * 3), shader.inputs["Roughness"])
    shader.inputs["Specular IOR Level"].default_value = 0.12
    return made


def ring_material():
    made, g, shader = nodes.material("ring floor")
    uv = g.out(g.node("ShaderNodeUVMap", uv_map="band"), "UV")
    along, across, _ = uv.parts()
    # From this far its seas, lands and weather are streaks that run along it.
    at = g.vector(along * 0.42, across, 0.0)
    push = (g.noise(at, 0.8, 2, 0.5, colour=True) - (0.5, 0.5, 0.5)) * 0.5
    ground = g.noise(at + push + (0.0, 0.0, 4.0), 0.62, 12, 0.60)
    ridge = g.noise(at + push + (0.0, 0.0, 9.0), 3.0, 10, 0.60, kind="RIDGED_MULTIFRACTAL", offset=0.9, gain=1.5)
    land = ground.ramp(0.47, 0.53)
    soil = g.mix(g.noise(at + (0.0, 0.0, 2.0), 1.9, 9, 0.62).ramp(0.36, 0.64), (0.105, 0.105, 0.092), (0.215, 0.185, 0.150))
    soil = g.mix(ridge.ramp(0.9, 2.0) * 0.6, soil, (0.36, 0.35, 0.33))
    sea = g.mix(ground.ramp(0.34, 0.50), (0.040, 0.066, 0.100), (0.075, 0.120, 0.150))
    surface = g.mix(land, sea, soil)
    drift = g.vector(along * 0.17, across, 0.0) + push * 0.40
    cloud = g.noise(drift + (0.0, 0.0, 13.0), 3.0, 13, 0.62)
    fleece = g.noise(at * (0.7, 1.0, 1.0) + push * 0.5 + (0.0, 0.0, 21.0), 8.5, 11, 0.62)
    cover = (cloud + fleece * 0.45).ramp(0.63, 0.92)
    colour = g.mix(cover * 0.90, surface, (0.78, 0.83, 0.88))
    # The air held in by the walls, bluer towards them.
    colour = g.mix(across.abs().ramp(0.18, 0.52) * 0.40 + 0.08, colour, (0.32, 0.45, 0.60))
    g.join(colour, shader.inputs["Base Color"])
    height = cover * (cloud * 0.7 + fleece * 0.7) + land * ridge * 0.12
    g.join(g.bump(height, 0.7, 0.0030), shader.inputs["Normal"])
    shader.inputs["Roughness"].default_value = 0.85
    shader.inputs["Specular IOR Level"].default_value = 0.10

    # Its walls and its back: the same air on them, so that no hard line runs
    # along the band's edges.
    metal, g, shader = nodes.material("ring hull")
    shader.inputs["Base Color"].default_value = (0.16, 0.22, 0.29, 1)
    shader.inputs["Emission Color"].default_value = (0.034, 0.056, 0.082, 1)
    shader.inputs["Emission Strength"].default_value = 1.0
    shader.inputs["Roughness"].default_value = 0.8
    shader.inputs["Specular IOR Level"].default_value = 0.10
    return made, metal


def lamp(scene, name, towards, strength, colour):
    """Sunlight that comes from `towards` (camera frame)."""
    light = bpy.data.lights.new(name, "SUN")
    light.energy, light.color, light.angle = strength, colour, 0.0
    holder = bpy.data.objects.new(name, light)
    from mathutils import Vector
    holder.rotation_euler = Vector(towards).to_track_quat("Z", "Y").to_euler()
    scene.collection.objects.link(holder)
    return holder


def scene_for(what):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    nodes.gpu(scene, int(GIVEN[GIVEN.index("--samples") + 1]) if "--samples" in GIVEN else 20)
    if "--cpu" in GIVEN:
        scene.cycles.device = "CPU"
    scene.cycles.max_bounces = 2
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.pixel_filter_type = "BLACKMAN_HARRIS"
    scene.render.film_transparent = True
    scene.render.image_settings.file_format = "OPEN_EXR"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.image_settings.color_depth = "32"
    nodes.sky(scene, 0.0)
    if what == "planet":
        towards = np.array((*PLANET_AT, -1.0))
        towards /= np.linalg.norm(towards)
        radius = PLANET_FAR * math.sin(math.radians(PLANET_EDGE))
        bpy.ops.mesh.primitive_uv_sphere_add(segments=384, ring_count=192, radius=radius, location=towards * PLANET_FAR)
        ball = bpy.context.object
        ball.data.shade_smooth()
        ball.data.materials.append(planet_material())
        # The sun stands behind the planet's edge. Lit from there the disc
        # would be a hair-thin crescent; its light is brought round until the
        # weather near the edge shows.
        lamp(scene, "sun", (0.78, -0.02, -0.62), 4.2, (1.0, 0.97, 0.93))
        lamp(scene, "ring shine", (0.35, 0.10, 0.93), 0.018, (0.55, 0.75, 1.0))
    else:
        ring = bpy.data.objects.new("ring", ring_mesh())
        for each in ring_material():
            ring.data.materials.append(each)
        scene.collection.objects.link(ring)
        # Square to the band's middle, so that its light goes gently towards
        # both ends.
        lamp(scene, "sun", (-0.60, -0.50, 0.60), 3.4, (1.0, 0.97, 0.93))
    return scene


def shoot(scene, what):
    for name, ((left, right, bottom, top), density) in VIEWS.items():
        wide, high = right - left, top - bottom
        eye = bpy.data.cameras.new(name)
        eye.sensor_fit, eye.sensor_width = "HORIZONTAL", 36.0
        eye.lens = 36.0 / wide
        eye.shift_x, eye.shift_y = (left + right) / 2 / wide, (bottom + top) / 2 / wide
        eye.clip_start, eye.clip_end = 0.0005, 1000
        holder = bpy.data.objects.new(name, eye)
        scene.collection.objects.link(holder)
        scene.camera = holder
        scene.render.resolution_x = round(wide * density * SCALE)
        scene.render.resolution_y = round(high * density * SCALE)
        if PART:
            scene.render.use_border = scene.render.use_crop_to_border = True
            (scene.render.border_min_x, scene.render.border_max_x, scene.render.border_min_y, scene.render.border_max_y) = PART
            name = "part"
        path = OUT / f"{what}_{name}.exr"
        scene.render.filepath = str(path)
        bpy.ops.render.render(write_still=True)
        picture = bpy.data.images.load(str(path))
        picture.colorspace_settings.name = "Non-Color"
        pixels = np.empty(len(picture.pixels), np.float32)
        picture.pixels.foreach_get(pixels)
        pixels = pixels.reshape(picture.size[1], picture.size[0], 4)[::-1]
        np.save(OUT / f"{what}_{name}.npy", pixels.astype(np.float16))
        path.unlink()
        print("MJOLNIR rendered", what, name, pixels.shape, "covered", round(float((pixels[..., 3] > 0.5).mean()), 4), flush=True)
        if PART:
            break


OUT.mkdir(parents=True, exist_ok=True)
for subject in SUBJECTS:
    shoot(scene_for(subject), subject)
