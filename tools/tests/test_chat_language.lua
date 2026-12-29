-- Run from the repo root with Lua 5.4. No engine, native files or preferences.
local core, hud = "mods/MJOLNIRCore", "mods/MJOLNIRHud/Scripts/"
local detected
local L = dofile(core .. "/Scripts/Locale.lua").load(core, "auto", function() return detected end)
local function noop() end
local function identity(s) return s end
local function yes() return true end
local keys, saved = {}, nil
local env = setmetatable({
    MJOLNIRLocale = L, FText = identity, FName = identity, package = {},
    Key = { Y = 1, RETURN = 2 }, RegisterHook = noop,
    RegisterKeyBind = function(id, _, fn) keys[id] = fn end,
    ExecuteInGameThread = function(fn) fn() end,
    io = { open = function(path, mode)
        if mode == "wb" then
            assert(path:find("chat_rules.txt", 1, true))
            return { write = function(_, value) saved = value end, close = noop }
        end
    end },
}, { __index = _G })
env._G = env
function env.dofile(path)
    return assert(loadfile(path:gsub("\\", "/"), "t", env))()
end

local Chat = env.dofile(hud .. "chat.lua")
local Commands = env.dofile(hud .. "commands.lua")
local english = dofile(hud .. "chat.lua")
assert(Commands.suggest("/k", true)[1].label == "/kick <player>")
detected = "es-MX"
assert(L.refresh() and L.language == "es-419")
local kick = Commands.suggest("/k", true)[1]
assert(kick.label == "/kick <jugador>" and kick.complete == "/kick " and kick.help:find("Expulsar"))
assert(#Commands.suggest("/k", false) == 0)
local player = { name = "ID123", index = 2, display = "Ñandú %1 {name}" }
assert(Commands.suggest("/kick ñan", true, { player.display })[1].complete == "/kick " .. player.display)
local command, target = Commands.parse(" /KICK  Àlex déjà\t")
assert(command == "kick" and target == "Àlex déjà")
local kicked
local cx = { players = function() return { player } end, kick = function(name) kicked = name end }
local answer = Commands.run(cx, { here = true, index = 0 }, "/kick ñandú")
assert(kicked == player.name and answer[1] == "Expulsaste a Ñandú %1 {name}.")
assert(Commands.run(cx, { here = false }, "/ban id123")[1]:find("anfitrión"))

-- Only system notices carry a tag. Their encoded English also works on
-- older clients. Player chat, untyped system lines and future IDs are opaque.
local notice = english.encodeNotice("rate")
assert(Chat.encodeNotice("rate") == notice and notice:find("slow down", 1, true))
assert(Chat.decodeLine(notice).text:find("más despacio", 1, true))
local text = english.decodeLine(notice).text
for _, id in ipairs({ -2, -1, 2 }) do
    local wire = english.encodeLine({ channel = "all", index = id, name = player.display, text = text })
    local decoded = Chat.decodeLine(wire)
    assert(decoded.name == player.display and decoded.text == text)
end
assert(Chat.decodeLine(Chat.LINE .. "a|-|-99||future").text == "future")
assert(Chat.decodeLine(Chat.LINE .. "a|-|-1||" .. text).text == text)
assert(english.decodeLine(Chat.encodeLine({ channel = "team", name = "Red", team = "Blue",
    index = 2, text = "¡Hola! {name}" })).text == "¡Hola! {name}")
local prefix = ("ñ"):rep(79)
assert(Chat.clean(prefix .. "Añ") == prefix .. "A" and Chat.clean(prefix .. "ñ") == prefix .. "ñ")
do
    -- In CP1252, %c can match the second byte of Á or Í. Check both the
    -- wire and the record without changing the locale for later tests.
    local previous = os.setlocale(nil, "ctype")
    os.setlocale("English_United States.1252", "ctype")
    local sender, words = "Álex 𝘼ツ", "¡Ídolo! ¿Cómo estás?…"
    local _, clean = english.decodeSay(Chat.encodeSay("all", "\t" .. words .. "\0\r\n"))
    assert(clean == words)
    local line = { channel = "all", index = 1, name = sender, text = clean }
    local received = Chat.decodeLine(english.encodeLine(line))
    assert(received.name == sender and received.text == words)
    local json = Chat.encodeRecord("1", "ASC", 0, { line })
    assert(json:find(sender, 1, true) and json:find(words, 1, true))
    assert(Chat.clean("one\0 \t two|\127three") == "one two/ three")
    assert(os.setlocale(previous, "ctype"))
end

local avatarChecks, writes = 0, 0
local w = setmetatable({ IsValid = yes, SetVisibility = noop }, { __index = function(self, name)
    local block = { SetText = function(b, s) b.value = s; writes = writes + 1 end,
        SetVisibility = function(b, v) b.visibility = v; writes = writes + 1 end,
        SetRenderOpacity = function(b, a) b.opacity = a; writes = writes + 1 end,
        SetBrushFromTexture = function(b, tex) b.texture = tex end,
        HasKeyboardFocus = function() return name == "ChatRulesAccept" end }
    self[name] = block
    return block
end })
local sent = {}
local remote = {
    PlayerState = { GetPlayerName = function() return { ToString = function() return player.name end } end },
    ClientMessage = function(_, msg) sent[#sent + 1] = msg end,
}
Chat.init({
    dir = "mods\\MJOLNIRHud", createWidget = function() return w end, font = noop,
    playerText = { display = identity }, colorOf = noop,
    avatar = function()
        avatarChecks = avatarChecks + 1
        if avatarChecks == 2 then return "ready" end
    end,
    now = function() return 42 end, pc = noop, match = yes, matchId = noop, hidden = noop,
    isHost = yes, teams = yes, teamColor = noop, localIndex = function() return 0 end,
    seatOf = noop, log = noop, bench = function() error("never run on behalf of a client") end,
})
local match = { startedAt = 1, mode = { teams = true }, variant = "warfare" }
for _, cmd in ipairs({ "/suicide", "/kick id123", "/unknown", "/bench" }) do
    assert(Chat.heardSay(remote, Commands.PREFIX .. cmd))
end
Chat.tick(match)
assert(#sent == 3 and sent[1] == english.encodeNotice("wait") and sent[2] == english.encodeNotice("host"))
assert(Chat.decodeLine(sent[1]).text:find("asignado"))
assert(Chat.decodeLine(sent[2]).text:find("anfitrión"))
assert(Chat.decodeLine(sent[3]).text:find("desconocido"))
assert(Chat.controls.hint(match):find("Y  EQUIPO") and Chat.controls.hint(match):find("M  MAPA"))
do
    Chat.show({ index = 2, name = "Rosa", text = "Aquí", channel = "team" })
    Chat.frame(42)
    local last = writes
    assert(w.ChatText9.value == "Aquí" and avatarChecks == 1)
    for i = 1, 59 do Chat.frame(42 + i / 60) end
    assert(writes == last and avatarChecks == 1, "settled chat does no row work between retries")
    Chat.frame(43)
    assert(w.ChatAvatar9.texture == "ready" and avatarChecks == 2, "late portrait wakes the row")
    Chat.frame(42 + Chat.SHOW_SECONDS + Chat.FADE_SECONDS / 2)
    assert(w.ChatLine9.opacity == 0.5, "the original time-based fade is preserved")
    Chat.frame(42 + Chat.SHOW_SECONDS + Chat.FADE_SECONDS)
    assert(w.ChatLine9.visibility == 1, "the row retires on time")
end
do
    -- The host still consumes notices from older lobbies. New lobbies
    -- signal the completed write, so an empty inbox costs no file opens.
    local reads, version, busy = 0, "0", false
    local openFile = env.io.open
    env.ModRef = { GetSharedVariable = function(_, key)
        assert(key == "MJOLNIR.chatNotice")
        return version
    end }
    env.io.open = function(path, mode)
        if not path:match("chat_notice%.txt$") then return openFile(path, mode) end
        reads = reads + 1
        if busy then return nil, "locked", 13 end
        if version ~= "1" then return nil, "absent", 2 end
        return { read = function() return os.time() .. "\tGames updated\n" end, close = noop }
    end
    env.os = setmetatable({ remove = noop }, { __index = os })
    Chat.tick(match)
    Chat.tick(match)
    assert(reads == 1)
    version, busy = "1", true
    Chat.tick(match)
    busy = false
    Chat.tick(match)
    Chat.tick(match)
    Chat.frame(42)
    assert(reads == 3 and w.ChatText9.value == "Games updated", "retry transient read failure")
    version = nil
    Chat.tick(match)
    Chat.tick(match)
    assert(reads == 5, "old lobby fallback")
    env.ModRef, env.io.open, env.os = nil, openFile, nil
end
keys[env.Key.Y]()
assert(w.ChatRulesBody.value:find("cuenta") and w.ChatRulesList.value:find("moderadores"))
assert(w.ChatRulesKeys.value:find("AHORA NO") and not saved)
Chat.controls.available, Chat.controls.pad = true, true
keys[env.Key.RETURN]()
assert(saved == "1" and w.ChatChannel.value == "EQUIPO" and w.ChatHint.value:find("CRUCETA"))

-- A benchmark reports translated results without renaming measurements in logs.
local Bench, seconds = env.dofile(hud .. "bench.lua"), 118
local coord = function() return { X = 1, Y = 2, Z = 3, Pitch = 0, Yaw = 0 } end
local pc = {
    PlayerCameraManager = { GetCameraLocation = coord, GetCameraRotation = coord, GetFOVAngle = function() return 90 end },
    GetViewTarget = noop, SetViewTargetWithBlend = noop,
    GetWorld = function()
        return { SpawnActor = function() return { CameraComponent = {}, K2_SetActorLocationAndRotation = noop } end }
    end,
}
local result, logs = nil, {}
local function notify(lines) result = lines end
Bench.init({ log = function(line) logs[#logs + 1] = line end, liveFor = function() return seconds end,
    pc = function() return pc end, map = function() return "map_%1_{width}" end })
assert(Bench.chat(notify)[1]:find("2 segundos"))
seconds = 119
assert(Bench.chat(notify)[1]:find("1 segundo más"))
seconds = 120
env.FindAllOf = function() return {} end
assert(Bench.chat(notify)[1]:find("vegetación"))
env.FindAllOf = function()
    return { { IsValid = yes, GetOwner = noop, IsVisible = yes, SetVisibility = noop,
        GetFName = function() return { ToString = function() return "MJFol_Grass" end } end } }
end
assert(Bench.chat(notify)[1]:find("mjolnir_hitches on"))
local now = os.clock()
Bench.frame(now)
assert(Bench.chat(notify)[1]:find("cámara"))
assert(Bench.chat(notify)[1]:find("en curso"))
for i = 1, 70 do Bench.frame(now + i) end
assert(result[1]:find("Prueba en map_%1_{width}", 1, true) and result[2]:find("Vegetación"))
assert(result[3]:find("bandeja de salida") and table.concat(logs):find("no foliage shadows"))

detected = "en"
assert(L.refresh() and Commands.suggest("/k", true)[1].label == "/kick <player>")
assert(Chat.decodeLine(notice).text == text)
print("Chat languages: commands, mixed-version notices, player text, rules, controls and benchmark passed")
