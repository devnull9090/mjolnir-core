"""Machine audio from a native H1 staging, without a game installation."""
import json
import math
import tempfile
import unittest
from pathlib import Path

from ce_sounds import emitter_motion
from gen_ce_level import ambient_sounds


class MachineSoundTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "model.bin").touch()
        (self.root / "loop.wav").touch()
        model = {"buffers": [{"uri": "model.bin"}], "nodes": [
            {"name": "base", "children": [1, 2]},
            {"name": "arm", "children": [3, 4, 5]},
            {"name": "marker_tip_0"},
            {"name": "marker_tip_1"},
            {"name": "marker_alarm_top"},
            {"name": "marker_hum"},
        ]}
        (self.root / "arm.gltf").write_text(json.dumps(model), encoding="utf-8")

        def pose(z):
            return {"q": [0, 0, 0, 1], "t": [0, 0, z], "s": 1}

        device = {"machine_type": "gear", "position_transition": 15,
                  "animation": {"frames": [[pose(0), pose(0)], [pose(0), pose(2)]]}}
        self.machine = {"kind": "machine", "asset": "arm", "model": "arm.gltf",
                        "device": device, "pos": [1, 2, 3], "rot": [math.pi / 2, 0, 0],
                        "sounds": [{"sound": "motor", "marker": "tip", "offset": [x, 0, 0]}
                                   for x in (0, 10)]}
        self.emitter = {"sound": "motor", "attached_to": "arm", "marker": "tip", "pos": [1, 12, 3]}

    def test_repeated_marker_uses_its_own_parent_and_rotated_placement(self):
        # The second machine's origin is closer than the first machine's
        # origin, but the sound is exactly at the first arm's moving tip.
        entries = [dict(self.machine, pos=[1, 11, 3]), self.machine]
        motion = emitter_motion(self.root, entries, self.emitter)
        self.assertEqual(motion["pivot"], [1, 2, 3])
        self.assertEqual(motion["t1"], [0, 0, 2])
        self.assertEqual(motion["period"], 15)
        still = dict(self.emitter, pos=[1, 2, 3])
        self.assertIsNone(emitter_motion(self.root, entries, still))

    def test_missing_or_unrelated_markers_stay_static(self):
        for marker in ("", "missing", "alarm"):
            self.assertIsNone(emitter_motion(self.root, [self.machine], dict(self.emitter, marker=marker)))
        self.assertIsNone(emitter_motion(self.root, [dict(self.machine, kind="scenery")], self.emitter))
        self.assertIsNone(emitter_motion(self.root, [dict(self.machine, asset="other")], self.emitter))
        self.assertIsNone(emitter_motion(self.root, [dict(self.machine, model="missing.gltf")], self.emitter))

    def test_native_and_precomputed_motion_reach_the_level_in_centimetres(self):
        old = {"pivot": [7, 0, 0], "t0": [0, 0, 0], "t1": [0, 0, 4],
               "s0": 1, "s1": 1, "period": 6, "position": 0}
        emitter = dict(self.emitter, marker="HUM")
        manifest = {"source": "halo1_classic", "emitters": [emitter, dict(emitter, motion=old)],
                    "loops": {"motor": {"tracks": [{"loop": "sound"}]}},
                    "sounds": {"sound": {"files": ["loop.wav"]}}}
        (self.root / "sounds.json").write_text(json.dumps(manifest), encoding="utf-8")

        def to_ue(v):
            return [round(100 + 304.8 * x, 1) for x in v]

        sounds = ambient_sounds(self.root, "/Sounds", to_ue, self.root, [self.machine])
        native, previous = sounds["emitters"]
        self.assertEqual(native["pos"], to_ue(emitter["pos"]))
        self.assertEqual(native["motion"]["pivot"], to_ue(self.machine["pos"]))
        self.assertEqual(native["motion"]["t1"], [0, 0, 609.6])
        self.assertEqual(previous["motion"]["period"], 6)
        self.assertEqual(previous["motion"]["pivot"], to_ue(old["pivot"]))
        self.assertNotIn("motion", ambient_sounds(self.root, "/Sounds", to_ue)["emitters"][0])
        manifest["source"] = "halo2_mcc"
        (self.root / "sounds.json").write_text(json.dumps(manifest), encoding="utf-8")
        other = ambient_sounds(self.root, "/Sounds", to_ue, self.root, [self.machine])
        self.assertNotIn("motion", other["emitters"][0])
