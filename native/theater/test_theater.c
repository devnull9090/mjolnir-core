/*
 * Portable unit tests for native/theater/theater_core.h (MSVC /W4 /WX clean).
 */

#define _CRT_SECURE_NO_WARNINGS
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#include "theater_core.h"
#include "theater_gzip.h"

int main(void) {
    /* 1. Playback speed clamping (dll+0x2149f0: [0.0, 3.0]) */
    assert(mjolnir_theater_clamp_speed(-1.0f) == 0.0f);
    assert(mjolnir_theater_clamp_speed(0.0f) == 0.0f);
    assert(fabsf(mjolnir_theater_clamp_speed(1.5f) - 1.5f) < 1e-6f);
    assert(mjolnir_theater_clamp_speed(3.0f) == 3.0f);
    assert(mjolnir_theater_clamp_speed(8.0f) == 3.0f);
    assert(mjolnir_theater_clamp_speed(NAN) == 0.0f);

    /* 2. Controllability predicate (dll+0x215de0) */
    MjolnirTheaterControlState st;
    memset(&st, 0, sizeof(st));
    st.game_options_valid = 1;
    st.mode = (uint8_t)MJOLNIR_FILM_LOCAL_PLAYBACK;
    st.film_subsystem_active = 1;
    st.current_tick = 1200;
    st.playback_gate_tick = -1;
    assert(mjolnir_theater_is_controllable(&st) == 1);

    st.mode = (uint8_t)MJOLNIR_FILM_RECORDING;
    assert(mjolnir_theater_is_controllable(&st) == 0);

    st.mode = (uint8_t)MJOLNIR_FILM_NETWORK_PLAYBACK;
    st.playback_gate_tick = 1500;
    assert(mjolnir_theater_is_controllable(&st) == 0);
    st.current_tick = 1500;
    assert(mjolnir_theater_is_controllable(&st) == 1);

    /* 3. Camera cycle across all 6 c_saved_film_director classes */
    assert(mjolnir_theater_next_camera_mode(3) == 0);
    assert(mjolnir_theater_next_camera_mode(0) == 1);
    assert(mjolnir_theater_next_camera_mode(1) == 2);
    assert(mjolnir_theater_next_camera_mode(2) == 5);
    assert(mjolnir_theater_next_camera_mode(5) == 7);
    assert(mjolnir_theater_next_camera_mode(7) == 3);

    /* 4. Bookmark prev/next seeking with 180-tick (3 s) pre-roll */
    MjolnirTheaterBookmarkList list;
    mjolnir_theater_bookmarks_init(&list, 180u);
    assert(mjolnir_theater_bookmarks_push(&list, 10000u, 600u, 0, "kill", "Kill 1") == 1);
    assert(mjolnir_theater_bookmarks_push(&list, 20000u, 1200u, 1, "medal", "Double Kill") == 1);
    uint32_t target = 0u;
    assert(mjolnir_theater_next_bookmark_tick(&list, 0u, &target) == 1 && target == 420u);
    assert(mjolnir_theater_next_bookmark_tick(&list, 420u, &target) == 1 && target == 1020u);
    assert(mjolnir_theater_prev_bookmark_tick(&list, 1100u, &target) == 1 && target == 1020u);
    assert(mjolnir_theater_prev_bookmark_tick(&list, 1020u, &target) == 1 && target == 420u);

    /* 5. Size-tiered Hub upload policy */
    MjolnirReplayPolicy policy = mjolnir_replay_default_policy();
    assert(!policy.auto_upload_enabled);
    assert(mjolnir_replay_evaluate_upload(512000ULL, 60000u, 1, &policy)
           == MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE);
    policy.auto_upload_enabled = 1;
    assert(mjolnir_replay_evaluate_upload(0ULL, 60000u, 1, &policy) == MJOLNIR_REPLAY_TIER_EMPTY);
    assert(mjolnir_replay_evaluate_upload(MJOLNIR_REPLAY_DEFAULT_AUTO_MAX_BYTES, 60000u, 1, &policy)
           == MJOLNIR_REPLAY_TIER_AUTO_UPLOAD);
    assert(mjolnir_replay_evaluate_upload(MJOLNIR_REPLAY_DEFAULT_AUTO_MAX_BYTES + 1ULL, 60000u, 1, &policy)
           == MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE);
    assert(mjolnir_replay_evaluate_upload(MJOLNIR_REPLAY_MAX_HUB_BYTES + 1ULL, 60000u, 1, &policy)
           == MJOLNIR_REPLAY_TIER_TOO_LARGE_FOR_HUB);
    assert(mjolnir_replay_evaluate_upload(512000ULL, 10000u, 1, &policy)
           == MJOLNIR_REPLAY_TIER_TOO_SHORT_FOR_AUTO);
    assert(mjolnir_replay_evaluate_upload(512000ULL, 60000u, 0, &policy)
           == MJOLNIR_REPLAY_TIER_OPTIONAL_MANUAL_SHARE);

    /* 6. Single-source blam_cu4_abi.h checks */
    assert(blam_cu4_megalo_button_slot_is_safe(9) == 1);
    assert(blam_cu4_megalo_button_slot_is_safe(10) == 0);
    assert(BLAM_CU4_SAVED_FILM_HEADER_BYTES == 0x1f9b8u);
    assert(BLAM_CU4_GAME_OPTIONS_RECORD_FILM_OFF == 0x1dbu);

    /* 6b. Auto-record guard & strict .film/.film.gz filename filter */
    assert(mjolnir_theater_should_auto_record(1, 1u, 0u) == 1);
    assert(mjolnir_theater_should_auto_record(1, 2u, 0u) == 1);
    assert(mjolnir_theater_should_auto_record(1, 3u, 0u) == 1);
    assert(mjolnir_theater_should_auto_record(0, 3u, 0u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 3u, 1u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 3u, 2u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 3u, 3u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 0u, 0u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 4u, 0u) == 0);
    assert(mjolnir_theater_should_auto_record(1, 5u, 0u) == 0);

    assert(mjolnir_theater_is_film_filename("asq_megalo--1_bgl_fe7a3f98.film") == 1);
    assert(mjolnir_theater_is_film_filename("C:\\autosave\\MATCH.FILM.GZ") == 1);
    assert(mjolnir_theater_is_film_filename("asq_megalo--1_sdw_6cd588ca.temp") == 0);
    assert(mjolnir_theater_is_film_filename("match.film.bookmarks.json") == 0);
    assert(mjolnir_theater_is_film_filename("match.film-unreal") == 0);
    assert(mjolnir_theater_is_film_filename(".film") == 0);
    assert(mjolnir_theater_is_film_filename(".film.gz") == 0);
    assert(mjolnir_theater_is_film_filename("") == 0);
    assert(mjolnir_theater_is_film_filename(NULL) == 0);
    assert(mjolnir_theater_matches_playing("playing", "First/A.film", "First/A.film"));
    assert(!mjolnir_theater_matches_playing("armed", "First/A.film", "First/A.film"));
    assert(!mjolnir_theater_matches_playing("idle", "First/A.film", "First/A.film"));
    assert(!mjolnir_theater_matches_playing("playing", "First/A.film", "Second/A.film"));
    assert(!mjolnir_theater_matches_playing("playing", "", ""));
    assert(!mjolnir_theater_matches_playing("playing", "x.temp", "x.temp"));

    /* 7. Cross-platform basename, camera mode validation & escaped JSON with bookmarks */
    assert(strcmp(mjolnir_theater_basename("C:\\SavedFilms\\match.film.gz"), "match.film.gz") == 0);
    assert(strcmp(mjolnir_theater_basename("/tmp/films/a.film"), "a.film") == 0);
    assert(strcmp(mjolnir_theater_basename("local.film"), "local.film") == 0);
    assert(mjolnir_theater_is_valid_camera_mode(3) == 1);
    assert(mjolnir_theater_is_valid_camera_mode(7) == 1);
    assert(mjolnir_theater_is_valid_camera_mode(99) == 0);

    char esc[64];
    mjolnir_theater_json_escape("a\"b\\c\nd", esc, sizeof(esc));
    assert(strcmp(esc, "a\\\"b\\\\c\\nd") == 0);

    MjolnirTheaterBookmarkList json_bms;
    mjolnir_theater_bookmarks_init(&json_bms, 180u);
    assert(mjolnir_theater_bookmarks_push(&json_bms, 42000u, 2520u, 0, "kill", "Quick \"Shot\"") == 1);
    char json_out[4096];
    size_t jlen = mjolnir_theater_build_announce_json(
        json_out,
        sizeof(json_out),
        "a1b2c3d4e5f60708",
        "BGL",
        "slayer",
        "/tmp/replays/match_01.film.gz",
        1,
        8192ULL,
        2048ULL,
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        60000u,
        60u,
        1,
        &json_bms
    );
    assert(jlen > 0u);
    assert(strstr(json_out, "\"film_name\":\"match_01.film.gz\"") != NULL);
    assert(strstr(json_out, "\"auto_uploaded\":true") != NULL);
    assert(strstr(json_out, "\"label\":\"Quick \\\"Shot\\\"\"") != NULL);
    assert(strstr(json_out, "\"t_ms\":42000") != NULL);

    /* 8. RFC 1952 gzip compressor (empty, short text, incompressible, synthetic film) */
    uint8_t *gz = NULL;
    size_t gz_len = 0u;
    assert(mjolnir_gzip_compress((const uint8_t *)"", 0u, &gz, &gz_len) == 1);
    assert(gz_len >= 18u && gz[0] == 0x1fu && gz[1] == 0x8bu && gz[2] == 0x08u);
    free(gz);

    const char *phrase = "Halo Reach Saved Film replay frame telemetry packet ";
    size_t raw_txt_len = strlen(phrase) * 40u;
    uint8_t *raw_txt = (uint8_t *)malloc(raw_txt_len);
    assert(raw_txt != NULL);
    for (size_t i = 0; i < raw_txt_len; i++) raw_txt[i] = (uint8_t)phrase[i % strlen(phrase)];
    assert(mjolnir_gzip_compress(raw_txt, raw_txt_len, &gz, &gz_len) == 1);
    assert(gz[0] == 0x1fu && gz[1] == 0x8bu && gz_len * 4u < raw_txt_len);
    free(raw_txt);
    free(gz);

    /* Incompressible buffer exercises BTYPE=00 stored-block fallback safely */
    uint8_t noisy[1024];
    uint32_t rng = 0x12345678u;
    for (size_t i = 0; i < sizeof(noisy); i++) {
        rng = rng * 1664525u + 1013904223u;
        noisy[i] = (uint8_t)(rng >> 24);
    }
    assert(mjolnir_gzip_compress(noisy, sizeof(noisy), &gz, &gz_len) == 1);
    assert(gz[0] == 0x1fu && gz[1] == 0x8bu && gz_len <= sizeof(noisy) + 64u);
    free(gz);

    /* Synthetic Saved Film buffer (0x1f9b8 header + 16 KiB frames) */
    size_t film_len = (size_t)BLAM_CU4_SAVED_FILM_HEADER_BYTES + 16384u;
    uint8_t *film = (uint8_t *)calloc(1u, film_len);
    assert(film != NULL);
    memcpy(film, "reach saved film", 16u);
    assert(mjolnir_gzip_compress(film, film_len, &gz, &gz_len) == 1);
    assert(gz[0] == 0x1fu && gz[1] == 0x8bu && gz_len * 4u < film_len);

    FILE *tmp_gz = fopen("native/theater/obj/test_film.gz", "wb");
    if (tmp_gz) {
        fwrite(gz, 1u, gz_len, tmp_gz);
        fclose(tmp_gz);
    }
    free(film);
    free(gz);

    /* 9. Pause-toggle speed helper */
    assert(fabsf(mjolnir_theater_toggle_pause_speed(1.0f, 1.0f) - 0.0f) < 1e-6f);
    assert(fabsf(mjolnir_theater_toggle_pause_speed(1.5f, 1.0f) - 0.0f) < 1e-6f);
    assert(fabsf(mjolnir_theater_toggle_pause_speed(0.0f, 1.5f) - 1.5f) < 1e-6f);
    assert(fabsf(mjolnir_theater_toggle_pause_speed(0.0f, 0.0f) - 1.0f) < 1e-6f);

    /* 10. BLF Saved Film header parser */
    size_t hdr_len = (size_t)BLAM_CU4_SAVED_FILM_HEADER_BYTES;
    uint8_t *hdr = (uint8_t *)calloc(1u, hdr_len);
    assert(hdr != NULL);
    MjolnirFilmHeaderInfo hinfo;
    assert(mjolnir_theater_parse_film_header(hdr, 128u, "short.film", &hinfo) == 0);
    assert(mjolnir_theater_parse_film_header(hdr, hdr_len, "bad.film", &hinfo) == 0);

    memcpy(hdr, "_blf", 4u);
    const char *desc_u16 = " on bgl, Saturday December 12, 2026 18:07:03";
    for (size_t i = 0; desc_u16[i]; i++) {
        hdr[0x01c0u + i * 2u] = (uint8_t)desc_u16[i];
    }
    hdr[0x045cu] = 0x10u; /* 0x0e10 = 3600 ticks = 60s @ 60Hz */
    hdr[0x045du] = 0x0eu;
    uint8_t *opts = hdr + 0x08e8u;
    opts[0] = 3u;  /* multiplayer */
    opts[1] = 5u;  /* dist-server */
    opts[6] = 60u; /* 60 Hz */
    memcpy(opts + 0x44u, "levels\\halo1\\solo\\bgl\\bgl", 24u);
    opts[0x15e0u] = 2u; /* Megalo */
    opts[0x02d0u] = 1u; /* player 0 valid */
    const char *gt0 = "MasterChief";
    for (size_t i = 0; gt0[i]; i++) {
        opts[0x02d0u + 0x20u + i * 2u] = (uint8_t)gt0[i];
    }

    assert(mjolnir_theater_parse_film_header(hdr, hdr_len, "asq_megalo--1_bgl_ctf_test.film", &hinfo) == 1);
    assert(hinfo.valid == 1u);
    assert(strcmp(hinfo.map_code, "BGL") == 0);
    assert(strcmp(hinfo.game_type, "ctf") == 0);
    assert(hinfo.tick_count == 3600u);
    assert(hinfo.tick_rate == 60u);
    assert(hinfo.duration_ms == 60000u);
    assert(hinfo.player_count == 1u);
    assert(strcmp(hinfo.recorded, "Saturday December 12, 2026 18:07:03") == 0);
    assert(strcmp(hinfo.players, "MasterChief") == 0);
    free(hdr);

    printf("theater_core tests passed.\n");
    return 0;
}
