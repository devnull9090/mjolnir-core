-- In-game Saved Films browser (`WBP_MJOLNIRTheaterBrowser`).
-- Pure formatting, filtering, and JSON parsing functions can be required and
-- unit tested directly under Lua / LuaJIT without UE4SS.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local M = {}

-- Windows %s includes 0xA0, which can end a player name or search term.
local function trim(text)
    return (text:gsub("^[ \t-\r]+", ""):gsub("[ \t-\r]+$", ""))
end

M.CLASS = "/Game/MJOLNIR/UI/WBP_MJOLNIRTheaterBrowser.WBP_MJOLNIRTheaterBrowser_C"
M.ROWS = 48

local WHITE = { R = 1.0, G = 1.0, B = 1.0, A = 1.0 }
local ACCENT = { R = 0.55, G = 0.85, B = 1.0, A = 1.0 }
local GOLD = { R = 1.0, G = 0.80, B = 0.35, A = 1.0 }
local GREY = { R = 0.62, G = 0.68, B = 0.74, A = 1.0 }
local GREEN = { R = 0.42, G = 0.90, B = 0.62, A = 1.0 }
local RED = { R = 0.96, G = 0.42, B = 0.42, A = 1.0 }
local NORMAL_BG = { R = 1.0, G = 1.0, B = 1.0, A = 1.0 }
local ZEBRA_BG = { R = 1.12, G = 1.18, B = 1.24, A = 1.0 }
local SELECTED_BG = { R = 3.0, G = 3.5, B = 3.5, A = 1.0 }

-------------------------------------------------------------------------------
-- Minimal self-contained JSON decoder (arrays, objects, strings, numbers, bool)
-------------------------------------------------------------------------------

local function skipWs(s, i)
    local _, nextI = s:find("^[ \t\r\n]*", i)
    return (nextI or (i - 1)) + 1
end

local parseValue

local function parseString(s, i)
    if s:sub(i, i) ~= '"' then return nil, i end
    i = i + 1
    local out = {}
    local n = #s
    while i <= n do
        local b = s:byte(i)
        if b == 34 then -- '"'
            return table.concat(out), i + 1
        elseif b == 92 then -- '\'
            local c = s:sub(i + 1, i + 1)
            if c == '"' or c == "\\" or c == "/" then
                out[#out + 1] = c
                i = i + 2
            elseif c == "n" then
                out[#out + 1] = "\n"
                i = i + 2
            elseif c == "r" then
                out[#out + 1] = "\r"
                i = i + 2
            elseif c == "t" then
                out[#out + 1] = "\t"
                i = i + 2
            elseif c == "b" then
                out[#out + 1] = "\b"
                i = i + 2
            elseif c == "f" then
                out[#out + 1] = "\f"
                i = i + 2
            elseif c == "u" then
                local hex = s:sub(i + 2, i + 5)
                local cp = tonumber(hex, 16) or 63
                if cp < 128 then
                    out[#out + 1] = string.char(cp)
                else
                    out[#out + 1] = "?"
                end
                i = i + 6
            else
                out[#out + 1] = c
                i = i + 2
            end
        else
            local nextEscOrQuote = s:find('["\\]', i)
            if not nextEscOrQuote then return nil, i end
            if nextEscOrQuote > i then
                out[#out + 1] = s:sub(i, nextEscOrQuote - 1)
                i = nextEscOrQuote
            else
                out[#out + 1] = s:sub(i, i)
                i = i + 1
            end
        end
    end
    return nil, i
end

local function parseArray(s, i)
    i = skipWs(s, i + 1)
    local arr = {}
    if s:sub(i, i) == "]" then return arr, i + 1 end
    while i <= #s do
        local v
        v, i = parseValue(s, i)
        if i == nil then return nil, nil end
        arr[#arr + 1] = v
        i = skipWs(s, i)
        local ch = s:sub(i, i)
        if ch == "," then
            i = skipWs(s, i + 1)
        elseif ch == "]" then
            return arr, i + 1
        else
            return nil, i
        end
    end
    return nil, i
end

local function parseObject(s, i)
    i = skipWs(s, i + 1)
    local obj = {}
    if s:sub(i, i) == "}" then return obj, i + 1 end
    while i <= #s do
        local k, v
        k, i = parseString(s, i)
        if not k then return nil, i end
        i = skipWs(s, i)
        if s:sub(i, i) ~= ":" then return nil, i end
        i = skipWs(s, i + 1)
        v, i = parseValue(s, i)
        if i == nil then return nil, nil end
        obj[k] = v
        i = skipWs(s, i)
        local ch = s:sub(i, i)
        if ch == "," then
            i = skipWs(s, i + 1)
        elseif ch == "}" then
            return obj, i + 1
        else
            return nil, i
        end
    end
    return nil, i
end

parseValue = function(s, i)
    i = skipWs(s, i)
    local ch = s:sub(i, i)
    if ch == '"' then
        return parseString(s, i)
    elseif ch == "{" then
        return parseObject(s, i)
    elseif ch == "[" then
        return parseArray(s, i)
    elseif s:sub(i, i + 3) == "true" then
        return true, i + 4
    elseif s:sub(i, i + 4) == "false" then
        return false, i + 5
    elseif s:sub(i, i + 3) == "null" then
        return nil, i + 4
    else
        local numStr = s:match("^%-?%d+%.?%d*[eE]?[+-]?%d*", i)
        if numStr and #numStr > 0 then
            return tonumber(numStr), i + #numStr
        end
    end
    return nil, nil
end

function M.decodeJson(raw)
    if type(raw) ~= "string" or raw == "" then return nil end
    local val, nextI = parseValue(raw, 1)
    if nextI == nil then return nil end
    return val
end

-------------------------------------------------------------------------------
-- Pure helpers (unit tested without UE4SS)
-------------------------------------------------------------------------------

function M.parseFilmsJson(raw)
    local doc = M.decodeJson(raw)
    if type(doc) ~= "table" or type(doc.films) ~= "table" then return {} end
    local out = {}
    for _, f in ipairs(doc.films) do
        if type(f) == "table" then
            local plist = {}
            if type(f.players) == "table" then
                for _, p in ipairs(f.players) do
                    local s = trim(tostring(p or ""))
                    if s ~= "" then plist[#plist + 1] = s end
                end
            elseif type(f.players) == "string" and f.players ~= "" then
                for part in f.players:gmatch("[^,]+") do
                    local s = trim(part)
                    if s ~= "" then plist[#plist + 1] = s end
                end
            end
            out[#out + 1] = {
                film_name = tostring(f.film_name or ""),
                path = tostring(f.path or ""),
                bytes = tonumber(f.bytes) or 0,
                valid = f.valid == true,
                map_code = tostring(f.map_code or ""),
                game_type = tostring(f.game_type or ""),
                tick_count = tonumber(f.tick_count) or 0,
                tick_rate = tonumber(f.tick_rate) or 60,
                duration_ms = tonumber(f.duration_ms) or 0,
                engine_index = tonumber(f.engine_index) or 0,
                recorded = tostring(f.recorded or ""),
                players = plist,
                player_count = tonumber(f.player_count) or #plist,
                bookmarks = tonumber(f.bookmarks) or 0,
                replay_id = tostring(f.replay_id or ""),
                replay_url = tostring(f.replay_url or ""),
                runtime = tostring(f.runtime or ""),
                installed_runtime = tostring(doc.runtime or ""),
            }
        end
    end
    return out
end

--- A film recorded with another CE runtime pack may play differently: that
--- pack holds the weapon tuning. nil when it matches or is not known.
function M.runtimeNote(film)
    local was, is = film.runtime or "", film.installed_runtime or ""
    if was == "" or is == "" or was == is then return nil end
    return L("theater.runtime", "RUNTIME {recorded}, YOU HAVE {installed}: MAY PLAY DIFFERENTLY",
        { recorded = was, installed = is })
end

function M.formatDuration(ms)
    local n = math.floor((tonumber(ms) or 0) / 1000)
    if n < 0 then n = 0 end
    local h = math.floor(n / 3600)
    local m = math.floor((n % 3600) / 60)
    local s = n % 60
    if h > 0 then
        return string.format("%d:%02d:%02d", h, m, s)
    end
    return string.format("%d:%02d", m, s)
end

function M.formatBytes(bytes)
    local b = tonumber(bytes) or 0
    if b >= 1024 * 1024 then
        return string.format("%.2f MiB", b / (1024 * 1024))
    elseif b >= 1024 then
        return string.format("%.1f KiB", b / 1024)
    end
    return string.format("%d B", b)
end

-- Only the known film-header date shape is structured text. Keep
-- arbitrary descriptions and custom film names as supplied.
local function dateNames()
    return {
        Sunday = L("theater.sun", "Sunday"), Monday = L("theater.mon", "Monday"),
        Tuesday = L("theater.tue", "Tuesday"), Wednesday = L("theater.wed", "Wednesday"),
        Thursday = L("theater.thu", "Thursday"), Friday = L("theater.fri", "Friday"),
        Saturday = L("theater.sat", "Saturday"),
        January = L("theater.jan", "January"), February = L("theater.feb", "February"),
        March = L("theater.mar", "March"), April = L("theater.apr", "April"),
        May = L("theater.may", "May"), June = L("theater.jun", "June"),
        July = L("theater.jul", "July"), August = L("theater.aug", "August"),
        September = L("theater.sep", "September"), October = L("theater.oct", "October"),
        November = L("theater.nov", "November"), December = L("theater.dec", "December"),
    }
end
local calendar = dateNames()
L.onChange(function() calendar = dateNames() end)

function M.formatRecorded(raw)
    if type(raw) ~= "string" then return L("theater.date_unknown", "DATE UNKNOWN") end
    local trimmed = trim(raw)
    -- Header description often begins with " on <map>, Saturday December 12, 2026 ..."
    trimmed = trimmed:gsub("^on [^,]+,%s*", "")
    if trimmed == "" then return L("theater.date_unknown", "DATE UNKNOWN") end
    local weekday, month, day, year, time = trimmed:match("^(%a+) (%a+) (%d%d?), (%d%d%d%d) (.+)$")
    if calendar[weekday] and calendar[month] then
        trimmed = L("theater.date", "{weekday} {month} {day}, {year} {time}",
            { weekday = calendar[weekday], month = calendar[month], day = day, year = year, time = time })
    end
    return L.upper(trimmed)
end

-- Firefight scenarios have no entry in the multiplayer map catalog. Keep
-- their scenario IDs for playback and search, and show the in-game names
-- from the CU5 crosswalk (hub/src/lib/firefight.ts).
local FIREFIGHT = {
    A30_SURVIVAL = "ZERO FOUR", SUR_B30_BACKSHORE = "TOUCHDOWN",
    SUR_TWO_BRIDGES = "HIGH ROADS", SUR_C10_NIGHT = "BACKWATER",
    SUR_ZIGGURAT = "ZIGGURAT", SUR_CESSPOOL = "CESSPOOL",
    SUR_PLAGUESHIP = "PLAGUE SHIP", SUR_E10_DOCKINGBAY = "SALVATION",
    SUR_E20_BREAKOUT = "CONVICT", SUR_DELIVERANCE = "DELIVERANCE",
}

function M.resolveMapTitle(code, maps)
    local up = L.upper(tostring(code or ""))
    if up == "" then return L("theater.map_unknown", "UNKNOWN MAP") end
    if FIREFIGHT[up] then return FIREFIGHT[up] end
    if type(maps) == "function" then
        local title = maps(up)
        if type(title) == "string" and title ~= "" then
            return L.upper(title):gsub(" %(CLASSIC CE%)$", "")
        end
    elseif type(maps) == "table" then
        for _, m in ipairs(maps) do
            if type(m) == "table" and L.upper(tostring(m.code or "")) == up then
                local title = m.title or m.name or up
                return L.upper(tostring(title)):gsub(" %(CLASSIC CE%)$", "")
            end
        end
    end
    return up
end

function M.tierInfo(film)
    if not film then return L("theater.unknown", "UNKNOWN"), GREY end
    if film.replay_url and film.replay_url ~= "" then
        return L("theater.on_hub", "ON MJOLNIR HUB"), GREEN
    end
    local bytes = tonumber(film.bytes) or 0
    if bytes > 64 * 1024 * 1024 then
        return L("theater.too_large", "LOCAL ONLY (> 24 MIB GZ)"), GREY
    end
    return L("theater.ready", "READY TO SHARE"), ACCENT
end

local function isForgeFilm(film)
    if tonumber(film.engine_index) == 1 then return true end
    local gt = string.lower(tostring(film.game_type or ""))
    return gt:find("forge", 1, true) ~= nil
end

local function filmMode(film)
    local raw = tostring(film.game_type or "")
    local id = L.lower(raw):gsub(" ", "_")
    if id == "campaign" then return L("theater.campaign", "CAMPAIGN") end
    if id == "firefight" then return L("theater.firefight", "FIREFIGHT") end
    if id == "infection" then return L("theater.infection", "INFECTION") end
    if id == "" then return film.valid and L("ui.multiplayer", "MULTIPLAYER") or L("theater.invalid_film", "INVALID FILM") end
    return L.mode(id, L.upper(raw))
end

function M.filterFilms(films, filterKey, query, maps)
    local fk = string.lower(tostring(filterKey or "all"))
    local q = trim(L.lower(tostring(query or "")))
    local tokens = {}
    if q ~= "" then
        for tok in q:gmatch("[^ \t-\r]+") do
            tokens[#tokens + 1] = tok
        end
    end

    local out = {}
    for _, f in ipairs(films or {}) do
        local keep = true
        if fk == "mp" then
            local engine = tonumber(f.engine_index)
            keep = f.valid and not isForgeFilm(f) and engine ~= 3 and engine ~= 4
        elseif fk == "forge" then
            keep = f.valid and isForgeFilm(f)
        elseif fk == "shared" then
            keep = (f.replay_id and f.replay_id ~= "") or (f.replay_url and f.replay_url ~= "")
        elseif fk == "bookmarked" then
            keep = (tonumber(f.bookmarks) or 0) > 0
        end

        if keep and #tokens > 0 then
            local haystackParts = {
                f.film_name or "",
                f.map_code or "",
                M.resolveMapTitle(f.map_code, maps),
                f.game_type or "",
                f.recorded or "",
                filmMode(f), M.formatRecorded(f.recorded),
            }
            for _, p in ipairs(f.players or {}) do
                haystackParts[#haystackParts + 1] = tostring(p)
            end
            local hay = L.lower(table.concat(haystackParts, " "))
            for _, tok in ipairs(tokens) do
                if not hay:find(tok, 1, true) then
                    keep = false
                    break
                end
            end
        end

        if keep then
            out[#out + 1] = f
        end
    end
    return out
end

-- The existing UI package has 48 focusable rows. Reuse the first/last
-- row to reach adjacent pages only when the results don't fit.
function M.filmPage(films, selected)
    if #films <= M.ROWS then return films end
    local first, size = 1, M.ROWS - 2
    for i, film in ipairs(films) do
        if film == selected then first = i - (i - 1) % size; break end
    end
    local rows = {}
    if first > 1 then rows[1] = { newer = true, target = films[first - 1] } end
    for i = first, math.min(first + size - 1, #films) do rows[#rows + 1] = films[i] end
    if films[first + size] then rows[#rows + 1] = { target = films[first + size] } end
    return rows
end

function M.rowModel(film, maps)
    if film.target then
        return {
            code = film.newer and "<<" or ">>", title = film.newer and L("theater.newer", "NEWER FILMS") or L("theater.older", "OLDER FILMS"),
            sub = M.formatRecorded(film.target.recorded), duration = "", size = "", badge = "", badgeColor = GREY,
        }
    end
    local code = L.upper(tostring(film.map_code or ""))
    if code == "" then code = "---" end
    local mapTitle = M.resolveMapTitle(film.map_code, maps)
    local mode = filmMode(film)
    local title = mapTitle .. "  /  " .. mode

    local subParts = { M.formatRecorded(film.recorded) }
    local pc = tonumber(film.player_count) or #(film.players or {})
    if pc > 0 then
        subParts[#subParts + 1] = L.plural("theater.players", pc, "{count} PLAYER", "{count} PLAYERS")
    end
    if not film.valid then
        subParts[#subParts + 1] = L("theater.bad_header", "UNSUPPORTED HEADER")
    end

    local badge = L("theater.local", "LOCAL")
    local badgeColor = GREY
    if not film.valid then
        badge = L("theater.invalid", "INVALID")
        badgeColor = RED
    elseif film.replay_url and film.replay_url ~= "" then
        badge = L("ui.on_hub", "ON HUB")
        badgeColor = GREEN
    elseif (tonumber(film.bookmarks) or 0) > 0 then
        badge = L("theater.bookmarks", "{count} BM", { count = film.bookmarks })
        badgeColor = GOLD
    end

    return {
        -- The code pill is three characters wide.
        code = L.clip(FIREFIGHT[code] and mapTitle:gsub(" ", "") or code, 3),
        title = title,
        sub = table.concat(subParts, "  •  "),
        duration = M.formatDuration(film.duration_ms),
        size = M.formatBytes(film.bytes),
        badge = badge,
        badgeColor = badgeColor,
    }
end

-- The browser and Theater HUD run in separate mod packages. Use the
-- same playback translations without loading Theater's HUD in the lobby.
local function shareError(code)
    if code == "open_failed" then return L("playback.error.open", "CAN'T OPEN FILM") end
    if code == "invalid_archive" then return L("playback.error.archive", "INVALID ARCHIVE") end
    if code == "oom" then return L("playback.error.memory", "OUT OF MEMORY") end
    if code == "read_failed" then return L("playback.error.read", "CAN'T READ FILM") end
    if code == "unsupported_recording" then return L("playback.error.format", "UNSUPPORTED RECORDING") end
    if code == "gzip_failed" then return L("playback.error.compression", "COMPRESSION FAILED") end
    if code == "sha256_failed" then return L("playback.error.checksum", "CHECKSUM FAILED") end
    if code == "json_overflow" then return L("playback.error.metadata", "METADATA TOO LARGE") end
    if code == "thread_failed" then return L("playback.error.thread", "CAN'T START UPLOAD") end
    local http = code:match("^post_(%d+)$") or code:match("^put_(%d+)$")
    if http == "0" then return L("playback.error.network", "CONNECTION FAILED") end
    if http then return "HTTP " .. http end
    return code
end

function M.uploadNotice(state)
    if state == "already_uploaded" then return L("theater.exists", "ALREADY ON MJOLNIR HUB — READY TO OPEN."), GREEN end
    if state == "uploaded" then return L("theater.uploaded", "UPLOADED TO MJOLNIR HUB!"), GREEN end
    if state == "local_only:too_large" then
        return L("theater.limit", "FILM EXCEEDS 24 MIB HUB LIMIT (KEPT LOCALLY)."), GOLD
    end
    local code = state:match("^error:(.+)$")
    if code then return L("theater.failed", "HUB SHARE FAILED: {reason}", { reason = shareError(code) }), RED end
    local status = state
    if state == "idle" then status = L("playback.idle", "IDLE")
    elseif state == "skipped:no_film_found" then status = L("playback.no_film", "NO FILM FOUND")
    elseif state == "skipped:empty" then status = L("playback.empty_film", "EMPTY FILM")
    elseif state == "ready_for_optional_share" then status = L("theater.ready", "READY TO SHARE") end
    return L("theater.status", "HUB STATUS: {status}", { status = status }), ACCENT
end

-------------------------------------------------------------------------------
-- Runtime Unreal / Native DLL controller
-------------------------------------------------------------------------------

function M.create(deps)
    deps = deps or {}
    local ui = deps.ui
    local theaterNativeDir = deps.theaterNativeDir
    local loaderDir = deps.loaderDir
    local log = deps.log or function() end

    local ctrl = {
        screen = nil,
        films = {},
        shown = {},
        selected = nil,
        filter = "all",
        query = "",
        uploading = false,
        nativeReady = false,
        nativeExports = nil,
    }

    local function readFile(path)
        local f = io.open(path, "rb")
        if not f then return nil end
        local d = f:read("*a")
        f:close()
        return d
    end

    local function writeFile(path, text)
        local f = io.open(path, "wb")
        if not f then return false end
        f:write(text)
        f:close()
        return true
    end

    local function setText(w, value)
        if not (w and ui.valid(w)) then return end
        pcall(function() w:SetText(FText(tostring(value or ""))) end)
    end

    local function setShown(w, shown)
        if not (w and ui.valid(w)) then return end
        pcall(function() w:SetVisibility(shown and 0 or 1) end)
    end

    local function setTint(w, color)
        if not (w and ui.valid(w)) then return end
        pcall(function() w:SetColorAndOpacity({ SpecifiedColor = color, ColorUseRule = 0 }) end)
    end

    local function ensureNative()
        if ctrl.nativeReady and ctrl.nativeExports then return true end
        local dll = theaterNativeDir .. "\\mjolnir_theater.dll"
        local fnInit = package and package.loadlib and package.loadlib(dll, "mjolnir_theater_init")
        local fnCmd = package and package.loadlib and package.loadlib(dll, "mjolnir_theater_exec_cmd")
        local fnPoll = package and package.loadlib and package.loadlib(dll, "mjolnir_theater_poll_status")
        if not (fnInit and fnCmd) then
            log("theater browser: could not load mjolnir_theater.dll exports")
            return false
        end
        pcall(fnInit)
        ctrl.nativeExports = { exec = fnCmd, poll = fnPoll }
        ctrl.nativeReady = true
        return true
    end

    local function sendCmd(cmd)
        if not ensureNative() then return false end
        if not writeFile(theaterNativeDir .. "\\theater_cmd.txt", cmd .. "\n") then
            return false
        end
        local ok = pcall(ctrl.nativeExports.exec)
        return ok
    end

    -- CU5 can have a working simulation but a disabled saved-film player.
    -- Match the launcher's local replay session. Only change the in-memory
    -- default on Play, and only restore it if this browser changed it.
    local settingsPath = "/Script/BlamSavedFilm.Default__BlamSavedFilmSettings"
    local handoff = loaderDir .. "\\pending_theater.txt"
    local session
    local function enablePlayer(film)
        if not film.path:lower():match("%.filmhce$") then return true end
        local player = FindFirstOf("BlamSavedFilmGameInstanceSubsystem")
        if not ui.valid(player) then return false end
        if player:IsFilmPlaybackSupported() then return true end
        local settings = StaticFindObject(settingsPath)
        if not ui.valid(settings) or settings.bFilmPlaybackEnabledShipping ~= false then return false end
        settings.bFilmPlaybackEnabledShipping = true
        session.restore = true
        return player:IsFilmPlaybackSupported()
    end

    local function restorePlayer()
        if not session then return end
        if session.restore then
            local settings = StaticFindObject(settingsPath)
            if not ui.valid(settings) then return end
            settings.bFilmPlaybackEnabledShipping = false
        end
        session = nil
    end

    function ctrl.updatePlayback(frontend)
        if not session then return end
        if not frontend then
            session.away = true
        elseif session.away or os.time() - session.started > 150 then
            -- A cancelled countdown may leave the map request unconsumed.
            -- A launcher request that arrived later belongs to the launcher.
            if readFile(handoff) == session.line then
                os.remove(handoff)
                local st = M.decodeJson(readFile(theaterNativeDir .. "\\theater_status.json"))
                if st and st.film_name == session.name and st.play_state == "armed" then sendCmd("cancel_play") end
            end
            restorePlayer()
        end
    end

    local function setNotice(text, color)
        local s = ctrl.screen
        if not ui.valid(s) then return end
        if not text or text == "" then
            setShown(s.ShareNotice, false)
            return
        end
        setText(s.ShareNoticeText, text)
        setTint(s.ShareNoticeText, color or ACCENT)
        setShown(s.ShareNotice, true)
    end

    local function findByPath(list, path)
        for _, f in ipairs(list) do
            if f.path == path then return f end
        end
        return nil
    end

    local function drawInspector(film)
        local s = ctrl.screen
        if not ui.valid(s) then return end
        if ui.polish and ui.polish.reflow then ui.polish.reflow(s, "theater") end
        if not film then
            if deps.showCover then pcall(deps.showCover, s, nil, "DetailCover") end
            setText(s.DetailMode, L("ui.theater", "THEATER"))
            setText(s.DetailTitle, L("theater.none", "NO FILM SELECTED"))
            setText(s.DetailRecorded, L("theater.pick", "Select a recording on the left to inspect, watch, or share."))
            setText(s.StatDurationValue, "—")
            setText(s.StatSizeValue, "—")
            setText(s.StatTierValue, "—")
            setText(s.StatBookmarksValue, "—")
            setText(s.StatPlayersValue, "—")
            setText(s.StatFileValue, "—")
            setShown(s.OpenHub, false)
            pcall(function() s.PlayFilm:SetIsEnabled(false) end)
            pcall(function() s.ShareFilm:SetIsEnabled(false) end)
            return
        end

        local title = M.resolveMapTitle(film.map_code, deps.mapTitle)
        local mode = filmMode(film)
        setText(s.DetailMode, string.format("%s  /  %d HZ", mode, tonumber(film.tick_rate) or 60))
        setText(s.DetailTitle, title)
        local note = M.runtimeNote(film)
        setText(s.DetailRecorded, M.formatRecorded(film.recorded) .. (note and "\n" .. note or ""))

        if deps.showCover and film.map_code ~= "" then
            pcall(deps.showCover, s, film.map_code, "DetailCover")
        elseif deps.showCover then
            pcall(deps.showCover, s, nil, "DetailCover")
        end

        setText(s.StatDurationValue, L("theater.ticks", "{duration} ({count} TICKS)",
            { duration = M.formatDuration(film.duration_ms), count = film.tick_count }))
        setText(s.StatSizeValue, M.formatBytes(film.bytes))
        local tierText, tierColor = M.tierInfo(film)
        setText(s.StatTierValue, tierText)
        setTint(s.StatTierValue, tierColor)
        setText(s.StatBookmarksValue, tostring(film.bookmarks))

        local playersText = L("theater.solo", "SOLO / UNKNOWN")
        if #(film.players or {}) > 0 then
            playersText = table.concat(film.players, ", ")
        elseif film.player_count > 0 then
            playersText = L.plural("theater.players", film.player_count, "{count} PLAYER", "{count} PLAYERS")
        end
        setText(s.StatPlayersValue, playersText)
        setText(s.StatFileValue, film.film_name)

        local canPlay = film.valid and film.map_code ~= ""
        pcall(function() s.PlayFilm:SetIsEnabled(canPlay) end)
        pcall(function() s.ShareFilm:SetIsEnabled(film.valid and not ctrl.uploading) end)
        local hasHub = type(film.replay_url) == "string" and film.replay_url ~= ""
        setShown(s.OpenHub, hasHub)
        setText(s.ShareFilmLabel, hasHub and L("theater.check", "RE-CHECK HUB") or L("ui.share_film", "SHARE TO HUB"))
    end

    local function drawList()
        local s = ctrl.screen
        if not ui.valid(s) then return end

        local filterButtons = {
            all = s.FilterAll,
            mp = s.FilterMp,
            forge = s.FilterForge,
            shared = s.FilterShared,
            bookmarked = s.FilterBookmarked,
        }
        for key, btn in pairs(filterButtons) do
            local on = ctrl.filter == key
            pcall(function() btn:SetBackgroundColor(on and SELECTED_BG or NORMAL_BG) end)
        end
        setShown(s.SearchClear, ctrl.query ~= "")

        local matches = M.filterFilms(ctrl.films, ctrl.filter, ctrl.query, deps.mapTitle)
        ctrl.selected = (ctrl.selected and findByPath(matches, ctrl.selected.path)) or matches[1]
        ctrl.shown = M.filmPage(matches, ctrl.selected)
        setText(s.CountLabel, L.plural("theater.films", #matches, "{count} SAVED FILM", "{count} SAVED FILMS"))
        setShown(s.EmptyBox, #matches == 0)
        if #matches == 0 then
            local filtered = #ctrl.films > 0
            setText(s.EmptyTitle, filtered and L("theater.no_matches", "NO MATCHING FILMS") or L("theater.empty", "NO SAVED FILMS FOUND"))
            setText(s.EmptyBody, filtered and L("theater.clear", "Clear your search or choose All Films to see more recordings.")
                or L("theater.record", "Finish a match or open a replay from the Hub, then select Refresh."))
        end

        for i = 0, M.ROWS - 1 do
            local f = ctrl.shown[i + 1]
            local row = s["FilmRow" .. i]
            if f and row and ui.valid(row) then
                local rm = M.rowModel(f, deps.mapTitle)
                local active = ctrl.selected and ctrl.selected.path == f.path
                setText(s["FilmRow" .. i .. "Code"], rm.code)
                setText(s["FilmRow" .. i .. "Title"], rm.title)
                setText(s["FilmRow" .. i .. "Sub"], rm.sub)
                setText(s["FilmRow" .. i .. "Duration"], rm.duration)
                setText(s["FilmRow" .. i .. "Size"], rm.size)
                setText(s["FilmRow" .. i .. "Badge"], rm.badge)
                setTint(s["FilmRow" .. i .. "Badge"], rm.badgeColor)
                setTint(s["FilmRow" .. i .. "Title"], f.target and GOLD or (active and ACCENT or WHITE))
                pcall(function()
                    row:SetBackgroundColor(active and SELECTED_BG or (i % 2 == 1 and ZEBRA_BG or NORMAL_BG))
                end)
                setShown(row, true)
            elseif row and ui.valid(row) then
                setShown(row, false)
            end
        end

        drawInspector(ctrl.selected)
    end

    local function reloadFilms()
        ctrl.clickAt = nil
        if sendCmd("list_films") then
            local raw = readFile(theaterNativeDir .. "\\theater_films.json")
            ctrl.films = M.parseFilmsJson(raw)
        else
            ctrl.films = {}
        end
        drawList()
    end

    local function pollUploadStatus(attempts)
        if not ctrl.uploading or attempts > 150 then
            ctrl.uploading = false
            return
        end
        if ctrl.nativeExports and ctrl.nativeExports.poll then
            pcall(ctrl.nativeExports.poll)
        end
        local raw = readFile(theaterNativeDir .. "\\theater_status.json")
        local st = M.decodeJson(raw)
        local ustate = st and tostring(st.upload_state or "") or ""
        if ustate == "uploading" or ustate == "" then
            ExecuteInGameThreadWithDelay(400, function() pollUploadStatus(attempts + 1) end)
            return
        end

        ctrl.uploading = false
        reloadFilms()
        setNotice(M.uploadNotice(ustate))
        if ustate == "uploaded" or ustate == "already_uploaded" then
            local url = st and tostring(st.last_replay_url or "") or ""
            if url ~= "" and ctrl.selected then
                ctrl.selected.replay_url = url
                drawInspector(ctrl.selected)
            end
        end
    end

    function ctrl.localize()
        if not ui.valid(ctrl.screen) then return end
        -- Require a new disclosure in the selected language before sharing.
        ctrl.shareConfirm = nil
        setNotice(ctrl.uploading and L("theater.uploading", "COMPRESSING & UPLOADING TO MJOLNIR HUB...") or nil)
        setText(ctrl.screen.Status, L("theater.hint", "SELECT A SAVED FILM TO WATCH IN THEATER OR SHARE TO MJOLNIRCORE.COM"))
        drawList()
    end

    function ctrl.isOpen()
        return ui.valid(ctrl.screen)
    end

    function ctrl.close()
        local s = ctrl.screen
        ctrl.shareConfirm = nil
        ctrl.screen = nil
        ctrl.uploading = false
        if ui.valid(s) then
            pcall(function() s:DeactivateWidget() end)
        end
    end

    function ctrl.open()
        if not ensureNative() then
            log("theater browser: native DLL missing")
            return false
        end
        local s = deps.pushScreen(M.CLASS)
        if not ui.valid(s) then
            log("theater browser: could not push " .. M.CLASS)
            return false
        end
        ctrl.screen = s
        ctrl.selected = nil
        ctrl.filter = "all"
        ctrl.query = ""
        ctrl.uploading = false
        pcall(function() s.SearchBox:SetText(FText("")) end)
        setNotice(nil)
        setText(s.Status, L("theater.hint", "SELECT A SAVED FILM TO WATCH IN THEATER OR SHARE TO MJOLNIRCORE.COM"))
        reloadFilms()
        pcall(function() (ctrl.selected and s.FilmRow0 or s.FilterAll):SetFocus() end)
        return true
    end

    function ctrl.handleEvent(event)
        if not ui.valid(ctrl.screen) then return end
        if event ~= "share" then ctrl.shareConfirm = nil end
        local s = ctrl.screen

        if event == "back" then
            ctrl.close()
            return
        elseif event == "refresh" then
            setNotice(nil)
            reloadFilms()
            return
        elseif event == "search" then
            local ok, txt = pcall(function() return s.SearchBox:GetText():ToString() end)
            local q = ok and trim(tostring(txt or "")) or ""
            if q ~= ctrl.query then
                ctrl.query = q
                ctrl.clickAt = nil
                drawList()
            end
            return
        elseif event == "search_clear" then
            pcall(function()
                s.SearchBox:SetText(FText(""))
                s.SearchBox:SetKeyboardFocus()
            end)
            ctrl.query = ""
            ctrl.clickAt = nil
            drawList()
            return
        elseif event == "searched" then
            local ok, focused = pcall(function()
                return s.SearchBox:HasKeyboardFocus() or s.SearchBox:HasFocusedDescendants()
            end)
            if ok and focused and ctrl.selected then
                ctrl.handleEvent("play")
            end
            return
        elseif event == "play" then
            local f = ctrl.selected
            if not (f and f.valid and f.map_code ~= "") then
                setNotice(L("theater.select", "SELECT A VALID SAVED FILM FIRST."), RED)
                return
            end
            if session or readFile(handoff) then
                setNotice(L("theater.starting", "ANOTHER FILM IS ALREADY STARTING."), RED)
                return
            end
            local installed = deps.hasMap and deps.hasMap(f.map_code)
            if not installed then
                if deps.openDownload then
                    local started = deps.openDownload(f.map_code, L("theater.requires", "THIS FILM NEEDS {map} INSTALLED TO PLAY.",
                        { map = M.resolveMapTitle(f.map_code, deps.mapTitle) }))
                    if started then return end
                end
                setNotice(L("theater.missing", "MAP {code} IS NOT INSTALLED ON THIS PC.", { code = L.upper(f.map_code) }), RED)
                return
            end
            -- A successful DLL call can still reject a damaged recording.
            -- The native launch writes last_film.txt only after it opens.
            local sent = sendCmd('play_film "' .. f.path .. '"')
            local st = sent and M.decodeJson(readFile(theaterNativeDir .. "\\theater_status.json"))
            if type(st) ~= "table" or st.play_state ~= "armed" or st.film_name ~= f.film_name
                or not st.sim_resolved or not st.launch_hooked then
                if sent then sendCmd("cancel_play") end
                local reason = type(st) == "table" and st.play_error
                setNotice(reason == "archive_failed" and L("theater.unpack", "COULD NOT UNPACK THIS FILM. CHECK THE FILE AND FREE SPACE.")
                    or reason == "incompatible_build" and L("theater.cu5", "THIS FILM REQUIRES CU5.")
                    or L("theater.arm_failed", "COULD NOT ARM THEATER PLAYBACK ENGINE."), RED)
                return
            end
            local gt = tostring(f.game_type or ""):lower():gsub("[^%w_]", "")
            local pending = string.format("%s\t%d\t%s\t%s\n", f.map_code, tonumber(f.engine_index) or 2, f.path, gt)
            session = { started = os.time(), name = f.film_name, line = pending }
            local checked, supported = pcall(enablePlayer, f)
            if not checked or not supported then
                sendCmd("cancel_play")
                restorePlayer()
                setNotice(L("theater.unavailable", "THE SAVED FILM PLAYER IS UNAVAILABLE ON THIS BUILD."), RED)
                return
            end
            if not writeFile(handoff, pending) then
                sendCmd("cancel_play")
                restorePlayer()
                setNotice(L("theater.prepare", "COULD NOT PREPARE THEATER MAP."), RED)
                return
            end
            local called, ok, err = pcall(deps.launchTheaterMap, f.map_code)
            if not called or not ok then
                sendCmd("cancel_play")
                restorePlayer()
                if readFile(handoff) == pending then os.remove(handoff) end
                log("theater play failed: " .. tostring(called and err or ok))
                setNotice(called and err or L("theater.launch", "COULD NOT LAUNCH THEATER."), RED)
                return
            end
            ctrl.close()
            return
        elseif event == "share" then
            local f = ctrl.selected
            if not (f and f.valid) then
                setNotice(L("theater.select_share", "SELECT A VALID SAVED FILM TO SHARE."), RED)
                return
            end
            if ctrl.uploading then return end
            local now = os.time()
            local prior = ctrl.shareConfirm
            if not prior or prior.path ~= f.path or now < prior.at or now - prior.at > 8 then
                ctrl.shareConfirm = { path = f.path, at = now }
                setNotice(L("theater.confirm", "PUBLIC DOWNLOAD WITH PLAYER NAMES AND IDS. SELECT SHARE AGAIN TO CONFIRM."), GOLD)
                return
            end
            ctrl.shareConfirm = nil
            ctrl.uploading = true
            setNotice(L("theater.uploading", "COMPRESSING & UPLOADING TO MJOLNIR HUB..."), ACCENT)
            drawInspector(f)
            if not sendCmd('share_film "' .. f.path .. '"') then
                ctrl.uploading = false
                setNotice(L("theater.upload_failed", "COULD NOT START HUB UPLOAD."), RED)
                drawInspector(f)
                return
            end
            ExecuteInGameThreadWithDelay(400, function() pollUploadStatus(0) end)
            return
        elseif event == "open_hub" then
            local f = ctrl.selected
            local url = f and f.replay_url or ""
            if url:sub(1, 8) == "https://" and deps.launchUrl then
                deps.launchUrl(url)
                setText(s.Status, L("theater.opening", "OPENING REPLAY ON MJOLNIRCORE.COM"))
            end
            return
        end

        local filterKey = event:match("^filter:(%a+)$")
        if filterKey then
            ctrl.filter = filterKey
            ctrl.clickAt = nil
            drawList()
            return
        end

        local idxStr = event:match("^film:(%d+)$")
        if idxStr then
            local idx = tonumber(idxStr) + 1
            local f = ctrl.shown[idx]
            if f and f.target then
                ctrl.clickAt, ctrl.selected = nil, f.target
                drawList()
                for i, row in ipairs(ctrl.shown) do
                    if row == ctrl.selected then
                        local button = s["FilmRow" .. (i - 1)]
                        button:SetFocus()
                        s.FilmScroll:ScrollWidgetIntoView(button, false, 0, 0)
                        break
                    end
                end
            elseif f then
                local same = ctrl.selected and ctrl.selected.path == f.path
                ctrl.selected = f
                drawList()
                if same and ctrl.clickAt and os.clock() - ctrl.clickAt < 0.5 then
                    ctrl.handleEvent("play")
                end
                ctrl.clickAt = os.clock()
            end
            return
        end

        local hIdxStr = event:match("^film_hover:(%d+)$")
        if hIdxStr then
            local f = ctrl.shown[tonumber(hIdxStr) + 1]
            if f and f.target then
                setText(s.Status, f.newer and L("theater.show_newer", "SHOW NEWER FILMS") or L("theater.show_older", "SHOW OLDER FILMS"))
            elseif f then
                setText(s.Status, M.resolveMapTitle(f.map_code, deps.mapTitle) .. "  /  " .. f.film_name)
            end
            return
        end
        if event:match("^film_unhover:%d+$") then
            setText(s.Status, L("theater.hint", "SELECT A SAVED FILM TO WATCH IN THEATER OR SHARE TO MJOLNIRCORE.COM"))
        end
    end

    return ctrl
end

return M
