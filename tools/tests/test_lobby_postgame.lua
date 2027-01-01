-- MJOLNIR Lobby after a match and at a start, through main.lua's own code
-- with no game: three problems from the 2026-11-07 two-PC run.
--   1. The host's Quit (LeaveGame) opened the post-game vote, and with nobody
--      voting it started another match. A quit now opens the lobby; a real
--      end still votes and starts the winner.
--   2. A map in a maps.json whose world is in no container was voted for and
--      stranded the fireteam. It is no longer listed or voted on, its start
--      fails with a reason, and a vote whose game cannot start takes
--      everyone back to the lobby.
--   3. A joiner without the host's map left with only CONNECTION LOST. It is
--      now told which map, that it lacks it, and offered the download.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function has(text, part, label)
    checks = checks + 1
    assert(type(text) == "string" and text:find(part, 1, true), (label or "text") .. ": no '" .. part .. "' in " .. tostring(text))
end

-------------------------------------------------------------------------------
-- A game that is not there
-------------------------------------------------------------------------------

local worldName = "Frontend"
local worldAddress = 1         -- the world's identity; a fireteam leave loads a fresh frontend
local host = true
local worlds = nil            -- MapLive.worlds' answers by code; nil: cannot say
local staleWorld = nil        -- a code whose world is only found missing when asked afresh
local otherRelease = {}       -- code -> true: this PC has another release than the host's
local results = nil           -- MJOLNIRHud's last_match.txt
local logs, sent, hooks, handlers, queued, pushed, calls = {}, {}, {}, {}, {}, {}, {}
local left = 0                -- fireteam leaves

local MAPS = '[{"code":"BGL","title":"Blood Gulch","modes":["slayer","koth"]},'
    .. '{"code":"PRS","title":"Prisoner","modes":["slayer","koth"]},'
    .. '{"code":"DCN","title":"Danger Canyon","modes":["slayer"]}]'
-- A leftover of `mjolnir level bake --install-test`: listed, never mounted.
local DEV_MAPS = '[{"code":"ZZT","title":"Ivory Tower","modes":["slayer"]}]'

local function anything(name)
    return setmetatable({}, { __index = function(_, k)
        if k == "IsValid" then return function() return true end end
        if k == "GetCampaignSetup" then
            return function(_, _, _, out) calls[#calls + 1] = k; out.CampaignSetup = anything("setup") end
        end
        return function() calls[#calls + 1] = k; return anything(k) end
    end })
end
local function permissive()
    return setmetatable({}, { __index = function(t, k)
        local f = function() end
        rawset(t, k, f)
        return f
    end })
end

local netDriver = nil           -- the world's net driver; nil: none to reach
local gameState = { IsValid = function() return true end }
local mainMenu = { IsValid = function() return true end, IsVisible = function() return true end,
    IsActivated = function() return true end }
local pc = {
    IsValid = function() return true end,
    GetWorld = function()
        return {
            IsValid = function() return true end,
            GameState = gameState,
            GetFName = function() return { ToString = function() return worldName end } end,
            AuthorityGameMode = { IsValid = function() return host end },
            GetAddress = function() return worldAddress end,
            NetDriver = netDriver,
        }
    end,
    PlayerState = {
        IsValid = function() return true end,
        GetAddress = function() return 100 end,
        GetPlayerName = function() return { ToString = function() return "devnull" end } end,
    },
}
pc.PlayerState.GetWorld = pc.GetWorld
local UI = permissive()
UI.log = function(m) logs[#logs + 1] = m end
UI.valid = function(o) return type(o) == "table" and o.IsValid ~= nil and o:IsValid() end
UI.addressOf = function(o) return o and o.GetAddress and o:GetAddress() end
UI.playerController = function() return pc end
UI.liveWidget = function(name, alive)
    if name == "WBP_MainMenu_C" and alive(mainMenu) then return mainMenu end
    return nil
end
UI.push = function(spec)
    pushed[#pushed + 1] = spec
    return { screen = anything("screen"), spec = spec, buttons = {} }
end

local MapLive = permissive()
MapLive.worlds = function(codes, fresh)
    if not worlds then return nil end
    local out = {}
    for _, code in ipairs(codes) do
        out[code] = worlds[code]
        if fresh and code == staleWorld then out[code] = false end
    end
    return out
end
MapLive.register = function() return true end
MapLive.differs = function(code, release) return release ~= nil and otherRelease[code] == true end
MapLive.place = function() return 3 end

local Net = permissive()
Net.on = function(verb, fn) handlers[verb] = fn end
Net.isHost = function() return host end
Net.toClients = function(verb, ...) sent[#sent + 1] = { verb, ... } end
Net.toClient = function(_, verb, ...) sent[#sent + 1] = { verb, ... }; return true end
Net.clients = function() return {} end   -- no client connected

local selected = "en"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return selected end)
local modEnv = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
modEnv._G = modEnv
local function mod(name)
    return assert(loadfile("mods/MJOLNIRLobby/Scripts/" .. name .. ".lua", "t", modEnv))()
end
local Modes = mod("modes")
Modes.writeChoice = function() end
local Games = permissive()
Games.isPublic = function() return false end
Games.status = function() return "" end
local modules = {
    Locale = { english = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english,
        install = function() return locale end },
    postgame = mod("postgame"),
    ui = UI, net = Net, maplive = MapLive, modes = Modes, games = Games,
    splitscreen = dofile("mods/MJOLNIRLobby/Scripts/splitscreen.lua"),
    split_menu = function() return permissive() end,
    json = dofile("mods/MJOLNIRLobby/Scripts/json.lua"),
    player_text = dofile("mods/MJOLNIRLobby/Scripts/player_text.lua"),
    settings = setmetatable({ variantLine = function() return "" end }, getmetatable(permissive())),
    class_lifetime = { new = function() return function(_, cls) return cls end end },
    gametype = { new = function() return permissive() end },
    team_picker = dofile("mods/MJOLNIRLobby/Scripts/team_picker.lua"),
    map_progress = mod("map_progress"),
}

local function contents(path)
    if path:find("MJOLNIRMaps\\maps.json", 1, true) then return MAPS end
    if path:find("MJOLNIRLevelLoader\\maps.json", 1, true) then return DEV_MAPS end
    if path:find("\\variants\\", 1, true) then return "" end
    if path:find("MJOLNIRHud\\last_match.txt", 1, true) then return results end
    return nil
end
local viewModel = {
    IsValid = function() return true end,
    PlayerState = pc.PlayerState,
    CanLeaveFireteam = function() return true end,
    -- The game's own leave loads the frontend again, a new world.
    LeaveFireteam = function() left = left + 1 worldAddress = worldAddress + 1 end,
}
local playerModels = { viewModel }
local env = setmetatable({
    print = function() end,
    dofile = function(path)
        local name = assert(path:match("([^\\]+)%.lua$"))
        modules[name] = modules[name] or permissive()
        return modules[name]
    end,
    io = { open = function(path, mode)
        if mode:find("r", 1, true) then
            local text = contents(path)
            if not text then return nil end
            return { read = function() return text end, close = function() end }
        end
        return { write = function() end, close = function() end }
    end },
    package = { loadlib = function() return nil end },
    RegisterHook = function(name, fn) hooks[name] = fn end,
    RegisterConsoleCommandHandler = function() end,
    NotifyOnNewObject = function() end,
    ExecuteInGameThread = function(fn) fn() end,
    ExecuteInGameThreadWithDelay = function(_, fn) queued[#queued + 1] = fn end,
    StaticFindObject = function(path) return anything(path) end,
    FindFirstOf = function() return nil end,
    FindAllOf = function(class) return class == "MeteoritePlayerViewModel" and playerModels or {} end,
    FName = function(s) return s end,
    FText = function(s) return s end,
}, { __index = _G })
env._G = env -- the mod reads ModRef through rawget(_G, ...)
modules.campaign_launch = assert(loadfile("mods/MJOLNIRLobby/Scripts/campaign_launch.lua", "t", env))()
assert(loadfile("mods/MJOLNIRLobby/Scripts/main.lua", "t", env))()
local initialize = assert(queued[1], "the deferred initializer")
queued = {}
initialize()
queued = {}   -- the polls it starts; the test calls their bodies itself

local function upvalue(fn, name)
    for i = 1, 200 do
        local key, value = debug.getupvalue(fn, i)
        if not key then break end
        if key == name then return value, i end
    end
    error("missing upvalue " .. name)
end
local function setUpvalue(fn, name, value)
    local _, i = upvalue(fn, name)
    debug.setupvalue(fn, i, value)
end
local function runQueued()
    for _ = 1, 20 do
        local q = queued
        queued = {}
        if #q == 0 then return end
        for _, fn in ipairs(q) do fn() end
    end
end
local function logged(part)
    for _, m in ipairs(logs) do if m:find(part, 1, true) then return true end end
    return false
end
local function countdowns()
    local n = 0
    for _, c in ipairs(calls) do if c == "StartCountdown" then n = n + 1 end end
    return n
end

local hostPostGame = upvalue(upvalue(initialize, "watchMainMenu"), "hostPostGame")
local postTick = upvalue(upvalue(initialize, "watchPostGame"), "postTick")
local Live = upvalue(hostPostGame, "Live")
local voteOptions = upvalue(hostPostGame, "voteOptions")
local installedMaps = upvalue(voteOptions, "installedMaps")
local startGame = upvalue(upvalue(initialize, "AUTO").host, "startGame")
local function post() return (upvalue(postTick, "Post")) end

-- The screens are the game's: an opened lobby or post-game screen is a
-- stand-in that records what the lobby says on it.
local lobbyStatus, lobbies, postScreens = nil, 0, 0
local fakeLobby = { IsValid = function() return true end, IsActivated = function() return true end,
    Status = { IsValid = function() return true end, SetText = function(_, t) lobbyStatus = t end } }
setUpvalue(hostPostGame, "openLobby", function()
    lobbies = lobbies + 1
    setUpvalue(postTick, "Lobby", fakeLobby)
end)
setUpvalue(hostPostGame, "openPostGame", function()
    postScreens = postScreens + 1
    local p = post()
    p.screen = { IsValid = function() return true end, IsActivated = function() return true end }
    return p.screen
end)
local drawPostGame = upvalue(postTick, "drawPostGame")
setUpvalue(postTick, "drawPostGame", function() end)

-- The pause menu's SAVE AND EXIT ends in EndCampaign (traced in game); a
-- LeaveGame from script is the same leave.
local QUIT_HOOK = "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:EndCampaign"
local LEAVE_HOOK = "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:LeaveGame"
eq(type(hooks[QUIT_HOOK]), "function", "SAVE AND EXIT (EndCampaign) is hooked")
eq(type(hooks[LEAVE_HOOK]), "function", "LeaveGame is hooked")
local resultsAt = os.time() - 20   -- later fixtures advance by one second per match
local function standings(code, variant, endedAt, matchId)
    results = table.concat({ "match", code, variant, "Blood Gulch", "Slayer", "devnull", tostring(endedAt), matchId or "-" }, "\t")
        .. "\nplayer\tdevnull\t3\t3\t0\t-\t1\n"
end
local function reset()
    setUpvalue(postTick, "Post", nil)
    setUpvalue(postTick, "Lobby", nil)
    calls, sent, pushed, queued = {}, {}, {}, {}
    lobbies, postScreens, lobbyStatus = 0, 0, nil
end

-------------------------------------------------------------------------------
-- 0. The standings carry medals: read, and summed up under the winner
-------------------------------------------------------------------------------

local readResults = upvalue(hostPostGame, "readResults")
local Report = upvalue(postTick, "Report")
-- CU5's host and client menu check for new results before the normal lobby
-- poll. Drive the real hook callbacks, including the asynchronous path.
do
    local frontend = "/Game/Levels/UI/Frontend/BP_FrontendHUD.BP_FrontendHUD_C:"
    local layout = assert(hooks[frontend .. "InitializeDefaultLayout"])
    local menu = assert(hooks[frontend .. "CreateBackgroundWidget"])
    local push = assert(hooks[frontend .. "CreateGameResultsWidget"])
    local hostMenu = assert(hooks["/Game/UI/Frontend/MainMenu/Widgets/WBP_MainMenu.WBP_MainMenu_C:BP_OnActivated"])
    local clientMenu = assert(hooks["/Game/UI/Frontend/ClientLobby/WBP_ClientLobby.WBP_ClientLobby_C:BP_OnActivated"])
    local base = { opacity = 0.85, IsValid = function() return true end,
        GetOwningPlayer = function() return pc end,
        GetRenderOpacity = function(self) return self.opacity end,
        SetRenderOpacity = function(self, value) self.opacity = value end }
    local baseCtx = { get = function() return base end }
    local activation = "/Game/UI/Frontend/PGCR/Widgets/Summary/WBP_PGCR_Summary_Screen.WBP_PGCR_Summary_Screen_C:BP_OnActivated"
    local ctx = { get = function() return pc end }
    local marker, cleared, closed = "", 0, 0
    local originalFind, originalWidget = env.StaticFindObject, UI.liveWidget
    local sub = { IsValid = function() return true end, NewGameResultsAvailable = true,
        GameResults = { bPgcrAvailable = true },
        ClearNewGameResults = function(self) cleared = cleared + 1; self.NewGameResultsAvailable = false end }
    env.ModRef = {
        GetSharedVariable = function(_, key) if key == "MJOLNIR.postgame" then return marker end end,
        SetSharedVariable = function(_, key, value) if key == "MJOLNIR.postgame" then marker = value end end,
    }
    env.StaticFindObject = function(path)
        if path == "/Script/Engine.Default__SubsystemBlueprintLibrary" then
            return { IsValid = function() return true end,
                GetGameInstanceSubsystem = function(_, context) if context == pc then return sub end end }
        end
        return originalFind(path)
    end
    UI.worldAddress = function() return worldAddress end
    local function mark(endedAt)
        standings("BGL", "slayer", endedAt or os.time() - 5)
        marker = results:match("^[^\n]+")
    end
    mark()
    marker = ""
    Report.prepareReturn()
    hostPostGame()
    eq(postScreens, 0, "a quick restart ignores standings left on disk")
    layout(ctx); menu(ctx)
    eq(cleared, 0, "native match without in-process handoff")
    hostMenu(baseCtx)
    eq(base.opacity, 0.85, "normal launch leaves the menu alone")
    mark(os.time() - 181); layout(ctx)
    mark(os.time() + 60); layout(ctx)
    hostPostGame()
    eq(postScreens, 0, "future standings cannot open a host vote")
    mark(); marker = "some other results"; menu(ctx)
    eq(cleared, 0, "old, future and mismatched reports are not claimed")
    setUpvalue(hostPostGame, "seenResults", nil)
    mark()
    worldName = "Firefight"
    layout(ctx)
    eq(cleared, 0, "never change in-game results")
    worldName = "Frontend"
    layout(ctx); menu(ctx)
    eq(cleared, 1, "host acknowledges before the main menu checks")
    worldAddress = worldAddress + 1
    hostMenu(baseCtx)
    eq(base.opacity, 0.85, "another frontend keeps its menu")
    worldAddress = worldAddress - 1
    hostMenu(baseCtx)
    eq(base.opacity, 0, "hide the one-frame menu before the vote")
    table.remove(queued)()
    eq(base.opacity, 0.85, "restore the original opacity even without a vote")
    hostMenu(baseCtx)
    eq(base.opacity, 0.85, "subsequent menu visits stay visible")
    eq(marker, "", "one frontend consumes the handoff")
    eq(sub.GameResults.bPgcrAvailable, true, "previous report remains available")
    sub.NewGameResultsAvailable = true
    menu(ctx)
    eq(cleared, 1, "later stock result left alone")
    host = false
    mark()
    eq(Report.forVote(nil).header, marker, "an older vote can arrive before the guest menu")
    -- During seamless travel the client's poll may already be in
    -- Frontend while its HUD is still building the initial menu.
    hostPostGame()
    menu(ctx)
    eq(cleared, 2, "client acknowledges before the client lobby checks")
    clientMenu(baseCtx)
    eq(base.opacity, 0, "also hide the guest's brief client lobby")
    base.opacity = 1
    table.remove(queued)()
    eq(base.opacity, 1, "do not override a newer opacity")
    eq(postScreens, 0, "the guest still waits for the host")
    eq(Report.forVote("").header, readResults().header, "the HUD handoff also works after the menu consumes it")
    eq(Report.forVote(nil), nil, "another vote cannot reuse the same handoff")
    host = true
    setUpvalue(hostPostGame, "seenResults", nil)
    -- No flag during layout. The later automatic push temporarily covers
    -- the host's vote. Only this frontend's own summary may be popped.
    mark(); layout(ctx)
    hostPostGame()
    eq(postScreens, 1, "the host opens our vote on return")
    local savedStatus, summary, share = Report.readTheaterStatus
    post().screen.ReplayBar = anything("replay")
    post().screen.ReplaySummary = { IsValid = function() return true end, SetText = function(_, text) summary = text end }
    post().screen.ShareReplay = { IsValid = function() return true end, SetVisibility = function(_, v) share = v end }
    local state = { upload_state = "error:open_failed", last_decision = "optional_manual_share", compressed_bytes = 0 }
    Report.readTheaterStatus = function() return state end
    Report.drawReplayBar()
    eq(summary, "Replay file unavailable for this match")
    eq(share, 1, "cannot share an absent replay even with a stale share tier")
    state.upload_state, state.compressed_bytes = "ready_for_optional_share", 2048
    Report.drawReplayBar()
    has(summary, "2 KiB")
    eq(share, 0, "a saved film still offers sharing")
    Report.readTheaterStatus = savedStatus
    local vote = post().vote
    local widgetWorld = worldAddress - 1
    local native = { IsValid = function() return true end, IsActivated = function() return true end,
        GetOwningPlayer = function() return { GetWorld = function() return {
            GetAddress = function() return widgetWorld end } end } end,
        DeactivateWidget = function() closed = closed + 1 end }
    UI.liveWidget = function(name, predicate)
        if name == "WBP_PGCR_Summary_Screen_C" and predicate(native) then return native end
        return originalWidget(name, predicate)
    end
    push(ctx)
    local activate = assert(hooks[activation])
    local widgetCtx = { get = function() return native end }
    activate(widgetCtx)
    eq(closed, 0, "ignore a previous world's widget")
    post().screen.IsActivated = function() return false end
    postTick()
    eq(post().vote, vote, "a streaming stock overlay does not cancel voting")
    widgetWorld = worldAddress
    UI.worldAddress = function() return nil end
    activate(widgetCtx)
    eq(closed, 0, "wait for the frontend controller to resolve")
    UI.worldAddress = function() return worldAddress end
    activate(widgetCtx)
    eq(closed, 1, "dismiss the automatic report on activation")
    postTick()
    eq(post().vote, vote, "keep the vote while CommonUI is restoring it")
    post().screen.IsActivated = function() return true end
    postTick()
    eq(post().vote, vote, "the restored vote continues")
    activate(widgetCtx); menu(ctx)
    eq(closed, 1, "manual report stays open")
    eq(cleared, 2, "late arrival did not clear another result")
    worldAddress = worldAddress + 1
    eq(Report.forVote(nil), nil, "another frontend cannot show a previous lobby's results")
    standings("BGL", "slayer", resultsAt, string.rep("a", 32))
    marker = results:match("^[^\n]+")
    eq(Report.forVote(string.rep("b", 32)), nil, "an ID mismatch overrides even a valid HUD marker")
    env.ModRef, env.StaticFindObject, UI.liveWidget = nil, originalFind, originalWidget
    UI.worldAddress = nil
    setUpvalue(hostPostGame, "seenResults", nil)
    reset()
end
-- A fireteam join during voting can bring a fresh file from a completely
-- different match, even with the same map, winner and end time.
do
    local current, previous = string.rep("a", 32), string.rep("b", 32)
    standings("BGL", "slayer", resultsAt, previous)
    host = false
    local pkt = { "late", "19", "BGL:slayer:1", "0", "", "", "", "", "0", current }
    handlers.vote(pkt)
    eq(post().results, nil, "a late arrival never sees the previous match under the new vote")
    eq(postScreens, 1, "a late arrival can still vote")
    eq(post().vote.options[1].code, "BGL")
    handlers.vote(pkt)
    eq(post().results, nil, "repeat broadcasts keep the vote free of stale results")
    reset()
    pkt[10] = nil
    handlers.vote(pkt)
    eq(post().results, nil, "an older host cannot revive a file from a previous process")
    reset()
    host = true
    standings("BGL", "slayer", resultsAt, current)
    hostPostGame()
    local broadcast = sent[#sent]
    eq(broadcast[1], "vote")
    eq(broadcast[10], 0, "report hold flag stays in place")
    eq(broadcast[11], current, "the vote carries the finished match ID")
    table.remove(broadcast, 1)
    reset()
    host = false
    standings("BGL", "slayer", resultsAt + 2, current)
    handlers.vote(broadcast)
    eq(post().results.matchId, current, "a participant sees the match despite a small clock difference")
    eq(post().results.players[1].kills, "3")
    for _, t in ipairs({os.time() + 60, os.time() - 181}) do
        reset()
        standings("BGL", "slayer", t, current)
        handlers.vote(broadcast)
        eq(post().results, nil, "future and expired reports stay off the vote")
    end
    host = true
    setUpvalue(hostPostGame, "seenResults", nil)
    reset()
end
-- The host's vote can beat the client's menu stack into the frontend.
-- A failed first push should retry on the next tick. An already opened
-- screen that the base menu covered keeps the usual two-second interval.
do
    local show = upvalue(hostPostGame, "openPostGame")
    local now, attempts = 100, 0
    env.os = setmetatable({ clock = function() return now end }, { __index = os })
    host = false
    setUpvalue(hostPostGame, "openPostGame", function()
        attempts = attempts + 1
        if attempts == 1 then return nil, "stack" end
        return show()
    end)
    local pkt = { "early", "19", "BGL:slayer:1", "0", "", "", "", "", "0" }
    handlers.vote(pkt)
    eq(attempts, 1, "first guest push tried immediately")
    handlers.vote(pkt)
    eq(attempts, 1, "repeated vote packet does not duplicate a push")
    now = now + 0.25
    postTick()
    eq(postScreens, 1, "guest vote opens as soon as the stack is ready")
    post().screen.IsActivated = function() return false end
    now = now + 0.25
    postTick()
    eq(postScreens, 1, "covered screen is not repushed every tick")
    now = now + 2
    postTick()
    eq(postScreens, 2, "a covered vote still comes back")
    reset()
    now, attempts = 200, 0
    setUpvalue(hostPostGame, "openPostGame", function()
        attempts = attempts + 1
        return nil, "stack"
    end)
    handlers.vote(pkt)
    for _ = 1, 8 do now = now + 0.25; postTick() end
    eq(attempts, 7, "after 1.5 seconds a slow stack backs off")
    now = now + 1.5
    postTick()
    eq(attempts, 8, "a slow stack still gets the normal retries")
    reset()
    attempts = 0
    handlers.vote(pkt)
    handlers.cancel({ "early" })
    now = now + 0.5
    postTick()
    handlers.vote(pkt)
    eq(attempts, 1, "cancelling the vote also stops its early retries")
    reset()
    attempts = 0
    local showing = Live.showing
    Live.showing = function() return "BGL" end
    handlers.vote(pkt)
    now = now + 0.5
    postTick()
    eq(attempts, 0, "the vote does not cover a download prompt")
    Live.showing = showing
    postTick()
    eq(attempts, 1, "retry as soon as the prompt is gone")
    reset()
    attempts = 0
    setUpvalue(hostPostGame, "openPostGame", function() attempts = attempts + 1 end)
    handlers.vote(pkt)
    now = now + 0.25
    postTick()
    eq(attempts, 1, "missing widget never retries at the fast rate")
    setUpvalue(hostPostGame, "openPostGame", show)
    env.os, host = nil, true
    reset()
end
local medalSummary = Report.medalSummary
-- The DLL's medal titles, stood in for.
local TITLES = { headshot_kill = "Headshot", multikill_x2 = "Double Kill", revenge_kill = "Revenge",
    ["5_in_a_row"] = "Killing Spree", melee_kill = "Pummel" }
Report.medalInfoFn = function(name)
    if TITLES[name] then return TITLES[name], "Medal", "medal", 2, 3, 1 end
end
results = table.concat({ "match", "BGL", "slayer", "Blood Gulch", "Slayer", "devnull", tostring(os.time()), "-" }, "\t")
    .. "\nplayer\tdevnull\t9\t9\t2\t-\t1\n"
    .. "assists\t3\n"
    .. "medals\theadshot_kill=4\tmultikill_x2=2\trevenge_kill=1\t5_in_a_row=1\n"
    .. "series\t0,2,5,9\n"
    .. "killsat\t0,2,5,9\n"
    .. "player\tKat\t5\t5\t6\t-\t0\n"
    .. "medals\tmelee_kill=11\n"
    .. "series\t1,1,3,5\n"
    .. "killsat\t1,1,3,5\n"
    .. "player\tJun\t1\t1\t7\t-\t0\n"
    .. "clock\t240\n"
local withMedals = readResults()
local header = readResults(true)
eq(header.title, "Blood Gulch")
eq(header.modeTitle, "Slayer")
eq(#header.players, 0, "the main menu only needs the result header")
eq(dofile("mods/MJOLNIRLobby/Scripts/corner_menu.lua").lastMultiplayer(header, os.time()),
    "LAST MULTIPLAYER\nBlood Gulch   /   Slayer")
eq(#withMedals.players, 3, "three players")
eq(withMedals.players[1].assists, "3")
eq(withMedals.players[2].assists, "0", "older standings have no assist tally")
eq(withMedals.players[1].medalCount, 8)
eq(withMedals.players[1].medals[1].name, "headshot_kill"); eq(withMedals.players[1].medals[1].count, 4)
eq(withMedals.players[2].medalCount, 11)
eq(withMedals.players[3].medals, nil, "a player with no medals line has none")
eq(#withMedals.players[1].series, 4); eq(withMedals.players[1].series[4], 9)
eq(withMedals.players[2].killsAt[3], 3)
eq(withMedals.players[3].series, nil)
eq(withMedals.clock, 240)
-- For a UI container from before the overview page: the medals as text.
eq(medalSummary(withMedals, 5),
    "YOUR MEDALS   HEADSHOT x4   /   DOUBLE KILL x2   /   REVENGE   /   KILLING SPREE\nMOST MEDALS   KAT  (11)")
eq(medalSummary(withMedals, 2),
    "YOUR MEDALS   HEADSHOT x4   /   DOUBLE KILL x2   /   +2 MORE\nMOST MEDALS   KAT  (11)")
-- The first line is the match marker, including the legacy winner.
-- A newer HUD can add an outcome so the receiving frontend can translate
-- the result at render time, even after a language change.
do
    results = results .. "outcome\tteam\tRed\n"
    local match = readResults()
    eq(match.header, header.header)
    eq(match.winner, "devnull")
    eq(match.outcomeKind, "team")
    eq(match.outcomeValue, "Red")
    eq(withMedals.outcomeKind, nil)
    local screen = { IsValid = function() return true end, IsActivated = function() return true end }
    local labels = {}
    for _, k in ipairs({ "Winner", "Summary", "ScoreH", "Marker0", "Name0", "VoteTimer", "Vote0Label" }) do
        screen[k] = { IsValid = function() return true end, SetText = function(_, text) labels[k] = text end }
    end
    selected = "es-MX"
    eq(locale.refresh(), true)
    setUpvalue(postTick, "Post", {
        screen = screen, results = match,
        vote = { id = "1", options = { { code = "BGL", mode = "slayer", again = true } }, counts = { 0 }, left = 5 },
    })
    local reflow, layouts = UI.polish.reflow, 0
    UI.polish.reflow = function(_, kind) if kind == "postgame" then layouts = layouts + 1 end end
    drawPostGame()
    assert(layouts > 0)
    layouts = 0
    post().vote.left = 4
    drawPostGame()
    eq(layouts, 0, "clock updates reuse the current text layout")
    eq(labels.VoteTimer, "LA VOTACIÓN TERMINA EN 4")
    post().vote.left = 5
    drawPostGame()
    UI.polish.reflow = reflow
    eq(labels.Winner, "GANA EL EQUIPO ROJO")
    has(labels.Summary, "ASESINO   /   BLOOD GULCH")
    has(labels.Summary, "TUS MEDALLAS   DISPARO A LA CABEZA x4")
    eq(labels.ScoreH, "PUNTOS")
    eq(labels.Marker0, "TÚ")
    eq(labels.VoteTimer, "LA VOTACIÓN TERMINA EN 5")
    has(labels.Vote0Label, "REPETIR  /  ")
    has(labels.Vote0Label, "ASESINO")
    eq(post().vote.options[1].mode, "slayer")
    eq(Report.scoreHeading("race"), "VUELTAS")
    post().results = withMedals
    drawPostGame()
    eq(labels.Winner, "DEVNULL", "the old HUD's winner is opaque display text")
    results = header.header .. "\noutcome\tplayer\tPlayer 2\t2\n"
        .. "player\t765\t1\t1\t0\t-\t0\t-\tPlayer 2\t0\tP2\nguest\t2\n"
    post().results = readResults()
    drawPostGame()
    eq(labels.Name0, "Jugador 2")
    eq(labels.Winner, "GANA JUGADOR 2")
    eq(post().results.players[1].name, "765")
    eq(post().results.players[1].hubName, "Player 2")
    results = header.header .. "\noutcome\tplayer\tPlayer 2\n"
        .. "player\tPlayer 2\t1\t1\t0\t-\t0\t-\t-\t0\tP2\n"
    post().results = readResults()
    drawPostGame()
    eq(labels.Name0, "Player 2", "preserve a real name, even on seat P2")
    eq(labels.Winner, "GANA PLAYER 2")
    local hidden = {}
    for _, k in ipairs({ "ResultsHint", "Row0", "Tabs", "PageOverview", "PageBoard", "PageTimeline", "ReplayBar" }) do
        screen[k] = { IsValid = function() return true end, SetVisibility = function(_, v) hidden[k] = v end }
    end
    local saved = Report.readTheaterStatus
    Report.readTheaterStatus = function() error("the previous game's replay is unrelated") end
    post().results = nil
    drawPostGame()
    eq(labels.Winner, "FIN DE LA PARTIDA")
    eq(labels.Summary, "No tienes resultados en esta partida.")
    eq(post().rowPlayers, nil, "no report targets for an unrelated game")
    for _, k in ipairs({ "ResultsHint", "Row0", "Tabs", "PageOverview", "PageBoard", "PageTimeline", "ReplayBar" }) do
        eq(hidden[k], 1, k .. " stays hidden for a spectator who joined during voting")
    end
    eq(labels.VoteTimer, "LA VOTACIÓN TERMINA EN 5")
    Report.readTheaterStatus = saved
    reset()
    selected = "en"
    eq(locale.refresh(), true)
end
-- A medal the DLL does not know keeps its incident name.
Report.medalInfoFn = function() end
has(medalSummary(withMedals, 1), "YOUR MEDALS   HEADSHOT KILL x4", "the name when there is no title")
Report.medalInfoFn = nil
-- Results from a HUD before the medals: nothing to say.
results = table.concat({ "match", "BGL", "slayer", "Blood Gulch", "Slayer", "devnull", tostring(os.time()), "-" }, "\t")
    .. "\nplayer\tdevnull\t3\t3\t0\t-\t1\n"
eq(medalSummary(readResults(), 5), "")
results = nil

-------------------------------------------------------------------------------
-- 1. A real end votes and starts; the host's Quit opens the lobby
-------------------------------------------------------------------------------

reset()
UI.startupReady()   -- the main menu has been up: hosting is allowed
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(postScreens, 1, "a round end opens the post-game screen")
eq(lobbies, 0, "and not the lobby")
local v = post() and post().vote
eq(v ~= nil and #v.options > 0, true, "with a vote")
eq(v.options[1].code, "BGL", "the game just played first")
-- Nobody votes: the time runs out and the host starts the rotation's pick.
v.endsAt = os.clock() - 1
postTick()
eq(v.chosen, 2, "no ballots: the second option")
runQueued()
eq(countdowns(), 1, "the chosen game starts")
eq(sent[#sent][1], "starting", "and the fireteam is told")

-- The host quits a match from the pause menu: LeaveGame, then the standings.
reset()
worldName = "BGL"
hooks[QUIT_HOOK]()
eq(Live.quitAt ~= nil, true, "a host's Quit is remembered")
worldName = "Frontend"
resultsAt = resultsAt + 1
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(lobbies, 1, "after the host's Quit: the lobby")
eq(postScreens, 0, "no post-game screen")
eq(post(), nil, "no vote")
for _ = 1, 100 do postTick() end
runQueued()
eq(countdowns(), 0, "and nothing starts")
eq(Live.quitAt, nil, "the quit is used up")
eq(logged("the host quit the match"), true, "logged")

-- LeaveGame, the same leave from script, counts too.
reset()
worldName = "BGL"
hooks[LEAVE_HOOK]()
worldName = "Frontend"
resultsAt = resultsAt + 1
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(lobbies, 1, "after LeaveGame: the lobby")
eq(postScreens, 0, "no vote after LeaveGame")

-- A leave, then a new game at once: that game's own end still votes.
reset()
worldName = "BGL"
hooks[QUIT_HOOK]()
worldName = "Frontend"
upvalue(initialize, "AUTO").host({ "PRS", "slayer", "private" })
eq(Live.quitAt, nil, "starting a game forgets an earlier leave")
resultsAt = resultsAt + 1
standings("PRS", "slayer", resultsAt)
hostPostGame()
eq(postScreens, 1, "the new game's end votes")

-- A client's leave is not the host's quit.
reset()
host, worldName = false, "BGL"
hooks[QUIT_HOOK]()
eq(Live.quitAt, nil, "a client's Quit is not the host's")
host = true
hooks[QUIT_HOOK]()   -- in a match: remembered...
worldName = "Frontend"
Live.quitAt = os.time() - 120   -- ...but long before these standings
resultsAt = resultsAt + 1
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(postScreens, 1, "standings long after a quit vote as usual")
eq(Live.quitAt, nil, "and use the stale quit up")
reset()
hooks[QUIT_HOOK]()   -- in the frontend: nothing to quit
eq(Live.quitAt, nil, "LeaveGame in the frontend is no quit")
-- A Quit while the final standings are up (they come first) is a quit.
Live.quitAt = os.time()
resultsAt = os.time() - 6
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(lobbies, 1, "a Quit during the final standings: the lobby")
eq(postScreens, 0, "no vote")
-- However long the finished match was held (in game: a round over on a
-- one-minute limit, held with hold_match.txt, then SAVE AND EXIT 12 s later).
reset()
Live.quitAt = os.time()
resultsAt = os.time() - 60
standings("BGL", "slayer", resultsAt)
hostPostGame()
eq(lobbies, 1, "standings from well before the quit: still the lobby")
eq(postScreens, 0, "still no vote")

-------------------------------------------------------------------------------
-- 2. A map whose world is in no container
-------------------------------------------------------------------------------

local function codes(maps)
    local out = {}
    for _, m in ipairs(maps) do out[#out + 1] = m.code end
    return table.concat(out, ",")
end
worlds = nil
eq(codes(installedMaps()), "BGL,PRS,DCN,ZZT", "when the native half cannot say, every listed map")
worlds = { BGL = true, PRS = true, DCN = true, ZZT = false }
eq(codes(installedMaps()), "BGL,PRS,DCN", "a map with no world is not installed")
worlds.DCN = nil
eq(codes(installedMaps()), "BGL,PRS,DCN", "an unknown answer keeps the map")
worlds.DCN = true
for _ = 1, 50 do
    for _, o in ipairs(voteOptions({ code = "BGL", variant = "slayer" })) do
        eq(o.code ~= "ZZT", true, "the vote never offers a map with no world")
    end
end
-- Even a vote after a match on it: the "again" option is not offered either.
for _, o in ipairs(voteOptions({ code = "ZZT", variant = "slayer" })) do
    eq(o.code ~= "ZZT", true, "nor again")
end
-- A start whose world is missing fails with a reason, before any countdown.
reset()
local ok, why = startGame({ code = "ZZT", title = "Ivory Tower" }, { id = "slayer", slot = 0 })
eq(ok, false, "a start with no world fails")
has(why, "IVORY TOWER is not installed on this PC", "and says why")
eq(countdowns(), 0, "no countdown")
eq(#sent, 0, "the fireteam is not told to start")

-- A vote whose game is no longer there: everyone goes back to the lobby.
reset()
resultsAt = os.time() - 10
standings("BGL", "slayer", resultsAt)
hostPostGame()
v = post().vote
v.options = { { code = "BGL", mode = "slayer", again = true }, { code = "ZZT", mode = "slayer" } }
v.endsAt = os.clock() - 1
postTick()   -- decides: ZZT is not installed
postTick()   -- and the post-game ends
eq(lobbies, 1, "a chosen game that is not installed: the lobby")
has(lobbyStatus, "Could not start: ZZT is not installed on this PC", "with why on the lobby")
eq(sent[#sent][1], "cancel", "and the fireteam's vote is closed")
eq(countdowns(), 0, "nothing starts")
-- The world goes missing after the vote was made: the start fails, and the
-- fireteam is not left on STARTING THE NEXT GAME either.
reset()
resultsAt = resultsAt + 1
standings("BGL", "slayer", resultsAt)
hostPostGame()
v = post().vote
v.options = { { code = "BGL", mode = "slayer", again = true }, { code = "DCN", mode = "slayer" } }
staleWorld = "DCN"
v.endsAt = os.clock() - 1
postTick()
runQueued()
postTick()
staleWorld = nil
eq(countdowns(), 0, "a start whose world is gone does not count down")
eq(lobbies, 1, "the lobby")
has(lobbyStatus, "Could not start: DANGER CANYON is not installed on this PC", "with the start's reason")
eq(sent[#sent][1], "cancel", "the fireteam's vote is closed")

-------------------------------------------------------------------------------
-- 3. A joiner told why it left
-------------------------------------------------------------------------------

local prompts = {}
Live.prompt = function(code, opts) prompts[#prompts + 1] = { code = code, opts = opts } end
Live.NOTICE_DELAY = 0
reset()
host, worldName, left = false, "Frontend", 0
handlers.starting({ "PTP", "", "slayer" })
eq(left, 1, "a joiner without the host's map leaves")
has(Live.notice and Live.notice.text, "doesn't have that map", "and keeps why")
has(Live.notice.text, "PTP", "naming the map")
Live.showNotice()   -- the frontend seen
Live.showNotice()   -- and the delay over
eq(#prompts, 1, "the map is offered")
eq(prompts[1].code, "PTP", "the host's map")
eq(prompts[1].opts.action, "DOWNLOAD", "to download")
has(prompts[1].opts.reason, "doesn't have that map", "with the reason on the screen")
eq(Live.notice, nil, "shown once")
Live.showNotice()
eq(#prompts, 1, "not again")

-- Another release of the map: the update, and why.
otherRelease.BGL = true
handlers.starting({ "BGL", "release-2", "koth" })
eq(left, 2, "another release: leaves too")
has(Live.notice.text, "another version", "and says so")
Live.showNotice()
Live.showNotice()
eq(prompts[2].opts.action, "UPDATE", "the update is offered")
eq(prompts[2].opts.release, "release-2", "the host's release")
otherRelease.BGL = nil

-- With the host's map and release: nothing happens.
handlers.starting({ "BGL", "", "slayer" })
eq(left, 2, "a joiner with the map stays")
eq(Live.notice, nil, "and has nothing to say")

-- A kick naming a map (the host started without them): the same offer.
handlers.kick({ "You don't have PROVING GROUND, so the host started the game without you.", "PTP" })
eq(left, 3, "the kick leaves the fireteam")
Live.showNotice()
Live.showNotice()
eq(prompts[3].code, "PTP", "the map named is offered")
has(prompts[3].opts.reason, "started the game without you", "with the host's reason")
-- Any other kick: its reason on a notice.
handlers.kick({ "You were kicked by the host.", "" })
Live.showNotice()
Live.showNotice()
eq(#prompts, 3, "no map to offer")
eq(pushed[#pushed] and pushed[#pushed].description, "You were kicked by the host.", "the reason on screen")
-- A kick in a match waits for the frontend.
worldName = "BGL"
handlers.kick({ "You were banned by the host.", "" })
local before = #pushed
Live.showNotice()
eq(#pushed, before, "not in the match")
worldName, worldAddress = "Frontend", worldAddress + 1   -- back on the menu: another world
Live.showNotice()
Live.showNotice()
eq(pushed[#pushed].description, "You were banned by the host.", "on the menu")

-- A kick that arrives on the frontend (the post-game vote is there):
-- the leave loads the frontend again, and a screen pushed into the world
-- before that went with it (one PC, two copies, 2026-11-07). Nothing shows
-- while the old world is up, then the delay counts in the new one.
do
    local fakeLeave = viewModel.LeaveFireteam
    viewModel.LeaveFireteam = function() left = left + 1 end   -- the reload is late
    local shown = #pushed
    handlers.kick({ "You were kicked by the host.", "" })
    Live.showNotice()
    Live.showNotice()
    eq(#pushed, shown, "nothing in the world being left")
    worldAddress = worldAddress + 1                               -- the fresh frontend
    Live.showNotice()
    Live.showNotice()
    eq(#pushed, shown + 1, "the reason in the new world")
    viewModel.LeaveFireteam = fakeLeave
end

-- `mjolnir_auto missing` puts the same notice up on one PC (a host alone
-- hears no `starting`): the same words and the same offer.
host = true
local before_ = #prompts
upvalue(initialize, "AUTO").missing({ "PTP", "slayer" })
has(Live.notice and Live.notice.text, "The host started PTP  /  SLAYER, and this PC doesn't have that map",
    "the verb's notice is the joiner's")
Live.showNotice()
Live.showNotice()
eq(#prompts, before_ + 1, "and offers the map")
eq(prompts[#prompts].code, "PTP", "the map named")

-- The host's own kick of a guest without the map names it.
host = true
local kick = upvalue(Live.removeLacking, "kick")
sent = {}
kick({ name = "Arctic", pc = {} }, "why", "PTP")
eq(sent[1][1], "kick", "a kick message")
eq(sent[1][3], "PTP", "with the map")

-- New hosts keep the first two fields readable for older guests. The HUD
-- reads the category, the lobby uses the more specific reason and detail.
do
    local policy = mod("outdated")
    local saved = { peerStatus = modules.outdated.peerStatus, rejection = modules.outdated.rejection,
        verdict = modules.outdated.verdict, key = Net.controllerKey }
    modules.outdated.peerStatus, modules.outdated.rejection = policy.peerStatus, policy.rejection
    Net.controllerKey = function() return "guest" end
    local player = { name = "Luz", pc = {} }
    local function transmit(why, code, reason, detail)
        kick(player, why, code, reason, detail)
        local fields = { table.unpack(sent[#sent], 2) }
        eq(fields[1], why)
        eq(fields[2], code or "")
        return fields
    end
    selected = "es-419"
    locale.refresh()
    local f = transmit("You were kicked by the host.")
    eq(f[3], "kicked")
    eq(Live.kickReason(f), "El anfitrión te expulsó.")
    f = transmit("You were banned by the host.")
    eq(f[3], "banned")
    eq(Live.kickReason(f), "El anfitrión te bloqueó.")
    f = transmit("Banned from matchmaking: foo", nil, "matchmaking_ban", "Prueba {x} 100%")
    eq(f[3], "banned")
    eq(Live.kickReason(f), "No puedes usar el emparejamiento. Motivo: Prueba {x} 100%")
    f = transmit("Guest lacks map", "PTP", "missing_map", "PROVING GROUND")
    eq(f[3], "removed")
    has(Live.kickReason(f, f[2]), "no tienes PROVING GROUND")
    eq(Live.kickReason({ "A custom reason", "", "removed", "future_extension" }), "A custom reason")
    eq(Live.kickReason({ "Older host", "" }), "Older host")
    modules.outdated.verdict = function() return "clean:1" end
    local now = os.time()
    Live.memberMods.guest = { verdict = "mods:2", at = now }
    local waiting, remove = Live.checkMembers({ player }, now)
    has(waiting, "Esperando a que Luz")
    has(remove[1].why, "You have 2 single-player mods active")
    f = transmit(remove[1].why, nil, remove[1].reason, remove[1].detail)
    has(Live.kickReason(f), "Tienes 2 mods")
    local _, expired = Live.checkMembers({ player }, now + 91)
    eq(expired[1].reason, "stopped")
    Live.memberMods.guest = { verdict = "unchecked", at = now + 241 }
    local _, late = Live.checkMembers({ player }, now + 241)
    eq(late[1].reason, "timeout")
    modules.outdated.verdict = function() return "failed" end
    _, remove = Live.checkMembers({ player }, now + 241)
    eq(remove[1].why, "The host could not verify their multiplayer mods.")
    f = transmit(remove[1].why, nil, remove[1].reason, remove[1].detail)
    has(Live.kickReason(f), "El anfitrión no pudo verificar")
    selected = "en"
    locale.refresh()
    eq(Live.kickReason(f), f[1], "English and Spanish peers share the same kick fields")
    Live.checkMembers({}, now)
    modules.outdated.peerStatus, modules.outdated.rejection = saved.peerStatus, saved.rejection
    modules.outdated.verdict, Net.controllerKey = saved.verdict, saved.key
end

-- Between test copies on one PC a joiner whose host left the match by hand
-- follows it into a frontend nobody serves (2026-11-07): it leaves after
-- Live.STRANDED_AFTER with why, and never in a lobby or match that has a
-- host, on its own menu, or before it has been anyone's client. Between two
-- PCs the joiner follows the host into its lobby, so a player's game never
-- watches for it.
do
    eq(Live.STRANDED_WATCH, false, "a player's game (no MJOLNIR_INSTANCE) does not watch")
    do
        local cut = { ConnectionTimeout = 120, InitialConnectTimeout = 20 }
        netDriver = cut
        local frozenStranded = Live.stranded
        Live.stranded = function() return true end
        host, worldName = false, "Frontend"
        Live.watchStranded()
        Live.stranded = frozenStranded
        eq(cut.ConnectionTimeout, 120, "nothing cut on a player's PC")
        eq(Live.notice, nil, "and nothing said")
        netDriver, host = nil, true
    end
    Live.STRANDED_WATCH = true   -- a test copy
    local after = Live.STRANDED_AFTER
    local s = {}
    local function at(t, view) return Live.stranded(s, t, view) end
    eq(at(0, { frontend = true }), false, "starting up: no game state, never a client")
    eq(at(30, { frontend = true }), false, "still nothing to leave")
    eq(at(31, { host = true, frontend = true, players = 1 }), false, "its own menu")
    eq(at(40, { frontend = true }), false, "joining: the host's frontend loading")
    eq(at(70, { frontend = true }), false, "however long, before it was a client")
    eq(at(71, { frontend = true, players = 2 }), false, "in the host's lobby")
    eq(at(80, { frontend = false, players = 2 }), false, "in the match")
    eq(at(90, { frontend = false }), false, "the travel back: not the frontend yet")
    eq(at(91, { frontend = true }), false, "the frontend, before the host's game state")
    eq(at(91 + after - 1, { frontend = true }), false, "a slow host is not gone")
    eq(at(91 + after, { frontend = true, players = 2 }), false, "the lobby after a match")
    eq(at(200, { frontend = true, players = 0 }), false, "an empty game state starts the count")
    eq(at(200 + after, { frontend = true, players = 0 }), true, "and the host has left")
    eq(at(200 + after + 1, { frontend = true }), false, "once")
    eq(at(400, { frontend = true }), false, "not again until it is a client again")
    -- The way out: the game's own CONNECTION LOST, its connection's
    -- timeout cut to a second; the engine's disconnect when that cannot be
    -- done or does nothing. Never the fireteam's leave, whose
    -- CanLeaveFireteam reads through the missing game state.
    local commands = {}
    local findObject = env.StaticFindObject
    env.StaticFindObject = function()
        return { ExecuteConsoleCommand = function(_, _, command) commands[#commands + 1] = command end }
    end
    local before = left
    host, worldName = false, "Frontend"
    Live.watchStranded()   -- no game state in the fakes: never a client yet
    eq(#commands, 0, "nothing to leave on a first look")
    local frozen = Live.stranded
    local function strand()
        Live.stranded = function() return true end
        Live.watchStranded()
        Live.stranded = frozen
    end
    netDriver = { ConnectionTimeout = 120, InitialConnectTimeout = 20 }
    strand()
    eq(netDriver.ConnectionTimeout, Live.FORCED_TIMEOUT, "the connection's timeout cut")
    eq(#commands, 0, "and no disconnect")
    eq(left, before, "not the fireteam's leave")
    has(Live.notice and Live.notice.text, "The host left the match", "with why")
    -- The timeout ends the connection: a fresh frontend, nothing more to do.
    worldAddress = worldAddress + 1
    Live.STRANDED_AFTER = 0
    Live.watchStranded()
    eq(#commands, 0, "a new world: the timeout worked")
    -- It does nothing: the disconnect, once.
    strand()
    Live.watchStranded()
    eq(commands[1], "disconnect", "still that world: the engine's disconnect")
    Live.watchStranded()
    eq(#commands, 1, "only once")
    -- No net driver to reach: the disconnect at once.
    netDriver = nil
    strand()
    eq(commands[2], "disconnect", "no net driver: the disconnect")
    Live.STRANDED_AFTER = after
    Live.STRANDED_WATCH = false
    Live.notice = nil
    env.StaticFindObject = findObject
    host = true
end

-- A client's standings are the host's vote's: a client back on its own menu
-- soon after (its host left mid-match, a kick) opens no vote of its own on
-- them (one did on the match before, over the reason; 2026-11-07).
do
    reset()
    host, worldName = false, "Frontend"
    standings("CHL", "slayer", os.time() - 5)
    hostPostGame()
    eq(postScreens, 0, "a client opens no post-game screen")
    host = true   -- back on its own menu
    hostPostGame()
    eq(postScreens, 0, "nor once its own host, on standings it had as a client")
    eq(lobbies, 0, "and no lobby over the main menu")
    standings("BGL", "slayer", os.time())
    hostPostGame()
    eq(postScreens, 1, "its own match after votes as before")
    reset()
end
-- Warfare explicitly opts out of the ordinary mixed-mode rotation. Its
-- no-vote default remains on PWR, and an unsupported map cannot opt itself
-- into a descriptor-restricted mode by listing its id.
do
    local descriptor = dofile("mods/MJOLNIRLevelLoader/Scripts/mode_descriptors.lua").warfare
    Modes.register(descriptor)
    MAPS = MAPS:sub(1, -2) .. ',{"code":"PWR","title":"Pelican Warfare","modes":["koth"]},'
        .. '{"code":"QWR","title":"Other map","modes":["warfare"]}]'
    worlds = { BGL = true, PRS = true, DCN = true, ZZT = false, PWR = true, QWR = true }
    local options = voteOptions({ code = "PWR", variant = "warfare" })
    eq(#options, 1, "Warfare only rotates among supported Warfare maps")
    eq(options[1].code, "PWR"); eq(options[1].mode, "warfare"); eq(options[1].again, true)
    local foreign = voteOptions({ code = "QWR", variant = "warfare" })
    eq(#foreign, 1, "an unsupported map cannot self-register via its modes list")
    eq(foreign[1].code, "PWR")
    descriptor.maps.QWR = true
    options = voteOptions({ code = "PWR", variant = "warfare" })
    eq(#options, 2, "future explicitly supported Warfare maps can rotate")
    eq(options[2].code, "QWR"); eq(options[2].mode, "warfare")
    descriptor.maps.QWR = nil
    reset()
    host, worldName, Live.quitAt = true, "Frontend", nil
    standings("PWR", "warfare", os.time() - 3)
    hostPostGame()
    local vote = post().vote
    eq(#vote.options, 1)
    vote.endsAt = os.clock() - 1
    postTick()
    eq(vote.chosen, 1, "no ballots replays Warfare instead of silently changing modes")
    runQueued()
    eq(countdowns(), 1)
    reset()
    options = voteOptions({ code = "BGL", variant = "slayer" })
    eq(#options > 1, true, "ordinary mode rotation is unchanged")
end
-- Both local players share one screen. No network ballots, no timeout,
-- and a rematch unless the players explicitly select a different tile.
do
    reset()
    host, worldName, Live.quitAt = true, "Frontend", nil
    local previous = UI.split.active
    UI.split.active = function() return true end
    standings("BGL", "slayer", os.time() - 1)
    results = results:gsub("\t1\n$", "\t1\t-\t-\t0\tP1\n") .. "player\tPlayer 2\t1\t1\t3\t-\t0\t-\t-\t0\tP2\n"
    local round = readResults()
    eq(round.split, true); eq(round.players[1].seat, "P1"); eq(round.players[2].seat, "P2")
    hostPostGame()
    local vote = post().vote
    eq(vote.mine, 1); eq(vote.options[1].again, true)
    vote.endsAt = os.clock() - 100
    postTick()
    eq(vote.chosen, nil); eq(#sent, 0)
    vote.mine, vote.left = 2, 0
    postTick()
    eq(vote.chosen, 2); eq(#sent, 0)
    UI.split.active = previous
    reset()
end
-- A downloading guest → host roster → second guest. Drive the actual
-- mapstate/lobby handlers, including an older peer in each direction.
do
    reset()
    host, worldName = false, "Frontend"
    local sample
    Net.toHost = function(verb, ...)
        eq(verb, "mapstate")
        sample = { ... }
    end
    Live.report("BGL", "download", 64.7, 38)
    eq(sample[3], "64")
    eq(sample[4], 38)
    Live.report("BGL", "download", 65, 37)
    eq(sample[3], "64", "rate limited")
    host = true
    handlers.mapstate(sample, "Player One")
    handlers.mapstate({ "BGL", "download", "30" }, "Old Player")
    handlers.mapstate({ "BGL", "unknown", "90" }, "Player One")
    eq(Live.waitingOn("BGL"), 2)
    local draw = upvalue(handlers.lobby, "drawLobby")
    local game, pick = upvalue(draw, "Game"), upvalue(draw, "Pick")
    local broadcast = upvalue(upvalue(initialize, "watchMainMenu"), "broadcastLobby")
    game.map, game.mode = { code = "BGL", title = "Blood Gulch" }, { id = "slayer" }
    setUpvalue(draw, "Lobby", fakeLobby)
    setUpvalue(draw, "rosterPlayers", function()
        return { { name = "devnull" }, { name = "Player One" }, { name = "Old Player" } }
    end)
    modules.settings.changes = function() return {} end
    modules.settings.describe = modules.settings.changes
    UI.navigation, UI.polish = false, permissive()
    local slots
    pick.playerCard = { setRoster = function(rows) slots = rows end }
    draw()
    eq(slots["FFA:1"].download.pct, 64)
    eq(slots["FFA:1"].download.eta, 38)
    eq(slots["FFA:2"].download.pct, 30)
    eq(slots["FFA:2"].download.eta, nil)
    eq(lobbyStatus:find("64%", 1, true), nil, "no misleading overall percent for two downloads")
    -- Host UI uses the local language. Its guests still receive game IDs
    -- and the same language-independent download progress.
    local captions = {}
    for _, key in ipairs({ "StartLabel", "ListingLabel", "FFAHeading", "PlayersHeading", "MatchFormat" }) do
        fakeLobby[key] = { IsValid = function() return true end, SetText = function(_, text) captions[key] = text end }
    end
    selected = "es-419"
    locale.refresh()
    eq(captions.StartLabel, "INICIAR PARTIDA")
    eq(captions.ListingLabel, "PARTIDA PRIVADA")
    eq(captions.FFAHeading, "PELOTÓN  /  3")
    eq(captions.PlayersHeading, "JUGADORES  /  3")
    eq(captions.MatchFormat, "TODOS CONTRA TODOS")
    has(lobbyStatus, "ESPERANDO A QUE 2 JUGADORES DESCARGUEN BLOOD GULCH")
    local cached = MapLive.cached
    MapLive.cached = function()
        return { game = "halo2", size = "medium", players_min = 4, players_max = 8, vehicles = true }
    end
    eq(pick.facts(game.map), "HALO 2  /  MEDIANO  /  4-8 JUGADORES  /  VEHÍCULOS")
    eq(pick.score({ title = "El Cañón", code = "XYZ" }, { "cañón" }), 3)
    MapLive.cached = cached
    broadcast()
    -- CommonUI can leave the lobby underneath the settings picker. Returning
    -- to that lobby does not adopt the widget again.
    local activate, refreshed = fakeLobby.IsActivated, nil
    fakeLobby.IsActivated = function() return false end
    UI.polish.refreshLocale = function(screen, kind)
        if screen == fakeLobby then refreshed = kind end
    end
    selected = "en"
    locale.refresh()
    eq(refreshed, "lobby", "update static labels even on covered screens")
    eq(captions.StartLabel, "INICIAR PARTIDA", "no active redraw behind the picker")
    fakeLobby.IsActivated = activate
    UI.polish.refreshLocale = nil
    draw()
    eq(captions.StartLabel, "START GAME")
    local fields = sent[#sent]
    eq(table.remove(fields, 1), "lobby")
    eq(fields[1], "BGL")
    eq(fields[2], "slayer")
    has(fields[8], "Player%20One:BGL:download:64:38")
    host = false
    Live.peers = {}
    -- Tile-only UI packs have no description labels. UE4SS can return
    -- a truthy object for a missing field. Even a caught call is a bug.
    local invalidCalls, title = 0, nil
    local absent = setmetatable({ IsValid = function() return false end }, {
        __index = function() invalidCalls = invalidCalls + 1; error("missing widget") end,
    })
    fakeLobby.MapTitle = { IsValid = function() return true end, SetText = function(_, text) title = text end }
    fakeLobby.MapDescription, fakeLobby.ModeDescription, fakeLobby.MapMeta = absent, absent, absent
    fakeLobby.MaxPlayersRow, fakeLobby.MaxPlayersUp, fakeLobby.MaxPlayersDown = absent, absent, absent
    handlers.lobby(fields)
    eq(title, "BLOOD GULCH", "host update still reaches the guest's visible title")
    eq(invalidCalls, 0, "no missing widget methods during a network lobby refresh")
    eq(slots["FFA:1"].download.eta, 38, "second guest sees the progress")
    fields[8] = nil
    handlers.lobby(fields)
    eq(slots["FFA:1"].download, nil, "legacy host clears old display")
    Live.report("BGL", "download", 100)
    eq(sample[3], "100", "completion does not wait for the next second")
    host = true
    handlers.mapstate(sample, "Player One")
    eq(Live.waitingOn("BGL"), 2, "100% still needs installation")
    handlers.mapstate({ "BGL", "ready" }, "Player One")
    handlers.mapstate({ "BGL", "error" }, "Old Player")
    eq(Live.waitingOn("BGL"), 0)
    draw()
    broadcast()
    eq(sent[#sent][9], nil, "idle lobby omits the extension")
    eq(slots["FFA:1"].download, nil)
    local dialog = upvalue(Live.refreshEstimate, "Dl")
    dialog.event = { stage = "download", percent = 45, eta = 12, at = os.time() - 6 }
    Live.refreshEstimate()
    eq(dialog.event.eta, nil, "no old ETA in a silent download dialog")
    -- An already-open browser re-renders the current selection and its
    -- status, without refreshing the network list or rewriting its data.
    local browserDraw = upvalue(pick.find.localize, "drawFind")
    local found = upvalue(browserDraw, "Found")
    local browser = { IsValid = function() return true end, IsActivated = function() return true end }
    local text = {}
    for _, key in ipairs({ "GameTitle", "GameHost", "GameType0", "GamePlayersNote0", "GameKicker", "GameState0",
        "JoinLabel", "ListCount", "ListOrder", "Status", "InfoMapValue" }) do
        browser[key] = { IsValid = function() return true end, SetText = function(_, value) text[key] = value end }
    end
    local listing = { id = "a", name = "Sala 100% {host}", host = "Raúl", players = 3, max_players = 4, ping_ms = 50,
        game_type = "slayer", map_code = "BGL", map_title = "El Cañón", state = "in_game" }
    found.all, found.maps, found.table, found.fetchedAt = { listing }, { BGL = { title = "El Cañón" } }, true, os.time()
    setUpvalue(browserDraw, "Find", browser)
    browserDraw()
    eq(text.GameKicker, "MATCH UNDER WAY")
    -- Keep a join waiting for its map while the language changes. No new
    -- request should be submitted just to update the prompt's text.
    pick.find.join({ map_code = "EXT", game_type = "slayer", host = "Raúl", name = "Raúl's game" })
    local promptCount = #prompts
    dialog.code, dialog.opts, dialog.event = "EXT", prompts[promptCount].opts, nil
    dialog.screen = { IsValid = function() return true end, IsActivated = function() return true end }
    for _, key in ipairs({ "Kicker", "Reason", "DownloadLabel", "CancelLabel" }) do
        dialog.screen[key] = { IsValid = function() return true end, SetText = function(_, value) text[key] = value end }
    end
    Live.localizeDownload()
    eq(text.Reason, "Needed to join Raúl's game.")
    eq(text.DownloadLabel, "DOWNLOAD AND JOIN")
    selected = "es-MX"
    locale.refresh()
    eq(text.Kicker, "MAPA NO INSTALADO")
    eq(text.Reason, "Se requiere para unirte a la partida de Raúl.")
    eq(text.DownloadLabel, "DESCARGAR Y UNIRSE")
    eq(text.CancelLabel, "CANCELAR")
    eq(#prompts, promptCount)
    dialog.screen, dialog.opts, dialog.code = nil, {}, nil
    eq(text.GameKicker, "PARTIDA EN CURSO")
    eq(text.GameState0, "EN CURSO")
    eq(text.GameTitle, listing.name)
    eq(text.GameHost, "Anfitrión: Raúl")
    eq(text.GameType0, "ASESINO")
    eq(text.GamePlayersNote0, "1 LIBRE")
    eq(text.JoinLabel, "UNIRSE A LA PARTIDA")
    eq(text.ListCount, "PARTIDAS PÚBLICAS   /   1")
    eq(text.InfoMapValue, "EL CAÑÓN")
    has(text.ListOrder, "ORDEN POR PING")
    has(text.Status, "ACTUALIZACIÓN")
    eq(found.chosen, listing)
    eq(found.chosen.game_type, "slayer")
    selected = "en"
    locale.refresh()
    eq(text.GameKicker, "MATCH UNDER WAY")
    eq(text.GamePlayersNote0, "1 OPEN")
    setUpvalue(browserDraw, "Find", nil)
end
-- A guest with the Armory over the lobby: the host's messages keep coming,
-- and none may put a lobby on top of it. The game's own client lobby is
-- still covered by ours.
do
    local clock, pushes, adopted, drawn, top = 1000, 0, 0, 0, nil
    local function widget(class, id, active)
        return { id = id, IsValid = function() return true end, IsActivated = function() return active end,
            GetClass = function() return { GetFName = function() return { ToString = function() return class end } end } end }
    end
    local function lobby(active) setUpvalue(handlers.lobby, "Lobby", widget("WBP_MJOLNIRLobby_C", 1, active)) end
    local kept = { layout = UI.layout, addressOf = UI.addressOf }
    env.os = setmetatable({ clock = function() return clock end }, { __index = os })
    UI.addressOf = function(w) return w and w.id end
    UI.layout = function() return { ContentStack = { GetActiveWidget = function() return top end } } end
    setUpvalue(handlers.lobby, "ourScreens", function() return true end)
    setUpvalue(handlers.lobby, "pushScreen", function() pushes = pushes + 1 return widget("WBP_MJOLNIRLobby_C", 9, true) end)
    setUpvalue(handlers.lobby, "adoptLobby", function() adopted = adopted + 1 end)
    setUpvalue(handlers.lobby, "drawLobby", function() drawn = drawn + 1 end)
    setUpvalue(handlers.lobby, "Post", nil)
    local state = upvalue(handlers.lobby, "clientLobby")
    state.dismissed, state.at, host = false, nil, false
    local function message()
        clock = clock + 3
        handlers.lobby({ "BGL", "koth", "", "", "", "" })
    end
    lobby(false)
    top = widget("WBP_MJOLNIRArmory_C", 2, true)
    for _ = 1, 5 do message() end
    eq(pushes, 0, "no lobby over the Armory")
    eq(state.dismissed, false, "and the lobby is not given up")
    eq(upvalue(handlers.lobby, "Game").mode.id, "koth", "the host's choice is kept meanwhile")
    top = widget("WBP_MJOLNIRLobby_C", 1, false)
    message()
    eq(pushes, 0, "nor while the stack is still changing over")
    lobby(true)
    message()
    eq(drawn, 1, "Back: the lobby draws what changed")
    eq(pushes, 0)
    lobby(false)
    top = widget("WBP_ClientLobby_C", 3, true)
    message()
    eq(pushes, 1, "the game's client lobby is still covered")
    eq(adopted, 1)
    top = nil
    message()
    eq(pushes, 2, "an empty stack too")
    UI.layout, UI.addressOf, env.os, host = kept.layout, kept.addressOf, nil, true
end
-- The guest's own check and the host's watch can both request a leave
-- during the same poll. Only one engine leave may run for that departure.
do
    local policy = dofile("mods/MJOLNIRLobby/Scripts/outdated.lua")
    modules.outdated.rejection = policy.rejection
    modules.outdated.verdict = function() return "clean:1" end
    host, worldName = true, "Frontend"
    Live.sendModCheck()
    local before = left
    host = false
    handlers.hostcheck({"mods:1"})
    handlers.kick({"The host has single-player mods."})
    eq(left - before, 1, "host verdict and kick leave only once")
    host = true
    Live.sendModCheck()
    host = false
    handlers.kick({"Previous launcher version."})
    handlers.hostcheck({"clean"})
    eq(left - before, 2, "a new connection can still be refused, in either order")
end

-- The guest's first fireteam list can contain a stale row, the host and
-- the current player, in that order. Calling native methods on the stale
-- row crashed the client before the failed map check could be shown.
do
    local prepared, unsafe, before = 0, 0, left
    local function wrongPlayer(player)
        return {
            IsValid = function() return true end, PlayerState = player,
            CanLeaveFireteam = function() unsafe = unsafe + 1; return true end,
            LeaveFireteam = function() unsafe = unsafe + 1 end,
        }
    end
    local function reject()
        host = true
        Live.sendModCheck()
        host = false
        handlers.hostcheck({"failed"})
        handlers.kick({"Host verification failed."})
    end
    Games.prepareFireteamLeave = function() prepared = prepared + 1 end
    playerModels = { wrongPlayer(nil), wrongPlayer({ IsValid = function() return false end }),
        wrongPlayer({ IsValid = function() return true end, GetAddress = function() return 101 end }), viewModel }
    reject()
    eq(unsafe, 0, "only the active local player can be asked to leave")
    eq(prepared, 1, "an explicit rejection ends the join grace period")
    eq(left - before, 1, "one real leave despite two rejections")

    local state = gameState
    gameState = nil
    reject()
    eq(prepared, 1, "never enter native code without a game state")
    gameState = state
    runQueued()
    eq(left - before, 2, "ready on the next poll")
    eq(prepared, 2, "prepare only the actual leave")
    eq(Live.departure.retry >= os.time() + 29, true, "coalesce rejections after a deferred leave too")

    pc.PlayerState.GetWorld = function() return { GetAddress = function() return worldAddress - 1 end } end
    reject()
    eq(prepared, 2, "ignore the previous world's player state")
    pc.PlayerState.GetWorld = pc.GetWorld
    Live.notice = nil
    runQueued()
    eq(left - before, 2, "a dismissed notice cancels its pending leave")

    playerModels = {}
    reject()
    worldAddress = worldAddress + 1
    playerModels = { viewModel }
    runQueued()
    eq(left - before, 2, "no leave in another world")
    playerModels = {}
    reject()
    host = true
    Live.sendModCheck()
    host = false
    playerModels = { viewModel }
    runQueued()
    eq(left - before, 2, "the old request cannot end a new connection")

    playerModels = {}
    reject()
    runQueued()
    eq(#queued, 0, "bounded retry if the player never appears")
    eq(prepared, 2, "no session change during unsuccessful retries")
end
print("Lobby after a match: " .. checks .. " checks passed")
