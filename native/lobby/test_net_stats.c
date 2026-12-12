#define _CRT_SECURE_NO_WARNINGS
#include <assert.h>
#include <stdio.h>
#include "net_stats_core.h"

static ns_state st;
static char out[8192];

static int has(const char *needle) { return strstr(out, needle) != NULL; }

static int lines(void) {
    int n = 0;
    for (const char *p = out; *p; p++) n += *p == '\n';
    return n;
}

static ns_peer peer(uint64_t device, uint64_t ep1, uint16_t id1, uint64_t ep2, uint16_t id2) {
    ns_peer p;
    memset(&p, 0, sizeof p);
    p.device = device;
    p.direct = 0;
    p.rtt_ms = 212;
    p.endpoint[0] = ep1;
    p.id[0] = id1;
    p.endpoints = 1;
    if (ep2) {
        p.endpoint[1] = ep2;
        p.id[1] = id2;
        p.endpoints = 2;
    }
    return p;
}

static ns_network network(uint64_t sent, uint64_t retried, uint64_t received) {
    ns_network n;
    memset(&n, 0, sizeof n);
    n.ok = 1;
    n.relay_rtt_ms = 48;
    n.sent = sent;
    n.retried = retried;
    n.received = received;
    return n;
}

/* `count` messages from `endpoint`, spread evenly over [from, to). */
static void traffic(uint64_t endpoint, uint64_t from, uint64_t to, int count) {
    for (int i = 0; i < count; i++) ns_note_rx(&st, endpoint, from + (to - from) * (uint64_t)i / (uint64_t)count);
}

static size_t check(const ns_network *net, const ns_peer *peers, int count, uint64_t now, const char *why) {
    return ns_check(&st, 0x5000, net, peers, count, now, why, out, sizeof out);
}

/* A new device is named once; the first check only sets the marks; the next
   10 s lines carry the window's counts. */
static void test_first_lines(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0xe2, 4);
    strcpy(p.entity, "7A1B2C3D4E5F6071");
    ns_network n = network(1000, 10, 900);
    traffic(0xe1, 100, 1000, 30);
    check(&n, &p, 1, 1000, NULL);
    assert(has("net: peer 1: relay connection, endpoints 3,4, entity 7A1B2C3D4E5F6071\n"));
    assert(lines() == 1);

    traffic(0xe1, 1000, 6000, 150);
    traffic(0xe2, 1000, 6000, 100);
    p.queued = 2;
    p.timed_out = 5;
    p.canceled = 1;
    check(&n, &p, 1, 6000, NULL);
    assert(lines() == 0); /* nothing due */

    traffic(0xe1, 6000, 11000, 150);
    traffic(0xe2, 6000, 11000, 100);
    ns_network n2 = network(3000, 30, 2900);
    n2.dropped = 4;
    p.timed_out = 7;
    check(&n2, &p, 1, 11000, NULL);
    assert(has("net: relay 48 ms; packets out 2000 (retried 20, 1.0%), in 2000, dropped 4; sends queued 0, "
               "timed out 0 (last 10 s)\n"));
    /* The 500 messages since the marks; the 30 before them are not counted. */
    assert(has("net: peer 1 avg rtt 212 ms; in 500 msgs, last 0.03 s ago; out queued 2 active 0, timed out 7, canceled 1\n"));
    assert(!has("relay connection")); /* named once */
    assert(lines() == 2);
}

/* A device is heard while any of its endpoints talks: at a normal match end
   the simulation's channel endpoint stays silent through the post-game while
   the other talks. It is quiet once all of them stop, with a line each
   second, and one line when it is heard again. Both endpoints have talked
   for 11 s, past the settling time. */
static void test_quiet_device(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0xe2, 4);
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 11000, 440);
    traffic(0xe2, 0, 11000, 440);
    check(&n, &p, 1, 11000, NULL);
    /* e1 stops at 10975; e2 goes on: not quiet. */
    traffic(0xe2, 11000, 14500, 140);
    check(&n, &p, 1, 14500, NULL);
    assert(lines() == 0);
    traffic(0xe2, 14500, 15500, 40); /* last at 15475 */
    check(&n, &p, 1, 15500, NULL);
    assert(lines() == 0);
    /* Now both are silent. */
    check(&n, &p, 1, 18500, NULL);
    assert(has("net: peer 1 quiet 3.0 s; out queued 0 active 0, timed out 0\n"));
    assert(lines() == 1);
    check(&n, &p, 1, 19500, NULL);
    assert(has("net: peer 1 quiet 4.0 s"));
    /* e1 is heard again at 20200: one line with the gap. */
    ns_note_rx(&st, 0xe1, 20200);
    check(&n, &p, 1, 20500, NULL);
    assert(has("net: peer 1 heard again after 4.7 s quiet\n"));
    assert(lines() == 1);
    check(&n, &p, 1, 20900, NULL);
    assert(lines() == 0);
}

/* A 3.3 s gap that starts and ends between two checks still gets its line. */
static void test_gap_between_checks(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 11000, 440);
    check(&n, &p, 1, 11000, NULL);
    traffic(0xe1, 11000, 11400, 16); /* last at 11375 */
    check(&n, &p, 1, 12000, NULL); /* age 0.6 s: not quiet */
    assert(lines() == 0);
    ns_note_rx(&st, 0xe1, 14700);
    check(&n, &p, 1, 14900, NULL);
    assert(has("net: peer 1 heard again after 3.3 s quiet\n"));
    assert(lines() == 1);
}

/* A new device's pauses in its first 10 s (a join's handshake) are not
   counted; a silence that goes on past them is. */
static void test_settling(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 1000, 40); /* last at 975 */
    check(&n, &p, 1, 1000, NULL);
    check(&n, &p, 1, 4000, NULL); /* 3.0 s quiet, unsettled */
    assert(lines() == 0);
    ns_note_rx(&st, 0xe1, 4500); /* a 3.5 s pause that began unsettled */
    check(&n, &p, 1, 4600, NULL);
    assert(lines() == 0);
    traffic(0xe1, 4500, 9000, 180); /* last at 8975 */
    check(&n, &p, 1, 9000, NULL);
    check(&n, &p, 1, 11000, NULL); /* settled, 2.0 s quiet */
    assert(!has("quiet"));
    check(&n, &p, 1, 12500, NULL);
    assert(has("net: peer 1 quiet 3.5 s"));
    ns_note_rx(&st, 0xe1, 13000);
    check(&n, &p, 1, 13100, NULL);
    assert(has("net: peer 1 heard again after 4.0 s quiet\n"));
}

/* After 60 s of quiet lines, one last line, then nothing until it is heard. */
static void test_quiet_cap(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 11000, 440); /* last at 10975 */
    check(&n, &p, 1, 11000, NULL);
    int quiet_lines = 0, capped = 0;
    for (uint64_t t = 12000; t <= 80000; t += 1000) {
        check(&n, &p, 1, t, NULL);
        if (strstr(out, "peer 1 quiet") && !strstr(out, "no more lines")) quiet_lines++;
        if (strstr(out, "no more lines until it is heard again")) capped++;
    }
    /* Each second from 3 s to 9 s after its last message (7), then every 5 s
       to 59 s (10). */
    assert(quiet_lines == 17);
    assert(capped == 1);
    ns_note_rx(&st, 0xe1, 80500);
    check(&n, &p, 1, 81000, NULL);
    assert(has("net: peer 1 heard again after 69.5 s quiet\n"));
}

/* A device that sends little (another joiner's, on a joiner) is never quiet. */
static void test_not_a_talker(void) {
    memset(&st, 0, sizeof st);
    ns_peer p[2] = {peer(0xd1, 0xe1, 3, 0, 0), peer(0xd2, 0xe5, 7, 0, 0)};
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 1000, 40);
    ns_note_rx(&st, 0xe5, 200);
    ns_note_rx(&st, 0xe5, 300);
    check(&n, p, 2, 1000, NULL);
    for (uint64_t t = 2000; t <= 30000; t += 1000) {
        traffic(0xe1, t - 1000, t, 40);
        if (t == 20000) ns_note_rx(&st, 0xe5, 19900); /* a lone message after a long gap */
        check(&n, p, 2, t, NULL);
        assert(!has("peer 2 quiet") && !has("peer 2 heard"));
        if (t == 21000) assert(has("net: peer 2 avg rtt 212 ms; in 1 msgs, last 1.10 s ago;"));
    }
}

/* A device that left says how long before it was last heard, and drops out
   of the lines; one Party no longer lists is forgotten. */
static void test_device_left(void) {
    memset(&st, 0, sizeof st);
    ns_peer p[2] = {peer(0xd1, 0xe1, 3, 0, 0), peer(0xd2, 0xe5, 7, 0, 0)};
    ns_network n = network(0, 0, 0);
    traffic(0xe1, 0, 11000, 440);
    traffic(0xe5, 0, 11000, 440);
    check(&n, p, 2, 11000, NULL);
    traffic(0xe1, 11000, 16000, 200);
    traffic(0xe5, 11000, 13000, 80); /* quiet from 12975 */
    check(&n, p, 2, 16000, NULL);
    assert(has("net: peer 2 quiet 3.0 s"));
    traffic(0xe1, 16000, 23000, 280);
    double heard = 0;
    assert(ns_device_left(&st, 0xd2, 23000, &heard) == 2);
    assert(heard > 10.02 && heard < 10.03);
    check(&n, p, 2, 23000, NULL);
    assert(has("net: peer 1 avg rtt"));
    assert(!has("peer 2"));
    /* Party stops listing it; a new device takes the next number. */
    ns_peer q[2] = {p[0], peer(0xd3, 0xe9, 9, 0, 0)};
    check(&n, q, 2, 24000, NULL);
    assert(has("net: peer 3: relay connection, endpoints 9\n"));
    assert(ns_device_left(&st, 0xd2, 25000, &heard) == 0);
    assert(heard < 0);
    assert(ns_device_left(&st, 0xd4, 25000, NULL) == 0);
}

/* A forced snapshot writes the 10 s lines at once, for the window so far. */
static void test_snapshot(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(100, 0, 100);
    traffic(0xe1, 0, 1000, 40);
    check(&n, &p, 1, 1000, NULL);
    traffic(0xe1, 1000, 4000, 120);
    ns_note_rx(&st, 0xe1, 4000);
    ns_network n2 = network(400, 3, 380);
    check(&n2, &p, 1, 4200, "a channel close");
    assert(has("net: relay 48 ms; packets out 300 (retried 3, 1.0%), in 280, dropped 0; sends queued 0, timed out 0 "
               "(last 3 s, at a channel close)\n"));
    assert(has("net: peer 1 avg rtt 212 ms; in 121 msgs, last 0.20 s ago;"));
    /* The next regular lines are 10 s after the snapshot. */
    check(&n2, &p, 1, 11000, NULL);
    assert(!has("net: relay"));
    check(&n2, &p, 1, 14200, NULL);
    assert(has("(last 10 s)"));
}

/* Party's counters can start again (a dead peer moved to the relay): the
   window counts from zero rather than wrapping. */
static void test_counter_restart(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    p.timed_out = 50;
    p.canceled = 9;
    ns_network n = network(5000, 40, 4900);
    n.dropped = 40;
    n.timed_out = 7;
    check(&n, &p, 1, 1000, NULL);
    ns_network n2 = network(120, 4, 100);
    n2.dropped = 4;
    p.timed_out = 2;
    p.canceled = 0;
    check(&n2, &p, 1, 11000, NULL);
    assert(has("net: relay 48 ms; packets out 120 (retried 4, 3.3%), in 100, dropped 4; sends queued 0, timed out 0 "
               "(last 10 s)\n"));
    assert(has("timed out 2, canceled 0\n"));
    assert(!has("1844674407"));
}

/* Statistics Party could not give, and a round trip it does not know. */
static void test_unknowns(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    p.rtt_ms = -1;
    p.direct = -1;
    ns_network bad;
    memset(&bad, 0, sizeof bad);
    check(&bad, &p, 1, 1000, NULL);
    assert(has("net: peer 1: unknown connection, endpoints 3\n"));
    check(&bad, &p, 1, 11000, NULL);
    assert(has("net: network statistics unavailable (last 10 s)\n"));
    assert(has("net: peer 1 avg rtt ?; in 0 msgs, last never;"));
    p.direct = 1;
    check(&bad, &p, 1, 12000, NULL);
    assert(has("net: peer 1: now a direct connection\n"));
}

/* A new network numbers its devices from 1 again and sets new marks. */
static void test_new_network(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(0, 0, 0);
    check(&n, &p, 1, 1000, NULL);
    ns_peer q = peer(0xd7, 0xea, 5, 0, 0);
    ns_check(&st, 0x6000, &n, &q, 1, 2000, NULL, out, sizeof out);
    assert(has("net: peer 1: relay connection, endpoints 5\n"));
    ns_check(&st, 0x6000, &n, &q, 1, 3000, NULL, out, sizeof out);
    assert(lines() == 0); /* the marks are new: nothing due until 12 s */
    /* No devices: nothing at all. */
    assert(ns_check(&st, 0x6000, &n, NULL, 0, 20000, "a channel close", out, sizeof out) == 0);
}

/* A destroyed endpoint is forgotten; its handle reused starts from nothing.
   A full sender table lets go of the one heard from longest ago. */
static void test_senders(void) {
    memset(&st, 0, sizeof st);
    ns_note_rx(&st, 0xe1, 100);
    ns_note_rx(&st, 0xe1, 200);
    assert(ns_sender_find(&st, 0xe1)->rx == 2);
    ns_forget_endpoint(&st, 0xe1);
    assert(!ns_sender_find(&st, 0xe1));
    ns_note_rx(&st, 0xe1, 5000);
    assert(ns_sender_find(&st, 0xe1)->rx == 1);
    assert(ns_sender_find(&st, 0xe1)->settled_at == 5000 + NS_SETTLE_MS);
    ns_note_rx(&st, 0, 5000); /* no endpoint: ignored */
    for (uint64_t k = 0; k < NS_SENDERS; k++) ns_note_rx(&st, 0x1000 + k, 6000 + k);
    assert(st.senders == NS_SENDERS);
    assert(!ns_sender_find(&st, 0xe1)); /* heard at 5000, the oldest */
    assert(ns_sender_find(&st, 0x1000 + NS_SENDERS - 1));
}

/* A pump that stalls hands over its backlog all at once: the stall gets its
   own line and is left out of every quiet time. */
static void test_pump_stall(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    ns_network n = network(0, 0, 0);
    char line[160];
    for (uint64_t t = 16; t <= 11984; t += 16) {
        assert(ns_pump(&st, t, line, sizeof line) == 0);
        ns_note_rx(&st, 0xe1, t);
        if (t % 1000 < 16) check(&n, &p, 1, t, NULL);
    }
    check(&n, &p, 1, 12000, NULL);
    /* No pump for 3 s, then the backlog. */
    assert(ns_pump(&st, 15000, line, sizeof line) > 0);
    assert(strcmp(line, "net: Party not pumped for 3.0 s (a hitch or a load); quiet times leave it out\n") == 0);
    check(&n, &p, 1, 15000, NULL); /* before this pass's messages */
    assert(!has("quiet"));
    for (int i = 0; i < 40; i++) ns_note_rx(&st, 0xe1, 15000);
    check(&n, &p, 1, 15016, NULL);
    assert(!has("quiet"));
    assert(!has("heard again"));
    /* A real silence after the stall is still seen, measured without it. */
    for (uint64_t t = 15016; t <= 18100; t += 16) assert(ns_pump(&st, t, line, sizeof line) == 0);
    check(&n, &p, 1, 18100, NULL);
    assert(has("net: peer 1 quiet 3.1 s"));
    /* With no device known, a stall writes nothing (a load before a match). */
    memset(&st, 0, sizeof st);
    ns_pump(&st, 1000, line, sizeof line);
    assert(ns_pump(&st, 9000, line, sizeof line) == 0);
}

/* A small buffer is cut, never overrun, and stays terminated. */
static void test_small_buffer(void) {
    memset(&st, 0, sizeof st);
    ns_peer p = peer(0xd1, 0xe1, 3, 0, 0);
    strcpy(p.entity, "7A1B2C3D4E5F6071");
    ns_network n = network(0, 0, 0);
    char tiny[24];
    memset(tiny, 'x', sizeof tiny);
    size_t len = ns_check(&st, 0x5000, &n, &p, 1, 1000, NULL, tiny, sizeof tiny);
    assert(len == sizeof tiny - 1);
    assert(tiny[sizeof tiny - 1] == 0);
    assert(strncmp(tiny, "net: peer 1: relay conn", 23) == 0);
}

int main(void) {
    test_first_lines();
    test_quiet_device();
    test_gap_between_checks();
    test_settling();
    test_quiet_cap();
    test_not_a_talker();
    test_device_left();
    test_snapshot();
    test_counter_restart();
    test_unknowns();
    test_new_network();
    test_senders();
    test_pump_stall();
    test_small_buffer();
    printf("net stats: all tests passed\n");
    return 0;
}
