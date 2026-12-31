-- Run from the repository root with Lua 5.4:
--   lua5.4 tools/tests/test_player_card.lua
-- Exercises Lobby player service record card, right-click & left-click opening,
-- live hub stats formatting/caching, profile URL launch, 2-click ban, kick,
-- and lobby player reporting without Unreal.

local checks = 0
local function check(ok, msg)
    checks = checks + 1
    assert(ok, "FAIL (" .. checks .. "): " .. tostring(msg))
end

FText = function(s) return tostring(s or "") end

local Card = dofile("mods/MJOLNIRLobby/Scripts/player_card.lua")
local PlayerText = dofile("mods/MJOLNIRLobby/Scripts/player_text.lua")

-- Pure helpers: profileUrl, statsPath, formatStats
check(Card.profileUrl({ userId = "abc-123", name = "chief" }) == "https://mjolnircore.com/users/abc-123",
    "hub user gets /users/<id> profile url")
check(Card.profileUrl({ name = "John 117" }) == "https://mjolnircore.com/players/John%20117",
    "unlinked player gets encoded /players/<name> url")
check(Card.statsPath({ userId = "abc-123", name = "chief" }) == "/users/abc-123/match-stats",
    "hub user queries /users/<id>/match-stats")
check(Card.statsPath({ name = "John 117" }) == "/players/John%20117/stats",
    "unlinked player queries /players/<name>/stats")
check(Card.statsPath({ name = "Álex Martín" }) == "/players/%C3%81lex%20Mart%C3%ADn/stats",
    "profile links percent-encode each UTF-8 byte")
check(Card.humanWeapon("CañónAzul") == "CAÑÓN AZUL", "custom weapon names keep their accents")
check(Card.formatStats({ matches = 0 }) == nil, "zero matches returns nil")

local formatted = Card.formatStats({
    matches = 20, completed = 19, wins = 13, losses = 7, draws = 0,
    kills = 240, deaths = 120, captures = 5,
    weapons = { { weapon = "pistol", kills = 112 } },
})
check(formatted and formatted[1].value == "20", "matches count formatted")
check(formatted[2].value == "65%" and formatted[2].sub == "13W / 7L", "win rate & record formatted")
check(formatted[3].value == "2.00" and formatted[3].sub == "240K / 120D", "K/D formatted")
check(formatted[4].value == "MAGNUM" and formatted[4].sub == "112 KILLS", "top weapon humanized")
check(Card.humanWeapon("FragGrenade") == "FRAG GRENADE", "PascalCase FragGrenade humanized")
check(Card.humanWeapon("MagnumPistol") == "MAGNUM", "PascalCase MagnumPistol humanized")
check(Card.humanWeapon("RocketLauncher") == "ROCKET LAUNCHER", "PascalCase RocketLauncher humanized")

-- Harness
local function fakeWidget()
    local w = { vis = 1, text = "", enabled = true, readonly = false }
    function w:IsValid() return true end
    function w:SetVisibility(v) self.vis = v end
    function w:SetText(s) self.text = tostring(s) end
    function w:GetText() return { ToString = function() return self.text end } end
    function w:SetIsEnabled(v) self.enabled = v end
    function w:SetIsReadOnly(v) self.readonly = v end
    function w:SetBackgroundColor(c) self.bg = c end
    function w:SetColorAndOpacity(c) self.color = c end
    function w:SetKeyboardFocus() self.focused = true end
    return w
end

local lobby = fakeWidget()
for _, name in ipairs({
    "PlayerCardBackdrop", "PlayerCard", "PlayerCardKicker", "PlayerCardName", "PlayerCardSub",
    "PlayerCardAvatar", "PlayerCardStatsNote", "PlayerCardProfile", "PlayerCardReport",
    "PlayerCardReportLabel", "PlayerCardClose", "PlayerCardHostActions",
    "PlayerCardKickLabel", "PlayerCardBanLabel", "PlayerCardStatus",
    "Report", "ReportName", "ReportCount", "ReportAvatar", "ReportSend", "ReportText", "ReportStatus",
    "FFAPlayerBadge0", "FFAPlayerBadge1",
}) do
    lobby[name] = fakeWidget()
end
for i = 0, 3 do
    lobby["PlayerCardStat" .. i .. "Label"] = fakeWidget()
    lobby["PlayerCardStat" .. i .. "Value"] = fakeWidget()
    lobby["PlayerCardStat" .. i .. "Sub"] = fakeWidget()
end
for i = 0, 6 do
    lobby["Reason" .. i] = fakeWidget()
    lobby["Reason" .. i .. "Label"] = fakeWidget()
end

local t = 10.0
local isHost = true
local launched, hubCalls, kicked, banned, openedAnims = {}, {}, {}, {}, 0

local pc = Card.new({
    playerText = PlayerText,
    valid = function(o) return type(o) == "table" and o.IsValid and o:IsValid() end,
    alive = function() return true end,
    clock = function() return t end,
    getLobby = function() return lobby end,
    isHost = function() return isHost end,
    launchUrl = function(url) launched[#launched + 1] = url; return true end,
    hubCall = function(method, path, body, done)
        hubCalls[#hubCalls + 1] = { method = method, path = path, body = body, done = done }
    end,
    remotePlayers = function() return { { name = "SpartanTwo", pc = "remote_pc" } } end,
    kick = function(rp, why) kicked[#kicked + 1] = { rp = rp, why = why }; return true end,
    ban = function(p, rp) banned[#banned + 1] = { p = p, rp = rp }; return true end,
    onOpenCard = function() openedAnims = openedAnims + 1 end,
})

local roster = {
    ["FFA:0"] = { name = "DevNull", hubName = "devnull", userId = "u-self", reports = 0, group = "FFA", isLocal = true, isHost = true },
    ["FFA:1"] = { name = "SpartanTwo", hubName = "𝙀𝙢𝙞𝙡𝙚", userId = "u-guest", reports = 2, group = "FFA", isLocal = false, isHost = false },
}
pc.setRoster(roster)
check(lobby.FFAPlayerBadge0.text == "HOST", "host row receives HOST badge")
check(lobby.FFAPlayerBadge1.text == "", "guest row badge empty")

-- Right-click while hovering guest opens PlayerCard and fetches stats
check(pc.onEvent("roster_hover:FFA:1") == true, "roster_hover consumed")
check(pc.hoveredSlot() == "FFA:1", "hovered slot recorded")
pc.setRoster({ ["FFA:1"] = { name = "Other", userId = "u-other" } })
check(not pc.onRightClick() and #hubCalls == 0, "a reused row cannot open a different player")
pc.setRoster(roster)
pc.onEvent("roster_hover:FFA:1")
pc.setRoster(roster)
check(pc.hoveredSlot() == "FFA:1", "same player survives a roster redraw")
t = t + 0.5
local panel = lobby.PlayerCard
lobby.PlayerCard = nil
check(not pc.onRightClick() and not pc.isOpen() and #hubCalls == 0, "older lobby without a card is a no-op")
lobby.PlayerCard = panel
t = t + 0.5
check(pc.onRightClick(), "game-thread right-click handled")
check(not pc.onRightClick(), "a second press in the debounce window is ignored")
check(pc.isOpen() and lobby.PlayerCard.vis == 0, "right-click opens PlayerCard")
check(lobby.PlayerCardName.text == "Emile", "PlayerCard shows hub display name")
check(lobby.PlayerCardHostActions.vis == 0, "host sees kick/ban row for guest")
check(lobby.PlayerCardReport.vis == 0 and lobby.PlayerCardReport.enabled == true, "report enabled for linked guest")
check(openedAnims == 1, "opening triggers polish callback")
check(#hubCalls == 1 and hubCalls[1].path == "/users/u-guest/match-stats", "fetches hub match-stats")

-- Deliver stats response
hubCalls[1].done(200, {
    matches = 10, completed = 10, wins = 6, losses = 4, draws = 0,
    kills = 150, deaths = 100, weapons = { { weapon = "sniper_rifle", kills = 45 } },
})
check(lobby.PlayerCardStat0Value.text == "10", "stat tile 0 updated")
check(lobby.PlayerCardStat1Value.text == "60%", "stat tile 1 updated")
check(lobby.PlayerCardStat2Value.text == "1.50", "stat tile 2 updated")
check(lobby.PlayerCardStat3Value.text == "SNIPER RIFLE", "stat tile 3 updated")

-- View profile launches /users/u-guest
check(pc.onEvent("pcard_profile") == true, "pcard_profile handled")
check(launched[1] == "https://mjolnircore.com/users/u-guest", "launches hub user profile URL")

-- Ban requires 2-click confirmation
check(pc.onEvent("pcard_ban") == true, "first ban click arms confirm")
check(#banned == 0 and lobby.PlayerCardBanLabel.text == "CONFIRM BAN?", "ban armed without executing")
check(pc.onEvent("pcard_ban") == true, "second ban click executes")
check(#banned == 1 and banned[1].p.name == "SpartanTwo", "ban callback invoked on second click")

-- Kick works
check(pc.onEvent("pcard_kick") == true, "pcard_kick handled")
check(#kicked == 1 and kicked[1].rp.name == "SpartanTwo", "kick callback invoked")

-- Report transition & submission
check(pc.onEvent("pcard_report") == true, "pcard_report transitions to report modal")
t = t + 0.5
check(not pc.onRightClick() and pc.isOpen(), "right-click never replaces a report")
check(lobby.PlayerCard.vis == 1 and lobby.Report.vis == 0, "PlayerCard hides and Report opens")
check(lobby.ReportName.text == "Emile", "report shows the same readable name as the card")
check(lobby.ReportSend.enabled == false, "send disabled before reason chosen")
check(pc.onEvent("reason:0") == true, "reason:0 selects cheating")
check(lobby.ReportSend.enabled == true, "send enabled after reason chosen")
lobby.ReportText.text = "Aimbot in lobby test"
check(pc.onEvent("report_send") == true, "report_send fires POST")
check(#hubCalls == 2 and hubCalls[2].method == "POST" and hubCalls[2].path == "/players/reports", "POST /players/reports sent")
check(hubCalls[2].body.subject_id == "u-guest" and hubCalls[2].body.reason == "cheating", "report payload matches")
check(hubCalls[2].body.subject_name == "SpartanTwo", "report targets the original platform name")
hubCalls[2].done(201, { id = "r-1" })
check(lobby.ReportStatus.text:find("REPORT SENT", 1, true) ~= nil, "report confirmation shown")
check(pc.onEvent("report_cancel") == true and not pc.isOpen(), "report_cancel closes modal")

-- Left-click on self hides host moderation & report button
check(pc.onEvent("roster_click:FFA:0") == true, "left-click opens self card")
check(lobby.PlayerCardHostActions.vis == 1, "host actions hidden for self")
check(lobby.PlayerCardReport.vis == 1, "report hidden for self")

-- A late hover from the underlying roster must not replace an open card.
t = t + 0.5
pc.onEvent("roster_hover:FFA:1")
pc.onRightClick()
check(not pc.isOpen() and lobby.PlayerCard.vis == 1 and not pc.hoveredSlot(), "right-click closes the card and clears hover")
pc.onEvent("roster_hover:FFA:1")
check(pc.onEvent("roster_unhover:FFA:1") and not pc.hoveredSlot(), "roster_unhover clears hover")

-- A team game's lobby (#516): JOIN on your own card, MOVE on the host's card
-- for another player; the backdrop still only closes.
check(Card.teamAction({ isLocal = true }, false, "Red") == "join", "your own card joins")
check(select(2, Card.teamAction({ isLocal = true }, false, "Red")) == "Blue", "to the other team")
check(Card.teamAction({ isLocal = false }, true, "Blue") == "move", "the host moves another player")
check(Card.teamAction({ isLocal = false }, false, "Blue") == nil, "a client cannot move another player")
check(Card.teamAction({ isLocal = true }, true, nil) == nil, "nothing outside a team game")

lobby.PlayerCardCloseLabel = fakeWidget()
lobby.RedPlayerBadge0, lobby.BluePlayerBadge0 = fakeWidget(), fakeWidget()
local hovering = false
function lobby.PlayerCardClose:IsHovered() return hovering end
local focused = false
function lobby.PlayerCardClose:HasKeyboardFocus() return focused end
local groups = { DevNull = "Red", SpartanTwo = "Blue" }
local joined, moved, delayed = {}, {}, {}
local teamCard = Card.new({
    playerText = PlayerText,
    valid = function(o) return type(o) == "table" and o.IsValid and o:IsValid() end,
    alive = function() return true end,
    clock = function() return t end,
    getLobby = function() return lobby end,
    isHost = function() return isHost end,
    teamOf = function(name) return groups[name] end,
    joinTeam = function(team) joined[#joined + 1] = team; return true end,
    moveTeam = function(name, team) moved[#moved + 1] = { name = name, team = team }; return true end,
    delay = function(ms, fn) delayed[#delayed + 1] = fn end,
})
teamCard.setRoster({
    ["Red:0"] = { name = "DevNull", hubName = "devnull", userId = "u-self", group = "Red", isLocal = true, isHost = true },
    ["Blue:0"] = { name = "SpartanTwo", hubName = "Emile", userId = "u-guest", group = "Blue", isLocal = false },
})
check(teamCard.onEvent("roster_click:Red:0") == true, "own card opens in a team game")
check(lobby.PlayerCardReport.vis == 0 and lobby.PlayerCardReport.enabled == true, "own card shows the team button")
check(lobby.PlayerCardReportLabel.text == "JOIN BLUE TEAM", "own card offers the other team")
check(lobby.PlayerCardCloseLabel.text == "CLOSE", "own card keeps CLOSE")
check(teamCard.onEvent("pcard_report") == true and joined[1] == 1, "JOIN asks for blue")
check(lobby.PlayerCardStatus.text == "JOINING BLUE TEAM", "the card says so")
delayed[#delayed]()
check(not teamCard.isOpen(), "and closes")

check(teamCard.onEvent("roster_click:Blue:0") == true, "the host opens another player's card")
check(lobby.PlayerCardCloseLabel.text == "MOVE TO RED", "CLOSE becomes the move")
check(lobby.PlayerCardReportLabel.text == "REPORT PLAYER", "REPORT stays REPORT")
hovering = false
check(teamCard.onEvent("pcard_close") == true and #moved == 0, "a backdrop click moves nobody")
check(not teamCard.isOpen(), "it closes the card")
teamCard.onEvent("roster_click:Blue:0")
hovering = true
check(teamCard.onEvent("pcard_close") == true, "the button's click handled")
check(#moved == 1 and moved[1].name == "SpartanTwo" and moved[1].team == 0, "the button moves them to red")
check(not teamCard.isOpen(), "and closes the card")
teamCard.onEvent("roster_click:Blue:0")
focused = true
check(teamCard.onEvent("pcard_dismiss") and #moved == 1, "Back never moves, even over a focused MOVE")
hovering = false
teamCard.onEvent("roster_click:Blue:0")
check(teamCard.onEvent("pcard_close") and #moved == 2, "native A or Enter activates focused MOVE")
focused = false
teamCard.onEvent("roster_click:Blue:0")
check(teamCard.onEvent("pcard_activate_close") and #moved == 3, "sampled accept activates MOVE without mouse")

isHost = false
teamCard.onEvent("roster_click:Blue:0")
check(lobby.PlayerCardCloseLabel.text == "CLOSE", "a client's card for another player keeps CLOSE")
hovering = true
teamCard.onEvent("pcard_close")
check(#moved == 3, "and moves nobody")
groups = {}
teamCard.onEvent("roster_click:Red:0")
check(lobby.PlayerCardReport.vis == 1 and lobby.PlayerCardCloseLabel.text == "CLOSE", "no list: the card as before")
teamCard.close()
isHost = true

pc.setRoster({ ["FFA:1"] = { name = "Player 2", guest = true, group = "FFA" } })
check(lobby.FFAPlayerBadge1.text == "P2", "the local second seat gets a P2 badge")
local calls = #hubCalls
pc.onEvent("roster_click:FFA:1")
check(not pc.isOpen() and #hubCalls == calls, "no account fetch or moderation for a split-screen guest")

-- Your own card opens the Armory from the row that moderates others.
lobby.PlayerCardKick, lobby.PlayerCardBan = fakeWidget(), fakeWidget()
local armory, opened, cardUp = nil, 0, nil
local own = Card.new({
    playerText = PlayerText,
    valid = function(o) return type(o) == "table" and o.IsValid and o:IsValid() end,
    getLobby = function() return lobby end,
    isHost = function() return isHost end,
    teamOf = function() return "Red" end,
    armory = function() return armory end,
    openArmory = function() opened, cardUp = opened + 1, lobby.PlayerCard.vis == 0 end,
    remotePlayers = function() return { { name = "SpartanTwo" } } end,
    kick = function(rp) kicked[#kicked + 1] = { rp = rp } return true end,
})
own.setRoster({
    ["FFA:0"] = { name = "DevNull", userId = "u-self", group = "FFA", isLocal = true, isHost = true },
    ["FFA:1"] = { name = "SpartanTwo", userId = "u-guest", group = "FFA", isLocal = false },
})
local before = #kicked
own.onEvent("roster_click:FFA:0")
check(lobby.PlayerCardHostActions.vis == 1, "no row without the Armory mod")
check(own.onEvent("pcard_kick") and opened == 0 and #kicked == before, "and nothing to press")
armory = "ARMORY"
for _, host in ipairs({ true, false }) do
    isHost = host
    own.onEvent("roster_click:FFA:0")
    check(lobby.PlayerCardHostActions.vis == 0 and lobby.PlayerCardBan.vis == 1, "one button on your own card")
    check(lobby.PlayerCardKickLabel.text == "ARMORY", "named as the mod named it")
    check(lobby.PlayerCardReportLabel.text == "JOIN BLUE TEAM", "beside the team button")
end
check(own.onEvent("pcard_kick") and opened == 1 and #kicked == before, "it opens the Armory and kicks nobody")
check(cardUp == false and not own.isOpen(), "after the card has closed")
isHost = true
own.onEvent("roster_click:FFA:1")
check(lobby.PlayerCardHostActions.vis == 0 and lobby.PlayerCardBan.vis == 0, "the host's row for others is whole again")
check(lobby.PlayerCardKickLabel.text == "KICK FROM LOBBY", "with its own label")
check(own.onEvent("pcard_kick") and opened == 1 and #kicked == before + 1, "and still kicks")

local language = "en"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return language end)
local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
env._G = env
local localCard = assert(loadfile("mods/MJOLNIRLobby/Scripts/player_card.lua", "t", env))()
language = "es-MX"
locale.refresh()
local stats = localCard.formatStats({ matches = 2, completed = 1, wins = 1, draws = 1, kills = 1,
    weapons = { { weapon = "Shotgun", kills = 1 } } })
check(stats[1].label == "PARTIDAS" and stats[1].sub == "1 COMPLETADA", "singular completion")
check(stats[2].sub == "1V / 0D / 1E" and stats[3].sub == "1B / 0M", "stats abbreviations")
check(stats[4].value == "ESCOPETA" and stats[4].sub == "1 BAJA", "translated weapon and kill count")
local posted
local spanish = localCard.new({
    playerText = PlayerText, valid = function(w) return w and w:IsValid() end,
    alive = function() return true end, clock = function() return t end,
    getLobby = function() return lobby end, isHost = function() return false end,
    hubCall = function(method, _, body) if method == "POST" then posted = body end end,
})
spanish.setRoster({ ["FFA:1"] = { name = "Peña %1", userId = "u-2", group = "FFA", reports = 2 } })
spanish.onEvent("roster_click:FFA:1")
spanish.onEvent("pcard_report")
check(lobby.ReportCount.text == "2 REPORTES EN EL HUB", "translated history")
spanish.onEvent("reason:0")
lobby.ReportText.text = string.rep("a", 999) .. "ñ"
language = "en-US"
locale.refresh()
spanish.localize()
check(lobby.ReportCount.text == "2 REPORTS ON THE HUB", "open report updates on language change")
check(lobby.ReportText.text == string.rep("a", 999) .. "ñ", "changing language preserves the draft")
language = "es"
locale.refresh()
spanish.localize()
check(lobby.ReportCount.text == "2 REPORTES EN EL HUB", "return to the previous language")
spanish.onEvent("report_send")
check(posted.reason == "cheating" and posted.subject_name == "Peña %1", "canonical reason and original user name")
check(posted.detail == string.rep("a", 999) .. "ñ", "the thousandth character survives sending the report")
check(PlayerText.reportDetail("  \r\n Bogotá, São João, déjà \t") == "Bogotá, São João, déjà",
    "trim ASCII whitespace without damaging UTF-8")
check(PlayerText.reportDetail(string.rep("ñ", 1001)) == string.rep("ñ", 1000),
    "report details use UTF-16 units")
check(PlayerText.reportDetail(string.rep("a", 999) .. "😃") == string.rep("a", 999),
    "report detail cannot end on a partial surrogate pair")
language = "en"
locale.refresh()
check(localCard.humanWeapon("Shotgun") == "SHOTGUN", "language change updates weapon names")
do
    local shared = {}
    local selfId, id = "00000000-0000-4000-8000-000000000001", "00000000-0000-4000-8000-000000000002"
    local Blocks = dofile("mods/MJOLNIRCore/Scripts/VoiceBlocks.lua")
    local prefs = Blocks.new({
        GetSharedVariable = function(_, key) return shared[key] end,
        SetSharedVariable = function(_, key, value) shared[key] = value end,
    }, { read = function() end, save = function() end })
    prefs.sync({id = selfId}, function() end, 0)
    local voice = Card.new({
        playerText = PlayerText, voiceBlocks = prefs,
        valid = function(o) return type(o) == "table" and o.IsValid and o:IsValid() end,
        alive = function() return true end, getLobby = function() return lobby end,
        isHost = function() return false end,
    })
    local own = {name = "One", address = 12, userId = selfId, isLocal = true}
    local other = {name = "Two", address = 34, userId = id}
    local unlinked = {name = "Three", address = 56}
    voice.setRoster({ ["FFA:0"] = own, ["FFA:1"] = other, ["FFA:2"] = unlinked })
    voice.open(own)
    check(lobby.PlayerCardStatus.vis ~= 0, "no local block action")
    voice.onEvent("pcard_voice")
    check(not prefs.lobbyMuted(own.address), "never mute self")
    voice.open(other)
    check(lobby.PlayerCardStatus.text:find("BLOCK VOICE", 1, true), "discoverable on a non-host card")
    voice.onEvent("pcard_voice")
    check(prefs.blocked(id) and lobby.PlayerCardStatus.text:find("UNMUTE", 1, true), "reversible")
    voice.onEvent("pcard_report")
    voice.onEvent("pcard_voice")
    check(prefs.blocked(id), "no action behind report")
    voice.close()
    voice.open(other)
    voice.onEvent("pcard_voice")
    check(not prefs.blocked(id), "unblock")
    voice.setRoster({ ["FFA:1"] = {name = "Two", address = 78, userId = id} })
    voice.onEvent("pcard_voice")
    check(not prefs.blocked(id), "do not act on a replaced row")
    voice.setRoster({ ["FFA:2"] = unlinked })
    voice.open(unlinked)
    check(lobby.PlayerCardStatus.text:find("THIS LOBBY", 1, true), "unlinked lobby mute")
    voice.onEvent("pcard_voice")
    check(prefs.lobbyMuted(56), "lobby mute applies")
    voice.onEvent("pcard_voice")
    check(not prefs.lobbyMuted(56), "lobby mute clears")
    voice.setRoster({ ["FFA:2"] = {name = "Three", address = 56, userId = id} })
    check(lobby.PlayerCardStatus.text:find("BLOCK VOICE", 1, true), "card updates when a late profile links")
    check(not prefs.blocked(id), "linking a profile is not an action")
    voice.onEvent("pcard_voice")
    check(prefs.blocked(id) and not prefs.lobbyMuted(56), "apply the scope that was shown")
    voice.onEvent("pcard_voice")
    check(not prefs.blocked(id), "late profile unblock")
    voice.setRoster({ ["FFA:1"] = other, ["FFA:2"] = {name = "Two", address = 90, userId = id} })
    voice.open(other)
    voice.onEvent("pcard_voice")
    check(prefs.lobbyMuted(34) and not prefs.blocked(id), "shared names do not create Hub writes")
    lobby.PlayerCardVoice, lobby.PlayerCardVoiceLabel = fakeWidget(), fakeWidget()
    voice.setRoster({ ["FFA:0"] = own, ["FFA:1"] = other })
    voice.open(other)
    check(lobby.PlayerCardVoice.vis == 0 and lobby.PlayerCardVoiceLabel.text:find("UNMUTE", 1, true),
        "new UI pack has a mouse action")
    check(lobby.PlayerCardStatus.vis ~= 0, "no duplicate voice prompt")
    voice.onEvent("pcard_voice")
    check(not prefs.lobbyMuted(34) and not prefs.blocked(id), "new button clears the old temporary mute")
    check(lobby.PlayerCardVoiceLabel.text:find("BLOCK VOICE", 1, true), "button now offers the linked scope")
    voice.onEvent("pcard_voice")
    check(prefs.blocked(id), "native button and shortcut share the same handler")
    voice.open(own)
    check(lobby.PlayerCardVoice.vis ~= 0, "button hidden on own profile")
end
print(string.format("Player card: %d checks passed", checks))
