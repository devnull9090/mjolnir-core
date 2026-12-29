/* Stand-ins for UE4SS so the HUD reader can run in a build without UE. */
#include "../../native/frame_times/hud_view.h"
#include "../../native/frame_times/hud_motion.h"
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
static method player = {L"GetOwningPlayer", sizeof(void *), 0, 1};
static method visible = {L"IsVisible", 1, 0, 1};

static int manager, root, actor, other, pc, prompt;
static void *parent = &actor;
static void *current = &manager, *owning = &pc;
static int width = sizeof(void *);
static unsigned char shown;
static ue_weak camera_key = 1, root_key = 2, controller_key = 3, prompt_key = 4;
static unsigned lookups, reads;

static void *make_weak(ue_weak *out, const void *o) {
    *out = o == &manager ? camera_key : o == &root ? root_key :
           o == &pc ? controller_key : o == &prompt ? prompt_key : 0;
    return out;
}
static void *get_weak(const ue_weak *key) {
    return *key == camera_key ? &manager : *key == root_key ? &root :
           *key == controller_key ? &pc : *key == prompt_key ? &prompt : NULL;
}
static void *property(void *o, const wchar_t *name) {
    lookups++;
    return o == &pc && !wcscmp(name, L"PlayerCameraManager") ? &current : NULL;
}
static const int *element_size(const void *prop) {
    assert(prop == &current);
    return &width;
}
static void *const *value(void *prop, const void *o, int index) {
    assert(prop == &current && o == &pc && index == 0);
    return &current;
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
    if (o == &prompt && !wcscmp(name, player.name)) return &player;
    if (o == &prompt && !wcscmp(name, visible.name)) return &visible;
    return NULL;
}
static const uint16_t *size_of(const void *f) { return &((const method *)f)->size; }
static const uint16_t *offset(const void *f) { return &((const method *)f)->offset; }
static const uint8_t *count(const void *f) { return &((const method *)f)->count; }
static void call(void *o, void *fn, void *out) {
    if (fn == &player) {
        assert(o == &prompt);
        *(void **)out = owning;
        return;
    }
    if (fn == &visible) {
        assert(o == &prompt);
        *(unsigned char *)out = shown;
        return;
    }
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

/* Record the exact UMG arguments. An expired child must stop the whole
 * update before even the first call on a still-live parent. */
static method position = {L"SetPositionInViewport", 17, UINT16_MAX, 2};
static method translation = {L"SetRenderTranslation", 16, UINT16_MAX, 1};
static method angle = {L"SetRenderTransformAngle", 4, UINT16_MAX, 1};
static method visibility = {L"SetVisibility", 1, UINT16_MAX, 1};
static method opacity = {L"SetRenderOpacity", 4, UINT16_MAX, 1};
static method brush = {L"SetBrushColor", 16, UINT16_MAX, 1};
static int widget, arrow, words, icon, edge, fill;
static void *retired;
static unsigned writes;

static void *widget_key(ue_weak *out, const void *o) {
    *out = (uintptr_t)o;
    return out;
}
static void *widget_get(const ue_weak *key) {
    void *o = (void *)(uintptr_t)*key;
    return o == retired ? NULL : o;
}
static void *widget_find(void *o, const wchar_t *name) {
    lookups++;
    if (o == &widget && !wcscmp(name, position.name)) return &position;
    if ((o == &widget || o == &edge) && !wcscmp(name, opacity.name)) return &opacity;
    if ((o == &arrow || o == &words || o == &edge) && !wcscmp(name, translation.name)) return &translation;
    if (o == &arrow && !wcscmp(name, angle.name)) return &angle;
    if (o == &arrow && !wcscmp(name, visibility.name)) return &visibility;
    if (o == &fill && !wcscmp(name, brush.name)) return &brush;
    return NULL;
}
static void widget_call(void *o, void *fn, void *in) {
    writes++;
    if (fn == &position) {
        hud_screen_position *p = in;
        assert(o == &widget && p->xy.x == 192.5 && p->xy.y == 24 && p->remove_dpi == 1);
    } else if (fn == &translation) {
        hud_vector *v = in;
        if (o == &words) assert(v->x == 0 && v->y == -200);
        else assert((o == &arrow || o == &edge) && v->x == -3 && v->y == 4);
    } else if (fn == &angle) {
        assert(o == &arrow && *(float *)in == -90);
    } else if (fn == &visibility) {
        assert(o == &arrow && *(unsigned char *)in == 4);
    } else if (fn == &opacity) {
        assert((o == &widget || o == &edge) && *(float *)in == 0.25f);
    } else {
        hud_colour *c = in;
        assert(fn == &brush && o == &fill && c->r == 1 && c->g == 0 && c->b == .25f && c->a == .75f);
    }
}
static void test_motion(void) {
    ue_getters.weak = widget_key;
    ue_getters.get = widget_get;
    ue_getters.fn = widget_find;
    ue_getters.call = widget_call;
    assert(!hud_bind_widgets(&widget, &arrow, &words, NULL));
    position.size = 24;
    assert(!hud_bind_widgets(&widget, &arrow, &words, &icon));
    position.size = 17;
    angle.count = 2;
    assert(!hud_bind_widgets(&widget, &arrow, &words, &icon));
    angle.count = 1;
    brush.offset = 0;
    assert(!hud_bind_widgets(&edge, &fill, NULL, NULL));
    brush.offset = UINT16_MAX;
    uint32_t marker = hud_bind_widgets(&widget, &arrow, &words, &icon);
    uint32_t row = hud_bind_widgets(&edge, &fill, NULL, NULL);
    unsigned before = lookups;
    assert(marker && row);
    assert(hud_move_waypoint(marker, 192.5, 24, .25, 4, -3, 4, -90, -200) && writes == 6);
    assert(hud_move_waypoint(marker, NAN, NAN, NAN, NAN, NAN, NAN, NAN, NAN) && writes == 6);
    assert(hud_move_row(row, -3, 4, .25, 1, 0, .25, .75) && writes == 9);
    assert(hud_move_row(row, NAN, NAN, .25, NAN, NAN, NAN, NAN) && writes == 10);
    assert(!hud_move_waypoint(row, 192.5, 24, .25, 4, -3, 4, -90, -200));
    assert(!hud_move_row(marker, -3, 4, .25, 1, 0, .25, .75));
    retired = &icon;
    assert(!hud_move_waypoint(marker, 192.5, 24, .25, 4, -3, 4, -90, -200));
    retired = &fill;
    assert(!hud_move_row(row, -3, 4, .25, 1, 0, .25, .75));
    assert(!hud_bind_widgets(&edge, &fill, NULL, NULL));
    assert(writes == 10 && lookups == before);
    retired = NULL;
    for (int i = 0; i < HUD_WIDGET_SLOTS; i++) assert(hud_bind_widgets(&edge, &fill, NULL, NULL));
    assert(!hud_move_row(row, -3, 4, .25, 1, 0, .25, .75) && writes == 10);
}

int main(void) {
    ue_getters.weak = make_weak;
    ue_getters.get = get_weak;
    ue_getters.fn = find;
    ue_getters.size = size_of;
    ue_getters.ret = offset;
    ue_getters.nargs = count;
    ue_getters.call = call;
    hud_properties.prop = property;
    hud_properties.width = element_size;
    hud_properties.object = value;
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
    camera_key += 10;
    root_key += 10;
    assert(!hud_read(a, &out) && !hud_read(b, &out) && reads == 4);
    width = 4;
    assert(!hud_bind_camera(&manager, &pc));
    width = sizeof(void *);
    assert(!hud_bind_camera(&manager, &other) && !hud_bind_camera(&other, &pc));
    uint32_t c = hud_bind_camera(&manager, &pc);
    before = lookups;
    assert(c && hud_read(c, &out) == 6 && lookups == before && reads == 7);
    current = &other;
    assert(!hud_read(c, &out) && !hud_bind_camera(&manager, &pc) && reads == 7);
    current = &manager;
    controller_key += 10;
    assert(!hud_read(c, &out) && reads == 7);
    assert(!hud_bind_prompt(&manager, (uintptr_t)&pc) && !hud_bind_prompt(&prompt, (uintptr_t)&other));
    visible.size = 4;
    assert(!hud_bind_prompt(&prompt, (uintptr_t)&pc));
    visible.size = 1;
    uint32_t p = hud_bind_prompt(&prompt, (uintptr_t)&pc);
    before = lookups;
    assert(p && hud_read(p, &out) == 1 && !out.visible);
    shown = 1;
    assert(hud_read(p, &out) == 1 && out.visible && lookups == before);
    owning = &other;
    assert(!hud_read(p, &out));
    owning = &pc;
    prompt_key += 10;
    assert(!hud_read(p, &out));
    a = hud_bind(&manager, 0);
    for (int i = 0; i < HUD_SLOTS; i++) assert(hud_bind(&manager, 0));
    assert(!hud_read(a, &out) && hud_read(hud_next, &out) == 6);
    test_motion();
    puts("HUD cameras, objectives, prompt ownership, widget updates and weak lifetimes passed");
    return 0;
}
