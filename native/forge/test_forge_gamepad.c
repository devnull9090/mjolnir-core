#include <math.h>
#include <stdio.h>
#include <string.h>
#include "forge_gamepad.h"

static int checks;
#define CHECK(cond) do { \
    checks++; \
    if (!(cond)) { fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); return 1; } \
} while (0)

static forge_pad_raw_t pad(uint16_t btns, uint8_t lt, uint8_t rt) {
    forge_pad_raw_t r;
    memset(&r, 0, sizeof r);
    r.connected = 1;
    r.buttons = btns;
    r.lt = lt;
    r.rt = rt;
    return r;
}

int main(void) {
    forge_gamepad_t g;
    forge_pad_out_t out;
    forge_pad_raw_t r;

    forge_gamepad_init(&g);
    CHECK(g.input_mode == FORGE_INPUT_KBM);
    CHECK(g.preset == FORGE_PAD_HYBRID);
    r = pad(FG_BTN_DPAD_DOWN, 0, 0);
    forge_gamepad_step(&g, &r, 950, .016f, 1, 1, 0, 0, &out);
    CHECK(out.commands == 0); /* a held button at start is not a press */
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 980, .016f, 1, 1, 0, 0, &out);

    /* Deadzone suppresses small stick drift, passes full deflection */
    CHECK(forge_pad_axis(4000, FG_STICK_DEADZONE) == 0.0f);
    CHECK(forge_pad_axis(-4000, FG_STICK_DEADZONE) == 0.0f);
    CHECK(fabsf(forge_pad_axis(32767, FG_STICK_DEADZONE) - 1.0f) < 1e-4f);
    CHECK(fabsf(forge_pad_axis(-32768, FG_STICK_DEADZONE) + 1.0f) < 1e-4f);

    /* Spartan mode: D-Pad Up toggles Monitor and switches input_mode to gamepad */
    r = pad(FG_BTN_DPAD_UP, 0, 0);
    forge_gamepad_step(&g, &r, 1000, 1.0f / 60.0f, 0, 0, 0, 0, &out);
    CHECK(g.input_mode == FORGE_INPUT_GAMEPAD);
    CHECK((out.commands & FGC_TOGGLE_MONITOR) != 0);
    /* Holding D-Pad Up does not re-trigger */
    forge_gamepad_step(&g, &r, 1016, 1.0f / 60.0f, 1, 0, 0, 0, &out);
    CHECK(out.commands == 0);
    /* Release */
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1050, 1.0f / 60.0f, 1, 0, 0, 0, &out);

    /* Spartan mode: D-Pad Down opens Forge Tools */
    r = pad(FG_BTN_DPAD_DOWN, 0, 0);
    forge_gamepad_step(&g, &r, 1100, 1.0f / 60.0f, 0, 0, 0, 0, &out);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_OPEN_TOOLS);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1125, .016f, 0, 0, 0, 1, &out);
    forge_gamepad_step(&g, &r, 1150, 1.0f / 60.0f, 1, 0, 0, 0, &out);

    /* Hybrid Monitor aiming: RT grabs, RB duplicates, LB cycles physics, X opens inspector, Y deletes */
    r = pad(0, 0, 200);
    forge_gamepad_step(&g, &r, 1200, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK((out.commands & FGC_GRAB) != 0);
    /* Trigger hysteresis: staying at 60 keeps RT latched (no re-fire) */
    r = pad(0, 0, 60);
    forge_gamepad_step(&g, &r, 1220, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0);
    /* Dropping below 50 resets RT */
    r = pad(0, 0, 10);
    forge_gamepad_step(&g, &r, 1240, 1.0f / 60.0f, 1, 0, 1, 0, &out);

    /* Hybrid Monitor aiming: Y deletes, X opens inspector, RB duplicates, LB physics */
    r = pad(FG_BTN_RB | FG_BTN_LB | FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 1300, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK((out.commands & FGC_DUPLICATE) != 0);
    CHECK((out.commands & FGC_PHYSICS) != 0);
    CHECK((out.commands & FGC_DELETE) != 0);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1301, .016f, 1, 0, 1, 0, &out);
    r = pad(FG_BTN_X | FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 1302, .016f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_TOGGLE_INSPECTOR);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1303, .016f, 1, 0, 1, 0, &out);
    r = pad(FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 1304, .016f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0 && out.ui_event_count == 0);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1310, .016f, 1, 0, 1, 1, &out);
    forge_gamepad_step(&g, &r, 1320, 1.0f / 60.0f, 1, 0, 0, 0, &out);

    /* Hybrid Monitor empty air: missed RT is a no-op, Y opens Create Browser */
    r = pad(0, 0, 200);
    forge_gamepad_step(&g, &r, 1340, 1.0f / 60.0f, 1, 0, 0, 0, &out);
    CHECK(out.commands == 0 && out.ui_event_count == 0);
    r = pad(FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 1360, 1.0f / 60.0f, 1, 0, 0, 0, &out);
    CHECK(out.commands == 0 && out.ui_event_count == 1 && out.ui_events[0] == FUI_TOGGLE_CREATE);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1370, .016f, 1, 0, 0, 1, &out);
    forge_gamepad_step(&g, &r, 1380, 1.0f / 60.0f, 1, 0, 0, 0, &out);

    /* Hybrid Monitor holding: LT + Right Stick locks camera and yields signed 3-axis analog rotation */
    r = pad(FG_BTN_RB, 220, 0);
    r.rx = 32767;  /* stick right -> -yaw */
    r.ry = 32767;  /* stick up -> +pitch */
    forge_gamepad_step(&g, &r, 1400, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK(out.lock_camera == 1 && out.has_analog_rot == 1);
    CHECK(out.dyaw_deg < -2.0f && out.dpitch_deg > 2.0f && out.droll_deg > 1.0f);

    /* LB held briefly (< 160ms grace) does not yank held piece; LB + RT drops fixed with zero dist_delta */
    r = pad(FG_BTN_LB, 0, 0);
    forge_gamepad_step(&g, &r, 1440, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK(out.dist_delta == 0.0f);
    r = pad(FG_BTN_LB, 0, 200);
    forge_gamepad_step(&g, &r, 1490, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK((out.commands & FGC_DROP_FIXED) != 0);
    CHECK(out.dist_delta == 0.0f);

    /* Holding LB past 160ms pulls smoothly inward; holding RB pushes smoothly outward */
    r = pad(FG_BTN_LB, 0, 0);
    forge_gamepad_step(&g, &r, 1650, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK(out.dist_delta < -0.05f);
    r = pad(FG_BTN_RB, 0, 0);
    forge_gamepad_step(&g, &r, 1700, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK(out.dist_delta > 0.05f);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 1750, 1.0f / 60.0f, 1, 1, 0, 0, &out);

    /* Reach Classic preset: A tap (<240ms) grabs/drops, A hold (>240ms) does not, LB+A latches LB on press */
    g.preset = FORGE_PAD_REACH;
    r = pad(FG_BTN_A, 0, 0);
    forge_gamepad_step(&g, &r, 2000, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 2100, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK((out.commands & FGC_GRAB) != 0);

    /* Reach Classic LB + A Drop Fixed works even if LB releases before A */
    r = pad(FG_BTN_LB | FG_BTN_A, 0, 0);
    forge_gamepad_step(&g, &r, 2120, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    r = pad(FG_BTN_A, 0, 0); /* LB released first */
    forge_gamepad_step(&g, &r, 2150, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    r = pad(0, 0, 0); /* A released within 240ms */
    forge_gamepad_step(&g, &r, 2180, 1.0f / 60.0f, 1, 1, 0, 0, &out);
    CHECK((out.commands & FGC_DROP_FIXED) != 0);

    /* Long A hold (flying up) does not fire grab on release */
    r = pad(FG_BTN_A, 0, 0);
    forge_gamepad_step(&g, &r, 2200, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 2600, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK((out.commands & FGC_GRAB) == 0);

    r = pad(FG_BTN_B | FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 2700, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_TOGGLE_CREATE);

    /* Entering UI capture while Left Stick is deflected does not immediately jump rows */
    r = pad(0, 0, 0);
    r.ly = 32767;
    forge_gamepad_step(&g, &r, 2750, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 0);

    /* Menu UI capture: auto-repeat timing + button mapping + release guard on close */
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 2800, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    r = pad(FG_BTN_DPAD_DOWN, 0, 0);
    forge_gamepad_step(&g, &r, 3000, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_DOWN);
    /* Before initial 320ms delay -> no repeat */
    forge_gamepad_step(&g, &r, 3250, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 0);
    /* Past 320ms -> fires repeat */
    forge_gamepad_step(&g, &r, 3330, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_DOWN);
    /* Past 75ms step -> fires again */
    forge_gamepad_step(&g, &r, 3410, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_DOWN);

    /* Pressing B in UI emits BACK; exiting UI while B still held must not fire world action */
    r = pad(FG_BTN_B, 0, 0);
    forge_gamepad_step(&g, &r, 3500, 1.0f / 60.0f, 1, 0, 1, 1, &out);
    CHECK(out.ui_event_count == 1 && out.ui_events[0] == FUI_BACK);
    forge_gamepad_step(&g, &r, 3520, 1.0f / 60.0f, 1, 0, 1, 0, &out);
    CHECK(out.ui_event_count == 0 && out.commands == 0);

    /* Both editor layouts and both screens ignore View, Start and
       releases after another overlay. Neither actions nor UI leak. */
    for (int preset = 0; preset < 2; ++preset) {
        g.preset = preset;
        for (int menu = 0; menu < 2; ++menu) {
            r = pad(0, 0, 0);
            forge_gamepad_step(&g, &r, 3600, .016f, 1, 1, 0, menu, &out);
            r = pad(FG_BTN_BACK | FG_BTN_DPAD_DOWN, 0, 0);
            forge_gamepad_step(&g, &r, 3620, .016f, 1, 1, 0, menu, &out);
            CHECK(!out.commands && !out.ui_event_count);
            r = pad(FG_BTN_DPAD_DOWN | FG_BTN_Y, 255, 255);
            forge_gamepad_step(&g, &r, 3650, .016f, 1, 1, 0, menu, &out);
            CHECK(!out.commands && !out.ui_event_count && !out.lock_camera);
            forge_gamepad_step(&g, NULL, 3670, .016f, 1, 1, 0, menu, &out);
            CHECK(!g.connected && g.preset == preset && !out.commands);
            forge_gamepad_step(&g, &r, 3690, .016f, 1, 1, 0, menu, &out);
            CHECK(!out.commands && !out.ui_event_count && !out.lock_camera);
            r = pad(0, 0, 0);
            forge_gamepad_step(&g, &r, 3710, .016f, 1, 1, 0, menu, &out);
            forge_gamepad_step(&g, &r, 3720, .016f, 1, 1, 0, menu, &out);
            r = pad(FG_BTN_DPAD_DOWN, 0, 0);
            forge_gamepad_step(&g, &r, 3730, .016f, 1, 1, 0, menu, &out);
            CHECK(menu ? (out.ui_event_count == 1 && out.ui_events[0] == FUI_DOWN)
                       : (out.commands == FGC_DELETE));
            r = pad(FG_BTN_START | FG_BTN_A, 0, 0);
            forge_gamepad_step(&g, &r, 3750, .016f, 1, 1, 0, menu, &out);
            CHECK(!out.commands && !out.ui_event_count);
        }
    }

    /* Every menu button, cancellation priority, and no accidental
       double activation when two presses arrive on the same tick. */
    const struct { uint16_t btn; uint8_t lt, rt, event; } cases[] = {
        {FG_BTN_LB, 0, 0, FUI_PREV_TAB}, {FG_BTN_RB, 0, 0, FUI_NEXT_TAB},
        {0, 200, 0, FUI_PAGE_UP}, {0, 0, 200, FUI_PAGE_DOWN},
        {FG_BTN_Y, 0, 0, FUI_TERTIARY}, {FG_BTN_X, 0, 0, FUI_SECONDARY},
        {FG_BTN_A | FG_BTN_X, 0, 0, FUI_CONFIRM},
        {FG_BTN_DPAD_DOWN | FG_BTN_A, 0, 0, FUI_DOWN},
        {FG_BTN_B | FG_BTN_DPAD_UP | FG_BTN_A | FG_BTN_X, 255, 255, FUI_BACK},
    };
    for (unsigned i = 0; i < sizeof cases / sizeof cases[0]; ++i) {
        r = pad(0, 0, 0);
        forge_gamepad_step(&g, &r, 3800 + 32 * i, .016f, 1, 1, 0, 1, &out);
        r = pad(cases[i].btn, cases[i].lt, cases[i].rt);
        forge_gamepad_step(&g, &r, 3816 + 32 * i, .016f, 1, 1, 0, 1, &out);
        CHECK(!out.commands && out.ui_event_count == 1 && out.ui_events[0] == cases[i].event);
    }

    /* An unavailable Inspector times out without turning held Y into a delete. */
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 4200, .016f, 1, 0, 1, 0, &out);
    r = pad(FG_BTN_X, 0, 0);
    forge_gamepad_step(&g, &r, 4220, .016f, 1, 0, 1, 0, &out);
    CHECK(out.ui_event_count == 1);
    r = pad(FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 5300, .016f, 1, 0, 1, 0, &out);
    CHECK(out.commands == 0 && out.ui_event_count == 0);
    r = pad(0, 0, 0);
    forge_gamepad_step(&g, &r, 5320, .016f, 1, 0, 1, 0, &out);
    r = pad(FG_BTN_Y, 0, 0);
    forge_gamepad_step(&g, &r, 5340, .016f, 1, 0, 1, 0, &out);
    CHECK(out.commands == FGC_DELETE);

    /* Ring queue eviction, FIFO order & exact UI event names */
    forge_ui_ring_t ring;
    forge_ui_ring_init(&ring);
    for (int i = 0; i < FORGE_UI_RING_CAP + 4; i++) forge_ui_ring_push(&ring, (uint8_t)((i % 10) + 1));
    CHECK(ring.count == FORGE_UI_RING_CAP);
    uint8_t ev = 0;
    CHECK(forge_ui_ring_pop(&ring, &ev) && ev == 5);
    CHECK(strcmp(forge_ui_event_name(FUI_CONFIRM), "confirm") == 0);
    CHECK(strcmp(forge_ui_event_name(FUI_BACK), "back") == 0);
    CHECK(strcmp(forge_ui_event_name(FUI_TERTIARY), "tertiary") == 0);
    CHECK(strcmp(forge_ui_event_name(FUI_TOGGLE_CREATE), "toggle_create") == 0);
    CHECK(strcmp(forge_ui_event_name(FUI_TOGGLE_INSPECTOR), "toggle_inspector") == 0);
    CHECK(strcmp(forge_ui_event_name(FUI_OPEN_TOOLS), "open_tools") == 0);

    printf("Forge gamepad engine: %d checks passed\n", checks);
    return 0;
}
