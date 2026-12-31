-- Exercise the real host entry points without a game, network or filesystem.
-- Existing controller/helpers at the title screen must not be enough to host.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local widgets, queued, writes, calls = {}, {}, {}, {}
local worldName = "Frontend"
local function widget(visible, active)
    return { IsValid = function() return true end, IsVisible = function() return visible end,
        IsActivated = function() return active end }
end
local pc = { IsValid = function() return true end,
    GetWorld = function() return { GetFName = function() return { ToString = function() return worldName end } end } end,
    PlayerState = { GetPlayerName = function() return { ToString = function() return "Signed-in hub name" end } end } }
local UI = {
    log = function() end,
    valid = function(o) return type(o) == "table" and o.IsValid and o:IsValid() end,
    playerController = function() return pc end,
    localPlayers = function() return { { PlayerController = pc } } end,
    liveWidget = function(name, predicate)
        local w = widgets[name]
        return w and predicate(w) and w or nil
    end,
}
local setup = widget(true, true)
local helpers = setmetatable({ IsValid = function() return true end,
    GetCampaignSetup = function(_, _, _, out) calls[#calls+1] = "setup"; out.CampaignSetup = setup end,
}, { __index = function(_, key) return function() calls[#calls+1] = key end end })
-- The real game types, with the one write that reaches the disk kept here.
local Modes = dofile("mods/MJOLNIRLobby/Scripts/modes.lua")
Modes.writeChoice = function(_, code, id) writes.match_variant = code .. " " .. id end
local modules = {
    Locale = { english = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english,
        install = function() return dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english() end },
    ui = UI,
    VoiceBlocks = dofile("mods/MJOLNIRCore/Scripts/VoiceBlocks.lua"),
    HudType = dofile("mods/MJOLNIRCore/Scripts/HudType.lua"),
    splitscreen = dofile("mods/MJOLNIRLobby/Scripts/splitscreen.lua"),
    modes = Modes,
    presence = { init = function() end, registerModes = function() end },
    class_lifetime = { new = function() return function() end end },
    ui_polish = { new = function() return {} end },
    player_card = { new = function() return {} end },
    gametype = { new = function() return {} end },
    postgame = { new = function() return {} end },
    games = {
        setPublic = function(on) calls[#calls+1] = "public:" .. tostring(on) end,
        isPublic = function() return false end, status = function() return "" end,
        changed = function() calls[#calls+1] = "changed" end,
        hosting = function(on) calls[#calls+1] = "hosting:" .. tostring(on) end,
        -- The native half's request files, as games.lua hands them over.
        put = function(name, text) writes[name] = text; return "memory" end,
        reply = function() return nil end,
    },
    -- No world index here (MapLive.worlds returns nil: "cannot say").
    maplive = { register = function() calls[#calls+1] = "register"; return true end, release = function() return {} end,
        worlds = function() return nil end },
    settings = { variantLine = function() return "" end, registerModes = function() end },
    net = { on = function() end, clients = function() return {} end, toClients = function() calls[#calls+1] = "starting message" end },
    json = { encode = function() return "{}" end },
    map_progress = dofile("mods/MJOLNIRLobby/Scripts/map_progress.lua"),
    -- Armed at module load; its own test is test_title_skip.lua.
    title = { start = function(env) calls[#calls+1] = "title:" .. tostring(env.settingsPath) end },
}
-- share.lua's own list of what it needs, and what main.lua hands it.
local shareNeeds = dofile("mods/MJOLNIRLobby/Scripts/share.lua").DEPS
local shareDeps
modules.share = { new = function(deps) shareDeps = deps; return {} end }
local env = setmetatable({
    print = function() end,
    dofile = function(path)
        local name = assert(path:match("([^\\]+)%.lua$"))
        modules[name] = modules[name] or {}
        return modules[name]
    end,
    io = { open = function(path, mode)
        if mode:find("r", 1, true) then return nil end
        writes[path] = ""
        return { write = function(_, ...) for _, v in ipairs({...}) do writes[path] = writes[path] .. tostring(v) end end,
            close = function() end }
    end },
    StaticFindObject = function(path)
        calls[#calls+1] = "lookup"
        return path:find("CampaignMenuHelpers", 1, true) and helpers or setup
    end,
    FindFirstOf = function() return nil end,
    FName = function(s) return s end,
    ExecuteInGameThreadWithDelay = function(_, callback) queued[#queued+1] = callback end,
}, { __index = _G })
modules.campaign_launch = assert(loadfile("mods/MJOLNIRLobby/Scripts/campaign_launch.lua", "t", env))()
assert(loadfile("mods/MJOLNIRLobby/Scripts/main.lua", "t", env))()
eq(#queued, 1, "one deferred initializer")
-- The title screen skip is armed at load, beside its settings file.
eq(calls[1] and calls[1]:match("\\mjolnir%-settings\\MJOLNIRLobby%.json$") ~= nil, true, "title skip armed at load")
-- Every function share.lua calls is one main.lua could see where it made
-- the module: FIND GAMES' own are local to a block, and were nil outside it.
eq(type(shareDeps), "table", "main.lua makes the share module")
for _, name in ipairs(shareNeeds) do
    checks = checks + 1
    assert(shareDeps[name] ~= nil, "main.lua hands share.lua no `" .. name .. "`")
end
for _, name in ipairs({ "lobbyNote", "findNote", "show", "join", "getLobby", "getFind", "setText", "setShown" }) do
    eq(type(shareDeps[name]), "function", "share.lua's " .. name)
end

-- The tile layout omits the description labels. A missing UE4SS member
-- can be a truthy placeholder. A swallowed error still counts as a call.
do
    local callsToInvalid, conversions = 0, 0
    local missing = setmetatable({ IsValid = function() return false end }, {
        __index = function() callsToInvalid = callsToInvalid + 1; error("missing widget") end,
    })
    env.FText = function(value) conversions = conversions + 1; return value end
    shareDeps.setText(nil, "absent")
    shareDeps.setShown(nil, false)
    shareDeps.setText(missing, "description")
    shareDeps.setShown(missing, true)
    eq(callsToInvalid, 0, "never look up a setter on a missing widget")
    eq(conversions, 0, "no text constructed for missing labels")
    local label = { IsValid = function() return true end }
    function label:SetText(value) self.text = value end
    function label:SetVisibility(value) self.visibility = value end
    shareDeps.setText(label, "ready")
    shareDeps.setShown(label, true)
    eq(label.text, "ready", "valid label still updates")
    eq(label.visibility, 0, "valid widget still shows")
    shareDeps.setText(label, nil)
    shareDeps.setShown(label, false)
    eq(label.text, "", "clear valid label")
    eq(label.visibility, 1, "valid widget still hides")
end
local function upvalue(fn, name, replace)
    for i=1,100 do
        local key, value = debug.getupvalue(fn, i)
        if not key then break end
        if key == name then
            if replace ~= nil then debug.setupvalue(fn, i, replace) end
            return value
        end
    end
    error("missing upvalue " .. name)
end
local auto = upvalue(queued[1], "AUTO")
local startGame = upvalue(auto.host, "startGame")
local map, mode = { code = "FRB", title = "Crossline" }, { id = "forge", slot = 5, forge = true }
upvalue(auto.host, "mapByCode", function() return map end)
upvalue(auto.host, "modeById", function() return mode end)
-- Roster construction is independent of startup; the fixture has one player.
local autoState = upvalue(auto.host, "autoState")
upvalue(autoState, "rosterPlayers", function() return {pc} end)
local function state()
    for path, value in pairs(writes) do if path:match("auto_state%.txt$") then return value end end
    return ""
end
local function resetEffects() calls, writes = {}, {} end
local function refused(label)
    resetEffects()
    auto.host({"FRB", "forge", "private"})
    eq(#calls, 0, label .. " has no engine/publication calls")
    eq(state():find("result=error finish the title-screen sign-in", 1, true) ~= nil, true, label .. " actionable error")
    eq(state():find("signed_in=0", 1, true) ~= nil, true, label .. " not ready")
    for path in pairs(writes) do eq(path:match("auto_state%.txt$") ~= nil, true, label .. " only writes response") end
    resetEffects()
    local ok, why = startGame(map, mode)
    eq(ok, false, label .. " also blocks direct/menu start")
    eq(why:find("main menu", 1, true) ~= nil, true)
    eq(#calls, 0)
    eq(next(writes), nil)
end

widgets.WBP_TitleMenu_C = widget(true, true)
refused("fresh title")
-- Identity/player-controller existence must not bypass the stock login spinner.
widgets.WBP_TitleMenu_C = widget(false, false)
refused("login pending")
-- A black world reached by an older premature host must not fabricate sign-in.
worldName = "RWC"
refused("degraded world")
worldName = "Frontend"
widgets.WBP_MainMenu_C = widget(true, true)
eq(UI.startupReady(), true, "stock main menu establishes readiness")
resetEffects()
auto.host({"FRB", "forge", "private"})
eq(state():find("result=hosting FRB forge private", 1, true) ~= nil, true, "ready host succeeds")
eq(state():find("signed_in=1", 1, true) ~= nil, true)
local countdowns = 0
for _, call in ipairs(calls) do if call == "StartCountdown" then countdowns = countdowns + 1 end end
eq(countdowns, 1, "one native countdown")
-- FORGE is never public: a host alone leaves its lobby as shipped.
local hosting
for _, call in ipairs(calls) do hosting = call:match("^hosting:(%a+)") or hosting end
eq(hosting, "false", "FORGE start keeps the shipped solo branch")
-- Network starts use the same gate even for private fireteams and replays
-- of the start action. Names may be identical on different controllers.
do
    local Live = upvalue(startGame, "Live")
    local player = { GetPlayerName = function() return {ToString = function() return "Guest" end} end }
    local guests = { {PlayerState = player, key = "a"}, {PlayerState = player, key = "b"} }
    local policy = dofile("mods/MJOLNIRLobby/Scripts/outdated.lua")
    modules.net.controllerKey = function(p) return p.key end
    modules.net.clients = function() return guests end
    modules.outdated.peerStatus, modules.outdated.rejection = policy.peerStatus, policy.rejection
    modules.outdated.mpBlock = function() return "single-player only" end
    modules.outdated.verdict = function() return "mods:1" end
    eq(Live.startBlock(), "single-player only", "a private host with solo mods cannot start with peers")
    local _, removed = Live.checkMembers({{pc=guests[1], name="Guest"}}, os.time())
    eq(#removed, 1, "a Steam invite cannot keep a guest in a modded host's lobby")
    modules.outdated.mpBlock = function() return nil end
    modules.outdated.verdict = function() return "clean:1" end
    Live.memberMods.a = {verdict = "clean:1", at = os.time()}
    resetEffects()
    eq(startGame(map, {id="slayer", slot=0}), false, "waiting for second guest prevents countdown")
    eq(#calls, 0, "no side effects on a blocked start")
    Live.memberMods.b = {verdict = "mods:1", at = os.time()}
    local waiting, kicked = Live.checkMembers({{pc=guests[1], name="Guest"}, {pc=guests[2], name="Guest"}}, os.time())
    assert(waiting)
    eq(#kicked, 1)
    eq(kicked[1].player.pc, guests[2], "only the player with extra mods is sent back")
    Live.memberMods.b = {verdict = "clean:1", at = os.time()}
    eq(Live.startBlock(), nil, "both players approved")
    Live.checkMembers({}, os.time())
    eq(Live.memberMods.a, nil, "forget a player who left")
    modules.net.clients = function() return {} end
    modules.outdated.mpBlock = function() return "single-player only" end
    eq(Live.startBlock(), nil, "local play needs no approval")
    modules.games.isPublic = function() return true end
    eq(Live.startBlock(), "single-player only", "public start rechecks the host")
    modules.games.isPublic = function() return false end
end
-- Our lobby overlays and post-game voting may hide/destroy the stock menu.
widgets.WBP_MainMenu_C = nil
eq(UI.startupReady(), true, "lobby overlay retains readiness")
worldName = "FRB"
resetEffects()
eq(startGame(map, mode), true, "post-game start remains supported")
-- Logout/title reactivation wins even if an old main-menu widget remains.
worldName = "Frontend"
widgets.WBP_MainMenu_C = widget(true, true)
widgets.WBP_TitleMenu_C = widget(true, true)
refused("returned title")
widgets.WBP_MainMenu_C = nil
widgets.WBP_TitleMenu_C = widget(false, false)
refused("second login pending")

-- CU5: BPFL_GameModeMenuHelpers populates BP_CampaignSetup fields and runs its own StartCountdown.
local cu5DA = widget(true, true)
local gmSetup = {
    IsValid = function() return true end,
    ScenarioRow = { ScenarioName = "" },
    GetCampaignDataAssetForMode = function(_, out) out.CampaignDataAsset = cu5DA end,
    CanLoadLevel = function(_, out) out.CanLoad = true end,
}
local gmHelpers = {
    IsValid = function() return true end,
    SetCampaignMode = function(_, _, _, _, out)
        calls[#calls + 1] = "gm:SetCampaignMode"
        out.CampaignSetup = gmSetup
    end,
    StartCountdown = function()
        calls[#calls + 1] = "gm:StartCountdown"
    end,
}
local origFind = env.StaticFindObject
env.StaticFindObject = function(path)
    if path == UI.GM_HELPERS then return gmHelpers end
    return origFind(path)
end
widgets.WBP_MainMenu_C = widget(true, true)
widgets.WBP_TitleMenu_C = nil
worldName = "Frontend"
eq(UI.startupReady(), true, "CU5 main menu ready")
resetEffects()
eq(startGame({ code = "BGL", title = "Blood Gulch" }, { id = "slayer", slot = 2, teams = false }), true, "CU5 startGame succeeds")
eq(gmSetup.ScenarioRow.ScenarioName, "BGL", "CU5 ScenarioRow.ScenarioName set")
eq(gmSetup.Difficulty, 1, "CU5 Difficulty set")
eq(gmSetup.InsertionPoint, 2, "CU5 InsertionPoint set")
eq(gmSetup.IsLASO, false, "CU5 IsLASO cleared")
eq(gmSetup.ScoringEnabled, false, "CU5 ScoringEnabled cleared")
eq(gmSetup.CampaignDataAsset, cu5DA, "CU5 CampaignDataAsset set")
local gmCountdowns = 0
for _, call in ipairs(calls) do if call == "gm:StartCountdown" then gmCountdowns = gmCountdowns + 1 end end
eq(gmCountdowns, 1, "CU5 uses BPFL_GameModeMenuHelpers:StartCountdown")
env.StaticFindObject = origFind

-- HOST MENU's END GAME, over the pause menu of a match: its own screen closes,
-- the pause menu goes too (pause_tools.lua), and only then the match ends.
-- Behind that menu nobody would see how it ended.
worldName = "BGL"
local did, screen = {}, nil
modules.net.isHost = function() return true end
UI.push = function(made) screen = made return made end
UI.pop = function(gone) did[#did + 1] = gone == screen and "closed" or "another screen" end
local openHostMenu = upvalue(queued[1], "openHostMenu")
local function endGame()
    did = {}
    openHostMenu()
    for _, button in ipairs(screen.buttons) do
        if button.label == "END GAME" then
            upvalue(button.onClick, "native_", function(name) did[#did + 1] = name return true end)
            button.onClick()
            return table.concat(did, ", ")
        end
    end
end
eq(endGame(), "closed, mjolnir_sim_end_game", "without the pause menu's tools")
UI.pauseTools = { resume = function(what) did[#did + 1] = "resume for " .. what end }
eq(endGame(), "closed, resume for END GAME, mjolnir_sim_end_game")
-- A refused mid-match listing must keep the host menu and its explanation.
did = {}
upvalue(openHostMenu, "Game").mode = { id = "slayer" }
local reason
UI.describe = function(rec, text) if rec == screen then reason = text end end
modules.games.setPublic = function() return false, "restart required" end
openHostMenu()
for _, button in ipairs(screen.buttons) do
    if button.label == "MAKE PUBLIC" then button.onClick() end
end
eq(reason, "restart required", "the host sees why the match stayed private")
eq(#did, 0, "the host menu remains open")

print("Lobby startup readiness: " .. checks .. " checks passed")
