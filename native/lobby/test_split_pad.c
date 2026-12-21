/* Portable CU5 controller routing checks. No game process or device required. */
#include "split_pad.h"
#include <stdio.h>

static int failures;
#define CHECK(x) do { if (!(x)) { fprintf(stderr, "FAIL %d: %s\n", __LINE__, #x); ++failures; } } while (0)

enum { SIZE = 0x134 };
_Static_assert(SPLIT_PAD_OFFSET + SPLIT_PAD_SIZE == SIZE, "controller sample must end at the game input boundary");

static void route_pair(void) {
    split_pad pair = {0};
    unsigned char first[SIZE + 1], second[SIZE + 1];
    memset(first, 0xaa, sizeof first);
    memset(second, 0xbb, sizeof second);
    for (unsigned i = 0; i < SPLIT_PAD_SIZE; ++i) first[SPLIT_PAD_OFFSET + i] = (unsigned char)(17 * i);
    split_pad_route(&pair, 0, first, 100, 1);
    split_pad_route(&pair, 1, second, 101, 1);
    CHECK(first[0] == 1 && second[0] == 0);
    for (unsigned i = 1; i < SPLIT_PAD_OFFSET; ++i) {
        CHECK(first[i] == 0xaa);
        CHECK(second[i] == 0xbb);
    }
    for (unsigned i = 0; i < SPLIT_PAD_SIZE; ++i) {
        CHECK(first[SPLIT_PAD_OFFSET + i] == 0);
        CHECK(second[SPLIT_PAD_OFFSET + i] == (unsigned char)(17 * i));
    }
    CHECK(first[SIZE] == 0xaa && second[SIZE] == 0xbb);
    /* A release must clear a held button on the guest's very next sample. */
    split_pad_route(&pair, 0, first, 116, 1);
    split_pad_route(&pair, 1, second, 116, 1);
    for (unsigned i = SPLIT_PAD_OFFSET; i < SIZE; ++i) CHECK(!second[i]);
}

static void buttons_stay_with_sticks(void) {
    /* Fixed CU5 sample positions independent of the implementation's
       range. Mouse buttons stay with the keyboard. The button mask must
       be handed off even when both sticks and triggers are neutral. */
    split_pad pair = {0};
    unsigned char host[SIZE] = {0}, guest[SIZE] = {0};
    host[0x11c] = 5;
    host[0x120] = 1;
    host[0x121] = 2;
    host[0x122] = 4;
    host[0x123] = 8;
    split_pad_route(&pair, 0, host, 10, 1);
    split_pad_route(&pair, 1, guest, 10, 1);
    CHECK(host[0x11c] == 5 && guest[0x11c] == 0);
    for (unsigned i = 0; i < 4; ++i) {
        CHECK(host[0x120 + i] == 0);
        CHECK(guest[0x120 + i] == (1u << i));
    }
}

static void no_stale_input(void) {
    split_pad pair = {0};
    unsigned char first[SIZE] = {0}, second[SIZE] = {0}, original[SIZE];
    memset(second, 0xdd, sizeof second);
    memcpy(original, second, SIZE);
    split_pad_route(&pair, 1, second, 13, 1);
    CHECK(!memcmp(second, original, SIZE));
    split_pad_route(&pair, 0, first, 13, 1);
    split_pad_route(&pair, 1, second, 13 + SPLIT_PAD_MAX_AGE_MS, 1);
    CHECK(!memcmp(second, original, SIZE));
    split_pad_route(&pair, 0, first, 200, 1);
    split_pad_route(&pair, 1, second, 200, 0);
    split_pad_route(&pair, 1, second, 201, 1);
    CHECK(!memcmp(second, original, SIZE));
    split_pad_route(&pair, 0, first, 202, 1);
    split_pad_route(&pair, 2, second, 202, 1);
    split_pad_route(&pair, 1, second, 203, 1);
    CHECK(!memcmp(second, original, SIZE));
    split_pad_route(&pair, 0, first, 204, 1);
    split_pad_route(&pair, 1, NULL, 204, 1);
    split_pad_route(&pair, 1, second, 205, 1);
    CHECK(!memcmp(second, original, SIZE));
    split_pad_route(&pair, 0, second, 206, 0);
    CHECK(!memcmp(second, original, SIZE));
}

int main(void) {
    route_pair();
    buttons_stay_with_sticks();
    no_stale_input();
    if (failures) return 1;
    puts("split controller routing: all checks passed");
    return 0;
}
