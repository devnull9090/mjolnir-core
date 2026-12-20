-- Run from the repository root with lua5.4. Exercise the bundled helper with
-- the actual Lobby modules, in-memory files and stand-ins for UE and native DLLs.
local launcher = "apps/launcher/src-tauri/src/replays/replay.lua"
local lobby = "mods/MJOLNIRLobby/Scripts/"
local json = dofile(lobby .. "json.lua")
local base = [[C:\Users\Test Player\AppData\Local]]
local mods = [[D:\Halo\ue4ss\Mods\]]
local root = mods .. [[MJOLNIRReplay\]]
local native = mods .. [[MJOLNIRTheater\native\]]
local pending, reply = root .. "play.json", root .. "play_status.txt"
local handoff = mods .. [[MJOLNIRLevelLoader\pending_theater.txt]]
local name = "asq_megalo--1_bgl.film"
local other = base .. [[\Meteorite\Saved__mj2\BlamData\autosave\]] .. name
local primary = base .. [[\Meteorite\Saved\BlamData\autosave\]] .. name
local checks = 0

local function eq(actual, expected)
    assert(actual == expected, "expected " .. tostring(expected) .. ", got " .. tostring(actual))
    checks = checks + 1
end

local function film(cu5)
    local buf = "_blf" .. ("\0"):rep(8192 - 4)
    local function put(offset, s) buf = buf:sub(1,offset) .. s .. buf:sub(offset + #s + 1) end
    if cu5 then put(0x210, "flmh") end
    put(cu5 and 0x32c or 0x45c, string.pack("<I4", 3600))
    put(cu5 and 0x1708 or 0x1ec8, string.pack("<I4", 2))
    put(cu5 and 0x7f8 or 0x92c, [[levels\multi\bgl]])
    return buf
end

local function session(cu5)
    local s = {
        at = 100, world = "Frontend", signedIn = true, ready = true, menu = true, shaders = 0,
        size = 1, map = true, register = true, hook = true, countdowns = 0, commands = {},
        state = "idle", lastFilm = "", files = {[primary] = film(cu5), [other] = film(cu5)},
    }
    local files = s.files
    local env = setmetatable({}, {__index = _G})
    env.os = {
        getenv = function(key) if key == "LOCALAPPDATA" then return base end end,
        time = function() return s.at end, clock = os.clock,
        remove = function(path) files[path] = nil return true end,
        rename = function(a, b)
            if s.cancel then files[pending] = nil end
            if not files[a] or files[b] then return nil end
            files[b], files[a] = files[a], nil
            return true
        end,
    }
    env.io = {open = function(path, mode)
        if mode == "wb" then
            assert(path:sub(1,#mods) == mods, "wrote outside Mods")
            if s.denyWrite == path then return nil end
            return {
                write = function(_, data) files[path] = data return true end,
                close = function() return true end,
            }
        end
        local data, pos = files[path], 0
        if not data then return nil end
        return {
            read = function(_, n)
                if pos >= #data then return nil end
                local result = data:sub(pos + 1, n == "*a" and #data or pos + n)
                pos = pos + #result
                return result
            end,
            seek = function(_, whence, offset) pos = whence == "end" and #data or offset return pos end,
            close = function() return true end,
        }
    end}
    env.debug = {getinfo = function() return {source = "@" .. root .. [[Scripts\main.lua]]} end}
    env.dofile = function(path)
        local file = assert(path:match("([^\\]+)$"))
        assert(file == "campaign_launch.lua" or path == mods .. [[MJOLNIRLobby\Scripts\]] .. file)
        return assert(loadfile(lobby .. file, "t", env))()
    end
    env.print = function(text)
        if text:match("^%[MJOLNIR Replay%]") then error(text) end
    end
    env.ExecuteInGameThreadWithDelay = function(ms, fn) assert(ms == 1000) s.tick = fn end
    local function object(t)
        t = t or {}
        t.IsValid = function() return true end
        t.GetAddress = function() return 123 end
        t.GetFName = function() return {ToString = function() return s.world end} end
        return t
    end
    local pc = object({GetWorld = function() return object() end})
    local engine = object({GameViewport = {GameInstance = {LocalPlayers = {{PlayerController = pc}}}}})
    env.FName = function(value) return value end
    s.settings = object({bFilmPlaybackEnabledShipping = false})
    env.FindFirstOf = function(class)
        if class == "BlamSavedFilmGameInstanceSubsystem" and cu5 then
            return object({IsFilmPlaybackSupported = function()
                return not s.noPlayback and s.settings.bFilmPlaybackEnabledShipping
            end})
        end
        if class == "BlamGameFlowSubsystem" and cu5 then
            return object({LeaveGame = function() s.left = true end})
        end
        if class == "GameEngine" and s.ready then return engine end
        if class == "MeteoriteSquadLobbyViewModel" then
            return object({GetNumSquadMembers = function() return s.size end})
        end
        if class == "MeteoriteInstallPSOProgressSubsystem" then return object({PSOProgress = s.shaders}) end
    end
    env.FindAllOf = function(class)
        local title = class == "WBP_TitleMenu_C"
        return {object({
            IsVisible = function() return (title and not s.signedIn) or (not title and s.signedIn) end,
            IsActivated = function() return title or s.menu end,
            ArePSOsOrInstallBusy = function(_, out) out.NewParam = s.psoBusy end,
        })}
    end
    local function ignore() end
    local function countdown()
        if s.fail then error("countdown unavailable") end
        s.countdowns = s.countdowns + 1
    end
    local setup = object({
        ScenarioRow = {}, GetCampaignDataAssetForMode = function(_, out) out.CampaignDataAsset = object() end,
        CanLoadLevel = function(_, out) out.CanLoad = not s.refuse end,
    })
    local helpers = object({
        SetCampaignMode = ignore, GetCampaignSetup = function(_, _, _, out) out.CampaignSetup = setup end,
        SelectedMission = ignore, SelectedDifficulty = ignore, SelectedInsertionPoint = ignore,
        SetClientLobbyMission = function(_, _, row) s.selected = row end,
        SetClientLobbyDifficulty = ignore, StartCountdown = countdown,
    })
    local gm = object({
        SetCampaignMode = function(_, _, _, _, out) out.CampaignSetup = setup end,
        StartCountdown = function()
            assert(setup.ScenarioRow.ScenarioName == "BGL")
            s.usedCU5 = true
            countdown()
        end,
    })
    env.StaticFindObject = function(path)
        if path:find("Default__BlamSavedFilmSettings", 1, true) then return s.settings end
        if path:find("BPFL_GameModeMenuHelpers", 1, true) then if cu5 then return gm end return nil end
        if path:find("BPFL_CampaignMenuHelpers", 1, true) then return helpers end
        return object()
    end
    env.package = {loadlib = function(_, fn)
        if fn == "mjolnir_map_call" then
            return function(cmd, request)
                if cmd == "mjolnir_worlds_known" and request == "BGL\n" then
                    return s.map and "ok\nBGL 1\n" or "ok\nBGL 0\n"
                end
                if cmd == "mjolnir_scenario_add" and request:find(" BGL ", 1, true) then
                    return s.register and "ok added\n" or "error failed\n"
                end
            end
        elseif fn == "mjolnir_theater_init" then return ignore
        elseif fn == "mjolnir_theater_exec_cmd" then
            return function()
                local line = files[native .. "theater_cmd.txt"]
                table.insert(s.commands, line)
                if line == "cancel_play\n" then
                    s.state = "idle"
                else
                    s.lastFilm = assert(line:match('^play_film ".*\\([^\\"]+)"\n$'))
                    s.state = "armed"
                end
            end
        elseif fn == "mjolnir_theater_poll_status" then
            return function()
                files[native .. "theater_status.json"] = string.format(
                    '{"play_state":"%s","film_name":"%s","launch_hooked":%s,"sim_resolved":%s,' ..
                    '"film_open":%s,"playback_active":%s,"tick":%d,"total_ticks":%d}',
                    s.state, s.lastFilm, tostring(s.hook), tostring(s.state ~= "idle"),
                    tostring(s.open == true),tostring(s.playing == true),s.frame or 0,s.total or 3600)
            end
        end
    end}
    function s.queue(path)
        local escaped = (path or other):gsub("\\", "\\\\")
        files[pending] = string.format(
            '{"id":"abc-12","at":100,"path":"%s","bytes":8192,"map":"BGL","ticks":3600,"engine":2,"variant":"slayer"}',
            escaped)
    end
    function s.check(expected)
        s.tick()
        local result = files[reply] and json.decode(files[reply])
        if result then eq(result.id, "abc-12") end
        eq(result and result.state, expected)
    end
    assert(loadfile(launcher, "t", env))()
    s.queue()
    return s
end

-- Timing and exact file identity. The default save holds a namesake.
local s = session()
s.ready = false
s.check(nil)
s.ready, s.world = true, "MapInProgress"
s.check("waiting_menu")
s.world, s.signedIn = "Frontend", false
s.check("waiting")
s.signedIn, s.menu = true, false
s.check("waiting")
s.menu, s.shaders = true, 500
s.check("shaders")
s.shaders, s.psoBusy = 0, true
s.check("shaders")
eq(#s.commands, 0)
s.psoBusy = false
s.check("loading")
eq(s.files[pending], nil)
eq(s.commands[1], 'play_film "' .. other .. '"\n')
eq(s.files[handoff], "BGL\t2\t" .. other .. "\tslayer\n")
eq(s.selected, "BGL")
eq(s.countdowns, 1)
s.check("loading")
s.state = "playing"
s.check("loading")
s.open, s.playing, s.world = true, true, "BGL"
s.check("loading")
s.check("loading")
s.frame = 37
s.check("playing")
s.check("playing")
eq(#s.commands, 1)
eq(s.countdowns, 1)
eq(s.files[other], film(false))
eq(s.files[primary], film(false))

for _, path in ipairs({
    primary,
    base .. [[\Packages\Microsoft.198377053870B_8wekyb3d8bbwe\LocalCache\Local\Meteorite\Saved_solo\BlamData\autosave\]] .. name,
    base .. [[\HaloCampaignEvolved\Saved\SavedFilms\]] .. name,
}) do
    s = session(true)
    s.files[path] = film(true)
    s.queue(path)
    s.check("loading")
    eq(s.commands[1], 'play_film "' .. path .. '"\n')
    eq(s.usedCU5, true)
end

for _, path in ipairs({
    [[C:\Other\]] .. name,
    base .. [[\Meteorite\Saved\BlamData\autosave\..\]] .. name,
    primary .. ".txt",
    primary .. ":extra.film",
    base .. [[\Meteorite\Other\BlamData\autosave\]] .. name,
    primary .. ("a"):rep(200) .. ".film",
}) do
    s = session()
    s.files[path] = film(false)
    s.queue(path)
    s.check("changed")
    eq(#s.commands, 0)
end

for _, test in ipairs({
    {"expired", function(t) t.at = 700 end},
    {"expired", function(t) t.at = 99 end},
    {"changed", function(t) t.files[other] = nil end},
    {"changed", function(t) t.files[other] = film(false):sub(1, 8191) end},
    {"changed", function(t) t.files[other] = film(false):gsub("bgl", "sdw") end},
    {"changed", function(t) t.files[pending] = t.files[pending]:gsub("3600", "3601") end},
    {"changed", function(t) t.files[pending] = t.files[pending]:gsub('"engine":2', '"engine":3') end},
    {"fireteam", function(t) t.size = 2 end},
    {"busy", function(t) t.files[handoff] = "someone else" end},
    {"busy", function(t) t.files[mods .. [[MJOLNIRLobby\native\pending_join.txt]] ] = "joining" end},
    {"busy", function(t) t.state = "armed" end},
    {"missing_map", function(t) t.map = false end},
    {"missing_map", function(t) t.register = false end},
    {"map_failed", function(t) t.refuse = true end},
    {"unavailable", function(t) t.denyWrite = handoff end},
}) do
    s = session(true)
    test[2](s)
    s.check(test[1])
    eq(s.files[pending], nil)
    eq(s.countdowns, 0)
    eq(#s.commands, 0)
end

s = session()
s.files[pending] = "bad request"
s.check(nil)
eq(s.files[pending], nil)
s = session()
s.cancel = true
s.check(nil)
eq(s.countdowns, 0)
eq(#s.commands, 0)
for _, key in ipairs({"hook", "fail"}) do
    s = session()
    s[key] = key == "fail"
    s.check("unavailable")
    eq(s.commands[2], "cancel_play\n")
    eq(s.countdowns, 0)
    eq(s.files[handoff], nil)
end
s = session()
s.check("loading")
s.state = "error"
s.check("incompatible")
eq(s.files[handoff], nil)
s = session()
s.check("loading")
s.at = 251
s.check("timed_out")
eq(s.files[handoff], nil)
eq(s.commands[2], "cancel_play\n")
s = session()
s.check("loading")
s.at, s.lastFilm, s.files[handoff] = 251, "manual.film", "manual request"
s.check("timed_out")
eq(s.files[handoff], "manual request")
eq(#s.commands, 1)
-- CU5 doesn't count descriptor acceptance or a map sitting at tick zero.
-- A rejected replay returns to the frontend without altering the source.
s = session(true)
s.check("loading")
eq(s.settings.bFilmPlaybackEnabledShipping, true)
s.state, s.world, s.at = "playing", "BGL", 120
s.check("incompatible")
eq(s.left, true)
eq(s.settings.bFilmPlaybackEnabledShipping, false)
eq(s.files[other],film(true))
eq(s.commands[2],"cancel_play\n")

s = session(true)
s.noPlayback = true
s.check("unavailable")
eq(s.settings.bFilmPlaybackEnabledShipping, false)
eq(#s.commands,0)

s = session(true)
local staged = root .. "play-abc-12.film"
s.files[staged] = film(true)
s.queue(staged)
s.check("loading")
s.state, s.open, s.playing, s.world = "playing", true, true, "BGL"
s.frame, s.total = 50, 9999
s.check("loading")
s.total = 3600
s.check("loading")
s.frame = 51
s.check("playing")
eq(s.files[staged],film(true))
s.world = "Frontend"
s.check("playing")
eq(s.files[staged],nil)
eq(s.settings.bFilmPlaybackEnabledShipping, false)

s = session(true)
s.settings.bFilmPlaybackEnabledShipping = true
s.check("loading")
s.state = "error"
s.check("incompatible")
eq(s.settings.bFilmPlaybackEnabledShipping,true)
print("Launcher replay tests passed (" .. checks .. " checks)")
