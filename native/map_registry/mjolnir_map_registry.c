// MJOLNIR Map Registry — a short-name resolver for maps the shipped
// AssetRegistry does not know.
//
// Why this exists (docs/new_scenario_loading.md, "The world gate"):
//
//   The campaign flow starts a mission by travelling to the SHORT name of the
//   row's Unreal world ("B40?SeamlessTravel?ScenarioName=B40..."). In
//   UEngine::Browse, MakeSureMapNameIsValid turns a short name into a package
//   path by asking the AssetRegistry for the first package with that name —
//   IAssetRegistry::GetFirstPackageByName — and only a long path (one with a
//   '/') goes to FPackageName::DoesPackageExist and the IoStore. The registry
//   is loaded once at boot from Meteorite/AssetRegistry.bin, so a world that
//   ships in a mod container is never found, and the travel is refused before
//   any container is asked. Verified on CU4 with call-site probes: the flow's
//   own tag gate passes, travel is requested, and the registry answers "none".
//
// What it does:
//
//   Wraps GetFirstPackageByName (virtual slot 30 of the IAssetRegistry the
//   AssetRegistry module's Get() returns). When the registry misses, the name
//   is looked up among the .umap files listed by the directory indexes of the
//   .utoc containers in Meteorite/Content/Paks — the UE-style layout
//   `mjolnir level bake --standalone --world` writes — and the package path is
//   returned as an FName built the way the engine builds one. Shipped maps
//   never reach the fallback, so nothing else changes.
//
// For converted multiplayer maps, mjolnir_megalo_on / _off switch the next
// map load to Reach's Megalo engine (docs/re/megalo_engine.md). The switch
// relaxes the campaign flow's map-variant requirement, keeps the map variant
// across the start-up zone switch, loads the game mode installed by
// mjolnir_megalo_variant and keeps respawns on player starts. mjolnir_forge_on
// uses the same changes with the sandbox engine (docs/re/forge_engine.md).
// The CU4 exit fix stays in place even with the switch off so the game can
// quit from inside a multiplayer match. Each site is checked for the exact
// shipped or patched bytes first. In team games the registry also
// makes the simulation give every Spartan Mk V Classic
// (mjolnir_team_armor_on / _off), so team colours show on everyone.
//
// The mjolnir_helmet_* exports let a player wear the helmet of another armour
// set, on every machine that has this DLL (helmet_exports.md).
//
// The exe and simulation have separate build profiles, selected by their
// PE timestamps. Steam and the Xbox app ship different exes of CU4 but
// share the same simulation patch sites (docs/game_pass.md).
// Loaded by mods/MJOLNIRLevelLoader/Scripts/main.lua with package.loadlib.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <io.h>
#include <fcntl.h>
#include "../lobby/lua_channel.h"
#include "helmet_core.h"
#include "shield_reader.h"

// The exe's addresses, one set per build. The Game Pass set was found from the
// Steam one by native/signatures/port_rvas.py (every function matches
// instruction for instruction; each global is read back from the code that
// uses it).
typedef struct {
    uint32_t timestamp;
    const char *name;
    // FModuleManager& FModuleManager::Get()
    uint32_t module_manager_get;
    // IModuleInterface* FModuleManager::GetModule(FName)
    uint32_t module_manager_get_module;
    // Hash of a name view, as the FName constructor wants it.
    uint32_t name_hash;
    // FName construction from a name view: (FName* out, view*, EFindName, hash)
    uint32_t name_make;
    uint32_t mount_pak_delegate, mount_pak_handler;
    uint32_t unmount_pak_delegate, unmount_pak_handler;
    uint32_t gmalloc;
    uint32_t levels_glue_get, levels_glue_add_row;
    uint32_t campaign_scenario_list;
    uint32_t row_size;
    uint32_t row_telemetry_title;
    uint32_t row_description;
    uint32_t row_preview_image;
} exe_profile_t;

static const exe_profile_t exe_profiles[] = {
    {0x8a03f777u, "Steam CU4", 0x36D29F0u, 0x36D3540u, 0x3709650u, 0x36FCC60u, 0xD349040u, 0x4694C00u, 0xD349248u,
     0x4694CC0u, 0xD4B7428u, 0x7B7DFC0u, 0x7BAC140u, 0x40u, 176u, 0u, 96u, 112u},
    {0x3d94a571u, "Game Pass CU4", 0x32EBF10u, 0x32ECA60u, 0x33214B0u, 0x3316080u, 0xC31C940u, 0x4239420u, 0xC31CB48u,
     0x42394E0u, 0xC47DF60u, 0x7749E60u, 0x7777F20u, 0x40u, 176u, 0u, 96u, 112u},
    {0x8b756d3eu, "Steam CU5", 0x38491d0u, 0x3849d20u, 0x387fcb0u, 0x3873620u, 0xd9be380u, 0x480b740u, 0xd9be588u,
     0x480b800u, 0xdb2d9e8u, 0x7defba0u, 0x7e0d870u, 0x30u, 192u, 96u, 112u, 128u},
    {0x0d7796c2u, "Steam CU5 27436018", 0x3848f80u, 0x3849ad0u, 0x387fa60u, 0x38733d0u, 0xd9bf380u, 0x480b900u, 0xd9bf588u,
     0x480b9c0u, 0xdb2e9a8u, 0x7df0410u, 0x7e0e0e0u, 0x30u, 192u, 96u, 112u, 128u},
    {0xf254a089u, "Game Pass CU5 1174353", 0x34039d0u, 0x3404520u, 0x3438e40u, 0x342dd70u, 0xc936e00u, 0x43509b0u,
     0xc937008u, 0x4350a70u, 0xca995a0u, 0x79511b0u, 0x796ee80u, 0x30u, 192u, 96u, 112u, 128u},
};

// IModuleInterface: 8 virtuals; FAssetRegistryModule::Get() is the ninth.
#define MODULE_SLOT_GET 8
// IAssetRegistry::GetFirstPackageByName(FStringView) — FName returned
// through a hidden pointer.
#define REGISTRY_SLOT_FIRST_PACKAGE 30

#define MAX_MAPS 8192
#define MAX_PATH_CHARS 512

typedef struct {
    const wchar_t *data;
    int32_t len;
} string_view_t;

typedef struct {
    const wchar_t *ptr;
    int32_t len;
    uint8_t wide;
    uint8_t pad[3];
} name_view_t;

typedef void *(__fastcall *first_pkg_fn)(void *self, uint64_t *out, const string_view_t *name);
typedef void *(__fastcall *manager_get_fn)(void);
typedef void *(__fastcall *get_module_fn)(void *manager, uint64_t name);
typedef void *(__fastcall *module_get_fn)(void *module);
typedef uint64_t(__fastcall *name_hash_fn)(const wchar_t *str, void *tail);
typedef void(__fastcall *name_make_fn)(uint64_t *out, name_view_t *view, int find, uint64_t hash);

typedef struct {
    wchar_t leaf[128];
    wchar_t package[MAX_PATH_CHARS];
} map_entry_t;

static CRITICAL_SECTION g_cs;
static char g_log[MAX_PATH];
static char g_paks[MAX_PATH];
static uint8_t *g_base;
static void **g_vtable;
static first_pkg_fn g_orig;
static int g_hooked;
static map_entry_t g_maps[MAX_MAPS];
static int g_nmaps;
static long g_misses_logged;
static const exe_profile_t *g_exe;

// The running exe's profile, or NULL for a build we have no addresses for.
static const exe_profile_t *exe_profile(void) {
    if (g_exe) return g_exe;
    if (!g_base) g_base = (uint8_t *)GetModuleHandleA(NULL);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(g_base + ((IMAGE_DOS_HEADER *)g_base)->e_lfanew);
    for (size_t i = 0; i < sizeof exe_profiles / sizeof exe_profiles[0]; i++)
        if (exe_profiles[i].timestamp == nt->FileHeader.TimeDateStamp) g_exe = &exe_profiles[i];
    return g_exe;
}

static uint32_t exe_timestamp(void) {
    if (!g_base) g_base = (uint8_t *)GetModuleHandleA(NULL);
    return ((IMAGE_NT_HEADERS *)(g_base + ((IMAGE_DOS_HEADER *)g_base)->e_lfanew))->FileHeader.TimeDateStamp;
}

static void Log(const char *fmt, ...) {
    va_list ap;
    EnterCriticalSection(&g_cs);
    FILE *f = NULL;
    if (fopen_s(&f, g_log, "a") == 0 && f) {
        va_start(ap, fmt);
        vfprintf(f, fmt, ap);
        va_end(ap);
        fputc('\n', f);
        fclose(f);
    }
    LeaveCriticalSection(&g_cs);
}

// ----------------------------------------------------------------- FName

static uint64_t make_fname(const wchar_t *s) {
    name_view_t v;
    v.ptr = s;
    v.len = (int32_t)wcslen(s);
    v.wide = 0;
    for (int32_t i = 0; i < v.len; i++)
        if (s[i] >= 0x80) v.wide = 1;
    v.pad[0] = v.pad[1] = v.pad[2] = 0;  // the engine hashes the whole view
    uint64_t hash = ((name_hash_fn)(g_base + g_exe->name_hash))(s, &v.len);
    uint64_t out = 0;
    ((name_make_fn)(g_base + g_exe->name_make))(&out, &v, 1, hash);
    return out;
}

// ----------------------------------------------------------- the hook

static void *__fastcall hooked_first_package(void *self, uint64_t *out, const string_view_t *name) {
    void *r = g_orig(self, out, name);
    if (out[0] != 0 || !name || name->len <= 0 || name->len >= 127) return r;
    wchar_t leaf[128];
    memcpy(leaf, name->data, (size_t)name->len * sizeof(wchar_t));
    leaf[name->len] = 0;
    EnterCriticalSection(&g_cs);
    const wchar_t *package = NULL;
    for (int i = 0; i < g_nmaps; i++) {
        if (_wcsicmp(leaf, g_maps[i].leaf) == 0) {
            package = g_maps[i].package;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    if (package) {
        out[0] = make_fname(package);
        Log("%ls -> %ls (container map)", leaf, package);
    } else if (g_misses_logged < 50) {
        InterlockedIncrement(&g_misses_logged);
        Log("%ls -> not a shipped package and not in any container", leaf);
    }
    return r;
}

// --------------------------------------------- .utoc directory indexes

typedef struct {
    const uint8_t *p;
    size_t len;
    size_t pos;
    int bad;
} reader_t;

static uint32_t rd_u32(reader_t *r) {
    if (r->pos + 4 > r->len) {
        r->bad = 1;
        return 0;
    }
    uint32_t v;
    memcpy(&v, r->p + r->pos, 4);
    r->pos += 4;
    return v;
}

// FString: i32 length counting the terminator; negative = UTF-16.
static int rd_fstring(reader_t *r, wchar_t *out, size_t cap) {
    int32_t n = (int32_t)rd_u32(r);
    out[0] = 0;
    if (r->bad) return 0;
    if (n == 0) return 1;
    if (n < 0) {
        size_t chars = (size_t)(-n);
        if (r->pos + chars * 2 > r->len) {
            r->bad = 1;
            return 0;
        }
        size_t copy = chars < cap ? chars : cap - 1;
        memcpy(out, r->p + r->pos, copy * 2);
        out[copy] = 0;
        r->pos += chars * 2;
    } else {
        size_t chars = (size_t)n;
        if (r->pos + chars > r->len) {
            r->bad = 1;
            return 0;
        }
        size_t copy = chars < cap ? chars : cap - 1;
        for (size_t i = 0; i < copy; i++) out[i] = (wchar_t)r->p[r->pos + i];
        out[copy] = 0;
        r->pos += chars;
    }
    return 1;
}

static void add_map(const wchar_t *mount, const wchar_t *rel) {
    // Only worlds, only under a content root we can name. World Partition
    // cells (`<World>/_Generated_/<hash>.umap`, thousands per shipped
    // container) are never a travel target.
    size_t n = wcslen(rel);
    if (n < 6 || _wcsicmp(rel + n - 5, L".umap") != 0) return;
    if (wcsstr(rel, L"/_Generated_/") || _wcsnicmp(rel, L"_Generated_/", 12) == 0) return;
    wchar_t full[MAX_PATH_CHARS];
    if (swprintf(full, MAX_PATH_CHARS, L"%ls%ls", mount, rel) < 0) return;
    const wchar_t *root = NULL;
    const wchar_t *rest = NULL;
    static const struct {
        const wchar_t *prefix;
        const wchar_t *root;
    } ROOTS[] = {
        {L"../../../Meteorite/Content/", L"/Game/"},
        {L"../../../Engine/Content/", L"/Engine/"},
    };
    for (size_t i = 0; i < sizeof ROOTS / sizeof ROOTS[0]; i++) {
        size_t pl = wcslen(ROOTS[i].prefix);
        if (_wcsnicmp(full, ROOTS[i].prefix, pl) == 0) {
            root = ROOTS[i].root;
            rest = full + pl;
            break;
        }
    }
    if (!root) return;
    wchar_t package[MAX_PATH_CHARS];
    if (swprintf(package, MAX_PATH_CHARS, L"%ls%ls", root, rest) < 0) return;
    package[wcslen(package) - 5] = 0; // drop .umap
    const wchar_t *leaf = wcsrchr(package, L'/');
    leaf = leaf ? leaf + 1 : package;
    if (wcslen(leaf) >= 128) return;
    for (int i = 0; i < g_nmaps; i++)
        if (_wcsicmp(g_maps[i].package, package) == 0) return;
    if (g_nmaps >= MAX_MAPS) {
        static long warned;
        if (InterlockedIncrement(&warned) == 1) Log("map table full at %d; %ls and later worlds not indexed", MAX_MAPS, package);
        return;
    }
    wcscpy_s(g_maps[g_nmaps].leaf, 128, leaf);
    wcscpy_s(g_maps[g_nmaps].package, MAX_PATH_CHARS, package);
    g_nmaps++;
}

// FIoDirectoryIndexResource: mount point, directory entries {name, first
// child, next sibling, first file}, file entries {name, next file, user data},
// string table. Indexes are u32 with 0xffffffff for none.
static int walk_directory_index(const uint8_t *blob, size_t len, const char *toc_name) {
    reader_t r = {blob, len, 0, 0};
    wchar_t mount[MAX_PATH_CHARS];
    if (!rd_fstring(&r, mount, MAX_PATH_CHARS)) return 0;
    uint32_t ndirs = rd_u32(&r);
    if (r.bad || r.pos + (size_t)ndirs * 16 > len) return 0;
    const uint8_t *dirs = blob + r.pos;
    r.pos += (size_t)ndirs * 16;
    uint32_t nfiles = rd_u32(&r);
    if (r.bad || r.pos + (size_t)nfiles * 12 > len) return 0;
    const uint8_t *files = blob + r.pos;
    r.pos += (size_t)nfiles * 12;
    uint32_t nstrings = rd_u32(&r);
    if (r.bad || nstrings > 1000000) return 0;
    wchar_t **strings = (wchar_t **)calloc(nstrings, sizeof(wchar_t *));
    if (!strings) return 0;
    for (uint32_t i = 0; i < nstrings; i++) {
        wchar_t tmp[MAX_PATH_CHARS];
        if (!rd_fstring(&r, tmp, MAX_PATH_CHARS)) break;
        strings[i] = _wcsdup(tmp);
    }
    int added = 0;
    if (!r.bad && ndirs > 0) {
        // Iterative walk: (directory index, path prefix) pairs.
        typedef struct {
            uint32_t dir;
            wchar_t prefix[MAX_PATH_CHARS];
        } frame_t;
        frame_t *stack = (frame_t *)calloc(ndirs + 1, sizeof(frame_t));
        if (stack) {
            int sp = 0;
            stack[sp].dir = 0;
            stack[sp].prefix[0] = 0;
            sp++;
            int before = g_nmaps;
            while (sp > 0 && sp <= (int)ndirs) {
                frame_t f = stack[--sp];
                if (f.dir >= ndirs) continue;
                uint32_t d[4];
                memcpy(d, dirs + (size_t)f.dir * 16, 16);
                wchar_t path[MAX_PATH_CHARS];
                if (d[0] != 0xffffffffu && d[0] < nstrings && strings[d[0]])
                    swprintf(path, MAX_PATH_CHARS, L"%ls%ls/", f.prefix, strings[d[0]]);
                else
                    wcscpy_s(path, MAX_PATH_CHARS, f.prefix);
                uint32_t fi = d[3];
                uint32_t guard = 0;
                while (fi != 0xffffffffu && fi < nfiles && guard++ < nfiles) {
                    uint32_t e[3];
                    memcpy(e, files + (size_t)fi * 12, 12);
                    if (e[0] != 0xffffffffu && e[0] < nstrings && strings[e[0]]) {
                        wchar_t rel[MAX_PATH_CHARS];
                        if (swprintf(rel, MAX_PATH_CHARS, L"%ls%ls", path, strings[e[0]]) >= 0) add_map(mount, rel);
                    }
                    fi = e[1];
                }
                if (d[2] != 0xffffffffu && sp <= (int)ndirs) {
                    stack[sp].dir = d[2];
                    wcscpy_s(stack[sp].prefix, MAX_PATH_CHARS, f.prefix);
                    sp++;
                }
                if (d[1] != 0xffffffffu && sp <= (int)ndirs) {
                    stack[sp].dir = d[1];
                    wcscpy_s(stack[sp].prefix, MAX_PATH_CHARS, path);
                    sp++;
                }
            }
            added = g_nmaps - before;
            free(stack);
        }
    }
    for (uint32_t i = 0; i < nstrings; i++) free(strings[i]);
    free(strings);
    if (added) Log("%s: %d world(s) indexed", toc_name, added);
    return added;
}

// FIoStoreTocHeader (version 3): the directory index follows the chunk ids,
// offsets, compression blocks, method names and optional signatures.
static void index_toc(const char *path, const char *name) {
    FILE *f = NULL;
    if (fopen_s(&f, path, "rb") != 0 || !f) return;
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (size < 144) {
        fclose(f);
        return;
    }
    uint8_t *blob = (uint8_t *)malloc((size_t)size);
    if (!blob) {
        fclose(f);
        return;
    }
    size_t got = fread(blob, 1, (size_t)size, f);
    fclose(f);
    if (got != (size_t)size || memcmp(blob, "-==--==--==--==-", 16) != 0) {
        free(blob);
        return;
    }
    uint32_t u32[25];
    memcpy(u32, blob, sizeof u32);
    size_t header_size = u32[5];
    size_t entry_count = u32[6];
    size_t block_count = u32[7];
    size_t block_entry_size = u32[8];
    size_t method_count = u32[9];
    size_t method_length = u32[10];
    size_t dir_index_size = u32[12];
    uint8_t version = blob[16];
    uint8_t flags = blob[80];
    size_t perfect_hash_seeds = u32[21];
    size_t chunks_without_perfect_hash = u32[24];
    // chunk ids (12 each), offsets (10 each), then from toc version 4 the
    // perfect-hash seeds and from 5 the overflow list, then the blocks and
    // the compression method names.
    size_t pos = header_size + entry_count * 12 + entry_count * 10;
    if (version >= 4) pos += perfect_hash_seeds * 4;
    if (version >= 5) pos += chunks_without_perfect_hash * 4;
    pos += block_count * block_entry_size + method_count * method_length;
    if (flags & 0x04) { // signed
        if (pos + 4 <= (size_t)size) {
            uint32_t hash_size;
            memcpy(&hash_size, blob + pos, 4);
            pos += 4 + (size_t)hash_size * 2 + (size_t)hash_size * block_count;
        }
    }
    if ((flags & 0x08) && !(flags & 0x02) && dir_index_size > 0 && pos + dir_index_size <= (size_t)size)
        walk_directory_index(blob + pos, dir_index_size, name);
    free(blob);
}

static void index_paks(void) {
    char pattern[MAX_PATH];
    if (snprintf(pattern, MAX_PATH, "%s*.utoc", g_paks) < 0) return;
    WIN32_FIND_DATAA fd;
    HANDLE h = FindFirstFileA(pattern, &fd);
    if (h == INVALID_HANDLE_VALUE) {
        Log("no containers under %s", g_paks);
        return;
    }
    int tocs = 0;
    do {
        char path[MAX_PATH];
        if (snprintf(path, MAX_PATH, "%s%s", g_paks, fd.cFileName) > 0) {
            index_toc(path, fd.cFileName);
            tocs++;
        }
    } while (FindNextFileA(h, &fd));
    FindClose(h);
    Log("%d container(s) scanned, %d world(s) known", tocs, g_nmaps);
}

// --------------------------------------------------------------- setup

static void init_paths(void) {
    HMODULE me = NULL;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCSTR)&init_paths, &me);
    GetModuleFileNameA(me, g_log, MAX_PATH);
    char *p = strrchr(g_log, '\\');
    if (p) *(p + 1) = 0;
    strcat_s(g_log, MAX_PATH, "map_registry.log");

    // <game>/Meteorite/Binaries/Win64/<exe> -> <game>/Meteorite/Content/Paks/
    GetModuleFileNameA(NULL, g_paks, MAX_PATH);
    for (int i = 0; i < 3; i++) {
        p = strrchr(g_paks, '\\');
        if (p) *p = 0;
    }
    strcat_s(g_paks, MAX_PATH, "\\Content\\Paks\\");
}

static int swap_slot(void **slot, void *expect, void *replacement) {
    if (*slot != expect) return 0;
    DWORD old;
    if (!VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &old)) return 0;
    InterlockedExchangePointer(slot, replacement);
    VirtualProtect(slot, sizeof(void *), old, &old);
    return 1;
}

static BOOL CALLBACK init_once(PINIT_ONCE once, PVOID parameter, PVOID *context) {
    (void)once;
    (void)parameter;
    (void)context;
    InitializeCriticalSection(&g_cs);
    init_paths();
    return TRUE;
}

// Once, whichever thread is first: more than one mod loads this DLL.
static void ensure_init(void) {
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    InitOnceExecuteOnce(&once, init_once, NULL, NULL);
}

// Lua C function: returns 0 results. Idempotent.
__declspec(dllexport) int mjolnir_map_registry_open(void *L) {
    (void)L;
    ensure_init();
    if (g_hooked) {
        Log("already open");
        return 0;
    }
    if (!exe_profile()) {
        Log("refused: exe timestamp %08x is no build we have addresses for; the RVAs would be wrong", exe_timestamp());
        return 0;
    }
    Log("exe: %s", g_exe->name);
    uint64_t module_name = make_fname(L"AssetRegistry");
    void *manager = ((manager_get_fn)(g_base + g_exe->module_manager_get))();
    void *module = manager ? ((get_module_fn)(g_base + g_exe->module_manager_get_module))(manager, module_name) : NULL;
    if (!module) {
        Log("AssetRegistry module not found (manager %p)", manager);
        return 0;
    }
    void **module_vt = *(void ***)module;
    void *registry = ((module_get_fn)module_vt[MODULE_SLOT_GET])(module);
    if (!registry) {
        Log("AssetRegistry module has no registry");
        return 0;
    }
    g_vtable = *(void ***)registry;
    g_orig = (first_pkg_fn)g_vtable[REGISTRY_SLOT_FIRST_PACKAGE];
    index_paks();
    g_hooked = swap_slot(&g_vtable[REGISTRY_SLOT_FIRST_PACKAGE], (void *)g_orig, (void *)hooked_first_package);
    Log("registry %p vtable rva %llx: GetFirstPackageByName %s", registry,
        (unsigned long long)((uint8_t *)g_vtable - g_base), g_hooked ? "wrapped" : "NOT wrapped (slot changed?)");
    return 0;
}

// Re-read the containers (a map installed while the game runs).
__declspec(dllexport) int mjolnir_map_registry_rescan(void *L) {
    (void)L;
    if (!g_hooked) return 0;
    EnterCriticalSection(&g_cs);
    g_nmaps = 0;
    LeaveCriticalSection(&g_cs);
    index_paks();
    return 0;
}

// Lua C function, 0 results: whether worlds are in a container here, by the
// same lookup a travel takes (hooked_first_package). MJOLNIR Lobby asks
// before it offers or starts a map: a map listed in a maps.json whose
// containers are not in Paks (a leftover of `mjolnir level bake
// --install-test`) never travels. Its countdown runs, its world's name
// resolves nowhere, and the fireteam waits on MISSION SELECT (two PCs,
// 2026-11-07). `world_request.txt`: one world name per line (a map's code;
// its world is /Game/Levels/Halo1/Solo/<CODE>/<CODE>). `world_reply.txt`:
// `ok`, then `<name> 1` or `<name> 0` for each name; `error <why>` while
// there is no index to ask, which the lobby takes as "cannot say".
static void native_path(const char *file, char *out, size_t cap);
// A call from mjolnir_map_call: the request comes from its argument and the
// reply goes back as its result, instead of `<x>_request.txt` and
// `<x>_reply.txt` beside this DLL. On a PC with Windows Defender's real-time
// scan, opening a file a moment after it was written waits ~5 ms for the
// scan, and each of these was read straight after it was written. Only the
// game thread calls these, one at a time.
static struct {
    int active;
    const char *request;      // the request file the call stands in for
    const char *text;
    size_t length;
    char reply[32768];        // what write_reply was given
    size_t reply_length;
    int replied;
} g_call;

static void write_reply(const char *file, const char *text);

// A read-only stream over memory: an anonymous pipe holding the text, so a
// parser written for a file reads it unchanged (the text fits the pipe's
// buffer, so the write never waits).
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

static void native_path(const char *file, char *out, size_t cap);

// The request `file`: mjolnir_map_call's argument, or the file beside this DLL.
static FILE *open_request(const char *file) {
    if (g_call.active && strcmp(g_call.request, file) == 0) return memory_stream(g_call.text, g_call.length);
    char path[MAX_PATH];
    native_path(file, path, sizeof path);
    FILE *f = NULL;
    if (fopen_s(&f, path, "rb") != 0) return NULL;
    return f;
}

__declspec(dllexport) int mjolnir_worlds_known(void *L) {
    (void)L;
    ensure_init();
    if (!g_hooked || g_nmaps == 0) {
        write_reply("world_reply.txt", g_hooked ? "error no world is indexed" : "error the world index is not open");
        return 0;
    }
    FILE *in = open_request("world_request.txt");
    if (!in) {
        write_reply("world_reply.txt", "error no world_request.txt");
        return 0;
    }
    static char out[32768];
    size_t used = (size_t)snprintf(out, sizeof out, "ok\n");
    char line[160];
    while (fgets(line, sizeof line, in)) {
        size_t n = strlen(line);
        while (n && (line[n - 1] == '\n' || line[n - 1] == '\r' || line[n - 1] == ' ')) line[--n] = 0;
        if (!n || n >= 128) continue;
        int name_ok = 1;
        for (size_t i = 0; i < n; i++) {
            char c = line[i];
            if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_')) name_ok = 0;
        }
        if (!name_ok) continue;
        wchar_t leaf[128];
        if (!MultiByteToWideChar(CP_UTF8, 0, line, -1, leaf, 128)) continue;
        int known = 0;
        EnterCriticalSection(&g_cs);
        for (int i = 0; i < g_nmaps && !known; i++) known = _wcsicmp(leaf, g_maps[i].leaf) == 0;
        LeaveCriticalSection(&g_cs);
        int wrote = snprintf(out + used, sizeof out - used, "%s %d\n", line, known);
        if (wrote < 0 || (size_t)wrote >= sizeof out - used) break;
        used += (size_t)wrote;
    }
    fclose(in);
    write_reply("world_reply.txt", out);
    return 0;
}

// ------------------------------------------------- mounting a map live
//
// A map downloaded while the game runs (docs/live_map_install.md): its
// containers are mounted the way the engine mounts a chunk it downloads, by
// FCoreDelegates::MountPak, which FPakPlatformFile binds at startup to
// HandleMountPakDelegate(const FString&, int32 order). That mounts the .pak,
// then its .utoc/.ucas sibling with the IoDispatcher and the package store
// (whose container list it flags for an update), then fires
// OnPakFileMounted, so it is the whole of what boot does for one file.
//
// The delegate's storage is a pointer to its bound instance: vtable, handle
// at +0x10, the FPakPlatformFile at +0x18, the method at +0x20 (CU4
// FUN_144690200 binds it; the method is checked before it is called).

// FCoreDelegates::MountPak (TDelegate inline storage: instance pointer)
// FPakPlatformFile::HandleMountPakDelegate

typedef struct {
    wchar_t *data;
    int32_t num;
    int32_t max;
} fstring_t;

typedef void *(__fastcall *mount_pak_fn)(void *pak_file, const fstring_t *path, int32_t order);

static void native_path(const char *file, char *out, size_t cap) {
    strcpy_s(out, cap, g_log);
    char *slash = strrchr(out, '\\');
    if (slash) *(slash + 1) = 0;
    strcat_s(out, cap, file);
}

static void write_reply(const char *file, const char *text) {
    if (g_call.active) {
        size_t n = strlen(text);
        if (n >= sizeof g_call.reply) n = sizeof g_call.reply - 1;
        memcpy(g_call.reply, text, n);
        g_call.reply[n] = 0;
        g_call.reply_length = n;
        g_call.replied = 1;
        return;
    }
    char path[MAX_PATH];
    native_path(file, path, sizeof path);
    FILE *f = NULL;
    if (fopen_s(&f, path, "wb") == 0 && f) {
        fputs(text, f);
        fclose(f);
    }
}

// Mount one .pak (and its IoStore sibling); 1 on success.
static int mount_one(const wchar_t *pak, char *why, size_t why_cap) {
    void **storage = (void **)(g_base + g_exe->mount_pak_delegate);
    uint8_t *instance = (uint8_t *)*storage;
    if (!instance) {
        snprintf(why, why_cap, "MountPak is not bound");
        return 0;
    }
    void *pak_file = *(void **)(instance + 0x18);
    void *method = *(void **)(instance + 0x20);
    if (method != (void *)(g_base + g_exe->mount_pak_handler) || !pak_file) {
        snprintf(why, why_cap, "MountPak is bound to %p (expected %p)", method,
                 (void *)(g_base + g_exe->mount_pak_handler));
        return 0;
    }
    // The engine copies what it keeps; the string only has to outlive the call.
    wchar_t buffer[MAX_PATH_CHARS];
    wcscpy_s(buffer, MAX_PATH_CHARS, pak);
    fstring_t path = {buffer, (int32_t)wcslen(buffer) + 1, MAX_PATH_CHARS};
    void *mounted = ((mount_pak_fn)(g_base + g_exe->mount_pak_handler))(pak_file, &path, -1);
    if (!mounted) {
        snprintf(why, why_cap, "the engine refused %ls", pak);
        return 0;
    }
    return 1;
}

// Lua C function, 0 results. `mount_request.txt` beside this DLL lists one
// .pak per line, as the engine names them (`../../../Meteorite/Content/
// Paks/<file>.pak`, relative to the exe's folder); each is mounted in turn,
// the world index is re-read, and `mount_reply.txt` gets `ok <n>` or
// `error <why>`.
__declspec(dllexport) int mjolnir_mount_paks(void *L) {
    (void)L;
    ensure_init();
    if (!exe_profile()) {
        write_reply("mount_reply.txt", "error this game build is not one MJOLNIR knows; maps cannot be mounted live");
        return 0;
    }
    FILE *f = open_request("mount_request.txt");
    if (!f) {
        write_reply("mount_reply.txt", "error no mount_request.txt");
        return 0;
    }
    char line[MAX_PATH_CHARS];
    int mounted = 0;
    char why[MAX_PATH_CHARS + 64] = "";
    while (fgets(line, sizeof line, f)) {
        size_t n = strlen(line);
        while (n && (line[n - 1] == '\n' || line[n - 1] == '\r' || line[n - 1] == ' ')) line[--n] = 0;
        if (!n) continue;
        wchar_t wide[MAX_PATH_CHARS];
        if (!MultiByteToWideChar(CP_UTF8, 0, line, -1, wide, MAX_PATH_CHARS)) continue;
        if (!mount_one(wide, why, sizeof why)) break;
        Log("mounted %s", line);
        mounted++;
    }
    fclose(f);
    if (g_hooked) mjolnir_map_registry_rescan(NULL);
    char reply[sizeof why + 32];
    if (why[0]) {
        Log("mount: %s (%d mounted first)", why, mounted);
        snprintf(reply, sizeof reply, "error %s", why);
    } else {
        snprintf(reply, sizeof reply, "ok %d", mounted);
    }
    write_reply("mount_reply.txt", reply);
    return 0;
}

// FCoreDelegates::OnUnmountPak, bound beside MountPak (FUN_144690200) to
// FPakPlatformFile::HandleUnmountPakDelegate(const FString&): it unmounts the
// pak, and its IoStore container from the package store and the
// IoDispatcher. A map updated while the game runs replaces its previous
// release's containers this way (docs/live_map_install.md).

typedef uint8_t(__fastcall *unmount_pak_fn)(void *pak_file, const fstring_t *path);

// Unmount one .pak; 1 when the engine unmounted it, 0 when it had none such.
static int unmount_one(const wchar_t *pak, char *why, size_t why_cap) {
    void **storage = (void **)(g_base + g_exe->unmount_pak_delegate);
    uint8_t *instance = (uint8_t *)*storage;
    if (!instance) {
        snprintf(why, why_cap, "UnmountPak is not bound");
        return -1;
    }
    void *pak_file = *(void **)(instance + 0x18);
    void *method = *(void **)(instance + 0x20);
    if (method != (void *)(g_base + g_exe->unmount_pak_handler) || !pak_file) {
        snprintf(why, why_cap, "UnmountPak is bound to %p (expected %p)", method,
                 (void *)(g_base + g_exe->unmount_pak_handler));
        return -1;
    }
    wchar_t buffer[MAX_PATH_CHARS];
    wcscpy_s(buffer, MAX_PATH_CHARS, pak);
    fstring_t path = {buffer, (int32_t)wcslen(buffer) + 1, MAX_PATH_CHARS};
    return ((unmount_pak_fn)(g_base + g_exe->unmount_pak_handler))(pak_file, &path) ? 1 : 0;
}

// Lua C function, 0 results. `unmount_request.txt`: one .pak per line, as
// mount_request.txt names them. `unmount_reply.txt`: `ok <unmounted> <of>`
// (a pak the engine never mounted is no error), or `error <why>`.
__declspec(dllexport) int mjolnir_unmount_paks(void *L) {
    (void)L;
    ensure_init();
    if (!exe_profile()) {
        write_reply("unmount_reply.txt", "error this game build is not one MJOLNIR knows");
        return 0;
    }
    FILE *f = open_request("unmount_request.txt");
    if (!f) {
        write_reply("unmount_reply.txt", "error no unmount_request.txt");
        return 0;
    }
    char line[MAX_PATH_CHARS];
    int asked = 0, unmounted = 0;
    char why[MAX_PATH_CHARS + 64] = "";
    while (fgets(line, sizeof line, f)) {
        size_t n = strlen(line);
        while (n && (line[n - 1] == '\n' || line[n - 1] == '\r' || line[n - 1] == ' ')) line[--n] = 0;
        if (!n) continue;
        wchar_t wide[MAX_PATH_CHARS];
        if (!MultiByteToWideChar(CP_UTF8, 0, line, -1, wide, MAX_PATH_CHARS)) continue;
        asked++;
        int r = unmount_one(wide, why, sizeof why);
        if (r < 0) break;
        if (r) unmounted++;
        Log("unmount %s: %s", line, r ? "unmounted" : "was not mounted");
    }
    fclose(f);
    char reply[sizeof why + 32];
    if (why[0]) snprintf(reply, sizeof reply, "error %s", why);
    else snprintf(reply, sizeof reply, "ok %d %d", unmounted, asked);
    write_reply("unmount_reply.txt", reply);
    return 0;
}

// ------------------------------------------ registering a map live
//
// A map the cooked registration container (pakchunk996) did not list at boot
// gets its DT_Scenarios row and its campaign ScenarioList handle here, in
// memory, the same records `blam_pack::scenario::register` cooks: a clone of
// a template row with the codename's world, ScenarioName and MapGuid.
// StartScenario and SetAndBeginCampaign read both when a map starts, so a row
// added before the start is as good as a cooked one
// (docs/live_map_install.md).
//
// Everything is allocated through the engine's GMalloc, so the engine can
// free it at shutdown like its own (HeapAlloc'd probe buffers crashed the
// exit; docs/new_scenario_loading.md).

// FMalloc* GMalloc; Malloc(count, alignment) at vtable +0x28, Free at +0x48.
#define GMALLOC_MALLOC 0x28
#define GMALLOC_FREE 0x48

// BlamScenarioDataTableRow: 176 bytes on CU4, 192 bytes on CU5 (which adds
// TelemetryMissionTitle at +0x60 and shifts MissionDescription /
// MissionPreviewImage). Shared header offsets: +8 UnrealLevel (FSoftObjectPtr:
// weak ptr, package FName, asset FName, sub-path FString), +48 ScenarioName,
// +64 MapGuid, +80 title (FText). Remaining offsets come from `g_exe`.
#define ROW_WORLD_WEAK 8
#define ROW_WORLD_PACKAGE 16
#define ROW_WORLD_ASSET 24
#define ROW_WORLD_SUBPATH 32
#define ROW_SCENARIO_NAME 48
#define ROW_MAP_GUID 64
#define ROW_TITLE 80

// UDataTable::RowMap, a TMap<FName, uint8*>: the sparse array's elements
// {ptr, num, max} at +0x30, its allocation bits (4 inline dwords) at +0x40,
// NumBits/MaxBits at +0x58/+0x5c, free list at +0x60/+0x64; the hash's
// buckets at +0x70 and their count at +0x78. Element: FName, row pointer,
// next in bucket, bucket index (24 bytes).
#define DT_ELEMENTS 0x30
#define DT_BITS 0x40
#define DT_BITS_HEAP 0x50
#define DT_NUM_BITS 0x58
#define DT_MAX_BITS 0x5c
#define DT_NUM_FREE 0x64
#define DT_BUCKETS 0x70
#define DT_HASH_SIZE 0x78
#define DT_ELEMENT 24

// UBlamCampaignDataAsset::ScenarioList, TArray<FDataTableRowHandle {table, FName}>
// (offset +0x40 on CU4, +0x30 on CU5; read via g_exe->campaign_scenario_list).

typedef struct {
    uint32_t index;
    uint32_t number;
} fname_t;

// The row alone is not enough: at boot
// UBlamFrontendLevelsEngineGlueSubsystem::BuildRuntimeCachesFromBuiltInMapInfoDataAsset
// (CU4 0x7B7D180) passes every DT_Scenarios row to a cache insert (0x7BAC140:
// world path, MapGuid and per-map entries the simulation's level lookups go
// through), then stamps each campaign map's entry with its campaign's id. A
// row added later has no entry, and the simulation never starts the map
// ("not in a game"; verified 2026-10-09). So the insert is called for the
// new row too, and the campaign id copied from the template's entry.
//
// The subsystem: 0x7B7DFC0 returns it. Its per-map entries: a sparse array
// at +0x138 {ptr, num}, 0x14c bytes each, keyed by MapGuid at +0, campaign id at
// +0x120 (16 bytes).
#define GLUE_MAPS 0x138
#define GLUE_MAP_SIZE 0x14c
#define GLUE_MAP_GUID 0
#define GLUE_MAP_CAMPAIGN 0x120

typedef void *(__fastcall *glue_get_fn)(void);
typedef void(__fastcall *glue_add_row_fn)(void **subsystem, void *row_element, void *row);

static uint8_t *glue_entry(uint8_t *glue, const uint8_t guid[16]) {
    uint8_t *maps = *(uint8_t **)(glue + GLUE_MAPS);
    int32_t n = *(int32_t *)(glue + GLUE_MAPS + 8);
    for (int32_t i = 0; i < n; i++) {
        uint8_t *e = maps + (size_t)i * GLUE_MAP_SIZE;
        if (memcmp(e + GLUE_MAP_GUID, guid, 16) == 0) return e;
    }
    return NULL;
}

// Give the frontend levels glue the new row, as boot gives it every cooked one.
static int glue_add(fname_t name, uint8_t *row, const uint8_t *tmpl, char *why, size_t cap) {
    uint8_t *glue = (uint8_t *)((glue_get_fn)(g_base + g_exe->levels_glue_get))();
    if (!glue) {
        snprintf(why, cap, "the frontend levels subsystem is not up");
        return 0;
    }
    if (glue_entry(glue, row + ROW_MAP_GUID)) return 1;
    uint8_t element[DT_ELEMENT] = {0};
    memcpy(element, &name, 8);
    *(uint8_t **)(element + 8) = row;
    void *self = glue;
    ((glue_add_row_fn)(g_base + g_exe->levels_glue_add_row))(&self, element, row);
    uint8_t *mine = glue_entry(glue, row + ROW_MAP_GUID);
    if (!mine) {
        snprintf(why, cap, "the frontend levels subsystem did not take the row");
        return 0;
    }
    uint8_t *theirs = glue_entry(glue, tmpl + ROW_MAP_GUID);
    if (theirs) memcpy(mine + GLUE_MAP_CAMPAIGN, theirs + GLUE_MAP_CAMPAIGN, 16);
    return 1;
}

typedef void *(__fastcall *malloc_fn)(void *self, size_t count, uint32_t alignment);
typedef void(__fastcall *free_fn)(void *self, void *p);

static void *engine_malloc(size_t n) {
    void *gmalloc = *(void **)(g_base + g_exe->gmalloc);
    if (!gmalloc) return NULL;
    void **vt = *(void ***)gmalloc;
    void *p = ((malloc_fn)vt[GMALLOC_MALLOC / 8])(gmalloc, n, 16);
    if (p) memset(p, 0, n);
    return p;
}

static void engine_free(void *p) {
    void *gmalloc = *(void **)(g_base + g_exe->gmalloc);
    if (!gmalloc || !p) return;
    void **vt = *(void ***)gmalloc;
    ((free_fn)vt[GMALLOC_FREE / 8])(gmalloc, p);
}

// TSet<FName> bucket hash: GetTypeHash of the comparison index (checked
// against every shipped row by the 2026-09 probe).
static uint32_t fname_bucket_hash(uint32_t id) {
    uint32_t b = id >> 16, o = id & 0xffff;
    return (b << 19) + b + (o << 16) + o + (o >> 4);
}

static int bit_set(uint8_t *dt, int32_t i) {
    int32_t max_bits = *(int32_t *)(dt + DT_MAX_BITS);
    uint32_t *words = max_bits > 128 ? *(uint32_t **)(dt + DT_BITS_HEAP) : (uint32_t *)(dt + DT_BITS);
    return (words[i / 32] >> (i % 32)) & 1;
}

static uint8_t *find_row(uint8_t *dt, fname_t name) {
    uint8_t *elements = *(uint8_t **)(dt + DT_ELEMENTS);
    int32_t n = *(int32_t *)(dt + DT_ELEMENTS + 8);
    for (int32_t i = 0; i < n; i++) {
        if (!bit_set(dt, i)) continue;
        uint8_t *e = elements + (size_t)i * DT_ELEMENT;
        if (*(uint32_t *)e == name.index && *(uint32_t *)(e + 4) == name.number) return *(uint8_t **)(e + 8);
    }
    return NULL;
}

// An FText copied by value has to hold its own reference: TRefCountPtr<ITextData>
// at +0, whose shared reference count lives in the text data at +8.
static void text_addref(uint8_t *text) {
    uint8_t *data = *(uint8_t **)text;
    if (data) InterlockedIncrement((volatile LONG *)(data + 8));
}

static wchar_t *engine_wstring(const wchar_t *s, int32_t *num) {
    *num = (int32_t)wcslen(s) + 1;
    wchar_t *w = (wchar_t *)engine_malloc((size_t)*num * sizeof(wchar_t));
    if (w) memcpy(w, s, (size_t)*num * sizeof(wchar_t));
    return w;
}

// `blam_pack::scenario::map_guid`: two FNV-1a 64 hashes over "MJOLNIR map <CODE>"
// (the code upper case, as the caller has checked it is; "map" stays lower
// case). It must match the cooked row's byte for byte: a fireteam whose
// machines disagree on a map's GUID loads the world and never starts it
// (two PCs, 2026-10-09).
static void map_guid(const char *code, uint8_t out[16]) {
    char text[64];
    snprintf(text, sizeof text, "MJOLNIR map %s", code);
    uint64_t seeds[2] = {0xcbf29ce484222325ull, 0x84222325cbf29ce4ull};
    for (int k = 0; k < 2; k++) {
        uint64_t h = seeds[k];
        for (const char *p = text; *p; p++) {
            h ^= (uint8_t)*p;
            h *= 0x100000001b3ull;
        }
        memcpy(out + k * 8, &h, 8);
    }
}

static int add_row(uint8_t *dt, fname_t name, uint8_t *row, char *why, size_t cap) {
    int32_t n = *(int32_t *)(dt + DT_ELEMENTS + 8);
    int32_t max = *(int32_t *)(dt + DT_ELEMENTS + 12);
    if (*(int32_t *)(dt + DT_NUM_FREE) != 0) {
        snprintf(why, cap, "the row map has free slots (%d); not handled", *(int32_t *)(dt + DT_NUM_FREE));
        return 0;
    }
    if (n + 1 > *(int32_t *)(dt + DT_MAX_BITS)) {
        snprintf(why, cap, "the row map's allocation bits are full (%d)", n);
        return 0;
    }
    uint8_t **elements = (uint8_t **)(dt + DT_ELEMENTS);
    if (n >= max) {
        int32_t grown = max + 16;
        uint8_t *fresh = (uint8_t *)engine_malloc((size_t)grown * DT_ELEMENT);
        if (!fresh) {
            snprintf(why, cap, "out of memory");
            return 0;
        }
        memcpy(fresh, *elements, (size_t)n * DT_ELEMENT);
        uint8_t *old = *elements;
        *elements = fresh;
        *(int32_t *)(dt + DT_ELEMENTS + 12) = grown;
        engine_free(old);
    }
    uint8_t *e = *elements + (size_t)n * DT_ELEMENT;
    memcpy(e, &name, 8);
    *(uint8_t **)(e + 8) = row;
    int32_t hash_size = *(int32_t *)(dt + DT_HASH_SIZE);
    int32_t *buckets = hash_size > 1 ? *(int32_t **)(dt + DT_BUCKETS) : (int32_t *)(dt + DT_BUCKETS);
    uint32_t bucket = fname_bucket_hash(name.index) & (uint32_t)(hash_size - 1);
    *(int32_t *)(e + 16) = buckets[bucket];
    *(int32_t *)(e + 20) = (int32_t)bucket;
    buckets[bucket] = n;
    int32_t max_bits = *(int32_t *)(dt + DT_MAX_BITS);
    uint32_t *words = max_bits > 128 ? *(uint32_t **)(dt + DT_BITS_HEAP) : (uint32_t *)(dt + DT_BITS);
    words[n / 32] |= 1u << (n % 32);
    *(int32_t *)(dt + DT_NUM_BITS) = n + 1;
    *(int32_t *)(dt + DT_ELEMENTS + 8) = n + 1;
    return 1;
}

static int add_handle(uint8_t *campaign, uint8_t *dt, fname_t name, char *why, size_t cap) {
    uint32_t list_off = g_exe->campaign_scenario_list;
    uint8_t **data = (uint8_t **)(campaign + list_off);
    int32_t *num = (int32_t *)(campaign + list_off + 8);
    int32_t *max = (int32_t *)(campaign + list_off + 12);
    for (int32_t i = 0; i < *num; i++) {
        uint8_t *h = *data + (size_t)i * 16;
        if (*(uint32_t *)(h + 8) == name.index && *(uint32_t *)(h + 12) == name.number) return 1;
    }
    if (*num >= *max) {
        int32_t grown = *max + 16;
        uint8_t *fresh = (uint8_t *)engine_malloc((size_t)grown * 16);
        if (!fresh) {
            snprintf(why, cap, "out of memory");
            return 0;
        }
        memcpy(fresh, *data, (size_t)*num * 16);
        uint8_t *old = *data;
        *data = fresh;
        *max = grown;
        engine_free(old);
    }
    uint8_t *h = *data + (size_t)*num * 16;
    *(uint8_t **)h = dt;
    memcpy(h + 8, &name, 8);
    (*num)++;
    return 1;
}

static fname_t fname_of(const wchar_t *s) {
    uint64_t v = make_fname(s);
    fname_t f;
    memcpy(&f, &v, 8);
    return f;
}

// Lua C function, 0 results. `scenario_request.txt` beside this DLL:
// `<DT_Scenarios address> <campaign data asset address> <CODE> <template CODE>`
// (hex addresses, as UE4SS's GetAddress gives them). The row clones the
// template's (an installed map of ours: its preview, insertion points and
// unlock tag) with the world /Game/Levels/Halo1/Solo/<CODE>/<CODE>.<CODE>,
// ScenarioName <CODE> and the codename's MapGuid. `scenario_reply.txt`:
// `ok added`, `ok present` or `error <why>`.
__declspec(dllexport) int mjolnir_scenario_add(void *L) {
    (void)L;
    ensure_init();
    if (!exe_profile()) {
        write_reply("scenario_reply.txt", "error this game build is not one MJOLNIR knows");
        return 0;
    }
    unsigned long long table = 0, campaign = 0;
    char code[8] = "", from[8] = "";
    FILE *f = open_request("scenario_request.txt");
    if (!f) {
        write_reply("scenario_reply.txt", "error no scenario_request.txt");
        return 0;
    }
    int got = fscanf_s(f, "%llx %llx %7s %7s", &table, &campaign, code, (unsigned)sizeof code, from,
                       (unsigned)sizeof from);
    fclose(f);
    if (got != 4 || !table || !campaign) {
        write_reply("scenario_reply.txt", "error a malformed scenario_request.txt");
        return 0;
    }
    for (char *p = code; *p; p++) {
        if (!((*p >= 'A' && *p <= 'Z') || (*p >= '0' && *p <= '9'))) {
            write_reply("scenario_reply.txt", "error not a map code");
            return 0;
        }
    }
    uint8_t *dt = (uint8_t *)table;
    wchar_t wcode[8], wfrom[8], package[128], asset[16];
    MultiByteToWideChar(CP_UTF8, 0, code, -1, wcode, 8);
    MultiByteToWideChar(CP_UTF8, 0, from, -1, wfrom, 8);
    fname_t name = fname_of(wcode);
    char why[256] = "";
    if (find_row(dt, name)) {
        if (!add_handle((uint8_t *)campaign, dt, name, why, sizeof why)) {
            write_reply("scenario_reply.txt", why);
            return 0;
        }
        write_reply("scenario_reply.txt", "ok present");
        return 0;
    }
    uint8_t *tmpl = find_row(dt, fname_of(wfrom));
    if (!tmpl) {
        snprintf(why, sizeof why, "error no %s row to clone", from);
        write_reply("scenario_reply.txt", why);
        return 0;
    }
    uint8_t *row = (uint8_t *)engine_malloc(g_exe->row_size);
    if (!row) {
        write_reply("scenario_reply.txt", "error out of memory");
        return 0;
    }
    memcpy(row, tmpl, g_exe->row_size);
    // The world: a fresh soft pointer (no resolved weak pointer, no sub-path).
    memset(row + ROW_WORLD_WEAK, 0, 8);
    swprintf(package, 128, L"/Game/Levels/Halo1/Solo/%ls/%ls", wcode, wcode);
    swprintf(asset, 16, L"%ls", wcode);
    fname_t pkg = fname_of(package), ast = fname_of(asset);
    memcpy(row + ROW_WORLD_PACKAGE, &pkg, 8);
    memcpy(row + ROW_WORLD_ASSET, &ast, 8);
    memset(row + ROW_WORLD_SUBPATH, 0, 16);
    int32_t num = 0;
    wchar_t *scenario = engine_wstring(wcode, &num);
    *(wchar_t **)(row + ROW_SCENARIO_NAME) = scenario;
    *(int32_t *)(row + ROW_SCENARIO_NAME + 8) = num;
    *(int32_t *)(row + ROW_SCENARIO_NAME + 12) = num;
    map_guid(code, row + ROW_MAP_GUID);
    if (g_exe->row_telemetry_title) memset(row + g_exe->row_telemetry_title, 0, 16);
    text_addref(row + ROW_TITLE);
    text_addref(row + g_exe->row_description);
    // The preview image's soft path may carry a sub-path string; the clone
    // must not share its buffer.
    memset(row + g_exe->row_preview_image + 24, 0, 16);
    if (!add_row(dt, name, row, why, sizeof why) || !add_handle((uint8_t *)campaign, dt, name, why, sizeof why) ||
        !glue_add(name, row, tmpl, why, sizeof why)) {
        Log("scenario %s: %s", code, why);
        char reply[300];
        snprintf(reply, sizeof reply, "error %s", why);
        write_reply("scenario_reply.txt", reply);
        return 0;
    }
    Log("scenario %s: row added (cloned from %s), world %ls", code, from, package);
    write_reply("scenario_reply.txt", "ok added");
    return 0;
}

// ------------------------------------- the host's index, on every machine
//
// SetAndBeginCampaign finds a map by a linear scan of the campaign's
// ScenarioList and keeps its INDEX (BlamCampaignFlowGameSubsystem +0x38), and
// a fireteam only starts when every machine's index for the map agrees: two
// PCs whose lists differ before the map (one had a local map the other did
// not) load the world and wait forever, "not in a game" (Danger Canyon and
// Wizard, two PCs, 2026-10-09). Lists differ whenever installed maps do, so
// the host sends its index with the map, and a client moves the map to that
// index in its own list before the start: a swap, or B40 handles as filler
// when its list is shorter (the scan finds the real B40 first, so a filler
// never answers for anything).

static int32_t handle_index(uint8_t *campaign, fname_t name) {
    uint32_t list_off = g_exe->campaign_scenario_list;
    uint8_t *data = *(uint8_t **)(campaign + list_off);
    int32_t num = *(int32_t *)(campaign + list_off + 8);
    for (int32_t i = 0; i < num; i++) {
        uint8_t *h = data + (size_t)i * 16;
        if (*(uint32_t *)(h + 8) == name.index && *(uint32_t *)(h + 12) == name.number) return i;
    }
    return -1;
}

// Make room for `want` handles, copying the old ones.
static int grow_handles(uint8_t *campaign, int32_t want) {
    uint32_t list_off = g_exe->campaign_scenario_list;
    uint8_t **data = (uint8_t **)(campaign + list_off);
    int32_t num = *(int32_t *)(campaign + list_off + 8);
    int32_t *max = (int32_t *)(campaign + list_off + 12);
    if (want <= *max) return 1;
    uint8_t *fresh = (uint8_t *)engine_malloc((size_t)want * 16);
    if (!fresh) return 0;
    memcpy(fresh, *data, (size_t)num * 16);
    uint8_t *old = *data;
    *data = fresh;
    *max = want;
    engine_free(old);
    return 1;
}

// Lua C function, 0 results. `place_request.txt`: `<campaign data asset
// address> <CODE> [<index>]`. Without an index it only answers where the map
// is; with one it moves it there first. `place_reply.txt`: `ok <index>` or
// `error <why>`.
__declspec(dllexport) int mjolnir_scenario_place(void *L) {
    (void)L;
    ensure_init();
    if (!exe_profile()) {
        write_reply("place_reply.txt", "error this game build is not one MJOLNIR knows");
        return 0;
    }
    unsigned long long campaign_addr = 0;
    char code[8] = "";
    int want = -1;
    FILE *f = open_request("place_request.txt");
    if (!f) {
        write_reply("place_reply.txt", "error no place_request.txt");
        return 0;
    }
    int got = fscanf_s(f, "%llx %7s %d", &campaign_addr, code, (unsigned)sizeof code, &want);
    fclose(f);
    if (got < 2 || !campaign_addr) {
        write_reply("place_reply.txt", "error a malformed place_request.txt");
        return 0;
    }
    uint8_t *campaign = (uint8_t *)campaign_addr;
    wchar_t wcode[8];
    MultiByteToWideChar(CP_UTF8, 0, code, -1, wcode, 8);
    fname_t name = fname_of(wcode);
    int32_t at = handle_index(campaign, name);
    char reply[64];
    if (at < 0) {
        write_reply("place_reply.txt", "error the map is not in the campaign list");
        return 0;
    }
    if (got < 3 || want < 0 || want == at) {
        snprintf(reply, sizeof reply, "ok %d", at);
        write_reply("place_reply.txt", reply);
        return 0;
    }
    if (want > 4096) {
        write_reply("place_reply.txt", "error index out of range");
        return 0;
    }
    uint32_t list_off = g_exe->campaign_scenario_list;
    int32_t *num = (int32_t *)(campaign + list_off + 8);
    if (want >= *num) {
        int32_t filler = handle_index(campaign, fname_of(L"B40"));
        if (filler < 0) {
            write_reply("place_reply.txt", "error no B40 handle to pad with");
            return 0;
        }
        if (!grow_handles(campaign, want + 1)) {
            write_reply("place_reply.txt", "error out of memory");
            return 0;
        }
        uint8_t *data = *(uint8_t **)(campaign + list_off);
        while (*num <= want) {
            memcpy(data + (size_t)*num * 16, data + (size_t)filler * 16, 16);
            (*num)++;
        }
    }
    uint8_t *data = *(uint8_t **)(campaign + list_off);
    uint8_t tmp[16];
    memcpy(tmp, data + (size_t)want * 16, 16);
    memcpy(data + (size_t)want * 16, data + (size_t)at * 16, 16);
    memcpy(data + (size_t)at * 16, tmp, 16);
    Log("place %s: index %d -> %d (list of %d)", code, at, want, *num);
    snprintf(reply, sizeof reply, "ok %d", want);
    write_reply("place_reply.txt", reply);
    return 0;
}

// ------------------------------------------------------- the Megalo switch

typedef struct {
    uint32_t rva;
    uint32_t len;
    uint8_t shipped[16];
    uint8_t patched[16];
    const char *what;
} code_patch_t;

// The spawn search asks for ordinary respawns (iterator mask 4) after
// death. CE shares its starts between first spawns and respawns, so all
// its points are initial (mask 8). With no ordinary points the last pass
// asks for mask 0, admitting even pads and objective markers. In CU5
// free-for-all that includes scenery on any team.
//
// Only change this empty-list retry. Keep team pass 3, the output buffer
// and the engine's own placement, scoring and collision tests. R15D holds
// the candidate count, necessarily zero here on both CU4 and CU5. Use it
// to fit both full-width arguments in the original 13 bytes.
//   mov r9d,3          -> lea r9d,[r15+3]
//   lea rax,[rbp-50h] -> lea rax,[rbp-50h]
//   xor r8d,r8d        -> lea r8d,[r15+8] / nop
#define PLAYER_SPAWN_FALLBACK(address)                                                                             \
    {                                                                                                              \
        (address), 13,                                                                                             \
        {0x41, 0xb9, 0x03, 0x00, 0x00, 0x00, 0x48, 0x8d, 0x45, 0xb0, 0x45, 0x33, 0xc0},                            \
        {0x45, 0x8d, 0x4f, 0x03, 0x48, 0x8d, 0x45, 0xb0, 0x45, 0x8d, 0x47, 0x08, 0x90},                            \
        "spawn search: retry with initial player starts"                                                           \
    }

// HaloSimulation_tag_release.dll, CU4. Mirrors `mjolnir live engine
// --launch-engine 2 --map-variant-gate skip --map-variant-reset skip`.
static const code_patch_t MEGALO_CU4[] = {
    // Load-map handler 0xf650: `mov r8d, 3` feeds 0x21c4f0(&variant, 3); the
    // campaign fields are copied in only for engine 3, and the launch mode
    // is derived from the engine, so this constant is the whole switch.
    {0xf6db, 6, {0x41, 0xb8, 0x03, 0x00, 0x00, 0x00}, {0x41, 0xb8, 0x02, 0x00, 0x00, 0x00},
     "map load asks for the Megalo engine"},
    // Session readiness 0x55a2a0: required-parameter mask for multiplayer
    // session modes, `movabs rax, 0x8001813e0`; bit 20 is the map variant.
    {0x55af56, 10, {0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00},
     {0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00}, "session readiness: map variant not required"},
    // Options from session 0x55e1c0: a missing map variant no longer fails.
    {0x55e8c7, 2, {0x74, 0x31}, {0x74, 0x34}, "options builder: no map variant is not a failure"},
    // In-game parameter check 0x45b160, its own copy of the mask.
    {0x45b1a3, 10, {0x48, 0xb8, 0xe0, 0x13, 0x18, 0x00, 0x08, 0x00, 0x00, 0x00},
     {0x48, 0xb8, 0xe0, 0x13, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00}, "in-game parameter check: map variant not required"},
    // Game-engine zone-set handler 0x2ad2d0: always take its early exit, so
    // the start-up zone switch does not delete and reset the map variant.
    {0x2ad2e2, 2, {0x74, 0x36}, {0xeb, 0x36}, "zone-set switch: map variant kept"},
    // Variant file reader 0x3f8a00: after closing the file it asks its size
    // again (0x74f410), by handle when the Unreal host supplies the file
    // system, and close has already set the handle to -1, so every `.mglo`
    // is dropped undecoded. Report the 0x5000-byte buffer instead: the
    // decoder stops where the variant's grammar ends and only checks it
    // read no more bits than that.
    {0x3f8a8d, 15,
     {0x48, 0x8d, 0x95, 0x08, 0x50, 0x00, 0x00, 0x48, 0x8b, 0xcb, 0xe8, 0x74, 0x69, 0x35, 0x00},
     {0xc7, 0x85, 0x08, 0x50, 0x00, 0x00, 0x00, 0x50, 0x00, 0x00, 0xb0, 0x01, 0x0f, 0x1f, 0x00},
     "variant file reader: size from the buffer, not the closed handle"},
    // Game start 0x209a70: a distributed client (simulation type 4) jumped
    // from 0x209b5e past both the host-only setup and the round reset
    // 0x2ad560, where the loader decodes `mjolnir.mglo`. Reach's clients
    // reset when the replicated engine state changes (0x2b1aa0), which never
    // happens here, so every joiner played the default variant with no
    // variables declared and decoded none of the host's replicated Megalo
    // globals (a Pelican Warfare joiner read all zeros, 2026-11-19).
    // Retarget the `je` to the `call 0x2ad560`: a client still skips the
    // host-only calls, then runs the round reset, whose host-only parts carry
    // their own type-4 gates.
    {0x209b5e, 2, {0x74, 0x33}, {0x74, 0x2e}, "game start: a client runs the round reset (variant decode)"},
    // Shell event drain 0xe670, event 0/7 (the exit the Unreal host posts from
    // its shutdown, exe 0x7b24160, then waits on): with a game in progress it
    // sets the main loop's exit flag (0x1357023) only when the game options'
    // mode is campaign, so under a Megalo game the event was dropped, the
    // simulation kept playing and the host's shutdown slept forever (the
    // window closed, the process never exited; docs/re/megalo_engine.md,
    // "Quitting from a match"). Drop the `jne`: a multiplayer game exits the
    // loop the way a campaign mission already does. The host posts this event
    // from nowhere else, so this changes nothing but the quit, and
    // mjolnir_megalo_off leaves it in place.
    {0xef18, 6, {0x0f, 0x85, 0x0d, 0x05, 0x00, 0x00}, {0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00},
     "exit event: honoured in a multiplayer game"},
    PLAYER_SPAWN_FALLBACK(0x2f79cd),
};

// HaloSimulation_tag_release.dll, CU5. Variant file reader (0x223f50) now
// queries file size before closing, and shell event 7 (0xf229) sets the exit
// flag unconditionally, so neither needs patching in CU5.
static const code_patch_t MEGALO_CU5[] = {
    // Load-map handler 0xfc30: `mov edx, 3` feeds 0x220830(&variant, 3).
    {0xfdff, 5, {0xba, 0x03, 0x00, 0x00, 0x00}, {0xba, 0x02, 0x00, 0x00, 0x00},
     "map load asks for the Megalo engine"},
    // Load-map handler 0xfc30: CU5 added a `case 2` Megalo block at 0xfee0 that
    // loads BlamData\maps\megalo\slayer.mglo and applies campaign-struct fields
    // (rbx+0xb0..0x23c) as overrides, breaking session game-variant setup. NOP
    // `je 0x18000fee0` so engine 2 falls through to 0x100fb like engine 1 (and
    // like CU4), letting round reset decode our staged HotReload\mjolnir.mglo.
    {0xfe20, 6, {0x0f, 0x84, 0xba, 0x00, 0x00, 0x00}, {0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00},
     "map load: skip campaign-struct Megalo overrides"},
    // Session readiness 0x55b9d0: `mov eax, 0x80060be0`; bit 18 is the map variant.
    {0x55c686, 5, {0xb8, 0xe0, 0x0b, 0x06, 0x80}, {0xb8, 0xe0, 0x0b, 0x02, 0x80},
     "session readiness: map variant not required"},
    // Options from session 0x560440: a missing map variant no longer fails.
    {0x56090f, 2, {0x74, 0x34}, {0x74, 0x37}, "options builder: no map variant is not a failure"},
    // In-game parameter check 0x469980: `mov edx, 0x80060be0`.
    {0x4699cf, 5, {0xba, 0xe0, 0x0b, 0x06, 0x80}, {0xba, 0xe0, 0x0b, 0x02, 0x80},
     "in-game parameter check: map variant not required"},
    // Pre-launch readiness check 0x20e240: `mov eax, 0x80060be0` before LAUNCH_STATE = 7.
    {0x20e39d, 5, {0xb8, 0xe0, 0x0b, 0x06, 0x80}, {0xb8, 0xe0, 0x0b, 0x02, 0x80},
     "pre-launch readiness: map variant not required"},
    // Game-engine zone-set handler 0x29c7c0: keep the map variant across start-up.
    {0x29c7d2, 2, {0x74, 0x36}, {0xeb, 0x36}, "zone-set switch: map variant kept"},
    // Game start: a distributed client runs the round reset 0x29ca50 (variant decode).
    {0x21216e, 2, {0x74, 0x33}, {0x74, 0x2e}, "game start: a client runs the round reset (variant decode)"},
    PLAYER_SPAWN_FALLBACK(0x31e57e),
};

// Steam 27436018. The variant operations retain their original bytes
// and destinations within the same functions. Only their locations moved.
static const code_patch_t MEGALO_CU5_27436018[] = {
    {0xfc5f, 5, {0xba, 0x03, 0x00, 0x00, 0x00}, {0xba, 0x02, 0x00, 0x00, 0x00},
     "map load asks for the Megalo engine"},
    {0xfc80, 6, {0x0f, 0x84, 0xba, 0x00, 0x00, 0x00}, {0x66, 0x0f, 0x1f, 0x44, 0x00, 0x00},
     "map load: skip campaign-struct Megalo overrides"},
    {0x55c956, 5, {0xb8, 0xe0, 0x0b, 0x06, 0x80}, {0xb8, 0xe0, 0x0b, 0x02, 0x80},
     "session readiness: map variant not required"},
    {0x560bdf, 2, {0x74, 0x34}, {0x74, 0x37}, "options builder: no map variant is not a failure"},
    {0x4696ff, 5, {0xba, 0xe0, 0x0b, 0x06, 0x80}, {0xba, 0xe0, 0x0b, 0x02, 0x80},
     "in-game parameter check: map variant not required"},
    {0x20e07d, 5, {0xb8, 0xe0, 0x0b, 0x06, 0x80}, {0xb8, 0xe0, 0x0b, 0x02, 0x80},
     "pre-launch readiness: map variant not required"},
    {0x29c632, 2, {0x74, 0x36}, {0xeb, 0x36}, "zone-set switch: map variant kept"},
    {0x211e4e, 2, {0x74, 0x33}, {0x74, 0x2e}, "game start: a client runs the round reset (variant decode)"},
    PLAYER_SPAWN_FALLBACK(0x31e50e),
};

typedef struct {
    uint32_t timestamp;
    const char *name;
    const code_patch_t *megalo;
    size_t megalo_count;
    size_t megalo_keep; // single site to retain in campaign (CU4 exit at index 7), or megalo_count for none
    uint32_t engine_imm_off;
    uint32_t rva_mglo_name;
    uint32_t rva_mglo_paths;
    uint32_t rva_armor_call;
    uint32_t rva_armor_pick;
    uint32_t rva_armor_qword;
    uint64_t armor_qword_shipped;
    uint32_t armor_rel32_shift;
    int armor_returns_ptr;
    int mglo_cu5;
    int helmet; // helmet_core.h's addresses are this build's
} sim_profile_t;

#define CU4_SIM_PROFILE(ts, label)                                                                                 \
    {                                                                                                              \
        (ts), (label), MEGALO_CU4, sizeof MEGALO_CU4 / sizeof MEGALO_CU4[0], 7, 2, 0x152a7c0u, 0xc79d40u,         \
            0x182f09u, 0x2f2730u, 0x182f08u, 0xd88b0016f822e8f8ull, 16, 0, 0, 0                                    \
    }

static const sim_profile_t sim_profiles[] = {
    CU4_SIM_PROFILE(0x6a7a740au, "Steam CU4"),
    CU4_SIM_PROFILE(0x6a7a741du, "Game Pass CU4"),
    {
        0x6b0f0a65u,
        "Steam CU5",
        MEGALO_CU5,
        sizeof MEGALO_CU5 / sizeof MEGALO_CU5[0],
        sizeof MEGALO_CU5 / sizeof MEGALO_CU5[0],
        1,
        0x136e4c0u,
        0xba1e40u,
        0x18b3fbu,
        0x31d380u,
        0x18b3f8u,
        0x00191f80e8f18b41ull,
        32,
        1,
        1,
        0,
    },
    {
        0x6b21bb78u,
        "Steam CU5 27436018",
        MEGALO_CU5_27436018,
        sizeof MEGALO_CU5_27436018 / sizeof MEGALO_CU5_27436018[0],
        sizeof MEGALO_CU5_27436018 / sizeof MEGALO_CU5_27436018[0],
        1,
        0x136e5c0u,
        0xba1f60u,
        0x18b09bu,
        0x31d310u,
        0x18b098u,
        0x00192270e8f18b41ull,
        32,
        1,
        1,
        1,
    },
    {
        0x6b21bd9au,
        "Game Pass CU5 1174353",
        MEGALO_CU5_27436018,
        sizeof MEGALO_CU5_27436018 / sizeof MEGALO_CU5_27436018[0],
        sizeof MEGALO_CU5_27436018 / sizeof MEGALO_CU5_27436018[0],
        1,
        0x136e5c0u,
        0xba1f60u,
        0x18b09bu,
        0x31d310u,
        0x18b098u,
        0x00192270e8f18b41ull,
        32,
        1,
        1,
        1,
    },
};

static const sim_profile_t *sim_profile(const uint8_t *sim, uint32_t *out_stamp) {
    if (!sim) return NULL;
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)sim;
    if (dos->e_magic != IMAGE_DOS_SIGNATURE) return NULL;
    const IMAGE_NT_HEADERS *nt = (const IMAGE_NT_HEADERS *)(sim + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE) return NULL;
    uint32_t stamp = (uint32_t)nt->FileHeader.TimeDateStamp;
    if (out_stamp) *out_stamp = stamp;
    for (size_t i = 0; i < sizeof sim_profiles / sizeof sim_profiles[0]; i++)
        if (sim_profiles[i].timestamp == stamp) return &sim_profiles[i];
    return NULL;
}

// Site 0 as it reads now, for any engine the switch can have set.
static int engine_site_ok(const code_patch_t *p, uint32_t imm_off, const uint8_t *at) {
    for (uint8_t engine = 1; engine <= 3; engine++) {
        uint8_t bytes[16];
        memcpy(bytes, p->shipped, p->len);
        bytes[imm_off] = engine;
        if (memcmp(at, bytes, p->len) == 0) return 1;
    }
    return 0;
}

// `engine` 0 puts the shipped bytes back (campaign); 2 starts the next map
// under Megalo, 1 under the sandbox engine, Forge (docs/re/forge_engine.md).
// Forge needs every other site Megalo does: the same multiplayer launch.
static int set_engine(int engine) {
    ensure_init();
    uint8_t *sim = (uint8_t *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) {
        Log("megalo: the simulation DLL is not loaded");
        return 0;
    }
    uint32_t stamp = 0;
    const sim_profile_t *sp = sim_profile(sim, &stamp);
    if (!sp) {
        Log("megalo: unsupported simulation timestamp %08x; refused", stamp);
        return 0;
    }
    const size_t n = sp->megalo_count;
    for (size_t i = 0; i < n; i++) {
        const code_patch_t *p = &sp->megalo[i];
        uint8_t *at = sim + p->rva;
        int ok = i == 0 ? engine_site_ok(p, sp->engine_imm_off, at)
                        : memcmp(at, p->shipped, p->len) == 0 || memcmp(at, p->patched, p->len) == 0;
        if (!ok) {
            Log("megalo: refused, +%x holds neither the %s bytes nor the patch (%s)", p->rva, sp->name, p->what);
            return 0;
        }
    }
    for (size_t i = 0; i < n; i++) {
        const code_patch_t *p = &sp->megalo[i];
        uint8_t *at = sim + p->rva;
        uint8_t engine_site[16];
        const uint8_t *want = (engine || i == sp->megalo_keep) ? p->patched : p->shipped;
        if (i == 0 && engine) {
            memcpy(engine_site, p->shipped, p->len);
            engine_site[sp->engine_imm_off] = (uint8_t)engine;
            want = engine_site;
        }
        if (memcmp(at, want, p->len) == 0) continue;
        DWORD old;
        if (!VirtualProtect(at, p->len, PAGE_EXECUTE_READWRITE, &old)) {
            Log("megalo: VirtualProtect failed at +%x", p->rva);
            return 0;
        }
        memcpy(at, want, p->len);
        VirtualProtect(at, p->len, old, &old);
        FlushInstructionCache(GetCurrentProcess(), at, p->len);
    }
    Log("megalo: %s (%s, %zu sites)",
        engine == 2   ? "ON: the next map load starts the Megalo engine"
        : engine == 1 ? "FORGE: the next map load starts the sandbox engine"
                      : "off: shipped bytes",
        sp->name, n);
    return 1;
}

// The variant file loader (docs/re/megalo_engine.md, "A variant from a file"):
// at each round reset, with the Megalo engine running, the simulation reads
// `<name>.mglo` from `<root>\<sub>\` and decodes it into the live variant, when
// this buffer holds a name. The root and sub-directory live in a path struct
// the Unreal host fills on first use (`%LOCALAPPDATA%\Meteorite\Saved\BlamData\`
// and `HotReload`); before that they read empty, so those are the fallbacks.
#define MGLO_NAME "mjolnir"

static int sim_timestamp_ok(const uint8_t *sim, uint32_t *out_stamp) {
    return sim_profile(sim, out_stamp) != NULL;
}

// A printable ASCII string of at most `cap` bytes at `at`, or "" if it is not one.
static void ascii_at(const uint8_t *at, size_t cap, char *out, size_t out_cap) {
    size_t n = 0;
    for (; n < cap && n + 1 < out_cap && at[n] >= 0x20 && at[n] < 0x7f; n++) out[n] = (char)at[n];
    out[(n < cap && at[n] == 0) ? n : 0] = 0;
}

// `<root>\<sub>\`, created if missing; 0 if there is no root to be had.
static int mglo_dir(uint8_t *sim, const sim_profile_t *sp, char *dir, size_t cap) {
    char root[0x101], sub[0x101];
    ascii_at(sim + sp->rva_mglo_paths + 8, 0x100, root, sizeof root);
    ascii_at(sim + sp->rva_mglo_paths + 0x10c, 0x100, sub, sizeof sub);
    if (!root[0]) {
        char local[MAX_PATH];
        DWORD n = GetEnvironmentVariableA("LOCALAPPDATA", local, MAX_PATH);
        if (!n || n >= MAX_PATH) return 0;
        // A game started with `-saveddirsuffix=<s>` (the test copies,
        // tools/remote/instances.mjs) keeps its saved data in `Saved_<s>`,
        // and its simulation reads the variant from there once the host has
        // filled the path. Staged under plain `Saved`, every copy wrote the
        // Steam game's file and played whatever variant its own folder last
        // had (CTF on Chill Out with no flags, 2026-11-07).
        char suffix[64] = "";
        const char *cmd = GetCommandLineA();
        const char *at = cmd ? strstr(cmd, "-saveddirsuffix=") : NULL;
        if (at) {
            at += strlen("-saveddirsuffix=");
            size_t k = 0;
            while (at[k] && at[k] != ' ' && at[k] != '"' && k + 1 < sizeof suffix) {
                suffix[k] = at[k];
                k++;
            }
            suffix[k] = 0;
        }
        snprintf(root, sizeof root, "%s\\Meteorite\\Saved%s%s\\BlamData\\", local, suffix[0] ? "_" : "", suffix);
    }
    if (!sub[0]) strcpy_s(sub, sizeof sub, "HotReload");
    snprintf(dir, cap, "%s%s%s\\", root, root[strlen(root) - 1] == '\\' ? "" : "\\", sub);
    // Every level of the path, so a fresh install without BlamData works too.
    for (char *p = dir + 3; *p; p++) {
        if (*p != '\\') continue;
        *p = 0;
        CreateDirectoryA(dir, NULL);
        *p = '\\';
    }
    return 1;
}

// Lua C functions: 0 results. Call before the mission starts (the load-map
// event reads the first patch).
__declspec(dllexport) int mjolnir_megalo_on(void *L) {
    (void)L;
    set_engine(2);
    return 0;
}

// The same switch for a Forge game: the sandbox engine (engine 1), whose
// default variant the load builds itself, so nothing is staged.
__declspec(dllexport) int mjolnir_forge_on(void *L) {
    (void)L;
    set_engine(1);
    return 0;
}

// Validate a `.mglo` against the simulation's grammar and store bounds before
// it is staged for the file loader to decode. Implemented in Rust by
// crates/mjolnir-mglo-cabi over blam-megalo (the single grammar source), linked
// as a static library. 0 = safe, non-zero = refuse (docs/re/variant_network_safety.md).
extern int mjolnir_mglo_validate(const unsigned char *data, size_t len);
extern int mjolnir_mglo_to_cu5(const unsigned char *data, size_t len, unsigned char *out, size_t out_cap, size_t *out_len);

// Install `length` bytes of variant as `mjolnir.mglo` in the loader's
// directory and ask the simulation to read it at the next round reset; 1 on
// success. The validator is the last line of defense for a `.mglo` that got
// past the launcher's install-time check (a sideloaded map, say), so nothing
// it refuses is staged. The simulation's own bound is 0x5000 bytes.
static int install_variant_bytes(const unsigned char *data, size_t length) {
    ensure_init();
    uint8_t *sim = (uint8_t *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return 0;
    uint32_t stamp = 0;
    const sim_profile_t *sp = sim_profile(sim, &stamp);
    if (!sp) {
        Log("megalo: unsupported simulation timestamp %08x; refusing to touch RVA_MGLO_NAME/PATHS", stamp);
        return 0;
    }
    static unsigned char cu5_buf[0x5000];
    if (sp->mglo_cu5) {
        size_t cu5_len = 0;
        if (mjolnir_mglo_to_cu5(data, length, cu5_buf, sizeof cu5_buf, &cu5_len) != 0) {
            Log("megalo: the variant failed validation/CU5 transcode; refusing to stage it (the default variant runs)");
            return 0;
        }
        data = cu5_buf;
        length = cu5_len;
    } else if (mjolnir_mglo_validate(data, length) != 0) {
        Log("megalo: the variant failed validation; refusing to stage it (the default variant runs)");
        return 0;
    }
    char dir[MAX_PATH], target[MAX_PATH];
    if (!mglo_dir(sim, sp, dir, sizeof dir)) {
        Log("megalo: no variant directory (LOCALAPPDATA unset); the default variant runs");
        return 0;
    }
    snprintf(target, sizeof target, "%s%s.mglo", dir, MGLO_NAME);
    FILE *out = NULL;
    int written = fopen_s(&out, target, "wb") == 0 && out;
    if (written) {
        written = fwrite(data, 1, length, out) == length;
        written = fclose(out) == 0 && written;
    }
    if (!written) {
        Log("megalo: could not write %s; the default variant runs", target);
        return 0;
    }
    static const char name[] = MGLO_NAME;
    char *buffer = (char *)(sim + sp->rva_mglo_name);
    DWORD old;
    if (!VirtualProtect(buffer, sizeof(name), PAGE_READWRITE, &old)) return 0;
    memcpy(buffer, name, sizeof(name));
    VirtualProtect(buffer, sizeof(name), old, &old);
    Log("megalo: %s installed (%zu B%s); the next round reset loads it", target, length,
        sp->mglo_cu5 ? ", CU5 transcoded" : "");
    return 1;
}

// Install `native\variant.mglo` (staged next to this DLL by MJOLNIRLevelLoader
// from its `variants\` folder): the route for a LevelLoader without
// mjolnir_megalo_variant_hex.
__declspec(dllexport) int mjolnir_megalo_variant(void *L) {
    (void)L;
    ensure_init();
    char staged[MAX_PATH];
    strcpy_s(staged, sizeof staged, g_log);
    char *slash = strrchr(staged, '\\');
    if (slash) *(slash + 1) = 0;
    strcat_s(staged, sizeof staged, "variant.mglo");
    FILE *f = NULL;
    if (fopen_s(&f, staged, "rb") != 0 || !f) return 0;
    static unsigned char buf[0x8000];
    size_t n = fread(buf, 1, sizeof buf, f);
    int more = fgetc(f) != EOF;
    fclose(f);
    // Past the buffer is past the simulation's 0x5000-byte bound: refused.
    if (more) {
        Log("megalo: %s is too large; refusing to stage it (the default variant runs)", staged);
        return 0;
    }
    install_variant_bytes(buf, n);
    return 0;
}

__declspec(dllexport) int mjolnir_megalo_off(void *L) {
    (void)L;
    set_engine(0);
    return 0;
}

// ------------------------------------------------------------ team armour

// In a team game every Spartan wears Mk V Classic (`og_001`): the one armour
// with no static plates and no helmet, and the one whose material takes a
// team colour (MJOLNIRLevelLoader's teams.lua tints it; docs/game_modes.md
// 2.3). Armour is a Blam model variant the simulation picks per player:
// 0x182ef0 asks 0x2f2730 for the variant of the player's (customization,
// selection) pair in `globals\player_model_customization`, and when it names
// one, puts it on the placement and skips the legacy body and head
// overrides. Every machine's simulation works this out for every player, at
// spawn and on each configuration update, so the switch is set on every
// machine.
//
// The one call at sim 0x182f09 (inside 0x182ef0) goes to team_armor_pick
// instead, through a stub near the simulation (a rel32 call reaches only
// +-2 GB, and this DLL may load anywhere). With forcing on, it first asks the
// original for a made-up appearance whose only pair is (0, 0). Entry 0 of
// the customization list is the Spartans biped and its selection 0 is
// `og_001`, and 0x2f2730 matches the object definition against the entries
// before it reads a pair, so only the Spartans definition gets an answer
// from it; any other (the weapon skins are entries 1 to 7) gets 0 or -1 and
// is asked again with its real appearance. 0x2f2730 reads only RCX (the
// appearance: +0x19, +5+2i, +6+2i) and EDX (the definition), and 0x182ef0
// reads only EAX after the call, so a plain C function stands in for it. The
// weapon-skin calls of 0x2f2730 elsewhere (0x1823c0, 0x60c9b0) are untouched.
//
// Installed once and kept for the life of the process, like the DLL itself:
// "off" only clears the flag, so a travel back to the menu (where restoring
// code under a running Megalo game froze clients, 2026-10-02) changes no
// code. Each machine refuses a build whose bytes differ.
// CU4: RVA 0x2f2730 takes (appearance, definition) and returns uint32 string_id,
// with pair count at appearance+0x19.
// CU5: RVA 0x31d380 takes (appearance, definition, out_found*) and returns a
// const uint8_t* entry (+0 string_id, +4 bit 0 invalid), pair count at +0x2d.
typedef uint32_t(__fastcall *armor_pick_cu4_fn)(const uint8_t *appearance, uint32_t definition);
typedef const uint8_t *(__fastcall *armor_pick_cu5_fn)(const uint8_t *appearance, uint32_t definition,
                                                        uint8_t *out_found);

static void *g_armor_pick;
static volatile LONG g_armor_force;
// 0 not tried, 1 installed, 2 refused (this process gives up on the hook).
static volatile LONG g_armor_state;
static volatile LONG g_armor_logged;
static uint8_t *g_armor_stub; // where the hooked call goes, once g_armor_state is 1; guarded by g_code_lock
// The match is a team game, whether or not the hook below is in: without it
// the Lua dresses everyone in Mk V Classic, which has no separate helmet.
static volatile LONG g_team_game;
// Held while either install changes code. The team armour call and the helmet
// hook's first site are on one page, and each install restores the page's
// protection when it is done.
static SRWLOCK g_code_lock = SRWLOCK_INIT;

static uint32_t __fastcall team_armor_pick_cu4(const uint8_t *appearance, uint32_t definition) {
    armor_pick_cu4_fn orig = (armor_pick_cu4_fn)g_armor_pick;
    if (g_armor_force) {
        uint8_t made_up[0x20] = {0};
        made_up[0x19] = 1;
        uint32_t forced = orig(made_up, definition);
        if (forced + 1u > 1u) {
            if (InterlockedCompareExchange(&g_armor_logged, 1, 0) == 0)
                Log("team armour: the simulation picked a Spartan's armour; forced variant string id 0x%x "
                    "(og_001) for definition 0x%x",
                    forced, definition);
            return forced;
        }
    }
    return orig(appearance, definition);
}

static const uint8_t *__fastcall team_armor_pick_cu5(const uint8_t *appearance, uint32_t definition,
                                                     uint8_t *out_found) {
    armor_pick_cu5_fn orig = (armor_pick_cu5_fn)g_armor_pick;
    if (g_armor_force) {
        uint8_t made_up[0x30] = {0};
        made_up[0x2d] = 1;
        uint8_t dummy_found = 0;
        const uint8_t *forced = orig(made_up, definition, &dummy_found);
        if (forced && !(forced[4] & 1)) {
            uint32_t sid = *(const uint32_t *)forced;
            if (sid + 1u > 1u) {
                if (out_found) *out_found = dummy_found;
                if (InterlockedCompareExchange(&g_armor_logged, 1, 0) == 0)
                    Log("team armour: the simulation picked a Spartan's armour; forced variant string id 0x%x "
                        "(og_001) for definition 0x%x",
                        sid, definition);
                return forced;
            }
        }
    }
    return orig(appearance, definition, out_found);
}

// A writable page within 1.75 GB below `near_at`.
static uint8_t *near_page(uint8_t *near_at) {
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    uintptr_t gran = si.dwAllocationGranularity;
    for (uintptr_t step = gran * 4; step < 0x70000000u && step < (uintptr_t)near_at; step += gran) {
        uint8_t *cand = (uint8_t *)(((uintptr_t)near_at - step) & ~(gran - 1));
        uint8_t *p = (uint8_t *)VirtualAlloc(cand, 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if (p) return p;
    }
    return NULL;
}

// Makes a written page executable, or frees it.
static int seal_page(uint8_t *p, size_t used) {
    DWORD old;
    if (!VirtualProtect(p, 0x1000, PAGE_EXECUTE_READ, &old)) {
        VirtualFree(p, 0, MEM_RELEASE);
        return 0;
    }
    FlushInstructionCache(GetCurrentProcess(), p, used);
    return 1;
}

// A 12-byte `mov rax, imm64; jmp rax` near `near_at`. RAX is not an input of
// armor_pick, and a jump keeps the caller's stack as the call left it. Never
// freed: the hook stays for the life of the process.
static uint8_t *armor_stub(uint8_t *near_at, void *target) {
    uint8_t *p = near_page(near_at);
    if (!p) return NULL;
    helmet_encode_stub(p, target);
    return seal_page(p, HELMET_STUB_SIZE) ? p : NULL;
}

static int team_armor_install_locked(void) {
    if (g_armor_state) return g_armor_state == 1;
    uint8_t *sim = (uint8_t *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) {
        // Not a refusal: the simulation may load later.
        Log("team armour: the simulation DLL is not loaded");
        return 0;
    }
    uint32_t stamp = 0;
    const sim_profile_t *sp = sim_profile(sim, &stamp);
    if (!sp) {
        Log("team armour: refused, unsupported simulation timestamp %08x", stamp);
        g_armor_state = 2;
        return 0;
    }
    volatile LONG64 *word = (volatile LONG64 *)(sim + sp->rva_armor_qword);
    const LONG64 shipped = (LONG64)sp->armor_qword_shipped;
    LONG64 now = *word;
    if (((uintptr_t)word & 7) != 0 || now != shipped) {
        Log("team armour: refused, sim +%x holds %016llx, not %s's call of 0x%x; players keep their own armour "
            "and the Lua swaps it",
            sp->rva_armor_qword, (unsigned long long)now, sp->name, sp->rva_armor_pick);
        g_armor_state = 2;
        return 0;
    }
    uint8_t *site = sim + sp->rva_armor_call;
    void *target = sp->armor_returns_ptr ? (void *)team_armor_pick_cu5 : (void *)team_armor_pick_cu4;
    uint8_t *stub = armor_stub(site, target);
    int64_t delta = stub ? (int64_t)(stub - (site + 5)) : 0;
    if (!stub || delta > INT32_MAX || delta < INT32_MIN) {
        Log("team armour: refused, no memory for the stub within reach of the simulation");
        g_armor_state = 2;
        return 0;
    }
    g_armor_pick = (void *)(sim + sp->rva_armor_pick);
    // Keep surrounding opcode/instruction bytes; replace only the 4-byte rel32
    // inside the aligned 8-byte window via one locked 8-byte write.
    const uint64_t rel32_mask = 0xffffffffull << sp->armor_rel32_shift;
    const LONG64 patched = (LONG64)(((uint64_t)shipped & ~rel32_mask) |
                                    (((uint64_t)(uint32_t)(int32_t)delta) << sp->armor_rel32_shift));
    DWORD old;
    if (!VirtualProtect((void *)word, 8, PAGE_EXECUTE_READWRITE, &old)) {
        Log("team armour: refused, VirtualProtect failed at sim +%x", sp->rva_armor_qword);
        g_armor_state = 2;
        return 0;
    }
    LONG64 was = InterlockedCompareExchange64(word, patched, shipped);
    VirtualProtect((void *)word, 8, old, &old);
    FlushInstructionCache(GetCurrentProcess(), (void *)word, 8);
    if (was != shipped) {
        Log("team armour: refused, sim +%x changed under the install (%016llx)", sp->rva_armor_qword,
            (unsigned long long)was);
        g_armor_state = 2;
        return 0;
    }
    g_armor_stub = stub;
    g_armor_state = 1;
    Log("team armour: hook installed (%s), sim +%x -> stub %p -> team_armor_pick", sp->name, sp->rva_armor_call,
        (void *)stub);
    return 1;
}

static int team_armor_install(void) {
    AcquireSRWLockExclusive(&g_code_lock);
    int installed = team_armor_install_locked();
    ReleaseSRWLockExclusive(&g_code_lock);
    return installed;
}

// Lua C functions: 0 results. Call before the map loads, on every machine.
// "On" installs the hook if it is not in yet and makes every Spartan take
// Mk V Classic from the next spawn or configuration update on.
__declspec(dllexport) int mjolnir_team_armor_on(void *L) {
    (void)L;
    ensure_init();
    InterlockedExchange(&g_team_game, 1);
    if (!team_armor_install()) return 0;
    if (InterlockedExchange(&g_armor_force, 1) == 0) Log("team armour: ON, every Spartan wears Mk V Classic");
    return 0;
}

// "Off" only clears the flag the hook reads; the hook stays, and each player
// wears their own choice again from the next spawn or configuration update.
__declspec(dllexport) int mjolnir_team_armor_off(void *L) {
    (void)L;
    ensure_init();
    InterlockedExchange(&g_team_game, 0);
    if (InterlockedExchange(&g_armor_force, 0) != 0) Log("team armour: off, players wear their own armour");
    return 0;
}

// Game-thread only. The addresses come directly from valid UE4SS handles
// in shields.lua. An old DLL, an unknown build or missing reflection
// support leaves the caller on its regular Lua path.
__declspec(dllexport) int mjolnir_shield_bind(void *L) {
    lc_frame f;
    if (!exe_profile() || !shield_resolve() || !lc_begin(&f, L)) return 0;
    if (lc_top(&f) != 3 || !lc_is_integer(&f, 1) || !lc_is_integer(&f, 2) || !lc_is_integer(&f, 3)) {
        lc_end(&f);
        return 0;
    }
    uintptr_t identity = (uintptr_t)lc_take_integer(&f, 1, 0);
    void *damage = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
    void *unit = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
    uint32_t id = shield_bind(identity, damage, unit);
    if (id) lc_push_integer(&f, id);
    lc_end(&f);
    return id != 0;
}

__declspec(dllexport) int mjolnir_shield_read(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    uint32_t id = (uint32_t)lc_take_integer(&f, 1, 0);
    int want = lc_take_bool(&f, 1);
    float vitality = 0;
    int visible = shield_read(id, want ? &vitality : NULL);
    if (visible >= 0) lc_push_bool(&f, visible);
    if (visible > 0 && want) lc_push_number(&f, vitality);
    lc_end(&f);
    return (visible >= 0) + (visible > 0 && want);
}

// ---------------------------------------------------------- helmet donor

// The helmet of another armour set (helmet_core.h, helmet_exports.md). Three
// functions of the simulation are entered through hooks:
//
//  - 0x481230 builds a local player's configuration, again and again. After
//    it, the hook adds the pair (0, donor): in a MJOLNIR match only, for the
//    first local player, and while that player wears the body the donor was
//    chosen for. The simulation compares the result with the last one and
//    sends a change to every machine by itself, and it writes the pairs anew
//    each time, so clearing the donor needs no undo. The loadout
//    (mjolnir_loadout_set) replaces pairs in the same place; every machine
//    shows those without a hook.
//  - 0x18b080 dresses a player's object placement, at spawn, on a changed
//    configuration, and for an object made from network data. After it, the
//    hook puts the donor's helmet on the placement, and notes the player's
//    color for Lua, which paints it.
//  - 0x31d310 finds the variant a selection names. When it finds none, the
//    hook looks for one the globals do not list (helmet_spare).
//
// Installed once, by the first mjolnir_helmet_ready, _set or _match(true) that
// finds the simulation loaded, and kept for the life of the process,
// like the team armour hook: the DLL is pinned, so a Lua reload finds the same
// module and state, and a map load changes no code of the simulation's. With
// no donor and an empty mask the hooks change nothing.
//
// The hooks run on the simulation's threads. They allocate nothing, take no
// lock and write no log; all they share with Lua is the variables below, each
// read or written in one step.
typedef uint64_t(__fastcall *helmet_dress_fn)(int player, uint32_t definition, const uint8_t *app, int body_type,
                                              uint8_t *placement);
typedef uint64_t(__fastcall *helmet_build_fn)(int slot, void *id_out, uint8_t *config);
typedef const uint8_t *(__fastcall *helmet_pick_fn)(const uint8_t *app, uint32_t definition, uint8_t *found);

#define HELMET_PLAYERS 16
#define HELMET_SEEN 0x1000000
#define HELMET_WORN 0x10000
// The local user slot the donor is for: the first player's. A second player
// on this machine chose no helmet, and was not asked what they own.
#define HELMET_SLOT 0

static struct {
    volatile LONG state; // helmet_state_t; the hooks act on HELMET_INSTALLED only
    volatile LONG choice; // body + 1 << 8 | donor + 1, in one word so that no hook sees half; 0 for none
    volatile LONG match;  // a MJOLNIR match, the only place the donor and the loadout are sent
    volatile LONG loadout[HELMET_MAX_PAIRS]; // LOADOUT_WORD by object definition, 0 for none
    volatile LONG loadout_put;               // how many of them the last configuration got
    volatile LONG paint; // the armor's color + 1 << 8 | the body it is for, in one word; 0 for none
    volatile LONG paint_put;                 // whether it fitted the last configuration
    volatile LONG64 allowed[2];
    volatile LONG64 builder_calls, dress_calls, sent, applied;
    volatile LONG last_send, last_dress; // helmet_why_t of the last donor sent, and of the last pair received
    volatile LONG slots;                // a bit for each local user slot built
    volatile LONG seen[HELMET_PLAYERS]; // HELMET_SEEN | HELMET_WORN | body << 8 | donor, 0xff for none
    volatile LONG painted[HELMET_PLAYERS]; // the color + 1 of each player dressed
    // Written before the hooks are reachable, then only read.
    helmet_dress_fn dress;
    helmet_build_fn build;
    helmet_pick_fn pick;
    helmet_engine_t engine;  // pick there is the hooked one
    helmet_engine_t shipped; // and here the simulation's own
    helmet_spares_t spares;
    volatile LONG64 spare_picks;
    uint8_t *sim;
    helmet_site_t site[HELMET_SITES];
    char why[160]; // guarded by g_code_lock
} g_helmet;

static helmet_mask_t helmet_mask(void) {
    helmet_mask_t mask;
    mask.bits[0] = (uint64_t)ReadAcquire64(&g_helmet.allowed[0]);
    mask.bits[1] = (uint64_t)ReadAcquire64(&g_helmet.allowed[1]);
    return mask;
}

static uint64_t __fastcall helmet_build_hook(int slot, void *id_out, uint8_t *config) {
    uint64_t result = g_helmet.build(slot, id_out, config);
    if (ReadAcquire(&g_helmet.state) != HELMET_INSTALLED || !config) return result;
    InterlockedIncrement64(&g_helmet.builder_calls);
    if (slot >= 0 && slot < 4) InterlockedOr(&g_helmet.slots, 1L << slot);
    if (slot != HELMET_SLOT || !ReadAcquire(&g_helmet.match)) return result;
    // The loadout first: a donor goes with the body that is worn in the end.
    uint32_t loadout[HELMET_MAX_PAIRS];
    for (int i = 0; i < HELMET_MAX_PAIRS; i++) loadout[i] = (uint32_t)ReadAcquire(&g_helmet.loadout[i]);
    InterlockedExchange(&g_helmet.loadout_put, loadout_apply(config + HELMET_CONFIG_APPEARANCE, loadout));
    LONG choice = ReadAcquire(&g_helmet.choice);
    if (choice) {
        helmet_mask_t mask = helmet_mask();
        helmet_why_t why =
            helmet_append(config + HELMET_CONFIG_APPEARANCE, (choice & 0xff) - 1, (choice >> 8 & 0xff) - 1, &mask);
        if (why == HELMET_OK) InterlockedIncrement64(&g_helmet.sent);
        InterlockedExchange(&g_helmet.last_send, why);
    }
    // The color last: it takes three pairs, and only what is left over.
    LONG paint = ReadAcquire(&g_helmet.paint);
    int body = -1, donor;
    if (paint) helmet_pairs(config + HELMET_CONFIG_APPEARANCE, &body, &donor);
    InterlockedExchange(&g_helmet.paint_put, paint && body == (paint & 0xff) &&
                                                 paint_append(config + HELMET_CONFIG_APPEARANCE, (paint >> 8) - 1));
    return result;
}

static uint64_t __fastcall helmet_dress_hook(int player, uint32_t definition, const uint8_t *app, int body_type,
                                             uint8_t *placement) {
    uint64_t result = g_helmet.dress(player, definition, app, body_type, placement);
    if (ReadAcquire(&g_helmet.state) != HELMET_INSTALLED || !app || !placement) return result;
    InterlockedIncrement64(&g_helmet.dress_calls);
    int body, donor, index = player & 0xffff;
    helmet_mask_t mask = helmet_mask();
    helmet_why_t why = helmet_wanted(app, &mask, ReadAcquire(&g_team_game) != 0, &body, &donor);
    if (why == HELMET_OK) {
        why = helmet_wear(&g_helmet.engine, definition, app, body_type, body, donor, placement);
        if (why == HELMET_OK) InterlockedIncrement64(&g_helmet.applied);
    }
    if (why != HELMET_NOTHING) InterlockedExchange(&g_helmet.last_dress, why);
    if (player != -1 && index < HELMET_PLAYERS) {
        InterlockedExchange(&g_helmet.painted[index], paint_read(app) + 1);
        InterlockedExchange(&g_helmet.seen[index], HELMET_SEEN | (why == HELMET_OK ? HELMET_WORN : 0) |
                                                       (body & 0xff) << 8 | (donor & 0xff));
    }
    return result;
}

// Every use of a selection, a Spartan's or a weapon's, asks this one function.
// The game sends no spare selection itself, so this answers for our matches
// and their films only.
static const uint8_t *__fastcall helmet_pick_hook(const uint8_t *app, uint32_t definition, uint8_t *found) {
    const uint8_t *entry = g_helmet.pick(app, definition, found);
    if (entry || !app || ReadAcquire(&g_helmet.state) != HELMET_INSTALLED) return entry;
    entry = helmet_spare(&g_helmet.shipped, &g_helmet.spares, app, definition);
    if (entry) InterlockedIncrement64(&g_helmet.spare_picks);
    return entry;
}

static int helmet_refuse(const char *why) {
    strcpy_s(g_helmet.why, sizeof g_helmet.why, why);
    InterlockedExchange(&g_helmet.state, HELMET_REFUSED);
    Log("helmet: refused, %s; every player wears a whole set", why);
    return 0;
}

// Everything that can fail is done before the first byte of code changes.
static int helmet_install_locked(void) {
    uint8_t *sim = (uint8_t *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    char why[sizeof g_helmet.why];
    if (g_helmet.state == HELMET_INSTALLED) {
        int in = sim == g_helmet.sim;
        for (int i = 0; in && i < HELMET_SITES; i++)
            in = *(volatile uint64_t *)g_helmet.site[i].site == g_helmet.site[i].patched;
        if (in) return 1;
        // One hook without the others is part of the feature: whichever is
        // left passes every call on from here.
        strcpy_s(g_helmet.why, sizeof g_helmet.why, "the hooks are no longer in the simulation");
        InterlockedExchange(&g_helmet.state, HELMET_INERT);
        Log("helmet: %s; every player wears a whole set", g_helmet.why);
        return 0;
    }
    if (g_helmet.state != HELMET_UNTRIED) return 0;
    if (!sim) {
        // Not a refusal: the simulation may load later.
        strcpy_s(g_helmet.why, sizeof g_helmet.why, "the simulation is not loaded yet");
        return 0;
    }
    uint32_t stamp = 0, where = 0;
    const sim_profile_t *sp = sim_profile(sim, &stamp);
    if (!sp || !sp->helmet) {
        snprintf(why, sizeof why, "no addresses for simulation %08x", stamp);
        return helmet_refuse(why);
    }
    if (!helmet_code_ok(sim, g_armor_state == 1 ? g_armor_stub : NULL, &where)) {
        snprintf(why, sizeof why, "sim +%x is not %s's", where, sp->name);
        return helmet_refuse(why);
    }
    // One page: a stub and a trampoline for each site, 32 bytes apart. Never
    // freed once a site has pointed at it.
    uint8_t *page = near_page(sim);
    if (!page) return helmet_refuse("no memory within reach of the simulation");
    const struct {
        uint32_t rva;
        uint64_t shipped;
        const void *hook;
        int length;
    } hooks[HELMET_SITES] = {{HELMET_RVA_DRESS, HELMET_DRESS_SHIPPED, (const void *)helmet_dress_hook, 5},
                             {HELMET_RVA_BUILD, HELMET_BUILD_SHIPPED, (const void *)helmet_build_hook, 5},
                             {HELMET_RVA_PICK, HELMET_PICK_SHIPPED, (const void *)helmet_pick_hook, 6}};
    int encoded = 1;
    for (int i = 0; i < HELMET_SITES; i++) {
        helmet_site_t *s = &g_helmet.site[i];
        s->site = sim + hooks[i].rva;
        s->shipped = hooks[i].shipped;
        helmet_encode_stub(page + 64 * i, hooks[i].hook);
        helmet_encode_trampoline(page + 64 * i + 32, s->shipped, s->site, hooks[i].length);
        encoded = encoded && helmet_encode_jump(s->shipped, s->site, page + 64 * i, &s->patched);
    }
    if (!encoded) {
        VirtualFree(page, 0, MEM_RELEASE);
        return helmet_refuse("the stubs are out of reach of the simulation");
    }
    if (!seal_page(page, 64 * HELMET_SITES)) return helmet_refuse("the stubs could not be made executable");
    g_helmet.dress = (helmet_dress_fn)(void *)(page + 32);
    g_helmet.build = (helmet_build_fn)(void *)(page + 96);
    g_helmet.pick = (helmet_pick_fn)(void *)(page + 160);
    g_helmet.sim = sim;
    void *call = sim + HELMET_RVA_GLOBALS;
    memcpy(&g_helmet.engine.globals, &call, sizeof call);
    call = sim + HELMET_RVA_PICK;
    memcpy(&g_helmet.engine.pick, &call, sizeof call);
    call = sim + HELMET_RVA_TAG;
    memcpy(&g_helmet.engine.tag, &call, sizeof call);
    call = sim + HELMET_RVA_SET_REGION;
    memcpy(&g_helmet.engine.set_region, &call, sizeof call);
    g_helmet.engine.bases = (uint8_t *const volatile *)(sim + HELMET_RVA_TAG_BASES);
    g_helmet.shipped = g_helmet.engine;
    g_helmet.shipped.pick = g_helmet.pick;
    MemoryBarrier();

    helmet_state_t done = helmet_swap_all(g_helmet.site, helmet_swap_code);
    if (done == HELMET_REFUSED) return helmet_refuse("the simulation's code could not be changed; it is as shipped");
    if (done == HELMET_INERT) {
        strcpy_s(g_helmet.why, sizeof g_helmet.why, "not every hook could be placed; those that are in pass every call on");
        InterlockedExchange(&g_helmet.state, HELMET_INERT);
        Log("helmet: refused, %s", g_helmet.why);
        return 0;
    }
    g_helmet.why[0] = 0;
    InterlockedExchange(&g_helmet.state, HELMET_INSTALLED);
    Log("helmet: hooks installed (%s), sim +%x, +%x and +%x", sp->name, HELMET_RVA_DRESS, HELMET_RVA_BUILD,
        HELMET_RVA_PICK);
    return 1;
}

// 1 when the hooks are in; else 0 and why not.
static int helmet_install(char *why, size_t cap) {
    ensure_init();
    AcquireSRWLockExclusive(&g_code_lock);
    int installed = helmet_install_locked();
    strcpy_s(why, cap, installed ? "ok" : g_helmet.why);
    ReleaseSRWLockExclusive(&g_code_lock);
    return installed;
}

static int helmet_answer(lc_frame *f, int ok, const char *why) {
    lc_push_bool(f, ok);
    lc_push_text(f, why);
    lc_end(f);
    return 2;
}

// Lua: mjolnir_helmet_ready() -> true, "ok" or false, why. Installs the hooks
// on the first call that finds the simulation loaded.
__declspec(dllexport) int mjolnir_helmet_ready(void *L) {
    char why[sizeof g_helmet.why];
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int installed = helmet_install(why, sizeof why);
    return helmet_answer(&f, installed, why);
}

// Lua: mjolnir_helmet_allowed(hex) -> true, "ok" or false, why. The selections
// that have a head and a body of their own, as 1 to 32 hex digits with
// selection 0 in the lowest bit. Anything else empties the mask.
__declspec(dllexport) int mjolnir_helmet_allowed(void *L) {
    char hex[40];
    size_t length = 0;
    helmet_mask_t mask;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int have = lc_take_string(&f, 1, hex, sizeof hex, &length);
    int ok = helmet_parse_mask(hex, have ? length : 0, &mask);
    InterlockedExchange64(&g_helmet.allowed[0], (LONG64)mask.bits[0]);
    InterlockedExchange64(&g_helmet.allowed[1], (LONG64)mask.bits[1]);
    return helmet_answer(&f, ok, ok ? "ok" : "not 1 to 32 hex digits; nothing is allowed now");
}

// The selection at `index`, removed; -1 when it is not one.
static int helmet_take_selection(lc_frame *f, int index) {
    double value = -1;
    if (lc_is_string(f, index)) lc_drop(f, index); else value = lc_take_number(f, index, -1);
    return value >= 0 && value < HELMET_MAX_SELECTIONS && value == (int)value ? (int)value : -1;
}

// Lua: mjolnir_helmet_set(donor, body) -> true, "ok" or false, why. The set
// the first local player's helmet comes from, and the set it was chosen for:
// under any other the donor is not sent. After a false there is no donor.
__declspec(dllexport) int mjolnir_helmet_set(void *L) {
    char why[sizeof g_helmet.why];
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int body = helmet_take_selection(&f, 2); // the second first: taking one moves those after it
    int donor = helmet_take_selection(&f, 1);
    helmet_mask_t mask = helmet_mask();
    int ok = helmet_install(why, sizeof why);
    if (ok && donor < 0) {
        ok = 0;
        strcpy_s(why, sizeof why, "the donor is not a selection from 0 to 127");
    } else if (ok && body < 0) {
        ok = 0;
        strcpy_s(why, sizeof why, "the body is not a selection from 0 to 127");
    } else if (ok) {
        helmet_why_t bad = donor == body                    ? HELMET_SAME_SET
                           : !helmet_allowed(&mask, donor) ? HELMET_DONOR_NOT_ALLOWED
                           : !helmet_allowed(&mask, body)  ? HELMET_BODY_NOT_ALLOWED
                                                            : HELMET_OK;
        ok = bad == HELMET_OK;
        strcpy_s(why, sizeof why, helmet_why_text(bad));
    }
    InterlockedExchange(&g_helmet.choice, ok ? (body + 1) << 8 | (donor + 1) : 0);
    return helmet_answer(&f, ok, why);
}

// Lua: mjolnir_helmet_clear() -> true. No donor: the body's own helmet, here
// and on the other machines from the next configuration on.
__declspec(dllexport) int mjolnir_helmet_clear(void *L) {
    InterlockedExchange(&g_helmet.choice, 0);
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    lc_push_bool(&f, 1);
    lc_end(&f);
    return 1;
}

// Lua: mjolnir_loadout_set(text) -> true, "ok" or false, why. Skins the first
// local player wears in MJOLNIR matches only, all of them at once
// (loadout_parse); an empty text for none. After a false there are none. A
// selection the globals do not have names a model variant (HELMET_SPARE_CODE).
__declspec(dllexport) int mjolnir_loadout_set(void *L) {
    char text[512], why[sizeof g_helmet.why] = "ok";
    uint32_t words[HELMET_MAX_PAIRS];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int have = lc_take_string(&f, 1, text, sizeof text, &length) && length < sizeof text;
    int ok = loadout_parse(text, have ? length : 0, words) && have;
    if (!ok) strcpy_s(why, sizeof why, "not a list of definition:selection:chosen");
    else if (length && !helmet_install(why, sizeof why)) ok = 0;
    for (int i = 0; i < HELMET_MAX_PAIRS; i++) InterlockedExchange(&g_helmet.loadout[i], ok ? (LONG)words[i] : 0);
    return helmet_answer(&f, ok, why);
}

// Lua: mjolnir_paint_set(color, body) -> true, "ok" or false, why. The armor
// color of the first local player in MJOLNIR matches, 7 bits each of red,
// green and blue, while they wear the set with selection `body`; nil for
// none. After a false there is none.
__declspec(dllexport) int mjolnir_paint_set(void *L) {
    char why[sizeof g_helmet.why] = "ok";
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int body = helmet_take_selection(&f, 2); // the second first: taking one moves those after it
    long long color = lc_is_string(&f, 1) ? -2 : lc_take_integer(&f, 1, -1);
    int ok = color >= -1 && color <= PAINT_MOST && (color < 0 || body >= 0);
    if (!ok) strcpy_s(why, sizeof why, body < 0 ? "the body is not a selection from 0 to 127" : "not a color");
    else if (color >= 0 && !helmet_install(why, sizeof why)) ok = 0;
    InterlockedExchange(&g_helmet.paint, ok && color >= 0 ? ((LONG)color + 1) << 8 | body : 0);
    return helmet_answer(&f, ok, why);
}

// Lua: mjolnir_paint_get(player) -> the color simulation player 0 to 15 was
// last dressed with, or nil.
__declspec(dllexport) int mjolnir_paint_get(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long player = lc_is_string(&f, 1) ? -1 : lc_take_integer(&f, 1, -1);
    LONG color = player >= 0 && player < HELMET_PLAYERS ? ReadAcquire(&g_helmet.painted[player]) : 0;
    if (color) lc_push_integer(&f, color - 1); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}

// Lua: mjolnir_helmet_match(on) -> as mjolnir_helmet_ready, for MJOLNIRLevelLoader.
// Whether the map about to load is a MJOLNIR match: a donor is sent in no
// other game. On installs the hooks, so a machine whose player mixes nothing
// has them too. Off always answers true.
__declspec(dllexport) int mjolnir_helmet_match(void *L) {
    char why[sizeof g_helmet.why] = "ok";
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int on = lc_take_bool(&f, 1);
    InterlockedExchange(&g_helmet.match, on);
    return helmet_answer(&f, on ? helmet_install(why, sizeof why) : 1, why);
}

// Lua: mjolnir_helmet_get(player) -> body, donor, worn: what simulation player
// 0 to 15 was last dressed from. nil for a selection the player did not send,
// and a single nil for a player not dressed yet. `worn` is whether the donor's
// helmet went on.
__declspec(dllexport) int mjolnir_helmet_get(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long player = lc_is_string(&f, 1) ? -1 : lc_take_integer(&f, 1, -1);
    LONG seen = player >= 0 && player < HELMET_PLAYERS ? ReadAcquire(&g_helmet.seen[player]) : 0;
    if (!(seen & HELMET_SEEN)) {
        lc_push_nil(&f);
        lc_end(&f);
        return 1;
    }
    for (int shift = 8; shift >= 0; shift -= 8) {
        int selection = seen >> shift & 0xff;
        if (selection < HELMET_MAX_SELECTIONS) lc_push_integer(&f, selection); else lc_push_nil(&f);
    }
    lc_push_bool(&f, (seen & HELMET_WORN) != 0);
    lc_end(&f);
    return 3;
}

// Lua: mjolnir_helmet_state() -> a table, for a live test. Changes nothing and
// does not install.
__declspec(dllexport) int mjolnir_helmet_state(void *L) {
    static const char *const names[] = {"waiting", "installed", "refused", "inert"};
    char why[sizeof g_helmet.why];
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    AcquireSRWLockShared(&g_code_lock);
    strcpy_s(why, sizeof why, g_helmet.why);
    ReleaseSRWLockShared(&g_code_lock);
    helmet_mask_t mask = helmet_mask();
    int allowed = 0;
    for (int i = 0; i < HELMET_MAX_SELECTIONS; i++) allowed += helmet_allowed(&mask, i);
    LONG choice = ReadAcquire(&g_helmet.choice);
    int loadout = 0;
    for (int i = 0; i < HELMET_MAX_PAIRS; i++) loadout += ReadAcquire(&g_helmet.loadout[i]) != 0;
    lc_push_table(&f, 0, 19);
    lc_field_integer(&f, "paint_put", ReadAcquire(&g_helmet.paint_put));
    lc_field_integer(&f, "spare_picks", ReadAcquire64(&g_helmet.spare_picks));
    lc_field_integer(&f, "loadout", loadout);
    lc_field_integer(&f, "loadout_put", ReadAcquire(&g_helmet.loadout_put));
    lc_field_text(&f, "state", names[ReadAcquire(&g_helmet.state) & 3]);
    lc_field_text(&f, "why", why);
    lc_field_integer(&f, "donor", (choice & 0xff) - 1);
    lc_field_integer(&f, "body", (choice >> 8 & 0xff) - 1);
    lc_field_bool(&f, "match", ReadAcquire(&g_helmet.match) != 0);
    lc_field_integer(&f, "allowed", allowed);
    lc_field_bool(&f, "team_game", ReadAcquire(&g_team_game) != 0);
    lc_field_integer(&f, "slots", ReadAcquire(&g_helmet.slots));
    lc_field_integer(&f, "builder_calls", ReadAcquire64(&g_helmet.builder_calls));
    lc_field_integer(&f, "dress_calls", ReadAcquire64(&g_helmet.dress_calls));
    lc_field_integer(&f, "sent", ReadAcquire64(&g_helmet.sent));
    lc_field_integer(&f, "applied", ReadAcquire64(&g_helmet.applied));
    lc_field_text(&f, "last_send", helmet_why_text((int)ReadAcquire(&g_helmet.last_send)));
    lc_field_text(&f, "last_dress", helmet_why_text((int)ReadAcquire(&g_helmet.last_dress)));
    lc_end(&f);
    return 1;
}

/* Pinned for the life of the process. The game keeps calling the hooks this
   DLL installs, and a UE4SS mod reload (Ctrl+R) closes the Lua state that
   loaded it, which unloaded the code under them: the host crashed executing
   freed memory (two PCs, 2026-10-03). Pinned, a reload's package.loadlib
   finds the same module, statics and all, and the install guards skip a
   second install. */
BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        HMODULE pinned;
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN, (LPCWSTR)h, &pinned);
    }
    return TRUE;
}

// Lua: mjolnir_map_call(export, request) -> the reply, as the export would
// have written it to its reply file. `export` is one of the request exports
// above; nil for any other name (the caller then uses the files).
__declspec(dllexport) int mjolnir_map_call(void *L) {
    static const struct {
        const char *name, *request;
        int (*fn)(void *);
    } calls[] = {
        {"mjolnir_worlds_known", "world_request.txt", mjolnir_worlds_known},
        {"mjolnir_mount_paks", "mount_request.txt", mjolnir_mount_paks},
        {"mjolnir_unmount_paks", "unmount_request.txt", mjolnir_unmount_paks},
        {"mjolnir_scenario_add", "scenario_request.txt", mjolnir_scenario_add},
        {"mjolnir_scenario_place", "place_request.txt", mjolnir_scenario_place},
    };
    static char text[16384];
    char name[64];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int named = lc_take_string(&f, 1, name, sizeof name, NULL);
    int have_text = lc_take_string(&f, 1, text, sizeof text, &length) && length < sizeof text;
    int which = -1;
    for (int i = 0; named && have_text && i < (int)(sizeof calls / sizeof calls[0]); i++)
        if (strcmp(name, calls[i].name) == 0) which = i;
    if (which < 0 || g_call.active) {
        lc_push_nil(&f);
        lc_end(&f);
        return 1;
    }
    g_call.active = 1;
    g_call.request = calls[which].request;
    g_call.text = text;
    g_call.length = length;
    g_call.replied = 0;
    g_call.reply_length = 0;
    calls[which].fn(NULL);
    g_call.active = 0;
    if (g_call.replied)
        lc_push_string(&f, g_call.reply, g_call.reply_length);
    else
        lc_push_text(&f, "error no reply");
    lc_end(&f);
    return 1;
}

static int hex_digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

// Lua: mjolnir_megalo_variant_hex(hex) -> true once installed, false when
// refused. As mjolnir_megalo_variant, with the variant as an argument instead
// of native\variant.mglo read straight back. Hex, because a string read
// through lua_channel.h ends at its first zero byte, and a variant has many:
// raw bytes arrived cut short and every one failed validation (2026-11-25).
// nil when this cannot take it (the caller then has the DLL read the file).
__declspec(dllexport) int mjolnir_megalo_variant_hex(void *L) {
    static char hex[0x10001];
    static unsigned char buf[0x8000];
    size_t length = 0;
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int have = lc_take_string(&f, 1, hex, sizeof hex, &length);
    int decoded = have && length < sizeof hex && length % 2 == 0 && length / 2 <= sizeof buf;
    size_t n = decoded ? length / 2 : 0;
    for (size_t i = 0; decoded && i < n; i++) {
        int hi = hex_digit(hex[2 * i]), lo = hex_digit(hex[2 * i + 1]);
        if (hi < 0 || lo < 0) decoded = 0;
        else buf[i] = (unsigned char)(hi << 4 | lo);
    }
    if (decoded) lc_push_bool(&f, install_variant_bytes(buf, n)); else lc_push_nil(&f);
    lc_end(&f);
    return 1;
}
