// MJOLNIR Forge — the native half of mods/MJOLNIRForge.
//
// Halo Campaign Evolved's simulation still carries Halo Reach's Forge: game
// engine 1 ("sandbox"), whose players turn into a flying monitor and grab,
// move, duplicate and delete the map's objects (docs/re/forge_engine.md).
// Every edit is a request the simulation queues and applies itself, the same
// path a Reach Forge session used, so a host's edits reach the session the
// engine's own way. Nothing on the Unreal side feeds it: the controls that
// would send those requests are never written. This DLL sends them.
//
// How it works, and why it is this shape:
//
//   * The sandbox engine's vtable slot 113 is a routine the engine calls once
//     a tick, and only while the sandbox engine runs. This DLL swaps that one
//     pointer for its own routine, which calls the original and then acts on
//     whatever the Lua half asked for. No code is patched, the swap is a
//     single aligned pointer write, and outside a Forge game nothing calls it.
//     Game state is thread-local in this engine, so the requests have to be
//     built on the simulation's own thread: that is where slot 113 runs.
//
//   * A request is the 0x40-byte record the engine's own input loop (sandbox
//     slot 30, 0x302260) builds and hands to 0x4074c0: payload at +0, player
//     index at +0x38, type at +0x3c. All 15 native request types (0..14) are
//     wired, including Request 5 object properties packed at req + 0x08. Only
//     objects the editor cannot drag (CE's markers lacking Havok physics) are
//     placed and carried by the DLL; see those sections.
//
//   * The palette is the scenario's own `map variant palettes` block, read
//     where the engine reads it. The DLL keeps which entry is selected and
//     lists every entry in forge_palette.txt for the Lua half.
//
//   * Layouts: the map variant (what Forge edits) is saved with the
//     simulation's own encoder into a Reach-style `.mvar` file,
//     layouts\<MAP>.mvar beside native\, and read back with its decoder
//     (docs/re/map_variant_format.md). A saved layout replaces the map's own
//     in every game on that map, Forge or not: new-map's one call that builds
//     the variant from the scenario (0x2ace53 -> 0x32cc00) is pointed at a
//     wrapper that copies the layout in instead, the way the engine copies a
//     session-supplied variant (0x32bdb0). In a Forge game the Monitor can
//     also save, reload and revert to the map's own layout on the spot.
//
//   * UE4SS's Lua loads this DLL with `package.loadlib` and calls the exports
//     below: legacy hotkey exports take no arguments (setting bits in one word
//     the simulation thread swaps out), while v2 exports accept typed arguments
//     and return values through `../lobby/lua_channel.h` (queued in a bounded
//     action ring). Editor state goes the other way through a snapshot that
//     `pump`, called from Lua, writes to forge_state.txt next to this DLL.
//
// Every RVA below is specific to one build of HaloSimulation_tag_release.dll.
// `open` refuses to install unless the DLL's PE timestamp matches and the
// slots hold what CU4 has there, so a game update degrades to a status line
// rather than a crash.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <intrin.h>
#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "pack_bindings.h"
#include "layout_files.h"
#include "layout_revert.h"
#include "forge_vehicles.h"
#include "layout_blf.h"
#include "layout_bounds.h"
#include "utility_properties.h"
#include "authored_utilities.h"
#include "forge_liveness.h"
#include "placement_controls.h"
#include "../lobby/lua_channel.h"
#include "forge_properties.h"
#include "forge_requests.h"
#include "forge_actions.h"
#include "forge_gamepad.h"

// ---- Build profiles: HaloSimulation_tag_release.dll -------------------------
// Steam CU4 and Game Pass CU4 differ only in the header timestamp (docs/game_pass.md).
// CU5 (Firefight update) shifted both RVAs and several struct offsets.
typedef struct {
    const char *label;
    uint32_t timestamp;
    uint32_t rva_sandbox_vtable;
    uint32_t rva_sandbox_var_vtbl;
    uint32_t rva_active_sandbox;
    uint32_t rva_slot_index;
    uint32_t slot_tick;
    uint32_t rva_slot_tick;
    uint32_t rva_send_request;
    uint32_t rva_is_editing;
    uint32_t rva_place_check;
    uint32_t rva_tag_table;
    uint32_t rva_can_create;
    uint32_t rva_scenario;
    uint32_t rva_block_bases;
    uint32_t rva_mv_live;
    uint32_t rva_mv_encode;
    uint32_t rva_mv_decode;
    uint32_t rva_mv_copy;
    uint32_t rva_mv_from_scenario;
    uint32_t rva_mv_delete_all;
    uint32_t rva_mv_create_all;
    uint32_t rva_mv_budget;
    uint32_t rva_apply_properties;
    uint32_t rva_mv_entry_dirty;
    uint32_t rva_new_map_build;
    uint32_t rva_mv_add_entry;
    uint32_t rva_mv_create;
    uint32_t rva_mv_flat_index;
    uint32_t rva_mv_quota_add;
    uint32_t rva_drag_array;
    uint32_t rva_object_origin;
    uint32_t rva_unit_view_origin;
    uint32_t rva_object_axes;
    uint32_t rva_object_pre_move;
    uint32_t rva_object_set_pose;
    uint32_t rva_object_modified;
    size_t mv_size;
    size_t mv_encoding_version;
    size_t mv_map_id;
    size_t mv_guid;
    size_t mv_bounds;
    size_t mv_budget;
    size_t mv_label_strings;
    size_t mv_labels;
    size_t mv_label_count;
    size_t mv_entry_table;
    size_t mv_quotas;
    size_t player_stride;
    size_t options_game_variant;
    size_t sandbox_tail_offset;
    size_t scenario_palettes;
    size_t object_mp_block;
} sim_profile_t;

static const sim_profile_t SIM_PROFILES[] = {
    {
        "CU4 Steam",
        0x6a7a740au,
        0x85d740u,  0x83c470u,  0x2c33ab0u, 0x6970u, 113u, 0x3036f0u,
        0x4074c0u,  0x2fe810u,  0x306550u,  0x182d1e8u, 0x3049e0u, 0x10c3558u, 0x2c2ccc0u,
        0x32b600u,  0x32cfb0u,  0x32d810u,  0x32bdb0u,  0x32cc00u, 0x32f710u,  0x32f6a0u,
        0x32e300u,  0x3071e0u,  0x4d1b70u,  0x2ace53u,  0x32eff0u, 0x32f450u,  0x32ce10u,
        0x32e3b0u,  0x10ccc90u, 0x5a6780u,  0x603860u,  0x5a6ae0u, 0x5ec880u,  0x59f600u,
        0x59f470u,
        0xd9c0u, 0x2b0u, 0x2b4u, 0x2b8u, 0x2c8u, 0x2e0u,
        0x2f4u,  0x12f8u, 0x14f8u, 0x14fcu, 0xd640u,
        0x4b0u,  0x15f0u, 0xf860u, 0x214u, 0x124u,
    },
    {
        "CU4 Game Pass",
        0x6a7a741du,
        0x85d740u,  0x83c470u,  0x2c33ab0u, 0x6970u, 113u, 0x3036f0u,
        0x4074c0u,  0x2fe810u,  0x306550u,  0x182d1e8u, 0x3049e0u, 0x10c3558u, 0x2c2ccc0u,
        0x32b600u,  0x32cfb0u,  0x32d810u,  0x32bdb0u,  0x32cc00u, 0x32f710u,  0x32f6a0u,
        0x32e300u,  0x3071e0u,  0x4d1b70u,  0x2ace53u,  0x32eff0u, 0x32f450u,  0x32ce10u,
        0x32e3b0u,  0x10ccc90u, 0x5a6780u,  0x603860u,  0x5a6ae0u, 0x5ec880u,  0x59f600u,
        0x59f470u,
        0xd9c0u, 0x2b0u, 0x2b4u, 0x2b8u, 0x2c8u, 0x2e0u,
        0x2f4u,  0x12f8u, 0x14f8u, 0x14fcu, 0xd640u,
        0x4b0u,  0x15f0u, 0xf860u, 0x214u, 0x124u,
    },
    {
        "CU5 Steam",
        0x6b0f0a65u,
        0x869a28u,  0x83b788u,  0x2bc64b0u, 0x6ab0u, 117u, 0x329b10u,
        0x41bee0u,  0x324d10u,  0x32c990u,  0x17c1250u, 0x32ae20u, 0x1093ed0u, 0x2bbf400u,
        0x34ca30u,  0x34e3c0u,  0x34ec20u,  0x34d1e0u,  0x34e010u, 0x350b30u,  0x350ac0u,
        0x34f710u,  0x32d620u,  0x4d6dd0u,  0x29c353u,  0x350400u, 0x350870u,  0x34e220u,
        0x34f7c0u,  0x109d528u, 0x5ac6f0u,  0x605f50u,  0x5aca50u, 0x5ef0c0u,  0x5a58d0u,
        0x5a5740u,
        0xd890u, 0x180u, 0x184u, 0x188u, 0x198u, 0x1b0u,
        0x1c4u,  0x11c8u, 0x13c8u, 0x13ccu, 0xd510u,
        0x500u,  0xf60u, 0xf968u, 0x228u, 0x104u,
    },
    {
        "CU5 Steam 27436018",
        0x6b21bb78u,
        0x869a10u,  0x83b478u,  0x2bc6590u, 0x6910u, 117u, 0x329aa0u,
        0x41bd10u,  0x324ca0u,  0x32c920u,  0x17c1250u, 0x32adb0u, 0x1093fd0u, 0x2bbf400u,
        0x34c740u,  0x34e0d0u,  0x34e930u,  0x34cef0u,  0x34dd20u, 0x350840u,  0x3507d0u,
        0x34f420u,  0x32d5b0u,  0x4d6aa0u,  0x29c1b3u,  0x350110u, 0x350580u,  0x34df30u,
        0x34f4d0u,  0x109d630u, 0x5acbd0u,  0x606380u,  0x5acf30u, 0x5ef550u,  0x5a5d80u,
        0x5a5bf0u,
        0xd890u, 0x180u, 0x184u, 0x188u, 0x198u, 0x1b0u,
        0x1c4u,  0x11c8u, 0x13c8u, 0x13ccu, 0xd510u,
        0x500u,  0xf60u, 0xf968u, 0x228u, 0x104u,
    },
    {
        "CU5 Game Pass 1174353",
        0x6b21bd9au,
        0x869a10u,  0x83b478u,  0x2bc6590u, 0x6910u, 117u, 0x329aa0u,
        0x41bd10u,  0x324ca0u,  0x32c920u,  0x17c1250u, 0x32adb0u, 0x1093fd0u, 0x2bbf400u,
        0x34c740u,  0x34e0d0u,  0x34e930u,  0x34cef0u,  0x34dd20u, 0x350840u,  0x3507d0u,
        0x34f420u,  0x32d5b0u,  0x4d6aa0u,  0x29c1b3u,  0x350110u, 0x350580u,  0x34df30u,
        0x34f4d0u,  0x109d630u, 0x5acbd0u,  0x606380u,  0x5acf30u, 0x5ef550u,  0x5a5d80u,
        0x5a5bf0u,
        0xd890u, 0x180u, 0x184u, 0x188u, 0x198u, 0x1b0u,
        0x1c4u,  0x11c8u, 0x13c8u, 0x13ccu, 0xd510u,
        0x500u,  0xf60u, 0xf968u, 0x228u, 0x104u,
    },
};

static const sim_profile_t *g_sim;

static const sim_profile_t *find_sim_profile(uint32_t stamp) {
    for (size_t i = 0; i < sizeof SIM_PROFILES / sizeof SIM_PROFILES[0]; i++) {
        if (SIM_PROFILES[i].timestamp == stamp) return &SIM_PROFILES[i];
    }
    return NULL;
}

#define MV_SIZE_MAX          0xd9c0u
#define MV_ENTRIES           651
#define MV_ENTRY_STRIDE      0x4c
#define MV_BITS_BYTES        0x7000     // the buffer the engine's own normaliser uses

// The thread-local block (TLS[_tls_index]) and the structures it points at.
#define TLS_OBJECTS          0x20       // object data array
#define TLS_PLAYERS          0x30       // player data array
#define TLS_ENGINE_GLOBALS   0x38       // game-engine globals, G
#define TLS_PLAYER_USERS     0x118      // player -> local user map
#define ARRAY_DATA           0x50       // a data array's element pointer
#define ARRAY_COUNT          0x44       // a data array's slots in use (the high-water mark)
#define PLAYER_UNIT          0x28       // the player's unit, -1 none
#define PLAYER_USER          0x34       // +p*4 in the user map: local user index
#define OBJECT_ENTRY         0x18       // object array entry: +0x10 the object
#define G_EDITOR_STATE       0x17a4     // + p*300: the player's editor state
#define G_SETTLING_COUNT     0x2c64     // i32: post-release Normal objects still settling (max 32)
#define G_MEGALO_TRIGGERS    0x2c69     // u8: live Megalo script tick + round timer gate
#define EDITOR_STRIDE        300
#define EDITOR_HELD          0x4        // the held object, -1 none
#define EDITOR_CURSOR        0x8        // the object under the cursor, -1 none
#define EDITOR_DISTANCE      0xc        // grab distance (the cursor reaches at least 5)
#define EDITOR_POINT         0x10       // the cursor point, 3 floats
#define EDITOR_AXES_MODE     0x38       // i32: 0 global, 1 local rotation axes
#define EDITOR_HOLD_AXES     0x40       // the held object's forward, left, up (3 floats each)
#define EDITOR_HOLD_POS      0x64       // the held object's target position (3 floats)
#define EDITOR_HOLD_BASIS    0x70       // the same, as the snap's reference
#define EDITOR_SNAP          0xc8       // rotation snap index: 0 free, 90, 45, 30, 15, 5 degrees
#define TAG_ENTRY_STRIDE     0x30       // tag table entry: +0x10 path
#define MAX_PLAYERS          16

// The scenario's `map variant palettes` (docs/re/forge_engine.md, "Palettes").
#define SCENARIO_MAP_ID      0x10
#define PALETTE_DWORDS       5          // name, flags, entries (count, handle), thorage
#define PALETTE_NAME_SID     0x0        // u32 string id used by Request 9
#define PALETTE_FLAGS        0x4        // u16 flags: bit 0 = hidden
#define PALETTE_ENTRIES      0x8
#define ENTRY_DWORDS         7          // name, variants (count, handle), ?, max allowed, price, thorage
#define ENTRY_VARIANTS       0x4
#define ENTRY_MAX_ALLOWED    0x10       // 0: no quota
#define ENTRY_PRICE          0x14
#define VARIANT_DWORDS       6          // object reference (tag index at +0x10), variant name
#define VARIANT_TAG          0x10
#define MAX_PALETTES         16         // a request carries the palette in 4 bits
#define MAX_ENTRIES          256        // and the entry in 8
#define MAX_ROWS             512        // entries listed, all palettes together
#define RESCAN_TICKS         60         // re-read the palettes about every two seconds

enum {
    REQ_PLACE = FORGE_REQ_PLACE,
    REQ_DELETE = FORGE_REQ_DELETE,
    REQ_TOGGLE = FORGE_REQ_TOGGLE,
    REQ_GRAB = FORGE_REQ_GRAB,
    REQ_RELEASE = FORGE_REQ_RELEASE,
    REQ_SET_PROPERTIES = FORGE_REQ_SET_PROPERTIES,
    REQ_EDIT_QUOTA = FORGE_REQ_EDIT_QUOTA,
    REQ_START_NEW_ROUND = FORGE_REQ_START_NEW_ROUND,
    REQ_DELETE_ALL_TYPE = FORGE_REQ_DELETE_ALL_TYPE,
    REQ_DELETE_ALL_PALETTE = FORGE_REQ_DELETE_ALL_PALETTE,
    REQ_DUPLICATE = FORGE_REQ_DUPLICATE,
    REQ_SET_HELD_TRANSFORM = FORGE_REQ_SET_HELD_TRANSFORM,
    REQ_ROTATION_SNAP = FORGE_REQ_ROTATION_SNAP,
    REQ_MEGALO_TRIGGERS = FORGE_REQ_MEGALO_TRIGGERS,
    REQ_AXES_MODE = FORGE_REQ_AXES_MODE,
};

enum {
    CMD_TOGGLE = 1 << 0,
    CMD_GRAB = 1 << 1,
    CMD_DELETE = 1 << 2,
    CMD_DUPLICATE = 1 << 3,
    CMD_NEARER = 1 << 4,
    CMD_FARTHER = 1 << 5,
    CMD_PLACE = 1 << 6,
    CMD_NEXT_ITEM = 1 << 7,
    CMD_PREV_ITEM = 1 << 8,
    CMD_NEXT_CATEGORY = 1 << 9,
    CMD_PREV_CATEGORY = 1 << 10,
    CMD_SAVE = 1 << 11,
    CMD_LOAD = 1 << 12,
    CMD_REVERT = 1 << 13,
    CMD_TEAM = 1 << 14,
    CMD_LABEL = 1 << 15,
    CMD_RESPAWN = 1 << 16,
    CMD_ORDER = 1 << 17,
    CMD_ROTATE_LEFT = 1 << 18,
    CMD_ROTATE_RIGHT = 1 << 19,
    CMD_CHANNEL = 1 << 20,
    CMD_PHYSICS = 1 << 21,
    CMD_GRID = 1 << 22,
    CMD_ROTATION_SNAP = 1 << 23,
    CMD_REVERT_CONFIRMED = 1 << 24, // never a key: the second press, waiting out a drop
};

#define DISTANCE_STEP 0.5f
#define DISTANCE_MIN  1.0f
#define DISTANCE_MAX  60.0f

typedef void (*tick_fn)(void *self, void *a, void *b, void *c);
typedef void (*send_fn)(uint8_t *request);
typedef uint8_t (*is_editing_fn)(uint32_t player);
typedef uint8_t (*place_check_fn)(uint32_t unused, uint32_t object, void *a, void *b, void *c);
typedef uint8_t (*can_create_fn)(uint64_t tag, void *out);
typedef void *(*mv_live_fn)(void);
typedef void (*mv_encode_fn)(void *mv, void *bits);
typedef uint8_t (*mv_decode_fn)(void *mv, void *bits);
typedef void (*mv_copy_fn)(void *dst, const void *src, uint8_t flag);
typedef void (*mv_build_fn)(void *mv);
typedef void (*mv_void_fn)(void);
typedef void (*mv_entry_fn)(uint32_t entry, uint32_t how);
typedef int (*mv_flat_fn)(void *unused, uint32_t palette, uint32_t entry);
typedef void (*apply_properties_fn)(uint32_t player_handle, uint32_t object, const void *properties);

// ---- State --------------------------------------------------------------------
static uint8_t *g_base;
static tick_fn g_original_tick;
static send_fn g_send;
static is_editing_fn g_is_editing;
static place_check_fn g_place_check;
static can_create_fn g_can_create;
static mv_live_fn g_mv_live;
static mv_encode_fn g_mv_encode;
static mv_decode_fn g_mv_decode;
static mv_copy_fn g_mv_copy;
static mv_build_fn g_mv_from_scenario, g_mv_create_all, g_mv_budget;
static mv_void_fn g_mv_delete_all;
static mv_entry_fn g_mv_entry_dirty;
static mv_flat_fn g_mv_flat;
static apply_properties_fn g_apply_properties;
static unsigned g_tls_index = ~0u;
static int g_installed;
static int g_start_hook;               // new-map's call goes through layout_new_map

static volatile LONG g_commands;
// When the last command arrived (GetTickCount64). The simulation does not
// tick while the pause menu is up, so a key pressed there would otherwise
// act on resume; commands older than this are dropped.
static volatile LONG64 g_command_at;
#define COMMAND_MAX_AGE_MS 750

// The palettes, as the simulation thread last read them: one row per
// palette entry variant (maps with multiple variants per entry expose all of them).
typedef struct {
    uint8_t palette, entry, variant;
    uint8_t placeable;  // RVA_CAN_CREATE said yes when it was read
    uint32_t palette_sid;
    char group[5];
    char tag[96];
    char path[224];
    int32_t maximum, price; // the entry's quota (0: none) and price
    int32_t placed;         // how many the map variant has (its quota record)
    int32_t quota_min, quota_max;
} palette_row_t;

static palette_row_t g_rows[MAX_ROWS];
static int g_row_count;
static unsigned g_rows_version;      // bumped when the list changes
static unsigned g_rows_published = ~0u;
static int g_selected = -1;          // a row index, -1 none
static unsigned g_rescan;            // ticks until the next read
static int g_lifted;                 // times lift_bake_quotas lifted a palette's quotas
static unsigned g_grid, g_rotation_snap; // session-local placement settings
static forge_action_queue_t g_actions;   // parameterized Lua -> simulation actions
static forge_gamepad_t g_pad;            // XInput controller state machine (sim thread only)
static forge_ui_ring_t g_ui_ring;        // controller -> Lua UI navigation events
static volatile LONG g_ui_capture;       // 1 when Forge Create/Inspector menu is open
static volatile LONG64 g_ui_capture_ms;  // heartbeat timestamp for ReadInput capture
static volatile LONG g_pad_preset;       // 0 = hybrid, 1 = reach (atomic Lua -> sim)
static volatile LONG g_kbm_notify;       // 1 when keyboard/mouse input occurred (atomic Lua -> sim)
static volatile LONG g_pad_rotating;     // 1 while holding LT to 3-axis rotate

// ---- XInput + safe ReadInput capture hook (same pattern as mjolnir_flycam.c) ----
typedef struct {
    uint16_t wButtons;
    uint8_t bLeftTrigger, bRightTrigger;
    int16_t sThumbLX, sThumbLY, sThumbRX, sThumbRY;
} fg_xinput_gamepad_t;

typedef struct {
    uint32_t dwPacketNumber;
    fg_xinput_gamepad_t Gamepad;
} fg_xinput_state_t;

typedef uint32_t (WINAPI *fg_xinput_get_state_fn)(uint32_t user, fg_xinput_state_t *state);
static fg_xinput_get_state_fn g_xinput_get_state;
static int g_xinput_tried;

static void xinput_ensure(void) {
    if (g_xinput_tried) return;
    g_xinput_tried = 1;
    HMODULE mod = LoadLibraryA("XInput1_4.dll");
    if (!mod) mod = LoadLibraryA("xinput9_1_0.dll");
    if (mod) g_xinput_get_state = (fg_xinput_get_state_fn)GetProcAddress(mod, "XInputGetState");
}

static void xinput_read(forge_pad_raw_t *out) {
    memset(out, 0, sizeof *out);
    xinput_ensure();
    if (!g_xinput_get_state) return;
    for (uint32_t u = 0; u < 4; u++) {
        fg_xinput_state_t st;
        memset(&st, 0, sizeof st);
        if (g_xinput_get_state(u, &st) == 0) {
            out->connected = 1;
            out->buttons = st.Gamepad.wButtons;
            out->lt = st.Gamepad.bLeftTrigger;
            out->rt = st.Gamepad.bRightTrigger;
            out->lx = st.Gamepad.sThumbLX;
            out->ly = st.Gamepad.sThumbLY;
            out->rx = st.Gamepad.sThumbRX;
            out->ry = st.Gamepad.sThumbRY;
            return;
        }
    }
}

/* ReadInput patterns (CU4 RVA 0x7b29220, CU5 RVA 0x7da8010) from native/flycam/mjolnir_flycam.c.
   Swapped ONLY while a Forge UI overlay is open or LT 3-axis rotate is held,
   with a 2.5 s deadman so the player can never be stranded locked. */
static const short RI_PATTERN_CU4[] = {
    0x48, 0x8B, 0xC4, 0x48, 0x89, 0x58, 0x20, 0x55, 0x56, 0x57, 0x48, 0x81, 0xEC, 0xF0, 0x03, 0x00,
    0x00, 0xC5, 0xF8, 0x29, 0x70, 0xD8, 0x48, 0x8D, 0x69, 0x08, 0x8B, 0xDA, 0x48, 0x8B, 0xF9, 0x49,
    0x8B, 0xF0, 0xC5, 0xF8, 0x29, 0x78, 0xC8, 0x48, 0x8B, 0xCD, 0xC5, 0x78, 0x29, 0x40, 0xB8, 0xFF,
    0x15, -1,   -1,   -1,   -1,   0x33, 0xD2, 0x48, 0x8D, 0x8C, 0x24, 0x40, 0x01, 0x00, 0x00, 0x41,
    0xB8, 0x34, 0x01, 0x00, 0x00, 0xE8, -1,   -1,   -1,   -1,   0x48, 0x8D, 0x43, 0x04, 0x48, 0x03,
    0xC0, 0x48, 0x8B, 0x1C, 0xC7, 0x48, 0x85, 0xDB, 0x0F, 0x84, -1,   -1,   -1,   -1,   0x48, 0x8D,
    0x7B, 0x18, 0x48, 0x8B, 0xCF, 0xFF, 0x15, -1,   -1,   -1,   -1,   0x80, 0xBB, 0x74, 0x01, 0x00,
    0x00, 0x00, 0x75, 0x2F, 0x48, 0x8D, 0x4B, 0x44, 0x33, 0xD2, 0x41, 0xB8, 0x00, 0x01, 0x00, 0x00,
    0xE8, -1,   -1,   -1,   -1,   0xC5, 0xF9, 0xEF, 0xC0, 0xC5, 0xF8, 0x11, 0x83, 0x44, 0x01, 0x00,
    0x00, 0xC5, 0xF8, 0x11, 0x83, 0x50, 0x01, 0x00, 0x00, 0xC7, 0x83, 0x58, 0x01, 0x00, 0x00, 0x00,
    0x00, 0xF0, 0x42,
};

static const short RI_PATTERN_CU5[] = {
    0x48, 0x8B, 0xC4, 0x41, 0x56, 0x48, 0x81, 0xEC, 0x10, 0x04, 0x00, 0x00, 0x48, 0x89, 0x58, 0x20,
    0x4C, 0x8D, 0x71, 0x08, 0x48, 0x89, 0x70, 0xE8, 0x49, 0x8B, 0xF0, 0x48, 0x89, 0x78, 0xE0, 0x48,
    0x8B, 0xF9, 0xC5, 0xF8, 0x29, 0x70, 0xC8, 0xC5, 0xF8, 0x29, 0x78, 0xB8, 0x49, 0x8B, 0xCE, 0x8B,
    0xDA, 0xC5, 0x78, 0x29, 0x40, 0xA8, 0xFF, 0x15, -1,   -1,   -1,   -1,   0x33, 0xD2, 0x48, 0x8D,
    0x8C, 0x24, 0x40, 0x01, 0x00, 0x00, 0x41, 0xB8, 0x34, 0x01, 0x00, 0x00, 0xE8, -1,   -1,   -1,
    -1,   0x48, 0x8D, 0x43, 0x04, 0x48, 0x03, 0xC0, 0x48, 0x8B, 0x1C, 0xC7, 0x48, 0x85, 0xDB, 0x0F,
    0x84, -1,   -1,   -1,   -1,   0x48, 0x8D, 0x7B, 0x20, 0x48, 0x89, 0xAC, 0x24, 0x08, 0x04, 0x00,
    0x00, 0x48, 0x8B, 0xCF, 0x4C, 0x89, 0xBC, 0x24, 0xF0, 0x03, 0x00, 0x00, 0xFF, 0x15, -1,   -1,
    -1,   -1,   0x45, 0x33, 0xFF, 0x44, 0x38, 0xBB, 0x7D, 0x01, 0x00, 0x00, 0x75, -1,   0x44, 0x38,
    0xBB, 0x7C, 0x01, 0x00, 0x00, 0x75, -1,   0x48, 0x8D, 0x4B, 0x4C, 0x33, 0xD2, 0x41, 0xB8, 0x00,
    0x01, 0x00, 0x00, 0xE8, -1,   -1,   -1,   -1,   0xC5, 0xF9, 0xEF, 0xC0, 0xC5, 0xF8, 0x11, 0x83,
    0x4C, 0x01, 0x00, 0x00, 0xC5, 0xF8, 0x11, 0x83, 0x58, 0x01, 0x00, 0x00, 0xC7, 0x83, 0x60, 0x01,
    0x00, 0x00, 0x00, 0x00, 0xF0, 0x42,
};

typedef struct {
    const short *bytes;
    size_t len;
} ri_pattern_t;

static const ri_pattern_t RI_PATTERNS[] = {
    {RI_PATTERN_CU5, sizeof RI_PATTERN_CU5 / sizeof RI_PATTERN_CU5[0]},
    {RI_PATTERN_CU4, sizeof RI_PATTERN_CU4 / sizeof RI_PATTERN_CU4[0]},
};

#define RI_BLOCK_SIZE         0x134
#define RI_BLOCK_AFTER_DEV    4
#define RI_DEADMAN_MS         2500u

typedef char (__fastcall *ri_fn)(void *source, unsigned user, unsigned char *block);
static ri_fn g_ri_method;
static void **g_ri_slot;
static volatile ri_fn g_ri_chained;
static volatile LONG g_ri_locked;
static volatile LONG64 g_ri_heartbeat;
static int g_ri_hooked;   /* protected by g_ri_lock: our hook is installed in the ReadInput chain */
static int g_ri_method_scanned;
static uint64_t g_ri_next_try_ms;
static CRITICAL_SECTION g_ri_lock;
static CRITICAL_SECTION g_install_lock;

static char __fastcall forge_read_input_hook(void *source, unsigned user, unsigned char *block) {
    ri_fn ch = g_ri_chained;
    ri_fn next = ch ? ch : g_ri_method;
    char r = next(source, user, block);
    uint64_t hb = (uint64_t)InterlockedCompareExchange64(&g_ri_heartbeat, 0, 0);
    uint64_t now = GetTickCount64();
    if (g_ri_locked && block && (now <= hb || (now - hb) < RI_DEADMAN_MS)) {
        memset(block + RI_BLOCK_AFTER_DEV, 0, RI_BLOCK_SIZE - RI_BLOCK_AFTER_DEV);
    }
    return r;
}

static int ri_find_section(const uint8_t *base, const char *name, const uint8_t **start, size_t *size) {
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    const IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        if (strncmp((const char *)sec[i].Name, name, IMAGE_SIZEOF_SHORT_NAME) == 0) {
            *start = base + sec[i].VirtualAddress;
            *size = sec[i].Misc.VirtualSize;
            return 1;
        }
    }
    return 0;
}

static int ri_module_bounds(const char *name, uintptr_t *lo, uintptr_t *hi) {
    HMODULE mod = GetModuleHandleA(name);
    if (!mod) return 0;
    const uint8_t *base = (const uint8_t *)mod;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    *lo = (uintptr_t)base;
    *hi = (uintptr_t)base + (uintptr_t)nt->OptionalHeader.SizeOfImage;
    return 1;
}

static int ri_resolve(uint64_t now_ms) {
    if (g_ri_slot && g_ri_method) return 1;
    if (g_ri_next_try_ms && now_ms < g_ri_next_try_ms) return 0;
    g_ri_next_try_ms = now_ms + 2000u;
    const uint8_t *exe = (const uint8_t *)GetModuleHandleA(NULL);
    const uint8_t *text = NULL, *rdata = NULL;
    size_t text_sz = 0, rdata_sz = 0;
    if (!exe || !ri_find_section(exe, ".text", &text, &text_sz) || !ri_find_section(exe, ".rdata", &rdata, &rdata_sz))
        return 0;
    if (!g_ri_method_scanned) {
        g_ri_method_scanned = 1;
        const uint8_t *found = NULL;
        for (size_t p = 0; p < sizeof RI_PATTERNS / sizeof RI_PATTERNS[0]; p++) {
            const short *pat = RI_PATTERNS[p].bytes;
            size_t pat_len = RI_PATTERNS[p].len;
            if (text_sz < pat_len) continue;
            for (size_t i = 0; i + pat_len <= text_sz; i++) {
                int ok = 1;
                for (size_t j = 0; j < pat_len; j++) {
                    if (pat[j] >= 0 && text[i + j] != (uint8_t)pat[j]) { ok = 0; break; }
                }
                if (ok) {
                    if (found) return 0; /* ambiguous */
                    found = text + i;
                }
            }
        }
        if (found) g_ri_method = (ri_fn)(uintptr_t)found;
    }
    if (!g_ri_method) return 0;
    void **table = (void **)(((uintptr_t)rdata + 7u) & ~(uintptr_t)7u);
    size_t entries = (rdata_sz > 8) ? (rdata_sz - 8) / sizeof(void *) : 0;
    void **slot = NULL;
    for (size_t i = 0; i < entries; i++) {
        if (table[i] == (void *)(uintptr_t)g_ri_method || table[i] == (void *)forge_read_input_hook) {
            if (slot) return 0;
            slot = &table[i];
        }
    }
    /* If FlyCam or TestInput currently holds the slot, check pure address bounds (no loader lock). */
    if (!slot) {
        uintptr_t fly_lo = 0, fly_hi = 0, tin_lo = 0, tin_hi = 0;
        int has_fly = ri_module_bounds("mjolnir_flycam.dll", &fly_lo, &fly_hi);
        int has_tin = ri_module_bounds("mjolnir_test_input.dll", &tin_lo, &tin_hi);
        if (has_fly || has_tin) {
            for (size_t i = 0; i < entries; i++) {
                uintptr_t p = (uintptr_t)table[i];
                int hit = (has_fly && p >= fly_lo && p < fly_hi) || (has_tin && p >= tin_lo && p < tin_hi);
                if (hit) {
                    if (slot) { slot = NULL; break; }
                    slot = &table[i];
                }
            }
        }
    }
    if (!slot) return 0;
    g_ri_slot = slot;
    return 1;
}

static void ri_set_lock(int want, uint64_t now_ms) {
    EnterCriticalSection(&g_ri_lock);
    if (want) {
        InterlockedExchange64(&g_ri_heartbeat, (LONG64)now_ms);
        if (!g_ri_hooked) {
            if (!ri_resolve(now_ms)) { LeaveCriticalSection(&g_ri_lock); return; }
            DWORD old = 0;
            if (!VirtualProtect(g_ri_slot, sizeof(void *), PAGE_READWRITE, &old)) {
                LeaveCriticalSection(&g_ri_lock);
                return;
            }
            void *cur = *g_ri_slot;
            if (cur != (void *)forge_read_input_hook) {
                g_ri_chained = (ri_fn)(uintptr_t)cur;
                if (InterlockedCompareExchangePointer(g_ri_slot, (void *)forge_read_input_hook, cur) == cur) {
                    g_ri_hooked = 1;
                }
            } else {
                g_ri_hooked = 1;
            }
            VirtualProtect(g_ri_slot, sizeof(void *), old, &old);
        }
        if (g_ri_hooked) InterlockedExchange(&g_ri_locked, 1);
    } else {
        InterlockedExchange(&g_ri_locked, 0);
        if (g_ri_hooked && g_ri_slot && g_ri_chained) {
            DWORD old = 0;
            if (VirtualProtect(g_ri_slot, sizeof(void *), PAGE_READWRITE, &old)) {
                /* Atomic CAS: only unhook if we are still top of the chain. If FlyCam
                   stacked on top of us, keep g_ri_hooked=1 & g_ri_chained intact so
                   re-locking never forms a cycle (forge -> flycam -> forge). */
                if (InterlockedCompareExchangePointer(g_ri_slot, (void *)(uintptr_t)g_ri_chained,
                                                      (void *)forge_read_input_hook) == (void *)forge_read_input_hook) {
                    g_ri_hooked = 0;
                }
                VirtualProtect(g_ri_slot, sizeof(void *), old, &old);
            }
        }
    }
    LeaveCriticalSection(&g_ri_lock);
}

#define PROPS_SIZE_SNAP 0x1c      // PROPS_SIZE, defined with the properties below

// What the simulation thread last saw, for pump to publish.
typedef struct {
    unsigned tick;
    int player;      // -1: no local player with a unit
    int editing;
    int is_client;
    uint32_t held, cursor;
    float distance;
    char held_tag[160], cursor_tag[160];
    char held_path[224], cursor_path[224];
    char held_group[5], cursor_group[5];
    unsigned last_id; // counts commands acted on, so the same result twice still shows
    char last[160];  // what the last command did
    int selected;    // the palette row selected, -1 none
    unsigned rows_version;
    // The target's Forge properties (the held object, else the one under the
    // cursor), when it belongs to the map variant.
    int budget, spent; // the map variant's budget (0: none) and what is spent
    int axes_mode;     // 0: global, 1: local
    int megalo_triggers;
    int settling_count;
    int props;       // 0: no target, or not a map-variant object
    int team, order, respawn, mp_type, label, channel, physics;
    int symmetry, place_at_start, game_specific, unique_spawn, shortcut, color;
    int spare_clips, tp_pass, location_name;
    int shape_type;
    float shape_w, shape_l, shape_top, shape_bot;
    int has_pose;
    float target_pos[3];    // Blam world units
    float target_euler[3];  // yaw, pitch, roll in degrees
    int target_flat, target_variant;
    int target_quota_min, target_quota_max, target_quota_placed, target_quota_limit, target_price;
    int label_count;
    unsigned labels_version;
    int var_valid;
    int var_edit_mode, var_respawn, var_open_voice, var_requires_all;
    int var_editor_invuln, var_editor_speed, var_editor_radar;
    float grid_m;
    int rotation_snap;
    int lifted, phased;
    int input_mode, pad_preset, pad_connected, rotating;
    char aim[160];
    char label_name[64];
    uint8_t raw[PROPS_SIZE_SNAP];
} snapshot_t;

static char g_labels[256][64];
static int g_label_count;
static unsigned g_labels_version;
static unsigned g_labels_published = ~0u;
static char g_labels_path[MAX_PATH];

static CRITICAL_SECTION g_lock;
static snapshot_t g_snap;
static forge_liveness_t g_liveness;
static char g_last[160];
static unsigned g_last_id;

static char g_dir[MAX_PATH];
static char g_state_path[MAX_PATH];
static char g_palette_path[MAX_PATH];
static char g_slots_path[MAX_PATH];   // slots.txt: palette entries pointed at other tags
static char g_status_path[MAX_PATH];
static char g_layouts_dir[MAX_PATH];  // the mod's layouts folder, beside native
static char g_pack_inventory[MAX_PATH];
static char g_running_path[MAX_PATH]; // MJOLNIRLevelLoader's running.txt
static char g_vehicles_path[MAX_PATH]; // and its forge_vehicles.txt
static volatile LONG g_vehicles_shown; // the map's vehicles the last build showed, for pump
static char g_layout[160];            // what the layout code last did, for pump (any engine)
static unsigned g_layout_id;          // changes even when a new map repeats the same refusal

// ---- Small helpers --------------------------------------------------------------
static void write_file(const char *path, const char *text) {
    FILE *f = NULL;
    if (fopen_s(&f, path, "wb") == 0 && f) {
        fputs(text, f);
        fclose(f);
    }
}

static void set_status(const char *fmt, ...) {
    char line[512];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);
    write_file(g_status_path, line);
}

static void derive_paths(HMODULE self) {
    GetModuleFileNameA(self, g_dir, MAX_PATH);
    char *slash = strrchr(g_dir, '\\');
    if (slash) slash[1] = '\0';
    snprintf(g_state_path, MAX_PATH, "%sforge_state.txt", g_dir);
    snprintf(g_status_path, MAX_PATH, "%sstatus.txt", g_dir);
    snprintf(g_palette_path, MAX_PATH, "%sforge_palette.txt", g_dir);
    snprintf(g_labels_path, MAX_PATH, "%sforge_labels.txt", g_dir);
    snprintf(g_slots_path, MAX_PATH, "%s..\\slots.txt", g_dir);
    snprintf(g_layouts_dir, MAX_PATH, "%s..\\layouts\\", g_dir);
    snprintf(g_pack_inventory, MAX_PATH, "%s..\\..\\..\\MJOLNIRForgePacks\\installed.txt", g_dir);
    snprintf(g_running_path, MAX_PATH, "%s..\\..\\MJOLNIRLevelLoader\\running.txt", g_dir);
    snprintf(g_vehicles_path, MAX_PATH, "%s..\\..\\MJOLNIRLevelLoader\\forge_vehicles.txt", g_dir);
}

// The simulation thread's thread-local block. Only meaningful on that thread.
static uint8_t *tls_block(void) {
    void **tls_array = (void **)__readgsqword(0x58);
    return tls_array ? (uint8_t *)tls_array[g_tls_index] : NULL;
}

// A fireteam client's simulation (game options +0x11 == 4) sends its edits
// to the host as the engine's requests, and the host applies them. What the
// DLL does by hand (layouts, properties, markers, turning) is the host's.
#define TLS_GAME_OPTIONS     0x60
#define OPTIONS_ROLE         0x11       // 4: a client of someone else's game
static int is_client(uint8_t *tls) {
    uint8_t *options = tls ? *(uint8_t **)(tls + TLS_GAME_OPTIONS) : NULL;
    return options && options[OPTIONS_ROLE] == 4;
}

static void note(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(g_last, sizeof g_last, fmt, ap);
    g_last_id++;
    va_end(ap);
}

// The last component of a tag's path ("shotgun"), or "", and its group as
// four characters ("weap"), or "".
static void tag_name(uint32_t tag, char *out, size_t size, char group[5]) {
    out[0] = '\0';
    group[0] = '\0';
    if (tag == 0xffffffffu) return;
    uint8_t *table = *(uint8_t **)(g_base + g_sim->rva_tag_table);
    uint8_t *entries = table ? *(uint8_t **)(table + ARRAY_DATA) : NULL;
    uint8_t *entry = entries ? entries + (size_t)(tag & 0xffff) * TAG_ENTRY_STRIDE : NULL;
    const char *path = entry ? *(const char **)(entry + 0x10) : NULL;
    if (!path) return;
    // +0x04: the group four-CC as a little-endian u32 ('weap' reads "paew").
    for (int i = 0; i < 4; i++) {
        char c = (char)entry[4 + 3 - i];
        group[i] = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '!' ? c : '?';
    }
    group[4] = '\0';
    const char *leaf = strrchr(path, '\\');
    strncpy_s(out, size, leaf ? leaf + 1 : path, _TRUNCATE);
}

// The same for an object: its tag's name and group.
static uint8_t *object_data(uint8_t *tls, uint32_t handle) {
    if (handle == 0xffffffffu || !tls) return NULL;
    uint8_t *objects = *(uint8_t **)(tls + TLS_OBJECTS);
    uint8_t *data = objects ? *(uint8_t **)(objects + ARRAY_DATA) : NULL;
    unsigned index = handle & 0xffffu;
    if (!data || index >= *(uint32_t *)(objects + ARRAY_COUNT)) return NULL;
    uint8_t *slot = data + (size_t)index * OBJECT_ENTRY;
    if (*(uint16_t *)slot != (uint16_t)(handle >> 16)) return NULL;
    return *(uint8_t **)(slot + 0x10);
}

static void object_tag_name(uint8_t *tls, uint32_t handle, char *out, size_t size, char group[5]) {
    out[0] = '\0';
    group[0] = '\0';
    uint8_t *object = object_data(tls, handle);
    if (!object) return;
    tag_name(*(uint32_t *)object, out, size, group);
}

// ---- The palettes -----------------------------------------------------------------
static void pack_tag_path(uint32_t tag, char *out, size_t size);

// Element `index` of a tag block whose handle is `handle`, `dwords` wide.
static uint8_t *block_element(uint32_t handle, int index, int dwords) {
    uint8_t **bases = (uint8_t **)(g_base + g_sim->rva_block_bases);
    uint8_t *base = bases[handle >> 28];
    if (!base) return NULL;
    return base + ((uint64_t)handle + (uint64_t)index * (uint64_t)dwords) * 4;
}

static uint8_t *palette_entry(uint8_t *scenario, int palette, int entry) {
    uint8_t *p = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), palette, PALETTE_DWORDS);
    return p ? block_element(*(uint32_t *)(p + PALETTE_ENTRIES + 4), entry, ENTRY_DWORDS) : NULL;
}

// A variant's object of a palette entry: a tag index, -1 none.
static uint32_t entry_variant_tag(uint8_t *entry, int variant_index) {
    if (!entry) return 0xffffffffu;
    int count = *(int32_t *)(entry + ENTRY_VARIANTS);
    if (variant_index < 0 || variant_index >= count || variant_index >= 32) return 0xffffffffu;
    uint8_t *variant = block_element(*(uint32_t *)(entry + ENTRY_VARIANTS + 4), variant_index, VARIANT_DWORDS);
    return variant ? *(uint32_t *)(variant + VARIANT_TAG) : 0xffffffffu;
}

static uint32_t entry_tag(uint8_t *entry) {
    return entry_variant_tag(entry, 0);
}

// The palette MJOLNIR's level bake wrote before Forge could place: one
// palette whose every entry's quota is what the map places, so nothing could
// ever be duplicated. Lift those quotas (0 is none), in memory, for this load
// of the scenario. A palette made any other way keeps its quotas.
static void lift_bake_quotas(uint8_t *scenario) {
    if (*(int32_t *)(scenario + g_sim->scenario_palettes) != 1) return;
    uint8_t *p = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), 0, PALETTE_DWORDS);
    int entries = p ? *(int32_t *)(p + PALETTE_ENTRIES) : 0;
    if (entries <= 0 || entries > MAX_ENTRIES) return;
    for (int e = 0; e < entries; e++) {
        uint8_t *entry = palette_entry(scenario, 0, e);
        if (!entry || *(int32_t *)(entry + ENTRY_MAX_ALLOWED) <= 0) return;
    }
    for (int e = 0; e < entries; e++) *(int32_t *)(palette_entry(scenario, 0, e) + ENTRY_MAX_ALLOWED) = 0;
    g_lifted++;
}

// Scenery from the palette was refused at the cursor: placing asks the
// engine for room there (0x3049e0 -> 0x2cf130, a search sized by the tag's
// bounding radius), and scenery resting on the ground never has it. Reach
// marks its Forge scenery "phased physics in forge" (multiplayer object
// flags, bit 1), which skips that search; CE's tags lack it. Set it, in
// memory, on every palette object that is not a weapon, vehicle or
// equipment, the first time it is seen. 1 when it was set now.
#define TAG_ROOT             0x1c       // tag table entry: the root's block handle
#define MP_FLAGS             0x1a       // its flags word
#define MP_PHASED_IN_FORGE   0x2
static int g_phased;                 // objects given the flag

static int phase_in_forge(uint32_t tag, const char group[5]) {
    if (!strcmp(group, "weap") || !strcmp(group, "vehi") || !strcmp(group, "eqip")) return 0;
    uint8_t *table = *(uint8_t **)(g_base + g_sim->rva_tag_table);
    uint8_t *entries = table ? *(uint8_t **)(table + ARRAY_DATA) : NULL;
    if (!entries) return 0;
    uint8_t *root = block_element(*(uint32_t *)(entries + (size_t)(tag & 0xffff) * TAG_ENTRY_STRIDE + TAG_ROOT), 0, 0);
    if (!root || *(int32_t *)(root + g_sim->object_mp_block) < 1) return 0;
    uint8_t *mp = block_element(*(uint32_t *)(root + g_sim->object_mp_block + 4), 0, 0);
    if (!mp || (*(uint16_t *)(mp + MP_FLAGS) & MP_PHASED_IN_FORGE)) return 0;
    *(uint16_t *)(mp + MP_FLAGS) |= MP_PHASED_IN_FORGE;
    return 1;
}

// ---- Palette slots ----------------------------------------------------------
//
// A palette entry's object is the tag index in its first variant (+0x10),
// read every time the engine places from it (0x32f450 -> 0x5ee570). So an
// entry can be pointed at another loaded object tag at run time, and then
// places that instead. slots.txt beside native lists `palette:entry = tag
// path` lines, applied when the palettes are read; this is the hook Forge
// block packs use to reach maps baked before them (docs/forge_blocks.md).
// The tag must be loaded (the map references it) and be an object.
#define TAG_TABLE_COUNT      0x44

static int g_slots;                  // entries pointed elsewhere

// A loaded object tag by its full path, -1 if none.
static uint32_t object_tag_by_path(const char *path) {
    uint8_t *table = *(uint8_t **)(g_base + g_sim->rva_tag_table);
    uint8_t *entries = table ? *(uint8_t **)(table + ARRAY_DATA) : NULL;
    int count = table ? *(int32_t *)(table + TAG_TABLE_COUNT) : 0;
    for (int i = 0; entries && i < count; i++) {
        uint8_t *entry = entries + (size_t)i * TAG_ENTRY_STRIDE;
        const char *name = *(const char **)(entry + 0x10);
        uint16_t salt = *(uint16_t *)entry;
        if (!salt || !name || _stricmp(name, path)) continue;
        char group[5], leaf[8];
        tag_name((uint32_t)salt << 16 | (uint32_t)i, leaf, sizeof leaf, group);
        static const char *objects[] = {"scen", "bloc", "mach", "ctrl", "weap", "vehi", "eqip"};
        for (int k = 0; k < 7; k++)
            if (!strcmp(group, objects[k])) return (uint32_t)salt << 16 | (uint32_t)i;
    }
    return 0xffffffffu;
}

static void apply_slots(uint8_t *scenario) {
    FILE *f = NULL;
    if (fopen_s(&f, g_slots_path, "rb") != 0 || !f) return;
    char line[512];
    int applied = 0;
    while (fgets(line, sizeof line, f)) {
        int p, e;
        char path[400];
        if (line[0] == '#' || sscanf_s(line, " %d : %d = %399[^\r\n]", &p, &e, path, (unsigned)sizeof path) != 3)
            continue;
        char *end = path + strlen(path);
        while (end > path && (end[-1] == ' ' || end[-1] == '\t')) *--end = '\0';
        int palettes = *(int32_t *)(scenario + g_sim->scenario_palettes);
        if (p < 0 || p >= palettes || p >= MAX_PALETTES) continue;
        uint8_t *pal = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), p, PALETTE_DWORDS);
        if (!pal || e < 0 || e >= *(int32_t *)(pal + PALETTE_ENTRIES)) continue;
        uint8_t *entry = palette_entry(scenario, p, e);
        if (!entry || *(int32_t *)(entry + ENTRY_VARIANTS) < 1) continue;
        uint8_t *variant = block_element(*(uint32_t *)(entry + ENTRY_VARIANTS + 4), 0, VARIANT_DWORDS);
        uint32_t tag = object_tag_by_path(path);
        if (!variant || tag == 0xffffffffu) continue;
        *(uint32_t *)(variant + VARIANT_TAG) = tag;
        applied++;
    }
    fclose(f);
    g_slots = applied;
}

// Re-read the palettes; bump the version when the list differs. Simulation
// thread only.
static void read_palettes(void) {
    static palette_row_t rows[MAX_ROWS];
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    int count = 0;
    if (scenario) {
        lift_bake_quotas(scenario);
        apply_slots(scenario);
        int palettes = *(int32_t *)(scenario + g_sim->scenario_palettes);
        if (palettes > MAX_PALETTES) palettes = MAX_PALETTES;
        for (int p = 0; p < palettes; p++) {
            uint8_t *palette = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), p, PALETTE_DWORDS);
            if (!palette || (*(uint16_t *)(palette + PALETTE_FLAGS) & 1u)) continue; // hidden palette
            uint32_t pal_sid = *(uint32_t *)(palette + PALETTE_NAME_SID);
            int entries = *(int32_t *)(palette + PALETTE_ENTRIES);
            if (entries > MAX_ENTRIES) entries = MAX_ENTRIES;
            for (int e = 0; e < entries && count < MAX_ROWS; e++) {
                uint8_t *pe = palette_entry(scenario, p, e);
                if (!pe) continue;
                int vcount = *(int32_t *)(pe + ENTRY_VARIANTS);
                if (vcount < 1) continue;
                if (vcount > 32) vcount = 32;
                uint8_t *mv = (uint8_t *)g_mv_live();
                int flat = g_mv_flat(NULL, (uint32_t)p, (uint32_t)e);
                int32_t qmin = mv && flat >= 0 && flat < 256 ? mv[g_sim->mv_quotas + flat * 3 + 0] : 0;
                int32_t qmax = mv && flat >= 0 && flat < 256 ? mv[g_sim->mv_quotas + flat * 3 + 1] : 0;
                int32_t placed = mv && flat >= 0 && flat < 256 ? mv[g_sim->mv_quotas + flat * 3 + 2] : 0;
                for (int v = 0; v < vcount && count < MAX_ROWS; v++) {
                    uint32_t tag = entry_variant_tag(pe, v);
                    if (tag == 0xffffffffu) continue;
                    palette_row_t *row = &rows[count++];
                    memset(row, 0, sizeof *row);
                    row->palette = (uint8_t)p;
                    row->entry = (uint8_t)e;
                    row->variant = (uint8_t)v;
                    row->palette_sid = pal_sid;
                    tag_name(tag, row->tag, sizeof row->tag, row->group);
                    pack_tag_path(tag, row->path, sizeof row->path);
                    g_phased += phase_in_forge(tag, row->group);
                    row->placeable = g_can_create(tag, NULL) != 0;
                    row->maximum = *(int32_t *)(pe + ENTRY_MAX_ALLOWED);
                    row->price = *(int32_t *)(pe + ENTRY_PRICE);
                    row->placed = placed;
                    row->quota_min = qmin;
                    row->quota_max = qmax;
                }
            }
        }
    }
    if (count != g_row_count || memcmp(rows, g_rows, sizeof(palette_row_t) * (size_t)count) != 0) {
        EnterCriticalSection(&g_lock);
        memcpy(g_rows, rows, sizeof(palette_row_t) * (size_t)count);
        g_row_count = count;
        g_rows_version++;
        LeaveCriticalSection(&g_lock);
    }
    if (g_selected >= g_row_count) g_selected = g_row_count - 1;
    if (g_selected < 0 && g_row_count > 0) g_selected = 0;
}

// A category is the rows of one palette with one tag group, as the HUD shows
// them: the level bake writes a palette per group, its older single palette
// still browses as weapons, vehicles and so on, and an entry slots.txt points
// at a crate joins the crates even with scenery around it.
static int same_category(int a, int b) {
    return g_rows[a].palette == g_rows[b].palette && strcmp(g_rows[a].group, g_rows[b].group) == 0;
}

// The first row of `at`'s category.
static int category_first(int at) {
    for (int i = 0; i < at; i++)
        if (same_category(i, at)) return i;
    return at;
}

// Move the selection: `item_step` entries within its category, or
// `category_step` categories (in the order they first appear), to that
// category's first entry. Both wrap.
static void select_move(int item_step, int category_step) {
    if (g_row_count <= 0) return;
    int at = g_selected < 0 ? 0 : g_selected;
    if (item_step) {
        int members[MAX_ROWS], n = 0, here = 0;
        for (int i = 0; i < g_row_count; i++) {
            if (!same_category(i, at)) continue;
            if (i == at) here = n;
            members[n++] = i;
        }
        at = members[((here + item_step) % n + n) % n];
    } else if (category_step) {
        int firsts[MAX_ROWS], n = 0, here = 0;
        for (int i = 0; i < g_row_count; i++) {
            if (category_first(i) != i) continue;
            if (i == category_first(at)) here = n;
            firsts[n++] = i;
        }
        at = firsts[((here + category_step) % n + n) % n];
    }
    g_selected = at;
}

// The player local user 0 controls, with a unit; -1 if none.
static int local_player(uint8_t *tls) {
    uint8_t *players = *(uint8_t **)(tls + TLS_PLAYERS);
    uint8_t *data = players ? *(uint8_t **)(players + ARRAY_DATA) : NULL;
    uint8_t *users = *(uint8_t **)(tls + TLS_PLAYER_USERS);
    if (!data || !users) return -1;
    for (int p = 0; p < MAX_PLAYERS; p++) {
        uint8_t *entry = data + (size_t)p * g_sim->player_stride;
        if (*(int16_t *)entry == 0) continue;                       // free slot
        if (*(int32_t *)(users + PLAYER_USER + p * 4) != 0) continue; // not local user 0
        if (*(int32_t *)(entry + PLAYER_UNIT) == -1) continue;
        return p;
    }
    return -1;
}

static void send(int player, uint16_t type, const void *payload, size_t size) {
    __declspec(align(16)) uint8_t request[0x40]; // the encoder finds request 5's block at (+9) & ~1 == +0x08
    memset(request, 0, sizeof request);
    if (size > 0x38) size = 0x38;
    if (payload && size) memcpy(request, payload, size);
    *(uint32_t *)(request + 0x38) = (uint32_t)player;
    *(uint16_t *)(request + 0x3c) = type;
    g_send(request);
}

// Send Request 5 (Set Object Properties) natively over 0x4074c0 -> local queue
// kind 0xb / net event 0x3e with ForgeObjectProperties at req + 0x08.
static void send_properties(int player, uint32_t target, const uint8_t block[FORGE_PROPS_SIZE]) {
    uint8_t payload[FORGE_REQ5_PAYLOAD_SIZE];
    forge_pack_req5_properties(payload, target, block);
    send(player, REQ_SET_PROPERTIES, payload, sizeof payload);
}

// Active sandbox game-variant payload pointer (`c_game_engine_sandbox_variant`,
// 0xf890 bytes, vtable RVA_SANDBOX_VAR_VTBL at +0), or NULL if not in sandbox.
static uint8_t *active_sandbox_variant(void) {
    if (!g_base || !g_sim) return NULL;
    uint8_t *sv = *(uint8_t **)(g_base + g_sim->rva_active_sandbox);
    if (!sv || *(void **)sv != (void *)(g_base + g_sim->rva_sandbox_var_vtbl)) return NULL;
    return sv;
}

static uint8_t *options_sandbox_variant(uint8_t *tls) {
    if (!tls || !g_base || !g_sim) return NULL;
    uint8_t *options = *(uint8_t **)(tls + TLS_GAME_OPTIONS);
    if (!options) return NULL;
    uint8_t *gv = options + g_sim->options_game_variant;
    if (*(uint32_t *)gv != 1u) return NULL;
    uint8_t *payload = gv + 4;
    if (*(void **)payload != (void *)(g_base + g_sim->rva_sandbox_var_vtbl)) return NULL;
    return payload;
}

// ---- Layouts ------------------------------------------------------------------------
//
// The engine's bitstream, as its own normaliser (0x5323a0) lays one out on its
// stack: the buffer's bounds and size, the mode (1 write, 3 read), and a
// 64-bit accumulator filled from the high bit.
#define BITS_BEGIN     0x00
#define BITS_END       0x08
#define BITS_SIZE      0x10
#define BITS_ALIGN     0x14
#define BITS_MODE      0x18
#define BITS_COUNT     0x20  // write: bits already in the buffer; read: bits in the accumulator
#define BITS_ACC       0x28
#define BITS_ACC_BITS  0x30  // write: bits in the accumulator
#define BITS_CURSOR    0x38
#define BITS_STRUCT    0x80  // the engine's is 0x48; zeroed spare room
#define BITS_WRITE     1
#define BITS_READ      3

static __declspec(align(16)) uint8_t g_mv_scratch[MV_SIZE_MAX];
static uint8_t g_bits[MV_BITS_BYTES];
static uint8_t g_file[MV_BITS_BYTES + 0x100];
static int g_layout_pack_marker;
static LONG g_deferred;              // commands to run again next tick (a load waits for a drop)
static forge_confirm g_revert_confirm; // simulation thread only

static void layout_note(const char *fmt, ...) {
    char text[sizeof g_layout];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(text, sizeof text, fmt, ap);
    va_end(ap);
    EnterCriticalSection(&g_lock);
    memcpy(g_layout, text, sizeof g_layout);
    g_layout_id++;
    LeaveCriticalSection(&g_lock);
}

// The running map's code, from running.txt ("CODE<TAB>game type<TAB>title");
// 0 when no multiplayer map runs or the code is not a plain name.
static int running_code(char *out, size_t size) {
    FILE *f = NULL;
    char line[256];
    if (fopen_s(&f, g_running_path, "rb") != 0 || !f) return 0;
    size_t n = fread(line, 1, sizeof line - 1, f);
    fclose(f);
    line[n] = '\0';
    size_t i = 0;
    for (; i < n && line[i] != '\t' && line[i] != '\r' && line[i] != '\n'; i++) {
        char c = line[i];
        int plain = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
        if (!plain || i + 1 >= size) return 0;
        out[i] = c;
    }
    out[i] = '\0';
    return i > 0;
}

static void layout_path(char *out, const char *code) {
    snprintf(out, MAX_PATH, "%s%s.mvar", g_layouts_dir, code);
}

static int layout_file_exists(void *context, const char *path) {
    (void)context;
    DWORD attrs = GetFileAttributesA(path);
    if (attrs != INVALID_FILE_ATTRIBUTES) return (attrs & FILE_ATTRIBUTE_DIRECTORY) ? -1 : 1;
    DWORD error = GetLastError();
    return error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND ? 0 : -1;
}

static int layout_file_move(void *context, const char *from, const char *to) {
    (void)context;
    return MoveFileExA(from, to, 0) != 0;
}

static int layout_file_remove(void *context, const char *path) {
    (void)context;
    return DeleteFileA(path) != 0;
}

static const forge_file_ops g_layout_files = {NULL, layout_file_exists, layout_file_move, layout_file_remove};

static int layout_suffix(char *out, const char *path, const char *suffix) {
    int n = snprintf(out, MAX_PATH, "%s%s", path, suffix);
    return n >= 0 && n < MAX_PATH;
}

// Neither a rapid second F5 nor a pre-existing history file may overwrite
// an earlier save. The commit's moves also refuse existing destinations.
static int layout_history_paths(const char *code, char *map, char *side) {
    char dir[MAX_PATH];
    snprintf(dir, MAX_PATH, "%shistory", g_layouts_dir);
    if (!CreateDirectoryA(dir, NULL) && GetLastError() != ERROR_ALREADY_EXISTS) return 0;
    DWORD attrs = GetFileAttributesA(dir);
    if (attrs == INVALID_FILE_ATTRIBUTES || !(attrs & FILE_ATTRIBUTE_DIRECTORY)) return 0;
    SYSTEMTIME t;
    GetLocalTime(&t);
    for (unsigned serial = 0; serial < 1024; serial++) {
        int n = snprintf(map, MAX_PATH, "%s\\%s-%04u%02u%02u-%02u%02u%02u-%03u-%u.mvar", dir, code,
                         t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, serial);
        if (n < 0 || n >= MAX_PATH || !layout_suffix(side, map, ".packs")) return 0;
        if (layout_file_exists(NULL, map) == 0 && layout_file_exists(NULL, side) == 0) return 1;
    }
    return 0;
}

// Return failure if either member could not retire; ordinary move failures
// put the original pair back. Recovery failures preserve its bytes in history.
static int layout_retire(const char *code) {
    char from[MAX_PATH], side[MAX_PATH], to[MAX_PATH], side_to[MAX_PATH];
    layout_path(from, code);
    if (!layout_suffix(side, from, ".packs")) return FORGE_FILES_FAILED;
    if (layout_file_exists(NULL, from) == 0 && layout_file_exists(NULL, side) == 0) return FORGE_FILES_OK;
    if (!layout_history_paths(code, to, side_to)) return FORGE_FILES_FAILED;
    unsigned old;
    return forge_retire_pair(&g_layout_files, from, side, to, side_to, &old);
}

// The newest save of `code` in history, as a path and its sidecar's path.
static int layout_history_newest(const char *code, char *map, char *side) {
    char pattern[MAX_PATH], name[MAX_PATH] = "";
    int n = snprintf(pattern, MAX_PATH, "%shistory\\%s-*.mvar", g_layouts_dir, code);
    if (n < 0 || n >= MAX_PATH) return 0;
    WIN32_FIND_DATAA found;
    HANDLE find = FindFirstFileA(pattern, &found);
    if (find == INVALID_HANDLE_VALUE) return 0;
    forge_history_stamp best = {0, 0}, stamp;
    do {
        if (found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
        if (forge_history_parse(found.cFileName, code, &stamp) && forge_history_newer(&stamp, &best)) {
            best = stamp;
            strncpy_s(name, sizeof name, found.cFileName, _TRUNCATE);
        }
    } while (FindNextFileA(find, &found));
    FindClose(find);
    if (!name[0]) return 0;
    n = snprintf(map, MAX_PATH, "%shistory\\%s", g_layouts_dir, name);
    return n >= 0 && n < MAX_PATH && layout_suffix(side, map, ".packs");
}

static int pack_for_tag(const char *tag, forge_pack_binding *out) {
    FILE *f = NULL;
    if (fopen_s(&f, g_pack_inventory, "rb") != 0 || !f) return 0;
    char line[512];
    int found = 0, rows = 0;
    forge_pack_binding b;
    while (fgets(line, sizeof line, f)) {
        if (++rows > 4096 || (!strchr(line, '\n') && !feof(f)) || !forge_binding_parse(line, 0, &b)) {
            found = 0;
            break;
        }
        if (!strcmp(tag, b.tag)) {
            if (found) { found = 0; break; }
            *out = b;
            found = 1;
        }
    }
    if (ferror(f)) found = 0;
    fclose(f);
    return found;
}

static uint32_t tag_for_flat(int flat) {
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    int n = scenario ? *(int32_t *)(scenario + g_sim->scenario_palettes) : 0;
    for (int p = 0; p < n && p < MAX_PALETTES && flat >= 0; p++) {
        uint8_t *pal = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), p, PALETTE_DWORDS);
        int entries = pal ? *(int32_t *)(pal + PALETTE_ENTRIES) : 0;
        if (entries < 0 || entries > MAX_ENTRIES) break;
        if (flat < entries) return entry_tag(palette_entry(scenario, p, flat));
        flat -= entries;
    }
    return 0xffffffffu;
}

static void pack_tag_path(uint32_t tag, char *out, size_t size) {
    out[0] = '\0';
    if (tag == 0xffffffffu) return;
    uint8_t *table = *(uint8_t **)(g_base + g_sim->rva_tag_table);
    uint8_t *entries = table ? *(uint8_t **)(table + ARRAY_DATA) : NULL;
    int count = table ? *(int32_t *)(table + TAG_TABLE_COUNT) : 0;
    if (!entries || (int)(tag & 0xffff) >= count) return;
    const char *path = *(const char **)(entries + (size_t)(tag & 0xffff) * TAG_ENTRY_STRIDE + 0x10);
    if (path) strncpy_s(out, size, path, _TRUNCATE);
}

// Refuse missing identities and changed palette bindings before the engine
// gets to create anything from a saved flat index. Old non-pack layouts work.
static int layout_packs(const char *path, const uint8_t *mv, int saving, char *why, size_t size) {
    uint8_t used[255] = {0}, covered[255] = {0};
    for (int i = 0; i < MV_ENTRIES; i++) {
        const uint8_t *e = mv + g_sim->mv_entry_table + i * MV_ENTRY_STRIDE;
        if (!(e[0] & 1)) continue;
        int flat = *(const int16_t *)(e + 2);
        if (flat >= 0 && flat < 255) used[flat] = 1;
    }
    char side[MAX_PATH], tag[224];
    if (!layout_suffix(side, path, saving ? ".packs.tmp" : ".packs")) {
        snprintf(why, size, "Forge layout path is too long");
        return 0;
    }
    FILE *f = NULL;
    if (saving) {
        if (fopen_s(&f, side, "wb") != 0 || !f) goto invalid;
        if (fputs("forge-packs 1\n", f) < 0) goto invalid;
        for (int flat = 0; flat < 255; flat++) {
            if (!used[flat]) continue;
            pack_tag_path(tag_for_flat(flat), tag, sizeof tag);
            if (strncmp(tag, FORGE_PACK_PREFIX, strlen(FORGE_PACK_PREFIX))) continue;
            forge_pack_binding b;
            if (!pack_for_tag(tag, &b)) {
                snprintf(why, size, "pack identity missing; install this pack through the launcher");
                fclose(f);
                DeleteFileA(side);
                return 0;
            }
            if (fprintf(f, "%d\t%s\t%s\t%s\t%s\n", flat, tag, b.slug, b.version, b.sha256) < 0) goto invalid;
        }
        if (fclose(f) != 0) { f = NULL; goto invalid; }
        return 1;
    }
    if (fopen_s(&f, side, "rb") == 0 && f) {
        char line[512];
        if (!fgets(line, sizeof line, f) || (strcmp(line, "forge-packs 1\n") && strcmp(line, "forge-packs 1\r\n"))) goto invalid;
        int rows = 0;
        while (fgets(line, sizeof line, f)) {
            forge_pack_binding b, installed;
            if (++rows > 255 || (!strchr(line, '\n') && !feof(f)) || !forge_binding_parse(line, 1, &b)) goto invalid;
            if (covered[b.flat] || !used[b.flat]) goto invalid;
            pack_tag_path(tag_for_flat(b.flat), tag, sizeof tag);
            if (strcmp(tag, b.tag)) {
                snprintf(why, size, "pack palette changed; use the map version this layout was saved on");
                fclose(f);
                return 0;
            }
            if (!pack_for_tag(tag, &installed) || !forge_binding_matches(&b, &installed, tag)) {
                snprintf(why, size, "needs %s %s; restart through the launcher", b.slug, b.version);
                fclose(f);
                return 0;
            }
            covered[b.flat] = 1;
        }
        if (ferror(f)) goto invalid;
        fclose(f); f = NULL;
    } else if (g_layout_pack_marker || GetFileAttributesA(side) != INVALID_FILE_ATTRIBUTES) {
        goto invalid;
    }
    for (int flat = 0; flat < 255; flat++) {
        if (!used[flat]) continue;
        pack_tag_path(tag_for_flat(flat), tag, sizeof tag);
        if (!strncmp(tag, FORGE_PACK_PREFIX, strlen(FORGE_PACK_PREFIX)) && !covered[flat]) goto invalid;
    }
    return 1;
invalid:
    if (f) fclose(f);
    if (saving) DeleteFileA(side);
    snprintf(why, size, "missing or invalid Forge pack bindings (.mvar.packs)");
    return 0;
}

// Encode a map variant with the engine's encoder; the payload's size in
// bytes, 0 when it does not fit.
static int mv_encode(void *mv, uint8_t *out, int cap) {
    uint8_t w[BITS_STRUCT];
    memset(w, 0, sizeof w);
    *(uint8_t **)(w + BITS_BEGIN) = out;
    *(uint8_t **)(w + BITS_END) = out + cap;
    *(int32_t *)(w + BITS_SIZE) = cap;
    *(int32_t *)(w + BITS_ALIGN) = 1;
    *(int32_t *)(w + BITS_MODE) = BITS_WRITE;
    *(uint8_t **)(w + BITS_CURSOR) = out;
    g_mv_encode(mv, w);
    // The bits still in the accumulator, high first (0x532434 onwards).
    int held = *(int32_t *)(w + BITS_ACC_BITS);
    uint64_t acc = *(uint64_t *)(w + BITS_ACC);
    if (held <= 0) acc = 0;
    else if (held < 64) acc <<= 64 - held;
    uint8_t *cursor = *(uint8_t **)(w + BITS_CURSOR);
    for (int k = 0; k < 8 && cursor >= out && cursor < out + cap; k++, cursor++) {
        *cursor = (uint8_t)(acc >> 56);
        acc <<= 8;
    }
    int64_t bits = (int64_t) * (int32_t *)(w + BITS_COUNT) + held;
    int64_t bytes = (bits + 7) / 8;
    return bytes > 0 && bytes <= cap ? (int)bytes : 0;
}

// Why the last mv_decode refused its payload before decoding it, or NULL.
static const char *g_mv_refused;

// Decode a payload into `mv` (MV_SIZE bytes) with the engine's decoder,
// unless it is outside the limits in layout_bounds.h.
static int mv_decode(void *mv, const uint8_t *in, int len) {
    if (len <= 0 || !forge_mv_bounds(in, (size_t)len, &g_mv_refused)) {
        if (len <= 0) g_mv_refused = "it is empty";
        return 0;
    }
    uint8_t r[BITS_STRUCT];
    memset(r, 0, sizeof r);
    *(const uint8_t **)(r + BITS_BEGIN) = in;
    *(const uint8_t **)(r + BITS_END) = in + len;
    *(int32_t *)(r + BITS_SIZE) = len;
    *(int32_t *)(r + BITS_ALIGN) = 1;
    *(int32_t *)(r + BITS_MODE) = BITS_READ;
    // The accumulator starts with the first eight bytes, big-endian.
    uint64_t acc = 0;
    int k = 0;
    for (; k < 8 && k < len; k++) acc = (acc << 8) | in[k];
    if (k > 0 && k < 8) acc <<= 64 - 8 * k;
    *(int32_t *)(r + BITS_COUNT) = 8 * k;
    *(uint64_t *)(r + BITS_ACC) = acc;
    *(const uint8_t **)(r + BITS_CURSOR) = in + k;
    memset(mv, 0, g_sim->mv_size);
    return g_mv_decode(mv, r) != 0;
}

static int mv_objects(const uint8_t *mv) {
    int n = 0;
    for (int i = 0; i < MV_ENTRIES; i++) n += mv[g_sim->mv_entry_table + i * MV_ENTRY_STRIDE] & 1;
    return n;
}

static void put_be32(uint8_t *at, uint32_t v) {
    at[0] = (uint8_t)(v >> 24);
    at[1] = (uint8_t)(v >> 16);
    at[2] = (uint8_t)(v >> 8);
    at[3] = (uint8_t)v;
}

static uint8_t *blf_chunk(uint8_t *at, const char sig[4], uint32_t size, uint16_t major, uint16_t minor) {
    memcpy(at, sig, 4);
    put_be32(at + 4, size);
    at[8] = (uint8_t)(major >> 8);
    at[9] = (uint8_t)major;
    at[10] = (uint8_t)(minor >> 8);
    at[11] = (uint8_t)minor;
    return at + 12;
}

// A Reach-style .mvar, as MCC ships them minus the content-header chunk (the
// payload carries its own): `_blf` 1.2, `mvar` 31.1 (20-byte hash, here zero,
// a big-endian length, the payload), `_eof` 1.1.
static int write_mvar(const char *path, const uint8_t *payload, int len) {
    uint8_t *at = g_file;
    uint8_t *body = blf_chunk(at, "_blf", 0x30, 1, 2);
    memset(body, 0, 0x30 - 12);
    body[0] = 0xff;
    body[1] = 0xfe;
    at += 0x30;
    uint32_t mvar_size = 12 + 20 + 4 + (uint32_t)len;
    body = blf_chunk(at, "mvar", mvar_size, 31, 1);
    memset(body, 0, 20);
    put_be32(body + 20, (uint32_t)len);
    memcpy(body + 24, payload, (size_t)len);
    at += mvar_size;
    // New saves carry identities even for an empty pack set. Without this
    // marker removing a sidecar and rebinding a palette to stock objects
    // would look like a legacy layout. Unknown BLF chunks are skippable.
    blf_chunk(at, "fpk1", 12, 1, 0);
    at += 12;
    uint32_t before = (uint32_t)(at - g_file);
    body = blf_chunk(at, "_eof", 17, 1, 1);
    put_be32(body, before);
    body[4] = 0;
    at += 17;
    char tmp[MAX_PATH];
    if (!layout_suffix(tmp, path, ".tmp")) return 0;
    FILE *f = NULL;
    if (fopen_s(&f, tmp, "wb") != 0 || !f) return 0;
    size_t want = (size_t)(at - g_file);
    size_t wrote = fwrite(g_file, 1, want, f);
    int closed = fclose(f);
    if (wrote != want || closed != 0) { DeleteFileA(tmp); return 0; }
    return MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING) != 0;
}

// The `mvar` payload of a file, copied to `out`; its length, or -1.
static int read_mvar(const char *path, uint8_t *out, int cap) {
    g_layout_pack_marker = 0;
    FILE *f = NULL;
    if (fopen_s(&f, path, "rb") != 0 || !f) return -1;
    size_t n = fread(g_file, 1, sizeof g_file, f);
    int result = ferror(f) ? -1 : forge_blf_payload(g_file, n, out, cap, &g_layout_pack_marker);
    // MCC files may be padded beyond the payload buffer. Inspect at most
    // 1 MiB total, accept only zeroes, and never ignore an unread tail.
    uint8_t padding[1024];
    while (result >= 0 && !feof(f)) {
        size_t got = fread(padding, 1, sizeof padding, f);
        n += got;
        if (ferror(f) || n > 1024 * 1024 || !forge_zero_padding(padding, got)) result = -1;
    }
    fclose(f);
    return result;
}

// The scenario's map id (scnr +0x10), which the scenario build (0x32cc00)
// writes into a variant; -1 without a scenario. Converted maps carry -1 or 0.
static int32_t scenario_map_id(void) {
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    return scenario ? *(int32_t *)(scenario + SCENARIO_MAP_ID) : -1;
}

// Read and decode `code`'s layout into the scratch variant. A file whose map
// id names another real map is refused (the file name already ties it to the
// map; converted maps all have ids of 0 or -1). 1 done, 0 none saved, -1
// unusable (`why` says).
static int layout_read(const char *code, char *why, size_t size) {
    char path[MAX_PATH];
    layout_path(path, code);
    if (GetFileAttributesA(path) == INVALID_FILE_ATTRIBUTES) return 0;
    int len = read_mvar(path, g_bits, sizeof g_bits);
    if (len <= 0) {
        snprintf(why, size, "%s.mvar is not a map variant file", code);
        return -1;
    }
    if (!mv_decode(g_mv_scratch, g_bits, len)) {
        if (g_mv_refused) snprintf(why, size, "%s.mvar refused: %s", code, g_mv_refused);
        else snprintf(why, size, "%s.mvar does not decode", code);
        return -1;
    }
    int32_t want = scenario_map_id(), got = *(int32_t *)(g_mv_scratch + g_sim->mv_map_id);
    if (want > 0 && got > 0 && want != got) {
        snprintf(why, size, "%s.mvar is for map id %d, this map is %d", code, got, want);
        return -1;
    }
    *(int32_t *)(g_mv_scratch + g_sim->mv_map_id) = want;
    if (!layout_packs(path, g_mv_scratch, 0, why, size)) return -1;
    return 1;
}

// Make the scratch variant current in `mv` (as new-map does with a
// session's). The copy derives the map id from the map GUID, which is zero on
// converted maps, giving -1: put back the scenario's, as its own build has.
static void mv_adopt(void *mv) {
    g_mv_copy(mv, g_mv_scratch, 0);
    *(int32_t *)((uint8_t *)mv + g_sim->mv_map_id) = scenario_map_id();
}

/* A baked scenario has no per-placement Fixed mode. Apply installed door
   defaults only while rebuilding that authored variant, before its objects
   exist. A saved/session variant replaces these entries afterwards, so an
   explicit user-selected Normal remains Normal on load and auto-load. */
static void mv_build_authored(void *mv) {
    g_mv_from_scenario(mv);
    if (is_client(tls_block())) return;
    char path[MAX_PATH];
    if (snprintf(path, sizeof path, "%s..\\..\\..\\MJOLNIRForgePacks\\doors.txt", g_dir) >= (int)sizeof path) return;
    FILE *doors = NULL, *inventory = NULL;
    if (fopen_s(&doors, path, "rb") || !doors) return;
    if (fopen_s(&inventory, g_pack_inventory, "rb") || !inventory) { fclose(doors); return; }
    char tags[FORGE_DOOR_MAX_DEFINITIONS][224];
    int count = forge_authored_doors_read(doors, inventory, tags);
    fclose(doors); fclose(inventory);
    if (count < 0) { layout_note("authored door defaults refused: invalid or stale inventory"); return; }
    int changed = 0;
    for (int i = 0; i < MV_ENTRIES; i++) {
        uint8_t *entry = (uint8_t *)mv + g_sim->mv_entry_table + (size_t)i * MV_ENTRY_STRIDE;
        if (!(entry[0] & 1) || (entry[0x46] & 0xc0)) continue;
        char tag[224];
        pack_tag_path(tag_for_flat(*(int16_t *)(entry + 2)), tag, sizeof tag);
        for (int k = 0; k < count; k++) if (!strcmp(tag, tags[k])) {
            changed += forge_authored_door_fixed(entry, 1);
            break;
        }
    }
    if (changed) layout_note("authored door defaults: %d panel(s) Fixed", changed);
}

// Whether running.txt's game type is FORGE. New-map builds a variant in every
// game, and only a Forge game has no filters to show the map's vehicles.
static int running_is_forge(void) {
    FILE *f = NULL;
    char line[256];
    if (fopen_s(&f, g_running_path, "rb") != 0 || !f) return 0;
    size_t n = fread(line, 1, sizeof line - 1, f);
    fclose(f);
    line[n] = '\0';
    const char *tab = strchr(line, '\t');
    return tab && !strncmp(tab + 1, "forge\t", 6);
}

// The vehicle labels a Forge game shows (forge_vehicles.h). 0 in any other
// game, on a map with none, and for a file that does not read.
static int vehicles_read(forge_vehicle_set *set) {
    set->count = 0;
    if (!running_is_forge()) return 0;
    FILE *f = NULL;
    if (fopen_s(&f, g_vehicles_path, "rb") != 0 || !f) return 0;
    int rows = forge_vehicles_read(f, set);
    fclose(f);
    return rows > 0;
}

// Before the objects are made: the round reset and mv_replace create what the
// entries say. A client's objects are the host's.
static void vehicles_show(void *mv) {
    forge_vehicle_set set;
    if (is_client(tls_block()) || !vehicles_read(&set)) return;
    InterlockedExchange(&g_vehicles_shown,
                        forge_vehicles_mark_at((uint8_t *)mv, g_sim->mv_label_strings, g_sim->mv_labels,
                                               g_sim->mv_label_count, g_sim->mv_entry_table, &set, 0));
}

// Replace the objects of the live variant `mv` with the scratch variant's
// (or, when `scenario`, with the map's own), the way host migration
// (0x304190) recreates them: delete, rebuild, create, resend.
static void mv_replace(uint8_t *tls, void *mv, int scenario) {
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    for (int p = 0; p < MAX_PLAYERS; p++) {
        uint8_t *state = g + G_EDITOR_STATE + (size_t)p * EDITOR_STRIDE;
        *(uint32_t *)(state + EDITOR_CURSOR) = 0xffffffffu;
    }
    g_mv_delete_all();
    if (scenario) mv_build_authored(mv);
    else mv_adopt(mv);
    vehicles_show(mv);
    g_mv_create_all(mv);
    for (uint32_t i = 0; i < MV_ENTRIES; i++) g_mv_entry_dirty(i, 4);
    g_mv_budget(mv);
}

static void layout_save(void) {
    char code[64], path[MAX_PATH];
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (!mv || !running_code(code, sizeof code)) {
        note("no layout to save here");
        return;
    }
    // CE builds its variants at encoding version 32 with a zero map GUID
    // (+0x2b8, 16 bytes), and the decoder refuses exactly that combination
    // (0x32db50). At version 31 the GUID is not written, and the decoder
    // derives it from the map id, which on a converted map gives zero again:
    // the same variant. So save a copy at 31.
    memcpy(g_mv_scratch, mv, g_sim->mv_size);
    // A saved layout runs in every game, where the host's vehicle sets decide.
    forge_vehicle_set shown;
    if (vehicles_read(&shown))
        forge_vehicles_mark_at(g_mv_scratch, g_sim->mv_label_strings, g_sim->mv_labels,
                               g_sim->mv_label_count, g_sim->mv_entry_table, &shown, 1);
    // Automatic panels publish a transient open MV pose for native physics
    // and replication. Save the host's authored closed origins in this copy.
    typedef int (*doors_copy_fn)(void *, void *);
    HMODULE lobby = GetModuleHandleA("mjolnir_lobby.dll");
    doors_copy_fn copy_closed = lobby ? (doors_copy_fn)GetProcAddress(lobby, "mjolnir_forge_doors_copy_closed") : NULL;
    if (copy_closed && !copy_closed(mv, g_mv_scratch)) {
        note("save deferred: automatic doors need verified closed poses; save on the original host or rehost");
        return;
    }
    static const uint8_t no_guid[16] = {0};
    if (*(int16_t *)(g_mv_scratch + g_sim->mv_encoding_version) >= 32
        && memcmp(g_mv_scratch + g_sim->mv_guid, no_guid, 16) == 0)
        *(int16_t *)(g_mv_scratch + g_sim->mv_encoding_version) = 31;
    *(int32_t *)(g_mv_scratch + g_sim->mv_map_id) = scenario_map_id();
    int len = mv_encode(g_mv_scratch, g_bits, sizeof g_bits);
    if (!len) {
        note("save failed: the layout did not encode");
        return;
    }
    CreateDirectoryA(g_layouts_dir, NULL);
    // Check that it reads back before the saved one is replaced.
    if (!mv_decode(g_mv_scratch, g_bits, len)) {
        snprintf(path, MAX_PATH, "%s%s.unreadable.mvar", g_layouts_dir, code);
        write_mvar(path, g_bits, len);
        note("save failed: the layout does not read back (kept as %s.unreadable.mvar)", code);
        return;
    }
    layout_path(path, code);
    char why[160];
    if (!layout_packs(path, g_mv_scratch, 1, why, sizeof why)) {
        note("save failed: %s", why);
        return;
    }
    char side[MAX_PATH], tmp[MAX_PATH], staged[MAX_PATH], history[MAX_PATH], history_side[MAX_PATH];
    if (!layout_suffix(side, path, ".packs") || !layout_suffix(tmp, path, ".packs.tmp")
        || !layout_suffix(staged, path, ".pending")) {
        note("save failed: layout path is too long");
        return;
    }
    if (!write_mvar(staged, g_bits, len)) {
        DeleteFileA(tmp);
        note("save failed: cannot write %s.mvar", code);
        return;
    }
    int committed = FORGE_FILES_FAILED;
    if (layout_history_paths(code, history, history_side))
        committed = forge_publish_pair(&g_layout_files, path, side, staged, tmp, history, history_side);
    if (committed != FORGE_FILES_OK) {
        DeleteFileA(staged);
        DeleteFileA(tmp);
        note(committed == FORGE_FILES_RECOVERY
            ? "save failed: recover the previous layout and .packs from history"
            : "save failed: cannot commit layout; previous save preserved");
        return;
    }
    note("saved layout %s, %d objects", code, mv_objects(mv));
    layout_note("%s: saved, %d objects, %d bytes", code, mv_objects(mv), len);
}

static void layout_load(uint8_t *tls) {
    char code[64], why[160];
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (!mv || !running_code(code, sizeof code)) {
        note("no layout to load here");
        return;
    }
    int got = layout_read(code, why, sizeof why);
    int restored = 0;
    if (got == 0) {
        // No active layout: undo F2 with the newest save in history. Once back
        // it is the map's layout even if it refuses here: a layout that needs
        // packs names them, and the launcher pins them on the next start.
        char path[MAX_PATH], side[MAX_PATH], history[MAX_PATH], history_side[MAX_PATH];
        layout_path(path, code);
        if (!layout_history_newest(code, history, history_side) || !layout_suffix(side, path, ".packs")) {
            note("no saved layout for %s", code);
            return;
        }
        int back = forge_unretire_pair(&g_layout_files, path, side, history, history_side);
        if (back != FORGE_FILES_OK) {
            note(back == FORGE_FILES_RECOVERY
                ? "load failed: recover the layout and .packs from history"
                : "load failed: cannot restore the layout from history");
            return;
        }
        restored = 1;
        got = layout_read(code, why, sizeof why);
    }
    if (got <= 0) {
        note("load failed: %s", got < 0 ? why : "the restored layout is missing");
        return;
    }
    mv_replace(tls, mv, 0);
    note("%s layout %s, %d objects", restored ? "restored" : "loaded", code, mv_objects(mv));
    layout_note("%s: %s in Forge, %d objects", code, restored ? "restored from history" : "loaded", mv_objects(mv));
}

// The first press of the revert key only says what the second would do.
static void revert_ask(void) {
    char code[64], path[MAX_PATH];
    int saved = 0;
    if (running_code(code, sizeof code)) {
        layout_path(path, code);
        saved = layout_file_exists(NULL, path) == 1;
    }
    note(saved ? "press again: saved layout goes to history" : "press again: map's own layout");
}

static void layout_revert(uint8_t *tls) {
    g_revert_confirm.armed = 0;
    char code[64], path[MAX_PATH];
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (!mv || !running_code(code, sizeof code)) {
        note("nothing to revert here");
        return;
    }
    layout_path(path, code);
    int saved = layout_file_exists(NULL, path) == 1;
    int retired = layout_retire(code);
    if (retired != FORGE_FILES_OK) {
        note(retired == FORGE_FILES_RECOVERY
            ? "revert failed: recover the previous layout and .packs from history"
            : "revert failed: cannot move saved layout to history");
        return;
    }
    mv_replace(tls, mv, 1);
    note(saved ? "reverted: saved layout moved to history" : "reverted to the map's own layout");
    layout_note("%s: the map's own layout%s", code, saved ? " (saved one moved to history)" : "");
}

// Build the live variant, then, when the map has a saved layout, make that
// current instead, as new-map does with a variant the session supplies.
static void layout_new_map_build(void *mv) {
    // Palette slots first: a saved layout names palette entries, and a slot's
    // object is what its entry places (no Forge tick has run yet, and none
    // runs at all under Megalo).
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    if (scenario) apply_slots(scenario);
    mv_build_authored(mv);
    char code[64], why[160];
    // A client's objects are the host's: its own saved layout must not
    // decide what it builds.
    if (is_client(tls_block()) || !running_code(code, sizeof code)) return;
    int got = layout_read(code, why, sizeof why);
    if (got == 0) {
        layout_note("%s: the map's own layout", code);
        return;
    }
    if (got < 0) {
        layout_note("%s: own layout, saved one refused: %s", code, why);
        return;
    }
    mv_adopt(mv);
    layout_note("%s: saved layout, %d objects", code, mv_objects((const uint8_t *)mv));
}

// New-map's call that builds the live variant from the scenario lands here.
// Simulation thread.
static void layout_new_map(void *mv) {
    layout_new_map_build(mv);
    vehicles_show(mv);
}

// Memory for a jump within reach of a rel32 call in the simulation DLL.
static uint8_t *alloc_near(uint8_t *base) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    uintptr_t gran = si.dwAllocationGranularity;
    uintptr_t start = (uintptr_t)base & ~(gran - 1);
    for (uintptr_t p = start - gran; p > gran && start - p < 0x7ff00000u; p -= gran) {
        void *m = VirtualAlloc((void *)p, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
        if (m) return (uint8_t *)m;
    }
    return NULL;
}

// Point the `call` at `site` (which must call `expect`) at `fn`, through a
// `mov rax, fn; jmp rax` stub at `stub`. 1 done or already done.
static int hook_call(uint8_t *site, uint8_t *expect, void *fn, uint8_t *stub) {
    if (site[0] != 0xe8) return 0;
    uint8_t *target = site + 5 + *(int32_t *)(site + 1);
    if (target == stub) return 1;
    if (target != expect) return 0;
    intptr_t rel = stub - (site + 5);
    if (rel != (int32_t)rel) return 0;
    stub[0] = 0x48;
    stub[1] = 0xb8;
    memcpy(stub + 2, &fn, 8);
    stub[10] = 0xff;
    stub[11] = 0xe0;
    FlushInstructionCache(GetCurrentProcess(), stub, 12);
    DWORD old;
    if (!VirtualProtect(site + 1, 4, PAGE_EXECUTE_READWRITE, &old)) return 0;
    int32_t rel32 = (int32_t)rel;
    memcpy(site + 1, &rel32, 4);
    VirtualProtect(site + 1, 4, old, &old);
    FlushInstructionCache(GetCurrentProcess(), site, 5);
    return 1;
}

// ---- Object properties (request 5) ------------------------------------------------
//
// Each map-variant entry carries the object's Forge properties at +0x30
// (codec 0x330230). Request 5 sends the object and a whole new block; the
// applier (0x3071e0) writes it into the entry and applies it to the object
// (0x32fcd0). The object knows its entry: object data +0x1c.
#define MV_ENTRY_PROPS       0x30
#define PROPS_SIZE           0x1c
#define PROPS_ORDER          0x11       // s8: spawn sequence
#define PROPS_RESPAWN        0x12       // u8: respawn time, seconds
#define PROPS_TYPE           0x13       // u8: multiplayer object type
#define PROPS_LABEL          0x14       // i16: Megalo label, -1 none
#define PROPS_TEAM           0x17       // u8: 0 red, 1 blue, ..., 8 neutral
#define TEAM_NEUTRAL         8
#define OBJECT_MV_ENTRY      0x1c       // i16 in the object: its map-variant entry, -1 none

static const uint8_t RESPAWN_TIMES[] = {0, 5, 10, 15, 30, 45, 60, 90, 120, 180};
#define MAX_ORDER 9

// The object's map-variant entry's properties, or NULL.
static uint8_t *object_props(uint8_t *tls, uint8_t *mv, uint32_t handle) {
    uint8_t *object = object_data(tls, handle);
    if (!object || !mv) return NULL;
    int entry = *(int16_t *)(object + OBJECT_MV_ENTRY);
    if (entry < 0 || entry >= MV_ENTRIES) return NULL;
    uint8_t *e = mv + g_sim->mv_entry_table + (size_t)entry * MV_ENTRY_STRIDE;
    return (e[0] & 1) ? e + MV_ENTRY_PROPS : NULL;
}

// A player's handle (salt << 16 | index), -1 if none.
static int player_handle(uint8_t *tls, int player) {
    uint8_t *players = *(uint8_t **)(tls + TLS_PLAYERS);
    uint8_t *data = players ? *(uint8_t **)(players + ARRAY_DATA) : NULL;
    if (!data) return -1;
    uint16_t salt = *(uint16_t *)(data + (size_t)player * g_sim->player_stride);
    return (int)((uint32_t)salt << 16 | (uint32_t)player);
}

static int label_count(const uint8_t *mv) {
    int n = *(const int32_t *)(mv + g_sim->mv_label_count);
    return n < 0 ? 0 : n > 256 ? 256 : n;
}

// A label's name, or "" (none, or no name).
static void label_name(const uint8_t *mv, int label, char *out, size_t size) {
    out[0] = '\0';
    if (label < 0 || label >= label_count(mv)) return;
    int at = *(const int16_t *)(mv + g_sim->mv_labels + label * 2);
    if (at < 0 || at >= 0x1000) return;
    const char *name = (const char *)(mv + g_sim->mv_label_strings + at);
    strncpy_s(out, size, name, strnlen(name, 0x1000 - (size_t)at));
}

static const char *team_name(int team) {
    static const char *names[] = {"red", "blue", "green", "orange", "purple", "gold", "brown", "pink"};
    return team >= 0 && team < 8 ? names[team] : "neutral";
}

// Change one property of `target`, as request 5 would; or of `carried`, the
// properties of an object the DLL carries, which it gets when dropped.
static void edit_property(uint8_t *tls, int player, uint32_t target, LONG which, uint8_t *carried) {
    uint8_t *mv = (uint8_t *)g_mv_live();
    uint8_t *props = carried ? carried : object_props(tls, mv, target);
    if (!props) {
        note(target == 0xffffffffu ? "nothing targeted" : "that object has no Forge properties");
        return;
    }
    __declspec(align(16)) uint8_t block[PROPS_SIZE];
    memcpy(block, props, sizeof block);
    char name[64];
    if (which == CMD_TEAM) {
        // Neutral, red, blue: the teams a two-team game uses.
        uint8_t t = block[PROPS_TEAM];
        block[PROPS_TEAM] = t == TEAM_NEUTRAL ? 0 : t == 0 ? 1 : TEAM_NEUTRAL;
        note("team %s", team_name(block[PROPS_TEAM]));
    } else if (which == CMD_LABEL) {
        int label = *(int16_t *)(block + PROPS_LABEL) + 1;
        if (label >= label_count(mv)) label = -1;
        *(int16_t *)(block + PROPS_LABEL) = (int16_t)label;
        label_name(mv, label, name, sizeof name);
        note("label %s", label < 0 ? "none" : name[0] ? name : "(unnamed)");
    } else if (which == CMD_RESPAWN) {
        size_t n = sizeof RESPAWN_TIMES, i = 0;
        while (i < n && RESPAWN_TIMES[i] <= block[PROPS_RESPAWN]) i++;
        block[PROPS_RESPAWN] = RESPAWN_TIMES[i % n];
        note("respawn %u s", block[PROPS_RESPAWN]);
    } else if (which == CMD_PHYSICS) {
        forge_next_physics(block);
        note("physics %s", forge_physics_name(forge_physics_mode(block)));
    } else if (which == CMD_CHANNEL) {
        if (!forge_next_channel(block)) { note("channel needs a teleporter sender or receiver"); return; }
        note("channel %s", forge_channel_name(block[0x18]));
    } else {
        int8_t order = (int8_t)block[PROPS_ORDER];
        order = order >= MAX_ORDER || order < 0 ? 0 : (int8_t)(order + 1);
        block[PROPS_ORDER] = (uint8_t)order;
        note("spawn order %d", order);
    }
    if (carried) {
        memcpy(carried, block, sizeof block);
        return;
    }
    // Request 5 works natively through 0x4074c0 -> local event queue kind 0xb
    // and net event 0x3e when ForgeObjectProperties (0x1c B) is packed at
    // req + 0x08 (leaving +0x04..+0x07 zero after u32 object at +0x00).
    send_properties(player, target, block);
}

// ---- Objects without physics: placed, carried and dropped by the DLL ----------------
//
// The editor's grab (0x306d30 -> 0x306890) drags an object by its Havok body:
// it reads object +0xcc (the physics component, 0xffff none) through the
// table at 0x10ccc90 and faults on an object without one. CE's flag stands,
// spawn points, health packs and teleporters have none, and placing from the
// palette grabs what it creates (0x306260 -> 0x306d30), so placing one
// crashed the simulation thread (UE4SS then sat in its crash dialog, which
// looked like a hang; 2026-11-01, and likely the first Forge run's hang).
//
// So for those the DLL does what the placement applier does minus the grab:
// make the map-variant entry (0x32eff0) and its object (0x32f450), count the
// quota (0x32e3b0), resend the entry (0x4d1b70). "Picking one up" remembers
// its palette entry, variant, facing and properties and deletes it; dropping
// makes it again at the cursor. Rotate turns what is carried or placed next.
#define OBJECT_PHYSICS       0xcc       // u16 in the object: what the grab drags by (below), 0xffff none
#define DRAG_ELEMENT         0xc0
#define MV_ENTRY_PALETTE     0x2        // i16: flat palette index
#define MV_ENTRY_POSITION    0x8        // 3 floats
#define MV_ENTRY_FORWARD     0x14       // 3 floats, then up at +0x20
#define MV_ENTRY_VARIANT     0x2e       // u8
#define HELD_CARRIED         0xfffffffeu // the snapshot's `held` while the DLL carries one

typedef int (*mv_add_entry_fn)(void *mv, uint32_t palette, uint32_t entry, uint32_t variant, const float *point,
                               const float *forward, const float *up);
typedef uint32_t (*mv_create_fn)(void *mv, uint32_t entry, uint8_t flag);
typedef void (*mv_quota_fn)(void *mv, int flat);
static mv_add_entry_fn g_mv_add_entry;
static mv_create_fn g_mv_create;
static mv_quota_fn g_mv_quota_add;

static struct {
    int active;
    uint32_t palette, entry, variant;
    __declspec(align(16)) uint8_t props[PROPS_SIZE];
    char tag[96], group[5];
} g_carry;
static float g_yaw, g_pitch, g_roll; // radians, for what is carried or placed next

// Whether the editor's grab can drag `handle`: the chain
// from object +0xcc, through the global drag array (0xc0-byte
// elements; +0x30, then +0x40), ends at the block it reads from +0x170.
// CE's marker scenery ends at NULL there.
static int has_physics(uint8_t *tls, uint32_t handle) {
    uint8_t *object = object_data(tls, handle);
    if (!object) return 0;
    uint16_t index = *(uint16_t *)(object + OBJECT_PHYSICS);
    uint8_t *array = *(uint8_t **)(g_base + g_sim->rva_drag_array);
    if (index == 0xffff || !array || index >= *(int32_t *)(array + ARRAY_COUNT)) return 0;
    uint8_t *element = *(uint8_t **)(array + ARRAY_DATA) + (size_t)index * DRAG_ELEMENT;
    uint8_t *inner = *(uint8_t **)(element + 0x30);
    return inner && *(uint8_t **)(inner + 0x40) != NULL;
}

// A flat palette index back to its palette and entry.
static int palette_of_flat(int flat, uint32_t *palette, uint32_t *entry) {
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    int palettes = scenario ? *(int32_t *)(scenario + g_sim->scenario_palettes) : 0;
    for (int p = 0; p < palettes && p < MAX_PALETTES && flat >= 0; p++) {
        uint8_t *pal = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), p, PALETTE_DWORDS);
        int n = pal ? *(int32_t *)(pal + PALETTE_ENTRIES) : 0;
        if (flat < n) {
            *palette = (uint32_t)p;
            *entry = (uint32_t)flat;
            return 1;
        }
        flat -= n;
    }
    return 0;
}

static int placement_point(const float point[3], float out[3]) {
    if (!forge_grid_point(point, FORGE_GRID_METRES[g_grid], out)) return 0;
    if (!g_grid) return 1;
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (!mv) return 0;
    const float *bounds = (const float *)(mv + g_sim->mv_bounds);
    for (int k = 0; k < 3; k++) {
        if (fabsf(out[k]) > 32767.0f || out[k] < bounds[k * 2] || out[k] > bounds[k * 2 + 1]) return 0;
    }
    return 1;
}

// Make a palette entry's object at `point`, facing (yaw, pitch, roll), and give it
// `props` when set. The object, or -1 (`why` says).
static uint32_t place_entry_3axis(int player_handle, uint32_t palette, uint32_t entry, uint32_t variant,
                                  const float point[3], float yaw, float pitch, float roll,
                                  const uint8_t *props, const char **why) {
    uint8_t *mv = (uint8_t *)g_mv_live();
    uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
    uint32_t tag = scenario ? entry_variant_tag(palette_entry(scenario, (int)palette, (int)entry), (int)variant) : 0xffffffffu;
    float spot[3];
    *why = NULL;
    if (!mv || tag == 0xffffffffu) {
        *why = "no palette entry";
        return 0xffffffffu;
    }
    if (!placement_point(point, spot)) {
        *why = "the grid point is outside the map";
        return 0xffffffffu;
    }
    if (!g_can_create(tag, spot)) {
        *why = "the map cannot place another here";
        return 0xffffffffu;
    }
    float forward[3], left[3], up[3];
    forge_basis_from_euler(yaw, pitch, roll, forward, left, up);
    int index = g_mv_add_entry(mv, palette, entry, variant, spot, forward, up);
    if (index < 0) {
        *why = "the map variant is full";
        return 0xffffffffu;
    }
    /* The engine seeds the entry from its palette tag before creating the
       object. New teleporter markers need a non-empty trigger cylinder. */
    uint8_t *new_props = mv + g_sim->mv_entry_table + (size_t)index * MV_ENTRY_STRIDE + MV_ENTRY_PROPS;
    if (!props) forge_teleporter_defaults(new_props);
    uint32_t object = g_mv_create(mv, (uint32_t)index, 1);
    if (object == 0xffffffffu) {
        *why = "the object could not be made";
        return 0xffffffffu;
    }
    g_mv_quota_add(mv, g_mv_flat(NULL, palette, entry));
    if (props) g_apply_properties((uint32_t)player_handle, object, props);
    g_mv_entry_dirty((uint32_t)index, 7);
    return object;
}

// The object's map-variant entry, or NULL.
static uint8_t *object_entry(uint8_t *tls, uint8_t *mv, uint32_t handle) {
    uint8_t *props = object_props(tls, mv, handle);
    return props ? props - MV_ENTRY_PROPS : NULL;
}

// Markers (spawn points, flag stands) have no collision, so the editor's
// cursor ray never lands on one. When it lands on no object, aim
// at the map-variant object nearest the line from the player's unit through
// the visible cursor segment instead, within 0.35 metres of its centre.
typedef void (*object_origin_fn)(uint32_t object, float *out);
static object_origin_fn g_object_origin;
static object_origin_fn g_unit_view_origin;

// The same native move sequence used by map-variant updates.
// No Havok/body memory is written by the DLL. Normal-mode objects can still
// fall after a snap: only their saved Fixed/Phased mode can keep them aloft.
typedef void (*object_axes_fn)(uint32_t, float *, float *);
typedef void (*object_pre_move_fn)(uint32_t, float *, float *, float *);
typedef uint8_t (*object_set_pose_fn)(uint32_t, const float *, const float *, const float *, void *, uint8_t, uint8_t, uint8_t, uint8_t);
typedef void (*object_modified_fn)(uint32_t);
static object_axes_fn g_object_axes;
static object_pre_move_fn g_object_pre_move;
static object_set_pose_fn g_object_set_pose;
static object_modified_fn g_object_modified;
static struct {
    int active, ticks, entry;
    uint32_t object;
    uint8_t *mv;
    unsigned layout_id, grid;
} g_pending_grid;

static void finish_grid_drop(uint8_t *tls, int player) {
    if (!g_pending_grid.active) return;
    uint8_t *mv = (uint8_t *)g_mv_live();
    uint8_t *object = object_data(tls, g_pending_grid.object);
    if (player < 0 || !g_is_editing((uint32_t)player) || is_client(tls) || mv != g_pending_grid.mv || g_layout_id != g_pending_grid.layout_id ||
        !object || *(uint32_t *)(object + 0x14) != 0xffffffffu || ++g_pending_grid.ticks > 30) {
        g_pending_grid.active = 0;
        return;
    }
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
    if (*(uint32_t *)(state + EDITOR_HELD) == g_pending_grid.object) return;
    for (int p = 0; p < MAX_PLAYERS; p++) {
        if (*(uint32_t *)(g + G_EDITOR_STATE + (size_t)p * EDITOR_STRIDE + EDITOR_HELD) == g_pending_grid.object) {
            g_pending_grid.active = 0;
            return;
        }
    }
    uint32_t handle = g_pending_grid.object;
    g_pending_grid.active = 0;
    uint8_t *entry = object_entry(tls, mv, handle);
    if (!entry || *(int16_t *)(object + OBJECT_MV_ENTRY) != g_pending_grid.entry) return;
    float origin[3], snapped[3], forward[3], up[3];
    g_object_origin(handle, origin);
    unsigned current_grid = g_grid;
    g_grid = g_pending_grid.grid;
    int valid = placement_point(origin, snapped);
    g_grid = current_grid;
    if (!valid) { note("grid refused: outside the map bounds"); return; }
    g_object_axes(handle, forward, up);
    const float *bounds = (const float *)(mv + g_sim->mv_bounds);
    if (!forge_pose_in_bounds(snapped, forward, up, bounds)) return;
    g_object_pre_move(handle, snapped, forward, up);
    if (!forge_pose_in_bounds(snapped, forward, up, bounds)) {
        note("grid move refused: invalid adjusted pose");
        return;
    }
    if (!g_object_set_pose(handle, snapped, forward, up, NULL, 1, 1, 0, 0)) {
        note("grid move refused");
        return;
    }
    g_object_modified(handle);
    // Read back the accepted pose and publish the same transform fields/
    // dirty bit as native release, without its second setter/delete path.
    g_object_origin(handle, origin);
    g_object_axes(handle, forward, up);
    if (!forge_pose_in_bounds(origin, forward, up, bounds)) return;
    memcpy(entry + MV_ENTRY_POSITION, origin, 12);
    memcpy(entry + MV_ENTRY_FORWARD, forward, 12);
    memcpy(entry + MV_ENTRY_FORWARD + 12, up, 12);
    g_mv_entry_dirty((uint32_t)g_pending_grid.entry, 2);
    note("snapped %.2g m", FORGE_GRID_METRES[g_pending_grid.grid]);
}

static char g_aim[160];              // the last soft_target's numbers, for the state file

static uint32_t soft_target(uint8_t *tls, int player, const float point[3]) {
    uint8_t *players = *(uint8_t **)(tls + TLS_PLAYERS);
    uint8_t *data = players ? *(uint8_t **)(players + ARRAY_DATA) : NULL;
    if (!data) return 0xffffffffu;
    uint32_t unit = *(uint32_t *)(data + (size_t)player * g_sim->player_stride + PLAYER_UNIT);
    if (!object_data(tls, unit)) return 0xffffffffu;
    float o[3];
    g_unit_view_origin(unit, o);
    uint32_t best = 0xffffffffu;
    float best_off = 1e9f;
    uint8_t *objects = *(uint8_t **)(tls + TLS_OBJECTS);
    uint8_t *slots = objects ? *(uint8_t **)(objects + ARRAY_DATA) : NULL;
    int count = objects ? *(int32_t *)(objects + ARRAY_COUNT) : 0, candidates = 0;
    for (int i = 0; slots && i < count; i++) {
        uint8_t *slot = slots + (size_t)i * OBJECT_ENTRY;
        uint16_t salt = *(uint16_t *)slot;
        uint8_t *od = *(uint8_t **)(slot + 0x10);
        if (!salt || !od || *(int16_t *)(od + OBJECT_MV_ENTRY) < 0) continue;
        uint32_t object = (uint32_t)salt << 16 | (uint32_t)i;
        if (object == unit || has_physics(tls, object)) continue;
        float p[3], score;
        g_object_origin(object, p);
        if (forge_marker_score(o, point, p, &score) && score < best_off) {
            best_off = score;
            best = object;
        }
        candidates++;
    }
    snprintf(g_aim, sizeof g_aim, "from %.1f %.1f %.1f to %.1f %.1f %.1f, %d markers, nearest %.2f m off", o[0], o[1], o[2],
             point[0], point[1], point[2], candidates,
             best == 0xffffffffu ? -1.0f : sqrtf(best_off) * FORGE_METRES_PER_UNIT);
    return best;
}

// Apply a 3-axis pose (position + forward/left/up) to the current target:
// - Carried marker: updates g_yaw/g_pitch/g_roll.
// - Held physics object: sends native Request 11 (SetHeldTransform).
// - Unheld targeted object on host: uses the same safe pose path as finish_grid_drop.
static int apply_target_transform(uint8_t *tls, int player, uint32_t held, uint32_t cursor,
                                  const float pos[3], const float forward[3], const float left[3], const float up[3]) {
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (!mv) return 0;
    const float *bounds = (const float *)(mv + g_sim->mv_bounds);
    if (g_carry.active) {
        forge_euler_from_basis(forward, up, &g_yaw, &g_pitch, &g_roll);
        return 1;
    }
    if (held != 0xffffffffu) {
        float clamped[3];
        for (int k = 0; k < 3; k++) {
            float lo = bounds[k * 2], hi = bounds[k * 2 + 1];
            clamped[k] = pos[k] < lo ? lo : pos[k] > hi ? hi : pos[k];
        }
        uint8_t payload[0x38];
        if (!forge_pack_req11_transform(payload, held, clamped, forward, left, up)) return 0;
        send(player, REQ_SET_HELD_TRANSFORM, payload, sizeof payload);
        return 1;
    }
    if (cursor == 0xffffffffu) return 0;
    if (is_client(tls)) {
        note("hold the object to edit coordinates as a client");
        return 0;
    }
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    for (int p = 0; p < 16; p++) {
        uint8_t *ps = g + G_EDITOR_STATE + (size_t)p * EDITOR_STRIDE;
        if (*(uint32_t *)(ps + EDITOR_HELD) == cursor) {
            note("another player is holding that object");
            return 0;
        }
    }
    uint8_t *object = object_data(tls, cursor);
    uint8_t *entry = object_entry(tls, mv, cursor);
    if (!object || !entry) return 0;
    if (*(uint32_t *)(object + 0x14) != 0xffffffffu) {
        note("cannot move an attached object");
        return 0;
    }
    int mv_idx = *(int16_t *)(object + OBJECT_MV_ENTRY);
    if (mv_idx < 0 || mv_idx >= MV_ENTRIES) return 0;
    float np[3], nf[3], nu[3];
    memcpy(np, pos, 12);
    memcpy(nf, forward, 12);
    memcpy(nu, up, 12);
    if (!forge_pose_in_bounds(np, nf, nu, bounds)) {
        note("transform refused: outside map bounds");
        return 0;
    }
    g_object_pre_move(cursor, np, nf, nu);
    if (!forge_pose_in_bounds(np, nf, nu, bounds)) {
        note("transform refused: invalid adjusted pose");
        return 0;
    }
    if (!g_object_set_pose(cursor, np, nf, nu, NULL, 1, 1, 0, 0)) {
        note("transform refused");
        return 0;
    }
    g_object_modified(cursor);
    g_object_origin(cursor, np);
    g_object_axes(cursor, nf, nu);
    if (!forge_pose_in_bounds(np, nf, nu, bounds)) return 0;
    memcpy(entry + MV_ENTRY_POSITION, np, 12);
    memcpy(entry + MV_ENTRY_FORWARD, nf, 12);
    memcpy(entry + MV_ENTRY_FORWARD + 12, nu, 12);
    g_mv_entry_dirty((uint32_t)mv_idx, 2);
    return 1;
}

// ---- The simulation-thread side ---------------------------------------------------

static void act(uint8_t *tls, int player, LONG commands) {
    // The second press must follow the first: anything between them was
    // another thought, and F2 after it asks again.
    if (commands & ~(CMD_REVERT | CMD_REVERT_CONFIRMED)) g_revert_confirm.armed = 0;
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
    uint32_t held = *(uint32_t *)(state + EDITOR_HELD);
    uint32_t cursor = *(uint32_t *)(state + EDITOR_CURSOR);
    if (!object_data(tls, held)) held = 0xffffffffu;
    if (!object_data(tls, cursor)) cursor = 0xffffffffu;
    int editing = g_is_editing((uint32_t)player) != 0;
    if (cursor == 0xffffffffu && editing) cursor = soft_target(tls, player, (const float *)(state + EDITOR_POINT));
    uint32_t target = held != 0xffffffffu ? held : cursor;

    // Close before the engine captures a grabbed object's pose. A blocked,
    // raised target waits until its passage is clear; other objects remain
    // editable. Monitor entry itself must never close through a vehicle.
    const LONG door_pose_commands = CMD_GRAB | CMD_DUPLICATE | CMD_ROTATE_LEFT | CMD_ROTATE_RIGHT | CMD_PHYSICS;
    if (!is_client(tls) && (commands & (CMD_TOGGLE | door_pose_commands))) {
        typedef int (*doors_close_fn)(uint32_t);
        HMODULE lobby = GetModuleHandleA("mjolnir_lobby.dll");
        doors_close_fn close_doors = lobby ? (doors_close_fn)GetProcAddress(lobby, "mjolnir_forge_doors_close_for_edit") : NULL;
        uint32_t door_target = commands & CMD_TOGGLE ? 0xffffffffu : target;
        if (close_doors && !close_doors(door_target)) {
            commands &= ~door_pose_commands;
            note("clear the doorway before editing its raised panel");
        }
    }

    // On a fireteam client, native requests (toggle, grab/drop of physics
    // objects, delete, place/duplicate weapons/vehicles/equipment, Request 5
    // properties, Request 6 quota, Request 7/8/9/13/14) travel via net event
    // 0x3e. Only direct host-memory operations (layouts, grid drop, markers)
    // stay host-only.
    if (is_client(tls)) {
        const LONG host_only = CMD_LOAD | CMD_REVERT | CMD_REVERT_CONFIRMED | CMD_ROTATE_LEFT | CMD_ROTATE_RIGHT | CMD_GRID;
        if (commands & host_only) note("only the host can do that in a fireteam Forge game");
        commands &= ~host_only;
        if ((commands & CMD_GRAB) && held == 0xffffffffu && cursor != 0xffffffffu && !has_physics(tls, cursor)) {
            note("only the host can move markers in a fireteam Forge game");
            commands &= ~CMD_GRAB;
        }
        if ((commands & CMD_DUPLICATE) && target != 0xffffffffu && !has_physics(tls, target)) {
            note("only the host can copy markers in a fireteam Forge game");
            commands &= ~CMD_DUPLICATE;
        }
        if ((commands & CMD_PLACE) && g_selected >= 0 && g_selected < g_row_count) {
            const char *group = g_rows[g_selected].group;
            if (strcmp(group, "weap") && strcmp(group, "vehi") && strcmp(group, "eqip")) {
                note("only the host can place markers in a fireteam Forge game");
                commands &= ~CMD_PLACE;
            }
        }
        if (!commands) return;
    }

    // Layouts work as the Monitor or the Spartan. Replacing the objects
    // waits a tick for a held one to be dropped the engine's way.
    if (commands & CMD_SAVE) layout_save();
    if (commands & CMD_REVERT) {
        int press = forge_confirm_press(&g_revert_confirm, GetTickCount64());
        commands &= ~CMD_REVERT;
        if (press == FORGE_CONFIRM_ASK) revert_ask();
        if (press == FORGE_CONFIRM_DONE) commands |= CMD_REVERT_CONFIRMED;
    }
    if (commands & (CMD_LOAD | CMD_REVERT_CONFIRMED)) {
        static int waited;
        if (held != 0xffffffffu && waited < 30) {
            if (waited++ == 0) {
                uint8_t release[5] = {0};
                memcpy(release, &held, 4);
                send(player, REQ_RELEASE, release, sizeof release);
            }
            InterlockedOr(&g_deferred, commands & (CMD_LOAD | CMD_REVERT_CONFIRMED));
        } else if (held != 0xffffffffu) {
            waited = 0;
            note("drop what you hold first");
        } else if ((waited = 0), commands & CMD_REVERT_CONFIRMED) {
            layout_revert(tls);
        } else {
            layout_load(tls);
        }
    }
    commands &= ~(CMD_SAVE | CMD_LOAD | CMD_REVERT_CONFIRMED);
    if (!commands) return;

    if (commands & CMD_TOGGLE) {
        uint8_t want = editing ? 0 : 1;
        send(player, REQ_TOGGLE, &want, 1);
        note(want ? "monitor" : "biped");
        return; // the rest needs the monitor, which the toggle changes
    }
    if (!editing) {
        if (commands & ~(CMD_TOGGLE)) note("not in the monitor");
        return;
    }
    int me = player_handle(tls, player);
    uint8_t *mv = (uint8_t *)g_mv_live();
    if (commands & CMD_GRID) {
        g_grid = (g_grid + 1) % (sizeof FORGE_GRID_METRES / sizeof *FORGE_GRID_METRES);
        if (g_grid) note("grid %.2g m", FORGE_GRID_METRES[g_grid]);
        else note("grid off");
    }
    if (commands & CMD_ROTATION_SNAP) {
        g_rotation_snap = (g_rotation_snap + 1) % (sizeof FORGE_ROTATION_DEGREES / sizeof *FORGE_ROTATION_DEGREES);
        uint8_t index = (uint8_t)g_rotation_snap;
        send(player, REQ_ROTATION_SNAP, &index, 1);
        if (g_rotation_snap) {
            float step = FORGE_ROTATION_DEGREES[g_rotation_snap] * 0.01745329252f;
            g_yaw = roundf(g_yaw / step) * step;
            note("rotation snap %d", FORGE_ROTATION_DEGREES[g_rotation_snap]);
        } else note("rotation snap off");
    }
    if (commands & (CMD_ROTATE_LEFT | CMD_ROTATE_RIGHT)) {
        int direction = commands & CMD_ROTATE_LEFT ? 1 : -1;
        if (held != 0xffffffffu) {
            // A held object's orientation is the editor's hold transform,
            // which request 11's applier (0x305f6a) writes: forward, left and
            // up at +0x40, +0x4c, +0x58, and the same basis again at +0x70
            // for the rotation snap (+0xc8, an index into 0, 90, 45, 30, 15,
            // 5 degrees; 0x85dad0). Turn about world Z and keep the native
            // snap basis at the resulting orientation.
            const float *forward = (const float *)(state + EDITOR_HOLD_AXES);
            float yaw = atan2f(forward[1], forward[0]);
            float step = forge_turn_yaw(yaw, direction, FORGE_ROTATION_DEGREES[g_rotation_snap]) - yaw;
            float c = cosf(step), sn = sinf(step);
            for (int v = 0; v < 3; v++) {
                float *a = (float *)(state + EDITOR_HOLD_AXES + v * 12);
                float x = a[0] * c - a[1] * sn, y = a[0] * sn + a[1] * c;
                a[0] = x;
                a[1] = y;
            }
            memcpy(state + EDITOR_HOLD_BASIS, state + EDITOR_HOLD_AXES, 36);
            *(int32_t *)(state + EDITOR_SNAP) = (int32_t)g_rotation_snap;
            const float *f = (const float *)(state + EDITOR_HOLD_AXES);
            note("facing %d", (int)lroundf(atan2f(f[1], f[0]) * 57.29578f));
        } else {
            g_yaw = forge_turn_yaw(g_yaw, direction, FORGE_ROTATION_DEGREES[g_rotation_snap]);
            note("facing %d", (int)lroundf(g_yaw * 57.29578f));
        }
    }
    if ((commands & CMD_GRAB) && g_carry.active) {
        // Drop what the DLL carries: make it again at the cursor with 3-axis orientation.
        const char *why;
        uint32_t made = place_entry_3axis(me, g_carry.palette, g_carry.entry, g_carry.variant,
                                          (const float *)(state + EDITOR_POINT), g_yaw, g_pitch, g_roll,
                                          g_carry.props, &why);
        if (made == 0xffffffffu) {
            note("cannot drop %s: %s", g_carry.tag, why);
        } else {
            g_carry.active = 0;
            g_pitch = 0.0f;
            g_roll = 0.0f;
            note("released");
        }
        commands &= ~CMD_GRAB;
    } else if ((commands & CMD_GRAB) && held == 0xffffffffu && cursor != 0xffffffffu && !has_physics(tls, cursor)) {
        // Pick up an object the editor cannot drag: remember it, delete it.
        uint8_t *e = object_entry(tls, mv, cursor);
        uint32_t palette, entry;
        if (!e || !palette_of_flat(*(int16_t *)(e + MV_ENTRY_PALETTE), &palette, &entry)) {
            note("this map's palette has no entry for that object");
        } else {
            g_carry.palette = palette;
            g_carry.entry = entry;
            g_carry.variant = e[MV_ENTRY_VARIANT];
            memcpy(g_carry.props, e + MV_ENTRY_PROPS, PROPS_SIZE);
            object_tag_name(tls, cursor, g_carry.tag, sizeof g_carry.tag, g_carry.group);
            forge_euler_from_basis((const float *)(e + MV_ENTRY_FORWARD),
                                   (const float *)(e + MV_ENTRY_FORWARD + 12),
                                   &g_yaw, &g_pitch, &g_roll);
            g_carry.active = 1;
            send(player, REQ_DELETE, &cursor, 4);
            note("grabbed");
        }
        commands &= ~CMD_GRAB;
    }
    if ((commands & CMD_DELETE) && g_carry.active) {
        g_carry.active = 0;
        g_pitch = 0.0f;
        g_roll = 0.0f;
        note("deleted");
        commands &= ~CMD_DELETE;
    }
    if ((commands & CMD_DUPLICATE) && target != 0xffffffffu && !has_physics(tls, target)) {
        uint8_t *e = object_entry(tls, mv, target);
        uint32_t palette, entry;
        const char *why = "this map's palette has no entry for that object";
        uint32_t made = 0xffffffffu;
        if (e && palette_of_flat(*(int16_t *)(e + MV_ENTRY_PALETTE), &palette, &entry)) {
            __declspec(align(16)) uint8_t props[PROPS_SIZE];
            memcpy(props, e + MV_ENTRY_PROPS, PROPS_SIZE);
            float dy = 0.0f, dp = 0.0f, dr = 0.0f;
            forge_euler_from_basis((const float *)(e + MV_ENTRY_FORWARD),
                                   (const float *)(e + MV_ENTRY_FORWARD + 12), &dy, &dp, &dr);
            made = place_entry_3axis(me, palette, entry, e[MV_ENTRY_VARIANT], (const float *)(state + EDITOR_POINT),
                                     dy, dp, dr, props, &why);
        }
        if (made == 0xffffffffu) note("cannot duplicate: %s", why);
        else note("duplicated");
        commands &= ~CMD_DUPLICATE;
    }
    if (commands & CMD_GRAB) {
        if (held != 0xffffffffu) {
            if (g_grid && !is_client(tls)) {
                g_pending_grid.active = 1;
                g_pending_grid.ticks = 0;
                g_pending_grid.object = held;
                g_pending_grid.entry = *(int16_t *)(object_data(tls, held) + OBJECT_MV_ENTRY);
                g_pending_grid.mv = mv;
                g_pending_grid.layout_id = g_layout_id;
                g_pending_grid.grid = g_grid;
            }
            uint8_t payload[5] = {0};
            memcpy(payload, &held, 4);
            send(player, REQ_RELEASE, payload, sizeof payload);
            note("released");
        } else if (cursor != 0xffffffffu) {
            send(player, REQ_GRAB, &cursor, 4);
            note("grabbed");
        } else {
            note("nothing under the cursor");
        }
    }
    if (commands & CMD_DELETE) {
        if (target != 0xffffffffu) {
            send(player, REQ_DELETE, &target, 4);
            note("deleted");
        } else {
            note("nothing to delete");
        }
    }
    if (commands & CMD_DUPLICATE) {
        if (target == 0xffffffffu) {
            note("nothing to duplicate");
        } else if (!g_place_check(0, target, NULL, NULL, NULL)) {
            note("this map's palette has no entry for that object");
        } else {
            float spot[3];
            if (placement_point((const float *)(state + EDITOR_POINT), spot)) {
                uint8_t payload[16];
                memcpy(payload, &target, 4);
                memcpy(payload + 4, spot, 12);
                send(player, REQ_DUPLICATE, payload, sizeof payload);
                note("duplicated");
            } else note("grid refused: outside the map bounds");
        }
    }
    if (commands & (CMD_NEXT_ITEM | CMD_PREV_ITEM)) {
        select_move(commands & CMD_NEXT_ITEM ? 1 : -1, 0);
    }
    if (commands & (CMD_NEXT_CATEGORY | CMD_PREV_CATEGORY)) {
        select_move(0, commands & CMD_NEXT_CATEGORY ? 1 : -1);
    }
    if (commands & CMD_PLACE) {
        uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
        if (g_selected < 0 || g_selected >= g_row_count || !scenario) {
            note("this map has no Forge palette");
        } else {
            palette_row_t *row = &g_rows[g_selected];
            uint32_t tag = entry_variant_tag(palette_entry(scenario, row->palette, row->entry), row->variant);
            // The applier asks the same with the cursor point, which also
            // looks for room there (0x2cf130, sized by the tag's bounding
            // radius); ask first, so a refusal says so.
            float spot[3];
            if (!placement_point((const float *)(state + EDITOR_POINT), spot)) {
                note("grid refused: outside the map bounds");
            } else if (tag == 0xffffffffu || !g_can_create(tag, NULL)) {
                note("cannot place %s", row->tag);
            } else if (!g_can_create(tag, spot)) {
                note("no room for %s there", row->tag);
            } else if (strcmp(row->group, "weap") && strcmp(row->group, "vehi") && strcmp(row->group, "eqip")) {
                // Not something the editor can drag (see "Objects without
                // physics"): placed where the cursor is, facing g_yaw/pitch/roll.
                const char *why;
                if (place_entry_3axis(me, row->palette, row->entry, row->variant, spot, g_yaw, g_pitch, g_roll, NULL, &why) == 0xffffffffu)
                    note("cannot place %s: %s", row->tag, why);
                else
                    note("placed %s", row->tag);
            } else {
                // The engine places nothing while the player holds an object
                // (0x306260 returns), so drop it first: requests apply in the
                // order sent.
                if (held != 0xffffffffu) {
                    uint8_t release[5];
                    forge_pack_req4_release(release, held, 0);
                    send(player, REQ_RELEASE, release, sizeof release);
                }
                // Palette, entry and variant (4, 8 and 5 bits on the wire),
                // then the point: the engine creates the object there and
                // grabs it.
                uint8_t payload[24];
                if (forge_pack_req0_place(payload, row->palette, row->entry, row->variant, spot)) {
                    send(player, REQ_PLACE, payload, sizeof payload);
                    note("placed %s", row->tag);
                }
            }
        }
    }
    static const LONG property_commands[] = {CMD_TEAM, CMD_LABEL, CMD_RESPAWN, CMD_ORDER, CMD_CHANNEL, CMD_PHYSICS};
    for (size_t i = 0; i < sizeof property_commands / sizeof property_commands[0]; i++) {
        if (commands & property_commands[i])
            edit_property(tls, player, target, property_commands[i], g_carry.active ? g_carry.props : NULL);
    }
    if (commands & (CMD_NEARER | CMD_FARTHER)) {
        float *distance = (float *)(state + EDITOR_DISTANCE);
        float d = *distance < DISTANCE_MIN ? DISTANCE_MIN : *distance;
        if (commands & CMD_NEARER) d -= DISTANCE_STEP;
        if (commands & CMD_FARTHER) d += DISTANCE_STEP;
        *distance = d < DISTANCE_MIN ? DISTANCE_MIN : d > DISTANCE_MAX ? DISTANCE_MAX : d;
    }
    if (commands & (CMD_PLACE | CMD_DELETE | CMD_DUPLICATE)) g_rescan = 0;
}

static int check_door_clear(uint8_t *tls, uint32_t target) {
    if (is_client(tls)) return 1;
    typedef int (*doors_close_fn)(uint32_t);
    HMODULE lobby = GetModuleHandleA("mjolnir_lobby.dll");
    doors_close_fn close_doors = lobby ? (doors_close_fn)GetProcAddress(lobby, "mjolnir_forge_doors_close_for_edit") : NULL;
    if (close_doors && !close_doors(target)) {
        note("clear the doorway before editing its raised panel");
        return 0;
    }
    return 1;
}

static void act_one_action(uint8_t *tls, int player, const forge_action_t *a) {
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
    uint32_t held = *(uint32_t *)(state + EDITOR_HELD);
    uint32_t cursor = *(uint32_t *)(state + EDITOR_CURSOR);
    if (!object_data(tls, held)) held = 0xffffffffu;
    if (!object_data(tls, cursor)) cursor = 0xffffffffu;
    int editing = g_is_editing((uint32_t)player) != 0;
    if (cursor == 0xffffffffu && editing) cursor = soft_target(tls, player, (const float *)(state + EDITOR_POINT));
    uint32_t target = held != 0xffffffffu ? held : cursor;
    uint8_t *mv = (uint8_t *)g_mv_live();

    if (a->kind == FA_SET_PAD_PRESET) {
        if (a->i0 == FORGE_PAD_HYBRID || a->i0 == FORGE_PAD_REACH) {
            g_pad.preset = a->i0;
            note("controller %s", a->i0 == FORGE_PAD_REACH ? "reach classic" : "hybrid");
        }
        return;
    }
    if (a->kind == FA_SELECT_PALETTE) {
        if (a->i0 >= 0 && a->i0 < g_row_count) {
            g_selected = a->i0;
            if (a->i1) {
                if (editing) act(tls, player, CMD_PLACE);
                else note("not in the monitor");
            }
        }
        return;
    }
    if (a->kind == FA_SET_VARIANT_OPTION) {
        if (is_client(tls)) { note("only the host can change session Forge options"); return; }
        uint8_t *sv = active_sandbox_variant();
        uint8_t *opt_sv = options_sandbox_variant(tls);
        if (!sv && !opt_sv) { note("sandbox variant not active"); return; }
        int ok = 0;
        if (sv) ok |= forge_sandbox_tail_apply(sv + g_sim->sandbox_tail_offset, a->i0, a->i1);
        if (opt_sv && opt_sv != sv) ok |= forge_sandbox_tail_apply(opt_sv + g_sim->sandbox_tail_offset, a->i0, a->i1);
        if (ok) note("forge option updated");
        else note("invalid forge option value");
        return;
    }
    if (a->kind == FA_NEW_ROUND) {
        send(player, REQ_START_NEW_ROUND, NULL, 0);
        note("starting new round");
        return;
    }
    if (!editing) {
        note("not in the monitor");
        return;
    }

    switch (a->kind) {
    case FA_SET_PROPERTY: {
        uint8_t *props = g_carry.active ? g_carry.props : object_props(tls, mv, target);
        if (!props) {
            note(target == 0xffffffffu ? "nothing targeted" : "that object has no Forge properties");
            return;
        }
        if (a->field == FPROP_PHYSICS && !g_carry.active && !check_door_clear(tls, target)) return;
        __declspec(align(16)) uint8_t block[FORGE_PROPS_SIZE];
        memcpy(block, props, sizeof block);
        int ok = 1;
        char lname[64];
        switch (a->field) {
        case FPROP_TEAM:
            ok = forge_prop_set_team(block, a->i0);
            if (ok) note("team %s", forge_team_name_full(a->i0));
            break;
        case FPROP_LABEL: {
            int max_l = mv ? label_count(mv) : 0;
            if (a->i0 < -1 || a->i0 >= max_l) { ok = 0; break; }
            forge_prop_write_i16(block, FORGE_PROP_LABEL, (int16_t)a->i0);
            if (mv) label_name(mv, a->i0, lname, sizeof lname);
            else lname[0] = '\0';
            note("label %s", a->i0 < 0 ? "none" : lname[0] ? lname : "(unnamed)");
            break;
        }
        case FPROP_RESPAWN:
            if (a->i0 < 0 || a->i0 > 255) { ok = 0; break; }
            block[FORGE_PROP_RESPAWN] = (uint8_t)a->i0;
            note("respawn %d s", a->i0);
            break;
        case FPROP_ORDER:
            if (a->i0 < -128 || a->i0 > 127) { ok = 0; break; }
            block[FORGE_PROP_ORDER] = (uint8_t)(int8_t)a->i0;
            note("spawn order %d", a->i0);
            break;
        case FPROP_PHYSICS:
            if (a->i0 < 0 || a->i0 > 2) { ok = 0; break; }
            forge_prop_set_physics(block, a->i0);
            note("physics %s", forge_physics_name(a->i0));
            break;
        case FPROP_SYMMETRY:
            if (a->i0 < 0 || a->i0 > 2) { ok = 0; break; }
            forge_prop_set_symmetry(block, a->i0);
            note("symmetry %s", forge_symmetry_name(a->i0));
            break;
        case FPROP_PLACE_AT_START:
            forge_prop_set_place_at_start(block, a->i0 != 0);
            note("place at start %s", a->i0 ? "yes" : "no");
            break;
        case FPROP_GAME_SPECIFIC:
            forge_prop_set_game_specific(block, a->i0 != 0);
            note("game specific %s", a->i0 ? "yes" : "no");
            break;
        case FPROP_UNIQUE_SPAWN:
            forge_prop_set_unique_spawn(block, a->i0 != 0);
            note("unique spawn %s", a->i0 ? "yes" : "no");
            break;
        case FPROP_SHORTCUT:
            forge_prop_set_shortcut(block, a->i0 != 0);
            note("shortcut %s", a->i0 ? "yes" : "no");
            break;
        case FPROP_COLOR:
            ok = forge_prop_set_color(block, a->i0);
            if (ok) note(a->i0 < 0 ? "color default" : "color %d", a->i0);
            break;
        case FPROP_SPARE_CLIPS:
            ok = forge_prop_set_spare_clips(block, a->i0);
            if (ok) note("spare clips %d", a->i0);
            else note("spare clips needs a weapon");
            break;
        case FPROP_TP_CHANNEL:
            ok = forge_prop_set_teleporter_channel(block, a->i0);
            if (ok) note("channel %s", forge_channel_name((unsigned)a->i0));
            else note("channel needs a teleporter");
            break;
        case FPROP_TP_PASS_MASK:
            ok = forge_prop_set_teleporter_passability(block, a->i0);
            if (ok) note("teleporter passability updated");
            else note("passability needs a teleporter");
            break;
        case FPROP_TP_PASS_TOGGLE_BIT:
            ok = forge_prop_toggle_teleporter_pass_bit(block, a->i0);
            if (ok) note("teleporter passability updated");
            else note("passability needs a teleporter");
            break;
        case FPROP_LOCATION_NAME:
            ok = forge_prop_set_location_name(block, a->i0);
            if (ok) note(a->i0 < 0 ? "location none" : "location %d", a->i0);
            else note("location needs a named location area");
            break;
        default:
            ok = 0;
            break;
        }
        if (!ok) return;
        if (g_carry.active) memcpy(g_carry.props, block, sizeof block);
        else send_properties(player, target, block);
        break;
    }
    case FA_SET_SHAPE: {
        uint8_t *props = g_carry.active ? g_carry.props : object_props(tls, mv, target);
        if (!props) {
            note(target == 0xffffffffu ? "nothing targeted" : "that object has no Forge properties");
            return;
        }
        __declspec(align(16)) uint8_t block[FORGE_PROPS_SIZE];
        memcpy(block, props, sizeof block);
        if (!forge_prop_set_shape(block, a->i0, a->f[0], a->f[1], a->f[2], a->f[3])) {
            note("invalid shape");
            return;
        }
        if (g_carry.active) memcpy(g_carry.props, block, sizeof block);
        else send_properties(player, target, block);
        note("shape %s", forge_shape_name(a->i0));
        break;
    }
    case FA_SET_QUOTA: {
        if (!mv || target == 0xffffffffu || g_carry.active) {
            note("aim at or hold an object to edit its quota");
            return;
        }
        uint8_t *entry = object_entry(tls, mv, target);
        if (!entry) { note("that object has no quota entry"); return; }
        int flat = *(int16_t *)(entry + MV_ENTRY_PALETTE);
        if (flat < 0 || flat >= 256) { note("that object has no palette quota"); return; }
        uint32_t tag = tag_for_flat(flat);
        if (tag == 0xffffffffu) { note("quota tag not found"); return; }
        uint32_t pal = 0, ent = 0;
        int max_allowed = 0, price = 0;
        uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
        if (scenario && palette_of_flat(flat, &pal, &ent)) {
            uint8_t *pe = palette_entry(scenario, (int)pal, (int)ent);
            if (pe) {
                max_allowed = *(int32_t *)(pe + ENTRY_MAX_ALLOWED);
                price = *(int32_t *)(pe + ENTRY_PRICE);
            }
        }
        int old_max = mv[g_sim->mv_quotas + flat * 3 + 1];
        int placed = mv[g_sim->mv_quotas + flat * 3 + 2];
        int budget_total = *(int32_t *)(mv + g_sim->mv_budget);
        int budget_spent = *(int32_t *)(mv + g_sim->mv_budget + 4);
        uint8_t cmin = 0, cmax = 0;
        if (!forge_quota_edit_validate(placed, old_max, max_allowed, price, budget_spent, budget_total,
                                       a->i0, a->i1, &cmin, &cmax)) {
            note("quota refused: over map budget");
            return;
        }
        uint8_t p6[12];
        forge_pack_req6_quota(p6, tag, cmin, cmax);
        send(player, REQ_EDIT_QUOTA, p6, sizeof p6);
        note("quota min %u max %u", cmin, cmax);
        break;
    }
    case FA_SET_TRANSFORM:
    case FA_NUDGE_TRANSFORM:
    case FA_RESET_ROTATION: {
        if (!g_carry.active && target == 0xffffffffu) {
            note("nothing targeted");
            return;
        }
        if (!g_carry.active && !check_door_clear(tls, target)) return;
        float pos[3] = {0}, fwd[3] = {1, 0, 0}, left[3] = {0, 1, 0}, up[3] = {0, 0, 1};
        if (g_carry.active) {
            memcpy(pos, state + EDITOR_POINT, 12);
            forge_basis_from_euler(g_yaw, g_pitch, g_roll, fwd, left, up);
        } else if (held != 0xffffffffu) {
            memcpy(fwd, state + EDITOR_HOLD_AXES, 12);
            memcpy(left, state + EDITOR_HOLD_AXES + 12, 12);
            memcpy(up, state + EDITOR_HOLD_AXES + 24, 12);
            memcpy(pos, state + EDITOR_HOLD_POS, 12);
        } else {
            g_object_origin(cursor, pos);
            g_object_axes(cursor, fwd, up);
            forge_vec3_cross(up, fwd, left);
            forge_vec3_normalize(left);
        }
        const float deg = 0.01745329252f;
        if (a->kind == FA_RESET_ROTATION) {
            forge_basis_from_euler(0.0f, 0.0f, 0.0f, fwd, left, up);
            if (apply_target_transform(tls, player, held, cursor, pos, fwd, left, up))
                note("orientation reset");
        } else if (a->kind == FA_SET_TRANSFORM) {
            if (g_carry.active && !(a->i0 & 2)) {
                note("drop marker or move cursor to reposition");
                return;
            }
            if (a->i0 & 1) { pos[0] = a->f[0]; pos[1] = a->f[1]; pos[2] = a->f[2]; }
            if (a->i0 & 2) forge_basis_from_euler(a->f[3] * deg, a->f[4] * deg, a->f[5] * deg, fwd, left, up);
            if (apply_target_transform(tls, player, held, cursor, pos, fwd, left, up))
                note("coordinates updated");
        } else {
            int has_rot = fabsf(a->f[3]) > 1e-5f || fabsf(a->f[4]) > 1e-5f || fabsf(a->f[5]) > 1e-5f;
            if (g_carry.active && !has_rot) {
                note("drop marker or move cursor to reposition");
                return;
            }
            pos[0] += a->f[0]; pos[1] += a->f[1]; pos[2] += a->f[2];
            int local_mode = a->i0 >= 0 ? (a->i0 != 0) : (*(int32_t *)(state + EDITOR_AXES_MODE) != 0);
            if (fabsf(a->f[3]) > 1e-5f) forge_basis_rotate_axis(fwd, left, up, 2, a->f[3] * deg, local_mode);
            if (fabsf(a->f[4]) > 1e-5f) forge_basis_rotate_axis(fwd, left, up, 1, a->f[4] * deg, local_mode);
            if (fabsf(a->f[5]) > 1e-5f) forge_basis_rotate_axis(fwd, left, up, 0, a->f[5] * deg, local_mode);
            if (apply_target_transform(tls, player, held, cursor, pos, fwd, left, up))
                note("pose nudged");
        }
        break;
    }
    case FA_DROP_FIXED: {
        if (g_carry.active) {
            int me = player_handle(tls, player);
            __declspec(align(16)) uint8_t tmp[FORGE_PROPS_SIZE];
            memcpy(tmp, g_carry.props, sizeof tmp);
            // Match CU4 0x306d80: OR fixed (0x40) while preserving Phased (0x80).
            tmp[FORGE_PROP_FLAGS] = (uint8_t)(tmp[FORGE_PROP_FLAGS] | FORGE_FLAG_PHYSICS_FIXED);
            const char *why;
            uint32_t made = place_entry_3axis(me, g_carry.palette, g_carry.entry, g_carry.variant,
                                              (const float *)(state + EDITOR_POINT), g_yaw, g_pitch, g_roll,
                                              tmp, &why);
            if (made == 0xffffffffu) note("cannot drop %s: %s", g_carry.tag, why);
            else {
                g_carry.active = 0;
                g_pitch = 0.0f;
                g_roll = 0.0f;
                note("released fixed");
            }
        } else if (held != 0xffffffffu) {
            if (!check_door_clear(tls, held)) return;
            if (g_grid && !is_client(tls)) {
                g_pending_grid.active = 1;
                g_pending_grid.ticks = 0;
                g_pending_grid.object = held;
                g_pending_grid.entry = *(int16_t *)(object_data(tls, held) + OBJECT_MV_ENTRY);
                g_pending_grid.mv = mv;
                g_pending_grid.layout_id = g_layout_id;
                g_pending_grid.grid = g_grid;
            }
            uint8_t p4[5];
            forge_pack_req4_release(p4, held, 1);
            send(player, REQ_RELEASE, p4, sizeof p4);
            note("released fixed");
        } else {
            note("nothing held");
        }
        break;
    }
    case FA_SET_AXES_MODE: {
        int cur = *(int32_t *)(state + EDITOR_AXES_MODE) != 0;
        uint8_t next = (uint8_t)(a->i0 < 0 ? !cur : (a->i0 != 0));
        send(player, REQ_AXES_MODE, &next, 1);
        note("axes %s", next ? "local" : "global");
        break;
    }
    case FA_SET_MEGALO_TRIGGERS: {
        int cur = g[G_MEGALO_TRIGGERS] != 0;
        uint8_t next = (uint8_t)(a->i0 < 0 ? !cur : (a->i0 != 0));
        send(player, REQ_MEGALO_TRIGGERS, &next, 1);
        note("megalo scripts %s", next ? "on" : "off");
        break;
    }
    case FA_DELETE_ALL_TYPE: {
        if (!mv || target == 0xffffffffu || g_carry.active) {
            note("target an object first");
            return;
        }
        uint8_t *entry = object_entry(tls, mv, target);
        if (!entry) { note("that object is not in the map variant"); return; }
        int32_t flat = *(int16_t *)(entry + MV_ENTRY_PALETTE);
        int32_t variant = (int32_t)(int8_t)entry[MV_ENTRY_VARIANT];
        if (a->i0) {
            int32_t label = (int32_t)forge_prop_read_i16(entry + MV_ENTRY_PROPS, FORGE_PROP_LABEL);
            uint8_t p8[12];
            if (!forge_pack_req8_delete_type(p8, flat, variant, label)) {
                note("cannot bulk delete this object");
                return;
            }
            send(player, REQ_DELETE_ALL_TYPE, p8, sizeof p8);
        } else {
            // Request 8 matches exact label (-1 means unlabelled only), so to
            // delete all instances of (flat, variant) regardless of label, send
            // one Request 8 per distinct label present on matching entries.
            int saw_unlabelled = 0;
            uint64_t seen[4] = {0, 0, 0, 0};
            for (int i = 0; i < MV_ENTRIES; i++) {
                const uint8_t *e = mv + g_sim->mv_entry_table + (size_t)i * MV_ENTRY_STRIDE;
                if (!(e[0] & 1)) continue;
                if (*(const int16_t *)(e + MV_ENTRY_PALETTE) != flat) continue;
                if ((int32_t)(int8_t)e[MV_ENTRY_VARIANT] != variant) continue;
                int16_t lbl = forge_prop_read_i16(e + MV_ENTRY_PROPS, FORGE_PROP_LABEL);
                if (lbl < 0) saw_unlabelled = 1;
                else if (lbl < 256) seen[lbl >> 6] |= (1ull << (lbl & 63));
            }
            int sent = 0;
            uint8_t p8[12];
            if (saw_unlabelled && forge_pack_req8_delete_type(p8, flat, variant, -1)) {
                send(player, REQ_DELETE_ALL_TYPE, p8, sizeof p8);
                sent = 1;
            }
            for (int lbl = 0; lbl < 256; lbl++) {
                if ((seen[lbl >> 6] & (1ull << (lbl & 63))) &&
                    forge_pack_req8_delete_type(p8, flat, variant, lbl)) {
                    send(player, REQ_DELETE_ALL_TYPE, p8, sizeof p8);
                    sent = 1;
                }
            }
            if (!sent) {
                note("cannot bulk delete this object");
                return;
            }
        }
        note("deleted all of type");
        break;
    }
    case FA_DELETE_ALL_PALETTE: {
        uint32_t sid = 0;
        if (a->i0 >= 0) {
            uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
            int palettes = scenario ? *(int32_t *)(scenario + g_sim->scenario_palettes) : 0;
            if (a->i0 < palettes && a->i0 < MAX_PALETTES) {
                uint8_t *pal = block_element(*(uint32_t *)(scenario + g_sim->scenario_palettes + 4), a->i0, PALETTE_DWORDS);
                if (pal && !(*(uint16_t *)(pal + PALETTE_FLAGS) & 1u)) sid = *(uint32_t *)(pal + PALETTE_NAME_SID);
            }
        } else if (g_selected >= 0 && g_selected < g_row_count) {
            sid = g_rows[g_selected].palette_sid;
        }
        uint8_t p9[4];
        if (!forge_pack_req9_delete_palette(p9, sid)) {
            note("no visible palette category selected");
            return;
        }
        send(player, REQ_DELETE_ALL_PALETTE, p9, sizeof p9);
        note("deleted all in category");
        break;
    }
    default:
        break;
    }
}

static void act_queue(uint8_t *tls, int player) {
    uint64_t now = GetTickCount64();
    for (int step = 0; step < FORGE_ACTION_QUEUE_CAP; step++) {
        forge_action_t action;
        EnterCriticalSection(&g_lock);
        int have = forge_action_queue_pop(&g_actions, now, FORGE_ACTION_MAX_AGE_MS, &action);
        LeaveCriticalSection(&g_lock);
        if (!have) break;
        act_one_action(tls, player, &action);
        if (action.kind == FA_SET_QUOTA || action.kind == FA_DELETE_ALL_TYPE ||
            action.kind == FA_DELETE_ALL_PALETTE || action.kind == FA_NEW_ROUND) {
            g_rescan = 0;
        }
        // State-mutating async requests (Request 5 properties/shape, Request 11
        // transform) are queued into CU4's local event queue and applied after
        // this tick: stop at 1 per tick so back-to-back calls never read stale
        // properties or pose before the prior request applies.
        if (action.kind == FA_SET_PROPERTY || action.kind == FA_SET_SHAPE ||
            action.kind == FA_SET_TRANSFORM || action.kind == FA_NUDGE_TRANSFORM ||
            action.kind == FA_RESET_ROTATION) {
            break;
        }
    }
}

static void refresh_labels(const uint8_t *mv) {
    static char tmp[256][64];
    int count = mv ? label_count(mv) : 0;
    for (int i = 0; i < count; i++) label_name(mv, i, tmp[i], sizeof tmp[i]);
    if (count != g_label_count || (count > 0 && memcmp(tmp, g_labels, (size_t)count * 64) != 0)) {
        EnterCriticalSection(&g_lock);
        g_label_count = count;
        if (count > 0) memcpy(g_labels, tmp, (size_t)count * 64);
        g_labels_version++;
        LeaveCriticalSection(&g_lock);
    }
}

static void poll_gamepad(uint8_t *tls, int player) {
    uint64_t now = GetTickCount64();
    const float sim_dt = 1.0f / 60.0f;
    if (player < 0) {
        InterlockedExchange(&g_pad_rotating, 0);
        ri_set_lock(0, now);
        return;
    }
    if (InterlockedExchange(&g_kbm_notify, 0)) g_pad.input_mode = FORGE_INPUT_KBM;
    g_pad.preset = (int)g_pad_preset;
    uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
    uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
    int editing = g_is_editing((uint32_t)player) != 0;
    uint32_t held = *(uint32_t *)(state + EDITOR_HELD);
    uint32_t cursor = *(uint32_t *)(state + EDITOR_CURSOR);
    if (!object_data(tls, held)) held = 0xffffffffu;
    if (!object_data(tls, cursor)) cursor = 0xffffffffu;
    if (cursor == 0xffffffffu && editing && held == 0xffffffffu && !g_carry.active)
        cursor = soft_target(tls, player, (const float *)(state + EDITOR_POINT));
    int holding = editing && (held != 0xffffffffu || g_carry.active);
    int aiming = editing && !holding && (cursor != 0xffffffffu);
    uint64_t cap_hb = (uint64_t)InterlockedCompareExchange64(&g_ui_capture_ms, 0, 0);
    int ui_cap = g_ui_capture && (now <= cap_hb || (now - cap_hb) < RI_DEADMAN_MS);
    if (!ui_cap && g_ui_capture) InterlockedExchange(&g_ui_capture, 0);

    forge_pad_raw_t raw;
    xinput_read(&raw);
    forge_pad_out_t out;
    forge_gamepad_step(&g_pad, &raw, now, sim_dt, editing, holding, aiming, ui_cap, &out);

    InterlockedExchange(&g_pad_rotating, out.lock_camera ? 1 : 0);
    ri_set_lock(ui_cap || out.lock_camera, now);

    if (out.ui_event_count > 0) {
        EnterCriticalSection(&g_lock);
        for (int i = 0; i < out.ui_event_count; i++) forge_ui_ring_push(&g_ui_ring, out.ui_events[i]);
        LeaveCriticalSection(&g_lock);
    }

    LONG cmds = 0;
    if (out.commands & FGC_TOGGLE_MONITOR) cmds |= CMD_TOGGLE;
    if (out.commands & FGC_GRAB) cmds |= CMD_GRAB;
    if (out.commands & FGC_DELETE) cmds |= CMD_DELETE;
    if (out.commands & FGC_DUPLICATE) cmds |= CMD_DUPLICATE;
    if (out.commands & FGC_PHYSICS) cmds |= CMD_PHYSICS;
    if (out.commands & FGC_GRID) cmds |= CMD_GRID;
    if (out.commands & FGC_ROTATION_SNAP) cmds |= CMD_ROTATION_SNAP;
    if (out.commands & FGC_ROTATE_LEFT) cmds |= CMD_ROTATE_LEFT;
    if (out.commands & FGC_ROTATE_RIGHT) cmds |= CMD_ROTATE_RIGHT;
    if (cmds) act(tls, player, cmds);

    if (out.commands & FGC_DROP_FIXED) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_DROP_FIXED;
        act_one_action(tls, player, &a);
    }
    if (out.commands & FGC_RESET_ROTATION) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_RESET_ROTATION;
        act_one_action(tls, player, &a);
    }
    if (out.commands & FGC_TOGGLE_AXES) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SET_AXES_MODE;
        a.i0 = -1;
        act_one_action(tls, player, &a);
    }
    int releasing = (out.commands & (FGC_GRAB | FGC_DROP_FIXED | FGC_DELETE)) != 0;
    if (holding && !releasing && fabsf(out.dist_delta) > 1e-4f) {
        float *distance = (float *)(state + EDITOR_DISTANCE);
        float d = (*distance < DISTANCE_MIN ? DISTANCE_MIN : *distance) + out.dist_delta;
        *distance = d < DISTANCE_MIN ? DISTANCE_MIN : d > DISTANCE_MAX ? DISTANCE_MAX : d;
    }
    if (out.has_analog_rot && !releasing &&
        (fabsf(out.dyaw_deg) > 1e-4f || fabsf(out.dpitch_deg) > 1e-4f || fabsf(out.droll_deg) > 1e-4f)) {
        float pos[3] = {0}, fwd[3] = {1, 0, 0}, left[3] = {0, 1, 0}, up[3] = {0, 0, 1};
        if (g_carry.active) {
            memcpy(pos, state + EDITOR_POINT, 12);
            forge_basis_from_euler(g_yaw, g_pitch, g_roll, fwd, left, up);
        } else if (held != 0xffffffffu) {
            memcpy(fwd, state + EDITOR_HOLD_AXES, 12);
            memcpy(left, state + EDITOR_HOLD_AXES + 12, 12);
            memcpy(up, state + EDITOR_HOLD_AXES + 24, 12);
            memcpy(pos, state + EDITOR_HOLD_POS, 12);
        }
        const float deg = 0.01745329252f;
        int local_mode = *(int32_t *)(state + EDITOR_AXES_MODE) != 0;
        if (fabsf(out.dyaw_deg) > 1e-4f) forge_basis_rotate_axis(fwd, left, up, 2, out.dyaw_deg * deg, local_mode);
        if (fabsf(out.dpitch_deg) > 1e-4f) forge_basis_rotate_axis(fwd, left, up, 1, out.dpitch_deg * deg, local_mode);
        if (fabsf(out.droll_deg) > 1e-4f) forge_basis_rotate_axis(fwd, left, up, 0, out.droll_deg * deg, local_mode);
        if (g_carry.active || check_door_clear(tls, held))
            apply_target_transform(tls, player, held, cursor, pos, fwd, left, up);
    }
}

static void snapshot(uint8_t *tls, int player) {
    snapshot_t s;
    memset(&s, 0, sizeof s);
    s.player = player;
    s.held = s.cursor = 0xffffffffu;
    s.is_client = is_client(tls);
    s.color = -1;
    s.location_name = -1;
    s.target_flat = -1;
    s.target_variant = -1;
    if (player >= 0) {
        uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
        uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
        s.editing = g_is_editing((uint32_t)player) != 0;
        s.axes_mode = *(int32_t *)(state + EDITOR_AXES_MODE) != 0;
        s.megalo_triggers = g[G_MEGALO_TRIGGERS] != 0;
        s.settling_count = *(int32_t *)(g + G_SETTLING_COUNT);
        s.held = *(uint32_t *)(state + EDITOR_HELD);
        s.cursor = *(uint32_t *)(state + EDITOR_CURSOR);
        if (!object_data(tls, s.held)) s.held = 0xffffffffu;
        if (!object_data(tls, s.cursor)) s.cursor = 0xffffffffu;
        if (s.cursor == 0xffffffffu && s.editing && s.held == 0xffffffffu && !g_carry.active)
            s.cursor = soft_target(tls, player, (const float *)(state + EDITOR_POINT));
        s.distance = *(float *)(state + EDITOR_DISTANCE);
        object_tag_name(tls, s.held, s.held_tag, sizeof s.held_tag, s.held_group);
        object_tag_name(tls, s.cursor, s.cursor_tag, sizeof s.cursor_tag, s.cursor_group);
        uint8_t *held_object = object_data(tls, s.held), *cursor_object = object_data(tls, s.cursor);
        if (held_object) pack_tag_path(*(uint32_t *)held_object, s.held_path, sizeof s.held_path);
        if (cursor_object) pack_tag_path(*(uint32_t *)cursor_object, s.cursor_path, sizeof s.cursor_path);
        uint8_t *mv = (uint8_t *)g_mv_live();
        if (mv) {
            s.budget = *(int32_t *)(mv + g_sim->mv_budget);
            s.spent = *(int32_t *)(mv + g_sim->mv_budget + 4);
            refresh_labels(mv);
            s.label_count = g_label_count;
            s.labels_version = g_labels_version;
        }
        uint32_t target = s.held != 0xffffffffu ? s.held : s.cursor;
        uint8_t *entry = object_entry(tls, mv, target);
        uint8_t *props = entry ? entry + MV_ENTRY_PROPS : NULL;
        if (g_carry.active) {
            s.held = HELD_CARRIED;
            strncpy_s(s.held_tag, sizeof s.held_tag, g_carry.tag, _TRUNCATE);
            memcpy(s.held_group, g_carry.group, sizeof s.held_group);
            uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
            uint32_t tag = scenario ? entry_variant_tag(palette_entry(scenario, (int)g_carry.palette, (int)g_carry.entry), (int)g_carry.variant) : 0xffffffffu;
            pack_tag_path(tag, s.held_path, sizeof s.held_path);
            props = g_carry.props;
            s.has_pose = 1;
            memcpy(s.target_pos, state + EDITOR_POINT, 12);
            s.target_euler[0] = g_yaw * 57.29578f;
            s.target_euler[1] = g_pitch * 57.29578f;
            s.target_euler[2] = g_roll * 57.29578f;
        } else if (target != 0xffffffffu) {
            float fwd[3], up[3];
            s.has_pose = 1;
            if (s.held != 0xffffffffu) {
                memcpy(s.target_pos, state + EDITOR_HOLD_POS, 12);
                memcpy(fwd, state + EDITOR_HOLD_AXES, 12);
                memcpy(up, state + EDITOR_HOLD_AXES + 24, 12);
            } else {
                g_object_origin(target, s.target_pos);
                g_object_axes(target, fwd, up);
            }
            float y = 0, p = 0, r = 0;
            forge_euler_from_basis(fwd, up, &y, &p, &r);
            s.target_euler[0] = y * 57.29578f;
            s.target_euler[1] = p * 57.29578f;
            s.target_euler[2] = r * 57.29578f;
        }
        if (entry && !g_carry.active && mv) {
            int flat = *(int16_t *)(entry + MV_ENTRY_PALETTE);
            s.target_flat = flat;
            s.target_variant = (int)(int8_t)entry[MV_ENTRY_VARIANT];
            if (flat >= 0 && flat < 256) {
                s.target_quota_min = mv[g_sim->mv_quotas + flat * 3 + 0];
                s.target_quota_max = mv[g_sim->mv_quotas + flat * 3 + 1];
                s.target_quota_placed = mv[g_sim->mv_quotas + flat * 3 + 2];
                uint32_t pal = 0, ent = 0;
                uint8_t *scenario = *(uint8_t **)(g_base + g_sim->rva_scenario);
                if (scenario && palette_of_flat(flat, &pal, &ent)) {
                    uint8_t *pe = palette_entry(scenario, (int)pal, (int)ent);
                    if (pe) {
                        s.target_quota_limit = *(int32_t *)(pe + ENTRY_MAX_ALLOWED);
                        s.target_price = *(int32_t *)(pe + ENTRY_PRICE);
                    }
                }
            }
        }
        if (props) {
            s.props = 1;
            s.team = (int)(int8_t)props[PROPS_TEAM];
            s.order = (int8_t)props[PROPS_ORDER];
            s.respawn = props[PROPS_RESPAWN];
            s.mp_type = props[PROPS_TYPE];
            s.physics = forge_physics_mode(props);
            s.symmetry = forge_prop_symmetry(props);
            s.place_at_start = forge_prop_place_at_start(props);
            s.game_specific = forge_prop_game_specific(props);
            s.unique_spawn = forge_prop_unique_spawn(props);
            s.shortcut = forge_prop_shortcut(props);
            s.color = forge_prop_color(props);
            s.shape_type = props[FORGE_PROP_SHAPE_TYPE];
            s.shape_w = forge_prop_read_f32(props, FORGE_PROP_SHAPE_WIDTH);
            s.shape_l = forge_prop_read_f32(props, FORGE_PROP_SHAPE_LENGTH);
            s.shape_top = forge_prop_read_f32(props, FORGE_PROP_SHAPE_TOP);
            s.shape_bot = forge_prop_read_f32(props, FORGE_PROP_SHAPE_BOTTOM);
            s.channel = props[FORGE_PROP_EXTRA0];
            s.spare_clips = s.mp_type == 1 ? (int)props[FORGE_PROP_EXTRA0] : 0;
            s.tp_pass = (s.mp_type >= 12 && s.mp_type <= 14) ? (int)(props[FORGE_PROP_EXTRA1] & FORGE_TP_PASSABILITY_MASK) : 0;
            s.location_name = forge_prop_location_name(props);
            s.label = forge_prop_read_i16(props, FORGE_PROP_LABEL);
            label_name(mv, s.label, s.label_name, sizeof s.label_name);
            memcpy(s.raw, props, PROPS_SIZE);
        }
        uint8_t *sv = active_sandbox_variant();
        if (!sv) sv = options_sandbox_variant(tls);
        if (sv) {
            const uint8_t *tail = sv + g_sim->sandbox_tail_offset;
            s.var_valid = 1;
            s.var_open_voice = (tail[FORGE_SANDBOX_TAIL_FLAGS] & 1u) != 0;
            s.var_requires_all = (tail[FORGE_SANDBOX_TAIL_FLAGS] & 2u) != 0;
            s.var_edit_mode = tail[FORGE_SANDBOX_TAIL_EDIT_MODE];
            uint16_t rt = 0;
            memcpy(&rt, tail + FORGE_SANDBOX_TAIL_RESPAWN, sizeof rt);
            s.var_respawn = rt;
            uint8_t dr = tail[FORGE_TRAIT_DAMAGE_RESISTANCE];
            s.var_editor_invuln = dr == 12 ? 2 : dr == 4 ? 1 : 0;
            s.var_editor_speed = tail[FORGE_TRAIT_MOVEMENT_SPEED];
            s.var_editor_radar = tail[FORGE_TRAIT_RADAR_STATE];
        }
    }
    EnterCriticalSection(&g_lock);
    s.tick = g_snap.tick + 1;
    memcpy(s.last, g_last, sizeof s.last);
    s.last_id = g_last_id;
    s.selected = g_selected;
    s.grid_m = FORGE_GRID_METRES[g_grid];
    s.rotation_snap = FORGE_ROTATION_DEGREES[g_rotation_snap];
    s.lifted = g_lifted;
    s.phased = g_phased;
    s.input_mode = g_pad.input_mode;
    s.pad_preset = (int)g_pad_preset;
    s.pad_connected = g_pad.connected;
    s.rotating = (int)g_pad_rotating;
    memcpy(s.aim, g_aim, sizeof s.aim);
    s.rows_version = g_rows_version;
    g_snap = s;
    LeaveCriticalSection(&g_lock);
}

static void hooked_tick(void *self, void *a, void *b, void *c) {
    g_original_tick(self, a, b, c);
    uint8_t *tls = tls_block();
    if (!tls) return;
    int player = local_player(tls);
    finish_grid_drop(tls, player);
    if (g_rescan == 0) {
        read_palettes();
        g_rescan = RESCAN_TICKS;
    }
    g_rescan--;
    LONG commands = InterlockedExchange(&g_commands, 0);
    if (commands) {
        uint64_t now_cmd = GetTickCount64();
        uint64_t cmd_at = (uint64_t)InterlockedCompareExchange64(&g_command_at, 0, 0);
        if (now_cmd > cmd_at && (now_cmd - cmd_at) > COMMAND_MAX_AGE_MS) commands = 0;
    }
    commands |= InterlockedExchange(&g_deferred, 0);
    if (commands && player >= 0) act(tls, player, commands);
    if (player >= 0) act_queue(tls, player);
    poll_gamepad(tls, player);
    if (player >= 0 && !is_client(tls) && g_is_editing((uint32_t)player)) {
        uint8_t *g = *(uint8_t **)(tls + TLS_ENGINE_GLOBALS);
        uint8_t *state = g + G_EDITOR_STATE + (size_t)player * EDITOR_STRIDE;
        if (*(uint32_t *)(state + EDITOR_SNAP) != g_rotation_snap) {
            uint8_t index = (uint8_t)g_rotation_snap;
            send(player, REQ_ROTATION_SNAP, &index, 1);
        }
    }
    snapshot(tls, player);
}

// ---- Installation ---------------------------------------------------------------

static int install_locked(void) {
    if (g_installed) return 1;
    HMODULE sim = GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) {
        set_status("waiting: the simulation DLL loads with the first game");
        return 0;
    }
    uint8_t *base = (uint8_t *)sim;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    uint32_t stamp = nt->FileHeader.TimeDateStamp;
    const sim_profile_t *sim_prof = find_sim_profile(stamp);
    if (!sim_prof) {
        set_status("error: simulation DLL timestamp 0x%08x unsupported: the offsets need re-deriving (docs/re/forge_engine.md)",
                   stamp);
        return 0;
    }
    void **vtable = (void **)(base + sim_prof->rva_sandbox_vtable);
    if (vtable[0] != (void *)(base + sim_prof->rva_slot_index)) {
        set_status("error: the sandbox engine's vtable is not at +0x%x", sim_prof->rva_sandbox_vtable);
        return 0;
    }
    void **slot = &vtable[sim_prof->slot_tick];
    if (*slot != (void *)(base + sim_prof->rva_slot_tick) && *slot != (void *)hooked_tick) {
        set_status("error: sandbox slot %u is %p, expected +0x%x", sim_prof->slot_tick, *slot, sim_prof->rva_slot_tick);
        return 0;
    }
    IMAGE_DATA_DIRECTORY dir_tls = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
    if (!dir_tls.VirtualAddress) {
        set_status("error: the simulation DLL has no TLS directory");
        return 0;
    }
    g_sim = sim_prof;
    g_tls_index = *(unsigned *)(uintptr_t)((IMAGE_TLS_DIRECTORY64 *)(base + dir_tls.VirtualAddress))->AddressOfIndex;
    g_base = base;
    g_send = (send_fn)(base + sim_prof->rva_send_request);
    g_is_editing = (is_editing_fn)(base + sim_prof->rva_is_editing);
    g_place_check = (place_check_fn)(base + sim_prof->rva_place_check);
    g_can_create = (can_create_fn)(base + sim_prof->rva_can_create);
    g_original_tick = (tick_fn)(base + sim_prof->rva_slot_tick);
    g_mv_live = (mv_live_fn)(base + sim_prof->rva_mv_live);
    g_mv_encode = (mv_encode_fn)(base + sim_prof->rva_mv_encode);
    g_mv_decode = (mv_decode_fn)(base + sim_prof->rva_mv_decode);
    g_mv_copy = (mv_copy_fn)(base + sim_prof->rva_mv_copy);
    g_mv_from_scenario = (mv_build_fn)(base + sim_prof->rva_mv_from_scenario);
    g_mv_create_all = (mv_build_fn)(base + sim_prof->rva_mv_create_all);
    g_mv_budget = (mv_build_fn)(base + sim_prof->rva_mv_budget);
    g_mv_delete_all = (mv_void_fn)(base + sim_prof->rva_mv_delete_all);
    g_mv_entry_dirty = (mv_entry_fn)(base + sim_prof->rva_mv_entry_dirty);
    g_apply_properties = (apply_properties_fn)(base + sim_prof->rva_apply_properties);
    g_mv_add_entry = (mv_add_entry_fn)(base + sim_prof->rva_mv_add_entry);
    g_object_origin = (object_origin_fn)(base + sim_prof->rva_object_origin);
    g_unit_view_origin = (object_origin_fn)(base + sim_prof->rva_unit_view_origin);
    g_object_axes = (object_axes_fn)(base + sim_prof->rva_object_axes);
    g_object_pre_move = (object_pre_move_fn)(base + sim_prof->rva_object_pre_move);
    g_object_set_pose = (object_set_pose_fn)(base + sim_prof->rva_object_set_pose);
    g_object_modified = (object_modified_fn)(base + sim_prof->rva_object_modified);
    g_mv_create = (mv_create_fn)(base + sim_prof->rva_mv_create);
    g_mv_flat = (mv_flat_fn)(base + sim_prof->rva_mv_flat_index);
    g_mv_quota_add = (mv_quota_fn)(base + sim_prof->rva_mv_quota_add);
    // Saved layouts at game start: new-map's build goes through layout_new_map.
    // Optional: Forge itself works without it.
    static uint8_t *stub;
    if (!stub) stub = alloc_near(base);
    g_start_hook = stub && hook_call(base + sim_prof->rva_new_map_build, base + sim_prof->rva_mv_from_scenario, (void *)layout_new_map, stub);
    if (*slot != (void *)hooked_tick) {
        DWORD old;
        if (!VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &old)) {
            set_status("error: VirtualProtect failed (%lu)", GetLastError());
            return 0;
        }
        InterlockedExchangePointer(slot, (void *)hooked_tick);
        VirtualProtect(slot, sizeof(void *), old, &old);
    }
    g_installed = 1;
    set_status("ok profile=%s base=%p layouts=%s", sim_prof->label, (void *)base, g_start_hook ? "on" : "off (new-map call not as expected)");
    return 1;
}

static int install(void) {
    if (g_installed) return 1;
    EnterCriticalSection(&g_install_lock);
    int ok = install_locked();
    LeaveCriticalSection(&g_install_lock);
    return ok;
}

// ---- Exports, called from Lua through package.loadlib ------------------------------
//
// Each takes Lua's `lua_State*` and ignores it, returning 0 results. A
// command is acted on at the next simulation tick of a Forge game.

static int command(LONG bit) {
    if (!g_installed && !install()) return 0;
    InterlockedExchange(&g_kbm_notify, 1);
    InterlockedExchange64(&g_command_at, (LONG64)GetTickCount64());
    InterlockedOr(&g_commands, bit);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_open(void *L) {
    (void)L;
    install();
    return 0;
}

// Lobby must not animate transient MV poses beside an older Forge serializer.
__declspec(dllexport) int mjolnir_forge_utility_api_v1(void) { return 1; }
__declspec(dllexport) int mjolnir_forge_toggle(void *L) { (void)L; return command(CMD_TOGGLE); }
__declspec(dllexport) int mjolnir_forge_grab(void *L) { (void)L; return command(CMD_GRAB); }
__declspec(dllexport) int mjolnir_forge_delete(void *L) { (void)L; return command(CMD_DELETE); }
__declspec(dllexport) int mjolnir_forge_duplicate(void *L) { (void)L; return command(CMD_DUPLICATE); }
__declspec(dllexport) int mjolnir_forge_nearer(void *L) { (void)L; return command(CMD_NEARER); }
__declspec(dllexport) int mjolnir_forge_farther(void *L) { (void)L; return command(CMD_FARTHER); }
__declspec(dllexport) int mjolnir_forge_place(void *L) { (void)L; return command(CMD_PLACE); }
__declspec(dllexport) int mjolnir_forge_next_item(void *L) { (void)L; return command(CMD_NEXT_ITEM); }
__declspec(dllexport) int mjolnir_forge_prev_item(void *L) { (void)L; return command(CMD_PREV_ITEM); }
__declspec(dllexport) int mjolnir_forge_next_category(void *L) { (void)L; return command(CMD_NEXT_CATEGORY); }
__declspec(dllexport) int mjolnir_forge_prev_category(void *L) { (void)L; return command(CMD_PREV_CATEGORY); }
__declspec(dllexport) int mjolnir_forge_save(void *L) { (void)L; return command(CMD_SAVE); }
__declspec(dllexport) int mjolnir_forge_load(void *L) { (void)L; return command(CMD_LOAD); }
__declspec(dllexport) int mjolnir_forge_revert(void *L) {
    lc_frame f;
    if (lc_begin(&f, L)) {
        int confirmed = lc_top(&f) >= 1 && lc_take_bool(&f, 1);
        lc_end(&f);
        if (confirmed) return command(CMD_REVERT_CONFIRMED);
    }
    return command(CMD_REVERT);
}
__declspec(dllexport) int mjolnir_forge_team(void *L) { (void)L; return command(CMD_TEAM); }
__declspec(dllexport) int mjolnir_forge_label(void *L) { (void)L; return command(CMD_LABEL); }
__declspec(dllexport) int mjolnir_forge_respawn(void *L) { (void)L; return command(CMD_RESPAWN); }
__declspec(dllexport) int mjolnir_forge_order(void *L) { (void)L; return command(CMD_ORDER); }
__declspec(dllexport) int mjolnir_forge_channel(void *L) { (void)L; return command(CMD_CHANNEL); }
__declspec(dllexport) int mjolnir_forge_rotate_left(void *L) { (void)L; return command(CMD_ROTATE_LEFT); }
__declspec(dllexport) int mjolnir_forge_rotate_right(void *L) { (void)L; return command(CMD_ROTATE_RIGHT); }
__declspec(dllexport) int mjolnir_forge_physics(void *L) { (void)L; return command(CMD_PHYSICS); }
__declspec(dllexport) int mjolnir_forge_grid(void *L) { (void)L; return command(CMD_GRID); }
__declspec(dllexport) int mjolnir_forge_rotation_snap(void *L) { (void)L; return command(CMD_ROTATION_SNAP); }

// ---- Extended parameterized exports (lua_channel.h) --------------------------------
static void enqueue_action(const forge_action_t *src) {
    if (!g_installed && !install()) return;
    forge_action_t item = *src;
    item.queued_ms = GetTickCount64();
    EnterCriticalSection(&g_lock);
    forge_action_queue_push(&g_actions, &item);
    LeaveCriticalSection(&g_lock);
}

static int prop_field_by_name(const char *name) {
    if (!strcmp(name, "team")) return FPROP_TEAM;
    if (!strcmp(name, "label")) return FPROP_LABEL;
    if (!strcmp(name, "respawn")) return FPROP_RESPAWN;
    if (!strcmp(name, "order")) return FPROP_ORDER;
    if (!strcmp(name, "physics")) return FPROP_PHYSICS;
    if (!strcmp(name, "symmetry")) return FPROP_SYMMETRY;
    if (!strcmp(name, "place_at_start")) return FPROP_PLACE_AT_START;
    if (!strcmp(name, "game_specific")) return FPROP_GAME_SPECIFIC;
    if (!strcmp(name, "unique_spawn")) return FPROP_UNIQUE_SPAWN;
    if (!strcmp(name, "shortcut")) return FPROP_SHORTCUT;
    if (!strcmp(name, "color")) return FPROP_COLOR;
    if (!strcmp(name, "spare_clips")) return FPROP_SPARE_CLIPS;
    if (!strcmp(name, "channel")) return FPROP_TP_CHANNEL;
    if (!strcmp(name, "tp_pass_mask")) return FPROP_TP_PASS_MASK;
    if (!strcmp(name, "tp_pass_toggle")) return FPROP_TP_PASS_TOGGLE_BIT;
    if (!strcmp(name, "location")) return FPROP_LOCATION_NAME;
    return 0;
}

static int variant_option_by_name(const char *name) {
    if (!strcmp(name, "edit_mode")) return FVAR_EDIT_MODE;
    if (!strcmp(name, "respawn_time")) return FVAR_RESPAWN_TIME;
    if (!strcmp(name, "open_voice")) return FVAR_OPEN_VOICE;
    if (!strcmp(name, "requires_all")) return FVAR_REQUIRES_ALL;
    if (!strcmp(name, "editor_invuln")) return FVAR_EDITOR_INVULNERABLE;
    if (!strcmp(name, "editor_speed")) return FVAR_EDITOR_SPEED;
    if (!strcmp(name, "editor_radar")) return FVAR_EDITOR_RADAR;
    return 0;
}

__declspec(dllexport) int mjolnir_forge_api_v2(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    lc_push_integer(&f, 2);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_set_property(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char name[64];
    int has_name = lc_take_string(&f, 1, name, sizeof name, NULL);
    long long val = lc_take_integer(&f, 1, 0);
    int field = has_name ? prop_field_by_name(name) : 0;
    if (field) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SET_PROPERTY;
        a.field = (uint16_t)field;
        a.i0 = (int32_t)val;
        enqueue_action(&a);
    }
    lc_push_bool(&f, field != 0);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_set_shape(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long ty = lc_take_integer(&f, 1, 0);
    double w = lc_take_number(&f, 1, 0.0);
    double l = lc_take_number(&f, 1, 0.0);
    double top = lc_take_number(&f, 1, 0.0);
    double bot = lc_take_number(&f, 1, 0.0);
    int ok = ty >= 0 && ty <= 3;
    if (ok) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SET_SHAPE;
        a.i0 = (int32_t)ty;
        a.f[0] = (float)w;
        a.f[1] = (float)l;
        a.f[2] = (float)top;
        a.f[3] = (float)bot;
        enqueue_action(&a);
    }
    lc_push_bool(&f, ok);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_set_quota(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long mn = lc_take_integer(&f, 1, 0);
    long long mx = lc_take_integer(&f, 1, 0);
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_SET_QUOTA;
    a.i0 = (int32_t)mn;
    a.i1 = (int32_t)mx;
    enqueue_action(&a);
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_set_transform(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    double x = lc_take_number(&f, 1, 0.0);
    double y = lc_take_number(&f, 1, 0.0);
    double z = lc_take_number(&f, 1, 0.0);
    double yaw = lc_take_number(&f, 1, 0.0);
    double pitch = lc_take_number(&f, 1, 0.0);
    double roll = lc_take_number(&f, 1, 0.0);
    long long mask = lc_take_integer(&f, 1, 3);
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_SET_TRANSFORM;
    a.i0 = (int32_t)mask;
    a.f[0] = (float)x;
    a.f[1] = (float)y;
    a.f[2] = (float)z;
    a.f[3] = (float)yaw;
    a.f[4] = (float)pitch;
    a.f[5] = (float)roll;
    enqueue_action(&a);
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_nudge_transform(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    double dx = lc_take_number(&f, 1, 0.0);
    double dy = lc_take_number(&f, 1, 0.0);
    double dz = lc_take_number(&f, 1, 0.0);
    double dyaw = lc_take_number(&f, 1, 0.0);
    double dpitch = lc_take_number(&f, 1, 0.0);
    double droll = lc_take_number(&f, 1, 0.0);
    long long local_axes = lc_take_integer(&f, 1, -1);
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_NUDGE_TRANSFORM;
    a.i0 = (int32_t)local_axes;
    a.f[0] = (float)dx;
    a.f[1] = (float)dy;
    a.f[2] = (float)dz;
    a.f[3] = (float)dyaw;
    a.f[4] = (float)dpitch;
    a.f[5] = (float)droll;
    enqueue_action(&a);
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_reset_rotation(void *L) {
    (void)L;
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_RESET_ROTATION;
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_drop_fixed(void *L) {
    (void)L;
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_DROP_FIXED;
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_axes_mode(void *L) {
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_SET_AXES_MODE;
    a.i0 = -1;
    lc_frame f;
    if (lc_begin(&f, L)) {
        if (lc_top(&f) >= 1) a.i0 = (int32_t)lc_take_integer(&f, 1, -1);
        lc_end(&f);
    }
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_megalo_triggers(void *L) {
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_SET_MEGALO_TRIGGERS;
    a.i0 = -1;
    lc_frame f;
    if (lc_begin(&f, L)) {
        if (lc_top(&f) >= 1) a.i0 = (int32_t)lc_take_integer(&f, 1, -1);
        lc_end(&f);
    }
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_new_round(void *L) {
    (void)L;
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_NEW_ROUND;
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_delete_all_type(void *L) {
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_DELETE_ALL_TYPE;
    a.i0 = 1;
    lc_frame f;
    if (lc_begin(&f, L)) {
        if (lc_top(&f) >= 1) a.i0 = lc_take_bool(&f, 1);
        lc_end(&f);
    }
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_delete_all_palette(void *L) {
    forge_action_t a;
    memset(&a, 0, sizeof a);
    a.kind = FA_DELETE_ALL_PALETTE;
    a.i0 = -1;
    lc_frame f;
    if (lc_begin(&f, L)) {
        if (lc_top(&f) >= 1) a.i0 = (int32_t)lc_take_integer(&f, 1, -1);
        lc_end(&f);
    }
    enqueue_action(&a);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_set_variant(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char name[64];
    int has_name = lc_take_string(&f, 1, name, sizeof name, NULL);
    long long val = lc_take_integer(&f, 1, 0);
    int opt = has_name ? variant_option_by_name(name) : 0;
    if (opt) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SET_VARIANT_OPTION;
        a.i0 = opt;
        a.i1 = (int32_t)val;
        enqueue_action(&a);
    }
    lc_push_bool(&f, opt != 0);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_select_palette(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long idx = lc_take_integer(&f, 1, -1);
    int place_now = lc_take_bool(&f, 1);
    int ok = idx >= 0 && idx < MAX_ROWS;
    if (ok) {
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SELECT_PALETTE;
        a.i0 = (int32_t)idx;
        a.i1 = place_now ? 1 : 0;
        enqueue_action(&a);
    }
    lc_push_bool(&f, ok);
    lc_end(&f);
    return 1;
}

// Safe bounds-clamped snprintf append: never overflows or wraps size_t.
static void buf_append(char *dst, size_t cap, size_t *used, const char *fmt, ...) {
    if (!cap || *used + 1 >= cap) return;
    va_list args;
    va_start(args, fmt);
    int n = vsnprintf(dst + *used, cap - *used, fmt, args);
    va_end(args);
    if (n <= 0) return;
    size_t add = (size_t)n;
    if (add >= cap - *used) *used = cap - 1;
    else *used += add;
}

__declspec(dllexport) int mjolnir_forge_set_ui_capture(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int active = lc_top(&f) >= 1 && lc_take_bool(&f, 1);
    lc_end(&f);
    uint64_t now = GetTickCount64();
    if (active) {
        InterlockedExchange64(&g_ui_capture_ms, (LONG64)now);
        InterlockedExchange(&g_ui_capture, 1);
    } else {
        InterlockedExchange(&g_ui_capture, 0);
        if (!g_pad_rotating) ri_set_lock(0, now);
    }
    return 0;
}

__declspec(dllexport) int mjolnir_forge_poll_ui_events(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    uint8_t evs[FORGE_UI_RING_CAP];
    int n = 0;
    EnterCriticalSection(&g_lock);
    while (n < FORGE_UI_RING_CAP && forge_ui_ring_pop(&g_ui_ring, &evs[n])) n++;
    LeaveCriticalSection(&g_lock);
    lc_push_table(&f, n, 0);
    for (int i = 0; i < n; i++) {
        lc_push_integer(&f, i + 1);
        lc_push_text(&f, forge_ui_event_name(evs[i]));
        lc_set(&f);
    }
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_set_pad_preset(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long preset = lc_take_integer(&f, 1, 0);
    int ok = preset == FORGE_PAD_HYBRID || preset == FORGE_PAD_REACH;
    if (ok) {
        InterlockedExchange(&g_pad_preset, (LONG)preset);
        forge_action_t a;
        memset(&a, 0, sizeof a);
        a.kind = FA_SET_PAD_PRESET;
        a.i0 = (int32_t)preset;
        enqueue_action(&a);
    }
    lc_push_bool(&f, ok);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_forge_notify_kbm(void *L) {
    (void)L;
    InterlockedExchange(&g_kbm_notify, 1);
    return 0;
}

__declspec(dllexport) int mjolnir_forge_get_labels(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    // Copy labels under g_lock onto stack, then release BEFORE calling into Lua (a Lua
    // allocation error longjmps out and would otherwise deadlock g_lock).
    char copy[256][64];
    EnterCriticalSection(&g_lock);
    int n = g_label_count;
    if (n > 256) n = 256;
    if (n > 0) memcpy(copy, g_labels, (size_t)n * 64);
    LeaveCriticalSection(&g_lock);
    lc_push_table(&f, n, 0);
    for (int i = 0; i < n; i++) {
        lc_push_integer(&f, i + 1);
        lc_push_text(&f, copy[i]);
        lc_set(&f);
    }
    lc_end(&f);
    return 1;
}

// Write forge_state.txt as `key=value` lines. A 100ms asynchronous poll may
// miss a simulation tick during a hitch; keep Forge live until snapshots
// have stopped advancing for 1s, then publish `forge=0` (no Forge game).
// When the palettes changed, forge_palette.txt first: one line per entry,
// `palette<TAB>entry<TAB>group<TAB>tag<TAB>placeable<TAB>placed<TAB>maximum
// <TAB>price` (maximum 0: no quota); the state's
// `selected` is a line index into it (from 0) and `palette_version` says
// which list.
// Runs on whichever thread Lua calls it from; never on the simulation thread.
__declspec(dllexport) int mjolnir_forge_pump(void *L) {
    (void)L;
    if (!g_installed && !install()) return 0;
    EnterCriticalSection(&g_lock);
    snapshot_t s = g_snap;
    LeaveCriticalSection(&g_lock);
    int live = forge_snapshot_live(&g_liveness, s.tick, GetTickCount64());
    if (!live) {
        InterlockedExchange(&g_ui_capture, 0);
        InterlockedExchange(&g_pad_rotating, 0);
        ri_set_lock(0, GetTickCount64());
    }
    if (s.rows_version != g_rows_published) {
        static char list[MAX_ROWS * 416];
        size_t used = 0;
        list[0] = '\0';
        EnterCriticalSection(&g_lock);
        for (int i = 0; i < g_row_count && used + 1 < sizeof list; i++) {
            palette_row_t *r = &g_rows[i];
            buf_append(list, sizeof list, &used,
                       "%u\t%u\t%s\t%s\t%u\t%d\t%d\t%d\t%s\t%u\t%u\t%d\t%d\n",
                       r->palette, r->entry, r->group, r->tag, r->placeable, r->placed,
                       r->maximum, r->price, r->path, r->variant, r->palette_sid,
                       r->quota_min, r->quota_max);
        }
        LeaveCriticalSection(&g_lock);
        write_file(g_palette_path, list);
        g_rows_published = s.rows_version;
    }
    if (s.labels_version != g_labels_published) {
        static char lbuf[256 * 66];
        size_t used = 0;
        lbuf[0] = '\0';
        EnterCriticalSection(&g_lock);
        for (int i = 0; i < g_label_count && used + 1 < sizeof lbuf; i++) {
            buf_append(lbuf, sizeof lbuf, &used, "%s\n", g_labels[i]);
        }
        LeaveCriticalSection(&g_lock);
        write_file(g_labels_path, lbuf);
        g_labels_published = s.labels_version;
    }
    char layout[sizeof g_layout];
    unsigned layout_id;
    EnterCriticalSection(&g_lock);
    memcpy(layout, g_layout, sizeof layout);
    layout_id = g_layout_id;
    LeaveCriticalSection(&g_lock);
    char text[4096];
    size_t used = 0;
    text[0] = '\0';
    buf_append(text, sizeof text, &used,
               "forge=%d\nplayer=%d\nediting=%d\nis_client=%d\nheld=%08x\nheld_tag=%s\nheld_group=%s\ncursor=%08x\ncursor_tag=%s\n"
               "cursor_group=%s\ndistance=%.1f\nlast=%s\nlast_id=%u\nselected=%d\npalette_version=%u\nlifted=%d\n"
               "layout=%s\nphased=%d\naim=%s\nbudget=%d\nspent=%d\nheld_path=%s\ncursor_path=%s\nlayout_id=%u\ngrid_m=%.2g\nrotation_snap=%d\n"
               "vehicles_shown=%ld\naxes_mode=%s\nmegalo_triggers=%d\nsettling=%d\nlabel_count=%d\nlabels_version=%u\n"
               "input_mode=%s\npad_preset=%s\npad_connected=%d\nrotating=%d\n",
               live, s.player, s.editing, s.is_client, s.held, s.held_tag, s.held_group, s.cursor, s.cursor_tag, s.cursor_group,
               s.distance, s.last, s.last_id, s.selected, s.rows_version, s.lifted, layout, s.phased, s.aim, s.budget, s.spent,
               s.held_path, s.cursor_path, layout_id, s.grid_m, s.rotation_snap, g_vehicles_shown,
               s.axes_mode ? "local" : "global", s.megalo_triggers, s.settling_count, s.label_count, s.labels_version,
               s.input_mode == FORGE_INPUT_GAMEPAD ? "gamepad" : "kbm",
               s.pad_preset == FORGE_PAD_REACH ? "reach" : "hybrid", s.pad_connected, s.rotating);
    if (s.var_valid) {
        buf_append(text, sizeof text, &used,
                   "var_valid=1\nvar_edit_mode=%d\nvar_respawn=%d\nvar_open_voice=%d\nvar_requires_all=%d\n"
                   "var_editor_invuln=%d\nvar_editor_speed=%d\nvar_editor_radar=%d\n",
                   s.var_edit_mode, s.var_respawn, s.var_open_voice, s.var_requires_all,
                   s.var_editor_invuln, s.var_editor_speed, s.var_editor_radar);
    }
    if (s.has_pose) {
        buf_append(text, sizeof text, &used,
                   "target_pos=%.3f,%.3f,%.3f\ntarget_pos_wu=%.4f,%.4f,%.4f\ntarget_rot=%.1f,%.1f,%.1f\n",
                   s.target_pos[0] * FORGE_METRES_PER_UNIT, s.target_pos[1] * FORGE_METRES_PER_UNIT,
                   s.target_pos[2] * FORGE_METRES_PER_UNIT,
                   s.target_pos[0], s.target_pos[1], s.target_pos[2],
                   s.target_euler[0], s.target_euler[1], s.target_euler[2]);
    }
    if (s.target_flat >= 0) {
        buf_append(text, sizeof text, &used,
                   "target_flat=%d\ntarget_variant=%d\nquota_min=%d\nquota_max=%d\nquota_placed=%d\nquota_limit=%d\nquota_price=%d\n",
                   s.target_flat, s.target_variant, s.target_quota_min, s.target_quota_max,
                   s.target_quota_placed, s.target_quota_limit, s.target_price);
    }
    if (s.props) {
        buf_append(text, sizeof text, &used,
                   "team=%s\nteam_id=%d\nlabel=%s\nlabel_id=%d\nrespawn=%d\norder=%d\nmp_type=%d\nmp_type_name=%s\nphysics=%s\n"
                   "symmetry=%s\nplace_at_start=%d\ngame_specific=%d\nunique_spawn=%d\nshortcut=%d\ncolor=%d\n"
                   "shape_type=%s\nshape_w=%.3f\nshape_l=%.3f\nshape_top=%.3f\nshape_bot=%.3f\n",
                   forge_team_name_full(s.team), s.team,
                   s.label < 0 ? "" : s.label_name[0] ? s.label_name : "(unnamed)", s.label,
                   s.respawn, s.order, s.mp_type, forge_mp_type_name(s.mp_type), forge_physics_name(s.physics),
                   forge_symmetry_name(s.symmetry), s.place_at_start, s.game_specific, s.unique_spawn, s.shortcut, s.color,
                   forge_shape_name(s.shape_type), s.shape_w, s.shape_l, s.shape_top, s.shape_bot);
        if (s.mp_type == 1) {
            buf_append(text, sizeof text, &used, "spare_clips=%d\n", s.spare_clips);
        } else if (s.mp_type >= 12 && s.mp_type <= 14) {
            buf_append(text, sizeof text, &used, "channel=%s\nchannel_id=%d\ntp_pass=%d\n",
                       forge_channel_name((unsigned)s.channel), s.channel, s.tp_pass);
        } else if (s.mp_type == 19) {
            buf_append(text, sizeof text, &used, "location_name=%d\n", s.location_name);
        }
        buf_append(text, sizeof text, &used, "props=");
        for (int i = 0; i < PROPS_SIZE; i++) {
            buf_append(text, sizeof text, &used, "%02x", s.raw[i]);
        }
        buf_append(text, sizeof text, &used, "\n");
    }
    write_file(g_state_path, text);
    return 0;
}

/* Pinned for the life of the process: the engine keeps calling the slot this
   DLL installs, and a UE4SS mod reload (Ctrl+R) would otherwise unload the
   code under it (the same rule as mjolnir_blam_console.c). */
BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        HMODULE pinned;
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (LPCWSTR)module, &pinned);
        DisableThreadLibraryCalls(module);
        InitializeCriticalSection(&g_lock);
        InitializeCriticalSection(&g_ri_lock);
        InitializeCriticalSection(&g_install_lock);
        forge_action_queue_init(&g_actions);
        forge_gamepad_init(&g_pad);
        forge_ui_ring_init(&g_ui_ring);
        // Nothing seen yet: no player, nothing held or aimed at, and no tick
        // (pump reports forge=0 until the first sandbox tick).
        g_snap.player = -1;
        g_snap.held = g_snap.cursor = 0xffffffffu;
        g_snap.selected = -1;
        derive_paths(module);
        set_status("loaded, not installed");
    }
    return TRUE;
}
