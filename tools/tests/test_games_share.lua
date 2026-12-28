-- Run from the repository root with Lua 5.4.
-- MJOLNIRLobby games.lua: share links and join codes. A public game's
-- registration carries a link to copy; a private host's game reaches the hub
-- only once the host asks for a join code, registers unlisted, and stays out
-- of every public path (listing.txt for match history, the Discord session,
-- the log, the status line). The hub is a mailbox the test answers.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function ok(value, label)
    checks = checks + 1
    assert(value, label or "expected a true value")
end

local opened, scheduled, sent, mailbox, requests, logged, toClients, handlers = {}, {}, {}, {}, {}, {}, {}, {}
local time, isHost, clipboard, clipboardWorks = 0, true, nil, true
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
    mjolnir_jip_held = function() return false end,
    mjolnir_request_put = function(name, text)
        requests[name] = text
        return true
    end,
    mjolnir_clipboard_set = function(text)
        if not clipboardWorks then return nil end
        clipboard = text
        return true
    end,
}
local env
env = setmetatable({
    io = { open = function(path, mode)
        opened[#opened + 1] = tostring(path) .. " " .. tostring(mode)
        return nil
    end },
    os = setmetatable({ time = function() return 1000 + math.floor(time) end,
        clock = function() return time end, remove = function() end }, { __index = os }),
    ExecuteInGameThreadWithDelay = function(ms, fn) scheduled[#scheduled + 1] = { at = time + ms / 1000, fn = fn } end,
    package = { loadlib = function(_, name) return exports[name] or function() end end },
    dofile = function(path) return assert(loadfile((path:gsub("\\", "/")), "t", env))() end,
}, { __index = _G })
env._G = env
local language = "en"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return language end)
env.MJOLNIRLocale = locale
local Games = assert(loadfile("mods/MJOLNIRLobby/Scripts/games.lua", "t", env))()
local Json = assert(loadfile("mods/MJOLNIRLobby/Scripts/json.lua", "t", env))()
Games.init({
    modDir = "mods\\MJOLNIRLobby", json = Json, log = function(line) logged[#logged + 1] = tostring(line) end,
    version = "test", world = function() return "world-1" end,
    info = function() return { map_code = "BGL", game_type = "slayer", players = 1, in_game = false } end,
    net = { isHost = function() return isHost end,
        on = function(verb, fn) handlers[verb] = fn end,
        toClients = function(...) toClients[#toClients + 1] = { ... } end },
})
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
local function count(method, path)
    local n = 0
    for _, r in ipairs(sent) do
        if r.method == method and r.path == path then n = n + 1 end
    end
    return n
end
local function latest(method, path)
    for i = #sent, 1, -1 do
        if sent[i].method == method and sent[i].path == path then return sent[i] end
    end
    error("no request " .. method .. " " .. path)
end
local function respond(request, status, body)
    mailbox["hub_reply_" .. request.id .. ".txt"] = status .. "\n" .. body
    advance(0.2)
end
local function wroteListing()
    for _, o in ipairs(opened) do
        if o:find("listing.txt wb", 1, true) then return true end
    end
    return false
end
--- Nothing a player or a log reader sees may carry a private game's code.
local statuses = {}
local function noteStatus() statuses[#statuses + 1] = Games.status() end
local function nowhere(secret, label)
    for _, line in ipairs(logged) do ok(not line:find(secret, 1, true), label .. ": in the log: " .. line) end
    for _, line in ipairs(statuses) do ok(not line:find(secret, 1, true), label .. ": in the status: " .. line) end
    for _, o in ipairs(opened) do ok(not o:find(secret, 1, true), label .. ": in a file name") end
end

-- What a player types or pastes.
eq(Games.parseCode("K7QF-2M9X"), "K7QF2M9X", "a code with its dash")
eq(Games.parseCode("  k7qf 2m9x "), "K7QF2M9X", "lower case, spaces")
eq(Games.parseCode("https://mjolnircore.com/join/K7QF2M9X"), "K7QF2M9X", "a share link")
eq(Games.parseCode("join us: https://mjolnircore.com/join/k7qf-2m9x/?ref=discord#top"), "K7QF2M9X", "a pasted message")
eq(Games.parseCode("https://mjolnircore.com/join/0B6F3C1E-9a2d-4c7e-8f10-2a3b4c5d6e7f"),
    "0b6f3c1e-9a2d-4c7e-8f10-2a3b4c5d6e7f", "a link by lobby id")
eq(Games.parseCode("K7QF2M90"), nil, "a zero is in no code")
eq(Games.parseCode("K7QF2M9"), nil, "too short")
eq(Games.parseCode("../../users"), nil, "a path")
eq(Games.parseCode(""), nil, "nothing")
eq(Games.parseCode(nil), nil, "no text")
eq(Games.showCode("K7QF2M9X"), "K7QF-2M9X", "a code as people read it")
eq(Games.showCode("nope"), "", "not a code")

-- A private host: nothing goes to the hub, and nothing keeps the lobby open.
advance(3)
eq(#sent, 0, "a private game sends the hub nothing")
eq(Games.share().kind, "private", "a private host's row is a join code")
eq(Games.share().state, "none", "no code until asked")
eq(requests["keep_lobby.txt"], "0 0", "a private lobby is not kept open")

-- The host asks for a join code: the lobby is kept open to joins, and the
-- game registers unlisted.
eq(Games.invite(true), true, "a private host may ask")
noteStatus()
eq(requests["keep_lobby.txt"], "1 0", "a join code keeps the lobby open, as a public game does")
eq(Games.share().state, "pending", "being made")
advance(1)
local register = latest("POST", "/lobbies")
ok(register.body:find('"unlisted":true', 1, true), "registered unlisted: " .. register.body)
respond(register, 201, '{"id":"row-1","token":"tok-1","unlisted":true,"code":"K7QF2M9X",'
    .. '"share_url":"https://mjolnircore.com/join/K7QF2M9X"}')
noteStatus()
local share = Games.share()
eq(share.kind, "private", "still a private game")
eq(share.state, "ready", "the code is ready")
eq(share.code, "K7QF2M9X", "the code")
eq(share.link, "https://mjolnircore.com/join/K7QF2M9X", "the link")
eq(Games.isPublic(), false, "a join code does not make the game public")
eq(wroteListing(), false, "no listing.txt: the match never reaches public history")
advance(6)
eq(Games.presence(), nil, "no Discord session for a private game")
for _, m in ipairs(toClients) do
    if m[1] == "publicsession" then eq(m[2], "", "guests are told of no public session") end
end
ok(Games.status():find("join code ready", 1, true), "the status says so: " .. Games.status())
-- The same private listing survives a language change. Its code and link
-- are untouched and remain hidden in the share row and chat.
language = "es-MX"
eq(locale.refresh(), true)
ok(Games.status():find("Código de acceso listo", 1, true), "render the standing listing in Spanish")
eq(Games.share().code, share.code)
eq(Games.share().link, share.link)
local Share = assert(loadfile("mods/MJOLNIRLobby/Scripts/share.lua", "t", env))()
local words = Share.words(Games.share(), false)
eq(words.caption, "CÓDIGO")
eq(words.action, "COPIAR")
eq(words.code, nil)
eq(Games.explain(409), "Esa partida está llena.")
eq(Games.nativeFailure("the Steam join handler faulted (0xC0000005)"),
    "falló la función de Steam para unirse (0xC0000005)")
eq(Games.nativeFailure("no lobby owner (0x8ABC0002)"), "La sala no tiene anfitrión (0x8ABC0002).")
eq(Games.nativeFailure("20 is not between 2 and 16"), "20 está fuera del intervalo de 2 a 16.")
eq(Games.nativeFailure("no lobby owner (0x8ABC0002): extra"), "no lobby owner (0x8ABC0002): extra")
eq(Games.explain(403, { error = "matchmaking_banned",
    message = "Banned from matchmaking until 2026-01-02 12:34 UTC: a {reason} 10%" }),
    "No puedes usar el emparejamiento hasta 2026-01-02 12:34 UTC. Motivo: a {reason} 10%")
noteStatus()
nowhere("K7QF2M9X", "the private code")
language = "en"
eq(locale.refresh(), true)

-- Its heartbeat keeps the code; a hub that lost the row gives a new one.
advance(30)
local beat = latest("POST", "/lobbies/row-1/heartbeat")
respond(beat, 200, '{"ok":true}')
noteStatus()
eq(Games.share().code, "K7QF2M9X", "a heartbeat keeps the code")
advance(31)
respond(latest("POST", "/lobbies/row-1/heartbeat"), 404, '{"error":"not_found"}')
eq(Games.share().state, "pending", "a lost registration is made again")
eq(Games.share().code, nil, "and its old code is not shown")
advance(1)
eq(count("POST", "/lobbies"), 2, "registered again")
respond(latest("POST", "/lobbies"), 201, '{"id":"row-2","token":"tok-2","unlisted":true,"code":"ABCD2345",'
    .. '"share_url":"https://mjolnircore.com/join/ABCD2345"}')
eq(Games.share().code, "ABCD2345", "under a new code")

-- Withdrawn: the row comes down and the lobby closes again.
eq(Games.invite(false), true, "withdrawing")
eq(latest("DELETE", "/lobbies/row-2").method, "DELETE", "the unlisted row is removed")
eq(Games.share().state, "none", "no code")
eq(requests["keep_lobby.txt"], "0 0", "and the lobby is no longer kept open")
advance(3)
eq(count("POST", "/lobbies"), 2, "nothing registers a private game on its own")

-- A hub from before join codes ignores `unlisted` and would list the game:
-- the row comes down at once and no code is shown.
Games.invite(true)
advance(1)
respond(latest("POST", "/lobbies"), 201, '{"id":"row-old","token":"tok-old","heartbeat_seconds":30}')
noteStatus()
eq(latest("DELETE", "/lobbies/row-old").method, "DELETE", "an old hub's public row is removed")
eq(Games.share().state, "failed", "the host is told")
ok(Games.share().why:find("not available", 1, true), "why: " .. tostring(Games.share().why))
eq(Games.share().code, nil, "no code from an old hub")
eq(requests["keep_lobby.txt"], "0 0", "the lobby is not left open")
advance(40)
eq(count("POST", "/lobbies"), 3, "and it does not try again by itself")
-- The same for a reply that claims unlisted with no usable code.
Games.invite(true)
advance(1)
respond(latest("POST", "/lobbies"), 201, '{"id":"row-bad","token":"t","unlisted":true,"code":"lowercase"}')
eq(latest("DELETE", "/lobbies/row-bad").method, "DELETE", "a reply without a real code is refused")
eq(Games.share().state, "failed", "no code shown")

-- A hub that refuses: the reason, in a private host's words.
Games.invite(true)
advance(1)
respond(latest("POST", "/lobbies"), 401, '{"error":"unauthenticated"}')
noteStatus()
eq(Games.share().state, "failed", "refused")
ok(Games.share().why:find("to make a join code", 1, true), "why: " .. tostring(Games.share().why))
language = "es-419"
locale.refresh()
ok(Games.share().why:find("crear un código de acceso", 1, true), "a private rejection uses the join code hint")
language = "en"
locale.refresh()
Games.invite(false)

-- The mod check keeps a game out of join codes as it does public games.
Games.gate = function() return "Update your mods to play online." end
local asked, why = Games.invite(true)
eq(asked, false, "the mod check refuses")
eq(why, "Update your mods to play online.", "its reason")
eq(Games.share().why, "Update your mods to play online.", "shown on the row")
Games.gate = nil

-- Public: a share link, a listing, and no `unlisted` in the request.
opened = {}
Games.setPublic(true)
eq(Games.share().kind, "public", "a public host's row is a share link")
eq(Games.share().state, "pending", "until the hub answers")
advance(1)
local public = latest("POST", "/lobbies")
ok(not public.body:find("unlisted", 1, true), "a public request is as it was: " .. public.body)
respond(public, 201, '{"id":"row-pub","token":"tok-pub","unlisted":false,"code":"PUBC2345",'
    .. '"share_url":"https://mjolnircore.com/join/PUBC2345"}')
eq(Games.share().state, "ready", "listed")
eq(Games.share().link, "https://mjolnircore.com/join/PUBC2345", "its link")
eq(wroteListing(), true, "a public game writes listing.txt")
advance(6)
eq(Games.presence().id, "row-pub", "and has its Discord session")
local last = toClients[#toClients]
eq(last[1], "publicsession", "guests hear of it")
eq(last[2], "row-pub", "by id")
eq(last[6], "PUBC2345", "and by its join code, for their own share link")

-- A hub from before codes still lists a public game: no link, nothing breaks.
Games.setPublic(false)
Games.setPublic(true)
advance(1)
respond(latest("POST", "/lobbies"), 201, '{"id":"row-pub2","token":"tok-pub2"}')
eq(Games.isPublic(), true, "still public")
eq(Games.share().state, "failed", "no link from an old hub")
ok(Games.share().why:find("not available", 1, true), "and the row says so")
ok(Games.status():find("listed in FIND GAMES", 1, true), "and listed all the same")

-- A link the hub sends that is not a plain web address is not copied.
Games.setPublic(false)
Games.setPublic(true)
advance(1)
respond(latest("POST", "/lobbies"), 201, '{"id":"row-pub3","token":"t3","code":"PUBC2346",'
    .. '"share_url":"javascript:alert(1)//join/PUBC2346"}')
eq(Games.share().link, "https://mjolnircore.com/join/PUBC2346", "made from the code instead")

-- Public to private: the listing comes down, and the public code is not
-- carried over as a private one.
Games.setPublic(false)
eq(latest("DELETE", "/lobbies/row-pub3").method, "DELETE", "unlisted")
eq(Games.share().kind, "private", "a private row")
eq(Games.share().state, "none", "with no code until asked")
-- Private with a code, then public: the unlisted row is replaced.
Games.invite(true)
advance(1)
respond(latest("POST", "/lobbies"), 201, '{"id":"row-prv","token":"tp","unlisted":true,"code":"PRVT2345"}')
eq(Games.share().link, "https://mjolnircore.com/join/PRVT2345", "a link made from the code")
Games.setPublic(true)
eq(latest("DELETE", "/lobbies/row-prv").method, "DELETE", "the private row goes when the game goes public")
eq(Games.share().code, nil, "its code is not the public game's")
advance(1)
ok(not latest("POST", "/lobbies").body:find("unlisted", 1, true), "the new registration is public")
respond(latest("POST", "/lobbies"), 201, '{"id":"row-pub4","token":"t4","unlisted":false,"code":"PUBC2347"}')
nowhere("PRVT2345", "the second private code")

-- Changing one's mind while the hub is answering: the row that arrives is
-- for a game that is no longer wanted that way, and is removed.
Games.setPublic(false)
Games.invite(true)
advance(1)
local late = latest("POST", "/lobbies")
Games.invite(false)
respond(late, 201, '{"id":"row-late","token":"tl","unlisted":true,"code":"KATE2345"}')
eq(latest("DELETE", "/lobbies/row-late").method, "DELETE", "an unwanted registration is removed")
eq(Games.share().state, "none", "and shows no code")

-- Copying.
eq(Games.copy("https://mjolnircore.com/join/PUBC2345"), true, "copied")
eq(clipboard, "https://mjolnircore.com/join/PUBC2345", "onto the clipboard")
eq(Games.copy(""), false, "nothing to copy")
eq(Games.copy(nil), false, "no text")
eq(Games.copy(string.rep("x", 3000)), false, "too long for a link")
clipboardWorks = false
eq(Games.copy("x"), false, "a clipboard that refuses says so")
clipboardWorks = true

-- Finding a game by its code.
local found, foundWhy
Games.find("k7qf-2m9x", function(lobby, reason) found, foundWhy = lobby, reason end)
local lookup = latest("GET", "/lobbies/K7QF2M9X")
respond(lookup, 200, '{"lobby":{"id":"row-9","name":"Just us","host":"friend","map_code":"BGL",'
    .. '"game_type":"slayer","players":2,"max_players":8,"state":"open","unlisted":true,"code":"K7QF2M9X"}}')
eq(found and found.id, "row-9", "the game the code leads to")
eq(found and found.unlisted, true, "a private one")
found, foundWhy = nil, nil
Games.find("ZZZZ-ZZZZ", function(lobby, reason) found, foundWhy = lobby, reason end)
respond(latest("GET", "/lobbies/ZZZZZZZZ"), 404, '{"error":"not_found"}')
eq(found, nil, "no game")
ok(foundWhy:find("No game has that code", 1, true), "why: " .. tostring(foundWhy))
Games.find("ZZZZ-ZZZZ", function(lobby, reason) found, foundWhy = lobby, reason end)
respond(latest("GET", "/lobbies/ZZZZZZZZ"), 429, '{"error":"rate_limited"}')
ok(foundWhy:find("Too many wrong codes", 1, true), "why: " .. tostring(foundWhy))
local before = #sent
Games.find("not a code", function(lobby, reason) found, foundWhy = lobby, reason end)
eq(#sent, before, "nothing that is not a code or an id reaches the hub")
eq(foundWhy, "That is not a join code.", "and the player is told")

-- A guest of a public game shares it too, by the code its host sends, once
-- the hub's list confirms the game; a private game's guest has nothing.
isHost = false
advance(2)
eq(Games.share().kind, nil, "a guest with no public session has nothing to share")
handlers.publicsession({ "row-pub", "1", "2", "16", "PUBC2345" }, nil)
advance(1)
respond(latest("GET", "/lobbies"), 200, '{"lobbies":[{"id":"row-pub","state":"open","players":2,"max_players":16}]}')
advance(1)
eq(Games.share().kind, "public", "a guest of a public game")
eq(Games.share().link, "https://mjolnircore.com/join/PUBC2345", "shares its link")
handlers.publicsession({ "", "0", "0", "0", "" }, nil)
advance(1)
eq(Games.share().kind, nil, "and not once the host goes private")
local asGuest = Games.invite(true)
eq(asGuest, false, "a guest cannot make a join code")

-- A local guest can arrive between selecting a network game and receiving
-- the hub's reply. Never write the connection, advertise, or issue a code.
do
    isHost = true
    advance(2)
    local split, joined, why = false, nil, nil
    Games.localOnly = function() return split end
    Games.gate = function() if split then return "Local only" end end
    Games.join({ id = "row-net" }, function(result, reason) joined, why = result, reason end)
    local pending = latest("GET", "/lobbies/row-net/join")
    split = true
    respond(pending, 200, '{"connection_string":"unused"}')
    eq(joined, false); eq(why, "Local only")
    eq(requests["join_request.txt"], nil, "late reply ignored")
    local previous = #sent
    eq(Games.setPublic(true), false); eq(Games.invite(true), false)
    eq(Games.share().kind, nil); eq(Games.presence(), nil)
    eq(#sent, previous, "no public or private registration")
    split = false
    Games.setPublic(true)
    split = true
    advance(2)
    eq(Games.isPublic(), false, "split screen withdraws a previously public choice")
    eq(#sent, previous, "no registration on the next tick")
    Games.gate, Games.localOnly = nil, nil
    eq(Games.share().kind, "private")
end

-- The same platform reply is displayed in the selected language without
-- changing any of the request or response data.
for _, lang in ipairs({ "es-419", "en" }) do
    language = lang
    eq(locale.refresh(), true)
    local why
    exports.mjolnir_join = function() mailbox["join_reply.txt"] = "error no Xbox user is signed in\n" end
    Games.join({ id = "row-xbox" }, function(ok_, reason) eq(ok_, false); why = reason end)
    respond(latest("GET", "/lobbies/row-xbox/join"), 200, '{"connection_string":"unchanged"}')
    advance(1)
    eq(requests["join_request.txt"], "unchanged\n")
    eq(why, lang == "en" and "no Xbox user is signed in" or "no has iniciado sesión en Xbox")
end

print("games share: " .. checks .. " checks passed")
