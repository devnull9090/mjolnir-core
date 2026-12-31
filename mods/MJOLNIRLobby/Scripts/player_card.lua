-- MJOLNIR Lobby: player service record card & context actions (right-click or
-- click any player in the lobby roster).
--
-- Shows the player's hub avatar, identity, live career stats fetched from the
-- hub (`GET /users/{id}/match-stats` or `GET /players/{name}/stats`), and
-- actions: VIEW PROFILE (opens mjolnircore.com), REPORT PLAYER (opens the
-- lobby's built-in report modal -> `POST /players/reports`), plus host-only
-- KICK and 2-click BAN controls.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local M = {}

local function weapons()
    return {
        pistol = "MAGNUM",
        magnum = "MAGNUM",
        magnum_pistol = "MAGNUM",
        marksman_rifle = "DMR",
        assault_rifle = L("profile.assault_rifle", "ASSAULT RIFLE"),
        smg = "SMG",
        shotgun = L("profile.shotgun", "SHOTGUN"),
        sniper_rifle = L("profile.sniper_rifle", "SNIPER RIFLE"),
        rocket_launcher = L("profile.rocket_launcher", "ROCKET LAUNCHER"),
        flak_cannon = L("profile.fuel_rod", "FUEL ROD"),
        plasma_pistol = L("profile.plasma_pistol", "PLASMA PISTOL"),
        plasma_rifle = L("profile.plasma_rifle", "PLASMA RIFLE"),
        needler = L("profile.needler", "NEEDLER"),
        plasma_cannon = L("profile.fuel_rod", "FUEL ROD"),
        energy_blade = L("profile.energy_sword", "ENERGY SWORD"),
        frag_grenade = L("profile.frag_grenade", "FRAG GRENADE"),
        plasma_grenade = L("profile.plasma_grenade", "PLASMA GRENADE"),
        explosion = L("profile.explosion", "EXPLOSION"),
        melee = L("profile.melee", "MELEE"),
        warthog = "WARTHOG",
        warthog_driver = "WARTHOG",
        ghost = "GHOST",
        banshee = "BANSHEE",
        banshee_bomb = L("profile.banshee_bomb", "BANSHEE BOMB"),
        scorpion = "SCORPION",
        turret = L("profile.turret", "TURRET"),
        splatter = L("profile.splatter", "SPLATTER"),
        collision_damage = L("profile.splatter", "SPLATTER"),
    }
end
local weaponNames = weapons()
L.onChange(function() weaponNames = weapons() end)

local REASONS = { "cheating", "betraying", "harassment", "griefing", "quitting", "name", "other" }
local STATS_TTL = 60

local NORMAL_BG = { R = 1, G = 1, B = 1, A = 1 }
local SELECTED_BG = { R = 2.6, G = 3.4, B = 3.8, A = 1 }
local WHITE = { R = 0.88, G = 0.95, B = 1, A = 1 }
local GOLD = { R = 1, G = 0.80, B = 0.35, A = 1 }

local function urlEncode(s)
    return (tostring(s or ""):gsub("([^A-Za-z0-9%-_%.~])", function(c)
        return string.format("%%%02X", c:byte())
    end))
end

local function humanWeapon(raw)
    if type(raw) ~= "string" or raw == "" then return "—" end
    local snake = raw:gsub("([a-z])([A-Z])", "%1_%2"):gsub("[ \t-\r%-]+", "_")
    local key = L.lower(snake)
    if weaponNames[key] then return weaponNames[key] end
    return L.upper((snake:gsub("_", " ")))
end

M.TEAM_NUMBERS = { Red = 0, Blue = 1 }

--- What the card offers about teams (#516): "join" on your own card, "move"
--- on the host's card for another player, nil outside a team game's lobby
--- (`group`, the player's team there: "Red" or "Blue", else nil). The
--- second value is the other team, the one the button goes to.
function M.teamAction(player, isHost, group)
    local other = group == "Red" and "Blue" or (group == "Blue" and "Red") or nil
    if not other then return nil, nil end
    if player.isLocal then return "join", other end
    if isHost then return "move", other end
    return nil, nil
end

function M.profileUrl(player)
    if type(player) ~= "table" then return "https://mjolnircore.com/leaderboards" end
    if type(player.userId) == "string" and player.userId ~= "" then
        return "https://mjolnircore.com/users/" .. urlEncode(player.userId)
    end
    local name = player.hubName or player.name or ""
    if name == "" then return "https://mjolnircore.com/leaderboards" end
    return "https://mjolnircore.com/players/" .. urlEncode(name)
end

function M.statsPath(player)
    if type(player) ~= "table" then return nil end
    if type(player.userId) == "string" and player.userId ~= "" then
        return "/users/" .. urlEncode(player.userId) .. "/match-stats"
    end
    local name = player.name or player.hubName or ""
    if name == "" then return nil end
    return "/players/" .. urlEncode(name) .. "/stats"
end

function M.formatStats(st)
    if type(st) ~= "table" or (tonumber(st.matches) or 0) <= 0 then
        return nil
    end
    local matches = tonumber(st.matches) or 0
    local completed = tonumber(st.completed) or matches
    local wins = tonumber(st.wins) or 0
    local losses = tonumber(st.losses) or 0
    local draws = tonumber(st.draws) or 0
    local kills = tonumber(st.kills) or 0
    local deaths = tonumber(st.deaths) or 0
    local captures = tonumber(st.captures) or 0
    local decided = math.max(1, wins + losses + draws)
    local winPct = math.floor((wins * 100 / decided) + 0.5)
    local kd = deaths > 0 and string.format("%.2f", kills / deaths) or string.format("%.2f", kills)

    local top = type(st.weapons) == "table" and st.weapons[1] or nil
    local fourthLabel, fourthVal, fourthSub = L("ui.top_weapon", "TOP WEAPON"), "—", L("profile.no_weapon", "NO WEAPON DATA")
    if type(top) == "table" and type(top.weapon) == "string" and top.weapon ~= "" then
        fourthVal = humanWeapon(top.weapon)
        fourthSub = L.plural("profile.kills", tonumber(top.kills) or 0, "{count} KILL", "{count} KILLS")
    elseif captures > 0 then
        fourthLabel = L("profile.captures", "CAPTURES")
        fourthVal = tostring(captures)
        fourthSub = L("profile.flags", "FLAGS SCORED")
    end

    return {
        { label = L("ui.matches", "MATCHES"), value = tostring(matches), sub = L.plural("profile.completed", completed, "{count} COMPLETED", "{count} COMPLETED") },
        { label = L("ui.win_rate", "WIN RATE"), value = string.format("%d%%", winPct),
          sub = draws > 0 and L("profile.wld", "{wins}W / {losses}L / {draws}D", { wins = wins, losses = losses, draws = draws })
              or L("profile.wl", "{wins}W / {losses}L", { wins = wins, losses = losses }) },
        { label = L("ui.ratio", "K / D"), value = kd, sub = L("profile.kd", "{kills}K / {deaths}D", { kills = kills, deaths = deaths }) },
        { label = fourthLabel, value = fourthVal, sub = fourthSub },
    }
end

M.humanWeapon = humanWeapon
M.REASONS = REASONS

function M.new(deps)
    deps = deps or {}
    local valid = deps.valid or function(o)
        local ok, v = pcall(function() return o and o:IsValid() end)
        return ok and v
    end
    local now = deps.clock or os.clock
    local log = deps.log or function() end

    local self = {}
    local slots = {}          -- "Group:index" -> { name, hubName, userId, reports, group, isLocal, isHost }
    local bars, barScreen = {} -- overlay addresses by slot, only for the current lobby
    local hovered = nil       -- "Group:index" or nil
    local active = nil        -- { player, banArmed, status, loading, stats }
    local report = nil        -- { player, reason, sending, done, status }
    local reported = {}       -- [userId] = true (session dedupe)
    local statsCache = {}     -- [path] = { at, stats }
    local lastRmb = -10

    local function setText(w, value)
        if not valid(w) then return end
        pcall(function() w:SetText(FText(deps.playerText.display(value or ""))) end)
    end

    local function setShown(w, show)
        if not valid(w) then return end
        pcall(function() w:SetVisibility(show and 0 or 1) end)
    end

    local function lobby()
        return deps.getLobby and deps.getLobby() or nil
    end

    local function lobbyAlive(s)
        return valid(s) and (not deps.alive or deps.alive(s))
    end

    --- The cooked CLOSE button and backdrop share one click event. Slate
    --- gives a clicked backdrop focus, while native Enter/A activates the
    --- focused button even when the mouse is parked outside the card.
    local function closeActivated()
        local s = lobby()
        if not valid(s) then return false end
        local ok, over = pcall(function()
            return s.PlayerCardClose:IsHovered() or s.PlayerCardClose:HasKeyboardFocus()
        end)
        return ok and over == true
    end

    local function teamName(team)
        return team == "Red" and L("ui.red", "RED") or L("ui.blue", "BLUE")
    end

    local function groupLabel(group)
        if group == "Red" then return L("ui.red_team", "RED TEAM")
        elseif group == "Blue" then return L("ui.blue_team", "BLUE TEAM")
        elseif group == "Unassigned" then return L("profile.waiting", "AWAITING TEAM")
        end
        return L("ui.fireteam", "FIRETEAM")
    end

    local function drawReport()
        local s = lobby()
        if not valid(s) then return end
        local okR, panel = pcall(function() return s.Report end)
        if not (okR and valid(panel)) then return end
        setShown(s.ReportBackdrop, report ~= nil)
        setShown(panel, report ~= nil)
        if not report then return end
        if deps.reflow then deps.reflow(s, "report") end
        local p = report.player
        setText(s.ReportName, p.hubName or p.name)
        local n = tonumber(p.reports or 0) or 0
        local seen = p.hubName and p.hubName ~= p.name and (L("post.report.alias", "IN GAME AS {name}", { name = L.upper(p.name) }) .. "   /   ") or ""
        setText(s.ReportCount, seen .. L.plural("post.report.count", n, "{count} REPORT ON THE HUB", "{count} REPORTS ON THE HUB"))
        if deps.showAvatar then deps.showAvatar(s.ReportAvatar, p.userId) end
        for k = 1, #REASONS do
            local chosen = report.reason == k
            pcall(function()
                s["Reason" .. (k - 1)]:SetBackgroundColor(chosen and SELECTED_BG or NORMAL_BG)
                s["Reason" .. (k - 1) .. "Label"]:SetColorAndOpacity({
                    SpecifiedColor = chosen and GOLD or WHITE, ColorUseRule = 0 })
                s["Reason" .. (k - 1)]:SetIsEnabled(not report.sending and not report.done)
            end)
        end
        if valid(s.ReportSend) then
            pcall(function() s.ReportSend:SetIsEnabled(report.reason ~= nil and not report.sending and not report.done) end)
        end
        if valid(s.ReportText) then
            pcall(function() s.ReportText:SetIsReadOnly(report.sending or report.done or false) end)
        end
        setText(s.ReportStatus, report.status or (report.reason and "" or L("post.report.reason", "PICK A REASON.")))
    end

    local function voiceAction(p)
        local prefs = deps.voiceBlocks
        if not prefs or p.isLocal or p.guest or not p.address or p.address == 0 then return end
        -- Validate the open card against the latest roster. The same name
        -- in two slots cannot identify a persistent Hub block.
        local current, count = nil, 0
        for _, other in pairs(slots) do
            if other.name == p.name then
                count = count + 1
                if other.address == p.address and not (other.guest or other.isLocal)
                    and (not p.userId or other.userId == p.userId) then current = other end
            end
        end
        if not current then return end
        prefs.refresh()
        prefs.lobbyRefresh()
        local id = count == 1 and prefs.available(current.userId) and current.userId or nil
        local muted = prefs.lobbyMuted(p.address) or (id and prefs.blocked(id)) or false
        local label = muted and L("profile.voice_unmute", "V / Y   UNMUTE VOICE")
            or id and L("profile.voice_block", "V / Y   BLOCK VOICE ACROSS GAMES")
            or L("profile.voice_mute", "V / Y   MUTE IN THIS LOBBY")
        return label, id, muted
    end

    local function drawCard()
        local s = lobby()
        if not valid(s) then return end
        local okC, card = pcall(function() return s.PlayerCard end)
        if not (okC and valid(card)) then return end
        local shown = active ~= nil
        if shown and deps.reflow then deps.reflow(s, "profile") end
        setShown(s.PlayerCardBackdrop, shown)
        setShown(card, shown)
        if not shown then return end

        local p = active.player
        local role = p.isLocal and L("profile.your_record", "YOU  /  SPARTAN SERVICE RECORD")
            or (p.isHost and L("profile.host_record", "HOST  /  SPARTAN SERVICE RECORD") or L("ui.service", "SPARTAN SERVICE RECORD"))
        setText(s.PlayerCardKicker, role)
        setText(s.PlayerCardName, p.hubName or p.name)

        local parts = {}
        if p.hubName and p.hubName ~= p.name then
            parts[#parts + 1] = L("post.report.alias", "IN GAME AS {name}", { name = L.upper(p.name) })
        end
        parts[#parts + 1] = groupLabel(p.group)
        if p.userId then
            local n = tonumber(p.reports or 0) or 0
            parts[#parts + 1] = L.plural("profile.reports", n, "{count} REPORT", "{count} REPORTS")
        else
            parts[#parts + 1] = L("profile.unlinked", "NO HUB ACCOUNT LINKED")
        end
        setText(s.PlayerCardSub, table.concat(parts, "   /   "))
        if deps.showAvatar then deps.showAvatar(s.PlayerCardAvatar, p.userId) end

        local cells = active.stats and M.formatStats(active.stats) or nil
        if active.loading then
            setText(s.PlayerCardStatsNote, L("profile.loading", "LOADING SERVICE RECORD..."))
            for idx = 0, 3 do
                setText(s["PlayerCardStat" .. idx .. "Value"], "—")
                setText(s["PlayerCardStat" .. idx .. "Sub"], "")
            end
        elseif cells then
            setText(s.PlayerCardStatsNote, L("profile.public", "PUBLIC MATCHES ON MJOLNIRCORE.COM"))
            for idx = 0, 3 do
                local c = cells[idx + 1]
                setText(s["PlayerCardStat" .. idx .. "Label"], c.label)
                setText(s["PlayerCardStat" .. idx .. "Value"], c.value)
                setText(s["PlayerCardStat" .. idx .. "Sub"], c.sub)
            end
        else
            setText(s.PlayerCardStatsNote, L("profile.no_matches", "NO PUBLIC MATCHES RECORDED YET"))
            local defaults = { L("ui.matches", "MATCHES"), L("ui.win_rate", "WIN RATE"), L("ui.ratio", "K / D"), L("ui.top_weapon", "TOP WEAPON") }
            for idx = 0, 3 do
                setText(s["PlayerCardStat" .. idx .. "Label"], defaults[idx + 1])
                setText(s["PlayerCardStat" .. idx .. "Value"], "—")
                setText(s["PlayerCardStat" .. idx .. "Sub"], "")
            end
        end

        local isHost = deps.isHost and deps.isHost() or false
        -- A team game's lobby (#516): on your own card the REPORT slot (never
        -- shown there) switches your team; on the host's card for another
        -- player CLOSE moves them, and a click outside the card still closes
        -- it.
        active.teamAction, active.otherTeam = M.teamAction(p, isHost, deps.teamOf and deps.teamOf(p.name))
        if active.teamAction == "join" then
            setShown(s.PlayerCardReport, true)
            if valid(s.PlayerCardReport) then pcall(function() s.PlayerCardReport:SetIsEnabled(true) end) end
            setText(s.PlayerCardReportLabel, L("profile.join", "JOIN {team} TEAM", { team = teamName(active.otherTeam) }))
        else
            local canReport = (not p.isLocal) and (type(p.userId) == "string" and p.userId ~= "")
            setShown(s.PlayerCardReport, not p.isLocal)
            if valid(s.PlayerCardReport) then pcall(function() s.PlayerCardReport:SetIsEnabled(canReport) end) end
            setText(s.PlayerCardReportLabel, reported[p.userId or ""] and L("profile.reported", "REPORTED") or L("ui.report", "REPORT PLAYER"))
        end
        setText(s.PlayerCardCloseLabel,
            active.teamAction == "move" and L("profile.move", "MOVE TO {team}", { team = teamName(active.otherTeam) }) or L("ui.close", "CLOSE"))

        -- Nobody kicks or bans themselves: on your own card that row's first
        -- button opens the Armory, when MJOLNIRArmory is there.
        local canModerate = isHost and not p.isLocal
        active.armory = p.isLocal and deps.armory and deps.armory() or nil
        setShown(s.PlayerCardHostActions, canModerate or active.armory ~= nil)
        setShown(s.PlayerCardBan, canModerate)
        if active.armory then setText(s.PlayerCardKickLabel, active.armory) end
        if canModerate then
            setText(s.PlayerCardKickLabel, L("ui.kick", "KICK FROM LOBBY"))
            setText(s.PlayerCardBanLabel, active.banArmed and L("profile.confirm", "CONFIRM BAN?") or L("ui.ban", "BAN FROM MY GAMES"))
        end

        active.voiceLabel, active.voiceId = voiceAction(p)
        -- Older UI packs still have the status line and keyboard/pad
        -- action. New cards expose the same choice as a real UMG button.
        local found, button, label = pcall(function() return s.PlayerCardVoice, s.PlayerCardVoiceLabel end)
        active.voiceButton = found and valid(button) and valid(label)
        local message = active.status
        if active.voiceButton then
            setShown(button, active.voiceLabel and not active.banArmed)
            if active.voiceLabel then setText(label, active.voiceLabel) end
        elseif not message then
            message = active.voiceLabel
        end
        setShown(s.PlayerCardStatus, message ~= nil and message ~= "")
        if message then setText(s.PlayerCardStatus, message) end
    end

    local function fetchStats(entry)
        local path = M.statsPath(entry.player)
        if not path or not deps.hubCall then
            entry.loading = false
            drawCard()
            return
        end
        local cached = statsCache[path]
        if cached and now() - cached.at < STATS_TTL then
            entry.loading = false
            entry.stats = cached.stats
            drawCard()
            return
        end
        entry.loading = true
        drawCard()
        deps.hubCall("GET", path, nil, function(status, data)
            if status == 200 and type(data) == "table" then
                statsCache[path] = { at = now(), stats = data }
            end
            if active ~= entry then return end
            entry.loading = false
            entry.stats = (status == 200 and type(data) == "table") and data or nil
            drawCard()
        end)
    end

    --- Update the roster slot table from `drawLobby` and decorate row badges.
    function self.localize()
        if active then drawCard() end
        if report then drawReport() end
    end

    function self.setRoster(entries)
        -- A host update can repopulate the same row between a mouse
        -- press and the next menu frame. Never act on its new occupant.
        if hovered then
            local old, new = slots[hovered], entries and entries[hovered]
            if not old or not new or old.name ~= new.name or (old.userId and old.userId ~= new.userId) then
                hovered = nil
            end
        end
        slots = entries or {}
        local s = lobby()
        if not valid(s) then return end
        if active and deps.voiceBlocks then
            local label, id = voiceAction(active.player)
            if label ~= active.voiceLabel or id ~= active.voiceId then drawCard() end
        end
        if deps.progress and barScreen ~= s:GetAddress() then
            bars, barScreen = {}, s:GetAddress()
        end
        for key, member in pairs(slots) do
            local group, idx = key:match("^([^:]+):(%d+)$")
            if group and idx then
                local badge = member.guest and "P2" or member.isHost and L("profile.host", "HOST") or (member.isLocal and L("profile.you", "YOU") or "")
                local text = s[group .. "PlayerBadge" .. idx]
                local download = deps.progress and not member.guest and member.download
                if download then badge = deps.progress.label(download) end
                setText(text, badge)
                if (download or bars[key]) and bars[key] ~= false and valid(text) then
                    local ok, layer = pcall(function()
                        local button = s[group .. "PlayerBtn" .. idx]
                        if valid(button) then return deps.progress.paint(s, button, text, download, bars[key]) end
                    end)
                    if ok then bars[key] = layer
                    else
                        -- Older menu builds can still display the label. Don't
                        -- retry a failing widget operation on every refresh.
                        log("download bar: " .. tostring(layer))
                        bars[key] = false
                    end
                end
            end
        end
    end

    function self.open(player)
        local s = lobby()
        if not (lobbyAlive(s) and valid(s.PlayerCard) and type(player) == "table") then return false end
        -- A local guest has no hub profile or remote moderation actions.
        if player.guest then return false end
        report = nil
        drawReport()
        active = { player = player, banArmed = false, status = nil, loading = false, stats = nil }
        drawCard()
        if deps.onOpenCard then deps.onOpenCard(s.PlayerCard) end
        fetchStats(active)
        return true
    end

    function self.openSlot(group, idx)
        local member = slots[tostring(group) .. ":" .. tostring(idx)]
        if not member then return false end
        return self.open(member)
    end

    function self.close()
        local had = active ~= nil or report ~= nil
        hovered = nil
        active = nil
        report = nil
        drawCard()
        drawReport()
        return had
    end

    function self.isOpen()
        return active ~= nil or report ~= nil
    end

    function self.hoveredSlot()
        return hovered
    end

    function self.activePlayer()
        return active and active.player or nil
    end

    local function openLobbyReport(p)
        local s = lobby()
        if not (lobbyAlive(s) and p and p.userId and valid(s.Report)) then
            if active then
                active.status = L("profile.no_id", "THIS PLAYER HAS NO LINKED HUB ACCOUNT TO REPORT.")
                drawCard()
            end
            return
        end
        active = nil
        drawCard()
        report = { player = p }
        if reported[p.userId] then
            report.done = true
            report.status = L("profile.already", "YOU ALREADY REPORTED THIS PLAYER THIS SESSION.")
        end
        setText(s.ReportText, "")
        drawReport()
        if deps.onOpenCard and valid(s.Report) then deps.onOpenCard(s.Report) end
        if valid(s.ReportText) then pcall(function() s.ReportText:SetKeyboardFocus() end) end
    end

    local function sendLobbyReport()
        if not (report and report.reason and not report.sending and not report.done) then return end
        local s = lobby()
        local detail = ""
        if valid(s) and valid(s.ReportText) then pcall(function() detail = s.ReportText:GetText():ToString() end) end
        detail = deps.playerText.reportDetail(detail)
        local p = report.player
        local body = {
            subject_id = p.userId,
            reason = REASONS[report.reason],
            subject_name = deps.playerText.forHub(tostring(p.name or "")),
        }
        if detail ~= "" then body.detail = detail end
        local ref = report
        ref.sending = true
        ref.status = L("post.report.sending", "SENDING...")
        drawReport()
        if not deps.hubCall then
            ref.sending = false
            ref.status = L("profile.offline", "HUB UNAVAILABLE.")
            drawReport()
            return
        end
        deps.hubCall("POST", "/players/reports", body, function(status, data)
            if report ~= ref then return end
            ref.sending = false
            if status == 201 or status == 409 then
                ref.done = true
                reported[p.userId] = true
                ref.status = status == 201
                    and L("post.report.sent", "REPORT SENT. A MODERATOR WILL REVIEW IT. THANK YOU.")
                    or L("profile.duplicate", "YOU ALREADY REPORTED THIS PLAYER.")
                log(string.format("lobby report: %s (%s) %s",
                    tostring(p.hubName or p.name), REASONS[ref.reason],
                    status == 201 and "sent" or "already sent"))
                if deps.delay then
                    deps.delay(2200, function()
                        if report == ref then self.close() end
                    end)
                end
            else
                local msg = deps.explain and deps.explain(status, data) or L("profile.error", "ERROR {status}", { status = status })
                ref.status = L.upper(tostring(msg))
            end
            drawReport()
        end)
    end

    local function findRemote(player)
        if not (deps.remotePlayers and player and player.name) then return nil end
        local want = string.lower(player.name)
        for _, rp in ipairs(deps.remotePlayers()) do
            if rp.name == player.name or string.lower(rp.name or "") == want then
                return rp
            end
        end
        return nil
    end

    --- Handle Lobby MJ_Events belonging to roster rows, PlayerCard, or Lobby Report.
    --- Returns true when handled.
    function self.onEvent(event)
        if type(event) ~= "string" then return false end

        local hg, hi = event:match("^roster_hover:([^:]+):(%d+)$")
        if hg then
            hovered = hg .. ":" .. hi
            return true
        end
        local ug, ui = event:match("^roster_unhover:([^:]+):(%d+)$")
        if ug then
            if hovered == ug .. ":" .. ui then hovered = nil end
            return true
        end
        local cg, ci = event:match("^roster_click:([^:]+):(%d+)$")
        if cg then
            self.openSlot(cg, ci)
            return true
        end

        if event == "pcard_voice" then
            if not active or report or active.banArmed or not deps.voiceBlocks then return true end
            local p, prefs = active.player, deps.voiceBlocks
            local label, id, muted = voiceAction(p)
            -- Linking, signing out, a second namesake or a Hub unblock
            -- can change the scope while the card is open. Show it first.
            if not label or label ~= active.voiceLabel or id ~= active.voiceId or (active.status and not active.voiceButton) then
                active.status = nil
                drawCard()
                return true
            end
            if id then prefs.set(id, not muted) end
            if not id or prefs.lobbyMuted(p.address) then prefs.lobbySet(p.address, not id and not muted) end
            active.status = nil
            drawCard()
            return true
        end
        if event == "pcard_close" or event == "pcard_activate_close" or event == "pcard_dismiss" then
            -- Back and backdrop clicks always dismiss. An explicit
            -- activation on the focused MOVE button works without a mouse.
            if active and active.teamAction == "move" and (event == "pcard_activate_close"
                or (event == "pcard_close" and closeActivated())) then
                local p, team = active.player, M.TEAM_NUMBERS[active.otherTeam]
                local ok = deps.moveTeam and deps.moveTeam(p.name, team) or false
                log(string.format("lobby card: %s %s to %s", ok and "moved" or "could not move", tostring(p.name),
                    tostring(active.otherTeam)))
            end
            self.close()
            return true
        elseif event == "pcard_report" and active and active.teamAction == "join" then
            local team = M.TEAM_NUMBERS[active.otherTeam]
            local ok = deps.joinTeam and deps.joinTeam(team) or false
            active.status = ok and L("profile.joining", "JOINING {team} TEAM", { team = teamName(active.otherTeam) }) or L("profile.change_failed", "COULD NOT CHANGE TEAM.")
            drawCard()
            if ok and deps.delay then
                local ref = active
                deps.delay(600, function() if active == ref then self.close() end end)
            end
            return true
        elseif event == "pcard_profile" and active then
            local url = M.profileUrl(active.player)
            local ok = deps.launchUrl and deps.launchUrl(url) or false
            active.status = ok and L("profile.opening", "OPENING PROFILE IN BROWSER...") or L("profile.visit", "VISIT {url}", { url = url })
            drawCard()
            return true
        elseif event == "pcard_report" and active then
            openLobbyReport(active.player)
            return true
        elseif event == "pcard_kick" and active and active.armory then
            -- The card goes first, so that Back finds the lobby as it was.
            self.close()
            deps.openArmory()
            return true
        elseif event == "pcard_kick" and active then
            if not (deps.isHost and deps.isHost()) or active.player.isLocal then return true end
            local rp = findRemote(active.player)
            if not rp then
                active.status = L("profile.disconnected", "PLAYER IS NO LONGER CONNECTED.")
                drawCard()
                return true
            end
            local ok = deps.kick and deps.kick(rp, "You were kicked by the host.") or false
            active.status = ok and L("profile.kicked", "KICKED {player}", { player = L.upper(active.player.hubName or active.player.name) })
                or L("profile.kick_failed", "COULD NOT KICK PLAYER.")
            drawCard()
            if ok and deps.delay then
                local ref = active
                deps.delay(1200, function() if active == ref then self.close() end end)
            end
            return true
        elseif event == "pcard_ban" and active then
            if not (deps.isHost and deps.isHost()) or active.player.isLocal then return true end
            if not active.banArmed then
                active.banArmed = true
                active.status = L("profile.ban_again", "SELECT BAN AGAIN TO CONFIRM.")
                drawCard()
                return true
            end
            local rp = findRemote(active.player)
            local ok = deps.ban and deps.ban(active.player, rp) or false
            active.banArmed = false
            active.status = ok and L("profile.banned", "BANNED {player}", { player = L.upper(active.player.hubName or active.player.name) })
                or L("profile.ban_failed", "COULD NOT BAN PLAYER.")
            drawCard()
            if ok and deps.delay then
                local ref = active
                deps.delay(1200, function() if active == ref then self.close() end end)
            end
            return true
        end

        if report then
            local rk = tonumber(event:match("^reason:(%d+)$") or "")
            if rk and REASONS[rk + 1] and not report.sending and not report.done then
                report.reason = rk + 1
                report.status = nil
                drawReport()
                return true
            elseif event == "report_send" then
                sendLobbyReport()
                return true
            elseif event == "report_cancel" then
                self.close()
                return true
            end
        end

        return false
    end

    --- Handle a right-click press: opens the hovered roster player's card, or
    --- closes an open card when right-clicking elsewhere.
    function self.onRightClick()
        if report or not lobbyAlive(lobby()) then return false end
        local t = now()
        if t - lastRmb < 0.18 then return false end
        lastRmb = t
        if active then
            self.close()
            return true
        elseif hovered and slots[hovered] then
            local opened = self.open(slots[hovered])
            if opened and deps.onRightClickOpen then deps.onRightClickOpen() end
            return opened
        end
        return false
    end

    return self
end

return M
