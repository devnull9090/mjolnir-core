/* Frontend rows lack replicated endpoints before their first match.
   Hold weak UE4SS references on the game thread only. Recheck ownership
   before asking the same two bool getters the fireteam panel uses. */
#ifndef MJOLNIR_VOICE_MENU_H
#define MJOLNIR_VOICE_MENU_H

#include "../ue4ss_object_properties.h"
#include "voice_party.h"

typedef struct {
    ue_weak model, player;
    void *state, *muted, *talking;
    int muted_here;
} voice_row;

typedef struct { ue_weak model, player; } voice_entry;

static inline void *voice_model(const voice_entry *entries, int count, void *ps) {
    if (!ps) return NULL;
    for (int i = 0; i < count; i++)
        if (ue_getters.get(&entries[i].player) == ps) return ue_getters.get(&entries[i].model);
    return NULL;
}

static inline int voice_row_current(const voice_row *r, void *vm, void *ps) {
    if (!vm || !ps || !r->state) return 0;
    void *const *current = hud_properties.object(r->state, vm, 0);
    return current && *current == ps;
}

static inline int voice_row_bind(voice_row *r, void *vm, void *ps) {
    if (vm && ps && r->state && ue_getters.get(&r->model) == vm && ue_getters.get(&r->player) == ps) return 1;
    memset(r, 0, sizeof *r);
    if (!vm || !ps) return 1;
    voice_row b = {0};
    ue_getters.weak(&b.model, vm);
    ue_getters.weak(&b.player, ps);
    if (ue_getters.get(&b.model) != vm || ue_getters.get(&b.player) != ps) return 0;
    b.state = hud_properties.prop(vm, L"PlayerState");
    if (!b.state || *hud_properties.width(b.state) != sizeof(void *) || !voice_row_current(&b, vm, ps)) return 0;
    b.muted = ue_getters.fn(vm, L"IsMuted");
    b.talking = ue_getters.fn(vm, L"IsTalking");
    if (!ue_getter(b.muted, 1) || !ue_getter(b.talking, 1)) return 0;
    *r = b;
    return 1;
}

/* Sorting or shrinking the fireteam moves rows. Carry ownership of a
   mute with the original weak object pair, never the old array index. */
static inline int voice_row_restore(voice_row *out, const voice_row *previous, void *vm, void *ps) {
    if (vm && ps) {
        for (int i = 0; i < ROSTER_SEATS; i++) {
            const voice_row *r = &previous[i];
            if (r->state && ue_getters.get(&r->model) == vm && ue_getters.get(&r->player) == ps) {
                *out = *r;
                return 1;
            }
        }
    }
    return voice_row_bind(out, vm, ps);
}

static inline int voice_row_speaking(const voice_row *r) {
    if (!r->state) return 0;
    void *vm = ue_getters.get(&r->model);
    if (!voice_row_current(r, vm, ue_getters.get(&r->player))) return 0;
    unsigned char muted = 1, talking = 0;
    ue_getters.call(vm, r->muted, &muted);
    if (!muted) ue_getters.call(vm, r->talking, &talking);
    return talking != 0;
}

/* The initial menu can have neither entity nor endpoint IDs. Apply a
   saved block through the same action as the stock fireteam UI. Never
   undo a mute we found already present, or operate on a recycled row. */
static inline void voice_row_block(voice_row *r, int blocked) {
    if (!r->state || (!blocked && !r->muted_here)) return;
    void *vm = ue_getters.get(&r->model);
    if (!voice_row_current(r, vm, ue_getters.get(&r->player))) return;
    unsigned char muted = 0, allowed = 0;
    ue_getters.call(vm, r->muted, &muted);
    if (!!muted == !!blocked) {
        if (!blocked) r->muted_here = 0;
        return;
    }
    void *can = ue_getters.fn(vm, L"CanToggleMute");
    void *toggle = ue_getters.fn(vm, L"ToggleMute");
    if (!ue_getter(can, 1) || !toggle || *ue_getters.size(toggle) != 0 || *ue_getters.nargs(toggle) != 0 ||
        *ue_getters.ret(toggle) != UINT16_MAX) return;
    ue_getters.call(vm, can, &allowed);
    if (allowed) {
        ue_getters.call(vm, toggle, NULL);
        r->muted_here = blocked;
    }
}

static inline void voice_menu_speakers(const voice_row *rows, unsigned mine, unsigned blocked, voice_result *out) {
    for (unsigned i = 0; i < ROSTER_SEATS; i++) {
        unsigned bit = 1u << i;
        /* A matched Party control can be silent for a reason that the
           menu model doesn't expose, e.g. the listener setting volume 0. */
        if (((out->bound | blocked) & bit) || !voice_row_speaking(&rows[i])) continue;
        if (mine & bit) out->self |= bit;
        else out->shared |= bit;
    }
}

#endif
