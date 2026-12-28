-- Run from the repository root with Lua 5.4, or Python + lupa:
-- python -c "from lupa import LuaRuntime; LuaRuntime().execute(open('tools/tests/test_outdated.lua').read())"
--
-- Drives MJOLNIRLobby's outdated.lua (the out-of-date prompt at the main
-- menu) against a stand-in native half and screen kit: when it asks the
-- launcher, what it shows for an answer, and that it shows once a visit.
local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local dir = os.getenv("TEMP") or os.getenv("TMPDIR") or "/tmp"
local native = dir .. "/mjolnir-outdated-test/"
os.execute((package.config:sub(1, 1) == "\\" and "mkdir \"" .. native:gsub("/", "\\") .. "\" 2>nul" or "mkdir -p " .. native))

local function write(name, text)
    local f = assert(io.open(native .. name, "wb"))
    f:write(text)
    f:close()
end
local function read(name)
    local f = io.open(native .. name, "rb")
    if not f then return nil end
    local t = f:read("*a")
    f:close()
    return t
end
os.remove(native .. "update_check.json")

-- The native half: records each request, answers ok.
local requests, launcherReply = {}, "ok\n"
package.loadlib = function(_, name)
    assert(name == "mjolnir_launcher", "unexpected export " .. tostring(name))
    return function()
        requests[#requests + 1] = (read("launcher_request.txt") or ""):match("%S+")
        write("launcher_reply.txt", launcherReply)
    end
end

local pushed = {}
local UI = {
    valid = function(o) return o ~= nil and o ~= false end,
    push = function(spec)
        local rec = { spec = spec, screen = { live = true } }
        pushed[#pushed + 1] = rec
        return rec
    end,
    describe = function(rec, text) rec.spec.description = text end,
    pop = function(rec) rec.screen = nil end,
    playerController = function() return nil end,
}
local delayed = {}
ExecuteInGameThreadWithDelay = function(_, fn) delayed[#delayed + 1] = fn end
StaticFindObject = function() return nil end

local Json = dofile("mods/MJOLNIRLobby/Scripts/json.lua")
local Outdated = dofile("mods/MJOLNIRLobby/Scripts/outdated.lua")
local logs = {}
Outdated.init({ json = Json, ui = UI, log = function(m) logs[#logs + 1] = m end, nativeDir = native })

-- Pure parts first.
eq(Outdated.findings({ items = {}, unsupported = {} }), nil, "nothing found")
eq(Outdated.findings(nil), nil, "no result")
eq(Outdated.arrived(100, nil), true, "first tick is an arrival")
eq(Outdated.arrived(101.5, 100), false, "the next poll is not")
eq(Outdated.arrived(200, 100), true, "back after a match is")
eq(Outdated.itemLine({ kind = "code", name = "MJOLNIRLobby", installed = "0.14.0", latest = "0.15.0" }),
    "MJOLNIRLobby (mod)   0.14.0 > 0.15.0", "code mod line")
eq(Outdated.itemLine({ kind = "content", name = "Blood Gulch", installed = Json.null, latest = "1.1.0" }),
    "Blood Gulch (hub)   ? > 1.1.0", "no installed version")
eq(Outdated.itemLine({ kind = "content", name = "Wizard", latest = "1.0.0", repair = true }),
    "Wizard   (FILES MISSING)", "repair line")

local many = { items = {}, unsupported = { { kind = "pak", name = "z_Mod_P" } } }
for i = 1, 8 do many.items[i] = { kind = "content", name = "Map " .. i, installed = "1.0.0", latest = "1.1.0" } end
local title, text = Outdated.describe(Outdated.findings(many))
eq(title, "UNSUPPORTED MULTIPLAYER MODS", "blocked multiplayer takes priority over updates")
assert(text:find("z_Mod_P", 1, true) and text:find("Restart Halo", 1, true))
assert(text:find("and 2 more", 1, true), "lists six and counts the rest")
assert(text:find("1 single-player mod active", 1, true), "mentions the unsupported mod")
title = Outdated.describe(Outdated.findings({ items = {}, unsupported = many.unsupported }))
eq(title, "UNSUPPORTED MULTIPLAYER MODS", "title with only unsupported mods")
eq(Outdated.describe(Outdated.findings({multiplayer_policy=1, multiplayer_error="file mismatch"})),
    "CHECK GAME FILES", "failed verification has a repair prompt")

-- Approval must be explicit and from a launcher which checks Hub content.
local clean = Outdated.verdictFor(Json.decode('{"multiplayer_policy":1,"multiplayer_allowed":true,"unsupported":[]}'))
eq(clean, "clean:1", "policy version on the wire")
eq(Outdated.verdictFor({ unsupported = {} }), "legacy", "an earlier launcher cannot approve multiplayer")
for _, body in ipairs({
    '{}', '{"unsupported":null}', '{"unsupported":[]}', '{"multiplayer_allowed":true}',
    '{"multiplayer_allowed":true,"unsupported":{"item":"unknown"}}',
    '{"multiplayer_allowed":true,"unsupported":[],"multiplayer_error":"unreadable"}'
}) do
    local r = Json.decode(body)
    r.multiplayer_policy = 1
    eq(Outdated.verdictFor(r), "failed", "missing or inconsistent result " .. body)
end
eq(Outdated.verdictFor({ multiplayer_policy = 1, unsupported = { {kind = "hub"} } }), "mods:1", "Hub gameplay pack")
eq(Outdated.verdictFor({ multiplayer_policy = 1, multiplayer_error = "repair needed",
    unsupported = { {kind = "hub"} } }), "mods:1", "a separate runtime error cannot hide loaded mods")
eq(Outdated.rejection(clean), nil)
eq(Outdated.rejection("unchecked"), nil)
for _, invalid in ipairs({ "clean", "clean:2", "legacy", "unknown", "failed", "", "mods:1" }) do
    assert(Outdated.rejection(invalid) and Outdated.rejection(invalid, true), "cannot approve " .. invalid)
end
local function peer(verdict, at, now, ready, rejected)
    for _, host in ipairs({true, false}) do
        local report = verdict and {verdict = verdict, at = at}
        local approved, why = Outdated.peerStatus(report, 100, now, host)
        eq(approved, ready, "peer ready " .. tostring(verdict))
        eq(why ~= nil, rejected, "peer rejection " .. tostring(verdict))
    end
end
peer(nil, nil, 100, false, false)
peer(nil, nil, 191, false, true)
peer("unchecked", 130, 150, false, false)
peer("unchecked", 330, 341, false, true)
peer(clean, 110, 120, true, false)
peer(clean, 110, 201, false, true)
peer("mods:1", 101, 101, false, true)
peer("clean", 101, 101, false, true)
peer("failed", 101, 101, false, true)

-- At the main menu: the first tick asks, the answer shows once.
local menu = { IsActivated = function() return true end }
Outdated.tick(menu)
eq(#requests, 1, "the first visit asks the launcher")
eq(requests[1], "check", "for a check")
eq(#pushed, 0, "nothing to show before the answer")

eq(Outdated.verdict(), "unchecked", "no approval before a reply")
assert(Outdated.mpBlock(), "join waits for check")
-- A file still open in another process can survive the native cleanup.
local function answer(fields, at)
    local stamp = at and ('"checked_at":' .. at .. ',') or ''
    write("update_check.json", '{' .. stamp .. '"multiplayer_policy":1,' .. fields .. '}')
end
for _, at in ipairs({ false, 1, os.time() + 600 }) do
    answer('"multiplayer_allowed":true,"unsupported":[]', at)
    Outdated.poll()
    eq(Outdated.verdict(), "unchecked", "ignore approval outside the current request")
    assert(Outdated.checking(), "continue waiting for the current reply")
end
answer('"multiplayer_allowed":true,"items":[{"kind":"code","id":"MJOLNIRLobby","name":"MJOLNIRLobby",'
    .. '"installed":"0.14.0","latest":"0.15.0","release_id":null,"repair":false}],"unreachable":[],"unsupported":[]', os.time())
Outdated.tick(menu)
eq(Outdated.verdict(), clean, "explicit approval")
eq(Outdated.mpBlock(), nil, "allowed to join")
eq(#pushed, 1, "the answer shows")
eq(pushed[1].spec.title, "UPDATE AVAILABLE", "titled")
eq(pushed[1].spec.buttons[1].label, "UPDATE AND RESTART", "first button")

-- Not again on this visit, even once dismissed.
pushed[1].spec.buttons[2].onClick()
Outdated.tick(menu)
Outdated.tick(menu)
eq(#pushed, 1, "once a visit")
eq(#requests, 1, "no new check on the same visit")

-- Covered by another screen: waits until the menu is on top again.
local covered = { IsActivated = function() return false end }
-- A new visit (back from a match), with a fresh answer still in hand.
local realTime = os.time
os.time = function() return realTime() + 60 end
Outdated.tick(covered)
eq(#requests, 1, "a recent answer is reused")
eq(#pushed, 1, "not over another screen")
Outdated.tick(menu)
eq(#pushed, 2, "shown again on the next visit")

-- UPDATE AND RESTART asks the launcher to update and quits after a moment.
pushed[2].spec.buttons[1].onClick()
eq(requests[#requests], "update", "asks for the update")
eq(#delayed, 1, "the quit is scheduled")
assert(pushed[2].spec.description:find("Opening the MJOLNIR launcher", 1, true), "says what happens")

-- Much later: asks again.
os.time = function() return realTime() + 1000 end
os.remove(native .. "update_check.json")
Outdated.tick(menu)
eq(requests[#requests], "check", "a stale answer is asked for again")
eq(Outdated.verdict(), "unchecked", "do not reuse stale approval during recheck")
answer('"multiplayer_allowed":true,"unsupported":[]', realTime())
os.time = function() return realTime() + 1950 end
Outdated.poll()
assert(not Outdated.checking(), "a leftover file does not prevent timeout")
eq(Outdated.verdict(), "unchecked", "an expired check cannot approve play")
assert(Outdated.mpBlock() and Outdated.checking(), "a new join requests another check")
write("update_check.json", "{")
Outdated.poll()
assert(Outdated.mpBlock(), "an unreadable response is not a pass")
answer('"multiplayer_error":"repair needed","unsupported":[{"kind":"hub"}]', os.time())
Outdated.poll()
eq(Outdated.verdict(), "mods:1")
assert(Outdated.mpBlock():find("single%-player"), "active mods explain how to play")
os.time = function() return realTime() + 3000 end
answer('"multiplayer_allowed":true,"unsupported":[]', os.time())
Outdated.tick(covered)
eq(Outdated.verdict(), "mods:1", "changing files cannot unload a mod mid-session")
os.time = realTime

-- Exercise the same native invalidation used at a join, when the host
-- makes a code and before the next match, without touching a game install.
local generation, inMenu = 0, true
local game = { contentGeneration=function() return generation end,
    put=function() return nil end, reply=function() return nil end }
local function fresh()
    os.remove(native .. "update_check.json")
    local check = dofile("mods/MJOLNIRLobby/Scripts/outdated.lua")
    check.init({json=Json, ui=UI, nativeDir=native, log=function() end, games=game,
        inFrontend=function() return inMenu end})
    check.poll()
    answer('"multiplayer_allowed":true,"unsupported":[]', os.time())
    check.poll()
    eq(check.mpBlock(), nil, "clean launch")
    return check
end
local observed = fresh()
generation = generation + 1
os.remove(native .. "update_check.json")
assert(observed.mpBlock() and observed.checking(), "a change must first get a new verdict")
eq(observed.verdict(), "unchecked", "do not send approval after a file change")
generation = generation + 1
answer('"multiplayer_allowed":true,"unsupported":[]', os.time())
local started = #requests
observed.poll()
eq(observed.verdict(), "unchecked", "discard an approval racing a live install")
-- A join code lookup can finish between discarding this reply and the
-- next poll. FIND GAMES must keep the invite waiting for a fresh answer.
assert(observed.checking(), "the pending join survives a discarded file check")
eq(#requests, started, "do not race the previous launcher process as it exits")
os.remove(native .. "update_check.json")
observed.poll()
eq(#requests, started + 1, "the next poll requests one replacement")
assert(observed.mpBlock(), "no approval while the replacement is pending")
answer('"multiplayer_allowed":true,"unsupported":[]', os.time())
observed.poll()
assert(not observed.checking(), "resume the pending join after verification")
eq(observed.mpBlock(), nil, "a completed approved map install allows play")
generation = generation + 1
os.remove(native .. "update_check.json")
assert(observed.checking(), "a change just before JOIN also waits for the next poll")
eq(observed.verdict(), "unchecked", "JOIN saw the changed folder before the next tick")
observed.poll()
answer('"multiplayer_allowed":false,"unsupported":[{"kind":"hub","name":"Super Jump"}]', os.time())
observed.poll()
assert(not observed.checking(), "a denied join must show its reason without waiting")
local before=#pushed
inMenu = false
assert(observed.mpBlock(), "a match cannot become public with loaded mods")
eq(#pushed, before, "never offer to quit from a match")
inMenu = true
assert(observed.mpBlock(), "blocked after a live mod install")
eq(#pushed, before+1)
eq(pushed[#pushed].spec.title, "UNSUPPORTED MULTIPLAYER MODS")
eq(pushed[#pushed].spec.subtitle, "RESTART HALO FOR MULTIPLAYER")
pushed[#pushed].spec.description = "" -- the campaign panel finished opening
delayed[#delayed]()
assert(pushed[#pushed].spec.description:find("Super Jump",1,true))
eq(pushed[#pushed].spec.buttons[2].label, "KEEP PLAYING SOLO")
local _, longName = Outdated.describe({items={}, unsupported={{name=("a"):rep(66).."雪山"}}})
assert(longName:find(("a"):rep(66).."...",1,true), "truncate only between UTF-8 characters")
assert(observed.mpBlock())
eq(#pushed, before+1,"the prompt is not stacked")
inMenu = false
local requestCount = #requests
pushed[#pushed].spec.buttons[1].onClick()
eq(#requests, requestCount, "ignore a stale restart button after travel")
inMenu = true
pushed[#pushed].spec.buttons[2].onClick()
pushed[#pushed].spec.description = ""
delayed[#delayed]()
eq(pushed[#pushed].spec.description, "", "the dismissed prompt is not restored")
-- After a solo match, the main menu activates just before the lobby.
-- A repeated automatic prompt here was left underneath the lobby, preventing
-- the next host or join attempt from showing the player's restart options.
local afterSolo = #pushed
observed.tick(menu)
observed.tick(covered)
eq(#pushed, afterSolo, "keep playing solo survives returning to the lobby")
assert(observed.mpBlock(), "choosing solo never authorizes the next join")
eq(#pushed, afterSolo+1, "the join prompt is over the lobby")
-- Back can deactivate a widget without destroying it or pressing button 2.
pushed[#pushed].screen.IsActivated = function() return false end
assert(observed.mpBlock())
eq(#pushed, afterSolo+2, "Back does not swallow the next restart option")
pushed[#pushed].spec.buttons[2].onClick()
generation = generation + 1
os.remove(native .. "update_check.json")
observed.poll()
answer('"multiplayer_allowed":false,"unsupported":[{"kind":"hub","name":"Other gameplay mod"}]', os.time())
observed.tick(menu)
eq(#pushed, afterSolo+3, "a different warning is shown automatically")
local failed = fresh()
generation = nil
assert(not failed.checking(), "a broken watcher is a failure rather than a pending check")
assert(failed.mpBlock() and failed.verdict()=="failed", "missing watcher cannot approve a guest")

-- Render the same verdict for both peers. A legacy recipient still gets
-- the original English even when the sender runs the game in Spanish.
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua")
local es = locale.load("mods/MJOLNIRCore", "es-419")
local old = _G.MJOLNIRLocale
_G.MJOLNIRLocale = es
local localCheck = dofile("mods/MJOLNIRLobby/Scripts/outdated.lua")
_G.MJOLNIRLocale = old
eq(localCheck.rejection("mods:1", false, locale.english()), Outdated.rejection("mods:1"))
assert(localCheck.rejection("mods:1"):find("1 mod de un solo jugador activo"))
assert(Outdated.rejection("mods:2", false, es):find("2 mods de un solo jugador activos"))
assert(localCheck.rejection("failed", true):find("anfitrión"))
local _, reason, code = Outdated.peerStatus(nil, 2, 100, true, es)
eq(reason, "El anfitrión no confirmó sus mods de multijugador.")
eq(code, "stopped")
eq(select(3, Outdated.peerStatus({ at = 300, verdict = "unchecked" }, 1, 301, false, es)), "timeout")
local esTitle, esText = localCheck.describe({ items = { { name = "Mod ñ", repair = true } }, unsupported = {} })
eq(esTitle, "ACTUALIZACIÓN DISPONIBLE")
assert(esText:find("Mod ñ   (FALTAN ARCHIVOS)", 1, true))

eq(localCheck.itemLine({ kind = "launcher", name = "MJOLNIR Launcher", installed = "2", latest = "3" }),
    "Iniciador de MJOLNIR   2 > 3")
eq(localCheck.itemLine({ kind = "core", name = "MJOLNIR core (UE4SS)", installed = "1", latest = "2" }),
    "Núcleo de MJOLNIR (UE4SS)   1 > 2")
eq(localCheck.itemLine({ kind = "content", name = "MJOLNIR Launcher", repair = true }),
    "MJOLNIR Launcher   (FALTAN ARCHIVOS)", "keep community names")
local _, names = localCheck.describe({ items = {}, unsupported = {
    { kind = "ue4ss", name = "Extra scripts in Mod ñ", files = { "Game/ue4ss/Mods/Mod ñ/foo.lua" } },
    { kind = "ue4ss", name = "Extra scripts in Custom", files = { "Game/ue4ss/Mods/Extra scripts in Custom" } },
    { kind = "pak", name = string.rep("ñ", 40) },
} })
assert(names:find("Scripts adicionales en Mod ñ", 1, true))
assert(names:find("Extra scripts in Custom", 1, true))
assert(names:find(string.rep("ñ", 33) .. "...", 1, true))

os.remove(native .. "update_check.json")
localCheck.init({ json = Json, ui = UI, nativeDir = native, log = function() end })
localCheck.tick(menu)
answer('"multiplayer_allowed":false,"unsupported":[{"kind":"hub","name":"Other gameplay mod"}]', os.time())
localCheck.tick(menu)
local prompt = pushed[#pushed].spec
launcherReply = "error the MJOLNIR launcher was not found; open it once\n"
prompt.buttons[1].onClick()
assert(prompt.description:find("no se encontró el iniciador de MJOLNIR", 1, true))
launcherReply = "error future diagnostic %1 {path}\n"
prompt.buttons[1].onClick()
assert(prompt.description:find("future diagnostic %1 {path}", 1, true))

print("test_outdated: ok")
