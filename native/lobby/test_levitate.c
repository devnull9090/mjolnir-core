/* levitate_core.h: at-rest placements found, and the entries on them made
 * Fixed with nothing else touched (#535). */
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "levitate_core.h"

static int failures, checks;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(cond)) {                                                                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                                            \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)

/* A weapon placement is 212 bytes: type, name, then object data (placement
   flags at +4, position at +8). */
#define STRIDE 212
static void placement(unsigned char *p, unsigned flags, float x, float y, float z) {
    memset(p, 0xa5, STRIDE);
    float at[3] = {x, y, z};
    memcpy(p + 4, &flags, sizeof flags);
    memcpy(p + 8, at, sizeof at);
}

static void test_points(void) {
    static unsigned char block[4 * STRIDE];
    placement(block, 0x20, -9.27f, -4.35f, 4.46f);            /* levitating */
    placement(block + STRIDE, 0x0, 1, 2, 3);                  /* lifted, falls */
    placement(block + 2 * STRIDE, 0x20 | 0x100, 4, 5, 6);     /* at rest among other flags */
    placement(block + 3 * STRIDE, 0xffffffdfu, 7, 8, 9);      /* every flag but at rest */
    float points[LEVITATE_MAX_POINTS][3];
    CHECK(levitate_points(block, 4, STRIDE, points, 0, LEVITATE_MAX_POINTS) == 2);
    CHECK(points[0][0] == -9.27f && points[0][1] == -4.35f && points[0][2] == 4.46f);
    CHECK(points[1][0] == 4 && points[1][1] == 5 && points[1][2] == 6);
    /* After the ones already there, and never past the room. */
    CHECK(levitate_points(block, 4, STRIDE, points, 2, LEVITATE_MAX_POINTS) == 2);
    CHECK(points[3][0] == 4);
    CHECK(levitate_points(block, 4, STRIDE, points, 2, 3) == 1);
    CHECK(levitate_points(block, 4, STRIDE, points, 3, 3) == 0);
    CHECK(levitate_points(block, 0, STRIDE, points, 0, LEVITATE_MAX_POINTS) == 0);
}

static void test_entries(void) {
    const float rest[2][3] = {{-9.27f, -4.35f, 4.46f}, {10.0f, 20.0f, 30.0f}};
    const float near_rest[3] = {10.005f, 20.0f, 30.0f}, beside[3] = {10.02f, 20.0f, 30.0f};
    /* Every properties byte, active or not, on, near and beside a point: only
       an active Normal entry on or near one gains bit 6, and no other byte of
       the entry changes. */
    for (int active = 0; active < 2; active++)
        for (int where = 0; where < 3; where++)
            for (int flags = 0; flags < 256; flags++) {
                unsigned char entry[0x4c], expected[0x4c];
                memset(entry, 0xa5, sizeof entry);
                entry[0] = (unsigned char)(active ? 0xa5 | 1 : 0xa4);
                entry[0x46] = (unsigned char)flags;
                memcpy(entry + 0x8, where == 0 ? rest[1] : where == 1 ? near_rest : beside, 12);
                memcpy(expected, entry, sizeof entry);
                int change = active && where < 2 && !(flags & 0xc0);
                if (change) expected[0x46] |= 0x40;
                CHECK(levitate_entry_fixed(entry, rest, 2) == change);
                CHECK(!memcmp(entry, expected, sizeof entry));
                CHECK(!levitate_entry_fixed(entry, rest, 2)); /* once */
            }
    unsigned char entry[0x4c];
    memset(entry, 0, sizeof entry);
    entry[0] = 1;
    entry[0x46] = 0x0c; /* the default bits of a scenario-built entry */
    memcpy(entry + 0x8, rest[0], 12);
    CHECK(!levitate_entry_fixed(entry, rest, 0)); /* no at-rest placements */
    const float nan_point[1][3] = {{NAN, -4.35f, 4.46f}};
    CHECK(!levitate_entry_fixed(entry, nan_point, 1));
    CHECK(entry[0x46] == 0x0c);
    CHECK(levitate_entry_fixed(entry, rest, 2) && entry[0x46] == 0x4c);
}

/* A variant with a levitating and a falling pickup: only the first's entry
   turns Fixed. */
static void test_variant(void) {
    static unsigned char mv[0x14fc + LEVITATE_ENTRIES * 0x4c];
    static unsigned char block[2 * STRIDE];
    memset(mv, 0, sizeof mv);
    placement(block, 0x20, -9.27f, -4.35f, 4.46f);
    placement(block + STRIDE, 0x0, 3.5f, -1.25f, 0.8f);
    float points[LEVITATE_MAX_POINTS][3];
    int count = levitate_points(block, 2, STRIDE, points, 0, LEVITATE_MAX_POINTS);
    for (int i = 0; i < 2; i++) {
        unsigned char *e = LEVITATE_ENTRY(mv, i);
        e[0] = 1;
        e[0x46] = 0x0c;
        memcpy(e + 0x8, block + (size_t)i * STRIDE + 8, 12);
    }
    int fixed = 0;
    for (int i = 0; i < LEVITATE_ENTRIES; i++) fixed += levitate_entry_fixed(LEVITATE_ENTRY(mv, i), points, count);
    CHECK(fixed == 1);
    CHECK(LEVITATE_ENTRY(mv, 0)[0x46] == 0x4c);
    CHECK(LEVITATE_ENTRY(mv, 1)[0x46] == 0x0c);
    CHECK(LEVITATE_ENTRY(mv, 2)[0x46] == 0); /* empty entries stay empty */
}

/* The entry is still ours only while active, Fixed (not Phased) and in place;
   its object loses the fixed flag only while carried. */
static void test_carried(void) {
    const float at[3] = {3.91f, 10.42f, 2.97f};
    unsigned char entry[0x4c];
    memset(entry, 0, sizeof entry);
    entry[0] = 1;
    entry[0x46] = 0x4c;
    memcpy(entry + 0x8, at, 12);
    CHECK(levitate_still_fixed(entry, at));
    entry[0x46] = 0x0c;
    CHECK(!levitate_still_fixed(entry, at)); /* a layout made it Normal */
    entry[0x46] = 0xcc;
    CHECK(!levitate_still_fixed(entry, at)); /* or Phased */
    entry[0x46] = 0x4c;
    entry[0] = 0;
    CHECK(!levitate_still_fixed(entry, at)); /* or emptied it */
    entry[0] = 1;
    const float moved[3] = {3.91f, 10.42f, 3.5f};
    CHECK(!levitate_still_fixed(entry, moved)); /* or put another object there */

    unsigned char object[0x100], expected[0x100];
    unsigned none = 0xffffffffu, biped = 0xe35800e6u, flags = 0x00800440u;
    memset(object, 0x5a, sizeof object);
    memcpy(object + 0x14, &none, 4);
    memcpy(object + 0xdc, &flags, 4);
    memcpy(expected, object, sizeof object);
    CHECK(!levitate_release_carried(object)); /* lying in place: stays fixed */
    CHECK(!memcmp(object, expected, sizeof object));
    memcpy(object + 0x14, &biped, 4);
    memcpy(expected, object, sizeof object);
    flags = 0x00800400u;
    memcpy(expected + 0xdc, &flags, 4);
    CHECK(levitate_release_carried(object)); /* carried: bit 6 goes, nothing else */
    CHECK(!memcmp(object, expected, sizeof object));
    CHECK(!levitate_release_carried(object)); /* once */
}

int main(void) {
    test_points();
    test_entries();
    test_variant();
    test_carried();
    if (failures) {
        fprintf(stderr, "levitate: %d of %d checks failed\n", failures, checks);
        return 1;
    }
    printf("levitate: %d checks passed\n", checks);
    return 0;
}
