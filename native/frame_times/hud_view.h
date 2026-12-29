/* Objective markers, on the game thread. Camera locations and rotations
 * are UE5 vectors and rotators (three doubles each). A tracked objective
 * uses its root's weak reference to reach the actor, since a pooled actor
 * need not resolve through its own weak pointer. */
#pragma once
#include "../ue4ss_getters.h"

typedef struct {
    ue_weak object;
    uintptr_t actor_id;
    void *owner, *location, *rotation, *fov;
    uint32_t id;
} hud_binding;

typedef struct {
    double position[3], angles[3];
    float fov;
} hud_sample;

/* Two local cameras and a handful of objectives. Handles are generation
 * numbers, so recycling a slot cannot silently retarget an old marker. */
#define HUD_SLOTS 32
static hud_binding hud_bindings[HUD_SLOTS];
static uint32_t hud_next;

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
    if (++hud_next == 0) ++hud_next;
    b.id = hud_next;
    hud_bindings[b.id % HUD_SLOTS] = b;
    return b.id;
}

/* 0 unavailable, 3 coordinates for an objective, 6 values for a camera.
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
        ue_getters.call(actor, b->location, out->position);
        return 3;
    }
    ue_getters.call(object, b->location, out->position);
    ue_getters.call(object, b->rotation, out->angles);
    ue_getters.call(object, b->fov, &out->fov);
    return 6;
}
