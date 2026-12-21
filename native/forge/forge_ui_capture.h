/* The Lua game thread publishes the UI owner and timestamp together. The
   simulation thread drops expired captures if a mod stops responding. */
#ifndef FORGE_UI_CAPTURE_H
#define FORGE_UI_CAPTURE_H

static volatile LONG64 g_ui_capture;

static int forge_ui_capture(uint64_t now) {
    uint64_t value = (uint64_t)InterlockedCompareExchange64(&g_ui_capture, 0, 0);
    uint64_t stamp = value >> 2;
    if (now >= stamp && now - stamp >= RI_DEADMAN_MS) return 0;
    return (int)(value & 3);
}

__declspec(dllexport) int mjolnir_forge_set_ui_capture(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int active = lc_take_bool(&f, 1);
    int blocked = lc_take_bool(&f, 1);
    lc_end(&f);
    uint64_t now = GetTickCount64();
    /* 1 = Forge menu, 2 = a different overlay owns input. Older scripts
       pass just the first argument and retain the original behaviour. */
    LONG64 value = active || blocked ? (LONG64)((now << 2) | (blocked ? 2u : 1u)) : 0;
    InterlockedExchange64(&g_ui_capture, value);
    if (!value && !g_pad_rotating) ri_set_lock(0, now);
    return 0;
}

#endif
