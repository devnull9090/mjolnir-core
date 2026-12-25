/* Multiplayer weapon tuning (#647). Portable and data-only: no game process
 * or Windows headers, so test_tuning.c can run it over plain bytes.
 *
 * Campaign Evolved's weapons were tuned for the campaign, and multiplayer
 * loads the same tags, so a tag override would retune the campaign too. A
 * renamed copy of a weapon would not reach a released map, whose scenario
 * names the shipped one. So the numbers below are written into the loaded
 * tags for a multiplayer match, and put back when it is over.
 *
 * Each row is one tag and the 32-bit words of its root to change: the offset,
 * what the game ships and what a match gets. A root keeps its file's offsets
 * when it is loaded. A tag is written only while every word reads as shipped,
 * so a game update or a mod that changed the weapon is left alone. To tune
 * another weapon, add rows; nothing else here knows which weapon is which. */
#ifndef MJOLNIR_TUNING_CORE_H
#define MJOLNIR_TUNING_CORE_H
#include <string.h>

#define TUNING_DAMAGE_EFFECT 0x6a707421u /* 'jpt!' */
/* damage_effect root offsets. */
#define DAMAGE_FLAGS 24
#define DAMAGE_LOWER 32
#define DAMAGE_UPPER_MIN 36
#define DAMAGE_UPPER_MAX 40
#define DAMAGE_NO_SPILL (1u << 24) /* "does not spill over" */

#define TUNING_MAX_WORDS 4
typedef struct {
    unsigned offset, shipped, match;
} tuning_word;
typedef struct {
    unsigned group;
    const char *path;
    int count;
    tuning_word words[TUNING_MAX_WORDS];
} tuning_row;

/* 18.0f and 6.0f, as the tag holds them. */
#define TUNING_F18 0x41900000u
#define TUNING_F6 0x40c00000u

static const tuning_row TUNING_ROWS[] = {
    /* The needle rifle (#649). Shipped, two needles break a full shield (18,
       doubled against shields) and what is left of the second kills through
       the head. Reach's numbers: 6 damage, and none of a needle that hits a
       shield passes on to the body. Six break the shield, the seventh kills. */
    {TUNING_DAMAGE_EFFECT,
     "objects\\weapons\\rifle\\needle_rifle\\projectiles\\damage_effects\\needle_rifle_shard_impact",
     4,
     {{DAMAGE_FLAGS, 0x2002u, 0x2002u | DAMAGE_NO_SPILL},
      {DAMAGE_LOWER, TUNING_F18, TUNING_F6},
      {DAMAGE_UPPER_MIN, TUNING_F18, TUNING_F6},
      {DAMAGE_UPPER_MAX, TUNING_F18, TUNING_F6}}},
};
#define TUNING_ROW_COUNT ((int)(sizeof TUNING_ROWS / sizeof TUNING_ROWS[0]))

/* Whether every word of the row reads as a match has it (`match`) or as the
 * game ships it. */
static int tuning_reads(const unsigned char *root, const tuning_row *row, int match) {
    for (int i = 0; i < row->count; i++) {
        unsigned now;
        memcpy(&now, root + row->words[i].offset, sizeof now);
        if (now != (match ? row->words[i].match : row->words[i].shipped)) return 0;
    }
    return 1;
}

/* Write the row's match (or shipped) words, only over the other complete set.
 * Returns whether it wrote. */
static int tuning_write(unsigned char *root, const tuning_row *row, int match) {
    if (!tuning_reads(root, row, !match)) return 0;
    for (int i = 0; i < row->count; i++) {
        unsigned want = match ? row->words[i].match : row->words[i].shipped;
        memcpy(root + row->words[i].offset, &want, sizeof want);
    }
    return 1;
}
#endif
