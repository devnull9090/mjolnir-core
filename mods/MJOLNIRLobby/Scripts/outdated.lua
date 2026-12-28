-- MJOLNIR Lobby: "your game is out of date" at the main menu
-- (docs/update_check.md).
--
-- Each time the game reaches its main menu (at start, and back from a match)
-- it asks the MJOLNIR launcher what is out of date: the launcher is run
-- without a window by the native half (`--check-updates`), checks the code
-- mods against the signed set, the runtime and every installed hub mod (the
-- CE runtime pack, maps) against the hub, verifies multiplayer content,
-- and writes native\update_check.json:
--
--   { "checked_at": unix seconds,
--     "items": [ { "kind": "core|code|content", "id", "name", "installed",
--                  "latest", "release_id", "repair" } ],
--     "unreachable": [ "the hub: ..." ],
--     "multiplayer_policy": 1, "multiplayer_allowed": boolean,
--     "multiplayer_error": optional string,
--     "unsupported": [ { "kind": "pak|hub|ue4ss", "name", "files", "bytes" } ] }
--
-- Anything found shows a screen over the main menu. UPDATE AND RESTART opens
-- the launcher with mjolnir://update (it waits for this game to close,
-- updates, and starts it again) and quits the game. The check reaches the
-- network only through the launcher, which already holds the signed sets'
-- keys: this game gains no client of its own.

local defaultLanguage = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Outdated = {}

local RECHECK_SECONDS = 600   -- a result this old is asked for again
local ARRIVAL_GAP = 10        -- seconds without a frontend poll: a new visit
local CHECK_TIMEOUT = 900     -- allow a slow disk's first full verification
local QUIT_DELAY_MS = 2500    -- time for the launcher to start before the game goes
local SHOWN_ITEMS = 6

local Json, UI, log, nativeDir, Games, inFrontend
local state = {
    lastTick = nil,      -- os.time() of the previous tick
    asked = nil,         -- os.time() a check was started, while it runs
    result = nil,        -- the last answer, with `got` (os.time() it arrived)
    shownVisit = false,  -- shown already on this visit to the main menu
    screen = nil,        -- the screen record while it is up
}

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

--- Ask the launcher: `verb` is "check" or "update". true, or false and why.
local function askLauncher(verb)
    -- In memory through games.lua when it is there (Games.put), else the file.
    local route = Games and Games.put("launcher_request.txt", verb .. "\n", "launcher_reply.txt")
        or (writeFile(nativeDir .. "launcher_request.txt", verb .. "\n") and "file")
    if not route then
        return false, "cannot write the request"
    end
    local dll = nativeDir .. "mjolnir_lobby.dll"
    local fn = package and package.loadlib and package.loadlib(dll, "mjolnir_launcher")
    if not fn then return false, "the native half has no mjolnir_launcher (update MJOLNIR Lobby)" end
    local ok, err = pcall(fn)
    if not ok then return false, tostring(err) end
    local reply = (Games and Games.reply("launcher_reply.txt", route) or readFile(nativeDir .. "launcher_reply.txt")) or ""
    if reply:match("^ok") then return true end
    return false, (reply:match("^error (.-)%s*$") or "no answer from the native half")
end

--- What a result calls for: { items, unsupported } of what to show, or nil
--- when there is nothing.
function Outdated.findings(result)
    if type(result) ~= "table" then return nil end
    local items = type(result.items) == "table" and result.items or {}
    local unsupported = type(result.unsupported) == "table" and result.unsupported or {}
    local failed = result.multiplayer_policy == 1 and result.multiplayer_error ~= nil
    if #items == 0 and #unsupported == 0 and not failed then return nil end
    return { items = items, unsupported = unsupported, failed = failed }
end

-- Keep the native reply intact for logs. Only known launcher failures
-- have display text, since other versions can include technical details.
local function launcherFailure(reason)
    local L = defaultLanguage
    if reason == "cannot write the request" then return L("lobby.download.request", "cannot write the request") end
    if reason == "the native half has no mjolnir_launcher (update MJOLNIR Lobby)" then
        return L("menu.native_old", "the native half has no mjolnir_launcher (update MJOLNIR Lobby)")
    end
    if reason == "no answer from the native half" then return L("menu.native_silent", "no answer from the native half") end
    if reason == "not a request" then return L("menu.bad_request", "not a request") end
    if reason == "a check is still running" then return L("menu.check_busy", "a check is still running") end
    if reason == "the MJOLNIR launcher is too old for this; update it and open it once" then
        return L("menu.launcher_old", "the MJOLNIR launcher is too old for this; update it and open it once")
    end
    if reason == "the MJOLNIR launcher was not found; open it once" then
        return L("menu.launcher_missing", "the MJOLNIR launcher was not found; open it once")
    end
    if reason == "could not start the MJOLNIR launcher" then
        return L("menu.launcher_failed", "could not start the MJOLNIR launcher")
    end
    return reason
end

--- One line for an out-of-date item.
function Outdated.itemLine(o)
    local L = defaultLanguage
    local name = tostring(o.name or o.id or "?")
    local note
    if o.kind == "launcher" and name == "MJOLNIR Launcher" then
        name = L("menu.launcher_name", "MJOLNIR Launcher")
    elseif o.kind == "core" and name == "MJOLNIR core (UE4SS)" then
        name = L("menu.core_name", "MJOLNIR core (UE4SS)")
    elseif o.kind == "core" then
        note = L("menu.core_note", "MJOLNIR core")
    elseif o.kind == "code" then note = L("menu.code_note", "mod")
    elseif o.kind == "content" then note = L("menu.content_note", "hub") end
    if o.repair then return L("menu.missing_files", "{mod}   (FILES MISSING)", { mod = name }) end
    local label = note and note ~= name and (name .. " (" .. note .. ")") or name
    local from = type(o.installed) == "string" and o.installed or "?"
    return string.format("%s   %s > %s", label, from, tostring(o.latest or "?"))
end

--- The screen's title and description for a result's findings.
function Outdated.describe(found)
    local L = defaultLanguage
    local lines = {}
    local n = #found.items
    if n > 0 then
        lines[#lines + 1] = L("menu.old_install", "Your MJOLNIR install is out of date. Multiplayer games need everyone on the same versions.")
        lines[#lines + 1] = ""
        for i = 1, math.min(n, SHOWN_ITEMS) do lines[#lines + 1] = Outdated.itemLine(found.items[i]) end
        if n > SHOWN_ITEMS then lines[#lines + 1] = L("menu.more", "and {count} more", { count = n - SHOWN_ITEMS }) end
    end
    local u = #found.unsupported
    if u > 0 then
        if #lines > 0 then lines[#lines + 1] = "" end
        lines[#lines + 1] = L.plural("menu.unsupported", u,
            "You have {count} single-player mod active. Restart Halo through the launcher and set these mods aside for multiplayer. They return when you close Halo.",
            "You have {count} single-player mods active. Restart Halo through the launcher and set these mods aside for multiplayer. They return when you close Halo.")
        for i = 1, math.min(u, 3) do
            local entry = found.unsupported[i]
            if type(entry) == "table" and type(entry.name) == "string" then
                -- scan_ue4ss generates a label for extra files under a known
                -- folder. Leave actual mod names (even lookalikes) alone.
                local name = entry.name
                local file = entry.kind == "ue4ss" and type(entry.files) == "table" and entry.files[1]
                local folder = type(file) == "string" and file:match("/ue4ss/Mods/([^/]+)/")
                if folder and name == "Extra scripts in " .. folder then
                    name = L("menu.extra_scripts", "Extra scripts in {folder}", { folder = folder })
                end
                name = name:gsub("[%z\1-\31\127]", " ")
                if #name > 70 then name = L.clip(name, 67) .. "..." end
                lines[#lines + 1] = name
            end
        end
    elseif found.failed then
        lines[#lines + 1] = L("menu.invalid_files", "Your game files could not be verified. Repair your install and restart Halo to play multiplayer.")
    end
    lines[#lines + 1] = ""
    lines[#lines + 1] = L("menu.repair_action",
        "{action} closes the game, lets the MJOLNIR launcher fix it, and starts it again.",
        { action = n > 0 and L("menu.update", "UPDATE AND RESTART") or L("menu.open_launcher", "OPEN LAUNCHER AND RESTART") })
    local title = u > 0 and L("menu.unsupported_title", "UNSUPPORTED MULTIPLAYER MODS") or (found.failed and L("menu.check_files", "CHECK GAME FILES") or L("menu.update_available", "UPDATE AVAILABLE"))
    return title, table.concat(lines, "\n")
end

--- Whether this tick starts a new visit to the frontend: the poll that calls
--- it runs every 1.5 s there and not at all in a match.
function Outdated.arrived(now, lastTick)
    return lastTick == nil or now - lastTick > ARRIVAL_GAP
end

local function quitGame()
    if inFrontend and not inFrontend() then return end
    local pc = UI.playerController()
    local world = pc and pc:GetWorld()
    local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
    local ok = pcall(function() ksl:QuitGame(world, pc, 0, false) end)
    if not ok then pcall(function() ksl:ExecuteConsoleCommand(world, "quit", pc) end) end
end

local function show(found, automatic)
    local L = defaultLanguage
    local title, text = Outdated.describe(found)
    -- The main menu briefly activates before the post-game lobby. Do not
    -- push an acknowledged solo warning underneath it. Explicit multiplayer
    -- attempts still show the warning, as do new findings and updates.
    if automatic and state.soloWarning == text then return end
    local blocked = #found.unsupported > 0 or found.failed
    local updating = false
    local rec
    rec = UI.push({
        title = title,
        subtitle = blocked and L("menu.restart", "RESTART HALO FOR MULTIPLAYER") or "MJOLNIR",
        description = text,
        buttons = {
            {
                label = #found.items > 0 and L("menu.update", "UPDATE AND RESTART") or L("menu.open_launcher", "OPEN LAUNCHER AND RESTART"),
                description = text,
                onClick = function()
                    if updating or (inFrontend and not inFrontend()) then return end
                    local ok, why = askLauncher("update")
                    if not ok then
                        log("update: " .. tostring(why))
                        if rec then UI.describe(rec, L("menu.launcher_error",
                            "Could not open the MJOLNIR launcher: {reason}\n\nOpen it yourself and update there.",
                            { reason = launcherFailure(why) })) end
                        return
                    end
                    updating = true
                    log("update: the launcher is open; quitting so it can update")
                    if rec then UI.describe(rec, L("menu.opening_launcher", "Opening the MJOLNIR launcher. The game closes in a moment, and starts again once the update is done.")) end
                    ExecuteInGameThreadWithDelay(QUIT_DELAY_MS, quitGame)
                end,
            },
            {
                label = blocked and L("menu.solo", "KEEP PLAYING SOLO") or L("ui.not_now", "NOT NOW"),
                description = text,
                onClick = function()
                    if #found.unsupported > 0 and #found.items == 0 then state.soloWarning = text end
                    if rec then UI.pop(rec) end
                    state.screen = nil
                end,
            },
        },
    })
    state.screen = rec
    if blocked and rec then
        -- Opening the campaign panel over the custom lobby can clear its
        -- text at the end of the transition. Restore it after activation.
        ExecuteInGameThreadWithDelay(450, function()
            if state.screen == rec and not updating and UI.valid(rec.screen) then
                UI.describe(rec, text)
            end
        end)
    end
    log(string.format("out of date: %d update(s), %d unsupported mod(s)", #found.items, #found.unsupported))
end

-- A live map install can legitimately change the files. Pause approval
-- until a fresh launcher check sees the finished installation. Never reuse
-- an answer that raced a change, even if its timestamp looks current.
local function observeContent()
    if not Games or not Games.contentGeneration then return end
    local generation = Games.contentGeneration()
    if generation == nil then
        state.watchFailed = true
        return
    end
    if state.generation and generation ~= state.generation then
        state.result, state.retryAt, state.shownVisit = nil, nil, false
        if state.asked then state.changedDuringCheck = true end
    end
    state.generation = generation
end

--- Back can deactivate a screen while its widget is still valid.
local function onTop(screen)
    if not UI.valid(screen) then return false end
    local ok, active = pcall(function() return screen:IsActivated() end)
    if ok then return active == true end
    return true
end

--- The launcher's answer, once it is written (the native half deletes the
--- old one before each ask). Each second from MJOLNIR Lobby's identity
--- loop as well as the main menu's poll, so a game that went straight into
--- a match (a Steam invite) still hears its answer: the multiplayer gate
--- and the host's mod check read it. A game with no answer at all asks
--- once, and again after a check that timed out.
function Outdated.poll()
    if not nativeDir then return end
    observeContent()
    local now = os.time()
    if not state.asked and not state.result and now >= (state.retryAt or 0) then
        local ok, why = askLauncher("check")
        if ok then
            state.asked = now
        else
            state.retryAt = now + RECHECK_SECONDS
            log("update check: " .. tostring(why))
        end
    end
    if not state.asked then return end
    if now - state.asked > CHECK_TIMEOUT then
        state.asked, state.changedDuringCheck = nil, nil
        state.retryAt = now + 30
        log("update check: no answer from the launcher")
        return
    end
    local raw = readFile(nativeDir .. "update_check.json")
    if raw then
        local ok, result = pcall(Json.decode, raw)
        -- An open handle can keep the native half from removing an old
        -- answer. Wait for this request's result, still subject to timeout.
        if ok and type(result) == "table" and result.multiplayer_policy == 1 then
            local at = result.checked_at
            if type(at) ~= "number" or at < state.asked or at > os.time() then return end
        end
        local changed = state.changedDuringCheck
        state.asked, state.changedDuringCheck = nil, nil
        if ok and type(result) == "table" and result ~= Json.null then
            -- Once loaded, extra mods can affect the rest of this process
            -- even if their files later disappear. Only a restart clears it.
            local verdict = Outdated.verdictFor(result)
            if Outdated.verdictHasMods(verdict) then
                state.loadedMods, state.loadedResult = verdict, result
            elseif changed then
                log("multiplayer files changed during verification, checking again")
                return
            end
            result.got = now
            state.result = result
            local found = Outdated.findings(result)
            log(found and string.format("update check: %d update(s), %d unsupported mod(s)",
                #found.items, #found.unsupported) or "update check: multiplayer " .. verdict)
            for _, u in ipairs(type(result.unreachable) == "table" and result.unreachable or {}) do
                log("update check: could not check " .. tostring(u))
            end
        else
            state.retryAt = now + 30
            log("update check: unreadable answer")
        end
    end
end

--- From the main menu's poll while signed in and in the frontend; `menu` is
--- the main menu widget, or nil when it is not up.
function Outdated.tick(menu)
    local now = os.time()
    if Outdated.arrived(now, state.lastTick) then
        state.shownVisit = false
        local stale = not state.result or now - state.result.got > RECHECK_SECONDS
        if stale and not state.asked then
            state.result = nil
            local ok, why = askLauncher("check")
            if ok then
                state.asked = now
            else
                log("update check: " .. tostring(why))
            end
        end
    end
    state.lastTick = now
    Outdated.poll()

    if state.shownVisit or not state.result or (state.screen and onTop(state.screen.screen)) then return end
    local found = Outdated.findings(state.result)
    if found and onTop(menu) then
        state.shownVisit = true
        show(found, true)
    end
end

-------------------------------------------------------------------------------
-- Multiplayer content policy. This is a compatibility check reported by
-- each player's launcher, not independent verification of a remote machine.
-------------------------------------------------------------------------------
local CLEAN = "clean:1" -- old "clean" accepted every installed Hub pack

function Outdated.verdictFor(r)
    if type(r) ~= "table" or r == Json.null then return "unchecked" end
    if r.multiplayer_policy ~= 1 then return "legacy" end
    local u = r.unsupported
    if type(u) ~= "table" or u == Json.null then return "failed" end
    -- The launcher may also report a runtime repair. Keep the positive
    -- finding latched for this process even if that repair later succeeds.
    if #u > 0 then return "mods:" .. #u end
    if r.multiplayer_error ~= nil or next(u) ~= nil or r.multiplayer_allowed ~= true then return "failed" end
    return CLEAN
end

function Outdated.verdict()
    return state.loadedMods or (state.watchFailed and "failed") or Outdated.verdictFor(state.result)
end

function Outdated.checking()
    -- A link can resolve just after a file change or after poll discarded
    -- a stale reply. The next poll will start a fresh check. Keep the
    -- join waiting through that gap, but surface failures and timeouts.
    observeContent()
    return nativeDir ~= nil and Outdated.verdict() == "unchecked"
        and (state.asked ~= nil or state.retryAt == nil)
end

function Outdated.verdictHasMods(v)
    return type(v) == "string" and v:match("^mods:%d+$") ~= nil
end

function Outdated.modsLine(n, locale)
    local L = locale or defaultLanguage
    return L.plural("menu.mods_line", n,
        "You have {count} single-player mod active. Restart Halo from the MJOLNIR launcher and set them aside for multiplayer.",
        "You have {count} single-player mods active. Restart Halo from the MJOLNIR launcher and set them aside for multiplayer.")
end

--- Reason for an immediate rejection, addressed to the player being sent
--- back. Silence and a check in progress have a limited grace period below.
function Outdated.rejection(v, host, locale)
    local L = locale or defaultLanguage
    if v == CLEAN or v == "unchecked" then return nil end
    if Outdated.verdictHasMods(v) then
        if host then return L("menu.host_single", "The host has single-player mods active. Ask them to restart Halo for multiplayer.") end
        return Outdated.modsLine(v:match("%d+"), L)
    end
    if v == "failed" then
        return host and L("menu.host_failed", "The host could not verify their multiplayer mods.")
            or L("menu.mods_failed", "MJOLNIR could not verify your multiplayer mods. Repair your install in the launcher and restart Halo.")
    end
    return host and L("menu.host_update", "The host needs to update MJOLNIR Launcher and Lobby for multiplayer.")
        or L("menu.client_update", "Update MJOLNIR Launcher and Lobby and restart Halo for multiplayer.")
end

--- The heartbeat is every 20 seconds. Never start a network match on a
--- missing, stale or pending report, even while allowing time for a reply.
--- Returns ready, the rejection message and (for heartbeat failures)
--- a stable reason for the other player's client to translate.
function Outdated.peerStatus(report, firstSeen, now, host, locale)
    local L = locale or defaultLanguage
    if not report or now - report.at > 90 then
        if now - (report and report.at or firstSeen) <= 90 then return false end
        return false, host and L("menu.host_unverified", "The host did not confirm their multiplayer mods.")
            or L("menu.verification_stopped", "Your multiplayer check stopped responding. Restart Halo from the MJOLNIR launcher."), "stopped"
    end
    if report.verdict == CLEAN then return true end
    if report.verdict == "unchecked" and now - firstSeen > 240 then
        return false, host and L("menu.host_failed", "The host could not verify their multiplayer mods.")
            or L("menu.verification_timeout", "Your multiplayer check timed out. Restart Halo from the MJOLNIR launcher."), "timeout"
    end
    return false, Outdated.rejection(report.verdict, host, L)
end

--- Why this game may not join or list a multiplayer game now, or nil when
--- it may. The menu check also runs for external invites.
function Outdated.mpBlock()
    local L = defaultLanguage
    observeContent()
    local v = Outdated.verdict()
    if v == CLEAN then return nil end
    if v ~= "unchecked" then
        if v == "failed" or Outdated.verdictHasMods(v) then
            local found = Outdated.findings(state.loadedResult or state.result)
            -- The pause menu has its own layout. Quitting from a match can
            -- hang the game, so the host menu shows the refusal in place.
            if (not inFrontend or inFrontend()) and UI and UI.push
                and (not state.screen or not onTop(state.screen.screen)) then
                state.shownVisit = true
                show(found or { items = {}, unsupported = {}, failed = true })
            end
        else
            state.shownVisit = false
        end
        return Outdated.rejection(v)
    end
    if not state.asked and nativeDir then
        local now = os.time()
        local ok, why = askLauncher("check")
        if ok then
            state.asked = now
        else
            log("update check: " .. tostring(why))
            return L("menu.mods_unavailable", "MJOLNIR could not check your game folder for mods. Start Halo from the MJOLNIR launcher.")
        end
    end
    return L("menu.verifying", "Verifying multiplayer files. The first check can take a few minutes.")
end

--- deps: { json, ui, log, nativeDir, games, inFrontend }.
function Outdated.init(deps)
    Json, UI, log, nativeDir = deps.json, deps.ui, deps.log, deps.nativeDir
    Games, inFrontend = deps.games, deps.inFrontend
    observeContent()
end

return Outdated
