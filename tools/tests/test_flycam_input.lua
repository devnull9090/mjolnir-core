-- FlyCam analog + real keyboard/controller camera tick. Every file is an
-- in-memory string, and the native lock and widget tree are stubbed.
local root = "mods/MJOLNIRFlyCam/Scripts/"
local Fly = dofile(root .. "fly_input.lua")
local checks = 0
local function eq(a, b, note)
    checks = checks + 1
    assert(a == b, (note or "expected") .. " " .. tostring(b) .. ", got " .. tostring(a))
end
local function near(a, b) checks = checks + 1; assert(math.abs(a - b) < .00001, a .. " vs " .. b) end
local x, y = Fly.stick(.08, -.1, .21)
near(x, 0); near(y, 0)
x, y = Fly.stick(1, -1, .2)
near(x, math.sqrt(.5)); near(y, -math.sqrt(.5))
x, y = Fly.stick(.6, 0, .2)
near(x, .5); near(y, 0)

local now, raw, keys, axes, files, shared, binds = 10, {}, {}, {}, {}, {}, {}
local menu, message, hint, command, tick, pause
local function valid(o)
    o = o or {}
    o.IsValid = function() return true end
    return o
end
local function ctx(v) return { get = function() return v end } end
local component = valid()
local camera = valid({ CameraComponent = component })
function camera:K2_SetActorLocationAndRotation(loc, rot)
    self.x, self.y, self.z, self.yaw, self.pitch = loc.X, loc.Y, loc.Z, rot.Yaw, rot.Pitch
end
local world = valid({ GetAddress = function() return 444 end, SpawnActor = function() return camera end })
function camera:GetWorld() return world end
local pawn = valid({ K2_GetActorLocation = function() return { X = 111, Y = 222, Z = 50 } end })
function pawn:GetAttachedActors() end
function pawn:K2_GetComponentsByClass() return {} end
local cm = valid({
    GetCameraLocation = function() return { X = 0, Y = 0, Z = 0 } end,
    GetCameraRotation = function() return { Yaw = 0, Pitch = 0 } end,
    GetFOVAngle = function() return 90 end,
})
local pc = valid({ Pawn = pawn, MyHUD = valid({ bShowHUD = true }), PlayerCameraManager = cm })
function pc:GetAddress() return 99 end
function pc:IsLocalController() return true end
function pc:GetWorld() return world end
function pc:SetViewTargetWithBlend(o) self.target = o end
function pc:IsInputKeyDown(f)
    local pad = f.KeyName:match("^Gamepad_(.+)$")
    return (pad and raw[pad] or keys[f.KeyName]) == true
end
function pc:GetInputAnalogKeyState(f) return axes[f.KeyName:sub(9)] or 0 end
function pc:GetInputMouseDelta(dx, dy) dx.DeltaX = axes.dx; dy.DeltaY = axes.dy end
local players = { { PlayerController = pc } }
local engine = valid({ GameViewport = { GameInstance = { LocalPlayers = players } } })
local panel = {}
function panel:hideCard() menu = nil end
function panel:hideToast() message = nil end
function panel:showToast(_, m, h) message, hint = m, h end
function panel:showCard(_, m) menu = m end
function panel:tick() end
local logs, queued = {}, {}
local env
env = setmetatable({
    print = function(line) logs[#logs + 1] = line end,
    FindFirstOf = function(name) if name == "GameEngine" then return engine end end,
    StaticFindObject = function() return valid() end,
    FindAllOf = function() return {} end,
    RegisterKeyBind = function(key, _, fn) binds[key] = fn end,
    Key = setmetatable({}, { __index = function(_, k) return k end }),
    FName = function(n) return n end,
    RegisterHook = function(path, fn)
        if path:match("ReceiveTick$") then tick = fn end
        if path:match("SetUIActive$") then pause = fn end
        return 1
    end,
    RegisterConsoleCommandHandler = function(_, fn) command = fn end,
    ExecuteInGameThreadWithDelay = function(_, fn) fn() end,
    ExecuteInGameThread = function(fn) queued[#queued + 1] = fn end,
    ModRef = {
        SetSharedVariable = function(_, k, value) shared[k] = value end,
        GetSharedVariable = function(_, k) return shared[k] end,
    },
    os = {
        getenv = function() return "MOCK" end, clock = function() return now end,
        remove = function(name) files[name] = nil end,
        rename = function(src, dst) files[dst], files[src] = files[src], nil; return true end,
    },
    io = { open = function(path, mode)
        if path:match("%.dll$") then return nil end
        assert(path:match("^MOCK"))
        if mode == "rb" and not files[path] then return nil end
        local stream = {}
        function stream:close() return true end
        function stream:read() return files[path] end
        function stream:write(s) files[path] = s; return true end
        return stream
    end },
    package = {},
    dofile = function(path)
        if path:match("panel%.lua$") then return { new = function() return panel end } end
        return assert(loadfile(path:gsub("\\", "/"), "t", env))()
    end,
}, { __index = _G })
env._G = env
env.dofile(root .. "main.lua")
local function frame(dt)
    now = now + (dt or .05)
    tick(ctx(pc), ctx(dt or .05))
end
local function tap(button)
    raw[button] = true
    frame()
    raw[button] = false
    frame()
end
-- UE4SS calls a key bind on its own thread. A camera made there is never
-- collected and keeps its level loaded, so the bind may only queue.
local function press(key)
    local before, n = pc.target, #queued
    binds[key]()
    eq(pc.target, before, key .. " acts on the key bind's own thread")
    eq(#queued, n + 1, key .. " was not handed to the game thread")
    while queued[1] do table.remove(queued, 1)() end
end
local function hold()
    frame(.1)
    raw.Special_Left, raw.RightThumbstick = true, true
    frame(.1); frame(.3); frame(.3)
    raw = {}
    frame(.1)
end
local owner = "MJOLNIR.controls.owner"
eq(shared["MJOLNIR.controls.flycam"], "1")
command(nil, { "map", "LAB" })
players[2] = {}
hold()
eq(pc.target, nil, "no activation on a paired machine")
press("F8")
eq(pc.target, nil, "F8 cannot block the second player's input")
command(nil, { "on" })
eq(pc.target, nil, "same restriction on a console start")
players[2] = nil
shared[owner] = "chat"
hold(); press("F8")
eq(pc.target, nil)
shared[owner] = ""
hold()
eq(pc.target, camera, table.concat(logs))
eq(shared[owner], "flycam")
eq(pc.MyHUD.bShowHUD, false)
axes = { LeftX = .1, RightX = .16, LeftTriggerAxis = .06 }
frame()
near(camera.x, 0); near(camera.y, 0); near(camera.z, 0); near(camera.yaw, 0)
axes = { LeftY = 1, RightTriggerAxis = .7, RightX = 1 }
for _ = 1, 30 do frame(1/60) end
near(camera.yaw, 90)
assert(camera.z > 0 and camera.x > 0 and camera.y > 0)
axes = { RightX = -1 }
for _ = 1, 15 do frame(1/30) end
near(camera.yaw, 0)
axes = {}
tap("FaceButton_Bottom")
assert(component.FieldOfView < 90)
tap("RightThumbstick")
near(component.FieldOfView, 90)
tap("LeftThumbstick")
near(camera.x, 111); near(camera.y, 222); near(camera.z, 200)
tap("Special_Left")
eq(menu.selected, 1)
tap("DPad_Up")
eq(menu.selected, 99)
tap("DPad_Down")
tap("DPad_Right")
eq(menu.selected, 11)
tap("FaceButton_Left")
eq(menu.shots[1].n, 11)
eq(hint, "LB to undo")
local original = menu.shots[1].x
axes = { LeftY = 1 }; frame(.2); axes = {}
raw.FaceButton_Left = true
frame(); frame(); frame()
assert(message:match("Replace"))
near(menu.shots[1].x, original)
raw.FaceButton_Left = false; frame()
tap("FaceButton_Left")
assert(menu.shots[1].x > original)
tap("LeftShoulder"); near(menu.shots[1].x, original)
tap("RightShoulder"); assert(menu.shots[1].x > original)
tap("FaceButton_Bottom")
near(camera.x, menu.shots[1].x)
tap("FaceButton_Right")
eq(menu, nil); eq(pc.target, camera)
tap("FaceButton_Top")
eq(pc.MyHUD.bShowHUD, true)
pause(nil, ctx(true))
local before = camera.yaw
axes = { RightX = 1 }
tap("FaceButton_Right"); press("F8")
eq(pc.target, camera); near(camera.yaw, before)
pause(nil, ctx(false))
axes = { dx = 5 }
frame()
near(camera.yaw, before + 10)
axes = {}; keys.W = true; frame()
assert(camera.x > original)
keys.W = false
tap("FaceButton_Right")
eq(pc.target, pawn); eq(shared[owner], "")
press("F8"); eq(pc.target, camera)
press("F8"); eq(pc.target, pawn)
shared["MJOLNIR.controls.cutscene"] = "1"
command(nil, { "on" })
axes = { RightX = 1 }
tap("FaceButton_Right"); press("F8")
eq(pc.target, camera, "Signal retains camera through manual input")
near(camera.yaw, 0)
command(nil, { "off" })
eq(pc.target, pawn)
for _, line in ipairs(logs) do assert(not line:find("tick errors") and not line:find("Controller input unavailable"), line) end
print("FlyCam input: " .. checks .. " checks passed")
