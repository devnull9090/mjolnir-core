#ifndef MJOLNIR_FORGE_PROPERTIES_H
#define MJOLNIR_FORGE_PROPERTIES_H
#include <math.h>
#include <stdint.h>
#include <string.h>

/* Complete 0x1c-byte (28-byte) ForgeObjectProperties layout stored at
   MapVariantEntry + 0x30 and EditorRequestRaw + 0x08 (Request 5).
   See docs/engine_forge.md and crates/blam-sim/src/sandbox/properties.rs. */

#define FORGE_PROPS_SIZE          0x1c
#define FORGE_PROP_SHAPE_WIDTH    0x00 /* f32: Box width or Sphere/Cylinder radius (wu) */
#define FORGE_PROP_SHAPE_LENGTH   0x04 /* f32: Box length (wu) */
#define FORGE_PROP_SHAPE_TOP      0x08 /* f32: Cylinder/Box +height (wu) */
#define FORGE_PROP_SHAPE_BOTTOM   0x0c /* f32: Cylinder/Box -height (wu, abs on wire) */
#define FORGE_PROP_SHAPE_TYPE     0x10 /* u8: 0=none, 1=sphere, 2=cylinder, 3=box */
#define FORGE_PROP_ORDER          0x11 /* i8: spawn sequence */
#define FORGE_PROP_RESPAWN        0x12 /* u8: respawn time in seconds (0..255) */
#define FORGE_PROP_TYPE           0x13 /* u8: MultiplayerObjectType (0..27) */
#define FORGE_PROP_LABEL          0x14 /* i16: Megalo label index (-1 = none) */
#define FORGE_PROP_FLAGS          0x16 /* u8: all 8 Forge property flag bits */
#define FORGE_PROP_TEAM           0x17 /* i8: -1=none, 0..7=red..pink, 8=neutral */
#define FORGE_PROP_EXTRA0         0x18 /* u8/i8: weapon clips / tp channel / location */
#define FORGE_PROP_EXTRA1         0x19 /* u8: tp passability (5-bit mask) */
#define FORGE_PROP_COLOR          0x1a /* i8: -1=default, 0..7=primary change color */
#define FORGE_PROP_PAD            0x1b

/* All 8 bits of ForgeObjectProperties::flags (+0x16). */
#define FORGE_FLAG_UNIQUE_SPAWN   0x01u
#define FORGE_FLAG_NOT_AT_START   0x02u /* UI: Place at Start (inverted) */
#define FORGE_FLAG_SYM_SYMMETRIC  0x04u
#define FORGE_FLAG_SYM_ASYMMETRIC 0x08u
#define FORGE_FLAG_SHORTCUT       0x10u
#define FORGE_FLAG_GAME_SPECIFIC  0x20u /* hide unless required by Megalo */
#define FORGE_FLAG_PHYSICS_FIXED  0x40u
#define FORGE_FLAG_PHYSICS_PHASED 0x80u

/* 5-bit teleporter passability flags (+0x19 for mp_type 12..14). */
#define FORGE_TP_DISALLOW_PLAYERS     0x01u /* inverted: 0 allows players */
#define FORGE_TP_ALLOW_LIGHT_VEHICLES 0x02u
#define FORGE_TP_ALLOW_HEAVY_VEHICLES 0x04u
#define FORGE_TP_ALLOW_FLYING         0x08u
#define FORGE_TP_ALLOW_PROJECTILES    0x10u
#define FORGE_TP_PASSABILITY_MASK     0x1fu

#define FORGE_SHAPE_DIM_MAX_WU    200.0f
#define FORGE_SHAPE_NONE          0
#define FORGE_SHAPE_SPHERE        1
#define FORGE_SHAPE_CYLINDER      2
#define FORGE_SHAPE_BOX           3

#define FORGE_SYM_BOTH            0
#define FORGE_SYM_SYMMETRIC       1
#define FORGE_SYM_ASYMMETRIC      2

static float forge_prop_read_f32(const uint8_t *props, size_t offset) {
    float v = 0.0f;
    memcpy(&v, props + offset, sizeof v);
    return v;
}

static void forge_prop_write_f32(uint8_t *props, size_t offset, float value) {
    memcpy(props + offset, &value, sizeof value);
}

static int16_t forge_prop_read_i16(const uint8_t *props, size_t offset) {
    int16_t v = 0;
    memcpy(&v, props + offset, sizeof v);
    return v;
}

static void forge_prop_write_i16(uint8_t *props, size_t offset, int16_t value) {
    memcpy(props + offset, &value, sizeof value);
}

static float forge_clamp_shape_dim(float wu) {
    if (!isfinite(wu) || wu <= 0.0f) return 0.0f;
    return wu > FORGE_SHAPE_DIM_MAX_WU ? FORGE_SHAPE_DIM_MAX_WU : wu;
}

static int forge_prop_symmetry(const uint8_t *props) {
    uint8_t f = props[FORGE_PROP_FLAGS];
    int sym = (f & FORGE_FLAG_SYM_SYMMETRIC) != 0;
    int asym = (f & FORGE_FLAG_SYM_ASYMMETRIC) != 0;
    if (sym == asym) return FORGE_SYM_BOTH;
    return sym ? FORGE_SYM_SYMMETRIC : FORGE_SYM_ASYMMETRIC;
}

static const char *forge_symmetry_name(int sym) {
    return sym == FORGE_SYM_SYMMETRIC ? "symmetric" : sym == FORGE_SYM_ASYMMETRIC ? "asymmetric" : "both";
}

static void forge_prop_set_symmetry(uint8_t *props, int sym) {
    uint8_t f = (uint8_t)(props[FORGE_PROP_FLAGS] & ~(FORGE_FLAG_SYM_SYMMETRIC | FORGE_FLAG_SYM_ASYMMETRIC));
    if (sym == FORGE_SYM_SYMMETRIC) f |= FORGE_FLAG_SYM_SYMMETRIC;
    else if (sym == FORGE_SYM_ASYMMETRIC) f |= FORGE_FLAG_SYM_ASYMMETRIC;
    else f |= (FORGE_FLAG_SYM_SYMMETRIC | FORGE_FLAG_SYM_ASYMMETRIC);
    props[FORGE_PROP_FLAGS] = f;
}

static int forge_prop_place_at_start(const uint8_t *props) {
    return (props[FORGE_PROP_FLAGS] & FORGE_FLAG_NOT_AT_START) == 0;
}

static void forge_prop_set_place_at_start(uint8_t *props, int place) {
    if (place) props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] & ~FORGE_FLAG_NOT_AT_START);
    else props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] | FORGE_FLAG_NOT_AT_START);
}

static int forge_prop_game_specific(const uint8_t *props) {
    return (props[FORGE_PROP_FLAGS] & FORGE_FLAG_GAME_SPECIFIC) != 0;
}

static void forge_prop_set_game_specific(uint8_t *props, int enabled) {
    if (enabled) props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] | FORGE_FLAG_GAME_SPECIFIC);
    else props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] & ~FORGE_FLAG_GAME_SPECIFIC);
}

static int forge_prop_unique_spawn(const uint8_t *props) {
    return (props[FORGE_PROP_FLAGS] & FORGE_FLAG_UNIQUE_SPAWN) != 0;
}

static void forge_prop_set_unique_spawn(uint8_t *props, int enabled) {
    if (enabled) props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] | FORGE_FLAG_UNIQUE_SPAWN);
    else props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] & ~FORGE_FLAG_UNIQUE_SPAWN);
}

static int forge_prop_shortcut(const uint8_t *props) {
    return (props[FORGE_PROP_FLAGS] & FORGE_FLAG_SHORTCUT) != 0;
}

static void forge_prop_set_shortcut(uint8_t *props, int enabled) {
    if (enabled) props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] | FORGE_FLAG_SHORTCUT);
    else props[FORGE_PROP_FLAGS] = (uint8_t)(props[FORGE_PROP_FLAGS] & ~FORGE_FLAG_SHORTCUT);
}

static void forge_prop_set_physics(uint8_t *props, int mode) {
    uint8_t f = (uint8_t)(props[FORGE_PROP_FLAGS] & ~(FORGE_FLAG_PHYSICS_FIXED | FORGE_FLAG_PHYSICS_PHASED));
    if (mode == 2) f |= (FORGE_FLAG_PHYSICS_PHASED | FORGE_FLAG_PHYSICS_FIXED);
    else if (mode == 1) f |= FORGE_FLAG_PHYSICS_FIXED;
    props[FORGE_PROP_FLAGS] = f;
}

static int forge_prop_set_team(uint8_t *props, int team) {
    if (team < -1 || team > 8) return 0;
    props[FORGE_PROP_TEAM] = (uint8_t)(int8_t)team;
    return 1;
}

static const char *forge_team_name_full(int team) {
    static const char *names[] = {"red", "blue", "green", "orange", "purple", "gold", "brown", "pink", "neutral"};
    if (team == -1) return "none";
    return team >= 0 && team <= 8 ? names[team] : "neutral";
}

static int forge_prop_set_color(uint8_t *props, int color) {
    if (color < -1 || color > 7) return 0;
    props[FORGE_PROP_COLOR] = (uint8_t)(int8_t)color;
    return 1;
}

static int forge_prop_color(const uint8_t *props) {
    int8_t c = (int8_t)props[FORGE_PROP_COLOR];
    return c >= 0 && c <= 7 ? (int)c : -1;
}

static const char *forge_shape_name(int shape_type) {
    static const char *names[] = {"none", "sphere", "cylinder", "box"};
    return shape_type >= 0 && shape_type <= 3 ? names[shape_type] : "none";
}

static int forge_prop_set_shape(uint8_t *props, int shape_type, float width, float length, float top, float bottom) {
    if (shape_type < FORGE_SHAPE_NONE || shape_type > FORGE_SHAPE_BOX) return 0;
    props[FORGE_PROP_SHAPE_TYPE] = (uint8_t)shape_type;
    if (shape_type == FORGE_SHAPE_NONE) {
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_WIDTH, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_LENGTH, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_TOP, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_BOTTOM, 0.0f);
    } else if (shape_type == FORGE_SHAPE_SPHERE) {
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_WIDTH, forge_clamp_shape_dim(width));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_LENGTH, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_TOP, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_BOTTOM, 0.0f);
    } else if (shape_type == FORGE_SHAPE_CYLINDER) {
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_WIDTH, forge_clamp_shape_dim(width));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_LENGTH, 0.0f);
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_TOP, forge_clamp_shape_dim(top));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_BOTTOM, forge_clamp_shape_dim(fabsf(bottom)));
    } else {
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_WIDTH, forge_clamp_shape_dim(width));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_LENGTH, forge_clamp_shape_dim(length));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_TOP, forge_clamp_shape_dim(top));
        forge_prop_write_f32(props, FORGE_PROP_SHAPE_BOTTOM, forge_clamp_shape_dim(fabsf(bottom)));
    }
    return 1;
}

static int forge_prop_set_spare_clips(uint8_t *props, int clips) {
    if (props[FORGE_PROP_TYPE] != 1 || clips < 0 || clips > 255) return 0;
    props[FORGE_PROP_EXTRA0] = (uint8_t)clips;
    return 1;
}

static int forge_prop_set_teleporter_channel(uint8_t *props, int channel) {
    if (props[FORGE_PROP_TYPE] < 12 || props[FORGE_PROP_TYPE] > 14) return 0;
    if (channel < 0 || channel > 31) return 0;
    props[FORGE_PROP_EXTRA0] = (uint8_t)channel;
    return 1;
}

static int forge_prop_set_teleporter_passability(uint8_t *props, int mask) {
    if (props[FORGE_PROP_TYPE] < 12 || props[FORGE_PROP_TYPE] > 14) return 0;
    if (mask < 0 || mask > 31) return 0;
    props[FORGE_PROP_EXTRA1] = (uint8_t)(mask & FORGE_TP_PASSABILITY_MASK);
    return 1;
}

static int forge_prop_toggle_teleporter_pass_bit(uint8_t *props, int bit_index) {
    if (props[FORGE_PROP_TYPE] < 12 || props[FORGE_PROP_TYPE] > 14) return 0;
    if (bit_index < 0 || bit_index > 4) return 0;
    props[FORGE_PROP_EXTRA1] = (uint8_t)((props[FORGE_PROP_EXTRA1] ^ (1u << bit_index)) & FORGE_TP_PASSABILITY_MASK);
    return 1;
}

static int forge_prop_set_location_name(uint8_t *props, int location_index) {
    if (props[FORGE_PROP_TYPE] != 19 || location_index < -1 || location_index > 254) return 0;
    props[FORGE_PROP_EXTRA0] = location_index < 0 ? 0xffu : (uint8_t)location_index;
    return 1;
}

static int forge_prop_location_name(const uint8_t *props) {
    if (props[FORGE_PROP_TYPE] != 19) return -1;
    uint8_t v = props[FORGE_PROP_EXTRA0];
    return v == 0xffu ? -1 : (int)v;
}

static const char *forge_mp_type_name(int mp_type) {
    static const char *names[28] = {
        "ordinary", "weapon", "grenade", "projectile", "powerup", "equipment", "ammo pack",
        "light land vehicle", "heavy land vehicle", "flying vehicle", "turret", "device",
        "teleporter 2-way", "teleporter sender", "teleporter receiver",
        "player spawn", "respawn zone", "secondary objective", "primary objective",
        "named location", "danger zone", "fireteam 1 respawn", "fireteam 2 respawn",
        "fireteam 3 respawn", "fireteam 4 respawn", "safe volume", "kill volume",
        "cinematic camera"
    };
    return mp_type >= 0 && mp_type < 28 ? names[mp_type] : "unknown";
}
#endif
