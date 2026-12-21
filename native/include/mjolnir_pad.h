/* Called from a single input thread per module. The caller includes the
   Windows and XInput headers. Tests use deterministic stand-ins. */
#ifndef MJOLNIR_PAD_H
#define MJOLNIR_PAD_H

static int mj_pad_foreground(void) {
    DWORD pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &pid);
    return pid == GetCurrentProcessId();
}

/* Slot zero owns split menus. A keyboard host leaves every pad to the
   guest. In solo play a controller can be in any slot. Probing absent
   devices can block, so throttle discovery and remember the active one. */
static int mj_pad_read(int route, XINPUT_GAMEPAD *pad) {
    static DWORD slot = XUSER_MAX_COUNT;
    static ULONGLONG retry;
    XINPUT_STATE state;
    if (route == 2) return -1;
    ULONGLONG now = GetTickCount64();
    if (slot < XUSER_MAX_COUNT && (!route || !slot)) {
        if (XInputGetState(slot, &state) == ERROR_SUCCESS) {
            *pad = state.Gamepad;
            return (int)slot;
        }
        slot = XUSER_MAX_COUNT;
        retry = now + 750;
        return -1;
    }
    if (now < retry) return -1;
    retry = now + 750;
    for (DWORD i = 0; i < (route ? 1u : XUSER_MAX_COUNT); ++i) {
        if (XInputGetState(i, &state) == ERROR_SUCCESS) {
            slot = i;
            *pad = state.Gamepad;
            return (int)i;
        }
    }
    return -1;
}

#endif
