-- MJOLNIR Forge: pooled, zero-allocation Unreal boundary shape visualizer.
--
-- Displays the targeted or held Forge object's boundary volume (Sphere,
-- Cylinder, Box) as a translucent, non-colliding holographic actor in Unreal
-- while in Monitor mode. The Blam simulation never sees these actors, and
-- pooled actors are simply hidden when inactive (never respawned per tick,
-- never inspected across map travel).

local Shapes = {}

Shapes.CM_PER_WU = 304.8
Shapes.MIN_SCALE = 0.05

local BASIC_MESHES = {
    sphere = "/Engine/BasicShapes/Sphere.Sphere",
    cylinder = "/Engine/BasicShapes/Cylinder.Cylinder",
    box = "/Engine/BasicShapes/Cube.Cube",
}

-- 3D-safe translucent holographic plasma (never M_KOTH_Field, which masks -X
-- for 2D vertical plane strips).
local PLASMA_MASTERS = {
    "/Game/MJOLNIR/CETrial/M_CE_Plasma.M_CE_Plasma",
    "/Game/MJOLNIR/CE/M_CE_Plasma.M_CE_Plasma",
}
local FALLBACK_MATERIAL = "/Engine/BasicShapes/BasicShapeMaterial.BasicShapeMaterial"

local TEAM_COLORS = {
    red     = { para = { 1.00, 0.25, 0.22 }, perp = { 0.85, 0.08, 0.06 } },
    blue    = { para = { 0.30, 0.62, 1.00 }, perp = { 0.10, 0.30, 0.95 } },
    green   = { para = { 0.32, 0.95, 0.45 }, perp = { 0.10, 0.65, 0.18 } },
    orange  = { para = { 1.00, 0.58, 0.18 }, perp = { 0.90, 0.35, 0.04 } },
    purple  = { para = { 0.78, 0.35, 1.00 }, perp = { 0.48, 0.10, 0.85 } },
    gold    = { para = { 1.00, 0.84, 0.28 }, perp = { 0.88, 0.60, 0.05 } },
    brown   = { para = { 0.72, 0.48, 0.30 }, perp = { 0.48, 0.28, 0.14 } },
    pink    = { para = { 1.00, 0.48, 0.78 }, perp = { 0.88, 0.22, 0.58 } },
    neutral = { para = { 0.46, 0.85, 1.00 }, perp = { 0.12, 0.60, 0.90 } },
    none    = { para = { 0.75, 0.85, 0.92 }, perp = { 0.45, 0.58, 0.68 } },
}

local MOVABLE = 2
local NO_COLLISION = 0

local function parseTriple(str)
    if type(str) ~= "string" then return nil end
    local a, b, c = str:match("^%s*([%-%d%.eE+]+)%s*,%s*([%-%d%.eE+]+)%s*,%s*([%-%d%.eE+]+)%s*$")
    local x, y, z = tonumber(a), tonumber(b), tonumber(c)
    if not (x and y and z) then return nil end
    return x, y, z
end

local function num(v, fallback)
    local n = tonumber(v)
    if n == nil or n ~= n then return fallback end
    return n
end

local function clamp(v, lo, hi)
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

--- Reconstruct the Blam orthonormal basis `(fwd, left, up)` from `(yaw, pitch, roll)`
--- degrees, mirroring CU4 `0x256d30` / `forge_basis_from_euler`, convert to Unreal's
--- left-handed frame `(X_u = X_b, Y_u = -Y_b, Z_u = Z_b)`, and extract the exact
--- Unreal `FRotator { Pitch, Yaw, Roll }` (degrees) and Unreal `up` vector.
function Shapes.blamEulerToUnreal(yawDeg, pitchDeg, rollDeg)
    local yr = math.rad(yawDeg or 0)
    local pr = math.rad(pitchDeg or 0)
    local rr = math.rad(rollDeg or 0)
    local sy, cy = math.sin(yr), math.cos(yr)
    local sp, cp = math.sin(pr), math.cos(pr)
    local sr, cr = math.sin(rr), math.cos(rr)

    -- Blam basis (forge_basis_from_euler: R = Rx(+r) * Ry(-p) * Rz(+y))
    local fx = cy * cp
    local fy = cr * sy - cy * sp * sr
    local fz = sr * sy + cy * sp * cr
    local ux = -sp
    local uy = -cp * sr
    local uz = cp * cr

    -- Convert forward and up into Unreal left-handed coordinates (Y_u = -Y_b).
    local x0, x1, x2 = fx, -fy, fz
    local z0, z1, z2 = ux, -uy, uz
    -- Unreal right axis Y_u = Z_u x X_u (matches -left_u).
    local y0 = z1 * x2 - z2 * x1
    local y1 = z2 * x0 - z0 * x2
    local y2 = z0 * x1 - z1 * x0

    -- Extract UE FRotator matching FRotationTranslationMatrix(Pitch, Yaw, Roll):
    --   X_u = (CP*CY, CP*SY, SP)
    --   Y_u = (SR*SP*CY - CR*SY, SR*SP*SY + CR*CY, -SR*CP)
    --   Z_u = (-(CR*SP*CY + SR*SY), CY*SR - CR*SP*SY, CR*CP)
    local pitchRad = math.asin(clamp(x2, -1.0, 1.0))
    local yawRad, rollRad
    if math.abs(x2) >= 0.999999 then
        rollRad = 0.0
        yawRad = math.atan(-y0, y1)
    else
        yawRad = math.atan(x1, x0)
        rollRad = math.atan(-y2, z2)
    end

    return {
        Pitch = math.deg(pitchRad),
        Yaw = math.deg(yawRad),
        Roll = math.deg(rollRad),
    }, { X = z0, Y = z1, Z = z2 }
end

--- Team tint table `{ para = {r,g,b}, perp = {r,g,b} }` for a state's team.
function Shapes.teamColor(teamName)
    return TEAM_COLORS[string.lower(tostring(teamName or "neutral"))] or TEAM_COLORS.neutral
end

--- Compute the Unreal actor transform for `state`'s active boundary shape.
--- Returns `{ kind, location = {X,Y,Z}, rotation = {Pitch,Yaw,Roll}, scale = {X,Y,Z}, color }` or `nil` when hidden.
function Shapes.computeTransform(state)
    if type(state) ~= "table" then return nil end
    if state.forge ~= "1" or state.editing ~= "1" then return nil end
    local kind = state.shape_type
    if kind ~= "sphere" and kind ~= "cylinder" and kind ~= "box" then return nil end

    local bx, by, bz = parseTriple(state.target_pos_wu)
    if not bx then
        local mx, my, mz = parseTriple(state.target_pos)
        if not mx then return nil end
        bx, by, bz = mx / 3.048, my / 3.048, mz / 3.048
    end

    local yawDeg, pitchDeg, rollDeg = parseTriple(state.target_rot)
    local rot, upU = Shapes.blamEulerToUnreal(yawDeg or 0, pitchDeg or 0, rollDeg or 0)

    local w = clamp(num(state.shape_w, 0), 0, 200)
    local l = clamp(num(state.shape_l, 0), 0, 200)
    local top = clamp(num(state.shape_top, 0), 0, 200)
    local bot = clamp(num(state.shape_bot, 0), 0, 200)

    -- Blam (+X fwd, +Y left, +Z up) -> Unreal (+X fwd, +Y right = -Y_b, +Z up).
    local ux = bx * Shapes.CM_PER_WU
    local uy = -by * Shapes.CM_PER_WU
    local uz = bz * Shapes.CM_PER_WU

    local sx, syScale, sz
    if kind == "sphere" then
        local dia = math.max(Shapes.MIN_SCALE, (2.0 * w * Shapes.CM_PER_WU) / 100.0)
        sx, syScale, sz = dia, dia, dia
    elseif kind == "cylinder" then
        local dia = math.max(Shapes.MIN_SCALE, (2.0 * w * Shapes.CM_PER_WU) / 100.0)
        local h = math.max(Shapes.MIN_SCALE, ((top + bot) * Shapes.CM_PER_WU) / 100.0)
        sx, syScale, sz = dia, dia, h
        local offCm = ((top - bot) * 0.5) * Shapes.CM_PER_WU
        ux = ux + upU.X * offCm
        uy = uy + upU.Y * offCm
        uz = uz + upU.Z * offCm
    else -- box
        sx = math.max(Shapes.MIN_SCALE, (w * Shapes.CM_PER_WU) / 100.0)
        syScale = math.max(Shapes.MIN_SCALE, (l * Shapes.CM_PER_WU) / 100.0)
        sz = math.max(Shapes.MIN_SCALE, ((top + bot) * Shapes.CM_PER_WU) / 100.0)
        local offCm = ((top - bot) * 0.5) * Shapes.CM_PER_WU
        ux = ux + upU.X * offCm
        uy = uy + upU.Y * offCm
        uz = uz + upU.Z * offCm
    end

    return {
        kind = kind,
        location = { X = ux, Y = uy, Z = uz },
        rotation = rot,
        scale = { X = sx, Y = syScale, Z = sz },
        color = Shapes.teamColor(state.team),
    }
end

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v == true
end

local function defaultEngineAdapter(logFn)
    local nativeObjects = {}
    local engine = nil
    local hit = {}
    local reported = {}

    local function report(key, msg)
        if reported[key] then return end
        reported[key] = true
        if logFn then logFn("shapes: " .. msg) end
    end

    local function nativeObj(path)
        local kept = nativeObjects[path]
        if valid(kept) then return kept end
        local ok, obj = pcall(StaticFindObject, path)
        if ok and valid(obj) then nativeObjects[path] = obj; return obj end
        return nil
    end

    local function loadAsset(path)
        local ksl = nativeObj("/Script/Engine.Default__KismetSystemLibrary")
        if not ksl then return nil end
        local ok, asset = pcall(function()
            return ksl:LoadAsset_Blocking(ksl:Conv_SoftObjPathToSoftObjRef(ksl:MakeSoftObjectPath(path)))
        end)
        return (ok and valid(asset)) and asset or nil
    end

    local function currentWorld()
        if not valid(engine) then
            local ok, e = pcall(FindFirstOf, "GameEngine")
            if ok and valid(e) then engine = e else return nil end
        end
        local ok, w = pcall(function()
            local pc = engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
            return valid(pc) and pc:GetWorld() or nil
        end)
        return (ok and valid(w)) and w or nil
    end

    local function createMaterial(world)
        local ml = nativeObj("/Script/Engine.Default__KismetMaterialLibrary")
        if not ml then return nil, "none" end
        for _, path in ipairs(PLASMA_MASTERS) do
            local plasma = loadAsset(path)
            if plasma then
                local ok, mid = pcall(function()
                    local m = ml:CreateDynamicMaterialInstance(world, plasma, FName("MJOLNIRForgeShape"), 0)
                    if valid(m) then
                        m:SetVectorParameterValue(FName("PlasmaBrightness"), { R = 0.35, G = 0, B = 0, A = 0 })
                        m:SetVectorParameterValue(FName("PlasmaNoiseA"), { R = 0.35, G = 4, B = 0, A = 0 })
                        m:SetVectorParameterValue(FName("PlasmaNoiseB"), { R = 0.25, G = -6, B = 0, A = 0 })
                    end
                    return m
                end)
                if ok and valid(mid) then return mid, "plasma" end
            end
        end
        local basic = loadAsset(FALLBACK_MATERIAL)
        if basic then
            local ok, mid = pcall(function()
                return ml:CreateDynamicMaterialInstance(world, basic, FName("MJOLNIRForgeShape"), 0)
            end)
            if ok and valid(mid) then return mid, "basic" end
        end
        return nil, "none"
    end

    return {
        world = currentWorld,
        worldKey = function(w) return w:GetFullName() .. ":" .. tostring(w:GetAddress()) end,
        valid = valid,
        createMaterial = createMaterial,
        spawn = function(world, kind, mid)
            local cls = nativeObj("/Script/Engine.StaticMeshActor")
            local mesh = loadAsset(BASIC_MESHES[kind])
            if not (cls and mesh) then
                report("mesh_" .. kind, "missing StaticMeshActor or " .. tostring(BASIC_MESHES[kind]))
                return nil
            end
            local ok, actor = pcall(function()
                local a = world:SpawnActor(cls, { X = 0, Y = 0, Z = 0 }, { Pitch = 0, Yaw = 0, Roll = 0 })
                if not valid(a) then return nil end
                local c = a.StaticMeshComponent
                c.Mobility = MOVABLE
                c:SetStaticMesh(mesh)
                c:SetCollisionEnabled(NO_COLLISION)
                c:SetCastShadow(false)
                if valid(mid) then c:SetMaterial(0, mid) end
                a:SetActorHiddenInGame(true)
                return a
            end)
            if not ok then
                report("spawn_" .. kind, tostring(actor))
                return nil
            end
            return actor
        end,
        rebindMaterial = function(actor, mid)
            if valid(actor) and valid(mid) then
                pcall(function() actor.StaticMeshComponent:SetMaterial(0, mid) end)
            end
        end,
        apply = function(actor, tf, mid, matKind)
            if not valid(actor) then return end
            pcall(function()
                for k in pairs(hit) do hit[k] = nil end
                actor:K2_SetActorLocationAndRotation(tf.location, tf.rotation, false, hit, true)
                actor:SetActorScale3D(tf.scale)
                actor:SetActorHiddenInGame(false)
                if valid(mid) then
                    local para, perp = tf.color.para, tf.color.perp
                    if matKind == "plasma" then
                        mid:SetVectorParameterValue(FName("PlasmaParallel"), { R = para[1], G = para[2], B = para[3], A = 1 })
                        mid:SetVectorParameterValue(FName("PlasmaPerpendicular"), { R = perp[1], G = perp[2], B = perp[3], A = 1 })
                    elseif matKind == "basic" then
                        mid:SetVectorParameterValue(FName("Color"), { R = para[1], G = para[2], B = para[3], A = 1 })
                    end
                end
            end)
        end,
        hide = function(actor)
            if valid(actor) then pcall(function() actor:SetActorHiddenInGame(true) end) end
        end,
    }
end

function Shapes.new(adapter, logFn)
    local api = adapter or defaultEngineAdapter(logFn)
    local self = {
        worldKey = nil,
        pool = {},
        failedKinds = {},
        material = nil,
        matKind = "none",
        matTried = false,
        activeKind = nil,
    }

    local function hideAll()
        for kind, actor in pairs(self.pool) do
            api.hide(actor)
            if self.activeKind == kind then self.activeKind = nil end
        end
        self.activeKind = nil
    end

    function self:sync(state, previewEnabled)  -- luacheck: ignore 431
        local w = api.world()
        local wKey = (w and api.valid(w)) and api.worldKey(w) or nil
        if self.worldKey ~= wKey then
            -- Never call IsValid/Destroy on actors owned by a departed world.
            self.pool = {}
            self.failedKinds = {}
            self.material = nil
            self.matKind = "none"
            self.matTried = false
            self.activeKind = nil
            self.worldKey = wKey
        end
        if not wKey then return false end

        local tf = (previewEnabled ~= false) and Shapes.computeTransform(state) or nil
        if not tf then
            if self.activeKind then hideAll() end
            return false
        end

        local needMat = (self.material ~= nil and not api.valid(self.material)) or (not self.material and not self.matTried)
        if needMat then
            self.matTried = true
            self.material, self.matKind = api.createMaterial(w)
            if self.material and api.rebindMaterial then
                for _, pooled in pairs(self.pool) do
                    api.rebindMaterial(pooled, self.material)
                end
            end
        end

        if self.activeKind and self.activeKind ~= tf.kind and self.pool[self.activeKind] then
            api.hide(self.pool[self.activeKind])
        end

        local actor = self.pool[tf.kind]
        if not actor or not api.valid(actor) then
            if self.failedKinds[tf.kind] then return false end
            actor = api.spawn(w, tf.kind, self.material)
            if not actor then
                self.failedKinds[tf.kind] = true
                return false
            end
            self.pool[tf.kind] = actor
        end

        api.apply(actor, tf, self.material, self.matKind)
        self.activeKind = tf.kind
        return true
    end

    function self:hide()  -- luacheck: ignore 431
        hideAll()
    end

    return self
end

return Shapes
