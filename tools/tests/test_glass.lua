-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_glass.lua
--
-- MJOLNIRLevelLoader's glass.lua: which sheet of glass a break names. The
-- shards are Headlong's, as split_breakable_glass.py writes them.
local Glass = dofile("mods/MJOLNIRLevelLoader/Scripts/glass.lua")

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- Three neighbours in one window; their boxes overlap.
local window = {
    { sheet = 30, instance = 0, set = 30, slots = { 60, 61 }, min = {-4724.4,-2926.1,2119.2}, max = {-4578.1,-2926.1,2453.6}, panes = {{{-4724,-2926,2393},{-4713,-2926,2438},{-4686,-2926,2430}},{{-4724,-2926,2393},{-4714,-2926,2220},{-4592,-2926,2119}},{{-4686,-2926,2430},{-4661,-2926,2454},{-4613,-2926,2394}},{{-4686,-2926,2430},{-4592,-2926,2119},{-4578,-2926,2253}},{{-4724,-2926,2393},{-4686,-2926,2430},{-4592,-2926,2119}},{{-4686,-2926,2430},{-4613,-2926,2394},{-4578,-2926,2253}}} },
    { sheet = 33, instance = 0, set = 33, slots = { 66, 67 }, min = {-4613,-2926.1,2119.2}, max = {-4382,-2926.1,2453.6}, panes = {{{-4613,-2926,2394},{-4600,-2926,2432},{-4555,-2926,2454}},{{-4613,-2926,2394},{-4578,-2926,2253},{-4540,-2926,2214}},{{-4555,-2926,2454},{-4410,-2926,2454},{-4382,-2926,2335},{-4423,-2926,2303}},{{-4592,-2926,2119},{-4578,-2926,2253},{-4540,-2926,2214}},{{-4613,-2926,2394},{-4555,-2926,2454},{-4423,-2926,2303}},{{-4613,-2926,2394},{-4423,-2926,2303},{-4410,-2926,2171}},{{-4613,-2926,2394},{-4410,-2926,2171},{-4540,-2926,2214}}} },
    { sheet = 35, instance = 0, set = 35, slots = { 70, 71 }, min = {-4724.4,-2926.1,1966}, max = {-4568.5,-2926.1,2220.4}, panes = {{{-4715,-2926,1986},{-4708,-2926,2043},{-4568,-2926,1966},{-4692,-2926,1966}},{{-4724,-2926,2063},{-4724,-2926,2178},{-4714,-2926,2220}},{{-4724,-2926,2063},{-4708,-2926,2043},{-4568,-2926,1966}},{{-4724,-2926,2063},{-4714,-2926,2220},{-4592,-2926,2119}},{{-4724,-2926,2063},{-4592,-2926,2119},{-4568,-2926,1966}}} },
}
-- A sliver bent round its neighbour: the middle of its box lies on shard 0.
local bent = {
    { sheet = 0, instance = 0, set = 0, slots = { 0, 1 }, min = {-5226.6,2494.5,2316.4}, max = {-5226.6,2699.3,2424.2}, panes = {{{-5227,2699,2348},{-5227,2686,2316},{-5227,2665,2408},{-5227,2686,2402}},{{-5227,2686,2316},{-5227,2561,2326},{-5227,2510,2399}},{{-5227,2686,2316},{-5227,2665,2408},{-5227,2657,2418}},{{-5227,2686,2316},{-5227,2547,2316},{-5227,2561,2326}},{{-5227,2561,2326},{-5227,2547,2316},{-5227,2507,2325}},{{-5227,2561,2326},{-5227,2510,2399},{-5227,2494,2386}},{{-5227,2686,2316},{-5227,2510,2399},{-5227,2506,2424}},{{-5227,2686,2316},{-5227,2506,2424},{-5227,2628,2424}},{{-5227,2686,2316},{-5227,2628,2424},{-5227,2657,2418}},{{-5227,2561,2326},{-5227,2507,2325},{-5227,2494,2343}},{{-5227,2561,2326},{-5227,2494,2343},{-5227,2494,2386}}} },
    { sheet = 4, instance = 0, set = 4, slots = { 8, 9 }, min = {-5226.6,2494.5,2316.4}, max = {-5226.6,2547.3,2342.6}, panes = {{{-5227,2547,2316},{-5227,2494,2316},{-5227,2507,2325}},{{-5227,2507,2325},{-5227,2494,2316},{-5227,2494,2343}}} },
}
local function level(sheets) return { { id = "terrain" }, { id = "glass", breakables = sheets } } end
local function named(sheets, p, broken, again)
    local sheet, key = Glass.pick(level(sheets), p, broken or {}, again)
    return sheet and sheet.sheet, key
end
local function middle(pane)
    local c = { 0, 0, 0 }
    for _, q in ipairs(pane) do for i = 1, 3 do c[i] = c[i] + q[i] / #pane end end
    return c
end

-- A shot anywhere on a shard names that shard, whatever box it is also in.
for _, sheets in ipairs({ window, bent }) do
    for _, s in ipairs(sheets) do
        for _, pane in ipairs(s.panes) do
            local p = middle(pane)
            eq(named(sheets, p), s.sheet, "a hit on shard " .. s.sheet)
        end
    end
end
-- By the nearest middle of a box, as whole sheets are picked, this hit on
-- shard 35 would name shard 30.
local plain = {}
for i, s in ipairs(window) do plain[i] = { sheet = s.sheet, min = s.min, max = s.max, slots = s.slots } end
local low = { -4700, -2926.1, 2200 }
eq(named(window, low), 35)
eq(named(plain, low), 30, "whole sheets go by their middles")

-- A point at the middle of a shard's box names that shard, though a
-- neighbour may cover it.
for _, sheets in ipairs({ window, bent }) do
    for _, s in ipairs(sheets) do
        local p = {}
        for i = 1, 3 do p[i] = (s.min[i] + s.max[i]) / 2 end
        eq(named(sheets, p), s.sheet, "the middle of shard " .. s.sheet)
    end
end

-- A melee touches off the glass; a point further off names nothing.
eq(named(window, { low[1], low[2] + 20, low[3] }), 35, "20 cm in front")
eq(named(window, { low[1], low[2] + 40, low[3] }), nil, "40 cm in front")

-- A shard that is gone stays the one meant: its neighbour must not go for it.
local _, key = named(window, low)
eq(key, "35/0/35")
local broken = { [key] = true }
eq(named(window, low, broken), 35, "a second event for a broken shard")
-- One blast at the corner three shards share names one point three times.
local corner, got = { -4600, -2926.1, 2130 }, {}
broken = {}
for i = 1, 3 do
    local s, k = named(window, corner, broken, i > 1)
    got[i], broken[k] = s, true
end
table.sort(got)
eq(table.concat(got, " "), "30 33 35", "each shard of one blast")
eq(named(window, corner, broken, true), nil, "none left")

-- A sheet's slots on both meshes of a level go together.
local both = { { id = "opaque", breakables = { { sheet = 3, instance = 8, set = 0, slots = { 5 }, min = { 0, 0, 0 }, max = { 100, 0, 100 } } } },
    { id = "clear", breakables = { { sheet = 3, instance = 8, set = 0, slots = { 2, 3 }, min = { 0, 0, 0 }, max = { 100, 0, 100 } },
        { sheet = 4, instance = 9, set = 0, slots = { 4 }, min = { 200, 0, 0 }, max = { 300, 0, 100 } } } } }
local sheet = Glass.pick(both, { 50, 0, 50 }, {})
local pieces = Glass.pieces(both, sheet)
eq(#pieces, 2)
eq(pieces[1].item.id .. pieces[2].item.id .. #pieces[2].slots, "opaqueclear2")
-- They are one sheet: a second break at the point goes to the next shard, not
-- to the first one's slots on the other mesh.
local twins = { { id = "opaque", breakables = { window[1], window[2], window[3] } },
    { id = "clear", breakables = { window[1], window[2], window[3] } } }
broken, got = {}, {}
for i = 1, 3 do
    local s, k = Glass.pick(twins, corner, broken, i > 1)
    got[i], broken[k] = s.sheet, true
end
table.sort(got)
eq(table.concat(got, " "), "30 33 35", "each shard once, though both meshes list it")

-- Chips: three by three on a whole sheet (Turf's narrowest, 124 cm by 323),
-- fewer on a small shard, always on the glass's own plane.
eq(#Glass.chips({ min = { -2028.9, -4252.7, 149.7 }, max = { -1905.3, -4252.7, 473.1 } }), 9)
eq(#Glass.chips(window[1]), 9)
eq(#Glass.chips(bent[2]), 1)
-- Many shards in one blast: no more than 64 between them.
for _, breaks in ipairs({ 2, 8, 64 }) do
    assert(#Glass.chips(window[1], breaks) * breaks <= 64, breaks .. " shards at once")
    assert(#Glass.chips(window[1], breaks) > 0)
end
eq(#Glass.chips(plain[1], 6), 9, "whole sheets as ever")
for _, at in ipairs(Glass.chips(window[1])) do eq(at[2], -2926.1) end

print("glass: every check passed")
