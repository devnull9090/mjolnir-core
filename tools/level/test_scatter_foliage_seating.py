import json
import math
import os
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scatter_foliage as sf  # noqa: E402


def _write_test_landscape(root, zs, holes, loc=(0.0, 0.0, 0.0), scale=(100.0, 100.0, 12.8),
                          lift=8.0, parallax_x=4.0, inland_all=True):
    n = zs.shape[0]
    hts = np.clip(np.round(32768.0 + (zs - loc[2]) * 128.0 / scale[2]), 0, 65535).astype("<u2")
    hts.tofile(os.path.join(root, "heights.r16"))
    holes.astype(np.uint8).tofile(os.path.join(root, "holes.r8"))
    doc = {
        "location": list(loc),
        "scale": list(scale),
        "size": n,
        "heights": "heights.r16",
        "holes": "holes.r8",
        "lift": lift,
        "pbr": {
            "parallax": [parallax_x, 4.0, 2500, 14],
            "inland": [0, 0, 0, 1.0] if inland_all else [300, 900, 400, 1.0],
        },
    }
    path = os.path.join(root, "landscape.json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump(doc, f)
    return path


def _make_sloped_gltf(pts_unreal, tris):
    """Build minimal in-memory glTF doc + buffer using CE y-up coordinates."""
    verts = np.array([[p[0] / 100.0, p[2] / 100.0, p[1] / 100.0] for p in pts_unreal], dtype="<f4")
    idx = np.array(tris, dtype="<u2").reshape(-1)
    v_bytes = verts.tobytes()
    i_bytes = idx.tobytes()
    data = v_bytes + i_bytes
    doc = {
        "buffers": [{"byteLength": len(data)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(v_bytes)},
            {"buffer": 0, "byteOffset": len(v_bytes), "byteLength": len(i_bytes)},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(verts), "type": "VEC3"},
            {"bufferView": 1, "componentType": 5123, "count": len(idx), "type": "SCALAR"},
        ],
        "materials": [{"name": "ground_mat"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
    }
    return doc, data


class ScatterFoliageSeatingTest(unittest.TestCase):
    def test_fog_region_copies_still_protect_the_hallway_from_cladding(self):
        # split_planar_fog adds a region to the material, including on dry floors.
        from split_planar_fog import region_name

        off = (0, 0, 0)
        spec = {"textures": [], "slots": []}
        pts = [(0, 0, 0), (0, 400, 0), (400, 400, 0), (400, 0, 0),
               (0, 0, 400), (0, 400, 400), (400, 400, 400), (400, 0, 400)]
        doc, data = _make_sloped_gltf(pts, [(0, 1, 2), (0, 2, 3), (4, 6, 5), (4, 7, 6),
                                            (0, 4, 5), (0, 5, 1)])
        for region in (-1, 1, 12):
            with self.subTest(region=region):
                doc["materials"][0]["name"] = region_name("concrete__lm3", region)
                walk = sf.WalkGrid(doc, data, off)
                self.assertTrue(walk.blocks((200, 200, 160), 80))
                self.assertTrue(sf.CoverGrid(doc, data, off).covered(200, 200, 0))
                self.assertTrue(sf.WallGrid(doc, data, off).foot(40, 200, 0))
                built = sf.PointGrid(sf.built_points(doc, data, spec, off))
                self.assertTrue(built.near(np.array([40, 200, 200]), 150))

    def test_fog_planes_and_water_still_do_not_count_as_floor(self):
        pts = [(0, 0, 0), (0, 400, 0), (400, 400, 0), (400, 0, 0)]
        doc, data = _make_sloped_gltf(pts, [(0, 1, 2), (0, 2, 3)])
        for name in ("fog_plane__nofog__lm0", "water__fog1__lm2", "sky", "mist__fog_bank"):
            with self.subTest(name=name):
                doc["materials"][0]["name"] = name
                self.assertFalse(sf.WalkGrid(doc, data, (0, 0, 0)).cells)
                self.assertEqual(len(sf.built_points(doc, data, {"textures": [], "slots": []}, (0, 0, 0))), 0)

    def test_solid_quad_exact_diagonal_split_taper_and_settle(self):
        # 3x3 landscape grid at 100 cm spacing; central quad (0,0)-(100,100) has
        # bent diagonal: z00=0, z10=10, z01=10, z11=40.
        zs = np.array([
            [0.0, 10.0, 20.0],
            [10.0, 40.0, 40.0],
            [20.0, 40.0, 40.0],
        ], dtype=np.float64)
        holes = np.zeros((3, 3), dtype=np.uint8)
        with tempfile.TemporaryDirectory() as tmp:
            path = _write_test_landscape(tmp, zs, holes, lift=8.0, parallax_x=4.0, inland_all=True)
            surf = sf.LandscapeSurface.load(path, cli_lift=6.0)
            self.assertAlmostEqual(surf.pom_sand, 1.0, places=5)
            self.assertAlmostEqual(surf.pom_grass, 2.0, places=5)

            # Lower-right triangle (tx >= ty): (0,0)-(100,0)-(100,100)
            z_a, n_a, on_a = surf.sample(70.0, 20.0, ce_z=12.5, cliff=False, recess=surf.pom_sand)
            expected_a = 0.0 + 0.7 * (10.0 - 0.0) + 0.2 * (40.0 - 10.0)  # 13.0
            dzdx_a, dzdy_a = 0.1, 0.3
            inv_a = 1.0 / math.sqrt(dzdx_a ** 2 + dzdy_a ** 2 + 1.0)
            self.assertTrue(on_a)
            self.assertAlmostEqual(z_a, expected_a - 1.0, places=3)
            self.assertLessEqual(z_a, expected_a)
            self.assertAlmostEqual(n_a[0], -dzdx_a * inv_a, places=3)
            self.assertAlmostEqual(n_a[1], -dzdy_a * inv_a, places=3)

            # Upper-left triangle (tx < ty): (0,0)-(100,100)-(0,100)
            z_b, n_b, on_b = surf.sample(20.0, 70.0, ce_z=11.5, cliff=False, recess=surf.pom_sand)
            expected_b = 0.0 + 0.7 * (10.0 - 0.0) + 0.2 * (40.0 - 10.0)  # 13.0
            dzdx_b, dzdy_b = 0.3, 0.1
            inv_b = 1.0 / math.sqrt(dzdx_b ** 2 + dzdy_b ** 2 + 1.0)
            self.assertTrue(on_b)
            self.assertAlmostEqual(z_b, expected_b - 1.0, places=3)
            self.assertAlmostEqual(n_b[0], -dzdx_b * inv_b, places=3)
            self.assertAlmostEqual(n_b[1], -dzdy_b * inv_b, places=3)

            # Tapered lift (+1.5 cm over ce_z) and settled (-20 cm below ce_z):
            z_taper, _, on_taper = surf.sample(70.0, 20.0, ce_z=expected_a - 1.5, cliff=False, recess=surf.pom_sand)
            self.assertTrue(on_taper)
            self.assertAlmostEqual(z_taper, expected_a - 1.0, places=3)

            z_settle, _, on_settle = surf.sample(70.0, 20.0, ce_z=expected_a + 20.0, cliff=False, recess=surf.pom_sand)
            self.assertTrue(on_settle)
            self.assertAlmostEqual(z_settle, expected_a - 1.0, places=3)

    def test_hole_and_border_quads_snap_to_ce_zero_lift(self):
        # Holes at y=0 edge (h00=255, h10=255, h01=0, h11=0), reproducing Shots 6/7/9
        zs = np.full((3, 3), 106.0, dtype=np.float64)
        holes = np.array([
            [255, 255, 255],
            [0, 0, 255],
            [0, 0, 0],
        ], dtype=np.uint8)
        with tempfile.TemporaryDirectory() as tmp:
            path = _write_test_landscape(tmp, zs, holes, lift=8.0, parallax_x=4.0, inland_all=False)
            surf = sf.LandscapeSurface.load(path, cli_lift=6.0)
            self.assertAlmostEqual(surf.pom_sand, 2.0, places=5)

            # Near hole edge (ty=0.2 -> h_bilin = 0.8*255 = 204 > 127.5): hole visible, snap to ce_z with 0 lift
            z_hole, norm_hole, on_hole = surf.sample(50.0, 20.0, ce_z=100.0, cliff=False, recess=surf.pom_sand)
            self.assertFalse(on_hole)
            self.assertIsNone(norm_hole)
            self.assertAlmostEqual(z_hole, 100.0, places=5)

            # Near solid half of border quad ix=1,iy=1: corners (1,1)=0,(2,1)=255,(1,2)=0,(2,2)=0 -> h_bilin=63.75 <= 127.5 -> visible!
            z_sol, _, on_sol = surf.sample(150.0, 150.0, ce_z=100.0, cliff=False, recess=surf.pom_sand)
            self.assertTrue(on_sol)
            self.assertAlmostEqual(z_sol, 104.0, places=3)

            # Inside fully solid quad ix=0,iy=1: corners (0,1)=0,(1,1)=0,(0,2)=0,(1,2)=0
            z_full, _, on_full = surf.sample(50.0, 150.0, ce_z=100.0, cliff=False, recess=surf.pom_sand)
            self.assertTrue(on_full)
            self.assertAlmostEqual(z_full, 104.0, places=3)

            # Verify fully hole quad ix=1,iy=0 also gives ce_z
            z_all_hole, _, on_all_hole = surf.sample(150.0, 50.0, ce_z=100.0, cliff=False, recess=surf.pom_sand)
            self.assertFalse(on_all_hole)
            self.assertAlmostEqual(z_all_hole, 100.0, places=5)

    def test_cliff_and_overhang_preserve_ce_z(self):
        zs = np.full((3, 3), 100.0, dtype=np.float64)
        holes = np.zeros((3, 3), dtype=np.uint8)
        with tempfile.TemporaryDirectory() as tmp:
            path = _write_test_landscape(tmp, zs, holes)
            surf = sf.LandscapeSurface.load(path, cli_lift=6.0)

            # Cliff slot always keeps ce_z
            z_c, norm_c, on_c = surf.sample(50.0, 50.0, ce_z=105.0, cliff=True, recess=surf.pom_grass)
            self.assertFalse(on_c)
            self.assertIsNone(norm_c)
            self.assertAlmostEqual(z_c, 105.0, places=5)

            # Upper bridge / plateau (> 50 cm above landscape) keeps ce_z, never pulled down
            z_over, norm_over, on_over = surf.sample(50.0, 50.0, ce_z=350.0, cliff=False, recess=surf.pom_sand)
            self.assertFalse(on_over)
            self.assertIsNone(norm_over)
            self.assertAlmostEqual(z_over, 350.0, places=5)

    def test_walk_grid_planar_height_exact_on_slope(self):
        # Single sloped plane z = 0.3 * x (100 cm cell scale, slope 0.3)
        # Keep winding matching glTF -> UE (-n[2] > 0)
        pts = [
            (0.0, 0.0, 0.0),
            (0.0, 400.0, 0.0),
            (400.0, 400.0, 120.0),
            (400.0, 0.0, 120.0),
        ]
        doc, data = _make_sloped_gltf(pts, [(0, 1, 2), (0, 2, 3)])
        wg = sf.WalkGrid(doc, data, (0.0, 0.0, 0.0))
        for x in (105.0, 125.0, 145.0):
            hz = wg.height_at(x, 125.0, ref_z=0.3 * x)
            self.assertIsNotNone(hz)
            self.assertAlmostEqual(hz, 0.3 * x, places=3)

    def test_rim_drop_seats_convex_ridge_and_rejects_cliff_drop(self):
        # 5x5 grid with peak at centre (200, 200) dropping 3 cm outward at 100 cm ring
        zs = np.array([
            [94.0, 96.0, 97.0, 96.0, 94.0],
            [96.0, 97.0, 98.0, 97.0, 96.0],
            [97.0, 98.0, 100.0, 98.0, 97.0],
            [96.0, 97.0, 98.0, 97.0, 96.0],
            [94.0, 96.0, 97.0, 96.0, 94.0],
        ], dtype=np.float64)
        holes = np.zeros((5, 5), dtype=np.uint8)
        with tempfile.TemporaryDirectory() as tmp:
            path = _write_test_landscape(tmp, zs, holes, parallax_x=0.0)
            surf = sf.LandscapeSurface.load(path, cli_lift=6.0)
            # At centre (200, 200), z = 100.0, flat tilt (0, 0), radius 50 cm:
            # 4 axis rim points are at linear midpoint (99.0 cm -> drop 1.0 cm),
            # 4 diagonal rim points are ~35.35 cm along both axes (tx=0.3535, ty=0.3535 -> 98.94 cm -> drop ~1.06 cm).
            drop = sf.rim_drop(200.0, 200.0, 100.0, (0.0, 0.0), 50.0, surface=surf, walk=None, recess=0.0)
            self.assertIsNotNone(drop)
            self.assertAlmostEqual(drop, math.sqrt(2.0), places=3)

            # Steep drop-off beyond threshold is detectable by caller (down > max_drop)
            drop_big = sf.rim_drop(200.0, 200.0, 100.0, (0.0, 0.0), 150.0, surface=surf, walk=None, recess=0.0)
            self.assertGreater(drop_big, 3.0)

            # Missing surface beyond grid edge returns None (out of bounds + no WalkGrid)
            drop_oob = sf.rim_drop(200.0, 200.0, 100.0, (0.0, 0.0), 300.0, surface=surf, walk=None, recess=0.0)
            self.assertIsNone(drop_oob)

    def test_rigid_rules_schema_and_dry_branches_sink(self):
        required = {
            "RULES": ("pebbles", "driftwood", "shells", "stones", "rocky ground"),
            "DESERT_RULES": ("pebbles", "stones", "dead wood", "foot rubble", "slabs"),
            "COAST_RULES": ("pebbles", "driftwood", "shells", "stones", "rocky ground", "limestone", "drift branches"),
            "SNOW_RULES": ("snow stones", "foot rubble"),
        }
        rule_sets = {
            "RULES": sf.RULES,
            "DESERT_RULES": sf.DESERT_RULES,
            "COAST_RULES": sf.COAST_RULES,
            "SNOW_RULES": sf.SNOW_RULES,
        }
        for set_name, names in required.items():
            by_name = {r["name"]: r for r in rule_sets[set_name]}
            for name in names:
                self.assertIn(name, by_name, f"{name} missing from {set_name}")
                seat = by_name[name].get("seat")
                self.assertIsInstance(seat, list, f"{set_name}.{name} missing seat")
                self.assertEqual(len(seat), 2)
                self.assertGreater(seat[0], 0.0)
                self.assertGreater(seat[1], 0.0)
        dry = next(r for r in sf.RULES if r["name"] == "driftwood")
        by_mesh = {m[0].rsplit("/", 1)[-1]: m[3] for m in dry["meshes"]}
        self.assertGreater(by_mesh["SM_DryBranches_02"], 0.0)
        self.assertLess(by_mesh["SM_DryBranches_02"], 1.0)

    def test_giant_map_grids_and_density_scale_bound_memory(self):
        # Normal-sized ground area keeps 1.0x density and default cell size
        self.assertEqual(sf.giant_density_scale(100_000.0), 1.0)
        self.assertEqual(sf.giant_density_scale(sf.NORMAL_GROUND_AREA_M2), 1.0)
        self.assertAlmostEqual(sf.giant_density_scale(3_500_000.0), 0.1, places=6)
        self.assertEqual(sf.giant_density_scale(10_000_000.0, 0.0), 1.0)

        # Synthetic 40 km^2 (~6.3km x 6.3km, 4x4 grid) walkable mesh: WalkGrid auto-scales cell size
        # beyond 50 cm instead of allocating >160M dict entries, keeping cell count <= MAX_GRID_CELLS.
        # Keep winding matching glTF -> UE (-n[2] > 0).
        s = 632_500.0  # cm (6325 m) -> 40.005 km^2
        n_div = 4
        pts = [(ix * s / n_div, iy * s / n_div, 0.0) for iy in range(n_div + 1) for ix in range(n_div + 1)]
        up_tris, dn_tris = [], []
        for iy in range(n_div):
            for ix in range(n_div):
                a = iy * (n_div + 1) + ix
                b = a + 1
                c = a + (n_div + 1)
                d = c + 1
                up_tris.extend([(a, c, d), (a, d, b)])
                dn_tris.extend([(a, d, c), (a, b, d)])
        doc, data = _make_sloped_gltf(pts, up_tris)
        wg = sf.WalkGrid(doc, data, (0.0, 0.0, 0.0))
        self.assertGreater(wg.cell, 50.0)
        self.assertGreater(len(wg.cells), 0)
        self.assertLessEqual(len(wg.cells), sf.MAX_GRID_CELLS)

        # Downward roof spanning 40 km^2 triggers CoverGrid adaptive cell sizing without OOM
        doc_roof, data_roof = _make_sloped_gltf(pts, dn_tris)
        cg = sf.CoverGrid(doc_roof, data_roof, (0.0, 0.0, 0.0))
        self.assertGreater(cg.cell, 100.0)
        self.assertGreater(len(cg.top), 0)
        self.assertLessEqual(len(cg.top), sf.MAX_GRID_CELLS)


if __name__ == "__main__":
    unittest.main()
