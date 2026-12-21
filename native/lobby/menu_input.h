/* Native menu exports shared with the Lua channel integration tests. */
#ifndef MJOLNIR_MENU_INPUT_H
#define MJOLNIR_MENU_INPUT_H

#include "../include/mjolnir_pad.h"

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
        VK_PRIOR, VK_NEXT, 0, 0, VK_RETURN, VK_ESCAPE, VK_F1, VK_TAB, VK_F7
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
