-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_cinematics.lua
--
-- MJOLNIRLevelLoader's cinematics.lua (G2.5): Blam-to-UE coordinate conversion,
-- camera point interpolation, FOV normalization, cutscene flag lookup, and
-- UE4SS camera actor IsValid/pcall safety without requiring UE4SS globals.
local Cinematics = dofile("mods/MJOLNIRLevelLoader/Scripts/cinematics.lua")

local function eq(actual, expected, label)
    assert(actual == expected,
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function near(actual, expected, label, tolerance)
    assert(math.abs(actual - expected) <= (tolerance or 1e-3),
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- 1. Coordinate conversion parity (CM_PER_WU = 304.8, Y negated, yaw negated).
local uePos = Cinematics.blamToUePos({ 12.0, -5.0, 2.0 }, { 2.0, -1.0, 1.0 })
near(uePos.X, 10.0 * 304.8, "pos X")
near(uePos.Y, 4.0 * 304.8, "pos Y negated")
near(uePos.Z, 1.0 * 304.8, "pos Z")

local ueRot = Cinematics.blamToUeRot({ math.pi * 0.5, -0.25, 0.1 })
near(ueRot.Yaw, -90.0, "yaw negated")
near(ueRot.Pitch, math.deg(0.25), "pitch negated")
near(ueRot.Roll, math.deg(0.1), "roll preserved")

-- 2. Camera point & flag lookup + FOV clamping.
local level = {
    canvas = { origin = { 0.0, 0.0, 0.0 } },
    cinematics = {
        flags = {
            { index = 0, name = "intro_flag", position = { 10.0, 20.0, 3.0 }, facing_rad = { 1.57, 0.0 } },
        },
        camera_points = {
            { index = 0, name = "cam_a", position = { 0.0, 0.0, 1.0 }, orientation_rad = { 0.0, 0.0, 0.0 }, fov_deg = 60.0 },
            { index = 1, name = "cam_b", position = { 10.0, -10.0, 5.0 }, orientation_rad = { math.pi * 0.5, 0.0, 0.0 }, fov_deg = 90.0 },
        },
    },
}

assert(Cinematics.findFlag(level, "intro_flag") ~= nil, "findFlag by name")
assert(Cinematics.findFlag(level, 0).name == "intro_flag", "findFlag by 0-based index")
assert(Cinematics.findCameraPoint(level, "cam_b").fov_deg == 90.0, "findCameraPoint by name")
eq(Cinematics.normalizeFov(0.0), 78.0, "unset FOV defaults to 78")
eq(Cinematics.normalizeFov(220.0), 170.0, "FOV clamps high")
eq(Cinematics.normalizeFov(3.0), 10.0, "FOV clamps low")

-- 3. Camera interpolation midpoint (smoothstep(0.5) == 0.5).
local mid = Cinematics.evalCameraTransition(
    level.cinematics.camera_points[1],
    level.cinematics.camera_points[2],
    0.5,
    { 0.0, 0.0, 0.0 },
    true
)
near(mid.location.X, 5.0 * 304.8, "midpoint X")
near(mid.location.Y, 5.0 * 304.8, "midpoint Y")
near(mid.location.Z, 3.0 * 304.8, "midpoint Z")
near(mid.rotation.Yaw, -45.0, "midpoint Yaw")
near(mid.fov_deg, 75.0, "midpoint FOV")

-- 4. Mocked UE4SS runtime lifecycle: start -> setShot -> tick -> stop + invalid actor guard.
local updates = 0
local lastFov = nil
local blendedTargets = {}
local validActor = true

local mockCamera = {
    IsValid = function() return validActor end,
    K2_SetActorLocationAndRotation = function(_, loc, rot)
        updates = updates + 1
        assert(finite ~= false and loc ~= nil and rot ~= nil)
    end,
    CameraComponent = {
        IsValid = function() return validActor end,
        SetFieldOfView = function(_, fov) lastFov = fov end,
    },
}
local mockPawn = { IsValid = function() return true end }
local mockPc = {
    IsValid = function() return true end,
    GetViewTarget = function() return mockPawn end,
    SetViewTargetWithBlend = function(_, target) blendedTargets[#blendedTargets + 1] = target end,
}
local mockWorld = { GetAddress = function() return 0x1234 end }

local worldLookups = 0
Cinematics.init({
    Current = { level = level },
    getWorld = function()
        worldLookups = worldLookups + 1
        return mockWorld
    end,
    getPlayerController = function() return mockPc end,
    getPawn = function() return mockPawn end,
    spawnCameraActor = function() return mockCamera end,
})

eq(Cinematics.tick(0.033), false, "idle tick returns false")
local settled = worldLookups
for _ = 1, 10 do
    eq(Cinematics.tick(0.033), false, "repeated idle tick stays false")
end
eq(worldLookups, settled, "idle same-level ticks skip getWorld lookups")

Cinematics.start(true)
eq(Cinematics.state().active, true, "cinematic active")
eq(Cinematics.state().letterbox, true, "letterbox enabled")

assert(Cinematics.setShot("cam_a", 0), "instant cut to cam_a")
eq(updates, 1, "instant shot moved camera actor")
near(lastFov, 60.0, "cam_a FOV applied")

assert(Cinematics.setShot("cam_b", 30), "30-tick (1.0s) blend to cam_b")
eq(Cinematics.tick(0.5), true, "active blend tick returns true")
near(lastFov, 75.0, "halfway blend FOV")
Cinematics.tick(0.5)
near(lastFov, 90.0, "completed blend FOV")

-- Invalid camera actor must be skipped cleanly without error
validActor = false
Cinematics.tick(0.1)

Cinematics.stop()
eq(Cinematics.state().active, false, "cinematic stopped")
eq(Cinematics.tick(0.033), false, "post-stop idle tick returns false")
assert(blendedTargets[#blendedTargets] == mockPawn, "restored player pawn view target")

print("test_cinematics.lua: all assertions passed")
