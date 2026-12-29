"""Synthetic lift geometry, including offset pivots and a separate room BSP."""
import copy
from itertools import permutations, product, repeat
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import MagicMock

import numpy as np

from h2_lift_cycle import _chain, _solid, lift_cycle


NAMES = ["inlet", "first", "second", "outlet"]
SPAN = np.array([1.5, 1., .25])
OPEN = -(1 << 31)


def paths():
    # Four moving samples followed by four stationary samples. Each top
    # ends exactly where the next top starts. Use nonzero local coordinates.
    stops = np.array([[-2, 1, -2], [-2, 2, 0], [-2, 2, 2], [-2, 2, 4], [0, 2, 4]], float)
    return np.array([[a, (a+b)/2, (a+3*b)/4, b, b, b, b, b] for a, b in zip(stops, stops[1:])])


def plate(pivot):
    vertices = np.array(list(product([-.75, .75], [-.5, .5], [-.25, 0.]))) + pivot
    faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]]
    triangles = [vertices[[a, b, c]] for a, b, c, _ in faces] + [vertices[[a, c, d]] for a, _, c, d in faces]
    return {"triangles": np.array(triangles), "arrays": [None]*5 + [(6, bytes(6*12))]}


def room(wall=7.8, lower=1.2, upper=6.6):
    # The shaft is open at x < wall between two solid slabs. The returning
    # plate descends at x = 8.75 behind the wall, between z = 7 and z = 1.
    nodes = np.array([[0, 1, -1], [1, -1, 2], [2, OPEN, -1]], dtype="<i4")
    planes = np.array([[1, 0, 0, wall], [0, 0, 1, lower], [0, 0, 1, upper]], dtype="<f4")
    return {"arrays": [(len(a), a.tobytes()) for a in (nodes, planes)]}


class LiftCycleTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.door = {"anchor": "rest", "seconds": 3., "machine": {"type": 2},
                     "nodes": [{"name": n} for n in NAMES]}
        self.entry = {"asset": "test", "pos": [7, 5, 3], "h2_door": self.door}
        self.write("manifest", {"game": "halo2", "bsps": [{"collision": "room"}]})
        self.write("placement", {"entries": [self.entry]})
        self.parts = list(enumerate(NAMES))
        pivots = np.array([[0, .125, 0], [0, 0, -.25], [.125, 0, 0], [-.25, 0, .125]])
        self.bsps = {n: plate(p) for n, p in zip(NAMES, pivots)}
        self.bsps["room"] = room()
        self.scenario = SimpleNamespace(read_bsp=lambda path: self.bsps[path.name],
                                        triangles=lambda bsp: bsp["triangles"])
        self.frames = np.tile(np.eye(4), (8, 4, 1, 1))
        self.frames[:, :, :3, 3] = paths().transpose(1, 0, 2) - pivots
        self.rests = self.frames[0].copy()

    def write(self, name, obj):
        (self.folder / (name + ".json")).write_text(json.dumps(obj), encoding="utf-8")

    def cycle(self, **overrides):
        args = dict(folder=self.folder, entry=self.entry, parts=self.parts, frames=self.frames,
                    rests=self.rests, scenario=self.scenario)
        return lift_cycle(**dict(args, **overrides))

    def test_all_part_orders_keep_the_same_physical_carrier_across_landings(self):
        expected = paths()
        expected[3, -4:] = [[1.75, 2, 4], [1.75, 2, 1], [1.75, 1, -2], [-2, 1, -2]]
        for parts in permutations(self.parts):
            with self.subTest(parts=parts):
                cycle = self.cycle(parts=parts)
                self.assertEqual(cycle.nodes, NAMES)
                np.testing.assert_array_equal(cycle.tracks, expected)
                for i, node in enumerate(NAMES):
                    root = cycle.root(node)
                    self.assertEqual(len(root), 32)
                    self.assertEqual(root[0], root[-1])
                    self.assertTrue(all(q == (0., 0., 0., 1.) for q, _ in root))
                    world = np.array([t for _, t in root]).reshape(4, 8, 3) + expected[i, 0]
                    for j in range(4):
                        np.testing.assert_array_equal(world[j], expected[(i+j) % 4])
                        np.testing.assert_array_equal(world[j, -1], world[(j+1) % 4, 0])

    def test_cues_follow_the_active_plate_but_keep_the_landing_fallback(self):
        cycle = self.cycle()
        cues = [{"phase": i/8, "node": n, "offset": [1, 2, i], "sound": n} for i, n in enumerate(NAMES)]
        cues += [{"phase": .5, "sound": "fixed"}, {"phase": .75, "node": "other", "sound": "bell"}]
        original = copy.deepcopy(cues)
        result = list(cycle.cues(cues))
        self.assertEqual(cues, original)
        self.assertEqual(len(result), 4*len(cues))
        for index, item in enumerate(result):
            step, role = divmod(index, len(cues))
            cue = cues[role]
            self.assertEqual(item["phase"], (step + cue["phase"])/4)
            self.assertEqual(item["sound"], cue["sound"])
            if role >= 4 or step == 0:
                self.assertEqual(item, dict(cue, phase=item["phase"]))
                continue
            carrier = (role-step) % 4
            self.assertEqual(item["node"], NAMES[carrier])
            self.assertEqual(item["offset"], cue["offset"])
            delta = item["attachment_delta"]
            np.testing.assert_allclose(delta, cycle.centers[carrier] - cycle.centers[role])
            root = cycle.root(item["node"])
            np.testing.assert_allclose(delta + root[8*step][1], [0, 0, 0])

    def test_reversed_y_departure_uses_the_y_span(self):
        tracks = paths()
        tracks[3, :, 1] -= tracks[3, :, 0] + 2
        tracks[3, :, 0] = -2
        _, result = _chain(tracks, SPAN)
        np.testing.assert_array_equal(result[3, -4:], [[-2, -1.25, 4], [-2, -1.25, 1],
                                                        [-2, -1.25, -2], [-2, 1, -2]])

    def test_incomplete_ambiguous_or_non_lift_paths_are_rejected(self):
        for reason, key, value in [
            ("disconnected", (1, 0, 2), .1),
            ("ambiguous", (2, 0), [-2, 2, 0]),
            ("drifting during hold", (0, 5, 0), -1.9),
            ("different stop time", (1, 2, 2), 2),
            ("sideways rise", (2, 1, 0), -1),
            ("backward rise", (1, 1, 2), 1.9),
            ("short rise", (0, slice(0, 3), 2), [-.2, -.1, -.05]),
            ("sloping exit", (3, 1, 2), 3.9),
            ("curved exit", (3, 1, 1), 1.9),
            ("reversed exit", (3, 2, 0), -1.5),
            ("insufficient retraction", (3, slice(1, None), 0), [-1.5, -1] + [-.5]*5),
        ]:
            with self.subTest(reason=reason):
                tracks = paths()
                tracks[key] = value
                self.assertIsNone(_chain(tracks, SPAN))

    def test_frame_bounds_and_missing_parts(self):
        self.assertIsNone(self.cycle(parts=self.parts[:3]))
        self.assertIsNone(self.cycle(parts=self.parts[:3]+[(3, None)]))
        self.assertIsNone(self.cycle(frames=self.frames[:5]))
        # Expanding 8192 frames would overflow a signed 16-bit frame count.
        # The guard must act before loading the four collision models.
        self.assertIsNone(self.cycle(frames=np.broadcast_to(self.rests, (8192, 4, 4, 4)),
                                     scenario=SimpleNamespace(read_bsp=self.fail)))
        for fields in ({"anchor": "frame0"}, {"seconds": 0}, {"seconds": float("nan")},
                       {"nodes": [{"name": "same"}]*4}):
            with self.subTest(fields=fields):
                self.assertIsNone(self.cycle(entry=dict(self.entry, h2_door=dict(self.door, **fields))))

    def test_mismatched_rest_rotations_or_nonfinite_movement(self):
        for index, value in [((0, 0, 0, 3), 1.), ((1, 2, 1, 1), -1.), ((2, 3, 2, 3), np.nan)]:
            with self.subTest(index=index):
                frames = self.frames.copy()
                frames[index] = value
                self.assertIsNone(self.cycle(frames=frames))

    def test_plates_must_have_the_same_faces_and_surface_attributes(self):
        plate_bsp = self.bsps["first"]
        for value in [.1, np.nan]:
            with self.subTest(vertex=value):
                faces = plate_bsp["triangles"].copy()
                self.bsps["first"] = dict(plate_bsp, triangles=faces)
                faces[0, 0, 0] = value
                self.assertIsNone(self.cycle())
        self.bsps["first"] = plate_bsp
        for field in (8, 10):
            with self.subTest(surface_byte=field):
                surfaces = bytearray(6*12)
                surfaces[field] = 1
                plate_bsp["arrays"][5] = (6, bytes(surfaces))
                self.assertIsNone(self.cycle())

    def test_requires_a_single_halo2_collision_bsp(self):
        for game, rooms in [("halo3", [{"collision": "room"}]), ("halo2", []),
                            ("halo2", [{}]), ("halo2", [{"collision": "room"}]*2)]:
            with self.subTest(game=game, rooms=rooms):
                self.write("manifest", {"game": game, "bsps": rooms})
                self.assertIsNone(self.cycle())

    def test_each_copy_has_to_allow_the_same_motion(self):
        for change in ({"rot": [0, 0, .1]}, {"h2_device": {"power_group": 0}},
                       {"h2_device": {"position_group": 1}}, {"pos": [5, 5, 3]},
                       {"pos": [7, 5]}, {"pos": [np.nan, 5, 3]}):
            with self.subTest(change=change):
                self.write("placement", {"entries": [self.entry, dict(self.entry, **change)]})
                self.assertIsNone(self.cycle())
        self.write("placement", {"entries": [self.entry, dict(self.entry, asset="other", pos=[5, 5, 3])]})
        self.assertIsNotNone(self.cycle())

    def test_no_exposed_descent_open_underside_or_missing_floor(self):
        for exposed in (room(wall=8.1), room(upper=7.01), room(lower=.99)):
            self.bsps["room"] = exposed
            self.assertIsNone(self.cycle())


class RoomTests(unittest.TestCase):
    def test_subdivision_distinguishes_incompatible_half_spaces(self):
        # An open leaf would require both x >= .25 and x <= -.25. A
        # single box spans both planes, but neither half reaches the leaf.
        nodes = np.array([[0, -1, 1], [1, OPEN, -1]])
        planes = np.array([[1., 0., 0., .25], [1., 0., 0., -.25]])
        self.assertTrue(_solid(nodes, planes, -np.ones(3), np.ones(3), repeat(True, 32)))
        self.assertFalse(_solid(nodes, planes, -np.ones(3), np.ones(3), repeat(True, 3)))

    def test_flipped_plane_reverses_which_side_is_solid(self):
        plane = np.array([[1., 0., 0., 0.]])
        for index, expected in [(0, False), (-(1 << 31), True)]:
            nodes = np.array([[index, -1, OPEN]])
            self.assertEqual(_solid(nodes, plane, np.ones(3), 2*np.ones(3), repeat(True, 64)), expected)

    def test_box_straddling_a_plane_must_be_solid_on_both_sides(self):
        plane = np.array([[1., 0., 0., 0.]])
        for front, back, expected in [(-1, -1, True), (OPEN, -1, False), (-1, OPEN, False)]:
            nodes = np.array([[0, back, front]])
            self.assertEqual(_solid(nodes, plane, -np.ones(3), np.ones(3), repeat(True, 512)), expected)

    def test_invalid_nodes_and_planes_fail_closed(self):
        for index, child, nx in [(1, -1, 1.), (0, 1, 1.), (0, -1, 0.), (0, -1, np.nan)]:
            with self.subTest(index=index, child=child, normal=nx):
                nodes = np.array([[index, child, -1]])
                planes = np.array([[nx, 0., 0., 0.]])
                self.assertFalse(_solid(nodes, planes, -np.ones(3), np.ones(3), repeat(True, 512)))

    def test_cyclic_child_exhausts_the_budget(self):
        # A bounded stub also stops the test if a regression drops the budget.
        nodes = MagicMock()
        nodes.__len__.return_value = 1
        nodes.__getitem__.side_effect = [(0, 0, 0)]*9
        planes = np.array([[1., 0., 0., 0.]])
        self.assertFalse(_solid(nodes, planes, -np.ones(3), np.ones(3), repeat(True, 8)))
        self.assertLessEqual(nodes.__getitem__.call_count, 8)


if __name__ == "__main__":
    unittest.main()
