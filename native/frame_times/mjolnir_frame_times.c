/*
 * MJOLNIR frame times: `stat unit`'s Game, Draw, RHIT and GPU, for Lua.
 *
 * A bench (MJOLNIRHud Scripts/bench.lua) times whole frames, which says what a
 * change costs but not where: a frame is as slow as the slowest of the game
 * thread, the render thread and the GPU. `stat unit` names that one, and it
 * works in this Shipping build, but it only draws its numbers; nothing
 * reflected holds them. They are engine globals, cycle counts written each
 * frame, which FStatUnitData::DrawStat reads:
 *
 *     GGameThreadTime, GGameThreadTimeCriticalPath,
 *     GRenderThreadTime, GRenderThreadTimeCriticalPath, GRHIThreadTime,
 *     GDynamicRHI->RHIGetGPUFrameCycles(0)
 *
 * and turns into milliseconds with FPlatformTime::SecondsPerCycle. This finds
 * DrawStat's opening by a byte pattern (the exe's .text, refused unless it
 * matches exactly once) and decodes those addresses from its RIP-relative
 * loads at run time; no displacement is baked in, so an update that only moves
 * data still resolves (docs/performance.md, "Where a frame goes"). After a
 * game update, tools/pe/statunit_pattern.py checks the pattern against the
 * new exe and, if it no longer matches, finds DrawStat again and prints a new
 * one with its offsets.
 *
 * Game here includes the game thread's wait for the GPU, as stat unit's does
 * in this build; the critical-path figures leave waits out.
 *
 * Lua has no C API here (UE4SS does not export it), so the calls take no
 * arguments and answer in a file:
 *
 *   package.loadlib(dll, "mjolnir_frame_times_sample")  every frame: adds the
 *       last frame's figures to a running sum.
 *   package.loadlib(dll, "mjolnir_frame_times_flush")   writes the means since
 *       the last flush to native\frame_times.txt and starts a new sum:
 *
 *       ok <frames> <game> <game_cp> <draw> <draw_cp> <rhit> <gpu>
 *
 *   in milliseconds, or `error <why>` when DrawStat was not found. The first
 *   call of either finds it (one scan of .text, a few hundred milliseconds).
 *
 * Both run on the game thread, inside the Lua call.
 *
 * A recorder, for finding where single long frames went (a mean hides them):
 *
 *   package.loadlib(dll, "mjolnir_frame_times_record")  starts a thread that
 *       watches GGameThreadTime about every half millisecond and, each time
 *       it changes (once a frame), keeps that frame's figures in a ring of
 *       the last 65536 frames (about 18 minutes at 60 fps). Calling it again
 *       does nothing. It costs the game thread nothing.
 *   package.loadlib(dll, "mjolnir_frame_times_record_dump")  writes the ring
 *       to nativerame_record.csv, oldest first:
 *
 *       clock,frame,game,game_cp,draw,draw_cp,rhit,gpu
 *
 *   `clock` is seconds on Lua's os.clock (the CRT's clock()), so a frame
 *   lines up with hitches.log; `frame` is the time since the frame before,
 *   to the watch's half millisecond.
 */
#define _CRT_SECURE_NO_WARNINGS
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include "../lobby/lua_channel.h"
#include "hud_view.h"
#include "hud_motion.h"
#include <float.h>

/* Optional HUD exports. Only the game thread calls these. They share no
 * state with frame timing or the recorder thread. Lua passes the addresses
 * of validated UE4SS handles during binding and opaque IDs thereafter. */
enum hud_kind { HUD_TRANSFORM, HUD_CAMERA, HUD_PROMPT };
static int hud_bind_lua(void *L, enum hud_kind kind) {
    lc_frame f;
    if (!ue_getters_resolve() || !lc_begin(&f, L)) return 0;
    int count = lc_top(&f);
    uint32_t id = 0;
    if (((count == 1 && kind == HUD_TRANSFORM) || count == 2) &&
        lc_is_integer(&f, 1) && (count == 1 || lc_is_integer(&f, 2))) {
        void *object = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
        uintptr_t actor = (uintptr_t)lc_take_integer(&f, 1, 0);
        if (kind == HUD_CAMERA) {
            if (hud_properties_resolve()) id = hud_bind_camera(object, (void *)actor);
        } else if (kind == HUD_PROMPT) {
            id = hud_bind_prompt(object, actor);
        } else if (count == 1 || actor) {
            id = hud_bind(object, actor);
        }
    }
    if (id) lc_push_integer(&f, id);
    lc_end(&f);
    return id != 0;
}

__declspec(dllexport) int mjolnir_hud_bind(void *L) { return hud_bind_lua(L, HUD_TRANSFORM); }
__declspec(dllexport) int mjolnir_hud_bind_camera(void *L) { return hud_bind_lua(L, HUD_CAMERA); }
__declspec(dllexport) int mjolnir_hud_bind_prompt(void *L) { return hud_bind_lua(L, HUD_PROMPT); }

__declspec(dllexport) int mjolnir_hud_read(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long id = lc_take_integer(&f, 1, 0);
    hud_sample v = {0};
    int n = id > 0 && id <= UINT32_MAX ? hud_read((uint32_t)id, &v) : 0;
    if (n == 1) {
        lc_push_bool(&f, v.visible);
    } else if (n) {
        for (int i = 0; i < 3; i++) lc_push_number(&f, v.position[i]);
        if (n == 6) {
            lc_push_number(&f, v.angles[0]);
            lc_push_number(&f, v.angles[1]);
            lc_push_number(&f, v.fov);
        }
    }
    lc_end(&f);
    return n;
}

/* Exactly two widgets for a feed row, four for a waypoint. No pointers
 * cross the Lua boundary again while the group is bound. */
__declspec(dllexport) int mjolnir_hud_bind_widgets(void *L) {
    lc_frame f;
    if (!ue_getters_resolve() || !lc_begin(&f, L)) return 0;
    int n = lc_top(&f);
    uint32_t id = 0;
    void *objects[4] = {0};
    if (n == 2 || n == 4) {
        for (int i = 0; i < n; i++) {
            if (!lc_is_integer(&f, 1)) goto done;
            objects[i] = (void *)(uintptr_t)lc_take_integer(&f, 1, 0);
            if (!objects[i]) goto done;
        }
        id = hud_bind_widgets(objects[0], objects[1], objects[2], objects[3]);
        if (id) lc_push_integer(&f, id);
    }
done:
    lc_end(&f);
    return id != 0;
}

/* Both calls start with id, x, y, opacity. A row adds RGBA. A waypoint
 * adds arrow visibility, offset, angle and the label's vertical offset. */
__declspec(dllexport) int mjolnir_hud_move_widgets(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int n = lc_top(&f) - 1, ok = 0;
    double v[8];
    if ((n != 7 && n != 8) || !lc_is_integer(&f, 1)) goto done;
    long long id = lc_take_integer(&f, 1, 0);
    if (id <= 0 || id > UINT32_MAX) goto done;
    for (int i = 0; i < n; i++) {
        if (lc_is_nil(&f, 1)) {
            lc_drop(&f, 1);
            v[i] = NAN;
        } else {
            v[i] = lc_take_number(&f, 1, NAN);
            if (!isfinite(v[i]) || fabs(v[i]) > FLT_MAX) goto done;
        }
    }
    if (isnan(v[0]) != isnan(v[1])) goto done;
    if (n == 7) {
        if (isnan(v[3]) != isnan(v[4]) || isnan(v[3]) != isnan(v[5]) || isnan(v[3]) != isnan(v[6])) goto done;
        ok = hud_move_row((uint32_t)id, v[0], v[1], v[2], v[3], v[4], v[5], v[6]);
    } else {
        if (!isnan(v[3]) && v[3] != 1 && v[3] != 4) goto done;
        if (isnan(v[4]) != isnan(v[5]) || isnan(v[4]) != isnan(v[6])) goto done;
        ok = hud_move_waypoint((uint32_t)id, v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]);
    }
done:
    if (ok) lc_push_bool(&f, 1);
    lc_end(&f);
    return ok;
}

/* FStatUnitData::DrawStat from its first `vmovsd xmm3, SecondsPerCycle`
   through the GPU loop's virtual call, CU4 (2026-10-17), at RVA 0x675b125.
   -1 is a wildcard: every RIP displacement, call target, long jump and the
   virtual call's slot. */
static const short pattern[] = {
    0xC5, 0xFB, 0x10, 0x1D, -1, -1, -1, -1, 0xC4, 0xE2, 0xE1, 0xA9, 0x15, -1, -1, -1,
    -1, 0xC4, 0xC1, 0x73, 0xC2, 0xC3, 0x00, 0xC4, 0xE3, 0x71, 0x4B, 0xC2, 0x00, 0xC5, 0xEB, 0x5C,
    0xC8, 0xC4, 0xC1, 0x7B, 0x11, 0x97, 0x38, 0x01, 0x00, 0x00, 0xC5, 0xFB, 0x10, 0x35, -1, -1,
    -1, -1, 0xC5, 0xFB, 0x10, 0x3D, -1, -1, -1, -1, 0xC4, 0xC1, 0x7A, 0x10, 0x97, 0x90,
    0x00, 0x00, 0x00, 0x8B, 0x05, -1, -1, -1, -1, 0xC5, 0x7B, 0x10, 0x05, -1, -1, -1,
    -1, 0x48, 0x8B, 0x0D, -1, -1, -1, -1, 0xC5, 0xF3, 0x5A, 0xC1, 0xC5, 0xFA, 0x59, 0x0D,
    -1, -1, -1, -1, 0xC5, 0xF2, 0x5A, 0xC1, 0xC4, 0xC1, 0x7A, 0x11, 0x8F, 0x2C, 0x01, 0x00,
    0x00, 0xC5, 0xFB, 0x59, 0xCE, 0xC5, 0xEA, 0x5A, 0xD2, 0xC4, 0xE2, 0xE9, 0xB9, 0xCF, 0xC5, 0xF3,
    0x5A, 0xC1, 0xC4, 0xC1, 0x7A, 0x11, 0x87, 0x90, 0x00, 0x00, 0x00, 0xC5, 0xF8, 0x57, 0xC0, 0xC4,
    0xE1, 0xFB, 0x2A, 0xC0, 0x8B, 0x05, -1, -1, -1, -1, 0xC4, 0xC1, 0x63, 0x59, 0xE0, 0xC5,
    0xFB, 0x59, 0xCC, 0xC4, 0xC1, 0x7A, 0x10, 0x47, 0x08, 0xC5, 0xF3, 0x5A, 0xD9, 0xC5, 0xFA, 0x5A,
    0xC0, 0xC5, 0xFB, 0x59, 0xD7, 0xC5, 0xE2, 0x5A, 0xCB, 0xC4, 0xE2, 0xF1, 0xB9, 0xD6, 0xC5, 0xF0,
    0x57, 0xC9, 0xC4, 0xE1, 0xF3, 0x2A, 0xC8, 0x8B, 0x05, -1, -1, -1, -1, 0xC5, 0xEB, 0x5A,
    0xC2, 0xC4, 0xC1, 0x7A, 0x11, 0x47, 0x08, 0xC5, 0xF3, 0x59, 0xC4, 0xC4, 0xC1, 0x7A, 0x10, 0x4F,
    0x0C, 0xC5, 0xFB, 0x5A, 0xD0, 0xC5, 0xF2, 0x5A, 0xC9, 0xC5, 0xEA, 0x5A, 0xC2, 0xC4, 0xC1, 0x7A,
    0x11, 0x97, 0xA8, 0x00, 0x00, 0x00, 0xC5, 0xFB, 0x59, 0xD6, 0xC4, 0xE2, 0xF1, 0xB9, 0xD7, 0xC5,
    0xF0, 0x57, 0xC9, 0xC4, 0xE1, 0xF3, 0x2A, 0xC8, 0x8B, 0x05, -1, -1, -1, -1, 0xC5, 0xEB,
    0x5A, 0xC2, 0xC4, 0xC1, 0x7A, 0x11, 0x47, 0x0C, 0xC5, 0xF3, 0x59, 0xC4, 0xC5, 0xFB, 0x5A, 0xD0,
    0xC4, 0xC1, 0x7A, 0x10, 0x07, 0xC5, 0xFA, 0x5A, 0xC0, 0xC5, 0xEA, 0x5A, 0xCA, 0xC4, 0xC1, 0x7A,
    0x11, 0x97, 0x9C, 0x00, 0x00, 0x00, 0xC4, 0xC1, 0x7A, 0x11, 0x9F, 0xA4, 0x00, 0x00, 0x00, 0xC5,
    0xFB, 0x59, 0xDF, 0xC4, 0xE2, 0xF1, 0xB9, 0xDE, 0xC5, 0xF0, 0x57, 0xC9, 0xC4, 0xE1, 0xF3, 0x2A,
    0xC8, 0xC5, 0xE3, 0x5A, 0xC3, 0xC4, 0xC1, 0x7A, 0x11, 0x07, 0xC5, 0xF3, 0x59, 0xC4, 0xC4, 0xC1,
    0x7A, 0x10, 0x4F, 0x04, 0xC5, 0xFB, 0x5A, 0xD0, 0xC5, 0xEA, 0x5A, 0xC2, 0xC4, 0xC1, 0x7A, 0x11,
    0x97, 0xA0, 0x00, 0x00, 0x00, 0xC5, 0xFB, 0x59, 0xD6, 0xC5, 0xF2, 0x5A, 0xC9, 0xC4, 0xE2, 0xF1,
    0xB9, 0xD7, 0xC5, 0xEB, 0x5A, 0xC2, 0xC4, 0xC1, 0x7A, 0x11, 0x47, 0x04, 0x8B, 0x05, -1, -1,
    -1, -1, 0xC5, 0xF0, 0x57, 0xC9, 0xC4, 0xE1, 0xF3, 0x2A, 0xC8, 0xC5, 0xF3, 0x59, 0xC4, 0xC4,
    0xC1, 0x7A, 0x10, 0x8F, 0x94, 0x00, 0x00, 0x00, 0xC5, 0xFB, 0x5A, 0xD0, 0xC5, 0xEA, 0x5A, 0xC2,
    0xC4, 0xC1, 0x7A, 0x11, 0x97, 0x30, 0x01, 0x00, 0x00, 0xC5, 0xFB, 0x59, 0xD6, 0xC5, 0xF2, 0x5A,
    0xC9, 0xC4, 0xE2, 0xF1, 0xB9, 0xD7, 0xC5, 0xEB, 0x5A, 0xC2, 0xC4, 0xC1, 0x7A, 0x11, 0x87, 0x94,
    0x00, 0x00, 0x00, 0xC5, 0xF8, 0x57, 0xC0, 0x48, 0x85, 0xC9, 0x78, 0x07, 0xC4, 0xE1, 0xFB, 0x2A,
    0xC1, 0xEB, 0x15, 0x48, 0x8B, 0xC1, 0x83, 0xE1, 0x01, 0x48, 0xD1, 0xE8, 0x48, 0x0B, 0xC1, 0xC4,
    0xE1, 0xFB, 0x2A, 0xC0, 0xC5, 0xFB, 0x58, 0xC0, 0xC5, 0xFB, 0x59, 0x05, -1, -1, -1, -1,
    0xC4, 0xC1, 0x7B, 0x59, 0xC8, 0xC5, 0xF3, 0x5A, 0xD1, 0xC4, 0xC1, 0x7A, 0x10, 0x8F, 0x98, 0x00,
    0x00, 0x00, 0xC5, 0xEA, 0x5A, 0xC2, 0xC4, 0xC1, 0x7A, 0x11, 0x97, 0x34, 0x01, 0x00, 0x00, 0xC5,
    0xFB, 0x59, 0xD6, 0xC5, 0xF2, 0x5A, 0xC9, 0xC4, 0xE2, 0xF1, 0xB9, 0xD7, 0xC5, 0xEB, 0x5A, 0xC2,
    0x48, 0x8D, 0x8C, 0x24, 0x30, 0x03, 0x00, 0x00, 0xC4, 0xC1, 0x7A, 0x11, 0x87, 0x98, 0x00, 0x00,
    0x00, 0xE8, -1, -1, -1, -1, 0x48, 0x8D, 0x94, 0x24, 0x30, 0x03, 0x00, 0x00, 0xE8, -1,
    -1, -1, -1, 0x8B, 0x05, -1, -1, -1, -1, 0xB9, 0x01, 0x00, 0x00, 0x00, 0xC4, 0xE2,
    0x79, 0xF7, 0xF1, 0xFF, 0xCE, 0xBF, 0x20, 0x00, 0x00, 0x00, 0x0F, 0xBC, 0xC6, 0x0F, 0x45, 0xF8,
    0x41, 0x0F, 0xBC, 0xCC, 0x89, 0x4C, 0x24, 0x6C, 0x85, 0xF6, 0x0F, 0x84, -1, -1, -1, -1,
    0x41, 0xBD, 0x01, 0x00, 0x00, 0x00, 0x0F, 0x1F, 0x44, 0x00, 0x00, 0x48, 0x8B, 0x0D, -1, -1,
    -1, -1, 0x8B, 0xD7, 0x48, 0x8B, 0x01, 0xFF, 0x90, -1, -1, -1, -1, 0xC5, 0xBB, 0x59,
    0x15, -1, -1, -1, -1,
};

/* Where each value's instruction sits in the pattern. */
enum {
    AT_SECONDS_PER_CYCLE = 0x000, /* vmovsd xmm3, [rip+d]   C5 FB 10 1D d32 */
    AT_GAME = 0x043,              /* mov eax, [rip+d]       8B 05 d32 */
    AT_GAME_CP = 0x094,
    AT_DRAW = 0x0c7,
    AT_DRAW_CP = 0x108,
    AT_RHIT = 0x18c,
    AT_DYNAMIC_RHI = 0x28b,       /* mov rcx, [rip+d]       48 8B 0D d32 */
    AT_GPU_SLOT = 0x297,          /* call [rax+slot]        FF 90 s32 */
};

typedef unsigned(__fastcall *gpu_cycles_t)(void *rhi, unsigned gpu_index);

static int resolved; /* 0 not tried, 1 found, -1 not found */
static char why[160];
static const unsigned *g_game, *g_game_cp, *g_draw, *g_draw_cp, *g_rhit;
static void *const *g_dynamic_rhi;
static const double *g_seconds_per_cycle;
static unsigned gpu_slot;
static char dir[MAX_PATH];

enum { N = 6 };
static double sum[N];
static unsigned frames;

static void find_dir(void) {
    HMODULE self = NULL;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (LPCSTR)&find_dir, &self);
    GetModuleFileNameA(self, dir, sizeof dir);
    char *slash = strrchr(dir, '\\');
    if (slash) slash[1] = 0;
}

static const void *rip(const unsigned char *ins, int disp_at, int len) {
    int d;
    memcpy(&d, ins + disp_at, 4);
    return ins + len + d;
}

static int matches(const unsigned char *p) {
    for (size_t i = 0; i < sizeof pattern / sizeof pattern[0]; i++)
        if (pattern[i] >= 0 && p[i] != (unsigned char)pattern[i]) return 0;
    return 1;
}

static void resolve(void) {
    if (resolved) return;
    resolved = -1;
    const unsigned char *base = (const unsigned char *)GetModuleHandleW(NULL);
    const IMAGE_DOS_HEADER *dos = (const IMAGE_DOS_HEADER *)base;
    const IMAGE_NT_HEADERS64 *nt = (const IMAGE_NT_HEADERS64 *)(base + dos->e_lfanew);
    const IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt);
    const unsigned char *text = NULL;
    size_t size = 0;
    for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++) {
        if (memcmp(sec[i].Name, ".text", 6) == 0) {
            text = base + sec[i].VirtualAddress;
            size = sec[i].Misc.VirtualSize;
        }
    }
    const size_t n = sizeof pattern / sizeof pattern[0];
    if (!text || size < n) {
        snprintf(why, sizeof why, "no .text section");
        return;
    }
    const unsigned char *found = NULL;
    int count = 0;
    for (const unsigned char *p = text, *end = text + size - n; p <= end; p++) {
        p = memchr(p, pattern[0], (size_t)(end - p) + 1);
        if (!p) break;
        if (matches(p)) {
            found = p;
            if (++count > 1) break;
        }
    }
    if (count != 1) {
        snprintf(why, sizeof why, "stat unit's DrawStat %s (game updated?)", count ? "matched twice" : "not found");
        return;
    }
    g_seconds_per_cycle = rip(found + AT_SECONDS_PER_CYCLE, 4, 8);
    g_game = rip(found + AT_GAME, 2, 6);
    g_game_cp = rip(found + AT_GAME_CP, 2, 6);
    g_draw = rip(found + AT_DRAW, 2, 6);
    g_draw_cp = rip(found + AT_DRAW_CP, 2, 6);
    g_rhit = rip(found + AT_RHIT, 2, 6);
    g_dynamic_rhi = rip(found + AT_DYNAMIC_RHI, 3, 7);
    memcpy(&gpu_slot, found + AT_GPU_SLOT + 2, 4);
    if (gpu_slot % 8 || gpu_slot > 0x2000) {
        snprintf(why, sizeof why, "odd RHI slot 0x%x", gpu_slot);
        return;
    }
    resolved = 1;
}

/* The last frame's figures in milliseconds; 0 when the RHI was not there. */
static int read_frame(double out[N]) {
    __try {
        const double ms = *g_seconds_per_cycle * 1000.0;
        if (!(ms > 0)) return 0;
        out[0] = *g_game * ms;
        out[1] = *g_game_cp * ms;
        out[2] = *g_draw * ms;
        out[3] = *g_draw_cp * ms;
        out[4] = *g_rhit * ms;
        void *rhi = *g_dynamic_rhi;
        if (!rhi) return 0;
        gpu_cycles_t gpu = *(gpu_cycles_t *)(*(const unsigned char *const *)rhi + gpu_slot);
        out[5] = gpu(rhi, 0) * ms;
        return 1;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}

__declspec(dllexport) int mjolnir_frame_times_sample(void *L) {
    (void)L;
    resolve();
    if (resolved != 1) return 0;
    double f[N];
    if (!read_frame(f)) return 0;
    for (int i = 0; i < N; i++) sum[i] += f[i];
    frames++;
    return 0;
}

__declspec(dllexport) int mjolnir_frame_times_flush(void *L) {
    (void)L;
    resolve();
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sframe_times.txt", dir);
    FILE *f = fopen(path, "w");
    if (f) {
        if (resolved != 1) {
            fprintf(f, "error %s\n", why);
        } else {
            fprintf(f, "ok %u", frames);
            for (int i = 0; i < N; i++) fprintf(f, " %.3f", frames ? sum[i] / frames : 0.0);
            fprintf(f, "\n");
        }
        fclose(f);
    }
    memset(sum, 0, sizeof sum);
    frames = 0;
    return 0;
}

/* ---- Recorder ---------------------------------------------------------- */

enum { RING = 1 << 16 };
typedef struct {
    LONGLONG at;  /* QueryPerformanceCounter when the change was seen */
    float v[N];
} record_t;
static record_t *ring;
static volatile LONG ring_next; /* total frames recorded; the writer's only */
static volatile LONG recording;

static DWORD WINAPI record_thread(LPVOID arg) {
    (void)arg;
    HANDLE timer = CreateWaitableTimerExW(NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    unsigned last = 0;
    while (recording) {
        if (timer) {
            LARGE_INTEGER due;
            due.QuadPart = -5000; /* 0.5 ms */
            SetWaitableTimer(timer, &due, 0, NULL, NULL, FALSE);
            WaitForSingleObject(timer, INFINITE);
        } else {
            Sleep(1);
        }
        unsigned now;
        __try {
            now = *g_game;
        } __except (EXCEPTION_EXECUTE_HANDLER) {
            continue;
        }
        if (now == last) continue;
        last = now;
        double f[N];
        if (!read_frame(f)) continue;
        LARGE_INTEGER qpc;
        QueryPerformanceCounter(&qpc);
        record_t *r = &ring[ring_next & (RING - 1)];
        r->at = qpc.QuadPart;
        for (int i = 0; i < N; i++) r->v[i] = (float)f[i];
        InterlockedIncrement(&ring_next);
    }
    return 0;
}

__declspec(dllexport) int mjolnir_frame_times_record(void *L) {
    (void)L;
    resolve();
    if (resolved != 1 || InterlockedCompareExchange(&recording, 1, 0) != 0) return 0;
    ring = (record_t *)VirtualAlloc(NULL, sizeof(record_t) * RING, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    HANDLE t = ring ? CreateThread(NULL, 0, record_thread, NULL, 0, NULL) : NULL;
    if (!t) {
        recording = 0;
        return 0;
    }
    SetThreadPriority(t, THREAD_PRIORITY_ABOVE_NORMAL);
    CloseHandle(t);
    return 0;
}

__declspec(dllexport) int mjolnir_frame_times_record_dump(void *L) {
    (void)L;
    if (!dir[0]) find_dir();
    char path[MAX_PATH];
    snprintf(path, sizeof path, "%sframe_record.csv", dir);
    FILE *f = fopen(path, "w");
    if (!f) return 0;
    fprintf(f, "clock,frame,game,game_cp,draw,draw_cp,rhit,gpu\n");
    if (recording && ring) {
        LARGE_INTEGER freq, qpc;
        QueryPerformanceFrequency(&freq);
        QueryPerformanceCounter(&qpc);
        const double offset = (double)clock() / CLOCKS_PER_SEC - (double)qpc.QuadPart / freq.QuadPart;
        const LONG end = ring_next;
        const LONG start = end > RING ? end - RING : 0;
        LONGLONG prev = 0;
        for (LONG i = start; i < end; i++) {
            const record_t *r = &ring[i & (RING - 1)];
            const double t = (double)r->at / freq.QuadPart;
            fprintf(f, "%.4f,%.2f", t + offset, prev ? (double)(r->at - prev) * 1000.0 / freq.QuadPart : 0.0);
            for (int k = 0; k < N; k++) fprintf(f, ",%.2f", r->v[k]);
            fprintf(f, "\n");
            prev = r->at;
        }
    }
    fclose(f);
    return 0;
}
