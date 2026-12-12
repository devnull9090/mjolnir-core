#include <assert.h>
#include <stdio.h>
#include "warfare_core.h"

static warfare_sample sample(uint32_t unit) {
    warfare_sample s; memset(&s, 0, sizeof s); s.valid = 1; s.unit = unit;
    s.carrier_clear = 1; s.velocity_valid = 1;
    s.parent = WARFARE_NONE; s.local_user = 0; s.position[2] = 150; return s;
}
/* The flight a player could ride before reinforcements existed: the
 * insertion in phase 1, nothing otherwise. */
static warfare_sortie insertion(int phase, float age, float duration) {
    warfare_sortie f; memset(&f, 0, sizeof f);
    if (phase == 1) { f.active = f.boarding = f.flying = 1; f.age = age; f.duration = duration; }
    return f;
}
static void step_for(warfare_player *p, warfare_sample *s, int phase, float age, float duration, float dt,
                     int key, warfare_output *o) {
    warfare_sortie f = insertion(phase, age, duration);
    warfare_step(p, s, phase, &f, dt, key, o);
}
static void step(warfare_player *p, warfare_sample *s, int phase, float age, int key, warfare_output *o) {
    step_for(p, s, phase, age, WARFARE_INSERTION_SECONDS, 1.0f / 60.0f, key, o);
}

static void test_routes(void) {
    unsigned flags = 0;
    for (int team = 0; team < 2; team++) {
        flags |= warfare_layout_flag(warfare_routes[team].start);
        flags |= warfare_layout_flag(warfare_routes[team].end);
        assert(warfare_route_distance2(team, warfare_routes[team].end) < 0.001f);
        assert(warfare_route_distance2(1 - team, warfare_routes[team].end) > 100);
        float v[3], position[3]; memcpy(position, warfare_routes[team].start, sizeof position);
        assert(warfare_flight_velocity(team, 0, 1, position, v));
        assert(sqrtf(warfare_dot(v, v)) <= 30.001f); /* short test variant cannot overspeed */
        assert(warfare_flight_velocity(team, 0, 120, position, v));
        assert(fabsf(v[0]) < 15 && fabsf(v[0]) > 14);
        for (int n = 0; n < 600; n++) {
            assert(warfare_flight_velocity(team, (float)n * 0.1f, 60, position, v));
            for (int k = 0; k < 3; k++) position[k] += v[k] * 0.1f;
            position[2] -= 0.07f; /* measured old-flight drift, externally imposed */
            assert(sqrtf(warfare_dot(v, v)) <= 30.001f);
        }
        assert(fabsf(position[0] - warfare_routes[team].end[0]) < 1);
        assert(fabsf(position[2] - warfare_routes[team].end[2]) < 2);
        position[2] = warfare_scenario_max[2] + 1;
        assert(!warfare_flight_velocity(team, 1, 60, position, v));
    }
    assert(flags == 15);
    const float old_flag[3] = {-180, -65, 150};
    assert(warfare_layout_flag(old_flag) == 0); /* old PWR pak cannot arm new DLL */
    assert(flags != WARFARE_LAYOUT_MARKER_MASK); /* routes alone cannot arm a mismatched map */
    for (int marker = 4; marker < WARFARE_LAYOUT_MARKERS; marker++) {
        flags |= warfare_layout_flag(warfare_layout_markers[marker]);
        float stale[3]; memcpy(stale, warfare_layout_markers[marker], sizeof stale); stale[2] += 0.1f;
        assert(warfare_layout_flag(stale) == 0);
    }
    assert(flags == WARFARE_LAYOUT_MARKER_MASK);
    for (int yaw_index = 0; yaw_index < 4; yaw_index++) for (int pitch_index = -1; pitch_index <= 1; pitch_index++) {
        float yaw = (float)yaw_index * 1.57079632679f, pitch = (float)pitch_index * 0.3f, roll = 0.4f;
        float f[3] = {cosf(yaw) * cosf(pitch), sinf(yaw) * cosf(pitch), sinf(pitch)};
        float u[3] = {-cosf(yaw) * sinf(pitch), -sinf(yaw) * sinf(pitch), cosf(pitch)}, l[3], rolled[3];
        warfare_cross(u, f, l);
        for (int k = 0; k < 3; k++) rolled[k] = u[k] * cosf(roll) + l[k] * sinf(roll);
        warfare_cross(rolled, f, l);
        float wanted[3] = {28.33333f, 0, 1.5f}, local[3];
        assert(warfare_velocity_frame(f, rolled, wanted, local));
        for (int k = 0; k < 3; k++) {
            float actual = f[k] * local[0] + l[k] * local[1] + rolled[k] * local[2];
            assert(fabsf(actual - wanted[k]) < 0.0001f);
        }
        assert(!warfare_velocity_frame(f, f, wanted, local));
    }
    assert(fabsf(warfare_forced_exit(1) - 0.9f) < 0.0001f);
    assert(fabsf(warfare_forced_exit(120) - 108) < 0.0001f);
}

static void test_nonflat_drop(void) {
    const float floors[] = {-8, 36, 120, 400};
    for (int floor = 0; floor < 4; floor++) {
        warfare_player p; warfare_player_reset(&p);
        warfare_sample s = sample(42); warfare_output o;
        p.unit = 42; p.stage = WF_CANOPY; p.departure_z = warfare_routes[0].start[2]; p.protected_fall = 1; p.saw_insertion = 1;
        s.position[0] = 900; s.position[2] = floors[floor]; s.velocity[0] = 3; s.velocity[2] = -1;
        for (int n = 0; n < 30; n++) step(&p, &s, 2, 1, 0, &o);
        assert(p.stage == WF_CANOPY && p.protected_fall); /* sliding is not a stationary landing */
        s.velocity[0] = 0; s.velocity[2] = 0; s.support_world = 1;
        for (int n = 0; n < 20; n++) step(&p, &s, 2, 2, 0, &o);
        assert(p.stage == WF_LANDED && !p.protected_fall);
    }
    warfare_player p; warfare_player_reset(&p); warfare_sample s = sample(42); warfare_output o;
    p.unit = 42; p.stage = WF_CANOPY; p.departure_z = 240; p.protected_fall = 1;
    s.position[0] = 1100; /* outside new layout, but still a valid sampled coordinate */
    assert(warfare_finite_sample(&s));
    step(&p, &s, 2, 1, 0, &o);
    assert(p.stage == WF_FAILED && (o.flags & (WF_HOME | WF_UNPROTECT)) == (WF_HOME | WF_UNPROTECT));
    warfare_player_reset(&p); s = sample(43); p.unit = 43; p.stage = WF_SEATED; p.saw_insertion = 1;
    s.parent = 12; s.parent_is_transport = 1;
    step_for(&p, &s, 1, 0.89f, 1, 1.0f / 60, 0, &o); assert(p.stage == WF_SEATED);
    step_for(&p, &s, 1, 0.91f, 1, 1.0f / 60, 0, &o); assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));
}

static void test_high_altitude_late_exit(void) {
    /* Conservative no-air-friction launch from the forced-exit point. Native
     * drag must keep the full descent inside the map and release protection
     * when landing on either a low valley or high mountain, before timeout. */
    const float floors[] = {50, 170, 400};
    for (int team = 0; team < 2; team++) for (int floor = 0; floor < 3; floor++) {
        warfare_player p; warfare_player_reset(&p); warfare_sample s = sample(42); warfare_output o;
        p.unit = 42; p.stage = WF_FALLING; p.protected_fall = 1; p.saw_insertion = 1; s.team = team;
        float fraction = WARFARE_FORCED_EXIT_SECONDS / WARFARE_INSERTION_SECONDS;
        for (int k = 0; k < 3; k++)
            s.position[k] = warfare_routes[team].start[k] + (warfare_routes[team].end[k] - warfare_routes[team].start[k]) * fraction;
        p.departure_z = s.position[2];
        assert(p.departure_z > 500 && p.departure_z > floors[floor]);
        warfare_route_velocity(team, WARFARE_INSERTION_SECONDS, s.velocity); s.velocity[2] = -1;
        int landed = 0;
        for (int n = 0; n < (int)(WARFARE_DESCENT_TIMEOUT_SECONDS * 60); n++) {
            s.velocity[2] -= 9.8f / 60;
            step(&p, &s, 2, (float)n / 60, 0, &o);
            assert(p.stage != WF_FAILED);
            if (o.flags & WF_VELOCITY) memcpy(s.velocity, o.velocity, sizeof s.velocity);
            for (int k = 0; k < 3; k++) s.position[k] += s.velocity[k] / 60;
            if (s.position[2] <= floors[floor]) { s.position[2] = floors[floor]; s.velocity[2] = 0; s.support_world = 1; }
            assert(warfare_inside(s.position, warfare_play_min, warfare_play_max));
            if (p.stage == WF_LANDED) { landed = 1; break; }
        }
        assert(landed && !p.protected_fall && p.elapsed < WARFARE_DESCENT_TIMEOUT_SECONDS);
    }
}

static void test_world_support(void) {
    const float up[3] = {0,0,1}, slope[3] = {0.6f,0,0.8f}, wall[3] = {1,0,0}, bad[3] = {0,NAN,1};
    assert(warfare_world_support(8, 123, 0, -1, WARFARE_NONE, up)); /* shell */
    assert(warfare_world_support(8, 77, 0, 4702, WARFARE_NONE, slope)); /* static instance */
    assert(!warfare_world_support(0, 123, 0, -1, WARFARE_NONE, up)); /* stale record */
    assert(!warfare_world_support(8, -1, 0, -1, WARFARE_NONE, up)); /* no surface */
    assert(!warfare_world_support(8, 123, -1, -1, WARFARE_NONE, up));
    assert(!warfare_world_support(8, 123, 0, -1, 0x12340001, up)); /* Pelican/dynamic support */
    assert(!warfare_world_support(8, 123, 0, -1, WARFARE_NONE, wall));
    assert(!warfare_world_support(8, 123, 0, -1, WARFARE_NONE, bad));
}

static void test_ejection_bounds(void) {
    for (int team = 0; team < 2; team++) for (int pitch = -1; pitch <= 1; pitch++) {
        float direction = team ? -1.0f : 1.0f;
        float center[3] = {direction * 700, direction * -180, 335};
        float forward[3] = {direction * cosf(pitch * 0.3f), 0, sinf(pitch * 0.3f)};
        float rider[3] = {center[0]+1,center[1]+2,center[2]}, origin[3] = {rider[0],rider[1],rider[2]-1};
        float point[3], after_center[3];
        assert(!warfare_carrier_clear(center, 18, rider, 1.2f));
        assert(warfare_ejection_point(center, 18, forward, rider, 1.2f, origin, point));
        for (int k = 0; k < 3; k++) after_center[k] = point[k] + rider[k] - origin[k];
        assert(warfare_carrier_clear(center, 18, after_center, 1.2f));
        assert((point[0]-center[0])*direction < -22);
        assert(fabsf(point[2]-origin[2]) < 0.001f);
        assert(!warfare_ejection_point(center, NAN, forward, rider, 1.2f, origin, point));
        float vertical[3] = {0,0,1};
        assert(!warfare_ejection_point(center, 18, vertical, rider, 1.2f, origin, point));
        center[0] = -949; forward[0] = 1; forward[2] = 0;
        assert(!warfare_ejection_point(center, 18, forward, rider, 1.2f, origin, point));
    }
}

static void test_carrier_deck_and_airborne_pause(void) {
    warfare_player p; warfare_player_reset(&p); warfare_sample s = sample(42); warfare_output o;
    p.unit = s.unit; p.carrier = 0x12340005; p.stage = WF_SEATED; p.protected_fall = 1; p.saw_insertion = 1;
    s.parent = p.carrier; s.parent_is_transport = 1; s.carrier_clear = 0;
    step(&p, &s, 1, 54, 0, &o);
    assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));
    s.parent = WARFARE_NONE; s.parent_is_transport = 0;
    /* objects_detach succeeded, but the biped is still in the cabin. */
    int clear_commands = 0;
    for (int n = 0; n < 45; n++) {
        step(&p, &s, 1, 55, 0, &o);
        clear_commands += !!(o.flags & WF_CLEAR_CABIN);
        assert(p.stage == WF_EXITING && p.protected_fall && !(o.flags & WF_UNPROTECT));
    }
    assert(clear_commands >= 2 && clear_commands <= 4);
    s.carrier_clear = 1; s.position[2] = 337;
    step(&p, &s, 1, 56, 0, &o);
    assert(p.stage == WF_FALLING && (o.flags & WF_VELOCITY));
    s.position[2] = 325.935f; /* exact V8 false landing altitude */
    s.velocity[2] = 0;
    for (int n = 0; n < 180; n++) step(&p, &s, 2, 3, n == 60, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall); /* no terrain support */
    s.support_world = 1; s.carrier_clear = 0;
    for (int n = 0; n < 30; n++) step(&p, &s, 2, 4, 0, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall); /* even stale ground cannot credit a nearby carrier */
    s.carrier_clear = 1; s.velocity_valid = 0;
    for (int n = 0; n < 30; n++) step(&p, &s, 2, 5, 0, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall);
    s.velocity_valid = 1;
    for (int n = 0; n < 10; n++) step(&p, &s, 2, 6, 0, &o);
    s.support_world = 0; step(&p, &s, 2, 6, 0, &o);
    s.support_world = 1;
    for (int n = 0; n < 10; n++) step(&p, &s, 2, 6, 0, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall); /* support must be continuous */
    for (int n = 0; n < 10; n++) step(&p, &s, 2, 6, 0, &o);
    assert(p.stage == WF_LANDED && !p.protected_fall);
    /* Reattachment to a transport must retry exit, not count as landing. */
    p.stage = WF_CANOPY; p.protected_fall = 1; s.parent = p.carrier; s.parent_is_transport = 1;
    step(&p, &s, 2, 6, 0, &o);
    assert(p.stage == WF_EXITING && p.protected_fall && (o.flags & WF_EXIT) && !(o.flags & WF_UNPROTECT));
    /* Unverifiable clearance has a bounded existing failure/home path. */
    s.parent = WARFARE_NONE; s.parent_is_transport = 0; s.carrier_clear = 0;
    for (int n = 0; n < 185; n++) step(&p, &s, 2, 7, 0, &o);
    assert(p.stage == WF_FAILED && !p.protected_fall);
    /* Boarding another vehicle does not inject canopy motion or make a
     * later exit fail merely because the ride exceeded the drop timeout. */
    p.stage = WF_CANOPY; p.protected_fall = 1; p.elapsed = 119;
    s.parent = 0x12340009; s.parent_is_transport = 0; s.carrier_clear = 1;
    for (int n = 0; n < 180; n++) step(&p, &s, 2, 200, 0, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall && p.elapsed == 0 && o.flags == 0);
    s.parent = WARFARE_NONE; s.position[2] = 150; s.support_world = 1;
    for (int n = 0; n < 20; n++) step(&p, &s, 2, 201, 0, &o);
    assert(p.stage == WF_LANDED && !p.protected_fall);
    /* A joiner's samples: unbroken contact, but velocity gappy and jittering
     * (never three-tenths of a second still). A second of contact lands it;
     * a break in contact starts the second again. */
    p.stage = WF_CANOPY; p.protected_fall = 1; p.elapsed = 10; p.stable = p.grounded = 0;
    for (int n = 0; n < 50; n++) {
        s.velocity_valid = n % 3 != 0; s.velocity[2] = (n & 1) ? 0.9f : -0.8f;
        step(&p, &s, 2, 202, 0, &o);
    }
    assert(p.stage == WF_CANOPY && p.protected_fall);
    s.support_world = 0; step(&p, &s, 2, 202, 0, &o); s.support_world = 1;
    for (int n = 0; n < 50; n++) {
        s.velocity_valid = n % 3 != 0; s.velocity[2] = (n & 1) ? 0.9f : -0.8f;
        step(&p, &s, 2, 202, 0, &o);
    }
    assert(p.stage == WF_CANOPY && p.protected_fall);
    for (int n = 0; n < 12; n++) step(&p, &s, 2, 203, 0, &o);
    assert(p.stage == WF_LANDED && !p.protected_fall);
    s.velocity[2] = 0; s.velocity_valid = 1;
}

#include "warfare_inventory.h"

typedef struct { float opened, landed, remaining, horizontal, max_sink, final_sink; int splat; } flight_result;

static flight_result fly_course(int rate, float open_at, int brake) {
    float dt = 1.0f / rate;
    warfare_player p; warfare_player_reset(&p);
    warfare_sample s = sample(42); warfare_output o;
    p.unit = s.unit; p.stage = WF_EXITING; p.protected_fall = 1; p.saw_insertion = 1;
    s.position[0] = -590; s.position[1] = -130; s.position[2] = 550; s.facing[0] = 1;
    p.carrier_velocity[0] = 15;
    float x0 = s.position[0];
    flight_result result = {0};
    for (int tick = 0; tick < 90*rate; tick++) {
        float age = tick * dt;
        s.brake = brake;
        int key = open_at >= 0 && tick == (int)ceilf(open_at * rate);
        step_for(&p, &s, 2, age, 60, dt, key, &o);
        assert(p.stage != WF_FAILED);
        if (p.stage == WF_CANOPY && !result.opened) {
            result.opened = age;
            result.remaining = s.position[2] - warfare_terrain(s.position[0], s.position[1], 0);
        }
        if (p.stage == WF_LANDED) {
            result.landed = age;
            result.horizontal = s.position[0] - x0;
            result.splat = (o.flags & WF_SPLAT) != 0;
            return result;
        }
        if (o.flags & WF_VELOCITY) memcpy(s.velocity, o.velocity, sizeof s.velocity);
        result.max_sink = fmaxf(result.max_sink, -s.velocity[2]);
        if (p.stage == WF_CANOPY && !s.support_world) result.final_sink = -s.velocity[2];
        for (int k=0; k<3; k++) s.position[k] += s.velocity[k] * dt;
        float terrain = warfare_terrain(s.position[0], s.position[1], 0);
        if (s.position[2] <= terrain) {
            s.position[2] = terrain; s.support_world = 1;
            memset(s.velocity, 0, sizeof s.velocity);
        }
    }
    assert(!"Flight did not land");
    return result;
}

static void test_flight_controls(void) {
    flight_result early = fly_course(60, 1, 0), brake = fly_course(60, 1, 1);
    flight_result never = fly_course(60, -1, 0);
    assert(early.opened == 1 && early.landed > 19 && early.landed < 35 && !early.splat && !brake.splat);
    assert(brake.landed > early.landed && brake.landed < 50 && brake.horizontal < early.horizontal);
    assert(fabsf(early.final_sink - 16.0f) < 0.1f && fabsf(brake.final_sink - 10.5f) < 0.1f);
    /* The chute never opens itself: no pull meets the ground at freefall
     * speed, and the contact is fatal (WF_SPLAT), at any tick rate. */
    assert(!never.opened && never.splat && never.max_sink > 45 && never.landed < early.landed);
    for (int rate=30; rate<=120; rate*=2) {
        flight_result r = fly_course(rate, -1, 0);
        assert(!r.opened && r.splat && fabsf(r.landed - never.landed) < 0.13f);
    }
    /* A pull in the last moments is too late to shed freefall speed; one
     * with room to spare lands. */
    flight_result late = fly_course(60, never.landed - 0.4f, 0);
    flight_result timely = fly_course(60, never.landed - 4.0f, 0);
    assert(late.opened && late.splat && timely.opened && !timely.splat);
    printf("PWR 550m route exit above red home: no pull hits at %.1fm/s after %.2fs (splat); "
           "a pull 0.4s out splats, 4s out lands at %.2fs; 1s pull landed %.2fs/%.0fm forward, held brake %.2fs/%.0fm forward.\n",
           never.max_sink, never.landed, timely.landed, early.landed, early.horizontal, brake.landed, brake.horizontal);
    warfare_player p; warfare_player_reset(&p); warfare_sample s = sample(42); warfare_output o;
    p.unit = s.unit; p.stage = WF_CANOPY; p.departure_z = 550; s.position[2] = 350;
    s.facing[0] = 1; s.right_input = 1;
    for (int n=0; n<180; n++) step(&p,&s,2,0,0,&o);
    assert(o.velocity[0] > 13 && o.velocity[1] < -13 && p.steering > 0.99f);
    s.facing[0] = 0; s.facing[1] = 1; s.right_input = 0; s.forward_input = 1;
    for (int n=0; n<240; n++) step(&p,&s,2,0,0,&o);
    assert(o.velocity[1] > 27 && fabsf(o.velocity[0]) < 0.2f && fabsf(p.steering) < 0.01f);
    s.brake = 1;
    for (int n=0; n<240; n++) step(&p,&s,2,0,0,&o);
    assert(p.braking && fabsf(o.velocity[1]-12) < 0.1f && fabsf(o.velocity[2]+10.5f) < 0.1f);
    s.brake = 0; s.support_world = 1; step(&p,&s,2,0,0,&o);
    assert(!(o.flags & WF_VELOCITY));

    /* One tap leaves the seat. A distinct tap during line stretch is
     * retained until deployment is safe without requiring a third press. */
    warfare_player_reset(&p); s = sample(42); s.position[2] = 550;
    p.unit = s.unit; p.stage = WF_SEATED; p.saw_insertion = 1;
    s.parent = 45; s.parent_is_transport = 1; s.carrier_clear = 0;
    step(&p,&s,1,0.2f,1,&o);
    assert(p.stage == WF_EXITING && !p.deploy_requested);
    step(&p,&s,1,0.3f,1,&o); assert(p.deploy_requested);
    s.parent = WARFARE_NONE; s.parent_is_transport = 0; s.carrier_clear = 1;
    step(&p,&s,1,0.4f,0,&o); assert(p.stage == WF_FALLING);
    for (int n=0;n<17;n++) step(&p,&s,1,0.6f,0,&o);
    assert(p.stage == WF_CANOPY && !p.deploy_requested);
}

static int inventory_calls, inventory_grants, inventory_clears, reject_next;
static int fake_inventory_submit(const char *command) {
    inventory_calls++;
    if (strstr(command, "pwr_unarmed true false")) inventory_clears++;
    if (strstr(command, "pwr_starter false false")) inventory_grants++;
    if (reject_next) { reject_next = 0; return 0; }
    return 1;
}
static void test_owned_inventory(void) {
    warfare_inventory kit = {0};
    warfare_player p; warfare_player_reset(&p); warfare_output o; warfare_sample s = sample(42);
    p.unit=42; p.stage=WF_EXITING; p.protected_fall=1; p.saw_insertion=1;
    step(&p,&s,1,20,0,&o);
    assert(p.stage==WF_FALLING);
    warfare_inventory_apply(&kit,80,s.unit,3,o.flags,fake_inventory_submit);
    assert(kit.cleared && inventory_calls==1 && inventory_clears==1 && inventory_grants==0);
    s.position[2]=100; s.velocity[2]=-5;
    for(int n=0;n<160;n++) {
        step(&p,&s,1,21,n==0,&o); /* the player pulls: the chute never opens itself */
        warfare_inventory_apply(&kit,80,s.unit,3,o.flags,fake_inventory_submit);
    }
    assert(p.stage==WF_CANOPY && inventory_calls==1);
    s.support_world=1; s.velocity[2]=0;
    for(int n=0;n<120;n++) {
        step(&p,&s,2,1,0,&o);
        warfare_inventory_apply(&kit,80,s.unit,3,o.flags,fake_inventory_submit);
    }
    assert(p.stage==WF_LANDED && !kit.cleared && inventory_calls==2 && inventory_grants==1);
    warfare_inventory_apply(&kit,80,43,4,WF_LOWER_WEAPON,fake_inventory_submit);
    reject_next=1;
    warfare_inventory_apply(&kit,80,43,4,WF_RAISE_WEAPON,fake_inventory_submit);
    assert(kit.cleared && kit.restoring && inventory_grants==2);
    for(int n=0;n<35;n++) warfare_inventory_apply(&kit,80,43,4,0,fake_inventory_submit);
    assert(!kit.cleared && !kit.restoring && inventory_grants==3);
    warfare_inventory_apply(&kit,80,43,4,WF_LOWER_WEAPON,fake_inventory_submit);
    reject_next=1;
    warfare_inventory_apply(&kit,80,43,4,WF_RAISE_WEAPON,fake_inventory_submit);
    int grants=inventory_grants;
    warfare_inventory_apply(&kit,80,44,4,0,fake_inventory_submit);
    warfare_inventory_apply(&kit,80,44,4,WF_RAISE_WEAPON,fake_inventory_submit);
    assert(inventory_grants==grants && !kit.cleared && !kit.restoring);
    warfare_inventory_apply(&kit,80,45,4,WF_LOWER_WEAPON,fake_inventory_submit);
    warfare_inventory_apply(&kit,81,45,4,WF_RAISE_WEAPON,fake_inventory_submit);
    assert(inventory_grants==grants);
    reject_next=1;
    warfare_inventory_apply(&kit,81,46,4,WF_LOWER_WEAPON,fake_inventory_submit);
    warfare_inventory_apply(&kit,81,46,4,WF_RAISE_WEAPON,fake_inventory_submit);
    assert(inventory_grants==grants);
    puts("inventory: once on exit/ground, additive retry only on rejection, salt/instance reset and rejected clear passed");
}

/* Another machine's rider, stepped on the host: accepted only as remote, it
 * boards (the host seats it), leaves on a relayed jump, and a stop releases it. */
static void test_remote_rider(void) {
    warfare_player p; warfare_player_reset(&p); warfare_output o;
    warfare_sample s = sample(77); s.local_user = -1;
    assert(!warfare_finite_sample(&s));
    s.remote = 1; assert(warfare_finite_sample(&s));
    step(&p, &s, 0, 0, 0, &o);
    step(&p, &s, 1, 0, 0, &o);
    assert(p.stage == WF_BOARDING && (o.flags & WF_BOARD) && (o.flags & WF_PROTECT));
    s.parent = 900; s.parent_is_transport = 1; s.carrier_clear = 0;
    step(&p, &s, 1, 1, 0, &o); assert(p.stage == WF_SEATED);
    step(&p, &s, 1, 2, 0, &o); assert(p.stage == WF_SEATED);
    step(&p, &s, 1, 3, 1, &o);
    assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));
    warfare_stop(&p, &s, &o);
    assert((o.flags & WF_EXIT) && (o.flags & WF_UNPROTECT));
}


/* Reinforcement waves: the schedule from the combat clock, a respawn boarding
 * the parked Pelican, waiting seated, declining, and the wave's own exit. */
static void at_home(warfare_sample *s) {
    const float *home = warfare_layout_markers[4 + (s->team == 1)];
    s->position[0] = home[0] + 10; s->position[1] = home[1] - 5; s->position[2] = home[2];
}
static void test_reinforcements(void) {
    warfare_sortie f;
    warfare_reinforcement_sortie(12, 60, 30, &f);
    assert(f.active && f.boarding && !f.flying && f.id == 1);          /* parked before wave 1 */
    warfare_reinforcement_sortie(60.5f, 60, 30, &f);
    assert(f.active && !f.boarding && f.flying && f.id == 1 && fabsf(f.age - 0.5f) < 1e-4f);
    warfare_reinforcement_sortie(95, 60, 30, &f);
    assert(f.boarding && !f.flying && f.id == 2);                        /* flight over, parked for wave 2 */
    warfare_reinforcement_sortie(12, 0, 30, &f); assert(!f.active);     /* a map without waves */

    const float dt = 1.0f / 60;
    warfare_player p; warfare_player_reset(&p);
    warfare_sample s = sample(70); s.team = 0; warfare_output o;
    const float *home = warfare_layout_markers[4];
    /* Away from home (walked off, or driving): never boarded. */
    s.position[0] = home[0] + 60; s.position[1] = home[1];
    warfare_sortie early; warfare_reinforcement_sortie(20, 60, 30, &early);
    warfare_step(&p, &s, 2, &early, dt, 0, &o); assert(p.stage == WF_GROUND && !(o.flags & WF_BOARD));
    warfare_player_reset(&p); at_home(&s);
    warfare_sortie parked; warfare_reinforcement_sortie(20, 60, 30, &parked);
    /* A fresh spawn in combat boards, protected. */
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    assert(p.stage == WF_BOARDING && (o.flags & WF_BOARD) && (o.flags & WF_PROTECT) && p.sortie == 1);
    s.parent = 12; s.parent_is_transport = 1;
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_SEATED);
    /* Waiting while parked: stays seated for as long as it takes. */
    for (int n = 0; n < 600; n++) { warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_SEATED && !(o.flags & WF_EXIT)); }
    /* The wave leaves: still seated; jump now leaves the cabin. */
    warfare_sortie flying; warfare_reinforcement_sortie(61, 60, 30, &flying);
    warfare_step(&p, &s, 2, &flying, dt, 0, &o); assert(p.stage == WF_SEATED);
    warfare_step(&p, &s, 2, &flying, dt, 1, &o); assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));

    /* Without a jump the wave puts riders out at its forced exit (27 of 30 s). */
    warfare_player_reset(&p); s = sample(71); s.team = 0; at_home(&s);
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    s.parent = 12; s.parent_is_transport = 1;
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_SEATED);
    warfare_reinforcement_sortie(86.9f, 60, 30, &flying);
    warfare_step(&p, &s, 2, &flying, dt, 0, &o); assert(p.stage == WF_SEATED);
    warfare_reinforcement_sortie(87.1f, 60, 30, &flying);
    warfare_step(&p, &s, 2, &flying, dt, 0, &o); assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));

    /* Jump while parked leaves at once, by the same exit as a flying jump
     * (the Pelican waits over the team's base: that is how to stay home).
     * After landing, this life is never boarded again; the next one is. */
    warfare_player_reset(&p); s = sample(72); s.team = 1; at_home(&s);
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    s.parent = 12; s.parent_is_transport = 1;
    for (int k = 0; k < 3; k++) s.position[k] = warfare_routes[1].start[k];  /* seated, parked aloft */
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_SEATED);
    warfare_step(&p, &s, 2, &parked, dt, 1, &o);
    assert(p.stage == WF_EXITING && (o.flags & WF_EXIT) && !(o.flags & WF_HOME) && p.protected_fall);
    s.parent = WARFARE_NONE; s.parent_is_transport = 0;            /* the host detached */
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    assert(p.stage == WF_FALLING && (o.flags & WF_PROTECT) && (o.flags & WF_WAKE));
    p.stage = WF_LANDED; p.protected_fall = 0; at_home(&s);         /* landed at base */
    for (int n = 0; n < 120; n++) { warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_LANDED && !(o.flags & WF_BOARD)); }
    /* The next life boards again. */
    s.unit = 73; warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_BOARDING);

    /* A boarding the host never completes (no seat, a full cabin) fails
     * quietly in combat: no teleport, and only the next wave tries again. */
    warfare_player_reset(&p); s = sample(76); at_home(&s);
    warfare_reinforcement_sortie(31, 60, 30, &parked);
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_BOARDING && p.sortie == 1);
    for (int n = 0; n < 400 && p.stage == WF_BOARDING; n++) warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    assert(p.stage == WF_GROUND && !(o.flags & (WF_HOME | WF_EXIT)) && (o.flags & WF_UNPROTECT) && p.next_sortie == 2);
    for (int n = 0; n < 120; n++) { warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_GROUND && !(o.flags & WF_BOARD)); }
    warfare_reinforcement_sortie(95, 60, 30, &parked);             /* parked for wave 2 */
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_BOARDING && p.sortie == 2);

    /* A client that loses the race with its host's boarding still rides. */
    warfare_player_reset(&p); s = sample(77); at_home(&s);
    warfare_reinforcement_sortie(40, 60, 30, &parked); parked.boarding = 0; /* not yet seen parked here */
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_WAITING); /* cannot board yet: waits */
    s.parent = 14; s.parent_is_transport = 1;
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    assert(p.stage == WF_SEATED && p.sortie == 1 && (o.flags & WF_PROTECT) && (o.flags & WF_UNSHIELD));
    warfare_reinforcement_sortie(62, 60, 30, &flying);
    warfare_step(&p, &s, 2, &flying, dt, 1, &o); assert(p.stage == WF_EXITING);
    warfare_reinforcement_sortie(20, 60, 30, &parked);

    /* A spawn during a flight waits at home until the Pelican parks again. */
    warfare_player_reset(&p); s = sample(74); at_home(&s);
    warfare_reinforcement_sortie(70, 60, 30, &flying);
    warfare_step(&p, &s, 2, &flying, dt, 0, &o); assert(p.stage == WF_WAITING && !(o.flags & WF_BOARD));

    /* An insertion rider still seated when combat starts leaves, even though
     * a reinforcement Pelican is parked: it is not the flight they boarded. */
    warfare_player_reset(&p); s = sample(75); at_home(&s);
    warfare_sortie ins = insertion(1, 10, 60);
    warfare_step(&p, &s, 1, &ins, dt, 0, &o);
    s.parent = 12; s.parent_is_transport = 1;
    warfare_step(&p, &s, 1, &ins, dt, 0, &o); assert(p.stage == WF_SEATED && p.sortie == 0);
    warfare_reinforcement_sortie(0.5f, 60, 30, &parked);
    warfare_step(&p, &s, 2, &parked, dt, 0, &o); assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));
}
static void test_waves(void) {
    /* Due: once per crossing, never before the first, a skipped second still fires. */
    assert(!warfare_wave_due(-1, 0) && !warfare_wave_due(10, 44));
    assert(warfare_wave_due(44, 45) && !warfare_wave_due(45, 46));
    assert(warfare_wave_due(-1, 60)); /* a director that starts late fires the wave it missed, once */
    assert(!warfare_wave_due(60, 134) && warfare_wave_due(134, 135) && warfare_wave_due(130, 140));
    assert(!warfare_wave_due(140, -1));
    assert(warfare_wave_index(44) == 0 && warfare_wave_index(45) == 1 && warfare_wave_index(225) == 3);
    /* Target: fewest live first; owned before neutral on a tie; turns among equals. */
    int live[3] = {2, 0, 0}, freeq[3] = {4, 4, 4}, owner[3] = {0, 0, 0};
    assert(warfare_wave_target(live, freeq, owner, -1) == 1);
    assert(warfare_wave_target(live, freeq, owner, 1) == 2);
    owner[1] = 2;
    assert(warfare_wave_target(live, freeq, owner, 1) == 1);
    freeq[1] = 0;
    assert(warfare_wave_target(live, freeq, owner, 1) == 2);
    int none[3] = {0, 0, 0};
    assert(warfare_wave_target(live, none, owner, 0) == -1);
    int even[3] = {1, 1, 1}, all[3] = {4, 4, 4}, neutral[3] = {0, 0, 0};
    assert(warfare_wave_target(even, all, neutral, 0) == 1 && warfare_wave_target(even, all, neutral, 2) == 0);
    /* A Covenant site is pressed last: team site, then neutral, then theirs. */
    int mixed[3] = {WARFARE_OWNER_COVENANT, 0, 1};
    assert(warfare_wave_target(even, all, mixed, 0) == 2);
    mixed[2] = WARFARE_OWNER_COVENANT;
    assert(warfare_wave_target(even, all, mixed, 1) == 1);
    /* The packed site value (the same vectors as warfare.rs's decode test). */
    int covenant = 3 + 16 * (34 + 16) + 2 * 1024 + 8192, team = 1 + 4 * 3 + 16 * (5 + 17) + 5 * 1024;
    assert(warfare_site_owner(covenant) == 3 && warfare_site_candidate(covenant) == 2 && warfare_site_covenant_present(covenant));
    assert(warfare_site_owner(team) == 1 && warfare_site_candidate(team) == 5 && !warfare_site_covenant_present(team));
    assert(warfare_site_owner(0) == 0 && warfare_site_candidate(-1) == 0 && warfare_site_owner(2) == 2);
    /* Size: the cap holds. */
    /* Harder as it goes: three waves a tier, then the last tier. */
    assert(warfare_wave_tier(1, 4) == 0 && warfare_wave_tier(3, 4) == 0 && warfare_wave_tier(4, 4) == 1);
    assert(warfare_wave_tier(9, 4) == 2 && warfare_wave_tier(10, 4) == 3 && warfare_wave_tier(40, 4) == 3);
    assert(warfare_wave_tier(5, 1) == 0 && warfare_wave_tier(0, 4) == 0 && warfare_wave_tier(3, 0) == 0);
    /* Vitality: called only for a tier the map has a script for. PWR 0.1.4
     * bakes tiers 1-3 (no wave_vitality_t0), so its first three waves skip it. */
    unsigned pwr = 1u << 1 | 1u << 2 | 1u << 3;
    assert(!warfare_wave_vitality_call(pwr, 0));
    assert(warfare_wave_vitality_call(pwr, 1) && warfare_wave_vitality_call(pwr, 2) && warfare_wave_vitality_call(pwr, 3));
    assert(!warfare_wave_vitality_call(pwr, 4) && !warfare_wave_vitality_call(pwr, WARFARE_WAVE_TIERS - 1));
    for (int t = 0; t < WARFARE_WAVE_TIERS; t++) {
        assert(!warfare_wave_vitality_call(0, t));       /* a map without any */
        assert(warfare_wave_vitality_call(~0u, t));      /* a map with every one */
        assert(warfare_wave_vitality_call(pwr, warfare_wave_tier(3 * t + 1, 4)) == (t >= 1));
    }
    assert(!warfare_wave_vitality_call(~0u, -1) && !warfare_wave_vitality_call(~0u, WARFARE_WAVE_TIERS));
    assert(warfare_wave_size(0, 16) == 16 && warfare_wave_size(WARFARE_WAVE_CAP - 2, 16) == 2);
    assert(warfare_wave_size(WARFARE_WAVE_CAP, 4) == 0 && warfare_wave_size(WARFARE_WAVE_CAP + 8, 4) == 0 && warfare_wave_size(0, 0) == 0);
    /* A piloted Spirit is home within 40 m in plan of where it came in, at any height. */
    float entry[3] = {-978.9f, -658.2f, 141.0f}, above[3] = {-978.9f, -658.2f, 176.0f};
    float near[3] = {-950.0f, -640.0f, 170.0f}, far[3] = {-900.0f, -658.2f, 141.0f};
    assert(warfare_within_xy(above, entry, 40.0f) && warfare_within_xy(near, entry, 40.0f));
    assert(!warfare_within_xy(far, entry, 40.0f));
}

static void test_paths(void) {
    warfare_path p; memset(&p, 0, sizeof p);
    p.count = 3;
    float pts[3][3] = {{0, 0, 100}, {100, 0, 100}, {100, 0, 10}};
    memcpy(p.point, pts, sizeof pts);
    float start[3] = {0, 0, 0}, pos[3] = {0, 0, 0}, v[3];
    int leg = 0, arrived = 0, steps = 0;
    for (; steps < 5000 && !arrived; steps++) {
        arrived = warfare_path_velocity(&p, 0, start, &leg, pos, 40, v);
        assert(sqrtf(warfare_dot(v, v)) <= 40.001f);
        for (int k = 0; k < 3; k++) pos[k] += v[k] * 0.1f;
    }
    assert(arrived && leg == 2 && warfare_length(pos, pts[2]) <= WARFARE_PATH_LAND);
    /* Back the other way, to the start. */
    leg = 0; arrived = 0;
    for (steps = 0; steps < 5000 && !arrived; steps++) {
        arrived = warfare_path_velocity(&p, 1, start, &leg, pos, 40, v);
        for (int k = 0; k < 3; k++) pos[k] += v[k] * 0.1f;
    }
    assert(arrived && leg == 3 && warfare_length(pos, start) <= WARFARE_PATH_LAND);
    /* No path: no motion. */
    warfare_path none; memset(&none, 0, sizeof none); leg = 0;
    assert(!warfare_path_velocity(&none, 0, start, &leg, pos, 40, v) && v[0] == 0 && v[2] == 0);
    float flat[3] = {0, 0, 0};
    assert(fabsf(warfare_path_seconds(&p, flat, 10) - (100 + 100 + 90) / 10.0f) < 0.01f);
    /* A Pelican on its way in counts as parked; one out over the field does not. */
    for (int team = 0; team < 2; team++) {
        const warfare_path *pp = &warfare_pelican_paths[team];
        if (pp->count <= 0) continue;
        float staging[3] = {pp->point[0][0], pp->point[0][1], 120};
        assert(warfare_on_pelican_path(team, staging, 40));
        assert(warfare_on_pelican_path(team, warfare_routes[team].start, 40));
        float middle[3] = {(pp->point[0][0] + pp->point[1][0]) / 2, (pp->point[0][1] + pp->point[1][1]) / 2,
                           (pp->point[0][2] + pp->point[1][2]) / 2};
        assert(warfare_on_pelican_path(team, middle, 40));
        float field[3] = {0, 0, 300};
        assert(!warfare_on_pelican_path(team, field, 40));
    }
}

/* A respawn at home while the Pelican cannot be boarded waits, shielded and
 * unarmed; every way out takes the shield off, and only boarding keeps the
 * weapon lowered (for the ride). */
static void waiting_spawn(warfare_player *p, warfare_sample *s, uint32_t unit) {
    warfare_player_reset(p); *s = sample(unit); s->team = 0; at_home(s); s->support_world = 1;
}
static void test_waiting(void) {
    const float dt = 1.0f / 60;
    warfare_player p; warfare_sample s; warfare_output o;
    warfare_sortie away; memset(&away, 0, sizeof away); away.active = 1; away.id = 1; away.duration = 30; /* out of sight */
    warfare_sortie none; memset(&none, 0, sizeof none);
    waiting_spawn(&p, &s, 80);
    warfare_step(&p, &s, 2, &away, dt, 0, &o);
    assert(p.stage == WF_WAITING && (o.flags & WF_SHIELD) && (o.flags & WF_LOWER_WEAPON));
    for (int n = 0; n < 600; n++) {
        warfare_step(&p, &s, 2, &away, dt, 0, &o);
        assert(p.stage == WF_WAITING && !(o.flags & (WF_SHIELD | WF_UNSHIELD | WF_BOARD)));
    }
    /* The Pelican parks: boarded straight from waiting. */
    warfare_sortie parked; warfare_reinforcement_sortie(50, 60, 30, &parked);
    warfare_step(&p, &s, 2, &parked, dt, 0, &o);
    assert(p.stage == WF_BOARDING && (o.flags & WF_UNSHIELD) && (o.flags & WF_BOARD)
        && !(o.flags & WF_RAISE_WEAPON) && p.weapon_lowered && !p.fresh);
    /* A shuffle is not a walk; a walk ends it, and this life never waits again. */
    waiting_spawn(&p, &s, 81);
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    s.position[0] += 1.5f; warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    s.position[0] += 1.0f; warfare_step(&p, &s, 2, &away, dt, 0, &o);
    assert(p.stage == WF_GROUND && (o.flags & WF_UNSHIELD) && (o.flags & WF_RAISE_WEAPON));
    s.position[0] -= 2.5f; warfare_step(&p, &s, 2, &away, dt, 0, &o);
    assert(p.stage == WF_GROUND && !(o.flags & WF_SHIELD));
    /* Walked off but still at home: no Pelican takes this life, this wave or
     * a later one (#492: players who moved were boarded anyway). */
    warfare_sortie due; warfare_reinforcement_sortie(50, 60, 30, &due);
    for (int n = 0; n < 120; n++) {
        warfare_step(&p, &s, 2, &due, dt, 0, &o);
        assert(p.stage == WF_GROUND && !(o.flags & WF_BOARD));
    }
    warfare_reinforcement_sortie(95, 60, 30, &due); /* parked for wave 2 */
    for (int n = 0; n < 120; n++) {
        warfare_step(&p, &s, 2, &due, dt, 0, &o);
        assert(p.stage == WF_GROUND && !(o.flags & WF_BOARD));
    }
    /* The next life is boarded again. */
    s.unit = 90; warfare_step(&p, &s, 2, &due, dt, 0, &o);
    assert(p.stage == WF_BOARDING && (o.flags & WF_BOARD) && !p.declined);
    /* A vehicle ends it, and back on foot at home the Pelican still leaves it. */
    waiting_spawn(&p, &s, 82);
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    s.parent = 99; warfare_step(&p, &s, 2, &away, dt, 0, &o);
    assert(p.stage == WF_GROUND && (o.flags & WF_UNSHIELD) && p.declined);
    s.parent = WARFARE_NONE;
    warfare_reinforcement_sortie(50, 60, 30, &due);
    for (int n = 0; n < 60; n++) {
        warfare_step(&p, &s, 2, &due, dt, 0, &o);
        assert(p.stage == WF_GROUND && !(o.flags & WF_BOARD));
    }
    /* So does the cap, if the Pelican never comes; but nobody chose to leave,
     * so when it does park it boards the body that stood there. */
    waiting_spawn(&p, &s, 83);
    warfare_step(&p, &s, 2, &away, dt, 0, &o);
    int ended = 0;
    for (int n = 0; n < (int)(WARFARE_WAIT_MAX_SECONDS * 60) + 2; n++) {
        warfare_step(&p, &s, 2, &away, dt, 0, &o);
        if (o.flags & WF_UNSHIELD) ended = 1;
    }
    assert(ended && p.stage == WF_GROUND && !p.declined);
    warfare_step(&p, &s, 2, &due, dt, 0, &o);
    assert(p.stage == WF_BOARDING && (o.flags & WF_BOARD));
    /* The match ending, or a new warmup. */
    waiting_spawn(&p, &s, 84);
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    warfare_step(&p, &s, 3, &away, dt, 0, &o); assert(o.flags & WF_UNSHIELD);
    waiting_spawn(&p, &s, 85);
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    warfare_step(&p, &s, 0, &none, dt, 0, &o); assert((o.flags & WF_UNSHIELD) && p.stage == WF_GROUND);
    /* A client that finds itself seated (its host boarded it first). */
    waiting_spawn(&p, &s, 86);
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING);
    s.parent = 12; s.parent_is_transport = 1;
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_SEATED && (o.flags & WF_UNSHIELD));
    /* No waves on the map: no wait. A base floor is a placed structure that
     * never reports world support, so a spawn there waits all the same. */
    waiting_spawn(&p, &s, 87);
    warfare_step(&p, &s, 2, &none, dt, 0, &o); assert(p.stage == WF_GROUND && !(o.flags & WF_SHIELD));
    waiting_spawn(&p, &s, 88); s.support_world = 0;
    warfare_step(&p, &s, 2, &away, dt, 0, &o); assert(p.stage == WF_WAITING && (o.flags & WF_SHIELD));
    printf("waiting: shield on a fresh home spawn, off by boarding, walking, vehicle, cap, match end, warmup, client seat; "
           "walking or driving off declines every later Pelican, the cap does not\n");
}

/* The host never sees a joiner's parachute pull (only the cabin jump is
 * relayed), so its copy of the descent stays in freefall: a splat must be
 * judged from the body's own sampled sink, or every joiner dies on landing. */
static void test_remote_landing(void) {
    warfare_player p; warfare_sample s; warfare_output o;
    for (int pulled = 0; pulled <= 1; pulled++) {
        warfare_player_reset(&p); s = sample(90); s.remote = 1; s.local_user = -1;
        p.unit = s.unit; p.stage = WF_FALLING; p.protected_fall = 1; p.saw_insertion = 1; p.departure_z = 550;
        s.position[2] = 400;
        for (int n = 0; n < 180; n++) {
            s.velocity[2] = pulled ? -16.0f : -54.0f;
            step(&p, &s, 1, 10, 0, &o);
            assert(p.stage == WF_FALLING); /* the host's copy never opens */
        }
        s.support_world = 1; memset(s.velocity, 0, sizeof s.velocity);
        step(&p, &s, 1, 13, 0, &o);
        assert(pulled ? !(o.flags & WF_SPLAT) : (o.flags & WF_SPLAT) != 0);
    }
    printf("remote landing: a joiner under canopy lands on the host; one in freefall splats\n");
}

/* A joiner's pull relayed to the host (#490). The host's samples of a remote
 * body can come in bursts: still for several ticks, then the whole gap in one
 * tick, so the last airborne sample can read far faster than the canopy.
 * With the pull relayed the host's copy is under canopy and lands them;
 * without it that one sample is a splat (a guard: the two-PC runs died of a
 * ballistic body instead, test_hold). A pull just before the ground is still
 * fatal. */
static void test_relayed_canopy(void) {
    warfare_player p; warfare_sample s; warfare_output o;
    for (int relayed = 0; relayed <= 1; relayed++) {
        warfare_player_reset(&p); s = sample(91); s.remote = 1; s.local_user = -1;
        p.unit = s.unit; p.stage = WF_FALLING; p.protected_fall = 1; p.saw_insertion = 1; p.departure_z = 550;
        s.position[2] = 450;
        for (int n = 0; n < 120; n++) { s.velocity[2] = -54; step(&p, &s, 1, 10, 0, &o); }
        step(&p, &s, 1, 10, relayed, &o); /* the relayed pull, a press while falling */
        assert(p.stage == (relayed ? WF_CANOPY : WF_FALLING));
        for (int n = 0; n < 600; n++) {
            s.velocity[2] = n % 12 == 11 ? -16.0f * 12 : 0; /* 16 m/s, one update in 12 ticks */
            step(&p, &s, 1, 10, 0, &o);
        }
        assert(p.stage == (relayed ? WF_CANOPY : WF_FALLING) && p.fall_sink > 150);
        s.support_world = 1; memset(s.velocity, 0, sizeof s.velocity);
        step(&p, &s, 1, 13, 0, &o);
        assert(relayed ? !(o.flags & WF_SPLAT) : (o.flags & WF_SPLAT) != 0);
        for (int n = 0; n < 30 && p.stage != WF_LANDED; n++) {
            step(&p, &s, 1, 13, 0, &o);
            assert(!(o.flags & WF_SPLAT));
        }
        assert(p.stage == WF_LANDED && !p.protected_fall);
    }
    /* Pulled 0.4 s from the ground after a long freefall: the canopy has not
     * slowed the controller below the limit, nor the body. */
    warfare_player_reset(&p); s = sample(92); s.remote = 1; s.local_user = -1;
    p.unit = s.unit; p.stage = WF_FALLING; p.protected_fall = 1; p.saw_insertion = 1; p.departure_z = 550;
    s.position[2] = 450;
    for (int n = 0; n < 600; n++) { s.velocity[2] = -54; step(&p, &s, 1, 10, 0, &o); }
    step(&p, &s, 1, 10, 1, &o); assert(p.stage == WF_CANOPY);
    for (int n = 0; n < 23; n++) step(&p, &s, 1, 10, 0, &o);
    assert(warfare_landing_sink(&p) > WARFARE_SPLAT_SINK);
    s.support_world = 1; memset(s.velocity, 0, sizeof s.velocity);
    step(&p, &s, 1, 13, 0, &o);
    assert(p.stage == WF_LANDED && (o.flags & WF_SPLAT));
    /* Under canopy the gentler of the two decides, both ways round. */
    warfare_player_reset(&p); p.stage = WF_CANOPY; p.air_initialized = 1;
    p.fall_sink = 60; p.air_velocity[2] = -16; assert(warfare_landing_sink(&p) == 16);
    p.fall_sink = 12; assert(warfare_landing_sink(&p) == 12);
    p.stage = WF_FALLING; p.fall_sink = 60; assert(warfare_landing_sink(&p) == 60);
    /* What the host does with the relayed presses. */
    assert(warfare_remote_pull(WF_FALLING, 7, 7) == WF_PULL_TAKE);
    assert(warfare_remote_pull(WF_EXITING, 7, 7) == WF_PULL_TAKE);
    assert(warfare_remote_pull(WF_SEATED, 7, 7) == WF_PULL_HOLD); /* ahead of the host's own exit */
    assert(warfare_remote_pull(WF_FALLING, 7, 8) == WF_PULL_DROP); /* another body: a respawn */
    assert(warfare_remote_pull(WF_FALLING, WARFARE_NONE, WARFARE_NONE) == WF_PULL_DROP);
    int over[] = {WF_GROUND, WF_BOARDING, WF_CANOPY, WF_LANDED, WF_FAILED, WF_WAITING};
    for (int k = 0; k < (int)(sizeof over / sizeof *over); k++) assert(warfare_remote_pull(over[k], 7, 7) == WF_PULL_DROP);
    assert(warfare_remote_jump_counts(WF_SEATED));
    assert(!warfare_remote_jump_counts(WF_EXITING) && !warfare_remote_jump_counts(WF_FALLING)
           && !warfare_remote_jump_counts(WF_CANOPY));
    printf("relayed canopy: a joiner's pull lands them through bursty samples, a pull 0.4s out still splats, "
           "a pull waits for the host's exit and never outlives its body\n");
}

/* The host's copy of a joiner's descent, as heights (descent seconds, metres)
 * joined linearly. The host sees a new height every `burst` ticks at 60 Hz
 * and steps its copy as the runtime does, its velocity samples the height
 * change per tick (a burst can read implausibly fast, and the step rejects
 * it). The joiner's pull reaches it at `open_at` (negative: never). Returns the second the host first held the descent (-1: never);
 * *steady is cleared if a held descent ever went a tick without WF_HOLD. */
typedef struct { float t, z; } height_point;
static float height_at(const height_point *pts, int n, float t) {
    if (t <= pts[0].t) return pts[0].z;
    for (int k = 1; k < n; k++)
        if (t <= pts[k].t) return pts[k-1].z + (pts[k].z - pts[k-1].z) * (t - pts[k-1].t) / (pts[k].t - pts[k-1].t);
    return pts[n-1].z;
}
static float hold_trace(warfare_player *p, const height_point *pts, int n, int burst, float open_at,
                        int remote, int *steady) {
    const float dt = 1.0f / 60.0f;
    warfare_sample s = sample(93); warfare_output o;
    s.remote = remote; s.local_user = remote ? -1 : 0; s.position[2] = pts[0].z;
    p->unit = s.unit; p->stage = WF_EXITING; p->protected_fall = 1; p->saw_insertion = 1;
    step(p, &s, 1, 10, 0, &o); assert(p->stage == WF_FALLING && !p->hold);
    float first = -1, seen = pts[0].z;
    int pending = 0;
    *steady = 1;
    for (int k = 1; k * dt <= pts[n-1].t; k++) {
        float t = k * dt;
        float z = k % burst == 0 ? height_at(pts, n, t) : seen;
        s.velocity[2] = (z - seen) / dt; s.position[2] = z; seen = z;
        /* As the runtime does, the pull waits for a sample the step takes. */
        pending |= open_at >= 0 && k == (int)ceilf(open_at / dt);
        int usable = warfare_finite_sample(&s);
        step(p, &s, 1, 10, usable && pending, &o);
        if (usable) pending = 0;
        assert(p->stage == WF_FALLING || p->stage == WF_CANOPY);
        if (o.flags & WF_HOLD) { if (first < 0) first = t; }
        else if (first >= 0 && o.flags) *steady = 0; /* no flags: a sample rejected as implausible */
        assert(!(o.flags & WF_HOLD) || (o.flags & WF_VELOCITY));
    }
    return first;
}

/* The host flies a joiner's descent once its copy falls away (#490). The
 * traces are the host's copy of the joiner on two PCs, 2026-11-29: with 200
 * ms and 250 ms bursts it fell ballistically from the exit; with a steady
 * 200 ms the joiner's canopy flew it, and the host must never touch that. */
static void test_hold(void) {
    warfare_player p; int steady;
    /* Bursts: exit 551 m, joiner's pull 2.8 s, relayed at 3.0 s. */
    static const height_point ballistic[] = {
        {0, 551}, {2.2f, 530.5f}, {3.3f, 495.7f}, {4.5f, 447.7f}, {5.7f, 350.5f}, {6.9f, 270.9f}, {8.1f, 177.1f}};
    int nb = (int)(sizeof ballistic / sizeof *ballistic);
    for (int burst = 1; burst <= 15; burst += 14) {
        warfare_player_reset(&p);
        float held = hold_trace(&p, ballistic, nb, burst, 3.0f, 1, &steady);
        assert(held > 4.0f && held < 6.5f && steady && p.stage == WF_CANOPY);
        /* The next exit is a new descent. */
        float again = hold_trace(&p, (const height_point[]){{0, 551}, {1.0f, 545}}, 2, 1, -1, 1, &steady);
        assert(again < 0 && !p.hold);
        /* A local player's copy is its own and never held. */
        warfare_player_reset(&p);
        assert(hold_trace(&p, ballistic, nb, burst, 3.0f, 0, &steady) < 0);
    }
    /* Steady 200 ms: the joiner's canopy, pulled 1.1 s out, opened on the host
     * 0.2 s later, then 16.75 m/s to the ground; and the same with the host's
     * updates in 250, 300 and 500 ms bursts. */
    static const height_point glide[] = {
        {0, 551.5f}, {1.9f, 526.45f}, {2.9f, 508.45f}, {3.9f, 491.3f}, {4.9f, 474.5f}, {26.6f, 111}};
    int ng = (int)(sizeof glide / sizeof *glide);
    int bursts[] = {1, 15, 18, 30};
    for (int k = 0; k < 4; k++) {
        warfare_player_reset(&p);
        assert(hold_trace(&p, glide, ng, bursts[k], 1.3f, 1, &steady) < 0 && p.stage == WF_CANOPY);
    }
    /* The joiner's own controller, pulled after 5 s of freefall, decelerates
     * before the host hears of it (0.5 s later): never held. */
    warfare_player own; warfare_player_reset(&own);
    warfare_sample s = sample(94); warfare_output o;
    own.unit = s.unit; own.stage = WF_EXITING; own.protected_fall = 1; own.saw_insertion = 1; s.position[2] = 551;
    height_point flown[200]; int nf = 0; float z = 551;
    for (int k = 0; k <= 60 * 20 && nf < 200; k++) {
        step(&own, &s, 1, 10, k == 300, &o);
        if (o.flags & WF_VELOCITY) z += o.velocity[2] / 60.0f;
        s.position[2] = z;
        if (k % 6 == 0) { flown[nf].t = k / 60.0f; flown[nf].z = z; nf++; }
    }
    assert(own.stage == WF_CANOPY && nf >= 150);
    for (int k = 0; k < 4; k++) {
        warfare_player_reset(&p);
        assert(hold_trace(&p, flown, nf, bursts[k], 5.5f, 1, &steady) < 0);
    }
    /* The same holding forward all the way (freefall 63 m/s, canopy 18.5, the
     * fastest a joiner flies), pulled after 10 s of freefall: never held. */
    warfare_player_reset(&own); s = sample(95);
    own.unit = s.unit; own.stage = WF_EXITING; own.protected_fall = 1; own.saw_insertion = 1;
    s.position[2] = 640; s.forward_input = 1; nf = 0; z = 640;
    for (int k = 0; k <= 60 * 20 && nf < 200; k++) {
        step(&own, &s, 1, 10, k == 600, &o);
        if (o.flags & WF_VELOCITY) z += o.velocity[2] / 60.0f;
        s.position[2] = z;
        if (k % 6 == 0) { flown[nf].t = k / 60.0f; flown[nf].z = z; nf++; }
    }
    assert(own.stage == WF_CANOPY && nf >= 150);
    for (int k = 0; k < 4; k++) {
        warfare_player_reset(&p);
        assert(hold_trace(&p, flown, nf, bursts[k], 10.5f, 1, &steady) < 0);
    }
    /* No pull at all and a ballistic copy: held in freefall, and still a
     * freefall (the hold flies the host's model, it opens nothing). */
    warfare_player_reset(&p);
    assert(hold_trace(&p, ballistic, nb, 1, -1, 1, &steady) > 0 && p.stage == WF_FALLING);
    printf("hold: a ballistic host copy is held to the ground from %s; a joiner's own canopy, bursty or late, never is; "
           "locals never are\n", "the second after the canopy");
}

/* Warmup spreads players over the neutral base: one spot per player slot,
 * found in the scenario by position, never part of the map guard. */
static void test_warmup_spots(void) {
    assert(WARFARE_WARMUP_SPOTS == WARFARE_PLAYERS); /* PWR bakes one per player */
    unsigned all = 0;
    for (int spot = 0; spot < WARFARE_WARMUP_SPOTS; spot++) {
        assert(warfare_warmup_flag(warfare_warmup_spots[spot]) == 1u << spot);
        assert(warfare_layout_flag(warfare_warmup_spots[spot]) == 0); /* not a guarded marker */
        float stale[3]; memcpy(stale, warfare_warmup_spots[spot], sizeof stale); stale[2] += 0.1f;
        assert(warfare_warmup_flag(stale) == 0);
        for (int other = 0; other < spot; other++) {
            float dx = warfare_warmup_spots[spot][0] - warfare_warmup_spots[other][0];
            float dy = warfare_warmup_spots[spot][1] - warfare_warmup_spots[other][1];
            assert(dx * dx + dy * dy >= 4.0f); /* two bipeds never share a spot */
        }
        all |= warfare_warmup_flag(warfare_warmup_spots[spot]);
    }
    for (int marker = 0; marker < WARFARE_LAYOUT_MARKERS; marker++)
        assert(warfare_warmup_flag(warfare_layout_markers[marker]) == 0);
    assert(warfare_warmup_spot_count(all) == WARFARE_WARMUP_SPOTS);
    /* A map baked before the spots: none found, everyone on pwr_warmup. */
    assert(warfare_warmup_spot_count(0) == 0);
    for (int slot = 0; slot < WARFARE_PLAYERS; slot++) assert(warfare_warmup_spot(slot, 0) == -1);
    /* A gap ends the run: pwr_warmup_7 is not used without pwr_warmup_6. */
    assert(warfare_warmup_spot_count(0x1fu | 1u << 6) == 5);
    assert(warfare_warmup_spot(7, 5) == 2);
    /* Every slot its own spot when the map has them all. */
    unsigned used = 0;
    for (int slot = 0; slot < WARFARE_PLAYERS; slot++) {
        int spot = warfare_warmup_spot(slot, WARFARE_WARMUP_SPOTS);
        assert(spot >= 0 && spot < WARFARE_WARMUP_SPOTS && !(used & 1u << spot));
        used |= 1u << spot;
    }
    assert(warfare_warmup_spot(-1, WARFARE_WARMUP_SPOTS) == -1);
    assert(warfare_warmup_spot(WARFARE_PLAYERS, WARFARE_WARMUP_SPOTS) == -1);
    printf("warmup: %d spots, one per slot, old map falls back to pwr_warmup, outside the guard\n",
           WARFARE_WARMUP_SPOTS);
}

int main(void) {
    test_warmup_spots();
    test_paths();
    test_waiting();
    test_remote_landing();
    test_relayed_canopy();
    test_hold();
    test_waves();
    test_remote_rider();
    test_reinforcements();
    test_flight_controls();
    test_owned_inventory();
    test_routes(); test_nonflat_drop(); test_high_altitude_late_exit();
    test_world_support(); test_ejection_bounds(); test_carrier_deck_and_airborne_pause();
    warfare_sample sparse[WARFARE_PLAYERS]; memset(sparse, 0, sizeof sparse);
    sparse[2].present = 1; sparse[2].team = -1; /* present, no living unit */
    sparse[7].present = 1; sparse[7].valid = 1;
    assert(warfare_hs_rank(sparse, 2) == 0 && warfare_hs_rank(sparse, 7) == 1);
    assert(warfare_hs_rank(sparse, 0) == -1 && warfare_hs_rank(sparse, 16) == -1);
    sparse[2].present = 0; assert(warfare_hs_rank(sparse, 7) == 0);
    uint16_t admission[WARFARE_PLAYERS]; int seats[WARFARE_PLAYERS];
    sparse[2].present = 1; sparse[2].team = 0; sparse[2].participant_salt = 55;
    sparse[7].team = 0; sparse[7].participant_salt = 66;
    warfare_lock_roster(sparse, admission, seats);
    assert(seats[2] == 0 && seats[7] == 1 && admission[7] == 66);
    sparse[2].present = 0;
    assert(warfare_hs_rank(sparse, 7) == 0 && seats[7] == 1); /* HS rank changes; reservation cannot */
    warfare_player p; warfare_output o; warfare_sample s = sample(0x12340001);
    warfare_player_reset(&p);
    step(&p, &s, 0, 0, 0, &o); assert(o.flags & WF_WARMUP);
    step(&p, &s, 0, 1, 0, &o); assert(o.flags == 0);
    step(&p, &s, 1, 0, 0, &o); assert((o.flags & (WF_BOARD | WF_PROTECT)) == (WF_BOARD | WF_PROTECT));
    s.parent = 0x12340005; s.parent_is_transport = 1;
    step(&p, &s, 1, 1, 1, &o); assert(p.stage == WF_SEATED && !(o.flags & WF_EXIT));
    step(&p, &s, 1, 4, 1, &o); assert(p.stage == WF_EXITING && (o.flags & WF_EXIT));
    s.parent = WARFARE_NONE;
    step(&p, &s, 1, 4.1f, 0, &o); assert(p.stage == WF_FALLING
        && (o.flags & (WF_PROTECT | WF_VELOCITY)) == (WF_PROTECT | WF_VELOCITY));
    assert(p.weapon_lowered && (o.flags & WF_LOWER_WEAPON));
    s.position[2] = 140; s.velocity[0] = 20; s.velocity[2] = -25;
    for (int n = 0; n < 125; n++) {
        step(&p, &s, 1, 6.2f, n == 0, &o); /* pulled: the chute never opens itself */
        assert(!(o.flags & (WF_LOWER_WEAPON | WF_RAISE_WEAPON)));
    }
    assert(p.stage == WF_CANOPY && o.velocity[2] < -15 && o.velocity[2] > -17 && o.velocity[0] > 15);
    s.velocity[0] = 0; s.velocity[2] = -0.2f;
    step(&p, &s, 1, 7, 0, &o); assert(o.flags & WF_VELOCITY); /* airborne apex still under flight control */
    s.support_world = 1;
    int raises = 0;
    for (int n = 0; n < 20; n++) {
        step(&p, &s, 2, 0.2f, 0, &o);
        raises += !!(o.flags & WF_RAISE_WEAPON);
    }
    assert(p.stage == WF_LANDED && !p.protected_fall && !p.weapon_lowered && raises == 1);
    step(&p, &s, 2, 2, 1, &o); assert(o.flags == 0);
    /* Respawn uses a new salted unit handle; it must not reinsert or retain
     * fall immunity. Late arrivals during active play have the same rule. */
    s.unit = 0x12350001; step(&p, &s, 2, 10, 1, &o);
    assert(p.stage == WF_GROUND && o.flags == 0 && !p.protected_fall);
    /* No successful boarding: release protection and return to a real base. */
    warfare_player_reset(&p); s = sample(0x12340001);
    for (int n = 0; n < 310; n++) step(&p, &s, 1, (float)n / 60, 0, &o);
    assert(p.stage == WF_FAILED && !p.protected_fall);
    step(&p, &s, 2, 0, 0, &o); assert(o.flags == 0);
    /* Non-owned state, malformed physics and huge catch-up steps never write. */
    warfare_player_reset(&p); s.local_user = -1;
    step(&p, &s, 1, 0, 1, &o); assert(o.flags == 0 && p.unit == WARFARE_NONE);
    s.local_user = 0; s.position[0] = NAN;
    step(&p, &s, 1, 0, 1, &o); assert(o.flags == 0);
    s.position[0] = 0; step_for(&p, &s, 1, 0, WARFARE_INSERTION_SECONDS, 1, 1, &o); assert(o.flags == 0);
    /* Ending during boarding cannot strand a passenger or leave fall immunity. */
    step(&p, &s, 1, 0, 0, &o); s.parent = 12; s.parent_is_transport = 1;
    step(&p, &s, 1, 1, 0, &o);
    step(&p, &s, 3, 0, 0, &o);
    assert((o.flags & (WF_UNPROTECT | WF_EXIT | WF_HOME)) == (WF_UNPROTECT | WF_EXIT | WF_HOME));
    /* At an apex, zero velocity without meaningful descent is not landing. */
    warfare_player_reset(&p); s = sample(42); p.unit = 42; p.stage = WF_CANOPY;
    p.departure_z = 150; p.protected_fall = 1; p.saw_insertion = 1;
    for (int n = 0; n < 120; n++) step(&p, &s, 2, 1, 0, &o);
    assert(p.stage == WF_CANOPY && p.protected_fall);
    puts("warfare: layout, flight, ownership, cabin clearance, native world support, airborne pause, slopes and lifecycle tests passed");
    return 0;
}
