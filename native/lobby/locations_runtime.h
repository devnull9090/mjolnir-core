/* Included after roster_runtime.h. The loader stages a new world's labels
 * independently of spatial triggers, so an old DLL or an invalid list cannot
 * disable a kill floor. No additional simulation hook or per-frame work. */
#include "locations_core.h"

static SRWLOCK locations_lock = SRWLOCK_INIT;
static location_map locations_live;

/* mjolnir_locations_set(text) -> bool. Empty text clears on travel. */
__declspec(dllexport) int mjolnir_locations_set(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    /* At most 128 rows with 64 XY values and two 127-byte labels per row. */
    char *text = (char *)malloc(1 << 18);
    size_t size = 0;
    int ok = text && lc_take_string(&f, 1, text, 1 << 18, &size) && size < (1 << 18);
    AcquireSRWLockExclusive(&locations_lock);
    if (ok && size) ok = location_parse(text, &locations_live);
    if (!ok || !size) locations_live.count = 0;
    ReleaseSRWLockExclusive(&locations_lock);
    free(text);
    lc_push_bool(&f, ok);
    lc_end(&f);
    return 1;
}

/* mjolnir_location(scenario, local user, spanish) -> label or nil, active.
 * No roster work on maps without places. Never call into Lua under a lock. */
__declspec(dllexport) int mjolnir_location(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char code[LOCATION_CODE], label[LOCATION_LABEL] = {0};
    size_t length;
    int ok = lc_take_string(&f, 1, code, sizeof code, &length) && length && length < sizeof code;
    long long user = lc_take_integer(&f, 1, -1);
    int spanish = lc_take_bool(&f, 1);
    AcquireSRWLockShared(&locations_lock);
    int active = ok && locations_live.count && !strcmp(code, locations_live.scenario);
    ReleaseSRWLockShared(&locations_lock);
    roster_snapshot snap;
    if (active && user >= 0 && user <= 3 && !roster_take(&snap, NULL)) {
        AcquireSRWLockShared(&locations_lock);
        if (!strcmp(code, locations_live.scenario)) {
            const char *name = location_for_user(&locations_live, &snap, (int)user, spanish);
            if (name) memcpy(label, name, strlen(name) + 1);
        }
        ReleaseSRWLockShared(&locations_lock);
    }
    if (*label) lc_push_text(&f, label);
    else lc_push_nil(&f);
    lc_push_bool(&f, active);
    lc_end(&f);
    return 2;
}
