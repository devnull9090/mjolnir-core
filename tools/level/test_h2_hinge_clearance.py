"""The hinge clearance follows the actual ledge, without modifying source staging."""

import json
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

import numpy as np

sys.path.insert(0, str(Path(__file__).parent))
import h2_hinge_clearance as fit  # noqa: E402
from h2_joint_tags import physics  # noqa: E402
from test_h2_joint_tags import assembly  # noqa: E402


def rig():
    source = assembly()
    box = source["polyhedra"][0]
    lo = np.array([-.054, -.11, 0])
    hi = np.array([0, .11, 4.5])
    half = (hi - lo) / 2
    center = (hi + lo) / 2
    box.update(center=center.tolist(), half=half.tolist(), volume=float(np.prod(hi - lo)))
    points = np.asarray(box["vectors"]) * half[None, :, None] + center[None, :, None]
    box["vectors"] = points.tolist()
    for face in box["planes"]:
        face[3] = -np.dot(face[:3], center) - np.dot(np.abs(face[:3]), half)
    source["bodies"][0]["center"] = center.tolist()
    return source


class HingeClearance(TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.stage = Path(folder.name)
        (self.stage / "bsp").mkdir()
        (self.stage / "bsp/collision_0.json").touch()
        self.source = rig()
        self.edge = {"vertices": [(-.0636, -1., .0212), (-.0636, 1., .0212)],
                     "edges": [(0, 1, 0, 0, 0, 1)], "surfaces": [(0,), (1,)],
                     "planes": [(1, 0, 0), (0, 0, 1)]}

    def contact(self, *positions):
        placements = [{"pos": [x, y, z], "rot": [0, 0, 0]} for x, y, z in positions]
        with patch.object(fit, "load_collision_arrays", return_value=({}, [], self.edge)):
            return fit.contact_bevel(self.stage, self.source, placements)

    def test_minimal_corner_cut_keeps_body_mass_pivot_and_extents(self):
        unmodified = json.dumps(self.source)
        cut = self.contact((1, 0, 0), (0, 0, 0))
        self.assertEqual(cut, [.020, .056])
        result = fit.beveled_rig(self.source, cut)
        self.assertEqual(json.dumps(self.source), unmodified)
        for key in ("bodies", "joints", "collision", "release", "mass"):
            self.assertEqual(result[key], self.source[key])
        box = result["polyhedra"][0]
        for key in ("mass", "half", "center", "friction", "radius"):
            self.assertEqual(box[key], self.source["polyhedra"][0][key])
        self.assertGreater(box["volume"], .997 * self.source["polyhedra"][0]["volume"])
        normal = box["planes"][-1]
        self.assertGreaterEqual(np.dot(normal[:3], self.edge["vertices"][0]) + normal[3], fit.CLEARANCE)
        args, output = physics(result)
        self.assertIn("polyhedra[0].num vertices=10", output)
        self.assertIn("polyhedra[0].plane equations size=7", output)
        self.assertIn("polyhedron four vectors=7", args)

    def test_clear_or_unrelated_geometry_does_not_modify_hinges(self):
        for pos in ((1, 0, 0), (0, 0, 1), (0, 3, 0), (0, 0, -.4)):
            self.assertIsNone(self.contact(pos))
        self.assertNotEqual(self.contact((0, 0, 0)), self.contact((.005, 0, 0)))
        self.source["joints"][0]["min"] = -10
        self.assertIsNone(self.contact((0, 0, 0)))
        self.source["joints"][0]["min"] = 0
        self.source["bodies"][2]["motion"] = 2
        self.assertIsNone(self.contact((0, 0, 0)))

    def test_ignore_edges_that_are_not_exposed_or_do_not_span_the_panel(self):
        self.edge["planes"][0] = (0, 0, 1)
        self.assertIsNone(self.contact((0, 0, 0)))
        self.edge["planes"][0] = (1, 0, 0)
        self.edge["vertices"][0] = (-.0636, .05, .0212)
        self.assertIsNone(self.contact((0, 0, 0)))

    def test_unlocked_or_different_shapes_are_not_edited(self):
        self.source["edges"][0]["rigid"] = False
        self.assertIsNone(self.contact((0, 0, 0)))
        self.source["edges"][0]["rigid"] = True
        self.source["polyhedra"][0]["radius"] = .01
        self.assertIsNone(self.contact((0, 0, 0)))
        with self.assertRaisesRegex(ValueError, "incompatible panel"):
            fit.beveled_rig(self.source, [.020, .056])
        with self.assertRaisesRegex(ValueError, "clearance dimensions"):
            fit.beveled_rig(rig(), [.054, .21])
