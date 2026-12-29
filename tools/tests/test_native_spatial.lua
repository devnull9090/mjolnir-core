-- Run with: lua tools/tests/test_native_spatial.lua

local NativeSpatial = dofile("mods/MJOLNIRLevelLoader/Scripts/native_spatial.lua")

local level = {
    canvas = { origin = { 10, 20, 30 } },
    kill_floor = -7000,
    zone_sets = {
        initial_zone_set = 0,
        zone_sets = {
            { index = 0, bsp_indices = { 0 } },
            { index = 1, bsp_indices = { 1, 2 } },
        },
        seams = {
            {
                index = 0,
                from_zone = 0,
                to_zone = 1,
                bidirectional = true,
                hysteresis_cm = 50,
                bounds_min_cm = { 100, -50, -50 },
                bounds_max_cm = { 200, 50, 150 },
            },
        },
    },
    kill_volumes = {
        {
            index = 0,
            name = "Pit Kill Box",
            shape = "box",
            is_kill = true,
            is_safe = false,
            soft_kill = false,
            kill_enabled = true,
            pos = { 0, 0, 0 },
            forward = { 1, 0, 0 },
            left = { 0, 1, 0 },
            up = { 0, 0, 1 },
            extents = { 100, 100, 100 },
        },
    },
    trigger_volumes = {
        {
            name = "Door Trigger",
            shape = "sphere",
            pos = { 500, 0, 0 },
            radius = 100,
        },
    },
    soft_ceilings = {
        {
            name = "Barrier Roof",
            kind = "soft_ceiling",
            planes = { { 0, 0, -1, -500 } },
        },
    },
    cluster_graph = {
        clusters = {
            { index = 10, bsp_index = 0, bounds_min = { -500, -500, -500 }, bounds_max = { 500, 500, 500 } },
        },
        weather_polyhedra = {
            {
                name = "cave_mask",
                bsp_index = 0,
                bounds_min = { -50, -50, 0 },
                bounds_max = { 50, 50, 400 },
                planes = { { 0, 0, 1, -400 } },
            },
        },
    },
}

-- 1) Serialization structure & metadata mapping
local ser = NativeSpatial.serialize(level, "GPH", function(_, l) return l.kill_floor end, nil)
assert(ser.hasAny == true)
assert(ser.text:find("^mjolnir%-spatial 1\n") ~= nil)
assert(ser.text:find("\norigin 10 20 30\n") ~= nil)
assert(ser.text:find("\nfloor %-7000\n") ~= nil)
assert(ser.text:find("\ninit_zone 0\n") ~= nil)
assert(ser.text:find("\nzone 0 1\n") ~= nil)
assert(ser.text:find("\nzone 1 6\n") ~= nil)
assert(ser.text:find("\nseam 0 0 1 1 50 ") ~= nil)
assert(ser.text:find("\nvol 0 9 0 ") ~= nil)
assert(ser.text:find("\nvol 1 24 1 500 0 0 100 Door Trigger\n") ~= nil)
assert(ser.text:find("\nceiling 0 1 Barrier Roof\n") ~= nil)
assert(ser.text:find("\ncluster 10 0 ") ~= nil)
assert(ser.text:find("\nwpoly 1 0 1 ") ~= nil)
assert(ser.text:find("\nend\n$") ~= nil)
assert(#ser.volMeta == 2)
assert(ser.volMeta[1].slot == 0 and ser.volMeta[1].folded == "pit_kill_box")
assert(ser.volMeta[2].slot == 1 and ser.volMeta[2].index == 1 and ser.volMeta[2].folded == "door_trigger")

-- 2) Binary decode + triggers snapshot + trigger event mapping
local function packSample()
    -- flags: hasZone(1) + hasCluster(2) + hasClusterBsp(4) + weatherMasked(8) + hasWpoly(16) = 31
    local hdr = string.pack(NativeSpatial.HEADER_FORM,
        1, 31, 42, 1200, 45,
        1, 6, 10, 0, 1, 1,
        1, 1)
    local units = { 0x1111, 0x2222 }
    local unitBytes = {}
    for s = 0, 15 do
        unitBytes[#unitBytes + 1] = string.pack(NativeSpatial.U32_FORM, units[s + 1] or 0)
    end
    -- Event: slot 1 entered by seat 1 (handle 0x2222)
    local evBytes = string.pack(NativeSpatial.EVENT_FORM, 1, 1, 1, 0x2222)
    -- Occ: slot 1 occupied by seat 0 + seat 1 (mask 3)
    local occBytes = string.pack(NativeSpatial.OCC_FORM, 1, 3)
    return hdr .. table.concat(unitBytes) .. evBytes .. occBytes
end

local decoded, err = NativeSpatial.decode(packSample())
assert(decoded ~= nil, tostring(err))
assert(decoded.generation == 42 and decoded.tick == 1200)
assert(decoded.hasZone and decoded.activeZone == 1 and decoded.activeBspMask == 6)
assert(decoded.hasCluster and decoded.clusterIdx == 10 and decoded.clusterBsp == 0)
assert(decoded.weatherMasked == true and decoded.wpolyIdx == 1)
assert(decoded.softKillRemaining == 4.5)
assert(decoded.seatUnits[0] == 0x1111 and decoded.seatUnits[1] == 0x2222)

local snap = NativeSpatial.buildTriggersSnapshot(decoded, ser.volMeta, { pit_kill_box = false })
assert(#snap == 2)
assert(snap[1].name == "Pit Kill Box" and snap[1].kill_enabled == false and #snap[1].occupant_handles == 0)
assert(snap[2].name == "Door Trigger" and #snap[2].occupant_handles == 2)
assert(snap[2].occupant_handles[1] == 0x1111 and snap[2].occupant_handles[2] == 0x2222)

local evs = NativeSpatial.buildTriggerEvents(decoded, ser.volMeta)
assert(#evs == 1 and evs[1].kind == "enter" and evs[1].folded == "door_trigger" and evs[1].handle == 0x2222)

-- 3) Controller caching & graceful fallback
local setCalls, pollCalls = 0, 0
local pollMode = "ok"
local fakeExports = {
    mjolnir_spatial_set = function(text, isHost)
        setCalls = setCalls + 1
        assert(type(text) == "string" and isHost == true)
        return true, "mock ok"
    end,
    mjolnir_spatial_clear = function() return true end,
    mjolnir_spatial_override = function() return true end,
    mjolnir_spatial_set_zone = function() return true end,
    mjolnir_spatial_poll = function(lastGen)
        pollCalls = pollCalls + 1
        if pollMode == "stale" then return nil, "stale" end
        if lastGen == 42 then return false, 42 end
        return true, 42, packSample()
    end,
    mjolnir_spatial_query_point = function() return 10, 0, true, 1 end,
}

local ns = NativeSpatial.new("native\\", function(_, sym) return fakeExports[sym] end, function() end)
assert(ns.sync("0xWORLD", level, "GPH", true, nil, nil) == true)
assert(ns.sync("0xWORLD", level, "GPH", true, nil, nil) == true)
assert(setCalls == 1) -- uploaded ONCE per world/level

-- Flight limits travel separately, so an old DLL can parse the same
-- spatial text. A translated zero height is meaningful. Missing bounds
-- remain nil even in the middle of the argument list.
local upload
local flightNs = NativeSpatial.new("native\\", function(_, sym)
    if sym ~= "mjolnir_spatial_set" then return fakeExports[sym] end
    return function(text, host, ...)
        upload = table.pack(...)
        assert(not host and text == "mjolnir-spatial 1\norigin 10 20 30\nend\n")
        return true, "mock ok"
    end
end, function() end)
local flight = { game = "halo2", canvas = level.canvas,
    flight_limits = { floor = 0, ceiling = 3352.8, radius = 12192, center = { 10, -20, 30 } } }
assert(flightNs.sync("0xPILOT", flight, "TST", false))
assert(upload.n == 6 and upload[1] == 0 and upload[2] == 3352.8 and upload[3] == 12192)
assert(upload[4] == 10 and upload[5] == -20 and upload[6] == 30)
flight.flight_limits = { ceiling = 4572 }
assert(flightNs.sync("0xNEXT", flight, "TST", false))
assert(upload.n == 6 and not upload[1] and upload[2] == 4572 and not upload[3] and not upload[6])
for _, game in ipairs({ "halo1", "halo2a", "halo3", "haloreach" }) do
    flight.game = game
    local unrelated = NativeSpatial.serialize(flight)
    assert(not unrelated.hasAny and not unrelated.flight)
end
flight.game = "halo2"
flight.flight_limits = { radius = 100, center = { 1, 2 }, floor = math.huge }
assert(not NativeSpatial.serialize(flight).hasAny)

assert(ns.poll() == true and ns.active() == true)
assert(ns.poll() == true and ns.active() == true) -- unchanged fast path
assert(pollCalls == 2)

local st = ns.state()
assert(st.activeZone == 1 and st.clusterIdx == 10 and st.weatherMasked == true and st.wpoly.name == "cave_mask" and st.softKillRemaining == 4.5)
local drained = ns.drainEvents()
assert(#drained == 1 and drained[1].kind == "enter")
assert(#ns.drainEvents() == 0)

pollMode = "stale"
assert(ns.poll() == false and ns.active() == false) -- seamless fallback trigger

-- Missing DLL fallback does not throw
local missingNs = NativeSpatial.new("native\\", function() return nil, "missing" end, function() end)
assert(missingNs.sync("0xW", level, "GPH", true) == false)
assert(missingNs.active() == false)

-- Permanent upload error latches sync attempt (no 250ms re-serialize spam) & control bytes sanitized
local ctrlLevel = {
    kill_volumes = { { name = "bad\a\bvol", shape = "sphere", pos = { 0, 0, 0 }, radius = 10, is_kill = true } },
}
local ctrlSer = NativeSpatial.serialize(ctrlLevel, "BGL", nil, nil)
assert(ctrlSer.text:find("\nvol 0 9 1 0 0 0 10 bad  vol\n", 1, true) ~= nil)
local failCalls = 0
local failNs = NativeSpatial.new("native\\", function(_, sym)
    if sym == "mjolnir_spatial_set" then
        return function() failCalls = failCalls + 1; return nil, "no hook" end
    end
    return function() return true end
end, function() end)
assert(failNs.sync("0xW", level, "GPH", true) == false)
assert(failNs.sync("0xW", level, "GPH", true) == false)
assert(failCalls == 1)

-- 4) Gen3/Reach/H4 triangle-soup soft ceilings, slip surfaces, and safe_boundary volumes
local gen3Level = {
    kill_volumes = {
        { name = "Forge Safe", shape = "sphere", pos = { 0, 0, 0 }, radius = 1000, safe_boundary = true },
    },
    soft_ceilings = {
        {
            name = "Slip Mesh",
            kind = "slip_surface",
            triangles = {
                { -100, -100, 0, 100, -100, 0, 0, 100, 200, 0, -0.707107, 0.707107, 141.421 },
            },
        },
    },
}
local gen3Ser = NativeSpatial.serialize(gen3Level, "GRD", nil, nil)
assert(gen3Ser.text:find("\nvol 0 42 1 0 0 0 1000 Forge Safe\n", 1, true) ~= nil)
assert(gen3Ser.text:find("\nceiling 2 0 Slip Mesh\n", 1, true) ~= nil)
assert(gen3Ser.text:find("\ntri -100 -100 0 ", 1, true) ~= nil)

-- Non-convex triangle-soup ceilings exceeding the 2048-tri budget never degrade into convex c.planes
local tooManyTris = {}
for i = 1, 2049 do
    tooManyTris[i] = { 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0 }
end
local overSer = NativeSpatial.serialize({
    soft_ceilings = {
        { name = "Over Budget", kind = "soft_ceiling", triangles = tooManyTris, planes = { { 0, 0, -1, -100 } } },
    },
}, "SWD", nil, nil)
assert(not overSer.text:find("\nplane ", 1, true), "must not fall back to convex planes when triangles exist")

print("test_native_spatial: ok")
