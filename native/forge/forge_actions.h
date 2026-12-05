#ifndef MJOLNIR_FORGE_ACTIONS_H
#define MJOLNIR_FORGE_ACTIONS_H
#include <stdint.h>
#include <string.h>

/* Parameterized Lua -> simulation-thread action queue and live sandbox
   variant tail mutator/validator (CU4 0x398070 / 0x398100).
   Pure C11, zero heap allocation, bounded ring buffer. */

#define FORGE_ACTION_QUEUE_CAP 32
#define FORGE_ACTION_MAX_AGE_MS 750u

enum {
    FA_NONE = 0,
    FA_SET_PROPERTY,       /* field = prop_field, i0 = value */
    FA_SET_SHAPE,          /* i0 = shape_type (0..3), f[0..3] = w, l, top, bot (wu) */
    FA_SET_QUOTA,          /* i0 = min (0..255), i1 = max (0..255) */
    FA_SET_TRANSFORM,      /* i0 = mask (1=pos, 2=rot), f[0..2]=pos(wu), f[3..5]=yaw,pitch,roll(deg) */
    FA_NUDGE_TRANSFORM,    /* i0 = local_axes (0/1), f[0..2]=dpos(wu), f[3..5]=dyaw,dpitch,droll(deg) */
    FA_RESET_ROTATION,     /* resets target orientation to yaw=0, pitch=0, roll=0 */
    FA_DROP_FIXED,         /* Request 4 with freeze_fixed = 1 */
    FA_SET_AXES_MODE,      /* i0 = -1 toggle, 0 global, 1 local (Request 14) */
    FA_SET_MEGALO_TRIGGERS,/* i0 = -1 toggle, 0 off, 1 on (Request 13) */
    FA_NEW_ROUND,          /* Request 7 (requires confirmed=1 or two-press arm) */
    FA_DELETE_ALL_TYPE,    /* Request 8: i0 = match_label (0/1) */
    FA_DELETE_ALL_PALETTE, /* Request 9: i0 = palette index (-1 = selected row's palette) */
    FA_SET_VARIANT_OPTION, /* i0 = variant_field, i1 = value */
    FA_SELECT_PALETTE,     /* i0 = row index, i1 = place_now (0/1) */
    FA_SET_PAD_PRESET,     /* i0 = preset (0 hybrid, 1 reach) */
};

enum {
    FPROP_TEAM = 1,
    FPROP_LABEL = 2,
    FPROP_RESPAWN = 3,
    FPROP_ORDER = 4,
    FPROP_PHYSICS = 5,
    FPROP_SYMMETRY = 6,
    FPROP_PLACE_AT_START = 7,
    FPROP_GAME_SPECIFIC = 8,
    FPROP_UNIQUE_SPAWN = 9,
    FPROP_SHORTCUT = 10,
    FPROP_COLOR = 11,
    FPROP_SPARE_CLIPS = 12,
    FPROP_TP_CHANNEL = 13,
    FPROP_TP_PASS_MASK = 14,
    FPROP_TP_PASS_TOGGLE_BIT = 15,
    FPROP_LOCATION_NAME = 16,
};

enum {
    FVAR_EDIT_MODE = 1,          /* 0 = all players, 1 = leader only */
    FVAR_RESPAWN_TIME = 2,       /* 0..60 seconds */
    FVAR_OPEN_VOICE = 3,         /* 0/1 */
    FVAR_REQUIRES_ALL = 4,       /* 0/1 */
    FVAR_EDITOR_INVULNERABLE = 5,/* 0 = unchanged, 1 = normal (100%), 2 = invulnerable (12) */
    FVAR_EDITOR_SPEED = 6,       /* 0..17 (0=unchanged, 6=100%, 11=150%, 16=200%, 17=300%) */
    FVAR_EDITOR_RADAR = 7,       /* 0..4 (0=unchanged, 1=off, 2=allies, 3=normal, 4=enhanced) */
};

typedef struct {
    uint16_t kind;
    uint16_t field;
    int32_t i0;
    int32_t i1;
    float f[6];
    uint64_t queued_ms;
} forge_action_t;

typedef struct {
    forge_action_t items[FORGE_ACTION_QUEUE_CAP];
    unsigned head;
    unsigned count;
} forge_action_queue_t;

static void forge_action_queue_init(forge_action_queue_t *q) {
    memset(q, 0, sizeof *q);
}

/* Enqueues `action` (dropping the oldest entry if full so latest user intent
   never stalls). Returns 1 if enqueued cleanly, 0 if an old item was evicted. */
static int forge_action_queue_push(forge_action_queue_t *q, const forge_action_t *action) {
    int evicted = 0;
    if (q->count >= FORGE_ACTION_QUEUE_CAP) {
        q->head = (q->head + 1u) % FORGE_ACTION_QUEUE_CAP;
        q->count--;
        evicted = 1;
    }
    unsigned tail = (q->head + q->count) % FORGE_ACTION_QUEUE_CAP;
    q->items[tail] = *action;
    q->count++;
    return !evicted;
}

/* Pops the next non-stale action (dropping anything older than max_age_ms,
   e.g. queued while the pause menu stopped simulation ticks). */
static int forge_action_queue_pop(forge_action_queue_t *q, uint64_t now_ms, uint64_t max_age_ms, forge_action_t *out) {
    while (q->count > 0) {
        forge_action_t item = q->items[q->head];
        q->head = (q->head + 1u) % FORGE_ACTION_QUEUE_CAP;
        q->count--;
        if (max_age_ms > 0 && now_ms >= item.queued_ms && (now_ms - item.queued_ms) > max_age_ms) {
            continue;
        }
        *out = item;
        return 1;
    }
    return 0;
}

/* ---- Live Sandbox Variant Tail (+0xf860..+0xf890, 0x30 bytes) ---- */
#define FORGE_SANDBOX_TAIL_SIZE        0x30
#define FORGE_SANDBOX_TAIL_FLAGS       0x00 /* u8: bit0 open_voice, bit1 requires_all */
#define FORGE_SANDBOX_TAIL_EDIT_MODE   0x01 /* u8: 0 all players, 1 leader only */
#define FORGE_SANDBOX_TAIL_RESPAWN     0x02 /* u16: 0..60 seconds */
#define FORGE_SANDBOX_TAIL_TRAITS      0x04 /* 0x2c bytes: vitality, weapons, movement, appearance, sensors */
#define FORGE_TRAIT_DAMAGE_RESISTANCE  0x04 /* +0x00 in vitality */
#define FORGE_TRAIT_CANNOT_DIE         0x0d /* +0x09 in vitality */
#define FORGE_TRAIT_MOVEMENT_SPEED     0x1c /* +0x00 in movement (+0x18 inside traits) */
#define FORGE_TRAIT_RADAR_STATE        0x2c /* +0x00 in sensors (+0x28 inside traits) */

/* Applies one validated sandbox variant option to a 0x30-byte tail buffer
   (both live `[TLS+0x60]+0x15f0+0x4+0xf860` and cached `0x2c33ab0+0xf860`). */
static int forge_sandbox_tail_apply(uint8_t tail[FORGE_SANDBOX_TAIL_SIZE], int option, int value) {
    switch (option) {
    case FVAR_EDIT_MODE:
        if (value < 0 || value > 1) return 0;
        tail[FORGE_SANDBOX_TAIL_EDIT_MODE] = (uint8_t)value;
        return 1;
    case FVAR_RESPAWN_TIME: {
        if (value < 0 || value > 60) return 0;
        uint16_t rt = (uint16_t)value;
        memcpy(tail + FORGE_SANDBOX_TAIL_RESPAWN, &rt, sizeof rt);
        return 1;
    }
    case FVAR_OPEN_VOICE:
        if (value) tail[FORGE_SANDBOX_TAIL_FLAGS] = (uint8_t)((tail[FORGE_SANDBOX_TAIL_FLAGS] | 0x01u) & 0x03u);
        else tail[FORGE_SANDBOX_TAIL_FLAGS] = (uint8_t)(tail[FORGE_SANDBOX_TAIL_FLAGS] & 0x02u);
        return 1;
    case FVAR_REQUIRES_ALL:
        if (value) tail[FORGE_SANDBOX_TAIL_FLAGS] = (uint8_t)((tail[FORGE_SANDBOX_TAIL_FLAGS] | 0x02u) & 0x03u);
        else tail[FORGE_SANDBOX_TAIL_FLAGS] = (uint8_t)(tail[FORGE_SANDBOX_TAIL_FLAGS] & 0x01u);
        return 1;
    case FVAR_EDITOR_INVULNERABLE:
        if (value == 0) {
            tail[FORGE_TRAIT_DAMAGE_RESISTANCE] = 0;
            tail[FORGE_TRAIT_CANNOT_DIE] = 0;
        } else if (value == 1) {
            tail[FORGE_TRAIT_DAMAGE_RESISTANCE] = 4; /* 100% */
            tail[FORGE_TRAIT_CANNOT_DIE] = 1;        /* disabled */
        } else if (value == 2) {
            tail[FORGE_TRAIT_DAMAGE_RESISTANCE] = 12; /* invulnerable */
            tail[FORGE_TRAIT_CANNOT_DIE] = 2;         /* enabled */
        } else {
            return 0;
        }
        return 1;
    case FVAR_EDITOR_SPEED:
        if (value < 0 || value > 17) return 0;
        tail[FORGE_TRAIT_MOVEMENT_SPEED] = (uint8_t)value;
        return 1;
    case FVAR_EDITOR_RADAR:
        if (value < 0 || value > 4) return 0;
        tail[FORGE_TRAIT_RADAR_STATE] = (uint8_t)value;
        return 1;
    default:
        return 0;
    }
}
#endif
