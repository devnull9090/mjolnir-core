-- Run from the repository root with Lua 5.4.
-- The live scoreboard, end to end on the Lua side: MJOLNIRHud's match log
-- shares a public match's standings, and MJOLNIRLobby's heartbeat carries them
-- for a public game's match alone (docs/multiplayer_servers.md).
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local KEY = "MJOLNIR.live_match"
local time, shared, writes, listing = 0, {}, 0, nil
local ModRef = {
    SetSharedVariable = function(_, key, value)
        if key == KEY then writes = writes + 1 end
        shared[key] = value
    end,
    GetSharedVariable = function(_, key) return shared[key] end,
}
local scheduled, sent, mailbox = {}, {}, {}
local exports = {
    mjolnir_hub_send = function(request)
        local id, method, path, body = request:match("^(%S+) (%S+) (%S+)\n(.*)$")
        sent[#sent + 1] = { id = id, method = method, path = path, body = body }
        return true
    end,
    mjolnir_reply_take = function(name)
        local text = mailbox[name]
        mailbox[name] = nil
        return true, text
    end,
    mjolnir_lobby_connection_get = function() return "ok conn-1\nlock 0\nmax 8\n" end,
}
local env
env = setmetatable({
    ModRef = ModRef,
    io = { open = function(path, mode)
        if mode == "rb" and path:find("listing.txt", 1, true) and listing then
            return { read = function() return listing end, close = function() end }
        end
        if mode == "rb" then return nil end
        return { write = function() end, close = function() end }
    end },
    os = setmetatable({ time = function() return 1000 + math.floor(time) end,
        clock = function() return time end, remove = function() end }, { __index = os }),
    ExecuteInGameThreadWithDelay = function(ms, fn) scheduled[#scheduled + 1] = { at = time + ms / 1000, fn = fn } end,
    package = { loadlib = function(_, name) return exports[name] or function() end end },
    dofile = function(path) return assert(loadfile((path:gsub("\\", "/")), "t", env))() end,
}, { __index = _G })
env._G = env
local function load(path) return assert(loadfile(path, "t", env))() end

local Json = load("mods/MJOLNIRLobby/Scripts/json.lua")
local Board = load("mods/MJOLNIRHud/Scripts/scoreboard.lua")
local MatchLog = load("mods/MJOLNIRHud/Scripts/matchlog.lua")

-- The HUD's half.
shared[KEY] = "999\n{}"
MatchLog.init({ modDir = "mods\\MJOLNIRHud", log = function() end, version = "test",
    nameForHub = load("mods/MJOLNIRHud/Scripts/player_text.lua").forHub })
eq(shared[KEY], "", "a reload drops what the last script left")

local function player(index, name, team, score, kills, deaths)
    return { index = index, name = name, team = team, kills = score, rawKills = kills, assists = 1,
        deaths = deaths, suicides = 0, captures = 0 }
end
local match = { code = "BGL", variant = "team_slayer", mode = Board.modes.team_slayer, teams = {},
    teamKills = { { player = 0, team = "Red", points = 3 }, { player = 1, team = "Blue", points = -1 } },
    players = {
        [0] = player(0, 'Red "One"', "Red", 3, 3, 1),
        [1] = player(1, nil, "Blue", -1, 0, 2),
        [2] = player(2, "Gone", "Blue", 5, 5, 5),
        [3] = player(3, "Not here yet", "Blue", 5, 5, 5),
    } }
match.players[2].left = true
match.players[3].arriving = true

local function hudTick() MatchLog.tick(match, Board, 0, time) end
MatchLog.start(match, time)
writes = 0
for _ = 1, 60 do time = time + 0.5; hudTick() end
eq(writes, 0, "a private match's standings are not shared")

listing = "row-1\n"
for _ = 1, 12 do time = time + 0.5; hudTick() end
local at, json = shared[KEY]:match("^(%d+)\n(.*)$")
eq(math.abs(tonumber(at) - 1000 - time) <= 10, true, "stamped with the time")
local live = Json.decode(json)
eq(#live.players, 2, "those who left or are still arriving are out")
table.sort(live.players, function(a, b) return a.score > b.score end)
eq(live.players[1].name, 'Red "One"', "a name with quotes")
eq(live.players[1].team, "red")
eq(live.players[1].kills, 3)
eq(live.players[1].assists, 1)
eq(live.players[2].name, "Player 2", "a seat with no name")
eq(live.players[2].score, -1, "a score below 0 stands")
eq(live.players[2].kills, 0, "kills do not go below 0")
eq(live.team_scores.red, 3)
eq(live.team_scores.blue, 0, "nor do a team's")
eq(live.elapsed_s >= 30 and live.elapsed_s <= 36, true, "the time played")

writes = 0
for _ = 1, 120 do time = time + 0.5; hudTick() end
eq(writes, 6, "a minute's polls write six times")

-- Sixteen of the longest names stay inside what the Lobby takes.
local small = match.players
match.players = {}
for i = 0, 15 do match.players[i] = player(i, string.rep("雪", 64), "Red", 99999, 99999, 99999) end
time = time + 10
hudTick()
eq(#shared[KEY] < 8192, true, "a full match is " .. #shared[KEY] .. " bytes")
match.players = small

-- The Lobby's half.
local inGame = true
local Games = load("mods/MJOLNIRLobby/Scripts/games.lua")
Games.init({
    modDir = "mods\\MJOLNIRLobby", json = Json, log = function() end, version = "test",
    world = function() return "world-1" end,
    info = function() return { map_code = "BGL", game_type = "team_slayer", players = 2, in_game = inGame } end,
    net = { isHost = function() return true end, on = function() end, toClients = function() end },
})
local hudRuns = true
local function advance(seconds)
    local target = time + seconds
    while true do
        table.sort(scheduled, function(a, b) return a.at < b.at end)
        if not scheduled[1] or scheduled[1].at > target then break end
        local event = table.remove(scheduled, 1)
        time = event.at
        if hudRuns then hudTick() end
        event.fn()
    end
    time = target
end
local function respond(request, status, body)
    mailbox["hub_reply_" .. request.id .. ".txt"] = status .. "\n" .. body
    advance(0.2)
end
--- The next heartbeat of `row`, decoded, answered 200.
local function heartbeat(row)
    local from = #sent
    for _ = 1, 40 do
        advance(1)
        for i = from + 1, #sent do
            if sent[i].path == "/lobbies/" .. row .. "/heartbeat" then
                local body = Json.decode(sent[i].body)
                respond(sent[i], 200, '{"ok":true}')
                return body
            end
        end
    end
    error("no heartbeat of " .. row)
end
local function register(row, extra)
    advance(2)
    local request = sent[#sent]
    eq(request.path, "/lobbies")
    respond(request, 201, '{"id":"' .. row .. '","token":"tok","code":"K7QF2M9X"' .. extra .. "}")
end

Games.setPublic(true)
register("row-pub", "")
local beat = heartbeat("row-pub")
eq(beat.token, "tok", "the rest of the heartbeat is as it was")
eq(beat.map_code, "BGL")
eq(beat.players, 2)
eq(#beat.live.players, 2, "a public match's heartbeat carries the standings")
eq(beat.live.team_scores.red, 3)

inGame = false
eq(heartbeat("row-pub").live, nil, "none from the menu")
inGame = true
eq(heartbeat("row-pub").live ~= nil, true)

hudRuns = false
shared[KEY] = shared[KEY]:gsub("^%d+", tostring(970 + math.floor(time)))
eq(heartbeat("row-pub").live, nil, "a stale one is not sent")
for label, text in pairs({ ["cut short"] = "%d\n{\"players\":[}", ["no JSON"] = "%d\nhello", empty = "",
    ["too long"] = "%d\n{\"a\":\"" .. string.rep("x", 9000) .. "\"}" }) do
    local restore = ModRef.GetSharedVariable
    ModRef.GetSharedVariable = function(_, key)
        return key == KEY and (text:gsub("%%d", tostring(1000 + math.floor(time)))) or shared[key]
    end
    local plain = heartbeat("row-pub")
    eq(plain.live, nil, label .. " is not sent")
    eq(plain.token, "tok", label .. " leaves the heartbeat whole")
    ModRef.GetSharedVariable = restore
end
shared[KEY] = nil
eq(heartbeat("row-pub").live, nil, "an older HUD shares none")
hudRuns = true
eq(heartbeat("row-pub").live ~= nil, true)

-- Private with a join code: registered, and nothing of the match with it,
-- though the HUD still has it as a match that was public.
Games.setPublic(false)
Games.invite(true)
register("row-priv", ',"unlisted":true')
time = time + 10
hudTick()
eq(shared[KEY] ~= "", true)
eq(heartbeat("row-priv").live, nil, "a private game's heartbeat never carries it")

MatchLog.finish(match, Board, 0, "game_over", time)
eq(shared[KEY], "", "the match's end empties it")

print("live scoreboard: " .. checks .. " checks passed")
