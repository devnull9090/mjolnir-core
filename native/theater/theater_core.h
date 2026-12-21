/*
 * Portable C11 Theater / Saved Film State Machine, Bookmark Navigator, and
 * Size-Tiered Hub Upload Evaluator.
 *
 * Pure C11 + `../include/blam_cu4_abi.h` (zero Windows/game dependencies;
 * MSVC /W4 /WX clean) so `test_theater.c` tests every rule deterministically.
 */

#ifndef MJOLNIR_THEATER_CORE_H
#define MJOLNIR_THEATER_CORE_H

#include <math.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#include "../include/blam_cu4_abi.h"

/* CU4 Saved Film runtime RVAs (HaloSimulation_tag_release.dll) */
#define MJOLNIR_THEATER_DLL_GAME_ENGINE_G_TICK       0x013b3c68u /* i32 current playback tick */
#define MJOLNIR_THEATER_DLL_FILM_OPEN_STATE          0x013b3e88u /* i32 (-1 closed, 0 open) */
#define MJOLNIR_THEATER_DLL_SAVED_FILM_HEADER_BUF    0x013b3e90u /* 0x1f9b8 B loaded BLF header */
#define MJOLNIR_THEATER_DLL_FILM_LENGTH_TICKS        0x013b42ecu /* i32 flmh length_in_ticks */
#define MJOLNIR_THEATER_DLL_FILM_GAME_OPTIONS        0x013b4778u /* 0x1ebb0 B game_options in header */
#define MJOLNIR_THEATER_DLL_PLAYBACK_SPEED           0x013d440cu /* f32 (0.0..=3.0) */
#define MJOLNIR_THEATER_DLL_PLAYBACK_PAUSED          0x013d4410u /* u8 (revert/end flag) */
#define MJOLNIR_THEATER_DLL_PLAYBACK_SEEKING         0x013d4412u /* u8 */
#define MJOLNIR_THEATER_DLL_SEEK_TARGET_TICK         0x013d4420u /* i32 */
#define MJOLNIR_THEATER_DLL_PLAYBACK_END_TICK        0x013d4428u /* i32 (-1 = unset) */
#define MJOLNIR_THEATER_DLL_DISABLE_VERSION_CHECK    0x013d4460u /* u8 */
#define MJOLNIR_THEATER_DLL_MGLO_NAME                0x0152a7c0u /* hot-reload .mglo stem */
#define MJOLNIR_THEATER_DLL_G_BLAM_ENGINE_SHELL      0x02c40028u /* ptr -> IBlamEngineShell */
#define MJOLNIR_THEATER_SHELL_EMBEDDED_QUEUE_OFFSET  0x140u

/* CU4 Saved Film boot / seek / lifecycle RVAs */
#define MJOLNIR_THEATER_DLL_LAUNCH_MAP_FN          0x0000f650u /* 15-byte prologue */
#define MJOLNIR_THEATER_DLL_QUIT_MODE_CHECK_JNE      0x0000ef18u /* 6-byte jne -> nop for MP quit */
#define MJOLNIR_THEATER_DLL_GAME_LAUNCH_SAVED_FILM 0x00205500u /* official saved film launch */
#define MJOLNIR_THEATER_DLL_GAME_OPTIONS_VALIDATE    0x00208cb0u
#define MJOLNIR_THEATER_DLL_WORLD_SET_OUT_OF_SYNC  0x004f8fa0u /* 14-byte prologue */
#define MJOLNIR_THEATER_DLL_SAVED_FILM_CLOSE         0x00214960u
#define MJOLNIR_THEATER_DLL_SAVED_FILM_SET_SPEED     0x002149f0u
#define MJOLNIR_THEATER_DLL_SAVED_FILM_SKIP_KEYFRAME 0x00214d50u
#define MJOLNIR_THEATER_DLL_SAVED_FILM_SEEK_TICK     0x002150a0u
#define MJOLNIR_THEATER_DLL_GAME_VARIANT_FINISH      0x0021c240u
#define MJOLNIR_THEATER_DLL_MAP_VARIANT_FINISH       0x0032c500u
#define MJOLNIR_THEATER_DLL_LAUNCH_STATE           0x013574e0u /* i32 launch state machine */
#define MJOLNIR_THEATER_DLL_SAVED_FILM_DESC_VALID  0x013762ccu /* u32 (0x13760c8 + 0x204) */
#define MJOLNIR_THEATER_DLL_G_SIMULATION_WORLD     0x02c0c978u /* ptr -> c_simulation_world */
#define MJOLNIR_THEATER_DLL_PHYSICAL_ALLOC         0x000430b0u
#define MJOLNIR_THEATER_DLL_PHYSICAL_FREE          0x00043160u
#define MJOLNIR_THEATER_DLL_FILM_BUF_ALLOC_CALL    0x0021378au
#define MJOLNIR_THEATER_DLL_FILM_BUF_FREE_CALL     0x00213e7du
#define MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_ALLOC    0x0083c158u
#define MJOLNIR_THEATER_DLL_FILM_ALLOC_VT_FREE     0x0083c160u
#define MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_ALLOC  0x0029ea00u
#define MJOLNIR_THEATER_DLL_FILM_ALLOC_ORIG_FREE   0x002136c0u
#define MJOLNIR_THEATER_DLL_GAME_OPTIONS_BYTES       0x1ebb0u
#define MJOLNIR_THEATER_GAME_OPTIONS_FILM_MODE_OFF   0x01cau
#define MJOLNIR_THEATER_GAME_OPTIONS_RECORD_FILM_OFF 0x01cbu
#define MJOLNIR_THEATER_MAX_LISTED_FILMS             64u

#define MJOLNIR_THEATER_MIN_SPEED                    0.0f
#define MJOLNIR_THEATER_MAX_SPEED                    3.0f

/* Size-tiered Hub replay upload policy (matches blam-sim & Hub API) */
#define MJOLNIR_REPLAY_DEFAULT_AUTO_MAX_BYTES        (4ULL * 1024ULL * 1024ULL)
#define MJOLNIR_REPLAY_MAX_HUB_BYTES                 (24ULL * 1024ULL * 1024ULL)
#define MJOLNIR_REPLAY_MIN_AUTO_DURATION_MS          30000u
#define MJOLNIR_THEATER_MAX_BOOKMARKS                256u
#define MJOLNIR_THEATER_CAMERA_CYCLE_COUNT           6u

typedef enum MjolnirSavedFilmMode {
    MJOLNIR_FILM_NONE             = 0,
    MJOLNIR_FILM_LOCAL_PLAYBACK   = 1,
    MJOLNIR_FILM_NETWORK_PLAYBACK = 2,
    MJOLNIR_FILM_RECORDING        = 3
} MjolnirSavedFilmMode;

typedef enum MjolnirReplayUploadTier {
    MJOLNIR_REPLAY_TIER_EMPTY                 = 0,
    MJOLNIR_REPLAY_TIER_AUTO_UPLOAD           = 1,
    MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE = 2,
    MJOLNIR_REPLAY_TIER_TOO_SHORT_FOR_AUTO    = 3,
    MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB     = 4
} MjolnirReplayUploadTier;

typedef struct MjolnirReplayPolicy {
    int      auto_upload_enabled;
    uint64_t auto_upload_max_bytes;
    uint64_t max_upload_bytes;
    uint32_t min_auto_duration_ms;
} MjolnirReplayPolicy;

typedef struct MjolnirTheaterControlState {
    uint8_t  game_options_valid;
    uint8_t  mode; /* MjolnirSavedFilmMode */
    uint8_t  film_subsystem_active;
    int32_t  film_open_state;
    uint8_t  paused_or_blocked;
    uint8_t  seeking;
    int32_t  current_tick;
    int32_t  playback_gate_tick;
} MjolnirTheaterControlState;

typedef struct MjolnirTheaterBookmark {
    uint32_t t_ms;
    uint32_t tick;
    int8_t   player_index;
    char     kind[24];
    char     label[64];
} MjolnirTheaterBookmark;

typedef struct MjolnirTheaterBookmarkList {
    uint32_t               count;
    uint32_t               preroll_ticks;
    MjolnirTheaterBookmark items[MJOLNIR_THEATER_MAX_BOOKMARKS];
} MjolnirTheaterBookmarkList;

/** Matches `saved_film_set_playback_speed(f32)` (`dll+0x2149f0`): clamps into `[0.0, 3.0]`. */
static inline float mjolnir_theater_clamp_speed(float speed) {
    if (!isfinite(speed) || speed < MJOLNIR_THEATER_MIN_SPEED) {
        return MJOLNIR_THEATER_MIN_SPEED;
    }
    if (speed > MJOLNIR_THEATER_MAX_SPEED) {
        return MJOLNIR_THEATER_MAX_SPEED;
    }
    return speed;
}

/** Matches `is_saved_film_playback_controllable()` (`dll+0x215de0`). */
static inline int mjolnir_theater_is_controllable(const MjolnirTheaterControlState *st) {
    if (!st || !st->game_options_valid) {
        return 0;
    }
    if (st->mode != (uint8_t)MJOLNIR_FILM_LOCAL_PLAYBACK
        && st->mode != (uint8_t)MJOLNIR_FILM_NETWORK_PLAYBACK) {
        return 0;
    }
    if (st->paused_or_blocked || st->seeking) {
        return 0;
    }
    if (st->playback_gate_tick >= 0 && st->current_tick < st->playback_gate_tick) {
        return 0;
    }
    return 1;
}

/**
 * Cycles across `c_saved_film_director`'s supported camera classes:
 * `[3 FirstPerson, 0 Following, 1 Orbiting, 2 Flying, 5 Static, 7 Authored]`.
 */
static inline int32_t mjolnir_theater_next_camera_mode(int32_t current_mode) {
    static const int32_t kModes[MJOLNIR_THEATER_CAMERA_CYCLE_COUNT] = { 3, 0, 1, 2, 5, 7 };
    for (uint32_t i = 0; i < MJOLNIR_THEATER_CAMERA_CYCLE_COUNT; i++) {
        if (kModes[i] == current_mode) {
            return kModes[(i + 1u) % MJOLNIR_THEATER_CAMERA_CYCLE_COUNT];
        }
    }
    return 2; /* Flying fallback */
}

static inline MjolnirReplayPolicy mjolnir_replay_default_policy(void) {
    MjolnirReplayPolicy p;
    p.auto_upload_enabled = 1;
    p.auto_upload_max_bytes = MJOLNIR_REPLAY_DEFAULT_AUTO_MAX_BYTES;
    p.max_upload_bytes = MJOLNIR_REPLAY_MAX_HUB_BYTES;
    p.min_auto_duration_ms = MJOLNIR_REPLAY_MIN_AUTO_DURATION_MS;
    return p;
}

/** Evaluates `compressed_bytes` against `MjolnirReplayPolicy`. */
static inline MjolnirReplayUploadTier mjolnir_replay_evaluate_upload(
    uint64_t compressed_bytes,
    uint32_t duration_ms,
    int is_public_match,
    const MjolnirReplayPolicy *policy
) {
    MjolnirReplayPolicy effective = policy ? *policy : mjolnir_replay_default_policy();
    if (compressed_bytes == 0ULL) {
        return MJOLNIR_REPLAY_TIER_EMPTY;
    }
    if (compressed_bytes > effective.max_upload_bytes) {
        return MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB;
    }
    if (!is_public_match || !effective.auto_upload_enabled) {
        return MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE;
    }
    if (duration_ms < effective.min_auto_duration_ms) {
        return MJOLNIR_REPLAY_TIER_TOO_SHORT_FOR_AUTO;
    }
    if (compressed_bytes <= effective.auto_upload_max_bytes) {
        return MJOLNIR_REPLAY_TIER_AUTO_UPLOAD;
    }
    return MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE;
}

static inline void mjolnir_theater_bookmarks_init(
    MjolnirTheaterBookmarkList *list,
    uint32_t preroll_ticks
) {
    if (!list) return;
    memset(list, 0, sizeof(*list));
    list->preroll_ticks = preroll_ticks;
}

static inline int mjolnir_theater_bookmarks_push(
    MjolnirTheaterBookmarkList *list,
    uint32_t t_ms,
    uint32_t tick,
    int8_t player_index,
    const char *kind,
    const char *label
) {
    if (!list || list->count >= MJOLNIR_THEATER_MAX_BOOKMARKS) {
        return 0;
    }
    MjolnirTheaterBookmark *b = &list->items[list->count++];
    memset(b, 0, sizeof(*b));
    b->t_ms = t_ms;
    b->tick = tick;
    b->player_index = player_index;
    if (kind) {
        strncpy(b->kind, kind, sizeof(b->kind) - 1);
    }
    if (label) {
        strncpy(b->label, label, sizeof(b->label) - 1);
    }
    return 1;
}

static inline uint32_t mjolnir_theater_seek_tick_for_bookmark(
    const MjolnirTheaterBookmarkList *list,
    uint32_t index
) {
    uint32_t tick = list->items[index].tick;
    return tick > list->preroll_ticks ? (tick - list->preroll_ticks) : 0u;
}

static inline int mjolnir_theater_prev_bookmark_tick(
    const MjolnirTheaterBookmarkList *list,
    uint32_t current_tick,
    uint32_t *out_tick
) {
    if (!list || !out_tick || list->count == 0u) {
        return 0;
    }
    for (uint32_t rev = list->count; rev > 0u; rev--) {
        uint32_t seek = mjolnir_theater_seek_tick_for_bookmark(list, rev - 1u);
        if (seek < current_tick) {
            *out_tick = seek;
            return 1;
        }
    }
    *out_tick = mjolnir_theater_seek_tick_for_bookmark(list, 0u);
    return 1;
}

static inline int mjolnir_theater_next_bookmark_tick(
    const MjolnirTheaterBookmarkList *list,
    uint32_t current_tick,
    uint32_t *out_tick
) {
    if (!list || !out_tick || list->count == 0u) {
        return 0;
    }
    for (uint32_t i = 0u; i < list->count; i++) {
        uint32_t seek = mjolnir_theater_seek_tick_for_bookmark(list, i);
        if (seek > current_tick) {
            *out_tick = seek;
            return 1;
        }
    }
    *out_tick = mjolnir_theater_seek_tick_for_bookmark(list, list->count - 1u);
    return 1;
}

/** Returns the basename of `path`, supporting both Windows `\` and POSIX `/` separators. */
static inline const char *mjolnir_theater_basename(const char *path) {
    if (!path) return "";
    const char *slash_b = strrchr(path, '\\');
    const char *slash_f = strrchr(path, '/');
    const char *sep = slash_b > slash_f ? slash_b : slash_f;
    return sep ? (sep + 1) : path;
}

/** Returns 1 iff `mode` is one of `c_saved_film_director`'s supported camera classes. */
static inline int mjolnir_theater_is_valid_camera_mode(int32_t mode) {
    static const int32_t kModes[MJOLNIR_THEATER_CAMERA_CYCLE_COUNT] = { 3, 0, 1, 2, 5, 7 };
    for (uint32_t i = 0; i < MJOLNIR_THEATER_CAMERA_CYCLE_COUNT; i++) {
        if (kModes[i] == mode) {
            return 1;
        }
    }
    return 0;
}

/**
 * Returns 1 iff automatic match film recording should set `record_saved_film = 1`
 * (`game_globals + 0x1db`): `auto_record_enabled` is non-zero, `film_playback_mode == 0`
 * (forbidden by `game_options_validate` `dll+0x208d5e` when non-zero), and `game_mode`
 * is a playable match mode (`1` Campaign, `2` Survival, `3` Multiplayer/Forge).
 */
static inline int mjolnir_theater_should_auto_record(
    int auto_record_enabled,
    uint8_t game_mode,
    uint8_t film_playback_mode
) {
    if (!auto_record_enabled) {
        return 0;
    }
    if (film_playback_mode != 0u) {
        return 0;
    }
    return (game_mode >= 1u && game_mode <= 3u) ? 1 : 0;
}

static inline int mjolnir_theater_ascii_eq_ci_suffix(
    const char *str,
    size_t len,
    const char *suffix,
    size_t slen
) {
    if (len <= slen) {
        return 0;
    }
    const char *tail = str + (len - slen);
    for (size_t i = 0u; i < slen; i++) {
        unsigned char a = (unsigned char)tail[i];
        unsigned char b = (unsigned char)suffix[i];
        if (a >= (unsigned char)'A' && a <= (unsigned char)'Z') {
            a = (unsigned char)(a - (unsigned char)'A' + (unsigned char)'a');
        }
        if (b >= (unsigned char)'A' && b <= (unsigned char)'Z') {
            b = (unsigned char)(b - (unsigned char)'A' + (unsigned char)'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return 1;
}

/**
 * Returns 1 iff the basename of `name` has a non-empty stem ending strictly
 * in `.film` or `.film.gz` (case-insensitive ASCII), excluding `.temp`,
 * `.film-unreal`, `.film.bookmarks.json`, etc.
 */
static inline int mjolnir_theater_is_film_filename(const char *name) {
    if (!name || !name[0]) {
        return 0;
    }
    const char *base = mjolnir_theater_basename(name);
    size_t len = strlen(base);
    if (mjolnir_theater_ascii_eq_ci_suffix(base, len, ".film", 5u)) {
        return 1;
    }
    if (mjolnir_theater_ascii_eq_ci_suffix(base, len, ".film.gz", 8u)) {
        return 1;
    }
    return 0;
}

/* Keep archive discovery separate from the raw autosave recorder. Its
   "latest" selection must never pick up an unrelated archived match. */
static inline int mjolnir_theater_is_archive(const char *name) {
    if (!name) return 0;
    const char *base = mjolnir_theater_basename(name);
    return mjolnir_theater_ascii_eq_ci_suffix(base, strlen(base), ".filmhce", 8u);
}

/* The playback shortcut confirms an exact path. A newly selected film,
   a stale last recording, or a same-named file in another folder cannot
   stand in for the film on screen. The browser has its own Share action. */
static inline int mjolnir_theater_matches_playing(const char *state, const char *playing, const char *requested) {
    return state && !strcmp(state, "playing") && playing
        && (mjolnir_theater_is_film_filename(requested) || mjolnir_theater_is_archive(requested))
        && !strcmp(playing, requested);
}

/**
 * Escapes `src` as JSON string contents (without outer quotes) into `dst`.
 * Always NUL-terminates `dst` when `dst_cap > 0` and returns the truncated length.
 */
static inline size_t mjolnir_theater_json_escape(const char *src, char *dst, size_t dst_cap) {
    if (!dst || dst_cap == 0u) return 0u;
    size_t out = 0u;
    if (!src) {
        dst[0] = '\0';
        return 0u;
    }
    for (const unsigned char *p = (const unsigned char *)src; *p; p++) {
        const char *esc = NULL;
        char ctrl[7];
        if (*p == '"') esc = "\\\"";
        else if (*p == '\\') esc = "\\\\";
        else if (*p == '\n') esc = "\\n";
        else if (*p == '\r') esc = "\\r";
        else if (*p == '\t') esc = "\\t";
        else if (*p < 0x20u) {
            snprintf(ctrl, sizeof(ctrl), "\\u%04x", (unsigned)(*p));
            esc = ctrl;
        }
        if (esc) {
            size_t elen = strlen(esc);
            if (out + elen >= dst_cap) break;
            memcpy(dst + out, esc, elen);
            out += elen;
        } else {
            if (out + 1u >= dst_cap) break;
            dst[out++] = (char)(*p);
        }
    }
    dst[out] = '\0';
    return out;
}

/**
 * Formats a `POST /matches/replays` JSON announcement including up to `bookmarks->count`
 * escaped highlight bookmarks. Returns bytes written (excluding NUL), or 0 on overflow.
 */
static inline size_t mjolnir_theater_build_announce_json(
    char *out,
    size_t out_cap,
    const char *match_id,
    const char *map_code,
    const char *game_type,
    const char *file_path,
    int is_gzip,
    uint64_t raw_bytes,
    uint64_t compressed_bytes,
    const char *sha256_hex,
    uint32_t duration_ms,
    uint32_t tick_rate,
    int auto_uploaded,
    const MjolnirTheaterBookmarkList *bookmarks
) {
    if (!out || out_cap < 256u) return 0u;
    char esc_match[140], esc_map[32], esc_gt[64], esc_film[260], esc_sha[140];
    mjolnir_theater_json_escape(match_id, esc_match, sizeof(esc_match));
    mjolnir_theater_json_escape(map_code, esc_map, sizeof(esc_map));
    mjolnir_theater_json_escape(game_type, esc_gt, sizeof(esc_gt));
    mjolnir_theater_json_escape(mjolnir_theater_basename(file_path), esc_film, sizeof(esc_film));
    mjolnir_theater_json_escape(sha256_hex, esc_sha, sizeof(esc_sha));

    uint32_t eff_rate = tick_rate ? tick_rate : 60u;
    uint32_t tick_count = (uint32_t)(((uint64_t)duration_ms * (uint64_t)eff_rate) / 1000ULL);
    int head = snprintf(
        out,
        out_cap,
        "{\"host_match_id\":\"%s\",\"map_code\":\"%s\",\"game_type\":\"%s\","
        "\"film_name\":\"%s\",\"encoding\":\"%s\",\"raw_bytes\":%llu,"
        "\"compressed_bytes\":%llu,\"sha256\":\"%s\",\"duration_ms\":%u,"
        "\"tick_count\":%u,\"tick_rate\":%u,\"auto_uploaded\":%s,\"bookmarks\":[",
        esc_match,
        esc_map,
        esc_gt,
        esc_film,
        is_gzip ? "gzip" : "raw",
        (unsigned long long)raw_bytes,
        (unsigned long long)compressed_bytes,
        esc_sha,
        duration_ms,
        tick_count,
        eff_rate,
        auto_uploaded ? "true" : "false"
    );
    if (head < 0 || (size_t)head >= out_cap) return 0u;
    size_t pos = (size_t)head;

    uint32_t count = bookmarks ? bookmarks->count : 0u;
    if (count > MJOLNIR_THEATER_MAX_BOOKMARKS) count = MJOLNIR_THEATER_MAX_BOOKMARKS;
    for (uint32_t i = 0; i < count; i++) {
        const MjolnirTheaterBookmark *b = &bookmarks->items[i];
        char esc_kind[64], esc_label[160];
        mjolnir_theater_json_escape(b->kind[0] ? b->kind : "kill", esc_kind, sizeof(esc_kind));
        mjolnir_theater_json_escape(b->label[0] ? b->label : "Highlight", esc_label, sizeof(esc_label));
        int item = snprintf(
            out + pos,
            out_cap - pos,
            "%s{\"t_ms\":%u,\"tick\":%u,\"kind\":\"%s\",\"label\":\"%s\",\"player_index\":%d}",
            i > 0u ? "," : "",
            b->t_ms,
            b->tick,
            esc_kind,
            esc_label,
            (int)b->player_index
        );
        if (item < 0 || pos + (size_t)item >= out_cap) return 0u;
        pos += (size_t)item;
    }

    if (pos + 3u > out_cap) return 0u;
    out[pos++] = ']';
    out[pos++] = '}';
    out[pos] = '\0';
    return pos;
}

typedef struct MjolnirFilmHeaderInfo {
    uint8_t  valid;
    uint8_t  game_mode;
    uint8_t  simulation_type;
    uint8_t  player_count;
    uint16_t tick_rate;
    uint32_t engine_index;
    uint32_t tick_count;
    uint32_t duration_ms;
    char     map_code[33];
    char     game_type[25];
    char     scenario_path[260];
    char     recorded[128];
    char     players[256];
} MjolnirFilmHeaderInfo;

/**
 * Returns the target playback speed for a Pause/Resume toggle:
 * if `current_speed > 0.001f`, pauses (`0.0f`); otherwise resumes at `resume_speed`
 * (defaulting to `1.0f` if `resume_speed <= 0.001f`).
 */
static inline float mjolnir_theater_toggle_pause_speed(float current_speed, float resume_speed) {
    if (isfinite(current_speed) && current_speed > 0.001f) {
        return 0.0f;
    }
    float target = (isfinite(resume_speed) && resume_speed >= 0.25f) ? resume_speed : 1.0f;
    return mjolnir_theater_clamp_speed(target);
}

static inline uint16_t mjolnir_theater_read_le16(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static inline uint32_t mjolnir_theater_read_le32(const uint8_t *p) {
    return (uint32_t)p[0]
        | ((uint32_t)p[1] << 8)
        | ((uint32_t)p[2] << 16)
        | ((uint32_t)p[3] << 24);
}

static inline size_t mjolnir_theater_decode_utf16le_ascii(
    const uint8_t *src,
    size_t max_bytes,
    char *dst,
    size_t dst_cap
) {
    if (!dst || dst_cap == 0u) return 0u;
    size_t out = 0u;
    for (size_t i = 0u; i + 1u < max_bytes && out + 1u < dst_cap; i += 2u) {
        uint16_t ch = mjolnir_theater_read_le16(src + i);
        if (ch == 0u) break;
        if (ch >= 0x20u && ch < 0x7fu) {
            dst[out++] = (char)ch;
        }
    }
    dst[out] = '\0';
    return out;
}

static inline void mjolnir_theater_derive_map_code(
    const char *scenario_path,
    const char *filename,
    char out_code[4]
) {
    char raw[16] = {0};
    if (scenario_path && scenario_path[0]) {
        const char *base = mjolnir_theater_basename(scenario_path);
        size_t n = 0u;
        for (const char *p = base; *p && n + 1u < sizeof(raw); p++) {
            unsigned char c = (unsigned char)*p;
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) {
                if (c >= 'a' && c <= 'z') c = (unsigned char)(c - 'a' + 'A');
                raw[n++] = (char)c;
            }
        }
    }
    if (strlen(raw) < 3u && filename && filename[0]) {
        const char *base = mjolnir_theater_basename(filename);
        const char *hit = strstr(base, "--1_");
        if (hit) {
            hit += 4;
            size_t n = 0u;
            while (hit[n] && hit[n] != '_' && n < 3u) {
                unsigned char c = (unsigned char)hit[n];
                if (c >= 'a' && c <= 'z') c = (unsigned char)(c - 'a' + 'A');
                if ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) {
                    raw[n] = (char)c;
                }
                n++;
            }
            raw[n] = '\0';
        }
    }
    if (strlen(raw) >= 3u) {
        out_code[0] = raw[0];
        out_code[1] = raw[1];
        out_code[2] = raw[2];
        out_code[3] = '\0';
    } else {
        strcpy(out_code, "UNK");
    }
}

static inline void mjolnir_theater_infer_game_type(
    uint32_t engine_index,
    const char *filename,
    char out_type[25]
) {
    if (engine_index == 1u) {
        snprintf(out_type, 25u, "forge");
        return;
    }
    if (engine_index == 3u) {
        snprintf(out_type, 25u, "campaign");
        return;
    }
    if (engine_index == 4u) {
        snprintf(out_type, 25u, "firefight");
        return;
    }
    const char *base = mjolnir_theater_basename(filename);
    if (base && base[0]) {
        if (strstr(base, "ctf")) { snprintf(out_type, 25u, "ctf"); return; }
        if (strstr(base, "koth") || strstr(base, "king")) { snprintf(out_type, 25u, "koth"); return; }
        if (strstr(base, "oddball")) { snprintf(out_type, 25u, "oddball"); return; }
        if (strstr(base, "infection") || strstr(base, "zombie")) { snprintf(out_type, 25u, "infection"); return; }
        if (strstr(base, "assault")) { snprintf(out_type, 25u, "assault"); return; }
        if (strstr(base, "race")) { snprintf(out_type, 25u, "race"); return; }
        if (strstr(base, "juggernaut")) { snprintf(out_type, 25u, "juggernaut"); return; }
        if (strstr(base, "warfare")) { snprintf(out_type, 25u, "warfare"); return; }
        if (strstr(base, "forge")) { snprintf(out_type, 25u, "forge"); return; }
    }
    snprintf(out_type, 25u, "slayer");
}

/* CU5 shortened both the content header and the game options. Detect
   the inner format by its chunks, including raw films from the Hub. */
#define MJOLNIR_CU5_FILM_HEADER_BYTES 0x1f200u
static inline int mjolnir_theater_parse_film_header(
    const uint8_t *buf,
    size_t len,
    const char *filename,
    MjolnirFilmHeaderInfo *out
) {
    if (!out) return 0;
    memset(out, 0, sizeof(*out));
    strcpy(out->map_code, "UNK");
    strcpy(out->game_type, "slayer");
    out->tick_rate = 60u;

    if (!buf || len < MJOLNIR_CU5_FILM_HEADER_BYTES || memcmp(buf, "_blf", 4u) != 0) {
        return 0;
    }
    int cu5 = memcmp(buf + 0x210u, "flmh", 4u) == 0;
    if (cu5 ? (memcmp(buf + 0x30u, "chdr", 4u) || memcmp(buf + 0x1f1f0u, "flmd", 4u))
            : (len < BLAM_CU4_SAVED_FILM_HEADER_BYTES || mjolnir_theater_is_archive(filename))) {
        return 0;
    }

    const uint8_t *opts = buf + (cu5 ? 0x07b8u : 0x08e8u);
    out->game_mode = opts[0];
    out->simulation_type = opts[1];
    uint16_t hz = mjolnir_theater_read_le16(opts + 6u);
    out->tick_rate = (hz >= 1u && hz <= 240u) ? hz : 60u;
    out->engine_index = mjolnir_theater_read_le32(buf + (cu5 ? 0x1708u : 0x1ec8u));

    int32_t raw_ticks = (int32_t)mjolnir_theater_read_le32(buf + (cu5 ? 0x032cu : 0x045cu));
    out->tick_count = raw_ticks > 0 ? (uint32_t)raw_ticks : 0u;
    out->duration_ms = (uint32_t)(((uint64_t)out->tick_count * 1000ULL) / (uint64_t)out->tick_rate);

    const uint8_t *scenario = opts + (cu5 ? 0x40u : 0x44u);
    size_t slen = 0u;
    while (slen + 1u < sizeof(out->scenario_path) && scenario[slen] != 0u) {
        out->scenario_path[slen] = (char)scenario[slen];
        slen++;
    }
    out->scenario_path[slen] = '\0';

    mjolnir_theater_infer_game_type(out->engine_index, filename, out->game_type);
    if (cu5) {
        const char *leaf = mjolnir_theater_basename(out->scenario_path);
        size_t n = strlen(leaf);
        if (out->engine_index > 4u || !out->tick_count || !n || n >= sizeof(out->map_code)) return 0;
        for (size_t i = 0; i < n; ++i) {
            char c = leaf[i];
            if (c >= 'a' && c <= 'z') c = (char)(c - 'a' + 'A');
            if (!(c >= 'A' && c <= 'Z') && !(c >= '0' && c <= '9') && c != '_') return 0;
            out->map_code[i] = c;
        }
        out->map_code[n] = '\0';
        out->valid = 1u;
        /* The CU4 description and roster offsets are unrelated data here. */
        return 1;
    }

    out->valid = 1u;
    mjolnir_theater_derive_map_code(out->scenario_path, filename, out->map_code);

    char raw_desc[128] = {0};
    mjolnir_theater_decode_utf16le_ascii(buf + 0x01c0u, 0x0100u, raw_desc, sizeof(raw_desc));
    const char *d = raw_desc;
    while (*d == ' ') d++;
    if (strncmp(d, "on ", 3u) == 0) {
        const char *comma = strstr(d, ", ");
        if (comma && comma[2]) {
            d = comma + 2;
        }
    }
    snprintf(out->recorded, sizeof(out->recorded), "%s", d);

    size_t ppos = 0u;
    for (uint32_t i = 0u; i < 16u; i++) {
        const uint8_t *slot = opts + 0x02d0u + ((size_t)i * 0xb0u);
        if (slot[0] == 0u) continue;
        char gt[32] = {0};
        mjolnir_theater_decode_utf16le_ascii(slot + 0x20u, 0x20u, gt, sizeof(gt));
        if (!gt[0]) continue;
        out->player_count++;
        int n = snprintf(out->players + ppos, sizeof(out->players) - ppos, "%s%s", ppos > 0u ? ", " : "", gt);
        if (n > 0 && ppos + (size_t)n < sizeof(out->players)) {
            ppos += (size_t)n;
        } else {
            break;
        }
    }

    return 1;
}

#endif /* MJOLNIR_THEATER_CORE_H */
