/* Simulation-thread AI bot reader for MJOLNIRHud (bots.lua).
 * Included after spatial_runtime.h in mjolnir_lobby.c.
 * Zero steady-state cost: copies on the simulation tick only while bots.lua
 * has polled within BOTS_IDLE_MS (5000 ms), outside SEH / locks cleanly. */
#include "bots_core.h"

#define BOTS_IDLE_MS 5000
#define BOTS_STALE_MS 1500

static SRWLOCK bots_lock = SRWLOCK_INIT;
static bots_snapshot bots_live, bots_scratch;
static unsigned long long bots_live_at;
static volatile LONG64 bots_wanted_at;
static unsigned long long bots_instance;
static int bots_faulted;
static int bots_said;
static volatile LONG bots_no_tick;

static void bots_clear(void) {
    AcquireSRWLockExclusive(&bots_lock);
    bots_live.count = 0;
    bots_live_at = 0;
    ReleaseSRWLockExclusive(&bots_lock);
}

static void bots_run(void) {
    unsigned char *tls = sim_tls_block();
    unsigned char *g = tls ? *(unsigned char **)(tls + 0x60) : NULL;
    if (!g || g[0] || !g[1]) return;
    unsigned long long instance = *(unsigned long long *)(g + 0x18);
    if (instance != bots_instance) {
        bots_instance = instance;
        bots_faulted = bots_said = 0;
        bots_clear();
    }
    if (bots_faulted) return;
    unsigned char *time = *(unsigned char **)(tls + 0x98);
    int tick = time ? *(int *)(time + 0x0c) : -1;
    if (!bots_read(*(unsigned char **)(tls + 0x30), *(unsigned char **)(tls + 0x20), tick, &bots_scratch)) return;

    AcquireSRWLockExclusive(&bots_lock);
    bots_live = bots_scratch;
    bots_live_at = GetTickCount64();
    ReleaseSRWLockExclusive(&bots_lock);

    if (!bots_said) {
        bots_said = 1;
        fireteam_log("bots: native AI roster engaged at tick %d (%d live AI unit(s))", tick, bots_scratch.count);
    }
}

static void bots_tick(void) {
    unsigned long long now = GetTickCount64(), wanted = (unsigned long long)bots_wanted_at;
    if (!wanted || now - wanted > BOTS_IDLE_MS) return;
    __try {
        bots_run();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        bots_faulted = 1;
        bots_clear();
        fireteam_log("bots: snapshot faulted (%08lx); off until the next game", (unsigned long)GetExceptionCode());
    }
}

/* Lua: mjolnir_bots_snapshot() -> packed_binary | nil, reason */
__declspec(dllexport) int mjolnir_bots_snapshot(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    InterlockedExchange64(&bots_wanted_at, (LONG64)GetTickCount64());
    if (!main_tick_trampoline) {
        unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
        if (sim && !bots_no_tick && !install_main_tick(sim)) {
            InterlockedCompareExchange(&bots_no_tick, 1, 0);
        }
        if (!main_tick_trampoline) {
            lc_push_nil(&f);
            lc_push_text(&f, "no main tick hook");
            lc_end(&f);
            return 2;
        }
    }

    bots_snapshot copy = {0};
    unsigned long long at = 0;
    int faulted = 0;
    AcquireSRWLockShared(&bots_lock);
    at = bots_live_at;
    faulted = bots_faulted;
    if (at) copy = bots_live;
    ReleaseSRWLockShared(&bots_lock);

    if (faulted) {
        lc_push_nil(&f);
        lc_push_text(&f, "faulted");
        lc_end(&f);
        return 2;
    }
    if (!at) {
        lc_push_nil(&f);
        lc_push_text(&f, "no copy yet");
        lc_end(&f);
        return 2;
    }
    if (GetTickCount64() - at > BOTS_STALE_MS) {
        lc_push_nil(&f);
        lc_push_text(&f, "stale");
        lc_end(&f);
        return 2;
    }
    unsigned char packed[BOTS_PACKED_MAX];
    size_t n = bots_pack(&copy, packed, sizeof packed);
    lc_push_string(&f, (const char *)packed, n);
    lc_end(&f);
    return 1;
}
