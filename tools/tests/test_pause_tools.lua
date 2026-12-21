local C = dofile("mods/MJOLNIRCore/Scripts/Controls.lua")
local Tools = dofile("mods/MJOLNIRLobby/Scripts/pause_tools.lua")
local shared, queued, ran, pause, pushed = {}, {}, {}
local world = {}
local pc = { GetWorld = function() return world end }
local paired, private = false, true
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
    for _, a in ipairs(Tools.actions(C, paired, private)) do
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

local menu = { active = true, owner = pc }
function menu:GetOwningPlayer() return self.owner end
function menu:GetOuter() return self end
function menu:IsActivated() return self.active end
function menu:DeactivateWidget() self.active = false; pause(false) end
local host, restart, quit = {}, {}, {}
local container = { host, restart, quit }
function container:GetChildrenCount() return #self end
function container:GetChildAt(index) return self[index + 1] end
function container:ReplaceButtonContainerChildAt(i, w) self[i + 1] = w end
menu.PauseButtonContainer, menu.RestartMissionButton = container, restart
local ui = {
    valid = function(w) return w ~= nil end, addressOf = function(w) return w end,
    label = function(button, text) button.widget.text = text end,
    playerController = function() return pc end,
    split = { active = function() return paired end },
    button = function(_, _, fn)
        return { widget = { onClick = fn, SetVisibility = function(self, value) self.visible = value end } }
    end,
    push = function(spec) pushed = spec; menu.active = false; return spec end,
    pop = function(rec) eq(rec, pushed); menu.active = true end,
}
local tools = Tools.new(ui, C, {
    match = function() return true end, privateSolo = function() return private end,
    run = function(controller, cmd)
        eq(menu.active, false)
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
eq(#ran, 1)
eq(ran[1], "mjolnir_sounds")
open()
pushed.buttons[1].onClick()
world = {}
finish()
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
print("Pause tools: " .. checks .. " checks passed")
