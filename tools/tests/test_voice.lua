-- Fireteam HUD and Lua/native contract. No online session, microphone or UE4SS.
-- lua5.4 tools/tests/test_voice.lua
local Voice = dofile("mods/MJOLNIRHud/Scripts/voice.lua")
local View = dofile("mods/MJOLNIRHud/Scripts/voice_view.lua")
local display = dofile("mods/MJOLNIRHud/Scripts/player_text.lua").display
local checks = 0
local function eq(got, want, why)
    checks = checks + 1
    assert(got == want, why .. " got " .. tostring(got) .. ", want " .. tostring(want))
end

local scale, step = View.layout(4, 1920, 1080, false, false)
eq(scale, 1, "normal speaker scale")
eq(step, 42, "normal portrait spacing")
eq(View.layout(12, 1920, 1080, false, false), 1, "use the gap before shrinking names")
for _, size in ipairs({ {1280, 720}, {1920, 1080}, {3440, 1440}, {1024, 768} }) do
    local w, h = size[1], size[2]
    for n = 1, 16 do
        scale, step = View.layout(n, w, h, false, false)
        eq(step >= 38 and step <= 42, true, "portrait spacing")
        eq(h * .31 + n * step * scale <= .74 * h + .001, true, "stay above the sidearm")
        scale, step = View.layout(n, w, h, false, true)
        eq(scale * 372 <= .157 * w + .001, true, "keep the deaths column visible")
        local s, gap, columns = View.layout(n, w, h, true, false)
        eq(columns, n > 5 and 2 or 1, "compact menu groups")
        eq(math.ceil(n / columns) * gap * s <= .18 * h + .001, true, "stay above vote and lobby panels")
        eq((372 + 390 * (columns - 1)) * s <= .33 * w + .001, true, "stay clear of the fireteam and heading")
    end
end

local function ps(index, name, id, a, b)
    return {
        IsValid = function() return true end,
        GetAddress = function() return 100 + index end,
        GetPlayerName = function() return { ToString = function() return name end } end,
        bHasPlayFabEntityId = id ~= nil,
        PlayFabEntityId = { ToString = function() return id end },
        BlamNetworkPlayerStateComponent = { BlamNetworkInChannelEndpointId = a, BlamNetworkOutOfBandEndpointId = b },
    }
end
local a = ps(5, "Guest", "B0", 37, 38)
local b = ps(0, "Host", "a0", 1, 2)
eq(Voice.binding(a, 5), "500250026B0;", "local wire")
eq(Voice.binding(ps(15, "N", nil, 69, 70), 15), "F00450046;", "endpoints only")
eq(Voice.binding(ps(0, "N", "A;1", -1, 65535), 0), "000000000;", "reject delimiters and sentinel")
eq(Voice.binding(ps(0, "N", string.rep("a", 65), 1.5, 0/0), 0), "000000000;", "range validation")
eq(Voice.binding({}, 7), "700000000;", "no replicated data")
eq(Voice.binding({ PlayFabEntityId = "abc" }, 1), "100000000abc;", "plain string")
eq(Voice.binding({ bHasPlayFabEntityId = false, PlayFabEntityId = "abc" }, 1), "100000000;", "unconfirmed id")

local match = { startedAt = 1, mode = { teams = true }, players = {} }
eq(Voice.mode(nil, false), 0, "outside MJOLNIR")
eq(Voice.mode(nil, true), 4, "fireteam menu")
eq(Voice.mode(match, false), 1, "DLL handles waiting and late joins")
eq(Voice.mode(match, true), 1, "personal menus keep team rules")
match.mode.teams = false
eq(Voice.mode(match, false), 2, "free-for-all")
match.over = {}
eq(Voice.mode(match, false), 3, "postgame")
match.over, match.mode.teams, match.mode.family = nil, true, "warfare"
match.warfare = { snapshot = { phase = 0 } }
eq(Voice.mode(match, false), 3, "Warfare warmup")
match.warfare.snapshot.phase = 1
eq(Voice.mode(match, false), 1, "Warfare live")
match.warfare.snapshot.phase = 3
eq(Voice.mode(match, false), 3, "Warfare final")
match.mode.family = "forge"
eq(Voice.mode(match, false), 3, "cooperative editing")
match.mode.family, match.voiceStarted = "slayer", nil

local players = {
    [0] = { name = "Host", display = "Same", userId = "aa" },
    [1] = { name = "Bot", bot = true },
    [2] = { name = "Quiet", userId = "cc" },
    [3] = { name = "Leaving", left = true },
    [4] = { name = "Loading", arriving = true },
    [5] = { name = "Guest", display = "S𝒂me", userId = "bb" },
    [6] = { name = "Line\nBreak" },
    [15] = { name = "Last" },
}
local pc = { PlayerState = a }
local calls, photo, ready = 0, {}, false
local function portrait(id, owner)
    calls = calls + 1
    assert(owner == pc)
    if id == "bb" then error("not available") end
    assert(id == "aa")
    return ready and photo or nil
end
local rows = Voice.rows(players, 32, 0x801a, 1, 64, display, portrait, pc)
eq(#rows, 4, "only active humans")
eq(rows[1].name, "Same  #1", "first of two rendered duplicates")
eq(rows[1].channel, "nearby", "enemy")
eq(rows[2].name, "Same  #6", "local duplicate")
eq(rows[2].channel, "self", "own voice")
eq(rows[3].name, "Line Break", "line control")
eq(rows[3].channel, "all", "shared channel")
eq(rows[4].name, "Last", "seat 15")
eq(rows[4].channel, "team", "teammate")
eq(calls, 2, "only visible speakers with an account request pictures")
eq(rows[1].avatar, nil, "picture still arriving")
eq(rows[2].avatar, nil, "failed read keeps name")
eq(Voice.rows(players, 0, 1, 0, 0, display)[1].name, "Same  #1", "a silent namesake still disambiguates")
eq(View.shorten("Finch", 7), "Finch", "ordinary names unchanged")
eq(View.shorten("ÁéêøNameInFull  #16", 7), "Áéêø…#16", "retain whole UTF-8 characters and seat")
eq(View.shorten("青空神話の旅人  #1", 6), "青空神…#1", "wide characters and seat")

local time, called, drawn, hidden, resets, logs = 12, {}, {}, 0, 0, {}
local bits = {32, 0, 1, 0}
local function native(mode, wire, dead, playing, muted)
    called[#called + 1] = { mode, wire, dead, playing, muted }
    return bits[1], bits[2], bits[3], bits[4]
end
local view = {
    reset = function() resets = resets + 1 end,
    draw = function(owner, who, menu, board) drawn[#drawn + 1] = { owner, who, menu, board } end,
    settle = function() end,
    hide = function() hidden = hidden + 1 end,
}
local function account(name) if name == "Host" then return { name = "Captain", id = "aa" } end end
local deps = {
    now = function() return time end, view = view, avatar = portrait,
    hub = account, display = display, log = function(line) logs[#logs + 1] = line end,
    loadlib = function(_, export)
        if export == "mjolnir_voice" then return native end
        if export == "mjolnir_voice_status" then return function() return 1, 1, 1, 1, 1, 0, 0, 1, false end end
    end,
}
local hud = Voice.new(deps)
match.players = players
hud.bind({ [0] = b, [5] = a, [7] = false })
hud.tick(pc, match, false, false)
eq(called[1][1], 1, "team policy")
eq(called[1][2], "000010002a0;500250026B0;", "seat order, no name or ambiguous state")
eq(called[1][3], 0, "no deaths")
eq(called[1][4], false, "pre-spawn")
eq(called[1][5], 0, "no blocked speakers")
eq(#drawn, 1, "first active draw")
eq(drawn[1][2][1].avatar, nil, "portrait pending")
hud.tick(pc, match, false, false)
eq(#drawn, 1, "unchanged speakers reuse widgets")
eq(called[2][2], nil, "no roster serialization on ordinary polls")
eq(hud.labels(players)[5], drawn[1][2][2].name, "same seat suffix on board and speaker")
eq(hud.labels(players)[1], nil, "bots excluded from spoken labels")
hud.tick(pc, match, false, false, true)
eq(drawn[2][4], true, "shift continuing speakers beside board")
hud.tick(pc, match, false, false, true)
eq(#drawn, 2, "unchanged placement reuses rows")
hud.tick(pc, match, false, false, false)
eq(drawn[3][4], false, "return speakers to the HUD")
match.voiceStarted = true
time, ready = 13, true
hud.bind({ [5] = a, [0] = b })
hud.tick(pc, match, false, false)
eq(drawn[#drawn][2][1].avatar, photo, "late avatar added to a continuing speaker")
eq(drawn[#drawn][2][2].avatar, nil, "another speaker has no avatar")
eq(called[#called][4], true, "spawn reached native")
eq(hud.command(""):find("1/1 remote", 1, true) ~= nil, true, "aggregate diagnostics")
eq(hud.command(""):find("Guest", 1, true), nil, "diagnostics omit names")
eq(hud.command(""):find("B0", 1, true), nil, "diagnostics omit ids")
players[5].dead = true
hud.changed()
hud.tick(pc, match, false, true)
eq(called[#called][3], 32, "hidden HUD still updates voice")
eq(hidden, 1, "hidden HUD hides speakers")
players[5].dead, players[0].left = false, true
hud.changed()
hud.tick(pc, match, false, false)
eq(called[#called][2], "500250026B0;", "remove a departed speaker")
eq(#drawn[#drawn][2], 1, "departed name suppressed immediately")
time = 16
hud.tick(pc, match, false, false)
eq(called[#called][2], nil, "only the DLL expires stale bindings")
bits = {0, 0, 0, 0}
hud.tick(pc, match, false, false)
eq(hidden, 2, "silent")
hud.command("preview")
hud.tick(pc, match, false, false)
eq(#drawn[#drawn][2], 4, "silent preview")
eq(called[#called][1], 1, "preview cannot change routing")
time = 26
hud.tick(pc, match, false, false)
eq(hidden, 3, "preview expires")
hud.tick(pc, nil, false, false)
eq(called[#called][1], 0, "outside the mod, release mix")
eq(resets, 1, "tear down UI")

-- The frontend has no simulation. Its speaker masks are merged in C.
local function each(_, f)
    f(1, { get = function() return a end })
    f(2, { get = function() return b end })
end
pc.GetWorld = function() return { GameState = { PlayerArray = { ForEach = each } } } end
time, bits = 28, {1, 0, 0, 2}
hud.tick(pc, nil, true, false)
eq(called[#called][1], 4, "menu uses a shared mix with menu rows")
eq(drawn[#drawn][3], true, "menu placement")
rows = drawn[#drawn][2]
eq(#rows, 2, "talking from the native menu")
eq(rows[1].channel, "self", "own controller")
eq(rows[2].name, "Captain", "roster identity")
eq(rows[2].channel, "all", "all chat")
eq(rows[2].avatar, photo, "menu picture")
bits[4] = 0
hud.tick(pc, nil, true, false)
eq(#drawn[#drawn][2], 1, "honor menu mute")
bits[1] = 0
hud.tick(pc, nil, true, false)
eq(hidden, 4, "no menu speakers")
hud.tick(pc, nil, true, false)
eq(hidden, 4, "do not repeat hide")
hud.reset()
eq(#logs, 0, "no errors")
-- Current DLLs accept one frontend binding batch per second and perform
-- the view model lookups in native code for all subsequent polls.
do
    local batches, polls, blocked = {}, 0, true
    local load = deps.loadlib
    deps.loadlib = function(dll, export)
        if export == "mjolnir_voice_menu" then
            return function(...) batches[#batches + 1] = { ... }; return true end
        end
        return load(dll, export)
    end
    deps.mutes = {
        refresh = function() end, reset = function() end,
        blocked = function(p) return blocked and p.name == "Host" end,
    }
    FindAllOf = function() polls = polls + 1; return {} end
    hud = Voice.new(deps)
    hud.tick(pc, nil, true, false)
    for i, value in ipairs({1, 2, 105, 100}) do
        eq(batches[1][i], value, "menu batch by PlayerState")
    end
    eq(called[#called][5], 2, "blocked menu speaker")
    hud.tick(pc, nil, true, false)
    eq(#batches, 1, "reuse bound rows")
    eq(polls, 0, "no global actor scan")
    blocked, time = false, time + 1
    hud.tick(pc, nil, true, false)
    eq(batches[2][2], 0, "menu unmute")
    time = time + 1
    hud.tick({}, nil, true, false)
    eq(#batches[3], 2, "clear stale menu row bindings if the world retires")
    eq(batches[3][1], 0, "no departed local speaker")
    players[0].left, blocked = false, true
    hud.bind({ [0] = b, [5] = a })
    hud.tick(pc, match, false, false)
    eq(called[#called][5], 1, "seat changed on travel")
    hud.reset("loading")
    eq(called[#called][1], 1, "missing world keeps the live restriction")
    eq(called[#called][2], "", "no stale seats survive world travel")
    hud.reset("waiting")
    eq(called[#called][1], 3, "a shared wait retains native blocks")
    hud.bind({ [0] = b, [5] = a })
    blocked = false
    hud.changed()
    hud.tick(pc, match, false, false)
    eq(called[#called][5], 0, "immediate unblock")
    eq(#logs, 0, "no binding failures")
    hud.reset()
    deps.mutes = nil
end
deps.loadlib = nil
hud = Voice.new(deps)
hud.tick(pc, match, false, false)
eq(#logs, 0, "old DLL is safe")
eq(hud.command(""):find("stock fireteam", 1, true) ~= nil, true, "report unavailable Party bridge")
print(("fireteam HUD: %d checks passed"):format(checks))
