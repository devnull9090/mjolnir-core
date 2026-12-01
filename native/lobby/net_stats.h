/* PlayFab Party's statistics into fireteam.log: the "net:" lines (#498).

   net_stats_core.h decides what to write and when. This half asks Party,
   from the game's own Party pump (hook_party_start_changes, every frame), so
   it adds no thread and no Lua loop: each received message is counted
   against its sender, and about once a second the network's devices,
   endpoints and statistics are read (a few dozen Party getters, well under
   a millisecond) and handed to ns_check. Lines go out in one file open: every
   10 s, or while an endpoint is quiet (each second, every 5 s after 10 s).

   Party 1.10 (PartyWin.dll 1.10.2411, Party.dll in the Xbox app's build),
   from Party_c.h: every call is __stdcall and returns PartyError (0 is
   success). Network statistics 0 relay round trip, 1 protocol packets sent,
   3 retried, 5 dropped, 6 received, 8 send messages queued, 12 timed out.
   Endpoint statistics, from one local endpoint toward one remote one: 0
   queued, 2 in flight, 4 timed out, 6 canceled, 8 the device's average
   round trip (only toward a single remote endpoint). The DLL's own name
   table lists both enums in that order. */
#include "net_stats_core.h"

typedef unsigned(__stdcall *ns_get_networks_t)(void *, unsigned *, void *const **);
typedef unsigned(__stdcall *ns_network_list_t)(void *, unsigned *, void *const **);
typedef unsigned(__stdcall *ns_is_local_t)(void *, unsigned *);
typedef unsigned(__stdcall *ns_endpoint_device_t)(void *, void **);
typedef unsigned(__stdcall *ns_network_stats_t)(void *, unsigned, const unsigned *, unsigned long long *);
typedef unsigned(__stdcall *ns_endpoint_stats_t)(void *, unsigned, void *const *, unsigned, const unsigned *,
                                                 unsigned long long *);
typedef unsigned(__stdcall *ns_connection_type_t)(void *, void *, unsigned *);
typedef unsigned(__stdcall *ns_entity_id_t)(void *, const char **);
typedef unsigned(__stdcall *ns_unique_id_t)(void *, unsigned short *);

#define NS_LOCALS 8
#define NS_CHECK_MS 1000ull

static struct {
    int state; /* 0 not looked up yet, 1 ready, -1 missing or unreadable: no lines */
    int rtt;   /* 1 while Party answers statistic 8 */
    ns_get_networks_t get_networks;
    ns_network_list_t get_devices, get_endpoints;
    ns_is_local_t device_is_local, endpoint_is_local;
    ns_endpoint_device_t endpoint_device;
    ns_network_stats_t network_stats;
    ns_endpoint_stats_t endpoint_stats;
    ns_connection_type_t connection_type;
    ns_entity_id_t entity_id;
    ns_unique_id_t unique_id;
} nsp;

static ns_state ns_st;
static ULONGLONG ns_last_check;
/* Taken by the thread pumping Party for the length of its pass: every
   ns_st access is under it. */
static volatile LONG ns_busy;
/* A snapshot asked for from any thread (a channel closing on the
   simulation's), written by the pump's next pass. */
static void *volatile ns_snapshot_why;

static void net_stats_snapshot(const char *why) { InterlockedExchangePointer(&ns_snapshot_why, (void *)why); }

/* fireteam.log, several lines in one open, each with the time. */
static void fireteam_log_lines(const char *text) {
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sfireteam.log", dir);
    FILE *f = fopen(path, "a");
    if (!f) return;
    SYSTEMTIME t;
    GetLocalTime(&t);
    for (const char *line = text; *line;) {
        const char *end = strchr(line, '\n');
        size_t n = end ? (size_t)(end - line) : strlen(line);
        fprintf(f, "%02d:%02d:%02d %.*s\n", t.wHour, t.wMinute, t.wSecond, (int)n, line);
        line += n + (end ? 1 : 0);
    }
    fclose(f);
}

static int net_stats_resolve(void) {
    if (nsp.state) return nsp.state > 0;
    HMODULE party = GetModuleHandleA(store_dll("PartyWin.dll"));
    if (!party) return 0; /* asked again next second */
    nsp.get_networks = (ns_get_networks_t)GetProcAddress(party, "PartyGetNetworks");
    nsp.get_devices = (ns_network_list_t)GetProcAddress(party, "PartyNetworkGetDevices");
    nsp.get_endpoints = (ns_network_list_t)GetProcAddress(party, "PartyNetworkGetEndpoints");
    nsp.device_is_local = (ns_is_local_t)GetProcAddress(party, "PartyDeviceIsLocal");
    nsp.endpoint_is_local = (ns_is_local_t)GetProcAddress(party, "PartyEndpointIsLocal");
    nsp.endpoint_device = (ns_endpoint_device_t)GetProcAddress(party, "PartyEndpointGetDevice");
    nsp.network_stats = (ns_network_stats_t)GetProcAddress(party, "PartyNetworkGetNetworkStatistics");
    nsp.endpoint_stats = (ns_endpoint_stats_t)GetProcAddress(party, "PartyEndpointGetEndpointStatistics");
    nsp.connection_type = (ns_connection_type_t)GetProcAddress(party, "PartyNetworkGetDeviceConnectionType");
    nsp.entity_id = (ns_entity_id_t)GetProcAddress(party, "PartyEndpointGetEntityId");
    nsp.unique_id = (ns_unique_id_t)GetProcAddress(party, "PartyEndpointGetUniqueIdentifier");
    int ok = nsp.get_networks && nsp.get_devices && nsp.get_endpoints && nsp.device_is_local &&
             nsp.endpoint_is_local && nsp.endpoint_device && nsp.network_stats && nsp.endpoint_stats &&
             nsp.connection_type && nsp.entity_id && nsp.unique_id;
    nsp.state = ok ? 1 : -1;
    nsp.rtt = 1;
    fireteam_log("net: Party statistics %s", ok ? "on: a line per device every 10 s, and more while one is quiet"
                                                : "off: a Party function is missing");
    return ok;
}

/* Our sends from one local endpoint toward one of a device's, added to its
   totals; and the device's round trip. */
static void net_stats_endpoint(void *local, void *remote, ns_peer *p) {
    static const unsigned types[] = {0, 2, 4, 6, 8};
    unsigned long long v[5] = {0};
    unsigned err;
    if (nsp.rtt) {
        err = nsp.endpoint_stats(local, 1, &remote, 5, types, v);
        if (err) {
            /* A Party without statistic 8 refuses the whole list ("...an
               unrecognized or unsupported statistic type"): only then stop
               asking for it. Any other refusal is this pair's, this once. */
            unsigned long long w[4] = {0};
            if (nsp.endpoint_stats(local, 1, &remote, 4, types, w) == 0) {
                const char *text = party_error_text(err);
                if (strstr(text, "unsupported statistic")) {
                    nsp.rtt = 0;
                    fireteam_log("net: Party gives no round trip per device (0x%x %s); the lines say rtt ?", err, text);
                } else {
                    static int told;
                    if (!told++)
                        fireteam_log("net: Party refused a device's round trip once (0x%x %s); asked again next time",
                                     err, text);
                }
                memcpy(v, w, sizeof w);
                v[4] = 0;
                err = 0;
            }
        }
    } else {
        err = nsp.endpoint_stats(local, 1, &remote, 4, types, v);
    }
    if (err) return;
    p->queued += v[0];
    p->active += v[1];
    p->timed_out += v[2];
    p->canceled += v[3];
    if (v[4] && v[4] < 100000 && (int)v[4] > p->rtt_ms) p->rtt_ms = (int)v[4];
}

/* The first network with another device in it, read into `peers`; the lines
   due, into out. */
static size_t net_stats_gather(void *handle, ULONGLONG now, const char *why, ns_peer *peers, char *out, size_t size) {
    unsigned networks_n = 0;
    void *const *networks = NULL;
    if (nsp.get_networks(handle, &networks_n, &networks) != 0 || !networks) networks_n = 0;
    for (unsigned w = 0; w < networks_n && w < 4; w++) {
        void *network = networks[w];
        unsigned devices_n = 0, endpoints_n = 0;
        void *const *devices = NULL;
        void *const *endpoints = NULL;
        if (!network || nsp.get_devices(network, &devices_n, &devices) != 0 || !devices) continue;
        int count = 0;
        for (unsigned i = 0; i < devices_n && count < NS_DEVICES; i++) {
            unsigned local = 0, type = 0;
            if (!devices[i] || nsp.device_is_local(devices[i], &local) != 0 || (local & 0xff)) continue;
            ns_peer *p = &peers[count++];
            memset(p, 0, sizeof *p);
            p->device = (uint64_t)(uintptr_t)devices[i];
            p->rtt_ms = -1;
            p->direct = nsp.connection_type(network, devices[i], &type) == 0 ? type == 1 : -1;
        }
        if (!count) continue;
        void *locals[NS_LOCALS];
        int locals_n = 0;
        if (nsp.get_endpoints(network, &endpoints_n, &endpoints) == 0 && endpoints) {
            for (unsigned i = 0; i < endpoints_n; i++) {
                void *e = endpoints[i];
                unsigned local = 0;
                if (!e || nsp.endpoint_is_local(e, &local) != 0) continue;
                if (local & 0xff) {
                    if (locals_n < NS_LOCALS) locals[locals_n++] = e;
                    continue;
                }
                void *device = NULL;
                if (nsp.endpoint_device(e, &device) != 0 || !device) continue;
                for (int k = 0; k < count; k++) {
                    ns_peer *p = &peers[k];
                    if (p->device != (uint64_t)(uintptr_t)device) continue;
                    if (p->endpoints < NS_DEVICE_ENDPOINTS) {
                        unsigned short id = 0;
                        nsp.unique_id(e, &id);
                        p->endpoint[p->endpoints] = (uint64_t)(uintptr_t)e;
                        p->id[p->endpoints++] = id;
                    }
                    const char *entity = NULL;
                    if (!p->entity[0] && nsp.entity_id(e, &entity) == 0 && entity)
                        strncpy(p->entity, entity, sizeof p->entity - 1);
                    break;
                }
            }
        }
        for (int k = 0; k < count; k++)
            for (int e = 0; e < peers[k].endpoints; e++)
                for (int l = 0; l < locals_n; l++)
                    net_stats_endpoint(locals[l], (void *)(uintptr_t)peers[k].endpoint[e], &peers[k]);
        static const unsigned types[] = {0, 1, 3, 5, 6, 8, 12};
        unsigned long long v[7] = {0};
        ns_network net;
        memset(&net, 0, sizeof net);
        if (nsp.network_stats(network, 7, types, v) == 0) {
            net.ok = 1;
            net.relay_rtt_ms = v[0];
            net.sent = v[1];
            net.retried = v[2];
            net.dropped = v[3];
            net.received = v[4];
            net.queued = v[5];
            net.timed_out = v[6];
        }
        return ns_check(&ns_st, (uint64_t)(uintptr_t)network, &net, peers, count, now, why, out, size);
    }
    /* No other device anywhere: the core forgets its devices. */
    return ns_check(&ns_st, ns_st.network, NULL, peers, 0, now, why, out, size);
}

/* Once a pump pass has been through its changes: a check about once a
   second, or at once for a snapshot. */
static void net_stats_tick(void *handle, ULONGLONG now) {
    const char *why = (const char *)InterlockedExchangePointer(&ns_snapshot_why, NULL);
    if (!why && now - ns_last_check < NS_CHECK_MS) return;
    ns_last_check = now;
    if (!net_stats_resolve()) return;
    static ns_peer peers[NS_DEVICES];
    static char out[8192];
    static double worst_ms;
    size_t len = 0;
    LONGLONG started = qpc_now();
    __try {
        len = net_stats_gather(handle, now, why, peers, out, sizeof out);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        nsp.state = -1;
        fireteam_log("net: Party statistics unreadable (exception 0x%08lx); no more net lines this launch",
                     (unsigned long)GetExceptionCode());
        return;
    }
    double read_ms = qpc_ms(started);
    if (len) fireteam_log_lines(out);
    double took = qpc_ms(started);
    /* What a check costs the pumping thread, the Party reads and the log's
       one open and write: each new worst, from a quarter of a millisecond. */
    if (ns_st.n && took > worst_ms && took >= 0.25) {
        worst_ms = took;
        fireteam_log("net: a check for %d device%s took %.2f ms (Party %.2f ms, the log %.2f ms), the most so far",
                     ns_st.n, ns_st.n == 1 ? "" : "s", took, read_ms, took - read_ms);
    }
}

/* The start of a pump pass: a stall since the last one is left out of the
   quiet times (ns_pump). */
static void net_stats_pump(ULONGLONG now) {
    char line[160];
    if (ns_pump(&ns_st, now, line, sizeof line)) fireteam_log_lines(line);
}

/* A message from another endpoint (EndpointMessageReceived: the sender at +16). */
static void net_stats_received(const unsigned char *change, ULONGLONG now) {
    ns_note_rx(&ns_st, *(const uint64_t *)(change + 16), now);
}

/* PARTY_DESTROYED_REASON, the reason a remote device leaves or an endpoint goes. */
static const char *party_destroyed_reason(unsigned reason) {
    static const char *const names[] = {" (requested)", " (disconnected)", " (kicked)", " (device lost authentication)",
                                        " (creation failed)"};
    return reason < sizeof names / sizeof *names ? names[reason] : "";
}
