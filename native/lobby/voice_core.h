/* One fireteam, one stock Party call. In a live game an opponent needs
   two current, living positions. This code has no Party or game handles.
   Distances come from roster_core.h in Unreal cm, including vehicle parents. */
#ifndef MJOLNIR_VOICE_CORE_H
#define MJOLNIR_VOICE_CORE_H

#include "roster_core.h"

enum { VOICE_OFF, VOICE_TEAM, VOICE_FFA, VOICE_SHARED, VOICE_MENU };
enum { VOICE_SILENT, VOICE_RADIO, VOICE_NEAR, VOICE_ALL };
#define VOICE_FULL_CM 500.0f
#define VOICE_END_CM 2500.0f
#define VOICE_ID_MAX 64
#define VOICE_TEXT_MAX (ROSTER_SEATS * (10 + VOICE_ID_MAX))
#define VOICE_BINDING_MS 2200
#define VOICE_FRESH_MS 350
#define VOICE_SAMPLE_MS 50

typedef struct {
    char entity[VOICE_ID_MAX + 1];
    unsigned endpoint[2];
} voice_id;

typedef struct {
    unsigned mode, seats, dead, blocked;
    voice_id id[ROSTER_SEATS];
    roster_snapshot roster;
} voice_scene;

typedef struct {
    voice_scene scene;
    uint64_t updated, entered, bound;
    unsigned request;
    int playing;
} voice_session;

typedef struct {
    int channel;
    float gain;
} voice_route;

static inline int voice_hex(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

/* In-process only, from voice.lua's pass over unique PlayerStates. One
   hex seat, two four-hex endpoint ids (0 absent), optional hex entity id
   and ';'. No player names, entity tokens, network writes or files. */
static inline int voice_bind(voice_scene *s, const char *text, size_t n) {
    unsigned seats = 0;
    s->seats = 0;
    if (!text || n > VOICE_TEXT_MAX) return 0;
    while (n) {
        int index = voice_hex(*text);
        if (n < 10 || index < 0 || (seats & (1u << index))) return 0;
        voice_id *id = &s->id[index];
        for (int k = 0; k < 2; k++) {
            unsigned v = 0;
            for (int j = 0; j < 4; j++) {
                int d = voice_hex(text[1 + k * 4 + j]);
                if (d < 0) return 0;
                v = v * 16u + (unsigned)d;
            }
            id->endpoint[k] = v;
        }
        size_t end = 9;
        while (end < n && text[end] != ';') {
            if (end == 9 + VOICE_ID_MAX || voice_hex(text[end]) < 0) return 0;
            end++;
        }
        if (end == n) return 0;
        memcpy(id->entity, text + 9, end - 9);
        id->entity[end - 9] = 0;
        seats |= 1u << index;
        text += end + 1;
        n -= end + 1;
    }
    s->seats = seats;
    return 1;
}

static inline int voice_same_entity(const char *a, const char *b) {
    if (!a || !b || !a[0]) return 0;
    while (*a && *b && voice_hex(*a) >= 0 && voice_hex(*a) == voice_hex(*b)) a++, b++;
    return !*a && !*b;
}

/* Lua sends a match state and a heartbeat. Decode the roster bindings
   only on the HUD's existing name refresh and membership/death events.
   Return true if the old speaking masks must be discarded immediately. */
static inline int voice_update(voice_session *session, unsigned request, int spawned, const char *text,
                               size_t len, unsigned dead, unsigned blocked, uint64_t now) {
    voice_scene *s = &session->scene;
    int changed = request != session->request;
    if (changed) {
        session->entered = now;
        session->request = request;
        session->playing = 0;
    }
    session->updated = now;
    if (spawned && !session->playing) {
        session->playing = 1;
        changed = 1;
    }
    if (text) {
        session->bound = now;
        voice_scene next = {0};
        voice_bind(&next, text, len);
        if (s->seats != next.seats || s->dead != dead || s->blocked != blocked ||
            memcmp(s->id, next.id, sizeof s->id)) {
            s->seats = next.seats;
            s->dead = dead;
            s->blocked = blocked;
            memcpy(s->id, next.id, sizeof s->id);
            changed = 1;
        }
    }
    return changed;
}

/* A late join can miss its spawn. Latch the first live seat in native
   simulation data. After that, death, a personal menu or a stalled HUD
   can never turn team chat back into shared chat. */
static inline void voice_advance(voice_session *session, uint64_t now) {
    voice_scene *s = &session->scene;
    if (now > session->bound + VOICE_BINDING_MS) s->seats = 0;
    if (now > session->updated + VOICE_FRESH_MS) s->roster.count = 0;
    s->mode = session->request;
    if (s->mode == VOICE_MENU) s->mode = VOICE_SHARED;
    if (s->mode != VOICE_TEAM && s->mode != VOICE_FFA) return;
    if (!session->playing) {
        for (int i = 0; i < s->roster.count; i++)
            if (s->roster.seats[i].flags & ROSTER_ALIVE) session->playing = 1;
        /* A missing reader must not leave a live joiner in all-chat. */
        if (!s->roster.count && now >= session->entered + 8000) session->playing = 1;
        if (!session->playing) s->mode = VOICE_SHARED;
    }
}

/* -1 absent, -2 ambiguous. Never choose by array order, a displayed
   name or a team. A replicated endpoint is only a fallback while a
   PlayerState has no PlayFabEntityId. */
static inline int voice_identify(const voice_scene *s, const char *entity, unsigned endpoint) {
    int seat = -1;
    for (int i = 0; i < ROSTER_SEATS; i++) {
        if (!(s->seats & (1u << i))) continue;
        const voice_id *id = &s->id[i];
        if (endpoint) {
            if (endpoint != id->endpoint[0] && endpoint != id->endpoint[1]) continue;
            if (id->entity[0] && !voice_same_entity(id->entity, entity)) return -2;
        } else if (!voice_same_entity(id->entity, entity)) continue;
        if (seat >= 0) return -2;
        seat = i;
    }
    return seat;
}

static inline voice_route voice_between(const voice_scene *s, int listener, int speaker) {
    const voice_route silent = {VOICE_SILENT, 0.0f}, shared = {VOICE_ALL, 1.0f}, team = {VOICE_RADIO, 1.0f};
    if (s->mode == VOICE_OFF) return shared;
    if (speaker >= 0 && speaker < ROSTER_SEATS && (s->blocked & (1u << speaker))) return silent;
    if (s->mode == VOICE_SHARED) return shared;
    if (listener < 0 || listener >= ROSTER_SEATS || speaker < 0 || speaker >= ROSTER_SEATS) return silent;
    const roster_seat *me = roster_find(&s->roster, listener), *other = roster_find(&s->roster, speaker);
    if (!me || !other || !(me->flags & ROSTER_LOCAL) || (other->flags & ROSTER_LOCAL)) return silent;
    if (s->mode == VOICE_TEAM && (me->team == 0 || me->team == 1) && me->team == other->team) return team;
    if (!(me->flags & other->flags & ROSTER_ALIVE) || (s->dead & ((1u << listener) | (1u << speaker)))) return silent;
    float d2 = 0;
    for (int k = 0; k < 3; k++) {
        float delta = me->at[k] - other->at[k];
        d2 += delta * delta;
    }
    if (!(d2 < VOICE_END_CM * VOICE_END_CM)) return silent; /* includes NaN */
    voice_route near_voice = {VOICE_NEAR, 1.0f};
    if (d2 > VOICE_FULL_CM * VOICE_FULL_CM) {
        float t = (VOICE_END_CM - sqrtf(d2)) / (VOICE_END_CM - VOICE_FULL_CM);
        near_voice.gain = t * t * (3.0f - 2.0f * t);
    }
    return near_voice;
}

#endif
