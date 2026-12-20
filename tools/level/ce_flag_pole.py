"""Replace the five-sided CE handle before mesh_rewrite normalises the flag.

The finial, three material slots, pivot and bounds stay the same for existing
maps and the two-handed pose. Dimensions below are centimetres up the original
shaft. halo2ue exports Y-up metres. The cloth is a separate runtime component.
"""
import sys
from pathlib import Path

import numpy as np

from merge_ce_scene import load_gltf, primitives, write_gltf


# Use the same small strip of brushed metal as the source handle, but map it
# per part instead of stretching a single strip over the entire three metres.
# The blade slot's copy of the strip is dyed in the objective team's colour.
STEEL = "flag_brightmetal"
GRIP = "flag_handle"
TEAM = "flag_blade"
SIDES = 32


def shaft(bottom, top):
    """A turned profile, with hard bevels along the axis and smooth rings."""
    angle = np.linspace(0, 2 * np.pi, SIDES + 1)
    x, z = np.cos(angle), np.sin(angle)
    # Four milled channels, with a bevel on each edge. The middle four
    # faces of each cut show the dark inner tube.
    flute = np.resize([0, 0, 1, 1, 1, 1, 1, 0], len(angle))
    inset = (flute[:-1] * flute[1:]).astype(bool)
    sections = {slot: [] for slot in (STEEL, GRIP, TEAM)}
    i = np.arange(SIDES)
    j = i + SIDES + 1
    triangles = np.stack([i, j, i + 1, i + 1, j, j + 1], axis=1)

    def ring(height, radius, tilt=0, depth=0):
        r = radius - depth * flute
        return np.column_stack((r * x, height + tilt * z, r * z))

    lower = ring(bottom, 0)

    def turn(slot, height, radius, tilt=0, depth=0, milled=False):
        nonlocal lower
        upper = ring(height, radius, tilt, depth)
        # A separate pair of rings per cut keeps the shoulder crisp. Average
        # along the circumference, including across the UV seam.
        mid = (lower[:-1] + upper[:-1]) / 2
        along = np.roll(mid, -1, axis=0) - np.roll(mid, 1, axis=0)
        normals = np.cross(upper[:-1] - lower[:-1], along)
        normals /= np.linalg.norm(normals, axis=1)[:, None]
        normals = np.vstack((normals, normals[0]))
        faces = triangles
        if lower[0, 0] == 0:  # bottom cap starts on the axis
            faces = faces[:, 3:]
        elif radius == 0:  # top cap
            faces = faces[:, :3]
        # Fold the V coordinate to repeat the grain without a seam.
        span = np.linalg.norm(upper[0] - lower[0])
        u = min(.84, .04 + span / 16)
        v = .063 + .042 * np.cos(angle * 3)
        uv = np.column_stack((np.repeat([.04, u], len(x)), np.tile(v, 2)))
        surface = np.vstack((lower, upper)) / 100, np.tile(normals, (2, 1)), uv
        if milled:
            sections[GRIP].append((*surface, faces[inset]))
            faces = faces[~inset]
        sections[slot].append((*surface, faces))
        lower = upper

    def cuff(center, accent=TEAM):
        # Retaining lip, dark seat, recessed team enamel, polished rim.
        turn(STEEL, center - 1.25, 2.12)
        turn(STEEL, center - .96, 2.42)
        turn(STEEL, center - .65, 2.42)
        turn(GRIP, center - .50, 2.29)
        turn(accent, center + .50, 2.29)
        turn(GRIP, center + .65, 2.42)
        turn(STEEL, center + .96, 2.42)
        turn(STEEL, center + 1.25, 2.12)

    def grip(center):
        # Keep all raised fittings outside the glove. The old pentagon's
        # corners were 2.4 cm out and its flats about 1.94 cm.
        cuff(center - 10.5)
        turn(GRIP, center - 9, 2.04)
        for y in np.arange(center - 9, center + 9, 1.5):
            turn(GRIP, y + .14, 2.16)
            turn(GRIP, y + 1.26, 2.16)
            turn(GRIP, y + 1.40, 2.04)
            turn(GRIP, y + 1.50, 2.04)
        cuff(center + 10.5)

    # Ferrule, telescoping lower tube, then the lower (right) hand.
    turn(GRIP, bottom, 1.63)
    turn(STEEL, bottom + .62, 2.25)
    turn(STEEL, bottom + 3.3, 2.25)
    turn(GRIP, bottom + 3.55, 1.93)
    turn(GRIP, 12, 1.93)
    cuff(14, GRIP)
    turn(STEEL, 16, 1.96)
    turn(STEEL, 55, 1.96)
    grip(69.9)

    # Most of the visible first-person shaft lies in these 25 cm.
    turn(GRIP, 82, 1.96)
    turn(STEEL, 83, 1.96)
    turn(STEEL, 83.3, 2.28)
    turn(STEEL, 84, 2.28)
    turn(STEEL, 84.5, 2.28, depth=.24)
    turn(STEEL, 98, 2.28, depth=.24, milled=True)
    turn(STEEL, 98.5, 2.28)
    turn(GRIP, 99, 2.28)
    turn(STEEL, 99.25, 2.28)
    turn(STEEL, 99.5, 2.03)
    turn(STEEL, 101, 2.03, tilt=.95)
    for y in (101, 102.25, 103.5):
        turn(TEAM, y + .74, 2.03, tilt=.95)
        turn(STEEL, y + 1.25, 2.03, tilt=.95)
    turn(STEEL, 106, 2.03)
    turn(GRIP, 106.2, 1.96)
    grip(118.6)

    # The sheet still hangs from the original seam (136.5 to 235.5 cm).
    turn(STEEL, 131, 1.96)
    cuff(136.5, GRIP)
    turn(STEEL, 139, 1.96)
    turn(STEEL, 233, 1.96)
    cuff(235.5, GRIP)
    turn(GRIP, 238, 1.92)
    turn(GRIP, top, 1.92)
    turn(GRIP, top, 0)
    return sections


def upgrade(parts):
    """Batch each finish into its original section, keeping three draws."""
    slots = {}
    for part in parts:
        for slot in (STEEL, GRIP, TEAM):
            if part["material"].endswith(slot):
                slots[slot] = part
    if len(slots) != 3 or len(parts) != 3:
        raise ValueError("expected the CE flag's blade, brightmetal and handle")
    y = slots[GRIP]["pos"][:, 1] * 100
    if not np.allclose([y.min(), y.max()], [-34.12, 263.51], atol=.1):
        raise ValueError("unexpected handle dimensions, check the grip and cloth offsets")
    for slot, bands in shaft(y.min(), y.max()).items():
        part = slots[slot]
        if slot != GRIP:
            bands.insert(0, (part["pos"], part["nrm"], part["uv0"], part["idx"]))
        offset, indices = 0, []
        for pos, _, _, faces in bands:
            indices.append(faces.ravel() + offset)
            offset += len(pos)
        part.update(pos=np.vstack([b[0] for b in bands]), nrm=np.vstack([b[1] for b in bands]),
                    uv0=np.vstack([b[2] for b in bands]), idx=np.concatenate(indices),
                    tan=np.zeros((offset, 4)), uv1=np.zeros((offset, 2)), inc=np.zeros((offset, 3)))
    return parts


def build(source, output):
    parts = upgrade(primitives(*load_gltf(source)))
    write_gltf(parts, output)
    print(f"CTF flag: {sum(len(p['idx']) for p in parts) // 3} triangles -> {output}")


if __name__ == "__main__":
    build(Path(sys.argv[1]), Path(sys.argv[2]))
