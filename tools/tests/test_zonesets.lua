-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_zonesets.lua
--
-- MJOLNIRLevelLoader's zonesets.lua (G1.2): multi-BSP bitmasks, seam volumes
-- with hysteresis, bidirectional transitions, load/unload diffs, nil/NaN safety,
-- and guarded UE4SS lifecycle hooks without requiring UE4SS globals.
local ZoneSets = dofile("mods/MJOLNIRLevelLoader/Scripts/zonesets.lua")

local function eq(actual, expected, label)
    assert(actual == expected,
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function listEq(actual, expected, label)
    eq(#actual, #expected, (label or "list") .. " length")
    for i = 1, #expected do
        eq(actual[i], expected[i], (label or "list") .. "[" .. i .. "]")
    end
end

local WU = ZoneSets.CM_PER_WU

-- Runtime-spec fixture in UE centimetres (matching blam_sbsp::zonesets::to_runtime_spec).
local graph = {
    units = "ue_cm",
    cm_per_wu = WU,
    initial_zone_set = 0,
    bsps = {
        { index = 0, tag_path = "levels\\b40\\b40_a", world_mesh = "/Game/Maps/B40/B40_0" },
        { index = 1, tag_path = "levels\\b40\\b40_b", world_mesh = "/Game/Maps/B40/B40_1" },
        { index = 2, tag_path = "levels\\b40\\b40_c", world_mesh = "/Game/Maps/B40/B40_2" },
    },
    zone_sets = {
        { index = 0, name = "zone_a", bsp_mask = 3, bsp_indices = { 0, 1 }, design_mask = 1 },
        -- Zone 1 uses bsp_mask only (bits 1 and 2 -> 6) to verify mask decoding in Lua.
        { index = 1, name = "zone_b", bsp_mask = 6, bsp_indices = {}, design_mask = 2 },
    },
    seams = {
        {
            index = 0,
            name = "seam_a_to_b",
            from_zone = 0,
            to_zone = 1,
            bsp_a = 0,
            bsp_b = 2,
            bounds_min = { 9.0 * WU, -4.0 * WU, 0.0 },
            bounds_max = { 11.0 * WU, 4.0 * WU, 4.0 * WU },
            hysteresis_cm = 1.5 * WU,
        },
        {
            index = 1,
            name = "seam_b_to_a",
            from_zone = 1,
            to_zone = 0,
            bsp_a = 2,
            bsp_b = 0,
            bounds_min = { 6.0 * WU, -4.0 * WU, 0.0 },
            bounds_max = { 8.0 * WU, 4.0 * WU, 4.0 * WU },
            hysteresis_cm = 1.5 * WU,
        },
    },
}

-- 1. Bitmask & activeBspsForZone decoding + 1-based fallback.
listEq(ZoneSets.activeBspsForZone(0, graph), { 0, 1 }, "zone 0 active BSPs")
listEq(ZoneSets.activeBspsForZone(1, graph), { 1, 2 }, "zone 1 active BSPs from bitmask")
listEq(ZoneSets.activeBspsForZone(99, graph), {}, "missing zone returns empty")

local luaGraph = {
    zone_sets = {
        { name = "first", bsp_indices = { 2, 0, 2 } },
    },
}
listEq(ZoneSets.activeBspsForZone(1, luaGraph), { 0, 2 }, "1-based Lua zone fallback")

-- 2. diffBspSets.
local diff01 = ZoneSets.diffBspSets({ 0, 1 }, { 1, 2 })
listEq(diff01.load, { 2 }, "0 -> 1 load")
listEq(diff01.unload, { 0 }, "0 -> 1 unload")

local diffSame = ZoneSets.diffBspSets({ 1, 2 }, { 2, 1 })
listEq(diffSame.load, {}, "same set load empty")
listEq(diffSame.unload, {}, "same set unload empty")

local diffNil = ZoneSets.diffBspSets(nil, { 3, 1 })
listEq(diffNil.load, { 1, 3 }, "nil fromBsps")
listEq(diffNil.unload, {}, "nil fromBsps unload empty")

-- 3. findSeam with origin offset.
local origin = { 1000.0, -500.0, 100.0 }
local found, foundIdx = ZoneSets.findSeam({ X = 1000.0 + 10.0 * WU, Y = -500.0, Z = 100.0 + 2.0 * WU }, graph, origin, 0)
assert(found ~= nil, "findSeam matches seam_a_to_b with origin offset")
eq(found.name, "seam_a_to_b", "matched seam name")
eq(foundIdx, 0, "matched seam index")
eq(ZoneSets.findSeam({ X = 1000.0 + 10.0 * WU, Y = -500.0, Z = 100.0 + 2.0 * WU }, graph, origin, 1), nil,
    "findSeam respects currentZone filter")

-- 4. evaluateTransition hysteresis and bidirectional travel.
eq(ZoneSets.evaluateTransition(0, { 0, 0, WU }, graph), nil, "outside seams")
eq(ZoneSets.evaluateTransition(0, { 8.2 * WU, 0, WU }, graph), nil, "in hysteresis margin before core")

local tr01 = assert(ZoneSets.evaluateTransition(0, { 10.0 * WU, 0, WU }, graph))
eq(tr01.from_zone, 0, "0 -> 1 from_zone")
eq(tr01.to_zone, 1, "0 -> 1 to_zone")
eq(tr01.seam_name, "seam_a_to_b", "0 -> 1 seam_name")
listEq(tr01.load_bsps, { 2 }, "0 -> 1 load_bsps")
listEq(tr01.unload_bsps, { 0 }, "0 -> 1 unload_bsps")

-- Standing in zone 1 inside seam_a_to_b hysteresis [7.5*WU .. 12.5*WU] must NOT flip back to 0,
-- even at 7.8*WU which overlaps seam_b_to_a core [6*WU .. 8*WU].
eq(ZoneSets.evaluateTransition(1, { 10.0 * WU, 0, WU }, graph), nil, "hysteresis holds zone 1 at 10 wu")
eq(ZoneSets.evaluateTransition(1, { 7.8 * WU, 0, WU }, graph), nil, "hysteresis holds zone 1 at 7.8 wu")

-- Clear of seam_a_to_b hysteresis (< 7.5*WU) inside seam_b_to_a core -> bidirectional transition 1 -> 0.
local tr10 = assert(ZoneSets.evaluateTransition(1, { 7.0 * WU, 0, WU }, graph))
eq(tr10.from_zone, 1, "1 -> 0 from_zone")
eq(tr10.to_zone, 0, "1 -> 0 to_zone")
eq(tr10.seam_name, "seam_b_to_a", "1 -> 0 seam_name")
listEq(tr10.load_bsps, { 0 }, "1 -> 0 load_bsps")
listEq(tr10.unload_bsps, { 2 }, "1 -> 0 unload_bsps")

-- 5. Nil / NaN / Infinity safety.
local nan = 0 / 0
local inf = math.huge
listEq(ZoneSets.activeBspsForZone(nil, nil), {}, "nil zone and graph")
eq(ZoneSets.findSeam(nil, graph), nil, "nil pos")
eq(ZoneSets.findSeam({ nan, 0, 0 }, graph), nil, "NaN pos")
eq(ZoneSets.findSeam({ inf, 0, 0 }, graph), nil, "Inf pos")
eq(ZoneSets.evaluateTransition(nil, { 10 * WU, 0, WU }, graph), nil, "nil zone")
eq(ZoneSets.evaluateTransition(0, nil, graph), nil, "nil pos in evaluateTransition")
eq(ZoneSets.evaluateTransition(0, { X = nan, Y = 0, Z = WU }, graph), nil, "NaN pos in evaluateTransition")
eq(ZoneSets.evaluateTransition(0, { X = 10 * WU, Y = -inf, Z = WU }, graph), nil, "Inf pos in evaluateTransition")

-- 6. Stateful init -> stepPlayer -> tick -> applyZoneSet -> cleanup lifecycle.
local loaded, unloaded, zoneChanges, logs = {}, {}, {}, {}
local playerPos = { X = 1000.0, Y = -500.0, Z = 100.0 + WU }
local level = {
    canvas = { origin = origin },
    zone_sets = graph,
}

local initZone = ZoneSets.init(level, {
    Log = function(msg) logs[#logs + 1] = msg end,
    getPlayerPos = function() return playerPos end,
    loadBsp = function(id) loaded[#loaded + 1] = id end,
    unloadBsp = function(id) unloaded[#unloaded + 1] = id end,
    onZoneChange = function(z, diff) zoneChanges[#zoneChanges + 1] = { z = z, diff = diff } end,
})
eq(initZone, 0, "init activates initial_zone_set 0")
listEq(ZoneSets.state().activeBsps, { 0, 1 }, "initial active BSPs")
listEq(loaded, { 0, 1 }, "init loads BSPs 0 and 1")
listEq(unloaded, { 2 }, "init unloads inactive BSP 2")
eq(#zoneChanges, 1, "init emits onZoneChange")

-- Tick outside seam -> no transition.
eq(ZoneSets.tick(), nil, "tick outside seam does not transition")
eq(ZoneSets.state().activeZone, 0, "stays in zone 0")

-- Move into seam_a_to_b with origin offset -> tick transitions 0 -> 1.
playerPos = { X = 1000.0 + 10.0 * WU, Y = -500.0, Z = 100.0 + WU }
local stepped = assert(ZoneSets.tick())
eq(stepped.to_zone, 1, "tick transitions to zone 1")
eq(ZoneSets.state().activeZone, 1, "state activeZone updated to 1")
listEq(ZoneSets.state().activeBsps, { 1, 2 }, "state activeBsps updated to {1, 2}")
eq(ZoneSets.state().transitions, 1, "transition count is 1")
eq(loaded[3], 2, "BSP 2 loaded")
eq(unloaded[2], 0, "BSP 0 unloaded")

-- Jitter inside hysteresis -> stays in zone 1.
playerPos = { X = 1000.0 + 7.8 * WU, Y = -500.0, Z = 100.0 + WU }
eq(ZoneSets.tick(), nil, "tick inside hysteresis keeps zone 1")

-- Walk clear of hysteresis into seam_b_to_a -> transitions back 1 -> 0.
playerPos = { X = 1000.0 + 7.0 * WU, Y = -500.0, Z = 100.0 + WU }
local backStep = assert(ZoneSets.tick())
eq(backStep.to_zone, 0, "tick returns to zone 0")
eq(ZoneSets.state().transitions, 2, "transition count is 2")
listEq(ZoneSets.state().activeBsps, { 0, 1 }, "state activeBsps back to {0, 1}")

-- Activate zone by name via ZoneSets.activate (used by SwitchZoneSet).
local actDiff = assert(ZoneSets.activate("zone_b"))
eq(ZoneSets.state().activeZone, 1, "activate('zone_b') sets zone 1")
listEq(actDiff.load, { 2 }, "activate('zone_b') loads BSP 2")
listEq(ZoneSets.state().activeBsps, { 1, 2 }, "activate('zone_b') activeBsps {1, 2}")

-- Verify bounds_min_cm / bounds_max_cm take precedence over legacy raw bounds_min/max.
local cmGraph = {
    units = "ue_cm",
    zone_sets = {
        { index = 0, name = "a", bsp_indices = { 0 } },
        { index = 1, name = "b", bsp_indices = { 1 } },
    },
    seams = {
        {
            index = 0,
            name = "cm_seam",
            from_zone = 0,
            to_zone = 1,
            bounds_min = { 0.0, 0.0, 0.0 },
            bounds_max = { 1.0, 1.0, 1.0 },
            bounds_min_cm = { 2900.0, -100.0, -100.0 },
            bounds_max_cm = { 3200.0, 100.0, 100.0 },
        },
    },
}
local foundCm = assert(ZoneSets.findSeam({ 3048.0, 0.0, 0.0 }, cmGraph, { 0, 0, 0 }, 0))
eq(foundCm.name, "cm_seam", "bounds_min_cm preferred in findSeam")
local trCm = assert(ZoneSets.evaluateTransition(0, { 3048.0, 0.0, 0.0 }, cmGraph, { 0, 0, 0 }))
eq(trCm.to_zone, 1, "bounds_min_cm preferred in evaluateTransition")

-- Verify real FindAllOf("StaticMeshActor") + StaticMeshComponent.StaticMesh:GetFullName()
-- visibility path (no setBspVisible mock), initial hiding of inactive BSPs, multi-mesh
-- per BSP (`decor_meshes`), MJDecor actor-name fallback, and cleanup hiding.
local function makeFakeActor(actorFull, meshFull)
    local hidden = false
    local act = {
        hidden = hidden,
        IsValid = function() return true end,
        GetFullName = function() return actorFull end,
        SetActorHiddenInGame = function(self, flag)
            self.hidden = flag == true
        end,
    }
    if meshFull then
        act.StaticMeshComponent = {
            IsValid = function() return true end,
            StaticMesh = {
                IsValid = function() return true end,
                GetFullName = function() return meshFull end,
            },
        }
    end
    return act
end

local fakeActors = {
    -- UE auto-generated actor name where only StaticMesh carries SM_b40_bsp0.
    makeFakeActor(
        "StaticMeshActor /Game/Levels/b40.b40:PersistentLevel.StaticMeshActor_1001",
        "StaticMesh /Game/MJOLNIR/Levels/b40/SM_b40_bsp0.SM_b40_bsp0"
    ),
    -- Multi-mesh BSP 1: opaque static mesh + secondary water mesh via MJDecor actor fallback.
    makeFakeActor(
        "StaticMeshActor /Game/Levels/b40.b40:PersistentLevel.StaticMeshActor_1002",
        "StaticMesh /Game/MJOLNIR/Levels/b40/SM_b40_bsp1.SM_b40_bsp1"
    ),
    makeFakeActor(
        "StaticMeshActor /Game/Levels/b40.b40:PersistentLevel.MJDecor_b40_water_1",
        nil
    ),
    -- Must NOT collide with "SM_b40_bsp1" substring prefix.
    makeFakeActor(
        "StaticMeshActor /Game/Levels/b40.b40:PersistentLevel.StaticMeshActor_1010",
        "StaticMesh /Game/MJOLNIR/Levels/b40/SM_b40_bsp10.SM_b40_bsp10"
    ),
}
local findAllCalls = 0
local prevFindAllOf = _G.FindAllOf
_G.FindAllOf = function(cls)
    findAllCalls = findAllCalls + 1
    if cls == "StaticMeshActor" then return fakeActors end
    return {}
end

local decorGraph = {
    units = "ue_cm",
    bsps = {
        { index = 0, decor_mesh = "SM_b40_bsp0", decor_meshes = { "SM_b40_bsp0" } },
        { index = 1, decor_mesh = "SM_b40_bsp1", decor_meshes = { "SM_b40_bsp1", "b40_water_1" } },
    },
    zone_sets = {
        { index = 0, name = "default", bsp_mask = 1, bsp_indices = { 0 } },
        { index = 1, name = "bsp_1", bsp_mask = 2, bsp_indices = { 1 } },
    },
    initial_zone_set = 0,
    seams = {},
}
-- Empty seams -> tick() must skip getPawn() completely, and getDecorActors() avoids FindAllOf().
local pawnCalls = 0
local okInitDecor = ZoneSets.init({ zone_sets = decorGraph }, {
    Log = function() end,
    getDecorActors = function() return fakeActors end,
    getPawn = function() pawnCalls = pawnCalls + 1; return nil end,
})
eq(okInitDecor, 0, "init decorGraph")
eq(ZoneSets.tick(), nil, "tick with 0 seams returns nil early")
eq(pawnCalls, 0, "0-seam tick never queries player pawn")
eq(findAllCalls, 0, "getDecorActors path avoids FindAllOf")
eq(fakeActors[1].hidden, false, "initial BSP 0 shown at init")
eq(fakeActors[2].hidden, true, "inactive BSP 1 primary mesh hidden at init")
eq(fakeActors[3].hidden, true, "inactive BSP 1 secondary MJDecor mesh hidden at init")
eq(fakeActors[4].hidden, false, "SM_b40_bsp10 unaffected by SM_b40_bsp1 target")

eq(ZoneSets.activateBsp(1), true, "activateBsp(1) succeeds")
listEq(ZoneSets.state().activeBsps, { 1 }, "activateBsp(1) sets activeBsps to {1}")
eq(ZoneSets.activateBsp(99), false, "activateBsp(99) fails cleanly")
eq(fakeActors[1].hidden, true, "BSP 0 hidden after switching to BSP 1")
eq(fakeActors[2].hidden, false, "BSP 1 StaticMesh shown after switch")
eq(fakeActors[3].hidden, false, "BSP 1 secondary MJDecor mesh shown after switch")

-- Cleanup hides remaining active BSP actors and resets state.
ZoneSets.cleanup()
eq(fakeActors[2].hidden, true, "cleanup hides remaining active BSP 1 StaticMesh")
eq(fakeActors[3].hidden, true, "cleanup hides remaining active BSP 1 secondary mesh")
eq(findAllCalls, 0, "getDecorActors + per-BSP cache needed zero FindAllOf calls")
_G.FindAllOf = prevFindAllOf
eq(ZoneSets.state().initialized, false, "cleanup resets initialized")
eq(ZoneSets.state().activeZone, nil, "cleanup resets activeZone")
listEq(ZoneSets.state().activeBsps, {}, "cleanup clears activeBsps")
assert(#logs >= 3, "lifecycle events logged")

-- Native spatial fast path: applies zone transitions directly without querying getPawn().
local nativePawnCalls, setZoneCalls, nativeZone = 0, 0, 0
local seamGraph = {
    units = "ue_cm",
    zone_sets = {
        { index = 0, name = "a", bsp_indices = { 0 } },
        { index = 1, name = "b", bsp_indices = { 1 } },
    },
    initial_zone_set = 0,
    seams = {
        { index = 0, from_zone = 0, to_zone = 1, bounds_min_cm = { 0, 0, 0 }, bounds_max_cm = { 10, 10, 10 } },
    },
}
ZoneSets.init({ zone_sets = seamGraph }, {
    Log = function() end,
    loadBsp = function() end,
    unloadBsp = function() end,
    getPawn = function() nativePawnCalls = nativePawnCalls + 1; return nil end,
    Spatial = {
        active = function() return true end,
        state = function() return { hasZone = true, activeZone = nativeZone } end,
        setZone = function(z) setZoneCalls = setZoneCalls + 1; nativeZone = z end,
    },
})
eq(ZoneSets.tick(), nil, "native zone 0 unchanged returns nil")
eq(nativePawnCalls, 0, "native spatial skips getPawn even with active seams")
nativeZone = 1
local natTr = assert(ZoneSets.tick(), "native transition applies zone 1")
eq(natTr.to_zone, 1, "native transition recorded")
eq(ZoneSets.state().activeZone, 1, "activeZone updated to 1")
eq(setZoneCalls, 1, "init notified native setZone once; native tick did not echo back")
ZoneSets.activate(0)
eq(setZoneCalls, 2, "manual ZoneSets.activate syncs zone back to native")
ZoneSets.cleanup()

-- Bidirectional seam fallback in pure Lua (`bidirectional = true` without explicit reverse seam).
local bidirGraph = {
    units = "ue_cm",
    zone_sets = {
        { index = 0, name = "a", bsp_indices = { 0 } },
        { index = 1, name = "b", bsp_indices = { 1 } },
    },
    initial_zone_set = 0,
    seams = {
        { index = 0, from_zone = 0, to_zone = 1, bidirectional = true, hysteresis_cm = 50,
          bounds_min_cm = { 100, -50, -50 }, bounds_max_cm = { 200, 50, 150 } },
    },
}
local trBidirFwd = assert(ZoneSets.evaluateTransition(0, { 150, 0, 0 }, bidirGraph, nil), "bidir 0->1")
eq(trBidirFwd.to_zone, 1, "bidir forward targets 1")
local trBidirBack = assert(ZoneSets.evaluateTransition(1, { 150, 0, 0 }, bidirGraph, nil), "bidir 1->0")
eq(trBidirBack.to_zone, 0, "bidir reverse targets 0")

-- Stateful stepPlayer hysteresis latch prevents ping-pong on bidirectional seam.
ZoneSets.init({ zone_sets = bidirGraph }, { Log = function() end, loadBsp = function() end, unloadBsp = function() end })
assert(ZoneSets.stepPlayer({ 150, 0, 0 }), "stateful bidir 0->1")
eq(ZoneSets.stepPlayer({ 150, 0, 0 }), nil, "latched inside core prevents ping-pong")
eq(ZoneSets.stepPlayer({ 260, 0, 0 }), nil, "stepping outside hysteresis unlatches")
assert(ZoneSets.stepPlayer({ 150, 0, 0 }).to_zone == 0, "re-entering unlatched bidir seam reverses 1->0")
ZoneSets.cleanup()

print("test_zonesets: ok")
