-- Play a selected local film from the MJOLNIR launcher at Halo's main menu.
-- Optional UE4SS helper, installed only with the player's consent.
local VERSION = "1.0.0"
local script = debug.getinfo(1, "S").source:gsub("^@", ""):gsub("/", "\\")
local root = assert(script:match("^(.*)\\[^\\]*\\[^\\]*$"))
local mods = assert(root:match("^(.*)\\[^\\]*$"))
local lobby = mods .. "\\MJOLNIRLobby"
local loader = mods .. "\\MJOLNIRLevelLoader"
local theater = mods .. "\\MJOLNIRTheater\\native"
local pending = root .. "\\play.json"
local claim = root .. "\\starting.json"
local reply = root .. "\\play_status.txt"
local handoff = loader .. "\\pending_theater.txt"
local HELPERS = "/Game/UI/Frontend/CampaignMenu/Data/BPFL_CampaignMenuHelpers.Default__BPFL_CampaignMenuHelpers_C"
local SCENARIOS = "/Game/Blueprints/Campaign/DT_Scenarios.DT_Scenarios"
local UI, Maps, Json, exec, pollNative
local active, lastReply, playing

local function read(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local text = f:read(16384)
    f:close()
    return text
end

local function write(path, data)
    local f = io.open(path, "wb")
    if not f then return false end
    local ok = f:write(data)
    local closed = f:close()
    return ok and closed
end

local function status(req, state)
    local msg = string.format('{"id":"%s","state":"%s"}', req.id, state)
    if msg ~= lastReply and write(reply, msg) then lastReply = msg end
end

local function setup()
    if UI then return end
    local ui = dofile(lobby .. "\\Scripts\\ui.lua")
    dofile(root .. "\\Scripts\\campaign_launch.lua")(ui)
    Maps = dofile(lobby .. "\\Scripts\\maplive.lua")
    Maps.init({loaderNative = loader .. "\\native\\", log = ui.log})
    UI = ui
end

local function nativeStatus()
    local dll = theater .. "\\mjolnir_theater.dll"
    if not pollNative then
        if not (package and package.loadlib) then return nil end
        local init = package.loadlib(dll, "mjolnir_theater_init")
        exec = package.loadlib(dll, "mjolnir_theater_exec_cmd")
        pollNative = package.loadlib(dll, "mjolnir_theater_poll_status")
        if not (init and exec and pollNative) then return nil end
        init()
    end
    pollNative()
    local ok, st = pcall(Json.decode, read(theater .. "\\theater_status.json") or "")
    if ok and type(st) == "table" then return st end
end

local function command(line)
    if not exec or not write(theater .. "\\theater_cmd.txt", line .. "\n") then return false end
    return pcall(exec)
end

-- A request is data, never a console command. Limit file access to the same
-- Windows autosave roots and one .film basename the launcher indexes.
local function stagingPath(req)
    return root .. "\\play-" .. req.id .. ".film"
end

local function releaseArchive(req)
    -- Only the unique disposable file the launcher made inside this helper.
    -- An autosave in any game profile must never be removed.
    if req.path == stagingPath(req) then os.remove(req.path) end
end

local function validPath(path, req)
    if path == stagingPath(req) then return true end
    local base = os.getenv("LOCALAPPDATA")
    if type(path) ~= "string" or not base or #path >= 256 or path:find('[%c"]') then return false end
    local lower = path:lower()
    base = base:lower():gsub("[\\/]+$", "") .. "\\"
    if lower:sub(1, #base) ~= base then return false end
    local rel = lower:sub(#base+1)
    local dir, name = rel:match("^(.*)\\([^\\:]+%.film)$")
    if not dir or #name > 127 or dir:find(":", 1, true) then return false end
    if dir == "halocampaignevolved\\saved\\savedfilms" then return true end
    dir = dir:gsub("^packages\\microsoft%.198377053870b_8wekyb3d8bbwe\\localcache\\local\\", "")
    local save = dir:match("^meteorite\\([^\\]+)\\blamdata\\autosave$")
    return save == "saved" or (save and save:match("^saved_.+$") ~= nil)
end

local function numberAt(f, offset)
    if not f:seek("set", offset) then return nil end
    local b = f:read(4)
    if not b or #b ~= 4 then return nil end
    return b:byte(1) + 256*b:byte(2) + 65536*b:byte(3) + 16777216*b:byte(4)
end

local function sameFilm(req)
    if not (validPath(req.path, req) and type(req.map) == "string" and #req.map <= 32
            and req.map:match("^[A-Z0-9_]+$") and type(req.variant) == "string"
            and req.variant:match("^[a-z_]+$") and #req.variant <= 24
            and type(req.engine) == "number" and req.engine >= 0 and req.engine <= 4
            and type(req.ticks) == "number" and req.ticks > 0) then return false end
    local f = io.open(req.path, "rb")
    if not f then return false end
    local valid = f:read(4) == "_blf" and f:seek("end") == req.bytes
    f:seek("set", 0x210)
    local cu5 = f:read(4) == "flmh"
    local ticks = numberAt(f, cu5 and 0x32c or 0x45c)
    local engine = numberAt(f, cu5 and 0x1708 or 0x1ec8)
    f:seek("set", cu5 and 0x7f8 or 0x92c)
    local raw = (f:read(256) or ""):match("^[^%z]*")
    f:close()
    local code = (raw or ""):match("([^\\/]+)$")
    req.cu5 = cu5
    return valid and code and code:upper() == req.map and ticks == req.ticks and engine == req.engine
end

-- CU5 exposes its film player through the BlamSavedFilm plugin. Enable it
-- just for this local session, never save changes to the player's config.
local SETTINGS = "/Script/BlamSavedFilm.Default__BlamSavedFilmSettings"
local function enablePlayer(req)
    if not req.cu5 then return true end
    local subsystem = FindFirstOf("BlamSavedFilmGameInstanceSubsystem")
    if not UI.valid(subsystem) then return false end
    if subsystem:IsFilmPlaybackSupported() then return true end
    local s = StaticFindObject(SETTINGS)
    if not UI.valid(s) or s.bFilmPlaybackEnabledShipping ~= false then return false end
    s.bFilmPlaybackEnabledShipping = true
    req.restoreSetting = true
    return subsystem:IsFilmPlaybackSupported()
end

local function release(req)
    if req.restoreSetting then
        pcall(function()
            local settings = StaticFindObject(SETTINGS)
            if UI.valid(settings) then settings.bFilmPlaybackEnabledShipping = false end
        end)
    end
    releaseArchive(req)
end

local function clearPlayback(req)
    if req.armed then
        local ok, st = pcall(nativeStatus)
        -- Never disarm a different recording started from the in-game browser.
        if not ok or not st or (st.film_name == req.name and
                (st.play_state == "armed" or (st.play_state == "playing" and not st.film_open))) then
            pcall(command, "cancel_play")
        end
    end
    if req.line and read(handoff) == req.line then os.remove(handoff) end
end

local function finish(req, state)
    if state == "playing" then
        playing = req
    else
        clearPlayback(req)
        release(req)
    end
    status(req, state)
    active = nil
end

local function launch(req, pc)
    if not sameFilm(req) then return finish(req, "changed") end
    local squad = FindFirstOf("MeteoriteSquadLobbyViewModel")
    if UI.valid(squad) then
        local ok, count = pcall(function() return squad:GetNumSquadMembers() end)
        if ok and tonumber(count) and tonumber(count) > 1 then return finish(req, "fireteam") end
    end
    if read(lobby .. "\\native\\pending_join.txt") or read(handoff) then
        return finish(req, "busy")
    end
    local st = nativeStatus()
    if not st then return finish(req, "unavailable") end
    if st.play_state == "armed" or st.play_state == "playing" or st.match_recording_active or st.playback_active then
        return finish(req, "busy")
    end
    local worlds = Maps.worlds({req.map}, true)
    if not worlds or worlds[req.map] == nil then return finish(req, "unavailable") end
    if not worlds[req.map] then return finish(req, "missing_map") end
    local helpers, scenarios = StaticFindObject(HELPERS), StaticFindObject(SCENARIOS)
    if not (UI.valid(helpers) and UI.valid(scenarios)) then return finish(req, "unavailable") end
    if not Maps.register(req.map) then return finish(req, "missing_map") end
    if not enablePlayer(req) then return finish(req, "unavailable") end
    local ok, campaign = UI.prepareCampaignLaunch(pc, helpers, scenarios, req.map, 0)
    if not ok then return finish(req, "map_failed") end

    -- Use the same two-part handoff as the in-game Theater browser. The
    -- native player opens the full path and reads that file's own bookmarks.
    req.line = string.format("%s\t%d\t%s\t%s\n", req.map, req.engine, req.path, req.variant)
    if not write(handoff, req.line) then return finish(req, "unavailable") end
    req.armed = true
    if not command('play_film "' .. req.path .. '"') then return finish(req, "unavailable") end
    st = nativeStatus()
    -- play_film asks Theater to resolve the simulation again. It may have
    -- been unavailable when the mod first initialized at game startup.
    if not st or not st.sim_resolved or not st.launch_hooked
            or st.play_state ~= "armed" or st.film_name ~= req.name then
        return finish(req, "unavailable")
    end
    req.started = os.time()
    status(req, "loading")
    UI.beginCampaignCountdown(campaign)
end

local function tick()
    if playing then
        local pc = UI.playerController()
        if UI.valid(pc) and pc:GetWorld():GetFName():ToString() == "Frontend" then
            release(playing)
            playing = nil
        end
        -- A second selection still needs a waiting_menu reply while the
        -- first film is on screen. Only the menu may claim a new request.
    end
    if active then
        local st = nativeStatus()
        local elapsed = os.time() - active.started
        if st and st.play_state == "error" then
            return finish(active, "incompatible")
        end
        if st and st.play_state == "playing" and st.film_name == active.name then
            -- The initial "playing" only means the descriptor was accepted.
            -- Actual playback can be tens of seconds behind it or fail entirely.
            local frame = tonumber(st.tick) or 0
            if st.film_open and st.playback_active and tonumber(st.total_ticks) == active.ticks then
                if active.frame and frame > active.frame then return finish(active, "playing") end
                active.frame = frame
            end
            if not st.film_open and not st.playback_active and elapsed > 18 then
                local pc = UI.playerController()
                if UI.valid(pc) and pc:GetWorld():GetFName():ToString() == active.map then
                    -- An unsupported header can leave a loaded map behind a
                    -- black loading overlay. Return only our own solo launch.
                    local flow = FindFirstOf("BlamGameFlowSubsystem")
                    if UI.valid(flow) then pcall(function() flow:LeaveGame() end) end
                    return finish(active, "incompatible")
                end
            end
        end
        if elapsed > 150 then
            return finish(active, "timed_out")
        end
        return
    end
    local raw = read(pending)
    if not raw then return end
    Json = Json or dofile(lobby .. "\\Scripts\\json.lua")
    local ok, req = pcall(Json.decode, raw)
    if not ok or type(req) ~= "table" or type(req.id) ~= "string" or not req.id:match("^%x+%-%x+$") then
        os.remove(pending)
        return
    end
    if type(req.at) ~= "number" or os.time() - req.at >= 600 or os.time() < req.at then
        os.remove(pending)
        releaseArchive(req)
        return status(req, "expired")
    end
    if not pcall(setup) then
        os.remove(pending)
        releaseArchive(req)
        return status(req, "unavailable")
    end
    local pc = UI.playerController()
    if not UI.valid(pc) then return end
    local world = pc:GetWorld():GetFName():ToString()
    if playing or world ~= "Frontend" then
        if world and world ~= "" and world ~= "Entry" and world ~= "None" then
            status(req, "waiting_menu")
        end
        return
    end
    if not UI.startupReady() or not UI.valid(UI.liveWidget("WBP_MainMenu_C", function(w)
        if not w:IsVisible() then return false end
        local known, activated = pcall(function() return w:IsActivated() end)
        return not known or activated
    end)) then return status(req, "waiting") end
    if UI.shadersCompiling() then return status(req, "shaders") end

    -- Cancellation deletes play.json. Only the successful rename wins.
    os.remove(claim)
    if not os.rename(pending, claim) then return end
    local captured = read(claim)
    os.remove(claim)
    if captured ~= raw then
        if captured and not read(pending) then write(pending, captured) end
        return
    end
    req.armed, req.line, req.restoreSetting, req.frame = nil, nil, nil, nil
    active = req
    if type(req.path) ~= "string" then return finish(req, "changed") end
    req.path = req.path:gsub("/", "\\")
    req.name = req.path:match("([^\\]+)$")
    launch(req, pc)
end

local function poll()
    local ok, err = pcall(tick)
    if not ok then
        if active then
            finish(active, "unavailable")
        else
            print("[MJOLNIR Replay] " .. tostring(err) .. "\n")
        end
    end
    ExecuteInGameThreadWithDelay(1000, poll)
end

ExecuteInGameThreadWithDelay(1000, poll)
