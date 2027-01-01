-- MJOLNIR HUD
--
-- The multiplayer HUD for the classic CE maps MJOLNIRLevelLoader runs under
-- the simulation's Megalo engine: a kill feed, the respawn countdown, a
-- persistent match score, a scoreboard while Tab (or the gamepad's View
-- button) is held, name tags over teammates only (none in free for all), and
-- the best three on a podium when the match ends.
--
-- The widgets are MJOLNIR's own, cooked into pakchunk984-MJOLNIRUI
-- (unreal/MJOLNIRMaterials/Scripts/build_mjolnir_ui.py, docs/custom_ui.md):
-- layout only, filled from here.
--
-- Everything comes from the simulation's incidents, which reach the game
-- state's incident handler with the cause and effect players' absolute
-- indices (docs/multiplayer_hud.md): `Kill`, `suicide` and `death` for the
-- feed and the tallies, `respawn_tick` for the countdown, `flag_scored` for
-- Capture the Flag. Scores follow the variants MJOLNIR writes
-- (crates/blam-megalo): Slayer gives a point per kill of another player,
-- CTF a point to the team per capture. The hook only queues; the work runs
-- in this mod's own game-thread poll, as the loader's event sounds do.
--
-- On the host of a public game the same incidents, with where the players
-- stood, become the match's record for the hub (Scripts/matchlog.lua,
-- docs/match_stats.md).

local function modDirectory()
    local source = debug.getinfo(1, "S").source or ""
    local root = source:gsub("^@", ""):gsub("/", "\\")
    for _ = 1, 2 do
        root = root:match("^(.*)\\[^\\]*$") or root
    end
    return root
end

local MOD_DIR = modDirectory()
local L = dofile(MOD_DIR .. "\\Scripts\\Locale.lua").install(MOD_DIR)
local Scoreboard = dofile(MOD_DIR .. "\\Scripts\\scoreboard.lua")
local publishPresence = dofile(MOD_DIR .. "\\Scripts\\presence_snapshot.lua").new(MOD_DIR)
local Variant = dofile(MOD_DIR .. "\\Scripts\\variant.lua")
local BuildLine = dofile(MOD_DIR .. "\\Scripts\\buildline.lua")
local MatchLog = dofile(MOD_DIR .. "\\Scripts\\matchlog.lua")
local HubNames = dofile(MOD_DIR .. "\\Scripts\\hubnames.lua")
local PlayerText = dofile(MOD_DIR .. "\\Scripts\\player_text.lua")
local Rows = dofile(MOD_DIR .. "\\Scripts\\feed.lua")
local HudView = dofile(MOD_DIR .. "\\Scripts\\marker_view.lua").new(
    MOD_DIR .. "\\native\\mjolnir_frame_times.dll", package and package.loadlib)
Rows.bindWidgets, Rows.moveWidgets = HudView.bindWidgets, HudView.moveWidgets
local Pve = dofile(MOD_DIR .. "\\Scripts\\pve.lua")
local Settings = dofile(MOD_DIR .. "\\Scripts\\ModSettings.lua")
local Anim = dofile(MOD_DIR .. "\\Scripts\\anim.lua")
local Icons = dofile(MOD_DIR .. "\\Scripts\\hudicons.lua")
local Relay = dofile(MOD_DIR .. "\\Scripts\\relay.lua")
local Leave = dofile(MOD_DIR .. "\\Scripts\\leave.lua")
local Standings = dofile(MOD_DIR .. "\\Scripts\\standings.lua")
local Hitches = dofile(MOD_DIR .. "\\Scripts\\hitches.lua")
local Bench = dofile(MOD_DIR .. "\\Scripts\\bench.lua")
local Chat = dofile(MOD_DIR .. "\\Scripts\\chat.lua")
local TacticalMap = dofile(MOD_DIR .. "\\Scripts\\tactical_map.lua")
local Tactical
local Podium    -- the match's best three, at its end (set up at the end of this file)
local Bots = dofile(MOD_DIR .. "\\Scripts\\bots.lua")
local Bipeds = dofile(MOD_DIR .. "\\Scripts\\bipeds.lua")
local Split = dofile(MOD_DIR .. "\\Scripts\\split_hud.lua")
Split.resident = Icons.resident
local Roster = dofile(MOD_DIR .. "\\Scripts\\roster.lua")
local Medals = dofile(MOD_DIR .. "\\Scripts\\medals.lua")
HubNames.init({ modsDir = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR })
local LOADER_DIR = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLevelLoader"
do
    local ok, modes = pcall(dofile, LOADER_DIR .. "\\Scripts\\mode_descriptors.lua")
    if ok and type(modes) == "table" then Scoreboard.registerModes(modes) end
end

local function Log(msg)
    print("[MJOLNIR Hud] " .. tostring(msg) .. "\n")
end
local retainUIClass = dofile(MOD_DIR .. "\\Scripts\\class_lifetime.lua").new({
    "WBP_MJOLNIRKillFeed", "WBP_MJOLNIRScoreboard", "WBP_MJOLNIRChat", "WBP_MJOLNIRTacticalMap",
    "WBP_MJOLNIRWarfareZones", "WBP_MJOLNIRPodium",
}, Log)
-- Every biped actor from here on, before any map makes its pools: the bots and
-- findBipeds read them without walking the object array (Scripts/bipeds.lua).
Bipeds.arm(Log)
Bots.init(MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR, Log, Bipeds)
-- Every player's place from the simulation, through MJOLNIRLobby's DLL
-- (Scripts/roster.lua): the markers read it in place of actors when it is there.
local PlayerRoster = Roster.new((MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll",
    package and package.loadlib, Log)
-- Medals: which incidents are medals, what hides what and how each is shown
-- are decided in the same DLL (Scripts/medals.lua, native/lobby/medals_core.h).
local MedalBook = Medals.new((MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll",
    package and package.loadlib, Log)
Relay.isMedal = MedalBook.known
-- Over a lobby bot, a client's own copy of a medal names nobody and the host's
-- the bot's seat. For a medal that counts either way the two are one.
Relay.victim = function(inc)
    return Bots.isBot(inc.effect) and MedalBook.victimless(inc.name) and -1 or inc.effect
end
-- The local player's medals come up in the game's own row, not in a callout
-- of ours: awarded there by the game, or handed to it (Scripts/native_medals.lua).
MedalBook.native = dofile(MOD_DIR .. "\\Scripts\\native_medals.lua").new({
    resident = Icons.resident,
    log = Log, row = Icons.medalRow, ours = MedalBook.known, bot = function(actor) return Bots.seatOf(actor) end,
})
-- The parts of the game's own HUD that our matches use as Firefight does.
local GameHud = { place = dofile(MOD_DIR .. "\\Scripts\\map_line.lua") }
GameHud.place.bind((MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll",
    package and package.loadlib)

--- The match log must never break the HUD: a failure in it is logged, and
--- the feed, the board and the end of the match go on.
local function logSafely(what, fn, ...)
    local ok, err = pcall(fn, ...)
    if not ok then Log("match log " .. what .. ": " .. tostring(err)) end
end

local UI_ROOT = "/Game/MJOLNIR/UI/"
local FEED_CLASS = UI_ROOT .. "WBP_MJOLNIRKillFeed.WBP_MJOLNIRKillFeed_C"
local BOARD_CLASS = UI_ROOT .. "WBP_MJOLNIRScoreboard.WBP_MJOLNIRScoreboard_C"
local INCIDENT_EVENT = "/Game/Blueprints/BPC_MeteoriteIncidentHandlerComponent.BPC_MeteoriteIncidentHandlerComponent_C:OnIncident_Event"

local POLL_MS = 100
--- The end of a match: the final standings stay up this long before the host
--- takes the fireteam back to the lobby (docs/multiplayer_postgame.md). Where
--- the podium stands in for them it has its own length (Scripts/podium.lua).
local FINAL_SECONDS = 7
-- CU5's Game Over line lasts 1.25 seconds. Leave room for the guest's
-- incident and HUD poll before seamless travel stops playback on both PCs.
local GAME_OVER_SECONDS = 2
--- The menu, reached by a seamless server travel: the fireteam clients follow
--- the host still connected. The game's own return at a game's end sends
--- each client to its own menu, out of the fireteam.
local LOBBY_TRAVEL = "servertravel /Game/Levels/UI/Frontend/Frontend"
local RESULTS_FILE = MOD_DIR .. "\\last_match.txt"
local SCORE_ROWS = 19    -- 16 players plus Red, Blue and unassigned headings
local ScoreStrip = {
    fit = dofile(MOD_DIR .. "\\Scripts\\text_fit.lua"),
    track = 218,  -- SCORE_TRACK minus both SCORE_INSETs in build_mjolnir_ui.py
    compactTrack = 221,  -- earlier compact strip, 1.5 unit rim
    oldTrack = 320,
    -- The translucent energy sits over a blue lens. Give it a deeper
    -- team colour while keeping the lighter label readable over terrain.
    energy = {
        Red = { R = 1, G = 0.095, B = 0.12, A = 1 },
        Blue = { R = 0.052, G = 0.39, B = 1, A = 1 },
        Left = { R = 0.095, G = 0.74, B = 1, A = 1 },
        Right = { R = 1, G = 0.60, B = 0.14, A = 1 },
    },
    ffa = {
        Left = { R = 0.36, G = 0.80, B = 1, A = 1 },
        Right = { R = 1, G = 0.80, B = 0.35, A = 1 },
    },
}

local SoftKillBanner = dofile(MOD_DIR .. "\\Scripts\\soft_kill.lua").new((MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll",
    package and package.loadlib, Log, { fit = ScoreStrip.fit, resident = Icons.resident })
do
    local mods = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR
    local hasType, hudType = pcall(dofile, mods .. "\\MJOLNIRCore\\Scripts\\HudType.lua")
    if hasType then ScoreStrip.fit.type = hudType end
    local ok, blocks = pcall(dofile, mods .. "\\MJOLNIRCore\\Scripts\\VoiceBlocks.lua")
    GameHud.mutes = dofile(MOD_DIR .. "\\Scripts\\voice_controls.lua").new(
        ok and blocks.new(rawget(_G, "ModRef")) or nil, function() GameHud.voice.changed() end)
end
GameHud.voice = dofile(MOD_DIR .. "\\Scripts\\voice.lua").new({
    dll = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll",
    loadlib = package and package.loadlib, mutes = GameHud.mutes, now = os.clock, log = Log, hub = HubNames.of,
    display = PlayerText.display, avatar = HubNames.avatar,
    view = dofile(MOD_DIR .. "\\Scripts\\voice_view.lua").new(Icons, ScoreStrip.fit),
})

--- The local player's absolute index: 0 on the host, the joiner's own slot on
--- a fireteam client. Refreshed each tick from the local controller's
--- BlamPlayerStateComponent (refreshLocalPlayer).
local LOCAL_PLAYER = 0
local presencePlayerKnown = false

-- ESlateVisibility
local VISIBLE = 3        -- HitTestInvisible: drawn, never takes the mouse
local COLLAPSED = 1

local MODES = Scoreboard.modes

local TEAM_NAMES = { [0] = "Red", [1] = "Blue" }

local WHITE = { R = 1, G = 1, B = 1, A = 1 }
local YOU = { R = 1.0, G = 0.85, B = 0.35, A = 1 }       -- lines that name the local player
local ROW_EVEN = { R = 1, G = 1, B = 1, A = 0.06 }
local ROW_ODD = { R = 1, G = 1, B = 1, A = 0.02 }
local ROW_YOU = { R = 1.0, G = 0.85, B = 0.35, A = 0.18 }
local TEAM_COLORS = {
    Red = { R = 1, G = 0.32, B = 0.28, A = 1 },
    Blue = { R = 0.3, G = 0.65, B = 1, A = 1 },
    Covenant = { R = 0.72, G = 0.36, B = 1, A = 1 },
    Unassigned = { R = 0.5, G = 0.66, B = 0.74, A = 1 },
}
-- The feed's colours (Scripts/feed.lua): names, the words of an event line,
-- and the glyphs.
local FEED = {
    name = { R = 0.92, G = 0.95, B = 1, A = 1 },
    words = { R = 0.64, G = 0.75, B = 0.84, A = 1 },
    headshot = { R = 1.0, G = 0.44, B = 0.32, A = 1 },
    joined = { R = 0.48, G = 0.90, B = 0.58, A = 1 },
    kicked = { R = 1.0, G = 0.40, B = 0.34, A = 1 },
    medal = { R = 1.0, G = 0.80, B = 0.35, A = 1 },
    spree = { R = 1.0, G = 0.56, B = 0.24, A = 1 },
    blood = { R = 0.95, G = 0.26, B = 0.24, A = 1 },
}
Pve.init(Icons, FEED, YOU, MOD_DIR)

--------------------------------------------------------------------------------
-- Helpers
--------------------------------------------------------------------------------

local function readFile(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local data = f:read("*a")
    f:close()
    return data
end

--- What the match marks in the world: the hill, the next flag, the Juggernaut, the flags.
local warfareDll = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native\\mjolnir_lobby.dll"
local WarfareSnapshot = package and package.loadlib and package.loadlib(warfareDll, "mjolnir_warfare_snapshot") or nil
-- Pelican Warfare jumps (filled in after the match helpers, below).
local WarfareJump = {}
-- Pelican Warfare zones: the zone bars in the top left and the capture lines in
-- the feed (filled in with the tactical map, below).
local WarfareSites = {}
-- Pelican Warfare's voice (warfare_voice.lua): the waves' catalogue and the
-- engine calls it plays them with. A line plays at the dialogue slider, as the
-- loader's announcer does (MJOLNIRLevelLoader gameVolume).
local VoiceSettings = nil
local okVoiceLines, VoiceLines = pcall(dofile, MOD_DIR .. "\\Scripts\\warfare_voice_lines.lua")
local VoiceIO = {
    lines = okVoiceLines and type(VoiceLines) == "table" and VoiceLines or {},
    load = function(path)
        local ksl = Icons.system()
        local wave = ksl:LoadAsset_Blocking(ksl:Conv_SoftObjPathToSoftObjRef(ksl:MakeSoftObjectPath(path)))
        if wave and wave:IsValid() then return wave end
        return nil
    end,
    -- SpawnSound2D rather than PlaySound2D: its component can be stopped
    -- when a more urgent line cuts in.
    spawn = function(wave, volume, pc)
        local statics = Icons.resident("/Script/Engine.Default__GameplayStatics")
        return statics:SpawnSound2D(pc, wave, volume, 1.0, 0.0, nil, false, true)
    end,
    stop = function(component) if component and component:IsValid() then component:Stop() end end,
    volume = function()
        local ok, v = pcall(function()
            if not (VoiceSettings and VoiceSettings:IsValid()) then
                VoiceSettings = Icons.resident("/Script/Engine.Default__GameUserSettings"):GetGameUserSettings()
            end
            return VoiceSettings.VolumeMaster * VoiceSettings.VolumeVODialog
        end)
        if ok and type(v) == "number" and v == v then return math.max(0, math.min(1, v)) end
        return 1
    end,
    log = function(text) Log(text) end,
    -- Shared with MJOLNIRLevelLoader's announcer queue (announcer.lua): the
    -- os.clock time until which a voice is speaking, so the two take turns.
    floor = function()
        local ok, v = pcall(function() return rawget(_G, "ModRef"):GetSharedVariable("MJOLNIR.voiceUntil") end)
        return ok and tonumber(v) or 0
    end,
    setFloor = function(t)
        pcall(function() rawget(_G, "ModRef"):SetSharedVariable("MJOLNIR.voiceUntil", tostring(t)) end)
    end,
}
local Markers = dofile(MOD_DIR .. "\\Scripts\\markers.lua").new({
    onHud = Split.remember,
    observe = Bipeds.observe,
    resident = Icons.resident,
    transforms = HudView,
    fit = ScoreStrip.fit,
    Hill = dofile(MOD_DIR .. "\\Scripts\\hill.lua"),
    Waypoint = dofile(MOD_DIR .. "\\Scripts\\waypoint.lua"),
    Race = dofile(MOD_DIR .. "\\Scripts\\race.lua"),
    Juggernaut = dofile(MOD_DIR .. "\\Scripts\\juggernaut.lua"),
    FlagMark = dofile(MOD_DIR .. "\\Scripts\\flagmark.lua"),
    OddballGrip = dofile(MOD_DIR .. "\\Scripts\\oddball_grip.lua"),
    FlagPose = dofile(MOD_DIR .. "\\Scripts\\flag_pose.lua"),
    Warfare = dofile(MOD_DIR .. "\\Scripts\\warfare.lua"),
    Canopy = dofile(MOD_DIR .. "\\Scripts\\warfare_canopy.lua"),
    Grips = dofile(MOD_DIR .. "\\Scripts\\warfare_grips.lua"),
    WarfareInput = dofile(MOD_DIR .. "\\Scripts\\warfare_input.lua"),
    Instruments = dofile(MOD_DIR .. "\\Scripts\\warfare_instruments.lua"),
    WarfareCountdown = dofile(MOD_DIR .. "\\Scripts\\warfare_countdown.lua"),
    WarfareSpectate = dofile(MOD_DIR .. "\\Scripts\\warfare_spectate.lua"),
    WarfareVoice = dofile(MOD_DIR .. "\\Scripts\\warfare_voice.lua"),
    voiceIO = VoiceIO,
    flightControls = package.loadlib(warfareDll, "mjolnir_warfare_controls"),
    -- With the snapshot export every read is fresh: nothing to pump.
    pumpFlight = WarfareSnapshot and function() end or package.loadlib(warfareDll, "mjolnir_warfare_pump"),
    warfareJump = function(index) if WarfareJump.request then WarfareJump.request(index) end end,
    warfareJumped = function(index, team) if WarfareJump.jumped then WarfareJump.jumped(index, team) end end,
    warfareCanopy = function(index) if WarfareJump.chute then WarfareJump.chute(index) end end,
    warfareStage = function(index, stage) if WarfareJump.stage then WarfareJump.stage(index, stage) end end,
    warfareSite = function(i, owner, previous, site) if WarfareSites.changed then WarfareSites.changed(i, owner, previous, site) end end,
    flightBlocked = function() return Chat.inputActive() or (Tactical and Tactical.open) end,
    gamepad = function() return Chat.controls and Chat.controls.pad end,
    -- The snapshot straight from the lobby DLL (lua_channel.h); the file only
    -- for an older DLL. Opening the file right after the DLL rewrote it waited
    -- ~5 ms on Windows Defender's scan, ~50 ms of each second at the HUD's
    -- read rate (GTX 1080 Ti test PC, 2026-11-25).
    readWarfare = function()
        if WarfareSnapshot then
            local ok, text = pcall(WarfareSnapshot)
            if ok and type(text) == "string" then return text end
        end
        return readFile((MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR)
            .. "\\MJOLNIRLobby\\native\\warfare_state.txt")
    end,
    Board = Scoreboard,
    log = Log,
    Roster = PlayerRoster,
    readLevel = function(map)
        local root = MOD_DIR:match("^(.*)\\Mods\\[^\\]*$") or MOD_DIR
        return readFile(root .. "\\MJOLNIRMaps\\" .. map .. "\\level.json")
            or readFile(LOADER_DIR .. "\\levels\\" .. map .. ".json")
    end,
})

--- The first local player's controller, read through the engine: a few
--- property reads. It was FindAllOf("PlayerController"), which walks every
--- object in the game, ~20 ms on a converted map (200,000 objects,
--- 2026-10-02); twice a poll, ten polls a second, that alone was 400 ms of
--- every second of game thread. FindAllOf also returns the frontend's
--- controllers, left over in a map's world with no player (and listed
--- first), and a split-screen player's; the engine's first local player is
--- the one wanted.
local Engine = nil
local function playerController()
    if not (Engine and Engine:IsValid()) then
        Engine = FindFirstOf("GameEngine")
        if not (Engine and Engine:IsValid()) then return nil end
    end
    local ok, pc = pcall(function()
        return Engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
    end)
    if ok and pc and pc:IsValid() then return pc end
    return nil
end

local function now()
    return os.clock()
end

--- Where a slow tick's time went. `Steps.mark(name)` ends the step `name`
--- and starts the next. A tick over 50 ms lists its steps of 2 ms or more in
--- its "slow:" line: a host's first match tick held the game thread 1054 ms
--- (2026-12-02) and the line could not say why. It costs about 30 os.clock
--- calls a tick, at ten ticks a second. The names are constants and the
--- arrays are reused, so a tick makes no garbage.
local Steps = { names = {}, times = {}, n = 0, at = 0 }

function Steps.reset()
    Steps.n, Steps.at = 0, os.clock()
end

function Steps.mark(name)
    local t = os.clock()
    Steps.n = Steps.n + 1
    Steps.names[Steps.n], Steps.times[Steps.n] = name, t - Steps.at
    Steps.at = t
end

--- The steps of 2 ms or more, longest first: "feed widget 30 ms, chat 28 ms".
function Steps.summary()
    local order = {}
    for i = 1, Steps.n do
        if Steps.times[i] >= 0.002 then order[#order + 1] = i end
    end
    table.sort(order, function(a, b) return Steps.times[a] > Steps.times[b] end)
    local parts = {}
    for _, i in ipairs(order) do parts[#parts + 1] = string.format("%s %.0f ms", Steps.names[i], Steps.times[i] * 1000) end
    return #parts > 0 and table.concat(parts, ", ") or "no step over 2 ms"
end

local function refreshLocalPlayer()
    local ok, index = pcall(function()
        return playerController().PlayerState.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
    end)
    presencePlayerKnown = ok and type(index) == "number" and index >= 0 and index < Roster.SEATS and index % 1 == 0
    if presencePlayerKnown then LOCAL_PLAYER = index end
end

--- "World /Game/Levels/Halo1/Solo/BGL/BGL.BGL" -> "BGL".
local function scenarioOf(world)
    local ok, name = pcall(function() return world:GetFullName() end)
    if not ok or type(name) ~= "string" then return nil end
    local asset = name:match("%.([%w_]+)$")
    return asset and string.upper(asset) or nil
end

--- The match MJOLNIRLevelLoader started (running.txt), if any.
local function runningMatch()
    local raw = readFile(LOADER_DIR .. "\\running.txt")
    if not raw then return nil end
    local code, variant, title = raw:match("^([^\t]*)\t([^\t]*)\t([^\r\n]*)")
    if not code or code == "" then return nil end
    return { code = string.upper(code), variant = variant, title = title }
end

local function loadClass(path)
    local ok, cls = pcall(function()
        local ksl = Icons.system()
        return ksl:LoadClassAsset_Blocking(ksl:Conv_SoftClassPathToSoftClassRef(ksl:MakeSoftClassPath(path)))
    end)
    if ok and cls and cls:IsValid() then return retainUIClass(path, cls) end
    return nil
end

-- One costly one-time setup step a HUD tick: making a widget, hooking the
-- incident event (~18 ms), arming the name tag watch. A join's
-- first tick made the kill feed, the scoreboard and the chat at once, ~45 ms
-- of a 60 ms tick on PC 3 (2026-11-25), and a host's first match tick still
-- held 67 ms with the hook and the watch in it (2026-12-02). Every caller
-- tries again on a later tick when `take` says no.
local SetupBudget = { tick = 0, spent = -1 }

function SetupBudget.take()
    if SetupBudget.spent == SetupBudget.tick then return false end
    SetupBudget.spent = SetupBudget.tick
    return true
end

local function createWidget(path, zOrder, owner)
    if not SetupBudget.take() then return nil end
    Steps.mark("before a widget")
    local cls = loadClass(path)
    Steps.mark("widget class")
    local pc = owner or playerController()
    if not cls or not pc then return nil end
    local ok, w = pcall(function()
        local wbl = Icons.resident("/Script/UMG.Default__WidgetBlueprintLibrary")
        local created = wbl:Create(pc, cls, pc)
        Steps.mark("widget create")
        created:AddToViewport(zOrder)
        if owner then created:SetOwningPlayer(owner) end
        Steps.mark("widget to viewport")
        return created
    end)
    if ok and w and w:IsValid() then return w end
    return nil
end

--- Our widget classes, loaded (and kept: class_lifetime.lua) in the main
--- menu, one a poll, once a session. The kill feed's class, loaded first as
--- a host's match started, held the game thread 977 ms (2026-12-02): a
--- blocking load waits out the map's own loads in flight. In the menu, with
--- nothing loading, it took 3 ms. The menu gets PRELOAD_SETTLE seconds for its
--- own loads first. A class not loaded here loads with its widget, as before.
--- The podium's stage follows, a piece a poll.
local PRELOAD = { "WBP_MJOLNIRKillFeed", "WBP_MJOLNIRScoreboard", "WBP_MJOLNIRChat", "WBP_MJOLNIRWarfareZones",
    "WBP_MJOLNIRTacticalMap", "WBP_MJOLNIRPodium" }
local PRELOAD_SETTLE = 5
local Preload = { done = 0, loaded = 0, menuSince = nil }

local function preloadClasses(code, pc)
    if Preload.over then return end
    if code ~= "FRONTEND" then
        Preload.menuSince = nil
        return
    end
    Preload.menuSince = Preload.menuSince or now()
    if now() - Preload.menuSince < PRELOAD_SETTLE then return end
    -- Resolve the language library here. A match still reads the live
    -- setting on entry, including when the player skips this preload.
    if Preload.done == 0 then L.refresh() end
    Preload.done = Preload.done + 1
    if Preload.done == #PRELOAD + 1 then
        Markers.preload()
        return
    elseif Preload.done > #PRELOAD then
        local started = os.clock()
        local more, trouble = Podium.preload(pc)
        Preload.over, Preload.trouble = not more, trouble
        Preload.stage = (Preload.stage or 0) + (os.clock() - started)
        if Preload.over then Log(string.format("podium: %s, %.0f ms", Podium.state(), Preload.stage * 1000)) end
        return
    end
    local name = PRELOAD[Preload.done]
    local started = os.clock()
    if loadClass(UI_ROOT .. name .. "." .. name .. "_C") then Preload.loaded = Preload.loaded + 1 end
    Preload.took = (Preload.took or 0) + (os.clock() - started)
    if Preload.done == #PRELOAD then
        Log(string.format("widget classes loaded in the menu: %d of %d, %.0f ms", Preload.loaded, #PRELOAD,
            Preload.took * 1000))
    end
end

local function setText(block, text)
    return pcall(function() block:SetText(FText(text)) end)
end

local function setVisible(w, visible)
    return pcall(function() w:SetVisibility(visible and VISIBLE or COLLAPSED) end)
end

--- A stored biped may be gone: a dead or departed player's body is destroyed
--- and freed, and reading through its handle is an access violation pcall
--- cannot catch (crash 2026-10-17, BGL, after a player dropped).
local function bipedTeam(actor)
    if not actor then return nil end
    local okV, valid = pcall(function() return actor:IsValid() end)
    if not (okV and valid) then return nil end
    local ok, team = pcall(function()
        return actor.BlamGameTeam:GetGameTeamString():ToString():match("EBlamMultiplayerTeam::(%a+)")
    end)
    return ok and Scoreboard.team(team) or nil
end

--------------------------------------------------------------------------------
-- The match
--------------------------------------------------------------------------------

--- The match in progress: { code, variant, title, mode, players = { [index] =
--- stats }, feed (Scripts/feed.lua), anim (Scripts/anim.lua), deaths =
--- { {victim, at, damage} }, teams = { [0] = n, [1] = n }, respawnTicks, dead }, or nil.
local Match = nil

--- Each seat's team as the host told it (Relay.TEAMS), on a fireteam client;
--- kept until this machine's match ends (it can arrive while the map loads).
--- A client's own reads of Unreal's team component show what its player
--- record asked for, which is not always the team (#347, #349), so the
--- host's word wins.
local HeardTeams = nil

local function heardTeam(index)
    return Match and not Match.host and HeardTeams and HeardTeams[index] or nil
end

--- A team read on this machine, for player `p`: the host's, on a client
--- that has heard it.
local function setTeam(p, team)
    p.team = heardTeam(p.index) or team or p.team
end

--- The heard teams onto the seats known now (a seat not known yet takes its
--- team as it arrives, through setTeam). True when one changed.
local function applyHeardTeams()
    if not (Match and HeardTeams) or Match.host or Match.over then return false end
    local changed = false
    for seat, side in pairs(HeardTeams) do
        local p = Match.players[seat]
        if p and not p.left and p.team ~= side then
            p.team = side
            changed = true
        end
    end
    return changed
end

--- The player controlling a biped actor, or nil (MJOLNIRLevelLoader's
--- kill_floor.lua asks the same way).
local function controllerOf(actor)
    local index
    pcall(function()
        if not actor:IsValid() then return end
        local unit = Bipeds.unitOf(actor)
        if not (unit and unit:IsValid() and unit:IsControlledByAnyPlayer()) then return end
        local datum = unit:GetControllingPlayerDatumIndex()
        if type(datum) == "number" and datum ~= -1 then index = math.floor(datum % 65536) end
    end)
    return index
end

--- Players' bipeds, where no incident named them. The hill and the
--- Juggernaut's marker (Scripts/markers.lua) read another player from their
--- biped, because their pawn sits at the world's origin on this machine. A
--- fireteam client hears other players' spawns only from the host's relay,
--- which can't carry an actor, so it had none: no contested hill and no
--- Juggernaut marker on a client, and in a team game no team for anyone,
--- itself included, until they died (two PCs, 2026-11-07). A pawn's own
--- GetBlamObjectActor is no way round it: for another player's pawn it
--- returns a pointer that is no object, unsafe to read (a joiner crashed
--- while the HUD called it every second).
---
--- The biped actors come from Scripts/bipeds.lua, which has seen every one
--- made since the mod loaded, so a search only asks the known actors who
--- controls them. They were found with FindAllOf (about 23 ms a class; one
--- search after a joiner's respawn held a frame 89 ms), once a match and again
--- every 2 s while no Spartan had been seen. That is still the way, once a
--- match, if the watch could not be armed.
local PLAYER_BIPEDS = { "BP_SpartansBipedActor_C", "BP_EliteBipedActor_C" }

local function findBipeds()
    local CHECK_EVERY, FIND_EVERY = 0.5, 2
    local mode = Match and Match.mode
    if not mode then return end
    -- The markers need where each player is all the time; a team game's board
    -- needs each player's team once (a client's board put every other player
    -- under AWAITING ASSIGNMENT, two PCs, 2026-11-07), and a team is read from
    -- the biped (refreshNames).
    local where = mode.family == "king" or mode.family == "juggernaut" or mode.family == "warfare"
    if not (where or mode.teams) then return end
    local t = now()
    if t < (Match.nextBipedCheck or 0) then return end
    Match.nextBipedCheck = t + CHECK_EVERY
    if t < (Match.nextBipedFind or 0) then return end
    local missing = false
    for index, p in pairs(Match.players) do
        if p.name and not p.left and not p.bot and not p.dead then
            local needBiped = mode.family == "warfare" or (where and index ~= LOCAL_PLAYER)
            if (needBiped and not (p.biped and controllerOf(p.biped) == index)) or (mode.teams and not p.team) then
                missing = true
                break
            end
        end
    end
    if not missing then return end
    Match.nextBipedFind = t + FIND_EVERY
    if not Bipeds.armed() and not Match.bipedsFound then
        Match.bipedsFound = true
        for _, class in ipairs(PLAYER_BIPEDS) do Bipeds.scan(class) end
    end
    for _, class in ipairs(PLAYER_BIPEDS) do
        local set = Bipeds.of(class)
        for address, actor in pairs(set) do
            local okV, valid = pcall(function() return actor:IsValid() end)
            if not (okV and valid) then
                set[address] = nil
            else
                local index = controllerOf(actor)
                local p = index and Match.players[index]
                if p and not p.bot then p.biped = actor end
            end
        end
    end
end
local Feed = nil
local Board = nil
local Queue = {}
local incidentHooked = false
local lastWorld = nil
local nextRunningCheck = 0
local boardShown = false
local HudHidden = false
local boardDirty = true
local nextRosterRefresh = 0

local function stats(index)
    local p = Match.players[index]
    if not p then
        p = Standings.player(index)
        Match.players[index] = p
    end
    return p
end

local function arrive(index)
    local p = stats(index)
    if p.left then p = Standings.arrive(Match, p, now()) end
    return p
end

--- The seat of player state `ps`: what its player and the host agreed on
--- (Scripts/standings.lua), else what the state says.
function Standings.stateSeat(ps)
    local index = ps.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
    local ok, id = pcall(function() return ps:GetPlayerId() end)
    if not ok or type(id) ~= "number" or id < 0 then id = nil end
    return Standings.seatOf(Match and Match.seats, id, index), id
end

local function departure(inc)
    if inc.name == "player_quit" then return inc.cause end
    if inc.name == "player_booted_player" then return inc.effect end
end

--- Player names, by absolute index, from the game state's player states
--- (each BlamPlayerState's BlamPlayerStateComponent carries the index).
local function refreshNames()
    if not Match or Match.leaving or Match.over then return end
    local pc = playerController()
    if not pc then return end
    if Match.second then pcall(Split.fit, Match.second, pc, Feed) end
    pcall(function()
        -- A joining PlayerState can briefly claim a seat already in use
        -- (often index 0). Only unique assignments can settle a name. Keep
        -- the last confirmed owner on a conflict until the next refresh.
        local players = pc:GetWorld().GameState.PlayerArray
        local guest
        if Match.second then
            local ok, address = pcall(Split.resolve, Match.second, Split.controller(Engine), PlayerRoster, LOCAL_PLAYER, Roster.SEATS)
            if ok then guest = address end
        end
        -- PlayerArray can be ahead of the incident queue. Keep the old
        -- owner for their last kills and their leave, even in a batch
        -- containing both the quit and the next player's spawn.
        local pending, leaving = Match.draining or Queue, {}
        for i = Match.cursor or 1, #pending do
            local index = departure(pending[i])
            if index then leaving[index] = true end
        end
        local roster, t = PlayerRoster.read(), now()
        local states, addresses, positions, ids = {}, {}, {}, {}
        players:ForEach(function(_, element)
            local ps = element:get()
            local okI, address, index, id = pcall(function()
                return ps:GetAddress(), Standings.stateSeat(ps)
            end)
            if okI and guest and guest == address then index = Match.second.index end
            if okI and type(index) == "number" and index >= 0 and index < Roster.SEATS and index % 1 == 0 then
                if address and address ~= 0 then positions[address] = index end
                states[index] = states[index] == nil and ps or false
                addresses[index], ids[index] = address, id
            end
        end)
        local entities = GameHud.voice.bind(states)
        for index = 0, Roster.SEATS - 1 do
            local ps, p = states[index], Match.players[index]
            if leaving[index] then goto nextSeat end
            local seat = roster and roster.seats[index]
            if p and not ps then
                if ps == nil then -- a conflict is not a confirmed absence
                    if p.left then p.gone = true end
                    if p.previous then p.confirmAt = nil end
                end
                if not p.left and seat and seat.ownerRevision then
                    local bound = Standings.bind(Match, p, { ownerRevision = seat.ownerRevision }, t)
                    if bound ~= p then p, boardDirty = bound, true end
                end
            end
            -- A state may have reported its previous index for a poll.
            -- A move invalidates that binding even if its seat is now empty.
            -- Compare the state itself, since names can be shared.
            local movedTo = p and positions[p.stateAddress]
            if movedTo and movedTo ~= index and not p.left and not p.arriving then
                p = Standings.arrive(Match, p)
                boardDirty = true
            end
            -- A new PlayerState may be present before the rejoin incident.
            -- Until then keep the leaver's identity for the match record.
            if ps and not (p and p.left) then
                local okN, name = pcall(function() return ps:GetPlayerName():ToString() end)
                p = p or stats(index)
                if not okN or name == "" then name = nil end
                local localGuest = guest and guest == addresses[index]
                local hub = not localGuest and HubNames.of(name or p.name) or nil
                local before, oldName = p, p.name
                p = Standings.bind(Match, p, { name = name, playerId = ids[index], stateAddress = addresses[index],
                    salt = seat and seat.salt, ownerRevision = seat and seat.ownerRevision,
                    entity = entities[index], account = hub and hub.id }, t)
                if before ~= p or oldName ~= p.name then boardDirty = true end
                -- The hub account MJOLNIRLobby resolved for that name, shown
                -- in its place (docs/player_identity.md). p.name stays the
                -- in-game name: seats, claims and bans are keyed by it.
                if not p.name then hub = nil end
                p.display, p.userId, p.reports = hub and hub.name, hub and hub.id, hub and hub.reports
                p.guestNumber = localGuest and (not p.name or p.name:match("^%d+$")) and 2 or nil
                if p.guestNumber then p.display = "Player 2" end -- canonical for results and relays
                -- A spawn can precede our incident hook. Use the replicated
                -- pawn when it exposes a team, and retry the incident's biped
                -- while a new spawn is still acquiring its simulation team.
                -- A biped no incident named comes from findBipeds.
                -- Only while the biped is still this player's: actors are
                -- pooled, and a dead player's old one can carry another
                -- player's unit, of either team (#347).
                local okP, pawn = pcall(function() return ps:GetPawn() end)
                local own = p.biped and controllerOf(p.biped) == index and p.biped or nil
                setTeam(p, bipedTeam(own) or (okP and bipedTeam(pawn)) or nil)
            end
            ::nextSeat::
        end
    end)
end

--- A fireteam client asks its host for the bots' names (Relay.BOTS_ASK)
--- when it meets a bot seat it cannot name; a few times at most.
local function askBotNames()
    if not Match or Match.host or Match.botsHeard or Match.leaving then return end
    local t = now()
    if t < (Match.nextBotAsk or 0) or (Match.botAsks or 0) >= 5 then return end
    Match.nextBotAsk = t + 3
    Match.botAsks = (Match.botAsks or 0) + 1
    local pc = playerController()
    if pc then pcall(function() pc:ServerExecRPC(Relay.BOTS_ASK) end) end
end

local function nameOf(index, canonical)
    if type(index) ~= "number" or index < 0 then return nil end
    local p = stats(index)
    if not p.name and Bots.isBot(index) then askBotNames() end
    if not p.name then refreshNames(); p = stats(index) end
    if canonical then return p.display or p.name or ("Player " .. tostring(index + 1)) end
    return Scoreboard.playerName(p)
end

--- A name as the feed shows it: at most 22 characters.
local function short(name)
    name = PlayerText.display(name)
    if type(name) ~= "string" or #name <= 22 then return name end
    local chars = {}
    for ch in name:gmatch("[%z\1-\127\194-\244][\128-\191]*") do
        chars[#chars + 1] = ch
        if #chars > 22 then return table.concat(chars, "", 1, 20) .. "…" end
    end
    return name
end

--- A player's colour in the feed: the team's in team games, gold for the
--- local player in free for all, the rest near white.
local function nameColor(index, viewer)
    local p = Match.players[index]
    if Match.mode.teams and p and p.team and TEAM_COLORS[p.team] then return TEAM_COLORS[p.team] end
    if index == viewer then return YOU end
    return FEED.name
end

--- A player's hub avatar, as the scoreboard shows it: nil without a hub
--- account or before MJOLNIRLobby has cached the picture.
local function avatarOf(index)
    if Match.leaving then return nil end
    local p = type(index) == "number" and Match.players[index]
    if not (p and p.userId) then return nil end
    local ok, tex = pcall(HubNames.avatar, p.userId, playerController())
    return ok and tex or nil
end

--- A line in the feed (Scripts/feed.lua).
local function feedPush(entry)
    Split.push(Rows, Match, entry, now(), nameColor)
end

--- A line about one player: a glyph, the name, and what happened.
local function lineFor(index, glyph, glyphColor, words, wordsColor)
    return { glyph = glyph, glyphColor = glyphColor, leadIndex = index, lead = short(nameOf(index)), leadColor = nameColor(index, LOCAL_PLAYER),
        leadAvatar = avatarOf(index), tail = words, tailColor = wordsColor or FEED.words, accent = glyphColor, you = index == LOCAL_PLAYER }
end

local function eventLine(index, glyph, glyphColor, words, wordsColor)
    feedPush(lineFor(index, glyph, glyphColor, words, wordsColor))
end

local function score(p)
    return Scoreboard.score(p, Match.mode)
end

--------------------------------------------------------------------------------
-- Incidents
--------------------------------------------------------------------------------

local HANDLERS = {}

--- A kill: the killer, the weapon (the game's own silhouette, or one of our
--- glyphs), what made it special (a headshot ...), the victim.
HANDLERS.kill = function(inc)
    local killer, victim = inc.cause, inc.effect
    if type(victim) ~= "number" or victim < 0 then return end
    if killer == victim or type(killer) ~= "number" or killer < 0 then return end
    local teamOf = stats(killer).team
    local betrayal = Match.mode.teams and teamOf ~= nil and teamOf == stats(victim).team
    -- Team Slayer's script takes a point from a teammate's killer
    -- (blam_megalo Variant::team_slayer); the tallies do the same.
    local point = (betrayal and Match.variant == "team_slayer") and -1 or 1
    stats(killer).kills = stats(killer).kills + point
    stats(killer).rawKills = (stats(killer).rawKills or 0) + 1
    if Match.variant == "team_slayer" then
        Match.teamKills[#Match.teamKills + 1] = { earner = not teamOf and stats(killer) or nil, team = teamOf, points = point }
    end
    stats(victim).lastLine = inc.at
    local shown = Icons.forKill(inc.damage, inc.modifier)
    feedPush({
        leadIndex = killer, lead = short(nameOf(killer)), leadColor = nameColor(killer, LOCAL_PLAYER), leadAvatar = avatarOf(killer),
        weapon = shown.weapon, weaponGlyph = shown.glyph,
        mod = shown.mod, modColor = shown.mod == "Headshot" and FEED.headshot or nil,
        tailIndex = victim, tail = short(nameOf(victim)), tailColor = nameColor(victim, LOCAL_PLAYER), tailAvatar = avatarOf(victim),
        note = betrayal and L("hud.feed.betrayal", "BETRAYAL") or shown.note, noteColor = betrayal and FEED.kicked or FEED.words,
        accent = nameColor(killer, LOCAL_PLAYER), you = killer == LOCAL_PLAYER or victim == LOCAL_PLAYER,
        label = Icons.label(Icons.damageType(inc.damage)),
    })
    boardDirty = true
end

-- Count the base incident once, after the relay has removed duplicates.
-- The native medal queue handles the toast and can replace it with a
-- higher award. Neither that replacement nor an assist changes the score.
HANDLERS.assist = function(inc)
    local helper, victim = inc.cause, inc.effect
    if type(helper) ~= "number" or helper < 0 or helper == victim then return end
    if type(victim) ~= "number" or victim < 0 then return end
    local p = stats(helper)
    p.assists = (p.assists or 0) + 1
    boardDirty = true
end

HANDLERS.suicide = function(inc)
    local victim = inc.effect
    if type(victim) ~= "number" or victim < 0 then return end
    stats(victim).suicides = stats(victim).suicides + 1
    stats(victim).lastLine = inc.at
    -- Slayer's script takes a point for it, with no incident of its own, and
    -- walks players, so a bot loses nothing.
    if Match.mode.suicidePenalty and not Bots.isBot(victim) then
        stats(victim).kills = stats(victim).kills - 1
        if Match.mode.teams then
            local team = stats(victim).team
            Match.teamKills[#Match.teamKills + 1] = { earner = not team and stats(victim) or nil, team = team, points = -1 }
        end
    end
    eventLine(victim, "Skull", FEED.words, L("hud.feed.suicide", "committed suicide"))
    boardDirty = true
end

--- One rocket can straddle the DLL's 50 ms settlement cutoff and reach
--- the guest in two messages. Reuse the row and callout for a short
--- burst, upgrading their text without restarting either animation.
function MedalBook.mergeMultikill(award, rank, t, personal, title)
    for _, row in ipairs(Match.feed.entries) do
        if row.multiPlayer == award.cause and row.personal == personal and t - row.at <= 0.35 and t < row.leaveAt then
            if rank > row.multiRank then
                row.multiRank, row.tail, row.medal, row.fresh = rank, title, award.name, true
                if row.mirror then
                    row.mirror.tail, row.mirror.medal, row.mirror.fresh = row.tail, row.medal, true
                end
                if row.callout then
                    row.callout.title, row.callout.medal = L.upper(title), award.name
                    row.callout.fresh = true
                end
            end
            return true
        end
    end
    return false
end

--- Draw only. The session token keeps a personal award and a nearby
--- player multikill from upgrading one another. Credit stays in settle.
--- The local player's awards are in the game's own row, or go to it, the
--- best last: the row keeps the order they came in. Our callout in the
--- middle is for what that row cannot show (split screen, no art).
function MedalBook.announce(awards, personal)
    local counts, t = {}, now()
    local native = {}
    for n = #awards, 1, -1 do
        local a = awards[n]
        native[n] = a.show ~= Medals.HIDDEN and MedalBook.native.show(a.name, a.cause, a.effect)
    end
    for n, a in ipairs(awards) do
        local colour = FEED[a.colour] or FEED.medal
        if type(a.cause) == "number" and a.cause >= 0 then
            local rank = tonumber(a.name:match("^multikill_x(%d+)$"))
            local title = L.medal(a.name, a.title)
            if not rank or not MedalBook.mergeMultikill(a, rank, t, personal, title) then
                local callout
                local view = Split.view(Match, LOCAL_PLAYER, a.cause)
                if a.show ~= Medals.HIDDEN and not native[n] and view and (counts[view] or 0) < 3 then
                    callout = { title = L.upper(title), medal = a.name, glyph = a.glyph, color = colour }
                    counts[view] = (counts[view] or 0) + 1
                    Anim.callout(view.anim, callout, t)
                end
                -- A neutral plant already has the carrier's score line.
                -- Keep the medal and its toast without a second feed row.
                if a.show == Medals.FEED and not (a.name == "bomb_planted" and Match.mode.neutral == "bomb") then
                    local row = lineFor(a.cause, a.glyph, colour, title, colour)
                    row.medal, row.personal = a.name, personal
                    if personal then row.lead, row.leadColor, row.leadAvatar = L("hud.feed.personal", "You"), YOU, nil end
                    if rank then row.multiPlayer, row.multiRank, row.callout = a.cause, rank, callout end
                    Split.push(Rows, Match, row, t, nameColor)
                end
            end
        end
    end
end

--- The game's own "KILLED BY" panel, for each player on this PC.
GameHud.deaths = dofile(MOD_DIR .. "\\Scripts\\native_deaths.lua").new({
    log = Log,
    view = function(hud)
        if not Match or Match.over or Match.warfareEnd or Match.leaving then return nil end
        local guest = Match.second and Split.controller(Engine)
        return guest and guest.MyHUD:GetAddress() == hud:GetAddress() and Match.second or Match
    end,
    hidden = MedalBook.native.hidden,
    body = function(actor)
        local seat = Bots.ownerOf(actor) or controllerOf(actor)
        if seat then return seat end
        -- A dead player's body has nobody in control. On a joined PC only its
        -- own players' are known for certain: another's may be from long ago
        -- (findBipeds), and the game gives a body to someone else afterwards.
        for index, p in pairs(Match.players) do
            local sure = Match.host or Split.view(Match, LOCAL_PLAYER, index)
            if sure and p.biped and p.biped:GetAddress() == actor:GetAddress() then return index end
        end
    end,
    name = function(seat)
        local name, p = nameOf(seat), Match.players[seat]
        return (p.display or p.name) and short(name) or nil
    end,
})

HANDLERS.death = function(inc)
    local victim = inc.effect
    if type(victim) ~= "number" or victim < 0 then return end
    stats(victim).deaths = stats(victim).deaths + 1
    -- Dead on the scoreboard until the next spawn (#249).
    stats(victim).dead = true
    GameHud.voice.changed()
    Match.deaths[#Match.deaths + 1] = { victim = victim, player = stats(victim), cause = inc.cause, at = inc.at, damage = inc.damage }
    local view = Split.view(Match, LOCAL_PLAYER, victim)
    if view then
        view.dead = true
        view.respawnTicks = 0
        view.diedAt = inc.at
        view.lastRespawnTick = nil
        GameHud.deaths.heard(view, inc.cause)
    end
    boardDirty = true
end

HANDLERS.respawn_tick = function(inc)
    local view = Split.view(Match, LOCAL_PLAYER, inc.cause)
    if not view then return end
    view.respawnTicks = (view.respawnTicks or 0) + 1
    view.lastRespawnTick = inc.at
end

HANDLERS.respawn_final_tick = function(inc)
    local view = Split.view(Match, LOCAL_PLAYER, inc.cause)
    if not view then return end
    view.dead = false
end

--- The round clock (a time limit set in the host's game settings). The
--- engine counts it down but shows nothing, so the HUD keeps its own: from
--- the first spawn, which comes about a second before the round clock starts
--- (2026-10-04: spawn 00:05:58.8, round over 00:06:59.5 on a one-minute
--- limit), set right by the engine's own countdown incidents, and on a
--- fireteam client by the host's (see hookMatchLog).
local CLOCK_LAG = 0.8

local function clockFrom(remaining, at)
    if Match and (Match.mode.timeLimit or 0) > 0 then Match.clockEnd = (at or now()) + remaining end
end

HANDLERS["30_seconds_remaining"] = function(inc) clockFrom(30, inc.at) end
HANDLERS["10_seconds_remaining"] = function(inc) clockFrom(10, inc.at) end

-- Objectives send the simulation's absolute total each time a player scores.
-- Repeated or delayed relay snapshots cannot award points twice. Each game
-- type family has its incident (Scoreboard.modes `snapshot`); a family's own
-- is the only one that counts, as the same incident means other things too.
local function scoreSnapshot(inc)
    if Match.mode.snapshot ~= inc.name or type(inc.cause) ~= "number" or inc.cause < 0
        or type(inc.value) ~= "number" or inc.value <= 0 then return end
    local p = stats(inc.cause)
    p.objectiveScore = math.max(p.objectiveScore or 0, inc.value)
    boardDirty = true
end
for _, mode in pairs(MODES) do
    if mode.snapshot then HANDLERS[mode.snapshot] = scoreSnapshot end
end

local function markerIncident(inc)
    return Markers.incident(Match, inc, LOCAL_PLAYER)
end
HANDLERS.hill_moved = markerIncident
HANDLERS.checkpoint_reached = markerIncident
HANDLERS.new_juggernaut = function(inc)
    if markerIncident(inc) then eventLine(inc.cause, "Medal", FEED.medal, Match.mode.holder.feed(), FEED.medal) end
end

HANDLERS.player_spawn = function(inc)
    Match.voiceStarted = true
    local view = Split.view(Match, LOCAL_PLAYER, inc.cause)
    if view then view.dead = false end
    -- A client can miss its own copy of a spawn. The host's brings no body, and
    -- the one from the last life may be somebody else's by now (KILLED BY).
    if view and inc.relayed then stats(inc.cause).biped = nil end
    if type(inc.cause) == "number" and inc.cause >= 0 then
        local p = arrive(inc.cause)
        p.dead, p.unseen = false, nil
    end
    if inc.cause == LOCAL_PLAYER and not Match.clockEnd then
        clockFrom((Match.mode.timeLimit or 0) * 60 + CLOCK_LAG, inc.at)
    end
    -- The spawn names the player's new biped, which knows its team.
    if type(inc.cause) == "number" and inc.cause >= 0 and inc.biped then
        stats(inc.cause).biped = inc.biped
        setTeam(stats(inc.cause), bipedTeam(inc.biped))
    end
    if Match.players[inc.cause] and Match.players[inc.cause].arriving then refreshNames() end
    boardDirty = true
end

--- A capture or a plant carries the conceding team. Only the neutral bomb
--- awards a point through bomb_planted (blam_megalo::ctf).
HANDLERS.flag_scored = function(inc)
    if (inc.name == "bomb_planted") ~= (Match.mode.neutral == "bomb") then return end
    if inc.value ~= 0 and inc.value ~= 1 then return end
    if type(inc.cause) == "number" and inc.cause >= 0 then
        stats(inc.cause).captures = stats(inc.cause).captures + 1
    end
    local scorer = (inc.value == 0) and 1 or 0
    Match.teams[scorer] = (Match.teams[scorer] or 0) + 1
    local words = inc.value == 0 and L("hud.feed.red_flag", "captured the Red flag")
        or L("hud.feed.blue_flag", "captured the Blue flag")
    if Match.mode.neutral == "flag" then words = L("hud.feed.neutral_flag", "captured the neutral flag") end
    if Match.mode.neutral == "bomb" then words = L("hud.feed.neutral_bomb", "delivered the neutral bomb") end
    if type(inc.cause) == "number" and inc.cause >= 0 then
        eventLine(inc.cause, "Flag", TEAM_COLORS[TEAM_NAMES[scorer]], words)
    else
        feedPush({ glyph = "Flag", glyphColor = TEAM_COLORS[TEAM_NAMES[scorer]], lead = Scoreboard.teamFeed(TEAM_NAMES[scorer]),
            leadColor = TEAM_COLORS[TEAM_NAMES[scorer]], tail = words, tailColor = FEED.words,
            accent = TEAM_COLORS[TEAM_NAMES[scorer]] })
    end
    boardDirty = true
end
HANDLERS.bomb_planted = HANDLERS.flag_scored

--- A joiner's hub account reaches the host a few seconds after the join
--- (its identity ticket, docs/player_identity.md), and every client a moment
--- later. Its "joined" line waits up to JOIN_WAIT seconds for it, so the
--- line names the account rather than the Steam or Xbox name.
local JOIN_WAIT = 8

HANDLERS.player_joined = function(inc)
    if type(inc.cause) ~= "number" or inc.cause < 0 then return end
    local p = arrive(inc.cause)
    setTeam(p, bipedTeam(inc.biped))
    if p.arriving then refreshNames() end
    Match.joins = Match.joins or {}
    Match.joins[#Match.joins + 1] = { index = inc.cause, at = now() }
    boardDirty = true
end

--- Each tick: the held "joined" lines whose account is known, or whose wait
--- is over.
local function announceJoins()
    local waiting = {}
    for _, j in ipairs(Match.joins or {}) do
        if stats(j.index).display or now() - j.at >= JOIN_WAIT then
            eventLine(j.index, "Joined", FEED.joined, L("hud.feed.joined", "joined the game"))
        else
            waiting[#waiting + 1] = j
        end
    end
    Match.joins = waiting
end

HANDLERS.player_rejoined = HANDLERS.player_joined

--- The end of the match. MJOLNIR's variants give a match one round of 31,
--- so the first `round_over` is the end (the game would reset the round in
--- place). `game_over` comes from a variant of one round, whose end the game
--- would follow with its own return to the menu. Every machine freezes its
--- tallies, writes them for the post-game screen and shows the podium, or the
--- final standings where there is none. Then the host takes the fireteam back
--- to the lobby with a seamless travel.
--- `at` is when it was, if that is known better than now.
local function finishMatch(how, at)
    if Match.over then return end
    at = at or now()
    -- The incident can beat the next 500 ms native publication. Give the
    -- final authoritative score a short presentation-only grace period.
    if Match.mode.family == "warfare" and not Match.warfareEnd and not Match.leaving then
        Match.warfareEnd = { how = how, since = at, at = now() + 1.5 }
        return
    end
    refreshNames()
    local parts = {}
    for index, p in pairs(Match.players) do
        parts[#parts + 1] = string.format("%s %d/%d", tostring(nameOf(index) or index), p.kills, p.deaths)
    end
    table.sort(parts)
    Log(how .. ": " .. (#parts > 0 and table.concat(parts, ", ") or "no players"))
    Scoreboard.sample(Match, now(), true)
    -- Pelican Warfare: the Covenant held every zone to the end (warfare.lua
    -- covenantWon), so neither team won whatever the score.
    local snapshot = Match.warfare and Match.warfare.snapshot
    if Match.mode.family == "warfare" and snapshot and snapshot.phase == 3 and snapshot.globals
        and snapshot.globals[5] == 0 and snapshot.sites and #snapshot.sites == 3
        and snapshot.sites[1].owner == 3 and snapshot.sites[2].owner == 3 and snapshot.sites[3].owner == 3 then
        Match.winnerId, Match.winnerTitle = "covenant", "THE COVENANT WIN"
    end
    -- `userId`: whose picture goes beside the title, kept now, as the seat can
    -- go to someone else while the standings are up. `native`: when the game
    -- itself ended the match, and so when it will leave.
    local outcome = Scoreboard.outcome(Match)
    Match.over = { at = now(), outcome = outcome, userId = outcome.userId,
        native = how == "game over" and (Match.warfareEnd and Match.warfareEnd.since or at) or nil }
    -- The match's id, which the post-game screen's reports cite: the host's
    -- own record's, or the one the host told this client.
    Match.logId = MatchLog.currentId() or Match.logId
    logSafely("finish", MatchLog.finish, Match, Scoreboard, LOCAL_PLAYER, how == "game over" and "game_over" or "round_over", now())
    local f = io.open(RESULTS_FILE, "w")
    if f then
        local results = Scoreboard.results(Match, LOCAL_PLAYER, os.time(), Match.logId)
        local written = f:write(results)
        local closed = f:close()
        -- Only a completed match in this process can claim CU5's automatic
        -- report. A recent last_match.txt on disk alone is ambiguous.
        if written and closed and Match.variant ~= "forge" and Match.variant ~= "theater" then
            local mod = rawget(_G, "ModRef")
            if mod then pcall(mod.SetSharedVariable, mod, "MJOLNIR.postgame", results:match("^[^\r\n]+")) end
        end
    end
    if Match.leaving then return end
    -- hold_match.txt beside this mod keeps a finished match where it is, so
    -- its game state can be read (tools/remote/blam-arena.py).
    local hold = io.open(MOD_DIR .. "\\hold_match.txt", "r")
    if hold then
        hold:close()
        Log("hold_match.txt: staying in the finished match")
    elseif Match.host then
        local delay = how == "game over" and GAME_OVER_SECONDS or FINAL_SECONDS
        Match.travelAt = math.min(math.max(now() + delay, Match.announcerUntil or 0), Podium.latest(Match))
    end
    Podium.begin(Match)
    boardDirty = true
end

HANDLERS.round_over = function() finishMatch("round over") end

--- With bots the host ends the match itself: Slayer's own script counts kills
--- of players only, so a score made on bots never ends the round.
local function botScoreReached()
    if not (Match and Match.host and Bots.active()) or Match.over then return false end
    local toWin = Match.mode.toWin or 0
    if toWin <= 0 then return false end
    if Match.mode.teams then
        for _, total in pairs(Scoreboard.totals(Match)) do
            if total >= toWin then return true end
        end
        return false
    end
    for _, p in pairs(Match.players) do
        if not p.left and score(p) >= toWin then return true end
    end
    return false
end
HANDLERS.game_over = function(inc) finishMatch("game over", inc.at) end

--- Why players left (Scripts/leave.lua): this match's record.
local function leaveState()
    Match.leave = Match.leave or Leave.new()
    return Match.leave
end

--- The held "left" lines whose reason is known, or whose wait is over. The
--- host tells its clients each reason it settles.
local function announceLeaves()
    for _, d in ipairs(Leave.due(leaveState(), now())) do
        local kicked = Leave.KICKS[d.why]
        local line = d.line
        line.glyph = kicked and "Kicked" or "Left"
        line.glyphColor = kicked and FEED.kicked or FEED.words
        line.accent = line.glyphColor
        line.tail = Leave.words(d.why)
        feedPush(line)
        if not d.host then
            Log(string.format("leave: seat %d %s", d.index, d.why and (d.why .. ", the host says") or "left (no word from the host)"))
        else
            Log(string.format("leave: seat %d %s", d.index, d.why or "left (its HUD does not say why)"))
            if d.why then
                local msg, kind = Leave.encode(d.index, d.why), FName("MJOLNIR")
                for _, other in ipairs(Relay.controllers()) do
                    pcall(function() other:ClientMessage(msg, kind, 0) end)
                end
            end
        end
    end
end

HANDLERS.player_quit = function(inc)
    if type(inc.cause) ~= "number" or inc.cause < 0 then return end
    if Bots.isBot(inc.cause) then
        eventLine(inc.cause, "Left", FEED.words, Leave.words())
    else
        -- The line waits for its reason (Scripts/leave.lua); its name and
        -- colour are taken now.
        Leave.quit(leaveState(), inc.cause, now(), Match.host == true, lineFor(inc.cause, "Left", FEED.words, Leave.words()),
            stats(inc.cause).name)
        announceLeaves()
    end
    stats(inc.cause).left = true
    GameHud.voice.changed()
    stats(inc.cause).biped = nil
    boardDirty = true
end

HANDLERS.player_booted_player = function(inc)
    if type(inc.effect) ~= "number" or inc.effect < 0 then return end
    eventLine(inc.effect, "Kicked", FEED.kicked, Leave.words("kicked"))
    stats(inc.effect).left = true
    GameHud.voice.changed()
    stats(inc.effect).biped = nil
    boardDirty = true
end

--- Where an incident's actor stands, as { X, Y, Z } in the world's space.
local function actorPosition(actor)
    if not (actor and actor:IsValid()) then return nil end
    local l = actor:K2_GetActorLocation()
    return { l.X, l.Y, l.Z }
end

--- Every incident, queued with what the handlers read. Reading the struct is
--- all the hook does; while the match log records (the host), that includes
--- where the cause's and the effect's objects stand at that moment.
local nextIncidentTry = 0
local function hookIncidents()
    if incidentHooked or now() < nextIncidentTry or not SetupBudget.take() then return end
    -- A try that fails waits a second, so the rest of the setup gets its ticks.
    nextIncidentTry = now() + 1
    incidentHooked = pcall(function()
        RegisterHook(INCIDENT_EVENT, function(_, incident)
            if #Queue >= 64 then
                MedalBook.native.incident()
                if Match and Match.pve then Match.pve.dropped = Match.pve.dropped + 1 end
                return
            end
            pcall(function()
                local i = incident:get()
                local entry = {
                    -- Lower-cased: the kill incident arrives as "Kill".
                    name = string.lower(i.Name:ToString()),
                    cause = i.CausePlayerAbsoluteIndex,
                    effect = i.EffectPlayerAbsoluteIndex,
                    value = i.CustomValue,
                    at = now(),
                }
                pcall(function() entry.modifier = i.DamageReportingInfo.Modifier end)
                pcall(function() entry.biped = i.CauseObjectActor end)
                pcall(function() entry.victimBiped = i.EffectObjectActor end)
                MedalBook.native.incident(entry.name, entry.cause, entry.effect, entry.victimBiped)
                pcall(function() entry.damage = i.DamageReportingInfo.Type.TagName:ToString() end)
                if Pve.enabled(Match, LOCAL_PLAYER, presencePlayerKnown) then
                    pcall(Pve.capture, Match.pve, entry, LOCAL_PLAYER, Bipeds)
                end
                if MatchLog.recording() then
                    pcall(function() entry.causePos = actorPosition(i.CauseObjectActor) end)
                    pcall(function() entry.effectPos = actorPosition(i.EffectObjectActor) end)
                end
                Queue[#Queue + 1] = entry
            end)
        end)
    end)
    if incidentHooked then Log("incident hook armed") end
end

--- What the simulation says differently for an AI: a player who kills a bot
--- raises `Kill` but no `death`, and a bot that kills a player raises the
--- player's `death` but no `Kill`.
local function botIncident(inc)
    if inc.name == "kill" and Bots.isBot(inc.effect) then
        local p = stats(inc.effect)
        p.deaths = p.deaths + 1
        p.dead = true
        Bots.died(inc.effect, now())
        boardDirty = true
    elseif inc.name == "death" and Bots.isBot(inc.cause) and type(inc.effect) == "number" and inc.effect >= 0 then
        HANDLERS.kill(inc)
    end
end

--- The bots' names to each fireteam player who has not had them yet: a new
--- name (a bot placed for the first time) or a player who just arrived.
local function syncBotNames()
    if not (Match and Match.host and Bots.active()) then return end
    local seats = Bots.seats()
    if #seats == 0 then return end
    local message = Relay.encodeBots(seats)
    pcall(Relay.syncBots, message, message)
end

--- In a team game, each human seat's team to each fireteam player who has
--- not had this roster (Relay.TEAMS): when one changes, and to a player who
--- just arrived. Once the relay has its controllers.
local function syncTeams()
    if not (Match and Match.host and Match.mode.teams and Match.relayArmed) then return end
    local teams = {}
    for index, p in pairs(Match.players) do
        if p.team and p.name and not p.left and not p.bot and not Bots.isBot(index) then teams[index] = p.team end
    end
    local message = Relay.encodeTeams(teams)
    if message then pcall(Relay.syncTeams, message) end
end

--- The seats whose player states are wrong, to everyone who has not had them.
function Standings.sync()
    if not (Match and Match.host and Match.relayArmed) then return end
    if next(Match.seats) == nil and not Match.seatsSent then return end
    Match.seatsSent = true
    pcall(Relay.syncSeats, Standings.encodeSeats(Match.seats))
end

--- Put the winning medals on the wire before the end marker. The
--- marker freezes both local and guest tallies in finishMatch.
function MedalBook.settle(outgoing, final)
    if Match.over then return end
    local t = now()
    local awards = MedalBook.take(t, final)
    for _, a in ipairs(awards) do
        -- Only presentation collapses. Keep all tiers in the report
        -- and in the relay, even when Overkill settles first.
        if Match.host and not Relay.raw(a.name) then
            outgoing[#outgoing + 1] = { name = a.name, cause = a.cause, effect = a.effect, value = 0 }
        end
        if type(a.cause) == "number" and a.cause >= 0 then
            local p = stats(a.cause)
            p.medals = p.medals or {}
            p.medals[a.name] = (p.medals[a.name] or 0) + 1
            -- CU5 speaks the earned tiers in order. On the guest a
            -- Killing Frenzy queued behind Overkill started 6.6 s after
            -- the shot. Give that burst time to finish before travel.
            local rank = tonumber(a.name:match("^multikill_x(%d+)$"))
            if rank and rank >= 4 and Match.host and not Bots.isBot(a.cause) then
                Match.announcerUntil = t + 10
            end
        end
    end
    if #awards > 0 then MedalBook.announce(awards) end
end

local function drain()
    local queued = Queue
    Queue = {}
    local outgoing = {}
    local held = {}
    local personal = #queued > 0 and Pve.enabled(Match, LOCAL_PLAYER, presencePlayerKnown)
        and { token = Match.pve.token, kills = {}, candidates = {} }
    local grace = Match and Match.host and Rows.DEATH_GRACE or Rows.DEATH_GRACE_CLIENT
    -- CU5 can raise Kill before multikill_xN and a spree for the same
    -- victim. Resolve the batch while its bipeds still have seats, before
    -- botIncident retires the first one. Unseated AI stay at -1 (#491).
    if #queued > 0 and Bots.active() then
        for _, inc in ipairs(queued) do
            if inc.cause == -1 then inc.cause = Bots.seatOf(inc.biped) or -1 end
            if inc.effect == -1 then inc.effect = Bots.seatOf(inc.victimBiped) or -1 end
            -- Team Slayer raises kill_betrayal instead of Kill for a
            -- player killing a friendly bot. The board counts a betrayal.
            if inc.name == "kill_betrayal" and Bots.isBot(inc.effect) then inc.name = "kill" end
        end
    end
    for i, inc in ipairs(queued) do
        if Match then Match.draining, Match.cursor = queued, i end
        if inc.standings then
            if Match and not Match.host and not Match.over then
                refreshNames()
                if not Standings.apply(Match, inc.standings, stats, now()) then
                    Match.standings.heard = false
                    goto continue
                end
                Standings.forgetOwn(Match.recent)
                MedalBook.reset()
                held = {}
                Match.standings.heard, Match.standings.seat = not inc.standings.pending, inc.standings.seat
                boardDirty = true
                Log(string.format("standings: the match so far from the host (%d player(s), %.0f s in)",
                    inc.standings.count, inc.standings.elapsed))
            end
            goto continue
        end
        -- Keep local observation data out of the relay, match log and medals.
        local observed = inc.pve
        inc.pve = nil
        -- A client's first bot line waits (3 s at most) for the bots' names.
        local unnamed = Match and not Match.host and not Match.leaving and not Match.botsHeard and inc.relayed
            and (Bots.isBot(inc.cause) or Bots.isBot(inc.effect)) and now() - (inc.at or 0) < 3
        if unnamed then
            askBotNames()
            held[#held + 1] = inc
            goto continue
        end
        -- A host never takes a relay: it only sends them, and a ClientMessage
        -- it calls on a client's controller runs on that client, not in its
        -- own hook. Anyone takes an incident once, from its handler or a
        -- relay (Scripts/relay.lua).
        local skip = not Match or (inc.relayed and Match.host)
        -- A client with bots in its match hears a bot's kills and deaths
        -- from the host by seat; its own copies name the AI as -1.
        if not skip and not inc.relayed and not Match.host and Match.botsHeard
            and (inc.name == "kill" or inc.name == "death") and (inc.cause == -1 or inc.effect == -1) then
            skip = true
        end
        if not skip and Relay.carried(inc.name) then
            skip = Relay.seen(Match.recent, inc)
            -- Which sources bring copies of what, once a match each: a
            -- playtest's log then shows how a client hears its incidents.
            if skip then
                local from = inc.source or (inc.relayed and "feed" or "own")
                local said = Match.recent.dropped or {}
                Match.recent.dropped = said
                if not said[inc.name .. "|" .. from] then
                    said[inc.name .. "|" .. from] = true
                    Log("relay: " .. inc.name .. " came again from " .. from .. " (one incident, taken once)")
                end
            end
            -- A queued award belongs to the player leaving this seat.
            if not skip and (inc.name == "round_over" or inc.name == "game_over" or departure(inc)) then
                MedalBook.settle(outgoing, true)
            end
            -- Tallies (including assists) cross as they come, other medals once settled.
            if not skip and not inc.relayed and Match.host and not Match.over
                and (Relay.raw(inc.name) or not MedalBook.known(inc.name)) then
                outgoing[#outgoing + 1] = inc
            end
        end
        -- A fireteam client can hear the host's relayed player_spawn (which
        -- carries no actor) before its own incident arrives: keep the local
        -- biped handle even when the duplicate incident itself is skipped.
        if not Match.over and not inc.relayed and inc.name == "player_spawn"
            and type(inc.cause) == "number" and inc.cause >= 0 and inc.biped then
            local p = arrive(inc.cause)
            p.biped = inc.biped
            setTeam(p, bipedTeam(inc.biped))
        end
        if not skip and not Match.over then
            local taken = MedalBook.add(inc)
            if personal and not taken and observed and observed.medal and observed.token == personal.token
                and not inc.relayed and inc.cause == LOCAL_PLAYER and inc.effect == -1 then
                observed.info = MedalBook.personalInfo(inc.name)
                if observed.info then personal.candidates[i] = observed end
            end
        end
        -- After the end the tallies are final: the round the game resets in
        -- place behind the standings must not score.
        if not skip and not Match.over and not inc.relayed then logSafely("incident", MatchLog.incident, inc) end
        local handler = not skip and not Match.over and HANDLERS[inc.name]
        if handler then
            for _, actor in ipairs({ { inc.cause, inc.biped }, { inc.effect, inc.victimBiped } }) do
                local index, biped = actor[1], actor[2]
                if type(index) == "number" and index >= 0 and biped then
                    local p = stats(index)
                    -- Join events can already carry the new player's side.
                    -- Keep the leaver's team until their row is set aside.
                    if not p.left and index ~= departure(inc) then setTeam(p, bipedTeam(biped)) end
                end
            end
            local ok, err = pcall(handler, inc)
            if not ok then Log("incident " .. inc.name .. ": " .. tostring(err)) end
        end
        if not skip and not Match.over then
            local ok, err = pcall(botIncident, inc)
            if not ok then Log("bots: " .. tostring(err)) end
        end
        if observed and not observed.medal and Pve.enabled(Match, LOCAL_PLAYER, presencePlayerKnown) then
            local ok, row, counted = pcall(Pve.observe, Match, observed, inc, LOCAL_PLAYER, grace, queued, i)
            if ok and counted and personal then personal.kills[i] = observed end
            if ok and row then feedPush(row) elseif not ok then Log("AI feed: " .. tostring(row)) end
        end
        ::continue::
    end
    for _, inc in ipairs(held) do Queue[#Queue + 1] = inc end
    if not Match then return end
    Match.draining, Match.cursor = nil, nil
    local won = botScoreReached()
    MedalBook.settle(outgoing, won)
    if personal and next(personal.candidates) and Pve.enabled(Match, LOCAL_PLAYER, presencePlayerKnown)
        and personal.token == Match.pve.token then
        local ok, awards = pcall(Pve.awards, queued, personal)
        if ok then MedalBook.announce(awards, personal.token) else Log("AI medals: " .. tostring(awards)) end
    end
    if won then
        finishMatch("round over")
        outgoing[#outgoing + 1] = { name = "round_over", cause = -1, effect = -1 }
    end
    if #outgoing > 0 then
        -- A joiner has the bots' names before the first line that needs them.
        syncBotNames()
        local ok, sent = pcall(Relay.send, outgoing)
        if not ok then
            Log("relay: " .. tostring(sent))
        elseif sent > 0 and not Match.relayed then
            Match.relayed = true
            Log("relay: the feed to " .. tostring(sent) .. " player(s)")
        end
    end
    -- Deaths no kill or suicide line explained: a fall, the guardians.
    local t = now()
    local keep = {}
    for _, d in ipairs(Match.deaths) do
        local p = stats(d.victim)
        local explained = p.lastLine and p.lastLine >= d.at - grace
        if p == d.player and not explained then
            if t - d.at >= grace then
                local kind = Icons.damageType(d.damage)
                local glyph, words = "Skull", L("hud.feed.died", "died")
                if kind == "FallingDamage" then
                    glyph, words = "Fall", L("hud.feed.fall", "fell to their death")
                elseif kind == "KnownGuardians" then
                    glyph, words = "Guardians", L("hud.feed.guardians", "was taken by the Guardians")
                elseif kind == "Teleporter" then
                    glyph, words = "Telefrag", L("hud.feed.telefrag", "was telefragged")
                end
                if d.pve and d.victim == LOCAL_PLAYER and Pve.enabled(Match, LOCAL_PLAYER, presencePlayerKnown)
                    and d.pve.token == Match.pve.token then
                    feedPush(Pve.death(Match.pve, d.pve))
                else
                    eventLine(d.victim, glyph, FEED.words, words)
                end
            else
                keep[#keep + 1] = d
            end
        end
    end
    Match.deaths = keep
end

--- What a fireteam client hears from its host: the feed's incidents
--- (Scripts/relay.lua), and the medals MJOLNIRLevelLoader relays for their
--- sounds (from a host whose HUD is older). drain takes each incident once.
--- The host's bot names (Relay.syncBots sends them once): kept until this
--- machine's match is up, which can be after the host sees it arrive.
local HeardBots, HeardSides = nil, nil
local StandingsHeard = {}

local function applyBotNames()
    if not (HeardBots and Match) or Match.host or Match.over then return end
    for seat, name in pairs(HeardBots) do
        local p = stats(seat)
        local side = HeardSides and HeardSides[seat]
        if p.name ~= name or (side and p.team ~= side) then
            p.name, p.bot = name, true
            -- A relayed line carries no biped to read a bot's side from.
            if side then p.team = side end
            boardDirty = true
        end
    end
    Match.botsHeard = true
end

local function relayed(text)
    if WarfareJump.heard and WarfareJump.heard(text) then return end
    if Podium.heard(text) then return end
    local teams = Relay.decodeTeams(text)
    if teams then
        -- Only the host sends these; never take one there.
        if Match and Match.host then return end
        HeardTeams = teams
        if applyHeardTeams() then boardDirty = true end
        return
    end
    local seats = Standings.decodeSeats(text)
    if seats then
        if Match and not Match.host then
            Match.seats = seats
            nextRosterRefresh = 0
        end
        return
    end
    local ours, snap = Standings.take(StandingsHeard, text)
    if ours then
        -- In its place among the incidents: those before it are in it.
        if snap and Match and not Match.host then
            Queue[#Queue + 1] = { name = "standings", cause = -1, effect = -1, at = now(), relayed = true, standings = snap }
        end
        return
    end
    local roster, sides = Relay.decodeBots(text)
    if roster then
        HeardBots, HeardSides = roster, sides
        applyBotNames()
        return
    end
    local batch = Relay.decode(text, now())
    if batch then
        for _, inc in ipairs(batch) do
            if #Queue < 64 then Queue[#Queue + 1] = inc end
        end
        return
    end
    local name, cause, value, effect = text:match("^MJOLNIR|event|([%w_]+)|(-?%d+)|(-?%d+)|(-?%d+)$")
    if not name or not MedalBook.known(name) or #Queue >= 64 then return end
    Queue[#Queue + 1] = { name = name, cause = tonumber(cause), value = tonumber(value), effect = tonumber(effect),
        at = now(), relayed = true, source = "sound" }
end

--------------------------------------------------------------------------------
-- Drawing
--------------------------------------------------------------------------------

--- The respawn countdown: RESPAWN IN over the seconds left, each new number
--- popping in; RESPAWNING before the first tick.
function ScoreStrip.respawn(view, widget)
    if not (widget and widget:IsValid()) then return end
    local t = now()
    -- A fireteam client does not always get the respawn's final tick or its
    -- spawn: the countdown stuck at "Respawn in 1" after the player was
    -- back (two PCs, 2026-10-02). The ticks are a second apart and the
    -- respawn takes five.
    if view.dead and ((view.lastRespawnTick and t - view.lastRespawnTick > 2.5) or
            (view.diedAt and t - view.diedAt > 10)) then
        view.dead = false
    end
    local count, label = "", ""
    if view.dead then
        local ticks = view.respawnTicks or 0
        if ticks > 0 then
            count, label = tostring(math.max(1, 4 - ticks)), L("hud.respawn", "RESPAWN IN")
        else
            label = L("hud.respawning", "RESPAWNING")
        end
    end
    if count == view.respawnShown and label == view.respawnLabel then return end
    local changed = label ~= view.respawnLabel
    view.respawnShown, view.respawnLabel = count, label
    if Match.legacyFeed then
        -- An older UI container: one line of text, as before.
        setText(widget.Respawn, label == "" and "" or (count == "" and L("hud.respawning_legacy", "Respawning")
            or L("hud.respawn_legacy", "Respawn in {count}", { count = count })))
        return
    end
    setVisible(widget.RespawnBox, label ~= "")
    setText(widget.RespawnLabel, label)
    setText(widget.Respawn, count)
    if changed and label ~= "" then
        -- Split.place magnifies the whole countdown by 1.6.
        ScoreStrip.fit.group(widget.RespawnLabel, Match.second and 1400 or 2240, 0.5, 0.5)
    end
    if count ~= "" then Anim.value(view.anim, "Respawn", count, t) end
end

--- One frame of everything that moves: the feed's rows, the medal callout,
--- the score bars and the numbers that pop. Run by the per-frame hook and by
--- the poll; every pose depends only on the time.
--- A UI container from before the feed's rows (an older CE runtime) has
--- six text lines, Line0..5: the lines go there as text, newest at the
--- bottom, and nothing moves.
local function drawLegacy(t)
    Rows.step(Match.feed, t)
    local entries = Match.feed.entries
    for i = 0, 5 do
        local e = entries[#entries - 5 + i]
        local text = ""
        if e then
            text = (e.lead or "") .. (e.label and ("  [" .. e.label .. "]  ") or " ") .. (e.tail or "")
        end
        setText(Feed["Line" .. i], text)
        pcall(function() Feed["Line" .. i]:SetColorAndOpacity({ SpecifiedColor = e and e.you and YOU or WHITE, ColorUseRule = 0 }) end)
    end
end

-- Each view owns one set of bound widget setters until setup replaces
-- the widget. Keep the scale vector too. A callout can hold still for
-- seconds, and only changes opacity during a small part of its animation.
function ScoreStrip.poseItem(view, widget, key, scale, alpha)
    local item = view.pose[key]
    if not item then
        local w = widget[key]
        item = { w = w, vector = {}, resize = w.SetRenderScale, fade = w.SetRenderOpacity }
        view.pose[key] = item
    end
    if item.vector.X ~= scale then
        item.vector.X, item.vector.Y = scale, scale
        item.resize(item.w, item.vector)
    end
    if alpha and alpha ~= item.alpha then
        item.fade(item.w, alpha)
        item.alpha = alpha
    end
end

function ScoreStrip.poseBar(view, widget, side, t)
    local a, pose = view.anim, view.pose
    local prefix = "Score" .. side
    local width = view.scoreTrack * Anim.barAt(a, side, t)
    local s = Anim.scale(a, side, t)
    local bar = pose[side]
    if not bar then
        local fill = widget[prefix .. "Fill"]
        bar = { fill = fill, resize = fill.SetWidthOverride }
        if view.visorMeter then
            bar.tip = widget[prefix .. "Tip"]
            bar.fade = bar.tip.SetRenderOpacity
        end
        pose[side] = bar
    end
    if bar.width == width and bar.scale == s then return end
    if bar.width ~= width then bar.resize(bar.fill, width) end
    local scale = s
    if view.visorMeter then
        -- Keep the moving glint inside the angled caps.
        local fade = math.min(1, width / 8, (view.scoreTrack - width) / 8)
        bar.fade(bar.tip, fade * (0.64 + (s - 1)))
        scale = 1 + (s - 1) * 0.32
    end
    if bar.scale ~= s then ScoreStrip.poseItem(view, widget, prefix .. "Value", scale) end
    bar.width, bar.scale = width, s
end

function ScoreStrip.animate(view, widget, t)
    local moving = Rows.busy(view.feed, t)
    local a = view.anim
    local active = a.wasBusy or Anim.busy(a, t)
    if not (moving or view.feed.moving or active) or not widget:IsValid() then return end
    if moving or view.feed.moving then
        Rows.draw(view.feed, widget, t, Icons, ScoreStrip.fit)
        view.feed.moving = moving
    end
    if not active then return end
    local wasShowing = a.call ~= nil
    if wasShowing or #a.calls > 0 then Anim.nextCall(a, t) end
    local c, scale, alpha = Anim.callPose(a, t)
    if c then
        local changed = c.fresh
        if c.fresh then
            c.fresh = false
            setText(widget.CalloutTitle, c.title)
            setText(widget.CalloutSub, c.sub or "")
            setVisible(widget.CalloutSub, (c.sub or "") ~= "")
            pcall(function()
                widget.CalloutTitle:SetColorAndOpacity({ SpecifiedColor = c.color or WHITE, ColorUseRule = 0 })
                local shown = Rows.badge(widget.CalloutIcon, Icons, c, t)
                widget.CalloutIconBox:SetVisibility(shown and VISIBLE or COLLAPSED)
            end)
            setVisible(widget.Callout, true)
        elseif c.badgeWait and t >= c.badgeWait.next then
            Rows.finishBadge(widget.CalloutIconBox, widget.CalloutIcon, Icons, c, t)
            changed = not c.badgeWait
        end
        if changed then
            -- Allow the full pulse at the chosen size, even on the first frame.
            local normal = Match.second and 1.3 or 1
            c.zoom = ScoreStrip.fit.scale(widget.Callout, 2240 / Anim.CALL_SCALE, normal) or normal
        end
        pcall(ScoreStrip.poseItem, view, widget, "Callout", scale * (c.zoom or 1), alpha)
    elseif wasShowing then
        setVisible(widget.Callout, false)
    end
    a.wasBusy = Anim.busy(a, t)
    pcall(ScoreStrip.poseBar, view, widget, "Left", t)
    pcall(ScoreStrip.poseBar, view, widget, "Right", t)
    pcall(ScoreStrip.poseItem, view, widget, "Respawn", Anim.scale(a, "Respawn", t))
end

local function animate(t)
    if not (Match and Feed) then return end
    if Match.legacyFeed then
        if Feed:IsValid() then return drawLegacy(t) end
        return
    end
    ScoreStrip.animate(Match, Feed, t)
    local second = Match.second
    if second and second.widget then ScoreStrip.animate(second, second.widget, t) end
    if Match.boardOpenAt and boardShown and Board and Board:IsValid() then
        local bp = math.min(1, math.max(0, (t - Match.boardOpenAt) / 0.12))
        local e = 1 - (1 - bp) * (1 - bp) * (1 - bp)
        local sc = 0.972 + 0.028 * e
        pcall(function()
            Board.Panel:SetRenderOpacity(e)
            Board.Panel:SetRenderScale({ X = sc, Y = sc })
        end)
        if bp >= 1 then Match.boardOpenAt = nil end
    end
end

--- `mjolnir_scoreboard on` keeps the board up (two-PC tests, screenshots).
local BoardPin = { on = false }

-- UE4SS resolves a bound input function on each method lookup. The
-- shortcuts and the scoreboard share one per live controller, per seat.
function BoardPin.reader(view, pc)
    local owner = view.inputOwner
    if not (owner and owner:IsValid() and (owner == pc or owner:GetAddress() == pc:GetAddress())) then
        view.inputOwner, view.inputDown = pc, pc.IsInputKeyDown
    end
    return view.inputDown
end

function BoardPin.sample(t, pc)
    if not (Match and Chat.controls) or t < (BoardPin.next or 0) then return end
    BoardPin.next = t + .025
    local pad = Chat.controls.pad
    pc = pc or playerController()
    if pc then Chat.controls.frame(t, pc, Match, Tactical, BoardPin.reader(Match, pc)) end
    if Chat.controls.voiceAvailable then
        local shown = boardShown and not (Match.over or HudHidden or BoardPin.guest or Chat.controls.used
            or Chat.inputActive() or (Tactical and Tactical.open))
        local action = Chat.controls.voiceKey(t, Match, shown)
        if action and GameHud.mutes.input(action, Match, presencePlayerKnown and LOCAL_PLAYER or nil) then
            boardDirty = true
        end
    end
    if pad ~= Chat.controls.pad then boardDirty = true end
end

local function boardHeld(pc, view)
    if BoardPin.on then return true end
    if not pc or Chat.inputActive() or (Tactical and Tactical.open) or (Chat.controls and Chat.controls.used) then
        return false
    end
    BoardPin.tab = BoardPin.tab or { KeyName = FName("Tab") }
    BoardPin.view = BoardPin.view or { KeyName = FName("Gamepad_Special_Left") }
    local reader = BoardPin.reader(view, pc)
    local ok, down = pcall(reader, pc, BoardPin.tab)
    if ok and down then return true end
    ok, down = pcall(reader, pc, BoardPin.view)
    return ok and down
end

--- The compact strip and its portrait ship together. Older UI containers
--- can move their original bars above the build line without a new cook.
function ScoreStrip.setup(view, widget)
    view.pose, view.strip = {}, {}
    if view.anim.call then view.anim.call.fresh = true end
    local ok, compact = pcall(function() return widget.ScoreLeaderAvatarBox:IsValid() end)
    view.compactScore = ok and compact
    local hasTip, tip = pcall(function() return widget.ScoreLeftTip:IsValid() end)
    view.visorMeter = view.compactScore and hasTip and tip
    view.scoreTrack = view.visorMeter and ScoreStrip.track
        or view.compactScore and ScoreStrip.compactTrack or ScoreStrip.oldTrack
    view.markedGoal, view.scoreInk = nil, nil
    view.leaderId, view.leaderRetry, view.leaderShown = false, nil, nil
    pcall(function()
        local slot = widget.MatchScore.Slot
        if not view.compactScore then
            slot:SetAnchors({ Minimum = { X = 0.5, Y = 1 }, Maximum = { X = 0.5, Y = 1 } })
            slot:SetAlignment({ X = 0.5, Y = 1 })
        end
        -- Center the taller digits and rails between the visor seam and
        -- build line. Keep the earlier layouts at their original inset.
        slot:SetPosition({ X = 0, Y = view.visorMeter and -44 or -64 })
    end)
    setVisible(widget.MatchScore, false)
    view.scoreVisible = false
end

--- Use the same ink as the live ammo counter, including a player's
--- MJOLNIRHudColor preset. Copy only RGB, never change the shared style.
--- The cooked cyan remains the fallback on builds without this class.
function ScoreStrip.tint(view, widget)
    local native = ScoreStrip.fit.type and ScoreStrip.fit.type.get("ammo")
    local style = native and native.object or Icons.load("/Game/UI/Hud/Shared/BP_Cradle_MainNumber_TextStyle.Default__BP_Cradle_MainNumber_TextStyle_C", true)
    if not style then return end
    local c = style.Color
    if not c or type(c.R) ~= "number" then return end
    local last = view.scoreInk
    if last and last.R == c.R and last.G == c.G and last.B == c.B then return end
    local ink = { R = c.R, G = c.G, B = c.B, A = 1 }
    for _, name in ipairs({ "ScoreLeftValue", "ScoreRightValue", "ScoreTarget", "ScoreTargetLabel", "MatchClock" }) do
        local tint = name == "ScoreTargetLabel" and { R = ink.R, G = ink.G, B = ink.B, A = 0.84 } or ink
        widget[name]:SetColorAndOpacity({ SpecifiedColor = tint, ColorUseRule = 0 })
    end
    view.scoreInk = ink
end

--- Each division is a whole number of points. Three flags get one
--- section each, fifty kills get five sections of ten. Skip fractional
--- divisions for limits like seven. Reposition only when the goal changes.
function ScoreStrip.divisions(view, widget, goal)
    if not view.visorMeter or view.markedGoal == goal then return end
    view.markedGoal = goal
    local count = 5
    while count > 1 and goal % count ~= 0 do count = count - 1 end
    for _, side in ipairs({ "Left", "Right" }) do
        for i = 1, 4 do
            local tick = widget["Score" .. side .. "Tick" .. i]
            setVisible(tick, i < count)
            if i < count then
                tick:SetRenderTranslation({ X = (i / count - 0.5) * view.scoreTrack, Y = 0 })
            end
        end
    end
end

--- Player spawns can precede the end of CU5's non-blocking loading screen.
--- Check the widget as well as the counter during its minimum display time.
function ScoreStrip.loading()
    local sub = Match.loadingScreen
    if not (sub and sub:IsValid()) then
        local lib = Icons.resident("/Script/Engine.Default__SubsystemBlueprintLibrary")
        local cls = Icons.resident("/Script/Meteorite.MeteoriteLoadingScreenSubsystem")
        sub = lib:GetGameInstanceSubsystem(Feed, cls)
        Match.loadingScreen = sub
    end
    if sub:GetNonBlockingLoadScreenRefCount() > 0 then return true end
    local w = sub.NonBlockingLoadScreenUWidget:Get()
    return w:IsValid() and w:IsInViewport() and w:IsVisible()
end

function ScoreStrip.visibility(view, widget)
    if Match.variant == "forge" or not (widget and widget:IsValid()) then return end
    if not Match.scoreReady then
        local ok, loading = pcall(ScoreStrip.loading)
        if ok and loading then return end
        Match.loadingScreen = nil
        Match.scoreReady = true
    end
    local show = not boardShown
    if show ~= view.scoreVisible then
        view.scoreVisible = show
        setVisible(widget.MatchScore, show)
    end
end

--- Lobby can cache a picture after a lead change. The regular roster
--- refresh retries it once a second, even if the score never changes.
function ScoreStrip.avatar(view, widget, index, t)
    if not view.compactScore then return end
    local p = Match.players[index]
    local id = p and not p.arriving and not p.bot and p.userId or nil
    if id == view.leaderId and (not view.leaderRetry or t < view.leaderRetry) then return end
    local tex = id and avatarOf(index)
    local shown = tex and pcall(function() widget.ScoreLeaderAvatar:SetBrushFromTexture(tex, false) end)
    setVisible(widget.ScoreLeaderAvatarBox, shown)
    view.leaderShown = shown
    view.leaderId = id
    view.leaderRetry = id and not shown and t + 1 or nil
end

function ScoreStrip.draw(view, widget, player, opponent)
    if not (widget and widget:IsValid()) then return end
    -- A FORGE game (MJOLNIRForge) keeps no score: no strip.
    if Match.variant == "forge" then
        setVisible(widget.MatchScore, false)
        return
    end
    local summary = Scoreboard.summary(Match, player, opponent)
    -- Each bar fills toward the score to win; a new score eases in and its
    -- number pops (animate). The feed demo holds its own for a while.
    local t = now()
    local demo = Match.demoUntil and t < Match.demoUntil
    local goal = demo and Match.demoGoal or Match.mode.toWin
    local toWin = math.max(1, goal or 1)
    if view.visorMeter then pcall(ScoreStrip.tint, view, widget) end
    local leader = not demo and summary.leaderIndex or nil
    local p = Match.players[leader]
    -- A bot has no portrait. Its short roster name still identifies it.
    local bot = view.compactScore and p and p.bot and p.name
    local rightLabel = bot and L.upper(bot) or summary.rightLabel
    ScoreStrip.avatar(view, widget, leader, t)
    -- Names, the late leader portrait and live HUD colour can all change
    -- without a score change. Compare after resolving them.
    local old = view.strip
    if old.goal == goal and old.demo == demo and old.avatar == view.leaderShown
        and old.left == summary.left and old.right == summary.right
        and old.leftLabel == summary.leftLabel and old.rightLabel == rightLabel
        and old.leftTeam == summary.leftTeam and old.rightTeam == summary.rightTeam then return end
    setText(widget.ScoreLeftLabel, summary.leftLabel)
    setText(widget.ScoreRightLabel, rightLabel)
    setText(widget.ScoreTarget, tostring(goal))
    ScoreStrip.divisions(view, widget, toWin)
    if not demo then
        setText(widget.ScoreLeftValue, tostring(summary.left))
        setText(widget.ScoreRightValue, tostring(summary.right))
        Anim.bar(view.anim, "Left", (tonumber(summary.left) or 0) / toWin, t)
        Anim.bar(view.anim, "Right", (tonumber(summary.right) or 0) / toWin, t)
        Anim.value(view.anim, "Left", summary.left, t)
        Anim.value(view.anim, "Right", summary.right, t)
        view.anim.wasBusy = true
    end
    if view.compactScore and view.stripFit then view.stripFit:score(widget, view.leaderShown, goal) end
    for _, side in ipairs({ "Left", "Right" }) do
        local team = summary[string.lower(side) .. "Team"]
        local color = TEAM_COLORS[team] or ScoreStrip.ffa[side]
        local energy = view.visorMeter and ScoreStrip.energy[team or side] or color
        pcall(function()
            widget["Score" .. side .. "Accent"]:SetBrushColor(energy)
            widget["Score" .. side .. "Label"]:SetColorAndOpacity({ SpecifiedColor = color, ColorUseRule = 0 })
        end)
    end
    old.goal, old.demo, old.avatar = goal, demo, view.leaderShown
    old.left, old.right = summary.left, summary.right
    old.leftLabel, old.rightLabel = summary.leftLabel, rightLabel
    old.leftTeam, old.rightTeam = summary.leftTeam, summary.rightTeam
end

--- The clock above the target, `M:SS`, redrawn only when it changes.
--- Hidden without a time limit or in a UI container without MatchClock.
function ScoreStrip.clock(view, widget)
    if not (widget and widget:IsValid()) then return end
    local text = ""
    if Match.clockEnd and not Match.over then
        local left = math.max(0, math.ceil(Match.clockEnd - now()))
        text = string.format("%d:%02d", math.floor(left / 60), left % 60)
    end
    if text == view.clockText then return end
    -- The lower visor seam sits just above the digits. With a clock,
    -- line the time up with the scores and the target with the rails.
    local shown = text ~= ""
    if view.visorMeter and shown ~= (view.clockText ~= nil and view.clockText ~= "") then
        widget.MatchClock:SetRenderTranslation({ X = 0, Y = shown and 13 or 0 })
        widget.ScoreTargetLine:SetRenderTranslation({ X = 0, Y = shown and 18 or 0 })
    end
    view.clockText = text
    setText(widget.MatchClock, text)
    setVisible(widget.MatchClock, shown)
end

--- The winner's hub avatar, left of their name in the final standings. It
--- takes the accent line at the top of the board, which no longer shows: made
--- a square level with the title, and the padding under it gives its height
--- back, so that nothing else moves.
function BoardPin.face(userId)
    local tex = HubNames.avatar(userId, playerController())
    if not tex then return end
    local frame, picture, title = Board.BoardTopRule, Board.BoardTopRuleInk, Board.Title
    -- A board from another UI container may have no such line.
    if not (frame:IsValid() and picture:IsValid() and frame.Slot:IsValid() and title.Slot:IsValid()) then return end
    picture:SetBrushFromTexture(tex)
    if frame:GetVisibility() == VISIBLE then return end
    local size, gap, top = 64, 18, 55
    picture:SetBrushColor({ R = 1, G = 1, B = 1, A = 1 })
    frame:SetWidthOverride(size)
    frame:SetHeightOverride(size)
    frame.Slot:SetHorizontalAlignment(1) -- left
    frame.Slot:SetPadding({ Left = 0, Top = top, Right = 0, Bottom = -(top + size) })
    title.Slot:SetPadding({ Left = size + gap, Top = 0, Right = 0, Bottom = 0 })
    frame:SetVisibility(VISIBLE)
end

-- The roster refreshes once a second even if nobody scored. Compare the
-- rendered strings before looking up the UMG children. Only names, markers
-- and headings affect text fitting, never the numeric tallies.
function BoardPin.label(key, text, numeric)
    local painted = Match.boardPaint
    if painted[key] == text then return end
    if setText(Board[key], text) then
        painted[key] = text
        if not numeric then painted.fit = true end
    end
end

function BoardPin.avatar(slot, i, id, pc)
    -- A bound image holds its texture. Retry missing portraits as the
    -- lobby fills the cache. Also clear the slot when a bot takes it.
    if slot.picture == (id or false) then return end
    local image = Board["Avatar" .. i]
    if not (image and image:IsValid()) then return end
    local tex = id and HubNames.avatar(id, pc)
    if tex then image:SetBrushFromTexture(tex, false) end
    image:SetVisibility(tex and VISIBLE or 2)
    slot.picture = tex and id or false
end

function BoardPin.style(i, tint, heading, you, dead, selected)
    local row = Board["Row" .. i]
    local color = you and ROW_YOU or ((i % 2 == 0) and ROW_EVEN or ROW_ODD)
    if tint then color = { R = tint.R, G = tint.G, B = tint.B, A = heading and 0.24 or (you and 0.20 or 0.06) } end
    if selected then color = ROW_YOU end
    row:SetBrushColor(color)
    row.Slot:SetPadding({ Left = 0, Top = heading and 12 or 2, Right = 0, Bottom = 0 })
    Board["Stripe" .. i]:SetBrushColor(tint or (you and YOU or ROW_EVEN))
    local nameTint = selected and YOU or heading and tint or WHITE
    if dead and not selected then nameTint = { R = nameTint.R, G = nameTint.G, B = nameTint.B, A = 0.45 } end
    Board["Name" .. i]:SetColorAndOpacity({ SpecifiedColor = nameTint, ColorUseRule = 0 })
end

local function drawBoard(pc, refreshed)
    if not (Board and Board:IsValid()) then return end
    local painted = Match.boardPaint
    if not painted or painted.final ~= (Match.over ~= nil) then
        local ok, assists = pcall(function() return Board.AssistsH:IsValid() end)
        painted = { separate = ok and assists, fit = true, final = Match.over ~= nil }
        Match.boardPaint = painted
    end
    local mode = Match.mode
    local title, map = L.mode(Match.variant, mode.title), L.upper(Match.title or Match.code)
    if Match.over then
        -- The final standings: who won, over the game type and map.
        local outcome = Match.over.outcome
        BoardPin.label("BoardLabel", L("hud.final_standings", "MULTIPLAYER  /  FINAL STANDINGS"))
        local name = outcome.guestNumber and Scoreboard.playerName(outcome) or outcome.localName or outcome.value
        BoardPin.label("Title", L.winner(outcome.kind, PlayerText.display(name), outcome.legacy))
        BoardPin.label("Subtitle", title .. "   /   " .. map)
        BoardPin.label("BoardHint", L("hud.returning", "RETURNING TO THE LOBBY"))
        pcall(BoardPin.face, Match.over.userId)
    else
        BoardPin.label("Title", title)
        BoardPin.label("Subtitle", map .. "   /   " .. Scoreboard.goal(mode))
    end
    BoardPin.label("ScoreH", Scoreboard.heading(mode))
    if not refreshed then refreshNames() end
    local totals = Scoreboard.totals(Match)
    local rows = Scoreboard.rows(Match.players, mode, totals, Match.departed)
    local speakers = GameHud.voice.labels(Match.players)
    if not Match.over and Chat.controls then
        local hint = Chat.controls.hint(Match, BoardPin.guest)
        if not BoardPin.guest and Chat.controls.voiceAvailable then
            GameHud.mutes.roster(rows, Match, presencePlayerKnown and LOCAL_PLAYER or nil)
            hint = GameHud.mutes.hint(Match, Chat.controls.pad, hint)
        end
        BoardPin.label("BoardHint", hint)
    end
    -- Older UI packs have only two combat columns.
    local separate = painted.separate
    if not separate then BoardPin.label("KillsH", L("hud.kills_assists", "K / A")) end
    local count = 0
    for _, r in ipairs(rows) do if r.player then count = count + 1 end end
    BoardPin.label("PlayerCount", Scoreboard.players(count))
    for i = 0, SCORE_ROWS - 1 do
        local entry = rows[i + 1]
        local p = entry and entry.player
        local slot = painted[i] or {}
        painted[i] = slot
        local show = entry ~= nil
        if slot.visible ~= show and setVisible(Board["Row" .. i], show) then slot.visible = show end
        if entry then
            local team = entry.team or (p and mode.teams and Scoreboard.team(p.team))
            local tint = TEAM_COLORS[team]
            local you = p and Split.view(Match, LOCAL_PLAYER, p.index)
            -- A team row says how many players it has in words: a bare
            -- number beside the scores read as one (#495).
            local name = p and not p.guestNumber and speakers[p.index]
            if not name then
                name = PlayerText.display(p and Scoreboard.playerName(p) or
                    (Scoreboard.teamHeading(team) .. "  /  " .. Scoreboard.players(entry.count)))
            end
            local selected = not (Match.over or BoardPin.guest) and GameHud.mutes.focused(p)
            BoardPin.label("Name" .. i, (selected and "> " or "") .. name)
            pcall(BoardPin.avatar, slot, i, p and p.userId, pc)
            -- Dead until the next spawn (#249); a player nothing was heard of
            -- yet (joined mid-match) counts as alive.
            local dead = p and p.dead
            local marker = you and (Match.second and (you == Match and "P1" or "P2") or L("hud.you", "YOU")) or ""
            local muted = p and not you and GameHud.mutes.blocked(p)
            BoardPin.label("Marker" .. i, muted and L("hud.voice.muted", "MUTED") or dead and L("hud.dead", "DEAD") or marker)
            BoardPin.label("Score" .. i, p and (mode.teamOnlyScore and "-" or tostring(score(p))) or
                (entry.total and tostring(entry.total) or ""), true)
            -- A team row: its players' totals, those who left included (#495).
            local tallies = p or entry
            local kills, assists = tostring(tallies.kills or 0), tostring(tallies.assists or 0)
            BoardPin.label("Kills" .. i, separate and kills or (kills .. " / " .. assists), true)
            if separate then BoardPin.label("Assists" .. i, assists, true) end
            BoardPin.label("Deaths" .. i, tallies.deaths and tostring(tallies.deaths) or "", true)
            local mine = you ~= nil
            if slot.tint ~= tint or slot.heading ~= entry.team or slot.mine ~= mine or slot.dead ~= dead or slot.selected ~= selected then
                if pcall(BoardPin.style, i, tint, entry.team, mine, dead, selected) then
                    slot.selected = selected
                    slot.tint, slot.heading, slot.mine, slot.dead = tint, entry.team, mine, dead
                end
            end
        end
    end
    if Match.boardFit and painted.fit then
        Match.boardFit:standings(Board, #rows, Match.over ~= nil)
        painted.fit = false
    end
end

--------------------------------------------------------------------------------
-- The match log
--------------------------------------------------------------------------------
-- The host records (Scripts/matchlog.lua); each client asks it for the
-- match's id over ServerExecRPC and claims its seat from the answer, which
-- comes back on its controller as ClientMessage type "MJOLNIR". Both RPCs
-- are the ones MJOLNIRLobby's messages ride (docs/multiplayer_postgame.md).

local ASK = "MJOLNIR|matchid"
local logHooked = false
local Told = {}       -- host answers waiting for the game thread
local ClockTold = {}  -- { seconds remaining, when heard } from the host
-- How often the host tells its fireteam the round clock, for players who
-- joined mid-match and have no first spawn to count from. The controllers
-- are the relay's (Scripts/relay.lua), found without a scan each time.
local CLOCK_SHARE_SECONDS = 30

local function isHostWorld(pc)
    local ok, yes = pcall(function() return pc:GetWorld().AuthorityGameMode:IsValid() end)
    return ok and yes == true
end

--- On the host: the seat whose controller `pc` is, once it is settled (the
--- seat recorded under that index has the controller's name: a player
--- joining a match under way reads index 0 for a few seconds). Read in the
--- RPC itself, as a leaving player's controller may not last the tick.
local function settledSeat(pc)
    local index, name
    pcall(function() index = Standings.stateSeat(pc.PlayerState) end)
    pcall(function() name = pc.PlayerState:GetPlayerName():ToString() end)
    local p = type(index) == "number" and index ~= LOCAL_PLAYER and Match.players[index]
    if p and p.name and p.name == name then return index, name end
    return nil, index
end

--- On the host: a client asks for the match so far, and says which seat its
--- simulation has it in (Scripts/standings.lua).
function Standings.answer(pc, claimed)
    if not (Match and Match.host and Match.relayArmed) or Match.over or not pc:IsValid() then return end
    local ps = pc.PlayerState
    if not (ps and ps:IsValid()) then return end
    local id = ps:GetPlayerId()
    local index = ps.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
    Match.answered = Match.answered or {}
    if now() - (Match.answered[id] or -math.huge) < Standings.ANSWER_SECONDS then return end
    Match.answered[id] = now()
    local seat
    if claimed then
        local states = {}
        pc:GetWorld().GameState.PlayerArray:ForEach(function(_, element)
            local other = element:get()
            states[#states + 1] = { id = other:GetPlayerId(), index = other.BlamPlayerStateComponent.BlamAbsolutePlayerIndex }
        end)
        local before = Match.seats[id]
        if Standings.claim(Match.seats, id, index, claimed, states, PlayerRoster.read(), Match.players) then
            seat = claimed
            if Match.seats[id] and Match.seats[id] ~= before then
                Log(string.format("standings: a player state says seat %s, its player is in seat %d", tostring(index), claimed))
            end
        end
    end
    -- Even a correctly indexed state can have replaced someone since the
    -- last one-second roster poll. Never send that person's scores with it.
    refreshNames()
    local target = seat or Standings.seatOf(Match.seats, id, index)
    local p = Match.players[target]
    if p and (p.left or (p.playerId and p.playerId ~= id)) then return end
    -- The ask can race the same tick's quit and join. A client (including
    -- an older one) will ask again after the HUD has processed both.
    for _, inc in ipairs(Queue) do
        if departure(inc) == target then return end
    end
    local kind = FName("MJOLNIR")
    -- With every answer: Standings.sync's copy can come while the asker's map
    -- is still loading, before their HUD has a match to put it in.
    pc:ClientMessage(Standings.encodeSeats(Match.seats), kind, 0)
    for _, message in ipairs(Standings.encode(Match, Scoreboard, seat, now())) do pc:ClientMessage(message, kind, 0) end
    Log(string.format("standings: sent to player %d (seat %s)", id, tostring(seat or "not settled")))
end

--- On a client, each poll: the seat the simulation has this player in, and
--- the ask for the match so far.
function Standings.tick(pc)
    if Match.host or Match.leaving then return end
    local s = Match.standings
    if now() >= (s.nextSeat or 0) then
        s.nextSeat = now() + 1
        s.own = Standings.ownSeat(PlayerRoster.read())
    end
    if s.own then LOCAL_PLAYER, presencePlayerKnown = s.own, true end
    if not Match.over and Standings.due(s, s.own, now()) then
        pcall(function() pc:ServerExecRPC(Standings.ask(s.own)) end)
    end
end

--- A client's word about its own leaving (Scripts/leave.lua), on the host.
local function heardLeaveWord(pc, text)
    if not (Match and Match.host) then return end
    local index, other = settledSeat(pc)
    local why = Leave.parseNotice(text)
    if not index then
        if why then Log("leave: a leaving notice from seat " .. tostring(other) .. ", not settled yet") end
        return
    end
    if text == Leave.HELLO then
        if Leave.hello(leaveState(), index, other) then Log("leave: seat " .. index .. "'s HUD says when it leaves") end
    elseif why then
        Leave.notice(leaveState(), index, why, now())
        Log("leave: seat " .. index .. " says it is leaving (" .. why .. ")")
    end
end

--- What a client's game says as it leaves a match on purpose: the pause
--- menu's SAVE AND EXIT ends in EndGame (CU5) / EndCampaign (CU4), and
--- MJOLNIRLobby leaves with LeaveGame (a kick, a modded host). The notice goes
--- before the leave.
local leaveHooked = false
local function hookLeaving()
    if leaveHooked then return end
    leaveHooked = true
    local function hookGroup(paths, label)
        -- CU4 and CU5 use different subsystems. RegisterHook can spend
        -- over 20 ms looking for a missing function. Resolve the live
        -- paths first and retain both attempts on older bindings.
        local live, any = {}, false
        for _, path in ipairs(paths) do
            if Icons.load(path, true) then live[#live + 1] = path end
        end
        for _, path in ipairs(#live > 0 and live or paths) do
            local fn = path:match(":([^:]+)$") or label
            if pcall(RegisterHook, path, function()
                if not Match or Match.host or Match.over then return end
                local pc = playerController()
                local kick = Match.kickedFor and now() - (Match.kickedAt or 0) <= Leave.NOTICE_SECONDS and Match.kickedFor
                local notice = Leave.noticeText(kick)
                if pc and pcall(function() pc:ServerExecRPC(notice) end) then
                    Log("leave: told the host this player is leaving (" .. fn .. ", " .. notice .. ")")
                end
            end) then
                any = true
            end
        end
        if not any then Log("leave: " .. label .. " not hooked, so that leave reads as a lost connection on the host") end
    end
    hookGroup({
        "/Script/BlamEngine.BlamGameFlowSubsystem:EndGame",
        "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:EndCampaign",
    }, "EndGame")
    hookGroup({
        "/Script/BlamEngine.BlamGameFlowSubsystem:LeaveGame",
        "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:LeaveGame",
    }, "LeaveGame")
end

local function hookMatchLog()
    -- Only clients send a leave notice. Check the role even when the
    -- regular hooks were installed while hosting a previous match.
    if not Match.host then hookLeaving() end
    if logHooked then return end
    logHooked = pcall(function()
        RegisterHook("/Script/Engine.PlayerController:ServerExecRPC", function(self, msg)
            local okM, text = pcall(function() return msg:get():ToString() end)
            if okM and (text == Leave.HELLO or Leave.parseNotice(text)) then
                heardLeaveWord(self:get(), text)
                return
            end
            local asks, claimed = false, nil
            if okM then asks, claimed = Standings.parseAsk(text) end
            if asks then
                local asker = self:get()
                ExecuteInGameThread(function()
                    local ok, err = pcall(Standings.answer, asker, claimed)
                    if not ok then Log("standings: " .. tostring(err)) end
                end)
                return
            end
            if okM and Chat.heardSay(self:get(), text) then return end
            if okM and WarfareJump.take and WarfareJump.take(text) then return end
            if okM and (text == Podium.HERE or text == Podium.SKIP) then
                pcall(function() Podium.said(self:get().PlayerState:GetPlayerId(), text == Podium.SKIP) end)
                return
            end
            -- A fireteam player asking for the bots' names (Relay.BOTS_ASK).
            if okM and text == Relay.BOTS_ASK then
                local asker = self:get()
                ExecuteInGameThread(function()
                    if not (Match and Match.host and Bots.active() and asker:IsValid()) then return end
                    local seats = Bots.seats()
                    if #seats == 0 then return end
                    pcall(function() asker:ClientMessage(Relay.encodeBots(seats), FName("MJOLNIR"), 0) end)
                end)
                return
            end
            if not okM or text ~= ASK or not MatchLog.recording() then return end
            local pc = self:get()
            -- Off the RPC, as MJOLNIRLobby answers its messages.
            ExecuteInGameThread(function()
                if not (Match and pc:IsValid()) then return end
                local seat = {}
                pcall(function() seat.index = Standings.stateSeat(pc.PlayerState) end)
                pcall(function() seat.name = pc.PlayerState:GetPlayerName():ToString() end)
                -- Answer only with the asker's own seat, as recorded: a player
                -- joining a match under way reads index 0 (the host's) for a
                -- few seconds after the host seats it (two PCs, 2026-10-03).
                -- Until then say nothing; the client asks again.
                local p = type(seat.index) == "number" and seat.index ~= LOCAL_PLAYER and Match.players[seat.index]
                if not (p and p.name and p.name == seat.name) then return end
                MatchLog.answer(pc, seat)
            end)
        end)
        RegisterHook("/Script/Engine.PlayerController:ClientMessage", function(_, s, kind)
            local okK, name = pcall(function() return kind:get():ToString() end)
            if not okK or name ~= "MJOLNIR" then return end
            local okS, text = pcall(function() return s:get():ToString() end)
            if okS and Chat.heardLine(text) then return end
            -- Why a player left (Scripts/leave.lua): a kick MJOLNIRLobby's
            -- host sent this client, which its leaving notice will name; and
            -- the host's word on another player.
            if okS and Match and not Match.host then
                local kick = Leave.kickWhy(text)
                if kick then
                    Match.kickedFor, Match.kickedAt = kick, now()
                    return
                end
                local index, said = Leave.decode(text)
                if index then
                    Leave.heard(leaveState(), index, said, now())
                    return
                end
            end
            if okS and type(text) == "string" and text:sub(1, 14) == "MJOLNIR|match|" and #Told < 8 then
                Told[#Told + 1] = text
            end
            -- The round clock from the host: its own count every
            -- CLOCK_SHARE_SECONDS, and the engine's countdown incidents
            -- MJOLNIRLevelLoader relays.
            local remaining = okS and type(text) == "string" and (tonumber(text:match("^MJOLNIR|clock|([%d%.]+)$") or "")
                or (text:match("^MJOLNIR|event|30_seconds_remaining|") and 30)
                or (text:match("^MJOLNIR|event|10_seconds_remaining|") and 10))
            if remaining and #ClockTold < 8 then ClockTold[#ClockTold + 1] = { remaining, now() } end
            if okS and type(text) == "string" then relayed(text) end
        end)
    end)
    if not logHooked then Log("match log: could not hook the controller RPCs") end
end

local function matchLogTick(pc)
    hookMatchLog()
    if not Match.logChecked and not Match.over then
        -- The host records. Its world's game mode is there from the start;
        -- a few seconds' grace covers a world still coming up.
        if isHostWorld(pc) then
            Match.logChecked = true
            MatchLog.start(Match, Match.startedAt)
        elseif now() - Match.startedAt > 15 then
            Match.logChecked = true
        end
    end
    MatchLog.tick(Match, Scoreboard, LOCAL_PLAYER, now())
    local told = Told
    Told = {}
    -- The answers are the host's, for its clients: a host takes none.
    if MatchLog.recording() or isHostWorld(pc) then told = {} end
    for _, text in ipairs(told) do
        local ownName = nil
        pcall(function() ownName = pc.PlayerState:GetPlayerName():ToString() end)
        local id, claimed = MatchLog.told(text, LOCAL_PLAYER, ownName)
        if id then
            Match.logId = id
            Match.claimed = claimed
            -- A private match may go public: ask again now and then.
            Match.nextAsk = now() + (claimed and math.huge or 30)
            -- The host knows this seat now, so it takes the hello for it.
            if claimed then pcall(function() pc:ServerExecRPC(Leave.HELLO) end) end
        end
    end
    -- The round clock: a client takes the host's; the host shares its own.
    local clock = ClockTold
    ClockTold = {}
    local host = isHostWorld(pc)
    if not host then
        for _, c in ipairs(clock) do clockFrom(c[1], c[2]) end
    elseif Match.clockEnd and not Match.over and now() >= (Match.nextClockShare or 0) then
        Match.nextClockShare = now() + CLOCK_SHARE_SECONDS
        local msg = string.format("MJOLNIR|clock|%.1f", math.max(0, Match.clockEnd - now()))
        local kind = FName("MJOLNIR")
        for _, other in ipairs(Relay.controllers()) do
            pcall(function() other:ClientMessage(msg, kind, 0) end)
        end
    end
    if not MatchLog.recording() and not Match.claimed and not Match.over and now() >= Match.nextAsk
        and not isHostWorld(pc) then
        Match.nextAsk = now() + MatchLog.ASK_SECONDS
        pcall(function() pc:ServerExecRPC(ASK) end)
        -- This HUD tells the host when it leaves (Scripts/leave.lua).
        pcall(function() pc:ServerExecRPC(Leave.HELLO) end)
    end
end

--------------------------------------------------------------------------------
-- The poll
--------------------------------------------------------------------------------

--------------------------------------------------------------------------------
-- Name tags
--------------------------------------------------------------------------------
-- The co-op HUD draws every other fireteam member's name over their head
-- (WBP_NavpointWidgetPlayer_C; PlayerNameValue is the name), enemies
-- included. Free for all: no tags. Team games: teammates only, as in Halo.
-- Collapsing a tag sticks; the widget does not show itself again. New tags
-- are caught as they are made, and a pass each second over the known ones
-- covers a tag whose name or team was not known yet.

-- Seed both creation watches with Unreal's current-world queries. A
-- process-wide FindAllOf costs more than 30 ms per class on Blood Gulch.
-- UE4SS retains out tables, so reuse one and only return unwrapped handles.
do
    local found = {}
    local function collect(pc, path, widgets)
        local class = Icons.resident(path)
        local library = Icons.resident(widgets and "/Script/UMG.Default__WidgetBlueprintLibrary"
            or "/Script/Engine.Default__GameplayStatics")
        if not (class and class:IsValid() and library and library:IsValid()) then return end
        if widgets then
            library:GetAllWidgetsOfClass(pc:GetWorld(), found, class, false)
        else
            library:GetAllActorsOfClass(pc:GetWorld(), class, found)
            if not found[1] then return end -- at least the host should be present
        end
        local objects = {}
        for i, raw in ipairs(found) do objects[i] = raw.get and raw:get() or raw end
        return objects
    end
    function GameHud.existing(pc, path, widgets)
        local ok, list = pcall(collect, pc, path, widgets)
        for i in pairs(found) do found[i] = nil end
        if ok then return list end
    end
end

local NAVPOINT_CLASS = "/Game/UI/Hud/Navpoints/WBP_NavpointWidgetPlayer.WBP_NavpointWidgetPlayer_C"
local NAVPOINT_SHOWN = 4 -- SelfHitTestInvisible, as the HUD makes it
local nextTagSweep = 0
local tagWatch = false
--- Every name tag seen, by address; a tag leaves when it is gone.
local Tags = {}

local function trackTag(tag)
    local ok, address = pcall(function() return tag:GetAddress() end)
    if ok and address then
        local entry = { widget = tag }
        Tags[address] = entry
        return entry
    end
end

local function tagPlayer(name)
    for _, p in pairs(Match.players) do
        if p.name == name then return p end
    end
end

--- Whether the game's HUD is shown: the HUD actor's bShowHUD, which
--- MJOLNIRFlyCam's F7 (and anything else that hides the HUD) turns off.
--- Our widgets follow it, so a screenshot without the game's HUD has none of
--- ours either.

local function hudShown(pc)
    local ok, shown = pcall(function() return pc.MyHUD.bShowHUD end)
    return not ok or shown ~= false
end

local function applyTag(entry)
    if not Match then return end
    local tag = entry.widget
    local show = false
    if Match.mode.teams and not HudHidden then
        local okN, current = pcall(function() return tag.PlayerNameValue:GetText():ToString() end)
        -- Remember whose tag we rewrote. Two different players can have
        -- the same plain lettering, even on opposite teams.
        if okN and current ~= entry.label then entry.name, entry.label = current, nil end
        local player = okN and entry.name and tagPlayer(entry.name)
        local mine = Match.players[LOCAL_PLAYER] and Match.players[LOCAL_PLAYER].team
        show = player and mine ~= nil and player.team == mine
        -- CU5 can give P1 ownership of a P1 tag drawn in P2's view.
        -- A shared co-op name tag must be friendly to both local seats.
        if show and Match.second then
            local guest = Match.players[Match.second.index]
            show = guest and guest.team == mine
        end
        if show then
            local label = PlayerText.display(Scoreboard.playerName(player))
            if current ~= label and pcall(function() tag.PlayerNameValue:SetText(FText(label)) end) then
                entry.label = label
            end
        end
    end
    pcall(function() tag:SetVisibility(show and NAVPOINT_SHOWN or COLLAPSED) end)
end

--- The name tag watch, once a session: each tag the game makes is tracked as
--- it is made, including those built before the watch was ready.
--- It takes a tick of its own (SetupBudget), the tick
--- after the incident hook's: the widgets, which may try every tick for
--- seconds while the world comes up, come after it. A try that fails waits
--- a second.
local nextTagWatchTry = 0
local function armTagWatch(pc)
    if tagWatch or now() < nextTagWatchTry or not SetupBudget.take() then return end
    nextTagWatchTry = now() + 1
    tagWatch = pcall(function()
        NotifyOnNewObject(NAVPOINT_CLASS, function(tag)
            local entry = trackTag(tag)
            ExecuteInGameThreadWithDelay(50, function()
                if entry and tag:IsValid() then applyTag(entry) end
            end)
        end)
    end)
    if tagWatch then
        local tags = GameHud.existing(pc, NAVPOINT_CLASS, true) or FindAllOf("WBP_NavpointWidgetPlayer_C")
        for _, tag in ipairs(tags or {}) do trackTag(tag) end
    end
end

local function sweepTags(force)
    if not force and now() < nextTagSweep then return end
    nextTagSweep = now() + 1
    for address, entry in pairs(Tags) do
        if entry.widget:IsValid() then applyTag(entry) else Tags[address] = nil end
    end
end

--- The game type: the HUD's model of it, with the score to win and the time
--- limit read from the variant the simulation loads rather than assumed.
--- That is the level loader's staged copy (native\variant.mglo), which holds
--- the host's game settings; the installed variants/<mode>.mglo before one
--- is staged.
local function modeFor(variant)
    local mode = {}
    for k, v in pairs(MODES[variant] or MODES.slayer) do mode[k] = v end
    local name = tostring(variant or ""):match("^[%w_]+$")
    local bytes = readFile(LOADER_DIR .. "\\native\\variant.mglo")
        or (name and readFile(LOADER_DIR .. "\\variants\\" .. name .. ".mglo"))
    local toWin = Variant.scoreToWin(bytes)
    if toWin and toWin > 0 then mode.toWin = toWin end
    mode.timeLimit = Variant.timeLimit(bytes) or 0
    return mode
end

local function startMatch(running, world)
    L.refresh()
    local mod = rawget(_G, "ModRef")
    if mod then pcall(mod.SetSharedVariable, mod, "MJOLNIR.postgame", "") end
    -- Nothing the DLL held from the last match (it outlives a Lua reload).
    MedalBook.reset()
    MedalBook.native.reset()
    Match = {
        code = running.code,
        variant = running.variant,
        title = running.title,
        mode = modeFor(running.variant),
        players = {},
        -- PlayerId -> seat where the player state is wrong, and this
        -- client's ask for the match so far (Scripts/standings.lua).
        seats = {},
        standings = {},
        feed = Rows.new(),
        second = Split.new(Engine, Rows, Anim),
        pve = Pve.new(Settings.load("MJOLNIRHud", { pve_feed = "off" }).pve_feed),
        anim = Anim.new(),
        recent = {},
        deaths = {},
        teams = { [0] = 0, [1] = 0 },
        teamKills = {},
        world = world,
        startedAt = now(),
        nextLanguage = now() + 2,
        presenceStarted = os.time(),
        -- The match log: the host records; a client asks the host for the
        -- match's id to claim its seat.
        logChecked = false,
        nextAsk = now() + 3,
    }
    Feed, Board = nil, nil
    boardShown = false
    boardDirty = true
    nextRosterRefresh = 0
    Log("match: " .. running.code .. " " .. tostring(running.variant))
    -- Bot names heard while this match was still loading (a host's next
    -- match replaces them as soon as it is up), and the seats' teams.
    applyBotNames()
    applyHeardTeams()
end

--- The widgets, once the map's world is up: created too early (while the
--- level is still loading) Create returns nothing, so this retries each
--- second until both exist.
local nextWidgetTry = 0
local widgetTries = 0

-- Widget, fallback face, maximum letter spacing, repeated rows, stock
-- style, optional shadow and ink. Numbers keep their advance as they
-- change. Use proportional names even when they share the same material.
local FONT_ROLES = {
    { "FeedLead", "NormativePro", "Bold", 36, true, "prompt", "ammo" },
    { "FeedTail", "NormativePro", "Bold", 36, true, "prompt", "ammo" },
    { "FeedNote", "NormativePro", "Medium", 42, true, "body", "ammo" },
    { "CalloutTitle", "Oxanium", "SemiBold", 133, false, "objective" },
    { "CalloutSub", "NormativePro", "Medium", 67, false, "prompt" },
    { "RespawnLabel", "Oxanium", "SemiBold", 133, false, "countdown" },
    { "Respawn", "Oxanium", "SemiBold", 133, false, "timer" },
    { "ScoreLeftLabel", "Oxanium", "Medium", 67, false, "location", "prompt" },
    { "ScoreRightLabel", "Oxanium", "Medium", 67, false, "location", "prompt" },
    { "ScoreLeftValue", "Oxanium", "Medium", 67, false, "ammo", "prompt" },
    { "ScoreRightValue", "Oxanium", "Medium", 67, false, "ammo", "prompt" },
    { "MatchClock", "Oxanium", "Medium", 67, false, "ammo", "prompt" },
    { "ScoreTargetLabel", "Oxanium", "Medium", 67, false, "location", "prompt" },
    { "ScoreTarget", "Oxanium", "Medium", 67, false, "ammo", "prompt" },
    { "Watermark", "Oxanium", "Medium", 67, false, "location", "prompt" },
}

local BOARD_FONT_ROLES = {
    { "BoardLabel", "Oxanium", "SemiBold", 180, false, "heading" },
    { "Title", "Oxanium", "Regular", 175, false, "title" },
    { "Subtitle", "Oxanium", "Medium", 95, false, "help" },
    { "NameH", "Oxanium", "SemiBold", 150, false, "heading" },
    { "ScoreH", "Oxanium", "SemiBold", 150, false, "heading" },
    { "KillsH", "Oxanium", "SemiBold", 150, false, "heading" },
    { "AssistsH", "Oxanium", "SemiBold", 150, false, "heading" },
    { "DeathsH", "Oxanium", "SemiBold", 150, false, "heading" },
    { "PlayerCount", "Oxanium", "Medium", 100, false, "location", nil, "ammo" },
    { "BoardHint", "Oxanium", "Medium", 100, false, "help", "ammo", "heading" },
    { "Marker", "NormativePro", "Bold", 12, true, "strong" },
    { "Name", "NormativePro", "Medium", 46, true, "body" },
    { "Score", "Oxanium", "Medium", 67, true, "ammo", nil, "ammo" },
    { "Kills", "Oxanium", "Medium", 67, true, "ammo" },
    { "Assists", "Oxanium", "Medium", 67, true, "ammo" },
    { "Deaths", "Oxanium", "Medium", 67, true, "ammo" },
}

function ScoreStrip.bind(widget)
    L.bind(widget, "feed")
    local line = widget.Watermark
    if line and line:IsValid() then
        setText(line, BuildLine.text(MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR))
        ScoreStrip.fit.group(line, 2400, 0.5, 1)
    end
end

local function ensureWidgets()
    local second = Match.second
    if Feed and Feed:IsValid() and Board and Board:IsValid()
        and (not second or (second.widget and second.widget:IsValid())) then return end
    if now() < nextWidgetTry then return end
    nextWidgetTry = now() + 1
    widgetTries = widgetTries + 1
    if not (Feed and Feed:IsValid()) then
        Feed = createWidget(FEED_CLASS, 40)
        if Feed then
            ScoreStrip.bind(Feed)
            Steps.mark("feed build line")
            Match.stripFit = ScoreStrip.fit.feed(Feed, Icons, FONT_ROLES, Rows.ROWS)
            Steps.mark("feed fonts")
            if HudHidden then setVisible(Feed, false) end
            local okE, edge = pcall(function() return Feed.FeedEdge0 end)
            local okV, isRow = pcall(function() return edge:IsValid() end)
            if Match then Match.legacyFeed = not (okE and okV and isRow) end
            if Match and Match.legacyFeed then
                Log("the UI container has no feed rows (an older CE runtime): text feed")
            end
            -- A new widget starts bare: the rows come back from the model.
            if Match then
                Match.feed = Rows.new()
                Match.respawnShown, Match.respawnLabel, Match.clockText = nil, nil, nil
                ScoreStrip.setup(Match, Feed)
                if second then
                    setVisible(Feed.Watermark, false)
                    Split.place(second, Feed, false, Rows, Match.feed)
                end
                boardDirty = true
            end
        end
    end
    if not (Board and Board:IsValid()) then
        Board = createWidget(BOARD_CLASS, 45)
        -- A new board is filled from the model, as the feed is.
        if Board then
            Match.boardPaint = nil
            L.bind(Board, "scoreboard")
            Match.boardFit = ScoreStrip.fit.board(Board, Icons, BOARD_FONT_ROLES, SCORE_ROWS)
            Steps.mark("board fonts")
            setVisible(Board, false)
            boardDirty = true
        end
        -- Made a tick after the feed (SetupBudget): ask again next tick.
        if not Board then nextWidgetTry = now() end
    end
    if second and not (second.widget and second.widget:IsValid()) then
        local pc = Split.controller(Engine)
        local widget = pc and createWidget(FEED_CLASS, 40, pc)
        if widget then
            second.widget = widget
            ScoreStrip.bind(widget)
            second.stripFit = ScoreStrip.fit.feed(widget, Icons, FONT_ROLES, Rows.ROWS)
            if HudHidden then setVisible(widget, false) end
            second.respawnShown, second.respawnLabel, second.clockText = nil, nil, nil
            second.feed = Rows.new()
            ScoreStrip.setup(second, widget)
            Split.place(second, widget, true, Rows, second.feed)
            boardDirty = true
            Steps.mark("guest HUD")
        elseif Board and widgetTries < 4 then
            nextWidgetTry = now()
        end
    end
    if Feed and Board and (not second or second.widget) then
        Log(second and "both local HUDs and scoreboard up" or "kill feed and scoreboard up")
        Steps.mark("widgets up")
        refreshNames()
        Steps.mark("names for the board")
    elseif widgetTries == 30 then
        Log("WIDGETS MISSING after 30 s (is pakchunk984-MJOLNIRUI installed?)")
    end
end

-- The game may switch language without changing worlds. Refresh on the
-- game-thread poll, never in the animation hook. Leave delivered events,
-- player names and the match's canonical result alone.
function ScoreStrip.refreshLanguage(t)
    if t < Match.nextLanguage then return end
    Match.nextLanguage = t + 2
    if not L.refresh() then return end
    Match.boardPaint = nil
    boardDirty = true
    local function feed(view, widget)
        if not (widget and widget:IsValid()) then return end
        ScoreStrip.bind(widget)
        if view.stripFit then view.stripFit.goal = nil end
        view.strip = {}
        view.respawnLabel = nil
    end
    feed(Match, Feed)
    if Match.second then feed(Match.second, Match.second.widget) end
    if Board and Board:IsValid() then L.bind(Board, "scoreboard") end
    if Chat.refreshLanguage then pcall(Chat.refreshLanguage) end
    if Tactical then pcall(Tactical.refreshLanguage) end
    pcall(Podium.refreshLanguage)
end

--- Every frame, the feed and the bars move (animate). The poll runs ten
--- times a second; animation needs the frame, so this hooks the game's
--- player controller tick, as MJOLNIRFlyCam does. The hook is never
--- removed (tearing a trampoline out of a hot per-frame function crashed the
--- game); a level change collects the hooked function, so each new one is
--- hooked again. A host's tick runs once per player controller each frame:
--- the second call in a frame does nothing. The same hook times every frame
--- for the hitch log (Scripts/hitches.lua), on every map, match or not.
local TICK_FUNCTION = "/Game/Blueprints/BP_MeteoritePlayerController.BP_MeteoritePlayerController_C:ReceiveTick"
local FrameHook = { fn = nil, last = -1, errors = 0, hitchErrors = 0, nextTry = 0 }

local function ensureFrameHook()
    if FrameHook.fn and FrameHook.fn:IsValid() then return end
    -- The controller Blueprint may still be loading.
    if now() < FrameHook.nextTry then return end
    FrameHook.nextTry = now() + 5
    local fn = Icons.load(TICK_FUNCTION, true)
    if not fn then return end
    local hooked = pcall(RegisterHook, TICK_FUNCTION, function(ctx)
        local t = now()
        local primary, address, other
        if FrameHook.hitchErrors < 10 then
            local okH, controller, id, secondary = pcall(Hitches.frame, ctx, t)
            if okH then
                primary, address, other = controller, id, secondary
            else
                FrameHook.hitchErrors = FrameHook.hitchErrors + 1
                if FrameHook.hitchErrors == 10 then Log("hitch log off after repeated errors: " .. tostring(controller)) end
            end
        end
        -- Before the gate below, which may pass only a client's controller on a host.
        if Match then pcall(Markers.frame, Match, primary, t, ctx, address, other) end
        if WarfareSites.frame then pcall(WarfareSites.frame, t) end
        if Podium.busy() then pcall(Podium.view, ctx) end
        if t - FrameHook.last < 0.004 or FrameHook.errors >= 10 then return end
        FrameHook.last = t
        if Match then pcall(BoardPin.sample, t, primary) end
        local okA, err = pcall(animate, t)
        if okA and Match then okA, err = pcall(Chat.frame, t) end
        pcall(Podium.frame, t)
        if not okA then
            FrameHook.errors = FrameHook.errors + 1
            if FrameHook.errors == 10 then Log("frame animation off after repeated errors: " .. tostring(err)) end
        end
    end)
    if hooked then
        FrameHook.fn = fn
        Log("frame hook armed")
    end
end

local function endMatch()
    GameHud.place.reset()
    -- The game's medal row went with its world: the replay below only counts.
    MedalBook.native.reset()
    -- Travel can beat a guest's next poll. Only an explicit end belongs
    -- in the report. Replay the final scores with the saved seat data,
    -- never actors from the departing world or the new menu's roster.
    if Match and not Match.host and not Match.over then
        local ending = Match.warfareEnd
        for _, inc in ipairs(Queue) do
            inc.biped, inc.victimBiped = nil, nil
            if inc.name == "round_over" or inc.name == "game_over" then ending = true end
        end
        if ending then
            Match.leaving = true
            drain()
            if Match.warfareEnd and not Match.over then finishMatch(Match.warfareEnd.how) end
        end
    end
    if Tactical then Tactical.close(true) end
    Podium.forget()
    local okChat, errChat = pcall(Chat.finish)
    if not okChat then Log("chat: " .. tostring(errChat)) end
    if Match and MatchLog.recording() then
        logSafely("finish", MatchLog.finish, Match, Scoreboard, LOCAL_PLAYER, "abandoned", now())
    end
    Bots.stop()
    widgetTries = 0
    if Feed and Feed:IsValid() then setVisible(Feed, false) end
    local guest = Match and Match.second and Match.second.widget
    if guest and guest:IsValid() then setVisible(guest, false) end
    if Board and Board:IsValid() then setVisible(Board, false) end
    if Match then Markers.hide(Match) end
    SoftKillBanner.hide()
    Match, Feed, Board = nil, nil, nil
    Queue = {}
    -- The bots heard belong to the match that ended: kept, a client put them
    -- in the next match's seats with no side, under AWAITING ASSIGNMENT
    -- (two bots from a King match on a later Team Slayer board, playtest
    -- 2026-11-07, #349). The next match's roster comes after this, while
    -- that map loads.
    HeardBots, HeardSides = nil, nil
    HeardTeams = nil
end

--- `mjolnir_feed_demo` (Scripts/demo.lua): the feed's lines, a medal and the
--- bars, played through the HUD's own drawing with made-up names. Nothing it
--- shows is counted.
local DemoRun = { steps = nil, at = 0 }

local function demoTick()
    if not (DemoRun.steps and Match) then return end
    local t = now()
    local left = {}
    for _, s in ipairs(DemoRun.steps) do
        if t - DemoRun.at < s[1] then
            left[#left + 1] = s
        else
            local you = s[3] == "YOU"
            local lead = you and short(nameOf(LOCAL_PLAYER)) or s[3]
            local leadColor = you and YOU or FEED.name
            local leadAvatar = you and avatarOf(LOCAL_PLAYER) or nil
            if s[2] == "kill" then
                local shown = Icons.forKill(s[5], s[6])
                local victimYou = s[4] == "YOU"
                feedPush({ lead = lead, leadColor = leadColor, leadAvatar = leadAvatar,
                    weapon = shown.weapon, weaponGlyph = shown.glyph,
                    mod = shown.mod, modColor = shown.mod == "Headshot" and FEED.headshot or nil,
                    tail = victimYou and short(nameOf(LOCAL_PLAYER)) or s[4], tailColor = victimYou and YOU or FEED.name,
                    tailAvatar = victimYou and avatarOf(LOCAL_PLAYER) or nil,
                    note = shown.note, noteColor = FEED.words, accent = leadColor, you = you or victimYou })
            elseif s[2] == "medal" or s[2] == "event" then
                local c = FEED[s[5]]
                if s[2] == "medal" then
                    feedPush({ medal = s[7], glyph = s[5], glyphColor = FEED[s[6]], lead = lead, leadColor = leadColor,
                        leadAvatar = leadAvatar, tail = s[4], tailColor = FEED[s[6]], accent = FEED[s[6]], you = you })
                    if you and not MedalBook.native.show(s[7], LOCAL_PLAYER) then
                        Anim.callout(Match.anim, { title = L.upper(s[4]), medal = s[7],
                            glyph = s[5], color = FEED[s[6]] }, t)
                    end
                else
                    feedPush({ glyph = s[4], glyphColor = c, lead = lead, leadColor = leadColor, tail = s[6],
                        tailColor = FEED.words, accent = c, you = you })
                end
            elseif s[2] == "respawn" then
                if s[3] == "dead" then
                    Match.dead, Match.respawnTicks, Match.diedAt, Match.lastRespawnTick = true, 0, t, nil
                elseif s[3] == "tick" then
                    Match.respawnTicks, Match.lastRespawnTick = (Match.respawnTicks or 0) + 1, t
                else
                    Match.dead = false
                end
            elseif s[2] == "bars" then
                -- The preview specifies a fraction and a score together.
                -- Match the target and ticks to them even in a flag game.
                if s[3] > 0 then
                    Match.demoGoal = math.floor(s[4] / s[3] + 0.5)
                    boardDirty = true
                end
                Anim.bar(Match.anim, "Left", s[3], t); Anim.value(Match.anim, "Left", s[4], t)
                Anim.bar(Match.anim, "Right", s[5], t); Anim.value(Match.anim, "Right", s[6], t)
                setText(Feed.ScoreLeftValue, tostring(s[4])); setText(Feed.ScoreRightValue, tostring(s[6]))
            end
        end
    end
    DemoRun.steps = #left > 0 and left or nil
end

--- Whether the actor at `address` is a player's biped (their spawns name
--- it): a Spartan bot is the players' own class.
local function isPlayerBiped(address)
    for index, p in pairs(Match and Match.players or {}) do
        if index <= 15 and p.biped then
            local ok, at = pcall(function() return p.biped:GetAddress() end)
            if ok and at == address then return true end
        end
    end
    return false
end

--- A bot killed a bot: the simulation raises no incident when an AI kills an
--- AI, so the HUD queues the `Kill` it would have, by seat, with the two
--- bipeds and the damage it read from the victim's actor.
local function botKill(killer, victim, death)
    if not Match or #Queue >= 64 then return end
    Queue[#Queue + 1] = { name = "kill", cause = killer, effect = victim, at = now(), biped = death.by,
        victimBiped = death.actor, damage = death.damage, modifier = death.modifier }
end

--- Bots for this match (Scripts/bots.lua): each gets a seat on the board
--- under its name, and is alive again each time it is placed (an AI raises
--- no `player_spawn`). In a team game it plays for a side, which its biped
--- reports too once it has one.
local function startBots(count, kind, level)
    Bots.stop()
    if not (Match and Match.host) or count <= 0 then return end
    Bots.begin(count, now(), function(index, name, side)
        local p = stats(index)
        -- AI has no native spawn incident. Clear the remote board's dead
        -- marker on re-entry, just as we do on the host.
        if p.dead and not Match.over then
            pcall(Relay.send, { { name = "player_spawn", cause = index, effect = -1 } })
        end
        p.name, p.bot, p.dead, p.left = name, true, false, nil
        if side then p.team = side end
        boardDirty = true
    end, { kind = kind or Bots.wantedKind(LOADER_DIR), level = level or Bots.wantedLevel(LOADER_DIR),
        isPlayer = isPlayerBiped, teams = Match.mode.teams, onKill = botKill, map = Match.code })
end

--- The host changes how many bots play (`/bots`, `mjolnir_bots`): the ones
--- playing stay, new ones are placed, the last ones past `count` leave.
--- Returns what to tell the host.
local function setBots(count, kind, level)
    if not (Match and Match.host) then return L("hud.bots.host_only", "Only the host can change the bots.") end
    count = math.max(0, math.min(math.floor(count), 15))
    if kind or level or not Bots.active() then
        -- Another kind or level: the bots there are leave, the new ones come in.
        for _, seat in ipairs(Bots.seats()) do
            local p = stats(seat.index)
            -- The seat is someone else's when it is taken again.
            p.left, p.kills, p.rawKills, p.assists, p.deaths, p.suicides = true, 0, 0, 0, 0, 0
        end
        startBots(count, kind, level)
    else
        for _, index in ipairs(Bots.resize(count, now())) do
            stats(index).left = true
        end
        if count == 0 then Bots.stop() end
    end
    boardDirty = true
    if count == 0 then return L("hud.bots.none", "No bots.") end
    return L.plural("hud.bots.set", count, "{count} bot. Maps built without bot squads have none.",
        "{count} bots. Maps built without bot squads have none.")
end

--- `mjolnir_bots <n>`: this match's bots, as `/bots <n>` in chat sets them
--- (the host's game settings set the number each match starts with).
pcall(RegisterConsoleCommandHandler, "mjolnir_bots", function(_, args, ar)
    local n = tonumber(args and args[1]) or 0
    ExecuteInGameThread(function() Log("bots: " .. setBots(n)) end)
    pcall(function() ar:Log(L.plural("hud.console.bots", n, "MJOLNIR HUD: {count} bot", "MJOLNIR HUD: {count} bots")) end)
    return true
end)

-- Preview an incident through the real overlay without submitting a
-- synthetic incident or changing the match, report, relay or announcer.
pcall(RegisterConsoleCommandHandler, "mjolnir_medal_demo", function(_, args, ar)
    local name = string.lower(args and args[1] or "multikill_x4")
    if not Match or Match.over then
        pcall(function() ar:Log(L("hud.console.medal_start", "MJOLNIR HUD: start a MJOLNIR match to preview medals")) end)
        return true
    end
    local info = #name <= 64 and name:match("^[%w_]+$") and (MedalBook.info(name) or MedalBook.personalInfo(name))
    if not info or info.show == Medals.HIDDEN then
        pcall(function() ar:Log(L("hud.console.medal_help", "MJOLNIR HUD: use a medal incident such as multikill_x4 or hero")) end)
        return true
    end
    local match = Match
    ExecuteInGameThread(function()
        if Match ~= match or Match.over then return end
        MedalBook.announce({ { name = name, cause = LOCAL_PLAYER, title = info.title,
            glyph = info.glyph, colour = info.colour, show = info.show } }, {})
    end)
    pcall(function() ar:Log(L("hud.console.preview", "MJOLNIR HUD: previewing {medal}", { medal = L.medal(name, info.title) })) end)
    return true
end)

pcall(RegisterConsoleCommandHandler, "mjolnir_feed_demo", function(_, _, ar)
    local Demo = dofile(MOD_DIR .. "\\Scripts\\demo.lua")
    ExecuteInGameThread(function()
        if not Match then return end
        DemoRun.steps, DemoRun.at, Match.demoUntil = {}, now(), now() + Demo.SECONDS
        boardDirty = true
        for _, s in ipairs(Demo.STEPS) do DemoRun.steps[#DemoRun.steps + 1] = s end
    end)
    pcall(function() ar:Log(L("hud.console.demo", "MJOLNIR HUD: feed demo started")) end)
    return true
end)

local function tick()
    SetupBudget.tick = SetupBudget.tick + 1
    local pc = playerController()
    local world = pc and pc:GetWorld()
    local code = world and scenarioOf(world)
    local okHitches, timed = pcall(Hitches.poll, pc, code)
    if not okHitches then
        Log("hitch log: " .. tostring(timed))
    elseif timed then
        ensureFrameHook()
    end
    Steps.mark("hitch log")
    if code ~= lastWorld then
        local running = runningMatch()
        local shared = code == "FRONTEND" or (running and code == running.code)
        pcall(GameHud.voice.reset, not code and "loading" or shared and "waiting" or nil)
        lastWorld = code
        -- The last world's bipeds are gone; campaign missions make hundreds.
        pcall(Bipeds.prune)
        -- Again without a match: the podium has something to put back that
        -- takes a player, and there may have been none as its map went.
        if Match then endMatch() else Podium.forget() end
        if running and code == running.code then startMatch(running, code) end
    elseif not Match and code and now() >= nextRunningCheck then
        -- A player who joins a match under way is in its world before the
        -- level loader knows the match: look again once a second.
        nextRunningCheck = now() + 1
        local running = runningMatch()
        if running and code == running.code then
            startMatch(running, code)
        else
            pcall(Split.firefight, Engine, pc, code)
        end
    end
    Steps.mark("match start")
    if not Match then
        Queue = {}
        if code then GameHud.voice.tick(pc, nil, code == "FRONTEND", false) end
        publishPresence(nil, LOCAL_PLAYER)
        Steps.mark("presence")
        preloadClasses(code, pc)
        Steps.mark("class preload")
        return
    end
    hookIncidents()
    if incidentHooked then MedalBook.native.arm(SetupBudget.take) end
    Steps.mark("incident hook")
    armTagWatch(pc)
    Steps.mark("name tag watch")
    ensureWidgets()
    ScoreStrip.refreshLanguage(now())
    pcall(Split.hush)
    Steps.mark("widgets")
    ensureFrameHook()
    if incidentHooked then GameHud.deaths.arm(SetupBudget.take) end
    Steps.mark("frame hook")
    if not Match.over then
        refreshLocalPlayer()
        Match.host = isHostWorld(pc)
        Standings.tick(pc)
    end
    Steps.mark("local player")
    pcall(findBipeds)
    Steps.mark("bipeds")
    local guest = Match.second and Split.controller(Engine)
    if Markers.tick(Match, now(), pc, HudHidden, LOCAL_PLAYER, code, guest) then boardDirty = true end
    if SoftKillBanner and SoftKillBanner.tick then pcall(SoftKillBanner.tick, pc, HudHidden) end
    Steps.mark("markers")
    -- The host finds its fireteam's controllers once, then as they come; a
    -- few seconds in, off the tick that makes the widgets. Start bots on
    -- a separate poll in case the controller query needs its fallback.
    if Match.host and not Match.relayArmed and now() - Match.startedAt > 3 then
        Match.relayArmed = true
        pcall(Relay.arm, GameHud.existing(pc, "/Script/Engine.PlayerController"))
    elseif Match.host and Match.relayArmed and not Match.botsChecked and now() - Match.startedAt > 3 then
        Match.botsChecked = true
        startBots(Bots.wanted(LOADER_DIR))
    end
    Steps.mark("relay and bot start")
    -- The humans in seat order: `player_get <n>` is the nth player there is.
    -- Their bipeds tell the bots where each side is.
    local humans = {}
    for index = 0, 15 do
        local p = Match.players[index]
        if p and not p.left then
            humans[#humans + 1] = { nth = #humans, team = Scoreboard.team(p.team), biped = p.biped, dead = p.dead }
        end
    end
    local okBots, errBots = pcall(Bots.tick, now(), humans)
    if not okBots then Log("bots: " .. tostring(errBots)) end
    Steps.mark("bots")
    if now() >= (Match.nextBotRoster or 0) then
        Match.nextBotRoster = now() + 1
        syncBotNames()
        syncTeams()
        Standings.sync()
        Steps.mark("bot names and teams")
    end
    local refreshed = now() >= nextRosterRefresh
    -- Check ownership before applying this batch's teams and points. A
    -- missed quit can otherwise put the incoming biped's team on the old
    -- row. A queued quit holds its seat back until the actual arrival.
    if not refreshed then
        for _, inc in ipairs(Queue) do
            local name = inc.name
            if name == "player_joined" or name == "player_rejoined" or name == "player_spawn"
                or name == "round_over" or name == "game_over" then
                refreshed = true
                break
            end
        end
    end
    if refreshed then
        nextRosterRefresh = now() + 1
        refreshNames()
        boardDirty = true
        Steps.mark("names")
    end
    GameHud.place.tick(pc, Match, 1, L.language, refreshed)
    GameHud.place.tick(guest, Match, 2, L.language, refreshed)
    Steps.mark("motion tracker")
    if Match.joins and #Match.joins > 0 then announceJoins() end
    if Match.leave and #Match.leave.held > 0 then announceLeaves() end
    Steps.mark("joins and leaves")
    -- Before the drain: the host's log is recording by the first incident.
    logSafely("tick", matchLogTick, pc)
    Steps.mark("match log")
    pcall(BoardPin.sample, now(), pc)
    local okChat, errChat = pcall(Chat.tick, Match)
    if not okChat then Log("chat: " .. tostring(errChat)) end
    Steps.mark("chat")
    if Tactical then
        local okMap, errMap = pcall(Tactical.tick)
        if not okMap then Tactical.close(); Log("tactical map: " .. tostring(errMap)) end
    end
    if WarfareSites.tick then
        local okZones, errZones = pcall(WarfareSites.tick, pc)
        if not okZones then Log("warfare zones: " .. tostring(errZones)) end
    end
    Steps.mark("map and zones")
    drain()
    Steps.mark("incidents")
    if Match.warfareEnd and not Match.over then
        local snapshot = Match.warfare and Match.warfare.snapshot
        if (snapshot and snapshot.phase == 3) or now() >= Match.warfareEnd.at then
            finishMatch(Match.warfareEnd.how)
        end
    end
    -- The match over time, for the post-game charts (Scoreboard.sample).
    if not Match.over then Scoreboard.sample(Match, now()) end
    publishPresence(presencePlayerKnown and Match or nil, LOCAL_PLAYER)
    demoTick()
    if Match.demoUntil and now() >= Match.demoUntil then
        Match.demoUntil, Match.demoGoal = nil, nil
        boardDirty = true
    end
    Steps.mark("samples and presence")
    sweepTags()
    Steps.mark("name tags")
    local second = Match.second
    ScoreStrip.respawn(Match, Feed)
    ScoreStrip.clock(Match, Feed)
    if second then
        ScoreStrip.respawn(second, second.widget)
        ScoreStrip.clock(second, second.widget)
    end
    Steps.mark("respawn and clock")
    -- Everything of the match's end is known by now. While there is a podium
    -- the final standings wait: they are on Tab, as in the match.
    Podium.tick(now())
    Steps.mark("podium")
    local held = boardHeld(pc, Match) or Match.over ~= nil and not Podium.busy()
    local guestHeld = not held and guest ~= nil and boardHeld(guest, second) or false
    if guestHeld ~= BoardPin.guest then BoardPin.guest, boardDirty = guestHeld, true end
    held = held or guestHeld
    if Match.travelAt and now() >= Match.travelAt then
        Match.travelAt = nil
        Podium.travel()
        Log("the match is over: taking the fireteam back to the lobby")
        pcall(function()
            Icons.system():ExecuteConsoleCommand(world, LOBBY_TRAVEL, pc)
        end)
    end
    if held ~= boardShown then
        boardShown = held
        if held then
            boardDirty = true
            Match.boardOpenAt = now()
        else
            GameHud.mutes.close()
        end
        setVisible(Board, held and (not HudHidden or Podium.up()))
    end
    ScoreStrip.visibility(Match, Feed)
    if second then ScoreStrip.visibility(second, second.widget) end
    -- The game's HUD hidden (MJOLNIRFlyCam's F7, the podium): ours goes with
    -- it, and comes back as it was. The podium keeps the board and the chat.
    local hidden = not hudShown(pc)
    if hidden ~= HudHidden then
        HudHidden = hidden
        if Feed and Feed:IsValid() then setVisible(Feed, not hidden) end
        if second and second.widget and second.widget:IsValid() then setVisible(second.widget, not hidden) end
        if Board and Board:IsValid() then setVisible(Board, boardShown and (not hidden or Podium.up())) end
        sweepTags(true)
        Markers.follow(Match, now(), pc, hidden, LOCAL_PLAYER, code, guest)
    end
    MedalBook.native.tick(pc, presencePlayerKnown and not second and not Match.over and LOCAL_PLAYER or nil, hidden)
    GameHud.voice.tick(pc, Match, false, hidden and not Match.over, boardShown)
    Chat.layout(MedalBook.native.room(), boardShown and Board and Board:IsValid())
    -- Each player's death panel, and their feed clear of it.
    local tall = Split.height(second and second.aspect or 16 / 9)
    Rows.lift(Match.feed, GameHud.deaths.tick(pc, Match, Match.over, tall), now())
    if second then Rows.lift(second.feed, GameHud.deaths.tick(guest, second, Match.over, tall), now()) end
    Steps.mark("board state")
    if boardDirty then
        boardDirty = false
        ScoreStrip.draw(Match, Feed, LOCAL_PLAYER, second and second.index)
        if second then ScoreStrip.draw(second, second.widget, second.index, LOCAL_PLAYER) end
        if boardShown then drawBoard(pc, refreshed) end
        Steps.mark("board")
    end
    -- The per-frame hook animates between polls; the poll draws too, so the
    -- HUD still moves (at its rate) if the hook never armed.
    animate(now())
    pcall(Chat.frame, now())
    pcall(Podium.frame, now())
    Steps.mark("animate")
end

-- Lua 5.4.7 in UE4SS finalizes temporary object handles on the game thread.
-- As in LevelLoader, collect young objects at 5% growth. In the HUD feed
-- replay this reduced a typical sweep from over 390 KB to about 95 KB.
pcall(collectgarbage, "generational", 5, 100)

--- A tick that holds the game thread past 50 ms is logged (at most every
--- 30 s) with its longest steps (Steps): a CTF host froze ~250 ms every
--- 3.24 s in Lua, and nothing said which mod's loop it was (playtest,
--- 2026-10-03).
local slowReportedAt = -100
local function poll()
    Steps.reset()
    local started = Steps.at
    local ok, err = pcall(tick)
    if not ok then Log("tick: " .. tostring(err)) end
    local took = os.clock() - started
    Hitches.work("Hud", "tick", started, took)
    if took > 0.05 and started - slowReportedAt > 30 then
        slowReportedAt = started
        Steps.mark("the rest")
        Log(string.format("slow: the HUD tick held the game thread %.0f ms (%s)", took * 1000, Steps.summary()))
    end
    ExecuteInGameThreadWithDelay(POLL_MS, poll)
end

pcall(RegisterConsoleCommandHandler, "mjolnir_voice", function(_, args, ar)
    local line = GameHud.voice.command(args and args[1])
    Log(line)
    pcall(function() ar:Log(line) end)
    return true
end)

pcall(RegisterConsoleCommandHandler, "mjolnir_scoreboard", function(_, args, ar)
    local on = tostring(args and args[1] or ""):lower()
    BoardPin.on = on == "on" or on == "1"
    pcall(function()
        ar:Log(BoardPin.on and L("hud.console.board_pin", "MJOLNIR HUD: scoreboard kept up")
            or L("hud.console.board_tab", "MJOLNIR HUD: scoreboard on Tab"))
    end)
    return true
end)

-- What the hill and the Juggernaut's marker know of each player, to
-- UE4SS.log: a two-PC test reads it on a client.
pcall(RegisterConsoleCommandHandler, "mjolnir_markers", function(_, _, ar)
    ExecuteInGameThread(function()
        local okD, said = pcall(Markers.describe, Match, playerController(), LOCAL_PLAYER)
        Log(okD and ("markers: " .. tostring(said)) or ("mjolnir_markers: " .. tostring(said)))
    end)
    pcall(function() ar:Log(L("hud.console.log", "MJOLNIR HUD: see UE4SS.log")) end)
    return true
end)

pcall(RegisterConsoleCommandHandler, "mjolnir_hitches", function(_, args, ar)
    ExecuteInGameThread(function()
        local okC, said = pcall(Hitches.command, args)
        Log(okC and said or ("mjolnir_hitches: " .. tostring(said)))
    end)
    pcall(function() ar:Log(L("hud.console.log", "MJOLNIR HUD: see UE4SS.log")) end)
    return true
end)

pcall(RegisterConsoleCommandHandler, "mjolnir_bench", function(_, args, ar)
    ExecuteInGameThread(function()
        local okC, said = pcall(Bench.command, args)
        Log(okC and said or ("mjolnir_bench: " .. tostring(said)))
    end)
    pcall(function() ar:Log(L("hud.console.log", "MJOLNIR HUD: see UE4SS.log")) end)
    return true
end)

Hitches.init({ log = Log, file = MOD_DIR .. "\\hitches.log", settings = Bench.settings })
-- Benches (Scripts/bench.lua) take their turns on the hitch log's frames.
Bench.init({
    resident = Icons.resident,
    log = Log,
    file = MOD_DIR .. "\\bench.log",
    -- /bench's report goes out as bench_<id>.json through the outbox
    -- MJOLNIRLobby sends match records from.
    dir = MOD_DIR,
    queue = MatchLog.queue,
    version = (readFile(MOD_DIR .. "\\mod.json") or ""):match('"version"%s*:%s*"([^"]+)"'),
    pc = playerController,
    liveFor = Hitches.liveSeconds,
    map = function()
        local pc = playerController()
        return pc and scenarioOf(pc:GetWorld()) or "?"
    end,
})
Hitches.listen(Bench.frame)
--- Pelican Warfare jumps. A fireteam client's rider asks its host to leave
--- the cabin (MJOLNIR|wjump|<seat>, ServerExecRPC): the host owns
--- vehicle seats, so only its native code can detach a rider. When any rider
--- leaves a Pelican the host tells that rider's team, and only that team, in
--- the feed (MJOLNIR|wjumped|<Red|Blue>|<name>, ClientMessage), the way a
--- team chat line goes.
do
    local JUMP_ASK, JUMP_LINE, CHUTE_MSG, STAGE_MSG = "MJOLNIR|wjump|", "MJOLNIR|wjumped|", "MJOLNIR|wchute|", "MJOLNIR|wstage|"
    local remoteJump = package.loadlib(warfareDll, "mjolnir_warfare_remote_jump")
    -- Absent from a lobby DLL older than 0.38.5: the pull is then only drawn.
    local remotePull = package.loadlib(warfareDll, "mjolnir_warfare_remote_canopy")
    local function jumperTeam(name)
        if not (Match and name) then return nil end
        for _, p in pairs(Match.players) do
            if p.name == name then return Scoreboard.team(p.team) end
        end
        return nil
    end
    local function line(side, name)
        feedPush({ lead = short(name), leadColor = TEAM_COLORS[side] or FEED.name,
            tail = L("hud.feed.jump", "jumped from the Pelican"), tailColor = FEED.words })
    end
    function WarfareJump.request(index)
        local pc = playerController()
        if pc then pcall(function() pc:ServerExecRPC(JUMP_ASK .. tostring(index)) end) end
    end
    --- Tell the host that this client's local rider opened their parachute.
    function WarfareJump.chute(index)
        if not (Match and not Match.host and type(index) == "number" and index >= 0 and index <= 15) then return end
        local pc = playerController()
        if pc then pcall(function() pc:ServerExecRPC(CHUTE_MSG .. tostring(index)) end) end
    end
    --- Broadcast a player's cosmetic drop stage (0/2/3/4/5) from host to clients:
    --- native warfare_core only steps remote players on the host, so clients
    --- otherwise see every other player stuck at stage 0.
    function WarfareJump.stage(index, stage)
        if not (Match and Match.host and type(index) == "number" and index >= 0 and index <= 15) then return end
        local msg = STAGE_MSG .. tostring(index) .. "|" .. tostring(stage)
        local kind = FName("MJOLNIR")
        for _, pc in ipairs(Relay.controllers()) do
            pcall(function() pc:ClientMessage(msg, kind, 0) end)
        end
    end
    --- On the host, from the RPC hook: true when `text` was a jump or chute message.
    --- A pull opens the host's copy of that descent too (remotePull), so its
    --- landing is judged under canopy (#490), and draws the canopy.
    function WarfareJump.take(text)
        if type(text) ~= "string" then return false end
        if text:sub(1, #CHUTE_MSG) == CHUTE_MSG then
            local index = text:match("^MJOLNIR|wchute|(%d+)$")
            local seat = index and tonumber(index)
            if seat and seat >= 0 and seat <= 15 then
                ExecuteInGameThread(function()
                    if not (Match and Match.host) then return end
                    if remotePull then
                        local ok, held = pcall(remotePull, seat)
                        Log("warfare: player " .. seat .. " pulled the parachute "
                            .. ((ok and held) and "(the host's descent opens too)" or "(ignored: not a remote rider in the air)"))
                    end
                    if Match.warfare and Match.warfare.remoteCanopy then Match.warfare.remoteCanopy(seat) end
                end)
            end
            return true
        end
        if text:sub(1, #JUMP_ASK) ~= JUMP_ASK then return false end
        local index = text:match("^MJOLNIR|wjump|(%d+)$")
        if index and remoteJump then
            ExecuteInGameThread(function()
                if not (Match and Match.host) then return end
                local ok, queued = pcall(remoteJump, tonumber(index))
                Log("warfare: player " .. index .. " jump " .. ((ok and queued) and "relayed" or "ignored (not a seated remote rider)"))
            end)
        end
        return true
    end
    function WarfareJump.jumped(index, team)
        if not (Match and Match.host) then return end
        local side = TEAM_NAMES[team]
        if not side then return end
        local name = nameOf(index, true)
        local msg = JUMP_LINE .. side .. "|" .. (tostring(name):gsub("[|%z\1-\31\127]", ""))
        local kind = FName("MJOLNIR")
        local sent = 0
        for _, pc in ipairs(Relay.controllers()) do
            local okN, pname = pcall(function() return pc.PlayerState:GetPlayerName():ToString() end)
            if okN and jumperTeam(pname) == side then
                if pcall(function() pc:ClientMessage(msg, kind, 0) end) then sent = sent + 1 end
            end
        end
        if Scoreboard.team(stats(LOCAL_PLAYER).team) == side then line(side, name) end
        Log("warfare: " .. tostring(name) .. " (" .. side .. ") jumped; told " .. sent .. " teammate(s)")
    end
    --- On a client, from the relay: true when `text` was a jump, stage or chute line.
    function WarfareJump.heard(text)
        if type(text) ~= "string" then return false end
        if text:sub(1, #STAGE_MSG) == STAGE_MSG then
            local index, st = text:match("^MJOLNIR|wstage|(%d+)|(%d+)$")
            local seat, stage = index and tonumber(index), st and tonumber(st)
            if seat and stage and seat >= 0 and seat <= 15 and Match and not Match.host
                and Match.warfare and Match.warfare.remoteStage then
                Match.warfare.remoteStage(seat, stage)
            end
            return true
        end
        if text:sub(1, #CHUTE_MSG) == CHUTE_MSG then
            local index = text:match("^MJOLNIR|wchute|(%d+)$")
            local seat = index and tonumber(index)
            if seat and seat >= 0 and seat <= 15 and Match and not Match.host
                and Match.warfare and Match.warfare.remoteCanopy then
                Match.warfare.remoteCanopy(seat)
            end
            return true
        end
        if text:sub(1, #JUMP_LINE) ~= JUMP_LINE then return false end
        local side, name = text:match("^MJOLNIR|wjumped|(%a+)|(.*)$")
        if side and Match and not Match.host then line(side, name) end
        return true
    end
end

-- Match chat (Scripts/chat.lua): what it needs of the match, read as used.
Chat.init({
    resident = Icons.resident,
    takeSetup = SetupBudget.take,
    fit = ScoreStrip.fit,
    dir = MOD_DIR,
    playerText = PlayerText,
    log = Log,
    now = now,
    pc = playerController,
    createWidget = createWidget,
    font = Icons.font,
    match = function() return Match ~= nil end,
    split = function() return Match and Match.second ~= nil end,
    isHost = function() return Match ~= nil and Match.host == true end,
    teams = function() return Match ~= nil and Match.mode.teams == true end,
    localTeam = function()
        return Match and Match.mode.teams and Scoreboard.team(stats(LOCAL_PLAYER).team) or nil
    end,
    teamColor = function()
        return TEAM_COLORS[Match and Scoreboard.team(stats(LOCAL_PLAYER).team) or ""] or FEED.name
    end,
    localName = function()
        local okN, name = pcall(function() return playerController().PlayerState:GetPlayerName():ToString() end)
        return okN and name or nil
    end,
    seatOf = function(name)
        if not (Match and name) then return nil end
        for index, p in pairs(Match.players) do
            if p.name == name then
                local team = Match.mode.teams and Scoreboard.team(p.team) or nil
                return { index = index, team = team, teamName = team and string.lower(team) or nil,
                    display = p.display, userId = p.userId }
            end
        end
        return nil
    end,
    colorOf = function(index, team)
        if team and TEAM_COLORS[team] then return TEAM_COLORS[team] end
        if index == LOCAL_PLAYER then return YOU end
        return FEED.name
    end,
    avatar = function(index) return Match and avatarOf(index) end,
    -- Slash commands (Scripts/commands.lua): the players still in the match,
    -- this machine's seat, and the console the Lobby's kick and ban answer on.
    players = function()
        local out = {}
        for index, p in pairs(Match and Match.players or {}) do
            -- Bots are not players to kick or teleport to.
            if p.name and not p.left and not p.bot then out[#out + 1] = { index = index, name = p.name, display = p.display } end
        end
        return out
    end,
    localIndex = function() return LOCAL_PLAYER end,
    console = function(command)
        local pc = playerController()
        pcall(function()
            Icons.system():ExecuteConsoleCommand(pc:GetWorld(), command, pc)
        end)
    end,
    controllers = Relay.controllers,
    matchId = function() return MatchLog.currentId() or (Match and Match.logId) end,
    queue = MatchLog.queue,
    hidden = function() return HudHidden and not Podium.up() end,
    bench = Bench.chat,
    setBots = setBots,
    pve = function(arg) return Pve.command(Match, arg, LOCAL_PLAYER, presencePlayerKnown) end,
    voice = function(index, on)
        boardDirty = true
        return GameHud.mutes.set(Match, index, presencePlayerKnown and LOCAL_PLAYER or nil, on)
    end,
    botCount = function() return Bots.count() end,
})
logSafely("init", MatchLog.init, {
    modDir = MOD_DIR,
    nameForHub = PlayerText.forHub,
    log = Log,
    version = (readFile(MOD_DIR .. "\\mod.json") or ""):match('"version"%s*:%s*"([^"]+)"'),
})

do
    local nativeDir = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLobby\\native"
    local pump = package.loadlib(nativeDir .. "\\mjolnir_lobby.dll", "mjolnir_warfare_map_pump")
    Tactical = TacticalMap.new({
        now=now, log=Log, createWidget=createWidget, fit=ScoreStrip.fit,
        gamepad=function() return Chat.controls and Chat.controls.pad end,
        displayName=PlayerText.display,
        match=function() return Match end,
        hidden=function() return HudHidden end,
        blocked=Chat.inputActive,
        localIndex=function() return LOCAL_PLAYER end,
        pump=pump,
        read=function() return readFile(nativeDir .. "\\warfare_map.txt") end,
    })
    Tactical.bind()

    -- Pelican Warfare's zone bars (Scripts/warfare_zones.lua) and a feed line
    -- whenever a site changes hands. Every client reads its own snapshot, so
    -- nothing is relayed.
    local Hill = dofile(MOD_DIR .. "\\Scripts\\hill.lua")
    local tiles = dofile(MOD_DIR .. "\\Scripts\\warfare_zones.lua").new({
        createWidget = createWidget, inside = Hill.on, fit = ScoreStrip.fit,
    })
    function WarfareSites.tick(pc)
        local w = Match and Match.warfare
        local at
        if w and w.snapshot and pc then
            local pawn = pc.Pawn
            if pawn and pawn:IsValid() then at = pawn:K2_GetActorLocation() end
        end
        tiles.tick(w and not Match.over and w.snapshot or nil, w and (w.spots and w.spots() or w.hills), at, HudHidden, now())
    end
    WarfareSites.frame = tiles.frame
    function WarfareSites.changed(i, owner, previous, site)
        local letter = string.char(64 + i)
        local function side(team) return team == 1 and "Red" or team == 2 and "Blue" or team == 3 and "Covenant" or nil end
        local taker, loser = side(owner), side(previous)
        if taker == "Covenant" then
            local color = TEAM_COLORS.Covenant
            feedPush({ glyph = "Flag", glyphColor = color, lead = L("hud.feed.covenant", "The Covenant"), leadColor = color,
                tail = L("hud.feed.took_zone", "took zone {zone}", { zone = letter }), tailColor = FEED.words, accent = color })
        elseif taker then
            local color = TEAM_COLORS[taker]
            feedPush({ glyph = "Flag", glyphColor = color, lead = Scoreboard.teamFeed(taker), leadColor = color,
                tail = L("hud.feed.captured_zone", "captured zone {zone}", { zone = letter }), tailColor = FEED.words, accent = color })
        elseif loser then
            -- Back to neutral: the team standing in it took the other's hold away.
            local by = site and (site.red and not site.blue and "Red" or site.blue and not site.red and "Blue") or nil
            -- With no team in it, Covenant standing there drained it.
            local drained = not by and loser ~= "Covenant" and site and site.covenant
            local color = drained and TEAM_COLORS.Covenant or TEAM_COLORS[by or loser]
            local lead = by and Scoreboard.teamFeed(by) or L("hud.feed.zone", "Zone {zone}", { zone = letter })
            local tail
            if by then
                tail = loser == "Covenant" and L("hud.feed.cleared_zone", "cleared zone {zone}", { zone = letter })
                    or L("hud.feed.neutralized_zone", "neutralized zone {zone}", { zone = letter })
            else
                tail = drained and L("hud.feed.drained", "was neutralized by the Covenant")
                    or L("hud.feed.neutral", "is neutral again")
            end
            feedPush({ glyph = "Flag", glyphColor = TEAM_COLORS[loser], lead = lead,
                leadColor = color, tail = tail, tailColor = FEED.words, accent = color })
        end
        Log("warfare: zone " .. letter .. " " .. tostring(loser or "neutral") .. " -> " .. tostring(taker or "neutral"))
    end
end

-- The podium (Scripts/podium.lua), its stage (Scripts/podium_stage.lua) and the
-- armor each player chose (Scripts/spartan_looks.lua), as MJOLNIRLevelLoader
-- notes and paints it. In a function of its own: the main chunk is at Lua's
-- 200 locals.
Podium = (function()
    local Stage = dofile(MOD_DIR .. "\\Scripts\\podium_stage.lua")
    local okPaint, paint = pcall(dofile, LOADER_DIR .. "\\Scripts\\armor_paint.lua")
    if not okPaint then paint = nil end
    local looks = dofile(MOD_DIR .. "\\Scripts\\spartan_looks.lua").new({
        dll = LOADER_DIR .. "\\native\\mjolnir_map_registry.dll", loadlib = package and package.loadlib,
        numbers = dofile(MOD_DIR .. "\\Scripts\\armor_parts.lua"), log = Log,
    })
    --- Whether this machine has seen a player with a body in this match.
    --- Until then their seat still has the armor of whoever sat there before.
    local function played(p)
        if p.biped or not p.unseen and p.rawKills + p.deaths + p.assists > 0 then return true end
        for _, class in ipairs(PLAYER_BIPEDS) do
            for _, actor in pairs(Bipeds.of(class)) do
                if controllerOf(actor) == p.index then return true end
            end
        end
        return false
    end
    local function each(fn)
        for _, pc in ipairs(Relay.controllers()) do pcall(fn, pc) end
    end
    local Module = dofile(MOD_DIR .. "\\Scripts\\podium.lua")
    local podium = Module.new({
        fit = ScoreStrip.fit,
        stage = Stage.new({ wardrobe = dofile(MOD_DIR .. "\\Scripts\\wardrobe.lua"), paint = paint, log = Log }),
        available = Stage.available,
        create = function() return createWidget(UI_ROOT .. "WBP_MJOLNIRPodium.WBP_MJOLNIRPodium_C", 41) end,
        font = Icons.font,
        display = PlayerText.display,
        playerName = Scoreboard.playerName,
        avatar = function(p) return avatarOf(p.index) end,
        look = function(p)
            local own = not p.bot and played(p) and looks.of(p.index)
            return own or looks.uniform(Match.mode.teams and Scoreboard.team(p.team) or nil)
        end,
        color = function(team) return TEAM_COLORS[Scoreboard.team(team) or ""] end,
        score = score, outcome = Scoreboard.outcome, totals = Scoreboard.totals,
        controller = playerController,
        guest = function() return Match and Match.second and Split.controller(Engine) end,
        hudShown = function() return hudShown(playerController()) end,
        blocked = Chat.inputActive, menu = Chat.menuOpen,
        pad = function() return Chat.controls and Chat.controls.pad end,
        others = function()
            local ids = {}
            each(function(pc) ids[#ids + 1] = pc.PlayerState:GetPlayerId() end)
            return ids
        end,
        say = function(text)
            local pc = playerController()
            if pc then pcall(function() pc:ServerExecRPC(text) end) end
        end,
        tell = function(text)
            local kind = FName("MJOLNIR")
            each(function(pc) pc:ClientMessage(text, kind, 0) end)
        end,
        now = now, log = Log,
    })
    podium.HERE, podium.SKIP, podium.latest, podium.preload = Module.HERE, Module.SKIP, Module.latest, Stage.preload
    function podium.state()
        if not Stage.available() then return "no stage in this runtime pack" end
        if Preload.trouble then return "the stage did not load in the menu: " .. Preload.trouble end
        return Preload.over and "stage loaded in the menu" or "the menu had no time to load the stage"
    end
    return podium
end)()

--- `mjolnir_podium`: the podium as the match stands, on this machine alone,
--- and back to the match.
pcall(RegisterConsoleCommandHandler, "mjolnir_podium", function(_, _, ar)
    local on = Match and not Match.over
    if on then
        ExecuteInGameThread(function()
            if Match and not Podium.begin(Match, true) then
                Log("no podium now (Forge, Theater, the HUD is off, or one is up): " .. Podium.state())
            end
        end)
    end
    pcall(function()
        ar:Log(on and L("hud.console.podium", "MJOLNIR HUD: the podium, as the match stands")
            or L("hud.console.podium_start", "MJOLNIR HUD: start a MJOLNIR match to see its podium"))
    end)
    return true
end)

Log("Module loaded.")
ExecuteInGameThreadWithDelay(5000, poll)
