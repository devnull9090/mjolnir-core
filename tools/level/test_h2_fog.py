"""The atmospheric ramp and the three ways a triangle can meet planar fog."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

import numpy as np

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from split_breakable_glass import WU_M, accessor
from test_multi_bsp import _write_gltf


class FogRegions(unittest.TestCase):
    def test_shared_surface_crosses_a_plane_a_full_cluster_and_a_dry_leaf(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "bsp").mkdir()
            # Three leaves, then solid. The first two deliberately map
            # to clusters in the opposite order. Only one of the two
            # faces in solid falls in a fog cluster's bounding box.
            leaf = 1 << 31
            raw = struct.pack("<11I12f", 3, 0, leaf, 1, 1, leaf + 1, 2, 2, leaf + 2, 0xFFFFFFFF, 3,
                              1, 0, 0, 0, 1, 0, 0, 2, 1, 0, 0, 4)
            (root / "tree.bin").write_bytes(raw)
            (root / "bsp/collision_0.json").write_text('{"bin":"tree.bin"}')
            fog = {"opaque_depth": 5, "opaque_distance": 20, "max_density": 0.7,
                   "cluster_count": 3, "leaf_clusters": [1, 0, 2]}
            plane = dict(fog, plane=[0, 0, 1, 3], color=[1, 0, 0], clusters=[0])
            full = dict(fog, color=[0, 0, 1], clusters=[1], cluster_bounds=[[4, 6, -1, 1, -1, 1]])
            (root / "fog.json").write_text(json.dumps({"planes": [plane], "volumes": [full]}))
            air = {"max_density": 0.6, "start_distance": 2, "opaque_distance": 10, "color": [1, 1, 0]}
            (root / "placement.json").write_text(json.dumps({"entries": [{"kind": "sky", "outdoor_fog": air}]}))
            shader = {"shader_class": "shad", "base_map": None, "detail": {}, "fogged": True}
            (root / "materials.json").write_text(json.dumps({"wall": {"shader": shader}}))
            scene = root / "scene.gltf"
            pos = np.array([[x, y, z] for x in (-1, 1, 3, 5, 7) for y, z in ((0, 0), (0, 1), (1, 0))]) * WU_M
            nrm = np.array([[1, 0, 0]] * len(pos))
            uv = np.zeros((len(pos), 2))
            _write_gltf(str(scene), "scene.bin", pos, nrm, uv, uv, nrm, np.arange(len(pos)),
                        "wall__lm0", {"material": "wall"})
            subprocess.run([sys.executable, HERE / "split_planar_fog.py", root, scene], check=True)
            doc, bins = json.loads(scene.read_bytes()), [(root / "scene.bin").read_bytes()]
            faces = {doc["materials"][p["material"]]["name"]: accessor(doc, bins, p["indices"]).tolist()
                     for p in doc["meshes"][0]["primitives"]}
            self.assertEqual(faces, {"wall__fog1__lm0": [0, 1, 2, 9, 10, 11], "wall__lm0": [3, 4, 5],
                                     "wall__nofog__lm0": [6, 7, 8, 12, 13, 14]})
            for game in ("halo2_mcc", "halo1_mcc", "halo3_mcc"):
                (root / "manifest.json").write_text(json.dumps({"source": game}))
                spec = root / "spec.json"
                subprocess.run([sys.executable, HERE / "ce_material_spec.py", root, "test", spec, scene], check=True)
                slots = json.loads(spec.read_bytes())["slots"]
                self.assertEqual(len(slots), 3)
                vectors = {}
                for s in slots:
                    params = s["material"]
                    self.assertEqual(params["scalars"]["FogDensity"], 0.6)
                    self.assertEqual(params["scalars"].get("FogCurve"), 1.0 if game == "halo2_mcc" else None)
                    vectors[s["name"]] = params["vectors"]
                self.assertNotIn("PlanarFogPlane", vectors["wall__nofog__lm0"])
                self.assertEqual(vectors["wall__lm0"]["PlanarFogPlane"][:3], [0, 0, 1])
                whole = vectors["wall__fog1__lm0"]
                self.assertEqual(whole["PlanarFogPlane"][:3], [0, 0, 0])
                self.assertEqual(whole["PlanarFogPlane"][3], whole["PlanarFogParams"][2])
                self.assertEqual(whole["PlanarFogColor"][:3], [0, 0, 1])


if __name__ == "__main__":
    unittest.main()
