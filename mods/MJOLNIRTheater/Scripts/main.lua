-- MJOLNIR Theater & Match Replays (CU4)
--
-- Bridges UE4SS game events, Blam Saved Film native controls (`mjolnir_theater.dll`),
-- kill/medal highlight bookmarks, and size-tiered Hub replay uploads
-- (auto-attaching <= 4 MiB public compressed replays, optional share up to 24 MiB).

local function modDirectory()
    local source = debug.getinfo(1, "S").source or ""
    local root = source:gsub("^@", ""):gsub("/", "\\")
    for _ = 1, 2 do
        root = root:match("^(.*)\\[^\\]*$") or root
    end
    return root
end

local MOD_DIR = modDirectory()
local MODS_ROOT = MOD_DIR:match("^(.*)\\[^\\]*$") or MOD_DIR
local HUD_DIR = MODS_ROOT .. "\\MJOLNIRHud"
local LOBBY_DIR = MODS_ROOT .. "\\MJOLNIRLobby"
local NATIVE_DIR = MOD_DIR .. "\\native"

local ModSettings = dofile(MOD_DIR .. "\\Scripts\\ModSettings.lua")
local ClassLifetime = dofile(MOD_DIR .. "\\Scripts\\class_lifetime.lua")
local L = dofile(MOD_DIR .. "\\Scripts\\Locale.lua").install(MOD_DIR)
local Hud = dofile(MOD_DIR .. "\\Scripts\\hud.lua")
local hasControls, Controls = pcall(dofile, MODS_ROOT .. "\\MJOLNIRCore\\Scripts\\Controls.lua")
if not hasControls then Controls = nil end
local SETTINGS, _, _ = ModSettings.load("MJOLNIRTheater", {
    auto_record_matches = true,
    share_public_replays = false,
    auto_upload_max_mb = 4,
    bookmark_kills = true,
    bookmark_preroll_secs = 3,
}, { scriptPath = MOD_DIR .. "\\Scripts\\main.lua" })

local function log(msg)
    print(string.format("[MJOLNIRTheater] %s\n", tostring(msg)))
end

local function readFile(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local data = f:read("*a")
    f:close()
    return data
end

local function writeFile(path, text)
    local f = io.open(path, "wb")
    if not f then return false end
    f:write(text)
    f:close()
    return true
end

-- Load native Theater bridge DLL (file-IPC exports matching mjolnir_flycam.c convention)
local DLL_PATH = NATIVE_DIR .. "\\mjolnir_theater.dll"
local Native = {}
do
    local sym_names = {
        "mjolnir_theater_init",
        "mjolnir_theater_poll_status",
        "mjolnir_theater_exec_cmd",
        "mjolnir_theater_shutdown",
    }
    for _, name in ipairs(sym_names) do
        local fn, err = package.loadlib(DLL_PATH, name)
        if fn then
            Native[name] = fn
        else
            log("warning: could not load " .. name .. " (" .. tostring(err) .. ")")
        end
    end
end

local function sendCmd(cmdLine)
    if not writeFile(NATIVE_DIR .. "\\theater_cmd.txt", cmdLine) then
        return
    end
    if Native.mjolnir_theater_exec_cmd then
        pcall(Native.mjolnir_theater_exec_cmd)
    end
end

if Native.mjolnir_theater_init then
    pcall(Native.mjolnir_theater_init)
end

local BOOKMARK_INCIDENTS = {
    kill = "kill",
    double_kill = "medal",
    triple_kill = "medal",
    overkill = "medal",
    killtacular = "medal",
    flag_scored = "objective",
    bomb_planted = "objective",
    round_over = "round",
    game_over = "round",
}

local State = {
    matchStartSec = os.time(),
    lastMatchId = nil,
    lastMapCode = "BGL",
    lastGameType = "slayer",
    lastFilmPath = nil,
    lastIsPublic = false,
    speedIndex = 3,
    cameraIndex = 1,
    hudVisible = true,
    pauseMenuOpen = false,
    playbackActive = false,
    totalTicks = 18000,
    lastUploadNotice = nil,
    seenFinalizedMatches = nil,
    pendingPostMatchEval = false,
    pendingDurationMs = nil,
}

Hud.init({
    log = log,
    pc = Controls and Controls.player or function() return require("UEHelpers").GetPlayerController() end,
    retainClass = ClassLifetime.new({ "WBP_MJOLNIRTheater" }, log),
})

if SETTINGS.auto_record_matches then
    sendCmd("record_start")
end

local function readCurrentMatchContext()
    local matchId = readFile(HUD_DIR .. "\\match_current.txt")
    if matchId then
        matchId = matchId:match("([0-9a-fA-F]+)")
    end
    local listing = readFile(LOBBY_DIR .. "\\listing.txt")
    local isPublic = listing ~= nil and listing:match("^%s*([%w%-]+)") ~= nil
    return matchId, isPublic
end

local function trimLine(raw)
    if not raw then return nil end
    local s = raw:match("^[ \t-\r]*(.-)[ \t-\r]*$")
    if not s or s == "" then return nil end
    return s:match("^[^\r\n]+")
end

local function resolveFilmPath()
    local fromNative = trimLine(readFile(NATIVE_DIR .. "\\last_film.txt"))
    if fromNative then
        State.lastFilmPath = fromNative
        return fromNative
    end
    local fromHud = trimLine(readFile(HUD_DIR .. "\\match_film.txt"))
    if fromHud then
        State.lastFilmPath = fromHud
        return fromHud
    end
    return State.lastFilmPath or "AUTO"
end

local function triggerPostMatchEvaluation(manualShare, overrideDurationMs)
    local matchId, isPublic = readCurrentMatchContext()
    matchId = matchId or State.lastMatchId
    if not matchId then
        log("no active or completed host_match_id ready yet")
        return
    end
    local filmPath = resolveFilmPath()
    local quotedFilm = (filmPath == "AUTO") and "AUTO" or string.format('"%s"', filmPath:gsub('"', ""))
    local durationMs = overrideDurationMs or math.max(1000, (os.time() - State.matchStartSec) * 1000)
    sendCmd(string.format(
        "eval_upload %s %s %s %s %d %d %d",
        quotedFilm,
        matchId,
        State.lastMapCode,
        State.lastGameType,
        durationMs,
        isPublic and 1 or 0,
        manualShare and 1 or 0
    ))
end

-- Hook live BPC_MeteoriteIncidentHandlerComponent_C:OnIncident_Event lazily once gameplay actors load.
local INCIDENT_EVENT = "/Game/Blueprints/BPC_MeteoriteIncidentHandlerComponent.BPC_MeteoriteIncidentHandlerComponent_C:OnIncident_Event"
local incidentHooked = false
local nextIncidentTry = 0
local function tryHookIncidents()
    if incidentHooked or not RegisterHook or os.clock() < nextIncidentTry then return end
    nextIncidentTry = os.clock() + 1
    incidentHooked = pcall(RegisterHook, INCIDENT_EVENT, function(_, incident)
        if State.playbackActive then return end
        if not SETTINGS.bookmark_kills then return end
        local rawName, p = "", -1
        pcall(function()
            local i = incident:get()
            rawName = tostring(i.Name:ToString())
            p = tonumber(i.CausePlayerAbsoluteIndex) or -1
        end)
        local norm = rawName:lower():gsub("[^a-z0-9_]", "_")
        local kind = BOOKMARK_INCIDENTS[norm]
        if kind then
            local tMs = math.max(0, (os.time() - State.matchStartSec) * 1000)
            local tick = math.floor((tMs * 60) / 1000)
            sendCmd(string.format("bookmark %d %d %d %s %s", tMs, tick, p, kind, rawName:sub(1, 48)))
            if norm == "game_over" then
                State.totalTicks = math.max(60, tick)
                State.lastMatchId, State.lastIsPublic = readCurrentMatchContext()
                if SETTINGS.auto_record_matches then
                    State.pendingDurationMs = math.max(1000, (os.time() - State.matchStartSec) * 1000)
                    State.pendingPostMatchEval = true
                end
            end
        end
    end)
    if incidentHooked then log("incident hook armed") end
end

local PAUSE_MENU = "/Game/UI/InGame/PauseMenu/WBP_PauseMenu.WBP_PauseMenu_C"
local pauseMenuHooked = false
local nextPauseTry = 0
local playback = dofile(MOD_DIR .. "\\Scripts\\playback_controls.lua").new({
    state = State, controls = Controls, hud = Hud, mods = MODS_ROOT, send = sendCmd, log = log,
    film = function() return trimLine(readFile(NATIVE_DIR .. "\\last_film.txt")) end,
})
playback.bind()

local function tryHookPauseMenu()
    if pauseMenuHooked or not RegisterHook or os.clock() < nextPauseTry then return end
    nextPauseTry = os.clock() + 1
    local okA = pcall(RegisterHook, PAUSE_MENU .. ":BP_OnActivated", function() playback.pauseMenu(true) end)
    local okD = pcall(RegisterHook, PAUSE_MENU .. ":BP_OnDeactivated", function() playback.pauseMenu(false) end)
    pauseMenuHooked = okA and okD
end

if LoopAsync then
    LoopAsync(500, function()
        tryHookIncidents()
        tryHookPauseMenu()
        local shareReqPath = NATIVE_DIR .. "\\share_request.txt"
        if readFile(shareReqPath) then
            pcall(os.remove, shareReqPath)
            log("sharing requested by the post-game screen")
            triggerPostMatchEvaluation(true)
        end
        if Native.mjolnir_theater_poll_status then
            pcall(Native.mjolnir_theater_poll_status)
        end
        local st = Hud.parseStatusJson(readFile(NATIVE_DIR .. "\\theater_status.json"))
        if st then
            if (tonumber(st.total_ticks) or 0) > 0 then
                State.totalTicks = tonumber(st.total_ticks)
            end
            local fin = tonumber(st.finalized_matches) or 0
            if State.seenFinalizedMatches == nil then
                State.seenFinalizedMatches = fin
            elseif fin > State.seenFinalizedMatches then
                State.seenFinalizedMatches = fin
                State.matchStartSec = os.time()
                if State.pendingPostMatchEval then
                    local durMs = State.pendingDurationMs
                    State.pendingPostMatchEval = false
                    State.pendingDurationMs = nil
                    triggerPostMatchEvaluation(false, durMs)
                end
            end
            if ExecuteInGameThread then
                ExecuteInGameThread(function()
                    playback.update(st)
                    local effective = Hud.getPreview() or st
                    local wantVisible = State.hudVisible and not State.pauseMenuOpen
                    if not Hud.render(effective, State.totalTicks, wantVisible, State.pad)
                        and Hud.shouldShow(effective, wantVisible) then
                        log(Hud.buildFallbackLine(effective, State.totalTicks))
                    end
                    if st.upload_state ~= State.lastUploadNotice then
                        State.lastUploadNotice = st.upload_state
                        L.refresh()
                        if st.upload_state == "uploaded" or st.upload_state == "already_uploaded" then
                            Hud.toast(L("playback.toast.attached", "REPLAY ATTACHED TO HUB MATCH PAGE"), 3.5)
                        elseif st.upload_state == "ready_for_optional_share" then
                            Hud.toast(L("playback.toast.saved", "REPLAY SAVED LOCALLY  /  SHARE IN THEATER"), 4)
                        elseif type(st.upload_state) == "string" and st.upload_state:find("^error:", 1) then
                            Hud.toast(Hud.shareFailure(st.upload_state:sub(7)), 4)
                        end
                    end
                end)
            end
        elseif State.playbackActive and ExecuteInGameThread then
            ExecuteInGameThread(function()
                playback.update(nil)
                Hud.render({}, 0, false)
            end)
        end
        return false
    end)
end

log("loaded (auto_record=" .. tostring(SETTINGS.auto_record_matches)
    .. ", auto_upload=" .. tostring(SETTINGS.share_public_replays)
    .. ", auto_limit_mb=" .. tostring(SETTINGS.auto_upload_max_mb) .. ")")
