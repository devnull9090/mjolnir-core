/* Levitating pickups hold their place (#535): levitate_core.h says why. The
 * host and every client run the pass once each time the engine builds the
 * map variant from the scenario (CU4 sim 0x32cc00 / CU5 sim 0x34e010): at new map, and when Forge
 * reverts to the map's own layout. levitate_tick then runs on the main tick.
 * Included after Lobby's simulation helpers and forge_doors_runtime.h. */
#include "levitate_core.h"

typedef uint64_t(__fastcall *mv_build_t)(unsigned char *mv, uint64_t a2, uint64_t a3, uint64_t a4);
static mv_build_t mv_build_trampoline;
static unsigned char *lv_base;
static const sim_runtime_profile *lv_profile;
/* Where each entry the last pass made Fixed stood, and each entry's place
   in that list (-1 none). Simulation thread only: the pass and the main
   tick both run there. */
static struct { float at[3]; } lv_track[LEVITATE_MAX_POINTS];
static short lv_track_of[LEVITATE_ENTRIES];
static int lv_tracked;
/* mov [rsp+18h],rbx; push rbp/rsi/rdi/r12-r15; sub rsp,20h; mov r15,rcx;
   mov rbx,[rip+x]; two stores of rbx; mov [rip+x],rcx. */
static const unsigned char MV_BUILD[] = {0x48, 0x89, 0x5C, 0x24, 0x18, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55,
                                         0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x4C, 0x8B, 0xF9, 0x48,
                                         0x8B, 0x1D, 0,    0,    0,    0,    0x48, 0x89, 0x5C, 0x24, 0x60, 0x48,
                                         0x89, 0x5C, 0x24, 0x68, 0x48, 0x89, 0x0D, 0,    0,    0,    0};
static const unsigned char MV_BUILD_MASK[] = {1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
                                              1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0};
typedef char mv_build_mask_fits[sizeof MV_BUILD_MASK == sizeof MV_BUILD ? 1 : -1];
/* The first seven instructions: no rip-relative operand among them. */
#define MV_BUILD_STOLEN 14

static unsigned char *lv_block(uint32_t handle, unsigned index, unsigned dwords) {
    if (handle == UINT32_MAX || !lv_profile) return NULL;
    unsigned char *base = ((unsigned char **)(lv_base + lv_profile->rva_block_bases))[handle >> 28];
    return base ? base + ((uint64_t)handle + (uint64_t)index * dwords) * 4 : NULL;
}

/* The object tag a variant entry makes: its palette entry's variant, as the
   engine resolves it (a palette entry can be repointed at run time). */
static uint32_t lv_entry_tag(const unsigned char *scenario, const unsigned char *entry) {
    if (!lv_profile) return UINT32_MAX;
    int flat = *(const int16_t *)(entry + 2), count = *(const int *)(scenario + lv_profile->scenario_palettes);
    unsigned variant = entry[0x2e];
    if (flat < 0 || count < 0 || count > 16) return UINT32_MAX;
    for (int p = 0; p < count; p++) {
        unsigned char *palette = lv_block(*(const uint32_t *)(scenario + lv_profile->scenario_palettes + 4), (unsigned)p, 5);
        int entries = palette ? *(int *)(palette + 8) : -1;
        if (entries < 0 || entries > 256) return UINT32_MAX;
        if (flat < entries) {
            unsigned char *row = lv_block(*(uint32_t *)(palette + 0x0c), (unsigned)flat, 7);
            int variants = row ? *(int *)(row + 4) : 0;
            if (variants <= 0 || variants > 256 || variant >= (unsigned)variants) return UINT32_MAX;
            unsigned char *v = lv_block(*(uint32_t *)(row + 8), variant, 6);
            return v ? *(uint32_t *)(v + 0x10) : UINT32_MAX;
        }
        flat -= entries;
    }
    return UINT32_MAX;
}

/* Whether a tag is a weapon or equipment. The table stores the group's four
   letters reversed. */
static int lv_pickup_tag(uint32_t tag) {
    if (tag == UINT32_MAX || !(tag >> 16) || !lv_profile) return 0;
    unsigned char *table = *(unsigned char **)(lv_base + lv_profile->rva_tag_table);
    if (!table || *(uint32_t *)(table + 0x28) != 0x64407440 || !table[0x31] || *(uint32_t *)(table + 0x20) != 0x30)
        return 0;
    unsigned index = tag & 0xffff, count = *(uint32_t *)(table + 0x44);
    unsigned char *data = *(unsigned char **)(table + 0x50);
    if (!data || index >= count) return 0;
    unsigned char *slot = data + (size_t)index * 0x30;
    if (*(uint16_t *)slot != (uint16_t)(tag >> 16)) return 0;
    return !memcmp(slot + 4, "paew", 4) || !memcmp(slot + 4, "piqe", 4);
}

static void levitate_pass(unsigned char *mv) {
    unsigned char *scenario = lv_profile ? *(unsigned char **)(lv_base + lv_profile->rva_scenario) : NULL;
    lv_tracked = 0;
    memset(lv_track_of, 0xff, sizeof lv_track_of);
    if (!mv || !scenario || !lv_profile) return;
    const struct { size_t at; unsigned stride, limit; } lanes[] = {
        {lv_profile->scenario_weapons, 212, 128},
        {lv_profile->scenario_equipment, 180, 256},
    };
    float points[LEVITATE_MAX_POINTS][3];
    int count = 0, placed = 0;
    for (int l = 0; l < 2; l++) {
        int n = *(int *)(scenario + lanes[l].at);
        if (n <= 0 || n > (int)lanes[l].limit) continue;
        unsigned char *first = lv_block(*(uint32_t *)(scenario + lanes[l].at + 4), 0, lanes[l].stride / 4);
        if (!first) continue;
        placed += n;
        count += levitate_points(first, n, lanes[l].stride, points, count, LEVITATE_MAX_POINTS);
    }
    int fixed = 0;
    for (int i = 0; count && i < LEVITATE_ENTRIES; i++) {
        unsigned char *entry = LEVITATE_ENTRY_AT(mv, lv_profile->mv_entry_table, i);
        if (!(entry[0] & 1) || (entry[0x46] & 0xc0) || !lv_pickup_tag(lv_entry_tag(scenario, entry))) continue;
        if (!levitate_entry_fixed(entry, (const float(*)[3])points, count)) continue;
        fixed++;
        if (lv_tracked < LEVITATE_MAX_POINTS) {
            lv_track_of[i] = (short)lv_tracked;
            memcpy(lv_track[lv_tracked++].at, entry + 0x8, sizeof lv_track[0].at);
        }
    }
    fireteam_log("levitate: %d of %d pickup placements at rest, %d variant entr%s Fixed", count, placed, fixed,
                 fixed == 1 ? "y" : "ies");
}

/* Simulation thread. The engine's build first; then the pass, which never
   lets a fault escape into the engine. */
static uint64_t __fastcall hook_mv_build(unsigned char *mv, uint64_t a2, uint64_t a3, uint64_t a4) {
    uint64_t built = mv_build_trampoline(mv, a2, a3, a4);
    __try {
        levitate_pass(mv);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("levitate: faulted reading the scenario; the variant is left as built");
    }
    return built;
}

/* Main tick, simulation thread. A carried levitating pickup loses its fixed
   flag before it can be dropped (levitate_release_carried). Rather than hook
   the pickup (the simulation's pickup and drop paths are not mapped, and a
   drop, a death or a swap, can come on any tick after it), this walks the
   object table each tick while the map has levitating pickups, with no
   allocation: a carried object (+0x14 set) still flagged fixed, whose
   variant entry (+0x1c) is one the pass made Fixed and still is. The entry
   itself no longer names its object once the object is taken (+4 is -1). A
   few thousand slots at most, almost all rejected on their first read. */
static void levitate_tick(void) {
    if (!lv_tracked || !lv_base || !lv_profile) return;
    __try {
        unsigned char *tls = sim_tls_block(), *g = tls ? *(unsigned char **)(tls + 0x60) : NULL;
        if (!g || g[0] || !g[1] || g[0x10] != 3) return;
        unsigned char *table = *(unsigned char **)(tls + 0x20);
        if (!table || *(uint32_t *)(table + 0x28) != 0x64407440 || !table[0x31] || *(uint32_t *)(table + 0x20) != 0x18)
            return;
        unsigned maximum = *(uint32_t *)(table + 0x2c), count = *(uint32_t *)(table + 0x44);
        unsigned char *data = *(unsigned char **)(table + 0x50), *bits = *(unsigned char **)(table + 0x58);
        if (!data || !bits || maximum > 4096 || count > maximum) return;
        unsigned char *mv = NULL;
        for (unsigned i = 0; i < count; i++) {
            if (!(bits[i / 8] & (1u << (i % 8)))) continue;
            unsigned char *slot = data + (size_t)i * 0x18, *object = *(unsigned char **)(slot + 0x10);
            if (!object || *(uint32_t *)(object + 0x14) == UINT32_MAX || !(*(uint32_t *)(object + 0xdc) & 0x40))
                continue;
            int entry = *(int16_t *)(object + 0x1c);
            int k = entry >= 0 && entry < LEVITATE_ENTRIES ? lv_track_of[entry] : -1;
            if (k < 0) continue;
            if (!mv && !(mv = ((unsigned char *(*)(void))(lv_base + lv_profile->rva_live_mv))())) return;
            if (!levitate_still_fixed(LEVITATE_ENTRY_AT(mv, lv_profile->mv_entry_table, entry), lv_track[k].at)) continue;
            if (levitate_release_carried(object))
                fireteam_log("levitate: entry %d's pickup %04x%04x is carried, so it falls when dropped", entry,
                             *(uint16_t *)slot, i);
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        lv_tracked = 0;
        fireteam_log("levitate: faulted checking carried pickups; stopped until the next map");
    }
}

static const char *hook_levitate(void) {
    static char why[80];
    if (mv_build_trampoline) return "already hooked";
    unsigned char *sim = (unsigned char *)GetModuleHandleA("HaloSimulation_tag_release.dll");
    if (!sim) return "simulation DLL not loaded";
    IMAGE_NT_HEADERS64 *nt = (IMAGE_NT_HEADERS64 *)(sim + ((IMAGE_DOS_HEADER *)sim)->e_lfanew);
    DWORD stamp = nt->FileHeader.TimeDateStamp;
    const sim_runtime_profile *profile = sim_runtime_profile_for_stamp(stamp);
    if (!profile) {
        snprintf(why, sizeof why, "unsupported simulation build %08lx, left alone", stamp);
        return why;
    }
    lv_base = sim;
    lv_profile = profile;
    int hits;
    unsigned char *fn = scan_get(SCAN_MV_BUILD, &hits);
    if (!fn) {
        snprintf(why, sizeof why, "variant build matched %d times, left alone", hits);
        return why;
    }
    mv_build_trampoline = (mv_build_t)inline_hook(fn, MV_BUILD_STOLEN, (void *)hook_mv_build);
    return mv_build_trampoline ? "hooked" : "could not hook";
}
