/* Live AI biped units read from Halo's simulation tables for MJOLNIRHud's bots.
 * Portable C11, data-only (no Windows headers), clean at /W4 /WX so
 * test_bots.c can test filtering, parent walking, and packing directly.
 *
 * Reads the players table and the simulation object table, filtering out any
 * biped controlled by a player and any pooled/sleeping biped parked near the
 * world origin, resolving outermost vehicle parents, and packing active AI
 * positions/velocities in Unreal centimetres.
 *
 * Packed binary format (little-endian, read via string.unpack in bots.lua):
 *   header "<I2 I2 I2 I2 i4" (12 bytes): version(1), record_size(36), count, 0, tick
 *   record "<I4 I4 B B I2 f f f f f f" (36 bytes):
 *          handle, placed_by, flags (1 alive, 2 seated), 0, 0,
 *          x y z (cm), velocity x y z (cm/s)
 */
#ifndef MJOLNIR_BOTS_CORE_H
#define MJOLNIR_BOTS_CORE_H

#include "roster_core.h"

#define BOTS_VERSION 1
#define BOTS_HEADER 12
#define BOTS_RECORD 36
#define BOTS_MAX 64
#define BOTS_OBJECT_LIMIT 4096
#define BOTS_PACKED_MAX (BOTS_HEADER + BOTS_MAX * BOTS_RECORD)

enum { BOT_ALIVE = 1, BOT_SEATED = 2 };

typedef struct {
    uint32_t handle, placed_by;
    uint8_t flags;
    float at[3], velocity[3];
} bot_unit;

typedef struct {
    int count, tick;
    bot_unit units[BOTS_MAX];
} bots_snapshot;

static inline int bots_read(const unsigned char *players, const unsigned char *objects, int tick, bots_snapshot *out) {
    out->count = 0;
    out->tick = tick;
    if (!objects || roster_u32(objects + 0x28) != ROSTER_TABLE_MAGIC || !objects[0x31]
        || roster_u32(objects + 0x20) != 0x18)
        return 0;

    uint32_t obj_max = roster_u32(objects + 0x2c);
    uint32_t obj_count = roster_u32(objects + 0x44);
    const unsigned char *obj_data = roster_ptr(objects + 0x50);
    const unsigned char *obj_bits = roster_ptr(objects + 0x58);
    if (!obj_data || !obj_bits || obj_max > BOTS_OBJECT_LIMIT || obj_count > obj_max) return 0;

    uint32_t player_units[ROSTER_SEATS];
    int pcount = 0;
    uint32_t pstride = players ? roster_u32(players + 0x20) : 0;
    if (players && roster_u32(players + 0x28) == ROSTER_TABLE_MAGIC && (pstride == 0x4b0u || pstride == 0x500u)) {
        for (int i = 0; i < ROSTER_SEATS; i++) {
            const unsigned char *player = roster_slot(players, (unsigned)i, pstride, ROSTER_SEATS);
            if (!player || !roster_u16(player)) continue;
            uint32_t uh = roster_u32(player + 0x28);
            if (uh != UINT32_MAX && pcount < ROSTER_SEATS) player_units[pcount++] = uh;
        }
    }

    for (uint32_t idx = 0; idx < obj_count && out->count < BOTS_MAX; idx++) {
        if (!(obj_bits[idx / 8] & (1u << (idx % 8)))) continue;
        const unsigned char *entry = obj_data + (size_t)idx * 0x18;
        uint16_t salt = roster_u16(entry);
        uint16_t type = roster_u16(entry + 4);
        uint16_t size = roster_u16(entry + 6);
        const unsigned char *unit = roster_ptr(entry + 0x10);
        if (!salt || type != 0 || size < 0x80 || !unit) continue;

        uint32_t handle = ((uint32_t)salt << 16) | idx;
        int is_player = 0;
        for (int k = 0; k < pcount; k++) {
            if (player_units[k] == handle) {
                is_player = 1;
                break;
            }
        }
        if (is_player) continue;

        const unsigned char *place = unit;
        uint32_t placed_by = handle;
        uint8_t flags = BOT_ALIVE;
        for (int depth = 0; depth < ROSTER_PARENTS; depth++) {
            uint32_t parent = roster_u32(place + 0x14);
            if (parent == UINT32_MAX) break;
            const unsigned char *up = roster_object(objects, parent, NULL);
            if (!up) {
                place = NULL;
                break;
            }
            place = up;
            placed_by = parent;
            flags |= BOT_SEATED;
        }
        if (!place) continue;

        float at[3], velocity[3];
        memcpy(at, place + 0x44, sizeof at);
        memcpy(velocity, place + 0x68, sizeof velocity);
        if (roster_u32(place + 0x14) != UINT32_MAX || !roster_vector_ok(at, ROSTER_FAR)
            || !roster_vector_ok(velocity, 1000.0f))
            continue;

        float ue_at[3];
        roster_to_unreal(at, ue_at);
        /* Pooled AI bipeds sit parked at the world origin (0, 0, 0). */
        if (fabsf(ue_at[0]) + fabsf(ue_at[1]) < 1.0f) continue;

        bot_unit *b = &out->units[out->count++];
        b->handle = handle;
        b->placed_by = placed_by;
        b->flags = flags;
        memcpy(b->at, ue_at, sizeof ue_at);
        roster_to_unreal(velocity, b->velocity);
    }
    return 1;
}

static inline size_t bots_pack(const bots_snapshot *s, unsigned char *out, size_t cap) {
    if (!s || !out) return 0;
    int count = s->count < 0 ? 0 : s->count > BOTS_MAX ? BOTS_MAX : s->count;
    size_t n = BOTS_HEADER + (size_t)count * BOTS_RECORD;
    if (n > cap) return 0;
    unsigned char *p = out;
    p = roster_put16(p, BOTS_VERSION);
    p = roster_put16(p, BOTS_RECORD);
    p = roster_put16(p, (unsigned)count);
    p = roster_put16(p, 0);
    p = roster_put32(p, (uint32_t)s->tick);
    for (int i = 0; i < count; i++) {
        const bot_unit *b = &s->units[i];
        p = roster_put32(p, b->handle);
        p = roster_put32(p, b->placed_by);
        *p++ = b->flags;
        *p++ = 0;
        p = roster_put16(p, 0);
        for (int k = 0; k < 3; k++) p = roster_putf(p, b->at[k]);
        for (int k = 0; k < 3; k++) p = roster_putf(p, b->velocity[k]);
    }
    return (size_t)(p - out);
}

#endif
