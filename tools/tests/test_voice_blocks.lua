-- Two isolated mod states, a memory-only disk and a delayed Hub. No account,
-- microphone or HTTP requests. Run with lua5.4 tools/tests/test_voice_blocks.lua.
local core, hud = "mods/MJOLNIRCore/Scripts/", "mods/MJOLNIRHud/Scripts/"
local Blocks = dofile(core .. "VoiceBlocks.lua")
local Mutes = dofile(hud .. "voice_controls.lua")
local Commands = dofile(hud .. "commands.lua")
local checks = 0
local function eq(got, want, label)
    checks = checks + 1
    assert(got == want, (label or "value") .. ": " .. tostring(got) .. " ~= " .. tostring(want))
end
local function uuid(n) return ("00000000-0000-4000-8000-%012d"):format(n) end
local a, b, c, d = uuid(1), uuid(2), uuid(3), uuid(4)
local user = { id = a }
local shared, files, sent = {}, {}, {}
local mod = {
    GetSharedVariable = function(_, key) return shared[key] end,
    SetSharedVariable = function(_, key, value) shared[key] = value end,
}
local disk = {
    save = function(key, data) files[key] = data end,
    read = function(key) return files[key] end,
}
local function call(method, path, body, done)
    sent[#sent + 1] = { method = method, path = path, body = body, done = done }
end
local lobby, hudPrefs = Blocks.new(mod, disk), Blocks.new(mod, disk)
local function sync(t)
    lobby.sync(user, call, t)
    hudPrefs.refresh()
    return sent[#sent]
end
sync(0)
eq(#sent, 1)
eq(sent[1].method, "GET")
eq(sent[1].path, "/players/voice-blocks")
eq(sent[1].body, nil)
eq(hudPrefs.set(a, true), false, "cannot block yourself")
eq(hudPrefs.set("name", true), false)
eq(hudPrefs.set(nil, true), false)
eq(hudPrefs.set(b, true), true)
eq(hudPrefs.blocked(b), true, "local before network")
eq(files[a], a .. "\n+" .. b, "durable pending decision")
sync(1)
eq(#sent, 1, "one request in flight")
sent[1].done(200, { listener_id = a, subjects = {c, a, "bad"} })
local pending = sync(2)
eq(hudPrefs.blocked(c), true)
eq(hudPrefs.blocked(b), true, "GET cannot erase a new choice")
eq(hudPrefs.blocked(a), false)
eq(hudPrefs.blocked("bad"), false)
eq(pending.method, "POST")
eq(pending.body.blocked, true)
eq(pending.body.listener_id, a)
eq(pending.body.subject_id, b)
eq(hudPrefs.set(b, false), true)
pending.done(200, { blocked = true })
local cancel = sync(3)
eq(cancel.body.blocked, false, "unblock beats in-flight write")
eq(hudPrefs.blocked(b), false)
cancel.done(0)
sync(4)
eq(#sent, 3, "offline backoff")
eq(files[a]:find("-" .. b, 1, true) ~= nil, true)
eq(files[a]:find("=" .. c, 1, true) ~= nil, true)
-- Recreate both Lua states as on the next launch.
shared = {}
lobby, hudPrefs = Blocks.new(mod, disk), Blocks.new(mod, disk)
local retry = sync(1)
eq(retry.body.blocked, false)
eq(retry.body.subject_id, b)
eq(hudPrefs.blocked(b), false)
eq(hudPrefs.blocked(c), true, "cached while offline")
retry.done(429)
sync(90)
eq(#sent, 4, "retry after rate limit")
retry = sync(91)
eq(#sent, 5)
retry.done(200, { blocked = false })
eq(files[a], a .. "\n=" .. c)
local reload = sync(92)
eq(reload.method, "GET")
reload.done(200, {listener_id = a, subjects = { c }})
sync(93)
eq(#sent, 6, "no needless writes")
hudPrefs.set(d, true)
local obsolete = sync(94)
user = {id = b}
local newUser = sync(95)
eq(newUser.method, "GET")
eq(hudPrefs.blocked(c), false, "other listener")
obsolete.done(200, {blocked = true})
eq(files[a]:find("+" .. d, 1, true) ~= nil, true, "obsolete request ignored")
newUser.done(200, { listener_id = a, subjects = {c} })
sync(96)
eq(hudPrefs.blocked(c), false, "wrong account response")
user = nil
sync(97)
eq(hudPrefs.available(c), false, "signed out")
eq(hudPrefs.set(d, true), false)
user = { id = a }
local gone = sync(98)
eq(gone.body.subject_id, d)
gone.done(404, { error = "subject_not_found" })
eq(sync(99).method, "GET", "deleted player does not stall the queue")
sent[#sent].done(200, { listener_id = a, subjects = {} })
sync(100)
eq(hudPrefs.blocked(c), false, "another device unblocked")
eq(files[a], a .. "\n")
local before = #sent
sync(101)
eq(#sent, before, "read refresh throttled")
eq(lobby.lobbySet(456, true), true)
hudPrefs.lobbyRefresh({[456] = true})
eq(hudPrefs.lobbyMuted(456), true, "anonymous lobby visitor")
eq(files[a], a .. "\n", "no lobby addresses on disk")
hudPrefs.lobbyRefresh({})
lobby.lobbyRefresh()
eq(lobby.lobbyMuted(456), false, "forget departed lobby visitor")
eq(lobby.lobbySet(0, true), false)
local dirty = 0
local mutes = Mutes.new(hudPrefs, function() dirty = dirty + 1 end)
local function player(index, name, id)
    return { index = index, name = name, stateAddress = 100 + index, userId = id }
end
local mine, guest = player(4, "Self", a), player(8, "Guest")
local linked, visitor, bot = player(0, "Blue", c), player(1, "Red"), player(7, "Bot")
bot.bot = true
local match = {players = {[4] = mine, [8] = guest, [0] = linked, [1] = visitor, [7] = bot}, second = {index = 8}}
local function board(...)
    local rows = {{team = "Red"}}
    for _, p in ipairs({...}) do rows[#rows + 1] = {player = p} end
    mutes.roster(rows, match, 4)
end
local function press(key) return mutes.input(key, match, 4) end
mutes.refresh(match.players)
board(mine, guest, bot)
eq(mutes.hint(match, false, "TAB"), "TAB", "nothing to mute")
eq(press("next"), false)
board(mine, guest, linked, visitor, bot)
eq(mutes.hint(match, false, "TAB"):find("UP/DOWN", 1, true) ~= nil, true)
press("toggle")
eq(dirty, 0, "never auto-select a target")
press("next")
eq(mutes.focused(linked), true)
eq(mutes.hint(match, true, ""):find("Y  BLOCK VOICE", 1, true) ~= nil, true)
board(visitor, bot, mine, linked)
eq(mutes.focused(linked), true, "rank changed")
press("toggle")
eq(mutes.blocked(linked), true)
eq(dirty, 1)
eq(mutes.hint(match, false, ""):find("V  UNMUTE", 1, true) ~= nil, true)
press("next")
eq(mutes.focused(visitor), true, "wrap")
eq(mutes.hint(match, false, ""):find("THIS MATCH", 1, true) ~= nil, true)
press("toggle")
eq(mutes.blocked(visitor), true)
eq(files[a], a .. "\n+" .. c, "only the linked account is saved")
visitor.stateAddress = 201
press("toggle")
eq(dirty, 2, "seat changed before keypress")
eq(mutes.blocked(visitor), false)
mutes.close()
press("toggle")
eq(dirty, 2)
board(visitor, bot, mine, linked)
press("previous")
eq(mutes.focused(linked), true, "previous wraps to last")
mutes.set(match, 0, 4, false)
eq(mutes.blocked(linked), false)
local unavailable = "Choose another connected player."
for _, index in ipairs({4, 8, 7, 13}) do eq(mutes.set(match, index, 4, true), unavailable) end
eq(mutes.set(match, 1, nil, true), unavailable, "unknown primary")
visitor.left = true
eq(mutes.set(match, 1, 4, true), unavailable)
visitor.left, visitor.name, visitor.userId = false, "Blue", c
eq(mutes.set(match, 0, 4, true), "Muted Blue for this match.", "duplicate accounts never saved")
eq(mutes.blocked(linked), true)
eq(mutes.blocked(visitor), false)
local commands = {players = function() return {linked, visitor} end,
    voice = function(i, value) return mutes.set(match, i, 4, value) end}
local function run(text) return Commands.run(commands, {here = false}, text) end
eq(run("/mute Blue")[1]:find("could be", 1, true) ~= nil, true, "exact name collision")
mutes.reset()
eq(mutes.blocked(linked), false, "temporary mute ends on travel")
visitor.name, visitor.userId = "Red", nil
eq(run("/mute blu")[1], "Blocked Blue's voice across games.")
commands.remote = true
eq(#run("/unmute Blue"), 0, "no remote commands")
eq(mutes.blocked(linked), true)
commands.remote = false
eq(run("/unmute Blue")[1], "Unmuted Blue.")
eq(mutes.blocked(linked), false)
eq(run("/mute red")[1], "Muted Red for this match.")
eq(run("/unmute Red")[1], "Unmuted Red.")
eq(run("/mute")[1], "name a player")
eq(#sent, before, "the HUD never sends requests")
-- On a fresh PC a local /unmute must survive the response to an
-- earlier read, even if no local record of that speaker existed.
user = { id = d }
local initial = sync(200)
eq(initial.method, "GET")
eq(hudPrefs.set(c, false), true, "unmute before first read")
eq(files[d], d .. "\n-" .. c)
initial.done(200, {listener_id = d, subjects = {c}})
local late = sync(201)
eq(hudPrefs.blocked(c), false, "late response never reapplies a stale mute")
eq(late.method, "POST")
eq(late.body.blocked, false)
late.done(404, {error = "not_found"})
eq(sync(205), late, "an older Hub does not lose a local change")
eq(files[d], d .. "\n-" .. c, "retry after the Hub is updated")
sync(221).done(200, {blocked = false})
eq(files[d], d .. "\n")
-- Sample only while the board is up, and reject held keys, guest pads,
-- console input, and edges generated by a focus change.
local C = dofile(core .. "Controls.lua")
local pad, keys, slot, route, reads, console = 0, 0, 0, 1, 0, false
function C.route() return route end
function C.console() return console end
local input = C.new(function(r, digital)
    eq(digital, true)
    eq(r, route)
    reads = reads + 1
    return pad, keys, slot
end)
local controls = dofile(hud .. "hud_controls.lua").new(C, nil, input, {})
local function key(k, p, visible)
    pad, keys = p or 0, k or 0
    return controls.voiceKey(reads / 20, match, visible ~= false)
end
eq(key(0, 0, false), nil)
eq(reads, 0)
eq(key(131072), nil)
eq(key(2), "next")
eq(key(2), nil)
eq(key(1), "previous")
eq(key(131072), "toggle")
eq(key(131072), nil)
eq(key(0, 256), "previous")
eq(key(0, 512), "next")
eq(key(0, 32768), "toggle")
eq(key(0, 1), nil, "D-pad reserved for chat/map")
key(0, 0, false)
route = 2
key()
eq(key(0, 32768), nil)
eq(key(0, 256), nil)
eq(key(131072), "toggle")
console = true
eq(key(), nil)
console = false
eq(key(131072), nil)
slot = 1
eq(key(1), nil)
print(("voice preferences and controls: %d checks passed"):format(checks))
