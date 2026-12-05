//! Cross-module integration tests ensuring CU4 RVAs, counts, and type
//! definitions agree across `camera`, `haloscript`, `combat`, `bridge`,
//! `world`, `runtime`, and `sandbox`.

use std::collections::HashSet;

use blam_sim::bridge::{rvas as bridge_rvas, HOST_SLOTS};
use blam_sim::camera::{rvas as camera_rvas, CAMERA_MODE_SPECS, DIRECTOR_MODE_SPECS};
use blam_sim::combat::{
    rvas as combat_rvas, DAMAGE_EFFECT_FLAGS, EQUIPMENT_TYPE_SPECS,
};
use blam_sim::haloscript::{
    rvas as hs_rvas, HS_CONSOLE_TOTAL_ENTRIES, HS_SPECIAL_FORMS, HS_VALUE_TYPES,
};
use blam_sim::runtime::rvas as runtime_rvas;
use blam_sim::world::{rvas as world_rvas, ObjectClass};

#[test]
fn camera_rvas_agree_with_bridge_and_world() {
    assert_eq!(
        camera_rvas::dll::SNAPSHOT_CAMERA_HUD,
        bridge_rvas::dll::SNAPSHOT_WRITE_CAMERA_HUD
    );
    assert_eq!(
        camera_rvas::dll::SNAPSHOT_CAMERA_HUD,
        world_rvas::snapshot::SNAPSHOT_CAMERA_HUD
    );
    assert_eq!(
        HOST_SLOTS[32].sub_vtable_exe_rva,
        Some(camera_rvas::exe::HOST32_RAW_INPUT_VTABLE)
    );
    assert_eq!(
        HOST_SLOTS[22].sub_vtable_exe_rva,
        Some(camera_rvas::exe::HOST22_INPUT_FOCUS_VTABLE)
    );
}

#[test]
fn haloscript_rvas_and_counts_agree_with_bridge_and_runtime() {
    // 1,695 HS functions + 1,475 external globals == 3,170 == 0xc62 exported by Primary[5]
    assert_eq!(
        HS_CONSOLE_TOTAL_ENTRIES,
        bridge_rvas::dll::CONSOLE_COMMAND_COUNT
    );
    assert_eq!(
        hs_rvas::tables::HS_EXTERNAL_GLOBALS_TABLE,
        bridge_rvas::dll::CONSOLE_COMMAND_TABLE
    );
    assert_eq!(
        hs_rvas::runtime::HS_SHELL_EXECUTE,
        bridge_rvas::dll::HS_SHELL_EXECUTE
    );
    // Shared no-op stub 0x1b1bb0 matches tag_load_force / tag_unload_force in runtime::rvas
    assert_eq!(
        hs_rvas::runtime::HS_STUB_EVALUATE_NOOP,
        runtime_rvas::tags::CONSOLE_TAG_LOAD_UNLOAD_FORCE_NOOP
    );
}

#[test]
fn combat_object_type_defs_agree_with_world() {
    assert_eq!(
        combat_rvas::weapon::WEAPON_TYPE_DEF,
        ObjectClass::Weapon.spec().definition_rva
    );
    assert_eq!(
        combat_rvas::equipment::EQUIPMENT_TYPE_DEF,
        ObjectClass::Equipment.spec().definition_rva
    );
    assert_eq!(
        combat_rvas::projectile::PROJECTILE_TYPE_DEF,
        ObjectClass::Projectile.spec().definition_rva
    );
}

#[test]
fn all_new_batch4_catalogs_have_unique_names_and_vtables() {
    let mut dir_names = HashSet::new();
    let mut dir_vts = HashSet::new();
    for d in &DIRECTOR_MODE_SPECS {
        assert!(dir_names.insert(d.name), "dup director {}", d.name);
        assert!(dir_vts.insert(d.vtable_rva), "dup director vt 0x{:x}", d.vtable_rva);
    }

    let mut cam_names = HashSet::new();
    let mut cam_vts = HashSet::new();
    for c in &CAMERA_MODE_SPECS {
        assert!(cam_names.insert(c.name), "dup camera {}", c.name);
        assert!(cam_vts.insert(c.vtable_rva), "dup camera vt 0x{:x}", c.vtable_rva);
    }

    let mut hs_type_names = HashSet::new();
    for t in &HS_VALUE_TYPES {
        assert!(hs_type_names.insert(t.name), "dup hs type {}", t.name);
    }

    let mut sf_names = HashSet::new();
    for sf in &HS_SPECIAL_FORMS {
        assert!(sf_names.insert(sf.name), "dup special form {}", sf.name);
    }

    let mut dmg_names = HashSet::new();
    for f in &DAMAGE_EFFECT_FLAGS {
        assert!(dmg_names.insert(f.name), "dup damage flag {}", f.name);
    }

    let mut eq_names = HashSet::new();
    for e in &EQUIPMENT_TYPE_SPECS {
        assert!(eq_names.insert(e.name), "dup equipment type {}", e.name);
    }
}
