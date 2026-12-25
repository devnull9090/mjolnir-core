/* death_report_core.h: the changed code, run on plain memory. Every game mode,
 * incident and queue length: campaign and Firefight answer as they ship, and
 * a multiplayer match queues a player's death and nothing else. */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include "death_report_core.h"

static int failures, checks;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(cond)) {                                                                                                 \
            if (failures++ < 20) fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                       \
        }                                                                                                              \
    } while (0)

#define PAGES 0x9000
#define GATE_AT 0x200
#define SLOT 0x130 /* the score block's place in the thread's table */

/* The caller's side of the gate: rax the game globals, [rsp+58h] the slot,
   r13 the thread's table, [rsp+2B8h] the incident. */
static const unsigned char ENTER[] = {
    0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, /* push rbx rsi rdi r12-r15 */
    0x48, 0x81, 0xEC, 0xC0, 0x02, 0x00, 0x00,                         /* sub rsp, 2C0h */
    0x48, 0x89, 0xC8,                                                 /* mov rax, rcx */
    0x48, 0x89, 0x54, 0x24, 0x58,                                     /* mov [rsp+58h], rdx */
    0x4D, 0x89, 0xC5,                                                 /* mov r13, r8 */
    0x44, 0x89, 0x8C, 0x24, 0xB8, 0x02, 0x00, 0x00,                   /* mov [rsp+2B8h], r9d */
    0x31, 0xFF};                                                      /* xor edi, edi */
static const unsigned char LEAVE[] = {0x48, 0x81, 0xC4, 0xC0, 0x02, 0x00, 0x00, 0x41, 0x5F, 0x41, 0x5E,
                                      0x41, 0x5D, 0x41, 0x5C, 0x5F, 0x5E, 0x5B, 0xC3};
typedef int (*run_t)(const unsigned char *globals, size_t slot, unsigned char **table, unsigned incident);
typedef int (*call_t)(void);

static unsigned char *code, *gate, *cave;
static run_t run;
static call_t list_line;

/* What the shipped code does where it goes on: `answer`, and back out. */
static void leave_with(unsigned char *at, unsigned char answer) {
    const unsigned char set[] = {0xB8, answer, 0, 0, 0};
    memcpy(at, set, sizeof set);
    memcpy(at + sizeof set, LEAVE, sizeof LEAVE);
}

static void make_code(void) {
    /* Anywhere the code should not go is a breakpoint. */
    memset(code, 0xCC, PAGES);
    gate = code + GATE_AT;
    cave = code + 0x100;
    memcpy(gate - sizeof ENTER, ENTER, sizeof ENTER);
    memcpy(gate, DEATH_GATE, sizeof DEATH_GATE);
    for (size_t i = 0; i < sizeof DEATH_GATE_AROUND / sizeof *DEATH_GATE_AROUND; i++)
        memcpy(gate + DEATH_GATE_AROUND[i].at, DEATH_GATE_AROUND[i].bytes, DEATH_GATE_AROUND[i].length);
    leave_with(gate + DEATH_GATE_QUEUE, 1);
    leave_with(gate + sizeof DEATH_GATE + 0x22D, 0); /* the end of the skip's own jump */
    /* xor eax, eax; the call; ret. What it calls answers 7. */
    unsigned char *line = gate + DEATH_GATE_LIST;
    static const unsigned char seven[] = {0xB8, 7, 0, 0, 0, 0xC3};
    line[-2] = 0x31, line[-1] = 0xC0;
    memcpy(line, DEATH_LIST_CALL, sizeof DEATH_LIST_CALL);
    line[5] = 0xC3;
    memcpy(line + 5 + 0x60C0, seven, sizeof seven);
    run = (run_t)(uintptr_t)(gate - sizeof ENTER);
    list_line = (call_t)(uintptr_t)(line - 2);
}

static void write_as(int on) {
    CHECK(death_report_set(gate, cave, on));
    FlushInstructionCache(GetCurrentProcess(), code, PAGES);
}

/* Every mode, both of the globals' flags, every incident the queue knows and
   some it does not, every queue length. */
static void test_answers(int changed) {
    static const unsigned incidents[] = {0x680000, 0x680001, 0x680002, 0x680003, 0x680004, 0x680005,
                                         0x680013, 0x680014, 0x690002, 2,        0,        0xFFFFFFFFu};
    static const unsigned short lengths[] = {0, 1, 4, 5, 6, 0x7FFF, 0xFFFF};
    unsigned char globals[0x20], globals_were[0x20], score[0x200], score_was[0x200];
    unsigned char *table[SLOT / sizeof(void *) + 1] = {0};
    table[SLOT / sizeof(void *)] = score;
    for (int mode = 0; mode < 256; mode++)
        for (int flags = 0; flags < 4; flags++)
            for (size_t i = 0; i < sizeof incidents / sizeof *incidents; i++)
                for (size_t n = 0; n < sizeof lengths / sizeof *lengths; n++) {
                    memset(globals, 0xA5, sizeof globals);
                    globals[0] = (unsigned char)(flags & 1);
                    globals[1] = (unsigned char)(flags >> 1);
                    globals[0x10] = (unsigned char)mode;
                    memset(score, 0x5A, sizeof score);
                    float multiplier = 2.5f, none = 0.0f;
                    memcpy(score + 0x1C4, &lengths[n], 2);
                    memcpy(score + 0x1C8, &multiplier, 4);
                    memcpy(globals_were, globals, sizeof globals);
                    memcpy(score_was, score, sizeof score);
                    int ships = mode == 1 || (flags && mode == 2);
                    int ours = changed && flags && mode == 3 && incidents[i] == 0x680002 && lengths[n] < 5;
                    CHECK(run(globals, SLOT, table, incidents[i]) == (ships || ours));
                    if (ours) memcpy(score_was + 0x1C8, &none, 4); /* a death costs no points */
                    CHECK(!memcmp(score, score_was, sizeof score));
                    CHECK(!memcmp(globals, globals_were, sizeof globals));
                }
}

static void test_change_and_back(void) {
    static unsigned char shipped[PAGES];
    memcpy(shipped, code, PAGES);
    test_answers(0);
    CHECK(list_line() == 7);
    CHECK(death_report_cave(cave, gate));
    memcpy(shipped + (cave - code), cave, DEATH_CAVE_LENGTH);
    write_as(1);
    test_answers(1);
    CHECK(list_line() == 0); /* no second line for the same death */
    CHECK(!death_report_fits(gate));
    write_as(0);
    CHECK(!memcmp(code, shipped, PAGES)); /* every byte as it was */
    test_answers(0);
    CHECK(list_line() == 7);
}

/* A game update that moves anything the cave relies on is left alone. */
static void test_other_code(void) {
    static unsigned char used[DEATH_GATE_SPAN];
    memset(used, 1, sizeof DEATH_GATE);
    memset(used + DEATH_GATE_LIST, 1, sizeof DEATH_LIST_CALL);
    for (size_t i = 0; i < sizeof DEATH_GATE_AROUND / sizeof *DEATH_GATE_AROUND; i++) {
        CHECK(DEATH_GATE_AROUND[i].length <= sizeof DEATH_GATE_AROUND[i].bytes);
        memset(used + DEATH_GATE_AROUND[i].at, 1, DEATH_GATE_AROUND[i].length);
    }
    CHECK(death_report_fits(gate));
    for (size_t i = 0; i < DEATH_GATE_SPAN; i++) {
        gate[i] ^= 0x10;
        CHECK(death_report_fits(gate) == !used[i]);
        gate[i] ^= 0x10;
    }
    CHECK(death_report_fits(gate));
}

/* The attacker record: what the game's function is given, and the blow after. */
static unsigned recorded_object;
static unsigned char recorded[0x60];
static int records;
static void record_it(unsigned object, unsigned char *blow) {
    recorded_object = object;
    memcpy(recorded, blow, sizeof recorded);
    records++;
}

/* A unit with four records of others: object 0xEC1n0002, player n. */
static void four_others(unsigned char *unit) {
    memset(unit, 0xFF, 0x600);
    for (unsigned i = 0; i < 4; i++) {
        unsigned at[] = {1000 + i, 0, 0, 0xEC100002u + (i << 16), i};
        memcpy(unit + 0x508 + i * 0x18, at, sizeof at);
    }
}

static void put(unsigned char *at, unsigned value) {
    memcpy(at, &value, sizeof value);
}

/* Room for the attacker: a free record or one of their own. Nobody (-1) is no
   attacker's own: records of AI have no player. */
static void test_room(void) {
    unsigned char unit[0x600], blow[0x60] = {0};
    const unsigned object = 0xEC860012u, nobody = 0xFFFFFFFFu;
    put(blow + 0x0C, 9), put(blow + 0x10, object);
    four_others(unit);
    CHECK(!death_report_room(unit, blow));
    for (int i = 0; i < 4; i++) {
        unsigned char *held = unit + 0x508 + i * 0x18;
        four_others(unit);
        put(held, nobody);
        CHECK(death_report_room(unit, blow)); /* a free one */
        four_others(unit);
        put(held + 0x10, 9);
        CHECK(death_report_room(unit, blow)); /* the same player, in another body */
        four_others(unit);
        put(held + 0x0C, object);
        CHECK(death_report_room(unit, blow)); /* the same body */
        /* A lobby bot: no player on the blow, and none on another bot's record. */
        four_others(unit);
        put(held + 0x10, nobody), put(blow + 0x0C, nobody);
        CHECK(!death_report_room(unit, blow));
        put(held + 0x0C, object);
        CHECK(death_report_room(unit, blow));
        /* A blow without a body, and a record without one. */
        four_others(unit);
        put(held + 0x0C, nobody), put(blow + 0x0C, 9), put(blow + 0x10, nobody);
        CHECK(!death_report_room(unit, blow));
        put(blow + 0x10, object);
    }
}

static void test_record(void) {
    static const float amounts[] = {0.0f, -0.0f, -1.0f, 1e-30f, 0.25f, 1.0f, 3.0f};
    enum { N = sizeof amounts / sizeof *amounts };
    unsigned char empty[0x600], full[0x600];
    memset(empty, 0xFF, sizeof empty);
    four_others(full);
    const unsigned char *units[] = {NULL, empty, full};
    for (int flags = 0; flags < 256; flags++)
        for (int i = 0; i < N * N * N; i++) {
            float left = amounts[i % N], body = amounts[i / N % N], shield = amounts[i / N / N];
            unsigned char blow[0x60], was[0x60];
            for (size_t n = 0; n < sizeof blow; n++) blow[n] = (unsigned char)(n * 7 + 3);
            blow[4] = (unsigned char)flags;
            memcpy(blow + 0x48, &left, 4);
            memcpy(blow + 0x4C, &body, 4);
            memcpy(blow + 0x50, &shield, 4);
            memcpy(was, blow, sizeof blow);
            /* Only a blow that killed and counted no damage at all is told apart. */
            CHECK(death_report_outright(blow) == ((flags & 1) && !(body > 0) && !(shield > 0)));
            for (int u = 0; u < 3; u++) {
                records = 0;
                death_report_record(record_it, 0xEC860012u + flags, blow, units[u]);
                CHECK(records == 1 && recorded_object == 0xEC860012u + flags);
                CHECK(!memcmp(blow, was, sizeof blow));
                /* The life it took goes in where there is room. */
                float given;
                memcpy(&given, recorded + 0x4C, 4);
                CHECK(!memcmp(&given, u == 1 ? &left : &body, 4));
                memcpy(recorded + 0x4C, &body, 4);
                CHECK(!memcmp(recorded, was, sizeof recorded));
            }
        }
}

/* The pattern leaves out the two calls' distances and nothing else, and what
   moves to the trampoline is whole instructions without one. */
static void test_record_code(void) {
    _Static_assert(sizeof DEATH_RECORD == sizeof DEATH_RECORD_MASK, "one mark for each byte");
    for (size_t i = 0; i < sizeof DEATH_RECORD_MASK; i++) {
        int distance = (i > 0x19 && i <= 0x1D) || (i > 0x30 && i <= 0x34);
        CHECK(DEATH_RECORD_MASK[i] == !distance);
        CHECK(!distance || !DEATH_RECORD[i]);
    }
    CHECK(DEATH_RECORD[0x19] == 0xE8 && DEATH_RECORD[0x30] == 0xE8);
    static const unsigned char last[] = {0x48, 0x83, 0xEC, 0x70}; /* sub rsp, 70h */
    CHECK(!memcmp(DEATH_RECORD + DEATH_RECORD_STOLEN - sizeof last, last, sizeof last));
}

/* Memory out of a jump's reach is refused, and nothing is written. */
static void test_reach(void) {
    unsigned char jump[5] = {1, 2, 3, 4, 5}, was[5];
    memcpy(was, jump, sizeof jump);
    const unsigned char *from = jump + 5;
    CHECK(!death_report_jump(jump, from + 0x80000000LL));
    CHECK(!death_report_jump(jump, from - 0x80000001LL));
    CHECK(!memcmp(jump, was, sizeof jump));
    CHECK(death_report_jump(jump, from + 0x7FFFFFFFLL));
    CHECK(jump[0] == 0xE9 && jump[1] == 0xFF && jump[4] == 0x7F);
    CHECK(death_report_jump(jump, from - 0x80000000LL));
    CHECK(jump[1] == 0x00 && jump[4] == 0x80);
}

int main(void) {
    code = VirtualAlloc(NULL, PAGES, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
    if (!code) return 1;
    make_code();
    test_other_code();
    test_change_and_back();
    test_reach();
    test_room();
    test_record();
    test_record_code();
    if (failures) {
        fprintf(stderr, "death report: %d of %d checks failed\n", failures, checks);
        return 1;
    }
    printf("death report: %d checks passed\n", checks);
    return 0;
}
