//! Integration cross-check ensuring `native/include/blam_cu4_abi.h` stays
//! bit-exact with `blam-sim` build pins, verified RVAs, ABI sizes, and
//! clean-room symbol rules.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use blam_sim::bridge::match_state::{
    AI_RACE_COUNT, AI_RANK_COUNT, DAMAGE_SOURCE_COUNT, MATCH_REPORT_PLAYER_COUNT,
    MATCH_REPORT_PLAYER_STRIDE, MATCH_STATE_PAYLOAD_BYTES, PLAYER_GENERAL_STAT_COUNT,
};
use blam_sim::bridge::rvas::{dll as bridge_dll, exe as bridge_exe};
use blam_sim::build_pin::{CU4, CU4_HOST_EXE};
use blam_sim::camera::rvas::{dll as camera_dll, exe as camera_exe};
use blam_sim::chud::{ObserverHostSnapshot, OBSERVER_HOST_SNAPSHOT_SIZE};
use blam_sim::haloscript::rvas::runtime as hs_runtime;
use blam_sim::megalo::rvas::{engines as megalo_engines, patches as megalo_patches, vm as megalo_vm};
use blam_sim::megalo::{BlamIncidentPayload, MEGALO_BUTTON_SLOTS};
use blam_sim::multiplayer::rvas::{init as mp_init, lifecycle as mp_lifecycle, session as mp_session};
use blam_sim::physics::rvas::{havok as phys_havok, object_types as phys_objs};
use blam_sim::replication::rvas::{messages as rep_msgs, views as rep_views};
use blam_sim::runtime::rvas::level as rt_level;
use blam_sim::sandbox::rvas::funcs as forge_funcs;
use blam_sim::sandbox::request::REQ5_PROPS_OFFSET;
use blam_sim::sandbox::{EditorRequestRaw, ForgeObjectProperties};
use blam_sim::survival::rvas::{ai as survival_ai, engine as survival_eng};
use blam_sim::theater::rvas::{dll as theater_dll, exe as theater_exe};
use blam_sim::theater::SAVED_FILM_HEADER_BYTES;
use blam_sim::world::rvas::snapshot as world_snap;

fn header_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("native")
        .join("include")
        .join("blam_cu4_abi.h")
}

fn parse_c_defines(src: &str) -> HashMap<String, u64> {
    let mut map = HashMap::new();
    for line in src.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("#define ") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        if !name.starts_with("BLAM_CU4_") || name.contains('(') {
            continue;
        }
        let Some(raw_val) = parts.next() else {
            continue;
        };
        let clean = raw_val
            .trim_end_matches("ULL")
            .trim_end_matches("UL")
            .trim_end_matches('u')
            .trim_end_matches('U');
        let parsed = if let Some(hex) = clean.strip_prefix("0x").or_else(|| clean.strip_prefix("0X"))
        {
            u64::from_str_radix(hex, 16)
        } else {
            clean.parse::<u64>()
        };
        if let Ok(v) = parsed {
            map.insert(name.to_string(), v);
        }
    }
    map
}

#[test]
fn native_c_abi_header_matches_blam_sim_and_clean_room_rules() {
    let path = header_path();
    let src = fs::read_to_string(&path).expect("read native/include/blam_cu4_abi.h");

    for forbidden in ["FUN_", "DAT_", "PTR_", "uStack_", "local_"] {
        assert!(
            !src.contains(forbidden),
            "forbidden auto-symbol prefix {forbidden} found in blam_cu4_abi.h"
        );
    }

    let defs = parse_c_defines(&src);
    let get = |k: &str| -> u64 {
        *defs
            .get(k)
            .unwrap_or_else(|| panic!("missing #define {k} in blam_cu4_abi.h"))
    };

    // Build pins
    assert_eq!(get("BLAM_CU4_DLL_BASE"), CU4.image_base);
    assert_eq!(get("BLAM_CU4_EXE_BASE"), CU4_HOST_EXE.image_base);
    assert_eq!(get("BLAM_CU4_DLL_SIZE"), CU4.size_bytes);
    assert_eq!(
        get("BLAM_CU4_DLL_TIMESTAMP_STEAM"),
        u64::from(CU4.pe_timestamp_steam)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_TIMESTAMP_GAMEPASS"),
        u64::from(CU4.pe_timestamp_gamepass)
    );

    // DLL RVAs
    assert_eq!(
        get("BLAM_CU4_DLL_CREATE_SHELL"),
        u64::from(bridge_dll::CREATE_BLAM_ENGINE_SHELL)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_QUEUE_PUSH_CAT0"),
        u64::from(bridge_dll::QUEUE_PUSH_CAT0_LIFECYCLE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_QUEUE_PUSH_CAT3"),
        u64::from(bridge_dll::QUEUE_PUSH_CAT3_CONSOLE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_QUEUE_PUSH_CAT4"),
        u64::from(bridge_dll::QUEUE_PUSH_CAT4_THEATER)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_QUEUE_DRAIN"),
        u64::from(bridge_dll::QUEUE_DRAIN)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_QUIT_MODE_CHECK_JNE"),
        u64::from(megalo_patches::QUIT_IN_MP_MODE_CHECK_JNE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_LAUNCH_ENGINE_BYTE"),
        u64::from(megalo_patches::LAUNCH_ENGINE_BYTE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SNAPSHOT_MATCH_STATE"),
        u64::from(bridge_dll::SNAPSHOT_WRITE_MATCH_STATE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SNAPSHOT_OBJECTS_UNITS"),
        u64::from(world_snap::SNAPSHOT_OBJECTS_UNITS)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SNAPSHOT_CAMERA_HUD"),
        u64::from(camera_dll::SNAPSHOT_CAMERA_HUD)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_PUBLISH_FRAME_SNAPSHOT"),
        u64::from(bridge_dll::PUBLISH_FRAME_SNAPSHOT)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_CFG_MAX_FORGE_PLAYERS"),
        u64::from(mp_init::CFG_MAX_FORGE_PLAYERS)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SESSION_IDLE"),
        u64::from(mp_session::SESSION_IDLE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_CHANNEL_DISPATCH_MSG"),
        u64::from(rep_msgs::CHANNEL_DISPATCH_MESSAGE)
    );
    assert_eq!(get("BLAM_CU4_DLL_VIEW_KILL"), u64::from(rep_views::VIEW_KILL));
    assert_eq!(
        get("BLAM_CU4_DLL_GATEWAY_RECEIVE_OOB"),
        u64::from(rep_msgs::GATEWAY_RECEIVE_OOB)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_LIFECYCLE_TRANSITION"),
        u64::from(mp_lifecycle::MANAGER_TRANSITION_TO_STATE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_PREGAME_START_STATUS"),
        u64::from(mp_lifecycle::PRE_GAME_GET_START_STATUS)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_CONTROL_VIEW_SANDBOX"),
        u64::from(rep_views::CONTROL_VIEW_WRITE_SANDBOX_TRANSFORM)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_MAIN_GAME_LOAD_MAP"),
        u64::from(rt_level::MAIN_GAME_LOAD_MAP)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_ZONE_SET_RESET_BRANCH"),
        u64::from(megalo_patches::ZONE_SET_MVAR_RESET_BRANCH)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_ROUND_RESET_HOT_RELOAD"),
        u64::from(megalo_vm::ROUND_RESET_HOT_RELOAD)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_MEGALO_ACTION_EXECUTE"),
        u64::from(megalo_vm::ACTION_EXECUTE)
    );
    assert_eq!(
        get("BLAM_CU4_MEGALO_ACTION101_TABLE_RVA"),
        u64::from(megalo_vm::ACTION_101_BUTTON_SUBTABLE)
    );
    assert_eq!(
        get("BLAM_CU4_MEGALO_ACTION101_SLOT_COUNT"),
        MEGALO_BUTTON_SLOTS.len() as u64
    );
    assert!(!MEGALO_BUTTON_SLOTS[get("BLAM_CU4_MEGALO_ACTION101_NULL_SLOT") as usize].active);
    assert_eq!(
        get("BLAM_CU4_DLL_MGLO_HANDLE_PATCH"),
        u64::from(megalo_patches::MGLO_CLOSED_HANDLE_SIZE_QUERY)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_MEGALO_EMIT_INCIDENT"),
        u64::from(megalo_vm::MEGALO_EMIT_INCIDENT)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_PLAYER_CURSOR_HOLD"),
        u64::from(forge_funcs::UPDATE_PLAYER_CURSOR_AND_HOLD)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_ACTION_GRAB_IMPL"),
        u64::from(forge_funcs::ACTION_GRAB_IMPL)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_ACTION_APPLY_PROPERTIES"),
        u64::from(forge_funcs::ACTION_APPLY_PROPERTIES)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_EDITOR_REQUEST_DISPATCH"),
        u64::from(forge_funcs::EDITOR_REQUEST_DISPATCH)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_MAP_VARIANT_MARK_DIRTY"),
        u64::from(forge_funcs::MAP_VARIANT_MARK_DIRTY)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_AI_PERCEPTION_UPDATE"),
        u64::from(survival_ai::AI_PERCEPTION_UPDATE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_AI_PLACE_INTERNAL"),
        u64::from(survival_ai::AI_PLACE_INTERNAL)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_AI_PLACE_MODE_GATE_JE"),
        u64::from(survival_ai::AI_PLACE_MODE_GATE_JE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_VARIANT_INIT_DEFAULT"),
        u64::from(survival_eng::VARIANT_INITIALIZE_DEFAULT)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_HAVOK_PROXIES_INIT"),
        u64::from(phys_havok::HAVOK_PROXIES_INIT)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_HS_SHELL_EXECUTE"),
        u64::from(hs_runtime::HS_SHELL_EXECUTE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_HS_COMPILE_AND_EVALUATE"),
        u64::from(hs_runtime::HS_COMPILE_AND_EVALUATE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SAVED_FILM_OPEN_FILE"),
        u64::from(theater_dll::SAVED_FILM_OPEN_FILE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE"),
        u64::from(camera_dll::DIRECTOR_SET_CAMERA_MODE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_OBSERVER_COLLIDE"),
        u64::from(camera_dll::OBSERVER_COLLIDE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SAVED_FILM_LIVE_REC"),
        u64::from(theater_dll::SAVED_FILM_LIVE_RECORDER)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP"),
        u64::from(theater_dll::SIM_DISPOSE_OLD_MAP)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SIM_CLOSE_SAVED_FILM"),
        u64::from(theater_dll::SIM_CLOSE_SAVED_FILM)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SIM_INIT_NEW_MAP_SLOT"),
        u64::from(theater_dll::SIM_INIT_NEW_MAP_TABLE_SLOT)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP_SLOT"),
        u64::from(theater_dll::SIM_DISPOSE_OLD_MAP_TABLE_SLOT)
    );
    assert_eq!(get("BLAM_CU4_GAME_OPTIONS_GAME_MODE_OFF"), 0x10);
    assert_eq!(get("BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF"), 0x1db);
    assert_eq!(
        get("BLAM_CU4_DLL_VEHICLE_PHYSICS_UPDATE"),
        u64::from(phys_objs::VEHICLE_PHYSICS_UPDATE)
    );
    assert_eq!(
        get("BLAM_CU4_DLL_OBJECT_SET_VELOCITY"),
        u64::from(phys_havok::OBJECT_SET_VELOCITY)
    );

    // EXE RVAs
    assert_eq!(
        get("BLAM_CU4_EXE_SYNC_EFFECTS_DISPATCH"),
        u64::from(bridge_exe::SYNC_EFFECTS_DISPATCH)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_SYNC_OBJECTS_DISPATCH"),
        u64::from(bridge_exe::SYNC_OBJECTS_DISPATCH)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_HOST43_OPENED_FOR_READ"),
        u64::from(theater_exe::HOST43_ON_OPENED_FOR_READ)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_LAUNCHER_INITIALIZE"),
        u64::from(bridge_exe::LAUNCHER_INITIALIZE_ENTRY)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_SYNC_DURING_PHYSICS"),
        u64::from(bridge_exe::SYNC_DURING_PHYSICS_TICK)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_HOST32_READ_INPUT"),
        u64::from(camera_exe::HOST32_READ_INPUT)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_CAMPAIGN_FLOW_SUBSYS"),
        u64::from(bridge_exe::CAMPAIGN_FLOW_GAME_SUBSYSTEM)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_LOOSE_TAG_IO_OPEN"),
        u64::from(bridge_exe::LOOSE_TAG_IO_OPEN)
    );
    assert_eq!(
        get("BLAM_CU4_EXE_HOST45_PUBLISH_STATS"),
        u64::from(bridge_exe::HOST45_SLOT0_PUBLISH_MATCH_STATS)
    );

    // Sizes and ABI constants
    assert_eq!(
        get("BLAM_CU4_MATCH_STATE_PAYLOAD_BYTES"),
        MATCH_STATE_PAYLOAD_BYTES as u64
    );
    assert_eq!(
        get("BLAM_CU4_MATCH_REPORT_PLAYER_COUNT"),
        MATCH_REPORT_PLAYER_COUNT as u64
    );
    assert_eq!(
        get("BLAM_CU4_MATCH_REPORT_PLAYER_STRIDE"),
        MATCH_REPORT_PLAYER_STRIDE as u64
    );
    assert_eq!(
        get("BLAM_CU4_PLAYER_GENERAL_STAT_COUNT"),
        PLAYER_GENERAL_STAT_COUNT as u64
    );
    assert_eq!(
        get("BLAM_CU4_DAMAGE_SOURCE_COUNT"),
        DAMAGE_SOURCE_COUNT as u64
    );
    assert_eq!(get("BLAM_CU4_AI_RACE_COUNT"), AI_RACE_COUNT as u64);
    assert_eq!(get("BLAM_CU4_AI_RANK_COUNT"), AI_RANK_COUNT as u64);
    assert_eq!(
        get("BLAM_CU4_FORGE_REQ5_PROPS_OFFSET"),
        REQ5_PROPS_OFFSET as u64
    );
    assert_eq!(
        get("BLAM_CU4_FORGE_PROPERTIES_SIZE"),
        std::mem::size_of::<ForgeObjectProperties>() as u64
    );
    assert_eq!(
        get("BLAM_CU4_EDITOR_REQUEST_RAW_SIZE"),
        std::mem::size_of::<EditorRequestRaw>() as u64
    );
    assert_eq!(
        get("BLAM_CU4_OBSERVER_HOST_SNAPSHOT_SIZE"),
        OBSERVER_HOST_SNAPSHOT_SIZE as u64
    );
    assert_eq!(
        get("BLAM_CU4_OBSERVER_HOST_SNAPSHOT_SIZE"),
        std::mem::size_of::<ObserverHostSnapshot>() as u64
    );
    assert_eq!(
        get("BLAM_CU4_INCIDENT_PAYLOAD_SIZE"),
        std::mem::size_of::<BlamIncidentPayload>() as u64
    );
    assert_eq!(
        get("BLAM_CU4_SAVED_FILM_HEADER_BYTES"),
        SAVED_FILM_HEADER_BYTES as u64
    );
    assert_eq!(
        get("BLAM_CU4_DLL_SAVED_FILM_DIR_VTABLE"),
        camera_dll::VTABLE_DIRECTOR_SAVED_FILM as u64
    );
    assert_eq!(
        get("BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE"),
        camera_dll::DIRECTOR_SET_CAMERA_MODE as u64
    );
    assert_eq!(
        get("BLAM_CU4_SANDBOX_VARIANT_SIZE"),
        megalo_engines::SANDBOX_VARIANT_SIZE as u64
    );
    assert_eq!(
        get("BLAM_CU4_MEGALO_VARIANT_SIZE"),
        megalo_engines::MEGALO_VARIANT_SIZE as u64
    );
    assert_eq!(
        get("BLAM_CU4_CAMPAIGN_VARIANT_SIZE"),
        megalo_engines::CAMPAIGN_VARIANT_SIZE as u64
    );
    assert_eq!(
        get("BLAM_CU4_SURVIVAL_VARIANT_SIZE"),
        megalo_engines::SURVIVAL_VARIANT_SIZE as u64
    );
}
