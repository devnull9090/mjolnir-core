"""upgrade_ce_map.netgame_level (#474): a rebuild takes the netgame lanes of
a fresh level, or stops when its base level has none."""
import json
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import upgrade_ce_map  # noqa: E402

KIT = [{"name": "default", "primary": "assault_rifle"}]


def level(kit=False, sets=None, weapons=None):
    out = {"blam": {"weapons": weapons if weapons is not None else [{"type": "pistol", "pos": [1, 2, 3]}],
                    "equipment": [], "vehicles": []}}
    if kit:
        out["starting_equipment"] = KIT
    if sets is not None:
        out["spawn_sets"] = sets
    return out


class NetgameLevel(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def write(self, name, data):
        path = os.path.join(self.dir.name, name)
        with open(path, "w", encoding="utf-8") as f:
            json.dump(data, f)
        return path

    def test_a_fresh_level_gives_its_lanes(self):
        base = self.write("map.level.json", level())
        fresh = self.write("fresh.level.json", level(kit=True, sets=["spawn_set_0"]))
        out = upgrade_ce_map.netgame_level("MAP", {"netgame_level": fresh}, base)
        self.assertEqual(out, os.path.join(self.dir.name, "map.netgame.level.json"))
        with open(out, encoding="utf-8") as f:
            got = json.load(f)
        self.assertEqual(got["starting_equipment"], KIT)
        self.assertEqual(got["spawn_sets"], ["spawn_set_0"])
        # Beside the base level, which stays as it was.
        with open(base, encoding="utf-8") as f:
            self.assertNotIn("starting_equipment", json.load(f))

    def test_a_base_level_with_a_kit_needs_nothing(self):
        base = self.write("map.level.json", level(kit=True))
        self.assertEqual(upgrade_ce_map.netgame_level("MAP", {}, base), base)

    def test_no_kit_and_no_netgame_level_stops(self):
        base = self.write("map.level.json", level())
        with self.assertRaises(SystemExit) as stop:
            upgrade_ce_map.netgame_level("MAP", {}, base)
        self.assertIn("#474", str(stop.exception))

    def test_a_reason_lets_it_build_without(self):
        base = self.write("map.level.json", level())
        self.assertEqual(upgrade_ce_map.netgame_level("MAP", {"no_netgame": "protected"}, base), base)

    def test_a_missing_netgame_level_stops(self):
        base = self.write("map.level.json", level())
        with self.assertRaises(SystemExit):
            upgrade_ce_map.netgame_level("MAP", {"netgame_level": os.path.join(self.dir.name, "nope.json")}, base)

    def test_another_conversion_does_not_fit(self):
        # Its pickups are elsewhere: not this map's conversion.
        base = self.write("map.level.json", level())
        fresh = self.write("fresh.level.json", level(kit=True, weapons=[{"type": "pistol", "pos": [900, 2, 3]}]))
        with self.assertRaises(SystemExit) as stop:
            upgrade_ce_map.netgame_level("MAP", {"netgame_level": fresh}, base)
        self.assertIn("does not fit", str(stop.exception))

    def test_a_base_level_not_named_level_json(self):
        base = self.write("base_level.json", level())
        fresh = self.write("fresh.level.json", level(kit=True))
        out = upgrade_ce_map.netgame_level("MAP", {"netgame_level": fresh}, base)
        self.assertEqual(out, base + ".netgame.json")


if __name__ == "__main__":
    unittest.main()
