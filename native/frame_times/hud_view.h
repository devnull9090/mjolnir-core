/* Objective markers, on the game thread. Camera locations and rotations
 * are UE5 vectors and rotators (three doubles each). A tracked objective
 * uses its root's weak reference to reach the actor, since a pooled actor
 * need not resolve through its own weak pointer. */
#pragma once
#include "../ue4ss_getters.h"

/* Optional, independent of the original camera/objective getters. Use the
 * reflected object property only to compare identities. A replacement
 * manager needs a fresh binding, even if the old one is still alive. */
typedef const int *(*hud_width_fn)(const void *);
typedef void *const *(*hud_object_fn)(void *, const void *, int);
static struct {
    ue_find_fn prop;
    hud_width_fn width;
    hud_object_fn object;
} hud_properties;

static __inline int hud_properties_resolve(void) {
    static int resolved;
    if (resolved) return resolved > 0;
    HMODULE m = GetModuleHandleA("UE4SS.dll");
    if (!m) return 0;
    hud_properties.prop = (ue_find_fn)GetProcAddress(m, "?GetPropertyByNameInChain@UObject@Unreal@RC@@QEAAPEAVFProperty@23@PEB_W@Z");
    hud_properties.width = (hud_width_fn)GetProcAddress(m, "?GetElementSize@FProperty@Unreal@RC@@QEBAAEBHXZ");
    hud_properties.object = (hud_object_fn)GetProcAddress(m,
        "?GetPropertyValueInContainer@?$TProperty@PEAVUObject@Unreal@RC@@VFObjectPropertyBase@23@@Unreal@RC@@QEAAAEBQEAVUObject@23@PEBXH@Z");
    resolved = hud_properties.prop && hud_properties.width && hud_properties.object ? 1 : -1;
    return resolved > 0;
}

typedef struct {
    ue_weak object, controller;
    uintptr_t actor_id;
    void *owner, *location, *rotation, *fov, *manager, *visible;
    uint32_t id;
} hud_binding;

typedef struct {
    double position[3], angles[3];
    float fov;
    unsigned char visible;
} hud_sample;

/* Two local cameras and a handful of objectives. Handles are generation
 * numbers, so recycling a slot cannot silently retarget an old marker. */
#define HUD_SLOTS 32
static hud_binding hud_bindings[HUD_SLOTS];
static uint32_t hud_next;

static uint32_t hud_store(hud_binding *b) {
    if (++hud_next == 0) ++hud_next;
    b->id = hud_next;
    hud_bindings[b->id % HUD_SLOTS] = *b;
    return b->id;
}

/* No actor_id means the object is a player camera manager. Otherwise
 * Lua supplies a component and its expected owner's identity together.
 * Never dereference the saved identity. */
static uint32_t hud_bind(void *object, uintptr_t actor_id) {
    if (!object) return 0;
    hud_binding b = {0};
    ue_getters.weak(&b.object, object);
    if (ue_getters.get(&b.object) != object) return 0;
    if (actor_id) {
        b.owner = ue_getters.fn(object, L"GetOwner");
        if (!ue_getter(b.owner, sizeof(void *))) return 0;
        void *actor = NULL;
        ue_getters.call(object, b.owner, &actor);
        if ((uintptr_t)actor != actor_id) return 0;
        b.actor_id = actor_id;
        b.location = ue_getters.fn(actor, L"K2_GetActorLocation");
    } else {
        b.location = ue_getters.fn(object, L"GetCameraLocation");
        b.rotation = ue_getters.fn(object, L"GetCameraRotation");
        b.fov = ue_getters.fn(object, L"GetFOVAngle");
        if (!ue_getter(b.rotation, 3 * sizeof(double)) || !ue_getter(b.fov, sizeof(float))) return 0;
    }
    if (!ue_getter(b.location, 3 * sizeof(double))) return 0;
    return hud_store(&b);
}

static int hud_current_camera(void *prop, void *pc, void *camera) {
    void *const *current = hud_properties.object(prop, pc, 0);
    return current && *current == camera;
}

static uint32_t hud_bind_camera(void *camera, void *pc) {
    if (!camera || !pc) return 0;
    ue_weak controller;
    ue_getters.weak(&controller, pc);
    if (ue_getters.get(&controller) != pc) return 0;
    void *prop = hud_properties.prop(pc, L"PlayerCameraManager");
    if (!prop || *hud_properties.width(prop) != sizeof(void *) || !hud_current_camera(prop, pc, camera)) return 0;
    uint32_t id = hud_bind(camera, 0);
    if (id) {
        hud_binding *b = &hud_bindings[id % HUD_SLOTS];
        b->controller = controller;
        b->manager = prop;
    }
    return id;
}

/* The prompt may outlive its HUD or be reassigned to another local seat. */
static uint32_t hud_bind_prompt(void *prompt, uintptr_t player_id) {
    if (!prompt || !player_id) return 0;
    hud_binding b = {0};
    ue_getters.weak(&b.object, prompt);
    if (ue_getters.get(&b.object) != prompt) return 0;
    b.owner = ue_getters.fn(prompt, L"GetOwningPlayer");
    b.visible = ue_getters.fn(prompt, L"IsVisible");
    if (!ue_getter(b.owner, sizeof(void *)) || !ue_getter(b.visible, 1)) return 0;
    void *player = NULL;
    ue_getters.call(prompt, b.owner, &player);
    if ((uintptr_t)player != player_id) return 0;
    b.actor_id = player_id;
    return hud_store(&b);
}

/* 0 unavailable, 1 visibility, 3 coordinates for an objective, 6 camera values.
 * Only the owning classes keep these native UFunctions alive. Resolve
 * the weak object and validate its owner before using any cached getter. */
static int hud_read(uint32_t id, hud_sample *out) {
    const hud_binding *b = &hud_bindings[id % HUD_SLOTS];
    if (!id || b->id != id) return 0;
    void *object = ue_getters.get(&b->object);
    if (!object) return 0;
    if (b->actor_id) {
        void *actor = NULL;
        ue_getters.call(object, b->owner, &actor);
        if ((uintptr_t)actor != b->actor_id) return 0;
        if (b->visible) {
            out->visible = 0;
            ue_getters.call(object, b->visible, &out->visible);
            return 1;
        }
        ue_getters.call(actor, b->location, out->position);
        return 3;
    }
    if (b->manager) {
        void *pc = ue_getters.get(&b->controller);
        if (!pc || !hud_current_camera(b->manager, pc, object)) return 0;
    }
    ue_getters.call(object, b->location, out->position);
    ue_getters.call(object, b->rotation, out->angles);
    ue_getters.call(object, b->fov, &out->fov);
    return 6;
}
