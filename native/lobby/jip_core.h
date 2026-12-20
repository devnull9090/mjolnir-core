/* Join in progress, the decisions (mjolnir_lobby.c inject_players; #233, #489).
 *
 * The host's simulation keeps a live machine table (TLS +0xf0: mask +4, 6-byte
 * identifiers +8 per peer index) and maintains it from the session itself:
 * measured on two PCs (2026-11-29), a peer that left was dropped from it at
 * once, its player kept but detached (machine -1), and when that player came
 * back the simulation put its machine back and reattached the player with no
 * help. The game options' copy of the table (G +0x26c/+0x270), which the
 * inject used to read and write, is filled at the match's start and never
 * follows those changes. Deciding from that copy, the inject:
 * - logged a rejoining player as "waiting for its old connection" for the rest
 *   of the match (#489, 2026-11-28: 15 minutes) while the old machine was long
 *   gone, and
 * - rebuilt the live table from the copy whenever it added a machine, which
 *   removed every machine the simulation had put back itself and detached
 *   those players (on the test rig the rejoined player died and stayed dead).
 *
 * So every decision here reads the live table, and the next table is always
 * the live one plus the newcomer: nothing live is ever dropped. One case still
 * waits: another live machine has the newcomer's identifier, which means the
 * old connection is still up (the same player back before the host timed the
 * old one out). A second machine with one identifier made the host close every
 * connection and disband the session (#233, 2026-10-24).
 *
 * Portable: test_jip.c builds this with nothing else. */
#ifndef JIP_CORE_H
#define JIP_CORE_H

#include <string.h>

/* A session has 17 peer slots; each machine identifier is 6 bytes. */
#define JIP_PEERS 17
#define JIP_ID_BYTES 6
#define JIP_IDS_BYTES (JIP_PEERS * JIP_ID_BYTES)

/* These offsets are relative to game globals (TLS +0x60). The embedded
 * game options start 0x10 bytes later. CU5 changed the player stride, but
 * both builds start the table in the same place. Steam CU5 27436018 reads
 * the mask and IDs at sim+217413 and walks the players at sim+217442. */
static size_t sim_g_mach_mask_off(void) { return 0x26cu; }
static size_t sim_g_mach_ids_off(void) { return 0x270u; }
static size_t sim_g_players_off(void) { return 0x2e0u; }

/* The shared session parameter omits the options' local-machine fields. */
static void jip_copy_players(unsigned char *header, unsigned char *players, const unsigned char *g, size_t stride) {
    size_t shared = sizeof(unsigned) + JIP_IDS_BYTES;
    memcpy(header, g + sim_g_mach_mask_off(), shared);
    memset(header + shared, 0, 0x74 - shared);
    memcpy(players, g + sim_g_players_off(), 16 * stride);
}

/* A session member can arrive before its simulation player, or while the
 * old player's machine is still attached. A detached player's machine is -1. */
static int jip_seat_attached(unsigned peers, int peer, const unsigned char *record) {
    unsigned short salt;
    short machine;
    if (!record || peer < 0 || peer >= JIP_PEERS || !(peers & (1u << peer))) return 0;
    memcpy(&salt, record, sizeof salt);
    memcpy(&machine, record + 0x1a, sizeof machine);
    return salt && machine == peer;
}

/* What a session peer needs. */
enum jip_need {
    JIP_NOTHING,   /* its machine is live and a player is on it */
    JIP_PLAYERS,   /* its machine is live (the simulation added it) but no player is on it */
    JIP_MACHINE,   /* its machine is not live: add it, then its players */
    JIP_WAIT,      /* another live machine has its identifier: the old connection is up */
};

/* The live machine other than `peer` whose identifier, in `ids`
 * (JIP_ID_BYTES per peer index), is `fresh`; -1 if none. */
static int jip_find_twin(unsigned live_mask, const unsigned char *ids, int peer, const unsigned char *fresh) {
    for (int q = 0; q < JIP_PEERS; q++) {
        if (q == peer || !(live_mask & (1u << q))) continue;
        if (memcmp(ids + q * JIP_ID_BYTES, fresh, JIP_ID_BYTES) == 0) return q;
    }
    return -1;
}

/* What session peer `peer`, whose identifier is `fresh`, needs. `with_player`
 * has a bit per machine index a live player is on. The twin test comes first,
 * even when the peer's own machine is live already. */
static enum jip_need jip_peer_need(unsigned live_mask, const unsigned char *ids, unsigned with_player, int peer,
                                   const unsigned char *fresh) {
    if (peer < 0 || peer >= JIP_PEERS) return JIP_NOTHING;
    unsigned bit = 1u << peer;
    if ((live_mask & bit) && (with_player & bit)) return JIP_NOTHING;
    if (jip_find_twin(live_mask, ids, peer, fresh) >= 0) return JIP_WAIT;
    return (live_mask & bit) ? JIP_PLAYERS : JIP_MACHINE;
}

/* The table that adds `peer` (identifier `fresh`) to the live one: every live
 * machine kept with its identifier, the newcomer's slot set. A slot that is
 * live already is left as it is. `out_ids` holds JIP_IDS_BYTES; slots outside
 * the mask are zero. */
static unsigned jip_next_table(unsigned live_mask, const unsigned char *ids, int peer, const unsigned char *fresh,
                               unsigned char *out_ids) {
    memset(out_ids, 0, JIP_IDS_BYTES);
    for (int q = 0; q < JIP_PEERS; q++)
        if (live_mask & (1u << q)) memcpy(out_ids + q * JIP_ID_BYTES, ids + q * JIP_ID_BYTES, JIP_ID_BYTES);
    if (peer < 0 || peer >= JIP_PEERS || (live_mask & (1u << peer))) return live_mask;
    memcpy(out_ids + peer * JIP_ID_BYTES, fresh, JIP_ID_BYTES);
    return live_mask | (1u << peer);
}

#endif
