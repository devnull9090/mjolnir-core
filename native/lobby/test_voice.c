/* The same fireteam policy and Party pump as the DLL, no Windows, game,
   microphone or service required. cc -std=c11 test_voice.c -lm */
#include <stdio.h>
#include <stdlib.h>
#include "voice_party.h"
#ifdef _WIN32
#include "voice_menu.h"
#endif

static int checks;
#define CHECK(x) do { checks++; if (!(x)) { fprintf(stderr, "line %d: %s\n", __LINE__, #x); exit(1); } } while (0)
static int close_to(float a, float b) { return fabsf(a - b) <= 0.000001f; }

static void bind_players(voice_scene *s, const char *text) {
    CHECK(voice_bind(s, text, strlen(text)));
}

static voice_scene game(void) {
    voice_scene s = {0};
    s.mode = VOICE_TEAM;
    /* Host 0, listener 5, distant teammate 15. Non-contiguous indices
       and a different order in the roster, binding and Party lists. */
    bind_players(&s, "F00450046C0;000010002A0;500250026B0;");
    s.roster.count = 3;
    s.roster.seats[0] = (roster_seat){.index = 5, .flags = ROSTER_LOCAL | ROSTER_ALIVE, .local_user = 0, .team = 1};
    s.roster.seats[1] = (roster_seat){.index = 0, .flags = ROSTER_ALIVE, .local_user = -1, .team = 0,
                                      .at = {900, 0, 1200}};
    s.roster.seats[2] = (roster_seat){.index = 15, .flags = ROSTER_ALIVE, .local_user = -1, .team = 1,
                                      .at = {0, 65000, 0}};
    return s;
}

static void identities(void) {
    voice_scene s = game();
    CHECK(s.seats == 0x8021 && s.id[5].endpoint[0] == 37 && s.id[5].endpoint[1] == 38);
    CHECK(voice_identify(&s, "c0", 0) == 15 && voice_identify(&s, "B0", 0) == 5);
    CHECK(voice_identify(&s, "b0", 38) == 5 && voice_identify(&s, "b1", 37) == -2);
    CHECK(voice_identify(&s, "a", 0) == -1 && voice_identify(&s, "a00", 0) == -1);
    CHECK(!voice_same_entity(NULL, "") && !voice_same_entity("bc", NULL) && !voice_same_entity("xy", "xy"));
    bind_players(&s, "500250026;000250003;F00000000;");
    CHECK(voice_identify(&s, "", 0) == -1 && voice_identify(&s, NULL, 37) == -2);
    CHECK(voice_identify(&s, "123", 38) == 5);
    bind_players(&s, "000000000f;100000000F;");
    CHECK(voice_identify(&s, "F", 0) == -2);
    const char *bad[] = { "0", "x00000000;", "1x0000000;", "100000000", "100000000a,", "100000000xyz;",
        "F00000000;f00000000;", "000000000;1", "000000000;anything;", "000000000;;" };
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; i++)
        CHECK(!voice_bind(&s, bad[i], strlen(bad[i])) && !s.seats);
    char maximum[VOICE_TEXT_MAX + 1];
    memset(maximum, 'a', sizeof maximum);
    for (int i = 0; i < ROSTER_SEATS; i++) {
        maximum[i * (10 + VOICE_ID_MAX)] = "0123456789abcdef"[i];
        maximum[(i + 1) * (10 + VOICE_ID_MAX) - 1] = ';';
    }
    CHECK(voice_bind(&s, maximum, VOICE_TEXT_MAX) && s.seats == 0xffff);
    CHECK(!voice_bind(&s, maximum, sizeof maximum) && !s.seats);
    maximum[VOICE_ID_MAX + 9] = 'a';
    maximum[VOICE_ID_MAX + 10] = ';';
    CHECK(!voice_bind(&s, maximum, VOICE_ID_MAX + 11));
    CHECK(voice_bind(&s, "", 0) && !s.seats);
}

static void distances(void) {
    voice_scene s = game();
    roster_seat *me = &s.roster.seats[0], *enemy = &s.roster.seats[1];
    CHECK(voice_between(&s, 5, 0).channel == VOICE_NEAR && close_to(voice_between(&s, 5, 0).gain, .5f));
    CHECK(voice_between(&s, 5, 15).channel == VOICE_RADIO && voice_between(&s, 5, 15).gain == 1);
    CHECK(!voice_between(&s, -1, 0).gain && !voice_between(&s, 5, 16).gain && !voice_between(&s, 5, 5).gain);
    CHECK(!voice_between(&s, 0, 5).gain && !voice_between(&s, 5, 6).gain);
    s.mode = VOICE_FFA;
    CHECK(!voice_between(&s, 5, 15).gain);
    enemy->at[0] = 0;
    float last = 1;
    for (int cm = 0; cm <= 2600; cm++) {
        enemy->at[2] = (float)cm;
        voice_route route = voice_between(&s, 5, 0);
        CHECK(route.gain <= last && route.gain >= 0 && (cm > 500 || route.gain == 1));
        CHECK((cm < 2500) == (route.channel == VOICE_NEAR && route.gain > 0));
        last = route.gain;
    }
    enemy->at[2] = NAN;
    CHECK(!voice_between(&s, 5, 0).gain);
    enemy->at[2] = -INFINITY;
    CHECK(!voice_between(&s, 5, 0).gain);
    enemy->at[2] = 0;
    me->flags |= ROSTER_SEATED;
    CHECK(voice_between(&s, 5, 0).gain == 1);
    s.dead = 1;
    CHECK(!voice_between(&s, 5, 0).gain);
    s.dead = 32;
    CHECK(!voice_between(&s, 5, 0).gain);
    s.mode = VOICE_TEAM;
    CHECK(voice_between(&s, 5, 15).gain == 1);
    s.dead = 0;
    enemy->flags = 0;
    CHECK(!voice_between(&s, 5, 0).gain);
    me->team = enemy->team = -1;
    CHECK(!voice_between(&s, 5, 0).gain);
    me->flags = ROSTER_LOCAL;
    enemy->flags = ROSTER_ALIVE;
    CHECK(!voice_between(&s, 5, 0).gain);
    s.roster.count = 0;
    CHECK(!voice_between(&s, 5, 15).gain);
    s.mode = VOICE_SHARED;
    CHECK(voice_between(&s, -1, -1).channel == VOICE_ALL && voice_between(&s, -1, -1).gain == 1);
}

/* Party stand-in. A chat control has one independent setting per listener.
   Use actual handles from the current list and fail on a reversed pair. */
typedef struct {
    unsigned permissions, indicator, permission_writes, volume_writes;
    float volume;
    unsigned char muted;
    int fail_permissions, fail_volume, fail_set_permissions, fail_set_volume, fail_indicator;
} audio;
typedef struct {
    const char *entity;
    void *device;
    unsigned short endpoint;
    unsigned char local;
    unsigned mic;
    audio settings[2];
} member;
static member listener, enemy, ally, guest, ep[ROSTER_SEATS];
static void *chat[ROSTER_SEATS], *endpoints[ROSTER_SEATS], *networks[2];
static unsigned nchat, nep, nnet, list_error, surveys;
static unsigned VCALL list_controls(void *party, unsigned *n, void *const **v) {
    (void)party;
    *n = nchat; *v = chat;
    return list_error;
}
static unsigned VCALL list_networks(void *p, unsigned *n, void *const **v) {
    (void)p;
    *n = nnet; *v = networks;
    return 0;
}
static unsigned VCALL list_endpoints(void *p, unsigned *n, void *const **v) {
    (void)p;
    surveys++;
    *n = nep; *v = endpoints;
    return 0;
}
static unsigned VCALL device(void *p, void **v) { *v = ((member *)p)->device; return 0; }
static unsigned VCALL uid(void *p, unsigned short *v) { *v = ((member *)p)->endpoint; return 0; }
static unsigned VCALL is_local(void *p, unsigned char *v) { *v = ((member *)p)->local; return 0; }
static unsigned VCALL entity(void *p, const char **v) { *v = ((member *)p)->entity; return 0; }
static unsigned VCALL mic(void *p, unsigned *v) { *v = ((member *)p)->mic; return 0; }
static audio *settings(void *l, void *r) {
    if (!((member *)l)->local || ((member *)r)->local || l == r) abort();
    return &((member *)r)->settings[l == &guest];
}
static unsigned VCALL muted(void *l, void *r, unsigned char *v) { *v = settings(l, r)->muted; return 0; }
static unsigned VCALL indicator(void *l, void *r, unsigned *v) {
    audio *a = settings(l, r);
    *v = a->indicator;
    return a->fail_indicator != 0;
}
static unsigned VCALL permissions(void *l, void *r, unsigned *v) {
    audio *a = settings(l, r);
    *v = a->permissions;
    return a->fail_permissions != 0;
}
static unsigned VCALL volume(void *l, void *r, float *v) {
    audio *a = settings(l, r);
    *v = a->volume;
    return a->fail_volume != 0;
}
static unsigned VCALL set_permissions(void *l, void *r, unsigned value) {
    audio *a = settings(l, r);
    a->permission_writes++;
    if (a->fail_set_permissions) return 1;
    a->permissions = value;
    return 0;
}
static unsigned VCALL set_volume(void *l, void *r, float value) {
    audio *a = settings(l, r);
    a->volume_writes++;
    if (a->fail_set_volume) return 1;
    a->volume = value;
    return 0;
}
static const voice_api api = {
    list_controls, list_networks, list_endpoints, device, device, uid, entity, is_local, entity,
    mic, indicator, muted, permissions, volume, set_permissions, set_volume
};
static voice_mix mix;
static voice_result pump(const voice_scene *s, uint64_t t) {
    return voice_pump(&api, &mix, s, NULL, t);
}
static void reset(void) {
    memset(&mix, 0, sizeof mix);
    list_error = 0;
    nchat = 3; nep = 4; nnet = 1;
    listener = (member){ .entity = "b0", .device = &listener, .local = 1, .mic = 1 };
    guest = (member){ .entity = "d0", .device = &listener, .local = 1 };
    ally = (member){ .entity = "c0", .device = &ally };
    enemy = (member){ .entity = "a0", .device = &enemy };
    ally.settings[0] = ally.settings[1] = (audio){.permissions = 31, .indicator = 1, .volume = .65f};
    enemy.settings[0] = enemy.settings[1] = (audio){.permissions = 31, .indicator = 1, .volume = .8f};
    chat[0] = &enemy; chat[1] = &listener; chat[2] = &ally; chat[3] = &guest;
    ep[0] = (member){.device = &listener, .entity = "b0", .endpoint = 38};
    ep[1] = (member){.device = &enemy, .entity = "a0", .endpoint = 1};
    ep[2] = (member){.device = &enemy, .entity = "a0", .endpoint = 2};
    ep[3] = (member){.device = &ally, .endpoint = 69};
    networks[0] = ep;
    for (unsigned i = 0; i < nep; i++) endpoints[i] = &ep[i];
}

static void mapping(void) {
    reset();
    voice_scene s = game();
    bind_players(&s, "F00450046;000010002;500250026;");
    voice_result r = pump(&s, 10);
    CHECK(r.locals == 1 && r.local_mapped == 1 && r.mapped == 2 && r.nearby == 1 && r.team == 0x8000);
    ep[1].entity = "bad";
    ep[2].entity = "bad";
    r = pump(&s, 20);
    CHECK(!r.nearby && r.blocked == 1 && r.mapped == 1);
    ep[1].entity = ep[2].entity = NULL;
    CHECK(pump(&s, 30).nearby == 1);
    ep[2].endpoint = 70;
    CHECK(!pump(&s, 40).nearby); /* one device names two different seats */
    ep[2].endpoint = 2;
    ally.device = &enemy;
    CHECK(pump(&s, 50).blocked == 2); /* no user association, two speakers */
    ep[1].entity = "a0";
    CHECK(pump(&s, 60).nearby == 1);
    nnet = 2;
    CHECK(pump(&s, 70).blocked == 2);
    nnet = 1;
    bind_players(&s, "F00450046c0;000010002BB;500250026b0;");
    CHECK(!pump(&s, 80).nearby); /* state explicitly belongs to someone else */
    s = game();
    ally.entity = "a0";
    CHECK(pump(&s, 90).blocked == 2); /* two controls claim one seat */
    bind_players(&s, "");
    r = pump(&s, 100);
    CHECK(r.mapped == 0 && r.blocked == 2 && r.self == 32); /* one local mic */
    s.mode = VOICE_SHARED;
    s.roster.count = 0;
    r = pump(&s, 110);
    CHECK(r.blocked == 0 && !r.shared && !r.self);
    CHECK(enemy.settings[0].permissions == 31 && enemy.settings[0].volume == .8f);
}

static void apply_routes(void) {
    reset();
    voice_scene s = game();
    audio *e = &enemy.settings[0], *a = &ally.settings[0];
    voice_result r = pump(&s, 1000);
    CHECK(r.locals == 1 && r.remotes == 2 && r.local_mapped == 1 && r.mapped == 2 && r.audible == 2 && !r.errors);
    CHECK(r.bound == 0x8021 && r.self == 32 && r.team == 0x8000 && r.nearby == 1 && !r.shared);
    CHECK(close_to(e->volume, .4f) && e->permissions == 31 && a->volume == .65f && !a->volume_writes);
    for (int i = 0; i < 50; i++) pump(&s, 1100);
    CHECK(e->volume_writes == 1 && e->permission_writes == 0 && e->volume == .4f);
    e->indicator = 0;
    CHECK(pump(&s, 1279).nearby == 1 && !pump(&s, 1280).nearby);
    e->indicator = 1;
    CHECK(pump(&s, 1300).nearby == 1);
    e->muted = 1;
    listener.mic = 2;
    r = pump(&s, 1301);
    CHECK(!r.self && !r.nearby && r.audible == 1);
    e->muted = 0;
    e->indicator = 5;
    CHECK(!pump(&s, 1302).nearby);
    e->indicator = 1;
    CHECK(pump(&s, 1303).nearby == 1);
    s.dead = 1;
    r = pump(&s, 1304);
    CHECK(!r.nearby && r.team && r.blocked == 1 && e->volume == 0 && e->permissions == 16);
    s.dead = 0;
    e->indicator = 0;
    CHECK(!pump(&s, 1310).nearby && e->volume == .4f && e->permissions == 31);
    e->indicator = 1;
    s.mode = VOICE_FFA;
    r = pump(&s, 1400);
    CHECK(!r.team && r.nearby && r.blocked == 1 && a->permissions == 16 && !a->volume);
    s.roster.count = 0; /* stale sample */
    CHECK(pump(&s, 1401).blocked == 2 && !e->volume);
    s.mode = VOICE_SHARED;
    r = pump(&s, 1500);
    CHECK(r.shared == 0x8001 && !r.nearby && !r.team && !r.errors);
    CHECK(a->volume == .65f && a->permissions == 31 && e->volume == .8f && e->permissions == 31);
    s = game();
    s.roster.seats[1].team = 1; /* team change */
    CHECK(pump(&s, 1600).team == 0x8001 && e->volume == .8f);
    s.mode = VOICE_OFF;
    CHECK(!pump(&s, 1700).team && mix.count == 0);
}

static void game_changes(void) {
    reset();
    voice_scene s = game();
    audio *e = &enemy.settings[0];
    e->permissions = 0x15u; /* microphone only + text */
    pump(&s, 10);
    voice_pair *p = voice_find(&mix, &listener, &enemy);
    CHECK(p && p->requested == 0x15u && p->volume == .8f && p->gain == .5f);
    CHECK(!voice_set_volume(p, set_volume, &listener, &enemy, .6f) && e->volume == .3f);
    pump(&s, 20);
    CHECK(e->volume == .3f && e->permissions == 0x15u);
    s.dead = 1;
    pump(&s, 30);
    CHECK(!e->volume && e->permissions == 0x10u);
    CHECK(!voice_set_permissions(p, set_permissions, &listener, &enemy, 0x14u) && e->permissions == 0x10u);
    CHECK(!voice_set_volume(p, set_volume, &listener, &enemy, .2f) && e->volume == 0);
    s.mode = VOICE_SHARED;
    CHECK(pump(&s, 40).shared == 0x8001 && e->permissions == 0x14u && e->volume == .2f);
    s.mode = VOICE_TEAM;
    pump(&s, 50);
    /* Privacy change and explicit zero while this target is already silent. */
    CHECK(!voice_set_permissions(p, set_permissions, &listener, &enemy, 0x10u));
    CHECK(!voice_set_volume(p, set_volume, &listener, &enemy, 0));
    s.mode = VOICE_SHARED;
    CHECK(pump(&s, 60).shared == 0x8000 && e->permissions == 0x10u && !e->volume);
    /* A change made outside the game's setters also becomes the new base. */
    e->permissions = 0x11u;
    e->volume = .5f;
    s.mode = VOICE_TEAM;
    s.dead = 0;
    CHECK(!pump(&s, 70).nearby && e->volume == .25f && e->permissions == 0x11u);
    s.mode = VOICE_OFF;
    pump(&s, 80);
    CHECK(e->permissions == 0x11u && e->volume == .5f && !mix.count);
    CHECK(!voice_set_volume(NULL, set_volume, &listener, &enemy, .3f) && e->volume == .3f);
    CHECK(!voice_set_permissions(NULL, set_permissions, &listener, &enemy, 0) && !e->permissions);
}

static void lifecycle(void) {
    reset();
    voice_scene s = game();
    audio *e = &enemy.settings[0];
    pump(&s, 10);
    s.dead = 1;
    e->fail_set_volume = 1;
    CHECK(pump(&s, 20).errors == 1 && e->permissions == 16);
    e->fail_set_volume = 0;
    CHECK(pump(&s, 30).blocked == 1 && e->volume == 0);
    list_error = 1;
    CHECK(pump(&s, 40).errors && mix.count == 2);
    list_error = 0;
    chat[1] = NULL;
    CHECK(pump(&s, 50).errors && mix.count == 2);
    chat[1] = &listener;
    s.mode = VOICE_OFF;
    e->fail_set_permissions = 1;
    CHECK(pump(&s, 60).errors && mix.count == 1 && e->permissions == 16);
    e->fail_set_permissions = 0;
    CHECK(!pump(&s, 70).errors && !mix.count && e->volume == .8f && e->permissions == 31);
    s.mode = VOICE_TEAM;
    e->fail_permissions = 1;
    CHECK(pump(&s, 80).errors && !e->volume && e->permissions == 31);
    e->fail_permissions = 0;
    e->fail_volume = 1;
    CHECK(pump(&s, 90).errors && e->permissions == 16);
    s.dead = 0;
    e->fail_volume = 0;
    e->fail_indicator = 1;
    CHECK(pump(&s, 100).errors && e->volume == .4f && e->permissions == 31);
    e->fail_indicator = 0;
    CHECK(pump(&s, 110).nearby == 1);
    voice_forget(&mix, &enemy);
    CHECK(mix.count == 1 && !voice_find(&mix, &listener, &enemy));
    e->indicator = 0;
    e->volume = .1f;
    CHECK(!pump(&s, 120).nearby && e->volume == .05f); /* handle reuse */
    nchat = 2;
    pump(&s, 130);
    CHECK(mix.count == 1 && !voice_find(&mix, &listener, &ally));
    voice_forget(&mix, &listener);
    CHECK(!mix.count);
}

static void split(void) {
    reset();
    voice_scene s = game();
    bind_players(&s, "F00450046C0;000010002A0;500250026B0;200000000d0;");
    s.roster.count = 4;
    s.roster.seats[3] = (roster_seat){.index = 2, .flags = ROSTER_ALIVE | ROSTER_LOCAL, .team = 0, .local_user = 1};
    nchat = 4;
    guest.mic = 1;
    voice_result r = pump(&s, 10);
    CHECK(r.locals == 2 && r.remotes == 2 && r.self == 36 && r.local_mapped == 2 && r.blocked == 1);
    CHECK(mix.count == 4 && !voice_find(&mix, &listener, &guest));
    CHECK(enemy.settings[0].volume == .4f && enemy.settings[1].volume == .8f);
    CHECK(ally.settings[0].volume == .65f && !ally.settings[1].volume);
    guest.entity = "f00";
    r = pump(&s, 20);
    CHECK(r.self == 32 && r.blocked == 2 && enemy.settings[1].permissions == 16);
    CHECK(!r.errors && enemy.settings[0].permissions == 31);
}

static void sessions(void) {
    const char *ids = "F00450046C0;000010002A0;500250026B0;";
    size_t n = strlen(ids);
    voice_session session = {0};
    voice_scene *s = &session.scene;
    CHECK(voice_update(&session, VOICE_MENU, 0, ids, n, 0, 1, 100));
    voice_advance(&session, 100);
    CHECK(s->mode == VOICE_SHARED && s->blocked == 1 && s->seats == 0x8021);
    CHECK(!voice_update(&session, VOICE_MENU, 0, NULL, 0, 0, 0, 200));
    CHECK(s->blocked == 1 && !voice_between(s, 5, 0).gain);
    CHECK(voice_update(&session, VOICE_TEAM, 0, ids, n, 0, 1, 300));
    s->roster.count = 1;
    voice_advance(&session, 300);
    CHECK(s->mode == VOICE_SHARED && !session.playing); /* waiting */
    s->roster = game().roster;
    voice_advance(&session, 310);
    CHECK(s->mode == VOICE_TEAM && session.playing); /* late join */
    CHECK(!voice_update(&session, VOICE_TEAM, 1, ids, n, 0, 1, 320));
    CHECK(voice_update(&session, VOICE_TEAM, 1, ids, n, 32, 0, 330));
    CHECK(!voice_between(s, 5, 0).gain && voice_between(s, 5, 15).gain == 1);
    CHECK(!voice_update(&session, VOICE_TEAM, 0, NULL, 0, 0, 0, 340));
    CHECK(s->dead == 32 && s->seats == 0x8021);
    voice_advance(&session, 340 + VOICE_FRESH_MS + 1);
    CHECK(!s->roster.count && s->mode == VOICE_TEAM && !voice_between(s, 5, 0).gain);
    voice_advance(&session, 330 + VOICE_BINDING_MS + 1);
    CHECK(!s->seats && s->mode == VOICE_TEAM);
    CHECK(voice_update(&session, VOICE_SHARED, 1, ids, n, 0, 1, 3000));
    voice_advance(&session, 3000);
    CHECK(s->mode == VOICE_SHARED && !voice_between(s, 5, 0).gain && voice_between(s, 5, 15).gain);
    CHECK(voice_update(&session, VOICE_FFA, 0, ids, n, 0, 0, 4000));
    voice_advance(&session, 4000);
    CHECK(s->mode == VOICE_SHARED && !session.playing);
    voice_advance(&session, 12000);
    CHECK(s->mode == VOICE_FFA && session.playing); /* missing reader */
    CHECK(voice_update(&session, VOICE_TEAM, 1, ids, n, 0, 0, 12100));
    voice_advance(&session, 12100);
    CHECK(s->mode == VOICE_TEAM && session.playing);
    CHECK(voice_update(&session, VOICE_OFF, 0, "", 0, 0, 0, 12200));
    voice_advance(&session, 12200);
    CHECK(s->mode == VOICE_OFF && !s->seats && !session.playing);
}

static void blocks(void) {
    voice_scene s = game();
    reset();
    audio *e = &enemy.settings[0], *a = &ally.settings[0];
    CHECK(pump(&s, 1).nearby == 1);
    s.blocked = 0x8001;
    voice_result r = pump(&s, 2);
    CHECK(!r.nearby && !r.team && !r.audible && r.blocked == 2 && r.self == 32);
    CHECK(!e->volume && !a->volume && e->permissions == 16 && a->permissions == 16);
    s.mode = VOICE_SHARED;
    CHECK(!pump(&s, 3).shared && !a->volume && !e->volume);
    s.seats = 0;
    s.blocked = 0;
    CHECK(pump(&s, 4).blocked == 2 && !a->volume && !e->volume);
    s.seats = 0x8021;
    s.blocked = 1;
    a->muted = 1;
    CHECK(!pump(&s, 5).shared && a->volume == .65f && a->muted && !e->volume);
    a->muted = 0;
    CHECK(pump(&s, 6).shared == 0x8000);
    s.mode = VOICE_FFA;
    CHECK(!pump(&s, 7).nearby && !e->volume);
    s.blocked = 0;
    CHECK(pump(&s, 8).nearby == 1 && e->permissions == 31 && e->volume == .4f);
    s.blocked = 1;
    CHECK(pump(&s, 9).blocked == 2);
    s.mode = VOICE_OFF;
    CHECK(!pump(&s, 10).errors && !mix.count && e->volume == .8f && a->volume == .65f);
}

static void full_party(void) {
    reset();
    voice_scene s = {0};
    s.mode = VOICE_TEAM;
    s.seats = 65535;
    member people[ROSTER_SEATS] = {0};
    nchat = nep = s.roster.count = ROSTER_SEATS;
    surveys = 0;
    for (int i = 0; i < ROSTER_SEATS; i++) {
        s.id[i].endpoint[0] = (unsigned)i + 1;
        people[i].local = i == 9;
        people[i].device = &people[i];
        people[i].settings[0] = (audio){.permissions = 31, .volume = 1, .indicator = 1};
        people[i].mic = 1;
        chat[ROSTER_SEATS - i - 1] = &people[i];
        ep[i] = (member){.device = &people[i], .endpoint = (unsigned short)(i + 1)};
        endpoints[i] = &ep[i];
        s.roster.seats[i] = (roster_seat){.index = i, .flags = ROSTER_ALIVE | (i == 9 ? ROSTER_LOCAL : 0),
                                        .team = i % 2};
    }
    voice_result r = pump(&s, 100);
    CHECK(!r.errors && r.bound == 65535 && r.self == 512 && r.mapped == 15);
    CHECK(r.nearby == 0x5555 && r.team == (0xaaaa ^ 512) && r.audible == 15 && !r.blocked);
    CHECK(surveys == 1 && mix.count == 15);
    s.blocked = 0x1550;
    r = pump(&s, 200);
    CHECK(surveys == 2 && r.blocked == 5 && r.nearby == 0x4005 && r.audible == 10);
    s.mode = VOICE_OFF;
    CHECK(!pump(&s, 300).errors && !mix.count);
    reset();
}

#ifdef _WIN32
/* Reflect the menu's object property and methods without a game/UE4SS. */
typedef struct { uint16_t size, offset; uint8_t count; } method;
static method can_toggle = {1, 0, 1}, toggle = {0, UINT16_MAX, 0}, talking = {1, 0, 1}, is_muted = {1, 0, 1};
static int model, state, replacement, width = sizeof(void *), switches, allowed = 1, muted_now;
static void *current = &state, *expired;
static void *weak(ue_weak *key, const void *p) { *key = (uintptr_t)p; return key; }
static void *get(const ue_weak *key) { void *p = (void *)(uintptr_t)*key; return p == expired ? NULL : p; }
static const uint16_t *size_of(const void *fn) { return &((const method *)fn)->size; }
static const uint16_t *offset(const void *fn) { return &((const method *)fn)->offset; }
static const uint8_t *args(const void *fn) { return &((const method *)fn)->count; }
static const int *element(const void *prop) { CHECK(prop == &current); return &width; }
static void *const *value(void *prop, const void *vm, int i) {
    CHECK(vm == &model && prop == &current && i == 0);
    return &current;
}
static void *lookup(void *vm, const wchar_t *name) {
    CHECK(vm == &model);
    if (!wcscmp(name, L"PlayerState")) return &current;
    if (!wcscmp(name, L"IsMuted")) return &is_muted;
    if (!wcscmp(name, L"IsTalking")) return &talking;
    if (!wcscmp(name, L"CanToggleMute")) return &can_toggle;
    if (!wcscmp(name, L"ToggleMute")) return &toggle;
    return NULL;
}
static void call(void *vm, void *fn, void *out) {
    CHECK(vm == &model);
    if (fn == &toggle) {
        CHECK(!out && allowed && current == &state);
        switches++; muted_now = !muted_now;
    } else {
        *(unsigned char *)out = (unsigned char)(fn == &is_muted ? muted_now : fn == &can_toggle ? allowed : fn == &talking);
    }
}
static void menu(void) {
    ue_getters.weak = weak; ue_getters.get = get; ue_getters.call = call;
    ue_getters.fn = lookup; ue_getters.size = size_of; ue_getters.ret = offset; ue_getters.nargs = args;
    hud_properties.prop = lookup; hud_properties.width = element; hud_properties.object = value;
    voice_row rows[ROSTER_SEATS] = {0};
    voice_result r = {0};
    voice_entry entries[2] = {0};
    weak(&entries[0].player, &replacement);
    weak(&entries[0].model, &replacement);
    weak(&entries[1].player, &state);
    weak(&entries[1].model, &model);
    CHECK(voice_model(entries, 2, &state) == &model && !voice_model(entries, 1, &state));
    expired = &model;
    CHECK(!voice_model(entries, 2, &state));
    expired = NULL;
    voice_row *p = rows + 3;
    width = 1;
    CHECK(!voice_row_bind(p, &model, &state));
    width = sizeof(void *);
    talking.count = 2;
    CHECK(!voice_row_bind(p, &model, &state));
    talking.count = 1;
    CHECK(voice_row_bind(p, &model, &state));
    voice_menu_speakers(rows, 8, 0, &r);
    CHECK(r.self == 8 && r.shared == 0);
    r.self = 0;
    voice_menu_speakers(rows, 0, 8, &r);
    CHECK(!r.shared);
    r.bound = 8;
    voice_menu_speakers(rows, 0, 0, &r);
    CHECK(!r.shared);
    r.bound = 0;
    voice_menu_speakers(rows, 0, 0, &r);
    CHECK(r.shared == 8);
    muted_now = 1;
    voice_row_block(p, 1);
    voice_row_block(p, 0);
    CHECK(!switches && muted_now && !voice_row_speaking(p)); /* pre-existing */
    muted_now = allowed = 0;
    voice_row_block(p, 1);
    CHECK(!switches);
    allowed = 1;
    toggle.count = 1;
    voice_row_block(p, 1);
    CHECK(!switches);
    toggle.count = 0;
    voice_row_block(p, 1);
    voice_row_block(p, 1);
    CHECK(switches == 1 && muted_now && p->muted_here);
    voice_row moved = {0};
    CHECK(voice_row_restore(&moved, rows, &model, &state) && moved.muted_here);
    current = &replacement;
    voice_row_block(&moved, 0);
    CHECK(switches == 1 && !voice_row_speaking(&moved));
    current = &state;
    expired = &model;
    voice_row_block(&moved, 0);
    CHECK(switches == 1 && !voice_row_speaking(&moved));
    expired = NULL;
    voice_row_block(&moved, 0);
    CHECK(switches == 2 && !muted_now && !moved.muted_here && voice_row_speaking(&moved));
    CHECK(voice_row_restore(&moved, rows, NULL, NULL) && !moved.state);
}
#endif

int main(void) {
    identities();
    distances();
    mapping();
    apply_routes();
    game_changes();
    lifecycle();
    split();
    sessions();
    blocks();
    full_party();
#ifdef _WIN32
    menu();
#endif
    printf("fireteam voice: %d checks passed\n", checks);
    return 0;
}
