"""The backdrop's picture: sky, nebula and stars, with the rendered planet and
ring in front of them, laid out for the texture and dithered.

    python compose_space.py <render_space.py's folder> <picture.png>

Everything is worked out as the light the screen gives off (1.0 is a white
wall at the stage's exposure) and stored as sRGB code values of a `PEAK`th of
it, so the material multiplies by PEAK.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter, map_coordinates

import film
import stage
from stage import PEAK, PLANET_AT, PLANET_EDGE, VIEWS


def smooth(x, low, high):
    t = np.clip((np.asarray(x, np.float32) - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def resampler(edges, first, last, count):
    """Weights that turn `count` even samples between `first` and `last` into
    one value for each cell of `edges`, averaging what a cell covers."""
    where = (np.asarray(edges) - first) / (last - first) * count - 0.5
    middle, half = (where[1:] + where[:-1]) / 2, np.maximum(np.abs(np.diff(where)) / 2, 0.5)
    reach = int(np.ceil(half.max() + 1))
    base = np.floor(middle).astype(int)
    offsets = np.arange(-reach, reach + 2)
    index = base[:, None] + offsets
    weight = np.clip(half[:, None] + 0.5 - np.abs(index - middle[:, None]), 0, 1)
    weight /= weight.sum(1, keepdims=True)
    inside = (middle >= 0) & (middle <= count - 1)
    return np.clip(index, 0, count - 1), weight.astype(np.float32), inside


def lay(picture, view):
    """A picture that is even in slopes, on the texture's own grid."""
    (left, right, bottom, top), _ = view
    ux, _ = stage.uv_of_texel(np.arange(stage.TEXTURE[0] + 1), 0)
    _, vy = stage.uv_of_texel(0, np.arange(stage.TEXTURE[1] + 1))
    ix, wx, okx = resampler(ux, left, right, picture.shape[1])
    iy, wy, oky = resampler(vy, top, bottom, picture.shape[0])
    rows = np.zeros((len(iy), picture.shape[1], picture.shape[2]), np.float32)
    for k in range(iy.shape[1]):
        rows += picture[iy[:, k]] * wy[:, k, None, None]
    out = np.zeros((len(iy), len(ix), picture.shape[2]), np.float32)
    for k in range(ix.shape[1]):
        out += rows[:, ix[:, k]] * wx[:, k, None]
    return out, okx[None, :] & oky[:, None]


def layer(folder, name):
    """One of the renders on the texture's grid: the dense view where there is one."""
    wide, _ = lay(np.load(folder / f"{name}_wide.npy").astype(np.float32), VIEWS["wide"])
    near, ok = lay(np.load(folder / f"{name}_near.npy").astype(np.float32), VIEWS["near"])
    return np.where(ok[..., None], near, wide)


def field(size, slope, seed):
    """A tile of noise whose strength falls with frequency to the `slope`; mean 0, deviation 1."""
    rng = np.random.default_rng(seed)
    fy, fx = np.fft.fftfreq(size)[:, None], np.fft.rfftfreq(size)[None, :]
    f = np.hypot(fy, fx)
    f[0, 0] = 1
    wave = np.fft.rfft2(rng.standard_normal((size, size)).astype(np.float32)) * f ** -slope
    wave[0, 0] = 0
    tile = np.fft.irfft2(wave, s=(size, size)).astype(np.float32)
    return (tile - tile.mean()) / tile.std()


def look(tile, u, v, scale):
    """The tile looked up at slopes, `scale` tiles to the unit."""
    n = len(tile)
    return map_coordinates(tile, [(v * scale * n) % n, (u * scale * n) % n], order=1, mode="grid-wrap")


def puffs(size, first, octaves, gain, seed):
    """A tile of rounded lumps with dark creases between them, as billowing
    cloud has: octaves of smooth noise, each folded at zero. Mean 0, deviation 1."""
    rng = np.random.default_rng(seed)
    f = np.hypot(np.fft.fftfreq(size)[:, None], np.fft.rfftfreq(size)[None, :]) * size
    out = np.zeros((size, size), np.float32)
    for k in range(octaves):
        low = first * 2 ** k
        wave = np.fft.rfft2(rng.standard_normal((size, size)).astype(np.float32)) * np.exp(-((f - low * 1.4) / (low * 0.45)) ** 2)
        layer_ = np.fft.irfft2(wave, s=(size, size))
        out += np.abs(layer_ / layer_.std()).astype(np.float32) * gain ** k
    return (out - out.mean()) / out.std()


# Where the nebula's clouds lie, after the mock-up's: the middle (its pixels),
# half the length and half the thickness, how far its line falls to the right
# (degrees), and how dense it is.
CLOUDS = ((1236, 254, 28, 15, 6, 0.80), (1272, 260, 34, 21, 10, 0.92), (1300, 266, 34, 26, 14, 1.0), (1336, 282, 40, 29, 20, 0.95),
          (1392, 304, 62, 38, 22, 0.80), (1470, 338, 90, 48, 24, 0.62), (1590, 392, 130, 64, 24, 0.46),
          (1204, 240, 36, 20, 4, 0.55), (1183, 190, 17, 32, -14, 0.72), (1155, 170, 17, 25, 18, 0.66), (1150, 212, 34, 19, 6, 0.66),
          (1120, 234, 44, 15, 2, 0.60), (1060, 242, 60, 15, 2, 0.24), (1172, 138, 26, 24, 0, 0.26))


def nebula(u, v):
    """A bank of pale, lumpy dust to the right of the picture and a breath of blue behind it all."""
    slow, mild = field(1024, 1.9, 5), field(2048, 1.62, 7)
    # What bends the clouds is smooth: rough noise would comb them into hair.
    drift, lumps = field(512, 3.0, 6), puffs(2048, 9, 7, 0.46, 15)
    big = look(slow, u, v, 0.8)
    push_u, push_v = (look(drift, u + k * 0.37, v + k * 0.61, 1.3) * 0.013 for k in range(2))
    push_u, push_v = push_u - push_u[abs(u - 0.41) < 0.08].mean(), push_v - push_v[abs(u - 0.41) < 0.08].mean()
    x, y = u + push_u, v + push_v

    empty = np.ones_like(u)
    for px, py, long, thick, fall, weight in CLOUDS:
        cu, cv = stage.uv_of_pixel(px, py)
        turn = np.radians(-fall)
        along = ((x - cu) * np.cos(turn) + (y - cv) * np.sin(turn)) / (long / stage.SHOT_SCALE)
        over = ((y - cv) * np.cos(turn) - (x - cu) * np.sin(turn)) / (thick / stage.SHOT_SCALE)
        empty *= 1 - weight * np.exp(-0.62 * (along ** 2 + over ** 2))
    body = 1 - empty

    def dust(x, y):
        # Past the edge of a 16:9 picture the bank thins out into wisps: lumps
        # that far apart would look like tufts of wool.
        thin = smooth(u, 0.44, 0.60)
        rough = (0.46 - 0.36 * thin) * look(lumps, x, y, 1.15) + (0.90 + 0.25 * thin) * look(mild, x + 0.31, y + 0.12, 1.5)
        return smooth(body * 1.72 + rough * 0.43 * smooth(body, 0.0, 0.40), 0.34 - 0.30 * thin, 2.40)
    dense = dust(x, y)
    # Lit from the upper left, where the sun is: a lump is dimmer behind another.
    lit = np.clip(1.0 + 1.1 * (dense - gaussian_filter(dust(x - 0.0045, y + 0.0055), 1.0)), 0.55, 1.5)
    pale, core = np.array((0.110, 0.150, 0.180), np.float32), np.array((0.205, 0.252, 0.285), np.float32)
    blue = np.array((0.014, 0.031, 0.046), np.float32)
    out = (dense * lit)[..., None] * (pale + (core - pale) * (dense ** 1.6)[..., None])
    haze = smooth(0.7 * look(mild, x + 0.53, y + 0.41, 0.9) + 0.4 * big, -1.6, 2.2)
    out += (np.clip(gaussian_filter(body, 6.0), 0, 1) * (0.35 + 0.65 * haze))[..., None] * np.array((0.034, 0.050, 0.060), np.float32)
    # Thin blue everywhere, strongest towards the middle right.
    wash = np.exp(-(((u - 0.18) / 0.55) ** 2 + ((v - 0.0) / 0.42) ** 2))
    out += (wash * (0.15 + 0.85 * haze))[..., None] * blue * 0.42
    # Low in the sky it gathers to a haze, which the figures' legs and the
    # deck's far edge stand out against.
    low = smooth(-v, 0.00, 0.14) * smooth(u, -0.17, -0.05) * (1 - smooth(u, 0.24, 0.56))
    out += (low * (0.40 + 0.80 * haze))[..., None] * blue * 1.05
    return out


def stars(shape):
    """Sharp points of varied brightness, drawn on the texture's own texels."""
    rng = np.random.default_rng(117)
    height, width = shape
    out = np.zeros((height, width, 3), np.float32)
    per_unit = 3300.0
    # None below -0.2, where the deck stands and the texture is too coarse for them.
    left, right, top, lowest = -1.12, 1.12, 0.50, -0.198

    def draw(u, v, light, colour, size=0.62):
        if v < lowest:
            return
        x, y = stage.texel_of_uv(u, v)
        sx = np.interp(u, [-1.12, -0.66, -0.659, -0.485, -0.484, 0.484, 0.485, 0.659, 0.66, 1.12],
                       [617, 617, 1577, 1577, 3068, 3068, 1577, 1577, 617, 617]) / per_unit
        sy = np.interp(-v, [-0.5, -0.3, -0.299, 0.2, 0.201, 0.62], [1180, 1180, 3304, 3304, 381, 381]) / per_unit
        # Where the texels are wide, a star is as big as one of them both ways
        # and sits on its middle: round in the picture, if softer than elsewhere.
        radius = max(size, 0.42 / sx, 0.42 / sy)
        wx, wy = radius * sx, radius * sy
        if wx < 0.5:
            x, wx = np.floor(x) + 0.5, 0.30
        if wy < 0.5:
            y, wy = np.floor(y) + 0.5, 0.30
        reach = int(np.ceil(4 * max(size, wx, wy) + 1))
        x0, y0 = int(np.floor(x)), int(np.floor(y))
        xs, ys = np.arange(x0 - reach, x0 + reach + 1), np.arange(y0 - reach, y0 + reach + 1)
        ok_x, ok_y = (xs >= 0) & (xs < width), (ys >= 0) & (ys < height)
        gx = np.exp(-((xs + 0.5 - x) / wx) ** 2 / 2)[ok_x]
        gy = np.exp(-((ys + 0.5 - y) / wy) ** 2 / 2)[ok_y]
        # A star that has to be bigger is dimmer for it, though not by all of
        # that: the faint ones would be gone, and the sky's sides empty.
        gain = (size / radius) ** 2
        out[np.ix_(ys[ok_y], xs[ok_x])] += (gy[:, None] * gx[None, :] * light * max(gain, 0.35))[..., None] * colour

    def tint(warm):
        return np.array((1.0 + 0.22 * warm, 1.0 + 0.02 * warm, 1.0 - 0.32 * warm), np.float32) * (0.92, 1.0, 1.08)

    # Dust: far more faint ones than bright, gathered a little along the nebula's line.
    count = int(4200 * (right - left) * (top - lowest))
    u, v = rng.uniform(left, right, count), rng.uniform(lowest, top, count)
    light = 0.022 * rng.pareto(1.25, count) + 0.018
    for k in range(count):
        draw(u[k], v[k], min(light[k], 0.9), tint(rng.normal(0, 0.5)), 0.80 + 0.50 * min(light[k], 0.9))
    # The bank's own dust of stars, thickest where it is.
    for px, py, long, thick, fall, weight in CLOUDS:
        count = int(1.6 * weight * long * thick / 10)
        along, over = rng.normal(0, 0.95, count) * long, rng.normal(0, 0.95, count) * thick
        turn = np.radians(fall)
        su, sv = stage.uv_of_pixel(px + along * np.cos(turn) - over * np.sin(turn), py + along * np.sin(turn) + over * np.cos(turn))
        light = 0.014 + 0.014 * rng.pareto(1.5, count)
        for k in range(count):
            draw(su[k], sv[k], min(light[k], 0.6), tint(rng.normal(0.15, 0.5)), 0.7)
    # The few the eye finds first, where the mock-up has them.
    for x, y, light, warm, size in ((1155, 60, 7.0, 0.55, 1.35), (590, 13, 1.6, 0.0, 0.85), (983, 240, 1.7, 0.9, 0.85),
                                    (775, 172, 1.1, 0.0, 0.8), (760, 172, 0.7, 0.2, 0.7), (910, 246, 0.9, 0.2, 0.75),
                                    (1232, 118, 0.9, -0.4, 0.75), (870, 330, 0.8, -0.2, 0.7), (1012, 318, 0.6, 0.5, 0.7),
                                    (706, 34, 0.8, -0.3, 0.7), (1320, 412, 0.8, 0.3, 0.7), (948, 470, 0.7, 0.0, 0.7)):
        su, sv = stage.uv_of_pixel(x, y)
        draw(float(su), float(sv), light, tint(warm), size)
        if light > 1.5:
            draw(float(su), float(sv), light * 0.012, np.array((0.75, 0.95, 1.2), np.float32), size * 6.5)
    return out


def compose(folder):
    x, y = np.meshgrid(np.arange(stage.TEXTURE[0]) + 0.5, np.arange(stage.TEXTURE[1]) + 0.5)
    u, v = stage.uv_of_texel(x, y)
    u, v = u.astype(np.float32), v.astype(np.float32)
    planet, ring = layer(folder, "planet"), layer(folder, "ring")

    sun = np.array(stage.SUN)
    off = np.hypot(u - sun[0], v - sun[1])
    base = np.array((0.0050, 0.0105, 0.0160), np.float32)       # the planet's night side
    sky = np.broadcast_to(np.array((0.0112, 0.0195, 0.0245), np.float32), (*u.shape, 3)) * (0.80 + 0.25 * smooth(u, -0.9, 0.4))[..., None]
    sky = sky + nebula(u, v)

    # How far each line of sight passes from the planet's edge, in planet radii.
    ray = np.stack([u, v, np.ones_like(u)], -1)
    ray /= np.linalg.norm(ray, axis=-1, keepdims=True)
    centre = np.array((*PLANET_AT, 1.0))
    centre /= np.linalg.norm(centre)
    angle = np.degrees(np.arccos(np.clip(ray @ centre.astype(np.float32), -1, 1)))
    rise = (angle - PLANET_EDGE) / PLANET_EDGE
    # Which way round the disc, as seen from its centre: 1 towards the sun.
    du, dv = u - PLANET_AT[0], v - PLANET_AT[1]
    su, sv = sun - np.array(PLANET_AT)
    facing = (du * su + dv * sv) / np.maximum(np.hypot(du, dv) * np.hypot(su, sv), 1e-6)
    lit = smooth(facing, 0.30, 1.0) * (0.35 + 0.65 * np.exp(-off / 0.30))
    near_sun = np.exp(-off / 0.075) * 2.6 + np.exp(-off / 0.22) * 1.1

    # The weather's light: the render's, but sinking into the dark within a
    # short way of the edge, so that the sun, the ring and the brand's text
    # have a quiet planet behind them.
    inside = np.clip(1 + rise, 0, 1)
    planet[..., :3] *= (0.045 + 0.62 * np.exp(-(1 - inside) / 0.105) * smooth(facing, -0.35, 0.75))[..., None]

    air_blue = np.array((0.22, 0.52, 1.0), np.float32)
    air_pale = np.array((0.72, 0.88, 1.0), np.float32)
    # Looking down through the air: more of it towards the edge.
    veil = np.exp(np.minimum(rise, 0) / 0.045) * lit * (0.10 + 0.10 * near_sun)
    line = np.exp(-(np.abs(rise + 0.0012) / 0.0036) ** 1.5) * lit * (0.42 + 1.25 * near_sun)
    above = np.where(rise > 0, np.exp(-np.maximum(rise, 0) / 0.0075), 0) * lit * (0.24 + 0.45 * near_sun)
    far = np.where(rise > 0, np.exp(-np.maximum(rise, 0) / 0.032), 0) * lit * (0.022 + 0.05 * near_sun)

    points = stars(u.shape)
    picture = sky + points * np.clip(1 - 3.0 * far - 2.0 * above, 0, 1)[..., None]

    # The ring's lower end sinks into the planet's shadow and is gone where it
    # meets the disc, whose edge it would otherwise follow as a dark strip. Its
    # far end sinks into the haze of distance, and past its turn, on the way
    # back to us, only a thin line of it is left before that goes too.
    turn_u, turn_v = stage.uv_of_pixel(np.array((1150, 1186)), np.array((66, 134)))
    back = smooth(u, *turn_u) * (1 - smooth(v, turn_v[1], turn_v[0]))
    there = ring[..., 3] * (1 - back) * (1 - 0.55 * smooth(u, 0.12, 0.34)) * smooth(u, -0.215, -0.150)
    shade = smooth(u, -0.185, -0.105) * (1.0 - 0.76 * smooth(u, 0.00, 0.29))
    ring_light = ring[..., :3] / np.maximum(ring[..., 3:], 1e-3) * (there * shade)[..., None]
    grey = ring_light.mean(-1, keepdims=True)
    ring_light = (grey + (ring_light - grey) * 0.80) * np.array((0.90, 0.96, 1.03), np.float32)
    spread = gaussian_filter(there * shade, 9) * 0.050 + gaussian_filter(there * shade, 3) * 0.050
    picture = picture * (1 - there[..., None]) + ring_light * 0.88 + spread[..., None] * air_blue
    picture = picture * (1 - planet[..., 3:]) + planet[..., :3] * np.array((0.62, 0.72, 0.80), np.float32)
    body = planet[..., 3]
    picture += (veil * body)[..., None] * (air_blue * 0.55 + air_pale * 0.45)
    # Its night side is not black: a little of the sun's light gets round to
    # it, and the weather shows there as shapes of dark grey.
    weather = look(field(1024, 1.75, 21), u * 1.2, v, 1.3)
    night = (0.85 + 1.6 * np.exp(-off / 0.15)) * (0.62 + 0.76 * smooth(weather, -1.6, 2.2))
    picture += (night * body)[..., None] * base
    picture += (above * (1 - body) + far * (1 - body))[..., None] * air_blue
    picture += line[..., None] * air_pale
    return picture


def encode(picture):
    """Code values with triangular noise of one step, so that dark gradients do
    not show as bands once the game's film curve has spread them."""
    rng = np.random.default_rng(9)
    code = film.encode(np.clip(picture / PEAK, 0, 1)) * 255
    noise = rng.random(code.shape, np.float32) + rng.random(code.shape, np.float32) - 1
    return np.clip(np.round(code + noise * 0.75), 0, 255).astype(np.uint8)


if __name__ == "__main__":
    made = compose(Path(sys.argv[1]))
    Image.fromarray(encode(made)).save(sys.argv[2], optimize=True)
    print("MJOLNIR backdrop", sys.argv[2], made.shape, "brightest", float(made.max()))
