-- MJOLNIR HUD: why a player left, for the feed's line about it
-- (docs/multiplayer_hud.md, "Why a player left").
--
-- The game's own `player_quit` says only that a player went. The host can
-- tell more from what it hears over the controller RPCs, the ones
-- MJOLNIRLobby's messages ride:
--
--   client -> host   ServerExecRPC "MJOLNIR|leaves"    a client whose HUD says when it
--                    leaves; sent with each match-id ask and once its seat is settled
--   client -> host   ServerExecRPC "MJOLNIR|leaving"   that client leaving on purpose:
--                    SAVE AND EXIT (EndCampaign), or MJOLNIRLobby's own LeaveGame
--   client -> host   ServerExecRPC "MJOLNIR|leaving|<kicked|banned|removed>"
--                    the same leave when the host had sent it back: the client
--                    heard the lobby's MJOLNIR|kick|<why>|<code>[|<reason>|<detail>]
--                    first. A client RPC runs only on the client, so the host's
--                    own hook never sees the kick.
--
-- and decides when the game says the player quit:
--
--   kicked, banned, removed   the notice says the host sent them back
--   left                      a plain notice came
--   lost                      no notice, from a client that sends them
--   nil                       a client too old to say, or a bot: "left the game", as before
--
-- then tells every client:  ClientMessage "MJOLNIR|left|<index>|<why>"
--
-- A notice crosses on Unreal's connection and the quit in the Blam
-- simulation, so either can come first. The host holds a quit's line up to
-- HOST_WAIT seconds for a notice; a client holds its line up to CLIENT_WAIT
-- seconds for the host's word, and without it shows the plain line.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Leave = {}

Leave.HELLO = "MJOLNIR|leaves"
Leave.NOTICE = "MJOLNIR|leaving"
Leave.PREFIX = "MJOLNIR|left|"
Leave.KICK_PREFIX = "MJOLNIR|kick|"

Leave.NOTICE_SECONDS = 30 -- a notice this old still names the quit (and a kick the leave)
Leave.HOST_WAIT = 3
Leave.CLIENT_WAIT = 6
Leave.HEARD_SECONDS = 10 -- the host's word, heard before this client's own quit

Leave.WORDS = {
    left = function() return L("hud.feed.left", "left the game") end,
    lost = function() return L("hud.feed.lost", "lost connection") end,
    kicked = function() return L("hud.feed.kicked", "was kicked") end,
    banned = function() return L("hud.feed.banned", "was banned") end,
    removed = function() return L("hud.feed.removed", "was removed by the host") end,
}
--- The reasons the host itself caused: the feed's Kicked glyph.
Leave.KICKS = { kicked = true, banned = true, removed = true }

function Leave.new()
    return {
        says = {},    -- seat -> the name of its player whose client sends notices (host)
        noticed = {}, -- seat -> { why, at }: its leaving notice (host)
        heard = {},   -- seat -> { why, at }: the host's word (client)
        held = {},    -- quits whose line waits: { index, at, host, line }
    }
end

function Leave.words(why)
    return (Leave.WORDS[why] or Leave.WORDS.left)()
end

--- The reason a lobby message sends a player back for, or nil when `text`
--- is not a kick.
function Leave.kickWhy(text)
    if type(text) ~= "string" or text:sub(1, #Leave.KICK_PREFIX) ~= Leave.KICK_PREFIX then return nil end
    local fields = text:sub(#Leave.KICK_PREFIX + 1)
    local reason = fields:match("^[^|]*|[^|]*|([^|]+)")
    if Leave.KICKS[reason] then return reason end
    -- Older lobby builds sent only an English notice and a short code.
    local said = fields:match("^([^|]*)"):lower()
    if said:find("banned", 1, true) then return "banned" end
    if said:find("kicked", 1, true) then return "kicked" end
    return "removed"
end

-- The host's side -------------------------------------------------------------

--- Seat `index`'s player `name` says it sends notices; true the first time.
--- Kept by name: a join that never reached the game leaves its hello on the
--- seat, and the next player there may be someone else.
function Leave.hello(s, index, name)
    if type(index) ~= "number" or index < 0 or type(name) ~= "string" or s.says[index] == name then return false end
    s.says[index] = name
    return true
end

--- The reason in a client's leaving notice: "left", or the kick it names;
--- nil when `text` is not a notice.
function Leave.parseNotice(text)
    if text == Leave.NOTICE then return "left" end
    if type(text) ~= "string" or text:sub(1, #Leave.NOTICE + 1) ~= Leave.NOTICE .. "|" then return nil end
    local why = text:sub(#Leave.NOTICE + 2)
    return Leave.KICKS[why] and why or "left"
end

function Leave.notice(s, index, why, t)
    if type(index) == "number" and index >= 0 then s.noticed[index] = { why = why or "left", at = t } end
end

--- What the host knows of seat `index` at `t`: a reason, or nil for none yet.
function Leave.known(s, index, t)
    local n = s.noticed[index]
    if n and t - n.at <= Leave.NOTICE_SECONDS then return n.why end
    return nil
end

-- The leaving client's side ---------------------------------------------------

--- The notice a client sends as it leaves; `kick` is the reason the host sent
--- it back for (Leave.kickWhy), when it was.
function Leave.noticeText(kick)
    return Leave.KICKS[kick] and (Leave.NOTICE .. "|" .. kick) or Leave.NOTICE
end

-- Every other client's side ---------------------------------------------------

function Leave.encode(index, why)
    return string.format("%s%d|%s", Leave.PREFIX, index, why)
end

--- The seat and reason in the host's word, or nil when `text` is not one.
function Leave.decode(text)
    if type(text) ~= "string" or text:sub(1, #Leave.PREFIX) ~= Leave.PREFIX then return nil end
    local index, why = text:sub(#Leave.PREFIX + 1):match("^(%d+)|(%a+)$")
    if not index or not Leave.WORDS[why] then return nil end
    return tonumber(index), why
end

function Leave.heard(s, index, why, t)
    if type(index) == "number" and index >= 0 and Leave.WORDS[why] then s.heard[index] = { why = why, at = t } end
end

-- Both ------------------------------------------------------------------------

--- The game said seat `index` (player `name`) quit at `t`; `line` is the
--- feed line, taken now while the seat's name and colour are the leaver's.
function Leave.quit(s, index, t, host, line, name)
    s.held[#s.held + 1] = { index = index, at = t, host = host == true, line = line, name = name }
end

local function forget(s, index)
    s.says[index], s.noticed[index], s.heard[index] = nil, nil, nil
end

--- The held lines that can be shown at `t`, in order: { index, why, host,
--- line }; `why` is nil for the plain line. A seat's record goes with its
--- line, so a player who takes the seat next starts clean.
function Leave.due(s, t)
    local out, keep = {}, {}
    for _, q in ipairs(s.held) do
        local why, ready
        if q.host then
            why = Leave.known(s, q.index, t)
            if why then
                ready = true
            elseif t - q.at >= Leave.HOST_WAIT then
                local says = s.says[q.index]
                ready, why = true, (says ~= nil and says == q.name) and "lost" or nil
            end
        else
            local h = s.heard[q.index]
            if h and math.abs(t - h.at) <= Leave.HEARD_SECONDS then
                ready, why = true, h.why
            elseif t - q.at >= Leave.CLIENT_WAIT then
                ready = true
            end
        end
        if ready then
            forget(s, q.index)
            out[#out + 1] = { index = q.index, why = why, host = q.host, line = q.line }
        else
            keep[#keep + 1] = q
        end
    end
    s.held = keep
    return out
end

return Leave
