/* Portable tests for spatial_core.h over synthetic worlds and snapshots. */
#include "spatial_core.h"
#include "locations_core.h"
#include <assert.h>
#include <stdio.h>

static uint16_t rd16(const unsigned char *p) {
    return (uint16_t)p[0] | ((uint16_t)p[1] << 8);
}

static uint32_t rd32(const unsigned char *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static int32_t rdi32(const unsigned char *p) {
    uint32_t u = rd32(p);
    int32_t s;
    memcpy(&s, &u, sizeof s);
    return s;
}

static roster_snapshot make_roster(int32_t tick, float x, float y, float z, uint16_t salt, int alive, int local,
                                   int seated, uint32_t unit) {
    roster_snapshot r;
    memset(&r, 0, sizeof r);
    r.tick = tick;
    r.count = 1;
    roster_seat *s = &r.seats[0];
    s->index = 0;
    s->salt = salt;
    s->local_user = local ? 0 : -1;
    s->unit = unit;
    s->placed_by = unit;
    s->at[0] = x;
    s->at[1] = y;
    s->at[2] = z;
    if (alive) s->flags |= ROSTER_ALIVE;
    if (local) s->flags |= ROSTER_LOCAL;
    if (seated) s->flags |= ROSTER_SEATED;
    return r;
}

static void parse_ok(const char *src, spatial_world *w) {
    static char buf[65536];
    size_t len = strlen(src);
    assert(len < sizeof buf);
    memcpy(buf, src, len + 1);
    int err = spatial_parse(buf, w);
    if (err != 0) fprintf(stderr, "unexpected parse failure on line %d\n", err);
    assert(err == 0);
}

static int parse_err(const char *src, spatial_world *w) {
    static char buf[65536];
    size_t len = strlen(src);
    assert(len < sizeof buf);
    memcpy(buf, src, len + 1);
    return spatial_parse(buf, w);
}

static void test_parse_and_shapes(void) {
    static spatial_world w;
    const char *doc =
        "mjolnir-spatial 1\n"
        "origin 100 200 300\n"
        "floor -5000\n"
        "init_zone 0\n"
        "zone 0 0x1\n"
        "zone 1 0x2\n"
        "vol 0 9 0 0 0 0 0 1 0 -1 0 0 0 0 1 100 200 50 Pit Kill Box\n"
        "vol 1 2 1 500 0 0 100 Safe Sphere\n"
        "vol 2 16 2 1000 0 0 50 40 10 Trigger-Cyl\n"
        "ceiling 0 2 Push Roof\n"
        "plane 0 0 -1 -1000\n"
        "plane 0 0 1 0\n"
        "ceiling 1 1 Soft Kill Roof\n"
        "plane 0 0 -1 -2000\n"
        "seam 0 0 1 1 50 900 -100 -100 1000 100 200\n"
        "cluster 10 0 -500 -500 -500 500 500 500\n"
        "cluster 11 0 -100 -100 -100 100 100 300\n"
        "cluster 20 1 -100 -100 -100 100 100 300\n"
        "wpoly 7 0 1 -50 -50 0 50 50 400 2\n"
        "plane 0 0 1 -400\n"
        "plane 0 0 -1 0\n"
        "end\n";
    parse_ok(doc, &w);
    assert(w.origin[0] == 100.0f && w.origin[1] == 200.0f && w.origin[2] == 300.0f);
    assert(w.has_floor && w.floor_z == -5000.0f);
    assert(w.has_init_zone && w.init_zone == 0);
    assert(w.vol_count == 3);
    assert(w.vols[0].shape == SPATIAL_SHAPE_BOX && strcmp(w.vols[0].name, "Pit Kill Box") == 0);
    assert(strcmp(w.vols[0].folded, "pit_kill_box") == 0);
    assert(w.vols[1].shape == SPATIAL_SHAPE_SPHERE && w.vols[1].radius == 100.0f);
    assert(w.vols[2].shape == SPATIAL_SHAPE_CYLINDER && w.vols[2].top == 40.0f && w.vols[2].bottom == 10.0f);
    assert(strcmp(w.vols[2].folded, "trigger_cyl") == 0);
    assert(w.ceil_count == 2 && w.ceils[0].plane_count == 2 && w.ceils[1].kind == SPATIAL_CEIL_KILL);
    assert(w.seam_count == 1 && w.seams[0].bidirectional == 1 && w.seams[0].hyst_cm == 50.0f);
    assert(w.cluster_count == 3 && w.wpoly_count == 1);

    /* Box inside test with 90-degree rotated axes + world origin (100,200,300).
       fwd=(0,1,0) ext=100 -> world y in [200, 300]; left=(-1,0,0) ext=200 -> world x in [-100, 100];
       up=(0,0,1) ext=50 -> world z in [300, 350]. */
    float p_in[3] = {50.0f, 250.0f, 325.0f};
    float p_out[3] = {150.0f, 250.0f, 325.0f};
    assert(spatial_inside_volume(p_in, &w.vols[0], w.origin) == 1);
    assert(spatial_inside_volume(p_out, &w.vols[0], w.origin) == 0);

    /* Sphere at origin (100+500=600, 200, 300), r=100 */
    float sp_in[3] = {660.0f, 260.0f, 300.0f};
    float sp_out[3] = {701.0f, 200.0f, 300.0f};
    assert(spatial_inside_volume(sp_in, &w.vols[1], w.origin) == 1);
    assert(spatial_inside_volume(sp_out, &w.vols[1], w.origin) == 0);

    /* Cylinder at (1100, 200, 300), r=50, top=40, bottom=10 */
    float cy_in[3] = {1130.0f, 230.0f, 340.0f};
    float cy_low[3] = {1100.0f, 200.0f, 289.0f};
    assert(spatial_inside_volume(cy_in, &w.vols[2], w.origin) == 1);
    assert(spatial_inside_volume(cy_low, &w.vols[2], w.origin) == 0);

    /* Malformed / NaN / truncation checks */
    assert(parse_err("badheader 1\nend\n", &w) == 1);
    assert(parse_err("mjolnir-spatial 1\nfloor NaN\nend\n", &w) == 2);
    assert(parse_err("mjolnir-spatial 1\nceiling 0 2 C\nplane 0 0 1 0\nend\n", &w) == 4);
    assert(parse_err("mjolnir-spatial 1\nfloor 0\n", &w) != 0);
    assert(parse_err("mjolnir-spatial 1\nfloor 200000000\nend\n", &w) == 2);

    /* Large outer-BSP skybox cluster bounds (Reach SWD / H2 BVR exceed 1e6 cm). */
    parse_ok("mjolnir-spatial 1\ncluster 0 2 -1797800 -1693740 -80514.8 -34233.9 1632690 826693\nend\n", &w);
    assert(w.cluster_count == 1 && w.clusters[0].bsp_index == 2 && w.clusters[0].bmin[0] == -1797800.0f);
}

static void test_h2_flight_limits(void) {
    static spatial_world w;
    parse_ok("mjolnir-spatial 1\norigin 10 20 30\nend\n", &w);
    assert(!spatial_world_has_work(&w));
    const float cm = ROSTER_WU_CM, dt = 1.0f / 60.0f;
    const float limits[6] = {0, 2 * cm, 5 * cm, 2 * cm, -3 * cm, 0};
    spatial_set_flight(&w, limits);
    const spatial_flight *f = &w.flight;
    assert(spatial_world_has_work(&w) && f->has_floor && f->floor == 30.0f);
    assert(f->center[0] == 10 + 2 * cm && f->center[1] == 20 - 3 * cm);

    roster_snapshot r = make_roster(0, f->center[0], f->center[1], f->ceiling, 1, 1, 1, 1, 0x10001u);
    roster_seat *s = &r.seats[0];
    s->placed_by = 0x20002u;
    float v[3];
    assert(!spatial_flight_velocity(f, s, 1, dt, v)); /* on the ceiling */
    s->at[2] += cm;
    assert(!spatial_flight_velocity(f, s, 0, dt, v)); /* ground vehicle */
    for (int flag = ROSTER_ALIVE; flag <= ROSTER_LOCAL; flag <<= 1) {
        s->flags ^= flag;
        assert(!spatial_flight_velocity(f, s, 1, dt, v)); /* dead, on foot, or another peer's pilot */
        s->flags ^= flag;
    }
    s->velocity[0] = cm;
    s->velocity[1] = -2 * cm;
    s->velocity[2] = 3 * cm;
    const float keep = powf(0.3f, dt);
    assert(spatial_flight_velocity(f, s, 1, dt, v));
    assert(v[0] == 1 && v[1] == 2 && fabsf(v[2] - (3 * keep - 0.1f)) < 1e-5f);
    s->at[2] = f->floor - cm;
    s->velocity[2] = -3 * cm;
    assert(spatial_flight_velocity(f, s, 1, dt, v));
    assert(fabsf(v[2] - (-3 * keep + 0.1f)) < 1e-5f);

    /* Horizontal escape and then a 6-8-10 displacement from the centre.
       Crossing the sphere and ceiling together also tests the order. */
    s->at[1] = f->center[1] + 8 * cm;
    s->at[2] = f->center[2];
    assert(spatial_flight_velocity(f, s, 1, dt, v));
    assert(fabsf(v[1] - 2.3f) < 1e-5f && fabsf(v[2] + 3 * keep) < 1e-5f);
    s->at[2] += 6 * cm;
    assert(spatial_flight_velocity(f, s, 1, dt, v));
    assert(fabsf(v[1] - 2.4f) < 1e-5f && fabsf(v[2] - ((-3 * keep - 0.4f) * keep - 0.3f)) < 1e-5f);

    /* Coagulation has no floor. A parked Banshee below zero can take off.
       An aircraft coasting up through the ceiling returns under its own
       restoring force at both supported test rates. */
    const float ceiling_only[6] = {NAN, 15 * cm, NAN, NAN, NAN, NAN};
    spatial_set_flight(&w, ceiling_only);
    s->at[2] = -2 * cm;
    assert(!spatial_flight_velocity(f, s, 1, dt, v));
    for (int rate = 30; rate <= 60; rate *= 2) {
        s->at[2] = f->ceiling + 0.1f * cm;
        s->velocity[2] = 3 * cm;
        for (int tick = 0; tick < 2 * rate && s->at[2] > f->ceiling; tick++) {
            assert(spatial_flight_velocity(f, s, 1, 1.0f / (float)rate, v));
            s->velocity[2] = v[2] * cm;
            s->at[2] += s->velocity[2] / (float)rate;
        }
        assert(s->at[2] <= f->ceiling && s->velocity[2] < 0);
        assert(!spatial_flight_velocity(f, s, 1, dt, v));
    }
    const float bad[6] = {NAN, INFINITY, cm, 0, NAN, 0};
    spatial_set_flight(&w, bad);
    assert(!spatial_world_has_work(&w));
    spatial_set_flight(&w, limits);
    parse_ok("mjolnir-spatial 1\nend\n", &w);
    assert(!spatial_world_has_work(&w)); /* new level clears the previous limits */
}

static void test_kills_soft_ceilings_and_events(void) {
    static spatial_world w;
    const char *doc =
        "mjolnir-spatial 1\n"
        "floor -1000\n"
        /* Hard kill box [0..100] x [0..100] x [0..100] */
        "vol 0 9 0 0 0 0 1 0 0 0 1 0 0 0 1 100 100 100 Hard Pit\n"
        /* Overlapping safe box [50..150] x [0..100] x [0..100] */
        "vol 1 2 0 50 0 0 1 0 0 0 1 0 0 0 1 100 100 100 Safe Arena\n"
        /* Soft kill sphere at (500, 0, 0), r=50 */
        "vol 2 13 1 500 0 0 50 Soft Zone\n"
        /* Trigger sphere at (1000, 0, 0), r=50 */
        "vol 3 16 1 1000 0 0 50 Hill Trig\n"
        /* Push soft ceiling blocking z >= 500: n=(0,0,-1), d=-500 -> n.p - d = -z + 500 <= 0 when z >= 500 */
        "ceiling 0 1 Push Box\n"
        "plane 0 0 -1 -500\n"
        /* Soft-kill ceiling blocking z >= 800 */
        "ceiling 1 1 High Kill\n"
        "plane 0 0 -1 -800\n"
        "end\n";
    parse_ok(doc, &w);

    static spatial_state st;
    static spatial_actions act;
    spatial_state_init(&w, &st);

    /* Kill floor check & 3s retry cooldown (rate=60 -> 180 ticks) */
    roster_snapshot r = make_roster(0, 0, 0, -1001.0f, 1, 1, 1, 0, 0x1001u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);
    r.tick = 179;
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);
    r.tick = 180;
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);

    /* Salt change (respawn) clears cooldown immediately; client mode never kills */
    r = make_roster(181, 0, 0, -1001.0f, 2, 1, 1, 0, 0x1002u);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(act.kill_mask == 0);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);

    /* Safe volume exempts overlapping hard kill box */
    r = make_roster(200, 75.0f, 50.0f, 50.0f, 3, 1, 1, 0, 0x1003u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);

    /* Hard kill outside safe volume kills immediately; override disables it */
    r = make_roster(201, 25.0f, 50.0f, 50.0f, 4, 1, 1, 0, 0x1004u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);
    assert(spatial_override(&w, &st, "hard_pit", 0) == 1);
    r = make_roster(202, 25.0f, 50.0f, 50.0f, 5, 1, 1, 0, 0x1005u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);

    /* Soft-kill 10s countdown at 60 Hz: no kill at +599 ticks, kill at +600 ticks */
    r = make_roster(1000, 500.0f, 0.0f, 0.0f, 6, 1, 1, 0, 0x1006u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);
    r.tick = 1599;
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);
    r.tick = 1600;
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);

    /* Soft ceiling push (z=510 -> sd=-10 -> pen=12, n=(0,0,-1)) */
    r = make_roster(1700, 0.0f, 0.0f, 510.0f, 7, 1, 1, 0, 0x1007u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.push_mask == 1);
    assert(fabsf(act.push_pen[0] - 12.0f) < 1e-4f);
    assert(act.push_normal[0][2] == -1.0f);

    /* Seated player is not pushed */
    r = make_roster(1701, 0.0f, 0.0f, 510.0f, 7, 1, 1, 1, 0x1007u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.push_mask == 0);

    /* Trigger enter & exit events */
    st.event_count = 0;
    r = make_roster(2000, 1000.0f, 0.0f, 0.0f, 8, 1, 1, 0, 0x2008u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.vol_occ[3] == 1 && st.event_count == 1);
    assert(st.events[0].vol_slot == 3 && st.events[0].kind == SPATIAL_EV_ENTER && st.events[0].unit_handle == 0x2008u);

    r = make_roster(2001, 2000.0f, 0.0f, 0.0f, 8, 1, 1, 0, 0x2008u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.vol_occ[3] == 0 && st.event_count == 2);
    assert(st.events[1].vol_slot == 3 && st.events[1].kind == SPATIAL_EV_EXIT && st.events[1].unit_handle == 0x2008u);

    /* Dying inside a trigger volume preserves the old unit handle on SPATIAL_EV_EXIT */
    st.event_count = 0;
    r = make_roster(2002, 1000.0f, 0.0f, 0.0f, 9, 1, 1, 0, 0x3009u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.event_count == 1 && st.events[0].kind == SPATIAL_EV_ENTER && st.events[0].unit_handle == 0x3009u);
    r = make_roster(2003, 1000.0f, 0.0f, 0.0f, 9, 0, 1, 0, 0);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.event_count == 2 && st.events[1].kind == SPATIAL_EV_EXIT && st.events[1].unit_handle == 0x3009u);

    /* 1-tick respawn (salt/unit change inside volume) emits EXIT(old) then ENTER(new) */
    st.event_count = 0;
    r = make_roster(2004, 1000.0f, 0.0f, 0.0f, 10, 1, 1, 0, 0x400au);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.event_count == 1 && st.events[0].kind == SPATIAL_EV_ENTER && st.events[0].unit_handle == 0x400au);
    r = make_roster(2005, 1000.0f, 0.0f, 0.0f, 11, 1, 1, 0, 0x500bu);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.event_count == 3);
    assert(st.events[1].kind == SPATIAL_EV_EXIT && st.events[1].unit_handle == 0x400au);
    assert(st.events[2].kind == SPATIAL_EV_ENTER && st.events[2].unit_handle == 0x500bu);
}

static void test_seams_clusters_and_pack(void) {
    static spatial_world w;
    const char *doc =
        "mjolnir-spatial 1\n"
        "origin 10 20 30\n"
        "init_zone 0\n"
        "zone 0 0x1\n"
        "zone 1 0x2\n"
        "vol 0 16 1 5000 0 0 10 PackVol\n"
        /* Bidirectional seam [100..200] relative to origin, hyst=50 */
        "seam 0 0 1 1 50 100 -50 -50 200 50 150\n"
        /* Coarse BSP 0 cluster + tight BSP 0 cluster + tight BSP 1 cluster */
        "cluster 1 0 -500 -500 -500 500 500 500\n"
        "cluster 2 0 -50 -50 0 50 50 400\n"
        "cluster 3 1 100 -50 0 300 50 400\n"
        /* Weather polyhedron only in BSP 0, z in [100..500] relative */
        "wpoly 5 0 1 -40 -40 100 40 40 500 2\n"
        "plane 0 0 1 -500\n"
        "plane 0 0 -1 100\n"
        "end\n";
    parse_ok(doc, &w);

    static spatial_state st;
    static spatial_actions act;
    spatial_state_init(&w, &st);
    assert(st.has_active_zone && st.active_zone == 0 && st.active_bsp_mask == 0x1);

    /* Inside cluster 2 & wpoly 5 (eye offset +150 places eye at rel z = 200 in [100..500]) */
    roster_snapshot r = make_roster(10, 10.0f, 20.0f, 80.0f, 1, 1, 1, 0, 0xabcdu);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.has_cluster && st.cluster_idx == 2 && st.cluster_bsp == 0 && st.weather_masked && st.wpoly_idx == 5);

    /* Cross seam into zone 1 (world pos 160 -> rel x = 150 in [100..200]) */
    r = make_roster(11, 160.0f, 20.0f, 80.0f, 1, 1, 1, 0, 0xabcdu);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.active_zone == 1 && st.active_bsp_mask == 0x2);
    assert(st.has_cluster && st.cluster_idx == 3 && st.cluster_bsp == 1 && !st.weather_masked);

    /* Remain inside hysteresis band [50..250] rel (world x=90 -> rel x=80): stays latched on zone 1 */
    r = make_roster(12, 90.0f, 20.0f, 80.0f, 1, 1, 1, 0, 0xabcdu);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.active_zone == 1);

    /* Step outside hysteresis band to world x=270 (rel x=260 > 250) -> unlatches, still zone 1 */
    r = make_roster(13, 270.0f, 20.0f, 80.0f, 1, 1, 1, 0, 0xabcdu);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.active_zone == 1);

    /* Re-enter seam -> transitions back 1 -> 0 */
    r = make_roster(14, 160.0f, 20.0f, 80.0f, 1, 1, 1, 0, 0xabcdu);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.active_zone == 0 && st.active_bsp_mask == 0x1);

    /* Binary pack verification */
    st.vol_occ[0] = 0x0001u;
    st.event_count = 1;
    st.events[0].vol_slot = 0;
    st.events[0].kind = SPATIAL_EV_ENTER;
    st.events[0].seat_index = 0;
    st.events[0].unit_handle = 0xabcdu;

    unsigned char buf[SPATIAL_PACKED_MAX];
    size_t n = spatial_pack(&w, &st, buf, sizeof buf);
    size_t expected = (size_t)SPATIAL_PACKED_HEADER + ROSTER_SEATS * 4u + 8u + 4u;
    assert(n == expected);
    assert(rd16(buf + 0) == SPATIAL_VERSION);
    assert(rd32(buf + 4) == st.generation);
    assert(rdi32(buf + 8) == 14);
    assert(rd16(buf + 12) == 0);
    assert(rdi32(buf + 14) == 0);
    assert(rd32(buf + 18) == 0x1u);
    assert(rd16(buf + 35) == 1);
    assert(rd16(buf + 37) == 1);
    assert(rd32(buf + SPATIAL_PACKED_HEADER) == 0xabcdu);
}

static void test_gen3_tris_slip_safe_boundary_and_rem_ds(void) {
    static spatial_world w;
    /* Triangle-soup soft_ceiling (horizontal roof z=500, n=(0,0,-1), d=-500) +
       slanted slip_surface (x in [200..400], n=(0.707107, 0, 0.707107), d=282.8427) +
       opt-in boundary safe_volume [0..100]^3 */
    const char *doc =
        "mjolnir-spatial 1\n"
        "vol 0 34 0 0 0 0 1 0 0 0 1 0 0 0 1 100 100 100 Play Boundary\n"
        "ceiling 0 0 Tri Roof\n"
        "tri -100 -100 500 100 -100 500 0 100 500 0 0 -1 -500\n"
        "ceiling 2 0 Steep Slip\n"
        "tri 400 -100 0 400 100 0 200 0 200 0.707107 0 0.707107 282.8427\n"
        "end\n";
    parse_ok(doc, &w);
    assert(w.has_safe_boundary == 1);
    assert((w.vols[0].flags & SPATIAL_VOL_SAFE) != 0);
    assert(w.ceil_count == 2 && w.ceil_tri_count == 2);
    assert(w.ceils[0].tri_count == 1 && w.ceils[1].kind == SPATIAL_CEIL_SLIP);

    static spatial_state st;
    static spatial_actions act;
    spatial_state_init(&w, &st);

    /* Inside triangle-soup slab (z=510 -> sd=-10, within XY triangle): pushes along (0,0,-1) */
    roster_snapshot r = make_roster(0, 0.0f, 10.0f, 510.0f, 1, 1, 1, 0, 0x101u);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(act.push_mask == 1);
    assert(fabsf(act.push_normal[0][2] + 1.0f) < 1e-4f);
    assert(fabsf(act.push_pen[0] - 12.0f) < 1e-3f);

    /* Outside XY triangle extent (> 60cm edge pad) does NOT trigger push */
    r = make_roster(1, 500.0f, 500.0f, 510.0f, 1, 1, 1, 0, 0x101u);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(act.push_mask == 0);

    /* Slip surface at (290, 0, 100): n=(0.707,0,0.707), downhill tangent=(0.707,0,-0.707) -> blend nz < 0.55 */
    r = make_roster(2, 290.0f, 0.0f, 100.0f, 1, 1, 1, 0, 0x101u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.push_mask == 1 && act.kill_mask == 0);
    assert(act.push_normal[0][0] > 0.70f && act.push_normal[0][2] < 0.55f);

    /* Safe boundary soft-kill countdown on client (!is_host) updates packed local_soft_rem_ds */
    r = make_roster(100, 500.0f, 500.0f, 50.0f, 2, 1, 1, 0, 0x102u);
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(act.kill_mask == 0);
    assert(st.local_soft_rem_ds == 100);
    unsigned char buf[SPATIAL_PACKED_MAX];
    size_t n = spatial_pack(&w, &st, buf, sizeof buf);
    assert(n >= SPATIAL_PACKED_HEADER);
    assert(rd16(buf + 12) == 100);

    /* At +300 ticks (5.0s left) rem_ds == 50 */
    r.tick = 400;
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.local_soft_rem_ds == 50);

    /* Back inside safe boundary [0..100]^3 clears countdown to 0 */
    r = make_roster(410, 50.0f, 50.0f, 50.0f, 2, 1, 1, 0, 0x102u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(st.local_soft_rem_ds == 0 && act.kill_mask == 0);

    /* Outside safe boundary on host for 10s (600 ticks) kills */
    r = make_roster(500, 500.0f, 500.0f, 50.0f, 2, 1, 1, 0, 0x102u);
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 0);
    r.tick = 1100;
    spatial_step(&w, &r, 60, 1, &st, &act);
    assert(act.kill_mask == 1);

    /* Dead local player (seat 0) must NOT inherit alive remote player's (seat 1) soft-kill banner */
    r.tick = 1200;
    r.count = 2;
    r.seats[0].flags = ROSTER_LOCAL; /* local alive=0 */
    r.seats[0].local_user = 0;
    r.seats[0].salt = 3;
    r.seats[1].index = 1;
    r.seats[1].salt = 1;
    r.seats[1].local_user = -1;
    r.seats[1].unit = 0x201u;
    r.seats[1].placed_by = 0x201u;
    r.seats[1].flags = ROSTER_ALIVE; /* remote outside safe boundary */
    r.seats[1].at[0] = 500.0f;
    r.seats[1].at[1] = 500.0f;
    r.seats[1].at[2] = 50.0f;
    spatial_step(&w, &r, 60, 0, &st, &act);
    assert(st.seats[1].has_soft == 1);
    assert(st.local_soft_rem_ds == 0);
}

static void test_named_locations(void) {
    static location_map map;
    char data[] = "ABC\n"
        "4 0 100 200 10 10 10 20 20 20 20 10\nUpper Floor\nPiso superior\n"
        "4 0 0 120 20 10 20 20 10 20 10 10\nLower Floor\nPiso inferior\n"
        "1 5 -10 30 50 50\nthe lift\nel ascensor";
    assert(location_parse(data, &map) && map.count == 3 && !strcmp(map.scenario, "ABC"));
    roster_snapshot snap = make_roster(1, 15, 15, 110, 1, 1, 1, 0, 3);
    snap.seats[0].index = 7;
    snap.seats[0].local_user = 0;
    snap.count = 2;
    snap.seats[1] = snap.seats[0];
    snap.seats[1].index = 2;
    snap.seats[1].local_user = 1;
    snap.seats[1].at[2] = 99;
    assert(!strcmp(location_for_user(&map, &snap, 0, 0), "Upper Floor"));
    assert(!strcmp(location_for_user(&map, &snap, 1, 1), "Piso inferior"));
    snap.seats[0].at[1] = 20; /* lower Blam Y edge is inclusive */
    assert(location_for_user(&map, &snap, 0, 0));
    snap.seats[0].at[1] = 10;
    assert(!location_for_user(&map, &snap, 0, 0));
    snap.seats[0].at[1] = 15;
    snap.seats[0].at[2] = 200;
    assert(location_for_user(&map, &snap, 0, 1));
    snap.seats[0].at[2] = 201;
    assert(!location_for_user(&map, &snap, 0, 0));
    float *p = snap.seats[0].at;
    p[0] = 53; p[1] = 54; p[2] = -10;
    assert(!strcmp(location_for_user(&map, &snap, 0, 1), "el ascensor"));
    p[1] = 54.01f;
    assert(!location_for_user(&map, &snap, 0, 0)); /* outside the circle, inside its box */
    p[1] = 54; p[2] = 31;
    assert(!location_for_user(&map, &snap, 0, 0));
    p[2] = 30;
    snap.seats[0].flags = ROSTER_ALIVE; /* remote */
    assert(!location_for_user(&map, &snap, 0, 0));
    snap.seats[0].flags = ROSTER_LOCAL; /* dead */
    assert(!location_for_user(&map, &snap, 0, 0));
    char twice[] = "ABC\n8 0 0 2 0 0 3 0 3 3 0 3 0 0 3 0 3 3 0 3\nRoom\nRoom";
    const float point[3] = {1, 1, 1};
    assert(location_parse(twice, &map) && location_contains(&map.volumes[0], point));
    char truncated[] = "ABC\n3 0 0 2 0 0 3 0\nRoom\nRoom";
    char too_many[] = "ABC\n33 0 0 2 0 0 3 0\nRoom\nRoom";
    char bad[] = "ABC\n1 3 1 2 NaN 0\nRoom\nRoom";
    assert(!location_parse(truncated, &map) && !location_parse(too_many, &map) && !location_parse(bad, &map));
}

int main(void) {
    test_named_locations();
    test_parse_and_shapes();
    test_h2_flight_limits();
    test_kills_soft_ceilings_and_events();
    test_seams_clusters_and_pack();
    test_gen3_tris_slip_safe_boundary_and_rem_ds();
    printf("spatial_core: all tests passed\n");
    return 0;
}
