/* The game's own "Killed by" panel in a multiplayer match. Portable and
 * data-only: test_death_report.c runs these bytes on plain memory.
 *
 * The simulation keeps who damaged each unit in the last seconds, and how
 * much (sim 0x602410). When a player dies it can hand that to the player's
 * HUD, which shows the killer and who did the most damage
 * (WBP_DeathRecap_Panel). It only does so in campaign and Firefight: the code
 * that queues the report tests the game mode for 1 and for 2, and a
 * multiplayer match is mode 3 (Megalo). After that test nothing asks for the
 * mode again, on the host, in the report a client gets from its host, or in
 * the exe.
 *
 * So the host's test for mode 2 becomes a jump to a cave, which answers mode
 * 2 as before and lets mode 3 through for a player's death alone. The same
 * place counts kills, assists, suicides and betrayals for the campaign score,
 * which our matches have no use for. The cave also
 *   - leaves the report out when the tick's queue is full: it holds five, and
 *     the game does not check;
 *   - sets the tick's score multiplier to 0, so a death costs no points.
 * A queued death is also written to the match's list of statistics. In Megalo
 * the game has already written that line itself, so while the jump is in,
 * this second call does nothing.
 *
 * And one kind of killer is missing from the game's own records: see
 * DEATH_RECORD at the end. */
#ifndef MJOLNIR_DEATH_REPORT_CORE_H
#define MJOLNIR_DEATH_REPORT_CORE_H
#include <stddef.h>
#include <string.h>

/* CU5 sim 0x28afb9, the same bytes in the Steam and the Xbox app build:
     movzx ecx, [rax+10h]; cmp cl, 1; je queue; test rax, rax; je skip;
     cmp [rax], 0; jne mode2; cmp [rax+1], 0; je skip;
     mode2: cmp cl, 2; je queue; skip: lea rbx, [rdi+2C30h]; add rdi, 2C28h; jmp next */
static const unsigned char DEATH_GATE[] = {
    0x0F, 0xB6, 0x48, 0x10, 0x80, 0xF9, 0x01, 0x74, 0x28, 0x48, 0x85, 0xC0, 0x74, 0x10, 0x80, 0x38, 0x00,
    0x75, 0x06, 0x80, 0x78, 0x01, 0x00, 0x74, 0x05, 0x80, 0xF9, 0x02, 0x74, 0x13, 0x48, 0x8D, 0x9F, 0x30,
    0x2C, 0x00, 0x00, 0x48, 0x81, 0xC7, 0x28, 0x2C, 0x00, 0x00, 0xE9, 0x2D, 0x02, 0x00, 0x00};
#define DEATH_GATE_MODE2 0x19 /* cmp cl, 2; je queue: the jump goes here */
#define DEATH_GATE_SKIP 0x1E
#define DEATH_GATE_QUEUE 0x31
/* call rel32: a queued death's line in the match's statistics. */
#define DEATH_GATE_LIST 0xE02
static const unsigned char DEATH_LIST_CALL[] = {0xE8, 0xC0, 0x60, 0x00, 0x00};
#define DEATH_GATE_SPAN (DEATH_GATE_LIST + sizeof DEATH_LIST_CALL)

/* What the cave relies on, around the gate: where the incident, the thread's
   score block and the queue's count are, and the call above. A game update
   can leave the gate's own bytes alone and still move one of these. */
static const struct {
    unsigned short at, length;
    unsigned char bytes[31];
} DEATH_GATE_AROUND[] = {
    /* mov r11d, [rsp+2B8h] (the incident) */
    {0x73, 8, {0x44, 0x8B, 0x9C, 0x24, 0xB8, 0x02, 0x00, 0x00}},
    /* mov rax, [rsp+58h]; mov rdx, [rax+r13]; movsx rax, word [rdx+1C4h];
       lea rcx, [rax+rax*4]; mov byte [rdx+rcx*4+170h], 2; jmp (a death) */
    {0xFB, 31, {0x48, 0x8B, 0x44, 0x24, 0x58, 0x4A, 0x8B, 0x14, 0x28, 0x48, 0x0F, 0xBF, 0x82, 0xC4, 0x01, 0x00,
                0x00, 0x48, 0x8D, 0x0C, 0x80, 0xC6, 0x84, 0x8A, 0x70, 0x01, 0x00, 0x00, 0x02, 0xEB, 0x2C}},
    /* inc word [rdx+1C4h]; jmp next */
    {0x176, 12, {0x66, 0xFF, 0x82, 0xC4, 0x01, 0x00, 0x00, 0xE9, 0xDC, 0x00, 0x00, 0x00}},
    /* vmulss xmm1, xmm0, [rax+1C8h] (the tick's score multiplier) */
    {0x231, 8, {0xC5, 0xFA, 0x59, 0x88, 0xC8, 0x01, 0x00, 0x00}},
};

/* cmp cl, 2; je queue; cmp cl, 3; jne skip; cmp [rsp+2B8h], 680002h (a
   player's death); jne skip; mov rax, [rsp+58h]; mov rax, [rax+r13];
   cmp word [rax+1C4h], 5; jae skip; and [rax+1C8h], 0; then the two jumps. */
static const unsigned char DEATH_CAVE[] = {
    0x80, 0xF9, 0x02, 0x74, 0x2C, 0x80, 0xF9, 0x03, 0x75, 0x2C, 0x81, 0xBC, 0x24, 0xB8, 0x02, 0x00, 0x00,
    0x02, 0x00, 0x68, 0x00, 0x75, 0x1F, 0x48, 0x8B, 0x44, 0x24, 0x58, 0x4A, 0x8B, 0x04, 0x28, 0x66, 0x83,
    0xB8, 0xC4, 0x01, 0x00, 0x00, 0x05, 0x73, 0x0C, 0x83, 0xA0, 0xC8, 0x01, 0x00, 0x00, 0x00};
#define DEATH_CAVE_LENGTH (sizeof DEATH_CAVE + 10)

/* Whether the code at `gate` is the code these bytes were made for. */
static int death_report_fits(const unsigned char *gate) {
    if (memcmp(gate, DEATH_GATE, sizeof DEATH_GATE)) return 0;
    if (memcmp(gate + DEATH_GATE_LIST, DEATH_LIST_CALL, sizeof DEATH_LIST_CALL)) return 0;
    for (size_t i = 0; i < sizeof DEATH_GATE_AROUND / sizeof *DEATH_GATE_AROUND; i++)
        if (memcmp(gate + DEATH_GATE_AROUND[i].at, DEATH_GATE_AROUND[i].bytes, DEATH_GATE_AROUND[i].length)) return 0;
    return 1;
}

/* jmp rel32 at `from` to `to`; 0 when it does not reach. */
static int death_report_jump(unsigned char *from, const unsigned char *to) {
    long long d = (long long)(to - (from + 5));
    int rel = (int)d;
    if (d != rel) return 0;
    from[0] = 0xE9;
    memcpy(from + 1, &rel, sizeof rel);
    return 1;
}

/* The cave for `gate`, written to `cave` (DEATH_CAVE_LENGTH bytes). */
static int death_report_cave(unsigned char *cave, const unsigned char *gate) {
    memcpy(cave, DEATH_CAVE, sizeof DEATH_CAVE);
    return death_report_jump(cave + sizeof DEATH_CAVE, gate + DEATH_GATE_QUEUE) &&
           death_report_jump(cave + sizeof DEATH_CAVE + 5, gate + DEATH_GATE_SKIP);
}

/* The two places in the game's code: ours, or as it ships. */
static int death_report_set(unsigned char *gate, const unsigned char *cave, int on) {
    static const unsigned char nothing[sizeof DEATH_LIST_CALL] = {0x0F, 0x1F, 0x44, 0x00, 0x00}; /* a 5-byte nop */
    if (on) {
        if (!death_report_jump(gate + DEATH_GATE_MODE2, cave)) return 0;
        memcpy(gate + DEATH_GATE_LIST, nothing, sizeof nothing);
    } else {
        memcpy(gate + DEATH_GATE_MODE2, DEATH_GATE + DEATH_GATE_MODE2, 5);
        memcpy(gate + DEATH_GATE_LIST, DEATH_LIST_CALL, sizeof DEATH_LIST_CALL);
    }
    return 1;
}

/* CU5 sim 0x602410, record(object, blow): adds a blow to the attacker records
 * of the unit it hit. A blow without body damage (+4Ch) or shield damage
 * (+50h) is left out, and one that kills outright, as a melee from behind
 * does, has neither: the game takes the life that was left (+48h) and counts
 * no damage. So whoever killed that way had no record, and no report was sent
 * at all. In our matches the record gets the life the blow took, if the unit
 * has room for it: death_report_room.
 *
 * The function's start, up to that test, without the two calls' distances. */
static const unsigned char DEATH_RECORD[] = {
    0x48, 0x89, 0x54, 0x24, 0x10, 0x89, 0x4C, 0x24, 0x08, 0x53, 0x55, 0x41, 0x56, 0x48, 0x83, 0xEC,
    0x70, 0x4C, 0x8B, 0xF2, 0x8B, 0xD9, 0x8B, 0x52, 0x08, 0xE8, 0,    0,    0,    0,    0x41, 0x8B,
    0x6E, 0x0C, 0x83, 0xFD, 0xFF, 0x75, 0x17, 0x41, 0x8B, 0x4E, 0x10, 0xBA, 0xFF, 0xFF, 0xFF, 0xFF,
    0xE8, 0,    0,    0,    0,    0x48, 0x85, 0xC0, 0x0F, 0x84, 0x88, 0x04, 0x00, 0x00, 0xC5, 0xF8,
    0x29, 0x7C, 0x24, 0x30, 0xC4, 0xC1, 0x7A, 0x10, 0x7E, 0x50, 0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8,
    0x2F, 0xF8, 0x77, 0x0C, 0xC4, 0xC1, 0x78, 0x2F, 0x46, 0x4C, 0x0F, 0x83, 0x60, 0x04, 0x00, 0x00};
static const unsigned char DEATH_RECORD_MASK[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
#define DEATH_RECORD_STOLEN 17 /* the pushes and sub rsp, 70h: the hook's trampoline */
typedef void (*death_record_t)(unsigned object, unsigned char *blow);

/* Whether the blow killed and counted no damage. */
static int death_report_outright(const unsigned char *blow) {
    float body, shield;
    memcpy(&body, blow + 0x4C, 4);
    memcpy(&shield, blow + 0x50, 4);
    return (blow[4] & 1) && body <= 0 && shield <= 0; /* +4 bit 0: it killed */
}

/* A unit's records: four from +508h, 18h bytes each. The tick of the last hit
   first (-1: free), the attacker's object at +0Ch and player at +10h. A blow
   has the player at +0Ch and the object at +10h. */
#define DEATH_RECORDS 0x508
#define DEATH_RECORD_SIZE 0x18

/* Whether the unit has a free record for this blow's attacker, or their own.
   With four others on the list the game would drop one of them for it, and
   with the record that attacker's assist. */
static int death_report_room(const unsigned char *unit, const unsigned char *blow) {
    static const unsigned char none[4] = {0xFF, 0xFF, 0xFF, 0xFF};
    for (int i = 0; i < 4; i++) {
        const unsigned char *held = unit + DEATH_RECORDS + i * DEATH_RECORD_SIZE;
        if (!memcmp(held, none, 4)) return 1;
        if (memcmp(blow + 0x0C, none, 4) && !memcmp(held + 0x10, blow + 0x0C, 4)) return 1;
        if (memcmp(blow + 0x10, none, 4) && !memcmp(held + 0x0C, blow + 0x10, 4)) return 1;
    }
    return 0;
}

/* The game's `record`. `unit` is NULL, or the unit that this blow killed
   outright: then the record gets the life it took. The blow is read again
   afterwards, so it is left as it was. */
static void death_report_record(death_record_t record, unsigned object, unsigned char *blow,
                                const unsigned char *unit) {
    unsigned char counted[4];
    memcpy(counted, blow + 0x4C, 4);
    if (unit && death_report_room(unit, blow)) memcpy(blow + 0x4C, blow + 0x48, 4);
    record(object, blow);
    memcpy(blow + 0x4C, counted, 4);
}
#endif
