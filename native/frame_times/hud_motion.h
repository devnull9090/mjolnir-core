/* Only the HUD's own UMG widgets, on the game thread. Lua decides which
 * fields changed. Send them together, using the same UFunctions as Lua
 * so that layout, invalidation and DPI conversion still belong to UMG. */
#pragma once
#include "../ue4ss_getters.h"
#include <math.h>

typedef struct { double x, y; } hud_vector;
typedef struct { hud_vector xy; unsigned char remove_dpi; } hud_screen_position;
typedef struct { float r, g, b, a; } hud_colour;

typedef struct {
    uint32_t id;
    ue_weak widget, child, words, icon;
    void *move, *fade, *translate, *rotate, *visibility, *shade;
} hud_widgets;

/* Separate generations from camera/objective handles. A binding is
 * either a feed edge with its fill or a marker with its three children. */
#define HUD_WIDGET_SLOTS 64
static hud_widgets hud_groups[HUD_WIDGET_SLOTS];
static uint32_t hud_group_next;

static int hud_weak(ue_weak *key, void *object) {
    if (!object) return 0;
    ue_getters.weak(key, object);
    return ue_getters.get(key) == object;
}

static void *hud_setter(void *object, const wchar_t *name, unsigned bytes, unsigned args) {
    void *fn = ue_getters.fn(object, name);
    return fn && *ue_getters.size(fn) == bytes && *ue_getters.nargs(fn) == args &&
           *ue_getters.ret(fn) == UINT16_MAX ? fn : NULL;
}

static uint32_t hud_bind_widgets(void *widget, void *child, void *words, void *icon) {
    hud_widgets g = {0};
    if (!hud_weak(&g.widget, widget) || !hud_weak(&g.child, child)) return 0;
    g.fade = hud_setter(widget, L"SetRenderOpacity", sizeof(float), 1);
    if (!g.fade) return 0;
    if (words || icon) {
        if (!hud_weak(&g.words, words) || !hud_weak(&g.icon, icon)) return 0;
        /* GetParmsSize ends at the bool, before the struct's tail padding. */
        g.move = hud_setter(widget, L"SetPositionInViewport", sizeof(hud_vector) + 1, 2);
        g.translate = hud_setter(child, L"SetRenderTranslation", sizeof(hud_vector), 1);
        g.rotate = hud_setter(child, L"SetRenderTransformAngle", sizeof(float), 1);
        g.visibility = hud_setter(child, L"SetVisibility", 1, 1);
        if (!g.move || !g.translate || !g.rotate || !g.visibility ||
            ue_getters.fn(words, L"SetRenderTranslation") != g.translate) return 0;
    } else {
        g.move = hud_setter(widget, L"SetRenderTranslation", sizeof(hud_vector), 1);
        g.shade = hud_setter(child, L"SetBrushColor", sizeof(hud_colour), 1);
        if (!g.move || !g.shade) return 0;
    }
    if (++hud_group_next == 0) ++hud_group_next;
    g.id = hud_group_next;
    hud_groups[g.id % HUD_WIDGET_SLOTS] = g;
    return g.id;
}

/* A nil Lua argument becomes NAN for an unchanged value. Check the
 * entire group before any setter, even on a frame without motion. */
static int hud_move_waypoint(uint32_t id, double x, double y, double alpha, double visibility,
                             double dx, double dy, double angle, double label_y) {
    const hud_widgets *g = &hud_groups[id % HUD_WIDGET_SLOTS];
    if (!id || g->id != id || !g->rotate) return 0;
    void *widget = ue_getters.get(&g->widget), *arrow = ue_getters.get(&g->child);
    void *words = ue_getters.get(&g->words);
    if (!widget || !arrow || !words || !ue_getters.get(&g->icon)) return 0;
    if (!isnan(x)) {
        hud_screen_position at = {{x, y}, 1};
        ue_getters.call(widget, g->move, &at);
    }
    if (!isnan(visibility)) {
        unsigned char mode = (unsigned char)visibility;
        ue_getters.call(arrow, g->visibility, &mode);
    }
    if (!isnan(angle)) {
        hud_vector offset = {dx, dy};
        float degrees = (float)angle;
        ue_getters.call(arrow, g->translate, &offset);
        ue_getters.call(arrow, g->rotate, &degrees);
    }
    if (!isnan(label_y)) {
        hud_vector offset = {0, label_y};
        ue_getters.call(words, g->translate, &offset);
    }
    if (!isnan(alpha)) {
        float opacity = (float)alpha;
        ue_getters.call(widget, g->fade, &opacity);
    }
    return 1;
}

static int hud_move_row(uint32_t id, double x, double y, double alpha, double r, double green, double b, double a) {
    const hud_widgets *g = &hud_groups[id % HUD_WIDGET_SLOTS];
    if (!id || g->id != id || !g->shade) return 0;
    void *edge = ue_getters.get(&g->widget), *fill = ue_getters.get(&g->child);
    if (!edge || !fill) return 0;
    if (!isnan(x)) {
        hud_vector offset = {x, y};
        ue_getters.call(edge, g->move, &offset);
    }
    if (!isnan(alpha)) {
        float opacity = (float)alpha;
        ue_getters.call(edge, g->fade, &opacity);
    }
    if (!isnan(r)) {
        hud_colour colour = {(float)r, (float)green, (float)b, (float)a};
        ue_getters.call(fill, g->shade, &colour);
    }
    return 1;
}
