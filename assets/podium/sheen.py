"""What the damp steel mirrors: the backdrop and the sun's glare, already
smeared the way brushed metal seen at a glancing angle smears them.

    python sheen.py <backdrop picture.png> <out.png>

The camera is so low that the floor is mostly a rough mirror, and a rough
mirror seen edge-on draws light out into tall streaks. A game's own blurred
reflections do not do that, so it is worked out here once: for every direction
that a mirror ray can take towards the backdrop, the light a level steel
surface sends back to the eye along it.

T_MJPodiumSheen.png is that picture, linear and 16 bits deep. Its left half is
polished steel, its right half dull steel (stage.py's SHEEN_ROUGH); across each
half `u` runs from -REACH to REACH, and down it `v` from TOP to BOTTOM.
"""
import struct
import sys
import zlib

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter, map_coordinates

import film
import glow
import stage
from stage import SHEEN_BOTTOM as BOTTOM, SHEEN_REACH as REACH, SHEEN_ROUGH as ROUGH, SHEEN_TOP as TOP

SIZE = (256, 128)               # of each half
STEEL = 0.09                    # how much of the light the metal returns head-on
ASIDE, SPREAD, SUNNY = 0.028, 0.019, 1.60      # the sun's streak: how far aside, how wide (slopes), how strong
SPACE = np.array((0.004, 0.008, 0.012), np.float32)


def surroundings(path, density=700):
    """The backdrop with the glare on it, on an even grid of slopes."""
    code = np.asarray(Image.open(path).convert("RGB"), np.float32) / 255
    light = film.decode(code) * stage.PEAK
    us = np.arange(-1.12, 1.12, 1 / density) + 0.5 / density
    vs = np.arange(0.50, -0.62, -1 / density) - 0.5 / density
    u, v = np.meshgrid(us, vs)
    x, y = stage.texel_of_uv(u, v)
    out = np.stack([map_coordinates(gaussian_filter(light[..., k], (2.0, 2.0)), [y - 0.5, x - 0.5], order=1, mode="nearest")
                    for k in range(3)], -1)
    # The steel's grain spreads the sun sideways as well. As in the mock-up its
    # streak lies a little to the right of the sun, in the gap between second
    # place and the winner.
    sun = glow.glow(u - ASIDE, v, lens=False)
    sun = np.stack([gaussian_filter(sun[..., k], (0, SPREAD * density)) for k in range(3)], -1)
    return (out + sun * SUNNY).astype(np.float32), density


def smear(light, density, rough, samples=1536):
    """Light returned along each mirror direction by level steel (GGX)."""
    right, up, ahead = (a.astype(np.float32) for a in stage.axes())
    width, height = SIZE
    u, v = np.meshgrid((np.arange(width) + 0.5) / width * 2 * REACH - REACH, TOP + (np.arange(height) + 0.5) / height * (BOTTOM - TOP))
    way = ahead + u[..., None] * right + v[..., None] * up
    way /= np.linalg.norm(way, axis=-1, keepdims=True)
    lift = np.maximum(way[..., 2], 0.004)                       # sine of the angle above the floor
    flat = way[..., :2] / np.maximum(np.linalg.norm(way[..., :2], axis=-1, keepdims=True), 1e-6)
    level = np.sqrt(1 - lift ** 2)
    alpha = rough ** 2
    k = np.arange(samples) + 0.5
    a, b = k / samples, (k * 0.6180339887498949) % 1
    out = np.zeros((height, width, 3), np.float32)
    # The eye's direction in the frame (ahead along the floor, across, up).
    eye = np.stack([-level, np.zeros_like(level), lift], -1)
    sx, sz = alpha * eye[..., 0], eye[..., 2]
    size = np.sqrt(sx ** 2 + sz ** 2)
    hx, hz = sx / size, sz / size                               # stretched eye; it has no sideways part
    blur = gaussian_filter(light, (3, 3, 0)) if rough > 0.3 else light
    for ra, rb in zip(a, b):
        # Facets as the eye sees them (visible normals of a stretched disc).
        r, turn = np.sqrt(ra), 2 * np.pi * rb
        t1, t2 = r * np.cos(turn), r * np.sin(turn)
        s = 0.5 * (1 + hz)
        t2 = (1 - s) * np.sqrt(max(1 - t1 * t1, 0)) + s * t2
        rest = np.sqrt(np.maximum(1 - t1 * t1 - t2 * t2, 0))
        # Frame round the stretched eye: across the floor, and the direction square to both.
        nx, ny, nz = t2 * hz + rest * hx, t1 * np.ones_like(hx), rest * hz - t2 * hx
        fx, fy, fz = alpha * nx, alpha * ny, np.maximum(nz, 1e-5)
        norm = np.sqrt(fx ** 2 + fy ** 2 + fz ** 2)
        fx, fy, fz = fx / norm, fy / norm, fz / norm
        dot = eye[..., 0] * fx + eye[..., 2] * fz
        lx, ly, lz = 2 * dot * fx - eye[..., 0], 2 * dot * fy, 2 * dot * fz - eye[..., 2]
        ok = (lz > 0) & (dot > 0)
        world = np.stack([flat[..., 0] * lx - flat[..., 1] * ly, flat[..., 1] * lx + flat[..., 0] * ly, lz], -1)
        far = world @ ahead
        pu, pv = world @ right / np.maximum(far, 1e-3), world @ up / np.maximum(far, 1e-3)
        seen = ok & (far > 0.05) & (np.abs(pu) < 1.12) & (pv < 0.50) & (pv > -0.60)
        ix = np.clip(((pu + 1.12) * density).astype(int), 0, light.shape[1] - 1)
        iy = np.clip(((0.50 - pv) * density).astype(int), 0, light.shape[0] - 1)
        got = np.where(seen[..., None], blur[iy, ix], SPACE)
        fresnel = STEEL + (1 - STEEL) * np.power(np.clip(1 - dot, 0, 1), 5)
        lz2 = np.maximum(lz, 1e-4)
        shadow = 2 / (1 + np.sqrt(1 + alpha ** 2 * (1 - lz2 ** 2) / lz2 ** 2))
        out += np.where(ok[..., None], got * (fresnel * shadow)[..., None], 0)
    return out / samples


def write_deep(path, picture):
    """A PNG of 16 bits a channel, linear: the dark end needs the steps."""
    height, width, _ = picture.shape
    rows = np.round(np.clip(picture, 0, 1) * 65535).astype(">u2").reshape(height, -1)
    raw = b"".join(b"\0" + row.tobytes() for row in rows)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    with open(path, "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 16, 2, 0, 0, 0))
                   + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


if __name__ == "__main__":
    around, dense = surroundings(sys.argv[1])
    halves = [smear(around, dense, r) for r in ROUGH]
    # A little smoothing takes the sampling's grain out.
    halves = [gaussian_filter(h, (1.2, 0.5, 0)) for h in halves]
    made = np.concatenate(halves, 1)
    if made.max() > 1:
        raise SystemExit(f"the reflection is brighter ({made.max():.2f}) than its picture can hold")
    write_deep(sys.argv[2], made)
    print("MJOLNIR sheen", made.shape, "brightest", [round(float(h.max()), 3) for h in halves], "middle", [round(float(np.median(h)), 4) for h in halves])
