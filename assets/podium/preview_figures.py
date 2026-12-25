"""Three Spartans for the preview, put together from parts exported out of an
installed game. The folder is the caller's own; nothing of it is kept here.

    mjolnir mesh export --asset Default/Mesh/SK_Spartans_Default --out <folder>/SK_Default.glb
    mjolnir mesh export --asset Default/Mesh/SM_Spartans_<Part>_Default --out <folder>/P_<Part>.glb
    mjolnir texture export --asset Default/Textures/T_Spartans_Default_Armor_D --mip 2 --out <folder>/T_Spartans_Default_Armor_D.png
    (and _N, _ORME, and OG_Color/T_Spartans_OG_Color_Armor_Masks)
"""
import json
import struct

import bpy
import numpy as np

import nodes
import stage

# Armour and trim for first, second and third place, after the mock-up.
COLOURS = (((0.085, 0.092, 0.098), (0.60, 0.045, 0.030)), ((0.56, 0.030, 0.028), (0.70, 0.16, 0.05)), ((0.36, 0.235, 0.115), (0.30, 0.20, 0.10)))
VISORS = ((0.85, 0.05, 0.03), (0.9, 0.55, 0.12), (0.10, 0.10, 0.10))


def read(path):
    raw = path.read_bytes()
    size = struct.unpack("<I", raw[12:16])[0]
    return json.loads(raw[20:20 + size]), raw[28 + size:]


def numbers(doc, blob, index):
    accessor = doc["accessors"][index]
    view = doc["bufferViews"][accessor["bufferView"]]
    kind = {5126: "<f4", 5123: "<u2", 5125: "<u4"}[accessor["componentType"]]
    wide = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[accessor["type"]]
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    return np.frombuffer(blob, kind, accessor["count"] * wide, start).reshape(-1, wide)


def turn(q):
    x, y, z, w = q
    return np.array(((1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)),
                     (2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)),
                     (2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y))))


def bones(doc):
    """Every node's place in the figure."""
    nodes_, parent = doc["nodes"], {}
    for k, node in enumerate(nodes_):
        for child in node.get("children", []):
            parent[child] = k

    def own(node):
        if "matrix" in node:
            return np.array(node["matrix"]).reshape(4, 4).T
        m = np.eye(4)
        m[:3, :3] = turn(node.get("rotation", (0, 0, 0, 1))) * np.array(node.get("scale", (1, 1, 1)))
        m[:3, 3] = node.get("translation", (0, 0, 0))
        return m
    out = {}
    for k, node in enumerate(nodes_):
        m, at = own(node), k
        while at in parent:
            at = parent[at]
            m = own(nodes_[at]) @ m
        out[node.get("name", str(k))] = m
    return out


def figure(folder):
    """One Spartan: positions, normals, texture coordinates, triangles (glTF axes, metres)."""
    doc, blob = read(folder / "SK_Default.glb")
    places = bones(doc)
    pieces = [(doc, blob, np.eye(4))]
    for path in sorted(folder.glob("P_*.glb")):
        pieces.append((*read(path), places[path.stem[2:]]))
    out, base = ([], [], [], []), 0
    for doc, blob, place in pieces:
        for part in doc["meshes"][0]["primitives"]:
            at = part["attributes"]
            p, n, t = (numbers(doc, blob, at[k]).astype(np.float64) for k in ("POSITION", "NORMAL", "TEXCOORD_0"))
            out[0].append(p @ place[:3, :3].T + place[:3, 3])
            out[1].append(n @ place[:3, :3].T)
            out[2].append(t)
            out[3].append(numbers(doc, blob, part["indices"]).reshape(-1, 3).astype(np.int64) + base)
            base += len(p)
    return [np.concatenate(o) for o in out]


def armour(folder, name, colours, visor):
    made, g, shader = nodes.material(name)
    uv = g.out(g.node("ShaderNodeUVMap", uv_map="uv"), "UV") * (1 / 6, 1.0, 1.0)

    def read_map(file, plain=True):
        image = bpy.data.images.load(str(folder / file), check_existing=True)
        if plain:
            image.colorspace_settings.name = "Non-Color"
        node = g.node("ShaderNodeTexImage", image=image)
        g.join(uv, node.inputs["Vector"])
        return nodes.Vector(g, node.outputs["Color"])
    paint = read_map("T_Spartans_Default_Armor_D.png", False)
    occlusion, rough, metal = read_map("T_Spartans_Default_Armor_ORME.png").parts()
    mask = read_map("T_Spartans_OG_Color_Armor_Masks.png").parts()[0]
    bright = paint.dot((0.33, 0.34, 0.33))
    # Trim goes to a few tiles of the sheet, which is enough to break the figure up.
    u, _, _ = uv.parts()
    trim = g.math("FRACT", u * 12.0 + 0.2).ramp(0.70, 0.72) * g.noise(uv * (6.0, 1.0, 1.0), 5.0, 1).ramp(0.50, 0.52)
    coat = g.mix(trim, colours[0], colours[1]) * (bright * 10.0).min(2.2)
    colour = g.mix(mask, paint * 0.9, coat)
    glass = (metal - 0.8).ramp(0.0, 0.1) * (1.0 - rough.ramp(0.12, 0.3)) * (1 - mask)
    colour = g.mix(glass, colour, visor)
    g.join(colour * (0.35 + occlusion * 0.65), shader.inputs["Base Color"])
    g.join(rough.max(0.18), shader.inputs["Roughness"])
    g.join(metal, shader.inputs["Metallic"])
    nx, ny, nz = read_map("T_Spartans_Default_Armor_N.png").parts()
    x, y = nx * 2 - 1, ny * 2 - 1
    up = (1 - x * x - y * y).max(0.0) ** 0.5
    tilt = g.node("ShaderNodeNormalMap", uv_map="uv")
    g.join(g.vector(nx, 1 - ny, up * 0.5 + 0.5), tilt.inputs["Color"])
    g.join(nodes.Vector(g, tilt.outputs[0]), shader.inputs["Normal"])
    return made


def stand(folder):
    points, normals, uvs, triangles = figure(folder)
    print("figure stands", round(float(points[:, 1].min()), 3), "to", round(float(points[:, 1].max()), 3), "m", flush=True)
    made = []
    for k, (x, y, _) in enumerate(stage.FIGURES):
        mesh = bpy.data.meshes.new(f"figure{k + 1}")
        # glTF is right-handed with Y up; Blender has Z up.
        mesh.from_pydata(np.stack([points[:, 0], -points[:, 2], points[:, 1] - points[:, 1].min()], -1).tolist(), [], triangles.tolist())
        uv = uvs[triangles.ravel()].astype(np.float32).copy()
        uv[:, 1] = 1 - uv[:, 1]
        mesh.uv_layers.new(name="uv").data.foreach_set("uv", uv.ravel())
        mesh.polygons.foreach_set("use_smooth", np.ones(len(triangles), bool))
        mesh.normals_split_custom_set_from_vertices(np.stack([normals[:, 0], -normals[:, 2], normals[:, 1]], -1).tolist())
        mesh.materials.append(armour(folder, f"armour{k + 1}", COLOURS[k], VISORS[k]))
        thing = bpy.data.objects.new(mesh.name, mesh)
        thing.location = (x / 100, -y / 100, 0)
        bpy.context.scene.collection.objects.link(thing)
        made.append(thing)
    return made
