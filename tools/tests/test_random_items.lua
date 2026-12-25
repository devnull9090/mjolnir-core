-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_random_items.lua
--
-- MJOLNIRLevelLoader's random_items.lua: a map's random item groups written
-- into a game variant's slots, against the variants `mjolnir megalo write`
-- makes (tools/tests/fixtures/random_items):
--   <mode>.mglo, <mode>.layout.json   --mode <mode> --vehicle-label-pool
--   <mode>_filled.mglo                the same with --random-items level.json
-- A test of blam-cli holds them to the writer, and writes them again with
-- MJOLNIR_UPDATE_FIXTURES=1 (crates/blam-cli/src/megalo.rs).
local RandomItems = dofile("mods/MJOLNIRLevelLoader/Scripts/random_items.lua")
local VehicleSets = dofile("mods/MJOLNIRLevelLoader/Scripts/vehicle_sets.lua")
local Json = dofile("mods/MJOLNIRLevelLoader/Scripts/json.lua")

local DIR = "tools/tests/fixtures/random_items/"

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function read(path)
    local f = assert(io.open(path, "rb"), path)
    local data = f:read("a")
    f:close()
    return data
end

local level = Json.decode(read(DIR .. "level.json"))

-- The groups a game type plays with, by its family.
local function slots(groups)
    local out = {}
    for _, g in ipairs(groups) do out[#out + 1] = g.slot end
    return table.concat(out, ",")
end
-- Slayer's own group and CTF's own share slot 1: no game type plays with both.
eq(slots(RandomItems.groupsFor(level.random_items, "slayer")), "0,1,7", "Slayer's groups")
eq(slots(RandomItems.groupsFor(level.random_items, "ctf")), "0,1", "CTF's groups")
eq(slots(RandomItems.groupsFor(level.random_items, "juggernaut")), "", "a family no group lists")
eq(slots(RandomItems.groupsFor(nil, "slayer")), "", "a level without random items")

-- A group's numbers: even weights halve the range, uneven ones keep their
-- ratio, and the slots past the last item can never be drawn.
local n = assert(RandomItems.numbers(level.random_items[1], 4, 60, -2))
eq(n.respawn, 3600, "60 seconds of ticks")
eq(table.concat(n.total, ","), "2,2", "50/50 total")
eq(table.concat(n.thresholds, ","), "1,2,2", "50/50 thresholds")
eq(table.concat(n.types, ","), "22,21,21,21", "50/50 types")
n = assert(RandomItems.numbers(level.random_items[3], 4, 60, -2))
eq(n.respawn, -2, "never comes back")
eq(table.concat(n.thresholds, ","), "9,16,20", "90/70/40 thresholds")
n = assert(RandomItems.numbers(level.random_items[4], 4, 60, -2))
eq(n.respawn, 32767, "a wait past the countdown's 16 bits is cut")
eq(table.concat(n.thresholds, ","), "1,3,6", "four items' thresholds")
eq(table.concat(n.types, ","), "5,10,3,2", "four items' types")
eq(RandomItems.numbers({ items = {}, respawn_seconds = 30 }, 4, 60, -2), nil, "no items")
eq(RandomItems.numbers({ items = { { object_type = 1, weight = 0.5 } }, respawn_seconds = 30 }, 4, 60, -2), nil,
    "a fractional weight")

-- Written into the variant, the groups make the file `megalo write
-- --random-items` makes from the same level.
-- (Warfare has no family of its own and plays as Slayer; its script keeps
-- the pool's working numbers on each spot.)
for _, mode in ipairs({ "slayer", "ctf", "warfare" }) do
    local idle = read(DIR .. mode .. ".mglo")
    local layout = Json.decode(read(DIR .. mode .. ".layout.json"))
    local groups = RandomItems.groupsFor(level.random_items, VehicleSets.spawnFamily(mode, level.game))
    local out, count, skipped = RandomItems.apply(idle, layout.random_items, groups)
    eq(count, #groups, mode .. ": groups written")
    eq(#skipped, 0, mode .. ": groups left out")
    assert(out ~= idle, mode .. ": the variant changed")
    assert(out == read(DIR .. mode .. "_filled.mglo"), mode .. ": the loader's variant is the writer's")
    -- Each type the groups name is declared, and no other of the pool's.
    local function bitAt(data, at)
        return math.floor(data:byte(math.floor(at / 8) + 1) / 2 ^ (7 - at % 8)) % 2
    end
    local named = {}
    for _, g in ipairs(groups) do
        for _, item in ipairs(g.items) do named[item.object_type] = true end
    end
    for i, t in ipairs(layout.random_items.object_types) do
        local at = layout.random_items.object_type_bits[i]
        eq(bitAt(idle, at), 0, mode .. ": the idle pool does not declare type " .. t)
        eq(bitAt(out, at), named[t] and 1 or 0, mode .. ": type " .. t .. " declared")
    end
    -- The loader rewrites the object filters first, from `filters_at` to the
    -- end of the stream, so every bit written here must sit before them.
    for _, at in ipairs(layout.random_items.object_type_bits) do
        assert(at < layout.filters_at, mode .. ": a type's bit is past the filters")
    end
    assert(layout.random_items.extent[2] <= layout.filters_at, mode .. ": the pool's fields are past the filters")
    -- No groups: the variant as it was.
    local same, none = RandomItems.apply(idle, layout.random_items, {})
    assert(same == idle and none == 0, mode .. ": nothing to write")
    -- The filters VehicleSets appends come after the pool's numbers.
    assert(layout.filters_at > layout.random_items.slots[#layout.random_items.slots].types[layout.random_items.items],
        mode .. ": the filters follow the slots")
end

-- One group that cannot be written is left out alone: the others go in, and
-- the variant is the one written without it.
local idle = read(DIR .. "slayer.mglo")
local layout = Json.decode(read(DIR .. "slayer.layout.json")).random_items
local slayer = RandomItems.groupsFor(level.random_items, "slayer")
local function copy(group, changes)
    local out = {}
    for k, v in pairs(group) do out[k] = v end
    for k, v in pairs(changes) do out[k] = v end
    return out
end
local function left_out(bad, label)
    local with = { slayer[1], bad, slayer[2], slayer[3] }
    local out, count, skipped = RandomItems.apply(idle, layout, with)
    assert(out, label .. ": the rest is written")
    eq(count, 3, label .. ": groups written")
    eq(#skipped, 1, label .. ": groups left out")
    assert(skipped[1]:find("group " .. tostring(bad.order), 1, true), label .. ": the log line names the group")
    assert(out == read(DIR .. "slayer_filled.mglo"), label .. ": the variant is the one without it")
end
local spare = { object_type = 22, weight = 1 }
left_out({ slot = 8, order = 9, respawn_seconds = 30, items = { spare } }, "a slot past the pool")
left_out(copy(slayer[1], { order = 9 }), "a slot twice")
left_out({ slot = 3, order = 9, respawn_seconds = 30, items = { { object_type = 19, weight = 1 } } },
    "a type the script cannot create")
left_out({ slot = 3, order = 9, respawn_seconds = 30, items = { { object_type = 22, weight = 0.5 } } },
    "a fractional weight")
left_out({ slot = 3, order = 9, respawn_seconds = 30, items = {} }, "no items")
left_out({ slot = 3, order = 0, respawn_seconds = 30, items = { spare } }, "the idle slots' number")
left_out({ slot = 3, order = 101, respawn_seconds = 30, items = { spare } }, "a number past a spawn order")
left_out({ slot = 3, order = slayer[1].order, respawn_seconds = 30, items = { spare } }, "another group's number")
left_out({ slot = 3, respawn_seconds = 30, items = { spare } }, "no number")
-- Nothing of a group left out is written: not its types' bits either.
do
    local out = RandomItems.apply(idle, layout,
        { { slot = 3, order = 9, respawn_seconds = 30, items = { { object_type = 23, weight = 1 }, { object_type = 19, weight = 1 } } } })
    assert(out == idle, "a group left out changes nothing")
end

-- Refused whole, with the reason: a variant without the pool, and a layout
-- that is not this variant's (a field outside the pool's extent or the file,
-- a pool that is not idle where the layout says it is, a field missing).
local group = slayer[1]
local function refused(l, bytes, label, expect)
    local out, why = RandomItems.apply(bytes or idle, l, { group })
    assert(out == nil and type(why) == "string", label)
    assert(why:find(expect, 1, true), label .. ": " .. why)
end
local function changed(change)
    local l = Json.decode(read(DIR .. "slayer.layout.json")).random_items
    change(l)
    return l
end
refused(nil, nil, "no pool", "no random item pool")
refused(changed(function(l) l.extent = nil end), nil, "no extent", "no place in this variant")
refused(changed(function(l) l.slots[1].respawn = #idle * 8 end), nil, "a field past the file", "outside its pool")
-- Inside the file but outside the pool: other fields of the variant.
refused(changed(function(l) l.slots[1].respawn = l.extent[2] end), nil, "a field past the pool", "outside its pool")
refused(changed(function(l) l.slots[2].types[1] = l.extent[1] - 16 end), nil, "a field before the pool", "outside its pool")
refused(changed(function(l) l.extent[2] = #idle * 8 + 1 end), nil, "an extent past the file", "no place in this variant")
refused(changed(function(l) l.slots[3].order = nil end), nil, "a slot without a field", "lacks a field of slot 2")
-- Another variant's layout: the bits it names are not an idle pool's here.
refused(Json.decode(read(DIR .. "ctf.layout.json")).random_items, nil, "CTF's layout on Slayer", "not this variant's")
refused(layout, read(DIR .. "slayer_filled.mglo"), "a pool filled already", "not this variant's")
-- A layout from before the types' bits were listed cannot declare them.
refused(changed(function(l) l.object_type_bits = nil end), nil, "no type bits", "how to declare object type")

print("random items: ok")
