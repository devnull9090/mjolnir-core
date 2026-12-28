/* Include the production exports in the stand-in Lua channel test. Only
   the Windows device state, foreground window and clock are simulated. */
#include <stdint.h>
#include <stdlib.h>
#include <xinput.h>
#pragma comment(lib, "user32.lib")

static XINPUT_GAMEPAD test_pads[XUSER_MAX_COUNT];
static int connected[XUSER_MAX_COUNT], probes[XUSER_MAX_COUNT], foreground = 1;
static int keys_down[256];
static uint64_t tick = 1000;
static HWND test_window;
static DWORD window_thread;

static DWORD test_window_owner(DWORD *pid) {
    if (pid) *pid = foreground ? GetCurrentProcessId() : 0;
    return window_thread;
}

static DWORD read_test_pad(DWORD user, XINPUT_STATE *state) {
    if (user >= XUSER_MAX_COUNT) return ERROR_BAD_ARGUMENTS;
    probes[user]++;
    if (!connected[user]) return ERROR_DEVICE_NOT_CONNECTED;
    state->Gamepad = test_pads[user];
    return ERROR_SUCCESS;
}

#define GetForegroundWindow() (foreground ? test_window : NULL)
#define GetWindowThreadProcessId(window, pid) test_window_owner(pid)
#define GetTickCount64() tick
#define GetKeyState(key) (keys_down[key] ? 0x8000 : 0)
#define XInputGetState read_test_pad
#include "menu_input.h"

#define RI_DEADMAN_MS 2500
static int g_pad_rotating, unlocked;
static void ri_set_lock(int want, uint64_t now) {
    CHECK(!want && now == tick);
    unlocked++;
}
#include "../forge/forge_ui_capture.h"
#undef GetForegroundWindow
#undef GetWindowThreadProcessId
#undef GetTickCount64
#undef GetKeyState
#undef XInputGetState

static void sample_ui(int route, int digital, int pad, int keyboard, int slot) {
    lua_State *L = fake_new();
    fake_push_int(L, route);
    fake_push_bool(L, digital);
    int n = mjolnir_ui_input(L);
    CHECK(fake_top(L) == n);
    if (!foreground) {
        CHECK(n == 0);
    } else {
        CHECK(n == 3);
        CHECK(fake_int(L, 1) == pad);
        CHECK(fake_int(L, 2) == keyboard);
        CHECK(fake_int(L, 3) == slot);
    }
    fake_free(L);
}

static void test_menu_key(int back, int keyboard, int primary, int expected) {
    lua_State *L = fake_new();
    fake_push_bool(L, keyboard);
    if (back && primary >= 0) fake_push_bool(L, primary);
    int n = back ? mjolnir_menu_back(L) : mjolnir_split_accept(L);
    CHECK(fake_top(L) == n);
    if (expected < 0) {
        CHECK(n == 0);
    } else {
        CHECK(n == 1 && fake_bool(L, 1) == expected);
    }
    fake_free(L);
}

static void test_capture(int active, int blocked, int expected) {
    lua_State *L = fake_new();
    fake_push_bool(L, active);
    if (blocked >= 0) fake_push_bool(L, blocked);
    CHECK(mjolnir_forge_set_ui_capture(L) == 0);
    CHECK(fake_top(L) == 0);
    CHECK(forge_ui_capture(tick) == expected);
    CHECK(forge_ui_capture(tick + RI_DEADMAN_MS - 1) == expected);
    CHECK(forge_ui_capture(tick + RI_DEADMAN_MS) == 0);
    fake_free(L);
}

static void read_press(long long screen, int active, int expected) {
    lua_State *L = fake_new();
    fake_push_int(L, screen);
    fake_push_bool(L, active);
    CHECK(mjolnir_menu_press(L) == 1);
    CHECK(fake_top(L) == 1 && fake_int(L, 1) == expected);
    fake_free(L);
}

static DWORD WINAPI other_thread_read(void *unused) {
    (void)unused;
    return (DWORD)menu_read_press(10, 1);
}

/* Send only to our own hidden test window, never to the desktop or game.
   This exercises the actual subclass, including removal and pass-through. */
static void test_menu_presses(void) {
    test_window = CreateWindowExW(0, L"STATIC", L"menu", WS_POPUP, 0, 0, 0, 0,
                                  NULL, NULL, GetModuleHandle(NULL), NULL);
    CHECK(test_window != NULL);
    if (!test_window) return;
    window_thread = GetCurrentThreadId();
    read_press(10, 1, 0);
    CHECK(GetWindowTextLengthW(test_window) == 4);
    SendMessageW(test_window, WM_RBUTTONDOWN, 0, 0);
    /* Even a stray read on a worker cannot consume or clear the tap. */
    HANDLE worker = CreateThread(NULL, 0, other_thread_read, NULL, 0, NULL);
    CHECK(worker != NULL);
    if (worker) {
        DWORD result;
        CHECK(WaitForSingleObject(worker, 5000) == WAIT_OBJECT_0);
        CHECK(GetExitCodeThread(worker, &result) && result == 0);
        CloseHandle(worker);
    }
    read_press(10, 1, MENU_RIGHT_CLICK);
    read_press(10, 1, 0);
    SendMessageW(test_window, WM_KEYDOWN, VK_RETURN, 0);
    SendMessageW(test_window, WM_KEYUP, VK_RETURN, 0);
    read_press(10, 1, MENU_ENTER);
    SendMessageW(test_window, WM_KEYDOWN, VK_RETURN, 1L << 30);
    read_press(10, 1, 0);
    SendMessageW(test_window, WM_KEYDOWN, VK_ESCAPE, 0);
    tick += 201;
    read_press(10, 1, 0);
    SendMessageW(test_window, WM_RBUTTONDOWN, 0, 0);
    read_press(11, 1, 0); /* the new lobby never inherits a press */
    read_press(10, 0, 0); /* a late teardown cannot disarm it */
    keys_down[VK_CONTROL] = 1;
    SendMessageW(test_window, WM_KEYDOWN, 'M', 0);
    read_press(11, 1, MENU_CORNER);
    SendMessageW(test_window, WM_KEYDOWN, 'Y', 0);
    read_press(11, 1, MENU_ADD);
    SendMessageW(test_window, WM_KEYDOWN, 'U', 0);
    read_press(11, 1, MENU_REMOVE);
    keys_down[VK_SHIFT] = 1;
    SendMessageW(test_window, WM_KEYDOWN, 'Y', 0);
    read_press(11, 1, 0);
    keys_down[VK_SHIFT] = 0;
    keys_down[VK_CONTROL] = 0;
    keys_down[VK_MENU] = 1;
    SendMessageW(test_window, WM_RBUTTONDOWN, 0, 0);
    read_press(11, 1, 0);
    keys_down[VK_MENU] = 0;
    SendMessageW(test_window, WM_KEYDOWN, 'Y', 0);
    read_press(11, 1, 0);
    SendMessageW(test_window, WM_KEYDOWN, VK_ESCAPE, 0);
    SendMessageW(test_window, WM_KILLFOCUS, 0, 0);
    CHECK(!menu_press.window);
    read_press(11, 1, 0);
    SendMessageW(test_window, WM_RBUTTONDOWN, 0, 0);
    SendMessageW(test_window, WM_ACTIVATEAPP, FALSE, 0);
    CHECK(!menu_press.window);
    read_press(11, 1, 0);
    SendMessageW(test_window, WM_KEYDOWN, VK_ESCAPE, 0);
    read_press(11, 0, MENU_ESCAPE);
    CHECK(!menu_press.window);
    foreground = 0;
    read_press(11, 1, 0);
    CHECK(!menu_press.window);
    foreground = 1;
    window_thread = 0;
    read_press(11, 1, 0);
    CHECK(!menu_press.window);
    window_thread = GetCurrentThreadId();
    read_press(11, 1, 0);
    DestroyWindow(test_window);
    CHECK(!menu_press.window);
    test_window = NULL;
}

static void test_menu_input(void) {
    test_menu_presses();
    /* Keyboard-only players do not pay for empty XInput slots every poll. */
    keys_down[VK_RETURN] = keys_down[VK_ESCAPE] = keys_down[VK_F7] = 1;
    sample_ui(0, 0, 0, 0x13000, -1);
    tick += 500;
    sample_ui(0, 0, 0, 0x13000, -1);
    CHECK(probes[0] == 1 && probes[3] == 1);
    test_menu_key(0, 0, -1, 1);
    test_menu_key(1, 0, -1, 1);
    keys_down[VK_MENU] = 1;
    sample_ui(0, 0, 0, 0, -1);
    test_menu_key(1, 0, -1, 0);
    memset(keys_down, 0, sizeof keys_down);
    test_menu_key(0, 0, -1, -1);

    /* Solo with a pad in a high slot. Test directions, D-pad priority,
       trigger thresholds and digital-only sampling for playback. */
    tick += 250;
    XINPUT_GAMEPAD *pad = &test_pads[2];
    connected[2] = 1;
    pad->wButtons = XINPUT_GAMEPAD_B;
    pad->bLeftTrigger = 127;
    pad->bRightTrigger = 128;
    pad->sThumbLY = 20000;
    sample_ui(0, 0, 0x2801, 0, 2);
    sample_ui(0, 1, 0x2800, 0, 2);
    pad->bLeftTrigger = 255;
    pad->sThumbLX = -28000;
    sample_ui(0, 0, 0x2c04, 0, 2);
    pad->sThumbLX = 28000;
    sample_ui(0, 0, 0x2c08, 0, 2);
    pad->sThumbLY = -30000;
    sample_ui(0, 0, 0x2c02, 0, 2);
    pad->wButtons |= XINPUT_GAMEPAD_DPAD_RIGHT;
    sample_ui(0, 0, 0x2c08, 0, 2);
    test_menu_key(1, 0, -1, 1);
    test_menu_key(1, 1, 0, 0);
    test_menu_key(1, 0, 1, 0);
    int count = probes[2];
    foreground = 0;
    sample_ui(0, 0, 0, 0, -1);
    test_menu_key(1, 0, -1, -1);
    foreground = 1;
    keys_down[VK_NEXT] = keys_down[VK_UP] = 1;
    sample_ui(2, 0, 0, 0x201, -1);
    sample_ui(1, 0, 0, 0x201, -1);
    CHECK(probes[2] == count);

    /* A disconnected host never hands a split menu to the guest. */
    tick += 750;
    connected[0] = 1;
    test_pads[0].wButtons = XINPUT_GAMEPAD_A;
    sample_ui(1, 0, 0x1000, 0x201, 0);
    test_menu_key(0, 0, -1, 1);
    test_menu_key(1, 0, 1, 0);
    connected[0] = 0;
    sample_ui(1, 0, 0, 0x201, -1);
    tick += 750;
    sample_ui(1, 0, 0, 0x201, -1);
    CHECK(probes[2] == count);

    test_capture(1, -1, 1);
    test_capture(0, 1, 2);
    test_capture(1, 1, 2);
    test_capture(0, 0, 0);
    CHECK(unlocked == 1);
    g_pad_rotating = 1;
    test_capture(0, -1, 0);
    CHECK(unlocked == 1);
}
