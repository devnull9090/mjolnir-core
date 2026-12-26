"""Halo 2 moving materials distinguish coloured light from a plasma mask."""
import json
from pathlib import Path
import tempfile
import unittest

from gen_ce_level import add_doors
from machine_instances import slot
from prop_lit import PROP_LIT, prop_lit

ROOT = "/Game/MJOLNIR/Maps/XYZ"
GLOW = f"{ROOT}/Materials/M_CE_PropLit.M_CE_PropLit"


def glowing():
    return {"parent": "/Game/MJOLNIR/CE/M_CE_Environment.M_CE_Environment",
            "scalars": {"SelfIllumAdd": 1.0, "HasSelfIllum": 1.0},
            "textures": {"SelfIllumMap": f"{ROOT}/Textures/T_screen.T_screen"},
            "h2_prop_glow": GLOW,
            "vectors": {"SelfOn0": [1.0, 1.0, 1.0, 1.0]}}


def curve(name=""):
    return {"input": name, "start": [0.1, 0.2, 0.8], "end": [0.8, 0.2, 0.1],
            "wave": [2, 0.8, 0.5], "range": [0, 1]}


class MovingGlowTests(unittest.TestCase):
    def test_coloured_image_and_plasma_mask_are_different(self):
        mat = glowing()
        lit = prop_lit(mat, {})
        self.assertEqual(lit["parent"], GLOW)
        self.assertEqual(lit["vectors"]["GlowTint"], [1, 1, 1, 1])
        self.assertNotIn("Fusion", lit["vectors"])
        self.assertNotIn("H2Glow", lit["scalars"])
        self.assertEqual(lit["textures"], mat["textures"])
        del mat["scalars"]["SelfIllumAdd"]
        coil = prop_lit(mat, {})
        self.assertEqual(coil["parent"], PROP_LIT)
        self.assertEqual(coil["vectors"]["H2Healthy"], [1, 0.38, 0.04, 1])
        self.assertEqual(coil["vectors"]["H2Damaged"], mat["vectors"]["SelfOn0"])
        self.assertEqual(coil["scalars"]["H2Glow"], 1)

    def test_old_spec_keeps_static_tint_on_shared_master(self):
        mat = dict(glowing(), h2_glow=curve())
        del mat["h2_prop_glow"]
        lit = prop_lit(mat, {})
        self.assertEqual(lit["parent"], PROP_LIT)
        self.assertEqual(lit["vectors"], {"GlowTint": mat["vectors"]["SelfOn0"]})
        self.assertNotIn("GlowDriver", lit["scalars"])
        self.assertNotIn("SelfIllumAdd", lit["scalars"])

    def test_time_and_inverted_health_are_separate_inputs(self):
        mat = dict(glowing(), h2_glow=curve())
        timed = prop_lit(mat, {})
        self.assertEqual(timed["scalars"]["GlowDriver"], 1)
        self.assertEqual(timed["vectors"]["GlowWave"], [2, 0.8, 0.5, 0])
        self.assertEqual(timed["vectors"]["GlowTint"][:3], curve()["start"])
        self.assertEqual(timed["vectors"]["GlowEnd"][:3], curve()["end"])
        mat["h2_glow"] = dict(curve("power"), wave=[6, 1, 0])
        obj = {"h2_glow_inputs": {"power": {"source": "body_vitality", "range": [1, 0.1]}}}
        powered = prop_lit(mat, obj)
        self.assertEqual(powered["scalars"]["GlowDriver"], 2)
        self.assertEqual(powered["vectors"]["GlowWave"], [6, -0.9, 1, 0])
        self.assertEqual(prop_lit(mat, {})["scalars"]["GlowDriver"], 3)

    def test_only_matching_position_slots_receive_a_live_input(self):
        mat = dict(glowing(), h2_glow=dict(curve("open"), start=[0, 0, 0], range=[-12, 12]))
        instances = []
        slot(mat, "/Game/Test", "SM_panel", 5, instances)
        instance, = instances
        self.assertEqual(instance["scalars"]["GlowDriver"], 3)
        self.assertEqual(instance["vectors"]["GlowTint"], [0, 0, 0, 1])
        self.assertEqual(instance["vectors"]["GlowRange"], [-12, 12, 0, 0])
        level = {"blam": {"objects": []}}
        meta = {"entry": 7, "node": "plate",
                "glow_slots": [{"slot": 5, "input": "open"}, {"slot": 6, "input": "missing"}]}
        decor = [{"id": "panel", "mesh": "panel", "materials": [], "door_part": meta}]
        spec = {"entry": 7, "asset": "gate", "seconds": 2, "at_cm": [1, 2, 3],
                "machines": [], "blam": {"objects": [], "device_groups": []},
                "glow_inputs": {"open": {"source": "position", "range": [0, 1]}}}
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder) / "doors.json"
            file.write_text(json.dumps([spec]))
            add_doors(level, decor, file, None, None)
        part, = level["doors"][0]["parts"]
        self.assertEqual(part["glow_slots"], [{"slot": 5, "range": [0, 1]}])
