from collections import Counter
import json
import math
import os
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coast_water_mesh as cwm  # noqa: E402


def _make_gltf_scene(folder, tris_unreal, mat_idx_list=None, mat_names=None):
    """Build scene.gltf + scene.bin from UE cm triangles (`(x, y, z)` list of 3-tuples)."""
    pts = []
    for a, b, c in tris_unreal:
        pts.extend((a, b, c))
    verts = np.array([[p[0] / 100.0, p[2] / 100.0, p[1] / 100.0] for p in pts], dtype="<f4")
    if mat_names is None:
        mat_names = ["island_ground", "sea_floor"]
    if mat_idx_list is None:
        mat_idx_list = [0] * len(tris_unreal)

    by_mat = {}
    for ti, mi in enumerate(mat_idx_list):
        by_mat.setdefault(mi, []).extend((ti * 3, ti * 3 + 1, ti * 3 + 2))

    v_bytes = verts.tobytes()
    buf = bytearray(v_bytes)
    views = [{"buffer": 0, "byteOffset": 0, "byteLength": len(v_bytes)}]
    accs = [{"bufferView": 0, "componentType": 5126, "count": len(verts), "type": "VEC3"}]
    prims = []
    for mi, idxs in sorted(by_mat.items()):
        arr = np.array(idxs, dtype="<u4")
        raw = arr.tobytes()
        views.append({"buffer": 0, "byteOffset": len(buf), "byteLength": len(raw)})
        buf.extend(raw)
        accs.append({"bufferView": len(views) - 1, "componentType": 5125, "count": len(arr), "type": "SCALAR"})
        prims.append({"attributes": {"POSITION": 0}, "indices": len(accs) - 1, "material": mi})

    doc = {
        "buffers": [{"uri": "scene.bin", "byteLength": len(buf)}],
        "bufferViews": views,
        "accessors": accs,
        "materials": [{"name": n} for n in mat_names],
        "meshes": [{"primitives": prims}],
    }
    gltf = os.path.join(folder, "scene.gltf")
    with open(os.path.join(folder, "scene.bin"), "wb") as bf:
        bf.write(buf)
    with open(gltf, "w", encoding="utf-8") as gf:
        json.dump(doc, gf)
    return gltf


def _add_box_floor_ceil(tris, x0, x1, y0, y1, z_floor, z_ceil=None):
    """Emit upward floor (and optional downward ceiling) in glTF -> UE convention."""
    # In UE (y,z swapped), upward normal requires -cross_z > 0 -> ccw in XY means (c-a)x(b-a)=+Z in glTF
    # Wait: _rasterize_sea_band uses P = (x, z_gltf, y_gltf) = (x_ue, y_ue, z_ue) directly, so
    # upward surface has nz = cross(b-a, c-a).z / ln < -0.3 -> CCW? Cross = (1,0)x(0,1)=+Z,
    # so clockwise (0,0)-(0,1)-(1,0) has cross.z < 0!
    tris.append(((x0, y0, z_floor), (x0, y1, z_floor), (x1, y0, z_floor)))
    tris.append(((x1, y0, z_floor), (x0, y1, z_floor), (x1, y1, z_floor)))
    if z_ceil is not None:
        tris.append(((x0, y0, z_ceil), (x1, y0, z_ceil), (x0, y1, z_ceil)))
        tris.append(((x1, y0, z_ceil), (x1, y1, z_ceil), (x0, y1, z_ceil)))


class CoastWaterMeshTest(unittest.TestCase):
    def test_island_carveout_tunnel_sea_cave_and_winding_invariants(self):
        # Domain: 19200 x 19200 cm centred at (0, 0) -> [-9600, 9600]^2, sea = 0.0
        # Island platform: [-3600, 3600]^2 with roof at +800 cm (8 m above sea)
        # Dry below-sea room inside island adjacent to east shore [1500..3200, -600..600]: floor -200, ceil +200
        # Open sea cave on west edge [-3700..-2400, -400..400]: floor -250, open ceil +600 (roof > sea + 0)
        # Gentle sloped beach on north edge [-1000..1000, 3600..4200]: drops +300 -> 0 -> gets 6m runup
        # Steep cliff wall on south edge [-1000..1000, -3700..-3500]: z = +600 -> capped at 2m runup
        tris = []
        # Island plateau top (+800 cm) and hollow interior void underneath
        _add_box_floor_ceil(tris, -3600.0, 3600.0, -3600.0, 3600.0, 800.0)
        # West open sea cave: side walls close top/bottom, open mouth facing -X sea
        _add_box_floor_ceil(tris, -3800.0, -2400.0, -400.0, 400.0, -250.0, 400.0)
        # East sealed below-sea corridor with a closed outer wall at x=3600 (top=+500)
        _add_box_floor_ceil(tris, 1500.0, 3200.0, -600.0, 600.0, -200.0, 200.0)
        # Gentle beach slope on north side (+250 at y=3600 down to -50 at y=4200)
        tris.append(((-1000.0, 3600.0, 250.0), (-1000.0, 4200.0, -50.0), (1000.0, 3600.0, 250.0)))
        tris.append(((1000.0, 3600.0, 250.0), (-1000.0, 4200.0, -50.0), (1000.0, 4200.0, -50.0)))

        with tempfile.TemporaryDirectory() as tmp:
            gltf = _make_gltf_scene(tmp, tris)
            land = {"rect": [-9000.0, -9000.0, 18000.0, 18000.0]}
            coast_cfg = {"centre": [0.0, 0.0], "res": [192, 192], "cell": 100, "water": 0.0}
            out = os.path.join(tmp, "coast_water_mesh.json")
            cwm.build_coast_water_mesh(gltf, land, coast_cfg, out)

            with open(out, encoding="utf-8") as sf:
                spec = json.load(sf)
            self.assertEqual(spec["slots"], [0, 1, 2])
            self.assertEqual(spec["names"], ["coast_over", "coast_distant", "coast_under"])
            self.assertFalse(spec["nanite"])
            self.assertEqual(spec["bounds_pad_z"], 1200.0)

            pos = np.array(spec["positions"], dtype=np.float64)
            idx = np.array(spec["indices"], dtype=np.int64).reshape(-1, 3)
            sec = np.array(spec["sections"], dtype=np.int64)
            self.assertEqual(len(idx), len(sec))

            # Check exact UE5 front-face winding ((c - a) x (b - a)).z across fine, coarse, and fan tris
            a, b, c = pos[idx[:, 0]], pos[idx[:, 1]], pos[idx[:, 2]]
            cz = np.cross(c - a, b - a)[:, 2]
            self.assertTrue((cz[sec == 0] > 0).all(), "Slot 0 must wind +Z")
            self.assertTrue((cz[sec == 1] > 0).all(), "Slot 1 horizon skirt must wind +Z")
            self.assertTrue((cz[sec == 2] < 0).all(), "Slot 2 underside must wind -Z")

            # Verify zero T-junctions on the adaptive 1m / 4m transition boundary (Slot 0 + Slot 1)
            s01 = idx[(sec == 0) | (sec == 1)]
            s0_verts = np.unique(idx[sec == 0].ravel())
            xy_set = {(round(float(pos[v, 0]), 1), round(float(pos[v, 1]), 1)) for v in s0_verts}
            edges = set()
            for tri in s01:
                for u, v in ((tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])):
                    edges.add((min(int(u), int(v)), max(int(u), int(v))))
            for u, v in edges:
                pu, pv = pos[u], pos[v]
                if abs(pu[0] - pv[0]) < 1.0 and abs(pu[1] - pv[1]) > 150.0:
                    y_lo, y_hi = min(pu[1], pv[1]), max(pu[1], pv[1])
                    for my in np.arange(y_lo + 100.0, y_hi - 50.0, 100.0):
                        self.assertNotIn((round(float(pu[0]), 1), round(float(my), 1)), xy_set,
                                         "Unexpected T-junction vertex on vertical edge")
                elif abs(pu[1] - pv[1]) < 1.0 and abs(pu[0] - pv[0]) > 150.0:
                    x_lo, x_hi = min(pu[0], pv[0]), max(pu[0], pv[0])
                    for mx in np.arange(x_lo + 100.0, x_hi - 50.0, 100.0):
                        self.assertNotIn((round(float(mx), 1), round(float(pu[1]), 1)), xy_set,
                                         "Unexpected T-junction vertex on horizontal edge")

            # Check adaptive 1m shoreline resolution near south cliff (edge lengths ~100 cm)
            s0 = idx[sec == 0]
            s0_centers = (a[sec == 0] + b[sec == 0] + c[sec == 0]) / 3.0
            near_cliff = (np.abs(s0_centers[:, 0]) < 1000.0) & (s0_centers[:, 1] > -3900.0) & (s0_centers[:, 1] < -3500.0)
            self.assertTrue(near_cliff.any())
            cliff_tris = pos[s0[near_cliff]]
            min_edge = float(np.linalg.norm(cliff_tris[:, 1] - cliff_tris[:, 0], axis=1).min())
            self.assertLess(min_edge, 150.0, "Shoreline must emit 1m fine quads near cliffs")

            # Check hollow dry island center [-1200..1200, -1200..1200] has ZERO near water triangles
            in_core = ((np.abs(s0_centers[:, 0]) < 1200.0) & (np.abs(s0_centers[:, 1]) < 1200.0)).sum()
            self.assertEqual(int(in_core), 0, "Island dry interior void must have 0 water triangles")

            # Check dry below-sea corridor interior [1600..2800, -300..300] has ZERO water triangles
            in_tunnel = ((s0_centers[:, 0] > 1600.0) & (s0_centers[:, 0] < 2800.0)
                         & (np.abs(s0_centers[:, 1]) < 300.0)).sum()
            self.assertEqual(int(in_tunnel), 0, "Dry below-sea tunnel must remain excluded")

            # Check open ocean outside island & open sea cave west mouth [-3500..-2700, -300..300] are present
            in_ocean = ((s0_centers[:, 0] < -6000.0) & (s0_centers[:, 1] < -6000.0)).sum()
            in_cave = ((s0_centers[:, 0] > -3500.0) & (s0_centers[:, 0] < -2600.0)
                       & (np.abs(s0_centers[:, 1]) < 300.0)).sum()
            self.assertGreater(int(in_ocean), 0)
            self.assertGreater(int(in_cave), 0, "Open sea cave connected to ocean must keep water")

            # Horizon skirt reaches >= 20 km beyond domain
            s1_pts = pos[idx[sec == 1].ravel()]
            self.assertGreaterEqual(float(np.abs(s1_pts[:, :2]).max()), 2000000.0)

    def test_elevated_bridge_over_floor_slot_seabed_remains_wet(self):
        # Seabed uses material slot 1 (listed in coast_cfg["floor_slots"]) at z = -150 cm;
        # an elevated sky-bridge crosses over that open-bay seabed at z = +2000..+2300 cm.
        # Water directly beneath the bridge must stay wet while dry island terrain carves out.
        tris = []
        mats = []
        # Bay seabed on slot 1 covering [-600, 9600] x [-9600, 9600] at z = -150 cm
        _add_box_floor_ceil(tris, -600.0, 9600.0, -9600.0, 9600.0, -150.0)
        mats.extend([1, 1])
        # Dry island massif [-4200, -600] x [-2400, 2400] on slot 0 at z = +800 cm
        _add_box_floor_ceil(tris, -4200.0, -600.0, -2400.0, 2400.0, 800.0)
        mats.extend([0, 0])
        # Elevated bridge spanning [1200, 3600] x [-1800, 1800] at floor +2300 / underside +2000
        _add_box_floor_ceil(tris, 1200.0, 3600.0, -1800.0, 1800.0, 2300.0, 2000.0)
        mats.extend([0, 0, 0, 0])

        with tempfile.TemporaryDirectory() as tmp:
            gltf = _make_gltf_scene(tmp, tris, mat_idx_list=mats)
            land = {"rect": [-9000.0, -9000.0, 18000.0, 18000.0]}
            coast_cfg = {
                "centre": [0.0, 0.0], "res": [192, 192], "cell": 100, "water": 0.0,
                "floor_slots": [1],
            }
            out = os.path.join(tmp, "coast_water_mesh.json")
            cwm.build_coast_water_mesh(gltf, land, coast_cfg, out)
            with open(out, encoding="utf-8") as sf:
                spec = json.load(sf)

            pos = np.array(spec["positions"], dtype=np.float64)
            idx = np.array(spec["indices"], dtype=np.int64).reshape(-1, 3)
            sec = np.array(spec["sections"], dtype=np.int64)
            s0 = idx[sec == 0]
            s0_centers = (pos[s0[:, 0]] + pos[s0[:, 1]] + pos[s0[:, 2]]) / 3.0

            under_bridge = (
                (s0_centers[:, 0] > 1400.0) & (s0_centers[:, 0] < 3400.0)
                & (np.abs(s0_centers[:, 1]) < 1500.0)
            ).sum()
            in_island = (
                (s0_centers[:, 0] > -3400.0) & (s0_centers[:, 0] < -1400.0)
                & (np.abs(s0_centers[:, 1]) < 1200.0)
            ).sum()
            self.assertGreater(int(under_bridge), 0, "Open ocean under elevated bridge must stay wet")
            self.assertEqual(int(in_island), 0, "Dry island core must stay carved out")

    def test_classify_flux_ground_beaches_vs_steep_cliffs_and_overhangs(self):
        # 60x60 m grid (60x60 cells at 100 cm):
        # y < 20: open ocean (reached=True); overhang strip at (y=19, x=40..50) has land_grid = +800 cm
        # y >= 20, x < 30: gentle beach rising +20 cm/m -> capped at water + 35 cm
        # y >= 20, x >= 30: steep cliff/ramp rising +250 cm/m -> stepped 16m inward to water - 150 cm
        # plus 2 isolated low cells at (y=20, x=35..36) right in front of cliff wall -> filtered out
        ny, nx = 60, 60
        water = -1000.0
        reached = np.zeros((ny, nx), dtype=bool)
        reached[:20, :] = True

        z_raw = np.full((ny, nx), np.nan, dtype=np.float64)
        land_grid = np.full((ny, nx), water - 300.0, dtype=np.float64)
        # Shallow shoreline shelf right next to the beach (-3 cm) + overhang on reached water at (y=19, x=40..50)
        land_grid[19, :30] = water - 3.0
        land_grid[19, 40:50] = water + 800.0

        # Gentle sandy beach on left half (x < 30): +20 cm per m inland
        for y in range(20, ny):
            z_raw[y, :30] = water + 10.0 + (y - 20) * 20.0
            land_grid[y, :30] = z_raw[y, :30]

        # Steep cliff on right half (x >= 30): jumps +300 cm 2 m inland (plus 2 isolated low cells at x=35..36)
        for y in range(20, ny):
            z_raw[y, 30:] = water + (20.0 if y == 20 else 600.0)
            land_grid[y, 30:] = z_raw[y, 30:]
        z_raw[20:23, 35:37] = water + 20.0
        land_grid[20:23, 35:37] = water + 20.0

        z_out, shore_dry, beach_shore, steep_shore, steep_buf = cwm.classify_flux_ground(
            z_raw, reached, water, land_grid=land_grid
        )

        # Max height anywhere never exceeds water + 250 cm
        self.assertLessEqual(float(np.nanmax(z_out)), water + 250.0)
        # Gentle beach shore preserves natural sloped height across 12 m inland (no +35 cm plateau or cliff intrusion)
        self.assertTrue(beach_shore[20, 10])
        self.assertAlmostEqual(float(z_out[23, 10]), water + 65.0)
        self.assertAlmostEqual(float(z_out[30, 10]), water + 205.0)
        # Cliff shore + 16m inland buffer drops cleanly to water - 150 cm (no 0..100cm slivers)
        self.assertTrue(steep_shore[20, 45])
        self.assertAlmostEqual(float(z_out[20, 45]), water - 150.0)
        self.assertAlmostEqual(float(z_out[35, 45]), water - 150.0)
        # Isolated 2-cell low alcove in front of cliff wall does not survive as a fake beach
        self.assertFalse(beach_shore[20, 35])
        self.assertAlmostEqual(float(z_out[20, 35]), water - 150.0)
        # Shallow reached shoreline cell (-3 cm) stays smooth while overhang (>= water + 20) drops to -150 cm
        self.assertAlmostEqual(float(z_out[19, 10]), water - 3.0)
        self.assertAlmostEqual(float(z_out[19, 45]), water - 150.0)
        self.assertAlmostEqual(float(z_out[5, 45]), water - 300.0)

    def test_build_adaptive_heightfield_mesh_zero_tjunctions_and_mixed_nan(self):
        # 25x25 grid (24x24 cells = 6x6 coarse blocks, plus test non-multiple 27x26 with remainder strips)
        for ny, nx in ((25, 25), (27, 26)):
            z_out = np.full((ny, nx), -500.0, dtype=np.float64)
            z_out[18:, 18:] = np.nan  # mixed NaN cutout region (like non-seabed map)
            fine_mask = np.zeros((ny, nx), dtype=bool)
            fine_mask[6:10, 6:10] = True  # interior fine island

            pos_list, idx_list = cwm.build_adaptive_heightfield_mesh(z_out, fine_mask, -1000.0, -2000.0, cell=100.0)
            self.assertGreater(len(pos_list), 0)
            self.assertGreater(len(idx_list), 0)
            pos = np.array(pos_list, dtype=np.float64)
            self.assertTrue(np.isfinite(pos).all(), "All emitted vertices must be finite")
            idx = np.array(idx_list, dtype=np.int64).reshape(-1, 3)
            self.assertTrue((idx >= 0).all() and (idx < len(pos)).all())

            # Zero T-junctions on horizontal/vertical edges > 150 cm
            xy_set = {(round(float(p[0]), 1), round(float(p[1]), 1)) for p in pos}
            edges = set()
            for tri in idx:
                for u, v in ((tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])):
                    edges.add((min(int(u), int(v)), max(int(u), int(v))))
            for u, v in edges:
                pu, pv = pos[u], pos[v]
                if abs(pu[0] - pv[0]) < 1.0 and abs(pu[1] - pv[1]) > 150.0:
                    y_lo, y_hi = min(pu[1], pv[1]), max(pu[1], pv[1])
                    for my in np.arange(y_lo + 100.0, y_hi - 50.0, 100.0):
                        self.assertNotIn((round(float(pu[0]), 1), round(float(my), 1)), xy_set,
                                         "Unexpected T-junction vertex on vertical heightfield edge")
                elif abs(pu[1] - pv[1]) < 1.0 and abs(pu[0] - pv[0]) > 150.0:
                    x_lo, x_hi = min(pu[0], pv[0]), max(pu[0], pv[0])
                    for mx in np.arange(x_lo + 100.0, x_hi - 50.0, 100.0):
                        self.assertNotIn((round(float(mx), 1), round(float(pu[1]), 1)), xy_set,
                                         "Unexpected T-junction vertex on horizontal heightfield edge")


if __name__ == "__main__":
    unittest.main()
