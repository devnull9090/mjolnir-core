/* Native menu exports shared with the Lua channel integration tests. */
#ifndef MJOLNIR_MENU_INPUT_H
#define MJOLNIR_MENU_INPUT_H

#include "../include/mjolnir_pad.h"
#include <commctrl.h>
#pragma comment(lib, "comctl32.lib")

/* These presses can start and finish between two menu frames. A UE4SS
   key bind enters the mod's Lua state on its input thread, even when the
   first thing it does is queue a game-thread call. Instead, remember one
   menu action on the game's own window thread. Never call Lua from here
   and always pass the message through to CommonUI. */
enum { MENU_ENTER = 1, MENU_ESCAPE, MENU_RIGHT_CLICK, MENU_CORNER, MENU_ADD, MENU_REMOVE };

static int menu_action(UINT msg, WPARAM key, LPARAM flags) {
    if (msg == WM_RBUTTONDOWN || msg == WM_RBUTTONDBLCLK) {
        if ((key & (MK_CONTROL | MK_SHIFT)) || (GetKeyState(VK_MENU) & 0x8000)) return 0;
        return MENU_RIGHT_CLICK;
    }
    if (msg != WM_KEYDOWN || (flags & (1L << 30))) return 0; /* auto-repeat */
    if (GetKeyState(VK_MENU) & 0x8000) return 0;
    if (GetKeyState(VK_CONTROL) & 0x8000) {
        if (GetKeyState(VK_SHIFT) & 0x8000) return 0;
        if (key == 'M') return MENU_CORNER;
        if (key == 'Y') return MENU_ADD;
        if (key == 'U') return MENU_REMOVE;
    } else {
        if (key == VK_RETURN) return MENU_ENTER;
        if (key == VK_ESCAPE) return MENU_ESCAPE;
    }
    return 0;
}

/* Only the thread that owns the foreground window may arm or consume
   its press. A call from any other thread cannot even clear it. */
static __declspec(thread) struct {
    HWND window;
    long long screen;
    ULONGLONG sampled;
    int action;
} menu_press;

static LRESULT CALLBACK menu_message(HWND window, UINT msg, WPARAM key, LPARAM flags, UINT_PTR id, DWORD_PTR data);

static void menu_stop(void) {
    if (menu_press.window) RemoveWindowSubclass(menu_press.window, menu_message, 0);
    memset(&menu_press, 0, sizeof menu_press);
}

static LRESULT CALLBACK menu_message(HWND window, UINT msg, WPARAM key, LPARAM flags, UINT_PTR id, DWORD_PTR data) {
    (void)id;
    (void)data;
    if (window == menu_press.window) {
        if (msg == WM_KILLFOCUS || msg == WM_NCDESTROY || (msg == WM_ACTIVATEAPP && !key)) {
            menu_stop();
        } else {
            int action = menu_action(msg, key, flags);
            if (action && window == GetForegroundWindow()) menu_press.action = action;
        }
    }
    return DefSubclassProc(window, msg, key, flags);
}

/* The screen address is only an identity. A closing screen cannot
   disarm the one on top. Discard old taps after a stall or focus change. */
static int menu_read_press(long long screen, int active) {
    if (!active && screen != menu_press.screen) return 0;
    HWND window = GetForegroundWindow();
    if (!window || GetWindowThreadProcessId(window, NULL) != GetCurrentThreadId()) {
        menu_stop();
        return 0;
    }
    if (window != menu_press.window) {
        menu_stop();
        if (!active || !SetWindowSubclass(window, menu_message, 0, 0)) return 0;
        menu_press.window = window;
    }
    ULONGLONG now = GetTickCount64();
    int action = screen == menu_press.screen && now - menu_press.sampled < 200 ? menu_press.action : 0;
    menu_press.action = 0;
    menu_press.sampled = now;
    menu_press.screen = screen;
    if (!active) menu_stop();
    return action;
}

__declspec(dllexport) int mjolnir_menu_press(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    long long screen = lc_take_integer(&f, 1, 0);
    int active = lc_take_bool(&f, 1);
    lc_push_integer(&f, screen ? menu_read_press(screen, active) : 0);
    lc_end(&f);
    return 1;
}

/* Return the button masks separately. An unplug, Alt+Tab or ownership
   change cancels a pending click instead of completing it. The two unused
   XInput bits stand for LT and RT. Arrows and the left stick navigate. */
__declspec(dllexport) int mjolnir_ui_input(void *L) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int route = (int)lc_take_integer(&f, 1, 0);
    int digital_only = lc_take_bool(&f, 1);
    if (!mj_pad_foreground()) {
        lc_end(&f);
        return 0;
    }
    XINPUT_GAMEPAD pad = {0};
    int slot = mj_pad_read(route, &pad);
    int buttons = pad.wButtons;
    if (pad.bLeftTrigger >= 128) buttons |= 0x0400;
    if (pad.bRightTrigger >= 128) buttons |= 0x0800;
    if (!digital_only && !(buttons & 15)) {
        int x = pad.sThumbLX, y = pad.sThumbLY;
        if (abs(x) > 18000 && abs(x) > abs(y))
            buttons |= x > 0 ? XINPUT_GAMEPAD_DPAD_RIGHT : XINPUT_GAMEPAD_DPAD_LEFT;
        else if (abs(y) > 18000)
            buttons |= y > 0 ? XINPUT_GAMEPAD_DPAD_UP : XINPUT_GAMEPAD_DPAD_DOWN;
    }
    int keys = 0;
    static const int menu_keys[] = {
        VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, 0, 0, 0, 0,
        VK_PRIOR, VK_NEXT, 0, 0, VK_RETURN, VK_ESCAPE, VK_F1, VK_TAB, VK_F7, 'V'
    };
    if (!(GetKeyState(VK_MENU) & 0x8000) && !(GetKeyState(VK_CONTROL) & 0x8000)) {
        for (unsigned i = 0; i < sizeof menu_keys / sizeof *menu_keys; ++i)
            if (menu_keys[i] && (GetKeyState(menu_keys[i]) & 0x8000)) keys |= 1 << i;
    }
    lc_push_integer(&f, buttons);
    lc_push_integer(&f, keys);
    lc_push_integer(&f, slot);
    lc_end(&f);
    return 3;
}

/* Only while a menu we own has focus. CU5 consumes Accept on plain lobby
   buttons and has no Back action on the main screen. CommonUI continues
   to handle navigation and activation of the corner's CommonButtons. */
static int menu_key(void *L, int back) {
    lc_frame f;
    if (!lc_begin(&f, L)) return 0;
    int keyboard = lc_take_bool(&f, 1);
    int primary_only = lc_take_bool(&f, 1) || !back;
    if (!mj_pad_foreground()) {
        lc_end(&f);
        return 0;
    }
    int down = (GetKeyState(back ? VK_ESCAPE : VK_RETURN) & 0x8000) && !(GetKeyState(VK_MENU) & 0x8000);
    if (!keyboard) {
        XINPUT_GAMEPAD pad;
        if (mj_pad_read(primary_only, &pad) >= 0)
            down = down || (pad.wButtons & (back ? XINPUT_GAMEPAD_B : XINPUT_GAMEPAD_A));
        else if (!back && !down) {
            lc_end(&f);
            return 0;
        }
    }
    lc_push_bool(&f, down);
    lc_end(&f);
    return 1;
}

__declspec(dllexport) int mjolnir_split_accept(void *L) { return menu_key(L, 0); }
__declspec(dllexport) int mjolnir_menu_back(void *L) { return menu_key(L, 1); }

#endif
