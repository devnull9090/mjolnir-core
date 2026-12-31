/*
 * MJOLNIR Lobby, native half.
 *
 * UI: gives a widget made from Lua a click handler. UE4SS's Lua cannot bind
 * a dynamic delegate, and a CommonUI button reports a click only through its
 * OnButtonBaseClicked delegate: the click path is native, so hooking the
 * button's own functions sees nothing (docs/multiplayer_menu.md). This binds
 * that delegate to a function the Lua side can hook, through the engine's own
 * FMulticastDelegateProperty::AddDelegate, which UE4SS exports along with the
 * FName and FWeakObjectPtr constructors it needs.
 *
 * Lua has no C API here (UE4SS does not export it), so requests arrive as a
 * file: package.loadlib(dll, "mjolnir_lobby_bind") reads native\lobby_request.txt,
 * one binding per line,
 *
 *     <widget address> <delegate property> <target address> <target function>
 *
 * addresses in decimal (UObject:GetAddress()), and writes one result line per
 * request to native\lobby_reply.txt. It runs on the game thread, inside the
 * Lua call that asked for it.
 */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <xinput.h>
#pragma comment(lib, "xinput.lib")
#include <ctype.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <intrin.h>
#include <tlhelp32.h>
#include <io.h>
#include <fcntl.h>
#include "jip_core.h"
#include "teams_core.h"

typedef void *(__fastcall *fname_ctor_t)(void *self, const wchar_t *name, int find_type, void *unused);
typedef void *(__fastcall *fweak_ctor_t)(void *self, const void *object);
typedef void *(__fastcall *get_property_t)(void *object, const wchar_t *name);
typedef void(__fastcall *add_delegate_t)(const void *property, void *delegate_by_ref, void *parent, void *value);

static fname_ctor_t fname_ctor;
static fweak_ctor_t fweak_ctor;
static get_property_t get_property;
static add_delegate_t add_delegate;
static char dir[MAX_PATH];

enum { FNAME_ADD = 1 };

/* The one-time code searches, run on a worker thread (scans_worker, at the
   end of this file). Each pass of a search reads the whole simulation DLL's
   code (about 6 ms) or the exe's (about 110 ms). The mod's start ran nine of
   the exe's on the game thread (mjolnir_fireteam_open, 1.2 s, and the first
   keep_lobby, 0.11 s); the first pass of the games loop, the first bot start
   and the simulation's first tick ran more (2026-11-09, PC 1: 121 ms at the
   main menu, 24 ms at the first bot start, 130 ms on the simulation thread).
   The worker only reads; every patch and hook is still made by the thread
   that made it before, once the address is published. The exe's come first:
   the worker starts when the mod loads (mjolnir_scans_start), five seconds
   before the mod's start asks for them. */
enum {
    SCAN_PRESENCE,
    SCAN_ONLINE_TICK,
    SCAN_GDK_INVITE,
    SCAN_GDK_TICK,
    SCAN_LEAVE_SESSION,
    SCAN_EAC_DISABLED,
    SCAN_SOLO_SESSION,
    SCAN_PRE_LOGIN,
    SCAN_PAWN_BEGIN_PLAY,
    SCAN_NOTIFY_BEGIN_PLAY,
    SCAN_PRE_CLIENT_TRAVEL,
    SCAN_EXE_OBJECT_PLAY,
    SCAN_TRACKER_TEST,
    SCAN_SIM_SEND,
    SCAN_MAIN_TICK,
    SCAN_MAIN_TICK_PATCHED,
    SCAN_LIFE_CYCLE,
    SCAN_SIM_SESSIONS,
    SCAN_PUBLISH_AT,
    SCAN_PLAYER_NEW,
    SCAN_MACHINES_UPDATE,
    SCAN_MACHINE_ID,
    SCAN_GAME_END,
    SCAN_END_CHECK,
    SCAN_HS_EVALUATE,
    SCAN_AI_PLACE_GATE,
    SCAN_TAG_TABLE_STORE,
    SCAN_SEGMENT_DECODE,
    SCAN_AI_UNIT_TEAM,
    SCAN_LIFT_SET_VELOCITY,
    SCAN_LG_ADD,
    SCAN_LG_REMOVE,
    SCAN_LG_WALK,
    SCAN_LG_WALK5,
    SCAN_ENDPOINT_DESTROYED,
    SCAN_CHANNEL_CLOSE,
    SCAN_PROPS_REG,
    SCAN_VIEW_SET_MODE,
    SCAN_VIEW_KILL,
    SCAN_MV_BUILD,
    SCAN_DEATH_GATE,
    SCAN_DEATH_RECORD,
    SCAN_COUNT
};
static void scans_start(void);
static int scan_ready(int id);
static int scans_ready_all(void);
static unsigned char *scan_get(int id, int *hits);
static void lg_travel_note(void); /* listener_guard.h */
static void audio_block_forget(void);

static unsigned pe_timestamp_of(const unsigned char *base) {
    if (!base) return 0;
    __try {
        const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
        if (dos->e_magic != IMAGE_DOS_SIGNATURE) return 0;
        const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
        if (nt->Signature != IMAGE_NT_SIGNATURE) return 0;
        return nt->FileHeader.TimeDateStamp;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

static int is_cu5_exe(void) {
    static LONG state = -1;
    LONG s = InterlockedCompareExchange(&state, 0, 0);
    if (s >= 0) return (int)s;
    unsigned ts = pe_timestamp_of((const unsigned char *)GetModuleHandleA(NULL));
    if (!ts) return 0;
    /* Steam CU5, Steam 27436018, Game Pass CU5 1174353 */
    s = (ts == 0x8b756d3eu || ts == 0x0d7796c2u || ts == 0xf254a089u) ? 1 : 0;
    InterlockedExchange(&state, s);
    return (int)s;
}

static int is_cu5_sim(void) {
    static LONG state = -1;
    LONG s = InterlockedCompareExchange(&state, 0, 0);
    if (s >= 0) return (int)s;
    const unsigned char *sim = (const unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    unsigned ts = pe_timestamp_of(sim);
    if (!ts) return 0;
    /* Steam CU5, Steam 27436018, Game Pass CU5 1174353 (the same code as 27436018) */
    s = (ts == 0x6b0f0a65u || ts == 0x6b21bb78u || ts == 0x6b21bd9au) ? 1 : 0;
    InterlockedExchange(&state, s);
    return (int)s;
}

static size_t sim_session_stride(void) { return is_cu5_sim() ? 0x5ae78u : 0x5b9e8u; }
static size_t sim_session_life_off(void) { return is_cu5_sim() ? 0x5a8f0u : 0x5b460u; }
static size_t sim_session_own_off(void) { return is_cu5_sim() ? 0x4104u : 0x3e04u; }
static size_t sim_member_stride(void) { return is_cu5_sim() ? 0xc8u : 0xb0u; }
static size_t sim_member_cfg_size(void) { return is_cu5_sim() ? 0xa8u : 0x90u; }
static size_t sim_member_team_off(void) { return is_cu5_sim() ? 0xc0u : 0xa8u; }
static size_t sim_member_desired_off(void) { return is_cu5_sim() ? 0x9eu : 0x86u; }
static size_t sim_session_players_param_off(void) { return is_cu5_sim() ? 0x4858u : 0x44f8u; }
static size_t sim_session_players_flag_off(void) { return is_cu5_sim() ? 0x48d8u : 0x4578u; }
static size_t sim_session_players_present_off(void) { return is_cu5_sim() ? 0x48e0u : 0x4580u; }
static size_t sim_session_players_hdr_off(void) { return is_cu5_sim() ? 0x48e4u : 0x4584u; }
static size_t sim_session_players_list_off(void) { return is_cu5_sim() ? 0x4958u : 0x45f8u; }
static size_t sim_session_players_dirty_off(void) { return is_cu5_sim() ? 0x4888u : 0x4528u; }
static size_t sim_session_mode_flag_off(void) { return is_cu5_sim() ? 0x4690u : 0x4330u; }
static size_t sim_session_mode_val_off(void) { return is_cu5_sim() ? 0x4698u : 0x4338u; }
static size_t sim_session_map_param_off(void) { return is_cu5_sim() ? 0x46a0u : 0x4340u; }
static size_t sim_session_gv_flag_off(void) { return is_cu5_sim() ? 0x6908u : 0x63c0u; }
static size_t sim_session_gv_present_off(void) { return is_cu5_sim() ? 0x6910u : 0x63c8u; }
static size_t sim_session_gv_data_off(void) { return is_cu5_sim() ? 0x6914u : 0x63ccu; }
static size_t sim_session_gv_teams_off(void) { return is_cu5_sim() ? 0x18cu : 0x2bcu; }
static size_t sim_session_mv_flag_off(void) { return is_cu5_sim() ? 0x30210u : 0x2fcc8u; }
static size_t sim_session_mv_val_off(void) { return is_cu5_sim() ? 0x30218u : 0x2fcd0u; }
static size_t sim_session_mv_data_off(void) { return is_cu5_sim() ? 0x30223u : 0x2fcdbu; }
static size_t sim_session_param_list_off(void) { return is_cu5_sim() ? 0x4450u : 0x40f0u; }
static size_t sim_param_list_entries_off(void) { return is_cu5_sim() ? 0x56380u : 0x57238u; }
static int sim_param_count(void) { return is_cu5_sim() ? 0x22 : 0x25; }
static size_t sim_g_end_flag_off(void) { return is_cu5_sim() ? 0x1e544u : 0x1ebccu; }
static size_t sim_g_end_init_off(void) { return is_cu5_sim() ? 0x1e538u : 0x1ebc0u; }
static size_t sim_player_stride(void) { return is_cu5_sim() ? 0x500u : 0x4b0u; }
static size_t sim_player_team_off(void) { return is_cu5_sim() ? 0x4f4u : 0x4a4u; }
static size_t sim_channel_state_off(void) { return is_cu5_sim() ? 0x110cu : 0x10ccu; }

/* The directory this DLL sits in, with a trailing backslash. Every export
   asks for it first, so this also starts the code searches' worker thread
   (scans_start) on the DLL's first call, never in DllMain. */
static void find_dir(void) {
    HMODULE self = NULL;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCSTR)&find_dir, &self);
    GetModuleFileNameA(self, dir, sizeof dir);
    char *slash = strrchr(dir, '\\');
    if (slash) slash[1] = 0;
    scans_start();
}

static int resolve(void) {
    if (add_delegate) return 1;
    HMODULE ue4ss = GetModuleHandleA("UE4SS.dll");
    if (!ue4ss) return 0;
    fname_ctor = (fname_ctor_t)GetProcAddress(ue4ss, "??0FName@Unreal@RC@@QEAA@PEB_WW4EFindName@12@PEAX@Z");
    fweak_ctor = (fweak_ctor_t)GetProcAddress(ue4ss, "??0FWeakObjectPtr@Unreal@RC@@QEAA@PEBVUObject@12@@Z");
    get_property = (get_property_t)GetProcAddress(ue4ss, "?GetPropertyByNameInChain@UObject@Unreal@RC@@QEAAPEAVFProperty@23@PEB_W@Z");
    add_delegate = (add_delegate_t)GetProcAddress(
        ue4ss, "?AddDelegate@FMulticastDelegateProperty@Unreal@RC@@QEBAXV?$TScriptDelegate@UFWeakObjectPtr@Unreal@RC@@@23@PEAVUObject@23@PEAX@Z");
    return fname_ctor && fweak_ctor && get_property && add_delegate;
}

/* One binding; returns a short status for the reply file. */
static const char *bind_one(unsigned long long widget, const char *property, unsigned long long target,
                            const char *function) {
    wchar_t wprop[128], wfunc[128];
    if (!widget || !target) return "null object";
    if (MultiByteToWideChar(CP_UTF8, 0, property, -1, wprop, 128) <= 0) return "bad property name";
    if (MultiByteToWideChar(CP_UTF8, 0, function, -1, wfunc, 128) <= 0) return "bad function name";
    void *prop = get_property((void *)widget, wprop);
    if (!prop) return "no such property";
    /* TScriptDelegate<FWeakObjectPtr>: the object (index, serial) then the
       function's FName (comparison index, number), 16 bytes. Passed by value
       in the C++ signature, which the x64 ABI turns into a pointer to a copy. */
    __declspec(align(8)) unsigned char delegate[16];
    memset(delegate, 0, sizeof delegate);
    fweak_ctor(delegate, (const void *)target);
    fname_ctor(delegate + 8, wfunc, FNAME_ADD, NULL);
    __declspec(align(8)) unsigned char copy[16];
    memcpy(copy, delegate, sizeof copy);
    add_delegate(prop, copy, (void *)widget, NULL);
    return "ok";
}

/*
 * The fireteam cap (docs/fireteam_join_and_cap.md). A co-op fireteam stops at
 * four in three places this can reach from inside the process:
 *
 *   PlayFab lobby   the host asks for maxMemberCount 4, the first field of the
 *                   PFLobbyCreateConfiguration it passes PFMultiplayerCreateAndJoinLobby
 *   PlayFab Party   the network is created with the ini's MaxUserCount 4 and
 *                   MaxDeviceCount 4 (PartyNetworkConfiguration, PartyCreateNewNetwork)
 *   Steam presence  the session made after a PlayFab join is given
 *                   NumPublicConnections = NumPrivateConnections = 4, literals
 *
 * The two PlayFab calls go through the exe's import table, so an IAT slot found
 * by import name swaps each for a wrapper that raises the numbers on the way
 * past (the method tools/pe/lobby_size_hook.py proved from outside). The
 * literals are found by a byte pattern, never a fixed address, and refused if
 * it does not match exactly once. The Unreal GameSession's MaxPlayers is raised
 * from Lua (MJOLNIRLobby). The simulation holds 16 players.
 *
 * package.loadlib(dll, "mjolnir_fireteam_open") reads the size from
 * native\fireteam_request.txt (default 16) and logs to native\fireteam.log.
 * Installing twice is harmless.
 *
 * The host's MAX PLAYERS (mjolnir_lobby_max) narrows only the PlayFab lobby:
 * Party and the presence session stay at the fireteam size, and the lobby
 * turns away anyone past the host's choice, however they join.
 */
#define FIRETEAM_DEFAULT 16
#define FIRETEAM_MAX 32

typedef long(__stdcall *create_join_lobby_t)(void *, void *, void *, void *, void *, void *);
typedef long(__stdcall *create_network_t)(void *, void *, void *, unsigned, void *, void *, void *, void *, void *);

static create_join_lobby_t real_create_join_lobby;
static create_network_t real_create_network;
static unsigned fireteam_size = FIRETEAM_DEFAULT;
/* The host's MAX PLAYERS, 0 until it chooses one. */
static volatile LONG lobby_max;
#define LOBBY_MIN 2

static void fireteam_log(const char *fmt, ...) {
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sfireteam.log", dir);
    FILE *f = fopen(path, "a");
    if (!f) return;
    SYSTEMTIME t;
    GetLocalTime(&t);
    fprintf(f, "%02d:%02d:%02d ", t.wHour, t.wMinute, t.wSecond);
    va_list args;
    va_start(args, fmt);
    vfprintf(f, fmt, args);
    va_end(args);
    fputc('\n', f);
    fclose(f);
}

/* Timing with QueryPerformanceCounter. */
static LONGLONG qpc_now(void) {
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return t.QuadPart;
}

static double qpc_ms(LONGLONG since) {
    LARGE_INTEGER frequency;
    QueryPerformanceFrequency(&frequency);
    return (double)(qpc_now() - since) * 1000.0 / (double)frequency.QuadPart;
}

static unsigned at_least(unsigned value, unsigned floor) { return value < floor ? floor : value; }

/* What the game itself last asked for on its own lobby, before any rewrite
   for a public game: the membership lock (0 open, 1 locked) and the session
   flags ("_flags"); -1 until seen. Going private puts these back, so a game
   made private mid-match is closed the way the game closed it
   (post_join_state). A new lobby starts open with the flags it is created
   with. */
static volatile LONG game_lock = -1;
static volatile LONG game_flags = -1;

static void note_game_flags(const char *const *keys, const char *const *values, unsigned count) {
    for (unsigned i = 0; keys && values && i < count && i < 64; i++)
        if (keys[i] && values[i] && strcmp(keys[i], "_flags") == 0)
            InterlockedExchange(&game_flags, (LONG)strtoul(values[i], NULL, 10));
}

/* PFMultiplayerCreateAndJoinLobby(handle, creator, createConfiguration,
   joinConfiguration, asyncContext, lobby). The configuration is the caller's;
   its first field is maxMemberCount. */
static void track_lobby(void *lobby, const char *how);
static int in_image(const void *p);
static void drop_held_world(const char *why);

/* The exe return addresses on the caller's stack, as " rva rva ...": who asked. */
#define CALLER_STACK (24 * 12 + 1)
static void caller_stack(char *line) {
    void *frames[24];
    USHORT n = RtlCaptureStackBackTrace(1, 24, frames, NULL);
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    size_t at = 0;
    for (USHORT i = 0; i < n && at + 12 < CALLER_STACK; i++) {
        if (!in_image(frames[i])) continue;
        at += (size_t)snprintf(line + at, CALLER_STACK - at, " %llx", (unsigned long long)((unsigned char *)frames[i] - base));
    }
    line[at] = 0;
}

static long __stdcall hook_create_join_lobby(void *handle, void *creator, void *config, void *join, void *context,
                                            void *lobby) {
    if (config) {
        unsigned *max_members = (unsigned *)config;
        unsigned chosen = (unsigned)lobby_max;
        unsigned size = chosen ? chosen : at_least(*max_members, fireteam_size);
        fireteam_log("lobby: maxMemberCount %u -> %u%s", *max_members, size, chosen ? " (the host's MAX PLAYERS)" : "");
        *max_members = size;
    }
    /* PFLobbyCreateConfiguration: maxMemberCount, ownerMigrationPolicy,
       accessPolicy, searchPropertyCount (+12), keys (+16), values (+24),
       lobbyPropertyCount (+32), keys (+40), values (+48). */
    if (config) {
        __try {
            const unsigned char *c = (const unsigned char *)config;
            char line[CALLER_STACK];
            caller_stack(line);
            fireteam_log("lobby: create, access policy %u, owner migration %u, from%s", *(const unsigned *)(c + 8),
                         *(const unsigned *)(c + 4), line);
            for (int group = 0; group < 2; group++) {
                unsigned count = *(const unsigned *)(c + 12 + group * 20);
                const char *const *keys = *(const char *const *const *)(c + 16 + group * 24);
                const char *const *values = *(const char *const *const *)(c + 24 + group * 24);
                for (unsigned i = 0; keys && i < count && i < 64; i++)
                    fireteam_log("lobby: create %s property %s = %.200s", group ? "lobby" : "search",
                                 keys[i] ? keys[i] : "?", values && values[i] ? values[i] : "");
                if (group) {
                    InterlockedExchange(&game_lock, 0);
                    note_game_flags(keys, values, count);
                }
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("lobby: create configuration unreadable");
        }
    }
    long hr = real_create_join_lobby(handle, creator, config, join, context, lobby);
    if (hr >= 0 && lobby) track_lobby(*(void **)lobby, "created");
    return hr;
}

/* PartyCreateNewNetwork(handle, localUser, networkConfiguration, regionCount,
   regionList, initialInvitationConfiguration, asyncIdentifier,
   networkDescriptor, appliedInitialInvitationIdentifier). PartyNetworkConfiguration:
   maxUserCount, maxDeviceCount, maxUsersPerDeviceCount, maxDevicesPerUserCount,
   maxEndpointsPerDeviceCount, directPeerConnectivityOptions (uint32 each). The
   ini ships 4, 4, 2, 1, 3; the log line confirms the order on a real call. */
/* A test copy of the game started by tools/remote/instances.mjs, which sets
   MJOLNIR_INSTANCE: several copies on one PC, signed in to one account. */
static int test_instance(void) {
    static int known = -1;
    if (known < 0) {
        char value[16];
        known = GetEnvironmentVariableA("MJOLNIR_INSTANCE", value, sizeof value) > 0;
    }
    return known;
}

static long __stdcall hook_create_network(void *handle, void *user, void *config, unsigned region_count, void *regions,
                                          void *invitation, void *context, void *descriptor, void *applied) {
    if (config) {
        unsigned *c = (unsigned *)config;
        char line[CALLER_STACK];
        caller_stack(line);
        fireteam_log("party: new network asked from%s", line);
        fireteam_log("party: users %u devices %u users/device %u devices/user %u endpoints/device %u (options %u)", c[0],
                     c[1], c[2], c[3], c[4], c[5]);
        c[0] = at_least(c[0], fireteam_size);
        c[1] = at_least(c[1], fireteam_size);
        /* The per-device limits stay as shipped: raising users/device to 4 and
           endpoints/device to 5 made every remote join time out, guests or not. */
        /* Test copies share one account, so the network has to take one user
           on several devices; shipped, a user is on one device only. */
        if (test_instance()) c[3] = at_least(c[3], fireteam_size);
        fireteam_log("party: users %u devices %u devices/user %u", c[0], c[1], c[3]);
    }
    return real_create_network(handle, user, config, region_count, regions, invitation, context, descriptor, applied);
}

/* Whether this is the Xbox app's (Game Pass) build, which loads the GDK
   build of PlayFab's DLL. */
static int xbox_build(void) { return GetModuleHandleA("PlayFabMultiplayerGDK.dll") != NULL; }

/* The exe's import address table slot for `name` from `dll`, or NULL. */
/* The Xbox app's exe imports the same PlayFab and Party functions from the
   GDK builds of their DLLs (docs/game_pass.md); the Steam names are the ones
   this file asks for. */
static const char *store_dll(const char *dll) {
    if (GetModuleHandleA(dll)) return dll;
    if (_stricmp(dll, "PlayFabMultiplayerWin.dll") == 0) return "PlayFabMultiplayerGDK.dll";
    if (_stricmp(dll, "PartyWin.dll") == 0) return "Party.dll";
    return dll;
}

static void **iat_slot(const char *dll, const char *name) {
    dll = store_dll(dll);
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_DATA_DIRECTORY imports = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!imports.VirtualAddress) return NULL;
    for (IMAGE_IMPORT_DESCRIPTOR *d = (IMAGE_IMPORT_DESCRIPTOR *)(base + imports.VirtualAddress); d->Name; d++) {
        if (_stricmp((const char *)(base + d->Name), dll) != 0) continue;
        IMAGE_THUNK_DATA64 *names =
            (IMAGE_THUNK_DATA64 *)(base + (d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk));
        IMAGE_THUNK_DATA64 *slots = (IMAGE_THUNK_DATA64 *)(base + d->FirstThunk);
        for (; names->u1.AddressOfData; names++, slots++) {
            if (IMAGE_SNAP_BY_ORDINAL64(names->u1.Ordinal)) continue;
            IMAGE_IMPORT_BY_NAME *by_name = (IMAGE_IMPORT_BY_NAME *)(base + names->u1.AddressOfData);
            if (strcmp((const char *)by_name->Name, name) == 0) return (void **)&slots->u1.Function;
        }
    }
    return NULL;
}

/* Point an IAT slot at `hook`, keeping the original once. */
static const char *swap_import(const char *dll, const char *name, void *hook, void **original) {
    void **slot = iat_slot(dll, name);
    if (!slot) return "import not found";
    if (*slot == hook) return "already hooked";
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    *original = *slot;
    *slot = hook;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

/* The presence session's literals: mov dword [rbp-58h], 4 / mov dword [rbp-54h], 4,
   then the flag stores that follow them (exe RVA 0x6f2007b on CU4). */
static const unsigned char PRESENCE[] = {0xC7, 0x45, 0xA8, 0x04, 0x00, 0x00, 0x00, 0xC7, 0x45, 0xAC, 0x04, 0x00,
                                         0x00, 0x00, 0xC6, 0x45, 0xBA, 0x01, 0x66, 0xC7, 0x45, 0xB7, 0x01, 0x01};
/* Either the shipped 4s or an earlier patch in the immediates. */
static const unsigned char PRESENCE_MASK[] = {1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};

static const char *patch_presence(void) {
    if (xbox_build()) return "not in the Xbox app's build (docs/game_pass.md)";
    int hits;
    unsigned char *found = scan_get(SCAN_PRESENCE, &hits);
    if (found && found[3] == 0) found = NULL, hits = 0;
    if (!found) {
        static char why[64];
        snprintf(why, sizeof why, "pattern matched %d times, left alone", hits);
        return why;
    }
    if (found[3] == fireteam_size && found[10] == fireteam_size) return "already patched";
    DWORD old;
    if (!VirtualProtect(found, sizeof PRESENCE, PAGE_EXECUTE_READWRITE, &old)) return "VirtualProtect failed";
    found[3] = (unsigned char)fireteam_size;
    found[10] = (unsigned char)fireteam_size;
    VirtualProtect(found, sizeof PRESENCE, old, &old);
    FlushInstructionCache(GetCurrentProcess(), found, sizeof PRESENCE);
    return "patched";
}

/*
 * The games list (docs/multiplayer_servers.md). Three things the Lua side
 * cannot do itself:
 *
 *   the lobby's connection string  PFLobbyGetConnectionString on the lobby the
 *                                  game created or joined last, tracked by the
 *                                  import hooks
 *   joining by one                 the game's own Steam "join game" handler
 *                                  (GameRichPresenceJoinRequested_t), fed the
 *                                  string on the online thread. A connect
 *                                  string without "SteamConnectIP=" goes to
 *                                  PlayFab whole as CONNECTIONSTRING, the way
 *                                  a Steam invite's does
 *   the hub                        HTTPS on a worker thread, with the key the
 *                                  launcher paired
 *
 * Requests arrive as files, like the others: native\join_request.txt,
 * native\hub_request.txt. Replies: native\lobby_connection.txt,
 * native\join_reply.txt, native\hub_reply_<id>.txt.
 */
typedef long(__stdcall *join_lobby_t)(void *, void *, const char *, void *, void *, void *);
typedef long(__stdcall *lobby_leave_t)(void *, void *, void *);
typedef long(__stdcall *get_connection_string_t)(void *, const char **);
typedef long(__stdcall *get_membership_lock_t)(void *, int *);
typedef long(__stdcall *get_max_members_t)(void *, unsigned *);

static join_lobby_t real_join_lobby;
static lobby_leave_t real_lobby_leave;
static void *volatile current_lobby;
/* Whether current_lobby is one this game created: only its owner can resize it. */
static volatile LONG lobby_owned;

static void track_lobby(void *lobby, const char *how) {
    current_lobby = lobby;
    InterlockedExchange(&lobby_owned, strcmp(how, "created") == 0);
    fireteam_log("lobby: %s %p", how, lobby);
}

static void mjolnir_set_join_time(void);
static void hold_anti_cheat_kick(int on);

/* The connection string mjolnir_join last queued: the anti-cheat kick is held
   off only for the lobby it leads to. An official session's join is a
   different string, so its shipped kick stays. */
static char mjolnir_join_connect[4096];

static int joining_our_lobby(const char *connection) {
    return connection && mjolnir_join_connect[0] && strcmp(connection, mjolnir_join_connect) == 0;
}

/* PFMultiplayerJoinLobby(handle, newMember, connectionString, joinConfiguration,
   asyncContext, lobby). */
static long __stdcall hook_join_lobby(void *handle, void *member, const char *connection, void *config, void *context,
                                     void *lobby) {
    fireteam_log("lobby: joining by a connection string of %u characters",
                 connection ? (unsigned)strlen(connection) : 0u);
    long hr = real_join_lobby(handle, member, connection, config, context, lobby);
    fireteam_log("lobby: PFMultiplayerJoinLobby returned 0x%08lx", (unsigned long)hr);
    if (hr >= 0 && lobby) {
        track_lobby(*(void **)lobby, "joined");
        int ours = joining_our_lobby(connection);
        if (ours) mjolnir_set_join_time();
        hold_anti_cheat_kick(ours);
        if (ours) fireteam_log("session: joined a MJOLNIR lobby: the anti-cheat kick is held off");
    }
    return hr;
}

/* PFLobbyLeave(lobby, localUser, asyncContext). A match started with the host
   alone leaves the lobby, so nobody can join it (2026-10-02); the call chain
   is logged, as exe RVAs, to find where the game decides that. */
static volatile LONG keep_lobby;
/* Set on the thread running Online Services' LeaveSession (hook_leave_session):
   the leave a solo start asks for. Only that one is refused. The game's own
   leave on the way back to the menu (exe 0x7abf235, the online session
   subsystem) retries without pause when refused: 9,172 times in 7 s. */
static __declspec(thread) int in_leave_session;

/* Record when the client joined a lobby so early LeaveSession calls can be identified. */
static volatile ULONGLONG join_time_ms;
#define KEEP_LOBBY_REFUSED ((long)0x80004005) /* E_FAIL */

static long __stdcall hook_lobby_leave(void *lobby, void *user, void *context) {
    /* A public game stays joinable whoever is in it: the leave a solo start
       asks for is refused. The PlayFab session's leave helper (exe 0x6f43a90)
       passes no async context and checks the result at once, so a failure
       comes back to it as "could not leave" rather than a wait that never
       ends. The lobby, its connection string and its listing stay. */
    if (keep_lobby && in_leave_session && lobby && lobby == current_lobby) {
        fireteam_log("lobby: kept %p (the game is public; its leave refused)", lobby);
        return KEEP_LOBBY_REFUSED;
    }
    if (lobby == current_lobby) {
        current_lobby = NULL;
        fireteam_log("lobby: left %p", lobby);
        void *frames[24];
        USHORT n = RtlCaptureStackBackTrace(0, 24, frames, NULL);
        unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
        char line[24 * 12 + 1];
        size_t at = 0;
        for (USHORT i = 0; i < n && at + 12 < sizeof line; i++) {
            if (!in_image(frames[i])) continue;
            at += (size_t)snprintf(line + at, sizeof line - at, " %llx",
                                   (unsigned long long)((unsigned char *)frames[i] - base));
        }
        line[at] = 0;
        fireteam_log("lobby: left from%s", line);
    }
    return real_lobby_leave(lobby, user, context);
}

/* PFLobbyPostUpdate(lobby, localUser, lobbyUpdate, memberUpdate, asyncContext).
   The host locks its lobby's membership when a match starts, and a join into a
   locked lobby reaches the joiner as "This fireteam is full" (two PCs,
   2026-10-02: lock 0 at the menu, 1 in a match). While the game is public the
   lock is rewritten to unlocked, so players can join a match in progress.
   PFLobbyDataUpdate: newOwner, maxMemberCount, accessPolicy, membershipLock
   (pointers, each optional), then the property arrays; the caller's struct is
   const, so a copy goes to PlayFab. */
typedef long(__stdcall *lobby_post_update_t)(void *, void *, const void *, const void *, void *);

enum { MEMBERSHIP_UNLOCKED = 0, MEMBERSHIP_LOCKED = 1 };
#define LOBBY_UPDATE_MAX 1  /* maxMemberCount's index among the four leading pointers */
#define LOBBY_UPDATE_LOCK 3 /* membershipLock's index among the four leading pointers */
#define LOBBY_UPDATE_SIZE 80

static lobby_post_update_t real_lobby_post_update;

/* The properties a lobby update carries: search properties (count at +32, keys
   +40, values +48) and lobby properties (+56, +64, +72). Logged to find what a
   joining client reads and gives up on in a match in progress (2026-10-02: it
   leaves a second after joining, without the simulation refusing it). */
static void log_lobby_properties(const unsigned char *update) {
    for (int group = 0; group < 2; group++) {
        unsigned count = *(const unsigned *)(update + 32 + group * 24);
        const char *const *keys = *(const char *const *const *)(update + 40 + group * 24);
        const char *const *values = *(const char *const *const *)(update + 48 + group * 24);
        if (!count || !keys) continue;
        for (unsigned i = 0; i < count && i < 64; i++) {
            const char *v = values ? values[i] : NULL;
            /* The connection string is the lobby's join secret: never logged. */
            if (keys[i] && strcmp(keys[i], "ConnectionString") == 0) v = "<hidden>";
            fireteam_log("lobby: %s property %s = %.200s", group ? "lobby" : "search", keys[i] ? keys[i] : "?",
                         v ? v : "(removed)");
        }
    }
}

/* Unreal's session settings ride in the lobby property "_flags", one bit each
   in FOnlineSessionSettings order: bShouldAdvertise 0, bAllowJoinInProgress 1,
   bIsLANMatch 2, bIsDedicated 3, bUsesStats 4, bAllowInvites 5, bUsesPresence
   6, bAllowJoinViaPresence 7, bAllowJoinViaPresenceFriendsOnly 8, ... The host
   clears join-in-progress a minute after creating the lobby (1507 -> 1505) and
   advertise, invites and join-via-presence when a match starts (-> 1344), and
   a joining client that reads them leaves within a second (2026-10-02). While
   the game is public those four bits stay set. */
#define SESSION_JOIN_FLAGS ((1u << 0) | (1u << 1) | (1u << 5) | (1u << 7))

static long __stdcall hook_lobby_post_update(void *lobby, void *user, const void *update, const void *member,
                                            void *context) {
    if (!update) return real_lobby_post_update(lobby, user, update, member, context);
    __try {
        log_lobby_properties((const unsigned char *)update);
        if (lobby == current_lobby) {
            const unsigned char *u = (const unsigned char *)update;
            const unsigned *asked = ((const unsigned *const *)update)[LOBBY_UPDATE_LOCK];
            if (asked) InterlockedExchange(&game_lock, (LONG)*asked);
            note_game_flags(*(const char *const *const *)(u + 64), *(const char *const *const *)(u + 72),
                            *(const unsigned *)(u + 56));
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("lobby: properties unreadable");
    }
    /* A size the game asks for on its own lobby gives way to the host's MAX
       PLAYERS. */
    static unsigned chosen_size;
    const unsigned *size = ((const unsigned *const *)update)[LOBBY_UPDATE_MAX];
    int resize = size && lobby_max && lobby_owned && lobby == current_lobby && *size != (unsigned)lobby_max;
    if (!keep_lobby && !resize) {
        const unsigned *lock = ((const unsigned *const *)update)[LOBBY_UPDATE_LOCK];
        if (lock) fireteam_log("lobby: membership %s for %p", *lock == MEMBERSHIP_LOCKED ? "locked" : "unlocked", lobby);
        return real_lobby_post_update(lobby, user, update, member, context);
    }

    __declspec(align(8)) unsigned char copy[LOBBY_UPDATE_SIZE];
    memcpy(copy, update, sizeof copy);
    if (resize) {
        chosen_size = (unsigned)lobby_max;
        ((const unsigned **)copy)[LOBBY_UPDATE_MAX] = &chosen_size;
        fireteam_log("lobby: maxMemberCount %u asked for %p, kept at %u (the host's MAX PLAYERS)", *size, lobby,
                     chosen_size);
    }
    if (!keep_lobby) return real_lobby_post_update(lobby, user, copy, member, context);

    /* A public game: the lock left open and the join flags kept on. */
    static const unsigned unlocked = MEMBERSHIP_UNLOCKED;
    const unsigned *lock = ((const unsigned *const *)copy)[LOBBY_UPDATE_LOCK];
    if (lock && *lock == MEMBERSHIP_LOCKED) {
        ((const unsigned **)copy)[LOBBY_UPDATE_LOCK] = &unlocked;
        fireteam_log("lobby: membership lock asked for %p, kept open (the game is public)", lobby);
    }
    /* Lobby properties: count +56, keys +64, values +72. */
    unsigned count = *(const unsigned *)(copy + 56);
    const char *const *keys = *(const char *const *const *)(copy + 64);
    const char *const *values = *(const char *const *const *)(copy + 72);
    const char *patched_values[64];
    char flags_text[16];
    if (count && count <= 64 && keys && values) {
        for (unsigned i = 0; i < count; i++) {
            patched_values[i] = values[i];
            if (keys[i] && values[i] && strcmp(keys[i], "_flags") == 0) {
                unsigned flags = (unsigned)strtoul(values[i], NULL, 10);
                unsigned kept = flags | SESSION_JOIN_FLAGS;
                if (kept != flags) {
                    snprintf(flags_text, sizeof flags_text, "%u", kept);
                    patched_values[i] = flags_text;
                    *(const char *const **)(copy + 72) = patched_values;
                    fireteam_log("lobby: _flags %u -> %u (joining stays open: the game is public)", flags, kept);
                }
            }
        }
    }
    return real_lobby_post_update(lobby, user, copy, member, context);
}

/* PFLobbyForceRemoveMember(lobby, targetMember, preventRejoin, asyncContext):
   the host removing someone from its lobby. A player joining a match in
   progress was disconnected (2026-10-02) while the game re-locked its lobby at
   each membership change; this logs any removal and refuses it while the game
   is public. PFEntityKey: { const char *id; const char *type; }. */
typedef long(__stdcall *lobby_force_remove_t)(void *, const void *, unsigned char, void *);

static lobby_force_remove_t real_lobby_force_remove;

static long __stdcall hook_lobby_force_remove(void *lobby, const void *member, unsigned char prevent_rejoin,
                                             void *context) {
    const char *id = member ? *(const char *const *)member : NULL;
    char line[CALLER_STACK];
    caller_stack(line);
    fireteam_log("lobby: remove member %s from %p (prevent rejoin %u)%s, asked from%s", id ? id : "?", lobby,
                 prevent_rejoin, keep_lobby ? ": refused (the game is public)" : "", line);
    if (keep_lobby) return KEEP_LOBBY_REFUSED;
    return real_lobby_force_remove(lobby, member, prevent_rejoin, context);
}

/* PartyStartProcessingStateChanges(handle, &count, &changes): every Party
   event, each change starting with its PartyStateChangeType. Logged, without
   the per-packet ones, to see whether a player joining a match in progress
   ever reaches the host's Party network (2026-10-02: it joins the lobby but
   no connection reaches the game). */
typedef unsigned(__stdcall *party_start_changes_t)(void *, unsigned *, const void *const **);

static party_start_changes_t real_party_start_changes;

static void voice_install(void);
static void voice_tick(void *party, ULONGLONG now, unsigned n, const void *const *changes);

static const char *party_change_name(unsigned type) {
    static const char *const names[] = {
        "RegionsChanged", "DestroyLocalUserCompleted", "CreateNewNetworkCompleted", "ConnectToNetworkCompleted",
        "AuthenticateLocalUserCompleted", "NetworkConfigurationMadeAvailable", "NetworkDescriptorChanged",
        "LocalUserRemoved", "RemoveLocalUserCompleted", "LocalUserKicked", "CreateEndpointCompleted",
        "DestroyEndpointCompleted", "EndpointCreated", "EndpointDestroyed", "RemoteDeviceCreated",
        "RemoteDeviceDestroyed", "RemoteDeviceJoinedNetwork", "RemoteDeviceLeftNetwork", "DevicePropertiesChanged",
        "LeaveNetworkCompleted", "NetworkDestroyed", "EndpointMessageReceived", "DataBuffersReturned",
        "EndpointPropertiesChanged", NULL, NULL, "SynchronizeMessagesBetweenEndpointsCompleted",
        "NetworkPropertiesChanged", "KickDeviceCompleted", "KickUserCompleted", NULL,
        "CreateChatControlCompleted", "DestroyChatControlCompleted", "ChatControlCreated", "ChatControlDestroyed",
        NULL, NULL, NULL, "SetChatAudioInputCompleted", "SetChatAudioOutputCompleted", NULL, NULL, NULL, NULL,
        NULL, NULL, "ChatControlJoinedNetwork", "ChatControlLeftNetwork", "ConnectChatControlCompleted",
        "DisconnectChatControlCompleted", NULL, "CreateInvitationCompleted", "RevokeInvitationCompleted",
        "InvitationCreated", "InvitationDestroyed"};
    return type < sizeof names / sizeof *names ? names[type] : NULL;
}

/* PFMultiplayerStartProcessingLobbyStateChanges(handle, &count, &changes):
   every PlayFab lobby event. Logged in test copies only (several on one PC,
   one account): whether a joiner on the same account is ever a new member of
   the host's lobby. Each change starts with its type; the "...Completed" ones
   carry an HRESULT next, and MemberAdded/MemberRemoved the lobby and then the
   member's entity key (id, type). */
typedef long(__stdcall *lobby_start_changes_t)(void *, unsigned *, const void *const **);

static lobby_start_changes_t real_lobby_start_changes;

/* The game's lobby event pump (exe 0x6f44150 on CU4) keeps its own object in
   rsi (`mov rsi, rcx` in its prologue) when it calls the import; the thunk in
   front of the hook saves it here. */
static void *volatile lobby_pump_rsi;

static long __stdcall hook_lobby_start_changes(void *handle, unsigned *count, const void *const **changes) {
    long hr = real_lobby_start_changes(handle, count, changes);
    static int described;
    if (!described && lobby_pump_rsi) {
        described = 1;
        __try {
            unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
            void **vtable = *(void ***)lobby_pump_rsi;
            fireteam_log("lobby events: pump object %p vtable exe+%llx; +80 exe+%llx +a0 exe+%llx +c0 exe+%llx "
                         "+e0 exe+%llx +140 exe+%llx",
                         lobby_pump_rsi, (unsigned long long)((unsigned char *)vtable - exe),
                         (unsigned long long)((unsigned char *)vtable[0x80 / 8] - exe),
                         (unsigned long long)((unsigned char *)vtable[0xa0 / 8] - exe),
                         (unsigned long long)((unsigned char *)vtable[0xc0 / 8] - exe),
                         (unsigned long long)((unsigned char *)vtable[0xe0 / 8] - exe),
                         (unsigned long long)((unsigned char *)vtable[0x140 / 8] - exe));
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("lobby events: pump object unreadable");
        }
    }
    if (hr >= 0 && count && changes && *changes && test_instance()) {
        static const char *const names[] = {
            "CreateAndJoinLobbyCompleted", "JoinLobbyCompleted", "MemberAdded", "AddMemberCompleted", "MemberRemoved",
            "ForceRemoveMemberCompleted", "LeaveLobbyCompleted", "Updated", "PostUpdateCompleted", "Disconnecting",
            "Disconnected", "JoinArrangedLobbyCompleted", "FindLobbiesCompleted", "InviteReceived",
            "InviteListenerStatusChanged", "SendInviteCompleted"};
        for (unsigned i = 0; i < *count; i++) {
            const unsigned char *change = (const unsigned char *)(*changes)[i];
            if (!change) continue;
            __try {
                unsigned type = *(const unsigned *)change;
                const char *name = type < sizeof names / sizeof *names ? names[type] : "?";
                if (type == 2 || type == 4) {
                    const char *member = *(const char *const *)(change + 16);
                    fireteam_log("lobby event: %s %s", name, member ? member : "?");
                } else if (type == 7) {
                    continue; /* property updates: many, and not the join */
                } else if (type <= 1 || type == 3 || type == 5 || type == 6 || type == 8 || type == 11) {
                    fireteam_log("lobby event: %s 0x%08lx", name, *(const long *)(change + 4));
                } else {
                    fireteam_log("lobby event: %s", name);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                fireteam_log("lobby event: unreadable");
            }
        }
    }
    return hr;
}

/* --- Test copies on one account: a machine identity of their own ----------

   The simulation asks the exe for its machine identity (sim 0x4d1230 on CU4:
   [[iface]+0x10] -> vtable +0x148 (+0x170 on CU5) -> the online object, whose +0x18 writes 8
   bytes) and caches it (a byte flag, then the 8 bytes). At a match's start it
   pulls the session to join from the same object (sim 0xf4b0: +0x10 the
   host's identity, +0x30 the session) and hosts its own when the host's
   identity is its own. The exe answers with the account's identity, so on
   one account every copy is "the host" and plays alone. A copy that joined
   another by connection string (tools/remote/instances.mjs) takes the
   account's identity with its copy number mixed into the first byte, and
   the cache is cleared so the simulation asks again. */
static volatile LONG test_joiner;
/* The simulation's cached identity: a byte flag, then the 8 bytes. */
static unsigned char *sim_identity_flag;

static int instance_number(void) {
    char value[16];
    if (GetEnvironmentVariableA("MJOLNIR_INSTANCE", value, sizeof value) == 0) return 0;
    return atoi(value);
}

/* MJOLNIR_SIM_JOIN=1, which instances.mjs sets unless --separate: the copies'
   simulations join one another (docs/multi_instance.md). Without it every
   copy follows the host into its match, each running its own. */
static int sim_join_enabled(void) {
    char value[8];
    return test_instance() && instance_number() > 0 &&
           GetEnvironmentVariableA("MJOLNIR_SIM_JOIN", value, sizeof value) > 0 && value[0] == '1';
}

typedef char(__fastcall *identity_t)(void *, unsigned char *, int);
static identity_t real_local_identity, real_new_session_id;
static unsigned char *sim_module_base;
static size_t sim_module_size;

/* Only the simulation's own questions get the copy's identity; the exe keeps
   the account's for everything it does itself. */
static int asked_by_sim(void *from) {
    unsigned char *at = (unsigned char *)from;
    return sim_module_base && at >= sim_module_base && at < sim_module_base + sim_module_size;
}

/* Everyone's question, the exe's too (the identity is also the simulation's
   transport address). The host files a joiner's packets by the peer table
   below, not by this answer; the exe's callers get the copy's identity only
   because that is the way it was proven (2026-11-07). */
static char __fastcall hook_local_identity(void *online, unsigned char *out, int size) {
    char ok = real_local_identity(online, out, size);
    if (ok && out && size >= 1 && test_joiner) out[0] ^= (unsigned char)(instance_number() & 0xff);
    return ok;
}

/* The id of a session the simulation creates (sim 0x4d10c0 asks the same
   object's +0x20): the account's too, so a joiner's own squad session had
   the host's id, and joining that id found "itself" (FAILED TO JOIN THE
   HOST'S SQUAD). */
static char __fastcall hook_new_session_id(void *online, unsigned char *out, int size) {
    char ok = real_new_session_id(online, out, size);
    if (out && size >= 1 && test_joiner && asked_by_sim(_ReturnAddress()))
        out[0] ^= (unsigned char)(instance_number() & 0xff);
    return ok;
}

static int swap_slot(void **vtable, int slot, void *hook, void **original) {
    if (vtable[slot] == hook) return 1;
    DWORD old;
    if (!VirtualProtect(&vtable[slot], sizeof(void *), PAGE_READWRITE, &old)) return 0;
    *original = vtable[slot];
    vtable[slot] = hook;
    VirtualProtect(&vtable[slot], sizeof(void *), old, &old);
    return 1;
}

/* movzx eax, byte [rip+flag]; ...; mov rax, [rip+iface]; ...; call [rax+148h] */
static const unsigned char LOCAL_IDENTITY[] = {0x48, 0x81, 0xEC, 0xE8, 0x01, 0x00, 0x00, 0x0F, 0xB6, 0x05, 0, 0, 0, 0,
                                               0x84, 0xC0, 0x0F, 0x85, 0, 0, 0, 0, 0x48, 0x8B, 0x05, 0, 0, 0, 0,
                                               0x48, 0x89, 0x9C, 0x24, 0xE0, 0x01, 0x00, 0x00, 0x48, 0x85, 0xC0};
static const unsigned char LOCAL_IDENTITY_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 0, 0,
                                                    0, 0, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};

static unsigned char *find_in_module(unsigned char *base, const unsigned char *pattern, const unsigned char *mask,
                                     size_t size, int want, int *hits);

static const char *own_machine_identity(void) {
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return "simulation DLL not loaded";
    int hits;
    unsigned char *at = find_in_module(sim, LOCAL_IDENTITY, LOCAL_IDENTITY_MASK, sizeof LOCAL_IDENTITY, 1, &hits);
    if (!at) return "identity code not found";
    unsigned char *flag = at + 14 + *(int *)(at + 10);
    sim_identity_flag = flag;
    void **iface_global = (void **)(at + 29 + *(int *)(at + 25));
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
    sim_module_base = sim;
    sim_module_size = nt->OptionalHeader.SizeOfImage;
    __try {
        unsigned char *iface = *(unsigned char **)iface_global;
        void *holder = iface ? *(void **)(iface + 0x10) : NULL;
        if (!holder) return "no online interface yet";
        typedef void *(__fastcall * get_online_t)(void *);
        /* call [rax+slot], 0x36 bytes in: +148h on CU4, +170h on CU5. */
        if (at[0x36] != 0xFF || at[0x37] != 0x90) return "identity call not found";
        unsigned slot = *(unsigned *)(at + 0x38);
        if (slot > 0x1000 || slot % 8) return "identity call slot not understood";
        void *online = (*(get_online_t **)holder)[slot / 8](holder);
        if (!online) return "no online object";
        void **vtable = *(void ***)online;
        unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
        char slots[400];
        size_t used = 0;
        for (int s = 1; s <= 0x60 / 8 && used + 24 < sizeof slots; s++)
            used += (size_t)snprintf(slots + used, sizeof slots - used, " +%x:%llx", s * 8,
                                     (unsigned long long)((unsigned char *)(s == 3 && real_local_identity
                                                                                ? (void *)real_local_identity
                                                                                : vtable[s]) - exe));
        fireteam_log("identity: online object %p vtable exe+%llx;%s", online,
                     (unsigned long long)((unsigned char *)vtable - exe), slots);
        if (!swap_slot(vtable, 0x18 / 8, (void *)hook_local_identity, (void **)&real_local_identity) ||
            !swap_slot(vtable, 0x20 / 8, (void *)hook_new_session_id, (void **)&real_new_session_id))
            return "VirtualProtect failed";
        unsigned long long before = *(unsigned long long *)(flag + 1);
        *flag = 0; /* the simulation asks the exe again on its next use */
        fireteam_log("identity: machine %016llx until now; copy %d mixes %02x into its first byte", before,
                     instance_number(), instance_number() & 0xff);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return "online object unreadable";
    }
    return "own";
}

/* --- Test copies: the exe's peer table -------------------------------------

   The exe's Blam transport (vtable exe+c11b418 on CU4) sends and receives
   over Party endpoints and keeps two maps: a peer's 8-byte identity to its
   two endpoints (one per channel), and each endpoint to the identity. A peer
   is registered by exe 0x7ade590 (transport, &identity, {endpoint, endpoint}),
   with the identity parsed from its player's UniqueId: the account's for
   every copy, so on the host all joiners were filed as the host itself
   (join refused, reason 13). Each joining copy writes its own endpoint ids
   to %LOCALAPPDATA%\MJOLNIR\instances\endpoints\<n>.txt; a registration of
   endpoints a joiner wrote takes the account's identity with that joiner's
   number mixed in, the value its simulation uses for itself. */
static char endpoints_dir[MAX_PATH];
static unsigned short own_endpoints[16];
static volatile LONG own_endpoint_count;

static const char *shared_endpoints_dir(void) {
    if (!endpoints_dir[0]) {
        char local[MAX_PATH];
        if (!GetEnvironmentVariableA("LOCALAPPDATA", local, sizeof local)) return NULL;
        snprintf(endpoints_dir, sizeof endpoints_dir, "%s\\MJOLNIR\\instances\\endpoints", local);
        CreateDirectoryA(endpoints_dir, NULL);
    }
    return endpoints_dir;
}

static void publish_own_endpoints(void) {
    const char *d = shared_endpoints_dir();
    if (!d || !test_instance()) return;
    char path[MAX_PATH], tmp[MAX_PATH];
    snprintf(path, sizeof path, "%s\\%d.txt", d, instance_number());
    snprintf(tmp, sizeof tmp, "%s.tmp", path);
    FILE *f = fopen(tmp, "w");
    if (!f) return;
    /* The writer's process: a copy that has gone leaves its file behind, and
       its endpoint ids are reused by whoever makes the next network. */
    fprintf(f, "%s %lu", test_joiner ? "joiner" : "host", GetCurrentProcessId());
    for (LONG i = 0; i < own_endpoint_count && i < 16; i++) fprintf(f, " %u", own_endpoints[i]);
    fprintf(f, "\n");
    fclose(f);
    MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING);
}

/* The joining copy whose published endpoints include `endpoint`, or 0. */
static int joiner_with_endpoint(unsigned short endpoint) {
    const char *d = shared_endpoints_dir();
    if (!d || !endpoint) return 0;
    for (int n = 1; n <= 16; n++) {
        char path[MAX_PATH], role[16];
        snprintf(path, sizeof path, "%s\\%d.txt", d, n);
        FILE *f = fopen(path, "r");
        if (!f) continue;
        int found = 0;
        unsigned id;
        unsigned long pid = 0;
        if (fscanf(f, "%15s %lu", role, &pid) == 2 && strcmp(role, "joiner") == 0)
            while (fscanf(f, "%u", &id) == 1)
                if (id == endpoint) found = 1;
        fclose(f);
        if (!found) continue;
        /* Only a copy that is still running. */
        HANDLE writer = OpenProcess(SYNCHRONIZE, FALSE, pid);
        int alive = writer && WaitForSingleObject(writer, 0) == WAIT_TIMEOUT;
        if (writer) CloseHandle(writer);
        if (alive) return n;
    }
    return 0;
}

typedef void(__fastcall *register_peer_t)(void *, unsigned long long *, unsigned short *);
static register_peer_t real_register_peer;

static void __fastcall hook_register_peer(void *transport, unsigned long long *identity, unsigned short *endpoints) {
    __try {
        if (identity && endpoints) {
            unsigned long long was = *identity;
            int k = joiner_with_endpoint(endpoints[0]);
            if (!k) k = joiner_with_endpoint(endpoints[1]);
            if (k) *identity = was ^ (unsigned long long)(k & 0xff);
            fireteam_log("transport: peer %016llx on endpoints %u/%u%s%s", *identity, endpoints[0], endpoints[1],
                         k ? " (copy " : "", k ? (k == instance_number() ? "itself)" : "joiner)") : "");
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    real_register_peer(transport, identity, endpoints);
}

static const unsigned char REGISTER_PEER[] = {0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x40, 0x18, 0x48, 0x89, 0x50, 0x10,
                                              0x55, 0x53, 0x48, 0x8D, 0x68, 0xA1, 0x48, 0x81, 0xEC, 0xC8, 0x00,
                                              0x00, 0x00, 0x48, 0x89, 0x70, 0xE8, 0x48, 0x8D, 0x59, 0x58};
static const unsigned char REGISTER_PEER_CU5[] = {0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x40, 0x18, 0x48, 0x89, 0x50, 0x10, 0x55,
                                                  0x53, 0x48, 0x8D, 0x68, 0xA1, 0x48, 0x81, 0xEC, 0xC8, 0x00, 0x00, 0x00,
                                                  0x48, 0x89, 0x70, 0xE8, 0x48, 0x8D, 0x99, 0x80, 0x00, 0x00, 0x00};

static void *inline_hook(unsigned char *fn, size_t stolen, void *hook);

static const char *hook_peer_table(void) {
    if (real_register_peer) return "already hooked";
    int hits;
    int cu5 = is_cu5_exe();
    unsigned char *fn = find_in_module((unsigned char *)GetModuleHandleA(NULL),
                                       cu5 ? REGISTER_PEER_CU5 : REGISTER_PEER, NULL,
                                       cu5 ? sizeof REGISTER_PEER_CU5 : sizeof REGISTER_PEER, 1, &hits);
    if (!fn) return hits ? "peer registration matched more than once" : "peer registration not found";
    /* mov rax,rsp / mov [rax+18h],r8 / mov [rax+10h],rdx / push rbp / push rbx /
       lea rbp,[rax-5Fh]: 17 bytes, nothing position-dependent. */
    real_register_peer = (register_peer_t)inline_hook(fn, 17, (void *)hook_register_peer);
    return real_register_peer ? "hooked" : "could not hook";
}

/* A local endpoint just made (CreateEndpointCompleted): remember its id. */
static void note_local_endpoint(const unsigned char *change) {
    typedef unsigned(__stdcall * get_id_t)(void *, unsigned short *);
    static get_id_t get_id;
    if (!get_id) {
        HMODULE party = GetModuleHandleA(store_dll("PartyWin.dll"));
        if (party) get_id = (get_id_t)GetProcAddress(party, "PartyEndpointGetUniqueIdentifier");
    }
    if (!get_id) return;
    __try {
        void *endpoint = *(void *const *)(change + 40);
        unsigned short id = 0;
        if (endpoint && get_id(endpoint, &id) == 0 && id) {
            LONG at = InterlockedIncrement(&own_endpoint_count) - 1;
            if (at < 16) own_endpoints[at] = id;
            fireteam_log("transport: local endpoint %u", id);
            publish_own_endpoints();
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

/* Party's own words for an error detail (PartyGetErrorMessage), or "". */
static const char *party_error_text(unsigned detail) {
    typedef unsigned(__stdcall * get_message_t)(unsigned, const char **);
    static get_message_t get_message;
    if (!get_message) {
        HMODULE party = GetModuleHandleA(store_dll("PartyWin.dll"));
        if (party) get_message = (get_message_t)GetProcAddress(party, "PartyGetErrorMessage");
    }
    const char *text = NULL;
    if (!get_message || get_message(detail, &text) != 0 || !text) return "";
    return text;
}

#include "net_stats.h"

static unsigned __stdcall hook_party_start_changes(void *handle, unsigned *count, const void *const **changes) {
    unsigned err = real_party_start_changes(handle, count, changes);
    /* The net: lines (net_stats.h), by whichever thread pumps Party. */
    int net = InterlockedCompareExchange(&ns_busy, 1, 0) == 0;
    ULONGLONG now = GetTickCount64();
    if (net) net_stats_pump(now);
    if (err == 0 && count && changes && *changes) {
        for (unsigned i = 0; i < *count; i++) {
            const unsigned *change = (const unsigned *)(*changes)[i];
            if (!change) continue;
            unsigned type = *change;
            /* Messages come every frame: counted per sender, not logged. */
            if (type == 21) {
                if (net) net_stats_received((const unsigned char *)change, now);
                continue;
            }
            /* Party_c.h 1.10.5 has gaps. 31 creates a chat control, 29
               kicks a user. Only log chat lifecycle, never text or activity. */
            if (type == 22 || !party_change_name(type)) continue;
            /* Why a step failed: the "...Completed" changes carry a result and
               an error detail after the type; LocalUserRemoved a reason after
               its network and local user. */
            unsigned result = 0, detail = 0, reason = 0;
            int has_result = 0, has_reason = 0;
            switch (type) {
            case 1: case 2: case 3: case 4: case 8: case 10: case 11: case 19: case 28: case 29: case 31: case 32:
            case 38: case 39: case 48: case 49: case 51: case 52:
                result = change[1], detail = change[2], has_result = 1;
                break;
            case 7:
                reason = change[6], has_reason = 1;
                break;
            case 13: /* EndpointDestroyed: network, endpoint, then reason and detail at +24 */
                reason = change[6], detail = change[7], has_reason = 1;
                break;
            case 17: /* RemoteDeviceLeftNetwork: reason and detail, then the device at +16 */
                reason = change[1], detail = change[2], has_reason = 1;
                break;
            }
            if (test_instance()) {
                if (type == 10 && result == 0) note_local_endpoint((const unsigned char *)change);
                if (type == 19 || type == 20) {
                    InterlockedExchange(&own_endpoint_count, 0);
                    publish_own_endpoints();
                }
            }
            /* Why a device or an endpoint went, and when its device was last heard. */
            const char *why = type == 13 || type == 17 ? party_destroyed_reason(reason) : "";
            char heard[64] = "";
            if (net && type == 13) ns_forget_endpoint(&ns_st, *(const uint64_t *)(change + 4));
            if (net && type == 17) {
                double heard_s = -1;
                int peer = ns_device_left(&ns_st, *(const uint64_t *)(change + 4), now, &heard_s);
                if (peer && heard_s >= 0) snprintf(heard, sizeof heard, "; net: peer %d, last heard %.2f s before", peer, heard_s);
                else if (peer) snprintf(heard, sizeof heard, "; net: peer %d, never heard", peer);
            }
            if (has_result && (result || detail))
                fireteam_log("party: %s (%u) result %u detail 0x%x%s%s", party_change_name(type), type, result, detail,
                             detail ? " " : "", detail ? party_error_text(detail) : "");
            else if (has_reason)
                fireteam_log("party: %s (%u) reason %u%s detail 0x%x%s%s%s", party_change_name(type), type, reason, why,
                             detail, detail ? " " : "", detail ? party_error_text(detail) : "", heard);
            else
                fireteam_log("party: %s (%u)", party_change_name(type), type);
        }
    }
    if (net) {
        if (!err) voice_tick(handle, now, count && changes && *changes ? *count : 0, changes ? *changes : NULL);
        net_stats_tick(handle, now);
        InterlockedExchange(&ns_busy, 0);
    }
    return err;
}

/* --- The simulation's join refusals (diagnosis) ---------------------------

   A player joining a match in progress reaches the host's lobby and Party
   network, then leaves within a second (2026-10-02). The simulation's own
   network session answers its join-request over Party; the refusal is message
   7, "join-refuse" (12 bytes: the session id, then a 6-bit reason). Its send
   routine (sim DLL RVA 0x5318f0 on CU4: gateway, address, type, size, data)
   is hooked inline to log each refusal's reason and the code that sent it.
   The prologue it displaces is 17 bytes of pushes and `sub rsp, 28h`, with
   nothing position-dependent, so the trampoline is a plain copy. */
typedef unsigned long long(__fastcall *sim_send_t)(void *, void *, unsigned, unsigned, const unsigned char *);
static const char *close_reason_text(int reason, char *text, size_t size);

static sim_send_t sim_send_trampoline;
static unsigned char *sim_base;

static const unsigned char SIM_SEND[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                         0x57, 0x48, 0x83, 0xEC, 0x28, 0x80, 0x79, 0x28, 0x00, 0x4C, 0x8B, 0xFA};
#define SIM_SEND_STOLEN 17

/* Message names by type (the registration order in the sim DLL, 0x4c3420). */
static const char *sim_message_name(unsigned type) {
    static const char *const names[] = {"connect-request", "connect-refuse", "connect-establish", "connect-closed",
                                        "join-request", "peer-connect", "join-abort", "join-refuse",
                                        "leave-session", "leave-acknowledge", "session-disband"};
    return type < sizeof names / sizeof *names ? names[type] : NULL;
}

static unsigned long long __fastcall hook_sim_send(void *gateway, void *address, unsigned type, unsigned size,
                                                   const unsigned char *data) {
    /* Every message, at most a few per type every 30 s (some go out each tick),
       but more connect-requests and connect-closeds, so a log counts the
       rounds of a reconnect. Joins, aborts and refusals carry the session id
       first (64 bits); a refusal's reason follows at +8. A connect-closed is
       {the peer's id for the channel, ours, the close reason}. */
    static DWORD window[64];
    static unsigned sent[64];
    if (type < 64 && data) {
        DWORD now = GetTickCount();
        if (now - window[type] > 30000) {
            window[type] = now;
            sent[type] = 0;
        }
        if (sent[type]++ < (type == 0 || type == 3 ? 24u : 6u) || type == 4 || type == 6 || type == 7) {
            unsigned char *caller = (unsigned char *)_ReturnAddress();
            const char *name = sim_message_name(type);
            char label[24];
            if (!name) {
                snprintf(label, sizeof label, "type %u", type);
                name = label;
            }
            if (test_instance() && (type == 7 || type == 4) && sent[type] == 1 && gateway && address) {
                /* Where the exe's transport sends it: the 8-byte address the
                   simulation uses for the peer, and the gateway's class. */
                unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
                __try {
                    /* The link's transport: [[gateway+0x10]+0x28], the exe's
                       object the batch flush (sim 0x531b90) sends through. */
                    unsigned char *link = *(unsigned char **)((unsigned char *)gateway + 0x10);
                    void **transport = link ? *(void ***)(link + 0x28) : NULL;
                    void **vt = transport ? *(void ***)transport : NULL;
                    char slots[300] = "";
                    size_t used = 0;
                    for (int s = 0; vt && s < 10 && used + 24 < sizeof slots; s++)
                        used += (size_t)snprintf(slots + used, sizeof slots - used, " +%x:%llx", s * 8,
                                                 (unsigned long long)((unsigned char *)vt[s] - exe));
                    fireteam_log("sim: %s to address %016llx %016llx %016llx; transport %p vtable exe+%llx;%s",
                                 sim_message_name(type), ((unsigned long long *)address)[0],
                                 ((unsigned long long *)address)[1], ((unsigned long long *)address)[2],
                                 (void *)transport, vt ? (unsigned long long)((unsigned char *)vt - exe) : 0ull, slots);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    fireteam_log("sim: transport unreadable");
                }
            }
            if (type == 4 && test_instance() && sent[type] == 1) {
                /* Which machine identities a join carries (test copies on one account). */
                char hex[3 * 96 + 1];
                unsigned n = size < 96 ? size : 96;
                for (unsigned b = 0; b < n; b++) snprintf(hex + 3 * b, 4, "%02x ", data[b]);
                fireteam_log("sim: join-request bytes %s", hex);
                /* The account's identity differs from a copy's in its first byte only. */
                if (sim_identity_flag)
                    for (unsigned b = 0; b + 8 <= size; b++)
                        if (memcmp(data + b + 1, sim_identity_flag + 2, 7) == 0)
                            fireteam_log("sim: join-request carries an identity with first byte %02x at +%u (own %02x)",
                                         data[b], b, sim_identity_flag[1]);
            }
            if (type == 3 && size >= 12) {
                char reason_name[48];
                int reason = *(const int *)(data + 8);
                fireteam_log("sim: send %s (size %u) ids %08x %08x reason %d%s, from sim+%llx", name, size,
                             *(const unsigned *)data, *(const unsigned *)(data + 4), reason,
                             close_reason_text(reason, reason_name, sizeof reason_name),
                             (unsigned long long)(caller - sim_base));
            } else if ((type == 4 || type == 6 || type == 7 || type == 1) && size >= 8)
                fireteam_log("sim: send %s (size %u) session %016llx%s%u, from sim+%llx", name, size,
                             *(const unsigned long long *)data, size >= 12 ? " reason " : " ",
                             size >= 12 ? *(const unsigned *)(data + 8) : 0u, (unsigned long long)(caller - sim_base));
            else
                fireteam_log("sim: send %s (size %u), from sim+%llx", name, size,
                             (unsigned long long)(caller - sim_base));
        }
    }
    return sim_send_trampoline(gateway, address, type, size, data);
}

static const char *hook_sim_send_routine(void) {
    if (sim_send_trampoline) return "already hooked";
    HMODULE sim = GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return "simulation DLL not loaded";
    sim_base = (unsigned char *)sim;
    int hits;
    unsigned char *found = scan_get(SCAN_SIM_SEND, &hits);
    if (!found) {
        static char why[64];
        snprintf(why, sizeof why, "send pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *tramp = (unsigned char *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return "VirtualAlloc failed";
    /* trampoline: the stolen prologue, then jmp [rip+0] -> found + 17 */
    memcpy(tramp, found, SIM_SEND_STOLEN);
    unsigned char *j = tramp + SIM_SEND_STOLEN;
    j[0] = 0xFF;
    j[1] = 0x25;
    memset(j + 2, 0, 4);
    *(unsigned char **)(j + 6) = found + SIM_SEND_STOLEN;
    sim_send_trampoline = (sim_send_t)tramp;
    DWORD old;
    if (!VirtualProtect(found, SIM_SEND_STOLEN, PAGE_EXECUTE_READWRITE, &old)) return "VirtualProtect failed";
    unsigned char patch[SIM_SEND_STOLEN];
    memset(patch, 0x90, sizeof patch);
    patch[0] = 0xFF;
    patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = (void *)hook_sim_send;
    memcpy(found, patch, sizeof patch);
    VirtualProtect(found, SIM_SEND_STOLEN, old, &old);
    FlushInstructionCache(GetCurrentProcess(), found, SIM_SEND_STOLEN);
    return "hooked";
}

static void *playfab(const char *name) {
    HMODULE pf = GetModuleHandleA(store_dll("PlayFabMultiplayerWin.dll"));
    return pf ? (void *)GetProcAddress(pf, name) : NULL;
}

/* Writes `text` to native\<name>, whole: a temporary file renamed over it, so
   a poll never reads half a reply. */
/* A reply built in memory: what an export writes to its reply file, or
   returns to Lua. Cut short at the cap, never overrun. */
struct text_out {
    char text[2048];
    size_t n;
};
static void out_printf(struct text_out *o, const char *format, ...) {
    va_list args;
    va_start(args, format);
    int k = vsnprintf(o->text + o->n, sizeof o->text - o->n, format, args);
    va_end(args);
    if (k > 0) o->n = o->n + (size_t)k < sizeof o->text ? o->n + (size_t)k : sizeof o->text - 1;
}

/* Replies a worker thread leaves for Lua to take (mjolnir_reply_take), by
   name, in place of a reply file: on a PC with Windows Defender's real-time
   scan, Lua opening a reply file a moment after it was written waited ~5 ms.
   Bounded: a reply nobody takes (Lua gave up on it) is dropped after
   MAILBOX_MS, or when the slots are full, the oldest first. */
#define MAILBOX_SLOTS 32
#define MAILBOX_MS 60000
static SRWLOCK mailbox_lock = SRWLOCK_INIT;
static struct mail {
    char name[64];
    char *text;
    size_t length;
    ULONGLONG at;
} mailbox[MAILBOX_SLOTS];

static void mailbox_put(const char *name, const char *text, size_t length) {
    char *copy = (char *)malloc(length + 1);
    if (!copy) return;
    memcpy(copy, text, length);
    copy[length] = 0;
    ULONGLONG now = GetTickCount64();
    AcquireSRWLockExclusive(&mailbox_lock);
    struct mail *slot = NULL;
    for (int i = 0; i < MAILBOX_SLOTS; i++) {
        struct mail *m = &mailbox[i];
        if (m->text && now - m->at > MAILBOX_MS) {
            free(m->text);
            m->text = NULL;
        }
        if (m->text && strcmp(m->name, name) == 0) {
            free(m->text);
            m->text = NULL;
        }
        if (!m->text && !slot) slot = m;
    }
    if (!slot) {
        slot = &mailbox[0];
        for (int i = 1; i < MAILBOX_SLOTS; i++)
            if (mailbox[i].at < slot->at) slot = &mailbox[i];
        free(slot->text);
    }
    snprintf(slot->name, sizeof slot->name, "%s", name);
    slot->text = copy;
    slot->length = length;
    slot->at = now;
    ReleaseSRWLockExclusive(&mailbox_lock);
}

/* The reply named `name`, now the caller's to free, or NULL. */
static char *mailbox_take(const char *name, size_t *length) {
    char *text = NULL;
    AcquireSRWLockExclusive(&mailbox_lock);
    for (int i = 0; i < MAILBOX_SLOTS; i++) {
        struct mail *m = &mailbox[i];
        if (m->text && strcmp(m->name, name) == 0) {
            text = m->text;
            *length = m->length;
            m->text = NULL;
            break;
        }
    }
    ReleaseSRWLockExclusive(&mailbox_lock);
    return text;
}

/* Requests Lua hands over in memory (mjolnir_request_put) instead of writing
   a file beside this DLL, and the replies it has claimed instead of reading
   a reply file. On a PC with Windows Defender's real-time scan, opening a
   file a moment after it was written waits ~5 ms for the scan, and every
   request below was read straight after Lua wrote it.

   A one-shot request is gone once read, as a file read once would be; a
   kept one (team_game.txt, bot_teams.txt) is served to every read until it
   is replaced. A claim sends the next reply of that name to the mailbox
   (mjolnir_reply_take) instead of a file. A tool that writes the request
   file itself and claims nothing (tools/remote/instances.mjs) gets files, as
   before. */
#define REQUEST_SLOTS 32
#define REQUEST_CAP 65536
static struct memory_request {
    char name[64];
    char *text;
    size_t length;
    int keep;
} requests[REQUEST_SLOTS];
static char reply_claims[16][64];

static int claimed_reply(const char *name) {
    int found = 0;
    AcquireSRWLockExclusive(&mailbox_lock);
    for (int i = 0; i < 16 && !found; i++)
        if (reply_claims[i][0] && strcmp(reply_claims[i], name) == 0) {
            reply_claims[i][0] = 0;
            found = 1;
        }
    ReleaseSRWLockExclusive(&mailbox_lock);
    return found;
}

static void write_reply(const char *name, const char *text, size_t length) {
    if (claimed_reply(name)) {
        mailbox_put(name, text, length);
        return;
    }
    if (!dir[0]) find_dir();
    char path[MAX_PATH], tmp[MAX_PATH];
    snprintf(path, sizeof path, "%s%s", dir, name);
    snprintf(tmp, sizeof tmp, "%s%s.tmp", dir, name);
    FILE *f = fopen(tmp, "wb");
    if (!f) return;
    fwrite(text, 1, length, f);
    fclose(f);
    MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING);
}

/* A read-only stream over `length` bytes of memory: an anonymous pipe holding
   the text, so a parser written for a file reads it unchanged. The text
   fits the pipe's buffer (REQUEST_CAP), so the write never waits. */
static FILE *memory_stream(const char *text, size_t length) {
    HANDLE read_end, write_end;
    if (!CreatePipe(&read_end, &write_end, NULL, (DWORD)length + 1)) return NULL;
    DWORD wrote = 0;
    BOOL ok = length == 0 || WriteFile(write_end, text, (DWORD)length, &wrote, NULL);
    CloseHandle(write_end);
    if (!ok || wrote != length) {
        CloseHandle(read_end);
        return NULL;
    }
    int fd = _open_osfhandle((intptr_t)read_end, _O_RDONLY | _O_BINARY);
    if (fd < 0) {
        CloseHandle(read_end);
        return NULL;
    }
    FILE *f = _fdopen(fd, "rb");
    if (!f) _close(fd);
    return f;
}

/* Forgets the request `name` held in memory, as deleting its file would. */
static void drop_request(const char *name) {
    AcquireSRWLockExclusive(&mailbox_lock);
    for (int i = 0; i < REQUEST_SLOTS; i++)
        if (requests[i].text && strcmp(requests[i].name, name) == 0) {
            free(requests[i].text);
            requests[i].text = NULL;
        }
    ReleaseSRWLockExclusive(&mailbox_lock);
}

/* The request `name`: what Lua handed over in memory, or the file of that
   name beside this DLL. NULL when there is neither. */
static FILE *open_request(const char *name) {
    char *text = NULL;
    size_t length = 0;
    int found = 0;
    AcquireSRWLockExclusive(&mailbox_lock);
    for (int i = 0; i < REQUEST_SLOTS && !found; i++) {
        struct memory_request *r = &requests[i];
        if (!r->text || strcmp(r->name, name) != 0) continue;
        found = 1;
        length = r->length;
        if (r->keep) {
            text = (char *)malloc(length ? length : 1);
            if (text) memcpy(text, r->text, length);
        } else {
            text = r->text;
            r->text = NULL;
        }
    }
    ReleaseSRWLockExclusive(&mailbox_lock);
    if (found) {
        FILE *f = text ? memory_stream(text, length) : NULL;
        free(text);
        return f;
    }
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%s%s", dir, name);
    return fopen(path, "r");
}

/* native\lobby_max.txt: the host's MAX PLAYERS (2 to the fireteam size). Kept
   for every lobby this game creates from now on, and applied at once to the
   one it owns, through PFLobbyPostUpdate as its owner. PlayFab answers
   asynchronously: mjolnir_lobby_connection's "max" line shows what took.
   Reply, native\lobby_max_reply.txt: "ok <n>", "kept <n>" (no lobby of ours
   yet) or "error <why>". */
typedef long(__stdcall *get_owner_t)(void *, const void **);

__declspec(dllexport) int mjolnir_lobby_max(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char out[128];
    FILE *f = open_request("lobby_max.txt");
    unsigned size = 0;
    if (f) {
        if (fscanf(f, "%u", &size) != 1) size = 0;
        fclose(f);
    }
    if (size < LOBBY_MIN || size > fireteam_size) {
        snprintf(out, sizeof out, "error %u is not between %u and %u\n", size, LOBBY_MIN, fireteam_size);
        write_reply("lobby_max_reply.txt", out, strlen(out));
        return 0;
    }
    InterlockedExchange(&lobby_max, (LONG)size);
    void *lobby = current_lobby;
    lobby_post_update_t post =
        real_lobby_post_update ? real_lobby_post_update : (lobby_post_update_t)playfab("PFLobbyPostUpdate");
    get_owner_t get_owner = (get_owner_t)playfab("PFLobbyGetOwner");
    const void *owner = NULL;
    long hr = 0;
    if (!lobby || !lobby_owned) {
        snprintf(out, sizeof out, "kept %u\n", size);
        fireteam_log("lobby: MAX PLAYERS %u, for the next lobby this game creates", size);
    } else if (!post || !get_owner) {
        snprintf(out, sizeof out, "error PFLobbyPostUpdate or PFLobbyGetOwner not found\n");
    } else if ((hr = get_owner(lobby, &owner)) < 0 || !owner) {
        snprintf(out, sizeof out, "error no lobby owner (0x%08lx)\n", (unsigned long)hr);
    } else {
        /* PFLobbyDataUpdate with only maxMemberCount set; PlayFab copies it
           before the call returns. */
        __declspec(align(8)) unsigned char update[LOBBY_UPDATE_SIZE] = {0};
        unsigned members = size;
        ((const unsigned **)update)[LOBBY_UPDATE_MAX] = &members;
        hr = post(lobby, (void *)owner, update, NULL, NULL);
        fireteam_log("lobby: MAX PLAYERS %u for %p: 0x%08lx", size, lobby, (unsigned long)hr);
        if (hr < 0)
            snprintf(out, sizeof out, "error PFLobbyPostUpdate 0x%08lx\n", (unsigned long)hr);
        else
            snprintf(out, sizeof out, "ok %u\n", size);
    }
    write_reply("lobby_max_reply.txt", out, strlen(out));
    return 0;
}

/* The current lobby's connection string, membership lock and size, for a host
   to list its game: "ok <string>\nlock <0|1>\nmax <n>\n", or "none <why>\n". */
static void lobby_connection_text(char *out, size_t size) {
    void *lobby = current_lobby;
    get_connection_string_t get_connection = (get_connection_string_t)playfab("PFLobbyGetConnectionString");
    get_membership_lock_t get_lock = (get_membership_lock_t)playfab("PFLobbyGetMembershipLock");
    get_max_members_t get_max = (get_max_members_t)playfab("PFLobbyGetMaxMemberCount");
    const char *connection = NULL;
    long hr = 0;
    if (!lobby) {
        snprintf(out, size, "none no lobby yet\n");
    } else if (!get_connection) {
        snprintf(out, size, "none PFLobbyGetConnectionString not found\n");
    } else if ((hr = get_connection(lobby, &connection)) < 0 || !connection || !connection[0]) {
        snprintf(out, size, "none 0x%08lx\n", (unsigned long)hr);
    } else {
        int lock = -1;
        unsigned max = 0;
        if (get_lock) get_lock(lobby, &lock);
        if (get_max) get_max(lobby, &max);
        snprintf(out, size, "ok %s\nlock %d\nmax %u\n", connection, lock, max);
    }
}

/* The old route: native\lobby_connection.txt (tools/remote/instances.mjs reads
   it after calling this). mjolnir_lobby_connection_get returns the text. */
__declspec(dllexport) int mjolnir_lobby_connection(void *L) {
    (void)L;
    char out[4600];
    lobby_connection_text(out, sizeof out);
    write_reply("lobby_connection.txt", out, strlen(out));
    return 0;
}

/* --- Joining: the Steam online subsystem's task manager ------------------- */

#define STEAM_JOIN_REQUESTED 337 /* GameRichPresenceJoinRequested_t */
#define TASK_MANAGER_SPAN 0x800  /* the object is 0x570 bytes on CU4 */

typedef void(__fastcall *online_tick_t)(void *self);
typedef void(__fastcall *steam_handler_t)(void *self, void *data);

/* GameRichPresenceJoinRequested_t: the friend's CSteamID, then the connect
   string. The handler converts it as a C string, so it may run past Steam's
   256 characters. */
struct join_request {
    unsigned long long friend_id;
    char connect[4096];
};

static online_tick_t real_online_tick;
static struct join_request *volatile pending_join;

static int in_image(const void *p) {
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    return (const unsigned char *)p >= base && (const unsigned char *)p < base + nt->OptionalHeader.SizeOfImage;
}

/* The task manager's CCallback for GameRichPresenceJoinRequested_t: vtable,
   flags, m_iCallback, then m_pObj (the manager itself) and m_Func. Found by
   those, not by offset (+0x380 on CU4). */
static steam_handler_t join_handler(unsigned char *self) {
    __try {
        for (unsigned off = 0; off + 0x20 <= TASK_MANAGER_SPAN; off += 8) {
            if (*(int *)(self + off + 0xC) != STEAM_JOIN_REQUESTED) continue;
            if (*(void **)(self + off + 0x10) != self) continue;
            void *fn = *(void **)(self + off + 0x18);
            if (in_image(fn) && in_image(*(void **)(self + off))) return (steam_handler_t)fn;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return NULL;
}

static void deliver_join(void *self, struct join_request *req) {
    char reply[128];
    steam_handler_t handler = join_handler((unsigned char *)self);
    if (!handler) {
        snprintf(reply, sizeof reply, "error the Steam join handler was not found\n");
    } else {
        __try {
            handler(self, req);
            snprintf(reply, sizeof reply, "delivered\n");
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            snprintf(reply, sizeof reply, "error the Steam join handler faulted (0x%08lx)\n",
                     (unsigned long)GetExceptionCode());
        }
    }
    fireteam_log("join: %.*s", (int)strcspn(reply, "\n"), reply);
    write_reply("join_reply.txt", reply, strlen(reply));
    free(req);
}

/* FOnlineAsyncTaskManagerSteam::OnlineTick, on the online thread, where Steam's
   own callbacks run. */
static void __fastcall hook_online_tick(void *self) {
    struct join_request *req = (struct join_request *)InterlockedExchangePointer((void *volatile *)&pending_join, NULL);
    if (req) deliver_join(self, req);
    real_online_tick(self);
}

/* The one place `pattern` occurs in the exe's code, or NULL (with the count
   in *hits); mask byte 0 skips that position. One pass reads the whole exe's
   code (about 110 ms), so the searches made at the mod's start are the
   worker's (scan_get); these are the rarer ones. */
static unsigned char *find_code_masked(const unsigned char *pattern, const unsigned char *mask, size_t length,
                                       int *hits) {
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    unsigned char *found = NULL;
    *hits = 0;
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++, s++) {
        if (!(s->Characteristics & IMAGE_SCN_MEM_EXECUTE)) continue;
        unsigned char *start = base + s->VirtualAddress, *end = start + s->Misc.VirtualSize - length;
        for (unsigned char *p = start; p <= end; p++) {
            if (p[0] != pattern[0]) continue;
            size_t k = 1;
            while (k < length && (!mask[k] || p[k] == pattern[k])) k++;
            if (k == length) {
                found = p;
                (*hits)++;
            }
        }
    }
    return *hits == 1 ? found : NULL;
}

/* The vtable slots of the functions the mod's start hooks through them,
   found ahead. Each lookup below reads the exe's whole read-only data (about
   4 ms), and mjolnir_fireteam_open made seven: 25 of its 29 ms on the game
   thread (2026-11-09, PC 1). The code searches' worker finds those
   functions' slots in one pass once their code is found (vtable_fns_find);
   a lookup of one of them reads its slots from here, any other the whole
   data, as before. */
#define VTABLE_FNS 10
#define VTABLE_FN_SLOTS 16
struct vtable_fn {
    void *fn;
    void **slot[VTABLE_FN_SLOTS];
    int count; /* every slot that held fn; past VTABLE_FN_SLOTS only counted */
};
static struct vtable_fn vtable_fns[VTABLE_FNS];
static volatile LONG vtable_fns_count; /* published once the pass is done */

static const struct vtable_fn *vtable_fn_of(const void *fn) {
    LONG n = InterlockedCompareExchange(&vtable_fns_count, 0, 0);
    for (LONG i = 0; i < n; i++)
        if (vtable_fns[i].fn == fn) return &vtable_fns[i];
    return NULL;
}

/* The one slot in the exe's read-only data that holds `fn`: a vtable entry. */
static void **find_vtable_slot(void *fn, int *hits) {
    const struct vtable_fn *known = vtable_fn_of(fn);
    if (known) {
        void **found = NULL;
        *hits = 0;
        if (known->count > VTABLE_FN_SLOTS) {
            *hits = known->count;
            return NULL;
        }
        for (int i = 0; i < known->count; i++)
            if (*known->slot[i] == fn) {
                found = known->slot[i];
                (*hits)++;
            }
        return *hits == 1 ? found : NULL;
    }
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    void **found = NULL;
    *hits = 0;
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++, s++) {
        if (s->Characteristics & (IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_WRITE)) continue;
        void **p = (void **)(base + s->VirtualAddress), **end = (void **)(base + s->VirtualAddress + s->Misc.VirtualSize);
        for (; p < end; p++) {
            if (*p == fn) {
                found = p;
                (*hits)++;
            }
        }
    }
    return *hits == 1 ? found : NULL;
}

/* Slot `p` holding `fn` now holds `hook` (1); one that held `hook` already
   counts in *already. */
static int swap_held_slot(void **p, void *fn, void *hook, int *already) {
    if (*p == hook) (*already)++;
    if (*p != fn) return 0;
    DWORD old;
    if (!VirtualProtect(p, sizeof *p, PAGE_READWRITE, &old)) return 0;
    *p = hook;
    VirtualProtect(p, sizeof *p, old, &old);
    return 1;
}

/* Point every read-only-data slot holding `fn` (each vtable of a class that
   inherits it) at `hook`; the count swapped, and in *already those that held
   `hook` before. */
static int swap_vtable_slots(void *fn, void *hook, int *already) {
    int swapped = 0;
    *already = 0;
    const struct vtable_fn *known = vtable_fn_of(fn);
    if (known && known->count <= VTABLE_FN_SLOTS) {
        for (int i = 0; i < known->count; i++) swapped += swap_held_slot(known->slot[i], fn, hook, already);
        return swapped;
    }
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++, s++) {
        if (s->Characteristics & (IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_WRITE)) continue;
        void **p = (void **)(base + s->VirtualAddress), **end = (void **)(base + s->VirtualAddress + s->Misc.VirtualSize);
        for (; p < end; p++) swapped += swap_held_slot(p, fn, hook, already);
    }
    return swapped;
}

/* OnlineTick's body after its prologue (push rbx; sub rsp, 20h): the subsystem
   at +0x560, then SteamAPI_RunCallbacks when the client is up (exe RVA
   0x6a7b580 on CU4, vtable slot 6 at 0xbc86b00). */
static const unsigned char ONLINE_TICK[] = {0x48, 0x8B, 0x81, 0x60, 0x05, 0x00, 0x00, 0x48, 0x8B, 0xD9, 0x80,
                                            0xB8, 0xE0, 0x00, 0x00, 0x00, 0x00, 0x74, 0x06, 0xFF, 0x15};
static const unsigned char ONLINE_TICK_PROLOGUE[] = {0x40, 0x53, 0x48, 0x83, 0xEC, 0x20};

static const char *hook_online_tick_slot(void) {
    static char why[80];
    int hits;
    unsigned char *body = scan_get(SCAN_ONLINE_TICK, &hits);
    if (!body) {
        snprintf(why, sizeof why, "OnlineTick pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *fn = body - sizeof ONLINE_TICK_PROLOGUE;
    if (memcmp(fn, ONLINE_TICK_PROLOGUE, sizeof ONLINE_TICK_PROLOGUE) != 0) return "OnlineTick prologue differs, left alone";
    void **slot = find_vtable_slot(fn, &hits);
    if (!slot) {
        void **ours = find_vtable_slot((void *)hook_online_tick, &hits);
        if (ours) return "already hooked";
        snprintf(why, sizeof why, "OnlineTick is in %d vtable slots, left alone", hits);
        return why;
    }
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    real_online_tick = (online_tick_t)fn;
    *slot = (void *)hook_online_tick;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

/* --- Joins by connection string on the Xbox app ---------------------------

   The Xbox app's exe has no Steam subsystem. Its GDK one takes a "join game"
   as an invite URI: FOnlineSessionGDK registers a callback with
   XGameInviteRegisterForEvent (Game Pass CU4 0x663bf40, `(session, const
   char *uri)`), which reads `connectionString`, `sender` and `invitedUser`
   from the URI's query and queues the join for the subsystem's next tick;
   the invited user must be a signed-in one, or it asks Xbox to sign them in.
   So the request is delivered the way Xbox delivers one: from the GDK
   subsystem's own tick (FTSTickerObjectBase::Tick at subsystem+0x70, 0x6686270),
   with the session from subsystem+0xF8 and the player's XUID from the
   subsystem's XUID -> XUserHandle map at +0x208 (docs/game_pass.md). */

typedef unsigned char(__fastcall *gdk_tick_t)(void *ticker, float delta);
typedef void(__fastcall *gdk_invite_t)(void *session, const char *uri);

static gdk_tick_t real_gdk_tick;
static gdk_invite_t gdk_invite;

#define GDK_TICKER 0x70         /* the subsystem's FTSTickerObjectBase */
#define GDK_SESSION 0xF8        /* TSharedPtr<FOnlineSessionGDK> */
#define GDK_SESSION_OWNER 0x2D8 /* the session's subsystem */
#define GDK_USERS 0x208         /* TMap<uint64 XUID, XUserHandle>, 0x38-byte elements */

static const unsigned char GDK_TICK[] = {
    0x40, 0x55, 0x56, 0x41, 0x55, 0x41, 0x57, 0x48, 0x8D, 0xAC, 0x24, 0xC8, 0xFC, 0xFF, 0xFF, 0x48, 0x81, 0xEC, 0x38,
    0x04, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x84, 0x24, 0xF0, 0x03, 0x00, 0x00, 0x48, 0x8B, 0x05, 0x00, 0x00, 0x00, 0x00,
    0x48, 0x33, 0xC4, 0x48, 0x89, 0x85, 0xE0, 0x02, 0x00, 0x00, 0x45, 0x33, 0xFF, 0x48, 0x89, 0x4D, 0xB0, 0x41, 0x8B,
    0xF7, 0x44, 0x89, 0x7C, 0x24, 0x70, 0xC5, 0x78, 0x28, 0xC1, 0x4C, 0x8B, 0xE9, 0xE8};
static const unsigned char GDK_TICK_MASK[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char GDK_INVITE[] = {
    0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0xAC, 0x24, 0x60, 0xFE, 0xFF,
    0xFF, 0x48, 0x81, 0xEC, 0xA0, 0x02, 0x00, 0x00, 0x48, 0x8B, 0x05, 0x00, 0x00, 0x00, 0x00, 0x48, 0x33, 0xC4,
    0x48, 0x89, 0x85, 0x90, 0x01, 0x00, 0x00, 0x4C, 0x8B, 0xE9, 0x48, 0x8D, 0x4D, 0x70, 0xE8, 0x00, 0x00, 0x00,
    0x00, 0x45, 0x33, 0xF6, 0x33, 0xFF, 0x33, 0xF6, 0x4C, 0x89};
static const unsigned char GDK_INVITE_MASK[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1};

/* The first signed-in player's XUID, or 0. */
static unsigned long long gdk_local_xuid(unsigned char *subsystem) {
    unsigned char *users = subsystem + GDK_USERS;
    unsigned char *elements = *(unsigned char **)users;
    int num = *(int *)(users + 8);
    unsigned *heap_bits = *(unsigned **)(users + 0x20);
    unsigned *bits = heap_bits ? heap_bits : (unsigned *)(users + 0x10);
    for (int i = 0; elements && i < num && i < 64; i++) {
        if (!(bits[i / 32] >> (i % 32) & 1)) continue;
        unsigned long long xuid = *(unsigned long long *)(elements + (size_t)i * 0x38);
        if (xuid) return xuid;
    }
    return 0;
}

static void deliver_gdk_join(unsigned char *subsystem, struct join_request *req) {
    char reply[128];
    __try {
        unsigned char *session = *(unsigned char **)(subsystem + GDK_SESSION);
        unsigned long long xuid = gdk_local_xuid(subsystem);
        if (!session || !in_image(*(void **)session) || *(unsigned char **)(session + GDK_SESSION_OWNER) != subsystem) {
            snprintf(reply, sizeof reply, "error the GDK session interface was not found\n");
        } else if (!xuid) {
            snprintf(reply, sizeof reply, "error no Xbox user is signed in\n");
        } else {
            static char uri[sizeof req->connect + 160];
            snprintf(uri, sizeof uri,
                     "ms-xbl-mjolnir://inviteHandleAccept/?invitedUser=%llu&sender=%llu&connectionString=%s", xuid,
                     req->friend_id, req->connect);
            gdk_invite(session, uri);
            snprintf(reply, sizeof reply, "delivered\n");
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        snprintf(reply, sizeof reply, "error the GDK invite handler faulted (0x%08lx)\n",
                 (unsigned long)GetExceptionCode());
    }
    fireteam_log("join: %.*s", (int)strcspn(reply, "\n"), reply);
    write_reply("join_reply.txt", reply, strlen(reply));
    free(req);
}

/* The invite the handler builds reaches nobody who joins. The handler parks
   it, the subsystem's tick turns it into a search result and raises
   OnSessionUserInviteAccepted on the GDK session interface (2026-10-10, all
   verified in the log). The only listener there is that interface's Online
   Services adapter, and nothing subscribes to the join event it re-raises.
   The game's join listens on the other session interface, PlayFab's, whose
   adapter is bound with the same delegate type. And the result names the
   connection string CUSTOMJOININFO, the GDK subsystem's key, while PlayFab's
   join reads CONNECTIONSTRING.

   So for a join this file delivered, the GDK session's
   TriggerOnSessionUserInviteAcceptedDelegates (IOnlineSession vtable +0x348)
   renames the setting and raises the invite on PlayFab's session instead.
   The game then leaves its fireteam and joins as it does on Steam. */
#define SESSION_TRIGGER_INVITE 0x348 /* IOnlineSession vtable slot */
#define SESSION_INVITE_LISTENERS 0x1E8 /* the multicast's invocation list */
#define RESULT_SETTINGS 0x28           /* FOnlineSessionSearchResult -> FOnlineSessionSettings */
#define SETTINGS_MAP 0x38              /* TMap<FName, FOnlineSessionSetting>, 0x38-byte elements */

typedef void(__fastcall *trigger_invite_t)(void *session, unsigned char ok, int controller, void *user_id, void *result);
static trigger_invite_t real_gdk_trigger;
static void *gdk_session_seen;
static volatile LONG64 gdk_join_until; /* GetTickCount64 deadline for a join we delivered */

/* Listener `index` (its delegate instance) on a session's invite delegate. */
static unsigned long long *invite_listener(unsigned char *session, int index) {
    unsigned char *list = *(unsigned char **)(session + SESSION_INVITE_LISTENERS);
    int num = *(int *)(session + SESSION_INVITE_LISTENERS + 8);
    if (!list || index >= num || num > 64) return NULL;
    return *(unsigned long long **)(list + (size_t)index * 0x10);
}

/* The heap holds one delegate instance per adapter; the instance's +0x18
   is its adapter, and the session it sits on is a pointer the adapter
   holds whose invite listeners include that instance. */
static int scan_for(unsigned long long *q, size_t n, unsigned long long want, unsigned long long **hits, int max) {
    int found = 0;
    __try {
        for (size_t i = 0; i < n && found < max; i++)
            if (q[i] == want) hits[found++] = q + i;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return found;
}

static unsigned char *session_of(unsigned long long *inst) {
    __try {
        unsigned char *adapter = (unsigned char *)inst[3];
        if (!adapter || !in_image(*(void **)adapter)) return NULL;
        for (int k = 0; k < 0x500 / 8; k++) {
            __try {
                unsigned char *cand = *(unsigned char **)(adapter + k * 8);
                if (!cand || !in_image(*(void **)cand)) continue;
                for (int j = 0; j < 8; j++) {
                    unsigned long long *l = invite_listener(cand, j);
                    if (!l) break;
                    if (l == inst) return cand;
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return NULL;
}

static unsigned char *find_playfab_session(unsigned char *gdk_session) {
    static unsigned char *cached;
    unsigned long long *mine = invite_listener(gdk_session, 0);
    if (!mine) return NULL;
    unsigned long long want = mine[0];
    /* The base IOnlineSession implementation, shared by every session interface. */
    trigger_invite_t trigger = real_gdk_trigger;
    if (cached) {
        __try {
            unsigned long long *l = invite_listener(cached, 0);
            if (l && l[0] == want && *(void **)(*(unsigned char **)cached + SESSION_TRIGGER_INVITE) == (void *)trigger)
                return cached;
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
        cached = NULL;
    }
    unsigned long long *hits[16];
    int found = 0;
    MEMORY_BASIC_INFORMATION mbi;
    unsigned char *p = NULL;
    while (found < 16 && VirtualQuery(p, &mbi, sizeof mbi)) {
        if (mbi.State == MEM_COMMIT && mbi.Type == MEM_PRIVATE && mbi.Protect == PAGE_READWRITE)
            found += scan_for((unsigned long long *)mbi.BaseAddress, mbi.RegionSize / 8, want, hits + found, 16 - found);
        p = (unsigned char *)mbi.BaseAddress + mbi.RegionSize;
    }
    for (int i = 0; i < found && !cached; i++) {
        if (hits[i] == mine) continue;
        unsigned char *s = session_of(hits[i]);
        if (s && s != gdk_session && *(void **)(*(unsigned char **)s + SESSION_TRIGGER_INVITE) == (void *)trigger)
            cached = s;
    }
    fireteam_log("join: %d Online Services adapter(s); the other session interface %p", found, (void *)cached);
    return cached;
}

/* Rename the result's CUSTOMJOININFO setting to CONNECTIONSTRING. Only while
   the map has a single hash bucket (under four settings), where a lookup
   walks every element and the key's hash does not matter. */
static int rename_join_setting(unsigned char *result) {
    if (!resolve()) return 0;
    unsigned long long from = 0, to = 0;
    fname_ctor(&from, L"CUSTOMJOININFO", FNAME_ADD, NULL);
    fname_ctor(&to, L"CONNECTIONSTRING", FNAME_ADD, NULL);
    unsigned char *map = result + RESULT_SETTINGS + SETTINGS_MAP;
    unsigned char *elements = *(unsigned char **)map;
    int num = *(int *)(map + 8);
    int hash_size = *(int *)(map + 0x48);
    if (hash_size != 1) {
        fireteam_log("join: the invite's settings have %d hash buckets, left alone", hash_size);
        return 0;
    }
    for (int i = 0; elements && i < num && i < 8; i++) {
        unsigned long long *key = (unsigned long long *)(elements + (size_t)i * 0x38);
        if (*key == to) return 1;
        if (*key == from) {
            *key = to;
            return 1;
        }
    }
    return 0;
}

static void __fastcall hook_gdk_trigger(void *session, unsigned char ok, int controller, void *user_id, void *result) {
    if (ok && result && GetTickCount64() < (ULONGLONG)gdk_join_until) {
        InterlockedExchange64(&gdk_join_until, 0);
        unsigned char *playfab = NULL;
        int renamed = 0;
        __try {
            renamed = rename_join_setting((unsigned char *)result);
            playfab = find_playfab_session((unsigned char *)session);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("join: the invite was unreadable (0x%08lx)", (unsigned long)GetExceptionCode());
        }
        if (playfab && renamed) {
            fireteam_log("join: the invite goes to the PlayFab session");
            real_gdk_trigger(playfab, ok, controller, user_id, result);
            return;
        }
        fireteam_log("join: the invite stays on the Xbox session (setting %s, PlayFab session %s)",
                     renamed ? "renamed" : "not found", playfab ? "found" : "not found");
    }
    real_gdk_trigger(session, ok, controller, user_id, result);
}

static const char *hook_gdk_trigger_slot(unsigned char *session) {
    if (session == gdk_session_seen) return NULL;
    gdk_session_seen = session;
    void **slot = (void **)(*(unsigned char **)session + SESSION_TRIGGER_INVITE);
    if (*slot == (void *)hook_gdk_trigger) return "already hooked";
    if (!in_image(*slot)) return "invite trigger is not in the exe, left alone";
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    real_gdk_trigger = (trigger_invite_t)*slot;
    *slot = (void *)hook_gdk_trigger;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

static unsigned char __fastcall hook_gdk_tick(void *ticker, float delta) {
    unsigned char *subsystem = (unsigned char *)ticker - GDK_TICKER;
    struct join_request *req = (struct join_request *)InterlockedExchangePointer((void *volatile *)&pending_join, NULL);
    if (req) {
        unsigned char *session = *(unsigned char **)(subsystem + GDK_SESSION);
        const char *why = session ? hook_gdk_trigger_slot(session) : "no session";
        if (why) fireteam_log("join: GDK session invite trigger: %s", why);
        InterlockedExchange64(&gdk_join_until, (LONG64)(GetTickCount64() + 30000));
        deliver_gdk_join(subsystem, req);
    }
    return real_gdk_tick(ticker, delta);
}

static const char *hook_gdk_tick_slot(void) {
    static char why[80];
    int hits;
    unsigned char *invite = scan_get(SCAN_GDK_INVITE, &hits);
    if (!invite) {
        snprintf(why, sizeof why, "invite handler pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *fn = scan_get(SCAN_GDK_TICK, &hits);
    if (!fn) {
        snprintf(why, sizeof why, "subsystem tick pattern matched %d times, left alone", hits);
        return why;
    }
    void **slot = find_vtable_slot(fn, &hits);
    if (!slot) {
        if (find_vtable_slot((void *)hook_gdk_tick, &hits)) return "already hooked";
        snprintf(why, sizeof why, "subsystem tick is in %d vtable slots, left alone", hits);
        return why;
    }
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    gdk_invite = (gdk_invite_t)invite;
    real_gdk_tick = (gdk_tick_t)fn;
    *slot = (void *)hook_gdk_tick;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

/* --- Keeping the lobby through a solo start ------------------------------ */

/* A match started with the host alone leaves the PlayFab lobby about a minute
   in: the game's session flow asks Online Services' LeaveSession with
   bDestroySession set, and the OSS adapter's LeaveSession (exe RVA 0x7a592f0
   on CU4, the only pointer to it a vtable slot at 0xc1153b0) calls the
   PlayFab session's DestroySession, which leaves the lobby (2026-10-02).
   FLeaveSession::Params: local account (4 bytes), the session's FName (+4),
   bDestroySession (+0xc). Clearing the flag does not help: the other branch
   unregisters the player and leaves the lobby all the same. So this hook only
   logs; a public game keeps its lobby by refusing PFLobbyLeave itself
   (hook_lobby_leave). The body pattern is the flag's own test. */
typedef void *(__fastcall *leave_session_t)(void *self, void *out, unsigned char *params);

static leave_session_t real_leave_session;

static const unsigned char LEAVE_SESSION[] = {0x41, 0x80, 0x7D, 0x0C, 0x00, 0x4C, 0x89, 0xB4, 0x24, 0x98, 0x01,
                                              0x00, 0x00, 0x4C, 0x89, 0xBC, 0x24, 0x90, 0x01, 0x00, 0x00};
static const unsigned char LEAVE_SESSION_PROLOGUE[] = {0x4C, 0x8B, 0xDC, 0x55, 0x41, 0x54};
#define LEAVE_SESSION_BODY 0x74

/* The Online Services op runner (exe 0x6a2c740) calls LeaveSession through a
   continuation object it keeps in rsi: the queued call's object (+0x18), its
   member function pointer (+0x30, a vcall thunk) and this-adjust (+0x38). The
   thunk names who queued the leave, the code that decides it; a stub in front
   of the hook saves rsi into leave_runner_rsi (2026-10-03). */
static volatile unsigned long long *leave_runner_rsi;

static void log_leave_continuation(void) {
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    unsigned char *obj = leave_runner_rsi ? (unsigned char *)*leave_runner_rsi : NULL;
    if (!obj) return;
    __try {
        char line[400];
        size_t at = 0;
        for (int k = 0; k < 0x48; k += 8) {
            unsigned char *v = *(unsigned char **)(obj + k);
            if (in_image(v))
                at += (size_t)snprintf(line + at, sizeof line - at, " +%02x=exe+%llx", k, (unsigned long long)(v - base));
            else
                at += (size_t)snprintf(line + at, sizeof line - at, " +%02x=%p", k, (void *)v);
            if (at >= sizeof line - 40) break;
        }
        fireteam_log("session: LeaveSession continuation%s", line);
        unsigned char *pmf = *(unsigned char **)(obj + 0x30);
        if (in_image(pmf))
            fireteam_log("session: its function starts %02x %02x %02x %02x %02x %02x %02x %02x %02x %02x %02x %02x",
                         pmf[0], pmf[1], pmf[2], pmf[3], pmf[4], pmf[5], pmf[6], pmf[7], pmf[8], pmf[9], pmf[10],
                         pmf[11]);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("session: LeaveSession continuation unreadable");
    }
}

static void *__fastcall hook_leave_session(void *self, void *out, unsigned char *params) {
    if (params) {
        fireteam_log("session: LeaveSession name %u/%u destroy %u", *(unsigned *)(params + 4),
                     *(unsigned *)(params + 8), params[0xc]);
        log_leave_continuation();
    }
    in_leave_session++;
    void *result = real_leave_session(self, out, params);
    in_leave_session--;
    return result;
}

/* The public Online Services LeaveSession (exe 0x69f1910 on CU4) sits at slot
   0x48 of the same vtable whose slot 0x1b0 holds the work it queues (the hook
   above). Whoever calls it decides the leave, and is on the stack here. */
typedef void *(__fastcall *leave_session_public_t)(void *self, void *out, unsigned char *params);
static leave_session_public_t real_leave_session_public;
static const unsigned char LEAVE_SESSION_PUBLIC_PROLOGUE[] = {0x40, 0x55, 0x53, 0x57, 0x41, 0x55, 0x41, 0x56,
                                                              0x48, 0x8D, 0x6C, 0x24, 0xC9};



/* The public LeaveSession hands the caller a shared pointer pair in `out`:
   the object (its vtable slot +0x28 is called with the caller's continuation)
   and its reference controller. When the anti-cheat kick is refused, give the
   caller an object whose slot does nothing; the caller frees its continuation
   itself and the session stays joined. */
typedef void *(__fastcall *leave_task_call_t)(void *task, void *continuation);
static void *__fastcall ignore_leave_task(void *task, void *continuation) {
    (void)task;
    (void)continuation;
    return NULL;
}
static leave_task_call_t fake_leave_task_vtable[6] = {ignore_leave_task, ignore_leave_task, ignore_leave_task,
                                                      ignore_leave_task, ignore_leave_task, ignore_leave_task};
static struct {
    leave_task_call_t *vtable;
} fake_leave_task = {fake_leave_task_vtable};

static void mjolnir_set_join_time(void) {
    join_time_ms = GetTickCount64();
}

/* An explicit fireteam departure, including a failed content check, must
   reach the engine even if the guest joined just a moment ago. Otherwise
   the player model records a leave that the session never receives. */
__declspec(dllexport) int mjolnir_fireteam_leaving(void *L) {
    (void)L;
    join_time_ms = 0;
    return 0;
}

static void *__fastcall hook_leave_session_public(void *self, void *out, unsigned char *params) {
    char line[CALLER_STACK];
    caller_stack(line);
    fireteam_log("session: LeaveSession asked (name %u/%u destroy %u) from%s", params ? *(unsigned *)(params + 4) : 0u,
                 params ? *(unsigned *)(params + 8) : 0u, params ? params[0xc] : 0u, line);

    /* Anti-cheat kicks happen ~2 seconds after join with -noeac. Block them,
       for a join into a MJOLNIR lobby only (the join time is set there). */
    ULONGLONG saved = join_time_ms;
    if (saved) {
        ULONGLONG now = GetTickCount64();
        ULONGLONG elapsed = now - saved;
        if (elapsed < 10000) {
            fireteam_log("session: blocking early LeaveSession (anti-cheat kick, %llu ms after join)", elapsed);
            if (out) {
                *(void **)out = &fake_leave_task;
                *((void **)out + 1) = NULL;
            }
            return out;
        }
        join_time_ms = 0;
    }

    /* A real leave: the CU5 kick hold, if this machine joined a MJOLNIR lobby,
       ends with the session it was for. */
    hold_anti_cheat_kick(0);
    drop_held_world("LeaveSession");
    return real_leave_session_public(self, out, params);
}

/* CU5's anti-cheat readiness tick (exe 0x8050230, vtable slot +0x308) shows
   the "Protected multiplayer is unavailable while Easy Anti-Cheat is
   disabled." error when -noeac leaves its channel disabled. It builds the
   error text and calls [rax+0xbb8] (exe 0x805057f); that call resolves through
   the online services error flow to public LeaveSession (0x70ea46a) and the
   frontend travel, kicking a joiner ~4 s after PFMultiplayerJoinLobby. The
   pattern stops just before the call so the scan still verifies after the
   call is patched; skipping the call leaves the error text's cleanup and the
   tick's "handled" byte in place, so it never retries.
   The call is only held off while this machine is in a join mjolnir_join
   made, into a MJOLNIR lobby: an official session (Firefight matchmaking)
   keeps the shipped call, and so keeps its own anti-cheat check.
   The pattern starts at the store before it ([rbx+0x8e]; a twin error path
   stores [rbx+0xa0]) and masks the global's displacement and the call's
   target, so the one pattern finds the call in both Steam CU5 builds and the
   Game Pass one (1174353). */
static const unsigned char EAC_DISABLED_PRELUDE[] = {
    0xC5, 0xFC, 0x11, 0x8B, 0x8E, 0x00, 0x00, 0x00,
    0x48, 0x8B, 0x7E, 0x28, 0x48, 0x85, 0xFF, 0x74, 0x30, 0x48, 0x8B, 0x7F, 0x30, 0x48, 0x85, 0xFF, 0x74, 0x27,
    0x80, 0x3D, 0x65, 0x16, 0xAF, 0x05, 0x00, 0x74, 0x0B, 0x48, 0x8B, 0xCF, 0xC5, 0xF8, 0x77, 0xE8, 0xCE, 0xB6,
    0x9A, 0xFB, 0x48, 0x8B, 0x07, 0x48, 0x8D, 0x55, 0xD0, 0x48, 0x8B, 0xCF, 0xC5, 0xF8, 0x77};
static const unsigned char EAC_DISABLED_MASK[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
typedef char eac_disabled_mask_fits[sizeof EAC_DISABLED_MASK == sizeof EAC_DISABLED_PRELUDE ? 1 : -1];
static const unsigned char EAC_DISABLED_CALL[] = {0xFF, 0x90, 0xB8, 0x0B, 0x00, 0x00};
static const unsigned char EAC_DISABLED_SKIP[] = {0x33, 0xC0, 0x90, 0x90, 0x90, 0x90};
typedef char eac_disabled_skip_fits[sizeof EAC_DISABLED_SKIP == sizeof EAC_DISABLED_CALL ? 1 : -1];

static unsigned char *eac_disabled_call;

/* The call's six bytes: skipped (on) while a MJOLNIR join is held, the
   shipped call (off) otherwise. */
static void hold_anti_cheat_kick(int on) {
    unsigned char *at = eac_disabled_call;
    if (!at) return;
    const unsigned char *want = on ? EAC_DISABLED_SKIP : EAC_DISABLED_CALL;
    if (memcmp(at, want, sizeof EAC_DISABLED_CALL) == 0) return;
    DWORD old;
    if (!VirtualProtect(at, sizeof EAC_DISABLED_CALL, PAGE_EXECUTE_READWRITE, &old)) return;
    memcpy(at, want, sizeof EAC_DISABLED_CALL);
    VirtualProtect(at, sizeof EAC_DISABLED_CALL, old, &old);
    FlushInstructionCache(GetCurrentProcess(), at, sizeof EAC_DISABLED_CALL);
}

static const char *suppress_eac_disabled_call(void) {
    static char why[96];
    int hits;
    unsigned char *at = scan_get(SCAN_EAC_DISABLED, &hits);
    if (!at) {
        snprintf(why, sizeof why, "EAC-disabled error pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *call = at + sizeof EAC_DISABLED_PRELUDE;
    if (memcmp(call, EAC_DISABLED_CALL, sizeof EAC_DISABLED_CALL) != 0) return "EAC-disabled call bytes differ, left alone";
    eac_disabled_call = call;
    return "held off only in a MJOLNIR lobby";
}

/* The public Online Services CreateSession (exe 0x69f0340 on CU4), two slots
   before LeaveSession in ISessions' order: whoever asks for the game's
   session (and so its lobby) is on the stack here. */
static leave_session_public_t real_create_session_public;

static void *__fastcall hook_create_session_public(void *self, void *out, unsigned char *params) {
    char line[CALLER_STACK];
    caller_stack(line);
    fireteam_log("session: CreateSession asked from%s", line);
    return real_create_session_public(self, out, params);
}

static const char *hook_leave_session_slot(void) {
    static char why[80];
    int hits;
    unsigned char *body = scan_get(SCAN_LEAVE_SESSION, &hits);
    if (!body) {
        snprintf(why, sizeof why, "LeaveSession pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *fn = body - LEAVE_SESSION_BODY;
    if (memcmp(fn, LEAVE_SESSION_PROLOGUE, sizeof LEAVE_SESSION_PROLOGUE) != 0) return "LeaveSession prologue differs, left alone";
    void **slot = find_vtable_slot(fn, &hits);
    if (!slot) {
        if (find_vtable_slot((void *)hook_leave_session, &hits)) return "already hooked";
        snprintf(why, sizeof why, "LeaveSession is in %d vtable slots, left alone", hits);
        return why;
    }
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    real_leave_session = (leave_session_t)fn;
    /* stub: mov [rip+0x39], rsi ; jmp [rip+0] -> hook_leave_session ; rsi kept at +0x40 */
    unsigned char *stub = (unsigned char *)VirtualAlloc(NULL, 0x80, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!stub) return "VirtualAlloc failed";
    stub[0] = 0x48;
    stub[1] = 0x89;
    stub[2] = 0x35;
    *(int *)(stub + 3) = 0x40 - 7;
    stub[7] = 0xFF;
    stub[8] = 0x25;
    *(int *)(stub + 9) = 0;
    *(void **)(stub + 13) = (void *)hook_leave_session;
    leave_runner_rsi = (volatile unsigned long long *)(stub + 0x40);
    *slot = (void *)stub;
    /* The public entry, 0x1b0 - 0x48 bytes before it in the same vtable. */
    void **pub = slot - (0x1b0 - 0x48) / sizeof(void *);
    if (in_image(*pub) && memcmp(*pub, LEAVE_SESSION_PUBLIC_PROLOGUE, sizeof LEAVE_SESSION_PUBLIC_PROLOGUE) == 0) {
        DWORD old2;
        if (VirtualProtect(pub, sizeof *pub, PAGE_READWRITE, &old2)) {
            real_leave_session_public = (leave_session_public_t)*pub;
            *pub = (void *)hook_leave_session_public;
            VirtualProtect(pub, sizeof *pub, old2, &old2);
            fireteam_log("LeaveSession public entry: hooked");
        }
        void **create = pub - 2;
        if (in_image(*create) && VirtualProtect(create, sizeof *create, PAGE_READWRITE, &old2)) {
            real_create_session_public = (leave_session_public_t)*create;
            *create = (void *)hook_create_session_public;
            VirtualProtect(create, sizeof *create, old2, &old2);
            fireteam_log("CreateSession public entry: hooked");
        }
    } else {
        fireteam_log("LeaveSession public entry: not where expected, left alone");
    }
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

/* UBlamOnlineSessionSubsystem::SetSessionRunning (exe 0x7abb940 on CU4) runs at
   a match's start. With more than one session member it locks the lobby's
   membership; with one (a host alone) it leaves the session to play offline:
   the LeaveSession that dropped a solo host's lobby and kept anyone from
   joining (2026-10-03). While the game is public the member-count branch is
   made unconditional, so a host alone stays online.
       0x7abba88: cmp eax, 1 / jg +6c (7F 6C) -> jmp +6c (EB 6C) */
static const unsigned char SOLO_SESSION_BRANCH[] = {0x83, 0xF8, 0x01, 0x7F, 0x6C, 0x44, 0x8B, 0x87, 0xE8, 0x02,
                                                    0x00, 0x00, 0x48, 0x8D, 0x55, 0xC8, 0x80, 0xA7, 0x70, 0x02};
/* The jg as shipped (7F), or the jmp an earlier load of this DLL left (EB). */
static const unsigned char SOLO_SESSION_MASK[] = {1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char SOLO_SESSION_BRANCH_CU5[] = {0x83, 0xFE, 0x01, 0x7F, 0xB6, 0x44, 0x8B, 0x83, 0x50, 0x03,
                                                        0x00, 0x00, 0x48, 0x8D, 0x55, 0xD8, 0x80, 0xA3, 0xD8, 0x02,
                                                        0x00, 0x00, 0x7F};
static const unsigned char SOLO_SESSION_MASK_CU5[] = {1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static unsigned char *solo_session_branch;

static const char *stay_online_alone(int on) {
    /* Test copies on one account always count one session member, however
       many copies have joined: each match would start offline. */
    if (test_instance()) on = 1;
    if (!solo_session_branch) {
        int hits;
        unsigned char *branch = scan_get(SCAN_SOLO_SESSION, &hits);
        if (!branch || (branch[3] != 0x7F && branch[3] != 0xEB)) return "SetSessionRunning branch not found, left alone";
        solo_session_branch = branch;
    }
    unsigned char want = on ? 0xEB : 0x7F;
    if (solo_session_branch[3] == want) return on ? "stays online alone" : "as shipped";
    DWORD old;
    if (!VirtualProtect(solo_session_branch + 3, 1, PAGE_EXECUTE_READWRITE, &old)) return "VirtualProtect failed";
    solo_session_branch[3] = want;
    VirtualProtect(solo_session_branch + 3, 1, old, &old);
    FlushInstructionCache(GetCurrentProcess(), solo_session_branch + 3, 1);
    return on ? "stays online alone" : "as shipped";
}

/* --- Joining a match under way ------------------------------------------- */

/* The match's game mode (BP_MeteoriteGameMode, native override at exe 0x7b552b0
   on CU4, vtable slot 0x848) calls AGameModeBase::PreLogin and then, whenever
   that passed, refuses the login with "Cannot join - game is already in
   progress". The joiner's network-failure handler maps the text to a
   rejection and leaves the session: the "Disconnected from host" of every
   join into a running match (2026-10-03). With the refusal skipped, the
   joiner got into the match and crashed: the host's Spartan replicated in,
   and AMeteoritePawn::BeginPlay (exe 0x7b16500) dereferenced the BlamEngine
   module's running game, which a joiner's simulation never started. So the
   refusal stays for a private game; a public one calls the stock PreLogin
   alone, and the simulation side below puts the joiner in the running game
   (native\join_in_progress.txt = 0 turns that off).
   The pattern is the override's prologue up to its call of the stock one. */
struct fstring {
    wchar_t *data;
    int num, max;
};
typedef void(__fastcall *pre_login_t)(void *self, void *options, void *address, void *unique_id, struct fstring *error);
static pre_login_t real_pre_login, stock_pre_login;

static const unsigned char PRE_LOGIN[] = {0x40, 0x53, 0x56, 0x48, 0x83, 0xEC, 0x68, 0x48, 0x8B, 0x9C, 0x24, 0xA0,
                                          0x00, 0x00, 0x00, 0x49, 0x8B, 0xF1, 0x48, 0x89, 0x5C, 0x24, 0x20, 0xE8};
/* After the call: cmp dword [rbx+8], 1 / jg (an error already) ... lea r15, the refusal. */
static const unsigned char PRE_LOGIN_AFTER[] = {0x83, 0x7B, 0x08, 0x01, 0x0F, 0x8F};
#define PRE_LOGIN_REFUSAL_LEA 0x36
static const unsigned char PRE_LOGIN_CU5[] = {0x48, 0x8B, 0xC4, 0x55, 0x48, 0x8D, 0x68, 0xA9, 0x48, 0x81,
                                              0xEC, 0xA0, 0x00, 0x00, 0x00, 0x48, 0x89, 0x58, 0x08, 0x48};
#define PRE_LOGIN_CALL_CU5 0xec
static const unsigned char PRE_LOGIN_AFTER_CU5[] = {0x83, 0x7F, 0x08, 0x01, 0x0F, 0x8F};
#define PRE_LOGIN_REFUSAL_LEA_CU5 0x173
static const wchar_t IN_PROGRESS[] = L"Cannot join - game is already in progress";

static volatile LONG join_in_progress;

static void __fastcall hook_pre_login(void *self, void *options, void *address, void *unique_id, struct fstring *error) {
    int open = keep_lobby && join_in_progress;
    (open ? stock_pre_login : real_pre_login)(self, options, address, unique_id, error);
    char text[120] = "accepted";
    if (error && error->num > 1 && error->data) {
        int i = 0;
        for (; i < (int)sizeof text - 1 && error->data[i]; i++) text[i] = error->data[i] < 0x80 ? (char)error->data[i] : '?';
        text[i] = 0;
    }
    fireteam_log("login: PreLogin (%s): %s", open ? "public game, joins in progress" : "as shipped", text);
}

static const char *hook_pre_login_slots(void) {
    static char why[80];
    if (real_pre_login) return "already hooked";
    int hits;
    unsigned char *fn = scan_get(SCAN_PRE_LOGIN, &hits);
    if (!fn) {
        snprintf(why, sizeof why, "PreLogin pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *after, *lea, *stock;
    if (is_cu5_exe()) {
        if (fn[PRE_LOGIN_CALL_CU5] != 0xE8) return "PreLogin call differs, left alone";
        after = fn + PRE_LOGIN_CALL_CU5 + 5;
        if (memcmp(after, PRE_LOGIN_AFTER_CU5, sizeof PRE_LOGIN_AFTER_CU5) != 0)
            return "PreLogin body differs, left alone";
        lea = fn + PRE_LOGIN_REFUSAL_LEA_CU5;
        if (lea[0] != 0x48 || lea[1] != 0x8D || lea[2] != 0x05)
            return "PreLogin refusal not where expected, left alone";
        const wchar_t *refusal = (const wchar_t *)(lea + 7 + *(int *)(lea + 3));
        if (!in_image(refusal) || wcscmp(refusal, IN_PROGRESS) != 0)
            return "PreLogin refuses something else, left alone";
        stock = after + *(int *)(after - 4);
        if (!in_image(stock)) return "stock PreLogin not found, left alone";
    } else {
        after = fn + sizeof PRE_LOGIN + 4;
        if (memcmp(after, PRE_LOGIN_AFTER, sizeof PRE_LOGIN_AFTER) != 0) return "PreLogin body differs, left alone";
        lea = fn + PRE_LOGIN_REFUSAL_LEA;
        if (lea[0] != 0x4C || lea[1] != 0x8D || lea[2] != 0x3D)
            return "PreLogin refusal not where expected, left alone";
        const wchar_t *refusal = (const wchar_t *)(lea + 7 + *(int *)(lea + 3));
        if (!in_image(refusal) || wcscmp(refusal, IN_PROGRESS) != 0)
            return "PreLogin refuses something else, left alone";
        /* The stock PreLogin it calls first: the call's rel32 counts from `after`. It
           is in the stock game modes' vtables, so it must be in at least one. */
        stock = after + *(int *)(after - 4);
        int stock_hits;
        find_vtable_slot(stock, &stock_hits);
        if (!in_image(stock) || stock_hits == 0) return "stock PreLogin not found, left alone";
    }
    real_pre_login = (pre_login_t)fn;
    stock_pre_login = (pre_login_t)stock;
    /* Every class that inherits the override has it in its vtable. */
    int already;
    int swapped = swap_vtable_slots(fn, (void *)hook_pre_login, &already);
    if (!swapped) return already ? "already hooked" : "PreLogin is in no vtable, left alone";
    snprintf(why, sizeof why, "hooked in %d vtables", swapped);
    return why;
}

/* --- A joiner's pawn before its Blam game -------------------------------- */

/* AMeteoritePawn::BeginPlay (exe 0x7b16500 on CU4, BP_MeteoritePawn_C vtable
   slot 0x3a0) runs its parent BeginPlay, then binds to two event sources of
   the running Blam game: the BlamEngine module's engine (+0x10), its +0x40 and
   +0x60. A player let into a match under way (join_in_progress.txt) gets the
   host's pawns replicated before its own simulation has a game, both are
   null, and the bind crashed it (2026-10-03). Without a game the hook runs the
   parent BeginPlay alone and logs it, so the joiner lives on to show what its
   simulation does next. The module lookup is the one BeginPlay makes, read
   from its own code. */
typedef void(__fastcall *begin_play_t)(void *self);
typedef void *(__fastcall *module_manager_get_t)(void);
typedef void *(__fastcall *module_get_t)(void *manager, unsigned long long name);

static begin_play_t real_pawn_begin_play, pawn_parent_begin_play;
static module_manager_get_t module_manager_get;
static module_get_t module_get;

static const unsigned char PAWN_BEGIN_PLAY[] = {0x48, 0x89, 0x5C, 0x24, 0x18, 0x55, 0x56, 0x57, 0x41, 0x54,
                                                0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8B, 0xEC, 0x48,
                                                0x83, 0xEC, 0x50, 0xB2, 0x01, 0x48, 0x8B, 0xF9};
#define PAWN_PARENT_CALL 0x3b
#define PAWN_MODULE_MANAGER_CALL 0x18b
#define PAWN_GET_MODULE_CALL 0x197
#define PAWN_ENGINE_READS 0x1b7
/* mov r15, [rax+10h] / mov r13, [r15+40h] */
static const unsigned char PAWN_ENGINE_READ_BYTES[] = {0x4C, 0x8B, 0x78, 0x10, 0x4D, 0x8B, 0x6F, 0x40};

/* CU5 (0x8b756d3e): AMeteoritePawn::BeginPlay (0x7d90bc0) calls APawn::BeginPlay
   at +0x78 and delegates the BlamEngine module lookup + registration to a helper
   at +0x13f (0x7d90eb0). */
static const unsigned char PAWN_BEGIN_PLAY_CU5[] = {
    0x40, 0x53, 0x55, 0x56, 0x57, 0x48, 0x81, 0xEC, 0xB8, 0x00, 0x00, 0x00, 0x48, 0x8B, 0x05, 0,    0,    0,    0,
    0x48, 0x33, 0xC4, 0x48, 0x89, 0x84, 0x24, 0xA0, 0x00, 0x00, 0x00, 0x33, 0xED, 0x48, 0x8B, 0xF9, 0x48, 0x85, 0xC9,
    0x74, 0x4D, 0xE8, 0,    0,    0,    0,    0x48, 0x85, 0xC0, 0x74, 0x43, 0x0F, 0xB6, 0x88, 0x3A, 0x01, 0x00, 0x00};
static const unsigned char PAWN_BEGIN_PLAY_MASK_CU5[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
#define PAWN_PARENT_CALL_CU5 0x78
#define PAWN_ENGINE_HELPER_CALL_CU5 0x13f
#define PAWN_HELPER_MANAGER_CALL_CU5 0xa2
#define PAWN_HELPER_GET_CALL_CU5 0xaf
/* mov rbx, [rax+10h] at +0xb4 and mov rcx, [rbx+40h] at +0xdc in helper */
static const unsigned char PAWN_HELPER_ENGINE_PTR_CU5[] = {0x48, 0x8B, 0x58, 0x10};
static const unsigned char PAWN_HELPER_ENGINE_40_CU5[] = {0x48, 0x8B, 0x4B, 0x40};

static unsigned char *call_target(unsigned char *call) {
    return call[0] == 0xE8 ? call + 5 + *(int *)(call + 1) : NULL;
}

/* The BlamEngine module's engine and the parts of it that exist only while a
   Blam game runs: event sources at +0x40 and +0x60 (the pawn binds them) and
   +0x50 (the local player controller binds it). All NULL when unknown. */
struct blam_game {
    void *engine, *at40, *at50, *at60;
};

static struct blam_game blam_game_now(void) {
    struct blam_game g = {0};
    if (!module_get || !resolve()) return g;
    unsigned long long name = 0;
    fname_ctor(&name, L"BlamEngine", FNAME_ADD, NULL);
    __try {
        unsigned char *module = (unsigned char *)module_get(module_manager_get(), name);
        if (!module) return g;
        unsigned char *e = *(unsigned char **)(module + 0x10);
        g.engine = e;
        if (!e) return g;
        g.at40 = *(void **)(e + 0x40);
        g.at50 = *(void **)(e + 0x50);
        g.at60 = *(void **)(e + 0x60);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        memset(&g, 0, sizeof g);
    }
    return g;
}

static int blam_game_running(const struct blam_game *g) { return g->at40 && g->at50 && g->at60; }

static void __fastcall hook_pawn_begin_play(void *self) {
    struct blam_game g = blam_game_now();
    if (g.at40 && g.at60) {
        real_pawn_begin_play(self);
        return;
    }
    fireteam_log("pawn: BeginPlay %p before the Blam game (engine %p, +40 %p, +60 %p): parent BeginPlay only", self,
                 g.engine, g.at40, g.at60);
    pawn_parent_begin_play(self);
}

/* AMeteoritePawn::BeginPlay, with the module lookup and parent read from its
   code; NULL (and why) when the code is not what this was written against. */
static unsigned char *find_pawn_begin_play(const char **why) {
    static char text[80];
    int hits;
    unsigned char *fn = scan_get(SCAN_PAWN_BEGIN_PLAY, &hits);
    if (!fn) {
        snprintf(text, sizeof text, "pawn BeginPlay pattern matched %d times, left alone", hits);
        *why = text;
        return NULL;
    }
    unsigned char *parent, *manager, *get;
    if (is_cu5_exe()) {
        parent = call_target(fn + PAWN_PARENT_CALL_CU5);
        unsigned char *helper = call_target(fn + PAWN_ENGINE_HELPER_CALL_CU5);
        if (!helper || !in_image(helper)) {
            *why = "pawn BeginPlay helper differs, left alone";
            return NULL;
        }
        manager = call_target(helper + PAWN_HELPER_MANAGER_CALL_CU5);
        get = call_target(helper + PAWN_HELPER_GET_CALL_CU5);
        if (!parent || !manager || !get || !in_image(parent) || !in_image(manager) || !in_image(get) ||
            memcmp(helper + 0xb4, PAWN_HELPER_ENGINE_PTR_CU5, sizeof PAWN_HELPER_ENGINE_PTR_CU5) != 0 ||
            memcmp(helper + 0xdc, PAWN_HELPER_ENGINE_40_CU5, sizeof PAWN_HELPER_ENGINE_40_CU5) != 0) {
            *why = "pawn BeginPlay CU5 body differs, left alone";
            return NULL;
        }
    } else {
        parent = call_target(fn + PAWN_PARENT_CALL);
        manager = call_target(fn + PAWN_MODULE_MANAGER_CALL);
        get = call_target(fn + PAWN_GET_MODULE_CALL);
        if (!parent || !manager || !get || !in_image(parent) || !in_image(manager) || !in_image(get) ||
            memcmp(fn + PAWN_ENGINE_READS, PAWN_ENGINE_READ_BYTES, sizeof PAWN_ENGINE_READ_BYTES) != 0) {
            *why = "pawn BeginPlay body differs, left alone";
            return NULL;
        }
    }
    pawn_parent_begin_play = (begin_play_t)parent;
    module_manager_get = (module_manager_get_t)manager;
    module_get = (module_get_t)get;
    return fn;
}

static const char *hook_pawn_begin_play_slot(void) {
    static char why[80];
    if (real_pawn_begin_play) return "already hooked";
    const char *missing;
    unsigned char *fn = find_pawn_begin_play(&missing);
    if (!fn) return missing;
    int hits;
    void **slot = find_vtable_slot(fn, &hits);
    if (!slot) {
        snprintf(why, sizeof why, "pawn BeginPlay is in %d vtable slots, left alone", hits);
        return why;
    }
    DWORD old;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    real_pawn_begin_play = (begin_play_t)fn;
    *slot = (void *)hook_pawn_begin_play;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return "hooked";
}

/* --- A client's Blam game starts on its travel ----------------------------- */

/* A client's Blam game starts when the host's seamless travel reaches it:
   APlayerController::ClientTravelInternal calls PreClientTravel (vtable
   +0xf60, the game's override at exe 0x7ae84b0 on CU4), which calls
   UGameInstance::NotifyPreClientTravel (0x600a220); the BlamNetworkSession
   subsystem listens, builds the destination URL and queues the simulation's
   start, whose join-request follows the same second (2026-10-03, PC 2's log).
   A joiner into a match under way connects straight into the map and never
   travels, so its Blam game never starts. The hook logs every PreClientTravel;
   the world hold below replays NotifyPreClientTravel for the map it is in. */
typedef void(__fastcall *pre_client_travel_t)(void *pc, struct fstring *url, int travel_type, unsigned char seamless);
typedef void(__fastcall *notify_pre_client_travel_t)(void *game_instance, struct fstring *url, int travel_type,
                                                     unsigned char seamless);
typedef unsigned char *(__fastcall *get_world_t)(void *object);
static pre_client_travel_t real_pre_client_travel;
static notify_pre_client_travel_t notify_pre_client_travel;
static get_world_t actor_get_world;
static int game_instance_offset;

static const unsigned char PRE_CLIENT_TRAVEL[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0xEA,
                                                  0xC7, 0x44, 0x24, 0x20, 0xFF, 0xFF, 0xFF, 0xFF, 0x48, 0x8D, 0x54, 0x24,
                                                  0x20, 0x41, 0x0F, 0xB6, 0xF9, 0x41, 0x8B, 0xF0, 0x48, 0x8B, 0xD9};
#define PRE_CLIENT_TRAVEL_GET_WORLD 0x36
#define PRE_CLIENT_TRAVEL_GAME_INSTANCE 0x3b /* mov rcx, [rax+disp32] */
#define PRE_CLIENT_TRAVEL_NOTIFY 0x51

static void fstring_text(const struct fstring *f, char *out, size_t size) {
    size_t i = 0;
    if (f && f->data && f->num > 1)
        for (; i + 1 < size && f->data[i]; i++) out[i] = f->data[i] < 0x80 ? (char)f->data[i] : '?';
    out[i] = 0;
}

static void __fastcall hook_pre_client_travel(void *pc, struct fstring *url, int travel_type, unsigned char seamless) {
    char text[200];
    fstring_text(url, text, sizeof text);
    fireteam_log("travel: PreClientTravel \"%s\" type %d seamless %u", text, travel_type, seamless);
    lg_travel_note();
    audio_block_forget();
    real_pre_client_travel(pc, url, travel_type, seamless);
}

static const char *hook_pre_client_travel_slots(void) {
    static char why[80];
    if (real_pre_client_travel) return "already hooked";
    int hits;
    unsigned char *fn = scan_get(SCAN_PRE_CLIENT_TRAVEL, &hits);
    if (!fn) {
        snprintf(why, sizeof why, "PreClientTravel pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *get_world = call_target(fn + PRE_CLIENT_TRAVEL_GET_WORLD);
    unsigned char *notify = call_target(fn + PRE_CLIENT_TRAVEL_NOTIFY);
    unsigned char *gi = fn + PRE_CLIENT_TRAVEL_GAME_INSTANCE;
    if (!get_world || !notify || !in_image(get_world) || !in_image(notify) || gi[0] != 0x48 || gi[1] != 0x8B ||
        gi[2] != 0x88)
        return "PreClientTravel body differs, left alone";
    actor_get_world = (get_world_t)get_world;
    notify_pre_client_travel = (notify_pre_client_travel_t)notify;
    game_instance_offset = *(int *)(gi + 3);
    real_pre_client_travel = (pre_client_travel_t)fn;
    int already;
    int swapped = swap_vtable_slots(fn, (void *)hook_pre_client_travel, &already);
    if (!swapped) {
        real_pre_client_travel = NULL;
        return already ? "already hooked" : "PreClientTravel is in no vtable, left alone";
    }
    snprintf(why, sizeof why, "hooked in %d vtables", swapped);
    return why;
}

/* UBlamEngineLoadingManagerEngineSubsystem's map-loaded callback (exe 0x7b47fe0
   on CU4). The Blam start registers it on a global map-load delegate, and
   when the map has loaded it starts the subsystem's loading tick, whose last
   step queues shell command 0/2 and lifts the loading screen. A joiner into a
   match under way loaded its map before its Blam game started, so the
   callback never ran and the screen stayed black (2026-10-03). It is found
   at its registration: lea r9, callback / mov r8, rbx / lea rcx, delegate /
   mov rdx, [rax] / mov [rbx+1a0h], rdx. */
typedef void(__fastcall *map_loaded_t)(void *loading_manager);
static map_loaded_t loading_manager_map_loaded;
static const unsigned char MAP_LOADED_SITE[] = {0x4C, 0x8D, 0x0D, 0, 0, 0, 0, 0x4C, 0x8B, 0xC3, 0x48, 0x8D, 0x0D, 0, 0, 0, 0,
                                                0x48, 0x8B, 0x10, 0x48, 0x89, 0x93, 0xA0, 0x01, 0x00, 0x00};
static const unsigned char MAP_LOADED_MASK[] = {1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0,
                                                1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
/* push rbx/rbp/rsi/rdi; sub rsp, 48h; mov rdx, [rcx+1a8h] (its delegate handle) */
static const unsigned char MAP_LOADED_PROLOGUE[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x48, 0x83, 0xEC,
                                                    0x48, 0x48, 0x8B, 0x91, 0xA8, 0x01, 0x00, 0x00};

static const char *find_map_loaded(void) {
    static char why[80];
    int hits;
    unsigned char *site = find_code_masked(MAP_LOADED_SITE, MAP_LOADED_MASK, sizeof MAP_LOADED_SITE, &hits);
    if (!site) {
        snprintf(why, sizeof why, "map-loaded registration matched %d times", hits);
        return why;
    }
    unsigned char *fn = site + 7 + *(int *)(site + 3);
    if (!in_image(fn) || memcmp(fn, MAP_LOADED_PROLOGUE, sizeof MAP_LOADED_PROLOGUE) != 0)
        return "map-loaded callback differs";
    loading_manager_map_loaded = (map_loaded_t)fn;
    return "found";
}

/* The world's name is "Frontend": the menu, which never has a Blam game. */
static int world_is_frontend(unsigned char *world) {
    if (!world || !resolve()) return 0;
    unsigned long long frontend = 0;
    fname_ctor(&frontend, L"Frontend", FNAME_ADD, NULL);
    __try {
        return *(unsigned long long *)(world + 0x18) == frontend;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

/* --- A joiner's world before its Blam game ------------------------------- */

/* A client's world begins play when the GameState's bReplicatedHasBegunPlay
   arrives: AGameStateBase::OnRep_ReplicatedHasBegunPlay (exe 0x6055a30) calls
   AWorldSettings::NotifyBeginPlay (0x687d700, vtable +0x778), which runs
   BeginPlay on every actor. In a normal start the Blam game is up by then; a
   joiner into a match under way gets there first, and the pawn and player
   controller BeginPlays bind to Blam game objects that do not exist yet
   (2026-10-03, two crashes). While a FIND GAMES join is armed
   (mjolnir_stay_online), the first NotifyBeginPlay without a running Blam game
   is held, and mjolnir_jip_tick (once a second, from games.lua, on the game
   thread) lets it through once the game runs, or after JIP_HOLD_MS. */
typedef void(__fastcall *shell_command_t)(void *iface, char subtype, void *data);
static shell_command_t real_shell_command0, real_shell_object_command, real_shell_command3;
static void *volatile shell_iface;
typedef void(__fastcall *notify_begin_play_t)(void *world_settings);
static notify_begin_play_t real_notify_begin_play;
static void *volatile held_world_settings;
static DWORD held_since;
static volatile LONG jip_armed;
#define JIP_HOLD_MS 120000
#define JIP_NUDGE_MS 5000

/* AWorldSettings::NotifyBeginPlay's body after GetWorld: mov r15, rax / test
   byte [rax+13dh], 1 (the world's bBegunPlay) / jne. */
static const unsigned char NOTIFY_BEGIN_PLAY_BODY[] = {0x4C, 0x8B, 0xF8, 0xF6, 0x80, 0x3D, 0x01,
                                                       0x00, 0x00, 0x01, 0x0F, 0x85};
static const unsigned char NOTIFY_BEGIN_PLAY_PROLOGUE[] = {0x40, 0x55, 0x41, 0x57, 0x48, 0x8D, 0x6C, 0x24,
                                                           0xB1, 0x48, 0x81, 0xEC, 0xA8, 0x00, 0x00, 0x00};
#define NOTIFY_BEGIN_PLAY_BODY_AT 0x23

static void log_blam_game(const char *what, const struct blam_game *g) {
    fireteam_log("%s (engine %p, +40 %p, +50 %p, +60 %p)", what, g->engine, g->at40, g->at50, g->at60);
}

/* While a world is held games.lua writes native\jip_map.txt, the held
   world's package path. It asks mjolnir_jip_held each second; jip_held.txt,
   which exists while a world is held, stays for an older Lobby (opening it
   each second cost a scan on a PC with Windows Defender's real-time scan). */
static volatile LONG jip_held_on;
static void held_flag(int on) {
    InterlockedExchange(&jip_held_on, on ? 1 : 0);
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sjip_held.txt", dir);
    if (on) {
        FILE *f = fopen(path, "w");
        if (f) fclose(f);
    } else {
        remove(path);
        snprintf(path, sizeof path, "%sjip_map.txt", dir);
        remove(path);
        drop_request("jip_map.txt");
    }
}

/* Each world that begins play (mjolnir_jip_tick asks again after a failure
   at most once a world). */
static volatile LONG world_epoch;

static void __fastcall hook_notify_begin_play(void *world_settings) {
    InterlockedIncrement(&world_epoch);
    /* A world that begins play replaces any held one, which is gone or going
       (2026-10-03: a held lobby world was released after the match started,
       and crashed). */
    void *stale = InterlockedExchangePointer(&held_world_settings, NULL);
    if (stale && stale != world_settings) {
        held_flag(0);
        fireteam_log("world: a new world began; the held one is dropped");
    }
    if (jip_armed) {
        unsigned char *world = actor_get_world ? actor_get_world(world_settings) : NULL;
        if (world_is_frontend(world)) {
            /* The host's menu, on a lobby join: stay armed for its match. */
            real_notify_begin_play(world_settings);
            return;
        }
        InterlockedExchange(&jip_armed, 0);
        struct blam_game g = blam_game_now();
        if (!blam_game_running(&g)) {
            held_since = GetTickCount();
            held_world_settings = world_settings;
            held_flag(1);
            log_blam_game("world: begin play held until the Blam game runs", &g);
            return;
        }
        log_blam_game("world: begin play with the Blam game running", &g);
    }
    real_notify_begin_play(world_settings);
}

static const char *hook_notify_begin_play_slots(void) {
    static char why[80];
    if (real_notify_begin_play) return "already hooked";
    int hits;
    unsigned char *body = scan_get(SCAN_NOTIFY_BEGIN_PLAY, &hits);
    if (!body) {
        snprintf(why, sizeof why, "NotifyBeginPlay pattern matched %d times, left alone", hits);
        return why;
    }
    unsigned char *fn = body - NOTIFY_BEGIN_PLAY_BODY_AT;
    if (memcmp(fn, NOTIFY_BEGIN_PLAY_PROLOGUE, sizeof NOTIFY_BEGIN_PLAY_PROLOGUE) != 0)
        return "NotifyBeginPlay prologue differs, left alone";
    real_notify_begin_play = (notify_begin_play_t)fn;
    int already;
    int swapped = swap_vtable_slots(fn, (void *)hook_notify_begin_play, &already);
    if (!swapped) {
        real_notify_begin_play = NULL;
        return already ? "already hooked" : "NotifyBeginPlay is in no vtable, left alone";
    }
    snprintf(why, sizeof why, "hooked in %d vtables", swapped);
    return why;
}

/* The game left the session: a held world is going away, never release it. */
static void drop_held_world(const char *why) {
    if (InterlockedExchangePointer(&held_world_settings, NULL)) {
        held_flag(0);
        fireteam_log("world: held begin play dropped (%s)", why);
    }
}

/* Once a second from games.lua, on the game thread. */
/* After a held world is released: the loading manager's mode (+0xd8) and
   state (+0xd9; its tick queues command 0/2 at 6), and the GameState's
   experience component (CurrentExperience at +0xa8; its three bWaiting...
   bits at +0x118, which the tick's state 4 waits to see all set), logged on
   change for WATCH_MS. A joiner sat in state 1, mode 1, flags 00 (2026-10-03):
   the Blam start subscribes the manager to an engine event that sets mode 2
   (0x7b4a450 on CU4), which never came. Experiments, each logged: after
   NUDGE_MS in state 1 / mode 1, set mode 2 as that event would; after
   NUDGE_MS in state 4 without the three bits, set them. */
static unsigned char *watch_manager, *watch_experience;
static DWORD watch_until;
#define WATCH_MS 90000
#define NUDGE_MS 5000

typedef void(__fastcall *set_mode_t)(void *loading_manager);
static set_mode_t loading_manager_set_mode2;
/* lea rcx, [r13+48h] / mov r8, rbx / lea r9, set-mode-2 / lea rdx, [rbp+38h] / call */
static const unsigned char SET_MODE2_SITE[] = {0x49, 0x8D, 0x4D, 0x48, 0x4C, 0x8B, 0xC3, 0x4C, 0x8D, 0x0D,
                                               0,    0,    0,    0,    0x48, 0x8D, 0x55, 0x38, 0xE8};
static const unsigned char SET_MODE2_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1};
/* mov eax, 2 / xchg [rcx+0d8h], al / ret */
static const unsigned char SET_MODE2_BODY[] = {0xB8, 0x02, 0x00, 0x00, 0x00, 0x86, 0x81, 0xD8, 0x00, 0x00, 0x00, 0xC3};

static set_mode_t find_set_mode2(void) {
    int hits;
    unsigned char *site = find_code_masked(SET_MODE2_SITE, SET_MODE2_MASK, sizeof SET_MODE2_SITE, &hits);
    if (!site) return NULL;
    unsigned char *fn = site + 7 + 7 + *(int *)(site + 10);
    if (!in_image(fn) || memcmp(fn, SET_MODE2_BODY, sizeof SET_MODE2_BODY) != 0) return NULL;
    return (set_mode_t)fn;
}

/* The simulation's two network sessions (sim 0x2c3cea0 on CU4: a pointer to
   them, 0x5b9e8 bytes apart), read from its network tick: imul rcx, rbx,
   5b9e8h / add rcx, [rip+sessions]. Per peer (0x128 apart), the properties a
   host compares (2026-10-03, PC 1's view of a joiner: +0x10c 3 not 4,
   +0x118 unset, +0x164 0 not 3). */
static unsigned char **sim_sessions;
/* imul rcx, rbx, 5b9e8h / add rcx, [rip+d]: the displacement follows. */
static const unsigned char SIM_SESSIONS[] = {0x48, 0x69, 0xCB, 0xE8, 0xB9, 0x05, 0x00, 0x48, 0x03, 0x0D, 0, 0, 0, 0};
static const unsigned char SIM_SESSIONS_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0};
static const unsigned char SIM_SESSIONS_CU5[] = {0x48, 0x69, 0xCB, 0x78, 0xAE, 0x05, 0x00, 0x48, 0x03, 0x0D, 0, 0, 0, 0};
static const unsigned char SIM_SESSIONS_MASK_CU5[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0};

static void find_sim_sessions(void) {
    static int tried;
    if (tried || !GetModuleHandleA("HaloSimulation_tag_release.dll")) return;
    tried = 1;
    int hits;
    unsigned char *found = scan_get(SCAN_SIM_SESSIONS, &hits);
    if (found) sim_sessions = (unsigned char **)(found + 14 + *(int *)(found + 10));
    fireteam_log("world: simulation sessions %s", found ? "found" : "not found");
}

/* "[session] life <state> mask <m> | peer: map <+10c> inst <+118> start <+164> f <+174> ..." for both sessions */
static void sim_session_line(char *line, size_t size) {
    size_t at = 0;
    line[0] = 0;
    find_sim_sessions();
    if (!sim_sessions) return;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    __try {
        for (int si = 0; si < 2 && at + 64 < size; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            at += (size_t)snprintf(line + at, size - at, "%s[%d] life %d mask %x hdr40 %d %d %d", si ? " " : "", si,
                                   *(int *)(s + s_life), mask, *(int *)(s + 0x40), *(int *)(s + 0x44),
                                   *(int *)(s + 0x48));
            for (int i = 0; i < 17 && at + 64 < size; i++) {
                if (!(mask & (1u << i))) continue;
                unsigned char *peer = s + i * 0x128;
                at += (size_t)snprintf(line + at, size - at, " | %d: map %u inst %llx start %u f %u", i,
                                       *(unsigned *)(peer + 0x10c), *(unsigned long long *)(peer + 0x118),
                                       *(unsigned *)(peer + 0x164), *(unsigned *)(peer + 0x174));
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        snprintf(line, size, "unreadable");
    }
}

/* Experiment: a joiner's own peer entry never says what the host's does
   (map status 3 not 4, no game instance, start status 0), so the host never
   spawns it. Copy those three from the host's entry into the local one (the
   session's local peer index is at +0x40) and see what the simulation does
   with it. Once per session; logged. */
static void adopt_host_peer_properties(void) {
    static int adopted;
    static DWORD mismatch_since;
    if (adopted || !sim_sessions) return;
    size_t s_stride = sim_session_stride();
    __try {
        for (int si = 0; si < 2; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            if (!mask) continue;
            /* The joining machine's entry carries +0x174 = 1 in both machines'
               views (2026-10-03); the session's +0x40 is not it on a client. */
            int local = -1;
            for (int i = 0; i < 17; i++)
                if ((mask & (1u << i)) && *(unsigned *)(s + i * 0x128 + 0x174) == 1) local = i;
            if (local < 0) continue;
            unsigned char *mine = s + local * 0x128, *host = NULL;
            for (int i = 0; i < 17; i++)
                if (i != local && (mask & (1u << i)) && *(unsigned *)(s + i * 0x128 + 0x10c) == 4) host = s + i * 0x128;
            if (!host || *(unsigned *)(mine + 0x10c) == 4) {
                mismatch_since = 0;
                return;
            }
            DWORD now = GetTickCount();
            if (!mismatch_since) mismatch_since = now;
            if (now - mismatch_since < NUDGE_MS) return;
            adopted = 1;
            fireteam_log("world: session %d local peer %d still map %u; adopting the host's map status, game instance and start status",
                         si, local, *(unsigned *)(mine + 0x10c));
            *(unsigned *)(mine + 0x10c) = *(unsigned *)(host + 0x10c);
            *(unsigned long long *)(mine + 0x118) = *(unsigned long long *)(host + 0x118);
            *(unsigned *)(mine + 0x164) = *(unsigned *)(host + 0x164);
            return;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        adopted = 1;
        fireteam_log("world: adopting the host's peer properties failed (unreadable)");
    }
}

/* A client asks the host to take new peer properties through the session's
   properties object (vtable sim 0x8c1d10 on CU4, its [+0x18] the session):
   slot +0x48 (sim 0x528c30) copies the 0x110-byte block into the pending
   request and marks it for sending when this machine is an established
   client. A joiner's properties never change from "map 3", so nothing ever
   asks; this asks with the block from its own peer entry (+0x10), which the
   adoption above has brought to the host's map status and game instance.
   Found by its code (prologue / call / body, the call displacements masked)
   and the one read-only slot that holds it. */
typedef void(__fastcall *request_properties_t)(void *properties_object, const void *properties);

static unsigned char *find_in_module(unsigned char *base, const unsigned char *pattern, const unsigned char *mask,
                                     size_t length, int executable, int *hits) {
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt);
    unsigned char *found = NULL;
    *hits = 0;
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++, sec++) {
        int exec = (sec->Characteristics & IMAGE_SCN_MEM_EXECUTE) != 0;
        if (exec != executable || (!executable && (sec->Characteristics & IMAGE_SCN_MEM_WRITE))) continue;
        unsigned char *p = base + sec->VirtualAddress, *end = p + sec->Misc.VirtualSize - length;
        for (; p <= end; p++) {
            size_t k = 0;
            for (; k < length; k++)
                if ((!mask || mask[k]) && p[k] != pattern[k]) break;
            if (k == length) {
                found = p;
                (*hits)++;
            }
        }
    }
    return *hits == 1 ? found : NULL;
}

static const unsigned char REQUEST_PROPERTIES[] = {
    0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x4C, 0x8B, 0xDA, 0x48, 0x8B, 0xD9, 0xE8, 0, 0, 0, 0,
    0x48, 0x8B, 0xCB, 0x84, 0xC0, 0x74, 0x12, 0x48, 0x8B, 0x03, 0x49, 0x8B, 0xD3, 0x48, 0x83, 0xC4,
    0x20, 0x5B, 0x48, 0xFF, 0xA0, 0xA0, 0x00, 0x00, 0x00, 0xE8, 0, 0, 0, 0, 0x84, 0xC0, 0x0F, 0x84,
    0xD5, 0x00, 0x00, 0x00, 0xC4, 0xC1, 0x7C, 0x10, 0x03, 0x48, 0x8D, 0x93, 0x98, 0x01, 0x00, 0x00};
static const unsigned char REQUEST_PROPERTIES_MASK[] = {
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};

__declspec(dllexport) int mjolnir_sim_push_properties(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) {
        fireteam_log("props: no simulation DLL");
        return 0;
    }
    int hits;
    unsigned char *fn = find_in_module(sim, REQUEST_PROPERTIES, REQUEST_PROPERTIES_MASK, sizeof REQUEST_PROPERTIES, 1, &hits);
    if (!fn) {
        fireteam_log("props: request-properties code matched %d times", hits);
        return 0;
    }
    void *fn_value = fn;
    unsigned char *slot = find_in_module(sim, (const unsigned char *)&fn_value, NULL, sizeof fn_value, 0, &hits);
    if (!slot) {
        fireteam_log("props: request-properties is in %d read-only slots", hits);
        return 0;
    }
    void *vtable = slot - 0x48;
    find_sim_sessions();
    if (!sim_sessions) {
        fireteam_log("props: no simulation sessions");
        return 0;
    }
    size_t s_stride = sim_session_stride();
    __try {
        for (int si = 0; si < 2; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            if (!mask) continue;
            int local = -1;
            unsigned char *host = NULL;
            for (int i = 0; i < 17; i++) {
                if (!(mask & (1u << i))) continue;
                if (*(unsigned *)(s + i * 0x128 + 0x174) == 1) local = i;
                else if (*(unsigned *)(s + i * 0x128 + 0x10c) == 4) host = s + i * 0x128;
            }
            if (local < 0 || !host) continue;
            unsigned char *mine = s + local * 0x128;
            *(unsigned *)(mine + 0x10c) = *(unsigned *)(host + 0x10c);
            *(unsigned long long *)(mine + 0x118) = *(unsigned long long *)(host + 0x118);
            *(unsigned *)(mine + 0x164) = *(unsigned *)(host + 0x164);
            unsigned char properties[0x110];
            memcpy(properties, mine + 0x10, sizeof properties);
            int asked = 0;
            for (unsigned char *q = s; q < s + s_stride; q += 8) {
                if (*(void **)q != vtable || *(unsigned char **)(q + 0x18) != s) continue;
                fireteam_log("props: session %d local peer %d: asking %p (session +%llx) to send map %u inst %llx start %u",
                             si, local, (void *)q, (unsigned long long)(q - s), *(unsigned *)(mine + 0x10c),
                             *(unsigned long long *)(mine + 0x118), *(unsigned *)(mine + 0x164));
                ((request_properties_t)fn)(q, properties);
                fireteam_log("props: flags now %02x", q[0x80]);
                asked++;
            }
            if (!asked) {
                fireteam_log("props: session %d (%p) has no properties object inside it; searching wider", si, (void *)s);
                /* The simulation's writable sections, and a window around the
                   session array. */
                IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
                IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt);
                int shown = 0;
                for (unsigned k = 0; k < nt->FileHeader.NumberOfSections; k++, sec++) {
                    if (!(sec->Characteristics & IMAGE_SCN_MEM_WRITE)) continue;
                    for (unsigned char *q = sim + sec->VirtualAddress; q + 0x20 <= sim + sec->VirtualAddress + sec->Misc.VirtualSize; q += 8) {
                        if (*(void **)q != vtable || shown >= 12) continue;
                        shown++;
                        fireteam_log("props: object %p (sim+%llx) +18 %p +20 %p", (void *)q, (unsigned long long)(q - sim),
                                     *(void **)(q + 0x18), *(void **)(q + 0x20));
                        if (*(unsigned char **)(q + 0x18) == s) {
                            fireteam_log("props: it belongs to session %d; asking it", si);
                            ((request_properties_t)fn)(q, properties);
                            fireteam_log("props: flags now %02x", q[0x80]);
                        }
                    }
                }
                if (!shown) fireteam_log("props: no object with that vtable in the simulation's data");
                /* Heap objects the session points to. */
                int pointed = 0;
                for (unsigned char *q = s; q < s + s_stride && pointed < 12; q += 8) {
                    unsigned char *target = *(unsigned char **)q;
                    if ((unsigned long long)target < 0x10000 || ((unsigned long long)target & 7)) continue;
                    MEMORY_BASIC_INFORMATION info;
                    if (!VirtualQuery(target, &info, sizeof info) || info.State != MEM_COMMIT ||
                        (info.Protect & (PAGE_NOACCESS | PAGE_GUARD)))
                        continue;
                    if (*(void **)target != vtable) continue;
                    pointed++;
                    fireteam_log("props: session +%llx points to object %p, its +18 %p", (unsigned long long)(q - s),
                                 (void *)target, *(void **)(target + 0x18));
                    if (*(unsigned char **)(target + 0x18) == s && pointed == 1) {
                        fireteam_log("props: asking it");
                        ((request_properties_t)fn)(target, properties);
                        fireteam_log("props: flags now %02x", target[0x80]);
                    }
                }
                if (!pointed) fireteam_log("props: the session points to no object with that vtable");
                /* Any word in the session that points into the vtable's neighbourhood. */
                int nearby = 0;
                for (unsigned char *q = s; q < s + s_stride && nearby < 16; q += 8) {
                    unsigned char *v = *(unsigned char **)q;
                    if (v >= (unsigned char *)vtable - 0x50 && v <= (unsigned char *)vtable + 0x50) {
                        nearby++;
                        fireteam_log("props: session +%llx holds vtable%+lld; its +18 %p", (unsigned long long)(q - s),
                                     (long long)(v - (unsigned char *)vtable), *(void **)(q + 0x18));
                    }
                }
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("props: failed (exception %08lx)", GetExceptionCode());
    }
    return 0;
}

/* A client's peer properties are rebuilt from simulation globals (sim
   0x4b7db0 on CU4): the map status (0xca2824, 4 = loaded), its progress
   (0xca2828) and the game instance (0xca2ef0). A normal start sets them while
   loading the game; a joiner's say 3 and nothing, so the host never counts it
   as in the game. Found where the builder reads them: mov eax, [map] / mov
   [rsp+0d4h], eax / mov eax, [progress] / mov [rsp+0d8h], eax / mov rax,
   [instance] / mov [rsp+0e0h], rax. This sets them as the host's peer entry
   has them (experiment; logged). */
static const unsigned char GAME_GLOBALS[] = {0x8B, 0x05, 0, 0, 0, 0, 0x89, 0x84, 0x24, 0xD4, 0x00, 0x00, 0x00,
                                             0x8B, 0x05, 0, 0, 0, 0, 0x89, 0x84, 0x24, 0xD8, 0x00, 0x00, 0x00,
                                             0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x89, 0x84, 0x24, 0xE0, 0x00, 0x00, 0x00};
static const unsigned char GAME_GLOBALS_MASK[] = {1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1,
                                                  1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1,
                                                  1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char GAME_GLOBALS_CU5[] = {0x8B, 0x05, 0, 0, 0, 0, 0x89, 0x84, 0x24, 0xE4, 0x00, 0x00, 0x00,
                                                 0x8B, 0x05, 0, 0, 0, 0, 0x89, 0x84, 0x24, 0xE8, 0x00, 0x00, 0x00,
                                                 0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x89, 0x84, 0x24, 0xF0, 0x00, 0x00, 0x00};

__declspec(dllexport) int mjolnir_sim_adopt_game(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    int cu5 = is_cu5_sim();
    unsigned char *at = find_in_module(sim, cu5 ? GAME_GLOBALS_CU5 : GAME_GLOBALS, GAME_GLOBALS_MASK,
                                       sizeof GAME_GLOBALS, 1, &hits);
    if (!at) {
        fireteam_log("game: globals code matched %d times", hits);
        return 0;
    }
    unsigned *map_status = (unsigned *)(at + 6 + *(int *)(at + 2));
    unsigned *progress = (unsigned *)(at + 13 + 6 + *(int *)(at + 15));
    unsigned long long *instance = (unsigned long long *)(at + 26 + 7 + *(int *)(at + 29));
    find_sim_sessions();
    unsigned long long host_instance = 0;
    unsigned host_map = 0;
    size_t s_stride = sim_session_stride();
    __try {
        for (int si = 0; si < 2 && sim_sessions && !host_instance; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            for (int i = 0; i < 17; i++)
                if ((mask & (1u << i)) && *(unsigned *)(s + i * 0x128 + 0x174) == 0 &&
                    *(unsigned *)(s + i * 0x128 + 0x10c) == 4) {
                    host_instance = *(unsigned long long *)(s + i * 0x128 + 0x118);
                    host_map = *(unsigned *)(s + i * 0x128 + 0x10c);
                }
        }
        fireteam_log("game: map status %u progress %u instance %llx; the host's map %u instance %llx", *map_status,
                     *progress, *instance, host_map, host_instance);
        if (host_instance) {
            *map_status = host_map;
            *progress = 100;
            *instance = host_instance;
            fireteam_log("game: now map status %u progress %u instance %llx", *map_status, *progress, *instance);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("game: failed (exception %08lx)", GetExceptionCode());
    }
    return 0;
}

/* Undo adopt_host_peer_properties: put the joiner's own entry back to what
   it last told the host, so the properties builder sees a change to send. */
__declspec(dllexport) int mjolnir_sim_restore_own_entry(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    find_sim_sessions();
    size_t s_stride = sim_session_stride();
    __try {
        for (int si = 0; si < 2 && sim_sessions; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            for (int i = 0; i < 17; i++)
                if ((mask & (1u << i)) && *(unsigned *)(s + i * 0x128 + 0x174) == 1) {
                    unsigned char *mine = s + i * 0x128;
                    *(unsigned *)(mine + 0x10c) = 3;
                    *(unsigned long long *)(mine + 0x118) = ~0ull;
                    *(unsigned *)(mine + 0x164) = 0;
                    fireteam_log("game: session %d peer %d entry restored to map 3, no instance", si, i);
                }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("game: restore failed");
    }
    return 0;
}

/* The simulation's game globals are thread-local: G = TLS[_tls_index] + 0x60
   (sim 0x209a20, "a game is running": G, G[0x1ebc0], !G[0], G[1]). The
   network logic (sim 0x4c6300) reports map status 4 only when that holds and
   G's two 16-byte map identities (+0x2c, +0x3c) equal the session's map
   parameter (session +0x4340, getter +0x90), and the game instance is G+0x18.
   This finds every thread with G set (TEB +0x58 is the TLS array) and logs
   those fields beside each session's map parameter: a diagnostic for why a
   joiner's map status stays 3 (2026-10-03). */
typedef LONG(NTAPI *query_thread_t)(HANDLE, int, void *, ULONG, ULONG *);
struct thread_basic_information {
    LONG exit_status;
    void *teb;
    void *client_id[2];
    ULONG_PTR affinity;
    LONG priority, base_priority;
};

static void log_bytes(const char *what, const unsigned char *p, int n) {
    char hex[3 * 64 + 1];
    int at = 0;
    for (int i = 0; i < n && i < 64; i++) at += snprintf(hex + at, sizeof hex - at, "%02x ", p[i]);
    fireteam_log("%s %s", what, hex);
}

__declspec(dllexport) int mjolnir_sim_game_globals(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
    IMAGE_DATA_DIRECTORY tls_dir = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
    if (!tls_dir.VirtualAddress) {
        fireteam_log("globals: the simulation has no TLS directory");
        return 0;
    }
    IMAGE_TLS_DIRECTORY64 *tls = (IMAGE_TLS_DIRECTORY64 *)(sim + tls_dir.VirtualAddress);
    unsigned tls_index = *(unsigned *)(uintptr_t)tls->AddressOfIndex;
    query_thread_t query = (query_thread_t)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryInformationThread");
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    THREADENTRY32 entry = {sizeof entry};
    DWORD pid = GetCurrentProcessId();
    int found = 0;
    for (BOOL more = Thread32First(snapshot, &entry); more; more = Thread32Next(snapshot, &entry)) {
        if (entry.th32OwnerProcessID != pid) continue;
        HANDLE thread = OpenThread(THREAD_QUERY_INFORMATION, FALSE, entry.th32ThreadID);
        if (!thread) continue;
        struct thread_basic_information info = {0};
        if (query(thread, 0, &info, sizeof info, NULL) == 0 && info.teb) {
            __try {
                void **tls_array = *(void ***)((unsigned char *)info.teb + 0x58);
                unsigned char *block = tls_array ? (unsigned char *)tls_array[tls_index] : NULL;
                unsigned char *g = block ? *(unsigned char **)(block + 0x60) : NULL;
                if (g) {
                    found++;
                    fireteam_log("globals: thread %lu G %p [0]=%u [1]=%u [end_init]=%u state(+10)=%u instance(+18)=%llx",
                                 entry.th32ThreadID, (void *)g, g[0], g[1], g[sim_g_end_init_off()], g[0x10],
                                 *(unsigned long long *)(g + 0x18));
                    log_bytes("globals:   map +2c", g + 0x2c, 16);
                    log_bytes("globals:   map +3c", g + 0x3c, 16);
                }
            } __except (EXCEPTION_EXECUTE_HANDLER) {
            }
        }
        CloseHandle(thread);
    }
    CloseHandle(snapshot);
    if (!found) fireteam_log("globals: no thread has game globals (tls index %u)", tls_index);
    find_sim_sessions();
    size_t s_stride = sim_session_stride(), map_off = sim_session_map_param_off();
    __try {
        for (int si = 0; si < 2 && sim_sessions; si++) {
            unsigned char *session = *sim_sessions + si * s_stride;
            if (!*(unsigned *)(session + 0x5c)) continue;
            unsigned char *param = session + map_off;
            typedef unsigned char *(__fastcall *get_t)(void *);
            unsigned char *value = (*(get_t **)param)[0x90 / 8](param);
            fireteam_log("globals: session %d map parameter valid %u", si, session[map_off + 0x80] & 1);
            if (value) log_bytes("globals:   session map", value, 32);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("globals: session map parameter unreadable");
    }
    return 0;
}

/* main_game_load_map (sim 0x20d5d0 on CU4: "main_game_load_map failed for
   '%s'"), the call that loads a Blam game. A joiner into a match under way
   never gets one, so its simulation has no game at all (G[1] = 0,
   2026-10-03). This logs every call with the simulation and exe frames that
   made it, to find the client path a normal start takes. The prologue (18
   bytes of pushes and lea rbp, [rsp-18h]) moves to a trampoline. */
typedef unsigned long long(__fastcall *load_map_t)(unsigned char *options);
static load_map_t load_map_trampoline;
static const unsigned char LOAD_MAP[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56,
                                         0x41, 0x57, 0x48, 0x8D, 0x6C, 0x24, 0xE8, 0x48, 0x81, 0xEC, 0x18,
                                         0x01, 0x00, 0x00, 0xC5, 0xF8, 0x29, 0xB4, 0x24, 0x00, 0x01};
static const unsigned char LOAD_MAP_CU5[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                             0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x78, 0x48, 0x8B, 0xF9, 0x45};
#define LOAD_MAP_STOLEN 18
#define LOAD_MAP_STOLEN_CU5 16

static unsigned long long __fastcall hook_load_map(unsigned char *options) {
    void *frames[32];
    USHORT n = RtlCaptureStackBackTrace(1, 32, frames, NULL);
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
    char line[32 * 16 + 1];
    size_t at = 0;
    for (USHORT i = 0; i < n && at + 16 < sizeof line; i++) {
        unsigned char *f = (unsigned char *)frames[i];
        if (sim && f >= sim && f < sim + 0x3000000)
            at += (size_t)snprintf(line + at, sizeof line - at, " s%llx", (unsigned long long)(f - sim));
        else if (in_image(f))
            at += (size_t)snprintf(line + at, sizeof line - at, " e%llx", (unsigned long long)(f - exe));
    }
    line[at] = 0;
    fireteam_log("game: main_game_load_map(%p) thread %lu from%s", (void *)options, GetCurrentThreadId(), line);
    if (options) log_bytes("game:   options", options, 48);
    unsigned long long result = load_map_trampoline(options);
    fireteam_log("game: main_game_load_map returned %llu", result);
    return result;
}

__declspec(dllexport) int mjolnir_sim_watch_load_map(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    if (load_map_trampoline) {
        fireteam_log("game: load-map watch already on");
        return 0;
    }
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int cu5 = is_cu5_sim();
    int hits;
    size_t stolen = cu5 ? LOAD_MAP_STOLEN_CU5 : LOAD_MAP_STOLEN;
    unsigned char *fn = find_in_module(sim, cu5 ? LOAD_MAP_CU5 : LOAD_MAP, NULL,
                                       cu5 ? sizeof LOAD_MAP_CU5 : sizeof LOAD_MAP, 1, &hits);
    if (!fn) {
        fireteam_log("game: main_game_load_map matched %d times", hits);
        return 0;
    }
    unsigned char *tramp = (unsigned char *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return 0;
    memcpy(tramp, fn, stolen);
    unsigned char *j = tramp + stolen;
    j[0] = 0xFF;
    j[1] = 0x25;
    memset(j + 2, 0, 4);
    *(unsigned char **)(j + 6) = fn + stolen;
    load_map_trampoline = (load_map_t)tramp;
    DWORD old;
    if (!VirtualProtect(fn, stolen, PAGE_EXECUTE_READWRITE, &old)) return 0;
    unsigned char patch[32];
    memset(patch, 0x90, stolen);
    patch[0] = 0xFF;
    patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = (void *)hook_load_map;
    memcpy(fn, patch, stolen);
    VirtualProtect(fn, stolen, old, &old);
    FlushInstructionCache(GetCurrentProcess(), fn, stolen);
    fireteam_log("game: load-map watch on");
    return 0;
}

/* A client's Blam game is loaded from its session: the start-game life-cycle
   step calls sim 0x55e1c0 (CU4), which builds the game options from the
   session's parameters (game and map variant, players) and asks
   main_game_change (0x20cee0) for them; the next main-game tick
   (0x1ad9f0 -> 0x20d1b0) loads the map (2026-10-03, both PCs' stacks). A
   joiner into a match under way arrives in-game, whose life-cycle step is a
   stub, so its simulation never loads a game at all. This makes that call,
   on the simulation's own thread (the options and the load read its
   thread-local game globals): a hook on the main-game tick runs it once
   when asked. */
typedef void(__fastcall *main_tick_t)(void);
typedef char(__fastcall *build_game_t)(void *session);
static main_tick_t main_tick_trampoline;
static build_game_t build_game_from_session;
static void *volatile jip_start_session;
static const unsigned char MAIN_TICK[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                          0x57, 0x48, 0x8D, 0x6C, 0x24, 0xE1, 0x48, 0x81, 0xEC, 0x88, 0x00, 0x00};
#define MAIN_TICK_STOLEN 18
static const unsigned char MAIN_TICK_CU5[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41,
                                              0x56, 0x41, 0x57, 0x48, 0x8D, 0xAC, 0x24, 0x78, 0xFE, 0xFF,
                                              0xFF, 0x48, 0x81, 0xEC, 0x88, 0x02, 0x00, 0x00};
#define MAIN_TICK_STOLEN_CU5 21
/* The main tick as an earlier copy of this DLL left it (install_main_tick). */
static const unsigned char MAIN_TICK_PATCHED[] = {0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x90, 0x90, 0x90, 0x90,
                                                  0x48, 0x81, 0xEC, 0x88, 0x00, 0x00};
static const unsigned char MAIN_TICK_PATCHED_MASK[] = {1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1,
                                                       1, 1, 1, 1, 1, 1};
static const unsigned char MAIN_TICK_PATCHED_CU5[] = {0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                                                      0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
                                                      0x48, 0x81, 0xEC, 0x88, 0x02, 0x00, 0x00};
static const unsigned char MAIN_TICK_PATCHED_MASK_CU5[] = {1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0,
                                                           1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char BUILD_GAME[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                           0x57, 0x48, 0x8D, 0xAC, 0x24, 0x98, 0x09, 0xFE, 0xFF, 0xB8, 0x68, 0xF7};
static const unsigned char BUILD_GAME_CU5[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
                                               0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0xAC, 0x24, 0x48,
                                               0x18, 0xFE, 0xFF, 0xB8, 0xB8, 0xE8, 0x01, 0x00};

/* The simulation's life-cycle manager (sim 0xca3428 on CU4): current state
   byte at +0, handlers at +8 + 8*state, the session at +0x58, a requested
   transition at +0x70 (flag), +0x71 (state), +0x74 (parameter), +0x78
   (payload length), +0x7c (payload), +0x8c (time). States: 0 none, 1
   pre-game, 2 start-game, 3 in-game, 4 end-game, 5 leaving, 6 joining, 7 host
   disconnected, 8 between-game. Found by the request at sim 0x4eebb0:
   sub rsp, 28h / cmp byte [state], 5 / mov [rsp+30h], cl / je. */
static unsigned char *life_cycle;
static volatile LONG life_cycle_request = -1;
static const unsigned char LIFE_CYCLE_REQUEST[] = {0x48, 0x83, 0xEC, 0x28, 0x80, 0x3D, 0, 0, 0, 0, 0x05, 0x88, 0x4C, 0x24, 0x30, 0x74};
static const unsigned char LIFE_CYCLE_REQUEST_MASK[] = {1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1};

static volatile LONG trace_on;
static void trace_tick(void);
static volatile LONG inject_request;
static volatile LONG jip_host_auto;
static volatile LONG fade_in_pending;
static void fade_in_tick(void);
static volatile LONG script_pending;
static void script_tick(void);
static volatile LONG teams_pending, teams_installed, team_wanted_count;
static void teams_tick(void);
static volatile LONG elite_capsule_armed;
static unsigned char *elite_capsule_at;
static void elite_capsule_tick(void);
static volatile LONG sprint_off_wanted;
static int sprint_cleared_count, sprint_nothing_to_clear;
static void sprint_tick(void);
static volatile LONG end_game_request;
static void end_game_tick(void);
static volatile DWORD sim_thread_id;
static void forge_doors_tick(void);
static const char *hook_levitate(void);
static void levitate_tick(void);
static void warfare_tick(void);
static int warfare_keep_playing(void);
static void lifts_tick(void);
static void roster_tick(void);
static void spatial_tick(void);
static void bots_tick(void);
static unsigned char *watch_globals;
static unsigned char *sim_game_globals(void);
static void inject_players(void);
static int inject_needed(void);
static void jip_watch_tick(void);

static void seats_tick(void);
static void client_teams_tick(void);
static void tracker_teams_tick(void);
static void death_report_tick(void);
static void lobby_team_tick(void);
static void list_teams_tick(void);

static void __fastcall hook_main_tick(void) {
    if (trace_on) trace_tick();
    sim_thread_id = GetCurrentThreadId();
    if (!watch_globals) {
        unsigned char *g = sim_game_globals();
        if (g && g[1]) watch_globals = g;
    }
    if (fade_in_pending) fade_in_tick();
    if (script_pending) script_tick();
    lifts_tick();
    roster_tick();
    spatial_tick();
    bots_tick();
    __try {
        client_teams_tick();
        tracker_teams_tick();
        lobby_team_tick();
        list_teams_tick();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        static int said;
        if (!said++) fireteam_log("teams: the client and tracker team fixes faulted (%08lx)", GetExceptionCode());
    }
    __try {
        death_report_tick();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        static int said;
        if (!said++) fireteam_log("deaths: the report to the HUD faulted (%08lx)", GetExceptionCode());
    }
    if (teams_pending || teams_installed || team_wanted_count) {
        __try {
            teams_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("bots: teams faulted (%08lx)", GetExceptionCode());
        }
    }
    static unsigned capsule_ticks;
    if ((elite_capsule_armed || elite_capsule_at) && ++capsule_ticks % 30 == 0) {
        __try {
            elite_capsule_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            elite_capsule_at = NULL;
            fireteam_log("bots: the elite capsule faulted (%08lx)", GetExceptionCode());
        }
    }
    /* Every tick until this level's references are out (a player spawns
       with what the tag names at that moment), then twice a second; twice a
       second too on a build whose globals tag names no sprint. */
    static unsigned sprint_ticks;
    if ((sprint_off_wanted || sprint_cleared_count) &&
        ((!sprint_cleared_count && !sprint_nothing_to_clear) || ++sprint_ticks % 30 == 0)) {
        __try {
            sprint_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            sprint_cleared_count = 0;
            InterlockedExchange(&sprint_off_wanted, 0);
            fireteam_log("sprint: faulted (%08lx); sprint stays as the game ships it", GetExceptionCode());
        }
    }
    if (InterlockedExchange(&end_game_request, 0)) {
        __try {
            end_game_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("game: end game faulted (%08lx)", GetExceptionCode());
        }
    }
    static unsigned inject_ticks;
    if (jip_host_auto && ++inject_ticks % 30 == 0) {
        __try {
            seats_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
        __try {
            jip_watch_tick();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
        __try {
            if (inject_needed()) {
                /* Once every 15 s: a peer waiting on its old connection
                   (inject_players) is asked for every second. */
                static DWORD said_needed;
                if (GetTickCount() - said_needed > 15000) {
                    said_needed = GetTickCount();
                    fireteam_log("inject: a peer in the session has no player in the running game");
                }
                InterlockedExchange(&inject_request, 1);
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    if (InterlockedExchange(&inject_request, 0)) {
        __try {
            inject_players();
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("inject: faulted (%08lx)", GetExceptionCode());
        }
    }
    LONG wanted = InterlockedExchange(&life_cycle_request, -1);
    if (wanted >= 0 && life_cycle) {
        fireteam_log("life: on the simulation thread: state %u, requesting %ld", life_cycle[0], wanted);
        *(int *)(life_cycle + 0x78) = 0;
        life_cycle[0x70] = 1;
        life_cycle[0x71] = (unsigned char)wanted;
        *(int *)(life_cycle + 0x74) = 0;
        memset(life_cycle + 0x7c, 0, 16);
        *(DWORD *)(life_cycle + 0x8c) = *(DWORD *)(life_cycle + 0x8c);
    }
    unsigned char *session = (unsigned char *)InterlockedExchangePointer(&jip_start_session, NULL);
    if (session && build_game_from_session) {
        size_t mode_flag = sim_session_mode_flag_off(), mode_val = sim_session_mode_val_off();
        size_t mv_flag = sim_session_mv_flag_off(), mv_val = sim_session_mv_val_off(), mv_data = sim_session_mv_data_off();
        size_t gv_flag = sim_session_gv_flag_off(), gv_present = sim_session_gv_present_off(),
               gv_data = sim_session_gv_data_off();
        int cu5 = is_cu5_sim();
        int type = (session[mode_flag] & 1) ? *(int *)(session + mode_val) : -1;
        int stage = *(int *)(session + 0x1408);
        fireteam_log("game: on the simulation thread (%lu): session %p variant type %d stage %d", GetCurrentThreadId(),
                     (void *)session, type, stage);
        /* What the build checks (sim 0x55e1c0), for the log. */
        __try {
            typedef void *(__fastcall *get_t)(void *);
#define PARAM(off) ((*(get_t **)(session + (off)))[0x90 / 8](session + (off)))
            void *map = PARAM(sim_session_map_param_off());
            void *p5c70 = PARAM(cu5 ? 0x6368u : 0x5c70u);
            void *p5d08 = PARAM(cu5 ? 0x63f8u : 0x5d08u);
            unsigned *p5eb8 = cu5 ? NULL : (unsigned *)PARAM(0x5eb8u);
            unsigned *map_ids = (unsigned *)map;
            fireteam_log("game:   map %p ids %08x %08x %08x %08x; opt1 %p opt2 %p +5eb8 %p (%d)", map,
                         map_ids ? map_ids[4] : 0, map_ids ? map_ids[5] : 0, map_ids ? map_ids[6] : 0,
                         map_ids ? map_ids[7] : 0, p5c70, p5d08, (void *)p5eb8, p5eb8 ? (int)*p5eb8 : -1);
            size_t pf = sim_session_players_flag_off(), pp = sim_session_players_present_off(),
                   ph = sim_session_players_hdr_off();
            fireteam_log("game:   players +%zx %u +%zx %u mask %05x; gv %u %u %d; mv %u %u",
                         pf, session[pf] & 1, pp, session[pp], *(unsigned *)(session + ph) & 0x1ffff,
                         session[gv_flag] & 1, session[gv_present], *(int *)(session + gv_data),
                         session[mv_flag] & 1, session[mv_val]);
            if ((session[mv_flag] & 1) && session[mv_val]) {
                unsigned *mv = (unsigned *)((uintptr_t)(session + mv_data) & ~(uintptr_t)3);
                fireteam_log("game:   map variant ids %08x %08x %08x %08x", mv[0x2b8 / 4], mv[0x2bc / 4], mv[0x2c0 / 4],
                             mv[0x2c4 / 4]);
            }
#undef PARAM
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("game:   parameters unreadable");
        }
        int lowered = (type == 1 && stage > 4) || (type == 6 && stage > 8);
        if (lowered) *(int *)(session + 0x1408) = type == 1 ? 4 : 8;
        /* Mode 3 refuses without a map variant (session +0x2fcc8 / CU5 +0x30210), which a
           running match no longer has on any peer; mode 2 skips that check
           and builds the same options with an empty variant, as the host's
           own options turn out to hold. Present 2 for the call. */
        int no_variant = type == 3 && !((session[mv_flag] & 1) && session[mv_val]);
        if (no_variant) *(int *)(session + mode_val) = 2;
        char queued = build_game_from_session(session);
        if (no_variant) *(int *)(session + mode_val) = type;
        if (lowered) *(int *)(session + 0x1408) = stage;
        fireteam_log("game: game change %s%s%s", queued ? "queued" : "refused", lowered ? " (stage lowered for the call)" : "",
                     no_variant ? " (mode 2 for the call: no map variant)" : "");
        /* A normal client builds from the in-game handler itself (sim 0x55c730),
           which then clears its +0x48 bit and follows the loaded game from
           +0x58 = -1 (matched to the session's map once it loads). A joiner's
           handler never built, so after a few seconds its timers decide the
           host is gone and the joiner makes itself host. Leave the handler as
           a normal client's after its build. */
        if (queued && life_cycle) {
            __try {
                unsigned char *handler = *(unsigned char **)(life_cycle + 8 + 8 * 3);
                fireteam_log("game: in-game handler was +48 %02x +58 %llx; now as after a client's own build", handler[0x48],
                             *(unsigned long long *)(handler + 0x58));
                handler[0x48] &= 0xfe;
                *(long long *)(handler + 0x58) = -1;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                fireteam_log("game: in-game handler unreadable");
            }
        }
    }
    main_tick_trampoline();
    forge_doors_tick();
    levitate_tick();
    warfare_tick();
}

/* Move `stolen` bytes of `fn` to a trampoline and jump from `fn` to `hook`:
   jmp [rip+0] (14 bytes), or with `via_rax` mov rax, imm64; jmp rax (12
   bytes) for a prologue whose 13th byte starts a relative jump that cannot
   be moved. rax is free only at a function's entry, where it holds no
   argument. */
static void *hook_entry(unsigned char *fn, size_t stolen, void *hook, int via_rax) {
    if (stolen < (via_rax ? 12u : 14u) || stolen > 32) return NULL;
    unsigned char *tramp = (unsigned char *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return NULL;
    memcpy(tramp, fn, stolen);
    unsigned char *j = tramp + stolen;
    j[0] = 0xFF;
    j[1] = 0x25;
    memset(j + 2, 0, 4);
    *(unsigned char **)(j + 6) = fn + stolen;
    DWORD old;
    if (!VirtualProtect(fn, stolen, PAGE_EXECUTE_READWRITE, &old)) return NULL;
    unsigned char patch[32];
    memset(patch, 0x90, stolen);
    if (via_rax) {
        patch[0] = 0x48;
        patch[1] = 0xB8;
        *(void **)(patch + 2) = hook;
        patch[10] = 0xFF;
        patch[11] = 0xE0;
    } else {
        patch[0] = 0xFF;
        patch[1] = 0x25;
        memset(patch + 2, 0, 4);
        *(void **)(patch + 6) = hook;
    }
    memcpy(fn, patch, stolen);
    VirtualProtect(fn, stolen, old, &old);
    FlushInstructionCache(GetCurrentProcess(), fn, stolen);
    return tramp;
}

static void *inline_hook(unsigned char *fn, size_t stolen, void *hook) {
    return hook_entry(fn, stolen, hook, 0);
}

/* native\life_cycle.txt: a state to request on the simulation thread, or -1
   to log only. Logs the state, the pending request and each handler's
   vtable (relative to the simulation DLL). */
__declspec(dllexport) int mjolnir_sim_life_cycle(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (!at) {
            fireteam_log("life: request code matched %d times", hits);
            return 0;
        }
        life_cycle = at + 4 + 7 + *(int *)(at + 6);
    }
    __try {
        char line[300];
        size_t n = 0;
        for (int i = 0; i < 9; i++) {
            unsigned char *handler = *(unsigned char **)(life_cycle + 8 + 8 * i);
            n += (size_t)snprintf(line + n, sizeof line - n, " %d:%llx", i,
                                  handler ? (unsigned long long)(*(unsigned char **)handler - sim) : 0ull);
        }
        fireteam_log("life: state %u pending %u->%u (param %d) session %p handlers%s", life_cycle[0], life_cycle[0x70],
                     life_cycle[0x71], *(int *)(life_cycle + 0x74), *(void **)(life_cycle + 0x58), line);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("life: unreadable");
        return 0;
    }
    FILE *f = open_request("life_cycle.txt");
    int wanted = -1;
    if (f) {
        if (fscanf(f, "%d", &wanted) != 1) wanted = -1;
        fclose(f);
    }
    if (wanted >= 0 && wanted <= 8) {
        if (!main_tick_trampoline) {
            fireteam_log("life: the main tick is not hooked yet (run mjolnir_sim_jip_start once)");
            return 0;
        }
        InterlockedExchange(&life_cycle_request, wanted);
        fireteam_log("life: state %d requested for the next tick", wanted);
    }
    return 0;
}

/* main_game_change (sim 0x20cee0 on CU4): copies 0x1ebb0 bytes of game
   options to the pending slot that the next main-game tick loads. Logged with
   its caller frames, to find what builds a client's options in a normal
   start (a joiner's never get built). Prologue: five pushes and lea rbp,
   [rsp-240h], 15 bytes, moved to a trampoline. */
typedef void(__fastcall *game_change_t)(unsigned char *options);
static game_change_t game_change_trampoline;
static const unsigned char GAME_CHANGE[] = {0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x56, 0x48, 0x8D, 0xAC, 0x24,
                                            0xC0, 0xFD, 0xFF, 0xFF, 0x48, 0x81, 0xEC, 0x40, 0x03, 0x00, 0x00};
#define GAME_CHANGE_STOLEN 15

/* The caller frames as " s<sim rva>" / " e<exe rva>", skipping `skip` frames. */
static void sim_stack(char *line, size_t size, ULONG skip) {
    void *frames[32];
    USHORT n = RtlCaptureStackBackTrace(skip + 1, 32, frames, NULL);
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
    size_t at = 0;
    line[0] = 0;
    for (USHORT i = 0; i < n && at + 16 < size; i++) {
        unsigned char *f = (unsigned char *)frames[i];
        if (sim && f >= sim && f < sim + 0x3000000)
            at += (size_t)snprintf(line + at, size - at, " s%llx", (unsigned long long)(f - sim));
        else if (in_image(f))
            at += (size_t)snprintf(line + at, size - at, " e%llx", (unsigned long long)(f - exe));
    }
}

static void __fastcall hook_game_change(unsigned char *options) {
    char line[32 * 16 + 1];
    sim_stack(line, sizeof line, 1);
    fireteam_log("game: main_game_change(%p) thread %lu from%s", (void *)options, GetCurrentThreadId(), line);
    if (options) log_bytes("game:   change options", options, 48);
    game_change_trampoline(options);
}

__declspec(dllexport) int mjolnir_sim_watch_game_change(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    if (game_change_trampoline) return 0;
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    unsigned char *fn = find_in_module(sim, GAME_CHANGE, NULL, sizeof GAME_CHANGE, 1, &hits);
    if (!fn) {
        fireteam_log("game: main_game_change matched %d times", hits);
        return 0;
    }
    game_change_trampoline = (game_change_t)inline_hook(fn, GAME_CHANGE_STOLEN, (void *)hook_game_change);
    fireteam_log("game: game-change watch %s", game_change_trampoline ? "on" : "failed");
    return 0;
}

/* Session parameter clears (sim 0x51b0d0 by mask, 0x51b050 all of them;
   the list is at session +0x40f0, pointers at +0x57238). The map variant
   (parameter 20, at session +0x2fc48) is invalid on host and joiner once a
   match runs, so a joiner cannot build its game options (0x55e1c0 refuses).
   This logs each clear that drops a valid map variant, with its callers. */
typedef void(__fastcall *clear_mask_t)(unsigned char *list, unsigned long long mask);
typedef void(__fastcall *clear_all_t)(unsigned char *list);
static clear_mask_t clear_mask_trampoline;
static clear_all_t clear_all_trampoline;
static const unsigned char CLEAR_MASK[] = {0x40, 0x53, 0x56, 0x57, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x20,
                                           0x45, 0x33, 0xFF, 0x48, 0x8B, 0xDA, 0x41, 0x8B, 0xF7, 0x4C, 0x8B, 0xF1};
#define CLEAR_MASK_STOLEN 15
static const unsigned char CLEAR_ALL[] = {0x40, 0x53, 0x56, 0x57, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x28, 0x45, 0x33,
                                          0xF6, 0x48, 0x8B, 0xF1, 0x4C, 0x89, 0xB1, 0x60, 0x73, 0x05, 0x00};
static const unsigned char CLEAR_ALL_CU5[] = {0x40, 0x53, 0x56, 0x57, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x28, 0x45, 0x33,
                                              0xF6, 0x48, 0x8B, 0xF1, 0x4C, 0x89, 0xB1, 0x90, 0x64, 0x05, 0x00};
#define CLEAR_ALL_STOLEN 16
#define MAP_VARIANT_PARAMETER 20

static void log_parameter_clear(const char *what, unsigned char *list, unsigned long long mask) {
    __try {
        unsigned char *variant = *(unsigned char **)(list + sim_param_list_entries_off() + MAP_VARIANT_PARAMETER * 8);
        if (!(mask & (1ull << MAP_VARIANT_PARAMETER)) || !(variant[0x80] & 1)) return;
        char line[32 * 16 + 1];
        sim_stack(line, sizeof line, 2);
        fireteam_log("param: %s mask %llx drops the map variant (session %p, has value %u, life cycle %d) from%s", what,
                     mask, (void *)(list - sim_session_param_list_off()), variant[0x88], life_cycle ? life_cycle[0] : -1,
                     line);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static void __fastcall hook_clear_mask(unsigned char *list, unsigned long long mask) {
    log_parameter_clear("clear", list, mask);
    clear_mask_trampoline(list, mask);
}

static void __fastcall hook_clear_all(unsigned char *list) {
    log_parameter_clear("clear-all", list, ~0ull);
    clear_all_trampoline(list);
}

__declspec(dllexport) int mjolnir_sim_watch_param_clear(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
    }
    if (!clear_mask_trampoline) {
        unsigned char *fn = find_in_module(sim, CLEAR_MASK, NULL, sizeof CLEAR_MASK, 1, &hits);
        if (fn) clear_mask_trampoline = (clear_mask_t)inline_hook(fn, CLEAR_MASK_STOLEN, (void *)hook_clear_mask);
        fireteam_log("param: clear-by-mask watch %s (%d matches)", clear_mask_trampoline ? "on" : "failed", hits);
    }
    if (!clear_all_trampoline) {
        int cu5 = is_cu5_sim();
        unsigned char *fn = find_in_module(sim, cu5 ? CLEAR_ALL_CU5 : CLEAR_ALL, NULL,
                                           cu5 ? sizeof CLEAR_ALL_CU5 : sizeof CLEAR_ALL, 1, &hits);
        if (fn) clear_all_trampoline = (clear_all_t)inline_hook(fn, CLEAR_ALL_STOLEN, (void *)hook_clear_all);
        fireteam_log("param: clear-all watch %s (%d matches)", clear_all_trampoline ? "on" : "failed", hits);
    }
    find_sim_sessions();
    size_t s_stride = sim_session_stride(), plist_off = sim_session_param_list_off();
    size_t pent_off = sim_param_list_entries_off(), mv_val_off = sim_session_mv_val_off();
    int pcount = sim_param_count();
    __try {
        for (int si = 0; si < 2 && sim_sessions; si++) {
            unsigned char *session = *sim_sessions + si * s_stride;
            if (!*(unsigned *)(session + 0x5c)) continue;
            unsigned char *list = session + plist_off;
            unsigned long long valid = 0;
            for (int i = 0; i < pcount; i++)
                if ((*(unsigned char **)(list + pent_off + i * 8))[0x80] & 1) valid |= 1ull << i;
            fireteam_log("param: session %d valid parameters %llx (map variant has value %u)", si, valid,
                         session[mv_val_off]);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return 0;
}

/* Hook the main-game tick (sim 0x1ad9f0) once; 1 when the hook is in place. */
static int install_main_tick(unsigned char *sim) {
    int hits;
    (void)sim;
    if (!main_tick_trampoline) {
        int cu5 = is_cu5_sim();
        size_t stolen = cu5 ? MAIN_TICK_STOLEN_CU5 : MAIN_TICK_STOLEN;
        const unsigned char *orig = cu5 ? MAIN_TICK_CU5 : MAIN_TICK;
        unsigned char *tick = scan_get(SCAN_MAIN_TICK, &hits);
        if (!tick) {
            /* Already patched by an earlier copy of this DLL: jmp [rip+0] to
               its hook, nops, then the original bytes after `stolen`. Rebuild the
               trampoline from the known original bytes and take the jump. */
            tick = scan_get(SCAN_MAIN_TICK_PATCHED, &hits);
            if (!tick) {
                fireteam_log("game: main tick matched %d times (patched form)", hits);
                return 0;
            }
            unsigned char *tramp = (unsigned char *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
            if (!tramp) return 0;
            memcpy(tramp, orig, stolen);
            tramp[stolen] = 0xFF;
            tramp[stolen + 1] = 0x25;
            memset(tramp + stolen + 2, 0, 4);
            *(unsigned char **)(tramp + stolen + 6) = tick + stolen;
            main_tick_trampoline = (main_tick_t)tramp;
            DWORD old;
            if (!VirtualProtect(tick, stolen, PAGE_EXECUTE_READWRITE, &old)) return 0;
            *(void **)(tick + 6) = (void *)hook_main_tick;
            VirtualProtect(tick, stolen, old, &old);
            FlushInstructionCache(GetCurrentProcess(), tick, stolen);
            fireteam_log("game: took over the main tick hook from an earlier copy");
        } else
        main_tick_trampoline = (main_tick_t)inline_hook(tick, stolen, (void *)hook_main_tick);
        if (!main_tick_trampoline) {
            fireteam_log("game: main tick hook failed");
            return 0;
        }
    }
    return 1;
}

/* A trace of what a normal match start does to the map variant parameter
   (index 20, session +0x2fc48): mode 3 needs it to build game options, and it
   is invalid on host and joiner once a match runs. On each main-game tick it
   logs any change to a session's mode (+0x4338), the variant's flags and
   value byte, the stage (+0x1408) and the life-cycle state; it also logs each
   build (sim 0x55e1c0) and each variant set (sim 0x5321b0) with callers. */
struct trace_state {
    int mode, stage;
    unsigned char variant_flags, variant_value, life;
};
static struct trace_state traced[2];

/* A pointer the simulation keeps in its thread's TLS block (TLS[_tls_index]
   + offset): the game globals at 0x60 (sim 0x209a20), the players table at
   0x30. NULL off the simulation thread or before the sim has one. */
static unsigned char *sim_tls_slot(size_t offset) {
    static unsigned tls_index = ~0u;
    if (tls_index == ~0u) {
        unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
        if (!sim) return NULL;
        IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
        IMAGE_DATA_DIRECTORY dir_tls = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
        if (!dir_tls.VirtualAddress) return NULL;
        tls_index = *(unsigned *)(uintptr_t)((IMAGE_TLS_DIRECTORY64 *)(sim + dir_tls.VirtualAddress))->AddressOfIndex;
    }
    void **tls_array = (void **)__readgsqword(0x58);
    unsigned char *block = tls_array ? (unsigned char *)tls_array[tls_index] : NULL;
    return block ? *(unsigned char **)(block + offset) : NULL;
}

/* The simulation thread's game globals. */
static unsigned char *sim_game_globals(void) {
    return sim_tls_slot(0x60);
}

/* The in-game life-cycle handler (state 3, update sim 0x55c730): +0x48 bit 0
   "build the game", +0x49/+0x4a flags, +0x50 a timer start, +0x58 the game
   instance it follows (-1: match the loaded game to the session's map),
   +0x60 another timer. */
struct handler_state {
    unsigned char b48, b49, b4a, g0, g1, g10, g1ebc0, g1ebcc;
    int i4c, i50, i60;
    unsigned long long q58, instance;
};
static struct handler_state traced_handler;

static void trace_handler(void) {
    if (!life_cycle) return;
    __try {
        unsigned char *handler = *(unsigned char **)(life_cycle + 8 + 8 * 3);
        unsigned char *g = sim_game_globals();
        struct handler_state now;
        memset(&now, 0, sizeof now);
        now.b48 = handler[0x48];
        now.b49 = handler[0x49];
        now.b4a = handler[0x4a];
        now.i4c = *(int *)(handler + 0x4c);
        now.i50 = *(int *)(handler + 0x50);
        now.q58 = *(unsigned long long *)(handler + 0x58);
        now.i60 = *(int *)(handler + 0x60);
        if (g) {
            now.g0 = g[0];
            now.g1 = g[1];
            now.g10 = g[0x10];
            now.g1ebc0 = g[sim_g_end_init_off()];
            now.g1ebcc = g[sim_g_end_flag_off()];
            now.instance = *(unsigned long long *)(g + 0x18);
        }
        if (memcmp(&now, &traced_handler, sizeof now)) {
            fireteam_log("trace: in-game handler +48 %02x +49 %u +4a %u +4c %d +50 %d +58 %llx +60 %d | game %s [0] %u [1] %u "
                         "[10] %u [1ebc0] %u [1ebcc] %u instance %llx",
                         now.b48, now.b49, now.b4a, now.i4c, now.i50, now.q58, now.i60, g ? "yes" : "no", now.g0, now.g1,
                         now.g10, now.g1ebc0, now.g1ebcc, now.instance);
            traced_handler = now;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static void trace_tick(void) {
    if (!sim_sessions) return;
    trace_handler();
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    size_t mode_flag = sim_session_mode_flag_off(), mode_val = sim_session_mode_val_off();
    size_t mv_flag = sim_session_mv_flag_off(), mv_val = sim_session_mv_val_off();
    __try {
        for (int si = 0; si < 2; si++) {
            unsigned char *session = *sim_sessions + si * s_stride;
            struct trace_state now;
            memset(&now, 0, sizeof now);
            now.mode = (session[mode_flag] & 1) ? *(int *)(session + mode_val) : -1;
            now.stage = *(int *)(session + 0x1408);
            now.variant_flags = session[mv_flag];
            now.variant_value = session[mv_val];
            now.life = life_cycle ? life_cycle[0] : 0xff;
            if (memcmp(&now, &traced[si], sizeof now)) {
                fireteam_log("trace: session %d peers %x state %d: mode %d stage %d variant flags %02x value %u; life %u", si,
                             *(unsigned *)(session + 0x5c), *(int *)(session + s_life), now.mode, now.stage,
                             now.variant_flags, now.variant_value, now.life);
                traced[si] = now;
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
}

static build_game_t build_trampoline;
#define BUILD_GAME_STOLEN 21

static char __fastcall hook_build(void *at) {
    unsigned char *session = (unsigned char *)at;
    char line[32 * 16 + 1];
    sim_stack(line, sizeof line, 1);
    fireteam_log("trace: build(%p) mode %d variant flags %02x value %u stage %d from%s", at,
                 (session[sim_session_mode_flag_off()] & 1) ? *(int *)(session + sim_session_mode_val_off()) : -1,
                 session[sim_session_mv_flag_off()], session[sim_session_mv_val_off()],
                 *(int *)(session + 0x1408), line);
    char built = build_trampoline(at);
    fireteam_log("trace: build returned %d", built);
    return built;
}

typedef char(__fastcall *variant_set_t)(unsigned char *parameter, unsigned char *variant);
static variant_set_t variant_set_trampoline;
static const unsigned char VARIANT_SET[] = {0x48, 0x89, 0x5C, 0x24, 0x18, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B,
                                            0xFA, 0x48, 0x8B, 0xD9, 0xE8, 0,    0,    0,    0,    0x84, 0xC0, 0x0F,
                                            0x84, 0,    0,    0,    0,    0x48, 0x85, 0xFF, 0x75, 0x46, 0x40, 0x38,
                                            0xBB, 0x88, 0x00, 0x00, 0x00};
static const unsigned char VARIANT_SET_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0,
                                                 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
#define VARIANT_SET_STOLEN 16

static char __fastcall hook_variant_set(unsigned char *parameter, unsigned char *variant) {
    char line[32 * 16 + 1];
    sim_stack(line, sizeof line, 1);
    unsigned short version = 0;
    __try {
        if (variant) version = *(unsigned short *)(variant + 0x2b0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    char result = variant_set_trampoline(parameter, variant);
    fireteam_log("trace: map variant set(%p, %p) version %u -> %d, flags now %02x from%s", (void *)parameter,
                 (void *)variant, version, result, parameter[0x80], line);
    return result;
}

__declspec(dllexport) int mjolnir_sim_trace(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
    }
    find_sim_sessions();
    if (!install_main_tick(sim)) return 0;
    if (!build_trampoline) {
        int cu5 = is_cu5_sim();
        unsigned char *fn = find_in_module(sim, cu5 ? BUILD_GAME_CU5 : BUILD_GAME, NULL,
                                           cu5 ? sizeof BUILD_GAME_CU5 : sizeof BUILD_GAME, 1, &hits);
        if (fn) {
            build_trampoline = (build_game_t)inline_hook(fn, BUILD_GAME_STOLEN, (void *)hook_build);
            /* jip_start's own call goes through the hook's trampoline. */
            if (build_trampoline) build_game_from_session = build_trampoline;
        }
        fireteam_log("trace: build hook %s (%d matches)", build_trampoline ? "on" : "failed", hits);
    }
    if (!variant_set_trampoline) {
        unsigned char *fn = find_in_module(sim, VARIANT_SET, VARIANT_SET_MASK, sizeof VARIANT_SET, 1, &hits);
        if (fn) variant_set_trampoline = (variant_set_t)inline_hook(fn, VARIANT_SET_STOLEN, (void *)hook_variant_set);
        fireteam_log("trace: map variant set hook %s (%d matches)", variant_set_trampoline ? "on" : "failed", hits);
    }
    memset(traced, 0xff, sizeof traced);
    InterlockedExchange(&trace_on, 1);
    fireteam_log("trace: on");
    return 0;
}

/* Channel closes (sim 0x4cfe10: channel, closure reason). A joiner that has
   loaded its game loses the host three seconds later, both sides sending
   connect-closed; this logs every close with its reason, the channel's state
   (+0x10cc, 5 = established) and the callers. On for every player since
   #498, where both mass drops on 2026-11-28 began with a joiner's own
   connect-closed: each close also has the next Party pump write the net:
   lines at once (net_stats_snapshot), so the log shows how long each device
   had been quiet. The close sends the peer connect-closed (message 3:
   {the peer's id for the channel, ours, the reason}) only from state 5. */
typedef void(__fastcall *channel_close_t)(unsigned char *channel, int reason);
static channel_close_t channel_close_trampoline;
static const unsigned char CHANNEL_CLOSE[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x60, 0x83, 0xB9,
                                              0xCC, 0x10, 0x00, 0x00, 0x05, 0x8B, 0xFA, 0x48, 0x8B, 0xD9, 0x0F, 0x85};
static const unsigned char CHANNEL_CLOSE_CU5[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x60, 0x83, 0xB9,
                                                  0x0C, 0x11, 0x00, 0x00, 0x05, 0x8B, 0xFA, 0x48, 0x8B, 0xD9, 0x0F, 0x85};
#define CHANNEL_CLOSE_STOLEN 17

/* What a close reason means, as the CU4 code that passes it shows; NULL
   where that is not worked out, and the number is logged either way.
   4: connecting outlasted its limit (sim 0x4d0c40, from the idle check);
   7: the channel idle check (sim 0x4cfa80) found it still setting up past
   the time its settings allow; 9: the same check found the channel flagged
   unreachable; 11 and 12: the connection under it reported itself lost (it
   picks the number); 10: the peer sent connect-closed; 14: the channel's
   owner let go of it (0x5225d0, 2026-10-03). */
static const char *close_reason_name(int reason) {
    switch (reason) {
    case 0: return "no reason";
    case 4: return "connecting took too long";
    case 7: return "set-up took too long";
    case 9: return "unreachable";
    case 10: return "the peer closed it";
    case 11:
    case 12: return "connection lost";
    case 14: return "its owner let go";
    default: return NULL;
    }
}

/* " (name)", or "" when the reason has none. */
static const char *close_reason_text(int reason, char *text, size_t size) {
    const char *name = close_reason_name(reason);
    if (!name) return "";
    snprintf(text, size, " (%s)", name);
    return text;
}

/* At most `limit` lines in any 30 s for each budget, then one line saying
   the rest are not logged. 1: log this one. */
struct log_budget {
    volatile LONG window, count;
};

static int log_budget_take(struct log_budget *b, LONG limit, const char *what) {
    DWORD now = GetTickCount();
    LONG window = b->window;
    if (now - (DWORD)window > 30000 && InterlockedCompareExchange(&b->window, (LONG)now, window) == window)
        InterlockedExchange(&b->count, 0);
    LONG n = InterlockedIncrement(&b->count);
    if (n == limit + 1) fireteam_log("%s: more than %ld in 30 s; the rest are not logged", what, limit);
    return n <= limit;
}

static struct log_budget close_budget;

/* The peer's own reason for the connect-closed that made this close (reason
   10). The message handler (sim 0x52fa90) holds the decoded message on its
   stack and tests its first id against the channel's before it closes:
   mov ecx, [rsp+disp32]; cmp [rax+10C4h], ecx; jne; mov edx, 10;
   mov rcx, rax; call. The message's decoder (sim 0x533410) writes two
   32-bit ids and then the reason, so it is at the handler's rsp + disp32 +
   8, with disp32 read from the handler's own code; the decoder takes 0-19.
   -1 when the code before `ret` is not that, or the word is not a
   reason. */
static int peer_close_reason(const unsigned char *ret, const unsigned char *caller_rsp) {
    static const unsigned char compare[] = {0x39, 0x88, 0xC4, 0x10, 0x00, 0x00, 0x0F, 0x85};
    static const unsigned char compare_cu5[] = {0x39, 0x88, 0x04, 0x11, 0x00, 0x00, 0x0F, 0x85};
    static const unsigned char close10[] = {0xBA, 0x0A, 0x00, 0x00, 0x00, 0x48, 0x8B, 0xC8, 0xE8};
    const unsigned char *cmp_pat = is_cu5_sim() ? compare_cu5 : compare;
    const unsigned char *at = ret - 32;
    int reason = -1;
    __try {
        if (at[0] == 0x8B && at[1] == 0x8C && at[2] == 0x24 && !memcmp(at + 7, cmp_pat, sizeof compare) &&
            !memcmp(at + 19, close10, sizeof close10))
            reason = *(const int *)(caller_rsp + *(const int *)(at + 3) + 8);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        reason = -1;
    }
    return reason >= 0 && reason <= 19 ? reason : -1;
}

static void __fastcall hook_channel_close(unsigned char *channel, int reason) {
    /* Here, not in a helper: the caller's frame starts just above the
       return address. */
    int peer = reason == 10 ? peer_close_reason((const unsigned char *)_ReturnAddress(),
                                                (const unsigned char *)_AddressOfReturnAddress() + 8)
                            : -1;
    if (log_budget_take(&close_budget, 12, "close: channel closes")) {
        char line[32 * 16 + 1], name[48], peer_name[48], peer_text[80] = "";
        sim_stack(line, sizeof line, 1);
        int state = -1;
        __try {
            state = *(int *)(channel + sim_channel_state_off());
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
        if (peer >= 0)
            snprintf(peer_text, sizeof peer_text, "; the peer's reason %d%s", peer,
                     close_reason_text(peer, peer_name, sizeof peer_name));
        fireteam_log("close: channel %p state %d reason %d%s%s from%s", (void *)channel, state, reason,
                     close_reason_text(reason, name, sizeof name), peer_text, line);
        net_stats_snapshot("a channel close");
    }
    channel_close_trampoline(channel, reason);
}

/* --- Why the simulation lets a machine go (#488, #498) ---------------------

   The simulation keeps a view of each remote machine. Its mode (view +0x40,
   with an id at +0x44) climbs as the machine joins: 5 is in the game, and
   the world's drop to joining (sim 0x4fcc20) moves every in-game view from
   5 to 4. Each mode change goes through one setter (sim 0x50c770 on CU4:
   view, mode, id). A view that is killed is set to mode 0, and the caller
   then stores why at view +0x3c, in the instruction right after the call:
   mov dword [reg+3Ch], imm32. The reason is read from that instruction, so
   no address here names one. The one caller that stores a register instead
   (sim 0x50d050: view, reason) is hooked on its own. Each line names the
   view's channel (+0x58), the one the close: lines name.

   A view is killed by the machine that decides to, usually the host, so a
   joiner's log alone does not say why the host let it go. */
typedef void(__fastcall *view_set_mode_t)(unsigned char *view, int mode, int id);
typedef void(__fastcall *view_kill_t)(unsigned char *view, int reason);
static view_set_mode_t view_set_mode_trampoline;
static view_kill_t view_kill_trampoline;
static unsigned char *view_sim;
static struct log_budget view_kill_budget, view_mode_budget;

/* The setter's first 12 bytes (push rbx; sub rsp, 20h; mov rbx, rcx;
   cmp edx, 2) are moved; the jl after them stays, so the hook is the
   12-byte form and the compare's flags carry over to it. */
static const unsigned char VIEW_SET_MODE[] = {0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B,
                                              0xD9, 0x83, 0xFA, 0x02, 0x7C, 0x70, 0x75, 0x4D};
#define VIEW_SET_MODE_STOLEN 12
static const unsigned char VIEW_KILL[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83,
                                          0xEC, 0x20, 0x83, 0x79, 0x3C, 0x00, 0x8B, 0xFA};
#define VIEW_KILL_STOLEN 14

/* What a view's reason means, from the CU4 code that stores it; NULL where
   that is not worked out. 1: a view's channel-closed handler (sim 0x4dc2a0);
   6: the other machine's view message says it has no view of this one;
   7: a mode change the setter refuses, or a join that stopped making
   progress (the world's join code; its tests are not worked out);
   8: a machine acknowledged fewer players than this one has in the game
   (sim 0x4c9989); 9, 10 and 11: three checks in the view's update (sim
   0x50c560), read as replication failures but not traced further. */
static const char *view_reason_name(int reason) {
    switch (reason) {
    case 1: return "its channel closed";
    case 6: return "the other machine dropped its view";
    case 7: return "refused change or stalled join";
    case 8: return "players not acknowledged";
    case 9:
    case 10:
    case 11: return "replication failed";
    default: return NULL;
    }
}

/* The reason a setter's caller stores at view +0x3c right after the call:
   mov dword [reg+3Ch], imm32 ([REX] C7 /0 3C imm32). -1: nothing is stored
   there (a mode change or a teardown); -2: a register is stored (the view
   kill, logged by its own hook). */
static int view_reason_after(const unsigned char *ret) {
    int reason = -1;
    __try {
        const unsigned char *p = ret;
        if (p[0] >= 0x40 && p[0] <= 0x47) p++; /* REX without W: still a dword */
        int disp8_no_sib = (p[1] & 0xC0) == 0x40 && (p[1] & 7) != 4 && p[2] == 0x3C;
        if (p[0] == 0xC7 && (p[1] & 0x38) == 0 && disp8_no_sib) reason = *(const int *)(p + 3);
        else if (p[0] == 0x89 && disp8_no_sib) reason = -2;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        reason = -1;
    }
    return reason;
}

/* The view's type (+4), its channel (+0x58) and that channel's state. */
static void view_describe(unsigned char *view, char *text, size_t size) {
    int type = -1, state = -1;
    unsigned char *channel = NULL;
    __try {
        type = *(int *)(view + 4);
        channel = *(unsigned char **)(view + 0x58);
        if (channel) state = *(int *)(channel + sim_channel_state_off());
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    snprintf(text, size, "view %p (type %d, channel %p state %d)", (void *)view, type, (void *)channel, state);
}

static void view_kill_log(unsigned char *view, int was_mode, int reason, const unsigned char *ret) {
    if (!log_budget_take(&view_kill_budget, 16, "view: kills")) return;
    char line[32 * 16 + 1], about[112];
    sim_stack(line, sizeof line, 2);
    view_describe(view, about, sizeof about);
    const char *name = view_reason_name(reason);
    fireteam_log("view: %s killed in mode %d, reason %d%s%s%s, at sim+%llx; from%s", about, was_mode, reason,
                 name ? " (" : "", name ? name : "", name ? ")" : "", (unsigned long long)(ret - view_sim), line);
    net_stats_snapshot("a view kill");
}

static void __fastcall hook_view_set_mode(unsigned char *view, int mode, int id) {
    const unsigned char *ret = (const unsigned char *)_ReturnAddress();
    int was_mode = -1, was_id = -1, now_mode = -1, now_id = -1;
    __try {
        was_mode = *(int *)(view + 0x40);
        was_id = *(int *)(view + 0x44);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    view_set_mode_trampoline(view, mode, id);
    __try {
        now_mode = *(int *)(view + 0x40);
        now_id = *(int *)(view + 0x44);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    if (was_mode < 0 || (now_mode == was_mode && now_id == was_id)) return;
    /* A change the setter refused: it killed the view itself, and that
       inner call logged the kill. */
    if (mode != 0 && now_mode == 0) return;
    if (now_mode == 0) {
        int reason = view_reason_after(ret);
        if (reason == -2) return;
        if (reason >= 0) {
            view_kill_log(view, was_mode, reason, ret);
            return;
        }
    }
    if (!log_budget_take(&view_mode_budget, 48, "view: mode changes")) return;
    char line[32 * 16 + 1], about[112];
    sim_stack(line, sizeof line, 1);
    view_describe(view, about, sizeof about);
    fireteam_log("view: %s mode %d -> %d (id %d)%s, at sim+%llx; from%s", about, was_mode, now_mode, now_id,
                 now_mode == 0 ? " without a reason" : "", (unsigned long long)(ret - view_sim), line);
}

static void __fastcall hook_view_kill(unsigned char *view, int reason) {
    const unsigned char *ret = (const unsigned char *)_ReturnAddress();
    int mode = -1, set = 1;
    __try {
        set = *(int *)(view + 0x3c) != 0;
        mode = *(int *)(view + 0x40);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    /* It does nothing to a view that already has a reason. */
    if (!set) view_kill_log(view, mode, reason, ret);
    view_kill_trampoline(view, reason);
}

/* The watches, from the code search (scans_worker); once is enough. */
static void close_watch_install(void) {
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return;
    view_sim = sim;
    int hits;
    if (!channel_close_trampoline) {
        unsigned char *fn = scan_get(SCAN_CHANNEL_CLOSE, &hits);
        if (fn)
            channel_close_trampoline = (channel_close_t)inline_hook(fn, CHANNEL_CLOSE_STOLEN, (void *)hook_channel_close);
        fireteam_log("close: channel-close watch %s (%d matches)", channel_close_trampoline ? "on" : "failed", hits);
    }
    if (!view_kill_trampoline) {
        unsigned char *fn = scan_get(SCAN_VIEW_KILL, &hits);
        if (fn) view_kill_trampoline = (view_kill_t)inline_hook(fn, VIEW_KILL_STOLEN, (void *)hook_view_kill);
        fireteam_log("view: kill watch %s (%d matches)", view_kill_trampoline ? "on" : "failed", hits);
    }
    if (!view_set_mode_trampoline) {
        unsigned char *fn = scan_get(SCAN_VIEW_SET_MODE, &hits);
        if (fn)
            view_set_mode_trampoline =
                (view_set_mode_t)hook_entry(fn, VIEW_SET_MODE_STOLEN, (void *)hook_view_set_mode, 1);
        fireteam_log("view: mode watch %s (%d matches)", view_set_mode_trampoline ? "on" : "failed", hits);
    }
}

__declspec(dllexport) int mjolnir_sim_watch_close(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    close_watch_install();
    return 0;
}

/* A public game that takes joins in progress plays on when its joiners leave.
   The game engine's end test (sim 0x2aea40, called each update by 0x2b1170)
   ends a free-for-all once fewer than two teams are active if the player
   table has ever held two players (0x2ae830 counts player records, and a
   player who left keeps one), so a joiner leaving a host's match ended it
   (two PCs, 2026-10-03: player_quit, then game_over). On a host taking joins
   in progress, an "end" for too few players or teams (reasons 0 and 2) is
   answered "go on"; score limits and the game type's own end (reason 4,
   0x2b1170's own score checks) still end the game. */
typedef char(__fastcall *end_check_t)(unsigned *winner, char *tie, unsigned *reason);
static end_check_t end_check_trampoline;
static const unsigned char END_CHECK[] = {0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x40, 0x18, 0x48, 0x89, 0x50, 0x10, 0x48,
                                          0x89, 0x48, 0x08, 0x53, 0x56, 0x41, 0x56, 0x48, 0x81, 0xEC, 0x90, 0x00,
                                          0x00, 0x00, 0x48, 0x89, 0x78, 0xD8};
#define END_CHECK_STOLEN 15

static char __fastcall hook_end_check(unsigned *winner, char *tie, unsigned *reason) {
    unsigned local_reason = 0;
    unsigned *out = reason ? reason : &local_reason;
    char ends = end_check_trampoline(winner, tie, out);
    if (ends) {
        /* Every "end" the engine reaches, once per reason a match, with the
           game's player entries' teams (options +0x2e0, 0xb0 apart, team at
           +0xa8): reason 2 is "fewer than two teams active", 4 the game
           type's own end (Megalo). */
        static unsigned long long logged_instance;
        static unsigned logged_reasons;
        unsigned char *g = sim_game_globals();
        unsigned long long instance = g ? *(unsigned long long *)(g + 0x18) : 0;
        if (instance != logged_instance) {
            logged_instance = instance;
            logged_reasons = 0;
        }
        if (*out < 32 && !(logged_reasons & (1u << *out))) {
            logged_reasons |= 1u << *out;
            char teams[200] = "";
            size_t at = 0;
            size_t gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off();
            for (int i = 0; g && i < 16; i++)
                if (g[gp + i * ms])
                    at += (size_t)snprintf(teams + at, sizeof teams - at, " %d:t%d", i,
                                           (signed char)g[gp + i * ms + mt]);
            fireteam_log("game: the engine ends the match: reason %u, winner %d, tie %d; players%s", *out,
                         winner ? (int)*winner : -1, tie ? *tie : -1, at ? teams : " none");
        }
    }
    if (ends && (*out == 0 || *out == 2) && ((keep_lobby && join_in_progress) || warfare_keep_playing())) {
        static DWORD last;
        if (GetTickCount() - last > 30000) {
            last = GetTickCount();
            fireteam_log("game: the engine would end the match for too few players (reason %u); the joinable/PWR game plays on",
                         *out);
        }
        if (tie) *tie = 0;
        *out = 0;
        return 0;
    }
    return ends;
}

/* The sim's thread-local block (sim_game_globals is its +0x60): +0x38 is the
   game engine's globals, whose +0x08/+0x0a/+0x16/+0x18 are team masks. */
static unsigned char *sim_tls_block(void) {
    unsigned char *g = sim_game_globals();
    if (!g) return NULL;
    static unsigned tls_index = ~0u;
    if (tls_index == ~0u) {
        unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
        IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
        IMAGE_DATA_DIRECTORY d = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS];
        tls_index = *(unsigned *)(uintptr_t)((IMAGE_TLS_DIRECTORY64 *)(sim + d.VirtualAddress))->AddressOfIndex;
    }
    void **tls_array = (void **)__readgsqword(0x58);
    return tls_array ? (unsigned char *)tls_array[tls_index] : NULL;
}

/* The game's end (sim 0x2afa70: winner, end the game, reason; the round end
   mjolnir_sim_end_game calls), whichever test asked for it: 0x2b1170 ends a
   game for reason 13 when the engine's team masks disagree (a player on a
   team the game type does not have, #229), and for 5/6 on score; the end
   test above gives 0-4.
   Logged with the team masks and each player's team. */
typedef void(__fastcall *game_end_t)(unsigned long long winner, char end_game, int reason);
static game_end_t game_end_trampoline;
static const unsigned char GAME_END[] = {0x44, 0x89, 0x44, 0x24, 0x18, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41,
                                         0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x48,
                                         0x41, 0x8B, 0xF0, 0x8B, 0xD9};
static const unsigned char GAME_END_CU5[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x44, 0x89, 0x44, 0x24, 0x18,
                                             0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                             0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x40};
#define GAME_END_STOLEN 17

static void __fastcall hook_game_end(unsigned long long winner, char end_game, int reason) {
    char teams[240] = "";
    unsigned short m8 = 0, ma = 0, m16 = 0, m18 = 0;
    __try {
        unsigned char *g = sim_game_globals();
        unsigned char *block = sim_tls_block();
        unsigned char *e = block ? *(unsigned char **)(block + 0x38) : NULL;
        if (e) {
            m8 = *(unsigned short *)(e + 8);
            ma = *(unsigned short *)(e + 0xa);
            m16 = *(unsigned short *)(e + 0x16);
            m18 = *(unsigned short *)(e + 0x18);
        }
        size_t at = 0, gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off();
        for (int i = 0; g && i < 16; i++)
            if (g[gp + i * ms])
                at += (size_t)snprintf(teams + at, sizeof teams - at, " %d:t%d", i,
                                       (signed char)g[gp + i * ms + mt]);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    fireteam_log("game: the match ends: reason %d, winner %d, end game %d; team masks +8 %04x +a %04x +16 %04x +18 "
                 "%04x; players%s",
                 reason, (int)winner, end_game, m8, ma, m16, m18, teams[0] ? teams : " none");
    game_end_trampoline(winner, end_game, reason);
}

static void hook_end_check_once(unsigned char *sim) {
    (void)sim;
    if (!game_end_trampoline) {
        int hits;
        unsigned char *fn = scan_get(SCAN_GAME_END, &hits);
        if (fn) game_end_trampoline = (game_end_t)inline_hook(fn, GAME_END_STOLEN, (void *)hook_game_end);
        fireteam_log("game: match end %s (%d matches)", game_end_trampoline ? "hooked" : "not found", hits);
    }
    if (end_check_trampoline) return;
    int hits;
    unsigned char *fn = scan_get(SCAN_END_CHECK, &hits);
    if (fn) end_check_trampoline = (end_check_t)inline_hook(fn, END_CHECK_STOLEN, (void *)hook_end_check);
    fireteam_log("game: end-of-match test %s (%d matches)", end_check_trampoline ? "hooked" : "not found", hits);
}

/* Join in progress, host side: put a joiner's players into the running game.
   A Blam game's machines and players come from its options at game start
   (sim 0x20f530: machine mask G+0x26c, 6-byte machine ids G+0x270 per peer,
   16 player entries of 0xb0 at G+0x2e0, each made by player-new 0x182000),
   and the session's players parameter (index 7, +0x44f8) is republished from
   those options, so a peer that joins later is in the session membership
   (players +0x1410, 0xb0 apart, mask +0x140c) but never in the game. This
   adds the joiner's machine (machine id 0x4d15a0, machine table 0x183a00),
   fills each of its players' option entries the way the pre-game handler
   does (0x55b2c0), creates them with player-new's join-in-progress flag set
   and republishes the players parameter; on the simulation thread.
   Measured on two PCs on 2026-11-29 (CU4 1121610), the simulation now does
   this by itself: a joiner's machine went into the live table and its player
   onto it in the same second, and a player who dropped and came back was
   reattached, with the inject idle (49 of the 52 player-new calls in that
   PC's log had returned -1). So the inject acts only on what the live table
   lacks (jip_core.h), and never rewrites what the simulation put there. */
typedef char(__fastcall *player_new_t)(int index, unsigned char *options, char joined_in_progress);
typedef void(__fastcall *machines_update_t)(unsigned mask, unsigned char *identifiers);
typedef void(__fastcall *machine_id_t)(unsigned char *peer, unsigned char *identifier);
static player_new_t player_new_jip;
static machines_update_t machines_update;
static machine_id_t machine_id;
static const unsigned char PLAYER_NEW[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x44, 0x8B, 0x0D,
                                           0,    0,    0,    0,    0x48, 0x8B, 0xF2, 0x65, 0x48, 0x8B, 0x04, 0x25,
                                           0x58, 0x00, 0x00, 0x00, 0x8B, 0xD1, 0x41, 0x0F, 0xB6, 0xE8};
static const unsigned char PLAYER_NEW_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1,
                                                1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char MACHINES_UPDATE[] = {0x40, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                                0x57, 0x48, 0x81, 0xEC, 0x00, 0x01, 0x00, 0x00, 0x65, 0x48, 0x8B,
                                                0x04, 0x25, 0x58, 0x00, 0x00, 0x00, 0x8B, 0xD9, 0x8B, 0x0D};
static const unsigned char MACHINE_ID[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x45, 0x33, 0xDB, 0x45, 0x33, 0xD2, 0x33, 0xC0,
                                           0x48, 0x8B, 0xDA, 0x4C, 0x8B, 0xC9, 0x41, 0xB8, 0x08, 0x00, 0x00, 0x00};

static void log_game_players(const char *when, unsigned char *g) {
    char line[200];
    size_t at = 0, gp = sim_g_players_off(), ms = sim_member_stride();
    for (int i = 0; i < 16; i++)
        if (g[gp + i * ms]) at += (size_t)snprintf(line + at, sizeof line - at, " %d", i);
    line[at] = 0;
    fireteam_log("inject: %s: machines %05x, players%s", when, *(unsigned *)(g + sim_g_mach_mask_off()),
                 at ? line : " none");
}

/* The live machine table (TLS +0xf0), which the machine-table update 0x183a00
   writes and the simulation maintains from the session itself: mask +4,
   identifiers +8 (JIP_ID_BYTES per peer index), the local machine's
   identifier valid at +0x6e and its index at +0x78. NULL off the simulation
   thread. jip_core.h says why the inject reads this and not the options copy. */
static unsigned char *live_machines(void) {
    return sim_tls_slot(0xf0);
}

/* A bit per machine index a live player is on (player records 0x4b0/CU5 0x500 apart in
   the players table, TLS +0x30; in use when the salt at +0 is set; machine
   index at +0x1a, -1 while detached). */
static unsigned live_players_mask(void) {
    unsigned char *players = sim_tls_slot(0x30);
    unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
    size_t p_stride = sim_player_stride();
    unsigned mask = 0;
    for (int p = 0; data && p < 16; p++) {
        unsigned char *record = data + (size_t)p * p_stride;
        short machine = *(short *)(record + 0x1a);
        if (*(unsigned short *)record && machine >= 0 && machine < JIP_PEERS) mask |= 1u << machine;
    }
    return mask;
}

/* The host's own machine in the live table; -1 if unknown. For the log. */
static int host_machine_index(void) {
    unsigned char *live = live_machines();
    if (!live || !live[0x6e]) return -1;
    int index = *(int *)(live + 0x78);
    return index >= 0 && index < JIP_PEERS ? index : -1;
}

/* Appends to a fixed line buffer, dropping what does not fit. */
static void line_add(char *line, size_t size, size_t *at, const char *format, ...) {
    if (*at >= size) return;
    va_list args;
    va_start(args, format);
    int n = vsnprintf(line + *at, size - *at, format, args);
    va_end(args);
    if (n > 0) *at = *at + (size_t)n < size ? *at + (size_t)n : size;
}

/* One line with every machine the session or the game knows: each peer's
   identifier, the options copy (G +0x26c/+0x270), the live table, and which
   machine each live player is on (-1: detached). Written when the inject
   adds or waits, which is when a playtest's log needs it. */
static void log_machine_state(const char *why, unsigned char *session, unsigned char *g) {
    char line[1400];
    size_t at = 0;
    unsigned peers = *(unsigned *)(session + 0x5c), options = *(unsigned *)(g + sim_g_mach_mask_off());
    unsigned char *live = live_machines();
    unsigned live_mask = live ? *(unsigned *)(live + 4) : 0;
    size_t id_off = sim_g_mach_ids_off(), p_stride = sim_player_stride();
    line_add(line, sizeof line, &at, "inject: machines (%s): peers %05x, options %05x, live %05x, host machine %d;",
             why, peers, options, live_mask, host_machine_index());
    for (int i = 0; i < JIP_PEERS; i++) {
        unsigned bit = 1u << i;
        if (!((peers | options | live_mask) & bit)) continue;
        line_add(line, sizeof line, &at, " %d:", i);
        if (peers & bit) {
            unsigned char id[16] = {0};
            machine_id(session + 0x60 + i * 0x128, id);
            line_add(line, sizeof line, &at, " peer %08x %04x", *(unsigned *)id, *(unsigned short *)(id + 4));
        }
        if (options & bit) {
            unsigned char *id = g + id_off + i * JIP_ID_BYTES;
            line_add(line, sizeof line, &at, " options %08x %04x", *(unsigned *)id, *(unsigned short *)(id + 4));
        }
        if (live_mask & bit) {
            unsigned char *id = live + 8 + i * JIP_ID_BYTES;
            line_add(line, sizeof line, &at, " live %08x %04x", *(unsigned *)id, *(unsigned short *)(id + 4));
        }
    }
    unsigned char *players = sim_tls_slot(0x30);
    unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
    line_add(line, sizeof line, &at, "; players");
    for (int p = 0; data && p < 16; p++) {
        unsigned char *record = data + (size_t)p * p_stride;
        if (*(unsigned short *)record) line_add(line, sizeof line, &at, " %d@%d", p, *(short *)(record + 0x1a));
    }
    fireteam_log("%s", line);
}

/* A machine-state line whenever the hosted session's peers, the live machines
   or the machines with a player on them change (checked every 30 ticks): what
   the simulation does by itself as players join, leave and come back, beside
   what the inject does. A playtest's log then shows every join and leave. */
static void jip_watch_tick(void) {
    if (!life_cycle || life_cycle[0] != 3 || !sim_sessions) return;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1]) return;
    unsigned char *live = live_machines();
    if (!live) return;
    unsigned char *session = NULL;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    for (int si = 0; si < 2; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (*(int *)(s + s_life) == 6 && *(unsigned *)(s + 0x5c)) session = s;
    }
    if (!session) return;
    static unsigned last_peers, last_live, last_with;
    static unsigned char *last_g;
    unsigned peers = *(unsigned *)(session + 0x5c), live_mask = *(unsigned *)(live + 4);
    unsigned with_player = live_players_mask();
    if (g == last_g && peers == last_peers && live_mask == last_live && with_player == last_with) return;
    last_g = g;
    last_peers = peers;
    last_live = live_mask;
    last_with = with_player;
    log_machine_state("changed", session, g);
}

/* 1 when a hosted session in the in-game life cycle has a member whose peer
   has no live machine, or no live player on its machine (simulation thread).
   From the live table, not the options copy: the copy never learns that the
   simulation took a player back, and asked for the inject twice a second for
   the rest of the match (#489). */
static int inject_needed(void) {
    if (!life_cycle || life_cycle[0] != 3 || !sim_sessions) return 0;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1]) return 0;
    unsigned char *live = live_machines();
    if (!live) return 0;
    unsigned live_mask = *(unsigned *)(live + 4), with_player = live_players_mask();
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off(), ms = sim_member_stride();
    for (int si = 0; si < 2; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (*(int *)(s + s_life) != 6) continue;
        unsigned peers = *(unsigned *)(s + 0x5c);
        unsigned members = *(unsigned *)(s + 0x140c);
        for (int p = 0; p < 16; p++) {
            unsigned char *member = s + 0x1410 + p * ms;
            int peer = *(int *)(member + 0xc);
            if (!(members & (1u << p)) || peer < 0 || peer >= JIP_PEERS || !(peers & (1u << peer)) ||
                *(int *)(member + 0x1c) == -1)
                continue;
            if (!(live_mask & (1u << peer)) || !(with_player & (1u << peer))) return 1;
        }
    }
    return 0;
}

/* A team game, as the lobby started it (native\team_game.txt, "1"), or as
   the session's game variant says (+0x63cc present when +0x63c8 is set,
   +0x2bc bit 0 "teams on"). The variant alone is not enough: at the start
   it is still the free-for-all one the level loader swaps out as the map
   loads. */
static int lobby_team_game(unsigned char *session) {
    if (!dir[0]) find_dir();
    int lobby = -1;
    FILE *f = open_request("team_game.txt");
    if (f) {
        int c = fgetc(f);
        fclose(f);
        if (c == '1' || c == '0') lobby = c - '0';
    }
    size_t gv_p = sim_session_gv_present_off(), gv_d = sim_session_gv_data_off(), gv_t = sim_session_gv_teams_off();
    if (!session || !session[gv_p]) return lobby == 1;
    int engine = session[gv_d] | (session[gv_d + 1] << 8);
    return teams_competitive(engine, lobby, session[gv_d + gv_t]);
}

/* A team game's two teams: red (0) or blue (1), whichever has fewer of the
   game's other players (options entries, team at +0xa8); red on a tie. A
   joiner who kept the team number of their slot (2, 3, ...) would be on a
   team the game type does not have, and the engine ends such a game at once
   as a draw (sim 0x2b1170, reason 13; #229). */
static int smaller_team(unsigned char *g, int self) {
    int count[2] = {0, 0};
    size_t gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off();
    for (int i = 0; i < 16; i++) {
        if (i == self || !g[gp + i * ms]) continue;
        signed char t = (signed char)g[gp + i * ms + mt];
        if (t == 0 || t == 1) count[t]++;
    }
    return count[1] < count[0] ? 1 : 0;
}

/* --- Clients: each player's team as the host has it (#350) ----------------

   The game's own motion tracker calls a blip friendly when the two actors'
   Unreal team components hold the same two bytes (UBlamGameTeamComponent
   +0xa8 allegiance, +0xa9 multiplayer team; exe 0x7cb0b00, called for each
   blip by exe 0x7cb13f0, which stores the answer at blip +0x39). The
   multiplayer byte is the unit's +0x1bb (snapshot record +0x81, exe
   0x7a18f30), which sim 0x182cb0 copies from its player's +0xad every tick.

   On the host +0xad is the team the game put the player on. On a client it
   is the team in the configuration the client was sent (sim 0x1823c0, from
   configuration +0x88), and that can be the player's seat number: the
   session numbers a team game's members 0, 1, 2, 3 (the playtest's "2:t2->t0
   3:t3->t1") and only the list the host publishes is re-teamed
   (teams_balance, inject_players). Test copies showed it: seat 2, red on the
   host, was team 2 on both joining copies, its own biped read Green there,
   and its tracker drew its red teammate as an enemy.

   So on a client in a multiplayer game (game globals +0x10 == 3, +0x11 == 4,
   distributed client), every tick,
   a player whose +0xad differs from the host's team for them gets the host's
   team: the entry for them in the players list the host published (session
   +0x45f8, 16 entries of 0xb0, identifier +0x12 = player +8, team +0xa8).
   A test copy's joiners never reach that list (the simulation adds them
   itself), so there, in a team game, a joined-in-progress player takes the
   team the host's player-new hook sends as +0x4a4. A free-for-all needs
   nothing: the list numbers its players by slot and so does the
   configuration (0, 1, 2 on host and clients alike), so every other player
   is on another team and the tracker draws them all as enemies, as the
   host's does. Only +0xad is written; the unit, the
   snapshot and the component follow within a tick. The host is never
   touched, so its balancer (sim 0x2b3f50, which counts +0xad) and its own
   team changes (sim 0x1823c0) see what they always did. A configuration
   update that puts the seat number back is undone on the next tick. */
static unsigned char *players_list_session(void) {
    /* The simulation session with peers and a players list (+0x4580 / CU5 +0x48e0 set),
       the client's (state == 4) first. Not joined_session(): its
       own peer's +0x174 is 1 only while joining, and read 2 in a running
       game on one test copy, so that lookup found no session there. */
    find_sim_sessions();
    if (!sim_sessions || !*sim_sessions) return NULL;
    unsigned char *found = NULL;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    size_t pp = sim_session_players_present_off();
    for (int si = 0; si < 2; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (!*(unsigned *)(s + 0x5c) || !s[pp]) continue;
        if (*(int *)(s + s_life) == 4) return s;
        if (!found) found = s;
    }
    return found;
}

static void client_teams_tick(void) {
    unsigned char *g = sim_game_globals();
    if (!g || !g[1] || g[0x10] != 3 || g[0x11] != 4) return;
    unsigned char *players = sim_tls_slot(0x30);
    unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
    if (!data) return;
    unsigned char *session = players_list_session();
    unsigned char *list = session ? session + sim_session_players_list_off() : NULL;
    /* The test copy fallback is for team games only. In a free-for-all
       nobody sets +0x4a4 (the balancer runs only with teams on), so it reads
       0 for every player and put them all on team 0: friends on the tracker.
       The lobby writes team_game.txt on a joiner from the host's "starting"
       (the session's variant and the client's game globals say teams off in
       team games too), read again every two seconds. */
    static int team_game;
    static DWORD team_game_read;
    if (test_instance() && GetTickCount() - team_game_read > 2000) {
        team_game_read = GetTickCount();
        team_game = lobby_team_game(NULL);
    }
    static unsigned short said[16];
    size_t p_stride = sim_player_stride(), p_team = sim_player_team_off();
    size_t ms = sim_member_stride(), mt = sim_member_team_off();
    for (int i = 0; i < 16; i++) {
        unsigned char *p = data + (size_t)i * p_stride;
        if (!*(unsigned short *)p) continue;
        unsigned long long id = *(unsigned long long *)(p + 8);
        int team = -1;
        const char *from = "the host's players list";
        for (int e = 0; list && e < 16; e++) {
            unsigned char *entry = list + e * ms;
            if (entry[0] && *(unsigned long long *)(entry + 0x12) == id) {
                team = (signed char)entry[mt];
                break;
            }
        }
        if (team < 0 && test_instance() && team_game && (*(unsigned *)(p + 4) & 0x8000)) {
            int sent = *(int *)(p + p_team);
            if (sent == 0 || sent == 1) team = sent, from = "the test copy host's team";
        }
        if (team < 0 || team > 15 || p[0xad] == (unsigned char)team) continue;
        unsigned short change = (unsigned short)(p[0xad] << 8 | team);
        if (said[i] != change) {
            said[i] = change;
            fireteam_log("teams: client: player %d was on team %d, the host has them on %d (%s)", i,
                         (signed char)p[0xad], team, from);
        }
        p[0xad] = (unsigned char)team;
    }
}

/* The motion tracker's team test (#350), exe 0x7cb0b00. With the game's
   allegiance subsystem in place (BlamGameAllegianceSubsystem, a game
   instance subsystem, there in every match; its ally rows at +0xb8 allow
   each allegiance only itself) the test reads the allegiance bytes, and an
   allegiance of 0xFF on either side is hostile outright. Every player of a
   Megalo game has allegiance 0xFF (P+0xac, sim 0x1823c0), so every tracker
   drew every player as an enemy. The host's tracker was right only with bots
   in: the bot team table gives its players a campaign team (teams_players).

   The two jumps that make 0xFF hostile (`je` at exe 0x7cb0c86 and 0x7cb0c8c,
   to the `bl = 1` at 0x7cb0cb2) are moved four bytes on, past that store, so
   the result is the test's own comparison of both bytes, which it made
   first: two players are friends when their multiplayer teams are equal. An
   actor with a real allegiance still differs from one with none, so a
   campaign player (allegiance 1) sees what it always did; the jumps are put
   back whenever no multiplayer game runs (game globals +0x10 != 3). */
static const unsigned char TRACKER_TEST[] = {0x4C, 0x8B, 0xC0, 0x48, 0x85, 0xC0, 0x74, 0x3D, 0x8B, 0x48, 0x08,
                                             0x0F, 0xBA, 0xE1, 0x1E, 0x72, 0x34, 0x40, 0x80, 0xFF, 0xFF, 0x74,
                                             0x2A, 0x41, 0x80, 0xFE, 0xFF, 0x74, 0x24, 0x41, 0x3A, 0xFE};
#define TRACKER_JE_SELF 22  /* rel8 of `je` after `cmp dil, 0xff` */
#define TRACKER_JE_OTHER 28 /* rel8 of `je` after `cmp r14b, 0xff` */
static unsigned char *tracker_test;
static int tracker_test_on;

static void tracker_teams_tick(void) {
    static int looked;
    if (!looked) {
        /* On the simulation thread: never search here (130 ms over the exe),
           only take the worker's answer once it is in. */
        if (!scan_ready(SCAN_TRACKER_TEST)) return;
        looked = 1;
        int hits;
        tracker_test = scan_get(SCAN_TRACKER_TEST, &hits);
        fireteam_log("teams: the motion tracker's team test %s (%d matches)", tracker_test ? "found" : "not found",
                     hits);
    }
    if (!tracker_test) return;
    unsigned char *g = sim_game_globals();
    int want = g && g[1] && g[0x10] == 3;
    if (want == tracker_test_on) return;
    DWORD old;
    if (!VirtualProtect(tracker_test, sizeof TRACKER_TEST, PAGE_EXECUTE_READWRITE, &old)) return;
    tracker_test[TRACKER_JE_SELF] = want ? 0x2E : 0x2A;
    tracker_test[TRACKER_JE_OTHER] = want ? 0x28 : 0x24;
    VirtualProtect(tracker_test, sizeof TRACKER_TEST, old, &old);
    FlushInstructionCache(GetCurrentProcess(), tracker_test, sizeof TRACKER_TEST);
    tracker_test_on = want;
    fireteam_log("teams: the motion tracker compares %s", want ? "multiplayer teams (a multiplayer game)"
                                                               : "allegiances only (the game's own test)");
}

/* --- Test copies: a team for each joining copy ----------------------------

   Copies on one account join the host's simulation just after its game has
   started, so each simulation adds them as players joined in progress
   (player-new, sim 0x182000: index, options entry, joined in progress; from
   sim 0x4feac0). Such a player's team comes from the balancer at sim
   0x2b3f50, not from its options: it counts the players who asked for the
   same team (player +0xad) by the team they are on (+0x4a4) and takes the
   first team nobody of them is on, which for the first player to ask for
   blue is team 0. Every joining copy was red with the host, asking for blue
   (+0xad 1, +0x4a4 0), on every copy alike. In test copies a player joined
   in progress in a team game is put on the team it asked for, and the change
   is flagged the way the balancer flags its own (sim 0x4d1d40: 7, player,
   0x1000), on every copy. */
typedef unsigned long long(__fastcall *player_new_full_t)(int, unsigned char *, char);
typedef void(__fastcall *player_changed_t)(int, int, int, int);
static player_new_full_t real_player_new;
static player_changed_t player_changed;

/* mov [r8+rdx+4A4h], ecx; mov r8d, 1000h; movsx edx, r15w; mov ecx, r10d; call rel32 */
static const unsigned char TEAM_SET[] = {0x41, 0x89, 0x8C, 0x10, 0xA4, 0x04, 0x00, 0x00, 0x41, 0xB8, 0x00,
                                         0x10, 0x00, 0x00, 0x41, 0x0F, 0xBF, 0xD7, 0x41, 0x8B, 0xCA, 0xE8};
/* CU5: lea rdx, [rax+rax*4]; shl rdx, 8; mov [rdx+rcx+4F4h], eax; mov ecx, 7; movsx edx, bp; call rel32 */
static const unsigned char TEAM_SET_CU5[] = {0x41, 0xB8, 0x00, 0x10, 0x00, 0x00, 0x48, 0x8D, 0x14, 0x80, 0x4B,
                                             0x8B, 0x04, 0x2E, 0x48, 0xC1, 0xE2, 0x08, 0x48, 0x8B, 0x48, 0x50,
                                             0x8B, 0x46, 0x04, 0x89, 0x84, 0x0A, 0xF4, 0x04, 0x00, 0x00, 0xB9,
                                             0x07, 0x00, 0x00, 0x00, 0x0F, 0xBF, 0xD5, 0xE8};

static unsigned long long __fastcall hook_player_new(int index, unsigned char *options, char joined_in_progress) {
    unsigned long long made = real_player_new(index, options, joined_in_progress);
    __try {
        int team_game = lobby_team_game(NULL);
        unsigned char *players = sim_tls_slot(0x30);
        unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
        int slot = (int)(made & 0xffff);
        size_t p_stride = sim_player_stride(), p_team = sim_player_team_off();
        if (data && (int)made != -1) {
            unsigned char *p = data + (size_t)slot * p_stride;
            int asked = (signed char)p[0xad];
            /* The host decides; every other copy gets the change as the
               player's update. A joining copy skips it: its team_game.txt can
               be the Steam install's, copied in with the rest. The team asked for
               is the slot number past the second player (teams 2, 3, ...), which
               our two-team game types do not have, so: red or blue, whichever
               the other players are on fewer of, red on a tie (host, then
               blue, red, blue, ...). */
            if (joined_in_progress && team_game && player_changed && !test_joiner) {
                int count[2] = {0, 0};
                for (int i = 0; i < 16; i++) {
                    unsigned char *o = data + (size_t)i * p_stride;
                    if (i == slot || !*(unsigned short *)o) continue;
                    int t = *(int *)(o + p_team);
                    if (t == 0 || t == 1) count[t]++;
                }
                int team = count[1] < count[0] ? 1 : 0;
                if (*(int *)(p + p_team) != team || asked != team) {
                    *(int *)(p + p_team) = team;
                    p[0xad] = (unsigned char)team;
                    player_changed(7, (short)slot, 0x1000, 0);
                }
            }
            fireteam_log("teams: player %d made%s%s: asked for team %d, on team %d", slot,
                         joined_in_progress ? " (joined in progress)" : "", team_game ? " in a team game" : "", asked,
                         *(int *)(p + p_team));
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("teams: the new player was unreadable");
    }
    return made;
}

static const char *hook_player_new_install(void) {
    if (real_player_new) return "already hooked";
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return "simulation DLL not loaded";
    int hits;
    unsigned char *fn = find_in_module(sim, PLAYER_NEW, PLAYER_NEW_MASK, sizeof PLAYER_NEW, 1, &hits);
    if (!fn) return "player-new not found";
    int cu5 = is_cu5_sim();
    size_t tlen = cu5 ? sizeof TEAM_SET_CU5 : sizeof TEAM_SET;
    unsigned char *set = find_in_module(sim, cu5 ? TEAM_SET_CU5 : TEAM_SET, NULL, tlen, 1, &hits);
    if (!set) return "the balancer's team write not found";
    player_changed = (player_changed_t)(set + tlen + 4 + *(int *)(set + tlen));
    /* push rbx/rbp/rsi/rdi; sub rsp,28h (9 bytes), then mov r9d,[rip+X] (7):
       the trampoline loads the same dword through an absolute address
       (mov r9, imm64; mov r9d, [r9] zero-extends as the original does). */
    unsigned char *global = fn + 16 + *(int *)(fn + 12);
    unsigned char *tramp = (unsigned char *)VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!tramp) return "no memory";
    unsigned char *p = tramp;
    memcpy(p, fn, 9), p += 9;
    *p++ = 0x49, *p++ = 0xB9, *(unsigned char **)p = global, p += 8; /* mov r9, imm64 */
    *p++ = 0x45, *p++ = 0x8B, *p++ = 0x09;                            /* mov r9d, [r9] */
    *p++ = 0xFF, *p++ = 0x25, *(int *)p = 0, p += 4;
    *(unsigned char **)p = fn + 16, p += 8; /* jmp fn+16 */
    DWORD old;
    if (!VirtualProtect(fn, 16, PAGE_EXECUTE_READWRITE, &old)) return "VirtualProtect failed";
    unsigned char patch[16];
    memset(patch, 0x90, sizeof patch);
    patch[0] = 0xFF, patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = (void *)hook_player_new;
    memcpy(fn, patch, sizeof patch);
    VirtualProtect(fn, 16, old, &old);
    FlushInstructionCache(GetCurrentProcess(), fn, 16);
    real_player_new = (player_new_full_t)tramp;
    /* The injector looks player-new up by its first bytes, which the jump
       now replaces: it calls through the hooked entry instead. */
    player_new_jip = (player_new_t)fn;
    return "hooked";
}

/* --- The team each player chose in the lobby (#516) -----------------------

   teams_core.h says what the desired team is and why the players list is
   where it is kept. This half: MJOLNIRLobby tells each machine its own lobby
   team (mjolnir_team_want), and the session's player-add and
   player-properties encoders, wrapped in the session's message table (no
   code patched), write it into the configuration this machine sends the
   host. Checked on two PCs (2026-11-30): the joiner's player-properties
   went out with the whole configuration (mask 0x7f) as the match's session
   formed, and the host's players list had that player's +0x86 set to the
   team asked for, just before teams_balance ran. The host sends itself
   nothing, so teams_balance uses the host's own team for its own player.
   Also checked there: both players on red, then a move to blue between
   matches (the next match's session took the new team), and a player kicked
   and joining again in progress (the smaller team, on both PCs, once the
   host's list followed its game). */
static const unsigned char PROPS_REG[] = {0xC7, 0x80, 0x54, 0x07, 0x00, 0x00, 0x88, 0x00, 0x00, 0x00, 0xC7, 0x80,
                                          0x58, 0x07, 0x00, 0x00, 0x88, 0x00, 0x00, 0x00, 0x48, 0x8D, 0x0D, 0x00,
                                          0x00, 0x00, 0x00, 0x48, 0x89, 0x88, 0x60, 0x07, 0x00, 0x00};
static const unsigned char PROPS_REG_CU5[] = {0xC7, 0x80, 0x54, 0x07, 0x00, 0x00, 0xA0, 0x00, 0x00, 0x00, 0xC7, 0x80,
                                              0x58, 0x07, 0x00, 0x00, 0xA0, 0x00, 0x00, 0x00, 0x48, 0x8D, 0x0D, 0x00,
                                              0x00, 0x00, 0x00, 0x48, 0x89, 0x88, 0x60, 0x07, 0x00, 0x00};
static const unsigned char PROPS_REG_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
                                               1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1};
typedef char props_reg_fits[sizeof PROPS_REG == TEAMS_PROPS_PATTERN && sizeof PROPS_REG_CU5 == TEAMS_PROPS_PATTERN &&
                            sizeof PROPS_REG_MASK == sizeof PROPS_REG
                                ? 1
                                : -1];

typedef void(__fastcall *message_encode_t)(void *stream, void *size, unsigned char *message);
static message_encode_t teams_real_add, teams_real_props;
/* This machine's lobby team: 0 red, 1 blue, -1 none (the game's own 0xff). */
static volatile LONG teams_wanted = -1;
static volatile LONG teams_sent = -2;

static void teams_note(const char *message, unsigned char *config, unsigned char *mask) {
    LONG wanted = InterlockedCompareExchange(&teams_wanted, 0, 0);
    if (wanted != 0 && wanted != 1) return;
    /* Only into a team game, as this machine's start wrote it
       (team_game.txt: the host's START, a client's "starting"): a lobby
       message still naming the last game type can hand over a team just
       after a free-for-all's start (two PCs, 2026-11-30). A file, read only
       when one of these two messages goes out. */
    if (!lobby_team_game(NULL)) return;
    if (!teams_mark_at(config, mask, wanted, is_cu5_sim() ? TEAMS_CONFIG_DESIRED_CU5 : TEAMS_CONFIG_DESIRED)) return;
    if (InterlockedExchange(&teams_sent, wanted) != wanted)
        fireteam_log("teams: this machine's %s asks the host for team %ld", message, wanted);
}

static void __fastcall teams_encode_add(void *stream, void *size, unsigned char *message) {
    __try {
        teams_note("player-add", message + TEAMS_ADD_CONFIG, NULL);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    teams_real_add(stream, size, message);
}

static void __fastcall teams_encode_props(void *stream, void *size, unsigned char *message) {
    __try {
        teams_note("player-properties", message + TEAMS_PROPS_CONFIG, message + TEAMS_PROPS_MASK);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    teams_real_props(stream, size, message);
}

/* Wrap the two encoders, once. The table is the session's own (made at
   startup, before any lobby); its player-properties entry must hold the
   encoder the code search found, and player-add is wrapped only where its
   entry is named so. A short reason when it is not on. */
static const char *teams_install(void) {
    static const char *state;
    if (teams_real_props) return "on";
    if (!GetModuleHandleA("HaloSimulation_tag_release.dll")) return "simulation DLL not loaded";
    if (!scan_ready(SCAN_PROPS_REG)) return "code search not finished";
    int hits;
    unsigned char *at = scan_get(SCAN_PROPS_REG, &hits);
    long encoder_at, global_at;
    const char *why = NULL;
    if (!at) why = "the session's message table was not found";
    else if (!teams_table_offsets(at, TEAMS_PROPS_GLOBAL_MAX, &encoder_at, &global_at))
        why = "the message table's code has another shape";
    else {
        __try {
            unsigned char *encoder = at + encoder_at;
            unsigned char *table = *(unsigned char **)(at + global_at);
            if (!table) why = "the message table is not made yet";
            else if (strcmp(*(const char **)(table + TEAMS_PROPS_NAME), "player-properties") ||
                     *(unsigned char **)(table + TEAMS_PROPS_ENCODER) != encoder)
                why = "the message table holds something else";
            else {
                teams_real_props = (message_encode_t)encoder;
                InterlockedExchangePointer((void **)(table + TEAMS_PROPS_ENCODER), (void *)teams_encode_props);
                if (!strcmp(*(const char **)(table + TEAMS_ADD_NAME), "player-add")) {
                    teams_real_add = *(message_encode_t *)(table + TEAMS_ADD_ENCODER);
                    InterlockedExchangePointer((void **)(table + TEAMS_ADD_ENCODER), (void *)teams_encode_add);
                }
                fireteam_log("teams: a lobby team goes to the host in this machine's player-properties%s",
                             teams_real_add ? " and player-add" : " (player-add's entry not found)");
                return "on";
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            why = "the message table was unreadable";
        }
    }
    if (state != why) {
        state = why;
        fireteam_log("teams: lobby teams off: %s (%d matches)", why, hits);
    }
    return why;
}

/* A lobby team counts at a match's start only. Once a multiplayer game runs
   here (simulation thread), this machine asks for no team again: a join in
   progress goes to the smaller team, and a desired team on it would be
   honoured by the host's session but not by the players list the joiner is
   given. On two PCs (2026-11-30) a joiner who came back asking for red, the
   larger team, was red on the host's board and blue in its own game.
   MJOLNIRLobby hands the team over again at every start ("starting"). */
static void lobby_team_tick(void) {
    if (InterlockedCompareExchange(&teams_wanted, 0, 0) < 0) return;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1] || g[0x10] != 3) return;
    LONG was = InterlockedExchange(&teams_wanted, -1);
    InterlockedExchange(&teams_sent, -2); /* the next start says what it sends */
    if (was >= 0)
        fireteam_log("teams: the match is running: this machine asks for no team now (its lobby team was %s)",
                     was ? "blue" : "red");
}

/* The session member for players-list entry `e`: the one with the entry's
   identifier (+0x12 = member +4); NULL when none. */
static unsigned char *teams_member(unsigned char *e, unsigned char *session) {
    unsigned members = *(unsigned *)(session + 0x140c);
    unsigned long long id = *(unsigned long long *)(e + 0x12);
    size_t ms = sim_member_stride();
    for (int p = 0; p < 16; p++) {
        unsigned char *member = session + 0x1410 + p * ms;
        if ((members & (1u << p)) && *(unsigned long long *)(member + 4) == id) return member;
    }
    return NULL;
}

/* The pre-game handler (sim 0x55b2c0) builds the game's player entries from
   the session's members and publishes them as the players parameter, which
   the host's game and every client's are built from. A free-for-all numbers
   its players by slot; a team game keeps the team in each member's entry,
   and the third player of a fireteam comes in on team 2. Our team game types
   (team_slayer, ctf) have two teams, so the engine's team test (sim
   0x2b1170) ends the game on its first update as a draw, reason 13: every
   team game with three or more players "returned everyone to the lobby"
   (#229). A detour just before the publish (sim 0x55b803 / CU5 0x55da59)
   hands the entries and the session to teams_balance, which puts each
   player on the team they chose in the lobby (their desired team) and the
   rest on red and blue in turn (teams_assign). */
static const unsigned char PUBLISH_AT[] = {0x83, 0xF9, 0xFF, 0x0F, 0x85, 0xB1, 0xFE, 0xFF, 0xFF, 0x49,
                                           0x8D, 0x8D, 0xF8, 0x44, 0x00, 0x00, 0xC5, 0xF8, 0x77, 0xE8};
#define PUBLISH_SKIP 9 /* the cmp/jnz before the detoured lea */
static const unsigned char PUBLISH_AT_CU5[] = {0x49, 0x8D, 0x8F, 0x58, 0x48, 0x00, 0x00, 0xC5, 0xF8, 0x77, 0xE8};

static void __fastcall teams_balance(unsigned char *entries, unsigned char *session) {
    __try {
        /* The game variant parameter (+0x63cc / CU5 +0x6914) is there when +0x63c8/+0x6910 is set;
           its +0x2bc (CU5 +0x18c) bit 0 is "teams on". */
        size_t gv_p = sim_session_gv_present_off(), gv_d = sim_session_gv_data_off(),
               gv_t = sim_session_gv_teams_off();
        if (!lobby_team_game(session)) {
            static DWORD last;
            if (GetTickCount() - last > 10000) {
                last = GetTickCount();
                fireteam_log("teams: players list published, balancing off (variant present %d, flags %02x)",
                             session[gv_p], session[gv_d + gv_t]);
            }
            return;
        }
        unsigned char present[TEAMS_SEATS], *member[TEAMS_SEATS];
        signed char desired[TEAMS_SEATS], teams[TEAMS_SEATS];
        LONG mine = InterlockedCompareExchange(&teams_wanted, 0, 0);
        int own = *(int *)(session + sim_session_own_off());
        size_t ms = sim_member_stride(), md = sim_member_desired_off(), mt = sim_member_team_off();
        for (int i = 0; i < TEAMS_SEATS; i++) {
            unsigned char *e = entries + i * ms;
            present[i] = e[0] != 0;
            member[i] = present[i] ? teams_member(e, session) : NULL;
            desired[i] = present[i] ? (signed char)teams_desired(e[md]) : -1;
            if (member[i] && (mine == 0 || mine == 1) && *(int *)(member[i] + 0xc) == own) desired[i] = (signed char)mine;
        }
        int kept = teams_assign(present, desired, teams);
        char line[240];
        size_t at = 0;
        line[0] = 0;
        for (int i = 0; i < TEAMS_SEATS; i++) {
            unsigned char *e = entries + i * ms;
            if (!present[i]) continue;
            signed char before = (signed char)e[mt];
            e[mt] = (unsigned char)teams[i];
            if (member[i]) member[i][mt] = member[i][mt + 1] = (unsigned char)teams[i];
            at += (size_t)snprintf(line + at, sizeof line - at, " %d:t%d->t%d%s", i, before, teams[i],
                                   desired[i] >= 0 ? "(lobby)" : "");
        }
        fireteam_log("teams: the game's players go on their teams, %d from the lobby and the rest red and blue in "
                     "turn:%s",
                     kept, line);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("teams: the players list was unreadable; teams left as they were");
    }
}

static void teams_balance_once(void) {
    static int done;
    if (done) return;
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !scan_ready(SCAN_PUBLISH_AT)) return;
    done = 1;
    int hits;
    unsigned char *at = scan_get(SCAN_PUBLISH_AT, &hits);
    if (!at) {
        fireteam_log("teams: the players-list publish matched %d times; team games keep the game's numbering", hits);
        return;
    }
    int cu5 = is_cu5_sim();
    unsigned char *site = cu5 ? at : at + PUBLISH_SKIP; /* lea rcx,[r13+0x44f8] or [r15+0x4858] */
    unsigned char *call = site + 10;                    /* call rel32 */
    unsigned char *target = call + 5 + *(int *)(call + 1);
    unsigned char *resume = call + 5;
    unsigned char *stub = (unsigned char *)VirtualAlloc(NULL, 128, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (!stub) return;
    unsigned char *p = stub;
    /* save the volatile registers, 16-byte align with shadow space */
    static const unsigned char save[] = {0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
                                         0x48, 0x83, 0xEC, 0x28};
    memcpy(p, save, sizeof save), p += sizeof save;
    static const unsigned char args_cu4[] = {0x48, 0x8D, 0x4D, 0x40, 0x4C, 0x89, 0xEA}; /* lea rcx,[rbp+0x40]; mov rdx,r13 */
    static const unsigned char args_cu5[] = {0x48, 0x8D, 0x8D, 0x80, 0x01, 0x00, 0x00, 0x4C, 0x89, 0xFA}; /* lea rcx,[rbp+0x180]; mov rdx,r15 */
    if (cu5) memcpy(p, args_cu5, sizeof args_cu5), p += sizeof args_cu5;
    else memcpy(p, args_cu4, sizeof args_cu4), p += sizeof args_cu4;
    *p++ = 0x48, *p++ = 0xB8; /* mov rax, imm64 */
    *(void **)p = (void *)teams_balance, p += 8;
    *p++ = 0xFF, *p++ = 0xD0; /* call rax */
    static const unsigned char restore[] = {0x48, 0x83, 0xC4, 0x28, 0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59,
                                            0x41, 0x58, 0x5A, 0x59, 0x58};
    memcpy(p, restore, sizeof restore), p += sizeof restore;
    memcpy(p, site, 10), p += 10; /* lea rcx,[r13+0x44f8]; vzeroupper */
    *p++ = 0x48, *p++ = 0xB8;
    *(void **)p = target, p += 8;
    *p++ = 0xFF, *p++ = 0xD0; /* call the original target */
    *p++ = 0xFF, *p++ = 0x25, *(int *)p = 0, p += 4;
    *(void **)p = resume, p += 8; /* jmp back after the call */
    DWORD old;
    if (!VirtualProtect(site, 15, PAGE_EXECUTE_READWRITE, &old)) return;
    unsigned char patch[15];
    memset(patch, 0x90, sizeof patch);
    patch[0] = 0xFF, patch[1] = 0x25;
    memset(patch + 2, 0, 4);
    *(void **)(patch + 6) = stub;
    memcpy(site, patch, sizeof patch);
    VirtualProtect(site, 15, old, &old);
    FlushInstructionCache(GetCurrentProcess(), site, 15);
    fireteam_log("teams: a team game's players go red and blue in turn (players list publish at sim+%llx)",
                 (unsigned long long)(site - sim));
}

/* The players parameter, as the in-game handler republishes it: machine
   mask and ids, the local-machine fields cleared, then the entries. */
static void publish_players(unsigned char *session, unsigned char *g) {
    size_t hdr = sim_session_players_hdr_off(), list = sim_session_players_list_off();
    size_t param_off = sim_session_players_param_off();
    jip_copy_players(session + hdr, session + list, g, sim_member_stride());
    session[sim_session_players_present_off()] = 1;
    session[sim_session_players_flag_off()] |= 1;
    *(unsigned long long *)(session + sim_session_players_dirty_off()) = 0;
    typedef void(__fastcall * changed_t)(void *);
    (*(changed_t *)*(void **)(session + param_off))(session + param_off);
}

/* The host, in a running team game: the players list it publishes keeps
   each player's team as its own game has it (player +0xad), twice a second.
   Clients take every player's team from that list (client_teams_tick,
   #350), and the list otherwise keeps the start's teams. A player who left
   and came back takes their old seat, whose entry still held the team chosen
   in the lobby, while the game put them on the smaller team: on two PCs
   (2026-11-30) the host's board had the joiner on blue and the joiner's own
   game, from the list, on red (#516). The entry, and its session member
   (team +0xa8/+0xc0, the assignment's scratch +0xa9/+0xc1), take the game's
   team, and the list is published again. */
static void list_teams_tick(void) {
    static unsigned ticks;
    if (++ticks % 30) return;
    if (life_cycle && life_cycle[0] != 3) return;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1] || g[0x10] != 3 || !sim_sessions || !*sim_sessions) return;
    unsigned char *session = NULL;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    for (int si = 0; si < 2; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (*(int *)(s + s_life) == 6 && *(unsigned *)(s + 0x5c)) session = s;
    }
    /* A team game as the lobby started it (team_game.txt, then the variant):
       the session's variant can say teams off in a team game even mid-match
       (client_teams_tick). Read once a match: it is a file. */
    if (!session) return;
    static unsigned long long instance;
    static int team_game;
    unsigned long long now = *(unsigned long long *)(g + 0x18);
    if (now != instance) {
        instance = now;
        team_game = lobby_team_game(session);
        if (team_game) fireteam_log("teams: this team game's players list follows the game's teams");
    }
    if (!team_game) return;
    unsigned char *players = sim_tls_slot(0x30);
    unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
    if (!data) return;
    char line[160];
    size_t at = 0;
    line[0] = 0;
    size_t p_stride = sim_player_stride(), gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off();
    for (int p = 0; p < 16; p++) {
        unsigned char *record = data + (size_t)p * p_stride;
        if (!*(unsigned short *)record) continue;
        int team = (signed char)record[0xad];
        if (team != 0 && team != 1) continue;
        unsigned long long id = *(unsigned long long *)(record + 8);
        for (int e = 0; e < 16; e++) {
            unsigned char *entry = g + gp + e * ms;
            if (!entry[0] || *(unsigned long long *)(entry + 0x12) != id || entry[mt] == team) continue;
            at += (size_t)snprintf(line + at, sizeof line - at, " %d:t%d->t%d", e, (signed char)entry[mt], team);
            entry[mt] = (unsigned char)team;
            unsigned char *member = teams_member(entry, session);
            if (member) member[mt] = member[mt + 1] = (unsigned char)team;
        }
    }
    if (!at) return;
    publish_players(session, g);
    fireteam_log("teams: the players list follows the game's teams again:%s", line);
}

/* A seat that changes hands keeps nothing of its last player (#236).
   A player who leaves a match under way keeps their player record and score;
   whoever takes the seat next gets both. Two ways: a peer that rejoins on the
   departed peer's slot is handed the old player record outright (the engine
   raises player_rejoined, nothing is created), and a joiner put in by
   inject_players gets a fresh record on an index whose engine score (game
   engine globals +0x32c0, four shorts a player, sim 0x2adc70) was never
   cleared. Each seat's player identifier (options entry +0x12, 8 bytes, from
   the session member's +4) is remembered; when a seat's member or record
   shows a different one, the seat's engine score is cleared, and a reused
   record takes the newcomer's identifier and profile and is republished.
   The same person coming back keeps their score, as the engine intends. */
static unsigned long long seat_id[16];
static unsigned seat_known;
static unsigned long long seat_instance;

static void seat_reset_score(int p) {
    unsigned char *block = sim_tls_block();
    unsigned char *e = block ? *(unsigned char **)(block + 0x38) : NULL;
    if (!e) return;
    short *score = (short *)(e + 0x32c0 + p * 8);
    fireteam_log("seats: seat %d's engine score was %d %d %d %d", p, score[0], score[1], score[2], score[3]);
    memset(score, 0, 8);
}

static void seats_tick(void) {
    /* The session can already describe the next round while the previous
       game's options still exist. Never publish a handoff during travel. */
    if (!life_cycle || life_cycle[0] != 3) return;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1] || g[0x10] != 3 || !sim_sessions || !*sim_sessions) return;
    unsigned long long instance = *(unsigned long long *)(g + 0x18);
    if (instance != seat_instance) {
        seat_instance = instance;
        seat_known = 0;
    }
    unsigned char *session = NULL;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    for (int si = 0; si < 2; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (*(int *)(s + s_life) == 6 && *(unsigned *)(s + 0x5c)) session = s;
    }
    if (!session) return;
    unsigned members = *(unsigned *)(session + 0x140c);
    int republish = 0;
    size_t gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off(), csz = sim_member_cfg_size();
    /* native\seat_test.txt "<seat>": treat that seat as handed to another
       player once (the record's identifier is changed), for a test with one
       account per PC. Removed after use. */
    char test_path[MAX_PATH];
    snprintf(test_path, sizeof test_path, "%sseat_test.txt", dir);
    FILE *tf = fopen(test_path, "r");
    if (tf) {
        int t = -1;
        if (fscanf(tf, "%d", &t) != 1) t = -1;
        fclose(tf);
        DeleteFileA(test_path);
        if (t >= 0 && t < 16 && g[gp + t * ms]) {
            *(unsigned long long *)(g + gp + t * ms + 0x12) ^= 1;
            fireteam_log("seats: test: seat %d's record now carries another identifier", t);
        }
    }
    for (int p = 0; p < 16; p++) {
        unsigned char *entry = g + gp + p * ms;
        if (!entry[0]) continue;
        unsigned long long id = *(unsigned long long *)(entry + 0x12);
        unsigned char *member = session + 0x1410 + p * ms;
        if ((members & (1u << p)) && *(int *)(member + 0x1c) != -1) {
            unsigned long long member_id = *(unsigned long long *)(member + 4);
            if (member_id && member_id != id) {
                /* Membership alone is not a handoff. Wait until the game
                   has actually attached this seat to the incoming peer. */
                int peer = *(int *)(member + 0xc);
                unsigned char *players = sim_tls_slot(0x30);
                unsigned char *data = players ? *(unsigned char **)(players + 0x50) : NULL;
                unsigned char *record = data ? data + (size_t)p * sim_player_stride() : NULL;
                if (!jip_seat_attached(*(unsigned *)(session + 0x5c), peer, record)) continue;
                /* A different player was handed this seat's record. */
                unsigned char team = entry[mt];
                memcpy(entry + 0x12, member + 4, 8);
                memcpy(entry + 0x20, member + 0x20, csz);
                entry[mt] = team;
                seat_reset_score(p);
                republish = 1;
                fireteam_log("seats: seat %d went to another player (%016llx -> %016llx); its score is cleared", p, id,
                             member_id);
                id = member_id;
            }
        }
        if ((seat_known & (1u << p)) && seat_id[p] != id) {
            /* A fresh record on a seat another player used this match. */
            seat_reset_score(p);
            fireteam_log("seats: seat %d has a new player (%016llx -> %016llx); its score is cleared", p, seat_id[p],
                         id);
        }
        seat_id[p] = id;
        seat_known |= 1u << p;
    }
    if (republish) publish_players(session, g);
}

static void inject_players(void) {
    unsigned char *g = sim_game_globals();
    if (!g || !g[1]) {
        fireteam_log("inject: no game running on the simulation thread");
        return;
    }
    unsigned char *session = NULL;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    size_t gp = sim_g_players_off(), ms = sim_member_stride(), mt = sim_member_team_off(), csz = sim_member_cfg_size();
    size_t mask_off = sim_g_mach_mask_off(), ids_off = sim_g_mach_ids_off();
    for (int si = 0; si < 2 && sim_sessions; si++) {
        unsigned char *s = *sim_sessions + si * s_stride;
        if (*(int *)(s + s_life) == 6 && *(unsigned *)(s + 0x5c)) session = s;
    }
    if (!session) {
        fireteam_log("inject: no session hosted here");
        return;
    }
    unsigned char *live = live_machines();
    if (!live) {
        fireteam_log("inject: no live machine table");
        return;
    }
    unsigned peers = *(unsigned *)(session + 0x5c);
    unsigned members = *(unsigned *)(session + 0x140c);
    unsigned live_mask = *(unsigned *)(live + 4), with_player = live_players_mask();
    int added = 0, acted = 0;
    for (int peer = 0; peer < JIP_PEERS; peer++) {
        if (!(peers & (1u << peer))) continue;
        unsigned char fresh[16] = {0}; /* the writer copies up to 8 bytes */
        machine_id(session + 0x60 + peer * 0x128, fresh);
        /* Decided from the live table (jip_core.h). A player whose game
           dropped and who joins again before the host has timed out their old
           connection is two peers with one machine identifier; added as a
           second machine, the simulation closed every other connection and
           disbanded the session (2026-10-24 18:39, #233). That new peer waits
           until the simulation drops the old machine; the check runs again
           every 30 ticks. */
        enum jip_need need = jip_peer_need(live_mask, live + 8, with_player, peer, fresh);
        if (need == JIP_NOTHING) continue;
        if (need == JIP_WAIT) {
            static DWORD said[JIP_PEERS];
            if (GetTickCount() - said[peer] > 15000) {
                said[peer] = GetTickCount();
                fireteam_log("inject: peer %d is machine %d again (%08x %04x); waiting for its old connection to close",
                             peer, jip_find_twin(live_mask, live + 8, peer, fresh), *(unsigned *)fresh,
                             *(unsigned short *)(fresh + 4));
                log_machine_state("waiting", session, g);
            }
            continue;
        }
        if (!acted++) log_game_players("before", g);
        if (need == JIP_MACHINE) {
            /* The live table plus this machine: never one built from the
               options copy, which would drop the machines the simulation put
               back itself and detach their players (#489). */
            log_machine_state("adding", session, g);
            unsigned char ids[JIP_IDS_BYTES + 16] = {0}; /* the update reads 8 bytes from +0x5e */
            unsigned mask = jip_next_table(live_mask, live + 8, peer, fresh, ids);
            machines_update(mask, ids);
            live_mask = *(unsigned *)(live + 4);
            fireteam_log("inject: machine %d added (%08x %04x)", peer, *(unsigned *)fresh, *(unsigned short *)(fresh + 4));
        } else {
            fireteam_log("inject: machine %d (%08x %04x) is in the game already, with no player on it", peer,
                         *(unsigned *)fresh, *(unsigned short *)(fresh + 4));
        }
        /* The options copy follows this machine, as it always has (the log
           and the players list read it); its stale entries are left alone. */
        unsigned char *id = g + ids_off + peer * JIP_ID_BYTES;
        memcpy(id, fresh, JIP_ID_BYTES);
        *(unsigned *)(g + mask_off) |= 1u << peer;
        for (int p = 0; p < 16; p++) {
            unsigned char *member = session + 0x1410 + p * ms;
            if (!(members & (1u << p)) || *(int *)(member + 0xc) != peer || *(int *)(member + 0x1c) == -1) continue;
            unsigned char *entry = g + gp + p * ms;
            if (entry[0]) {
                static DWORD taken_said[16];
                if (GetTickCount() - taken_said[p] > 15000) {
                    taken_said[p] = GetTickCount();
                    fireteam_log("inject: player %d's options entry is taken", p);
                }
                continue;
            }
            memset(entry, 0, ms);
            entry[0] = 1;
            entry[8] = member[0x10];
            *(unsigned short *)(entry + 0xa) = *(unsigned short *)(member + 0x1c);
            memcpy(entry + 0xc, id, 6);
            memcpy(entry + 0x12, member + 4, 8);
            memcpy(entry + 0x20, member + 0x20, csz);
            /* Teams off in the game variant: each player is its own team,
               as the pre-game handler numbers them. */
            if (!lobby_team_game(session)) entry[mt] = (unsigned char)(p & 0xf);
            else entry[mt] = (unsigned char)smaller_team(g, p);
            char made = player_new_jip(p, entry, 1);
            fireteam_log("inject: player %d (peer %d, team %u) created -> %d", p, peer, entry[mt], made);
            added++;
        }
    }
    if (!added) {
        static DWORD none_said;
        if (acted && GetTickCount() - none_said > 15000) {
            none_said = GetTickCount();
            fireteam_log("inject: no new player to add (peers %05x, live %05x, with a player %05x, members %05x)",
                         peers, live_mask, live_players_mask(), members);
        }
        return;
    }
    publish_players(session, g);
    log_game_players("after", g);
    log_machine_state("after", session, g);
}

static int inject_prepare(void);

__declspec(dllexport) int mjolnir_sim_inject_player(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    if (!inject_prepare()) return 0;
    InterlockedExchange(&inject_request, 1);
    fireteam_log("inject: queued for the next simulation tick");
    return 0;
}

/* Find the injection's functions and hook the main-game tick: 1 when ready.
   The searches are the worker's (scans_worker); a failure costs nothing
   more to ask again, but mjolnir_jip_tick asks at most once a world. */
static int inject_prepare(void) {
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
    }
    if (!player_new_jip) {
        player_new_jip = (player_new_t)scan_get(SCAN_PLAYER_NEW, &hits);
        if (!player_new_jip) fireteam_log("inject: player-new matched %d times", hits);
        machines_update = (machines_update_t)scan_get(SCAN_MACHINES_UPDATE, &hits);
        if (!machines_update) fireteam_log("inject: machine table update matched %d times", hits);
        machine_id = (machine_id_t)scan_get(SCAN_MACHINE_ID, &hits);
        if (!machine_id) fireteam_log("inject: machine id matched %d times", hits);
        if (!player_new_jip || !machines_update || !machine_id) {
            player_new_jip = NULL;
            return 0;
        }
    }
    find_sim_sessions();
    hook_end_check_once(sim);
    return install_main_tick(sim);
}

/* (fade_in 0 0 0 15) through the simulation's hs_compile_and_evaluate (sim
   0x1f8b30, the call MJOLNIRBlamConsole makes), on the simulation thread,
   once a game has run for three seconds: mjolnir_sim_fade_in. Not run for a
   joiner any more: its view is already up when it spawns (its black screens
   were a missing biped), and the fade flashed it black once more. */
typedef unsigned char(__fastcall *hs_evaluate_t)(unsigned long long unused, const char *source, const char *text,
                                                 char interactive, unsigned unused5, int *value, int *type);
static hs_evaluate_t hs_evaluate;
static const unsigned char HS_EVALUATE[] = {0x48, 0x89, 0x54, 0x24, 0x10, 0x56, 0xB8, 0x50, 0x20, 0x00, 0x00, 0xE8, 0,
                                            0,    0,    0,    0x48, 0x2B, 0xE0, 0x48, 0x89, 0xAC, 0x24, 0x70, 0x20};
static const unsigned char HS_EVALUATE_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1};

static int find_hs_evaluate(const char *what) {
    if (hs_evaluate) return 1;
    int hits = 0;
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    hs_evaluate = sim ? (hs_evaluate_t)scan_get(SCAN_HS_EVALUATE, &hits) : NULL;
    if (!hs_evaluate) fireteam_log("game: script evaluator not found (%d matches); %s", hits, what);
    return hs_evaluate != NULL;
}

static void fade_in_tick(void) {
    static unsigned running_ticks;
    static unsigned long long instance;
    unsigned char *g = sim_game_globals();
    if (!g || !g[1] || g[0] || *(unsigned long long *)(g + 0x18) != instance) {
        running_ticks = 0;
        instance = g ? *(unsigned long long *)(g + 0x18) : 0;
        return;
    }
    if (++running_ticks < 90) return;
    running_ticks = 0;
    InterlockedExchange(&fade_in_pending, 0);
    if (!find_hs_evaluate("the view stays faded")) return;
    int value = -1, type = 0;
    __try {
        hs_evaluate(0, "mjolnir_lobby", "(fade_in 0 0 0 15)", 1, 0, &value, &type);
        fireteam_log("game: faded the joiner's view in");
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("game: fade_in faulted (%08lx)", GetExceptionCode());
    }
}

__declspec(dllexport) int mjolnir_sim_fade_in(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !install_main_tick(sim)) return 0;
    InterlockedExchange(&fade_in_pending, 1);
    fireteam_log("game: fade-in queued");
    return 0;
}

/* Script lines for the Lua mods (MJOLNIRLevelLoader's kill floors and lifts),
   run through the same evaluator on the simulation thread while a game is
   running. native\script.txt: "<id>\n" then up to SCRIPT_MAX lines;
   mjolnir_sim_script queues a new id's lines and the next main tick runs
   them. MJOLNIRBlamConsole does the same for a typed line, but it is a
   developer mod: a player's game has only this one. */
#define SCRIPT_MAX 16
#define SCRIPT_LINE 256
static SRWLOCK script_lock = SRWLOCK_INIT;
static char script_lines[SCRIPT_MAX][SCRIPT_LINE];
static int script_count;

static void script_tick(void) {
    char lines[SCRIPT_MAX][SCRIPT_LINE];
    AcquireSRWLockExclusive(&script_lock);
    int n = script_count;
    memcpy(lines, script_lines, sizeof lines);
    script_count = 0;
    InterlockedExchange(&script_pending, 0);
    ReleaseSRWLockExclusive(&script_lock);
    unsigned char *g = sim_game_globals();
    if (!n || !g || !g[1] || !find_hs_evaluate("script lines dropped")) return;
    for (int i = 0; i < n; i++) {
        int value = -1, type = 0;
        __try {
            hs_evaluate(0, "mjolnir_lobby", lines[i], 1, 0, &value, &type);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("game: script line faulted (%08lx): %s", GetExceptionCode(), lines[i]);
        }
    }
}

__declspec(dllexport) int mjolnir_sim_script(void *L) {
    (void)L;
    static long long last_id = -1;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !install_main_tick(sim)) return 0;
    FILE *f = open_request("script.txt");
    if (!f) return 0;
    char line[SCRIPT_LINE];
    long long id = -1;
    if (fgets(line, sizeof line, f)) id = strtoll(line, NULL, 10);
    if (id < 0 || id == last_id) {
        fclose(f);
        return 0;
    }
    last_id = id;
    AcquireSRWLockExclusive(&script_lock);
    while (script_count < SCRIPT_MAX && fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = '\0';
        if (line[0]) strcpy(script_lines[script_count++], line);
    }
    if (script_count) InterlockedExchange(&script_pending, 1);
    ReleaseSRWLockExclusive(&script_lock);
    fclose(f);
    return 0;
}

/* AI in a multiplayer game (docs/bots.md). ai_place's core returns unless the
   game options' mode byte ([TLS+0x60]+0x10) is campaign (1) or Firefight (2);
   a Megalo match is 3, so every squad placement is dropped
   (docs/re/ai_in_multiplayer.md). The patch turns its first test,
   `cmp byte [rax+10h],1; jz place`, into an unconditional jump. Nothing else
   gates the AI: placed actors path, fight and die under Megalo. Found by its
   bytes, so a game update that moves it is left alone rather than patched
   blind. */
static const unsigned char AI_PLACE_GATE[] = {0x80, 0x78, 0x10, 0x01, 0x74, 0x22, 0x48, 0x85, 0xC0, 0x0F, 0x84,
                                              0x62, 0x02, 0x00, 0x00, 0x80, 0x38, 0x00, 0x75, 0x0A, 0x80, 0x78,
                                              0x01, 0x00};
/* The jump byte reads 0x74 as shipped, 0xEB once patched. */
static const unsigned char AI_PLACE_GATE_MASK[] = {1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char AI_PLACE_GATE_CU5[] = {0x80, 0x78, 0x10, 0x01, 0x74, 0x22, 0x48, 0x85,
                                                  0xC0, 0x0F, 0x84, 0x55, 0x02, 0x00, 0x00};
static const unsigned char AI_PLACE_GATE_MASK_CU5[] = {1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
#define AI_PLACE_JZ 4

static void elite_capsule_arm(unsigned char *sim);

/* The HUD calls this each time it starts bots. It also arms the elites'
   lower capsule (elite_capsule_tick, below). */
__declspec(dllexport) int mjolnir_bots_enable(void *L) {
    (void)L;
    static int done;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    LONGLONG started = qpc_now();
    elite_capsule_arm(sim);
    if (done) return 0;
    int hits;
    unsigned char *found = scan_get(SCAN_AI_PLACE_GATE, &hits);
    if (found && found[AI_PLACE_JZ] != 0x74 && found[AI_PLACE_JZ] != 0xEB) found = NULL, hits = 0;
    done = 1;
    if (!found) {
        fireteam_log("bots: ai_place gate matched %d times, left alone (AI will not spawn)", hits);
        return 0;
    }
    if (found[AI_PLACE_JZ] != 0xEB) {
        DWORD old;
        if (!VirtualProtect(found + AI_PLACE_JZ, 1, PAGE_EXECUTE_READWRITE, &old)) return 0;
        found[AI_PLACE_JZ] = 0xEB;
        VirtualProtect(found + AI_PLACE_JZ, 1, old, &old);
        FlushInstructionCache(GetCurrentProcess(), found + AI_PLACE_JZ, 1);
        fireteam_log("bots: ai_place places squads in multiplayer games (sim+%llx)",
                     (unsigned long long)(found + AI_PLACE_JZ - sim));
    }
    fireteam_log("bots: the first start's setup took %.2f ms", qpc_ms(started));
    return 0;
}

/* Red and blue bots (docs/bots.md; docs/re/ai_in_multiplayer.md "Teams in a
   Megalo match"). A line of native\bot_teams.txt, "<campaign team>
   <multiplayer team>" (-1 for none), pairs a bot side's campaign team with
   its multiplayer team, both ways:

   - AI units. Every tick the unit update gives an AI's unit the pair (actor
     team, -1). Here the store's `or dx, 0xff00` becomes a call to a few bytes
     of our own that take the multiplayer team from the table, so the board,
     the colours and the damage code (whose team tests compare multiplayer
     teams in a Megalo game) see the bot's side.
   - Players. An AI decides who is its enemy by campaign teams alone (a
     perceived unit's +0x1ba against the actor's team, sim 0x7ade0 and
     ai_set_team), and a player's unit has campaign team -1 in a Megalo game,
     which every AI takes for an enemy: bots shot their own side. A player's
     unit copies its pair from the player (+0xac, +0xad) every tick, so each
     player on a multiplayer team the table names gets that side's campaign
     team, and an AI of the side sees a friend.

   Teams the table does not name keep -1; an empty file puts everything back.
   Found by its bytes, changed on the simulation thread between ticks, and
   undone there once the game is no longer a Megalo one, whatever the HUD
   does. */
static const unsigned char AI_UNIT_TEAM[] = {0x0F, 0xB6, 0x54, 0x08, 0x2C, 0x66, 0x81, 0xCA, 0x00,
                                             0xFF, 0x66, 0x41, 0x89, 0x97, 0xBA, 0x01, 0x00, 0x00};
#define AI_UNIT_TEAM_OR 5
#define AI_UNIT_TEAM_OR_LENGTH 5
/* push rcx; push rax; lea rcx, [table]; movzx eax, dl; mov dh, [rcx+rax];
   pop rax; pop rcx; ret. The table sits TEAM_TABLE bytes in. */
static const unsigned char TEAM_CAVE[] = {0x51, 0x50, 0x48, 0x8D, 0x0D, 0x17, 0x00, 0x00, 0x00, 0x0F,
                                          0xB6, 0xC2, 0x8A, 0x34, 0x01, 0x58, 0x59, 0xC3};
#define TEAM_TABLE 32
static unsigned char *team_site, *team_cave;
static SRWLOCK team_lock = SRWLOCK_INIT;
static unsigned char team_wanted[256];
/* Multiplayer team -> the campaign team a player on it gets (0xFF: none),
   as the HUD asked and as the simulation thread applies it. */
static unsigned char player_team_wanted[8], player_team[8];
/* Players given a campaign team here: their datum's salt and the team
   written, so only a byte this code wrote is ever put back. */
#define TEAM_PLAYERS 16
static unsigned short player_set_salt[TEAM_PLAYERS];
static unsigned char player_set_team[TEAM_PLAYERS];
static unsigned player_set;

/* On the simulation thread, each tick: every player on a multiplayer team
   the table names takes its side's campaign team (`on`), and a byte written
   here goes back to -1 once its player is on no such team, the table is
   empty or the game is over. The players table (TLS 0x30) is a data array:
   datum size at +0x20, bound at +0x44, data at +0x50, in-use bitmap at
   +0x58, a datum's salt in its first word. A record the engine's own player
   walk skips (+4 bit 1) is still written here, from whatever team it last
   had. */
static void teams_players(int on) {
    unsigned char *players = sim_tls_slot(0x30);
    if (!players) return;
    long long size = *(long long *)(players + 0x20);
    int bound = *(int *)(players + 0x44);
    unsigned char *base = *(unsigned char **)(players + 0x50);
    unsigned *used = *(unsigned **)(players + 0x58);
    if ((size != 0x4b0 && size != 0x500) || !base || !used) return;
    if (bound > TEAM_PLAYERS) bound = TEAM_PLAYERS;
    for (int i = 0; i < TEAM_PLAYERS; i++) {
        unsigned char *p = i < bound && (used[i >> 5] >> (i & 31) & 1) ? base + i * size : NULL;
        unsigned short salt = p ? *(unsigned short *)p : 0;
        signed char mp = p ? (signed char)p[0xad] : -1;
        unsigned char want = on && p && mp >= 0 && mp < 8 ? player_team[mp] : 0xFF;
        int mine = (player_set >> i & 1) && p && salt == player_set_salt[i] && p[0xac] == player_set_team[i];
        if (want != 0xFF) {
            if (p[0xac] != want && (p[0xac] == 0xFF || mine)) p[0xac] = want;
            if (p[0xac] == want) {
                player_set |= 1u << i;
                player_set_salt[i] = salt;
                player_set_team[i] = want;
            }
        } else if (player_set >> i & 1) {
            if (mine) p[0xac] = 0xFF;
            player_set &= ~(1u << i);
        }
    }
}

/* Somewhere within a rel32 call of `from`. */
static unsigned char *alloc_near(unsigned char *from, size_t size) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    uintptr_t step = si.dwAllocationGranularity, base = (uintptr_t)from & ~(step - 1);
    for (uintptr_t d = step; d < 0x70000000; d += step) {
        void *p = VirtualAlloc((void *)(base - d), size, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
        if (!p) p = VirtualAlloc((void *)(base + d), size, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE);
        if (p) return (unsigned char *)p;
    }
    return NULL;
}

static void team_site_write(const unsigned char *bytes) {
    DWORD old;
    if (!VirtualProtect(team_site, AI_UNIT_TEAM_OR_LENGTH, PAGE_EXECUTE_READWRITE, &old)) return;
    memcpy(team_site, bytes, AI_UNIT_TEAM_OR_LENGTH);
    VirtualProtect(team_site, AI_UNIT_TEAM_OR_LENGTH, old, &old);
    FlushInstructionCache(GetCurrentProcess(), team_site, AI_UNIT_TEAM_OR_LENGTH);
}

/* On the simulation thread, between ticks: the call in while the HUD has
   asked for teams and the game is a Megalo one, the store as it ships
   otherwise; a new table goes into the cave when the HUD changes it. */
static void teams_tick(void) {
    unsigned char *g = sim_game_globals();
    LONG want = team_wanted_count && g && g[0x10] == 3;
    LONG changed = InterlockedExchange(&teams_pending, 0);
    if (want != teams_installed || (want && changed)) {
        if (want) {
            AcquireSRWLockShared(&team_lock);
            memcpy(team_cave + TEAM_TABLE, team_wanted, sizeof team_wanted);
            memcpy(player_team, player_team_wanted, sizeof player_team);
            ReleaseSRWLockShared(&team_lock);
        }
    }
    teams_players(want);
    if (want != teams_installed) {
        if (want) {
            unsigned char call[AI_UNIT_TEAM_OR_LENGTH] = {0xE8};
            *(int *)(call + 1) = (int)(team_cave - (team_site + AI_UNIT_TEAM_OR_LENGTH));
            team_site_write(call);
            unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
            fireteam_log("bots: AI units take a multiplayer team from their campaign team (sim+%llx, %ld team(s))",
                         (unsigned long long)(team_site - sim), team_wanted_count);
        } else {
            team_site_write(AI_UNIT_TEAM + AI_UNIT_TEAM_OR);
            fireteam_log("bots: AI units have no multiplayer team again");
        }
        InterlockedExchange(&teams_installed, want);
    }
}

/* native\bot_teams.txt, then the next tick installs or removes the table. */
__declspec(dllexport) int mjolnir_bots_teams(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !install_main_tick(sim)) return 0;
    if (!team_cave) {
        int hits;
        unsigned char *at = scan_get(SCAN_AI_UNIT_TEAM, &hits);
        if (!at) {
            fireteam_log("bots: the unit team store matched %d times, left alone (bots keep no team)", hits);
            return 0;
        }
        unsigned char *cave = alloc_near(at, 4096);
        if (!cave) {
            fireteam_log("bots: no memory within reach of the unit team store; bots keep no team");
            return 0;
        }
        memcpy(cave, TEAM_CAVE, sizeof TEAM_CAVE);
        memset(cave + TEAM_TABLE, 0xFF, sizeof team_wanted);
        team_site = at + AI_UNIT_TEAM_OR;
        team_cave = cave;
    }
    unsigned char table[256], players[8];
    memset(table, 0xFF, sizeof table);
    memset(players, 0xFF, sizeof players);
    int count = 0;
    FILE *f = open_request("bot_teams.txt");
    if (f) {
        int campaign, multiplayer;
        while (fscanf(f, "%d %d", &campaign, &multiplayer) == 2) {
            if (campaign >= 0 && campaign < 255 && multiplayer >= -1 && multiplayer < 8) {
                table[campaign] = (unsigned char)multiplayer;
                if (multiplayer >= 0) players[multiplayer] = (unsigned char)campaign;
                count++;
            }
        }
        fclose(f);
    }
    AcquireSRWLockExclusive(&team_lock);
    memcpy(team_wanted, table, sizeof table);
    memcpy(player_team_wanted, players, sizeof players);
    team_wanted_count = count;
    ReleaseSRWLockExclusive(&team_lock);
    InterlockedExchange(&teams_pending, 1);
    return 0;
}

/* Elites under low doorways (docs/bots.md; docs/re/ai_in_multiplayer.md
   "Elites in the side doorways"). An AI never crouches for its path, and an
   elite stands 0.8 wu: Blood Gulch's side doors leave 0.82 over their ramps,
   and an elite jams under the lintel unless its standing body is 0.71 or
   less. What collides is not the tag's `height standing` but `physics.pill
   shapes`, which the tag load builds from the heights and radius: Havok
   capsules in place, shared by every elite_ai biped, so lowering the
   standing one's upper vertex changes every elite at once, placed or not.
   Once the HUD has started bots, each Megalo game has elites 0.70 tall;
   any other game gets back the capsule the load built.

   The biped is found through the simulation's tag table, afresh on each
   pass: leaving a match unloads every tag, and the next load builds the
   capsule again, often at the same address. The table object and the
   sixteen segment bases an encoded offset resolves against come from
   crates/blam-live/src/tagtable.rs's two code anchors. Nothing is written
   unless the tag's radius, the block's count and the capsule's type, radius
   and lower vertex read as the load builds them, and only the value the
   load built (or this code wrote) is replaced. */
static const unsigned char TAG_TABLE_STORE[] = {0x48, 0x89, 0x1D, 0, 0, 0, 0, 0xC6, 0x43, 0x31, 0x01, 0x48, 0x8B, 0xCB};
static const unsigned char TAG_TABLE_STORE_MASK[] = {1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1};
static const unsigned char SEGMENT_DECODE[] = {0x4C, 0x8D, 0x35, 0,    0,    0,    0,    0x48, 0x63,
                                               0xC2, 0x49, 0x8D, 0x0C, 0x80, 0x49, 0xC1, 0xE8, 0x1C};
static const unsigned char SEGMENT_DECODE_MASK[] = {1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
#define ELITE_BIPED "objects\\characters\\elite_ai\\elite_ai"
#define BOT_ELITE_HEIGHT 0.70f
/* A biped tag's resident root (CU4, measured live): the physics struct's
   height standing and radius, and its pill shapes block {count, encoded
   offset, definition}. */
#define BIPED_HEIGHT_STANDING 0x5DC
#define BIPED_RADIUS 0x5E4
#define BIPED_PILLS 0x604
/* A built pill, an hkpCapsuleShape (0x70 bytes, standing first): shape type
   at +0x38, radius at +0x40, upper vertex z at +0x58, lower at +0x68. */
#define PILL_TYPE 0x38
#define PILL_RADIUS 0x40
#define PILL_TOP_Z 0x58
#define PILL_BOTTOM_Z 0x68
#define HK_CAPSULE 5
static unsigned char **tag_table;
static unsigned long long *tag_segments;
static unsigned elite_capsule_tag;

static unsigned char *module_global(int scan, const char *what) {
    int hits;
    unsigned char *at = scan_get(scan, &hits);
    if (!at) {
        fireteam_log("tags: the %s matched %d times; no tag of the running game is changed", what, hits);
        return NULL;
    }
    /* `op [rip+d]`, seven bytes, d at +3. */
    return at + 7 + *(int *)(at + 3);
}

static void elite_capsule_arm(unsigned char *sim) {
    static int found;
    if (!found) {
        found = -1;
        tag_table = (unsigned char **)module_global(SCAN_TAG_TABLE_STORE, "tag table's store");
        tag_segments = (unsigned long long *)module_global(SCAN_SEGMENT_DECODE, "segment decode");
        if (tag_table && tag_segments) {
            found = 1;
            fireteam_log("bots: elites stand %.2f wu in Megalo games (tag table sim+%llx, segments sim+%llx)",
                         BOT_ELITE_HEIGHT, (unsigned long long)((unsigned char *)tag_table - sim),
                         (unsigned long long)((unsigned char *)tag_segments - sim));
        }
    }
    if (found == 1 && install_main_tick(sim)) InterlockedExchange(&elite_capsule_armed, 1);
}

static unsigned char *tag_address(unsigned enc) {
    unsigned long long base = enc == 0xFFFFFFFFu ? 0 : tag_segments[enc >> 28];
    return base ? (unsigned char *)(uintptr_t)(base + (unsigned long long)enc * 4) : NULL;
}

/* Tag paths as the engine spells them, either slash, any case. */
static int same_tag_path(const char *a, const char *b) {
    for (;; a++, b++) {
        char x = *a == '/' ? '\\' : (char)tolower((unsigned char)*a);
        char y = *b == '/' ? '\\' : (char)tolower((unsigned char)*b);
        if (x != y) return 0;
        if (!x) return 1;
    }
}

/* elite_ai's root, its standing pill and its slot and salt (`tag`), or NULL
   when the tag is not loaded or does not read as expected. The table is a
   data array: element size at +0x20, magic at +0x28, maximum at +0x2c, high
   water at +0x44, entries at +0x50 and a bitset of the ones in use at +0x58;
   an entry (0x30 bytes) has the salt at +0, the group at +4, the path at
   +0x10 and the root block {count, encoded offset, definition} at +0x18. */
static unsigned char *elite_standing_pill(unsigned char **root_out, unsigned *tag) {
    unsigned char *table = *tag_table;
    if (!table || *(unsigned *)(table + 0x20) != 0x30 || *(unsigned *)(table + 0x28) != 0x64407440) return NULL;
    int maximum = *(int *)(table + 0x2c), high = *(int *)(table + 0x44);
    unsigned char *entries = *(unsigned char **)(table + 0x50), *used = *(unsigned char **)(table + 0x58);
    if (maximum > 0x10000 || high < 0 || high > maximum || !entries || !used) return NULL;
    for (int i = 0; i < high; i++) {
        unsigned char *e = entries + (size_t)i * 0x30;
        /* The group's four bytes read 'bipd' as a little-endian word. */
        if (!(used[i >> 3] >> (i & 7) & 1) || *(unsigned *)(e + 4) != 0x62697064u) continue;
        const char *path = *(const char **)(e + 0x10);
        if (!path || !same_tag_path(path, ELITE_BIPED)) continue;
        unsigned char *root = *(unsigned *)(e + 0x18) == 1 ? tag_address(*(unsigned *)(e + 0x1c)) : NULL;
        if (!root) return NULL;
        float radius = *(float *)(root + BIPED_RADIUS);
        unsigned *pills = (unsigned *)(root + BIPED_PILLS);
        unsigned char *pill = pills[0] == 2 ? tag_address(pills[1]) : NULL;
        if (!pill || pill[PILL_TYPE] != HK_CAPSULE || fabsf(*(float *)(pill + PILL_RADIUS) - radius) > 0.001f ||
            fabsf(*(float *)(pill + PILL_BOTTOM_Z) - radius) > 0.001f)
            return NULL;
        *root_out = root;
        *tag = (unsigned)*(unsigned short *)e << 16 | (unsigned)i;
        return pill;
    }
    return NULL;
}

/* The host's SPRINT setting (docs/host_game_settings.md, "Sprint").

   Sprint is not a variant field. It is an equipment tag (one whose `sprint`
   block has an element) that the globals tag hands every player: each
   player representation names an intrinsic primary and secondary equipment,
   and a biped is given those two as it spawns. A representation with no
   reference there spawns with none, which is how the game's own other
   representations are. So SPRINT OFF takes the reference out of the loaded
   globals tag for the match, on every machine (MJOLNIRLevelLoader calls
   mjolnir_sprint_off or mjolnir_sprint_on as each stages its variant from
   the same settings line), and a player then has no sprint to start: no
   speed, no animation, nothing on the key. The variant's "ability usage"
   trait was the first thing tried, and it stops sprint, but with it every
   carried overshield and active camouflage.

   Which reference is sprint is read from the tags: either slot of any
   representation whose equipment has a sprint block, by no path or name.
   A resident reference keeps its group at +0 and holds the tag's handle
   (salt << 16 | slot) at +12, -1 for none. Nothing is written unless the
   globals root, the block and the equipment all read as expected, and only
   a handle this code took out is put back. The tag is found afresh on each
   pass, as the elite's is: a level load builds it again. */
#define GLOBALS_PLAYER_REPRESENTATIONS 184
#define PLAYER_REPRESENTATION_SIZE 128
#define PLAYER_REPRESENTATION_INTRINSIC 56
#define EQUIPMENT_SPRINT_BLOCK 884
#define SPRINT_SLOTS 16
static unsigned char *sprint_globals_root;
static unsigned sprint_globals_tag;
static struct {
    unsigned *handle;
    unsigned was;
} sprint_cleared[SPRINT_SLOTS];

static unsigned char *tag_entries(int *high) {
    unsigned char *table = tag_table ? *tag_table : NULL;
    if (!table || *(unsigned *)(table + 0x20) != 0x30 || *(unsigned *)(table + 0x28) != 0x64407440) return NULL;
    int maximum = *(int *)(table + 0x2c);
    *high = *(int *)(table + 0x44);
    unsigned char *entries = *(unsigned char **)(table + 0x50);
    if (maximum > 0x10000 || *high < 0 || *high > maximum || !entries || !*(unsigned char **)(table + 0x58)) return NULL;
    return entries;
}

/* Whether `handle` names a loaded equipment tag with a sprint block. */
static int tag_is_sprint_equipment(unsigned char *entries, int high, unsigned handle) {
    int slot = (int)(handle & 0xFFFF);
    if (handle == 0xFFFFFFFFu || slot >= high) return 0;
    unsigned char *e = entries + (size_t)slot * 0x30;
    /* 'eqip', as the elite's 'bipd' reads. */
    if (*(unsigned short *)e != handle >> 16 || *(unsigned *)(e + 4) != 0x65716970u) return 0;
    unsigned char *root = *(unsigned *)(e + 0x18) == 1 ? tag_address(*(unsigned *)(e + 0x1c)) : NULL;
    return root && *(unsigned *)(root + EQUIPMENT_SPRINT_BLOCK) == 1;
}

static void sprint_tick(void) {
    unsigned char *g = sim_game_globals();
    int off = sprint_off_wanted && g && g[1] && g[0x10] == 3, high = 0;
    if (!off && !sprint_cleared_count) return;
    unsigned char *entries = tag_entries(&high), *used = entries ? *(unsigned char **)(*tag_table + 0x58) : NULL;
    unsigned char *root = NULL;
    unsigned tag = 0;
    for (int i = 0; entries && i < high; i++) {
        unsigned char *e = entries + (size_t)i * 0x30;
        if (!(used[i >> 3] >> (i & 7) & 1) || *(unsigned *)(e + 4) != 0x6D617467u) continue; /* 'matg' */
        root = *(unsigned *)(e + 0x18) == 1 ? tag_address(*(unsigned *)(e + 0x1c)) : NULL;
        tag = (unsigned)*(unsigned short *)e << 16 | (unsigned)i;
        break;
    }
    /* What was taken out went with its level; the load names sprint again. */
    if (sprint_cleared_count && (root != sprint_globals_root || tag != sprint_globals_tag)) sprint_cleared_count = 0;
    if (!root) return;
    if (!off) {
        for (int i = 0; i < sprint_cleared_count; i++)
            if (*sprint_cleared[i].handle == 0xFFFFFFFFu) *sprint_cleared[i].handle = sprint_cleared[i].was;
        if (sprint_cleared_count) fireteam_log("sprint: back in the globals tag (%d reference(s))", sprint_cleared_count);
        sprint_cleared_count = 0;
        return;
    }
    if (sprint_cleared_count) return;
    unsigned *block = (unsigned *)(root + GLOBALS_PLAYER_REPRESENTATIONS);
    unsigned char *reps = block[0] >= 1 && block[0] <= 8 ? tag_address(block[1]) : NULL;
    if (!reps) return;
    for (unsigned r = 0; r < block[0]; r++) {
        for (int slot = 0; slot < 2; slot++) {
            unsigned *ref = (unsigned *)(reps + (size_t)r * PLAYER_REPRESENTATION_SIZE + PLAYER_REPRESENTATION_INTRINSIC + slot * 16);
            if (ref[0] != 0x65716970u || !tag_is_sprint_equipment(entries, high, ref[3])) continue;
            if (sprint_cleared_count == SPRINT_SLOTS) break;
            sprint_cleared[sprint_cleared_count].handle = &ref[3];
            sprint_cleared[sprint_cleared_count++].was = ref[3];
            ref[3] = 0xFFFFFFFFu;
        }
    }
    if (sprint_cleared_count) {
        sprint_globals_root = root;
        sprint_globals_tag = tag;
        fireteam_log("sprint: off for this match (%d intrinsic equipment reference(s) out of the globals tag)",
                     sprint_cleared_count);
    } else if (!sprint_nothing_to_clear) {
        sprint_nothing_to_clear = 1;
        fireteam_log("sprint: the globals tag names no sprint equipment (%u player representation(s)); nothing to turn off",
                     block[0]);
    }
}

static int sprint_arm(void) {
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    if (!tag_table) tag_table = (unsigned char **)module_global(SCAN_TAG_TABLE_STORE, "tag table's store");
    if (!tag_segments) tag_segments = (unsigned long long *)module_global(SCAN_SEGMENT_DECODE, "segment decode");
    return tag_table && tag_segments && install_main_tick(sim);
}

/* MJOLNIRLevelLoader, as it stages a match whose settings say `sprint=0`. */
__declspec(dllexport) int mjolnir_sprint_off(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    if (!sprint_arm()) {
        fireteam_log("sprint: the host turned sprint off, but this build's tags cannot be reached; sprint stays");
        return 0;
    }
    sprint_nothing_to_clear = 0;
    if (!InterlockedExchange(&sprint_off_wanted, 1)) fireteam_log("sprint: the host's settings turn it off");
    return 0;
}

/* And for every other match: what was taken out goes back at the next tick
   (a level load has usually replaced it already). */
__declspec(dllexport) int mjolnir_sprint_on(void *L) {
    (void)L;
    if (InterlockedExchange(&sprint_off_wanted, 0)) {
        if (!dir[0]) find_dir();
        fireteam_log("sprint: the host's settings leave it on");
    }
    return 0;
}

/* On the simulation thread, every 30 ticks once armed: in a Megalo game the
   standing capsule's top goes from height − radius to 0.70 − radius; in any
   other game the value written here goes back. */
static void elite_capsule_tick(void) {
    unsigned char *g = sim_game_globals();
    int on = elite_capsule_armed && g && g[1] && g[0x10] == 3;
    if (!on && !elite_capsule_at) return;
    unsigned char *root = NULL;
    unsigned tag = 0;
    unsigned char *pill = elite_standing_pill(&root, &tag);
    /* The one lowered went with its level; the load builds the next. */
    if (elite_capsule_at && (pill != elite_capsule_at || tag != elite_capsule_tag)) elite_capsule_at = NULL;
    if (!pill) return;
    float height = *(float *)(root + BIPED_HEIGHT_STANDING), radius = *(float *)(root + BIPED_RADIUS);
    float *top = (float *)(pill + PILL_TOP_Z), built = height - radius, lower = BOT_ELITE_HEIGHT - radius;
    if (on) {
        if (height > BOT_ELITE_HEIGHT && fabsf(*top - built) < 0.001f) {
            *top = lower;
            fireteam_log("bots: elites stand %.2f wu (standing capsule top z %.2f, was %.2f)", BOT_ELITE_HEIGHT,
                         lower, built);
        }
        if (fabsf(*top - lower) < 0.001f) {
            elite_capsule_at = pill;
            elite_capsule_tag = tag;
        }
    } else if (elite_capsule_at) {
        if (fabsf(*top - lower) < 0.001f) {
            *top = built;
            fireteam_log("bots: elites stand %.2f wu again", height);
        }
        elite_capsule_at = NULL;
    }
}

/* A hardware write watch on the simulation thread's game globals, for
   finding what writes a field (native\watch_write.txt: "<hex offset from G>
   [length 1|2|4|8]"). Debug register 0 of the simulation thread (recorded by
   the main-tick hook) is pointed at G+offset from a helper thread (a thread
   cannot set its own); a vectored exception handler logs each write: the
   instruction after it and the simulation return addresses found on the
   stack. Diagnostics only (2026-10-03: what ends a match when a joiner
   leaves). */
static unsigned char *watch_address;
static volatile LONG watch_hits;

static LONG CALLBACK watch_handler(EXCEPTION_POINTERS *info) {
    if (info->ExceptionRecord->ExceptionCode != EXCEPTION_SINGLE_STEP || !(info->ContextRecord->Dr6 & 1))
        return EXCEPTION_CONTINUE_SEARCH;
    info->ContextRecord->Dr6 = 0;
    if (InterlockedIncrement(&watch_hits) > 24) return EXCEPTION_CONTINUE_EXECUTION;
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    unsigned char *rip = (unsigned char *)info->ContextRecord->Rip;
    char line[400];
    size_t at = 0;
    __try {
        unsigned long long *sp = (unsigned long long *)info->ContextRecord->Rsp;
        for (int i = 0, found = 0; i < 512 && found < 14 && at + 16 < sizeof line; i++) {
            unsigned char *v = (unsigned char *)sp[i];
            if (sim && v > sim && v < sim + 0x3000000) {
                at += (size_t)snprintf(line + at, sizeof line - at, " s%llx", (unsigned long long)(v - sim));
                found++;
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    line[at] = 0;
    unsigned value = 0;
    __try {
        value = watch_address[0];
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    fireteam_log("watch: write to %p (now %02x) at s%llx; stack%s", (void *)watch_address, value,
                 sim && rip > sim ? (unsigned long long)(rip - sim) : 0ull, line);
    return EXCEPTION_CONTINUE_EXECUTION;
}

static DWORD WINAPI watch_arm_thread(void *param) {
    unsigned length = (unsigned)(uintptr_t)param;
    HANDLE thread = OpenThread(THREAD_GET_CONTEXT | THREAD_SET_CONTEXT | THREAD_SUSPEND_RESUME, FALSE, sim_thread_id);
    if (!thread) {
        fireteam_log("watch: cannot open the simulation thread (%lu)", GetLastError());
        return 0;
    }
    SuspendThread(thread);
    CONTEXT context;
    memset(&context, 0, sizeof context);
    context.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    BOOL ok = GetThreadContext(thread, &context);
    if (ok) {
        unsigned len_bits = length == 8 ? 2 : length == 4 ? 3 : length == 2 ? 1 : 0;
        context.Dr0 = (DWORD64)(uintptr_t)watch_address;
        context.Dr7 = (context.Dr7 & ~(0xfull << 16) & ~3ull) | 1ull | (1ull << 16) | ((DWORD64)len_bits << 18);
        ok = SetThreadContext(thread, &context);
    }
    ResumeThread(thread);
    CloseHandle(thread);
    fireteam_log("watch: %s %u byte(s) at %p on the simulation thread %lu", ok ? "watching" : "could not watch", length,
                 (void *)watch_address, sim_thread_id);
    return 0;
}

__declspec(dllexport) int mjolnir_sim_watch_write(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim || !install_main_tick(sim)) return 0;
    if (!sim_thread_id || !watch_globals) {
        fireteam_log("watch: no simulation tick seen yet with a game");
        return 0;
    }
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%swatch_write.txt", dir);
    FILE *f = fopen(path, "r");
    unsigned long long offset = 0x1da;
    unsigned length = 1;
    if (f) {
        if (fscanf(f, "%llx %u", &offset, &length) < 1) offset = 0x1da;
        fclose(f);
    }
    static PVOID handler;
    if (!handler) handler = AddVectoredExceptionHandler(1, watch_handler);
    watch_address = watch_globals + offset;
    InterlockedExchange(&watch_hits, 0);
    HANDLE t = CreateThread(NULL, 0, watch_arm_thread, (void *)(uintptr_t)length, 0, NULL);
    if (t) CloseHandle(t);
    return 0;
}

/* The host menu's END GAME: end the running match the way a score limit does,
   through the game engine's round end (sim 0x2afa70: winner, end the game,
   reason) on the simulation thread, so the engine finishes it (game over
   0x2b0400, game_over incidents) and MJOLNIRHud's results and the post-game
   vote follow as after any match. Reason 4 is the game type's own end. Host
   only, while a game runs in the in-game life cycle. */
typedef void(__fastcall *round_end_t)(unsigned winner, char end_game, unsigned reason);
static round_end_t round_end;
static const unsigned char ROUND_END[] = {0x44, 0x89, 0x44, 0x24, 0x18, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41,
                                          0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x48,
                                          0x41, 0x8B, 0xF0, 0x8B, 0xD9};
static const unsigned char ROUND_END_CU5[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x44, 0x89, 0x44, 0x24, 0x18,
                                              0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
                                              0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x40, 0x41, 0x8B, 0xF0};

static void end_game_tick(void) {
    unsigned char *g = sim_game_globals();
    int hosting = 0;
    size_t s_stride = sim_session_stride(), s_life = sim_session_life_off();
    for (int si = 0; si < 2 && sim_sessions; si++)
        if (*(int *)(*sim_sessions + si * s_stride + s_life) == 6) hosting = 1;
    if (!g || !g[1] || g[sim_g_end_flag_off()] || !life_cycle || life_cycle[0] != 3 || !hosting) {
        fireteam_log("game: end game refused (no running match hosted here)");
        return;
    }
    round_end(0xffffffff, 1, 4);
    fireteam_log("game: the host ended the match");
}

__declspec(dllexport) int mjolnir_sim_end_game(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits = 0;
    /* With the match-end log hook in (hook_game_end), the function's first
       bytes are a jump: go through the hook, which calls the original. */
    if (!round_end && game_end_trampoline) round_end = (round_end_t)(void *)hook_game_end;
    if (!round_end) {
        int cu5 = is_cu5_sim();
        round_end = (round_end_t)find_in_module(sim, cu5 ? ROUND_END_CU5 : ROUND_END, NULL,
                                                cu5 ? sizeof ROUND_END_CU5 : sizeof ROUND_END, 1, &hits);
        if (!round_end) {
            fireteam_log("game: round end matched %d times", hits);
            return 0;
        }
    }
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
    }
    find_sim_sessions();
    if (!install_main_tick(sim)) return 0;
    InterlockedExchange(&end_game_request, 1);
    return 0;
}

__declspec(dllexport) int mjolnir_sim_jip_start(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    int hits;
    /* The in-game handler (life_cycle) is left as after a client's own
       build once the game is queued; without it the handler rebuilds, fails
       and makes this peer host. */
    if (!life_cycle) {
        unsigned char *at = scan_get(SCAN_LIFE_CYCLE, &hits);
        if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
        else fireteam_log("game: life-cycle manager not found (%d matches)", hits);
    }
    if (!build_game_from_session) {
        int cu5 = is_cu5_sim();
        unsigned char *build = find_in_module(sim, cu5 ? BUILD_GAME_CU5 : BUILD_GAME, NULL,
                                              cu5 ? sizeof BUILD_GAME_CU5 : sizeof BUILD_GAME, 1, &hits);
        if (!build) {
            fireteam_log("game: build-game code matched %d times", hits);
            return 0;
        }
        build_game_from_session = (build_game_t)build;
    }
    if (!install_main_tick(sim)) return 0;
    find_sim_sessions();
    size_t s_stride = sim_session_stride();
    __try {
        for (int si = 0; si < 2 && sim_sessions; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            if (!mask) continue;
            for (int i = 0; i < 17; i++)
                if ((mask & (1u << i)) && *(unsigned *)(s + i * 0x128 + 0x174) == 1) {
                    fireteam_log("game: session %d (%p) is ours as peer %d; building its game on the next tick", si,
                                 (void *)s, i);
                    jip_start_session = s;
                    return 0;
                }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    fireteam_log("game: no joined session to build a game from");
    return 0;
}

__declspec(dllexport) int mjolnir_sim_jip_start(void *L);
__declspec(dllexport) int mjolnir_sim_fade_in(void *L);

/* The simulation session this machine joined: the one whose own peer entry
   is flagged joining (+0x174 == 1). */
static unsigned char *joined_session(void) {
    find_sim_sessions();
    size_t s_stride = sim_session_stride(), s_own = sim_session_own_off();
    __try {
        for (int si = 0; si < 2 && sim_sessions; si++) {
            unsigned char *s = *sim_sessions + si * s_stride;
            unsigned mask = *(unsigned *)(s + 0x5c);
            int own = *(int *)(s + s_own);
            if (mask && own >= 0 && own < 17 && (mask & (1u << own)) && *(unsigned *)(s + own * 0x128 + 0x174) == 1)
                return s;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    return NULL;
}

static void watch_loading(void) {
    static int last_mode = -1, last_state = -1, last_flags = -1;
    static void *last_experience = (void *)1;
    static DWORD state_since;
    static int mode_pushed, flags_pushed;
    if (!watch_until || (long)(GetTickCount() - watch_until) > 0) return;
    int mode = -1, state = -1, flags = -1;
    void *experience = NULL;
    __try {
        if (watch_manager) {
            mode = watch_manager[0xd8];
            state = watch_manager[0xd9];
        }
        if (watch_experience) {
            flags = watch_experience[0x118];
            experience = *(void **)(watch_experience + 0xa8);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        watch_until = 0;
        fireteam_log("world: loading watch stopped (unreadable)");
        return;
    }
    DWORD now = GetTickCount();
    if (state != last_state || mode != last_mode) state_since = now;
    if (mode != last_mode || state != last_state || flags != last_flags || experience != last_experience) {
        last_mode = mode;
        last_state = state;
        last_flags = flags;
        last_experience = experience;
        fireteam_log("world: loading manager mode %d state %d, experience %p flags %02x", mode, state, experience,
                     flags);
    }
    static char last_session[600];
    char session[600];
    sim_session_line(session, sizeof session);
    if (strcmp(session, last_session) != 0) {
        snprintf(last_session, sizeof last_session, "%s", session);
        fireteam_log("world: simulation session %s", session);
    }
    if (state == 0 && mode == 2) adopt_host_peer_properties();
    /* The host puts a joiner's players in its running game and republishes
       the session's players parameter (inject_players); once that lists this
       machine, build this side's game from the session, once per join. */
    static DWORD built_for;
    if (state == 0 && mode == 2 && built_for != watch_until) {
        unsigned char *joined = joined_session();
        size_t pp = sim_session_players_present_off(), ph = sim_session_players_hdr_off(), s_own = sim_session_own_off();
        __try {
            if (joined && joined[pp] &&
                (*(unsigned *)(joined + ph) & (1u << *(int *)(joined + s_own)))) {
                built_for = watch_until;
                if (!life_cycle) {
                    int hits;
                    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
                    unsigned char *at = sim ? scan_get(SCAN_LIFE_CYCLE, &hits) : NULL;
                    if (at) life_cycle = at + 4 + 7 + *(int *)(at + 6);
                }
                unsigned char *handler = life_cycle ? *(unsigned char **)(life_cycle + 8 + 8 * 3) : NULL;
                if (handler && life_cycle[0] == 3 && !(handler[0x48] & 1) && *(long long *)(handler + 0x58) != -1) {
                    fireteam_log("world: the host has put this machine in its game, and ours already runs it");
                } else {
                    fireteam_log("world: the host has put this machine in its game; building ours");
                    mjolnir_sim_jip_start(NULL);
                }
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    if (state == 1 && mode == 1 && now - state_since > NUDGE_MS && !mode_pushed) {
        mode_pushed = 1;
        if (!loading_manager_set_mode2) loading_manager_set_mode2 = find_set_mode2();
        if (loading_manager_set_mode2) {
            fireteam_log("world: loading manager waited %lu ms in mode 1; setting mode 2", (unsigned long)(now - state_since));
            loading_manager_set_mode2(watch_manager);
        } else {
            fireteam_log("world: loading manager's set-mode-2 not found");
        }
    }
    if (state == 4 && flags >= 0 && (flags & 7) != 7 && now - state_since > NUDGE_MS && !flags_pushed) {
        flags_pushed = 1;
        fireteam_log("world: loading manager waited %lu ms for the experience; setting its three bits",
                     (unsigned long)(now - state_since));
        __try {
            watch_experience[0x118] = (unsigned char)((flags | 7) & ~0x10);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("world: experience flags unwritable");
        }
    }
}

static int inject_prepare(void);
static unsigned char *joined_session(void);

static void sound_trace_arm(void);

__declspec(dllexport) int mjolnir_jip_tick(void *L) {
    (void)L;
    /* Every game needs the main tick, not only one where a lift, kill floor,
       bot or public lobby happened to install it: the Forge door exports
       refuse any caller but the thread it records, and with it never run
       every Forge save and edit was refused. games.lua calls this each
       second from startup, so it is in place before the first match. */
    static int main_tick_failed, set_up;
    static LONG inject_failed_world = -1;
    scans_start();
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    /* The code searches are the worker's (scans_worker). Until it has
       published them all this waits for a later second rather than search
       here: the first pass took 121 ms at the main menu (2026-11-09). Only
       the patches are made here, in well under a millisecond. */
    if (sim && scans_ready_all()) {
        LONGLONG started = qpc_now();
        if (!main_tick_failed && !install_main_tick(sim)) main_tick_failed = 1;
        sound_trace_arm();
        teams_balance_once();
        static int close_watch_tried;
        if (!close_watch_tried) {
            close_watch_tried = 1;
            close_watch_install();
        }
        /* Until it is on: the session's table is made at startup, so this
           is normally the first try. */
        if (!teams_real_props) teams_install();
        if (!set_up) {
            set_up = 1;
            fireteam_log("setup: the main tick, sound and teams hooks took %.2f ms on the game thread", qpc_ms(started));
        }
        /* At most once a world: a failure (a game update that moved the
           functions) used to ask again every second. If the world hook is
           not in either, nothing moves world_epoch and it is never asked
           again until the next launch. */
        if (keep_lobby && join_in_progress && !jip_host_auto && inject_failed_world != world_epoch) {
            if (inject_prepare()) {
                InterlockedExchange(&jip_host_auto, 1);
                fireteam_log("inject: armed: a peer that joins the running game gets its players put in");
            } else {
                inject_failed_world = world_epoch;
                fireteam_log("inject: cannot arm (functions or main tick not found); asking again in the next world");
            }
        }
    }
    watch_loading();
    void *ws = held_world_settings;
    if (!ws) return 0;
    struct blam_game g = blam_game_now();
    static struct blam_game last;
    if (memcmp(&g, &last, sizeof g) != 0) {
        log_blam_game("world: Blam game parts now", &g);
        last = g;
    }
    DWORD waited = GetTickCount() - held_since;
    /* The joiner never travelled, so replay the travel's notification for the
       map it is in, once games.lua has said which map that is. */
    static void *replayed;
    if (!blam_game_running(&g) && waited > JIP_NUDGE_MS && replayed != ws) {
        char map[260] = "", manager_line[64] = "", experience_line[64] = "";
        FILE *f = open_request("jip_map.txt");
        if (f) {
            if (!fgets(map, sizeof map, f)) map[0] = 0;
            if (!fgets(manager_line, sizeof manager_line, f)) manager_line[0] = 0;
            if (!fgets(experience_line, sizeof experience_line, f)) experience_line[0] = 0;
            fclose(f);
        }
        map[strcspn(map, "\r\n")] = 0;
        unsigned long long manager = _strtoui64(manager_line, NULL, 16);
        watch_manager = (unsigned char *)(uintptr_t)manager;
        watch_experience = (unsigned char *)(uintptr_t)_strtoui64(experience_line, NULL, 16);
        unsigned char *world = actor_get_world ? actor_get_world(ws) : NULL;
        void *gi = world && game_instance_offset ? *(void **)(world + game_instance_offset) : NULL;
        if (map[0] && gi && notify_pre_client_travel) {
            replayed = ws;
            wchar_t wide[260];
            int n = 0;
            for (; map[n] && n < 259; n++) wide[n] = (unsigned char)map[n];
            wide[n] = 0;
            struct fstring url = {wide, n + 1, n + 1};
            fireteam_log("world: no Blam game %lu ms in; replaying NotifyPreClientTravel \"%s\" (relative, seamless)",
                         (unsigned long)waited, map);
            notify_pre_client_travel(gi, &url, 2, 1);
            /* Its map has long loaded: run the loading manager's map-loaded
               step the Blam start just registered for. */
            if (!loading_manager_map_loaded) fireteam_log("world: map-loaded callback: %s", find_map_loaded());
            void **mgr = (void **)(uintptr_t)manager;
            if (mgr && loading_manager_map_loaded && in_image(*mgr)) {
                fireteam_log("world: running the loading manager's map-loaded step (%p)", (void *)mgr);
                loading_manager_map_loaded(mgr);
            } else {
                fireteam_log("world: no loading manager to run the map-loaded step on (%p)", (void *)mgr);
            }
        } else if (waited > JIP_NUDGE_MS + 10000 && replayed != ws) {
            replayed = ws;
            fireteam_log("world: cannot replay the travel (map \"%s\", game instance %p)", map, gi);
        }
    }
    if (!blam_game_running(&g) && waited < JIP_HOLD_MS) return 0;
    if (InterlockedCompareExchangePointer(&held_world_settings, NULL, ws) != ws) return 0;
    held_flag(0);
    watch_until = GetTickCount() + WATCH_MS;
    fireteam_log("world: begin play released after %lu ms (%s)", (unsigned long)waited,
                 blam_game_running(&g) ? "the Blam game runs" : "no Blam game, gave up waiting");
    real_notify_begin_play(ws);
    return 0;
}

/* Logs the Blam game's parts now (a diagnostic; game thread only). */
__declspec(dllexport) int mjolnir_blam_state(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    const char *why = NULL;
    if (!module_get && !find_pawn_begin_play(&why)) {
        fireteam_log("blam: %s", why);
        return 0;
    }
    struct blam_game g = blam_game_now();
    log_blam_game("blam: now", &g);
    char session[600];
    sim_session_line(session, sizeof session);
    fireteam_log("blam: simulation session %s", session);
    return 0;
}

/* --- The Blam shell's command queue ---------------------------------------- */

/* The simulation DLL's one export, CreateBlamEngineShell, builds the shell the
   exe drives the Blam engine through. Its second interface (shell +0x140,
   vtable 0x7b0610 in the DLL on CU4) queues commands for the network tick
   (slot 0, sim 0xe670): slot +0x08 queues type 0 (sim 0xe140: (iface,
   subtype, data), data only for subtype 0xb), slot +0x10 builds object
   commands (sim 0xe2a0), slot +0x20 queues type 3 (sim 0xe510). Command 0/0
   resets the session flow to state 1 and pulls the target session from the
   exe (sim 0xf4b0); the flow then queues the simulation's join (sim
   0x4f14e0), which sends join-request. A joiner into a match under way never
   sent one (2026-10-03): these hooks log every command the exe queues, with
   the exe frames that queued it, and mjolnir_sim_command queues one by hand. */

static void log_shell_command(const char *what, void *iface, char subtype) {
    shell_iface = iface;
    static char last_what[16];
    static int last_subtype = -1000;
    static DWORD last_at;
    DWORD now = GetTickCount();
    if (strcmp(last_what, what) == 0 && last_subtype == subtype && now - last_at < 2000) return;
    snprintf(last_what, sizeof last_what, "%s", what);
    last_subtype = subtype;
    last_at = now;
    char line[CALLER_STACK];
    caller_stack(line);
    fireteam_log("shell: %s %d from%s", what, subtype, line);
}

static void __fastcall hook_shell_command0(void *iface, char subtype, void *data) {
    log_shell_command("command 0", iface, subtype);
    real_shell_command0(iface, subtype, data);
}

static void __fastcall hook_shell_object_command(void *iface, char subtype, void *data) {
    log_shell_command("object", iface, subtype);
    real_shell_object_command(iface, subtype, data);
}

static void __fastcall hook_shell_command3(void *iface, char subtype, void *data) {
    log_shell_command("command 3", iface, subtype);
    real_shell_command3(iface, subtype, data);
}

/* `fn` holds "mov byte [rax+10h], type" within its first 0x200 bytes. */
static int queues_type(const unsigned char *fn, unsigned char type) {
    const unsigned char want[] = {0xC6, 0x40, 0x10, type};
    for (int i = 0; i < 0x200; i++)
        if (memcmp(fn + i, want, sizeof want) == 0) return 1;
    return 0;
}

static const char *hook_shell_commands(void) {
    if (real_shell_command0) return "already hooked";
    HMODULE sim = GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return "the simulation DLL is not loaded";
    unsigned char *create = (unsigned char *)GetProcAddress(sim, "CreateBlamEngineShell");
    if (!create) return "CreateBlamEngineShell not exported";
    /* lea rax, [vtable] ... mov [rbx+140h], rax */
    static const unsigned char STORE[] = {0x48, 0x89, 0x83, 0x40, 0x01, 0x00, 0x00};
    unsigned char *store = NULL, *lea = NULL;
    for (int i = 0; i < 0x180 && !store; i++)
        if (memcmp(create + i, STORE, sizeof STORE) == 0) store = create + i;
    for (unsigned char *q = store ? store - 3 : NULL; q && q > create && !lea; q--)
        if (q[0] == 0x48 && q[1] == 0x8D && q[2] == 0x05) lea = q;
    if (!lea) return "shell interface not found, left alone";
    void **vtable = (void **)(lea + 7 + *(int *)(lea + 3));
    unsigned char *cmd0 = (unsigned char *)vtable[1], *obj = (unsigned char *)vtable[2],
                  *cmd3 = (unsigned char *)vtable[4];
    if (!queues_type(cmd0, 0) || !queues_type(cmd3, 3)) return "shell command methods differ, left alone";
    DWORD old;
    if (!VirtualProtect(vtable, 5 * sizeof *vtable, PAGE_READWRITE, &old)) return "VirtualProtect failed";
    real_shell_command0 = (shell_command_t)cmd0;
    real_shell_object_command = (shell_command_t)obj;
    real_shell_command3 = (shell_command_t)cmd3;
    vtable[1] = (void *)hook_shell_command0;
    vtable[2] = (void *)hook_shell_object_command;
    vtable[4] = (void *)hook_shell_command3;
    VirtualProtect(vtable, 5 * sizeof *vtable, old, &old);
    return "hooked";
}

/* native\sim_command.txt: "0 <subtype>" queues that type-0 command on the
   shell (never 11, which carries data). A test lever for a joiner's
   simulation that never starts its join. */
__declspec(dllexport) int mjolnir_sim_command(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    FILE *f = open_request("sim_command.txt");
    int type = -1, subtype = -1;
    if (f) {
        if (fscanf(f, "%d %d", &type, &subtype) != 2) type = -1;
        fclose(f);
    }
    void *iface = shell_iface;
    if (type != 0 || subtype < 0 || subtype > 16 || subtype == 11 || !iface || !real_shell_command0) {
        fireteam_log("shell: no command queued (type %d subtype %d, shell %p)", type, subtype, iface);
        return 0;
    }
    fireteam_log("shell: queueing command 0 %d by hand", subtype);
    real_shell_command0(iface, (char)subtype, NULL);
    return 0;
}

/* Who wants the solo-start branch patched (stay_online_alone): a joiner
   going into a public game (stay_online.txt), a public host (keep_lobby) or
   any host of our multiplayer matches (host_online.txt). */
static volatile LONG stay_online_value;
static volatile LONG host_online;

static const char *online_alone(void) {
    return stay_online_alone(stay_online_value || keep_lobby || host_online);
}

/* native\stay_online.txt: "1" before joining a public game from FIND GAMES
   (games.lua), "2" when that game is in a match. A joiner landing in a
   session that is already running took the same one-member branch and left
   within a second; it gets the branch patch
   alone, without keep_lobby's refusals (a refused leave on a normal quit
   retries without pause). */
__declspec(dllexport) int mjolnir_stay_online(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    FILE *f = open_request("stay_online.txt");
    int value = 0;
    if (f) {
        if (fscanf(f, "%d", &value) != 1) value = 0;
        fclose(f);
    }
    InterlockedExchange(&stay_online_value, value ? 1 : 0);
    fireteam_log("session: alone, stay online: %s", online_alone());
    /* 2: the game joined is in a match; its world's begin play waits for the
       Blam game. 1: a lobby join, whose host's menu world never has one. */
    InterlockedExchange(&jip_armed, value ? 1 : 0);
    if (value) fireteam_log("world: a match world that begins before its Blam game will wait for it");
    return 0;
}

/* native\host_online.txt: "1" once this game hosts one of our multiplayer
   matches (games.lua, at each start). A host alone then stays online, public
   or private, so its lobby and connection string outlive the start: the
   game can be made public later, in the lobby or mid-match. As shipped, a
   private match started alone left the lobby, and nothing short of SAVE AND
   EXIT or a restart made another (2026-11-07). */
__declspec(dllexport) int mjolnir_host_online(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    FILE *f = open_request("host_online.txt");
    int value = 0;
    if (f) {
        if (fscanf(f, "%d", &value) != 1) value = 0;
        fclose(f);
    }
    InterlockedExchange(&host_online, value ? 1 : 0);
    fireteam_log("session: a host alone, public or private: %s", online_alone());
    return 0;
}

/* Puts the current lobby's joining state where the host's choice now says,
   between the game's own updates: public unlocks its membership and sets the
   join flags (what hook_lobby_post_update keeps while public); private gives
   back the lock and flags the game itself last asked for, so a match made
   private mid-match is closed the way the game closes one. Only the owner's
   lobby, and only what is known. */
static void post_join_state(int open) {
    void *lobby = current_lobby;
    if (!lobby || !lobby_owned) return;
    LONG lock_was = game_lock, flags_was = game_flags;
    lobby_post_update_t post =
        real_lobby_post_update ? real_lobby_post_update : (lobby_post_update_t)playfab("PFLobbyPostUpdate");
    get_owner_t get_owner = (get_owner_t)playfab("PFLobbyGetOwner");
    const void *owner = NULL;
    long hr;
    if (!post || !get_owner) {
        fireteam_log("lobby: joining state not posted: PFLobbyPostUpdate or PFLobbyGetOwner not found");
        return;
    }
    if ((hr = get_owner(lobby, &owner)) < 0 || !owner) {
        fireteam_log("lobby: joining state not posted: no owner (0x%08lx)", (unsigned long)hr);
        return;
    }
    __declspec(align(8)) unsigned char update[LOBBY_UPDATE_SIZE] = {0};
    unsigned lock = open ? MEMBERSHIP_UNLOCKED : (unsigned)lock_was;
    if (open || lock_was >= 0) ((const unsigned **)update)[LOBBY_UPDATE_LOCK] = &lock;
    char flags_text[16];
    const char *key = "_flags", *value = flags_text;
    if (flags_was >= 0) {
        unsigned flags = open ? (unsigned)flags_was | SESSION_JOIN_FLAGS : (unsigned)flags_was;
        snprintf(flags_text, sizeof flags_text, "%u", flags);
        /* Lobby properties: count +56, keys +64, values +72. */
        *(unsigned *)(update + 56) = 1;
        *(const char *const **)(update + 64) = &key;
        *(const char *const **)(update + 72) = &value;
    } else {
        flags_text[0] = 0;
    }
    if (!((const unsigned **)update)[LOBBY_UPDATE_LOCK] && !flags_text[0]) return;
    hr = post(lobby, (void *)owner, update, NULL, NULL);
    fireteam_log("lobby: %s for %p: lock %s, _flags %s: 0x%08lx", open ? "opened to joins" : "closed to joins", lobby,
                 ((const unsigned **)update)[LOBBY_UPDATE_LOCK] ? (lock ? "locked" : "open") : "left",
                 flags_text[0] ? flags_text : "left", (unsigned long)hr);
}

/* native\keep_lobby.txt: "1" while the host's game is open to joins by
   connection string (games.lua): a public game, or a private one whose host
   made a join code. The game then cannot leave its lobby (a match started
   alone would); "0" otherwise. "Open" here is about joining, not about being
   listed: only a public game is in FIND GAMES.
   A second number, 1 in a match: making the game public opens its lobby at
   once, and making it private mid-match closes it again (post_join_state).
   Private in the menu changes nothing there: the game posts no update on the
   way back from a match, so its last ask is the match's lock, which would
   keep invited friends out of the fireteam. */
__declspec(dllexport) int mjolnir_keep_lobby(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    FILE *f = open_request("keep_lobby.txt");
    int value = 0, in_match = 0;
    if (f) {
        if (fscanf(f, "%d %d", &value, &in_match) < 1) value = 0;
        fclose(f);
    }
    LONG was = InterlockedExchange(&keep_lobby, value ? 1 : 0);
    f = open_request("join_in_progress.txt");
    /* Joins into a public match under way are on unless the file says 0. */
    int jip = 1;
    if (f) {
        if (fscanf(f, "%d", &jip) != 1) jip = 1;
        fclose(f);
    }
    InterlockedExchange(&join_in_progress, jip ? 1 : 0);
    if (!jip) fireteam_log("login: joins into a match under way are off (join_in_progress.txt)");
    fireteam_log("lobby: kept open to joins: %s; a host alone: %s", value ? "yes" : "no", online_alone());
    if (value) fireteam_log("PreLogin (joins into an open match under way): %s", hook_pre_login_slots());
    if (was != (value ? 1 : 0) && (value || in_match)) {
        __try {
            post_join_state(value != 0);
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            fireteam_log("lobby: joining state faulted (%08lx)", GetExceptionCode());
        }
    }
    return 0;
}

/* native\join_request.txt: "<connection string> [<host SteamID64 or XUID>]".
   The join goes out on the next online tick (Steam) or subsystem tick (the
   Xbox app); native\join_reply.txt says how it went. */
__declspec(dllexport) int mjolnir_join(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sjoin_reply.txt", dir);
    remove(path);
    const char *problem = NULL;
    struct join_request *req = (struct join_request *)calloc(1, sizeof *req);
    FILE *f = open_request("join_request.txt");
    if (!req) {
        problem = "out of memory";
    } else if (!real_online_tick && !real_gdk_tick) {
        problem = "the online tick is not hooked";
    } else if (!f) {
        problem = "no request";
    } else if (fscanf(f, "%4095s %llu", req->connect, &req->friend_id) < 1 || !req->connect[0]) {
        problem = "no connection string in the request";
    }
    if (f) fclose(f);
    if (problem) {
        char reply[96];
        snprintf(reply, sizeof reply, "error %s\n", problem);
        write_reply("join_reply.txt", reply, strlen(reply));
        free(req);
        return 0;
    }
    /* The join hook holds off CU5's anti-cheat kick only for this lobby. */
    snprintf(mjolnir_join_connect, sizeof mjolnir_join_connect, "%s", req->connect);
    fireteam_log("join: queued, %u characters", (unsigned)strlen(req->connect));
    /* A test copy joining another takes its own machine identity, so its
       simulation joins the host's (sim_join_enabled). */
    if (sim_join_enabled()) {
        InterlockedExchange(&test_joiner, 1);
        InterlockedExchange(&own_endpoint_count, 0);
        publish_own_endpoints();
        fireteam_log("identity: a test copy joining another: %s", own_machine_identity());
    }
    free(InterlockedExchangePointer((void *volatile *)&pending_join, req));
    return 0;
}

/* --- The hub ------------------------------------------------------------- */

#include <winhttp.h>
#pragma comment(lib, "winhttp.lib")
#include "looks_core.h"

#define HUB_DEFAULT L"https://mjolnircore.com/api/v1"

struct hub_call {
    char id[40];
    char method[8];
    char path[1024];
    char *body;
    size_t body_length;
    /* mjolnir_hub_upload: the body is this picture in the looks folder, sent
       as raw bytes. */
    char upload[LOOK_NAME_CAP];
    /* FILE calls: the body is saved as this file in the map covers folder. */
    char save[64];
    /* From mjolnir_hub_send: the reply goes to the mailbox, not a file. */
    int memory;
};

/* <ue4ss>\MJOLNIRMaps\_covers\, where hub screenshots are kept for the
   menus (this DLL is in <ue4ss>\Mods\MJOLNIRLobby\native\). */
static void covers_dir(char *out, size_t size) {
    if (!dir[0]) find_dir();
    snprintf(out, size, "%s..\\..\\..\\MJOLNIRMaps", dir);
    CreateDirectoryA(out, NULL);
    snprintf(out, size, "%s..\\..\\..\\MJOLNIRMaps\\_covers\\", dir);
    CreateDirectoryA(out, NULL);
}

/* <ue4ss>\MJOLNIRMaps\_looks\, where the game exports a picture of a look:
   the one folder mjolnir_look_render and mjolnir_hub_upload use. */
static void looks_dir(char *out, size_t size) {
    char raw[MAX_PATH];
    if (!dir[0]) find_dir();
    snprintf(raw, sizeof raw, "%s..\\..\\..\\MJOLNIRMaps", dir);
    CreateDirectoryA(raw, NULL);
    snprintf(raw, sizeof raw, "%s..\\..\\..\\MJOLNIRMaps\\_looks\\", dir);
    CreateDirectoryA(raw, NULL);
    DWORD n = GetFullPathNameA(raw, (DWORD)size, out, NULL);
    if (!n || n >= size) out[0] = 0;
}

/* The key the launcher paired, from its hub_auth.json, or "". */
static void launcher_key(char *key, size_t size) {
    key[0] = 0;
    char path[MAX_PATH];
    const char *appdata = getenv("APPDATA");
    if (!appdata) return;
    snprintf(path, sizeof path, "%s\\com.devnull9090.mjolnir-launcher\\hub_auth.json", appdata);
    FILE *f = fopen(path, "rb");
    if (!f) return;
    char text[8192];
    size_t n = fread(text, 1, sizeof text - 1, f);
    fclose(f);
    text[n] = 0;
    char *at = strstr(text, "\"key\"");
    if (!at || !(at = strchr(at + 5, '"'))) return;
    at++;
    size_t i = 0;
    while (at[i] && at[i] != '"' && i + 1 < size) {
        key[i] = at[i];
        i++;
    }
    key[i] = 0;
}

static void hub_reply(const struct hub_call *call, unsigned status, const char *body, size_t length) {
    char name[64], head[32];
    snprintf(name, sizeof name, "hub_reply_%s.txt", call->id);
    int h = snprintf(head, sizeof head, "%u\n", status);
    char *text = (char *)malloc((size_t)h + length);
    if (!text) return;
    memcpy(text, head, (size_t)h);
    memcpy(text + h, body, length);
    if (call->memory)
        mailbox_put(name, text, (size_t)h + length);
    else
        write_reply(name, text, (size_t)h + length);
    free(text);
}

static void hub_error(const struct hub_call *call, const char *what) {
    char body[160];
    int n = snprintf(body, sizeof body, "{\"error\":\"%s (%lu)\"}", what, GetLastError());
    hub_reply(call, 0, body, (size_t)n);
}

/* A refusal of our own, with no Windows error in it. */
static void hub_refuse(const struct hub_call *call, unsigned status, const char *why) {
    char body[200];
    int n = snprintf(body, sizeof body, "{\"error\":\"%s\"}", why);
    hub_reply(call, status, body, (size_t)n);
}

/* Sends a picture in pieces: WinHTTP's send timeout covers one write, so a
   slow line gets it per piece and not for the whole picture. Gives up
   HUB_UPLOAD_MS after the call `started`, the time to find and reach the hub
   included, so that with one last piece and the wait for an answer it still
   ends before Lua gives up (Games.upload): a picture reported as failed is
   not still on its way. */
#define HUB_UPLOAD_PIECE 65536u
#define HUB_UPLOAD_MS 75000u
static BOOL hub_send_pieces(HINTERNET request, const char *body, DWORD length, ULONGLONG started) {
    for (DWORD at = 0; at < length;) {
        DWORD piece = length - at < HUB_UPLOAD_PIECE ? length - at : HUB_UPLOAD_PIECE, wrote = 0;
        if (GetTickCount64() - started > HUB_UPLOAD_MS) {
            SetLastError(ERROR_WINHTTP_TIMEOUT);
            return FALSE;
        }
        if (!WinHttpWriteData(request, body + at, piece, &wrote) || !wrote) return FALSE;
        at += wrote;
    }
    return TRUE;
}

static DWORD WINAPI hub_worker(LPVOID arg) {
    struct hub_call *call = (struct hub_call *)arg;
    ULONGLONG started = GetTickCount64();
    char key[256];
    launcher_key(key, sizeof key);
    wchar_t base[512], url[2048], wmethod[8];
    const char *override = getenv("MJOLNIR_HUB_URL");
    if (!override || MultiByteToWideChar(CP_UTF8, 0, override, -1, base, 512) <= 0) wcscpy(base, HUB_DEFAULT);
    wchar_t wpath[1024];
    MultiByteToWideChar(CP_UTF8, 0, call->path, -1, wpath, 1024);
    MultiByteToWideChar(CP_UTF8, 0, call->method, -1, wmethod, 8);
    _snwprintf(url, 2048, L"%s%s", base, wpath);
    url[2047] = 0;

    URL_COMPONENTS parts;
    wchar_t host[256], object[2048];
    memset(&parts, 0, sizeof parts);
    parts.dwStructSize = sizeof parts;
    parts.lpszHostName = host;
    parts.dwHostNameLength = 256;
    parts.lpszUrlPath = object;
    parts.dwUrlPathLength = 2048;
    parts.dwExtraInfoLength = (DWORD)-1;
    HINTERNET session = NULL, connection = NULL, request = NULL;
    if (call->upload[0]) {
        char folder[MAX_PATH];
        const char *why = "the looks folder is not there";
        DWORD bytes = 0;
        /* The hub takes no picture without a sign-in: do not send it one. */
        if (!key[0]) {
            hub_refuse(call, 401, "not_signed_in");
            goto done;
        }
        looks_dir(folder, sizeof folder);
        if (folder[0]) call->body = (char *)look_read(folder, call->upload, LOOK_UPLOAD_CAP, &bytes, &why);
        if (!call->body) {
            hub_refuse(call, 0, why);
            goto done;
        }
        call->body_length = bytes;
    }
    if (!WinHttpCrackUrl(url, 0, 0, &parts)) {
        hub_error(call, "bad hub URL");
        goto done;
    }
    if (parts.lpszExtraInfo && parts.dwExtraInfoLength) wcsncat(object, parts.lpszExtraInfo, parts.dwExtraInfoLength);

    session = WinHttpOpen(L"MJOLNIR-Lobby/1", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_NO_PROXY_NAME,
                          WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) {
        hub_error(call, "WinHttpOpen failed");
        goto done;
    }
    WinHttpSetTimeouts(session, 5000, 5000, 10000, 15000);
    connection = WinHttpConnect(session, host, parts.nPort, 0);
    request = connection ? WinHttpOpenRequest(connection, wmethod, object, NULL, WINHTTP_NO_REFERER,
                                              WINHTTP_DEFAULT_ACCEPT_TYPES,
                                              parts.nScheme == INTERNET_SCHEME_HTTPS ? WINHTTP_FLAG_SECURE : 0)
                         : NULL;
    if (!request) {
        hub_error(call, "cannot reach the hub");
        goto done;
    }
    wchar_t headers[512];
    const wchar_t *type = call->upload[0] ? L"application/octet-stream" : L"application/json";
    if (key[0])
        _snwprintf(headers, 512, L"Content-Type: %s\r\nAuthorization: Bearer %S\r\n", type, key);
    else
        _snwprintf(headers, 512, L"Content-Type: %s\r\n", type);
    headers[511] = 0;
    DWORD length = (DWORD)call->body_length;
    BOOL sent;
    if (call->upload[0]) {
        /* The hub itself takes the picture: a redirect would carry it and the
           key to wherever it points. */
        DWORD never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        WinHttpSetTimeouts(request, 5000, 5000, 15000, 25000);
        sent = WinHttpSetOption(request, WINHTTP_OPTION_REDIRECT_POLICY, &never, sizeof never) &&
               WinHttpSendRequest(request, headers, (DWORD)-1L, WINHTTP_NO_REQUEST_DATA, 0, length, 0) &&
               hub_send_pieces(request, call->body, length, started);
    } else {
        sent = WinHttpSendRequest(request, headers, (DWORD)-1L, length ? call->body : WINHTTP_NO_REQUEST_DATA, length,
                                  length, 0);
    }
    SecureZeroMemory(headers, sizeof headers);
    if (!sent || !WinHttpReceiveResponse(request, NULL)) {
        hub_error(call, "the hub did not answer");
        goto done;
    }
    DWORD status = 0, size = sizeof status;
    WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX,
                        &status, &size, WINHTTP_NO_HEADER_INDEX);
    char *body = NULL;
    size_t total = 0;
    for (;;) {
        DWORD available = 0, got = 0;
        if (!WinHttpQueryDataAvailable(request, &available) || available == 0) break;
        char *grown = (char *)realloc(body, total + available);
        if (!grown) break;
        body = grown;
        if (!WinHttpReadData(request, body + total, available, &got) || got == 0) break;
        total += got;
    }
    if (call->save[0]) {
        /* A file, kept whole or not at all. */
        char path[MAX_PATH], tmp[MAX_PATH];
        covers_dir(path, sizeof path);
        snprintf(tmp, sizeof tmp, "%s%s.part", path, call->save);
        strncat(path, call->save, sizeof path - strlen(path) - 1);
        int kept = 0;
        if (status == 200 && total > 0) {
            FILE *out = fopen(tmp, "wb");
            if (out) {
                kept = fwrite(body, 1, total, out) == total;
                fclose(out);
                kept = kept && MoveFileExA(tmp, path, MOVEFILE_REPLACE_EXISTING);
                if (!kept) remove(tmp);
            }
        }
        char note[64];
        int n = snprintf(note, sizeof note, "{\"saved\":%s,\"bytes\":%u}", kept ? "true" : "false",
                         (unsigned)total);
        hub_reply(call, status, note, (size_t)n);
    } else {
        hub_reply(call, status, body ? body : "", total);
    }
    free(body);
done:
    SecureZeroMemory(key, sizeof key);
    if (request) WinHttpCloseHandle(request);
    if (connection) WinHttpCloseHandle(connection);
    if (session) WinHttpCloseHandle(session);
    free(call->body);
    free(call);
    return 0;
}

/* A hub request, "<id> <METHOD> <path below /api/v1>", then the JSON body,
   if any, on the lines after (`length` bytes of `text`). The call runs on its
   own thread; the reply, "<status>\n<body>" with status 0 when the hub could
   not be reached, goes to native\hub_reply_<id>.txt, or to the mailbox under
   that name for a request from mjolnir_hub_send. */
static void hub_start(const char *text, size_t length, int memory) {
    struct hub_call *call = (struct hub_call *)calloc(1, sizeof *call);
    if (!call) return;
    call->memory = memory;
    size_t first = 0;
    while (first < length && text[first] != '\n') first++;
    char line[1200];
    size_t n = first < sizeof line - 1 ? first : sizeof line - 1;
    memcpy(line, text, n);
    line[n] = 0;
    if (sscanf(line, "%39s %7s %1023s %63s", call->id, call->method, call->path, call->save) < 3) {
        free(call);
        return;
    }
    /* "<id> FILE <path> <name>": a GET whose body is saved as <name> in the
       covers folder; the name is letters, digits, '_', '-' and '.' only. */
    if (strcmp(call->method, "FILE") == 0) {
        strcpy(call->method, "GET");
        int ok = call->save[0] != 0 && call->save[0] != '.';
        for (const char *c = call->save; *c && ok; c++)
            ok = (*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || *c == '_' ||
                 *c == '-' || *c == '.';
        if (!ok || strstr(call->save, "..")) {
            hub_error(call, "a file name must be a plain name");
            free(call);
            return;
        }
    } else {
        call->save[0] = 0;
    }
    /* The id names a file beside this DLL. */
    for (const char *c = call->id; *c; c++) {
        if (!((*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z'))) {
            free(call);
            return;
        }
    }
    /* The path names an API route, never another host. */
    if (call->path[0] != '/' || call->path[1] == '/' || strstr(call->path, "://")) {
        hub_error(call, "the path must be below the hub API");
        free(call);
        return;
    }
    if (first + 1 < length) {
        call->body = (char *)calloc(1, length - first);
        if (call->body) {
            memcpy(call->body, text + first + 1, length - first - 1);
            call->body_length = strlen(call->body);
        }
    }
    HANDLE thread = CreateThread(NULL, 0, hub_worker, call, 0, NULL);
    if (thread) {
        CloseHandle(thread);
    } else {
        hub_error(call, "cannot start a thread");
        free(call->body);
        free(call);
    }
}

/* Starts the PUT of a picture: `request` is "<id> PUT <path>", `name` a file
   in the looks folder. NULL once the call is under way, or why it is not; the
   file itself is read, and may still be refused, on the worker. */
static const char *hub_upload_start(const char *request, const char *name) {
    struct hub_call *call = (struct hub_call *)calloc(1, sizeof *call);
    if (!call) return "out of memory";
    char extra[2];
    const char *why = NULL;
    if (sscanf(request, "%39s %7s %1023s %1s", call->id, call->method, call->path, extra) != 3)
        why = "an upload is <id> PUT <path>";
    else if (!look_id_ok(call->id))
        why = "a request id is letters and digits";
    else if (strcmp(call->method, "PUT") != 0)
        why = "an upload is a PUT";
    else if (!look_route_ok(call->path))
        why = "the path must be below the hub API";
    else if (look_name_kind(name) == LOOK_NONE)
        why = "a picture must be a plain .png or .jpg name";
    if (!why) {
        call->memory = 1;
        snprintf(call->upload, sizeof call->upload, "%s", name);
        HANDLE thread = CreateThread(NULL, 0, hub_worker, call, 0, NULL);
        if (thread) {
            CloseHandle(thread);
            return NULL;
        }
        why = "cannot start a thread";
    }
    free(call);
    return why;
}

struct look_job {
    char id[40];
    char source[LOOK_NAME_CAP], full[LOOK_NAME_CAP], thumb[LOOK_NAME_CAP];
};

/* Turns an exported PNG into the hub's two JPEGs, and answers in the mailbox
   the way a hub call does: 200 and what was made, or 0 and an error. */
static DWORD WINAPI look_worker(LPVOID arg) {
    struct look_job *job = (struct look_job *)arg;
    struct hub_call reply;
    memset(&reply, 0, sizeof reply);
    snprintf(reply.id, sizeof reply.id, "%s", job->id);
    reply.memory = 1;
    char folder[MAX_PATH];
    struct look_jpeg full = {0}, thumb = {0};
    looks_dir(folder, sizeof folder);
    const char *why = folder[0] ? look_render(folder, job->id, job->source, job->full, job->thumb, &full, &thumb)
                                : "the looks folder is not there";
    if (why) {
        hub_refuse(&reply, 0, why);
    } else {
        char body[512];
        int n = snprintf(body, sizeof body,
                         "{\"image\":\"%s\",\"width\":%u,\"height\":%u,\"bytes\":%lu,\"quality\":%d,"
                         "\"thumb\":\"%s\",\"thumb_width\":%u,\"thumb_height\":%u,\"thumb_bytes\":%lu}",
                         job->full, full.width, full.height, full.length, full.quality, job->thumb, thumb.width,
                         thumb.height, thumb.length);
        hub_reply(&reply, 200, body, (size_t)n);
    }
    free(job);
    return 0;
}

/* The old route: the request in native\hub_request.txt. */
__declspec(dllexport) int mjolnir_hub_call(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%shub_request.txt", dir);
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    fseek(f, 0, SEEK_END);
    long end = ftell(f);
    fseek(f, 0, SEEK_SET);
    char *text = end > 0 ? (char *)malloc((size_t)end) : NULL;
    size_t length = text ? fread(text, 1, (size_t)end, f) : 0;
    fclose(f);
    if (text) hub_start(text, length, 0);
    free(text);
    return 0;
}

/* --- Live map installs --------------------------------------------------- */

/* A map this game does not have is installed by the MJOLNIR launcher, the
   same install its Maps tab does, run without a window: `--install-map
   <CODE> --progress <file>` (docs/live_map_install.md). The launcher records
   where it lives in launcher_exe.txt in its config folder each time it
   starts; one from before live installs records nothing, and the request is
   refused rather than opening a launcher that would ignore it.

   native\map_install_request.txt: "<CODE>". native\map_install_reply.txt:
   "ok" or "error <why>". Progress, then the outcome, land in
   native\map_install_progress.json (the launcher writes it);
   mjolnir_map_install_status writes native\map_install_status.txt:
   "running", "exited <code>" or "none". */
static HANDLE install_process;

__declspec(dllexport) int mjolnir_map_install(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char code[8] = "", release[72] = "";
    FILE *f = open_request("map_install_request.txt");
    if (f) {
        /* "<CODE> [<release id>]": the release a host runs, when it differs. */
        if (fscanf(f, "%7s %71s", code, release) < 1) code[0] = 0;
        fclose(f);
    }
    int valid = strlen(code) == 3;
    for (const char *c = code; *c && valid; c++) valid = (*c >= 'A' && *c <= 'Z') || (*c >= '0' && *c <= '9');
    for (const char *c = release; *c && valid; c++)
        valid = (*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'f') || (*c >= 'A' && *c <= 'F') || *c == '-';
    const char *problem = NULL;
    if (!valid) problem = "not a map code";
    if (!problem && install_process && WaitForSingleObject(install_process, 0) == WAIT_TIMEOUT)
        problem = "another map is still installing";
    wchar_t exe[MAX_PATH] = L"";
    if (!problem) {
        const char *appdata = getenv("APPDATA");
        char record[MAX_PATH];
        snprintf(record, sizeof record, "%s\\com.devnull9090.mjolnir-launcher\\launcher_exe.txt",
                 appdata ? appdata : "");
        FILE *r = appdata ? fopen(record, "rb") : NULL;
        char text[MAX_PATH * 3] = "";
        if (r) {
            size_t n = fread(text, 1, sizeof text - 1, r);
            text[n] = 0;
            fclose(r);
        }
        size_t len = strlen(text);
        while (len && (text[len - 1] == '\n' || text[len - 1] == '\r')) text[--len] = 0;
        if (!text[0] || !MultiByteToWideChar(CP_UTF8, 0, text, -1, exe, MAX_PATH) ||
            GetFileAttributesW(exe) == INVALID_FILE_ATTRIBUTES)
            problem = "the MJOLNIR launcher is too old to install maps in game; update it and open it once";
    }
    if (!problem) {
        char progress[MAX_PATH];
        snprintf(progress, sizeof progress, "%smap_install_progress.json", dir);
        remove(progress);
        wchar_t wprogress[MAX_PATH], command[MAX_PATH * 3];
        MultiByteToWideChar(CP_UTF8, 0, progress, -1, wprogress, MAX_PATH);
        _snwprintf(command, MAX_PATH * 3, L"\"%s\" --install-map %S%S%S --progress \"%s\"", exe, code,
                   release[0] ? " --release " : "", release, wprogress);
        command[MAX_PATH * 3 - 1] = 0;
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        if (CreateProcessW(exe, command, NULL, NULL, FALSE, CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS, NULL,
                           NULL, &si, &pi)) {
            CloseHandle(pi.hThread);
            if (install_process) CloseHandle(install_process);
            install_process = pi.hProcess;
            fireteam_log("map install: %s started (launcher pid %lu)", code, pi.dwProcessId);
        } else {
            problem = "could not start the MJOLNIR launcher";
        }
    }
    char reply[160];
    if (problem) snprintf(reply, sizeof reply, "error %s\n", problem);
    else snprintf(reply, sizeof reply, "ok\n");
    write_reply("map_install_reply.txt", reply, strlen(reply));
    return 0;
}

__declspec(dllexport) int mjolnir_map_install_status(void *L) {
    (void)L;
    char reply[48];
    DWORD code = 0;
    if (!install_process) snprintf(reply, sizeof reply, "none\n");
    else if (WaitForSingleObject(install_process, 0) == WAIT_TIMEOUT) snprintf(reply, sizeof reply, "running\n");
    else {
        GetExitCodeProcess(install_process, &code);
        snprintf(reply, sizeof reply, "exited %lu\n", code);
    }
    write_reply("map_install_status.txt", reply, strlen(reply));
    return 0;
}

/* --- Asking the launcher: updates ---------------------------------------- */

/* The out-of-date prompt (Scripts/outdated.lua, docs/update_check.md) asks the
   MJOLNIR launcher, as a map install does: the launcher has the signed sets
   and the hub's answers, and this game gains no network client for it.

   native\launcher_request.txt: one word.
     check    `--check-updates --out <native\update_check.json>`, no window;
              the launcher writes the JSON whole when it is done.
     update   `mjolnir://update`: the launcher opens (or the open one is
              handed the link), waits for the game to close, updates and
              starts the game again.
   native\launcher_reply.txt: "ok" or "error <why>". A launcher that does not
   list the feature in launcher_features.txt (one word a line, beside
   launcher_exe.txt) is never started for it: one from before would open its
   window instead. */
static HANDLE check_process;

static int launcher_record(const char *name, char *text, size_t size) {
    const char *appdata = getenv("APPDATA");
    if (!appdata) return 0;
    char record[MAX_PATH];
    snprintf(record, sizeof record, "%s\\com.devnull9090.mjolnir-launcher\\%s", appdata, name);
    FILE *r = fopen(record, "rb");
    if (!r) return 0;
    size_t n = fread(text, 1, size - 1, r);
    text[n] = 0;
    fclose(r);
    return 1;
}

static int launcher_has(const char *feature) {
    char text[512] = "";
    if (!launcher_record("launcher_features.txt", text, sizeof text)) return 0;
    size_t want = strlen(feature);
    for (const char *line = text; *line;) {
        size_t len = strcspn(line, "\r\n");
        if (len == want && strncmp(line, feature, want) == 0) return 1;
        line += len;
        while (*line == '\r' || *line == '\n') line++;
    }
    return 0;
}

__declspec(dllexport) int mjolnir_launcher(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char verb[16] = "";
    FILE *f = open_request("launcher_request.txt");
    if (f) {
        if (fscanf(f, "%15s", verb) < 1) verb[0] = 0;
        fclose(f);
    }
    int check = strcmp(verb, "check") == 0, update = strcmp(verb, "update") == 0;
    const char *problem = NULL;
    if (!check && !update) problem = "not a request";
    if (!problem && check && check_process && WaitForSingleObject(check_process, 0) == WAIT_TIMEOUT)
        problem = "a check is still running";
    if (!problem && !launcher_has(check ? "check-updates" : "update-link"))
        problem = "the MJOLNIR launcher is too old for this; update it and open it once";
    wchar_t exe[MAX_PATH] = L"";
    if (!problem) {
        char text[MAX_PATH * 3] = "";
        launcher_record("launcher_exe.txt", text, sizeof text);
        size_t len = strlen(text);
        while (len && (text[len - 1] == '\n' || text[len - 1] == '\r')) text[--len] = 0;
        if (!text[0] || !MultiByteToWideChar(CP_UTF8, 0, text, -1, exe, MAX_PATH) ||
            GetFileAttributesW(exe) == INVALID_FILE_ATTRIBUTES)
            problem = "the MJOLNIR launcher was not found; open it once";
    }
    if (!problem) {
        wchar_t command[MAX_PATH * 3];
        if (check) {
            char out[MAX_PATH];
            snprintf(out, sizeof out, "%supdate_check.json", dir);
            remove(out);
            wchar_t wout[MAX_PATH];
            MultiByteToWideChar(CP_UTF8, 0, out, -1, wout, MAX_PATH);
            _snwprintf(command, MAX_PATH * 3, L"\"%s\" --check-updates --out \"%s\"", exe, wout);
        } else {
            _snwprintf(command, MAX_PATH * 3, L"\"%s\" mjolnir://update", exe);
        }
        command[MAX_PATH * 3 - 1] = 0;
        STARTUPINFOW si;
        PROCESS_INFORMATION pi;
        memset(&si, 0, sizeof si);
        si.cb = sizeof si;
        DWORD flags = check ? CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS : 0;
        if (CreateProcessW(exe, command, NULL, NULL, FALSE, flags, NULL, NULL, &si, &pi)) {
            CloseHandle(pi.hThread);
            if (check) {
                if (check_process) CloseHandle(check_process);
                check_process = pi.hProcess;
            } else {
                /* The launcher outlives this game; nothing to wait on. */
                CloseHandle(pi.hProcess);
            }
            fireteam_log("launcher: %s started (pid %lu)", verb, pi.dwProcessId);
        } else {
            problem = "could not start the MJOLNIR launcher";
        }
    }
    char reply[160];
    if (problem) snprintf(reply, sizeof reply, "error %s\n", problem);
    else snprintf(reply, sizeof reply, "ok\n");
    write_reply("launcher_reply.txt", reply, strlen(reply));
    return 0;
}

/* Called when the mod loads (main.lua), five seconds before its start: the
   code searches' worker runs from here, so the hooks below find their
   answers waiting. */
__declspec(dllexport) int mjolnir_scans_start(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    scans_start();
    return 0;
}

#include "listener_guard.h"
#include "host_endpoint.h"

__declspec(dllexport) int mjolnir_fireteam_open(void *L) {
    (void)L;
    LONGLONG started = qpc_now();
    if (!dir[0]) find_dir();
    FILE *req = open_request("fireteam_request.txt");
    if (req) {
        unsigned size = 0;
        if (fscanf(req, "%u", &size) == 1 && size >= 4 && size <= FIRETEAM_MAX) fireteam_size = size;
        fclose(req);
    }
    fireteam_log("fireteam size %u", fireteam_size);
    fireteam_log("PFMultiplayerCreateAndJoinLobby: %s",
                 swap_import("PlayFabMultiplayerWin.dll", "PFMultiplayerCreateAndJoinLobby",
                             (void *)hook_create_join_lobby, (void **)&real_create_join_lobby));
    fireteam_log("PartyCreateNewNetwork: %s", swap_import("PartyWin.dll", "PartyCreateNewNetwork",
                                                          (void *)hook_create_network, (void **)&real_create_network));
    fireteam_log("presence session literals: %s", patch_presence());
    fireteam_log("PFMultiplayerJoinLobby: %s", swap_import("PlayFabMultiplayerWin.dll", "PFMultiplayerJoinLobby",
                                                            (void *)hook_join_lobby, (void **)&real_join_lobby));
    fireteam_log("PFLobbyLeave: %s", swap_import("PlayFabMultiplayerWin.dll", "PFLobbyLeave", (void *)hook_lobby_leave,
                                                 (void **)&real_lobby_leave));
    fireteam_log("PFLobbyPostUpdate: %s", swap_import("PlayFabMultiplayerWin.dll", "PFLobbyPostUpdate",
                                                      (void *)hook_lobby_post_update, (void **)&real_lobby_post_update));
    fireteam_log("simulation send (join refusals): %s", hook_sim_send_routine());
    fireteam_log("levitating pickups stay Fixed in the map's own layout (#535): %s", hook_levitate());
    voice_install();
    fireteam_log("PartyStartProcessingStateChanges: %s",
                 swap_import("PartyWin.dll", "PartyStartProcessingStateChanges", (void *)hook_party_start_changes,
                             (void **)&real_party_start_changes));
    fireteam_log("PFLobbyForceRemoveMember: %s",
                 swap_import("PlayFabMultiplayerWin.dll", "PFLobbyForceRemoveMember", (void *)hook_lobby_force_remove,
                             (void **)&real_lobby_force_remove));
    if (test_instance()) {
        /* A thunk in front of the hook keeps the caller's rsi:
           mov rax, &lobby_pump_rsi; mov [rax], rsi; mov rax, hook; jmp rax. */
        unsigned char *thunk = VirtualAlloc(NULL, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
        if (thunk) {
            unsigned char *p = thunk;
            *p++ = 0x48, *p++ = 0xb8; /* mov rax, &lobby_pump_rsi */
            *(void *volatile **)p = &lobby_pump_rsi, p += 8;
            *p++ = 0x48, *p++ = 0x89, *p++ = 0x30; /* mov [rax], rsi */
            *p++ = 0x48, *p++ = 0xb8; /* mov rax, hook */
            *(void **)p = (void *)hook_lobby_start_changes, p += 8;
            *p++ = 0xff, *p++ = 0xe0; /* jmp rax */
            FlushInstructionCache(GetCurrentProcess(), thunk, 64);
        }
        fireteam_log("PFMultiplayerStartProcessingLobbyStateChanges (test copy %s): %s", "events logged",
                     swap_import("PlayFabMultiplayerWin.dll", "PFMultiplayerStartProcessingLobbyStateChanges",
                                 thunk ? (void *)thunk : (void *)hook_lobby_start_changes,
                                 (void **)&real_lobby_start_changes));
        if (sim_join_enabled()) {
            fireteam_log("transport peer table (test copy): %s", hook_peer_table());
            fireteam_log("teams: player-new (test copy): %s", hook_player_new_install());
            publish_own_endpoints();
        }
    }
    if (xbox_build())
        fireteam_log("GDK subsystem tick (joins by connection string): %s", hook_gdk_tick_slot());
    else
        fireteam_log("OnlineTick (joins by connection string): %s", hook_online_tick_slot());
    fireteam_log("LeaveSession (solo starts keep a public lobby): %s", hook_leave_session_slot());
    if (is_cu5_exe()) fireteam_log("EAC-disabled error call: %s", suppress_eac_disabled_call());
    fireteam_log("PreLogin (joins into a public match under way): %s", hook_pre_login_slots());
    fireteam_log("pawn BeginPlay (a joiner before its Blam game): %s", hook_pawn_begin_play_slot());
    fireteam_log("world NotifyBeginPlay (held for a joiner's Blam game): %s", hook_notify_begin_play_slots());
    fireteam_log("Blam shell commands (logged with their callers): %s", hook_shell_commands());
    fireteam_log("PreClientTravel (a client's Blam start): %s", hook_pre_client_travel_slots());
    fireteam_log("world listeners (one destroyed in its tracker leaves before it is called, #262): %s",
                 hook_listener_guard());
    fireteam_log("host endpoint (another player leaving is not the host leaving): %s", hook_host_endpoint());
    fireteam_log("setup: the fireteam and session hooks took %.2f ms on the game thread", qpc_ms(started));
    return 0;
}

__declspec(dllexport) int mjolnir_lobby_bind(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char path[MAX_PATH], reply_path[MAX_PATH];
    snprintf(path, sizeof path, "%slobby_request.txt", dir);
    snprintf(reply_path, sizeof reply_path, "%slobby_reply.txt", dir);
    FILE *reply = fopen(reply_path, "w");
    if (!reply) return 0;
    if (!resolve()) {
        fprintf(reply, "error UE4SS exports not found\n");
        fclose(reply);
        return 0;
    }
    FILE *req = fopen(path, "r");
    if (!req) {
        fprintf(reply, "error no request\n");
        fclose(reply);
        return 0;
    }
    char line[512];
    while (fgets(line, sizeof line, req)) {
        unsigned long long widget = 0, target = 0;
        char property[128] = {0}, function[128] = {0};
        if (sscanf(line, "%llu %127s %llu %127s", &widget, property, &target, function) != 4) continue;
        fprintf(reply, "%s %llu %s\n", bind_one(widget, property, target, function), widget, function);
    }
    fclose(req);
    fclose(reply);
    return 0;
}

/* --- Sound trace (native\sound_trace.txt) ----------------------------------
   Players on clients miss reload and grenade sounds that the host hears
   (docs/re/client_sound_roles.md). While native\sound_trace.txt exists when
   the first lobby tick runs, four simulation functions are hooked and every
   call is written to native\sound_trace.log, on the host and on a client:

   - object sound (sim 0x2f8a40): the sim asks the exe to play a sound on an
     object (animations, effects); logged with the exe's answer (-1: refused).
   - impulse start (sim 0x2d42f0): the scripted/event sound start (hs
     sound_impulse_start, and the receive side of sound events 0x16-0x18).
   - event send (sim 0x5136e0): the host queueing a simulation event for its
     clients, with its type and first reference. Sound events are 0x16
     (attached), 0x17 (2D) and 0x18 (positional).
   - entity ref (sim 0x5013e0): a received event's reference that this
     machine could not turn into an object, which drops the event silently.

   The mode byte G[0x11] is 5 on a networked host, 4 on a client. */
typedef unsigned(__fastcall *snd_object_t)(int sound, unsigned object, unsigned short a3, unsigned long long a4,
                                           unsigned long long a5, float scale);
typedef void(__fastcall *snd_start_t)(int sound, void *position, unsigned object, unsigned node, float scale,
                                      void *permutation, void *out);
typedef void(__fastcall *sim_event_t)(unsigned mask, int type, int refs, long long ref_list, unsigned size,
                                      void *payload);
typedef int(__fastcall *entity_object_t)(unsigned long long reference, unsigned mask);
static snd_object_t snd_object_tramp;
static snd_start_t snd_start_tramp;
static sim_event_t sim_event_tramp;
static entity_object_t entity_object_tramp;
static FILE *sound_trace_file;
static CRITICAL_SECTION sound_trace_lock;
static int sound_trace_state; /* 0 unchecked, 1 armed, -1 off */

static const unsigned char SND_OBJECT[] = {0x66, 0x44, 0x89, 0x44, 0x24, 0x18, 0x53, 0x55, 0x56, 0x57, 0x41, 0x56,
                                           0x41, 0x57, 0x48, 0x83, 0xEC, 0x78, 0x8B, 0xF2, 0x44, 0x8B, 0xF9, 0x48,
                                           0xC7, 0xC7, 0xFF, 0xFF, 0xFF, 0xFF};
#define SND_OBJECT_STOLEN 18
static const unsigned char SND_START[] = {0x48, 0x8B, 0xC4, 0x48, 0x89, 0x58, 0x08, 0x44, 0x89, 0x48, 0x20, 0x44,
                                          0x89, 0x40, 0x18, 0x48, 0x89, 0x50, 0x10, 0x55, 0x56, 0x57, 0x41, 0x54,
                                          0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0x68, 0xB9, 0x48, 0x81,
                                          0xEC, 0xF0, 0x00, 0x00, 0x00};
#define SND_START_STOLEN 19
static const unsigned char SIM_EVENT[] = {0x48, 0x89, 0x5C, 0x24, 0x20, 0x44, 0x89, 0x44, 0x24, 0x18, 0x89, 0x54,
                                          0x24, 0x10, 0x89, 0x4C, 0x24, 0x08, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41,
                                          0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x81, 0xEC, 0x70, 0x04, 0x00, 0x00};
#define SIM_EVENT_STOLEN 18
static const unsigned char ENTITY_OBJECT[] = {0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x57, 0x48,
                                              0x83, 0xEC, 0x20, 0xBB, 0xFF, 0xFF, 0xFF, 0xFF, 0x8B, 0xF9, 0x8B, 0xEA,
                                              0x3B, 0xCB, 0x74, 0x6E};
#define ENTITY_OBJECT_STOLEN 15

static int sim_mode(void) {
    unsigned char *g = sim_game_globals();
    return g ? g[0x11] : -1;
}

/* A line of the trace, at most 300 a second (the rest counted and noted). */
static void sound_trace(const char *fmt, ...) {
    if (!sound_trace_file) return;
    static DWORD second;
    static int in_second, dropped;
    EnterCriticalSection(&sound_trace_lock);
    DWORD now = GetTickCount();
    if (now - second >= 1000) {
        if (dropped) fprintf(sound_trace_file, "... %d lines not written\n", dropped);
        second = now;
        in_second = 0;
        dropped = 0;
    }
    if (++in_second > 300) {
        dropped++;
    } else {
        SYSTEMTIME t;
        GetLocalTime(&t);
        fprintf(sound_trace_file, "%02d:%02d:%02d.%03d ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
        va_list args;
        va_start(args, fmt);
        vfprintf(sound_trace_file, fmt, args);
        va_end(args);
        fputc('\n', sound_trace_file);
        fflush(sound_trace_file);
    }
    LeaveCriticalSection(&sound_trace_lock);
}

static unsigned __fastcall hook_snd_object(int sound, unsigned object, unsigned short a3, unsigned long long a4,
                                           unsigned long long a5, float scale) {
    unsigned r = snd_object_tramp(sound, object, a3, a4, a5, scale);
    sound_trace("object sound def %08x obj %08x scale %.2f mode %d -> %d", (unsigned)sound, object, scale, sim_mode(),
                (int)r);
    return r;
}

static void __fastcall hook_snd_start(int sound, void *position, unsigned object, unsigned node, float scale,
                                      void *permutation, void *out) {
    sound_trace("impulse start def %08x obj %08x node %d scale %.2f positioned %d mode %d", (unsigned)sound, object,
                (int)node, scale, position != NULL, sim_mode());
    snd_start_tramp(sound, position, object, node, scale, permutation, out);
}

static void __fastcall hook_sim_event(unsigned mask, int type, int refs, long long ref_list, unsigned size,
                                      void *payload) {
    unsigned ref0 = refs > 0 && ref_list ? *(unsigned *)ref_list : 0xffffffff;
    unsigned payload0 = size >= 4 && payload ? *(unsigned *)payload : 0;
    sound_trace("event send type %#x mask %05x refs %d ref0 %08x size %u payload0 %08x", type, mask, refs, ref0,
                size, payload0);
    sim_event_tramp(mask, type, refs, ref_list, size, payload);
}

static int __fastcall hook_entity_object(unsigned long long reference, unsigned mask) {
    int r = entity_object_tramp(reference, mask);
    if (r == -1 && (int)reference != -1)
        sound_trace("entity ref %08x unresolved (mask %08x) mode %d", (unsigned)reference, mask, sim_mode());
    return r;
}

/* The other six wrappers the sim plays sounds through (each fetches the exe
   audio interface and calls one slot of it): 0x20 with a marker (sim
   0x2f8f50), 0x28 positional (0x2f8bc0, 0x2f9050), 0x30 2D (0x2f9170,
   0x2f9240), 0x40 (0x2f9480) and 0x60 (0x2f9550). Float parameters sit in
   XMM registers, so each hook repeats its wrapper's exact prototype. */
typedef unsigned(__fastcall *snd_marker_t)(int sound, unsigned object, void *marker, float scale);
typedef int(__fastcall *snd_positional_t)(unsigned *request, unsigned long long a2, int a3);
typedef unsigned(__fastcall *snd_at_t)(int sound, void *position, float scale);
typedef unsigned(__fastcall *snd_2d_t)(int sound, int a2, float scale);
typedef unsigned(__fastcall *snd_2d_short_t)(int sound, float scale);
typedef unsigned(__fastcall *snd_slot40_t)(int sound, unsigned object, unsigned a3, unsigned a4);
typedef unsigned(__fastcall *snd_slot60_t)(int sound, int a2);
static snd_marker_t snd_marker_tramp;
static snd_positional_t snd_positional_tramp;
static snd_at_t snd_at_tramp;
static snd_2d_t snd_2d_tramp;
static snd_2d_short_t snd_2d_short_tramp;
static snd_slot40_t snd_slot40_tramp;
static snd_slot60_t snd_slot60_tramp;

static unsigned __fastcall hook_snd_marker(int sound, unsigned object, void *marker, float scale) {
    unsigned r = snd_marker_tramp(sound, object, marker, scale);
    sound_trace("marker sound def %08x obj %08x scale %.2f mode %d -> %d", (unsigned)sound, object, scale, sim_mode(),
                (int)r);
    return r;
}
static int __fastcall hook_snd_positional(unsigned *request, unsigned long long a2, int a3) {
    int r = snd_positional_tramp(request, a2, a3);
    sound_trace("positional sound def %08x a2 %08x a3 %d mode %d -> %d", request ? request[0] : 0, (unsigned)a2, a3,
                sim_mode(), r);
    return r;
}
static unsigned __fastcall hook_snd_at(int sound, void *position, float scale) {
    unsigned r = snd_at_tramp(sound, position, scale);
    sound_trace("at-position sound def %08x scale %.2f mode %d -> %d", (unsigned)sound, scale, sim_mode(), (int)r);
    return r;
}
static unsigned __fastcall hook_snd_2d(int sound, int a2, float scale) {
    unsigned r = snd_2d_tramp(sound, a2, scale);
    sound_trace("2d sound def %08x a2 %d scale %.2f mode %d -> %d", (unsigned)sound, a2, scale, sim_mode(), (int)r);
    return r;
}
static unsigned __fastcall hook_snd_2d_short(int sound, float scale) {
    unsigned r = snd_2d_short_tramp(sound, scale);
    sound_trace("2d-short sound def %08x scale %.2f mode %d -> %d", (unsigned)sound, scale, sim_mode(), (int)r);
    return r;
}
static unsigned __fastcall hook_snd_slot40(int sound, unsigned object, unsigned a3, unsigned a4) {
    unsigned r = snd_slot40_tramp(sound, object, a3, a4);
    sound_trace("slot40 sound def %08x obj %08x a3 %08x a4 %08x mode %d -> %d", (unsigned)sound, object, a3, a4,
                sim_mode(), (int)r);
    return r;
}
static unsigned __fastcall hook_snd_slot60(int sound, int a2) {
    unsigned r = snd_slot60_tramp(sound, a2);
    sound_trace("slot60 sound def %08x a2 %d mode %d -> %d", (unsigned)sound, a2, sim_mode(), (int)r);
    return r;
}

static const unsigned char SND_MARKER[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x48, 0x83, 0xEC, 0x78, 0xC5, 0xF8, 0x29,
                                           0x74, 0x24, 0x60, 0xC5, 0xF8, 0x28, 0xF3, 0x49, 0x8B, 0xE8, 0x8B, 0xFA,
                                           0x8B, 0xF1, 0x48, 0xC7, 0xC3, 0xFF, 0xFF, 0xFF, 0xFF};
static const unsigned char SND_POSITIONAL[] = {0x48, 0x8B, 0xC4, 0x48, 0x89, 0x58, 0x08, 0x48, 0x89, 0x70, 0x18, 0x55,
                                               0x57, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0x6C, 0x24, 0xA0,
                                               0x48, 0x81, 0xEC, 0x60, 0x01, 0x00, 0x00};
static const unsigned char SND_AT[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x57, 0x48, 0x81,
                                       0xEC, 0x80, 0x00, 0x00, 0x00, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x70, 0xC5, 0xF8,
                                       0x28, 0xF2, 0x48, 0x8B, 0xF2, 0x8B, 0xF9};
static const unsigned char SND_2D[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x57, 0x48, 0x83,
                                       0xEC, 0x50, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x40, 0xC5, 0xF8, 0x28, 0xF2, 0x8B,
                                       0xFA, 0x8B, 0xF1};
static const unsigned char SND_2D_SHORT[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0xC5, 0xFA, 0x11, 0x4C, 0x24, 0x10, 0x57,
                                             0x48, 0x83, 0xEC, 0x40, 0x48, 0x63, 0xF9, 0x48, 0xC7, 0xC3, 0xFF, 0xFF,
                                             0xFF, 0xFF, 0x8B, 0x0D};
static const unsigned char SND_SLOT40[] = {0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC,
                                           0x68, 0x41, 0x8B, 0xE9, 0x45, 0x8B, 0xF0, 0x44, 0x8B, 0xFA, 0x8B, 0xF1,
                                           0xBB, 0xFF, 0xFF, 0xFF, 0xFF};
static const unsigned char SND_SLOT60[] = {0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x74, 0x24, 0x18, 0x57, 0x48,
                                           0x83, 0xEC, 0x30, 0x8B, 0xFA, 0x8B, 0xF1, 0xBB, 0xFF, 0xFF, 0xFF, 0xFF,
                                           0x3B, 0xCB, 0x74, 0x77, 0x3B, 0xD3, 0x74, 0x73};

/* Wwise itself: the exe exports AK::SoundEngine::PostEvent (by id, and by
   event name), the one door every sound in the game goes through on its way
   to the mixer, whatever HaloAudio decided before. Hooked by export name, so
   no pattern; the stolen lengths are CU4's prologues (by id: four spills, a
   push and the stack frame, 19 bytes; by name: a spill, three pushes and the
   frame, 14 bytes). */
typedef unsigned(__fastcall *ak_post_event_t)(unsigned event, unsigned long long game_object, unsigned flags,
                                              void *callback, void *cookie, unsigned externals, void *external_info,
                                              unsigned playing_id);
typedef unsigned(__fastcall *ak_post_event_name_t)(const char *event, unsigned long long game_object, unsigned flags,
                                                   void *callback, void *cookie, unsigned externals,
                                                   void *external_info, unsigned playing_id);
static ak_post_event_t ak_post_event_tramp;
static ak_post_event_name_t ak_post_event_name_tramp;
#define AK_POST_EVENT_NAME "?PostEvent@SoundEngine@AK@@YAII_KIP6AXW4AkCallbackType@@PEAUAkCallbackInfo@@@ZPEAXIPEAUAkExternalSourceInfo@@I@Z"
#define AK_POST_EVENT_BY_NAME_NAME "?PostEvent@SoundEngine@AK@@YAIPEBD_KIP6AXW4AkCallbackType@@PEAUAkCallbackInfo@@@ZPEAXIPEAUAkExternalSourceInfo@@I@Z"
#define AK_POST_EVENT_STOLEN 19
#define AK_POST_EVENT_BY_NAME_STOLEN 14

static unsigned __fastcall hook_ak_post_event(unsigned event, unsigned long long game_object, unsigned flags,
                                              void *callback, void *cookie, unsigned externals, void *external_info,
                                              unsigned playing_id) {
    unsigned r = ak_post_event_tramp(event, game_object, flags, callback, cookie, externals, external_info, playing_id);
    sound_trace("wwise post event %u on %llx flags %x -> playing %u", event, game_object, flags, r);
    return r;
}

static unsigned __fastcall hook_ak_post_event_name(const char *event, unsigned long long game_object, unsigned flags,
                                                   void *callback, void *cookie, unsigned externals,
                                                   void *external_info, unsigned playing_id) {
    unsigned r = ak_post_event_name_tramp(event, game_object, flags, callback, cookie, externals, external_info,
                                          playing_id);
    sound_trace("wwise post event '%s' on %llx flags %x -> playing %u", event ? event : "", game_object, flags, r);
    return r;
}

/* The exe's object-attached play (exe 0x754e7b0), behind the sim's interface
   slot 0x18: takes the request the sim built (request[1] the sound, [4] the
   object handle, [8] the scale) and the audio world, and answers 0x24 when
   the object has no UE actor or emitter, or the sound asset does not resolve
   (FUN_147545080). Logged with the request and the answer. */
typedef unsigned long long(__fastcall *exe_object_play_t)(unsigned *request, long long world);
static exe_object_play_t exe_object_play_tramp;
static const unsigned char EXE_OBJECT_PLAY[] = {0x40, 0x55, 0x53, 0x56, 0x41, 0x56, 0x48, 0x8D, 0xAC, 0x24, 0xC8,
                                                0xF6, 0xFF, 0xFF, 0x48, 0x81, 0xEC, 0x38, 0x0A, 0x00, 0x00};
#define EXE_OBJECT_PLAY_STOLEN 14

/* The block the sim's object play is given (`world` below): the audio layer's
   handle for the Blam game, which the game's start path binds to the current
   world (FUN_147544b80, from a world listener in the synchronization module)
   and a joiner's never does. Kept for mjolnir_audio_bind. The block is the
   match's and is freed with it, and nothing says so here, so it is forgotten
   at every travel and at the bind's first look at each world. */
static volatile long long audio_play_block;

/* The last block seen bound (+0x30 set) and the UWorld its listener held then
   (+0x78). A match being left unbinds its block, +0x30 and +0x78 back to 0,
   which reads like a joiner's block the game never bound; binding it then
   registers the block with the exe's audio interface (HaloAudioInterfaceSubSystem
   + 0x30, list at +0x278) after the game's own unregister has run, the block is
   freed, and the interface calls into it when the game quits (a host,
   2026-11-01: access violation in the interface's destructor). */
static volatile long long audio_bound_block, audio_bound_world;

/* At each travel: the blocks kept belong to the world being left. One kept
   past here was bound to the next world once it was freed (a joiner in the
   fireteam from the start, whose next map asked for no object sound in its
   first ten seconds: the freed block read as never bound, the bind added its
   listener to the new world's tracker, and the tracker's update pass called
   it; hub crash report 2026-12-19, exe+7e1187a on Steam CU5, and most likely
   what crashed #262's joiners on CU4 too). */
static void audio_block_forget(void) {
    audio_play_block = 0;
    audio_bound_block = 0;
    audio_bound_world = 0;
}

static unsigned long long __fastcall hook_exe_object_play(unsigned *request, long long world) {
    if (world) {
        audio_play_block = world;
        __try {
            if (*(long long *)(world + 0x30)) {
                audio_bound_block = world;
                audio_bound_world = *(long long *)(world - 0x20 + (is_cu5_exe() ? 0x80 : 0x78));
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
    }
    unsigned long long r = exe_object_play_tramp(request, world);
    if (!sound_trace_file) return r; /* installed for the block alone, outside a trace */
    unsigned r0 = 0, r1 = 0, r4 = 0, r5 = 0, r8 = 0;
    /* The function's own first three steps, repeated read-only: the world's
       +0x30 object, the Blam object's UE actor (the tracker at world+0x28,
       vtable slot 0), and the actor's +0x1b8 component with its +0x90 owner,
       without which no emitter is made (exe 0x7536dd0). */
    void *w30 = NULL, *w30_vtable = NULL, *actor = NULL, *comp = NULL, *comp90 = NULL;
    __try {
        if (request) {
            r0 = request[0];
            r1 = request[1];
            r4 = request[4];
            r5 = request[5];
            r8 = request[8];
        }
        if (world) {
            w30 = *(void **)(world + 0x30);
            if (w30) w30_vtable = *(void **)w30;
            long long *tracker = *(long long **)(world + 0x28);
            if (tracker) {
                typedef void *(__fastcall * lookup_t)(long long *, unsigned);
                actor = (*(lookup_t *)(*tracker))(tracker, r4);
            }
            if (actor) comp = *(void **)((unsigned char *)actor + 0x1b8);
            if (comp) comp90 = *(void **)((unsigned char *)comp + 0x90);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    sound_trace("exe object play req %08x sound %08x obj %08x r5 %08x scale %08x -> %llx | world %llx w30 %p "
                "(vtable %p, exe+%llx) actor %p comp %p comp90 %p",
                r0, r1, r4, r5, r8, r, world, w30, w30_vtable,
                w30_vtable ? (unsigned long long)((unsigned char *)w30_vtable - (unsigned char *)GetModuleHandleA(NULL))
                           : 0ull,
                actor, comp, comp90);
    return r;
}

/* The exe's sound resolve (exe 0x7545080), called by the object play above:
   asks the asset provider (slot 1 of `provider`'s vtable) for the UE asset of
   the sim's sound tag, then dispatches on its class (a plain HaloAudioSound,
   a player variant, a collection; one class is refused). It leaves
   out+0x880 = 0 when nothing could be played. Logged with the tag, the asset
   it found, the asset's UClass (Lua names a class from its address) and
   that flag. */
typedef long long(__fastcall *exe_resolve_t)(long long out, unsigned long long world, long long *provider,
                                            unsigned tag, long long a5, long long *a6);
static exe_resolve_t exe_resolve_tramp;
static const unsigned char EXE_RESOLVE[] = {0x40, 0x55, 0x53, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x48, 0x8D,
                                            0x6C, 0x24, 0xC8, 0x48, 0x81, 0xEC, 0x38, 0x01, 0x00, 0x00, 0x48, 0x8B,
                                            0xBD, 0x98, 0x00, 0x00, 0x00};
#define EXE_RESOLVE_STOLEN 15

static long long __fastcall hook_exe_resolve(long long out, unsigned long long world, long long *provider,
                                             unsigned tag, long long a5, long long *a6) {
    long long r = exe_resolve_tramp(out, world, provider, tag, a5, a6);
    void *asset = NULL, *cls = NULL;
    int ok = -1;
    __try {
        typedef void *(__fastcall * lookup_t)(long long *, unsigned, int);
        asset = (*(lookup_t *)(*provider + 8))(provider, tag, 1);
        if (asset) cls = *(void **)((unsigned char *)asset + 0x10);
        ok = *(unsigned char *)(out + 0x880);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    sound_trace("exe resolve tag %08x asset %p class %p index %lld -> %d", tag, asset, cls, a5, ok);
    return r;
}

/* The bind that fills that +0x60 (exe 0x754c410): `this` is the audio
   interface subsystem, `owner` the object whose subsystem collection
   (+0x1b8) holds the audio world object; a null owner clears it. Logged with
   both pointers, what +0x60 became and the caller's return address, to see
   when the game's own start path calls it and why a joiner's never does. */
typedef void(__fastcall *audio_bind_t)(long long self, long long owner);
static audio_bind_t audio_bind_tramp;
static const unsigned char AUDIO_BIND[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00,
                                           0x00, 0x48, 0x8B, 0x41, 0x60, 0x48, 0x8B, 0xDA, 0x48, 0x8B, 0xF9, 0x48,
                                           0x85, 0xC0, 0x74, 0x59};
#define AUDIO_BIND_STOLEN 17

static void __fastcall hook_audio_bind(long long self, long long owner) {
    audio_bind_tramp(self, owner);
    long long now = 0, before_self = 0;
    __try {
        now = *(long long *)(self + 0x60);
        before_self = *(long long *)(self - 8);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    /* The whole chain above the bind, as exe offsets, names the game's path
       (which UE event on a host reaches it, and so what a joiner lacks). */
    void *frames[16];
    unsigned short n = RtlCaptureStackBackTrace(0, 16, frames, NULL);
    char chain[16 * 20] = "";
    unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
    for (unsigned short i = 0; i < n; i++) {
        unsigned char *f = (unsigned char *)frames[i];
        size_t at = strlen(chain);
        if (f >= exe && f < exe + 0x10000000)
            snprintf(chain + at, sizeof chain - at, " %llx", (unsigned long long)(f - exe));
        else
            snprintf(chain + at, sizeof chain - at, " ?");
    }
    sound_trace("audio bind self %llx (self-8 %llx) owner %llx -> +0x60 %llx mode %d chain%s", self, before_self,
                owner, now, sim_mode(), chain);
}

/* Experiment: give a joiner the audio bind its game never made.
   native\audio_bind.txt holds "world <hex> subsystem <hex>" (the match's
   UWorld and the HaloAudioInterfaceSubSystem, as Lua's GetAddress gives
   them); mjolnir_audio_bind then does what the game's start path does on a
   host (exe 0x7544e33): FUN_14754c410(self, subsystem + 0x30), with self the
   audio game world the registry (exe 0xd577308) resolves for that UWorld
   (exe 0x751be20 returns self + 0x30). Answers in audio_bind_reply.txt. */
typedef long long(__fastcall *audio_world_t)(long long registry, long long world);

/* Whether `entry` is in the audio interface's registration list (pointers at
   +0x278, count at +0x280), the list its destructor calls slot 0 on at quit
   (exe 0x7513a90). A bind registers block + 8 there. */
static const char *audio_registered(long long impl, long long entry) {
    static char answer[64];
    __try {
        long long *list = *(long long **)(impl + 0x278);
        int count = *(int *)(impl + 0x280);
        for (int i = 0; i < count; i++)
            if (list[i] == entry) {
                snprintf(answer, sizeof answer, "yes (%d of %d)", i + 1, count);
                return answer;
            }
        snprintf(answer, sizeof answer, "no (%d registered)", count);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        snprintf(answer, sizeof answer, "unreadable");
    }
    return answer;
}
static const unsigned char AUDIO_WORLD[] = {0x48, 0x83, 0xEC, 0x28, 0x0F, 0xB6, 0x82, 0x3A, 0x01, 0x00, 0x00, 0x04};

/* Binds a joiner's audio world (see games.lua audioBindTick); the reply says
   how it went. */
static void audio_bind_run(unsigned long long world, unsigned long long subsystem, struct text_out *reply) {
    unsigned char *exe = (unsigned char *)GetModuleHandleA(NULL);
    if (!world || !subsystem) {
        out_printf(reply, "error no world/subsystem\n");
        return;
    }
    if (!exe_object_play_tramp) {
        out_printf(reply, "error the object play hook is not installed\n");
        return;
    }
    int cu5 = is_cu5_exe();
    const unsigned exe_ts = pe_timestamp_of(exe);
    size_t rva_bind = cu5 ? 0x77ae210u : 0x754c410u;
    size_t rva_world = cu5 ? 0x777d980u : 0x751be20u;
    size_t rva_reg = cu5 ? 0xdbefe80u : 0xd577308u;
    size_t rva_tracker = cu5 ? 0x7d9f410u : 0x7b20690u;
    size_t rva_iface = cu5 ? 0x77a6ab0u : 0x7544b80u;
    if (exe_ts == 0x0d7796c2u) { /* Steam 27436018 */
        rva_bind = 0x77ae540u, rva_world = 0x777dcb0u, rva_reg = 0xdbf0e40u;
        rva_tracker = 0x7d9fc80u, rva_iface = 0x77a6de0u;
    } else if (exe_ts == 0xf254a089u) { /* Game Pass CU5 1174353, ported from 27436018 */
        rva_bind = 0x73009a0u, rva_world = 0x72d0120u, rva_reg = 0xcb5b7b8u;
        rva_tracker = 0x7900900u, rva_iface = 0x72f9240u;
    }
    size_t listener_world_off = cu5 ? 0x80u : 0x78u;
    /* The bind's own bytes may already be this DLL's trace hook (a jmp). */
    if ((memcmp(exe + rva_bind, AUDIO_BIND, sizeof AUDIO_BIND) != 0 && !audio_bind_tramp) ||
        memcmp(exe + rva_world, AUDIO_WORLD, sizeof AUDIO_WORLD) != 0) {
        out_printf(reply, "error this is not the CU4/CU5 exe the offsets were read from\n");
        return;
    }
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) {
        out_printf(reply, "error no simulation DLL\n");
        return;
    }
    __try {
        /* The sim's own route to the exe's audio interface (sim 0xcdc0, then
           FUN_1802f8a40): the shell at *(sim 0x2c40028)+0x10, its vtable slot
           0xa0, that object's slot 0. The interface object is the `self` the
           game's start path binds; the registry route gives the UObject. */
        long long registry = *(long long *)(exe + rva_reg);
        long long impl = ((audio_world_t)(exe + rva_world))(registry, (long long)world);
        /* The first look at a world (Lua's comes ten seconds into it, when
           the world before is gone) forgets whatever was captured until
           then: only a block the sim asks a sound on from here on is this
           world's for certain. A freed one from the match before reads like
           one never bound. */
        static long long asked_world;
        if ((long long)world != asked_world) {
            asked_world = (long long)world;
            audio_block_forget();
            out_printf(reply, "error first look at world %llx; waiting for its next object sound\n", (long long)world);
            return;
        }
        long long block = audio_play_block;
        out_printf(reply, "registry impl %llx (subsystem+0x30 = %llx) play block %llx\n", impl,
                (long long)subsystem + 0x30, block);
        if (!block) {
            out_printf(reply, "error the sim has not asked for an object sound yet (no block captured)\n");
            return;
        }
        /* The listener holding the block keeps the UWorld it listens to at
           +0x78 (CU5 +0x80). The block captured last may be an earlier
           world's: bound or not, it is not this world's, so wait for this
           world's. Bound means +0x30 set on this world's block. */
        long long before = *(long long *)(block + 0x30);
        long long listening = *(long long *)(block - 0x20 + listener_world_off);
        out_printf(reply, "block+0x30 before %llx; listener+%zx %llx (this world %llx)\n", before, listener_world_off,
                   listening, (long long)world);
        if (listening && listening != (long long)world) {
            out_printf(reply, "error the captured block is another world's; waiting for this world's first object sound\n");
            return;
        }
        out_printf(reply, "block+8 registered with the audio interface: %s\n", audio_registered(impl, block + 8));
        if (before) {
            out_printf(reply, "already bound\n");
            return;
        }
        /* Whatever world it was bound for: a block the game bound itself is
           never a joiner's unbound one. */
        if (block == audio_bound_block) {
            out_printf(reply, "refused: the game bound this block (for world %llx) and has unbound it (the match is "
                           "ending); binding it again would leave it registered once it is freed\n",
                       (long long)audio_bound_world);
            return;
        }
        static long long forced_block, forced_world;
        if (block == forced_block && (long long)world == forced_world) {
            out_printf(reply, "already bound (forced on this block before)\n");
            return;
        }
        forced_block = block;
        forced_world = (long long)world;
        long long listener = block - 0x20;
        out_printf(reply, "listener %llx: +%zx world before %llx\n", listener, listener_world_off,
                   *(long long *)(listener + listener_world_off));
        ((audio_bind_t)(exe + rva_tracker))(listener, (long long)world);
        ((audio_bind_t)(exe + rva_iface))(block, (long long)world);
        out_printf(reply, "ok block+0x30 after %llx\n", *(long long *)(block + 0x30));
        out_printf(reply, "block+8 registered with the audio interface: %s\n", audio_registered(impl, block + 8));
        sound_trace("audio bind forced on block %llx: +0x30 %llx -> %llx", block, before, *(long long *)(block + 0x30));
        fireteam_log("audio: a joiner's audio world bound (block %llx -> %llx); object sounds reach Wwise now", block,
                     *(long long *)(block + 0x30));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        out_printf(reply, "error exception while binding\n");
    }
}

/* The old route: native\audio_bind.txt in, native\audio_bind_reply.txt out.
   mjolnir_audio_bind_to takes the two addresses and returns the reply. */
__declspec(dllexport) int mjolnir_audio_bind(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%saudio_bind.txt", dir);
    unsigned long long world = 0, subsystem = 0;
    FILE *f = fopen(path, "r");
    if (f) {
        char line[200];
        while (fgets(line, sizeof line, f)) {
            unsigned long long v;
            if (sscanf(line, "world %llx", &v) == 1) world = v;
            if (sscanf(line, "subsystem %llx", &v) == 1) subsystem = v;
        }
        fclose(f);
    }
    struct text_out reply = {0};
    audio_bind_run(world, subsystem, &reply);
    write_reply("audio_bind_reply.txt", reply.text, reply.n);
    return 0;
}

struct sound_hook {
    const char *name;
    const unsigned char *pattern;
    size_t length, stolen;
    void *hook;
    void **trampoline;
};

/* native\sound_trace.txt may name hooks to leave out ("skip event send,
   entity ref"): one of them crashed a host in a two-player match
   (2026-10-25), and leaving hooks out finds which. */
static char sound_trace_skip[512];

/* `at` and `hits` as a search for the hook's pattern gave them. */
static void sound_trace_hook_at(const struct sound_hook *h, unsigned char *at, int hits) {
    if (at) *h->trampoline = inline_hook(at, h->stolen, h->hook);
    fireteam_log("sound trace: %s %s (%d matches)", h->name, *h->trampoline ? "hooked" : "not hooked", hits);
}

static void sound_trace_hook(unsigned char *sim, const struct sound_hook *h) {
    if (h->trampoline != (void **)&exe_object_play_tramp && strstr(sound_trace_skip, h->name)) {
        fireteam_log("sound trace: %s skipped", h->name);
        return;
    }
    int hits;
    unsigned char *at = find_in_module(sim, h->pattern, NULL, h->length, 1, &hits);
    sound_trace_hook_at(h, at, hits);
}

/* Called from the lobby's tick: hooks once the simulation DLL is loaded, when
   native\sound_trace.txt exists; otherwise leaves everything alone. The
   trace's own hooks are searched here (a diagnostic); the one that is always
   on comes from the worker's search (scans_worker). */
static void sound_trace_arm(void) {
    if (sound_trace_state) return;
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return;
    if (!dir[0]) find_dir();
    /* Always: the object play hook that remembers the audio layer's block,
       which mjolnir_audio_bind needs to repair a joiner's sound. */
    static const struct sound_hook exe_object_hook_always = {"exe object play", EXE_OBJECT_PLAY, sizeof EXE_OBJECT_PLAY,
                                                             EXE_OBJECT_PLAY_STOLEN, (void *)hook_exe_object_play,
                                                             (void **)&exe_object_play_tramp};
    int hits;
    unsigned char *at = scan_get(SCAN_EXE_OBJECT_PLAY, &hits);
    sound_trace_hook_at(&exe_object_hook_always, at, hits);
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%ssound_trace.txt", dir);
    if (GetFileAttributesA(path) == INVALID_FILE_ATTRIBUTES) {
        sound_trace_state = -1;
        return;
    }
    sound_trace_state = -1;
    FILE *opts = fopen(path, "r");
    if (opts) {
        size_t n = fread(sound_trace_skip, 1, sizeof sound_trace_skip - 1, opts);
        sound_trace_skip[n] = '\0';
        fclose(opts);
        if (strncmp(sound_trace_skip, "skip", 4) != 0) sound_trace_skip[0] = '\0';
    }
    snprintf(path, sizeof path, "%ssound_trace.log", dir);
    FILE *f = fopen(path, "a");
    if (!f) {
        fireteam_log("sound trace: cannot open %s", path);
        return;
    }
    InitializeCriticalSection(&sound_trace_lock);
    sound_trace_file = f;
    static const struct sound_hook hooks[] = {
        {"object sound", SND_OBJECT, sizeof SND_OBJECT, SND_OBJECT_STOLEN, (void *)hook_snd_object, (void **)&snd_object_tramp},
        {"impulse start", SND_START, sizeof SND_START, SND_START_STOLEN, (void *)hook_snd_start, (void **)&snd_start_tramp},
        {"event send", SIM_EVENT, sizeof SIM_EVENT, SIM_EVENT_STOLEN, (void *)hook_sim_event, (void **)&sim_event_tramp},
        {"entity ref", ENTITY_OBJECT, sizeof ENTITY_OBJECT, ENTITY_OBJECT_STOLEN, (void *)hook_entity_object,
         (void **)&entity_object_tramp},
        {"marker sound", SND_MARKER, sizeof SND_MARKER, 15, (void *)hook_snd_marker, (void **)&snd_marker_tramp},
        {"positional sound", SND_POSITIONAL, sizeof SND_POSITIONAL, 19, (void *)hook_snd_positional,
         (void **)&snd_positional_tramp},
        {"at-position sound", SND_AT, sizeof SND_AT, 18, (void *)hook_snd_at, (void **)&snd_at_tramp},
        {"2d sound", SND_2D, sizeof SND_2D, 15, (void *)hook_snd_2d, (void **)&snd_2d_tramp},
        {"2d-short sound", SND_2D_SHORT, sizeof SND_2D_SHORT, 16, (void *)hook_snd_2d_short, (void **)&snd_2d_short_tramp},
        {"slot40 sound", SND_SLOT40, sizeof SND_SLOT40, 16, (void *)hook_snd_slot40, (void **)&snd_slot40_tramp},
        {"slot60 sound", SND_SLOT60, sizeof SND_SLOT60, 15, (void *)hook_snd_slot60, (void **)&snd_slot60_tramp},
    };
    for (size_t i = 0; i < sizeof hooks / sizeof hooks[0]; i++) sound_trace_hook(sim, &hooks[i]);
    HMODULE exe = GetModuleHandleA(NULL);
    static const struct sound_hook exe_resolve_hook = {"exe resolve", EXE_RESOLVE, sizeof EXE_RESOLVE,
                                                       EXE_RESOLVE_STOLEN, (void *)hook_exe_resolve,
                                                       (void **)&exe_resolve_tramp};
    sound_trace_hook((unsigned char *)exe, &exe_resolve_hook);
    static const struct sound_hook audio_bind_hook = {"audio bind", AUDIO_BIND, sizeof AUDIO_BIND, AUDIO_BIND_STOLEN,
                                                      (void *)hook_audio_bind, (void **)&audio_bind_tramp};
    sound_trace_hook((unsigned char *)exe, &audio_bind_hook);
    unsigned char *post = (unsigned char *)GetProcAddress(exe, AK_POST_EVENT_NAME);
    if (post) ak_post_event_tramp = (ak_post_event_t)inline_hook(post, AK_POST_EVENT_STOLEN, (void *)hook_ak_post_event);
    fireteam_log("sound trace: wwise PostEvent %s", ak_post_event_tramp ? "hooked" : "not hooked");
    post = (unsigned char *)GetProcAddress(exe, AK_POST_EVENT_BY_NAME_NAME);
    if (post)
        ak_post_event_name_tramp =
            (ak_post_event_name_t)inline_hook(post, AK_POST_EVENT_BY_NAME_STOLEN, (void *)hook_ak_post_event_name);
    fireteam_log("sound trace: wwise PostEvent by name %s", ak_post_event_name_tramp ? "hooked" : "not hooked");
    sound_trace("trace armed in pid %lu", (unsigned long)GetCurrentProcessId());
    sound_trace_state = 1;
}

/* Pinned for the life of the process. The game keeps calling the hooks this
   DLL installs, and a UE4SS mod reload (Ctrl+R) closes the Lua state that
   loaded it, which unloaded the code under them: the host crashed executing
   freed memory (two PCs, 2026-10-03). Pinned, a reload's package.loadlib
   finds the same module, statics and all, and the install guards skip a
   second install. */
#include "forge_doors_runtime.h"
#include "levitate_runtime.h"
#include "death_report_runtime.h"
#include "warfare_runtime.h"
#include "lifts_runtime.h"
#include "roster_runtime.h"
#include "voice_runtime.h"
#include "locations_runtime.h"
#include "spatial_runtime.h"
#include "bots_runtime.h"
#include "medals_runtime.h"
#include "content_watch.h"

/* Called by the Lobby's game-thread poll and immediately before an online
   action. A nil result means the game could not track installed content. */
__declspec(dllexport) int mjolnir_content_generation(void *L) {
    static ContentWatch watch;
    lc_frame frame;
    if (!lc_begin(&frame, L)) return 0;
    if (!watch.directory && !watch.failed && !content_start(&watch)) watch.failed = 1;
    if (content_poll(&watch)) lc_push_number(&frame, (double)watch.generation);
    else lc_push_nil(&frame);
    lc_end(&frame);
    return 1;
}

/* Lua: mjolnir_lobby_connection_get() -> the text mjolnir_lobby_connection
   writes to lobby_connection.txt. */
__declspec(dllexport) int mjolnir_lobby_connection_get(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char out[4600];
    lobby_connection_text(out, sizeof out);
    lc_push_text(&f, out);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_clipboard_set(text) -> true once `text` (UTF-8, under 2 KB) is
   on the Windows clipboard, nil when it could not be put there. For a game's
   share link (games.lua, Games.copy): Unreal gives Blueprint and Lua no
   clipboard, so this is the one way a button in the lobby can copy.

   The clipboard wants an owner window: emptied with none, it refuses the
   data that follows. The game's own window is not ours to name, so the owner
   is a message-only window of this thread, made on the first copy. */
#pragma comment(lib, "user32.lib")
#define CLIPBOARD_CAP 2048
__declspec(dllexport) int mjolnir_clipboard_set(void *L) {
    static char text[CLIPBOARD_CAP];
    static HWND owner;
    size_t length = 0;
    int done = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    if (lc_take_string(&f, 1, text, sizeof text, &length) && length > 0 && length < sizeof text) {
        int wide = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, text, (int)length, NULL, 0);
        HGLOBAL block = wide > 0 ? GlobalAlloc(GMEM_MOVEABLE, ((size_t)wide + 1) * sizeof(wchar_t)) : NULL;
        wchar_t *out = block ? (wchar_t *)GlobalLock(block) : NULL;
        if (out) {
            MultiByteToWideChar(CP_UTF8, 0, text, (int)length, out, wide);
            out[wide] = 0;
            GlobalUnlock(block);
            if (!owner || !IsWindow(owner))
                owner = CreateWindowExW(0, L"STATIC", NULL, 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
            /* One try: another program holding the clipboard is rare, and the
               game thread does not wait on it. The button says it failed. */
            if (owner && OpenClipboard(owner)) {
                done = EmptyClipboard() && SetClipboardData(CF_UNICODETEXT, block) != NULL;
                CloseClipboard();
            }
        }
        /* Set, the block is the clipboard's. */
        if (block && !done) GlobalFree(block);
    }
    if (done)
        lc_push_bool(&f, 1);
    else
        lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_audio_bind_to(world, subsystem) -> the reply text. */
__declspec(dllexport) int mjolnir_audio_bind_to(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    unsigned long long world = (unsigned long long)lc_take_integer(&f, 1, 0);
    unsigned long long subsystem = (unsigned long long)lc_take_integer(&f, 1, 0);
    struct text_out reply = {0};
    audio_bind_run(world, subsystem, &reply);
    lc_push_string(&f, reply.text, reply.n);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_hub_send(request) -> true once the call is under way, its
   reply to be taken with mjolnir_reply_take("hub_reply_<id>.txt"); nil for a
   request too long to take (the caller then uses hub_request.txt). */
#define HUB_SEND_CAP 65536
__declspec(dllexport) int mjolnir_hub_send(void *L) {
    static char text[HUB_SEND_CAP];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    if (!dir[0]) find_dir();
    if (lc_take_string(&f, 1, text, sizeof text, &length) && length < sizeof text) {
        hub_start(text, length, 1);
        lc_push_bool(&f, 1);
    } else {
        lc_push_nil(&f);
    }
    lc_end(&f);
    return 1;
}

/* true, or nil and why: what the two exports below return. */
static int push_started(lc_frame *f, const char *why) {
    if (!why) {
        lc_push_bool(f, 1);
        lc_end(f);
        return 1;
    }
    lc_push_nil(f);
    lc_push_text(f, why);
    lc_end(f);
    return 2;
}

/* Lua: mjolnir_looks_dir() -> the looks folder, made if need be, with its
   trailing backslash: where the game exports a picture to. nil when it has
   no usable path. */
__declspec(dllexport) int mjolnir_looks_dir(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char folder[MAX_PATH];
    looks_dir(folder, sizeof folder);
    if (folder[0]) lc_push_text(&f, folder); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_hub_upload("<id> PUT <path>", "<file name>") -> true once the
   call is under way, its reply to be taken with
   mjolnir_reply_take("hub_reply_<id>.txt"); or nil and why. The file is a PNG
   or JPEG of at most 4 MiB in the looks folder, sent as
   application/octet-stream (native/lobby/hub_exports.md). */
__declspec(dllexport) int mjolnir_hub_upload(void *L) {
    char request[1200], name[LOOK_NAME_CAP];
    size_t request_length = 0, name_length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    if (!dir[0]) find_dir();
    int given = lc_take_string(&f, 1, request, sizeof request, &request_length);
    given = lc_take_string(&f, 1, name, sizeof name, &name_length) && given;
    /* A longer string arrives cut, and one with a zero byte ends at it:
       neither is what the caller named. */
    const char *why = !given ? "an upload needs a request and a file name"
                      : strlen(request) != request_length || strlen(name) != name_length
                          ? "the request or the file name is too long"
                          : hub_upload_start(request, name);
    return push_started(&f, why);
}

/* Lua: mjolnir_look_render(id, png, jpg, thumb_jpg) -> true once under way,
   its reply taken like a hub call's; or nil and why. All three are plain names
   in the looks folder. */
__declspec(dllexport) int mjolnir_look_render(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    if (!dir[0]) find_dir();
    struct look_job *job = (struct look_job *)calloc(1, sizeof *job);
    const char *why = job ? NULL : "out of memory";
    if (job) {
        struct {
            char *text;
            size_t cap;
        } fields[4] = {{job->id, sizeof job->id},
                       {job->source, sizeof job->source},
                       {job->full, sizeof job->full},
                       {job->thumb, sizeof job->thumb}};
        for (int i = 0; i < 4; i++) {
            size_t length = 0;
            if (!lc_take_string(&f, 1, fields[i].text, fields[i].cap, &length) || strlen(fields[i].text) != length)
                why = "a render needs an id and three file names";
        }
        if (!why) why = look_render_check(job->id, job->source, job->full, job->thumb);
        HANDLE thread = why ? NULL : CreateThread(NULL, 0, look_worker, job, 0, NULL);
        if (thread) {
            CloseHandle(thread);
        } else {
            if (!why) why = "cannot start a thread";
            free(job);
        }
    }
    return push_started(&f, why);
}

/* Lua: mjolnir_request_put(name, text [, reply [, keep]]) -> true once the
   request is held for open_request, in place of writing the file `name`.
   `reply` claims the next reply of that name for the mailbox; `keep` serves
   every read until replaced. nil for a name that is not a plain file name or
   text over REQUEST_CAP (the caller then writes the file). */
__declspec(dllexport) int mjolnir_request_put(void *L) {
    static char text[REQUEST_CAP];
    char name[64], reply[64];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int named = lc_take_string(&f, 1, name, sizeof name, NULL);
    int have_text = lc_take_string(&f, 1, text, sizeof text, &length) && length < sizeof text;
    int claim = lc_take_string(&f, 1, reply, sizeof reply, NULL);
    int keep = lc_take_bool(&f, 1);
    for (const char *c = name; *c && named; c++)
        named = (*c >= '0' && *c <= '9') || (*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || *c == '_' ||
                *c == '.';
    char *copy = named && have_text && name[0] ? (char *)malloc(length ? length : 1) : NULL;
    if (!copy) {
        lc_push_nil(&f);
        lc_end(&f);
        return 1;
    }
    memcpy(copy, text, length);
    AcquireSRWLockExclusive(&mailbox_lock);
    struct memory_request *slot = NULL;
    for (int i = 0; i < REQUEST_SLOTS; i++) {
        struct memory_request *r = &requests[i];
        if (r->text && strcmp(r->name, name) == 0) {
            free(r->text);
            r->text = NULL;
        }
        if (!r->text && !slot) slot = r;
    }
    if (slot) {
        snprintf(slot->name, sizeof slot->name, "%s", name);
        slot->text = copy;
        slot->length = length;
        slot->keep = keep;
        copy = NULL;
        if (claim && reply[0]) {
            int placed = 0;
            for (int i = 0; i < 16 && !placed; i++)
                if (strcmp(reply_claims[i], reply) == 0) placed = 1;
            for (int i = 0; i < 16 && !placed; i++)
                if (!reply_claims[i][0]) {
                    snprintf(reply_claims[i], sizeof reply_claims[i], "%s", reply);
                    placed = 1;
                }
        }
    }
    ReleaseSRWLockExclusive(&mailbox_lock);
    int held = copy == NULL;
    free(copy);
    /* A kept request replaces its file for good: delete the file, so an
       older match's copy can never be read in its place. */
    if (held && keep) {
        if (!dir[0]) find_dir();
        char path[MAX_PATH];
        snprintf(path, sizeof path, "%s%s", dir, name);
        DeleteFileA(path);
    }
    if (held) lc_push_bool(&f, 1); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_reply_claim(name) -> true: the next reply of that name goes to
   the mailbox (for an export that answers without a request, such as
   mjolnir_map_install_status). */
__declspec(dllexport) int mjolnir_reply_claim(void *L) {
    char name[64];
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int ok = lc_take_string(&f, 1, name, sizeof name, NULL) && name[0];
    if (ok) {
        AcquireSRWLockExclusive(&mailbox_lock);
        int placed = 0;
        for (int i = 0; i < 16 && !placed; i++)
            if (strcmp(reply_claims[i], name) == 0) placed = 1;
        for (int i = 0; i < 16 && !placed; i++)
            if (!reply_claims[i][0]) {
                snprintf(reply_claims[i], sizeof reply_claims[i], "%s", name);
                placed = 1;
            }
        ok = placed;
        ReleaseSRWLockExclusive(&mailbox_lock);
    }
    if (ok) lc_push_bool(&f, 1); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_reply_take(name) -> true and the reply (nil while there is
   none yet). The copy is made and the lock released before anything is
   pushed: a Lua error inside a push never returns here. */
__declspec(dllexport) int mjolnir_reply_take(void *L) {
    char name[64];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char *text = lc_take_string(&f, 1, name, sizeof name, NULL) ? mailbox_take(name, &length) : NULL;
    lc_push_bool(&f, 1);
    if (text) lc_push_string(&f, text, length); else lc_push_nil(&f);
    free(text);
    lc_end(&f);
    return 2;
}

/* Lua: mjolnir_net_note(text) -> true when written. A `net:` line from
   MJOLNIRLobby into fireteam.log, beside the Party lines (net_stats.h):
   each player's ping as the game measures it (#498). At most one line in
   five seconds and 1,000 characters (cut, not dropped: sixteen players with
   32-character names come to about 700), so a script cannot flood the log. */
__declspec(dllexport) int mjolnir_net_note(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    char text[1001];
    size_t length = 0;
    int ok = lc_take_string(&f, 1, text, sizeof text, &length);
    static DWORD last;
    DWORD now = GetTickCount();
    int written = 0;
    if (ok && text[0] && (!last || now - last >= 5000)) {
        last = now;
        for (char *c = text; *c; c++)
            if (*c == '\r' || *c == '\n') *c = ' ';
        fireteam_log("net: %s", text);
        written = 1;
    }
    lc_push_bool(&f, written);
    lc_end(&f);
    return 1;
}

/* Lua: mjolnir_team_want(team) -> "on", or why a lobby team cannot reach
   the host (teams_install). team: 0 red, 1 blue, anything else none (a
   free-for-all, or no lobby team). MJOLNIRLobby calls it whenever this
   machine's lobby team changes. */
__declspec(dllexport) int mjolnir_team_want(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long asked = lc_take_integer(&f, 1, -1);
    LONG want = asked == 0 || asked == 1 ? (LONG)asked : -1;
    LONG was = InterlockedExchange(&teams_wanted, want);
    const char *state = teams_install();
    if (was != want)
        fireteam_log("teams: this machine's lobby team is %s (%s)", want < 0 ? "none" : want ? "blue" : "red", state);
    lc_push_string(&f, state, strlen(state));
    lc_end(&f);
    return 1;
}

/* Implemented by the lobby build of the local gameplay input reader. */
const char *split_pad_enable(int on);

/* Lua: mjolnir_split_pad(true) renews keyboard + controller routing for a
   managed pair. A lone pad already in Windows' second slot needs no move. */
__declspec(dllexport) int mjolnir_split_pad(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int on = lc_take_bool(&f, 1);
    const char *why = NULL;
    if (on && (!is_cu5_exe() || !is_cu5_sim())) {
        why = "unsupported game build";
        on = 0;
    }
    if (on) {
        XINPUT_CAPABILITIES caps;
        if (XInputGetCapabilities(0, 0, &caps) == ERROR_DEVICE_NOT_CONNECTED &&
            XInputGetCapabilities(1, 0, &caps) == ERROR_SUCCESS) on = 0;
    }
    const char *error = split_pad_enable(on);
    if (!why) why = error;
    lc_push_bool(&f, !why);
    if (why) lc_push_text(&f, why);
    lc_end(&f);
    return why ? 2 : 1;
}


#include "menu_input.h"

/* Lua: mjolnir_jip_held() -> whether a joined world is held (held_flag). */
__declspec(dllexport) int mjolnir_jip_held(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    lc_push_bool(&f, InterlockedCompareExchange(&jip_held_on, 0, 0) != 0);
    lc_end(&f);
    return 1;
}

/* --- The one-time code searches' worker -------------------------------------

   One thread, started on the DLL's first call (mjolnir_scans_start when the
   mod loads; find_dir from any other export), runs every search below once
   and publishes each answer with Interlocked operations: the exe's first,
   then the simulation DLL's once it has loaded. It only reads code. The
   callers make their patches and hooks on their own threads, as before:

   - mjolnir_fireteam_open and the first keep_lobby (the game thread, five
     seconds after the mod loads) ask scan_get for the exe's;
   - mjolnir_jip_tick (the game thread, once a second) waits for the whole
     set (scans_ready_all) and tries again the next second;
   - tracker_teams_tick (the simulation thread) waits for its own answer;
   - anything else asks scan_get, which waits for the worker if it is still
     running (it is done a second or so after startup, long before a match)
     and searches on the caller's thread only if the worker never got there.

   scan_get checks the bytes again before it answers: a search made at
   startup must not hand out a function something has hooked since. */
#define SIM_DLL "HaloSimulation_tag_release.dll"
#define SCAN_WAIT_MS 10000

struct scan {
    const char *name;
    int exe; /* 1: the game exe; 0: the simulation DLL */
    const unsigned char *pattern, *mask;
    size_t length;
    const unsigned char *pattern2, *mask2;
    size_t length2;
    int store; /* 0: both builds; STORE_STEAM or STORE_XBOX: only that one's exe has it */
    unsigned char *volatile at; /* the one match, or NULL */
    volatile LONG hits;
    volatile LONG done;
};

#define STORE_STEAM 1
#define STORE_XBOX 2
#define SCAN_SIM(id, name, pattern, mask) [id] = {name, 0, pattern, mask, sizeof pattern, NULL, NULL, 0, 0, NULL, 0, 0}
#define SCAN_EXE(id, name, pattern, mask) [id] = {name, 1, pattern, mask, sizeof pattern, NULL, NULL, 0, 0, NULL, 0, 0}
#define SCAN_SIM2(id, name, pat1, msk1, pat2, msk2) \
    [id] = {name, 0, pat1, msk1, sizeof pat1, pat2, msk2, sizeof pat2, 0, NULL, 0, 0}
#define SCAN_EXE2(id, name, pat1, msk1, pat2, msk2) \
    [id] = {name, 1, pat1, msk1, sizeof pat1, pat2, msk2, sizeof pat2, 0, NULL, 0, 0}
#define SCAN_STORE(id, store, name, pattern, mask) [id] = {name, 1, pattern, mask, sizeof pattern, NULL, NULL, 0, store, NULL, 0, 0}
static struct scan scans[SCAN_COUNT] = {
    SCAN_STORE(SCAN_PRESENCE, STORE_STEAM, "presence session literals", PRESENCE, PRESENCE_MASK),
    SCAN_STORE(SCAN_ONLINE_TICK, STORE_STEAM, "OnlineTick", ONLINE_TICK, NULL),
    SCAN_STORE(SCAN_GDK_INVITE, STORE_XBOX, "GDK invite handler", GDK_INVITE, GDK_INVITE_MASK),
    SCAN_STORE(SCAN_GDK_TICK, STORE_XBOX, "GDK subsystem tick", GDK_TICK, GDK_TICK_MASK),
    SCAN_EXE(SCAN_LEAVE_SESSION, "LeaveSession", LEAVE_SESSION, NULL),
    SCAN_EXE(SCAN_EAC_DISABLED, "EAC-disabled error call", EAC_DISABLED_PRELUDE, EAC_DISABLED_MASK),
    SCAN_EXE2(SCAN_SOLO_SESSION, "SetSessionRunning branch", SOLO_SESSION_BRANCH, SOLO_SESSION_MASK,
              SOLO_SESSION_BRANCH_CU5, SOLO_SESSION_MASK_CU5),
    SCAN_EXE2(SCAN_PRE_LOGIN, "PreLogin", PRE_LOGIN, NULL, PRE_LOGIN_CU5, NULL),
    SCAN_EXE2(SCAN_PAWN_BEGIN_PLAY, "pawn BeginPlay", PAWN_BEGIN_PLAY, NULL,
              PAWN_BEGIN_PLAY_CU5, PAWN_BEGIN_PLAY_MASK_CU5),
    SCAN_EXE(SCAN_NOTIFY_BEGIN_PLAY, "world NotifyBeginPlay", NOTIFY_BEGIN_PLAY_BODY, NULL),
    SCAN_EXE(SCAN_PRE_CLIENT_TRAVEL, "PreClientTravel", PRE_CLIENT_TRAVEL, NULL),
    SCAN_EXE(SCAN_EXE_OBJECT_PLAY, "exe object play", EXE_OBJECT_PLAY, NULL),
    SCAN_EXE(SCAN_TRACKER_TEST, "motion tracker's team test", TRACKER_TEST, NULL),
    SCAN_SIM(SCAN_SIM_SEND, "simulation send", SIM_SEND, NULL),
    SCAN_SIM2(SCAN_MAIN_TICK, "main tick", MAIN_TICK, NULL, MAIN_TICK_CU5, NULL),
    SCAN_SIM2(SCAN_MAIN_TICK_PATCHED, "main tick (patched)", MAIN_TICK_PATCHED, MAIN_TICK_PATCHED_MASK,
              MAIN_TICK_PATCHED_CU5, MAIN_TICK_PATCHED_MASK_CU5),
    SCAN_SIM(SCAN_LIFE_CYCLE, "life-cycle request", LIFE_CYCLE_REQUEST, LIFE_CYCLE_REQUEST_MASK),
    SCAN_SIM2(SCAN_SIM_SESSIONS, "simulation sessions", SIM_SESSIONS, SIM_SESSIONS_MASK,
              SIM_SESSIONS_CU5, SIM_SESSIONS_MASK_CU5),
    SCAN_SIM2(SCAN_PUBLISH_AT, "players-list publish", PUBLISH_AT, NULL, PUBLISH_AT_CU5, NULL),
    SCAN_SIM(SCAN_PLAYER_NEW, "player-new", PLAYER_NEW, PLAYER_NEW_MASK),
    SCAN_SIM(SCAN_MACHINES_UPDATE, "machine table update", MACHINES_UPDATE, NULL),
    SCAN_SIM(SCAN_MACHINE_ID, "machine id", MACHINE_ID, NULL),
    SCAN_SIM2(SCAN_GAME_END, "match end", GAME_END, NULL, GAME_END_CU5, NULL),
    SCAN_SIM(SCAN_END_CHECK, "end-of-match test", END_CHECK, NULL),
    SCAN_SIM(SCAN_HS_EVALUATE, "script evaluator", HS_EVALUATE, HS_EVALUATE_MASK),
    SCAN_SIM2(SCAN_AI_PLACE_GATE, "ai_place gate", AI_PLACE_GATE, AI_PLACE_GATE_MASK,
              AI_PLACE_GATE_CU5, AI_PLACE_GATE_MASK_CU5),
    SCAN_SIM(SCAN_TAG_TABLE_STORE, "tag table's store", TAG_TABLE_STORE, TAG_TABLE_STORE_MASK),
    SCAN_SIM(SCAN_SEGMENT_DECODE, "segment decode", SEGMENT_DECODE, SEGMENT_DECODE_MASK),
    SCAN_SIM(SCAN_AI_UNIT_TEAM, "unit team store", AI_UNIT_TEAM, NULL),
    SCAN_SIM(SCAN_LIFT_SET_VELOCITY, "object_set_velocity", LIFT_SET_VELOCITY, LIFT_SET_VELOCITY_MASK),
    SCAN_EXE(SCAN_LG_ADD, "world tracker add", LG_ADD, NULL),
    SCAN_EXE2(SCAN_LG_REMOVE, "world tracker remove", LG_REMOVE, NULL, LG_REMOVE_CU5, NULL),
    SCAN_EXE(SCAN_LG_WALK, "world tracker update pass", LG_WALK, NULL),
    SCAN_EXE2(SCAN_LG_WALK5, "world tracker slot-5 pass", LG_WALK5, NULL, LG_WALK5_CU5, NULL),
    SCAN_EXE(SCAN_ENDPOINT_DESTROYED, "endpoint destroyed handler", HE_DESTROYED, HE_DESTROYED_MASK),
    SCAN_SIM2(SCAN_CHANNEL_CLOSE, "channel close", CHANNEL_CLOSE, NULL, CHANNEL_CLOSE_CU5, NULL),
    SCAN_SIM2(SCAN_PROPS_REG, "session message table", PROPS_REG, PROPS_REG_MASK, PROPS_REG_CU5, PROPS_REG_MASK),
    SCAN_SIM(SCAN_VIEW_SET_MODE, "view mode setter", VIEW_SET_MODE, NULL),
    SCAN_SIM(SCAN_VIEW_KILL, "view kill", VIEW_KILL, NULL),
    SCAN_SIM(SCAN_MV_BUILD, "variant build from the scenario", MV_BUILD, MV_BUILD_MASK),
    SCAN_SIM(SCAN_DEATH_GATE, "death report's mode test", DEATH_GATE, NULL),
    SCAN_SIM(SCAN_DEATH_RECORD, "attacker record", DEATH_RECORD, DEATH_RECORD_MASK),
};
#undef SCAN_SIM
#undef SCAN_EXE
#undef SCAN_SIM2
#undef SCAN_EXE2
#undef SCAN_STORE
/* A mask shorter than its pattern would be read past its end. */
typedef char presence_mask_fits[sizeof PRESENCE_MASK == sizeof PRESENCE ? 1 : -1];
typedef char solo_session_mask_fits[sizeof SOLO_SESSION_MASK == sizeof SOLO_SESSION_BRANCH &&
                                    sizeof SOLO_SESSION_MASK_CU5 == sizeof SOLO_SESSION_BRANCH_CU5 ? 1 : -1];
typedef char pawn_begin_play_cu5_mask_fits[sizeof PAWN_BEGIN_PLAY_MASK_CU5 == sizeof PAWN_BEGIN_PLAY_CU5 ? 1 : -1];

static volatile LONG scans_state; /* 0 not started, 1 running, 2 finished, -1 no worker */

/* Search for `s` here and publish the answer; 0 while its module is not loaded. */
static int scan_one(struct scan *s) {
    unsigned char *base = (unsigned char *)GetModuleHandleA(s->exe ? NULL : SIM_DLL);
    if (!base) return 0;
    const unsigned char *pat = s->pattern;
    const unsigned char *mask = s->mask;
    size_t len = s->length;
    if (s->pattern2 && (s->exe ? is_cu5_exe() : is_cu5_sim())) {
        pat = s->pattern2;
        mask = s->mask2;
        len = s->length2;
    }
    int hits;
    unsigned char *at = find_in_module(base, pat, mask, len, 1, &hits);
    InterlockedExchange(&s->hits, hits);
    InterlockedExchangePointer((void *volatile *)&s->at, at);
    InterlockedExchange(&s->done, 1);
    return 1;
}

/* The functions the mod's start hooks through vtables, worked out from their
   code as each hook does, and their slots in the exe's read-only data, in
   one pass (find_vtable_slot, swap_vtable_slots). A function worked out
   wrongly here is only looked up the slow way. */
static int vtable_fns_find(void) {
    void *fns[VTABLE_FNS];
    int n = 0;
    unsigned char *at;
    if ((at = scans[SCAN_ONLINE_TICK].at)) fns[n++] = at - sizeof ONLINE_TICK_PROLOGUE;
    if ((at = scans[SCAN_GDK_TICK].at)) fns[n++] = at;
    if ((at = scans[SCAN_LEAVE_SESSION].at)) fns[n++] = at - LEAVE_SESSION_BODY;
    if ((at = scans[SCAN_PRE_LOGIN].at)) {
        fns[n++] = at;
        /* The stock PreLogin it calls: rel32 at the call site. */
        if (is_cu5_exe()) {
            fns[n++] = at + PRE_LOGIN_CALL_CU5 + 5 + *(int *)(at + PRE_LOGIN_CALL_CU5 + 1);
        } else {
            fns[n++] = at + sizeof PRE_LOGIN + 4 + *(int *)(at + sizeof PRE_LOGIN);
        }
    }
    if ((at = scans[SCAN_PAWN_BEGIN_PLAY].at)) fns[n++] = at;
    if ((at = scans[SCAN_NOTIFY_BEGIN_PLAY].at)) fns[n++] = at - NOTIFY_BEGIN_PLAY_BODY_AT;
    if ((at = scans[SCAN_PRE_CLIENT_TRAVEL].at)) fns[n++] = at;
    if (!n) return 0;
    unsigned char *base = (unsigned char *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    unsigned char *image_end = base + nt->OptionalHeader.SizeOfImage;
    IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (int k = 0; k < n; k++) vtable_fns[k].fn = fns[k];
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++, s++) {
        if (s->Characteristics & (IMAGE_SCN_MEM_EXECUTE | IMAGE_SCN_MEM_WRITE)) continue;
        void **p = (void **)(base + s->VirtualAddress), **end = (void **)(base + s->VirtualAddress + s->Misc.VirtualSize);
        for (; p < end; p++) {
            unsigned char *v = (unsigned char *)*p;
            if (v < base || v >= image_end) continue;
            for (int k = 0; k < n; k++) {
                struct vtable_fn *f = &vtable_fns[k];
                if (v != f->fn) continue;
                if (f->count < VTABLE_FN_SLOTS) f->slot[f->count] = p;
                f->count++;
            }
        }
    }
    InterlockedExchange(&vtable_fns_count, n);
    return n;
}

/* Whether `s` is this build's: the Xbox app's exe imports the GDK build of
   PlayFab's DLL (xbox_build). A search left out here is still made, on the
   caller's thread, if anything asks for it. */
static int scan_for_this_build(const struct scan *s) {
    return !s->store || s->store == (xbox_build() ? STORE_XBOX : STORE_STEAM);
}

static DWORD WINAPI scans_worker(void *unused) {
    (void)unused;
    /* The exe's first: the mod's start asks for them, and the simulation DLL
       may load after this DLL's first call. */
    LONGLONG started = qpc_now();
    for (int i = 0; i < SCAN_COUNT; i++)
        if (scans[i].exe && scan_for_this_build(&scans[i]) && !InterlockedCompareExchange(&scans[i].done, 0, 0))
            scan_one(&scans[i]);
    double exe_ms = qpc_ms(started);
    started = qpc_now();
    int vtable_fns_found = vtable_fns_find();
    double vtable_ms = qpc_ms(started);
    while (!GetModuleHandleA(SIM_DLL)) Sleep(100);
    started = qpc_now();
    for (int i = 0; i < SCAN_COUNT; i++)
        if (scan_for_this_build(&scans[i]) && !InterlockedCompareExchange(&scans[i].done, 0, 0)) scan_one(&scans[i]);
    double sim_ms = qpc_ms(started);
    InterlockedExchange(&scans_state, 2);
    /* The patched main tick is the other form of the main tick, counted with it. */
    int found = 0, wanted = 0;
    char missing[384] = "";
    size_t at = 0;
    for (int i = 0; i < SCAN_COUNT; i++) {
        if (i == SCAN_MAIN_TICK_PATCHED || !scan_for_this_build(&scans[i])) continue;
        wanted++;
        if (scans[i].at || (i == SCAN_MAIN_TICK && scans[SCAN_MAIN_TICK_PATCHED].at)) found++;
        else if (at + 48 < sizeof missing)
            at += (size_t)snprintf(missing + at, sizeof missing - at, "%s%s (%ld)", at ? ", " : "", scans[i].name,
                                   scans[i].hits);
    }
    fireteam_log("scans: %d of %d code searches matched once on a worker thread: the exe's in %.0f ms, %d hooked "
                 "functions' vtable slots in %.0f ms, the simulation DLL's in %.0f ms%s%s",
                 found, wanted, exe_ms, vtable_fns_found, vtable_ms, sim_ms, missing[0] ? "; not found: " : "", missing);
    return 0;
}

static void scans_start(void) {
    if (InterlockedCompareExchange(&scans_state, 1, 0) != 0) return;
    HANDLE thread = CreateThread(NULL, 0, scans_worker, NULL, 0, NULL);
    if (!thread) {
        /* Every search then happens where it is asked for, as before. */
        DWORD error = GetLastError();
        InterlockedExchange(&scans_state, -1);
        fireteam_log("scans: no worker thread (%lu); code searches run where they are needed", error);
        return;
    }
    CloseHandle(thread);
}

/* Whether search `id` has an answer (found or not). */
static int scan_ready(int id) {
    return InterlockedCompareExchange(&scans[id].done, 0, 0) != 0 || InterlockedCompareExchange(&scans_state, 0, 0) < 0;
}

/* Whether every search has an answer, or there is no worker to wait for. */
static int scans_ready_all(void) {
    LONG state = InterlockedCompareExchange(&scans_state, 0, 0);
    return state == 2 || state < 0;
}

/* The one place search `id` matched, or NULL; *hits as find_in_module gives
   it. Waits for the worker's answer to this one search while it runs. */
static unsigned char *scan_get(int id, int *hits) {
    struct scan *s = &scans[id];
    scans_start();
    if (!InterlockedCompareExchange(&s->done, 0, 0)) {
        if (InterlockedCompareExchange(&scans_state, 0, 0) == 1) {
            LONGLONG started = qpc_now();
            while (!InterlockedCompareExchange(&s->done, 0, 0) && InterlockedCompareExchange(&scans_state, 0, 0) == 1 &&
                   qpc_ms(started) < SCAN_WAIT_MS)
                Sleep(1);
            fireteam_log("scans: waited %.0f ms for the worker's %s", qpc_ms(started), s->name);
        }
        if (!InterlockedCompareExchange(&s->done, 0, 0) && scan_one(s))
            fireteam_log("scans: %s searched on the caller's thread", s->name);
    }
    int done = InterlockedCompareExchange(&s->done, 0, 0) != 0;
    unsigned char *at = done ? s->at : NULL;
    int count = done ? (int)s->hits : 0;
    if (at) {
        const unsigned char *pat = s->pattern;
        const unsigned char *mask = s->mask;
        size_t len = s->length;
        if (s->pattern2 && (s->exe ? is_cu5_exe() : is_cu5_sim())) {
            pat = s->pattern2;
            mask = s->mask2;
            len = s->length2;
        }
        for (size_t k = 0; k < len; k++)
            if ((!mask || mask[k]) && at[k] != pat[k]) {
                fireteam_log("scans: the %s at %p has changed since the search; left alone", s->name, (void *)at);
                at = NULL;
                count = 0;
                break;
            }
    }
    if (hits) *hits = count;
    return at;
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        HMODULE pinned;
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (LPCWSTR)h, &pinned);
    }
    return TRUE;
}
