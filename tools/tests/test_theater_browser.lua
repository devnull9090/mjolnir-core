-- Standalone unit tests for MJOLNIR Theater Browser (`WBP_MJOLNIRTheaterBrowser` logic).
-- Runs under Lua / LuaJIT: lua tools/tests/test_theater_browser.lua

local TB = dofile("mods/MJOLNIRLobby/Scripts/theater_browser.lua")

local function eq(a, b, msg)
    if a ~= b then
        error(string.format("%s: expected %s, got %s", msg or "assert", tostring(b), tostring(a)), 2)
    end
end

local sampleJson = [[
{
  "count": 3,
  "films": [
    {
      "film_name": "asq_megalo--1_bgl_1005cce0_dist-server_6B1DEFB7.film",
      "path": "C:\\films\\asq_megalo--1_bgl_1005cce0_dist-server_6B1DEFB7.film",
      "bytes": 377824,
      "valid": true,
      "map_code": "BGL",
      "game_type": "Slayer",
      "tick_count": 5273,
      "tick_rate": 60,
      "duration_ms": 87883,
      "engine_index": 2,
      "recorded": " on bgl, Saturday December 12, 2026 03:15:00",
      "players": ["SpartanA", "SpartanB"],
      "player_count": 2,
      "bookmarks": 0,
      "replay_id": "",
      "replay_url": ""
    },
    {
      "film_name": "forge_zan_clip.film",
      "path": "C:\\films\\forge_zan_clip.film",
      "bytes": 1572864,
      "valid": true,
      "map_code": "ZAN",
      "game_type": "Forge",
      "tick_count": 10800,
      "tick_rate": 60,
      "duration_ms": 180000,
      "engine_index": 3,
      "recorded": "Saturday December 12, 2026 04:00:00",
      "players": ["BuilderOne"],
      "player_count": 1,
      "bookmarks": 3,
      "replay_id": "rep-zan-1",
      "replay_url": "https://mjolnircore.com/replays/rep-zan-1"
    },
    {
      "film_name": "broken.film",
      "path": "C:\\films\\broken.film",
      "bytes": 64,
      "valid": false,
      "map_code": "",
      "game_type": "",
      "tick_count": 0,
      "tick_rate": 60,
      "duration_ms": 0,
      "engine_index": 0,
      "recorded": "",
      "players": [],
      "player_count": 0,
      "bookmarks": 0,
      "replay_id": "",
      "replay_url": ""
    }
  ]
}
]]

local films = TB.parseFilmsJson(sampleJson)
eq(#films, 3, "parsed 3 films")
eq(films[1].map_code, "BGL", "film 1 map_code")
eq(films[1].tick_count, 5273, "film 1 tick_count")
eq(#films[1].players, 2, "film 1 player count")
eq(films[1].players[2], "SpartanB", "film 1 second player")
eq(films[2].replay_url, "https://mjolnircore.com/replays/rep-zan-1", "film 2 replay_url")

local maps = {
    { code = "BGL", title = "Blood Gulch (Classic CE)" },
    { code = "ZAN", title = "Zanzibar" },
}
eq(TB.resolveMapTitle("BGL", maps), "BLOOD GULCH", "resolveMapTitle strips Classic CE")
eq(TB.resolveMapTitle("XYZ", maps), "XYZ", "resolveMapTitle fallback")

eq(TB.formatDuration(0), "0:00", "0s")
eq(TB.formatDuration(87883), "1:27", "87.8s")
eq(TB.formatDuration(3665000), "1:01:05", "1h 1m 5s")

eq(TB.formatBytes(377824), "369.0 KiB", "KiB formatting")
eq(TB.formatBytes(1572864), "1.50 MiB", "MiB formatting")
eq(TB.formatRecorded(" on bgl, Saturday December 12, 2026 03:15:00"), "SATURDAY DECEMBER 12, 2026 03:15:00", "recorded strips leading 'on map,'")

eq(#TB.filterFilms(films, "all", "", maps), 3, "all filter")
eq(#TB.filterFilms(films, "mp", "", maps), 1, "mp filter")
eq(#TB.filterFilms(films, "forge", "", maps), 1, "forge filter")
eq(#TB.filterFilms(films, "shared", "", maps), 1, "shared filter")
eq(#TB.filterFilms(films, "bookmarked", "", maps), 1, "bookmarked filter")

local searched = TB.filterFilms(films, "all", "gulch spartanb", maps)
eq(#searched, 1, "multi-token map+player search")
eq(searched[1].map_code, "BGL", "search hit")

local row1 = TB.rowModel(films[1], maps)
eq(row1.code, "BGL", "row1 code")
eq(row1.title, "BLOOD GULCH  /  SLAYER", "row1 title")
eq(row1.badge, "LOCAL", "row1 badge")

local row2 = TB.rowModel(films[2], maps)
eq(row2.badge, "ON HUB", "row2 shared badge")

local row3 = TB.rowModel(films[3], maps)
eq(row3.badge, "INVALID", "row3 invalid badge")

local tierShared = TB.tierInfo(films[2])
eq(tierShared, "ON MJOLNIR HUB", "tierInfo shared")

local cu5 = {
    { valid = true, engine_index = 1, map_code = "BGL" },
    { valid = true, engine_index = 2, map_code = "CHL" },
    { valid = true, engine_index = 3, map_code = "A30", game_type = "campaign" },
    { valid = true, engine_index = 4, map_code = "SUR_CESSPOOL", game_type = "firefight" },
}
eq(#TB.filterFilms(cu5, "mp"), 1, "only multiplayer")
eq(TB.filterFilms(cu5, "forge")[1].map_code, "BGL", "sandbox is Forge")
eq(TB.rowModel(cu5[4]).code, "CES", "distinct Firefight badge")
eq(TB.rowModel(cu5[4]).title, "CESSPOOL  /  FIREFIGHT", "friendly title")
eq(TB.resolveMapTitle("a30_survival"), "ZERO FOUR")
eq(TB.resolveMapTitle("sur_plagueship"), "PLAGUE SHIP")
eq(TB.filterFilms(cu5, "all", "cesspool")[1].map_code, "SUR_CESSPOOL", "full scenario available")
eq(TB.filterFilms(cu5, "all", "sur_cesspool")[1], cu5[4], "scenario ID is also searchable")

for _, n in ipairs({ 0, 1, 48, 49, 64, 93, 150 }) do
    local collection, visited = {}, {}
    for i = 1, n do collection[i] = { path = tostring(i), recorded = "" } end
    local selected = collection[1]
    repeat
        local rows = TB.filmPage(collection, selected)
        assert(#rows <= TB.ROWS)
        selected = nil
        for _, film in ipairs(rows) do
            if film.target then
                local label = TB.rowModel(film).title
                if film.newer then
                    eq(label, "NEWER FILMS")
                    eq(film.target, visited[#visited], "return to the previous boundary")
                else
                    eq(label, "OLDER FILMS")
                    selected = film.target
                end
            else
                visited[#visited + 1] = film
                eq(film, collection[#visited], "visit recordings in date order")
            end
        end
    until not selected
    eq(#visited, n, "every recording reachable")
end

-- Run the real event handler against in-memory IPC. The native function
-- succeeds even when the decoder rejected the file, so check its reply.
local original, files, commands, trips = io.open, {}, {}, 0
io.open = function(path, mode)
    if mode == "rb" and not files[path] then return nil end
    return {
        read = function() return files[path] end,
        write = function(_, value) files[path] = value end,
        close = function() end,
    }
end
local blocked, failLaunch = false, false
local settings = { bFilmPlaybackEnabledShipping = false }
function StaticFindObject(path)
    eq(path, "/Script/BlamSavedFilm.Default__BlamSavedFilmSettings")
    return settings
end
function FindFirstOf(class)
    eq(class, "BlamSavedFilmGameInstanceSubsystem")
    return { IsFilmPlaybackSupported = function() return not blocked and settings.bFilmPlaybackEnabledShipping end }
end
local remove = os.remove
os.remove = function(path) files[path] = nil end
local ctrl = TB.create({
    ui = { valid = function(w) return w ~= nil end },
    theaterNativeDir = "native", loaderDir = "loader",
    hasMap = function() return true end,
    launchTheaterMap = function()
        if failLaunch then return false, "local player unavailable" end
        trips = trips + 1
        return true
    end,
})
ctrl.screen = {}
ctrl.nativeReady = true
ctrl.nativeExports = { exec = function() commands[#commands + 1] = files["native\\theater_cmd.txt"] end }
ctrl.selected = { valid = true, film_name = "one.filmhce", path = "films\\one.filmhce", map_code = "BGL", engine_index = 2 }
for _, status in ipairs({
    '{}', '{"play_state":"error","play_error":"archive_failed"}',
    '{"play_state":"armed","sim_resolved":true,"launch_hooked":true,"film_name":"other.filmhce"}',
    '{"play_state":"armed","sim_resolved":true,"launch_hooked":false,"film_name":"one.filmhce"}',
    '{"play_state":"armed","sim_resolved":false,"launch_hooked":true,"film_name":"one.filmhce"}'
}) do
    files["native\\theater_status.json"] = status
    ctrl.handleEvent("play")
    eq(commands[#commands], "cancel_play\n", "reject stale or failed playback")
    eq(files["loader\\pending_theater.txt"], nil, "no stale travel")
    eq(trips, 0, "stay in Theater")
end
files["native\\theater_status.json"] = '{"play_state":"armed","sim_resolved":true,"launch_hooked":true,"film_name":"one.filmhce"}'
blocked = true
ctrl.handleEvent("play")
eq(trips, 0, "unsupported playback stays on the browser")
eq(settings.bFilmPlaybackEnabledShipping, false, "failed player check restores the default")
blocked, failLaunch = false, true
ctrl.handleEvent("play")
eq(files["loader\\pending_theater.txt"], nil, "failed countdown clears its request")
eq(settings.bFilmPlaybackEnabledShipping, false, "failed launch restores the default")
failLaunch = false
ctrl.handleEvent("play")
eq(trips, 1, "confirmed film opens once")
eq(files["loader\\pending_theater.txt"], "BGL\t2\tfilms\\one.filmhce\t\n", "handoff retains archive identity")
eq(files["native\\last_film.txt"], nil, "only native launch can update the playing film")
ctrl.updatePlayback(true)
eq(settings.bFilmPlaybackEnabledShipping, true, "countdown is still in the menu")
ctrl.updatePlayback(false)
ctrl.updatePlayback(true)
eq(settings.bFilmPlaybackEnabledShipping, false, "restore on return to menu")
ctrl.screen = {}
settings.bFilmPlaybackEnabledShipping = true
files["loader\\pending_theater.txt"] = nil
ctrl.handleEvent("play")
files["loader\\pending_theater.txt"] = "another request"
ctrl.updatePlayback(false)
ctrl.updatePlayback(true)
eq(settings.bFilmPlaybackEnabledShipping, true, "leave an existing setting alone")
ctrl.screen = {}
local prior = #commands
ctrl.handleEvent("play")
ctrl.handleEvent("back")
eq(#commands, prior, "neither a second Play nor Back cancels the launcher's request")
eq(files["loader\\pending_theater.txt"], "another request")

local realTime = os.time
local time = 10
os.time = function() return time end
ctrl.screen = {}
settings.bFilmPlaybackEnabledShipping = false
files["loader\\pending_theater.txt"] = nil
ctrl.handleEvent("play")
time = time + 151
ctrl.updatePlayback(true)
eq(files["loader\\pending_theater.txt"], nil, "stalled countdown relinquishes its handoff")
eq(settings.bFilmPlaybackEnabledShipping, false, "timeout restores player setting")
os.time = realTime

local focus, scrolled
ctrl.screen = { FilmScroll = { ScrollWidgetIntoView = function(_, row) scrolled = row end } }
for i = 0, TB.ROWS - 1 do
    ctrl.screen["FilmRow" .. i] = { SetFocus = function(row) focus = row end }
end
for i = 1, 64 do
    local film = TB.parseFilmsJson('{"films":[{"valid":true,"map_code":"CHL"}]}')[1]
    film.path = "test-" .. i
    ctrl.films[i] = film
end
prior = #commands
ctrl.handleEvent("filter:all")
ctrl.handleEvent("film:" .. (#ctrl.shown - 1))
eq(ctrl.selected, ctrl.films[47], "older page selects the next recording")
eq(focus, ctrl.screen.FilmRow1, "focus the actual film, past the page link")
eq(scrolled, focus)
ctrl.handleEvent("film:0")
eq(ctrl.selected, ctrl.films[46], "back to the last recording on the newer page")
eq(focus, ctrl.screen.FilmRow45)
eq(scrolled, focus)
eq(#commands, prior, "page changes cannot arm playback or sharing")
os.time = function() return time end
ctrl.handleEvent("share")
eq(#commands, prior, "first request only displays the disclosure")
time = time + 9
ctrl.handleEvent("share")
eq(#commands, prior, "confirmation expires")
ctrl.selected = ctrl.films[2]
ctrl.handleEvent("share")
eq(#commands, prior, "changing recordings requires a new confirmation")
local delay = _G.ExecuteInGameThreadWithDelay
_G.ExecuteInGameThreadWithDelay = function(ms, fn)
    eq(ms, 400)
    eq(type(fn), "function")
end
ctrl.handleEvent("share")
_G.ExecuteInGameThreadWithDelay = delay
eq(#commands, prior + 1, "second request shares the selected recording")
os.time = realTime
io.open, os.remove = original, remove

-- A film from another runtime pack says so; an unknown one stays quiet.
local dated = TB.parseFilmsJson('{"runtime":"1.37.0","films":[{"film_name":"a","runtime":"1.36.1"},{"film_name":"b"}]}')
eq(TB.runtimeNote(dated[1]), "RUNTIME 1.36.1, YOU HAVE 1.37.0: MAY PLAY DIFFERENTLY", "runtime note")
eq(TB.runtimeNote(dated[2]), nil, "no stamp, no note")
dated[1].installed_runtime = "1.36.1"
eq(TB.runtimeNote(dated[1]), nil, "same runtime, no note")

eq(TB.uploadNotice("error:open_failed"), "HUB SHARE FAILED: CAN'T OPEN FILM")
eq(TB.uploadNotice("skipped:empty"), "HUB STATUS: EMPTY FILM")
eq(TB.uploadNotice("already_uploaded"), "ALREADY ON MJOLNIR HUB — READY TO OPEN.")

local code = "es-MX"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return code end)
local env = setmetatable({ MJOLNIRLocale = locale, FText = function(text) return text end }, { __index = _G })
env._G = env
local browser = assert(loadfile("mods/MJOLNIRLobby/Scripts/theater_browser.lua", "t", env))()
assert(locale.refresh())
eq(browser.formatRecorded(" on bgl, Saturday December 12, 2026 03:15:00"),
    "SÁBADO 12 DE DICIEMBRE DE 2026 03:15:00")
eq(browser.uploadNotice("error:open_failed"), "NO SE PUDO COMPARTIR EN EL HUB: NO SE PUDO ABRIR LA REPETICIÓN")
eq(browser.uploadNotice("error:post_0"), "NO SE PUDO COMPARTIR EN EL HUB: ERROR DE CONEXIÓN")
eq(browser.uploadNotice("error:put_429"), "NO SE PUDO COMPARTIR EN EL HUB: HTTP 429")
eq(browser.uploadNotice("error:future_Code %1"), "NO SE PUDO COMPARTIR EN EL HUB: future_Code %1")
eq(browser.uploadNotice("skipped:empty"), "ESTADO DEL HUB: REPETICIÓN VACÍA")
eq(browser.uploadNotice("ready_for_optional_share"), "ESTADO DEL HUB: LISTA PARA COMPARTIR")
eq(browser.uploadNotice("future_Status"), "ESTADO DEL HUB: future_Status")
eq(browser.formatRecorded("Grabación del sábado"), "GRABACIÓN DEL SÁBADO")
local roster = browser.parseFilmsJson('{"films":[{"players":[" Martín déjà "]},{"players":" Matías, Déjà "}]}')
eq(roster[1].players[1], "Martín déjà")
eq(roster[2].players[2], "Déjà")
eq(#browser.filterFilms(roster, "all", "déjà "), 2)
eq(#browser.filterFilms(roster, "all", "déjà-vu"), 0)
eq(browser.rowModel(cu5[4]).title, "CESSPOOL  /  TIROTEO")
eq(browser.filterFilms(films, "mp", "asesino", maps)[1], films[1])
eq(browser.filterFilms(films, "mp", "slayer", maps)[1], films[1])
eq(films[1].game_type, "Slayer", "native film metadata is untouched")
local recording = browser.parseFilmsJson(sampleJson)[1]
recording.film_name = "Peña %1 {name}.filmhce"
recording.recorded = "Saturday December 12, 2026 03:15:00"
local visible = browser.create({ ui = { valid = function(w) return w ~= nil end }, mapTitle = maps, loaderDir = "loader" })
visible.screen = {}
for _, key in ipairs({ "CountLabel", "Status", "DetailMode", "StatFileValue", "ShareNoticeText" }) do
    visible.screen[key] = { SetText = function(w, text) w.value = text end }
end
visible.films, visible.query = { recording }, "PEÑA sábado"
visible.localize()
eq(visible.screen.CountLabel.value, "1 GRABACIÓN")
eq(visible.screen.StatFileValue.value, recording.film_name)
assert(visible.screen.DetailMode.value:find("ASESINO"))
visible.handleEvent("share")
assert(visible.screen.ShareNoticeText.value:find("NOMBRES E ID"))
assert(visible.shareConfirm)
code = "en"
assert(locale.refresh())
visible.localize()
eq(visible.shareConfirm, nil, "sharing requires confirmation in the new language")
eq(visible.query, "PEÑA sábado", "the live search query survives a language change")
eq(visible.screen.CountLabel.value, "0 SAVED FILMS")

print("test_theater_browser: all assertions passed")
