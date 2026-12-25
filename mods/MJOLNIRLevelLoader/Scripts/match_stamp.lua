-- What a film does not record: the match's game type and the host's settings
-- (docs/theater_replays.md, "Match stamp"). The loader notes them as a match
-- starts, mjolnir_theater.dll puts them beside the film it saved, and the
-- loader stages the same variant when that film plays.
--
-- A stamp may come from another player's film, so only values of the shape
-- the loader itself writes are taken (crates/mjolnir-film/src/stamp.rs).

local MatchStamp = {}

local MAX = 2048
local MARK = "#MJOLNIR%-MATCH "

--- The line for the match about to start: map, game type, settings.
function MatchStamp.line(code, gameType, settings)
    return table.concat({ tostring(code), tostring(gameType), (tostring(settings or ""):gsub("%s", "")) }, "\t") .. "\n"
end

--- A stamp out of its JSON `text`, for the map `code`; nil when it is not one.
function MatchStamp.parse(text, code, decode)
    if type(text) ~= "string" or #text > MAX then return nil end
    local ok, stamp = pcall(decode, text)
    if not ok or type(stamp) ~= "table" or stamp.v ~= 1 then return nil end
    if type(stamp.map) ~= "string" or stamp.map:upper() ~= tostring(code):upper() then return nil end
    if type(stamp.game_type) ~= "string" or not stamp.game_type:match("^[%w_]+$") then return nil end
    if type(stamp.settings) ~= "string" or stamp.settings:match("[^%w_.=;-]") then return nil end
    return stamp
end

--- The stamp of the film at `path`: the file beside it, else the line after
--- a shared film's end marker.
function MatchStamp.load(path, code, decode)
    if type(path) ~= "string" then return nil end
    local f = io.open(path .. ".match.json", "rb")
    if f then
        local text = f:read(MAX + 1)
        f:close()
        return MatchStamp.parse(text, code, decode)
    end
    f = io.open(path, "rb")
    if not f then return nil end
    local size = f:seek("end") or 0
    f:seek("set", math.max(0, size - MAX - 32))
    local tail = f:read(MAX + 32) or ""
    f:close()
    local text = tail:match("^.*\n" .. MARK .. "([^\n]*)\n$")
    return text and MatchStamp.parse(text, code, decode) or nil
end

return MatchStamp
