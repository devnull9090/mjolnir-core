-- MJOLNIR Level Loader: scripted cutscene cameras, flags & playback (G2.5)
--
-- Evaluates Blam `cutscene_camera_points`, `cutscene_flags`, and
-- `recorded_animations` metadata in Unreal centimetres relative to
-- `level.canvas.origin`, drives smooth camera interpolation (position,
-- orientation, FOV), and safely guards all UE4SS camera actor calls with
-- `IsValid()` + `pcall`.
--
-- Pure helpers (`blamToUePos`, `blamToUeRot`, `findCameraPoint`, `findFlag`,
-- `evalCameraTransition`, `start`, `stop`, `setShot`, `step`) run under stock
-- Lua 5.4 in `tools/tests/test_cinematics.lua` without UE4SS globals.

local Cinematics = {}

--- Unreal centimetres per Blam world unit.
Cinematics.CM_PER_WU = 304.8
Cinematics.DEFAULT_FOV_DEG = 78.0
Cinematics.MIN_FOV_DEG = 10.0
Cinematics.MAX_FOV_DEG = 170.0

local function finite(n)
    return type(n) == "number" and n == n and n > -math.huge and n < math.huge
end

local function clamp(x, lo, hi)
    if x < lo then return lo end
    if x > hi then return hi end
    return x
end

local function lerp(a, b, t)
    return a + (b - a) * t
end

local function smoothstep(t)
    local u = clamp(t, 0.0, 1.0)
    return u * u * (3.0 - 2.0 * u)
end

local function unpackVec3(v)
    if type(v) ~= "table" then return nil end
    local x = v.X or v.x or v[1]
    local y = v.Y or v.y or v[2]
    local z = v.Z or v.z or v[3]
    if not (finite(x) and finite(y) and finite(z)) then return nil end
    return x, y, z
end

local function deg(rad)
    return rad * (180.0 / math.pi)
end

--- Shortest-angle interpolation in degrees across +-180 wrap.
local function lerpAngleDeg(a, b, t)
    local diff = ((b - a + 180.0) % 360.0) - 180.0
    return a + diff * t
end

--- Convert Blam world-unit position into UE5 centimetres relative to `originWu`.
--- Y axis is negated to match Halo-to-UE handedness (`CM_PER_WU = 304.8`).
function Cinematics.blamToUePos(posWu, originWu)
    local px, py, pz = unpackVec3(posWu)
    if not px then return { X = 0.0, Y = 0.0, Z = 0.0 } end
    local ox, oy, oz = unpackVec3(originWu)
    if not ox then ox, oy, oz = 0.0, 0.0, 0.0 end
    return {
        X = (px - ox) * Cinematics.CM_PER_WU,
        Y = -(py - oy) * Cinematics.CM_PER_WU,
        Z = (pz - oz) * Cinematics.CM_PER_WU,
    }
end

--- Convert Blam `(yaw_rad, pitch_rad, roll_rad)` into UE5 `{ Pitch, Yaw, Roll }` degrees.
function Cinematics.blamToUeRot(orientRad)
    local yaw, pitch, roll = unpackVec3(orientRad)
    if not yaw then return { Pitch = 0.0, Yaw = 0.0, Roll = 0.0 } end
    return {
        Pitch = -deg(pitch),
        Yaw = -deg(yaw),
        Roll = deg(roll),
    }
end

--- Clamp/normalize vertical FOV in degrees.
function Cinematics.normalizeFov(fov)
    if not finite(fov) or fov <= 0.0 then
        return Cinematics.DEFAULT_FOV_DEG
    end
    return clamp(fov, Cinematics.MIN_FOV_DEG, Cinematics.MAX_FOV_DEG)
end

local function cinematicSpec(levelOrSpec)
    if type(levelOrSpec) ~= "table" then return nil end
    if type(levelOrSpec.cinematics) == "table" then
        return levelOrSpec.cinematics
    end
    return levelOrSpec
end

--- Look up a cutscene camera point by name or 0-based/1-based index.
function Cinematics.findCameraPoint(specOrLevel, nameOrIdx)
    local spec = cinematicSpec(specOrLevel)
    if not spec or type(spec.camera_points) ~= "table" then return nil end
    if type(nameOrIdx) == "number" then
        for i, p in ipairs(spec.camera_points) do
            if type(p) == "table" and (p.index == nameOrIdx or (p.index == nil and i == nameOrIdx)) then
                return p
            end
        end
        return spec.camera_points[nameOrIdx]
    end
    if type(nameOrIdx) == "string" and nameOrIdx ~= "" then
        for _, p in ipairs(spec.camera_points) do
            if type(p) == "table" and p.name == nameOrIdx then
                return p
            end
        end
    end
    return nil
end

--- Look up a cutscene flag by name or index.
function Cinematics.findFlag(specOrLevel, nameOrIdx)
    local spec = cinematicSpec(specOrLevel)
    if not spec or type(spec.flags) ~= "table" then return nil end
    if type(nameOrIdx) == "number" then
        for i, f in ipairs(spec.flags) do
            if type(f) == "table" and (f.index == nameOrIdx or (f.index == nil and i == nameOrIdx)) then
                return f
            end
        end
        return spec.flags[nameOrIdx]
    end
    if type(nameOrIdx) == "string" and nameOrIdx ~= "" then
        for _, f in ipairs(spec.flags) do
            if type(f) == "table" and f.name == nameOrIdx then
                return f
            end
        end
    end
    return nil
end

--- Evaluate interpolated UE5 camera pose `{ location, rotation, fov_deg }`
--- between `fromPoint` and `toPoint` at fraction `alpha` in `[0, 1]`.
function Cinematics.evalCameraTransition(fromPoint, toPoint, alpha, originWu, smooth)
    local dst = toPoint or fromPoint
    if not dst then return nil end
    local src = fromPoint or dst
    local rawT = finite(alpha) and clamp(alpha, 0.0, 1.0) or 1.0
    local t = (smooth == false) and rawT or smoothstep(rawT)

    local p0 = Cinematics.blamToUePos(src.position, originWu)
    local p1 = Cinematics.blamToUePos(dst.position, originWu)
    local r0 = Cinematics.blamToUeRot(src.orientation_rad)
    local r1 = Cinematics.blamToUeRot(dst.orientation_rad)
    local f0 = Cinematics.normalizeFov(src.fov_deg)
    local f1 = Cinematics.normalizeFov(dst.fov_deg)

    return {
        location = {
            X = lerp(p0.X, p1.X, t),
            Y = lerp(p0.Y, p1.Y, t),
            Z = lerp(p0.Z, p1.Z, t),
        },
        rotation = {
            Pitch = lerpAngleDeg(r0.Pitch, r1.Pitch, t),
            Yaw = lerpAngleDeg(r0.Yaw, r1.Yaw, t),
            Roll = lerpAngleDeg(r0.Roll, r1.Roll, t),
        },
        fov_deg = lerp(f0, f1, t),
    }
end

local env = nil
local state = {
    world = nil,
    level = nil,
    active = false,
    letterbox = false,
    fromPoint = nil,
    toPoint = nil,
    elapsed = 0.0,
    duration = 0.0,
    cameraActor = nil,
    previousTarget = nil,
}

local function resetState(world, level)
    state.world = world
    state.level = level
    state.active = false
    state.letterbox = false
    state.fromPoint = nil
    state.toPoint = nil
    state.elapsed = 0.0
    state.duration = 0.0
    state.cameraActor = nil
    state.previousTarget = nil
end

local function isValidObj(obj)
    if not obj then return false end
    local ok, v = pcall(function() return obj:IsValid() end)
    return ok and v == true
end

local SWEEP_HIT = {}

local function applyCameraPose(pose)
    if not pose then return false end
    local actor = state.cameraActor
    if not isValidObj(actor) then
        if env and type(env.spawnCameraActor) == "function" then
            local ok, spawned = pcall(env.spawnCameraActor, pose.location, pose.rotation)
            if ok and isValidObj(spawned) then
                state.cameraActor = spawned
                actor = spawned
            end
        end
    end
    if not isValidObj(actor) then return false end

    pcall(function()
        if type(actor.K2_SetActorLocationAndRotation) == "function" then
            actor:K2_SetActorLocationAndRotation(pose.location, pose.rotation, false, SWEEP_HIT, true)
        elseif type(actor.K2_SetActorLocation) == "function" then
            actor:K2_SetActorLocation(pose.location, false, SWEEP_HIT, true)
            if type(actor.K2_SetActorRotation) == "function" then
                actor:K2_SetActorRotation(pose.rotation, true)
            end
        end
    end)
    pcall(function()
        local comp = actor.CameraComponent
        if isValidObj(comp) and type(comp.SetFieldOfView) == "function" then
            comp:SetFieldOfView(pose.fov_deg)
        end
    end)
    if env and type(env.getPlayerController) == "function" then
        pcall(function()
            local pc = env.getPlayerController()
            if isValidObj(pc) and type(pc.SetViewTargetWithBlend) == "function" then
                pc:SetViewTargetWithBlend(actor, 0.0, 0, 0.0, false)
            end
        end)
    end
    return true
end

--- Begin scripted camera control (matches HaloScript `cinematic_start` / `camera_control true`).
function Cinematics.start(showLetterbox)
    state.active = true
    state.letterbox = showLetterbox == true
    if env and type(env.getPlayerController) == "function" then
        pcall(function()
            local pc = env.getPlayerController()
            if isValidObj(pc) and type(pc.GetViewTarget) == "function" then
                state.previousTarget = pc:GetViewTarget()
            end
        end)
    end
    return true
end

--- End scripted camera control and restore player view target (`cinematic_stop` / `camera_control false`).
function Cinematics.stop()
    state.active = false
    state.letterbox = false
    state.fromPoint = nil
    state.toPoint = nil
    state.elapsed = 0.0
    state.duration = 0.0
    if env and type(env.getPlayerController) == "function" then
        pcall(function()
            local pc = env.getPlayerController()
            local target = state.previousTarget
            if not isValidObj(target) and type(env.getPawn) == "function" then
                target = env.getPawn()
            end
            if isValidObj(pc) and isValidObj(target) and type(pc.SetViewTargetWithBlend) == "function" then
                pc:SetViewTargetWithBlend(target, 0.2, 0, 0.0, false)
            end
        end)
    end
    state.previousTarget = nil
    return true
end

--- Set active camera shot targeting `pointNameOrIdx` over `blendTicks` (30 Hz Blam ticks).
function Cinematics.setShot(pointNameOrIdx, blendTicks, levelOverride)
    local level = levelOverride or (env and env.Current and env.Current.level)
    local target = Cinematics.findCameraPoint(level, pointNameOrIdx)
    if not target then return false, nil end

    local origin = (type(level) == "table" and type(level.canvas) == "table") and level.canvas.origin or nil
    if state.toPoint then
        local curPose = Cinematics.currentPose(origin)
        if curPose then
            state.fromPoint = state.toPoint
        else
            state.fromPoint = target
        end
    else
        state.fromPoint = target
    end
    state.toPoint = target
    state.elapsed = 0.0
    local ticks = finite(blendTicks) and math.max(0.0, blendTicks) or 0.0
    state.duration = ticks / 30.0
    state.active = true

    if state.duration <= 0.0 then
        local pose = Cinematics.evalCameraTransition(target, target, 1.0, origin, false)
        applyCameraPose(pose)
        return true, pose
    end
    return true, Cinematics.currentPose(origin)
end

--- Advance active cutscene interpolation by `dt` seconds and return current pose if active.
function Cinematics.step(dt, originOverride)
    if not state.active or not state.toPoint then return nil end
    local stepDt = finite(dt) and clamp(dt, 0.0, 0.5) or 0.0
    state.elapsed = state.elapsed + stepDt
    local alpha = (state.duration > 0.0) and clamp(state.elapsed / state.duration, 0.0, 1.0) or 1.0
    local level = env and env.Current and env.Current.level
    local origin = originOverride
        or ((type(level) == "table" and type(level.canvas) == "table") and level.canvas.origin or nil)
    local pose = Cinematics.evalCameraTransition(state.fromPoint, state.toPoint, alpha, origin, true)
    applyCameraPose(pose)
    return pose
end

function Cinematics.currentPose(originOverride)
    if not state.toPoint then return nil end
    local alpha = (state.duration > 0.0) and clamp(state.elapsed / state.duration, 0.0, 1.0) or 1.0
    return Cinematics.evalCameraTransition(state.fromPoint, state.toPoint, alpha, originOverride, true)
end

function Cinematics.state()
    return {
        active = state.active,
        letterbox = state.letterbox,
        elapsed = state.elapsed,
        duration = state.duration,
    }
end

function Cinematics.init(deps)
    env = deps
    resetState(nil, nil)
end

function Cinematics.tick(dt)
    if not env then return false end
    local level = env.Current and env.Current.level
    if not state.active and state.level == level and state.world ~= nil then
        return false
    end
    local okW, world = pcall(function() return env.getWorld and env.getWorld() end)
    local okA, address = pcall(function() return world and world:GetAddress() end)
    if not (okW and okA and address) then
        resetState(nil, nil)
        return false
    end
    if state.world == nil then
        state.world = address
        state.level = level
    elseif address ~= state.world or level ~= state.level then
        resetState(address, level)
    end
    if not state.active then return false end
    Cinematics.step(dt)
    return state.active == true
end

return Cinematics
