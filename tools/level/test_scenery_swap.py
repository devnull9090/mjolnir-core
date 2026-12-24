"""Replacement tree roots, branches and leaf pivots share one ground height."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest


class InstanceTreeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def write(self, name, doc):
        path = self.root / name
        path.write_text(json.dumps(doc), encoding="utf-8")
        return path

    def swap(self, heights=(200,) * 4, hole=False, landscape=True):
        # Source origin at 5 m, bottom at 1 m. The replacement has 3 m
        # of roots below its pivot. Placing its lowest tip leaves a gap.
        tree = {"asset": "tree_pine", "kind": "scenery", "model": "tree.gltf",
                "pos": [0.5, -0.25, 5], "rot": [0, 0, 0]}
        self.write("placement.json", {"world_unit_meters": 1, "entries": [dict(tree, instance=0), tree]})
        self.write("tree.gltf", {"meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
                                 "accessors": [{"min": [-1, -4, -1], "max": [1, 16, 1]}]})
        recipes = self.write("recipes.json", {"Tree_Pine": {
            "height": 2000, "pitch": 0, "roll": 0,
            "parts": [{"mesh": "/Trunk", "off": [0, 0, 0]}, {"mesh": "/Branch", "off": [0, 0, 500]}],
            "leaves": [{"off": [10, 10, 510], "m": [[1, 0, 0], [0, 1, 0], [0, 0, 1]]}],
        }})
        bounds = self.write("bounds.json", [{"path": "/Trunk.Trunk", "min": [-40, -40, -300],
                                             "max": [40, 40, 2000]}])
        (self.root / "heights.r16").write_bytes(struct.pack("<4H", *(32768 + z for z in heights)))
        (self.root / "holes.r8").write_bytes(bytes([255 if hole else 0]) * 4)
        surface = self.write("landscape.json", {"size": 2, "heights": "heights.r16", "holes": "holes.r8",
                                               "location": [0, 0, 0], "scale": [100, 100, 128]})
        out = self.root / "out.json"
        spec = self.write("spec.json", {"slots": []})
        cmd = [sys.executable, Path(__file__).with_name("scenery_swap.py"), "swap",
               self.root, spec, recipes, bounds, out, "--staging", self.root]
        if landscape:
            cmd.extend(["--landscape", surface])
        subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)
        return json.loads(out.read_text(encoding="utf-8"))

    def test_grounded_instance_and_unchanged_placed_tree(self):
        # Triangle interpolation at (.5, .25) gives 200 cm.
        result = self.swap([100, 200, 120, 400])
        trunk, branch, placed, _ = result["decor"]
        leaf = result["leaves"]["records"][0]
        self.assertEqual(trunk["pos"], [50, 25, 180])
        self.assertEqual(branch["pos"][2], 680)
        self.assertEqual(leaf[:3], [60, 35, 690])
        self.assertEqual(leaf[16:19], trunk["pos"])
        self.assertEqual(placed["pos"], [50, 25, 500])

    def test_no_ground_or_an_unrelated_floor_keeps_the_bounds_fallback(self):
        for options in ({"hole": True}, {"landscape": False},
                        {"heights": [1600] * 4}, {"heights": [-300] * 4}):
            with self.subTest(options=options):
                result = self.swap(**options)
                self.assertEqual(result["decor"][0]["pos"][2], 380)


if __name__ == "__main__":
    unittest.main()
