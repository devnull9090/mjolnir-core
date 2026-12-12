#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "forge_properties.h"
#include "forge_requests.h"

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static int close_f(float a, float b, float eps) {
    return isfinite(a) && isfinite(b) && fabsf(a - b) <= eps;
}

static void test_request_packers(void) {
    // Request 5 alignment & +0x08 offset verification
    __declspec(align(16)) uint8_t req[FORGE_REQ_SIZE];
    memset(req, 0, sizeof req);
    uint8_t props[FORGE_PROPS_SIZE];
    memset(props, 0, sizeof props);
    props[FORGE_PROP_RESPAWN] = 45;
    props[FORGE_PROP_FLAGS] = FORGE_FLAG_PHYSICS_FIXED | FORGE_FLAG_GAME_SPECIFIC;
    props[FORGE_PROP_TEAM] = 1;

    uint8_t p5[FORGE_REQ5_PAYLOAD_SIZE];
    forge_pack_req5_properties(p5, 0xe1230007u, props);
    memcpy(req, p5, sizeof p5);
    uintptr_t sim_addr = (((uintptr_t)req + 9u) & ~(uintptr_t)1u);
    CHECK(sim_addr == (uintptr_t)(req + FORGE_REQ5_PROPS_OFFSET));
    uint32_t obj = 0;
    memcpy(&obj, req, 4);
    CHECK(obj == 0xe1230007u);
    CHECK(req[4] == 0 && req[5] == 0 && req[6] == 0 && req[7] == 0);
    CHECK(memcmp((const uint8_t *)sim_addr, props, FORGE_PROPS_SIZE) == 0);

    // Request 4 freeze_fixed
    uint8_t p4[5];
    forge_pack_req4_release(p4, 0xe0000010u, 1);
    CHECK(p4[4] == 1);
    forge_pack_req4_release(p4, 0xe0000010u, 0);
    CHECK(p4[4] == 0);

    // Request 6 quota validation + packing
    uint8_t qmin = 0, qmax = 0;
    CHECK(forge_quota_edit_validate(2, 2, 4, 50, 100, 160, 5, 1, &qmin, &qmax));
    CHECK(qmin == 2 && qmax == 2);
    // Raising max 2->4 costs +100 -> 200 >= 160 -> refused
    CHECK(!forge_quota_edit_validate(2, 2, 4, 50, 100, 160, 1, 4, &qmin, &qmax));
    // Raising max 2->3 costs +50 -> 150 < 160 -> accepted
    CHECK(forge_quota_edit_validate(2, 2, 4, 50, 100, 160, 1, 3, &qmin, &qmax));
    CHECK(qmin == 1 && qmax == 3);
    uint8_t p6[12];
    forge_pack_req6_quota(p6, 0xabcd0001u, qmin, qmax);
    uint32_t w6[3];
    memcpy(w6, p6, sizeof w6);
    CHECK(w6[0] == 0xabcd0001u && w6[1] == 1u && w6[2] == 3u);

    // Request 8 & 9 validation
    uint8_t p8[12];
    CHECK(forge_pack_req8_delete_type(p8, 12, 0, -1));
    CHECK(!forge_pack_req8_delete_type(p8, -1, 0, -1));
    CHECK(!forge_pack_req8_delete_type(p8, 12, 32, -1));
    uint8_t p9[4];
    CHECK(forge_pack_req9_delete_palette(p9, 0x00012345u));
    CHECK(!forge_pack_req9_delete_palette(p9, 0u));
    CHECK(!forge_pack_req9_delete_palette(p9, 0xffffffffu));

    // Request 11 transform packing
    float pos[3] = {1.0f, 2.0f, 3.0f};
    float f[3] = {1.0f, 0.0f, 0.0f}, l[3] = {0.0f, 1.0f, 0.0f}, u[3] = {0.0f, 0.0f, 1.0f};
    uint8_t p11[0x38];
    CHECK(forge_pack_req11_transform(p11, 0xe0000005u, pos, f, l, u));
    float scale = 0.0f, pos_out[3] = {0};
    memcpy(&scale, p11 + 4, 4);
    memcpy(pos_out, p11 + 0x2c, 12);
    CHECK(scale == 1.0f && pos_out[0] == 1.0f && pos_out[1] == 2.0f && pos_out[2] == 3.0f);
    pos[1] = NAN;
    CHECK(!forge_pack_req11_transform(p11, 0xe0000005u, pos, f, l, u));

    // Request 12 snap clamp guard
    uint8_t snap = 0;
    for (int i = 0; i <= 5; i++) CHECK(forge_pack_req12_snap(&snap, i) && snap == (uint8_t)i);
    CHECK(!forge_pack_req12_snap(&snap, -1));
    CHECK(!forge_pack_req12_snap(&snap, 6));
    CHECK(!forge_pack_req12_snap(&snap, 7));
}

static void test_3axis_euler_and_rotation(void) {
    const float deg = 0.01745329252f;
    float f[3], l[3], u[3];
    forge_basis_from_euler(35.0f * deg, -25.0f * deg, 50.0f * deg, f, l, u);
    // Orthonormal right-handed basis
    CHECK(close_f(f[0] * u[0] + f[1] * u[1] + f[2] * u[2], 0.0f, 1e-5f));
    CHECK(close_f(f[0] * l[0] + f[1] * l[1] + f[2] * l[2], 0.0f, 1e-5f));
    CHECK(close_f(l[0] * u[0] + l[1] * u[1] + l[2] * u[2], 0.0f, 1e-5f));

    float y = 0, p = 0, r = 0;
    forge_euler_from_basis(f, u, &y, &p, &r);
    CHECK(close_f(y / deg, 35.0f, 1e-3f));
    CHECK(close_f(p / deg, -25.0f, 1e-3f));
    CHECK(close_f(r / deg, 50.0f, 1e-3f));

    // Rotate identity around global Z by +90 deg -> yaw = +90, forward = (0, 1, 0)
    forge_basis_from_euler(0, 0, 0, f, l, u);
    forge_basis_rotate_axis(f, l, u, 2, 90.0f * deg, 0);
    CHECK(close_f(f[0], 0.0f, 1e-5f) && close_f(f[1], 1.0f, 1e-5f) && close_f(u[2], 1.0f, 1e-5f));
    forge_euler_from_basis(f, u, &y, &p, &r);
    CHECK(close_f(y / deg, 90.0f, 1e-3f));

    // Positive pitch nudge (+25 deg) must increase extracted pitch to +25 deg (nose up: f.z > 0, u.x < 0)
    forge_basis_from_euler(0, 0, 0, f, l, u);
    forge_basis_rotate_axis(f, l, u, 1, 25.0f * deg, 0);
    forge_euler_from_basis(f, u, &y, &p, &r);
    CHECK(close_f(p / deg, 25.0f, 1e-3f) && f[2] > 0.4f && u[0] < -0.4f);

    // Positive roll nudge (+35 deg) must increase extracted roll to +35 deg
    forge_basis_from_euler(0, 0, 0, f, l, u);
    forge_basis_rotate_axis(f, l, u, 0, 35.0f * deg, 0);
    forge_euler_from_basis(f, u, &y, &p, &r);
    CHECK(close_f(r / deg, 35.0f, 1e-3f));

    // Local pitch nudge keeps basis orthonormal and pitches nose up along local +up
    forge_basis_from_euler(90.0f * deg, 0, 0, f, l, u);
    forge_basis_rotate_axis(f, l, u, 1, 30.0f * deg, 1);
    CHECK(close_f(f[0] * u[0] + f[1] * u[1] + f[2] * u[2], 0.0f, 1e-5f));
    CHECK(f[2] > 0.49f);
}

int main(void) {
    test_request_packers();
    test_3axis_euler_and_rotation();
    printf("Forge requests & 3-axis math: %d checks passed\n", checks);
    return 0;
}
