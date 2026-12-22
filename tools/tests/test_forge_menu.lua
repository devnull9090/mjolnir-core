-- Run from the repository root with Lua 5.4.
-- Exercises mods/MJOLNIRForge/Scripts/menu.lua, v2 hud.lua extensions, and
-- main.lua menu key routing without a game or UObject cache.
local checks = 0
local function eq(actual, expected, msg)
    checks = checks + 1
    assert(actual == expected, (msg and (msg .. ": ") or "") .. "expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function near(actual, expected, eps, msg)
    checks = checks + 1
    eps = eps or 1e-4
    assert(type(actual) == "number" and math.abs(actual - expected) <= eps,
        (msg and (msg .. ": ") or "") .. "expected ~" .. tostring(expected) .. ", got " .. tostring(actual))
end
local function contains(text, part)
    checks = checks + 1
    assert(type(text) == "string" and text:find(part, 1, true), "missing '" .. tostring(part) .. "' in:\n" .. tostring(text))
end

local Menu = assert(loadfile("mods/MJOLNIRForge/Scripts/menu.lua"))()
local Hud = assert(loadfile("mods/MJOLNIRForge/Scripts/hud.lua"))()

-- 1. Menu.parseLabels preserves empty/unnamed slots and trims only the trailing newline.
eq(#Menu.parseLabels(""), 0, "empty labels")
eq(#Menu.parseLabels(nil), 0, "nil labels")
local lbls = Menu.parseLabels("ctf_flag_return\n\nkoth_hill\n")
eq(#lbls, 3, "3 labels with middle unnamed")
eq(lbls[1], "ctf_flag_return")
eq(lbls[2], "")
eq(lbls[3], "koth_hill")
local single = Menu.parseLabels("assault_bomb")
eq(#single, 1)
eq(single[1], "assault_bomb")

-- Helper to capture all native calls + UI visibility.
local function harness()
    local now = 10.0
    local calls = {}
    local uiState = { visible = false, text = nil, shows = 0, hides = 0 }
    local function rec(name)
        return function(...)
            calls[#calls + 1] = { name = name, args = { ... } }
        end
    end
    local native = {
        api_v2 = function() return 2 end,
        set_property = rec("set_property"),
        set_shape = rec("set_shape"),
        set_quota = rec("set_quota"),
        set_transform = rec("set_transform"),
        nudge_transform = rec("nudge_transform"),
        reset_rotation = rec("reset_rotation"),
        drop_fixed = rec("drop_fixed"),
        axes_mode = rec("axes_mode"),
        megalo_triggers = rec("megalo_triggers"),
        new_round = rec("new_round"),
        delete_all_type = rec("delete_all_type"),
        delete_all_palette = rec("delete_all_palette"),
        set_variant = rec("set_variant"),
        grid = rec("grid"),
        rotation_snap = rec("rotation_snap"),
        save = rec("save"),
        load = rec("load"),
        revert = rec("revert"),
        physics = rec("physics"),
        team = rec("team"),
    }
    local menu = Menu.new({
        now = function() return now end,
        ui = {
            show = function(text) uiState.visible = true; uiState.text = text; uiState.shows = uiState.shows + 1; return true end,
            hide = function() uiState.visible = false; uiState.hides = uiState.hides + 1 end,
        },
    })
    local function findRow(state, labels, palette, id)
        local rows = menu:buildRows(state, labels, palette)
        for i, r in ipairs(rows) do
            if r.id == id then return i, r, rows end
        end
        return nil, nil, rows
    end
    local function selectRow(state, labels, palette, id)
        local idx, row = findRow(state, labels, palette, id)
        assert(idx, "row not found: " .. id)
        menu.rowIndex = idx
        return row
    end
    return menu, native, calls, uiState, findRow, selectRow, function(dt) now = now + dt end
end

local function baseState(extra)
    local s = {
        forge = "1", player = "0", editing = "1", is_client = "0",
        held = "10001", held_tag = "flag_stand", held_group = "scen",
        cursor = "ffffffff",
        team = "neutral", team_id = "8", label = "ctf_flag_return", label_id = "0", label_count = "3",
        respawn = "30", order = "2", mp_type = "0", mp_type_name = "ordinary", physics = "fixed",
        symmetry = "both", place_at_start = "1", game_specific = "0", unique_spawn = "0", shortcut = "0", color = "-1",
        shape_type = "none", shape_w = "0.000", shape_l = "0.000", shape_top = "0.000", shape_bot = "0.000",
        target_pos = "3.048,6.096,0.000", target_pos_wu = "1.0000,2.0000,0.0000", target_rot = "90.0,15.0,-30.0",
        axes_mode = "global", megalo_triggers = "0", rotation_snap = "15", grid_m = "0.5",
        target_flat = "4", target_variant = "1", quota_min = "1", quota_max = "4", quota_placed = "2", quota_limit = "8", quota_price = "10",
        budget = "1000", spent = "250", selected = "0",
        var_valid = "1", var_edit_mode = "0", var_respawn = "5", var_open_voice = "1", var_requires_all = "0",
        var_editor_invuln = "2", var_editor_speed = "6", var_editor_radar = "3",
    }
    if extra then for k, v in pairs(extra) do s[k] = v end end
    return s
end

local labels = { "ctf_flag_return", "", "koth_hill" }
local palette = { { palette = 0, entry = 0, group = "weap", tag = "assault_rifle", placeable = true } }

-- 2. PROPERTIES tab: all common properties + type-specific weapon, teleporter, location.
do
    local menu, native, calls, uiState, _, selectRow = harness()
    local s = baseState()
    eq(menu:isOpen(), false)
    eq(menu:handleInput("toggle", s, labels, palette, native), true)
    eq(menu:isOpen(), true)
    eq(menu:activeTab(), "PROPERTIES")

    selectRow(s, labels, palette, "physics")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].name, "set_property")
    eq(calls[#calls].args[1], "physics")
    eq(calls[#calls].args[2], 2, "fixed -> phased")

    -- Team wraps across all 10 options (Neutral=8 -> Red=0; Neutral left -> None=-1).
    selectRow(s, labels, palette, "team")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "team"); eq(calls[#calls].args[2], 0, "neutral -> red")
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[1], "team"); eq(calls[#calls].args[2], -1, "neutral -> none")

    -- Label cycles through loaded labels and None (-1).
    selectRow(s, labels, palette, "label")
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[1], "label"); eq(calls[#calls].args[2], -1, "label 0 -> none")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "label"); eq(calls[#calls].args[2], 1, "label 0 -> 1")

    -- Respawn steps presets (30 -> 45 right, 30 -> 20 left, confirm -> 0).
    selectRow(s, labels, palette, "respawn")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[2], 45)
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[2], 20)
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].args[2], 0)

    -- Spawn order clamps -128..127 and resets on confirm.
    selectRow(s, labels, palette, "order")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[2], 3)
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].args[2], 0)

    -- Primary color (-1 -> 0 right, -1 -> 7 left).
    selectRow(s, labels, palette, "color")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[2], 0)
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[2], 7)

    -- Symmetry + all 4 boolean flags.
    selectRow(s, labels, palette, "symmetry")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "symmetry"); eq(calls[#calls].args[2], 1)

    for _, spec in ipairs({
        { id = "place_at_start", expect = 0 },
        { id = "game_specific",  expect = 1 },
        { id = "unique_spawn",   expect = 1 },
        { id = "shortcut",       expect = 1 },
    }) do
        selectRow(s, labels, palette, spec.id)
        menu:handleInput("confirm", s, labels, palette, native)
        eq(calls[#calls].args[1], spec.id)
        eq(calls[#calls].args[2], spec.expect)
    end

    -- Weapon spare clips (mp_type == 1).
    local ws = baseState({ mp_type = "1", mp_type_name = "weapon", spare_clips = "2" })
    selectRow(ws, labels, palette, "spare_clips")
    menu:handleInput("right", ws, labels, palette, native)
    eq(calls[#calls].args[1], "spare_clips"); eq(calls[#calls].args[2], 3)

    -- Teleporter channel + 5 passability bits (bit 0 inverted: tp_pass=1 means players DISALLOWED).
    local ts = baseState({ mp_type = "14", mp_type_name = "teleporter_2way", channel = "alpha", channel_id = "0", tp_pass = "1" })
    local rPlayers = selectRow(ts, labels, palette, "tp_players")
    eq(rPlayers.value, "No", "bit 0 set = disallow_players -> Allow Players is No")
    menu:handleInput("confirm", ts, labels, palette, native)
    eq(calls[#calls].args[1], "tp_pass_toggle"); eq(calls[#calls].args[2], 0)
    local rLight = selectRow(ts, labels, palette, "tp_light")
    eq(rLight.value, "No", "bit 1 clear -> Allow Light Vehicles is No")
    menu:handleInput("confirm", ts, labels, palette, native)
    eq(calls[#calls].args[1], "tp_pass_toggle"); eq(calls[#calls].args[2], 1)
    selectRow(ts, labels, palette, "tp_proj")
    menu:handleInput("confirm", ts, labels, palette, native)
    eq(calls[#calls].args[1], "tp_pass_toggle"); eq(calls[#calls].args[2], 4)
    selectRow(ts, labels, palette, "channel")
    menu:handleInput("left", ts, labels, palette, native)
    eq(calls[#calls].args[1], "channel"); eq(calls[#calls].args[2], 31, "channel wraps 0 -> 31")

    -- Named location area (mp_type == 19).
    local ls = baseState({ mp_type = "19", mp_type_name = "named_location_area", location_name = "5" })
    selectRow(ls, labels, palette, "location")
    menu:handleInput("right", ls, labels, palette, native)
    eq(calls[#calls].args[1], "location"); eq(calls[#calls].args[2], 6)
    menu:handleInput("confirm", ls, labels, palette, native)
    eq(calls[#calls].args[2], -1, "reset location to none")

    -- Sync renders menu text, close() defers ui.hide() to game-thread sync(), and leaving Forge auto-closes.
    eq(menu:sync(s, labels, palette, { menu = "M" }), true)
    eq(uiState.visible, true)
    contains(uiState.text, "[PROPERTIES]")
    local hidesBefore = uiState.hides
    menu:close()
    eq(menu:isOpen(), false)
    eq(uiState.hides, hidesBefore, "close() must not call ui.hide() off game thread")
    eq(menu:sync(s, labels, palette), false)
    eq(uiState.hides, hidesBefore + 1, "game-thread sync() calls ui.hide()")
    menu:open()
    eq(menu:sync(s, labels, palette), true)
    local noForge = baseState({ forge = "0" })
    eq(menu:sync(noForge, labels, palette), false)
    eq(menu:isOpen(), false)
    eq(uiState.visible, false)
end

-- 3. SHAPE tab: None -> Sphere -> Cylinder -> Box, dimensions in metres -> wu, preview toggle, clear.
do
    local menu, native, calls, _, _, selectRow = harness()
    menu:open("SHAPE")
    local s = baseState()
    selectRow(s, labels, palette, "shape_type")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].name, "set_shape")
    eq(calls[#calls].args[1], 1, "none -> sphere")
    near(calls[#calls].args[2], 2.0, 1e-4, "auto-initializes 2 wu radius")

    local boxState = baseState({ shape_type = "box", shape_w = "2.0", shape_l = "3.0", shape_top = "1.5", shape_bot = "0.5" })
    selectRow(boxState, labels, palette, "shape_w")
    menu:handleInput("right", boxState, labels, palette, native) -- default step 1.0 m = 1/3.048 wu
    eq(calls[#calls].args[1], 3)
    near(calls[#calls].args[2], 2.0 + 1.0 / 3.048, 1e-4)

    selectRow(boxState, labels, palette, "shape_l")
    menu:handleInput("left", boxState, labels, palette, native)
    near(calls[#calls].args[3], 3.0 - 1.0 / 3.048, 1e-4)

    selectRow(boxState, labels, palette, "shape_top")
    menu:handleInput("right", boxState, labels, palette, native)
    near(calls[#calls].args[4], 1.5 + 1.0 / 3.048, 1e-4)

    selectRow(boxState, labels, palette, "shape_bot")
    menu:handleInput("right", boxState, labels, palette, native)
    near(calls[#calls].args[5], 0.5 + 1.0 / 3.048, 1e-4)

    eq(menu:isShapePreviewEnabled(), true)
    selectRow(boxState, labels, palette, "shape_preview")
    menu:handleInput("confirm", boxState, labels, palette, native)
    eq(menu:isShapePreviewEnabled(), false)

    selectRow(boxState, labels, palette, "shape_clear")
    menu:handleInput("confirm", boxState, labels, palette, native)
    eq(calls[#calls].args[1], 0); eq(calls[#calls].args[2], 0)
end

-- 4. COORDS tab: 3-axis nudge + snap-to-step + zero-angle + axes mode + reset + drop fixed.
do
    local menu, native, calls, _, findRow, selectRow = harness()
    menu:open("COORDS")
    local s = baseState({ target_pos = "3.100,6.096,0.000", target_rot = "90.0,15.0,-30.0" })

    -- Pos X nudge (default posStep = 0.25 m).
    selectRow(s, labels, palette, "pos_x")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].name, "nudge_transform")
    near(calls[#calls].args[1], 0.25 / 3.048, 1e-5)

    -- Pos X confirm snaps 3.100 m -> 3.00 m via set_transform mask 1.
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "set_transform")
    near(calls[#calls].args[1], 3.0 / 3.048, 1e-5)
    eq(calls[#calls].args[7], 1, "position-only mask")

    -- Pitch nudge (+15 deg default) and confirm zero-pitch (mask 2).
    selectRow(s, labels, palette, "rot_pitch")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].name, "nudge_transform")
    eq(calls[#calls].args[5], 15)
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "set_transform")
    eq(calls[#calls].args[4], 90.0); eq(calls[#calls].args[5], 0); eq(calls[#calls].args[6], -30.0); eq(calls[#calls].args[7], 2)

    selectRow(s, labels, palette, "axes_mode")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "axes_mode"); eq(calls[#calls].args[1], 1, "global -> local")

    selectRow(s, labels, palette, "reset_rotation")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "reset_rotation")

    selectRow(s, labels, palette, "drop_fixed")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "drop_fixed")

    -- Carried markers disable Pos X/Y/Z rows (cursor moves carried markers) while keeping rotation enabled.
    local carried = baseState({ held = "fffffffe", target_pos = "1.0,2.0,3.0", target_rot = "0,0,0" })
    local _, pxRow = findRow(carried, labels, palette, "pos_x")
    local _, yawRow = findRow(carried, labels, palette, "rot_yaw")
    eq(pxRow.enabled, false, "carried marker disables Pos X")
    eq(yawRow.enabled, true, "carried marker keeps Yaw enabled")
end

-- 5. QUOTAS tab: clamping min (0..placed) and max (placed..limit).
do
    local menu, native, calls, _, findRow, selectRow = harness()
    menu:open("QUOTAS")
    local s = baseState({ quota_min = "2", quota_max = "8", quota_placed = "2", quota_limit = "8" })
    selectRow(s, labels, palette, "quota_min")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].name, "set_quota"); eq(calls[#calls].args[1], 2, "min clamped to placed"); eq(calls[#calls].args[2], 8)
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[1], 1); eq(calls[#calls].args[2], 8)

    selectRow(s, labels, palette, "quota_max")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[2], 8, "max clamped to limit")
    menu:handleInput("left", s, labels, palette, native)
    eq(calls[#calls].args[2], 7)

    local _, vr = findRow(s, labels, palette, "quota_variant")
    eq(vr.value, "#2", "target_variant=1 renders as #2")
end

-- 6. TOOLS tab: 2-press confirm (arm, disarm on move, expire after 4s), Megalo toggle, all 7 variant options, client gating.
do
    local menu, native, calls, _, findRow, selectRow, advance = harness()
    menu:open("TOOLS")
    local s = baseState()

    -- First confirm arms without firing; moving cursor disarms.
    selectRow(s, labels, palette, "delete_all_type")
    local nBefore = #calls
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, nBefore, "press 1 only arms confirm")
    contains(table.concat(menu:formatLines(s, labels, palette), "\n"), "[CONFIRM? PRESS ENTER AGAIN]")
    menu:handleInput("down", s, labels, palette, native) -- disarms
    selectRow(s, labels, palette, "delete_all_type")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, nBefore, "re-arms after disarm")
    advance(5.0) -- expires after 4s
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, nBefore, "re-arms after timeout")
    advance(1.0) -- within 4s -> executes!
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, nBefore + 1)
    eq(calls[#calls].name, "delete_all_type"); eq(calls[#calls].args[1], true, "match_label defaults true")

    -- Delete all in category + Start new round.
    selectRow(s, labels, palette, "delete_all_palette")
    menu:handleInput("confirm", s, labels, palette, native)
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "delete_all_palette"); eq(calls[#calls].args[1], -1)

    selectRow(s, labels, palette, "new_round")
    menu:handleInput("confirm", s, labels, palette, native)
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "new_round")

    -- Live Megalo Scripts (Req 13): enabled in Monitor, disabled in Spartan.
    selectRow(s, labels, palette, "megalo_triggers")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "megalo_triggers"); eq(calls[#calls].args[1], 1)
    local spartanState = baseState({ editing = "0" })
    local _, megRow = findRow(spartanState, labels, palette, "megalo_triggers")
    eq(megRow.enabled, false, "Request 13 requires Monitor mode")

    -- All 7 host-only sandbox variant options + exact CU4 speed table (11=150%, 16=200%).
    selectRow(s, labels, palette, "var_edit_mode")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].name, "set_variant"); eq(calls[#calls].args[1], "edit_mode"); eq(calls[#calls].args[2], 1)

    selectRow(s, labels, palette, "var_respawn")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "respawn_time"); eq(calls[#calls].args[2], 10)

    selectRow(s, labels, palette, "var_open_voice")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].args[1], "open_voice"); eq(calls[#calls].args[2], 0)

    selectRow(s, labels, palette, "var_requires_all")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(calls[#calls].args[1], "requires_all"); eq(calls[#calls].args[2], 1)

    selectRow(s, labels, palette, "var_editor_invuln")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "editor_invuln"); eq(calls[#calls].args[2], 0, "2 -> 0")

    selectRow(s, labels, palette, "var_editor_speed")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "editor_speed"); eq(calls[#calls].args[2], 8, "100% (6) -> 120% (8)")
    local _, sp150 = findRow(baseState({ var_editor_speed = "11" }), labels, palette, "var_editor_speed")
    local _, sp200 = findRow(baseState({ var_editor_speed = "16" }), labels, palette, "var_editor_speed")
    eq(sp150.value, "150%", "CU4 code 11 is 150%")
    eq(sp200.value, "200%", "CU4 code 16 is 200%")

    selectRow(s, labels, palette, "var_editor_radar")
    menu:handleInput("right", s, labels, palette, native)
    eq(calls[#calls].args[1], "editor_radar"); eq(calls[#calls].args[2], 4, "Normal (3) -> Enhanced (4)")

    -- Revert layout: press 1 arms without calling native; press 2 calls native.revert(true).
    selectRow(s, labels, palette, "revert_layout")
    local revBefore = #calls
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, revBefore, "revert press 1 must not call native.revert")
    menu:handleInput("confirm", s, labels, palette, native)
    eq(#calls, revBefore + 1)
    eq(calls[#calls].name, "revert")
    eq(calls[#calls].args[1], true, "revert press 2 passes confirmed=true to v2 DLL")

    -- Client cannot edit host-only sandbox options.
    local clientState = baseState({ is_client = "1" })
    local _, editRow = findRow(clientState, labels, palette, "var_edit_mode")
    eq(editRow.enabled, false, "client cannot edit variant options")
end

-- 7. HUD v2 extensions: 13-column multi-variant palette + v2 toasts.
do
    local rows = Hud.parsePalette("0\t1\tweap\tassault_rifle\t1\t2\t8\t10\tobjects\\ar\t2\t12345\t1\t6\n")
    eq(#rows, 1)
    eq(rows[1].variant, 2)
    eq(rows[1].palette_sid, 12345)
    eq(rows[1].quota_min, 1)
    eq(rows[1].quota_max, 6)
    eq(Hud.paletteName(rows[1]), "Assault Rifle #3")

    local legacyRows = Hud.parsePalette("0\t1\tweap\tassault_rifle\t1\t2\t8\t10\tobjects\\ar\n")
    eq(legacyRows[1].variant, 0)
    eq(Hud.paletteName(legacyRows[1]), "Assault Rifle")

    eq(Hud.notice("released fixed", "Wall"), "DROPPED FIXED  Wall")
    eq(Hud.notice("symmetry symmetric", "Wall"), "SYMMETRY  SYMMETRIC")
    eq(Hud.notice("shape cylinder", "Hill"), "BOUNDARY SHAPE  CYLINDER")
    eq(Hud.notice("quota min 2 max 6", "Wall"), "QUOTA  MIN 2 / MAX 6")
    eq(Hud.notice("orientation reset", "Wall"), "ROTATION RESET")
    eq(Hud.notice("axes local", "Wall"), "ROTATION AXES  LOCAL")
    eq(Hud.notice("megalo scripts on", "Wall"), "LIVE MEGALO SCRIPTS  ON")
    eq(Hud.notice("starting new round", "Wall"), "STARTING NEW ROUND")
    eq(Hud.notice("deleted all of type", "Wall"), "DELETED ALL OF TYPE")
    eq(Hud.notice("deleted all in category", "Wall"), "DELETED ALL IN CATEGORY")
    eq(Hud.notice("forge option updated", "Wall"), "FORGE SESSION OPTION UPDATED")
    eq(Hud.notice("that object has no palette quota", "Wall"), "THAT OBJECT HAS NO PALETTE QUOTA")
    eq(Hud.notice("no visible palette category selected", "Wall"), "NO VISIBLE PALETTE CATEGORY SELECTED")
end

-- 8. End-to-end main.lua key routing: M opens menu, arrows route to menu instead of palette, chat blocks menu.
do
    local now, focused = 10.0, false
    local binds, nativeCalls, async, queued = {}, {}, nil, {}
    local stateText = "forge=1\nplayer=0\nediting=1\nheld=10001\nheld_tag=wall\nteam=neutral\nteam_id=8\nphysics=normal\nlabels_version=1\n"
    local chat = {
        IsValid = function() return true end, IsInViewport = function() return true end,
        GetFName = function() return { ToString = function() return "WBP_MJOLNIRChat_C_1" end } end,
        ChatInput = { HasKeyboardFocus = function() return focused end },
    }
    local testenv
    testenv = setmetatable({
        Key = setmetatable({}, { __index = function(_, name) return name end }),
        os = { clock = function() return now end },
        print = function() end,
        io = { open = function(path)
            if path:match("forge_state%.txt$") then return { read = function() return stateText end, close = function() end } end
            if path:match("forge_labels%.txt$") then return { read = function() return "ctf_flag_return\nkoth_hill\n" end, close = function() end } end
        end },
        RegisterKeyBind = function(key, _, cb) binds[key] = cb end,
        ExecuteInGameThread = function(cb) cb() end,
        FindAllOf = function() return { chat } end,
        ExecuteInGameThreadWithDelay = function(d, cb) queued[d] = cb end,
        LoopAsync = function(_, cb) async = cb end,
        package = { loadlib = function(_, name)
            local act = name:match("mjolnir_forge_(.+)")
            return function(...) nativeCalls[#nativeCalls + 1] = { act = act, args = { ... } } end
        end },
        dofile = function(path)
            if path:match("class_lifetime%.lua$") then return { new = function() return function(_, c) return c end end } end
            if path:match("lights%.lua$") then return { new = function() return { setInventory = function() end, tick = function() end } end } end
            if path:match("materials%.lua$") then return { new = function() return { setInventory = function() end, tick = function() end } end } end
            if path:match("shapes%.lua$") then return { new = function() return { sync = function() end } end } end
            return assert(loadfile(path:gsub("\\", "/"), "t", testenv))()
        end,
    }, { __index = _G })
    assert(loadfile("mods/MJOLNIRForge/Scripts/main.lua", "t", testenv))()
    queued[5000]()
    async() -- ingests forge_state.txt and forge_labels.txt

    -- Closed menu: RIGHT_ARROW calls native next_category.
    binds.RIGHT_ARROW()
    eq(nativeCalls[#nativeCalls].act, "next_category")

    -- Open menu with M: RIGHT_ARROW edits first property (physics) instead of next_category!
    now = now + 1
    binds.M()
    now = now + 1
    binds.RIGHT_ARROW()
    eq(nativeCalls[#nativeCalls].act, "set_property")
    eq(nativeCalls[#nativeCalls].args[1], "physics")
    eq(nativeCalls[#nativeCalls].args[2], 1, "normal -> fixed via menu")

    -- Typing in chat suppresses menu keys.
    now = now + 1; focused = true
    local countBefore = #nativeCalls
    binds.RIGHT_ARROW()
    eq(#nativeCalls, countBefore, "chat focus blocks menu key")

    -- Close menu with END: RIGHT_ARROW returns to palette next_category.
    now = now + 1; focused = false
    binds.END()
    now = now + 1
    binds.RIGHT_ARROW()
    eq(nativeCalls[#nativeCalls].act, "next_category")
end

print("Forge inspector menu: " .. checks .. " checks passed")
