#include <assert.h>
#include <stdio.h>
#include "listener_guard_core.h"

/* Fake listener memory: element address -> vtable, and which are unreadable. */
#define FAKES 16
static uint64_t fake_at[FAKES], fake_vt[FAKES];
static int fake_gone[FAKES], fakes;
static void fake_set(uint64_t at, uint64_t vt) {
    for (int k = 0; k < fakes; k++)
        if (fake_at[k] == at) { fake_vt[k] = vt; fake_gone[k] = 0; return; }
    fake_at[fakes] = at; fake_vt[fakes] = vt; fake_gone[fakes] = 0; fakes++;
}
static void fake_unmap(uint64_t at) {
    for (int k = 0; k < fakes; k++) if (fake_at[k] == at) fake_gone[k] = 1;
}
static int fake_read(uint64_t at, uint64_t *vt) {
    for (int k = 0; k < fakes; k++)
        if (fake_at[k] == at) { if (fake_gone[k]) return 0; *vt = fake_vt[k]; return 1; }
    return 0;
}

static lg_table t;

/* A fake tracker set: which listeners it holds. */
static uint64_t set_held[FAKES];
static int set_n, removes_called;
static int fake_remove(uint64_t tracker, uint64_t element) {
    (void)tracker;
    removes_called++;
    for (int k = 0; k < set_n; k++)
        if (set_held[k] == element) { set_held[k] = set_held[--set_n]; return 1; }
    return 0;
}

static void test_resolve(void) {
    const uint64_t T = 0x3000, V = 0x14c14d2b0;
    lg_entry out[4];
    int quiet;
    memset(&t, 0, sizeof t);
    fakes = 0;
    /* Two listeners the set holds, one destroyed; and one record left from a
       dead tracker that had the same address, its listener gone and not in
       this set. */
    fake_set(0x7000, V); lg_added(&t, T, 0x7000, V, NULL); set_held[set_n++] = 0x7000;
    fake_set(0x7100, V); lg_added(&t, T, 0x7100, V, NULL); set_held[set_n++] = 0x7100;
    fake_set(0x7200, V); lg_added(&t, T, 0x7200, V, NULL); /* the old tracker's */
    fake_set(0x7100, 0);
    fake_unmap(0x7200);
    int taken = lg_resolve_stale(&t, T, fake_read, fake_remove, out, 4, &quiet);
    assert(taken == 1 && out[0].element == 0x7100 && quiet == 1 && removes_called == 2);
    assert(set_n == 1 && set_held[0] == 0x7000);
    assert(lg_count_for(&t, T) == 1 && lg_find(&t, T, 0x7000) >= 0);
    /* Nothing stale: no remove is asked for. */
    removes_called = 0;
    taken = lg_resolve_stale(&t, T, fake_read, fake_remove, out, 4, &quiet);
    assert(taken == 0 && quiet == 0 && removes_called == 0);
}

int main(void) {
    test_resolve();
    memset(&t, 0, sizeof t);
    fakes = 0;
    const uint64_t T1 = 0x1000, T2 = 0x2000;
    const uint64_t DERIVED = 0x14c14d2b0, BASE = 0x14b1a0980, OTHER = 0x14c166f40;
    uint32_t who[LG_CALLERS] = {0x7b20704, 0x7b24a11, 0x7b25df3};
    int stale[8];

    /* Five listeners, as the crashed tracker held; nothing stale yet. */
    for (int k = 0; k < 5; k++) {
        fake_set(0x5000 + 0x100 * k, k == 4 ? DERIVED : OTHER);
        lg_added(&t, T1, 0x5000 + 0x100 * k, k == 4 ? DERIVED : OTHER, who);
    }
    assert(t.n == 5 && lg_count_for(&t, T1) == 5);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 0);

    /* The fifth is destroyed without a remove: its destructor ends on the base
       vtable, so it is stale before its memory is even reused. */
    fake_set(0x5400, BASE);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 1 && t.e[stale[0]].element == 0x5400);
    assert(t.e[stale[0]].caller[0] == 0x7b20704);
    lg_drop_index(&t, stale[0]);
    assert(lg_count_for(&t, T1) == 4 && lg_find(&t, T1, 0x5400) < 0);

    /* Freed and decommitted: unreadable is stale too. */
    fake_unmap(0x5300);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 1 && t.e[stale[0]].element == 0x5300);
    lg_drop_index(&t, stale[0]);

    /* A removed listener is forgotten; another tracker's records are never
       touched by this one's pass. */
    lg_removed(&t, T1, 0x5000);
    assert(lg_find(&t, T1, 0x5000) < 0 && lg_count_for(&t, T1) == 2);
    fake_set(0x6000, OTHER);
    lg_added(&t, T2, 0x6000, OTHER, NULL);
    fake_set(0x6000, BASE);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 0);
    assert(lg_stale(&t, T2, fake_read, stale, 8) == 1);

    /* Memory reused by a new listener at the same address, added again: the
       new record replaces the old, so it is not stale. */
    fake_set(0x6000, DERIVED);
    lg_added(&t, T2, 0x6000, DERIVED, who);
    assert(lg_count_for(&t, T2) == 1 && lg_stale(&t, T2, fake_read, stale, 8) == 0);

    /* Several stale at once come back highest index first, so dropping them in
       that order keeps the rest of the indexes valid. */
    fake_set(0x5100, BASE);
    fake_set(0x5200, BASE);
    int n = lg_stale(&t, T1, fake_read, stale, 8);
    assert(n == 2 && stale[0] > stale[1]);
    for (int k = 0; k < n; k++) lg_drop_index(&t, stale[k]);
    assert(lg_count_for(&t, T1) == 0 && lg_count_for(&t, T2) == 1);

    /* Added already destroyed (the joiner audio bind's freed block, 2026-12-19):
       what it holds never changes, so only the mark makes it stale. A live
       listener added again at that address clears the mark. */
    memset(&t, 0, sizeof t);
    fake_set(0x8000, OTHER);
    lg_added(&t, T1, 0x8000, OTHER, who);
    fake_set(0x8100, 0x23c00000018);
    lg_added(&t, T1, 0x8100, 0, who);
    lg_mark_dead(&t, T1, 0x8100);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 1 && t.e[stale[0]].element == 0x8100);
    fake_set(0x8100, DERIVED);
    lg_added(&t, T1, 0x8100, DERIVED, who);
    assert(lg_stale(&t, T1, fake_read, stale, 8) == 0);

    /* A full table lets go of its oldest records, counting them. */
    memset(&t, 0, sizeof t);
    for (int k = 0; k < LG_MAX + 10; k++) lg_added(&t, T1, 0x100000 + 0x10 * (uint64_t)k, OTHER, NULL);
    assert(t.n == LG_MAX && t.evicted == 10 && lg_find(&t, T1, 0x100000) < 0
           && lg_find(&t, T1, 0x100000 + 0x10 * (uint64_t)(LG_MAX + 9)) >= 0);

    printf("listener guard: records, removes, stale by vtable or unmapped, per tracker, re-add, order, added dead, eviction, a recycled tracker address passed\n");
    return 0;
}
