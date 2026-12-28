-- The foreground sampler and UE's player keys have different lifetimes.
-- Drive both in one Lua state without a game, disk writes or an RPC.
local core = "mods/MJOLNIRCore/Scripts/"
local hud = "mods/MJOLNIRHud/Scripts/"
local Controls = dofile(core .. "Controls.lua")
local Keyboard = dofile(core .. "PadKeyboard.lua")
local input = Controls.new()
local function sample(t, pad, keys, slot)
    assert(input:step(t, pad, keys or 0, slot or 0))
end
sample(0, 4097)
assert(not input:pressed("a") and not input.move, "ignore held buttons on entry")
sample(1, 4097)
assert(not input.move, "a deflected stick on entry cannot repeat")
sample(1.1, 0)
sample(1.2, 4097)
assert(input.move == "up" and input:pressed("a"))
sample(1.35, 4097)
assert(not input.move and not input:pressed("a"))
sample(1.57, 4097)
assert(input.move == "up" and not input:pressed("a"))
sample(1.6, 0, 0, -1)
assert(input.changed and not input:isPad())
sample(1.7, 8192, 0, 2)
assert(not input:pressed("b"), "no back on reconnect or slot change")
assert(not input:step(1.8, nil))
sample(1.9, 4096, 0, 2)
assert(not input:pressed("a"), "no click after Alt+Tab")
sample(2, 0)
sample(2.1, 0, 4096)
assert(input:pressed("a") and not input:padPressed("a"), "keyboard works without an XInput press")
sample(2.2, 4096, 0)
assert(not input:pressed("a"), "changing input source while held is not a second click")

-- Unreal's console on top: no mod acts on a key typed there, a mod can still
-- let go of the keyboard, and Enter held as it closes presses nothing.
do
    local index, vars, console = { Typing = 11, Open = 12 }, {}, {}
    local engine = { IsValid = function() return true end, GameViewport = { ViewportConsole = console } }
    local old = { FindFirstOf, FName, ModRef }
    FindFirstOf = function() return engine end
    FName = function(name) return { GetComparisonIndex = function() return index[name] end } end
    ModRef = { SetSharedVariable = function(_, k, v) vars[k] = v end,
        GetSharedVariable = function(_, k) return vars[k] end }
    local C = dofile(core .. "Controls.lua")
    assert(not C.console() and C.owner() == nil, "no declared state is a closed console")
    for _, closed in ipairs({ 0, 99 }) do
        console.MJConsoleState = closed
        assert(not C.console(), "only the two open states count")
    end
    local pad = C.new(function() return 0, 4096, 0 end)
    assert(C.capture("lobby", true) and C.owner() == "lobby")
    console.MJConsoleState = 12
    assert(C.console() and C.owner() == "lobby", "a typed command sees only the mods' own tools")
    assert(not C.capture("chat", true), "the console does not free another mod's keyboard")
    assert(C.capture("lobby", false) and vars["MJOLNIR.controls.owner"] == "", "a mod can let go meanwhile")
    console.MJConsoleState = 11
    assert(not pad:poll(1) and not pad:gameplay(1.1, nil, {}) and not pad:down("a"), "Enter belongs to the console")
    console.MJConsoleState = 0
    assert(pad:poll(1.2) and not pad:pressed("a"), "the Enter that closed it presses nothing")
    assert(C.owner() == nil)
    FindFirstOf, FName, ModRef = table.unpack(old, 1, 3)
end

local keyboard = Keyboard.new()
local now = 3
local function edit(button, value, limit)
    now = now + .2
    sample(now, 0)
    sample(now + .1, button)
    return keyboard:edit(input, value or "", limit or 160)
end
assert(edit(4096) == "q")
edit(4)
assert(keyboard:letter() == "p", "wrap to end")
edit(2)
assert(edit(4096) == "/", "controller can enter slash commands")
edit(8)
edit(64)
assert(edit(4096) == "A")
assert(edit(4096, "test", 4) == nil)
assert(edit(32768, "hi") == "hi ")
assert(edit(16384, "hi猫") == "hi")
assert(select(2, edit(8192)) == "cancel")
assert(select(2, edit(512)) == "done")
assert(select(2, edit(256)) == "complete")
edit(2)
edit(2)
edit(2)
assert(keyboard:letter() == "Á" and keyboard:letter(6, 7) == "Ñ")
assert(edit(4096, "x", 2) == nil, "a two-byte letter must fit in the remaining space")
assert(edit(4096, "x", 3) == "xÁ")
edit(64)
assert(keyboard:letter(6, 7) == "ñ" and keyboard:letter(6, 8) == "¿")
assert(edit(16384, "Niño") == "Niñ" and edit(16384, "Niñ") == "Ni")

local held, sent, registrations, notes, shared = {}, {}, {}, {}, {}
local paused, hidden, two, pad, raw, route, saved = false, false, false, true, 0, nil, nil
local function noop() end
local function identity(s) return s end
local function valid() return true end
local pc = {
    GetAddress = function() return 12 end, IsValid = valid,
    IsInputKeyDown = function(_, k) return held[k.KeyName] end,
    ServerExecRPC = function(_, s) sent[#sent + 1] = s end,
}
local focused
local function widget()
    local obj = {
        IsValid = valid, GetAddress = function(self) return self end,
        Font = {}, value = "", SetVisibility = function(self, v) self.visibility = v end,
        SetText = function(self, s) self.value = s end,
        GetText = function(self) return { ToString = function() return self.value end } end,
        HasKeyboardFocus = function(self) return self == focused end, IsPressed = function() return false end,
        SetFocus = function(self) focused = self end,
        SetColorAndOpacity = noop, SetBrushColor = noop, SetKeyboardFocus = noop, SetFont = noop,
        SetJustification = noop, SetVerticalAlignment = noop, SetPadding = noop, SetContent = noop,
        SetRenderOpacity = noop, SetNavigationRuleBase = noop,
        AddChildToCanvas = function() return { SetPosition = noop, SetSize = noop, SetZOrder = noop } end,
    }
    return obj
end
local w = setmetatable(widget(), { __index = function(self, k) self[k] = widget() return self[k] end })
local lib = {
    IsValid = valid, GetLocalPlayerSubSystemFromPlayerController = function()
        return { IsValid = valid, GetCurrentInputType = function() return pad and 1 or 0 end }
    end,
    SetInputMode_UIOnlyEx = function(_, _, w) paused = true; focused = w end,
    SetInputMode_GameOnly = function() paused = false end,
}
local env = setmetatable({
    ModRef = { SetSharedVariable = function(_, key, value) shared[key] = value end,
        GetSharedVariable = function(_, key) return shared[key] end },
    Key = { T = 1, Y = 2, TAB = 3, RETURN = 4, ESCAPE = 5, HOME = 6 },
    FName = identity, FText = identity, StaticFindObject = function() return lib end,
    StaticConstructObject = widget, RegisterHook = noop,
    RegisterKeyBind = function(key, _, fn) registrations[key] = fn end,
    ExecuteInGameThread = function(fn) fn() end,
    io = { open = function(path, mode)
        assert(path:find("chat_rules.txt", 1, true))
        if mode == "wb" then return { write = function(_, value) saved = value end, close = noop } end
    end },
    package = { loadlib = function(_, name)
        if name == "mjolnir_ui_input" then
            return function(r) route = r; return raw, 0, 0 end
        end
    end },
}, { __index = _G })
env._G = env
function env.dofile(path)
    return assert(loadfile(path:gsub("\\", "/"), "t", env))()
end
do
    local grid = env.dofile(core .. "PadKeyboard.lua").new(env.dofile(core .. "Controls.lua").focusAnchor)
    local other = widget()
    other.Root = widget()
    grid:show(w, false)
    local original = grid.panel
    assert(focused == original.anchor and #original.cells == 60)
    assert(original.cells[57].label.value == "ñ")
    grid:show(other, false)
    assert(original.frame.visibility == 1 and original.anchor.visibility == 1 and grid.panel ~= original)
    other.IsValid = function() return false end
    grid:show(w, false)
    assert(grid.panel == original and not grid.panels[other], "reuse live grids and drop destroyed screens")
    grid:hide()
end
local chat = env.dofile(hud .. "chat.lua")
chat.init({
    dir = "mods\\MJOLNIRHud", createWidget = function() return w end, font = noop,
    now = function() return now end, pc = function() return pc end, match = valid,
    isHost = function() return false end, teams = valid, teamColor = noop,
    split = function() return two end, hidden = function() return hidden end, players = function() return {} end,
    playerText = { display = identity }, log = function(s) notes[#notes + 1] = s end,
    console = function(cmd) notes[#notes + 1] = cmd end,
})
assert(chat.controls, table.concat(notes, "\n"))
local match = { mode = { teams = true }, variant = "warfare" }
local map = { zoom = 1 }
function map.toggle() map.open = not map.open end
function map.cycleZoom() map.zoom = map.zoom * 2 end
function map.close() map.open = false end
local function tick(button)
    now = now + .05
    raw = button or 0
    chat.controls.frame(now, pc, match, map)
    chat.frame(now)
end
tick()
held.Gamepad_Special_Left = true
tick()
assert(not chat.controls.used and not paused, "View alone is standings")
held.Gamepad_DPad_Up = true
tick()
tick()
assert(map.open and chat.controls.used, "held shortcut toggles once")
held.Gamepad_DPad_Up = nil
tick()
match.over = {}
tick()
assert(chat.controls.used, "still held as the match ends")
held.Gamepad_Special_Left = nil
tick()
held.Gamepad_Special_Left = true
tick()
assert(not chat.controls.used, "View is the scoreboard again on the podium")
held.Gamepad_DPad_Up = true
tick()
assert(map.open and not chat.controls.used, "and the shortcuts are over")
held.Gamepad_DPad_Up, match.over = nil, nil
tick()
held.Gamepad_DPad_Down = true
tick()
assert(map.zoom == 2)
held.Gamepad_DPad_Down = nil
tick()
held.Gamepad_DPad_Left = true
tick()
assert(paused and not map.open and chat.inputActive() and w.ChatRules.visibility == 0)
assert(shared["MJOLNIR.controls.owner"] == "chat")
focused = nil
registrations[4]()
assert(not saved and paused and focused == w.ChatRulesDecline, "unfocused Enter restores focus without agreeing")
focused = nil
tick(4096)
tick()
assert(not saved and paused and focused == w.ChatRulesDecline, "unfocused A only restores focus")
tick(8192)
assert(not paused and not saved and not chat.inputActive(), "B declines without agreement")
held.Gamepad_DPad_Left = nil
tick()
held.Gamepad_DPad_Right = true
tick()
tick(4096)
assert(not saved, "no agreement until release")
tick(4096 + 8)
tick()
assert(not saved and paused, "moving focus during A cancels the press")
tick(4096)
tick()
assert(not saved and not paused, "Not Now is reachable with A")
held.Gamepad_DPad_Right = nil
tick()
held.Gamepad_DPad_Right = true
tick()
tick(4096)
tick()
assert(saved == "1" and paused and w.ChatChannel.value == "TEAM")
held = {}
tick(4096)
assert(w.ChatInput.value == "", "held A does not type through the rules")
tick()
tick(4096)
tick(4096)
assert(w.ChatInput.value == "q" and route == 0, table.concat(notes, "\n"))
pad = false
for _ = 1, 6 do tick() end
assert(w.ChatHint.value:find("ENTER"), "keyboard hint refreshes after switching devices")
pad = true
for _ = 1, 6 do tick() end
assert(w.ChatHint.value:find("D-PAD"), "pad hint follows the active device")
tick()
tick(512)
assert(#sent == 1 and sent[1] == chat.encodeSay("team", "q") and not paused)
tick()
held.Gamepad_Special_Left, held.Gamepad_DPad_Down = true, true
tick()
assert(not chat.controls.hint(match):find("MIXER") and notes[#notes] ~= "mjolnir_sounds" and not chat.controls.used)
shared["MJOLNIR.controls.mixer"] = "1"
assert(chat.controls.hint(match):find("MIXER"))
held.Gamepad_DPad_Down = false
tick()
held.Gamepad_DPad_Down = true
tick()
assert(notes[#notes] == "mjolnir_sounds")
held = {}
pad = false
tick()
registrations[1]()
tick()
assert(paused and w.ChatChannel.value == "ALL")
w.ChatInput.value = "hello"
registrations[4]()
assert(not paused and #sent == 2 and sent[2] == chat.encodeSay("all", "hello"))
hidden = true
registrations[2]()
assert(not paused, "hidden HUD cannot strand keyboard focus")
hidden = false
lib.bUseSplitscreen, lib.bOffsetPlayerGamepadIds = true, true
match.second, two = {}, true
held.Gamepad_Special_Left, held.Gamepad_DPad_Up = true, true
tick()
assert(not map.open, "the guest cannot open P1's map")
registrations[6]()
tick()
assert(route == 2, "keyboard player keeps the pad out of their chat")
chat.finish()
assert(not paused and not chat.inputActive())
print("controls: held edges, repeat, reconnect, focus, UTF-8, tactical map, rules, team and keyboard chat, split ownership passed")
