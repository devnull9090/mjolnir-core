-- Which new pickup actors are Halo CE health packs.
--
-- The pack is equipment cloned from the battle rifle ammo pickup
-- (tools/level/build_ctf_flag.sh), so the game gives a pack and a box of
-- battle rifle ammunition the same actor class, and main.lua's pack dresser
-- hears of both. A map may have both: the tag maps resolve other games'
-- battle rifle ammunition to the game's own (defs/level/*-tag-map.json), as
-- a fixed pickup or as an item a random item spot draws.
--
-- The level file says where each is made. A pack appears at a health pack
-- spot (an object labelled `ce_health_pack`; blam_megalo::powerups), and
-- ammunition where the level places it, or at a random item spot whose
-- group can draw it. So a new actor is a pack when the nearest of those
-- places is a pack's, asked once, while the actor is still where it was made.
-- With no place for ammunition in the level, every such actor is a pack.
--
-- Pure tables and arithmetic: tools/tests/test_health_packs.lua runs it
-- without the game.

local HealthPacks = {}

local LABEL = "multiplayer data.megalo label"
local ORDER = "multiplayer data.spawn order"
-- tools/level/gen_ce_level.py's labels, and the type the pack's tag is a
-- clone of (defs/level/palette-map.json, object-types.json).
HealthPacks.PACK_LABEL = "ce_health_pack"
HealthPacks.RANDOM_LABEL = "random_item"
HealthPacks.AMMO_TYPE = "battle_rifle_ammo"

--- Where `level` makes packs and where it can make battle rifle ammunition,
--- in world centimetres: { packs = { {x, y, z}, ... }, ammo = { ... } }.
function HealthPacks.sources(level)
    local out = { packs = {}, ammo = {} }
    if type(level) ~= "table" or type(level.blam) ~= "table" then return out end
    local origin = type(level.canvas) == "table" and type(level.canvas.origin) == "table" and level.canvas.origin
        or { 0, 0, 0 }
    local function at(pos)
        if type(pos) ~= "table" or type(pos[1]) ~= "number" or type(pos[2]) ~= "number"
            or type(pos[3]) ~= "number" then
            return nil
        end
        return { pos[1] + (origin[1] or 0), pos[2] + (origin[2] or 0), pos[3] + (origin[3] or 0) }
    end
    -- The groups that can draw ammunition, by their spots' spawn order.
    local draws = {}
    for _, group in ipairs(type(level.random_items) == "table" and level.random_items or {}) do
        for _, item in ipairs(type(group.items) == "table" and group.items or {}) do
            if item.type == HealthPacks.AMMO_TYPE and type(group.order) == "number" then
                draws[group.order] = true
            end
        end
    end
    for _, o in ipairs(type(level.blam.objects) == "table" and level.blam.objects or {}) do
        local set = type(o.set) == "table" and o.set or {}
        local label = set[LABEL]
        local to = nil
        if label == HealthPacks.PACK_LABEL then
            to = out.packs
        elseif label == HealthPacks.RANDOM_LABEL and draws[tonumber(set[ORDER])] then
            to = out.ammo
        end
        local p = to and at(o.pos)
        if p then to[#to + 1] = p end
    end
    for _, row in ipairs(type(level.blam.equipment) == "table" and level.blam.equipment or {}) do
        local p = row.type == HealthPacks.AMMO_TYPE and at(row.pos)
        if p then out.ammo[#out.ammo + 1] = p end
    end
    return out
end

local function nearest(list, x, y, z)
    local best = nil
    for i = 1, #list do
        local p = list[i]
        local d = (p[1] - x) ^ 2 + (p[2] - y) ^ 2 + (p[3] - z) ^ 2
        if not best or d < best then best = d end
    end
    return best
end

--- Whether an actor of the pack's class made at world (x, y, z) is a pack:
--- the nearest place `sources` makes one is no farther than the nearest
--- place it makes ammunition.
function HealthPacks.isPack(sources, x, y, z)
    local pack = nearest(sources.packs, x, y, z)
    if not pack then return false end
    local ammo = nearest(sources.ammo, x, y, z)
    return not ammo or pack <= ammo
end

return HealthPacks
