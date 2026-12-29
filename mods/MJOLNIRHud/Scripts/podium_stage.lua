-- The victory podium's stage (docs/multiplayer_postgame.md, "The podium"): a
-- deck in space, far above the map, with the match's best three on it in
-- their own armor, and the camera that looks at them. podium.lua decides who
-- stands here, what is written over it and for how long.
--
-- It is made after the match has ended, on this machine alone (nothing here
-- replicates), and goes with the map. Unreal does the moving: the figures play
-- a looping animation and the camera's slow way in is one MoveComponentTo.
-- The player's own camera is left as it is: the view goes to a camera of ours,
-- and back if the match stays. What the map would add to the picture, its sun,
-- sky, fog and color grading, is off meanwhile: all of that is made for the
-- map's exposure, thousands of times brighter than this stage, which has a
-- fixed one of its own.
local Stage = {}

local FIGURE = "/Game/Blueprints/Synchronization/Characters/Cinematics/BP_CINE_SpartansBipedActor.BP_CINE_SpartansBipedActor_C"
local SET = "/Game/MJOLNIR/UI/Podium/"
-- The Spartans have no clip of standing without a weapon but their combat
-- stance. The marines have several, and the engine plays them on a Spartan:
-- it finds the bones by their names, and those are the same.
local CLIPS = "/Game/Characters/Marine/Animations/"

-- Clear of every converted map (the nearest, Coldsnap's mountains, end 100 m
-- below) and beside the Armory's preview (MJOLNIRArmory stage.lua), which
-- stands over the middle at this height.
local AT = { X = 20000, Y = 0, Z = 60000 }
-- Everything below is in cm from where the winner stands: X toward the camera,
-- Y to the left of the picture. unreal/MJOLNIRMaterials/Scripts/
-- build_podium_stage.py makes the set for these numbers.
-- The two at the sides turn to the middle. The clips are the calm ones: in the
-- others a marine scratches a helmet that sits elsewhere on a Spartan.
local PLACES = {
    { x = 0, y = 0, yaw = 0, clip = "A_patrol_unarmed_idle", from = 0 },
    { x = -117, y = 208, yaw = -36, clip = "A_combat_unarmed_idle", from = 0.6 },
    { x = -179, y = -222, yaw = 24, clip = "A_patrol_unarmed_idle", from = 2.5 },
}
-- A tenth larger than life, to fill the picture from the plates to the title.
local SIZE = { X = 1.1, Y = 1.1, Z = 1.1 }
-- The camera is low and looks up a little. It ends its way in at `x`.
local CAMERA = { x = 640, y = 0, z = 45, pitch = 6.4, lens = 30, way = 36, seconds = 9 }
local EXPOSURE, BLOOM = 1.5, 0.35
-- Position, what it aims at, strength, half its cone, how broad it is, and
-- what it lights. The figures have a warm key from the front left, a soft fill
-- from the other side, the picture's own sun behind them and a cool rim. The
-- deck draws most of its light itself: the key would bleach it, so it gets the
-- sun and a lamp low under the camera for its ledge and railings.
local LIGHTS = {
    { 520, 380, 380, aim = { -70, 10, 110 }, power = 60000, cone = 34, size = 26, color = { 1, 0.93, 0.84 }, figures = true },
    { 600, -330, 100, aim = { -90, -20, 95 }, power = 13000, cone = 40, size = 60, color = { 0.8, 0.9, 1 }, figures = true },
    { -760, 192, 326, aim = { -60, 10, 60 }, power = 60000, cone = 36, size = 10, color = { 0.62, 0.84, 1 }, figures = true, deck = true,
        specular = 0.12 },
    { -430, -560, 300, aim = { -90, -40, 110 }, power = 70000, cone = 38, size = 16, color = { 0.55, 0.78, 1 }, figures = true },
    { 700, 0, 22, aim = { -300, 0, 60 }, power = 26000, cone = 56, size = 30, color = { 0.74, 0.88, 1 }, deck = true, shadows = false },
}
local REACH = 3000
local PIECES = { "Deck", "Space", "Glow", "Band" }

-- What of the map shows from up here, by the component that draws it. A map's
-- falling snow comes along with the camera (MJOLNIRLevelLoader), but it is lit
-- by nothing else than these, and not seen without them.
local DAYLIGHT = {
    { "DirectionalLight", "LightComponent" }, { "SkyLight", "LightComponent" },
    { "SkyAtmosphere", "SkyAtmosphereComponent" }, { "ExponentialHeightFog", "Component" },
    { "VolumetricCloud", "VolumetricCloudComponent" },
}
-- What the game draws over the picture: its HUD, its hints for a new player,
-- and the simulation's fade to black before a respawn, which would come in the
-- middle of the podium.
local OVER_PICTURE = { WBP_HUD_Main_C = true, WBP_TooltipWidgetDefault_C = true, WBP_FadeOverlay_C = true }
-- At the respawn itself it covers the player's picture for a moment, whatever
-- that is of. This is its own switch for it.
local COVER = "Meteorite.ViewportHold.Enabled"

local SETTLE = 12       -- looks at the figures' materials after the cut
local SWEEP = 5         -- looks between searches for new ones of OVER_PICTURE
local MOVABLE, COLLAPSED = 2, 1
local AFTER_CAMERAS = 5 -- TG_PostUpdateWork
local DARK = 0.5        -- seconds a camera stays dark by itself, should nobody go on with it
local BLACK = { R = 0, G = 0, B = 0, A = 1 }
local ZERO = { Pitch = 0, Yaw = 0, Roll = 0 }

--------------------------------------------------------------------------------
-- The engine
--------------------------------------------------------------------------------

-- What wardrobe.lua asks for, and `load`.
local engine = {}

local function alive(o) return o:IsValid() end
function engine.valid(o)
    if not o then return false end
    local ok, v = pcall(alive, o)
    return ok and v == true
end
local valid = engine.valid

function engine.str(x)
    if type(x) == "string" then return x end
    local ok, s = pcall(function()
        local v = x
        local okG, inner = pcall(function() return v:get() end)
        if okG and inner ~= nil then v = inner end
        return type(v) == "string" and v or v:ToString()
    end)
    return ok and type(s) == "string" and s or nil
end

-- Native classes and their defaults, which are never unloaded.
local found = {}
function engine.object(path)
    local o = found[path]
    if not valid(o) then
        o = StaticFindObject(path)
        found[path] = o
    end
    return valid(o) and o or nil
end

-- What was asked for later. The stage runs it as it is stepped and held, and
-- drops it when it goes: a call left with UE4SS could come after the map.
local later = {}
function engine.after(ms, fn) later[#later + 1] = { os.clock() + ms / 1000, fn } end

local function runLater()
    if #later == 0 then return end
    local due, t = later, os.clock()
    later = {}
    for _, job in ipairs(due) do
        if job[1] <= t then job[2]() else later[#later + 1] = job end
    end
end

local function native(name) return (assert(engine.object("/Script/Engine." .. name), name)) end

local function soft(lib, path) return lib:Conv_SoftObjPathToSoftObjRef(lib:MakeSoftObjectPath(path)) end

function engine.load(path)
    local lib = native("Default__KismetSystemLibrary")
    local o = lib:LoadAsset_Blocking(soft(lib, path))
    return valid(o) and o or nil
end

local function loadClass(path)
    local lib = native("Default__KismetSystemLibrary")
    local c = lib:LoadClassAsset_Blocking(lib:Conv_SoftClassPathToSoftClassRef(lib:MakeSoftClassPath(path)))
    return valid(c) and c or nil
end

-- UE4SS keeps every out-parameter table it is given, so there is one.
local out = {}
local function cleared()
    for k in pairs(out) do out[k] = nil end
    return out
end

local function unwrapped(list)
    local plain = {}
    for i, raw in ipairs(list) do plain[i] = raw.get and raw:get() or raw end
    return plain
end

local function actorsOf(world, name)
    local list = cleared()
    native("Default__GameplayStatics"):GetAllActorsOfClass(world, native(name), list)
    local plain = unwrapped(list)
    cleared()
    return plain
end

local function components(actor, name) return unwrapped(actor:K2_GetComponentsByClass(native(name))) end

local covers    -- what COVER was, while the podium has it off

local function coverRespawns(pc, on)
    if on == (covers == nil) or not valid(pc) then return end
    local lib = native("Default__KismetSystemLibrary")
    local value = 0
    if on then value, covers = covers, nil else covers = lib:GetConsoleVariableIntValue(COVER) end
    lib:ExecuteConsoleCommand(pc:GetWorld(), string.format("%s %d", COVER, value), pc)
end

--------------------------------------------------------------------------------
-- Loading
--------------------------------------------------------------------------------

-- Keeps an asset for the session: a rooted component that never enters a
-- world holds it, as Scripts/oddball_grip.lua keeps its poses. For the
-- figure's class it is more than speed: UE4SS remembers a class's fields by
-- its address, and one that was collected and loaded again would be read with
-- the old ones (Scripts/class_lifetime.lua).
local transient     -- the package they are in

local function holder(kind, key)
    local name = "MJOLNIR_Podium_" .. key
    -- One there already, from before the scripts were loaded again. By its
    -- soft path: StaticFindObject takes 20 ms to say that there is none.
    local lib = native("Default__KismetSystemLibrary")
    local o = lib:Conv_SoftObjectReferenceToObject(soft(lib, "/Engine/Transient." .. name))
    if not valid(o) then
        if not valid(transient) then transient = FindFirstOf("GameEngine"):GetOuter() end
        assert(transient:GetFullName() == "Package /Engine/Transient", "no place to keep the podium's assets")
        o = StaticConstructObject(native(kind), transient, FName(name), EObjectFlags.RF_Transient, EInternalObjectFlags.RootSet)
    end
    assert(valid(o) and o:HasAnyInternalFlags(EInternalObjectFlags.RootSet), "could not keep " .. key)
    return o
end

local kept = {}         -- the assets by key, once they are there for good
local lacking = false   -- whether something was not there to load

local function keep(key, load, hold)
    if not valid(kept[key]) then
        local asset = load()
        if not asset then
            lacking = true
            error("no " .. key .. " in this runtime pack", 0)
        end
        hold(asset)
        kept[key] = asset
    end
    return kept[key]
end

local function piece(name)
    local key = "SM_MJPodium" .. name
    return keep(key, function() return engine.load(SET .. key .. "." .. key) end,
        function(mesh) holder("StaticMeshComponent", key):SetStaticMesh(mesh) end)
end

local function clip(name)
    return keep(name, function() return engine.load(CLIPS .. name .. "." .. name) end,
        function(anim) holder("SkeletalMeshComponent", name).AnimationData.AnimToPlay = anim end)
end

local function figureClass(loaded)
    return keep("Figure", function() return loaded or loadClass(FIGURE) end,
        function(class) holder("ChildActorComponent", "Figure").ChildActorClass = class end)
end

-- The figure alone held the menu for ~250 ms. Let Unreal stream it
-- between polls. An empty delegate and no Blueprint continuation leave
-- no Lua callback or borrowed controller behind when the menu goes away.
local figureDeadline
local function streamFigure(pc)
    local lib = native("Default__KismetSystemLibrary")
    local ref = lib:Conv_SoftClassPathToSoftClassRef(lib:MakeSoftClassPath(FIGURE))
    local cls = lib:Conv_SoftClassReferenceToClass(ref)
    if valid(cls) then return cls end
    if not figureDeadline then
        lib:LoadAssetClass(pc, ref, {}, {
            Linkage = -1, UUID = 0x4D4A5044, ExecutionFunction = FName("None"), CallbackTarget = pc,
        })
        figureDeadline = os.clock() + 5
    end
    return nil, os.clock() < figureDeadline
end

--- Load the next thing the stage needs from disk; false when nothing is left
--- to load, and then what went wrong, if something did. For the main menu, one
--- a tick: a blocking load in a match waits for whatever the map is still
--- loading. What the menu had no time for loads with the stage.
function Stage.preload(pc)
    local ok, more = pcall(function()
        for _, name in ipairs(PIECES) do
            if not valid(kept["SM_MJPodium" .. name]) then return piece(name) ~= nil end
        end
        if not valid(kept.Figure) then
            if valid(pc) then
                local supported, cls, waiting = pcall(streamFigure, pc)
                if supported and waiting then return true end
                if supported and cls then return figureClass(cls) ~= nil end
            end
            -- Same fallback as opening the podium before the menu finishes.
            return figureClass() ~= nil
        end
        for _, place in ipairs(PLACES) do
            if not valid(kept[place.clip]) then return clip(place.clip) ~= nil end
        end
        return false
    end)
    return ok and more, not ok and tostring(more) or nil
end

--- Whether there can be a stage: an older runtime pack has no set.
function Stage.available() return not lacking end

--------------------------------------------------------------------------------
-- One stage
--------------------------------------------------------------------------------

--- deps: { wardrobe (wardrobe.lua), paint (armor_paint.lua), log }.
function Stage.new(deps)
    local self = {}
    local s     -- what stands, or nil
    local soften = deps.wardrobe.softener(engine)

    -- One light channel for the figures and one for the set, so that each lamp
    -- lights what it is for, and nothing of the map. The map's own sun is on
    -- the figures' too, which is one more reason to have it off (DAYLIGHT).
    local function lit(component, figures, deck) component:SetLightingChannels(false, figures == true, deck == true) end

    --- Spawn and record. The spawn's own rotation is not reliable, so the
    --- transform is set after it. `part` names the component that has to be
    --- made movable first: lights and meshes are born fixed in place.
    local function spawn(class, x, y, z, rotation, part)
        local a = s.world:SpawnActor(class, AT, ZERO)
        assert(valid(a), "could not spawn a stage actor")
        s.actors[#s.actors + 1] = a
        if part then a[part]:SetMobility(MOVABLE) end
        a:K2_SetActorLocationAndRotation({ X = AT.X + x, Y = AT.Y + y, Z = AT.Z + z }, rotation or ZERO, false, cleared(), true)
        return a
    end

    --- A piece of the set, with a parameter of its material changed.
    local function set(name, change)
        local mesh = piece(name)
        local a = spawn(native("StaticMeshActor"), 0, 0, 0, nil, "StaticMeshComponent")
        local c = a.StaticMeshComponent
        c:SetStaticMesh(mesh)
        c:SetCollisionEnabled(0)
        c:SetCastShadow(name == "Deck")
        lit(c, false, true)
        if change then
            c:CreateDynamicMaterialInstance(0, c:GetMaterial(0), FName("None")):SetVectorParameterValue(FName(change[1]), change[2])
        end
        -- Its textures come in full, not as they are first seen.
        a:PrestreamTextures(20, true, 0)
        -- Not to be seen before the cut: the picture of space is 130 m wide,
        -- and would hang in the sky over Coldsnap's hills.
        a:SetActorHiddenInGame(true)
        s.set[#s.set + 1] = a
    end

    local function light(spec)
        local aim = spec.aim
        local rotation = native("Default__KismetMathLibrary"):FindLookAtRotation({ X = spec[1], Y = spec[2], Z = spec[3] },
            { X = aim[1], Y = aim[2], Z = aim[3] })
        local c = spawn(native("SpotLight"), spec[1], spec[2], spec[3], rotation, "LightComponent").LightComponent
        lit(c, spec.figures, spec.deck)
        c:SetIntensity(spec.power)
        c:SetOuterConeAngle(spec.cone)
        c:SetInnerConeAngle(spec.cone * 0.45)
        c:SetAttenuationRadius(REACH)
        c:SetSourceRadius(spec.size)
        c:SetSoftSourceRadius(spec.size)
        c:SetSpecularScale(spec.specular or 1)
        c:SetCastShadows(spec.shadows ~= false)
        c:SetLightColor({ R = spec.color[1], G = spec.color[2], B = spec.color[3], A = 1 }, true)
    end

    -- How wide the screen is for its height.
    local function shape()
        local size = assert(engine.object("/Script/UMG.Default__WidgetLayoutLibrary")):GetViewportSize(s.world)
        return size.Y > 0 and size.X / size.Y or 16 / 9
    end

    local function camera()
        local a = spawn(native("CameraActor"), CAMERA.x + CAMERA.way, CAMERA.y, CAMERA.z,
            { Pitch = CAMERA.pitch, Yaw = 180, Roll = 0 })
        local c = a.CameraComponent
        s.camera = a
        -- A wider screen sees more at the sides and a narrower one more above
        -- and below, as with the overlay. The engine takes the lens by its
        -- width, and which side of it the game keeps depends on the shape of
        -- the screen: told that shape too, it is the same either way.
        local wide = shape()
        c.bConstrainAspectRatio = false
        c.AspectRatio = wide
        c.FieldOfView = math.deg(2 * math.atan(math.tan(math.rad(CAMERA.lens) / 2) * math.max(wide, 16 / 9)))
        local pp = c.PostProcessSettings
        pp.bOverride_AutoExposureMethod, pp.AutoExposureMethod = true, 2    -- AEM_Manual
        pp.bOverride_AutoExposureBias, pp.AutoExposureBias = true, EXPOSURE
        pp.bOverride_AutoExposureApplyPhysicalCameraExposure, pp.AutoExposureApplyPhysicalCameraExposure = true, false
        pp.bOverride_VignetteIntensity, pp.VignetteIntensity = true, 0
        pp.bOverride_MotionBlurAmount, pp.MotionBlurAmount = true, 0
        pp.bOverride_BloomIntensity, pp.BloomIntensity = true, BLOOM
        -- The game evens out light and dark. The set was painted without that.
        pp.bOverride_LocalExposureHighlightContrastScale, pp.LocalExposureHighlightContrastScale = true, 1
        pp.bOverride_LocalExposureShadowContrastScale, pp.LocalExposureShadowContrastScale = true, 1
        c.PostProcessBlendWeight = 1
    end

    --- A player's Spartan. Its first armor, and then its own, come in a few
    --- looks (wardrobe.lua); `finish` gets every mesh as it lands.
    local function figure(place, look)
        local spot = PLACES[place]
        local a = spawn(figureClass(), spot.x, spot.y, 0, { Pitch = 0, Yaw = spot.yaw, Roll = 0 })
        a:SetActorScale3D(SIZE)
        -- Lamps and light cones for the game's cutscenes, on one parent at the
        -- head. No player's Spartan has them.
        local lamps = a.HelmetLightsParent
        if valid(lamps) then lamps:SetVisibility(false, true) end
        local f = { actor = a, spot = spot }
        s.figures[place] = f
        f.wardrobe = deps.wardrobe.new(engine, a, { paint = deps.paint, finish = function(c)
            lit(c, true, false)
            soften(c)
        end })
        if look then
            if not f.wardrobe.wear(look) then deps.log("podium: the model lacks a part of " .. tostring(look.key)) end
            f.wardrobe.color(look.paint)
        end
        a:PrestreamTextures(20, true, 0)
    end

    --- The other meshes of a figure follow its first one.
    local function pose(f)
        for _, c in ipairs(components(f.actor, "SkeletalMeshComponent")) do
            if valid(c:GetSkeletalMeshAsset()) then
                c:PlayAnimation(clip(f.spot.clip), true)
                c:SetPosition(f.spot.from, false)
                f.posed = true
                return
            end
        end
    end

    local function drop()
        for i = #s.actors, 1, -1 do
            local a = s.actors[i]
            s.actors[i] = nil
            if valid(a) then a:K2_DestroyActor() end
        end
    end

    --- Start a stage for `looks`, best first (spartan_looks.lua; false for one
    --- nobody knows), with the band in the winners' color. step() builds it.
    function self.build(pc, looks, tint)
        s = { pc = pc, controller = pc:GetAddress(), world = pc:GetWorld(), actors = {}, figures = {}, set = {},
            off = {}, todo = {}, eyes = {} }
        local todo, standing = s.todo, math.min(#looks, #PLACES)
        local change = { Band = tint and { "Color", tint } }
        -- The deck is darker round the feet of each. Not where nobody stands.
        if standing < #PLACES then
            change.Deck = { "Figures", { R = 1, G = standing > 1 and 1 or 0, B = standing > 2 and 1 or 0, A = 1 } }
        end
        for _, name in ipairs(PIECES) do todo[#todo + 1] = function() set(name, change[name]) end end
        todo[#todo + 1] = function() for _, spec in ipairs(LIGHTS) do light(spec) end camera() end
        for place = 1, standing do
            todo[#todo + 1] = function() figure(place, looks[place] or nil) end
        end
    end

    --- The next piece of it, one a call: "working", then "ready" once everyone
    --- is dressed and stands, or "failed", with nothing left behind.
    function self.step()
        if not s then return "failed" end
        local ok, err = pcall(function()
            runLater()
            local todo = table.remove(s.todo, 1)
            if todo then return todo() end
            for _, f in ipairs(s.figures) do
                if not f.posed then pose(f) end
            end
        end)
        if not ok then
            deps.log("podium: " .. tostring(err))
            self.restore()
            return "failed"
        end
        if #s.todo > 0 then return "working" end
        for _, f in ipairs(s.figures) do
            if not f.posed or f.wardrobe.busy() then return "working" end
        end
        return "ready"
    end

    --- Whether the screen is wider than the overlay, which the game cuts at
    --- 16:9.
    function self.wide() return s ~= nil and shape() > 1.8 end

    --- Whether everyone is at least there, dressed or not.
    function self.standing()
        if not s or #s.todo > 0 then return false end
        for _, f in ipairs(s.figures) do if not f.posed then return false end end
        return true
    end

    local function switchOff()
        for _, kind in ipairs(DAYLIGHT) do
            for _, a in ipairs(actorsOf(s.world, kind[1])) do
                local c = a[kind[2]]
                if valid(c) and c:IsVisible() then
                    c:SetVisibility(false, false)
                    s.off[#s.off + 1] = { c, function(o) o:SetVisibility(true, false) end }
                end
            end
        end
        for _, volume in ipairs(actorsOf(s.world, "PostProcessVolume")) do
            if volume.bEnabled then
                volume.bEnabled = false
                s.off[#s.off + 1] = { volume, function(o) o.bEnabled = true end }
            end
        end
    end

    --- The HUD, its flag first: ours and other mods' follow it. A respawn can
    --- bring new ones of both.
    local function hideHud()
        local hud = s.pc.MyHUD
        if valid(hud) and hud.bShowHUD then hud.bShowHUD = false end
        s.over = s.over or {}
        local list = cleared()
        assert(engine.object("/Script/UMG.Default__WidgetBlueprintLibrary")):GetAllWidgetsOfClass(s.world, list,
            assert(engine.object("/Script/UMG.UserWidget")), true)
        for _, w in ipairs(unwrapped(list)) do
            if valid(w) and OVER_PICTURE[engine.str(w:GetClass():GetFName())] then
                local address = w:GetAddress()
                if not s.over[address] then s.over[address] = { w, w:GetVisibility() } end
            end
        end
        cleared()
        for _, entry in pairs(s.over) do
            if valid(entry[1]) and entry[1]:GetVisibility() ~= COLLAPSED then entry[1]:SetVisibility(COLLAPSED) end
        end
    end

    local function look()
        s.pc:SetViewTargetWithBlend(s.camera, 0, 0, 0, false)
        s.pc.PlayerCameraManager:SetGameCameraCutThisFrame()
    end

    --- Two players on one screen see one picture. The game sets this anew for
    --- every map.
    local function wholeScreen(on)
        if on == (s.whole == true) then return end
        local gameplay = native("Default__GameplayStatics")
        if on and (gameplay:GetNumLocalPlayerControllers(s.pc) < 2 or gameplay:IsSplitscreenForceDisabled(s.pc)) then return end
        s.whole = on
        gameplay:SetForceDisableSplitscreen(s.pc, on)
    end

    --- While the podium is shown the player's controller ticks after the
    --- cameras: what frame() takes away then is not in that frame's picture.
    local function lateTick(on)
        if on == (s.tick ~= nil) then return end
        if on then s.tick = s.pc.PrimaryActorTick.TickGroup end
        s.pc:SetTickGroup(on and AFTER_CAMERAS or s.tick)
        if not on then s.tick = nil end
    end

    --- Cut to the stage.
    function self.cut()
        local ok, err = pcall(function()
            for _, f in ipairs(s.figures) do f.wardrobe.paint() end
            for _, a in ipairs(s.set) do a:SetActorHiddenInGame(false) end
            switchOff()
            hideHud()
            coverRespawns(s.pc, false)
            wholeScreen(true)
            look()
            lateTick(true)
            local a = s.camera
            local at = a:K2_GetActorLocation()
            native("Default__KismetSystemLibrary"):MoveComponentTo(a.RootComponent,
                { X = at.X - CAMERA.way, Y = at.Y, Z = at.Z }, { Pitch = CAMERA.pitch, Yaw = 180, Roll = 0 },
                false, false, CAMERA.seconds, true, 0,
                { Linkage = 0, UUID = 1, ExecutionFunction = FName("None"), CallbackTarget = a })
        end)
        if not ok then
            deps.log("podium: " .. tostring(err))
            self.restore()
        end
        return ok
    end

    --- What frame() asks of a controller, looked up once: a function read off
    --- an object is garbage for Lua's collector each time.
    local function eyesOf(pc)
        local at = pc:GetAddress()
        local eyes = s.eyes[at]
        if eyes and valid(eyes.cameras) then return eyes end
        local cameras = pc.PlayerCameraManager
        if not valid(cameras) then return nil end
        eyes = { cameras = cameras, ours = at == s.controller, target = pc.GetViewTarget,
            hold = cameras.SetManualCameraFade, fade = cameras.StartCameraFade, stop = cameras.StopCameraFade }
        s.eyes[at] = eyes
        return eyes
    end

    --- From the black before the cut to the end, every frame, for each
    --- controller that ticks. `dark`, 0 to 1, takes the light from the whole
    --- picture: the game keeps every widget within 16:9, so on a wider screen
    --- the overlay's own black would leave the sides. While the stage is shown
    --- there is more to undo: the respawn after a round starts the engine's
    --- fade in from black, over whatever is looked at, and can take the view
    --- back.
    function self.frame(pc, dark)
        if not s or not valid(s.camera) then return end
        local eyes = eyesOf(pc)
        if not eyes then return end
        if dark > 0 then
            -- The first holds from now on, for good; the second ends by itself.
            eyes.hold(eyes.cameras, dark, BLACK, false)
            eyes.fade(eyes.cameras, dark, dark, DARK, BLACK, false, false)
        elseif eyes.ours then
            eyes.stop(eyes.cameras)
        end
        if not (eyes.ours and s.over) then return end
        local target = eyes.target(pc)
        if not valid(target) or target:GetAddress() ~= s.camera:GetAddress() then look() end
    end

    --- While it is shown, a few times a second: the game's HUD stays off, and
    --- at first materials still land after the parts they belong to.
    function self.hold()
        if not (s and s.over and valid(s.pc) and valid(s.camera)) then return end
        s.looks = (s.looks or 0) + 1
        pcall(function()
            runLater()
            if s.looks % SWEEP == 0 then hideHud() end
            if s.looks > SETTLE then return end
            for _, f in ipairs(s.figures) do f.wardrobe.paint() end
        end)
    end

    --- The HUD again, for whoever has the screen next. The view stays.
    function self.returnHud()
        if not (s and s.over) then return end
        for _, entry in pairs(s.over) do
            if valid(entry[1]) then entry[1]:SetVisibility(entry[2]) end
        end
        s.over = nil
        if not valid(s.pc) then return end
        coverRespawns(s.pc, true)
        wholeScreen(false)
        lateTick(false)
        if valid(s.pc.MyHUD) then s.pc.MyHUD.bShowHUD = true end
    end

    --- Back to the match, as it was.
    function self.restore()
        later = {}
        if not s then return end
        local ok, err = pcall(function()
            self.returnHud()
            for i = #s.off, 1, -1 do
                local o, on = s.off[i][1], s.off[i][2]
                s.off[i] = nil
                if valid(o) then on(o) end
            end
            if valid(s.camera) and valid(s.pc) and valid(s.pc.Pawn) then
                s.pc:SetViewTargetWithBlend(s.pc.Pawn, 0, 0, 0, false)
                s.pc.PlayerCameraManager:StopCameraFade()
            end
            drop()
        end)
        if not ok then deps.log("podium: " .. tostring(err)) end
        s = nil
    end

    --- The map is gone, and everything here with it: nothing of it may be
    --- touched again. `pc` is whoever plays now, or nil: the game's cover is
    --- not the map's.
    function self.forget(pc)
        s, later = nil, {}
        coverRespawns(pc, true)
    end

    return self
end

return Stage
