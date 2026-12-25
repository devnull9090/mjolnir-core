-- Pickups drawn at random by weight (docs/ce_map_conversion.md, "Random
-- items").
--
-- Halo 1 and Halo 2 place a pickup from an item collection, and draw one of
-- its items by weight each time the spot spawns. A converted map places a
-- spot for each (an object labelled `random_item`, its spawn order its
-- group's number) and lists the groups in its level's `random_items`: the
-- group's number (`order`), the pool slot it takes, the families that play
-- with it, the respawn time, and each item's object type and weight
-- (tools/level/gen_ce_level.py). Groups no family shares may take the same
-- slot: only the playing family's is written.
--
-- The draw itself is the game variant's script (crates/blam-megalo,
-- random_items.rs), which every map shares: it carries a pool of slots whose
-- numbers are 16-bit fields, all zero as written, and the variant's
-- `<mode>.layout.json` says where each sits (`mjolnir megalo write
-- --vehicle-label-pool`). When a match starts the loader writes the map's
-- groups for the game type's family into those fields, once. Every machine
-- writes the same numbers from the same level file. A group that cannot be
-- written is left out alone, and its spots stay empty.
--
-- A variant declares the object types its script uses as a bitset, and the
-- simulation drops the script of one that declares a type the installed
-- object type list lacks. The pool declares none as written, so the shared
-- variants run on any CE runtime pack; the loader sets the bit of each type
-- the map's groups can create (the layout's `object_type_bits`), and only a
-- map with random items needs the list that has them.
--
-- Plain arithmetic, no bitwise operators: the release lint reads mods as
-- LuaJIT + 5.2.

local RandomItems = {}

local unpack = table.unpack or unpack

--- The level's groups that `family` plays with, in the level's order.
function RandomItems.groupsFor(randomItems, family)
    local out = {}
    for _, group in ipairs(type(randomItems) == "table" and randomItems or {}) do
        for _, f in ipairs(type(group.families) == "table" and group.families or {}) do
            if f == family then
                out[#out + 1] = group
                break
            end
        end
    end
    return out
end

--- A group's numbers as the script holds them (`Group::numbers` in
--- random_items.rs), for a slot of `items` items at `tickRate` ticks a
--- second; or nil and why.
function RandomItems.numbers(group, items, tickRate, never)
    local list = type(group.items) == "table" and group.items or {}
    if #list < 1 or #list > items then return nil, #list .. " item(s); a slot holds 1 to " .. items end
    local total = 0
    for _, item in ipairs(list) do
        local w, t = item.weight, item.object_type
        if type(w) ~= "number" or w < 1 or w % 1 ~= 0 then return nil, "a weight is not a whole number of 1 or more" end
        if type(t) ~= "number" or t < 0 or t > 32767 or t % 1 ~= 0 then return nil, "an item has no object type" end
        total = total + w
    end
    if total > 32767 then return nil, "the weights sum past 32767" end
    local seconds = group.respawn_seconds
    if type(seconds) ~= "number" or seconds < 0 or seconds % 1 ~= 0 then return nil, "no respawn time" end
    -- 0 never comes back; the countdown is 16 bits, so a longer time is cut.
    local respawn = seconds == 0 and never or math.min(seconds * tickRate, 32767)
    local out = { respawn = respawn, total = { total, total }, thresholds = {}, types = {} }
    local sum = 0
    for i = 1, items do
        local item = list[i]
        if item then sum = sum + item.weight end
        if i < items then out.thresholds[i] = item and sum or total end
        out.types[i] = (item or list[#list]).object_type
    end
    return out
end

--- The number of `bits` bits at bit `at` of `bytes`, most significant first.
local function read(bytes, at, bits)
    local value = 0
    for k = at, at + bits - 1 do
        local byte = bytes:byte(math.floor(k / 8) + 1)
        value = value * 2 + math.floor(byte / 2 ^ (7 - k % 8)) % 2
    end
    return value
end

--- Every field of a slot, as {name, bit}, or nil if the layout lacks one.
local function slotFields(slot, items)
    if type(slot) ~= "table" then return nil end
    local out = {}
    local function one(name, at)
        if type(at) ~= "number" or at % 1 ~= 0 then return false end
        out[#out + 1] = { name, at }
        return true
    end
    local function list(name, from, n)
        if type(from) ~= "table" then return false end
        for i = 1, n do
            if not one(name, from[i]) then return false end
        end
        return true
    end
    if list("order", slot.order, 2) and one("respawn", slot.respawn) and list("total", slot.total, 2)
        and list("thresholds", slot.thresholds, items - 1) and list("types", slot.types, items) then
        return out
    end
    return nil
end

--- `bytes` with the map's `groups` written into the variant's slots, as
--- `layout` (its layout.json's `random_items`) places them. Returns the
--- bytes, how many groups went in, and a list of the groups left out and
--- why (each such group's spots stay empty; the others are written).
---
--- Or nil and why, the variant untouched, when the layout is not this
--- variant's: every field must lie in the pool's own extent, inside the
--- file, and the pool must be idle (all its numbers and its types' bits 0,
--- as `megalo write` leaves them), which the wrong file's bits at those
--- places would not be.
function RandomItems.apply(bytes, layout, groups)
    if type(layout) ~= "table" or type(layout.slots) ~= "table" or layout.bits ~= 16
        or type(layout.items) ~= "number" or type(layout.tick_rate) ~= "number"
        or type(layout.never) ~= "number" or type(layout.max_order) ~= "number" then
        return nil, "the variant has no random item pool"
    end
    local extent = layout.extent
    if type(extent) ~= "table" or type(extent[1]) ~= "number" or type(extent[2]) ~= "number"
        or extent[1] < 0 or extent[2] > #bytes * 8 or extent[1] > extent[2] then
        return nil, "the variant's layout gives its random item pool no place in this variant"
    end
    -- Each type a slot may name, and the bit that declares it.
    local can = {}
    local typeBits = type(layout.object_type_bits) == "table" and layout.object_type_bits or {}
    for i, t in ipairs(type(layout.object_types) == "table" and layout.object_types or {}) do
        local bit = typeBits[i]
        if type(bit) ~= "number" or bit % 1 ~= 0 or bit < 0 then
            return nil, "the variant's layout does not say how to declare object type " .. tostring(t)
        end
        if bit >= #bytes * 8 or read(bytes, bit, 1) ~= 0 then
            return nil, "the variant's layout is not this variant's: object type " .. tostring(t)
                .. "'s bit is outside the file or set already"
        end
        can[t] = bit
    end
    local slots = {}
    for j, slot in ipairs(layout.slots) do
        local fields = slotFields(slot, layout.items)
        if not fields then return nil, "the variant's layout lacks a field of slot " .. (j - 1) end
        for _, f in ipairs(fields) do
            if f[2] < extent[1] or f[2] + 16 > extent[2] then
                return nil, "the variant's layout puts slot " .. (j - 1) .. "'s " .. f[1] .. " outside its pool"
            end
            if read(bytes, f[2], 16) ~= 0 then
                return nil, "the variant's layout is not this variant's: slot " .. (j - 1) .. "'s " .. f[1]
                    .. " is not 0 (or the pool is filled already)"
            end
        end
        slots[j] = fields
    end
    local maxOrder = layout.max_order
    local writes, skipped, written = {}, {}, 0
    local filled, orders = {}, {}
    for _, group in ipairs(groups or {}) do
        local name = "group " .. tostring(group.order) .. " (slot " .. tostring(group.slot) .. ")"
        local fields = type(group.slot) == "number" and slots[group.slot + 1]
        local n, why
        if not fields then
            why = "no such slot in the variant's pool"
        elseif filled[group.slot] then
            why = "the slot is filled already"
        elseif type(group.order) ~= "number" or group.order % 1 ~= 0 or group.order < 1 or group.order > maxOrder then
            why = "its number is not a spawn order of 1 to " .. maxOrder
        elseif orders[group.order] then
            why = "its number is another group's"
        else
            n, why = RandomItems.numbers(group, layout.items, layout.tick_rate, layout.never)
        end
        if n then
            for _, t in ipairs(n.types) do
                if not can[t] then
                    n, why = nil, "the variant cannot create object type " .. t
                    break
                end
            end
        end
        if n then
            filled[group.slot], orders[group.order] = true, true
            written = written + 1
            for _, t in ipairs(n.types) do writes[#writes + 1] = { can[t], 1, 1 } end
            local values = { order = { group.order, group.order }, respawn = { n.respawn }, total = n.total,
                thresholds = n.thresholds, types = n.types }
            local seen = {}
            for _, f in ipairs(fields) do
                seen[f[1]] = (seen[f[1]] or 0) + 1
                writes[#writes + 1] = { f[2], values[f[1]][seen[f[1]]], 16 }
            end
        else
            skipped[#skipped + 1] = name .. ": " .. tostring(why)
        end
    end
    if #writes == 0 then return bytes, 0, skipped end
    local out = { bytes:byte(1, -1) }
    for _, w in ipairs(writes) do
        local at, value = w[1], w[2]
        if value < 0 then value = value + 65536 end   -- two's complement
        for i = w[3] - 1, 0, -1 do
            local bit = math.floor(value / 2 ^ i) % 2
            local index = math.floor(at / 8) + 1
            local weight = 2 ^ (7 - at % 8)
            local current = math.floor(out[index] / weight) % 2
            out[index] = out[index] + (bit - current) * weight
            at = at + 1
        end
    end
    -- string.char in chunks: very long argument lists overflow the stack.
    local parts = {}
    for i = 1, #out, 4096 do
        parts[#parts + 1] = string.char(unpack(out, i, math.min(i + 4095, #out)))
    end
    return table.concat(parts), written, skipped
end

return RandomItems
