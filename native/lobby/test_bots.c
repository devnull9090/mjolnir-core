/* Portable tests for bots_core.h over synthetic player and object tables. */
#include "bots_core.h"
#include <assert.h>
#include <stdio.h>

static void wr16(unsigned char *p, uint16_t v) { memcpy(p, &v, sizeof v); }
static void wr32(unsigned char *p, uint32_t v) { memcpy(p, &v, sizeof v); }
static void wrp(unsigned char *p, const void *ptr) { memcpy(p, &ptr, sizeof ptr); }
static void wrf(unsigned char *p, float v) { memcpy(p, &v, sizeof v); }

static uint16_t rd16(const unsigned char *p) { return (uint16_t)p[0] | ((uint16_t)p[1] << 8); }
static uint32_t rd32(const unsigned char *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}
static float rdf(const unsigned char *p) {
    float v;
    memcpy(&v, p, sizeof v);
    return v;
}

int main(void) {
    static unsigned char players_hdr[0x60];
    static unsigned char players_data[16 * 0x4b0];
    static unsigned char players_bits[4];
    wr32(players_hdr + 0x20, 0x4b0);
    wr32(players_hdr + 0x28, ROSTER_TABLE_MAGIC);
    wr32(players_hdr + 0x2c, 16);
    players_hdr[0x31] = 1;
    wr32(players_hdr + 0x44, 1);
    wrp(players_hdr + 0x50, players_data);
    wrp(players_hdr + 0x58, players_bits);
    players_bits[0] = 1;

    static unsigned char obj_hdr[0x60];
    static unsigned char obj_data[16 * 0x18];
    static unsigned char obj_bits[4];
    static unsigned char d_player[0x100], d_ai[0x100], d_pool[0x100], d_veh[0x100], d_gunner[0x100];

    wr32(obj_hdr + 0x20, 0x18);
    wr32(obj_hdr + 0x28, ROSTER_TABLE_MAGIC);
    wr32(obj_hdr + 0x2c, 16);
    obj_hdr[0x31] = 1;
    wr32(obj_hdr + 0x44, 5);
    wrp(obj_hdr + 0x50, obj_data);
    wrp(obj_hdr + 0x58, obj_bits);
    obj_bits[0] = 0x1f; /* slots 0..4 active */

    /* Slot 0: Human player biped (handle 0x11110000) -> excluded */
    wr16(players_data, 0x1);
    wr32(players_data + 0x28, 0x11110000u);
    wr16(obj_data + 0 * 0x18, 0x1111u);
    wr16(obj_data + 0 * 0x18 + 4, 0);
    wr16(obj_data + 0 * 0x18 + 6, 0x200);
    wrp(obj_data + 0 * 0x18 + 0x10, d_player);
    wr32(d_player + 0x14, UINT32_MAX);
    wrf(d_player + 0x44, 10.0f);
    wrf(d_player + 0x48, -2.0f);
    wrf(d_player + 0x4c, 1.0f);

    /* Slot 1: Active AI biped on foot at (5, -2, 1) wu (handle 0x22220001) -> included */
    wr16(obj_data + 1 * 0x18, 0x2222u);
    wr16(obj_data + 1 * 0x18 + 4, 0);
    wr16(obj_data + 1 * 0x18 + 6, 0x200);
    wrp(obj_data + 1 * 0x18 + 0x10, d_ai);
    wr32(d_ai + 0x14, UINT32_MAX);
    wrf(d_ai + 0x44, 5.0f);
    wrf(d_ai + 0x48, -2.0f);
    wrf(d_ai + 0x4c, 1.0f);
    wrf(d_ai + 0x68, 1.0f);

    /* Slot 2: Pooled sleeping biped near origin (0, 0, 0) -> excluded */
    wr16(obj_data + 2 * 0x18, 0x3333u);
    wr16(obj_data + 2 * 0x18 + 4, 0);
    wr16(obj_data + 2 * 0x18 + 6, 0x200);
    wrp(obj_data + 2 * 0x18 + 0x10, d_pool);
    wr32(d_pool + 0x14, UINT32_MAX);

    /* Slot 3: Warthog vehicle (type 1, handle 0x44440003), parent of Slot 4 AI */
    wr16(obj_data + 3 * 0x18, 0x4444u);
    wr16(obj_data + 3 * 0x18 + 4, 1);
    wr16(obj_data + 3 * 0x18 + 6, 0x200);
    wrp(obj_data + 3 * 0x18 + 0x10, d_veh);
    wr32(d_veh + 0x14, UINT32_MAX);
    wrf(d_veh + 0x44, 20.0f);
    wrf(d_veh + 0x48, 3.0f);
    wrf(d_veh + 0x4c, 0.5f);

    /* Slot 4: Seated AI biped inside vehicle Slot 3 (handle 0x55550004) -> included with placed_by = vehicle */
    wr16(obj_data + 4 * 0x18, 0x5555u);
    wr16(obj_data + 4 * 0x18 + 4, 0);
    wr16(obj_data + 4 * 0x18 + 6, 0x200);
    wrp(obj_data + 4 * 0x18 + 0x10, d_gunner);
    wr32(d_gunner + 0x14, 0x44440003u);

    static bots_snapshot snap;
    assert(bots_read(players_hdr, obj_hdr, 777, &snap) == 1);
    assert(snap.tick == 777 && snap.count == 2);

    assert(snap.units[0].handle == 0x22220001u);
    assert(snap.units[0].placed_by == 0x22220001u);
    assert(snap.units[0].flags == BOT_ALIVE);
    assert(fabsf(snap.units[0].at[0] - 5.0f * ROSTER_WU_CM) < 0.01f);
    assert(fabsf(snap.units[0].at[1] - 2.0f * ROSTER_WU_CM) < 0.01f);

    assert(snap.units[1].handle == 0x55550004u);
    assert(snap.units[1].placed_by == 0x44440003u);
    assert(snap.units[1].flags == (BOT_ALIVE | BOT_SEATED));
    assert(fabsf(snap.units[1].at[0] - 20.0f * ROSTER_WU_CM) < 0.01f);
    assert(fabsf(snap.units[1].at[1] - (-3.0f * ROSTER_WU_CM)) < 0.01f);

    static unsigned char packed[BOTS_PACKED_MAX];
    size_t n = bots_pack(&snap, packed, sizeof packed);
    assert(n == (size_t)(BOTS_HEADER + 2 * BOTS_RECORD));
    assert(rd16(packed + 0) == BOTS_VERSION && rd16(packed + 2) == BOTS_RECORD && rd16(packed + 4) == 2);
    assert(rd32(packed + 8) == 777u);
    assert(rd32(packed + BOTS_HEADER) == 0x22220001u);
    assert(packed[BOTS_HEADER + 8] == BOT_ALIVE);
    assert(fabsf(rdf(packed + BOTS_HEADER + 12) - 5.0f * ROSTER_WU_CM) < 0.01f);

    printf("bots_core: all checks passed\n");
    return 0;
}
