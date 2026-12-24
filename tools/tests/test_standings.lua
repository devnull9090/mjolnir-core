-- MJOLNIRHud: a player who joins or comes back gets the match so far, and is
-- in the seat the simulation has them in (Scripts/standings.lua).
-- lua5.4 tools/tests/test_standings.lua

local S = dofile("mods/MJOLNIRHud/Scripts/standings.lua")
local Board = dofile("mods/MJOLNIRHud/Scripts/scoreboard.lua")
local Relay = dofile("mods/MJOLNIRHud/Scripts/relay.lua")

local function eq(got, want, what)
    if got ~= want then error(what .. ": got " .. tostring(got) .. ", want " .. tostring(want), 2) end
end

local function statsOf(match)
    return function(index)
        local p = match.players[index]
        if not p then
            p = { index = index, kills = 0, rawKills = 0, assists = 0, deaths = 0, suicides = 0, captures = 0 }
            match.players[index] = p
        end
        return p
    end
end

local function newMatch(variant, at)
    return { variant = variant, mode = Board.modes[variant], code = "SNC", players = {}, teams = { [0] = 0, [1] = 0 },
        teamKills = {}, startedAt = at, recent = {} }
end

local function carry(host, seat, t)
    local buffer, snap = {}, nil
    for _, message in ipairs(S.encode(host, Board, seat, t)) do
        local ours, whole = S.take(buffer, message)
        eq(ours, true, "a standings message is ours")
        eq(Relay.decode(message, t), nil, "and no feed message")
        snap = whole or snap
    end
    return snap
end

-- Capture the flag, 1200 s in: the host's numbers replace a newcomer's zeros.
local host = newMatch("ctf", 100)
local hostStats = statsOf(host)
local function set(index, t) local p = hostStats(index); for k, v in pairs(t) do p[k] = v end end
set(0, { name = "Host", team = "Red", kills = 10, rawKills = 11, deaths = 4, suicides = 1 })
set(3, { name = "Back", team = "Blue", kills = 40, rawKills = 40, assists = 9, deaths = 30, captures = 1,
    medals = { headshot_kill = 12, multikill_x2 = 3 }, dead = true })
set(4, { name = "Gone", team = "Red", kills = 5, rawKills = 5, captures = 2, left = true })
host.teams = { [0] = 2, [1] = 1 }
for i = 0, 240 do
    host.samples = host.samples or {}
    host.samples[#host.samples + 1] = { t = 100 + i * 5, score = { [3] = i >= 120 and 1 or 0 }, kills = { [0] = 0, [3] = math.floor(i / 6) } }
end
local snap = carry(host, 3, 1300)
eq(snap.seat, 3, "the seat the host agreed on")

local client = newMatch("ctf", 5000)
local clientStats = statsOf(client)
clientStats(3).name, clientStats(3).team = "Back", "Blue"
clientStats(9).kills = 7 -- a tally the host does not have
S.apply(client, snap, clientStats, 5010)
local me = client.players[3]
eq(me.kills, 40, "kills"); eq(me.assists, 9, "assists"); eq(me.deaths, 30, "deaths"); eq(me.captures, 1, "captures")
eq(me.name, "Back", "the name stays"); eq(me.dead, true, "dead"); eq(me.objectiveScore, nil, "no objective score")
eq(me.medals.headshot_kill, 12, "medals"); eq(me.medals.multikill_x2, 3, "medals, second")
eq(client.players[4].left, true, "who left stays left"); eq(client.players[9].kills, 0, "a stray tally goes")
eq(Board.totals(client).Red, 2, "red captures"); eq(Board.totals(client).Blue, 1, "blue captures")
eq(client.startedAt, 5010 - 1200, "the clock runs from the match's start")
local hk, ck = Board.series(host, 3, "kills", Board.POINTS), Board.series(client, 3, "kills", Board.POINTS)
eq(table.concat(ck, ","), table.concat(hk, ","), "the kills chart is the host's")
local results = Board.results(client, 3, 0, "id")
eq(results:find("player\tBack\t1\t40\t30\tBlue\t1", 1, true) ~= nil, true, "the results hold the whole match")

-- Team Slayer's total, a suicide below zero, and an objective score.
local slayer = newMatch("team_slayer", 0)
statsOf(slayer)(2).kills = -1
slayer.teamKills = { { team = "Red", points = 1 }, { team = "Red", points = 1 }, { team = "Blue", points = -1 } }
local there = newMatch("team_slayer", 0)
S.apply(there, carry(slayer, nil, 5), statsOf(there), 5)
eq(Board.totals(there).Red, 2, "red kills"); eq(Board.totals(there).Blue, -1, "blue below zero")
eq(there.players[2].kills, -1, "kills below zero")
local king = newMatch("team_koth", 0)
statsOf(king)(1).objectiveScore = 55; king.players[1].team = "Red"
local kingThere = newMatch("team_koth", 0)
statsOf(kingThere)(1).team = "Red"
S.apply(kingThere, carry(king, nil, 5), statsOf(kingThere), 5)
eq(Board.totals(kingThere).Red, 55, "hill seconds")

-- A set with a message missing is no set.
local buffer, whole = {}, nil
local messages = S.encode(host, Board, 3, 1300)
table.remove(messages, 2)
for _, m in ipairs(messages) do local _, w = S.take(buffer, m); whole = w or whole end
eq(whole, nil, "a short set is refused")

-- A kill heard here first, that the host had not counted yet: its feed copy
-- counts. One the host had sent before the standings does not count again.
local recent = {}
eq(Relay.seen(recent, { name = "kill", cause = 1, effect = 2, at = 10 }), false, "own copy")
eq(Relay.seen(recent, { name = "kill", cause = 3, effect = 2, at = 10, relayed = true }), false, "feed copy")
recent.dropped = { ["kill|own"] = true }
S.forgetOwn(recent)
eq(Relay.seen(recent, { name = "kill", cause = 1, effect = 2, at = 10.1, relayed = true }), false, "still to come")
eq(Relay.seen(recent, { name = "kill", cause = 3, effect = 2, at = 10.1 }), true, "in the standings already")

-- The ask.
local is, seat = S.parseAsk(S.ask(4)); eq(is, true, "ask"); eq(seat, 4, "ask's seat")
is, seat = S.parseAsk(S.ask(nil)); eq(is, true, "ask without a seat"); eq(seat, nil, "no seat")
eq(select(2, S.parseAsk("MJOLNIR|standings?|99")), nil, "no such seat")
eq(S.parseAsk("MJOLNIR|bots?"), false, "another ask")
local s = {}
eq(S.due(s, nil, 0), true, "asks at once"); eq(S.due(s, nil, 1), false, "then waits")
eq(S.due(s, 4, 3), true, "asks with its seat")
s.heard, s.seat = true, nil
eq(S.due(s, 4, 6), true, "asks until its seat is agreed")
s.seat = 4
eq(S.due(s, 4, 100), false, "then stops"); eq(S.due(s, 5, 200), true, "and asks when it moves")
local n = 0
local old = {}
for t = 0, 600 do if S.due(old, 1, t) then n = n + 1 end end
eq(n, S.MAX_ASKS, "a host without this gets a few asks")

-- 2026-12-23: seat 4's player (10) and seat 8's (11) dropped; 11 came back into
-- seat 4 with a state that still said 8, then 10 came back into seat 8.
local function rosterOf(...)
    local seats = {}
    for _, i in ipairs({ ... }) do seats[i] = { here = i == 0, user = i == 0 and 0 or -1 } end
    return { seats = seats }
end
local seats, roster = {}, rosterOf(0, 1, 4, 8)
local states = { { id = 1, index = 0 }, { id = 2, index = 1 }, { id = 11, index = 8 } }
local players = { [4] = { left = true }, [8] = { left = true } }
eq(S.claim(seats, 11, 8, 4, states, roster, players), false, "not before the game says someone is back")
players[4].left = false
eq(S.claim(seats, 11, 8, 4, states, roster, players), true, "seat 4 is believed")
eq(S.seatOf(seats, 11, 8), 4, "and used")
states[4] = { id = 20, index = -1 }
players[8].left = false
eq(S.claim(seats, 20, -1, 8, states, roster, players), true, "seat 8 too")
eq(S.encodeSeats(seats), "MJOLNIR|seats|11=4;20=8", "both go to the clients")
local heard = S.decodeSeats("MJOLNIR|seats|11=4;20=8")
eq(heard[11], 4, "heard"); eq(heard[20], 8, "heard, second")
eq(next(S.decodeSeats(S.encodeSeats({}))), nil, "none left"); eq(S.decodeSeats("MJOLNIR|teams|0R"), nil, "not seats")
-- Nobody takes another's seat, the host's, or one that is not there.
eq(S.claim(seats, 2, 1, 4, states, roster, players), false, "taken")
eq(S.claim(seats, 2, 1, 0, states, roster, players), false, "the host's")
eq(S.claim(seats, 2, 1, 7, states, roster, players), false, "nobody there")
eq(S.claim(seats, 2, 1, 1, states, roster, players), true, "its own"); eq(seats[2], nil, "nothing to correct")
-- A player who is gone no longer holds a seat.
table.remove(states, 3)
eq(S.claim(seats, 2, 1, 1, states, roster, players), true, "again"); eq(seats[11], nil, "pruned")
eq(S.ownSeat({ seats = { [4] = { here = true, user = 0 }, [5] = { here = true, user = 1 } } }), 4, "own seat")
eq(S.ownSeat(nil), nil, "no roster")

print("standings: ok")
