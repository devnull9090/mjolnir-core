/* Network statistics per Party device, the portable part (net_stats.h asks
   PlayFab Party and writes the lines to fireteam.log).

   #498: at the 2026-11-28 playtest (host about 200 ms away) players kept
   dropping out of matches, and nothing in fireteam.log said whether a
   connection had been getting worse or was cut. A game's traffic all goes
   through its Party network: the Blam simulation's and the engine's both
   arrive as Party messages from another device's endpoints (the Blam
   transport keeps two endpoints per peer, one per channel).

   - **Each device, once:** "net: peer N:" with its connection type (relay or
     direct), its endpoints' ids and the PlayFab entity of its first user.
   - **Every 10 s** while the network has another device: one line for the
     network (Party's relay round trip; protocol packets sent, retried,
     dropped and received; our sends queued and timed out) and one per
     device (Party's average round trip to it; the messages it sent and how
     long ago the last came; our sends to it queued, in flight, timed out and
     canceled). Counts are for the window the network's line names.
     Party's averages are slow (two PCs, 2026-11-30, a direct connection):
     the device's stayed at 8 ms through a minute of 200 ms added lag, read
     210 ms on a connection made under that lag, and took over a minute to
     come down once it stopped. The relay's did not move either. They tell
     a far peer from a near one, not a spike; the message gaps do that.
   - **A device that was talking and goes quiet** (nothing from any of its
     endpoints) for 3 s gets a line each second until it has been quiet
     10 s, then every 5 s, up to 60 s, until it is heard again, and then one
     line with how long it was quiet. A gap of 3 s or more that ended
     between two checks gets that line too. A device that never sent much
     (another joiner's, seen from a joiner) is never "quiet", and a new
     one's pauses in its first 10 s don't count. Per device, not per
     endpoint: at a normal match end the simulation closes its channel
     (reason 10) and that endpoint stays silent through the post-game while
     the other keeps talking (two PCs, 2026-11-30); in both hard drops tried,
     every endpoint went silent together.
   - **A device leaving the network** says how long before it was last
     heard (ns_device_left).
   - **A forced snapshot** (a simulation channel closing) writes the 10 s
     lines at once, for the window so far.
   - **Messages are timed when the game hands them over** (its Party pump,
     each frame), not when they arrived. A pump that stalls (a hitch, a map
     load) would make every device look quiet and then heard again, so a
     stall of NS_STALL_MS or more is written as its own line and left out of
     every quiet time (ns_pump).

   Only the thread that pumps Party's state changes calls these. */
#ifndef NET_STATS_CORE_H
#define NET_STATS_CORE_H
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define NS_DEVICES 32
#define NS_SENDERS 128
#define NS_DEVICE_ENDPOINTS 8
#define NS_REPORT_MS 10000ull
/* 3 s: a host loading a match went quiet for about 2 s (two PCs,
   2026-11-30); the 2026-11-28 drops followed 12-13 s of trouble. */
#define NS_QUIET_MS 3000ull
#define NS_QUIET_LINES_MS 60000ull
#define NS_QUIET_FAST_MS 10000ull /* a quiet line each second until then, */
#define NS_QUIET_SLOW_MS 5000ull  /* then every 5 s */
#define NS_STALL_MS 500ull
/* A new device's pauses are not counted for 10 s from its first message: a
   join's handshake pauses for seconds (3.0 s seen on two PCs, 4 s after the
   join). */
#define NS_SETTLE_MS 10000ull
/* Messages over the last two report windows that make a device a talker,
   one whose silence means something. A simulation peer sends dozens a
   second. */
#define NS_TALKING 10u

/* One sending endpoint: filled per received message, read at each check. */
typedef struct {
    uint64_t endpoint;
    uint64_t device;     /* its device, once a check has seen it (0 before) */
    uint64_t last_rx;    /* ms tick of its latest message */
    uint64_t settled_at; /* its first message + NS_SETTLE_MS */
    uint32_t rx;         /* messages from it */
} ns_sender;

/* One remote device as Party reports it at a check. */
typedef struct {
    uint64_t device;
    int direct;                                   /* 1 direct peer connection, 0 relay, -1 unknown */
    int rtt_ms;                                   /* Party's average round trip to it, -1 unknown */
    uint64_t queued, active, timed_out, canceled; /* our sends toward it; the last two since the network began */
    int endpoints;
    uint64_t endpoint[NS_DEVICE_ENDPOINTS];
    uint16_t id[NS_DEVICE_ENDPOINTS];
    char entity[40]; /* "" when none */
} ns_peer;

/* The network's totals since it began, as Party reports them. */
typedef struct {
    int ok;
    uint64_t relay_rtt_ms, sent, retried, dropped, received, queued, timed_out;
} ns_network;

typedef struct {
    uint64_t device;
    int number, direct, left;
    uint64_t last_rx;        /* ms tick of the latest message from any of its endpoints */
    uint64_t settled_at;     /* the earliest of its endpoints' settled_at; pauses before it don't count */
    uint64_t resumed_at;     /* ms tick of the first message after a gap of NS_QUIET_MS or more, 0 none */
    uint64_t resumed_gap;    /* that gap, ms */
    uint32_t rx, rx_mark;    /* its endpoints' messages now, and at the last report */
    uint32_t rx_last_window; /* its messages in the last full report window */
    uint64_t timed_out_mark, canceled_mark;
    uint64_t checked; /* the last check */
    int quiet, quiet_capped;
    uint64_t quiet_start; /* its last message before the silence being reported */
    uint64_t quiet_line;  /* when its last quiet line went out, 0 none in this silence */
} ns_device;

typedef struct {
    uint64_t network;
    ns_device d[NS_DEVICES];
    int n, next_number;
    ns_sender s[NS_SENDERS];
    int senders;
    uint64_t last_report; /* 0 until the first check with a device sets the marks */
    ns_network net_mark;
    uint64_t last_pump; /* the previous pump pass */
} ns_state;

/* ms from `then` to `now`, 0 if `then` is not before it. */
static uint64_t ns_since(uint64_t now, uint64_t then) { return then && now > then ? now - then : 0; }

/* A Party counter's growth since its mark. Party's counters can start again
   (the network's did when a dead peer moved to the relay, 2026-11-30): then
   the count is from zero. */
static uint64_t ns_delta(uint64_t now, uint64_t mark) { return now >= mark ? now - mark : now; }

static ns_sender *ns_sender_find(ns_state *st, uint64_t endpoint) {
    for (int k = 0; k < st->senders; k++)
        if (st->s[k].endpoint == endpoint) return &st->s[k];
    return NULL;
}

static ns_device *ns_device_find(ns_state *st, uint64_t device) {
    for (int k = 0; k < st->n; k++)
        if (st->d[k].device == device) return &st->d[k];
    return NULL;
}

/* A message from `endpoint` at `now`. A full table lets go of the sender
   heard from longest ago. Once a check has tied the endpoint to its device,
   the device's gaps are measured here: a gap is a time with nothing from
   any of its endpoints. */
static void ns_note_rx(ns_state *st, uint64_t endpoint, uint64_t now) {
    if (!endpoint) return;
    ns_sender *s = ns_sender_find(st, endpoint);
    if (!s) {
        if (st->senders == NS_SENDERS) {
            int oldest = 0;
            for (int k = 1; k < st->senders; k++)
                if (st->s[k].last_rx < st->s[oldest].last_rx) oldest = k;
            st->s[oldest] = st->s[--st->senders];
        }
        s = &st->s[st->senders++];
        memset(s, 0, sizeof *s);
        s->endpoint = endpoint;
        s->settled_at = now + NS_SETTLE_MS;
    }
    s->last_rx = now;
    s->rx++;
    ns_device *d = s->device ? ns_device_find(st, s->device) : NULL;
    if (!d) return;
    if (ns_since(now, d->last_rx) >= NS_QUIET_MS) {
        d->resumed_at = now;
        d->resumed_gap = now - d->last_rx;
    }
    if (now > d->last_rx) d->last_rx = now;
}

/* An endpoint destroyed: its handle may be reused for a new one. */
static void ns_forget_endpoint(ns_state *st, uint64_t endpoint) {
    for (int k = 0; k < st->senders; k++)
        if (st->s[k].endpoint == endpoint) {
            st->s[k] = st->s[--st->senders];
            return;
        }
}

/* A device left the network: its number (0 if never seen) and how long
   before `now` it was last heard (-1 never). It stays known, and out of the
   log, until Party stops listing it. */
static int ns_device_left(ns_state *st, uint64_t device, uint64_t now, double *heard_s) {
    ns_device *d = ns_device_find(st, device);
    if (heard_s) *heard_s = d && d->last_rx ? (double)ns_since(now, d->last_rx) / 1000.0 : -1.0;
    if (!d) return 0;
    d->left = 1;
    return d->number;
}

/* Appends to out (size bytes, kept 0-terminated); returns the new length. */
static size_t ns_put(char *out, size_t size, size_t at, const char *fmt, ...) {
    if (!size || at >= size - 1) return at;
    va_list args;
    va_start(args, fmt);
    int wrote = vsnprintf(out + at, size - at, fmt, args);
    va_end(args);
    if (wrote < 0) return at;
    at += (size_t)wrote;
    return at < size ? at : size - 1;
}

/* The start of a pump pass, before its messages. A stall since the last
   pass is moved out of every quiet time: each time an endpoint or a device
   was last heard moves forward by it. Returns the line it needs, if any. */
static size_t ns_pump(ns_state *st, uint64_t now, char *out, size_t size) {
    size_t at = 0;
    if (size) out[0] = 0;
    uint64_t stall = ns_since(now, st->last_pump);
    st->last_pump = now;
    if (stall < NS_STALL_MS) return 0;
    for (int k = 0; k < st->senders; k++)
        if (st->s[k].last_rx) st->s[k].last_rx += stall;
    for (int k = 0; k < st->n; k++) {
        ns_device *d = &st->d[k];
        if (d->last_rx) d->last_rx += stall;
        if (d->quiet_start) d->quiet_start += stall;
    }
    if (st->n)
        at = ns_put(out, size, at, "net: Party not pumped for %.1f s (a hitch or a load); quiet times leave it out\n",
                    (double)stall / 1000.0);
    return at;
}

static const char *ns_link(int direct) { return direct == 1 ? "direct" : direct == 0 ? "relay" : "unknown"; }

static void ns_rtt(char *buf, size_t size, int rtt_ms) {
    if (rtt_ms >= 0) snprintf(buf, size, "%d ms", rtt_ms);
    else snprintf(buf, size, "?");
}

/* One device's silence at a check: the lines it needs. */
static size_t ns_check_quiet(ns_device *d, const ns_peer *p, uint64_t now, char *out, size_t size, size_t at) {
    uint32_t window = d->rx_last_window + (d->rx - d->rx_mark);
    int settled = d->settled_at && now >= d->settled_at;
    int talking = d->quiet || (window >= NS_TALKING && settled);
    /* A gap that ended: counted if it was being reported, or began once the
       device had settled. */
    int counted = d->quiet || (d->settled_at && d->resumed_at - d->resumed_gap >= d->settled_at);
    if (d->resumed_at > d->checked && counted && talking) {
        at = ns_put(out, size, at, "net: peer %d heard again after %.1f s quiet\n", d->number,
                    (double)d->resumed_gap / 1000.0);
        d->quiet = 0;
        d->quiet_capped = 0;
    }
    uint64_t age = ns_since(now, d->last_rx);
    if (d->last_rx && age >= NS_QUIET_MS && talking) {
        if (!d->quiet) {
            d->quiet = 1;
            d->quiet_capped = 0;
            d->quiet_start = d->last_rx;
            d->quiet_line = 0;
        }
        if (age <= NS_QUIET_LINES_MS) {
            /* Each second for the first 10 s, then every 5 s. */
            if (age < NS_QUIET_FAST_MS || !d->quiet_line || ns_since(now, d->quiet_line) >= NS_QUIET_SLOW_MS) {
                d->quiet_line = now;
                at = ns_put(out, size, at, "net: peer %d quiet %.1f s; out queued %llu active %llu, timed out %llu\n",
                            d->number, (double)age / 1000.0, (unsigned long long)p->queued,
                            (unsigned long long)p->active,
                            (unsigned long long)ns_delta(p->timed_out, d->timed_out_mark));
            }
        } else if (!d->quiet_capped) {
            d->quiet_capped = 1;
            at = ns_put(out, size, at, "net: peer %d quiet %.0f s; no more lines until it is heard again\n", d->number,
                        (double)age / 1000.0);
        }
    } else if (d->quiet && age < NS_QUIET_MS) {
        /* Heard again with no gap on record (through an endpoint it now uses). */
        at = ns_put(out, size, at, "net: peer %d heard again after %.1f s quiet\n", d->number,
                    (double)(d->last_rx - d->quiet_start) / 1000.0);
        d->quiet = 0;
        d->quiet_capped = 0;
    }
    d->checked = now;
    return at;
}

/* One check, about once a second: the remote devices of `network` now.
   Writes the lines due, each ending in '\n', into out; returns their length.
   `why` forces the 10 s lines now, with ", at <why>" on the network's. */
static size_t ns_check(ns_state *st, uint64_t network, const ns_network *net, const ns_peer *peers, int count,
                       uint64_t now, const char *why, char *out, size_t size) {
    size_t at = 0;
    if (size) out[0] = 0;
    if (network != st->network || st->next_number < 1) {
        memset(st->d, 0, sizeof st->d);
        st->n = 0;
        st->next_number = 1;
        st->last_report = 0;
        st->network = network;
    }
    if (count > NS_DEVICES) count = NS_DEVICES;

    /* Party's list: new devices are numbered and named once; each device's
       endpoints are tied to it and their messages summed. */
    int listed[NS_DEVICES];
    const ns_peer *peer_of[NS_DEVICES];
    memset(listed, 0, sizeof listed);
    for (int i = 0; i < count; i++) {
        const ns_peer *p = &peers[i];
        ns_device *d = ns_device_find(st, p->device);
        if (!d) {
            if (st->n == NS_DEVICES) continue;
            d = &st->d[st->n++];
            memset(d, 0, sizeof *d);
            d->device = p->device;
            d->number = st->next_number++;
            d->direct = p->direct;
            d->checked = now;
            char ids[NS_DEVICE_ENDPOINTS * 6 + 1] = "";
            size_t used = 0;
            for (int e = 0; e < p->endpoints && e < NS_DEVICE_ENDPOINTS; e++)
                used += (size_t)snprintf(ids + used, sizeof ids - used, "%s%u", e ? "," : "", (unsigned)p->id[e]);
            at = ns_put(out, size, at, "net: peer %d: %s connection, endpoints %s%s%s\n", d->number,
                        ns_link(p->direct), used ? ids : "none yet", p->entity[0] ? ", entity " : "", p->entity);
        } else if (!d->left && p->direct >= 0 && p->direct != d->direct) {
            at = ns_put(out, size, at, "net: peer %d: now a %s connection\n", d->number, ns_link(p->direct));
            d->direct = p->direct;
        }
        int k = (int)(d - st->d);
        listed[k] = 1;
        peer_of[k] = p;
        uint32_t rx = 0;
        for (int e = 0; e < p->endpoints && e < NS_DEVICE_ENDPOINTS; e++) {
            ns_sender *s = ns_sender_find(st, p->endpoint[e]);
            if (!s) continue;
            s->device = p->device;
            rx += s->rx;
            if (s->last_rx > d->last_rx) d->last_rx = s->last_rx;
            if (!d->settled_at || s->settled_at < d->settled_at) d->settled_at = s->settled_at;
        }
        if (rx < d->rx_mark) d->rx_mark = rx; /* an endpoint that went took its messages with it */
        d->rx = rx;
    }
    /* Devices Party no longer lists are forgotten. */
    for (int k = 0; k < st->n;) {
        if (listed[k]) {
            k++;
            continue;
        }
        st->n--;
        st->d[k] = st->d[st->n];
        listed[k] = listed[st->n];
        peer_of[k] = peer_of[st->n];
    }
    if (!st->n) {
        st->last_report = 0; /* new marks when devices come back */
        return at;
    }

    /* Silences, every check. */
    for (int k = 0; k < st->n; k++)
        if (!st->d[k].left) at = ns_check_quiet(&st->d[k], peer_of[k], now, out, size, at);

    /* The first check with a device only sets the marks: the totals so far
       cover the network's whole life. */
    int first = st->last_report == 0;
    if (!why && !first && now - st->last_report < NS_REPORT_MS) return at;
    if (!first) {
        double window_s = (double)(now - st->last_report) / 1000.0;
        const ns_network *m = &st->net_mark;
        if (net && net->ok && m->ok) {
            uint64_t sent = ns_delta(net->sent, m->sent), retried = ns_delta(net->retried, m->retried);
            at = ns_put(out, size, at,
                        "net: relay %llu ms; packets out %llu (retried %llu, %.1f%%), in %llu, dropped %llu; sends "
                        "queued %llu, timed out %llu (last %.0f s%s%s)\n",
                        (unsigned long long)net->relay_rtt_ms, (unsigned long long)sent, (unsigned long long)retried,
                        sent ? 100.0 * (double)retried / (double)sent : 0.0,
                        (unsigned long long)ns_delta(net->received, m->received),
                        (unsigned long long)ns_delta(net->dropped, m->dropped), (unsigned long long)net->queued,
                        (unsigned long long)ns_delta(net->timed_out, m->timed_out), window_s, why ? ", at " : "",
                        why ? why : "");
        } else {
            at = ns_put(out, size, at, "net: network statistics unavailable (last %.0f s%s%s)\n", window_s,
                        why ? ", at " : "", why ? why : "");
        }
        for (int k = 0; k < st->n; k++) {
            ns_device *d = &st->d[k];
            const ns_peer *p = peer_of[k];
            if (d->left) continue;
            char rtt[16], last[24];
            ns_rtt(rtt, sizeof rtt, p->rtt_ms);
            if (d->last_rx) snprintf(last, sizeof last, "%.2f s ago", (double)ns_since(now, d->last_rx) / 1000.0);
            else snprintf(last, sizeof last, "never");
            at = ns_put(out, size, at,
                        "net: peer %d avg rtt %s; in %u msgs, last %s; out queued %llu active %llu, timed out %llu, "
                        "canceled %llu\n",
                        d->number, rtt, (unsigned)(d->rx - d->rx_mark), last, (unsigned long long)p->queued,
                        (unsigned long long)p->active, (unsigned long long)ns_delta(p->timed_out, d->timed_out_mark),
                        (unsigned long long)ns_delta(p->canceled, d->canceled_mark));
        }
    }
    /* New marks. */
    for (int k = 0; k < st->n; k++) {
        ns_device *d = &st->d[k];
        const ns_peer *p = peer_of[k];
        d->rx_last_window = d->rx - d->rx_mark;
        d->rx_mark = d->rx;
        d->timed_out_mark = p->timed_out;
        d->canceled_mark = p->canceled;
    }
    if (net) st->net_mark = *net;
    else st->net_mark.ok = 0;
    st->last_report = now;
    return at;
}

#endif
