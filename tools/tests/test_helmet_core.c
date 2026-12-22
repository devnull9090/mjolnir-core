/* native/map_registry/helmet_core.h, and the mjolnir_helmet_* exports of the
 * built DLL. Run by native/map_registry/test-helmet.ps1.
 *
 *     test_helmet_core.exe
 *         the pair lists, the tag walk over made-up tags (whole and broken),
 *         the code checks, and the hooks on made-up functions
 *     test_helmet_core.exe exports <registry.dll> <UE4SS.dll> none|wrong|sim|armor|foreign|changed [<simulation dll>]
 *         the exports with no simulation, with one of another build, and (on
 *         a machine that has the game) with the real one, mapped into this
 *         process without being started: the hooks then run on the shipped
 *         code, over the same made-up tags. armor: the team armour hook goes
 *         in first. foreign: somebody else's hook is there already
 */
#include "../../native/map_registry/helmet_core.h"
#include <intrin.h>
#include <stdio.h>
#include <stdlib.h>

static int failures, checks;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(cond)) {                                                                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                                            \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)
#define CHECK_IS(got, want)                                                                                            \
    do {                                                                                                               \
        long long g_ = (long long)(got), w_ = (long long)(want);                                                       \
        checks++;                                                                                                      \
        if (g_ != w_) {                                                                                                \
            fprintf(stderr, "FAIL %s:%d: %s is %lld, not %lld\n", __FILE__, __LINE__, #got, g_, w_);                  \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)

/* ---------------------------------------------------------------- pairs */

/* `n` pairs: weapons, with (0, body) at `at`. */
static void appearance(uint8_t app[0x50], int n, int at, int body) {
    memset(app, 0xcc, 0x50);
    app[0] = 0;
    app[HELMET_PAIR_COUNT] = (uint8_t)n;
    for (int i = 0; i < n && i < 20; i++) {
        app[HELMET_PAIR_DEFINITION(i)] = (uint8_t)(i == at ? 0 : i + 1);
        app[HELMET_PAIR_SELECTION(i)] = (uint8_t)(i == at ? body : 7);
    }
}

static helmet_mask_t mask_of(const char *hex) {
    helmet_mask_t m;
    CHECK(helmet_parse_mask(hex, strlen(hex), &m));
    return m;
}

static void test_mask(void) {
    helmet_mask_t m = mask_of("80000000000000018000000000000001");
    for (int i = -2; i < 300; i++) CHECK_IS(helmet_allowed(&m, i), i == 0 || i == 63 || i == 64 || i == 127);
    m = mask_of("2");
    CHECK(helmet_allowed(&m, 1) && !helmet_allowed(&m, 0) && !helmet_allowed(&m, 65));
    m = mask_of("aBcD");
    CHECK(m.bits[0] == 0xabcd && m.bits[1] == 0);
    static const char *const bad[] = {"", "0x1", "12 ", "g", "-1", "000000000000000000000000000000001"};
    for (int i = 0; i < 6; i++) {
        m.bits[0] = m.bits[1] = ~0ull;
        CHECK(!helmet_parse_mask(bad[i], strlen(bad[i]), &m));
        CHECK(m.bits[0] == 0 && m.bits[1] == 0);
    }
}

static void test_loadout(void) {
    uint8_t app[0x50], before[0x50];
    uint32_t w[HELMET_MAX_PAIRS], none[HELMET_MAX_PAIRS] = {0};
    static const char *const good[] = {"", "0:5:2", "0:127:-1 18:0:127", "1:2:3 0:1:-1"};
    static const char *const bad[] = {"0", "0:1", "0:1:", ":1:2", "0:1:2 ", " 0:1:2", "0:1:2  1:1:1", "19:1:1", "-1:1:1",
                                      "0:128:1", "0:-1:1", "0:1:-2", "0:1:128", "0:1:2 0:2:2", "0:1:2,1:1:1", "0:1:2:3",
                                      "0:99999:1", "0:--1:1", "a:1:1", "0:1:-"};
    for (int i = 0; i < (int)(sizeof good / sizeof good[0]); i++) CHECK(loadout_parse(good[i], strlen(good[i]), w));
    CHECK(w[1] == LOADOUT_WORD(2, 3) && w[0] == LOADOUT_WORD(1, -1) && w[2] == 0);
    for (int i = 0; i < (int)(sizeof bad / sizeof bad[0]); i++) {
        memset(w, 1, sizeof w);
        CHECK(!loadout_parse(bad[i], strlen(bad[i]), w));
        CHECK(memcmp(w, none, sizeof w) == 0);
    }
    /* pairs: (1,7) (0,4) (3,7) */
    appearance(app, 3, 1, 4);
    memcpy(before, app, sizeof app);
    CHECK_IS(loadout_apply(app, none), 0);
    CHECK(loadout_parse("0:9:3 1:9:-1 5:9:7", 18, w)); /* others chosen since, and one no longer chosen */
    CHECK_IS(loadout_apply(app, w), 0);
    CHECK(memcmp(before, app, sizeof app) == 0);
    CHECK(loadout_parse("0:9:4 3:8:7 5:6:-1", 18, w));
    CHECK_IS(loadout_apply(app, w), 3);
    before[HELMET_PAIR_SELECTION(1)] = 9;
    before[HELMET_PAIR_SELECTION(2)] = 8;
    before[HELMET_PAIR_DEFINITION(3)] = 5;
    before[HELMET_PAIR_SELECTION(3)] = 6;
    before[HELMET_PAIR_COUNT] = 4;
    CHECK(memcmp(before, app, sizeof app) == 0);
    /* a donor goes with the body that is worn in the end */
    helmet_mask_t all = mask_of("ffffffffffffffffffffffffffffffff");
    CHECK_IS(helmet_append(app, 2, 4, &all), HELMET_OTHER_BODY);
    CHECK_IS(helmet_append(app, 2, 9, &all), HELMET_OK);
    /* no Spartan pair, as with the default armour: it gets one */
    appearance(app, 1, -1, 0);
    CHECK(loadout_parse("0:9:-1", 6, w));
    CHECK_IS(loadout_apply(app, w), 1);
    CHECK_IS(helmet_append(app, 2, 9, &all), HELMET_OK);
    /* full, or not a list the validator takes */
    for (int n = 19; n <= 21; n++) {
        appearance(app, n, -1, 0);
        memcpy(before, app, sizeof app);
        CHECK_IS(loadout_apply(app, w), 0);
        CHECK(memcmp(before, app, sizeof app) == 0);
    }
}

static void test_paint(void) {
    uint8_t app[0x50], before[0x50];
    for (int n = 0; n <= 21; n++) {
        appearance(app, n, 0, 1);
        for (int i = 0; i < n && i < 20; i++)
            if (app[HELMET_PAIR_DEFINITION(i)] >= PAINT_DEFINITION) app[HELMET_PAIR_DEFINITION(i)] = 1;
        memcpy(before, app, sizeof app);
        CHECK_IS(paint_read(app), -1);
        CHECK_IS(paint_append(app, 0x123456), n <= 16);
        CHECK_IS(paint_read(app), n <= 16 ? 0x123456 : -1);
        CHECK_IS(app[HELMET_PAIR_COUNT], n + (n <= 16 ? 3 : 0));
        if (n > 16) CHECK(memcmp(before, app, sizeof app) == 0);
        for (int i = 0; i < app[HELMET_PAIR_COUNT] && i < 19; i++) CHECK(app[HELMET_PAIR_SELECTION(i)] < 128);
        if (n <= 16) CHECK(!paint_append(app, 1)); /* one there already */
    }
    appearance(app, 1, 0, 1);
    memcpy(before, app, sizeof app);
    CHECK(!paint_append(app, -1) && !paint_append(app, PAINT_MOST + 1));
    CHECK(memcmp(before, app, sizeof app) == 0);
    /* two parts, four, and one the validator would not take */
    CHECK(paint_append(app, 0));
    CHECK_IS(paint_read(app), 0);
    app[HELMET_PAIR_COUNT] = 3;
    CHECK_IS(paint_read(app), -1);
    app[HELMET_PAIR_COUNT] = 5;
    app[HELMET_PAIR_DEFINITION(4)] = PAINT_DEFINITION;
    CHECK_IS(paint_read(app), -1);
    app[HELMET_PAIR_COUNT] = 4;
    app[HELMET_PAIR_SELECTION(2)] = 200;
    CHECK_IS(paint_read(app), -1);
}

static void test_append(void) {
    helmet_mask_t all = mask_of("ffffffffffffffffffffffffffffffff"), none = {{0, 0}}, some = mask_of("6");
    uint8_t app[0x50], before[0x50];
    static const struct {
        int pairs, at, body, donor;
        helmet_why_t want;
    } rows[] = {
        {0, -1, 0, 3, HELMET_NO_BODY},          {1, 0, 1, 3, HELMET_OK},
        {1, -1, 0, 3, HELMET_NO_BODY},          {18, 0, 1, 3, HELMET_OK},
        {18, 17, 1, 3, HELMET_OK},              {19, 0, 1, 3, HELMET_PAIRS_FULL},
        {20, 0, 1, 3, HELMET_BAD_PAIRS},        {255, 0, 1, 3, HELMET_BAD_PAIRS},
        {1, 0, 3, 3, HELMET_SAME_SET},          {1, 0, 1, -1, HELMET_NOTHING},
        {1, 0, 1, 128, HELMET_DONOR_NOT_ALLOWED}, {1, 0, 200, 3, HELMET_BODY_NOT_ALLOWED},
        {1, 0, 0, 127, HELMET_OK},
    };
    for (int i = 0; i < (int)(sizeof rows / sizeof rows[0]); i++) {
        appearance(app, rows[i].pairs, rows[i].at, rows[i].body);
        memcpy(before, app, sizeof app);
        CHECK_IS(helmet_append(app, rows[i].donor, rows[i].body, &all), rows[i].want);
        if (rows[i].want == HELMET_OK) {
            int n = rows[i].pairs, body, donor;
            CHECK_IS(app[HELMET_PAIR_COUNT], n + 1);
            CHECK(app[HELMET_PAIR_COUNT] <= 19);
            CHECK_IS(helmet_pairs(app, &body, &donor), 2);
            CHECK(body == rows[i].body && donor == rows[i].donor);
            /* only the new pair and the count changed */
            before[HELMET_PAIR_COUNT] = app[HELMET_PAIR_COUNT];
            before[HELMET_PAIR_DEFINITION(n)] = 0;
            before[HELMET_PAIR_SELECTION(n)] = (uint8_t)donor;
        }
        CHECK(memcmp(before, app, sizeof app) == 0);
        /* the same appearance under an empty mask is never touched */
        appearance(app, rows[i].pairs, rows[i].at, rows[i].body);
        memcpy(before, app, sizeof app);
        CHECK(helmet_append(app, rows[i].donor, rows[i].body, &none) != HELMET_OK);
        CHECK(memcmp(before, app, sizeof app) == 0);
    }
    appearance(app, 1, 0, 1);
    memcpy(before, app, sizeof app);
    CHECK_IS(helmet_append(app, 3, 1, &some), HELMET_DONOR_NOT_ALLOWED);
    /* another body than the donor was chosen for, the donor's own set too */
    CHECK_IS(helmet_append(app, 2, 4, &all), HELMET_OTHER_BODY);
    CHECK_IS(helmet_append(app, 2, -1, &all), HELMET_OTHER_BODY);
    CHECK_IS(helmet_append(app, 1, 2, &all), HELMET_OTHER_BODY);
    CHECK(memcmp(before, app, sizeof app) == 0);
    CHECK_IS(helmet_append(app, 2, 1, &some), HELMET_OK);
    CHECK_IS(helmet_append(app, 1, 1, &some), HELMET_TWO_ALREADY);
}

static void test_wanted(void) {
    helmet_mask_t all = mask_of("ffffffffffffffffffffffffffffffff"), none = {{0, 0}}, some = mask_of("6");
    uint8_t app[0x50];
    int body, donor;
    appearance(app, 0, -1, 0);
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_NOTHING);
    CHECK(body == -1 && donor == -1);
    appearance(app, 1, 0, 1);
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_NOTHING);
    CHECK(body == 1 && donor == -1);
    appearance(app, 18, 4, 1);
    CHECK_IS(helmet_append(app, 2, 1, &all), HELMET_OK);
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_OK);
    CHECK(body == 1 && donor == 2);
    CHECK_IS(helmet_wanted(app, &some, 0, &body, &donor), HELMET_OK);
    CHECK_IS(helmet_wanted(app, &all, 1, &body, &donor), HELMET_TEAM_GAME);
    CHECK_IS(helmet_wanted(app, &none, 0, &body, &donor), HELMET_BODY_NOT_ALLOWED);
    app[HELMET_PAIR_SELECTION(18)] = 3;
    CHECK_IS(helmet_wanted(app, &some, 0, &body, &donor), HELMET_DONOR_NOT_ALLOWED);
    app[HELMET_PAIR_SELECTION(18)] = 255;
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_DONOR_NOT_ALLOWED);
    app[HELMET_PAIR_SELECTION(18)] = 1;
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_SAME_SET);
    app[HELMET_PAIR_COUNT] = 20;
    CHECK_IS(helmet_wanted(app, &all, 0, &body, &donor), HELMET_BAD_PAIRS);
    CHECK(body == -1 && donor == -1);
    for (int i = 0; i < HELMET_WHY_COUNT; i++) CHECK(helmet_why_text(i) != NULL && helmet_why_text(i)[0]);
    CHECK(!strcmp(helmet_why_text(-1), "unknown") && !strcmp(helmet_why_text(HELMET_WHY_COUNT), "unknown"));
}

/* --------------------------------------------------------- made-up tags */

enum { BANK = 3, ARENA = 0x10000 };
enum { S_BODY = 0x100, S_HEAD, S_ARMS, S_DEFAULT, S_VARIANT = 0x200, S_AREA = 0x300 };
enum { T_GLOBALS = 10, T_SPARTAN, T_MODEL, T_WEAPON, T_COUNT };
/* The selections: 0-2 name variants, 3 and 4 a helmet each, 5 a variant the
   model lacks, 6 a helmet selection that changes nothing. */
enum { SELECTIONS = 7 };

static uint8_t *arena;
static uint32_t arena_used;
static uint8_t *bases[16];
static struct {
    uint32_t globals, spartan, model, helmets, bits[3], definitions, selections, variants, variant_regions[3],
        variant_permutations[3], regions, body_permutations, head_permutations;
} at;
static uint32_t tag_address[T_COUNT];

static uint32_t space(size_t size) {
    uint32_t offset = arena_used;
    arena_used += (uint32_t)(size + 15) & ~15u;
    if (arena_used > ARENA) abort();
    return offset;
}
static void put(uint32_t offset, uint32_t value) {
    memcpy(arena + offset, &value, 4);
}
/* A block: its count and its address. */
static void block(uint32_t offset, uint32_t count, uint32_t elements) {
    put(offset, count);
    put(offset + 4, (uint32_t)BANK << 28 | elements / 4);
}

static void build_tags(void) {
    if (!arena) arena = VirtualAlloc(NULL, ARENA, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    memset(arena, 0, ARENA);
    arena_used = 16;
    memset(bases, 0, sizeof bases);
    bases[BANK] = arena - ((uint64_t)BANK << 28) * 4;

    at.globals = space(0x100);
    at.helmets = space(3 * 16);
    block(at.globals + 0x20, 3, at.helmets);
    for (int i = 1; i < 3; i++) {
        at.bits[i] = space(3 * 12);
        block(at.helmets + 16 * i + 4, 1, at.bits[i]);
        put(at.bits[i], S_HEAD);
        put(at.bits[i] + 4, S_AREA + i);
    }
    at.definitions = space(18 * 28);
    block(at.globals + 0xc8, 18, at.definitions);
    for (int i = 0; i < 18; i++) put(at.definitions + 28 * i + 0xc, i ? T_WEAPON : T_SPARTAN);
    at.selections = space(SELECTIONS * 12);
    block(at.definitions + 0x10, SELECTIONS, at.selections);
    for (int i = 0; i < SELECTIONS; i++) {
        uint32_t s = at.selections + 12 * i;
        put(s, S_VARIANT + i);
        memset(arena + s + 5, 0xff, 7);
        if (i == 3 || i == 4 || i == 6) {
            arena[s + 4] = 1;
            arena[s + 5] = (uint8_t)(i == 6 ? 0 : i - 2);
        }
    }

    at.spartan = space(0x60);
    put(at.spartan + 0x4c, T_MODEL);
    at.model = space(0x120);
    at.variants = space(3 * 0x60);
    block(at.model + 0x6c, 3, at.variants);
    for (int i = 0; i < 3; i++) {
        uint32_t v = at.variants + 0x60 * i;
        put(v, S_VARIANT + i);
        at.variant_regions[i] = space(2 * 0x14);
        block(v + 0x44, 2, at.variant_regions[i]);
        for (int j = 0; j < 2; j++) {
            uint32_t p = space(2 * 0x18);
            put(at.variant_regions[i] + 0x14 * j, S_BODY + j);
            block(at.variant_regions[i] + 0x14 * j + 8, 2, p);
            put(p, S_VARIANT + i);
            put(p + 0x18, S_DEFAULT);
            at.variant_permutations[i] = p; /* the head's */
        }
    }
    at.regions = space(2 * 0x14);
    block(at.model + 0x10c, 2, at.regions);
    at.body_permutations = space(8 * 8);
    at.head_permutations = space(8 * 8);
    for (int j = 0; j < 2; j++) {
        uint32_t p = j ? at.head_permutations : at.body_permutations;
        put(at.regions + 0x14 * j, S_BODY + j);
        block(at.regions + 0x14 * j + 8, 5, p);
        for (int i = 0; i < 3; i++) put(p + 8 * i, S_VARIANT + i);
        for (int i = 1; i < 3; i++) put(p + 8 * (2 + i), S_AREA + i);
    }
    uint32_t weapon = space(0x60);
    tag_address[T_GLOBALS] = at.globals;
    tag_address[T_SPARTAN] = at.spartan;
    tag_address[T_MODEL] = at.model;
    tag_address[T_WEAPON] = weapon;
}

/* Stand-ins for the simulation's functions, as they were read. */
static int no_globals, tag_calls, set_calls;
static const uint8_t *__fastcall fake_tag(uint64_t unused, uint32_t index) {
    (void)unused;
    tag_calls++;
    return index < T_COUNT && tag_address[index] ? arena + tag_address[index] : NULL;
}
static const uint8_t *__fastcall fake_globals(void) {
    return no_globals ? NULL : arena + at.globals;
}
static const uint8_t *__fastcall fake_pick(const uint8_t *app, uint32_t definition, uint8_t *found) {
    if (found) *found = 0;
    for (int i = 0; i < 18; i++) {
        uint32_t d = at.definitions + 28 * i;
        if (helmet_u32(arena + d + 0xc) != definition) continue;
        for (int k = 0; k < app[0x2d]; k++) {
            if (app[5 + 2 * k] != i) continue;
            if (app[6 + 2 * k] >= (int)helmet_u32(arena + d + 0x10)) return NULL;
            return arena + at.selections + 12 * app[6 + 2 * k];
        }
        return NULL;
    }
    return NULL;
}
static int setter_refuses;
static void __fastcall fake_set_region(const uint32_t *pair, uint8_t *placement) {
    set_calls++;
    if (setter_refuses) return;
    uint32_t n = helmet_u32(placement + 0xa8), i = 0;
    while (i < n && helmet_u32(placement + 0xac + 8 * i) != pair[0]) i++;
    if (i == n) {
        n++;
        memcpy(placement + 0xa8, &n, 4);
    }
    memcpy(placement + 0xac + 8 * i, pair, 8);
}
static const helmet_engine_t engine = {fake_globals, fake_pick, fake_tag, fake_set_region, bases};

static uint8_t placement[0x400];
static void new_placement(void) {
    memset(placement, 0, sizeof placement);
    placement[0] = T_SPARTAN;
}
static uint32_t worn_head(void) {
    uint32_t n = helmet_u32(placement + 0xa8);
    for (uint32_t i = 0; i < n && i < 64; i++)
        if (helmet_u32(placement + 0xac + 8 * i) == S_HEAD) return helmet_u32(placement + 0xb0 + 8 * i);
    return 0;
}
static helmet_why_t wear(int body, int donor) {
    uint8_t app[0x50];
    appearance(app, 2, 0, body);
    app[HELMET_PAIR_DEFINITION(1)] = 0;
    app[HELMET_PAIR_SELECTION(1)] = (uint8_t)donor;
    set_calls = 0;
    return helmet_wear(&engine, T_SPARTAN, app, 0, body, donor, placement);
}
/* What must refuse without touching the placement. */
#define REFUSES(why, body, donor)                                                                                      \
    do {                                                                                                               \
        uint8_t kept[sizeof placement];                                                                                \
        new_placement();                                                                                               \
        memcpy(kept, placement, sizeof kept);                                                                          \
        CHECK_IS(wear(body, donor), why);                                                                              \
        CHECK_IS(set_calls, 0);                                                                                        \
        CHECK(memcmp(kept, placement, sizeof kept) == 0);                                                              \
        build_tags();                                                                                                  \
    } while (0)

static void test_wear(void) {
    build_tags();
    new_placement();
    CHECK_IS(wear(1, 2), HELMET_OK);
    CHECK_IS(worn_head(), S_VARIANT + 2);
    /* per-area donors, over the override of the first */
    CHECK_IS(wear(1, 3), HELMET_OK);
    CHECK_IS(worn_head(), S_AREA + 1);
    CHECK_IS(wear(3, 4), HELMET_OK);
    CHECK_IS(worn_head(), S_AREA + 2);
    CHECK_IS(wear(3, 1), HELMET_OK);
    CHECK_IS(worn_head(), S_VARIANT + 1);
    CHECK_IS(helmet_u32(placement + 0xa8), 1);

    /* An entry left out for this kind of appearance does not count. */
    arena[at.bits[1] + 8] = 2;
    REFUSES(HELMET_NO_VARIANT, 1, 3);
    arena[at.bits[1] + 8] = 1;
    new_placement();
    CHECK_IS(wear(1, 3), HELMET_OK);
    build_tags();

    /* not a donor */
    REFUSES(HELMET_NO_VARIANT, 1, 5);
    REFUSES(HELMET_NO_VARIANT, 1, 6);
    REFUSES(HELMET_UNKNOWN_SELECTION, 1, SELECTIONS);
    REFUSES(HELMET_UNKNOWN_SELECTION, SELECTIONS, 1);
    REFUSES(HELMET_UNKNOWN_SELECTION, 1, 127);
    uint8_t app[0x50];
    appearance(app, 1, 0, 1);
    new_placement();
    CHECK_IS(helmet_wear(&engine, T_WEAPON, app, 0, 1, 2, placement), HELMET_NOT_SPARTAN);
    CHECK_IS(helmet_wear(&engine, T_SPARTAN, app, 1, 1, 3, placement), HELMET_BAD_AREAS); /* not body type 0 */
    CHECK_IS(helmet_u32(placement + 0xa8), 0);

    /* the placement's list */
    static const uint32_t counts[] = {65, 0x80000000u, 0xffffffffu, 64};
    for (int i = 0; i < 4; i++) {
        new_placement();
        memcpy(placement + 0xa8, &counts[i], 4);
        CHECK_IS(wear(1, 2), HELMET_BAD_PLACEMENT);
        CHECK_IS(set_calls, 0);
    }
    uint32_t head = S_HEAD;
    memcpy(placement + 0xac + 8 * 63, &head, 4); /* full, but the head is in it */
    CHECK_IS(wear(1, 2), HELMET_OK);
    CHECK_IS(worn_head(), S_VARIANT + 2);
    setter_refuses = 1;
    new_placement();
    CHECK_IS(wear(1, 2), HELMET_NOT_TAKEN);
    setter_refuses = 0;
}

static void test_broken_tags(void) {
    build_tags();
    no_globals = 1;
    REFUSES(HELMET_NO_GLOBALS, 1, 2);
    no_globals = 0;

    /* Every block the walk reads: a count of 0, one past its limit, a
       negative one; an address of 0, of a bank that is not there, and of
       memory that is not there in a bank that is. */
    static const uint32_t bad_counts[] = {0, 97, 129, 0x7fffffff, 0x80000000u, 0xffffffffu};
    static const uint32_t bad_addresses[] = {0, 0xffffffffu, 5u << 28 | 4, (uint32_t)BANK << 28 | 0x0fffff00u};
    for (int donor = 2; donor <= 3; donor++) {
        const uint32_t blocks[] = {
            at.globals + 0x20,
            at.globals + 0xc8,
            at.definitions + 0x10,
            at.model + 0x10c,
            at.regions + 0x14 + 8,
            donor == 2 ? at.model + 0x6c : at.globals + 0x20,
            donor == 2 ? at.variants + 0x60 * 2 + 0x44 : at.globals + 0x20,
            donor == 2 ? at.variant_regions[2] + 0x14 + 8 : at.globals + 0x20,
        };
        for (int b = 0; b < 8; b++) {
            for (int i = 0; i < 6; i++) {
                if (b == 2 && bad_counts[i] == 97) continue; /* 128 selections are allowed */
                put(blocks[b], bad_counts[i]);
                new_placement();
                CHECK(wear(1, donor) != HELMET_OK);
                CHECK(set_calls == 0 && helmet_u32(placement + 0xa8) == 0);
                build_tags();
            }
            for (int i = 0; i < 4; i++) {
                put(blocks[b] + 4, bad_addresses[i]);
                new_placement();
                CHECK(wear(1, donor) != HELMET_OK);
                CHECK(set_calls == 0 && helmet_u32(placement + 0xa8) == 0);
                build_tags();
            }
        }
        for (int i = 1; i < 6; i++) { /* a helmet without entries is normal */
            put(at.helmets + 16 + 4, bad_counts[i]);
            REFUSES(HELMET_BAD_AREAS, 1, donor);
        }
        for (int i = 0; i < 4; i++) {
            put(at.helmets + 16 + 8, bad_addresses[i]);
            REFUSES(HELMET_BAD_AREAS, 1, donor);
        }
    }

    arena[at.selections + 12 * 3 + 5] = 3; /* no such helmet */
    REFUSES(HELMET_BAD_AREAS, 1, 3);
    arena[at.selections + 12 * 3 + 5] = 0xff;
    REFUSES(HELMET_BAD_AREAS, 1, 3);
    arena[at.selections + 12 * 3 + 4] = 3; /* a flag the simulation refuses too */
    REFUSES(HELMET_BAD_AREAS, 1, 3);
    put(at.bits[2], S_ARMS); /* the helmets change two regions */
    REFUSES(HELMET_NO_HEAD, 1, 2);
    put(at.bits[2], 0);
    REFUSES(HELMET_NO_HEAD, 1, 2);
    put(at.helmets + 16 + 4, 0);
    put(at.helmets + 32 + 4, 0);
    REFUSES(HELMET_NO_HEAD, 1, 2);
    put(at.bits[1] + 4, 0xffffffffu); /* -1 would take the region away */
    REFUSES(HELMET_NO_VARIANT, 1, 3);
    put(at.variant_permutations[2], 0xffffffffu);
    REFUSES(HELMET_NO_VARIANT, 1, 2);
    put(at.head_permutations + 8 * 2, S_DEFAULT); /* the model lost it */
    REFUSES(HELMET_NO_VARIANT, 1, 2);
    put(at.regions + 0x14, S_ARMS);
    REFUSES(HELMET_NO_VARIANT, 1, 2);
    put(at.spartan + 0x4c, 0xffffffffu);
    REFUSES(HELMET_BAD_MODEL, 1, 2);
    put(at.spartan + 0x4c, 5);
    REFUSES(HELMET_BAD_MODEL, 1, 2);
    bases[BANK] = NULL;
    REFUSES(HELMET_BAD_GLOBALS, 1, 2);
}

/* ------------------------------------------------------------------ code */

/* `mov [rsp+18h], rbx` or `[rsp+8]`, then lea rax, [rcx+rdx]; ret. The bytes
   after the first instruction are the test's own, so the shipped word is read
   from here. */
static uint8_t *code_page;
/* A variant with no selection of its own, by its place in the model. */
static helmet_spares_t spares;
static const uint8_t *__fastcall spare_pick(const uint8_t *app, uint32_t definition, uint8_t *found) {
    const uint8_t *entry = fake_pick(app, definition, found);
    return entry ? entry : helmet_spare(&engine, &spares, app, definition);
}
static void test_spare(void) {
    helmet_engine_t hooked = engine;
    uint8_t app[0x50];
    const uint8_t *entry;
    hooked.pick = spare_pick;
    build_tags();
    CHECK_IS(HELMET_SPARE_CODE(0), 127);
    for (int i = 0; i < 3; i++) {
        appearance(app, 4, 2, HELMET_SPARE_CODE(i));
        entry = spare_pick(app, T_SPARTAN, NULL);
        CHECK(entry && helmet_u32(entry) == (uint32_t)S_VARIANT + i);
        static const uint8_t none[8] = {0};
        CHECK(entry && !memcmp(entry + 4, none, 8));
        CHECK(entry == spare_pick(app, T_SPARTAN, NULL));
        CHECK(!spare_pick(app, T_WEAPON, NULL)); /* another object's */
    }
    /* past the model's variants; the first number the list does not have; past the validator */
    static const int not_spare[] = {HELMET_SPARE_CODE(3), SELECTIONS, 128, 255};
    for (int i = 0; i < 4; i++) {
        appearance(app, 1, 0, not_spare[i]);
        CHECK(!spare_pick(app, T_SPARTAN, NULL));
    }
    appearance(app, 1, 0, 2); /* a listed one is the list's */
    CHECK(spare_pick(app, T_SPARTAN, NULL) == arena + at.selections + 24);
    /* only the object's first pair counts */
    appearance(app, 2, 0, 90);
    app[HELMET_PAIR_DEFINITION(1)] = 0;
    app[HELMET_PAIR_SELECTION(1)] = 127;
    CHECK(!spare_pick(app, T_SPARTAN, NULL));
    /* broken input */
    static const int counts[] = {0, 20, 255};
    for (int i = 0; i < 3; i++) {
        appearance(app, 1, 0, 127);
        app[HELMET_PAIR_COUNT] = (uint8_t)counts[i];
        CHECK(!helmet_spare(&engine, &spares, app, T_SPARTAN));
    }
    appearance(app, 1, 0, 127);
    app[HELMET_PAIR_DEFINITION(0)] = 19;
    CHECK(!helmet_spare(&engine, &spares, app, T_SPARTAN));
    app[HELMET_PAIR_DEFINITION(0)] = 0;
    no_globals = 1;
    CHECK(!helmet_spare(&engine, &spares, app, T_SPARTAN));
    no_globals = 0;
    const uint32_t broken[][2] = {{at.spartan + 0x4c, 0xffffffffu}, {at.model + 0x6c, 0}, {at.model + 0x6c, 0xffffffffu},
                                  {at.model + 0x70, 0xfffffff0u},   {at.variants, 0},     {at.variants, 0xffffffffu}};
    for (int i = 0; i < 6; i++) {
        put(broken[i][0], broken[i][1]);
        CHECK(!helmet_spare(&engine, &spares, app, T_SPARTAN));
        build_tags();
    }
    CHECK(helmet_spare(&engine, &spares, app, T_SPARTAN) != NULL);

    /* a helmet on a body with no number, and the other way round */
    static const int pairs[][3] = {{127, 2, S_VARIANT + 2}, {127, 3, S_AREA + 1}, {1, 125, S_VARIANT + 2}, {127, 126, S_VARIANT + 1}};
    for (int i = 0; i < 4; i++) {
        appearance(app, 2, 0, pairs[i][0]);
        app[HELMET_PAIR_DEFINITION(1)] = 0;
        app[HELMET_PAIR_SELECTION(1)] = (uint8_t)pairs[i][1];
        new_placement();
        CHECK_IS(helmet_wear(&hooked, T_SPARTAN, app, 0, pairs[i][0], pairs[i][1], placement), HELMET_OK);
        CHECK_IS(worn_head(), pairs[i][2]);
        new_placement();
        CHECK_IS(helmet_wear(&engine, T_SPARTAN, app, 0, pairs[i][0], pairs[i][1], placement), HELMET_UNKNOWN_SELECTION);
        CHECK_IS(worn_head(), 0);
    }
}

static int hook_calls;
typedef uint64_t(__fastcall *two_fn)(uint64_t a, uint64_t b);
static two_fn originals[3];
static uint64_t __fastcall hook_one(uint64_t a, uint64_t b) {
    hook_calls++;
    return originals[0](a, b) + 1000;
}
static uint64_t __fastcall hook_two(uint64_t a, uint64_t b) {
    hook_calls++;
    return originals[1](a, b) + 2000;
}
static uint64_t __fastcall hook_three(uint64_t a, uint64_t b) {
    hook_calls++;
    return originals[2](a, b) + 3000;
}

static int fail_at, swaps;
static int counting_swap(uint8_t *site, uint64_t expect, uint64_t want) {
    return fail_at >> swaps++ & 1 ? 0 : helmet_swap_code(site, expect, want);
}

static void test_code(void) {
    uint8_t p[32];
    helmet_encode_stub(p, (const void *)(uintptr_t)0x1122334455667788ull);
    CHECK(memcmp(p, "\x48\xb8\x88\x77\x66\x55\x44\x33\x22\x11\xff\xe0", 12) == 0);
    helmet_encode_trampoline(p, HELMET_DRESS_SHIPPED, (const uint8_t *)(uintptr_t)0x1000, 5);
    CHECK(memcmp(p, "\x48\x89\x5c\x24\x18\xff\x25\0\0\0\0\x05\x10\0\0\0\0\0\0", 19) == 0);
    helmet_encode_trampoline(p, HELMET_PICK_SHIPPED, (const uint8_t *)(uintptr_t)0x1000, 6);
    CHECK(memcmp(p, "\x41\x54\x41\x55\x41\x57\xff\x25\0\0\0\0\x06\x10\0\0\0\0\0\0", HELMET_TRAMPOLINE_SIZE(6)) == 0);

    uint64_t patched = 0;
    const uint8_t *site = (const uint8_t *)(uintptr_t)0x7ff000001000ull;
    CHECK(helmet_encode_jump(HELMET_BUILD_SHIPPED, site, site - 0x1000, &patched));
    CHECK(patched == 0x575655ffffeffbe9ull);
    CHECK(helmet_encode_jump(HELMET_BUILD_SHIPPED, site, site + 5 + 0x7fffffffll, &patched));
    CHECK(!helmet_encode_jump(HELMET_BUILD_SHIPPED, site, site + 5 + 0x80000000ll, &patched));
    CHECK(helmet_encode_jump(HELMET_BUILD_SHIPPED, site, site + 5 - 0x80000000ll, &patched));
    CHECK(!helmet_encode_jump(HELMET_BUILD_SHIPPED, site, site + 4 - 0x80000000ll, &patched));
    CHECK(!helmet_encode_jump(HELMET_BUILD_SHIPPED, site + 4, site, &patched));

    uint8_t lea[] = {0x90, 0x48, 0x8d, 0x05, 0xd5, 0x1f, 0x8a, 0x02, 0x48, 0x8b, 0x05, 0, 0, 0, 0};
    CHECK_IS(helmet_lea_target(lea, 1), 8 + 0x28a1fd5);
    CHECK_IS(helmet_lea_target(lea, 8), 0); /* a load, not a lea */

    /* dress's call: of pick, of the armour hook's stub when it is ours, of
       nothing else */
    uint8_t *image = VirtualAlloc(NULL, HELMET_RVA_PICK, MEM_RESERVE, PAGE_NOACCESS);
    CHECK(VirtualAlloc(image + HELMET_RVA_PICK_OPERAND, 4, MEM_COMMIT, PAGE_READWRITE) != NULL);
    int32_t to = (int32_t)(HELMET_RVA_PICK - HELMET_RVA_PICK_OPERAND - 4);
    CHECK_IS(to, 0x192270);
    memcpy(image + HELMET_RVA_PICK_OPERAND, &to, 4);
    CHECK(helmet_pick_call_ok(image, NULL) && helmet_pick_call_ok(image, image - 0x1000));
    to = -0x1000 - (int32_t)(HELMET_RVA_PICK_OPERAND + 4);
    memcpy(image + HELMET_RVA_PICK_OPERAND, &to, 4);
    CHECK(!helmet_pick_call_ok(image, NULL) && !helmet_pick_call_ok(image, image - 0x0ff0));
    CHECK(helmet_pick_call_ok(image, image - 0x1000));
    VirtualFree(image, 0, MEM_RELEASE);

    /* Three functions, their stubs and trampolines, hooked and called. */
    code_page = VirtualAlloc(NULL, 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    static const uint8_t body[] = {0x48, 0x89, 0x5c, 0x24, 0x18, 0x48, 0x8d, 0x04, 0x11, 0xc3};
    /* The third opens as pick does: push r12; push r13; push r15. */
    static const uint8_t pushes[] = {0x41, 0x54, 0x41, 0x55, 0x41, 0x57, 0x48, 0x8d, 0x04, 0x11,
                                     0x41, 0x5f, 0x41, 0x5d, 0x41, 0x5c, 0xc3};
    helmet_site_t sites[HELMET_SITES];
    uint8_t shipped[HELMET_SITES][16];
    for (int i = 0; i < HELMET_SITES; i++) {
        sites[i].site = code_page + 0x1000 + 64 * i;
        memcpy(sites[i].site, i == 2 ? pushes : body, i == 2 ? sizeof pushes : sizeof body);
        if (i == 1) sites[i].site[4] = 0x08;
        memcpy(shipped[i], sites[i].site, 16);
        memcpy(&sites[i].shipped, shipped[i], 8);
        uint8_t *stub = code_page + 64 * i;
        helmet_encode_stub(stub, i == 2 ? (const void *)hook_three : i ? (const void *)hook_two : (const void *)hook_one);
        helmet_encode_trampoline(stub + 32, sites[i].shipped, sites[i].site, i == 2 ? 6 : 5);
        CHECK(helmet_encode_jump(sites[i].shipped, sites[i].site, stub, &sites[i].patched));
        originals[i] = (two_fn)(void *)(stub + 32);
    }
    DWORD old;
    VirtualProtect(code_page, 0x2000, PAGE_EXECUTE_READ, &old);
    two_fn one = (two_fn)(void *)sites[0].site, two = (two_fn)(void *)sites[1].site,
           three = (two_fn)(void *)sites[2].site;
    CHECK_IS(one(2, 3), 5);

    /* the first write fails: nothing is changed */
    fail_at = 1, swaps = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_REFUSED);
    CHECK_IS(swaps, 1);
    CHECK(!memcmp(sites[0].site, shipped[0], 16) && !memcmp(sites[1].site, shipped[1], 16));
    /* the second fails: the first is put back */
    fail_at = 2, swaps = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_REFUSED);
    CHECK_IS(swaps, 3);
    CHECK(!memcmp(sites[0].site, shipped[0], 16) && !memcmp(sites[1].site, shipped[1], 16));
    CHECK(one(2, 3) == 5 && two(2, 3) == 5 && hook_calls == 0);
    /* putting it back fails too: said so, and the call still gets through */
    fail_at = 6, swaps = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_INERT);
    CHECK(!memcmp(sites[0].site, &sites[0].patched, 8) && !memcmp(sites[1].site, shipped[1], 16));
    CHECK(one(2, 3) == 1005 && two(2, 3) == 5);
    CHECK(helmet_swap_code(sites[0].site, sites[0].patched, sites[0].shipped));
    /* another word at the site is left alone */
    CHECK(!helmet_swap_code(sites[0].site, sites[0].patched, 0));
    CHECK(!memcmp(sites[0].site, shipped[0], 16));

    /* the third fails: both others are put back */
    fail_at = 4, swaps = 0, hook_calls = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_REFUSED);
    CHECK_IS(swaps, 5);
    for (int i = 0; i < HELMET_SITES; i++) CHECK(!memcmp(sites[i].site, shipped[i], 16));
    /* and one of them cannot be */
    fail_at = 4 | 8, swaps = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_INERT);
    CHECK_IS(swaps, 5);
    CHECK(one(2, 3) == 5 && two(2, 3) == 2005 && three(2, 3) == 5);
    CHECK(helmet_swap_code(sites[1].site, sites[1].patched, sites[1].shipped));

    fail_at = 0, swaps = 0, hook_calls = 0;
    CHECK_IS(helmet_swap_all(sites, counting_swap), HELMET_INSTALLED);
    CHECK_IS(swaps, 3);
    CHECK(one(2, 3) == 1005 && two(2, 3) == 2005 && three(2, 3) == 3005 && hook_calls == 3);
    CHECK(!memcmp(sites[0].site + 5, shipped[0] + 5, 11) && !memcmp(sites[1].site + 5, shipped[1] + 5, 11));
}

/* --------------------------------------------------------------- exports */

typedef void lua_State;
enum { K_NIL = 0, K_BOOL = 1, K_STR = 4, K_TAB = 5, K_INT = 13 };
static HMODULE ue4ss, registry;
static lua_State *(*fake_new)(void);
static void (*fake_free)(lua_State *);
static void (*fake_push_int)(lua_State *, long long);
static void (*fake_push_num)(lua_State *, double);
static void (*fake_push_str)(lua_State *, const char *);
static int (*fake_top)(lua_State *);
static int (*fake_kind)(lua_State *, int);
static long long (*fake_int)(lua_State *, int);
static int (*fake_bool)(lua_State *, int);
static const char *(*fake_str)(lua_State *, int, size_t *);
static void (*fake_pop)(lua_State *, int);
static void (*fake_get)(lua_State *, int, const char *, long long);

static void find(HMODULE from, const char *name, void *slot) {
    FARPROC p = GetProcAddress(from, name);
    if (!p) {
        fprintf(stderr, "FAIL no export %s\n", name);
        exit(1);
    }
    memcpy(slot, &p, sizeof p);
}

static lua_State *S;
/* Calls an export with what is on the stack; the results replace it. */
static int call(const char *name) {
    int (*fn)(void *);
    find(registry, name, &fn);
    int arguments = fake_top(S), results = fn(S);
    CHECK(fake_top(S) == results || fake_top(S) == arguments + results);
    return results;
}
static void clear(void) {
    fake_pop(S, fake_top(S));
}
static int answers(const char *name, int want, const char *why);
static int set_loadout(const char *text, int want, const char *why) {
    fake_push_str(S, text);
    return answers("mjolnir_loadout_set", want, why);
}
static int answers(const char *name, int want, const char *why) {
    int ok = call(name) == 2 && fake_kind(S, -2) == K_BOOL && fake_bool(S, -2) == want && fake_kind(S, -1) == K_STR &&
             strstr(fake_str(S, -1, NULL), why) != NULL;
    if (!ok) fprintf(stderr, "%s answered \"%s\"\n", name, fake_kind(S, -1) == K_STR ? fake_str(S, -1, NULL) : "?");
    clear();
    return ok;
}
static int set_paint(int color, int body, int want, const char *why) {
    fake_push_int(S, color);
    fake_push_int(S, body);
    return answers("mjolnir_paint_set", want, why);
}
/* -1 for nil */
static int paint_of(int player) {
    fake_push_int(S, player);
    int n = call("mjolnir_paint_get"), color = n == 1 && fake_kind(S, -1) == K_INT ? (int)fake_int(S, -1) : -1;
    CHECK(n == 1 && (color >= 0 || fake_kind(S, -1) == K_NIL));
    clear();
    return color;
}
static int set_allowed(const char *hex, int want) {
    fake_push_str(S, hex);
    return answers("mjolnir_helmet_allowed", want, want ? "ok" : "hex");
}
static int set_donor(int donor, int body, int want, const char *why) {
    fake_push_int(S, donor);
    fake_push_int(S, body);
    return answers("mjolnir_helmet_set", want, why);
}
static int set_match(int on, int want, const char *why) {
    if (on) fake_push_int(S, 1); /* true for Lua; without an argument it is false */
    return answers("mjolnir_helmet_match", want, why);
}
static long long state_number(const char *key) {
    CHECK_IS(call("mjolnir_helmet_state"), 1);
    CHECK_IS(fake_kind(S, -1), K_TAB);
    fake_get(S, -1, key, 0);
    long long value = fake_kind(S, -1) == K_INT ? fake_int(S, -1) : fake_kind(S, -1) == K_BOOL ? fake_bool(S, -1) : -99;
    clear();
    return value;
}
static int state_text(const char *key, const char *want) {
    char text[200] = "";
    call("mjolnir_helmet_state");
    fake_get(S, -1, key, 0);
    if (fake_kind(S, -1) == K_STR) strcpy_s(text, sizeof text, fake_str(S, -1, NULL));
    clear();
    if (!strstr(text, want)) fprintf(stderr, "%s is \"%s\"\n", key, text);
    return strstr(text, want) != NULL;
}
/* body << 16 | donor << 8 | worn, 0xff for nil; -1 for a single nil */
static int seen_player(int player) {
    fake_push_int(S, player);
    int n = call("mjolnir_helmet_get"), value = -1;
    if (n == 3)
        value = (fake_kind(S, -3) == K_INT ? (int)fake_int(S, -3) : 0xff) << 16 |
                (fake_kind(S, -2) == K_INT ? (int)fake_int(S, -2) : 0xff) << 8 | fake_bool(S, -1);
    else
        CHECK(n == 1 && fake_kind(S, -1) == K_NIL);
    clear();
    return value;
}

/* The simulation's globals the hooked functions read. */
static uint8_t *sim;
static uint8_t tag_instances[T_COUNT][48], game_globals[0x300], thread_block[0x100], thread_state[0x9000];
static uint8_t tag_table[0x60];
static uint8_t *thread_slots[1];

static void place(uint32_t rva, const void *data, size_t size) {
    DWORD old;
    CHECK(VirtualProtect(sim + rva, size, PAGE_READWRITE, &old));
    memcpy(sim + rva, data, size);
    VirtualProtect(sim + rva, size, old, &old);
}
static void prepare_simulation(void) {
    void *p = (void *)memset;
    place(0x7884c0, &p, 8); /* the import the builder clears its output with */
    build_tags();
    place(HELMET_RVA_TAG_BASES, bases, sizeof bases);
    for (int i = T_GLOBALS; i < T_COUNT; i++) {
        uint32_t address = (uint32_t)BANK << 28 | tag_address[i] / 4;
        memcpy(tag_instances[i] + 0x1c, &address, 4);
    }
    p = tag_instances;
    memcpy(tag_table + 0x50, &p, 8);
    p = tag_table;
    place(0x17c1250, &p, 8);
    int two = 2, globals = T_GLOBALS;
    place(0x1311a14, &two, 4);
    memcpy(game_globals + 0x220, &globals, 4);
    p = game_globals;
    place(0x1093fd8, &p, 8);
    thread_block[0x14] = 1;
    p = thread_state;
    memcpy(thread_block + 0x38, &p, 8);
    thread_slots[0] = thread_block;
}

/* The simulation's profile of a local user: what the builder copies. */
static void profile_of(int slot, int pairs, int body) {
    uint8_t app[0x50];
    uint32_t at_slot = 0x16b34a8 + 0x180 * slot;
    appearance(app, pairs, 0, body);
    place(at_slot + 0xa6, app + 5, 40);
    place(at_slot + 0xce, app + 0x2d, 1);
}
static void profile(int pairs, int body) {
    profile_of(0, pairs, body);
}
/* In the simulation's own thread block, which its code looks things up in. */
static void build_of(int slot, uint8_t config[0xa8]) {
    uint64_t(__fastcall * fn)(int, void *, uint8_t *);
    void *p = sim + HELMET_RVA_BUILD;
    memcpy(&fn, &p, 8);
    unsigned long long kept = __readgsqword(0x58);
    __writegsqword(0x58, (unsigned long long)(uintptr_t)thread_slots);
    fn(slot, NULL, config);
    __writegsqword(0x58, kept);
}
static void build(uint8_t config[0xa8]) {
    build_of(0, config);
}
static void dress(int player, const uint8_t *app) {
    void(__fastcall * fn)(int, uint32_t, const uint8_t *, int, uint8_t *);
    void *p = sim + HELMET_RVA_DRESS;
    memcpy(&fn, &p, 8);
    new_placement();
    unsigned long long kept = __readgsqword(0x58);
    __writegsqword(0x58, (unsigned long long)(uintptr_t)thread_slots);
    fn(player, T_SPARTAN, app, 0, placement);
    __writegsqword(0x58, kept);
}

static int valid(const uint8_t *app) {
    uint8_t(__fastcall * fn)(const uint8_t *);
    void *p = sim + 0x31d230;
    memcpy(&fn, &p, 8);
    return fn(app);
}

static void test_real_code(int armor_first) {
    uint8_t stock[0xa8], config[0xa8], stock_placement[2][sizeof placement];
    const uint8_t *app = config + HELMET_CONFIG_APPEARANCE;
    prepare_simulation();
    profile(18, 1);
    build(stock);
    CHECK_IS(stock[HELMET_CONFIG_APPEARANCE + HELMET_PAIR_COUNT], 18);
    memcpy(config, stock, sizeof config);
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 1); /* the simulation picked the variant */
    memcpy(stock_placement[0], placement, sizeof placement);
    profile(18, 3);
    build(config);
    dress(2, app);
    CHECK_IS(worn_head(), S_AREA + 1); /* and composed the per-area body */
    memcpy(stock_placement[1], placement, sizeof placement);
    profile(18, 1);

    if (armor_first) {
        call("mjolnir_team_armor_on");
        clear();
        call("mjolnir_team_armor_off");
        clear();
    }
    int32_t operand = (int32_t)helmet_u32(sim + HELMET_RVA_PICK_OPERAND);
    CHECK_IS(operand == 0x192270, !armor_first);
    /* a match installs the hooks by itself, for a player who mixes nothing */
    if (armor_first) CHECK(set_match(1, 1, "ok") && set_match(0, 1, "ok"));
    CHECK(answers("mjolnir_helmet_ready", 1, "ok"));
    CHECK(answers("mjolnir_helmet_ready", 1, "ok"));
    CHECK(state_text("state", "installed"));
    CHECK(sim[HELMET_RVA_DRESS] == 0xe9 && sim[HELMET_RVA_BUILD] == 0xe9 && sim[HELMET_RVA_PICK] == 0xe9);
    CHECK_IS(state_number("donor"), -1);
    CHECK_IS(state_number("allowed"), 0);

    /* inert: byte for byte what the simulation did without the hooks */
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    dress(2, app);
    CHECK(!memcmp(placement, stock_placement[0], sizeof placement));
    CHECK_IS(seen_player(2), 1 << 16 | 0xff << 8);
    CHECK_IS(state_number("builder_calls"), 1);
    CHECK_IS(state_number("dress_calls"), 1);
    CHECK_IS(state_number("slots"), 1);

    CHECK(set_donor(2, 1, 0, "donor cannot be mixed"));
    CHECK(set_allowed("7e", 1));
    CHECK(set_donor(0, 1, 0, "donor cannot be mixed"));
    CHECK(set_donor(2, 0, 0, "body cannot be mixed"));
    CHECK(set_donor(2, 2, 0, "own set"));
    CHECK(set_donor(2, 1, 1, "ok"));
    CHECK_IS(state_number("donor"), 2);
    CHECK_IS(state_number("body"), 1);
    /* outside a MJOLNIR match nothing is sent */
    CHECK_IS(state_number("match"), 0);
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    /* skins for MJOLNIR matches: nothing outside one, then in place of the
       game's own, and the simulation dresses the player in them */
    CHECK(set_loadout("0:3:1 5:2:7 6:2:1", 1, "ok"));
    CHECK_IS(state_number("loadout"), 3);
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    CHECK(set_match(1, 1, "ok"));
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 18); /* the donor was for another body */
    CHECK_IS(app[HELMET_PAIR_SELECTION(0)], 3);
    CHECK(app[HELMET_PAIR_DEFINITION(4)] == 5 && app[HELMET_PAIR_SELECTION(4)] == 2);
    CHECK(app[HELMET_PAIR_DEFINITION(5)] == 6 && app[HELMET_PAIR_SELECTION(5)] == 7);
    CHECK_IS(state_number("loadout_put"), 2);
    CHECK(valid(app));
    dress(2, app);
    CHECK_IS(worn_head(), S_AREA + 1);
    CHECK(set_loadout("0:3", 0, "not a list"));
    CHECK_IS(state_number("loadout"), 0);
    CHECK(set_loadout("0:3:1", 1, "ok") && set_loadout("", 1, "ok"));
    build(config);
    CHECK_IS(app[HELMET_PAIR_SELECTION(0)], 1);
    CHECK_IS(state_number("match"), 1);
    CHECK_IS(app[HELMET_PAIR_COUNT], 19);
    for (int i = 0; i < 5; i++) build(config); /* never accumulates */
    CHECK_IS(app[HELMET_PAIR_COUNT], 19);
    CHECK_IS(state_number("sent"), 6);
    /* The simulation's own validator takes 19 pairs, and not 20. */
    uint8_t twenty[0xa8];
    CHECK(valid(app));
    memcpy(twenty, config, sizeof twenty);
    twenty[HELMET_CONFIG_APPEARANCE + HELMET_PAIR_COUNT] = 20;
    CHECK(!valid(twenty + HELMET_CONFIG_APPEARANCE));
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 1);
    CHECK_IS(worn_head(), S_VARIANT + 2);
    CHECK_IS(seen_player(2), 1 << 16 | 2 << 8 | 1);
    CHECK_IS(state_number("applied"), 1);
    CHECK(state_text("last_dress", "ok"));
    dress(-1, app); /* no player: dressed, not remembered */
    CHECK_IS(worn_head(), S_VARIANT + 2);
    dress(0x7f0011, app);
    CHECK_IS(seen_player(17), -1);
    dress(0x7f0003, app);
    CHECK_IS(seen_player(3), 1 << 16 | 2 << 8 | 1);

    /* a second player on this machine wears what they chose */
    uint8_t guest[0xa8];
    profile_of(1, 18, 1);
    build_of(1, guest);
    CHECK_IS(guest[HELMET_CONFIG_APPEARANCE + HELMET_PAIR_COUNT], 18);
    CHECK_IS(state_number("slots"), 3);
    CHECK_IS(state_number("sent"), 6);

    /* another set put on in the game's own menu: the donor stays out, and
       is back with the set it was chosen for */
    profile(18, 5);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 18);
    CHECK(state_text("last_send", "another set"));
    profile(18, 1);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 19);

    /* back at the menu, or in the campaign */
    CHECK(set_match(0, 1, "ok"));
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    CHECK(set_match(1, 1, "ok"));

    /* per-area donor and body */
    CHECK(set_donor(4, 3, 1, "ok"));
    profile(5, 3);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 6);
    dress(2, app);
    CHECK_IS(worn_head(), S_AREA + 2);

    /* 19 of the player's own: none is added */
    CHECK(set_donor(4, 1, 1, "ok"));
    profile(19, 1);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 19);
    CHECK_IS(app[HELMET_PAIR_DEFINITION(18)], 19);
    CHECK(state_text("last_send", "19 pairs"));

    /* a team game: sent, not worn; the simulation's own hook goes in beside */
    profile(5, 1);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 6);
    call("mjolnir_team_armor_on");
    clear();
    CHECK_IS(state_number("team_game"), 1);
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 0);
    CHECK_IS(worn_head(), 0);
    CHECK_IS(seen_player(2), 1 << 16 | 4 << 8);
    call("mjolnir_team_armor_off");
    clear();
    CHECK_IS(state_number("team_game"), 0);
    dress(2, app);
    CHECK_IS(worn_head(), S_AREA + 2);
    CHECK(answers("mjolnir_helmet_ready", 1, "ok"));

    /* broken globals under the live hooks */
    put(at.globals + 0x20, 0x7fffffff);
    put(at.globals + 0x24, 0xfffffff0u);
    dress(2, app);
    CHECK_IS(worn_head(), 0);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 1);
    build_tags();

    /* A color, through the simulation's own builder and validator. */
    CHECK(set_donor(4, 1, 1, "ok"));
    CHECK(set_paint(0x1abcde, 1, 1, "ok"));
    profile(5, 1);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 9);
    CHECK_IS(state_number("paint_put"), 1);
    CHECK(valid(app));
    dress(4, app);
    CHECK_IS(paint_of(4), 0x1abcde);
    CHECK_IS(worn_head(), S_AREA + 2);
    CHECK(paint_of(5) == -1 && paint_of(16) == -1 && paint_of(-1) == -1);
    profile(16, 1); /* with the helmet, no room for it */
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 17);
    CHECK_IS(state_number("paint_put"), 0);
    dress(4, app);
    CHECK_IS(paint_of(4), -1);
    profile(15, 1);
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 19);
    CHECK(valid(app));
    CHECK(set_match(0, 1, "ok"));
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 15);
    CHECK(set_match(1, 1, "ok"));
    CHECK(set_paint(0x1abcde, 2, 1, "ok")); /* for a body not worn: not sent */
    build(config);
    CHECK_IS(state_number("paint_put"), 0);
    CHECK(set_paint(PAINT_MOST + 1, 1, 0, "not a color") && set_paint(-2, 1, 0, "not a color"));
    CHECK(set_paint(0, 128, 0, "the body is not a selection from 0 to 127"));
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 16);
    CHECK_IS(state_number("paint_put"), 0);
    CHECK(set_paint(0, 1, 1, "ok"));
    CHECK(answers("mjolnir_paint_set", 1, "ok")); /* nil: none */
    build(config);
    CHECK_IS(app[HELMET_PAIR_COUNT], 16);

    /* A variant with no selection, dressed by the simulation itself, and as
       the body and the helmet of a mix. */
    CHECK(set_allowed("8000000000000000000000000000007e", 1));
    CHECK(set_loadout("0:127:1", 1, "ok"));
    CHECK(set_donor(2, 127, 1, "ok"));
    profile(5, 1);
    build(config);
    CHECK(valid(app));
    CHECK_IS(app[HELMET_PAIR_COUNT], 6);
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 0);
    CHECK_IS(worn_head(), S_VARIANT + 2);
    CHECK_IS(seen_player(2), 127 << 16 | 2 << 8 | 1);
    CHECK(state_number("spare_picks") > 0);
    CHECK(set_loadout("", 1, "ok"));
    CHECK(set_donor(127, 1, 1, "ok"));
    build(config);
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 1);
    CHECK_IS(worn_head(), S_VARIANT + 0);
    CHECK(set_allowed("7e", 1));

    /* A refused set, and clear, leave no donor. */
    CHECK(set_donor(200, 1, 0, "donor is not a selection"));
    CHECK_IS(state_number("donor"), -1);
    CHECK_IS(state_number("body"), -1);
    CHECK(set_donor(2, 1, 1, "ok"));
    CHECK(set_donor(2, 128, 0, "body is not a selection"));
    fake_push_int(S, 2); /* no body */
    CHECK(answers("mjolnir_helmet_set", 0, "body is not a selection"));
    CHECK_IS(state_number("donor"), -1);
    fake_push_str(S, "2");
    fake_push_int(S, 1);
    CHECK(answers("mjolnir_helmet_set", 0, "donor is not a selection"));
    fake_push_num(S, 2.5);
    fake_push_int(S, 1);
    CHECK(answers("mjolnir_helmet_set", 0, "donor is not a selection"));
    CHECK(answers("mjolnir_helmet_set", 0, "donor is not a selection"));
    CHECK(set_donor(2, 1, 1, "ok"));
    CHECK(call("mjolnir_helmet_clear") == 1 && fake_bool(S, -1) == 1);
    clear();
    profile(18, 1);
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    /* a mask taken away after set */
    CHECK(set_donor(2, 1, 1, "ok"));
    CHECK(set_allowed("not hex", 0));
    build(config);
    CHECK(!memcmp(config, stock, sizeof config));
    CHECK(state_text("last_send", "body cannot be mixed"));

    /* The shipped bytes back at one site under a loaded DLL: said so, and the
       hook that is left stops acting. */
    CHECK(set_allowed("7e", 1));
    build(config);
    dress(2, app);
    CHECK_IS(worn_head(), S_VARIANT + 2);
    long long applied = state_number("applied");
    uint64_t shipped = HELMET_BUILD_SHIPPED;
    place(HELMET_RVA_BUILD, &shipped, 8);
    CHECK(answers("mjolnir_helmet_ready", 0, "no longer"));
    CHECK(state_text("state", "inert") && state_text("why", "no longer"));
    CHECK(sim[HELMET_RVA_DRESS] == 0xe9);
    dress(2, app);
    CHECK_IS(helmet_u32(placement + 0xc), S_VARIANT + 1);
    CHECK_IS(worn_head(), 0);
    CHECK_IS(state_number("applied"), applied);
    CHECK(set_donor(2, 1, 0, "no longer"));
    CHECK(answers("mjolnir_helmet_ready", 0, "no longer"));
}

static int test_exports(int argc, char **argv) {
    if (argc < 5) return 2;
    const char *mode = argv[4];
    ue4ss = LoadLibraryA(argv[3]);
    registry = LoadLibraryA(argv[2]);
    if (!ue4ss || !registry) {
        fprintf(stderr, "FAIL cannot load the DLLs (%lu)\n", GetLastError());
        return 1;
    }
    find(ue4ss, "fake_new", &fake_new);
    find(ue4ss, "fake_free", &fake_free);
    find(ue4ss, "fake_push_int", &fake_push_int);
    find(ue4ss, "fake_push_num", &fake_push_num);
    find(ue4ss, "fake_push_str", &fake_push_str);
    find(ue4ss, "fake_top", &fake_top);
    find(ue4ss, "fake_kind", &fake_kind);
    find(ue4ss, "fake_int", &fake_int);
    find(ue4ss, "fake_bool", &fake_bool);
    find(ue4ss, "fake_str", &fake_str);
    find(ue4ss, "fake_pop", &fake_pop);
    find(ue4ss, "fake_get", &fake_get);
    S = fake_new();
    CHECK(state_text("state", "waiting"));
    CHECK_IS(seen_player(0), -1);
    CHECK_IS(seen_player(-1), -1);
    CHECK_IS(seen_player(16), -1);
    CHECK(answers("mjolnir_helmet_ready", 0, "not loaded yet"));
    CHECK(set_allowed("7e", 1));
    CHECK_IS(state_number("allowed"), 6);
    CHECK(set_donor(2, 1, 0, "not loaded yet"));
    CHECK_IS(state_number("donor"), -1);
    CHECK(set_match(1, 0, "not loaded yet"));
    CHECK_IS(state_number("match"), 1);
    CHECK(set_match(0, 1, "ok"));
    CHECK_IS(state_number("match"), 0);
    CHECK(set_allowed("0", 1));
    call("mjolnir_team_armor_on"); /* a team game even when its own hook is refused */
    clear();
    CHECK_IS(state_number("team_game"), 1);
    call("mjolnir_team_armor_off");
    clear();
    CHECK_IS(state_number("team_game"), 0);
    if (strcmp(mode, "none") != 0) {
        /* Mapped with its relocations; its entry point does not run. */
        if (argc < 6) return 2;
        sim = (uint8_t *)LoadLibraryExA(argv[5], NULL, DONT_RESOLVE_DLL_REFERENCES);
        if (!sim || sim != (uint8_t *)GetModuleHandleA("HaloSimulation_tag_release.dll")) {
            fprintf(stderr, "FAIL cannot map %s\n", argv[5]);
            return 1;
        }
        uint32_t where = 1;
        if (!strcmp(mode, "wrong")) {
            CHECK(answers("mjolnir_helmet_ready", 0, "no addresses"));
            CHECK(state_text("state", "refused"));
            CHECK(answers("mjolnir_helmet_ready", 0, "no addresses"));
            CHECK(set_allowed("7e", 1));
            CHECK(set_donor(2, 1, 0, "no addresses"));
        } else if (!strcmp(mode, "changed")) {
            /* Any one byte of any checked range, or a table address, refuses. */
            CHECK(helmet_code_ok(sim, NULL, &where) && where == 0);
            for (int i = 0; i < (int)(sizeof HELMET_CODE / sizeof HELMET_CODE[0]); i++) {
                uint8_t *range = sim + HELMET_CODE[i].rva;
                uint32_t missed = 0;
                DWORD old;
                CHECK(VirtualProtect(range, HELMET_CODE[i].length, PAGE_READWRITE, &old));
                for (uint32_t j = 0; j < HELMET_CODE[i].length; j++) {
                    range[j] ^= 1;
                    missed += helmet_code_ok(sim, NULL, &where) || where != HELMET_CODE[i].rva;
                    range[j] ^= 1;
                }
                VirtualProtect(range, HELMET_CODE[i].length, old, &old);
                CHECK_IS(missed, 0);
            }
            /* dress as one piece: no byte of it goes unchecked */
            for (uint32_t rva = HELMET_RVA_DRESS; rva < 0x18b37a; rva++) {
                uint8_t kept = sim[rva], other = (uint8_t)(kept ^ 1);
                place(rva, &other, 1);
                CHECK(!helmet_code_ok(sim, NULL, &where));
                place(rva, &kept, 1);
            }
            CHECK(helmet_code_ok(sim, NULL, &where) && where == 0);
            CHECK_IS(helmet_lea_target(sim, 0x31d424), HELMET_RVA_TAG_BASES);
            CHECK_IS(helmet_lea_target(sim, 0x20948e), HELMET_RVA_TAG_BASES);
            uint8_t other = 0x90;
            place(HELMET_RVA_SET_REGION + 3, &other, 1);
            CHECK(answers("mjolnir_helmet_ready", 0, "sim +31d840"));
            const uint64_t shipped[3] = {HELMET_DRESS_SHIPPED, HELMET_BUILD_SHIPPED, HELMET_PICK_SHIPPED};
            CHECK(!memcmp(sim + HELMET_RVA_DRESS, &shipped[0], 8) && !memcmp(sim + HELMET_RVA_BUILD, &shipped[1], 8) &&
                  !memcmp(sim + HELMET_RVA_PICK, &shipped[2], 8));
        } else if (!strcmp(mode, "foreign")) {
            /* dress's call already goes to somebody else's code */
            int32_t kept = (int32_t)helmet_u32(sim + HELMET_RVA_PICK_OPERAND), other = kept + 0x10;
            place(HELMET_RVA_PICK_OPERAND, &other, 4);
            CHECK(answers("mjolnir_helmet_ready", 0, "sim +18b09c"));
            CHECK(state_text("state", "refused"));
            CHECK(sim[HELMET_RVA_DRESS] == 0x48 && sim[HELMET_RVA_BUILD] == 0x48);
        } else {
            test_real_code(!strcmp(mode, "armor"));
        }
    }
    fake_free(S);
    return 0;
}

int main(int argc, char **argv) {
    if (argc > 1) {
        int bad = test_exports(argc, argv);
        if (bad) return bad;
    } else {
        test_mask();
        test_loadout();
        test_append();
        test_paint();
        test_wanted();
        test_wear();
        test_spare();
        test_broken_tags();
        test_code();
    }
    if (failures) {
        fprintf(stderr, "%d of %d checks failed\n", failures, checks);
        return 1;
    }
    printf("helmet %s: %d checks passed\n", argc > 4 ? argv[4] : "core", checks);
    return 0;
}
