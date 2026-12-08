-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_clusters.lua
--
-- MJOLNIRLevelLoader's clusters.lua (G1.4): BSP cluster lookups, portal
-- transitions, acoustic reverb preset mapping, convex weather-polyhedron
-- masking, and UE4SS tick integration without requiring UE4SS globals.
local Clusters = dofile("mods/MJOLNIRLevelLoader/Scripts/clusters.lua")

local function eq(actual, expected, label)
    assert(actual == expected,
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function near(actual, expected, label, tolerance)
    assert(math.abs(actual - expected) <= (tolerance or 1e-4),
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- 1. Reverb preset classifier parity across all 6 presets and edge tokens.
eq(Clusters.classifyReverb("sound\\snde\\base_interior"), "interior", "interior tag")
eq(Clusters.classifyReverb("ice_cavern_tunnel"), "cave", "cave tag")
eq(Clusters.classifyReverb("unsc_hangar_metal"), "metal", "metal tag")
eq(Clusters.classifyReverb("cov_hallway_01"), "hallway", "hallway tag")
eq(Clusters.classifyReverb("bloodgulch_exterior_canyon"), "exterior", "exterior tag")
eq(Clusters.classifyReverb("open_sky_default"), "open", "open tag")
eq(Clusters.classifyReverb("shallow_water"), "open", "no substring false positive on hall")
eq(Clusters.classifyReverb(""), "open", "empty string")
eq(Clusters.classifyReverb(nil), "open", "nil input")

-- 2. Cluster graph fixture (0-based indices matching blam_sbsp::clusters::to_runtime_json).
local WU = Clusters.CM_PER_WU
local graph = {
    clusters = {
        {
            index = 0,
            bounds_min = { -6096.0, -6096.0, -1524.0 },
            bounds_max = { 6096.0, 6096.0, 6096.0 },
            sound_environment = "sound\\env\\exterior_canyon",
            weather = "snow",
            portals = { 0 },
        },
        {
            index = 1,
            bounds_min = { -1219.2, -1219.2, 0.0 },
            bounds_max = { 1219.2, 1219.2, 1219.2 },
            sound_environment = "sound\\env\\base_interior",
            portals = { 0, 1 },
        },
        {
            index = 2,
            bounds_min = { 1219.2, -609.6, 0.0 },
            bounds_max = { 3657.6, 609.6, 1219.2 },
            sound_environment = "sound\\env\\cov_hallway",
            portals = { 1 },
        },
        {
            index = 3,
            bounds_min = { 10000.0, 10000.0, 0.0 },
            bounds_max = { 12000.0, 12000.0, 1000.0 },
            reverb_preset = "cave",
            portals = {},
        },
    },
    portals = {
        { cluster_a = 0, cluster_b = 1, bounds_min = { -1219.2, -304.8, 0.0 }, bounds_max = { -1188.72, 304.8, 914.4 }, flags = 1 },
        { cluster_a = 1, cluster_b = 2, bounds_min = { 1188.72, -304.8, 0.0 }, bounds_max = { 1249.68, 304.8, 914.4 }, flags = 2 },
    },
    sound_environments = {
        {
            name = "sound\\env\\base_interior",
            reverb_preset = "interior",
            wet_gain = 0.42,
            lowpass_cutoff_hz = 4900.0,
            decay_time_s = 1.25,
        },
    },
    weather_polyhedra = {
        {
            name = "base_roof_mask",
            weather_kind = "snow",
            bounds_min = { -1219.2, -1219.2, 0.0 },
            bounds_max = { 1219.2, 1219.2, 1219.2 },
            -- Box [-609.6, 609.6] x [-609.6, 609.6] x [0, 914.4] cm
            planes = {
                { 1.0, 0.0, 0.0, -609.6 },
                { -1.0, 0.0, 0.0, -609.6 },
                { 0.0, 1.0, 0.0, -609.6 },
                { 0.0, -1.0, 0.0, -609.6 },
                { 0.0, 0.0, 1.0, -914.4 },
                { 0.0, 0.0, -1.0, 0.0 },
            },
        },
    },
}

-- 3. findCluster with overlapping bounds and origin offset.
eq(Clusters.findCluster({ X = 0, Y = 0, Z = 400 }, graph), 1, "tightest nested cluster wins")
eq(Clusters.findCluster({ -3000, 0, 400 }, graph), 0, "outer exterior cluster")
eq(Clusters.findCluster({ x = 2000, y = 0, z = 500 }, graph), 2, "hallway cluster")
eq(Clusters.findCluster({ 99999, 0, 0 }, graph), nil, "outside all clusters")
eq(Clusters.findCluster({ 0 / 0, 0, 0 }, graph), nil, "NaN returns nil")

local origin = { 1000.0, -2000.0, 50.0 }
eq(Clusters.findCluster({ X = 1000.0, Y = -2000.0, Z = 450.0 }, graph, origin), 1, "origin shifts cluster lookup")
eq(Clusters.findCluster({ X = 1000.0 - 3000.0, Y = -2000.0, Z = 450.0 }, graph, origin), 0, "origin shifts outer lookup")

-- 1-based Lua table fallback (without explicit .index).
local luaGraph = {
    clusters = {
        { bounds_min = { -100, -100, -100 }, bounds_max = { 100, 100, 100 }, sound_environment = "cave_echo" },
    },
}
eq(Clusters.findCluster({ 0, 0, 0 }, luaGraph), 1, "1-based Lua cluster fallback")
eq(Clusters.reverbFor(1, luaGraph).reverb_preset, "cave", "1-based Lua reverb fallback")

-- 4. reverbFor lookups.
local r1 = assert(Clusters.reverbFor(1, graph))
eq(r1.reverb_preset, "interior", "explicit sound_environments entry")
near(r1.wet_gain, 0.42, "explicit wet_gain")
local r2 = assert(Clusters.reverbFor(2, graph))
eq(r2.reverb_preset, "hallway", "classified fallback from sound_environment")
local r3 = assert(Clusters.reverbFor(3, graph))
eq(r3.reverb_preset, "cave", "direct reverb_preset fallback")
eq(Clusters.reverbFor(99, graph), nil, "missing cluster returns nil")

-- 5. weatherMasked convex polyhedra + origin offset + Y-reflected plane parity.
local mIn, poly = Clusters.weatherMasked({ X = 0, Y = 0, Z = 450 }, graph)
eq(mIn, true, "inside weather mask")
eq(poly.name, "base_roof_mask", "returned matching polyhedron")
eq(Clusters.weatherMasked({ X = 609.6, Y = -609.6, Z = 914.4 }, graph), true, "boundary is inside")
eq(Clusters.weatherMasked({ X = 700, Y = 0, Z = 450 }, graph), false, "outside X plane")
eq(Clusters.weatherMasked({ X = 0, Y = 0, Z = 1000 }, graph), false, "above roof plane")
eq(Clusters.weatherMasked({ X = 1000, Y = -2000, Z = 500 }, graph, origin), true, "origin-shifted weather mask inside")
eq(Clusters.weatherMasked({ X = 1700, Y = -2000, Z = 500 }, graph, origin), false, "origin-shifted weather mask outside")
eq(Clusters.weatherMasked({ X = 0, Y = 0, Z = 0 }, { weather_polyhedra = { { bounds_min = { -10, -10, -10 }, bounds_max = { 10, 10, 10 }, planes = {} } } }), false, "empty planes never mask")

-- Verify Blam WU plane -> UE cm plane Y-reflection matches lifts.lua convention:
-- Blam plane: 0.6*x - 0.8*y + 1.25 <= 0 around origin_wu = (3.5, -7.25, 1.5)
local ox_wu, oy_wu, oz_wu = 3.5, -7.25, 1.5
local a, b, c, d = 0.6, -0.8, 0.0, 1.25
local d_ue = (a * ox_wu + b * oy_wu + c * oz_wu + d) * WU
local tiltedGraph = {
    weather_polyhedra = {
        {
            name = "tilted",
            planes = { { a, -b, c, d_ue } },
        },
    },
}
-- Choose p_wu inside (0.6*(-10) - 0.8*0 + 1.25 = -4.75 <= 0) and outside (0.6*0 - 0.8*0 + 1.25 = +1.25 > 0)
local canvasOrigin = { 500.0, -300.0, 25.0 }
local p_in_ue = { (-10.0 - ox_wu) * WU + canvasOrigin[1], -(0.0 - oy_wu) * WU + canvasOrigin[2], (2.0 - oz_wu) * WU + canvasOrigin[3] }
local p_out_ue = { (0.0 - ox_wu) * WU + canvasOrigin[1], -(0.0 - oy_wu) * WU + canvasOrigin[2], (2.0 - oz_wu) * WU + canvasOrigin[3] }
eq(Clusters.weatherMasked(p_in_ue, tiltedGraph, canvasOrigin), true, "Y-reflected tilted plane inside")
eq(Clusters.weatherMasked(p_out_ue, tiltedGraph, canvasOrigin), false, "Y-reflected tilted plane outside")

-- 6. onTransition portal & reverb evaluation.
eq(Clusters.onTransition(1, 1, graph), nil, "same cluster yields nil transition")
local tEnter = assert(Clusters.onTransition(nil, 0, graph))
eq(tEnter.connected, false, "entering from nil has no portal")
eq(tEnter.reverb.reverb_preset, "exterior", "entering cluster 0 resolves exterior reverb")
eq(tEnter.weather, "snow", "entering cluster 0 propagates weather")

local tPortal = assert(Clusters.onTransition(0, 1, graph))
eq(tPortal.connected, true, "0 -> 1 is portal-connected")
eq(tPortal.portal_index, 1, "first portal index")
eq(tPortal.reverb.reverb_preset, "interior", "0 -> 1 resolves interior reverb")

local tJump = assert(Clusters.onTransition(0, 2, graph))
eq(tJump.connected, false, "0 -> 2 has no direct portal")
eq(tJump.reverb.reverb_preset, "hallway", "0 -> 2 resolves hallway reverb")

local tExit = assert(Clusters.onTransition(1, nil, graph))
eq(tExit.connected, false, "exit has no portal")
eq(tExit.reverb, nil, "exit has nil reverb")

-- 7. init + tick lifecycle with mocked UE4SS environment.
local camPos = { X = 1000.0 - 3000.0, Y = -2000.0, Z = 450.0 }
local logs = {}
local reverbEvents = {}
local maskEvents = {}
local fakeWorld = { GetAddress = function() return 0x1234 end }
local current = { level = { canvas = { origin = origin }, cluster_graph = graph } }

Clusters.init({
    Log = function(msg) logs[#logs + 1] = msg end,
    getWorld = function() return fakeWorld end,
    getCamera = function() return camPos end,
    Current = current,
    onReverbChange = function(rev, tr) reverbEvents[#reverbEvents + 1] = { rev = rev, tr = tr } end,
    onWeatherMaskChange = function(masked) maskEvents[#maskEvents + 1] = masked end,
})

Clusters.tick()
eq(current.cluster, 0, "tick 1 starts in exterior cluster 0")
eq(current.reverbPreset, "exterior", "tick 1 sets exterior reverb")
eq(current.clusterWeatherMasked, false, "tick 1 weather unmasked")
eq(#reverbEvents, 1, "one reverb event emitted")
eq(#maskEvents, 1, "one weather mask event emitted")

-- Move inside base interior + roof weather mask.
camPos = { X = 1000.0, Y = -2000.0, Z = 450.0 }
Clusters.tick()
eq(current.cluster, 1, "tick 2 transitions into interior cluster 1")
eq(current.reverbPreset, "interior", "tick 2 updates reverb preset")
eq(current.clusterWeatherMasked, true, "tick 2 masks weather")
eq(reverbEvents[2].tr.connected, true, "tick 2 detected portal connection")
eq(#maskEvents, 2, "weather mask toggle emitted")
assert(#logs >= 3, "transitions and weather toggles logged")

-- World teardown resets cleanly without error.
fakeWorld = nil
Clusters.tick()
fakeWorld = { GetAddress = function() return 0x5678 end }
Clusters.tick()
eq(#reverbEvents, 3, "re-entering new world emits fresh transition")

print("test_clusters: ok")
