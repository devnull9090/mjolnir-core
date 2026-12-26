"""Tests for h2_breakable_props.py's rule: which Halo 2 props a conversion
makes crates that players can destroy, read from the staged tag data alone."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from h2_breakable_props import breakable, death_response, tag_base  # noqa: E402
from h2_sound_events import event_group, prop_waves  # noqa: E402

BLAST = {"flags": 0x100080, "effect": "effects\\x\\destroyed", "damage_effect": "damage_effects\\x_explosion",
         "sounds": ["sound\\x"]}
BREAK = {"flags": 0x80, "effect": "effects\\x\\destroyed", "damage_effect": None}
IDLE = {"flags": 1, "effect": None, "damage_effect": None}


def crate(responses, vitality=30.0, bodies=1, constraints=0, model="models/x.gltf"):
    return {"tag_class": "bloc", "asset": "scenarios\\objects\\x\\x", "model": model,
            "h2_physics": {"bodies": bodies, "constraints": constraints, "mass": 300.0, "motion": 2},
            "h2_damage": {"vitality": vitality, "responses": responses}}


class Rule(unittest.TestCase):
    def test_a_crate_that_blows_up(self):
        e = crate([IDLE, BLAST])
        self.assertTrue(breakable(e))
        self.assertEqual(death_response(e)["damage_effect"], BLAST["damage_effect"])

    def test_a_crate_that_breaks_without_a_blast(self):
        e = crate([BREAK], vitality=150.0)
        self.assertTrue(breakable(e))
        self.assertIsNone(death_response(e)["damage_effect"])

    def test_vitality_without_a_death_stays_static(self):
        # A bus or a trash can: damage info, but nothing kills it.
        self.assertFalse(breakable(crate([IDLE], vitality=100.0)))

    def test_a_death_without_vitality_stays_static(self):
        self.assertFalse(breakable(crate([BLAST], vitality=0.0)))

    def test_a_response_with_no_effect_is_not_a_death(self):
        self.assertFalse(breakable(crate([{"flags": 0x81, "effect": None}])))

    def test_jointed_props_stay_static(self):
        self.assertFalse(breakable(crate([BLAST], bodies=2)))
        self.assertFalse(breakable(crate([BLAST], constraints=1)))

    def test_a_crate_halo_2_never_moves_stays_static(self):
        e = crate([BLAST])
        del e["h2_physics"]
        self.assertFalse(breakable(e))

    def test_destructible_scenery_is_breakable_while_other_classes_and_modelless_stay_static(self):
        e = crate([BLAST])
        e["tag_class"] = "scen"
        self.assertTrue(breakable(e))
        mach = crate([BLAST])
        mach["tag_class"] = "mach"
        self.assertFalse(breakable(mach))
        self.assertFalse(breakable(crate([BLAST], model=None)))

    def test_container_names_are_the_maps_own(self):
        self.assertEqual(tag_base("LOK", "power_module"), "pakchunk986-MJOLNIRMACH-LOK-PROP-power-module")


class BlastProfile(unittest.TestCase):
    profile = {"radius": [3, 5], "core": 0, "edge": 50, "damage": [600, 800],
               "cutoff": 0, "acceleration": 0}

    def test_local_damage_on_the_prop_and_old_stages(self):
        import json
        from physics_prop_tags import BLAST as fallback, explode_args, blast_args, blast_settings, prop_parts

        death = {**BLAST, "blast": self.profile}
        self.assertEqual(prop_parts(death), "PHCD")
        self.assertEqual(prop_parts(BLAST), "PHC")
        self.assertEqual(prop_parts(BREAK), "PHC")
        self.assertEqual(blast_args(BLAST), [])
        self.assertEqual(json.loads(blast_args(death)[1]), self.profile)
        self.assertEqual(blast_settings(self.profile), ["radius=3,5", "cutoff scale=0", "AOE core radius=0",
                                                       "damage lower bound=50", "damage upper bound=600,800",
                                                       "instantaneous acceleration=0"])
        self.assertTrue(any(x.endswith("jpt!:" + fallback) for x in explode_args(15)))
        self.assertTrue(any(x.endswith("jpt!:local") for x in explode_args(15, damage_tag="local")))
        self.assertFalse(any("jpt!:" in x for x in explode_args(15, blast=False)))

    def test_bad_profiles_never_generate_partial_tags(self):
        from physics_prop_tags import blast_settings
        for value in (None, {}, {"radius": [1]},
                      {**self.profile, "radius": [2, 1]}, {**self.profile, "damage": [51, 50]},
                      {**self.profile, "edge": float("nan")}, {**self.profile, "core": "1"},
                      {**self.profile, "cutoff": False}, {**self.profile, "acceleration": float("inf")}):
            with self.subTest(value=value), self.assertRaises(ValueError):
                blast_settings(value)


class Halo2EventSounds(unittest.TestCase):
    def setUp(self):
        self.palette = {"gain": 0.1631, "min_distance": 2.0, "max_distance": 10.0, "pitch": 0.8,
                        "files": ["small1.wav", "small2.wav"]}
        self.coil = {"gain": 0.3162, "min_distance": 8.0, "max_distance": 120.0, "files": ["large.wav"]}
        self.doc = {"source": "halo2_mcc", "class_tables": ["classic"],
                    "sounds": {"small": self.palette, "large": self.coil}}

    def test_distances_and_playback_follow_the_selected_wave(self):
        group = prop_waves(self.doc, ["small", "missing", "large"], "TST")
        self.assertEqual(group["paths"], [f"/Game/MJOLNIR/Maps/TST/Sounds/{stem}.{stem}"
                                          for stem in ("small1", "small2", "large")])
        small, second, large = group["playback"]
        self.assertEqual(small, second)
        self.assertEqual((small["inner"], small["falloff"]), (609.6, 2438.4))
        self.assertEqual((large["inner"], large["falloff"]), (2438.4, 34137.6))
        self.assertAlmostEqual(small["gain"], 0.1631 * 10 ** 0.35, places=6)
        self.assertAlmostEqual(large["gain"], 0.3162 * 10 ** 0.35, places=6)
        self.assertEqual((small["pitch"], large["pitch"]), (0.8, 1.0))
        self.assertEqual(len(prop_waves(self.doc, ["small"], "TST")["playback"]), 1)

    def test_door_skips_unavailable_files_and_retains_its_mix_key(self):
        g = event_group(self.doc, ["small"], "/A", lambda f: "kept" if "2" in f else None, door=True)
        self.assertEqual(g["paths"], ["/A/kept.kept"])
        self.assertEqual(g["source"], "small")
        self.assertEqual(g["playback"][0]["pitch"], 0.8)
        self.assertIsNone(event_group(self.doc, ["large"], "/A", lambda f: None, door=True))

    def test_earlier_gain_table_and_other_games(self):
        del self.doc["class_tables"]
        group = event_group(self.doc, ["large"], "/A", door=True)
        self.assertAlmostEqual(group["playback"][0]["gain"], 0.3162 * 10 ** 0.5, places=6)
        for source in ["halo1_mcc", "halo3_mcc", "haloreach_mcc", None]:
            self.doc["source"] = source
            self.assertEqual(event_group(self.doc, ["large"], "/A", door=True),
                             {"paths": ["/A/large.large"], "gain": 0.316, "source": "large"})


if __name__ == "__main__":
    unittest.main()
