/* Built by native/map_registry/test-helmet.ps1. Supply the UE4SS calls
 * locally so the reader's lifetime checks run on CI without the game. */
#include "../../native/map_registry/shield_reader.h"
#include <assert.h>
#include <stdio.h>
#include <wchar.h>

typedef struct {
    int count;
    unsigned char hidden, camo, dead, invisible;
    float vitality;
} actor;

typedef struct {
    actor *owner;
    uint32_t slot, serial;
} component;

static actor player = {1, 0, 0, 0, 0, 1.25f}, other;
static component damage = {&player, 0, 1}, unit = {&player, 1, 1};
static int vitality_reads;

static void *weak(ue_weak *out, const void *object) {
    const component *c = object;
    *out = ((uint64_t)c->serial << 32) | c->slot;
    return out;
}
static void *resolve(const ue_weak *key) {
    component *c = (uint32_t)*key == 0 ? &damage : &unit;
    return c->serial == (*key >> 32) ? c : NULL;
}

typedef struct {
    const wchar_t *name;
    int width;
    uint16_t bytes, offset;
    uint8_t args;
} field;
static field count = {L"GameplayCount", 4}, hidden = {L"bHidden", 1}, camo = {L"isActiveCamoActive", 1};
static field owner = {L"GetOwner", 0, sizeof(void *), 0, 1}, dead = {L"IsDead", 0, 1, 0, 1};
static field invisible = {L"IsActiveCamouflageActive", 0, 1, 0, 1}, vitality = {L"GetShieldVitality", 0, 4, 0, 1};
static void *find(void *object, const wchar_t *name) {
    field *fields[] = {&count, &hidden, &camo, &owner, &dead, &invisible, &vitality};
    assert(object == &player || object == &damage || object == &unit);
    for (size_t i = 0; i < sizeof(fields) / sizeof(fields[0]); i++)
        if (!wcscmp(fields[i]->name, name)) return fields[i];
    return NULL;
}
static const uint16_t *size_of(const void *fn) { return &((const field *)fn)->bytes; }
static const uint16_t *offset(const void *fn) { return &((const field *)fn)->offset; }
static const uint8_t *args(const void *fn) { return &((const field *)fn)->args; }
static const int *width(const void *f) { return &((const field *)f)->width; }
static const int *integer(void *p, const void *a, int i) {
    assert(p == &count && a == &player && i == 0);
    return &player.count;
}
static unsigned char read_bool(void *p, const void *a, int i) {
    assert((p == &hidden || p == &camo) && a == &player && i == 0);
    return p == &hidden ? player.hidden : player.camo;
}
static void call(void *c, void *fn, void *out) {
    if (fn == &owner) *(void **)out = ((component *)c)->owner;
    else if (fn == &dead && c == &damage) *(unsigned char *)out = player.dead;
    else if (fn == &invisible && c == &unit) *(unsigned char *)out = player.invisible;
    else {
        assert(fn == &vitality && c == &damage);
        vitality_reads++;
        *(float *)out = player.vitality;
    }
}

static uint32_t bind_player(void) { return shield_bind((uintptr_t)&player, &damage, &unit); }

int main(void) {
    ue_getters.weak = weak;
    ue_getters.get = resolve;
    shield_api.prop = ue_getters.fn = find;
    ue_getters.size = size_of;
    ue_getters.ret = offset;
    ue_getters.nargs = args;
    shield_api.width = width;
    shield_api.integer = integer;
    shield_api.boolean = read_bool;
    ue_getters.call = call;
    assert(shield_read(0, NULL) < 0 && shield_read(1, NULL) < 0);
    assert(!shield_bind(0, &damage, &unit) && !shield_bind((uintptr_t)&player, NULL, &unit));
    unit.owner = &other;
    assert(!bind_player());
    unit.owner = &player;
    hidden.width = 4;
    assert(!bind_player());
    hidden.width = 1;
    vitality.bytes = 8;
    assert(!bind_player());
    vitality.bytes = 4;
    dead.args = 2;
    assert(!bind_player());
    dead.args = 1;
    invisible.offset = 1;
    assert(!bind_player());
    invisible.offset = 0;
    uint32_t id = bind_player();
    assert(id && shield_read(id, NULL) == 1 && vitality_reads == 0);
    float value = -1;
    assert(shield_read(id, &value) == 1 && value == 1.25f && vitality_reads == 1);
    unsigned char *flags[] = {&player.hidden, &player.camo, &player.dead, &player.invisible};
    for (size_t i = 0; i < sizeof(flags) / sizeof(flags[0]); i++) {
        *flags[i] = 1;
        assert(shield_read(id, &value) == 0);
        *flags[i] = 0;
    }
    player.count = 0;
    assert(shield_read(id, &value) == 0 && vitality_reads == 1);
    player.count = 1;
    damage.owner = &other;
    assert(shield_read(id, NULL) < 0);
    damage.owner = &player;
    unit.owner = &other;
    assert(shield_read(id, NULL) < 0);
    unit.owner = &player;
    damage.serial++;
    assert(shield_read(id, NULL) < 0);
    id = bind_player();
    unit.serial++;
    assert(shield_read(id, NULL) < 0);
    id = bind_player();
    for (int i = 0; i < SHIELD_SLOTS; i++) assert(bind_player());
    assert(shield_read(id, NULL) < 0);
    assert(shield_read(shield_next, NULL) == 1);
    puts("Shield reader: signatures, visibility, component lifetimes and slot reuse passed");
    return 0;
}
