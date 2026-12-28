/* Spatial runtime for MJOLNIRLevelLoader on the simulation thread.
 * Portable C11, data-only (no Windows or game headers), clean at /W4 /WX so
 * test_spatial.c can run the full engine over synthetic worlds and snapshots.
 *
 * Evaluates in Unreal centimetres (the frame roster_core.h emits):
 *  - kill_floor scalar height;
 *  - hard & soft kill volumes, exempting overlapping is_safe volumes;
 *  - dynamic trigger_volumes occupancy + enter/exit edge events (all 16 seats);
 *  - soft_ceilings (solid plane pushback & soft_kill ceilings);
 *  - Halo 2 aircraft height and spherical limits for local pilots;
 *  - zone-set seam AABBs with hysteresis suppression & bidirectional latching;
 *  - tightest-volume BSP cluster containment + convex weather polyhedra.
 */
#ifndef MJOLNIR_SPATIAL_CORE_H
#define MJOLNIR_SPATIAL_CORE_H

#include "roster_core.h"
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define SPATIAL_VERSION 1
#define SPATIAL_MAX_VOLUMES 256
#define SPATIAL_MAX_SOFT_CEILINGS 64
#define SPATIAL_MAX_PLANES 4096
#define SPATIAL_MAX_CEIL_TRIS 2048
#define SPATIAL_MAX_ZONES 32
#define SPATIAL_MAX_SEAMS 128
#define SPATIAL_MAX_CLUSTERS 512
#define SPATIAL_MAX_WPOLYS 64
#define SPATIAL_MAX_EVENTS 256
#define SPATIAL_NAME_LEN 64
#define SPATIAL_PACKED_HEADER 39
#define SPATIAL_PACKED_MAX 4096
#define SPATIAL_FAR 100000000.0f

#define SPATIAL_RETRY_SECONDS 3.0f
#define SPATIAL_SOFT_KILL_SECONDS 10.0f
#define SPATIAL_EYE_OFFSET_CM 150.0f

enum {
    SPATIAL_VOL_KILL = 1,
    SPATIAL_VOL_SAFE = 2,
    SPATIAL_VOL_SOFT_KILL = 4,
    SPATIAL_VOL_KILL_ENABLED = 8,
    SPATIAL_VOL_TRIGGER = 16,
    SPATIAL_VOL_SAFE_BOUNDARY = 32
};

enum {
    SPATIAL_SHAPE_BOX = 0,
    SPATIAL_SHAPE_SPHERE = 1,
    SPATIAL_SHAPE_CYLINDER = 2
};

enum {
    SPATIAL_CEIL_PUSH = 0,
    SPATIAL_CEIL_KILL = 1,
    SPATIAL_CEIL_SLIP = 2
};

enum {
    SPATIAL_EV_ENTER = 1,
    SPATIAL_EV_EXIT = 2
};

enum {
    SPATIAL_FLAG_HAS_ZONE = 1,
    SPATIAL_FLAG_HAS_CLUSTER = 2,
    SPATIAL_FLAG_HAS_CLUSTER_BSP = 4,
    SPATIAL_FLAG_WEATHER_MASKED = 8,
    SPATIAL_FLAG_HAS_WPOLY = 16
};

typedef struct {
    int32_t index;
    uint8_t flags;
    uint8_t shape;
    float pos[3], fwd[3], left[3], up[3], ext[3];
    float radius, top, bottom;
    char name[SPATIAL_NAME_LEN];
    char folded[SPATIAL_NAME_LEN];
} spatial_volume;

typedef struct {
    uint8_t kind;
    uint16_t first_plane;
    uint16_t plane_count;
    uint16_t first_tri;
    uint16_t tri_count;
    char name[SPATIAL_NAME_LEN];
} spatial_ceiling;

typedef struct {
    int32_t index;
    uint32_t bsp_mask;
} spatial_zone;

typedef struct {
    int32_t index;
    int32_t from_zone;
    int32_t to_zone;
    uint8_t bidirectional;
    float hyst_cm;
    float bmin[3], bmax[3];
} spatial_seam;

typedef struct {
    int32_t index;
    int32_t bsp_index;
    uint8_t has_bsp;
    float bmin[3], bmax[3];
    float volume;
} spatial_cluster;

typedef struct {
    int32_t index;
    int32_t bsp_index;
    uint8_t has_bsp;
    uint8_t has_bounds;
    uint16_t first_plane;
    uint16_t plane_count;
    float bmin[3], bmax[3];
} spatial_wpoly;

/* Absolute Unreal centimetres, like the seated player's roster position. */
typedef struct {
    int has_floor, has_ceiling;
    float floor, ceiling, radius, center[3];
} spatial_flight;

typedef struct {
    float origin[3];
    spatial_flight flight;
    uint8_t has_floor;
    float floor_z;
    uint8_t has_init_zone;
    int32_t init_zone;
    uint8_t has_safe_boundary;
    int vol_count;
    int ceil_count;
    int ceil_tri_count;
    int zone_count;
    int seam_count;
    int cluster_count;
    int wpoly_count;
    int plane_count;
    spatial_volume vols[SPATIAL_MAX_VOLUMES];
    spatial_ceiling ceils[SPATIAL_MAX_SOFT_CEILINGS];
    spatial_zone zones[SPATIAL_MAX_ZONES];
    spatial_seam seams[SPATIAL_MAX_SEAMS];
    spatial_cluster clusters[SPATIAL_MAX_CLUSTERS];
    spatial_wpoly wpolys[SPATIAL_MAX_WPOLYS];
    float planes[SPATIAL_MAX_PLANES][4];
    float ceil_tris[SPATIAL_MAX_CEIL_TRIS][13];
} spatial_world;

typedef struct {
    uint16_t vol_slot;
    uint8_t kind;
    uint8_t seat_index;
    uint32_t unit_handle;
} spatial_event;

typedef struct {
    uint16_t salt;
    uint8_t has_soft;
    uint8_t has_killed;
    int32_t soft_since_tick;
    int32_t killed_at_tick;
} spatial_seat_state;

typedef struct {
    spatial_seat_state seats[ROSTER_SEATS];
    uint16_t vol_occ[SPATIAL_MAX_VOLUMES];
    uint32_t seat_units[ROSTER_SEATS];
    uint8_t has_active_zone;
    int32_t active_zone;
    uint32_t active_bsp_mask;
    uint8_t seam_latched[SPATIAL_MAX_SEAMS];
    uint8_t has_cluster;
    int32_t cluster_idx;
    int32_t cluster_bsp;
    uint8_t has_cluster_bsp;
    uint8_t weather_masked;
    uint8_t has_wpoly;
    int32_t wpoly_idx;
    uint16_t local_soft_rem_ds;
    uint32_t generation;
    int32_t last_tick;
    int event_count;
    spatial_event events[SPATIAL_MAX_EVENTS];
} spatial_state;

typedef struct {
    uint16_t kill_mask;
    uint16_t push_mask;
    float push_normal[ROSTER_SEATS][3];
    float push_pen[ROSTER_SEATS];
} spatial_actions;

static inline void spatial_fold_name(const char *src, char *dst, size_t cap) {
    if (!cap) return;
    size_t i = 0;
    if (src) {
        for (; src[i] && i + 1 < cap; i++) {
            unsigned char c = (unsigned char)src[i];
            if (c == ' ' || c == '\t' || c == '-')
                dst[i] = '_';
            else if (c >= 'A' && c <= 'Z')
                dst[i] = (char)(c + ('a' - 'A'));
            else
                dst[i] = (char)c;
        }
    }
    dst[i] = 0;
}

static inline void spatial_copy_name(const char *src, char *dst, size_t cap) {
    if (!cap) return;
    size_t i = 0;
    if (src) {
        for (; src[i] && i + 1 < cap; i++) dst[i] = src[i];
    }
    dst[i] = 0;
}

static inline int spatial_has_flight(const spatial_flight *f) {
    return f->has_floor || f->has_ceiling || f->radius > 0.0f;
}

/* Lua sends optional floor, ceiling, radius and centre after the host
   flag. A missing number comes through as NaN. Only the source BSP uses
   zero to mean unset, before its translation into level coordinates. */
static inline void spatial_set_flight(spatial_world *w, const float limits[6]) {
    spatial_flight *f = &w->flight;
    memset(f, 0, sizeof *f);
    f->has_floor = isfinite(limits[0]) && fabsf(limits[0]) <= SPATIAL_FAR;
    f->has_ceiling = isfinite(limits[1]) && fabsf(limits[1]) <= SPATIAL_FAR;
    if (f->has_floor && f->has_ceiling && limits[0] >= limits[1]) {
        f->has_floor = f->has_ceiling = 0;
        return;
    }
    if (f->has_floor) f->floor = limits[0] + w->origin[2];
    if (f->has_ceiling) f->ceiling = limits[1] + w->origin[2];
    if (limits[2] > 0.0f && limits[2] <= SPATIAL_FAR && roster_vector_ok(limits + 3, SPATIAL_FAR)) {
        f->radius = limits[2];
        for (int k = 0; k < 3; k++) f->center[k] = limits[3 + k] + w->origin[k];
    }
}

/* Halo 2's soft boundary is a spring. Each world unit outside adds
   6 wu/s² towards the boundary. Each active limit retains 30% of vertical
   speed over a second. Crossing both applies the height response first.
   Return a simulation velocity in wu/s, or 0 to leave the vehicle alone. */
static inline int spatial_flight_velocity(const spatial_flight *f, const roster_seat *s, int live_aircraft,
                                          float dt, float out[3]) {
    const int pilot = ROSTER_ALIVE | ROSTER_SEATED | ROSTER_LOCAL;
    if (!live_aircraft || (s->flags & pilot) != pilot || s->placed_by == s->unit
        || s->placed_by == UINT32_MAX || !isfinite(dt) || dt <= 0.0f) return 0;
    float height = 0.0f;
    if (f->has_floor && s->at[2] < f->floor) height = f->floor - s->at[2];
    if (f->has_ceiling && s->at[2] > f->ceiling) height = f->ceiling - s->at[2];
    float delta[3] = {0}, distance_sq = 0.0f;
    if (f->radius > 0.0f) {
        for (int k = 0; k < 3; k++) {
            delta[k] = f->center[k] - s->at[k];
            distance_sq += delta[k] * delta[k];
        }
    }
    int outside = distance_sq > f->radius * f->radius;
    if (!outside && height == 0.0f) return 0;
    const float spring = 6.0f * dt, retention = powf(0.3f, dt);
    float v[3] = {s->velocity[0], s->velocity[1], s->velocity[2]};
    if (height != 0.0f) v[2] = v[2] * retention + spring * height;
    if (outside) {
        float push = spring * (1.0f - f->radius / sqrtf(distance_sq));
        v[2] *= retention;
        for (int k = 0; k < 3; k++) v[k] += delta[k] * push;
    }
    out[0] = v[0] / ROSTER_WU_CM;
    out[1] = -v[1] / ROSTER_WU_CM;
    out[2] = v[2] / ROSTER_WU_CM;
    return roster_vector_ok(out, 1000.0f);
}

static inline int spatial_world_has_work(const spatial_world *w) {
    if (!w) return 0;
    return w->has_floor || w->vol_count > 0 || w->ceil_count > 0 || w->zone_count > 0 || w->seam_count > 0
           || w->cluster_count > 0 || w->wpoly_count > 0 || spatial_has_flight(&w->flight);
}

static inline int spatial_find_zone(const spatial_world *w, int32_t index, uint32_t *bsp_mask_out) {
    for (int i = 0; i < w->zone_count; i++) {
        if (w->zones[i].index == index) {
            if (bsp_mask_out) *bsp_mask_out = w->zones[i].bsp_mask;
            return 1;
        }
    }
    return 0;
}

static inline void spatial_state_init(const spatial_world *w, spatial_state *st) {
    memset(st, 0, sizeof *st);
    st->generation = 1;
    st->last_tick = -1;
    if (!w || w->zone_count <= 0) return;
    if (w->has_init_zone && spatial_find_zone(w, w->init_zone, &st->active_bsp_mask)) {
        st->has_active_zone = 1;
        st->active_zone = w->init_zone;
    } else {
        st->has_active_zone = 1;
        st->active_zone = w->zones[0].index;
        st->active_bsp_mask = w->zones[0].bsp_mask;
    }
}

/* Parses up to `max_tok` whitespace-delimited tokens, leaving `*rest` trimmed
   (for trailing names that may contain spaces). Returns -1 on control chars or
   too few fixed tokens; otherwise returns `need_tok`. */
static inline int spatial_split_head(char *line, char **tokens, int need_tok, int allow_rest, char **rest) {
    if (rest) *rest = line + strlen(line);
    for (char *q = line; *q; q++) {
        unsigned char uc = (unsigned char)*q;
        if (uc < 32 && uc != '\t') return -1;
        if (uc == '\t') *q = ' ';
    }
    char *p = line;
    while (*p == ' ') p++;
    int n = 0;
    while (n < need_tok) {
        while (*p == ' ') p++;
        if (!*p) return -1;
        tokens[n++] = p;
        while (*p && *p != ' ') p++;
        if (*p) *p++ = 0;
    }
    while (*p == ' ') p++;
    if (!allow_rest && *p) return -1;
    if (allow_rest && rest) {
        size_t rlen = strlen(p);
        while (rlen && p[rlen - 1] == ' ') p[--rlen] = 0;
        *rest = p;
    }
    return n;
}

static inline int spatial_parse_f32(const char *s, float *out, float lo, float hi) {
    if (!s || !*s) return 0;
    char *end = NULL;
    float v = strtof(s, &end);
    if (end == s || *end || !isfinite(v) || v < lo || v > hi) return 0;
    *out = v;
    return 1;
}

static inline int spatial_parse_i32(const char *s, int32_t *out, int32_t lo, int32_t hi) {
    if (!s || !*s) return 0;
    char *end = NULL;
    long v = strtol(s, &end, 10);
    if (end == s || *end || v < (long)lo || v > (long)hi) return 0;
    *out = (int32_t)v;
    return 1;
}

static inline int spatial_parse_u32(const char *s, uint32_t *out) {
    if (!s || !*s) return 0;
    char *end = NULL;
    unsigned long v = strtoul(s, &end, 0);
    if (end == s || *end || v > 0xfffffffful) return 0;
    *out = (uint32_t)v;
    return 1;
}

/* Parses `text` (NUL-terminated, modified in place) into `out`. Returns 0 on
   success, else 1-based failing line number (or line_count+1 if missing `end`). */
static inline int spatial_parse(char *text, spatial_world *out) {
    if (!text || !out) return 1;
    memset(out, 0, sizeof *out);
    int line_no = 0, started = 0, ended = 0, planes_due = 0, plane_mode = 0;
    spatial_ceiling *cur_ceil = NULL;
    spatial_wpoly *cur_wpoly = NULL;

    char *line = text;
    while (line && *line) {
        char *next = strchr(line, '\n');
        if (next) *next++ = 0;
        size_t len = strlen(line);
        if (len && line[len - 1] == '\r') line[--len] = 0;
        line_no++;

        /* Skip completely blank lines before end, but forbid trailing garbage after `end`. */
        char *trim = line;
        while (*trim == ' ' || *trim == '\t') trim++;
        if (!*trim) {
            if (ended) return line_no;
            line = next;
            continue;
        }
        if (ended) return line_no;

        char *t[24];
        if (!started) {
            char *rest = NULL;
            if (spatial_split_head(trim, t, 2, 0, &rest) != 2 || strcmp(t[0], "mjolnir-spatial") != 0
                || strcmp(t[1], "1") != 0)
                return line_no;
            started = 1;
            line = next;
            continue;
        }

        /* Extract keyword cleanly first without breaking rest of line. */
        char *sp = trim;
        while (*sp && *sp != ' ' && *sp != '\t') sp++;
        if (*sp) *sp++ = 0;
        const char *kw = trim;
        char *args = sp;

        if (!strcmp(kw, "plane")) {
            if (!planes_due || out->plane_count >= SPATIAL_MAX_PLANES) return line_no;
            if (spatial_split_head(args, t, 4, 0, NULL) != 4) return line_no;
            float *pl = out->planes[out->plane_count];
            for (int k = 0; k < 4; k++) {
                if (!spatial_parse_f32(t[k], &pl[k], -SPATIAL_FAR, SPATIAL_FAR)) return line_no;
            }
            out->plane_count++;
            if (plane_mode == 1 && cur_ceil) cur_ceil->plane_count++;
            if (plane_mode == 2 && cur_wpoly) cur_wpoly->plane_count++;
            planes_due--;
            if (planes_due == 0) plane_mode = 0;
        } else {
            if (planes_due) return line_no;
            if (strcmp(kw, "tri") != 0 && strcmp(kw, "ceiling") != 0) cur_ceil = NULL;
            if (!strcmp(kw, "end")) {
                char *rest = NULL;
                if (spatial_split_head(args, t, 0, 0, &rest) != 0) return line_no;
                ended = 1;
            } else if (!strcmp(kw, "origin")) {
                if (spatial_split_head(args, t, 3, 0, NULL) != 3) return line_no;
                for (int k = 0; k < 3; k++) {
                    if (!spatial_parse_f32(t[k], &out->origin[k], -SPATIAL_FAR, SPATIAL_FAR)) return line_no;
                }
            } else if (!strcmp(kw, "floor")) {
                if (spatial_split_head(args, t, 1, 0, NULL) != 1) return line_no;
                if (!spatial_parse_f32(t[0], &out->floor_z, -SPATIAL_FAR, SPATIAL_FAR)) return line_no;
                out->has_floor = 1;
            } else if (!strcmp(kw, "init_zone")) {
                if (spatial_split_head(args, t, 1, 0, NULL) != 1) return line_no;
                if (!spatial_parse_i32(t[0], &out->init_zone, -1000000, 1000000)) return line_no;
                out->has_init_zone = 1;
            } else if (!strcmp(kw, "zone")) {
                if (out->zone_count >= SPATIAL_MAX_ZONES) return line_no;
                if (spatial_split_head(args, t, 2, 0, NULL) != 2) return line_no;
                spatial_zone *z = &out->zones[out->zone_count++];
                if (!spatial_parse_i32(t[0], &z->index, -1000000, 1000000) || !spatial_parse_u32(t[1], &z->bsp_mask))
                    return line_no;
            } else if (!strcmp(kw, "seam")) {
                if (out->seam_count >= SPATIAL_MAX_SEAMS) return line_no;
                if (spatial_split_head(args, t, 11, 0, NULL) != 11) return line_no;
                spatial_seam *s = &out->seams[out->seam_count++];
                int32_t bidir = 0;
                if (!spatial_parse_i32(t[0], &s->index, -1000000, 1000000)
                    || !spatial_parse_i32(t[1], &s->from_zone, -1000000, 1000000)
                    || !spatial_parse_i32(t[2], &s->to_zone, -1000000, 1000000)
                    || !spatial_parse_i32(t[3], &bidir, 0, 1)
                    || !spatial_parse_f32(t[4], &s->hyst_cm, 0.0f, SPATIAL_FAR))
                    return line_no;
                s->bidirectional = (uint8_t)bidir;
                for (int k = 0; k < 3; k++) {
                    if (!spatial_parse_f32(t[5 + k], &s->bmin[k], -SPATIAL_FAR, SPATIAL_FAR)
                        || !spatial_parse_f32(t[8 + k], &s->bmax[k], -SPATIAL_FAR, SPATIAL_FAR))
                        return line_no;
                }
            } else if (!strcmp(kw, "cluster")) {
                if (out->cluster_count >= SPATIAL_MAX_CLUSTERS) return line_no;
                if (spatial_split_head(args, t, 8, 0, NULL) != 8) return line_no;
                spatial_cluster *c = &out->clusters[out->cluster_count++];
                if (!spatial_parse_i32(t[0], &c->index, -1000000, 1000000)
                    || !spatial_parse_i32(t[1], &c->bsp_index, -1, 1000))
                    return line_no;
                c->has_bsp = (uint8_t)(c->bsp_index >= 0);
                for (int k = 0; k < 3; k++) {
                    if (!spatial_parse_f32(t[2 + k], &c->bmin[k], -SPATIAL_FAR, SPATIAL_FAR)
                        || !spatial_parse_f32(t[5 + k], &c->bmax[k], -SPATIAL_FAR, SPATIAL_FAR))
                        return line_no;
                }
                float dx = c->bmax[0] - c->bmin[0];
                float dy = c->bmax[1] - c->bmin[1];
                float dz = c->bmax[2] - c->bmin[2];
                if (dx < 0.0f) dx = 0.0f;
                if (dy < 0.0f) dy = 0.0f;
                if (dz < 0.0f) dz = 0.0f;
                c->volume = dx * dy * dz;
            } else if (!strcmp(kw, "ceiling")) {
                if (out->ceil_count >= SPATIAL_MAX_SOFT_CEILINGS) return line_no;
                char *name = NULL;
                if (spatial_split_head(args, t, 2, 1, &name) != 2) return line_no;
                int32_t kind = 0, pcount = 0;
                if (!spatial_parse_i32(t[0], &kind, 0, 2) || !spatial_parse_i32(t[1], &pcount, 0, SPATIAL_MAX_PLANES))
                    return line_no;
                if (out->plane_count + pcount > SPATIAL_MAX_PLANES) return line_no;
                cur_ceil = &out->ceils[out->ceil_count++];
                cur_ceil->kind = (uint8_t)kind;
                cur_ceil->first_plane = (uint16_t)out->plane_count;
                cur_ceil->plane_count = 0;
                cur_ceil->first_tri = (uint16_t)out->ceil_tri_count;
                cur_ceil->tri_count = 0;
                spatial_copy_name(name, cur_ceil->name, sizeof cur_ceil->name);
                planes_due = pcount;
                plane_mode = pcount > 0 ? 1 : 0;
            } else if (!strcmp(kw, "tri")) {
                if (!cur_ceil || out->ceil_tri_count >= SPATIAL_MAX_CEIL_TRIS) return line_no;
                if (spatial_split_head(args, t, 13, 0, NULL) != 13) return line_no;
                float *tr = out->ceil_tris[out->ceil_tri_count];
                for (int k = 0; k < 13; k++) {
                    if (!spatial_parse_f32(t[k], &tr[k], -SPATIAL_FAR, SPATIAL_FAR)) return line_no;
                }
                out->ceil_tri_count++;
                cur_ceil->tri_count++;
            } else if (!strcmp(kw, "wpoly")) {
                if (out->wpoly_count >= SPATIAL_MAX_WPOLYS) return line_no;
                if (spatial_split_head(args, t, 10, 0, NULL) != 10) return line_no;
                cur_wpoly = &out->wpolys[out->wpoly_count++];
                int32_t has_b = 0, pcount = 0;
                if (!spatial_parse_i32(t[0], &cur_wpoly->index, -1000000, 1000000)
                    || !spatial_parse_i32(t[1], &cur_wpoly->bsp_index, -1, 1000)
                    || !spatial_parse_i32(t[2], &has_b, 0, 1)
                    || !spatial_parse_i32(t[9], &pcount, 1, SPATIAL_MAX_PLANES))
                    return line_no;
                if (out->plane_count + pcount > SPATIAL_MAX_PLANES) return line_no;
                cur_wpoly->has_bsp = (uint8_t)(cur_wpoly->bsp_index >= 0);
                cur_wpoly->has_bounds = (uint8_t)has_b;
                for (int k = 0; k < 3; k++) {
                    if (!spatial_parse_f32(t[3 + k], &cur_wpoly->bmin[k], -SPATIAL_FAR, SPATIAL_FAR)
                        || !spatial_parse_f32(t[6 + k], &cur_wpoly->bmax[k], -SPATIAL_FAR, SPATIAL_FAR))
                        return line_no;
                }
                cur_wpoly->first_plane = (uint16_t)out->plane_count;
                cur_wpoly->plane_count = 0;
                planes_due = pcount;
                plane_mode = 2;
            } else if (!strcmp(kw, "vol")) {
                if (out->vol_count >= SPATIAL_MAX_VOLUMES) return line_no;
                /* Peek shape field (3rd head token) by scanning the first 3 fields first?
                   Wait: spatial_split_head mutates NULs, so split 6 head fields first (common to all shapes),
                   leaving `rest` pointing at shape-specific params + name. */
                char *rest = NULL;
                if (spatial_split_head(args, t, 6, 1, &rest) != 6) return line_no;
                spatial_volume *v = &out->vols[out->vol_count++];
                memset(v, 0, sizeof *v);
                int32_t flags = 0, shape = 0;
                if (!spatial_parse_i32(t[0], &v->index, -1000000, 1000000) || !spatial_parse_i32(t[1], &flags, 0, 255)
                    || !spatial_parse_i32(t[2], &shape, 0, 2))
                    return line_no;
                v->flags = (uint8_t)flags;
                if (v->flags & SPATIAL_VOL_SAFE_BOUNDARY) {
                    v->flags |= SPATIAL_VOL_SAFE;
                    out->has_safe_boundary = 1;
                }
                v->shape = (uint8_t)shape;
                for (int k = 0; k < 3; k++) {
                    if (!spatial_parse_f32(t[3 + k], &v->pos[k], -SPATIAL_FAR, SPATIAL_FAR)) return line_no;
                }
                char *name = NULL;
                if (shape == SPATIAL_SHAPE_BOX) {
                    if (spatial_split_head(rest, t, 12, 1, &name) != 12) return line_no;
                    for (int k = 0; k < 3; k++) {
                        if (!spatial_parse_f32(t[k], &v->fwd[k], -SPATIAL_FAR, SPATIAL_FAR)
                            || !spatial_parse_f32(t[3 + k], &v->left[k], -SPATIAL_FAR, SPATIAL_FAR)
                            || !spatial_parse_f32(t[6 + k], &v->up[k], -SPATIAL_FAR, SPATIAL_FAR)
                            || !spatial_parse_f32(t[9 + k], &v->ext[k], -SPATIAL_FAR, SPATIAL_FAR))
                            return line_no;
                    }
                } else if (shape == SPATIAL_SHAPE_SPHERE) {
                    if (spatial_split_head(rest, t, 1, 1, &name) != 1) return line_no;
                    if (!spatial_parse_f32(t[0], &v->radius, 0.0f, SPATIAL_FAR)) return line_no;
                } else {
                    if (spatial_split_head(rest, t, 3, 1, &name) != 3) return line_no;
                    if (!spatial_parse_f32(t[0], &v->radius, 0.0f, SPATIAL_FAR)
                        || !spatial_parse_f32(t[1], &v->top, -SPATIAL_FAR, SPATIAL_FAR)
                        || !spatial_parse_f32(t[2], &v->bottom, -SPATIAL_FAR, SPATIAL_FAR))
                        return line_no;
                }
                spatial_copy_name(name, v->name, sizeof v->name);
                spatial_fold_name(v->name, v->folded, sizeof v->folded);
            } else {
                return line_no;
            }
        }
        line = next;
    }
    return (started && ended && !planes_due) ? 0 : line_no + 1;
}

static inline int spatial_inside_volume(const float pos[3], const spatial_volume *v, const float origin[3]) {
    float dx = pos[0] - (v->pos[0] + origin[0]);
    float dy = pos[1] - (v->pos[1] + origin[1]);
    float dz = pos[2] - (v->pos[2] + origin[2]);
    if (v->shape == SPATIAL_SHAPE_BOX) {
        float pf = dx * v->fwd[0] + dy * v->fwd[1] + dz * v->fwd[2];
        float pl = dx * v->left[0] + dy * v->left[1] + dz * v->left[2];
        float pu = dx * v->up[0] + dy * v->up[1] + dz * v->up[2];
        return pf >= 0.0f && pf <= v->ext[0] && pl >= 0.0f && pl <= v->ext[1] && pu >= 0.0f && pu <= v->ext[2];
    }
    if (!(v->radius > 0.0f)) return 0;
    if (v->shape == SPATIAL_SHAPE_SPHERE) {
        return (dx * dx + dy * dy + dz * dz) <= (v->radius * v->radius);
    }
    if (v->shape == SPATIAL_SHAPE_CYLINDER) {
        return (dx * dx + dy * dy) <= (v->radius * v->radius) && dz >= -v->bottom && dz <= v->top;
    }
    return 0;
}

static inline float spatial_point_tri_dist_sq(const float p[3], const float a[3], const float b[3],
                                               const float c[3]) {
    float ab[3] = {b[0] - a[0], b[1] - a[1], b[2] - a[2]};
    float ac[3] = {c[0] - a[0], c[1] - a[1], c[2] - a[2]};
    float ap[3] = {p[0] - a[0], p[1] - a[1], p[2] - a[2]};
    float d1 = ab[0] * ap[0] + ab[1] * ap[1] + ab[2] * ap[2];
    float d2 = ac[0] * ap[0] + ac[1] * ap[1] + ac[2] * ap[2];
    float q[3];
    if (d1 <= 0.0f && d2 <= 0.0f) {
        q[0] = a[0];
        q[1] = a[1];
        q[2] = a[2];
    } else {
        float bp[3] = {p[0] - b[0], p[1] - b[1], p[2] - b[2]};
        float d3 = ab[0] * bp[0] + ab[1] * bp[1] + ab[2] * bp[2];
        float d4 = ac[0] * bp[0] + ac[1] * bp[1] + ac[2] * bp[2];
        if (d3 >= 0.0f && d4 <= d3) {
            q[0] = b[0];
            q[1] = b[1];
            q[2] = b[2];
        } else {
            float vc = d1 * d4 - d3 * d2;
            if (vc <= 0.0f && d1 >= 0.0f && d3 <= 0.0f && (d1 - d3) > 0.0f) {
                float v = d1 / (d1 - d3);
                q[0] = a[0] + v * ab[0];
                q[1] = a[1] + v * ab[1];
                q[2] = a[2] + v * ab[2];
            } else {
                float cp[3] = {p[0] - c[0], p[1] - c[1], p[2] - c[2]};
                float d5 = ab[0] * cp[0] + ab[1] * cp[1] + ab[2] * cp[2];
                float d6 = ac[0] * cp[0] + ac[1] * cp[1] + ac[2] * cp[2];
                if (d6 >= 0.0f && d5 <= d6) {
                    q[0] = c[0];
                    q[1] = c[1];
                    q[2] = c[2];
                } else {
                    float vb = d5 * d2 - d1 * d6;
                    if (vb <= 0.0f && d2 >= 0.0f && d6 <= 0.0f && (d2 - d6) > 0.0f) {
                        float w = d2 / (d2 - d6);
                        q[0] = a[0] + w * ac[0];
                        q[1] = a[1] + w * ac[1];
                        q[2] = a[2] + w * ac[2];
                    } else {
                        float va = d3 * d6 - d5 * d4;
                        float edge = (d4 - d3) + (d5 - d6);
                        if (va <= 0.0f && (d4 - d3) >= 0.0f && (d5 - d6) >= 0.0f && edge > 0.0f) {
                            float w = (d4 - d3) / edge;
                            q[0] = b[0] + w * (c[0] - b[0]);
                            q[1] = b[1] + w * (c[1] - b[1]);
                            q[2] = b[2] + w * (c[2] - b[2]);
                        } else {
                            float denom = 1.0f / (va + vb + vc);
                            float v = vb * denom;
                            float w = vc * denom;
                            q[0] = a[0] + ab[0] * v + ac[0] * w;
                            q[1] = a[1] + ab[1] * v + ac[1] * w;
                            q[2] = a[2] + ab[2] * v + ac[2] * w;
                        }
                    }
                }
            }
        }
    }
    float dx = p[0] - q[0], dy = p[1] - q[1], dz = p[2] - q[2];
    return dx * dx + dy * dy + dz * dz;
}

static inline void spatial_soft_ceiling_normal(const float *n_in, uint8_t kind, float out[3]) {
    float nx = n_in[0], ny = n_in[1], nz = n_in[2];
    if (kind == SPATIAL_CEIL_SLIP) {
        float gx = nz * nx, gy = nz * ny, gz = nz * nz - 1.0f;
        float glen = sqrtf(gx * gx + gy * gy + gz * gz);
        if (glen > 1e-3f) {
            float bx = 0.65f * nx + 0.35f * (gx / glen);
            float by = 0.65f * ny + 0.35f * (gy / glen);
            float bz = 0.65f * nz + 0.35f * (gz / glen);
            float blen = sqrtf(bx * bx + by * by + bz * bz);
            if (blen > 1e-4f) {
                nx = bx / blen;
                ny = by / blen;
                nz = bz / blen;
            }
        }
    }
    out[0] = nx;
    out[1] = ny;
    out[2] = nz;
}

static inline int spatial_check_soft_ceilings(const float pos[3], const spatial_world *w, float normal_out[3],
                                              float *pen_out, int *kind_out, int *ceil_idx_out) {
    float rx = pos[0] - w->origin[0];
    float ry = pos[1] - w->origin[1];
    float rz = pos[2] - w->origin[2];
    float rvec[3] = {rx, ry, rz};
    for (int i = 0; i < w->ceil_count; i++) {
        const spatial_ceiling *c = &w->ceils[i];
        if (c->tri_count > 0) {
            int has_best = 0;
            float best_dist = 0.0f;
            const float *best_tri = NULL;
            for (uint16_t k = 0; k < c->tri_count; k++) {
                const float *tr = w->ceil_tris[c->first_tri + k];
                const float *n = &tr[9];
                float sd = n[0] * rx + n[1] * ry + n[2] * rz - tr[12];
                if (sd > 0.0f || sd < -300.0f) continue;
                float q[3] = {rvec[0] - n[0] * sd, rvec[1] - n[1] * sd, rvec[2] - n[2] * sd};
                if (spatial_point_tri_dist_sq(q, &tr[0], &tr[3], &tr[6]) > 3600.0f) continue;
                if (!has_best || sd > best_dist) {
                    has_best = 1;
                    best_dist = sd;
                    best_tri = tr;
                }
            }
            if (has_best && best_tri) {
                float push = -best_dist + 2.0f;
                if (push > 150.0f) push = 150.0f;
                if (push < 0.0f) push = 0.0f;
                if (normal_out) spatial_soft_ceiling_normal(&best_tri[9], c->kind, normal_out);
                if (pen_out) *pen_out = push;
                if (kind_out) *kind_out = c->kind;
                if (ceil_idx_out) *ceil_idx_out = i;
                return 1;
            }
            continue;
        }
        if (!c->plane_count) continue;
        int blocked = 1, has_best = 0;
        float best_dist = 0.0f;
        const float *best_plane = NULL;
        for (uint16_t k = 0; k < c->plane_count; k++) {
            const float *q = w->planes[c->first_plane + k];
            float sd = q[0] * rx + q[1] * ry + q[2] * rz - q[3];
            if (sd > 0.0f) {
                blocked = 0;
                break;
            }
            if (!has_best || sd > best_dist) {
                has_best = 1;
                best_dist = sd;
                best_plane = q;
            }
        }
        if (blocked && best_plane) {
            float push = -best_dist + 2.0f;
            if (push > 150.0f) push = 150.0f;
            if (push < 0.0f) push = 0.0f;
            if (normal_out) spatial_soft_ceiling_normal(best_plane, c->kind, normal_out);
            if (pen_out) *pen_out = push;
            if (kind_out) *kind_out = c->kind;
            if (ceil_idx_out) *ceil_idx_out = i;
            return 1;
        }
    }
    return 0;
}

static inline int spatial_aabb_contains(const float bmin[3], const float bmax[3], const float p[3], float margin) {
    float m = margin > 0.0f ? margin : 0.0f;
    return p[0] >= (bmin[0] - m) && p[0] <= (bmax[0] + m) && p[1] >= (bmin[1] - m) && p[1] <= (bmax[1] + m)
           && p[2] >= (bmin[2] - m) && p[2] <= (bmax[2] + m);
}

/* Queries tightest-volume cluster and weather polyhedron mask for UE world `pos`
   under `bsp_mask` (`0` disables BSP filtering unless zone_set filtering is active
   with `use_bsp_filter != 0`). */
static inline void spatial_query_point_internal(const spatial_world *w, const float pos[3], int use_bsp_filter,
                                                uint32_t bsp_mask, uint8_t *has_cluster, int32_t *cluster_idx,
                                                uint8_t *has_cluster_bsp, int32_t *cluster_bsp,
                                                uint8_t *weather_masked, uint8_t *has_wpoly, int32_t *wpoly_idx) {
    float lp[3] = {pos[0] - w->origin[0], pos[1] - w->origin[1], pos[2] - w->origin[2]};

    int found_c = 0;
    int32_t best_id = 0, best_bsp = 0;
    uint8_t best_has_bsp = 0;
    float best_vol = 0.0f;
    for (int i = 0; i < w->cluster_count; i++) {
        const spatial_cluster *c = &w->clusters[i];
        if (use_bsp_filter && c->has_bsp && (c->bsp_index >= 32 || ((bsp_mask & (1u << (unsigned)c->bsp_index)) == 0)))
            continue;
        if (!spatial_aabb_contains(c->bmin, c->bmax, lp, 0.0f)) continue;
        int32_t id = c->index >= 0 ? c->index : i + 1;
        int32_t c_bsp_cmp = c->has_bsp ? c->bsp_index : 0;
        int32_t best_bsp_cmp = best_has_bsp ? best_bsp : 0;
        if (!found_c || c->volume < best_vol
            || (c->volume == best_vol && (id < best_id || (id == best_id && c_bsp_cmp < best_bsp_cmp)))) {
            found_c = 1;
            best_id = id;
            best_vol = c->volume;
            best_has_bsp = c->has_bsp;
            best_bsp = c->has_bsp ? c->bsp_index : 0;
        }
    }
    *has_cluster = (uint8_t)found_c;
    *cluster_idx = found_c ? best_id : 0;
    *has_cluster_bsp = (uint8_t)(found_c && best_has_bsp);
    *cluster_bsp = (found_c && best_has_bsp) ? best_bsp : 0;

    uint8_t masked = 0, fw = 0;
    int32_t wi = 0;
    for (int i = 0; i < w->wpoly_count; i++) {
        const spatial_wpoly *p = &w->wpolys[i];
        if (use_bsp_filter && p->has_bsp && (p->bsp_index >= 32 || ((bsp_mask & (1u << (unsigned)p->bsp_index)) == 0)))
            continue;
        if (!p->plane_count) continue;
        if (p->has_bounds && !spatial_aabb_contains(p->bmin, p->bmax, lp, 0.0f)) continue;
        int inside = 1;
        for (uint16_t k = 0; k < p->plane_count; k++) {
            const float *n = w->planes[p->first_plane + k];
            if (n[0] * lp[0] + n[1] * lp[1] + n[2] * lp[2] + n[3] > 0.0f) {
                inside = 0;
                break;
            }
        }
        if (inside) {
            masked = 1;
            fw = 1;
            wi = p->index;
            break;
        }
    }
    *weather_masked = masked;
    *has_wpoly = fw;
    *wpoly_idx = wi;
}

static inline int spatial_override(spatial_world *w, spatial_state *st, const char *folded, int enabled) {
    if (!w || !folded || !*folded) return 0;
    char target[SPATIAL_NAME_LEN];
    spatial_fold_name(folded, target, sizeof target);
    int changed = 0;
    for (int i = 0; i < w->vol_count; i++) {
        if (!strcmp(w->vols[i].folded, target)) {
            uint8_t prev = w->vols[i].flags;
            if (enabled)
                w->vols[i].flags |= SPATIAL_VOL_KILL_ENABLED;
            else
                w->vols[i].flags &= (uint8_t)~SPATIAL_VOL_KILL_ENABLED;
            if (w->vols[i].flags != prev) changed++;
        }
    }
    if (changed && st) st->generation++;
    return changed;
}

static inline int spatial_set_zone(const spatial_world *w, spatial_state *st, int32_t zone_idx) {
    if (!w || !st) return 0;
    uint32_t mask = 0;
    if (!spatial_find_zone(w, zone_idx, &mask)) return 0;
    if (!st->has_active_zone || st->active_zone != zone_idx || st->active_bsp_mask != mask) {
        st->has_active_zone = 1;
        st->active_zone = zone_idx;
        st->active_bsp_mask = mask;
        memset(st->seam_latched, 0, sizeof st->seam_latched);
        st->generation++;
    }
    return 1;
}

static inline void spatial_push_event(spatial_state *st, uint16_t vol_slot, uint8_t kind, uint8_t seat_idx,
                                      uint32_t unit_handle) {
    if (st->event_count < SPATIAL_MAX_EVENTS) {
        spatial_event *ev = &st->events[st->event_count++];
        ev->vol_slot = vol_slot;
        ev->kind = kind;
        ev->seat_index = seat_idx;
        ev->unit_handle = unit_handle;
    }
    st->generation++;
}

static inline void spatial_evaluate_seams(const spatial_world *w, const float pos[3], spatial_state *st) {
    if (!st->has_active_zone || w->seam_count <= 0) return;
    float lp[3] = {pos[0] - w->origin[0], pos[1] - w->origin[1], pos[2] - w->origin[2]};

    /* Release seam latches once the player exits that seam's hysteresis band. */
    for (int i = 0; i < w->seam_count; i++) {
        if (st->seam_latched[i]) {
            const spatial_seam *s = &w->seams[i];
            if (!spatial_aabb_contains(s->bmin, s->bmax, lp, s->hyst_cm)) st->seam_latched[i] = 0;
        }
    }

    int32_t cur = st->active_zone;
    /* Evaluate directed seam crossings; skip seams currently latched or suppressed
       by an incoming seam whose hysteresis margin surrounds the current position. */
    for (int i = 0; i < w->seam_count; i++) {
        const spatial_seam *s = &w->seams[i];
        if (st->seam_latched[i]) continue;
        int32_t target = 0;
        if (s->from_zone == cur && s->to_zone != cur)
            target = s->to_zone;
        else if (s->bidirectional && s->to_zone == cur && s->from_zone != cur)
            target = s->from_zone;
        else
            continue;

        /* Check ZoneSets.evaluateTransition suppression from other seams pointing into `cur`. */
        int suppressed = 0;
        for (int j = 0; j < w->seam_count; j++) {
            if (j == i) continue;
            const spatial_seam *back = &w->seams[j];
            if (back->to_zone == cur && back->from_zone == target
                && spatial_aabb_contains(back->bmin, back->bmax, lp, back->hyst_cm)) {
                suppressed = 1;
                break;
            }
            if (back->bidirectional && back->from_zone == cur && back->to_zone == target
                && spatial_aabb_contains(back->bmin, back->bmax, lp, back->hyst_cm)) {
                suppressed = 1;
                break;
            }
        }
        if (suppressed) continue;

        uint32_t next_mask = 0;
        if (!spatial_find_zone(w, target, &next_mask)) continue;
        if (spatial_aabb_contains(s->bmin, s->bmax, lp, 0.0f)) {
            st->active_zone = target;
            st->active_bsp_mask = next_mask;
            st->seam_latched[i] = 1;
            st->generation++;
            return;
        }
    }
}

static inline void spatial_step(const spatial_world *w, const roster_snapshot *roster, int rate, int is_host,
                                spatial_state *st, spatial_actions *actions) {
    memset(actions, 0, sizeof *actions);
    if (!w || !roster || !st) return;
    if (rate < 10 || rate > 240) rate = 60;
    int32_t tick = roster->tick;
    st->last_tick = tick;

    uint32_t alive_mask = 0;
    uint32_t prev_units[ROSTER_SEATS];
    uint16_t salt_changed_mask = 0;
    const roster_seat *by_idx[ROSTER_SEATS] = {0};
    for (int i = 0; i < roster->count; i++) {
        const roster_seat *s = &roster->seats[i];
        if (s->index >= 0 && s->index < ROSTER_SEATS) by_idx[s->index] = s;
    }

    int64_t retry_ticks = (int64_t)ceilf(SPATIAL_RETRY_SECONDS * (float)rate);
    int64_t soft_ticks = (int64_t)ceilf(SPATIAL_SOFT_KILL_SECONDS * (float)rate);
    const roster_seat *focus_seat = NULL;
    const roster_seat *fallback_seat = NULL;
    int local_seat_seen = 0;

    for (int idx = 0; idx < ROSTER_SEATS; idx++) {
        const roster_seat *s = by_idx[idx];
        spatial_seat_state *ss = &st->seats[idx];
        prev_units[idx] = st->seat_units[idx];
        if (s && (s->flags & ROSTER_LOCAL) && s->local_user == 0) local_seat_seen = 1;
        if (!s || !(s->flags & ROSTER_ALIVE)) {
            ss->has_soft = 0;
            ss->has_killed = 0;
            ss->salt = s ? s->salt : 0;
            st->seat_units[idx] = 0;
            continue;
        }
        if (ss->salt != s->salt) {
            if (prev_units[idx] != 0) salt_changed_mask |= (uint16_t)(1u << (unsigned)idx);
            ss->salt = s->salt;
            ss->has_soft = 0;
            ss->has_killed = 0;
        } else if (prev_units[idx] != 0 && prev_units[idx] != s->unit) {
            salt_changed_mask |= (uint16_t)(1u << (unsigned)idx);
        }
        alive_mask |= (1u << (unsigned)idx);
        st->seat_units[idx] = s->unit;
        if (!fallback_seat) fallback_seat = s;
        if (!focus_seat && ((s->flags & ROSTER_LOCAL) && s->local_user == 0)) focus_seat = s;

        int inside_safe = 0;
        int kill = 0, soft = 0;

        for (int v = 0; v < w->vol_count; v++) {
            if ((w->vols[v].flags & SPATIAL_VOL_SAFE) && spatial_inside_volume(s->at, &w->vols[v], w->origin)) {
                inside_safe = 1;
                break;
            }
        }

        if (w->has_floor && s->at[2] < w->floor_z) {
            kill = 1;
        } else if (!inside_safe) {
            for (int v = 0; v < w->vol_count; v++) {
                const spatial_volume *vol = &w->vols[v];
                if ((vol->flags & SPATIAL_VOL_KILL) && (vol->flags & SPATIAL_VOL_KILL_ENABLED)
                    && spatial_inside_volume(s->at, vol, w->origin)) {
                    kill = 1;
                    soft = (vol->flags & SPATIAL_VOL_SOFT_KILL) != 0;
                    break;
                }
            }
            if (!kill && w->has_safe_boundary) {
                kill = 1;
                soft = 1;
            }
        }

        if (w->ceil_count > 0) {
            float cnorm[3] = {0.0f, 0.0f, 0.0f};
            float cpen = 0.0f;
            int ckind = SPATIAL_CEIL_PUSH;
            if (spatial_check_soft_ceilings(s->at, w, cnorm, &cpen, &ckind, NULL)) {
                if (ckind == SPATIAL_CEIL_PUSH || ckind == SPATIAL_CEIL_SLIP) {
                    if (!(s->flags & ROSTER_SEATED) && cpen > 0.0f) {
                        actions->push_mask |= (uint16_t)(1u << (unsigned)idx);
                        actions->push_normal[idx][0] = cnorm[0];
                        actions->push_normal[idx][1] = cnorm[1];
                        actions->push_normal[idx][2] = cnorm[2];
                        actions->push_pen[idx] = cpen;
                    }
                } else if (!kill && !inside_safe) {
                    kill = 1;
                    soft = 1;
                }
            }
        }

        if (!kill) {
            ss->has_soft = 0;
        } else if (soft) {
            if (!ss->has_soft || tick < ss->soft_since_tick) {
                ss->has_soft = 1;
                ss->soft_since_tick = tick;
            } else if (is_host && (int64_t)(tick - ss->soft_since_tick) >= soft_ticks
                       && (!ss->has_killed || tick < ss->killed_at_tick
                           || (int64_t)(tick - ss->killed_at_tick) >= retry_ticks)) {
                ss->has_killed = 1;
                ss->killed_at_tick = tick;
                ss->has_soft = 0;
                actions->kill_mask |= (uint16_t)(1u << (unsigned)idx);
            }
        } else {
            ss->has_soft = 0;
            if (is_host
                && (!ss->has_killed || tick < ss->killed_at_tick
                    || (int64_t)(tick - ss->killed_at_tick) >= retry_ticks)) {
                ss->has_killed = 1;
                ss->killed_at_tick = tick;
                actions->kill_mask |= (uint16_t)(1u << (unsigned)idx);
            }
        }
    }

    /* Update trigger/kill volume occupancy masks & enter/exit events across all 16 seats. */
    for (int v = 0; v < w->vol_count; v++) {
        uint16_t old_mask = st->vol_occ[v];
        uint16_t new_mask = 0;
        const spatial_volume *vol = &w->vols[v];
        if (vol->flags & (SPATIAL_VOL_KILL | SPATIAL_VOL_SAFE | SPATIAL_VOL_TRIGGER)) {
            for (int idx = 0; idx < ROSTER_SEATS; idx++) {
                if (!(alive_mask & (1u << (unsigned)idx))) continue;
                const roster_seat *s = by_idx[idx];
                if (spatial_inside_volume(s->at, vol, w->origin)) new_mask |= (uint16_t)(1u << (unsigned)idx);
            }
        }
        uint16_t respawn_inside = (uint16_t)(old_mask & new_mask & salt_changed_mask);
        if (new_mask != old_mask || respawn_inside != 0) {
            st->vol_occ[v] = new_mask;
            uint16_t entered = (uint16_t)((new_mask & (uint16_t)~old_mask) | respawn_inside);
            uint16_t exited = (uint16_t)((old_mask & (uint16_t)~new_mask) | respawn_inside);
            for (int idx = 0; idx < ROSTER_SEATS; idx++) {
                if (exited & (1u << (unsigned)idx))
                    spatial_push_event(st, (uint16_t)v, SPATIAL_EV_EXIT, (uint8_t)idx, prev_units[idx]);
                if (entered & (1u << (unsigned)idx))
                    spatial_push_event(st, (uint16_t)v, SPATIAL_EV_ENTER, (uint8_t)idx, st->seat_units[idx]);
            }
        }
    }

    const roster_seat *soft_seat = focus_seat ? focus_seat : (local_seat_seen ? NULL : fallback_seat);
    if (!focus_seat) focus_seat = fallback_seat;
    uint16_t rem_ds = 0;
    if (soft_seat && soft_seat->index >= 0 && soft_seat->index < ROSTER_SEATS) {
        const spatial_seat_state *fss = &st->seats[soft_seat->index];
        if (fss->has_soft) {
            int64_t elapsed = (int64_t)tick - (int64_t)fss->soft_since_tick;
            int64_t rem_ticks = elapsed < 0 ? soft_ticks : (soft_ticks - elapsed);
            if (rem_ticks < 0) rem_ticks = 0;
            int64_t ds = (rem_ticks * 10 + rate - 1) / rate;
            if (ds > 65535) ds = 65535;
            rem_ds = (uint16_t)ds;
        }
    }
    if (rem_ds != st->local_soft_rem_ds) {
        st->local_soft_rem_ds = rem_ds;
        st->generation++;
    }
    if (focus_seat) {
        if (w->seam_count > 0) spatial_evaluate_seams(w, focus_seat->at, st);
        if (w->cluster_count > 0 || w->wpoly_count > 0) {
            float eye[3] = {focus_seat->at[0], focus_seat->at[1], focus_seat->at[2] + SPATIAL_EYE_OFFSET_CM};
            uint8_t hc = 0, hcb = 0, wm = 0, hw = 0;
            int32_t ci = 0, cb = 0, wi = 0;
            int use_filter = (w->zone_count > 0 && st->has_active_zone);
            spatial_query_point_internal(w, eye, use_filter, st->active_bsp_mask, &hc, &ci, &hcb, &cb, &wm, &hw, &wi);
            if (hc != st->has_cluster || ci != st->cluster_idx || hcb != st->has_cluster_bsp
                || cb != st->cluster_bsp || wm != st->weather_masked || hw != st->has_wpoly || wi != st->wpoly_idx) {
                st->has_cluster = hc;
                st->cluster_idx = ci;
                st->has_cluster_bsp = hcb;
                st->cluster_bsp = cb;
                st->weather_masked = wm;
                st->has_wpoly = hw;
                st->wpoly_idx = wi;
                st->generation++;
            }
        }
    }
}

/* Packs `<I2 I2 I4 i4 I2 i4 I4 i4 i4 B i4 I2 I2` (39 bytes) + 16*u32 handles
   + events (`<I2 B B I4`) + nonempty volume masks (`<I2 I2`). Returns bytes written. */
static inline size_t spatial_pack(const spatial_world *w, const spatial_state *st, unsigned char *buf, size_t cap) {
    if (!w || !st || cap < SPATIAL_PACKED_HEADER + ROSTER_SEATS * 4) return 0;
    uint16_t nonempty = 0;
    for (int v = 0; v < w->vol_count; v++) {
        if (st->vol_occ[v]) nonempty++;
    }
    int ev_count = st->event_count;
    size_t needed = SPATIAL_PACKED_HEADER + ROSTER_SEATS * 4 + (size_t)ev_count * 8 + (size_t)nonempty * 4;
    if (needed > cap) {
        size_t max_nonempty = (cap - (SPATIAL_PACKED_HEADER + ROSTER_SEATS * 4)) / 4;
        if ((size_t)nonempty > max_nonempty) nonempty = (uint16_t)max_nonempty;
        size_t rem_ev = (cap - (SPATIAL_PACKED_HEADER + ROSTER_SEATS * 4 + (size_t)nonempty * 4)) / 8;
        if ((size_t)ev_count > rem_ev) ev_count = (int)rem_ev;
    }

    uint16_t flags = 0;
    if (st->has_active_zone) flags |= SPATIAL_FLAG_HAS_ZONE;
    if (st->has_cluster) flags |= SPATIAL_FLAG_HAS_CLUSTER;
    if (st->has_cluster_bsp) flags |= SPATIAL_FLAG_HAS_CLUSTER_BSP;
    if (st->weather_masked) flags |= SPATIAL_FLAG_WEATHER_MASKED;
    if (st->has_wpoly) flags |= SPATIAL_FLAG_HAS_WPOLY;

    unsigned char *p = buf;
    p = roster_put16(p, SPATIAL_VERSION);
    p = roster_put16(p, flags);
    p = roster_put32(p, st->generation);
    p = roster_put32(p, (uint32_t)st->last_tick);
    p = roster_put16(p, st->local_soft_rem_ds);
    p = roster_put32(p, (uint32_t)st->active_zone);
    p = roster_put32(p, st->active_bsp_mask);
    p = roster_put32(p, (uint32_t)st->cluster_idx);
    p = roster_put32(p, (uint32_t)st->cluster_bsp);
    *p++ = st->weather_masked ? 1 : 0;
    p = roster_put32(p, (uint32_t)st->wpoly_idx);
    p = roster_put16(p, (unsigned)ev_count);
    p = roster_put16(p, nonempty);

    for (int i = 0; i < ROSTER_SEATS; i++) {
        p = roster_put32(p, st->seat_units[i]);
    }
    for (int i = 0; i < ev_count; i++) {
        const spatial_event *ev = &st->events[i];
        p = roster_put16(p, ev->vol_slot);
        *p++ = ev->kind;
        *p++ = ev->seat_index;
        p = roster_put32(p, ev->unit_handle);
    }
    uint16_t written_vols = 0;
    for (int v = 0; v < w->vol_count && written_vols < nonempty; v++) {
        if (st->vol_occ[v]) {
            p = roster_put16(p, (unsigned)v);
            p = roster_put16(p, st->vol_occ[v]);
            written_vols++;
        }
    }
    return (size_t)(p - buf);
}

#endif
