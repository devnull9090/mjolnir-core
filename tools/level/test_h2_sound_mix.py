"""Cluster levels, weather alternates and listener-relative sounds on Halo 2 maps."""

import json
import math
from pathlib import Path
import struct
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

    def rooms(self):
        (self.folder / "sounds.json").write_text(json.dumps(self.data))
        return ambient_sounds(self.folder, "/Game/Sounds",
                              lambda p: [5 + p[0] * WU_CM, 1 - p[1] * WU_CM, 1 + p[2] * WU_CM],
                              staging=self.folder)

    def stage_rooms(self):
        # Zone order need not match cluster or leaf order. Leave one
        # cluster without a box, as in the shipped Halo 2 maps.
        for area, cluster in zip(self.data["background_zones"], [2, 1, 4, 0]):
            area.update(bsp_index=0, cluster=cluster)
        folder = self.folder / "bsp"
        folder.mkdir()
        (folder / "clusters_0.json").write_text(json.dumps({"leaf_clusters": [4, 0, 1, -1, 3]}))
        leaf = -0x80000000
        nodes = [(0, leaf, 1), (1, leaf + 1, 2), (2, leaf + 2, 3),
                 (1, leaf + 3, 4), (0, leaf + 4, -1)]
        planes = [(0, 1, 0, 0), (1, 0, 0, 0), (0, 0, 1, 0.375)]
        data = (struct.pack("<I", len(nodes)) + b"".join(struct.pack("<iii", *n) for n in nodes)
                + struct.pack("<I", len(planes)) + b"".join(struct.pack("<ffff", *p) for p in planes)
                + struct.pack("<I", 5))
        (folder / "collision_0.bin").write_bytes(data)
        return folder

    def test_sound_bsp_follows_leaf_clusters_and_preserves_missing_slots(self):
        self.stage_rooms()
        before = self.level()
        self.assertNotIn("room_bsp", before)
        rooms = self.rooms()
        tree = rooms.pop("room_bsp")
        self.assertEqual(tree["origin"], [5, 1, 1])
        self.assertEqual(list(struct.iter_unpack("<Hhh", bytes.fromhex(tree["nodes"]))),
                         [(0, -3, 2), (1, -4, 3), (2, -2, 4), (1, 0, 5), (0, 0, 0)])
        self.assertEqual(list(struct.iter_unpack("<ffff", bytes.fromhex(tree["planes"]))),
                         [(0, 1, 0, 0), (1, 0, 0, 0), (0, 0, 1, 0.375)])
        self.assertEqual(rooms["zones"][3]["set"], -1)
        self.assertEqual(rooms["background"], before["background"])

    def test_sound_bsp_keeps_different_levels_in_one_set_but_skips_a_constant_mix(self):
        self.stage_rooms()
        zones = self.data["background_zones"]
        for z in zones:
            z.update(sound="outside", weather=False)
        self.assertIn("room_bsp", self.rooms())
        for z in zones:
            z.update(scale=1)
        self.assertNotIn("room_bsp", self.rooms())

    def test_sound_bsp_falls_back_on_legacy_partial_or_mismatched_staging(self):
        self.assertNotIn("room_bsp", self.rooms())
        folder = self.stage_rooms()
        zones = self.data["background_zones"]
        zones[0]["bsp_index"] = 1
        self.assertNotIn("room_bsp", self.rooms())
        zones[0]["bsp_index"] = 0
        path = folder / "collision_0.bin"
        raw = path.read_bytes()
        for bad in [raw[:8], raw[:-1], raw[:-4] + struct.pack("<I", 6),
                    struct.pack("<I", 32768) + raw[4:], raw[:4] + struct.pack("<I", 3) + raw[8:],
                    raw[:-8] + struct.pack("<f", float("nan")) + raw[-4:]]:
            path.write_bytes(bad)
            self.assertNotIn("room_bsp", self.rooms())
        path.write_bytes(raw)
        (folder / "clusters_0.json").write_text("{}")
        self.assertNotIn("room_bsp", self.rooms())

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

    def test_sound_cones_are_per_placement_for_loops_and_details(self):
        self.data["loops"]["pipe"]["tracks"] = [{"loop": "wind"}]
        source = self.data["emitters"][0]
        self.data["emitters"].append(dict(source, pos=[0, 0, 1]))
        source["cone"] = {"forward": [0, 0.6, 0.8], "inner": math.radians(89),
                          "outer": math.radians(90), "gain": 0.125}
        result = self.level()
        for key in ("emitters", "details"):
            aimed, plain = result[key]
            self.assertEqual(aimed["cone"], {"pitch": 53.130102, "yaw": -90,
                                             "inner": 89, "outer": 90, "gain": 0.125})
            self.assertNotIn("cone", plain)
            self.assertEqual(aimed["gain"], plain["gain"])
        self.assertNotEqual(result["emitters"][0]["inner"], result["details"][0]["inner"])
        self.data["source"] = "halo3_mcc"
        self.assertNotIn("cone", self.level()["emitters"][0])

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

    def test_detail_offsets_and_variation_are_for_backgrounds_only(self):
        sound = self.data["sounds"]["crack"]
        sound.update(channels=2, pitch_cents=[-500, -1200], gain_range_db=-6)
        detail = self.data["loops"]["pipe"]["details"][0]
        detail.update(immediate=True, distance=[0.5, 0.75], yaw=[0.5, 1.5], pitch=[-0.5, 0.25])
        self.data["loops"]["outside"]["details"] = [detail]
        background, placed = self.level()["details"]
        self.assertEqual(background["set"], 0)
        self.assertEqual(background["period"], [2, 6])
        self.assertEqual(background["listener"], {
            "immediate": True, "pitch_cents": [-500, -1200], "gain_range_db": -6,
            "yaw": [-0.5, -1.5], "elevation": [-0.5, 0.25], "distance": [152.4, 228.6],
            "inner": 609.6, "outer": 3048, "stereo": True,
        })
        self.assertEqual(placed["pos"], [WU_CM, 0, 0])
        self.assertNotIn("listener", placed)
        detail.update(distance=[0, 0], immediate=False)
        sound.update(pitch_cents=[0, 0], gain_range_db=0)
        self.assertEqual(self.level()["details"][0]["listener"], {"immediate": False})
        for game in ("halo1_mcc", "halo3_mcc", "haloreach_mcc"):
            self.data["source"] = game
            self.assertNotIn("listener", self.level()["details"][0])
        self.data["source"] = "halo2_mcc"
        del detail["immediate"]
        self.assertNotIn("listener", self.level()["details"][0])

    def test_only_omit_an_entirely_inaudible_interval(self):
        self.data["emitters"] = []
        sound = self.data["sounds"]["crack"]
        sound.update(channels=1, pitch_cents=[0, 0], gain_range_db=0)
        detail = {"sound": "crack", "period": [1, 2], "immediate": False,
                  "yaw": [-2, 2], "pitch": [-1, 1]}
        self.data["loops"]["outside"]["details"] = [detail]
        for near, far, distance, audible in [
            (0.9, 5, [25, 30], False), (0.9, 5, [5, 8], False), (0.9, 5, [6, 4], True),
            (50, 30, [25, 30], False), (50, 30, [30, 32], True), (5, 5, [5, 5], False),
        ]:
            with self.subTest(near=near, far=far, distance=distance):
                sound.update(min_distance=near, max_distance=far)
                detail["distance"] = distance
                self.assertEqual("details" in self.level(), audible)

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
        self.stage_rooms()
        for game, tables, lift in [("halo2_mcc", False, 10), ("halo3_mcc", True, 10),
                                   ("haloreach_mcc", True, 10), ("halo1_mcc", True, 0)]:
            self.data.update(source=game, class_tables=tables)
            s = self.rooms()
            self.assertNotIn("room_bsp", s)
            self.assertEqual(len(s["background"]), 2)
            self.assertEqual(len(s["zones"]), 3)
            self.assertNotIn("levels", s["zones"][0])
            self.assertNotIn("voice", s["background"][0])
            self.assertEqual(s["background"][0]["gain"], round(0.5 * 10 ** (lift / 20), 3))
            self.assertEqual(s["details"][0]["inner"], round(WU_CM, 1))


if __name__ == "__main__":
    unittest.main()
