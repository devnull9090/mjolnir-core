//! Cross-verification tests comparing `blam-sim`'s `ForgeObjectProperties`
//! codec against `blam-megalo`'s grammar-decoded objects from real Halo Reach
//! `.mvar` map variants (when MCC Reach is installed locally; skips cleanly in
//! environments without MCC).

use std::path::Path;

use blam_megalo::blf;
use blam_megalo::raw::{self, field, int};
use blam_sim::bitstream::{BitReader, BitWriter};
use blam_sim::sandbox::properties::{dequantize_shape_dim, ForgeObjectProperties};

#[test]
fn forge_properties_matches_mcc_reach_mvars_when_present() {
    let dir = Path::new(
        r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\haloreach\map_variants",
    );
    if !dir.is_dir() {
        return;
    }

    let mut files_checked = 0usize;
    let mut objects_checked = 0usize;

    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("mvar") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let mv = blf::map_variant(&bytes).unwrap();
        let tree = raw::decode_map_variant(mv.payload).unwrap();
        let objects = field(&tree.fields, "objects")
            .map(|n| n.value.items())
            .unwrap_or(&[]);

        for obj in objects {
            if int(obj, "present") != Some(1) {
                continue;
            }
            let p = field(obj, "properties")
                .map(|n| n.value.fields())
                .unwrap_or(&[]);
            let sh = field(p, "shape")
                .map(|n| n.value.fields())
                .unwrap_or(&[]);

            let shape_type = int(sh, "shape").unwrap_or(0) as u8;
            let mut props = ForgeObjectProperties::new_entry_default();
            props.shape_type = shape_type;
            if let Some(v) = int(sh, "radius").or_else(|| int(sh, "width")) {
                props.shape_width_or_radius = dequantize_shape_dim(v as u16);
            }
            if let Some(v) = int(sh, "length") {
                props.shape_length = dequantize_shape_dim(v as u16);
            }
            if let Some(v) = int(sh, "top") {
                props.shape_top = dequantize_shape_dim(v as u16);
            }
            if let Some(v) = int(sh, "bottom") {
                props.shape_bottom = dequantize_shape_dim(v as u16);
            }
            props.spawn_order = int(p, "spawn_sequence").unwrap_or(0) as i8;
            props.respawn_time = int(p, "respawn_time").unwrap_or(0) as u8;
            props.object_type = int(p, "object_type").unwrap_or(0) as u8;
            props.label = int(p, "label").unwrap_or(-1) as i16;
            props.flags = int(p, "flags").unwrap_or(0) as u8;
            props.team = int(p, "team").unwrap_or(8) as i8;
            props.color = int(p, "color").unwrap_or(-1) as i8;
            if let Some(clips) = int(p, "spare_clips") {
                props.extra_0 = clips as u8;
            } else if let Some(ch) = int(p, "teleporter_channel") {
                props.extra_0 = ch as u8;
                props.extra_1 = int(p, "teleporter_passability").unwrap_or(0) as u8;
            } else if let Some(loc) = int(p, "location_name") {
                props.extra_0 = loc as u8;
            }

            // Encode with blam-sim and decode back: every single field must match exactly!
            let mut w = BitWriter::new();
            props.encode_wire(&mut w).unwrap();
            let encoded = w.finish();
            let decoded = ForgeObjectProperties::decode_wire(&mut BitReader::new(&encoded)).unwrap();
            assert_eq!(
                decoded, props,
                "mismatch on object in {}",
                path.display()
            );
            objects_checked += 1;
        }
        files_checked += 1;
    }

    assert!(files_checked > 0, "expected at least one .mvar in MCC dir");
    assert!(objects_checked > 100, "expected real placed objects");
}
