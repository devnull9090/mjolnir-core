-- Exercise the real sampler, menu catalog and navigation loop with fake
-- UMG focus. No Steam, account, network or player input is required.
local root = "mods/MJOLNIRLobby/Scripts/"
local Controls = dofile("mods/MJOLNIRCore/Scripts/Controls.lua")
local pages = dofile(root .. "menu_actions.lua")
local Nav = dofile(root .. "navigation.lua")
local pad, keys, slot, keyboardOnly, route, pending, focused, top, popup = 0, 0, 0
local events, warnings, checks = {}, {}, 0
local now, clock = 0, os.clock
os.clock = function() return now end
local function eq(a, b, label)
    checks = checks + 1
    assert(a == b, (label or "value") .. ": " .. tostring(a) .. " ~= " .. tostring(b) .. " " .. table.concat(warnings))
end
local function widget(name)
    local w = { key = name, visible = true, enabled = true, links = {} }
    function w:IsVisible() return self.visible end
    function w:GetVisibility() return self.mode or (self.visible and 0 or 1) end
    function w:GetIsEnabled() return self.enabled end
    function w:IsActivated() return self == top end
    function w:GetClass() return { GetFName = function() return { ToString = function() return self.key end } end } end
    function w:IsPressed() return self.pressed end
    function w:IsHovered() return false end
    function w:GetParent() return self.parent end
    function w:SetText(value) self.text = value end
    function w:GetText() return {ToString = function() return self.text or "" end} end
    function w:SetColorAndOpacity(tint) self.tint = tint.R end
    function w:HasKeyboardFocus() return focused == self end
    function w:HasFocusedDescendants() return false end
    function w:SetFocus() focused = self end
    function w:SetNavigationRuleExplicit(dir, target) self.links[dir] = target end
    function w:ScrollWidgetIntoView(target) self.scrolled = target end
    return w
end
local layout = { IsInViewport = function() return true end,
    ContentStack = { GetActiveWidget = function() return top end, WidgetList = {} },
    PopupsStack = { GetActiveWidget = function() return popup end } }
local ui = {
    playerText = dofile(root .. "player_text.lua"),
    layout = function() return layout end,
    addressOf = function(w) return w end,
    valid = function(w) return type(w) == "table" and not w.gone end,
    playerController = function() end,
    log = function(s) warnings[#warnings + 1] = s end,
    split = { managed = function() return keyboardOnly ~= nil end, options = {} },
}
local input = Controls.new(function(r)
    route = r
    if slot == nil then return end
    return pad, keys, slot
end)
FText = function(v) return v end
ExecuteInGameThreadWithDelay = function(_, fn)
    assert(not pending, "only one menu pump")
    pending = fn
end
local keyboard = dofile("mods/MJOLNIRCore/Scripts/PadKeyboard.lua").new()
function keyboard:show(_, _, above)
    self.visible, self.above, focused = true, above, nil
end
local queuedPress, observer, cues, clicks = nil, nil, 0, 0
ui.readPress = function(id, active)
    if not active and observer ~= id then return 0 end
    local key = observer == id and queuedPress or 0
    observer, queuedPress = active and id or nil, nil
    return key
end
ui.polish = { armBack = function() end, onEscapeKey = function() cues = cues + 1 end }
ui.rightClick = function(screen)
    eq(screen, top, "only the active lobby receives a press")
    clicks = clicks + 1
    return true
end
local function enterKey() queuedPress = 1 end
local function escapeKey() queuedPress = 2 end
local nav = Nav.new(ui, pages, input, keyboard)
do
    local legacy = Nav.new({}, pages, input, keyboard)
    eq(legacy.shortcut("M"), false, "no Ctrl shortcut advertised with an older DLL")
    eq(legacy.press(1, true), nil, "no callback fallback for a missing reader")
    Key, ModifierKey = { M = 77, Y = 89 }, { CONTROL = 17 }
    IsKeyBindRegistered = function(key, mods) return key == Key.M and mods[1] == ModifierKey.CONTROL end
    eq(nav.shortcut("M"), false, "another mod owns Ctrl+M")
    eq(nav.shortcut("Y"), true, "free shortcut")
    IsKeyBindRegistered = function() error("unavailable") end
    eq(nav.shortcut("Y"), false, "a failed shortcut check leaves the menu usable")
    Key, ModifierKey, IsKeyBindRegistered = nil, nil, nil
end
local function tick(p, k)
    now = now + .04
    pad, keys = p or 0, k or 0
    local task = assert(pending, table.concat(warnings))
    pending = nil
    task()
    eq(#warnings, 0, "navigation errors")
end
local function make(kind)
    local s = widget(kind)
    s.bIsBackHandler = true
    local function add(page)
        for _, group in ipairs(pages[page]) do
            for _, spec in ipairs(group) do
                s[spec.key] = widget(spec.key)
                if spec.parent then s[spec.parent] = widget(spec.parent) end
                if spec.scroll then s[spec.scroll] = widget(spec.scroll) end
            end
        end
    end
    add(kind)
    if kind == "lobby" then
        add("card")
        s.PlayerCard = widget("PlayerCard")
        s.PlayerCard.visible = false
    end
    if kind == "lobby" or kind == "postgame" then
        add("report")
        s.Report = widget("Report")
        s.Report.visible = false
    end
    for i = 0, 2 do s["HintKey" .. i], s["HintAct" .. i] = widget(), widget() end
    function s:MJ_Event(e)
        if nav.event(self, e) then
            events[#events + 1] = e
            if e == "pcard_dismiss" then s.PlayerCard.visible = false end
            if e == "report_cancel" then s.Report.visible = false end
        end
    end
    return s
end
local function enter(s, button)
    top, focused = s, button
    nav.adopt(s, s.key)
    nav.adopt(s, s.key)
    tick()
    tick()
end
local function activate(w, action)
    w:SetFocus()
    tick()
    events = {}
    tick(4096)
    tick(4096)
    tick()
    eq(#events, 1, "once " .. w.key)
    eq(events[1], action, "route " .. w.key)
end
local lobby = make("lobby")
top = widget("transition")
nav.adopt(lobby, "lobby")
tick(4096)
tick()
tick()
enter(lobby, lobby.Start)
queuedPress = 3
eq(clicks, 0, "no Lua callback while a lobby redraw is in progress")
tick(); tick()
eq(clicks, 1, "one right-click delivered on the game thread")
queuedPress = 3
popup = widget("popup")
tick()
popup = nil
tick(); tick()
eq(clicks, 1, "popup discards a right-click")
queuedPress = 3
slot = nil
tick()
slot = 0
tick(); tick()
eq(clicks, 1, "foreground loss discards a right-click")
eq(lobby.Start.tint, .18, "focused button visible")
eq(lobby.HintKey0.text, "ENTER")
tick(2)
tick()
eq(focused, lobby.Start, "allow Slate time to navigate")
tick()
eq(focused, lobby.Invite, "D-pad fallback on a swallowed press")
lobby.ChangeMap.visible, lobby.GameType.visible, lobby.GameSettings.visible = false, false, false
tick(2); tick(); tick()
eq(focused, lobby.Listing, "hidden duplicates are not focus stops")
tick(8); tick(); tick()
eq(focused, lobby.MapTile, "go right into the map card")
eq(lobby.MapTile.links[1], lobby.ModeTile, "native right goes to game type")
tick(4); tick(); tick()
eq(focused, lobby.Listing, "go left to the same action")
activate(lobby.MapTile, "changemap")
tick(8); tick(); tick()
eq(focused, lobby.ModeTile, "right reaches game type")
activate(lobby.ModeTile, "gametype")
tick(2); tick(); tick()
eq(focused, lobby.RulesButton, "down reaches game settings")
activate(lobby.RulesButton, "gamesettings")
lobby.ChangeMap.visible, lobby.GameType.visible, lobby.GameSettings.visible = true, true, true
lobby.ChangeMap:SetFocus()
tick(2)
tick(2)
tick(2)
eq(focused, lobby.ChangeMap, "native move is not duplicated")
for _ = 1, 11 do tick(2) end
eq(focused, lobby.ChangeMap, "native move leaves repeats to Slate")
tick()
tick(0, 1)
tick()
tick()
eq(focused, lobby.Invite, "keyboard fallback")
tick(2)
slot = nil
tick()
slot = 0
tick()
tick()
eq(focused, lobby.Invite, "loss of focus cancels a pending move")
activate(lobby.GameSettings, "gamesettings")
activate(lobby.MaxPlayersUp, "maxup")
activate(lobby.ShareShow, "share_show")
activate(lobby.ChangeMap, "changemap")
activate(lobby.FindGames, "findgames")
activate(lobby.Theater, "theater")
events = {}
tick(4096)
lobby.Listing:SetFocus()
tick()
eq(#events, 0, "focus changed during press")
lobby.Listing.pressed = true
tick(4096)
lobby.Listing.pressed = false
lobby:MJ_Event("listing")
tick()
eq(#events, 1, "native press does not also synthesize a click")
tick(4096)
lobby:MJ_Event("listing")
tick()
eq(#events, 2, "observed activation wins over the fallback")
tick(4096)
slot = -1
tick()
eq(#events, 2, "a disconnect is not a release")
tick(0, 4096)
tick()
eq(#events, 3, "Enter works on a PC without a controller")
slot = 0
tick(4096)
tick()
eq(#events, 3, "held button on reconnect")
tick(4096)
popup = widget("popup")
tick()
popup = nil
tick()
eq(#events, 3, "native popup interrupts accept")
tick(4096)
layout.ContentStack.WidgetList = { lobby }
top = widget("friends")
tick()
tick(4096)
top = lobby
tick()
layout.ContentStack.WidgetList = {}
eq(#events, 3, "no delayed click through a native submenu")
tick(4096)
slot = nil
tick()
slot = 0
tick()
eq(#events, 3, "focus loss interrupts accept")
tick(4096)
lobby.Listing.enabled = false
tick()
eq(#events, 3, "disabled at release")
events = {}
lobby.RulesButton:SetFocus()
tick()
tick()
tick()
enterKey()
tick()
eq(events[1], "gamesettings", "short Enter between samples")
tick(); tick(); tick()
enterKey()
lobby:MJ_Event("gamesettings")
tick()
eq(#events, 2, "native activation cancels queued Enter")
enterKey()
tick()
eq(#events, 2, "late Enter callback cannot double fire")
tick(); tick(); tick()
enterKey()
lobby:MJ_Event("gamesettings")
now = now + .12
tick()
eq(#events, 3, "a slow frame cannot replay a natively handled Enter")
tick(); tick(); tick()
enterKey()
lobby.Invite:SetFocus()
tick()
eq(#events, 3, "short Enter belongs to original focus")
enterKey()
popup = widget("dialog")
tick()
popup = nil
tick(); tick()
eq(#events, 3, "no Enter through popup")
lobby.Start:SetFocus()
tick()
lobby.MapTile.mode = 3
lobby.ModeTile.enabled = false
tick(512)
eq(focused, lobby.RulesButton, "next section skips host-only and disabled tiles")
tick()
lobby.FFAPlayerRow0.visible = false
tick(512)
eq(focused, lobby.FFAPlayerBtn1, "skips collapsed row")
eq(lobby.RosterScroll.scrolled, focused)
tick(16384)
eq(events[#events], "roster_click:FFA:1", "profile from focused row")
lobby.PlayerCard.visible = true
tick()
eq(focused, lobby.PlayerCardProfile)
eq(lobby.bIsBackHandler, false, "don't pop lobby behind player card")
tick() -- discard keys held as the modal opened
events = {}
tick(0, 131072)
tick(0, 131072)
eq(#events, 1, "only one voice action per V press")
eq(events[1], "pcard_voice")
tick()
tick(32768)
eq(events[2], "pcard_voice", "Y on a player card")
tick()
activate(lobby.PlayerCardVoice, "pcard_voice")
activate(lobby.PlayerCardClose, "pcard_activate_close")
lobby.Report.visible = true
tick()
tick()
eq(nav.event(lobby, "pcard_kick"), false, "no card actions behind report")
eq(nav.event(lobby, "pcard_voice"), false, "no voice actions behind report")
eq(nav.event(lobby, "start"), false, "no lobby actions behind report")
activate(lobby.Reason6, "reason:6")
tick(32768)
eq(keyboard.above, true, "report keyboard leaves the multiline field visible")
lobby.ReportText.text = string.rep("ñ", 999)
tick()
tick(4096)
eq(lobby.ReportText.text, string.rep("ñ", 999) .. "q", "accented letters count as one report unit")
tick()
tick(4096)
eq(lobby.ReportText.text, string.rep("ñ", 999) .. "q", "stop at the Hub report limit")
lobby.ReportText.text = string.rep("a", 999) .. "😃"
tick()
tick(4096)
eq(lobby.ReportText.text, string.rep("a", 999) .. "😃", "do not truncate a long pasted draft on insert")
tick()
tick(16384)
eq(lobby.ReportText.text, string.rep("a", 999), "can still erase a whole emoji")
lobby.ReportText.text = ""
tick()
tick(4096)
tick()
tick(0, 4096)
eq(keyboard.visible, false, "keyboard Enter takes over a draft")
eq(focused, lobby.ReportText)
eq(lobby.ReportText.text, "q")
eq(#events, 1, "handoff cannot send a report")
tick()
tick(8192)
eq(events[#events], "report_cancel")
lobby.PlayerCard.visible = false
tick()
eq(lobby.bIsBackHandler, true)
eq(focused, lobby.FFAPlayerBtn1, "restore roster focus")
lobby.PlayerCard.visible = true
tick()
tick()
tick(8192)
eq(events[#events], "pcard_dismiss", "Back never moves a player")
tick(8192)
eq(lobby.bIsBackHandler, false, "keep held B out of the parent screen")
tick()
eq(lobby.bIsBackHandler, true)
escapeKey()
tick()
eq(cues, 1, "CommonUI owns ordinary Escape and plays one cue")
lobby.PlayerCard.visible = true
tick(); tick()
events = {}
escapeKey()
popup = widget("dialog")
tick()
popup = nil
tick(); tick()
eq(#events, 0, "Escape cannot pass through a popup")
escapeKey()
slot = nil
tick()
slot = 0
tick(); tick()
eq(#events, 0, "focus loss cancels a pending Escape")
escapeKey()
lobby.Report.visible = true
tick(); tick()
eq(#events, 0, "card Escape cannot dismiss a new report")
queuedPress = 3
tick()
eq(clicks, 1, "report blocks right-click")
escapeKey()
tick(0, 8192)
tick(0, 8192)
tick()
eq(#events, 1, "sampled and quick Escape dismiss one layer")
eq(events[1], "report_cancel")
eq(lobby.bIsBackHandler, false, "card still owns Back")
escapeKey()
tick()
tick()
eq(events[2], "pcard_dismiss", "short Escape dismisses without activating a team action")
eq(cues, 1, "inline Escape leaves the parent Back cue armed")
eq(lobby.bIsBackHandler, true)
eq(focused, lobby.FFAPlayerBtn1, "short Escape restores profile row focus")
keyboardOnly = true
ui.split.options.keyboard = true
tick()
eq(route, 2)
ui.split.options.keyboard = false
tick()
eq(route, 1)
keyboardOnly = nil

local map = make("mapselect")
enter(map, map.Map0)
activate(map.Map79, "map:79")
eq(map.MapList.scrolled, map.Map79)
activate(map.Mode1, "mode:1")
activate(map.Variant3, "variant:3")
activate(map.FilterInstalled, "filter:installed")
tick(32768)
eq(keyboard.visible, true)
tick()
tick(4096)
eq(map.SearchBox.text, "q")
tick()
tick(8192)
eq(map.SearchBox.text, "", "cancel restores the previous query")
eq(map.bIsBackHandler, false, "keyboard back cannot pop the screen")
tick(8192)
eq(map.bIsBackHandler, false)
tick()
eq(map.bIsBackHandler, true)
tick(32768)
tick()
tick(4096)
tick()
escapeKey()
tick()
eq(keyboard.visible, false)
eq(map.SearchBox.text, "", "short Escape restores the previous query")
eq(map.bIsBackHandler, true, "parent owns Back again")
tick()
tick(32768)
tick()
tick(4096)
tick()
tick(512)
eq(map.SearchBox.text, "q", "done keeps query without choosing a map")
eq(keyboard.visible, false)
tick()
tick(32768)
tick()
tick(4096)
slot = -1
tick()
eq(keyboard.visible, false)
eq(focused, map.SearchBox, "unplug returns the query to keyboard editing")
eq(map.SearchBox.text, "qq", "disconnect preserves draft")
eq(map.bIsBackHandler, true)
slot = 0
tick()
activate(map.Select, "select")
local find = make("findgames")
enter(find, find.Refresh)
activate(find.HeadState, "sort:state")
activate(find.FilterHave, "filter:have")
activate(find.Game39, "game:39")
activate(find.CodeShow, "code_show")
activate(find.CodeJoin, "code_join")
tick(32768)
eq(keyboard.above, false)
tick()
tick(4096)
find.CodeBox:SetFocus()
tick()
eq(keyboard.visible, false, "clicking a field returns editing to the mouse")
eq(find.CodeBox.text, "q")
eq(#events, 1, "handing off a join code must not join")
local theater = make("theater")
enter(theater, theater.PlayFilm)
activate(theater.FilterBookmarked, "filter:bookmarked")
activate(theater.FilmRow47, "film:47")
activate(theater.PlayFilm, "play")
tick(0, 65536)
eq(focused, theater.ShareFilm, "F7 focuses the selected film's Share button")
eq(#events, 1, "F7 alone cannot share")
tick()
local settings = make("settings")
enter(settings, settings.Page0)
tick(512)
eq(focused, settings.Row0Pick, "section starts on a setting")
eq(focused.links[0], settings.Row0Prev)
eq(focused.links[1], settings.Row0Next)
eq(focused.links[3], settings.Row1Pick, "down skips the arrows")
tick()
tick(8)
tick()
tick()
eq(focused, settings.Row0Next, "right selects next value arrow")
eq(events[#events], "hover:0", "show help for the focused row")
settings.Row1.visible = false
tick(2)
tick()
tick()
eq(focused, settings.Row2Next, "down keeps column and skips newly hidden row")
eq(events[#events], "hover:2")
activate(settings.Row11Prev, "prev:11")
activate(settings.Row11Next, "next:11")
activate(settings.Page4, "page:4")
settings.Page4.SetColorAndOpacity = function() error("repainted a popped screen") end
settings.IsActivated = function() error("queried a popped screen") end
top, focused = nil, nil
tick()
top = lobby
tick()
eq(focused, lobby.FFAPlayerBtn1, "restore lobby after transient empty stack")
local gameType = make("gametype")
enter(gameType, gameType.Mode0)
activate(gameType.Variant4, "variant:4")
local download = make("download")
enter(download, download.Download)
activate(download.Cancel, "cancel")
local post = make("postgame")
enter(post, post.Vote0)
activate(post.Vote3, "vote:3")
activate(post.Tab1, "tab:1")
tick(32 + 16384)
eq(focused, post.ShareReplay, "View+X focuses the postgame Share button")
eq(#events, 1, "no share on shortcut")
tick()
activate(post.RowButton17, "row:17")
activate(post.ShareReplay, "share_replay")
activate(post.Lobby, "lobby")
top = lobby
focused = nil
tick()
eq(focused, lobby.FFAPlayerBtn1, "return from pushed screens")

-- Start at the initial focus and follow the same explicit links that
-- Slate uses. Every generated target must be reachable without a mouse.
local reached = 0
local function traverse(screen, page)
    local seen, start = {}, focused
    local function visit()
        assert(focused and screen[focused.key] == focused, "escaped " .. page)
        seen[focused.key] = true
    end
    for _ = 1, 150 do
        visit()
        if page == "settings" and focused.key:match("^Row") then
            local here = focused
            for _ = 1, 3 do
                assert(focused.links[1], "no right link"):SetFocus()
                tick()
                visit()
            end
            eq(focused, here, "right wraps the setting")
        end
        assert(focused.links[3], "no down link on " .. focused.key):SetFocus()
        tick()
        if focused == start then break end
    end
    eq(focused, start, "down wraps " .. page)
    for _, group in ipairs(pages[page]) do
        for _, spec in ipairs(group) do
            eq(seen[spec.key], true, page .. " unreachable " .. spec.key)
            reached = reached + 1
        end
    end
end
for _, page in ipairs({ "lobby", "mapselect", "settings", "findgames", "gametype", "download", "theater", "postgame" }) do
    local screen = make(page)
    enter(screen)
    traverse(screen, page)
    if screen.PlayerCard then
        screen.PlayerCard.visible = true
        tick()
        traverse(screen, "card")
    end
    if screen.Report then
        screen.Report.visible = true
        tick()
        traverse(screen, "report")
    end
end
top = nil
for _ = 1, 16 do if pending then tick() end end
eq(pending, nil, "no input polling during play")

-- Another mod's screen brings its own page table (MJOLNIRArmory).
keyboardOnly, ui.split.options.keyboard = nil, nil
local own = dofile("mods/MJOLNIRArmory/Scripts/pages.lua")
local captured
nav = Nav.new(ui, own, input, keyboard, { capture = function(name, on) captured = on and name end }, "armory")
local armory = widget("armory")
armory.bIsBackHandler = true
for _, page in ipairs({ "armory", "name", "share", "confirm" }) do
    for _, group in ipairs(own[page]) do
        for _, spec in ipairs(group) do
            armory[spec.key] = widget(spec.key)
            if spec.parent then armory[spec.parent] = armory[spec.parent] or widget(spec.parent) end
        end
    end
end
for i = 0, 5 do
    armory["HintKey" .. i], armory["HintAct" .. i] = widget(), widget()
    armory["Hint" .. i] = widget()
    armory["Hint" .. i].SetVisibility = function(self, mode) self.mode = mode end
end
for _, name in ipairs({ "NamePanel", "SharePanel", "ConfirmPanel" }) do armory[name] = widget(name) armory[name].visible = false end
local function armoryEvent(self, e) if nav.event(self, e) then events[#events + 1] = e end end
armory.MJ_Event = armoryEvent
slot, events = 0, {}
enter(armory, armory.Cell0)
eq(captured, "armory", "the instance has its own name")
eq(armory.HintKey2.text, "LB / RB") eq(armory.HintKey4.text, "RS") eq(armory.Hint5.mode, 3, "all six are used")

-- Every button that shows is reached with the four directions alone, from
-- any other, in each of the screen's states.
local function walk(label, hidden, cells, swatches)
    for _, group in ipairs(own.armory) do
        for _, spec in ipairs(group) do
            local gone = false
            for _, pattern in ipairs(hidden) do gone = gone or spec.key:find(pattern) ~= nil end
            local kind, n = spec.key:match("^(%a+)(%d+)$")
            if kind == "Cell" then gone = tonumber(n) >= cells elseif kind == "Swatch" then gone = tonumber(n) >= swatches end
            armory[spec.key].visible = not gone and spec.key ~= "LogoButton"
        end
    end
    local shown = {}
    for _, group in ipairs(own.armory) do
        for _, spec in ipairs(group) do if armory[spec.key].visible then shown[#shown + 1] = armory[spec.key] end end
    end
    for _, w in ipairs(shown) do w:SetFocus() nav.refresh() tick() tick() end
    for _, from in ipairs({ shown[1], shown[#shown], armory.TabArmor }) do
        local seen, queue, count = { [from] = true }, { from }, 1
        while #queue > 0 do
            local w = table.remove(queue)
            for dir = 0, 3 do
                local next = w.links[dir]
                if next then eq(next.visible, true, label .. ": leads to a hidden " .. next.key) end
                if next and not seen[next] then seen[next] = true count = count + 1 queue[#queue + 1] = next end
            end
        end
        eq(count, #shown, label .. ": reached from " .. from.key)
    end
end
local PIECES = { "^WeaponP", "^WeaponN", "^SearchBox", "^Sort", "^GetItem", "^ApplyLook", "^DeleteLook" }
local function with(...) local out = { ... } for _, k in ipairs(PIECES) do out[#out + 1] = k end return out end
walk("everything", { "^GetItem", "^ApplyLook" }, 24, 24)
walk("a full page", with(), 24, 11)
walk("a short page", with("^Page"), 5, 0)
walk("one piece", with("^Page"), 1, 3)
walk("weapons", { "^SearchBox", "^Sort", "^Page", "^GetItem", "^ApplyLook", "^DeleteLook" }, 7, 0)
walk("no looks", { "^Weapon", "^SearchBox", "^Sort", "^Page", "^Equip", "^GetItem", "^ApplyLook", "Look$" }, 0, 0)
walk("the hub", { "^Weapon", "^PagePrev", "^Equip", "^GetItem", "^ShareLook", "^DeleteLook" }, 24, 0)
walk("the hub, nothing found", { "^Weapon", "^Page", "^Equip", "^GetItem", "Look$" }, 0, 0)
walk("everything", { "^GetItem", "^ApplyLook" }, 24, 24)
armory.Cell5:SetFocus() tick() tick()
eq(armory.Cell5.links[0], armory.Cell4) eq(armory.Cell5.links[1], armory.Cell6)
eq(armory.Cell5.links[2], armory.Cell1) eq(armory.Cell5.links[3], armory.Cell9)
eq(armory.Cell5.links[4], nil, "directional links only")

-- Buttons of its own: tabs on the shoulders, a held turn on the triggers.
local MASK = { rb = 512, lt = 1024, rt = 2048 }
for name, mask in pairs(MASK) do eq(input:down(name), false, name .. tostring(mask)) end
events = {}
tick(MASK.rb) tick() eq(events[1], "NextTab") eq(focused, armory.Cell5, "the shoulders do not move focus here")
events = {}
tick(MASK.lt) tick(MASK.lt) tick(MASK.lt) eq(#events, 1) eq(events[1], "TurnLeft") tick() eq(events[2], "TurnStop") tick() eq(#events, 2)
eq(armory.HintKey5.text, "Y") events = {} tick(128) tick() eq(events[1], "TurnNear", "the right stick zooms") eq(#events, 1)
eq(nav.event(armory, "NameBox:changed"), true) eq(nav.event(armory, "btn_hover:Cell3"), true)

-- Its panels. The name's leaves the rest usable; the others take only
-- their own buttons, and Back answers each.
events = {}
armory.NamePanel.visible = true tick() tick()
eq(nav.event(armory, "Cell3"), true) eq(armory.bIsBackHandler, false)
tick(8192) eq(events[#events], "NameCancel") tick()
armory.NamePanel.visible, armory.SharePanel.visible = false, true tick() tick()
eq(nav.event(armory, "Cell3"), false) eq(nav.event(armory, "Equip"), false) eq(nav.event(armory, "SharePost"), true)
eq(nav.event(armory, "TurnGrab"), false) eq(nav.event(armory, "TurnDrop"), true, "a release always arrives") eq(nav.event(armory, "TurnStop"), true)
eq(nav.event(armory, "ShareName:changed"), true) eq(nav.event(armory, "ShareCancel"), true)
local count = #events
tick(MASK.rb) tick() eq(#events, count, "no tab change behind a panel")
armory.ConfirmPanel.visible = true tick() tick()
eq(nav.event(armory, "SharePost"), false, "the topmost panel") eq(nav.event(armory, "ConfirmYes"), true)
tick(8192) eq(events[#events], "ConfirmNo") tick()
armory.ConfirmPanel.visible, armory.SharePanel.visible = false, false tick() tick()
eq(armory.bIsBackHandler, true)

local beforeBack = cues
escapeKey()
nav.release()
for _ = 1, 3 do if pending then tick() end end
eq(cues, beforeBack + 1, "CommonUI popped Armory before the next tick, play its Back sound once")
eq(observer, nil, "no input reader left on a released screen")
eq(pending, nil, "released: nothing polls") eq(captured, false)
nav.adopt(armory, "armory")
eq(pending ~= nil, true, "and it opens again")
os.clock = clock
print("menu navigation: " .. checks .. " checks passed, " .. reached .. " controls reached")
