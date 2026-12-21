/* CU5 local gameplay only. The viewport's "skip player 1" setting routes
   Unreal actions, but the simulation still takes pad 0 with the keyboard.
   ReadInput supplies one sample per local user in order, on the simulation
   thread. Move just the current controller report. Never copy any keyboard
   or mouse state to the other player, and never replay a previous frame. */
#ifndef MJOLNIR_SPLIT_PAD_H
#define MJOLNIR_SPLIT_PAD_H

#include <stdint.h>
#include <string.h>

/* The first four bytes include the buttons. Moving the tail alone gives
   the guest both sticks and triggers but leaves jump and reload behind. */
enum { SPLIT_PAD_OFFSET = 0x120, SPLIT_PAD_SIZE = 20, SPLIT_PAD_MAX_AGE_MS = 100 };

typedef struct {
    unsigned char report[SPLIT_PAD_SIZE];
    uint64_t sampled;
    int pending;
} split_pad;

static void split_pad_route(split_pad *pair, unsigned user, unsigned char *input, uint64_t now, int enabled) {
    if (!enabled || !input || user > 1) {
        pair->pending = 0;
        return;
    }
    unsigned char *pad = input + SPLIT_PAD_OFFSET;
    if (user == 0) {
        memcpy(pair->report, pad, sizeof pair->report);
        pair->sampled = now;
        pair->pending = 1;
        memset(pad, 0, sizeof pair->report);
        input[0] = 1; /* keyboard and mouse */
    } else {
        if (pair->pending && now - pair->sampled < SPLIT_PAD_MAX_AGE_MS) {
            memcpy(pad, pair->report, sizeof pair->report);
            input[0] = 0; /* gamepad */
        }
        pair->pending = 0;
    }
}

#endif
