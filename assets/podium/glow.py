"""The sun's glare and its long horizontal flare, as light added to the picture.

`glow` is the same arithmetic as the material M_MJPodiumGlow (its HLSL is in
unreal/MJOLNIRMaterials/Scripts/build_podium_stage.py), so that the previews
made here show what the game does. Keep the two in step.
"""
import numpy as np

import stage


def _step(x, low, high):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def glow(u, v, lens=True):
    """The light at these slopes. Without `lens` it is what the floor mirrors:
    the sun and its glare, the same on both sides of it, and no flare, which is
    made inside a camera."""
    x, y = np.asarray(u, np.float32) - stage.SUN[0], np.asarray(v, np.float32) - stage.SUN[1]
    r = np.sqrt(x * x + y * y)
    # Faint rays, more of them than the eye counts, none as long as its neighbour.
    a = np.arctan2(y, x)
    rays = (np.sin(a * 9 + 0.6) * np.sin(a * 14 + 2.1) + 0.8 * np.sin(a * 31 + 1.0) * np.sin(a * 5 + 4.0)
            + 0.7 * np.sin(a * 53 + 2.7) * np.sin(a * 21 + 0.3))
    rays = 1 + 0.045 * rays * np.clip(r / 0.03, 0, 1) * np.exp(-r / 0.35)
    fade = np.exp(-(r / 0.36) ** 2)
    core = 14.0 * np.exp(-(r / 0.0085) ** 2)
    glare = 0.0027 * rays / (np.power(x * x + 1.2 * y * y, 0.86) + 0.00036) * fade
    if lens:
        # The planet is dark against the sky beside it: on its face the glare
        # is less than half as strong, but for the heart of it.
        middle, edge = stage.planet()
        way = np.stack([np.ones_like(x), x + stage.SUN[0], y + stage.SUN[1]], -1)
        inside = edge - np.arccos(np.clip(way @ middle / np.linalg.norm(way, axis=-1), -1, 1))
        t = np.clip((inside - 0.004) / 0.026, 0, 1)
        glare = glare * (1 - 0.55 * t * t * (3 - 2 * t) * (1 - np.exp(-(r / 0.030) ** 2)))
    white, pale, blue = (np.array(c, np.float32) for c in ((1.0, 0.98, 0.94), (0.58, 1.0, 1.50), (0.50, 0.97, 1.42)))
    if not lens:
        return core[..., None] * white + glare[..., None] * pale
    # The flare a wide lens draws through a bright light: a flat, even bar
    # across the picture with soft edges, a fierce short streak through the sun,
    # and thinner ones that begin and end along the bar.
    wide = np.abs(x)
    even = np.exp(-(np.abs(y) / 0.0128) ** 3)
    bar = even * (0.18 * np.exp(-wide / 0.055) + np.where(x > 0, 0.064 * np.exp(-(wide / 0.47) ** 4), 0.105 * np.exp(-wide / 0.19)))
    middle = np.exp(-(y / 0.0042) ** 4) * np.where(x > 0, 0.0, 0.032 * np.exp(-wide / 0.60) * np.clip(wide / 0.06, 0, 1))
    streak = np.exp(-(y / 0.0020) ** 2) * (1.50 * np.exp(-(wide / 0.052) ** 4)
                                          + 0.19 * _step(x, 0.0, 0.05) * (1 - _step(x, 0.235, 0.335)))
    low = np.exp(-((y + 0.0096) / 0.0021) ** 2) * 0.036 * _step(x, 0.27, 0.35) * (1 - _step(x, 0.50, 0.66))
    high = np.exp(-((y - 0.0050) / 0.0011) ** 2) * (0.055 * np.exp(-((x + 0.055) / 0.050) ** 2) + 0.030 * np.exp(-((x - 0.31) / 0.055) ** 2))
    return core[..., None] * white + glare[..., None] * pale + (bar + middle + streak + low + high)[..., None] * blue
