/* tuning_core.h: match values go only over a complete set of shipped ones,
 * come back exactly, and touch nothing else (#647); and the needle rifle's
 * numbers give Reach's seven shots (#649). */
#include <stdio.h>
#include <string.h>
#include "tuning_core.h"

static int failures, checks;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(cond)) {                                                                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                                            \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)

#define ROOT 256
static void shipped(unsigned char *root, const tuning_row *row) {
    memset(root, 0xa5, ROOT);
    for (int i = 0; i < row->count; i++) memcpy(root + row->words[i].offset, &row->words[i].shipped, 4);
}

static void test_rows(void) {
    for (int r = 0; r < TUNING_ROW_COUNT; r++) {
        const tuning_row *row = &TUNING_ROWS[r];
        unsigned char root[ROOT], before[ROOT], after[ROOT];
        CHECK(row->count >= 1 && row->count <= TUNING_MAX_WORDS);
        for (int i = 0; i < row->count; i++) {
            CHECK(row->words[i].offset + 4 <= ROOT && row->words[i].offset % 4 == 0);
            CHECK(row->words[i].shipped != row->words[i].match);
            for (int j = 0; j < i; j++) CHECK(row->words[i].offset != row->words[j].offset);
        }
        shipped(root, row);
        memcpy(before, root, ROOT);
        CHECK(!tuning_write(root, row, 0)); /* nothing to put back */
        CHECK(!memcmp(root, before, ROOT));
        CHECK(tuning_write(root, row, 1));
        CHECK(tuning_reads(root, row, 1));
        memcpy(after, before, ROOT);
        for (int i = 0; i < row->count; i++) memcpy(after + row->words[i].offset, &row->words[i].match, 4);
        CHECK(!memcmp(root, after, ROOT)); /* those words and no other byte */
        CHECK(!tuning_write(root, row, 1)); /* once */
        CHECK(tuning_write(root, row, 0));
        CHECK(!memcmp(root, before, ROOT));
        /* One word that is neither (an update, another mod): left alone. */
        for (int i = 0; i < row->count; i++)
            for (int match = 0; match < 2; match++) {
                shipped(root, row);
                if (!match) tuning_write(root, row, 1);
                root[row->words[i].offset] ^= 1;
                memcpy(before, root, ROOT);
                CHECK(!tuning_write(root, row, match));
                CHECK(!memcmp(root, before, ROOT));
            }
    }
}

/* Head shots to kill a full Spartan (70 shield, 45 body), needles doubled on
 * shields: what is left when the shield breaks reaches the head, and any of
 * it kills, unless the effect does not spill over. */
static int head_shots(const unsigned char *root) {
    unsigned flags;
    float damage, shield = 70.0f;
    memcpy(&flags, root + DAMAGE_FLAGS, 4);
    memcpy(&damage, root + DAMAGE_LOWER, 4);
    for (int shots = 1; shots < 100; shots++) {
        if (shield <= 0) return shots;
        shield -= damage * 2;
        if (shield < 0 && !(flags & DAMAGE_NO_SPILL)) return shots;
    }
    return 0;
}

static void test_needle_rifle(void) {
    const tuning_row *row = NULL;
    for (int r = 0; r < TUNING_ROW_COUNT; r++)
        if (strstr(TUNING_ROWS[r].path, "needle_rifle_shard_impact")) row = &TUNING_ROWS[r];
    CHECK(row != NULL);
    if (!row) return;
    unsigned char root[ROOT];
    shipped(root, row);
    float low, high;
    memcpy(&low, root + DAMAGE_LOWER, 4);
    CHECK(low == 18.0f && head_shots(root) == 2);
    CHECK(tuning_write(root, row, 1));
    memcpy(&low, root + DAMAGE_LOWER, 4);
    memcpy(&high, root + DAMAGE_UPPER_MAX, 4);
    CHECK(low == 6.0f && high == 6.0f && head_shots(root) == 7);
}

int main(void) {
    test_rows();
    test_needle_rifle();
    if (failures) {
        fprintf(stderr, "tuning: %d of %d checks failed\n", failures, checks);
        return 1;
    }
    printf("tuning: %d checks passed\n", checks);
    return 0;
}
