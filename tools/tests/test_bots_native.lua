-- Run with: lua tools/tests/test_bots_native.lua

local Bots = dofile("mods/MJOLNIRHud/Scripts/bots.lua")

-- 1) Binary pack decode matching bots_core.h
local hdr = string.pack("<I2I2I2I2i4", 1, 36, 2, 0, 1234)
local rec0 = string.pack("<I4I4BBI2ffffff", 0x22220001, 0x22220001, 1, 0, 0, 1524.0, 609.6, 304.8, 100.0, 0.0, 0.0)
local rec1 = string.pack("<I4I4BBI2ffffff", 0x55550004, 0x44440003, 3, 0, 0, 6096.0, -914.4, 152.4, 0.0, 200.0, 0.0)
local snap, err = Bots.decodeNative(hdr .. rec0 .. rec1)
assert(snap ~= nil, tostring(err))
assert(snap.tick == 1234 and snap.count == 2)
assert(snap.units[1].handle == 0x22220001 and snap.units[1].alive == true and snap.units[1].seated == false)
assert(snap.units[2].handle == 0x55550004 and snap.units[2].placedBy == 0x44440003 and snap.units[2].seated == true)
assert(math.abs(snap.units[1].at[1] - 1524.0) < 0.01)

-- 2) Native active mode skips the 5s full 7-class pool actor scan
local bipedsCalls = 0
local fakeBipeds = {
    CLASSES = { "BP_SpartansBipedActor_C", "BP_EliteBipedActor_C" },
    armed = function() return true end,
    prune = function() return 0 end,
    scan = function() return 0 end,
    count = function() return 10 end,
    of = function() bipedsCalls = bipedsCalls + 1; return {} end,
}

package.loadlib = function(_, sym)
    if sym == "mjolnir_request_put" then return function() return true end end
    return function() return true end
end
Bots.init("mods", function() end, fakeBipeds)
Bots.setNativeReaderForTest(function() return hdr .. rec0 .. rec1 end)
assert(Bots.begin(0, 0, function() end, {}) == true)
local beforeTicks = bipedsCalls
Bots.tick(10.0, {})
assert(bipedsCalls == beforeTicks, "native AI snapshot skipped FULL_SECONDS Bipeds.of() sweep")
assert(#(Bots.nativeUnits() or {}) == 2, "nativeUnits populated from snapshot")

-- Stale fallback: when native returns nil, FULL_SECONDS triggers normal Bipeds.of() sweep
Bots.setNativeReaderForTest(function() return nil, "stale" end)
Bots.tick(20.0, {})
assert(bipedsCalls > beforeTicks, "stale fallback resumes normal Bipeds.of() sweep")

Bots.stop()
Bots.setNativeReaderForTest(nil)
print("test_bots_native: ok")
