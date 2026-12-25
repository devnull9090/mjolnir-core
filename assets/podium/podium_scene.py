"""The stage inside Blender: its meshes and its camera. Used by the bake and the previews.

Blender is right-handed and in metres, so stage space's Y is mirrored:
(x, y, z) cm is (x, -y, z) / 100 there, and triangles keep their order.
"""
import math

import bpy
import numpy as np

import stage


def where(p):
    p = np.asarray(p, float)
    return np.stack([p[..., 0], -p[..., 1], p[..., 2]], -1) / 100.0


def mesh_object(name, data):
    """One of deck.py's meshes with its normals, both sets of texture
    coordinates (`detail`, `floor`) and its vertex colours (`parts`)."""
    mesh = bpy.data.meshes.new(name)
    triangles = np.array(data["triangles"], np.int32)
    mesh.from_pydata(where(data["positions"]).tolist(), [], triangles.tolist())
    corner = triangles.ravel()
    for layer, key in (("detail", "uv0"), ("floor", "uv1")):
        uv = np.array(data[key], np.float32)[corner]
        uv[:, 1] = 1 - uv[:, 1]                 # Blender's pictures count rows from the bottom
        mesh.uv_layers.new(name=layer).data.foreach_set("uv", uv.ravel())
    colours = mesh.attributes.new("parts", "FLOAT_COLOR", "POINT")
    colours.data.foreach_set("color", np.array(data["colours"], np.float32).ravel())
    mesh.polygons.foreach_set("use_smooth", np.ones(len(triangles), bool))
    normals = np.array(data["normals"], np.float32) * (1, -1, 1)
    mesh.normals_split_custom_set_from_vertices(normals.tolist())
    mesh.update()
    made = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(made)
    return made


def camera(width, height, moved=(0, 0, 0)):
    """The stage's camera for a window of this shape: wider ones keep the
    height of the view, squarer ones its width."""
    scene = bpy.context.scene
    eye = bpy.data.cameras.new("stage")
    tall = math.tan(math.radians(stage.FOV / 2))
    broad = tall * 16 / 9
    shape = width / height
    half = max(broad, tall * shape) if shape >= 16 / 9 else broad
    eye.sensor_fit, eye.sensor_width = "HORIZONTAL", 36.0
    eye.lens = 18.0 / half
    eye.clip_start, eye.clip_end = 0.02, 500.0
    made = bpy.data.objects.new("stage camera", eye)
    made.location = where(np.array(stage.CAMERA) + moved)
    # Blender's camera looks along its own -Z with Y up: stand it up, turn it to face -X, tip it up.
    made.rotation_euler = (math.radians(90 + stage.PITCH), 0, math.radians(90))
    scene.collection.objects.link(made)
    scene.camera = made
    scene.render.resolution_x, scene.render.resolution_y = width, height
    scene.render.resolution_percentage = 100
    return half
