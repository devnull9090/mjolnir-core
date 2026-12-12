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
eq(kill_pit, false, "safe arena exempts overlapping kill volume (matches blam-sim)")
local kill_outside, _ = KillFloor.shouldKill({ X = 1500, Y = -100, Z = 50 }, "SWD", arena)
eq(kill_outside, false, "outside safe arena survives when not inside an is_kill volume (matches blam-sim)")
local kill_floor, _ = KillFloor.shouldKill({ X = 0, Y = 0, Z = -7001 }, "GPH", {})
eq(kill_floor, true, "scalar kill_floor still kills")

local shifted = { canvas = { origin = { 1000, -2000, 0 } }, kill_volumes = arena.kill_volumes }
local kill_shifted, _ = KillFloor.shouldKill({ X = 1100, Y = -2100, Z = 50 }, "SWD", shifted)
eq(kill_shifted, false, "canvas.origin shifts kill_volumes matching lifts.lua")

-- Object-placed cylinder & sphere volumes + real_plane3d (n.p - d <= 0) soft ceilings
local mp_kill_only = {
    kill_volumes = {
        { name = "cyl_kill", shape = "cylinder", pos = { 0, 0, 0 }, radius = 300, top = 200, bottom = 50, is_kill = true, soft_kill = true },
    },
    soft_ceilings = {
        { name = "top_wall", kind = "soft_ceiling", planes = { { 0, 0, -1, -1000 } } },
        { name = "oo_zone", kind = "soft_kill", planes = { { -1, 0, 0, -3000 } } },
    },
}
local mp_safe = {
    kill_volumes = {
        { name = "sph_safe", shape = "sphere", pos = { 2000, 0, 0 }, radius = 400, is_safe = true },
        { name = "overlap_kill", shape = "sphere", pos = { 2100, 0, 0 }, radius = 200, is_kill = true, soft_kill = true },
    },
}
local kc, _, ksoft = KillFloor.shouldKill({ X = 100, Y = 0, Z = 100 }, "SWD", mp_kill_only)
eq(kc, true, "inside cylinder kill volume kills")
eq(ksoft, true, "soft_kill volume sets soft flag")
local ks, _ = KillFloor.shouldKill({ X = 2100, Y = 0, Z = 0 }, "SWD", mp_safe)
eq(ks, false, "inside sphere safe volume survives overlapping kill volume")
local kout, _ = KillFloor.shouldKill({ X = 2600, Y = 0, Z = 0 }, "SWD", mp_safe)
eq(kout, false, "outside sphere safe volume survives unless in an is_kill volume")

-- Sword Base regression: small 1x1 safe_zone + spawns outside safe_zone + separate is_kill volume
local sword_like = {
    kill_volumes = {
        { name = "safe_zone", shape = "box", pos = { -12820, -4575, 2800 }, forward = { 1, 0, 0 }, left = { 0, -1, 0 }, up = { 0, 0, 1 }, extents = { 100, 100, 1000 }, is_safe = true },
        { name = "kill_pit", shape = "box", pos = { 0, 0, -500 }, forward = { 1, 0, 0 }, left = { 0, -1, 0 }, up = { 0, 0, 1 }, extents = { 200, 200, 200 }, is_kill = true, soft_kill = true },
    },
}
local swd_spawn, _ = KillFloor.shouldKill({ X = -12000, Y = -3500, Z = 2500 }, "SWD", sword_like)
eq(swd_spawn, false, "Sword Base spawn outside safe_zone survives")
local swd_kill, _, swd_soft = KillFloor.shouldKill({ X = 50, Y = -50, Z = -450 }, "SWD", sword_like)
eq(swd_kill, true, "Sword Base spawn/player inside separate is_kill volume still dies")
eq(swd_soft, true, "Sword Base separate soft_kill volume sets soft flag")

local sc_ok = KillFloor.checkSoftCeilings({ X = 0, Y = 0, Z = 900 }, mp_kill_only)
eq(sc_ok, nil, "below soft ceiling (n.p - d > 0) is playable")
local sc_kind, sc_name, sc_push = KillFloor.checkSoftCeilings({ X = 0, Y = 0, Z = 1050 }, mp_kill_only)
eq(sc_kind, "soft_ceiling", "soft ceiling triggers pushback above z=1000 (n.p - d <= 0)")
eq(sc_name, "top_wall", "soft ceiling name matches")
assert(sc_push and sc_push[3] < -40, "soft ceiling pushes downward along +n")

local sk_kind, sk_name = KillFloor.checkSoftCeilings({ X = 3200, Y = 0, Z = 0 }, mp_kill_only)
eq(sk_kind, "soft_kill", "soft_kill ceiling triggers at x>=3000 (n.p - d <= 0)")
eq(sk_name, "oo_zone", "soft_kill ceiling name matches")

local Triggers = dofile("mods/MJOLNIRLevelLoader/Scripts/triggers.lua")
Triggers.init({ KillFloor = KillFloor })
local combined = {
    kill_volumes = { mp_kill_only.kill_volumes[1], mp_safe.kill_volumes[1] },
}
local snap = Triggers.snapshotFrom(combined, { { handle = 0x1001, pos = { X = 2000, Y = 0, Z = 0 } } })
eq(#snap, 2, "triggers snapshot emits both volumes")
eq(snap[2].occupant_handles[1], 0x1001, "triggers snapshot preserves Blam datum handle")

-- When native Spatial is active, KillFloor.tick() skips getWorld() / biped walks completely.
local worldGets = 0
KillFloor.init({
    Log = function() end,
    getWorld = function() worldGets = worldGets + 1; return nil end,
    isHost = function() return true end,
    Current = { scenario = "GPH", level = {} },
    Script = { send = function() return true end },
    Spatial = { active = function() return true end },
})
KillFloor.tick()
eq(worldGets, 0, "KillFloor.tick skips getWorld when native spatial is active")

-- Gen3/Reach/H4 parity: triangle-soup soft ceilings, slip surfaces, safe_boundary, kill_enabled=false
local gen3Lvl = {
    kill_volumes = {
        { name = "bound", shape = "sphere", pos = { 0, 0, 0 }, radius = 500, safe_boundary = true },
        { name = "disabled_kill", shape = "sphere", pos = { 0, 0, 0 }, radius = 100, is_kill = true, kill_enabled = false },
    },
    soft_ceilings = {
        {
            name = "tri_slip",
            kind = "slip_surface",
            triangles = {
                { 400, -100, 0, 400, 100, 0, 200, 0, 200, 0.707107, 0, 0.707107, 282.8427 },
            },
        },
    },
}
local kInBound = KillFloor.shouldKill({ X = 0, Y = 0, Z = 0 }, "GRD", gen3Lvl)
eq(kInBound, false, "inside safe_boundary with disabled kill volume survives")
local kOutBound, kOutReason, kOutSoft = KillFloor.shouldKill({ X = 900, Y = 0, Z = 0 }, "GRD", gen3Lvl)
eq(kOutBound, true, "outside safe_boundary triggers kill")
eq(kOutSoft, true, "outside safe_boundary is a soft countdown")
assert(kOutReason == "outside safe zone")

local slipKind, slipName, slipVec = KillFloor.checkSoftCeilings({ X = 290, Y = 0, Z = 100 }, gen3Lvl)
eq(slipKind, "slip_surface", "triangle-soup slip_surface triggers inside slab")
eq(slipName, "tri_slip", "slip_surface ceiling name matches")
assert(slipVec and slipVec[1] > 0 and slipVec[3] < slipVec[1], "slip_surface blends downhill tangent into push")
eq(KillFloor.checkSoftCeilings({ X = 800, Y = 800, Z = 100 }, gen3Lvl), nil, "outside triangle edge pad does not trigger")

print("test_kill_floor: ok")
