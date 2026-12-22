-- Run from the repository root with Lua 5.4.
-- Exercises full controller UX across hud.lua, menu.lua (including Telemetry Pill
-- & Controller Layout preset), and real main.lua (poll_ui_events, set_ui_capture
-- heartbeat, notify_kbm, Browser <-> Inspector switching).
local checks = 0
local function eq(actual, expected, msg)
    checks = checks + 1
    assert(actual == expected, (msg and (msg .. ": ") or "") .. "expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function contains(text, part)
    checks = checks + 1
    assert(type(text) == "string" and text:find(part, 1, true), "missing '" .. tostring(part) .. "' in:\n" .. tostring(text))
end

local Theme = assert(loadfile("mods/MJOLNIRForge/Scripts/ui_theme.lua"))()
local Menu = assert(loadfile("mods/MJOLNIRForge/Scripts/menu.lua"))()

-- 1. Adaptive Gamepad HUD: Hybrid & Reach Classic glyphs + browserOpen hiding quick palette.
do
    local function block()
        return setmetatable({
            IsValid = function() return true end,
            AddToViewport = function() end,
            SetText = function(self, text) self.text = text end,
            SetVisibility = function(self, v) self.visibility = v end,
            SetRenderOpacity = function(self, a) self.opacity = a end,
            SetColorAndOpacity = function() end,
            SetWidthOverride = function() end,
        }, { __index = function(self, k)
            local child = block()
            rawset(self, k, child)
            return child
        end })
    end
    local widget = block()
    local env = setmetatable({
        FText = function(v) return v end,
        FName = function(v) return v end,
        ExecuteInGameThreadWithDelay = function() end,
        StaticFindObject = function(path)
            if path == "/Script/UMG.Default__WidgetBlueprintLibrary" then
                return { Create = function() return widget end }
            end
            return {
                MakeSoftClassPath = function(_, v) return v end,
                Conv_SoftClassPathToSoftClassRef = function(_, v) return v end,
                LoadClassAsset_Blocking = function() return block() end,
                MakeSoftObjectPath = function(_, v) return v end,
                Conv_SoftObjPathToSoftObjRef = function(_, v) return v end,
                LoadAsset_Blocking = function() return nil end,
            }
        end,
    }, { __index = _G })
    local Hud = assert(loadfile("mods/MJOLNIRForge/Scripts/hud.lua", "t", env))()
    Hud.init({ log = function() end, pc = function() return block() end, retainClass = function(_, c) return c end })
    local keys = {
        toggle = "B", grab = "V", duplicate = "N", delete = "DEL", nearer = "PAGE_DOWN", farther = "PAGE_UP",
        place = "INS", prev_category = "LEFT_ARROW", next_category = "RIGHT_ARROW", prev_item = "UP_ARROW", next_item = "DOWN_ARROW",
        save = "F5", load = "F6", revert = "F2", channel = "P", rotate_left = "OEM_COMMA", rotate_right = "OEM_PERIOD",
        physics = "F3", grid = "F4", rotation_snap = "F10", create_menu = "F1", menu = "M",
    }
    local row = { palette = 0, entry = 0, group = "weap", tag = "assault_rifle", placeable = true }

    -- Hybrid gamepad aiming
    local s = {
        forge = "1", player = "0", editing = "1", input_mode = "gamepad", pad_preset = "hybrid",
        held = "ffffffff", cursor = "10001", cursor_tag = "assault_rifle", cursor_group = "weap",
        physics = "fixed", grid_m = "0.5", rotation_snap = "15", axes_mode = "global",
    }
    eq(Hud.render(s, keys, "Crossline", { row }, row, false), true)
    eq(widget.Control0Key.text, "D-PAD ↑")
    eq(widget.Control1Key.text, "RT")
    eq(widget.Control1Act.text, "PICK UP")
    eq(widget.Control4Key.text, "X")
    eq(widget.Control4Act.text, "INSPECTOR")
    eq(widget.Control5Key.text, "Y")
    eq(widget.Control5Act.text, "DELETE", "Hybrid aiming Y deletes target")
    eq(widget.Target0Key.text, "RT")
    eq(widget.Target1Key.text, "RB")
    eq(widget.Target2Key.text, "Y")
    eq(widget.PaletteSize.visibility, 3, "quick palette visible when browser closed")
    eq(widget.PalettePrev.visibility, 1, "quick palette LB/RB hidden in gamepad free flight")
    eq(widget.PaletteHint0Act.text, "DELETE", "never invite Y to create while it deletes")
    eq(widget.PaletteHint1Act.text, "INSPECTOR", "quick palette hint 1 action is INSPECTOR")
    contains(widget.PaletteTitle.text, "[Y] DELETE")

    -- Hybrid gamepad empty air -> Y is CREATE
    s.cursor = "ffffffff"; s.cursor_tag = nil
    eq(Hud.render(s, keys, "Crossline", { row }, row, false), true)
    eq(widget.Control5Key.text, "Y")
    eq(widget.Control5Act.text, "CREATE", "Hybrid empty air Y opens Create")
    eq(widget.PaletteHint0Act.text, "CREATE")
    eq(widget.PaletteHint1Act.text, "TOOLS")

    -- Reach Classic gamepad holding + browserOpen hides quick palette!
    s.pad_preset = "reach"
    s.held = "10001"; s.held_tag = "assault_rifle"; s.held_group = "weap"; s.distance = "5.0"
    eq(Hud.render(s, keys, "Crossline", { row }, row, true), true)
    eq(widget.Control1Key.text, "A", "Reach Classic grab/drop is A")
    eq(widget.Control1Act.text, "DROP")
    eq(widget.Control3Key.text, "LT+RS")
    eq(widget.Control3Act.text, "ROTATE")
    eq(widget.Target0Key.text, "A")
    eq(widget.Target1Key.text, "LT+RS")
    eq(widget.PaletteSize.visibility, 1, "quick palette hidden when Object Browser open")
    eq(Hud.render(s, keys, "Crossline", { row }, row, false), true)
    contains(widget.PaletteTitle.text, "[LT+RS] ROTATE 3-AXIS")
    contains(widget.PaletteTitle.text, "TURN 15°")
    eq(widget.PaletteHint0Key.text, "B")
    s.rotating = "1"
    eq(Hud.render(s, keys, "Crossline", { row }, row, false), true)
    eq(widget.PaletteHint1Act.text, "ROLL")
    eq(widget.Target2Act.text, "RESET")
    eq(widget.Control4Act.text, "DROP FIXED")
    s.rotating = "0"

    -- Spartan mode gamepad prompts match real Spartan bindings (D-PAD ↑ Monitor, D-PAD ↓ Tools)
    s.editing = "0"
    eq(Hud.render(s, keys, "Crossline", { row }, row, false), true)
    eq(widget.Control0Key.text, "D-PAD ↑")
    eq(widget.Control0Act.text, "FORGE MONITOR")
    eq(widget.Control1Key.text, "D-PAD ↓")
    eq(widget.Control1Act.text, "FORGE TOOLS")
    eq(widget.Control2.visibility, 1, "no fake Spartan 3rd button")

    -- Controller toast messages
    eq(Hud.notice("controller hybrid", "Obj"), "CONTROLLER  HYBRID")
    eq(Hud.notice("controller reach classic", "Obj"), "CONTROLLER  REACH CLASSIC")
    contains(Hud.notice("reverted: saved layout moved to history", "Obj", keys, true), "TOOLS > LOAD LAYOUT")
end

-- 2. Revamped Inspector rich metadata (swatches, toggles, progress bars, pad_preset, gamepad confirm, audio).
do
    local cues = {}
    local presetCalls = {}
    local native = {
        set_pad_preset = function(p) presetCalls[#presetCalls + 1] = p end,
        delete_all_type = function() end,
    }
    local menu = Menu.new({
        theme = Theme,
        audio = { play = function(c) cues[#cues + 1] = c end },
        ui = { show = function() return true end, hide = function() end },
    })
    local s = {
        forge = "1", player = "0", editing = "1", input_mode = "gamepad", pad_preset = "hybrid",
        held = "10001", held_tag = "energy_sword", held_group = "weap",
        team = "red", team_id = "0", color = "1", physics = "fixed", respawn = "30",
        place_at_start = "1", mp_type = "1", mp_type_name = "weapon", spare_clips = "4",
        budget = "1000", spent = "860",
    }
    menu:open("PROPERTIES")
    eq(cues[#cues], "Open")
    local view = menu:buildView(s, {}, {}, {})
    eq(view.inputBadge, "PAD · HYBRID")
    eq(view.targetKind, "holding")
    eq(view.footerPrompts[1].glyph.label, "D-PAD")
    eq(view.footerPrompts[3].glyph.label, "Y")
    eq(view.footerPrompts[5].glyph.label, "B", "five footer slots, keep Back visible")
    eq(view.footerPrompts[4].glyph.label, "A")

    -- Check swatch on team & color, toggleState on place_at_start, progress on respawn.
    local byId = {}
    for _, r in ipairs(view.richRows) do byId[r.id] = r end
    eq(byId.team.swatch, Theme.TEAM_COLORS[0], "Red team swatch attached")
    eq(byId.color.swatch, Theme.PRIMARY_COLORS[1], "Color 1 swatch attached")
    eq(byId.place_at_start.toggleState, true, "Boolean toggle state attached")
    assert(byId.respawn.progress and byId.respawn.progress > 0.1, "Respawn progress bar attached")

    -- Alt (Y) flips seamlessly to Object Browser.
    eq(menu:handleInput("alt", s, {}, {}, native), "open_browser")
    eq(menu:isOpen(), false)

    -- TOOLS tab: Controller Layout row toggles Hybrid (0) <-> Reach Classic (1) & gamepad confirm prompt shows [A].
    menu:open("TOOLS")
    local rows = menu:buildRows(s, {}, {})
    eq(rows[1].id, "pad_preset")
    eq(rows[1].value, "Hybrid")
    menu:handleInput("right", s, {}, {}, native)
    eq(presetCalls[#presetCalls], 1, "Hybrid -> Reach Classic (1)")
    s.pad_preset = "reach"
    menu:handleInput("confirm", s, {}, {}, native)
    eq(presetCalls[#presetCalls], 0, "Reach Classic -> Hybrid (0)")

    -- Arming confirm in gamepad mode shows PRESS A AGAIN.
    for i, r in ipairs(rows) do if r.id == "delete_all_type" then menu.rowIndex = i; break end end
    menu:handleInput("confirm", s, {}, {}, native)
    contains(table.concat(menu:formatLines(s, {}, {}), "\n"), "[CONFIRM? PRESS A AGAIN]")
end

-- 3. Live 3-Axis Telemetry Pill visibility & formatting.
do
    local shown, lastView = false, nil
    local tele = Menu.newTelemetry({
        theme = Theme,
        ui = {
            show = function(_, view) shown = true; lastView = view; return true end,
            hide = function() shown = false end,
        },
    })
    local base = {
        forge = "1", player = "0", editing = "1", held = "10001",
        target_pos = "1.500,-2.250,4.000", target_rot = "90.0,15.0,-30.0",
        axes_mode = "local", rotation_snap = "15", grid_m = "0.5",
        input_mode = "gamepad", pad_preset = "hybrid", rotating = "0",
    }
    eq(tele:sync(base, false), true)
    eq(shown, true)
    eq(lastView.badge, "HOLDING")
    contains(lastView.pose, "X 1.50  Y -2.25  Z 4.00 m")
    contains(lastView.pose, "Y 90.0°  P 15.0°  R -30.0°")
    contains(lastView.meta, "LOCAL · 15° · 0.5m")
    contains(lastView.hint, "[LT + RS] 3-AXIS ROTATE")

    -- Rotating state switches badge & shows 3-axis stick/roll hints.
    base.rotating = "1"
    eq(tele:sync(base, false), true)
    eq(lastView.badge, "ROTATING")
    contains(lastView.hint, "[RS] YAW / PITCH")
    contains(lastView.hint, "[LB / RB] ROLL")

    -- Opening an overlay hides the telemetry pill cleanly.
    eq(tele:sync(base, true), false)
    eq(shown, false)

    -- Dropping object hides telemetry pill.
    base.held = "ffffffff"
    eq(tele:sync(base, false), false)
    eq(shown, false)
end

-- 4. End-to-end main.lua: controller UI ring events, set_ui_capture heartbeat, notify_kbm, Browser <-> Inspector!
do
    local now = 10.0
    local pressing = false
    local binds, nativeCalls, async, queued = {}, {}, nil, {}
    local pendingUiEvents = {}
    local captureCalls, shared, suspended, pause = {}, {}
    local stateText = "forge=1\nplayer=0\nediting=1\nheld=ffffffff\ncursor=10001\ncursor_tag=assault_rifle\nteam=neutral\nteam_id=8\nphysics=normal\nselected=0\npalette_version=1\ninput_mode=gamepad\npad_preset=hybrid\n"
    local paletteText = "0\t0\tweap\tassault_rifle\t1\t0\t8\t10\t\t0\t1\t0\t8\n0\t1\tweap\tshotgun\t1\t0\t4\t15\t\t0\t1\t0\t4\n"
    local testenv
    testenv = setmetatable({
        Key = setmetatable({}, { __index = function(_, name) return name end }),
        os = { clock = function() return now end },
        print = function() end,
        io = { open = function(path)
            if path:match("forge_state%.txt$") then return { read = function() return stateText end, close = function() end } end
            if path:match("forge_palette%.txt$") then return { read = function() return paletteText end, close = function() end } end
        end },
        RegisterKeyBind = function(key, _, cb)
            binds[key] = function() pressing = true; cb(); pressing = false end
        end,
        RegisterHook = function(name, fn) if name:find("SetUIActive") then pause = fn end end,
        ModRef = {
            SetSharedVariable = function(_, name, value) shared[name] = value end,
            GetSharedVariable = function(_, name) return shared[name] end,
        },
        FindAllOf = function() return {} end,
        ExecuteInGameThread = function(cb) -- a key press may, once; a loop may not
            assert(pressing, "must never allocate recurring ExecuteInGameThread closures")
            cb()
        end,
        ExecuteInGameThreadWithDelay = function(d, cb) queued[d] = cb end,
        LoopAsync = function(_, cb) async = cb end,
        package = { loadlib = function(_, name)
            local act = name:match("mjolnir_forge_(.+)")
            if act == "poll_ui_events" then
                return function()
                    local evs = pendingUiEvents
                    pendingUiEvents = {}
                    return evs
                end
            end
            if act == "set_ui_capture" then
                return function(on, blocked)
                    captureCalls[#captureCalls + 1] = on
                    suspended = blocked
                end
            end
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

    testenv._G = testenv
    local tickFn, lastDelay = nil, nil
    testenv.ExecuteInGameThreadWithDelay = function(d, cb)
        queued[d] = cb
        lastDelay = d
        if d == 100 or d == 33 then tickFn = cb end
    end

    assert(loadfile("mods/MJOLNIRForge/Scripts/main.lua", "t", testenv))()
    queued[5000]()
    async()
    tickFn() -- initial tick, no overlays -> no capture yet
    eq(#captureCalls, 0, "no UI capture when overlays closed")
    eq(lastDelay, 100, "idle cadence is 100ms")

    -- Drive EXACT strings emitted by C forge_ui_event_name():
    -- Controller Y opens Create Browser ("toggle_create") -> set_ui_capture(true) & 33ms fast cadence!
    pendingUiEvents = { "toggle_create" }
    tickFn()
    eq(captureCalls[#captureCalls], true, "set_ui_capture(true) when Create Browser opens")
    eq(shared["MJOLNIR.controls.owner"], "forge", "Forge takes focus")
    eq(lastDelay, 33, "active overlay switches cadence to 33ms")

    -- Controller Down moves to Shotgun (dllIndex 1), then A confirms atomic select_palette(1, true) & closes!
    pendingUiEvents = { "down", "confirm" }
    tickFn()
    eq(nativeCalls[#nativeCalls].act, "select_palette")
    eq(nativeCalls[#nativeCalls].args[1], 1)
    eq(nativeCalls[#nativeCalls].args[2], true, "controller confirm placed Shotgun atomically")
    eq(captureCalls[#captureCalls], false, "set_ui_capture(false) immediately after Browser closes")
    eq(lastDelay, 100, "closing overlay returns cadence to 100ms")

    -- Controller X ("toggle_inspector") -> Y ("tertiary") flips to Create Browser -> B ("back") closes!
    pendingUiEvents = { "toggle_inspector" }
    tickFn()
    eq(captureCalls[#captureCalls], true)
    pendingUiEvents = { "tertiary" }
    tickFn()
    eq(captureCalls[#captureCalls], true, "still captured after flipping Inspector -> Browser via tertiary")
    pendingUiEvents = { "back" }
    tickFn()
    eq(captureCalls[#captureCalls], false, "capture released on B (back) in Browser")

    -- Controller open_tools -> B ("back") closes Inspector cleanly (never trapped!).
    pendingUiEvents = { "open_tools" }
    tickFn()
    eq(captureCalls[#captureCalls], true)
    pendingUiEvents = { "back" }
    tickFn()
    eq(captureCalls[#captureCalls], false, "capture released on B (back) in Inspector")

    -- Keyboard press notifies DLL of KB+M mode before dispatching command.
    now = now + 1
    binds.F1() -- opens Create Browser via keyboard
    eq(captureCalls[#captureCalls], true, "do not wait one poll before blocking editor controls")
    eq(shared["MJOLNIR.controls.owner"], "forge")
    local sawKbm = false
    for _, c in ipairs(nativeCalls) do if c.act == "notify_kbm" then sawKbm = true end end
    eq(sawKbm, true, "keyboard press calls notify_kbm")
    tickFn()
    eq(captureCalls[#captureCalls], true, "F1 Create Browser also activates UI capture")
    now = now + 1
    binds.M() -- switches from Create Browser to Inspector
    now = now + 1
    binds.END() -- closes Inspector
    eq(captureCalls[#captureCalls], false, "release immediately on keyboard close")
    tickFn()
    eq(captureCalls[#captureCalls], false, "END releases UI capture")
    eq(shared["MJOLNIR.controls.owner"], "", "release focus on close")
    shared["MJOLNIR.controls.owner"] = "chat"
    pendingUiEvents = { "toggle_inspector", "confirm" }
    tickFn()
    eq(suspended, true, "suspend native pad while chat is open")
    now = now + 1
    local count = #nativeCalls
    binds.DEL()
    eq(#nativeCalls, count, "no world action while typing")
    shared["MJOLNIR.controls.owner"] = ""
    tickFn()
    eq(suspended, false, "chat closed")
    eq(captureCalls[#captureCalls], false, "chat drained the pending inspector events")
    pause(nil, { get = function() return true end })
    eq(suspended, true, "pause suspends the native dispatcher before the next tick")
    tickFn()
    eq(suspended, true, "pause blocks controller")
    binds.F1()
    pause(nil, { get = function() return false end })
    tickFn()
    eq(captureCalls[#captureCalls], false, "pause blocks keyboard")
end

print("Forge gamepad UX & integration: " .. checks .. " checks passed")
