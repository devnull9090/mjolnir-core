/* Include the production exports in the stand-in Lua channel test. Only
   the Windows device state, foreground window and clock are simulated. */
#include <stdint.h>
#include <stdlib.h>
#include <xinput.h>

static XINPUT_GAMEPAD test_pads[XUSER_MAX_COUNT];
static int connected[XUSER_MAX_COUNT], probes[XUSER_MAX_COUNT], foreground = 1;
static int keys_down[256];
static uint64_t tick = 1000;

static DWORD read_test_pad(DWORD user, XINPUT_STATE *state) {
    if (user >= XUSER_MAX_COUNT) return ERROR_BAD_ARGUMENTS;
    probes[user]++;
    if (!connected[user]) return ERROR_DEVICE_NOT_CONNECTED;
    state->Gamepad = test_pads[user];
    return ERROR_SUCCESS;
}

#define GetWindowThreadProcessId(window, pid) (*(pid) = foreground ? GetCurrentProcessId() : 0)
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

static void test_menu_input(void) {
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
