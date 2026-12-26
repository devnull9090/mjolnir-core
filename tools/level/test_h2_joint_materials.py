"""Integration checks for shared placement masks and per-surface hit materials."""

import contextlib
import io
import json
from pathlib import Path
import struct
import sys
from tempfile import TemporaryDirectory
from unittest import TestCase
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import h2_jointed as hinge  # noqa: E402
import merge_ce_collision as collision  # noqa: E402
from h2_breakable_props import plan  # noqa: E402
from h2_joint_tags import model  # noqa: E402
from test_h2_joint_tags import assembly  # noqa: E402
from test_h2_jointed import triangle  # noqa: E402
from test_multi_bsp import _write_collision  # noqa: E402


class JointMaterialTests(TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        _write_collision(self.root, 0, [], [])
        self.write("materials", {})
        tri = [0, 0, 0, 1, 0, 0, 0, 1, 0]
        self.write("fixed", {"triangles": tri + [0] * 9 + tri,
                             "surface_flags": [0xC4, 0, 0x82],
                             "surface_materials": ["hard_metal_thin", "unused", "tough_inorganic_rubber"]})

        # Both parts look metallic. Only the support has a live damage
        # section. Resolving global material names must not merge the two.
        rig = assembly()
        rig["materials"][0]["section"] = 0
        rig["materials"].append({"game_material": "hard_metal_thin", "section": 1})
        rig["collision"][2].update(region="support", material=1)
        rig["release"].update(region="support", state=4, section=1, section_count=2, indirect=1, threshold=0.75)
        for part in rig["collision"]:
            label = f"part{part['node']}"
            part["bsp"] = label + ".json"
            self.write(label, {"bin": label + ".bin", "array_order": ["surfaces"]})
            self.surface(label, part["material"])

        entries = [{"kind": "scenery", "collision": "fixed.json", "asset": "panel", "pos": [x, 0, 0]}
                   for x in (10, 20, 30, 40)]
        entries[1].update(tag_class="bloc", asset="hanger", model="hanger.gltf", h2_jointed=rig)
        entries[2].update(asset="wheel", h2_motion={"axis": [0, 1, 0]})
        entries[3].update(asset="fan", h2_motion={"axis": [0, 1, 0]})
        self.write("placement", {"entries": entries})
        self.write("machines", {"wheel": {"collision": True}, "fan": {"collision": False}})

    def write(self, label, doc):
        (self.root / (label + ".json")).write_text(json.dumps(doc), encoding="utf-8")

    def surface(self, label, material):
        face = struct.pack(collision.FORMATS["surfaces"], 0, 0, 1, -1, material)
        (self.root / (label + ".bin")).write_bytes(struct.pack("<I", 1) + face)

    def merge(self, jointed):
        parts = [triangle() for _ in range(3)]
        for i, part in enumerate(parts):
            part["node"][:] = i
        gltf = {"nodes": [{"children": [1, 2]}, {}, {}]}
        out = self.root / "scene.json"
        props = self.root / "props"
        argv = ["merge_ce_collision.py", str(self.root), str(out), "--extra", str(props / "collision.json"),
                "--sim-machines", str(self.root / "machines.json")]
        with contextlib.redirect_stdout(io.StringIO()), patch.object(sys, "argv", argv), \
                patch.object(hinge.scene, "load_gltf", return_value=(gltf, b"")), \
                patch.object(hinge.scene, "primitives", return_value=parts):
            spec = plan(self.root, props, "TST", jointed=jointed)
            collision.main()
        meta, _, arrays = collision.load_collision_arrays(self.root, out)
        rows = [(arrays["vertices"][arrays["edges"][s[1]][0]][0], s[2], meta["materials"][s[4]]["game_material"])
                for s in arrays["surfaces"]]
        return spec, rows

    def test_only_live_placements_leave_the_bsp_and_retain_their_damage_indices(self):
        def fixed(x):
            return [(x, 5, "hard_metal_thin"), (x, 3, "tough_inorganic_rubber")]

        stock, surfaces = self.merge(False)
        self.assertEqual(stock["skip_entries"], [])
        self.assertEqual(surfaces, fixed(10) + fixed(20) + fixed(40))
        live, surfaces = self.merge(True)
        self.assertEqual(live["skip_entries"], [1])
        self.assertEqual(surfaces, fixed(10) + fixed(40))
        kind, = live["types"]
        self.assertEqual([p["material"] for p in kind["parts"]], [0, 0, 1])
        _, fields = model(kind["jointed"], "test")
        self.assertIn("model materials[0].damage section=none", fields)
        self.assertIn("model materials[1].damage section=#0", fields)

    def test_duplicate_material_names_do_not_hide_a_wrong_projectile_target(self):
        self.surface("part2", 0)
        with self.assertRaisesRegex(ValueError, "mixed damage sections"):
            self.merge(True)
        self.assertFalse((self.root / "props" / "collision.json").exists())
