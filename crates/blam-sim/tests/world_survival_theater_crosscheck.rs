//! Cross-module integration tests ensuring CU4 RVAs, type tables, vtable
//! overrides, and bridge contracts agree across `world`, `survival`, `theater`,
//! `bridge`, `runtime`, and `megalo`.

use std::collections::HashSet;

use blam_sim::bridge::{rvas as bridge_rvas, TheaterCommand, HOST_SLOTS};
use blam_sim::megalo::{rvas as megalo_rvas, ENGINE_VTABLE_MATRIX};
use blam_sim::runtime::TAG_GROUPS;
use blam_sim::survival::{
    rvas as survival_rvas, SURVIVAL_VARIANT_SIZE, SURVIVAL_VTABLE_OVERRIDES,
};
use blam_sim::theater::{
    rvas as theater_rvas, HOST43_SAVED_FILM_SLOTS, SAVED_FILM_CONSOLE_COMMANDS,
};
use blam_sim::world::{
    rvas as world_rvas, HOST29_OBJECT_SYNC_SLOTS, OBJECT_TYPE_SPECS, TLS_DATA_ARRAYS,
    UE5_TYPE_REGISTRATIONS,
};

#[test]
fn world_and_bridge_snapshot_rvas_agree() {
    assert_eq!(
        world_rvas::constructors::REGISTER_OBJECT_TYPES_TO_HOST,
        bridge_rvas::dll::REGISTER_OBJECT_TYPES_TO_HOST
    );
    assert_eq!(
        world_rvas::snapshot::PUBLISH_FRAME_SNAPSHOT,
        bridge_rvas::dll::PUBLISH_FRAME_SNAPSHOT
    );
    assert_eq!(
        world_rvas::snapshot::WRITE_FRAME_SNAPSHOT,
        bridge_rvas::dll::WRITE_FRAME_SNAPSHOT
    );
    assert_eq!(
        world_rvas::snapshot::ITERATE_OBJECTS_FOR_SNAPSHOT,
        bridge_rvas::dll::SNAPSHOT_WRITE_GLOBALS
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_OBJECTS_UNITS,
        bridge_rvas::dll::SNAPSHOT_WRITE_OBJECTS
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_WEAPONS_FX,
        bridge_rvas::dll::SNAPSHOT_WRITE_WEAPONS_FX
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_CAMERA_HUD,
        bridge_rvas::dll::SNAPSHOT_WRITE_CAMERA_HUD
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_WORLD_BATCH,
        bridge_rvas::dll::SNAPSHOT_WRITE_WORLD_BATCH
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_LIGHTING_BATCH,
        bridge_rvas::dll::SNAPSHOT_WRITE_LIGHTING_BATCH
    );
    assert_eq!(
        world_rvas::snapshot::SNAPSHOT_MATCH_STATE,
        bridge_rvas::dll::SNAPSHOT_WRITE_MATCH_STATE
    );
}

#[test]
fn all_20_ue5_type_registrations_exist_in_tag_groups() {
    let tag_fourccs: HashSet<[u8; 4]> = TAG_GROUPS.iter().map(|g| g.fourcc).collect();
    for reg in &UE5_TYPE_REGISTRATIONS {
        assert!(
            tag_fourccs.contains(&reg.fourcc),
            "UE5 type registration {:?} missing from runtime::TAG_GROUPS",
            std::str::from_utf8(&reg.fourcc)
        );
    }
    for obj in &OBJECT_TYPE_SPECS {
        assert!(
            tag_fourccs.contains(&obj.fourcc),
            "ObjectTypeSpec {:?} missing from runtime::TAG_GROUPS",
            obj.name
        );
    }
}

#[test]
fn survival_engine_and_all_18_vtable_overrides_match_megalo_matrix() {
    assert_eq!(
        survival_rvas::engine::SURVIVAL_ENGINE_SINGLETON,
        megalo_rvas::engines::SURVIVAL_ENGINE_SINGLETON
    );
    assert_eq!(
        survival_rvas::engine::SURVIVAL_ENGINE_VTABLE,
        megalo_rvas::engines::SURVIVAL_ENGINE_VTABLE
    );
    assert_eq!(SURVIVAL_VARIANT_SIZE, megalo_rvas::engines::SURVIVAL_VARIANT_SIZE);
    assert_eq!(
        survival_rvas::engine::GAME_ENGINE_BASE_REPL_ENCODE,
        ENGINE_VTABLE_MATRIX[84].survival
    );
    for ov in &SURVIVAL_VTABLE_OVERRIDES {
        assert_eq!(
            ENGINE_VTABLE_MATRIX[ov.slot].survival, ov.rva,
            "Survival override mismatch at vtable slot {} ({})",
            ov.slot, ov.name
        );
    }
}

#[test]
fn theater_rvas_and_host43_agree_with_bridge() {
    assert_eq!(
        theater_rvas::dll::QUEUE_PUSH_CAT4_THEATER,
        bridge_rvas::dll::QUEUE_PUSH_CAT4_THEATER
    );
    assert_eq!(
        HOST_SLOTS[43].sub_vtable_exe_rva,
        Some(theater_rvas::exe::HOST43_SAVED_FILM_VTABLE)
    );
    assert_eq!(TheaterCommand::SeekToTick as u8, 2);
}

#[test]
fn all_new_catalogs_have_unique_entries() {
    let mut sync_offsets = HashSet::new();
    for slot in &HOST29_OBJECT_SYNC_SLOTS {
        assert!(
            sync_offsets.insert(slot.vtable_offset),
            "duplicate Host[29] vtable offset 0x{:x}",
            slot.vtable_offset
        );
    }
    let mut array_names = HashSet::new();
    for arr in &TLS_DATA_ARRAYS {
        assert!(array_names.insert(arr.name), "duplicate TLS array {}", arr.name);
    }
    let mut host43_names = HashSet::new();
    for slot in &HOST43_SAVED_FILM_SLOTS {
        assert!(host43_names.insert(slot.name), "duplicate Host[43] slot {}", slot.name);
    }
    let mut film_cmds = HashSet::new();
    for cmd in &SAVED_FILM_CONSOLE_COMMANDS {
        assert!(film_cmds.insert(cmd.name), "duplicate saved_film cmd {}", cmd.name);
    }
}
