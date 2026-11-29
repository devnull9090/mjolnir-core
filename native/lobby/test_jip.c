/* Portable tests for jip_core.h: what a session peer needs from the host's
 * join-in-progress inject, and that the table it writes keeps every live
 * machine (#233, #489). The states are the two-PC test's log lines
 * (2026-11-29) and the playtests' (2026-10-24, 2026-11-28). */
#include <stdio.h>
#include <stdlib.h>
#include "jip_core.h"

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static void set_id(unsigned char *ids, int peer, unsigned a, unsigned short b) {
    unsigned char *p = ids + peer * JIP_ID_BYTES;
    memcpy(p, &a, 4);
    memcpy(p + 4, &b, 2);
}

static void id_of(unsigned a, unsigned short b, unsigned char out[JIP_ID_BYTES]) {
    memcpy(out, &a, 4);
    memcpy(out + 4, &b, 2);
}

/* Every live machine is in the next table, with the same identifier. */
static int keeps_live(unsigned live_mask, const unsigned char *ids, unsigned next_mask, const unsigned char *next) {
    for (int q = 0; q < JIP_PEERS; q++) {
        if (!(live_mask & (1u << q))) continue;
        if (!(next_mask & (1u << q))) return 0;
        if (memcmp(ids + q * JIP_ID_BYTES, next + q * JIP_ID_BYTES, JIP_ID_BYTES) != 0) return 0;
    }
    return 1;
}

int main(void) {
    unsigned char live[JIP_IDS_BYTES], next[JIP_IDS_BYTES], fresh[JIP_ID_BYTES];
    const unsigned host = 0x7346f6cb, joiner = 0x1f398e0c;

    /* 15:00:29: PC 3 back on peer 1; the simulation put machine 1 back and its
     * player on it (live 00003, players 0@0 1@1). The inject's copy still had
     * the old machine at 2; the live table does not. Nothing to do. */
    memset(live, 0, sizeof live);
    set_id(live, 0, host, 0);
    set_id(live, 1, joiner, 0);
    id_of(joiner, 0, fresh);
    CHECK(jip_peer_need(0x3, live, 0x3, 1, fresh) == JIP_NOTHING);
    /* The same moment before the player is reattached: machine live, no player. */
    CHECK(jip_peer_need(0x3, live, 0x1, 1, fresh) == JIP_PLAYERS);

    /* A new joiner whose machine the simulation has not added: add it. */
    CHECK(jip_peer_need(0x1, live, 0x1, 1, fresh) == JIP_MACHINE);

    /* The #233 case (2026-10-24): machine 3 has the newcomer's identifier and
     * its connection is up. Wait, whether or not the newcomer's own machine is
     * live already. */
    memset(live, 0, sizeof live);
    set_id(live, 0, 0x1, 0);
    set_id(live, 3, 0x0f78fe2c, 0);
    id_of(0x0f78fe2c, 0, fresh);
    CHECK(jip_find_twin(0x9, live, 4, fresh) == 3);
    CHECK(jip_peer_need(0x9, live, 0x9, 4, fresh) == JIP_WAIT);
    set_id(live, 4, 0x0f78fe2c, 0);
    CHECK(jip_peer_need(0x19, live, 0x9, 4, fresh) == JIP_WAIT);
    /* Once machine 3 has gone from the live table, the twin has gone too. */
    CHECK(jip_find_twin(0x11, live, 4, fresh) == -1);
    CHECK(jip_peer_need(0x11, live, 0x1, 4, fresh) == JIP_PLAYERS);

    /* The low two bytes count: 0f78fe2c 0001 is another machine. */
    id_of(0x0f78fe2c, 1, fresh);
    CHECK(jip_find_twin(0x9, live, 4, fresh) == -1);

    /* 2026-11-28 shape: machines 0-4 and a rejoined player on 5 (live, the
     * simulation's), then a newcomer on 6. The next table keeps all six; the
     * old code built it from a copy without 5 and detached that player. */
    memset(live, 0, sizeof live);
    for (int q = 0; q <= 5; q++) set_id(live, q, 0x1000 + (unsigned)q, (unsigned short)q);
    id_of(0x339a25ac, 0, fresh);
    unsigned mask = jip_next_table(0x3f, live, 6, fresh, next);
    CHECK(mask == 0x7f);
    CHECK(keeps_live(0x3f, live, mask, next));
    CHECK(memcmp(next + 6 * JIP_ID_BYTES, fresh, JIP_ID_BYTES) == 0);

    /* Slots outside the live mask are not carried over (stale bytes in the
     * caller's buffer), and the highest slot (16) works as any other. */
    set_id(live, 9, 0xdeadbeef, 9);
    mask = jip_next_table(0x3f, live, 16, fresh, next);
    CHECK(mask == (0x3fu | 0x10000u));
    CHECK(keeps_live(0x3f, live, mask, next));
    unsigned char zero[JIP_ID_BYTES] = {0};
    CHECK(memcmp(next + 9 * JIP_ID_BYTES, zero, JIP_ID_BYTES) == 0);
    CHECK(memcmp(next + 16 * JIP_ID_BYTES, fresh, JIP_ID_BYTES) == 0);

    /* Every combination of a small live table and a newcomer keeps the live
     * machines. */
    for (unsigned m = 0; m < 0x100; m++) {
        for (int peer = 0; peer < 9; peer++) {
            unsigned got = jip_next_table(m, live, peer, fresh, next);
            CHECK(keeps_live(m, live, got, next));
            CHECK(got == (m | (1u << peer)));
        }
    }

    /* Out of range: nothing to do, and the table is the live one. */
    CHECK(jip_peer_need(0x1, live, 0x1, 17, fresh) == JIP_NOTHING);
    CHECK(jip_next_table(0x3, live, 17, fresh, next) == 0x3);

    printf("jip: %d checks passed\n", checks);
    return 0;
}
