-- Run from the repository root: lua tools/tests/test_flycam_body.lua
local Body = dofile("mods/MJOLNIRFlyCam/Scripts/body.lua")

local function actor(class, x, y, z, dead)
    return {
        IsValid = function() return not dead end,
        GetClass = function()
            return { GetFName = function() return { ToString = function() return class end } end }
        end,
        K2_GetActorLocation = function() return { X = x, Y = y, Z = z } end,
        GetOwner = function() error("never ask a biped for its owner") end,
    }
end
local SPARTAN = "BP_SpartansBipedActor_C"

-- The pawn is asked for its place and nothing else: a set without a shadow
-- proxy (Stone) has no more than that.
local pawn = actor("BP_MeteoritePawn_C", 3263, 2971, 5522)
local at = assert(Body.anchor(pawn))
assert(at.X == 3263 and at.Y == 2971 and at.Z == 5522)
assert(Body.anchor({}) == nil)

local mine, mate = actor(SPARTAN, 3263, 2971, 5522), actor(SPARTAN, 3340, 2971, 5522)
local gun = actor("BP_AssaultRifle_WeaponActor_C", 3263, 2971, 5522)
local gone = actor(SPARTAN, 3263, 2971, 5522, true)
assert(Body.nearest({ mate, gun, gone, mine }, at) == mine)
assert(Body.nearest({ gun, gone }, at) == nil)
assert(Body.nearest({ actor(SPARTAN, 3263, 2971, 5900) }, at) == nil)      -- out of reach
assert(Body.nearest({}, at) == nil)

assert(Body.near(at, { X = 3300, Y = 2971, Z = 5522 }, Body.REACH))
assert(not Body.near(at, { X = 4000, Y = 2971, Z = 5522 }, Body.REACH))
assert(not Body.near(nil, at, Body.REACH))

-- main.lua no longer looks for the body through the proxy.
local f = assert(io.open("mods/MJOLNIRFlyCam/Scripts/main.lua", "rb"))
local source = f:read("a")
f:close()
assert(not source:find("ShadowLocation", 1, true))

-- A corpse beside the respawn point is not the new body.
assert(not Body.near({ X = 120, Y = 0, Z = 0 }, { X = 0, Y = 0, Z = 0 }, Body.SAME))
assert(Body.near({ X = 10, Y = 5, Z = 0 }, { X = 0, Y = 0, Z = 0 }, Body.SAME))
print("flycam body: ok")
