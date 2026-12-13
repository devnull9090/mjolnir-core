/*
 * Single-Source CU4 ABI & RVA Header for MJOLNIR Native Modules
 *
 * Companion to `crates/blam-sim/src/hooks.rs`, `build_pin.rs`,
 * `megalo/vm.rs`, `chud/hud.rs`, `bridge/match_state.rs`, and `sandbox/`.
 * Tested for zero-drift parity by `crates/blam-sim/tests/native_abi_crosscheck.rs`.
 *
 * Pure C11 / C++11 header with zero external dependencies (MSVC /W4 /WX clean).
 */

#ifndef BLAM_CU4_ABI_H
#define BLAM_CU4_ABI_H

#include <stddef.h>
#include <stdint.h>

#if defined(__cplusplus)
#define BLAM_CU4_STATIC_ASSERT(cond, msg) static_assert(cond, msg)
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define BLAM_CU4_STATIC_ASSERT(cond, msg) _Static_assert(cond, msg)
#elif defined(_MSC_VER)
#define BLAM_CU4_STATIC_ASSERT(cond, msg) typedef char blam_cu4_sa_##__LINE__[(cond) ? 1 : -1]
#else
#define BLAM_CU4_STATIC_ASSERT(cond, msg) typedef char blam_cu4_sa_line[(cond) ? 1 : -1]
#endif

/* --------------------------------------------------------------------------
 * CU4 Build Pins (HaloSimulation_tag_release.dll & HaloCampaignEvolved.exe)
 * -------------------------------------------------------------------------- */
#define BLAM_CU4_DLL_BASE               0x180000000ULL
#define BLAM_CU4_EXE_BASE               0x140000000ULL
#define BLAM_CU4_DLL_SIZE               14668560u
#define BLAM_CU4_DLL_TIMESTAMP_STEAM    0x6a7a740au
#define BLAM_CU4_DLL_TIMESTAMP_GAMEPASS 0x6a7a741du

/* --------------------------------------------------------------------------
 * Verified CU4 Simulation DLL RVAs (HaloSimulation_tag_release.dll)
 * -------------------------------------------------------------------------- */
/* UE5 <-> Blam bridge */
#define BLAM_CU4_DLL_CREATE_SHELL            0x00006980u
#define BLAM_CU4_DLL_QUEUE_PUSH_CAT0         0x0000e140u
#define BLAM_CU4_DLL_QUEUE_PUSH_CAT3         0x0000e510u
#define BLAM_CU4_DLL_QUEUE_PUSH_CAT4         0x0000e5f0u
#define BLAM_CU4_DLL_QUEUE_DRAIN             0x0000e670u
#define BLAM_CU4_DLL_QUIT_MODE_CHECK_JNE     0x0000ef18u
#define BLAM_CU4_DLL_LAUNCH_ENGINE_BYTE      0x0000f6ddu
#define BLAM_CU4_DLL_SNAPSHOT_MATCH_STATE    0x00010420u
#define BLAM_CU4_DLL_SNAPSHOT_OBJECTS_UNITS  0x00011d20u
#define BLAM_CU4_DLL_SNAPSHOT_CAMERA_HUD     0x0001abd0u
#define BLAM_CU4_DLL_PUBLISH_FRAME_SNAPSHOT  0x001af290u

/* Multiplayer & Replication */
#define BLAM_CU4_DLL_CFG_MAX_FORGE_PLAYERS   0x01252a68u
#define BLAM_CU4_DLL_SESSION_IDLE            0x004bc900u
#define BLAM_CU4_DLL_CHANNEL_DISPATCH_MSG    0x004c7d00u
#define BLAM_CU4_DLL_VIEW_KILL               0x0050d050u
#define BLAM_CU4_DLL_GATEWAY_RECEIVE_OOB     0x0052fa90u
#define BLAM_CU4_DLL_LIFECYCLE_TRANSITION    0x005597e0u
#define BLAM_CU4_DLL_PREGAME_START_STATUS    0x0055a2a0u
#define BLAM_CU4_DLL_CONTROL_VIEW_SANDBOX    0x00565d90u

/* Megalo & Map Loading */
#define BLAM_CU4_DLL_MAIN_GAME_LOAD_MAP      0x0020d5d0u
#define BLAM_CU4_DLL_ZONE_SET_RESET_BRANCH   0x002ad2e2u
#define BLAM_CU4_DLL_ROUND_RESET_HOT_RELOAD  0x002ad560u
#define BLAM_CU4_DLL_MEGALO_ACTION_EXECUTE   0x00399110u
#define BLAM_CU4_MEGALO_ACTION101_TABLE_RVA  0x0039bde4u
#define BLAM_CU4_MEGALO_ACTION101_SLOT_COUNT 14u
#define BLAM_CU4_MEGALO_ACTION101_NULL_SLOT  10u
#define BLAM_CU4_DLL_MGLO_HANDLE_PATCH       0x003f8a8du
#define BLAM_CU4_DLL_MEGALO_EMIT_INCIDENT    0x00406560u

/* Forge / Sandbox Engine */
#define BLAM_CU4_DLL_PLAYER_CURSOR_HOLD      0x00301510u
#define BLAM_CU4_DLL_ACTION_GRAB_IMPL        0x00306890u
#define BLAM_CU4_DLL_ACTION_APPLY_PROPERTIES 0x003071e0u
#define BLAM_CU4_DLL_EDITOR_REQUEST_DISPATCH 0x004074c0u
#define BLAM_CU4_DLL_MAP_VARIANT_MARK_DIRTY  0x004d1b70u

/* Survival (Firefight) & AI */
#define BLAM_CU4_DLL_AI_PERCEPTION_UPDATE    0x0007ade0u
#define BLAM_CU4_DLL_AI_PLACE_INTERNAL       0x000fd810u
#define BLAM_CU4_DLL_AI_PLACE_MODE_GATE_JE   0x000fd83du
#define BLAM_CU4_DLL_VARIANT_INIT_DEFAULT    0x0021c4f0u
#define BLAM_CU4_DLL_HAVOK_PROXIES_INIT      0x003754a0u

/* Theater, Camera, HaloScript, Physics */
#define BLAM_CU4_DLL_HS_SHELL_EXECUTE        0x001f8710u
#define BLAM_CU4_DLL_HS_COMPILE_AND_EVALUATE 0x001f8b30u
#define BLAM_CU4_DLL_SAVED_FILM_OPEN_FILE    0x00214320u
#define BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE   0x00219b90u
#define BLAM_CU4_DLL_OBSERVER_COLLIDE        0x00233640u
#define BLAM_CU4_DLL_SAVED_FILM_DIR_UPDATE   0x0038ded0u
#define BLAM_CU4_DLL_SAVED_FILM_LIVE_REC     0x004d7570u
#define BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP     0x004d9150u
#define BLAM_CU4_DLL_SIM_CLOSE_SAVED_FILM    0x004dc920u
#define BLAM_CU4_DLL_VEHICLE_PHYSICS_UPDATE  0x00625fc0u
#define BLAM_CU4_DLL_OBJECT_SET_VELOCITY     0x00663b90u
#define BLAM_CU4_DLL_SIM_INIT_NEW_MAP_SLOT   0x0083a648u
#define BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP_SLOT 0x0083a650u
#define BLAM_CU4_DLL_SAVED_FILM_DIR_VTABLE   0x00882028u

#define BLAM_CU4_TLS_GAME_OPTIONS_OFFSET     0x60u
#define BLAM_CU4_TLS_DIRECTOR_GLOBALS_OFFSET 0x148u
#define BLAM_CU4_GAME_OPTIONS_GAME_MODE_OFF  0x10u
#define BLAM_CU4_GAME_OPTIONS_FILM_MODE_OFF  0x1dau
#define BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF 0x1dbu
#define BLAM_CU4_DIRECTOR_MODES_TABLE_OFF    0x6b0u

/* --------------------------------------------------------------------------
 * Verified CU4 UE5 Host EXE RVAs (HaloCampaignEvolved.exe)
 * -------------------------------------------------------------------------- */
#define BLAM_CU4_EXE_SYNC_EFFECTS_DISPATCH   0x07a0bfe0u
#define BLAM_CU4_EXE_SYNC_OBJECTS_DISPATCH   0x07a10340u
#define BLAM_CU4_EXE_HOST43_OPENED_FOR_READ  0x07a1dfe0u
#define BLAM_CU4_EXE_LAUNCHER_INITIALIZE     0x07b20a70u
#define BLAM_CU4_EXE_SYNC_DURING_PHYSICS     0x07b25450u
#define BLAM_CU4_EXE_HOST32_READ_INPUT       0x07b29220u
#define BLAM_CU4_EXE_CAMPAIGN_FLOW_SUBSYS    0x07b41a30u
#define BLAM_CU4_EXE_LOOSE_TAG_IO_OPEN       0x07b9e150u
#define BLAM_CU4_EXE_HOST45_PUBLISH_STATS    0x07ba1a50u

/* --------------------------------------------------------------------------
 * Verified CU4 ABI Constants & Sizes
 * -------------------------------------------------------------------------- */
#define BLAM_CU4_MATCH_STATE_PAYLOAD_BYTES   0x1f7d8u
#define BLAM_CU4_MATCH_REPORT_PLAYER_COUNT   4u
#define BLAM_CU4_MATCH_REPORT_PLAYER_STRIDE  0x2e80u
#define BLAM_CU4_PLAYER_GENERAL_STAT_COUNT   20u
#define BLAM_CU4_DAMAGE_SOURCE_COUNT         84u
#define BLAM_CU4_AI_RACE_COUNT               38u
#define BLAM_CU4_AI_RANK_COUNT               8u

#define BLAM_CU4_FORGE_REQ5_PROPS_OFFSET     0x08u
#define BLAM_CU4_FORGE_PROPERTIES_SIZE       0x1cu
#define BLAM_CU4_EDITOR_REQUEST_RAW_SIZE     0x40u
#define BLAM_CU4_OBSERVER_HOST_SNAPSHOT_SIZE 0x50u
#define BLAM_CU4_INCIDENT_PAYLOAD_SIZE       0x1cu
#define BLAM_CU4_SAVED_FILM_HEADER_BYTES     0x1f9b8u

#define BLAM_CU4_SANDBOX_VARIANT_SIZE        0xf890u
#define BLAM_CU4_MEGALO_VARIANT_SIZE         0xf860u
#define BLAM_CU4_CAMPAIGN_VARIANT_SIZE       0x0838u
#define BLAM_CU4_SURVIVAL_VARIANT_SIZE       0x09d0u

/* --------------------------------------------------------------------------
 * Exact Binary ABI Structs
 * -------------------------------------------------------------------------- */

/** 28-byte (0x1c B) incident payload forwarded by dll+0x406560 to Host[23] vtable[4]. */
typedef struct BlamIncidentPayloadC {
    uint32_t incident_string_id;
    int32_t  cause_player_index;
    uint32_t cause_object_handle;
    int32_t  effect_player_index;
    uint32_t effect_object_handle;
    int32_t  value;
    uint16_t flags;
    uint8_t  cause_team;
    uint8_t  effect_team;
} BlamIncidentPayloadC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamIncidentPayloadC) == BLAM_CU4_INCIDENT_PAYLOAD_SIZE,
                       "BlamIncidentPayloadC must be 0x1c (28) bytes");

/** 80-byte (0x50 B) camera/HUD observer snapshot pushed to Host[21]->slot_0. */
typedef struct BlamObserverHostSnapshotC {
    float    scale;
    float    forward[3];
    float    left[3];
    float    up[3];
    float    position[3];
    float    focus_or_velocity[3];
    float    vertical_fov_rad;
    float    depth_or_focus;
    float    fov_ratio;
    uint8_t  perspective_mode;
    uint8_t  pad4d[3];
} BlamObserverHostSnapshotC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamObserverHostSnapshotC) == BLAM_CU4_OBSERVER_HOST_SNAPSHOT_SIZE,
                       "BlamObserverHostSnapshotC must be 0x50 (80) bytes");

/** 28-byte (0x1c B) Forge object properties block (MapVariantEntry+0x30 / Request 5 +0x08). */
typedef struct BlamForgeObjectPropertiesC {
    float    shape_width_or_radius;
    float    shape_length;
    float    shape_top;
    float    shape_bottom;
    uint8_t  shape_type;
    int8_t   spawn_order;
    uint8_t  respawn_time;
    uint8_t  object_type;
    int16_t  label;
    uint8_t  flags;
    int8_t   team;
    uint8_t  extra_0;
    uint8_t  extra_1;
    int8_t   color;
    uint8_t  pad;
} BlamForgeObjectPropertiesC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamForgeObjectPropertiesC) == BLAM_CU4_FORGE_PROPERTIES_SIZE,
                       "BlamForgeObjectPropertiesC must be 0x1c (28) bytes");

/** 64-byte (0x40 B) Forge editor request packet queued into dll+0x4074c0. */
typedef struct BlamForgeEditorRequestC {
    uint8_t  payload[0x38];
    int32_t  player_index;
    uint16_t request_type;
    uint16_t pad;
} BlamForgeEditorRequestC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamForgeEditorRequestC) == BLAM_CU4_EDITOR_REQUEST_RAW_SIZE,
                       "BlamForgeEditorRequestC must be 0x40 (64) bytes");

/** 10-byte per-weapon / damage-source carnage counters serialized in Host[45] (15-bit masked). */
typedef struct BlamDamageSourceStatsC {
    uint16_t kills;
    uint16_t deaths;
    uint16_t betrayals;
    uint16_t suicides;
    uint16_t headshots;
} BlamDamageSourceStatsC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamDamageSourceStatsC) == 10,
                       "BlamDamageSourceStatsC must be 10 bytes");

/** 4-byte per-AI-race/rank carnage pair serialized in Host[45] (15-bit masked). */
typedef struct BlamAiCarnageCountsC {
    uint16_t kills;
    uint16_t betrayals;
} BlamAiCarnageCountsC;
BLAM_CU4_STATIC_ASSERT(sizeof(BlamAiCarnageCountsC) == 4,
                       "BlamAiCarnageCountsC must be 4 bytes");

/* --------------------------------------------------------------------------
 * Inline Helpers
 * -------------------------------------------------------------------------- */

/** Computes a runtime virtual address inside a loaded CU4 PE image. */
static inline uintptr_t blam_cu4_ptr(uintptr_t module_base, uint32_t rva) {
    return module_base + (uintptr_t)rva;
}

/**
 * Guards Megalo Action 101 button indices against out-of-bounds reads and
 * CU4's NULL crash hole at slot 10 (`dll+0x39bde4`).
 */
static inline int blam_cu4_megalo_button_slot_is_safe(uint8_t slot) {
    return (slot < (uint8_t)BLAM_CU4_MEGALO_ACTION101_SLOT_COUNT)
        && (slot != (uint8_t)BLAM_CU4_MEGALO_ACTION101_NULL_SLOT);
}

#endif /* BLAM_CU4_ABI_H */
