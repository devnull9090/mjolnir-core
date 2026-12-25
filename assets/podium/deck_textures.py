"""The deck's steel: one repeating piece, 3 m square, drawn from noise and scratches.

    python deck_textures.py <out folder>

T_MJPodiumDeckNormal   surface normals (green down, as Unreal wants), eight times
                       as steep as the steel is: the plates are so flat that
                       eight bits would round their relief away. The material
                       divides by RELIEF again.
T_MJPodiumDeckMask     red: roughness; green: how light the metal is, 0.5 for
                       the plate's own shade; blue: where wear bites first
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import gaussian_filter

SIZE = 2048
CM = SIZE / 300.0               # texels to the centimetre
RELIEF = 8.0


def noise(slope, seed, low=0.0, high=0.5):
    """Repeating noise: strength falls with frequency to the `slope`, kept
    between two frequencies (cycles per texel). Mean 0, deviation 1."""
    rng = np.random.default_rng(seed)
    fy, fx = np.fft.fftfreq(SIZE)[:, None], np.fft.rfftfreq(SIZE)[None, :]
    f = np.hypot(fy, fx)
    f[0, 0] = 1
    wave = np.fft.rfft2(rng.standard_normal((SIZE, SIZE))) * f ** -slope * np.exp(-(f / high) ** 4) * (1 - np.exp(-(f / max(low, 1e-6)) ** 2))
    wave[0, 0] = 0
    out = np.fft.irfft2(wave, s=(SIZE, SIZE))
    return ((out - out.mean()) / out.std()).astype(np.float32)


def smooth(x, low, high):
    t = np.clip((x - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def strokes(marks):
    """Fine lines drawn four times too large and reduced, wrapping at the
    edges. Each mark: a list of points (texels), width (texels) and strength."""
    big = 2
    sheet = Image.new("L", (SIZE * big, SIZE * big), 0)
    pen = ImageDraw.Draw(sheet)
    for points, width, strength in marks:
        points = np.asarray(points)
        for ox in (-SIZE, 0, SIZE):
            for oy in (-SIZE, 0, SIZE):
                moved = (points + (ox, oy)) * big
                if moved[:, 0].max() < 0 or moved[:, 1].max() < 0 or moved[:, 0].min() > SIZE * big or moved[:, 1].min() > SIZE * big:
                    continue
                pen.line([tuple(p) for p in moved], fill=int(255 * strength), width=max(1, round(width * big)))
    small = sheet.resize((SIZE, SIZE), Image.BOX)
    return np.asarray(small, np.float32) / 255


def scratches(rng, count, length, width, strength, bend=0.02, way=None, spread=0.35):
    marks = []
    for _ in range(count):
        at = rng.uniform(0, SIZE, 2)
        angle = rng.uniform(0, 2 * np.pi) if way is None else rng.normal(way, spread)
        long = CM * rng.uniform(*length)
        steps = 7
        points, turn = [at], rng.normal(0, bend)
        for _ in range(steps):
            angle += turn
            points.append(points[-1] + np.array((np.cos(angle), np.sin(angle))) * long / steps)
        marks.append((points, rng.uniform(*width), rng.uniform(*strength)))
    return marks


def scuffs(rng, groups):
    """Places where something was dragged: a bundle of near-parallel lines."""
    marks = []
    for _ in range(groups):
        at, way = rng.uniform(0, SIZE, 2), rng.uniform(0, 2 * np.pi)
        long, wide = CM * rng.uniform(8, 45), CM * rng.uniform(1.0, 5.0)
        along, across = np.array((np.cos(way), np.sin(way))), np.array((-np.sin(way), np.cos(way)))
        for _ in range(int(rng.integers(7, 26))):
            start = at + across * rng.normal(0, wide) + along * rng.normal(0, long * 0.18)
            reach = long * rng.uniform(0.3, 1.0)
            marks.append(([start, start + along * reach + across * rng.normal(0, 3)], rng.uniform(0.5, 1.1), rng.uniform(0.25, 0.8)))
    return marks


def main(folder):
    rng = np.random.default_rng(62)
    broad = noise(1.7, 1, 0, 0.02)              # patches of a hand's width and more
    blots = noise(1.35, 2, 0, 0.08)
    cloudy = noise(1.1, 3, 0.002, 0.25)
    grain = noise(0.35, 4, 0.03, 0.40)
    dents = noise(1.9, 5, 0.0015, 0.012)
    streaky = gaussian_filter(noise(0.4, 6, 0.004, 0.3), (0.8, 26), mode="wrap")
    streaky /= streaky.std()

    fine = strokes(scratches(rng, 900, (4, 40), (0.5, 0.9), (0.15, 0.6)) + scratches(rng, 500, (10, 70), (0.5, 0.8), (0.15, 0.5), way=0.05))
    deep = strokes(scratches(rng, 60, (8, 50), (1.0, 1.9), (0.5, 1.0), bend=0.05))
    rubbed = strokes(scuffs(rng, 46))
    pits = np.clip(noise(0.2, 7, 0.02, 0.18) - 3.05, 0, 1.2)
    pits = gaussian_filter(pits, 0.9, mode="wrap") * 2.2

    # Millimetres of relief.
    height = dents * 0.30 + blots * 0.030 + cloudy * 0.013 + grain * 0.0060 + streaky * 0.0035
    height -= gaussian_filter(fine, 0.5, mode="wrap") * 0.050 + gaussian_filter(deep, 0.7, mode="wrap") * 0.13
    height -= gaussian_filter(rubbed, 0.5, mode="wrap") * 0.040 + pits * 0.10
    texel = 10 / CM                             # millimetres
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) / (2 * texel)
    dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) / (2 * texel)
    normal = np.stack([-dx * RELIEF, -dy * RELIEF, np.ones_like(dx)], -1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    print("slope: middle", float(np.median(np.hypot(dx, dy))), "steepest", float(np.percentile(np.hypot(dx, dy), 99.9)))

    # A damp film lies in patches; dust and foot-dulled steel between them.
    damp = smooth(broad * 0.75 + blots * 0.45 + cloudy * 0.15, 0.10, 1.30)
    dusty = smooth(-broad * 0.6 + cloudy * 0.55 + blots * 0.35, 0.2, 1.9)
    rough = 0.40 + 0.040 * cloudy + 0.018 * grain + 0.022 * streaky - 0.19 * damp + 0.13 * dusty
    rough += rubbed * 0.12 + fine * 0.10 + deep * 0.14 + pits * 0.15
    rough = np.clip(rough, 0.13, 0.80)
    light = 0.50 + 0.035 * cloudy + 0.020 * grain + 0.030 * streaky + 0.055 * blots - 0.10 * damp + 0.12 * dusty
    light += fine * 0.10 + deep * 0.22 + rubbed * 0.10 - pits * 0.2
    light = np.clip(light, 0.08, 1.0)
    bite = np.clip(0.5 + 0.16 * cloudy + 0.10 * grain + 0.12 * blots + deep * 0.3, 0, 1)

    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    # Unreal reads green as pointing down the picture, which is how rows run here.
    code = normal * 0.5 + 0.5
    Image.fromarray(np.round(code * 255).astype(np.uint8)).save(folder / "T_MJPodiumDeckNormal.png", optimize=True)
    mask = np.stack([rough, light, bite], -1)
    Image.fromarray(np.round(mask * 255).astype(np.uint8)).save(folder / "T_MJPodiumDeckMask.png", optimize=True)
    print("MJOLNIR deck steel: roughness", [round(float(np.percentile(rough, q)), 3) for q in (5, 50, 95)])


if __name__ == "__main__":
    main(sys.argv[1])
