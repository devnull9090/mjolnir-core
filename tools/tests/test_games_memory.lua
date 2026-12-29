-- Run from the repository root with Lua 5.4, or Python + lupa.
-- MJOLNIRLobby games.lua with a lobby DLL that has the in-memory exports
-- (native/lobby/mjolnir_lobby.c): hub calls go out as an argument and come
-- back from the mailbox, the lobby connection and the audio bind are
-- returned, and the held world is asked of the DLL. No request or reply file
-- is opened for any of them.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local opened, scheduled, sent, mailbox, requests, claims = {}, {}, {}, {}, {}, {}
local time = 0
local held, declines, leaving = false, false, 0
local exports = {
    mjolnir_fireteam_leaving = function() leaving = leaving + 1 end,
    mjolnir_hub_send = function(request)
        if declines then return nil end
        sent[#sent + 1] = request
        return true
    end,
    mjolnir_reply_take = function(name)
        local text = mailbox[name]
        mailbox[name] = nil
        return true, text
    end,
    mjolnir_lobby_connection_get = function() return "ok conn-1\nlock 0\nmax 8\n" end,
    mjolnir_jip_held = function() return held end,
    mjolnir_request_put = function(name, text, reply, keep)
        requests[name] = { text = text, reply = reply, keep = keep }
        return true
    end,
    mjolnir_reply_claim = function(name) claims[name] = true; return true end,
}
-- A picture's upload and render: started, or refused with a reason.
local started, refusal = {}, nil
local function picture(name)
    return function(...)
        started[#started + 1] = { name, ... }
        if refusal then return nil, refusal end
        return true
    end
end
exports.mjolnir_hub_upload = picture("upload")
exports.mjolnir_look_render = picture("render")
exports.mjolnir_looks_dir = function() return "X:\\looks\\" end
local env
env = setmetatable({
    io = { open = function(path, mode)
        opened[#opened + 1] = tostring(path) .. " " .. tostring(mode)
        return nil
    end },
    os = setmetatable({ time = function() return 1000 + math.floor(time) end,
        clock = function() return time end }, { __index = os }),
    ExecuteInGameThreadWithDelay = function(ms, fn) scheduled[#scheduled + 1] = { at = time + ms / 1000, fn = fn } end,
    package = { loadlib = function(_, name)
        if exports[name] == false then return nil end
        return exports[name] or function() end
    end },
    -- The mod's own Windows paths, on any OS (CI runs Linux).
    dofile = function(path) return assert(loadfile((path:gsub("\\", "/")), "t", env))() end,
}, { __index = _G })
env._G = env
local Games = assert(loadfile("mods/MJOLNIRLobby/Scripts/games.lua", "t", env))()
local Json = assert(loadfile("mods/MJOLNIRLobby/Scripts/json.lua", "t", env))()
local notice, inMatch
env.ModRef = { SetSharedVariable = function(_, k, v)
    if k == "MJOLNIR.chatNotice" then notice = v end
end }
Games.init({
    modDir = "mods\\MJOLNIRLobby", json = Json, log = function() end, version = "test",
    inMatch = function() return inMatch end,
    world = function() return "world-1" end,
    info = function() return { map_code = "BGL", game_type = "slayer", players = 1, in_game = false } end,
    net = { isHost = function() return true end, on = function() end, toClients = function() end },
})
do
    eq(notice, "0", "the HUD can tell that this lobby signals new notices")
    local open = env.io.open
    inMatch = true
    Games.notice("unwritable")
    eq(notice, "0", "an unsuccessful open does not wake chat")
    env.io.open = function(path, mode)
        assert(path:match("chat_notice%.txt$") and mode == "ab")
        return {
            write = function(self) return self end,
            close = function()
                eq(notice, "0", "finish the append before waking the HUD")
                return true
            end,
        }
    end
    Games.notice("test")
    eq(notice, "1", "a new notice wakes host chat")
    env.io.open, env.ModRef, inMatch = open, nil, false
end
eq(leaving, 0, "initialization keeps the session unchanged")
Games.prepareFireteamLeave()
eq(leaving, 1, "a requested leave tells the native session first")
local function advance(seconds)
    local target = time + seconds
    while true do
        table.sort(scheduled, function(a, b) return a.at < b.at end)
        if not scheduled[1] or scheduled[1].at > target then break end
        local event = table.remove(scheduled, 1)
        time = event.at
        event.fn()
    end
    time = target
end
local function filesTouched(pattern)
    local n = 0
    for _, o in ipairs(opened) do if o:find(pattern) then n = n + 1 end end
    return n
end

-- A hub call: the request text as the file had it, the reply from the mailbox.
local status, data
Games.call("POST", "/lobbies/x/heartbeat", { players = 2 }, function(s, d) status, data = s, d end)
eq(#sent, 1, "one request handed over")
local id, method, path, body = sent[1]:match("^(%S+) (%S+) (%S+)\n(.*)$")
eq(method, "POST", "method")
eq(path, "/lobbies/x/heartbeat", "path")
eq(body, '{"players":2}', "body")
advance(0.3)
eq(status, nil, "no answer before the reply")
mailbox["hub_reply_" .. id .. ".txt"] = '200\n{"ok":true}'
advance(0.2)
eq(status, 200, "status from the mailbox")
eq(data and data.ok, true, "body from the mailbox")
eq(filesTouched("hub_"), 0, "no hub request or reply file")

-- Escaped UTF-16 pairs in a hub display name must yield the same UTF-8
-- as a literal name, including adjacent pairs and the following BMP text.
local Identity = assert(loadfile("mods/MJOLNIRLobby/Scripts/identity.lua", "t", env))()
local text = dofile("mods/MJOLNIRLobby/Scripts/player_text.lua")
local platform = "Álex Martín" .. string.rep("猫", 22)
Identity.init({
    Games = Games, Net = { on = function() end }, log = function() end, modDir = "mods\\MJOLNIRLobby",
    nameForHub = text.forHub, localName = function() return platform end, presentNames = function() return { platform } end,
})
Identity.tick(true)
local ticketId, request = sent[2]:match("^(%S+) POST /identity/tickets\n(.*)$")
eq(Json.decode(request).platform_name, platform, "complete platform name over 64 bytes")
mailbox["hub_reply_" .. ticketId .. ".txt"] = '201\n' .. [[{"player":{"id":"0000-c","name":"\uD835\uDC68\ud835\udc82\u30C4"}}]]
advance(0.3)
eq(Identity.me().name, "𝑨𝒂ツ", "escaped hub name")
eq(Json.decode([["𝑨𝒂ツ"]]), Identity.me().name, "literal hub name")
eq(text.display(Identity.me().name), "Aaツ", "the UI can draw the escaped name")
for _, invalid in ipairs({ [["\uD800"]], [["\uDC00"]], [["\uDBFF\u0041"]], [["\uD835\uD835"]] }) do
    eq(pcall(Json.decode, invalid), false, "unpaired surrogate in " .. invalid)
end

-- The lobby connection, returned.
eq(Games.connectionText(), "ok conn-1\nlock 0\nmax 8\n", "connection text returned")
eq(filesTouched("lobby_connection"), 0, "no lobby_connection.txt")

-- The held world, asked of the DLL.
eq(Games.worldHeld(), false, "not held")
held = true
eq(Games.worldHeld(), true, "held")
eq(filesTouched("jip_held"), 0, "no jip_held.txt")

-- A DLL that cannot take the request (too long, or no Lua channel) answers
-- nil: the call goes through hub_request.txt instead.
declines = true
Games.call("GET", "/lobbies", nil, function() end)
eq(filesTouched("hub_request.txt"), 1, "file route when the DLL declines")

-- Request files the DLL reads: handed over in memory, the reply claimed and
-- taken from the mailbox; a setting kept for every read.
eq(Games.put("lobby_max.txt", "8", "lobby_max_reply.txt"), "memory", "request in memory")
eq(requests["lobby_max.txt"].text, "8", "request text")
eq(requests["lobby_max.txt"].reply, "lobby_max_reply.txt", "reply claimed")
eq(requests["lobby_max.txt"].keep, false, "one-shot by default")
mailbox["lobby_max_reply.txt"] = "ok 8\n"
eq(Games.reply("lobby_max_reply.txt", "memory"), "ok 8\n", "reply from the mailbox")
eq(Games.put("team_game.txt", "1", nil, true), "memory", "setting in memory")
eq(requests["team_game.txt"].keep, true, "setting kept")
eq(Games.claim("map_install_status.txt"), "memory", "a reply claimed without a request")
eq(claims["map_install_status.txt"], true, "claim reached the DLL")
eq(filesTouched("lobby_max") + filesTouched("team_game"), 0, "no request or reply file")

-- Pictures: file names go to the DLL, the reply comes back like a hub call's,
-- and a slow line gets longer than the 20 s of a JSON call.
declines = false
local touched = filesTouched("hub_") + filesTouched("look")
local function answer(call, text) mailbox["hub_reply_" .. call .. ".txt"] = text end
status, data = nil, nil
local function keep(s, d) status, data = s, d end
eq(Games.looksDir(), "X:\\looks\\", "the folder to export to")
Games.render("a.png", "a.jpg", "a_t.jpg", keep)
eq(started[1][1], "render", "render started")
eq(table.concat(started[1], " ", 3), "a.png a.jpg a_t.jpg", "render's file names")
answer(started[1][2], '200\n{"image":"a.jpg","bytes":5}')
advance(0.2)
eq(status, 200, "rendered")
eq(data.bytes, 5, "what was made")
status = nil
Games.upload("/looks/k/image?variant=full", "a.jpg", keep)
local uploadId = started[2][2]:match("^(%w+) PUT /looks/k/image%?variant=full$")
eq(uploadId ~= nil and uploadId ~= started[1][2], true, "upload's request, with an id of its own")
eq(started[2][3], "a.jpg", "upload's file name")
advance(100)
eq(status, nil, "still waiting after 100 s")
answer(uploadId, '200\n{"ok":true}')
advance(0.2)
eq(status, 200, "uploaded")
status = nil
Games.upload("/looks/k/image", "a.jpg", keep)
advance(129)
eq(status, nil, "waits for the DLL to give up")
advance(3)
eq(status, 0, "a reply that never came")
eq(data, nil, "and nothing with it")
refusal = "a picture must be a plain .png or .jpg name"
Games.upload("/looks/k/image", "..\\a.jpg", keep)
eq(status, 0, "refused")
eq(data.error, refusal, "the DLL's reason")
refusal = nil

-- The same calls from another mod's Lua state: this file run again there,
-- with no Games.init, no loop, and replies of its own.
local loops = #scheduled
local Other = assert(loadfile("mods/MJOLNIRLobby/Scripts/games.lua", "t", env))()
eq(pcall(Other.standalone, "g", Json), false, "the lobby's own prefix refused")
eq(pcall(Other.standalone, "a1", Json), false, "a prefix is letters")
eq(pcall(Other.standalone, "arm"), false, "no decoder refused, before a reply needs it")
local Hub = Other.standalone("arm", Json)
eq(#scheduled, loops, "nothing scheduled by loading it")
local before = #sent
Hub.call("GET", "/looks", nil, keep)
local hubId = sent[before + 1]:match("^(arm%d+) GET /looks\n$")
eq(hubId ~= nil, true, "its own reply name")
answer(hubId, '200\n{"items":[]}')
advance(0.2)
eq(status, 200, "answered without the lobby")
Hub.upload("/looks/k/image", "b.jpg", keep)
eq(started[#started][2]:match("^arm%d+ PUT /looks/k/image$") ~= nil, true, "its upload")
answer(started[#started][2]:match("^%w+"), "401\n" .. '{"error":"not_signed_in"}')
advance(0.2)
eq(status, 401, "signed out")
Hub.render("b.png", "b.jpg", "b_t.jpg", keep)
eq(started[#started][2]:match("^arm%d+$") ~= nil, true, "its render")
answer(started[#started][2], '0\n{"error":"no such picture"}')
advance(0.2)
eq(data.error, "no such picture", "a render's own error")
eq(Hub.looksDir(), "X:\\looks\\", "its folder")
eq(filesTouched("hub_") + filesTouched("look"), touched, "no file opened for any of it")

-- A lobby DLL from before pictures.
exports.mjolnir_hub_upload, exports.mjolnir_look_render, exports.mjolnir_looks_dir = false, false, false
local Old = assert(loadfile("mods/MJOLNIRLobby/Scripts/games.lua", "t", env))().standalone("old", Json)
Old.upload("/looks/k/image", "b.jpg", keep)
eq(status, 0, "no upload in an older DLL")
eq(data.error, "Update MJOLNIR Lobby to share pictures.", "and what to do about it")
eq(Old.looksDir(), nil, "no folder either")

print("games memory channels: " .. checks .. " checks passed")
