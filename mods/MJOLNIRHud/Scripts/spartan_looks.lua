-- MJOLNIR HUD: the armor each player of the match chose, as the parts of the
-- Spartan's model, for a scene that shows them as themselves (the victory
-- podium). wardrobe.lua takes what comes out:
--
--     local look = looks.of(seat) or looks.default
--     if look then wardrobe.wear(look) wardrobe.color(look.paint) end
--
-- A choice travels in its player's appearance, and every machine has
-- everybody's. MJOLNIRLevelLoader's DLL notes the numbers of each player its
-- simulation dresses: the set, the set the helmet is from, and the color
-- (native/map_registry/helmet_exports.md). It reads them from the appearance
-- itself, so they are the player's own even when the match shows Mark V
-- in team colors. armor_parts.lua has the parts behind the numbers.
--
-- A seat keeps its last answer after its player left, and in the next match
-- until its new player has been dressed. So ask only for players of this
-- match who have been alive in it.
local Looks = {}

--- `deps`:
---     dll        MJOLNIRLevelLoader\native\mjolnir_map_registry.dll. That
---                file: a copy of it would have dressed nobody
---     loadlib    package.loadlib
---     numbers    armor_parts.lua's table
---     log        takes one line, may be left out
--- With one of them missing, or a DLL too old to have the answer, there is
--- none (nil). Nothing here raises an error.
function Looks.new(deps)
    local self = {}
    local numbers = type(deps.numbers) == "table" and deps.numbers or {}
    local log = deps.log or function() end
    local found, said = {}, {}

    local function sayOnce(what)
        if said[what] then return end
        said[what] = true
        log("looks: " .. what)
    end

    --- An export of the DLL, asked for once, or nil.
    local function export(name)
        if found[name] == nil then
            local ok, fn, why = pcall(deps.loadlib, deps.dll, name)
            found[name] = ok and fn or false
            if not found[name] then sayOnce("no " .. name .. " (" .. tostring(ok and why or fn) .. ")") end
        end
        return found[name] or nil
    end

    --- A look, from a row of armor_parts.lua and the helmet over it.
    local function made(row, head, paint)
        return { variant = row.variant, body = row.body, head = head, paint = paint,
            key = table.concat({ row.body, head or "", paint or "" }, "/") }
    end

    --- The armor of a player who chose none, or nil without the numbers.
    local plain = numbers[numbers.default]
    self.default = plain and made(plain, plain.head) or nil

    -- Match CU5's stock red and blue Spartans for bots and any seat whose
    -- personal choice is unknown. Catalog numbers can change between builds.
    local uniforms = {}
    for _, row in pairs(numbers) do
        if type(row) == "table" and row.head == row.body then
            if row.body == "MKV_Red_001" then uniforms.Red = made(row, row.head) end
            if row.body == "MKV_Blue_001" then uniforms.Blue = made(row, row.head) end
        end
    end
    function self.uniform(team) return uniforms[team] or self.default end

    --- What the player in seat `player` of the simulation (0 to 15) chose:
    --- { variant, body, head, paint, key }, or nil when this machine does not
    --- know. `head` is nil where the helmet is part of the body, and `paint`
    --- without a color of their own. `key` is the same text for the same look.
    function self.of(player)
        local get = export("mjolnir_helmet_get")
        if not get then return nil end
        -- One nil is a player not dressed yet, and nothing at all a call that
        -- could not be made. An answer has all three, with a nil for a number
        -- the player did not send. The third says whether the other set's
        -- helmet was shown during the match. Use the original choice here.
        local ok, body, donor, worn = pcall(get, player)
        if not ok or worn == nil then return nil end
        if body == nil then return self.default end
        local row = numbers[body]
        if not row then
            -- For a number that is no armor the simulation shows the default
            -- too. For one the game has gained, run the generator again.
            sayOnce("no parts for armor " .. tostring(body))
            return self.default
        end
        -- The rule of the match: only between two sets that both mix does
        -- the helmet change, else it is the body's own.
        local other = donor and numbers[donor]
        local head = row.mixes and other and other.mixes and other.head or row.head
        local paints = export("mjolnir_paint_get")
        local okP, paint = pcall(paints, player)
        return made(row, head, okP and paint or nil)
    end

    return self
end

return Looks
