/* The HUD owns match lifetime and the seat map. The game's Party pump
   owns Party handles. The simulation already publishes the roster under
   its own lock. None of these three threads calls Lua on another thread. */
#include "voice_menu.h"

static SRWLOCK voice_lock = SRWLOCK_INIT;
static struct {
    voice_api api;
    voice_session session;
    voice_mix mix;
    voice_result result;
    ULONGLONG sampled;
    volatile LONG ready, faulted;
} voice;

/* These are only the game's setters. Our changes go directly to the
   originals. Serialize them with the pump so an explicit user zero wins
   even if it arrived between reading and writing a proximity volume. */
static unsigned VCALL voice_game_volume(void *local, void *remote, float volume) {
    AcquireSRWLockExclusive(&voice_lock);
    voice_pair *p = voice_find(&voice.mix, local, remote);
    unsigned err = voice_set_volume(p, voice.api.set_volume, local, remote, volume);
    ReleaseSRWLockExclusive(&voice_lock);
    return err;
}

static unsigned VCALL voice_game_permissions(void *local, void *remote, unsigned permissions) {
    AcquireSRWLockExclusive(&voice_lock);
    voice_pair *p = voice_find(&voice.mix, local, remote);
    unsigned err = voice_set_permissions(p, voice.api.set_permissions, local, remote, permissions);
    ReleaseSRWLockExclusive(&voice_lock);
    return err;
}

static void voice_install(void) {
    HMODULE dll = GetModuleHandleA(store_dll("PartyWin.dll"));
    if (!dll || voice.ready) return;
    voice_api *a = &voice.api;
#define VOICE_GET(field, name) do { \
    *(FARPROC *)&a->field = GetProcAddress(dll, name); \
    if (!a->field) { fireteam_log("voice: stock mix (missing %s)", name); return; } \
} while (0)
    VOICE_GET(controls, "PartyGetChatControls");
    VOICE_GET(networks, "PartyChatControlGetNetworks");
    VOICE_GET(endpoints, "PartyNetworkGetEndpoints");
    VOICE_GET(control_device, "PartyChatControlGetDevice");
    VOICE_GET(endpoint_device, "PartyEndpointGetDevice");
    VOICE_GET(endpoint_id, "PartyEndpointGetUniqueIdentifier");
    VOICE_GET(endpoint_entity, "PartyEndpointGetEntityId");
    VOICE_GET(is_local, "PartyChatControlIsLocal");
    VOICE_GET(entity, "PartyChatControlGetEntityId");
    VOICE_GET(microphone, "PartyChatControlGetLocalChatIndicator");
    VOICE_GET(indicator, "PartyChatControlGetChatIndicator");
    VOICE_GET(muted, "PartyChatControlGetIncomingAudioMuted");
    VOICE_GET(permissions, "PartyChatControlGetPermissions");
    VOICE_GET(volume, "PartyChatControlGetAudioRenderVolume");
#undef VOICE_GET
    swap_import("PartyWin.dll", "PartyChatControlSetAudioRenderVolume", (void *)voice_game_volume,
                (void **)&a->set_volume);
    swap_import("PartyWin.dll", "PartyChatControlSetPermissions", (void *)voice_game_permissions,
                (void **)&a->set_permissions);
    voice.ready = a->set_volume && a->set_permissions;
    fireteam_log("voice: %s", voice.ready ? "Party controls ready" : "stock mix (missing Party setters)");
}

static void voice_tick(void *party, ULONGLONG now, unsigned n, const void *const *changes) {
    if (!voice.ready || voice.faulted) return;
    AcquireSRWLockExclusive(&voice_lock);
    __try {
        /* A control is absent from PartyGetChatControls by the time 34
           arrives. Forget its keys before the allocator can reuse them. */
        for (unsigned i = 0; i < n && voice.mix.count; i++) {
            const unsigned *event = (const unsigned *)changes[i];
            if (event && *event == 34) voice_forget(&voice.mix, *(void *const *)(event + 2));
        }
        voice_session *session = &voice.session;
        if ((!session->request && !voice.mix.count) || now < voice.sampled + VOICE_SAMPLE_MS) __leave;
        voice_scene *s = &session->scene;
        s->roster.count = 0;
        if (session->request == VOICE_TEAM || session->request == VOICE_FFA) {
            /* Read directly from the sim's last publication. The main
               tick is never installed here or while holding either lock. */
            AcquireSRWLockShared(&roster_lock);
            if (roster_live_at && now <= roster_live_at + 250) s->roster = roster_live;
            ReleaseSRWLockShared(&roster_lock);
        }
        voice_advance(session, now);
        voice.result = voice_pump(&voice.api, &voice.mix, s, party, now);
        voice.sampled = now;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        voice.mix.count = 0;
        voice.faulted = 1;
        fireteam_log("voice: Party call faulted (%08lx), no further mix changes", GetExceptionCode());
    }
    ReleaseSRWLockExclusive(&voice_lock);
}

/* Game-thread-only UObjects. No weak handle or UFunction reaches Party. */
static struct {
    voice_entry squad[ROSTER_SEATS];
    int count;
    voice_row rows[ROSTER_SEATS];
    unsigned mine, blocked;
    int ready;
} voice_menu;

/* The Lobby already walks the fireteam panel. Hold weak references
   only, including the extra rows it creates for fireteams over four. */
__declspec(dllexport) int mjolnir_voice_squad(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    voice_menu.count = 0;
    if (ue_getters_resolve()) {
        for (int i = 0; i < ROSTER_SEATS; i++) {
            void *ps = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
            void *vm = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
            if (!ps || !vm) break;
            voice_entry *entry = &voice_menu.squad[i];
            __try {
                ue_getters.weak(&entry->player, ps);
                ue_getters.weak(&entry->model, vm);
                voice_menu.count++;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                break;
            }
        }
    }
    lc_end(&f);
    return 0;
}

/* HUD menu order can differ from the panel and from the previous
   refresh. Match the actual PlayerState before using a model. */
__declspec(dllexport) int mjolnir_voice_menu(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    voice_menu.mine = (unsigned)lc_take_integer(&f, 1, 0);
    voice_menu.blocked = (unsigned)lc_take_integer(&f, 1, 0);
    voice_menu.ready = 0;
    if (ue_getters_resolve() && hud_properties_resolve()) {
        voice_row previous[ROSTER_SEATS];
        memcpy(previous, voice_menu.rows, sizeof previous);
        int matched = 0;
        for (int i = 0; i < ROSTER_SEATS; i++) {
            void *ps = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
            __try {
                void *vm = voice_model(voice_menu.squad, voice_menu.count, ps);
                if (!voice_row_restore(&voice_menu.rows[i], previous, vm, ps)) continue;
                unsigned bit = 1u << i;
                if (!(voice_menu.mine & bit))
                    voice_row_block(&voice_menu.rows[i], (voice_menu.blocked & bit) != 0);
                if (voice_menu.rows[i].state) matched++;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                memset(&voice_menu.rows[i], 0, sizeof voice_menu.rows[i]);
            }
        }
        voice_menu.ready = matched > 0;
    }
    lc_push_bool(&f, voice_menu.ready);
    lc_end(&f);
    return 1;
}

/* mjolnir_voice(mode, optional bindings, dead mask, first spawn seen, blocked mask)
   returns the four speaker masks.
   No diagnostics, names, handles or audio on the HUD's poll path. */
__declspec(dllexport) int mjolnir_voice(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long mode = lc_take_integer(&f, 1, -1);
    char text[VOICE_TEXT_MAX + 1];
    size_t len;
    int supplied = lc_take_string(&f, 1, text, sizeof text, &len);
    unsigned dead = (unsigned)lc_take_integer(&f, 1, 0);
    int spawned = lc_take_bool(&f, 1);
    unsigned blocked = (unsigned)lc_take_integer(&f, 1, 0);
    if (!voice.ready || voice.faulted || mode < VOICE_OFF || mode > VOICE_MENU || len > VOICE_TEXT_MAX) {
        lc_push_nil(&f);
        lc_end(&f);
        return 1;
    }
    if (mode == VOICE_TEAM || mode == VOICE_FFA) roster_request();
    if (mode != VOICE_MENU) voice_menu.ready = 0;
    AcquireSRWLockExclusive(&voice_lock);
    ULONGLONG now = GetTickCount64();
    int changed = voice_update(&voice.session, (unsigned)mode, spawned, supplied ? text : NULL, len, dead, blocked, now);
    if (changed || now > voice.sampled + VOICE_FRESH_MS) {
        memset(&voice.result, 0, sizeof voice.result);
        voice.sampled = 0;
    }
    voice_result result = voice.result;
    ReleaseSRWLockExclusive(&voice_lock);
    if (voice_menu.ready && !changed) {
        __try {
            voice_menu_speakers(voice_menu.rows, voice_menu.mine, voice_menu.blocked, &result);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            voice_menu.ready = 0;
        }
    }
    lc_push_integer(&f, result.self);
    lc_push_integer(&f, result.team);
    lc_push_integer(&f, result.nearby);
    lc_push_integer(&f, result.shared);
    lc_end(&f);
    return 4;
}

/* Aggregate diagnostics only on an explicit console request. */
__declspec(dllexport) int mjolnir_voice_status(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    AcquireSRWLockShared(&voice_lock);
    voice_result result = voice.result;
    unsigned mode = voice.session.scene.mode;
    ReleaseSRWLockShared(&voice_lock);
    if (!voice.ready || voice.faulted) {
        lc_push_nil(&f);
        lc_end(&f);
        return 1;
    }
    lc_push_integer(&f, mode);
    lc_push_integer(&f, result.locals);
    lc_push_integer(&f, result.remotes);
    lc_push_integer(&f, result.mapped);
    lc_push_integer(&f, result.audible);
    lc_push_integer(&f, result.blocked);
    lc_push_integer(&f, result.errors);
    lc_push_integer(&f, result.local_mapped);
    lc_push_bool(&f, voice_menu.ready);
    lc_end(&f);
    return 9;
}
