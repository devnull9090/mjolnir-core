-- The podium's stage (mods/MJOLNIRHud/Scripts/podium_stage.lua) on a made-up
-- engine: what it builds, that the match gets everything back as it was, and
-- that nothing of a map is touched once the map is gone. Run from the
-- repository root.
local checks = 0
local function eq(got, want, label)
    checks = checks + 1
    if got ~= want then error((label or "value") .. ": " .. tostring(got) .. " ~= " .. tostring(want), 2) end
end

--------------------------------------------------------------------------------
-- The engine
--------------------------------------------------------------------------------

_G.FName = function(s) return s end
_G.EObjectFlags, _G.EInternalObjectFlags = { RF_Transient = 1 }, { RootSet = 2 }

local addresses = 0
--- An object, and what destroys it. One that is gone answers IsValid and
--- nothing else, and a field nobody gave it is an error.
local function make(name, data)
    addresses = addresses + 16
    local at, alive = addresses, true
    function data:IsValid() return alive end
    function data:GetAddress() return at end
    function data:GetFName() return { ToString = function() return name end } end
    local o = setmetatable({}, {
        __index = function(_, k)
            if not alive and k ~= "IsValid" then error(name .. " is gone (" .. k .. ")", 2) end
            if data[k] == nil then error(name .. " has no " .. tostring(k), 2) end
            return data[k]
        end,
        __newindex = function(_, k, v)
            if not alive then error(name .. " is gone (" .. k .. ")", 2) end
            data[k] = v
        end,
    })
    return o, function() alive = false end
end
local function ignore() end
--- An element of a list the engine fills.
local function param(o) return { get = function() return o end } end

local classes, objects, disk
local cvars, commands
local screen        -- { players on it, whether it is kept in one piece }
local world         -- the map there is: { o, pc, actors, widgets, spawned, close }

local function class(path)
    if not classes[path] then classes[path] = make(path:match("[^.]+$"), {}) end
    return classes[path]
end

local function component(name, data)
    data = data or {}
    data.visible, data.mobility, data.channel, data.set = true, 0, "map", {}
    function data:IsVisible() return data.visible end
    function data:SetVisibility(on) data.visible = on end
    function data:SetMobility(m) data.mobility = m end
    function data:SetLightingChannels(a, b, c) data.channel = a and "map" or b and c and "both" or b and "figures" or c and "deck" end
    for _, setter in ipairs({ "SetIntensity", "SetOuterConeAngle", "SetInnerConeAngle", "SetAttenuationRadius", "SetSourceRadius",
        "SetSoftSourceRadius", "SetSpecularScale", "SetCastShadows", "SetLightColor", "SetCollisionEnabled", "SetCastShadow" }) do
        data[setter] = function(_, v) data.set[setter] = v end
    end
    return (make(name, data))
end

local PARTS = {
    StaticMeshActor = function()
        local data, tints = {}, {}
        function data:SetStaticMesh(m) data.StaticMesh = m end
        function data:GetMaterial() return "its material" end
        function data:CreateDynamicMaterialInstance()
            return { SetVectorParameterValue = function(_, name, v) tints[name] = v end }
        end
        data.tints = tints
        return { StaticMeshComponent = component("mesh", data) }
    end,
    SpotLight = function() return { LightComponent = component("lamp") } end,
    CameraActor = function()
        return { CameraComponent = component("lens", { PostProcessSettings = {}, PostProcessBlendWeight = 0, bConstrainAspectRatio = true,
            AspectRatio = 16 / 9, FieldOfView = 90 }), RootComponent = component("root") }
    end,
    BP_CINE_SpartansBipedActor_C = function()
        local data = { played = false }
        function data:GetSkeletalMeshAsset() return class("/x.SK_Spartans") end
        function data:PlayAnimation(clip, loops) data.played, data.loops, data.from = clip, loops, 0 end
        function data:SetPosition(from) data.from = from end
        local lamps = component("lamps")
        local bare = component("bare", { GetSkeletalMeshAsset = function() end, PlayAnimation = function() error("a clip on nothing") end })
        return { HelmetLightsParent = lamps, body = component("body", data), bare = bare }
    end,
}

--- A map with a sun, a sky and two color gradings, one of them off, and the
--- game's HUD over it.
local function newWorld(viewport)
    local w = { actors = {}, widgets = {}, spawned = {}, kills = {}, viewport = viewport or { X = 2560, Y = 1440 } }
    local function add(name, data)
        local o, kill = make(name, data)
        w.kills[#w.kills + 1] = kill
        return o, kill
    end
    local world_ = {}
    function world_:SpawnActor(c, at)
        local kind = c:GetFName():ToString()
        if w.refuse == kind then return nil end
        local data = PARTS[kind]()
        data.at = at
        function data:K2_SetActorLocationAndRotation(to, turn) data.at, data.turn = to, turn end
        function data:K2_GetActorLocation() return data.at end
        data.scale, data.streamed, data.unseen = { X = 1, Y = 1, Z = 1 }, false, false
        function data:SetActorScale3D(scale) data.scale = scale end
        function data:PrestreamTextures() data.streamed = true end
        function data:SetActorHiddenInGame(on) data.unseen = on end
        function data:K2_GetComponentsByClass() return { param(data.bare), param(data.body) } end
        local o, kill = add(kind, data)
        function data:K2_DestroyActor() kill() for i, a in ipairs(w.spawned) do if a == o then table.remove(w.spawned, i) break end end end
        w.spawned[#w.spawned + 1] = o
        return o
    end
    w.o = add("World", world_)

    local function place(kind, field)
        local c = component(field)
        w.actors[#w.actors + 1] = { kind = kind, o = add(kind, { [field] = c }) }
        return c
    end
    w.sun, w.sky = place("DirectionalLight", "LightComponent"), place("SkyLight", "LightComponent")
    w.night = place("DirectionalLight", "LightComponent")
    w.air = { place("SkyAtmosphere", "SkyAtmosphereComponent"), place("ExponentialHeightFog", "Component"), place("VolumetricCloud", "VolumetricCloudComponent") }
    w.night:SetVisibility(false)
    w.grading, w.unused = add("grading", { bEnabled = true }), add("unused", { bEnabled = false })
    w.actors[#w.actors + 1] = { kind = "PostProcessVolume", o = w.grading }
    w.actors[#w.actors + 1] = { kind = "PostProcessVolume", o = w.unused }

    function w.widget(name, visibility)
        local data = { visibility = visibility }
        function data:GetVisibility() return data.visibility end
        function data:SetVisibility(v) data.visibility = v end
        function data:GetClass() return class("/x." .. name) end
        local o = add(name, data)
        w.widgets[#w.widgets + 1] = o
        return o
    end
    w.hud, w.fade, w.board = w.widget("WBP_HUD_Main_C", 4), w.widget("WBP_FadeOverlay_C", 3), w.widget("WBP_MJOLNIRScoreboard_C", 3)
    w.hint = w.widget("WBP_TooltipWidgetDefault_C", 4)

    function w.controller(name)
        local data = { bShowMouseCursor = false }
        local manager = { fading = true, cuts = 0 }
        function manager:StopCameraFade() manager.fading, manager.dark = false, 0 end
        function manager:SetManualCameraFade(dark, color, sound)
            eq(color.R + color.G + color.B, 0, "to black"); eq(color.A, 1); eq(sound, false)
            manager.fading, manager.dark, manager.seconds = true, dark, nil
        end
        function manager:StartCameraFade(from, to, seconds, color, sound, hold)
            eq(from, to); eq(from, manager.dark, "already as dark"); eq(color.A, 1); eq(sound, false); eq(hold, false, "it ends by itself")
            manager.seconds = seconds
        end
        function manager:SetGameCameraCutThisFrame() manager.cuts = manager.cuts + 1 end
        data.Pawn = add(name .. "'s Spartan", {})
        data.MyHUD = add(name .. "'s HUD", { bShowHUD = true })
        local gone
        data.PlayerCameraManager, gone = add(name .. "'s camera", manager)
        --- Another camera in place of this one, or none.
        function data.recamera(o) gone() data.PlayerCameraManager = o or data.PlayerCameraManager end
        data.PrimaryActorTick = { TickGroup = 1 }
        data.target = data.Pawn
        function data:SetTickGroup(g) data.PrimaryActorTick.TickGroup = g end
        function data:SetViewTargetWithBlend(o) assert(o:IsValid(), "nothing to look from") data.target = o end
        function data:GetViewTarget() return data.target end
        function data:GetWorld() return w.o end
        return (add(name, data))
    end
    w.pc = w.controller("player")
    --- The map goes, and all of it with it.
    function w.close() for _, kill in ipairs(w.kills) do kill() end end
    return w
end

local libraries = {}
local function library(path, data) libraries[path] = data end
library("/Script/Engine.Default__KismetSystemLibrary", {
    MakeSoftObjectPath = function(_, p) return p end, Conv_SoftObjPathToSoftObjRef = function(_, p) return p end,
    MakeSoftClassPath = function(_, p) return p end, Conv_SoftClassPathToSoftClassRef = function(_, p) return p end,
    Conv_SoftObjectReferenceToObject = function(_, p) return objects[p] end,
    LoadAsset_Blocking = function(_, p) return disk(p) and class(p) or nil end,
    LoadClassAsset_Blocking = function(_, p) return disk(p) and class(p) or nil end,
    GetConsoleVariableIntValue = function(_, name) return cvars[name] or 0 end,
    ExecuteConsoleCommand = function(_, w, line, pc)
        assert(w:IsValid() and pc:IsValid(), "a command needs a world")
        commands[#commands + 1] = line
        local name, value = line:match("^(%S+) (%-?%d+)$")
        cvars[name] = tonumber(value)
    end,
    MoveComponentTo = function(_, root, to, turn) assert(root:IsValid()) world.moved = { to = to, turn = turn } end,
})
library("/Script/Engine.Default__KismetMathLibrary", { FindLookAtRotation = function() return { Pitch = -10, Yaw = 180, Roll = 0 } end })
library("/Script/Engine.Default__GameplayStatics", {
    GetAllActorsOfClass = function(_, w, c, out)
        assert(w == world.o, "another map's actors")
        for _, a in ipairs(world.actors) do if a.kind == c:GetFName():ToString() then out[#out + 1] = param(a.o) end end
    end,
    GetNumLocalPlayerControllers = function(_, o) assert(o:IsValid()) return screen.players end,
    IsSplitscreenForceDisabled = function(_, o) assert(o:IsValid()) return screen.whole end,
    SetForceDisableSplitscreen = function(_, o, whole) assert(o:IsValid()) screen.whole, screen.asked = whole, screen.asked + 1 end,
})
library("/Script/UMG.Default__WidgetBlueprintLibrary", {
    GetAllWidgetsOfClass = function(_, w, out)
        assert(w == world.o, "another map's widgets")
        for _, o in ipairs(world.widgets) do out[#out + 1] = param(o) end
    end,
})
library("/Script/UMG.Default__WidgetLayoutLibrary", { GetViewportSize = function() return world.viewport end })

function _G.StaticFindObject(path)
    assert(not path:find("^/Engine/Transient%."), "20 ms to find that there is none")
    if libraries[path] then
        classes[path] = classes[path] or make(path, libraries[path])
        return classes[path]
    end
    return class(path)
end
local searched, constructed = 0, 0
local transient = make("Transient", { GetFullName = function() return "Package /Engine/Transient" end })
function _G.FindFirstOf()
    searched = searched + 1
    return { GetOuter = function() return transient end }
end
function _G.StaticConstructObject(_, outer, name, _, flags)
    eq(outer, transient)
    constructed = constructed + 1
    local data = { AnimationData = {}, HasAnyInternalFlags = function(_, f) return f == flags end }
    function data:SetStaticMesh(m) data.held = m end
    local o = make(name, data)
    objects["/Engine/Transient." .. name] = o
    return o
end

--- A new session: the script loaded again, with nothing found yet. `lacks`
--- names something the runtime pack does not have.
local logged
local function session(lacks)
    classes, objects, cvars, commands, logged = {}, {}, { ["Meteorite.ViewportHold.Enabled"] = 2 }, {}, {}
    screen = { players = 1, whole = false, asked = 0 }
    disk = function(path)
        local clip = path:match("^/Game/Characters/Marine/Animations/([^.]+)")
        if clip and clip ~= "A_patrol_unarmed_idle" and clip ~= "A_combat_unarmed_idle" then return false end
        return not (lacks and path:find(lacks, 1, true))
    end
    world = newWorld()
    return dofile("mods/MJOLNIRHud/Scripts/podium_stage.lua")
end

--- What dresses a figure: done after `looks` more steps, on the stage's clock.
local dressed, softened
local function wardrobe(looks)
    dressed, softened = {}, {}
    return {
        softener = function() return function(c) softened[c] = true end end,
        new = function(engine, actor, opts)
            local w = { painted = 0, left = looks, actor = actor }
            local function look()
                w.left = w.left - 1
                if w.left > 0 then engine.after(0, look) else opts.finish(actor.body) end
            end
            if looks > 0 then engine.after(0, look) end
            function w.wear(l) w.worn = l return l.key ~= "unknown part" end
            function w.color(c) w.color_ = c end
            function w.paint() w.painted = w.painted + 1 end
            function w.busy() return w.left > 0 end
            dressed[#dressed + 1] = w
            return w
        end,
    }
end

local function build(Stage, looks, tint, wait)
    local stage = Stage.new({ wardrobe = wardrobe(wait or 0), log = function(l) logged[#logged + 1] = l end })
    stage.build(world.pc, looks, tint)
    local steps, state = 0, nil
    repeat
        state = stage.step()
        steps = steps + 1
        assert(steps < 200, "it never stands")
    until state ~= "working"
    return stage, state, steps
end
local function count(kind)
    local n = 0
    for _, a in ipairs(world.spawned) do if a:GetFName():ToString() == kind then n = n + 1 end end
    return n
end
local red, blue, plain = { key = "a", paint = 7 }, { key = "b" }, { key = "c" }

--- The match as it was before there was a podium.
local function untouched(label)
    eq(#world.spawned, 0, label .. ": nothing left behind")
    eq(world.sun:IsVisible(), true, label .. ": the sun"); eq(world.sky:IsVisible(), true, label .. ": the sky")
    eq(world.night:IsVisible(), false, label .. ": what was off stays off")
    for _, c in ipairs(world.air) do eq(c:IsVisible(), true, label .. ": sky, fog and clouds") end
    eq(world.grading.bEnabled, true, label .. ": the map's grading"); eq(world.unused.bEnabled, false, label .. ": an unused one")
    eq(world.hud:GetVisibility(), 4, label .. ": the HUD"); eq(world.fade:GetVisibility(), 3, label .. ": the fade")
    eq(world.hint:GetVisibility(), 4, label .. ": the hint")
    eq(world.board:GetVisibility(), 3, label .. ": ours is not its business")
    eq(world.pc.MyHUD.bShowHUD, true, label .. ": the HUD's flag")
    eq(world.pc.PrimaryActorTick.TickGroup, 1, label .. ": when the player ticks")
    eq(world.pc:GetViewTarget(), world.pc.Pawn, label .. ": the player's own view")
    eq(cvars["Meteorite.ViewportHold.Enabled"], 2, label .. ": the game's cover at a respawn, as this player has it")
    eq(screen.whole, false, label .. ": a split screen")
end

--------------------------------------------------------------------------------
-- Built, shown, and gone again
--------------------------------------------------------------------------------

local Stage = session()
local loads = 0
while Stage.preload() do loads = loads + 1 end
eq(loads, 7, "four pieces of the set, the figure, two clips, one a call")
eq(Stage.available(), true)
eq(objects["/Engine/Transient.MJOLNIR_Podium_SM_MJPodiumDeck"].held:GetFName():ToString(), "SM_MJPodiumDeck", "kept for the session")
eq(constructed, 7); eq(searched, 1, "their package is looked for once")
Stage = dofile("mods/MJOLNIRHud/Scripts/podium_stage.lua")
while Stage.preload() do end
eq(constructed, 7, "the scripts loaded again keep them in the same place")
eq(select(2, Stage.preload()), nil, "nothing went wrong")
untouched("loading")

local tint = { R = 0, G = 0, B = 1, A = 1 }
local stage, state = build(Stage, { red, false, plain }, tint, 3)
eq(state, "ready"); eq(#logged, 0)
eq(count("StaticMeshActor"), 4); eq(count("SpotLight"), 5); eq(count("CameraActor"), 1); eq(count("BP_CINE_SpartansBipedActor_C"), 3)
eq(dressed[1].worn, red); eq(dressed[1].color_, 7); eq(dressed[2].worn, nil, "nobody knows the second one's"); eq(dressed[3].worn, plain)
eq(world.hud:GetVisibility(), 4, "the match is still on screen"); eq(world.sun:IsVisible(), true)
eq(world.pc:GetViewTarget(), world.pc.Pawn)
local lamps = {}
for _, a in ipairs(world.spawned) do
    local kind = a:GetFName():ToString()
    if kind == "StaticMeshActor" then
        local name, set = a.StaticMeshComponent.StaticMesh:GetFName():ToString(), a.StaticMeshComponent.set
        eq(a.unseen, true, "not in the map's own sky"); eq(a.streamed, true)
        eq(set.SetCollisionEnabled, 0, "nothing hits it"); eq(set.SetCastShadow, name == "SM_MJPodiumDeck", "a picture of space has no shadow")
        eq(a.StaticMeshComponent.channel, "deck", "the map's lights stay out"); eq(a.StaticMeshComponent.mobility, 2)
        eq(a.StaticMeshComponent.tints.Color, name == "SM_MJPodiumBand" and tint or nil)
        eq(a.StaticMeshComponent.tints.Figures, nil, "three stand there: the deck is as it was made")
    elseif kind == "SpotLight" then
        lamps[#lamps + 1] = a.LightComponent.channel; eq(a.LightComponent.mobility, 2)
        eq(a.LightComponent.set.SetCastShadows, a.LightComponent.channel ~= "deck", "everyone has a shadow")
    elseif kind == "BP_CINE_SpartansBipedActor_C" then
        eq(a.HelmetLightsParent:IsVisible(), false); eq(a.body.loops, true); eq(a.body.channel, "figures"); eq(softened[a.body], true, "a mirror of a visor"); eq(a.streamed, true)
        assert(a.scale.X > 1 and a.scale.X < 1.3 and a.scale.X == a.scale.Y and a.scale.X == a.scale.Z, "a little larger than life")
    end
    assert(a.at.Z >= 60000 and a.at.Z < 61000, "far above the map")
    assert(a.at.X > 15000, "and clear of the Armory's preview, over its middle")
end
eq(table.concat(lamps, " "), "figures figures both figures deck", "and none of its lights reaches the map")
local first, second, third = dressed[1].actor, dressed[2].actor, dressed[3].actor
assert(first.at.X > second.at.X and first.at.X > third.at.X, "the winner in front")
assert(first.body.played == third.body.played and first.body.from ~= third.body.from, "two with the same clip do not move as one")
assert(second.at.Y > first.at.Y + 100 and third.at.Y < first.at.Y - 100, "second on the left, third on the right")
for _, a in ipairs({ first, second, third }) do assert(math.abs(a.turn.Yaw) < 60, "facing the camera") end
for _, a in ipairs(world.spawned) do
    if a:GetFName():ToString() == "SpotLight" then
        local set = a.LightComponent.set
        eq(a.turn.Pitch, -10, "turned to what it lights"); assert(set.SetIntensity > 1000); assert(set.SetOuterConeAngle > set.SetInnerConeAngle)
        local c = set.SetLightColor
        assert(c.R > 0 and c.G > 0 and c.B > 0, "a color the engine can read")
    end
end

eq(stage.cut(), true)
for _, a in ipairs(world.spawned) do eq(a.unseen, false, "all of it is there now") end
eq(world.sun:IsVisible(), false); eq(world.sky:IsVisible(), false); eq(world.grading.bEnabled, false)
for _, c in ipairs(world.air) do eq(c:IsVisible(), false, "sky, fog and clouds") end
eq(world.hud:GetVisibility(), 1); eq(world.fade:GetVisibility(), 1); eq(world.board:GetVisibility(), 3)
eq(world.hint:GetVisibility(), 1, "the game's hint for a new player")
eq(world.pc.MyHUD.bShowHUD, false); eq(cvars["Meteorite.ViewportHold.Enabled"], 0)
eq(world.pc.PrimaryActorTick.TickGroup, 5, "after the cameras")
local camera = world.pc:GetViewTarget()
eq(camera:GetFName():ToString(), "CameraActor"); eq(world.pc.PlayerCameraManager.cuts, 1)
assert(camera.at.X > first.at.X + 300 and math.abs(camera.at.Y - first.at.Y) < 50, "in front of them")
eq(camera.turn.Yaw, 180, "looking at them"); assert(math.abs(camera.turn.Pitch) < 20)
eq(world.moved.turn.Yaw, camera.turn.Yaw, "and still at them on its way in"); eq(world.moved.turn.Pitch, camera.turn.Pitch)
local lens_ = camera.CameraComponent
eq(lens_.PostProcessBlendWeight, 1); eq(lens_.PostProcessSettings.bOverride_AutoExposureMethod, true); eq(lens_.PostProcessSettings.AutoExposureMethod, 2)
eq(lens_.bConstrainAspectRatio, false, "no bars at the sides")
for _, name in ipairs({ "AutoExposureBias", "VignetteIntensity", "MotionBlurAmount", "BloomIntensity" }) do
    eq(lens_.PostProcessSettings["bOverride_" .. name], true, name); eq(type(lens_.PostProcessSettings[name]), "number", name)
end
for _, name in ipairs({ "LocalExposureHighlightContrastScale", "LocalExposureShadowContrastScale" }) do
    eq(lens_.PostProcessSettings["bOverride_" .. name], true, name); eq(lens_.PostProcessSettings[name], 1, "light and dark stay as painted")
end
eq(dressed[1].painted, 1, "in their own color in the first picture")
eq(world.moved.to.X < camera.at.X, true, "the way in")

-- The respawn: its fade, the view, and another HUD.
stage.frame(world.pc, 0)
eq(world.pc.PlayerCameraManager.fading, false); eq(world.pc.PlayerCameraManager.cuts, 1, "no cut without a reason")
world.pc:SetViewTargetWithBlend(world.pc.Pawn)
stage.frame(world.pc, 0)
eq(world.pc:GetViewTarget(), camera, "the view comes back at once"); eq(world.pc.PlayerCameraManager.cuts, 2)
local guest = world.controller("guest")
stage.frame(guest, 0)
eq(guest.PlayerCameraManager.fading, true, "another player's picture is their own"); eq(guest:GetViewTarget(), guest.Pawn)
eq(world.pc.PlayerCameraManager.cuts, 2, "and what they look at does not cut ours")
-- Dark at the cuts, on every screen's whole width, and never for good.
for _, pc in ipairs({ world.pc, guest }) do
    stage.frame(pc, 0.4)
    eq(pc.PlayerCameraManager.dark, 0.4); eq(pc.PlayerCameraManager.seconds, 0.5, "should nobody go on with it")
end
stage.frame(world.pc, 0)
eq(world.pc.PlayerCameraManager.dark, 0)
local newer = world.widget("WBP_HUD_Main_C", 0)
world.fade:SetVisibility(3)
world.pc.MyHUD.bShowHUD = true
for _ = 1, 5 do stage.hold() end
eq(newer:GetVisibility(), 1, "a HUD that came with the respawn"); eq(world.fade:GetVisibility(), 1); eq(world.pc.MyHUD.bShowHUD, false)
local painted = dressed[1].painted
for _ = 1, 60 do stage.hold() end
eq(dressed[1].painted < painted + 13, true, "the materials are looked after at first")
eq(dressed[1].painted > painted, true, "they are looked after at all")

stage.frame(world.pc, 0.7)
stage.restore()
untouched("after it")
eq(world.pc.PlayerCameraManager.dark, 0, "no longer dark")
eq(newer:GetVisibility(), 0, "the newer HUD as it came")
eq(#commands, 2, "the game's switch is touched twice"); eq(#logged, 0)
stage.restore()
stage.returnHud()
stage.hold()
stage.frame(world.pc, 0)
eq(#commands, 2, "and nothing is done twice"); eq(screen.asked, 0, "one player: the screen is whole as it is")

-- A camera's functions are looked up once, not in every frame.
Stage = session()
stage = build(Stage, { red, blue, plain }, nil)
stage.cut()
local asked = 0
do
    local meta = getmetatable(world.pc.PlayerCameraManager)
    local field = meta.__index
    meta.__index = function(o, k) if k ~= "IsValid" then asked = asked + 1 end return field(o, k) end
end
for _ = 1, 50 do stage.frame(world.pc, 0.5) end
assert(asked <= 3, asked .. " look-ups in 50 frames")
stage.restore()
untouched("after 50 frames")
stage = build(Stage, { red }, nil)
stage.cut()
stage.frame(world.pc, 0.5)
local newer_ = world.controller("another").PlayerCameraManager
world.pc.recamera(newer_)
stage.frame(world.pc, 0.6)
eq(newer_.dark, 0.6, "a new camera is found")
guest = world.controller("guest")
guest.recamera(nil)
stage.frame(guest, 0.6)
stage.restore()
untouched("another camera")

-- Back to the match while the player is dead: there is no body to look from.
do
    local body, bury = make("a body", {})
    stage = build(Stage, { red }, nil)
    stage.cut()
    local theirs = world.pc.Pawn
    world.pc.Pawn = body
    bury()
    stage.restore()
    eq(#logged, 0, "nothing goes wrong"); eq(world.pc:GetViewTarget():IsValid(), false, "the engine finds another view then")
    world.pc.Pawn = theirs
    world.pc:SetViewTargetWithBlend(theirs)
    untouched("a dead player")
end

-- Another one in the same match loads nothing again.
disk = function(path) error("loaded again: " .. path) end
for there, shadows in ipairs({ "100", "110" }) do
    stage.restore()
    stage.build(world.pc, there == 1 and { blue } or { blue, red }, nil)
    repeat state = stage.step() until state ~= "working"
    eq(state, "ready"); eq(count("BP_CINE_SpartansBipedActor_C"), there); eq(stage.standing(), true)
    for _, a in ipairs(world.spawned) do
        if a:GetFName():ToString() == "StaticMeshActor" then
            local feet = a.StaticMeshComponent.tints.Figures
            eq(feet ~= nil, a.StaticMeshComponent.StaticMesh:GetFName():ToString() == "SM_MJPodiumDeck")
            if feet then eq(feet.R .. feet.G .. feet.B, shadows, "no shadow of feet where nobody stands") end
        end
    end
end
stage.cut()

-- The host leaves: the HUD is the next map's, the picture stays to the end.
stage.returnHud()
eq(world.hud:GetVisibility(), 4); eq(world.pc.MyHUD.bShowHUD, true); eq(cvars["Meteorite.ViewportHold.Enabled"], 2)
eq(world.pc.PrimaryActorTick.TickGroup, 1); eq(world.pc:GetViewTarget():GetFName():ToString(), "CameraActor")
world.pc:SetViewTargetWithBlend(world.pc.Pawn)
stage.frame(world.pc, 1)
eq(world.pc.PlayerCameraManager.dark, 1, "black until the map goes"); eq(world.pc:GetViewTarget(), world.pc.Pawn, "and the view is the game's again")
world.close()
stage.forget(nil)
stage.hold()
stage.frame(newWorld().pc, 0)
eq(stage.step(), "failed", "there is none"); eq(#logged, 0)

--------------------------------------------------------------------------------
-- The map goes in the middle of it
--------------------------------------------------------------------------------

world = newWorld()
disk = function() return true end
stage.build(world.pc, { red, blue, plain }, tint)
repeat state = stage.step() until state ~= "working"
stage.cut()
eq(cvars["Meteorite.ViewportHold.Enabled"], 0)
world.close()
stage.hold()
world = newWorld()
stage.forget(world.pc)
untouched("in the next map")
eq(#logged, 0)

-- With nobody playing at that moment, it is put back as soon as someone is,
-- or at the next podium's end.
stage.build(world.pc, { red }, nil)
repeat state = stage.step() until state ~= "working"
stage.cut()
world.close()
stage.forget(nil)
eq(cvars["Meteorite.ViewportHold.Enabled"], 0)
world = newWorld()
stage.forget(world.pc)
untouched("in the map after the one with nobody")
stage.build(world.pc, { red }, nil)
repeat state = stage.step() until state ~= "working"
stage.cut()
world.close()
stage.forget(nil)
world = newWorld()
stage.build(world.pc, { red }, nil)
repeat state = stage.step() until state ~= "working"
stage.cut()
stage.restore()
untouched("after the next one")

-- Two players on one screen see one picture, and then their own again.
Stage = session()
screen.players = 2
stage = build(Stage, { red, blue }, nil)
eq(screen.whole, false, "the match is still on screen")
stage.cut()
eq(screen.whole, true)
stage.returnHud()
eq(screen.whole, false)
stage.restore()
untouched("two players")
stage = build(Stage, { red, blue }, nil)
stage.cut()
world.close()
world, screen.asked = newWorld(), 0
stage.forget(world.pc)
eq(screen.asked, 0, "the next map has set its own")
screen.whole = false
untouched("two players in the next map")
-- What someone else keeps whole stays so.
screen.whole, screen.asked = true, 0
stage = build(Stage, { red, blue }, nil)
stage.cut()
stage.restore()
eq(screen.whole, true); eq(screen.asked, 0)

--------------------------------------------------------------------------------
-- What can go wrong
--------------------------------------------------------------------------------

-- A menu poll requests the figure just once, then polls without blocking.
-- No callback needs to run in a world that might since have gone away.
do
    local k = libraries["/Script/Engine.Default__KismetSystemLibrary"]
    local blocking, clock = k.LoadClassAsset_Blocking, os.clock
    local requested, calls, blocks, time = nil, 0, 0, 1
    os.clock = function() return time end
    k.LoadClassAsset_Blocking = function(lib, path)
        blocks = blocks + 1
        return blocking(lib, path)
    end
    k.Conv_SoftClassReferenceToClass = function(_, path) return classes[path] end
    k.LoadAssetClass = function(_, pc, path, delegate, info)
        calls, requested = calls + 1, path
        eq(pc, world.pc)
        eq(info.CallbackTarget, pc)
        eq(info.ExecutionFunction, "None")
        eq(next(delegate), nil)
    end
    local function waiting()
        local menu = session()
        for _ = 1, 7 do eq(menu.preload(world.pc), true) end
        eq(objects["/Engine/Transient.MJOLNIR_Podium_Figure"], nil)
        return menu
    end
    local menu = waiting()
    eq(calls, 1)
    eq(blocks, 0)
    local loaded = class(requested)
    eq(menu.preload(world.pc), true)
    eq(objects["/Engine/Transient.MJOLNIR_Podium_Figure"].ChildActorClass, loaded)
    eq(blocks, 0, "pin the streamed class directly")
    eq(calls, 1)
    menu = waiting()
    time = time + 6
    eq(menu.preload(world.pc), true)
    eq(blocks, 1, "a stalled request falls back once")
    eq(calls, 2)
    menu = waiting()
    world.close()
    world = newWorld()
    local early, result = build(menu, { red }, nil)
    eq(result, "ready", "opening before the stream finishes still works")
    eq(blocks, 2)
    early.restore()
    untouched("travel during the stream")
    k.Conv_SoftClassReferenceToClass, k.LoadAssetClass = nil, nil
    menu = session()
    for _ = 1, 5 do eq(menu.preload(world.pc), true) end
    eq(blocks, 3, "older bindings keep the existing loading path")
    k.LoadClassAsset_Blocking, os.clock = blocking, clock
end

-- An older runtime pack: known while the menu loads, or with the first stage.
Stage = session("SM_MJPodiumGlow")
while Stage.preload() do end
eq(Stage.available(), false)
Stage = session("SM_MJPodiumSpace")
stage, state = build(Stage, { red }, nil)
eq(state, "failed"); eq(Stage.available(), false); eq(#logged, 1); untouched("no set")

-- What the menu could not load is said, and the match tries again.
Stage = session()
do
    local construct = StaticConstructObject
    function _G.StaticConstructObject() return nil end
    local more, trouble = Stage.preload()
    eq(more, false); assert(trouble:find("could not keep SM_MJPodiumDeck", 1, true), trouble); eq(Stage.available(), true)
    _G.StaticConstructObject = construct
end
stage, state = build(Stage, { red }, nil)
eq(state, "ready"); eq(#logged, 0)
stage.restore()

-- An actor the engine does not give, early and late.
for _, kind in ipairs({ "StaticMeshActor", "SpotLight", "CameraActor", "BP_CINE_SpartansBipedActor_C" }) do
    Stage = session()
    world.refuse = kind
    stage, state = build(Stage, { red, blue }, nil)
    eq(state, "failed"); eq(#logged, 1); untouched("no " .. kind)
end

-- A part the model lacks costs that player's armor, not the podium.
Stage = session()
stage, state = build(Stage, { { key = "unknown part" }, blue }, nil)
eq(state, "ready"); eq(#logged, 1)

-- Given up while someone is still dressing: that ends with it.
Stage = session()
stage = Stage.new({ wardrobe = wardrobe(50), log = ignore })
stage.build(world.pc, { red }, nil)
for _ = 1, 12 do eq(stage.step(), "working") end
local left = dressed[1].left
eq(left < 50, true)
stage.restore()
untouched("given up")
stage.build(world.pc, { blue }, nil)
for _ = 1, 12 do stage.step() end
eq(dressed[1].left, left, "the first one's clock has stopped")
stage.restore()

-- Shown while someone is still dressing (podium.lua, LATEST): they go on.
Stage = session()
stage = Stage.new({ wardrobe = wardrobe(20), log = ignore })
stage.build(world.pc, { red }, nil)
eq(stage.standing(), false)
repeat stage.step() until stage.standing()
eq(dressed[1].busy(), true)
stage.cut()
for _ = 1, 20 do stage.hold() end
eq(dressed[1].busy(), false)
stage.restore()

-- The cut fails: the match is as it was.
Stage = session()
stage = build(Stage, { red }, nil)
libraries["/Script/Engine.Default__KismetSystemLibrary"].MoveComponentTo = function() error("no way in") end
eq(stage.cut(), false)
untouched("no cut")

-- The picture has the same height on every screen at least as wide as the
-- overlay's, and the same width on a narrower one.
local function lens(x, y)
    local S = session()
    world.viewport = { X = x, Y = y }
    local at = build(S, { red }, nil)
    eq(at.wide(), x / y > 2, "wider than the overlay")
    for _, a in ipairs(world.spawned) do
        if a:GetFName():ToString() == "CameraActor" then
            local wide = math.tan(math.rad(a.CameraComponent.FieldOfView) / 2)
            return wide, wide / a.CameraComponent.AspectRatio
        end
    end
end
local wide, high = lens(2560, 1440)
local wider, same = lens(3440, 1440)
eq(string.format("%.4f", same), string.format("%.4f", high)); eq(wider > wide, true)
local narrow = lens(1600, 1200)
eq(string.format("%.4f", narrow), string.format("%.4f", wide))

print("podium stage: " .. checks .. " checks passed")
