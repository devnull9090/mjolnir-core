/* The game's own "Killed by" panel in our matches: death_report_core.h says
 * why and how. The host's simulation queues a player's death for the HUD
 * while a multiplayer match runs here, and is as it ships otherwise. A joined
 * client needs nothing: the host sends it the report. Whether the panel then
 * shows is the HUD's choice (MJOLNIRHud, Scripts/native_deaths.lua). Included
 * after Lobby's simulation helpers, alloc_near and forge_doors_runtime.h
 * (fd_object). */
#include "death_report_core.h"

static unsigned char *death_gate, *death_cave;
static int death_report_on;
static death_record_t death_record_trampoline;

/* Simulation thread, for every blow to a unit. */
static void hook_death_record(unsigned object, unsigned char *blow) {
    const unsigned char *unit = NULL;
    if (death_report_on && death_report_outright(blow)) {
        unsigned char *tls = sim_tls_block();
        unit = tls ? fd_object(tls, object) : NULL;
    }
    death_report_record(death_record_trampoline, object, blow, unit);
}

/* The code both of whose changes are written at once. Only the simulation
   thread runs it, and only from its tick, which has not begun yet. */
static int death_report_write(int on) {
    DWORD old;
    if (!VirtualProtect(death_gate, DEATH_GATE_SPAN, PAGE_EXECUTE_READWRITE, &old)) return 0;
    int done = death_report_set(death_gate, death_cave, on);
    VirtualProtect(death_gate, DEATH_GATE_SPAN, old, &old);
    FlushInstructionCache(GetCurrentProcess(), death_gate, DEATH_GATE_SPAN);
    return done;
}

/* Main tick, simulation thread. */
static void death_report_tick(void) {
    static int looked;
    if (!looked) {
        if (!scan_ready(SCAN_DEATH_GATE) || !scan_ready(SCAN_DEATH_RECORD)) return; /* never search on this thread */
        looked = 1;
        int hits;
        death_gate = scan_get(SCAN_DEATH_GATE, &hits);
        int known = death_gate && death_report_fits(death_gate);
        if (known && (death_cave = alloc_near(death_gate, DEATH_CAVE_LENGTH)) &&
            !death_report_cave(death_cave, death_gate))
            death_cave = NULL;
        fireteam_log("deaths: the simulation's death report %s (%d matches)%s",
                     !death_gate ? "not found" : known ? "found" : "is not the one this was made for", hits,
                     known && !death_cave ? "; no memory near it" : "");
        if (!known || !death_cave) death_gate = NULL;
        unsigned char *record = death_gate ? scan_get(SCAN_DEATH_RECORD, &hits) : NULL;
        if (record)
            death_record_trampoline =
                (death_record_t)inline_hook(record, DEATH_RECORD_STOLEN, (void *)hook_death_record);
        if (death_gate)
            fireteam_log("deaths: a kill without damage, as from behind, %s",
                         death_record_trampoline ? "is recorded" : "has no report");
    }
    if (!death_gate) return;
    unsigned char *g = sim_game_globals();
    int want = g && g[1] && g[0x10] == 3 && g[0x11] != 4; /* 4: a joined client */
    if (want == death_report_on || !death_report_write(want)) return;
    death_report_on = want;
    fireteam_log("deaths: %s", want ? "a player's death is reported to their HUD (a multiplayer game here)"
                                    : "reported as the game ships it");
}
