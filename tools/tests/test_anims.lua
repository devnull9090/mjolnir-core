-- Pure Lua 5.4 tests for mods/MJOLNIRLevelLoader/Scripts/anims.lua.
package.path = "mods/MJOLNIRLevelLoader/Scripts/?.lua;" .. package.path
local Anims = require("anims")

-- 1. Anims.plan(level)
assert(#Anims.plan(nil) == 0, "nil level returns empty plan")
assert(#Anims.plan({}) == 0, "empty level returns empty plan")

local planned = Anims.plan({
    skinned_anims = {
        {
            id = "crane_1",
            skeletal_mesh = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane.SK_crane",
            skeleton = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SKEL_crane.SKEL_crane",
            pos = { 100, 200, 300 },
            clips = {
                { name = "device:position", ue_asset = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/AS_crane_device_position.AS_crane_device_position", frame_count = 31, fps = 30, loop = false },
            },
        },
        { id = "bad_missing_mesh", clips = { { name = "idle" } } },
        { id = "bad_missing_clips", skeletal_mesh = "/Game/Test/SK_Bad.SK_Bad" },
        "not_a_table",
    },
    decor = {
        {
            id = "flag_1",
            skeletal = true,
            mesh = "/Game/MJOLNIR/Maps/ZNZ/Anims/flag/SK_flag.SK_flag",
            clips = {
                { name = "stand fixed idle", frame_count = 61, fps = 30, loop = true },
            },
        },
        { id = "static_rock", mesh = "/Game/MJOLNIR/Maps/ZNZ/SM_Rock.SM_Rock" },
    },
})
assert(#planned == 2, "expected 2 valid skinned entries, got " .. #planned)
assert(planned[1].id == "crane_1" and planned[1].pos.X == 100 and planned[1].pos.Z == 300)
assert(math.abs(planned[1].clips[1].duration - 1.0) < 1e-6)
assert(planned[2].id == "flag_1" and math.abs(planned[2].clips[1].duration - 2.0) < 1e-6)

local plannedAssets = Anims.plan({
    skinned_anims = {
        assets = {
            {
                gltf = "models/crane.gltf",
                skeletal_mesh = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane.SK_crane",
                clips = { { name = "idle", duration = 1.0, loop = true } },
            },
        },
    },
})
assert(#plannedAssets == 1 and plannedAssets[1].gltf == "models/crane.gltf")

-- 2. Anims.selectClip(spec, state)
local clipOther = { name = "melee", duration = 0.5, loop = false }
local clipMove = { name = "move-front", duration = 1.0, loop = true }
local clipIdle = { name = "stand fixed idle", duration = 2.0, loop = true }
local clipDevSub = { name = "device:power", duration = 1.0, loop = false }
local clipDevPos = { name = "device:position", duration = 1.0, loop = false }

assert(Anims.selectClip({ clips = { clipOther, clipMove, clipIdle, clipDevSub, clipDevPos } }, nil).name == "device:position")
assert(Anims.selectClip({ clips = { clipOther, clipMove, clipIdle, clipDevSub } }, nil).name == "device:power")
assert(Anims.selectClip({ clips = { clipOther, clipMove, clipIdle } }, nil).name == "stand fixed idle")
assert(Anims.selectClip({ clips = { clipOther, clipMove } }, nil).name == "move-front")
assert(Anims.selectClip({ clips = { clipOther } }, nil).name == "melee")
assert(Anims.selectClip({ clips = { clipOther, clipIdle, clipDevPos } }, "melee").name == "melee")
assert(Anims.selectClip({ clips = { clipOther, clipIdle, clipDevPos } }, { clip = "stand fixed idle" }).name == "stand fixed idle")
assert(Anims.selectClip({ clips = { clipOther, clipIdle, clipDevPos } }, { idle = true }).name == "stand fixed idle")
assert(Anims.selectClip({}, nil) == nil)

-- 3. Anims.eventsBetween(clip, prevT, currT, looping)
local evClip = {
    duration = 1.0,
    fps = 30.0,
    events = {
        { kind = "Sound", time_sec = 0.0, tag_path = "sound\\start" },
        { kind = "LeftFoot", time_sec = 0.15 },
        { kind = "Effect", time_sec = 0.5, marker = "mid" },
        { kind = "RightFoot", frame = 27 }, -- 27 / 30 = 0.90
        { kind = "Sound", time_sec = 0.95, tag_path = "sound\\tail" },
    },
}

-- Half-open consecutive non-looping windows (no double fire at 0.5)
local w0 = Anims.eventsBetween(evClip, nil, 0.5, false)
assert(#w0 == 3 and w0[1].time_sec == 0.0 and w0[2].time_sec == 0.15 and w0[3].time_sec == 0.5)
local w1 = Anims.eventsBetween(evClip, 0.5, 0.92, false)
assert(#w1 == 1 and w1[1].kind == "RightFoot", "0.5 must not re-fire in (0.5, 0.92]")
assert(#Anims.eventsBetween(evClip, 0.8, 0.2, false) == 0, "non-looping cannot wrap")

-- Exact wrap-around: 0.90 -> 0.20 (crosses 0.95, 0.0, 0.15 in order; skips 0.90 and 0.50)
local wrap = Anims.eventsBetween(evClip, 0.9, 0.2, true)
assert(#wrap == 3, "expected 3 wrap-around events, got " .. #wrap)
assert(wrap[1].time_sec == 0.95 and wrap[1].kind == "Sound")
assert(wrap[2].time_sec == 0.0 and wrap[2].kind == "Sound")
assert(wrap[3].time_sec == 0.15 and wrap[3].kind == "LeftFoot")

-- Exact seam boundary: 0.90 -> 0.00 then 0.00 -> 0.20
local seam = Anims.eventsBetween(evClip, 0.9, 0.0, true)
assert(#seam == 2 and seam[1].time_sec == 0.95 and seam[2].time_sec == 0.0)
local postSeam = Anims.eventsBetween(evClip, 0.0, 0.2, true)
assert(#postSeam == 1 and postSeam[1].time_sec == 0.15, "0.0 must not re-fire after seam")

-- Unwrapped multi-loop jump
local multi = Anims.eventsBetween({ duration = 1.0, events = { { kind = "Sound", time_sec = 0.25 } } }, 0.1, 2.3, true)
assert(#multi == 3, "expected 3 triggers at 0.25, 1.25, 2.25")

-- 4. Anims.init(deps) + Anims.tick(now) runtime integration with mock UE4SS
local calls = { setMesh = 0, animMode = nil, played = {}, mats = 0, events = {} }
local fakeComp = {
    IsValid = function() return true end,
    SetSkeletalMeshAsset = function(_, m) calls.setMesh = calls.setMesh + 1; calls.mesh = m end,
    SetAnimationMode = function(_, mode) calls.animMode = mode end,
    PlayAnimation = function(_, seq, looping) calls.played[#calls.played + 1] = { seq = seq, loop = looping } end,
    K2_GetComponentLocation = function() return { X = 10, Y = 20, Z = 30 } end,
}
local fakeActor = {
    IsValid = function() return true end,
    K2_GetComponentsByClass = function() return { fakeComp } end,
    GetComponentByClass = function() return nil end,
}
local fakeLevel = {
    skinned_anims = {
        {
            id = "crane_actor",
            skeletal_mesh = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/SK_crane.SK_crane",
            materials = { "/Game/Test/M_Crane.M_Crane" },
            state = nil,
            clips = {
                {
                    name = "idle",
                    ue_asset = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/AS_crane_idle.AS_crane_idle",
                    duration = 1.0,
                    fps = 30.0,
                    loop = true,
                    events = {
                        { kind = "Sound", time_sec = 0.0 },
                        { kind = "LeftFoot", time_sec = 0.4 },
                        { kind = "Effect", time_sec = 0.9 },
                    },
                },
                {
                    name = "active",
                    ue_asset = "/Game/MJOLNIR/Maps/ZNZ/Anims/crane/AS_crane_active.AS_crane_active",
                    duration = 0.5,
                    fps = 30.0,
                    loop = false,
                    events = { { kind = "Sound", time_sec = 0.2 } },
                },
            },
        },
    },
}

Anims.init({
    Log = function() end,
    Current = { level = fakeLevel, actors = { crane_actor = fakeActor } },
    findObject = function(path) return { IsValid = function() return true end, path = path } end,
    resolveMesh = function(path) return { path = path } end,
    applyMaterials = function() calls.mats = calls.mats + 1 end,
    getWorld = function() return { world = true } end,
    onEvent = function(ev) calls.events[#calls.events + 1] = ev.kind end,
})

Anims.tick(10.0) -- bind + frame 0 event
Anims.tick(10.45) -- crosses 0.4 LeftFoot
Anims.tick(10.90) -- crosses 0.9 Effect
Anims.tick(11.05) -- wraps past 1.0 -> fires 0.0 Sound
assert(calls.setMesh == 1 and calls.animMode == 1 and calls.mats == 1)
assert(#calls.played == 1 and calls.played[1].loop == true)
assert(table.concat(calls.events, ",") == "Sound,LeftFoot,Effect,Sound", "got events: " .. table.concat(calls.events, ","))

-- Switch clip via spec.state
fakeLevel.skinned_anims[1].state = "active"
Anims.tick(11.10)
Anims.tick(11.35)
assert(#calls.played == 2 and calls.played[2].loop == false)
assert(calls.events[#calls.events] == "Sound")

-- Scan backoff when actor never appears
local scans = 0
_G.FindAllOf = function() scans = scans + 1; return {} end
_G.StaticFindObject = function() return { IsValid = function() return true end } end
Anims.init({
    Log = function() end,
    Current = {
        level = {
            skinned_anims = {
                {
                    id = "missing",
                    actor_class = "BP_Missing_C",
                    skeletal_mesh = "/Game/Test/SK_Missing.SK_Missing",
                    clips = { { name = "idle", duration = 1.0, loop = true } },
                },
            },
        },
    },
})
local clk = 100.0
for _ = 1, 500 do
    Anims.tick(clk)
    clk = clk + 0.5
end
assert(scans == Anims.SCAN_TRIES, "expected backoff scan cap " .. Anims.SCAN_TRIES .. ", got " .. scans)

print("test_anims: ok")
