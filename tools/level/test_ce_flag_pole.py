"""Geometry contracts shared by the map loader, the cloth and the grip."""
from collections import Counter
import sys
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import ce_flag_pole as pole


class FlagPoleTest(unittest.TestCase):
    def test_closed_profile_and_outward_winding(self):
        # Join UV seams, separate finishes and the hard shoulder normals by
        # position. Every directed edge must have exactly one reverse edge.
        edges = Counter()
        for bands in pole.shaft(-34.122, 263.51).values():
            for pos, nrm, uv, indices in bands:
                self.assertEqual(len(pos), len(uv))
                np.testing.assert_allclose(np.linalg.norm(nrm, axis=1), 1)
                self.assertTrue((uv >= 0).all() and (uv <= [0.90, 0.12]).all())
                faces = indices.reshape(-1, 3)
                a, b, c = pos[faces].transpose(1, 0, 2)
                cross = np.cross(b - a, c - a)
                self.assertTrue(((nrm[faces] * cross[:, None, :]).sum(axis=2) > 0).all())
                vertices = [tuple(p) for p in pos.round(7)]
                for i, j, k in faces:
                    edges.update([(vertices[i], vertices[j]), (vertices[j], vertices[k]), (vertices[k], vertices[i])])
        self.assertTrue(edges)
        self.assertTrue(all(count == 1 and edges[b, a] == 1 for (a, b), count in edges.items()))

    def test_grips_and_map_transform(self):
        def part(slot, points):
            return dict(material="test_" + slot, pos=np.array(points), nrm=np.eye(3),
                        uv0=np.zeros((3, 2)), idx=np.arange(3))

        finial = [[-.09538, 2.36, -.24239], [.14154, 2.733067, .24239], [0, 2.5, 0]]
        parts = [part(pole.TEAM, finial), part(pole.STEEL, finial),
                 part(pole.GRIP, [[0, -.341222, 0], [0, 2.6351, 0], [0, 0, 0]])]
        result = pole.upgrade(parts)
        self.assertEqual(len(result), 3)
        for section in result[:2]:
            np.testing.assert_array_equal(section["pos"][:3], finial)
        xyz = np.vstack([p["pos"] for p in result])[:, [0, 2, 1]] * 100
        pivot = (xyz.max(0) + xyz.min(0)) / 2
        np.testing.assert_allclose(pivot, [2.3, 0, 119.6], atol=.05)
        self.assertAlmostEqual(np.ptp(xyz, axis=0).max() / 100, 3.0743, places=4)
        for center in (69.9, 118.6):
            hand = xyz[abs(xyz[:, 2] - center) < 7]
            self.assertGreater(len(hand), 0)
            # flag_pose.lua compensates for the finial shifting the pivot.
            axis = (hand.max(0) + hand.min(0)) / 2
            np.testing.assert_allclose((axis - pivot)[:2], [-2.3, 0], atol=.01)
            radii = np.linalg.norm(hand[:, :2], axis=1)
            self.assertGreaterEqual(radii.min(), 2)
            self.assertLessEqual(radii.max(), 2.2)

    def test_unknown_layout_fails_before_rewrite(self):
        with self.assertRaisesRegex(ValueError, "CE flag"):
            pole.upgrade([{"material": "unknown"}])


if __name__ == "__main__":
    unittest.main()
