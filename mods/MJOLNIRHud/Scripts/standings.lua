-- MJOLNIR HUD: the match so far, for a player who joins or comes back while it
-- runs, and which seat each player is really in (docs/multiplayer_hud.md,
-- "Joining a match under way").
--
-- Every machine adds up its own tallies from the incidents it hears, so a
-- player who dropped out and came back started again from nothing: their
-- board and their results held only what happened after the return. A client
-- now asks its host as its match starts:
--
--   ServerExecRPC  MJOLNIR|standings?|<seat or ->
--
-- and the host answers that player alone, in ClientMessages:
--
--   MJOLNIR|standings|begin|<seconds in>|<red>|<blue>|<their seat or ->|<history seconds>
--   MJOLNIR|standings|p|<seat>|<kills,raw kills,assists,deaths,suicides,captures,objective or ->|<flags>|<medal=n,...>
--   MJOLNIR|standings|h|<seat>|<score,...>|<kills,...>
--   MJOLNIR|standings|end|<players>
--
-- <seat> is the one the client's own simulation has its player in. Unreal's
-- BlamAbsolutePlayerIndex can name another: when two players drop out and come
-- back into each other's seats, a player state keeps the old one for the rest
-- of the match (2026-12-23), and neither seat had a name. The host checks the
-- seat, uses it for that player, and tells every client where the two differ:
--
--   MJOLNIR|seats|<PlayerId>=<seat>;...

local Standings = {}

Standings.ASK = "MJOLNIR|standings?|"
Standings.PREFIX = "MJOLNIR|standings|"
Standings.SEATS = "MJOLNIR|seats|"
Standings.ASK_SECONDS = 3
Standings.MAX_ASKS = 12
--- The host answers one player at most this often (s).
Standings.ANSWER_SECONDS = 2
local MAX_SEATS = 16

local LEFT, DEAD = 1, 2
local TALLIES = { "kills", "rawKills", "assists", "deaths", "suicides", "captures" }

local function whole(v)
    return math.floor(tonumber(v) or 0)
end

local function isSeat(v)
    return type(v) == "number" and v >= 0 and v < MAX_SEATS and v % 1 == 0
end

--------------------------------------------------------------------------------
-- Asking
--------------------------------------------------------------------------------

function Standings.ask(seat)
    return Standings.ASK .. (isSeat(seat) and string.format("%d", seat) or "-")
end

--- Whether `text` asks for the standings, and the seat it names or nil.
function Standings.parseAsk(text)
    if type(text) ~= "string" or text:sub(1, #Standings.ASK) ~= Standings.ASK then return false end
    local seat = tonumber((text:sub(#Standings.ASK + 1):match("^%d+$")))
    return true, isSeat(seat) and seat or nil
end

--- The seat the simulation (`roster`, Roster.read's form) has this machine's
--- first player in, or nil.
function Standings.ownSeat(roster)
    for index, seat in pairs(roster and roster.seats or {}) do
        if seat.here and seat.user == 0 and isSeat(index) then return index end
    end
    return nil
end

--- Whether a client in `seat` should ask at `t`. `s` is the match's own
--- record { asks, next, asked, heard, seat }. It asks until the host has
--- answered with this seat, and again if the seat changes.
function Standings.due(s, seat, t)
    if s.asked ~= seat then s.asks = 0 end
    if s.heard and (seat == nil or s.seat == seat) then return false end
    if t < (s.next or 0) or (s.asks or 0) >= Standings.MAX_ASKS then return false end
    s.asked, s.asks, s.next = seat, (s.asks or 0) + 1, t + Standings.ASK_SECONDS
    return true
end

--------------------------------------------------------------------------------
-- Seats
--------------------------------------------------------------------------------

--- The seat of the player state with this PlayerId: the one agreed with the
--- host when there is one, else the state's own index.
function Standings.seatOf(seats, id, index)
    return seats and id ~= nil and seats[id] or index
end

--- On the host: player `id`, whose state says `index`, says it is in `seat`.
--- `states` are the match's player states now ({ id, index }), `roster` the
--- host's own, `players` the match's. Returns whether that is believed: the
--- simulation has a player there from another machine, who has not left, and
--- no other player is known to be in it. `seats` is updated.
function Standings.claim(seats, id, index, seat, states, roster, players)
    local present = {}
    for _, s in ipairs(states) do present[s.id] = true end
    for known in pairs(seats) do
        if not present[known] then seats[known] = nil end
    end
    if not (isSeat(seat) and present[id]) then return false end
    local there = roster and roster.seats[seat]
    if not there or there.here or (players[seat] and players[seat].left) then return false end
    for _, s in ipairs(states) do
        if s.id ~= id and Standings.seatOf(seats, s.id, s.index) == seat then return false end
    end
    seats[id] = index ~= seat and seat or nil
    return true
end

function Standings.encodeSeats(seats)
    local ids, items = {}, {}
    for id in pairs(seats) do ids[#ids + 1] = id end
    table.sort(ids)
    for _, id in ipairs(ids) do items[#items + 1] = string.format("%d=%d", id, seats[id]) end
    return Standings.SEATS .. table.concat(items, ";")
end

--- `{ [PlayerId] = seat }`, or nil when `text` is not the seats.
function Standings.decodeSeats(text)
    if type(text) ~= "string" or text:sub(1, #Standings.SEATS) ~= Standings.SEATS then return nil end
    local seats = {}
    for id, seat in text:sub(#Standings.SEATS + 1):gmatch("(%-?%d+)=(%d+)") do
        seat = tonumber(seat)
        if isSeat(seat) then seats[tonumber(id)] = seat end
    end
    return seats
end

--------------------------------------------------------------------------------
-- The standings
--------------------------------------------------------------------------------

local function numbers(list)
    local out = {}
    for i, v in ipairs(list) do out[i] = string.format("%d", whole(v)) end
    return table.concat(out, ",")
end

--- The host's match at `t` as messages; `seat` is the asker's, when believed.
function Standings.encode(match, board, seat, t)
    local totals = board.totals(match)
    local samples = match.samples or {}
    local started = match.startedAt or t
    local span = #samples > 1 and samples[#samples].t - started or 0
    local out = { string.format("%sbegin|%.1f|%d|%d|%s|%.1f", Standings.PREFIX, math.max(0, t - started),
        whole(totals.Red), whole(totals.Blue), isSeat(seat) and string.format("%d", seat) or "-", math.max(0, span)) }
    local count = 0
    for index = 0, MAX_SEATS - 1 do
        local p = match.players[index]
        if p then
            count = count + 1
            local tallies, medals = {}, {}
            for i, name in ipairs(TALLIES) do tallies[i] = p[name] or 0 end
            for _, m in ipairs(board.medals(p)) do medals[#medals + 1] = string.format("%s=%d", m.name, whole(m.count)) end
            out[#out + 1] = string.format("%sp|%d|%s,%s|%d|%s", Standings.PREFIX, index, numbers(tallies),
                p.objectiveScore and string.format("%d", whole(p.objectiveScore)) or "-",
                (p.left and LEFT or 0) + (p.dead and DEAD or 0), table.concat(medals, ","))
            if span > 0 then
                out[#out + 1] = string.format("%sh|%d|%s|%s", Standings.PREFIX, index,
                    numbers(board.series(match, index, "score", board.POINTS)),
                    numbers(board.series(match, index, "kills", board.POINTS)))
            end
        end
    end
    out[#out + 1] = string.format("%send|%d", Standings.PREFIX, count)
    return out
end

local function list(text)
    local out = {}
    for v in text:gmatch("%-?%d+") do out[#out + 1] = tonumber(v) end
    return out
end

--- One of the host's messages into `buffer` (a table the caller keeps).
--- Returns whether it was one, and the whole standings once the last is in.
function Standings.take(buffer, text)
    if type(text) ~= "string" or text:sub(1, #Standings.PREFIX) ~= Standings.PREFIX then return false end
    local body = text:sub(#Standings.PREFIX + 1)
    local elapsed, red, blue, seat, span = body:match("^begin|([%d%.]+)|(%-?%d+)|(%-?%d+)|([%d%-]+)|([%d%.]+)$")
    if elapsed then
        buffer.snap = { elapsed = tonumber(elapsed), red = tonumber(red), blue = tonumber(blue),
            seat = tonumber(seat), span = tonumber(span), players = {}, count = 0 }
        return true
    end
    local snap = buffer.snap
    if not snap then return true end
    local index, tallies, flags, medals = body:match("^p|(%d+)|([%d,%-]+)|(%d+)|([%w_=,]*)$")
    index = tonumber(index)
    if isSeat(index) then
        local p = { medals = {}, left = whole(flags) % 2 == 1, dead = math.floor(whole(flags) / 2) % 2 == 1 }
        local fields = {}
        for v in tallies:gmatch("[^,]+") do fields[#fields + 1] = v end
        for i, name in ipairs(TALLIES) do p[name] = tonumber(fields[i]) or 0 end
        p.objectiveScore = tonumber(fields[#TALLIES + 1])
        for name, n in medals:gmatch("([%w_]+)=(%d+)") do p.medals[name] = tonumber(n) end
        if not snap.players[index] then snap.count = snap.count + 1 end
        snap.players[index] = p
        return true
    end
    local at, score, kills = body:match("^h|(%d+)|([%d,%-]+)|([%d,%-]+)$")
    if at and snap.players[tonumber(at)] then
        snap.players[tonumber(at)].history = { score = list(score), kills = list(kills) }
        return true
    end
    local count = body:match("^end|(%d+)$")
    if count then
        buffer.snap = nil
        -- Messages arrive in order or not at all; a short set is no set.
        if tonumber(count) == snap.count then return true, snap end
    end
    return true
end

--- The host's standings in place of this client's own at `t`. `stats(index)`
--- gives the match's record of a seat. Names, teams and accounts stay as
--- this machine knows them.
function Standings.apply(match, snap, stats, t)
    for index, p in pairs(match.players) do
        if not snap.players[index] then
            for _, name in ipairs(TALLIES) do p[name] = 0 end
            p.objectiveScore, p.medals = nil, nil
        end
    end
    for index, from in pairs(snap.players) do
        local p = stats(index)
        for _, name in ipairs(TALLIES) do p[name] = from[name] end
        p.objectiveScore, p.medals, p.left, p.dead = from.objectiveScore, from.medals, from.left, from.dead
        -- Dead since before this machine came in: it has not seen their armor.
        p.unseen = from.dead or nil
    end
    if not (match.mode and match.mode.authoritativeTeams) then
        match.teams = { [0] = snap.red, [1] = snap.blue }
    end
    match.teamKills = { { team = "Red", points = snap.red }, { team = "Blue", points = snap.blue } }
    match.startedAt = t - snap.elapsed
    -- The post-game charts from the match's start, not from the return.
    local samples = {}
    for index, from in pairs(snap.players) do
        local h = from.history
        for i = 1, h and #h.score or 0 do
            samples[i] = samples[i] or { t = match.startedAt + snap.span * i / #h.score, score = {}, kills = {} }
            samples[i].score[index], samples[i].kills[index] = h.score[i], h.kills[i] or 0
        end
    end
    match.samples = samples
end

--- After `apply`: forgets this machine's own copies of incidents the host has
--- not sent yet. The standings lack them, so the host's copy must count.
function Standings.forgetOwn(recent)
    for key, records in pairs(recent) do
        if key ~= "dropped" then
            for i = #records, 1, -1 do
                if records[i].from and not records[i].from.feed then table.remove(records, i) end
            end
        end
    end
end

return Standings
