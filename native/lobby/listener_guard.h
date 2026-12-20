/* World listener guard (listener_guard_core.h says why; docs/re/
   world_listener_guard.md has the addresses): hooks on the BlamEngine world
   tracker's add (exe 0x7b84850), remove (exe 0x7b84c70) and both passes that
   call every listener: the update pass (exe 0x7b85070, slot 4, where #262's
   joiners crashed at +0xfa) and the slot-5 pass (exe 0x7b84f90). Steam CU4
   only: each is found by a byte pattern, and a build that differs keeps its
   own code.

   The game removes a listener through world->GetSubsystem<tracker>() and
   skips the removal when the world no longer answers; the guard notices the
   listener's vtable change when it is destroyed and takes it out of the set
   before the next pass calls it. Each one is logged with the code that added
   it, so the path that leaks can be found from a playtest's logs. */
#include "listener_guard_core.h"

/* mov [rsp+10h],rdx / push rbx,rbp,rsi,rdi,r12,r13,r14: 15 bytes, nothing
   position-dependent. */
static const unsigned char LG_ADD[] = {0x48, 0x89, 0x54, 0x24, 0x10, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41,
                                       0x55, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x70, 0x48, 0x8B, 0xD9, 0x4C, 0x8D};
#define LG_ADD_STOLEN 15
/* push rbx / sub rsp,20h / mov eax,[rcx+188h] / mov rbx,rdx: 15 bytes (CU5: +190h, +1BCh). */
static const unsigned char LG_REMOVE[] = {0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x81, 0x88, 0x01, 0x00, 0x00,
                                          0x48, 0x8B, 0xDA, 0x4C, 0x8B, 0xC9, 0x3B, 0x81, 0xB4, 0x01, 0x00, 0x00};
static const unsigned char LG_REMOVE_CU5[] = {0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x81, 0x90, 0x01, 0x00, 0x00,
                                              0x48, 0x8B, 0xDA, 0x4C, 0x8B, 0xC9, 0x3B, 0x81, 0xBC, 0x01, 0x00, 0x00};
#define LG_REMOVE_STOLEN 15
/* push rbx,rbp,rsi,rdi,r12..r15 / sub rsp,88h: 20 bytes. */
static const unsigned char LG_WALK[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                        0x57, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00, 0x41, 0x0F, 0xB6, 0xD8};
#define LG_WALK_STOLEN 20
/* push rbx,rbp,rsi,rdi,r12..r15 / sub rsp,78h: 17 bytes (CU5: lea rdx, [rcx+198h]). */
static const unsigned char LG_WALK5[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                         0x57, 0x48, 0x83, 0xEC, 0x78, 0x48, 0x8D, 0x91, 0x90, 0x01, 0x00, 0x00};
static const unsigned char LG_WALK5_CU5[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                             0x57, 0x48, 0x83, 0xEC, 0x78, 0x48, 0x8D, 0x91, 0x98, 0x01, 0x00, 0x00};
#define LG_WALK5_STOLEN 17

static volatile int lg_is_cu5;

typedef void(__fastcall *lg_add_t)(unsigned long long tracker, unsigned long long element);
typedef unsigned char(__fastcall *lg_remove_t)(unsigned long long tracker, unsigned long long element);
typedef void(__fastcall *lg_walk_t)(unsigned long long tracker, unsigned long long slot, unsigned char flag);
typedef void(__fastcall *lg_walk5_t)(unsigned long long tracker);
static lg_add_t lg_add_tramp;
static lg_remove_t lg_remove_tramp;
static lg_walk_t lg_walk_tramp;
static lg_walk5_t lg_walk5_tramp;
static SRWLOCK lg_lock = SRWLOCK_INIT;
static lg_table lg_records;
static volatile LONG lg_dropped, lg_quiet, lg_logged, lg_adds, lg_removes, lg_passes, lg_passes5, lg_selftest_armed;
/* The last pass's tracker: the set's own count of listeners, and the guard's. */
static volatile LONG lg_last_live = -1, lg_last_known = -1, lg_gaps_logged, lg_dead_logged;

static int lg_read(uint64_t element, uint64_t *vtable) {
    __try {
        *vtable = *(volatile uint64_t *)element;
        return 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

static uint64_t lg_exe_offset(uint64_t p) {
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    return in_image((const void *)p) ? p - (uint64_t)base : 0;
}

static void __fastcall lg_hook_add(unsigned long long tracker, unsigned long long element) {
    lg_add_tramp(tracker, element);
    InterlockedIncrement(&lg_adds);
    void *frames[LG_CALLERS] = {0};
    USHORT got = RtlCaptureStackBackTrace(1, LG_CALLERS, frames, NULL);
    uint32_t caller[LG_CALLERS] = {0};
    for (int k = 0; k < got && k < LG_CALLERS; k++) caller[k] = (uint32_t)lg_exe_offset((uint64_t)frames[k]);
    /* Every listener's vtable is in the exe. One added with anything else
       there was destroyed before the add, so its record can never be told
       from a live one by a change: it is marked, and the next pass takes it
       out. */
    uint64_t vtable = 0;
    int alive = lg_read(element, &vtable) && in_image((const void *)vtable);
    AcquireSRWLockExclusive(&lg_lock);
    lg_added(&lg_records, tracker, element, alive ? vtable : 0, caller);
    if (!alive) lg_mark_dead(&lg_records, tracker, element);
    ReleaseSRWLockExclusive(&lg_lock);
    if (!alive && InterlockedIncrement(&lg_dead_logged) <= 8)
        fireteam_log("listeners: tracker %llx was given listener %llx already destroyed (it holds %llx, no vtable of "
                     "the game's), from exe+%x <- exe+%x <- exe+%x; the next pass takes it out",
                     tracker, element, (unsigned long long)vtable, caller[0], caller[1], caller[2]);
}

static unsigned char __fastcall lg_hook_remove(unsigned long long tracker, unsigned long long element) {
    unsigned char removed = lg_remove_tramp(tracker, element);
    if (removed) {
        InterlockedIncrement(&lg_removes);
        AcquireSRWLockExclusive(&lg_lock);
        lg_removed(&lg_records, tracker, element);
        ReleaseSRWLockExclusive(&lg_lock);
    }
    return removed;
}

/* Takes a destroyed listener out of the tracker's set without leaving a mark
   on the memory it had: the game's remove clears the listener's flag at +8,
   which here belongs to whatever reuses the block, so that byte is put back.
   Not found in the set, the remove writes nothing, and nothing is put back. A
   fault in there comes after the set is unlinked. */
static int lg_take_out(uint64_t tracker, uint64_t element) {
    unsigned char keep = 0, removed = 0;
    int kept = 0;
    __try {
        keep = *(volatile unsigned char *)(element + 8);
        kept = 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    __try {
        removed = lg_remove_tramp(tracker, element);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        removed = 1;
    }
    if (removed && kept) {
        __try {
            *(volatile unsigned char *)(element + 8) = keep;
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    return removed;
}

/* The set's own count of listeners: its allocated slots (+0x188; CU5 +0x190) less its
   free ones (+0x1b4; CU5 +0x1bc), the two fields the game's remove compares. */
static int lg_live_count(uint64_t tracker) {
    unsigned alloc_off = lg_is_cu5 ? 0x190u : 0x188u;
    unsigned free_off = lg_is_cu5 ? 0x1bcu : 0x1b4u;
    __try {
        return *(volatile int *)(tracker + alloc_off) - *(volatile int *)(tracker + free_off);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return -1;
    }
}

/* The guard tried on the real set (mjolnir_listener_guard_selftest): a fake
   listener goes in through the game's add, is then marked destroyed with a
   null vtable (what the hub's reports read), and the pass below must take it
   out. If it did not, the game's pass would call it and crash at exe+7b8516a
   reading 0x8, as #262's joiners did (a build that skipped the record did,
   on PC 3); the pass returning is the proof. Its memory is never freed, so
   nothing else can be there. */
static unsigned long long lg_selftest_fake;

static void lg_selftest(unsigned long long tracker) {
    unsigned long long *fake = (unsigned long long *)VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE,
                                                                  PAGE_READWRITE);
    if (!fake) return;
    /* Added alive, with a vtable of the game's (the tracker's own) that the
       pass never gets to use, then destroyed. */
    fake[0] = *(unsigned long long *)tracker;
    lg_hook_add(tracker, (unsigned long long)fake);
    fake[0] = 0;
    lg_selftest_fake = (unsigned long long)fake;
    fireteam_log("listeners: self-test: listener %p added to tracker %llx, then destroyed in its set", (void *)fake,
                 tracker);
}

/* Before either pass: take out the destroyed, and compare counts. */
static void lg_before_pass(unsigned long long tracker, const char *pass) {
    if (InterlockedExchange(&lg_selftest_armed, 0)) lg_selftest(tracker);
    lg_entry out[8];
    int quiet = 0;
    AcquireSRWLockExclusive(&lg_lock);
    int taken = lg_resolve_stale(&lg_records, tracker, lg_read, lg_take_out, out, 8, &quiet);
    int known = lg_count_for(&lg_records, tracker);
    ReleaseSRWLockExclusive(&lg_lock);
    if (quiet) InterlockedExchangeAdd(&lg_quiet, quiet);
    for (int k = 0; k < taken && k < 8; k++) {
        InterlockedIncrement(&lg_dropped);
        if (InterlockedIncrement(&lg_logged) > 16) continue;
        uint64_t now = 0;
        char was[40];
        if (!lg_read(out[k].element, &now)) snprintf(was, sizeof was, "unreadable");
        else if (lg_exe_offset(now)) snprintf(was, sizeof was, "exe+%llx", (unsigned long long)lg_exe_offset(now));
        else snprintf(was, sizeof was, "%llx", (unsigned long long)now);
        fireteam_log("listeners: tracker %llx still held listener %llx (added with vtable exe+%llx, now %s), "
                     "added from exe+%x <- exe+%x <- exe+%x; taken out before the %s called it (%ld so far)",
                     tracker, out[k].element, (unsigned long long)lg_exe_offset(out[k].vtable), was, out[k].caller[0],
                     out[k].caller[1], out[k].caller[2], pass, (long)lg_dropped);
    }
    /* Every listener in the set should be one the guard saw added. A gap
       means adds it never saw (an add elsewhere, or before it was hooked),
       which it cannot protect. */
    int live = lg_live_count(tracker);
    InterlockedExchange(&lg_last_live, live);
    InterlockedExchange(&lg_last_known, known);
    if (live >= 0 && live != known && InterlockedIncrement(&lg_gaps_logged) <= 8)
        fireteam_log("listeners: before the %s, tracker %llx's set holds %d but the guard knows %d", pass, tracker,
                     live, known);
}

static void lg_after_pass(unsigned long long tracker) {
    if (!lg_selftest_fake) return;
    unsigned long long fake = lg_selftest_fake;
    lg_selftest_fake = 0;
    /* Asked again, the game's remove answers whether it is still there; not
       found, it writes nothing. */
    unsigned char still = lg_remove_tramp(tracker, fake);
    fireteam_log("listeners: self-test: the pass ran past it; %s",
                 still ? "it WAS still in the set (removed now)" : "it was out of the set");
}

static void __fastcall lg_hook_walk(unsigned long long tracker, unsigned long long slot, unsigned char flag) {
    InterlockedIncrement(&lg_passes);
    lg_before_pass(tracker, "update pass");
    lg_walk_tramp(tracker, slot, flag);
    lg_after_pass(tracker);
}

static void __fastcall lg_hook_walk5(unsigned long long tracker) {
    InterlockedIncrement(&lg_passes5);
    lg_before_pass(tracker, "slot-5 pass");
    lg_walk5_tramp(tracker);
    lg_after_pass(tracker);
}

/* At each travel: what the guard has seen since the game started, and the
   listeners still registered with their adders (a leak would show here as a
   record that never sees a remove). */
static void lg_travel_note(void) {
    if (!lg_walk_tramp) return;
    lg_entry left[6];
    AcquireSRWLockShared(&lg_lock);
    int tracked = lg_records.n;
    unsigned evicted = lg_records.evicted;
    int shown = tracked < 6 ? tracked : 6;
    for (int k = 0; k < shown; k++) left[k] = lg_records.e[tracked - 1 - k];
    ReleaseSRWLockShared(&lg_lock);
    fireteam_log("listeners: %ld adds, %ld removes, %ld update and %ld slot-5 passes; last pass's set held %ld, "
                 "guard knew %ld; %d tracked (%u let go); %ld destroyed ones taken out, %ld old records dropped",
                 (long)lg_adds, (long)lg_removes, (long)lg_passes, (long)lg_passes5, (long)lg_last_live,
                 (long)lg_last_known, tracked, evicted, (long)lg_dropped, (long)lg_quiet);
    for (int k = 0; k < shown; k++)
        fireteam_log("listeners:   tracker %llx listener %llx vtable exe+%llx from exe+%x <- exe+%x <- exe+%x",
                     left[k].tracker, left[k].element, (unsigned long long)lg_exe_offset(left[k].vtable),
                     left[k].caller[0], left[k].caller[1], left[k].caller[2]);
}

/* Arms the self-test for the next pass (any world's tracker). From Lua:
   package.loadlib(<this dll>, "mjolnir_listener_guard_selftest")(). */
__declspec(dllexport) int mjolnir_listener_guard_selftest(void *L) {
    (void)L;
    InterlockedExchange(&lg_selftest_armed, lg_walk_tramp ? 1 : 0);
    fireteam_log("listeners: self-test %s", lg_walk_tramp ? "armed for the next pass" : "unavailable (not hooked)");
    return 0;
}

/* Installed with the fireteam's hooks, on every machine: a host's worlds
   change too, and only a joiner has crashed so far. */
static const char *hook_listener_guard(void) {
    static char why[160];
    if (lg_walk_tramp) return "already hooked";
    int hits_add, hits_remove, hits_walk, hits_walk5;
    unsigned char *add = scan_get(SCAN_LG_ADD, &hits_add);
    unsigned char *remove = scan_get(SCAN_LG_REMOVE, &hits_remove);
    unsigned char *walk = scan_get(SCAN_LG_WALK, &hits_walk);
    unsigned char *walk5 = scan_get(SCAN_LG_WALK5, &hits_walk5);
    if (!add || !remove || !walk || !walk5) {
        snprintf(why, sizeof why, "not this build (add %d, remove %d, passes %d and %d matches), left alone",
                 hits_add, hits_remove, hits_walk, hits_walk5);
        return why;
    }
    /* Remove, then add, then the passes: a pass never meets an add the guard
       missed, except for listeners added before this, which it does not know
       and leaves to the game (the gap line says so). */
    lg_is_cu5 = memcmp(remove, LG_REMOVE_CU5, sizeof LG_REMOVE_CU5) == 0;
    lg_remove_tramp = (lg_remove_t)inline_hook(remove, LG_REMOVE_STOLEN, (void *)lg_hook_remove);
    if (!lg_remove_tramp) return "remove could not be hooked";
    lg_add_tramp = (lg_add_t)inline_hook(add, LG_ADD_STOLEN, (void *)lg_hook_add);
    if (!lg_add_tramp) return "add could not be hooked (remove only)";
    lg_walk5_tramp = (lg_walk5_t)inline_hook(walk5, LG_WALK5_STOLEN, (void *)lg_hook_walk5);
    lg_walk_tramp = (lg_walk_t)inline_hook(walk, LG_WALK_STOLEN, (void *)lg_hook_walk);
    if (!lg_walk_tramp) return "update pass could not be hooked (records only)";
    return lg_walk5_tramp ? "hooked" : "hooked, but not the slot-5 pass";
}
