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
local Hud = dofile(MOD_DIR .. "\\Scripts\\hud.lua")
local SETTINGS, _, _ = ModSettings.load("MJOLNIRTheater", {
    auto_record_matches = true,
    auto_upload_replays = true,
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
    speedIndex = 3, -- 1.0x in SPEED_STEPS
    cameraIndex = 4, -- Flying
    hudVisible = true,
    totalTicks = 18000,
    lastUploadNotice = nil,
    seenFinalizedMatches = nil,
    pendingPostMatchEval = false,
    pendingDurationMs = nil,
}

Hud.init({
    log = log,
    pc = function() return FindFirstOf and FindFirstOf("PlayerController") or nil end,
    retainClass = ClassLifetime.new({ "WBP_MJOLNIRTheater" }, log),
})

if SETTINGS.auto_record_matches then
    sendCmd("record_start")
end

local SPEED_STEPS = { 0.25, 0.5, 1.0, 1.5, 2.0, 3.0 }
local CAMERA_MODES = { 3, 0, 1, 2, 5, 7 } -- FirstPerson, Following, Orbiting, Flying, Static, Authored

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
    local s = raw:match("^%s*(.-)%s*$")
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

-- Keyboard playback & manual replay share shortcuts when RegisterKeyBind is present
if RegisterKeyBind and Key then
    pcall(RegisterKeyBind, Key.OPEN_BRACKET or 0xDB, function()
        sendCmd("prev_bookmark")
    end)
    pcall(RegisterKeyBind, Key.CLOSE_BRACKET or 0xDD, function()
        sendCmd("next_bookmark")
    end)
    pcall(RegisterKeyBind, Key.SUBTRACT or 0xBD, function()
        State.speedIndex = math.max(1, State.speedIndex - 1)
        sendCmd(string.format("speed %.2f", SPEED_STEPS[State.speedIndex]))
    end)
    pcall(RegisterKeyBind, Key.ADD or 0xBB, function()
        State.speedIndex = math.min(#SPEED_STEPS, State.speedIndex + 1)
        sendCmd(string.format("speed %.2f", SPEED_STEPS[State.speedIndex]))
    end)
    pcall(RegisterKeyBind, Key.P or 0x50, function()
        sendCmd("pause")
    end)
    pcall(RegisterKeyBind, Key.F6 or 0x75, function()
        State.cameraIndex = (State.cameraIndex % #CAMERA_MODES) + 1
        local mode = CAMERA_MODES[State.cameraIndex]
        sendCmd(string.format("camera %d", mode))
        Hud.toast("CAMERA: " .. Hud.cameraLabel(mode), 2.0)
    end)
    pcall(RegisterKeyBind, Key.F7 or 0x76, function()
        Hud.toast("UPLOADING REPLAY TO HUB...", 3.0)
        triggerPostMatchEvaluation(true)
    end)
    pcall(RegisterKeyBind, Key.H or 0x48, function()
        State.hudVisible = not State.hudVisible
        local st = Hud.parseStatusJson(readFile(NATIVE_DIR .. "\\theater_status.json"))
        if st then Hud.render(st, State.totalTicks, State.hudVisible) end
    end)
end

if LoopAsync then
    LoopAsync(500, function()
        tryHookIncidents()
        local shareReqPath = NATIVE_DIR .. "\\share_request.txt"
        if readFile(shareReqPath) then
            pcall(os.remove, shareReqPath)
            Hud.toast("SHARING REPLAY TO HUB...", 3.0)
            triggerPostMatchEvaluation(true)
        end
        if Native.mjolnir_theater_poll_status then
            pcall(Native.mjolnir_theater_poll_status)
        end
        local st = Hud.parseStatusJson(readFile(NATIVE_DIR .. "\\theater_status.json"))
        if st then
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
            if st.upload_state ~= State.lastUploadNotice then
                State.lastUploadNotice = st.upload_state
                if st.upload_state == "uploaded" then
                    Hud.toast("REPLAY ATTACHED TO HUB MATCH PAGE", 3.5)
                elseif st.upload_state == "ready_for_optional_share" then
                    Hud.toast("REPLAY SAVED LOCALLY - PRESS F7 TO SHARE", 4.0)
                end
            end
            if ExecuteInGameThread then
                ExecuteInGameThread(function()
                    local effective = Hud.getPreview() or st
                    if not Hud.render(effective, State.totalTicks, State.hudVisible)
                        and Hud.shouldShow(effective, State.hudVisible) then
                        log(Hud.buildFallbackLine(effective, State.totalTicks))
                    end
                end)
            end
        end
        return false
    end)
end

log("loaded (auto_record=" .. tostring(SETTINGS.auto_record_matches)
    .. ", auto_upload=" .. tostring(SETTINGS.auto_upload_replays)
    .. ", auto_limit_mb=" .. tostring(SETTINGS.auto_upload_max_mb) .. ")")
