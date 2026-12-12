#!/usr/bin/env python3
"""Carve Fluid Flux's coastal water mesh around islands, bases, and dry caves.

    from coast_water_mesh import build_coast_water_mesh
    build_coast_water_mesh(scene_gltf, land, coast_cfg, out_json)

Fluid Flux's BP_FluxSurface_Coastline renders an infinite Niagara plane at sea
level underneath the entire terrain shell, relying on depth culling to hide it
from above. When looking inside hollow bases or flying near below-sea geometry,
that uncut sheet spans the empty interior.

This builder flood-fills the 1 m grid from open water at sea level (keeping sea
caves open to the ocean wet while strictly excluding dry interiors and
below-sea corridors), adds a slope-aware shoreline wave run-up margin (6 m on
beaches, 2 m into cliff feet), and emits a crack-free 3-slot StaticMesh JSON
(`coast_over`, `coast_distant`, `coast_under`) ready for `build_ce_cliffs.py`.
"""
import json
import math
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
from refine_water_gltf import read_accessor  # noqa: E402


DEFAULT_HORIZON_RINGS = (1500.0, 6000.0, 24000.0, 90000.0, 250000.0, 700000.0, 2000000.0)


def _rasterize_sea_band(doc, data, sea, x0, y0, nx1, ny1, floor_slots, origin=(0.0, 0.0, 0.0)):
    """Rasterize scene.gltf triangles near `sea` onto a 100 cm (1 m) grid.

    Returns `(tops, has_top, ups, room_ups, downs)` where:
    - `tops`: (ny1, nx1) float64 array of max surface Z (cm)
    - `has_top`: (ny1, nx1) bool array where at least one solid surface exists
    - `ups`: dict `(ix, iy) -> list[float]` of upward-facing floor Zs below `sea + 2000` (all slots)
    - `room_ups`: dict `(ix, iy) -> list[float]` of non-floor_slots upward floor Zs below `sea + 2000`
    - `downs`: dict `(ix, iy) -> list[float]` of downward-facing ceiling Zs below `sea + 2000`
    """
    cell = 100.0
    tops = np.full((ny1, nx1), -np.inf, dtype=np.float64)
    has_top = np.zeros((ny1, nx1), dtype=bool)
    ups = {}
    room_ups = {}
    downs = {}
    ox, oy, oz = origin

    for mesh in doc["meshes"]:
        for prim in mesh["primitives"]:
            mat_idx = prim.get("material", -1)
            name = doc["materials"][mat_idx]["name"].lower() if mat_idx >= 0 else ""
            if any(w in name for w in ("water", "sky", "fog")):
                continue
            is_floor_slot = mat_idx in floor_slots
            pos = read_accessor(doc, data, prim["attributes"]["POSITION"]).astype(np.float64)
            P = np.stack([pos[:, 0] * 100.0 + ox, pos[:, 2] * 100.0 + oy, pos[:, 1] * 100.0 + oz], 1)
            idx = read_accessor(doc, data, prim["indices"]).reshape(-1, 3)
            T = P[idx]
            band = T[..., 2].max(1) > sea - 1500.0
            T = T[band]
            for a, b, c in T:
                n = np.cross(b - a, c - a)
                ln = math.sqrt(float(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]))
                det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
                if ln <= 0.0 or abs(det) < 1e-6:
                    continue
                nz = n[2] / ln  # glTF y/z swap flips normal: < 0 faces up, > 0 faces down
                ix0 = max(0, math.floor((min(a[0], b[0], c[0]) - x0) / cell))
                ix1 = min(nx1 - 1, math.floor((max(a[0], b[0], c[0]) - x0) / cell))
                iy0 = max(0, math.floor((min(a[1], b[1], c[1]) - y0) / cell))
                iy1 = min(ny1 - 1, math.floor((max(a[1], b[1], c[1]) - y0) / cell))
                if ix0 > ix1 or iy0 > iy1:
                    continue
                for ix in range(ix0, ix1 + 1):
                    px = x0 + (ix + 0.5) * cell
                    for iy in range(iy0, iy1 + 1):
                        py = y0 + (iy + 0.5) * cell
                        w1 = ((b[1] - c[1]) * (px - c[0]) + (c[0] - b[0]) * (py - c[1])) / det
                        w2 = ((c[1] - a[1]) * (px - c[0]) + (a[0] - c[0]) * (py - c[1])) / det
                        if min(w1, w2, 1.0 - w1 - w2) < 0.0:
                            continue
                        z = w1 * a[2] + w2 * b[2] + (1.0 - w1 - w2) * c[2]
                        if not has_top[iy, ix] or z > tops[iy, ix]:
                            tops[iy, ix] = z
                            has_top[iy, ix] = True
                        if z < sea + 2000.0:
                            if nz < -0.3:
                                fz = float(z)
                                ups.setdefault((ix, iy), []).append(fz)
                                if not is_floor_slot:
                                    room_ups.setdefault((ix, iy), []).append(fz)
                            elif nz > 0.3:
                                downs.setdefault((ix, iy), []).append(float(z))
    return tops, has_top, ups, room_ups, downs


def compute_wet_mask(doc, data, sea, x0, y0, nx1, ny1, floor_slots, runup_beach=4, runup_cliff=1,
                     origin=(0.0, 0.0, 0.0)):
    """Compute `(ny1, nx1)` boolean mask of 1 m cells that should carry coastal water."""
    tops, has_top, ups, room_ups, downs = _rasterize_sea_band(
        doc, data, sea, x0, y0, nx1, ny1, floor_slots, origin=origin
    )
    open_sea = (~has_top) | (tops < sea)

    def surface_open(ix, iy):
        dlist = downs.get((ix, iy), ())
        for f in ups.get((ix, iy), ()):
            if f < sea and all(q < f + 150.0 or q > sea for q in dlist):
                return True
        return False

    reached = np.zeros((ny1, nx1), dtype=bool)
    stack = []

    # Seed every open_sea cell that touches the domain border OR has no ceiling below sea level
    for iy in range(ny1):
        for ix in range(nx1):
            if not open_sea[iy, ix]:
                continue
            on_border = (ix == 0 or iy == 0 or ix == nx1 - 1 or iy == ny1 - 1)
            dlist = downs.get((ix, iy), ())
            if on_border or not any(q < sea for q in dlist):
                reached[iy, ix] = True
                stack.append((ix, iy))

    while stack:
        cx, cy = stack.pop()
        for qx, qy in ((cx + 1, cy), (cx - 1, cy), (cx, cy + 1), (cx, cy - 1)):
            if 0 <= qx < nx1 and 0 <= qy < ny1 and not reached[qy, qx]:
                if open_sea[qy, qx] or surface_open(qx, qy):
                    reached[qy, qx] = True
                    stack.append((qx, qy))

    # Dry below-sea enclosed rooms/tunnels are strictly excluded from run-up dilation
    dry_below_sea = np.zeros((ny1, nx1), dtype=bool)
    for (ix, iy), flist in room_ups.items():
        if reached[iy, ix]:
            continue
        dlist = downs.get((ix, iy), ())
        if not dlist:
            continue
        for f in flist:
            if f < sea + 30.0 and any(q > f + 150.0 for q in dlist):
                dry_below_sea[iy, ix] = True
                break

    wet = reached.copy()
    gentle_or_open = (~has_top) | (tops <= sea + 80.0)
    for it in range(int(runup_beach)):
        pad = np.pad(wet, 1, constant_values=False)
        dilated = wet.copy()
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx != 0 or dy != 0:
                    dilated |= pad[1 + dy:ny1 + 1 + dy, 1 + dx:nx1 + 1 + dx]
        allowed = ~dry_below_sea
        if it >= int(runup_cliff):
            allowed = allowed & gentle_or_open
        wet = wet | (dilated & allowed)

    return wet, reached


def _dilate_mask(mask, radius, pad_val=False):
    """Binary square dilation on a 2D boolean grid."""
    if radius <= 0:
        return mask.copy()
    ny, nx = mask.shape
    pad = np.pad(mask, radius, constant_values=pad_val)
    out = np.zeros_like(mask, dtype=bool)
    for dy in range(-radius, radius + 1):
        for dx in range(-radius, radius + 1):
            out |= pad[radius + dy:radius + dy + ny, radius + dx:radius + dx + nx]
    return out


def classify_flux_ground(z_raw, reached, water, land_grid=None, beach_cap=250.0,
                         steep_height=240.0, steep_radius=4, step_back=16,
                         beach_protect=12, submerge_depth=150.0):
    """Classify coastal capture proxy heights into sandy beaches vs stepped-back steep cliffs.

    Steep cliffs/ramps/banks (> `water + steep_height` within `steep_radius` cells) are
    stepped `step_back` cells inland to `water - submerge_depth` so Fluid Flux neither pushes
    WaveProfile barrels up walls nor pulls carved water boundary vertices downward into spikes.
    Genuine gentle beaches are preserved up to `water + beach_cap` so surf and foam break cleanly.
    """
    dry_mask = ~reached
    z_land = np.array(z_raw, dtype=np.float64, copy=True)
    if land_grid is not None:
        z_land = np.where(np.isfinite(z_land), z_land, land_grid)
    z_land = np.where(dry_mask & (~np.isfinite(z_land)), water + 5000.0, z_land)

    shore_dry = dry_mask & _dilate_mask(reached, 1, True)
    steep_high = dry_mask & (z_land > water + steep_height)
    steep_raw = shore_dry & _dilate_mask(steep_high, int(steep_radius), False)
    beach_raw = shore_dry & (~steep_raw)

    # Filter isolated 1-3 cell beach blips surrounded by steep cliffs.
    ny, nx = z_raw.shape
    pad_b = np.pad(beach_raw.astype(np.int32), 2, constant_values=0)
    cnt5 = np.zeros((ny, nx), dtype=np.int32)
    for dy in range(-2, 3):
        for dx in range(-2, 3):
            cnt5 += pad_b[2 + dy:2 + dy + ny, 2 + dx:2 + dx + nx]
    beach_shore = beach_raw & (cnt5 >= 4)
    steep_shore = shore_dry & (~beach_shore)

    protect_beach = _dilate_mask(beach_shore, int(beach_protect), False) & (~_dilate_mask(steep_shore, 4, False))
    steep_buf = _dilate_mask(steep_shore, int(step_back), False) & dry_mask & (~protect_beach)

    if land_grid is not None:
        seabed = np.where(
            np.isfinite(land_grid) & (land_grid < water + 20.0),
            np.minimum(land_grid, water - 1.0),
            water - submerge_depth,
        )
    else:
        seabed = np.full_like(z_raw, np.nan)
    dry_capped = np.clip(z_land - 5.0, water + 5.0, water + beach_cap)
    z_out = np.where(reached, seabed, np.where(steep_buf, water - submerge_depth, dry_capped))
    return z_out, shore_dry, beach_shore, steep_shore, steep_buf


def build_adaptive_heightfield_mesh(z_out, fine_mask, lo_x, lo_y, cell=100.0):
    """Build a crack-free, zero-T-junction adaptive 1m / 4m double-sided heightfield mesh.

    Regions flagged by `fine_mask` (or partially NaN 4x4 blocks) emit 1 m quads; flat/interior
    blocks with all-finite vertices emit 4 m quads or center-fan transitions when bordering fine
    blocks so adjacent triangles always share exact edge vertices.
    """
    ny, nx = z_out.shape
    if nx < 2 or ny < 2:
        return [], []
    if fine_mask.shape == (ny, nx):
        cell_fine = fine_mask[:-1, :-1] | fine_mask[1:, :-1] | fine_mask[:-1, 1:] | fine_mask[1:, 1:]
    else:
        cell_fine = fine_mask

    fin = np.isfinite(z_out)
    sub = 4
    nbx = (nx - 1) // sub
    nby = (ny - 1) // sub
    is_fine = np.zeros((nby, nbx), dtype=bool)
    for by in range(nby):
        y0, y1 = by * sub, (by + 1) * sub
        for bx in range(nbx):
            x0, x1 = bx * sub, (bx + 1) * sub
            block_fin = fin[y0:y1 + 1, x0:x1 + 1]
            if cell_fine[y0:y1, x0:x1].any() or (block_fin.any() and not block_fin.all()):
                is_fine[by, bx] = True

    positions = []
    vmap = {}

    def get_v(ix, iy):
        key = (ix, iy)
        vid = vmap.get(key)
        if vid is None:
            vid = len(positions)
            positions.append([
                round(float(lo_x + ix * cell), 1),
                round(float(lo_y + iy * cell), 1),
                round(float(z_out[iy, ix]), 1),
            ])
            vmap[key] = vid
        return vid

    indices = []

    def emit_double_tri(a, b, c):
        indices.extend((a, b, c, a, c, b))

    def emit_fine_quad(ix, iy):
        if not (fin[iy, ix] and fin[iy, ix + 1] and fin[iy + 1, ix] and fin[iy + 1, ix + 1]):
            return
        a = get_v(ix, iy)
        b = get_v(ix + 1, iy)
        c = get_v(ix, iy + 1)
        d = get_v(ix + 1, iy + 1)
        emit_double_tri(a, c, b)
        emit_double_tri(b, c, d)

    rem_x = (nx - 1) > nbx * sub
    rem_y = (ny - 1) > nby * sub

    for by in range(nby):
        y0, y1 = by * sub, (by + 1) * sub
        for bx in range(nbx):
            x0, x1 = bx * sub, (bx + 1) * sub
            if is_fine[by, bx]:
                for iy in range(y0, y1):
                    for ix in range(x0, x1):
                        emit_fine_quad(ix, iy)
                continue

            if not fin[y0:y1 + 1, x0:x1 + 1].all():
                continue

            south_f = by > 0 and is_fine[by - 1, bx]
            east_f = (bx + 1 < nbx and is_fine[by, bx + 1]) or (bx + 1 == nbx and rem_x)
            north_f = (by + 1 < nby and is_fine[by + 1, bx]) or (by + 1 == nby and rem_y)
            west_f = bx > 0 and is_fine[by, bx - 1]
            if not (south_f or east_f or north_f or west_f):
                a = get_v(x0, y0)
                b = get_v(x1, y0)
                c = get_v(x0, y1)
                d = get_v(x1, y1)
                emit_double_tri(a, c, b)
                emit_double_tri(b, c, d)
                continue

            ring = []
            for ix in range(x0, x1, 1 if south_f else sub):
                ring.append(get_v(ix, y0))
            for iy in range(y0, y1, 1 if east_f else sub):
                ring.append(get_v(x1, iy))
            for ix in range(x1, x0, -1 if north_f else -sub):
                ring.append(get_v(ix, y1))
            for iy in range(y1, y0, -1 if west_f else -sub):
                ring.append(get_v(x0, iy))
            ctr = get_v(x0 + sub // 2, y0 + sub // 2)
            m = len(ring)
            for k in range(m):
                emit_double_tri(ctr, ring[k], ring[(k + 1) % m])

    # Remainder cells outside complete 4x4 blocks (always emitted at 1 m resolution).
    for iy in range(nby * sub, ny - 1):
        for ix in range(nx - 1):
            emit_fine_quad(ix, iy)
    for iy in range(nby * sub):
        for ix in range(nbx * sub, nx - 1):
            emit_fine_quad(ix, iy)

    return positions, indices


def _emit_quads_and_skirts(x0, y0, width, height, sea, nx1, ny1, wet_mask, horizon_rings,
                           sub=4, shore_band_cells=4):
    """Build crack-free adaptive 1 m shoreline / 4 m offshore mesh for slots 0, 1, 2."""
    if nx1 % sub != 0 or ny1 % sub != 0:
        sub = 1
    cell_x = width / nx1
    cell_y = height / ny1
    n_qx = nx1 // sub
    n_qy = ny1 // sub

    # Dilate dry footprint by `shore_band_cells` coarse cells so all shorelines/cliffs
    # get exact 1 m quads with fan transitions to 4 m offshore cells (0 T-junctions).
    near_shore = np.zeros((n_qy, n_qx), dtype=bool)
    if sub > 1:
        has_dry = np.zeros((n_qy, n_qx), dtype=bool)
        for qy in range(n_qy):
            for qx in range(n_qx):
                if not wet_mask[qy * sub:(qy + 1) * sub, qx * sub:(qx + 1) * sub].all():
                    has_dry[qy, qx] = True
        r = int(shore_band_cells)
        pad = np.pad(has_dry, r, constant_values=False)
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                near_shore |= pad[r + dy:r + dy + n_qy, r + dx:r + dx + n_qx]
    else:
        near_shore[:, :] = True

    cx = x0 + 0.5 * width
    cy = y0 + 0.5 * height
    hx = 0.5 * width
    hy = 0.5 * height

    positions = []
    normals = []
    indices = []
    sections = []

    def add_vert(px, py, pz, nrm):
        idx = len(positions)
        positions.append([round(float(px), 2), round(float(py), 2), round(float(pz), 2)])
        normals.append(list(nrm))
        return idx

    def make_grid_getter(nrm):
        cache = {}

        def get_v(fx, fy):
            key = (fx, fy)
            v = cache.get(key)
            if v is None:
                v = add_vert(x0 + fx * cell_x, y0 + fy * cell_y, sea, nrm)
                cache[key] = v
            return v

        return get_v

    def emit_adaptive_surface(get_v, section_id, flip_winding):
        for qy in range(n_qy):
            fy0, fy1 = qy * sub, (qy + 1) * sub
            for qx in range(n_qx):
                fx0, fx1 = qx * sub, (qx + 1) * sub
                if near_shore[qy, qx]:
                    for fy in range(fy0, fy1):
                        for fx in range(fx0, fx1):
                            if not wet_mask[fy, fx]:
                                continue
                            v00 = get_v(fx, fy)
                            v10 = get_v(fx + 1, fy)
                            v01 = get_v(fx, fy + 1)
                            v11 = get_v(fx + 1, fy + 1)
                            if not flip_winding:
                                indices.extend((v00, v01, v10, v10, v01, v11))
                            else:
                                indices.extend((v00, v10, v01, v10, v11, v01))
                            sections.extend((section_id, section_id))
                    continue

                # Fully wet offshore coarse cell: fan if touching any fine near_shore neighbor
                top_f = qy > 0 and near_shore[qy - 1, qx]
                right_f = qx + 1 < n_qx and near_shore[qy, qx + 1]
                bot_f = qy + 1 < n_qy and near_shore[qy + 1, qx]
                left_f = qx > 0 and near_shore[qy, qx - 1]
                if not (top_f or right_f or bot_f or left_f):
                    v00 = get_v(fx0, fy0)
                    v10 = get_v(fx1, fy0)
                    v01 = get_v(fx0, fy1)
                    v11 = get_v(fx1, fy1)
                    if not flip_winding:
                        indices.extend((v00, v01, v10, v10, v01, v11))
                    else:
                        indices.extend((v00, v10, v01, v10, v11, v01))
                    sections.extend((section_id, section_id))
                    continue

                ring = []
                for fx in range(fx0, fx1, 1 if top_f else sub):
                    ring.append(get_v(fx, fy0))
                for fy in range(fy0, fy1, 1 if right_f else sub):
                    ring.append(get_v(fx1, fy))
                for fx in range(fx1, fx0, -1 if bot_f else -sub):
                    ring.append(get_v(fx, fy1))
                for fy in range(fy1, fy0, -1 if left_f else -sub):
                    ring.append(get_v(fx0, fy))
                ctr = get_v(fx0 + sub // 2, fy0 + sub // 2)
                m = len(ring)
                for k in range(m):
                    kn = (k + 1) % m
                    if not flip_winding:
                        indices.extend((ctr, ring[kn], ring[k]))
                    else:
                        indices.extend((ctr, ring[k], ring[kn]))
                    sections.append(section_id)

    get_up = make_grid_getter((0.0, 0.0, 1.0))
    get_down = make_grid_getter((0.0, 0.0, -1.0))

    # Slot 0: adaptive wet near-domain surface (+Z winding)
    emit_adaptive_surface(get_up, 0, False)

    # Outer domain boundary loop ordered clockwise in (X right, Y down), matching fine boundary cells
    perim_coords = []
    for qx in range(n_qx):
        s = 1 if near_shore[0, qx] else sub
        for fx in range(qx * sub, (qx + 1) * sub, s):
            perim_coords.append((fx, 0))
    for qy in range(n_qy):
        s = 1 if near_shore[qy, n_qx - 1] else sub
        for fy in range(qy * sub, (qy + 1) * sub, s):
            perim_coords.append((nx1, fy))
    for qx in range(n_qx - 1, -1, -1):
        s = 1 if near_shore[n_qy - 1, qx] else sub
        for fx in range((qx + 1) * sub, qx * sub, -s):
            perim_coords.append((fx, ny1))
    for qy in range(n_qy - 1, -1, -1):
        s = 1 if near_shore[qy, 0] else sub
        for fy in range((qy + 1) * sub, qy * sub, -s):
            perim_coords.append((0, fy))

    prev_ring = [get_up(fx, fy) for fx, fy in perim_coords]
    perim_xy = [(x0 + fx * cell_x, y0 + fy * cell_y) for fx, fy in perim_coords]
    m_perim = len(prev_ring)

    # Slot 1: distant horizon skirt rings out to 20 km+ sharing inner vertices seamlessly
    for dist in horizon_rings:
        sx = (hx + float(dist)) / hx
        sy = (hy + float(dist)) / hy
        next_ring = [add_vert(cx + (px - cx) * sx, cy + (py - cy) * sy, sea, (0.0, 0.0, 1.0))
                     for px, py in perim_xy]
        for k in range(m_perim):
            kn = (k + 1) % m_perim
            a, b, c, d = prev_ring[k], prev_ring[kn], next_ring[k], next_ring[kn]
            indices.extend((a, b, c, b, d, c))
            sections.extend((1, 1))
        prev_ring = next_ring

    # Slot 2: adaptive underside wet surface (-Z winding)
    emit_adaptive_surface(get_down, 2, True)

    return positions, normals, indices, sections


def build_coast_water_mesh(scene_gltf, land_json, coast_cfg, out_json, step=400.0,
                           runup_beach=4, runup_cliff=1, horizon_rings=DEFAULT_HORIZON_RINGS):
    """Build carved 3-slot SM_<CODE>_CoastWater mesh JSON and return `out_json`."""
    with open(scene_gltf, encoding="utf-8") as gf:
        doc = json.load(gf)
    bin_path = os.path.join(os.path.dirname(os.path.abspath(scene_gltf)), doc["buffers"][0]["uri"])
    with open(bin_path, "rb") as bf:
        data = bf.read()

    if "centre" in coast_cfg and "res" in coast_cfg:
        cx, cy = float(coast_cfg["centre"][0]), float(coast_cfg["centre"][1])
        rx, ry = int(coast_cfg["res"][0]), int(coast_cfg["res"][1])
        cell = float(coast_cfg.get("cell", 100.0))
        width = rx * cell
        height = ry * cell
        x0 = cx - 0.5 * width
        y0 = cy - 0.5 * height
    else:
        lx, ly, lw, lh = land_json["rect"]
        margin = float(coast_cfg.get("margin", 6000.0))
        cell = float(coast_cfg.get("cell", 100.0))
        rx = int(math.ceil((lw + 2.0 * margin) / cell / 32.0)) * 32
        ry = int(math.ceil((lh + 2.0 * margin) / cell / 32.0)) * 32
        width = rx * cell
        height = ry * cell
        cx = lx + 0.5 * lw
        cy = ly + 0.5 * lh
        x0 = cx - 0.5 * width
        y0 = cy - 0.5 * height

    sea = float(coast_cfg["water"])
    nx1 = max(1, int(round(width / 100.0)))
    ny1 = max(1, int(round(height / 100.0)))
    floor_slots = {int(s) - 1 for slots in (coast_cfg.get("floor") or {}).values() for s in slots}
    floor_slots |= {int(s) for s in (coast_cfg.get("floor_slots") or ())}

    wet_mask, _ = compute_wet_mask(
        doc, data, sea, x0, y0, nx1, ny1, floor_slots,
        runup_beach=runup_beach, runup_cliff=runup_cliff,
    )

    sub = max(1, int(round(float(step) / 100.0)))
    positions, normals, indices, sections = _emit_quads_and_skirts(
        x0, y0, width, height, sea, nx1, ny1, wet_mask, horizon_rings, sub=sub
    )

    spec = {
        "item": "",
        "slots": [0, 1, 2],
        "names": ["coast_over", "coast_distant", "coast_under"],
        "positions": positions,
        "normals": normals,
        "indices": indices,
        "sections": sections,
        "weight": [1.0] * len(positions),
        "nanite": False,
        "bounds_pad_z": 1200.0,
        "material": "/Engine/EngineMaterials/DefaultMaterial.DefaultMaterial",
    }
    os.makedirs(os.path.dirname(os.path.abspath(out_json)), exist_ok=True)
    with open(out_json, "w", encoding="utf-8", newline="\n") as f:
        json.dump(spec, f)

    wet_cells = int(wet_mask.sum())
    total_cells = nx1 * ny1
    carved_pct = (1.0 - wet_cells / max(1, total_cells)) * 100.0
    print(
        f"coast water: {wet_cells}/{total_cells} wet 1m cells ({carved_pct:.1f}% carved out), "
        f"{len(indices) // 3} tris -> {out_json}"
    )
    return out_json
