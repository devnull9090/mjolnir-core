-- MJOLNIR Lobby
--
-- The MULTIPLAYER menu: a main-menu entry and the screens behind it, made from
-- the game's own widgets (Scripts/ui.lua), for the classic CE maps that
-- MJOLNIRLevelLoader installs.
--
-- HOST GAME picks a map and a mode, then shows the lobby: the fireteam panel
-- is the game's own co-op squad, so INVITE + brings friends in. START GAME
-- starts the map the way the campaign menu's Start Game does, which is the
-- only start the simulation accepts (docs/multiplayer_menu.md):
--
--   SetCampaignMode -> GetCampaignSetup -> SelectedMission/Difficulty/
--   InsertionPoint -> SetClientLobbyMission/Difficulty -> StartCountdown
--
-- The countdown is the co-op lobby's, seen by every fireteam member; when it
-- ends the game calls LaunchCampaign, which builds the scenario options (with
-- the campaign variant a bare SetAndBeginCampaign lacks) and starts the map.
-- The chosen mode reaches MJOLNIRLevelLoader as pending_variant.txt beside it,
-- read when the map starts. A multiplayer map makes no campaign checkpoints,
-- so the campaign save is never written (checked byte for byte).
--
-- MULTIPLAYER opens MJOLNIR's own lobby and map select screens
-- (WBP_MJOLNIRLobby, WBP_MJOLNIRMapSelect, "Our own screens" below), with the
-- campaign-menu screens as the fallback when the UI container is missing.
-- Public games, FIND GAMES and joins by connection string are in games.lua.

local function modDirectory()
    local source = debug.getinfo(1, "S").source or ""
    local root = source:gsub("^@", ""):gsub("/", "\\")
    for _ = 1, 2 do
        root = root:match("^(.*)\\[^\\]*$") or root
    end
    return root
end

local MOD_DIR = modDirectory()
local Locale = dofile(MOD_DIR .. "\\Scripts\\Locale.lua")
local L = Locale.install(MOD_DIR)
local Json = dofile(MOD_DIR .. "\\Scripts\\json.lua")
local UI = dofile(MOD_DIR .. "\\Scripts\\ui.lua")
UI.playerText = dofile(MOD_DIR .. "\\Scripts\\player_text.lua")
--- A module that only dresses the screens (ui_polish.lua, player_card.lua),
--- held so that nothing in it can take a screen down: a call that fails, or
--- names something the module lacks, does nothing and answers false.
function UI.guarded(inner)
    return setmetatable({}, { __index = function(self, name)
        local fn = type(inner) == "table" and inner[name] or nil
        local guard = type(fn) ~= "function" and function() return false end or function(...)
            local ok, result = pcall(fn, ...)
            if ok then return result end
            -- Said once: a pose that fails would fail on every frame.
            if not rawget(self, "failed") then
                rawset(self, "failed", true)
                UI.log("lobby dressing: " .. tostring(name) .. ": " .. tostring(result))
            end
            return false
        end
        rawset(self, name, guard)
        return guard
    end })
end
UI.polish = UI.guarded((function(ok, m)
    if not ok then UI.log("ui_polish.lua did not load: " .. tostring(m)) end
    local hasFit, fit = pcall(dofile, MOD_DIR .. "\\Scripts\\text_fit.lua")
    local hasType, hudType = pcall(dofile, (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRCore\\Scripts\\HudType.lua")
    return ok and type(m) == "table" and m.new and m.new({
        valid = UI.valid,
        hudType = hasType and hudType or nil,
        reflow = hasFit and type(fit) == "table" and fit.new and fit.new(UI.valid, ExecuteInGameThreadWithDelay) or nil,
        playerController = UI.playerController,
        navigate = function(screen, kind)
            if UI.navigation then UI.navigation.adopt(screen, kind) end
        end,
        log = UI.log,
    }) or nil
end)(pcall(dofile, MOD_DIR .. "\\Scripts\\ui_polish.lua")))
local Net = dofile(MOD_DIR .. "\\Scripts\\net.lua")
local BuildLine = dofile(MOD_DIR .. "\\Scripts\\buildline.lua")
local SquadPanel = dofile(MOD_DIR .. "\\Scripts\\squadpanel.lua")
SquadPanel.worldAddress = UI.worldAddress
SquadPanel.voice = package and package.loadlib and package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_voice_squad")
local Games = dofile(MOD_DIR .. "\\Scripts\\games.lua")
local Presence = dofile(MOD_DIR .. "\\Scripts\\presence.lua")
local Matches = dofile(MOD_DIR .. "\\Scripts\\matches.lua")
local Settings = dofile(MOD_DIR .. "\\Scripts\\settings.lua")
local MapLive = dofile(MOD_DIR .. "\\Scripts\\maplive.lua")
local Identity = dofile(MOD_DIR .. "\\Scripts\\identity.lua")
local Outdated = dofile(MOD_DIR .. "\\Scripts\\outdated.lua")
local MODS_DIR = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR
do
    local ok, blocks = pcall(dofile, MODS_DIR .. "\\MJOLNIRCore\\Scripts\\VoiceBlocks.lua")
    if ok and type(blocks) == "table" and blocks.new then UI.voiceBlocks = blocks.new(rawget(_G, "ModRef")) end
end
local LOADER_DIR = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRLevelLoader"
local log = UI.log
local retainUIClass = dofile(MOD_DIR .. "\\Scripts\\class_lifetime.lua").new({
    "WBP_MJOLNIRLobby", "WBP_MJOLNIRMapSelect", "WBP_MJOLNIRFindGames", "WBP_MJOLNIRGameSettings",
    "WBP_MJOLNIRMapDownload", "WBP_MJOLNIRGameTypeSelect", "WBP_MJOLNIRPostGame",
    "WBP_MJOLNIRTheaterBrowser",
}, log)
Presence.init({ modDir = MOD_DIR, json = Json, log = log, reportSlow = UI.reportSlow })

-- Lua's generational collector, as MJOLNIRHud and MJOLNIRLevelLoader run it:
-- the default incremental one finishes each cycle inside whichever loop
-- allocates next, as a 50-200 ms run (docs/performance.md, "Lua garbage
-- collection hitches").
pcall(collectgarbage, "generational")

local HELPERS = "/Game/UI/Frontend/CampaignMenu/Data/BPFL_CampaignMenuHelpers.Default__BPFL_CampaignMenuHelpers_C"
local SCENARIOS = "/Game/Blueprints/Campaign/DT_Scenarios.DT_Scenarios"

-- The game types: a list of variants with the tile helpers on it (modes.lua).
local MODES = dofile(MOD_DIR .. "\\Scripts\\modes.lua")
do
    local ok, descriptors = pcall(dofile, LOADER_DIR .. "\\Scripts\\mode_descriptors.lua")
    if ok and type(descriptors) == "table" then
        for _, descriptor in pairs(descriptors) do MODES.register(descriptor) end
        Presence.registerModes(descriptors)
        Settings.registerModes(descriptors)
    end
end

local function readFile(path, firstLine)
    local f = io.open(path, "rb")
    if not f then return nil end
    local data = f:read(firstLine and "*l" or "*a")
    f:close()
    return data
end

-- What FIND GAMES compares between a host and a joiner.
local LOBBY_VERSION = (readFile(MOD_DIR .. "\\mod.json") or ""):match('"version"%s*:%s*"([^"]+)"') or "?"

local function fileExists(path)
    local f = io.open(path, "rb")
    if f then f:close() end
    return f ~= nil
end

-- Maps the launcher installs from map packs live beside the mods
-- (docs/map_distribution.md); maps converted on this machine with --install
-- are listed in the loader's own folder.
local MAPS_DIR = (MOD_DIR:match("^(.*)\\Mods\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRMaps"

local function readMaps(path)
    local raw = readFile(path)
    if not raw then return {} end
    local ok, maps = pcall(Json.decode, raw)
    if not ok or type(maps) ~= "table" then
        log(path .. ": " .. tostring(maps))
        return {}
    end
    return maps
end

--- The installed maps ({ code, title, description, modes }): the launcher's
--- MJOLNIRMaps\maps.json, then MJOLNIRLevelLoader\maps.json (written by
--- `mjolnir level bake --install-test`) for codes it does not list. A map
--- whose world is in no container here is left out (MapLive.worlds): every
--- list, the vote and what a client tells its host it has agree that it is
--- not installed. When the native half cannot say, nothing is left out.
local function installedMaps()
    local maps, seen, codes = {}, {}, {}
    for _, path in ipairs({ MAPS_DIR .. "\\maps.json", LOADER_DIR .. "\\maps.json" }) do
        for _, map in ipairs(readMaps(path)) do
            if type(map) == "table" and type(map.code) == "string" and not seen[map.code] then
                seen[map.code] = true
                maps[#maps + 1] = map
                codes[#codes + 1] = map.code
            end
        end
    end
    local known = MapLive.worlds(codes)
    if not known then return maps end
    local out = {}
    for _, map in ipairs(maps) do
        if known[map.code] ~= false then out[#out + 1] = map end
    end
    return out
end

local modesFor
do
-- Whether this PC mounts a container, by name, asked once a session (the
-- launcher puts containers in place before the game starts): its stub .pak
-- in Paks under its own name (a manual install), or a hub mod enabled in the
-- launcher's active profile that lists it. The hub copies each container
-- into Paks under a load-order name (pakchunk9NN-MJOLNIRHUB-<slug>-<j>_P),
-- so there the original name is only in hub_state.json. The same test as
-- MJOLNIRLevelLoader's teams.lua (Teams.containerInstalled), tested in
-- tools/tests/test_teams.lua.
local mounted = {}
-- Whether each variant file is here. The vote's screen asks several times a
-- second, for every game type of every option; a file can arrive with a live
-- map install, so the answers last a few seconds.
local variantFiles, variantsAt = {}, -100

local function variantInstalled(id)
    if os.clock() - variantsAt > 5 then variantFiles, variantsAt = {}, os.clock() end
    if variantFiles[id] == nil then
        variantFiles[id] = fileExists(LOADER_DIR .. "\\variants\\" .. id .. ".mglo")
    end
    return variantFiles[id]
end

local function hubMounts(stem)
    local appdata = os.getenv("APPDATA")
    local raw = appdata and readFile(appdata .. "\\com.devnull9090.mjolnir-launcher\\hub_state.json")
    local ok, state = pcall(Json.decode, raw or "")
    if not ok or type(state) ~= "table" or type(state.installed) ~= "table" then return false end
    local enabled = {}
    for _, p in ipairs(type(state.profiles) == "table" and state.profiles or {}) do
        if type(p) == "table" and p.name == state.active and type(p.entries) == "table" then
            for _, e in ipairs(p.entries) do
                if type(e) == "table" and e.enabled == true and e.slug ~= nil then enabled[e.slug] = true end
            end
        end
    end
    for _, m in ipairs(state.installed) do
        if type(m) == "table" and enabled[m.slug] and type(m.containers) == "table" then
            for _, c in ipairs(m.containers) do
                if c == stem then return true end
            end
        end
    end
    return false
end

local function offered(mode)
    local stem = mode.needs
    if not stem then return true end
    if mounted[stem] == nil then
        -- <root>\Meteorite\Binaries\<Win64 or WinGDK>\ue4ss\Mods\<mod> ->
        -- <root>\Meteorite\Content\Paks
        local at = MOD_DIR:lower():find("\\binaries\\", 1, true)
        local paks = at and MOD_DIR:sub(1, at - 1) .. "\\Content\\Paks"
        mounted[stem] = (paks ~= nil and fileExists(paks .. "\\" .. stem .. ".pak")) or hubMounts(stem)
        if not mounted[stem] then
            log(mode.name .. " is not offered: " .. stem .. " is not installed (an older CE runtime pack); "
                .. "update the CE runtime pack in the MJOLNIR launcher")
        end
    end
    return mounted[stem]
end

modesFor = function(map)
    local listed = {}
    for _, m in ipairs(type(map.modes) == "table" and map.modes or { "slayer" }) do listed[m] = true end
    MODES.derive(listed)
    local out = {}
    for _, mode in ipairs(MODES) do
        local installed
        if mode.forge then
            installed = fileExists(MODS_DIR .. "\\MJOLNIRForge\\native\\mjolnir_forge.dll")
        else
            installed = (not mode.maps or mode.maps[map.code])
                and (listed[mode.id] or (mode.maps and mode.maps[map.code])) and variantInstalled(mode.id)
        end
        if installed and offered(mode) then
            out[#out + 1] = mode
        end
    end
    -- A map with a game type made for it offers that and nothing else: the
    -- map lists the engine it runs on (King of the Hill, for Pelican
    -- Warfare's), not game types it can be played with (modes.lua, Modes.own).
    local own = {}
    for _, mode in ipairs(out) do
        if mode.maps and mode.maps[map.code] then own[#own + 1] = mode end
    end
    if #own > 0 then return own end
    return out
end
end

local function titleOf(map)
    local title = L.upper(tostring(map.title or map.code)):gsub(" %(CLASSIC CE%)", "")
    return title
end

-------------------------------------------------------------------------------
-- Starting a game
-------------------------------------------------------------------------------

local GAME_SETTINGS_FILE = MOD_DIR .. "\\game_settings.txt"
local VARIANT_SETTINGS_FILE = LOADER_DIR .. "\\variant_settings.txt"

--- The game settings line MJOLNIRLevelLoader patches into the next variant
--- it stages (docs/host_game_settings.md); "" for the variant's own rules.
--- Written by the host as it starts a game, by a fireteam client from the
--- host's lobby message and again from its "starting", and cleared by
--- games.lua on a join from FIND GAMES until the host's line arrives.
local function writeVariantSettings(line)
    line = line or ""
    if (readFile(VARIANT_SETTINGS_FILE) or "") == line then return end
    local f = io.open(VARIANT_SETTINGS_FILE, "w")
    if not f then return end
    f:write(line)
    f:close()
    log("game settings: " .. (line ~= "" and line or "the variant's own"))
end

--- Whether the next match is a team game, for the native half (mjolnir_lobby.c,
--- lobby_team_game). The game's variant still says free-for-all when the
--- players are numbered (the loader swaps in the team variant as the map
--- loads), so without this a host's third player came in on team 2, which the
--- engine ends at once as a draw (#229, teams_balance). Written by the host as
--- it starts a game and by a fireteam client from the host's "starting": a
--- joining test copy's own file was the Steam install's, copied in with the
--- rest, and its team fallback put every free-for-all player on team 0.
local function writeTeamGame(teams)
    -- Kept: the native half reads it whenever a player's team is settled.
    Games.put("team_game.txt", teams and "1" or "0", nil, true)
end

dofile(MOD_DIR .. "\\Scripts\\campaign_launch.lua")(UI)
do
    local split = dofile(MOD_DIR .. "\\Scripts\\splitscreen.lua")
    local root = MODS_DIR:match("^(.*)\\[^\\]*$") or MODS_DIR
    UI.split = split.new(UI, Net, Games, split.options(Json,
        readFile(root .. "\\mjolnir-settings\\MJOLNIRLobby.json"),
        readFile(MODS_DIR .. "\\mods.txt"), fileExists(MODS_DIR .. "\\SplitScreenMod\\enabled.txt"), root))
end

local Live = { states = {}, prompted = {}, hostIndex = {}, hostRelease = {}, DOWNLOAD_WAIT = 180 }

local function startGame(map, mode)
    if not UI.startupReady() then
        return false, L("lobby.start.sign_in", "finish the title-screen sign-in and wait for the main menu before hosting")
    end
    local compiling, rem = UI.shadersCompiling()
    if compiling then
        return false, L("lobby.start.shaders",
            "shaders are still compiling on the main menu{remaining} — wait for Loading Shaders to finish before starting a match", {
            remaining = rem and (" (" .. L("lobby.start.remaining", "{count} remaining", { count = rem }) .. ")") or "",
        })
    end
    local blocked = UI.split.startError(mode) or Live.startBlock()
    if blocked then return false, blocked end
    local pc = UI.playerController()
    local helpers = StaticFindObject(HELPERS)
    local table_ = StaticFindObject(SCENARIOS)
    if not (UI.valid(pc) and UI.valid(helpers) and UI.valid(table_)) then
        return false, L("lobby.start.wait", "the frontend is not ready")
    end
    -- Forge with the fireteam: clients would start the sandbox engine from
    -- slot 5 and edit through the engine's own requests (MJOLNIRForge's
    -- client guards), but that has not passed a two-PC test yet: the first
    -- one (2026-11-01) lost PC 2 to a GPU crash while it loaded. Host only
    -- until it passes. Never a public listing either: strangers would join
    -- someone's half-built layout.
    if mode.forge then
        local squad = FindFirstOf("MeteoriteSquadLobbyViewModel")
        local members = 1
        if UI.valid(squad) then pcall(function() members = squad:GetNumSquadMembers() end) end
        if members > 1 then
            return false, L("lobby.start.forge", "FORGE is host only for now: start it without fireteam members")
        end
        Games.setPublic(false, true)
    end
    -- Its world in a container here, asked afresh: a start whose world is
    -- nowhere counts down and never travels, which left the host on MISSION
    -- SELECT and the fireteam on STARTING THE NEXT GAME (two PCs, 2026-11-07).
    local known = MapLive.worlds({ map.code }, true)
    if known and known[map.code] == false then
        return false, L("lobby.start.map_missing",
            "{map} is not installed on this PC: no container has its world. Install it again from the MJOLNIR launcher",
            { map = titleOf(map) })
    end
    -- A map installed after the game started (in game, or by the launcher
    -- with no relaunch since) is in no cooked registration: its scenario
    -- records go in now (maplive.lua); a cooked map's are already there.
    local registered, why = MapLive.register(map.code)
    if not registered then
        return false, L("lobby.start.map_register", "{map} is not registered: {error}",
            { map = map.code, error = MapLive.errorText(why) })
    end
    local launchOk, launch = UI.prepareCampaignLaunch(pc, helpers, table_, map.code, mode.slot or 0)
    if not launchOk then return false, launch end

    -- The mode, for MJOLNIRLevelLoader to stage when the map starts.
    local f = io.open(LOADER_DIR .. "\\pending_variant.txt", "w")
    if f then
        f:write(mode.id)
        f:close()
    end
    -- The same id where a client keeps it: a host's load that outlasts the
    -- loader's guard reaches its own travel, whose slot names only the engine.
    MODES.writeChoice(LOADER_DIR, map.code, mode.id)
    -- The host's game settings, which the loader patches into the variant.
    local settings = Settings.variantLine()
    writeVariantSettings(settings)
    writeTeamGame(mode.teams)
    -- The host's own lobby team (#516): its players list keeps it as the
    -- game starts (teams_balance). Every player's goes out with "starting".
    UI.applyTeam(true)
    -- A guest without the map leaves rather than hold everyone's start. The
    -- third field is the exact game type: every start says it, a post-game
    -- vote's too, whose winner no lobby message carries. The fourth is the
    -- settings line as it stands now: the lobby message carries it too, but
    -- only on the lobby's poll, so a setting changed in the moment before
    -- the start reached the host's own variant and nobody else's (#471).
    pcall(Net.toClients, "starting", map.code, (MapLive.release(map.code) or {}).id or "", mode.id, settings,
        UI.teams and UI.teams.encoded() or "")
    -- Ordinary hosts can go public later. Forge and split screen stay local.
    Games.hosting(not mode.forge and not UI.split.active())
    UI.split.starting()
    UI.beginCampaignCountdown(launch)
    log(string.format("starting %s (%s): countdown", map.code, mode.id))
    Games.changed()
    return true
end

-------------------------------------------------------------------------------
-- Screens
-------------------------------------------------------------------------------

local function lobbyScreen(map, mode)
    local description = L("lobby.start.invite",
        "{mode} on {map}.\n\nInvite friends with INVITE + on the right; they join your fireteam. Start when everyone is in.",
        { mode = mode.name, map = titleOf(map) })
    local rec
    rec = UI.push({
        title = L("lobby.name", "LOBBY"),
        subtitle = titleOf(map) .. "  -  " .. mode.name,
        description = description,
        buttons = {
            {
                label = L("lobby.start", "START GAME"),
                description = description,
                onClick = function()
                    local ok, err = startGame(map, mode)
                    if not ok then
                        UI.describe(rec, L("lobby.start.error", "Could not start: {error}", { error = tostring(err) }))
                    end
                end,
            },
        },
    })
end

local function modeScreen(map)
    local buttons = {}
    for _, mode in ipairs(modesFor(map)) do
        buttons[#buttons + 1] = {
            label = mode.name,
            description = mode.description,
            onClick = function() lobbyScreen(map, mode) end,
        }
    end
    UI.push({
        title = L("lobby.type", "GAME TYPE"),
        subtitle = titleOf(map),
        description = #buttons > 0 and buttons[1].description
            or L("lobby.map.no_modes", "No game type is installed for this map."),
        buttons = buttons,
    })
end

local function mapScreen()
    local buttons = {}
    for _, map in ipairs(installedMaps()) do
        buttons[#buttons + 1] = {
            label = titleOf(map),
            description = map.description,
            onClick = function() modeScreen(map) end,
        }
    end
    UI.push({
        title = L("lobby.map.select", "SELECT MAP"),
        subtitle = L("lobby.host_game", "HOST GAME"),
        description = #buttons > 0 and buttons[1].description

                or L("lobby.map.no_classic",
                    "No classic CE maps are installed. Install them from the MJOLNIR launcher's Multiplayer page."),
        buttons = buttons,
    })
end

local function notYet(title)
    UI.push({
        title = title,
        subtitle = L("lobby.multiplayer", "MULTIPLAYER"),
        description = L("lobby.fallback.ui",
            "Finding public games needs the MJOLNIR UI (pakchunk984-MJOLNIRUI). Install the CE runtime from the MJOLNIR launcher, or HOST GAME and invite friends."),
    })
end

local function rootScreen()
    UI.push({
        title = L("lobby.multiplayer", "MULTIPLAYER"),
        subtitle = L("lobby.fallback.maps", "CLASSIC CE MAPS"),
        description = L("lobby.fallback.menu",
            "Host a game for your fireteam, find a public game, or join a friend's private match."),
        buttons = {
            { label = L("lobby.host_game", "HOST GAME"),
                description = L("lobby.fallback.pick", "Pick a map and a game type, invite your fireteam, and start."),
                onClick = mapScreen },
            { label = L("lobby.find", "FIND GAMES"),
                description = L("lobby.fallback.browse", "Browse public games."),
                onClick = function() notYet(L("lobby.find", "FIND GAMES")) end },
            { label = L("lobby.join_private", "JOIN PRIVATE"),
                description = L("lobby.fallback.join", "Join a friend's private match."),
                onClick = function() notYet(L("lobby.join_private", "JOIN PRIVATE")) end },
        },
    })
end

-------------------------------------------------------------------------------
-- Our own screens
-------------------------------------------------------------------------------
--
-- WBP_MJOLNIRLobby and WBP_MJOLNIRMapSelect are MJOLNIR's own widgets, cooked
-- into pakchunk984-MJOLNIRUI (unreal/MJOLNIRMaterials/Scripts/
-- build_mjolnir_ui.py, docs/custom_ui.md). They are CommonActivatableWidgets
-- pushed onto the same ContentStack as the game's screens, so the stack
-- hides the main menu beneath them and Back pops them. Their buttons click
-- on their own: each calls the widget's MJ_Event(<event>), hooked here.
-- Without the container, MULTIPLAYER falls back to the campaign-menu screens
-- above.

local UI_ROOT = "/Game/MJOLNIR/UI/"
local LOBBY_CLASS = UI_ROOT .. "WBP_MJOLNIRLobby.WBP_MJOLNIRLobby_C"
local SELECT_CLASS = UI_ROOT .. "WBP_MJOLNIRMapSelect.WBP_MJOLNIRMapSelect_C"
local FIND_CLASS = UI_ROOT .. "WBP_MJOLNIRFindGames.WBP_MJOLNIRFindGames_C"
local SETTINGS_CLASS = UI_ROOT .. "WBP_MJOLNIRGameSettings.WBP_MJOLNIRGameSettings_C"
local SETTINGS_PAGES = 5    -- page buttons in the cooked screen
local SETTINGS_ROWS = 12    -- option rows in the cooked screen
local MAP_BUTTONS = 80
local MODE_BUTTONS = 7    -- game type tiles (an older UI container has six, or five rows)
local ROSTER_ROWS = 16
local GAME_ROWS = 40
local LAST_GAME = MOD_DIR .. "\\last_game.txt"
local MAX_PLAYERS_FILE = MOD_DIR .. "\\max_players.txt"

local WHITE = { R = 1, G = 1, B = 1, A = 1 }
local ACCENT = { R = 0.55, G = 0.85, B = 1.0, A = 1 }
local NORMAL_BACKGROUND = { R = 1, G = 1, B = 1, A = 1 }
local SELECTED_BACKGROUND = { R = 3.0, G = 3.5, B = 3.5, A = 1 }

-- The fireteam's ceiling: the simulation's players array holds 16
-- (docs/fireteam_join_and_cap.md). The host's MAX PLAYERS narrows it.
local FIRETEAM_SIZE = 16
local MIN_PLAYERS = 2

local Game = { map = nil, mode = nil, maxPlayers = FIRETEAM_SIZE }   -- what START GAME starts
local Lobby, Select = nil, nil           -- the screens on the stack
local Find = nil                         -- FIND GAMES, while it is up
local Found = { all = {}, games = {}, maps = {}, matching = 0, chosen = nil, loading = false }
local listingStatus = nil                -- the lobby footer's last listing line
local Pick = { map = nil, mode = nil }   -- the map select's choice, until SELECT
Pick.theater = {
    class = UI_ROOT .. "WBP_MJOLNIRTheaterBrowser.WBP_MJOLNIRTheaterBrowser_C",
    available = nil,
    browser = nil,
}

-- The map select's rows: the installed maps, then the hub's maps this PC
-- does not have (`missing`), which SELECT downloads first (Live.prompt).
-- The chips filter them by game (the hub's `game`), source (official or
-- community) and whether they are installed. A map neither the hub nor its
-- level file places has no game, and only GAME ALL shows it; one the hub
-- does not list has no source, and only SOURCE ALL shows it.
Pick.filters = { game = nil, source = nil, installedOnly = false }
Pick.GAMES = { "halo1", "halo2" }
Pick.GAME_NAMES = { halo1 = "HALO CE", halo2 = "HALO 2" }
Pick.GAME_BADGES = { halo1 = "CE", halo2 = "H2" }
Pick.SOURCES = { "official", "community" }
-- The search box (SearchBox, in a UI container from mods-v0.39.0 on): the
-- words typed, lowercased. A map matches when every word is in its title,
-- its code or its game's names.
Pick.query = ""
Pick.GAME_WORDS = { halo1 = "halo ce combat evolved", halo2 = "halo 2 h2" }
Pick.GOLD = { R = 1.0, G = 0.80, B = 0.35, A = 1 }
Pick.GREY = { R = 0.46, G = 0.61, B = 0.70, A = 1 }
-- MJOLNIR's Discord, as the hub and the launcher link it (the lobby's JOIN
-- THE DISCORD button; hub/src/lib/marketing.ts).
Pick.DISCORD = "https://discord.gg/9gxYZsByW9"

--- The game of `map`: its installed record's, else the hub's listing's.
function Pick.gameOf(map)
    local listing = MapLive.cached(map.code)
    return map.game or (listing and listing.game)
end

--- How well `map` matches every word of `words` (more is better), or nil:
--- a word starting the title counts most, then one starting a word of it,
--- then one anywhere in it, then one in the code or the game's names.
function Pick.score(map, words)
    local title = L.lower(titleOf(map))
    local rest = " " .. tostring(map.code):lower() .. " " .. (Pick.GAME_WORDS[Pick.gameOf(map) or ""] or "")
    local score = 0
    for _, word in ipairs(words) do
        local at = title:find(word, 1, true)
        if at == 1 then
            score = score + 4
        elseif at and title:sub(at - 1, at - 1):match("[ \t-\r%-]") then
            score = score + 3
        elseif at then
            score = score + 2
        elseif rest:find(word, 1, true) then
            score = score + 1
        else
            return nil
        end
    end
    return score
end

--- A map's facts from its hub listing: its game, size, players and
--- vehicles ("HALO 2  /  MEDIUM  /  4-12 PLAYERS"), or for the lobby's tile
--- (`brief`) its game and players; its game alone until the hub answers.
function Pick.facts(map, brief)
    local m = MapLive.cached(map.code) or {}
    local parts = {}
    local game = Pick.GAME_NAMES[Pick.gameOf(map) or ""]
    if game then parts[#parts + 1] = game end
    if not brief and type(m.size) == "string" and m.size ~= "" then
        parts[#parts + 1] = m.size == "small" and L("lobby.map.small", "SMALL")
            or m.size == "medium" and L("lobby.map.medium", "MEDIUM")
            or m.size == "large" and L("lobby.map.large", "LARGE") or L.upper(m.size)
    end
    local lo, hi = tonumber(m.players_min), tonumber(m.players_max)
    if lo and hi then
        parts[#parts + 1] = lo == hi and L.plural("lobby.players", hi, "{count} PLAYER", "{count} PLAYERS")
            or L("lobby.map.capacity", "{min}-{max} PLAYERS", { min = lo, max = hi })
    end
    if not brief and m.vehicles == true then parts[#parts + 1] = L("lobby.map.vehicles", "VEHICLES") end
    return table.concat(parts, "  /  ")
end

--- Whether `screen` has the widget `name` (an older UI container lacks the
--- newer ones).
function Pick.has(screen, name)
    local ok, w = pcall(function() return screen[name] end)
    return ok and UI.valid(w)
end

--- A chip's next value: nil (ALL), then each choice, then ALL again.
function Pick.cycle(choices, current)
    if current == nil then return choices[1] end
    for i, v in ipairs(choices) do
        if v == current then return choices[i + 1] end
    end
    return nil
end

function Pick.list()
    local f = Pick.filters
    -- The game: the installed map's own record, else the hub's listing; a
    -- listing without one is a Halo CE map (the hub listed only those
    -- before it had the field).
    local function keep(listing, map)
        local game = (map and map.game) or (listing and (listing.game or "halo1"))
        if f.game and game ~= f.game then return false end
        if f.source and not (listing and (listing.official == true) == (f.source == "official")) then return false end
        return true
    end
    local out, have = {}, {}
    for _, map in ipairs(Pick.installed or installedMaps()) do
        have[map.code] = true
        if keep(MapLive.cached(map.code), map) then out[#out + 1] = map end
    end
    table.sort(out, function(a, b) return titleOf(a) < titleOf(b) end)
    if not f.installedOnly then
        local missing = {}
        for _, listing in ipairs(MapLive.listings()) do
            if not have[listing.code] and keep(listing) then
                missing[#missing + 1] = { code = listing.code, title = listing.title, description = listing.summary,
                    modes = listing.modes, game = listing.game, missing = true }
            end
        end
        table.sort(missing, function(a, b) return titleOf(a) < titleOf(b) end)
        for _, map in ipairs(missing) do out[#out + 1] = map end
    end
    -- The search: the matching maps, best first, in list order otherwise.
    Pick.total = #out
    local words = {}
    for word in Pick.query:gmatch("[^ \t-\r]+") do words[#words + 1] = word end
    if #words > 0 then
        local scored = {}
        for i, map in ipairs(out) do
            local score = Pick.score(map, words)
            if score then scored[#scored + 1] = { map = map, score = score, order = i } end
        end
        table.sort(scored, function(a, b)
            if a.score ~= b.score then return a.score > b.score end
            return a.order < b.order
        end)
        out = {}
        for _, s in ipairs(scored) do out[#out + 1] = s.map end
    end
    Pick.shown = out
    return out
end
-- A fireteam client's view of the host's lobby (After a match, below).
local clientLobby = { dismissed = false, at = nil }
-- A fireteam client's copy of the host's game settings line (the lobby
-- card shows its rules).
local clientRules = ""
-- GAME SETTINGS while it is up: the screen, its page and the row whose help
-- shows.
local Tweak = { screen = nil, page = 1, row = 1 }
-- hooked: class path -> true once its MJ_Event hook is in, false after a
-- failed try. watching (the new-lobby watch): false before the first try,
-- nil after a failed one, true once registered. noUI: the lobby class does
-- not load (no pakchunk984), so there is nothing to watch.
local screenEvents = { hooked = {}, watching = false, noUI = false }
-- Hub avatars and the post-game report panel: their functions, one table
-- (the main chunk is at Lua's limit of 200 locals; docs/player_identity.md).
local Report = {}

-- Older and newer UI packs omit different fields (e.g. MapDescription).
-- UE4SS returns a truthy placeholder for a missing widget. Don't call
-- through it and rely on pcall to recover during a lobby refresh.
local function setText(block, text)
    if not UI.valid(block) then return end
    pcall(function() block:SetText(FText(text or "")) end)
end

local function setShown(w, shown)
    if not UI.valid(w) then return end
    pcall(function() w:SetVisibility(shown and 0 or 1) end)
end

function UI.setEnabled(w, enabled)
    if not UI.valid(w) then return end
    pcall(function() w:SetIsEnabled(enabled) end)
end

local function loadClass(path)
    local ok, cls = pcall(function()
        local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
        return ksl:LoadClassAsset_Blocking(ksl:Conv_SoftClassPathToSoftClassRef(ksl:MakeSoftClassPath(path)))
    end)
    if ok and UI.valid(cls) then return retainUIClass(path, cls) end
    return nil
end

--- FIND GAMES is in the installed UI container: one from before it still
--- has the lobby, without the button.
local findGames = nil
local function hasFindGames()
    if findGames == nil then findGames = loadClass(FIND_CLASS) ~= nil end
    return findGames
end

--- GAME SETTINGS likewise: a container from before it has neither the
--- screen nor the lobby's button.
local gameSettings = nil
local function hasGameSettings()
    if gameSettings == nil then gameSettings = loadClass(SETTINGS_CLASS) ~= nil end
    return gameSettings
end

Pick.theater.availableFn = function()
    if Pick.theater.available == nil then
        -- The browser is in the shared UI pack. Its playback library is
        -- a separate, optional code mod, absent on a standard install.
        Pick.theater.available = fileExists(MODS_DIR .. "\\MJOLNIRTheater\\native\\mjolnir_theater.dll")
            and loadClass(Pick.theater.class) ~= nil
    end
    return Pick.theater.available
end

--- Push one of our screens onto the game's menu stack.
local function pushScreen(classPath)
    local layout = UI.layout()
    local cls = loadClass(classPath)
    if not (UI.valid(layout) and cls) then return nil end
    local ok, screen = pcall(function() return layout.ContentStack:BP_AddWidget(cls) end)
    if not (ok and UI.valid(screen)) then return nil end
    setText(screen.Watermark, BuildLine.text(MODS_DIR))
    -- The emblem opens the site (Pick.openSite); it is cooked unclickable.
    setShown(screen.LogoButton, true)
    UI.polish.adopt(screen, classPath)
    return screen
end

local function alive(screen)
    if not UI.valid(screen) then return false end
    local ok, active = pcall(function() return screen:IsActivated() end)
    return ok and active
end

-- CommonUI deactivates the screen underneath a picker or download. It can
-- become active again without a new adoption. Refresh its labels and build
-- line as well, but only run active input and network work on the top screen.
function UI.localizeScreen(screen, kind)
    if not UI.valid(screen) then return end
    UI.polish.refreshLocale(screen, kind)
    setText(screen.Watermark, BuildLine.text(MODS_DIR))
end

-------------------------------------------------------------------------------
-- Maps from the hub: screenshots, the download screen, live installs
-------------------------------------------------------------------------------
--
-- Every screen that shows a map shows its hub screenshot (MapImage, when the
-- runtime pack's UI has one), and a map this PC does not have can be
-- downloaded without leaving the game (maplive.lua, docs/live_map_install.md):
-- WBP_MJOLNIRMapDownload shows the map's screenshot and details, DOWNLOAD
-- installs it and loads it into the running game, and whatever asked for it
-- (a join, the host's pick, a vote) carries on. A fireteam client tells its
-- host how its download is going ("mapstate"), so the host's start can wait.

-- One table, so its locals stay out of the main chunk's (Lua allows 200).
-- hostIndex: code -> the host's index for it in the campaign list, as its
-- lobby and vote messages give it (MapLive.follow).
-- hostRelease: code -> { id, version } of the release the host runs.
Live.progress = dofile(MOD_DIR .. "\\Scripts\\map_progress.lua")
Live.peers = {}
do
local DL_CLASS = UI_ROOT .. "WBP_MJOLNIRMapDownload.WBP_MJOLNIRMapDownload_C"
local TRACK = 1000                -- the progress bar's width: the column's (build_mjolnir_ui.py)
local VIS_SHOWN, VIS_HIDDEN = 3, 2   -- HitTestInvisible, Hidden
local Dl = { screen = nil, code = nil, opts = {}, event = nil, hooked = nil, fallback = nil }

local function modeTitle(id)
    for _, m in ipairs(MODES) do
        if m.id == id then return m.name end
    end
    return L.upper(tostring(id))
end

local function shown(code)
    local m = MapLive.cached(code)
    return m and L.upper(tostring(m.title or code)):gsub(" %(CLASSIC CE%)", "") or code
end
Live.title = function(code) return (shown(code)) end

local coverTried = {}
-- screen -> field -> the map drawn there last: an answer from the hub for a
-- map the screen has left since is not drawn over the one it shows.
local coverWanted = setmetatable({}, { __mode = "k" })

--- The screenshot of `code` on `screen` (its MapImage), the note in its place
--- until it arrives. Screens from an older UI container have no MapImage.
--- `field`: the Image (default MapImage; the vote rows' VoteImage0..3), its
--- note beside it as `<field>Note`. A screen from an older UI container
--- without it is left alone.
function Live.showCover(screen, code, field)
    field = field or "MapImage"
    local okI, image = pcall(function() return screen[field] end)
    if not (okI and UI.valid(image)) then return end
    local note = screen[field .. "Note"]
    local wanted = coverWanted[screen]
    if not wanted then
        wanted = {}
        coverWanted[screen] = wanted
    end
    wanted[field] = code
    local tex = code and MapLive.texture(code)
    if tex then
        pcall(function()
            image:SetBrushFromTexture(tex, false)
            image:SetVisibility(VIS_SHOWN)
        end)
        setText(note, "")
        -- The cached file shows at once; if the hub has since replaced the
        -- screenshot, fetch the new one and draw it when it lands. The
        -- listing is re-read at most every CATALOG_SECONDS.
        local function recheck()
            if not MapLive.coverStale(code) then return end
            -- One attempt per new cover: a failed download is not retried
            -- on every redraw of the same screen.
            local id = MapLive.coverId(code)
            if coverTried[code] == id then return end
            coverTried[code] = id
            MapLive.cover(code, function(path)
                if path and UI.valid(screen) and wanted[field] == code and not MapLive.coverStale(code) then
                    Live.showCover(screen, code, field)
                end
            end)
        end
        MapLive.refresh(recheck)
        return
    end
    pcall(function() image:SetVisibility(VIS_HIDDEN) end)
    if not code then
        setText(note, "")
        return
    end
    setText(note, L("lobby.map.loading_cover", "LOADING SCREENSHOT"))
    local function fetch(last)
        local id = MapLive.coverId(code)
        MapLive.cover(code, function(path)
            if not UI.valid(screen) or wanted[field] ~= code then return end
            if path and MapLive.texture(code) then
                Live.showCover(screen, code, field)
            elseif last then
                setText(note, L("lobby.map.no_cover", "NO SCREENSHOT"))
            else
                -- The cover may have been replaced since: once more, if a
                -- new listing names another.
                MapLive.refresh(function()
                    if MapLive.coverId(code) ~= id then
                        fetch(true)
                    elseif UI.valid(screen) and wanted[field] == code then
                        setText(note, L("lobby.map.no_cover", "NO SCREENSHOT"))
                    end
                end)
            end
        end)
    end
    -- A cover the listing names is fetched at once. Without one the listing
    -- is read again if it is old (CATALOG_SECONDS): the map's first
    -- screenshot may have reached the hub since. Then what is on disk.
    if MapLive.coverId(code) then fetch() else MapLive.refresh(function() fetch(true) end) end
end

--- One line about a map from its hub listing: author, rating, downloads,
--- version; "" when the hub has not been heard from.
function Live.metaLine(code)
    local m = MapLive.cached(code)
    if not m then return "" end
    local parts = {}
    if m.owner then parts[#parts + 1] = L("lobby.map.by", "BY {owner}", { owner = L.upper(tostring(m.owner)) }) end
    if m.official then parts[#parts + 1] = L("lobby.map.official", "OFFICIAL") end
    if tonumber(m.rating_mean) then
        parts[#parts + 1] = L("lobby.map.rating", "RATED {rating} / 5", { rating = string.format("%.1f", m.rating_mean) })
    end
    if tonumber(m.download_count) then
        parts[#parts + 1] = L.plural("lobby.map.downloads", tonumber(m.download_count), "{count} DOWNLOAD", "{count} DOWNLOADS")
    end
    if type(m.release) == "table" and m.release.version then parts[#parts + 1] = "V" .. m.release.version end
    return table.concat(parts, "   /   ")
end

--- Tell the host how this PC's copy of `code` stands: "prompt" (asked),
--- "start", "download" (with optional percent and ETA), "installing",
--- "ready", "declined" or "error".
local lastReport = {}
function Live.report(code, stage, pct, eta)
    if Net.isHost() then return end
    local key = code .. stage
    local complete = pct == 100
    if stage == "download" and lastReport.key == key and lastReport.complete == complete
        and os.clock() - lastReport.at < 1 then return end
    lastReport.key, lastReport.at, lastReport.complete = key, os.clock(), complete
    pcall(Net.toHost, "mapstate", code, stage, pct and tostring(math.floor(pct)) or "", eta)
end

--- The host: fireteam members still deciding on, or downloading, `code`:
--- how many, and the furthest along's percentage.
function Live.waitingOn(code)
    local n, best = 0, nil
    for _, st in pairs(Live.states) do
        local fresh = os.time() - st.at < (st.stage == "prompt" and 25 or 20)
        if st.code == code and fresh and (st.stage == "prompt" or st.stage == "download" or st.stage == "start"
            or st.stage == "installing") then
            n = n + 1
            if st.pct and (not best or st.pct > best) then best = st.pct end
        end
    end
    return n, best
end

-- A guest joining a match under way asks where the map is (games.lua);
-- every guest hears the answer and follows it.
Net.on("where", function(f)
    if not Net.isHost() or not f[1] then return end
    local index = MapLive.register(f[1]) and MapLive.place(f[1])
    if index then Net.toClients("mapindex", f[1], index) end
end)
Net.on("starting", function(f)
    if Net.isHost() or not f[1] then return end
    MODES.follow(LOADER_DIR, f[1], f[3], log)
    -- The host's settings as the match starts, empty for the variant's own
    -- rules. A host from before the field sends none: the line from its
    -- last lobby message stands.
    if f[4] then
        writeVariantSettings(f[4])
        clientRules = f[4]
    end
    local mode = MODES.byId(f[3])
    if mode then writeTeamGame(mode.teams) end
    -- The teams as the host starts (#516): a move just before START has
    -- not reached the lobby's poll yet. Sent to the host as this player's
    -- desired team when the match's session forms, just after this.
    if f[5] and UI.teams then
        UI.teams.follow(f[5])
        UI.applyTeam(true)
    end
    local have = false
    for _, map in ipairs(installedMaps()) do
        if map.code == f[1] then have = true end
    end
    if have and not MapLive.differs(f[1], f[2]) then return end
    log("client lobby: the host is starting " .. f[1] .. (have and ", another release of it than this PC's" or
        ", which this PC does not have") .. ": leaving the fireteam")
    Live.leaveFor(Live.missingReason(f[1], f[3], have), f[1], f[2] ~= "" and f[2] or nil, have)
end)

--- Why a fireteam member left when the host started `code` (game type
--- `modeId`): it lacks the map, or, when `have`, has another release of it.
function Live.missingReason(code, modeId, have)
    local game = Live.title(code) .. (modeId and modeId ~= "" and ("  /  " .. modeTitle(modeId)) or "")
    if have then
        return L("lobby.download.left_version",
            "The host started {game} with another version of the map than this PC's, so you left the fireteam. Update it here (no restart), then join the host again.",
            { game = game })
    end
    return L("lobby.download.left_missing",
        "The host started {game}, and this PC doesn't have that map, so you left the fireteam. Download it here (no restart), then join the host again.",
        { game = game })
end

--- A new guest can already receive a rejection while the previous menu's
--- player models are still alive. CanLeaveFireteam reads through the player's
--- world and game state in native code. A pcall cannot catch a null there.
function Live.tryLeaveFireteam()
    local pc = UI.playerController()
    if not UI.valid(pc) then return false end
    local world, player = pc:GetWorld(), pc.PlayerState
    if not (UI.valid(world) and UI.valid(world.GameState) and UI.valid(player)) then return false end
    local current, mine = UI.addressOf(world), UI.addressOf(player)
    if not current or not mine or UI.addressOf(player:GetWorld()) ~= current then return false end
    for _, vm in ipairs(FindAllOf("MeteoritePlayerViewModel") or {}) do
        local ok, can = pcall(function()
            return UI.valid(vm) and UI.valid(vm.PlayerState) and UI.addressOf(vm.PlayerState) == mine
                and vm:CanLeaveFireteam()
        end)
        if ok and can then
            Games.prepareFireteamLeave()
            local left = pcall(function() vm:LeaveFireteam() end)
            log("fireteam: " .. (left and "requested leave" or "could not leave"))
            return left
        end
    end
    return false
end

--- LeaveGame only leaves a match. A lobby must wait for its local player
--- model to be ready. Stop on a new world, a new request or a return home.
function Live.leaveFireteam()
    Games.leavePresence()
    -- This fireteam's teams go with it, and no team is asked of the next host.
    if UI.teams then UI.teams.forget() end
    local notice, request = Live.notice, Live.departure
    local function attempt(remaining)
        local ok, left = pcall(Live.tryLeaveFireteam)
        if ok and left then
            if request then request.retry = os.time() + 30 end
            return true
        end
        if remaining == 0 or not (notice and notice.world) then
            log("fireteam: no local player ready to leave")
            return false
        end
        ExecuteInGameThreadWithDelay(250, function()
            if Live.notice ~= notice or Live.departure ~= request or Net.isHost() then return end
            local pc = UI.playerController()
            if UI.valid(pc) and UI.addressOf(pc:GetWorld()) == notice.world then attempt(remaining - 1) end
        end)
        return false
    end
    return attempt(8)
end

--- A fireteam client leaving for a reason its game would not show (it says
--- only CONNECTION LOST, Disconnected from host; two PCs, 2026-11-07): leave,
--- and keep the reason for the main menu (Live.showNotice), with the
--- download (or, when `update`, the update) of `code` when the reason is a
--- map this PC lacks. `release`: the host's release of it.
function Live.leaveFor(reason, code, release, update)
    Live.notice = Live.newNotice({ text = reason, code = code, release = release, update = update })
    return Live.leaveFireteam()
end

--- A notice for the main menu, with the world it was made in: leaving the
--- fireteam loads the frontend again, and a screen pushed before that
--- reload went with the old world (a kick from the post-game vote showed
--- nothing; one PC, two copies, 2026-11-07). Live.showNotice waits for
--- another world, or Live.NOTICE_RELOAD_WAIT when none comes.
function Live.newNotice(n)
    n.at = os.clock()
    local ok, address = pcall(function() return UI.playerController():GetWorld():GetAddress() end)
    n.world = ok and address or nil
    return n
end

Net.on("mapindex", function(f)
    if Net.isHost() then return end
    Live.hostIndex[f[1] or ""] = tonumber(f[2] or "")
    for _, map in ipairs(installedMaps()) do
        if map.code == f[1] then return MapLive.follow(f[1], f[2]) end
    end
end)

--- The host: guests who said they will not get `code` (declined, or their
--- download failed), or who went quiet deciding or downloading. Guests that
--- never reported have the map (or an MJOLNIR Lobby from before reports).
function Live.lacking(code)
    local names = {}
    for name, st in pairs(Live.states) do
        local quiet = os.time() - st.at >= (st.stage == "prompt" and 25 or 20)
        local busy = st.stage == "prompt" or st.stage == "download" or st.stage == "start" or st.stage == "installing"
        if st.code == code and (st.stage == "declined" or st.stage == "error" or (busy and quiet)) then
            names[#names + 1] = name
        end
    end
    table.sort(names)
    return names
end

Net.on("mapstate", function(f, sender)
    if not Net.isHost() then return end
    local state = Live.progress.report(f[1], f[2], f[3], f[4], os.time())
    if state and sender then Live.states[sender] = state end
end)

-- Which maps each fireteam member has, so the post-game vote offers only
-- games everyone can load (#261: the host's own test conversion was voted
-- for, and a client without it stayed at the frontend). A client sends its
-- installed codes when the host's roster arrives, at most every 20 s unless
-- they change; the host keeps each member's for two minutes.
Live.memberMaps = {}

function Live.sendMaps()
    if Net.isHost() then return end
    local codes = {}
    for _, map in ipairs(installedMaps()) do codes[#codes + 1] = map.code end
    table.sort(codes)
    local text = table.concat(codes, ",")
    if text == Live.sentMaps and os.time() - (Live.sentMapsAt or 0) < 20 then return end
    Live.sentMaps, Live.sentMapsAt = text, os.time()
    Net.toHost("maps", text)
end

Net.on("maps", function(f, sender)
    if not Net.isHost() then return end
    local set = {}
    for code in (f[1] or ""):gmatch("[%w_]+") do set[code] = true end
    Live.memberMaps[sender or "?"] = { has = set, at = os.time() }
end)

-- Both sides report their local launcher's policy every 20 seconds. Use
-- controller keys, not display names, to keep two players' reports apart.
Live.memberMods = {}
Live.memberSeen = {}
Live.toldHost = {}
Live.toldRules = {}  -- host: [controller] = times it was told what this match runs

function Live.sendModCheck()
    if Net.isHost() then
        Live.hostReport, Live.hostSeen, Live.sentMods, Live.departure = nil, nil, nil, nil
        return
    end
    local now, v = os.time(), Outdated.verdict()
    if v ~= Live.sentMods or now - (Live.sentModsAt or 0) >= 20 then
        Live.sentMods, Live.sentModsAt = v, now
        Net.toHost("modcheck", v)
    end
    -- Only a connected guest has a remote host. Title screens, loading
    -- screens and local sessions must never be sent back for silence.
    local pc = UI.playerController()
    if not (UI.valid(pc) and UI.valid(pc:GetWorld().NetDriver) and UI.valid(pc.PlayerState)) then return end
    Live.hostSeen = Live.hostSeen or now
    local _, why = Outdated.peerStatus(Live.hostReport, Live.hostSeen, now, true)
    Live.leaveIfBlocked(why or Outdated.rejection(v))
end

Net.on("modcheck", function(f, _, key)
    if not Net.isHost() or not key then return end
    local old = Live.memberMods[key]
    local now = os.time()
    if old and old.verdict ~= "unchecked" and f[1] == "unchecked" then Live.memberSeen[key] = now end
    Live.memberMods[key] = { verdict = f[1] or "", at = now }
end)

-- Legacy peers read only the first two fields of a kick. Keep the
-- compatibility text in English regardless of the host's language.
local legacyLocale = Locale.english()

--- One pass over the current guests. Do not start a match during the
--- startup grace period. A blocked host cannot accept Steam invites either.
function Live.checkMembers(players, now)
    local present, remove, waiting = {}, {}, nil
    local mine = Outdated.verdict()
    local hostBlock = Outdated.rejection(mine, true, legacyLocale)
    for _, p in ipairs(players) do
        local key = Net.controllerKey(p.pc)
        local ready, why, reason, detail
        if key then
            present[key] = true
            Live.memberSeen[key] = Live.memberSeen[key] or now
            local report = Live.memberMods[key]
            ready, why, reason = Outdated.peerStatus(report, Live.memberSeen[key], now, false, legacyLocale)
            if why and not reason and report then reason, detail = "client_mods", report.verdict end
        else
            reason, why = "connection", "Could not verify your multiplayer connection. Please rejoin."
        end
        if not ready then
            waiting = L("lobby.mods.wait", "Waiting for {player} to verify their multiplayer mods.", { player = p.name })
        end
        if hostBlock then why, reason, detail = hostBlock, "host_mods", mine end
        if why then remove[#remove + 1] = { player = p, why = why, reason = reason, detail = detail } end
    end
    for key in pairs(Live.memberSeen) do
        if not present[key] then
            Live.memberSeen[key], Live.memberMods[key], Live.toldHost[key] = nil, nil, nil
        end
    end
    return waiting, remove
end

-- A prompt can outlive a game-language change. A renderer holds only the
-- original data and does not restart the install or the pending join.
local function promptText(value)
    if type(value) == "function" then return value() end
    return value
end

local function promptAction(opts)
    return promptText(opts.action) or (opts.update and L("lobby.update", "UPDATE") or L("lobby.download", "DOWNLOAD"))
end

local function draw()
    local s, code = Dl.screen, Dl.code
    if Dl.fallback then
        local e = Dl.event
        local text = promptText(Dl.opts.reason) or ""
        if e and e.stage == "download" then
            text = L("lobby.download.progress_fallback", "Downloading {map}: {received} of {total}", {
                map = shown(code), received = MapLive.size(e.received), total = e.total and MapLive.size(e.total) or "?",
            })
        elseif e and e.stage == "error" then
            text = L("lobby.download.error", "Could not download {map}: {error}",
                { map = shown(code), error = MapLive.errorText(e.message) })
        elseif e and e.stage == "ready" then
            text = L("lobby.download.installed_map", "{map} is installed.", { map = shown(code) })
        end
        UI.describe(Dl.fallback, text)
        return
    end
    if not alive(s) then return end
    UI.polish.reflow(s, "download")
    local m = MapLive.cached(code)
    local e = Dl.event
    local stage = e and e.stage
    local busy = stage == "start" or stage == "download" or stage == "installing"
    local update = Dl.opts.update
    local heading
    if stage == "ready" then
        heading = update and L("lobby.download.updated", "UPDATED") or L("lobby.download.installed", "INSTALLED")
    elseif stage == "error" then
        heading = update and L("lobby.download.update_failed", "UPDATE FAILED")
            or L("lobby.download.download_failed", "DOWNLOAD FAILED")
    elseif stage == "installing" then
        heading = L("lobby.download.installing", "INSTALLING")
    elseif busy then
        heading = update and L("lobby.download.updating", "UPDATING") or L("lobby.download.downloading", "DOWNLOADING")
    else
        heading = update and L("lobby.download.another_version", "ANOTHER VERSION OF THIS MAP")
            or L("lobby.download.not_installed", "MAP NOT INSTALLED")
    end
    setText(s.Kicker, heading)
    setText(s.MapTitle, shown(code))
    setText(s.Reason, promptText(Dl.opts.reason) or "")
    setText(s.InfoAuthorValue, m and m.owner and (L.upper(tostring(m.owner)) ..
        (m.official and "   /   " .. L("lobby.map.official", "OFFICIAL") or "")) or "?")
    setText(s.InfoRatingValue, not m and "?" or (tonumber(m.rating_mean) and string.format("%.1f / 5", m.rating_mean))
        or L("lobby.map.unrated", "NOT RATED YET"))
    setText(s.InfoDownloadsValue, m and tonumber(m.download_count) and tostring(m.download_count) or "?")
    local release = m and type(m.release) == "table" and m.release or {}
    setText(s.InfoSizeValue, release.file_size and MapLive.size(release.file_size) or "?")
    -- The release to install: the host's when a join or the host asks for
    -- it, else the newest; an update shows what it replaces.
    local version = Dl.opts.version or release.version
    setText(s.InfoVersionValue, update and (tostring(Dl.opts.have or "?") .. "   >   " .. tostring(version or "?"))
        or (version or "?"))
    local modes = {}
    for _, id in ipairs(m and type(m.modes) == "table" and m.modes or {}) do modes[#modes + 1] = modeTitle(id) end
    setText(s.InfoModesValue, #modes > 0 and table.concat(modes, "   /   ") or "?")
    setText(s.MapDescription, m and (m.summary or "") or
        (stage == "error" and "" or L("lobby.download.looking", "Looking the map up on mjolnircore.com...")))

    setShown(s.Progress, e ~= nil and stage ~= "error")
    local pct = e and e.percent
    local fill = (stage == "ready" or stage == "installing") and 1 or (pct and pct / 100) or 0
    pcall(function() s.ProgressFillSize:SetWidthOverride(math.max(1, math.floor(TRACK * fill))) end)
    local line = ""
    if stage == "start" then
        line = L("lobby.download.start", "Starting the download...")
    elseif stage == "download" then
        line = pct and (L("lobby.download.progress", "{received} OF {total}   /   {percent}%", {
            received = MapLive.size(e.received), total = MapLive.size(e.total), percent = math.floor(pct),
        }) .. Live.progress.remaining(e.eta))
            or L("lobby.download.received", "{size} DOWNLOADED", { size = MapLive.size(e.received) })
    elseif stage == "installing" then
        line = L("lobby.download.check", "Checking and loading the map...")
    elseif stage == "ready" then
        line = L("lobby.download.done", "Installed.") .. (Dl.opts.readyText and " " .. promptText(Dl.opts.readyText) or "")
    end
    setText(s.ProgressText, line)

    local other = MapLive.current()
    local blocked = other and other.code ~= code
    setShown(s.Download, not busy and stage ~= "ready" and (m ~= nil or stage ~= "error"))
    UI.setEnabled(s.Download, not blocked and m ~= nil)
    setText(s.DownloadLabel, stage == "error" and L("lobby.retry", "TRY AGAIN") or promptAction(Dl.opts))
    setText(s.CancelLabel, busy and L("lobby.hide", "HIDE") or
        ((stage == "error" or stage == "ready") and L("lobby.close", "CLOSE") or L("lobby.cancel", "CANCEL")))
    local status
    if stage == "error" then
        status = MapLive.errorText(e.message)
    elseif blocked then
        status = L("lobby.download.blocked",
            "ANOTHER MAP ({code}) IS DOWNLOADING   /   WAIT FOR IT TO FINISH", { code = other.code })
    elseif busy then
        status = L("lobby.download.hide", "HIDE KEEPS IT DOWNLOADING   /   THE MAP IS READY WITHOUT A RESTART")
    else
        status = L("lobby.download.source",
            "MAPS COME FROM MJOLNIRCORE.COM, SIGNED BY THEIR AUTHORS AND CHECKED BEFORE THEY INSTALL")
    end
    setText(s.Status, status)
    Live.showCover(s, code)
end

-- The launcher file stops changing during a stall. Drop the estimate on
-- the open dialog too, without sending a new progress report to the host.
function Live.refreshEstimate()
    local e = Dl.event
    if e and e.eta and os.time() - e.at >= Live.progress.STALE_AFTER then
        e.eta = nil
        draw()
    end
end

local function close()
    if alive(Dl.screen) then pcall(function() Dl.screen:DeactivateWidget() end) end
    Dl.screen = nil
end

local function onInstallEvent(code, event)
    -- In place where the host has it before the host hears it is ready.
    if event.stage == "ready" and Live.hostIndex[code] then MapLive.follow(code, Live.hostIndex[code]) end
    Live.report(code, event.stage, event.percent, event.eta)
    if Dl.code ~= code then return end
    Dl.event = event
    draw()
    if event.stage == "ready" then
        local after = Dl.opts.onReady
        Dl.opts.onReady = nil
        ExecuteInGameThreadWithDelay(700, function()
            if Dl.code == code then close() end
            if after then
                local ok, err = pcall(after)
                if not ok then log("map download: " .. tostring(err)) end
            end
        end)
    end
end

local function start()
    local code = Dl.code
    if not code then return end
    Dl.event = { stage = "start" }
    draw()
    local ok, why = MapLive.install(code, function(event) onInstallEvent(code, event) end, Dl.opts.release)
    if not ok then
        Dl.event = { stage = "error", message = why }
        Live.report(code, "error")
        draw()
    end
end

local EVENTS = {
    download = start,
    cancel = function()
        local busy = Dl.event and (Dl.event.stage == "start" or Dl.event.stage == "download" or Dl.event.stage == "installing")
        if not busy and Dl.code then Live.report(Dl.code, "declined") end
        local cancelled = Dl.opts.onCancel
        Dl.opts.onCancel = nil
        close()
        if cancelled and not busy then pcall(cancelled) end
    end,
}
EVENTS.back = EVENTS.cancel
EVENTS.logo = function() Pick.openSite(Dl.screen, "map-download") end

local function hook()
    if Dl.hooked ~= nil then return Dl.hooked end
    Dl.hooked = pcall(RegisterHook, DL_CLASS .. ":MJ_Event", function(_, name)
        local okE, event = pcall(function() return name:get():ToString() end)
        if not okE then return end
        if UI.navigation and not UI.navigation.event(Dl.screen, event) then return end
        ExecuteInGameThread(function()
            if UI.polish.onEvent(Dl.screen, event, "download") then return end
            local handler = EVENTS[event]
            if handler then
                local ok, err = pcall(handler)
                if not ok then log("map download " .. event .. ": " .. tostring(err)) end
            end
        end)
    end)
    return Dl.hooked
end

--- Offer `code` for download. opts: reason (why it is needed), action (the
--- button's label), readyText (after it installs), onReady (once it is in
--- the game), onCancel (closed without downloading). Joins a download of the
--- same map already running. Text options accept strings or renderers.
function Live.prompt(code, opts)
    opts = opts or {}
    if not code then return end
    if Live.showing() == code then
        Dl.opts = opts
        draw()
        return
    end
    Dl.code, Dl.opts, Dl.fallback = code, opts, nil
    local current = MapLive.current()
    Dl.event = current and current.code == code and current.event or nil
    if current and current.code == code then
        MapLive.install(code, function(event) onInstallEvent(code, event) end, opts.release)
    end
    Live.report(code, Dl.event and Dl.event.stage or "prompt", Dl.event and Dl.event.percent, Dl.event and Dl.event.eta)
    if loadClass(DL_CLASS) and hook() then
        Dl.screen = pushScreen(DL_CLASS)
    end
    if not Dl.screen then
        -- A runtime pack from before the download screen: the campaign
        -- menu's kind of screen, one button.
        Dl.fallbackAt = os.clock()
        local reason = promptText(opts.reason) or ""
        Dl.fallback = UI.push({
            title = L("lobby.download.map", "DOWNLOAD MAP"),
            subtitle = shown(code),
            description = reason,
            buttons = { { label = promptAction(opts), description = reason, onClick = start } },
        })
    else
        pcall(function() Dl.screen.Download:SetFocus() end)
    end
    draw()
    MapLive.info(code, function(_, why)
        if why and Dl.code == code and not Dl.event then Dl.event = { stage = "error", message = why } end
        if Dl.code == code then draw() end
    end)
end

function Live.localizeDownload()
    UI.localizeScreen(Dl.screen, "download")
    if alive(Dl.screen) then draw() end
end

--- The download screen's map, while it is up. The older UI's fallback
--- screen cannot be watched, so it counts for half a minute after it opens.
function Live.showing()
    local fallback = Dl.fallback and os.clock() - (Dl.fallbackAt or 0) < 30
    return (alive(Dl.screen) or fallback) and Dl.code or nil
end

end

--- The last game hosted, or the first installed map and its first mode.
local function defaultGame()
    local maps = installedMaps()
    local raw = readFile(LAST_GAME)
    local code, modeId = (raw or ""):match("^([^\t]+)\t([%w_]+)")
    local chosen
    for _, map in ipairs(maps) do
        if map.code == code then chosen = map end
    end
    chosen = chosen or maps[1]
    if not chosen then return nil, nil end
    local modes = modesFor(chosen)
    local mode = MODES.first(modes, chosen.code)
    for _, m in ipairs(modes) do
        if m.id == modeId then mode = m end
    end
    return chosen, mode
end

local function saveGame()
    if not (Game.map and Game.mode) then return end
    local f = io.open(LAST_GAME, "w")
    if f then
        f:write(Game.map.code, "\t", Game.mode.id, "\n")
        f:close()
    end
end

--- The smallest MAX PLAYERS the host can pick with `present` players in the
--- fireteam: PlayFab does not shrink a lobby below its members.
local function minPlayers(present)
    return math.max(MIN_PLAYERS, math.min(present or 0, FIRETEAM_SIZE))
end

--- Hand Game.maxPlayers to the native half, which resizes the PlayFab lobby
--- this game owns (and every lobby it creates from now on), and to the
--- listing. The lobby turns away anyone past it, however they join; the
--- game's GameSession is held to it at once (holdFireteamSize). Returns the
--- native half's reply ("ok", "kept" or "error ..."), or why there is none.
local function applyMaxPlayers()
    Games.setMaxPlayers(Game.maxPlayers)
    local native = MOD_DIR .. "\\native\\"
    local route = Games.put("lobby_max.txt", tostring(Game.maxPlayers), "lobby_max_reply.txt")
    if not route then return "error " .. L("lobby.max.write", "cannot write lobby_max.txt") end
    local apply = package and package.loadlib and package.loadlib(native .. "mjolnir_lobby.dll", "mjolnir_lobby_max")
    if not apply then return "error " .. L("lobby.download.native", "the native half is not installed") end
    local ok, err = pcall(apply)
    if not ok then return "error " .. tostring(err) end
    local reply = (Games.reply("lobby_max_reply.txt", route)
        or ("error " .. L("lobby.download.no_reply", "no reply"))):gsub("%s+$", "")
    return reply
end

--- The size PlayFab reports for the lobby, or nil when there is none.
local function lobbyMax()
    local text = Games.connectionText()
    if not text then return nil end
    return tonumber(text:match("\nmax (%d+)") or "")
end

-- PlayFab throttles lobby updates: thirty in twenty seconds left the lobby
-- at an early size while every call still returned success (2026-10-04). So
-- a click only changes the number; the lobby gets the last one once the
-- host stops clicking, is read back, and is sent again until it holds it.
local RESIZE_DELAY_MS = 1500
local RESIZE_CHECK_MS = 5000
local RESIZE_TRIES = 5
local resizeToken = 0

local function resizeLobby(delay, tries)
    resizeToken = resizeToken + 1
    local token = resizeToken
    ExecuteInGameThreadWithDelay(delay, function()
        if token ~= resizeToken then return end   -- a newer click took over
        local reply = applyMaxPlayers()
        log("max players: " .. Game.maxPlayers .. " (" .. reply .. ")")
        if reply:match("^error") then
            setText(Lobby and Lobby.Status, L("lobby.max.failed", "MAX PLAYERS NOT APPLIED: {error}",
                { error = Games.nativeFailure(reply:sub(7)) }))
            return
        end
        if not reply:match("^ok") then return end   -- kept for the next lobby
        ExecuteInGameThreadWithDelay(RESIZE_CHECK_MS, function()
            if token ~= resizeToken then return end
            local held = lobbyMax()
            if not held or held == Game.maxPlayers then return end
            if tries >= RESIZE_TRIES then
                log("max players: the lobby still holds " .. held .. " after " .. tries .. " tries")
                setText(Lobby and Lobby.Status, L("lobby.max.unchanged",
                    "MAX PLAYERS NOT APPLIED: the lobby still holds {total}",
                    { total = held }))
                return
            end
            log("max players: the lobby holds " .. held .. "; sending " .. Game.maxPlayers .. " again")
            resizeLobby(0, tries + 1)
        end)
    end)
end

--- The host's MAX PLAYERS, kept within what the fireteam allows and saved
--- for the next session.
local function setMaxPlayers(size, present)
    size = math.max(minPlayers(present), math.min(FIRETEAM_SIZE, size))
    if size == Game.maxPlayers then return end
    Game.maxPlayers = size
    local f = io.open(MAX_PLAYERS_FILE, "w")
    if f then
        f:write(tostring(size), "\n")
        f:close()
    end
    setText(Lobby and Lobby.Status, L("lobby.max.size", "UP TO {total} PLAYERS CAN BE IN THIS FIRETEAM", { total = size }))
    resizeLobby(RESIZE_DELAY_MS, 1)
end

--- The players in the fireteam: the frontend's player states.
local function rosterPlayers()
    local roster = {}
    pcall(function()
        local players = UI.playerController():GetWorld().GameState.PlayerArray
        local guest = UI.split.guestState()
        players:ForEach(function(_, element)
            local ps = element:get()
            local okN, name = pcall(function() return ps:GetPlayerName():ToString() end)
            if okN and name and name ~= "" then
                -- The frontend often has no simulation pawn yet. Leave the
                -- team unknown until the game actually supplies one.
                local okT, team = pcall(function()
                    return ps:GetPawn().BlamGameTeam:GetGameTeamString():ToString():match("EBlamMultiplayerTeam::(%a+)")
                end)
                local address = UI.addressOf(ps)
                roster[#roster + 1] = { name = name, address = address, guest = guest ~= nil and address == guest,
                    team = okT and (team == "Red" or team == "Blue") and team or "Unassigned" }
            end
        end)
    end)
    return roster
end

-- The hub's site, which the emblem at the top right of every MJOLNIR screen
-- opens. The tags tell its analytics (Google Analytics reads utm_*) that the
-- visit came from the game: source game, medium menu, campaign logo, and
-- the screen it was clicked on as content (lobby, map-select ...).
Pick.SITE = "https://mjolnircore.com/"

--- Open `url` beside the game: the browser, or the app that takes the link.
function Pick.launch(url)
    return (pcall(function()
        StaticFindObject("/Script/Engine.Default__KismetSystemLibrary"):LaunchURL(url)
    end))
end

--- The site, from the emblem on `screen` (`content` names the screen); its
--- footer says so.
function Pick.openSite(screen, content)
    local url = Pick.SITE .. "?utm_source=game&utm_medium=menu&utm_campaign=logo&utm_content=" .. content
    local ok = Pick.launch(url)
    log((ok and "opened " or "could not open ") .. url)
    setText(screen and screen.Status, ok and L("lobby.link.opening", "OPENING MJOLNIRCORE.COM")
        or L("lobby.link.visit", "VISIT MJOLNIRCORE.COM"))
end

Pick.RULE_ROWS = 5   -- lines of the lobby card's settings, two settings a line

--- The lobby card's game settings ("LABEL: VALUE" lines) in its grid: two
--- columns of at most RULE_ROWS lines (`Rule<i>`, column A's first), the
--- last saying how many more there are; STANDARD RULES when none is
--- changed. The card keeps its height.
function Pick.drawRules(rules)
    local n = #rules
    local rows = math.min(Pick.RULE_ROWS, math.ceil(n / 2))
    local cells = {}
    for i = 1, math.min(n, rows * 2) do cells[i] = rules[i] end
    if n > rows * 2 then cells[rows * 2] = L("lobby.settings.more", "+{count} MORE", { count = n - rows * 2 + 1 }) end
    setShown(Lobby.RulesBox, true)
    setShown(Lobby.Rules, false)
    setShown(Lobby.RulesNone, n == 0)
    setShown(Lobby.RulesGrid, n > 0)
    for slot = 0, Pick.RULE_ROWS * 2 - 1 do
        local column, line = math.floor(slot / Pick.RULE_ROWS), slot % Pick.RULE_ROWS
        local cell = line < rows and cells[column * rows + line + 1] or nil
        setShown(Lobby["Rule" .. slot], cell ~= nil)
        if cell then
            local label, value = cell:match("^(.-):%s*(.*)$")
            setText(Lobby["Rule" .. slot .. "Label"], label or cell)
            setText(Lobby["Rule" .. slot .. "Value"], value or "")
        end
    end
end

--- `map`'s game type tiles on the map select: families, or on a UI container
--- from before the variant buttons, engines.
function Pick.tiles(map)
    local modes = modesFor(map)
    return Pick.has(Select, "Variant0") and MODES.families(modes) or MODES.engines(modes)
end

--- The map select's game type caption, beside the tiles: what the hovered
--- tile's mode is, else the chosen one's (an older UI container has only
--- the description).
function Pick.caption(mode)
    setText(Select.ModeName, mode and mode.name or "")
    setText(Select.ModeDescription, mode and mode.description
        or L("lobby.map.no_modes", "No game type is installed for this map."))
    -- Only an older UI container's tiles step: this one has variant buttons.
    local more = false
    if not Pick.has(Select, "Variant0") then
        for _, tile in ipairs(mode and Pick.map and Pick.tiles(Pick.map) or {}) do
            more = more or (#tile.variants > 1 and MODES.position(tile, mode.id) ~= nil)
        end
    end
    setText(Select.ModeFormat, MODES.format(mode) .. (more and "  /  " ..
        L("lobby.map.next_variant", "SELECT AGAIN FOR NEXT VARIANT") or ""))
end

function Pick.defaultHint(host)
    return host and L("lobby.hint.host", "INVITE FRIENDS TO YOUR FIRETEAM   /   START GAME WHEN EVERYONE IS READY")
        or L("lobby.hint.client", "THE HOST PICKS THE MAP AND GAME TYPE   /   THE GAME STARTS WHEN THE HOST IS READY")
end

local function drawLobby()
    if not UI.valid(Lobby) then return end
    UI.polish.reflow(Lobby, "lobby")
    local map, mode = Game.map, Game.mode
    setText(Lobby.MapTitle, map and (map.missing and Live.title(map.code) or titleOf(map))
        or L("lobby.map.none_installed", "NO MAPS INSTALLED"))
    local description, meta
    if not map then
        description = L("lobby.map.install",
            "Install the classic maps from the MJOLNIR launcher's Multiplayer page, or a map pack from mjolnircore.com.")
    elseif map.missing then
        description = L("lobby.map.missing",
            "This map is not installed on this PC. DOWNLOAD MAP installs it from mjolnircore.com without leaving the game.")
        meta = L("lobby.map.not_installed", "NOT INSTALLED ON THIS PC")
    elseif map.update then
        local versions = { version = map.update.version or "?", mine = map.update.have or "?" }
        description = L("lobby.map.version",
            "The host runs version {version} of this map; you have {mine}. UPDATE MAP installs the host's version without leaving the game.",
            versions)
        meta = L("lobby.map.version_short", "THE HOST HAS V{version}, YOU HAVE V{mine}", versions)
    else
        description, meta = map.description, Pick.facts(map, true)
    end
    setText(Lobby.MapDescription, description)
    Live.showCover(Lobby, map and map.code)
    -- The map tile's line (a UI container from mods-v0.39.0 on): its facts,
    -- or in gold why this PC cannot play it yet.
    local behind = map and (map.missing or map.update)
    setText(Lobby.MapMeta, meta or "")
    if UI.valid(Lobby.MapMeta) then
        pcall(function()
            Lobby.MapMeta:SetColorAndOpacity({ SpecifiedColor = behind and Pick.GOLD or Pick.GREY, ColorUseRule = 0 })
        end)
    end
    setText(Lobby.ModeTitle, mode and mode.name or "")
    pcall(function()
        local shown = Pick.gameType.showIcon(Lobby.ModeIcon, mode)
        setShown(Lobby.ModeIconBox, shown)
    end)
    setText(Lobby.ModeDescription, mode and mode.description or "")
    local roster = rosterPlayers()
    local teams = mode and mode.teams
    -- A fireteam client sees the host's choice; only the host changes it or
    -- starts the game.
    local host = Net.isHost()
    local split = host and UI.split.active()
    if UI.navigation then UI.navigation.adopt(Lobby, "lobby")
    elseif split then UI.splitMenu.watchLobby(Lobby) end
    local setup = host and UI.split.options.enabled and (split or #roster == 1)
    setText(Lobby.InviteLabel, split and L("lobby.split.title", "SPLIT SCREEN")
        or setup and L("lobby.split.invite", "INVITE / SPLIT SCREEN")
        or L("lobby.invite", "INVITE FRIENDS"))
    setShown(Lobby.Invite, not split or setup)
    setText(Lobby.SubTitle, split and L("lobby.split.header", "LOCAL SPLIT SCREEN  /  MJOLNIR")
        or L("lobby.custom", "CUSTOM GAME  /  MJOLNIR"))
    -- The lobby's teams (team_picker.lua, #516): the host's list follows the
    -- fireteam; a client shows the one its host sent. A host from before
    -- them sends none, and its players wait for the game's assignment.
    local picker = teams and not split and UI.teams and UI.teams.active(host)
    if host and UI.teams then
        local names = {}
        for _, player in ipairs(roster) do names[#names + 1] = player.name end
        UI.teams.sync(names)
    end
    setText(Lobby.PlayersHeading, L("lobby.roster", "PLAYERS  /  {count}", { count = #roster }))
    setText(Lobby.MatchFormat, MODES.format(mode))
    -- The player card is in UI containers built with MJOLNIRLobby 0.37.0 or
    -- later: an older one has nothing to open, so it is not offered.
    local card = Pick.has(Lobby, "PlayerCard")
    local hint
    if split then
        hint = not UI.split.managed() and L("lobby.split.local", "Two local players")
            or UI.split.options.keyboard and L("lobby.split.keyboard", "P1   Keyboard and mouse\nP2   Controller 1")
            or L("lobby.split.pads", "P1   Controller 1\nP2   Controller 2")
    else
        if picker then
            hint = card and L("lobby.team.change", "Select your name to change team. The host can move any player.")
                or L("lobby.team.set", "The match starts on these teams.")
        else
            hint = teams and L("lobby.team.auto", "Teams are assigned by the game when the match starts.")
                or L("lobby.team.ffa", "Every Spartan for themselves.")
        end
        if card then
            hint = hint .. "  " .. L("lobby.team.profile", "Select a player to open their profile.")
            if UI.armory.label() then hint = hint .. "  " .. L("lobby.team.armory", "Your own opens the Armory.") end
        end
    end
    setText(Lobby.TeamHint, hint)
    -- The card's tiles open their pickers for the host and only show for a
    -- fireteam client (HitTestInvisible); CHANGE marks the ones that open.
    UI.polish.lobbyChoices(Lobby, host, hasGameSettings())
    setShown(Lobby.MapTileChange, host)
    setShown(Lobby.ModeTileChange, host)
    setShown(Lobby.RulesChange, host and hasGameSettings())
    -- JOIN THE DISCORD, beside the emblem (a UI container from mods-v0.39.0
    -- on); everyone in the fireteam has it.
    setShown(Lobby.Discord, true)
    setText(Lobby.DiscordLink, (Pick.DISCORD:gsub("^https://", "")))
    UI.setEnabled(Lobby.Start, host and map ~= nil and mode ~= nil)
    setShown(Lobby.Start, host)
    setShown(Lobby.Listing, host and not split)
    -- A fireteam client without the host's map: START becomes its download.
    local fetch = not host and map and (map.missing or map.update)
    setText(Lobby.StartLabel, fetch and (map.update and L("lobby.update.map", "UPDATE MAP")
        or L("lobby.download.map", "DOWNLOAD MAP"))
        or L("lobby.start", "START GAME"))
    if fetch then
        setShown(Lobby.Start, true)
        UI.setEnabled(Lobby.Start, true)
    end
    setText(Lobby.ListingLabel, Games.isPublic() and L("lobby.public", "PUBLIC GAME") or L("lobby.private", "PRIVATE GAME"))
    -- The share link or join code under it (share.lua; a UI container with
    -- ShareRow): the host's, and a public game's guests'.
    if Pick.share then Pick.share.drawLobby() end
    -- MAX PLAYERS: a runtime pack from before it has no such row, and the
    -- fireteam stays at FIRETEAM_SIZE.
    setShown(Lobby.MaxPlayersRow, host and not split)
    setText(Lobby.MaxPlayersValue, tostring(Game.maxPlayers))
    UI.setEnabled(Lobby.MaxPlayersDown, Game.maxPlayers > minPlayers(#roster))
    UI.setEnabled(Lobby.MaxPlayersUp, Game.maxPlayers < FIRETEAM_SIZE)
    -- GAME SETTINGS (host only), and the rules away from the defaults on the
    -- card for everyone: a client's come from the host's lobby message.
    local modeId = mode and mode.id
    local rules = host and Settings.changes(modeId) or Settings.describe(clientRules, modeId)
    if Pick.has(Lobby, "RulesGrid") then
        Pick.drawRules(rules)
    else
        setText(Lobby.Rules, #rules > 0 and table.concat(rules, "\n") or "")
        setShown(Lobby.RulesBox, #rules > 0)
    end
    setShown(Lobby.FindGames, not split and hasFindGames())
    setShown(Lobby.Theater, not split and Pick.theater.availableFn())
    local status = split and UI.splitMenu.status() or host and Games.status() or MODES.missingNote()
    -- A fireteam client that cannot play the host's map yet: what START
    -- (DOWNLOAD MAP or UPDATE MAP) does about it.
    if fetch then
        status = map.missing and L("lobby.map.download_hint",
            "THIS MAP IS NOT ON THIS PC   /   DOWNLOAD MAP INSTALLS IT WITHOUT LEAVING THE GAME")
            or L("lobby.map.update_hint", "UPDATE MAP INSTALLS THE HOST'S VERSION WITHOUT LEAVING THE GAME")
    end
    -- The host: who is still getting the map.
    local waiting, pct = 0, nil
    if host and map then waiting, pct = Live.waitingOn(map.code) end
    if waiting > 0 then
        status = L.plural("lobby.download.waiting_players", waiting,
            "WAITING FOR {count} PLAYER TO DOWNLOAD {map}{progress}",
            "WAITING FOR {count} PLAYERS TO DOWNLOAD {map}{progress}",
            { map = titleOf(map), progress = waiting == 1 and pct and string.format(" (%d%%)", pct) or "" })
    end
    if status ~= "" and status ~= listingStatus then setText(Lobby.Status, status) end
    -- A line that no longer holds gives way to the lobby's resting line. A
    -- guest has no listing line to replace it, so "THIS MAP IS NOT ON THIS
    -- PC" stayed up after the download had finished and the map was in
    -- (two PCs, 2026-11-28): players read it as the download having failed.
    if status == "" and listingStatus and listingStatus ~= "" then
        setText(Lobby.Status, Pick.defaultHint(host))
    end
    listingStatus = status
    local okMine, mineName = pcall(function()
        local pc = UI.playerController()
        return UI.valid(pc) and pc.PlayerState:GetPlayerName():ToString() or nil
    end)
    local mine = okMine and mineName or nil
    if UI.teams then UI.teams.apply(mine, not split and UI.teams.active(host)) end
    local downloads = Live.progress.rows(roster, mine, MapLive.current(), host and Live.states or Live.peers,
        map and map.code, os.time())
    Live.transfers = host and Live.progress.encode(downloads, Live.names) or nil
    local cardSlots = {}
    for _, group in ipairs({ "FFA", "Red", "Blue", "Unassigned" }) do
        local members = {}
        for _, player in ipairs(roster) do
            local playerGroup = split and (player.guest and "Blue" or "Red")
                or picker and UI.teams.group(player.name) or player.team
            if (not teams and group == "FFA") or (teams and playerGroup == group) then
                -- The hub account, once known (docs/player_identity.md).
                local hub = not player.guest and Identity.lookup(player.name)
                local isLocal = mine ~= nil and player.name == mine
                members[#members + 1] = {
                    name = hub and hub.name or (player.guest and player.name:match("^%d+$")
                        and L("lobby.split.guest", "Player 2") or player.name),
                    rawName = player.name,
                    address = player.address,
                    guest = player.guest,
                    id = hub and hub.id,
                    reports = hub and hub.reports or 0,
                    isLocal = isLocal,
                    isHost = host and isLocal,
                }
            end
        end
        setShown(Lobby[group .. "Roster"], (group == "FFA" and not teams) or
            (teams and group ~= "FFA" and (group ~= "Unassigned" or #members > 0)))
        local title = group == "FFA" and L("lobby.fireteam", "FIRETEAM") or
            Report.team(group, true)
        setText(Lobby[group .. "Heading"], title .. "  /  " .. tostring(#members))
        for i = 0, ROSTER_ROWS - 1 do
            local member = members[i + 1]
            if member then
                cardSlots[group .. ":" .. i] = {
                    name = member.rawName,
                    address = member.address,
                    hubName = member.name,
                    userId = member.id,
                    reports = member.reports,
                    group = group,
                    guest = member.guest,
                    isLocal = member.isLocal,
                    isHost = member.isHost,
                    download = not member.guest and downloads[member.rawName] or nil,
                }
            end
            setText(Lobby[group .. "Player" .. i], member and UI.playerText.display(member.name) or "")
            setShown(Lobby[group .. "Player" .. i], member ~= nil)
            -- A UI container with hub avatars has a row around the name: it
            -- shows and hides, and holds the avatar.
            local okR, row = pcall(function() return Lobby[group .. "PlayerRow" .. i] end)
            if okR and UI.valid(row) then
                setShown(row, member ~= nil)
                Report.showAvatar(Lobby[group .. "PlayerAvatar" .. i], member and member.id)
            end
        end
    end
    if Pick.playerCard and Pick.playerCard.setRoster then
        Pick.playerCard.setRoster(cardSlots)
    end
end

local function showDetails(map)
    if not (UI.valid(Select) and map) then return end
    UI.polish.reflow(Select, "mapselect")
    setText(Select.MapTitle, titleOf(map))
    setText(Select.MapTags, Pick.facts(map))
    -- The hub's summary says what the map is; the installed record says
    -- only where it came from.
    local listing = MapLive.cached(map.code)
    local about = (listing and listing.summary) or map.description or ""
    setText(Select.MapDescription, map.missing and L("lobby.map.install_hint", "NOT INSTALLED: SELECT DOWNLOADS IT.  {summary}",
        { summary = about }) or about)
    Live.showCover(Select, map.code)
    setText(Select.MapMeta, Live.metaLine(map.code))
    local modes = modesFor(map)
    local tiles = Pick.tiles(map)
    local split = Pick.has(Select, "Variant0")
    local picked = Pick.map and Pick.map.code == map.code and Pick.mode or nil
    for i = 0, MODE_BUTTONS - 1 do
        local tile, button = tiles[i + 1], Select["Mode" .. i]
        setShown(button, tile ~= nil)
        if tile then
            local mode = MODES.shown(tile, picked)
            local label = Select["Mode" .. i .. "Label"]
            -- One line on a tab. An older container's tiles stand for a variant,
            -- where there is a choice.
            setText(label, split and (tile.short or tile.name) or (#tile.variants > 1 and mode.name or tile.name))
            local chosen = picked == mode
            pcall(function() button:SetBackgroundColor(chosen and SELECTED_BACKGROUND or NORMAL_BACKGROUND) end)
            pcall(function() label:SetColorAndOpacity({ SpecifiedColor = chosen and ACCENT or WHITE, ColorUseRule = 0 }) end)
            -- A tile's icon, and the bar under the chosen one (an older UI
            -- container has rows of text).
            pcall(function() Pick.gameType.showIcon(Select["Mode" .. i .. "Icon"], mode) end)
            pcall(function() Select["Mode" .. i .. "Mark"]:SetVisibility(chosen and 3 or 2) end)
        end
    end
    -- A map only hovered over has no choice yet, so no variants to choose from.
    if split then Pick.gameType.showVariants(Select, picked and MODES.tileOf(tiles, picked.id), picked) end
    Pick.caption(picked or modes[1])
end

local function drawSelect()
    if not UI.valid(Select) then return end
    UI.setEnabled(Select.Select, Pick.map ~= nil and Pick.mode ~= nil)
    local maps = Pick.list()
    local missing = 0
    for _, map in ipairs(maps) do if map.missing then missing = missing + 1 end end
    -- A UI container with a row's game and tag says DOWNLOAD there; an older
    -- one in the label.
    local tagged = Pick.has(Select, "Map0Tag")
    for i = 0, MAP_BUTTONS - 1 do
        local map, button = maps[i + 1], Select["Map" .. i]
        setShown(button, map ~= nil)
        if map then
            local label = Select["Map" .. i .. "Label"]
            setText(label, titleOf(map) .. ((map.missing and not tagged) and "   /   " ..
                L("lobby.download", "DOWNLOAD") or ""))
            local chosen = Pick.map and Pick.map.code == map.code
            local colour = chosen and ACCENT or (map.missing and { R = 0.6, G = 0.66, B = 0.72, A = 1 } or WHITE)
            pcall(function()
                button:SetBackgroundColor(chosen and SELECTED_BACKGROUND or NORMAL_BACKGROUND)
                label:SetColorAndOpacity({ SpecifiedColor = colour, ColorUseRule = 0 })
            end)
            if tagged then
                local current = Game.map and Game.map.code == map.code
                setText(Select["Map" .. i .. "Game"], Pick.GAME_BADGES[Pick.gameOf(map) or ""] or "")
                local tag = Select["Map" .. i .. "Tag"]
                setText(tag, map.missing and
                    L("lobby.download", "DOWNLOAD") or (current and L("lobby.map.current", "CURRENT") or ""))
                pcall(function()
                    tag:SetColorAndOpacity({ SpecifiedColor = map.missing and Pick.GOLD or ACCENT, ColorUseRule = 0 })
                end)
            end
        end
    end
    -- The chips (a runtime pack from before them has none: these do nothing).
    local f = Pick.filters
    setText(Select.FilterGameValue, f.game and Pick.GAME_NAMES[f.game] or L("lobby.all", "ALL"))
    setText(Select.FilterSourceValue, f.source == "official" and L("lobby.map.official", "OFFICIAL")
        or f.source == "community" and L("lobby.map.community", "COMMUNITY") or L("lobby.all", "ALL"))
    setText(Select.FilterInstalledValue, f.installedOnly and L("lobby.download.installed", "INSTALLED")
        or L("lobby.all", "ALL"))
    for key, on in pairs({ Game = f.game ~= nil, Source = f.source ~= nil, Installed = f.installedOnly }) do
        pcall(function() Select["Filter" .. key]:SetBackgroundColor(on and SELECTED_BACKGROUND or NORMAL_BACKGROUND) end)
    end
    if Pick.query == "" then
        local count = L("lobby.map.count", "MAPS   /   {count}", { count = #maps })
        if missing > 0 then
            count = count .. "   /   " .. L("lobby.map.pending", "{count} TO DOWNLOAD", { count = missing })
        end
        setText(Select.ListCount, count)
    elseif #maps == 0 then
        setText(Select.ListCount, L("lobby.map.none", "NO MAP MATCHES \"{query}\"", { query = L.upper(Pick.query) }))
    else
        setText(Select.ListCount, L("lobby.map.matches", "{count} OF {total} MAPS MATCH",
            { count = #maps, total = Pick.total or #maps }))
    end
    if Pick.has(Select, "SearchBox") then
        setShown(Select.SearchClear, Pick.query ~= "")
        setText(Select.Status, (Pick.query ~= "" and Pick.map)
            and L("lobby.map.use", "SELECT TO USE {map}", { map = titleOf(Pick.map) })
            or L("lobby.map.search", "SEARCH BY NAME   /   CHOOSE A MAP, THEN SELECT"))
    end
    showDetails(Pick.map)
end

local function pickMap(map)
    if not map then return end
    local keep
    local modes = modesFor(map)
    for _, m in ipairs(modes) do
        if Pick.mode and m.id == Pick.mode.id then keep = m end
    end
    -- Coming from another map, a map with a game type of its own opens on
    -- it, whatever was being played (MODES.own); the game type in hand is
    -- kept otherwise, and when picking among this map's own.
    local arrived = not (Pick.map and Pick.map.code == map.code)
    Pick.map, Pick.mode = map, (arrived and MODES.own(modes, map.code)) or keep or MODES.first(modes, map.code)
    drawSelect()
end

local function openMapSelect()
    Pick.map, Pick.mode = Game.map, Game.mode
    -- A fresh search, and the installed maps read once for it rather than
    -- on every key.
    Pick.query, Pick.clickAt, Pick.installed = "", nil, installedMaps()
    Select = pushScreen(SELECT_CLASS)
    if not Select then
        log("map select: could not push " .. SELECT_CLASS)
        return
    end
    -- A UI container from before 2026-11-28 holds the game type's name to a
    -- fixed 300 wide, so a long one (PELICAN WARFARE) drew over the
    -- description: let it grow, with a gap before the description.
    pcall(function()
        Select.ModeTagSize:ClearWidthOverride()
        Select.ModeTagSize:SetMinDesiredWidth(300)
        Select.ModeTagSize.Slot:SetPadding({ Left = 0, Top = 0, Right = 24, Bottom = 0 })
    end)
    drawSelect()
    -- The chosen map's row in view (the middle of the list), wherever it is.
    for i, map in ipairs(Pick.shown or {}) do
        if Pick.map and map.code == Pick.map.code then
            pcall(function() Select.MapList:ScrollWidgetIntoView(Select["Map" .. (i - 1)], false, 2, 0) end)
            break
        end
    end
    -- The hub's maps, for the rows of maps this PC does not have.
    MapLive.refresh(function() if UI.valid(Select) then drawSelect() end end)
    -- Typing searches straight away; a UI container from before the search
    -- box focuses SELECT.
    local searching = UI.valid(Select.SearchBox) and pcall(function()
        Select.SearchBox:SetText(FText(""))
        Select.SearchBox:SetKeyboardFocus()
    end)
    if not searching then pcall(function() Select.Select:SetFocus() end) end
end

-- Keep the game type draft separate from the map picker and hosted game.
-- Older runtime UI packs can still choose explicitly through CHANGE MAP.
Pick.gameType = dofile(MOD_DIR .. "\\Scripts\\gametype.lua").new({
    reflow = UI.polish.reflow,
    localizeScreen = UI.localizeScreen,
    valid = UI.valid, alive = alive, loadClass = loadClass, pushScreen = pushScreen,
    sameWidget = function(a, b) return UI.addressOf(a) == UI.addressOf(b) end,
    current = function() return Game.map, Game.mode end,
    modesFor = modesFor, isHost = Net.isHost, titleOf = titleOf, modes = MODES,
    showCover = Live.showCover,
    commit = function(mode)
        Game.mode = mode
        saveGame()
        Games.changed()
        drawLobby()
    end,
    fallback = openMapSelect,
    focusLobby = function()
        if alive(Lobby) then
            drawLobby()
            pcall(function() (Pick.has(Lobby, "ModeTile") and Lobby.ModeTile or Lobby.GameType):SetFocus() end)
        end
    end,
    note = function(message) if alive(Lobby) then setText(Lobby.Status, message) end end,
})

--- The game's own Friends screen (Platform and Cross-Platform friends, each
--- with + Invite), as the fireteam panel's INVITE + rows open it: their
--- click event, called on one of them. The rows belong to the UI layout's
--- squad widget, alive under every screen.
local function openFriends()
    local row = UI.liveWidget("WBP_SquadBlankListViewItem_C", function() return true end)
    if not row then
        setText(Lobby.Status, L("lobby.invite.unavailable", "The fireteam panel is not loaded; invite from the main menu."))
        return
    end
    local ok, err = pcall(function() row:BP_OnClicked() end)
    if not ok then
        setText(Lobby.Status, L("lobby.invite.failed", "Could not open Friends: {error}", { error = tostring(err) }))
    end
end

-------------------------------------------------------------------------------
-- FIND GAMES
-------------------------------------------------------------------------------
--
-- Public games from the hub (games.lua) as a server table: a row per game
-- with its server name and host, map, game type, players, ping and status,
-- in columns that line up. A column's heading sorts by it (again reverses
-- it); the chips above filter by game type and map, and hide full games,
-- matches under way and maps not installed. Hovering a row previews it,
-- clicking chooses it; JOIN joins the chosen game the way an accepted invite
-- would, and QUICK JOIN joins the best open game the filters allow. The list
-- refreshes itself every AUTO_REFRESH seconds while it is up, and the sort
-- and filters are kept in find_games.txt.
--
-- A UI container from before the table (one button label per row) still
-- works: its rows get the old one-line label, unsorted and unfiltered.

-- One block, so its locals stay out of the main chunk's (Lua allows 200).
local openFindGames, onFindEvent, tickFind, modeName
local pickUpJoin -- Joining from a link, below
local openSettings -- GAME SETTINGS, below
do
local FIND_PREFS = MOD_DIR .. "\\find_games.txt"
local AUTO_REFRESH = 30   -- seconds
local NOTE_SECONDS = 10   -- how long a join message stays in the footer
local PIPS = 16

-- The screen's colours (build_mjolnir_ui.py), as Lua colours.
local FIND = {
    accent = { R = 0.46, G = 0.79, B = 0.94, A = 1 },
    white = { R = 0.88, G = 0.95, B = 1.0, A = 1 },
    grey = { R = 0.46, G = 0.61, B = 0.70, A = 1 },
    dim = { R = 0.20, G = 0.30, B = 0.36, A = 1 },
    gold = { R = 1.0, G = 0.80, B = 0.35, A = 1 },
    green = { R = 0.45, G = 0.88, B = 0.55, A = 1 },
    red = { R = 1.0, G = 0.32, B = 0.28, A = 1 },
}
local ZEBRA_BACKGROUND = { R = 1.35, G = 1.35, B = 1.35, A = 1.1 }
local ROW_CHOSEN_BACKGROUND = { R = 1.8, G = 2.0, B = 2.0, A = 1.4 }
local CHIP_ON_BACKGROUND = { R = 3.0, G = 3.5, B = 3.5, A = 1.3 }

-- A column: its widget names' key, heading, and the footer's wording.
local SORT_UP, SORT_DOWN = "\226\150\178", "\226\150\188"   -- U+25B2, U+25BC
local SORTS, STATES
local function localizeFind()
    local asc, desc = L("lobby.sort.asc", "A TO Z"), L("lobby.sort.desc", "Z TO A")
    local full = L("lobby.state.full", "FULL")
    SORTS = {
        name = { col = "Name", title = L("lobby.sort.server", "SERVER"), asc = asc, desc = desc },
        map = { col = "Map", title = L("lobby.sort.map", "MAP"), asc = asc, desc = desc },
        type = { col = "Type", title = L("lobby.type", "GAME TYPE"), asc = asc, desc = desc },
        players = { col = "Players", title = L("lobby.sort.players", "PLAYERS"),
            asc = L("lobby.sort.fewest", "FEWEST FIRST"), desc = L("lobby.sort.most", "MOST FIRST"), descFirst = true },
        ping = { col = "Ping", title = L("lobby.sort.ping", "PING"),
            asc = L("lobby.sort.low", "LOWEST FIRST"), desc = L("lobby.sort.high", "HIGHEST FIRST") },
        state = { col = "State", title = L("lobby.sort.status", "STATUS"),
            asc = L("lobby.sort.open", "OPEN FIRST"), desc = L("lobby.sort.full", "FULL FIRST") },
    }

    STATES = {
        open = { label = L("lobby.name", "LOBBY"),
            kicker = L("lobby.state.lobby", "IN THE LOBBY"), color = FIND.green, rank = 0 },
        in_game = { label = L("lobby.state.playing", "IN MATCH"),
            kicker = L("lobby.state.ongoing", "MATCH UNDER WAY"), color = FIND.accent, rank = 1 },
        full = { label = full, kicker = full, color = FIND.red, rank = 2 },
    }
end
localizeFind()

-- Saved: the sort, the game type filter and the three toggles. The map
-- filter lasts while the screen is up.
local Prefs = { sort = "ping", desc = false, type = nil, full = false, match = false, have = false }

local function loadFindPrefs()
    for k, v in (readFile(FIND_PREFS) or ""):gmatch("([%w_]+)=([^\r\n]*)") do
        if k == "sort" and SORTS[v] then
            Prefs.sort = v
        elseif k == "desc" or k == "full" or k == "match" or k == "have" then
            Prefs[k] = v == "1"
        elseif k == "type" then
            Prefs.type = v ~= "" and v or nil
        end
    end
end

local function saveFindPrefs()
    local f = io.open(FIND_PREFS, "w")
    if not f then return end
    for _, k in ipairs({ "sort", "desc", "type", "full", "match", "have" }) do
        local v = Prefs[k]
        if type(v) == "boolean" then v = v and "1" or "0" end
        f:write(k, "=", tostring(v or ""), "\n")
    end
    f:close()
end

function modeName(id)
    for _, mode in ipairs(MODES) do
        if mode.id == id then return mode.name end
    end
    return (L.upper(tostring(id or "")):gsub("_", " "))
end

local function teamsMode(id)
    for _, mode in ipairs(MODES) do
        if mode.id == id then return mode.teams == true end
    end
    return false
end

--- The installed maps by code, read once per refresh rather than per row.
local function indexMaps()
    Found.maps = {}
    for _, map in ipairs(installedMaps()) do Found.maps[map.code] = map end
end

local function ownMap(g)
    return Found.maps[g.map_code]
end

--- The game runs another hub release of its map than this PC has.
local function otherRelease(g)
    return ownMap(g) ~= nil and MapLive.differs(g.map_code, g.map_release_id)
end

-- Public listings have a canonical name for older clients and the Hub.
-- Translate only the generated default. Keep custom server names verbatim.
local function gameName(g)
    if g.host and g.name == g.host .. "'s game" then
        return L("lobby.find.generated", "{host}'s game", { host = g.host })
    end
    if g.name == "MJOLNIR game" then return L("lobby.find.anonymous", "MJOLNIR game") end
    return g.name
end

local function mapTitle(g)
    local map = ownMap(g)
    if map then return titleOf(map) end
    return (L.upper(tostring(g.map_title or g.map_code or "?")):gsub(" %(CLASSIC CE%)", ""))
end

local function stateOf(g)
    if g.state == "full" or (g.max_players and (g.players or 0) >= g.max_players) then return "full" end
    return g.state == "in_game" and "in_game" or "open"
end

local function otherVersion(g)
    return g.client_version and g.client_version ~= LOBBY_VERSION
end

--- Signal bars for an estimated ping: how many of four, and their colour.
local function pingBars(ms)
    if not ms then return 0, FIND.dim end
    if ms <= 60 then return 4, FIND.green end
    if ms <= 110 then return 3, FIND.green end
    if ms <= 170 then return 2, FIND.gold end
    return 1, FIND.red
end

local function tint(block, color)
    pcall(function() block:SetColorAndOpacity({ SpecifiedColor = color, ColorUseRule = 0 }) end)
end

local function brush(border, color)
    pcall(function() border:SetBrushColor(color) end)
end

--- The table layout, or a container from before it.
local function tableLayout()
    if Found.table == nil then
        local ok, yes = pcall(function() return Find.TableHeader:IsValid() end)
        Found.table = ok and yes == true
    end
    return Found.table
end

local function sortValue(g, key)
    if key == "name" then return L.lower(tostring(gameName(g) or "")) end
    if key == "map" then return mapTitle(g) end
    if key == "type" then return modeName(g.game_type) end
    if key == "players" then return g.players or 0 end
    if key == "ping" then return g.ping_ms or math.huge end
    return STATES[stateOf(g)].rank
end

--- The table's order: the chosen column, then fuller games, then nearer,
--- then the id, so the order is total and rows don't swap on a refresh.
local function before(a, b)
    local va, vb = sortValue(a, Prefs.sort), sortValue(b, Prefs.sort)
    if va ~= vb then
        if Prefs.desc then return va > vb end
        return va < vb
    end
    if (a.players or 0) ~= (b.players or 0) then return (a.players or 0) > (b.players or 0) end
    local pa, pb = a.ping_ms or math.huge, b.ping_ms or math.huge
    if pa ~= pb then return pa < pb end
    return tostring(a.id) < tostring(b.id)
end

local function passes(g)
    if Prefs.type and g.game_type ~= Prefs.type then return false end
    if Found.mapFilter and g.map_code ~= Found.mapFilter then return false end
    local state = stateOf(g)
    if Prefs.full and state == "full" then return false end
    if Prefs.match and state == "in_game" then return false end
    if Prefs.have and not ownMap(g) then return false end
    return true
end

local function filtering()
    return Prefs.type ~= nil or Found.mapFilter ~= nil or Prefs.full or Prefs.match or Prefs.have
end

--- Found.games: the rows, filtered and sorted. The old layout lists the
--- hub's order, unfiltered.
local function applyView()
    local list = {}
    local legacy = not tableLayout()
    for _, g in ipairs(Found.all) do
        if legacy or passes(g) then list[#list + 1] = g end
    end
    if not legacy then table.sort(list, before) end
    Found.matching = #list
    Found.games = {}
    for i = 1, math.min(#list, GAME_ROWS) do Found.games[i] = list[i] end
    -- The chosen game stays chosen while it is in view; otherwise the top row.
    local keep
    for _, g in ipairs(Found.games) do
        if Found.chosen and g.id == Found.chosen.id then keep = g end
    end
    Found.chosen = keep or Found.games[1]
    if Found.hovered then
        local still
        for _, g in ipairs(Found.games) do
            if g.id == Found.hovered.id then still = g end
        end
        Found.hovered = still
    end
end

--- The next value of a cycling filter: nil (ALL), then each choice, then
--- back to ALL.
local function cycle(choices, current)
    if current == nil then return choices[1] end
    for i, v in ipairs(choices) do
        if v == current then return choices[i + 1] end
    end
    return nil
end

--- The game types listed now: menu order first, then any others.
local function typeChoices()
    local present, out, others = {}, {}, {}
    for _, g in ipairs(Found.all) do
        if g.game_type then present[g.game_type] = true end
    end
    for _, mode in ipairs(MODES) do
        if present[mode.id] then
            out[#out + 1] = mode.id
            present[mode.id] = nil
        end
    end
    for id in pairs(present) do others[#others + 1] = id end
    table.sort(others)
    for _, id in ipairs(others) do out[#out + 1] = id end
    return out
end

--- The maps listed now, by title.
local function mapChoices()
    local seen, out = {}, {}
    for _, g in ipairs(Found.all) do
        if g.map_code and not seen[g.map_code] then
            seen[g.map_code] = mapTitle(g)
            out[#out + 1] = g.map_code
        end
    end
    table.sort(out, function(a, b) return seen[a] < seen[b] end)
    return out, seen
end

local function ago(seconds)
    if seconds < 5 then return L("lobby.find.now", "JUST NOW") end
    if seconds < 60 then return L("lobby.find.seconds", "{count} S AGO", { count = seconds }) end
    return L("lobby.find.minutes", "{count} MIN AGO", { count = math.floor(seconds / 60) })
end

--- The footer: a recent join message, the hub's error, or when the list
--- was fetched.
local function drawFindStatus()
    if not alive(Find) then return end
    local text
    if Found.note and os.time() - Found.note.at < NOTE_SECONDS then
        text = Found.note.text
    elseif Found.error then
        text = L("lobby.find.refresh_failed", "Could not refresh: {error}", { error = Found.error })
    elseif Found.fetchedAt then
        text = L("lobby.find.updated",
            "UPDATED {ago}   /   REFRESHES EVERY {seconds} S   /   SELECT A COLUMN HEADING TO SORT",
            { ago = ago(os.time() - Found.fetchedAt), seconds = AUTO_REFRESH })
    else
        text = Found.loading and L("lobby.find.searching", "Looking for games...") or ""
    end
    if not tableLayout() and not Found.note and not Found.error and Found.fetchedAt then
        text = L.plural("lobby.find.refresh", #Found.games,
            "{count} PUBLIC GAME   /   REFRESH FOR MORE",
            "{count} PUBLIC GAMES   /   REFRESH FOR MORE")
    end
    if text ~= Found.statusShown then
        Found.statusShown = text
        setText(Find.Status, text)
    end
end

local function findNote(text)
    Found.note = { text = text, at = os.time() }
    drawFindStatus()
end

local function drawFilters()
    local typeValue = Find.FilterTypeValue
    setText(typeValue, Prefs.type and modeName(Prefs.type) or L("lobby.all", "ALL"))
    tint(typeValue, Prefs.type and FIND.gold or FIND.white)
    local _, titles = mapChoices()
    local mapValue = Find.FilterMapValue
    setText(mapValue, Found.mapFilter and (titles[Found.mapFilter] or Found.mapFilter) or L("lobby.all", "ALL"))
    tint(mapValue, Found.mapFilter and FIND.gold or FIND.white)
    pcall(function() Find.FilterType:SetBackgroundColor(Prefs.type and CHIP_ON_BACKGROUND or NORMAL_BACKGROUND) end)
    pcall(function() Find.FilterMap:SetBackgroundColor(Found.mapFilter and CHIP_ON_BACKGROUND or NORMAL_BACKGROUND) end)
    for key, on in pairs({ Full = Prefs.full, Match = Prefs.match, Have = Prefs.have }) do
        brush(Find["Filter" .. key .. "Check"], on and FIND.accent or FIND.dim)
        tint(Find["Filter" .. key .. "Label"], on and FIND.white or FIND.grey)
        pcall(function() Find["Filter" .. key]:SetBackgroundColor(on and CHIP_ON_BACKGROUND or NORMAL_BACKGROUND) end)
    end
end

local function drawHeadings()
    for key, sort in pairs(SORTS) do
        local active = Prefs.sort == key
        setText(Find["Head" .. sort.col .. "Sort"], active and (Prefs.desc and SORT_DOWN or SORT_UP) or "")
        tint(Find["Head" .. sort.col .. "Label"], active and FIND.white or FIND.grey)
    end
    local sort = SORTS[Prefs.sort]
    setText(Find.ListOrder, L("lobby.find.order",
            "SORTED BY {column}, {order}", { column = sort.title, order = Prefs.desc and sort.desc or sort.asc }))
    local total, hidden = #Found.all, #Found.all - Found.matching
    local count = L("lobby.find.public", "PUBLIC GAMES   /   {count}", { count = total })
    if hidden > 0 then
        count = count .. "   /   " .. L.plural("lobby.find.hidden", hidden,
            "{count} HIDDEN BY FILTERS",
            "{count} HIDDEN BY FILTERS")
    end
    if Found.matching > #Found.games then
        count = count .. "   /   " .. L("lobby.find.showing", "SHOWING {visible} OF {total}",
            { visible = #Found.games, total = Found.matching })
    end
    setText(Find.ListCount, count)
end

local function openSlots(free)
    return L.plural("lobby.find.open", free, "{count} OPEN", "{count} OPEN")
end

local function drawRow(i, g)
    local row = Find["Game" .. i]
    setShown(row, g ~= nil)
    if not g then return end
    local state = STATES[stateOf(g)]
    local own = ownMap(g) ~= nil
    local chosen = Found.chosen and Found.chosen.id == g.id
    local name = Find["Game" .. i .. "Label"]
    setText(name, gameName(g) or "?")
    tint(name, chosen and FIND.gold or FIND.white)
    setText(Find["GameNameNote" .. i], tostring(g.host or "?") .. (g.country and ("   /   " .. g.country) or ""))

    setText(Find["GameMap" .. i], mapTitle(g))
    tint(Find["GameMap" .. i], own and FIND.white or FIND.grey)
    local mapNote = Find["GameMapNote" .. i]
    local update = own and otherRelease(g)
    setText(mapNote, update and L("lobby.find.update", "UPDATE TO {version}", { version = g.map_version or "?" })
        or (own and ""
        or L("lobby.find.map_missing", "NOT INSTALLED")))
    tint(mapNote, update and FIND.gold or FIND.red)

    -- The table's column is narrow: CTF there, the full name in the details.
    setText(Find["GameType" .. i], g.game_type == "ctf" and L.mode("ctf", "CTF", "short") or modeName(g.game_type))
    setText(Find["GameTypeNote" .. i], teamsMode(g.game_type) and L("lobby.format.teams", "TEAMS")
        or L("lobby.format.ffa", "FREE FOR ALL"))

    local players, max = g.players or 0, g.max_players or 0
    setText(Find["GamePlayers" .. i], string.format("%d / %d", players, max))
    tint(Find["GamePlayers" .. i], stateOf(g) == "full" and FIND.red or FIND.white)
    local free = math.max(0, max - players)
    setText(Find["GamePlayersNote" .. i], free > 0 and openSlots(free) or L("lobby.find.no_slots", "NO SLOTS"))

    local bars, color = pingBars(g.ping_ms)
    for b = 0, 3 do brush(Find["GamePing" .. i .. "Bar" .. b], b < bars and color or FIND.dim) end
    setText(Find["GamePing" .. i], g.ping_ms and string.format("%d ms", g.ping_ms) or "?")
    tint(Find["GamePing" .. i], g.ping_ms and FIND.white or FIND.grey)

    setText(Find["GameState" .. i], state.label)
    tint(Find["GameState" .. i], state.color)
    local stateNote = Find["GameStateNote" .. i]
    setText(stateNote, otherVersion(g) and L("lobby.find.version", "VERSION {version}", { version = g.client_version }) or "")
    tint(stateNote, FIND.gold)

    brush(Find["GameStripe" .. i], chosen and FIND.gold or state.color)
    pcall(function()
        row:SetBackgroundColor(chosen and ROW_CHOSEN_BACKGROUND or (i % 2 == 1 and ZEBRA_BACKGROUND or NORMAL_BACKGROUND))
    end)
    pcall(function() Find["GameCols" .. i]:SetRenderOpacity(own and 1.0 or 0.6) end)
end

--- The game JOIN would join, and why it can't.
local function joinable(g)
    if not g then return false, L("lobby.join", "JOIN") end
    if Found.joining then return false, L("lobby.find.joining", "JOINING...") end
    if stateOf(g) == "full" then return false, L("lobby.find.full", "GAME FULL") end
    if not ownMap(g) then return true, L("lobby.download.download_join", "DOWNLOAD AND JOIN") end
    if otherRelease(g) then return true, L("lobby.download.update_join", "UPDATE AND JOIN") end
    return true, stateOf(g) == "in_game" and L("lobby.find.join_match", "JOIN MATCH") or L("lobby.join", "JOIN")
end

local function showGame(g)
    if not alive(Find) then return end
    UI.polish.reflow(Find, "findgames")
    if not tableLayout() then
        -- The container from before the table: one block of details.
        setShown(Find.Join, g ~= nil)
        if not g then
            setText(Find.GameKicker, "")
            setText(Find.GameTitle, "")
            setText(Find.GameDetails, "")
            return
        end
        setText(Find.GameKicker, STATES[stateOf(g)].kicker)
        setText(Find.GameTitle, gameName(g) or "")
        local lines = {
            L("lobby.find.host_label", "Host:  {host}", { host = g.host or "?" }),
            L("lobby.find.map_label", "Map:  {map}", { map = mapTitle(g) }),
            L("lobby.find.type_label", "Game type:  {mode}", { mode = modeName(g.game_type) }),
            L("lobby.find.players_label", "Players:  {players} / {max}",
                { players = g.players or 0, max = g.max_players or 0 }),
        }
        if g.ping_ms then
            lines[#lines + 1] = L("lobby.find.ping_label", "Ping:  about {ping} ms", { ping = g.ping_ms })
        end
        if not ownMap(g) then
            lines[#lines + 1] = "\n" ..
                L("lobby.find.install", "You don't have this map. Install it from the MJOLNIR launcher's Maps tab.")
        end
        if otherVersion(g) then
            lines[#lines + 1] = "\n" .. L("lobby.find.versions", "The host runs MJOLNIR Lobby {version}; you run {mine}.",
                { version = g.client_version, mine = LOBBY_VERSION })
        end
        setText(Find.GameDetails, table.concat(lines, "\n"))
        return
    end

    -- JOIN is for the game the details show: the cursor leaves a row (and
    -- the details go back to the chosen game) on its way to the button.
    local ok, label = joinable(g)
    UI.setEnabled(Find.Join, ok)
    setText(Find.JoinLabel, label)
    tint(Find.JoinLabel, ok and FIND.gold or FIND.grey)
    UI.setEnabled(Find.QuickJoin, not Found.joining)

    -- With no game to show, only the title: no empty labels.
    for _, key in ipairs({ "Map", "Type", "Players", "Ping", "Region", "Version" }) do
        setShown(Find["Info" .. key], g ~= nil)
    end
    setShown(Find.Pips, g ~= nil)
    setShown(Find.InfoRule, g ~= nil)
    setShown(Find.MapImageSize, g ~= nil)
    if not g then
        setText(Find.GameKicker, "")
        setText(Find.GameTitle, Found.loading and L("lobby.find.looking", "LOOKING FOR GAMES")
            or L("lobby.find.none_selected", "NO GAME SELECTED"))
        setText(Find.GameHost, "")
        setText(Find.GameDetails, "")
        return
    end
    local state = stateOf(g)
    local look = STATES[state]
    setText(Find.GameKicker, look.kicker)
    tint(Find.GameKicker, look.color)
    setText(Find.GameTitle, gameName(g) or "")
    setText(Find.GameHost, L("lobby.find.hosted", "Hosted by {host}", { host = g.host or "?" }))

    setText(Find.InfoMapValue, mapTitle(g))
    tint(Find.InfoMapValue, ownMap(g) and FIND.white or FIND.red)
    -- The details panel has one narrow line. Keep the variant's full name
    -- when the extra team/FFA hint would extend past the edge of the panel.
    local mode = modeName(g.game_type)
    local detail = mode .. "   /   " ..
        (teamsMode(g.game_type) and L("lobby.format.teams", "TEAMS") or L("lobby.format.ffa", "FREE FOR ALL"))
    setText(Find.InfoTypeValue, (utf8.len(detail) or #detail) <= 25 and detail or mode)
    local players, max = g.players or 0, g.max_players or 0
    local free = math.max(0, max - players)
    setText(Find.InfoPlayersValue, string.format("%d / %d", players, max)
        .. "   /   " .. (free > 0 and openSlots(free) or STATES.full.label))
    for p = 0, PIPS - 1 do
        setShown(Find["Pip" .. p .. "Size"], p < max)
        brush(Find["Pip" .. p], p < players and (state == "full" and FIND.red or FIND.accent) or FIND.dim)
    end
    local _, color = pingBars(g.ping_ms)
    setText(Find.InfoPingValue, g.ping_ms and L("lobby.find.ping", "About {ping} ms (estimated)", { ping = g.ping_ms })
        or L("lobby.find.unknown", "Unknown"))
    tint(Find.InfoPingValue, g.ping_ms and color or FIND.grey)
    local region = g.country or "?"
    if g.colo then region = region .. "   /   " .. g.colo end
    setText(Find.InfoRegionValue, region)
    setText(Find.InfoVersionValue, "MJOLNIR Lobby " .. tostring(g.client_version or "?"))
    tint(Find.InfoVersionValue, otherVersion(g) and FIND.gold or FIND.white)

    -- The map's screenshot, beside the game's title.
    Live.showCover(Find, g.map_code)

    local notes = {}
    if otherRelease(g) then
        notes[#notes + 1] = L("lobby.find.map_update",
            "The host runs {map} {version}; you have {mine}. UPDATE AND JOIN installs the host's version without leaving the game, then joins.", {
            map = mapTitle(g), version = g.map_version or "?", mine = (MapLive.release(g.map_code) or {}).version or "?",
        })
    end
    if not ownMap(g) then
        local listing = MapLive.cached(g.map_code)
        local size = listing and type(listing.release) == "table" and listing.release.file_size
        notes[#notes + 1] = L("lobby.find.map_download",
            "You don't have {map}{size}. DOWNLOAD AND JOIN installs it from mjolnircore.com without leaving the game, then joins.", {
            map = mapTitle(g), size = size and (" (" .. MapLive.size(size) .. ")") or "",
        })
    end
    if otherVersion(g) then
        notes[#notes + 1] = L("lobby.find.update_hint",
            "The host runs MJOLNIR Lobby {version}; you run {mine}. Update from the launcher if the join fails.",
            { version = g.client_version, mine = LOBBY_VERSION })
    end
    if state == "in_game" and ownMap(g) then
        notes[#notes + 1] = L("lobby.find.under_way", "The match is under way: you join it straight away.")
    end
    setText(Find.GameDetails, table.concat(notes, "\n\n"))
end

--- The details show the row under the mouse, else the chosen game.
--- The game the details panel shows: the row under the mouse, else the
--- game a join code or a link led to (Found.byCode: a private game is in no
--- list), else the chosen row.
local function shownGame()
    return Found.hovered or Found.byCode or Found.chosen
end

local function emptyText()
    if Found.loading and #Found.all == 0 then return L("lobby.find.searching", "Looking for games...") end
    if Found.error and #Found.all == 0 then
        return L("lobby.find.unavailable", "Could not reach the game list.\n\n{error}", { error = Found.error })
    end
    if #Found.all == 0 then
        return L("lobby.find.empty", "No public games right now.\n\nHost one, and set it to PUBLIC GAME in the lobby.")
    end
    return L.plural("lobby.find.filtered", #Found.all,
        "No games match your filters.\n\n{count} game is hidden: change the filters above.",
        "No games match your filters.\n\n{count} games are hidden: change the filters above.")
end

local function drawFind()
    if not alive(Find) then return end
    applyView()
    local legacy = not tableLayout()
    for i = 0, GAME_ROWS - 1 do
        local g = Found.games[i + 1]
        if legacy then
            local button = Find["Game" .. i]
            setShown(button, g ~= nil)
            if g then
                setText(Find["Game" .. i .. "Label"], string.format("%s   /   %s   /   %d/%d",
                    mapTitle(g), modeName(g.game_type), g.players or 0, g.max_players or 0))
                pcall(function()
                    button:SetBackgroundColor(Found.chosen == g and SELECTED_BACKGROUND or NORMAL_BACKGROUND)
                end)
            end
        else
            drawRow(i, g)
        end
    end
    setShown(Find.Empty, #Found.games == 0)
    setText(Find.Empty, emptyText())
    if not legacy then
        drawFilters()
        drawHeadings()
    end
    drawFindStatus()
    showGame(shownGame())
end

local joinWanted -- Joining from a link, below

local function refreshFind()
    if Found.loading then return end
    Found.loading = true
    Found.lastTry = os.time()
    drawFind()
    Games.list(function(games, why)
        Found.loading = false
        if games then
            Found.all, Found.error, Found.fetchedAt = games, nil, os.time()
        else
            -- Keep showing the last list; the footer says why it is stale.
            Found.error = why
        end
        indexMaps()
        drawFind()
        if alive(Find) and not Found.focused and Found.games[1] and tableLayout() then
            Found.focused = true
            pcall(function() Find.Game0:SetFocus() end)
        end
        -- A lobby a link asked for: looked up in this list, or in the next
        -- one when this fetch failed.
        if games and Found.wanted then
            local ok, err = pcall(joinWanted)
            if not ok then log("join link: " .. tostring(err)) end
        end
    end)
end

--- While FIND GAMES is up (the main menu's poll): the footer's age, and the
--- automatic refresh.
function tickFind()
    if not alive(Find) then return end
    drawFindStatus()
    if not (Found.loading or Found.joining) and os.time() - (Found.lastTry or 0) >= AUTO_REFRESH then
        refreshFind()
    end
end

function openFindGames()
    Find = pushScreen(FIND_CLASS)
    if not Find then
        log("find games: could not push " .. FIND_CLASS)
        return
    end
    Found.table, Found.chosen, Found.hovered, Found.mapFilter = nil, nil, nil, nil
    Found.note, Found.statusShown, Found.focused, Found.byCode = nil, nil, false, nil
    loadFindPrefs()
    indexMaps()
    -- The last list at once, if there is one, while the new one loads.
    drawFind()
    refreshFind()
    -- The hub's map listings: download sizes and screenshots.
    MapLive.refresh(function()
        if alive(Find) then showGame(shownGame()) end
    end)
    pcall(function() Find.Refresh:SetFocus() end)
    -- JOIN WITH CODE (share.lua; a UI container with CodeBar).
    if Pick.share then Pick.share.findOpened() end
end

local function joinGame(g)
    if not g or Found.joining then return end
    if stateOf(g) == "full" then
        findNote(L("lobby.hub.full", "That game is full."))
        return
    end
    if not ownMap(g) or otherRelease(g) then
        -- The map first (the host's release of it), then the join (maplive.lua).
        local update = otherRelease(g)
        Live.prompt(g.map_code, {
            reason = function()
                if g.name and not (g.host and g.name == g.host .. "'s game") then
                    return L("lobby.download.join", "Needed to join {name}.", { name = gameName(g) })
                end
                if g.host then
                    return L("lobby.download.join_host", "Needed to join {host}'s game.", { host = g.host })
                end
                return L("lobby.download.join_default", "Needed to join the host's game.")
            end,
            action = function()
                return update and L("lobby.download.update_join", "UPDATE AND JOIN")
                    or L("lobby.download.download_join", "DOWNLOAD AND JOIN")
            end,
            release = g.map_release_id,
            version = g.map_version,
            update = update,
            have = update and (MapLive.release(g.map_code) or {}).version or nil,
            readyText = function() return L("lobby.joining", "Joining...") end,
            onReady = function()
                indexMaps()
                if ownMap(g) and not otherRelease(g) then
                    joinGame(g)
                else
                    findNote(L("lobby.download.unlisted", "{map} installed, but this game does not list it yet.",
                        { map = mapTitle(g) }))
                end
            end,
        })
        return
    end
    -- Joining needs the mod check's answer (outdated.lua): a join from a
    -- link right after the game started waits for it, up to two minutes.
    if Outdated.checking() then
        findNote(L("lobby.find.checking", "Checking your game folder for mods..."))
        local waited = 0
        local function again()
            waited = waited + 1
            if not alive(Find) then return end
            if Outdated.checking() and waited < 120 then
                ExecuteInGameThreadWithDelay(1000, again)
                return
            end
            joinGame(g)
        end
        ExecuteInGameThreadWithDelay(1000, again)
        return
    end
    -- A map installed since the game started has no cooked registration.
    local registered, notWhy = MapLive.register(g.map_code)
    if not registered then log("find games: " .. tostring(g.map_code) .. " not registered: " .. tostring(notWhy)) end
    Found.joining = g
    findNote(L("lobby.find.join_host", "Joining {host}...", { host = g.host or "?" }))
    showGame(shownGame())
    -- Another fireteam: the last one's teams go, and its team is not asked
    -- of this host, which may be mid-match (#516). Its lobby sends its own.
    if UI.teams then UI.teams.forget() end
    Games.join(g, function(ok, why)
        Found.joining = nil
        if not alive(Find) then return end
        findNote(ok and L("lobby.find.join_fireteam", "Joining {host}'s fireteam...", { host = g.host or "?" }) or
            L("lobby.find.failed", "Could not join: {error}", { error = tostring(why) }))
        showGame(shownGame())
    end)
end

local function joinChosen()
    joinGame(Found.byCode or Found.chosen)
end

-------------------------------------------------------------------------------
-- Joining from a link
-------------------------------------------------------------------------------
--
-- A website's mjolnir://join/<lobby> link reaches the MJOLNIR launcher, which
-- leaves the lobby's hub id here and starts the game if it is not running
-- (docs/live_map_install.md, "Joining from a link"). native\pending_join.txt,
-- key=value lines:
--
--   lobby=<the hub's lobby id: letters, digits and dashes>
--   at=<unix seconds, when the link was clicked>
--
-- The main menu's poll picks it up once the player is signed in (a main menu
-- has been up: nothing starts before "press start") and is in the frontend;
-- during a match it stays where it is until they are back. It is read once
-- and deleted, and dropped when malformed or older than JOIN_LINK_TTL. FIND
-- GAMES then opens, and when its list arrives the lobby is chosen and joined
-- as JOIN would join it: DOWNLOAD AND JOIN, a full game and another version
-- are handled as usual.

local PENDING_JOIN = MOD_DIR .. "\\native\\pending_join.txt"
local JOIN_LINK_TTL = 600   -- seconds

--- The list is in: join the lobby the link named, if it is listed.
function joinWanted()
    local wanted = Found.wanted
    Found.wanted = nil
    if os.time() - wanted.at > JOIN_LINK_TTL then return end
    if not alive(Find) then
        log("join link: FIND GAMES was closed before the game was found")
        return
    end
    for _, g in ipairs(Found.all) do
        if g.id == wanted.lobby then
            log("join link: joining the listed game " .. tostring(g.name or g.host))
            Found.chosen, Found.hovered = g, nil
            drawFind()
            joinGame(g)
            return
        end
    end
    -- Not listed: a private game, which only its link or code finds, or a
    -- link that carries a join code. The hub looks it up (share.lua).
    if Pick.share and Games.parseCode(wanted.lobby) then
        log("join link: not in the list; asking the hub for it")
        Pick.share.joinKey(wanted.lobby, L("lobby.find.gone", "That game has ended or is no longer listed."))
        return
    end
    log("join link: that game is not listed")
    findNote(L("lobby.find.gone", "That game has ended or is no longer listed."))
end

--- From the main menu's poll, while signed in and in the frontend.
--- `hookEvents` is hookScreenEvents (defined below this block): FIND GAMES
--- opened with no lobby behind it still needs its buttons' hook.
function pickUpJoin(hookEvents)
    local raw = readFile(PENDING_JOIN)
    if not raw then return end
    os.remove(PENDING_JOIN)
    if UI.split.active() then
        log("join link: " .. UI.split.onlineBlock())
        setText(Lobby and Lobby.Status, UI.split.onlineBlock())
        return
    end
    local fields = {}
    for k, v in raw:gmatch("([%w_]+)=([^\r\n]*)") do fields[k] = v end
    local lobby, at = fields.lobby, tonumber(fields.at)
    if not (lobby and #lobby <= 64 and lobby:match("^[%w%-]+$") and at) then
        log("join link: ignored a malformed pending_join.txt")
        return
    end
    local age = os.time() - at
    if age > JOIN_LINK_TTL then
        log(string.format("join link: a link %d s old; dropped", age))
        return
    end
    if not hasFindGames() then
        log("join link: the installed UI container has no FIND GAMES")
        return
    end
    log("join link: looking for the game a link named")
    pcall(hookEvents)
    Found.wanted = { lobby = lobby, at = at }
    if alive(Find) then
        -- Up already: the list being fetched, or a new one, answers it.
        refreshFind()
    else
        openFindGames()
        if not Find then Found.wanted = nil end   -- the screen did not push
    end
end

--- QUICK JOIN: of the games the filters show, one that can be joined (its
--- map installed, a free slot), preferring the same MJOLNIR Lobby version,
--- a better connection, then more players.
local function quickJoin()
    local best, bestRank
    for _, g in ipairs(Found.all) do
        if (not tableLayout() or passes(g)) and ownMap(g) and not otherRelease(g) and stateOf(g) ~= "full" then
            local bars = pingBars(g.ping_ms)
            local rank = { otherVersion(g) and 0 or 1, bars, g.players or 0, -(g.ping_ms or 999) }
            local better = best == nil
            for k = 1, #rank do
                if better then break end
                if rank[k] ~= bestRank[k] then
                    better = rank[k] > bestRank[k]
                    break
                end
            end
            if better then best, bestRank = g, rank end
        end
    end
    if not best then
        findNote(filtering() and
            L("lobby.find.quick_filter", "No open game with a map you have matches your filters.") or
            L("lobby.find.quick_empty", "No open game with a map you have."))
        return
    end
    Found.chosen, Found.hovered = best, nil
    drawFind()
    joinGame(best)
end

local function sortBy(key)
    if not SORTS[key] then return end
    if Prefs.sort == key then
        Prefs.desc = not Prefs.desc
    else
        Prefs.sort, Prefs.desc = key, SORTS[key].descFirst == true
    end
    saveFindPrefs()
    drawFind()
end

local FILTERS = {
    type = function() Prefs.type = cycle(typeChoices(), Prefs.type) end,
    map = function() Found.mapFilter = cycle((mapChoices()), Found.mapFilter) end,
    full = function() Prefs.full = not Prefs.full end,
    match = function() Prefs.match = not Prefs.match end,
    have = function() Prefs.have = not Prefs.have end,
}

local FIND_EVENTS = {
    join = joinChosen,
    quickjoin = quickJoin,
    refresh = refreshFind,
    -- JOIN WITH CODE (share.lua).
    code_join = function() if Pick.share then Pick.share.joinTyped() end end,
    code_commit = function() if Pick.share then Pick.share.committed() end end,
    code_show = function() if Pick.share then Pick.share.toggleTyped() end end,
    back = function() pcall(function() Find:DeactivateWidget() end) end,
}

--- One event from FIND GAMES: "game:3", "hover:3", "sort:ping",
--- "filter:full", "join" ...
function onFindEvent(event)
    local verb, arg = event:match("^(%a+):(%w+)$")
    if verb == "sort" then return sortBy(arg) end
    if verb == "filter" then
        local apply = FILTERS[arg]
        if apply then
            apply()
            saveFindPrefs()
            drawFind()
        end
        return
    end
    if verb then
        local g = Found.games[(tonumber(arg) or -1) + 1]
        if verb == "game" and g then
            -- A row picked: no longer the game a code led to.
            Found.chosen, Found.byCode = g, nil
            drawFind()
        elseif verb == "hover" and g then
            Found.hovered = g
            showGame(g)
        elseif verb == "unhover" then
            if g and Found.hovered and Found.hovered.id == g.id then Found.hovered = nil end
            showGame(shownGame())
        end
        return
    end
    local handler = FIND_EVENTS[event]
    if handler then handler() end
end

-- For share.lua, which is made outside this block: the screen's footer line,
-- its details panel and its own join.
Pick.find = { note = findNote, show = showGame, join = joinGame }
function Pick.find.localize()
    localizeFind()
    UI.localizeScreen(Find, "findgames")
    Found.statusShown = nil
    if alive(Find) then
        drawFind()
    end
end

end

local LOBBY_EVENTS = {
    invite = function()
        if Net.isHost() and UI.split.options.enabled and (UI.split.active() or #rosterPlayers() == 1) then
            UI.splitMenu.open(true)
        elseif not UI.split.active() then
            openFriends()
        end
    end,
    -- The browser (or the Discord app, which takes the link) opens beside
    -- the game; the footer gives the link for a PC that has neither.
    discord = function()
        local url = { url = Pick.DISCORD:gsub("^https://", "") }
        setText(Lobby.Status, Pick.launch(Pick.DISCORD) and
            L("lobby.discord.open", "OPENING MJOLNIR'S DISCORD   /   {url}", url) or
            L("lobby.discord.join", "JOIN MJOLNIR'S DISCORD AT   {url}", url))
    end,
    start = function()
        -- A fireteam client's START is DOWNLOAD MAP when it lacks the host's.
        if not Net.isHost() and Game.map and (Game.map.missing or Game.map.update) then
            local release = Live.hostRelease[Game.map.code] or {}
            Live.offerHostMap(Game.map.code, true, nil, release.id, release.version)
            return
        end
        if not (Game.map and Game.mode and Net.isHost()) then return end
        -- Someone still getting the map, or without it: a guest without the
        -- map holds the whole fireteam's start (two PCs, 2026-10-09). Say
        -- so first; a second START within ten seconds removes them from the
        -- fireteam, then starts.
        local waiting = Live.waitingOn(Game.map.code)
        local lacking = Live.lacking(Game.map.code)
        if (waiting > 0 or #lacking > 0) and os.time() - (Live.confirmAt or 0) > 10 then
            Live.confirmAt = os.time()
            local args = { map = titleOf(Game.map), players = L.upper(table.concat(lacking, ", ")) }
            local who = waiting > 0 and
                L.plural("lobby.start.downloading", waiting,
                    "{count} PLAYER IS STILL DOWNLOADING {map}",
                    "{count} PLAYERS ARE STILL DOWNLOADING {map}", args)

                    or L.plural("lobby.start.missing", #lacking,
                        "{players} DOESN'T HAVE {map}",
                        "{players} DON'T HAVE {map}", args)
            setText(Lobby.Status, who .. "   /   " .. L("lobby.start.without", "START GAME AGAIN TO START WITHOUT THEM"))
            return
        end
        Live.confirmAt = nil
        Live.quitAt = nil   -- a new match: an earlier leave is not its end
        local removed = Live.removeLacking(Game.map.code)
        setText(Lobby.Status, L("lobby.start.launch", "Starting {map} - {mode}...",
            { map = titleOf(Game.map), mode = Game.mode.name }))
        local map, mode = Game.map, Game.mode
        -- A moment for the removed to leave before the countdown takes them.
        ExecuteInGameThreadWithDelay(removed > 0 and 3000 or 0, function()
            local ok, err = startGame(map, mode)
            if not ok and alive(Lobby) then
                setText(Lobby.Status, L("lobby.start.error", "Could not start: {error}", { error = tostring(err) }))
            end
        end)
    end,
    changemap = function()
        if Net.isHost() then openMapSelect() end
    end,
    gametype = function()
        Pick.gameType.open()
    end,
    theater = function()
        if not UI.split.active() and Pick.theater.open then Pick.theater.open() end
    end,
    listing = function()
        if not Net.isHost() or UI.split.active() then return end
        Games.setPublic(not Games.isPublic())
        drawLobby()
    end,
    -- The share row under it (share.lua): copy the link, show or hide a
    -- private game's join code.
    share_copy = function() if Pick.share then Pick.share.copy() end end,
    share_show = function() if Pick.share then Pick.share.toggleShow() end end,
    -- MAX PLAYERS: - and + step it; the row's middle steps up, and wraps
    -- from the most to the fewest.
    maxdown = function()
        if not Net.isHost() or UI.split.active() then return end
        setMaxPlayers(Game.maxPlayers - 1, #rosterPlayers())
        drawLobby()
    end,
    maxup = function()
        if not Net.isHost() or UI.split.active() then return end
        setMaxPlayers(Game.maxPlayers + 1, #rosterPlayers())
        drawLobby()
    end,
    maxplayers = function()
        if not Net.isHost() or UI.split.active() then return end
        local present = #rosterPlayers()
        setMaxPlayers(Game.maxPlayers >= FIRETEAM_SIZE and minPlayers(present) or Game.maxPlayers + 1, present)
        drawLobby()
    end,
    findgames = function()
        if not UI.split.active() and hasFindGames() then openFindGames() end
    end,
    gamesettings = function() openSettings() end,
    back = function()
        -- A fireteam client's BACK: the game's own menus until the next vote.
        if not Net.isHost() then clientLobby.dismissed = true end
        pcall(function() Lobby:DeactivateWidget() end)
    end,
}

local SELECT_EVENTS = {
    select = function()
        if Pick.map and Pick.map.missing then
            -- Download it first, then come back to it here, installed.
            local code, modeId, title = Pick.map.code, Pick.mode and Pick.mode.id, titleOf(Pick.map)
            Live.prompt(code, {
                reason = function() return L("lobby.download.host", "To host {map}.", { map = title }) end,
                onReady = function()
                    Pick.installed = installedMaps()
                    for _, map in ipairs(Pick.installed) do
                        if map.code == code then
                            Pick.map, Pick.mode = map, nil
                            for _, m in ipairs(modesFor(map)) do
                                if m.id == modeId then Pick.mode = m end
                            end
                            Pick.mode = Pick.mode or MODES.first(modesFor(map), map.code)
                        end
                    end
                    drawSelect()
                end,
            })
            return
        end
        if Pick.map and Pick.mode then
            Game.map, Game.mode = Pick.map, Pick.mode
            saveGame()
            Games.changed()
        end
        pcall(function() Select:DeactivateWidget() end)
        drawLobby()
    end,
    back = function() pcall(function() Select:DeactivateWidget() end) end,
    ["filter:game"] = function()
        Pick.filters.game = Pick.cycle(Pick.GAMES, Pick.filters.game)
        drawSelect()
    end,
    ["filter:source"] = function()
        Pick.filters.source = Pick.cycle(Pick.SOURCES, Pick.filters.source)
        drawSelect()
    end,
    ["filter:installed"] = function()
        Pick.filters.installedOnly = not Pick.filters.installedOnly
        drawSelect()
    end,
}

-- The search box: each change narrows the list and picks its best match,
-- so SELECT (and ENTER) takes the map the details show.
SELECT_EVENTS.search = function()
    local ok, text = pcall(function() return Select.SearchBox:GetText():ToString() end)
    local query = ok and L.lower(tostring(text or "")):gsub("^[ \t-\r]+", ""):gsub("[ \t-\r]+$", "") or ""
    if query == Pick.query then return end
    Pick.query = query
    local best = query ~= "" and Pick.list()[1]
    if best then pickMap(best) else drawSelect() end
    pcall(function() Select.MapList:ScrollToStart() end)
end
-- Committed: ENTER, or the focus leaving the box. Only ENTER leaves the
-- box focused (it keeps its focus on commit), and selects.
SELECT_EVENTS.searched = function()
    local ok, focused = pcall(function()
        return Select.SearchBox:HasKeyboardFocus() or Select.SearchBox:HasFocusedDescendants()
    end)
    if ok and focused and Pick.map and Pick.mode then SELECT_EVENTS.select() end
end
SELECT_EVENTS.search_clear = function()
    if UI.valid(Select.SearchBox) then
        pcall(function()
            Select.SearchBox:SetText(FText(""))
            Select.SearchBox:SetKeyboardFocus()
        end)
    end
    Pick.query = ""
    drawSelect()
end

-------------------------------------------------------------------------------
-- GAME SETTINGS
-------------------------------------------------------------------------------
-- The host's game settings (settings.lua), one page at a time: CE's EDIT
-- GAMETYPES pages as rows of `label  < value >`, the highlighted row's help
-- on the right. Every change is saved at once and reaches the fireteam with
-- the next lobby message.

local SELECTED_PAGE = { R = 3.2, G = 4.2, B = 4.8, A = 1 }
local NORMAL_PAGE = { R = 1, G = 1, B = 1, A = 1 }

local function settingsOptions()
    return Settings.page(Tweak.page, Game.mode and Game.mode.id)
end

local function drawSettings()
    local s = Tweak.screen
    if not alive(s) then return end
    UI.polish.reflow(s, "settings")
    local gameType = Game.mode and Game.mode.name or ""
    setText(s.ModeLine, gameType ~= "" and L("lobby.settings.next", "{mode}   /   THESE RULES APPLY TO THE NEXT GAME",
        { mode = gameType }) or "")
    for i = 0, SETTINGS_PAGES - 1 do
        local name = Settings.PAGES[i + 1]
        setShown(s["Page" .. i], name ~= nil)
        if name then
            local active = i + 1 == Tweak.page
            setText(s["Page" .. i .. "Label"], name)
            pcall(function() s["Page" .. i]:SetBackgroundColor(active and SELECTED_PAGE or NORMAL_PAGE) end)
            pcall(function()
                s["Page" .. i .. "Label"]:SetColorAndOpacity({
                    SpecifiedColor = active and Pick.GOLD or WHITE, ColorUseRule = 0 })
            end)
            pcall(function() s["Page" .. i .. "Mark"]:SetVisibility(active and 3 or 2) end)
        end
    end
    local options = settingsOptions()
    for i = 0, SETTINGS_ROWS - 1 do
        local opt = options[i + 1]
        setShown(s["Row" .. i], opt ~= nil)
        if opt then
            setText(s["Row" .. i .. "Label"], opt.label)
            setText(s["Row" .. i .. "Value"], Settings.text(opt))
            pcall(function()
                s["Row" .. i .. "Value"]:SetColorAndOpacity({
                    SpecifiedColor = Settings.value(opt) ~= opt.default and ACCENT or WHITE, ColorUseRule = 0 })
            end)
        end
    end
    local focus = options[Tweak.row] or options[1]
    setText(s.HelpTitle, focus and focus.label or "")
    setText(s.HelpValue, focus and Settings.text(focus) or "")
    setText(s.HelpText, focus and focus.help or "")
    local changed = #Settings.changes(Game.mode and Game.mode.id)
    setText(s.Status, changed == 0 and L("lobby.settings.standard", "STANDARD RULES")

            or L.plural("lobby.settings.changed", changed,
                "{count} SETTING CHANGED   /   RESET PUTS THEM BACK",
                "{count} SETTINGS CHANGED   /   RESET PUTS THEM BACK"))
end

local function saveSettings()
    local f = io.open(GAME_SETTINGS_FILE, "w")
    if f then
        f:write(Settings.save())
        f:close()
    end
    drawSettings()
    if alive(Lobby) then drawLobby() end
end

function openSettings()
    if not (Net.isHost() and hasGameSettings()) then return end
    local screen = pushScreen(SETTINGS_CLASS)
    if not screen then
        log("game settings: could not push " .. SETTINGS_CLASS)
        return
    end
    Tweak.screen, Tweak.page, Tweak.row = screen, 1, 1
    drawSettings()
    pcall(function() screen.Row0Pick:SetFocus() end)
end

local function onSettingsEvent(event)
    local verb, index = event:match("^(%a+):(%d+)$")
    local i = index and tonumber(index) + 1
    local opt = i and settingsOptions()[i]
    if verb == "page" and Settings.PAGES[i] then
        Tweak.page, Tweak.row = i, 1
        drawSettings()
    elseif verb == "hover" and opt then
        Tweak.row = i
        drawSettings()
    elseif (verb == "row" or verb == "next" or verb == "prev") and opt then
        Tweak.row = i
        Settings.step(opt, verb == "prev" and -1 or 1)
        saveSettings()
    elseif event == "reset" then
        Settings.reset()
        saveSettings()
    elseif event == "back" then
        pcall(function() Tweak.screen:DeactivateWidget() end)
        Tweak.screen = nil
        if alive(Lobby) then drawLobby() end
    end
end

Pick.theater.launchMap = function(code)
    if UI.split.active() then return false, L("lobby.theater.split", "Remove Player 2 before starting Theater.") end
    if not UI.startupReady() then
        return false, L("lobby.theater.login", "finish title-screen sign-in before starting Theater")
    end
    local up = string.upper(tostring(code or ""))
    local pc = UI.playerController()
    local helpers = StaticFindObject(HELPERS)
    local table_ = StaticFindObject(SCENARIOS)
    if not (UI.valid(pc) and UI.valid(helpers) and UI.valid(table_)) then
        return false, L("lobby.theater.wait", "frontend is not ready")
    end
    local known = MapLive.worlds({ up }, true)
    if known and known[up] == false then
        return false, L("lobby.theater.missing", "{map} is not installed on this PC", { map = up })
    end
    local registered, why = MapLive.register(up)
    if not registered then
        return false, L("lobby.start.map_register", "{map} is not registered: {error}", { map = up, error = MapLive.errorText(why) })
    end
    local launchOk, launch = UI.prepareCampaignLaunch(pc, helpers, table_, up, 0)
    if not launchOk then return false, launch end
    Games.hosting(false)
    UI.beginCampaignCountdown(launch)
    log(string.format("theater launching %s (solo countdown)", up))
    Games.changed()
    return true
end

Pick.theater.ensure = function()
    if Pick.theater.browser then return Pick.theater.browser end
    local okM, mod = pcall(dofile, MOD_DIR .. "\\Scripts\\theater_browser.lua")
    if not okM or type(mod) ~= "table" then
        log("theater browser load failed: " .. tostring(mod))
        return nil
    end
    Pick.theater.browser = mod.create({
        ui = UI,
        theaterNativeDir = MODS_DIR .. "\\MJOLNIRTheater\\native",
        loaderDir = LOADER_DIR,
        log = log,
        pushScreen = pushScreen,
        showCover = Live.showCover,
        launchUrl = Pick.launch,
        mapTitle = function(code) return Live.title(code) end,
        hasMap = function(code)
            local up = string.upper(tostring(code or ""))
            local known = MapLive.worlds({ up }, true)
            if known and known[up] == false then return false end
            return MapLive.register(up) == true
        end,
        openDownload = function(code, reason)
            if not Live or not Live.prompt then return false end
            Live.prompt(code, {
                reason = reason,
                action = function() return L("lobby.download.map", "DOWNLOAD MAP") end,
                readyText = function() return L("lobby.download.theater", "READY FOR THEATER") end,
                onReady = function()
                    if Pick.theater.open then Pick.theater.open() end
                end,
            })
            return true
        end,
        launchTheaterMap = Pick.theater.launchMap,
    })
    return Pick.theater.browser
end

--- One event from a screen: "start", "map:3", "hover:3", "mode:1" ...
local function onScreenEvent(isLobby, event, source)
    local tb = Pick.theater.browser
    local activeScreen = (isLobby == true and Lobby) or (isLobby == false and Select)
        or (isLobby == "find" and Find) or (isLobby == "settings" and Tweak.screen)
        or (isLobby == "gametype" and source) or (isLobby == "theater" and tb and tb.screen) or nil
    local screenKind = (isLobby == true and "lobby") or (isLobby == false and "mapselect")
        or (isLobby == "find" and "findgames") or (isLobby == "settings" and "settings")
        or (isLobby == "gametype" and "gametype") or (isLobby == "theater" and "theater") or nil
    if UI.polish.onEvent(activeScreen, event, screenKind) then return end
    if event == "logo" then
        local screens = { [true] = { Lobby, "lobby" }, [false] = { Select, "map-select" },
            find = { Find, "find-games" }, settings = { Tweak.screen, "game-settings" },
            gametype = { source, "game-type" }, theater = { tb and tb.screen, "theater" } }
        local s = screens[isLobby]
        if s then Pick.openSite(s[1], s[2]) end
        return
    end
    if isLobby == "theater" then
        local ctrl = Pick.theater.ensure()
        if ctrl then ctrl.handleEvent(event, source) end
        return
    end
    if isLobby == "gametype" then return Pick.gameType.onEvent(event, source) end
    if isLobby == "find" then return onFindEvent(event) end
    if isLobby == "settings" then return onSettingsEvent(event) end
    if isLobby == true and Pick.playerCard and Pick.playerCard.onEvent and Pick.playerCard.onEvent(event) then
        return
    end
    local verb, index = event:match("^(%a+):(%d+)$")
    if verb then
        local i = tonumber(index) + 1
        if verb == "map" then
            local map = (Pick.shown or installedMaps())[i]
            -- A second click on the same map within half a second selects it.
            local again = map and Pick.map and Pick.map.code == map.code and Pick.clickAt
                and os.clock() - Pick.clickAt < 0.5
            Pick.clickAt = os.clock()
            pickMap(map)
            if again then SELECT_EVENTS.select() end
        elseif verb == "hover" then
            showDetails((Pick.shown or installedMaps())[i])
        elseif verb == "unhover" then
            -- Leaving a row: the chosen map's details again.
            showDetails(Pick.map)
        elseif verb == "mode" and Pick.map then
            local tile = Pick.tiles(Pick.map)[i]
            if tile then
                Pick.mode = (Pick.has(Select, "Variant0") and MODES.open or MODES.step)(tile, Pick.mode)
                showDetails(Pick.map)
            end
        elseif verb == "modehover" and Pick.map then
            local tile = Pick.tiles(Pick.map)[i]
            Pick.caption(tile and MODES.shown(tile, Pick.mode))
        elseif (verb == "variant" or verb == "vhover") and Pick.map and Pick.mode then
            -- The index is into the chosen family, not the tiles.
            local tile = MODES.tileOf(Pick.tiles(Pick.map), Pick.mode.id)
            local mode = tile and #tile.variants > 1 and tile.variants[i] or nil
            if mode and verb == "variant" then
                Pick.mode = MODES.pick(tile, mode)
                showDetails(Pick.map)
            elseif mode then
                Pick.caption(mode)
            end
        elseif (verb == "modeunhover" or verb == "vunhover") and Pick.map then
            Pick.caption(Pick.mode)
        end
        return
    end
    local handler = (isLobby and LOBBY_EVENTS or SELECT_EVENTS)[event]
    if handler then handler() end
end

--- Hook each of our screens' MJ_Event, once per class; true when all are in.
--- A class whose hook failed is tried again on the next call (adoptLobby,
--- the main menu's poll). Without its hook a screen still shows, since the
--- main menu pushes the lobby natively, but every button on it does nothing
--- (playtest, 2026-10-03).
local function hookScreenEvents()
    local specs = { { LOBBY_CLASS, true }, { SELECT_CLASS, false } }
    if hasFindGames() then specs[#specs + 1] = { FIND_CLASS, "find" } end
    if hasGameSettings() then specs[#specs + 1] = { SETTINGS_CLASS, "settings" } end
    if Pick.gameType.available() then specs[#specs + 1] = { Pick.gameType.class, "gametype" } end
    if Pick.theater.availableFn() then specs[#specs + 1] = { Pick.theater.class, "theater" } end
    local all = true
    for _, spec in ipairs(specs) do
        if not screenEvents.hooked[spec[1]] then
            local ok, hookErr = pcall(RegisterHook, spec[1] .. ":MJ_Event", function(self, name)
                local okE, event = pcall(function() return name:get():ToString() end)
                if not okE then return end
                -- The main menu pushes the lobby itself: the screen that
                -- sent the event is the lobby on screen.
                if spec[2] == true then
                    local okS, screen = pcall(function() return self:get() end)
                    if okS and UI.valid(screen) then Lobby = screen end
                end
                local source
                pcall(function() source = self:get() end)
                if UI.navigation and not UI.navigation.event(source, event) then return end
                -- Off the click: pushing and popping screens inside the
                -- button's own handler is not safe.
                ExecuteInGameThread(function()
                    local okH, err = pcall(onScreenEvent, spec[2], event, source)
                    if not okH then log("screen event " .. event .. ": " .. tostring(err)) end
                end)
            end)
            -- Logged once per class, not on every retry.
            if not ok and screenEvents.hooked[spec[1]] == nil then
                log("cannot hook " .. spec[1] .. ":MJ_Event: " .. tostring(hookErr))
            end
            screenEvents.hooked[spec[1]] = ok
            all = all and ok
        end
    end
    return all
end

--- Our screens' classes loaded and their events hooked.
local function ourScreens()
    return loadClass(LOBBY_CLASS) ~= nil and loadClass(SELECT_CLASS) ~= nil and hookScreenEvents()
end

--- Fill a lobby that is on the stack: one openLobby pushed, or the one the
--- main menu's own MULTIPLAYER button pushed.
local function adoptLobby(screen)
    if not UI.valid(screen) then return end
    Lobby = screen
    hookScreenEvents()
    setText(Lobby.Watermark, BuildLine.text(MODS_DIR))
    setShown(Lobby.LogoButton, true)
    UI.polish.adopt(Lobby, LOBBY_CLASS)
    Pick.playerCard.close()
    -- A join code shown the last time the lobby was up is hidden again.
    if Pick.share then Pick.share.lobbyOpened() end
    -- The cooked footer warns, in gold, that the mods are not running; the
    -- status lines below replace it, in the footer's usual grey.
    if UI.valid(Lobby.Status) then
        pcall(function()
            Lobby.Status:SetColorAndOpacity({ SpecifiedColor = { R = 0.46, G = 0.61, B = 0.70, A = 1 }, ColorUseRule = 0 })
        end)
    end
    local host = Net.isHost()
    listingStatus = nil
    if host then
        if not (Game.map and Game.mode) then Game.map, Game.mode = defaultGame() end
        -- Public unless the host chose otherwise this launch (games.lua).
        if UI.split.active() then
            setText(Lobby.Status, UI.splitMenu.status())
        else
            Games.defaultPublic()
            setText(Lobby.Status, Pick.defaultHint(true))
        end
    else
        -- A fireteam client: the host's map and game type arrive as
        -- "lobby" messages (After a match, below).
        setText(Lobby.Status, Pick.defaultHint(false))
    end
    drawLobby()
    pcall(function() (host and Lobby.Start or Lobby.Invite):SetFocus() end)
end

--- MULTIPLAYER from script (the console command, the injected fallback
--- button): our lobby, or the campaign-menu screens without the UI container.
local function openLobby()
    if UI.shadersCompiling() then
        log("MULTIPLAYER is locked while shaders are compiling")
        return
    end
    if not ourScreens() then
        log("MJOLNIR UI not installed (pakchunk984-MJOLNIRUI): the campaign-menu screens instead")
        rootScreen()
        return
    end
    local screen = pushScreen(LOBBY_CLASS)
    if not screen then
        log("lobby: could not push " .. LOBBY_CLASS)
        rootScreen()
        return
    end
    adoptLobby(screen)
end

Pick.theater.open = function()
    hookScreenEvents()
    local ctrl = Pick.theater.ensure()
    if not ctrl or not ctrl.open() then
        log("theater: could not push " .. Pick.theater.class)
        return false
    end
    return true
end

--- The main menu's own MULTIPLAYER button (pakchunk985-MJOLNIRMENU) pushes
--- the lobby without us: fill each new lobby as it is built. The widget is
--- constructed before its tree is, so the fill waits a moment.
---
--- Runs first at startup and again from the main menu's poll until it is
--- registered: a lobby nobody adopts shows, but its buttons do nothing. A
--- watch that comes late adopts a lobby that is already up.
local function watchNewLobbies()
    if screenEvents.watching then return true end
    if screenEvents.noUI then return false end
    if not loadClass(LOBBY_CLASS) then
        screenEvents.noUI = true
        return false
    end
    ourScreens()
    local ok, err = pcall(function()
        NotifyOnNewObject(LOBBY_CLASS, function(screen)
            local okN, name = pcall(function() return screen:GetFName():ToString() end)
            if not okN or name:find("^Default__") then return end
            ExecuteInGameThreadWithDelay(100, function() adoptLobby(screen) end)
        end)
    end)
    if not ok then
        if screenEvents.watching == false then log("cannot watch for new lobbies: " .. tostring(err)) end
        screenEvents.watching = nil
        return false
    end
    if screenEvents.watching == nil then
        local up = UI.liveWidget("WBP_MJOLNIRLobby_C", alive)
        if up then adoptLobby(up) end
    end
    screenEvents.watching = true
    return true
end

--- Keep the lobby's player list current while it is up.
local function refreshLobby()
    Live.refreshEstimate()
    if alive(Lobby) then drawLobby() end
end

-------------------------------------------------------------------------------
-- The main-menu entry
-------------------------------------------------------------------------------
--
-- MULTIPLAYER is the main menu's own button when the runtime pack's
-- pakchunk985-MJOLNIRMENU is installed: `mjolnir ue menu-button` adds it to
-- WBP_MainMenu after the (hidden) Remix button, with the menu's styling, and
-- its click pushes WBP_MJOLNIRLobby itself (docs/multiplayer_menu.md).
-- Nothing here has to run for it to appear; watchNewLobbies fills the lobby.
--
-- Without that container the menu has no such button, and the old route
-- takes over: a button of the main menu's kind made from Lua and put in
-- Remix's slot, its click bound through the native half (Scripts/ui.lua).

local MAIN_MENU = "/Game/UI/Frontend/MainMenu/Widgets/WBP_MainMenu.WBP_MainMenu_C"
-- signedIn: a main menu has been up this session (watchMainMenu).
local entry = { menu = nil, button = nil, signedIn = false }
local nativeSeen = nil

--- The main menu on screen. FindFirstOf could hand back the previous
--- frontend's menu, whose Slate widgets are gone (UI.liveWidget).
local function liveMainMenu()
    return UI.liveWidget("WBP_MainMenu_C", function(w) return w:IsVisible() end)
end

--- The menu's own MULTIPLAYER button (pakchunk985-MJOLNIRMENU).
local function nativeEntry(menu)
    local ok, button = pcall(function() return menu.MultiplayerButton end)
    return ok and UI.valid(button)
end

--- The fallback: MULTIPLAYER in the slot of the hidden Remix button.
local function injectMainMenu()
    local menu = liveMainMenu()
    if not UI.valid(menu) or nativeEntry(menu) then return end
    if entry.menu == UI.addressOf(menu) and entry.button and UI.valid(entry.button.widget) then
        UI.label(entry.button, L("lobby.multiplayer", "MULTIPLAYER"))
        return
    end
    local container = menu.MainButtonContainer
    local index
    local remix = UI.addressOf(menu.RemixButton)
    local count = 0
    pcall(function() count = container:GetChildrenCount() end)
    for i = 0, count - 1 do
        local ok, child = pcall(function() return container:GetChildAt(i) end)
        if ok and UI.addressOf(child) == remix then index = i end
    end
    local button, err = UI.button(menu, L("lobby.multiplayer", "MULTIPLAYER"), openLobby)
    if not button then
        log("main menu entry: " .. tostring(err))
        return
    end
    if index then
        container:ReplaceButtonContainerChildAt(index, button.widget)
    else
        container:AddChildToButtonContainer(button.widget)
    end
    entry.menu, entry.button = UI.addressOf(menu), button
    ExecuteInGameThreadWithDelay(60, function()
        UI.label(button, L("lobby.multiplayer", "MULTIPLAYER"))
        pcall(function() button.widget:SetVisibility(0) end)
        UI.syncMainMenuShaderLock(menu)
    end)
    UI.syncMainMenuShaderLock(menu)
    log("MULTIPLAYER added to the main menu (injected: pakchunk985-MJOLNIRMENU is not installed)")
end

-- Main menu and split-screen shortcuts yield to screens that leave
-- the underlying menu visible, such as a sign-in or exit prompt.
function UI.menuReady(menu)
    if not alive(menu) or not menu:IsVisible() then return false end
    local layout = menu:GetOuter():GetOuter()
    if not UI.valid(layout) then return false end
    local popups = layout.PopupsStack
    if UI.valid(popups) and UI.valid(popups:GetActiveWidget()) then return false end
    return UI.addressOf(layout.ContentStack:GetActiveWidget()) == UI.addressOf(menu)
end

UI.STYLE_DEFAULT_BTN = "/Game/UI/Shared/Styles/Buttons/BP_MetUI_Default_ButtonStyle.BP_MetUI_Default_ButtonStyle_C"
UI.STYLE_DISABLED_BTN =
    "/Game/UI/Shared/Styles/Buttons/BP_MetUI_Disabled_ButtonStyle.BP_MetUI_Disabled_ButtonStyle_C"

function UI.applyShaderLockStyle(widget, wantStyle)
    if not (UI.valid(widget) and UI.valid(wantStyle)) then return end
    local wantAddr = UI.addressOf(wantStyle)
    if wantAddr then
        local okSame, same = pcall(function() return UI.addressOf(widget.Style) == wantAddr end)
        if okSame and same then return end
    end
    pcall(function() widget:SetStyle(wantStyle) end)
end

--- Keep MJOLNIR's main-menu buttons visually greyed out while CU5's shipped
--- UpdateButtonsEnabled disables Campaign/Co-op/Firefight/Theater during shader
--- precompilation (`BP_MetUI_Disabled_ButtonStyle_C`), then restore default.
function UI.syncMainMenuShaderLock(menu)
    menu = menu or liveMainMenu()
    if not UI.valid(menu) then return end
    local compiling = UI.shadersCompiling()
    local ok, err = pcall(UI.corner.sync, menu, compiling)
    if not ok then log("corner menu: " .. tostring(err)) end
    local wantStyle = StaticFindObject(compiling and UI.STYLE_DISABLED_BTN or UI.STYLE_DEFAULT_BTN)
    if not UI.valid(wantStyle) then
        local okFallback, fallback = pcall(function()
            local sb = menu.SurvivalButton
            if UI.valid(sb) and UI.valid(sb.Style) then return sb.Style end
            local cb = menu.CampaignMenuButton
            return UI.valid(cb) and cb.Style or nil
        end)
        if okFallback then wantStyle = fallback end
    end
    if not UI.valid(wantStyle) then return end
    if entry.button and UI.valid(entry.button.widget) then
        UI.applyShaderLockStyle(entry.button.widget, wantStyle)
    end
    pcall(function() UI.applyShaderLockStyle(menu.MultiplayerButton, wantStyle) end)
end

-------------------------------------------------------------------------------
-- After a match: the post-game screen and the vote
-------------------------------------------------------------------------------
--
-- At a match's end MJOLNIRHud writes the final standings (its
-- last_match.txt) and the host travels back to the frontend seamlessly, so
-- the fireteam arrives still connected (docs/multiplayer_postgame.md). The
-- host then opens WBP_MJOLNIRPostGame and starts a vote on the next game:
-- the same game again and up to three others. Every member votes on its own
-- copy of the screen, through Scripts/net.lua:
--
--   host -> clients  vote|<id>|<seconds left>|<options>|<counts>|<chosen>,
--                    the whole vote, each second; cancel|<id>;
--                    lobby|<code>|<mode>, the lobby's map and game type
--   client -> host   ballot|<id>|<option>
--
-- When the time runs out, or the host presses START NOW, the host starts the
-- leading game exactly as START GAME would, and the fireteam follows it into
-- the map. LOBBY (or Back) ends the vote and opens the lobby to pick by hand.
-- Each machine shows its own standings: every one counted the same
-- incidents.

local POSTGAME_CLASS = UI_ROOT .. "WBP_MJOLNIRPostGame.WBP_MJOLNIRPostGame_C"
local RESULTS = (MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR) .. "\\MJOLNIRHud\\last_match.txt"
local VOTE_OPTIONS = 4
local RESULT_ROWS = 18
local VOTE_SECONDS = 20
local RESULTS_FRESH = 180   -- seconds; older standings are a previous session's
local GOLD = { R = 1.0, G = 0.80, B = 0.35, A = 1 }
local TEAM_TINT = {
    Red = { R = 1, G = 0.32, B = 0.28, A = 1 },
    Blue = { R = 0.3, G = 0.65, B = 1, A = 1 },
    Unassigned = { R = 0.5, G = 0.66, B = 0.74, A = 1 },
}

--- { screen, results, vote = { id, options, ballots, counts, mine, chosen,
--- left, endsAt, host, holds, held, heldFor }, dismissed = vote id,
--- rowPlayers = { [row] = player }, report = { player, reason, sending },
--- reported = { [account id] = true } }, or nil.
local Post = nil
local seenResults = nil
local postHooked = false
local nextVoteBroadcast = 0

local function inFrontend()
    local ok, name = pcall(function() return UI.playerController():GetWorld():GetFName():ToString() end)
    return ok and name == "Frontend"
end

local function localName()
    local ok, name = pcall(function() return UI.playerController().PlayerState:GetPlayerName():ToString() end)
    return ok and name or nil
end

local function mapByCode(code)
    for _, map in ipairs(installedMaps()) do
        if map.code == code then return map end
    end
    return nil
end

local function modeById(map, id)
    for _, mode in ipairs(map and modesFor(map) or {}) do
        if mode.id == id then return mode end
    end
    return nil
end

--- A fireteam client back in the frontend after leaving for a reason
--- (Live.leaveFor, a kick): the reason on screen, Live.NOTICE_DELAY after
--- the frontend is there, so the game's own CONNECTION LOST, which comes as
--- the session ends, is up first. With a map this PC lacks, its download
--- screen, whose DOWNLOAD (or UPDATE) gets it; otherwise a notice.
Live.NOTICE_DELAY = 3
Live.NOTICE_RELOAD_WAIT = 12
function Live.showNotice()
    local n = Live.notice
    if not n or not inFrontend() then return end
    -- The frontend this game left the fireteam in is replaced by a fresh
    -- one; count the delay in the world after it.
    if n.world then
        local ok, address = pcall(function() return UI.playerController():GetWorld():GetAddress() end)
        if ok and address == n.world and os.clock() - n.at < Live.NOTICE_RELOAD_WAIT then return end
        n.world = nil
    end
    n.seen = n.seen or os.clock()
    if os.clock() - n.seen < Live.NOTICE_DELAY then return end
    Live.notice, Live.departure = nil, nil
    log("left the fireteam: " .. tostring(n.text))
    local have = n.code and mapByCode(n.code)
    if n.code and (not have or MapLive.differs(n.code, n.release)) then
        local mine = MapLive.release(n.code)
        Live.prompt(n.code, {
            reason = n.text,
            action = have and L("lobby.update", "UPDATE") or L("lobby.download", "DOWNLOAD"),
            release = n.release,
            version = (Live.hostRelease[n.code] or {}).version,
            update = have and true or nil,
            have = mine and mine.version,
            readyText = function()
                return L("lobby.download.rejoin", "Join the host again from FIND GAMES or their invite.")
            end,
        })
        return
    end
    local rec
    rec = UI.push({
        title = L("lobby.notice.menu", "BACK AT THE MAIN MENU"),
        subtitle = L("lobby.notice.host", "FROM THE HOST"),
        description = n.text,
        buttons = { { label = L("lobby.notice.ok", "OK"), description = n.text, onClick = function() UI.pop(rec) end } },
    })
end

--- A fireteam client left in a frontend no host serves. Between test copies
--- of one account on one PC (tools/remote/instances.mjs), a host who leaves
--- its match by hand (SAVE AND EXIT, LeaveGame) leaves each joiner in an
--- empty frontend: a black screen for about two minutes, then the game's
--- CONNECTION LOST (2026-11-07). Between two PCs the joiner follows the host
--- into its lobby in about 2 s on both leave paths, so this runs only in a
--- test copy (Live.STRANDED_WATCH). `s` keeps whether this game has been a
--- client (a game state with players, not the host's) and since when it has
--- been one in the frontend with none; true once that has lasted
--- Live.STRANDED_AFTER.
--- `view`: { host, frontend, players = the game state's player count, nil
--- with no game state }.
--- MJOLNIR_STRANDED_AFTER sets it for a test run (a large number: the
--- game's own two minutes).
Live.STRANDED_AFTER = tonumber(os.getenv("MJOLNIR_STRANDED_AFTER") or "") or 10
function Live.stranded(s, now, view)
    if view.host then
        s.client, s.since = false, nil
        return false
    end
    if (view.players or 0) > 0 then
        s.client, s.since = true, nil
        return false
    end
    if not (s.client and view.frontend) then
        s.since = nil
        return false
    end
    s.since = s.since or now
    if now - s.since < Live.STRANDED_AFTER then return false end
    s.client, s.since = false, nil
    return true
end

local strandedState = {}

local function disconnect()
    local ok, err = pcall(function()
        local pc = UI.playerController()
        StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
            :ExecuteConsoleCommand(pc:GetWorld(), "disconnect", pc)
    end)
    if not ok then log("fireteam: could not disconnect: " .. tostring(err)) end
end

--- Each poll (the main menu watch, in a match too): end the connection to a
--- host that has gone, with why, rather than wait for the game's timeout.
Live.FORCED_TIMEOUT = 1
--- A test copy only (MJOLNIR_INSTANCE, set by instances.mjs). On a player's
--- PC its one trigger would be a false one: a client in the frontend ahead
--- of a slow host's game state, sent away from a working fireteam.
Live.STRANDED_WATCH = os.getenv("MJOLNIR_INSTANCE") ~= nil
--- Each player's ping as the game measures it (PlayerState.CompressedPing,
--- a quarter of the milliseconds) into fireteam.log every PING_SECONDS
--- during a match, beside the Party lines (#498). Party's own round-trip
--- average moves too slowly to show lag: it stayed at 8 ms through a minute
--- of 200 ms added, while CompressedPing read 59 (236 ms). Lua because the
--- value lives on the replicated player states; a few reads each time.
Live.PING_SECONDS = 10
function Live.logPings()
    local now = os.clock()
    if now - (Live.pingAt or -1000) < Live.PING_SECONDS then return end
    Live.pingAt = now
    local parts = {}
    pcall(function()
        UI.playerController():GetWorld().GameState.PlayerArray:ForEach(function(_, element)
            local ps = element:get()
            local okB, bot = pcall(function() return ps.bIsABot end)
            if okB and bot then return end
            local okN, name = pcall(function() return ps:GetPlayerName():ToString() end)
            local okP, ping = pcall(function() return ps.CompressedPing end)
            if okN and okP and type(ping) == "number" then
                parts[#parts + 1] = string.format("%s %d ms", name, math.floor(ping) * 4)
            end
        end)
    end)
    if #parts < 2 then return end -- alone: nobody to measure
    if Live.pingNote == nil then
        Live.pingNote = package and package.loadlib and
            package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_net_note") or false
    end
    if Live.pingNote then pcall(Live.pingNote, "game ping: " .. table.concat(parts, ", ")) end
end

function Live.watchStranded()
    if not Live.STRANDED_WATCH then return end
    local world
    pcall(function() world = UI.playerController():GetWorld():GetAddress() end)
    -- A cut timeout that has not ended the connection: the engine's
    -- disconnect, which leaves this game in the host's lobby, but on its menu.
    local forced = strandedState.forced
    if forced and world ~= forced.world then
        strandedState.forced = nil
    elseif forced and os.clock() - forced.at >= Live.STRANDED_AFTER then
        strandedState.forced = nil
        log("fireteam: the connection did not time out: disconnecting")
        disconnect()
    end
    local players
    pcall(function()
        local state = UI.playerController():GetWorld().GameState
        if state:IsValid() then players = #state.PlayerArray end
    end)
    local frontend = inFrontend()
    local since = strandedState.since
    if not Live.stranded(strandedState, os.clock(), { host = Net.isHost(), frontend = frontend, players = players }) then
        -- How long a client waits for the host's game state on a travel to
        -- the frontend, against Live.STRANDED_AFTER.
        if since and not strandedState.since then
            log(string.format("fireteam: the frontend had no host's game state for %.1f s", os.clock() - since))
        end
        return
    end
    log("fireteam: no host in this frontend for " .. Live.STRANDED_AFTER .. " s: the host left the match")
    Live.notice = Live.newNotice({ text = L("lobby.notice.left", "The host left the match.") })
    -- The game's own way out, two minutes sooner: the connection's timeout
    -- (120 s on the PlayFab net driver) cut to a second. Its CONNECTION LOST
    -- leaves the host's lobby and makes this game a fireteam of its own, as
    -- after the full wait (one PC, two copies, 2026-11-07). Not the
    -- engine's disconnect, which kept this game in the host's lobby, nor the
    -- fireteam's leave, whose CanLeaveFireteam read through the missing game
    -- state (a crash).
    local ok, err = pcall(function()
        local driver = UI.playerController():GetWorld().NetDriver
        driver.ConnectionTimeout = Live.FORCED_TIMEOUT
        driver.InitialConnectTimeout = Live.FORCED_TIMEOUT
    end)
    if ok then
        strandedState.forced = { at = os.clock(), world = world }
        log("fireteam: the connection's timeout cut to " .. Live.FORCED_TIMEOUT .. " s")
    else
        log("fireteam: could not cut the connection's timeout (" .. tostring(err) .. "): disconnecting")
        disconnect()
    end
end

--- MJOLNIRHud's standings: { code, variant, title, modeTitle, winner,
--- endedAt, matchId, teams = { {team, total} }, players = { {name, score,
--- kills, assists, deaths, team, you, userId, hubName, reports} } } in standing order
--- (scoreboard.lua, Board.results). A HUD from before hub identities writes
--- no account fields; the lobby's roster may still know the player.
local function readResults(headerOnly)
    local raw = readFile(RESULTS, headerOnly)
    if not raw then return nil end
    if headerOnly and not raw:match("^match\t") then return nil end
    local r = { teams = {}, players = {} }
    for line in raw:gmatch("[^\r\n]+") do
        local f = {}
        for value in (line .. "\t"):gmatch("([^\t]*)\t") do f[#f + 1] = value end
        if f[1] == "match" then
            r.header = line
            r.code, r.variant, r.title, r.modeTitle, r.winner = f[2], f[3], f[4], f[5], f[6]
            r.endedAt = tonumber(f[7])
            r.matchId = f[8] and f[8]:match("^%x+$") or nil
            if headerOnly then return r end
        elseif f[1] == "outcome" then
            -- The unchanged header doubles as the match marker. Newer HUDs
            -- also record the result as data so the reader can translate it.
            r.outcomeKind, r.outcomeValue = f[2], f[3]
            r.outcomeGuest = f[2] == "player" and f[4] == "2" and 2 or nil
        elseif f[1] == "team" then
            r.teams[#r.teams + 1] = { team = f[2], total = tonumber(f[3]) or 0 }
        elseif f[1] == "player" then
            local p = { name = f[2], score = f[3], kills = f[4], assists = "0", deaths = f[5],
                team = f[6] ~= "-" and f[6] or nil, you = f[7] == "1",
                userId = f[8] and f[8]:match("^%x[%x%-]+$") or nil, hubName = f[9] ~= "" and f[9] ~= "-" and f[9] or nil,
                reports = tonumber(f[10] or ""), seat = f[11] }
            if p.seat == "P1" or p.seat == "P2" then r.split = true else p.seat = nil end
            local known = p.seat ~= "P2" and not p.userId and Identity.lookup(p.name)
            if known then p.userId, p.hubName, p.reports = known.id, known.name, known.reports end
            r.players[#r.players + 1] = p
        elseif f[1] == "guest" and f[2] == "2" and #r.players > 0 then
            local p = r.players[#r.players]
            if p.seat == "P2" then p.guestNumber = 2 end
        elseif f[1] == "assists" and #r.players > 0 then
            r.players[#r.players].assists = (f[2] or ""):match("^%d+$") or "0"
        elseif f[1] == "medals" and #r.players > 0 then
            -- The player just above's medals: { { name, count } } by the
            -- medal's incident name, most earned first (a HUD from before
            -- the medals writes none).
            local p = r.players[#r.players]
            p.medals, p.medalCount = {}, 0
            for i = 2, #f do
                local name, count = f[i]:match("^([%w_]+)=(%d+)$")
                if name then
                    p.medals[#p.medals + 1] = { name = name, count = tonumber(count) }
                    p.medalCount = p.medalCount + tonumber(count)
                end
            end
        elseif (f[1] == "series" or f[1] == "killsat") and #r.players > 0 then
            -- The player just above's score, or kills, at evenly spaced
            -- moments of the match (Scripts/postgame.lua draws them).
            local points = {}
            for v in (f[2] or ""):gmatch("-?%d+") do points[#points + 1] = tonumber(v) end
            r.players[#r.players][f[1] == "series" and "series" or "killsAt"] = points
        elseif f[1] == "clock" then
            r.clock = tonumber(f[2])
        end
    end
    return r.code and r or nil
end

--- A medal by its incident name, from this mod's DLL (native/lobby/
--- medals_core.h): title, glyph, colour key, show, class, rank; nothing for
--- a name it does not know, or with no DLL.
function Report.medalInfo(name)
    if Report.medalInfoFn == nil then
        Report.medalInfoFn = package and package.loadlib and
            package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_medal_info") or false
    end
    if not Report.medalInfoFn then return nil end
    local ok, title, glyph, colour, show, class, rank = pcall(Report.medalInfoFn, name)
    if ok and title then return title, glyph, colour, show, class, rank end
    return nil
end

--- The post-game screen's pages (Scripts/postgame.lua): the podium, the
--- medals and the match over time.
Report.view = dofile(MOD_DIR .. "\\Scripts\\postgame.lua").new({
    setText = setText, setShown = setShown, valid = UI.valid,
    displayName = UI.playerText.display,
    info = function(name) return Report.medalInfo(name) end,
    avatar = function(image, userId) return Report.showAvatar(image, userId) end,
    tint = function(block, colour)
        pcall(function() block:SetColorAndOpacity({ SpecifiedColor = colour, ColorUseRule = 0 }) end)
    end,
})

--- What the post-game summary says about medals: the local player's own
--- (the most earned first, `limit` kinds at most, then how many more), and
--- who earned the most. "" when nobody earned one. For a UI container from
--- before the overview page.
function Report.medalSummary(r, limit)
    local lines = {}
    local you, top
    for _, p in ipairs(r.players) do
        if p.you and p.medals and #p.medals > 0 then you = p end
        if (p.medalCount or 0) > 0 and (not top or p.medalCount > top.medalCount) then top = p end
    end
    if you then
        local parts = {}
        for i = 1, math.min(#you.medals, limit) do
            local m = you.medals[i]
            local title = Report.medalInfo(m.name) or (m.name:gsub("_", " "))
            parts[#parts + 1] = L.upper(L.medal(m.name, title)) .. (m.count > 1 and (" x" .. tostring(m.count)) or "")
        end
        if #you.medals > limit then
            parts[#parts + 1] = L("post.medals.more", "+{count} MORE", { count = #you.medals - limit })
        end
        lines[#lines + 1] = L("post.medals.summary", "YOUR MEDALS   {medals}", { medals = table.concat(parts, "   /   ") })
    end
    if top and not (you == top and #r.players == 1) then
        lines[#lines + 1] = L("post.medals.most", "MOST MEDALS   {player}  ({count})", {
            player = L.upper(UI.playerText.display(Report.view.playerName(top))), count = top.medalCount,
        })
    end
    return table.concat(lines, "\n")
end

--- The host: whether every member here who said which maps they have has
--- `code`, or can get it from the hub (a map the host installed from it).
--- A member who never said (an MJOLNIR Lobby from before) is taken to have it.
function Live.everyoneCanPlay(code)
    if MapLive.release(code) then return true end
    local here = {}
    for _, p in ipairs(rosterPlayers()) do here[p.name] = true end
    for name, m in pairs(Live.memberMaps) do
        if here[name] and os.time() - m.at <= 120 and not m.has[code] then return false end
    end
    return true
end

--- The vote's options: the game just played, then other maps in a random
--- order, each with a game type of its own picked at random (Forge never:
--- a client reads its slot as Slayer), at least one of them another type
--- than the game just played (#258: every option used to be Slayer after a
--- Slayer game), then the played map's other game types.
local function voteOptions(results)
    local options, seen = {}, {}
    local function add(map, mode, again)
        if not (map and mode) or #options >= VOTE_OPTIONS then return end
        local key = map.code .. ":" .. mode.id
        if seen[key] then return end
        seen[key] = true
        options[#options + 1] = { code = map.code, mode = mode.id, again = again }
    end
    local last = results and mapByCode(results.code)
    add(last, last and modeById(last, results.variant), true)
    local played = results and results.variant
    local descriptor = MODES.byId(played)
    -- Custom experiences can opt into a persistent mode rotation. The usual
    -- mixed-mode vote remains unchanged; Warfare stays on supported maps
    -- until the host explicitly returns to the lobby to choose another mode.
    if descriptor and descriptor.postgameSameMode then
        for _, map in ipairs(installedMaps()) do
            if (not last or map.code ~= last.code) and Live.everyoneCanPlay(map.code)
                and (not descriptor.maps or descriptor.maps[map.code]) then
                add(map, modeById(map, played))
            end
        end
        return options
    end
    local others = {}
    for _, map in ipairs(installedMaps()) do
        if (not last or map.code ~= last.code) and Live.everyoneCanPlay(map.code) then others[#others + 1] = map end
    end
    for i = #others, 2, -1 do
        local j = math.random(i)
        others[i], others[j] = others[j], others[i]
    end
    local mixed = false
    for _, map in ipairs(others) do
        local modes, other = {}, {}
        for _, mode in ipairs(modesFor(map)) do
            if not mode.forge then
                modes[#modes + 1] = mode
                if mode.id ~= played then other[#other + 1] = mode end
            end
        end
        -- The last slot left goes to another type when none is in yet.
        local pool = (not mixed and #options == VOTE_OPTIONS - 1 and #other > 0) and other or modes
        local mode = pool[math.random(math.max(1, #pool))]
        if mode then
            if mode.id ~= played then mixed = true end
            add(map, mode)
        end
    end
    for _, mode in ipairs(last and modesFor(last) or {}) do add(last, mode) end
    return options
end

local function encodeOptions(options)
    local parts = {}
    for _, o in ipairs(options) do parts[#parts + 1] = o.code .. ":" .. o.mode .. ":" .. (o.again and "1" or "0") end
    return table.concat(parts, ";")
end

local function decodeOptions(text)
    local options = {}
    for code, mode, again in (text or ""):gmatch("([%w_]+):([%w_]+):([01])") do
        options[#options + 1] = { code = code, mode = mode, again = again == "1" }
    end
    return options
end

--- An option as one line ("AGAIN  /  BLOOD GULCH  /  TEAM SLAYER"), then
--- its parts: the map's title, the game type's name, the game type (for its
--- icon) and whether this PC lacks the map.
local function optionLabel(o)
    local map = mapByCode(o.code)
    local mode = modeById(map, o.mode)
    if not mode then
        -- A map this PC lacks: the game type by its id, for its name and icon.
        for _, m in ipairs(MODES) do
            if m.id == o.mode then mode = m end
        end
    end
    local title, typeName = map and titleOf(map) or Live.title(o.code), mode and mode.name or modeName(o.mode)
    local label = title .. "  /  " .. typeName
    if not map then label = label .. "  /  " .. L("lobby.download", "DOWNLOAD") end
    if o.again then label = L("post.vote.again_label", "AGAIN  /  {option}", { option = label }) end
    return label, title, typeName, mode or { id = o.mode }, map == nil
end

local function counts(v)
    if v.counts then return v.counts end
    local n = {}
    for i = 1, #v.options do n[i] = 0 end
    for _, choice in pairs(v.ballots or {}) do
        if n[choice] then n[choice] = n[choice] + 1 end
    end
    return n
end

local function broadcastVote()
    local v = Post and Post.vote
    if not (v and v.host) or v.split then return end
    -- The sixth field: the chosen map's index in the host's campaign list,
    -- which every client's must match for the map to start (MapLive.follow).
    local chosen = v.chosen and v.options[v.chosen]
    local index = chosen and MapLive.register(chosen.code) and MapLive.place(chosen.code)
    -- The seventh and eighth: its hub release and version (Live.offerHostMap).
    local release = chosen and MapLive.release(chosen.code) or {}
    -- The ninth: whether the countdown is held for a report being filed.
    -- The tenth identifies the finished game independently of this vote.
    Net.toClients("vote", v.id, math.max(0, math.ceil(v.left or 0)), encodeOptions(v.options),
        table.concat(counts(v), ","), v.chosen or "", index or "", release.id or "", release.version or "",
        v.held and 1 or 0, Post.results and Post.results.matchId or "")
end

--- An avatar Image: the account's cached picture, hidden (keeping its
--- space) until there is one.
--- False while the account's picture is still to come.
function Report.showAvatar(image, userId)
    if not UI.valid(image) then return true end
    local tex = userId and Identity.avatar(userId)
    pcall(function()
        if tex then image:SetBrushFromTexture(tex, false) end
        image:SetVisibility(tex and 3 or 2) -- HitTestInvisible, Hidden
    end)
    return tex ~= nil or userId == nil
end

function Report.team(team, full)
    if team == "Red" then return full and L("post.red_team", "RED TEAM") or L("post.red", "RED") end
    if team == "Blue" then return full and L("post.blue_team", "BLUE TEAM") or L("post.blue", "BLUE") end
    if team == "Unassigned" then return L("post.unassigned", "AWAITING ASSIGNMENT") end
    return L.upper(team or "")
end

function Report.scoreHeading(variant)
    local heading = (MODES.byId(variant) or {}).scoreHeading
    if heading == "CAPTURES" then return L("post.score.captures", "CAPTURES") end
    if heading == "PLANTS" then return L("post.score.plants", "PLANTS") end
    if heading == "LAPS" then return L("post.score.laps", "LAPS") end
    if heading == "FLAGS" then return L("post.score.flags", "FLAGS") end
    if heading == "CONTROL" then return L("post.score.control", "CONTROL") end
    return heading or L("post.score.points", "SCORE")
end

local function drawResults()
    local s, r = Post.screen, Post.results
    -- Drawn once per screen and set of results: the rows took up to 35 ms
    -- and were drawn four times a second, a stutter for everyone while the
    -- vote was up (#232). Again every two seconds while a hub picture is
    -- still on its way.
    if Post.resultsDrawn == r and Post.resultsOn == s and os.clock() < (Post.resultsRetry or math.huge) then return end
    Post.resultsDrawn, Post.resultsOn, Post.resultsRetry = r, s, nil
    UI.polish.reflow(s, "postgame")
    setShown(s.ResultsHint, r ~= nil)
    if not r then
        Post.rowPlayers = nil
        setText(s.Winner, L("post.over", "MATCH OVER"))
        setText(s.Summary, L("post.no_results", "No results for you in this match."))
        setShown(s.Tabs, false)
        setShown(s.PageOverview, false)
        setShown(s.PageBoard, false)
        setShown(s.PageTimeline, false)
        for i = 0, RESULT_ROWS - 1 do setShown(s["Row" .. i], false) end
        return
    end
    local value = r.outcomeGuest and Report.view.playerName({ guestNumber = r.outcomeGuest }) or r.outcomeValue
    setText(s.Winner, UI.playerText.display(L.winner(r.outcomeKind, value, L.upper(r.winner or ""))))
    if r.split then
        setText(s.SubTitle, L("post.split.title", "LOCAL SPLIT SCREEN  /  MJOLNIR"))
        setText(s.HintAct0, L("lobby.select", "SELECT"))
        setText(s.ResultsHint, L("post.split.hint", "P1 AND P2   /   LOCAL MULTIPLAYER"))
    end
    local summary = L.mode(r.variant, r.modeTitle or "") .. "   /   " .. L.upper(r.title or r.code or "")
    if #r.teams > 0 then
        local totals = {}
        for _, t in ipairs(r.teams) do totals[#totals + 1] = Report.team(t.team) .. " " .. tostring(t.total) end
        summary = summary .. "   /   " .. table.concat(totals, "  -  ")
    end
    -- The overview and timeline pages, when this UI container has them;
    -- one from before them gets the medals as text under the summary.
    if Report.view.available(s) then
        Report.view.draw(s, r)
    else
        local medals = Report.medalSummary(r, 5)
        if medals ~= "" then summary = summary .. "\n" .. medals end
    end
    setText(s.Summary, summary)
    setText(s.ScoreH, Report.scoreHeading(r.variant))
    local rows = {}
    if #r.teams > 0 then
        local groups = {}
        for _, t in ipairs(r.teams) do groups[#groups + 1] = { team = t.team, total = t.total } end
        groups[#groups + 1] = { team = "Unassigned" }
        for _, g in ipairs(groups) do
            local members = {}
            for _, p in ipairs(r.players) do
                if (p.team or "Unassigned") == g.team then members[#members + 1] = p end
            end
            if g.team ~= "Unassigned" or #members > 0 then
                rows[#rows + 1] = { team = g.team, total = g.total, count = #members }
                for _, p in ipairs(members) do rows[#rows + 1] = { player = p, team = g.team } end
            end
        end
    else
        for _, p in ipairs(r.players) do rows[#rows + 1] = { player = p } end
    end
    Post.rowPlayers = {}
    local okA, hasAssists = pcall(function() return s.AssistsH:IsValid() end)
    local separate = okA and hasAssists
    if not separate then setText(s.KillsH, L("post.kills_assists", "K / A")) end
    for i = 0, RESULT_ROWS - 1 do
        local item, row = rows[i + 1], s["Row" .. i]
        setShown(row, item ~= nil)
        if item then
            local p = item.player
            local tint = item.team and item.team ~= "Unassigned" and TEAM_TINT[item.team] or nil
            local heading = not p and (Report.team(item.team, true) .. "  /  " .. tostring(item.count))
            setText(s["Name" .. i], p and UI.playerText.display(Report.view.playerName(p)) or heading)
            -- The hub account's avatar, and a click to report anyone else
            -- with an account (docs/player_identity.md). A screen from an
            -- older UI container has neither.
            if not Report.showAvatar(s["Avatar" .. i], p and p.userId) then Post.resultsRetry = os.clock() + 2 end
            local reportable = p and not p.seat and not p.you and p.userId ~= nil
            Post.rowPlayers[i] = reportable and p or nil
            UI.setEnabled(s["RowButton" .. i], reportable and true or false)
            setText(s["Marker" .. i], p and (p.seat or (p.you and L("post.you", "YOU"))) or "")
            setText(s["Score" .. i], p and p.score or (item.total and tostring(item.total) or ""))
            setText(s["Kills" .. i], p and (separate and p.kills or (p.kills .. " / " .. p.assists)) or "")
            if separate then setText(s["Assists" .. i], p and p.assists or "") end
            setText(s["Deaths" .. i], p and p.deaths or "")
            -- A column a UI container from before the pages does not have.
            setText(s["Medals" .. i], p and ((p.medalCount or 0) > 0 and tostring(p.medalCount) or "-") or "")
            local color
            if not p then
                local t = TEAM_TINT[item.team] or TEAM_TINT.Unassigned
                color = { R = t.R, G = t.G, B = t.B, A = 0.24 }
            elseif tint then
                color = { R = tint.R, G = tint.G, B = tint.B, A = p.you and 0.20 or 0.06 }
            elseif p.you then
                color = { R = 1.0, G = 0.85, B = 0.35, A = 0.18 }
            else
                color = { R = 1, G = 1, B = 1, A = (i % 2 == 0) and 0.06 or 0.02 }
            end
            pcall(function()
                row:SetBrushColor(color)
                row.Slot:SetPadding({ Left = 0, Top = p and 2 or 12, Right = 0, Bottom = 0 })
                s["Stripe" .. i]:SetBrushColor(tint or (not p and TEAM_TINT[item.team]) or
                    (p and p.you and GOLD) or { R = 1, G = 1, B = 1, A = 0.06 })
                s["Name" .. i]:SetColorAndOpacity({ SpecifiedColor = (not p and (TEAM_TINT[item.team] or WHITE)) or WHITE,
                    ColorUseRule = 0 })
            end)
        end
    end
end

local function drawVote()
    local s, v = Post.screen, Post.vote
    local host = Net.isHost()
    -- A UI container built with MJOLNIRLobby 0.19.0 or later shows each
    -- option as a tile (its cover, its game type's icon, its votes as a
    -- number and a bar) under a clock and a bar that drains; an older one as
    -- a line of text under "VOTING ENDS IN 12" (docs/multiplayer_postgame.md).
    local tiles = UI.valid(s.VoteMode0)
    local BAR, SHARE = 900, 432   -- build_mjolnir_ui.py: VOTE_WIDTH, VOTE_COVER's width
    -- The seconds left: the host's own clock; a fireteam client's from the
    -- host's last message (once a second), run on since.
    local left = 0
    if v then
        left = v.left or 0
        if v.leftAt and not v.held then left = left - (os.clock() - v.leftAt) end
        left = math.max(0, left)
    end
    local countdown = v and not v.split and v.options and not v.chosen and math.ceil(left) or nil
    -- The countdown on its own, each tick: the seconds and the bar (gold for
    -- the last five, grey while a report holds the vote).
    local function clock()
        if not tiles then
            if countdown and not v.held and countdown ~= Post.voteCountdown then
                setText(s.VoteTimer, L("post.vote.countdown", "VOTING ENDS IN {seconds}", { seconds = countdown }))
            end
        elseif countdown then
            if countdown ~= Post.voteCountdown then
                setText(s.VoteSeconds, tostring(countdown))
                local late = countdown <= 5
                pcall(function()
                    s.VoteSeconds:SetColorAndOpacity({ SpecifiedColor = v.held and Pick.GREY or (late and GOLD or WHITE),
                        ColorUseRule = 0 })
                    s.VoteBarFill:SetBrushColor(v.held and Pick.GREY or (late and GOLD or ACCENT))
                end)
            end
            local width = math.floor(BAR * math.min(1, left / VOTE_SECONDS))
            if width ~= Post.voteBar then
                Post.voteBar = width
                pcall(function() s.VoteBarFillSize:SetWidthOverride(width) end)
            end
            UI.polish.trackVote(s, { active = true, left = left, leftAt = os.clock(),
                total = VOTE_SECONDS, held = v.held == true, barWidth = BAR })
        else
            UI.polish.trackVote(s, nil)
        end
        Post.voteCountdown = countdown
    end
    -- Drawn when something it shows changes, not on every tick: each draw
    -- took up to 31 ms (#232). The key holds everything below reads but the
    -- countdown, which clock() keeps up by itself.
    local key = { tostring(host) }
    if v then
        local next_ = v.chosen and v.options[v.chosen]
        local waiting, pct = 0, nil
        if host and next_ then waiting, pct = Live.waitingOn(next_.code) end
        key = { tostring(host), tostring(v.id), encodeOptions(v.options), table.concat(counts(v), ","),
            tostring(v.mine), tostring(v.chosen), tostring(v.held), tostring(#rosterPlayers()), tostring(waiting),
            tostring(pct) }
    end
    key = table.concat(key, "|")
    if Post.voteDrawn == key and Post.voteOn == s then
        clock()
        return
    end
    Post.voteDrawn, Post.voteOn, Post.voteCountdown, Post.voteBar = key, s, nil, nil
    -- A changing vote count alters the width available to the map and mode.
    -- Leave the repeated clock-only ticks above free of layout work.
    UI.polish.reflow(s, "postgame")
    setShown(s.Start, host)
    setShown(s.Lobby, host)
    if not v then
        setText(s.VoteTimer, host and L("post.vote.no_games", "NO OTHER GAMES INSTALLED") or
            L("post.vote.wait", "WAITING FOR THE HOST"))
        for i = 0, VOTE_OPTIONS - 1 do setShown(s["VoteRow" .. i], false) end
        setText(s.VoteHint, "")
        if tiles then
            setText(s.VoteTally, "")
            setShown(s.VoteClockSize, false)
            setShown(s.VoteBarSize, false)
        end
        return
    end
    local n = counts(v)
    local voted = 0
    for i = 1, #v.options do voted = voted + (n[i] or 0) end
    for i = 0, VOTE_OPTIONS - 1 do
        local o = v.options[i + 1]
        setShown(s["VoteRow" .. i], o ~= nil)
        if o then
            local c = n[i + 1] or 0
            setText(s["VoteCount" .. i], c > 0 and tostring(c) or "")
            -- Each option's own map cover (#258).
            Live.showCover(s, o.code, "VoteImage" .. i)
            local mine, chosen = v.mine == i + 1, v.chosen == i + 1
            if tiles then
                local _, title, typeName, mode, missing = optionLabel(o)
                setText(s["Vote" .. i .. "Label"], title)
                setText(s["VoteMode" .. i], typeName)
                setShown(s["VoteEmblemSize" .. i], Pick.gameType.showIcon(s["VoteModeIcon" .. i], mode))
                -- The pill: why this option stands out, if it does.
                local tag, download
                if chosen then tag = L("post.vote.next", "NEXT GAME")
                elseif v.split and mine then tag = L("post.vote.selected", "SELECTED")
                elseif o.again then tag = L("post.vote.replay", "PLAY AGAIN")
                elseif missing then tag, download = L("lobby.download", "DOWNLOAD"), true end
                setText(s["VoteTagText" .. i], tag)
                pcall(function()
                    s["VoteTag" .. i]:SetVisibility(tag and 3 or 1) -- HitTestInvisible, Collapsed
                    s["VoteTag" .. i]:SetBrushColor(download and ACCENT or GOLD)
                    s["VoteMine" .. i]:SetVisibility(mine and not v.split and 3 or 1)
                    s["VoteShareSize" .. i]:SetWidthOverride(voted > 0 and math.floor(SHARE * c / voted) or 0)
                    -- A gold ring round the winner, a blue one round your
                    -- vote. Once the vote is decided the others fade, and
                    -- no tile takes the mouse (disabling the buttons would
                    -- grey the winner's cover too).
                    s["VoteRow" .. i]:SetBrushColor(chosen and GOLD or (mine and ACCENT) or { R = 0, G = 0, B = 0, A = 0 })
                    s["VoteRow" .. i]:SetRenderOpacity((v.chosen and not chosen) and 0.35 or 1)
                    s["Vote" .. i]:SetVisibility(v.chosen and 3 or 0)
                    s["Vote" .. i .. "Label"]:SetColorAndOpacity({ SpecifiedColor = chosen and GOLD or WHITE,
                        ColorUseRule = 0 })
                end)
            else
                setText(s["Vote" .. i .. "Label"], (optionLabel(o)))
                pcall(function()
                    s["Vote" .. i]:SetBackgroundColor((mine or chosen) and SELECTED_BACKGROUND or NORMAL_BACKGROUND)
                    s["Vote" .. i .. "Label"]:SetColorAndOpacity({
                        SpecifiedColor = chosen and GOLD or (mine and ACCENT or WHITE), ColorUseRule = 0 })
                    s["Vote" .. i]:SetIsEnabled(v.chosen == nil)
                end)
            end
        end
    end
    local players = math.max(#rosterPlayers(), voted)
    local tally = L("post.vote.tally", "{votes} OF {total} VOTED", { votes = voted, total = players })
    local next_ = v.chosen and v.options[v.chosen]
    if v.split then
        setText(s.VoteTimer, next_ and L("post.vote.starting", "STARTING GAME") or
            L("post.vote.choose", "CHOOSE A GAME"))
        setText(s.VoteTally, L("post.vote.local", "LOCAL MULTIPLAYER  /  2 PLAYERS"))
        setShown(s.VoteClockSize, false)
        setShown(s.VoteBarSize, false)
    elseif tiles then
        local timer = v.held and L("post.vote.paused", "VOTING PAUSED") or L("post.vote.cast", "CAST YOUR VOTE")
        if next_ then
            local _, title, typeName = optionLabel(next_)
            timer = title .. "  /  " .. typeName
        end
        setText(s.VoteTimer, timer)
        setText(s.VoteTally, v.held and L("post.vote.reporting", "A PLAYER IS FILING A REPORT") or tally)
        setShown(s.VoteClockSize, next_ == nil)
        setShown(s.VoteBarSize, next_ == nil)
    elseif next_ then
        setText(s.VoteTimer, L("post.vote.next_label", "NEXT  /  {option}", { option = optionLabel(next_) }))
    elseif v.held then
        setText(s.VoteTimer, L("post.vote.pause_reason", "VOTING PAUSED  /  A PLAYER IS FILING A REPORT"))
    end
    clock()
    setText(s.VoteHint,
        v.split and L("post.vote.hint_split", "START NOW plays your selection. LOBBY lets you change settings.") or
        host and L("post.vote.hint_host", "START NOW plays the leading game. LOBBY lets you pick by hand.") or
        L("post.vote.hint_guest", "Vote for the next game. The host starts it when voting ends."))
    pcall(function()
        s.Start:SetIsEnabled(v.chosen == nil)
        s.Lobby:SetIsEnabled(v.chosen == nil)
    end)
    local waiting, pct = 0, nil
    if host and next_ then waiting, pct = Live.waitingOn(next_.code) end
    if waiting > 0 then
        setText(s.Status, L.plural("post.vote.downloading", waiting,
            "WAITING FOR {count} PLAYER TO DOWNLOAD {map}{progress}",
            "WAITING FOR {count} PLAYERS TO DOWNLOAD {map}{progress}",
            { map = Live.title(next_.code), progress = pct and string.format(" (%d%%)", pct) or "" }))
    elseif v.chosen then
        setText(s.Status, L("post.vote.start", "STARTING THE NEXT GAME   /   THE FIRETEAM TRAVELS TOGETHER"))
    else
        -- The tiles' header counts the votes itself.
        setText(s.Status, (tiles or v.split) and "" or tally)
    end
    if tiles then return end
    -- The leading game's screenshot (the chosen one once the vote ends).
    local lead, best = nil, -1
    for i, o in ipairs(v.options) do
        if (n[i] or 0) > best then lead, best = o, n[i] or 0 end
    end
    Live.showCover(s, (next_ or lead or {}).code)
end

-------------------------------------------------------------------------------
-- Reporting a player from the post-game screen (docs/player_identity.md)
-------------------------------------------------------------------------------
--
-- A player row with a hub account behind it (not your own) opens the report
-- panel: a reason, what happened, SEND REPORT. The report goes to the hub
-- with the account the host resolved for that seat and the match's id; a
-- moderator reviews it. While anyone has the panel open the host holds the
-- vote's countdown, up to Report.HOLD seconds a vote, so nobody has to rush.

-- The hub's reasons, in the order of the panel's Reason<k> buttons.
Report.REASONS = { "cheating", "betraying", "harassment", "griefing", "quitting", "name", "other" }
Report.HOLD = 90         -- seconds a vote may be held for reports, in all
Report.HOLD_EACH = 120   -- a player's hold lapses after this (a crashed panel)

function Report.draw()
    local s, rep_ = Post.screen, Post.report
    local panel = s.Report
    if not UI.valid(panel) then return end
    setShown(s.ReportBackdrop, rep_ ~= nil)
    setShown(panel, rep_ ~= nil)
    if not rep_ then return end
    UI.polish.reflow(s, "report")
    local p = rep_.player
    setText(s.ReportName, UI.playerText.display(Report.view.playerName(p)))
    local n = tonumber(p.reports or "") or 0
    local seen = p.hubName and p.hubName ~= p.name and
        (L("post.report.alias", "IN GAME AS {name}", { name = L.upper(UI.playerText.display(p.name)) }) .. "   /   ") or ""
    setText(s.ReportCount, seen ..
        L.plural("post.report.count", n, "{count} REPORT ON THE HUB", "{count} REPORTS ON THE HUB"))
    Report.showAvatar(s.ReportAvatar, p.userId)
    for k = 1, #Report.REASONS do
        local chosen = rep_.reason == k
        pcall(function()
            s["Reason" .. (k - 1)]:SetBackgroundColor(chosen and SELECTED_BACKGROUND or NORMAL_BACKGROUND)
            s["Reason" .. (k - 1) .. "Label"]:SetColorAndOpacity({ SpecifiedColor = chosen and GOLD or WHITE,
                ColorUseRule = 0 })
            s["Reason" .. (k - 1)]:SetIsEnabled(not rep_.sending and not rep_.done)
        end)
    end
    UI.setEnabled(s.ReportSend, rep_.reason ~= nil and not rep_.sending and not rep_.done)
    if UI.valid(s.ReportText) then
        pcall(function() s.ReportText:SetIsReadOnly(rep_.sending or rep_.done or false) end)
    end
    local status
    if rep_.sending then status = L("post.report.sending", "SENDING...")
    elseif rep_.status == 201 then
        status = L("post.report.sent", "REPORT SENT. A MODERATOR WILL REVIEW IT. THANK YOU.")
    elseif rep_.status == 409 then
        status = L("post.report.duplicate", "YOU ALREADY REPORTED THIS PLAYER FOR THIS MATCH.")
    elseif rep_.done then status = L("post.report.already", "YOU REPORTED THIS PLAYER FOR THIS MATCH.")
    elseif rep_.status then status = L.upper(Games.explain(rep_.status, rep_.data))
    elseif not rep_.reason then status = L("post.report.reason", "PICK A REASON.") end
    setText(s.ReportStatus, status or "")
end

function Report.close()
    if not (Post and Post.report) then return end
    Post.report = nil
    Net.toHost("reporting", 0)
    if alive(Post.screen) then
        Report.draw()
        pcall(function() Post.screen.Vote0:SetFocus() end)
    end
end

function Report.open(p)
    if not (Post and alive(Post.screen) and p and p.userId) then return end
    if not UI.valid(Post.screen.Report) then return end
    Post.reported = Post.reported or {}
    Post.report = { player = p }
    if Post.reported[p.userId] then
        Post.report.done = true
    end
    setText(Post.screen.ReportText, "")
    Net.toHost("reporting", 1)
    Report.draw()
    if UI.valid(Post.screen.ReportText) then pcall(function() Post.screen.ReportText:SetKeyboardFocus() end) end
end

function Report.send()
    local rep_ = Post and Post.report
    if not (rep_ and rep_.reason and not rep_.sending and not rep_.done) then return end
    local detail = ""
    if UI.valid(Post.screen.ReportText) then pcall(function() detail = Post.screen.ReportText:GetText():ToString() end) end
    detail = UI.playerText.reportDetail(detail)
    local p = rep_.player
    local body = { subject_id = p.userId, reason = Report.REASONS[rep_.reason], subject_name = UI.playerText.forHub(p.name) }
    if detail ~= "" then body.detail = detail end
    local matchId = Post.results and Post.results.matchId
    if matchId then body.host_match_id = matchId end
    rep_.sending = true
    Report.draw()
    Games.call("POST", "/players/reports", body, function(status, data)
        if Post.report ~= rep_ then return end
        rep_.sending, rep_.status, rep_.data = false, status or 0, data
        if status == 201 or status == 409 then
            rep_.done = true
            Post.reported = Post.reported or {}
            Post.reported[p.userId] = true
            log(string.format("report: %s (%s) %s", tostring(p.hubName or p.name), Report.REASONS[rep_.reason],
                status == 201 and "sent" or "already sent"))
            ExecuteInGameThreadWithDelay(2500, function()
                if Post and Post.report == rep_ then Report.close() end
            end)
        end
        if Post and alive(Post.screen) then Report.draw() end
    end)
end

--- The host: hold the countdown while anyone has the report panel open.
function Report.hold(v, dt)
    v.holds = v.holds or {}
    local holding = false
    for name, since in pairs(v.holds) do
        if os.clock() - since > Report.HOLD_EACH then v.holds[name] = nil else holding = true end
    end
    v.heldFor = v.heldFor or 0
    v.held = holding and v.heldFor < Report.HOLD
    if v.held then
        v.heldFor = v.heldFor + dt
        v.endsAt = v.endsAt + dt
    end
end

function Report.readTheaterStatus()
    local modsRoot = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR
    local f = io.open(modsRoot .. "\\MJOLNIRTheater\\native\\theater_status.json", "rb")
    if not f then return nil end
    local raw = f:read("*a")
    f:close()
    local ok, data = pcall(Json.decode, raw)
    return (ok and type(data) == "table") and data or nil
end

function Report.drawReplayBar()
    local s = Post and Post.screen
    if not (s and UI.valid(s.ReplayBar)) then return end
    local st = Post.results and Report.readTheaterStatus()
    if not st or ((tonumber(st.compressed_bytes) or 0) == 0 and (st.upload_state or "idle") == "idle") then
        setShown(s.ReplayBar, false)
        if Post.replayCaption then
            Post.replayCaption = nil
            UI.polish.reflow(s, "postgame")
        end
        return
    end
    local comp = tonumber(st.compressed_bytes) or 0
    local sizeStr = comp >= 1048576
        and string.format("%.2f MiB", comp / 1048576)
        or string.format("%.0f KiB", comp / 1024)
    local msg
    local canShare = false
    local up = st.upload_state or "idle"
    if up == "error:open_failed" or up == "skipped:no_film_found" then
        -- A stale path can leave the previous film's size and share tier.
        msg = L("post.replay.unavailable", "Replay file unavailable for this match")
    elseif up == "uploaded" or up == "already_uploaded" then
        msg = L("post.replay.attached", "Auto-attached to match page ({size} gzipped)", { size = sizeStr })
    elseif up == "ready_for_optional_share" or st.last_decision == "optional_manual_share" or st.last_decision == "too_short_for_auto" then
        msg = L("post.replay.optional", "Saved locally ({size} gzipped) - optional Hub upload", { size = sizeStr })
        canShare = true
    elseif up == "local_only:too_large" or st.last_decision == "too_large_for_hub" then
        msg = L("post.replay.local", "Saved locally only ({size} exceeds 24 MiB Hub cap)", { size = sizeStr })
    elseif up == "uploading" then
        msg = L("post.replay.uploading", "Uploading replay ({size})", { size = sizeStr })
    elseif up == "idle" then
        msg = L("post.replay.saved", "Replay saved ({size})", { size = sizeStr })
    else
        msg = L("post.replay.failed", "Could not share replay ({size})", { size = sizeStr })
    end
    setShown(s.ReplayBar, true)
    setText(s.ReplaySummary, msg)
    setShown(s.ShareReplay, canShare)
    UI.setEnabled(s.ShareReplay, canShare)
    if Post.replayCaption ~= msg or Post.replayAction ~= canShare then
        Post.replayCaption, Post.replayAction = msg, canShare
        UI.polish.reflow(s, "postgame")
    end
end

function Report.triggerReplayShare()
    if not (Post and Post.results) then return end
    local modsRoot = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR
    local req = io.open(modsRoot .. "\\MJOLNIRTheater\\native\\share_request.txt", "wb")
    if req then
        req:write("share\n")
        req:close()
    end
    if Post and alive(Post.screen) and UI.valid(Post.screen.ReplaySummary) then
        setText(Post.screen.ReplaySummary, L("post.replay.sharing", "SHARING REPLAY TO HUB..."))
        setShown(Post.screen.ShareReplay, false)
    end
end

local function drawPostGame()
    if not (Post and alive(Post.screen)) then return end
    drawResults()
    drawVote()
    Report.drawReplayBar()
    Report.draw()
end

local function hookPostGame()
    if postHooked then return true end
    postHooked = pcall(function()
        RegisterHook(POSTGAME_CLASS .. ":MJ_Event", function(_, name)
            local okE, event = pcall(function() return name:get():ToString() end)
            if not okE then return end
            if UI.navigation and not UI.navigation.event(Post and Post.screen, event) then return end
            ExecuteInGameThread(function()
                local okH, err = pcall(function()
                    if UI.polish.onEvent(Post and Post.screen, event, "postgame") then return end
                    local v = Post and Post.vote
                    local index = tonumber(event:match("^vote:(%d+)$") or "")
                    if event == "logo" then
                        Pick.openSite(Post and Post.screen, "post-game")
                    elseif index and v and not v.chosen and v.options[index + 1] then
                        v.mine = index + 1
                        if not v.split then Net.toHost("ballot", v.id, index + 1) end
                        drawPostGame()
                    elseif event == "start" and v and v.host then
                        v.left = 0
                        v.endsAt = os.clock()
                    elseif event == "lobby" and Net.isHost() then
                        Post.cancel = true
                    elseif event:match("^tab:%d+$") then
                        if Post and Post.results and alive(Post.screen) then
                            Report.view.choose(Post.screen, tonumber(event:match("%d+")))
                            UI.polish.reflow(Post.screen, "postgame")
                        end
                    elseif event:match("^row:%d+$") then
                        Report.open(Post and Post.rowPlayers and Post.rowPlayers[tonumber(event:match("%d+"))])
                    elseif event:match("^reason:%d+$") and Post and Post.report and not Post.report.done then
                        local k = tonumber(event:match("%d+")) + 1
                        if Report.REASONS[k] then
                            Post.report.reason = k
                            Post.report.status = nil
                            Report.draw()
                        end
                    elseif event == "report_send" then
                        Report.send()
                    elseif event == "report_cancel" then
                        Report.close()
                    elseif event == "share_replay" then
                        Report.triggerReplayShare()
                    end
                end)
                if not okH then log("post-game event " .. event .. ": " .. tostring(err)) end
            end)
        end)
    end)
    return postHooked
end

local function openPostGame()
    if alive(Post.screen) then return Post.screen end
    -- The hook needs the class loaded. The host loads it before its own
    -- screen; a fireteam client's first sight of it is this vote.
    if not loadClass(POSTGAME_CLASS) then
        log("post-game: " .. POSTGAME_CLASS .. " is not installed (an older pakchunk984-MJOLNIRUI)")
        return nil
    end
    if not hookPostGame() then
        log("post-game: could not hook the screen's events")
        return nil
    end
    Post.screen = pushScreen(POSTGAME_CLASS)
    if not Post.screen then
        return nil, "stack"
    end
    pcall(function() Post.screen.Vote0:SetFocus() end)
    drawPostGame()
    return Post.screen
end

-- A vote can arrive while the guest's menu stack is still being built.
-- Retry that first push on the 250 ms poll for up to 1.5 s. Keep the
-- two-second interval for a covered screen or an unavailable widget.
function Report.showGuestVote()
    local v, now = Post.vote, os.clock()
    if alive(Post.screen) or now < (v.nextPush or 0) or Live.showing() then return end
    v.nextPush = now + 2
    Post.screen = nil
    local screen, reason = openPostGame()
    if screen then
        v.opened = true
        log("post-game: the vote is on screen")
    elseif reason == "stack" and not v.opened then
        if not v.retryUntil then
            v.retryUntil = now + 1.5
            log("post-game: waiting for the guest menu stack")
        end
        if now < v.retryUntil then v.nextPush = now + 0.25 end
    end
end

local function closePostGame()
    if Post and alive(Post.screen) then
        pcall(function() Post.screen:DeactivateWidget() end)
    end
end

--- The host: the vote's end. The most votes wins, the earlier option on a
--- tie; with no votes at all the rotation moves on to the second option.
local function decide()
    local v = Post.vote
    if v.chosen then return end
    local pick, best = nil, 0
    for i, c in ipairs(counts(v)) do
        if c > best then pick, best = i, c end
    end
    pick = v.split and v.mine or pick or (v.options[2] and 2 or 1)
    v.chosen = pick
    broadcastVote()
    drawPostGame()
    local o = v.options[pick]
    local map = mapByCode(o.code)
    local mode = modeById(map, o.mode)
    if not (map and mode) then
        log("post-game: " .. tostring(o.code) .. " / " .. tostring(o.mode) .. " is not installed")
        -- Everyone back to the lobby, the host with the reason: the vote's
        -- screen shows STARTING THE NEXT GAME to the end, and only the
        -- host's LOBBY, disabled once a game is chosen, ever closed it.
        Post.failed = L("post.start.missing", "Could not start: {map} is not installed on this PC",
            { map = Live.title(o.code) })
        Post.cancel = true
        return
    end
    Game.map, Game.mode = map, mode
    saveGame()
    log(string.format("post-game: the fireteam voted for %s (%s)", map.code, mode.id))
    -- A moment for the outcome to reach every screen before the countdown,
    -- and longer while anyone is deciding on or downloading the map
    -- (Live.waitingOn; the screen says so), up to Live.DOWNLOAD_WAIT.
    local deadline = os.time() + Live.DOWNLOAD_WAIT
    local function go()
        local waiting = Live.waitingOn(map.code)
        if waiting > 0 and os.time() < deadline then
            ExecuteInGameThreadWithDelay(1000, go)
            return
        end
        local removed = Live.removeLacking(map.code)
        ExecuteInGameThreadWithDelay(removed > 0 and 3000 or 0, function()
            local ok, err = startGame(map, mode)
            if not ok and Post and Post.vote == v then
                log("post-game: could not start " .. map.code .. ": " .. tostring(err))
                Post.failed = L("post.start.error", "Could not start: {error}", { error = tostring(err) })
                Post.cancel = true
            end
        end)
    end
    ExecuteInGameThreadWithDelay(2500, go)
end

--- Whether the standings written at `endedAt` are from a match the host left
--- by hand (Live.quitAt, set by the EndGame/EndCampaign and LeaveGame hooks in
--- initialize; cleared when the host starts a game). A host who leaves while
--- the final standings are up comes back to the frontend with them, unseen
--- (PC 1, 2026-11-07). The two-PC run saw a vote after a host's LeaveGame
--- with a joiner in the match, which started another match 20 s later with
--- nobody voting; alone, a leave mid-match writes no standings. Standings
--- written before the leave are the match it left (any earlier ones were
--- seen when the host came back from them); ones after it, within
--- QUIT_SECONDS. Any fresh standings use up a leave.
Live.QUIT_SECONDS = 30
function Live.quitEnded(endedAt)
    local at = Live.quitAt
    Live.quitAt = nil
    if not (at and endedAt) then return false end
    return endedAt <= at + Live.QUIT_SECONDS
end

--- The host, back from a match with fresh standings: the post-game screen
--- and a new vote; after the host's own Quit, the lobby (Live.quitEnded).
local function hostPostGame()
    if Post or not inFrontend() then return end
    if not Net.isHost() then
        -- A client's standings are for the host's vote. Seen here, so that a
        -- client back on its own menu soon after (its host left, a kick)
        -- gets no vote of its own: one whose host left mid-match opened a
        -- vote on the match before, which hid why it was there (one PC, two
        -- copies, 2026-11-07).
        local seen = readResults()
        if seen then seenResults = seen.endedAt end
        return
    end
    local r = readResults()
    if not r or not r.endedAt or r.endedAt == seenResults then return end
    local age = os.time() - r.endedAt
    if age < 0 or age > RESULTS_FRESH then return end
    if not UI.valid(liveMainMenu()) then return end
    seenResults = r.endedAt
    if Live.quitEnded(r.endedAt) then
        log("post-game: the host quit the match: the lobby, with no vote")
        openLobby()
        return
    end
    if not loadClass(POSTGAME_CLASS) then
        log("post-game screen not installed (an older pakchunk984-MJOLNIRUI): the lobby instead")
        openLobby()
        return
    end
    Post = { results = r }
    local options = voteOptions(r)
    if #options > 0 then
        -- The two local players choose together. No countdown, no automatic
        -- rotation, and START NOW defaults to a rematch.
        local split = UI.split.active()
        Post.vote = { id = tostring(r.endedAt) .. "-" .. tostring(math.random(1000, 9999)), options = options,
            ballots = {}, host = true, split = split, mine = split and 1 or nil,
            left = VOTE_SECONDS, endsAt = os.clock() + VOTE_SECONDS }
    end
    local screen, reason = openPostGame()
    if not screen then
        if reason == "stack" then log("post-game: could not push " .. POSTGAME_CLASS) end
        Post = nil
        openLobby()
        return
    end
    broadcastVote()
    log(string.format("post-game: %s, %d option(s) to vote on", tostring(r.winner), #options))
end

-- CU5 opens the native report from OpenWidgetByName (host AND client)
-- before our menu poll runs. Only claim the first frontend after our HUD
-- wrote these exact standings. The marker cannot survive a game restart.
-- The native "show previous report" action takes a different path.
do
    local FRONT = "/Game/Levels/UI/Frontend/BP_FrontendHUD.BP_FrontendHUD_C"
    local SUMMARY = "/Game/UI/Frontend/PGCR/Widgets/Summary/WBP_PGCR_Summary_Screen.WBP_PGCR_Summary_Screen_C"
    local KEY = "MJOLNIR.postgame"
    local CLIENT_MENU = "/Game/UI/Frontend/ClientLobby/WBP_ClientLobby.WBP_ClientLobby_C"
    local pending, late, incoming, bound = nil, nil, nil, {}
    local returned

    local function bind(path, fn)
        if UI.valid(bound[path]) then return end
        local func = StaticFindObject(path)
        if not UI.valid(func) then return end
        if pcall(RegisterHook, path, function(self)
            local ok, err = pcall(function() fn(self:get()) end)
            if not ok then log("post-game: " .. path .. ": " .. tostring(err)) end
        end) then bound[path] = func end
    end

    local function savedHeader()
        local mod = rawget(_G, "ModRef")
        if not mod then return end
        local ok, value = pcall(function() return mod:GetSharedVariable(KEY) end)
        if ok and type(value) == "string" and value ~= "" then return value, mod end
    end

    -- A player who joined during voting may have a perfectly fresh file
    -- from a different game. Prefer the ID the host shared during play.
    -- With an older peer or a missing ID, only accept this frontend's own
    -- HUD handoff. The vote can arrive on either side of claim().
    function Report.forVote(matchId)
        local handoff = returned
        returned = nil
        local r = readResults()
        if not r or not r.endedAt then return end
        local age = os.time() - r.endedAt
        if age < 0 or age > RESULTS_FRESH then return end
        if matchId and matchId ~= "" and r.matchId then
            if matchId == r.matchId then return r end
            return
        end
        if r.header == savedHeader() or
            (handoff and handoff.header == r.header and handoff.world == UI.worldAddress()) then return r end
    end

    local function claim(hud)
        local world = hud:GetWorld()
        if world:GetFName():ToString() ~= "Frontend" then return end
        local address = world:GetAddress()
        if returned and returned.world ~= address then returned = nil end
        if pending and pending.world == address and os.clock() < pending.untilAt then return pending end
        pending = nil
        local marker, mod = savedHeader()
        if not marker then return end
        mod:SetSharedVariable(KEY, "")
        local r = readResults()
        -- The guest's lobby poll can run before this HUD is initialized.
        -- seenResults prevents that guest starting a vote of its own. The
        -- one-use HUD marker independently owns the automatic CU5 return.
        if not r or marker ~= r.header or not r.endedAt then return end
        local age = os.time() - r.endedAt
        if not postHooked or age < 0 or age > RESULTS_FRESH then return end
        pending = { world = address, untilAt = os.clock() + 5 }
        if not (Post and Post.vote) then returned = { world = address, header = r.header } end
        incoming = pending
        return pending
    end

    -- CommonUI activates its own menu briefly before the vote arrives.
    -- Keep the background visible. Leave activation and focus alone, and
    -- schedule restoration first in case the vote never makes it here.
    local function onBaseMenu(screen)
        if not incoming or os.clock() >= incoming.untilAt then return end
        if screen:GetOwningPlayer():GetWorld():GetAddress() ~= incoming.world then return end
        incoming = nil
        local opacity = screen:GetRenderOpacity()
        if opacity <= 0 then return end
        ExecuteInGameThreadWithDelay(1750, function()
            pcall(function()
                if UI.valid(screen) and screen:GetRenderOpacity() == 0 then screen:SetRenderOpacity(opacity) end
            end)
        end)
        screen:SetRenderOpacity(0)
    end

    -- Both zero-argument Blueprint functions finish before the menu checks
    -- NewGameResultsAvailable. Acknowledge it in the same call stack, as the
    -- stock widget does. Leave the results and bPgcrAvailable alone.
    local function beforeMenu(hud)
        if not claim(hud) then return end
        local lib = StaticFindObject("/Script/Engine.Default__SubsystemBlueprintLibrary")
        local cls = StaticFindObject("/Script/Meteorite.GameResultsDataSubsystem")
        if not (UI.valid(lib) and UI.valid(cls)) then return end
        local sub = lib:GetGameInstanceSubsystem(hud, cls)
        if UI.valid(sub) and sub.NewGameResultsAvailable == true then
            sub:ClearNewGameResults()
            pending = nil
            log("post-game: acknowledged CU5 results before the menu opened")
        end
    end

    -- Results can arrive later through OnGameResultsReceived. Only the
    -- automatic push calls CreateGameResultsWidget. Allow for its async load,
    -- and never dismiss a different screen or one in a subsequent world.
    local function sameWorld(w)
        return alive(w) and w:GetOwningPlayer():GetWorld():GetAddress() == late.world
    end

    function Report.dismissAutomatic(screen)
        if not late then return end
        local current = UI.worldAddress()
        if os.clock() >= late.untilAt or (current and current ~= late.world) then
            late = nil
            return
        end
        -- A streamed frontend can briefly have no local controller.
        if not current then return true end
        -- CommonUI may restore the underlying vote on a later tick. Never
        -- pop a second screen while waiting for the first transition to end.
        if late.dismissed then
            if not Post or alive(Post.screen) then late = nil end
            return late ~= nil
        end
        screen = screen or UI.liveWidget("WBP_PGCR_Summary_Screen_C", sameWorld)
        if screen and sameWorld(screen) then
            late.dismissed, late.untilAt = true, os.clock() + 0.75
            screen:DeactivateWidget()
            log("post-game: dismissed a late automatic CU5 report")
            return true
        end
        return late ~= nil
    end

    local function automaticPush(hud)
        local request = claim(hud)
        if not request then return end
        pending = nil
        late = { world = request.world, untilAt = os.clock() + 2 }
        bind(SUMMARY .. ":BP_OnActivated", Report.dismissAutomatic)
        Report.dismissAutomatic()
    end

    function Report.watchFrontend()
        bind(FRONT .. ":InitializeDefaultLayout", beforeMenu)
        bind(FRONT .. ":CreateBackgroundWidget", beforeMenu)
        bind(FRONT .. ":CreateGameResultsWidget", automaticPush)
        bind(MAIN_MENU .. ":BP_OnActivated", onBaseMenu)
        bind(CLIENT_MENU .. ":BP_OnActivated", onBaseMenu)
    end

    function Report.prepareReturn()
        -- A restart can leave a recent file from the previous process.
        local old = readResults()
        if old and old.header ~= savedHeader() then seenResults = old.endedAt end
        -- Load the widget on startup, outside the return hooks.
        if loadClass(POSTGAME_CLASS) then hookPostGame() end
        pcall(Report.watchFrontend)
        pcall(NotifyOnNewObject, "/Script/Meteorite.MeteoriteFrontendHUD", function()
            pcall(Report.watchFrontend)
        end)
        pcall(NotifyOnNewObject, SUMMARY, function()
            if late then pcall(bind, SUMMARY .. ":BP_OnActivated", Report.dismissAutomatic) end
        end)
        for _, menu in ipairs({ MAIN_MENU, CLIENT_MENU }) do
            pcall(NotifyOnNewObject, menu, function()
                pcall(bind, menu .. ":BP_OnActivated", onBaseMenu)
            end)
        end
    end
end

--- Every 250 ms: the host's vote clock and broadcasts, and the end of the
--- post-game when its screen goes away or the world changes.
local function postTick()
    -- Fallback for streamed widgets whose class was still loading at the
    -- push. A temporary native overlay must not count as Back on our vote.
    local waiting = Report.dismissAutomatic()
    if not Post then return end
    if not inFrontend() then
        Post = nil
        return
    end
    local v = Post.vote
    if v and v.host then
        if Post.cancel or (not waiting and not alive(Post.screen) and not v.chosen) then
            -- LOBBY, or Back: no vote; the lobby to pick by hand. So does a
            -- chosen game that could not start, with why on the lobby's
            -- status line (decide).
            local failed = Post.failed
            if not v.split then Net.toClients("cancel", v.id) end
            closePostGame()
            Post = { dismissed = v.id }
            openLobby()
            if failed and alive(Lobby) then setText(Lobby.Status, failed) end
            return
        end
        if v.split then
            if not v.chosen and v.left == 0 then decide() end
        elseif not v.chosen then
            local t = os.clock()
            Report.hold(v, t - (v.lastTick or t))
            v.lastTick = t
            v.left = v.endsAt - t
            if v.left <= 0 then decide() end
        end
        if not v.split and os.clock() >= nextVoteBroadcast then
            nextVoteBroadcast = os.clock() + 1
            broadcastVote()
        end
    elseif v and not v.chosen then
        Report.showGuestVote()
    end
    drawPostGame()
end

Net.on("ballot", function(f, sender)
    local v = Post and Post.vote
    local choice = tonumber(f[2] or "")
    if not (v and v.host and v.id == f[1] and not v.chosen and choice and v.options[choice]) then return end
    v.ballots[sender or "?"] = choice
    if sender == localName() then v.mine = choice end
    broadcastVote()
    drawPostGame()
end)

Net.on("vote", function(f)
    if Net.isHost() or not inFrontend() then return end
    local id = f[1]
    if Post and Post.dismissed == id then return end
    Post = Post or {}
    if not (Post.vote and Post.vote.id == id) then
        Post.results = Report.forVote(f[10])
        Post.report, Post.rowPlayers = nil, nil
        Post.vote = { id = id }
    end
    local v = Post.vote
    v.left, v.leftAt = tonumber(f[2] or "") or 0, os.clock()
    v.options = decodeOptions(f[3])
    local n = {}
    for c in (f[4] or ""):gmatch("(%d+)") do n[#n + 1] = tonumber(c) end
    v.counts = n
    v.chosen = tonumber(f[5] or "")
    v.held = f[9] == "1"
    -- The next game is on a map this PC lacks: offer it now; the host waits
    -- for a download under way (decide).
    local next_ = v.chosen and v.options[v.chosen]
    if next_ then Live.hostIndex[next_.code] = tonumber(f[6] or "") or Live.hostIndex[next_.code] end
    local release, version = f[7] ~= "" and f[7] or nil, f[8] ~= "" and f[8] or nil
    if next_ then Live.hostRelease[next_.code] = release and { id = release, version = version } or nil end
    if next_ and not mapByCode(next_.code) then
        Live.offerHostMap(next_.code, false, function()
            return L("post.vote.won",
                "The fireteam voted for {map}. Download it to keep playing: the host waits for you.",
                { map = Live.title(next_.code) })
        end, release, version)
    elseif next_ and MapLive.differs(next_.code, release) then
        Live.offerHostMap(next_.code, false, nil, release, version)
    elseif next_ then
        MapLive.follow(next_.code, f[6])
    end
    if Live.showing() then return end
    Report.showGuestVote()
    drawPostGame()
end)

--- A player opened (1) or closed (0) the report panel: the host holds the
--- vote while anyone has it open.
Net.on("reporting", function(f, sender)
    local v = Post and Post.vote
    if not (v and v.host and sender) then return end
    v.holds = v.holds or {}
    v.holds[sender] = f[1] == "1" and os.clock() or nil
end)

Net.on("cancel", function(f)
    if Net.isHost() or not (Post and Post.vote and Post.vote.id == f[1]) then return end
    closePostGame()
    Post = { dismissed = f[1] }
    clientLobby.dismissed = false
end)

--- A fireteam client, while the host is in our lobby: our lobby in place of
--- the game's CLIENT LOBBY, showing the host's map and game type.
--- A fireteam client: the host's map `code`, which this PC lacks, offered
--- for download, once per map unless `again` (the lobby's DOWNLOAD MAP).
--- Once it is in, the lobby shows it like any other.
function Live.offerHostMap(code, again, reason, release, version)
    if not code then return end
    if release == "" then release = nil end
    local mine = MapLive.release(code)
    local update = mapByCode(code) ~= nil and MapLive.differs(code, release)
    if mapByCode(code) and not update then return end
    local key = code .. ":" .. tostring(release)
    if (Live.prompted[key] and not again) or Live.showing() == code then return end
    Live.prompted[key] = true
    Live.prompt(code, {
        reason = reason or function()
            if update then
                return L("lobby.download.version",
                    "The host runs {map} {version}; you have {mine}. Update to play: no restart.",
                    { map = Live.title(code), version = version or "?", mine = mine and mine.version or "?" })
            end
            return L("lobby.download.picked", "The host picked {map} for the next game. Download it to play.",
                { map = Live.title(code) })
        end,
        release = release,
        version = version,
        update = update,
        have = mine and mine.version,
        readyText = function() return L("lobby.download.back", "Back to the lobby.") end,
        onReady = function()
            local map = mapByCode(code)
            if map and Game.map and Game.map.code == code then
                Game.map = map
                Game.mode = modeById(map, Game.mode and Game.mode.id) or Game.mode
            end
            if alive(Lobby) then drawLobby() end
            if Post and alive(Post.screen) then drawPostGame() end
        end,
    })
end

--- Whether the lobby is under the Armory, or on its way there or back: for a
--- moment the stack still names a lobby that is no longer active.
function clientLobby.armoryUp()
    local ok, up = pcall(function()
        local top = UI.layout().ContentStack:GetActiveWidget()
        if not UI.valid(top) then return false end
        return top:GetClass():GetFName():ToString() == "WBP_MJOLNIRArmory_C"
            or (UI.valid(Lobby) and UI.addressOf(top) == UI.addressOf(Lobby))
    end)
    return ok and up
end

Net.on("lobby", function(f)
    if Net.isHost() or not inFrontend() then return end
    Live.peers = Live.progress.decode(f[8], Live.names, os.time())
    local map = mapByCode(f[1]) or { code = f[1], title = f[1], missing = true,
        description = L("lobby.map.absent", "This map is not installed on this PC.") }
    -- Fields 5 and 6: the hub release of the map the host runs, and its
    -- version. Another release here would not start with the host's.
    local release, version = f[5] ~= "" and f[5] or nil, f[6] ~= "" and f[6] or nil
    if not map.missing and MapLive.differs(map.code, release) then
        map.update = { release = release, version = version, have = (MapLive.release(map.code) or {}).version }
    end
    if map.missing or map.update then
        -- Asked once the lobby is on screen, which the game pushes first.
        ExecuteInGameThreadWithDelay(1500, function()
            if inFrontend() and Game.map and Game.map.code == f[1] and not (Post and alive(Post.screen)) then
                Live.offerHostMap(f[1], false, nil, release, version)
            end
        end)
    else
        -- Its scenario in this game, where the host has it in the campaign
        -- list, before the host's countdown needs it.
        MapLive.follow(map.code, f[4])
    end
    Live.hostIndex[f[1]] = tonumber(f[4] or "") or Live.hostIndex[f[1]]
    Live.hostRelease[f[1]] = release and { id = release, version = version } or Live.hostRelease[f[1]]
    local mode = modeById(map, f[2])
    if not mode then
        for _, m in ipairs(MODES) do
            if m.id == f[2] then mode = m end
        end
    end
    Game.map, Game.mode = map, mode
    -- Field 7: the host's teams (#516); a host from before them sends none.
    -- Handed to the native half here too: the lobby may not be up yet.
    if f[7] and UI.teams then
        UI.teams.follow(f[7])
        UI.applyTeam()
    elseif UI.teams then
        -- A host from before them: no list here, and no team asked of it,
        -- whatever the last fireteam's was.
        UI.teams.forget()
    end
    -- The exact game type, for the loader (the slot names only the engine).
    MODES.follow(LOADER_DIR, f[1], f[2], log)
    writeVariantSettings(f[3] or "")
    clientRules = f[3] or ""
    if Post and alive(Post.screen) then return end
    if alive(Lobby) then
        drawLobby()
        return
    end
    -- The game pushes its own CLIENT LOBBY over ours (on joining, and when
    -- the host's lobby data changes), so ours goes back on top; only our
    -- BACK button leaves it. A second or two between pushes. Never over
    -- the download screen, whose map this lobby is waiting for.
    if Live.showing() then return end
    -- Nor over the Armory, opened from this lobby: Back comes here, and the
    -- next message draws what changed.
    if clientLobby.armoryUp() then return end
    if clientLobby.dismissed or os.clock() - (clientLobby.at or -10) < 2 then return end
    clientLobby.at = os.clock()
    if not ourScreens() then
        log("client lobby: our screens are not installed")
        clientLobby.dismissed = true
        return
    end
    local screen = pushScreen(LOBBY_CLASS)
    if screen then
        adoptLobby(screen)
        log("client lobby: " .. tostring(f[1]) .. " / " .. tostring(f[2]) .. " from the host")
    else
        log("client lobby: could not push " .. LOBBY_CLASS)
        clientLobby.dismissed = true
    end
end)

--- The host: the lobby's map and game type to the fireteam, while the lobby
--- is up.
local function broadcastLobby()
    if not (alive(Lobby) and Game.map and Game.mode and inFrontend() and Net.isHost()) then return end
    -- The third field is the host's game settings line; a host from before
    -- them sends none, which a client takes as "the variant's own rules".
    -- The fourth is the map's index in the host's campaign list, which every
    -- client's must match for the map to start (MapLive.follow).
    -- The fifth and sixth: the hub release of the map, and its version, which
    -- a client with another release updates to (Live.offerHostMap).
    -- The seventh: who is on which team (team_picker.lua, #516).
    -- Optional eighth: current map transfers for the roster. Omit when idle.
    local index = MapLive.register(Game.map.code) and MapLive.place(Game.map.code)
    local release = MapLive.release(Game.map.code) or {}
    Net.toClients("lobby", Game.map.code, Game.mode.id, Settings.variantLine(), index or "", release.id or "",
        release.version or "", UI.teams and UI.teams.encoded() or "", Live.transfers)
end

--- Hand this machine's lobby team to the native half (team_picker.lua): its own
--- team from the list, none without one. Whatever the lobby's game type: the
--- native half sends it only into a match its start called a team game
--- (team_game.txt), as a lobby message naming the last game type can come
--- just after a start. `force` at a start: the native half drops the team
--- once a match runs.
function UI.applyTeam(force)
    if not UI.teams then return end
    local ok, mine = pcall(function() return UI.playerController().PlayerState:GetPlayerName():ToString() end)
    -- A desired team is per machine. Asking for Red here puts *both*
    -- controllers on Red. With no request the two local seats alternate.
    UI.teams.apply(ok and mine or nil, not UI.split.active() and UI.teams.active(Net.isHost()), force)
end

--- This machine's player changes team in the lobby (the card's JOIN): the
--- host moves itself, a client asks the host. true when done or asked.
function UI.joinTeam(team)
    if not UI.teams or UI.split.active() then return false end
    if not Net.isHost() then
        Net.toHost("team", team)
        return true
    end
    local ok, mine = pcall(function() return UI.playerController().PlayerState:GetPlayerName():ToString() end)
    return ok and UI.moveTeam(mine, team)
end

--- The host puts `name` on `team` (0 red, 1 blue) and tells the fireteam.
function UI.moveTeam(name, team)
    if UI.split.active() or not (UI.teams and Net.isHost() and Game.mode and Game.mode.teams) then return false end
    if UI.teams.choose(name, team) then
        log(string.format("teams: %s is on %s", tostring(name), team == 1 and "blue" or "red"))
        if alive(Lobby) then drawLobby() end
        pcall(broadcastLobby)
    end
    return true
end

-- A fireteam client asking for a team; the team is always the sender's own.
Net.on("team", function(f, sender)
    local team = tonumber(f[1] or "")
    if not Net.isHost() or not inFrontend() or (team ~= 0 and team ~= 1) then return end
    UI.moveTeam(sender, team)
end)

local function watchPostGame()
    local function poll()
        local started = os.clock()
        local ok, err = pcall(postTick)
        if not ok then log("post-game: " .. tostring(err)) end
        UI.reportSlow("post-game", started)
        ExecuteInGameThreadWithDelay(250, poll)
    end
    ExecuteInGameThreadWithDelay(250, poll)
end

-------------------------------------------------------------------------------
-- The fireteam cap
-------------------------------------------------------------------------------
--
-- The game's co-op fireteam stops at four, in layers
-- (docs/fireteam_join_and_cap.md). The native half (native/lobby,
-- mjolnir_fireteam_open) raises the PlayFab lobby's size, the PlayFab Party
-- network's user and device limits and the Steam presence session's
-- connections as the host creates them. Unreal's GameSession is rebuilt at
-- MaxPlayers 4 with every level, so the poll holds it up, and squadpanel.lua
-- lists the players past four on the game's FIRETEAM panel. A match freezes
-- with more than two local players on one PC, so the extra players have to
-- be separate machines. The host's MAX PLAYERS (setMaxPlayers) narrows the
-- lobby and the GameSession below FIRETEAM_SIZE.

local function openFireteam()
    local native = MOD_DIR .. "\\native\\"
    Games.put("fireteam_request.txt", tostring(FIRETEAM_SIZE))
    local open = package and package.loadlib and package.loadlib(native .. "mjolnir_lobby.dll", "mjolnir_fireteam_open")
    if not open then
        log("fireteam: the native half is not installed; the fireteam stays at four")
        return
    end
    open()
    log("fireteam: up to " .. FIRETEAM_SIZE .. " players (native\\fireteam.log has the details)")
    -- The last MAX PLAYERS, in place before the game creates its lobby.
    local saved = tonumber((readFile(MAX_PLAYERS_FILE) or ""):match("%d+") or "")
    if saved then Game.maxPlayers = math.max(MIN_PLAYERS, math.min(FIRETEAM_SIZE, saved)) end
    log("max players: " .. Game.maxPlayers .. " (" .. applyMaxPlayers() .. ")")
end

--- The session of the world's game mode, which exists only on the host (a
--- client has none to hold), held at the host's MAX PLAYERS.
local function holdFireteamSize()
    local session = UI.playerController():GetWorld().AuthorityGameMode.GameSession
    local size = UI.split.active() and 2 or Game.maxPlayers
    if session:IsValid() and session.MaxPlayers ~= size then session.MaxPlayers = size end
end

--- The FIRETEAM panel's size: the host's MAX PLAYERS; a client does not know
--- its host's, so it shows the ceiling.
local function fireteamSize()
    if UI.split.active() then return 2 end
    return Net.isHost() and Game.maxPlayers or FIRETEAM_SIZE
end

--- The fireteam as the squad panel sees it, and the world, logged whenever
--- either changes: the record of what a match end does to a fireteam
--- (docs/two_pc_test.md, Phase 3).
local lastFireteam = nil
local function watchFireteam()
    local vm = FindFirstOf("MeteoriteSquadLobbyViewModel")
    local members = {}
    local count = -1
    if UI.valid(vm) then
        pcall(function() count = vm:GetNumSquadMembers() end)
        pcall(function()
            vm.SquadMembers:ForEach(function(_, e)
                local item = e:get()
                if item.FireteamRowType == 0 then
                    members[#members + 1] = item.EntryName:ToString()
                end
            end)
        end)
    end
    local world = "?"
    pcall(function() world = UI.playerController():GetWorld():GetFName():ToString() end)
    local state = string.format("%s | fireteam %d [%s]", world, count, table.concat(members, ", "))
    if state ~= lastFireteam then
        lastFireteam = state
        log("fireteam: " .. state)
    end
end

local menuHook = false

--- Keeps the lobby's player list current, and runs the fallback whenever a
--- main menu is up without its own MULTIPLAYER button. The poll reschedules
--- itself on the game thread: LoopAsync handing work to ExecuteInGameThread
--- can deadlock on the game thread's lock (it froze the game in
--- MJOLNIRLevelLoader, 2026-10-01).
---
--- Only the fireteam size is held during a match. The rest is the frontend's,
--- and its widget and view-model lookups each walk every object in the game:
--- run in a match, seven walks of ~20 ms each froze a converted map for
--- 140 ms every 1.5 s (2026-10-02).
local function watchMainMenu()
    local function poll()
        local started = os.clock()
        local ok, err = pcall(function()
            pcall(holdFireteamSize)
            -- Test copies only. A few property reads, so in a match too: it
            -- has to see this game be a client there to know the frontend
            -- after is wrong.
            local watched, notWatched = pcall(Live.watchStranded)
            if not watched then log("stranded watch: " .. tostring(notWatched)) end
            local frontend = inFrontend()
            if Pick.theater.browser then pcall(Pick.theater.browser.updatePlayback, frontend) end
            UI.split.sync(frontend)
            if not frontend then
                pcall(Live.logPings)
                return
            end
            L.refresh()
            -- Retried until they are in: without them the lobby shows but
            -- does nothing. Both return at once when already done.
            pcall(watchNewLobbies)
            pcall(Report.watchFrontend)
            if Lobby then pcall(hookScreenEvents) end
            refreshLobby()
            pcall(tickFind)
            pcall(watchFireteam)
            SquadPanel.hook(fireteamSize)
            pcall(SquadPanel.refresh, fireteamSize())
            pcall(hostPostGame)
            pcall(broadcastLobby)
            local shown, whyNot = pcall(Live.showNotice)
            if not shown then log("notice: " .. tostring(whyNot)) end
            local menu = liveMainMenu()
            -- Signed in once a main menu has been up (it comes after "press
            -- start"); still so behind our screens, which may hide it. Only
            -- then a join from a link (a file read when there is none).
            entry.signedIn = UI.startupReady()
            if entry.signedIn then
                local picked, why = pcall(pickUpJoin, hookScreenEvents)
                if not picked then log("join link: " .. tostring(why)) end
                -- Show updates and active single-player mods over
                -- the main menu (Scripts/outdated.lua).
                local checked, err = pcall(Outdated.tick, menu)
                if not checked then log("update check: " .. tostring(err)) end
            end
            if not UI.valid(menu) then return end
            if not UI.shaderLockHooked then
                local hooked = false
                for _, fn in ipairs({ ":UpdateButtonsEnabled", ":OnPSOInstallComplete" }) do
                    if pcall(function()
                        RegisterHook(MAIN_MENU .. fn, function()
                            ExecuteInGameThreadWithDelay(10, function() UI.syncMainMenuShaderLock(liveMainMenu()) end)
                        end)
                    end) then
                        hooked = true
                    end
                end
                UI.shaderLockHooked = hooked
            end
            if not menuHook then
                menuHook = pcall(function()
                    RegisterHook(MAIN_MENU .. ":BP_OnActivated", function()
                        ExecuteInGameThreadWithDelay(60, function()
                            pcall(hostPostGame)
                            local current = liveMainMenu()
                            if not UI.valid(current) then return end
                            if not nativeEntry(current) then injectMainMenu() end
                            UI.syncMainMenuShaderLock(current)
                        end)
                    end)
                end)
            end
            if nativeEntry(menu) then
                if nativeSeen ~= UI.addressOf(menu) then
                    nativeSeen = UI.addressOf(menu)
                    UI.label({ widget = menu.MultiplayerButton }, L("lobby.multiplayer", "MULTIPLAYER"))
                    log("MULTIPLAYER is on the main menu (its own button)")
                end
            elseif entry.menu ~= UI.addressOf(menu) or not (entry.button and UI.valid(entry.button.widget)) then
                injectMainMenu()
            end
            UI.syncMainMenuShaderLock(menu)
        end)
        if not ok then log("main menu watch: " .. tostring(err)) end
        UI.reportSlow("main menu watch", started)
        ExecuteInGameThreadWithDelay(1500, poll)
    end
    ExecuteInGameThreadWithDelay(1500, poll)
end

-------------------------------------------------------------------------------
-- Host menu (HOST MENU on the pause menu, or `mjolnir_host` at the console):
-- during a match the host can end it, take the fireteam back to the lobby,
-- and kick or ban players.
-------------------------------------------------------------------------------
--
-- END GAME ends the match through the game engine (native
-- mjolnir_sim_end_game), so the results and the post-game vote follow as
-- after any match. RETURN TO LOBBY travels the fireteam back to the frontend
-- (the travel MJOLNIRHud makes after a match) and opens the lobby there.
-- KICK sends the player back to their main menu (the engine's own client RPC
-- ClientReturnToMainMenuWithTextReason, so their game leaves the session
-- itself). BAN kicks and remembers the name in bans.json; a banned name that
-- joins again is sent back as soon as it appears among the players.

local BANS_FILE = MOD_DIR .. "\\bans.json"

--- Call one of native\mjolnir_lobby.dll's exports; true when it ran.
local function native_(name)
    local fn = package and package.loadlib and package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", name)
    if not fn then return false end
    return (pcall(fn))
end
local HOST_TRAVEL = "servertravel /Game/Levels/UI/Frontend/Frontend"
local Bans = nil            -- { [lowercase name] = { name, at } }
local lobbyOnReturn = false -- RETURN TO LOBBY: open the lobby once the frontend is up
local hostMenuOpen = nil    -- the HOST MENU screen while it is up
local hostLayout = nil      -- the UI layout the pause menu is on (a match runs two)

local function loadBans()
    if Bans then return Bans end
    Bans = {}
    local raw = readFile(BANS_FILE)
    local ok, t = pcall(function() return raw and Json.decode(raw) end)
    if ok and type(t) == "table" then
        for _, b in ipairs(t) do
            if type(b) == "table" and type(b.name) == "string" then
                Bans[string.lower(b.name)] = { name = b.name, at = b.at }
            end
        end
    end
    return Bans
end

local function saveBans()
    local list = {}
    for _, b in pairs(loadBans()) do
        list[#list + 1] = string.format('{"name":%q,"at":%d}', b.name, tonumber(b.at) or 0)
    end
    local f = io.open(BANS_FILE, "w")
    if f then
        f:write("[" .. table.concat(list, ",") .. "]\n")
        f:close()
    end
end

--- The other players: { name, pc } for each remote controller with a
--- connection and a player state, from Net.clients, which keeps its walk of
--- the controllers until someone joins or leaves: the host watch asks every
--- 5 s once a ban exists. (GameState.PlayerArray with PlayerState:GetOwner()
--- crashed the host inside UE4SS's function call, 2026-10-03.)
local function remotePlayers()
    local out = {}
    for _, pc in ipairs(Net.clients()) do
        local ok, name = pcall(function() return pc.PlayerState:GetPlayerName():ToString() end)
        out[#out + 1] = { name = ok and name or "player", pc = pc }
    end
    table.sort(out, function(a, b) return a.name < b.name end)
    return out
end

--- All launch paths (including a post-game vote) come through startGame.
function Live.startBlock()
    local players = remotePlayers()
    if #players == 0 and not Games.isPublic() then return nil end
    local reason = Outdated.mpBlock()
    if reason then return reason end
    return (Live.checkMembers(players, os.time()))
end

--- Send a player back to their main menu: a kick message over the lobby's
--- channel (Scripts/net.lua), on which their own game leaves the match and
--- shows `why`. `code`: a map they lack, which they are offered there.
local function kick(player, why, code, reason, detail)
    -- The HUD needs only the category for its transition. The lobby can
    -- additionally explain the specific reason in the guest's own language.
    local kind = "removed"
    if why == "You were kicked by the host." then kind, reason = "kicked", "host_kicked"
    elseif why == "You were banned by the host." then kind, reason = "banned", "host_banned"
    elseif why == "You are banned from this host's games." then kind, reason = "banned", "host_ban_list"
    elseif reason == "matchmaking_ban" then kind = "banned" end
    local ok = Net.toClient(player.pc, "kick", why, code or "", kind, reason or "", detail or "")
    log(string.format("host: %s %s (%s)", ok and "sent back" or "could not send back", player.name, why))
    return ok
end

-- The lobby's teams (#516). The native half sends this machine's team to the
-- host as the match's session forms (mjolnir_team_want).
UI.teams = (function(ok, m)
    if not ok or type(m) ~= "table" or type(m.new) ~= "function" then
        log("team_picker.lua did not load: " .. tostring(m))
        return nil
    end
    Live.names = m
    return m.new({
        log = log,
        want = function(team)
            if UI.teamWant == nil then
                UI.teamWant = package and package.loadlib and
                    package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_team_want") or false
            end
            if not UI.teamWant then return "no native export" end
            local okW, state = pcall(UI.teamWant, team)
            return okW and tostring(state) or ("failed: " .. tostring(state))
        end,
    })
end)(pcall(dofile, MOD_DIR .. "\\Scripts\\team_picker.lua")) or false

--- The Armory outside the MJOLNIR panel (the pause menu's tools, your own
--- player card). The panel hands over a request only at the main menu, so
--- these use MJOLNIRArmory's console command, and its entry in the panel for
--- whether the mod is there and what to call it.
UI.armory = (function(ok, menu)
    return {
        label = function() return ok and menu.label and menu.label("MJOLNIRArmory.open") or nil end,
        open = function()
            -- After the click, and the card's going away.
            ExecuteInGameThreadWithDelay(60, function()
                local pc = UI.playerController()
                if UI.valid(pc) then UI.command(pc, "mjolnir_armory open") end
            end)
        end,
    }
end)(pcall(dofile, MOD_DIR .. "\\Scripts\\menu_api.lua"))

function UI.command(pc, cmd)
    StaticFindObject("/Script/Engine.Default__KismetSystemLibrary"):ExecuteConsoleCommand(pc:GetWorld(), cmd, pc)
end

Pick.playerCard = UI.guarded((function(ok, m)
    if not ok then log("player_card.lua did not load: " .. tostring(m)) end
    return ok and type(m) == "table" and m.new and m.new({
        playerText = UI.playerText,
        voiceBlocks = UI.voiceBlocks,
        progress = Live.progress,
        reflow = UI.polish.reflow,
        valid = UI.valid,
        alive = alive,
        log = log,
        getLobby = function() return Lobby end,
        isHost = Net.isHost,
        -- A team game's lobby with a list (#516): the player's team there.
        teamOf = function(name)
            local mode = Game.mode
            return mode and mode.teams and not UI.split.active() and UI.teams and UI.teams.active(Net.isHost()) and UI.teams.group(name)
                or nil
        end,
        armory = UI.armory.label,
        openArmory = UI.armory.open,
        joinTeam = function(team) return UI.joinTeam(team) end,
        moveTeam = function(name, team) return UI.moveTeam(name, team) end,
        showAvatar = Report.showAvatar,
        launchUrl = Pick.launch,
        hubCall = Games.call,
        explain = Games.explain,
        remotePlayers = remotePlayers,
        kick = kick,
        ban = function(player, rp)
            if not (player and player.name) then return false end
            loadBans()[string.lower(player.name)] = { name = player.name, at = os.time() }
            saveBans()
            if rp then return kick(rp, "You were banned by the host.") end
            return true
        end,
        delay = ExecuteInGameThreadWithDelay,
        onOpenCard = function(widget)
            if UI.polish and UI.polish.previewPop then UI.polish.previewPop(widget) end
        end,
        onRightClickOpen = function()
            if UI.polish and UI.polish.sound then UI.polish.sound("Open") end
        end,
    }) or nil
end)(pcall(dofile, MOD_DIR .. "\\Scripts\\player_card.lua")))

-- Navigation delivers the press on the game thread, after checking the
-- active screen. A deferred draw may already have replaced the lobby.
function UI.rightClick(screen)
    local id = UI.valid(Lobby) and UI.addressOf(Lobby)
    if id and id == UI.addressOf(screen) then
        return Pick.playerCard.onRightClick()
    end
end

--- The lobby's share row and FIND GAMES' JOIN WITH CODE (share.lua), behind
--- UI.guarded like the player card: a failure there is logged once and the
--- screens carry on without it.
Pick.share = UI.guarded((function(ok, m)
    if not ok then log("share.lua did not load: " .. tostring(m)) end
    return ok and type(m) == "table" and m.new and m.new({
        games = Games,
        valid = UI.valid,
        alive = alive,
        has = Pick.has,
        setText = setText,
        setShown = setShown,
        getLobby = function() return Lobby end,
        getFind = function() return Find end,
        clock = os.clock,
        log = log,
        lobbyNote = function(text)
            if not alive(Lobby) then return end
            setText(Lobby.Status, text)
            -- The listing's own line comes back with the lobby's next draw
            -- after a few seconds.
            ExecuteInGameThreadWithDelay(6000, function() listingStatus = nil end)
        end,
        findNote = Pick.find.note,
        found = Found,
        show = Pick.find.show,
        join = Pick.find.join,
        sound = function(cue) if UI.polish and UI.polish.sound then UI.polish.sound(cue) end end,
    }) or nil
end)(pcall(dofile, MOD_DIR .. "\\Scripts\\share.lua")))

--- The host, starting `code`: send every guest without it back to their own
--- menu (Live.lacking and those still deciding or downloading), since one
--- left in the fireteam holds everyone's start. How many were sent back.
function Live.removeLacking(code)
    local out = {}
    for _, name in ipairs(Live.lacking(code)) do out[name] = true end
    for name, st in pairs(Live.states) do
        if st.code == code and (st.stage == "prompt" or st.stage == "download" or st.stage == "start"
            or st.stage == "installing") then
            out[name] = true
        end
    end
    local removed = 0
    local title = Live.title(code)
    for _, p in ipairs(remotePlayers()) do
        if out[p.name] then
            if kick(p, "You don't have " .. title .. ", so the host started the game without you. "
                .. "Download it here (no restart), then join the host again.", code, "missing_map", title) then
                removed = removed + 1
            end
            Live.states[p.name] = nil
        end
    end
    return removed
end

--- RETURN TO LOBBY: the fireteam travels back to the frontend with the host
--- (as after a match), and the host's lobby opens there.
local function returnToLobby()
    lobbyOnReturn = true
    -- A host alone whose match went offline has no online lobby, and the
    -- travel below keeps it that way: only the game's own exit, SAVE AND
    -- EXIT's EndGame (CU5) / EndCampaign (CU4), makes it create another (PC 1, 2026-11-08).
    if #remotePlayers() == 0 and not Games.online() then
        local left = pcall(function()
            local sub = FindFirstOf("BlamGameFlowSubsystem")
            if sub and sub:IsValid() then
                sub:EndGame()
                return
            end
            FindFirstOf("BlamCampaignFlowGameSubsystem"):EndCampaign()
        end)
        if left then
            log("host: no online lobby: back through the game's own exit, which makes one")
            return
        end
    end
    pcall(function()
        local pc = UI.playerController()
        StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
            :ExecuteConsoleCommand(pc:GetWorld(), HOST_TRAVEL, pc)
    end)
    log("host: returning the fireteam to the lobby")
end

local function closeHostMenu()
    if hostMenuOpen then UI.pop(hostMenuOpen) end
    hostMenuOpen = nil
end

local openHostMenu

local function playerScreen(player)
    UI.push({
        layout = hostLayout,
        title = L.upper(player.name),
        subtitle = L("lobby.manage.player", "PLAYER"),
        description = L("lobby.manage.help",
            "Kick sends them back to their main menu. Ban does the same and keeps them out of your games."),
        buttons = {
            { label = L("lobby.manage.kick", "KICK"),
                description = L("lobby.manage.kick_hint", "Send {player} back to their main menu.", { player = player.name }),
                onClick = function()
                    kick(player, "You were kicked by the host.")
                    closeHostMenu()
                end },
            { label = L("lobby.manage.ban", "BAN"),
                description = L("lobby.manage.ban_hint", "Kick {player} and keep them out of your games.",
                    { player = player.name }),
                onClick = function()
                    loadBans()[string.lower(player.name)] = { name = player.name, at = os.time() }
                    saveBans()
                    kick(player, "You were banned by the host.")
                    closeHostMenu()
                end },
        },
    })
end

local function playersScreen()
    local players = remotePlayers()
    local buttons = {}
    for _, p in ipairs(players) do
        buttons[#buttons + 1] = { label = L.upper(p.name),
            description = L("lobby.manage.player_hint", "Kick or ban {player}.", { player = p.name }),
            onClick = function() playerScreen(p) end }
    end
    UI.push({
        layout = hostLayout,
        title = L("lobby.sort.players", "PLAYERS"),
        subtitle = L.plural("lobby.manage.others", #players, "{count} OTHER PLAYER", "{count} OTHER PLAYERS"),
        description = #players == 0 and L("lobby.manage.alone", "Nobody else is in the match.")
            or L("lobby.manage.pick", "Pick a player to kick or ban."),
        buttons = buttons,
    })
end

local function bansScreen()
    local buttons = {}
    for key, b in pairs(loadBans()) do
        buttons[#buttons + 1] = { label = L.upper(b.name),
            description = L("lobby.manage.unban_hint", "Let {player} join again.", { player = b.name }),
            onClick = function()
                loadBans()[key] = nil
                saveBans()
                log("host: unbanned " .. b.name)
                closeHostMenu()
            end }
    end
    table.sort(buttons, function(a, b) return a.label < b.label end)
    UI.push({
        layout = hostLayout,
        title = L("lobby.manage.banned", "BANNED PLAYERS"),
        subtitle = L.plural("lobby.manage.banned_count", #buttons, "{count} BANNED", "{count} BANNED"),
        description = #buttons == 0 and L("lobby.manage.none", "Nobody is banned.")
            or L("lobby.manage.unblock", "Pick a name to unban it."),
        buttons = buttons,
    })
end

openHostMenu = function()
    if not Net.isHost() then
        log("host menu: only the host has one")
        return
    end
    if inFrontend() then
        log("host menu: in the lobby already")
        return
    end
    local title = Game.map and (titleOf(Game.map) .. "  /  " .. modeName(Game.mode and Game.mode.id))
        or L("lobby.manage.match", "MATCH")
    -- PUBLIC / PRIVATE mid-match (not FORGE, which is never public): the
    -- listing follows at once, and so does whether anyone new can join.
    local listing = nil
    if not (Game.mode and Game.mode.forge) and not UI.split.active() then
        local public = Games.isPublic()
        local status = Games.status() or ""
        listing = { label = public and L("lobby.manage.private", "MAKE PRIVATE") or L("lobby.manage.public", "MAKE PUBLIC"),
            description = (public and L("lobby.manage.withdraw",
                "Take this match out of FIND GAMES. Everyone here stays; nobody new can join.")
                or L("lobby.manage.list", "List this match in FIND GAMES, so anyone can join it now."))
                .. (status ~= "" and ("\n\n" .. L("lobby.manage.current", "Now: {status}", { status = status })) or ""),
            onClick = function()
                local ok, why = Games.setPublic(not public)
                if ok == false then
                    if hostMenuOpen then UI.describe(hostMenuOpen, why) end
                    log("host: listing refused: " .. tostring(why))
                    return
                end
                closeHostMenu()
                log("host: made the match " .. (public and "private" or "public"))
            end }
    end
    local buttons = {
        { label = L("lobby.manage.end", "END GAME"),
            description = L("lobby.manage.end_hint",
                "End the match now. Everyone sees the results and votes on the next game."),
            onClick = function()
                closeHostMenu()
                -- The podium (MJOLNIRHud) would be behind the pause menu.
                if UI.pauseTools then UI.pauseTools.resume(L("lobby.manage.end", "END GAME")) end
                native_("mjolnir_sim_end_game")
            end },
        { label = L("lobby.manage.return", "RETURN TO LOBBY"),
            description = L("lobby.manage.return_hint", "Take everyone back to the lobby to change the map or game type."),
            onClick = function()
                closeHostMenu()
                returnToLobby()
            end },
        { label = L("lobby.sort.players", "PLAYERS"),
            description = L("lobby.manage.moderate", "Kick or ban a player."),
            onClick = playersScreen },
        { label = L("lobby.manage.banned", "BANNED PLAYERS"),
            description = L("lobby.manage.unban", "Unban a player."),
            onClick = bansScreen },
    }
    if listing then table.insert(buttons, 3, listing) end
    -- The game's share link (a public game's, or a private one's whose host
    -- made a join code in the lobby), to bring more players in mid-match.
    local copyLabel = Pick.share and Pick.share.copyLabel() or nil
    if type(copyLabel) == "string" then
        table.insert(buttons, listing and 4 or 3, { label = copyLabel,
            description = L("lobby.manage.copy",
                "Copy this match's link to the clipboard. Paste it into Discord, and players join through it. A private match's link works only for the players you give it to."),
            onClick = function()
                closeHostMenu()
                local done = Pick.share.copyNow()
                Games.notice(done and L("lobby.manage.copied", "Link copied. Paste it into Discord.")
                    or L("lobby.manage.copy_failed", "Could not copy the link."))
            end })
    end
    hostMenuOpen = UI.push({
        layout = hostLayout,
        title = L("lobby.manage.menu", "HOST MENU"),
        subtitle = L.upper(title),
        description = L("lobby.manage.summary",
            "Your match: end it, take everyone back to the lobby, list it publicly, or manage players."),
        buttons = buttons,
    })
end


--- The pause menu in one of our multiplayer matches (MJOLNIRLevelLoader's
--- running.txt names it): RELOAD CHECKPOINT and RESTART MISSION are campaign
--- actions, so they go; the host gets HOST MENU in the first one's place.
local PAUSE_MENU = "/Game/UI/InGame/PauseMenu/WBP_PauseMenu.WBP_PauseMenu_C"
local pauseHooked = false
local pauseEntry = { menu = nil, button = nil }

local function inMultiplayerMatch()
    return not inFrontend() and readFile(LOADER_DIR .. "\\running.txt") ~= nil
end

local function fixPauseMenu(menu)
    if not UI.valid(menu) then return end
    if not inFrontend() and readFile(LOADER_DIR .. "\\theater_running.txt") ~= nil then
        local title = (readFile(LOADER_DIR .. "\\theater_running.txt") or ""):match("^[^\t]*\t[^\t]*\t([^\r\n]+)")
        setText(menu.HeaderText, L("lobby.theater.header", "{title}  —  THEATER", { title = title
            or L("lobby.theater.film", "SAVED FILM") }))
        setShown(menu.RestartMissionButton, false)
        setShown(menu.ReloadCheckpointButton, false)
        pcall(function()
            if UI.valid(menu.SaveQuitButton) then
                UI.label({ widget = menu.SaveQuitButton }, L("lobby.theater.leave", "LEAVE THEATER"))
            end
        end)
        pcall(function()
            if UI.valid(menu.QuitButton) then
                UI.label({ widget = menu.QuitButton }, L("lobby.theater.leave", "LEAVE THEATER"))
            end
        end)
        return
    end
    if not inMultiplayerMatch() then return end
    -- The header is the mission's title, and every converted map is a
    -- mission clone (B40's "Assault on the Control Room"): name the map.
    local title = (readFile(LOADER_DIR .. "\\running.txt") or ""):match("^[^\t]*\t[^\t]*\t([^\r\n]+)")
    if title then setText(menu.HeaderText, title) end
    pcall(function() hostLayout = menu:GetOuter():GetOuter() end)
    setShown(menu.RestartMissionButton, false)
    if UI.pauseTools then
        local added, why = pcall(UI.pauseTools.adopt, menu)
        if not added then log("pause tools: " .. tostring(why)) end
    end
    if not Net.isHost() then
        setShown(menu.ReloadCheckpointButton, false)
        return
    end
    if pauseEntry.menu == UI.addressOf(menu) and pauseEntry.button and UI.valid(pauseEntry.button.widget) then
        UI.label(pauseEntry.button, L("lobby.manage.menu", "HOST MENU"))
        return
    end
    local container = menu.PauseButtonContainer
    local reload = UI.addressOf(menu.ReloadCheckpointButton)
    local index
    local count = 0
    pcall(function() count = container:GetChildrenCount() end)
    for i = 0, count - 1 do
        local ok, child = pcall(function() return container:GetChildAt(i) end)
        if ok and UI.addressOf(child) == reload then index = i end
    end
    local button, err = UI.button(menu, L("lobby.manage.menu", "HOST MENU"), openHostMenu)
    if not button then
        log("pause menu: " .. tostring(err))
        return
    end
    local ok = pcall(function()
        if index then
            container:ReplaceButtonContainerChildAt(index, button.widget)
        else
            container:AddChildToButtonContainer(button.widget)
        end
    end)
    if not ok then
        log("pause menu: could not add HOST MENU")
        return
    end
    pauseEntry.menu, pauseEntry.button = UI.addressOf(menu), button
    ExecuteInGameThreadWithDelay(60, function()
        UI.label(button, L("lobby.manage.menu", "HOST MENU"))
        pcall(function() button.widget:SetVisibility(0) end)
    end)
    log("pause menu: HOST MENU added")
end

--- Hook the pause menu's activation once its class is loaded (it loads with
--- the first match; loading it here gets the first pause too).
local function hookPauseMenu()
    if pauseHooked then return end
    if not UI.ensureClass(PAUSE_MENU) then return end
    pauseHooked = pcall(function()
        RegisterHook(PAUSE_MENU .. ":BP_OnActivated", function(self)
            local menu = self:get()
            ExecuteInGameThreadWithDelay(60, function() fixPauseMenu(menu) end)
        end)
    end)
    if pauseHooked then log("pause menu: hooked") end
end

--- The host: what this match runs, to each player in it. One who came in
--- during the countdown or the match had no "starting" message, and saved
--- their film with the settings of an earlier game. The loader's own note of
--- this machine's match is what goes out (match_stamp.lua). By controller,
--- so a player who drops out and comes back hears it again, and for their
--- first minute: a late joiner's loader clears the note as it switches to
--- the match, which can come after the first message.
Live.RULES_TIMES = 12
function Live.tellRules(players)
    local code, mode, line
    if not inFrontend() then
        code, mode, line = (readFile(LOADER_DIR .. "\\match_stamp.txt") or ""):match("^([^\t\r\n]+)\t([^\t\r\n]+)\t([^\r\n]*)")
    end
    local told = {}
    for _, p in ipairs(code and players or {}) do
        local ok, key = pcall(function() return tostring(p.pc:GetAddress()) end)
        if ok then
            local n = Live.toldRules[key] or 0
            if n < Live.RULES_TIMES and Net.toClient(p.pc, "rules", code, mode, line) then n = n + 1 end
            told[key] = n
        end
    end
    Live.toldRules = told
end

--- Each 5 s on the host: send banned names back, and open the lobby after
--- RETURN TO LOBBY once the frontend's main menu is up.
local function watchHost()
    local function poll()
        local started = os.clock()
        pcall(function()
            if not pauseHooked and not inFrontend() then hookPauseMenu() end
            if not Net.isHost() then return end
            if lobbyOnReturn and inFrontend() and UI.valid(liveMainMenu()) then
                lobbyOnReturn = false
                openLobby()
            end
            local bans = loadBans()
            if next(bans) then
                for _, p in ipairs(remotePlayers()) do
                    if bans[string.lower(p.name)] then kick(p, "You are banned from this host's games.") end
                end
            end
            local players, now = remotePlayers(), os.time()
            local _, remove = Live.checkMembers(players, now)
            for _, r in ipairs(remove) do kick(r.player, r.why, nil, r.reason, r.detail) end
            local mine = Outdated.verdict()
            if Outdated.rejection(mine) then
                if Games.isPublic() then Games.setPublic(false, true) end
                Games.invite(false)
            end
            for _, p in ipairs(players) do
                local key = Net.controllerKey(p.pc)
                local last = key and Live.toldHost[key]
                if key and (not last or last.verdict ~= mine or now - last.at >= 20)
                    and Net.toClient(p.pc, "hostcheck", mine) then
                    Live.toldHost[key] = { verdict = mine, at = now }
                end
            end
            Live.tellRules(players)
        end)
        UI.reportSlow("host watch", started)
        ExecuteInGameThreadWithDelay(5000, poll)
    end
    ExecuteInGameThreadWithDelay(5000, poll)
end

-------------------------------------------------------------------------------
-- Test automation (tools/remote/jip-test.mjs): `mjolnir_auto <verb> ...` at
-- the console, answered in native\auto_state.txt as key=value lines, so a
-- script can host, list, start and join without anyone at the menus.
--   mjolnir_auto state                 where this game is
--   mjolnir_auto host <CODE> <mode> [private|public]
--                                      start the map, listed publicly unless
--                                      `private` (solo testing: a listed test
--                                      game is joinable by anyone on the hub).
--                                      A development PC (games.lua, Games.dev)
--                                      hosts private unless given `public`
--   mjolnir_auto public on|off         list or unlist
--   mjolnir_auto join [host name]      join a listed game (the first, or the host's),
--                                      downloading its map first when it is not here
--   mjolnir_auto download <CODE>       the download screen for a map
--   mjolnir_auto missing <CODE> [mode] what a fireteam member sees when the
--                                      host starts a map it lacks
--   mjolnir_auto install <CODE> [<release id>]
--                                      install a map (or that release of it) in
--                                      game, with no screen
-------------------------------------------------------------------------------

local AUTO_FILE = MOD_DIR .. "\\native\\auto_state.txt"

local function autoWrite(fields)
    local lines = {}
    fields.at = os.time()
    for k, v in pairs(fields) do lines[#lines + 1] = k .. "=" .. tostring(v) end
    table.sort(lines)
    local f = io.open(AUTO_FILE, "w")
    if f then
        f:write(table.concat(lines, "\n"), "\n")
        f:close()
    end
end

local function autoState(extra)
    local world = "?"
    pcall(function() world = UI.playerController():GetWorld():GetFName():ToString() end)
    local pawn = "none"
    pcall(function()
        local p = UI.playerController().Pawn
        if UI.valid(p) then pawn = p:GetClass():GetFName():ToString() end
    end)
    local fields = {
        signed_in = UI.startupReady() and 1 or 0,
        frontend = inFrontend() and 1 or 0,
        world = world,
        pawn = pawn,
        public = Games.isPublic() and 1 or 0,
        status = tostring(Games.status() or ""),
        name = tostring(localName() or ""),
        players = #rosterPlayers(),
        local_players = UI.split.count(),
    }
    for k, v in pairs(extra or {}) do fields[k] = v end
    autoWrite(fields)
end

local AUTO = {
    state = function() autoState() end,
    hostmenu = function()
        openHostMenu()
        autoState({ result = hostMenuOpen and "host menu open" or "error no host menu" })
    end,
    lobby = function()
        returnToLobby()
        autoState({ result = "returning to the lobby" })
    end,
    endgame = function()
        autoState({ result = native_("mjolnir_sim_end_game") and "end game asked" or "error native" })
    end,
    kick = function(args, ban)
        local wanted = string.lower(table.concat(args, " "))
        -- An exact name first: chat's /kick names the player exactly, and
        -- "Bob" must not kick "Bobby" for being listed earlier.
        local players = remotePlayers()
        table.sort(players, function(a, b)
            return (string.lower(a.name) == wanted and 0 or 1) < (string.lower(b.name) == wanted and 0 or 1)
        end)
        for _, p in ipairs(players) do
            if string.lower(p.name):find(wanted, 1, true) then
                if ban then
                    loadBans()[string.lower(p.name)] = { name = p.name, at = os.time() }
                    saveBans()
                end
                return autoState({ result = (kick(p, ban and "You were banned by the host." or "You were kicked by the host.")
                    and (ban and "banned " or "kicked ") or "error kick ") .. p.name })
            end
        end
        autoState({ result = "error no player " .. wanted })
    end,
    unban = function(args)
        local wanted = string.lower(table.concat(args, " "))
        loadBans()[wanted] = nil
        saveBans()
        autoState({ result = "unbanned " .. wanted })
    end,
    -- Also chat's /public and /private (MJOLNIRHud), mid-match: the listing's
    -- status reaches the host's chat (games.lua, chat_notice.txt).
    public = function(args)
        local on = args[1] ~= "off"
        if on and Game.mode and Game.mode.forge and not inFrontend() then
            Games.notice(L("lobby.forge_private", "FORGE games stay private."))
            return autoState({ result = "error FORGE games stay private" })
        end
        local refused, why = Games.setPublic(on)
        if refused == false then return autoState({ result = "error " .. tostring(why) }) end
        autoState({ result = "public " .. tostring(on) })
    end,
    host = function(args)
        if not UI.startupReady() then
            return autoState({ result = "error finish the title-screen sign-in and wait for the main menu before hosting" })
        end
        local map = mapByCode(string.upper(args[1] or ""))
        if not map then return autoState({ result = "error no installed map " .. tostring(args[1]) }) end
        local mode = modeById(map, args[2] or "slayer") or MODES.first(modesFor(map), map.code)
        if not mode then return autoState({ result = "error no mode for " .. map.code }) end
        Game.map, Game.mode = map, mode
        saveGame()
        -- A development PC hosts private unless told `public` (games.lua, Games.dev).
        local private = UI.split.active() or args[3] == "private" or (Games.dev and args[3] ~= "public")
        Live.quitAt = nil
        Games.setPublic(not private)
        local ok, why = startGame(map, mode)
        autoState({ result = ok and ("hosting " .. map.code .. " " .. mode.id .. (private and " private" or ""))
            or ("error " .. tostring(why)) })
    end,
    join = function(args)
        local wanted = args[1] and string.lower(table.concat(args, " ")) or nil
        autoState({ result = "listing" })
        Games.list(function(lobbies, why)
            if not lobbies then return autoState({ result = "error " .. tostring(why) }) end
            local chosen
            for _, g in ipairs(lobbies) do
                -- The hub lists its account name as host; the game's own
                -- player name is in the listing's name ("<player>'s game").
                local who = string.lower(tostring(g.host or "") .. " " .. tostring(g.name or ""))
                if not chosen and (not wanted or who:find(wanted, 1, true)) then
                    chosen = g
                end
            end
            if not chosen then return autoState({ result = "error no listed game" .. (wanted and (" by " .. wanted) or "") }) end
            local function join()
                -- The mod check's answer first (outdated.lua), as JOIN waits.
                if Outdated.checking() then
                    autoState({ result = "checking for mods" })
                    ExecuteInGameThreadWithDelay(1000, join)
                    return
                end
                autoState({ result = "joining " .. tostring(chosen.host) })
                MapLive.register(chosen.map_code)
                if UI.teams then UI.teams.forget() end
                Games.join(chosen, function(ok, err)
                    autoState({ result = ok and ("joined " .. tostring(chosen.host)) or ("error " .. tostring(err)) })
                end)
            end
            if mapByCode(chosen.map_code) and not MapLive.differs(chosen.map_code, chosen.map_release_id) then
                return join()
            end
            -- The host's map (its release) first, as DOWNLOAD AND JOIN does.
            autoState({ result = "downloading " .. tostring(chosen.map_code) })
            local started, refused = MapLive.install(chosen.map_code, function(e)
                if e.stage == "ready" then join() end
                if e.stage == "error" then autoState({ result = "error " .. tostring(e.message) }) end
            end, chosen.map_release_id)
            if not started then autoState({ result = "error " .. tostring(refused) }) end
        end)
    end,
    -- The download screen for a map (`mjolnir_auto download <CODE>`).
    download = function(args)
        local code = string.upper(args[1] or "")
        Live.prompt(code, {
            reason = function() return L("lobby.download.console", "Asked for from the console.") end,
            onReady = function() autoState({ result = "installed " .. code }) end,
        })
        autoState({ result = "download screen " .. code })
    end,
    -- What a fireteam member sees when the host starts a map it lacks
    -- (`mjolnir_auto missing <CODE> [<mode>]`): the leave and the notice the
    -- host's `starting` message gives one, on one PC.
    missing = function(args)
        local code = string.upper(args[1] or "")
        if not code:match("^[%w_]+$") then return autoState({ result = "error no map code" }) end
        Live.leaveFor(Live.missingReason(code, args[2], false), code)
        autoState({ result = "notice " .. code })
    end,
    -- A map installed in game with no screen (`mjolnir_auto install <CODE>`).
    install = function(args)
        local code = string.upper(args[1] or "")
        local started, why = MapLive.install(code, function(e)
            if e.stage == "ready" then autoState({ result = "installed " .. code .. (e.updated and " (updated)" or "") }) end
            if e.stage == "error" then autoState({ result = "error " .. tostring(e.message) }) end
        end, args[2])
        autoState({ result = started and ("installing " .. code) or ("error " .. tostring(why)) })
    end,
}

local function initialize()
    -- The engine's display language is queried on the game thread. Both
    -- tables were built before that thread was available at startup.
    L.onChange(function()
        MODES.localize()
        Settings.localize()
        -- Keep selections and wire data intact. A live screen gets the
        -- authored labels first, then its current dynamic values.
        nativeSeen = nil
        if entry.button and UI.valid(entry.button.widget) then
            UI.label(entry.button, L("lobby.multiplayer", "MULTIPLAYER"))
        end
        if UI.valid(Lobby) then
            UI.localizeScreen(Lobby, "lobby")
            listingStatus = nil
            setText(Lobby.Status, UI.split.active() and UI.splitMenu.status() or Pick.defaultHint(Net.isHost()))
            if alive(Lobby) then
                drawLobby()
                if Pick.playerCard and Pick.playerCard.localize then Pick.playerCard.localize() end
            end
        end
        UI.localizeScreen(Select, "mapselect")
        if alive(Select) then drawSelect() end
        UI.localizeScreen(Tweak.screen, "settings")
        if alive(Tweak.screen) then drawSettings() end
        if Pick.gameType then Pick.gameType.localize() end
        Pick.find.localize()
        Live.localizeDownload()
        if Post then
            UI.localizeScreen(Post.screen, "postgame")
            Post.resultsOn, Post.voteOn = nil, nil
            drawPostGame()
        end
        local browser = Pick.theater.browser
        if browser then
            UI.localizeScreen(browser.screen, "theater")
            if alive(browser.screen) and browser.localize then browser.localize() end
        end
    end)
    L.refresh()
    UI.init(MOD_DIR)
    -- With an older Core or Lobby DLL, keep the shipped mouse actions
    -- and the original split lobby fallback during the update.
    local okNav, nav = pcall(function()
        local core = MODS_DIR .. "\\MJOLNIRCore\\Scripts\\"
        local controls = dofile(core .. "Controls.lua")
        UI.pauseTools = dofile(MOD_DIR .. "\\Scripts\\pause_tools.lua").new(UI, controls, {
            match = inMultiplayerMatch,
            privateSolo = function()
                return Game.mode and Game.mode.id == "slayer" and Net.isHost() and not Games.isPublic() and #rosterPlayers() == 1
            end,
            armory = UI.armory.label,
            run = UI.command,
        })
        local input = controls.menu(MODS_DIR)
        if input then
            UI.readPress = package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_menu_press")
            return dofile(MOD_DIR .. "\\Scripts\\navigation.lua").new(UI,
                dofile(MOD_DIR .. "\\Scripts\\menu_actions.lua"), input, dofile(core .. "PadKeyboard.lua").new(controls.focusAnchor), controls)
        end
    end)
    if okNav then UI.navigation = nav else log("menu navigation unavailable: " .. tostring(nav)) end
    UI.splitMenu = dofile(MOD_DIR .. "\\Scripts\\split_menu.lua")(UI, UI.split, {
        accept = Games.splitAccept,
        inFrontend = inFrontend, alive = alive, lobby = function() return Lobby end,
        mainReady = function() return UI.menuReady(liveMainMenu()) end,
        mainChanged = function(why) UI.corner.changed(why) end,
        openLobby = openLobby, refreshLobby = refreshLobby, invite = openFriends, hideInvites = SquadPanel.hideInvites,
        cardOpen = function() return Pick.playerCard and Pick.playerCard.isOpen() end,
        note = function(text) if alive(Lobby) then setText(Lobby.Status, text) end end,
    })
    UI.corner = dofile(MOD_DIR .. "\\Scripts\\corner_menu.lua").new(UI,
        dofile(MOD_DIR .. "\\Scripts\\corner_view.lua"), dofile(MOD_DIR .. "\\Scripts\\menu_api.lua"), {
            ready = UI.menuReady, back = Games.menuBack,
            lastMatch = function() return readResults(true) end,
            theater = Pick.theater.open, theaterAvailable = Pick.theater.availableFn,
            multiplayer = function(menu)
                if nativeEntry(menu) then return menu.MultiplayerButton end
                if entry.menu == UI.addressOf(menu) and entry.button then return entry.button.widget end
            end,
        })
    -- First: the main menu pushes the lobby without us, and if anything
    -- below fails, a lobby nobody watches for shows with dead buttons.
    watchNewLobbies()
    pcall(Report.prepareReturn)
    AUTO.ban = function(args) return AUTO.kick(args, true) end
    RegisterConsoleCommandHandler("mjolnir_host", function()
        ExecuteInGameThread(openHostMenu)
        return true
    end)
    watchHost()
    -- A kick from the host: leave its match the way the pause menu's quit
    -- does (BlamGameFlowSubsystem / BlamCampaignFlowGameSubsystem LeaveGame), off the RPC.
    -- A kick that arrives while this game is still joining (its world held
    -- for the Blam game, which is not built yet) waits for the join to end:
    -- leaving mid-join crashed the joiner in the Blam engine's tick (a ban
    -- enforced as a banned player rejoined, two PCs 2026-10-03).
    local function leaveHostsGame(notice)
        -- Both peers can reject the same connection. Coalesce the local
        -- verdict and the host's kick, including during a delayed leave.
        local now = os.time()
        if Live.departure and now < Live.departure.retry then return end
        local request = { retry = now + 150 } -- world hold plus the travel delay
        Live.departure = request
        Live.notice = Live.newNotice(notice)
        -- In the lobby, LeaveGame does nothing (two PCs, 2026-10-09): the
        -- fireteam's own leave does it.
        if inFrontend() then
            request.retry = now + 5
            Live.leaveFireteam()
            return
        end
        local tries = 0
        local function leave()
            if Live.departure ~= request or Net.isHost() then return end
            tries = tries + 1
            if Games.worldHeld() and tries < 240 then
                ExecuteInGameThreadWithDelay(500, leave)
                return
            end
            ExecuteInGameThreadWithDelay(tries > 1 and 10000 or 200, function()
                if Live.departure ~= request or Net.isHost() then return end
                request.retry = os.time() + 30
                pcall(function()
                    local sub = FindFirstOf("BlamGameFlowSubsystem")
                    if sub and sub:IsValid() then
                        sub:LeaveGame()
                        return
                    end
                    FindFirstOf("BlamCampaignFlowGameSubsystem"):LeaveGame()
                end)
            end)
        end
        ExecuteInGameThreadWithDelay(200, leave)
    end
    function Live.kickReason(fields, code)
        local reason, detail = fields[4], fields[5]
        if reason == "host_kicked" then return L("lobby.kick.by_host", "You were kicked by the host.") end
        if reason == "host_banned" then return L("lobby.kick.banned", "You were banned by the host.") end
        if reason == "host_ban_list" then
            return L("lobby.kick.ban_list", "You are banned from this host's games.")
        end
        if reason == "missing_map" and code then
            return L("lobby.kick.map",
                "You don't have {map}, so the host started the game without you. Download it here (no restart), then join the host again.",
                { map = detail and detail ~= "" and detail or Live.title(code) })
        end
        if reason == "connection" then
            return L("lobby.kick.connection", "Could not verify your multiplayer connection. Please rejoin.")
        end
        if reason == "stopped" then
            return L("lobby.kick.stopped", "Your multiplayer check stopped responding. Restart Halo from the MJOLNIR launcher.")
        end
        if reason == "timeout" then
            return L("lobby.kick.timeout", "Your multiplayer check timed out. Restart Halo from the MJOLNIR launcher.")
        end
        if detail and detail ~= "" then
            if reason == "matchmaking_ban" then
                return L("lobby.kick.matchmaking", "Banned from matchmaking: {reason}", { reason = detail })
            end
            if reason == "host_mods" or reason == "client_mods" then
                local message = Outdated.rejection(detail, reason == "host_mods")
                if message then return message end
            end
        end
        -- Older hosts and unknown extensions still carry a readable reason.
        return fields[1] or L("lobby.kick.default", "The host sent you back to the main menu.")
    end
    Net.on("kick", function(fields)
        log("host: sent back by the host (" .. tostring(fields[1]) .. ")")
        -- The host's reason, and the map it names (Live.removeLacking), on
        -- the main menu once this game is back there (Live.showNotice).
        local code = fields[2] and fields[2]:match("^[%w_]+$") or nil
        leaveHostsGame({ text = Live.kickReason(fields, code), code = code })
    end)
    -- The match this player is in, as the host runs it (Live.tellRules):
    -- mjolnir_theater.dll saves it with the film in place of this machine's
    -- own note, and the loader clears it as the next match starts.
    Net.on("rules", function(f)
        if Net.isHost() or inFrontend() or not (f[1] and f[2] and f[3]) then return end
        local out = io.open(LOADER_DIR .. "\\match_stamp_host.txt", "wb")
        if not out then return end
        out:write(f[1], "\t", f[2], "\t", f[3], "\n")
        out:close()
    end)
    function Live.leaveIfBlocked(why)
        if why then leaveHostsGame({ text = why }) end
    end
    Net.on("hostcheck", function(f)
        if Net.isHost() then return end
        local now = os.time()
        if Live.hostReport and Live.hostReport.verdict ~= "unchecked" and f[1] == "unchecked" then
            Live.hostSeen = now
        end
        Live.hostReport = { verdict = f[1] or "", at = now }
        Live.leaveIfBlocked(Outdated.rejection(f[1], true) or Outdated.rejection(Outdated.verdict()))
    end)

    -- The host leaving its match by hand: the standings that leaves behind
    -- open the lobby, not a vote (Live.quitEnded). The pause menu's SAVE AND
    -- EXIT, once its dialog says YES, calls EndGame (CU5) / EndCampaign (CU4,
    -- traced in game, 2026-11-07); LeaveGame is the same leave from script,
    -- which the two-PC run used. A client's leave (its own exit, a kick) is no host's.
    local function hookFlowExit(paths, label)
        local any = false
        for _, path in ipairs(paths) do
            local fn = path:match(":([^:]+)$") or label
            if pcall(RegisterHook, path, function()
                if Net.isHost() and not inFrontend() then
                    Live.quitAt = os.time()
                    log("host: left the match (" .. fn .. "): no vote after it")
                end
            end) then
                any = true
            end
        end
        if not any then log("host: " .. label .. " not hooked, so leaving a match that way still opens the vote") end
    end
    hookFlowExit({
        "/Script/BlamEngine.BlamGameFlowSubsystem:EndGame",
        "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:EndCampaign",
    }, "EndGame")
    hookFlowExit({
        "/Script/BlamEngine.BlamGameFlowSubsystem:LeaveGame",
        "/Script/BlamEngine.BlamCampaignFlowGameSubsystem:LeaveGame",
    }, "LeaveGame")
    RegisterConsoleCommandHandler("mjolnir_auto", function(full)
        local args = {}
        for word in tostring(full or ""):gmatch("%S+") do args[#args + 1] = word end
        table.remove(args, 1)
        local verb = table.remove(args, 1) or "state"
        local fn = AUTO[verb]
        ExecuteInGameThread(function()
            local ok, err = pcall(fn or function() autoState({ result = "error unknown verb " .. verb }) end, args)
            if not ok then autoState({ result = "error " .. tostring(err) }) end
        end)
        return true
    end)
    Net.hook()
    Settings.load(readFile(GAME_SETTINGS_FILE))
    openFireteam()
    Games.init({
        modDir = MOD_DIR,
        json = Json,
        net = Net,
        log = log,
        reportSlow = UI.reportSlow,
        version = LOBBY_VERSION,
        modes = MODES,
        world = function()
            local ok, address = pcall(function() return UI.playerController():GetWorld():GetAddress() end)
            return ok and tostring(address) or nil
        end,
        worldObject = function() return UI.playerController():GetWorld() end,
        inMatch = function() return not inFrontend() end,
        -- The game a public listing shows: the lobby's choice, which a start
        -- (from the lobby or the post-game vote) also sets.
        info = function()
            if not (Game.map and Game.mode) then return nil end
            local name = localName()
            local release = MapLive.release(Game.map.code) or {}
            return {
                name = name and (name .. "'s game") or "MJOLNIR game",
                map_code = Game.map.code,
                world = tostring(UI.playerController():GetWorld():GetAddress()),
                map_release_id = release.id,
                map_version = release.version,
                game_type = Game.mode.id,
                players = #rosterPlayers(),
                in_game = not inFrontend(),
                settings = Settings.variantLine(),
            }
        end,
    })
    Presence.context(function()
        local pc = UI.playerController()
        local worldCode
        pcall(function()
            worldCode = pc:GetWorld():GetFullName():match("%.([%w_]+)$")
            worldCode = worldCode and worldCode:upper()
        end)
        return {
            frontend = inFrontend(), world_code = worldCode,
            lobby = alive(Lobby) or (Post and alive(Post.screen)),
            postgame = Post and alive(Post.screen),
            map_title = Game.map and (Game.map.title or Game.map.code),
            mode = Game.mode and Game.mode.id,
        }, Games.presence()
    end)
    -- Public match history: MJOLNIRHud's records and seat claims, to the hub.
    Matches.init({ modDir = MOD_DIR, games = Games, log = log })
    if Games.dev then log("development PC (Saved\\mjolnir_dev.txt): lobby opens private, no match history") end
    -- Hub accounts in place of in-game names, proven to the host by tickets
    -- (docs/player_identity.md); a public game sends a player banned from
    -- matchmaking back to their menu.
    Identity.init({
        Games = Games,
        nameForHub = UI.playerText.forHub,
        Net = Net,
        log = log,
        modDir = MOD_DIR,
        coversDir = MAPS_DIR .. "\\_covers\\",
        localName = localName,
        presentNames = function()
            local names = {}
            for _, p in ipairs(rosterPlayers()) do names[#names + 1] = p.name end
            return names
        end,
        isPublic = function() return Games.isPublic() end,
        -- The host's roster comes every few seconds: the client's maps go
        -- back with it (Live.sendMaps).
        onIds = function()
            Live.sendMaps()
            Live.sendModCheck()
        end,
        onBanned = function(name, why, detail)
            for _, player in ipairs(remotePlayers()) do
                if player.name == name then kick(player, why, nil, "matchmaking_ban", detail) end
            end
        end,
        worldContext = function()
            local pc = UI.playerController()
            return UI.valid(pc) and pc or nil
        end,
    })
    SquadPanel.names(function(name)
        local hub = Identity.lookup(name)
        return hub and UI.playerText.display(hub.name) or nil
    end)
    local function identityLoop()
        local started = os.clock()
        local ok, err = pcall(Identity.tick, Net.isHost())
        if not ok then log("identity: " .. tostring(err)) end
        if UI.voiceBlocks then
            ok = pcall(UI.voiceBlocks.sync, Identity.me(), Games.call, os.clock())
            if not ok then log("voice: preference sync unavailable") end
        end
        ok, err = pcall(Outdated.poll)
        if not ok then log("update check: " .. tostring(err)) end
        ok, err = pcall(Live.sendModCheck)
        if not ok then log("mods: " .. tostring(err)) end
        UI.reportSlow("identity", started)
        ExecuteInGameThreadWithDelay(1000, identityLoop)
    end
    ExecuteInGameThreadWithDelay(1000, identityLoop)
    -- Maps from the hub while the game runs, and their screenshots.
    MapLive.init({
        Json = Json,
        Games = Games,
        log = log,
        nativeDir = MOD_DIR .. "\\native\\",
        loaderNative = LOADER_DIR .. "\\native\\",
        mapsDir = MAPS_DIR,
        worldContext = function()
            local pc = UI.playerController()
            return UI.valid(pc) and pc or nil
        end,
    })
    MapLive.refresh()
    -- Every installed map's scenario records in this game, once the campaign
    -- tables are up: a map installed in game, then launched again from
    -- Steam rather than the launcher, is in no cooked registration, and an
    -- invite can take a guest straight into it.
    local function registerInstalled(tries)
        local codes = {}
        for _, map in ipairs(installedMaps()) do codes[#codes + 1] = map.code end
        local added = MapLive.registerAll(codes)
        if added == nil and tries < 30 then
            ExecuteInGameThreadWithDelay(2000, function() registerInstalled(tries + 1) end)
        elseif added and added > 0 then
            log(added .. " installed map(s) registered in memory (not in the cooked registration)")
        end
    end
    ExecuteInGameThreadWithDelay(2000, function() registerInstalled(0) end)
    Outdated.init({ json = Json, ui = UI, log = log, nativeDir = MOD_DIR .. "\\native\\",
        games = Games, inFrontend = inFrontend })
    -- No joining or public listing while the mod check finds mods or has
    -- not answered (outdated.lua).
    Games.gate = function() return UI.split.onlineBlock() or Outdated.mpBlock() end
    Games.localOnly = UI.split.active
    math.randomseed(os.time())
    watchMainMenu()
    watchPostGame()
    RegisterConsoleCommandHandler("mjolnir_lobby", function()
        openLobby()
        return true
    end)
    RegisterConsoleCommandHandler("mjolnir_theater", function()
        if Pick.theater.open then Pick.theater.open() end
        return true
    end)
    log("ready (" .. #installedMaps() .. " map(s) installed)")
end

-- The native half searches the game's code for the places it hooks, on a
-- worker thread from now, so the answers wait for initialize's
-- mjolnir_fireteam_open instead of freezing the game there (1.2 s).
do
    local start = package and package.loadlib and package.loadlib(MOD_DIR .. "\\native\\mjolnir_lobby.dll", "mjolnir_scans_start")
    if start then pcall(start) end
end
-- Straight past PRESS ENTER TO START (Scripts/title.lua). Armed now, not in
-- initialize: the title is often up before the mods load, and initialize
-- waits 5 s. Its settings file is <ue4ss>\mjolnir-settings\MJOLNIRLobby.json.
-- No local here: the main chunk is at Lua's limit of 200.
xpcall(function()
    dofile(MOD_DIR .. "\\Scripts\\title.lua").start({
        log = log,
        json = Json,
        settingsPath = (MODS_DIR:match("^(.*)\\[^\\]*$") or MODS_DIR) .. "\\mjolnir-settings\\MJOLNIRLobby.json",
    })
end, function(err) log("title screen: " .. tostring(err)) end)
ExecuteInGameThreadWithDelay(5000, initialize)
print("[MJOLNIR Lobby] Module loaded.\n")
