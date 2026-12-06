-- Run from the repository root with Lua 5.4, or Python + lupa:
-- python -c "from lupa import LuaRuntime; LuaRuntime(encoding=None).execute(open('tools/tests/test_kill_floor.lua','rb').read())"
--
-- MJOLNIRLevelLoader's kill_floor.lua (#234): which floor a map has, and
-- what counts as below it. Loading the module must not need UE4SS.
local KillFloor = dofile("mods/MJOLNIRLevelLoader/Scripts/kill_floor.lua")

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- Gephyrophobia's floor lies between its lowest playable spot (the hill under
-- the bridge, -6192) and the canyon floor (-7657).
local gph = KillFloor.floorFor("GPH", nil)
assert(gph and gph < -6192 and gph > -7657, "GPH's floor sits between the hill and the canyon floor")
eq(KillFloor.floorFor("gph", {}), gph, "map codes in any case")

-- A level's own "kill_floor" wins over the table; a map with neither has none.
eq(KillFloor.floorFor("GPH", { kill_floor = -9000 }), -9000, "the level's own floor")
eq(KillFloor.floorFor("BGL", nil), nil, "Blood Gulch has no floor")
eq(KillFloor.floorFor(nil, { kill_floor = -100 }), -100, "a level floor needs no code")
eq(KillFloor.floorFor("BGL", { kill_floor = "x" }), nil, "a non-number is ignored")

-- Below means strictly below; no floor or no height is never below.
eq(KillFloor.below(-7001, -7000), true, "under the floor")
eq(KillFloor.below(-7000, -7000), false, "on the floor")
eq(KillFloor.below(-6192, -7000), false, "the hill under the bridge")
eq(KillFloor.below(-8000, nil), false, "no floor")
eq(KillFloor.below(nil, -7000), false, "no height")

local arena = {
    kill_volumes = {
        {
            name = "safe_arena",
            pos = { 0, 0, 0 },
            forward = { 1, 0, 0 },
            left = { 0, -1, 0 },
            up = { 0, 0, 1 },
            extents = { 1000, 1000, 500 },
            is_kill = false,
            is_safe = true,
        },
        {
            name = "kill_pit",
            pos = { 400, -600, 0 },
            forward = { 1, 0, 0 },
            left = { 0, -1, 0 },
            up = { 0, 0, 1 },
            extents = { 200, 200, 100 },
            is_kill = true,
            is_safe = false,
        },
    },
}

eq(KillFloor.insideBox({ X = 100, Y = -100, Z = 50 }, arena.kill_volumes[1]), true, "inside safe box")
eq(KillFloor.insideBox({ X = 100, Y = 100, Z = 50 }, arena.kill_volumes[1]), false, "outside safe box Y")
local kill_safe, _ = KillFloor.shouldKill({ X = 100, Y = -100, Z = 50 }, "SWD", arena)
eq(kill_safe, false, "inside safe arena outside kill pit")
local kill_pit, _ = KillFloor.shouldKill({ X = 450, Y = -650, Z = 20 }, "SWD", arena)
eq(kill_pit, true, "nested kill pit inside safe arena")
local kill_outside, _ = KillFloor.shouldKill({ X = 1500, Y = -100, Z = 50 }, "SWD", arena)
eq(kill_outside, true, "outside safe arena")
local kill_floor, _ = KillFloor.shouldKill({ X = 0, Y = 0, Z = -7001 }, "GPH", {})
eq(kill_floor, true, "scalar kill_floor still kills")

local shifted = { canvas = { origin = { 1000, -2000, 0 } }, kill_volumes = arena.kill_volumes }
local kill_shifted, _ = KillFloor.shouldKill({ X = 1100, Y = -2100, Z = 50 }, "SWD", shifted)
eq(kill_shifted, false, "canvas.origin shifts kill_volumes matching lifts.lua")

print("test_kill_floor: ok")
