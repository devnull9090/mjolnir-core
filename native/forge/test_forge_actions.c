#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "forge_actions.h"

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static void test_action_queue(void) {
    forge_action_queue_t q;
    forge_action_queue_init(&q);

    // FIFO ordering + stale eviction
    forge_action_t a = {0};
    a.kind = FA_SET_PROPERTY;
    a.field = FPROP_TEAM;
    a.i0 = 2;
    a.queued_ms = 1000;
    CHECK(forge_action_queue_push(&q, &a) == 1);

    a.i0 = 5;
    a.queued_ms = 2000;
    CHECK(forge_action_queue_push(&q, &a) == 1);

    forge_action_t out = {0};
    // At t=2200 with max_age=750, the t=1000 item expires and t=2000 pops
    CHECK(forge_action_queue_pop(&q, 2200, 750, &out) == 1);
    CHECK(out.i0 == 5);
    CHECK(forge_action_queue_pop(&q, 2200, 750, &out) == 0);

    // Overflow drops oldest and preserves latest 32 items
    for (int i = 0; i < FORGE_ACTION_QUEUE_CAP + 5; i++) {
        forge_action_t item = {0};
        item.kind = FA_SELECT_PALETTE;
        item.i0 = i;
        item.queued_ms = 5000;
        int clean = forge_action_queue_push(&q, &item);
        CHECK(clean == (i < FORGE_ACTION_QUEUE_CAP));
    }
    for (int i = 5; i < FORGE_ACTION_QUEUE_CAP + 5; i++) {
        CHECK(forge_action_queue_pop(&q, 5100, 750, &out) == 1);
        CHECK(out.i0 == i);
    }
    CHECK(forge_action_queue_pop(&q, 5100, 750, &out) == 0);
}

static void test_sandbox_variant_tail(void) {
    uint8_t tail[FORGE_SANDBOX_TAIL_SIZE];
    memset(tail, 0, sizeof tail);
    tail[FORGE_SANDBOX_TAIL_FLAGS] = 1;
    uint16_t rt = 5;
    memcpy(tail + FORGE_SANDBOX_TAIL_RESPAWN, &rt, sizeof rt);

    CHECK(forge_sandbox_tail_apply(tail, FVAR_EDIT_MODE, 1));
    CHECK(tail[FORGE_SANDBOX_TAIL_EDIT_MODE] == 1);
    CHECK(!forge_sandbox_tail_apply(tail, FVAR_EDIT_MODE, 2));

    CHECK(forge_sandbox_tail_apply(tail, FVAR_RESPAWN_TIME, 60));
    memcpy(&rt, tail + FORGE_SANDBOX_TAIL_RESPAWN, sizeof rt);
    CHECK(rt == 60);
    CHECK(!forge_sandbox_tail_apply(tail, FVAR_RESPAWN_TIME, 61));

    CHECK(forge_sandbox_tail_apply(tail, FVAR_REQUIRES_ALL, 1));
    CHECK(tail[FORGE_SANDBOX_TAIL_FLAGS] == 3);
    CHECK(forge_sandbox_tail_apply(tail, FVAR_OPEN_VOICE, 0));
    CHECK(tail[FORGE_SANDBOX_TAIL_FLAGS] == 2);

    CHECK(forge_sandbox_tail_apply(tail, FVAR_EDITOR_INVULNERABLE, 2));
    CHECK(tail[FORGE_TRAIT_DAMAGE_RESISTANCE] == 12 && tail[FORGE_TRAIT_CANNOT_DIE] == 2);
    CHECK(!forge_sandbox_tail_apply(tail, FVAR_EDITOR_INVULNERABLE, 3));

    CHECK(forge_sandbox_tail_apply(tail, FVAR_EDITOR_SPEED, 16));
    CHECK(tail[FORGE_TRAIT_MOVEMENT_SPEED] == 16);
    CHECK(!forge_sandbox_tail_apply(tail, FVAR_EDITOR_SPEED, 18));

    CHECK(forge_sandbox_tail_apply(tail, FVAR_EDITOR_RADAR, 4));
    CHECK(tail[FORGE_TRAIT_RADAR_STATE] == 4);
    CHECK(!forge_sandbox_tail_apply(tail, FVAR_EDITOR_RADAR, 5));
}

int main(void) {
    test_action_queue();
    test_sandbox_variant_tail();
    printf("Forge actions & sandbox variant tail: %d checks passed\n", checks);
    return 0;
}
