"""Halo 2's sky: the tag's rotation on its model and its sun."""
import json
import math
import os
import subprocess
import sys
import tempfile
import unittest

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import gen_ce_level
import merge_ce_scene
from test_multi_bsp import _write_gltf

# The sky tags' rotation (0x80) and their light's yaw and pitch.
HEADLONG = (3.3161256313323975, 2.0071287155151367, 1.0471975803375244)
DISTRICT = (1.5707963705062866, 6.021385669708252, 1.1344640254974365)


def sky(rotation, yaw, pitch):
    """A sky entry as `mjolnir cache stage` writes it: `rot` the model's
    turn, the light's yaw already turned."""
    return {"kind": "sky", "model": "models/sky.gltf", "pos": [0.0, 0.0, 0.0], "rot": [rotation, 0.0, 0.0],
            "lights": [{"yaw": yaw + rotation, "pitch": pitch, "color": [0.9, 0.7, 0.5], "power": 0.2,
                        "diameter": 0.017, "affects_exteriors": True}]}


def merged_sky(tmp, entry):
    """The bytes merge_ce_scene.py writes for the sky, its one triangle and
    its origin (metres) from a staging with a floor and `entry`."""
    nrm = np.array([[0.0, 1.0, 0.0]] * 3)
    uv, idx = np.zeros((3, 2)), np.array([0, 1, 2])
    _write_gltf(os.path.join(tmp, "bsp", "bsp_0.gltf"), "bsp_0.bin", np.array([[0.0, 0, 0], [40, 0, 0], [0, 0, -20]]),
                nrm, uv, uv, nrm, idx, "floor__lm0", {"shader_class": "senv"})
    # A cloud 500 m out along Halo's +x, facing back at the origin.
    _write_gltf(os.path.join(tmp, "models", "sky.gltf"), "sky.bin", np.array([[500.0, 10, 0], [500, 10, 30], [500, 40, 0]]),
                np.array([[-1.0, 0, 0]] * 3), uv, uv, nrm, idx, "clouds", {"shader_class": "schi"})
    with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as f:
        json.dump({}, f)
    with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as f:
        json.dump({"entries": [entry]}, f)
    out = os.path.join(tmp, "scene_sky.gltf")
    subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, os.path.join(tmp, "scene.gltf"),
                    "--translucent", os.path.join(tmp, "scene_translucent.gltf"), "--sky", out],
                   capture_output=True, text=True, check=True)
    prim, = merge_ce_scene.primitives(*merge_ce_scene.load_gltf(out))
    with open(os.path.join(tmp, "scene_sky.origin.json"), encoding="utf-8") as f:
        x, z, y = (c / 100 for c in json.load(f)["sky_origin_cm"])
    mid = (prim["pos"].max(0) + prim["pos"].min(0)) / 2
    with open(os.path.join(tmp, "scene_sky.bin"), "rb") as f:
        return f.read(), prim, mid + [x, y, z]


def bearing(v):
    """A glTF direction's yaw in Halo's axes, degrees."""
    return math.degrees(math.atan2(-v[2], v[0])) % 360.0


class SkyRotationTests(unittest.TestCase):
    def test_the_sky_model_turns_with_the_tag(self):
        for tag, degrees in ((HEADLONG, 190.0), (DISTRICT, 90.0)):
            with tempfile.TemporaryDirectory() as still, tempfile.TemporaryDirectory() as tmp:
                _, base, origin = merged_sky(still, sky(0.0, *tag[1:]))
                _, prim, turned_origin = merged_sky(tmp, sky(*tag))
                # About the sky's own origin, over the map's centre as before.
                np.testing.assert_allclose(origin, [20.0, 0.0, -10.0], atol=1e-2)
                np.testing.assert_allclose(turned_origin, origin, atol=1e-2)
                for was, now in zip(base["pos"] - origin, prim["pos"] - origin):
                    self.assertAlmostEqual(np.linalg.norm(now), np.linalg.norm(was), delta=0.05)
                    self.assertAlmostEqual(now[1], was[1], delta=0.01)
                    self.assertAlmostEqual((bearing(now) - bearing(was)) % 360.0, degrees, delta=0.01)
                # The normals too: the sun shafts fade by the angle they are seen at.
                self.assertAlmostEqual(bearing(prim["nrm"][0]), (180.0 + degrees) % 360.0, delta=0.01)

    def test_a_sky_without_a_rotation_is_written_as_it_was(self):
        # Zero on the other 23 maps and in every halo2ue and Halo 3
        # staging, missing in a native Halo 1 one.
        entry = sky(0.0, 2.9321532249450684, 0.6283185482025146)
        bare = {k: v for k, v in entry.items() if k != "rot"}
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            self.assertEqual(merged_sky(a, entry)[0], merged_sky(b, bare)[0])
        prims = [{"pos": np.zeros((3, 3)), "nrm": np.ones((3, 3))}]
        self.assertIs(merge_ce_scene.turned_sky(prims, [0.0, 0.0, 0.0]), prims)
        self.assertIs(merge_ce_scene.turned_sky(prims, None), prims)

    def test_the_sun_shines_from_the_staged_yaw_alone(self):
        # The light's yaw is staged in the world: `rot` must not turn it again.
        for tag, rotation in ((HEADLONG, (-60.0, -125.0)), (DISTRICT, (-65.0, 105.0))):
            self.assertEqual(gen_ce_level.sky_sun({"entries": [sky(*tag)]})["rotation"], rotation)


if __name__ == "__main__":
    unittest.main()
