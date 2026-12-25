-- Run from the repository root with Lua 5.4:
--   lua tools/tests/test_health_packs.lua
--
-- MJOLNIRLevelLoader's health_packs.lua: a health pack and a box of battle
-- rifle ammunition share an actor class, and the level file says which a new
-- actor is by where it was made.
local HealthPacks = dofile("mods/MJOLNIRLevelLoader/Scripts/health_packs.lua")

local LABEL, ORDER = "multiplayer data.megalo label", "multiplayer data.spawn order"

local function spot(label, x, order)
    return { tag = "spot", group = "scenery", pos = { x, 0, 0 }, set = { [LABEL] = label, [ORDER] = order } }
end

local function level(objects, equipment, groups, origin)
    return { canvas = { scenario = "b30", origin = origin or { 0, 0, 0 } },
        blam = { objects = objects, equipment = equipment or {} }, random_items = groups }
end

-- A level with packs and no battle rifle ammunition, as every CE map so far:
-- every actor of the class is a pack, wherever it is.
local plain = HealthPacks.sources(level({ spot("ce_health_pack", 0), spot("ce_health_pack", 5000),
    spot("koth_hill", 100) }, { { type = "pistol_ammo", pos = { 30, 0, 0 } } }))
assert(#plain.packs == 2 and #plain.ammo == 0, "pack spots only")
assert(HealthPacks.isPack(plain, 30, 0, 0), "beside a pistol ammo pickup: still a pack")
assert(HealthPacks.isPack(plain, 99999, 0, 0), "anywhere: a pack")

-- No pack spots: nothing is a pack.
local none = HealthPacks.sources(level({}, { { type = "battle_rifle_ammo", pos = { 0, 0, 0 } } }))
assert(not HealthPacks.isPack(none, 0, 0, 0), "a level without pack spots")
assert(not HealthPacks.isPack(HealthPacks.sources(nil), 0, 0, 0), "no level")

-- Fixed battle rifle ammunition beside a pack spot: each actor is what the
-- nearer place makes (a pack is made 0.1 world units above its spot).
local fixed = HealthPacks.sources(level({ spot("ce_health_pack", 0) },
    { { type = "battle_rifle_ammo", pos = { 200, 0, 0 } }, { type = "overshield", pos = { 10, 0, 0 } } }))
assert(#fixed.ammo == 1, "one place for ammunition")
assert(HealthPacks.isPack(fixed, 0, 0, 30.48), "made over the pack spot")
assert(not HealthPacks.isPack(fixed, 200, 0, 12), "made where the ammunition is placed")
assert(not HealthPacks.isPack(fixed, 150, 0, 0), "nearer the ammunition")

-- A random item spot counts only if its group can draw the ammunition: the
-- group is the one whose number is the spot's spawn order.
local groups = {
    { slot = 0, order = 1, items = { { type = "overshield" }, { type = "active_camouflage" } } },
    { slot = 0, order = 2, items = { { type = "pistol_ammo" }, { type = "battle_rifle_ammo" } } },
}
local drawn = HealthPacks.sources(level({ spot("ce_health_pack", 0), spot("random_item", 50, "1"),
    spot("random_item", 400, "2") }, {}, groups))
assert(#drawn.ammo == 1 and drawn.ammo[1][1] == 400, "only the group that draws ammunition")
assert(HealthPacks.isPack(drawn, 50, 0, 0), "at the powerup spot: a pack's place is nearer")
assert(not HealthPacks.isPack(drawn, 400, 0, 0), "at the ammunition spot")

-- Positions are from the canvas origin; actors are in the world.
local moved = HealthPacks.sources(level({ spot("ce_health_pack", 0) },
    { { type = "battle_rifle_ammo", pos = { 200, 0, 0 } } }, nil, { 1000, 0, 0 }))
assert(HealthPacks.isPack(moved, 1000, 0, 0) and not HealthPacks.isPack(moved, 1200, 0, 0), "the canvas origin")

print("health packs: ok")
