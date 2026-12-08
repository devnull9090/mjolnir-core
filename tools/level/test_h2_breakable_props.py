"""Tests for h2_breakable_props.py's rule: which Halo 2 props a conversion
makes crates that players can destroy, read from the staged tag data alone."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from h2_breakable_props import breakable, death_response, tag_base  # noqa: E402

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


if __name__ == "__main__":
    unittest.main()
