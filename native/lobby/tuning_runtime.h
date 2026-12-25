/* Multiplayer weapon tuning: tuning_core.h has the numbers and why. On the
 * simulation thread, twice a second, each row's tag is found in the loaded
 * tags and given its match values while a Megalo game runs, and its shipped
 * values in any other game. A level load builds the tags afresh, so a tag
 * that has moved is simply written again.
 *
 * MJOLNIRLevelLoader says which as it stages a match, on every machine:
 * mjolnir_tuning_on for a match, mjolnir_tuning_off for a film. A film runs
 * the match's inputs again and does not record these values, and films from
 * before the tuning need the shipped ones. Included after Lobby's tag and
 * simulation helpers. */
#include "tuning_core.h"

static int tuning_written, tuning_said[sizeof TUNING_ROWS / sizeof TUNING_ROWS[0]];

static void tuning_pass(void) {
    unsigned char *g = sim_game_globals();
    int on = tuning_wanted && g && g[1] && g[0x10] == 3, high = 0;
    if (!on && !tuning_written) return;
    unsigned char *entries = tag_entries(&high), *used = entries ? *(unsigned char **)(*tag_table + 0x58) : NULL;
    if (!entries) return;
    int seen = 0;
    for (int i = 0; i < high && seen < TUNING_ROW_COUNT; i++) {
        unsigned char *e = entries + (size_t)i * 0x30;
        if (!(used[i >> 3] >> (i & 7) & 1)) continue;
        for (int r = 0; r < TUNING_ROW_COUNT; r++) {
            const tuning_row *row = &TUNING_ROWS[r];
            if (*(unsigned *)(e + 4) != row->group) continue;
            const char *path = *(const char **)(e + 0x10);
            if (!path || !same_tag_path(path, row->path)) continue;
            seen++;
            unsigned char *root = *(unsigned *)(e + 0x18) == 1 ? tag_address(*(unsigned *)(e + 0x1c)) : NULL;
            if (!root) break;
            if (tuning_write(root, row, on)) {
                fireteam_log("tuning: %s has its %s values", row->path, on ? "multiplayer" : "shipped");
                tuning_said[r] = 0;
            } else if (on && !tuning_said[r] && !tuning_reads(root, row, 1)) {
                tuning_said[r] = 1;
                fireteam_log("tuning: %s does not read as shipped; it is left alone", row->path);
            }
            break;
        }
    }
    /* Off, the pass above put back whatever was still loaded. */
    tuning_written = on;
}

static void tuning_tick(void) {
    static unsigned ticks;
    if ((!tuning_wanted && !tuning_written) || ++ticks % 30) return;
    __try {
        tuning_pass();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        tuning_written = 0;
        InterlockedExchange(&tuning_wanted, 0);
        fireteam_log("tuning: faulted (%08lx); weapons stay as they are", GetExceptionCode());
    }
}

__declspec(dllexport) int mjolnir_tuning_on(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    if (!loaded_tags_arm()) {
        fireteam_log("tuning: this build's tags cannot be reached; weapons stay as the game ships them");
        return 0;
    }
    InterlockedExchange(&tuning_wanted, 1);
    return 0;
}

__declspec(dllexport) int mjolnir_tuning_off(void *L) {
    (void)L;
    InterlockedExchange(&tuning_wanted, 0);
    return 0;
}
