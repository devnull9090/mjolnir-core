-- The local Oddball actor also carries LevelLoader's flag in CTF and Assault.
-- CU5 can leave the weapon socket at the camera with no arm pose. Play a
-- matching Spartan sequence on temporary arms, leaving the original graph
-- alive and the simulation, pickup and other player's view untouched.
local Grip = {}
local SKULL = { name="Oddball", anim="Skull" }
local FLAG = { name="Flag", anim="EnergySword" }
local PATH = "/Game/Characters/SpartansFP/Weapons/Melee/%s/Animations/A_SpartansFP_%s_first_person_%s"
local IDENTITY = { Translation = { X=0, Y=0, Z=0 }, Rotation = { X=0, Y=0, Z=0, W=1 },
    Scale3D = { X=1, Y=1, Z=1 } }
local function valid(obj) return obj and obj:IsValid() end
local function same(a,b) return valid(a) and valid(b) and a:GetAddress() == b:GetAddress() end
local function name(obj) return obj:GetFName():ToString() end
local function resident(path) return (Grip.resident or StaticFindObject)(path) end

local function clipPath(spec, label)
    local package = PATH:format(spec.anim, spec.anim, label)
    return package .. "." .. package:match("([^/]+)$")
end

-- The soft reference resolves an exact path without scanning the UObject
-- array (over 300 ms for the whole set on a warm Blood Gulch client).
local library
local function resolve(path, load)
    if not valid(library) then library = resident("/Script/Engine.Default__KismetSystemLibrary") end
    local ref = library:Conv_SoftObjPathToSoftObjRef(library:MakeSoftObjectPath(path))
    local obj = library:Conv_SoftObjectReferenceToObject(ref)
    if load and not valid(obj) then obj = library:LoadAsset_Blocking(ref) end
    return obj
end

-- UE4SS handles alone do not survive GC. Keep these assets on rooted,
-- unregistered components in /Engine/Transient, never on a world or pawn.
local transient
local function pin(class, key)
    local obj = resolve("/Engine/Transient." .. key)
    local root = assert(EInternalObjectFlags.RootSet)
    if not valid(obj) then
        if not valid(transient) then
            local outer = FindFirstOf("GameEngine"):GetOuter()
            assert(outer:GetFullName() == "Package /Engine/Transient", "invalid grip pin outer")
            transient = outer
        end
        obj = StaticConstructObject(class, transient, FName(key), EObjectFlags.RF_Transient, root)
    end
    assert(valid(obj) and obj:IsA(class) and obj:HasAnyInternalFlags(root), "no grip pin " .. key)
    return obj
end

local function loadAsset(path)
    local asset = resolve(path, true)
    assert(valid(asset), "missing " .. path)
    return asset
end

local function preload(spec, log)
    local ok, err = pcall(function()
        local class = resident("/Script/Engine.SkeletalMeshComponent")
        assert(valid(class), "missing skeletal mesh class")
        for _, label in ipairs({ "idle", "moving" }) do
            local clip = loadAsset(clipPath(spec, label))
            local holder = pin(class, "MJOLNIR_" .. spec.name .. "_Pin_" .. label)
            holder.AnimationData.AnimToPlay = clip
            assert(same(holder.AnimationData.AnimToPlay, clip), "animation pin did not retain " .. label)
            spec[label] = clip
        end
    end)
    if log then log(spec.name .. " grip: " .. (ok and "retained idle and movement" or tostring(err))) end
    return ok
end

-- A player can choose Mk V Classic even in a team game. Its single LOD
-- is especially conspicuous up close. The detailed FP set shares the same
-- skeleton but needs its own coating and six separate socketed plates.
local CLASSIC = "SK_SpartansFP_MkV_Classic"
local detail
local function preloadArmor()
    local function asset(folder, key)
        return loadAsset("/Game/Characters/" .. folder .. key .. "." .. key)
    end
    local folder = "SpartansFP/Default/Mesh/"
    local class = resident("/Script/Engine.SkeletalMeshComponent")
    local static = resident("/Script/Engine.StaticMeshComponent")
    assert(valid(class) and valid(static), "missing armour component class")
    local set = { mesh=asset(folder, "SK_SpartansFP_Default"), plates={} }
    local arms = pin(class, "MJOLNIR_Grip_Arms")
    arms:SetSkinnedAssetAndUpdate(set.mesh, true)
    assert(same(arms:GetSkinnedAsset(), set.mesh), "failed to retain gloves")
    for i, team in ipairs({ "Red", "Blue" }) do
        local mat = asset("Spartans/Default/Materials/OG_Color/", "MI_Chief_Armor_" .. team)
        arms:SetMaterial(i-1, mat)
        assert(same(arms:GetMaterial(i-1), mat), "failed to retain " .. team .. " coating")
        set[team] = mat
    end
    for _, side in ipairs({ "L", "R" }) do
        for _, part in ipairs({ "Wrist", "ElbowPart2", "ShoulderArmor" }) do
            local key = part .. "_" .. side
            local mesh = asset(folder, "SM_SpartansFP_" .. key .. "_Default")
            local holder = pin(static, "MJOLNIR_Grip_" .. key)
            holder:SetStaticMesh(mesh)
            assert(same(holder.StaticMesh, mesh), "failed to retain " .. key)
            set.plates[#set.plates+1] = { socket=FName(key), mesh=mesh }
        end
    end
    detail = set
end

-- A blocking load from a pickup or movement callback can deadlock the
-- async loader. Run only in the settled frontend. Both grips work without
-- the optional detailed set if a game update changes an asset.
function Grip.preload(log)
    local ball, flag = preload(SKULL, log), preload(FLAG, log)
    local ok, err = pcall(preloadArmor)
    if log then log("Grip armour: " .. (ok and "retained gloves, coatings and plates" or tostring(err))) end
    return ball and flag
end

-- FlagMark already tracks both copies. Only take the one attached to the
-- local pawn's first-person arms. The world pickup and carrier never move.
local function held(actors, pawn)
    if not valid(pawn) then return end
    for i = #actors, 1, -1 do
        local entry = actors[i]
        local actor = entry.actor
        if entry.fp and valid(actor) and not actor.bHidden and same(actor:GetAttachParentActor(), pawn) then
            local root = actor.RootComponent
            local source = valid(root) and root:GetAttachParent()
            if valid(source) and same(source:GetOwner(), pawn) and name(source:GetClass()) == "BPC_FP_SkeletalMesh_C" then
                return actor, source
            end
        end
    end
end

local function unwrap(item)
    return type(item) == "userdata" and item.get and item:get() or item
end

-- The pole is created after the actor. Only take LevelLoader's local pole
-- and its own cloth strips. Leave the hidden skull and world flags alone.
local function flagParts(actor, static)
    if not valid(static) then return end
    local pole, parts = nil, {}
    for _, item in ipairs(actor:K2_GetComponentsByClass(static) or {}) do
        local c = unwrap(item)
        if valid(c) and valid(c.StaticMesh) then
            parts[#parts+1] = c
            if name(c.StaticMesh) == "SM_CE_Flag" and same(c:GetAttachParent(), actor.RootComponent) then
                pole = c
            end
        end
    end
    if not pole then return end
    local render = {}
    for _, c in ipairs(parts) do
        if same(c,pole) or same(c:GetAttachParent(), pole) then
            render[#render+1] = { comp=c, primitive=c.FirstPersonPrimitiveType }
        end
    end
    return pole, render
end

-- CE's lit terrain can be bright while the first-person meshes in the
-- same room are silhouettes. Channel 0 lights actors, 1 lights terrain.
-- A short, shadowless fill on 2 reaches just the grip. Inverse exposure
-- keeps the same fill across maps without updating it each frame.
local function removeFill(rig)
    if not rig.light then return end
    local light = rig.light
    rig.light = nil
    pcall(function() if valid(light) then light:K2_DestroyComponent(light) end end)
    for _, c in ipairs(rig.borrowed) do
        pcall(function()
            if valid(c) then
                local channels = c.LightingChannels
                c:SetLightingChannels(channels.bChannel0, channels.bChannel1, false)
            end
        end)
    end
end

local function receiveFill(rig, c, borrowed)
    local channels = c.LightingChannels
    if channels.bChannel2 then return end
    if borrowed then rig.borrowed[#rig.borrowed+1] = c end
    c:SetLightingChannels(channels.bChannel0, channels.bChannel1, true)
end

-- SK_Skull animates a socket. Its visible SM_Skull arrived two frames
-- later on both CU5 machines. Inspect just the local actor during equip.
local function lightSkull(rig)
    for _, item in ipairs(rig.actor:K2_GetComponentsByClass(rig.static) or {}) do
        local c = unwrap(item)
        if valid(c) and valid(c.StaticMesh) and name(c.StaticMesh) == "SM_Skull"
            and same(c:GetAttachParent(), rig.body) then
            receiveFill(rig, c, true)
            return true
        end
    end
end

local function addFill(rig, visible)
    local light = rig.pawn:AddComponentByClass(rig.lightClass, true, IDENTITY, false)
    assert(valid(light), "no first-person fill")
    rig.light, rig.borrowed = light, {}
    light:SetVisibility(false, false)
    light:SetLightingChannels(false, false, true)
    light:SetCastShadows(false)
    light:SetIndirectLightingIntensity(0)
    light:SetAffectTranslucentLighting(false)
    light:SetVolumetricScatteringIntensity(0)
    light:SetInverseExposureBlend(1)
    light:SetIntensity(76)
    light:SetAttenuationRadius(130)
    light:SetSourceRadius(10)
    light:SetLightColor({ R=.78, G=.88, B=1, A=1 }, true)
    light:SetSpecularScale(.26)
    assert(light:K2_AttachToComponent(rig.source, FName("None"), 2, 2, 2, false) ~= false)
    light:K2_SetRelativeLocationAndRotation({ X=-6, Y=-5, Z=22 }, { Pitch=0, Yaw=0, Roll=0 }, false, {}, false)

    receiveFill(rig, visible)
    if rig.render then receiveFill(rig, rig.body, true) end -- pole only, cloth is self-lit
    for _, part in ipairs(rig.plates) do receiveFill(rig, part.comp, part.original) end
    light:SetVisibility(true, false)
end

local function restore(rig)
    if not rig then return end
    removeFill(rig)
    -- Pooled weapons may already have been reparented by the game.
    pcall(function()
        local body = rig.body
        if valid(body) and valid(rig.root) and same(body:GetAttachParent(), rig.pose or rig.arms) then
            body:K2_AttachToComponent(rig.root, rig.socket, 2, 2, 2, false)
            body:K2_SetRelativeLocationAndRotation(rig.at, rig.rotation, false, {}, false)
            body:SetRelativeScale3D(rig.scale)
        end
    end)
    if rig.render then
        for _, part in ipairs(rig.render) do
            pcall(function()
                if valid(part.comp) then
                    part.comp:SetFirstPersonPrimitiveType(part.primitive)
                    if part.hidden then part.comp:SetVisibility(true,false) end
                end
            end)
        end
    end
    for _, plate in ipairs(rig.plates) do
        pcall(function()
            local c = plate.comp
            if not valid(c) then return end
            if not plate.original then
                c:K2_DestroyComponent(c)
            elseif valid(rig.source) and same(c:GetAttachParent(), rig.pose or rig.arms) then
                c:K2_AttachToComponent(rig.source, plate.original, 0, 0, 0, false)
            end
        end)
    end
    pcall(function()
        if rig.hidden and valid(rig.source) and same(rig.source:GetOwner(), rig.pawn) then
            rig.source:SetVisibility(true, false)
        end
    end)
    pcall(function() if valid(rig.pose) then rig.pose:K2_DestroyComponent(rig.pose) end end)
    pcall(function() if valid(rig.arms) then rig.arms:K2_DestroyComponent(rig.arms) end end)
end

local function component(rig, class, key)
    local c = rig.pawn:AddComponentByClass(class, true, IDENTITY, false)
    assert(valid(c), "could not create grip component")
    if key then rig[key] = c else rig.plates[#rig.plates+1] = { comp=c } end
    c:SetVisibility(false, false)
    c:SetCollisionEnabled(0)
    c:SetCastShadow(false)
    c:SetOnlyOwnerSee(true)
    c:SetFirstPersonPrimitiveType(rig.source.FirstPersonPrimitiveType)
    return c
end

local function makeArms(rig, key, class)
    local src = rig.source
    local arms = component(rig, class, key)
    local mesh = rig.coating and detail.mesh or rig.mesh
    arms:SetSkinnedAssetAndUpdate(mesh, true)
    arms:SetCollisionEnabled(0)
    if rig.coating then
        assert(same(arms:GetSkinnedAsset(), mesh), "failed to fit gloves")
        arms:SetMaterial(0, rig.coating)
    else
        for i = 0, src:GetNumMaterials()-1 do arms:SetMaterial(i, src:GetMaterial(i)) end
    end
    assert(arms:K2_AttachToComponent(src, FName("None"), 2, 2, 2, false) ~= false)
    return arms
end

-- Native armour pieces are separate children of the equipped arms. Keep
-- their authored socket offsets and material instances. On Classic
-- there are no plates to move, so create owner-only ones with the gloves.
local function fitPlates(rig, visible)
    if rig.coating then
        for _, part in ipairs(detail.plates) do
            assert(valid(part.mesh) and visible:DoesSocketExist(part.socket), "missing grip plate or socket")
            local c = component(rig, rig.static)
            assert(c:SetStaticMesh(part.mesh) ~= false, "failed to fit armour")
            c:SetCollisionEnabled(0)
            c:SetMaterial(0, rig.coating)
            assert(c:K2_AttachToComponent(visible, part.socket, 2, 2, 2, false) ~= false)
            c:SetVisibility(true, false)
        end
    elseif valid(rig.static) and name(rig.mesh) ~= CLASSIC then
        for _, item in ipairs(rig.pawn:K2_GetComponentsByClass(rig.static) or {}) do
            local c = unwrap(item)
            if valid(c) and name(c:GetClass()) == "BPC_FP_StaticMesh_C" and same(c:GetAttachParent(), rig.source)
                and c:IsVisible() and not c.bHiddenInGame and valid(c.StaticMesh) then
                local socket = c:GetAttachSocketName()
                if visible:DoesSocketExist(socket) and c:K2_AttachToComponent(visible, socket, 0, 0, 0, false) ~= false then
                    rig.plates[#rig.plates+1] = { comp=c, original=socket }
                end
            end
        end
    end
end

local function prepare(rig, idle, now)
    local body = rig.body
    local arms = makeArms(rig, "arms", rig.class)
    assert(arms:DoesSocketExist(FName("PrimaryWeapon")), "no primary weapon socket")
    arms:PlayAnimation(idle, true)
    assert(arms:IsPlaying(), "grip animation did not start")

    -- Move only the render component, preserving its children and materials.
    rig.socket = body:GetAttachSocketName()
    local at, rotation, scale = body.RelativeLocation, body.RelativeRotation, body.RelativeScale3D
    rig.at = { X=at.X, Y=at.Y, Z=at.Z }
    rig.rotation = { Pitch=rotation.Pitch, Yaw=rotation.Yaw, Roll=rotation.Roll }
    rig.scale = { X=scale.X, Y=scale.Y, Z=scale.Z }
    if rig.render then
        -- Hide just the fallback pole while the native animation evaluates.
        rig.deadline = now + 0.35
        for _, part in ipairs(rig.render) do
            if part.comp:IsVisible() then
                part.hidden = true
                part.comp:SetVisibility(false,false)
            end
        end
    end
end

local function bind(rig, flag)
    local src, body = rig.source, rig.body
    if flag then
        local pose = makeArms(rig,"pose",flag.class)
        flag.attach(pose,rig.arms,body)
        for _, part in ipairs(rig.render) do
            part.comp:SetFirstPersonPrimitiveType(src.FirstPersonPrimitiveType)
            if part.hidden then
                part.comp:SetVisibility(true,false)
                part.hidden = false
            end
        end
        rig.deadline = nil
    else
        assert(body:K2_AttachToComponent(rig.arms, FName("PrimaryWeapon"), 2, 2, 2, false) ~= false)
        local rot = rig.root.RelativeRotation
        body:K2_SetRelativeLocationAndRotation(IDENTITY.Translation,
            { Pitch=rot.Pitch, Yaw=rot.Yaw, Roll=rot.Roll }, false, {}, false)
    end
    local visible = rig.pose or rig.arms
    fitPlates(rig, visible)
    -- A missing lighting feature should never interrupt a pickup.
    if valid(rig.lightClass) and not pcall(addFill, rig, visible) then removeFill(rig) end
    visible:SetVisibility(true, false)
    if src:IsVisible() then
        rig.hidden = true
        src:SetVisibility(false, false)
    end
end

function Grip.new(log, flagPose)
    local spec = flagPose and FLAG or SKULL
    local flag = flagPose and flagPose.new(resident)
    local self, active, placeholder = {}
    local retryAt, warned, fallback = 0, false, false
    local class = resident("/Script/Engine.SkeletalMeshComponent")
    local static = resident("/Script/Engine.StaticMeshComponent")
    local lightClass = resident("/Script/Engine.PointLightComponent")
    -- A direct join can skip the frontend. Only use clips already resident
    -- in that case, without depending on a working menu asset loader.
    local idle = valid(spec.idle) and spec.idle or resident(clipPath(spec, "idle"))
    local moving = valid(spec.moving) and spec.moving or resident(clipPath(spec, "moving"))

    -- LevelLoader waits for team colours before dressing this actor. Hide
    -- only the local placeholder for that short interval. If dressing fails,
    -- return visibility unless the loader already hid it in game.
    local function releasePlaceholder()
        local body = placeholder
        placeholder = nil
        if valid(body) and not body.bHiddenInGame then body:SetVisibility(true,false) end
    end

    function self.stop()
        restore(active)
        if placeholder then pcall(releasePlaceholder) end
        active, self.pending, self.settle, self.carrying = nil, false, nil, false
    end

    local function update(now, pc, actors)
        if not pc:IsLocalController() then return end
        local pawn = pc.Pawn
        local actor, src = held(actors, pawn)
        if placeholder and (not actor or now >= self.settle) then releasePlaceholder() end
        local parent = active and (active.deadline and active.root or active.pose or active.arms)
        if active and not (same(active.actor, actor) and same(active.source, src)
            and valid(active.arms) and valid(active.body) and same(active.body:GetAttachParent(), parent)
            and same(src:GetSkinnedAsset(), active.mesh) and active.team == self.team) then
            self.stop()
        end
        self.carrying = actor ~= nil
        if not actor then return end
        if not active then
            if now < retryAt then return end
            -- If a native animation already places the weapon away from the
            -- eye, leave it alone. This also covers a future game-side fix.
            local eye, at = src:K2_GetComponentLocation(), actor:K2_GetActorLocation()
            if (eye.X-at.X)^2 + (eye.Y-at.Y)^2 + (eye.Z-at.Z)^2 > 100 then return end
            if not valid(class) or not valid(idle) then return end
            local mesh = src:GetSkinnedAsset()
            if not valid(mesh) then return end
            local body, render
            if spec == FLAG then
                if not valid(flag.class) then return end
                body, render = flagParts(actor, static)
                if not body then
                    if self.settle and now < self.settle then
                        -- CU5 sets the mesh visible again on equip even if
                        -- the first frame already hid it. Check the short
                        -- handoff window until LevelLoader has the pole.
                        local temp = actor:GetComponentByClass(class)
                        if valid(temp) and temp:IsVisible() and not temp.bHiddenInGame
                            and valid(temp:GetSkinnedAsset()) and name(temp:GetSkinnedAsset()) == "SK_Skull" then
                            placeholder = temp
                            temp:SetVisibility(false,false)
                        end
                    end
                    return
                end
                -- The loader owns the hidden skull once the pole exists.
                placeholder = nil
            else
                body = actor:GetComponentByClass(class)
                if not (valid(body) and same(body:GetAttachParent(), actor.RootComponent)) then return end
                if not (valid(body:GetSkinnedAsset()) and name(body:GetSkinnedAsset()) == "SK_Skull") then return end
            end
            assert(same(mesh.Skeleton, idle.Skeleton), "no compatible Spartan grip animation")
            active = { actor=actor, source=src, body=body, root=actor.RootComponent, pawn=pawn,
                mesh=mesh, class=class, walking=false, render=render, static=static, plates={}, team=self.team,
                lightClass=lightClass }
            if not fallback and detail and name(mesh) == CLASSIC and valid(detail[self.team])
                and valid(detail.mesh) and same(detail.mesh.Skeleton, mesh.Skeleton) then
                active.coating = detail[self.team]
            end
            prepare(active, idle, now)
            if not flag then
                bind(active)
                if active.light then active.skullUntil = now + 0.35 end
            end
        end
        if active.deadline then
            if not flag.ready(active.arms) then
                assert(now < active.deadline, "flag animation did not evaluate")
                return
            end
            bind(active, flag)
        end
        if active.skullUntil then
            local ok, found = pcall(lightSkull, active)
            if not ok or found or now >= active.skullUntil then active.skullUntil = nil end
        end
        -- Blam moves the pawn directly. GetVelocity() stays zero even at
        -- full speed. Sample the pawn, not the camera or the bobbing hands.
        local at = pawn:K2_GetActorLocation()
        local dt = now - (active.sample or now)
        if active.sample and dt < 0.025 then return end
        local dx, dy = at.X - (active.x or at.X), at.Y - (active.y or at.Y)
        active.sample, active.x, active.y = now, at.X, at.Y
        local distance2 = dx*dx + dy*dy
        local walking = dt > 0 and dt < 0.5 and distance2 < (2400*dt)^2
            and distance2 > ((active.walking and 20 or 45)*dt)^2
        if walking ~= active.walking then
            local clip = walking and moving or idle
            if valid(clip) then
                active.arms:PlayAnimation(clip, true)
                active.walking = walking
            end
        end
    end

    function self.tick(now, pc, actors, spawned)
        -- The first notification can precede the pawn attachment for
        -- either objective. Retry briefly instead of waiting a HUD tick.
        if spawned then self.settle = now + 0.2 end
        local ok, err = pcall(update, now, pc, actors)
        if not ok and active and active.coating then
            -- Roll back every partial component before trying the original
            -- equipped arms. A missing plate must not cost the player a grip.
            self.stop()
            fallback = true
            if log then log(spec.name .. " grip: using equipped arms after " .. tostring(err)) end
            ok, err = pcall(update, now, pc, actors)
        end
        self.pending = active and (active.deadline ~= nil or active.skullUntil ~= nil)
            or (not active and self.settle and now < self.settle)
        if not ok then
            self.stop()
            retryAt = now + 2
            if not warned and log then log(spec.name .. " grip: " .. tostring(err)) end
            warned = true
        end
    end
    return self
end

return Grip
