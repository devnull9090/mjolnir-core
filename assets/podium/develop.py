"""Scene light from preview.py as a picture, with bloom and roughly the game's film curve.

    python develop.py <in.npy> <out.png> [--beside <picture>] [--exposure 1.0]
"""
import sys

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter

import film


def bloom(light, strength=0.2):
    """A share of the light spread wide, at sizes that follow the picture's width."""
    width = light.shape[1]
    out = np.zeros_like(light)
    for size, share in ((0.0012, 0.35), (0.004, 0.14), (0.010, 0.12), (0.026, 0.10), (0.060, 0.07)):
        sigma = size * width
        out += share * np.stack([gaussian_filter(np.minimum(light[..., k], 30), sigma) for k in range(3)], -1)
    return light + out * strength


if __name__ == "__main__":
    given = sys.argv[1:]
    light = np.load(given[0])
    exposure = float(given[given.index("--exposure") + 1]) if "--exposure" in given else 1.0
    code = film.shown(bloom(light * exposure))
    rng = np.random.default_rng(1)
    code = np.clip(code * 255 + rng.random(code.shape) - 0.5, 0, 255)
    made = Image.fromarray(np.round(code).astype(np.uint8))
    if "--beside" in given:
        other = Image.open(given[given.index("--beside") + 1]).convert("RGB").resize(made.size, Image.LANCZOS)
        both = Image.new("RGB", (made.width, made.height * 2 + 8))
        both.paste(other, (0, 0))
        both.paste(made, (0, made.height + 8))
        made = both
    made.save(given[1])
