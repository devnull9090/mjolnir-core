/*
 * MJOLNIR Theater Native DLL (CU4)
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
#include "theater_gzip.h"

#define HUB_DEFAULT L"https://mjolnircore.com/api/v1"

typedef uint8_t (__fastcall *queue_cat4_fn)(void *embedded_queue, uint32_t subtype, const void *payload);
typedef void (__fastcall *director_update_fn)(void *dir, float dt);
typedef void (__fastcall *director_set_cam_fn)(void *dir, int32_t mode, float blend_time, uint8_t force);
typedef void (__fastcall *sim_lifecycle_fn)(void);

static volatile LONG g_initialized = 0;
static volatile LONG g_upload_busy = 0;
static INIT_ONCE g_lock_once = INIT_ONCE_STATIC_INIT;
static CRITICAL_SECTION g_lock;
static CRITICAL_SECTION g_file_lock;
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
static volatile LONG g_auto_record = 1;
static volatile LONG g_match_recording_active = 0;
static volatile LONG g_finalized_matches = 0;
static volatile LONG g_published_finalized_matches = 0;
static volatile LONG g_pending_camera_mode = -1;
static volatile LONG g_live_film_mode = -1;
static volatile LONG g_live_camera_mode = -1;
static char g_dir[MAX_PATH] = {0};
static MjolnirReplayPolicy g_policy;
static MjolnirTheaterBookmarkList g_bookmarks;
static int32_t g_requested_camera_mode = 2; /* Flying */
static int g_recording = 1;
static char g_last_film_name[128] = "";
static uint64_t g_last_raw_bytes = 0;
static uint64_t g_last_compressed_bytes = 0;
static char g_last_upload_state[256] = "idle";
static char g_last_replay_id[80] = "";
static char g_last_decision[48] = "none";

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

static void __fastcall theater_director_update_hook(void *dir, float dt) {
    const uint8_t *tls = tls_block();
    if (tls) {
        const uint8_t *opts = *(const uint8_t *const *)(tls + BLAM_CU4_TLS_GAME_OPTIONS_OFFSET);
        if (opts) {
            uint8_t fm = *(const uint8_t *)(opts + BLAM_CU4_GAME_OPTIONS_FILM_MODE_OFF);
            InterlockedExchange(&g_live_film_mode, (LONG)fm);
        }
        const uint8_t *dir_glob = *(const uint8_t *const *)(tls + BLAM_CU4_TLS_DIRECTOR_GLOBALS_OFFSET);
        if (dir_glob) {
            int32_t cam = *(const int32_t *)(dir_glob + BLAM_CU4_DIRECTOR_MODES_TABLE_OFF + 8u);
            InterlockedExchange(&g_live_camera_mode, (LONG)cam);
        }
    }

    LONG want = InterlockedExchange(&g_pending_camera_mode, -1);
    if (want >= 0 && mjolnir_theater_is_valid_camera_mode((int32_t)want) && dir && g_sim_base) {
        director_set_cam_fn set_cam = (director_set_cam_fn)blam_cu4_ptr(g_sim_base, BLAM_CU4_DLL_DIRECTOR_SET_CAM_MODE);
        set_cam(dir, (int32_t)want, 0.25f, 1u);
    }

    if (g_orig_dir_update) {
        director_update_fn orig = (director_update_fn)(uintptr_t)g_orig_dir_update;
        orig(dir, dt);
    }
}

static void __fastcall theater_sim_init_new_map_hook(void) {
    uint8_t *tls = tls_block_mut();
    if (tls) {
        uint8_t *opts = *(uint8_t **)(tls + BLAM_CU4_TLS_GAME_OPTIONS_OFFSET);
        if (opts && (opts[0] != 0u || opts[1] != 0u)) {
            uint8_t gm = opts[BLAM_CU4_GAME_OPTIONS_GAME_MODE_OFF];
            uint8_t fm = opts[BLAM_CU4_GAME_OPTIONS_FILM_MODE_OFF];
            int want_auto = (int)InterlockedCompareExchange(&g_auto_record, 0, 0);
            if (mjolnir_theater_should_auto_record(want_auto, gm, fm)) {
                opts[BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF] = 1u;
            }
            InterlockedExchange(&g_match_recording_active, opts[BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF] != 0u ? 1 : 0);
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
    if (InterlockedExchange(&g_match_recording_active, 0) != 0) {
        InterlockedIncrement(&g_finalized_matches);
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
    install_rdata_slot_hook(
        BLAM_CU4_DLL_SAVED_FILM_DIR_VTABLE + 8u,
        BLAM_CU4_DLL_SAVED_FILM_DIR_UPDATE,
        (void *)(uintptr_t)theater_director_update_hook,
        &g_dir_slot,
        &g_orig_dir_update,
        &g_dir_hooked
    );
}

static void install_recorder_hooks(void) {
    install_rdata_slot_hook(
        BLAM_CU4_DLL_SIM_INIT_NEW_MAP_SLOT,
        BLAM_CU4_DLL_SAVED_FILM_LIVE_REC,
        (void *)(uintptr_t)theater_sim_init_new_map_hook,
        &g_sim_init_slot,
        &g_orig_sim_init,
        &g_sim_init_hooked
    );
    install_rdata_slot_hook(
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP_SLOT,
        BLAM_CU4_DLL_SIM_DISPOSE_OLD_MAP,
        (void *)(uintptr_t)theater_sim_dispose_old_map_hook,
        &g_sim_dispose_slot,
        &g_orig_sim_dispose,
        &g_sim_dispose_hooked
    );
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
    if (g_sim_base) return 1;
    HMODULE sim = GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    uint32_t ts = read_pe_timestamp(sim);
    if (ts != BLAM_CU4_DLL_TIMESTAMP_STEAM && ts != BLAM_CU4_DLL_TIMESTAMP_GAMEPASS) {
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
    g_sim_base = (uintptr_t)sim;
    g_sim_ts = ts;
    install_director_hook();
    install_recorder_hooks();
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
            pol.auto_upload_enabled = mjolnir_settings_get_bool(&cfg, "auto_upload_replays", 1);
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
    if (!resolve_sim()) return 0;
    void *const *shell_slot = (void *const *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_G_BLAM_ENGINE_SHELL);
    void *shell = *shell_slot;
    if (!shell) return 0;
    void *embedded = (void *)((uintptr_t)shell + MJOLNIR_THEATER_SHELL_EMBEDDED_QUEUE_OFFSET);
    queue_cat4_fn fn = (queue_cat4_fn)blam_cu4_ptr(g_sim_base, BLAM_CU4_DLL_QUEUE_PUSH_CAT4);
    fn(embedded, subtype, payload);
    return 1;
}

static void read_status_snapshot(MjolnirTheaterControlState *out_st, float *out_speed) {
    memset(out_st, 0, sizeof(*out_st));
    *out_speed = 1.0f;
    if (!resolve_sim()) {
        out_st->film_open_state = -1;
        out_st->playback_gate_tick = -1;
        return;
    }
    out_st->current_tick = *(const int32_t *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_GAME_ENGINE_G_TICK);
    out_st->film_open_state = *(const int32_t *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_FILM_OPEN_STATE);
    *out_speed = *(const float *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_PLAYBACK_SPEED);
    out_st->paused_or_blocked = *(const uint8_t *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_PLAYBACK_PAUSED);
    out_st->seeking = *(const uint8_t *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_PLAYBACK_SEEKING);
    out_st->playback_gate_tick = *(const int32_t *)blam_cu4_ptr(g_sim_base, MJOLNIR_THEATER_DLL_PLAYBACK_END_TICK);
    out_st->game_options_valid = 1;
    out_st->mode = (out_st->film_open_state == 0) ? (uint8_t)MJOLNIR_FILM_LOCAL_PLAYBACK : (uint8_t)MJOLNIR_FILM_NONE;
    out_st->film_subsystem_active = (out_st->film_open_state == 0) ? 1u : 0u;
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

static void publish_status(void) {
    MjolnirTheaterControlState st;
    float speed = 1.0f;
    read_status_snapshot(&st, &speed);
    ensure_lock();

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

    MjolnirTheaterBookmarkList bm_snap;
    int32_t cam_mode = 2;
    int rec = 0;
    uint64_t raw_bytes = 0, comp_bytes = 0;
    char film_name[128], decision[48], upload_state[256], replay_id[80];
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
    LeaveCriticalSection(&g_lock);

    size_t cap = 8192u;
    char *buf = (char *)malloc(cap);
    if (!buf) return;
    char esc_film[260], esc_dec[100], esc_up[520], esc_id[160];
    mjolnir_theater_json_escape(film_name, esc_film, sizeof(esc_film));
    mjolnir_theater_json_escape(decision, esc_dec, sizeof(esc_dec));
    mjolnir_theater_json_escape(upload_state, esc_up, sizeof(esc_up));
    mjolnir_theater_json_escape(replay_id, esc_id, sizeof(esc_id));

    LONG dir_hooked = InterlockedCompareExchange(&g_dir_hooked, 0, 0);
    LONG rec_hooked = InterlockedCompareExchange(&g_sim_init_hooked, 0, 0);
    LONG rec_active = InterlockedCompareExchange(&g_match_recording_active, 0, 0);
    LONG live_fm = g_live_film_mode;
    LONG live_cam = g_live_camera_mode;
    int head = snprintf(buf, cap,
        "{\"sim_resolved\":%s,\"director_hooked\":%s,\"record_hooked\":%s,\"match_recording_active\":%s,"
        "\"finalized_matches\":%ld,\"saved_film_mode\":%ld,\"live_camera_mode\":%ld,"
        "\"timestamp\":\"0x%08x\",\"film_open\":%s,\"recording\":%s,\"tick\":%d,"
        "\"speed\":%.3f,\"paused\":%s,\"seeking\":%s,\"camera_mode\":%d,"
        "\"film_name\":\"%s\",\"raw_bytes\":%llu,\"compressed_bytes\":%llu,\"bookmarks\":%u,"
        "\"last_decision\":\"%s\",\"upload_state\":\"%s\",\"last_replay_id\":\"%s\",\"recent_bookmarks\":[",
        g_sim_base ? "true" : "false",
        dir_hooked ? "true" : "false",
        rec_hooked ? "true" : "false",
        rec_active ? "true" : "false",
        (long)fin,
        (long)live_fm,
        (long)live_cam,
        g_sim_ts,
        st.film_open_state == 0 ? "true" : "false",
        rec ? "true" : "false",
        st.current_tick,
        speed,
        st.paused_or_blocked ? "true" : "false",
        st.seeking ? "true" : "false",
        cam_mode,
        esc_film,
        (unsigned long long)raw_bytes,
        (unsigned long long)comp_bytes,
        bm_snap.count,
        esc_dec,
        esc_up,
        esc_id);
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
    int is_public;
    int manual_share;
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

static void set_upload_status(const char *decision, const char *upload_state, const char *replay_id) {
    ensure_lock();
    EnterCriticalSection(&g_lock);
    if (decision) snprintf(g_last_decision, sizeof(g_last_decision), "%s", decision);
    if (upload_state) snprintf(g_last_upload_state, sizeof(g_last_upload_state), "%s", upload_state);
    if (replay_id) snprintf(g_last_replay_id, sizeof(g_last_replay_id), "%s", replay_id);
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
            set_upload_status("none", "skipped:no_film_found", NULL);
            goto finish;
        }
    }

    FILE *f = fopen(job->file_path, "rb");
    if (!f) {
        set_upload_status(NULL, "error:open_failed", NULL);
        goto finish;
    }
    fseek(f, 0, SEEK_END);
    long fsz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (fsz <= 0) {
        fclose(f);
        set_upload_status("empty", "skipped:empty", NULL);
        goto finish;
    }
    uint64_t raw_bytes = (uint64_t)fsz;
    if (raw_bytes > 256ULL * 1024ULL * 1024ULL) {
        fclose(f);
        set_upload_metrics(mjolnir_theater_basename(job->file_path), raw_bytes, raw_bytes);
        set_upload_status("too_large_for_hub", "local_only:too_large", NULL);
        goto finish;
    }

    uint8_t *raw_buf = (uint8_t *)malloc((size_t)raw_bytes);
    if (!raw_buf) {
        fclose(f);
        set_upload_status(NULL, "error:oom", NULL);
        goto finish;
    }
    if (fread(raw_buf, 1, (size_t)raw_bytes, f) != (size_t)raw_bytes) {
        free(raw_buf);
        fclose(f);
        set_upload_status(NULL, "error:read_failed", NULL);
        goto finish;
    }
    fclose(f);

    uint8_t *buf = raw_buf;
    uint64_t bytes_len = raw_bytes;
    int already_gz = (raw_bytes >= 2u && raw_buf[0] == 0x1fu && raw_buf[1] == 0x8bu);
    if (!already_gz) {
        uint8_t *gz_buf = NULL;
        size_t gz_len = 0u;
        if (!mjolnir_gzip_compress(raw_buf, (size_t)raw_bytes, &gz_buf, &gz_len)) {
            free(raw_buf);
            set_upload_status(NULL, "error:gzip_failed", NULL);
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
    bm_snap = g_bookmarks;
    LeaveCriticalSection(&g_lock);

    set_upload_metrics(mjolnir_theater_basename(job->file_path), raw_bytes, bytes_len);
    MjolnirReplayUploadTier tier = mjolnir_replay_evaluate_upload(bytes_len, job->duration_ms, job->is_public, &policy_snap);
    const char *slug = decision_slug(tier);
    set_upload_status(slug, NULL, NULL);

    if (tier == MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB) {
        free(buf);
        set_upload_status(slug, "local_only:too_large", NULL);
        goto finish;
    }
    if (tier != MJOLNIR_REPLAY_TIER_AUTO_UPLOAD && !job->manual_share) {
        free(buf);
        set_upload_status(slug, "ready_for_optional_share", NULL);
        goto finish;
    }

    char sha[65];
    if (!compute_sha256_hex(buf, (size_t)bytes_len, sha)) {
        free(buf);
        set_upload_status(slug, "error:sha256_failed", NULL);
        goto finish;
    }

    int is_gzip = 1;
    size_t req_cap = 64u * 1024u;
    char *req_json = (char *)malloc(req_cap);
    if (!req_json) {
        free(buf);
        set_upload_status(slug, "error:oom", NULL);
        goto finish;
    }
    size_t req_len = mjolnir_theater_build_announce_json(
        req_json,
        req_cap,
        job->match_id,
        job->map_code,
        job->game_type,
        job->file_path,
        is_gzip,
        raw_bytes,
        bytes_len,
        sha,
        job->duration_ms,
        60u,
        (tier == MJOLNIR_REPLAY_TIER_AUTO_UPLOAD) ? 1 : 0,
        &bm_snap
    );
    if (req_len == 0u) {
        free(req_json);
        free(buf);
        set_upload_status(slug, "error:json_overflow", NULL);
        goto finish;
    }

    char rep[4096];
    DWORD st = winhttp_request("POST", "/matches/replays", "application/json",
                               (const uint8_t *)req_json, req_len, rep, sizeof(rep));
    free(req_json);

    if (st == 200 || st == 201) {
        char rid[80] = {0}, put_url[256] = {0};
        extract_json_str(rep, "id", rid, sizeof(rid));
        extract_json_str(rep, "url", put_url, sizeof(put_url));
        if (rid[0]) set_upload_status(NULL, NULL, rid);
        if (put_url[0]) {
            DWORD st2 = winhttp_request("PUT", put_url, "application/octet-stream", buf, (size_t)bytes_len, rep, sizeof(rep));
            char st_msg[64];
            if (st2 == 200 || st2 == 201) {
                snprintf(st_msg, sizeof(st_msg), "uploaded");
            } else {
                snprintf(st_msg, sizeof(st_msg), "error:put_%lu", (unsigned long)st2);
            }
            set_upload_status(NULL, st_msg, NULL);
        } else {
            set_upload_status(NULL, "uploaded", NULL);
        }
    } else {
        char st_msg[64];
        snprintf(st_msg, sizeof(st_msg), "error:post_%lu", (unsigned long)st);
        set_upload_status(NULL, st_msg, NULL);
    }
    free(buf);
finish:
    free(job);
    publish_status();
    InterlockedExchange(&g_upload_busy, 0);
    return 0;
}

__declspec(dllexport) void mjolnir_theater_init(void) {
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
        send_cat4_command(0u, &sp);
    } else if (strncmp(line, "pause", 5) == 0) {
        uint32_t zero = 0u;
        send_cat4_command(1u, &zero);
    } else if (strncmp(line, "seek ", 5) == 0) {
        int32_t tick = atoi(line + 5);
        send_cat4_command(2u, &tick);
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
    } else if (strncmp(line, "open_film ", 10) == 0) {
        char fname[128] = {0};
        if (sscanf(line + 10, "%127s", fname) == 1) {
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
            int32_t itick = (int32_t)target;
            send_cat4_command(2u, &itick);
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
            int32_t itick = (int32_t)target;
            send_cat4_command(2u, &itick);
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
    } else if (strncmp(line, "eval_upload ", 12) == 0) {
        if (InterlockedCompareExchange(&g_upload_busy, 1, 0) == 0) {
            UploadJob *job = (UploadJob *)calloc(1, sizeof(UploadJob));
            if (job) {
                const char *args = line + 12;
                int parsed_all = 0;
                if (args[0] == '"') {
                    const char *endq = strchr(args + 1, '"');
                    if (endq && (size_t)(endq - (args + 1)) < sizeof(job->file_path)) {
                        size_t flen = (size_t)(endq - (args + 1));
                        memcpy(job->file_path, args + 1, flen);
                        job->file_path[flen] = '\0';
                        parsed_all = (sscanf(endq + 1, " %64s %7s %24s %u %d %d",
                                             job->match_id, job->map_code, job->game_type,
                                             &job->duration_ms, &job->is_public, &job->manual_share) == 6);
                    }
                } else {
                    parsed_all = (sscanf(args, "%259s %64s %7s %24s %u %d %d",
                                         job->file_path, job->match_id, job->map_code, job->game_type,
                                         &job->duration_ms, &job->is_public, &job->manual_share) == 7);
                }
                if (parsed_all) {
                    HANDLE th = CreateThread(NULL, 0, upload_worker, job, 0, NULL);
                    if (th) {
                        CloseHandle(th);
                    } else {
                        free(job);
                        InterlockedExchange(&g_upload_busy, 0);
                    }
                } else {
                    free(job);
                    InterlockedExchange(&g_upload_busy, 0);
                }
            } else {
                InterlockedExchange(&g_upload_busy, 0);
            }
        }
    }
    publish_status();
}

__declspec(dllexport) void mjolnir_theater_shutdown(void) {
    remove_recorder_hooks();
    remove_director_hook();
    InterlockedExchange(&g_initialized, 0);
}
