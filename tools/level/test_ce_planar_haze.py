"""ce_planar_haze: a CE planar fog players spawn in becomes height fog."""
import copy
import unittest

import numpy as np

import gen_ce_level as g


def level(start_z=-1000.0, params=(0.6, 3048.0, 1219.2, 1.0), **env):
    def mat(master):
        return {"parent": f"/Game/MJOLNIR/CE/{master}.{master}", "scalars": {"FogDensity": 0.7, "FogOpaque": 21336.0},
                "vectors": {"PlanarFogPlane": [0, 0, 1, -476.3], "PlanarFogColor": [0.44, 0.54, 0.53, 1],
                            "PlanarFogParams": list(params)}}
    return {"game": "halo1", "environment": env,
            "blam": {"player_starts": [{"pos": [0, 0, 500.0]}, {"pos": [0, 0, start_z]}]},
            "decor": [{"materials": ["/Game/Rock.Rock", mat("M_CE_Environment"), mat("M_CE_EnvironmentMasked"),
                                     mat("M_CE_TransparentAdd")]}]}


class PlanarHaze(unittest.TestCase):
    def test_spawns_in_the_fog_turn_it_into_height_fog(self):
        lv = level()
        haze = g.ce_planar_haze(lv, 120000.0)
        self.assertEqual((haze["height"], haze["max_opacity"], haze["cutoff"], haze["start"]), (-476.3, 0.7, 120000, 0.0))
        mats = lv["decor"][0]["materials"]
        self.assertEqual([m["vectors"]["PlanarFogParams"][3] for m in mats[1:]], [0.0, 0.0, 1.0])
        # The atmospheric fog goes with it, as the second layer.
        self.assertEqual([m["scalars"]["FogDensity"] for m in mats[1:]], [0.0, 0.0, 0.7])
        self.assertAlmostEqual(haze["second"]["density"], 0.05643, places=4)

    def test_no_atmospheric_fog(self):
        lv = level()
        for m in lv["decor"][0]["materials"][1:]:
            m["scalars"] = {}
        haze = g.ce_planar_haze(lv, 0.0)
        self.assertNotIn("second", haze)
        self.assertEqual(haze["max_opacity"], 0.6)

    def test_left_alone(self):
        for lv in (level(start_z=0.0), level(params=(0.6, 3048.0, 1219.2, 0.0)),
                   level(sky_fog={"color": [0, 0, 0]}), level(haze={"density": 1.0})):
            before = copy.deepcopy(lv)
            self.assertIsNone(g.ce_planar_haze(lv, 0.0))
            self.assertEqual(lv, before)

    def test_fit_keeps_above_the_plane_clear(self):
        params = (0.6, 3048.0, 1219.2)
        things = [100.0, 400.0, 900.0, -700.0]
        density, falloff, rms = g.fit_height_fog(*params, things)
        self.assertLess(rms, 0.08)  # a quarter of the views from inside: the hard case

        def share(eye, point, dist):
            return float(g.height_fog_share(np.array([eye]), np.array([point]), np.array([dist]), density, falloff, 0.6)[0])
        self.assertLess(share(-500.0, -700.0, 6000.0), 0.12)  # over the plane, across 60 m
        self.assertGreater(share(900.0, 900.0, 3048.0), 0.45)  # deep inside
        self.assertAlmostEqual(share(900.0, 900.0, 0.0), 0.0)


if __name__ == "__main__":
    unittest.main()
