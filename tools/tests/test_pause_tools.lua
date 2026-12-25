local C = dofile("mods/MJOLNIRCore/Scripts/Controls.lua")
local Tools = dofile("mods/MJOLNIRLobby/Scripts/pause_tools.lua")
local shared, queued, ran, pause, pushed = {}, {}, {}
local world = {}
local pc = { GetWorld = function() return world end }
local paired, private, armory = false, true, nil
local checks = 0
local function eq(a, b)
    checks = checks + 1
    assert(a == b, tostring(a) .. " ~= " .. tostring(b))
end
ModRef = {
    GetSharedVariable = function(_, k) return shared[k] end,
    SetSharedVariable = function(_, k, v) shared[k] = v end,
}
function RegisterHook(_, cb) pause = function(on) cb(nil, {get = function() return on end}) end end
function ExecuteInGameThreadWithDelay(_, fn) queued[#queued + 1] = fn end
local function finish()
    local i = 0
    while #queued > 0 do
        i = i + 1
        assert(i <= 25)
        table.remove(queued, 1)()
    end
end
local function list()
    local arr = {}
    for _, a in ipairs(Tools.actions(C, paired, private, armory)) do
        arr[a.label] = a.command
        arr[#arr + 1] = a.label
    end
    return arr
end
eq(#list(), 0)
for _, name in ipairs({ "mixer", "flycam", "color", "signal" }) do C.feature(name, true) end
eq(#list(), 6)
eq(list()["PLAY SIGNAL IN AMBER"], "mjolnir_signal play amber b")
private = false
eq(list()["PLAY SIGNAL"], nil)
paired = true
eq(#list(), 2)
eq(list()["FLYCAM"], nil)
paired = false
C.capture("chat", true)
eq(#list(), 0)
eq(C.capture("flycam", true), false)
C.capture("chat", false)
C.capture("flycam", true)
eq(list()["EXIT FLYCAM"], "mjolnir_camera off")
C.feature("signalLive", true)
C.feature("cutscene", true)
eq(list()["SKIP SCENE"], "mjolnir_signal skip")
eq(list()["EXIT FLYCAM"], nil)
C.feature("cutscene", false)
eq(#list(), 1)
eq(list()["STOP SIGNAL"], "mjolnir_signal stop")
C.feature("signalLive", false)
C.capture("flycam", false)
-- The Armory is listed only while its mod is there, under the label it gave,
-- for one player, and also just after its own screen has closed.
eq(list()["ARMORY"], nil)
armory = "ARMORY"
eq(list()["ARMORY"], "mjolnir_armory open")
eq(list()[1], "ARMORY")
C.capture("armory", true)
eq(list()["ARMORY"], "mjolnir_armory open")
C.capture("armory", false)
paired = true
eq(list()["ARMORY"], nil)
paired, armory = false, nil

local menu = { active = true, owner = pc }
function menu:GetOwningPlayer() return self.owner end
function menu:GetOuter() return self end
function menu:IsActivated() return self.active end
-- Dismissing the widget alone keeps SetUIActive true: the pause background
-- stays up. Only the game's Resume action releases the player, possibly a
-- few frames later.
local resumes = 0
function menu:DeactivateWidget() self.active = false end
function menu:ResumeGame()
    eq(self.active, true)
    resumes = resumes + 1
    self:DeactivateWidget()
    pause(false)
end
local host, restart, quit = {}, {}, {}
local container = { host, restart, quit }
function container:GetChildrenCount() return #self end
function container:GetChildAt(index) return self[index + 1] end
function container:ReplaceButtonContainerChildAt(i, w) self[i + 1] = w end
menu.PauseButtonContainer, menu.RestartMissionButton = container, restart
local logs = {}
local ui = {
    valid = function(w) return w ~= nil and not w.gone end, addressOf = function(w) return w end,
    log = function(line) logs[#logs + 1] = line end,
    label = function(button, text) button.widget.text = text end,
    forgetButton = function() end,
    playerController = function() return pc end,
    split = { active = function() return paired end },
    button = function(_, _, fn)
        return { widget = { onClick = fn, SetVisibility = function(self, value) self.visible = value end } }
    end,
    push = function(spec) pushed = spec; menu.active = false; return spec end,
    pop = function(rec) eq(rec, pushed); menu.active = true end,
}
local playing = true
local tools = Tools.new(ui, C, {
    match = function() return playing end, privateSolo = function() return private end,
    armory = function() return armory end,
    run = function(controller, cmd)
        if cmd ~= "mjolnir_armory open" then eq(menu.active, false) end
        eq(controller, pc)
        ran[#ran + 1] = cmd
    end,
})
local function open()
    menu.active = true
    pause(true)
    tools.adopt(menu)
    eq(container[1], host)
    eq(container[2].text, "MJOLNIR TOOLS")
    eq(container[3], quit)
    container[2].onClick()
end
paired, menu.owner = true, {}
tools.adopt(menu)
eq(container[2], restart)
paired, menu.owner = false, pc
open()
eq(pushed.buttons[1].label, "SOUND MIXER")
pushed.buttons[1].onClick()
pushed.buttons[1].onClick()
eq(#ran, 0)
finish()
eq(resumes, 1)
eq(#ran, 1)
eq(ran[1], "mjolnir_sounds")
open()
pushed.buttons[1].onClick()
world = {}
finish()
eq(resumes, 1)
eq(#ran, 1)
open()
pushed.buttons[3].onClick()
paired = true
finish()
eq(#ran, 1)
local previous = pushed
menu.owner = {}
container[2].onClick()
eq(pushed, previous)
menu.owner = pc
open()
pushed.buttons[2].onClick()
C.capture("chat", true)
finish()
eq(#ran, 1)
-- The Armory opens over the list: nothing is popped or resumed for it, so
-- Back finds the list again, and it and the other tools still work from there.
C.capture("chat", false)
armory, paired = "ARMORY", false
open()
local pops, listed = 0, pushed
local pop = ui.pop
ui.pop = function(rec) pops = pops + 1 return pop(rec) end
eq(pushed.buttons[1].label, "ARMORY")
local beforeArmory = resumes
pushed.buttons[1].onClick()
finish()
eq(resumes, beforeArmory)
eq(#ran, 2)
eq(ran[2], "mjolnir_armory open")
eq(pops, 0)
eq(pushed, listed)
pushed.buttons[1].onClick()
eq(#ran, 3)
-- Gone from the list, or with a second player: not run.
armory = nil
pushed.buttons[1].onClick()
armory, paired = "ARMORY", true
pushed.buttons[1].onClick()
paired = false
eq(#ran, 3)
eq(pushed.buttons[2].label, "SOUND MIXER")
pushed.buttons[2].onClick()
pushed.buttons[1].onClick()
finish()
eq(pops, 1)
eq(resumes, beforeArmory + 1)
eq(#ran, 4)
eq(ran[4], "mjolnir_sounds")
-- Resume can close the menu before the input subsystem clears the gate.
open()
local resume = menu.ResumeGame
function menu:ResumeGame() self:DeactivateWidget() end
pushed.buttons[2].onClick()
table.remove(queued, 1)() -- resume
table.remove(queued, 1)() -- first launch attempt
eq(#ran, 4)
pause(false)
finish()
eq(ran[5], "mjolnir_sounds")
menu.ResumeGame = resume
-- The match ends between Resume and the tool: it never starts.
open()
pushed.buttons[2].onClick()
table.remove(queued, 1)() -- resume
local here = world
world = {}
finish()
eq(#ran, 5)
world = here
eq(#logs, 0)
-- The input never comes back: the wait ends, and the log says so.
open()
function menu:ResumeGame() self:DeactivateWidget() end
pushed.buttons[2].onClick()
finish()
eq(#ran, 5)
eq(#logs, 1)
eq(logs[1], "pause tools: gave up on mjolnir_sounds, a menu still has the input")
menu.ResumeGame = resume
-- The pause menu comes back a few frames after the list closes, or never.
local popNow = ui.pop
ui.pop = function(rec) popNow(rec) menu.active = false end
open()
pushed.buttons[2].onClick()
for _ = 1, 3 do table.remove(queued, 1)() end
eq(#ran, 5)
menu.active = true
finish()
eq(#ran, 6)
local before = resumes
open()
pushed.buttons[2].onClick()
finish()
eq(resumes, before)
eq(#ran, 6)
eq(logs[2], "pause tools: gave up on mjolnir_sounds, the pause menu did not come back")
ui.pop = popNow
-- END GAME has closed the host menu's screen. The pause menu goes too, once it
-- is back on top, whichever player's it is, and nothing is started.
local theirs = setmetatable({ owner = {} }, { __index = menu })
for _, m in ipairs({ menu, theirs }) do
    m.active, paired = true, m == theirs
    pause(true)
    tools.adopt(m)
    m.active = false
    before = resumes
    tools.resume("END GAME")
    table.remove(queued, 1)()
    eq(resumes, before)
    m.active = true
    finish()
    eq(resumes, before + 1)
    eq(m.active, false)
end
paired = false
-- Not in a world that is being left, nor for ever.
playing, menu.active, before = false, true, resumes
tools.adopt(menu)
tools.resume("END GAME")
finish()
playing, menu.active = true, false
tools.resume("END GAME")
finish()
menu.active, menu.gone = true, true
tools.resume("END GAME")
finish()
menu.gone = nil
eq(resumes, before)
-- A tool does not start from a pause menu that another one has replaced.
open()
pushed.buttons[2].onClick()
tools.adopt(setmetatable({ active = false }, { __index = menu }))
finish()
eq(resumes, before)
eq(#ran, 6)
eq(#logs, 3)
eq(logs[3], "pause tools: gave up on END GAME, the pause menu did not come back")
-- The host menu can also be opened at the console, with no pause menu yet.
Tools.new(ui, C, {}).resume("END GAME")
eq(#queued, 0)
print("Pause tools: " .. checks .. " checks passed")
