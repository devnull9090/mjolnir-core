"""Draw the art of the victory podium's overlay (WBP_MJOLNIRPodium): the gold
and black brand panel, the title's bracket frame, the nameplates and the soft
dark backings the words stand on.

    python tools/ue/draw_podium_art.py [--sheet out/podium-art.png]

Writes PNGs to unreal/MJOLNIRMaterials/Art/Podium/. The UI builder
(Scripts/build_mjolnir_ui.py, build_podium) imports them with mips as
T_MJPodiumUI_<Name> into /Game/MJOLNIR/UI/PodiumUI, in chunk 984 with the
screens. All of it is drawn here, except the emblem and the picture a player
without an avatar gets, which are cut from the hub's own logo.

Every piece is laid out in the units of the overlay's design, 2560 x 1440, and
drawn UNIT pixels to a unit, so that it stays sharp at 4K. A piece's rectangle
here is the one PODIUM_PICTURES and PODIUM_PLATE_PICTURES give it in the
builder: change both together. Sides are powers of two, because Unreal makes
no mips for others.

What a team colours (Frame, Chip, PlateArt, Line) is white everywhere, with
the drawing in its alpha: a tint then gives the pure colour, and neither mips
nor filtering can leave a dark rim round it. FrameHot and LineHot lie over two
of them untinted, so that a line burns white at its core in any colour.
"""
from __future__ import annotations

import argparse
import random
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "unreal/MJOLNIRMaterials/Art/Podium"
LOGO = ROOT / "hub/public/logo-transparent.png"

UNIT = 2    # pixels of a finished picture to a unit of the design
FINE = 4    # times that while drawing: the reduction smooths the edges

GOLD = ((0.0, (255, 243, 190)), (0.30, (242, 202, 106)), (0.68, (206, 156, 62)), (1.0, (134, 92, 34)))
GOLD_LINE = ((0.0, (150, 108, 44)), (0.22, (222, 176, 82)), (0.62, (255, 230, 150)), (1.0, (250, 214, 122)))


class Sheet:
    """A picture of the design's rectangle (left, top, width, height)."""

    def __init__(self, left, top, width, height, unit=UNIT):
        self.left, self.top, self.width, self.height, self.unit = left, top, width, height, unit
        self.size = (round(width * unit), round(height * unit))

    def _draw(self, fn):
        fine = self.unit * FINE
        big = Image.new("L", (self.size[0] * FINE, self.size[1] * FINE))
        fn(ImageDraw.Draw(big), lambda points: [((x - self.left) * fine, (y - self.top) * fine) for x, y in points], fine)
        return big.reduce(FINE)

    def shape(self, *polygons):
        """A mask with these polygons filled."""
        def fn(draw, at, _):
            for points in polygons:
                draw.polygon(at(points), fill=255)
        return self._draw(fn)

    def box(self, x0, y0, x1, y1):
        return self.shape(((x0, y0), (x1, y0), (x1, y1), (x0, y1)))

    def stroke(self, width, *paths):
        """A mask with these open paths drawn `width` units thick."""
        def fn(draw, at, fine):
            for points in paths:
                draw.line(at(points), fill=255, width=max(1, round(width * fine)), joint="curve")
        return self._draw(fn)

    def ramp(self, stops, down=False, start=None, end=None):
        """A picture that runs through `stops` ((place 0..1, value), ...) from
        `start` to `end` in units, left to right or `down`. Values are levels
        (a mask) or colours."""
        length = self.size[1 if down else 0]
        origin = self.top if down else self.left
        start = origin if start is None else start
        end = origin + (self.height if down else self.width) if end is None else end
        colour = isinstance(stops[0][1], tuple)
        strip = Image.new("RGB" if colour else "L", (1, length) if down else (length, 1))
        for i in range(length):
            t = (origin + (i + 0.5) / self.unit - start) / (end - start)
            strip.putpixel((0, i) if down else (i, 0), between(stops, t))
        return strip.resize(self.size, Image.Resampling.NEAREST)

    def blur(self, mask, units):
        return mask.filter(ImageFilter.GaussianBlur(units * self.unit))


def between(stops, t):
    """The value at `t` on a run of (place, value) stops."""
    if t <= stops[0][0]:
        return stops[0][1]
    for (a, x), (b, y) in zip(stops, stops[1:]):
        if t <= b:
            f = (t - a) / (b - a)
            if isinstance(x, tuple):
                return tuple(round(p + (q - p) * f) for p, q in zip(x, y))
            return round(x + (y - x) * f)
    return stops[-1][1]


def dim(mask, level):
    """The mask at `level` (0..1) of its strength; above 1 it saturates."""
    return mask.point(lambda v: min(255, round(v * level)))


def add(*masks):
    """Masks laid over each other as light: never past full."""
    out = masks[0]
    for mask in masks[1:]:
        out = ImageChops.screen(out, mask)
    return out


def inside(mask, area):
    return ImageChops.multiply(mask, area)


def white(alpha):
    """The mask as white ink, for the widget to tint."""
    full = Image.new("L", alpha.size, 255)
    return Image.merge("RGBA", (full, full, full, alpha))


def lay(base, colour, mask):
    """`colour`, one colour or a picture, laid on `base` through `mask`."""
    layer = colour if isinstance(colour, Image.Image) else Image.new("RGB", base.size, colour)
    layer = layer.convert("RGBA")
    layer.putalpha(mask)
    return Image.alpha_composite(base, layer)


# The emblem ------------------------------------------------------------------

def logo():
    """The hub's logo with a clean edge: its colours, opaque, and its alpha.
    It was cut from a light ground and kept a pixel of that all round, and a
    texture's filter and mips mix colour and alpha each on its own, so a dark
    screen showed light specks along the outline. Here the outline's own ink
    runs on under the soft edge and past it."""
    art = Image.open(LOGO).convert("RGBA")
    alpha = art.getchannel("A")
    art.putalpha(alpha.point(lambda a: 255 if a >= 128 else 0).filter(ImageFilter.MinFilter(5)))
    ink = Image.new("RGBA", art.size, (0, 0, 0, 255))
    for reach in (24, 6, 2):
        ink.alpha_composite(art.convert("RGBa").filter(ImageFilter.GaussianBlur(reach)).convert("RGBA"))
    ink.alpha_composite(art)
    return ink.convert("RGB"), alpha


def emblem():
    """The MJOLNIR CORE emblem, filling its picture, at twice the size
    tools/ue/brand_logo.py makes for the menus: it is 384 pixels tall at 4K."""
    ink, alpha = logo()
    left, top, right, bottom = alpha.point(lambda a: 255 if a >= 24 else 0).getbbox()
    side = round(max(right - left, bottom - top) / 0.99)
    left, top = (left + right - side) // 2, (top + bottom - side) // 2
    square, size = (left, top, left + side, top + side), (256 * UNIT, 256 * UNIT)
    picture = ink.crop(square).resize(size, Image.Resampling.LANCZOS)
    picture.putalpha(alpha.crop(square).resize(size, Image.Resampling.LANCZOS))
    return picture


def avatar():
    """A player without a hub avatar: the emblem's own Spartan, head and
    shoulders."""
    ink, alpha = logo()
    ground = Image.new("RGB", ink.size, (9, 13, 20))
    ground.paste(ink, (0, 0), alpha)
    return ground.crop((332, 128, 692, 488)).resize((256, 256), Image.Resampling.LANCZOS).convert("RGBA")


# The brand panel, top left ---------------------------------------------------

def brand_panel():
    """Gold bars and black panels behind the emblem and the brand's words.
    The bars and the main panel run off the left edge of the design."""
    s = Sheet(0, 62, 1024, 256)
    bar = ((-9, 123), (457, 123), (471, 133), (-9, 133))
    body = ((-9, 138), (758, 138), (702, 230.5), (-9, 230.5))
    slash = ((768, 138), (781, 138), (725, 230.5), (712, 230.5))
    low_bar = ((-9, 236), (190, 236), (190, 246), (-9, 246))
    strip = ((170, 236), (592, 236), (572, 269), (170, 269))
    strip_slash = ((608, 236), (620.5, 236), (600.5, 269), (588, 269))

    img = Image.new("RGBA", s.size, (0, 0, 0, 0))
    solid = s.shape(bar, body, slash, low_bar, strip, strip_slash)
    # A soft dark edge holds the panel off a bright sky.
    img = lay(img, (0, 3, 9), dim(s.blur(solid, 9), 0.62))
    # The emblem's warm light on what is round it, gone before the picture's
    # own edges, which would cut it square.
    glow = s.blur(s.shape(((192, 104), (276, 148), (276, 242), (192, 286), (108, 242), (108, 148))), 20)
    glow = inside(glow, s.ramp(((0.0, 0), (0.17, 255), (0.83, 255), (1.0, 0)), down=True))
    img = lay(img, (214, 158, 58), dim(glow, 0.34))

    # The main panel: near black, a little lighter and thinner to the right.
    fill = s.ramp(((0.0, (9, 11, 16)), (0.30, (15, 17, 23)), (0.62, (25, 28, 36)), (1.0, (31, 36, 46))), end=760)
    img = lay(img, fill, inside(s.shape(body), s.ramp(((0.0, 246), (0.5, 240), (1.0, 222)), end=760)))
    sheen = s.shape(((566, 138), (668, 138), (612, 230.5), (510, 230.5)), ((690, 138), (712, 138), (656, 230.5), (634, 230.5)))
    img = lay(img, (196, 208, 232), dim(sheen, 0.045))
    img = lay(img, (0, 0, 0), inside(s.shape(body), s.ramp(((0.0, 0), (0.55, 0), (1.0, 92)), down=True, start=138, end=230)))
    # Its gold edge, brightest to the right.
    edge = s.stroke(1.8, ((-9, 138.9), (756.4, 138.9), (701.4, 229.6), (-9, 229.6)))
    img = lay(img, s.ramp(GOLD_LINE, end=760), edge)

    # The strip under it, for the third line of words.
    img = lay(img, (17, 23, 34), inside(s.shape(strip), s.ramp(((0.0, 236), (0.6, 222), (1.0, 186)), start=170, end=592)))
    img = lay(img, (120, 150, 190), dim(s.stroke(1.0, ((170, 268.4), (572, 268.4))), 0.30))

    # The gold.
    for shape, top, bottom in ((bar, 123, 133), (slash, 138, 230.5), (low_bar, 236, 246), (strip_slash, 236, 269)):
        img = lay(img, s.ramp(GOLD, down=True, start=top, end=bottom), s.shape(shape))
    # Light travels along the long bar, and catches the top of the slash.
    shine = s.ramp(((0.0, 0), (0.42, 0), (0.80, 170), (0.92, 235), (1.0, 120)), end=471)
    img = lay(img, (255, 248, 214), dim(inside(s.shape(bar), shine), 0.55))
    shade = s.ramp(((0.0, 150), (0.55, 60), (0.8, 0)), end=471)
    img = lay(img, (70, 44, 12), dim(inside(s.shape(bar, low_bar), shade), 0.55))
    rim = s.stroke(1.2, ((768.6, 138.6), (712.6, 229.9)), ((608.6, 236.6), (588.6, 268.4)))
    img = lay(img, (255, 250, 224), dim(rim, 0.75))
    return img


def brand_wide():
    """The same for a screen wider than the design, where the game cuts every
    widget at the design's edge: there the bars come out of the dark, short of
    the emblem. Half as fine, for the few who see it."""
    panel, s = brand_panel(), Sheet(0, 62, 1024, 256)
    start = s.ramp(((0.0, 0), (0.25, 22), (0.5, 90), (0.75, 182), (1.0, 255)), end=84)
    panel.putalpha(inside(panel.getchannel("A"), start))
    return panel.resize((panel.width // 2, panel.height // 2), Image.Resampling.LANCZOS)


def brand_ink():
    """The brand title's gradient. A TextBlock is one flat colour, so this lies
    over its letters and darkens their feet; the black panel round them does
    not show it."""
    s = Sheet(0, 0, 256, 32)
    ends = s.ramp(((0.0, 0), (0.03, 255), (0.95, 255), (1.0, 0)))
    fall = s.ramp(((0.0, 0), (0.28, 0), (0.86, 128), (0.90, 128), (1.0, 0)), down=True)
    img = Image.new("RGBA", s.size, (30, 17, 6, 0))
    img.putalpha(inside(fall, ends))
    return img


# The title -------------------------------------------------------------------

FRAME = (768, 45, 1024, 256)


def frame_lines(s, width):
    """The brackets with their side lines, and the rules, as two masks."""
    mid, top, bottom = 1279.5, 123.0, 223.0

    def mirrored(points):
        return tuple((2 * mid - x, y) for x, y in points)

    bracket = ((922, top), (912, top), (900.5, 137.5), (900.5, 208.5), (912, bottom), (922, bottom))
    # The middle of a bracket is heavier, where the side line meets it.
    half = width / 2
    grip = ((900.5 - half, 153), (902.5 + half, 157), (902.5 + half, 189), (900.5 - half, 193))
    brackets = add(s.stroke(width, bracket, mirrored(bracket)), s.shape(grip, mirrored(grip)))

    def rule(x0, x1, y, stops):
        return inside(s.box(x0, y - half * 0.8, x1, y + half * 0.8), s.ramp(stops, start=x0, end=x1))

    # Each rule is brighter toward one end, and the side lines fade outward.
    rules = add(rule(1048, 1617, 126, ((0.0, 60), (0.35, 150), (0.8, 235), (1.0, 200))),
                rule(939, 1564, 220.6, ((0.0, 200), (0.2, 235), (0.65, 150), (1.0, 60))),
                rule(799, 900, 172.2, ((0.0, 0), (0.45, 104), (1.0, 188))),
                rule(1659, 1760, 172.2, ((0.0, 188), (0.55, 104), (1.0, 0))))
    return brackets, rules


def frame():
    """The brackets, rules and tick marks round the title, their glow, and the
    light the letters stand in. White: the winner's colour tints it."""
    s = Sheet(*FRAME)
    rng = random.Random(9)
    brackets, rules = frame_lines(s, 2.4)

    # Tick marks: a scale at two corners, dashes at the other two, and rows of
    # marks too small to read along the side lines.
    scale = []
    for x0, foot, count in ((942, 129.5, 17), (1567, None, 10)):
        for i in range(count):
            h = 4.6 if i % 4 else 9.0
            scale.append((x0 + i * 5.9, foot - h if foot else 218.4, 1.5, h))
    dashes = [(1574, 119, 15, 1.8), (1594, 119, 21, 1.8), (944, 226.4, 19, 1.8), (968, 226.4, 13, 1.8)]
    small = []
    for x0, y0, count in ((836, 159.5, 9), (842, 179.5, 8), (1677, 159.5, 9), (1677, 179.5, 8)):
        for i in range(count):
            x, tall = x0 + i * 4.7, rng.choice((7.0, 7.0, 4.4, 2.0))
            small.append((x, y0 + rng.choice((0.0, 7.0 - tall)), rng.choice((1.4, 1.4, 2.8)), tall))

    def blocks(items):
        return s.shape(*(((x, y), (x + w, y), (x + w, y + h), (x, y + h)) for x, y, w, h in items))

    fine = add(rules, dim(blocks(scale), 0.66), dim(blocks(dashes), 0.76))
    glow = add(dim(s.blur(brackets, 3.2), 1.0), dim(s.blur(brackets, 11), 1.7), dim(s.blur(fine, 4), 0.85))
    # The light behind the letters: soft, and gone before it reaches the frame.
    light = s.blur(s.box(1000, 152, 1559, 194), 18)
    haze = s.blur(s.box(940, 139, 1619, 207), 12)
    return white(add(brackets, dim(fine, 0.94), dim(blocks(small), 0.46), glow, dim(light, 0.36), dim(haze, 0.13)))


def frame_hot():
    """The white-hot core of the frame's lines, over it and never tinted."""
    s = Sheet(*FRAME)
    brackets, rules = frame_lines(s, 1.3)
    return white(add(dim(brackets, 0.80), dim(rules, 0.42)))


def chip():
    """The outlined box of the result, drawn at one pixel to a unit: the
    builder draws it with 8 pixel corners and stretches the rest."""
    s = Sheet(0, 0, 64, 32, unit=1)
    outer, inner = s.box(1, 1, 63, 31), s.box(2.7, 2.7, 61.3, 29.3)
    line = ImageChops.subtract(outer, inner)
    return white(add(dim(line, 0.92), dim(inner, 0.24), dim(inside(s.blur(line, 2.0), inner), 0.45)))


def shade():
    """A soft patch, black through its tint, for words over a bright sky or
    deck. It has no edge that shows."""
    w, h = 256, 128
    img = Image.new("L", (w, h))
    px = img.load()
    for y in range(h):
        v = abs((y + 0.5) / h * 2 - 1)
        for x in range(w):
            u = abs((x + 0.5) / w * 2 - 1)
            a = max(0.0, 1 - u ** 2.6) ** 1.7 * max(0.0, 1 - v ** 2.4) ** 1.7
            px[x, y] = round(255 * a)
    return white(img)


# The nameplates --------------------------------------------------------------

def plate_base():
    """What every plate stands on, the same for all: a dark body with a thin
    pale edge, and a soft shadow round it."""
    s = Sheet(-16, -24, 512, 128)
    body = s.box(0, 0, 480, 80)
    img = lay(Image.new("RGBA", s.size, (0, 0, 0, 0)), (0, 3, 9), dim(s.blur(body, 6.5), 0.72))
    fill = s.ramp(((0.0, (7, 11, 18)), (0.5, (8, 14, 23)), (1.0, (14, 22, 34))), end=480)
    img = lay(img, fill, dim(body, 0.93))
    edge = ImageChops.subtract(body, s.box(1.1, 1.1, 478.9, 78.9))
    return lay(img, (196, 220, 240), inside(edge, s.ramp(((0.0, 84), (0.5, 104), (1.0, 150)), end=480)))


def plate_art():
    """A plate's picture, in the player's team colour: a wash that is strongest
    behind the avatar and fades to the right, where facets of armor glass
    catch the light. Quiet under the words."""
    s = Sheet(0, 0, 480, 68, unit=4)
    wash = s.ramp(((0.0, 176), (0.18, 150), (0.45, 104), (0.75, 62), (1.0, 26)))
    wash = ImageChops.multiply(wash, s.ramp(((0.0, 255), (0.45, 214), (1.0, 150)), down=True))

    def slanted(x0, x1):
        """A band from the plate's top to its foot, where it spans x0 to x1,
        leaning as the brand's slashes do."""
        return (x0 + 46, 0), (x1 + 46, 0), (x1, 68), (x0, 68)

    def side(x):
        """That band's edge alone."""
        return (x + 46, 0), (x, 68)

    # Bands of glass, two of them split from corner to corner into facets.
    bands = ((286, 296, 0.08), (304, 312, 0.13), (376, 383, 0.36), (458, 470, 0.16))
    art = add(*(dim(s.shape(slanted(x0, x1)), level) for x0, x1, level in bands))
    for x0, x1, low, high in ((320, 368, 0.17, 0.09), (391, 450, 0.17, 0.32)):
        a, b, c, d = slanted(x0, x1)
        art = add(art, dim(s.shape((a, c, d)), low), dim(s.shape((a, b, c)), high))
    lines = s.stroke(1.1, *(side(x) for x in (320, 391, 450)))
    art = add(art, dim(lines, 0.55))
    splits = [slanted(x0, x1) for x0, x1 in ((320, 368), (391, 450))]
    fine = s.stroke(0.7, *((a, c) for a, b, c, d in splits), side(368),
                    ((244, 56), (280, 56), (314, 12), (340, 12)), ((226, 60), (258, 60), (272, 42), (288, 42)))
    art = add(art, dim(fine, 0.30))
    dots = s.shape(*(((x - 1.5, y - 1.5), (x + 1.5, y - 1.5), (x + 1.5, y + 1.5), (x - 1.5, y + 1.5))
                     for x, y in ((244, 56), (340, 12), (226, 60), (288, 42))))
    art = add(art, dim(dots, 0.45))
    # A fine grid of points, seen only where the wash has gone.
    grid = s.shape(*(((x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)) for x in range(214, 478, 8) for y in range(6, 66, 8)))
    art = add(art, dim(inside(grid, s.ramp(((0.44, 0), (0.7, 255), (1.0, 255)))), 0.20))
    top = inside(s.box(0, 1.2, 480, 2.4), s.ramp(((0.0, 210), (0.6, 110), (1.0, 40))))
    return white(add(wash, art, dim(top, 0.7))).resize((1024, 128), Image.Resampling.LANCZOS)


LINE = (-16, -10, 512, 32)   # the underline is 12 units tall; round it, room for its light


def line():
    """The underline: the team's colour, from a trace at the left to full."""
    s = Sheet(*LINE)
    along = s.ramp(((0.0, 44), (0.18, 74), (0.45, 158), (0.72, 236), (1.0, 255)), start=0, end=480)
    body = inside(s.box(0, 0, 480, 12), along)
    light = inside(s.blur(s.box(0, 1, 480, 11), 3.4), s.ramp(((0.0, 0), (0.3, 30), (0.75, 130), (1.0, 190)), start=0, end=480))
    return white(add(body, light))


def line_hot():
    """Its white-hot end, over it and never tinted."""
    s = Sheet(*LINE)
    along = s.ramp(((0.0, 0), (0.34, 0), (0.6, 62), (0.82, 168), (0.95, 238), (1.0, 250)), start=0, end=480)
    body = inside(s.box(0, 0, 480, 12), along)
    spark = s.blur(s.box(446, 2, 480, 10), 3.6)
    return white(add(body, dim(spark, 0.55)))


ASSETS = {
    "Emblem": emblem,
    "Avatar": avatar,
    "BrandPanel": brand_panel,
    "BrandWide": brand_wide,
    "BrandInk": brand_ink,
    "Frame": frame,
    "FrameHot": frame_hot,
    "Chip": chip,
    "Shade": shade,
    "PlateBase": plate_base,
    "PlateArt": plate_art,
    "Line": line,
    "LineHot": line_hot,
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUT)
    parser.add_argument("--sheet", type=Path, help="also write all of them on one picture, to look at")
    args = parser.parse_args()

    args.out.mkdir(parents=True, exist_ok=True)
    pictures = {}
    for name, draw in ASSETS.items():
        picture = draw()
        if any(side & (side - 1) for side in picture.size):
            raise SystemExit(f"{name}: {picture.size} is not a power of two, and would get no mips")
        picture.save(args.out / f"{name}.png", optimize=True)
        pictures[name] = picture
        print(f"wrote {name}.png ({picture.width} x {picture.height})")

    if args.sheet:
        cell, shown = (700, 230), list(pictures.items())
        board = Image.new("RGBA", (cell[0] * 2, cell[1] * ((len(shown) + 1) // 2)), (34, 52, 74, 255))
        pen = ImageDraw.Draw(board)
        for i, (name, picture) in enumerate(shown):
            left, top = (i % 2) * cell[0], (i // 2) * cell[1]
            small = picture.copy()
            small.thumbnail((cell[0] - 20, cell[1] - 34), Image.Resampling.LANCZOS)
            board.alpha_composite(small, (left + 10, top + 24))
            pen.text((left + 10, top + 6), f"{name} {picture.width} x {picture.height}", fill=(220, 236, 250, 255))
        args.sheet.parent.mkdir(parents=True, exist_ok=True)
        board.convert("RGB").save(args.sheet)
        print(f"wrote {args.sheet}")


if __name__ == "__main__":
    main()
