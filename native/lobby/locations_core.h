/* Motion tracker places for converted scenarios. The host resolves its own
 * names through one global string table. Imported keys have map-local text,
 * so use the local simulation roster and the source containment rules.
 * Kept separate from gameplay triggers and their event/kill budgets. */
#ifndef MJOLNIR_LOCATIONS_CORE_H
#define MJOLNIR_LOCATIONS_CORE_H

#include "spatial_core.h"

#define LOCATION_MAX 128
#define LOCATION_POINTS 32
#define LOCATION_LABEL 128
#define LOCATION_CODE 32

typedef struct {
    float lo[3], hi[3], xy[LOCATION_POINTS][2];
    int32_t count;
    float radius; /* one point = H2 territory cylinder */
    char en[LOCATION_LABEL], es[LOCATION_LABEL];
} location_volume;

typedef struct {
    char scenario[LOCATION_CODE];
    int count;
    location_volume volumes[LOCATION_MAX];
} location_map;

static inline char *location_line(char **next) {
    char *line = *next;
    if (!line || !*line) return NULL;
    *next = strchr(line, '\n');
    if (*next) {
        **next = 0;
        *next += 1;
    }
    return line;
}

/* LevelLoader uploads once per world. First line: the scenario code. Each
 * row: point count, radius, vertical limits, XY pairs, then two text lines.
 * Coordinates are absolute Unreal cm, the same frame as roster_core.h. */
static inline int location_parse(char *text, location_map *map) {
    map->count = 0;
    char *code = location_line(&text);
    if (!code || !*code || strlen(code) >= sizeof map->scenario) return 0;
    memcpy(map->scenario, code, strlen(code) + 1);
    char *row;
    while ((row = location_line(&text)) != NULL) {
        if (map->count >= LOCATION_MAX) return 0;
        location_volume *v = &map->volumes[map->count];
        char *fields[LOCATION_POINTS * 2], *pairs;
        if (spatial_split_head(row, fields, 4, 1, &pairs) != 4 ||
            !spatial_parse_i32(fields[0], &v->count, 1, LOCATION_POINTS) || v->count == 2 ||
            !spatial_parse_f32(fields[1], &v->radius, 0, SPATIAL_FAR) ||
            (v->count == 1) != (v->radius > 0) ||
            !spatial_parse_f32(fields[2], &v->lo[2], -SPATIAL_FAR, SPATIAL_FAR) ||
            !spatial_parse_f32(fields[3], &v->hi[2], -SPATIAL_FAR, SPATIAL_FAR) ||
            v->lo[2] > v->hi[2] ||
            spatial_split_head(pairs, fields, 2 * v->count, 0, NULL) != 2 * v->count) return 0;
        for (int i = 0; i < v->count; ++i) {
            for (int k = 0; k < 2; ++k) {
                float p;
                if (!spatial_parse_f32(fields[2*i+k], &p, -SPATIAL_FAR, SPATIAL_FAR)) return 0;
                v->xy[i][k] = p;
                if (!i || p < v->lo[k]) v->lo[k] = p;
                if (!i || p > v->hi[k]) v->hi[k] = p;
            }
        }
        char *en = location_line(&text);
        char *es = location_line(&text);
        if (!en || !*en || !es || !*es || strlen(en) >= LOCATION_LABEL || strlen(es) >= LOCATION_LABEL) return 0;
        memcpy(v->en, en, strlen(en) + 1);
        memcpy(v->es, es, strlen(es) + 1);
        ++map->count;
    }
    return map->count > 0;
}

static inline int location_contains(const location_volume *v, const float p[3]) {
    if (p[2] < v->lo[2] || p[2] > v->hi[2]) return 0;
    if (v->count == 1) {
        float x = p[0] - v->xy[0][0], y = p[1] - v->xy[0][1];
        return x*x + y*y <= v->radius*v->radius;
    }
    if (p[0] < v->lo[0] || p[0] > v->hi[0] || p[1] < v->lo[1] || p[1] > v->hi[1]) return 0;

    /* Nonzero winding, including concave and crossing outlines. In Unreal
       the Y axis is flipped. Reverse both comparisons so boundary points
       choose the same side of a shared edge as the Blam-space test. */
    int winding = 0;
    const float *a = v->xy[v->count-1];
    for (int i = 0; i < v->count; ++i) {
        const float *b = v->xy[i];
        if ((a[1] < p[1]) != (b[1] < p[1])) {
            float cross = (b[0]-a[0]) * (p[1]-a[1]) - (p[0]-a[0]) * (b[1]-a[1]);
            if (b[1] < p[1] && cross < 0) ++winding;
            if (b[1] >= p[1] && cross > 0) --winding;
        }
        a = b;
    }
    return winding != 0;
}

/* Local user numbers are stable across host, client and split screen.
   The player's actual network slot can be anywhere in the roster. */
static inline const char *location_for_user(const location_map *map, const roster_snapshot *snap, int user, int spanish) {
    for (int i = 0; i < snap->count; ++i) {
        const roster_seat *s = &snap->seats[i];
        if (!(s->flags & ROSTER_LOCAL) || s->local_user != user || !(s->flags & ROSTER_ALIVE)) continue;
        for (int k = 0; k < map->count; ++k) {
            const location_volume *v = &map->volumes[k];
            if (location_contains(v, s->at)) return spanish ? v->es : v->en;
        }
        break;
    }
    return NULL;
}

#endif
