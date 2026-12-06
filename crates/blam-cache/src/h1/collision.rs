//! Halo 1 structure BSP collision extraction (`ce_pc_v7` native layout) and
//! material-type mapping onto Campaign Evolved's 29 shipped `GAME_MATERIALS`.

use serde_json::{json, Value};

use crate::h1::cache::{CacheFile, Struct};
use crate::h2::collision::{ARRAY_ORDER, CE_SIZES};
use crate::Error;

/// Map Halo 1 numeric `material_type` onto CU4's 29 shipped `GAME_MATERIALS`,
/// matching `crates/blam-cli/src/level_collision.rs:game_material_for`.
pub fn h1_material_to_game(mtype: u16) -> &'static str {
    match mtype {
        0 => "tough_terrain_dirt",
        1 => "tough_terrain_sand",
        2 => "hard_terrain_stone",
        3 => "soft_terrain_snow",
        4 => "tough_organic_wood",
        5 | 6 => "hard_metal_thin",
        7 => "hard_metal_thick",
        8 => "tough_inorganic_rubber",
        9 => "brittle_glass",
        10 => "energy_hologram",
        28 => "liquid_thin_water",
        29 => "soft_organic_plant",
        31 => "hard_terrain_ice",
        _ => "default_material",
    }
}

/// Extracted native `ce_pc_v7` Halo 1 collision BSP ready for `collision_0.{bin,json}`.
pub struct H1Collision {
    pub bin: Vec<u8>,
    pub counts: [usize; 8],
    pub world_bounds: ([f32; 3], [f32; 3]),
    pub materials: Vec<Value>,
}

/// Extract Halo 1 `sbsp` collision BSP (`+0xB0`, element size `0x60`) and
/// collision materials (`+0xA4`, element size `0x14`).
///
/// Each of the 8 arrays in `collision_0.bin` is prefixed by its little-endian
/// `u32` element count, matching `blam_sbsp::ce::parse_bin` and `h2::collision::to_bin`.
pub fn read_bsp_collision(map: &CacheFile, sbsp: Struct<'_>) -> Result<H1Collision, Error> {
    let cb = sbsp
        .block(0xB0, 0x60)
        .get(0)
        .ok_or_else(|| Error::Format("Halo 1 sbsp has no collision_bsp".into()))?;

    let mut bin = Vec::new();
    let mut counts = [0usize; 8];
    for (i, &elem_sz) in CE_SIZES.iter().enumerate() {
        let blk = cb.block(i * 12, elem_sz);
        counts[i] = blk.count;
        bin.extend_from_slice(&(blk.count as u32).to_le_bytes());
        bin.extend_from_slice(blk.raw_bytes());
    }

    let world_bounds = (
        [sbsp.f32(0xC8), sbsp.f32(0xD0), sbsp.f32(0xD8)],
        [sbsp.f32(0xCC), sbsp.f32(0xD4), sbsp.f32(0xDC)],
    );

    let mut materials = Vec::new();
    for (i, cm) in sbsp.block(0xA4, 0x14).iter().enumerate() {
        let shader_ref = cm.tagref(0x00);
        let (shader_path, shader_class, shader_mtype) = match shader_ref.and_then(|r| map.tag(r.datum)) {
            Some((entry, root)) => (
                entry.name.clone(),
                entry.group.name(),
                Some(root.u16(0x22)),
            ),
            None => (String::new(), String::new(), None),
        };
        let mtype = shader_mtype.unwrap_or_else(|| cm.u16(0x12));
        let gm = h1_material_to_game(mtype);
        materials.push(json!({
            "index": i,
            "shader_path": shader_path,
            "shader_class": shader_class,
            "material_type": mtype,
            "game_material": gm,
        }));
    }

    Ok(H1Collision { bin, counts, world_bounds, materials })
}

/// Build the `bsp/collision_0.json` metadata document.
pub fn collision_meta_json(sbsp_name: &str, col: &H1Collision, is_mcc: bool) -> Value {
    let mut counts_map = serde_json::Map::new();
    let mut sizes_map = serde_json::Map::new();
    for ((&name, &cnt), &sz) in ARRAY_ORDER.iter().zip(&col.counts).zip(&CE_SIZES) {
        counts_map.insert(name.to_string(), json!(cnt));
        sizes_map.insert(name.to_string(), json!(sz));
    }
    json!({
        "layout": "ce_pc_v7",
        "source_layout": if is_mcc { "h1_mcc" } else { "h1_classic" },
        "coordinate_space": "halo_wu",
        "tag_path": sbsp_name,
        "bsp_index": 0,
        "bin": "bsp/collision_0.bin",
        "array_order": ARRAY_ORDER,
        "counts": counts_map,
        "element_sizes": sizes_map,
        "world_bounds": { "min": col.world_bounds.0, "max": col.world_bounds.1 },
        "child_encoding": { "none": -1, "leaf_flag": "0x80000000", "surface_flag": "0x80000000" },
        "plane_encoding": { "flip_flag": "0x80000000", "applies_to": ["surfaces.plane", "bsp2d_references.plane"] },
        "surface_flag_bits": { "two_sided": 1, "invisible": 2, "climbable": 4, "breakable": 8 },
        "materials": col.materials,
        "scenery_surfaces": { "objects": 0, "surfaces": 0 },
    })
}
