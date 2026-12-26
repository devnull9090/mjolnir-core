"""Cluster levels, weather alternates and shared recordings on Halo 2 maps."""

import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from gen_ce_level import add_doors, ambient_sounds, bind_machine_attachments, WU_CM


class MapSounds(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        for f in ("wind_loop.wav", "rain_loop.wav", "crack.wav"):
            (self.folder / f).touch()
        wind = {"loop": "wind_loop.wav", "gain": 0.5, "gain_at_zero": 0.125}
        rain = {"loop": "rain_loop.wav", "gain": 0.25, "gain_at_zero": 0.25}
        self.data = {
            "source": "halo2_mcc", "class_tables": True,
            "sounds": {"wind": wind, "rain": rain,
                       "crack": {"files": ["crack.wav"], "min_distance": 2, "max_distance": 10}},
            "background": ["outside", "inside"],
            "background_zones": [
                {"min": [i, 0, 0], "max": [i+1, 1, 1], "sound": bed,
                 "weather": wet, "scale": scale, "fade": 0.5}
                for i, (bed, wet, scale) in enumerate([
                    ("outside", True, 1), ("outside", False, 0.4),
                    ("inside", False, 1), (None, False, 0),
                ])
            ],
            "loops": {"outside": {"tracks": [{"loop": "wind", "gain": 1},
                                             {"loop": None, "alternate_loop": "rain", "gain": 0.5}]},
                      "inside": {"tracks": [{"loop": "wind", "gain": 0.25}]},
                      "pipe": {"min_distance": 1, "max_distance": 3,
                               "details": [{"sound": "crack", "period": [2, 6]}]}},
            "emitters": [{"sound": "pipe", "pos": [1, 0, 0]}],
        }

    def level(self):
        (self.folder / "sounds.json").write_text(json.dumps(self.data), encoding="utf-8")
        return ambient_sounds(self.folder, "/Game/Sounds", lambda p: [v * WU_CM for v in p])

    def test_per_frame_sounds_keep_their_separate_anchors(self):
        (self.folder / "sounds.json").write_text(json.dumps(self.data))
        cue = {"phase": 0.2, "sound": "crack", "pos": [11, 12, 13]}
        door = {"asset": "lift", "entry": 4, "at_cm": [1, 2, 3], "seconds": 2, "cyclic": True,
                "machines": [{"node": "plate", "at_cm": [1, 2, 3], "class": "car"}],
                "blam": {"objects": [], "device_groups": []},
                "cues": [dict(cue, node="plate"), cue, dict(cue, sound="missing")]}
        file = self.folder / "doors.json"
        file.write_text(json.dumps([door]))
        level = {"blam": {"objects": []}}
        decor = [{"id": "floor", "mesh": "floor", "door_part": {"entry": 4, "node": "plate"}}]
        add_doors(level, decor, file, self.folder, "/Game/Test")
        spec, = level["doors"]
        self.assertTrue(spec["cyclic"])
        moving, fixed = spec["cues"]
        self.assertEqual(moving["machine"], {"class": "car", "offset": [10, 10, 10]})
        self.assertNotIn("machine", fixed)
        self.assertEqual(moving["phase"], fixed["phase"])
        self.assertEqual(moving["group"]["playback"][0]["inner"], 609.6)
        self.assertEqual(fixed["group"]["source"], "crack")

    def test_same_sound_across_rooms_and_sets(self):
        s = self.level()
        outside, rain, inside = s["background"]
        self.assertEqual([z["set"] for z in s["zones"]], [0, 0, 1, -1])
        self.assertEqual([z["levels"] for z in s["zones"]], [[1, 1], [0.55, 0], [1], []])
        self.assertEqual(s["zones"][0]["fade"], 0.5)
        self.assertEqual(outside["voice"], inside["voice"])
        self.assertEqual(outside["gain"], inside["peak"])
        self.assertEqual(outside["gain"], round(0.5 * 10 ** (7 / 20), 3))
        self.assertEqual(rain["gain"], round(0.125 * 10 ** (7 / 20), 3))
        self.assertEqual(rain["track"], 2)
        self.assertEqual(s["details"][0]["inner"], round(2 * WU_CM, 1))
        self.assertEqual(s["details"][0]["falloff"], round(8 * WU_CM, 1))

    def test_a_machine_moves_its_loop_and_details_together(self):
        self.data["loops"]["pipe"]["tracks"] = [{"loop": "wind", "gain": 1}]
        self.data["emitters"][0].update(machine_entry=0, node="frame", attached_to="fan")
        self.data["emitters"].append(dict(self.data["emitters"][0], machine_entry=1))
        self.data["emitters"].append(dict(self.data["emitters"][0], machine_entry=2))
        (self.folder / "sounds.json").write_text(json.dumps(self.data))
        entries = [{"asset": "fan"}, {"asset": "fan"}, {"asset": "other"}]
        moving = {}
        sounds = ambient_sounds(str(self.folder), "/Game", list, entries=entries, moving=moving)
        self.assertEqual(set(moving), {(0, "frame"), (1, "frame")})
        door = {"entry": 0, "machines": [{"class": "Rotor", "node": "frame", "at_cm": [1, -4, 1],
                                         "r_ue_mat": [[0, -1, 0], [1, 0, 0], [0, 0, 1]]}]}
        bind_machine_attachments(door, [], {}, moving)
        self.assertNotIn("machine", sounds["emitters"][0])
        bind_machine_attachments(door, [{"node": "frame", "mesh": "blade"}], {}, moving)
        for writes in (sounds["details"], sounds["emitters"]):
            self.assertEqual(writes[0]["machine"], {"class": "Rotor", "offset": [4, 0, -1]})
            self.assertEqual(writes[0]["pos"], [1, 0, 0])
            self.assertNotIn("machine", writes[1])
            self.assertNotIn("machine", writes[2])

    def test_alternate_replaces_primary_only_in_wet_zone(self):
        self.data["loops"]["outside"]["tracks"] = [{"loop": "wind", "alternate_loop": "rain", "gain": 1}]
        s = self.level()
        self.assertEqual(len(s["background"]), 3)
        self.assertEqual([z["levels"] for z in s["zones"][:2]], [[1, 0], [0, 1]])
        self.assertTrue(s["background"][0]["wave"].endswith(".rain_loop"))
        self.assertTrue(s["background"][1]["wave"].endswith(".wind_loop"))

    def test_old_h2_and_other_games_use_their_existing_mix(self):
        for game, tables, lift in [("halo2_mcc", False, 10), ("halo3_mcc", True, 10),
                                   ("haloreach_mcc", True, 10), ("halo1_mcc", True, 0)]:
            self.data.update(source=game, class_tables=tables)
            s = self.level()
            self.assertEqual(len(s["background"]), 2)
            self.assertEqual(len(s["zones"]), 3)
            self.assertNotIn("levels", s["zones"][0])
            self.assertNotIn("voice", s["background"][0])
            self.assertEqual(s["background"][0]["gain"], round(0.5 * 10 ** (lift / 20), 3))
            self.assertEqual(s["details"][0]["inner"], round(WU_CM, 1))


if __name__ == "__main__":
    unittest.main()
