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
#define MJOLNIR_THEATER_DLL_PLAYBACK_SPEED           0x013d440cu /* f32 (0.0..=3.0) */
#define MJOLNIR_THEATER_DLL_PLAYBACK_PAUSED          0x013d4410u /* u8 */
#define MJOLNIR_THEATER_DLL_PLAYBACK_SEEKING         0x013d4412u /* u8 */
#define MJOLNIR_THEATER_DLL_SEEK_TARGET_TICK         0x013d4420u /* i32 */
#define MJOLNIR_THEATER_DLL_PLAYBACK_END_TICK        0x013d4428u /* i32 (-1 = unset) */
#define MJOLNIR_THEATER_DLL_G_BLAM_ENGINE_SHELL      0x02c40028u /* ptr -> IBlamEngineShell */
#define MJOLNIR_THEATER_SHELL_EMBEDDED_QUEUE_OFFSET  0x140u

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

#endif /* MJOLNIR_THEATER_CORE_H */
