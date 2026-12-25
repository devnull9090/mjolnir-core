"""sRGB code values and light, and roughly how the game's screen shows a scene's light.

`encode` and `decode` are the sRGB curve. `shown` is for judging the podium's
pictures outside the engine: the stage's materials put out scene light, and
the game's film curve crushes its dark values and rolls off its bright ones.
Krzysztof Narkowicz's short curve does nearly the same ("ACES Filmic Tone
Mapping Curve", 2016, free under CC0 or MIT,
https://knarkowicz.wordpress.com/2016/01/06/aces-filmic-tone-mapping-curve/).
With EXPOSURE on the light a preview comes close to the game's picture. It is
no measure of exact colours.
"""
import numpy as np

EXPOSURE = 0.72


def encode(linear):
    """Linear to sRGB code values, 0 to 1."""
    c = np.clip(linear, 0, 1)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 1e-9) ** (1 / 2.4) - 0.055)


def decode(code):
    c = np.asarray(code, np.float32)
    return np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)


def shown(light):
    """Exposed scene light as sRGB code values, 0 to 1."""
    x = np.maximum(light, 0) * EXPOSURE
    return encode(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14))
