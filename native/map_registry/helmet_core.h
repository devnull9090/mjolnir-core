// A helmet from another armour set, carried by the simulation's own player
// configuration: the parts that need no game, so tools/tests/test_helmet_core.c
// can run them. mjolnir_map_registry.c installs the two hooks and holds the
// state; helmet_exports.md describes the exports.
//
// A player's appearance (inside the 0xa8-byte configuration every machine
// gets) lists (object definition, selection) pairs: the count at +0x2d, pair i
// at +5+2i and +6+2i. The simulation uses the first pair of an object and
// never reads a second one. Definition 0 is the Spartan, so a second pair
// (0, donor) after the others names the set the helmet comes from. A machine
// without the hooks ignores it and shows the body's own set.
//
// Every address, offset and count here is of HaloSimulation_tag_release.dll
// of CU5 1174353 (PE stamps 0x6b21bb78 and 0x6b21bd9a). helmet_code_ok checks
// the code they were read from before anything is changed.
#pragma once
#include <windows.h>
#include <stdint.h>
#include <string.h>

#define HELMET_API static __inline

// ------------------------------------------------------------ appearance

#define HELMET_PAIR_COUNT 0x2d
#define HELMET_PAIR_DEFINITION(i) (5 + 2 * (i))
#define HELMET_PAIR_SELECTION(i) (6 + 2 * (i))
// The simulation's validator refuses a configuration with 20 pairs or more,
// and the whole message with it.
#define HELMET_MAX_PAIRS 19
#define HELMET_MAX_SELECTIONS 128
// The appearance's place in the configuration the builder fills.
#define HELMET_CONFIG_APPEARANCE 0x28

typedef enum {
    HELMET_OK,
    HELMET_NOTHING,
    HELMET_BAD_PAIRS,
    HELMET_PAIRS_FULL,
    HELMET_NO_BODY,
    HELMET_TWO_ALREADY,
    HELMET_SAME_SET,
    HELMET_OTHER_BODY,
    HELMET_BODY_NOT_ALLOWED,
    HELMET_DONOR_NOT_ALLOWED,
    HELMET_TEAM_GAME,
    HELMET_NO_GLOBALS,
    HELMET_BAD_GLOBALS,
    HELMET_UNKNOWN_SELECTION,
    HELMET_NOT_SPARTAN,
    HELMET_BAD_AREAS,
    HELMET_NO_HEAD,
    HELMET_BAD_MODEL,
    HELMET_NO_VARIANT,
    HELMET_BAD_PLACEMENT,
    HELMET_NOT_TAKEN,
    HELMET_WHY_COUNT
} helmet_why_t;

HELMET_API const char *helmet_why_text(int why) {
    static const char *const text[HELMET_WHY_COUNT] = {
        "ok",
        "no donor",
        "the pair list is not valid",
        "19 pairs already",
        "no Spartan pair",
        "two Spartan pairs already",
        "the donor is the body's own set",
        "the player wears another set than the donor was chosen for",
        "the body cannot be mixed",
        "the donor cannot be mixed",
        "a team game dresses everyone",
        "no customization globals",
        "the customization globals are not as expected",
        "the globals have no such selection",
        "the object is not the Spartan",
        "the per-area entry is not as expected",
        "no single head region",
        "the model is not as expected",
        "the model has no such helmet",
        "the placement's region list is not valid or full",
        "the simulation did not take the helmet",
    };
    return why >= 0 && why < HELMET_WHY_COUNT ? text[why] : "unknown";
}

// Bit n: selection n has a head and a body of its own.
typedef struct {
    uint64_t bits[2];
} helmet_mask_t;

HELMET_API int helmet_allowed(const helmet_mask_t *mask, int selection) {
    return selection >= 0 && selection < HELMET_MAX_SELECTIONS &&
           (mask->bits[selection >> 6] >> (selection & 63) & 1) != 0;
}

// 1 to 32 hex digits, the highest selections first: "2" allows selection 1
// only. 0, and an empty mask, for anything else.
HELMET_API int helmet_parse_mask(const char *hex, size_t length, helmet_mask_t *out) {
    helmet_mask_t mask = {{0, 0}};
    out->bits[0] = out->bits[1] = 0;
    if (length < 1 || length > 32) return 0;
    for (size_t i = 0; i < length; i++) {
        char c = hex[i];
        int digit = c >= '0' && c <= '9'   ? c - '0'
                    : c >= 'a' && c <= 'f' ? c - 'a' + 10
                    : c >= 'A' && c <= 'F' ? c - 'A' + 10
                                           : -1;
        if (digit < 0) return 0;
        mask.bits[1] = mask.bits[1] << 4 | mask.bits[0] >> 60;
        mask.bits[0] = mask.bits[0] << 4 | (uint64_t)digit;
    }
    *out = mask;
    return 1;
}

// How many Spartan pairs the appearance has, and the first two selections
// (-1 for none). -1 for a count the validator would refuse: the list is not
// read then.
HELMET_API int helmet_pairs(const uint8_t *app, int *body, int *donor) {
    int n = app[HELMET_PAIR_COUNT], found = 0;
    *body = *donor = -1;
    if (n > HELMET_MAX_PAIRS) return -1;
    for (int i = 0; i < n; i++) {
        if (app[HELMET_PAIR_DEFINITION(i)] != 0) continue;
        if (found == 0) *body = app[HELMET_PAIR_SELECTION(i)];
        if (found == 1) *donor = app[HELMET_PAIR_SELECTION(i)];
        found++;
    }
    return found;
}

// The send side: adds (0, donor) after the pairs the simulation wrote.
// Anything but HELMET_OK leaves the appearance as it was. A body pair must be
// there first: alone, the donor would be the whole set on other machines. It
// must be `chosen`, the set the donor was picked for: the player can put on
// another one in the game's own menu.
HELMET_API helmet_why_t helmet_append(uint8_t *app, int donor, int chosen, const helmet_mask_t *mask) {
    int body, second;
    if (donor < 0) return HELMET_NOTHING;
    int found = helmet_pairs(app, &body, &second);
    if (found < 0) return HELMET_BAD_PAIRS;
    if (found == 0) return HELMET_NO_BODY;
    if (found > 1) return HELMET_TWO_ALREADY;
    if (body != chosen) return HELMET_OTHER_BODY;
    if (body == donor) return HELMET_SAME_SET;
    if (!helmet_allowed(mask, body)) return HELMET_BODY_NOT_ALLOWED;
    if (!helmet_allowed(mask, donor)) return HELMET_DONOR_NOT_ALLOWED;
    int n = app[HELMET_PAIR_COUNT];
    if (n >= HELMET_MAX_PAIRS) return HELMET_PAIRS_FULL;
    app[HELMET_PAIR_DEFINITION(n)] = 0;
    app[HELMET_PAIR_SELECTION(n)] = (uint8_t)donor;
    app[HELMET_PAIR_COUNT] = (uint8_t)(n + 1);
    return HELMET_OK;
}

// A skin worn in MJOLNIR matches only (mjolnir_loadout_set), in one word so
// that no hook sees half of it: selection + 1, and under it `chosen` + 1, the
// selection the game's own settings had when it was picked, 0 for none.
#define LOADOUT_WORD(selection, chosen) (((chosen) + 1) << 8 | ((selection) + 1))

// Puts a loadout's selections in place of the ones the simulation wrote.
// `words` has one entry for each object definition, 0 for none. An object the
// player has given another skin in the game's own menu since is left alone.
// Only the first pair of an object is touched. Returns how many were put on.
HELMET_API int loadout_apply(uint8_t *app, const uint32_t words[HELMET_MAX_PAIRS]) {
    int n = app[HELMET_PAIR_COUNT], put = 0;
    if (n > HELMET_MAX_PAIRS) return 0;
    for (int definition = 0; definition < HELMET_MAX_PAIRS; definition++) {
        int selection = (int)(words[definition] & 0xff) - 1, chosen = (int)(words[definition] >> 8 & 0xff) - 1, i = 0;
        if (selection < 0) continue;
        while (i < n && app[HELMET_PAIR_DEFINITION(i)] != definition) i++;
        if (i == n) {
            if (chosen >= 0 || n >= HELMET_MAX_PAIRS) continue;
            app[HELMET_PAIR_DEFINITION(n)] = (uint8_t)definition;
            app[HELMET_PAIR_COUNT] = (uint8_t)++n;
        } else if (app[HELMET_PAIR_SELECTION(i)] != chosen) {
            continue;
        }
        app[HELMET_PAIR_SELECTION(i)] = (uint8_t)selection;
        put++;
    }
    return put;
}

// The armor's color goes along as three pairs of an object the globals do not
// have, red, green and blue in turn, 7 bits each: the validator lets
// definition 18 through, and no lookup asks for it.
#define PAINT_DEFINITION 18
#define PAINT_MOST 0x1fffff

// Whether it fitted. Nothing is written when it did not.
HELMET_API int paint_append(uint8_t *app, int color) {
    int n = app[HELMET_PAIR_COUNT];
    if (color < 0 || color > PAINT_MOST || n > HELMET_MAX_PAIRS - 3) return 0;
    for (int i = 0; i < n; i++)
        if (app[HELMET_PAIR_DEFINITION(i)] == PAINT_DEFINITION) return 0;
    for (int i = 0; i < 3; i++) {
        app[HELMET_PAIR_DEFINITION(n + i)] = PAINT_DEFINITION;
        app[HELMET_PAIR_SELECTION(n + i)] = (uint8_t)(color >> (14 - 7 * i) & 0x7f);
    }
    app[HELMET_PAIR_COUNT] = (uint8_t)(n + 3);
    return 1;
}

// The color in an appearance from the network, or -1 for none.
HELMET_API int paint_read(const uint8_t *app) {
    int n = app[HELMET_PAIR_COUNT], color = 0, parts = 0;
    if (n > HELMET_MAX_PAIRS) return -1;
    for (int i = 0; i < n; i++) {
        if (app[HELMET_PAIR_DEFINITION(i)] != PAINT_DEFINITION) continue;
        if (++parts > 3 || app[HELMET_PAIR_SELECTION(i)] > 0x7f) return -1;
        color = color << 7 | app[HELMET_PAIR_SELECTION(i)];
    }
    return parts == 3 ? color : -1;
}

// "definition:selection:chosen", chosen -1 for none, joined by single spaces;
// an empty text is an empty loadout. 0, and an empty loadout, for anything
// else, an object named twice too.
HELMET_API int loadout_parse(const char *text, size_t length, uint32_t words[HELMET_MAX_PAIRS]) {
    static const int least[3] = {0, 0, -1}, most[3] = {HELMET_MAX_PAIRS, HELMET_MAX_SELECTIONS, HELMET_MAX_SELECTIONS};
    uint32_t made[HELMET_MAX_PAIRS] = {0};
    size_t at = 0;
    memset(words, 0, sizeof made);
    while (at < length) {
        int value[3];
        for (int i = 0; i < 3; i++) {
            int minus = at < length && text[at] == '-', digits = 0;
            at += minus;
            for (value[i] = 0; at < length && text[at] >= '0' && text[at] <= '9' && digits < 4; at++, digits++)
                value[i] = value[i] * 10 + text[at] - '0';
            if (minus) value[i] = -value[i];
            if (!digits || value[i] < least[i] || value[i] >= most[i]) return 0;
            if (i < 2 && (at >= length || text[at++] != ':')) return 0;
        }
        if (made[value[0]]) return 0;
        made[value[0]] = (uint32_t)LOADOUT_WORD(value[1], value[2]);
        if (at < length && (text[at++] != ' ' || at == length)) return 0;
    }
    memcpy(words, made, sizeof made);
    return 1;
}

// The receive side's decision, before any tag is read. The pairs came over
// the network.
HELMET_API helmet_why_t helmet_wanted(const uint8_t *app, const helmet_mask_t *mask, int team_game, int *body,
                                      int *donor) {
    int found = helmet_pairs(app, body, donor);
    if (found < 0) return HELMET_BAD_PAIRS;
    if (found < 2) return HELMET_NOTHING;
    if (*body == *donor) return HELMET_SAME_SET;
    if (team_game) return HELMET_TEAM_GAME;
    if (!helmet_allowed(mask, *body)) return HELMET_BODY_NOT_ALLOWED;
    if (!helmet_allowed(mask, *donor)) return HELMET_DONOR_NOT_ALLOWED;
    return HELMET_OK;
}

// ------------------------------------------------------------------ tags

// The simulation's functions and its table of tag memory banks: an address in
// a tag is a bank (top 4 bits) and a dword offset, bases[address >> 28] +
// address * 4.
typedef struct {
    const uint8_t *(__fastcall *globals)(void);
    const uint8_t *(__fastcall *pick)(const uint8_t *app, uint32_t definition, uint8_t *found);
    const uint8_t *(__fastcall *tag)(uint64_t unused, uint32_t index);
    void(__fastcall *set_region)(const uint32_t *region_permutation, uint8_t *placement);
    uint8_t *const volatile *bases;
} helmet_engine_t;

// Block limits, from the tag definitions.
#define HELMET_MAX_DEFINITIONS 20
#define HELMET_MAX_HELMETS 96
#define HELMET_MAX_BITS 8
#define HELMET_MAX_VARIANTS 64
#define HELMET_MAX_REGIONS 64
#define HELMET_MAX_PERMUTATIONS 96
// The placement's list of region overrides.
#define HELMET_PLACEMENT_COUNT 0xa8
#define HELMET_PLACEMENT_PAIRS 0xac
#define HELMET_MAX_OVERRIDES 64

HELMET_API uint32_t helmet_u32(const uint8_t *p) {
    uint32_t v;
    memcpy(&v, p, 4);
    return v;
}

// The bounds below cannot tell a wrong address from a right one inside a
// bank, so every read of tag memory is a copy that fails instead of faulting.
HELMET_API int helmet_copy(void *out, const uint8_t *from, size_t size) {
    __try {
        memcpy(out, from, size);
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION || GetExceptionCode() == EXCEPTION_IN_PAGE_ERROR
                    ? EXCEPTION_EXECUTE_HANDLER
                    : EXCEPTION_CONTINUE_SEARCH) {
        return 0;
    }
    return 1;
}

HELMET_API const uint8_t *helmet_at(const helmet_engine_t *e, uint32_t address) {
    if (!address || address == 0xffffffffu) return NULL;
    const uint8_t *base = e->bases[address >> 28];
    return base ? base + (uint64_t)address * 4 : NULL;
}

// Element `index` of the block whose count and address are at `block`, for a
// count from 1 to `max`.
HELMET_API int helmet_element(const helmet_engine_t *e, const uint8_t *block, int max, int index, size_t stride,
                              void *out, size_t size) {
    int count = (int)helmet_u32(block);
    const uint8_t *first = helmet_at(e, helmet_u32(block + 4));
    if (count < 1 || count > max || index < 0 || index >= count || !first) return 0;
    return helmet_copy(out, first + (size_t)index * stride, size);
}

HELMET_API int helmet_name_ok(uint32_t string_id) {
    return string_id != 0 && string_id != 0xffffffffu;
}

HELMET_API const uint8_t *helmet_tag(const helmet_engine_t *e, uint32_t index) {
    return (index & 0xffffu) == 0xffffu ? NULL : e->tag(0, index);
}

// A model variant the globals list no selection for, as a selection of its
// own: counted down from the last one the validator lets through, by the
// variant's place in the object's model. A machine that does not know it finds
// no entry, and shows the object as if its player had chosen nothing.
#define HELMET_SPARE_CODE(variant) (HELMET_MAX_SELECTIONS - 1 - (variant))

// Entries of the kind the globals hold, for pick to answer with: variant name,
// then flags and areas, all 0. They stay where they are, and the same one is
// only ever written the same way.
typedef struct {
    uint8_t entry[HELMET_MAX_DEFINITIONS][HELMET_MAX_SELECTIONS][12];
} helmet_spares_t;

// What pick answers when it has found nothing: the entry for a spare variant,
// or NULL as before. `pick` is the simulation's own. The appearance came over
// the network.
HELMET_API const uint8_t *helmet_spare(const helmet_engine_t *e, helmet_spares_t *spares, const uint8_t *app,
                                       uint32_t definition) {
    uint8_t globals[0xd0];
    int n = app[HELMET_PAIR_COUNT];
    const uint8_t *at = n >= 1 && n <= HELMET_MAX_PAIRS ? e->globals() : NULL;
    if (!at || !helmet_copy(globals, at, sizeof globals)) return NULL;
    for (int i = 0; i < n; i++) {
        int object = app[HELMET_PAIR_DEFINITION(i)], selection = app[HELMET_PAIR_SELECTION(i)], first = 0;
        while (app[HELMET_PAIR_DEFINITION(first)] != object) first++;
        if (first != i || object >= HELMET_MAX_DEFINITIONS || selection >= HELMET_MAX_SELECTIONS) continue;
        uint8_t entry[28];
        if (!helmet_element(e, globals + 0xc8, HELMET_MAX_DEFINITIONS, object, sizeof entry, entry, sizeof entry))
            continue;
        int selections = (int)helmet_u32(entry + 0x10);
        if (selections < 1 || selection < selections) continue;
        // The pair is for the object asked about: its first selection is found.
        uint8_t made_up[0x50] = {0};
        made_up[HELMET_PAIR_COUNT] = 1;
        made_up[HELMET_PAIR_DEFINITION(0)] = (uint8_t)object;
        if (!e->pick(made_up, definition, NULL)) continue;

        const uint8_t *tag = helmet_tag(e, definition);
        uint8_t index[4], blocks[8], name[4];
        if (!tag || !helmet_copy(index, tag + 0x4c, 4)) return NULL;
        const uint8_t *model = helmet_tag(e, helmet_u32(index));
        if (!model || !helmet_copy(blocks, model + 0x6c, 8)) return NULL;
        if (!helmet_element(e, blocks, HELMET_MAX_VARIANTS, HELMET_SPARE_CODE(selection), 0x60, name, sizeof name))
            return NULL;
        if (!helmet_name_ok(helmet_u32(name))) return NULL;
        uint8_t *spare = spares->entry[object][selection];
        memcpy(spare, name, sizeof name);
        return spare;
    }
    return NULL;
}

// Puts the donor set's helmet on a placement the simulation has dressed. The
// setter replaces the override of the same region, and an override beats the
// placement's model variant. Everything is read and checked before the one
// call that changes the placement.
HELMET_API helmet_why_t helmet_wear(const helmet_engine_t *e, uint32_t definition, const uint8_t *app, int body_type,
                                    int body, int donor, uint8_t *placement) {
    uint8_t globals[0xd0], spartan[28], entry[12];
    const uint8_t *at = e->globals();
    if (!at) return HELMET_NO_GLOBALS;
    if (!helmet_copy(globals, at, sizeof globals)) return HELMET_BAD_GLOBALS;

    // Both selections are in this machine's Spartan entry, where the
    // simulation's own lookup finds the donor's, or are spare variants the
    // hooked lookup knows.
    if (!helmet_element(e, globals + 0xc8, HELMET_MAX_DEFINITIONS, 0, sizeof spartan, spartan, sizeof spartan))
        return HELMET_BAD_GLOBALS;
    int selections = (int)helmet_u32(spartan + 0x10);
    const uint8_t *list = helmet_at(e, helmet_u32(spartan + 0x14));
    if (selections < 1 || selections > HELMET_MAX_SELECTIONS || !list) return HELMET_BAD_GLOBALS;
    if (body < 0 || donor < 0) return HELMET_UNKNOWN_SELECTION;
    uint8_t made_up[0x50] = {0};
    made_up[HELMET_PAIR_COUNT] = 1;
    made_up[HELMET_PAIR_SELECTION(0)] = (uint8_t)donor;
    const uint8_t *picked = e->pick(made_up, definition, NULL);
    if (!picked) return donor >= selections ? HELMET_UNKNOWN_SELECTION : HELMET_NOT_SPARTAN;
    if (donor < selections && picked != list + (size_t)donor * sizeof entry) return HELMET_BAD_GLOBALS;
    if (body >= selections) {
        made_up[HELMET_PAIR_SELECTION(0)] = (uint8_t)body;
        if (!e->pick(made_up, definition, NULL)) return HELMET_UNKNOWN_SELECTION;
    }
    if (!helmet_copy(entry, picked, sizeof entry)) return HELMET_BAD_GLOBALS;

    const uint8_t *object = helmet_tag(e, helmet_u32(placement));
    uint8_t object_type[2], model_index[4];
    if (!object || !helmet_copy(object_type, object + 6, 2) || !helmet_copy(model_index, object + 0x4c, 4))
        return HELMET_BAD_MODEL;

    // A per-area entry (flag bit 0) names a helmet selection; the simulation
    // composes one only under these conditions.
    int per_area = entry[4] & 1, helmet = -1;
    if (per_area) {
        helmet = (int8_t)entry[5];
        if ((entry[4] & 0xfe) != 0 || body_type != 0 || object_type[0] != 0 || object_type[1] != 0 || helmet < 0)
            return HELMET_BAD_AREAS;
    }

    // The head region is the one all helmet selections change. Each changes
    // regions through a list of (region, permutation, flags); a flag bit
    // leaves the entry out for one of the two kinds of appearance.
    int helmets = (int)helmet_u32(globals + 0x20);
    if (helmets < 1 || helmets > HELMET_MAX_HELMETS || helmet >= helmets) return HELMET_BAD_AREAS;
    uint8_t left_out = (app[0] & 2) == 0 ? 2 : 1;
    uint32_t head = 0, permutation = 0;
    for (int i = 0; i < helmets; i++) {
        uint8_t selection[16], bit[12];
        if (!helmet_element(e, globals + 0x20, HELMET_MAX_HELMETS, i, sizeof selection, selection, sizeof selection))
            return HELMET_BAD_AREAS;
        int bits = (int)helmet_u32(selection + 4);
        if (bits < 0 || bits > HELMET_MAX_BITS) return HELMET_BAD_AREAS;
        for (int j = 0; j < bits; j++) {
            if (!helmet_element(e, selection + 4, HELMET_MAX_BITS, j, sizeof bit, bit, sizeof bit))
                return HELMET_BAD_AREAS;
            uint32_t region = helmet_u32(bit);
            if (!helmet_name_ok(region) || (head && region != head)) return HELMET_NO_HEAD;
            head = region;
            if (i == helmet && !(bit[8] & left_out)) permutation = helmet_u32(bit + 4);
        }
    }
    if (!head) return HELMET_NO_HEAD;

    const uint8_t *model = helmet_tag(e, helmet_u32(model_index));
    uint8_t blocks[8];
    if (!model) return HELMET_BAD_MODEL;
    if (!per_area) {
        // The entry names a model variant, whose head region names the
        // permutation.
        uint32_t name = helmet_u32(entry);
        if (!helmet_name_ok(name)) return HELMET_NO_VARIANT;
        if (!helmet_copy(blocks, model + 0x6c, 8)) return HELMET_BAD_MODEL;
        int variants = (int)helmet_u32(blocks);
        if (variants < 1 || variants > HELMET_MAX_VARIANTS) return HELMET_BAD_MODEL;
        uint8_t variant[0x60];
        int i = 0;
        for (; i < variants; i++) {
            if (!helmet_element(e, blocks, HELMET_MAX_VARIANTS, i, sizeof variant, variant, sizeof variant))
                return HELMET_BAD_MODEL;
            if (helmet_u32(variant) == name) break;
        }
        if (i == variants) return HELMET_NO_VARIANT;
        int regions = (int)helmet_u32(variant + 0x44);
        if (regions < 1 || regions > HELMET_MAX_REGIONS) return HELMET_BAD_MODEL;
        for (int j = 0; j < regions && !permutation; j++) {
            uint8_t region[0x14], first[4];
            if (!helmet_element(e, variant + 0x44, HELMET_MAX_REGIONS, j, sizeof region, region, sizeof region))
                return HELMET_BAD_MODEL;
            if (helmet_u32(region) != head) continue;
            if (!helmet_element(e, region + 8, HELMET_MAX_PERMUTATIONS, 0, 0x18, first, sizeof first))
                return HELMET_NO_VARIANT;
            permutation = helmet_u32(first);
            break;
        }
    }
    if (!helmet_name_ok(permutation)) return HELMET_NO_VARIANT;

    // The model has that region and that permutation: the setter walks the
    // same region list, uncapped, and a permutation the model lacks would
    // fall back to the body's helmet.
    if (!helmet_copy(blocks, model + 0x10c, 8)) return HELMET_BAD_MODEL;
    int regions = (int)helmet_u32(blocks), have = 0;
    if (regions < 1 || regions > HELMET_MAX_REGIONS) return HELMET_BAD_MODEL;
    for (int i = 0; i < regions; i++) {
        uint8_t region[0x14];
        if (!helmet_element(e, blocks, HELMET_MAX_REGIONS, i, sizeof region, region, sizeof region))
            return HELMET_BAD_MODEL;
        if (helmet_u32(region) != head) continue;
        int permutations = (int)helmet_u32(region + 8);
        if (permutations < 1 || permutations > HELMET_MAX_PERMUTATIONS) return HELMET_BAD_MODEL;
        for (int j = 0; j < permutations && !have; j++) {
            uint8_t one[4];
            if (!helmet_element(e, region + 8, HELMET_MAX_PERMUTATIONS, j, 8, one, sizeof one)) return HELMET_BAD_MODEL;
            have = helmet_u32(one) == permutation;
        }
        break;
    }
    if (!have) return HELMET_NO_VARIANT;

    uint32_t overrides = helmet_u32(placement + HELMET_PLACEMENT_COUNT);
    if (overrides > HELMET_MAX_OVERRIDES) return HELMET_BAD_PLACEMENT;
    if (overrides == HELMET_MAX_OVERRIDES) {
        uint32_t i = 0;
        while (i < overrides && helmet_u32(placement + HELMET_PLACEMENT_PAIRS + 8 * i) != head) i++;
        if (i == overrides) return HELMET_BAD_PLACEMENT;
    }
    const uint32_t pair[2] = {head, permutation};
    e->set_region(pair, placement);

    overrides = helmet_u32(placement + HELMET_PLACEMENT_COUNT);
    for (uint32_t i = 0; i < overrides && i < HELMET_MAX_OVERRIDES; i++)
        if (memcmp(placement + HELMET_PLACEMENT_PAIRS + 8 * i, pair, 8) == 0) return HELMET_OK;
    return HELMET_NOT_TAKEN;
}

// ------------------------------------------------------------------ code

// Entered with a jump at the first instruction:
// dress(ecx player, edx object definition, r8 appearance, r9d body type,
// [rsp+0x28] placement), and build(ecx local user slot, rdx 8-byte out or
// NULL, r8 configuration out or NULL). Both follow the plain calling
// convention, and none of their callers (0x192b2f, 0x18abaf, 0x4e1df9,
// 0x5e3106; 0x481938, 0x1897bc) reads a volatile register after the call, so
// a C function stands in for them.
#define HELMET_RVA_DRESS 0x18b080u
#define HELMET_RVA_BUILD 0x481230u
#define HELMET_RVA_GLOBALS 0x31d720u
#define HELMET_RVA_PICK 0x31d310u
#define HELMET_RVA_TAG 0x209410u
#define HELMET_RVA_SET_REGION 0x31d840u
#define HELMET_RVA_TAG_BASES 0x2bbf400u

// `mov [rsp+18h], rbx; push rsi; push rdi; push r14` and
// `mov [rsp+8], rbx; push rbp; push rsi; push rdi`. Each starts on an 8-byte
// boundary with a 5-byte instruction that works from any address, so one
// locked 8-byte write turns it into a jump and a thread sees either all of it
// or none.
#define HELMET_DRESS_SHIPPED 0x41575618245c8948ull
#define HELMET_BUILD_SHIPPED 0x57565508245c8948ull
// pick: `push r12; push r13; push r15; sub rsp, 30h`. Three 2-byte
// instructions make room for the jump.
#define HELMET_PICK_SHIPPED 0x8348574155415441ull

// Every function that is entered, called, or that the layouts and limits above
// were read from, whole, as FNV-1a 64 of its bytes. Left out: the operand of
// dress's call of pick, which the team armour hook changes and
// helmet_pick_call_ok checks.
static const struct {
    uint32_t rva, length;
    uint64_t hash;
} HELMET_CODE[] = {
    {0x18b080u, 0x1c, 0x558a0a876dd0699eull},  // dress, up to the operand of the call of pick
    {0x18b0a0u, 0x2da, 0x3e5aece892c5b555ull}, // dress, the rest
    {0x481230u, 0x679, 0xe9f393e10d950d9bull}, // build
    {0x31d310u, 0x153, 0x47edee98ae598d6bull}, // pick
    {0x31d720u, 0x57, 0xb6764f594398602dull},  // customization globals
    {0x209410u, 0xab, 0xfae6b604007dc7c7ull},  // tag data by index
    {0x31d840u, 0x166, 0x5306587464e25f70ull}, // set one region
    {0x31d780u, 0xb8, 0x01690b3ef1bca029ull},  // a selection's (region, permutation, flags) list
    {0x31d4b0u, 0x269, 0xac11c9d8c19fe03cull}, // the per-area composer
    {0x250e90u, 0x70, 0xc28476be66c735baull},  // a model's variant by name
    {0x31d230u, 0xdc, 0xa68ba5956ffda544ull},  // the appearance's validator: under 20 pairs
    {0x5ae1d0u, 0x86d, 0xf0775b95520958abull}, // an object's permutations: overrides, then the variant
};
#define HELMET_RVA_PICK_OPERAND 0x18b09cu

HELMET_API uint64_t helmet_hash(const uint8_t *p, size_t length) {
    uint64_t h = 0xcbf29ce484222325ull;
    for (size_t i = 0; i < length; i++) h = (h ^ p[i]) * 0x100000001b3ull;
    return h;
}

// Where a `lea r64, [rip+disp32]` at `rva` points, or 0 when it is not one.
HELMET_API uint32_t helmet_lea_target(const uint8_t *sim, uint32_t rva) {
    const uint8_t *p = sim + rva;
    if ((p[0] & 0xfb) != 0x48 || p[1] != 0x8d || (p[2] & 0xc7) != 0x05) return 0;
    return rva + 7 + helmet_u32(p + 3);
}

// 1 when dress calls pick, as shipped, or `stub`: the team armour hook's own,
// NULL when that is not in. A call into anything else is somebody else's hook.
HELMET_API int helmet_pick_call_ok(const uint8_t *sim, const uint8_t *stub) {
    int32_t operand = (int32_t)helmet_u32(sim + HELMET_RVA_PICK_OPERAND);
    uintptr_t target = (uintptr_t)(sim + HELMET_RVA_PICK_OPERAND + 4) + (uintptr_t)(intptr_t)operand;
    return target == (uintptr_t)(sim + HELMET_RVA_PICK) || (stub && target == (uintptr_t)stub);
}

// 1 when the module holds the code this file was written against. Otherwise 0
// and the RVA of the first difference.
HELMET_API int helmet_code_ok(const uint8_t *sim, const uint8_t *armor_stub, uint32_t *where) {
    for (size_t i = 0; i < sizeof HELMET_CODE / sizeof HELMET_CODE[0]; i++) {
        *where = HELMET_CODE[i].rva;
        if (helmet_hash(sim + HELMET_CODE[i].rva, HELMET_CODE[i].length) != HELMET_CODE[i].hash) return 0;
    }
    *where = HELMET_RVA_PICK_OPERAND;
    if (!helmet_pick_call_ok(sim, armor_stub)) return 0;
    // The table pick and the tag lookup index with an address's top bits.
    static const uint32_t bases[] = {0x31d424u, 0x20948eu};
    for (size_t i = 0; i < sizeof bases / sizeof bases[0]; i++) {
        *where = bases[i];
        if (helmet_lea_target(sim, bases[i]) != HELMET_RVA_TAG_BASES) return 0;
    }
    *where = 0;
    return 1;
}

#define HELMET_STUB_SIZE 12
#define HELMET_TRAMPOLINE_SIZE(length) ((length) + 14)
#define HELMET_SITES 3

// `mov rax, target; jmp rax`: RAX is no input of either function.
HELMET_API void helmet_encode_stub(uint8_t *p, const void *target) {
    p[0] = 0x48;
    p[1] = 0xb8;
    memcpy(p + 2, &target, 8);
    p[10] = 0xff;
    p[11] = 0xe0;
}

// The site's first instructions, `length` bytes of them, then `jmp [rip+0]` to
// the one after.
HELMET_API void helmet_encode_trampoline(uint8_t *p, uint64_t shipped, const uint8_t *site, int length) {
    const uint8_t *back = site + length;
    memcpy(p, &shipped, (size_t)length);
    p[length] = 0xff;
    p[length + 1] = 0x25;
    memset(p + length + 2, 0, 4);
    memcpy(p + length + 6, &back, 8);
}

// The site's 8 bytes with the first 5 as `jmp stub`. 0 when the site is not
// aligned or the stub is out of reach.
HELMET_API int helmet_encode_jump(uint64_t shipped, const uint8_t *site, const uint8_t *stub, uint64_t *patched) {
    int64_t delta = (int64_t)((uintptr_t)stub - ((uintptr_t)site + 5));
    if (((uintptr_t)site & 7) != 0 || delta > INT32_MAX || delta < INT32_MIN) return 0;
    *patched = (shipped & 0xffffff0000000000ull) | (uint64_t)(uint32_t)(int32_t)delta << 8 | 0xe9;
    return 1;
}

typedef struct {
    uint8_t *site;
    uint64_t shipped, patched;
} helmet_site_t;

// Writes `want` over `expect` in one step; 1 when it did.
typedef int (*helmet_swap_fn)(uint8_t *site, uint64_t expect, uint64_t want);

typedef enum {
    HELMET_UNTRIED,
    HELMET_INSTALLED, // every site jumps
    HELMET_REFUSED,   // no site jumps
    HELMET_INERT,     // a site still jumps, to a hook that passes every call on
} helmet_state_t;

// Every site or none. When one cannot be written, those before it get their
// shipped bytes back.
HELMET_API helmet_state_t helmet_swap_all(const helmet_site_t site[HELMET_SITES], helmet_swap_fn swap) {
    int i = 0, back = 1;
    while (i < HELMET_SITES && swap(site[i].site, site[i].shipped, site[i].patched)) i++;
    if (i == HELMET_SITES) return HELMET_INSTALLED;
    while (i-- > 0) back &= swap(site[i].site, site[i].patched, site[i].shipped);
    return back ? HELMET_REFUSED : HELMET_INERT;
}

HELMET_API int helmet_swap_code(uint8_t *site, uint64_t expect, uint64_t want) {
    DWORD old, ignored;
    if (!VirtualProtect(site, 8, PAGE_EXECUTE_READWRITE, &old)) return 0;
    LONG64 was = InterlockedCompareExchange64((volatile LONG64 *)site, (LONG64)want, (LONG64)expect);
    VirtualProtect(site, 8, old, &ignored);
    FlushInstructionCache(GetCurrentProcess(), site, 8);
    return was == (LONG64)expect;
}
