"""Tests for h2_machines.py's frame sampling and box fitting (the tag
building needs the game's containers and is checked in game)."""
import math
import unittest

import h2_machines


class FramesOf(unittest.TestCase):
    def test_frame_f_is_the_angle_at_f_over_n_of_the_turn(self):
        # Ascension's antenna: 40 s at a frame every 0.1 s.
        turn = {"period": 40.0, "keys": [[0, 0.0], [2, 1.0], [6, 20.0], [10, 20.0], [40, 0.0]]}
        frames = h2_machines.frames_of(turn)
        self.assertEqual(len(frames), 400)
        self.assertAlmostEqual(frames[20], 1.0)
        self.assertAlmostEqual(frames[80], 20.0)
        # The last frame, held to the end of the turn, is one step short of it.
        self.assertAlmostEqual(frames[-1], 20.0 * 0.1 / 30.0)

    def test_a_full_turn_runs_evenly_to_its_end(self):
        turn = {"period": 30.0, "keys": [[0, 0.0], [7.5, 90.0], [15, 180.0], [22.5, 270.0], [30, 360.0]]}
        frames = h2_machines.frames_of(turn)
        self.assertEqual(len(frames), 300)
        steps = {round(b - a, 6) for a, b in zip(frames, frames[1:])}
        self.assertEqual(steps, {1.2})
        self.assertAlmostEqual(frames[-1], 358.8)


class Boxes(unittest.TestCase):
    def test_a_thin_panel_is_covered_by_few_boxes(self):
        # Two triangles: a 2 x 1 panel in the plane x = 0.
        tris = [0, 0, 0, 0, 2, 0, 0, 2, 1,
                0, 0, 0, 0, 2, 1, 0, 0, 1]
        out = h2_machines.boxes(tris, cell=0.25)
        self.assertLessEqual(len(out), 4)
        lo = [min(b["center"][k] - b["half"][k] for b in out) for k in range(3)]
        hi = [max(b["center"][k] + b["half"][k] for b in out) for k in range(3)]
        self.assertLessEqual(lo[1], 0.0)
        self.assertGreaterEqual(hi[1], 2.0)
        self.assertGreaterEqual(hi[2], 1.0)
        self.assertLessEqual(hi[0] - lo[0], 0.25 + 1e-6)

    def test_the_grid_coarsens_to_the_limit(self):
        tris = []
        for i in range(40):
            a = 2 * math.pi * i / 40
            b = 2 * math.pi * (i + 1) / 40
            tris += [0, 0, 0, 5 * math.cos(a), 5 * math.sin(a), 0, 5 * math.cos(b), 5 * math.sin(b), 3]
        self.assertLessEqual(len(h2_machines.boxes(tris, cell=0.1, limit=30)), 30)


def closed_box(lo, hi):
    """A box's 12 triangles, wound outward, as one flat list."""
    corner = [[(lo, hi)[(i >> k) & 1][k] for k in range(3)] for i in range(8)]
    centre = [(lo[k] + hi[k]) / 2 for k in range(3)]
    quads = [(0, 1, 3, 2), (4, 5, 7, 6), (0, 1, 5, 4), (2, 3, 7, 6), (0, 2, 6, 4), (1, 3, 7, 5)]
    out = []
    for a, b, c, d in quads:
        for tri in ((a, b, c), (a, c, d)):
            p = [corner[i] for i in tri]
            n = h2_machines._cross(h2_machines._sub(p[1], p[0]), h2_machines._sub(p[2], p[0]))
            if h2_machines._dot(n, h2_machines._sub(p[0], centre)) < 0:
                p = [p[0], p[2], p[1]]
            out += [c for q in p for c in q]
    return out


def top_corners(b):
    """The four corners of a slab's face side (its +z), its shell included."""
    ax, ay, az = b["axes"]
    h = [b["half"][k] + h2_machines.SLAB_RADIUS for k in range(3)]
    top = [b["center"][k] + az[k] * h[2] for k in range(3)]
    return [[top[k] + sx * ax[k] * h[0] + sy * ay[k] * h[1] for k in range(3)] for sx in (-1, 1) for sy in (-1, 1)]


class Slabs(unittest.TestCase):
    def test_a_sloped_rectangle_is_one_slab_in_its_face(self):
        # Containment's gate ramp: 4 wide, rising 4.8 over 9.6.
        a, b, c, d = [-0.9, -2, -1.4], [8.7, -2, 3.4], [8.7, 2, 3.4], [-0.9, 2, -1.4]
        out = h2_machines.slabs(a + b + c + a + c + d)
        self.assertEqual(len(out), 1)
        normal = h2_machines._unit(h2_machines._cross(h2_machines._sub(b, a), h2_machines._sub(c, b)))
        for k in range(3):
            self.assertAlmostEqual(out[0]["axes"][2][k], normal[k], places=6)
        corners = sorted(tuple(round(v, 4) for v in p) for p in top_corners(out[0]))
        self.assertEqual(corners, sorted(tuple(round(v, 4) for v in p) for p in (a, b, c, d)))

    def test_every_rectangle_of_a_wedge_is_one_whole_slab(self):
        # Containment's gate ramp, as its BSP has it (float32 noise in the
        # corners): the flat top, 0.9 x 4, lost its last band to rounding
        # once, a hole players fell through.
        noise = 2.5e-7
        top = [[8.7, -2 + noise, 3.4 - noise], [9.6, -2, 3.4 + noise], [9.6, 2 + noise, 3.4],
               [8.7, -2 + noise, 3.4 - noise], [9.6, 2 + noise, 3.4], [8.7, 2, 3.4 - noise]]
        out = h2_machines.slabs([c for p in top for c in p])
        self.assertEqual(len(out), 1)
        xs = [p[0] for p in top_corners(out[0])]
        self.assertAlmostEqual(min(xs), 8.7, places=3)
        self.assertAlmostEqual(max(xs), 9.6, places=3)

    def test_no_slab_reaches_outside_a_triangle(self):
        a, b, c = [0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.5, 2.0, 0.0]
        out = h2_machines.slabs(a + b + c)
        self.assertGreaterEqual(len(out), 3)
        covered = 0.0
        for s in out:
            for p in top_corners(s):
                self.assertAlmostEqual(p[2], 0.0, places=6)
                # Inside the triangle: on the inner side of each edge (to
                # within the hair a band's width is read inside its edges).
                for e0, e1 in ((a, b), (b, c), (c, a)):
                    side = (e1[0] - e0[0]) * (p[1] - e0[1]) - (e1[1] - e0[1]) * (p[0] - e0[0])
                    self.assertGreaterEqual(side, -1e-3)
            covered += 4 * (s["half"][0] + h2_machines.SLAB_RADIUS) * (s["half"][1] + h2_machines.SLAB_RADIUS)
        self.assertGreater(covered, 0.6 * 3.0)

    def test_a_slab_stops_short_of_the_far_side(self):
        # A panel 0.1 thick: its broad faces' slabs stop inside it, and no
        # corner of any slab (its shell included) leaves the panel.
        out = h2_machines.slabs(closed_box([0, 0, 0], [2, 2, 0.1]))
        self.assertEqual(len(out), 6)
        for s in out:
            if abs(s["axes"][2][2]) > 0.9:
                self.assertLessEqual(2 * (s["half"][2] + h2_machines.SLAB_RADIUS), 0.1 + 1e-6)
            h = [s["half"][k] + h2_machines.SLAB_RADIUS for k in range(3)]
            for sx in (-1, 1):
                for sy in (-1, 1):
                    for sz in (-1, 1):
                        p = [s["center"][k] + sum(f * s["axes"][r][k] * h[r] for r, f in enumerate((sx, sy, sz)))
                             for k in range(3)]
                        for k, top in enumerate((2, 2, 0.1)):
                            self.assertGreaterEqual(p[k], -1e-6)
                            self.assertLessEqual(p[k], top + 1e-6)

    def test_coplanar_bars_stay_apart(self):
        # Two 1 x 1 bars in the plane z = 0, a 1 wu gap between them.
        bars = []
        for x in (0.0, 2.0):
            p, q, r, s = [x, 0, 0], [x + 1, 0, 0], [x + 1, 1, 0], [x, 1, 0]
            bars += p + q + r + p + r + s
        out = h2_machines.slabs(bars)
        self.assertEqual(len(out), 2)
        for s in out:
            xs = [p[0] for p in top_corners(s)]
            self.assertTrue(max(xs) <= 1.0 + 1e-6 or min(xs) >= 2.0 - 1e-6)

    def test_rotor_grid_stops_at_the_two_axial_faces(self):
        # Force the fallback grid. Its untrimmed outer edge intrudes
        # into the path of a nearby swinging deck even after a full turn.
        for k in range(3):
            axis = [0, 0, 0]
            axis[k] = -1
            hi = [0.55, 0.55, 0.55]
            tris = closed_box([0, 0, 0], hi)
            ordinary = h2_machines.slabs(tris, limit=1)
            rotor = h2_machines.slabs(tris, limit=1, rotation_axis=axis)
            self.assertEqual(len(rotor), 1)
            self.assertNotIn("axes", rotor[0])
            self.assertGreater(ordinary[0]["center"][k] + ordinary[0]["half"][k], hi[k])
            self.assertAlmostEqual(rotor[0]["center"][k] - rotor[0]["half"][k], 0)
            self.assertAlmostEqual(rotor[0]["center"][k] + rotor[0]["half"][k], hi[k])
            for i in range(3):
                if i != k:
                    for field in ("center", "half"):
                        self.assertEqual(ordinary[0][field][i], rotor[0][field][i])

    def test_rotor_clip_leaves_slabs_flat_meshes_and_oblique_axes_alone(self):
        tris = closed_box([0, 0, 0], [0.55, 0.55, 0.55])
        self.assertEqual(h2_machines.slabs(tris), h2_machines.slabs(tris, rotation_axis=[0, 1, 0]))
        self.assertEqual(h2_machines.slabs(tris, limit=1),
                         h2_machines.slabs(tris, limit=1, rotation_axis=[0.6, 0, 0.8]))
        panel = [0, 0, 0, 0.55, 0, 0, 0.55, 0, 0.55]
        self.assertEqual(h2_machines.slabs(panel, limit=1),
                         h2_machines.slabs(panel, limit=1, rotation_axis=[0, 1, 0]))

    def test_turned_boxes_set_their_rotation_and_bounds(self):
        r = math.sqrt(0.5)
        box = {"center": [0.0, 0.0, 0.0], "half": [1.0, 0.1, 0.1], "axes": [[r, r, 0.0], [-r, r, 0.0], [0.0, 0.0, 1.0]]}
        args = h2_machines.physics_args([box])
        sets = [v for f, v in zip(args[::2], args[1::2]) if f == "--set"]
        self.assertIn("boxes[0].convex transform shape.rotation i=(0.707107, 0.707107, 0.000000)", sets)
        half = next(v for v in sets if v.startswith("lists[0].aabb half extents="))
        reach = float(half.split("(")[1].split(",")[0])
        self.assertAlmostEqual(reach, (1.0 + 0.1 + 2 * h2_machines.SLAB_RADIUS) * r, places=4)


class Turn(unittest.TestCase):
    def test_quaternions_turn_about_the_axis(self):
        q = h2_machines.quat([0.0, 1.0, 0.0], 90.0)
        v = h2_machines.qrot(q, (0.0, 0.0, 1.0))
        self.assertAlmostEqual(v[0], 1.0, places=6)
        self.assertAlmostEqual(v[2], 0.0, places=6)


if __name__ == "__main__":
    unittest.main()
