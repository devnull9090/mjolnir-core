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

-- UI actions and the familiar shortcuts share the same state and guards.
local keys, opened, refreshed, record, appended = {}, 0, 0, nil, 0
Key = { Y = "Y", U = "U" }
ModifierKey = { CONTROL = "Ctrl" }
function IsKeyBindRegistered(key) return keys[key] ~= nil end
function RegisterKeyBind(key, mods, callback) eq(mods[1], "Ctrl"); keys[key] = callback end
function ExecuteInGameThread(fn) fn() end
function ExecuteInGameThreadWithDelay(_, fn) fn() end
local main = { active = true, MainButtonContainer = {
    AddChildToButtonContainer = function() appended = appended + 1 end } }
local lobby = { active = false }
local env = {
    alive = function(o) return o and o.active end, inFrontend = function() return worldName == "Frontend" end,
    lobby = function() return lobby end, mainMenu = function() return main end, cardOpen = function() return false end,
    refreshLobby = function() refreshed = refreshed + 1 end,
    hideInvites = function(screen) screen.localSetup = true end,
    openLobby = function() opened = opened + 1; lobby.active = true; main.active = false end, note = function() end,
}
ui.button = function() return { widget = { SetVisibility = function() end } } end
ui.push = function(spec)
    record = { spec = spec, buttons = spec.buttons, screen = { active = true } }
    return record
end
ui.label = function(button, text) button.label = text end
ui.describe = function(rec, text) rec.spec.description = text end
ui.syncMainMenuShaderLock = function() end
ui.pop = function(rec) rec.screen.active = false end
opts.stock = true
local stock = Menu(ui, split, env)
eq(next(keys), nil); stock.open(false); eq(record.buttons[1].label, "BACK")
opts.stock, opts.enabled = false, false
Menu(ui, split, env).inject(main); eq(appended, 0); eq(next(keys), nil)
opts.enabled = true
local menu = Menu(ui, split, env)
menu.inject(main); menu.inject(main); eq(appended, 1)
menu.open(false)
eq(record.screen.localSetup, true)
record.buttons[2].onClick(); record.buttons[3].onClick()
eq(opts.vertical, true); eq(opts.keyboard, true); eq(maps.bUseSplitscreen, false)
record.buttons[1].onClick()
eq(opened, 1); eq(refreshed, 1); eq(maps.bUseSplitscreen, true)
eq(maps.bOffsetPlayerGamepadIds, true); eq(maps.TwoPlayerSplitscreenLayout, 1)
worldName = "BGL"; keys.U(); eq(split.count(), 2)
worldName = "Frontend"; keys.U(); eq(split.count(), 1)
menu.open(true); eq(record.buttons[1].label, "INVITE FRIENDS")
eq(record.screen.localSetup, nil)
lobby.active = false -- the setup screen is now on top
keys.Y(); eq(split.count(), 2); eq(opened, 1)
localPlayers[2], states[2] = nil, nil
split.sync(true); eq(split.active(), false); eq(maps.bUseSplitscreen, false)

-- Only the CU5 vertical-split transform should be corrected, once.
local overlay = { RenderTransform = { Scale = { X = 0.5, Y = 0.5 }, Translation = { X = -480, Y = -540 } } }
function overlay:SetRenderTranslation(t) self.RenderTransform.Translation = t end
Hud.align(overlay, 3840, 2160); Hud.align(overlay, 3840, 2160)
eq(overlay.RenderTransform.Translation.X, -960); eq(overlay.RenderTransform.Translation.Y, -1080)
overlay.RenderTransform.Translation = { X = -479, Y = -20 }
Hud.align(overlay, 3840, 2160); eq(overlay.RenderTransform.Translation.X, -479)
print("Local split screen: " .. checks .. " checks passed")
