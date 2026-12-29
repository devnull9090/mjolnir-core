/* Stand-ins for UE4SS so the HUD reader can run in a build without UE. */
#include "../../native/frame_times/hud_view.h"
#include <assert.h>
#include <stdio.h>
#include <wchar.h>

typedef struct {
    const wchar_t *name;
    uint16_t size, offset;
    uint8_t count;
} method;
static method camera = {L"GetCameraLocation", 24, 0, 1};
static method facing = {L"GetCameraRotation", 24, 0, 1};
static method fov = {L"GetFOVAngle", 4, 0, 1};
static method owner = {L"GetOwner", sizeof(void *), 0, 1};
static method location = {L"K2_GetActorLocation", 24, 0, 1};

static int manager, root, actor, other;
static void *parent = &actor;
static ue_weak camera_key = 1, root_key = 2;
static unsigned lookups, reads;

static void *make_weak(ue_weak *out, const void *o) {
    *out = o == &manager ? camera_key : o == &root ? root_key : 0;
    return out;
}
static void *get_weak(const ue_weak *key) {
    return *key == camera_key ? &manager : *key == root_key ? &root : NULL;
}
static void *find(void *o, const wchar_t *name) {
    lookups++;
    if (o == &manager) {
        if (!wcscmp(name, camera.name)) return &camera;
        if (!wcscmp(name, facing.name)) return &facing;
        if (!wcscmp(name, fov.name)) return &fov;
    }
    if (o == &root && !wcscmp(name, owner.name)) return &owner;
    if (o == &actor && !wcscmp(name, location.name)) return &location;
    return NULL;
}
static const uint16_t *size_of(const void *f) { return &((const method *)f)->size; }
static const uint16_t *offset(const void *f) { return &((const method *)f)->offset; }
static const uint8_t *count(const void *f) { return &((const method *)f)->count; }
static void call(void *o, void *fn, void *out) {
    if (fn == &owner) {
        assert(o == &root);
        *(void **)out = parent;
        return;
    }
    reads++;
    if (fn == &fov) {
        assert(o == &manager);
        *(float *)out = 86.5f;
        return;
    }
    assert((o == &actor && fn == &location) || (o == &manager && (fn == &camera || fn == &facing)));
    double *v = out;
    v[0] = fn == &facing ? -22.25 : fn == &camera ? 1111.5 : -3333.75;
    v[1] = fn == &facing ? 170.25 : 4.25;
    v[2] = 11.75;
}
int main(void) {
    ue_getters.weak = make_weak;
    ue_getters.get = get_weak;
    ue_getters.fn = find;
    ue_getters.size = size_of;
    ue_getters.ret = offset;
    ue_getters.nargs = count;
    ue_getters.call = call;
    hud_sample out;
    assert(!hud_read(0, &out) && !hud_read(1, &out));
    assert(!hud_bind(NULL, 0) && !hud_bind(&actor, 0) && !hud_bind(&root, 0));
    assert(!hud_bind(&root, (uintptr_t)&other) && !hud_bind(&manager, (uintptr_t)&actor));
    camera.size = 12;
    assert(!hud_bind(&manager, 0));
    camera.size = 24;
    facing.offset = 4;
    assert(!hud_bind(&manager, 0));
    facing.offset = 0;
    fov.count = 2;
    assert(!hud_bind(&manager, 0));
    fov.count = 1;
    location.size = 16;
    assert(!hud_bind(&root, (uintptr_t)&actor));
    location.size = 24;
    uint32_t a = hud_bind(&manager, 0), b = hud_bind(&root, (uintptr_t)&actor);
    unsigned before = lookups;
    assert(a && b && a != b && reads == 0);
    assert(hud_read(a, &out) == 6 && out.position[0] == 1111.5 && out.position[2] == 11.75);
    assert(out.angles[0] == -22.25 && out.angles[1] == 170.25 && out.fov == 86.5f);
    assert(hud_read(b, &out) == 3 && out.position[0] == -3333.75 && out.position[1] == 4.25);
    assert(before == lookups && reads == 4);
    parent = &other;
    assert(!hud_read(b, &out));
    parent = NULL;
    assert(!hud_read(b, &out));
    parent = &actor;
    camera_key += 2;
    root_key += 2;
    assert(!hud_read(a, &out) && !hud_read(b, &out) && reads == 4);
    a = hud_bind(&manager, 0);
    for (int i = 0; i < HUD_SLOTS; i++) assert(hud_bind(&manager, 0));
    assert(!hud_read(a, &out) && hud_read(hud_next, &out) == 6);
    puts("HUD camera and objective getters, ownership and weak lifetimes passed");
    return 0;
}
