-- A stand-in for the live player: the game's own cinematic Spartan, dressed in
-- a look saved in the Armory. Nothing is equipped and the player's own body is
-- not touched. Which pieces may be worn is the Armory's answer, never ours.
--
-- The Player role in the scenes has no tracks. Sequencer does not move, pose
-- or show whoever plays it, so the stand-in is placed and posed here, once at
-- each cut into a film, and hidden while the player walks.
local Standin = {}

-- The actor, pose and rifle of the Armory's preview (its stage.lua).
local FIGURE = "/Game/Blueprints/Synchronization/Characters/Cinematics/BP_CINE_SpartansBipedActor.BP_CINE_SpartansBipedActor_C"
local RIFLE = "/Game/Blueprints/Synchronization/weapons/Cinematics/BP_CINE_AssaultRifleWeaponActor.BP_CINE_AssaultRifleWeaponActor_C"
local POSE = "/Game/Characters/Spartan/Animations/A_Spartans_combat_rifle_idle_2_crouch_idle.A_Spartans_combat_rifle_idle_2_crouch_idle"
local RIFLE_OBJECT = "Blam.Customization.AssaultRifle"
local API = 1           -- the armory_api.lua this was written for
local NOTE = "MJOLNIRSignal.stage"

-- The Armory finds the saved looks from the path it is loaded by, so that
-- path must not go up through "..": take two folders off our own instead.
local folder = debug.getinfo(1, "S").source:match("^@(.+[\\/])")
local mods = folder:match("^(.*[\\/])[^\\/]+[\\/][^\\/]+[\\/]$") or "../../"

local function valid(obj)
    return obj and obj:IsValid()
end

local function object(path)
    local found = StaticFindObject(path)
    assert(valid(found), path .. " unavailable")
    return found
end

-- The figure's own light: a share of the sun's from each side, this far off.
local FILL = { share = 0.1, away = 300, up = 120, sides = { -40, 40 } }

-------------------------------------------------------------------------------
-- The looks
-------------------------------------------------------------------------------

local kept      -- the Armory, once it has loaded
local function armory(log)
    if kept then return kept end
    local path = mods .. "MJOLNIRArmory/Scripts/armory_api.lua"
    local file = io.open(path, "r")
    if not file then return nil, "looks need the Armory: install MJOLNIRArmory" end
    file:close()
    local ok, api = pcall(function()
        local Api = dofile(path)
        if Api.VERSION ~= API then return false end
        return Api.new(log)
    end)
    if not ok then
        log("Armory: " .. tostring(api))
        return nil, "the Armory did not load"
    end
    if not api then return nil, "update MJOLNIRArmory and MJOLNIRSignal together" end
    kept = api
    return api
end

-- A quote mark cannot be typed inside quotes, so names are shown and compared
-- without them. Case does not matter.
local function plain(name)
    return (name:gsub('"', ""))
end

--- The saved looks as console words, or nil and why not.
function Standin.looks(log)
    local api, why = armory(log)
    if not api then return nil, why end
    local ok, list = pcall(api.looks)
    if not ok then
        log("Armory: " .. tostring(list))
        return nil, "the saved looks could not be read"
    end
    local out = {}
    for i, saved in ipairs(list) do out[i] = 'look="' .. plain(saved.name) .. '"' end
    return out
end

local REASON = { locked = "not owned", unknown = "not in this game", update = "update MJOLNIR Level Loader",
    fixed = "cannot be mixed with this set" }

-- What a look asked for and does not get. The figure holds only the rifle, so
-- the other weapons are nobody's loss.
local function missing(skipped)
    local out = {}
    for _, s in ipairs(skipped or {}) do
        if s.piece ~= "weapon" or s.tag:sub(1, #RIFLE_OBJECT + 1) == RIFLE_OBJECT .. "." then
            out[#out + 1] = s.piece .. " " .. (REASON[s.reason] or tostring(s.reason))
        end
    end
    return table.concat(out, ", ")
end

--- A saved look that the player can wear now, by name, or nil and why not.
--- Nothing has been spawned or changed when this refuses.
function Standin.choose(name, log)
    local api, why = armory(log)
    if not api then return nil, why end
    local ok, look, reason = pcall(function()
        local want, saved = plain(name):lower(), nil
        for _, l in ipairs(api.looks()) do
            if plain(l.name):lower() == want then saved = l break end
        end
        if not saved then return nil, 'no saved look is called "' .. name .. '". List them with mjolnir_signal looks' end
        local r, problem = api.resolve(saved.look)
        if not r then return nil, 'look "' .. saved.name .. '": ' .. tostring(problem) end
        if not r.set then
            local left = missing(r.skipped)
            return nil, 'you own no armor in the look "' .. saved.name .. '"' .. (left ~= "" and " (" .. left .. ")" or "")
        end
        local skin = r.weapons and r.weapons[RIFLE_OBJECT]
        return { name = saved.name, document = saved.look, api = api, rifle = skin and skin.variant or "Default",
            missing = missing(r.skipped) }
    end)
    if not ok then
        log("Armory: " .. tostring(look))
        return nil, "the Armory could not read that look"
    end
    return look, reason
end

-------------------------------------------------------------------------------
-- The figure
-------------------------------------------------------------------------------

--- deps: { kismet, spawn(class, location) which owns what it makes, look, log }.
--- Spawns the figure hidden at `body`, the live player's, and dresses it.
--- Errors when it cannot be dressed; the caller takes the actors away.
function Standin.new(deps, body)
    local self = {}
    local k, look, log = deps.kismet, deps.look, deps.log
    local rifle, lead
    local last, steady = nil, 0

    local function at(actor)
        local p = actor:K2_GetActorLocation()
        return { X = p.X, Y = p.Y, Z = p.Z }
    end

    local function loadClass(path)
        return k:LoadClassAsset_Blocking(k:Conv_SoftClassPathToSoftClassRef(k:MakeSoftClassPath(path)))
    end

    local function make(path)
        local class = loadClass(path)
        assert(valid(class), path .. " unavailable")
        local actor = deps.spawn(class, at(body))
        actor:SetActorHiddenInGame(true)
        return actor
    end

    local figure = make(FIGURE)
    self.actor = figure

    -- Lamps, light cones and flares made for the cutscenes, all on one parent
    -- at the head. No player's Spartan has them, and the cones are actors of
    -- their own, which hiding the figure does not hide.
    local function douse()
        local lamps = figure.HelmetLightsParent
        if valid(lamps) then lamps:SetVisibility(false, true) end
    end
    douse()

    local dressed, why, skipped = look.api.dress(figure, look.document)
    assert(dressed, 'look "' .. look.name .. '": ' .. tostring(why))
    local function busy() return look.api.busy(figure) end
    self.missing = missing(skipped)

    -- An array's elements are asked for their value; both forms occur.
    local function components(actor, kind)
        local out = {}
        for i, raw in ipairs(actor:K2_GetComponentsByClass(object("/Script/Engine." .. kind))) do
            out[i] = raw.get and raw:get() or raw
        end
        return out
    end

    -- What an actor is made of, as text to compare with the last look at it.
    -- Sets that share their meshes differ in their materials.
    local function parts(actor)
        local list = {}
        if not valid(actor) then return "" end
        for kind, read in pairs({
            SkeletalMeshComponent = function(c) return c:GetSkeletalMeshAsset() end,
            StaticMeshComponent = function(c) return c.StaticMesh end,
        }) do
            for _, c in ipairs(components(actor, kind)) do
                local mesh = read(c)
                if valid(mesh) then
                    local words = { mesh:GetFName():ToString() }
                    for i = 0, c:GetNumMaterials() - 1 do
                        local m = c:GetMaterial(i)
                        words[#words + 1] = valid(m) and m:GetFName():ToString() or "-"
                    end
                    list[#list + 1] = table.concat(words, "/")
                end
            end
        end
        table.sort(list)
        return table.concat(list, " ")
    end

    -- One held frame of the rifle idle: the game has no looping third-person
    -- idle to play. The parts of the armor follow the first skeletal mesh.
    local function pose()
        lead = nil
        for _, c in ipairs(components(figure, "SkeletalMeshComponent")) do
            if valid(c:GetSkeletalMeshAsset()) then lead = c break end
        end
        assert(lead, "the stand-in has no body")
        local idle = k:LoadAsset_Blocking(k:Conv_SoftObjPathToSoftObjRef(k:MakeSoftObjectPath(POSE)))
        assert(valid(idle), "the stand-in has no pose")
        lead:PlayAnimation(idle, false)
        lead:SetPosition(0, false)
        lead:SetPlayRate(0)
        local ok, err = pcall(function()
            rifle = rifle or make(RIFLE)
            rifle:K2_AttachToComponent(lead, FName("primary_weapon"), 2, 2, 2, false)
            local customize = object("/Script/BlamSynchronization.BlamMeshCustomizationComponent")
            -- Its mesh comes with the variant, the default one too.
            rifle:GetComponentByClass(customize):SetActiveVariant(FName(look.rifle), {})
        end)
        if not ok then
            log("stand-in without a rifle: " .. tostring(err))
            rifle = nil     -- stays hidden; the caller still owns it
        end
    end

    --- Whether the figure is dressed, posed and armed. Its first armor, the
    --- look's and then a helmet each load after the call that asks for them,
    --- and one that is already on changes nothing: only the Armory knows when
    --- the last has come. Call this a few times a second until it answers yes:
    --- when the same parts were then there for a second, the rifle's too.
    function self.ready()
        assert(valid(figure), "the stand-in is gone")
        if busy() then
            last, steady = nil, 0
            return false
        end
        local worn = parts(figure)
        local now = worn .. "|" .. parts(rifle)
        steady = worn ~= "" and now == last and steady + 1 or 0
        last = now
        if steady < 4 then return false end
        if valid(lead) and valid(lead:GetSkeletalMeshAsset()) then return true end
        pose()
        last, steady = nil, 0
        return false
    end

    -- Scenes are often filmed from the side the sun does not reach, and dark
    -- armor is a black shape there. Two soft lights where a film crew would
    -- hold reflectors, across from the sun and as strong as a share of it:
    -- the same on any map. They are on a lighting channel of their own, so
    -- they light the figure and nothing around it.
    local fills
    local function lights()
        local sun, bright = nil, 0
        for _, light in ipairs(FindAllOf("DirectionalLight") or {}) do
            local c = valid(light) and light.LightComponent
            if c and valid(c) and c:IsVisible() and c.Intensity > bright then sun, bright = light, c.Intensity end
        end
        if not sun then return end      -- a level without a sun keeps its own light
        if not fills then
            local made = {}
            for i = 1, #FILL.sides do
                local light = deps.spawn(object("/Script/Engine.PointLight"), at(body))
                made[i] = light
                light:SetActorHiddenInGame(true)    -- show() brings it, once all are ready
                local c = light.LightComponent
                c:SetMobility(2)
                c:SetCastShadows(false)
                c:SetLightingChannels(false, false, true)
                c:SetIntensityUnits(1)      -- candelas: lux at a meter
                c:SetIntensity(bright * FILL.share * (FILL.away / 100) ^ 2)
                c:SetAttenuationRadius(FILL.away * 3)
                c:SetSourceRadius(60)
                c:SetIndirectLightingIntensity(0)
                c:SetVolumetricScatteringIntensity(0)
            end
            fills = made
        end
        local p, along = at(figure), sun:K2_GetActorRotation().Yaw
        for i, side in ipairs(FILL.sides) do
            local yaw = math.rad(along + side)
            fills[i]:K2_SetActorLocation({ X = p.X + math.cos(yaw) * FILL.away, Y = p.Y + math.sin(yaw) * FILL.away,
                Z = p.Z + FILL.up }, false, {}, true)
        end
        for _, actor in ipairs({ figure, rifle }) do
            if valid(actor) then
                for _, c in ipairs(components(actor, "MeshComponent")) do c:SetLightingChannels(true, false, true) end
            end
        end
    end

    local function show(on)
        for _, light in ipairs(fills or {}) do
            if valid(light) then light:SetActorHiddenInGame(not on) end
        end
        for _, actor in ipairs({ figure, rifle }) do
            if valid(actor) then actor:SetActorHiddenInGame(not on) end
        end
    end

    --- Stand where `live` stands, facing as it does, and be seen.
    function self.enter(live)
        assert(valid(figure), "the stand-in is gone")
        figure:K2_SetActorLocationAndRotation(at(live),
            { Pitch = 0, Yaw = live:K2_GetActorRotation().Yaw, Roll = 0 }, false, {}, true)
        douse()     -- a new helmet may have brought them back
        local lit, err = pcall(lights)
        if not lit then log("stand-in without its own light: " .. tostring(err)) end
        show(true)
    end

    --- Out of sight while the player walks.
    function self.leave()
        show(false)
    end

    --- What is on the stage, or an error when nothing is.
    function self.appearance()
        assert(valid(figure) and valid(lead) and lead:IsVisible() and not figure.bHidden, "the stand-in is not visible")
        return '"' .. look.name .. '" / ' .. lead:GetSkeletalMeshAsset():GetFName():ToString()
    end

    return self
end

-------------------------------------------------------------------------------
-- Loading the mods again drops this Lua state and everything it knew, but not
-- the actors it spawned. Their names are kept where the next state can read
-- them: a UE4SS shared variable, which is not this state's own.
-------------------------------------------------------------------------------

--- Remember these actors; an empty list forgets.
function Standin.note(actors)
    return pcall(function()
        local names = {}
        for i, actor in ipairs(actors) do names[i] = valid(actor) and actor:GetFullName() or "" end
        ModRef:SetSharedVariable(NOTE, table.concat(names, "\n"))
    end)
end

--- Whether an earlier state left actors behind.
function Standin.left()
    local ok, note = pcall(function() return ModRef:GetSharedVariable(NOTE) end)
    return ok and type(note) == "string" and note ~= "" and note or nil
end

--- Take them away. The full name holds the class and the world, so another
--- actor cannot answer to it. Returns how many there were.
function Standin.sweep()
    local note, count = Standin.left(), 0
    Standin.note({})
    for name in (note or ""):gmatch("[^\n]+") do
        pcall(function()
            local actor = StaticFindObject(name:match("^%S+ (.+)$"))
            if valid(actor) and actor:GetFullName() == name then
                actor:K2_DestroyActor()
                count = count + 1
            end
        end)
    end
    return count
end

return Standin
