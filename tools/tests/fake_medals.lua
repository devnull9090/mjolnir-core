-- A stand-in for MJOLNIRLobby's medal exports (native/lobby/medals_runtime.h)
-- for Lua tests that run without the DLL. The catalogue is read from
-- native/lobby/medals_core.h itself, so titles and glyphs are the real ones;
-- the settling is the C core's in short (test_medals.c tests the real one):
-- hiding within WINDOW for the same player, by what has settled too, then
-- best first.
--
--   local Fake = dofile("tools/tests/fake_medals.lua")
--   local exports = Fake.new()          -- exports[name] = function
--   package.loadlib = function(_, name) return exports[name] end

local Fake = {}

local WINDOW, HISTORY = 0.5, 32 -- MEDALS_WINDOW, MEDALS_HISTORY

local CLASSES = { MEDAL_MULTIKILL = 0, MEDAL_SPREE = 1, MEDAL_OBJECTIVE = 2, MEDAL_SPECIAL = 3,
    MEDAL_ROLE_SPREE = 4, MEDAL_FINESSE = 5, MEDAL_CIRCUMSTANCE = 6 }
local SHOWS = { MEDAL_HIDDEN = 0, MEDAL_CALLOUT = 1, MEDAL_FEED = 2 }

--- name -> { name, title, glyph, colour, class, rank, show, hides = { } }
function Fake.catalogue(path)
    local f = assert(io.open(path or "native/lobby/medals_core.h", "rb"))
    local text = f:read("a")
    f:close()
    local defs = {}
    -- Entries may wrap their hides onto a second line.
    text = text:gsub(",%s*\n%s*{", ", {")
    for name, title, glyph, colour, class, rank, show, hides in
        text:gmatch('{"([%w_]+)", "([^"]+)", "(%w+)", "(%w+)", (MEDAL_[%u_]+), (%d+), (MEDAL_%u+),%s*(%b{})}') do
        local list = {}
        for h in hides:gmatch('"([%w_]+)"') do list[#list + 1] = h end
        defs[name] = { name = name, title = title, glyph = glyph, colour = colour, class = CLASSES[class],
            rank = tonumber(rank), show = SHOWS[show], hides = list }
    end
    -- Medals kept with no victim (MEDALS_NO_VICTIM); every other one needs
    -- an effect of 0 or more (#491).
    local block = text:match("MEDALS_NO_VICTIM%[%]%s*=%s*(%b{})") or "{}"
    for name in block:gmatch('"([%w_]+)"') do
        if defs[name] then defs[name].noVictim = true end
    end
    return defs
end

function Fake.new(path)
    local defs = Fake.catalogue(path)
    local pending, settled, seq = {}, {}, 0
    local exports = {}

    local function hides(by, e)
        if by == e or by.cause ~= e.cause or math.abs(by.at - e.at) > WINDOW then return false end
        for _, h in ipairs(by.def.hides) do if h == e.def.name then return true end end
        return false
    end

    exports.mjolnir_medal_info = function(name)
        local d = defs[name]
        if not d then return nil end
        return d.title, d.glyph, d.colour, d.show, d.class, d.rank, d.noVictim == true
    end

    exports.mjolnir_medal_incident = function(name, cause, effect, at)
        if not defs[name] then return false end
        if (effect or -1) < 0 and not defs[name].noVictim then return false end
        seq = seq + 1
        pending[#pending + 1] = { def = defs[name], cause = cause, effect = effect, at = at or 0, seq = seq }
        return true
    end

    exports.mjolnir_medals_take = function(now, hold)
        local ready, first, waiting = {}, {}, {}
        for _, e in ipairs(pending) do
            if now and hold and now - e.at < hold then
                waiting[#waiting + 1] = e
                goto continue
            end
            first[e.cause] = math.min(first[e.cause] or math.huge, e.seq)
            local hidden = false
            for _, by in ipairs(pending) do hidden = hidden or hides(by, e) end
            for _, by in ipairs(settled) do hidden = hidden or hides(by, e) end
            if not hidden then ready[#ready + 1] = e end
            ::continue::
        end
        -- What settled hides what comes later.
        for _, e in ipairs(pending) do
            if not (now and hold and now - e.at < hold) then settled[#settled + 1] = e end
        end
        while #settled > HISTORY do table.remove(settled, 1) end
        pending = waiting
        table.sort(ready, function(a, b)
            if first[a.cause] ~= first[b.cause] then return first[a.cause] < first[b.cause] end
            if a.def.class ~= b.def.class then return a.def.class < b.def.class end
            if a.def.rank ~= b.def.rank then return a.def.rank > b.def.rank end
            return a.seq < b.seq
        end)
        local lines = {}
        for _, e in ipairs(ready) do
            local d = e.def
            lines[#lines + 1] = string.format("%s|%d|%d|%s|%s|%s|%d\n", d.name, e.cause, e.effect, d.title, d.glyph,
                d.colour, d.show)
        end
        return table.concat(lines)
    end

    exports.mjolnir_medals_reset = function()
        pending, settled = {}, {}
    end

    return exports
end

return Fake
