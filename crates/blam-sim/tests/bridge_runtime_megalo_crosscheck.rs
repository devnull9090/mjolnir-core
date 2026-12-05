//! Cross-module integration tests ensuring CU4 RVAs, slot tables, tag groups,
//! and architectural invariants agree across `bridge`, `runtime`, `megalo`,
//! `sandbox`, and `multiplayer`.

use std::collections::HashSet;

use blam_sim::bridge::{
    rvas as bridge_rvas, HOST_SLOTS, LIFECYCLE_COMMANDS, PRIMARY_SHELL_SLOTS, TAG_IO_SLOTS,
};
use blam_sim::megalo::{
    rvas as megalo_rvas, ENGINE_VTABLE_MATRIX, GAME_ENGINE_SPECS, MEGALO_ACTIONS,
    MEGALO_CONDITIONS,
};
use blam_sim::multiplayer::rvas as mp_rvas;
use blam_sim::runtime::{
    rvas as runtime_rvas, LaunchState, SegmentTable, STRING_ID_NAMESPACES, TAG_GROUPS,
};
use blam_sim::sandbox::rvas as sandbox_rvas;

#[test]
fn cross_module_rvas_agree_across_all_subsystems() {
    // Bridge <-> Multiplayer shell RVAs
    assert_eq!(
        bridge_rvas::dll::G_BLAM_ENGINE_SHELL,
        mp_rvas::bridge::G_UE5_SHELL_HOST
    );
    assert_eq!(
        bridge_rvas::dll::QUEUE_DRAIN,
        mp_rvas::bridge::SHELL_COMMAND_QUEUE_DRAIN
    );

    // Bridge <-> Megalo quit-in-MP patch RVA
    assert_eq!(
        bridge_rvas::dll::CAT0_QUIT_MODE_CHECK_JNE,
        megalo_rvas::patches::QUIT_IN_MP_MODE_CHECK_JNE
    );

    // Megalo <-> Sandbox <-> Multiplayer engine table & vtables
    assert_eq!(
        megalo_rvas::engines::G_GAME_ENGINES,
        sandbox_rvas::globals::GAME_ENGINE_TABLE
    );
    assert_eq!(
        megalo_rvas::engines::G_GAME_ENGINES,
        mp_rvas::session::G_GAME_ENGINES
    );
    assert_eq!(
        megalo_rvas::engines::SANDBOX_ENGINE_SINGLETON,
        sandbox_rvas::globals::SANDBOX_ENGINE_INSTANCE
    );
    assert_eq!(
        megalo_rvas::engines::SANDBOX_ENGINE_VTABLE,
        sandbox_rvas::globals::SANDBOX_ENGINE_VTABLE
    );
    assert_eq!(
        megalo_rvas::engines::MEGALO_ENGINE_VTABLE,
        sandbox_rvas::globals::MEGALO_ENGINE_VTABLE
    );
    assert_eq!(
        megalo_rvas::engines::SHARED_GET_SIM_PROTOCOL_DISTRIBUTED,
        mp_rvas::session::ENGINE_GET_SIMULATION_PROTOCOL_DISTRIBUTED
    );
    assert_eq!(
        megalo_rvas::engines::SANDBOX_VARIANT_SIZE,
        sandbox_rvas::offsets::SANDBOX_VARIANT_TOTAL_SIZE
    );
    assert_eq!(
        megalo_rvas::engines::MEGALO_VARIANT_SIZE,
        sandbox_rvas::offsets::SANDBOX_VARIANT_BASE_SIZE
    );

    // Bridge Host[37] <-> IoStore ITagIoHandler vtable
    assert_eq!(
        HOST_SLOTS[37].sub_vtable_exe_rva,
        Some(bridge_rvas::exe::TAG_IO_HANDLER_IOSTORE_VTABLE)
    );
    assert_eq!(TAG_IO_SLOTS[11].vtable_offset, 0x58);

    // Runtime segment 15 slot offset and launch state 4 update RVA
    assert_eq!(
        runtime_rvas::tags::G_TAG_SEGMENT_15_DLL_DATA,
        runtime_rvas::tags::G_TAG_SEGMENTS + 15 * 8
    );
    assert_eq!(
        LaunchState::MainGameLaunchUpdate.spec().update_fn,
        Some(runtime_rvas::level::MAIN_GAME_LAUNCH_UPDATE)
    );
}

#[test]
fn all_catalogs_have_unique_names_and_keys() {
    let mut host_names = HashSet::new();
    for slot in &HOST_SLOTS {
        assert!(host_names.insert(slot.name), "dup host slot {}", slot.name);
    }
    let mut primary_names = HashSet::new();
    for slot in &PRIMARY_SHELL_SLOTS {
        assert!(primary_names.insert(slot.name), "dup primary slot {}", slot.name);
    }
    let mut group_fourccs = HashSet::new();
    let mut group_names = HashSet::new();
    for g in &TAG_GROUPS {
        assert!(group_fourccs.insert(g.fourcc), "dup tag group {:?}", g.fourcc);
        assert!(group_names.insert(g.name), "dup tag group name {}", g.name);
        if let Some(parent) = g.parent {
            assert!(
                TAG_GROUPS.iter().any(|p| p.fourcc == parent),
                "missing parent {:?} for {}",
                parent,
                g.name
            );
        }
    }
    let mut ns_names = HashSet::new();
    for ns in &STRING_ID_NAMESPACES {
        assert!(ns_names.insert(ns.name), "dup string-id namespace {}", ns.name);
    }
    let mut cond_names = HashSet::new();
    for c in &MEGALO_CONDITIONS {
        assert!(cond_names.insert(c.name), "dup condition {}", c.name);
    }
    assert_eq!(GAME_ENGINE_SPECS.len(), 4);
    assert_eq!(LIFECYCLE_COMMANDS.len(), 17);
    assert_eq!(MEGALO_ACTIONS.len(), 106);
}

#[test]
fn sandbox_vtable_diff_count_agrees_with_forge_and_megalo() {
    // Sandbox differs from Megalo on exactly 32 of the 114 slots
    let differing = ENGINE_VTABLE_MATRIX
        .iter()
        .filter(|row| row.sandbox != row.megalo)
        .count();
    assert_eq!(differing, 32);

    // Every Megalo action 1..=106 either runs a live handler or hits ACTION_NOOP_TARGET
    assert_eq!(
        MEGALO_ACTIONS
            .iter()
            .filter(|a| a.handler_rva == megalo_rvas::vm::ACTION_NOOP_TARGET)
            .count(),
        6
    );
}

#[test]
fn segment_table_fills_all_16_windows_cleanly() {
    let mut table = SegmentTable::new();
    table.register_dll_data_segment(0x1_80aa_0958);
    // Register 2 static segments (0, 1) and 13 dynamic heap segments (14 down to 2)
    for i in 0..2u64 {
        let base = 0x10_0000_0000 + (i << 30);
        let seg = table.register_static_segment(base + 0x100).unwrap();
        assert_eq!(seg as u64, i);
        let enc = table.encode(base + 0x100).unwrap();
        assert_eq!(table.decode(enc), Ok(base + 0x100));
    }
    for j in 0..13u64 {
        let base = 0x20_0000_0000 + (j << 30);
        let enc = table.encode(base + 0x204).unwrap();
        assert_eq!(table.decode(enc), Ok(base + 0x204));
    }
    assert_eq!(table.active_count(), 16);
    // 17th distinct 1 GiB window must fail with SegmentTableFull
    let overflow = 0x40_0000_0000u64;
    assert!(table.encode(overflow).is_err());
}
