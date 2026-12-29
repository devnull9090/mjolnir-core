/* Spatial simulation-tick runtime for MJOLNIRLevelLoader, exposed through
 * lua_channel.h (zero temp files, zero UE4SS reflection). Included after
 * lifts_runtime.h and roster_runtime.h so sim_tls_block, install_main_tick,
 * find_hs_evaluate, hs_evaluate, lifts_find_setter, lift_biped, lift_editing,
 * lift_unit_frame, lift_set_velocity and lc_* are in scope. */
#include "spatial_core.h"

#define SPATIAL_STALE_MS 1500

static SRWLOCK spatial_lock = SRWLOCK_INIT;
static spatial_world spatial_staged, spatial_live, spatial_scratch;
static spatial_state spatial_st;
static char spatial_text_buf[1 << 20];

static volatile LONG spatial_pending;
static volatile LONG spatial_clear_req;
static int spatial_staged_host;
static int spatial_live_host;
static int spatial_on;
static int spatial_faulted;
static int spatial_last_sim_tick = -1;
static unsigned long long spatial_instance;
static unsigned long long spatial_last_at;
static int spatial_flight_faulted;
static unsigned spatial_flight_logged;

/* Reads simulation state and roster without holding spatial_lock. Returns 1 on
   a new active simulation tick, 0 if idle/paused/duplicate, -1 on SEH fault. */
static int spatial_sample_tick(unsigned long long *inst_out, int *tick_out, int *rate_out, roster_snapshot *snap_out,
                               int *faulted_flag) {
    __try {
        unsigned char *tls = sim_tls_block();
        unsigned char *g = tls ? *(unsigned char **)(tls + 0x60) : NULL;
        if (!g || g[0] || !g[1]) return 0;
        *inst_out = *(unsigned long long *)(g + 0x18);
        unsigned char *time = *(unsigned char **)(tls + 0x98);
        if (!time) return 0;
        int tick = *(int *)(time + 0x0c);
        int rate = *(int16_t *)(time + 6);
        if (rate < 10 || rate > 240) return 0;
        if (!roster_read(*(unsigned char **)(tls + 0x30), *(unsigned char **)(tls + 0x118),
                         *(unsigned char **)(tls + 0x20), tick, snap_out))
            return 0;
        *tick_out = tick;
        *rate_out = rate;
        return 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *faulted_flag = (int)GetExceptionCode();
        return -1;
    }
}

/* Executes host unit_kill script lines and local soft-ceiling velocity clamps
   outside spatial_lock inside their own SEH handler. */
static void spatial_apply_actions(const spatial_actions *actions) {
    if (actions->kill_mask) {
        if (find_hs_evaluate("spatial kills disabled")) {
            for (int i = 0; i < ROSTER_SEATS; i++) {
                if (!(actions->kill_mask & (1u << (unsigned)i))) continue;
                char line[SCRIPT_LINE];
                snprintf(line, sizeof line, "(unit_kill (player_get %d))", i);
                int value = -1, type = 0;
                __try {
                    hs_evaluate(0, "mjolnir_lobby", line, 1, 0, &value, &type);
                    fireteam_log("spatial: killed player %d", i);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    fireteam_log("spatial: unit_kill faulted (%08lx)", GetExceptionCode());
                }
            }
        }
    }

    if (actions->push_mask && lift_set_velocity) {
        __try {
            unsigned char *tls = sim_tls_block();
            unsigned char *users = tls ? *(unsigned char **)(tls + 0x118) : NULL;
            if (!tls || !users) return;
            for (int i = 0; i < ROSTER_SEATS; i++) {
                if (!(actions->push_mask & (1u << (unsigned)i))) continue;
                unsigned char *player = fd_player_slot(*(unsigned char **)(tls + 0x30), (unsigned)i, LIFT_PLAYERS);
                unsigned short salt = player ? *(uint16_t *)player : 0;
                int user = salt ? *(int32_t *)(users + 0x34 + (size_t)i * 4) : -1;
                if (user < 0 || user >= 4 || lift_editing(tls, i)) continue;
                uint32_t handle = *(uint32_t *)(player + 0x28);
                unsigned char *unit = lift_biped(tls, handle);
                if (!unit || *(uint32_t *)(unit + 0x14) != UINT32_MAX) continue;
                const float *forward = (const float *)(unit + 0x50);
                const float *up = (const float *)(unit + 0x5c);
                const float *vel = (const float *)(unit + 0x68);
                if (!lift_vector_ok(forward, 1.5f) || !lift_vector_ok(up, 1.5f) || !lift_vector_ok(vel, 1000.0f))
                    continue;
                float n_sim[3] = {actions->push_normal[i][0], -actions->push_normal[i][1], actions->push_normal[i][2]};
                float nlen = sqrtf(lift_dot(n_sim, n_sim));
                if (nlen < 1e-4f) continue;
                n_sim[0] /= nlen;
                n_sim[1] /= nlen;
                n_sim[2] /= nlen;
                float v_sim[3] = {vel[0], vel[1], vel[2]};
                float vn = lift_dot(v_sim, n_sim);
                float target_vn = (actions->push_pen[i] / ROSTER_WU_CM) * 15.0f;
                if (target_vn > 2.5f) target_vn = 2.5f;
                if (target_vn < 0.25f) target_vn = 0.25f;
                if (vn < target_vn) {
                    float dv = target_vn - vn;
                    v_sim[0] += n_sim[0] * dv;
                    v_sim[1] += n_sim[1] * dv;
                    v_sim[2] += n_sim[2] * dv;
                    float local[3];
                    lift_unit_frame(v_sim, forward, up, local);
                    if (lift_vector_ok(local, 1000.0f)) {
                        lift_set_velocity(handle, local[0], local[1], local[2]);
                    }
                }
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("spatial: soft_ceiling push faulted (%08lx)", GetExceptionCode());
        }
    }
}

/* A Banshee has one seat. Reuse the tactical map's checked tag and
   health lookup without starting a game mode or scanning for vehicles.
   Only a local pilot's direct parent can receive a velocity. */
static void spatial_apply_flight(const spatial_flight *limits, const roster_snapshot *snap, float dt) {
    if (!lift_set_velocity || spatial_flight_faulted) return;
    __try {
        unsigned char *tls = sim_tls_block();
        if (!tls) return;
        for (int i = 0; i < snap->count; i++) {
            const roster_seat *s = &snap->seats[i];
            if (!(s->flags & ROSTER_LOCAL) || !(s->flags & ROSTER_SEATED) || !(s->flags & ROSTER_ALIVE)) continue;
            wmap_object vehicle;
            if (!warfare_tactical_lookup(tls, s->placed_by, &vehicle)) continue;
            int aircraft = vehicle.kind == WM_BANSHEE && vehicle.alive && vehicle.parent == WMAP_NONE;
            float velocity[3], local[3];
            if (!spatial_flight_velocity(limits, s, aircraft, dt, velocity)) continue;
            unsigned char *pilot = lift_biped(tls, s->unit);
            if (!pilot || roster_u32(pilot + 0x14) != s->placed_by || lift_editing(tls, s->index)) continue;
            unsigned char *body = fd_object(tls, s->placed_by);
            if (!body) continue;
            const float *forward = (const float *)(body + 0x50), *up = (const float *)(body + 0x5c);
            if (!lift_vector_ok(forward, 1.5f) || !lift_vector_ok(up, 1.5f)) continue;
            lift_unit_frame(velocity, forward, up, local);
            if (!lift_vector_ok(local, 1000.0f)) continue;
            lift_set_velocity(s->placed_by, local[0], local[1], local[2]);
            unsigned mask = 1u << (unsigned)s->index;
            if (!(spatial_flight_logged & mask)) {
                spatial_flight_logged |= mask;
                fireteam_log("spatial: applied aircraft limits to player %d at tick %d", s->index, snap->tick);
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        spatial_flight_faulted = 1;
        fireteam_log("spatial: aircraft limits faulted (%08lx), off until next world", GetExceptionCode());
    }
}

static void spatial_tick(void) {
    if (!spatial_on && !spatial_pending && !spatial_clear_req) return;

    if (spatial_clear_req || spatial_pending) {
        AcquireSRWLockExclusive(&spatial_lock);
        if (spatial_clear_req) {
            memset(&spatial_live, 0, sizeof spatial_live);
            memset(&spatial_staged, 0, sizeof spatial_staged);
            spatial_state_init(&spatial_live, &spatial_st);
            spatial_on = 0;
            spatial_faulted = 0;
            spatial_last_sim_tick = -1;
            spatial_last_at = 0;
            InterlockedExchange(&spatial_clear_req, 0);
            InterlockedExchange(&spatial_pending, 0);
        } else if (spatial_pending) {
            spatial_live = spatial_staged;
            spatial_live_host = spatial_staged_host;
            spatial_state_init(&spatial_live, &spatial_st);
            spatial_on = spatial_world_has_work(&spatial_live);
            spatial_faulted = 0;
            spatial_last_sim_tick = -1;
            spatial_last_at = 0;
            InterlockedExchange(&spatial_pending, 0);
        }
        ReleaseSRWLockExclusive(&spatial_lock);
    }

    if (!spatial_on || spatial_faulted) return;

    unsigned long long instance = 0;
    int tick = 0, rate = 60, fault_code = 0;
    roster_snapshot snap;
    int sampled = spatial_sample_tick(&instance, &tick, &rate, &snap, &fault_code);
    if (sampled < 0) {
        AcquireSRWLockExclusive(&spatial_lock);
        spatial_faulted = 1;
        ReleaseSRWLockExclusive(&spatial_lock);
        fireteam_log("spatial: sample faulted (%08lx); off until the next world", (unsigned long)fault_code);
        return;
    }
    if (sampled == 0) return;

    spatial_actions actions;
    memset(&actions, 0, sizeof actions);
    int run_actions = 0;
    float dt = 0.0f;
    spatial_flight flight = {0};

    AcquireSRWLockExclusive(&spatial_lock);
    if (instance != spatial_instance) {
        spatial_instance = instance;
        spatial_last_sim_tick = -1;
        spatial_state_init(&spatial_live, &spatial_st);
    }
    if (tick != spatial_last_sim_tick) {
        if (spatial_last_sim_tick < 0) {
            spatial_flight_faulted = 0;
            spatial_flight_logged = 0;
        }
        /* As with lifts, cover adjacent ticks coalesced by the main loop,
           without applying a pause's worth of acceleration. */
        int elapsed = spatial_last_sim_tick < 0 || tick < spatial_last_sim_tick ? 1 : tick - spatial_last_sim_tick;
        dt = (float)(elapsed > 4 ? 1 : elapsed) / (float)rate;
        flight = spatial_live.flight;
        spatial_last_sim_tick = tick;
        spatial_step(&spatial_live, &snap, rate, spatial_live_host, &spatial_st, &actions);
        spatial_last_at = GetTickCount64();
        run_actions = 1;
    }
    ReleaseSRWLockExclusive(&spatial_lock);

    if (run_actions) {
        if (spatial_has_flight(&flight)) spatial_apply_flight(&flight, &snap, dt);
        spatial_apply_actions(&actions);
    }
}

/* Lua: mjolnir_spatial_set(text, is_host [, floor, ceiling, radius, x, y, z])
   -> true, summary | nil, err */
__declspec(dllexport) int mjolnir_spatial_set(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    size_t len = 0;
    int got = lc_take_string(&f, 1, spatial_text_buf, sizeof spatial_text_buf, &len);
    int is_host = lc_take_bool(&f, 1);
    if (!got) {
        lc_push_nil(&f);
        lc_push_text(&f, "spatial_set expects string text");
        lc_end(&f);
        return 2;
    }
    if (len >= sizeof spatial_text_buf) {
        lc_push_nil(&f);
        lc_push_text(&f, "spatial text exceeds buffer");
        lc_end(&f);
        return 2;
    }
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !install_main_tick(sim)) {
        lc_push_nil(&f);
        lc_push_text(&f, "no main tick hook");
        lc_end(&f);
        return 2;
    }
    int bad = spatial_parse(spatial_text_buf, &spatial_scratch);
    if (bad) {
        char msg[96];
        snprintf(msg, sizeof msg, "spatial parse error at line %d", bad);
        fireteam_log("spatial: %s", msg);
        lc_push_nil(&f);
        lc_push_text(&f, msg);
        lc_end(&f);
        return 2;
    }
    if (is_host && (spatial_scratch.has_floor || spatial_scratch.vol_count > 0 || spatial_scratch.ceil_count > 0)) {
        find_hs_evaluate("spatial kills disabled");
    }
    if (lc_top(&f) == 6) {
        float limits[6];
        for (int k = 0; k < 6; k++) limits[k] = (float)lc_take_number(&f, 1, NAN);
        spatial_set_flight(&spatial_scratch, limits);
        if (spatial_has_flight(&spatial_scratch.flight)) {
            lifts_find_setter();
            if (!lift_set_velocity || !warfare_build()) {
                memset(&spatial_scratch.flight, 0, sizeof spatial_scratch.flight);
                fireteam_log("spatial: aircraft limits unavailable for this simulation");
            }
        }
    }
    for (int i = 0; i < spatial_scratch.ceil_count; i++) {
        if (spatial_scratch.ceils[i].kind == SPATIAL_CEIL_PUSH
            || spatial_scratch.ceils[i].kind == SPATIAL_CEIL_SLIP) {
            lifts_find_setter();
            break;
        }
    }

    AcquireSRWLockExclusive(&spatial_lock);
    spatial_staged = spatial_scratch;
    spatial_staged_host = is_host;
    InterlockedExchange(&spatial_clear_req, 0);
    InterlockedExchange(&spatial_pending, 1);
    ReleaseSRWLockExclusive(&spatial_lock);

    char summary[160];
    snprintf(summary, sizeof summary, "%d vols, %d ceils, %d zones, %d seams, %d clusters, %d wpolys%s",
             spatial_scratch.vol_count, spatial_scratch.ceil_count, spatial_scratch.zone_count,
             spatial_scratch.seam_count, spatial_scratch.cluster_count, spatial_scratch.wpoly_count,
             spatial_has_flight(&spatial_scratch.flight) ? ", aircraft limits" : "");
    fireteam_log("spatial: staged %s (host=%d)", summary, is_host);
    lc_push_bool(&f, 1);
    lc_push_text(&f, summary);
    lc_end(&f);
    return 2;
}

/* Lua: mjolnir_spatial_clear() -> true */
__declspec(dllexport) int mjolnir_spatial_clear(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    InterlockedExchange(&spatial_pending, 0);
    InterlockedExchange(&spatial_clear_req, 1);
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_spatial_override(folded_name, enabled) -> true | nil, reason */
__declspec(dllexport) int mjolnir_spatial_override(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char name[SPATIAL_NAME_LEN];
    int got = lc_take_string(&f, 1, name, sizeof name, NULL);
    int enabled = lc_take_bool(&f, 1);
    if (!got || !name[0]) {
        lc_push_nil(&f);
        lc_push_text(&f, "override expects non-empty name");
        lc_end(&f);
        return 2;
    }
    AcquireSRWLockExclusive(&spatial_lock);
    spatial_override(&spatial_live, &spatial_st, name, enabled);
    spatial_override(&spatial_staged, NULL, name, enabled);
    ReleaseSRWLockExclusive(&spatial_lock);
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_spatial_set_zone(zone_idx) -> true | false */
__declspec(dllexport) int mjolnir_spatial_set_zone(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long z = lc_take_integer(&f, 1, -1);
    AcquireSRWLockExclusive(&spatial_lock);
    int ok = spatial_set_zone(&spatial_live, &spatial_st, (int32_t)z);
    if (spatial_pending && spatial_find_zone(&spatial_staged, (int32_t)z, NULL)) {
        spatial_staged.has_init_zone = 1;
        spatial_staged.init_zone = (int32_t)z;
        ok = 1;
    }
    ReleaseSRWLockExclusive(&spatial_lock);
    lc_push_bool(&f, ok);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_spatial_poll(last_gen)
   -> nil, reason (not running / stale / faulted)
   -> false, current_gen (unchanged, no pending events)
   -> true, current_gen, packed_binary */
__declspec(dllexport) int mjolnir_spatial_poll(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long last_gen = lc_take_integer(&f, 1, 0);

    if (!main_tick_trampoline) {
        lc_push_nil(&f);
        lc_push_text(&f, "no main tick hook");
        lc_end(&f);
        return 2;
    }

    unsigned char packed[SPATIAL_PACKED_MAX];
    size_t packed_len = 0;
    uint32_t gen = 0;
    int changed = 0;
    const char *why = NULL;

    AcquireSRWLockExclusive(&spatial_lock);
    unsigned long long now = GetTickCount64();
    if (spatial_faulted) {
        why = "faulted";
    } else if (spatial_clear_req) {
        why = "inactive";
    } else if (spatial_pending) {
        why = "pending";
    } else if (!spatial_on) {
        why = "inactive";
    } else if (!spatial_last_at || (now > spatial_last_at && (now - spatial_last_at > SPATIAL_STALE_MS))) {
        why = "stale";
    } else {
        gen = spatial_st.generation;
        if ((uint32_t)last_gen == gen && spatial_st.event_count == 0) {
            changed = 0;
        } else {
            packed_len = spatial_pack(&spatial_live, &spatial_st, packed, sizeof packed);
            spatial_st.event_count = 0;
            changed = 1;
        }
    }
    ReleaseSRWLockExclusive(&spatial_lock);

    if (why) {
        lc_push_nil(&f);
        lc_push_text(&f, why);
        lc_end(&f);
        return 2;
    }
    if (!changed) {
        lc_push_bool(&f, 0);
        lc_push_integer(&f, (long long)gen);
        lc_end(&f);
        return 2;
    }
    lc_push_bool(&f, 1);
    lc_push_integer(&f, (long long)gen);
    lc_push_string(&f, (const char *)packed, packed_len);
    lc_end(&f);
    return 3;
}

/* Lua: mjolnir_spatial_query_point(x, y, z, bsp_mask)
   -> cluster_idx_or_nil, cluster_bsp_or_nil, weather_masked_bool, wpoly_idx_or_nil */
__declspec(dllexport) int mjolnir_spatial_query_point(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    double x = lc_take_number(&f, 1, 0.0);
    double y = lc_take_number(&f, 1, 0.0);
    double z = lc_take_number(&f, 1, 0.0);
    long long mask_in = lc_take_integer(&f, 1, 0);
    float pos[3] = {(float)x, (float)y, (float)z};

    uint8_t hc = 0, hcb = 0, wm = 0, hw = 0;
    int32_t ci = 0, cb = 0, wi = 0;
    AcquireSRWLockShared(&spatial_lock);
    if (spatial_on && (spatial_live.cluster_count > 0 || spatial_live.wpoly_count > 0)) {
        int use_filter = mask_in > 0;
        uint32_t mask = use_filter ? (uint32_t)mask_in : 0u;
        spatial_query_point_internal(&spatial_live, pos, use_filter, mask, &hc, &ci, &hcb, &cb, &wm, &hw, &wi);
    }
    ReleaseSRWLockShared(&spatial_lock);

    if (hc)
        lc_push_integer(&f, (long long)ci);
    else
        lc_push_nil(&f);
    if (hc && hcb)
        lc_push_integer(&f, (long long)cb);
    else
        lc_push_nil(&f);
    lc_push_bool(&f, wm);
    if (hw)
        lc_push_integer(&f, (long long)wi);
    else
        lc_push_nil(&f);
    lc_end(&f);
    return 4;
}

/* Lua: mjolnir_spatial_soft_kill() -> deciseconds integer (0 = inactive) */
__declspec(dllexport) int mjolnir_spatial_soft_kill(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    uint16_t rem_ds = 0;
    if (main_tick_trampoline) {
        AcquireSRWLockShared(&spatial_lock);
        unsigned long long now = GetTickCount64();
        if (spatial_on && !spatial_faulted && !spatial_pending && !spatial_clear_req && spatial_last_at
            && (now <= spatial_last_at || (now - spatial_last_at <= SPATIAL_STALE_MS))) {
            rem_ds = spatial_st.local_soft_rem_ds;
        }
        ReleaseSRWLockShared(&spatial_lock);
    }
    lc_push_integer(&f, (long long)rem_ds);
    lc_end(&f);
    return 1;
}
