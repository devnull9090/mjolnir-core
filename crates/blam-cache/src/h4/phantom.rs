//! Gen 4 (`Halo 4` + `H2A MP`) pushing physics phantoms (`lifts`) for placed
//! objects (`scen`, `bloc`, `eqip`, `mach`, `ctrl`, `vehi`, `weap`), emitted in
//! the Halo 2 / Halo 3 `lifts` vocabulary consumed by `MJOLNIRLevelLoader`.
//!
//! Layout verified on live MCC maps (`halo4/maps/z11_valhalla.map`,
//! `groundhog/maps/ca_ascension.map`, `groundhog/maps/ca_lockout.map`):
//!
//! - `object + 0x64`: `hlmt` TagRef; `hlmt + 0x00`: `mode` TagRef;
//!   `hlmt + 0x30`: `phmo` TagRef.
//! - `phmo`:
//!   - `+0x38`: `phantom_types` (stride `0x74`):
//!     - `+0x00`: `u32` flags (`1 << 2` negates gravity, `1 << 3` ignores players,
//!       `1 << 5` ignores bipeds)
//!     - `+0x0C`: `u32` marker `string_id`
//!     - `+0x24, +0x28`: `center` `[accel, max_vel]`
//!     - `+0x2C, +0x30`: `axis` `[accel, max_vel]`
//!     - `+0x34, +0x38`: `direction` `[accel, max_vel]`
//!   - `+0x68`: `materials` (stride `0x10`: `i16 phantom_type @ +0x0C`, `-1` for solid)
//!   - `+0x8C`: `capsules` (stride `0x70`: `i16 material @ +0x04`, `f32 radius @ +0x40`,
//!     `[f32; 3] a @ +0x50`, `[f32; 3] b @ +0x60`)
//!   - `+0x98`: `boxes` (stride `0xE0`: `i16 material @ +0x04`, `half @ +0x50`,
//!     rotation rows `0xA0 / 0xB0 / 0xC0`, `center @ +0xD0`)
//!   - `+0xB0`: `polyhedra` (stride `0xA0`: `i16 material @ +0x04`, `half @ +0x50`,
//!     `center @ +0x60`, `u32 plane_count @ +0x90`)
//!   - `+0xC8`: `plane_equations` (stride `0x10`: `[f32; 4]`) — indexed cumulatively
//!     across every polyhedron in `+0xB0` (including earlier solid hulls).
//! - `mode + 0x3C`: `marker_groups` (stride `0x10`: `u32` name `string_id @ +0x00`,
//!   `markers` block `@ +0x04` with stride `0x30`: `translation @ +0x04`,
//!   quaternion `(i, j, k, w) @ +0x10`).

use serde_json::{json, Value};

use crate::h2::Group;

use super::cache::{f32_at, i16_at, u32_at, CacheFile};

const NEGATES_GRAVITY: u32 = 1 << 2;
const IGNORES_PLAYERS: u32 = 1 << 3;
const IGNORES_BIPEDS: u32 = 1 << 5;

fn clean_f32(x: f32) -> f32 {
    if !x.is_finite() || x == 0.0 {
        0.0
    } else {
        x
    }
}

fn vec3_at(b: &[u8], o: usize) -> Option<[f32; 3]> {
    Some([
        clean_f32(f32_at(b, o)?),
        clean_f32(f32_at(b, o.checked_add(4)?)?),
        clean_f32(f32_at(b, o.checked_add(8)?)?),
    ])
}

fn quat_at(b: &[u8], o: usize) -> Option<[f32; 4]> {
    Some([
        clean_f32(f32_at(b, o)?),
        clean_f32(f32_at(b, o.checked_add(4)?)?),
        clean_f32(f32_at(b, o.checked_add(8)?)?),
        clean_f32(f32_at(b, o.checked_add(12)?)?),
    ])
}

fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn normalize_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let l = length(v);
    if l.is_finite() && l > 1e-6 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        fallback
    }
}

fn round(v: [f32; 3]) -> [f32; 3] {
    v.map(|x| {
        let r = (clean_f32(x) * 10000.0).round() / 10000.0;
        if r == 0.0 { 0.0 } else { r }
    })
}

/// Rotate `v` by quaternion `(i, j, k, w)`.
pub(crate) fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [x, y, z, w] = q;
    let c = [y * v[2] - z * v[1], z * v[0] - x * v[2], x * v[1] - y * v[0]];
    let cc = [y * c[2] - z * c[1], z * c[0] - x * c[2], x * c[1] - y * c[0]];
    [
        v[0] + 2.0 * (w * c[0] + cc[0]),
        v[1] + 2.0 * (w * c[1] + cc[1]),
        v[2] + 2.0 * (w * c[2] + cc[2]),
    ]
}

/// Every marker instance in `mode` for `name` as `(origin, rotation_xyzw)`.
pub(crate) fn marker_frames(
    map: &CacheFile,
    mode_off: usize,
    name: &str,
) -> Vec<([f32; 3], [f32; 4])> {
    if name.is_empty() {
        return Vec::new();
    }
    let Some((gn, gat)) = map.block_checked(mode_off.saturating_add(0x3C), 0x10) else {
        return Vec::new();
    };
    for gi in 0..gn {
        let g = gat + gi * 0x10;
        let Some(sid) = u32_at(&map.data, g) else { continue };
        if map.string_id(sid).as_deref() != Some(name) {
            continue;
        }
        let Some((mn, mat)) = map.block_checked(g + 0x04, 0x30) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(mn);
        for mi in 0..mn {
            let m = mat + mi * 0x30;
            let Some(pos) = vec3_at(&map.data, m + 0x04) else { continue };
            let Some(q) = quat_at(&map.data, m + 0x10) else { continue };
            out.push((pos, q));
        }
        return out;
    }
    Vec::new()
}

/// First marker instance for `name` as `(origin, unit_forward)`.
pub(crate) fn marker(
    map: &CacheFile,
    mode_off: usize,
    name: &str,
) -> Option<([f32; 3], [f32; 3])> {
    let (origin, q) = marker_frames(map, mode_off, name).into_iter().next()?;
    let fwd = normalize_or(rotate(q, [1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]);
    Some((origin, fwd))
}

fn shapes(map: &CacheFile, phmo_off: usize) -> Vec<(Value, i16)> {
    let mut out = Vec::new();

    // Capsules (`phmo + 0x8C`, stride `0x70`).
    if let Some((cap_n, cap_at)) = map.block_checked(phmo_off.saturating_add(0x8C), 0x70) {
        for i in 0..cap_n {
            let c = cap_at + i * 0x70;
            let mat = i16_at(&map.data, c + 0x04).unwrap_or(-1);
            let Some(r) = f32_at(&map.data, c + 0x40).map(clean_f32) else { continue };
            let Some(a) = vec3_at(&map.data, c + 0x50) else { continue };
            let Some(b) = vec3_at(&map.data, c + 0x60) else { continue };
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
            let half = length([b[0] - a[0], b[1] - a[1], b[2] - a[2]]) / 2.0;
            out.push((
                json!({
                    "pill": [round(a), round(b)],
                    "radius": r,
                    "bounds": [round(mid), clean_f32(half + r)],
                }),
                mat,
            ));
        }
    }

    // Boxes (`phmo + 0x98`, stride `0xE0`).
    if let Some((box_n, box_at)) = map.block_checked(phmo_off.saturating_add(0x98), 0xE0) {
        for i in 0..box_n {
            let b = box_at + i * 0xE0;
            let mat = i16_at(&map.data, b + 0x04).unwrap_or(-1);
            let Some(half) = vec3_at(&map.data, b + 0x50) else { continue };
            let Some(centre) = vec3_at(&map.data, b + 0xD0) else { continue };
            let mut planes = Vec::with_capacity(6);
            let mut ok = true;
            for (k, row) in [0xA0usize, 0xB0, 0xC0].into_iter().enumerate() {
                let Some(a) = vec3_at(&map.data, b + row) else {
                    ok = false;
                    break;
                };
                let along: f32 = (0..3).map(|j| a[j] * centre[j]).sum();
                planes.push([a[0], a[1], a[2], clean_f32(-along - half[k])]);
                planes.push([
                    clean_f32(-a[0]),
                    clean_f32(-a[1]),
                    clean_f32(-a[2]),
                    clean_f32(along - half[k]),
                ]);
            }
            if ok {
                out.push((
                    json!({
                        "planes": planes,
                        "bounds": [round(centre), clean_f32(length(half))],
                    }),
                    mat,
                ));
            }
        }
    }

    // Polyhedra (`phmo + 0xB0`, stride `0xA0`) + plane equations (`phmo + 0xC8`, stride `0x10`).
    // Every polyhedron advances `plane_cursor`, including non-phantom solid hulls.
    if let (Some((poly_n, poly_at)), Some((plane_n, plane_at))) = (
        map.block_checked(phmo_off.saturating_add(0xB0), 0xA0),
        map.block_checked(phmo_off.saturating_add(0xC8), 0x10),
    ) {
        let mut plane_cursor: usize = 0;
        for i in 0..poly_n {
            let p = poly_at + i * 0xA0;
            let plane_count = u32_at(&map.data, p + 0x90).unwrap_or(0) as usize;
            let first = plane_cursor;
            plane_cursor = plane_cursor.saturating_add(plane_count);
            let mat = i16_at(&map.data, p + 0x04).unwrap_or(-1);
            if mat < 0 || plane_count == 0 || plane_cursor > plane_n {
                continue;
            }
            let Some(half) = vec3_at(&map.data, p + 0x50) else { continue };
            let Some(centre) = vec3_at(&map.data, p + 0x60) else { continue };
            let mut planes = Vec::with_capacity(plane_count);
            let mut ok = true;
            for pi in first..plane_cursor {
                let pe = plane_at + pi * 0x10;
                let (Some(a), Some(b), Some(c), Some(d)) = (
                    f32_at(&map.data, pe),
                    f32_at(&map.data, pe + 4),
                    f32_at(&map.data, pe + 8),
                    f32_at(&map.data, pe + 12),
                ) else {
                    ok = false;
                    break;
                };
                planes.push([clean_f32(a), clean_f32(b), clean_f32(c), clean_f32(d)]);
            }
            if ok {
                out.push((
                    json!({
                        "planes": planes,
                        "bounds": [round(centre), clean_f32(length(half))],
                    }),
                    mat,
                ));
            }
        }
    }

    out
}

/// Pushing phantoms of a Gen 4 placed object (`object_datum`), in object space (world units).
pub fn lifts(map: &CacheFile, object_datum: u32) -> Vec<Value> {
    let Some(obj_off) = map.tag_offset(object_datum) else {
        return Vec::new();
    };
    let Some((hlmt_grp, hlmt_datum)) = map.tagref(obj_off.saturating_add(0x64)) else {
        return Vec::new();
    };
    if hlmt_grp != Group::new(b"hlmt") {
        return Vec::new();
    }
    let Some(hlmt_off) = map.tag_offset(hlmt_datum) else {
        return Vec::new();
    };
    let Some((phmo_grp, phmo_datum)) = map.tagref(hlmt_off.saturating_add(0x30)) else {
        return Vec::new();
    };
    if phmo_grp != Group::new(b"phmo") {
        return Vec::new();
    }
    let Some(phmo_off) = map.tag_offset(phmo_datum) else {
        return Vec::new();
    };
    let phmo_name = map.tag_name(phmo_datum);
    let mode_off = map
        .tagref(hlmt_off)
        .filter(|(g, _)| *g == Group::new(b"mode"))
        .and_then(|(_, d)| map.tag_offset(d));

    let Some((type_n, type_at)) = map.block_checked(phmo_off.saturating_add(0x38), 0x74) else {
        return Vec::new();
    };
    if type_n == 0 {
        return Vec::new();
    }
    let Some((mat_n, mat_at)) = map.block_checked(phmo_off.saturating_add(0x68), 0x10) else {
        return Vec::new();
    };
    if mat_n == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for (shape, mat_idx) in shapes(map, phmo_off) {
        let Ok(mi) = usize::try_from(mat_idx) else { continue };
        if mi >= mat_n {
            continue;
        }
        let kind = i16_at(&map.data, mat_at + mi * 0x10 + 0x0C).unwrap_or(-1);
        let Ok(ti) = usize::try_from(kind) else { continue };
        if ti >= type_n {
            continue;
        }
        let t = type_at + ti * 0x74;
        let flags = u32_at(&map.data, t).unwrap_or(0);
        let pairs = [
            f32_at(&map.data, t + 0x24).map(clean_f32).unwrap_or(0.0),
            f32_at(&map.data, t + 0x28).map(clean_f32).unwrap_or(0.0),
            f32_at(&map.data, t + 0x2C).map(clean_f32).unwrap_or(0.0),
            f32_at(&map.data, t + 0x30).map(clean_f32).unwrap_or(0.0),
            f32_at(&map.data, t + 0x34).map(clean_f32).unwrap_or(0.0),
            f32_at(&map.data, t + 0x38).map(clean_f32).unwrap_or(0.0),
        ];
        if flags & (IGNORES_PLAYERS | IGNORES_BIPEDS) != 0
            || pairs.iter().step_by(2).all(|&a| a <= 0.0)
        {
            continue;
        }
        let marker_name = u32_at(&map.data, t + 0x0C)
            .and_then(|sid| map.string_id(sid))
            .unwrap_or_default();
        let (origin, forward) = mode_off
            .and_then(|mo| marker(map, mo, &marker_name))
            .unwrap_or(([0.0; 3], [0.0, 0.0, 1.0]));

        out.push(json!({
            "shape": shape,
            "marker": marker_name,
            "origin": round(origin),
            "forward": round(forward),
            "center": [pairs[0], pairs[1]],
            "axis": [pairs[2], pairs[3]],
            "direction": [pairs[4], pairs[5]],
            "negates_gravity": flags & NEGATES_GRAVITY != 0,
            "h4_flags": flags,
            "phmo": phmo_name,
        }));
    }
    out
}

/// Extract solid (non-phantom) `phmo` triangles in object space (`[x, y, z, ...]`)
/// from a Gen 4 object's capsules, boxes, and polyhedra.
pub fn solid_triangles(map: &CacheFile, object_datum: u32) -> Vec<f32> {
    let Some(obj_off) = map.tag_offset(object_datum) else {
        return Vec::new();
    };
    let Some((hlmt_grp, hlmt_datum)) = map.tagref(obj_off.saturating_add(0x64)) else {
        return Vec::new();
    };
    if hlmt_grp != Group::new(b"hlmt") {
        return Vec::new();
    }
    let Some(hlmt_off) = map.tag_offset(hlmt_datum) else {
        return Vec::new();
    };
    let Some((phmo_grp, phmo_datum)) = map.tagref(hlmt_off.saturating_add(0x30)) else {
        return Vec::new();
    };
    if phmo_grp != Group::new(b"phmo") {
        return Vec::new();
    }
    let Some(phmo_off) = map.tag_offset(phmo_datum) else {
        return Vec::new();
    };
    let (mat_n, mat_at) = map.block_checked(phmo_off.saturating_add(0x68), 0x10).unwrap_or((0, 0));
    let is_solid = |mat: i16| {
        if mat < 0 {
            return true;
        }
        let mi = mat as usize;
        mi < mat_n && i16_at(&map.data, mat_at + mi * 0x10 + 0x0C).unwrap_or(-1) < 0
    };
    let mut out = Vec::new();
    if let Some((cap_n, cap_at)) = map.block_checked(phmo_off.saturating_add(0x8C), 0x70) {
        for i in 0..cap_n {
            let c = cap_at + i * 0x70;
            if !is_solid(i16_at(&map.data, c + 0x04).unwrap_or(-1)) {
                continue;
            }
            let Some(r) = f32_at(&map.data, c + 0x40).filter(|x| x.is_finite() && *x > 0.0) else { continue };
            let Some(a) = vec3_at(&map.data, c + 0x50) else { continue };
            let Some(b) = vec3_at(&map.data, c + 0x60) else { continue };
            let planes = crate::h2::phantom::capsule_box_planes(a, b, r);
            for v in crate::h2::phantom::hull_triangles(&planes) {
                out.extend_from_slice(&v);
            }
        }
    }
    if let Some((box_n, box_at)) = map.block_checked(phmo_off.saturating_add(0x98), 0xE0) {
        for i in 0..box_n {
            let b = box_at + i * 0xE0;
            if !is_solid(i16_at(&map.data, b + 0x04).unwrap_or(-1)) {
                continue;
            }
            let Some(half) = vec3_at(&map.data, b + 0x50) else { continue };
            if half.iter().any(|&h| h <= 0.0) {
                continue;
            }
            let Some(centre) = vec3_at(&map.data, b + 0xD0) else { continue };
            let (Some(r0), Some(r1), Some(r2)) = (
                vec3_at(&map.data, b + 0xA0),
                vec3_at(&map.data, b + 0xB0),
                vec3_at(&map.data, b + 0xC0),
            ) else { continue };
            let planes = crate::h2::phantom::box_planes(half, centre, [r0, r1, r2]);
            for v in crate::h2::phantom::hull_triangles(&planes) {
                out.extend_from_slice(&v);
            }
        }
    }
    if let (Some((poly_n, poly_at)), Some((plane_n, plane_at))) = (
        map.block_checked(phmo_off.saturating_add(0xB0), 0xA0),
        map.block_checked(phmo_off.saturating_add(0xC8), 0x10),
    ) {
        let mut cursor = 0usize;
        for i in 0..poly_n {
            let p = poly_at + i * 0xA0;
            let cnt = u32_at(&map.data, p + 0x90).unwrap_or(0) as usize;
            let first = cursor;
            cursor = cursor.saturating_add(cnt);
            let mat = i16_at(&map.data, p + 0x04).unwrap_or(-1);
            if !is_solid(mat) || cnt < 4 || cursor > plane_n {
                continue;
            }
            let mut planes = Vec::with_capacity(cnt);
            let mut ok = true;
            for pi in first..cursor {
                let pe = plane_at + pi * 0x10;
                let (Some(a), Some(b), Some(c), Some(d)) = (
                    f32_at(&map.data, pe),
                    f32_at(&map.data, pe + 4),
                    f32_at(&map.data, pe + 8),
                    f32_at(&map.data, pe + 12),
                ) else {
                    ok = false;
                    break;
                };
                planes.push([clean_f32(a), clean_f32(b), clean_f32(c), clean_f32(d)]);
            }
            if ok {
                for v in crate::h2::phantom::hull_triangles(&planes) {
                    out.extend_from_slice(&v);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h4::HEADER_SIZE;

    fn put_i16(b: &mut [u8], o: usize, v: i16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u16(b: &mut [u8], o: usize, v: u16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(b: &mut [u8], o: usize, v: u64) {
        b[o..o + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_f32(b: &mut [u8], o: usize, v: f32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_block(b: &mut [u8], at: usize, count: u32, ptr: u32) {
        put_u32(b, at, count);
        put_u32(b, at + 4, ptr);
    }
    fn put_tagref(b: &mut [u8], at: usize, grp: &[u8; 4], datum: u32) {
        put_u32(b, at, u32::from_be_bytes(*grp));
        put_u32(b, at + 12, datum);
    }

    fn build_synth_gen4_phantom_map(game_byte: u8) -> (CacheFile, u32) {
        let debug_off: usize = HEADER_SIZE;
        let debug_sz: usize = 0x1000;
        let tag_off: usize = debug_off + debug_sz;
        let tag_sz: usize = 0x4000;
        let total = tag_off + tag_sz;
        let mut buf = vec![0u8; total];

        let vbase: u64 = 0x1_C000_0000;
        let pbase: u64 = 0x1_8000_0000 - (tag_sz as u64);
        let to_va = |off: usize| -> u64 { vbase + (off - tag_off) as u64 };
        let to_ptr = |off: usize| -> u32 { (((off - tag_off) as u64 + pbase) >> 2) as u32 };

        buf[0..4].copy_from_slice(b"daeh");
        put_u32(&mut buf, 4, 13);
        put_u32(&mut buf, 8, total as u32);
        buf[0x0C] = game_byte;
        put_u64(&mut buf, 0x2D8, vbase);
        put_u64(&mut buf, 0x2E0, to_va(tag_off));
        put_u32(&mut buf, 0x4D4, debug_off as u32);
        put_u32(&mut buf, 0x4D8, debug_sz as u32);
        put_u32(&mut buf, 0x4E4, tag_off as u32);
        put_u32(&mut buf, 0x4E8, tag_sz as u32);

        // Tag names: bloc, hlmt, mode, phmo
        let tn_buf = debug_off;
        let tn_idx = debug_off + 0x100;
        let names = [
            b"objects\\mancannon\0".as_slice(),
            b"objects\\mancannon_hlmt\0",
            b"objects\\mancannon_mode\0",
            b"objects\\mancannon_phmo\0",
        ];
        let mut cur = 0usize;
        for (i, n) in names.iter().enumerate() {
            buf[tn_buf + cur..tn_buf + cur + n.len()].copy_from_slice(n);
            put_u32(&mut buf, tn_idx + i * 4, cur as u32);
            cur += n.len();
        }
        put_u32(&mut buf, 0x20, 4);
        put_u32(&mut buf, 0x24, tn_buf as u32);
        put_u32(&mut buf, 0x28, cur as u32);
        put_u32(&mut buf, 0x2C, tn_idx as u32);

        // String IDs
        let sid_buf = debug_off + 0x200;
        let sid_idx = debug_off + 0x300;
        let sid_sets = debug_off + 0x380;
        let sids = [b"\0".as_slice(), b"cannon_push\0", b"ignored_push\0"];
        let mut scur = 0usize;
        for (i, s) in sids.iter().enumerate() {
            buf[sid_buf + scur..sid_buf + scur + s.len()].copy_from_slice(s);
            put_u32(&mut buf, sid_idx + i * 4, scur as u32);
            scur += s.len();
        }
        put_u32(&mut buf, sid_sets, 3);
        put_u32(&mut buf, 0x30, 3);
        put_u32(&mut buf, 0x34, sid_buf as u32);
        put_u32(&mut buf, 0x38, scur as u32);
        put_u32(&mut buf, 0x3C, sid_idx as u32);
        put_u32(&mut buf, 0x40, 1);
        put_u32(&mut buf, 0x44, sid_sets as u32);

        let ih_off = tag_off;
        let groups_off = tag_off + 0x100;
        let inst_off = tag_off + 0x200;
        let bloc_off = tag_off + 0x300;
        let hlmt_off = tag_off + 0x400;
        let mode_off = tag_off + 0x500;
        let mgrp_off = tag_off + 0x600;
        let mrk_off = tag_off + 0x700;
        let phmo_off = tag_off + 0x900;
        let ptype_off = tag_off + 0xB00;
        let pmat_off = tag_off + 0xD00;
        let poly_off = tag_off + 0xE00;
        let plane_off = tag_off + 0x1100;

        put_u32(&mut buf, ih_off, 4);
        put_u64(&mut buf, ih_off + 0x08, to_va(groups_off));
        put_u32(&mut buf, ih_off + 0x10, 4);
        put_u64(&mut buf, ih_off + 0x18, to_va(inst_off));
        buf[ih_off + 0x48..ih_off + 0x4C].copy_from_slice(b"sgat");

        for (i, (&g, o)) in [b"bloc", b"hlmt", b"mode", b"phmo"]
            .iter()
            .zip([bloc_off, hlmt_off, mode_off, phmo_off])
            .enumerate()
        {
            put_u32(&mut buf, groups_off + i * 16, u32::from_be_bytes(*g));
            put_u16(&mut buf, inst_off + i * 8, i as u16);
            put_u16(&mut buf, inst_off + i * 8 + 2, 0x300 + i as u16);
            put_u32(&mut buf, inst_off + i * 8 + 4, to_ptr(o));
        }

        let bloc_datum = (0x300u32 << 16) | 0;
        let hlmt_datum = (0x301u32 << 16) | 1;
        let mode_datum = (0x302u32 << 16) | 2;
        let phmo_datum = (0x303u32 << 16) | 3;

        put_tagref(&mut buf, bloc_off + 0x64, b"hlmt", hlmt_datum);
        put_tagref(&mut buf, hlmt_off, b"mode", mode_datum);
        put_tagref(&mut buf, hlmt_off + 0x30, b"phmo", phmo_datum);

        // `mode`: marker rotated 90 deg around Y (forward +X -> -Z)
        put_block(&mut buf, mode_off + 0x3C, 1, to_ptr(mgrp_off));
        put_u32(&mut buf, mgrp_off, 1);
        put_block(&mut buf, mgrp_off + 0x04, 1, to_ptr(mrk_off));
        put_f32(&mut buf, mrk_off + 0x04, 0.5);
        let s = std::f32::consts::FRAC_PI_4;
        put_f32(&mut buf, mrk_off + 0x14, -s.sin()); // quat y = -sin(45 deg)
        put_f32(&mut buf, mrk_off + 0x1C, s.cos());  // quat w = cos(45 deg)

        // `phmo`: 2 phantom types of stride 0x74!
        // type 0: IGNORES_BIPEDS (skipped)
        // type 1: NEGATES_GRAVITY, "cannon_push", direction=[120, 18]
        put_block(&mut buf, phmo_off + 0x38, 2, to_ptr(ptype_off));
        put_u32(&mut buf, ptype_off, IGNORES_BIPEDS);
        put_u32(&mut buf, ptype_off + 0x0C, 2);
        put_f32(&mut buf, ptype_off + 0x34, 50.0);

        let t1 = ptype_off + 0x74;
        put_u32(&mut buf, t1, NEGATES_GRAVITY);
        put_u32(&mut buf, t1 + 0x0C, 1);
        put_f32(&mut buf, t1 + 0x34, 120.0);
        put_f32(&mut buf, t1 + 0x38, 18.0);

        put_block(&mut buf, phmo_off + 0x68, 2, to_ptr(pmat_off));
        put_i16(&mut buf, pmat_off + 0x0C, 0);
        put_i16(&mut buf, pmat_off + 0x10 + 0x0C, 1);

        // Polyhedra (stride 0xA0): 1 solid (1 plane), 1 ignored (1 plane), 1 active phantom (4 planes)
        put_block(&mut buf, phmo_off + 0xB0, 3, to_ptr(poly_off));
        put_i16(&mut buf, poly_off + 0x04, -1);
        put_u32(&mut buf, poly_off + 0x90, 1);

        let poly1 = poly_off + 0xA0;
        put_i16(&mut buf, poly1 + 0x04, 0);
        put_u32(&mut buf, poly1 + 0x90, 1);

        let poly2 = poly_off + 2 * 0xA0;
        put_i16(&mut buf, poly2 + 0x04, 1);
        put_f32(&mut buf, poly2 + 0x50, 1.0);
        put_u32(&mut buf, poly2 + 0x90, 4);

        put_block(&mut buf, phmo_off + 0xC8, 6, to_ptr(plane_off));
        for k in 0..4 {
            let pe = plane_off + (2 + k) * 0x10;
            put_f32(&mut buf, pe + k * 4, 1.0);
            put_f32(&mut buf, pe + 12, -1.0);
        }

        let map = CacheFile::from_image("synth_h4".into(), buf).unwrap();
        (map, bloc_datum)
    }

    #[test]
    fn gen4_lifts_decode_0x74_phantom_types_and_polyhedra_cursor() {
        for game_byte in [3u8, 4u8] {
            let (map, bloc_datum) = build_synth_gen4_phantom_map(game_byte);
            let got = lifts(&map, bloc_datum);
            assert_eq!(got.len(), 1);
            let p = &got[0];
            assert_eq!(p["marker"], "cannon_push");
            assert_eq!(p["origin"], json!([0.5, 0.0, 0.0]));
            assert_eq!(p["forward"], json!([0.0, 0.0, 1.0]));
            assert_eq!(p["direction"], json!([120.0, 18.0]));
            assert_eq!(p["negates_gravity"], true);
            assert_eq!(p["h4_flags"], NEGATES_GRAVITY);
            assert_eq!(p["phmo"], "objects\\mancannon_phmo");
            assert_eq!(p["shape"]["planes"].as_array().unwrap().len(), 4);
        }
    }

    #[test]
    fn gen4_solid_triangles_extracts_solid_boxes_and_skips_phantom_hulls() {
        let (mut map, bloc_datum) = build_synth_gen4_phantom_map(4);
        let obj_off = map.tag_offset(bloc_datum).unwrap();
        let (_, hlmt_d) = map.tagref(obj_off + 0x64).unwrap();
        let hlmt_off = map.tag_offset(hlmt_d).unwrap();
        let (_, phmo_d) = map.tagref(hlmt_off + 0x30).unwrap();
        let phmo_off = map.tag_offset(phmo_d).unwrap();
        assert!(solid_triangles(&map, bloc_datum).is_empty());

        // Place solid box inside the allocated 0x4000 tag block at +0x3000.
        let pbase: u64 = 0x1_8000_0000 - 0x4000;
        let tag_off = crate::h4::HEADER_SIZE + 0x1000;
        let box_off = tag_off + 0x3000;
        put_i16(&mut map.data, box_off + 0x04, -1);
        put_f32(&mut map.data, box_off + 0x50, 1.0);
        put_f32(&mut map.data, box_off + 0x54, 1.0);
        put_f32(&mut map.data, box_off + 0x58, 1.0);
        put_f32(&mut map.data, box_off + 0xA0, 1.0);
        put_f32(&mut map.data, box_off + 0xB4, 1.0);
        put_f32(&mut map.data, box_off + 0xC8, 1.0);
        let ptr = (((box_off - tag_off) as u64 + pbase) >> 2) as u32;
        put_block(&mut map.data, phmo_off + 0x98, 1, ptr);

        let tris = solid_triangles(&map, bloc_datum);
        assert_eq!(tris.len(), 108);
        assert!(tris.iter().all(|v| v.is_finite()));
    }
}
