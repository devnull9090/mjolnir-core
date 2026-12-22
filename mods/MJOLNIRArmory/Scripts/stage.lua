-- The Armory's preview: the game's own cinematic Spartan, lit and filmed far
-- above the world into a render target that the screen shows.
--
-- One stage has one figure. Everything it spawns is recorded the moment it
-- exists, so destroy() takes away all of it, a half-built stage's too. The
-- camera draws once per change; it draws every frame only while the figure
-- turns, which an engine component does (RotatingMovementComponent).
--
-- The light is natural: a warm-white key from the front left, a soft fill
-- opposite, a low fill from the camera, and three cool lights behind that
-- part the figure from the ground. Only the key casts shadows: six
-- shadowed lights left hard-edged patches in a capture.
local Stage = {}

local FIGURE = "/Game/Blueprints/Synchronization/Characters/Cinematics/BP_CINE_SpartansBipedActor.BP_CINE_SpartansBipedActor_C"
local RIFLE = "/Game/Blueprints/Synchronization/weapons/Cinematics/BP_CINE_AssaultRifleWeaponActor.BP_CINE_AssaultRifleWeaponActor_C"
local RIFLE_OBJECT = "Blam.Customization.AssaultRifle"   -- whose skin it wears
local POSE = "/Game/Characters/Spartan/Animations/A_Spartans_combat_rifle_idle_2_crouch_idle.A_Spartans_combat_rifle_idle_2_crouch_idle"
local CUBE = "/Engine/BasicShapes/Cube.Cube"
local PLAIN = "/Engine/BasicShapes/BasicShapeMaterial.BasicShapeMaterial"

local HEIGHT = 60000            -- above any map, and the menu's empty level
local FACING = -28              -- the figure's, a little off the camera
local CAMERA = { X = 520, Y = 0, Z = 112 }
local LENS = 48
local VIEW = { 1920, 1080 }     -- when the game picture's own size is not known
local VIEW_LEAST, VIEW_MOST = 1280, 3840
-- All the way in: this near, and at first level with the helmet. A drag up
-- or down then moves between the figure's feet and the top of its head.
local NEAR, FACE, FEET, TOP = 165, 176, 15, 195
-- A slow turn moves a pixel or so in this time (s). Drawn with every frame it
-- took half the frame rate at 4K; faster turns, by hand, still are.
local SLOW, SLOW_STEP = 20, 1 / 30
local WEAPON_NEAR = 0.5         -- how much of a weapon's distance is left
local EASE, EASE_MS = 0.3, 16   -- of the way still to go, each step
local PICTURE = { 2560, 1440 }  -- the largest the hub takes
local GROUND = { R = 0.02, G = 0.028, B = 0.036, A = 1 }
local BACKDROP = { R = 0.03, G = 0.05, B = 0.07, A = 1 }
-- What the target holds is what the screen and a shared picture show, both
-- as sRGB. The light above is measured for this exposure.
local FORMAT, EXPOSURE = 3, 1.5     -- RTF_RGBA8_SRGB
local BLOOM = 0.2               -- lamps glow; paint and visors do not
local COOL = { R = 0.55, G = 0.8, B = 1, A = 1 }
local BLUE = { R = 0.35, G = 0.7, B = 1, A = 1 }
-- position from the figure, intensity, what else differs. The two behind
-- reach no further than they have to: with more, the renderer drops one from
-- some screen tiles and leaves a hard edge across the ground.
-- Broad sources with little shine of their own: from small bright ones, worn
-- metal looks like wet plastic and its scratches and weave drown. A visor is
-- a mirror: the lights in front of it show there as they are, so those are
-- the broadest and shine the least.
local LIGHTS = {
    { 420, -320, 330, 60000, aim = 110, shadows = true, size = 220, specular = 0.3 },
    { 440, 400, 150, 34000, aim = 100, size = 300, specular = 0.1 },
    { -340, -240, 300, 32000, aim = 120, color = COOL, reach = 600, size = 60, specular = 0.5 },
    { -340, 260, 280, 32000, aim = 120, color = COOL, reach = 600, size = 60, specular = 0.5 },
    { 560, 40, 90, 46000, aim = 95, size = 300, specular = 0.06 },
    { -420, 0, 170, 60000, yaw = 180, color = BLUE, outer = 60, inner = 0 },
}
-- A visor that is one bare mirror (the game's Mark V colors) shows the front
-- lights as white discs, however weak: the preview has no world to reflect.
-- With this roughness it is a gold visor again. The other visors have a
-- clear coat, or are less than all metal, and are right as they are.
local MIRROR, SOFT = 0.2, 0.65
-- Parts and textures stream in after a change: look again as they arrive.
local SETTLE = { 60, 250, 700, 1500, 3000 }
Stage.PICTURE_WAIT = 600        -- ms, for the picture's own target to settle
local PICTURE_LOOKS = 60        -- how often it looks for a complete figure first
-- The stage's own light channel. A map's sun shines on the first two, at
-- thousands of times this stage's exposure.
local function ownLight(component) component:SetLightingChannels(false, false, true) end
-- What else of the world would be in the picture: its sky, and the local
-- exposure that leaves seams where its tiles meet.
local WITHOUT = { "SkyLighting", "Atmosphere", "Cloud", "Fog", "VolumetricFog", "LocalExposure" }
local ZERO = { Pitch = 0, Yaw = 0, Roll = 0 }

-- An assert that is a call's last argument stands in its own parentheses:
-- it returns its message too, and UE4SS refuses an argument too many.
local function class(engine, name) return engine.object("/Script/Engine." .. name) end

-- How often to look whether a figure's new parts are on it, and how long to
-- wait for them. They usually take one look; from a cold disk, longer.
local LOOK, LOOKS = 60, 50

--- What puts catalog items on a BP_CINE_SpartansBipedActor, for this stage
--- and for other mods' scenes (armory_api.lua). It asks nobody what the
--- player owns: callers pass items ownership.resolve() returned. `catalog`,
--- when given, learns which heads the model has. `landed`, when given, is
--- called each time the figure is complete after a change. `paint` is
--- armor_paint.lua, for a color of the player's own.
---
--- The engine loads a change's parts after the call. A second call before
--- they are on the figure drops them, yet they count as worn from then on, so
--- that asking for them again does nothing. So there is one call at a time,
--- and the next goes out once the parts of the last are there.
--- `finish`, when given, gets each mesh component after that.
function Stage.wardrobe(engine, actor, catalog, landed, paint, finish)
    local mesh = actor:GetComponentByClass((assert(
        engine.object("/Script/BlamSynchronization.BlamMeshCustomizationComponent"), "no customization component")))
    assert(engine.valid(mesh), "the Spartan cannot be dressed")
    local out = {}
    local function cleared()
        for k in pairs(out) do out[k] = nil end
        return out
    end
    --- The names of a region's permutations, lower-cased to themselves.
    local function permutations(region)
        local names = {}
        for _, raw in ipairs(mesh:GetPermutationNames(FName(region), cleared())) do
            local name = engine.str(raw)
            if name then names[name:lower()] = name end
        end
        return names
    end
    local self = { body = permutations("Body"), head = permutations("Head") }
    if catalog then catalog.setHeads(self.head) end

    --- What the figure is made of now, and of how many meshes. Sets that
    --- share their meshes differ in their materials.
    local function parts()
        local seen, count = {}, 0
        for _, raw in ipairs(actor:K2_GetComponentsByClass((assert(engine.object("/Script/Engine.MeshComponent"))))) do
            local c = raw.get and raw:get() or raw
            local okM, asset = pcall(function()
                local m
                pcall(function() m = c:GetSkeletalMeshAsset() end)
                if not engine.valid(m) then m = c.StaticMesh end
                return engine.valid(m) and engine.str(m:GetFName()) or nil
            end)
            if okM and asset then
                count = count + 1
                seen[#seen + 1] = asset
                for i = 0, c:GetNumMaterials() - 1 do
                    local m = c:GetMaterial(i)
                    seen[#seen + 1] = engine.valid(m) and engine.str(m:GetFName()) or "-"
                end
            end
        end
        return table.concat(seen, " "), count
    end

    -- What was last asked of the model, by permutation; what it should wear.
    -- A new figure has the default variant on, body and helmet: asked for that
    -- variant again, the engine does nothing, whatever parts came since.
    local on, want = { variant = "default", body = self.body.default, head = self.head.default }, nil
    local waiting, before, looks = false, nil, 0

    --- The next call toward what is wanted: variant, body and head to be on
    --- afterwards, or nil when all of it is.
    local function step()
        if want.variant and on.variant ~= want.variant:lower() then
            -- A variant whose body and helmet are one piece names no head,
            -- and the one worn before stays on.
            return "variant", want.variant, want.variantBody, want.variantHead or on.head
        elseif on.body ~= want.body then
            return "Body", want.body, want.body, on.head
        elseif want.head and on.head ~= want.head then
            return "Head", want.head, on.body, want.head
        elseif on.head and not want.head then
            return "Head", "None", on.body, nil
        end
    end

    local color, colored    -- the player's own, packed; whether one is on

    --- Put the color on what is there, or take it off. The materials of new
    --- parts can come after the parts, so it is safe to ask again.
    function self.paint()
        if waiting then return end
        local painting = paint and (color ~= nil or colored)
        if not (painting or finish) then return end
        for _, raw in ipairs(actor:K2_GetComponentsByClass((assert(engine.object("/Script/Engine.MeshComponent"))))) do
            local c = raw.get and raw:get() or raw
            if engine.valid(c) and painting then paint.component(c, color) end
            if engine.valid(c) and finish then finish(c) end
        end
        if painting then colored = color ~= nil end
    end

    --- The color for what is worn, "#rrggbb" or nil.
    function self.color(hex)
        color = hex and paint and paint.pack(hex) or nil
        self.paint()
    end

    local look
    local function advance()
        local kind, name, body, head = nil, nil, nil, nil
        if want then kind, name, body, head = step() end
        if not kind then return end
        before, looks, waiting = parts(), 0, true
        local o = cleared()
        if kind == "variant" then
            mesh:SetActiveVariant(FName(name), o)
            on.variant = name:lower()
        else
            mesh:SetActivePermutation(FName(kind), FName(name), o)
        end
        on.body, on.head = body, head
        engine.after(LOOK, look)
    end

    function look()
        if not (engine.valid(actor) and engine.valid(mesh)) then waiting = false return end
        looks = looks + 1
        local okP, now = pcall(parts)
        if looks < LOOKS and not (okP and now ~= before) then return engine.after(LOOK, look) end
        waiting = false
        pcall(advance)
        if not waiting then pcall(self.paint) end
        if want and not waiting and landed then landed() end
    end

    --- The set, and a helmet other than its own. False when the model lacks
    --- a part; else the parts arrive in their own time (busy, landed).
    function self.dress(items, set, helmet)
        local body, head = items.permutation(set, self.body, "body"), items.permutation(set, self.head, "head")
        if not body then return false end
        -- A color names a chest and a helmet, not a variant. Where body and
        -- helmet are one piece the model has no head for it.
        local base = set.variant and set or not head and set.set or nil
        if not (head or base and base.variant) then return false end
        local worn = head
        if helmet then
            worn = head and items.permutation(helmet, self.head, "head")
            if not worn then return false end
        end
        local next = { body = body, head = worn }
        if base then
            next.variant = base.variant
            next.variantBody = items.permutation(base, self.body, "body")
            next.variantHead = items.permutation(base, self.head, "head")
        end
        want = next
        if not waiting then advance() end
        return true
    end

    --- Whether parts are still on their way.
    function self.busy() return waiting end

    -- A new figure is already putting on its first armor.
    local _, count = parts()
    if count < 2 then
        before, waiting = parts(), true
        looks = LOOKS - 10      -- an actor without any is not waited for long
        engine.after(LOOK, look)
    end
    return self
end

--- Finds a material's mirrors: the layers of plain metal with next to no
--- roughness and no clear coat over it, as the parameters to soften. The
--- nearest instance that sets a value has it.
local function mirrors(engine, m)
    local layers = {}
    for _ = 1, 8 do
        if not engine.valid(m) or engine.str(m:GetClass():GetFName()) == "Material" then break end
        local values = m.ScalarParameterValues
        for i = 1, #values do
            local info = values[i].ParameterInfo
            local name = engine.str(info.Name)
            if name == "Metallic" or name == "Roughness" or name == "Clearcoat Roughness" then
                local key = info.Association .. "/" .. info.Index
                local layer = layers[key] or { association = info.Association, index = info.Index }
                layers[key] = layer
                if layer[name] == nil then layer[name] = values[i].ParameterValue end
            end
        end
        m = m.Parent
    end
    local found = {}
    for _, l in pairs(layers) do
        if (l.Metallic or 0) >= 0.99 and (l.Roughness or 1) < MIRROR and not l["Clearcoat Roughness"] then
            found[#found + 1] = l
        end
    end
    return found
end

--- What softens the mirrors on a mesh component, for this stage's light.
function Stage.softener(engine)
    local known = {}    -- by the material's name; most have none
    return function(c)
        for i = 0, c:GetNumMaterials() - 1 do
            local m = c:GetMaterial(i)
            if engine.valid(m) then
                local dynamic = engine.str(m:GetClass():GetFName()) == "MaterialInstanceDynamic"
                local base = dynamic and m.Parent or m
                local name = engine.valid(base) and engine.str(base:GetFName()) or ""
                known[name] = known[name] or mirrors(engine, base)
                if #known[name] > 0 and not dynamic then
                    m = c:CreateDynamicMaterialInstance(i, m, FName("MJ_ArmoryVisor"))
                end
                for _, l in ipairs(known[name]) do
                    m:SetScalarParameterValueByInfo(
                        { Name = FName("Roughness"), Association = l.association, Index = l.index }, SOFT)
                end
            end
        end
    end
end

--- deps: { engine, catalog, log, paint }.
function Stage.new(deps)
    local self = {}
    local engine, log = deps.engine, deps.log or function() end
    local valid = engine.valid
    local st            -- the stage that stands, or nil
    local serial = 0    -- what a delayed call was made for
    local out = {}      -- UE4SS keeps every out-parameter table it is given

    local function cleared()
        for k in pairs(out) do out[k] = nil end
        return out
    end

    --- Spawn and record. The spawn's own rotation is not reliable, so the
    --- transform is set after it. `part` names the component that has to be
    --- made movable first: lights and meshes are born fixed in place.
    local function spawn(s, cls, x, y, z, rotation, list, part)
        local a = s.world:SpawnActor(cls, s.at, ZERO)
        assert(valid(a), "could not spawn a stage actor")
        list = list or s.actors
        list[#list + 1] = a
        if part then a[part]:SetMobility(2) end
        a:K2_SetActorLocationAndRotation({ X = s.at.X + x, Y = s.at.Y + y, Z = s.at.Z + z }, rotation or ZERO,
            false, cleared(), true)
        return a
    end

    local function filmed(s, actor)
        if not valid(actor) then return end
        for _, raw in ipairs(actor:K2_GetComponentsByClass(class(engine, "PrimitiveComponent"))) do
            ownLight(raw.get and raw:get() or raw)
        end
        s.camera:ShowOnlyActorComponents(actor, true)
    end

    local function show(s)
        s.camera:ClearShowOnlyComponents()
        for _, a in ipairs(s.scenery) do filmed(s, a) end
        for _, a in ipairs(s.extra) do filmed(s, a) end
        if s.weaponOnly then return end
        for _, a in ipairs(s.held) do filmed(s, a) end
        filmed(s, s.figure)
    end

    local function block(s, x, z, sx, sy, sz, color)
        local a = spawn(s, class(engine, "StaticMeshActor"), x, 0, z, nil, nil, "StaticMeshComponent")
        s.scenery[#s.scenery + 1] = a
        local c = a.StaticMeshComponent
        c:SetStaticMesh((assert(engine.load(CUBE), "no cube")))
        local plain = engine.load(PLAIN)
        if plain then
            local ink = c:CreateDynamicMaterialInstance(0, plain, FName("None"))
            ink:SetVectorParameterValue(FName("Color"), color)
        end
        a:SetActorScale3D({ X = sx, Y = sy, Z = sz })
    end

    local function light(s, spec)
        local math3d = engine.object("/Script/Engine.Default__KismetMathLibrary")
        local from = { X = spec[1], Y = spec[2], Z = spec[3] }
        local rotation = spec.yaw and { Pitch = 0, Yaw = spec.yaw, Roll = 0 }
            or math3d:FindLookAtRotation(from, { X = 0, Y = 0, Z = spec.aim })
        local c = spawn(s, class(engine, "SpotLight"), spec[1], spec[2], spec[3], rotation, nil, "LightComponent").LightComponent
        ownLight(c)
        c:SetIntensity(spec[4])
        c:SetOuterConeAngle(spec.outer or 42)
        c:SetInnerConeAngle(spec.inner or 18)
        c:SetAttenuationRadius(spec.reach or 3000)
        c:SetSourceRadius(spec.size or 30)
        c:SetSoftSourceRadius(spec.size or 30)
        c:SetCastShadows(spec.shadows == true)
        if spec.color then c:SetLightColor(spec.color, true) end
        if spec.specular then c:SetSpecularScale(spec.specular) end
    end

    local function target(s, size)
        local lib = engine.object("/Script/Engine.Default__KismetRenderingLibrary")
        local rt = lib:CreateRenderTarget2D(s.world, size[1], size[2], FORMAT, { R = 0, G = 0, B = 0, A = 1 }, false, false)
        assert(valid(rt), "could not make a render target")
        s.targets[#s.targets + 1] = rt
        return rt
    end

    local function release(s, rt)
        for i = #s.targets, 1, -1 do
            if s.targets[i] == rt then table.remove(s.targets, i) end
        end
        if valid(rt) then
            pcall(function() engine.object("/Script/Engine.Default__KismetRenderingLibrary"):ReleaseRenderTarget2D(rt) end)
        end
    end

    --- As many pixels as the game shows it with: fewer are stretched and
    --- look soft. The screen keeps 16:9 whatever the window is.
    local function viewSize()
        local w, h = engine.viewport()
        if not w then return VIEW end
        local width = math.max(VIEW_LEAST, math.min(VIEW_MOST, math.floor(math.min(w, h * 16 / 9) / 16 + 0.5) * 16))
        return { width, math.floor(width * 9 / 16) }
    end

    local function camera(s)
        local a = spawn(s, class(engine, "SceneCapture2D"), CAMERA.X, CAMERA.Y, CAMERA.Z, { Pitch = -1, Yaw = 180, Roll = 0 })
        local c = a.CaptureComponent2D
        s.camera, s.cameraActor = c, a
        s.view = target(s, viewSize())
        c.bCaptureEveryFrame = false
        c:SetTickableWhenPaused(true)   -- alone in a match, the pause menu stops the game
        c.TextureTarget = s.view    -- also what keeps the target from being collected
        c.FOVAngle = LENS
        c.CaptureSource = 2         -- SCS_FinalColorLDR
        c.PrimitiveRenderMode = 2   -- PRM_UseShowOnlyList
        c.bAlwaysPersistRenderingState = true
        c.PostProcessBlendWeight = 1
        local off = {}
        for i, name in ipairs(WITHOUT) do off[i] = { ShowFlagName = name, Enabled = false } end
        c:SetShowFlagSettings(off)
        local pp = c.PostProcessSettings
        pp.bOverride_AutoExposureMethod, pp.AutoExposureMethod = true, 2   -- AEM_Manual
        pp.bOverride_AutoExposureBias, pp.AutoExposureBias = true, EXPOSURE
        pp.bOverride_AutoExposureApplyPhysicalCameraExposure, pp.AutoExposureApplyPhysicalCameraExposure = true, false
        pp.bOverride_VignetteIntensity, pp.VignetteIntensity = true, 0
        pp.bOverride_BloomIntensity, pp.BloomIntensity = true, BLOOM
    end

    --- Alone in a match, the pause menu stops the game: what stands here
    --- would keep its rest pose, and its parts would not arrive.
    local function awake(actor)
        actor:SetTickableWhenPaused(true)
        for _, raw in ipairs(actor:K2_GetComponentsByClass(class(engine, "ActorComponent"))) do
            local c = raw.get and raw:get() or raw
            if valid(c) then c:SetTickableWhenPaused(true) end
        end
    end

    local function figure(s)
        local a = spawn(s, assert(engine.loadClass(FIGURE), "no Spartan to show"), 0, 0, 0, { Pitch = 0, Yaw = FACING, Roll = 0 })
        s.figure = a
        pcall(awake, a)
        s.wardrobe = Stage.wardrobe(engine, a, deps.catalog, function()
            if st == s and not s.weaponOnly then self.capture() end
        end, deps.paint, Stage.softener(engine))
    end

    -- A held pose, one frame of the rifle idle, and the rifle: the hands are
    -- made for one. The body's mesh may arrive after the figure does.
    local function pose(s)
        for _, raw in ipairs(s.figure:K2_GetComponentsByClass(class(engine, "SkeletalMeshComponent"))) do
            local c = raw.get and raw:get() or raw
            if not s.lead and valid(c:GetSkeletalMeshAsset()) then s.lead = c end
        end
        if not s.lead then return end
        local idle = engine.load(POSE)
        if idle then
            s.lead:PlayAnimation(idle, false)
            s.lead:SetPosition(0, false)
            s.lead:SetPlayRate(0)
        end
        local cls = engine.loadClass(RIFLE)
        if not cls then return end
        local a = spawn(s, cls, 0, 0, 0)
        s.held[#s.held + 1] = a
        pcall(awake, a)
        s.rifle = a:GetComponentByClass((assert(engine.object("/Script/BlamSynchronization.BlamMeshCustomizationComponent"))))
        a:K2_AttachToComponent(s.lead, FName("primary_weapon"), 2, 2, 2, false)
    end

    -- The figure stands without them.
    local function tryPose(s)
        local ok, err = pcall(pose, s)
        if not ok then log("stage pose: " .. tostring(err)) end
    end

    local function dropAll(s)
        for _, list in ipairs({ s.extra, s.actors }) do
            for i = #list, 1, -1 do
                local a = list[i]
                list[i] = nil
                pcall(function() if a:IsValid() then a:K2_DestroyActor() end end)
            end
        end
        for i = #s.targets, 1, -1 do release(s, s.targets[i]) end
    end

    --- Take away everything the stage made. Safe at any time, twice too.
    function self.destroy()
        serial = serial + 1
        local s = st
        st = nil
        if s then dropAll(s) end
    end

    --- Whether the stage stands, in the world the player is in.
    function self.alive()
        return st ~= nil and valid(st.figure) and valid(st.camera) and engine.addressOf(engine.world()) == st.worldId
    end

    --- Build the stage. Returns the render target to show, or nil and why.
    function self.open()
        if self.alive() then return st.view end
        self.destroy()
        local world = engine.world()
        if not world then return nil, "no world" end
        local s = { world = world, worldId = engine.addressOf(world), at = { X = 0, Y = 0, Z = HEIGHT },
            actors = {}, extra = {}, scenery = {}, held = {}, targets = {}, turn = 0,
            zoom = 0, goal = 0, focus = FACE }
        local ok, err = pcall(function()
            camera(s)
            block(s, 0, -51, 40, 40, 1, GROUND)
            block(s, -900, 500, 1, 60, 20, BACKDROP)
            for _, spec in ipairs(LIGHTS) do light(s, spec) end
            figure(s)
        end)
        if not ok then
            dropAll(s)
            log("stage: " .. tostring(err))
            return nil, "The preview could not be built."
        end
        tryPose(s)
        st = s
        return s.view
    end

    function self.target() return st and st.view end

    --- Draw the figure again, now.
    function self.capture()
        if not self.alive() then return false end
        local ok, err = pcall(function()
            show(st)
            if st.turn == 0 then st.camera:CaptureScene() end
        end)
        if not ok then log("capture: " .. tostring(err)) end
        return ok
    end

    -- The rifle's own mesh arrives with its variant, as the figure's does.
    local function skinRifle(s)
        if valid(s.rifle) then s.rifle:SetActiveVariant(FName(s.rifleSkin or "Default"), cleared()) end
    end

    -- A few single looks after a change, as its parts arrive. A newer change
    -- or the stage's end cancels the rest.
    local function settle(step)
        local mine, delay = serial, SETTLE[step] - (SETTLE[step - 1] or 0)
        engine.after(delay, function()
            if mine ~= serial or not self.alive() then return end
            if not st.lead then tryPose(st) pcall(skinRifle, st) end
            pcall(st.wardrobe.paint)
            if not self.capture() then return end
            if SETTLE[step + 1] then settle(step + 1) end
        end)
    end

    local function still()
        if st.turn == 0 then return end
        st.turn, st.camera.bCaptureEveryFrame = 0, false
        if valid(st.motor) then st.motor.RotationRate = ZERO end
    end

    local function dropExtra()
        if #st.extra > 0 then still() end   -- what turned is about to go
        for i = #st.extra, 1, -1 do
            local a = st.extra[i]
            st.extra[i] = nil
            if valid(a) then a:K2_DestroyActor() end
        end
        st.weaponOnly = false
    end

    --- Dress the figure in catalog items: the set, a helmet
    --- other than its own, skins by weapon for the rifle it holds, and a color
    --- of the player's own.
    --- Returns false when the model lacks a part, so that the caller shows
    --- the game's own picture.
    function self.dress(catalog, set, helmet, weapons, color)
        if not self.alive() then return false end
        serial = serial + 1
        local ok, fits = pcall(function()
            dropExtra()
            self.frame()
            local skin = weapons and weapons[RIFLE_OBJECT]
            st.rifleSkin = skin and skin.variant or nil
            skinRifle(st)
            local dressed = st.wardrobe.dress(catalog, set, helmet)
            st.wardrobe.color(color)
            return dressed
        end)
        if not ok then log("dress: " .. tostring(fits)) end
        self.capture()
        settle(1)
        return ok and fits
    end

    --- Another color on what the figure wears.
    function self.color(hex)
        if not self.alive() then return end
        local ok, err = pcall(st.wardrobe.color, hex)
        if not ok then log("color: " .. tostring(err)) end
        self.capture()
    end

    --- Whether the model has a head for this item.
    function self.hasHead(catalog, item)
        return st ~= nil and catalog.permutation(item, st.wardrobe.head, "head") ~= nil
    end

    --- The box around some actors, from the stage's middle; nil when empty.
    local function bounds(actors)
        local low, high
        for _, a in ipairs(actors) do
            local origin, extent = {}, {}
            a:GetActorBounds(false, origin, extent, false)
            origin, extent = origin.Origin or origin, extent.BoxExtent or extent
            if origin.X and (extent.X or 0) > 0 then
                low = low or { X = math.huge, Y = math.huge, Z = math.huge }
                high = high or { X = -math.huge, Y = -math.huge, Z = -math.huge }
                for _, axis in ipairs({ "X", "Y", "Z" }) do
                    low[axis] = math.min(low[axis], origin[axis] - extent[axis])
                    high[axis] = math.max(high[axis], origin[axis] + extent[axis])
                end
            end
        end
        return low, high
    end

    --- A weapon's own origin is its grip: stand it on the stage by its
    --- middle, and remember where that is for the turn.
    local function center(s, body)
        local low, high = bounds(s.extra)
        s.reach = low and math.max(high.X - low.X, high.Y - low.Y, high.Z - low.Z) / 2
        if not low then return end
        local mid = { X = (low.X + high.X) / 2, Y = (low.Y + high.Y) / 2, Z = (low.Z + high.Z) / 2 }
        local at = body:K2_GetActorLocation()
        local dx, dy, dz = mid.X - at.X, mid.Y - at.Y, mid.Z - at.Z
        body:K2_SetActorLocation({ X = s.at.X - dx, Y = s.at.Y - dy, Z = s.at.Z + 100 - dz }, false, cleared(), true)
        s.pivot = { X = dy, Y = -dx, Z = dz }    -- in the body's frame, which faces yaw 90
    end

    --- The shell a weapon wears for shields and camouflage. It carries the
    --- bones its other parts hang on, but is not a part of the skin.
    local function shell(part)
        return part.overlay == true or tostring(part.class):find("BPC_Translucent", 1, true) ~= nil
    end

    local function paint(component, materials)
        for i, m in ipairs(materials or {}) do
            local asset = m.asset and engine.load(m.asset)
            if asset then
                local slot = type(m.slot) == "number" and m.slot or i - 1
                if type(m.slot) == "string" then slot = component:GetMaterialIndex(FName(m.slot)) end
                if slot >= 0 then component:SetMaterial(math.floor(slot), asset) end
            end
        end
    end

    --- A part whose material rests invisible until the weapon is drawn, such
    --- as an energy blade: the game fades its "Final" factors in then.
    local function wake(component)
        for i = 0, component:GetNumMaterials() - 1 do
            local material, asleep, factors = component:GetMaterial(i), false, {}
            pcall(function()
                local values = material.ScalarParameterValues
                for j = 1, #values do
                    local name = engine.str(values[j].ParameterInfo.Name)
                    if name and values[j].ParameterValue == 0 and name:find("^%a* ?Final %a* ?Mult$") then
                        factors[#factors + 1] = name
                        asleep = asleep or name == "Final Opacity Mult"
                    end
                end
            end)
            if asleep then
                local lit = component:CreateDynamicMaterialInstance(i, material, FName("None"))
                for _, name in ipairs(factors) do lit:SetScalarParameterValue(FName(name), 1) end
            end
        end
    end

    --- Show a weapon by itself, from the baked list of its meshes. Returns
    --- false when there is nothing to show.
    function self.weapon(parts)
        if not self.alive() then return false end
        serial = serial + 1
        local ok, made = pcall(function()
            dropExtra()
            still()
            local body
            for _, part in ipairs(parts.skeletal or {}) do
                local asset = part.asset and engine.load(part.asset)
                if asset then
                    local a = spawn(st, class(engine, "SkeletalMeshActor"), 0, 0, 100, { Pitch = 0, Yaw = 90, Roll = 0 }, st.extra,
                        "SkeletalMeshComponent")
                    local c = a.SkeletalMeshComponent
                    c:SetSkeletalMeshAsset(asset)
                    paint(c, part.materials)
                    if shell(part) then c:SetVisibility(false, false) else wake(c) end
                    if body then a:K2_AttachToComponent(body, FName("None"), 2, 2, 2, false) else body = c end
                end
            end
            for _, part in ipairs(parts.static or {}) do
                local asset = part.asset and engine.load(part.asset)
                if asset then
                    local a = spawn(st, class(engine, "StaticMeshActor"), 0, 0, 100, { Pitch = 0, Yaw = 90, Roll = 0 }, st.extra,
                        "StaticMeshComponent")
                    local c = a.StaticMeshComponent
                    c:SetStaticMesh(asset)
                    paint(c, part.materials)
                    if shell(part) then c:SetVisibility(false, false) else wake(c) end
                    if body then
                        a:K2_AttachToComponent(body, FName(part.bone or "None"), 2, 2, 2, false)
                        local l, q, k = part.location or { 0, 0, 0 }, part.rotation or { 0, 0, 0, 1 }, part.scale or { 1, 1, 1 }
                        c:K2_SetRelativeTransform({
                            Translation = { X = l[1], Y = l[2], Z = l[3] },
                            Rotation = { X = q[1], Y = q[2], Z = q[3], W = q[4] },
                            Scale3D = { X = k[1], Y = k[2], Z = k[3] },
                        }, false, cleared(), true)
                    end
                end
            end
            if st.extra[1] then center(st, st.extra[1]) end
            return #st.extra > 0
        end)
        if not ok then
            log("weapon: " .. tostring(made))
            pcall(dropExtra)
        end
        if not (ok and made) then return false end
        st.weaponOnly = true
        self.frame()
        self.capture()
        settle(1)
        return true
    end

    --- Put the camera where the zoom has it: the whole figure or weapon, or
    --- nearer.
    function self.frame()
        if not self.alive() then return end
        pcall(function()
            local distance, side = CAMERA.X + (NEAR - CAMERA.X) * st.zoom, 0
            local height = CAMERA.Z + (st.focus - CAMERA.Z) * st.zoom
            if st.weaponOnly then
                -- Measured as it was put there: turned, its box is another.
                -- The room between the panels: a third of the picture's
                -- width, a little right of its middle.
                height = 100
                distance = 260
                if st.reach then
                    distance = math.min(500, math.max(90, st.reach / (math.tan(math.rad(LENS / 2)) * 0.29)))
                end
                distance = distance * (1 - (1 - WEAPON_NEAR) * st.zoom)
                side = distance * 0.018
            end
            st.distance = distance
            st.cameraActor:K2_SetActorLocationAndRotation({ X = st.at.X + distance, Y = st.at.Y + side, Z = st.at.Z + height },
                { Pitch = st.weaponOnly and 0 or -1, Yaw = 180, Roll = 0 }, false, cleared(), true)
        end)
    end

    --- Turn at `rate` degrees a second; 0 stops, and the camera with it.
    function self.spin(rate)
        if not self.alive() or st.turn == rate then return false end
        local ok, err = pcall(function()
            local subject = st.weaponOnly and st.extra[1] or st.figure
            if not valid(st.motor) or st.motorOf ~= subject then
                if valid(st.motor) then st.motor.RotationRate = ZERO end
                st.motor = subject == st.figure and st.figureMotor or nil
                st.motorOf = subject
            end
            if not valid(st.motor) then
                st.motor = subject:AddComponentByClass(class(engine, "RotatingMovementComponent"), false,
                    { Rotation = { X = 0, Y = 0, Z = 0, W = 1 }, Translation = { X = 0, Y = 0, Z = 0 },
                      Scale3D = { X = 1, Y = 1, Z = 1 } }, false)
                st.motor:SetTickableWhenPaused(true)
                if subject == st.figure then st.figureMotor = st.motor end
                if st.weaponOnly and st.pivot then st.motor.PivotTranslation = st.pivot end
            end
            st.motor.RotationRate = { Pitch = 0, Yaw = rate, Roll = 0 }
            st.camera:SetComponentTickInterval(math.abs(rate) <= SLOW and SLOW_STEP or 0)
            st.camera.bCaptureEveryFrame = rate ~= 0
            st.turn = rate
        end)
        if not ok then
            log("turn: " .. tostring(err))
            pcall(function() st.camera.bCaptureEveryFrame, st.turn = false, 0 end)
        end
        if rate == 0 then self.capture() end
        return ok
    end

    --- Draw the figure as it stands. Nothing new is on it, so what the
    --- camera shows needs no going through.
    local function redraw()
        if st.turn == 0 then st.camera:CaptureScene() end
    end

    local function ease(s)
        engine.after(EASE_MS, function()
            if st ~= s or not s.easing then return end
            if not self.alive() then s.easing = false return end
            s.zoom = s.zoom + (s.goal - s.zoom) * EASE
            if math.abs(s.goal - s.zoom) < 0.004 then s.zoom, s.easing = s.goal, false end
            self.frame()
            pcall(redraw)
            if s.easing then ease(s) end
        end)
    end

    --- Move the camera: 0 shows all of it, 1 is close to the helmet. It gets
    --- there in a few steps, and nothing runs once it has. From all the way
    --- out it goes to the helmet again.
    function self.zoom(to)
        if not self.alive() then return end
        st.goal = math.max(0, math.min(1, to))
        if st.zoom == 0 then st.focus = FACE end
        if st.goal == st.zoom or st.easing then return end
        st.easing = true
        ease(st)
    end

    function self.zoomed() return st and st.goal or 0 end

    --- Turn what stands there by some degrees, about the stage's middle, and
    --- when zoomed in move it by `down`, a share of the picture's height.
    function self.drag(degrees, down)
        if not self.alive() then return false end
        local ok, err = pcall(function()
            still()
            if degrees ~= 0 then
                local subject = st.weaponOnly and st.extra[1] or st.figure
                local at, yaw, turn = subject:K2_GetActorLocation(), subject:K2_GetActorRotation().Yaw, math.rad(degrees)
                local x, y, c, s = at.X - st.at.X, at.Y - st.at.Y, math.cos(turn), math.sin(turn)
                subject:K2_SetActorLocationAndRotation({ X = st.at.X + x * c - y * s, Y = st.at.Y + x * s + y * c, Z = at.Z },
                    { Pitch = 0, Yaw = yaw + degrees, Roll = 0 }, false, cleared(), true)
            end
            if down ~= 0 and st.zoom > 0 and not st.weaponOnly then
                local tall = 2 * st.distance * math.tan(math.rad(LENS / 2)) * 9 / 16
                st.focus = math.max(FEET, math.min(TOP, st.focus + down * tall / st.zoom))
                self.frame()
            end
            redraw()
        end)
        if not ok then log("drag: " .. tostring(err)) end
        return ok
    end

    function self.spinning() return st ~= nil and st.turn ~= 0 end

    --- Face the camera again.
    function self.face()
        if not self.alive() then return end
        self.spin(0)
        pcall(function() st.figure:K2_SetActorRotation({ Pitch = 0, Yaw = FACING, Roll = 0 }, true) end)
        self.capture()
    end

    --- Draw the stage at full size and write it as `file` in `dir`, which
    --- the engine makes if need be. done(true) or done(false, why).
    --- (`looks` counts its own waits for a figure still being dressed.)
    function self.picture(dir, file, done, looks)
        if not self.alive() then return done(false, "There is no preview to take a picture of.") end
        self.spin(0)
        local s, big = st, nil
        if not looks then s.shot = (s.shot or 0) + 1 end
        local shot = s.shot
        looks = looks or 0
        if not s.weaponOnly and s.wardrobe.busy() and looks < PICTURE_LOOKS then
            return engine.after(100, function()
                if st ~= s or not self.alive() or s.shot ~= shot then return done(false, "The preview was closed.") end
                self.picture(dir, file, done, looks + 1)
            end)
        end
        local function back()
            -- A later picture may have the camera by now.
            if s.shot == shot and valid(s.camera) and valid(s.view) then s.camera.TextureTarget = s.view end
            if big then release(s, big) end
        end
        local ok, err = pcall(function()
            show(s)
            big = target(s, PICTURE)
            s.camera.TextureTarget = big
            s.camera:CaptureScene()
        end)
        if not ok then
            pcall(back)
            log("picture: " .. tostring(err))
            return done(false, "The picture could not be made.")
        end
        engine.after(Stage.PICTURE_WAIT, function()
            if st ~= s or not self.alive() or s.shot ~= shot then
                pcall(back)
                return done(false, "The preview was closed.")
            end
            local okE, errE = pcall(function()
                s.camera:CaptureScene()
                engine.object("/Script/Engine.Default__KismetRenderingLibrary"):ExportRenderTarget(s.world, big, dir, file)
            end)
            pcall(back)
            self.capture()
            if not okE then log("picture: " .. tostring(errE)) end
            done(okE, not okE and "The picture could not be written." or nil)
        end)
    end

    --- A picture still being taken is not wanted any more.
    function self.dropPicture()
        if not st then return end
        st.shot = (st.shot or 0) + 1
        if valid(st.camera) and valid(st.view) then st.camera.TextureTarget = st.view end
    end

    return self
end

return Stage
