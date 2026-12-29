/* Third-person shield visibility, on the game thread only. Lua binds the
 * Spartan's two live components at setup. Subsequent reads need no Lua
 * property lookups. UE4SS supplies the reflection and weak-pointer APIs,
 * with no game offsets, simulation changes or extra hooks.
 *
 * A pooled biped can be live while its own weak pointer resolves to null.
 * The native components have working weak pointers. Resolve those first
 * and ask the damage component for its current owner. Never dereference a
 * saved actor address. */
#pragma once
#include "../ue4ss_getters.h"

typedef const int *(*shield_width_fn)(const void *);
typedef const int *(*shield_int_fn)(void *, const void *, int);
typedef unsigned char (*shield_bool_fn)(void *, const void *, int);

static struct {
    ue_find_fn prop;
    shield_width_fn width;
    shield_int_fn integer;
    shield_bool_fn boolean;
} shield_api;

static __inline int shield_resolve(void) {
    static int resolved;
    if (resolved) return resolved > 0;
    HMODULE m = GetModuleHandleA("UE4SS.dll");
    if (!m || !ue_getters_resolve()) return 0;
    resolved = -1;
#define SHIELD_LINK(type, field, name) if ((shield_api.field = (type)GetProcAddress(m, name)) == NULL) return 0
    SHIELD_LINK(ue_find_fn, prop, "?GetPropertyByNameInChain@UObject@Unreal@RC@@QEAAPEAVFProperty@23@PEB_W@Z");
    SHIELD_LINK(shield_width_fn, width, "?GetElementSize@FProperty@Unreal@RC@@QEBAAEBHXZ");
    SHIELD_LINK(shield_int_fn, integer,
                "?GetPropertyValueInContainer@?$TProperty@HVFNumericProperty@Unreal@RC@@@Unreal@RC@@QEAAAEBHPEBXH@Z");
    SHIELD_LINK(shield_bool_fn, boolean, "?GetPropertyValueInContainer@FBoolProperty@Unreal@RC@@QEAA_NPEBXH@Z");
#undef SHIELD_LINK
    resolved = 1;
    return 1;
}

/* The actor owns the components. Its class and the two native component
 * classes keep the property and function descriptors alive. An expired
 * binding or a slot that has since been reassigned returns unavailable. */
typedef struct {
    ue_weak damage, unit;
    uintptr_t identity;
    void *owner, *count, *hidden, *camo, *dead, *invisible, *vitality;
    uint32_t id;
} shield_binding;

#define SHIELD_SLOTS 128
static shield_binding shield_slots[SHIELD_SLOTS];
static uint32_t shield_next;

static uint32_t shield_bind(uintptr_t identity, void *damage, void *unit) {
    if (!identity || !damage || !unit) return 0;
    shield_binding s = {0};
    ue_getters.weak(&s.damage, damage);
    ue_getters.weak(&s.unit, unit);
    if (ue_getters.get(&s.damage) != damage || ue_getters.get(&s.unit) != unit) return 0;
    s.owner = ue_getters.fn(damage, L"GetOwner");
    if (!ue_getter(s.owner, sizeof(void *)) || ue_getters.fn(unit, L"GetOwner") != s.owner) return 0;
    void *a = NULL, *other = NULL;
    ue_getters.call(damage, s.owner, &a);
    ue_getters.call(unit, s.owner, &other);
    if ((uintptr_t)a != identity || other != a) return 0;
    s.identity = identity;
    s.count = shield_api.prop(a, L"GameplayCount");
    s.hidden = shield_api.prop(a, L"bHidden");
    s.camo = shield_api.prop(a, L"isActiveCamoActive");
    s.dead = ue_getters.fn(damage, L"IsDead");
    s.vitality = ue_getters.fn(damage, L"GetShieldVitality");
    s.invisible = ue_getters.fn(unit, L"IsActiveCamouflageActive");
    if (!s.count || *shield_api.width(s.count) != sizeof(int) || !s.hidden || *shield_api.width(s.hidden) != 1 ||
        !s.camo || *shield_api.width(s.camo) != 1 || !ue_getter(s.dead, 1) || !ue_getter(s.invisible, 1) ||
        !ue_getter(s.vitality, sizeof(float))) return 0;
    if (++shield_next == 0) ++shield_next;
    s.id = shield_next;
    shield_slots[s.id % SHIELD_SLOTS] = s;
    return s.id;
}

/* -1 unavailable (use the Lua path), 0 hidden, 1 visible. Read vitality
 * only on actual hits, never during a fade or an idle check. */
static int shield_read(uint32_t id, float *vitality) {
    const shield_binding *s = &shield_slots[id % SHIELD_SLOTS];
    if (!id || s->id != id) return -1;
    void *d = ue_getters.get(&s->damage), *u = ue_getters.get(&s->unit), *a = NULL, *other = NULL;
    if (!d || !u) return -1;
    ue_getters.call(d, s->owner, &a);
    ue_getters.call(u, s->owner, &other);
    if ((uintptr_t)a != s->identity || other != a) return -1;
    if (*shield_api.integer(s->count, a, 0) <= 0 || shield_api.boolean(s->hidden, a, 0) ||
        shield_api.boolean(s->camo, a, 0)) return 0;
    unsigned char dead = 0, cloaked = 0;
    ue_getters.call(d, s->dead, &dead);
    if (dead) return 0;
    ue_getters.call(u, s->invisible, &cloaked);
    if (cloaked) return 0;
    if (vitality) ue_getters.call(d, s->vitality, vitality);
    return 1;
}
