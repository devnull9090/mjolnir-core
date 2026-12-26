"""Surface-space checks for staged Halo 2 pictures and legacy decals."""
import math
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import numpy as np
import gen_ce_level as gen


def picture(projection=None, **extra):
    d = dict(pos=[0.0, 0.0, 0.0], texture="image.png", radius=0.28, aspect=2.0, **extra)
    if projection is not None:
        d["projection"] = dict(size=[0.56, 1.12], center=[0, 0], turn=None) | projection
    return d


class TestDecal(unittest.TestCase):
    def project(self, pictures, wall=False):
        tris = np.array([[[-4, 0, -4], [-4, 0, 4], [4, 0, 0]]], dtype=float)
        if wall:
            tris = tris[:, :, [1, 0, 2]]
        with tempfile.TemporaryDirectory() as folder, patch("upgrade_ce_map.scene_triangles", return_value=tris):
            scene = Path(folder, "scene.gltf")
            scene.touch()
            return gen.decal_decor({"decals": pictures}, scene, "/Game/T", [0, 0, 0])

    def test_tall_emblem_and_legacy_dimensions(self):
        a, b = self.project([picture(dict(cast=[1, 0, -1])), picture()])
        self.assertEqual(a["scale"], [1.707, 3.414, 1.0])
        self.assertEqual(b["scale"], [0.853, 1.707, 1.0])
        self.assertEqual(a["rot"], [0, 0, 0])

    def test_signed_cast_turns_the_picture_and_keeps_the_anchor(self):
        a, b = self.project([picture(dict(cast=[0, 1, -1], center=[0.1, 0.2])),
                             picture(dict(cast=[0, -1, -1]))])
        self.assertEqual(a["rot"], [0, -90, 0])
        self.assertEqual(a["pos"], [-61.0, -30.5, gen.DECAL_LIFT])
        self.assertEqual(b["rot"], [0, 90, 0])

    def test_wall_cast_and_vertical_u_axis(self):
        a, b = self.project([picture(dict(cast=[-1, -1, 1])),
                             picture(dict(cast=[-1, 0, 1]))], wall=True)
        self.assertEqual(a["rot"], [45, 90, -90])
        p, y, r = b["rot"]
        self.assertEqual((p, abs(y), r), (90, 180, 0))
        self.assertEqual(b["pos"], [gen.DECAL_LIFT, 0, 0])

    def test_seeded_rotation_uses_a_surface_basis(self):
        h = gen.h2_decal_axis
        n = np.array([0., 0., 1.])
        np.testing.assert_allclose(h({"turn": 0.0}, n), [-1, 0, 0])
        np.testing.assert_allclose(h({"turn": math.pi / 2}, n), [0, 1, 0], atol=1e-6)
        n = np.array([1., 2., 3.]) / math.sqrt(14)
        x = h({"turn": 1.23}, n)
        self.assertAlmostEqual(float(x @ n), 0)
        self.assertAlmostEqual(float(x @ x), 1)

    def test_halo3_projected_mesh_does_not_gain_a_quad(self):
        self.assertEqual(self.project([picture(up=[0, 0, 1], left=[0, 1, 0])]), [])


if __name__ == "__main__":
    unittest.main()
