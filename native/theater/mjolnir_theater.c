/*
 * MJOLNIR Theater Native DLL (CU4/CU5)
 *
 * Clean-room C11 bridge between HaloSimulation_tag_release.dll's Saved Film
 * stack (Embedded[5] Category-4 commands at dll+0x00e5f0, globals 0x13b3c68..0x13d4428),
 * MJOLNIRTheater Lua UI, and the MJOLNIR Hub replay attachment endpoints
 * (/api/v1/matches/replays).
 *
 * Uses zero-argument exports + status/command files beside the DLL (same IPC
 * convention as native/flycam/mjolnir_flycam.c so UE4SS Lua package.loadlib
 * never needs Lua C headers) and reads the launcher key natively from
 * %APPDATA%\com.devnull9090.mjolnir-launcher\hub_auth.json so Lua never sees credentials.
 */

#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN

#include <windows.h>
#include <winhttp.h>
#include <bcrypt.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#pragma comment(lib, "winhttp.lib")
#pragma comment(lib, "bcrypt.lib")

#include "../include/blam_cu4_abi.h"
#include "../include/mjolnir_mod_settings.h"
#include "theater_core.h"
#include "theater_archive.h"
#include "theater_gzip.h"

#define HUB_DEFAULT L"https://mjolnircore.com/api/v1"
#define HUB_SITE_BASE "https://mjolnircore.com"

typedef uint8_t (__fastcall *queue_cat4_fn)(void *embedded_queue, uint32_t subtype, const void *payload);
typedef void (__fastcall *director_update_fn)(void *dir, float dt);
typedef void (__fastcall *director_set_cam_fn)(void *dir, int32_t mode, float blend_time, uint8_t force);
typedef int32_t (__fastcall *cam_get_i32_fn)(void *cam);
typedef void (__fastcall *dir_select_player_fn)(void *dir);
typedef void (__fastcall *sim_lifecycle_fn)(void);
typedef void (__fastcall *set_out_of_sync_fn)(uint8_t *world, uint8_t is_determinism);
typedef void (__fastcall *launch_map_fn)(void *payload, const char *scenario);
typedef void (__fastcall *game_launch_saved_film_fn)(const void *desc);
typedef uint8_t (__fastcall *saved_film_open_fn)(const void *desc);
typedef void (__fastcall *saved_film_close_fn)(void);
typedef uint8_t (__fastcall *game_options_validate_fn)(uint8_t *options);
typedef void (__fastcall *variant_finish_fn)(void *variant_buf);
typedef void (__fastcall *map_variant_finish_fn)(void *map_var_buf, int32_t arg2);
typedef uint8_t (__fastcall *saved_film_seek_tick_fn)(int32_t target_tick);
typedef void (__fastcall *saved_film_skip_kf_fn)(int32_t kind);
typedef uint8_t (__fastcall *saved_film_set_speed_fn)(float speed);
typedef void *(__fastcall *physical_alloc_fn)(uint32_t pool_index, size_t size);
typedef void (__fastcall *physical_free_fn)(uint32_t pool_index, void *ptr);

static volatile LONG g_initialized = 0;
static volatile LONG g_upload_busy = 0;
static INIT_ONCE g_lock_once = INIT_ONCE_STATIC_INIT;
static CRITICAL_SECTION g_lock;
static CRITICAL_SECTION g_file_lock;
typedef struct {
    const char *label;
    uint32_t timestamp;
    uint32_t queue_push_cat4;
    uint32_t director_set_cam_mode;
    uint32_t saved_film_dir_vtable;
    uint32_t saved_film_dir_update;
    uint32_t sim_init_new_map_slot;
    uint32_t saved_film_live_rec;
    uint32_t sim_dispose_old_map_slot;
    uint32_t sim_dispose_old_map;
    uint32_t game_engine_g_tick;
    uint32_t film_open_state;
    uint32_t film_length_ticks;
    uint32_t playback_speed;
    uint32_t playback_paused;
    uint32_t playback_seeking;
    uint32_t playback_end_tick;
    uint32_t disable_version_check;
    uint32_t mglo_name;
    uint32_t g_blam_engine_shell;
    uint32_t launch_map_fn;
    uint32_t quit_mode_check_jne;
    uint32_t game_launch_saved_film;
    uint32_t world_set_out_of_sync;
    uint32_t saved_film_close;
    uint32_t saved_film_set_speed;
    uint32_t saved_film_skip_keyframe;
    uint32_t saved_film_seek_tick;
    uint32_t saved_film_desc_valid;
    uint32_t g_simulation_world;
    uint32_t physical_alloc;
    uint32_t physical_free;
    uint32_t film_buf_alloc_call;
    uint32_t film_buf_free_call;
    uint32_t film_alloc_vt_alloc;
    uint32_t film_alloc_vt_free;
    uint32_t film_alloc_orig_alloc;
    uint32_t film_alloc_orig_free;
    uint8_t  expect_alloc_call[5];
    uint8_t  expect_free_call[5];
    uint32_t game_options_film_mode_off;
    uint32_t game_options_record_film_off;
    uint32_t dir_user_off;
    uint32_t dir_cam_mode_off;
    uint32_t film_engine_index_off;
    uint8_t  launch_map_cu5_prologue;
} theater_sim_profile_t;

static const theater_sim_profile_t THEATER_PROFILES[] = {
    {
        "CU4 Steam",
        BLAM_CU4_DLL_TIMESTAMP_STEAM,
        BLAM_CU4_DLL_QUEUE_PUSH_CAT4,
        BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE,
        BLAM_CU4_DLL_SAVED_FILM_DIR_VTABLE,
        BLAM_CU4_DLL_SAVED_FILM_DIR_UPDATE,
        BLAM_CU4_DLL_SIM_INIT_NEW_MAP_SLOT,
        BLAM_CU4_DLL_SAVED_FILM_LIVE_REC,
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP_SLOT,
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP,
        MJOLNIR_THEATER_DLL_GAME_ENGINE_G_TICK,
        MJOLNIR_THEATER_DLL_FILM_OPEN_STATE,
        MJOLNIR_THEATER_DLL_FILM_LENGTH_TICKS,
        MJOLNIR_THEATER_DLL_PLAYBACK_SPEED,
        MJOLNIR_THEATER_DLL_PLAYBACK_PAUSED,
        MJOLNIR_THEATER_DLL_PLAYBACK_SEEKING,
        MJOLNIR_THEATER_DLL_PLAYBACK_END_TICK,
        MJOLNIR_THEATER_DLL_DISABLE_VERSION_CHECK,
        MJOLNIR_THEATER_DLL_MGLO_NAME,
        MJOLNIR_THEATER_DLL_G_BLAM_ENGINE_SHELL,
        MJOLNIR_THEATER_DLL_LAUNCH_MAP_FN,
        MJOLNIR_THEATER_DLL_QUIT_MODE_CHECK_JNE,
        MJOLNIR_THEATER_DLL_GAME_LAUNCH_SAVED_FILM,
        MJOLNIR_THEATER_DLL_WORLD_SET_OUT_OF_SYNC,
        MJOLNIR_THEATER_DLL_SAVED_FILM_CLOSE,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SET_SPEED,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SKIP_KEYFRAME,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SEEK_TICK,
        MJOLNIR_THEATER_DLL_SAVED_FILM_DESC_VALID,
        MJOLNIR_THEATER_DLL_G_SIMULATION_WORLD,
        MJOLNIR_THEATER_DLL_PHYSICAL_ALLOC,
        MJOLNIR_THEATER_DLL_PHYSICAL_FREE,
        MJOLNIR_THEATER_DLL_FILM_BUF_ALLOC_CALL,
        MJOLNIR_THEATER_DLL_FILM_BUF_FREE_CALL,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_ALLOC,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_FREE,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_ALLOC,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_FREE,
        { 0xE8, 0x21, 0xF9, 0xE2, 0xFF },
        { 0xE8, 0xDE, 0xF2, 0xE2, 0xFF },
        BLAM_CU4_GAME_OPTIONS_FILM_MODE_OFF,
        BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF,
        0x180u,
        0x190u,
        0x1ec8u,
        0u,
    },
    {
        "CU4 Game Pass",
        BLAM_CU4_DLL_TIMESTAMP_GAMEPASS,
        BLAM_CU4_DLL_QUEUE_PUSH_CAT4,
        BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE,
        BLAM_CU4_DLL_SAVED_FILM_DIR_VTABLE,
        BLAM_CU4_DLL_SAVED_FILM_DIR_UPDATE,
        BLAM_CU4_DLL_SIM_INIT_NEW_MAP_SLOT,
        BLAM_CU4_DLL_SAVED_FILM_LIVE_REC,
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP_SLOT,
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP,
        MJOLNIR_THEATER_DLL_GAME_ENGINE_G_TICK,
        MJOLNIR_THEATER_DLL_FILM_OPEN_STATE,
        MJOLNIR_THEATER_DLL_FILM_LENGTH_TICKS,
        MJOLNIR_THEATER_DLL_PLAYBACK_SPEED,
        MJOLNIR_THEATER_DLL_PLAYBACK_PAUSED,
        MJOLNIR_THEATER_DLL_PLAYBACK_SEEKING,
        MJOLNIR_THEATER_DLL_PLAYBACK_END_TICK,
        MJOLNIR_THEATER_DLL_DISABLE_VERSION_CHECK,
        MJOLNIR_THEATER_DLL_MGLO_NAME,
        MJOLNIR_THEATER_DLL_G_BLAM_ENGINE_SHELL,
        MJOLNIR_THEATER_DLL_LAUNCH_MAP_FN,
        MJOLNIR_THEATER_DLL_QUIT_MODE_CHECK_JNE,
        MJOLNIR_THEATER_DLL_GAME_LAUNCH_SAVED_FILM,
        MJOLNIR_THEATER_DLL_WORLD_SET_OUT_OF_SYNC,
        MJOLNIR_THEATER_DLL_SAVED_FILM_CLOSE,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SET_SPEED,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SKIP_KEYFRAME,
        MJOLNIR_THEATER_DLL_SAVED_FILM_SEEK_TICK,
        MJOLNIR_THEATER_DLL_SAVED_FILM_DESC_VALID,
        MJOLNIR_THEATER_DLL_G_SIMULATION_WORLD,
        MJOLNIR_THEATER_DLL_PHYSICAL_ALLOC,
        MJOLNIR_THEATER_DLL_PHYSICAL_FREE,
        MJOLNIR_THEATER_DLL_FILM_BUF_ALLOC_CALL,
        MJOLNIR_THEATER_DLL_FILM_BUF_FREE_CALL,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_ALLOC,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_FREE,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_ALLOC,
        MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_FREE,
        { 0xE8, 0x21, 0xF9, 0xE2, 0xFF },
        { 0xE8, 0xDE, 0xF2, 0xE2, 0xFF },
        BLAM_CU4_GAME_OPTIONS_FILM_MODE_OFF,
        BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF,
        0x180u,
        0x190u,
        0x1ec8u,
        0u,
    },
    {
        "CU5 Steam",
        0x6b0f0a65u,
        0x0000e540u,
        0x00273350u,
        0x00895a50u,
        0x0039f270u,
        0x00839b38u,
        0x004cdbf0u,
        0x00839b40u,
        0x004d04d0u,
        0x0134e578u,
        0x0134e788u,
        0x0134eabcu,
        0x0136e424u,
        0x0136e428u,
        0x0136e42au,
        0x0136e440u,
        0x0136e478u,
        0x0136e4c0u,
        0x02bd15b8u,
        0x0000fc10u,
        0u, /* CU5 quit mode sets exit flag unconditionally */
        0x0020d2d0u,
        0x004f6280u,
        0x0021d950u,
        0x0021dcb0u,
        0x0021e000u,
        0x0021e080u,
        0x013118ecu,
        0x02b9ef58u,
        0x0004bf70u,
        0x0004c020u,
        0x0021c8a0u,
        0x0021cf3du,
        /* CU5 shares this allocator with simulation data created before the
           mod loads. Leave its vtable alone. Only redirect the film buffer's
           matching allocation and free calls above. */
        0u, 0u, 0u, 0u,
        { 0xE8, 0xCB, 0xF6, 0xE2, 0xFF },
        { 0xE8, 0xDE, 0xF0, 0xE2, 0xFF },
        0x1d6u,
        0x1d7u,
        0x18cu,
        0x1a0u,
        0x1708u,
        1u,
    },
    {
        "CU5 Steam 27436018",
        0x6b21bb78u,
        0x0000e3a0u,
        0x00272ff0u,
        0x00895a10u,
        0x0039f060u,
        0x00839b38u,
        0x004cd8c0u,
        0x00839b40u,
        0x004d01a0u,
        0x0134e678u,
        0x0134e888u,
        0x0134ebbcu,
        0x0136e524u,
        0x0136e528u,
        0x0136e52au,
        0x0136e540u,
        0x0136e578u,
        0x0136e5c0u,
        0x02bd1698u,
        0x0000fa70u,
        0u, /* CU5 quit mode sets exit flag unconditionally */
        0x0020cfb0u,
        0x004f6100u,
        0x0021d630u,
        0x0021d990u,
        0x0021dce0u,
        0x0021dd60u,
        0x013119ecu,
        0x02b9ef58u,
        0x0004be30u,
        0x0004bee0u,
        0x0021c580u,
        0x0021cc1du,
        /* The hotfix also shares the simulation allocator. Keep its table
           intact so teardown can free objects created before recording. */
        0u, 0u, 0u, 0u,
        { 0xE8, 0xAB, 0xF8, 0xE2, 0xFF },
        { 0xE8, 0xBE, 0xF2, 0xE2, 0xFF },
        0x1d6u,
        0x1d7u,
        0x18cu,
        0x1a0u,
        0x1708u,
        1u,
    },
    {
        "CU5 Game Pass 1174353",
        0x6b21bd9au,
        0x0000e3a0u,
        0x00272ff0u,
        0x00895a10u,
        0x0039f060u,
        0x00839b38u,
        0x004cd8c0u,
        0x00839b40u,
        0x004d01a0u,
        0x0134e678u,
        0x0134e888u,
        0x0134ebbcu,
        0x0136e524u,
        0x0136e528u,
        0x0136e52au,
        0x0136e540u,
        0x0136e578u,
        0x0136e5c0u,
        0x02bd1698u,
        0x0000fa70u,
        0u, /* CU5 quit mode sets exit flag unconditionally */
        0x0020cfb0u,
        0x004f6100u,
        0x0021d630u,
        0x0021d990u,
        0x0021dce0u,
        0x0021dd60u,
        0x013119ecu,
        0x02b9ef58u,
        0x0004be30u,
        0x0004bee0u,
        0x0021c580u,
        0x0021cc1du,
        /* The hotfix also shares the simulation allocator. Keep its table
           intact so teardown can free objects created before recording. */
        0u, 0u, 0u, 0u,
        { 0xE8, 0xAB, 0xF8, 0xE2, 0xFF },
        { 0xE8, 0xBE, 0xF2, 0xE2, 0xFF },
        0x1d6u,
        0x1d7u,
        0x18cu,
        0x1a0u,
        0x1708u,
        1u,
    },
};

static const theater_sim_profile_t *g_sim = NULL;

static const theater_sim_profile_t *find_theater_profile(uint32_t ts) {
    for (size_t i = 0; i < sizeof(THEATER_PROFILES) / sizeof(THEATER_PROFILES[0]); i++) {
        if (THEATER_PROFILES[i].timestamp == ts) return &THEATER_PROFILES[i];
    }
    return NULL;
}

static uintptr_t g_sim_base = 0;
static uint32_t g_sim_ts = 0;
static unsigned g_tls_index = ~0u;
static void **g_dir_slot = NULL;
static void *g_orig_dir_update = NULL;
static volatile LONG g_dir_hooked = 0;
static void **g_sim_init_slot = NULL;
static void *g_orig_sim_init = NULL;
static volatile LONG g_sim_init_hooked = 0;
static void **g_sim_dispose_slot = NULL;
static void *g_orig_sim_dispose = NULL;
static volatile LONG g_sim_dispose_hooked = 0;
static set_out_of_sync_fn g_orig_set_out_of_sync = NULL;
static volatile LONG g_out_of_sync_hooked = 0;
static launch_map_fn g_orig_launch_map = NULL;
static volatile LONG g_launch_map_hooked = 0;
static void **g_film_alloc_slot = NULL;
static void *g_orig_film_alloc = NULL;
static volatile LONG g_film_alloc_hooked = 0;
static void **g_film_free_slot = NULL;
static void *g_orig_film_free = NULL;
static volatile LONG g_film_free_hooked = 0;
static volatile LONG g_pool_patch_ok = 0;
static volatile LONG g_auto_record = 1;
static volatile LONG g_match_recording_active = 0;
static volatile LONG g_finalized_matches = 0;
static volatile LONG g_published_finalized_matches = 0;
static volatile LONG g_pending_camera_mode = -1;
static volatile LONG g_pending_seek_tick = -1;
static volatile LONG g_pending_seek_ff = 0;
static volatile LONG g_play_armed = 0;
static volatile LONG g_live_film_mode = -1;
static volatile LONG g_live_camera_mode = -1;
static char g_dir[MAX_PATH] = {0};
static MjolnirReplayPolicy g_policy;
static MjolnirTheaterBookmarkList g_bookmarks;
static int32_t g_requested_camera_mode = 3; /* FirstPerson */
static float g_resume_speed = 1.0f;
static int g_recording = 1;
static char g_play_path[MAX_PATH] = "";
static char g_staged_path[MAX_PATH] = "";
static char g_play_state[48] = "idle";
static char g_play_error[128] = "";

/* Under g_lock. Never remove a source film, even on a failed load. */
static void discard_staged_film(void) {
    if (g_staged_path[0] && (DeleteFileA(g_staged_path) || GetLastError() == ERROR_FILE_NOT_FOUND)) {
        g_staged_path[0] = '\0';
    }
}
static char g_last_film_name[128] = "";
/* The match being recorded, as MJOLNIRLevelLoader noted it at the start, and
   when. The film appears only after the match, under a name of its own. */
static char g_match_line[2100] = "";
static uint64_t g_match_started = 0u;
/* The same for the match just finished, until its film is on disk: the next
   one may start before that. */
static char g_due_line[sizeof(g_match_line)] = "";
static uint64_t g_due_started = 0u;
static uint64_t g_due_ended = 0u;
static uint64_t g_due_until = 0u;
static volatile LONG g_stamping = 0;
static uint64_t g_last_raw_bytes = 0;
static uint64_t g_last_compressed_bytes = 0;
static char g_last_upload_state[256] = "idle";
static char g_last_replay_id[80] = "";
static char g_last_replay_url[256] = "";
static char g_last_decision[48] = "none";

static int find_latest_film(char *out_path, size_t cap);
static void list_films_to_json(void);

static BOOL CALLBACK init_lock_cb(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once; (void)param; (void)ctx;
    InitializeCriticalSection(&g_lock);
    InitializeCriticalSection(&g_file_lock);
    return TRUE;
}

static void ensure_lock(void) {
    InitOnceExecuteOnce(&g_lock_once, init_lock_cb, NULL, NULL);
}

static void find_dir(void) {
    if (g_dir[0]) return;
    HMODULE hm = NULL;
    if (GetModuleHandleExA(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            (LPCSTR)(uintptr_t)&find_dir,
            &hm) && hm) {
        GetModuleFileNameA(hm, g_dir, MAX_PATH);
        char *slash = strrchr(g_dir, '\\');
        if (slash) *(slash + 1) = 0;
    }
}

static void write_text_file(const char *name, const char *content) {
    find_dir();
    if (!g_dir[0]) return;
    char path[MAX_PATH], tmp[MAX_PATH];
    snprintf(path, sizeof(path), "%s%s", g_dir, name);
    snprintf(tmp, sizeof(tmp), "%s%s.tmp", g_dir, name);
    FILE *f = fopen(tmp, "wb");
    if (!f) return;
    fwrite(content, 1, strlen(content), f);
    fclose(f);
    MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING);
}

static uint32_t read_pe_timestamp(HMODULE mod) {
    const unsigned char *base = (const unsigned char *)mod;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    if (!dos || dos->e_magic != IMAGE_DOS_SIGNATURE) return 0;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    if (!nt || nt->Signature != IMAGE_NT_SIGNATURE) return 0;
    return nt->FileHeader.TimeDateStamp;
}

static uint8_t *tls_block_mut(void) {
    if (g_tls_index == ~0u) return NULL;
    void **tls_array = (void **)__readgsqword(0x58);
    return tls_array ? (uint8_t *)tls_array[g_tls_index] : NULL;
}

static const uint8_t *tls_block(void) {
    return tls_block_mut();
}

static int extract_json_str(const char *json, const char *key, char *out, size_t cap);

static void parse_bookmarks_sidecar(const char *film_path, MjolnirTheaterBookmarkList *out, uint32_t preroll_ticks) {
    if (!out) return;
    mjolnir_theater_bookmarks_init(out, preroll_ticks);
    if (!film_path || !film_path[0]) return;
    char bm_path[MAX_PATH];
    snprintf(bm_path, sizeof(bm_path), "%s.bookmarks.json", film_path);
    FILE *f = fopen(bm_path, "rb");
    if (!f) return;
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0 || sz > 256 * 1024) {
        fclose(f);
        return;
    }
    char *text = (char *)malloc((size_t)sz + 1u);
    if (!text) {
        fclose(f);
        return;
    }
    size_t n = fread(text, 1, (size_t)sz, f);
    fclose(f);
    text[n] = '\0';

    const char *p = text;
    while ((p = strchr(p, '{')) != NULL && out->count < MJOLNIR_THEATER_MAX_BOOKMARKS) {
        const char *end = strchr(p, '}');
        if (!end) break;
        size_t obj_len = (size_t)(end - p + 1);
        if (obj_len < 512u) {
            char obj[512];
            memcpy(obj, p, obj_len);
            obj[obj_len] = '\0';
            uint32_t t_ms = 0u, tick = 0u;
            int p_idx = -1;
            char kind[24] = "kill", label[64] = "Highlight";
            const char *kt = strstr(obj, "\"t_ms\"");
            if (kt && (kt = strchr(kt, ':')) != NULL) t_ms = (uint32_t)strtoul(kt + 1, NULL, 10);
            const char *kck = strstr(obj, "\"tick\"");
            if (kck && (kck = strchr(kck, ':')) != NULL) tick = (uint32_t)strtoul(kck + 1, NULL, 10);
            const char *kp = strstr(obj, "\"player_index\"");
            if (kp && (kp = strchr(kp, ':')) != NULL) p_idx = atoi(kp + 1);
            extract_json_str(obj, "kind", kind, sizeof(kind));
            extract_json_str(obj, "label", label, sizeof(label));
            mjolnir_theater_bookmarks_push(out, t_ms, tick, (int8_t)p_idx, kind, label);
        }
        p = end + 1;
    }
    free(text);
}

static void __fastcall theater_director_update_hook(void *dir, float dt) {
    const uint8_t *tls = tls_block();
    int32_t user = (dir && g_sim) ? *(const int32_t *)((const uint8_t *)dir + g_sim->dir_user_off) : 0;
    int user_ok = (user >= 0 && user < 4);
    const uint8_t *pmap = tls ? *(const uint8_t *const *)(tls + 0x118u) : NULL;
    const uint8_t *players = tls ? *(const uint8_t *const *)(tls + 0x30u) : NULL;
    if (tls && g_sim) {
        const uint8_t *opts = *(const uint8_t *const *)(tls + BLAM_CU4_TLS_GAME_OPTIONS_OFFSET);
        if (opts) {
            uint8_t fm = *(const uint8_t *)(opts + g_sim->game_options_film_mode_off);
            InterlockedExchange(&g_live_film_mode, (LONG)fm);
        }
    }
    if (dir && pmap && players && user_ok) {
        int32_t pmap_p = *(const int32_t *)(pmap + 0xb8u + (size_t)user * 4u);
        int32_t players_n = *(const int32_t *)(players + 0x44u);
        if (pmap_p == -1 && players_n > 0) {
            void *const *dir_vt = *(void *const *const *)dir;
            if (dir_vt && dir_vt[11]) {
                ((dir_select_player_fn)(uintptr_t)dir_vt[11])(dir);
            }
        }
    }

    LONG want = InterlockedExchange(&g_pending_camera_mode, -1);
    if (want >= 0 && mjolnir_theater_is_valid_camera_mode((int32_t)want) && dir && g_sim_base && g_sim) {
        *(int32_t *)((uint8_t *)dir + g_sim->dir_cam_mode_off) = (int32_t)want;
        director_set_cam_fn set_cam = (director_set_cam_fn)blam_cu4_ptr(g_sim_base, g_sim->director_set_cam_mode);
        set_cam(dir, (int32_t)want, 0.25f, 1u);
    }

    LONG want_seek = InterlockedCompareExchange(&g_pending_seek_tick, -1, -1);
    if (want_seek >= 0 && g_sim_base && g_sim) {
        int32_t cur_tick = *(const int32_t *)blam_cu4_ptr(g_sim_base, g_sim->game_engine_g_tick);
        uint8_t is_seeking = *(const uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->playback_seeking);
        if (!is_seeking) {
            if ((int32_t)want_seek <= cur_tick) {
                InterlockedExchange(&g_pending_seek_tick, -1);
                if (InterlockedExchange(&g_pending_seek_ff, 0) != 0) {
                    saved_film_set_speed_fn set_sp = (saved_film_set_speed_fn)blam_cu4_ptr(g_sim_base, g_sim->saved_film_set_speed);
                    ensure_lock();
                    EnterCriticalSection(&g_lock);
                    float sp = g_resume_speed >= 0.25f ? g_resume_speed : 1.0f;
                    LeaveCriticalSection(&g_lock);
                    set_sp(mjolnir_theater_clamp_speed(sp));
                }
                saved_film_seek_tick_fn seek_fn = (saved_film_seek_tick_fn)blam_cu4_ptr(g_sim_base, g_sim->saved_film_seek_tick);
                if (!seek_fn((int32_t)want_seek)) {
                    saved_film_skip_kf_fn skip_fn = (saved_film_skip_kf_fn)blam_cu4_ptr(g_sim_base, g_sim->saved_film_skip_keyframe);
                    skip_fn(2);
                }
            } else {
                InterlockedExchange(&g_pending_seek_ff, 1);
                saved_film_set_speed_fn set_sp = (saved_film_set_speed_fn)blam_cu4_ptr(g_sim_base, g_sim->saved_film_set_speed);
                set_sp(3.0f);
            }
        }
    }

    if (g_orig_dir_update) {
        director_update_fn orig = (director_update_fn)(uintptr_t)g_orig_dir_update;
        orig(dir, dt);
    }

    if (dir) {
        uint8_t *m_camera = (uint8_t *)dir + 8u;
        void *const *cam_vt = *(void *const *const *)m_camera;
        int32_t cam_type = (cam_vt && cam_vt[0]) ? ((cam_get_i32_fn)(uintptr_t)cam_vt[0])(m_camera) : -1;
        InterlockedExchange(&g_live_camera_mode, (LONG)cam_type);
    }
}

static void __fastcall theater_set_out_of_sync_hook(uint8_t *world, uint8_t is_determinism) {
    int32_t wtype = world ? *(const int32_t *)(world + 0x10u) : -1;
    if (world && wtype == 2 && is_determinism != 0u) {
        return;
    }
    if (g_orig_set_out_of_sync) {
        g_orig_set_out_of_sync(world, is_determinism);
    }
}

static void __fastcall theater_launch_map_hook(void *payload, const char *scenario) {
    if (InterlockedExchange(&g_play_armed, 0) == 1 && g_sim_base && g_sim) {
        char film_path[MAX_PATH] = {0};
        char source_path[MAX_PATH] = {0};
        uint32_t preroll = 180u;
        ensure_lock();
        EnterCriticalSection(&g_lock);
        snprintf(source_path, sizeof(source_path), "%s", g_play_path);
        snprintf(film_path, sizeof(film_path), "%s", g_staged_path[0] ? g_staged_path : g_play_path);
        preroll = g_bookmarks.preroll_ticks;
        LeaveCriticalSection(&g_lock);

        if (film_path[0]) {
            /* Allow loading historical playtest .film files across minor build diffs. */
            *(uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->disable_version_check) = 1u;

            saved_film_close_fn close_fn = (saved_film_close_fn)blam_cu4_ptr(g_sim_base, g_sim->saved_film_close);
            close_fn();

            *(uint32_t *)blam_cu4_ptr(g_sim_base, g_sim->saved_film_desc_valid) = 0u;

            uint8_t desc[0x204];
            memset(desc, 0, sizeof(desc));
            *(uint32_t *)desc = 1u;
            snprintf((char *)(desc + 4), 256u, "%s", film_path);

            game_launch_saved_film_fn launch_fn =
                (game_launch_saved_film_fn)blam_cu4_ptr(g_sim_base, g_sim->game_launch_saved_film);
            launch_fn(desc);

            uint32_t desc_valid = *(const uint32_t *)blam_cu4_ptr(g_sim_base, g_sim->saved_film_desc_valid);
            char *mglo_buf = (char *)blam_cu4_ptr(g_sim_base, g_sim->mglo_name);
            uint32_t engine_index = 0u;
            if (desc_valid == 1u) {
                HANDLE hf = CreateFileA(film_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE,
                                        NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
                if (hf != INVALID_HANDLE_VALUE) {
                    uint8_t eb[4] = {0};
                    DWORD br = 0;
                    LONG eng_off = (LONG)g_sim->film_engine_index_off;
                    if (SetFilePointer(hf, eng_off, NULL, FILE_BEGIN) == (DWORD)eng_off &&
                        ReadFile(hf, eb, 4u, &br, NULL) && br == 4u) {
                        engine_index = mjolnir_theater_read_le32(eb);
                    }
                    CloseHandle(hf);
                }
                if (engine_index != 2u) {
                    DWORD old_prot = 0;
                    if (VirtualProtect(mglo_buf, 16u, PAGE_READWRITE, &old_prot)) {
                        mglo_buf[0] = '\0';
                        VirtualProtect(mglo_buf, 16u, old_prot, &old_prot);
                    }
                }
            }

            if (desc_valid == 1u) {
                char line[MAX_PATH + 2];
                snprintf(line, sizeof(line), "%s\n", source_path);
                EnterCriticalSection(&g_file_lock);
                write_text_file("last_film.txt", line);
                LeaveCriticalSection(&g_file_lock);

                MjolnirTheaterBookmarkList loaded_bms;
                parse_bookmarks_sidecar(source_path, &loaded_bms, preroll);

                EnterCriticalSection(&g_lock);
                g_bookmarks = loaded_bms;
                g_resume_speed = 1.0f;
                snprintf(g_last_film_name, sizeof(g_last_film_name), "%s", mjolnir_theater_basename(source_path));
                snprintf(g_play_state, sizeof(g_play_state), "playing");
                g_play_error[0] = '\0';
                LeaveCriticalSection(&g_lock);
                return;
            }

            EnterCriticalSection(&g_lock);
            snprintf(g_play_state, sizeof(g_play_state), "error");
            snprintf(g_play_error, sizeof(g_play_error), "launch_saved_film_failed");
            discard_staged_film();
            LeaveCriticalSection(&g_lock);
        }
    }

    if (g_orig_launch_map) {
        g_orig_launch_map(payload, scenario);
    }
}

/* The loader clears its note on the way back to the menu, so take it as the
   recording starts. A match without one (campaign, Forge) gets no stamp. */
static size_t read_note(const char *name, char *line, size_t cap) {
    char path[MAX_PATH];
    size_t got = 0u;
    find_dir();
    int n = snprintf(path, sizeof(path), "%s..\\..\\MJOLNIRLevelLoader\\%s", g_dir, name);
    FILE *f = n > 0 && n < MAX_PATH ? fopen(path, "rb") : NULL;
    if (f) {
        got = fread(line, 1u, cap - 1u, f);
        fclose(f);
    }
    line[got] = '\0';
    return got;
}

static void note_match(void) {
    char line[sizeof(g_match_line)];
    size_t got = read_note("match_stamp.txt", line, sizeof(line));
    FILETIME now;
    GetSystemTimeAsFileTime(&now);
    ensure_lock();
    EnterCriticalSection(&g_lock);
    memcpy(g_match_line, line, got + 1u);
    g_match_started = ((uint64_t)now.dwHighDateTime << 32) | now.dwLowDateTime;
    LeaveCriticalSection(&g_lock);
}

static void __fastcall theater_sim_init_new_map_hook(void) {
    uint8_t *tls = tls_block_mut();
    uint8_t gm = 0, fm = 0, rec = 0;
    if (tls && g_sim) {
        uint8_t *opts = *(uint8_t **)(tls + BLAM_CU4_TLS_GAME_OPTIONS_OFFSET);
        if (opts && (opts[0] != 0u || opts[1] != 0u)) {
            gm = opts[BLAM_CU4_GAME_OPTIONS_GAME_MODE_OFF];
            fm = opts[g_sim->game_options_film_mode_off];
            int want_auto = (int)InterlockedCompareExchange(&g_auto_record, 0, 0);
            if (mjolnir_theater_should_auto_record(want_auto, gm, fm)) {
                opts[g_sim->game_options_record_film_off] = 1u;
            }
            rec = opts[g_sim->game_options_record_film_off];
            InterlockedExchange(&g_live_film_mode, (LONG)fm);
            InterlockedExchange(&g_match_recording_active, rec != 0u ? 1 : 0);
            if (rec != 0u && fm == 0u) note_match();
        }
    }
    if (g_orig_sim_init) {
        sim_lifecycle_fn orig = (sim_lifecycle_fn)(uintptr_t)g_orig_sim_init;
        orig();
    }
}

static void __fastcall theater_sim_dispose_old_map_hook(void) {
    if (g_orig_sim_dispose) {
        sim_lifecycle_fn orig = (sim_lifecycle_fn)(uintptr_t)g_orig_sim_dispose;
        orig();
    }
    InterlockedExchange(&g_live_film_mode, 0);
    InterlockedExchange(&g_live_camera_mode, -1);
    ensure_lock();
    EnterCriticalSection(&g_lock);
    if (strcmp(g_play_state, "playing") == 0) {
        discard_staged_film();
        snprintf(g_play_state, sizeof(g_play_state), "idle");
    }
    LeaveCriticalSection(&g_lock);
    if (InterlockedExchange(&g_match_recording_active, 0) != 0) {
        InterlockedIncrement(&g_finalized_matches);
        FILETIME now;
        GetSystemTimeAsFileTime(&now);
        EnterCriticalSection(&g_lock);
        memcpy(g_due_line, g_match_line, sizeof(g_due_line));
        g_due_started = g_match_started;
        g_due_ended = ((uint64_t)now.dwHighDateTime << 32) | now.dwLowDateTime;
        g_due_until = GetTickCount64() + 60000u;
        g_match_line[0] = '\0';
        LeaveCriticalSection(&g_lock);
    }
}

static void install_rdata_slot_hook(
    uint32_t slot_rva,
    uint32_t expected_rva,
    void *hook_fn,
    void ***out_slot,
    void **out_orig,
    volatile LONG *out_flag
) {
    if (InterlockedCompareExchange(out_flag, 0, 0) || !g_sim_base) return;
    void **slot = (void **)blam_cu4_ptr(g_sim_base, slot_rva);
    void *expected = (void *)blam_cu4_ptr(g_sim_base, expected_rva);
    if (*slot != expected) return;
    DWORD old = 0;
    if (!VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &old)) return;
    if (InterlockedCompareExchangePointer(slot, hook_fn, expected) == expected) {
        *out_slot = slot;
        *out_orig = expected;
        InterlockedExchange(out_flag, 1);
    }
    VirtualProtect(slot, sizeof(void *), old, &old);
}

static void remove_rdata_slot_hook(
    void **slot,
    void *orig_fn,
    void *hook_fn,
    volatile LONG *out_flag
) {
    if (!InterlockedCompareExchange(out_flag, 0, 0) || !slot || !orig_fn) return;
    DWORD old = 0;
    if (VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &old)) {
        if (InterlockedCompareExchangePointer(slot, orig_fn, hook_fn) == hook_fn) {
            InterlockedExchange(out_flag, 0);
        }
        VirtualProtect(slot, sizeof(void *), old, &old);
    }
}

static void install_director_hook(void) {
    if (!g_sim) return;
    install_rdata_slot_hook(
        g_sim->saved_film_dir_vtable + 8u,
        g_sim->saved_film_dir_update,
        (void *)(uintptr_t)theater_director_update_hook,
        &g_dir_slot,
        &g_orig_dir_update,
        &g_dir_hooked
    );
}

static void install_recorder_hooks(void) {
    if (!g_sim) return;
    install_rdata_slot_hook(
        g_sim->sim_init_new_map_slot,
        g_sim->saved_film_live_rec,
        (void *)(uintptr_t)theater_sim_init_new_map_hook,
        &g_sim_init_slot,
        &g_orig_sim_init,
        &g_sim_init_hooked
    );
    install_rdata_slot_hook(
        g_sim->sim_dispose_old_map_slot,
        g_sim->sim_dispose_old_map,
        (void *)(uintptr_t)theater_sim_dispose_old_map_hook,
        &g_sim_dispose_slot,
        &g_orig_sim_dispose,
        &g_sim_dispose_hooked
    );
}

static void install_set_out_of_sync_hook(void) {
    if (InterlockedCompareExchange(&g_out_of_sync_hooked, 0, 0) || !g_sim_base || !g_sim) return;
    static const uint8_t kExpected[14] = {
        0x48, 0x89, 0x5C, 0x24, 0x10,
        0x57,
        0x48, 0x83, 0xEC, 0x20,
        0x80, 0x79, 0x4C, 0x00
    };
    uint8_t *fn = (uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->world_set_out_of_sync);
    if (memcmp(fn, kExpected, sizeof(kExpected)) != 0) return;

    uint8_t *tramp = (uint8_t *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return;
    memcpy(tramp, kExpected, sizeof(kExpected));
    uint8_t *j = tramp + sizeof(kExpected);
    j[0] = 0xFF;
    j[1] = 0x25;
    memset(j + 2, 0, 4);
    *(uint8_t **)(j + 6) = fn + sizeof(kExpected);

    DWORD old = 0;
    if (!VirtualProtect(fn, sizeof(kExpected), PAGE_EXECUTE_READWRITE, &old)) {
        VirtualFree(tramp, 0, MEM_RELEASE);
        return;
    }
    uint8_t patch[14];
    patch[0] = 0xFF;
    patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = (void *)(uintptr_t)theater_set_out_of_sync_hook;
    memcpy(fn, patch, sizeof(patch));
    VirtualProtect(fn, sizeof(kExpected), old, &old);
    FlushInstructionCache(GetCurrentProcess(), fn, sizeof(kExpected));

    g_orig_set_out_of_sync = (set_out_of_sync_fn)(uintptr_t)tramp;
    InterlockedExchange(&g_out_of_sync_hooked, 1);
}

static void install_launch_map_hook(void) {
    if (InterlockedCompareExchange(&g_launch_map_hooked, 0, 0) || !g_sim_base || !g_sim) return;
    uint8_t *fn = (uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->launch_map_fn);
    uint8_t *tramp = (uint8_t *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return;
    size_t stolen = 0;
    if (g_sim->launch_map_cu5_prologue) {
        /* CU5 at 0xfc10:
         *   mov [rsp+0x10], rdx      (5) 48 89 54 24 10
         *   mov [rsp+0x08], rcx      (5) 48 89 4C 24 08
         *   push rbp                 (1) 55
         *   lea rbp, [rsp-0xfbb0]    (8) 48 8D AC 24 50 04 FF FF
         * Total 19 bytes, no RIP-relative operands.
         */
        static const uint8_t kExpectedCu5[19] = {
            0x48, 0x89, 0x54, 0x24, 0x10,
            0x48, 0x89, 0x4C, 0x24, 0x08,
            0x55,
            0x48, 0x8D, 0xAC, 0x24, 0x50, 0x04, 0xFF, 0xFF
        };
        if (memcmp(fn, kExpectedCu5, sizeof(kExpectedCu5)) != 0) {
            VirtualFree(tramp, 0, MEM_RELEASE);
            return;
        }
        stolen = sizeof(kExpectedCu5);
        memcpy(tramp, kExpectedCu5, stolen);
        uint8_t *j = tramp + stolen;
        j[0] = 0xFF;
        j[1] = 0x25;
        memset(j + 2, 0, 4);
        *(uint8_t **)(j + 6) = fn + stolen;
    } else {
        static const uint8_t kExpected[15] = {
            0x48, 0x89, 0x54, 0x24, 0x10,
            0x48, 0x89, 0x4C, 0x24, 0x08,
            0xB8, 0xA8, 0xFC, 0x00, 0x00
        };
        if (memcmp(fn, kExpected, sizeof(kExpected)) != 0) {
            VirtualFree(tramp, 0, MEM_RELEASE);
            return;
        }
        stolen = sizeof(kExpected);
        memcpy(tramp, kExpected, stolen);
        uint8_t *j = tramp + stolen;
        j[0] = 0xFF;
        j[1] = 0x25;
        memset(j + 2, 0, 4);
        *(uint8_t **)(j + 6) = fn + stolen;
    }

    DWORD old = 0;
    if (!VirtualProtect(fn, stolen, PAGE_EXECUTE_READWRITE, &old)) {
        VirtualFree(tramp, 0, MEM_RELEASE);
        return;
    }
    uint8_t patch[24];
    memset(patch, 0x90, sizeof(patch));
    patch[0] = 0xFF;
    patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = (void *)(uintptr_t)theater_launch_map_hook;
    memcpy(fn, patch, stolen);
    VirtualProtect(fn, stolen, old, &old);
    FlushInstructionCache(GetCurrentProcess(), fn, stolen);

    g_orig_launch_map = (launch_map_fn)(uintptr_t)tramp;
    InterlockedExchange(&g_launch_map_hooked, 1);
}

static void install_rdata_slot_hook(
    uint32_t slot_rva,
    uint32_t expected_rva,
    void *hook_fn,
    void ***out_slot,
    void **out_orig,
    volatile LONG *out_flag
);

static void *__fastcall theater_pool1_alloc(void *self, size_t size) {
    (void)self;
    if (!g_sim_base || !g_sim) return NULL;
    physical_alloc_fn palloc = (physical_alloc_fn)blam_cu4_ptr(g_sim_base, g_sim->physical_alloc);
    uint8_t *raw = (uint8_t *)palloc(1u, size + 0x10000u);
    if (!raw) return NULL;
    uintptr_t aligned = ((uintptr_t)raw + 0x10000u) & ~(uintptr_t)0xFFFFu;
    uint64_t delta = (uint64_t)(aligned - (uintptr_t)raw);
    *(uint64_t *)(aligned - 0x10u) = (uint64_t)size;
    *(uint64_t *)(aligned - 0x08u) = delta;
    return (void *)aligned;
}

static void __fastcall theater_pool1_free(void *self, void *ptr) {
    (void)self;
    if (!ptr || !g_sim_base || !g_sim) return;
    uint8_t *p = (uint8_t *)ptr;
    uint64_t delta = *(const uint64_t *)(p - 8u);
    physical_free_fn pfree = (physical_free_fn)blam_cu4_ptr(g_sim_base, g_sim->physical_free);
    pfree(1u, p - delta);
}

static uint8_t *alloc_near_sim(void) {
    if (!g_sim_base) return NULL;
    const uintptr_t max_dist = 0x60000000ULL; /* 1.5 GiB within rel32 reach */
    uintptr_t start_up = g_sim_base + 0x03000000ULL;
    for (uintptr_t addr = start_up; addr >= start_up && (addr - g_sim_base) < max_dist; addr += 0x10000ULL) {
        void *p = VirtualAlloc((LPVOID)addr, 4096u, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        if (p) return (uint8_t *)p;
    }
    uintptr_t min_down = g_sim_base > max_dist ? (g_sim_base - max_dist) : 0x10000ULL;
    for (uintptr_t addr = (g_sim_base & ~(uintptr_t)0xFFFFULL) - 0x10000ULL; addr >= min_down; addr -= 0x10000ULL) {
        void *p = VirtualAlloc((LPVOID)addr, 4096u, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        if (p) return (uint8_t *)p;
        if (addr < 0x10000ULL) break;
    }
    return NULL;
}

static int install_film_allocator(void) {
    /* CU5 shutdown releases existing pool-0 blocks through this table.
       Replacing the free slot sends them to pool 1 and aborts teardown. */
    if (!g_sim->film_alloc_vt_alloc) return 1;
    install_rdata_slot_hook(
        g_sim->film_alloc_vt_alloc,
        g_sim->film_alloc_orig_alloc,
        (void *)(uintptr_t)theater_pool1_alloc,
        &g_film_alloc_slot,
        &g_orig_film_alloc,
        &g_film_alloc_hooked
    );
    install_rdata_slot_hook(
        g_sim->film_alloc_vt_free,
        g_sim->film_alloc_orig_free,
        (void *)(uintptr_t)theater_pool1_free,
        &g_film_free_slot,
        &g_orig_film_free,
        &g_film_free_hooked
    );

    return InterlockedCompareExchange(&g_film_alloc_hooked, 0, 0) &&
           InterlockedCompareExchange(&g_film_free_hooked, 0, 0);
}

static void install_pool1_redirect(void) {
    if (InterlockedCompareExchange(&g_pool_patch_ok, 0, 0) || !g_sim_base || !g_sim) return;

    uint8_t *site_alloc = (uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->film_buf_alloc_call);
    uint8_t *site_free  = (uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->film_buf_free_call);
    if (memcmp(site_alloc, g_sim->expect_alloc_call, 5) != 0 ||
        memcmp(site_free, g_sim->expect_free_call, 5) != 0) {
        return;
    }
    if (!install_film_allocator()) return;

    uint8_t *relay = alloc_near_sim();
    if (!relay) return;

    uint8_t *stub_alloc = relay + 0u;
    uint8_t *stub_free  = relay + 32u;

    int64_t rel_alloc = (int64_t)(stub_alloc - (site_alloc + 5u));
    int64_t rel_free  = (int64_t)(stub_free - (site_free + 5u));
    if (rel_alloc < INT32_MIN || rel_alloc > INT32_MAX || rel_free < INT32_MIN || rel_free > INT32_MAX) {
        VirtualFree(relay, 0, MEM_RELEASE);
        return;
    }

    /* mov ecx, 1 ; jmp qword ptr [rip+0] <target> */
    stub_alloc[0] = 0xB9;
    *(uint32_t *)(stub_alloc + 1) = 1u;
    stub_alloc[5] = 0xFF;
    stub_alloc[6] = 0x25;
    memset(stub_alloc + 7, 0, 4);
    *(uint64_t *)(stub_alloc + 11) = (uint64_t)(uintptr_t)blam_cu4_ptr(g_sim_base, g_sim->physical_alloc);

    stub_free[0] = 0xB9;
    *(uint32_t *)(stub_free + 1) = 1u;
    stub_free[5] = 0xFF;
    stub_free[6] = 0x25;
    memset(stub_free + 7, 0, 4);
    *(uint64_t *)(stub_free + 11) = (uint64_t)(uintptr_t)blam_cu4_ptr(g_sim_base, g_sim->physical_free);

    FlushInstructionCache(GetCurrentProcess(), relay, 64u);

    DWORD old_alloc = 0, old_free = 0;
    if (!VirtualProtect(site_alloc, 5u, PAGE_EXECUTE_READWRITE, &old_alloc)) {
        return;
    }
    if (!VirtualProtect(site_free, 5u, PAGE_EXECUTE_READWRITE, &old_free)) {
        VirtualProtect(site_alloc, 5u, old_alloc, &old_alloc);
        return;
    }
    *(int32_t *)(site_alloc + 1) = (int32_t)rel_alloc;
    *(int32_t *)(site_free + 1)  = (int32_t)rel_free;
    VirtualProtect(site_free, 5u, old_free, &old_free);
    VirtualProtect(site_alloc, 5u, old_alloc, &old_alloc);
    FlushInstructionCache(GetCurrentProcess(), site_alloc, 5u);
    FlushInstructionCache(GetCurrentProcess(), site_free, 5u);

    InterlockedExchange(&g_pool_patch_ok, 1);
}

static void install_quit_safety_patch(void) {
    if (!g_sim_base || !g_sim || !g_sim->quit_mode_check_jne) return;
    static const uint8_t kShipped[6] = { 0x0F, 0x85, 0x0D, 0x05, 0x00, 0x00 };
    static const uint8_t kPatched[6] = { 0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00 };
    uint8_t *site = (uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->quit_mode_check_jne);
    if (memcmp(site, kShipped, sizeof(kShipped)) != 0) return;
    DWORD old = 0;
    if (VirtualProtect(site, sizeof(kShipped), PAGE_EXECUTE_READWRITE, &old)) {
        memcpy(site, kPatched, sizeof(kPatched));
        VirtualProtect(site, sizeof(kShipped), old, &old);
        FlushInstructionCache(GetCurrentProcess(), site, sizeof(kShipped));
    }
}

static void remove_director_hook(void) {
    remove_rdata_slot_hook(
        g_dir_slot,
        g_orig_dir_update,
        (void *)(uintptr_t)theater_director_update_hook,
        &g_dir_hooked
    );
}

static void remove_recorder_hooks(void) {
    remove_rdata_slot_hook(
        g_sim_dispose_slot,
        g_orig_sim_dispose,
        (void *)(uintptr_t)theater_sim_dispose_old_map_hook,
        &g_sim_dispose_hooked
    );
    remove_rdata_slot_hook(
        g_sim_init_slot,
        g_orig_sim_init,
        (void *)(uintptr_t)theater_sim_init_new_map_hook,
        &g_sim_init_hooked
    );
}

static int resolve_sim(void) {
    HMODULE sim = GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    if (g_sim_base) return g_sim_base == (uintptr_t)sim;
    uint32_t ts = read_pe_timestamp(sim);
    const theater_sim_profile_t *prof = find_theater_profile(ts);
    if (!prof) {
        return 0;
    }
    const unsigned char *base = (const unsigned char *)sim;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    IMAGE_DATA_DIRECTORY dir_tls = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
    if (dir_tls.VirtualAddress) {
        const IMAGE_TLS_DIRECTORY64 *tls_dir = (const IMAGE_TLS_DIRECTORY64 *)(base + dir_tls.VirtualAddress);
        if (tls_dir->AddressOfIndex) {
            g_tls_index = *(const unsigned *)(uintptr_t)tls_dir->AddressOfIndex;
        }
    }
    g_sim = prof;
    g_sim_base = (uintptr_t)sim;
    g_sim_ts = ts;
    install_director_hook();
    install_recorder_hooks();
    install_set_out_of_sync_hook();
    install_launch_map_hook();
    install_pool1_redirect();
    install_quit_safety_patch();
    return 1;
}

static void load_settings(void) {
    MjolnirReplayPolicy pol = mjolnir_replay_default_policy();
    uint32_t preroll_secs = 3u;
    int auto_rec = 1;
    char cfg_path[MAX_PATH];
    if (mjolnir_settings_path_from_address((const void *)&load_settings, "MJOLNIRTheater", cfg_path, sizeof(cfg_path))) {
        MjolnirModSettings cfg;
        if (mjolnir_settings_load_file(&cfg, cfg_path)) {
            auto_rec = mjolnir_settings_get_bool(&cfg, "auto_record_matches", 1);
            /* Older settings could contain a saved default. Require an explicit opt-in. */
            pol.auto_upload_enabled = mjolnir_settings_get_bool(&cfg, "share_public_replays", 0);
            double mb = mjolnir_settings_get_number(&cfg, "auto_upload_max_mb", 4.0);
            if (mb >= 0.0 && mb <= 24.0) {
                pol.auto_upload_max_bytes = (uint64_t)(mb * 1024.0 * 1024.0);
            }
            double pr = mjolnir_settings_get_number(&cfg, "bookmark_preroll_secs", 3.0);
            if (pr >= 0.0 && pr <= 30.0) {
                preroll_secs = (uint32_t)pr;
            }
            mjolnir_settings_free(&cfg);
        }
    }
    InterlockedExchange(&g_auto_record, auto_rec ? 1 : 0);
    ensure_lock();
    EnterCriticalSection(&g_lock);
    g_policy = pol;
    g_recording = auto_rec ? 1 : 0;
    mjolnir_theater_bookmarks_init(&g_bookmarks, preroll_secs * 60u);
    LeaveCriticalSection(&g_lock);
}

static int send_cat4_command(uint32_t subtype, const void *payload) {
    if (!resolve_sim() || !g_sim) return 0;
    void *const *shell_slot = (void *const *)blam_cu4_ptr(g_sim_base, g_sim->g_blam_engine_shell);
    void *shell = *shell_slot;
    if (!shell) return 0;
    void *embedded = (void *)((uintptr_t)shell + MJOLNIR_THEATER_SHELL_EMBEDDED_QUEUE_OFFSET);
    queue_cat4_fn fn = (queue_cat4_fn)blam_cu4_ptr(g_sim_base, g_sim->queue_push_cat4);
    fn(embedded, subtype, payload);
    return 1;
}

static void read_status_snapshot(MjolnirTheaterControlState *out_st, float *out_speed) {
    memset(out_st, 0, sizeof(*out_st));
    *out_speed = 1.0f;
    if (!resolve_sim() || !g_sim) {
        out_st->film_open_state = -1;
        out_st->playback_gate_tick = -1;
        return;
    }
    out_st->current_tick = *(const int32_t *)blam_cu4_ptr(g_sim_base, g_sim->game_engine_g_tick);
    out_st->film_open_state = *(const int32_t *)blam_cu4_ptr(g_sim_base, g_sim->film_open_state);
    *out_speed = *(const float *)blam_cu4_ptr(g_sim_base, g_sim->playback_speed);
    out_st->paused_or_blocked = *(const uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->playback_paused);
    out_st->seeking = *(const uint8_t *)blam_cu4_ptr(g_sim_base, g_sim->playback_seeking);
    out_st->playback_gate_tick = *(const int32_t *)blam_cu4_ptr(g_sim_base, g_sim->playback_end_tick);
    out_st->game_options_valid = 1;
    out_st->mode = (out_st->film_open_state == 0) ? (uint8_t)MJOLNIR_FILM_LOCAL_PLAYBACK : (uint8_t)MJOLNIR_FILM_NONE;
    out_st->film_subsystem_active = (out_st->film_open_state == 0) ? 1u : 0u;
}

static void get_saved_dir_suffix(char *out, size_t cap) {
    out[0] = '\0';
    const char *cmd = GetCommandLineA();
    const char *at = cmd ? strstr(cmd, "-saveddirsuffix=") : NULL;
    if (!at) return;
    at += strlen("-saveddirsuffix=");
    size_t k = 0u;
    while (at[k] && at[k] != ' ' && at[k] != '"' && k + 1u < cap) {
        out[k] = at[k];
        k++;
    }
    out[k] = '\0';
}

static void scan_dir_latest_film(const char *dir, char *best_path, size_t best_cap, ULARGE_INTEGER *best_time) {
    if (!dir || !dir[0]) return;
    char pattern[MAX_PATH];
    snprintf(pattern, sizeof(pattern), "%s\\*.film*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) continue;
        if (!mjolnir_theater_is_film_filename(fd.cFileName)) continue;
        ULARGE_INTEGER ft;
        ft.LowPart = fd.ftLastWriteTime.dwLowDateTime;
        ft.HighPart = fd.ftLastWriteTime.dwHighDateTime;
        if (!best_path[0] || ft.QuadPart > best_time->QuadPart) {
            best_time->QuadPart = ft.QuadPart;
            snprintf(best_path, best_cap, "%s\\%s", dir, fd.cFileName);
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);
}

static int find_latest_film(char *out_path, size_t cap) {
    ULARGE_INTEGER best_time;
    best_time.QuadPart = 0;
    out_path[0] = 0;
    const char *local_app = getenv("LOCALAPPDATA");
    if (local_app) {
        char suffix[64];
        get_saved_dir_suffix(suffix, sizeof(suffix));
        if (suffix[0]) {
            char suffixed_dir[MAX_PATH];
            snprintf(suffixed_dir, sizeof(suffixed_dir), "%s\\Meteorite\\Saved_%s\\BlamData\\autosave", local_app, suffix);
            scan_dir_latest_film(suffixed_dir, out_path, cap, &best_time);
        }
        char autosave_dir[MAX_PATH];
        snprintf(autosave_dir, sizeof(autosave_dir), "%s\\Meteorite\\Saved\\BlamData\\autosave", local_app);
        scan_dir_latest_film(autosave_dir, out_path, cap, &best_time);

        char saved_films[MAX_PATH];
        snprintf(saved_films, sizeof(saved_films), "%s\\HaloCampaignEvolved\\Saved\\SavedFilms", local_app);
        scan_dir_latest_film(saved_films, out_path, cap, &best_time);
    }
    find_dir();
    if (g_dir[0]) {
        char mod_films[MAX_PATH];
        snprintf(mod_films, sizeof(mod_films), "%sfilms", g_dir);
        scan_dir_latest_film(mod_films, out_path, cap, &best_time);
    }
    return out_path[0] != 0;
}

typedef struct ListedFilmItem {
    char     film_name[128];
    char     path[MAX_PATH];
    uint64_t bytes;
    uint64_t mtime;
    MjolnirFilmHeaderInfo hdr;
    uint32_t bookmark_count;
    char     replay_id[80];
    char     replay_url[256];
} ListedFilmItem;

static uint32_t count_bookmarks_sidecar(const char *film_path) {
    MjolnirTheaterBookmarkList list;
    parse_bookmarks_sidecar(film_path, &list, 180u);
    return list.count;
}

static void read_uploaded_sidecar(const char *film_path, char *out_id, size_t id_cap, char *out_url, size_t url_cap) {
    out_id[0] = '\0';
    out_url[0] = '\0';
    char up_path[MAX_PATH];
    snprintf(up_path, sizeof(up_path), "%s.uploaded.json", film_path);
    FILE *f = fopen(up_path, "rb");
    if (!f) return;
    char text[1024];
    size_t n = fread(text, 1, sizeof(text) - 1u, f);
    fclose(f);
    text[n] = '\0';
    extract_json_str(text, "id", out_id, id_cap);
    extract_json_str(text, "url", out_url, url_cap);
}

static void write_uploaded_sidecar(const char *film_path, const char *replay_id, const char *replay_url) {
    if (!film_path || !film_path[0] || !replay_id || !replay_id[0]) return;
    char up_path[MAX_PATH], tmp_path[MAX_PATH];
    snprintf(up_path, sizeof(up_path), "%s.uploaded.json", film_path);
    snprintf(tmp_path, sizeof(tmp_path), "%s.uploaded.json.tmp", film_path);
    char esc_id[160], esc_url[520];
    mjolnir_theater_json_escape(replay_id, esc_id, sizeof(esc_id));
    mjolnir_theater_json_escape(replay_url, esc_url, sizeof(esc_url));
    char json[768];
    snprintf(json, sizeof(json), "{\"id\":\"%s\",\"url\":\"%s\"}\n", esc_id, esc_url);
    FILE *f = fopen(tmp_path, "wb");
    if (!f) return;
    fwrite(json, 1, strlen(json), f);
    fclose(f);
    MoveFileExA(tmp_path, up_path, MOVEFILE_REPLACE_EXISTING);
}

static void collect_dir_films(const char *dir, ListedFilmItem *items, uint32_t *count) {
    if (!dir || !dir[0] || !items || !count) return;
    char pattern[MAX_PATH];
    snprintf(pattern, sizeof(pattern), "%s\\*.film*", dir);
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    if (h == INVALID_HANDLE_VALUE) return;
    do {
        if (fd.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) continue;
        int packed = mjolnir_theater_is_archive(fd.cFileName);
        if (!packed && !mjolnir_theater_is_film_filename(fd.cFileName)) continue;
        if (strlen(fd.cFileName) >= sizeof(items[0].film_name) ||
            strlen(dir) + 1 + strlen(fd.cFileName) >= sizeof(items[0].path)) continue;
        /* Windows enumerates by name on NTFS. Bound the header work to
           the most recent recordings across folders, not the first names. */
        uint32_t oldest = 0u;
        int dup = 0;
        for (uint32_t i = 0u; i < *count; i++) {
            if (_stricmp(items[i].film_name, fd.cFileName) == 0) {
                dup = 1;
                break;
            }
            if (items[i].mtime < items[oldest].mtime ||
                (items[i].mtime == items[oldest].mtime && strcmp(items[i].film_name, items[oldest].film_name) > 0))
                oldest = i;
        }
        if (dup) continue;
        ULARGE_INTEGER sz, ft;
        sz.LowPart = fd.nFileSizeLow;
        sz.HighPart = fd.nFileSizeHigh;
        ft.LowPart = fd.ftLastWriteTime.dwLowDateTime;
        ft.HighPart = fd.ftLastWriteTime.dwHighDateTime;
        uint32_t index = *count;
        if (index < MJOLNIR_THEATER_MAX_LISTED_FILMS) {
            (*count)++;
        } else {
            if (ft.QuadPart < items[oldest].mtime ||
                (ft.QuadPart == items[oldest].mtime && strcmp(fd.cFileName, items[oldest].film_name) >= 0))
                continue;
            index = oldest;
        }
        ListedFilmItem *it = &items[index];
        snprintf(it->film_name, sizeof(it->film_name), "%s", fd.cFileName);
        snprintf(it->path, sizeof(it->path), "%s\\%s", dir, fd.cFileName);
        it->bytes = sz.QuadPart;
        it->mtime = ft.QuadPart;
    } while (FindNextFileA(h, &fd));
    FindClose(h);
}

static void describe_film(ListedFilmItem *it) {
    int packed = mjolnir_theater_is_archive(it->film_name);
    FILE *f = fopen(it->path, "rb");
    if (f) {
        uint8_t *hdr = (uint8_t *)malloc((size_t)BLAM_CU4_SAVED_FILM_HEADER_BYTES);
        if (hdr) {
            size_t got = packed ? read_film_archive(f, hdr, BLAM_CU4_SAVED_FILM_HEADER_BYTES, 1)
                                : fread(hdr, 1u, BLAM_CU4_SAVED_FILM_HEADER_BYTES, f);
            if (got > BLAM_CU4_SAVED_FILM_HEADER_BYTES) got = BLAM_CU4_SAVED_FILM_HEADER_BYTES;
            mjolnir_theater_parse_film_header(hdr, got, it->film_name, &it->hdr);
            if (it->hdr.valid && !it->hdr.recorded[0]) {
                ULARGE_INTEGER stamp;
                stamp.QuadPart = it->mtime;
                FILETIME written = {stamp.LowPart, stamp.HighPart}, local;
                SYSTEMTIME st;
                if (FileTimeToLocalFileTime(&written, &local) && FileTimeToSystemTime(&local, &st)) {
                    snprintf(it->hdr.recorded, sizeof(it->hdr.recorded), "%04u-%02u-%02u %02u:%02u",
                             st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute);
                }
            }
            free(hdr);
        }
        fclose(f);
    }
    it->bookmark_count = count_bookmarks_sidecar(it->path);
    read_uploaded_sidecar(it->path, it->replay_id, sizeof(it->replay_id), it->replay_url, sizeof(it->replay_url));
}

static int compare_film_items_desc(const void *a, const void *b) {
    const ListedFilmItem *ia = (const ListedFilmItem *)a;
    const ListedFilmItem *ib = (const ListedFilmItem *)b;
    if (ib->mtime > ia->mtime) return 1;
    if (ib->mtime < ia->mtime) return -1;
    return strcmp(ia->film_name, ib->film_name);
}

static void collect_profile_films(const char *root, const char *suffix, ListedFilmItem *items, uint32_t *count) {
    static const char *folders[] = { "PersistentDownloadDir\\SavedFilms", "BlamData\\autosave" };
    for (size_t i = 0; i < sizeof(folders) / sizeof(folders[0]); i++) {
        char path[MAX_PATH];
        int n = snprintf(path, sizeof(path), "%s\\Saved%s%s\\%s", root, suffix[0] ? "_" : "", suffix, folders[i]);
        if (n > 0 && n < MAX_PATH) collect_dir_films(path, items, count);
    }
}

static const char *k_film_roots[] = {
    "Meteorite", "Packages\\Microsoft.198377053870B_8wekyb3d8bbwe\\LocalCache\\Local\\Meteorite"
};

/* Every film the browser can show, newest first. */
static uint32_t collect_films(ListedFilmItem *items) {
    uint32_t count = 0u;
    const char *local_app = getenv("LOCALAPPDATA");
    if (local_app) {
        char suffix[64];
        get_saved_dir_suffix(suffix, sizeof(suffix));
        for (size_t i = 0; i < sizeof(k_film_roots) / sizeof(k_film_roots[0]); i++) {
            char root[MAX_PATH];
            int n = snprintf(root, sizeof(root), "%s\\%s", local_app, k_film_roots[i]);
            if (n <= 0 || n >= MAX_PATH) continue;
            if (suffix[0]) collect_profile_films(root, suffix, items, &count);
            collect_profile_films(root, "", items, &count);
        }

        char saved_films[MAX_PATH];
        snprintf(saved_films, sizeof(saved_films), "%s\\HaloCampaignEvolved\\Saved\\SavedFilms", local_app);
        collect_dir_films(saved_films, items, &count);
    }
    find_dir();
    if (g_dir[0]) {
        char mod_films[MAX_PATH];
        snprintf(mod_films, sizeof(mod_films), "%sfilms", g_dir);
        collect_dir_films(mod_films, items, &count);
    }
    if (count > 1u) {
        qsort(items, count, sizeof(ListedFilmItem), compare_film_items_desc);
    }
    return count;
}

/* The folders this game itself saves films in, not another copy's. */
static uint32_t collect_own_films(ListedFilmItem *items) {
    uint32_t count = 0u;
    char suffix[64], root[MAX_PATH];
    const char *local_app = getenv("LOCALAPPDATA");
    get_saved_dir_suffix(suffix, sizeof(suffix));
    for (size_t i = 0; local_app && i < sizeof(k_film_roots) / sizeof(k_film_roots[0]); i++) {
        int n = snprintf(root, sizeof(root), "%s\\%s", local_app, k_film_roots[i]);
        if (n > 0 && n < MAX_PATH) collect_profile_films(root, suffix, items, &count);
    }
    if (count > 1u) qsort(items, count, sizeof(ListedFilmItem), compare_film_items_desc);
    return count;
}

static void hear_host(void) {
    /* While a match records: the host's own account of it, which MJOLNIRLobby
       writes for a client. A player who joined late noted other settings. */
    static uint64_t next_look = 0u;
    char line[sizeof(g_match_line)];
    if (!InterlockedCompareExchange(&g_match_recording_active, 0, 0) || GetTickCount64() < next_look) return;
    next_look = GetTickCount64() + 1000u;
    size_t got = read_note("match_stamp_host.txt", line, sizeof(line));
    size_t map = strcspn(line, "\t");
    if (!map || !line[map] || line[got - 1u] != '\n') return;
    EnterCriticalSection(&g_lock);
    if (_strnicmp(line, g_match_line, map + 1u) == 0) memcpy(g_match_line, line, got + 1u);
    LeaveCriticalSection(&g_lock);
}

/* After a match: once its film is on disk, save the match's settings beside
   it. The film is the first one on its map written between the match's start
   and shortly after its end, so a match that saved none leaves the next
   match's film alone. CU5 writes a raw film to autosave first, packs it and
   deletes it, so a raw one counts only once it has stayed. Looks once a
   second. Not reentrant: Theater, the lobby and the launcher's helper all
   poll. */
static void find_and_stamp(void) {
    static uint64_t next_look = 0u;
    const uint64_t second = 10000000u; /* in FILETIME units */
    char line[sizeof(g_due_line)], map[33];
    EnterCriticalSection(&g_lock);
    uint64_t until = g_due_until, started = g_due_started, ended = g_due_ended;
    memcpy(line, g_due_line, sizeof(line));
    LeaveCriticalSection(&g_lock);
    if (!until || GetTickCount64() < next_look) return;
    next_look = GetTickCount64() + 1000u;
    size_t len = strcspn(line, "\t");
    int done = !line[len] || len == 0u || len >= sizeof(map) || GetTickCount64() > until;
    if (!done) {
        memcpy(map, line, len);
        map[len] = '\0';
        ListedFilmItem *items = (ListedFilmItem *)calloc(MJOLNIR_THEATER_MAX_LISTED_FILMS, sizeof(ListedFilmItem));
        if (!items) return;
        uint32_t count = collect_own_films(items);
        FILETIME ft;
        GetSystemTimeAsFileTime(&ft);
        uint64_t now = ((uint64_t)ft.dwHighDateTime << 32) | ft.dwLowDateTime;
        for (uint32_t i = count; i > 0u && !done; i--) {
            ListedFilmItem *it = &items[i - 1u];
            if (it->mtime < started || it->mtime > ended + 15u * second) continue;
            if (!mjolnir_theater_is_archive(it->film_name) && now < ended + 20u * second) continue;
            describe_film(it);
            if (it->replay_url[0] || !it->hdr.valid || _stricmp(it->hdr.map_code, map) != 0) continue;
            done = mjolnir_film_write_stamp(it->path, line);
        }
        free(items);
    }
    if (!done) return;
    EnterCriticalSection(&g_lock);
    if (g_due_until == until) g_due_until = 0u; /* unless another match finished meanwhile */
    LeaveCriticalSection(&g_lock);
}

static void stamp_finished_film(void) {
    ensure_lock();
    if (InterlockedCompareExchange(&g_stamping, 1, 0) != 0) return;
    hear_host();
    find_and_stamp();
    InterlockedExchange(&g_stamping, 0);
}

static void list_films_to_json(void) {
    ListedFilmItem *items = (ListedFilmItem *)calloc(MJOLNIR_THEATER_MAX_LISTED_FILMS, sizeof(ListedFilmItem));
    if (!items) return;
    uint32_t count = collect_films(items);
    char runtime[40];
    mjolnir_film_runtime(NULL, runtime, sizeof(runtime));

    /* Even a full page of long escaped paths and player names must fit. */
    size_t cap = 128u + (size_t)count * 3072u;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        free(items);
        return;
    }
    size_t pos = 0u;
    int head = snprintf(buf, cap, "{\"count\":%u,\"runtime\":\"%s\",\"films\":[", count, runtime);
    if (head > 0 && (size_t)head < cap) {
        pos = (size_t)head;
        for (uint32_t i = 0u; i < count; i++) {
            describe_film(&items[i]);
            const ListedFilmItem *it = &items[i];
            char e_name[260], e_path[MAX_PATH * 2], e_map[66], e_gt[64], e_rec[260], e_pl[520], e_rid[160], e_rurl[520];
            mjolnir_theater_json_escape(it->film_name, e_name, sizeof(e_name));
            mjolnir_theater_json_escape(it->path, e_path, sizeof(e_path));
            mjolnir_theater_json_escape(it->hdr.map_code, e_map, sizeof(e_map));
            mjolnir_theater_json_escape(it->hdr.game_type, e_gt, sizeof(e_gt));
            mjolnir_theater_json_escape(it->hdr.recorded, e_rec, sizeof(e_rec));
            mjolnir_theater_json_escape(it->hdr.players, e_pl, sizeof(e_pl));
            mjolnir_theater_json_escape(it->replay_id, e_rid, sizeof(e_rid));
            mjolnir_theater_json_escape(it->replay_url, e_rurl, sizeof(e_rurl));
            mjolnir_film_runtime(it->path, runtime, sizeof(runtime));
            int n = snprintf(buf + pos, cap - pos,
                "%s{\"film_name\":\"%s\",\"path\":\"%s\",\"bytes\":%llu,"
                "\"valid\":%s,\"map_code\":\"%s\",\"game_type\":\"%s\","
                "\"tick_count\":%u,\"tick_rate\":%u,\"duration_ms\":%u,"
                "\"engine_index\":%u,\"recorded\":\"%s\",\"players\":\"%s\","
                "\"player_count\":%u,\"bookmarks\":%u,\"replay_id\":\"%s\",\"replay_url\":\"%s\",\"runtime\":\"%s\"}",
                i > 0u ? "," : "",
                e_name, e_path, (unsigned long long)it->bytes,
                it->hdr.valid ? "true" : "false",
                e_map, e_gt,
                it->hdr.tick_count, (unsigned)it->hdr.tick_rate, it->hdr.duration_ms,
                it->hdr.engine_index, e_rec, e_pl,
                (unsigned)it->hdr.player_count, it->bookmark_count, e_rid, e_rurl, runtime);
            if (n < 0 || pos + (size_t)n >= cap - 8u) break;
            pos += (size_t)n;
        }
        if (pos + 4u <= cap) {
            buf[pos++] = ']';
            buf[pos++] = '}';
            buf[pos++] = '\n';
            buf[pos] = '\0';
            ensure_lock();
            EnterCriticalSection(&g_file_lock);
            write_text_file("theater_films.json", buf);
            LeaveCriticalSection(&g_file_lock);
        }
    }
    free(buf);
    free(items);
}

static void publish_live_status(void) {
    MjolnirTheaterControlState st;
    float speed = 1.0f;
    read_status_snapshot(&st, &speed);
    ensure_lock();
    stamp_finished_film();

    LONG fin = InterlockedCompareExchange(&g_finalized_matches, 0, 0);
    LONG prev_fin = InterlockedCompareExchange(&g_published_finalized_matches, 0, 0);
    if (fin != prev_fin && InterlockedCompareExchange(&g_published_finalized_matches, fin, prev_fin) == prev_fin) {
        char latest_path[MAX_PATH];
        if (find_latest_film(latest_path, sizeof(latest_path))) {
            EnterCriticalSection(&g_lock);
            snprintf(g_last_film_name, sizeof(g_last_film_name), "%s", mjolnir_theater_basename(latest_path));
            LeaveCriticalSection(&g_lock);
            char line[MAX_PATH + 2];
            snprintf(line, sizeof(line), "%s\n", latest_path);
            EnterCriticalSection(&g_file_lock);
            write_text_file("last_film.txt", line);
            LeaveCriticalSection(&g_file_lock);
        }
    }

    int32_t total_ticks = 0;
    if (st.film_open_state == 0 && g_sim_base && g_sim) {
        int32_t hdr_ticks = *(const int32_t *)blam_cu4_ptr(g_sim_base, g_sim->film_length_ticks);
        if (hdr_ticks > 0) total_ticks = hdr_ticks;
    }

    MjolnirTheaterBookmarkList bm_snap;
    int32_t cam_mode = 2;
    int rec = 0;
    uint64_t raw_bytes = 0, comp_bytes = 0;
    char film_name[128], decision[48], upload_state[256], replay_id[80], replay_url[256], play_state[48], play_error[128];
    EnterCriticalSection(&g_lock);
    bm_snap = g_bookmarks;
    cam_mode = g_requested_camera_mode;
    rec = g_recording;
    raw_bytes = g_last_raw_bytes;
    comp_bytes = g_last_compressed_bytes;
    snprintf(film_name, sizeof(film_name), "%s", g_last_film_name);
    snprintf(decision, sizeof(decision), "%s", g_last_decision);
    snprintf(upload_state, sizeof(upload_state), "%s", g_last_upload_state);
    snprintf(replay_id, sizeof(replay_id), "%s", g_last_replay_id);
    snprintf(replay_url, sizeof(replay_url), "%s", g_last_replay_url);
    snprintf(play_state, sizeof(play_state), "%s", g_play_state);
    snprintf(play_error, sizeof(play_error), "%s", g_play_error);
    LeaveCriticalSection(&g_lock);

    size_t cap = 8192u;
    char *buf = (char *)malloc(cap);
    if (!buf) return;
    char esc_film[260], esc_dec[100], esc_up[520], esc_id[160], esc_url[520], esc_ps[100], esc_pe[260];
    mjolnir_theater_json_escape(film_name, esc_film, sizeof(esc_film));
    mjolnir_theater_json_escape(decision, esc_dec, sizeof(esc_dec));
    mjolnir_theater_json_escape(upload_state, esc_up, sizeof(esc_up));
    mjolnir_theater_json_escape(replay_id, esc_id, sizeof(esc_id));
    mjolnir_theater_json_escape(replay_url, esc_url, sizeof(esc_url));
    mjolnir_theater_json_escape(play_state, esc_ps, sizeof(esc_ps));
    mjolnir_theater_json_escape(play_error, esc_pe, sizeof(esc_pe));

    LONG dir_hooked = InterlockedCompareExchange(&g_dir_hooked, 0, 0);
    LONG rec_hooked = InterlockedCompareExchange(&g_sim_init_hooked, 0, 0);
    LONG sync_hooked = InterlockedCompareExchange(&g_out_of_sync_hooked, 0, 0);
    LONG launch_hooked = InterlockedCompareExchange(&g_launch_map_hooked, 0, 0);
    LONG pool_ok = InterlockedCompareExchange(&g_pool_patch_ok, 0, 0);
    LONG rec_active = InterlockedCompareExchange(&g_match_recording_active, 0, 0);
    LONG live_fm = g_live_film_mode;
    LONG live_cam = g_live_camera_mode;
    int32_t world_type = -1;
    if (g_sim_base && g_sim) {
        const uint8_t *world = *(const uint8_t *const *)blam_cu4_ptr(g_sim_base, g_sim->g_simulation_world);
        if (world) {
            world_type = *(const int32_t *)(world + 0x10u);
        }
    }
    int playback_active = (st.film_open_state == 0 && (live_fm == 1 || live_fm == 2 || world_type == 2 || world_type == 5)) ? 1 : 0;
    int is_paused = (speed <= 0.001f) ? 1 : 0;
    int head = snprintf(buf, cap,
        "{\"sim_resolved\":%s,\"director_hooked\":%s,\"record_hooked\":%s,\"sync_hooked\":%s,\"launch_hooked\":%s,\"pool_redirected\":%s,"
        "\"match_recording_active\":%s,\"playback_active\":%s,"
        "\"finalized_matches\":%ld,\"saved_film_mode\":%ld,\"live_camera_mode\":%ld,"
        "\"timestamp\":\"0x%08x\",\"film_open\":%s,\"recording\":%s,\"tick\":%d,\"total_ticks\":%d,"
        "\"speed\":%.3f,\"paused\":%s,\"revert_ended\":%s,\"seeking\":%s,\"camera_mode\":%d,"
        "\"play_state\":\"%s\",\"play_error\":\"%s\","
        "\"film_name\":\"%s\",\"raw_bytes\":%llu,\"compressed_bytes\":%llu,\"bookmarks\":%u,"
        "\"last_decision\":\"%s\",\"upload_state\":\"%s\",\"last_replay_id\":\"%s\",\"last_replay_url\":\"%s\","
        "\"recent_bookmarks\":[",
        g_sim_base ? "true" : "false",
        dir_hooked ? "true" : "false",
        rec_hooked ? "true" : "false",
        sync_hooked ? "true" : "false",
        launch_hooked ? "true" : "false",
        pool_ok ? "true" : "false",
        rec_active ? "true" : "false",
        playback_active ? "true" : "false",
        (long)fin,
        (long)live_fm,
        (long)live_cam,
        g_sim_ts,
        st.film_open_state == 0 ? "true" : "false",
        rec ? "true" : "false",
        st.current_tick,
        total_ticks,
        speed,
        is_paused ? "true" : "false",
        st.paused_or_blocked ? "true" : "false",
        st.seeking ? "true" : "false",
        cam_mode,
        esc_ps,
        esc_pe,
        esc_film,
        (unsigned long long)raw_bytes,
        (unsigned long long)comp_bytes,
        bm_snap.count,
        esc_dec,
        esc_up,
        esc_id,
        esc_url);
    if (head > 0 && (size_t)head < cap) {
        size_t pos = (size_t)head;
        uint32_t start = bm_snap.count > 24u ? (bm_snap.count - 24u) : 0u;
        for (uint32_t i = start; i < bm_snap.count; i++) {
            const MjolnirTheaterBookmark *b = &bm_snap.items[i];
            char ek[64], el[160];
            mjolnir_theater_json_escape(b->kind[0] ? b->kind : "kill", ek, sizeof(ek));
            mjolnir_theater_json_escape(b->label[0] ? b->label : "Highlight", el, sizeof(el));
            int item = snprintf(buf + pos, cap - pos,
                "%s{\"t_ms\":%u,\"tick\":%u,\"kind\":\"%s\",\"label\":\"%s\",\"player_index\":%d}",
                i > start ? "," : "", b->t_ms, b->tick, ek, el, (int)b->player_index);
            if (item < 0 || pos + (size_t)item >= cap - 4u) break;
            pos += (size_t)item;
        }
        if (pos + 4u <= cap) {
            buf[pos++] = ']';
            buf[pos++] = '}';
            buf[pos++] = '\n';
            buf[pos] = '\0';
            EnterCriticalSection(&g_file_lock);
            write_text_file("theater_status.json", buf);
            LeaveCriticalSection(&g_file_lock);
        }
    }
    free(buf);
}

/* UE4SS's 500 ms async poll can outlive the game simulation. A cached
   base address is not a module reference. Take a short-lived reference
   across the snapshot, including the film header and world fields. */
static void publish_status(void) {
    HMODULE sim = NULL;
    if (!GetModuleHandleExA(0, "HaloSimulation_tag_release.dll", &sim)) return;
    if (!g_sim_base || g_sim_base == (uintptr_t)sim) publish_live_status();
    FreeLibrary(sim);
}

/* Launcher key lookup matching native/lobby/mjolnir_lobby.c so Lua stays credential-free. */
static void launcher_key(char *key, size_t size) {
    key[0] = 0;
    const char *appdata = getenv("APPDATA");
    if (!appdata) return;
    char path[MAX_PATH];
    snprintf(path, sizeof(path), "%s\\com.devnull9090.mjolnir-launcher\\hub_auth.json", appdata);
    FILE *f = fopen(path, "rb");
    if (!f) return;
    char text[8192];
    size_t n = fread(text, 1, sizeof(text) - 1, f);
    fclose(f);
    text[n] = 0;
    char *at = strstr(text, "\"key\"");
    if (!at || !(at = strchr(at + 5, '"'))) return;
    at++;
    size_t i = 0;
    while (at[i] && at[i] != '"' && i + 1 < size) {
        key[i] = at[i];
        i++;
    }
    key[i] = 0;
}

static int compute_sha256_hex(const uint8_t *data, size_t len, char out_hex[65]) {
    BCRYPT_ALG_HANDLE alg = NULL;
    BCRYPT_HASH_HANDLE hash = NULL;
    DWORD hash_len = 0, got = 0;
    uint8_t digest[32];
    int ok = 0;
    if (BCryptOpenAlgorithmProvider(&alg, BCRYPT_SHA256_ALGORITHM, NULL, 0) < 0) goto clean;
    if (BCryptGetProperty(alg, BCRYPT_HASH_LENGTH, (PUCHAR)&hash_len, sizeof(hash_len), &got, 0) < 0) goto clean;
    if (hash_len != 32) goto clean;
    if (BCryptCreateHash(alg, &hash, NULL, 0, NULL, 0, 0) < 0) goto clean;
    if (BCryptHashData(hash, (PUCHAR)data, (ULONG)len, 0) < 0) goto clean;
    if (BCryptFinishHash(hash, digest, 32, 0) < 0) goto clean;
    for (int i = 0; i < 32; i++) {
        snprintf(out_hex + i * 2, 3, "%02x", digest[i]);
    }
    out_hex[64] = 0;
    ok = 1;
clean:
    if (hash) BCryptDestroyHash(hash);
    if (alg) BCryptCloseAlgorithmProvider(alg, 0);
    return ok;
}

static DWORD winhttp_request(
    const char *method,
    const char *path,
    const char *content_type,
    const uint8_t *body,
    size_t body_len,
    char *reply,
    size_t reply_cap
) {
    wchar_t base[512], wpath[1024], url[2048], wmethod[16];
    const char *ovr = getenv("MJOLNIR_HUB_URL");
    if (!ovr || MultiByteToWideChar(CP_UTF8, 0, ovr, -1, base, 512) <= 0) wcscpy(base, HUB_DEFAULT);
    MultiByteToWideChar(CP_UTF8, 0, path, -1, wpath, 1024);
    MultiByteToWideChar(CP_UTF8, 0, method, -1, wmethod, 16);
    _snwprintf(url, 2048, L"%s%s", base, wpath);
    url[2047] = 0;

    URL_COMPONENTS parts;
    wchar_t host[256], object[2048];
    memset(&parts, 0, sizeof(parts));
    parts.dwStructSize = sizeof(parts);
    parts.lpszHostName = host;
    parts.dwHostNameLength = 256;
    parts.lpszUrlPath = object;
    parts.dwUrlPathLength = 2048;
    parts.dwExtraInfoLength = (DWORD)-1;
    if (!WinHttpCrackUrl(url, 0, 0, &parts)) return 0;
    if (parts.lpszExtraInfo && parts.dwExtraInfoLength) wcsncat(object, parts.lpszExtraInfo, parts.dwExtraInfoLength);

    HINTERNET s = WinHttpOpen(L"MJOLNIR-Theater/1", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!s) return 0;
    WinHttpSetTimeouts(s, 5000, 5000, 15000, 30000);
    HINTERNET c = WinHttpConnect(s, host, parts.nPort, 0);
    HINTERNET r = c ? WinHttpOpenRequest(c, wmethod, object, NULL, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES,
                                         parts.nScheme == INTERNET_SCHEME_HTTPS ? WINHTTP_FLAG_SECURE : 0) : NULL;
    DWORD status = 0;
    if (r) {
        char key[256];
        wchar_t hdrs[512];
        launcher_key(key, sizeof(key));
        if (key[0])
            _snwprintf(hdrs, 512, L"Content-Type: %S\r\nAuthorization: Bearer %S\r\n", content_type, key);
        else
            _snwprintf(hdrs, 512, L"Content-Type: %S\r\n", content_type);
        hdrs[511] = 0;
        SecureZeroMemory(key, sizeof(key));
        if (WinHttpSendRequest(r, hdrs, (DWORD)-1L, body_len ? (LPVOID)body : WINHTTP_NO_REQUEST_DATA, (DWORD)body_len, (DWORD)body_len, 0)
            && WinHttpReceiveResponse(r, NULL)) {
            DWORD sz = sizeof(status);
            WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX, &status, &sz, WINHTTP_NO_HEADER_INDEX);
            size_t total = 0;
            if (reply && reply_cap > 1) {
                DWORD avail = 0, got = 0;
                while (WinHttpQueryDataAvailable(r, &avail) && avail > 0 && total + 1 < reply_cap) {
                    DWORD chunk = avail;
                    if (total + chunk >= reply_cap) chunk = (DWORD)(reply_cap - 1 - total);
                    if (!WinHttpReadData(r, reply + total, chunk, &got) || got == 0) break;
                    total += got;
                }
                reply[total] = 0;
            }
        }
        SecureZeroMemory(hdrs, sizeof(hdrs));
    }
    if (r) WinHttpCloseHandle(r);
    if (c) WinHttpCloseHandle(c);
    if (s) WinHttpCloseHandle(s);
    return status;
}

typedef struct UploadJob {
    char file_path[MAX_PATH];
    char match_id[65];
    char map_code[8];
    char game_type[25];
    uint32_t duration_ms;
    uint32_t tick_rate;
    int is_public;
    int manual_share;
    int standalone_share;
} UploadJob;

static const char *decision_slug(MjolnirReplayUploadTier tier) {
    switch (tier) {
        case MJOLNIR_REPLAY_TIER_AUTO_UPLOAD:           return "auto_upload";
        case MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE: return "optional_manual_share";
        case MJOLNIR_REPLAY_TIER_TOO_SHORT_FOR_AUTO:    return "too_short_for_auto";
        case MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB:     return "too_large_for_hub";
        default:                                        return "empty";
    }
}

static int extract_json_str(const char *json, const char *key, char *out, size_t cap) {
    char pat[64];
    snprintf(pat, sizeof(pat), "\"%s\"", key);
    const char *p = strstr(json, pat);
    if (!p) return 0;
    p = strchr(p + strlen(pat), '"');
    if (!p) return 0;
    p++;
    size_t i = 0;
    while (p[i] && p[i] != '"' && i + 1 < cap) {
        out[i] = p[i];
        i++;
    }
    out[i] = 0;
    return i > 0;
}

static const char *parse_arg_path(const char *args, char *out, size_t cap) {
    if (!args || !out || cap == 0u) return NULL;
    while (*args == ' ' || *args == '\t') args++;
    if (!*args || *args == '\r' || *args == '\n') return NULL;
    if (*args == '"') {
        const char *start = args + 1;
        const char *endq = strchr(start, '"');
        if (!endq) return NULL;
        size_t len = (size_t)(endq - start);
        if (len == 0u || len >= cap) return NULL;
        memcpy(out, start, len);
        out[len] = '\0';
        return endq + 1;
    }
    size_t len = 0u;
    while (args[len] && args[len] != ' ' && args[len] != '\t' && args[len] != '\r' && args[len] != '\n') {
        if (len + 1u >= cap) return NULL;
        out[len] = args[len];
        len++;
    }
    if (len == 0u) return NULL;
    out[len] = '\0';
    return args + len;
}

static void build_replay_web_url(const char *rid, char *out, size_t cap) {
    if (!rid || !rid[0]) {
        if (cap) out[0] = '\0';
        return;
    }
    const char *ovr = getenv("MJOLNIR_HUB_URL");
    if (ovr && ovr[0]) {
        char base[256];
        snprintf(base, sizeof(base), "%s", ovr);
        char *api = strstr(base, "/api/v1");
        if (api) *api = '\0';
        size_t blen = strlen(base);
        while (blen > 0u && base[blen - 1u] == '/') base[--blen] = '\0';
        snprintf(out, cap, "%s/replays/%s", base, rid);
    } else {
        snprintf(out, cap, "%s/replays/%s", HUB_SITE_BASE, rid);
    }
}

static void set_upload_status(const char *decision, const char *upload_state, const char *replay_id, const char *replay_url) {
    ensure_lock();
    EnterCriticalSection(&g_lock);
    if (decision) snprintf(g_last_decision, sizeof(g_last_decision), "%s", decision);
    if (upload_state) snprintf(g_last_upload_state, sizeof(g_last_upload_state), "%s", upload_state);
    if (replay_id) snprintf(g_last_replay_id, sizeof(g_last_replay_id), "%s", replay_id);
    if (replay_url) snprintf(g_last_replay_url, sizeof(g_last_replay_url), "%s", replay_url);
    LeaveCriticalSection(&g_lock);
}

static void set_upload_metrics(const char *film_name, uint64_t raw_bytes, uint64_t compressed_bytes) {
    ensure_lock();
    EnterCriticalSection(&g_lock);
    if (film_name) snprintf(g_last_film_name, sizeof(g_last_film_name), "%s", film_name);
    g_last_raw_bytes = raw_bytes;
    g_last_compressed_bytes = compressed_bytes;
    LeaveCriticalSection(&g_lock);
}

static DWORD WINAPI upload_worker(LPVOID arg) {
    UploadJob *job = (UploadJob *)arg;
    if (strcmp(job->file_path, "AUTO") == 0) {
        if (!find_latest_film(job->file_path, sizeof(job->file_path))) {
            set_upload_status("none", "skipped:no_film_found", NULL, NULL);
            goto finish;
        }
    }

    FILE *f = fopen(job->file_path, "rb");
    if (!f) {
        set_upload_status(NULL, "error:open_failed", NULL, NULL);
        goto finish;
    }
    uint64_t raw_bytes = 0;
    uint8_t *raw_buf = NULL;
    char raw_name[128];
    if (mjolnir_theater_is_archive(job->file_path)) {
        raw_buf = unpack_film_archive(f, job->file_path, &raw_bytes);
        fclose(f);
        if (!raw_buf) {
            set_upload_status(NULL, "error:invalid_archive", NULL, NULL);
            goto finish;
        }
    } else {
        fseek(f, 0, SEEK_END);
        long fsz = ftell(f);
        fseek(f, 0, SEEK_SET);
        if (fsz <= 0) {
            fclose(f);
            set_upload_status("empty", "skipped:empty", NULL, NULL);
            goto finish;
        }
        raw_bytes = (uint64_t)fsz;
        if (raw_bytes > 256ULL * 1024ULL * 1024ULL) {
            fclose(f);
            set_upload_metrics(mjolnir_theater_basename(job->file_path), raw_bytes, raw_bytes);
            set_upload_status("too_large_for_hub", "local_only:too_large", NULL, NULL);
            goto finish;
        }

        raw_buf = (uint8_t *)malloc((size_t)raw_bytes);
        if (!raw_buf) {
            fclose(f);
            set_upload_status(NULL, "error:oom", NULL, NULL);
            goto finish;
        }
        if (fread(raw_buf, 1, (size_t)raw_bytes, f) != (size_t)raw_bytes) {
            free(raw_buf);
            fclose(f);
            set_upload_status(NULL, "error:read_failed", NULL, NULL);
            goto finish;
        }
        fclose(f);
    }

    if (job->standalone_share || job->match_id[0] == '\0') {
        MjolnirFilmHeaderInfo hdr;
        if (mjolnir_theater_parse_film_header(raw_buf, (size_t)raw_bytes, job->file_path, &hdr)) {
            /* Hub listings still use three-character codes. Keep the full
               scenario for local playback, including Firefight maps. */
            mjolnir_theater_derive_map_code(hdr.scenario_path, job->file_path, job->map_code);
            snprintf(job->game_type, sizeof(job->game_type), "%s", hdr.game_type);
            job->duration_ms = hdr.duration_ms > 0u ? hdr.duration_ms : 1000u;
            job->tick_rate = hdr.tick_rate ? (uint32_t)hdr.tick_rate : 60u;
        } else {
            if (!job->map_code[0]) snprintf(job->map_code, sizeof(job->map_code), "UNK");
            if (!job->game_type[0]) snprintf(job->game_type, sizeof(job->game_type), "slayer");
            if (job->duration_ms == 0u) job->duration_ms = 1000u;
            job->tick_rate = 60u;
        }
        if (job->match_id[0] == '\0') {
            char hdr_sha[65] = {0};
            size_t hash_len = raw_bytes >= (uint64_t)BLAM_CU4_SAVED_FILM_HEADER_BYTES
                ? (size_t)BLAM_CU4_SAVED_FILM_HEADER_BYTES
                : (size_t)raw_bytes;
            if (compute_sha256_hex(raw_buf, hash_len, hdr_sha)) {
                memcpy(job->match_id, hdr_sha, 32u);
                job->match_id[32] = '\0';
            }
        }
    }
    if (job->tick_rate == 0u) job->tick_rate = 60u;
    snprintf(raw_name, sizeof(raw_name), "replay-%.12s.film", job->match_id);
    if (!mjolnir_film_prepare_share(raw_buf, (size_t)raw_bytes)) {
        free(raw_buf);
        set_upload_status(NULL, "error:unsupported_recording", NULL, NULL);
        goto finish;
    }
    {
        uint8_t trailer[2200];
        size_t extra = mjolnir_film_stamp_trailer(job->file_path, trailer, sizeof(trailer));
        uint8_t *grown = extra ? (uint8_t *)realloc(raw_buf, (size_t)raw_bytes + extra) : NULL;
        if (grown) {
            memcpy(grown + raw_bytes, trailer, extra);
            raw_buf = grown;
            raw_bytes += extra;
        }
    }

    uint8_t *buf = raw_buf;
    uint64_t bytes_len = raw_bytes;
    {
        uint8_t *gz_buf = NULL;
        size_t gz_len = 0u;
        if (!mjolnir_gzip_compress(raw_buf, (size_t)raw_bytes, &gz_buf, &gz_len)) {
            free(raw_buf);
            set_upload_status(NULL, "error:gzip_failed", NULL, NULL);
            goto finish;
        }
        free(raw_buf);
        buf = gz_buf;
        bytes_len = (uint64_t)gz_len;
    }

    MjolnirReplayPolicy policy_snap;
    MjolnirTheaterBookmarkList bm_snap;
    ensure_lock();
    EnterCriticalSection(&g_lock);
    policy_snap = g_policy;
    if (!job->standalone_share) {
        bm_snap = g_bookmarks;
    }
    LeaveCriticalSection(&g_lock);
    if (job->standalone_share) {
        parse_bookmarks_sidecar(job->file_path, &bm_snap, 180u);
    }

    set_upload_metrics(mjolnir_theater_basename(job->file_path), raw_bytes, bytes_len);
    MjolnirReplayUploadTier tier = mjolnir_replay_evaluate_upload(bytes_len, job->duration_ms, job->is_public, &policy_snap);
    const char *slug = decision_slug(tier);
    set_upload_status(slug, NULL, NULL, NULL);

    if (tier == MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB) {
        free(buf);
        set_upload_status(slug, "local_only:too_large", NULL, NULL);
        goto finish;
    }
    if (tier != MJOLNIR_REPLAY_TIER_AUTO_UPLOAD && !job->manual_share) {
        free(buf);
        set_upload_status(slug, "ready_for_optional_share", NULL, NULL);
        goto finish;
    }

    char sha[65];
    if (!compute_sha256_hex(buf, (size_t)bytes_len, sha)) {
        free(buf);
        set_upload_status(slug, "error:sha256_failed", NULL, NULL);
        goto finish;
    }

    int is_gzip = 1;
    size_t req_cap = 64u * 1024u;
    char *req_json = (char *)malloc(req_cap);
    if (!req_json) {
        free(buf);
        set_upload_status(slug, "error:oom", NULL, NULL);
        goto finish;
    }
    size_t req_len = mjolnir_theater_build_announce_json(
        req_json,
        req_cap,
        job->match_id,
        job->map_code,
        job->game_type,
        raw_name,
        is_gzip,
        raw_bytes,
        bytes_len,
        sha,
        job->duration_ms,
        job->tick_rate,
        (tier == MJOLNIR_REPLAY_TIER_AUTO_UPLOAD && !job->standalone_share) ? 1 : 0,
        &bm_snap
    );
    if (req_len == 0u) {
        free(req_json);
        free(buf);
        set_upload_status(slug, "error:json_overflow", NULL, NULL);
        goto finish;
    }

    char rep[4096];
    DWORD st = winhttp_request("POST", "/matches/replays", "application/json",
                               (const uint8_t *)req_json, req_len, rep, sizeof(rep));
    free(req_json);

    if (st == 200 || st == 201) {
        char rid[80] = {0}, put_url[256] = {0}, web_url[256] = {0};
        extract_json_str(rep, "id", rid, sizeof(rid));
        extract_json_str(rep, "url", put_url, sizeof(put_url));
        build_replay_web_url(rid, web_url, sizeof(web_url));
        if (rid[0]) set_upload_status(NULL, NULL, rid, web_url);
        if (put_url[0]) {
            DWORD st2 = winhttp_request("PUT", put_url, "application/octet-stream", buf, (size_t)bytes_len, rep, sizeof(rep));
            if (st2 == 200 || st2 == 201) {
                write_uploaded_sidecar(job->file_path, rid, web_url);
                list_films_to_json();
                set_upload_status(NULL, "uploaded", NULL, NULL);
            } else {
                char st_msg[64];
                snprintf(st_msg, sizeof(st_msg), "error:put_%lu", (unsigned long)st2);
                set_upload_status(NULL, st_msg, NULL, NULL);
            }
        } else {
            write_uploaded_sidecar(job->file_path, rid, web_url);
            list_films_to_json();
            set_upload_status(NULL, "already_uploaded", NULL, NULL);
        }
    } else {
        char st_msg[64];
        snprintf(st_msg, sizeof(st_msg), "error:post_%lu", (unsigned long)st);
        set_upload_status(NULL, st_msg, NULL, NULL);
    }
    free(buf);
finish:
    free(job);
    publish_status();
    InterlockedExchange(&g_upload_busy, 0);
    return 0;
}

__declspec(dllexport) void mjolnir_theater_init(void) {
    HMODULE pinned = NULL;
    GetModuleHandleExA(
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
        (LPCSTR)(uintptr_t)&mjolnir_theater_init,
        &pinned
    );
    find_dir();
    if (InterlockedCompareExchange(&g_initialized, 1, 0) == 0) {
        load_settings();
        resolve_sim();
    }
    publish_status();
}

__declspec(dllexport) void mjolnir_theater_poll_status(void) {
    publish_status();
}

static void start_upload_job(UploadJob *job) {
    if (!job) return;
    if (InterlockedCompareExchange(&g_upload_busy, 1, 0) != 0) {
        free(job);
        return;
    }
    set_upload_status(NULL, "uploading", "", "");
    HANDLE th = CreateThread(NULL, 0, upload_worker, job, 0, NULL);
    if (th) {
        CloseHandle(th);
    } else {
        free(job);
        set_upload_status(NULL, "error:thread_failed", NULL, NULL);
        InterlockedExchange(&g_upload_busy, 0);
    }
}

__declspec(dllexport) void mjolnir_theater_exec_cmd(void) {
    find_dir();
    char cmd_path[MAX_PATH];
    snprintf(cmd_path, sizeof(cmd_path), "%stheater_cmd.txt", g_dir);
    FILE *f = fopen(cmd_path, "rb");
    if (!f) { publish_status(); return; }
    char line[1024];
    size_t n = fread(line, 1, sizeof(line) - 1, f);
    fclose(f);
    line[n] = 0;

    if (strncmp(line, "speed ", 6) == 0) {
        float sp = mjolnir_theater_clamp_speed((float)atof(line + 6));
        if (sp > 0.001f) {
            ensure_lock();
            EnterCriticalSection(&g_lock);
            g_resume_speed = sp;
            LeaveCriticalSection(&g_lock);
        }
        send_cat4_command(0u, &sp);
    } else if (strncmp(line, "pause", 5) == 0) {
        MjolnirTheaterControlState st;
        float cur_sp = 1.0f;
        read_status_snapshot(&st, &cur_sp);
        ensure_lock();
        EnterCriticalSection(&g_lock);
        if (cur_sp > 0.001f) {
            g_resume_speed = cur_sp;
        }
        float next_sp = mjolnir_theater_toggle_pause_speed(cur_sp, g_resume_speed);
        LeaveCriticalSection(&g_lock);
        send_cat4_command(0u, &next_sp);
    } else if (strncmp(line, "seek ", 5) == 0) {
        int32_t tick = atoi(line + 5);
        if (tick < 0) tick = 0;
        InterlockedExchange(&g_pending_seek_tick, (LONG)tick);
    } else if (strncmp(line, "skip_back_large", 15) == 0) {
        int32_t zero = 0;
        send_cat4_command(2u, &zero);
    } else if (strncmp(line, "skip_back", 9) == 0) {
        int32_t one = 1;
        send_cat4_command(2u, &one);
    } else if (strncmp(line, "record_start", 12) == 0) {
        InterlockedExchange(&g_auto_record, 1);
        ensure_lock();
        EnterCriticalSection(&g_lock);
        g_recording = 1;
        LeaveCriticalSection(&g_lock);
    } else if (strncmp(line, "record_stop", 11) == 0) {
        InterlockedExchange(&g_auto_record, 0);
        ensure_lock();
        EnterCriticalSection(&g_lock);
        g_recording = 0;
        LeaveCriticalSection(&g_lock);
    } else if (strncmp(line, "list_films", 10) == 0) {
        list_films_to_json();
    } else if (strncmp(line, "play_film ", 10) == 0) {
        char fpath[MAX_PATH] = {0};
        if (parse_arg_path(line + 10, fpath, sizeof(fpath))) {
            resolve_sim();
            InterlockedExchange(&g_play_armed, 0);
            char staged[MAX_PATH] = {0};
            int packed = mjolnir_theater_is_archive(fpath);
            int supported = !packed || !g_sim || g_sim->film_engine_index_off == 0x1708u;
            int ready = supported && (!packed || stage_film_archive(fpath, staged));
            ensure_lock();
            EnterCriticalSection(&g_lock);
            discard_staged_film();
            g_play_path[0] = '\0';
            if (!ready || g_staged_path[0]) {
                if (staged[0]) DeleteFileA(staged);
                snprintf(g_play_state, sizeof(g_play_state), "error");
                snprintf(g_play_error, sizeof(g_play_error), "%s", supported ? "archive_failed" : "incompatible_build");
            } else {
                snprintf(g_staged_path, sizeof(g_staged_path), "%s", staged);
                snprintf(g_play_path, sizeof(g_play_path), "%s", fpath);
                snprintf(g_last_film_name, sizeof(g_last_film_name), "%s", mjolnir_theater_basename(fpath));
                snprintf(g_play_state, sizeof(g_play_state), "armed");
                g_play_error[0] = '\0';
                InterlockedExchange(&g_play_armed, 1);
            }
            LeaveCriticalSection(&g_lock);
        }
    } else if (strncmp(line, "cancel_play", 11) == 0) {
        InterlockedExchange(&g_play_armed, 0);
        ensure_lock();
        EnterCriticalSection(&g_lock);
        discard_staged_film();
        g_play_path[0] = '\0';
        g_play_error[0] = '\0';
        snprintf(g_play_state, sizeof(g_play_state), "idle");
        LeaveCriticalSection(&g_lock);
    } else if (strncmp(line, "open_film ", 10) == 0) {
        char fname[MAX_PATH] = {0};
        if (parse_arg_path(line + 10, fname, sizeof(fname))) {
            ensure_lock();
            EnterCriticalSection(&g_lock);
            snprintf(g_last_film_name, sizeof(g_last_film_name), "%s", mjolnir_theater_basename(fname));
            LeaveCriticalSection(&g_lock);
        }
    } else if (strncmp(line, "camera ", 7) == 0) {
        int32_t mode = (int32_t)atoi(line + 7);
        if (mjolnir_theater_is_valid_camera_mode(mode)) {
            ensure_lock();
            EnterCriticalSection(&g_lock);
            g_requested_camera_mode = mode;
            LeaveCriticalSection(&g_lock);
            InterlockedExchange(&g_pending_camera_mode, (LONG)mode);
        }
    } else if (strncmp(line, "prev_bookmark", 13) == 0) {
        MjolnirTheaterControlState st;
        float sp;
        read_status_snapshot(&st, &sp);
        uint32_t target = 0u;
        ensure_lock();
        EnterCriticalSection(&g_lock);
        int ok = mjolnir_theater_prev_bookmark_tick(&g_bookmarks, (uint32_t)(st.current_tick > 0 ? st.current_tick : 0), &target);
        LeaveCriticalSection(&g_lock);
        if (ok) {
            InterlockedExchange(&g_pending_seek_tick, (LONG)target);
        } else {
            int32_t one = 1;
            send_cat4_command(2u, &one);
        }
    } else if (strncmp(line, "next_bookmark", 13) == 0) {
        MjolnirTheaterControlState st;
        float sp;
        read_status_snapshot(&st, &sp);
        uint32_t target = 0u;
        ensure_lock();
        EnterCriticalSection(&g_lock);
        int ok = mjolnir_theater_next_bookmark_tick(&g_bookmarks, (uint32_t)(st.current_tick > 0 ? st.current_tick : 0), &target);
        LeaveCriticalSection(&g_lock);
        if (ok) {
            InterlockedExchange(&g_pending_seek_tick, (LONG)target);
        }
    } else if (strncmp(line, "bookmark ", 9) == 0) {
        uint32_t t_ms = 0, tick = 0;
        int p_idx = -1;
        char kind[24] = {0}, label[64] = {0};
        if (sscanf(line + 9, "%u %u %d %23s %63[^\r\n]", &t_ms, &tick, &p_idx, kind, label) >= 4) {
            ensure_lock();
            EnterCriticalSection(&g_lock);
            mjolnir_theater_bookmarks_push(&g_bookmarks, t_ms, tick, (int8_t)p_idx, kind, label);
            LeaveCriticalSection(&g_lock);
        }
    } else if (strncmp(line, "share_film ", 11) == 0 || strncmp(line, "share_playing ", 14) == 0) {
        int playback = strncmp(line, "share_playing ", 14) == 0;
        UploadJob *job = (UploadJob *)calloc(1, sizeof(UploadJob));
        if (job) {
            int ok = parse_arg_path(line + (playback ? 14 : 11), job->file_path, sizeof(job->file_path)) != NULL;
            if (ok && playback) {
                ensure_lock();
                EnterCriticalSection(&g_lock);
                ok = mjolnir_theater_matches_playing(g_play_state, g_play_path, job->file_path);
                LeaveCriticalSection(&g_lock);
            }
            if (ok) {
                job->manual_share = 1;
                job->standalone_share = 1;
                job->is_public = 1;
                start_upload_job(job);
            } else {
                free(job);
            }
        }
    } else if (strncmp(line, "eval_upload ", 12) == 0) {
        UploadJob *job = (UploadJob *)calloc(1, sizeof(UploadJob));
        if (job) {
            const char *rest = parse_arg_path(line + 12, job->file_path, sizeof(job->file_path));
            if (rest && sscanf(rest, " %64s %7s %24s %u %d %d",
                               job->match_id, job->map_code, job->game_type,
                               &job->duration_ms, &job->is_public, &job->manual_share) == 6) {
                start_upload_job(job);
            } else {
                free(job);
            }
        }
    }
    publish_status();
}

__declspec(dllexport) void mjolnir_theater_shutdown(void) {
    remove_recorder_hooks();
    remove_director_hook();
    InterlockedExchange(&g_play_armed, 0);
    ensure_lock();
    EnterCriticalSection(&g_lock);
    discard_staged_film();
    LeaveCriticalSection(&g_lock);
    InterlockedExchange(&g_initialized, 0);
}
