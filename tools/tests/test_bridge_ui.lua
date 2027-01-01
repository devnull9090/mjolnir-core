-- Run from the repository root with lua tools/tests/test_bridge_ui.lua.
-- The Bridge walks cooked widgets on each call. No game or desktop required.
local ui = dofile("mods/MJOLNIRBridge/Scripts/game_ui.lua")
local objects, clicks, pending = {}, {}, 0
function FindAllOf(name) return objects[name] end
function FindFirstOf(name)
    assert(name == "MeteoriteInstallPSOProgressSubsystem")
    return { IsValid = function() return true end, PSOProgress = pending }
end
local function id(value)
    return { GetAddress = function() return value end, ToString = function() return value end }
end
local world = id(10)
local pc = id(1)
function pc:IsValid() return true end
function pc:GetWorld() return world end

local function widget(name, label)
    local w = { owner = pc, selected = false, name = name, value = label or "" }
    function w:IsValid() return not self.stale end
    function w:IsVisible() return not self.hidden end
    function w:IsInViewport() return not self.detached end
    function w:IsActivated() return not self.inactive end
    function w:GetIsEnabled() return not self.disabled end
    function w:IsInteractionEnabled() return not self.blocked end
    function w:GetLocked() return self.locked end
    function w:GetOwningPlayer() return self.owner end
    function w:GetText() return id(self.value) end
    function w:GetClass() return self end
    function w:GetFName() return id(self.name) end
    function w:SetUserFocus(player) assert(player == pc) self.selected = not self.reject end
    function w:HasAnyUserFocus() return self.selected end
    function w:HasFocusedDescendants() return false end
    function w:MJ_Event(action) clicks[#clicks + 1] = action end
    function w:HandleButtonClicked() self:MJ_Event(self.NameText.value) end
    function w:BP_OnHandleBackAction() return false end
    function w:DeactivateWidget() self.inactive = true end
    return w
end
local function button(name, label)
    local w = widget(name)
    w.NameText = widget("label", label)
    return w
end
local function console(c) clicks[#clicks + 1] = c return true, c end
local function request(value, expected, needle)
    local before = #clicks
    local ok, text = ui(value, pc, console)
    assert(ok == expected, value .. " returned " .. tostring(text))
    if needle then assert(text:find(needle, 1, true), text .. " missing " .. needle) end
    if not expected then assert(#clicks == before, "unexpected input") end
    return text
end

-- A player's row on the last slot. Ignore old worlds, other local players,
-- hidden rows, unmounted widgets and pending-destruction objects.
local board = widget("WBP_MJOLNIRScoreboard_C")
local stale, other, hidden, detached = widget(), widget(), widget(), widget()
stale.stale, hidden.hidden, detached.detached = true, true, true
other.owner = id(2)
function other.owner:GetWorld() return world end
local old = widget()
old.owner = id(1)
function old.owner:GetWorld() return id(9) end
objects[board.name] = { stale, other, hidden, detached, old, board }
board.Row0, board.Name0 = hidden, widget("", "departed")
board.Row18, board.Marker18, board.Name18 = widget(), widget("", "YOU"), widget("", "guest\tname")
for _, key in ipairs({ "Score", "Kills", "Assists", "Deaths" }) do board[key .. 18] = widget("", "0") end
local live = request("scoreboard\tread", true, "18\tYOU\tguest name\t0\t0\t0\t0")
assert(not live:find("departed"))
board.Kills18.value = "1"
request("scoreboard\tread", true, "guest name\t0\t1\t0\t0")
objects[board.name] = { board, widget() }
request("scoreboard\tread", false, "multiple active")
objects[board.name] = {}
request("scoreboard\tread", false, "no active")
request("scoreboard\tshow", true, "mjolnir_scoreboard on")
request("scoreboard\thide", true, "mjolnir_scoreboard off")
request("scoreboard\tshow\tbad", false)

local post = widget("WBP_MJOLNIRPostGame_C")
objects[post.name] = { post }
post.Winner, post.Summary = widget("", "DRAW"), widget("", "Slayer")
post.Tabs, post.Tab1, post.Vote0, post.VoteRow0 = widget(), widget(), widget(), widget()
post.PageBoard, post.PageOverview, post.Pod0 = hidden, widget(), widget()
post.PodName0, post.PodScore0, post.PodLine0 = widget("", "Guest"), widget("", "0"), widget("", "0 KILLS")
post.Row0, post.Name0, post.Kills0, post.Medals0 = widget(), widget("", "Guest"), widget("", "0"), widget("", "-")
local overview = request("postgame\tread", true, "podium\t\tGuest\t0\t0 KILLS")
assert(not overview:find("row\t"))
request("postgame\tscoreboard", true)
assert(clicks[#clicks] == "tab:1")
post.PageOverview, post.PageBoard = hidden, widget()
request("postgame\tread", true, "0\t\tGuest\t\t0\t\t\t-")
post.PageBoard, post.Tabs = hidden, hidden
post.Summary.value = "No results for you in this match."
local noMatch = request("postgame\tread", true, post.Summary.value)
assert(not noMatch:find("Guest") and not noMatch:find("scoreboard"))
request("postgame\tscoreboard", false)
request("postgame\tvote1", true)
assert(clicks[#clicks] == "vote:0")
post.VoteRow0 = hidden
request("postgame\tvote1", false)
request("postgame\tvote5", false)
post.inactive = true
request("postgame\tread", false)

local title = widget("WBP_TitleMenu_C")
objects[title.name] = { title }
title.IsInteractive, title.IsLoginInProgress = true, true
function title:BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature()
    self:MJ_Event("title")
end
request("title\tstart", false)
title.IsLoginInProgress = false
request("title\tstart", true)
assert(clicks[#clicks] == "title")

local menu = widget("WBP_MainMenu_C")
objects[menu.name] = { menu }
menu.MainButtonContainer = widget()
local campaign, duplicate = button("CampaignMenuButton", "Campaign"), button("other", "Campaign")
local children = { campaign, duplicate }
function menu.MainButtonContainer:GetChildrenCount() return #children end
function menu.MainButtonContainer:GetChildAt(i) return children[i + 1] end
local safe, err = pcall(ui, "menu\tpress\tCampaign", pc)
assert(not safe and tostring(err):find("ambiguous"))
duplicate.hidden = true
pending = 40
request("menu\tread", true, "shaders\t40")
request("menu\tpress\tCampaign", false)
pending = 0
request("menu\tpress\tcampaign", false)
request("menu\tpress\tCampaign\tmore", false)
request("menu\tback", false)
campaign.locked = true
request("menu\tpress\tCampaign", false)
campaign.locked, campaign.reject = false, true
request("menu\tpress\tCampaign", false)
campaign.reject = false
local dialog = widget("WBP_MeteoriteDefaultDialog_C")
dialog.Message, dialog.Button1 = widget("", "Confirm?"), button("yes", "Confirmed")
objects[dialog.name] = { dialog }
request("menu\tpress\tCampaign", false, "dialog")
request("dialog\tread", true, "message\tConfirm?")
request("dialog\tpress\tConfirmed", true)
dialog.inactive = true
request("menu\tpress\tCampaign", true)
assert(campaign.selected and clicks[#clicks] == "Campaign")
local submenu = widget("WBP_CampaignMenu_C")
submenu.MainButtonContainer = menu.MainButtonContainer
objects[submenu.name] = { submenu }
children = { button("NewGameButton", "New Game") }
request("menu\tread", true, "button\tNew Game")
request("menu\tback", true)
assert(submenu.inactive)
local chat = widget("WBP_MJOLNIRChat_C")
objects[chat.name] = { chat }
chat.ChatRulesDecline, chat.ChatRules = widget(), widget()
request("chat\tdecline", true)
assert(clicks[#clicks] == "chat_decline")
request("chat\taccept", false)
local lobby = widget("WBP_MJOLNIRLobby_C")
objects[lobby.name] = { lobby }
lobby.Back = widget()
lobby.Back.disabled = true
request("lobby\tback", false)
lobby.Back.disabled = false
request("lobby\tback", true)
assert(clicks[#clicks] == "back")
assert(not ui("menu\tread", nil))
request("arbitrary\tcommand", false)
print("Bridge UI: live rows, title, menus, prompts, lobby, chat, vote and result controls passed")
