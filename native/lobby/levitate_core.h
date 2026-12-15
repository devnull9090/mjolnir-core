/* Levitating pickups hold their place (#535). Portable and data-only: no game
 * process or Windows headers, so test_levitate.c can run it over plain bytes.
 *
 * Halo 1 and Halo 2 mark some netgame pickups "levitate": they float where
 * the map put them and never fall. The map conversions keep the scenario
 * placement's "create at rest" flag (object data placement flags, 0x20) on
 * exactly those weapons and equipment, and clear it on every other pickup,
 * which falls into place (tools/level/gen_ce_level.py). A multiplayer game
 * makes its objects from the map variant, though, and the variant built from
 * the scenario (sim 0x32cc00) leaves every entry's physics Normal, so the
 * flag held nothing: every levitating pickup fell at the start, and
 * Zanzibar's SMG fell through a slot in the walkway and out of the world.
 *
 * The variant already has the engine's own answer: an entry's Fixed physics
 * (properties flags, entry +0x46 bit 6; Phased is bit 7), which the object
 * builder turns into a fixed Havok body. So once the engine has built the
 * variant from the scenario, each active Normal weapon or equipment entry
 * standing on an at-rest placement becomes Fixed. A player still picks it up
 * as usual, and its respawn floats again; a carried one loses the fixed flag
 * (levitate_release_carried), so it falls when dropped. A saved Forge layout
 * or a variant the session sends replaces these entries, so a mode chosen
 * there stays as it was chosen. */
#ifndef MJOLNIR_LEVITATE_CORE_H
#define MJOLNIR_LEVITATE_CORE_H
#include <stddef.h>
#include <string.h>

#define LEVITATE_ENTRIES 651                 /* map variant entries */
#define LEVITATE_ENTRY_AT(mv, table_off, i) ((mv) + (table_off) + (size_t)(i) * 0x4c)
#define LEVITATE_ENTRY(mv, i) LEVITATE_ENTRY_AT((mv), 0x14fcu, (i))
#define LEVITATE_AT_REST 0x20u               /* placement flags: create at rest */
#define LEVITATE_MAX_POINTS (128 + 256)      /* the scenario's weapon and equipment limits */
/* How close an entry's position must be to its placement's, in world units.
   The engine copies the placement's position into the entry. */
#define LEVITATE_REACH 0.01f

/* Add the position of each of `count` placements, `stride` bytes apart, whose
 * placement flags (+0x4, after the type and name indices) have create at
 * rest, to `points` after the `have` already there, up to `room` in all.
 * Returns how many were added. */
static int levitate_points(const unsigned char *placements, int count, size_t stride, float (*points)[3], int have,
                           int room) {
    int added = 0;
    for (int i = 0; i < count && have + added < room; i++) {
        const unsigned char *p = placements + (size_t)i * stride;
        unsigned flags;
        memcpy(&flags, p + 4, sizeof flags);
        if (!(flags & LEVITATE_AT_REST)) continue;
        memcpy(points[have + added], p + 8, sizeof points[0]);
        added++;
    }
    return added;
}

static int levitate_near(const unsigned char *entry, const float point[3]) {
    float at[3];
    memcpy(at, entry + 0x8, sizeof at);
    float dx = at[0] - point[0], dy = at[1] - point[1], dz = at[2] - point[2];
    return dx * dx + dy * dy + dz * dz <= LEVITATE_REACH * LEVITATE_REACH;
}

/* Make an active Normal entry Fixed when it stands within LEVITATE_REACH of
 * one of the `count` points. Nothing else in the entry changes. 1 if it did. */
static int levitate_entry_fixed(unsigned char *entry, const float (*points)[3], int count) {
    if (!(entry[0] & 1) || (entry[0x46] & 0xc0)) return 0;
    for (int i = 0; i < count; i++) {
        if (levitate_near(entry, points[i])) {
            entry[0x46] |= 0x40;
            return 1;
        }
    }
    return 0;
}

/* Whether an entry is still the one made Fixed at `point`: active, Fixed and
 * not Phased, in the same place (a saved layout may have replaced it). */
static int levitate_still_fixed(const unsigned char *entry, const float point[3]) {
    return (entry[0] & 1) && (entry[0x46] & 0xc0) == 0x40 && levitate_near(entry, point);
}

/* A levitating pickup is fixed only where the map put it. The live object
 * keeps the fixed flag (object +0xdc bit 6) that its entry gave it, and a
 * weapon dropped with the flag still set hung in the air where its carrier
 * died until its entry respawned it. So once something carries the object
 * (its parent, +0x14, is set), the flag goes: the drop then builds a normal
 * body. The entry stays Fixed, so the next copy floats again. 1 if cleared. */
static int levitate_release_carried(unsigned char *object) {
    unsigned parent, flags;
    memcpy(&parent, object + 0x14, sizeof parent);
    memcpy(&flags, object + 0xdc, sizeof flags);
    if (parent == 0xffffffffu || !(flags & 0x40)) return 0;
    flags &= ~0x40u;
    memcpy(object + 0xdc, &flags, sizeof flags);
    return 1;
}
#endif
