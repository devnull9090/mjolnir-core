/* Choosing a team in a team game's lobby (#516, docs/game_modes.md,
 * "Choosing a team"). Portable and data-only: no game process or Windows
 * headers, so test_teams.c can run it over plain arrays and bytes.
 *
 * The engine already has the field for this. A player configuration (0x90
 * bytes; the client part is the first 0x68) carries a desired team at +0x66,
 * 0xff for none (decoder sim 0x514190: 5 bits, minus 1). Each machine sends
 * its own player's configuration to the host in the session messages
 * player-add and player-properties, and the host's session copies it into
 * the member (+0x86 of a member or players-list entry, which starts its
 * configuration at +0x20). Nothing in the game ever sets it, so it has
 * always arrived as 0xff. Each machine now writes its lobby team into the
 * configuration it sends (teams_mark), and the host's players list keeps
 * the desired teams (teams_assign) where #229's fix dealt every player red
 * and blue in turn.
 *
 * The session's own assignment (sim 0x4bab20) honours a valid desired team
 * too, but it cannot place the players alone: when the players list is
 * built the variant is still the free-for-all one the level loader swaps
 * out as the map loads, so it numbers the players by seat. It runs again
 * once the team variant is in, and that answer does reach the running game
 * as team changes (two PCs, 2026-11-30), so teams_balance also gives every
 * session member the list's team (mjolnir_lobby.c). A desired team counts
 * at the start only: a machine asks for none once a match runs, so a join
 * in progress goes to the smaller team (lobby_team_tick), and the host's
 * list keeps following its game's teams (list_teams_tick). */
#ifndef MJOLNIR_TEAMS_CORE_H
#define MJOLNIR_TEAMS_CORE_H
#include <stddef.h>
#include <string.h>

#define TEAMS_SEATS 16
/* The desired team in a player configuration, and its bit in the field mask
   a player-properties message sends (the decoder's presence bits: 0x10). */
#define TEAMS_CONFIG_DESIRED 0x66
#define TEAMS_CONFIG_DESIRED_CU5 0x7e
#define TEAMS_FIELD_DESIRED 0x10

/* Firefight uses teams for co-op. Its player list already has everyone on
   the same team. Do not split it even when the last lobby started CTF.
   A classic match may still have a free-for-all variant at publish time. */
static int teams_competitive(int engine, int lobby, int teams_flag) {
    if (engine == 4) return 0; /* Survival */
    return lobby >= 0 ? lobby : (teams_flag & 1);
}

/* A desired team as our game types know it: 0 red, 1 blue, -1 for any other
   value (0xff is "none"; every team game type here has two teams, and a
   player on any other team ends the game at once as a draw, #229). */
static int teams_desired(int raw) {
    return raw == 0 || raw == 1 ? raw : -1;
}

/* Each present seat's team: its desired team when it has one, and the rest,
   in seat order, on whichever team has fewer players so far (counting those
   who asked), red on a tie. With nobody asking that is red, blue, red,
   blue, the order #229's fix dealt. Every present seat ends on 0 or 1; an
   absent one gets -1. Returns how many kept a team they asked for. */
static int teams_assign(const unsigned char *present, const signed char *desired, signed char *teams) {
    int count[2] = {0, 0}, kept = 0;
    for (int i = 0; i < TEAMS_SEATS; i++) {
        teams[i] = -1;
        if (!present[i]) continue;
        int d = teams_desired(desired[i]);
        if (d < 0) continue;
        teams[i] = (signed char)d;
        count[d]++;
        kept++;
    }
    for (int i = 0; i < TEAMS_SEATS; i++) {
        if (!present[i] || teams[i] >= 0) continue;
        int t = count[1] < count[0] ? 1 : 0;
        teams[i] = (signed char)t;
        count[t]++;
    }
    return kept;
}

/* Write `wanted` (0 or 1) into an outgoing player configuration as its
   desired team, and its bit into the message's field mask when the message
   has one (player-properties sends only the fields its mask names;
   player-add sends them all). Any other `wanted` leaves both alone: the
   game's own 0xff stands. Returns 1 when it wrote. */
static int teams_mark_at(unsigned char *config, unsigned char *mask, long wanted, size_t desired_off) {
    if (wanted != 0 && wanted != 1) return 0;
    config[desired_off] = (unsigned char)wanted;
    if (mask) *mask |= TEAMS_FIELD_DESIRED;
    return 1;
}

static int teams_mark(unsigned char *config, unsigned char *mask, long wanted) {
    return teams_mark_at(config, mask, wanted, TEAMS_CONFIG_DESIRED);
}

/* The session's message table, from the code that fills it (sim 0x4c2d80,
   called once at startup). TEAMS_PROPS_REG matches its player-properties
   entry: the message's two sizes (+0x754, +0x758: 0x88) and then
   `lea rcx, <encoder>; mov [rax+0x760], rcx`. A few instructions on, the
   table's own global is loaded again for the next entry
   (`mov rax, [rip+X]`), which gives the table.

   From a match at `at` with `avail` bytes readable there: the encoder's and
   the global's offsets from `at`. 0 when the bytes are not that shape. */
#define TEAMS_PROPS_LEA 20       /* lea rcx, [rip+rel32] in the pattern */
#define TEAMS_PROPS_PATTERN 34   /* the pattern's length */
#define TEAMS_PROPS_GLOBAL_MAX 0x80 /* the global's load is this near */

static long teams_rel32(const unsigned char *p) {
    int v;
    memcpy(&v, p, 4);
    return v;
}

static int teams_table_offsets(const unsigned char *at, size_t avail, long *encoder, long *global) {
    if (avail < TEAMS_PROPS_PATTERN) return 0;
    const unsigned char *lea = at + TEAMS_PROPS_LEA;
    if (lea[0] != 0x48 || lea[1] != 0x8D || lea[2] != 0x0D) return 0;
    *encoder = TEAMS_PROPS_LEA + 7 + teams_rel32(lea + 3);
    size_t end = avail < TEAMS_PROPS_GLOBAL_MAX ? avail : TEAMS_PROPS_GLOBAL_MAX;
    for (size_t i = TEAMS_PROPS_PATTERN; i + 7 <= end; i++) {
        if (at[i] == 0x48 && at[i + 1] == 0x8B && at[i + 2] == 0x05) {
            *global = (long)i + 7 + teams_rel32(at + i + 3);
            return 1;
        }
    }
    return 0;
}

/* The table's entries (0x40 bytes each, from +0x680 for player-add): the
   name at +0x08 of an entry and the encoder at +0x20. */
#define TEAMS_ADD_NAME 0x688
#define TEAMS_ADD_ENCODER 0x6a0
#define TEAMS_PROPS_NAME 0x748
#define TEAMS_PROPS_ENCODER 0x760
/* Where each message keeps the configuration, and player-properties its
   field mask (encoders sim 0x5361b0 and 0x5365d0). */
#define TEAMS_ADD_CONFIG 0x20
#define TEAMS_PROPS_CONFIG 0x18
#define TEAMS_PROPS_MASK 0x12

#endif
