/* teams_core.h: the teams kept at a team game's start, the desired team a
 * machine sends, and finding the session's message table (#516). */
#include <stdio.h>
#include <string.h>
#include "teams_core.h"

static int failures;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        if (!(cond)) {                                                                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                                            \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)

static unsigned char present[TEAMS_SEATS];
static signed char desired[TEAMS_SEATS], teams[TEAMS_SEATS];

static void seats(int n) {
    memset(present, 0, sizeof present);
    memset(desired, -1, sizeof desired);
    for (int i = 0; i < n; i++) present[i] = 1;
}

/* Nobody chose: red, blue, red, blue, exactly what #229's fix dealt. */
static void test_nobody_chose(void) {
    seats(5);
    CHECK(teams_assign(present, desired, teams) == 0);
    CHECK(teams[0] == 0 && teams[1] == 1 && teams[2] == 0 && teams[3] == 1 && teams[4] == 0);
    for (int i = 5; i < TEAMS_SEATS; i++) CHECK(teams[i] == -1);
}

/* The two-PC case: the joiner asked for red, the host for nothing. */
static void test_joiner_asks_for_the_hosts_team(void) {
    seats(2);
    desired[1] = 0;
    CHECK(teams_assign(present, desired, teams) == 1);
    CHECK(teams[1] == 0);
    CHECK(teams[0] == 1); /* the host fills the other side */
}

/* Choices are kept even when lopsided; the rest even it out. */
static void test_choices_kept_rest_balanced(void) {
    seats(5);
    desired[0] = 0;
    desired[1] = 0;
    desired[2] = 0;
    CHECK(teams_assign(present, desired, teams) == 3);
    CHECK(teams[0] == 0 && teams[1] == 0 && teams[2] == 0);
    CHECK(teams[3] == 1 && teams[4] == 1);
}

static void test_everyone_chose(void) {
    seats(4);
    desired[0] = 1;
    desired[1] = 1;
    desired[2] = 1;
    desired[3] = 0;
    CHECK(teams_assign(present, desired, teams) == 4);
    CHECK(teams[0] == 1 && teams[1] == 1 && teams[2] == 1 && teams[3] == 0);
}

/* Only 0 and 1 count: 0xff is the game's "none", and a team our two-team
   game types lack would end the game at once as a draw (#229). */
static void test_only_red_and_blue(void) {
    seats(4);
    desired[0] = -1; /* 0xff as a signed byte */
    desired[1] = 2;
    desired[2] = 7;
    desired[3] = 1;
    CHECK(teams_assign(present, desired, teams) == 1);
    for (int i = 0; i < 4; i++) CHECK(teams[i] == 0 || teams[i] == 1);
    CHECK(teams[3] == 1);
    /* blue already has seat 3: red, red (a tie), then blue: two each */
    CHECK(teams[0] == 0 && teams[1] == 0 && teams[2] == 1);
    CHECK(teams_desired(0xff) == -1 && teams_desired(0) == 0 && teams_desired(1) == 1 && teams_desired(2) == -1);
}

/* Empty seats in between are skipped, and a desired team on one is ignored. */
static void test_gaps(void) {
    seats(0);
    present[0] = present[3] = present[9] = 1;
    desired[5] = 1; /* nobody there */
    CHECK(teams_assign(present, desired, teams) == 0);
    CHECK(teams[0] == 0 && teams[3] == 1 && teams[9] == 0);
    CHECK(teams[5] == -1);
}

/* The same input gives the same teams: the publish can run again. */
static void test_repeatable(void) {
    signed char again[TEAMS_SEATS];
    seats(7);
    desired[2] = 1;
    desired[5] = 0;
    teams_assign(present, desired, teams);
    teams_assign(present, desired, again);
    CHECK(!memcmp(teams, again, sizeof teams));
}

static void test_mark(void) {
    unsigned char config[0x90], mask = 0x01;
    memset(config, 0xff, sizeof config);
    CHECK(teams_mark(config, &mask, 1) == 1);
    CHECK(config[TEAMS_CONFIG_DESIRED] == 1 && mask == (0x01 | TEAMS_FIELD_DESIRED));
    CHECK(config[TEAMS_CONFIG_DESIRED - 1] == 0xff && config[TEAMS_CONFIG_DESIRED + 1] == 0xff);
    /* player-add has no mask */
    CHECK(teams_mark(config, NULL, 0) == 1 && config[TEAMS_CONFIG_DESIRED] == 0);
    /* No lobby team: the game's own value stands. */
    memset(config, 0xff, sizeof config);
    mask = 0x7f & ~TEAMS_FIELD_DESIRED;
    CHECK(teams_mark(config, &mask, -1) == 0);
    CHECK(teams_mark(config, &mask, 2) == 0);
    CHECK(config[TEAMS_CONFIG_DESIRED] == 0xff && mask == (0x7f & ~TEAMS_FIELD_DESIRED));
}

/* sim 0x4c3f21 on CU4 1121610: the player-properties entry's registration,
   where the encoder (0x5365d0) and the table's global (0x2c3cec0) come from. */
static const unsigned char REGISTRATION[] = {
    0xc7, 0x80, 0x54, 0x07, 0x00, 0x00, 0x88, 0x00, 0x00, 0x00, 0xc7, 0x80, 0x58, 0x07, 0x00, 0x00, 0x88, 0x00,
    0x00, 0x00, 0x48, 0x8d, 0x0d, 0x94, 0x26, 0x07, 0x00, 0x48, 0x89, 0x88, 0x60, 0x07, 0x00, 0x00, 0x48, 0x8d,
    0x0d, 0x16, 0x28, 0x07, 0x00, 0x48, 0x89, 0x88, 0x68, 0x07, 0x00, 0x00, 0x48, 0x8d, 0x0d, 0x28, 0x29, 0x07,
    0x00, 0x48, 0x89, 0x88, 0x70, 0x07, 0x00, 0x00, 0x48, 0x8d, 0x0d, 0xca, 0x21, 0xb4, 0xff, 0x48, 0x89, 0x88,
    0x78, 0x07, 0x00, 0x00, 0xc6, 0x80, 0x40, 0x07, 0x00, 0x00, 0x01, 0x48, 0x8b, 0x05, 0x45, 0x8f, 0x77, 0x02,
    0x48, 0x8d, 0x0d, 0x26, 0xcf, 0x3f};
#define REGISTRATION_AT 0x4c3f21L

static void test_table_offsets(void) {
    long encoder = 0, global = 0;
    _Static_assert(sizeof REGISTRATION >= TEAMS_PROPS_PATTERN, "team registration fixture is too short");
    CHECK(teams_table_offsets(REGISTRATION, sizeof REGISTRATION, &encoder, &global) == 1);
    CHECK(REGISTRATION_AT + encoder == 0x5365d0L);
    CHECK(REGISTRATION_AT + global == 0x2c3cec0L);
    /* Too short, or not a lea where the encoder should be. */
    CHECK(teams_table_offsets(REGISTRATION, TEAMS_PROPS_PATTERN - 1, &encoder, &global) == 0);
    unsigned char other[sizeof REGISTRATION];
    memcpy(other, REGISTRATION, sizeof other);
    other[TEAMS_PROPS_LEA + 1] = 0x8b;
    CHECK(teams_table_offsets(other, sizeof other, &encoder, &global) == 0);
    /* No global load within reach. */
    memcpy(other, REGISTRATION, sizeof other);
    other[0x53 + 1] = 0x89;
    CHECK(teams_table_offsets(other, sizeof other, &encoder, &global) == 0);
}

int main(void) {
    /* Survival advertises teams even in a fresh process. A previous team
       match leaves the lobby override set until the next classic start. */
    CHECK(!teams_competitive(4, -1, 1));
    CHECK(!teams_competitive(4, 1, 1));
    CHECK(!teams_competitive(4, 0, 1));
    CHECK(teams_competitive(2, 1, 6));
    CHECK(!teams_competitive(2, 0, 6));
    CHECK(teams_competitive(3, 1, 6));
    CHECK(!teams_competitive(3, 0, 1));
    CHECK(teams_competitive(3, -1, 1));
    CHECK(!teams_competitive(3, -1, 6));
    test_nobody_chose();
    test_joiner_asks_for_the_hosts_team();
    test_choices_kept_rest_balanced();
    test_everyone_chose();
    test_only_red_and_blue();
    test_gaps();
    test_repeatable();
    test_mark();
    test_table_offsets();
    if (failures) {
        fprintf(stderr, "%d team check(s) failed\n", failures);
        return 1;
    }
    printf("teams: all checks passed\n");
    return 0;
}
