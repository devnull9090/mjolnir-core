-- Lua 5.4. Exercise the actual player manager, menu callbacks and shortcuts
-- without UE4SS. The in-game two-pad check is in docs/split_screen.md.
local dir = "mods/MJOLNIRLobby/Scripts/"
local Split = dofile(dir .. "splitscreen.lua")
local Menu = dofile(dir .. "split_menu.lua")
local Json = dofile(dir .. "json.lua")
local Hud = dofile("mods/MJOLNIRHud/Scripts/split_hud.lua")
local checks = 0
local function eq(got, want)
    checks = checks + 1
    assert(got == want, "wanted " .. tostring(want) .. ", got " .. tostring(got))
end

local choices = Split.options(Json, '{"values":{"split_input":"keyboard","split_layout":"vertical"}}')
eq(choices.keyboard, true); eq(choices.vertical, true)
-- Match the launcher's actual setting IDs and option values to the
-- in-game reader. The defaults must work without a settings file too.
local manifest = assert(io.open("mods/MJOLNIRLobby/mod.json", "rb"))
local fields = {}
for _, field in ipairs(Json.decode(manifest:read("a")).settings) do fields[field.key] = field end
manifest:close()
for key, expected in pairs({ split_input = "controllers,keyboard,off", split_layout = "horizontal,vertical" }) do
    local field, values = assert(fields[key]), {}
    eq(field.type, "select")
    for _, option in ipairs(field.options) do values[#values + 1] = option.value end
    eq(table.concat(values, ","), expected)
    eq(field.default, values[1])
end
eq(Split.options(Json, '{"values":{"split_input":"off"}}').enabled, false)
eq(Split.options(Json, "bad").enabled, true)
eq(Split.options(Json, "", " ;SplitScreenMod : 1\nSplitScreenMod : 0", false).stock, false)
eq(Split.options(Json, "", "  splitscreenMOD : 1  \r\nKeybinds : 1", false).stock, true)
eq(Split.options(Json, "", nil, true).stock, true)
local xbox = Split.options(Json, "", nil, false, [[Game\Meteorite\Binaries\WinGDK\ue4ss]])
assert(xbox.warning:find("black screen", 1, true))
eq(Split.options(Json, "", nil, false, "game/Binaries/WINGDK/ue4ss").warning, xbox.warning)
eq(Split.options(Json, "", nil, false, [[WinGDK\Binaries\Win64\ue4ss]]).warning, nil)
eq(choices.warning, nil)

local localPlayers, worldName, signed, shaders, host = {}, "Frontend", true, false, true
local states = {}
local world = {
    GameState = { PlayerArray = states }, GetFName = function() return { ToString = function() return worldName end } end,
    AuthorityGameMode = { ChangeName = function(_, pc, name) pc.PlayerState.name = name end },
}
local function join(id, name)
    local state = { name = name, GetPlayerName = function(s) return { ToString = function() return s.name end } end }
    local user = { ControllerId = id }
    user.PlayerController = {
        PlayerState = state, Player = user, GetWorld = function() return world end,
        IsLocalController = function() return true end,
    }
    localPlayers[id + 1], states[id + 1] = user, state
    return user.PlayerController
end
local first = join(0, "Host")
local ui = {
    valid = function(o) return o ~= nil and not o.invalid end, addressOf = function(o) return o end,
    localPlayers = function() return localPlayers end, playerController = function() return first end,
    startupReady = function() return signed end, shadersCompiling = function() return shaders end, log = function() end,
}
local net = { isHost = function() return host end }
local private, creates, removals, fail = 0, 0, 0, nil
local games = { setPublic = function(on) eq(on, false); private = private + 1 end }
local routed, unavailable, beats = false, false, 0
function games.splitPad(on)
    if on and unavailable then return false, "unavailable" end
    routed, beats = on, beats + 1
    return true
end
local maps = { bOffsetPlayerGamepadIds = true, bUseSplitscreen = false, TwoPlayerSplitscreenLayout = 1 }
local gameplay = {}
function gameplay:CreatePlayer(context, id, spawn)
    eq(context, first); eq(id, 1); eq(spawn, true); eq(maps.bUseSplitscreen, true)
    creates = creates + 1
    if fail == "error" then error("no controller") end
    if fail == "null" then return nil end
    return join(1, "257")
end
function gameplay:RemovePlayer(pc, destroy)
    eq(pc, localPlayers[2].PlayerController); eq(destroy, true)
    assert(pc ~= first)
    removals = removals + 1
    if fail ~= "busy" then localPlayers[2], states[2] = nil, nil end
end
function StaticFindObject(path)
    if path:find("Default__GameMapsSettings", 1, true) then return maps end
    if path:find("Default__GameplayStatics", 1, true) then return gameplay end
end

local opts = Split.options(Json)
local split = Split.new(ui, net, games, opts)
eq(split.count(), 1); eq(split.active(), false); eq(split.onlineBlock(), nil)
eq(opts.keyboard, false); eq(opts.vertical, false)
signed = false; eq(split.change(true), false); signed = true
shaders = true; eq(split.change(true), false); shaders = false
host = false; eq(split.change(true), false); host = true
worldName = "BGL"; eq(split.change(true), false); worldName = "Frontend"
states[2] = {}; eq(split.change(true), false); states[2] = nil
opts.stock = true; eq(split.change(true), false); opts.stock = false
opts.enabled = false; eq(split.change(true), false); opts.enabled = true
eq(creates, 0)
for _, how in ipairs({ "error", "null" }) do
    fail = how
    eq(split.change(true), false); eq(split.active(), false)
    eq(maps.bUseSplitscreen, false); eq(maps.bOffsetPlayerGamepadIds, true); eq(maps.TwoPlayerSplitscreenLayout, 1)
end
fail = nil
eq(private, 0)
eq(split.change(true), true); eq(private, 1); eq(split.active(), true)
eq(routed, false); eq(beats, 0)
eq(maps.bOffsetPlayerGamepadIds, false); eq(maps.TwoPlayerSplitscreenLayout, 0)
eq(split.guestState(), states[2]); eq(states[2].name, "Player 2")
assert(split.onlineBlock()); assert(split.startError({ forge = true }))
eq(split.startError({}), nil)
states[3] = {}; assert(split.startError({})); states[3] = nil
eq(split.change(true), false); eq(creates, 3)
split.starting(); eq(split.change(false), false)
worldName = "BCK"; split.sync(false)
eq(split.change(false), false); eq(split.toggle("keyboard"), false)
-- The controller from before travel must never be used again.
localPlayers[2].PlayerController.invalid = true
join(1, "Player 2")
worldName = "Frontend"; split.sync(true)
localPlayers[2].ControllerId = 0
eq(split.change(false), false); eq(removals, 0)
localPlayers[2].ControllerId = 1
fail = "busy"; eq(split.change(false), false); eq(split.active(), true)
fail = nil; eq(split.change(false), true)
eq(maps.bUseSplitscreen, false); eq(maps.bOffsetPlayerGamepadIds, true); eq(maps.TwoPlayerSplitscreenLayout, 1)
eq(split.active(), false); eq(split.onlineBlock(), nil)
join(1, "Other mod")
eq(split.change(false), false); eq(split.toggle("vertical"), false); eq(removals, 2)
join(2, "Third"); assert(split.startError({}))
localPlayers[2], states[2], localPlayers[3], states[3] = nil, nil, nil, nil

-- A missing native router must not strand a guest with no usable pad.
opts.keyboard, unavailable = true, true
eq(split.change(true), false); eq(split.active(), false); eq(maps.bUseSplitscreen, false)
eq(routed, false)
unavailable, fail = false, "null"
eq(split.change(true), false); eq(routed, false)
fail, opts.keyboard = nil, false

-- UI actions and the familiar shortcuts share the same state and guards.
local opened, refreshed, record, changed = 0, 0, nil, 0
local sampleSetup, key
ui.menuReady = function(screen) return screen.active and not screen.popup end
ui.navigation = {
    shortcut = function(letter) return letter == "Y" or letter == "U" end,
    press = function(id, active)
        if not active then key = nil; return end
        eq(id, record.screen)
        local pending = key
        key = nil
        return pending
    end,
}
function ExecuteInGameThreadWithDelay(delay, fn)
    if delay == 40 then sampleSetup = fn else fn() end
end
local main = { active = true }
local lobby = { active = false }
local env = {
    alive = function(o) return o and o.active end, inFrontend = function() return worldName == "Frontend" end,
    lobby = function() return lobby end, mainReady = function() return main.active end, cardOpen = function() return false end,
    mainChanged = function() changed = changed + 1 end,
    refreshLobby = function() refreshed = refreshed + 1 end,
    hideInvites = function(screen) screen.localSetup = true end,
    openLobby = function() opened = opened + 1; lobby.active = true; main.active = false end, note = function() end,
}
ui.push = function(spec)
    record = { spec = spec, buttons = spec.buttons, screen = { active = true } }
    return record
end
ui.label = function(button, text) button.label = text end
ui.describe = function(rec, text) rec.spec.description = text end
ui.pop = function(rec) rec.screen.active = false end
opts.stock = true
local stock = Menu(ui, split, env)
eq(stock.shortcut(true), "+"); stock.open(false); eq(record.buttons[1].label, "BACK")
eq(sampleSetup, nil)
opts.stock, opts.enabled = false, false
eq(Menu(ui, split, env).shortcut(false), "-")
opts.enabled = true
local menu = Menu(ui, split, env)
eq(menu.shortcut(true), "CTRL+Y")
eq(menu.shortcut(false), "CTRL+U")
eq(menu.inject, nil)
opts.warning = xbox.warning
menu.open(false)
assert(record.spec.description:find(xbox.warning, 1, true))
eq(record.screen.localSetup, true)
assert(record.spec.description:find("Firefight, Create Match, then Serverless", 1, true))
record.buttons[2].onClick(); record.buttons[3].onClick()
eq(opts.vertical, true); eq(opts.keyboard, true); eq(maps.bUseSplitscreen, false)
record.buttons[1].onClick()
eq(opened, 0); eq(changed, 1); eq(main.active, true); eq(refreshed, 1); eq(maps.bUseSplitscreen, true)
eq(maps.bOffsetPlayerGamepadIds, true); eq(maps.TwoPlayerSplitscreenLayout, 1)
assert(menu.status():find(xbox.warning, 1, true))
opts.warning = nil
assert(menu.status():find("2 PLAYERS", 1, true))
eq(routed, true)
local before = beats
split.sync(true); eq(beats, before + 1)
eq(split.toggle("keyboard"), true); eq(routed, false)
unavailable = true
eq(split.toggle("keyboard"), false); eq(opts.keyboard, false); eq(routed, false)
unavailable = false
eq(split.toggle("keyboard"), true); eq(routed, true)
local guest = localPlayers[2]
localPlayers[2] = nil
split.sync(false); eq(routed, false); eq(split.managed(), true)
localPlayers[2] = guest
split.sync(false); eq(routed, true)
states[3] = {}; split.sync(false); eq(routed, false); states[3] = nil
host = false; split.sync(false); eq(routed, false)
host = true; split.sync(false); eq(routed, true)

-- Regular lobby buttons get focus from CommonUI, but don't receive Accept
-- on CU5. Only a fresh host press and release on one button counts.
main.active, lobby.active = false, true
do
    local schedule = ExecuteInGameThreadWithDelay
    local pending, held, card, focus, hits = nil, true, false, "Start", {}
    function ExecuteInGameThreadWithDelay(_, fn) assert(not pending); pending = fn end
    local function tick(value)
        local fn = assert(pending)
        pending, held = nil, value
        fn()
    end
    env.accept = function(kb) eq(kb, opts.keyboard); return held end
    env.cardOpen = function() return card end
    function lobby:IsVisible() return self.active end
    function lobby:HasFocusedDescendants() return focus ~= nil end
    function lobby:MJ_Event(action) hits[#hits + 1] = action end
    for _, key in ipairs({ "Start", "Invite" }) do
        lobby[key] = {
            HasKeyboardFocus = function() return key == focus end,
            IsVisible = function(btn) return not btn.hidden end,
            GetIsEnabled = function(btn) return not btn.disabled end,
            IsPressed = function(btn) return btn.native end,
            SetFocus = function() focus = key end,
            SetColorAndOpacity = function(btn, color) btn.r = color.R end,
            SetRenderTranslation = function(btn, t) btn.x = t.X end,
        }
    end
    menu.watchLobby(lobby); menu.watchLobby(lobby)
    tick(true); tick(false); eq(#hits, 0); assert(lobby.Start.x > 0)
    tick(true); tick(true); tick(false); eq(#hits, 1); eq(hits[1], "start")
    tick(true); focus = "Invite"; tick(false); eq(#hits, 1)
    eq(lobby.Start.x, 0); eq(lobby.Start.r, 1)
    tick(true); tick(nil); tick(false); eq(#hits, 1)
    tick(true); card = true; tick(false); card = false; eq(#hits, 1)
    for _, flag in ipairs({ "disabled", "hidden", "native" }) do
        lobby.Invite[flag] = true; tick(true); tick(false); eq(#hits, 1)
        lobby.Invite[flag] = false
    end
    tick(true); tick(false); eq(hits[2], "invite")
    tick(true); lobby.active = false; tick(false)
    eq(pending, nil); eq(lobby.Invite.x, 0); eq(#hits, 2)
    lobby.active, focus = true, nil
    menu.watchLobby(lobby); tick(false); eq(focus, "Invite")
    lobby.active = false; tick(false); eq(pending, nil)
    lobby.active = true
    ExecuteInGameThreadWithDelay = schedule
end
worldName = "BGL"; menu.press("remove"); eq(split.count(), 2)
worldName = "Frontend"; menu.press("remove"); eq(split.count(), 1); eq(routed, false)
menu.open(true); eq(record.buttons[1].label, "INVITE FRIENDS")
eq(record.screen.localSetup, nil)
lobby.active = false -- the setup screen is now on top
record.screen.active = false
sampleSetup()
record.screen.active, record.screen.popup = true, true
key = "add"
sampleSetup()
record.screen.popup = false
sampleSetup()
eq(split.count(), 1, "a popup cancels the setup shortcut")
key = "add"
sampleSetup(); eq(split.count(), 2); eq(opened, 0)
local closedSetup = sampleSetup
sampleSetup = nil
closedSetup()
eq(sampleSetup, nil, "stop sampling the closed setup")
eq(changed, 1) -- lobby-originated actions never jump to the main menu
localPlayers[2], states[2] = nil, nil
split.sync(true); eq(split.active(), false); eq(maps.bUseSplitscreen, false)
eq(routed, false)

-- Only the CU5 vertical-split transform should be corrected, once.
local overlay = { RenderTransform = { Scale = { X = 0.5, Y = 0.5 }, Translation = { X = -480, Y = -540 } } }
function overlay:SetRenderTranslation(t) self.RenderTransform.Translation = t end
Hud.align(overlay, 3840, 2160); Hud.align(overlay, 3840, 2160)
eq(overlay.RenderTransform.Translation.X, -960); eq(overlay.RenderTransform.Translation.Y, -1080)
overlay.RenderTransform.Translation = { X = -479, Y = -20 }
Hud.align(overlay, 3840, 2160); eq(overlay.RenderTransform.Translation.X, -479)

-- Native Firefight has no LevelLoader match. Correct both live widgets only
-- for a local vertical pair and leave the UI alone in campaign or solo.
local function native()
    local root = {
        RenderTransform = { Scale = { X = 0.5, Y = 0.5 }, Translation = { X = -480, Y = -540 } },
        SetRenderTranslation = overlay.SetRenderTranslation,
    }
    local w = { WidgetTree = { RootWidget = root }, IsValid = function() return true end,
        IsInViewport = function(self) return not self.gone end }
    Hud.remember(w)
    return w, root.RenderTransform
end
local _, left = native()
local rightHud, right = native()
local engine = { GameViewport = { GameInstance = { LocalPlayers = localPlayers } } }
local oldFind = StaticFindObject
function StaticFindObject(path)
    if path:find("WidgetLayoutLibrary", 1, true) then
        return { GetViewportSize = function() return { X = 1920, Y = 1080 } end,
            GetViewportScale = function() return 0.5 end }
    end
    return oldFind(path)
end
maps.IsValid = function() return true end
maps.bUseSplitscreen, maps.TwoPlayerSplitscreenLayout = true, 1
Hud.firefight(engine, first, "SUR_A30"); eq(left.Translation.X, -480)
join(1, "Player 2")
Hud.firefight(engine, first, "A30"); eq(right.Translation.Y, -540)
maps.TwoPlayerSplitscreenLayout = 0
Hud.firefight(engine, first, "SUR_A30"); eq(right.Translation.X, -480)
maps.TwoPlayerSplitscreenLayout = 1
rightHud.gone = true
Hud.firefight(engine, first, "SUR_B30")
eq(left.Translation.X, -960); eq(right.Translation.X, -480)
rightHud.gone = false
Hud.firefight(engine, first, "SUR_B30")
eq(left.Translation.X, -960); eq(right.Translation.Y, -1080)

-- In our matches the game's VICTORY or DEFEAT stays off every HUD it makes:
-- once each, as soon as the HUD is on the screen with its parts.
local touched = {}
local function outro(name, there, shown)
    local w = { there = there, shown = shown, IsValid = function(self) return self.there end,
        IsInViewport = function(self) assert(self.there, "a HUD that is gone") return self.shown end }
    w.WBP_MatchOutro = { SetRenderOpacity = function(_, o) touched[#touched + 1] = name .. " " .. o end }
    Hud.remember(w)
    return w
end
local function hushed()
    touched = {}
    Hud.hush()
    return table.concat(touched, ", ")
end
-- The two HUDs above have no such part: one error each, which main.lua
-- catches, and no more.
eq(pcall(Hud.hush), false); eq(pcall(Hud.hush), false); eq(pcall(Hud.hush), true)
outro("first", true, true)
eq(hushed(), "first 0"); eq(hushed(), "", "not again")
local later = outro("later", true, false)
eq(hushed(), "", "it is still being made")
later.shown = true
eq(hushed(), "later 0")
-- Two at once, as with two players; and one that went before anyone looked,
-- as a mission's does.
outro("left", true, true) outro("right", true, true)
eq(hushed(), "right 0, left 0"); eq(hushed(), "")
outro("gone", false, true) outro("new", true, true)
eq(hushed(), "new 0"); eq(hushed(), "")
print("Local split screen: " .. checks .. " checks passed")
