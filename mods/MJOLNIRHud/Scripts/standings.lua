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
--   MJOLNIR|standings|p|<seat>|<kills,raw kills,assists,deaths,suicides,captures,objective,PlayerId,team,name check>|<flags>|<medal=n,...>
--   MJOLNIR|standings|h|<seat>|<score,...>|<kills,...>
--   MJOLNIR|standings|t|<Red or Blue>|<kills,assists,deaths,objective> from replaced players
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

local LEFT, DEAD, PENDING = 1, 2, 4
local TEAM_NUMBER = { Red = 0, Blue = 1 }
local TEAM_NAME = { [0] = "Red", [1] = "Blue" }
local TALLIES = { "kills", "rawKills", "assists", "deaths", "suicides", "captures" }

local function whole(v)
    return math.floor(tonumber(v) or 0)
end

local function isSeat(v)
    return type(v) == "number" and v >= 0 and v < MAX_SEATS and v % 1 == 0
end

--------------------------------------------------------------------------------
-- A seat can outlive its player. Keep new incidents separate while Unreal
-- supplies a name, even if the spawn arrives before the join or vice versa.
--------------------------------------------------------------------------------

function Standings.player(index)
    return { index = index, kills = 0, rawKills = 0, assists = 0, deaths = 0, suicides = 0, captures = 0 }
end

local TEAM_STATS = { "kills", "assists", "deaths", "objectiveScore" }

-- The team keeps the old player's contribution after the seat changes hands.
local function carryTeam(match, p, sign)
    if not match.mode.teams or (p.team ~= "Red" and p.team ~= "Blue") then return end
    match.departed = match.departed or {}
    local team = match.departed[p.team] or {}
    match.departed[p.team] = team
    for _, key in ipairs(TEAM_STATS) do team[key] = (team[key] or 0) + sign * (p[key] or 0) end
end

function Standings.arrive(match, old, t)
    local p = Standings.player(old.index)
    -- A different key keeps old chart samples out of this row, including in
    -- a standings reply sent before we know who has arrived.
    p.historyKey, p.previous, p.arriving = {}, old, true
    -- A quit can leave the same PlayerState in PlayerArray through the
    -- join. Give it one standings retry to clear. A gap or a different
    -- identity settles it sooner.
    if t and old.stateAddress and not old.gone then p.confirmAt = t + Standings.ASK_SECONDS end
    old.biped, old.previous, old.replacing = nil, nil, nil
    carryTeam(match, old, 1)
    match.players[p.index] = p
    return p
end

local function resume(match, p, old)
    carryTeam(match, old, -1)
    -- Samples taken while the name was pending contain only new points.
    local key = old.historyKey or old.index
    local samples = match.samples or {}
    for i = #samples, 1, -1 do
        local s = samples[i]
        if not s.kills[p.historyKey] then break end
        s.kills[key] = (old.kills or 0) + s.kills[p.historyKey]
        if match.mode.stat == "objectiveScore" then
            s.score[key] = math.max(old.objectiveScore or 0, s.score[p.historyKey])
        elseif not match.mode.teamOnlyScore then
            s.score[key] = (old[match.mode.stat or "kills"] or 0) + s.score[p.historyKey]
        end
        s.score[p.historyKey], s.kills[p.historyKey] = nil, nil
    end
    p.historyKey = old.historyKey
    for _, k in ipairs(TALLIES) do p[k] = p[k] + (old[k] or 0) end
    if old.objectiveScore then p.objectiveScore = math.max(old.objectiveScore, p.objectiveScore or 0) end
    for name, count in pairs(old.medals or {}) do
        p.medals = p.medals or {}
        p.medals[name] = (p.medals[name] or 0) + count
    end
    p.team = p.team or old.team
end

-- Name, PlayerId and simulation generation can change on separate polls.
-- When one identified the handoff, the others catching up to it must not
-- erase a kill the newcomer has already made. A second change to the same
-- field still identifies a second handoff.
local function changed(p, owner, key)
    local old = p.previous or p.replacing
    return p[key] and owner[key] and p[key] ~= owner[key] and (not old or p[key] ~= old[key])
end

local function different(p, owner)
    -- The options identifier can change even if the engine reused the
    -- entire player record and Unreal still has the previous PlayerState.
    if changed(p, owner, "ownerRevision") or changed(p, owner, "name") then return true end
    -- A reconnect can replace both the PlayerState and the simulation
    -- datum. A confirmed PlayFab entity identifies the returning person.
    if p.entity and owner.entity then return changed(p, owner, "entity") end
    if changed(p, owner, "account") then return true end
    if p.left and p.ownerRevision and owner.ownerRevision then return false end
    return changed(p, owner, "playerId") or changed(p, owner, "salt")
        or (not (p.playerId and owner.playerId) and changed(p, owner, "stateAddress"))
end

function Standings.bind(match, p, owner, t)
    if p.replacing and t >= p.confirmAt then p.replacing, p.confirmAt = nil, nil end
    if different(p, owner) then
        p = Standings.arrive(match, p, t)
    end
    local old = p.previous
    -- Wait for a quiet interval. Staggered replication can take longer
    -- than one retry, even when each change is only one poll apart.
    if p.confirmAt and t < p.confirmAt then
        for key, value in pairs(owner) do
            if value ~= (p[key] or (old and old[key])) then
                p.confirmAt = t + Standings.ASK_SECONDS
                break
            end
        end
    end
    p.ownerRevision = owner.ownerRevision or p.ownerRevision
    if old and old.ownerRevision and p.ownerRevision and old.ownerRevision ~= p.ownerRevision then
        -- This settles a handoff even when no name has arrived yet.
        if t then p.replacing, p.confirmAt = old, t + Standings.ASK_SECONDS end
        p.previous, old = nil, nil
    end
    if not owner.name then
        if old then p.confirmAt = nil end
        if not old then p.playerId = owner.playerId or p.playerId end
        return p
    end
    p.stateAddress = owner.stateAddress
    p.playerId, p.salt = owner.playerId or p.playerId, owner.salt or p.salt
    p.entity, p.account = owner.entity or p.entity, owner.account or p.account
    -- A new connection's entity can replicate later than its name. Until
    -- then show only what it has earned since joining.
    if old then
        if old.entity and not owner.entity and old.name == owner.name
            and not (old.ownerRevision and owner.ownerRevision) then
            p.confirmAt = nil
        elseif old.name and not different(old, owner) then
            if p.confirmAt and t < p.confirmAt then return p end
            resume(match, p, old)
            p.previous, p.confirmAt = nil, nil
        else
            p.previous = nil
            if t then p.replacing, p.confirmAt = old, t + Standings.ASK_SECONDS end
        end
    end
    p.arriving, p.name = nil, owner.name
    return p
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

-- A reply can be in flight while a PlayerState is reused. The replicated
-- PlayerId alone cannot catch a changed name in that state. Compare a
-- compact check of the public in-game name, never the Hub name. This can
-- reject a stale row but cannot prove that two players are the same.
local function nameCheck(p)
    if not p.name or p.guestNumber or p.bot then return nil end
    local n = 0
    for i = 1, #p.name do n = (n * 257 + p.name:byte(i)) % 4294967296 end
    return n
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
            -- Older HUDs ignore trailing numbers and extra message types.
            -- PlayFab identities, state addresses and salts stay local.
            out[#out + 1] = string.format("%sp|%d|%s,%s,%s,%s,%s|%d|%s", Standings.PREFIX, index, numbers(tallies),
                p.objectiveScore and string.format("%d", whole(p.objectiveScore)) or "-",
                p.playerId and string.format("%d", p.playerId) or "-", TEAM_NUMBER[p.team] or "-", nameCheck(p) or "-",
                (p.left and LEFT or 0) + (p.dead and DEAD or 0) + (p.previous and PENDING or 0), table.concat(medals, ","))
            if span > 0 then
                out[#out + 1] = string.format("%sh|%d|%s|%s", Standings.PREFIX, index,
                    numbers(board.series(match, index, "score", board.POINTS)),
                    numbers(board.series(match, index, "kills", board.POINTS)))
            end
        end
    end
    for team, past in pairs(match.departed or {}) do
        local values = {}
        for i, name in ipairs(TEAM_STATS) do values[i] = past[name] end
        out[#out + 1] = Standings.PREFIX .. "t|" .. team .. "|" .. numbers(values)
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
            seat = tonumber(seat), span = tonumber(span), players = {}, departed = {}, count = 0 }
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
        p.playerId = tonumber(fields[#TALLIES + 2])
        p.team = TEAM_NAME[tonumber(fields[#TALLIES + 3])]
        p.nameCheck = tonumber(fields[#TALLIES + 4])
        if math.floor(whole(flags) / PENDING) % 2 == 1 then snap.pending = true end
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
    local team, past = body:match("^t|(%a+)|([%d,%-]+)$")
    if TEAM_NUMBER[team] then
        local values = list(past)
        snap.departed[team] = {}
        for i, key in ipairs(TEAM_STATS) do snap.departed[team][key] = values[i] or 0 end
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
--- gives the match's record of a seat. Refuse a stale reply as a unit:
--- a partial application would mix players, sampling clocks and team scores.
--- The regular ask retries once the two rosters agree.
function Standings.apply(match, snap, stats, t)
    for index, from in pairs(snap.players) do
        local p = match.players[index]
        if p and not p.left and (p.name or not from.left) then
            if p.playerId and from.playerId and p.playerId ~= from.playerId then return false end
            if from.nameCheck and not p.guestNumber and nameCheck(p) ~= from.nameCheck then return false end
        elseif not from.left and from.nameCheck then
            -- Wait for the local PlayerState before putting a name on
            -- these points, even if the reply beat the join incident.
            return false
        end
    end
    for index, p in pairs(match.players) do
        -- The host replaces our samples and scores. Our local roster may
        -- still be catching up to a handoff that the host has confirmed.
        p.previous, p.historyKey = nil, nil
        p.confirmAt = p.replacing and t + Standings.ASK_SECONDS or nil
        if not snap.players[index] then
            for _, name in ipairs(TALLIES) do p[name] = 0 end
            p.objectiveScore, p.medals = nil, nil
        end
    end
    for index, from in pairs(snap.players) do
        local p = stats(index)
        -- A vacated seat can be the old index of a player the host just
        -- moved. Never put today's name on an unidentified former owner.
        if (from.left and not p.left and (not from.playerId or not p.name))
            or (p.left and from.playerId and from.playerId ~= p.playerId) then
            p = Standings.player(index)
            match.players[index] = p
        end
        p.playerId, p.team = from.playerId or p.playerId, from.team or p.team
        for _, name in ipairs(TALLIES) do p[name] = from[name] end
        p.objectiveScore, p.medals, p.left, p.dead = from.objectiveScore, from.medals, from.left, from.dead
        -- Dead since before this machine came in: it has not seen their armor.
        p.unseen = from.dead or nil
    end
    match.departed = snap.departed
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
    return true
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
