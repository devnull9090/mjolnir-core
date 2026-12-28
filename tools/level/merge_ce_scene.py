#!/usr/bin/env python3
"""Merge a staged CE map's scenery and sky into its BSP render mesh.

    merge_ce_scene.py <staging dir> <out.gltf> [--sky-radius 4000]

The converted terrain is one mesh (tools/level/convert_ce_map.sh, step 3), so
the scenery the scenario places and the sky draw as more sections of it, each
with the material of its CE shader:

- every scenery and light fixture placement's model (`models/*.gltf`), moved
  to its CE position and rotation, and lit the way CE lights objects (no
  lightmap of their own: an ambient term, a light from the dominant
  direction and a bounce off the floor, all taken from the BSP under the
  object; see `object_lighting`). Each placement gets one texel of a page of
  its own (`object_lighting.png`, material `<shader>__lmobj`) holding its
  brightest lighting, and each vertex an incident direction whose dot with
  the vertex normal is that vertex's share of it, which the environment
  master's bumped-lightmap term, lm * sat(N.L) at full weight, multiplies
  back out. The page's other columns hold each placement's reflection tint
  and change colours A-D (`change_colors`), which object shaders read;
- the scenario's first sky model (`*__sky.gltf`; the BSP draws the first
  of the skies a scenario lists), its origin (the viewer) put at the map's
  centre and scaled until its nearest layer is `--sky-radius` metres away,
  so the map sits well inside it (a sky entry with `world_scale` is
  instead drawn about the world origin at that scale: Halo 3's skies are
  modelled around the map itself);
  its sections are named `<shader>__sky` and carry no lightmap or fog.

Writes a self-contained glTF (one .bin beside it) with the BSP's attributes
on every primitive: POSITION, NORMAL, TANGENT, TEXCOORD_0, TEXCOORD_1 and
_INCIDENT. With --translucent, the transparent (chicago, water, glass, plasma) shaders' sections go
to a second glTF: Unreal only puts a mesh in its translucency pass when the
mesh's own material slots ask for it, and a rewritten mesh keeps its donor's
single slot.
"""
import argparse
import json
import math
import os
import struct
import sys

import numpy as np

WU_TO_M = 3.048
# Plasma (spla) too: on the opaque mesh M_CE_Plasma drew nothing, and the
# fallback before it a white rod (Yoyorast's energy beams, 2026-10-13).
# Halo 3's light volumes (ltvl) and particle cards (h3prt) are added glow.
# Halo 3's placed decals (h3decal, `decal_prims`) blend over the surfaces.
TRANSPARENT = ("schi", "scex", "swat", "sgla", "spla", "ltvl", "h3prt", "h3decal")
# The placed objects' lighting, one texel block each (see object_lighting).
OBJECT_LIGHTING_PAGE = "object_lighting.png"
LUMA = np.array([0.2126, 0.7152, 0.0722])


def load_gltf(path):
    with open(path, encoding="utf-8") as _fh:
        g = json.load(_fh)
    with open(os.path.join(os.path.dirname(path), g["buffers"][0]["uri"]), "rb") as _fh:
        buf = _fh.read()
    return g, buf


def accessor(g, buf, i):
    a = g["accessors"][i]
    bv = g["bufferViews"][a["bufferView"]]
    n = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[a["type"]]
    dtype = {5126: np.float32, 5125: np.uint32, 5123: np.uint16, 5121: np.uint8}[a["componentType"]]
    off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
    stride = bv.get("byteStride", 0)
    count = a["count"]
    item = np.dtype(dtype).itemsize * n
    if stride and stride != item:
        raw = np.frombuffer(buf, np.uint8, count * stride, off).reshape(count, stride)[:, :item]
        out = raw.copy().view(dtype).reshape(count, n)
    else:
        out = np.frombuffer(buf, dtype, count * n, off).reshape(count, n)
    return out.astype(np.float64) if dtype == np.float32 else out.astype(np.uint32)


def dominant_joint(g, buf, at):
    """Return the dominant joint index per vertex using WEIGHTS_0 when present."""
    if "JOINTS_0" not in at:
        return None
    j = accessor(g, buf, at["JOINTS_0"])
    if "WEIGHTS_0" in at:
        w = accessor(g, buf, at["WEIGHTS_0"])
        return j[np.arange(len(j)), np.argmax(w, axis=1)]
    return j[:, 0]


def primitives(g, buf):
    """Every primitive of every mesh, with its node transform applied, as
    dicts of numpy arrays plus its material's name and extras."""
    out = []
    for node in g["nodes"]:
        if "mesh" not in node:
            continue
        m = np.eye(4)
        if "matrix" in node:
            m = np.array(node["matrix"]).reshape(4, 4).T
        else:
            t = node.get("translation", [0, 0, 0])
            r = node.get("rotation", [0, 0, 0, 1])
            s = node.get("scale", [1, 1, 1])
            x, y, z, w = r
            rot = np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])
            m[:3, :3] = rot * np.array(s)
            m[:3, 3] = t
        for p in g["meshes"][node["mesh"]]["primitives"]:
            at = p["attributes"]
            pos = accessor(g, buf, at["POSITION"])
            pos = pos @ m[:3, :3].T + m[:3, 3]
            nrm = accessor(g, buf, at["NORMAL"]) @ m[:3, :3].T if "NORMAL" in at else np.tile([0, 1, 0], (len(pos), 1))
            nrm /= np.maximum(np.linalg.norm(nrm, axis=1, keepdims=True), 1e-9)
            mat = g["materials"][p["material"]] if "material" in p else {"name": "none"}
            out.append({
                "pos": pos, "nrm": nrm,
                "uv0": accessor(g, buf, at["TEXCOORD_0"]) if "TEXCOORD_0" in at else np.zeros((len(pos), 2)),
                "uv1": accessor(g, buf, at["TEXCOORD_1"]) if "TEXCOORD_1" in at else None,
                "tan": accessor(g, buf, at["TANGENT"]) if "TANGENT" in at else None,
                "inc": accessor(g, buf, at["_INCIDENT"]) if "_INCIDENT" in at else None,
                # The node each vertex hangs on most (a skinned model's bones
                # are its nodes, by index), for machines' moving parts.
                "joint": dominant_joint(g, buf, at),
                # A Halo 2 model's rigid node per vertex (mjolnir cache stage:
                # `_NODE`), for a moving machine's parts (--doors).
                "node": accessor(g, buf, at["_NODE"])[:, 0].round().astype(int) if "_NODE" in at else None,
                # A Halo 2 decorator's own light per vertex (mjolnir cache
                # stage: its placement's tint times its light, doubled).
                "light": accessor(g, buf, at["_LIGHT"]) if "_LIGHT" in at else None,
                # A camera-facing sprite's way to its base point on its axis
                # and offset across it, glTF metres (its normal is the axis).
                "billboard": accessor(g, buf, at["_BILLBOARD"]) if "_BILLBOARD" in at else None,
                "idx": accessor(g, buf, p["indices"]).reshape(-1),
                "material": mat["name"], "extras": mat.get("extras", {}),
            })
    return out


# A shaded decorator's ramp of light: one row of the object page.
SHADE_STEPS = 16


def h3_page_value(e):
    """Linear light (n, 3) on a Halo 3 light page's curve, 0 to 1: the
    luminance shoulder and gamma of crates/blam-cache/src/h3/lighting.rs
    page_value (EXPOSURE 0.6)."""
    e = np.maximum(np.asarray(e, dtype=np.float64), 0.0)
    y = e @ np.array([0.2126, 0.7152, 0.0722])
    scale = np.where(y > 1e-6, (1.0 - np.exp(-y * 0.6)) / np.maximum(y, 1e-6), 0.6)
    return np.minimum(e * scale[:, None], 1.0) ** (1.0 / 2.2)


def shaded_decorator_light(shade, offsets):
    """A shaded Halo 3 decorator's light (mjolnir cache stage: `shade`):
    its linear light times contrast.x + contrast.y x sat(n . sun), n the way
    from the placement's origin to the vertex (`offsets`, glTF metres,
    turned and scaled into the world), as its pixel shader lights it.

    Returns each vertex's sat(n . sun), the light at sixteen even steps
    of it, on the page's curve as the flat light is, and the ramp's key. The steps become one
    row of the object page and a vertex points into the row at its step, so
    a triangle whose corners differ reads only the ramp between them."""
    cx, cy = shade["contrast"]
    sun = ce_to_gltf(shade["sun"]) / WU_TO_M
    length = np.linalg.norm(offsets, axis=1)
    facing = np.where(length > 1e-9, (offsets @ sun) / np.maximum(length, 1e-9), 0.0)
    # The light in 32nds of its gamma curve, near the page's own steps, so
    # placements share rows: Guardian's 6,508 ferns and vines need 844
    # ramps this way, 5,912 unquantized (a 512 x 32768 page).
    gamma = np.round(np.maximum(np.asarray(shade["linear"], dtype=np.float64), 0.0) ** (1.0 / 2.2) * 32.0)
    steps = cx + cy * np.linspace(0.0, 1.0, SHADE_STEPS)
    ramp = h3_page_value((gamma / 32.0)[None, :] ** 2.2 * steps[:, None])
    key = (round(cx, 3), round(cy, 3)) + tuple(gamma.astype(int))
    return np.clip(facing, 0.0, 1.0), ramp, key


def ce_to_gltf(v):
    """CE world units (x, y, z) to glTF metres (x, z, -y)."""
    v = np.asarray(v, dtype=np.float64)
    return np.stack([v[..., 0], v[..., 2], -v[..., 1]], axis=-1) * WU_TO_M


def quat_matrix(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def node_rest(g):
    """Each glTF node's rest pose in model space: (rotation, origin), glTF
    metres. Halo models export node index = glTF node index."""
    parent = {c: i for i, n in enumerate(g["nodes"]) for c in n.get("children", [])}
    rest = {}

    def world(i):
        if i not in rest:
            n = g["nodes"][i]
            r, t = quat_matrix(n.get("rotation", [0, 0, 0, 1])), np.array(n.get("translation", [0, 0, 0]), float)
            if i in parent:
                pr, pt = world(parent[i])
                r, t = pr @ r, pr @ t + pt
            rest[i] = (r, t)
        return rest[i]

    for i in range(len(g["nodes"])):
        world(i)
    return rest, parent


# Device flags on a machine's placement: initially open (position 1),
# initially off (no power), position reversed.
DEVICE_OPEN, DEVICE_OFF, DEVICE_REVERSED = 1, 2, 8


def device_motion(entry, g, node, rot, origin):
    """A machine's moving part as its material draws it (the CE device
    masters' World Position Offset): the node's origin in the world, and
    its offset and scale at the device position animation's first and last
    frames, all from its rest pose. A gear runs its position from 0 to 1
    over its position transition time and starts again; any other machine
    is drawn at the position it is placed at (the simulation moves it, and
    Unreal does not hear about it). None when the node turns, its parents
    move, or the frames between the first and last leave their line."""
    dev = entry.get("device") or {}
    frames = (dev.get("animation") or {}).get("frames") or []
    if len(frames) < 2 or node >= len(frames[0]):
        return None
    rest, parent = node_rest(g)
    # Its ancestors must hold still and it must not turn: the material moves
    # and scales the part, it does not rotate it.
    chain, i = [], node
    while i in parent:
        i = parent[i]
        chain.append(i)
    for f in frames:
        for k in chain:
            if f[k]["t"] != frames[0][k]["t"] or f[k]["q"] != frames[0][k]["q"] or f[k]["s"] != frames[0][k]["s"]:
                return None
        q = np.array(f[node]["q"], float)
        if abs(abs(q[3]) - 1.0) > 1e-4:
            return None
    nr = g["nodes"][node]
    rest_t = np.array(nr.get("translation", [0, 0, 0]), float)
    rest_s = (nr.get("scale") or [1, 1, 1])[0]
    parent_r = rest[parent[node]][0] if node in parent else np.eye(3)

    def at(f):
        t = ce_to_gltf(f[node]["t"]) - rest_t
        return rot @ (parent_r @ t), f[node]["s"] / rest_s

    (t0, s0), (t1, s1) = at(frames[0]), at(frames[-1])
    for k, f in enumerate(frames[1:-1], 1):
        t, sc = at(f)
        x = k / (len(frames) - 1)
        if np.linalg.norm(t - (t0 + (t1 - t0) * x)) > 0.01 or abs(sc - (s0 + (s1 - s0) * x)) > 1e-3:
            return None
    flags = (dev.get("placement") or {}).get("device_flags", 0)
    if flags & DEVICE_REVERSED:
        (t0, s0), (t1, s1) = (t1, s1), (t0, s0)
    running = dev.get("machine_type") == "gear" and not flags & DEVICE_OFF and dev.get("position_transition", 0) > 0
    return {"pivot": (rot @ rest[node][1] + origin).tolist(), "t0": t0.tolist(), "t1": t1.tolist(),
            "s0": s0, "s1": s1, "period": dev["position_transition"] if running else 0.0,
            "position": 0.0 if running else (1.0 if flags & DEVICE_OPEN else 0.0)}


def ce_rotation(yaw, pitch, roll):
    """CE's object rotation, as a matrix acting on glTF-space vectors: yaw
    about z, then pitch and roll about the world's y and x axes, i.e.
    (Rz(-yaw) Ry(pitch) Rx(-roll))^-1, the Halo Asset Blender Development
    Toolset's convention (generate_h1_scenario.get_rotation_euler). Rolled
    and pitched in the object's own frame instead (Rz Ry Rx), tilted scenery
    leaned the wrong way: Ice Fields' beacons stood on one edge, and over 19
    maps the toolset's order sits a placement's base flatter on the BSP in
    58 of the 73 placements where the two differ (2026-10-08)."""
    cy, sy, cp, sp, cr, sr = math.cos(yaw), math.sin(yaw), math.cos(pitch), math.sin(pitch), math.cos(roll), math.sin(roll)
    rz = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]])
    ry = np.array([[cp, 0, -sp], [0, 1, 0], [sp, 0, cp]])
    rx = np.array([[1, 0, 0], [0, cr, -sr], [0, sr, cr]])
    r_ce = rx @ ry @ rz
    # glTF (x, y, z) = CE (x, z, -y)
    swap = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]])
    return swap @ r_ce @ swap.T


def turned_sky(prims, rot):
    """The sky model's primitives turned about its own origin by the sky
    entry's `rot`: a Halo 2 sky tag's rotation (Headlong's 190 degrees,
    District's 90), its cloud banks and sun shafts with it. The entry's
    lights hold directions already turned (mjolnir cache stage). No other
    game's sky has one: `rot` is zero or missing, and the primitives are
    given back as they are."""
    if not any(rot or []):
        return prims
    r = ce_rotation(*rot)
    return [{**p, "pos": p["pos"] @ r.T, "nrm": p["nrm"] @ r.T} for p in prims]


def tangents_for(nrm):
    """Any unit tangent perpendicular to each normal, handedness +1."""
    ref = np.where(np.abs(nrm[:, 1:2]) < 0.9, np.array([[0, 1, 0]]), np.array([[1, 0, 0]]))
    t = np.cross(ref, nrm)
    t /= np.maximum(np.linalg.norm(t, axis=1, keepdims=True), 1e-9)
    return np.hstack([t, np.ones((len(t), 1))])


class Ground:
    """Lightmap lookups on the BSP: what lies straight below a point."""

    def __init__(self, bsp_prims):
        tris, uvs, incs, pages, shaders = [], [], [], [], []
        for p in bsp_prims:
            halo = p["extras"].get("halo", {})
            lm_tex = halo.get("lightmap_texture")
            if p["uv1"] is None or halo.get("lightmap_index") is None or not lm_tex:
                continue
            ix = p["idx"].reshape(-1, 3)
            tris.append(p["pos"][ix])
            uvs.append(p["uv1"][ix])
            incs.append(p["inc"][ix] if p["inc"] is not None else np.zeros((len(ix), 3, 3)))
            pages += [("name", lm_tex)] * len(ix)
            shaders += [halo.get("material")] * len(ix)
        if not tris:
            self.tris = np.zeros((0, 3, 3), dtype=np.float64)
            self.uvs = np.zeros((0, 3, 2), dtype=np.float64)
            self.incs = np.zeros((0, 3, 3), dtype=np.float64)
        else:
            self.tris = np.concatenate(tris)
            self.uvs = np.concatenate(uvs)
            self.incs = np.concatenate(incs)
        self.pages = pages
        self.shaders = shaders

    def below(self, point):
        """(page, lightmap uv) of the highest BSP surface under `point`
        (glTF metres, y up), or None."""
        hit = self.sample(point)
        return (hit["page"], hit["uv"]) if hit else None

    def sample(self, point):
        """The highest BSP surface under `point` (glTF metres, y up): its
        lightmap page and uv, incident vector, unit normal and shader, or
        None."""
        if not len(self.tris):
            return None
        a, b, c = self.tris[:, 0], self.tris[:, 1], self.tris[:, 2]
        # Barycentric coordinates in the horizontal (x, z) plane.
        v0, v1 = b - a, c - a
        v2 = np.array([point[0], 0, point[2]]) - a * np.array([1, 0, 1])
        d00 = v0[:, 0] ** 2 + v0[:, 2] ** 2
        d01 = v0[:, 0] * v1[:, 0] + v0[:, 2] * v1[:, 2]
        d11 = v1[:, 0] ** 2 + v1[:, 2] ** 2
        d20 = v2[:, 0] * v0[:, 0] + v2[:, 2] * v0[:, 2]
        d21 = v2[:, 0] * v1[:, 0] + v2[:, 2] * v1[:, 2]
        den = d00 * d11 - d01 * d01
        ok = np.abs(den) > 1e-12
        with np.errstate(divide="ignore", invalid="ignore"):
            v = (d11 * d20 - d01 * d21) / den
            w = (d00 * d21 - d01 * d20) / den
            u = 1 - v - w
        inside = ok & (u >= -1e-4) & (v >= -1e-4) & (w >= -1e-4)
        if not inside.any():
            return None
        with np.errstate(invalid="ignore"):
            h = u * a[:, 1] + v * b[:, 1] + w * c[:, 1]
        # The highest surface at or a little above the origin (objects sit
        # on the ground; a roof far above does not light them).
        cand = inside & (h <= point[1] + 0.5)
        if not cand.any():
            cand = inside
        i = np.where(cand)[0][np.argmax(h[cand])]
        bary = np.array([u[i], v[i], w[i]])
        normal = np.cross(b[i] - a[i], c[i] - a[i])
        normal /= max(np.linalg.norm(normal), 1e-12)
        if normal[1] < 0:
            normal = -normal
        return {"page": self.pages[i], "uv": bary @ self.uvs[i], "inc": bary @ self.incs[i],
                "normal": normal, "shader": self.shaders[i]}


# CE's lighting for an object with no ground under it (default_object_lighting):
# ambient, then (colour, direction towards the light) pairs, in glTF axes.
DEFAULT_OBJECT_LIGHTING = (np.full(3, 0.2), [
    (np.ones(3), np.array([0.57735, 0.57735, -0.57735])),
    (np.array([0.4, 0.4, 0.5]), np.array([0.0, -1.0, 0.0])),
], np.ones(3))


def object_lighting(ground, centre, radius, texel, base_colour):
    """CE's distant lighting for an object (lights_prepare_for_object_static):
    the ground straight under its bounding sphere's centre and under four
    points 0.7071 of its radius out diagonally, averaged; from that, an
    ambient of 0.4 L + 0.03, a light of the lightmap colour L from the
    incident direction, and a bounce of the ground's base colour times L's
    brightness, travelling up off the ground (so it lights what faces down).
    Returns (ambient, [(colour, direction towards the light), ...], reflection
    tint), or None when nothing lies below. The tint is what CE scales an
    object's reflection by: clamp(3 D + 0.5) * clamp(2 L + 0.25) in colour,
    times clamp(1.5 brightness + 0.25).

    CE baked its lightmaps with the objects in place, so the ground straight
    under a large one is its own shadow, as it is in CE."""
    k = 0.70710678 * radius
    points = [centre] + [centre + np.array([sx * k, 0.0, sz * k]) for sx in (-1, 1) for sz in (-1, 1)]
    hits = [h for h in (ground.sample(p) for p in points) if h]
    if not hits:
        return None
    light = np.mean([texel(h["page"], h["uv"]) for h in hits], axis=0)
    floor = np.mean([base_colour(h["shader"]) for h in hits], axis=0)
    inc = np.sum([h["inc"] for h in hits], axis=0)
    towards = inc / np.linalg.norm(inc) if np.linalg.norm(inc) > 1e-6 else np.array([0.0, 1.0, 0.0])
    up = np.sum([h["normal"] for h in hits], axis=0)
    up /= max(np.linalg.norm(up), 1e-12)
    brightness = float(light @ np.array([0.299, 0.587, 0.114]))
    tint = np.clip(3.0 * floor + 0.5, 0.0, 1.0) * np.clip(2.0 * light + 0.25, 0.0, 1.0)
    tint *= min(1.0, 1.5 * brightness + 0.25)
    return 0.4 * light + 0.03, [(light, towards), (floor * brightness, -up)], tint


# The atlas's probes beside a Halo 3 staging's atlas page (blam-cache h3
# stage, ATLAS_PROBES), and that page's name.
H3_ATLAS_PROBES = "h3_lightmap_0.probes"
H3_ATLAS_PAGE = "h3_lightmap_0.png"
H3_FLAT_PAGE = "h3_flat_light.png"  # one texel: the atlas's mean light
# Halo 3's floor bounce: the floor's diffuse colour times the probe's
# light along the floor's normal, times this, as a light shining up.
H3_BOUNCE = 1.5


def h3_probes(staging, bsp_idx=0):
    """A Halo 3 staging's atlas probes for `bsp_idx` as (height, width, 5, 3) floats
    (four linear spherical harmonic coefficients, then the dominant light's
    colour; NaN where the atlas is unused), or None off Halo 3."""
    name = H3_ATLAS_PROBES if bsp_idx == 0 else f"h3_lightmap_{bsp_idx}.probes"
    path = os.path.join(staging, name)
    if not os.path.exists(path):
        return None
    with open(path, "rb") as _fh:
        wid, hgt = struct.unpack("<II", _fh.read(8))
    return np.memmap(path, dtype="<f4", mode="r", offset=8, shape=(hgt, wid, 5, 3))


def h3_probes_map(staging, bsp_indices):
    """Per-BSP lightmap-page -> probe grid mapping for all active BSPs, or None."""
    out = {}
    for bsp_idx in bsp_indices:
        grid = h3_probes(staging, bsp_idx)
        if grid is not None:
            out[f"h3_lightmap_{bsp_idx}.png"] = grid
    return out or None


def h3_page_peak(e):
    """Linear light (3) as an object page texel the environment master
    brings back exactly (its `H3ObjectLight`): the page's gamma on
    e (1 - exp(-0.6 m)) / m, m the brightest channel, the shoulder of
    blam-cache's lit_scale, so no channel passes 1."""
    e = np.maximum(np.asarray(e, dtype=np.float64), 0.0)
    m = float(e.max())
    scale = (1.0 - math.exp(-m * 0.6)) / m if m > 1e-6 else 0.6
    return np.minimum(e * scale, 1.0) ** (1.0 / 2.2)


def h3_page_light(px, exact):
    """A Halo 3 light page's texel (3, 0 to 1) back as linear irradiance:
    the vertex page (`exact`: blam-cache lit_page_value, under white by
    0.866, shouldered on the brightest channel) or the flat one
    (page_value, shouldered on luminance)."""
    v = np.clip(np.asarray(px, dtype=np.float64) / (0.8660254 if exact else 1.0), 0.0, 1.0) ** 2.2
    m = min(float(v.max() if exact else v @ LUMA), 0.95)
    return v * (-math.log(1.0 - m) / m if m > 1e-4 else 1.0) / 0.6


def h3_object_lighting(ground, probes, centre, radius, base_colour, page_name, texel):
    """Halo 3's light for a placed object with no baked probe of its own:
    the probe of the level's surface under it (the engine casts down from
    the top of its bounding sphere) lights every face of the object by the
    face's own normal, where Halo 1 took one colour and one direction; and
    the floor throws some back, a light shining along the floor's normal
    of the floor's diffuse colour times the probe's light there times 1.5.

    Returns (a function from unit normals (n, 3; glTF axes) to linear
    irradiance (n, 3), how it was lit). Where the surface below is not on
    the atlas the object takes that surface's own light from its page,
    the same on every face ("page"); with nothing below, the atlas's mean
    ("mean": the engine goes to its air probes and then the sky's, which
    are not staged)."""
    def flat(e, how):
        return (lambda nrm: np.tile(e, (len(nrm), 1))), how

    hit = ground.sample(centre + np.array([0.0, radius, 0.0]))
    if not hit:
        return flat(h3_page_light(texel_of(texel, H3_FLAT_PAGE), False), "mean")
    name = hit["page"][1] if isinstance(hit["page"], tuple) else page_name(hit["page"])
    u, v = float(hit["uv"][0]), float(hit["uv"][1])
    sh = None
    probe_grid = probes.get(name) if isinstance(probes, dict) else (probes if name == H3_ATLAS_PAGE else None)
    if probe_grid is not None and np.isfinite(u) and np.isfinite(v):
        hgt, wid = probe_grid.shape[:2]
        sh = np.array(probe_grid[min(hgt - 1, max(0, int(v * hgt))), min(wid - 1, max(0, int(u * wid)))], dtype=np.float64)
    if sh is None or not np.isfinite(sh).all():
        return flat(h3_page_light(texel(hit["page"], hit["uv"]), name != H3_FLAT_PAGE), "page")
    # The probe's axes are Halo's: glTF (x, y, z) is Halo (x, -z, y).
    halo = np.array([[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]])
    lin = np.stack([-sh[3], -sh[1], sh[2]])  # per axis (x, y, z), RGB
    d = lin @ LUMA
    d = d / np.linalg.norm(d) if np.linalg.norm(d) > 1e-6 else np.array([0.0, 0.0, 1.0])
    has_light = bool(np.any(sh[4] != 0.0))
    y0, y1 = 0.282095, 0.488603

    def irradiance(n):
        """crates/blam-cache h3 lighting `irradiance`, for many normals."""
        n = n @ halo.T
        c = n @ d
        quad = (5.0 / 16.0 * (3.0 * c * c - 1.0) / 2.0)[:, None] * sh[4][None, :] if has_light else 0.0
        return np.maximum(math.pi * y0 * sh[0][None, :] + 2.0 * math.pi / 3.0 * y1 * (n @ lin) + quad, 0.0)

    # The probe's light along the floor's normal: the harmonics as they
    # stand (not gathered over the hemisphere), the quadratic band rebuilt
    # from the dominant light as the irradiance's is.
    up = hit["normal"] @ halo.T
    c = float(up @ d)
    along = y0 * sh[0] + y1 * (up @ lin) + (5.0 / (4.0 * math.pi) * (3.0 * c * c - 1.0) / 2.0 * sh[4] if has_light else 0.0)
    floor = np.array([srgb_to_linear(float(x)) for x in base_colour(hit["shader"])])
    bounce = H3_BOUNCE * floor * np.maximum(along, 0.0)

    def light(nrm):
        # The bounce is a light below the floor, gathered through the same
        # three bands: 1/4 + c/2 + 5/16 (3c^2 - 1)/2 of it, over that sum
        # at c = 1 (1.0625), so a face square to it takes the light whole.
        c = -(nrm @ hit["normal"])
        lobe = np.maximum(0.25 + 0.5 * c + 5.0 / 32.0 * (3.0 * c * c - 1.0), 0.0) / 1.0625
        return irradiance(nrm) + math.pi * lobe[:, None] * bounce[None, :]

    return light, "probe"


def h3_simple_lights(placement):
    """The simple lights Halo 3's placed objects carry (blam-cache h3
    dynamic_light: a `light` tag on an attachment, flag bit 0 clear, a
    sphere), in
    the world: position (glTF metres), colour times intensity, radius and
    the simple light intensity (world units)."""
    out = []
    for e in placement["entries"]:
        for l in e.get("lights") or []:
            h3 = l.get("h3")
            if not h3 or int(h3.get("flags", 0)) & 1 or int(h3.get("type", 0)) != 0:
                continue
            r = ce_rotation(*e.get("rot", [0, 0, 0]))
            out.append({
                "pos": ce_to_gltf(l.get("offset") or [0, 0, 0]) @ r.T + ce_to_gltf(e["pos"]),
                "colour": np.asarray(l.get("color_rgb") or [0, 0, 0], dtype=np.float64) * float(l.get("intensity") or 0.0),
                "radius": float(l.get("radius") or 0.0),
                "simple": float(h3.get("simple") or 0.0),
            })
    return out


def h3_simple_light(lights, pos, nrm):
    """What each vertex takes from the simple lights, on the scale of the
    lightmap's irradiance (the engine adds a light to that over pi before
    the albedo): colour x (R^2 - d^2) / (R^2 (s + d^2)) x max(N.L, 0.05),
    nothing at the radius R or beyond; no shadow. As blam-cache's
    dynamic_light `Simple::irradiance`, which lights the level's pages."""
    e = np.zeros((len(pos), 3))
    for l in lights:
        to = (l["pos"][None, :] - pos) / WU_TO_M
        d2 = np.sum(to * to, axis=1)
        r2 = l["radius"] ** 2
        if r2 <= 0.0:
            continue
        facing = np.maximum(np.sum(to * nrm, axis=1) / np.sqrt(np.maximum(d2, 1e-12)), 0.05)
        reach = np.minimum((r2 - d2) / (r2 * (l["simple"] + d2)), 1.0 / max(l["simple"], 1e-6))
        e += math.pi * (np.where(d2 < r2, reach, 0.0) * facing)[:, None] * l["colour"][None, :]
    return e


def texel_of(texel, name):
    """The first texel of a page by its file name (`texel` reads pages by
    index; the flat page is one colour)."""
    return texel(("name", name), (0.0, 0.0))


def srgb_to_linear(s):
    return s / 12.92 if s <= 0.04045 else ((s + 0.055) / 1.055) ** 2.4


def light_vertices(nrm, lighting):
    """Each vertex's CE lighting colour: the ambient plus every light by its
    cosine on the vertex normal."""
    ambient, lights, _ = lighting
    out = np.tile(ambient, (len(nrm), 1))
    for colour, towards in lights:
        out += np.clip(nrm @ towards, 0.0, None)[:, None] * colour[None, :]
    return out


def change_colors(entry):
    """A placement's four change colours (A-D), from its tag's permutations
    (halo2ue's `change_colors`): per slot, the first permutation whose weight
    reaches a value drawn from the placement's position (the weights are
    running cut-offs, as in CE), at a blend between its bounds drawn the same
    way. Our own hash of the position, not CE's, so the mix matches CE's and
    a given crate's colour may not. Unclaimed and missing slots are white."""
    out = [np.ones(3) for _ in range(4)]
    x, y, z = (float(v) for v in entry.get("pos", (0.0, 0.0, 0.0)))
    for k, slot in enumerate((entry.get("change_colors") or [])[:4]):
        def draw(salt):
            v = math.sin(x * 12.9898 + y * 78.233 + z * 37.719 + 17.17 * k + salt) * 43758.5453
            return v - math.floor(v)
        pick, blend = draw(0.0), draw(5.31)
        for perm in slot.get("permutations") or []:
            if perm["weight"] >= pick:
                lo, hi = np.array(perm["lower"], dtype=float), np.array(perm["upper"], dtype=float)
                out[k] = np.clip(lo + (hi - lo) * blend, 0.0, 1.0)
                break
    return out


def active_bsp_indices(staging, override=None):
    """Return active BSP indices to merge from `--bsps` or `zone_sets.json` initial zone set."""
    bsp_dir = os.path.join(staging, "bsp")
    if override:
        indices = []
        for tok in str(override).split(","):
            tok = tok.strip()
            if not tok:
                continue
            idx = int(tok)
            if idx not in indices and os.path.exists(os.path.join(bsp_dir, f"bsp_{idx}.gltf")):
                indices.append(idx)
        return indices or ([0] if os.path.exists(os.path.join(bsp_dir, "bsp_0.gltf")) else [])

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
        active = [i for i in dict.fromkeys(raw) if os.path.exists(os.path.join(bsp_dir, f"bsp_{i}.gltf"))]
        if active:
            return active
    return [0]


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("staging")
    ap.add_argument("out")
    ap.add_argument("--bsps",
                    help="comma-separated BSP indices to merge (default: active initial zone set from zone_sets.json)")
    ap.add_argument("--translucent", help="write the transparent shaders' sections (schi, scex, swat: the sky, "
                                          "lights, teleporter fields) here instead, as a mesh of their own")
    ap.add_argument("--occluders", help="write the placed objects' collision models here, placed, as a mesh "
                                        "of their own: what tool.exe's radiosity traces for their shadows "
                                        "(blam-radiosity), trunks rather than alpha-tested boughs")
    ap.add_argument("--lights", help="write the placed objects' lights (the light tags their attachments carry, "
                                     "placed at their markers) here as JSON for blam-radiosity: CE's light fixtures")
    ap.add_argument("--sky", help="write the sky's sections here instead, as a mesh of their own (with "
                                  "--translucent: the sky is kilometres across, and sharing one normalised mesh "
                                  "with the map's transparent pieces cost those centimetres of precision)")
    ap.add_argument("--machines", help="write each placement that carries a turn (`h2_motion`: a Halo 2 gear "
                    "turning about its vertical axis, Ascension's antennas) as a mesh of its own, "
                    "<MACHINES>_<k>.gltf, with <MACHINES>_<k>.motion.json beside it for the level loader to "
                    "turn it by; without it they join the scene, still")
    ap.add_argument("--prop-plan", help="placement indices of simulation props to omit from the merged meshes")
    ap.add_argument("--doors", action="store_true",
                    help="with --machines, write each Halo 2 machine that moves in parts (`h2_door`: a door, a "
                         "platform, a gear of several parts) as a mesh a node, <MACHINES>_d<k>n<node>.gltf, with "
                         "<MACHINES>_d<k>n<node>.door.json naming its staging entry and node: the level loader "
                         "attaches each to the node's machine (h2_door_machines.py); without it they join the "
                         "scene at rest")
    ap.add_argument("--sky-radius", type=float, default=3000.0,
                    help="metres from the map centre to the sky's nearest layer (default 3000)")
    a = ap.parse_args()

    bsp_indices = active_bsp_indices(a.staging, a.bsps)
    bsp = []
    for bsp_idx in bsp_indices:
        bsp_g, bsp_buf = load_gltf(os.path.join(a.staging, "bsp", f"bsp_{bsp_idx}.gltf"))
        prims = primitives(bsp_g, bsp_buf)
        if len(bsp_indices) > 1 or bsp_idx > 0:
            suffix = f"__bsp{bsp_idx}" if bsp_idx > 0 else ""
            for p in prims:
                halo = dict(p.get("extras", {}).get("halo") or {})
                halo.setdefault("bsp_index", bsp_idx)
                has_lm = bool(halo.get("lightmap_texture") or halo.get("dominant_texture")
                              or halo.get("lightmap_index") is not None)
                if suffix and has_lm and not p["material"].endswith(suffix):
                    p["material"] = f"{p['material']}{suffix}"
                p["extras"] = {**p.get("extras", {}), "halo": halo}
        bsp.extend(prims)
    if len(bsp_indices) > 1:
        print(f"  merged {len(bsp_indices)} active BSPs {bsp_indices} ({len(bsp)} section(s))")
    ground = Ground(bsp)
    lightmap_pages = {}
    for p in bsp:
        h = p["extras"].get("halo", {})
        if h.get("lightmap_texture") and h.get("lightmap_index") is not None:
            bidx = h.get("bsp_index", 0)
            lightmap_pages[(bidx, h["lightmap_index"])] = h["lightmap_texture"]
            if bidx == 0:
                lightmap_pages.setdefault(h["lightmap_index"], h["lightmap_texture"])

    from PIL import Image

    page_pixels = {}

    def texel(page, uv):
        """A lightmap texel's colour, 0..1 (grey when the page is missing)."""
        if page not in page_pixels:
            name = page[1] if isinstance(page, tuple) else lightmap_pages.get(page)
            path = os.path.join(a.staging, "textures", name or "")
            try:
                page_pixels[page] = np.asarray(Image.open(path).convert("RGB"), dtype=np.float64) / 255.0
            except OSError:
                page_pixels[page] = None
        px = page_pixels[page]
        if px is None:
            return np.full(3, 0.5)
        hgt, wid = px.shape[:2]
        if not (np.isfinite(uv[0]) and np.isfinite(uv[1])):
            # A chart tool.exe left without UVs (seen on a re-solved map).
            return np.full(3, 0.5)
        x = min(wid - 1, max(0, int(uv[0] % 1.0 * wid)))
        y = min(hgt - 1, max(0, int(uv[1] % 1.0 * hgt)))
        return px[y, x]

    with open(os.path.join(a.staging, "materials.json"), encoding="utf-8") as _fh:
        shaders = json.load(_fh)
    base_colours = {}
    probes = h3_probes_map(a.staging, bsp_indices)
    h3_lit = {"probe": 0, "page": 0, "mean": 0}

    def base_colour(shader):
        """The mean colour of a shader's base map (CE reads the floor's base
        map under the object for its bounce light), grey without one."""
        if shader not in base_colours:
            info = shaders.get(shader) or {}
            png = info.get("base_map") or (info.get("shader") or {}).get("base_map")
            # A Halo 3 terrain's base map is its blend map: its colour is
            # the mean of its materials (blam-cache h3 shader.rs `terrain`).
            mean = ((info.get("shader") or {}).get("h3_terrain") or {}).get("mean_colour")
            if mean:
                base_colours[shader] = np.asarray(mean, dtype=np.float64)
                return base_colours[shader]
            try:
                px = np.asarray(Image.open(os.path.join(a.staging, "textures", png)).convert("RGB"), dtype=np.float64)
                base_colours[shader] = px.reshape(-1, 3).mean(axis=0) / 255.0
            except (OSError, TypeError):
                base_colours[shader] = np.full(3, 0.5)
        return base_colours[shader]

    # One 4x4 block of the object lighting page per placement, sampled at its
    # centre so the bilinear filter only ever mixes the block's own texels.
    # The page is eight columns of such blocks, the same block in each: the
    # placement's light, its reflection tint, then its change colours A-D
    # (the environment master reads them at fixed offsets of 1/8).
    BLOCK, PER_ROW, COLUMNS = 4, 16, 8
    object_texels, object_prims = [], []
    # Halo 2 decorators carry their own light (decorator_light): one block
    # per distinct colour, in 32nds, shared by every placement that has it.
    decorator_blocks = {}
    # The decorators' primitives by material: the first, which stands in
    # `out` for them all, and every one (merged into it below).
    decorator_groups = {}

    def decorator_light(colours):
        """Each vertex's block for a decorator's own light colours."""
        keys = np.round(np.clip(colours, 0.0, 1.0) * 32.0).astype(np.int64)
        out = np.empty(len(keys), dtype=np.int64)
        for k, key in enumerate(map(tuple, keys)):
            if key not in decorator_blocks:
                decorator_blocks[key] = len(object_texels)
                object_texels.append([np.array(key) / 32.0, np.ones(3)] + [np.ones(3)] * 4)
            out[k] = decorator_blocks[key]
        return out

    # Shaded Halo 3 decorators: one row of SHADE_STEPS blocks per distinct
    # ramp, shared by every placement that has it.
    assert SHADE_STEPS == PER_ROW
    shade_rows = {}

    def shade_blocks(facing, ramp, key):
        """Each vertex's block in its ramp's row, by its step."""
        if key not in shade_rows:
            while len(object_texels) % PER_ROW:
                object_texels.append([np.ones(3)] * 6)
            shade_rows[key] = len(object_texels)
            for colour in ramp:
                object_texels.append([colour, np.ones(3)] + [np.ones(3)] * 4)
        return shade_rows[key] + np.round(facing * (SHADE_STEPS - 1)).astype(np.int64)

    with open(os.path.join(a.staging, "placement.json"), encoding="utf-8") as _fh:
        placement = json.load(_fh)
    # Beacons that would rock on one edge of their base sit on the ground
    # (ce_seat.py); the collision merge and the flares seat them the same way.
    from ce_seat import seat
    seat(placement, a.staging)
    moving, collapsed = set(), set()
    if a.prop_plan:
        with open(a.prop_plan, encoding="utf-8") as fh:
            moving = moving_indices(json.load(fh), placement["entries"])
    if a.occluders:
        write_occluders(a.staging, placement, a.occluders, skip=moving)
    if a.lights:
        write_lights(placement, a.lights)
    simple_lights = h3_simple_lights(placement)
    if simple_lights:
        print(f"  {len(simple_lights)} simple light(s) on placed objects")
    out = list(bsp)
    decals = decal_prims(placement.get("decals") or [], bsp, shaders)
    if decals:
        print(f"  {len(decals)} decal mesh(es) from {sum(1 for d in placement['decals'] if d.get('up'))} "
              "projected decal(s)")
    out = decals + out
    placed, unlit = 0, 0
    cache, models = {}, {}
    skies_seen = 0
    sky_origin = np.zeros(3)
    sky_in_world = False
    sky_follow = 1.0
    devices = 0
    # A turning machine's opaque primitives, per placement, and its turn.
    machines = []
    doors = []  # --doors: moving Halo 2 machines, their prims by placement
    for index, e in enumerate(placement["entries"]):
        # Machines too (Infinity's beam emitters, whose model is the beam):
        # a part their device animation moves draws with a material of its
        # own that moves it (device_motion); the rest in their rest pose.
        if e.get("kind") not in ("scenery", "crate", "control", "light_fixture", "machine", "sky") or not e.get("model"):
            continue
        if e["kind"] == "sky":
            # A scenario can list several skies (Gephyrophobia: its night
            # sky, then dusk three times); its BSP draws the first.
            skies_seen += 1
            if skies_seen > 1:
                continue
        path = os.path.join(a.staging, e["model"])
        if not os.path.exists(path):
            print(f"  missing {e['model']}", file=sys.stderr)
            continue
        if path not in cache:
            g, buf = load_gltf(path)
            cache[path] = primitives(g, buf)
            models[path] = g
        if e["kind"] in ("scenery", "crate", "control", "light_fixture", "machine"):
            r = ce_rotation(*e.get("rot", [0, 0, 0]))
            rn = r
            if e.get("basis"):
                # A Halo 2 decorator (mjolnir cache stage): its rotation as
                # forward, left and up in Halo axes, and its scale.
                swap = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], dtype=np.float64)
                rn = swap @ np.array(e["basis"], dtype=np.float64).T @ swap.T
                r = rn * float(e.get("scale", 1.0))
            else:
                sc = float(e.get("scale") or 1.0)
                if sc > 0.01 and abs(sc - 1.0) > 1e-5:
                    r = rn * sc
            t = ce_to_gltf(e["pos"])
            own = e.get("light") is not None or any(p.get("light") is not None for p in cache[path])
            if own:
                # A Halo 2 decorator lit as Halo 2 lights it: by its own
                # light, flat (its incident direction along its normal, so
                # the master's sat(N.L) is 1), not the ground under it.
                for p in cache[path]:
                    n = len(p["pos"])
                    light = p["light"] if p.get("light") is not None else np.tile(np.array(e["light"], dtype=np.float64), (n, 1))
                    if e.get("shade"):
                        block = shade_blocks(*shaded_decorator_light(e["shade"], p["pos"] @ r.T))
                    else:
                        block = decorator_light(light)
                    nrm = p["nrm"] @ rn.T
                    halo = {**p["extras"].get("halo", {}), "lightmap_index": "objects",
                            "lightmap_texture": OBJECT_LIGHTING_PAGE}
                    q = {"pos": p["pos"] @ r.T + t, "nrm": nrm, "uv0": p["uv0"], "idx": p["idx"],
                         "tan": tangents_for(nrm), "inc": nrm.copy(), "material": f"{p['material']}__lmobj",
                         "extras": {"halo": halo}, "block": block}
                    if p.get("billboard") is not None:
                        # For the billboard master (build_h2_materials.py):
                        # the way to the base point in Unreal centimetres
                        # (glTF (x, y, z) metres are Unreal (x, z, y) x 100)
                        # as TEXCOORD_2 (x, y) and TEXCOORD_3 (z, offset).
                        scale = float(e.get("scale", 1.0)) * 100.0
                        way = p["billboard"][:, :3] @ rn.T * scale
                        q["uv2"] = way[:, [0, 2]]
                        q["uv3"] = np.stack([way[:, 1], p["billboard"][:, 3] * scale], axis=1)
                    # One primitive per material for all of them: each glTF
                    # primitive becomes a section of the mesh, drawn in every
                    # pass; Coagulation's 2,639 pieces drew 14,808 draws a
                    # frame as sections, 1,623 merged (0.5 ms of frame).
                    group = decorator_groups.get(q["material"])
                    if group is None:
                        decorator_groups[q["material"]] = group = (q, [])
                        out.append(q)
                        object_prims.append(q)
                    group[1].append(q)
                placed += 1
                continue
            # The bounding sphere, which CE samples the ground under.
            ext = np.concatenate([p["pos"] @ r.T for p in cache[path]])
            centre = (ext.min(axis=0) + ext.max(axis=0)) / 2 if len(ext) else np.zeros(3)
            radius = float(np.max(np.linalg.norm(ext - centre, axis=1))) if len(ext) else 0.5
            h3_light = None
            if probes is not None:
                h3_light, how = h3_object_lighting(ground, probes, t + centre, radius, base_colour, lightmap_pages.get, texel)
                h3_lit[how] += 1
            lighting = object_lighting(ground, t + centre, radius, texel, base_colour)
            if lighting is None:
                unlit += 1
                lighting = DEFAULT_OBJECT_LIGHTING
            prims = []
            for p in cache[path]:
                pos = p["pos"] @ r.T + t
                nrm = p["nrm"] @ rn.T
                # `incident_share`: the incident direction below holds the
                # vertex's share of the light, not where it comes from, so a
                # bump map has nothing to turn against (ce_material_spec.py).
                halo = {**p["extras"].get("halo", {}), "lightmap_index": "objects",
                        "lightmap_texture": OBJECT_LIGHTING_PAGE, "incident_share": True}
                if h3_light:
                    halo["h3_object_light"] = True
                material = f"{p['material']}__lmobj"
                # Keep one slot per image, shared by all static placements
                # drawing it. A moving prop keeps its model's original slots
                # and gets its own images at the spawn (prop_lit.py).
                stencil = (e.get("h2_stencils") or {}).get(halo.get("material"))
                if stencil and stencil["image"] and index not in moving:
                    halo["h2_stencil"] = stencil["image"]
                    material = f"{p['material']}__stencil{stencil['image']}__lmobj"
                nodes = np.unique(p["joint"]) if e["kind"] == "machine" and p["joint"] is not None else []
                motion = device_motion(e, models[path], int(nodes[0]), r, t) if len(nodes) == 1 else None
                if motion:
                    # One material per placement: each has its own pivot.
                    devices += 1
                    material = f"{material}__device{devices}"
                    halo["device"] = motion
                node_arr = p["node"] if p.get("node") is not None else (
                    p["joint"].astype(int) if p.get("joint") is not None else None
                )
                prims.append({"pos": pos, "nrm": nrm, "uv0": p["uv0"], "idx": p["idx"],
                              "tan": tangents_for(nrm), "material": material, "extras": {"halo": halo},
                              "node": node_arr})
            # The texel holds the object's brightest lighting; each vertex's
            # incident direction is tilted off its normal until their dot is
            # the vertex's share of that, and at full weight the master's
            # bumped-lightmap term, sat(N.L), gives it back.
            lit = [light_vertices(q["nrm"], lighting) for q in prims]
            peak = np.clip(np.max(np.concatenate(lit), axis=0) if prims else np.ones(3), 1e-3, 1.0)
            share_peak = peak
            if h3_light and prims:
                # Halo 3: each vertex's light from the probe, in linear
                # light. The texel holds the brightest (`h3_page_peak`) and
                # a vertex's share is its luminance over the light the
                # master brings back from that texel (8 bits, and no more
                # than its shoulder's ceiling: against the true peak, every
                # face of an object in Sandbox's sun drew at the ceiling
                # over the peak, about half), on the page's gamma, since
                # the master multiplies the two there.
                lit = [h3_light(q["nrm"]) + h3_simple_light(simple_lights, q["pos"], q["nrm"]) for q in prims]
                # Each vertex's own light, as it is, beside the texel and
                # the share (the mesh's third and fourth coordinates: red
                # and green, then blue and a 2 that marks them): a simple
                # light reddens the faces turned to it and the floor's
                # bounce the ones turned down, which one colour an object
                # cannot say. The masters draw these where the mesh has
                # them, the texel and share where it does not (a turning
                # machine's, built without them).
                for q, c in zip(prims, lit):
                    q["uv2"] = c[:, :2].copy()
                    q["uv3"] = np.stack([c[:, 2], np.full(len(c), 2.0)], axis=1)
                top = np.maximum(np.max(np.concatenate(lit), axis=0), 1e-6)
                peak = np.clip(h3_page_peak(top), 1e-3, 1.0)
                shown = h3_page_light(np.round(peak * 255.0) / 255.0 * 0.8660254, True)
                lit = [np.minimum(np.maximum(c @ LUMA, 0.0) / max(float(shown @ LUMA), 1e-6), 1.0)[:, None] ** (1.0 / 2.2)
                       * np.ones(3) for c in lit]
                share_peak = np.ones(3)
            turn = e.get("h2_motion") if a.machines else None
            if turn:
                machines.append({"prims": [], "clear": [], "pivot": t, "turn": turn, "rot": r, "entry": index})
            door = e.get("h2_door") if a.machines and a.doors else None
            if door:
                doors.append({"entry": index, "nodes": [nd["name"] for nd in door["nodes"]], "prims": []})
            for q, colour in zip(prims, lit):
                share = np.clip((colour @ LUMA) / float(share_peak @ LUMA), 0.0, 1.0)[:, None]
                q["inc"] = share * q["nrm"] + np.sqrt(1.0 - share * share) * q["tan"][:, :3]
                q["block"] = len(object_texels)
                opaque = q["extras"]["halo"].get("shader_class") not in TRANSPARENT
                # A turning machine's transparent parts turn too, as a mesh
                # of their own (a rewritten mesh enters the translucency
                # pass by its slot 0): Zanzibar's flywheel lightning, which
                # stood still beside the wheels in the translucent mesh.
                if turn:
                    machines[-1]["prims" if opaque else "clear"].append(q)
                elif door:
                    doors[-1]["prims"].append((q, opaque))
                else:
                    if index in moving:
                        # Keep the moving prop's material slots. Its neighbours
                        # may share a shader or even overlap its bounding box.
                        q["idx"] = np.zeros_like(q["idx"])
                        collapsed.add(index)
                    out.append(q)
            object_texels.append([peak, lighting[2]] + change_colors(e))
            object_prims += prims
            placed += 1
        else:
            prims = turned_sky(cache[path], e.get("rot"))
            allpos = np.concatenate([p["pos"] for p in prims])
            # A CE sky is modelled around the viewer at its origin, hundreds
            # of kilometres out; it is scaled about that origin, so every
            # layer keeps its distance relative to the others.
            centre = np.zeros(3)
            nearest = np.min(np.linalg.norm(allpos, axis=1))
            scale = a.sky_radius / max(nearest, 1e-3)
            bsp_pos = np.concatenate([p["pos"] for p in bsp])
            map_centre = (bsp_pos.max(0) + bsp_pos.min(0)) / 2
            # Keep fixed Halo 2 skies and Halo 3 terrain at their authored
            # scale about the world origin. Expanding the nearest layer
            # would throw nearby cliffs and islands kilometres away.
            if e.get("world_scale"):
                scale, map_centre = float(e["world_scale"]), np.zeros(3)
                sky_in_world = True
                sky_follow = 0.0
                if e.get("sky_backdrop") and a.sky and a.translucent:
                    # Halo 2 draws its sky behind the level. At world scale
                    # Lockout's lower clouds intersect the outer cliff.
                    # Move the backdrop along each eye ray: 4*P - 3*eye.
                    # This preserves the view (including parallax) for each
                    # camera. The mesh supplies 4*P, SKY_WPO_CODE the rest.
                    depth = 4.0
                    scale *= depth
                    sky_follow = 1.0 - depth
            sky_origin = map_centre
            # First in the mesh: translucent sections of one mesh draw in
            # section order, and the sky must be under everything in front
            # of it (the teleporter fields, the lights).
            for k, p in enumerate(prims):
                n = len(p["pos"])
                out.insert(k, {"pos": (p["pos"] - centre) * scale + map_centre, "nrm": p["nrm"], "uv0": p["uv0"],
                            "idx": p["idx"], "tan": tangents_for(p["nrm"]), "inc": np.zeros((n, 3)),
                            "uv1": np.zeros((n, 2)), "material": f"{p['material']}__sky",
                            "extras": {"halo": {**p["extras"].get("halo", {}), "lightmap_index": None,
                                                "lightmap_texture": None, "sky": True}}})
            print(f"  sky {os.path.basename(path)}: scale {scale:.4f}, nearest layer {nearest * scale:.0f} m, "
                  f"farthest {np.max(np.linalg.norm(allpos, axis=1)) * scale:.0f} m")

    if moving != collapsed:
        sys.exit(f"missing simulation prop meshes for placements {sorted(moving - collapsed)}")
    for first, parts in decorator_groups.values():
        if len(parts) < 2:
            continue
        base = np.cumsum([0] + [len(q["pos"]) for q in parts[:-1]])
        merged = {k: np.concatenate([q[k] for q in parts]) for k in ("pos", "nrm", "uv0", "tan", "inc", "block")
                  if k in first}
        for k in ("uv2", "uv3"):
            if first.get(k) is not None:
                merged[k] = np.concatenate([q[k] for q in parts])
        merged["idx"] = np.concatenate([np.asarray(q["idx"]) + b for q, b in zip(parts, base)])
        first.update(merged)
    if decorator_groups:
        print(f"  {sum(len(g[1]) for g in decorator_groups.values())} decorator primitive(s) merged into "
              f"{len(decorator_groups)} by material")

    if object_texels:
        column = BLOCK * PER_ROW
        wid = column * COLUMNS
        rows = -(-len(object_texels) // PER_ROW)
        hgt = 1 << max(2, (rows * BLOCK - 1).bit_length())
        page = np.zeros((hgt, wid, 3), dtype=np.uint8)
        for k, colours in enumerate(object_texels):
            y, x = divmod(k, PER_ROW)
            for c, colour in enumerate(colours):
                x0 = c * column + x * BLOCK
                page[y * BLOCK:(y + 1) * BLOCK, x0:x0 + BLOCK] = np.round(np.clip(colour, 0.0, 1.0) * 255.0)
        Image.fromarray(page, "RGB").save(os.path.join(a.staging, "textures", OBJECT_LIGHTING_PAGE))
        for q in object_prims:
            # One block for the placement, or one per vertex (a decorator's).
            block = np.broadcast_to(np.asarray(q.pop("block")), (len(q["pos"]),))
            y, x = np.divmod(block, PER_ROW)
            q["uv1"] = np.stack([(x + 0.5) * BLOCK / wid, (y + 0.5) * BLOCK / hgt], axis=1)
        print(f"  {len(object_texels)} object lighting texel(s) -> textures/{OBJECT_LIGHTING_PAGE} ({wid}x{hgt}), "
              f"{len(decorator_blocks)} of them decorators' own light, {len(shade_rows)} shaded decorator ramp(s)")

    out = with_passes(out, shaders)
    out = with_decal_offset(out, shaders)

    meshes = []
    for k, m in enumerate(machines):
        if m["prims"]:
            meshes.append((f"{a.machines}_{k}", m["prims"], m))
        if m["clear"]:
            meshes.append((f"{a.machines}_{k}t", with_passes(m["clear"], shaders), m))
    for base, prims, m in meshes:
        # Spawned at its box centre (as the sky mesh is); the turn's pivot
        # from there in Unreal cm (glTF metres, Y up -> X, Z, Y), and its
        # keys as Unreal yaw: Halo's counter-clockwise about +Z is a
        # negative yaw once y is mirrored.
        allpos = np.concatenate([p["pos"] for p in prims])
        d = m["pivot"] - (allpos.max(0) + allpos.min(0)) / 2
        write_gltf(prims, base + ".gltf")
        motion = {"pivot_cm": [float(d[0]) * 100, float(d[2]) * 100, float(d[1]) * 100],
                  "period": m["turn"]["period"],
                  "keys": [[t, -angle] for t, angle in m["turn"]["keys"]],
                  # Its staging entry, by which the level generator finds
                  # the machine of the simulation's own it rides.
                  "entry": m["entry"]}
        axis = m["turn"].get("axis")
        if isinstance(axis, list):
            # The turn's axis in the world, in Unreal's axes (glTF x, z, y):
            # the keys turn about it, negated as about +Z, since y is
            # mirrored. Unreal's +Z (the antennas) stays a yaw.
            g = m["rot"] @ np.array([axis[0], axis[2], -axis[1]], float)
            ue = np.array([g[0], g[2], g[1]]) / max(np.linalg.norm(g), 1e-9)
            if not (abs(ue[0]) < 1e-4 and abs(ue[1]) < 1e-4 and ue[2] > 0):
                motion["axis"] = [round(float(c), 6) for c in ue]
        if m["turn"].get("events"):
            # The sounds its turn raises, [seconds, sound tag]: the level
            # generator resolves them to waves (gen_ce_level.py machine_sounds).
            motion["events"] = m["turn"]["events"]
        with open(base + ".motion.json", "w") as f:
            json.dump(motion, f)
        print(f"  turning machine {os.path.basename(base)}: {len(prims)} primitive(s), {m['turn']['period']:g} s -> {base}.gltf")

    # Moving Halo 2 machines (--doors): a mesh a node at rest, in the world,
    # each triangle on its first corner's node, the transparent ones a mesh of
    # their own as a turning machine's are.
    for d, rec in enumerate(doors):
        parts = {}
        for q, opaque in rec["prims"]:
            nv = q.get("node")
            tris = q["idx"].reshape(-1, 3)
            per = nv[tris[:, 0]] if nv is not None else np.zeros(len(tris), dtype=int)
            for n in sorted(set(per.tolist())):
                keep = tris[per == n]
                used, inv = np.unique(keep.reshape(-1), return_inverse=True)
                sub = {k: (v[used] if isinstance(v, np.ndarray) and len(v) == len(q["pos"]) else v)
                       for k, v in q.items() if k != "node"}
                sub["idx"] = inv.astype(np.uint32)
                parts.setdefault((n, opaque), []).append(sub)
        for (n, opaque), prims in sorted(parts.items()):
            base = f"{a.machines}_d{d}n{n}" + ("" if opaque else "t")
            write_gltf(prims if opaque else with_passes(prims, shaders), base + ".gltf")
            node = rec["nodes"][n] if n < len(rec["nodes"]) else str(n)
            with open(base + ".door.json", "w") as f:
                json.dump({"entry": rec["entry"], "node": node}, f)
        print(f"  moving machine {d} (entry {rec['entry']}): {len(parts)} part mesh(es) -> {a.machines}_d{d}n*.gltf")

    if a.translucent:
        # A mesh enters Unreal's translucency pass only if its own material
        # slots ask for it, and a rewritten mesh keeps its donor's one slot:
        # transparent sections must be a mesh of their own, whose slot 0 is
        # one of them (the sky first, so it draws under the rest).
        clear = [p for p in out if p["extras"].get("halo", {}).get("shader_class") in TRANSPARENT]
        out = [p for p in out if p["extras"].get("halo", {}).get("shader_class") not in TRANSPARENT]
        if a.sky:
            # The sky is kilometres across: normalised into one donor shape
            # together, the map's teleporter fields and light strips lost
            # their precision and sat off their walls (Danger Canyon,
            # 2026-10-01). It is a mesh of its own, drawn first by its
            # translucency sort priority instead of its section order.
            is_sky = lambda p: p["extras"].get("halo", {}).get("sky")
            sky = [p for p in clear if is_sky(p)] + [p for p in out if is_sky(p)]
            clear = [p for p in clear if not is_sky(p)]
            out = [p for p in out if not is_sky(p)]
            sky_drop = 0.0
            if len(sky) == 1 and not sky_in_world:
                allsky_min_y = float(sky[0]["pos"][:, 1].min())
                if allsky_min_y > -200.0:
                    # Single-layer hemispherical sky domes whose bottom rim sits above
                    # -200 m (e.g. V4H sky dome bottom at +141.9 m, rendered statically with
                    # M_CE_Environment) expose a dark horizon gap above distant water/hills.
                    # Lower vertices so the dome rim sits -550 m below world zero while
                    # keeping mesh scale and normals intact.
                    sky_drop = allsky_min_y + 550.0
                    sky[0]["pos"] = sky[0]["pos"].copy()
                    sky[0]["pos"][:, 1] -= sky_drop
            write_gltf(sky, a.sky)
            print(f"  {len(sky)} sky primitive(s) -> {a.sky}")
            origin = os.path.splitext(a.sky)[0] + ".origin.json"
            if sky_follow == 0.0:
                # A sky modelled in the world stays where it is: with no
                # origin file its sections do not follow the camera, so
                # its near islands and water keep still under the map.
                if os.path.exists(origin):
                    os.remove(origin)
                print("  the sky is modelled in the world: drawn in place, not around the camera")
            elif sky:
                # Where the CE sky's origin sits from the sky mesh's actor
                # (the mesh is spawned at its box centre), in Unreal cm
                # (glTF metres, Y up -> X, Z, Y): the masters draw the sky
                # around the camera from it (SKY_WPO_CODE, SkyOrigin).
                allsky = np.concatenate([p["pos"] for p in sky])
                mid = (allsky.max(0) + allsky.min(0)) / 2
                sky_orig = sky_origin.copy()
                if sky_drop > 0.0:
                    sky_orig[1] = 0.0
                d = sky_orig - mid
                settings = {"sky_origin_cm": [float(d[0]) * 100, float(d[2]) * 100, float(d[1]) * 100]}
                if sky_in_world:
                    settings["sky_follow"] = sky_follow
                with open(origin, "w", encoding="utf-8") as f:
                    json.dump(settings, f)
                print(f"  sky origin {d.round(1).tolist()} m from the sky mesh's centre -> {origin}")
        write_gltf(clear, a.translucent)
        print(f"  {len(clear)} transparent primitive(s) -> {a.translucent}")
    write_gltf(out, a.out)
    if devices:
        print(f"  {devices} machine part(s) drawn moving by their device animation")
    if probes is not None:
        print(f"  Halo 3 object light: {h3_lit['probe']} from the probe below, {h3_lit['page']} from the page below, "
              f"{h3_lit['mean']} from the atlas's mean")
    print(f"{len(bsp)} BSP section(s) + {placed} scenery placement(s) ({unlit} with no ground below) "
          f"-> {len(out)} primitive(s) in {a.out}")


# Halo 3 draws a placed decal as a mesh of its own: the structure's surfaces
# inside the decal's projection box, cut to the box, each vertex's texture
# coordinate where it falls in the box. A decal crossing an edge (the foot
# of a ramp, a step) follows both faces, where one flat quad hung in the air
# over one of them (Guardian's water stain at a ramp's foot floated over the
# floor and drew a dark line across the ramp). Lifted this far, in metres,
# off its surface (the engine draws them with a depth bias).
DECAL_LIFT = 0.01
# What each lit decal lying over another is lifted above it, metres.
DECAL_STEP = 0.004


def decal_prims(decals, bsp, shaders=None):
    """The placed decals that say how they project (`up`: Halo 3's) as
    primitives of the BSP's surfaces, one per bitmap and blend.

    The engine projects a decal along minus its rotation's up (F), with
    minus its forward as the projection's up (U) and U x F as its left (L):
    a surface point's texture coordinate is (its L offset / the width + 0.5,
    its U offset / the height + 0.5), the width twice the radius times the
    bitmap's aspect and the height twice the radius. The decal lies on the
    first surface along F from just behind its point and spreads from
    there over the surfaces joined to it, for as long as its texture
    reaches them. Each surface is met with the projection
    of the one it was reached from. One turned further from facing that
    projection than the decal's cull angle takes nothing; one the
    projection meets more shallowly than the clamp angle has the
    projection turned about the edge between them until it meets the
    surface at that angle, so the texture folds round a corner, stretched
    by the angle (Guardian's roots clamp at 40 degrees, its water stains
    at 20 and its forest floor at 10: MCC's stains run up a wall as
    streaks some three times their length and its forest floor as near
    stripes; cast straight down, with no clamp, they were hairlines).
    A surface of another mesh that crosses the surface a decal lies on,
    inside the decal, takes it too, folded up from the line where the two
    meet (a block standing on the floor), and nothing outside the box the
    decal was placed with is touched. Only surfaces of the hit's material
    are taken where the system says so (`same_material_only`: Guardian's
    water stains); the material is the one a shader names for the game's
    physics and effects (`shaders`: a staging's materials.json), so a
    stain on a metal floor runs up a metal wall of another shader, as
    MCC's do beside Guardian's lift, and stays off the wood beside it.
    Decals with no `up` (Halo 2's) are left to gen_ce_level.py's quads."""
    todo = [d for d in decals if d.get("texture") and d.get("up") and d.get("left")]
    if not todo:
        return []
    tris, nrms, mats, names, uv1s, incs, src, halos = [], [], [], {}, [], [], [], []
    for p in bsp:
        halo = p["extras"].get("halo", {})
        if halo.get("shader_class") in TRANSPARENT or halo.get("sky"):
            continue
        idx = np.asarray(p["idx"]).reshape(-1, 3)
        tris.append(np.asarray(p["pos"], dtype=np.float64)[idx])
        nrms.append(np.asarray(p["nrm"], dtype=np.float64)[idx].sum(axis=1))
        # The material its shader names (the shader itself where it names
        # none), not the glTF material (one per shader and page).
        key = halo.get("material") or p["material"]
        key = ((shaders or {}).get(key) or {}).get("shader", {}).get("h2_material") or key
        mats.append(np.full(len(idx), names.setdefault(key, len(names))))
        # What lights the surface: its lightmap coordinates and incident
        # direction, and the pages its material names.
        uv1s.append(np.asarray(p["uv1"], dtype=np.float64)[idx] if p.get("uv1") is not None
                    else np.zeros((len(idx), 3, 2)))
        incs.append(np.asarray(p["inc"], dtype=np.float64)[idx] if p.get("inc") is not None
                    else np.asarray(p["nrm"], dtype=np.float64)[idx])
        src.append(np.full(len(idx), len(halos)))
        halos.append(halo)
    if not tris:
        return []
    to_halo = lambda g: np.stack([g[..., 0], -g[..., 2], g[..., 1]], axis=-1) / WU_TO_M
    tri = to_halo(np.concatenate(tris))
    nrm = to_halo(np.concatenate(nrms))
    mat = np.concatenate(mats)
    tri_uv1, tri_inc, tri_src = np.concatenate(uv1s), np.concatenate(incs), np.concatenate(src)
    nrm /= np.maximum(np.linalg.norm(nrm, axis=1, keepdims=True), 1e-12)
    lo, hi = tri.min(axis=1), tri.max(axis=1)
    # Corners shared between triangles (welded at a thousandth of a unit):
    # how a decal finds the surfaces joined to the one it lies on.
    _, vid = np.unique(np.round(tri.reshape(-1, 3) * 1000.0).astype(np.int64), axis=0, return_inverse=True)
    vid = vid.reshape(-1, 3)
    unit = lambda v: np.asarray(v, dtype=np.float64) / max(float(np.linalg.norm(v)), 1e-12)

    def ray(o, d, k):
        """The nearest hit along d from o among triangles k: (t, index)."""
        v0, e1, e2 = tri[k, 0], tri[k, 1] - tri[k, 0], tri[k, 2] - tri[k, 0]
        h = np.cross(d, e2)
        det = (e1 * h).sum(axis=1)
        ok = np.abs(det) > 1e-12
        f = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
        s = o - v0
        u = f * (s * h).sum(axis=1)
        q = np.cross(s, e1)
        v = f * (q @ d)
        t = f * (e2 * q).sum(axis=1)
        hit = ok & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 0)
        if not hit.any():
            return None, None
        j = int(np.argmin(np.where(hit, t, np.inf)))
        return float(t[j]), int(k[j])

    def clip(poly, axis, limit, sign):
        """The part of polygon `poly` (local points) with sign * p[axis] <= limit."""
        out = []
        for a, b in zip(poly, poly[1:] + poly[:1]):
            da, db = sign * a[axis] - limit, sign * b[axis] - limit
            if da <= 0:
                out.append(a)
            if (da <= 0) != (db <= 0):
                out.append(a + (b - a) * (da / (da - db)))
        return out

    def inside(q, t, n):
        """Whether point q (on triangle t's plane) lies in t, to a centimetre."""
        for a, b in ((0, 1), (1, 2), (2, 0)):
            e = t[b] - t[a]
            if float(np.cross(e, q - t[a]) @ n) < -0.003 * float(np.linalg.norm(e)):
                return False
        return True

    groups = {}
    stacked = []
    for d in todo:
        up = unit(d["up"])
        F = -up
        U = -np.cross(unit(d["left"]), up)  # minus the rotation's forward
        L = unit(np.cross(U, F))
        U = np.cross(F, L)
        r, aspect = float(d.get("radius") or 0.5), float(d.get("aspect") or 1.0)
        half_w, half_h = (r, r * aspect) if aspect <= 1.0 else (r / aspect, r)
        # How far along the projection the decal reaches is not a field we
        # have read: the mean of its two half sizes puts Guardian's roots
        # (0.8 by 0.2) and its water stains (0.5 square) as high up a wall
        # as MCC's, about half a unit; the longer side took the roots over
        # the top of the block.
        depth = math.sqrt(half_w * half_h)
        P = np.asarray(d["pos"], dtype=np.float64)
        reach = math.hypot(half_w, half_h) + depth + 0.5
        near = np.where(np.all(lo <= P + reach, axis=1) & np.all(hi >= P - reach, axis=1))[0]
        if not len(near):
            continue
        back = 0.25
        t, j = ray(P - F * back, F, near)
        if j is None or t > back + 2.0 * depth:
            continue
        cull = math.cos(math.radians(min(float(d.get("cull_angle") or 90.0), 90.0))) - 1e-6
        # The clamp angle is the least angle the projection may make with
        # a surface: its sine is the least cosine with the normal.
        clamp = math.sin(math.radians(min(max(float(d.get("clamp_angle") or 0.0), 0.0), 90.0)))
        same = bool(d.get("same_material_only"))

        def meet(frame, origin, n, axis, pivot):
            """The projection (rows F, L, U and its origin) as surface
            normal `n` takes it, turned about `axis` through `pivot`
            where it is steeper than the clamp angle; None past the cull
            angle."""
            Fk = frame[0]
            inc = -float(n @ Fk)
            if inc < cull:
                return None
            if inc >= clamp - 1e-9:
                return frame, origin
            if axis is None or float(np.linalg.norm(axis)) < 1e-9:
                axis = np.cross(Fk, n)
            if float(np.linalg.norm(axis)) < 1e-9:
                return frame, origin
            a = unit(axis - n * float(axis @ n))  # in the surface
            e1 = -n
            e2 = np.cross(a, e1)
            fx, fy = float(Fk @ e1), float(Fk @ e2)
            m = math.hypot(fx, fy)
            now = math.atan2(fy, fx)
            want = math.copysign(math.acos(min(clamp / max(m, 1e-9), 1.0)), now)
            th = want - now
            c, sn = math.cos(th), math.sin(th)
            K = np.array([[0, -a[2], a[1]], [a[2], 0, -a[0]], [-a[1], a[0], 0]])
            R = np.eye(3) * c + sn * K + (1 - c) * np.outer(a, a)
            return frame @ R.T, pivot + R @ (origin - pivot)

        by_corner = {}
        for k in near:
            for v in vid[k]:
                by_corner.setdefault(int(v), []).append(int(k))
        hit = P - F * back + F * t
        frame0 = np.stack([F, L, U])
        first = meet(frame0, P, nrm[j], None, hit)
        if first is None:
            continue
        frames = {j: first}
        queue = [j]
        pos, uv, nn, lm, inc, page = [], [], [], [], [], []
        # A decal that replaces the surface's colour before it is lit
        # (alpha blend) is lit as the surface is.
        lit = d.get("h3_blend_mode") == "alpha_blend"
        while queue:
            k = queue.pop(0)
            frame, origin = frames[k]  # rows: local x (depth), y (width), z (height)
            # Only what lies in the decal's own box, as it was placed: folded
            # from surface to surface with nothing else to stop it, a
            # root unwrapped round a lift's base onto the wall beyond.
            poly = [frame0 @ (v - P) for v in tri[k]]
            for axis, limit, sign in ((1, half_w, 1), (1, half_w, -1), (2, half_h, 1), (2, half_h, -1),
                                      (0, depth, 1), (0, depth, -1)):
                poly = clip(poly, axis, limit, sign)
                if len(poly) < 3:
                    break
            poly = [frame @ (P + v @ frame0 - origin) for v in poly]
            for axis, limit, sign in ((1, half_w, 1), (1, half_w, -1), (2, half_h, 1), (2, half_h, -1)):
                if len(poly) < 3:
                    break
                poly = clip(poly, axis, limit, sign)
            if len(poly) < 3:
                continue  # the texture does not reach it: it spreads no further
            v0, e1, e2 = tri[k][0], tri[k][1] - tri[k][0], tri[k][2] - tri[k][0]
            d11, d12, d22 = float(e1 @ e1), float(e1 @ e2), float(e2 @ e2)
            den = max(d11 * d22 - d12 * d12, 1e-18)
            world = [origin + v @ frame for v in poly]
            for a in range(1, len(poly) - 1):
                for c in (0, a, a + 1):
                    v, w = poly[c], world[c]
                    pos.append(w)
                    uv.append((v[1] / (2.0 * half_w) + 0.5, v[2] / (2.0 * half_h) + 0.5))
                    nn.append(nrm[k])
                    r1, r2 = float((w - v0) @ e1), float((w - v0) @ e2)
                    b1, b2 = (d22 * r1 - d12 * r2) / den, (d11 * r2 - d12 * r1) / den
                    bary = np.array([1.0 - b1 - b2, b1, b2])
                    lm.append(bary @ tri_uv1[k])
                    inc.append(bary @ tri_inc[k])
                    page.append(int(tri_src[k]))
            # A surface of another mesh that stands on this one inside the
            # decal (a block on the floor): the decal folds up it from the
            # line where the two meet. MCC's roots climb the wall beside
            # Guardian's lift.
            wl = np.asarray(world)
            plo, phi = wl.min(axis=0) - 0.02, wl.max(axis=0) + 0.02
            joined = {m for v in vid[k] for m in by_corner[int(v)]}
            for m in near:
                m = int(m)
                if m in frames or m in joined or (same and mat[m] != mat[j]):
                    continue
                if np.any(lo[m] > phi) or np.any(hi[m] < plo) or abs(float(nrm[m] @ nrm[k])) > 0.94:
                    continue
                h = (tri[m] - v0) @ nrm[k]
                if h.max() < 0.02 or h.min() > 0.02:
                    continue  # all below the surface, or clear of it
                touch = None
                for a, b in ((0, 1), (1, 2), (2, 0)):
                    if (h[a] > 0.02) == (h[b] > 0.02):
                        continue
                    q = tri[m][a] + (tri[m][b] - tri[m][a]) * ((0.0 - h[a]) / (h[b] - h[a])) if h[a] * h[b] < 0 \
                        else tri[m][a if abs(h[a]) < abs(h[b]) else b]
                    lq = frame @ (q - origin)
                    if abs(lq[1]) <= half_w and abs(lq[2]) <= half_h and inside(q, tri[k], nrm[k]):
                        touch = q
                        break
                if touch is None:
                    continue
                met = meet(frame, origin, nrm[m], np.cross(nrm[k], nrm[m]), touch)
                if met is not None:
                    frames[m] = met
                    queue.append(m)
            for m in joined:
                if m in frames or (same and mat[m] != mat[j]):
                    continue
                shared = [c for c in range(3) if vid[k][c] in vid[m]]
                pivot = tri[k][shared[0]]
                edge = tri[k][shared[1]] - pivot if len(shared) > 1 else np.cross(nrm[k], nrm[m])
                met = meet(frame, origin, nrm[m], edge, pivot)
                if met is not None:
                    frames[m] = met
                    queue.append(m)
        if not pos:
            continue
        nn_arr = np.asarray(nn, dtype=np.float64)
        g_nrm = np.stack([nn_arr[..., 0], nn_arr[..., 2], -nn_arr[..., 1]], axis=-1)
        g_nrm /= np.maximum(np.linalg.norm(g_nrm, axis=-1, keepdims=True), 1e-9)
        g_pos = ce_to_gltf(np.asarray(pos))
        # A lit decal is drawn solid, so two that overlap at one height
        # flicker: each lies a step above the highest one already under it,
        # in the order they were placed.
        layer = 0
        if lit:
            b_lo, b_hi = g_pos.min(axis=0) - 0.01, g_pos.max(axis=0) + 0.01
            layer = 1 + max([n for lo_, hi_, n in stacked if np.all(lo_ <= b_hi) and np.all(hi_ >= b_lo)], default=-1)
            stacked.append((b_lo, b_hi, layer))
        g_pos = g_pos + g_nrm * (DECAL_LIFT + layer * DECAL_STEP)
        blend = 3 if int(d.get("blend_function") or 0) == 3 else 0
        g_uv, g_lm, g_inc = np.asarray(uv), np.asarray(lm), np.asarray(inc)
        page = np.asarray(page)
        # A lit decal is a section per lightmap page it lies on, since its
        # material samples that page.
        for pg in (sorted(set(page.tolist())) if lit else [None]):
            sel = page == pg if lit else np.ones(len(page), dtype=bool)
            light = halos[pg].get("lightmap_texture") if lit else None
            key = (d["texture"], blend, light if lit else None, pg if light else None)
            grp = groups.setdefault(key, {"pos": [], "nrm": [], "uv0": [], "uv1": [], "inc": []})
            grp["pos"].append(g_pos[sel])
            grp["nrm"].append(g_nrm[sel])
            grp["uv0"].append(g_uv[sel])
            grp["uv1"].append(g_lm[sel])
            grp["inc"].append(g_inc[sel])
    prims = []
    pages = {}
    for (texture, blend, light, pg), grp in sorted(groups.items(), key=lambda t: tuple(str(v) for v in t[0])):
        pos = np.concatenate(grp["pos"]).astype(np.float32)
        nrm_out = np.concatenate(grp["nrm"]).astype(np.float32)
        stem = os.path.splitext(texture)[0]
        halo = {"shader_class": "h3decal", "decal": {"texture": texture, "blend_function": blend}}
        name = f"h3decal_{stem}{'_add' if blend == 3 else ''}"
        if light:
            # The page's lighting fields, as the surface's own material
            # carries them.
            halo.update({k: v for k, v in halos[pg].items()
                         if k.startswith(("lightmap_", "dominant_", "intensity_", "incident_"))})
            halo["decal"]["lit"] = True
            name += f"__lm{pages.setdefault(light, len(pages))}"
        prims.append({"pos": pos, "nrm": nrm_out, "uv0": np.concatenate(grp["uv0"]).astype(np.float32),
                      "uv1": (np.concatenate(grp["uv1"]) if light
                              else np.zeros((len(pos), 2))).astype(np.float32),
                      "inc": np.concatenate(grp["inc"]).astype(np.float32) if light else nrm_out,
                      "tan": tangents_for(nrm_out), "idx": np.arange(len(pos), dtype=np.uint32),
                      "material": name, "extras": {"halo": halo}})
    return prims


def extra_passes(shader):
    """The passes a CE shader draws before its own, each a copy of its
    surface with a material of its own: water flag 1 (base map colour
    modulates background) multiplies the frame by the base map first; glass
    tints the frame, then adds its reflection, before its diffuse pass."""
    t = (shader or {}).get("shader", {}).get("tag") or {}
    cls = (shader or {}).get("shader_class")
    if cls == "swat" and t.get("flags", 0) & 2:
        return ["background"]
    if cls == "sgla" and t:
        # Glass: the tint pass when a tint map or colour is set, the
        # reflection pass when a brightness and a reflection map are; the
        # surface itself is the diffuse pass, last.
        passes = []
        if t.get("background_tint_map") or any(t.get("background_tint_color") or []):
            passes.append("tint")
        if (t.get("perpendicular_brightness", 0) > 0 or t.get("parallel_brightness", 0) > 0) and t.get("reflection_map"):
            passes.append("reflection")
        return passes
    return []


def with_passes(prims, shaders):
    """Each primitive preceded by a copy per extra pass (`extra_passes`),
    named <material>__<pass> with `pass` in its halo extras: sections of one
    mesh draw in order, so a pass drawn first comes first."""
    from split_breakable_glass import has_back_faces

    # A fixed window can have authored backs just like a breakable pane.
    # All primitives sharing a slot must agree before we can cull back faces.
    paired = {}
    for p in prims:
        halo = p["extras"].get("halo", {})
        shader = shaders.get(halo.get("material", "")) or {}
        if shader.get("shader_class") == "sgla" and (shader.get("shader") or {}).get("h2_template"):
            slot = p["material"]
            if paired.get(slot, True):
                paired[slot] = has_back_faces(p["pos"][p["idx"].reshape(-1, 3)])

    out = []
    for p in prims:
        halo = p["extras"].get("halo", {})
        if paired.get(p["material"]):
            halo = {**halo, "has_back_faces": True}
            p = {**p, "extras": {**p["extras"], "halo": halo}}
        for name in extra_passes(shaders.get(halo.get("material", ""))):
            out.append({**p, "material": f"{p['material']}__{name}",
                        "extras": {**p["extras"], "halo": {**halo, "pass": name}}})
        out.append(p)
    return out


# CE draws a transparent shader flagged "decal" (chicago, generic and glass
# flag bit 1) with a depth bias over the surface it lies on: light panels and
# strips, moss. Unreal's materials here can take neither a depth bias nor a
# scene-depth test of their own (docs/ce_map_conversion.md, "Decals"), so
# the decal's geometry is lifted off the surface instead: this far along its
# normals, in metres.
DECAL_OFFSET = 0.01


def with_decal_offset(prims, shaders):
    """Decal-flagged sections lifted DECAL_OFFSET along their normals."""
    out = []
    for p in prims:
        shader = shaders.get(p["extras"].get("halo", {}).get("material", "")) or {}
        tag = (shader.get("shader") or {}).get("tag") or {}
        if shader.get("shader_class") in ("schi", "scex", "sotr", "sgla") and tag.get("flags", 0) & 2:
            p = {**p, "pos": p["pos"] + p["nrm"] * DECAL_OFFSET}
        out.append(p)
    return out


def write_lights(placement, path):
    """The lights the placed objects carry (halo2ue's `lights` on a placement:
    a `light` tag at a marker), each in the world: position (glTF metres),
    the marker's forward axis (a spot's direction), the tag's radiosity
    colour and intensity, its radius (world units) and cone (radians). Only
    lights with a radiosity intensity count: a beacon's glow is a lens
    flare, not light."""
    out = []
    for e in placement["entries"]:
        if e.get("kind") not in ("scenery", "light_fixture", "machine", "control", "device"):
            continue
        lights = e.get("lights") or []
        if not lights:
            continue
        r = ce_rotation(*e.get("rot", [0, 0, 0]))
        t = ce_to_gltf(e["pos"])
        swap = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], dtype=np.float64)
        for l in lights:
            intensity = float(l.get("intensity") or 0.0)
            colour = [float(c) for c in (l.get("color_rgb") or [0, 0, 0])]
            if intensity <= 0.0 or max(colour) <= 0.0:
                continue
            pos = ce_to_gltf(l.get("offset") or [0, 0, 0]) @ r.T + t
            d = np.asarray(l.get("direction") or [1, 0, 0], dtype=np.float64)
            d = r @ (swap @ d)
            n = np.linalg.norm(d)
            d = (d / n).tolist() if n > 1e-6 else None
            out.append({
                "name": e.get("asset", "").split(chr(92))[-1] + ":" + (l.get("marker") or ""),
                "tag": l.get("tag_path"),
                "pos": [float(x) for x in pos],
                "dir": d,
                "colour": colour,
                "intensity": intensity,
                "radius": float(l.get("radius") or 0.0),
                "falloff_angle": float(l.get("falloff_angle") or 0.0),
                "cutoff_angle": float(l.get("cutoff_angle") or 0.0),
                **({"h3": l["h3"]} if l.get("h3") else {}),
            })
    with open(path, "w", encoding="utf-8") as _fh:
        json.dump({"lights": out}, _fh, indent=1)
    print(f"{len(out)} placed light(s) -> {path}")


def moving_indices(plan, entries):
    """Validate that the same placements leave the static mesh and its collision."""
    skip = set()
    for prop in plan["types"]:
        for n in prop["placements"]:
            if not 0 <= n < len(entries) or entries[n].get("asset") != prop["asset"] or n in skip:
                sys.exit(f"bad simulation prop placement {n} for {prop['asset']}")
            skip.add(n)
    if sorted(skip) != sorted(plan["skip_entries"]):
        sys.exit("simulation prop mesh and collision exclusions differ")
    return skip


def write_occluders(staging, placement, path, skip=()):
    """Every placed object's collision triangles (halo2ue's
    collision/<model>.json, world units in the object's frame), rotated and
    placed like its model, as one glTF mesh of positions."""
    pos, idx, n = [], [], 0
    for index, e in enumerate(placement["entries"]):
        if index in skip:
            continue
        rel = e.get("collision")
        if not rel or e.get("kind") not in ("scenery", "crate", "light_fixture", "machine", "control", "device"):
            continue
        try:
            with open(os.path.join(staging, rel), encoding="utf-8") as _fh:
                tris = np.asarray(json.load(_fh)["triangles"], dtype=np.float64).reshape(-1, 3)
        except (OSError, KeyError, ValueError):
            continue
        if not len(tris):
            continue
        r = ce_rotation(*e.get("rot", [0, 0, 0]))
        t = ce_to_gltf(e["pos"])
        p = ce_to_gltf(tris) @ r.T + t
        pos.append(p.astype(np.float32))
        idx.append(np.arange(n, n + len(p), dtype=np.uint32))
        n += len(p)
    if not pos:
        print("  no object collision to write", file=sys.stderr)
        return
    pos = np.vstack(pos)
    idx = np.concatenate(idx)
    pbytes, ibytes = pos.tobytes(), idx.tobytes()
    bin_path = os.path.splitext(path)[0] + ".bin"
    with open(bin_path, "wb") as f:
        f.write(pbytes)
        f.write(ibytes)
    g = {
        "asset": {"version": "2.0", "generator": "merge_ce_scene.py"},
        "buffers": [{"uri": os.path.basename(bin_path), "byteLength": len(pbytes) + len(ibytes)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(pbytes)},
            {"buffer": 0, "byteOffset": len(pbytes), "byteLength": len(ibytes)},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(pos), "type": "VEC3",
             "min": pos.min(axis=0).tolist(), "max": pos.max(axis=0).tolist()},
            {"bufferView": 1, "componentType": 5125, "count": len(idx), "type": "SCALAR"},
        ],
        "materials": [{"name": "collision__occluder"}],
        "meshes": [{"name": "occluders", "primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
        "nodes": [{"mesh": 0}],
        "scenes": [{"nodes": [0]}],
        "scene": 0,
    }
    with open(path, "w", encoding="utf-8") as _fh:
        json.dump(g, _fh)
    print(f"{len(idx) // 3} collision triangle(s) of placed objects -> {path}")


def write_gltf(prims, path):
    materials, mat_index = [], {}
    blob = bytearray()
    views, accessors, meshes_prims = [], [], []

    def add(arr, kind, comp, target=None):
        arr = np.ascontiguousarray(arr)
        while len(blob) % 4:
            blob.append(0)
        off = len(blob)
        blob.extend(arr.tobytes())
        view = {"buffer": 0, "byteOffset": off, "byteLength": arr.nbytes}
        if target:
            view["target"] = target
        views.append(view)
        acc = {"bufferView": len(views) - 1, "componentType": comp, "count": len(arr), "type": kind}
        if kind == "VEC3" and comp == 5126:
            acc["min"] = arr.min(0).tolist()
            acc["max"] = arr.max(0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    for p in prims:
        name = p["material"]
        if name not in mat_index:
            mat_index[name] = len(materials)
            materials.append({"name": name, "extras": p.get("extras", {})})
        f32 = lambda x: np.asarray(x, dtype=np.float32)
        attrs = {
            "POSITION": add(f32(p["pos"]), "VEC3", 5126, 34962),
            "NORMAL": add(f32(p["nrm"]), "VEC3", 5126, 34962),
            "TANGENT": add(f32(p["tan"]), "VEC4", 5126, 34962),
            "TEXCOORD_0": add(f32(p["uv0"]), "VEC2", 5126, 34962),
            "TEXCOORD_1": add(f32(p["uv1"]), "VEC2", 5126, 34962),
            "_INCIDENT": add(f32(p["inc"]), "VEC3", 5126, 34962),
        }
        for k in (2, 3):
            if p.get(f"uv{k}") is not None:
                attrs[f"TEXCOORD_{k}"] = add(f32(p[f"uv{k}"]), "VEC2", 5126, 34962)
        idx = add(np.asarray(p["idx"], dtype=np.uint32), "SCALAR", 5125, 34963)
        meshes_prims.append({"attributes": attrs, "indices": idx, "material": mat_index[name], "mode": 4})

    bin_name = os.path.splitext(os.path.basename(path))[0] + ".bin"
    with open(os.path.join(os.path.dirname(os.path.abspath(path)), bin_name), "wb") as f:
        f.write(blob)
    g = {
        "asset": {"version": "2.0", "generator": "merge_ce_scene.py"},
        "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "scene"}],
        "meshes": [{"name": "scene", "primitives": meshes_prims}],
        "materials": materials,
        "buffers": [{"uri": bin_name, "byteLength": len(blob)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    with open(path, "w", encoding="utf-8") as _fh:
        json.dump(g, _fh)


if __name__ == "__main__":
    main()
