/* World listener guard, the portable part (listener_guard.h hooks the game).

   Each world's BlamEngine tracker (a world subsystem) keeps a set of
   listeners and, when a world's Blam objects change, calls each one through
   its vtable. A listener removes itself through
   world->GetSubsystem<tracker>(), and skips the removal when that lookup
   fails or the tracker is marked for destruction. A listener freed that way
   stays in the set, and the tracker's next pass calls a freed object: the
   joiner crash at exe+7b8516a in #262 (vtable read as 0 or garbage; four
   hub reports from three players, all joiners, plus PC 3 on 2026-11-29).

   The hooks record every add with the listener's vtable at that moment and
   who added it, forget it on a successful remove, and before each pass find
   the listeners whose vtable is no longer the one recorded: destroyed while
   still in the set. Those are taken out of the set before the pass.

   A listener can also be added after it was destroyed (the joiner audio bind
   did that with a freed block, hub crash report 2026-12-19): what it holds at
   the add is not a vtable and never changes, so the caller marks such a
   record dead and it is stale from the start. */
#ifndef LISTENER_GUARD_CORE_H
#define LISTENER_GUARD_CORE_H
#include <stdint.h>
#include <string.h>

#define LG_MAX 512
#define LG_CALLERS 3

typedef struct {
    uint64_t tracker, element, vtable;
    uint32_t caller[LG_CALLERS]; /* exe offsets of the code that added it, 0 when unknown */
    uint32_t dead;               /* added already destroyed: nothing of the game's was at its vtable */
} lg_entry;

typedef struct {
    lg_entry e[LG_MAX];
    int n;
    unsigned evicted; /* oldest records let go when full */
} lg_table;

static int lg_find(const lg_table *t, uint64_t tracker, uint64_t element) {
    for (int k = 0; k < t->n; k++)
        if (t->e[k].tracker == tracker && t->e[k].element == element) return k;
    return -1;
}

static void lg_drop_index(lg_table *t, int k) {
    if (k < 0 || k >= t->n) return;
    memmove(&t->e[k], &t->e[k + 1], (size_t)(t->n - k - 1) * sizeof t->e[0]);
    t->n--;
}

/* An add: a listener added again (same tracker, same address) is the new
   one, so its record is replaced. A full table lets go of its oldest record:
   a tracker that died with its listeners leaves records nothing removes. */
static void lg_added(lg_table *t, uint64_t tracker, uint64_t element, uint64_t vtable,
                     const uint32_t caller[LG_CALLERS]) {
    int k = lg_find(t, tracker, element);
    if (k < 0) {
        if (t->n == LG_MAX) {
            lg_drop_index(t, 0);
            t->evicted++;
        }
        k = t->n++;
    }
    lg_entry *e = &t->e[k];
    e->tracker = tracker;
    e->element = element;
    e->vtable = vtable;
    for (int c = 0; c < LG_CALLERS; c++) e->caller[c] = caller ? caller[c] : 0;
    e->dead = 0;
}

/* The listener just added was already destroyed. */
static void lg_mark_dead(lg_table *t, uint64_t tracker, uint64_t element) {
    int k = lg_find(t, tracker, element);
    if (k >= 0) t->e[k].dead = 1;
}

/* A remove the tracker confirmed. */
static void lg_removed(lg_table *t, uint64_t tracker, uint64_t element) {
    int k;
    while ((k = lg_find(t, tracker, element)) >= 0) lg_drop_index(t, k);
}

/* Reads a listener's vtable now; 0 when its memory cannot be read. */
typedef int (*lg_read_vtable)(uint64_t element, uint64_t *vtable);

/* The records of `tracker` whose listener is gone: added dead, or its vtable
   unreadable or no longer the one it was added with. Their indexes go to `out` (at most
   `max`), highest first so they can be dropped in order. */
static int lg_stale(const lg_table *t, uint64_t tracker, lg_read_vtable read, int *out, int max) {
    int found = 0;
    for (int k = t->n - 1; k >= 0 && found < max; k--) {
        if (t->e[k].tracker != tracker) continue;
        uint64_t now = 0;
        if (t->e[k].dead || !read(t->e[k].element, &now) || now != t->e[k].vtable) out[found++] = k;
    }
    return found;
}

/* Takes a listener out of the tracker's set; 1 when the set held it. */
typedef int (*lg_remove_fn)(uint64_t tracker, uint64_t element);

/* Before a pass: each stale record of `tracker` is handed to `remove`. One
   the set still held is taken out, and copied to `out` (at most `max`) for
   the log. One it did not hold belonged to an earlier tracker that has died,
   with a new one now at the same address; it is dropped quietly (`*quiet`).
   Either way the record goes. Returns how many were taken out. */
static int lg_resolve_stale(lg_table *t, uint64_t tracker, lg_read_vtable read, lg_remove_fn remove,
                            lg_entry *out, int max, int *quiet) {
    int stale[32], taken = 0;
    *quiet = 0;
    int n = lg_stale(t, tracker, read, stale, 32);
    for (int k = 0; k < n; k++) { /* highest index first: the rest stay valid */
        lg_entry e = t->e[stale[k]];
        lg_drop_index(t, stale[k]);
        if (remove(tracker, e.element)) {
            if (taken < max) out[taken] = e;
            taken++;
        } else {
            (*quiet)++;
        }
    }
    return taken;
}

static int lg_count_for(const lg_table *t, uint64_t tracker) {
    int n = 0;
    for (int k = 0; k < t->n; k++) n += t->e[k].tracker == tracker;
    return n;
}

#endif
