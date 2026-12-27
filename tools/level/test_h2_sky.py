"""Halo 2's sky: the tag's rotation on its model and its sun, and its own fog."""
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
                np.array([[-1.0, 0, 0]] * 3), uv, uv, nrm, idx, "clouds", {"shader_class": "schi", "material": "clouds"})
    with open(os.path.join(tmp, "materials.json"), "w", encoding="utf-8") as f:
        json.dump({"clouds": {"shader": {"shader_class": "schi"}}}, f)
    with open(os.path.join(tmp, "placement.json"), "w", encoding="utf-8") as f:
        json.dump({"entries": [entry]}, f)
    out = os.path.join(tmp, "scene_sky.gltf")
    subprocess.run([sys.executable, os.path.join(HERE, "merge_ce_scene.py"), tmp, os.path.join(tmp, "scene.gltf"),
                    "--translucent", os.path.join(tmp, "scene_translucent.gltf"), "--sky", out],
                   capture_output=True, text=True, check=True)
    prim, = merge_ce_scene.primitives(*merge_ce_scene.load_gltf(out))
    path = os.path.join(tmp, "scene_sky.origin.json")
    origin = None
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            x, z, y = (c / 100 for c in json.load(f)["sky_origin_cm"])
        origin = (prim["pos"].max(0) + prim["pos"].min(0)) / 2 + [x, y, z]
    with open(os.path.join(tmp, "scene_sky.bin"), "rb") as f:
        return f.read(), prim, origin


def bearing(v):
    """A glTF direction's yaw in Halo's axes, degrees."""
    return math.degrees(math.atan2(-v[2], v[0])) % 360.0


class SkyRotationTests(unittest.TestCase):
    def test_backdrop_stays_on_each_eyes_original_ray_behind_the_level(self):
        with tempfile.TemporaryDirectory() as tmp:
            with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as f:
                json.dump({"source": "halo2_mcc"}, f)
            entry = sky(*DISTRICT)
            entry["outdoor_fog"] = fog([0.5, 0.6, 0.8], 0.5, 0.0, 40.0)
            path = os.path.join(tmp, "scene_sky.gltf")
            spec = os.path.join(tmp, "materials.spec.json")

            def material():
                subprocess.run([sys.executable, os.path.join(HERE, "ce_material_spec.py"), tmp, "test", spec, path],
                               capture_output=True, text=True, check=True)
                with open(spec, encoding="utf-8") as f:
                    mat, = json.load(f)["materials"]
                return mat

            _, prim, _ = merged_sky(tmp, dict(entry, world_scale=1.5, sky_backdrop=True))
            mat = material()
            follow = mat["scalars"]["SkyFollow"]
            self.assertLess(follow, 0.0)
            self.assertEqual(mat["scalars"].get("FogDensity", 0.0), 0.0)
            x, z, y, _ = mat["vectors"]["SkyOrigin"]
            centre = (prim["pos"].max(0) + prim["pos"].min(0)) / 2
            anchor = centre + np.array([x, y, z]) / 100
            expected = np.array([[0, 10, -500], [30, 10, -500], [0, 40, -500]]) * 1.5
            for eye in (np.array([-28, 9, -5]), np.array([37, 10, 14])):
                rendered = prim["pos"] + follow * (eye - anchor)
                np.testing.assert_allclose(rendered - eye, (1 - follow) * (expected - eye), atol=1e-3)
            # Reusing the output directory for a dome resets the offset.
            merged_sky(tmp, entry)
            self.assertEqual(material()["scalars"]["SkyFollow"], 1.0)

    def test_fixed_sky_turns_about_world_zero_and_clears_previous_camera_origin(self):
        with tempfile.TemporaryDirectory() as tmp:
            entry = sky(*DISTRICT)
            _, _, previous = merged_sky(tmp, entry)
            self.assertIsNotNone(previous)
            for scale in (1.0, 2.5):
                _, prim, origin = merged_sky(tmp, dict(entry, world_scale=scale))
                self.assertIsNone(origin)
                # A quarter turn about world zero, at the authored height.
                expected = np.array([[0, 10, -500], [30, 10, -500], [0, 40, -500]])
                np.testing.assert_allclose(prim["pos"], expected * scale, atol=1e-3)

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


def level_sky_fog(source, entry):
    """The level's `sky_fog` from a staging of `source` with the sky `entry`."""
    with tempfile.TemporaryDirectory() as tmp:
        with open(os.path.join(tmp, "manifest.json"), "w", encoding="utf-8") as f:
            json.dump({"source": source}, f)
        with open(os.path.join(tmp, "fog.json"), "w", encoding="utf-8") as f:
            json.dump({"sky_clusters": 12}, f)
        return gen_ce_level.sky_and_weather({"entries": [{"kind": "sky", **entry}]}, tmp).get("sky_fog")


def fog(color, density, start, opaque, **more):
    return {"color": color, "max_density": density, "start_distance": start, "opaque_distance": opaque, **more}


class SunFlareTests(unittest.TestCase):
    def test_each_reflection_uses_the_turned_sun_in_its_own_view(self):
        for angles, heading in ((HEADLONG, 305), (DISTRICT, 75)):
            entry = sky(*angles)
            entry["sky_fog"] = {"density": 0.15}
            corona = {"bitmap": "sun.png", "scale_by_distance": True, "corona": True,
                      "radius": [0.2, 0.25], "brightness": [0.1, 0.2], "tint_argb": [1, 0.9, 0.75, 0.6]}
            ghost = dict(corona, bitmap="sun_2.png", corona=False, position=0.61)
            entry["lights"][0]["lens_flare"] = {
                "horizontal_scale": 2.0,
                "reflections": [corona, dict(ghost, bitmap=None), ghost],
            }
            placement = {"entries": [entry]}
            a, b = gen_ce_level.h2_sun_flares(placement, "/Textures", list)
            self.assertNotEqual(a["id"], b["id"])
            x = a["materials"][0]
            y = b["materials"][0]
            direction = x["vectors"]["SourceDirection"]
            self.assertEqual(direction, y["vectors"]["SourceDirection"])
            self.assertAlmostEqual(-math.degrees(math.atan2(direction[1], direction[0])) % 360, heading, places=4)
            self.assertAlmostEqual(direction[2], math.sin(angles[2]), places=6)
            self.assertEqual(x["vectors"]["FlareShape"], [0.5, 0.25, 1, 0])
            self.assertEqual(y["vectors"]["FlareShape"], [0.25, 0.25, -0.22, 0])
            self.assertEqual(x["vectors"]["Tint"], [0.9, 0.75, 0.6, 1])
            self.assertEqual(x["scalars"]["Brightness"], 0.17)
            self.assertTrue(y["required"])
            self.assertEqual(y["textures"]["Flare"], "/Textures/T_sun_n2.T_sun_n2")
            self.assertEqual(gen_ce_level.flare_decor(placement, "/Textures", list, halo2=True), [])

    def test_no_glow_without_a_visible_sky_light(self):
        e = sky(*DISTRICT)
        placement = {"entries": [e]}
        self.assertEqual(gen_ce_level.h2_sun_flares(placement, "/T", list), [])
        e["sky_fog"] = {"density": 1.0}
        e["lights"][0]["lens_flare"] = {"reflections": [
            {"bitmap": "a.png", "scale_by_distance": True, "radius": [1.0], "brightness": [1.0]},
        ]}
        self.assertEqual(gen_ce_level.h2_sun_flares(placement, "/T", list), [])


class CapturedFogTests(unittest.TestCase):
    def test_realtime_fog_uses_scene_radiance_once(self):
        fog = {"color": [0.04, 0.04, 0.01], "start": 6096}
        for density in ({}, {"max_opacity": 0.15}):
            env = {"skylight": {"intensity": 1.196}, "sky_fog": {**fog, **density}}
            gen_ce_level.use_captured_fog_light("halo2_mcc", env)
            self.assertEqual(env, {"skylight": {"intensity": 1.196, "physical": True},
                                   "sky_fog": {**fog, **density}})

    def test_other_games_unfogged_skies_and_explicit_lighting_stay_unchanged(self):
        for source in ("halo2_mcc", "halo3_mcc", "reach_mcc", "halo1"):
            for sky in (None, {"realtime": False}, {"physical": False},
                        {"cubemap": {"texture": "sky"}}, {"intensity": 1}):
                env = {"skylight": sky}
                if source != "halo2_mcc" or sky != {"intensity": 1}:
                    env["sky_fog"] = {"start": 6000}
                before = json.dumps(env, sort_keys=True)
                gen_ce_level.use_captured_fog_light(source, env)
                self.assertEqual(json.dumps(env, sort_keys=True), before)


class SkyFogTests(unittest.TestCase):
    MODEL = {"model": "models/sky.gltf"}

    def test_a_distance_fog_leaves_the_sky_clear(self):
        # Headlong: density 1, opaque at 130 world units, no fog of the sky's.
        brown = fog([0.396078, 0.262745, 0.180392], 1.0, 40.0, 130.0)
        self.assertIsNone(level_sky_fog("halo2_mcc", {**self.MODEL, "outdoor_fog": brown}))

    def test_a_whole_sky_fog_starts_where_the_distance_fog_is_opaque(self):
        # Backwash: what the level had when the distance fog gave it.
        green = [0.21176500618457794, 0.21176500618457794, 0.10588199645280838]
        got = level_sky_fog("halo2_mcc", {**self.MODEL, "outdoor_fog": fog(green, 1.0, 5.0, 20.0),
                                          "sky_fog": {"color": green, "density": 1.0}})
        self.assertEqual(got, {"color": [0.03689, 0.03689, 0.01096], "start": 6096.0})

    def test_a_thin_sky_fog_covers_the_sky_alone(self):
        # Tombstone: 0.15, over the sky only, whose nearest layer is 3 km
        # out; its walls past 50 world units have the distance fog's 0.15.
        tan = [0.9686279892921448, 0.8549020290374756, 0.6156859993934631]
        got = level_sky_fog("halo2_mcc", {**self.MODEL, "outdoor_fog": fog(tan, 0.15000000596046448, 25.0, 50.0),
                                          "sky_fog": {"color": tan, "density": 0.15000000596046448}})
        self.assertEqual(got["max_opacity"], 0.15)
        self.assertEqual(got["color"], [0.930112, 0.701102, 0.337163])
        self.assertTrue(100000.0 < got["start"] < 300000.0, got["start"])

    def test_other_games_take_it_from_the_distance_fog(self):
        # Coldsnap (Halo 1): a sky with no model is its fog's colour.
        night = fog([0.0157, 0.0784, 0.1176], 1.0, 0.0, 1023.0)
        self.assertEqual(level_sky_fog("halo_ce", {"model": None, "outdoor_fog": night})["start"], 311810.4)
        self.assertIsNone(level_sky_fog("halo_ce", {**self.MODEL, "outdoor_fog": night}))
        # Riverworld (Halo 3): the atmosphere fogs the sky object, unless its
        # dome was coloured from the sky's own light.
        haze = fog([0.7577, 0.7761, 0.9551], 0.95, 15.0, 1742.1173095703125, fogs_sky=True)
        self.assertEqual(level_sky_fog("halo3_mcc", {**self.MODEL, "outdoor_fog": haze})["start"], 530997.4)
        self.assertIsNone(level_sky_fog("halo3_mcc", {**self.MODEL, "outdoor_fog": haze, "sky_dome": True}))
        # At full density every other cache staged game's distance fog
        # covers the sky.
        for source in ("halo3_mcc", "haloreach_mcc", "halo4_mcc", "halo2a_mcc"):
            got = level_sky_fog(source, {**self.MODEL, "outdoor_fog": {**haze, "max_density": 1.0}, "sky_dome": True})
            self.assertEqual(got["start"], 530997.4)
            self.assertNotIn("max_opacity", got)


if __name__ == "__main__":
    unittest.main()
