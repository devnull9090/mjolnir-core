/* PlayFab Party 1.10.5 (Party_c.h), the subset used by the fireteam mix.
   All the functions are exported by the game's own Party library. Kept
   separate from the Windows and Lua glue so the pump can run on a fake
   Party in test_voice.c. No capture, transcription, local mute or new call. */
#ifndef MJOLNIR_VOICE_PARTY_H
#define MJOLNIR_VOICE_PARTY_H

#include "voice_core.h"

#ifdef _WIN32
#define VCALL __stdcall
#else
#define VCALL
#endif
typedef unsigned(VCALL *voice_list_fn)(void *, unsigned *, void *const **);
typedef unsigned(VCALL *voice_device_fn)(void *, void **);
typedef unsigned(VCALL *voice_permissions_fn)(void *, void *, unsigned);
typedef unsigned(VCALL *voice_volume_fn)(void *, void *, float);

typedef struct {
    voice_list_fn controls, networks, endpoints;
    voice_device_fn control_device, endpoint_device;
    unsigned(VCALL *endpoint_id)(void *, unsigned short *);
    unsigned(VCALL *endpoint_entity)(void *, const char **);
    unsigned(VCALL *is_local)(void *, unsigned char *);
    unsigned(VCALL *entity)(void *, const char **);
    unsigned(VCALL *microphone)(void *, unsigned *);
    unsigned(VCALL *indicator)(void *, void *, unsigned *);
    unsigned(VCALL *muted)(void *, void *, unsigned char *);
    unsigned(VCALL *permissions)(void *, void *, unsigned *);
    unsigned(VCALL *volume)(void *, void *, float *);
    voice_permissions_fn set_permissions;
    voice_volume_fn set_volume;
} voice_api;

/* The low four bits are send/receive microphone and text-to-speech.
   ReceiveText (0x10) and any unrelated flags always pass through. */
enum { VOICE_AUDIO = 15, VOICE_RECEIVE = 12, VOICE_TALKING = 1 };
#define VOICE_PAIRS (4 * ROSTER_SEATS)
#define VOICE_HOLD_MS 180

typedef struct {
    void *local, *remote; /* keys only. Calls always use freshly enumerated handles. */
    unsigned requested, applied;
    float volume, applied_volume, gain;
    uint64_t until;
    int seat, channel, seen, have_permissions, have_volume, blocked;
} voice_pair;

typedef struct {
    unsigned self, team, nearby, shared;
    unsigned locals, remotes, mapped, audible, blocked, errors, local_mapped, bound;
} voice_result;

typedef struct {
    voice_pair pair[VOICE_PAIRS];
    int count;
} voice_mix;

static inline voice_pair *voice_find(voice_mix *mix, void *local, void *remote) {
    for (int i = 0; i < mix->count; i++) {
        voice_pair *p = &mix->pair[i];
        if (p->local == local && p->remote == remote) return p;
    }
    return NULL;
}

/* Halo can apply a new volume or privacy policy even while the effective
   value is zero. Remember that write, including a deliberate zero, so a
   return to the lobby can never restore an older, more permissive setting. */
static inline unsigned voice_set_permissions(voice_pair *p, voice_permissions_fn set, void *local, void *remote,
                                             unsigned requested) {
    unsigned applied = p && p->gain <= 0 ? requested & ~(unsigned)VOICE_AUDIO : requested;
    unsigned err = set(local, remote, applied);
    if (!err && p) {
        p->have_permissions = 1;
        p->requested = requested;
        p->applied = applied;
    }
    return err;
}

static inline unsigned voice_set_volume(voice_pair *p, voice_volume_fn set, void *local, void *remote, float volume) {
    float applied = p ? volume * p->gain : volume;
    unsigned err = set(local, remote, applied);
    if (!err && p) {
        p->have_volume = 1;
        p->volume = volume;
        p->applied_volume = applied;
    }
    return err;
}

static inline void voice_forget(voice_mix *mix, void *control) {
    for (int i = mix->count - 1; i >= 0; i--) {
        voice_pair *p = &mix->pair[i];
        if (p->local == control || p->remote == control) *p = mix->pair[--mix->count];
    }
}

/* One survey per Party pass. Resolve an unpopulated PlayerState by its
   Blam endpoints. An endpoint belongs to a user or just to a device.
   A shared device alone cannot identify the speaker. */
typedef struct {
    void *device, *network;
    const char *entity;
    int seat;
    unsigned char local;
} voice_member;

static inline void voice_match_endpoints(const voice_api *api, const voice_scene *s, voice_member *m,
                                        unsigned count, void *const *controls) {
    int complete = 1;
    for (unsigned i = 0; i < count; i++) {
        unsigned nets = 0;
        void *const *networks = NULL;
        if (api->control_device(controls[i], &m[i].device) || !m[i].device) {
            complete = 0;
            continue;
        }
        if (m[i].seat == -1 && !api->networks(controls[i], &nets, &networks) && nets == 1 && networks)
            m[i].network = networks[0];
    }
    for (unsigned k = 0; k < count; k++) {
        void *network = m[k].network;
        if (!network) continue;
        unsigned j = 0;
        while (j < k && m[j].network != network) j++;
        if (j < k) continue; /* endpoint numbers are network-local */
        void *const *endpoints = NULL;
        unsigned n = 0;
        if (api->endpoints(network, &n, &endpoints) || !endpoints || n > 256) continue;
        for (unsigned e = 0; e < n; e++) {
            void *owner = NULL;
            const char *user = NULL;
            unsigned short id = 0;
            if (!endpoints[e] || api->endpoint_id(endpoints[e], &id) || !id ||
                api->endpoint_device(endpoints[e], &owner) || !owner || api->endpoint_entity(endpoints[e], &user)) continue;
            int found = -1;
            for (unsigned i = 0; i < count; i++) {
                if (m[i].device != owner || (user && !voice_same_entity(user, m[i].entity))) continue;
                if (found >= 0) { found = -1; break; }
                found = (int)i;
            }
            if (found < 0 || (!user && !complete)) continue;
            voice_member *who = &m[found];
            if (who->network != network || who->seat == -2) continue;
            int seat = voice_identify(s, who->entity, id);
            if (seat != -1) who->seat = who->seat >= 0 && who->seat != seat ? -2 : seat;
        }
    }
}

static inline void voice_apply(const voice_api *api, voice_mix *mix, voice_result *out, void *local, void *remote,
                               int seat, voice_route route, uint64_t now, int releasing, unsigned blocks) {
    voice_pair *p = voice_find(mix, local, remote);
    if (!p && releasing) return;
    unsigned permissions = 0;
    float volume = 0;
    if (!p) {
        if (mix->count == VOICE_PAIRS) {
            out->errors++;
            return;
        }
        p = &mix->pair[mix->count++];
        memset(p, 0, sizeof *p);
        p->local = local;
        p->remote = remote;
    }
    p->seen = 1;
    /* A player can travel to a frontend with no endpoint IDs. Keep a
       known block on the same live control while its seat is unresolved. */
    if (seat >= 0) p->blocked = (blocks & (1u << seat)) != 0;
    if (p->blocked && !releasing) {
        route.channel = VOICE_SILENT;
        route.gain = 0;
    }
    int got_permissions = !api->permissions(local, remote, &permissions);
    int got_volume = !api->volume(local, remote, &volume) && volume >= 0 && volume <= 1;
    /* Also respect changes outside the game's imported setters. Never
       multiply last tick's attenuated volume by this tick's gain. */
    if (got_permissions && (!p->have_permissions || permissions != p->applied)) {
        p->have_permissions = 1;
        p->requested = p->applied = permissions;
    }
    if (got_volume && (!p->have_volume || volume != p->applied_volume)) {
        p->have_volume = 1;
        p->volume = p->applied_volume = volume;
    }
    if (p->seat != seat || p->channel != route.channel || !route.channel) p->until = 0;
    p->seat = seat;
    p->channel = route.channel;
    p->gain = route.gain;
    unsigned allowed = route.gain > 0 ? p->requested : p->requested & ~(unsigned)VOICE_AUDIO;
    unsigned failed = 0;
    /* A failed read on one side must not prevent the other from closing.
       A missing baseline is never invented, even during a restore. */
    if (got_permissions && allowed != permissions)
        failed |= voice_set_permissions(p, api->set_permissions, local, remote, p->requested);
    if (got_volume && p->volume * route.gain != p->applied_volume)
        failed |= voice_set_volume(p, api->set_volume, local, remote, p->volume);
    if (failed || !got_permissions || !got_volume) {
        p->until = 0;
        out->errors++;
        return; /* next pass retries, including a failed restoration */
    }
    if (releasing) {
        p->seen = 0;
        return;
    }
    if (!route.channel) out->blocked++;
    unsigned char muted = 1;
    unsigned indicator = 0;
    if (seat < 0 || !(allowed & VOICE_RECEIVE) || !(p->applied_volume > 0)) {
        p->until = 0;
        return;
    }
    if (api->muted(local, remote, &muted) || (!muted && api->indicator(local, remote, &indicator))) {
        out->errors++;
        p->until = 0;
        return;
    }
    if (muted || indicator > VOICE_TALKING) {
        p->until = 0;
        return;
    }
    out->audible++;
    /* Bridge brief silent gaps, never a mute, lost binding or range exit. */
    if (indicator == VOICE_TALKING) p->until = now + VOICE_HOLD_MS;
    if (now >= p->until) return;
    unsigned bit = 1u << seat;
    if (route.channel == VOICE_RADIO) out->team |= bit;
    if (route.channel == VOICE_NEAR) out->nearby |= bit;
    if (route.channel == VOICE_ALL) out->shared |= bit;
}

/* Called inside a successful StartProcessingStateChanges pass. Party owns
   all arrays and strings here. No pointer from an old pass is dereferenced. */
static inline voice_result voice_pump(const voice_api *api, voice_mix *mix, const voice_scene *scene, void *party,
                                      uint64_t now) {
    voice_result out = {0};
    void *const *controls = NULL;
    unsigned n = 0;
    if (api->controls(party, &n, &controls) || (n && !controls) || n > VOICE_PAIRS) {
        out.errors++;
        return out;
    }
    voice_member m[VOICE_PAIRS] = {0};
    int need_endpoints = 0;
    for (unsigned i = 0; i < n; i++) {
        if (!controls[i] || api->is_local(controls[i], &m[i].local)) {
            out.errors++;
            return out; /* incomplete snapshot: do not discard any baselines */
        }
        if (m[i].local) out.locals++;
        else out.remotes++;
        m[i].seat = -1;
        if (!scene->seats) continue;
        if (api->entity(controls[i], &m[i].entity)) {
            out.errors++;
            continue;
        }
        m[i].seat = voice_identify(scene, m[i].entity, 0);
        if (m[i].seat == -1) need_endpoints = 1;
    }
    if (need_endpoints) voice_match_endpoints(api, scene, m, n, controls);
    for (unsigned i = 0; i < n; i++) {
        if (m[i].seat < 0) continue;
        int first = m[i].seat;
        for (unsigned j = i + 1; j < n; j++)
            if (m[j].seat == first) m[i].seat = m[j].seat = -2;
        if (m[i].seat < 0) continue;
        out.bound |= 1u << m[i].seat;
        if (m[i].local) out.local_mapped++;
        else out.mapped++;
    }
    for (int i = 0; i < mix->count; i++) mix->pair[i].seen = 0;
    for (unsigned i = 0; i < n; i++) {
        if (!m[i].local) continue;
        /* With a single local mic, user zero owns it even when the guest
           shares the primary's device. Never listen from a spectator camera. */
        if (m[i].seat == -1 && out.locals == 1) {
            for (int k = 0; k < scene->roster.count; k++) {
                const roster_seat *me = &scene->roster.seats[k];
                if ((me->flags & ROSTER_LOCAL) && me->local_user == 0) m[i].seat = me->index;
            }
        }
        unsigned mic = 0;
        if (m[i].seat >= 0 && scene->mode != VOICE_OFF) {
            if (api->microphone(controls[i], &mic)) out.errors++;
            else if (mic == VOICE_TALKING) out.self |= 1u << m[i].seat;
        }
        for (unsigned j = 0; j < n; j++) {
            if (m[j].local) continue;
            voice_route r = voice_between(scene, m[i].seat, m[j].seat);
            voice_apply(api, mix, &out, controls[i], controls[j], m[j].seat, r, now,
                        scene->mode == VOICE_OFF, scene->blocked);
        }
    }
    for (int i = mix->count - 1; i >= 0; i--)
        if (!mix->pair[i].seen) mix->pair[i] = mix->pair[--mix->count];
    return out;
}

#endif
