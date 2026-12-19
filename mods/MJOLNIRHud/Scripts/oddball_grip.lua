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

local function clipPath(spec, label)
    local package = PATH:format(spec.anim, spec.anim, label)
    return package .. "." .. package:match("([^/]+)$")
end

-- A Lua handle is weak. On a late pickup the GC can already have freed
-- idle, and flushing a synchronous load from the frame hook can deadlock
-- the async loader. Retain each clip in a UPROPERTY, as class_lifetime.lua
-- does for UI classes. These pins have no mesh, owner, world or tick.
local function retain(spec, label, outer, class)
    local path = clipPath(spec, label)
    local clip = StaticFindObject(path)
    if not valid(clip) then
        local lib = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
        clip = lib:LoadAsset_Blocking(lib:Conv_SoftObjPathToSoftObjRef(lib:MakeSoftObjectPath(path)))
    end
    assert(valid(clip), "missing " .. spec.anim .. " " .. label)
    local key = "MJOLNIR_" .. spec.name .. "_Pin_" .. label
    local pin = StaticFindObject("/Engine/Transient." .. key)
    local root = assert(EInternalObjectFlags.RootSet)
    if not valid(pin) then
        pin = StaticConstructObject(class, outer, FName(key), EObjectFlags.RF_Transient, root)
    end
    assert(valid(pin) and pin:IsA(class) and pin:HasAnyInternalFlags(root), "no animation pin")
    pin.AnimationData.AnimToPlay = clip
    assert(same(pin.AnimationData.AnimToPlay, clip), "animation pin did not retain " .. label)
end

-- Called only by the settled frontend's preload pass, never during a match.
local function preload(spec, log)
    local ok, err = pcall(function()
        local outer = FindFirstOf("GameEngine"):GetOuter()
        assert(outer:GetFullName() == "Package /Engine/Transient", "invalid animation pin outer")
        local class = StaticFindObject("/Script/Engine.SkeletalMeshComponent")
        assert(valid(class), "missing skeletal mesh class")
        retain(spec, "idle", outer, class)
        retain(spec, "moving", outer, class)
    end)
    if log then log(spec.name .. " grip: " .. (ok and "retained idle and movement" or tostring(err))) end
    return ok
end

function Grip.preload(log)
    local ball, flag = preload(SKULL, log), preload(FLAG, log)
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

-- The pole is created after the actor. Only take LevelLoader's local pole
-- and its own cloth strips. Leave the hidden skull and world flags alone.
local function flagParts(actor, static)
    if not valid(static) then return end
    local pole, parts = nil, {}
    for _, item in ipairs(actor:K2_GetComponentsByClass(static) or {}) do
        local c = type(item) == "userdata" and item.get and item:get() or item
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

local function restore(rig)
    if not rig then return end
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
    pcall(function()
        if rig.hidden and valid(rig.source) and same(rig.source:GetOwner(), rig.pawn) then
            rig.source:SetVisibility(true, false)
        end
    end)
    pcall(function() if valid(rig.pose) then rig.pose:K2_DestroyComponent(rig.pose) end end)
    pcall(function() if valid(rig.arms) then rig.arms:K2_DestroyComponent(rig.arms) end end)
end

local function makeArms(rig, key, class)
    local src = rig.source
    local arms = rig.pawn:AddComponentByClass(class, true, IDENTITY, false)
    assert(valid(arms), "could not create first-person arms")
    rig[key] = arms
    arms:SetVisibility(false, false)
    arms:SetCollisionEnabled(0)
    arms:SetCastShadow(false)
    arms:SetOnlyOwnerSee(true)
    arms:SetFirstPersonPrimitiveType(src.FirstPersonPrimitiveType)
    arms:SetSkinnedAssetAndUpdate(rig.mesh, true)
    arms:SetCollisionEnabled(0)
    for i = 0, src:GetNumMaterials()-1 do arms:SetMaterial(i, src:GetMaterial(i)) end
    assert(arms:K2_AttachToComponent(src, FName("None"), 2, 2, 2, false) ~= false)
    return arms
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
    visible:SetVisibility(true, false)
    if src:IsVisible() then
        rig.hidden = true
        src:SetVisibility(false, false)
    end
end

function Grip.new(log, flagPose)
    local spec = flagPose and FLAG or SKULL
    local flag = flagPose and flagPose.new()
    local self, active, placeholder = {}
    local retryAt, warned = 0, false
    local class = StaticFindObject("/Script/Engine.SkeletalMeshComponent")
    local static = spec == FLAG and StaticFindObject("/Script/Engine.StaticMeshComponent")
    local idle = StaticFindObject(clipPath(spec, "idle"))
    local moving = StaticFindObject(clipPath(spec, "moving"))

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
            and same(src:GetSkinnedAsset(), active.mesh)) then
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
                mesh=mesh, class=class, walking=false, render=render }
            prepare(active, idle, now)
            if not flag then bind(active) end
        end
        if active.deadline then
            if not flag.ready(active.arms) then
                assert(now < active.deadline, "flag animation did not evaluate")
                return
            end
            bind(active, flag)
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
        -- The loader adds the pole shortly after the FP actor appears.
        -- Retry during that small window only, then use normal HUD updates.
        if spawned and flag then self.settle = now + 0.2 end
        local ok, err = pcall(update, now, pc, actors)
        self.pending = active and active.deadline ~= nil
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
