//! Gen 4 (`Halo 4 MCC` and `H2A MP / groundhog`) structure BSP collision widened
//! into CE's `ce_pc_v7` layout.
//!
//! Verified on live `z11_valhalla.map` (Halo 4) and `ca_lockout.map` (H2A MP):
//! - `structure_bsp_tag_resources` (`sbsp` resource `[0]`):
//!   `root + 0x00` holds the world 9-block `0x6C` `collision_bsp` (same 9-block
//!   layout as Reach, with `bsp3d_kd_supplements` at `+0x0C` skipped when widening
//!   to `ce_pc_v7`), with table arrays stored in `Area::Primary`.
//! - `sbsp + 0x78`: `collision_materials` (stride `0x1C`: `mat ` TagRef @ `+0x00`,
//!   `global_material_index: i16 @ +0x14`), indexing `matg + 0x610` (stride `0x1A8`,
//!   name `string_id` at `+0x00`).
//! - `sbsp + 0x10C`: `world_bounds` (`[x0, x1, y0, y1, z0, z1]`).
//! - Instanced geometry collision: Gen 4 replaces per-definition Blam `collision_bsp`
//!   with Havok MOPP shapes; we bake every placed instanced geometry mesh's drawn
//!   world-space triangles onto the CE `Collision` tail (`TWO_SIDED`) mapped to
//!   matching collision materials so all static world structures are solid.

use std::collections::HashMap;

use crate::h2::collision::TWO_SIDED;
use crate::h4::cache::{f32_at, i16_at, u32_at};
use crate::h4::geometry::BspGeometry;
use crate::h4::{Area, Cache, Group, Location};
use crate::reach::collision::{
    decode_collision_tables, decode_large_collision_tables, flatten_supernodes, BspCollision,
    CollisionMaterial,
};
use crate::Error;

/// Read Gen 4 `sbsp + 0x78` collision materials (stride `0x1C`, `global_material_index @ +0x14`)
/// resolved through `matg + 0x610` (stride `0x1A8`).
pub fn materials(cache: &Cache, sbsp_datum: u32) -> (Vec<CollisionMaterial>, HashMap<u32, i16>) {
    let Some(so) = cache.map.tag_offset(sbsp_datum) else {
        return (Vec::new(), HashMap::new());
    };
    let global_names: Vec<String> = cache
        .map
        .singleton(Group::new(b"matg"))
        .and_then(|t| t.offset)
        .and_then(|mo| cache.map.block_checked(mo + 0x610, 0x1A8))
        .map(|(mc, mp)| {
            (0..mc)
                .map(|i| {
                    cache
                        .map
                        .string_id(u32_at(&cache.map.data, mp + i * 0x1A8).unwrap_or(0))
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();

    let Some((cm_c, cm_p)) = cache.map.block_checked(so + 0x78, 0x1C) else {
        return (Vec::new(), HashMap::new());
    };
    let mut out = Vec::with_capacity(cm_c);
    let mut by_mat_datum = HashMap::new();
    for i in 0..cm_c {
        let base = cm_p + i * 0x1C;
        let tr = cache.map.tagref(base);
        let shader_group = tr.map(|(g, _)| g.name()).unwrap_or_default();
        let shader_path = tr
            .map(|(_, d)| {
                if let Ok(idx16) = i16::try_from(i) {
                    by_mat_datum.entry(d).or_insert(idx16);
                }
                cache.map.tag_name(d).to_string()
            })
            .unwrap_or_default();
        let gm_idx = i16_at(&cache.map.data, base + 0x14).unwrap_or(-1);
        let global_material = usize::try_from(gm_idx)
            .ok()
            .and_then(|k| global_names.get(k))
            .cloned()
            .unwrap_or_default();
        out.push(CollisionMaterial {
            shader_group,
            shader_path,
            global_material,
        });
    }
    (out, by_mat_datum)
}

/// Read the Gen 4 world 9-block `collision_bsp` (`sbsp` resource `[0]`) and bake
/// world-space instanced geometry triangles from `geom` onto the `ce_pc_v7` tail.
pub fn read(cache: &mut Cache, sbsp_datum: u32, geom: &BspGeometry) -> Result<BspCollision, Error> {
    let sbsp_off = cache
        .map
        .tag_offset(sbsp_datum)
        .ok_or_else(|| Error::Format("Gen 4 `sbsp` tag is unloaded".into()))?;
    let sbsp_res = cache.map.resources_of(sbsp_datum).to_vec();
    let col_ri = cache
        .map
        .resource_of(sbsp_datum, "structure_bsp_tag_resources")
        .or_else(|| sbsp_res.first().copied())
        .ok_or_else(|| Error::Format("Gen 4 `sbsp` owns no collision resource".into()))?;

    let (mats, by_mat_datum) = materials(cache, sbsp_datum);
    let mut out = BspCollision {
        materials: mats,
        ..Default::default()
    };

    let b = |k: usize| {
        f32_at(&cache.map.data, sbsp_off + 0x10C + k * 4)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    out.world_bounds = ([b(0), b(2), b(4)], [b(1), b(3), b(5)]);

    // Collect the 8 CE table locations plus `bsp3d_supernodes` at `+0x0C`.
    const NARROW_SPECS: [(usize, usize); 9] = [
        (0x00, 8),   // bsp3d_nodes
        (0x18, 16),  // planes
        (0x24, 8),   // leaves
        (0x30, 4),   // bsp2d_references
        (0x3C, 16),  // bsp2d_nodes
        (0x48, 12),  // surfaces
        (0x54, 12),  // edges
        (0x60, 16),  // vertices
        (0x0C, 128), // bsp3d_supernodes
    ];
    const LARGE_SPECS: [(usize, usize); 9] = [
        (0x00, 12),  // bsp3d_nodes
        (0x18, 16),  // planes
        (0x24, 8),   // leaves
        (0x30, 8),   // bsp2d_references
        (0x3C, 20),  // bsp2d_nodes
        (0x48, 16),  // surfaces
        (0x54, 24),  // edges
        (0x60, 20),  // vertices
        (0x0C, 128), // bsp3d_supernodes
    ];
    let locs: Option<(bool, [Option<(Location, usize)>; 9])> = {
        let meta = cache.resource_meta(col_ri)?;
        let ro = meta
            .root_offset()
            .ok_or_else(|| Error::Format("Gen 4 collision resource has no root".into()))?;
        let bsp_cnt = meta.u32(ro).unwrap_or(0) as usize;
        let large_cnt = meta.u32(ro + 0x0C).unwrap_or(0) as usize;
        if let Some(bsp0) = meta
            .fixup_at(ro + 4)
            .filter(|l| l.area == Area::Control && bsp_cnt > 0)
        {
            if bsp_cnt > 1 {
                out.notes.push(format!("{bsp_cnt} collision BSPs; only the first is read"));
            }
            Some((
                false,
                std::array::from_fn(|k| {
                    let (off, stride) = NARROW_SPECS[k];
                    let cnt = meta.u32(bsp0.offset.checked_add(off)?).unwrap_or(0) as usize;
                    let len = cnt.checked_mul(stride)?;
                    let loc = meta.fixup_at(bsp0.offset.checked_add(off + 4)?)?;
                    (len > 0).then_some((loc, len))
                }),
            ))
        } else if let Some(lbsp0) = meta
            .fixup_at(ro + 0x10)
            .filter(|l| l.area == Area::Control && large_cnt > 0)
        {
            out.notes.push(format!("read Gen 4 wide-index large_collision_bsp ({large_cnt} present)"));
            Some((
                true,
                std::array::from_fn(|k| {
                    let (off, stride) = LARGE_SPECS[k];
                    let cnt = meta.u32(lbsp0.offset.checked_add(off)?).unwrap_or(0) as usize;
                    let len = cnt.checked_mul(stride)?;
                    let loc = meta.fixup_at(lbsp0.offset.checked_add(off + 4)?)?;
                    (len > 0).then_some((loc, len))
                }),
            ))
        } else {
            out.notes.push("Gen 4 `sbsp` has 0 world collision BSPs; collision comes from instanced geometry".into());
            None
        }
    };

    if let Some((is_large, locs)) = locs {
        let mut bufs: [Vec<u8>; 9] = Default::default();
        for k in 0..9 {
            if let Some((loc, len)) = locs[k] {
                bufs[k] = cache.read_location(col_ri, loc, len)?;
            }
        }
        out.collision = if is_large {
            decode_large_collision_tables(
                &bufs[0], &bufs[1], &bufs[2], &bufs[3], &bufs[4], &bufs[5], &bufs[6], &bufs[7],
            )
        } else {
            decode_collision_tables(
                &bufs[0], &bufs[1], &bufs[2], &bufs[3], &bufs[4], &bufs[5], &bufs[6], &bufs[7],
            )
        };
        flatten_supernodes(&mut out.collision, &bufs[8]);
    }
    out.bsp_surfaces = out.collision.surfaces.len();

    // Ensure at least one collision material exists if we bake instanced surfaces.
    if out.materials.is_empty() && !geom.instances.is_empty() {
        out.materials.push(CollisionMaterial {
            shader_group: "mat ".into(),
            shader_path: "default".into(),
            global_material: "default_material".into(),
        });
    }

    // Bake placed instanced geometry meshes' drawn triangles into world-space CE collision.
    for inst in &geom.instances {
        let Some(mesh) = geom.meshes.get(inst.mesh) else { continue };
        let world = |v: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|k| {
                inst.origin[k]
                    + inst.scale
                        * (v[0] * inst.axes[0][k] + v[1] * inst.axes[1][k] + v[2] * inst.axes[2][k])
            })
        };
        let mut added_for_inst = 0usize;
        for part in &mesh.parts {
            if !part.is_drawn() {
                continue;
            }
            let mat_idx = usize::try_from(part.material)
                .ok()
                .and_then(|k| geom.materials.get(k).copied().flatten())
                .and_then(|d| by_mat_datum.get(&d).copied())
                .unwrap_or(0);
            for tri in mesh.triangles(part) {
                let pts = [
                    world(mesh.vertices[tri[0] as usize].position),
                    world(mesh.vertices[tri[1] as usize].position),
                    world(mesh.vertices[tri[2] as usize].position),
                ];
                added_for_inst += out.collision.push_standalone(&pts, TWO_SIDED, mat_idx);
            }
        }
        if added_for_inst > 0 {
            out.instances += 1;
            out.instance_surfaces += added_for_inst;
        }
    }

    Ok(out)
}
