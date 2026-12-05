#ifndef MJOLNIR_FORGE_REQUESTS_H
#define MJOLNIR_FORGE_REQUESTS_H
#include <math.h>
#include <stdint.h>
#include <string.h>

/* All 15 Forge editor requests (0..14), their exact 0x40-byte wire/queue
   packing (including Request 5's +0x08 properties offset), Request 6 quota
   clamping/budget validation, and 3-axis Euler/Basis3 math matching CU4
   0x256d30 and 0x307400. */

#define FORGE_REQ_SIZE             0x40
#define FORGE_REQ_PLAYER_OFFSET    0x38
#define FORGE_REQ_TYPE_OFFSET      0x3c
#define FORGE_REQ5_PROPS_OFFSET    0x08 /* ((uintptr_t)req + 9) & ~1 on even-aligned req */
#define FORGE_REQ5_PAYLOAD_SIZE    0x24 /* u32 object + 4 pad + 0x1c props */

enum {
    FORGE_REQ_PLACE = 0,
    FORGE_REQ_DELETE = 1,
    FORGE_REQ_TOGGLE = 2,
    FORGE_REQ_GRAB = 3,
    FORGE_REQ_RELEASE = 4,
    FORGE_REQ_SET_PROPERTIES = 5,
    FORGE_REQ_EDIT_QUOTA = 6,
    FORGE_REQ_START_NEW_ROUND = 7,
    FORGE_REQ_DELETE_ALL_TYPE = 8,
    FORGE_REQ_DELETE_ALL_PALETTE = 9,
    FORGE_REQ_DUPLICATE = 10,
    FORGE_REQ_SET_HELD_TRANSFORM = 11,
    FORGE_REQ_ROTATION_SNAP = 12,
    FORGE_REQ_MEGALO_TRIGGERS = 13,
    FORGE_REQ_AXES_MODE = 14,
};

/* Pack Request 0: Place from palette (palette 4b, entry 8b, variant 5b, pos). */
static int forge_pack_req0_place(uint8_t out[24], uint32_t palette, uint32_t entry, uint32_t variant, const float pos[3]) {
    if (palette >= 16u || entry >= 256u || variant >= 32u) return 0;
    for (int i = 0; i < 3; i++) if (!isfinite(pos[i])) return 0;
    memset(out, 0, 24);
    memcpy(out + 0x00, &palette, 4);
    memcpy(out + 0x04, &entry, 4);
    memcpy(out + 0x08, &variant, 4);
    memcpy(out + 0x0c, pos, 12);
    return 1;
}

/* Pack Request 4: Release held object (freeze_fixed = 1 freezes into Fixed physics). */
static void forge_pack_req4_release(uint8_t out[5], uint32_t object, int freeze_fixed) {
    memcpy(out, &object, 4);
    out[4] = (uint8_t)(freeze_fixed ? 1 : 0);
}

/* Pack Request 5: Set 0x1c ForgeObjectProperties at payload + 0x08 (leaving +0x04..+0x07 zero).
   All four CU4 sites (0x4078c0, 0x407c50, 0x305a90, 0x574620) read properties from
   ((uintptr_t)req + 9) & ~1 == req + 0x08 for any even-aligned 0x40-byte request buffer. */
static void forge_pack_req5_properties(uint8_t out[FORGE_REQ5_PAYLOAD_SIZE], uint32_t object, const uint8_t props[0x1c]) {
    memset(out, 0, FORGE_REQ5_PAYLOAD_SIZE);
    memcpy(out + 0x00, &object, 4);
    memcpy(out + FORGE_REQ5_PROPS_OFFSET, props, 0x1c);
}

/* Pack Request 6: Edit run-time quota min/max for an object tag. */
static void forge_pack_req6_quota(uint8_t out[12], uint32_t object_tag, uint8_t min_count, uint8_t max_count) {
    uint32_t min32 = min_count, max32 = max_count;
    memcpy(out + 0x00, &object_tag, 4);
    memcpy(out + 0x04, &min32, 4);
    memcpy(out + 0x08, &max32, 4);
}

/* Validate and clamp Request 6 quota edit per CU4 0x305cc8.
   Returns 1 if accepted (writing clamped out_min/out_max), 0 if over budget. */
static int forge_quota_edit_validate(int placed, int old_max, int max_allowed, int price,
                                     int budget_spent, int budget_total,
                                     int want_min, int want_max,
                                     uint8_t *out_min, uint8_t *out_max) {
    if (placed < 0) placed = 0;
    if (placed > 255) placed = 255;
    int cmin = want_min < 0 ? 0 : want_min > placed ? placed : want_min;
    int cmax = want_max < placed ? placed : want_max > 255 ? 255 : want_max;
    if (max_allowed > 0 && cmax > max_allowed) cmax = max_allowed;
    int delta = cmax - old_max;
    if (delta > 0 && budget_total > 0 && price > 0) {
        int64_t next_spent = (int64_t)budget_spent + (int64_t)delta * (int64_t)price;
        if (next_spent >= (int64_t)budget_total) return 0;
    }
    if (out_min) *out_min = (uint8_t)cmin;
    if (out_max) *out_max = (uint8_t)cmax;
    return 1;
}

/* Pack Request 8: Delete all of type (flat_index, variant, label; -1 = none/unset). */
static int forge_pack_req8_delete_type(uint8_t out[12], int32_t flat_index, int32_t variant, int32_t label) {
    if (flat_index < 0 || flat_index > 255) return 0;
    if (variant < -1 || variant > 31) return 0;
    if (label < -1 || label > 255) return 0;
    memcpy(out + 0x00, &flat_index, 4);
    memcpy(out + 0x04, &variant, 4);
    memcpy(out + 0x08, &label, 4);
    return 1;
}

/* Pack Request 9: Delete all entries in palette category by palette name string ID. */
static int forge_pack_req9_delete_palette(uint8_t out[4], uint32_t palette_name_sid) {
    if (palette_name_sid == 0u || palette_name_sid == 0xffffffffu) return 0;
    memcpy(out, &palette_name_sid, 4);
    return 1;
}

/* Pack Request 11: Set held object exact transform (0x38 bytes).
   Layout: +0x00 object, +0x04 scale (1.0), +0x08 forward, +0x14 left, +0x20 up, +0x2c pos. */
static int forge_pack_req11_transform(uint8_t out[0x38], uint32_t object, const float pos[3],
                                      const float forward[3], const float left[3], const float up[3]) {
    for (int i = 0; i < 3; i++) {
        if (!isfinite(pos[i]) || !isfinite(forward[i]) || !isfinite(left[i]) || !isfinite(up[i])) return 0;
    }
    float scale = 1.0f;
    memcpy(out + 0x00, &object, 4);
    memcpy(out + 0x04, &scale, 4);
    memcpy(out + 0x08, forward, 12);
    memcpy(out + 0x14, left, 12);
    memcpy(out + 0x20, up, 12);
    memcpy(out + 0x2c, pos, 12);
    return 1;
}

/* Validate Request 12 rotation snap index (0..5; applier does not clamp 6..7!). */
static int forge_pack_req12_snap(uint8_t *out, int snap_index) {
    if (snap_index < 0 || snap_index > 5) return 0;
    *out = (uint8_t)snap_index;
    return 1;
}

/* ---- 3-axis Euler <-> Orthonormal Basis3 math (matching CU4 0x256d30 / 0x307400) ---- */

static void forge_vec3_normalize(float v[3]) {
    float len = sqrtf(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
    if (len >= 0.0001f) {
        v[0] /= len;
        v[1] /= len;
        v[2] /= len;
    }
}

static void forge_vec3_cross(const float a[3], const float b[3], float out[3]) {
    float x = a[1] * b[2] - a[2] * b[1];
    float y = a[2] * b[0] - a[0] * b[2];
    float z = a[0] * b[1] - a[1] * b[0];
    out[0] = x;
    out[1] = y;
    out[2] = z;
}

/* Builds orthonormal (forward, left, up) from (yaw, pitch, roll) in radians,
   mirroring CU4 0x256d30 + 0x307400 (left = up x forward). */
static void forge_basis_from_euler(float yaw, float pitch, float roll,
                                   float forward[3], float left[3], float up[3]) {
    float sy = sinf(yaw), cy = cosf(yaw);
    float sp = sinf(pitch), cp = cosf(pitch);
    float sr = sinf(roll), cr = cosf(roll);
    forward[0] = cy * cp;
    forward[1] = cr * sy - cy * sp * sr;
    forward[2] = sr * sy + cy * sp * cr;
    up[0] = -sp;
    up[1] = -(cp * sr);
    up[2] = cp * cr;
    forge_vec3_cross(up, forward, left);
    forge_vec3_normalize(forward);
    forge_vec3_normalize(up);
    forge_vec3_normalize(left);
}

/* Extracts (yaw, pitch, roll) in radians from (forward, up), mirroring CU4 0x307400. */
static void forge_euler_from_basis(const float forward[3], const float up[3],
                                   float *out_yaw, float *out_pitch, float *out_roll) {
    float ux = up[0];
    if (ux < -1.0f) ux = -1.0f;
    if (ux > 1.0f) ux = 1.0f;
    float pitch = -asinf(ux);
    float cp = cosf(pitch);
    float yaw, roll;
    if (cp <= 0.0001f) {
        roll = 0.0f;
        yaw = atan2f(forward[1], up[2] * forward[0] - up[0] * forward[2]);
    } else {
        roll = atan2f(-up[1] / cp, up[2] / cp);
        float num = (up[2] * forward[1] - up[1] * forward[2]) / cp;
        float den = forward[0] / cp;
        yaw = atan2f(num, den);
    }
    if (out_yaw) *out_yaw = yaw;
    if (out_pitch) *out_pitch = pitch;
    if (out_roll) *out_roll = roll;
}

/* Rodrigues rotation of vector `v` around unit `axis` by `angle` radians (CU4 0x1a0240). */
static void forge_vec3_rotate_axis(float v[3], const float axis[3], float angle) {
    float s = sinf(angle), c = cosf(angle);
    float d = v[0] * axis[0] + v[1] * axis[1] + v[2] * axis[2];
    float cx[3];
    forge_vec3_cross(axis, v, cx);
    float nx = v[0] * c + cx[0] * s + axis[0] * d * (1.0f - c);
    float ny = v[1] * c + cx[1] * s + axis[1] * d * (1.0f - c);
    float nz = v[2] * c + cx[2] * s + axis[2] * d * (1.0f - c);
    v[0] = nx;
    v[1] = ny;
    v[2] = nz;
}

/* Rotates an orthonormal basis around axis (0=Roll/X, 1=Pitch/Y, 2=Yaw/Z) by
   `delta_rad` in either global world axes (local_mode == 0) or the basis's
   own local axes (local_mode != 0). Pitch (axis 1) rotates around -Y/-left so
   positive delta_rad increases pitch (nose up), matching forge_basis_from_euler. */
static void forge_basis_rotate_axis(float forward[3], float left[3], float up[3],
                                    int axis, float delta_rad, int local_mode) {
    float rot_axis[3];
    if (local_mode) {
        const float *src = axis == 0 ? forward : axis == 1 ? left : up;
        memcpy(rot_axis, src, 12);
    } else {
        rot_axis[0] = axis == 0 ? 1.0f : 0.0f;
        rot_axis[1] = axis == 1 ? 1.0f : 0.0f;
        rot_axis[2] = axis == 2 ? 1.0f : 0.0f;
    }
    forge_vec3_normalize(rot_axis);
    float angle = axis == 1 ? -delta_rad : delta_rad;
    forge_vec3_rotate_axis(forward, rot_axis, angle);
    forge_vec3_rotate_axis(up, rot_axis, angle);
    forge_vec3_normalize(forward);
    forge_vec3_cross(up, forward, left);
    forge_vec3_normalize(left);
    forge_vec3_cross(forward, left, up);
    forge_vec3_normalize(up);
}
#endif
