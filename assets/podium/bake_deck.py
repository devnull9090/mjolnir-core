"""What the deck's own parts hide: daylight for every vertex and for the floor,
and the backdrop's reflection in the floor.

    blender --background --factory-startup --python bake_deck.py -- <podium_meshes.json.gz> <floor map.png> [--cpu]

Writes each deck vertex's openness into its colour's red, and the floor map:
red is how open the floor is to the sky, green how much of what it mirrors
towards the stage's camera is sky rather than ledge or railing.
"""
import math
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).parent))
import deck  # noqa: E402
import nodes  # noqa: E402
import podium_scene  # noqa: E402
import stage  # noqa: E402

MESHES, MAP = (Path(p) for p in sys.argv[sys.argv.index("--") + 1:][:2])
SIZE = 1024


def spread(count):
    """Directions over a hemisphere, more of them straight up, as light counts."""
    k = np.arange(count) + 0.5
    r, turn = np.sqrt(k / count), k * math.pi * (3 - math.sqrt(5))
    return np.stack([r * np.cos(turn), r * np.sin(turn), np.sqrt(1 - r * r)], -1)


def openness(data):
    """How much of the sky each vertex sees past the deck's other parts, up to 2.5 m away."""
    points, normals = podium_scene.where(data["positions"]), np.array(data["normals"]) * (1, -1, 1)
    tree = BVHTree.FromPolygons([tuple(p) for p in points], data["triangles"])
    rays = spread(56)
    seen, out = {}, np.ones(len(points))
    for k, (p, n) in enumerate(zip(points, normals)):
        key = (*np.round(p, 3), *np.round(n, 1))
        if key not in seen:
            side = np.cross(n, (0, 0, 1) if abs(n[2]) < 0.9 else (1, 0, 0))
            side /= np.linalg.norm(side)
            ways = rays @ np.array((side, np.cross(n, side), n))
            start = Vector(p + n * 0.004)
            free = 0.0
            for way in ways:
                hit = tree.ray_cast(start, Vector(way), 2.5)
                free += 1.0 if hit[0] is None else min(hit[3] / 2.5, 1.0) ** 0.7
            seen[key] = free / len(ways)
        out[k] = seen[key]
    return out


def floor_map(data):
    scene = bpy.context.scene
    nodes.gpu(scene, 96)
    if "--cpu" in sys.argv:
        scene.cycles.device = "CPU"
    scene.cycles.max_bounces = 1
    nodes.sky(scene, 1.0)
    # Everything that stands on the floor, but not the floor itself.
    blank = np.array(data["uv1"])
    standing = (np.abs(blank - deck.BLANK).max(1) < 1e-6) & (np.array(data["positions"])[:, 2] > -1.49)
    parts = dict(data)
    parts["triangles"] = [t for t in data["triangles"] if standing[t[0]]]
    hider = podium_scene.mesh_object("parts", parts)
    dark, g, shader = nodes.material("dark")
    shader.inputs["Base Color"].default_value = (0, 0, 0, 1)
    shader.inputs["Specular IOR Level"].default_value = 0
    hider.data.materials.append(dark)

    edge = deck.outline()
    x0, x1, y0, y1 = deck.FLOOR
    sheet = {"positions": [(*p, 0.05) for p in edge], "normals": [(0, 0, 1)] * len(edge), "colours": [(1, 1, 1, 1)] * len(edge),
             "uv0": [(0, 0)] * len(edge), "uv1": [((p[1] - y0) / (y1 - y0), (p[0] - x0) / (x1 - x0)) for p in edge],
             "triangles": [(0, k + 1, k) for k in range(1, len(edge) - 1)]}
    floor = podium_scene.mesh_object("floor", sheet)
    if floor.data.polygons[0].normal.z < 0:
        floor.data.flip_normals()
    floor.data.uv_layers.active_index = 1
    podium_scene.camera(1344, 756)

    def bake(kind, roughness):
        surface = bpy.data.materials.new(kind)
        surface.use_nodes = True
        tree = surface.node_tree
        tree.nodes.clear()
        out = tree.nodes.new("ShaderNodeOutputMaterial")
        shade = tree.nodes.new("ShaderNodeBsdfAnisotropic" if kind == "mirror" else "ShaderNodeBsdfDiffuse")
        shade.inputs["Color"].default_value = (1, 1, 1, 1)
        shade.inputs["Roughness"].default_value = roughness
        tree.links.new(shade.outputs[0], out.inputs[0])
        picture = bpy.data.images.new(kind, SIZE, SIZE, alpha=False, float_buffer=True)
        picture.colorspace_settings.name = "Non-Color"
        node = tree.nodes.new("ShaderNodeTexImage")
        node.image = picture
        tree.nodes.active = node
        floor.data.materials.clear()
        floor.data.materials.append(surface)
        bpy.ops.object.select_all(action="DESELECT")
        floor.select_set(True)
        bpy.context.view_layer.objects.active = floor
        scene.render.bake.view_from = "ACTIVE_CAMERA"
        scene.render.bake.margin = 24
        scene.render.bake.use_pass_direct = scene.render.bake.use_pass_indirect = True
        bpy.ops.object.bake(type="COMBINED")
        pixels = np.empty(SIZE * SIZE * 4, np.float32)
        picture.pixels.foreach_get(pixels)
        return pixels.reshape(SIZE, SIZE, 4)[::-1, :, 0].copy()

    lit, mirrored = bake("daylight", 0.5), bake("mirror", 0.42)
    hider.hide_render = True
    alone = bake("mirror", 0.42)
    return lit, mirrored / np.maximum(alone, 1e-3)


def softened(picture, passes=2):
    """The grain of the bake smoothed away."""
    for _ in range(passes):
        for axis in (0, 1):
            picture = (np.roll(picture, 1, axis) + 2 * picture + np.roll(picture, -1, axis)) / 4
    return picture


bpy.ops.wm.read_factory_settings(use_empty=True)
meshes = stage.read_meshes(MESHES)["meshes"]
steel = meshes["SM_MJPodiumDeck"]
free = openness(steel)
seam = np.array(steel["positions"])[:, 2] <= -1.49
for k, colour in enumerate(steel["colours"]):
    colour[0] = round(float(0.12 if seam[k] else free[k]), 3)
stage.write_meshes(MESHES, meshes)
print("MJOLNIR deck openness: middle", round(float(np.median(free)), 3), "least", round(float(free.min()), 3), flush=True)

lit, mirrored = floor_map(steel)
lit, mirrored = np.clip(softened(lit), 0, 1), np.clip(softened(mirrored, 3), 0, 1)
code = np.stack([lit, mirrored, np.zeros_like(lit)], -1)
# No floor lies in the blank corner: everything that is not floor reads 1 there.
code[-12:, -12:] = code[:12, -12:] = 1.0
picture = bpy.data.images.new("floor map", SIZE, SIZE, alpha=False)
picture.colorspace_settings.name = "Non-Color"
picture.pixels.foreach_set(np.dstack([code, np.ones_like(lit)])[::-1].astype(np.float32).ravel())
picture.filepath_raw, picture.file_format = str(MAP), "PNG"
picture.save()
print("MJOLNIR floor map", MAP, "daylight", [round(float(np.percentile(lit, q)), 3) for q in (1, 50, 99)],
      "mirrored", [round(float(np.percentile(mirrored, q)), 3) for q in (1, 25, 50, 99)], flush=True)
