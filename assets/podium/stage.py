"""The podium stage's shared numbers and its camera, for every script in this folder.

Stage space is Unreal's: centimetres, Z up, the origin on the deck's top where
first place stands, +X towards the camera, +Y to the left of the picture.

The backdrop is one flat screen, square to the camera's line of sight. A point
of the picture is named by its slopes `u` (right) and `v` (up): how far it lies
beside and above the line of sight for one unit of distance along it. That is
what a camera's picture is linear in, so the backdrop's texture is laid out in
(u, v) too and shows undistorted from the camera whatever the window's shape.
"""
import gzip
import json
import math

import numpy as np

CAMERA = (640.0, 0.0, 45.0)
PITCH = 6.4                     # degrees up from level, looking along -X
FOV = 30.0                      # degrees, top to bottom of a 16:9 picture
FIGURES = ((0.0, 0.0, 0.0), (-117.0, 208.0, 0.0), (-179.0, -222.0, 0.0))

SCREEN = 6000.0                 # cm from the camera to the backdrop
GLOW = 5900.0                   # and to the sun's glow just in front of it

# The mock-up is the concept picture this screen was designed from, 1344 x 756.
# It is not kept in the repository. Its pixels are the easiest way to say where
# something in the picture is.
SHOT = (1344, 756)
SHOT_SCALE = SHOT[1] / 2 / math.tan(math.radians(FOV / 2))

SUN = ((478 - 672) / SHOT_SCALE, (378 - 256) / SHOT_SCALE)

# The backdrop's texture is dense where a 16:9 picture looks and coarse outside
# of it, where only wide or square windows look, and below the deck's edge,
# where nothing but a raised camera does. Slopes at the knots, and the texel
# each knot falls on; straight lines between them.
TEXTURE = (4096, 2048)
U_KNOTS = (-1.12, -0.66, -0.485, 0.485, 0.66, 1.12)
X_KNOTS = (0, 284, 560, 3536, 3812, 4096)
V_KNOTS = (0.50, 0.30, -0.20, -0.62)
Y_KNOTS = (0, 236, 1888, 2048)
PEAK = 1.6                      # the light that the texture's white stands for

# The planet's disc, after the mock-up's: where its centre lies, and how many
# degrees its edge is from there. The Blender render and the sky both use it.
PLANET_AT, PLANET_EDGE = (-0.4576, 0.1165), 16.694
# The renders of planet and ring: what each view covers in slopes (left,
# right, bottom, top) and its texels per unit.
VIEWS = {"near": ((-0.50, 0.50, -0.21, 0.31), 3300), "wide": ((-1.13, 1.13, -0.63, 0.51), 1200)}

# The reflection's picture (sheen.py): how far each half of it reaches in
# slopes, and the roughness each half is for.
SHEEN_REACH, SHEEN_TOP, SHEEN_BOTTOM = 1.12, 0.62, -0.30
SHEEN_ROUGH = (0.22, 0.48)

# The floor is lightest round the figures: the middle of that (x, y), and how
# far it reaches.
POOL = (-80.0, 0.0, 260.0)

# The deck material's defaults. preview.py and the Unreal material both read
# them, so what one shows is what the other does.
LOOK = {
    "paint": (0.062, 0.068, 0.076),         # the finish, and the steel under it
    "steel": (0.36, 0.385, 0.41),
    "relief": 1.6,                          # 1 is the steel's true relief
    "sheen": 2.2,                           # how strongly it mirrors the backdrop
    "sheen_colour": (1.28, 1.04, 0.86),
    "ambient": 0.16,                        # the light there is where no lamp reaches
    "glint": 70.0,                          # how many times more polished steel has of it, close to the sun
    "floor_light": 1.0,                     # and round the figures' feet, which lamps hardly light
    "ambient_colour": (0.80, 0.88, 0.92),
    "band_colour": (0.134, 0.247, 0.42),
    "band_opacity": 0.60,
}


def band_tone(colour):
    """What the band makes of a colour: its hue, always as light as the
    mock-up's blue. The HUD's team colours are for words and much brighter."""
    colour = np.maximum(colour, 0.0)
    return colour * min(0.2355 / max(colour @ (0.2126, 0.7152, 0.0722), 1e-4), 0.50 / max(colour.max(), 1e-4))


def uv_of_pixel(x, y, shot=SHOT):
    """Slopes of a pixel of a picture taken through the stage's camera."""
    scale = shot[1] / 2 / math.tan(math.radians(FOV / 2))
    return (np.asarray(x, float) - shot[0] / 2) / scale, (shot[1] / 2 - np.asarray(y, float)) / scale


def pixel_of_uv(u, v, shot=SHOT):
    scale = shot[1] / 2 / math.tan(math.radians(FOV / 2))
    return shot[0] / 2 + np.asarray(u, float) * scale, shot[1] / 2 - np.asarray(v, float) * scale


def texel_of_uv(u, v):
    """Where the backdrop's texture holds these slopes, in texels."""
    return np.interp(u, U_KNOTS, X_KNOTS), np.interp(-np.asarray(v), [-k for k in V_KNOTS], Y_KNOTS)


def uv_of_texel(x, y):
    return np.interp(x, X_KNOTS, U_KNOTS), np.interp(y, Y_KNOTS, V_KNOTS)


def read_meshes(path):
    with gzip.open(path, "rt", encoding="utf-8") as file:
        return json.load(file)


def write_meshes(path, meshes):
    """The meshes and the numbers their materials need, the same bytes every time."""
    right, up, ahead = (a.round(6).tolist() for a in axes())
    book = {"stage": {"camera": CAMERA, "right": right, "up": up, "ahead": ahead, "screen": SCREEN, "sun": SUN,
                      "planet": [*planet()[0].round(6).tolist(), round(planet()[1], 6)],
                      "sunward": sunward().round(6).tolist(), "figures": FIGURES, "pool": POOL, "peak": PEAK,
                      "sheen": (SHEEN_REACH, SHEEN_TOP, SHEEN_BOTTOM)},
            "look": LOOK, "meshes": meshes}
    text = json.dumps(book, separators=(",", ":")).encode()
    with open(path, "wb") as file:
        file.write(gzip.compress(text, 9, mtime=0))


def axes(pitch=PITCH):
    """The camera's right, up and forward in stage space."""
    p = math.radians(pitch)
    return (np.array([0.0, -1.0, 0.0]), np.array([math.sin(p), 0.0, math.cos(p)]),
            np.array([-math.cos(p), 0.0, math.sin(p)]))


def planet():
    """The way from the camera to the planet's middle in the picture's own frame
    (along the line of sight, right, up), and how many radians its edge is from it."""
    way = np.array((1.0, *PLANET_AT))
    return way / np.linalg.norm(way), math.radians(PLANET_EDGE)


def sunward():
    """The way over the floor (x, y) to where the picture has the sun."""
    right, up, forward = axes()
    way = (forward + SUN[0] * right + SUN[1] * up)[:2]
    return way / np.hypot(*way)


def point(u, v, depth):
    """Stage point at these slopes, `depth` cm along the line of sight."""
    right, up, forward = axes()
    return np.array(CAMERA) + depth * (forward + u * right + v * up)


def slopes(p):
    """The slopes at which the camera sees a stage point."""
    right, up, forward = axes()
    d = np.asarray(p, float) - np.array(CAMERA)
    depth = d @ forward
    return d @ right / depth, d @ up / depth, depth
