/* Portable C11 Forge controller state machine: XInput decoding, Hybrid and
 * Reach Classic layouts, LT+Right-Stick 3-axis analog rotation, continuous
 * LB/RB push/pull, and auto-repeating UI menu navigation. Zero Windows headers
 * required so it compiles and unit-tests cleanly offline at /W4 /WX. */
#ifndef FORGE_GAMEPAD_H
#define FORGE_GAMEPAD_H

#include <math.h>
#include <stdint.h>
#include <string.h>

/* Standard XInput bitmasks (identical to <xinput.h>). */
#define FG_BTN_DPAD_UP        0x0001u
#define FG_BTN_DPAD_DOWN      0x0002u
#define FG_BTN_DPAD_LEFT      0x0004u
#define FG_BTN_DPAD_RIGHT     0x0008u
#define FG_BTN_START          0x0010u
#define FG_BTN_BACK           0x0020u
#define FG_BTN_LEFT_THUMB     0x0040u
#define FG_BTN_RIGHT_THUMB    0x0080u
#define FG_BTN_LB             0x0100u
#define FG_BTN_RB             0x0200u
#define FG_BTN_A              0x1000u
#define FG_BTN_B              0x2000u
#define FG_BTN_X              0x4000u
#define FG_BTN_Y              0x8000u

/* Trigger hysteresis thresholds (0..255). */
#define FG_TRIG_ON            90u
#define FG_TRIG_OFF           50u

/* Stick deadzone (normalized 0..1) and timing constants (ms). */
#define FG_STICK_DEADZONE     0.24f
#define FG_NAV_STICK_ON       0.55f
#define FG_REPEAT_INITIAL_MS  320u
#define FG_REPEAT_STEP_MS     75u
#define FG_TAP_MAX_MS         240u
#define FG_LB_PULL_DELAY_MS   160u  /* grace window so LB+RT / LB+A Drop Fixed does not yank piece */

/* Input device & controller presets. */
enum {
    FORGE_INPUT_KBM = 0,
    FORGE_INPUT_GAMEPAD = 1,
};

enum {
    FORGE_PAD_HYBRID = 0,   /* Zero-conflict HCE flight + Reach controls */
    FORGE_PAD_REACH = 1,    /* Reach Classic face buttons (A grab, B create, X inspect, Y delete) */
};

/* UI events pushed into the Lua ring (polled by main.lua). */
enum {
    FUI_NONE = 0,
    FUI_UP,
    FUI_DOWN,
    FUI_LEFT,
    FUI_RIGHT,
    FUI_CONFIRM,
    FUI_BACK,
    FUI_PREV_TAB,
    FUI_NEXT_TAB,
    FUI_SECONDARY,          /* X inside menus: inspector flip / quick action */
    FUI_TERTIARY,           /* Y inside menus: create browser flip */
    FUI_PAGE_UP,            /* LT inside menus: fast page up */
    FUI_PAGE_DOWN,          /* RT inside menus: fast page down */
    FUI_TOGGLE_INSPECTOR,   /* Open/close Forge Inspector */
    FUI_TOGGLE_CREATE,      /* Open/close Object Browser (Create Menu) */
    FUI_OPEN_TOOLS,         /* Open Inspector directly on TOOLS tab */
};

/* Direct simulation commands emitted by a single gamepad tick. */
enum {
    FGC_TOGGLE_MONITOR = 1u << 0,
    FGC_GRAB           = 1u << 1,
    FGC_DROP_FIXED     = 1u << 2,
    FGC_DELETE         = 1u << 3,
    FGC_DUPLICATE      = 1u << 4,
    FGC_PHYSICS        = 1u << 5,
    FGC_GRID           = 1u << 6,
    FGC_ROTATION_SNAP  = 1u << 7,
    FGC_ROTATE_LEFT    = 1u << 8,
    FGC_ROTATE_RIGHT   = 1u << 9,
    FGC_RESET_ROTATION = 1u << 10,
    FGC_TOGGLE_AXES    = 1u << 11,
};

typedef struct {
    int connected;
    uint16_t buttons;
    uint8_t lt, rt;
    int16_t lx, ly, rx, ry;
} forge_pad_raw_t;

typedef struct {
    uint32_t commands;      /* bitmask of FGC_* */
    float dist_delta;       /* continuous hold distance delta (wu) */
    int has_analog_rot;     /* 1 when LT held on a held object */
    float dyaw_deg;         /* degrees for this tick */
    float dpitch_deg;
    float droll_deg;
    int lock_camera;        /* 1 when ReadInput should freeze camera/monitor during LT rotate */
    uint8_t ui_events[8];   /* FUI_* events produced this tick */
    int ui_event_count;
} forge_pad_out_t;

#define FORGE_UI_RING_CAP 32

typedef struct {
    uint8_t events[FORGE_UI_RING_CAP];
    unsigned head, count;
} forge_ui_ring_t;

typedef struct {
    int input_mode;         /* FORGE_INPUT_KBM or FORGE_INPUT_GAMEPAD */
    int preset;             /* FORGE_PAD_HYBRID or FORGE_PAD_REACH */
    int connected;
    int wait_neutral;       /* View chord, focus loss, reconnect or another overlay */
    uint16_t prev_buttons;
    int prev_lt, prev_rt;
    uint64_t a_down_ms;
    uint64_t lb_down_ms;
    int a_pressed_in_world; /* guards against A-release firing after closing a menu */
    int a_with_lb;          /* latches LB state when A is pressed for Reach Classic LB+A Drop Fixed */
    int ui_was_captured;
    uint64_t opening_until; /* block world actions until Lua acknowledges a menu request */
    uint8_t repeat_dir;     /* 0 none, 1 up, 2 down, 3 left, 4 right */
    uint64_t repeat_next_ms;
} forge_gamepad_t;

static void forge_ui_ring_init(forge_ui_ring_t *r) {
    memset(r, 0, sizeof *r);
}

static void forge_ui_ring_push(forge_ui_ring_t *r, uint8_t ev) {
    if (!ev) return;
    if (r->count >= FORGE_UI_RING_CAP) {
        r->head = (r->head + 1u) % FORGE_UI_RING_CAP;
        r->count--;
    }
    r->events[(r->head + r->count) % FORGE_UI_RING_CAP] = ev;
    r->count++;
}

static int forge_ui_ring_pop(forge_ui_ring_t *r, uint8_t *out) {
    if (!r->count) return 0;
    *out = r->events[r->head];
    r->head = (r->head + 1u) % FORGE_UI_RING_CAP;
    r->count--;
    return 1;
}

static const char *forge_ui_event_name(uint8_t ev) {
    switch (ev) {
    case FUI_UP:               return "up";
    case FUI_DOWN:             return "down";
    case FUI_LEFT:             return "left";
    case FUI_RIGHT:            return "right";
    case FUI_CONFIRM:          return "confirm";
    case FUI_BACK:             return "back";
    case FUI_PREV_TAB:         return "prev_tab";
    case FUI_NEXT_TAB:         return "next_tab";
    case FUI_SECONDARY:        return "secondary";
    case FUI_TERTIARY:         return "tertiary";
    case FUI_PAGE_UP:          return "page_up";
    case FUI_PAGE_DOWN:        return "page_down";
    case FUI_TOGGLE_INSPECTOR: return "toggle_inspector";
    case FUI_TOGGLE_CREATE:    return "toggle_create";
    case FUI_OPEN_TOOLS:       return "open_tools";
    default:                   return "";
    }
}

/* Keep the editor preference, discard any incomplete tap/hold. */
static void forge_gamepad_reset(forge_gamepad_t *g) {
    int preset = g->preset;
    memset(g, 0, sizeof *g);
    g->preset = preset;
    g->input_mode = FORGE_INPUT_KBM;
    g->wait_neutral = 1;
}

static void forge_gamepad_init(forge_gamepad_t *g) {
    g->preset = FORGE_PAD_HYBRID;
    forge_gamepad_reset(g);
}

static float forge_pad_axis(int16_t raw, float deadzone) {
    float v = raw < 0 ? (float)raw / 32768.0f : (float)raw / 32767.0f;
    float av = fabsf(v);
    if (av <= deadzone) return 0.0f;
    float scaled = (av - deadzone) / (1.0f - deadzone);
    if (scaled > 1.0f) scaled = 1.0f;
    return v < 0.0f ? -scaled : scaled;
}

static void forge_pad_emit_ui(forge_pad_out_t *out, uint8_t ev) {
    if (ev && out->ui_event_count < (int)(sizeof out->ui_events / sizeof out->ui_events[0])) {
        out->ui_events[out->ui_event_count++] = ev;
    }
}

/* Steps the controller state machine by one simulation tick (`dt_sec`, ~1/60s).
 * `editing`: player is in Monitor mode; `holding`: holding/carrying an object;
 * `aiming`: aiming at an object; `ui_captured`: a Forge menu overlay is open. */
static void forge_gamepad_step(forge_gamepad_t *g, const forge_pad_raw_t *raw,
                               uint64_t now_ms, float dt_sec,
                               int editing, int holding, int aiming, int ui_captured,
                               forge_pad_out_t *out) {
    memset(out, 0, sizeof *out);
    if (!raw || !raw->connected) {
        forge_gamepad_reset(g);
        return;
    }
    g->connected = 1;
    if (dt_sec <= 0.0f || dt_sec > 0.1f) dt_sec = 1.0f / 60.0f;

    uint16_t btns = raw->buttons;
    int lt = g->prev_lt ? (raw->lt >= FG_TRIG_OFF) : (raw->lt >= FG_TRIG_ON);
    int rt = g->prev_rt ? (raw->rt >= FG_TRIG_OFF) : (raw->rt >= FG_TRIG_ON);
    uint16_t pressed = (uint16_t)(btns & ~g->prev_buttons);
    uint16_t released = (uint16_t)(~btns & g->prev_buttons);
    int lt_pressed = lt && !g->prev_lt;
    int rt_pressed = rt && !g->prev_rt;
    if (pressed & FG_BTN_LB) g->lb_down_ms = now_ms;

    float lx = forge_pad_axis(raw->lx, FG_STICK_DEADZONE);
    float ly = forge_pad_axis(raw->ly, FG_STICK_DEADZONE);
    float rx = forge_pad_axis(raw->rx, FG_STICK_DEADZONE);
    float ry = forge_pad_axis(raw->ry, FG_STICK_DEADZONE);

    /* View belongs to the scoreboard and its shortcuts. In particular
       View+Down must never delete an object, even if View comes up first.
       A new device or return from another screen also starts unarmed. */
    if (btns & (FG_BTN_BACK | FG_BTN_START)) {
        forge_gamepad_reset(g);
        g->connected = 1;
        g->input_mode = FORGE_INPUT_GAMEPAD;
        return;
    }
    if (g->opening_until) {
        if (!ui_captured && now_ms < g->opening_until) return;
        g->opening_until = 0;
    }
    if (g->wait_neutral) {
        if (!btns && raw->lt < FG_TRIG_OFF && raw->rt < FG_TRIG_OFF &&
            (!ui_captured || (fabsf(lx) < FG_NAV_STICK_ON && fabsf(ly) < FG_NAV_STICK_ON))) {
            g->wait_neutral = 0;
            g->ui_was_captured = ui_captured;
        }
        return;
    }

    /* Any deliberate controller activity switches live prompts to Gamepad mode. */
    if (btns != 0 || lt || rt || fabsf(lx) > 0.1f || fabsf(ly) > 0.1f || fabsf(rx) > 0.1f || fabsf(ry) > 0.1f) {
        g->input_mode = FORGE_INPUT_GAMEPAD;
    }

    if (ui_captured) {
        int entering_ui = !g->ui_was_captured;
        g->a_pressed_in_world = 0;
        g->a_with_lb = 0;
        g->ui_was_captured = 1;

        /* Directional input from D-Pad or Left Stick with smooth auto-repeat. */
        uint8_t dir = 0;
        if ((btns & FG_BTN_DPAD_UP) || ly > FG_NAV_STICK_ON) dir = 1;
        else if ((btns & FG_BTN_DPAD_DOWN) || ly < -FG_NAV_STICK_ON) dir = 2;
        else if ((btns & FG_BTN_DPAD_LEFT) || lx < -FG_NAV_STICK_ON) dir = 3;
        else if ((btns & FG_BTN_DPAD_RIGHT) || lx > FG_NAV_STICK_ON) dir = 4;

        if (dir == 0) {
            g->repeat_dir = 0;
        } else if (entering_ui) {
            /* Do not jump rows if the player had Left Stick deflected while flying into a menu. */
            g->repeat_dir = dir;
            g->repeat_next_ms = now_ms + FG_REPEAT_INITIAL_MS;
        } else if (dir != g->repeat_dir) {
            g->repeat_dir = dir;
            g->repeat_next_ms = now_ms + FG_REPEAT_INITIAL_MS;
            forge_pad_emit_ui(out, dir == 1 ? FUI_UP : dir == 2 ? FUI_DOWN : dir == 3 ? FUI_LEFT : FUI_RIGHT);
        } else if (now_ms >= g->repeat_next_ms) {
            g->repeat_next_ms = now_ms + FG_REPEAT_STEP_MS;
            forge_pad_emit_ui(out, dir == 1 ? FUI_UP : dir == 2 ? FUI_DOWN : dir == 3 ? FUI_LEFT : FUI_RIGHT);
        }

        /* One deliberate choice per sample. A + X must never count
           as both presses of a destructive confirmation. Back wins,
           and moving to a row does not also activate that new row. */
        if (pressed & FG_BTN_B) {
            out->ui_event_count = 0;
            forge_pad_emit_ui(out, FUI_BACK);
        } else if (!out->ui_event_count) {
            if (pressed & FG_BTN_LB) forge_pad_emit_ui(out, FUI_PREV_TAB);
            else if (pressed & FG_BTN_RB) forge_pad_emit_ui(out, FUI_NEXT_TAB);
            else if (lt_pressed) forge_pad_emit_ui(out, FUI_PAGE_UP);
            else if (rt_pressed) forge_pad_emit_ui(out, FUI_PAGE_DOWN);
            else if (pressed & FG_BTN_Y) forge_pad_emit_ui(out, FUI_TERTIARY);
            else if (pressed & FG_BTN_A) forge_pad_emit_ui(out, FUI_CONFIRM);
            else if (pressed & FG_BTN_X) forge_pad_emit_ui(out, FUI_SECONDARY);
        }

        g->prev_buttons = btns;
        g->prev_lt = lt;
        g->prev_rt = rt;
        return;
    }

    /* Leaving UI capture: wait for buttons held during close to release first. */
    if (g->ui_was_captured) {
        g->repeat_dir = 0;
        if (btns == 0 && !lt && !rt) g->ui_was_captured = 0;
        g->prev_buttons = btns;
        g->prev_lt = lt;
        g->prev_rt = rt;
        return;
    }

    /* ---- World gameplay (no Forge menu open) ---- */
    /* Lua drains the event ring on a slower tick. A quick X then Y (or
       both on one frame) must never delete the selected object while
       the Inspector is opening. Recover if the overlay fails to mount. */
    uint8_t open = FUI_NONE;
    if (!editing) {
        if (pressed & FG_BTN_DPAD_DOWN) open = FUI_OPEN_TOOLS;
    } else if (!(holding && lt)) {
        if (pressed & FG_BTN_X) open = holding || aiming ? FUI_TOGGLE_INSPECTOR : FUI_OPEN_TOOLS;
        else if (g->preset == FORGE_PAD_REACH && (pressed & FG_BTN_B)) open = FUI_TOGGLE_CREATE;
        else if (g->preset == FORGE_PAD_HYBRID && !holding && !aiming && (pressed & FG_BTN_Y))
            open = FUI_TOGGLE_CREATE;
    }
    if (open) {
        forge_pad_emit_ui(out, open);
        forge_gamepad_reset(g);
        g->input_mode = FORGE_INPUT_GAMEPAD;
        g->connected = 1;
        g->opening_until = now_ms + 750;
        return;
    }
    if (pressed & FG_BTN_DPAD_UP) {
        out->commands |= FGC_TOGGLE_MONITOR;
    }

    if (!editing) {
        g->prev_buttons = btns;
        g->prev_lt = lt;
        g->prev_rt = rt;
        return;
    }

    /* Monitor mode: LT held while holding an object -> smooth 3-axis analog rotation! */
    if (holding && lt) {
        out->lock_camera = 1;
        out->has_analog_rot = 1;
        /* Quadratic stick response (gentle precision near center, brisk full-tilt). */
        const float max_deg_per_sec = 165.0f;
        float sy = -rx * fabsf(rx);  /* right stick right -> clockwise (-yaw in Blam +Z up) */
        float sp = ry * fabsf(ry);   /* right stick up -> pitch nose up (+pitch) */
        float roll_in = ((btns & FG_BTN_RB) ? 1.0f : 0.0f) - ((btns & FG_BTN_LB) ? 1.0f : 0.0f);
        out->dyaw_deg = sy * max_deg_per_sec * dt_sec;
        out->dpitch_deg = sp * max_deg_per_sec * dt_sec;
        out->droll_deg = roll_in * 110.0f * dt_sec;
        if (pressed & FG_BTN_RIGHT_THUMB) out->commands |= FGC_RESET_ROTATION;
        if (rt_pressed) out->commands |= (btns & FG_BTN_LB) ? FGC_DROP_FIXED : FGC_GRAB;
        if (g->preset == FORGE_PAD_REACH) {
            if (pressed & FG_BTN_A) {
                g->a_down_ms = now_ms;
                g->a_pressed_in_world = 1;
                g->a_with_lb = (btns & FG_BTN_LB) != 0;
            }
            if ((released & FG_BTN_A) && g->a_pressed_in_world) {
                g->a_pressed_in_world = 0;
                if (now_ms >= g->a_down_ms && (now_ms - g->a_down_ms) <= FG_TAP_MAX_MS) {
                    out->commands |= (g->a_with_lb || (btns & FG_BTN_LB)) ? FGC_DROP_FIXED : FGC_GRAB;
                }
                g->a_with_lb = 0;
            }
        }
        if (out->commands & (FGC_GRAB | FGC_DROP_FIXED | FGC_DELETE)) {
            out->has_analog_rot = 0;
            out->lock_camera = 0;
            out->dyaw_deg = 0.0f;
            out->dpitch_deg = 0.0f;
            out->droll_deg = 0.0f;
        }
        g->prev_buttons = btns;
        g->prev_lt = lt;
        g->prev_rt = rt;
        return;
    }

    /* Holding without LT: smooth continuous push/pull via RB / LB + snap yaw on D-Pad. */
    if (holding) {
        const float dist_speed = 4.0f; /* wu/s (~12 m/s, smooth & controllable) */
        if (btns & FG_BTN_RB) out->dist_delta += dist_speed * dt_sec;
        /* Brief grace delay on LB so LB+RT / LB+A Drop Fixed does not yank the piece inward. */
        if ((btns & FG_BTN_LB) && now_ms >= g->lb_down_ms && (now_ms - g->lb_down_ms) >= FG_LB_PULL_DELAY_MS) {
            out->dist_delta -= dist_speed * dt_sec;
        }
        if (pressed & FG_BTN_DPAD_LEFT) out->commands |= FGC_ROTATE_LEFT;
        if (pressed & FG_BTN_DPAD_RIGHT) out->commands |= FGC_ROTATE_RIGHT;
        if (pressed & FG_BTN_RIGHT_THUMB) out->commands |= FGC_RESET_ROTATION;
        if (pressed & FG_BTN_DPAD_DOWN) out->commands |= FGC_DELETE;

        if (g->preset == FORGE_PAD_REACH) {
            if (pressed & FG_BTN_A) {
                g->a_down_ms = now_ms;
                g->a_pressed_in_world = 1;
                g->a_with_lb = (btns & FG_BTN_LB) != 0;
            }
            if ((released & FG_BTN_A) && g->a_pressed_in_world) {
                g->a_pressed_in_world = 0;
                if (now_ms >= g->a_down_ms && (now_ms - g->a_down_ms) <= FG_TAP_MAX_MS) {
                    out->commands |= (g->a_with_lb || (btns & FG_BTN_LB)) ? FGC_DROP_FIXED : FGC_GRAB;
                }
                g->a_with_lb = 0;
            }
            if (rt_pressed) out->commands |= (btns & FG_BTN_LB) ? FGC_DROP_FIXED : FGC_GRAB;
            if (pressed & FG_BTN_Y) out->commands |= FGC_DELETE;
        } else {
            /* Hybrid preset */
            if (rt_pressed) out->commands |= (btns & FG_BTN_LB) ? FGC_DROP_FIXED : FGC_GRAB;
            if (pressed & FG_BTN_Y) out->commands |= FGC_DELETE;
        }
        if (out->commands & (FGC_GRAB | FGC_DROP_FIXED | FGC_DELETE)) {
            out->dist_delta = 0.0f;
        }
    } else {
        /* Monitor free flight / aiming at an object */
        if (pressed & FG_BTN_DPAD_LEFT) out->commands |= FGC_GRID;
        if (pressed & FG_BTN_DPAD_RIGHT) out->commands |= FGC_ROTATION_SNAP;
        if (pressed & FG_BTN_RIGHT_THUMB) out->commands |= FGC_TOGGLE_AXES;
        if (pressed & FG_BTN_DPAD_DOWN && aiming) out->commands |= FGC_DELETE;

        if (aiming) {
            if (pressed & FG_BTN_RB) out->commands |= FGC_DUPLICATE;
            if (pressed & FG_BTN_LB) out->commands |= FGC_PHYSICS;
        }

        if (g->preset == FORGE_PAD_REACH) {
            if (pressed & FG_BTN_A) {
                g->a_down_ms = now_ms;
                g->a_pressed_in_world = 1;
                g->a_with_lb = 0;
            }
            if ((released & FG_BTN_A) && g->a_pressed_in_world) {
                g->a_pressed_in_world = 0;
                if (now_ms >= g->a_down_ms && (now_ms - g->a_down_ms) <= FG_TAP_MAX_MS && aiming) {
                    out->commands |= FGC_GRAB;
                }
            }
            if (rt_pressed && aiming) out->commands |= FGC_GRAB;
            if (pressed & FG_BTN_Y && aiming) out->commands |= FGC_DELETE;
        } else {
            /* Hybrid preset: RT only grabs when aiming; Y deletes when aiming else opens Create Browser. */
            if (rt_pressed && aiming) out->commands |= FGC_GRAB;
            if (pressed & FG_BTN_Y && aiming) out->commands |= FGC_DELETE;
        }
    }

    g->prev_buttons = btns;
    g->prev_lt = lt;
    g->prev_rt = rt;
}
#endif
