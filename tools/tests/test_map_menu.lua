-- Exercise the actual MapMenu provider with and without the optional Lobby API.
local shared = {}
ModRef = {
    GetSharedVariable = function(_, key) return shared[key] end,
    SetSharedVariable = function(_, key, value) shared[key] = value end,
}
local host = dofile("mods/MJOLNIRLobby/Scripts/menu_api.lua")
local checks = 0
local function eq(got, want)
    checks = checks + 1
    assert(got == want, "wanted " .. tostring(want) .. ", got " .. tostring(got))
end

local menu, players, popup, active = {}, { {} }, nil, true
local lookedUp, opened, debugShown = 0, 0, 0
local layout = {
    PopupsStack = { GetActiveWidget = function() return popup end },
    ContentStack = { GetActiveWidget = function() return menu end },
}
local function name(s) return { ToString = function() return s end } end
function menu:IsValid() return true end
function menu:GetFName() return name("MainMenu") end
function menu:IsActivated() return active end
function menu:IsVisible() return true end
function menu:GetAddress() return 12 end
function menu:GetOuter() return { GetOuter = function() return layout end } end
function menu:OnToggleDebugMenu() debugShown = debugShown + 1 end
function menu:BndEvt__WBP_MainMenu_DebugMenuButton_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature()
    opened = opened + 1
end
local function start(withPanel)
    local jobs, commands, restart = {}, {}, nil
    local env = setmetatable({
        print = function() end,
        dofile = function(file)
            if not withPanel then error("Lobby is absent") end
            return dofile((file:gsub("\\", "/")))
        end,
        FindFirstOf = function(kind)
            eq(kind, "GameEngine")
            return { IsValid = menu.IsValid, GameViewport = { GameInstance = { LocalPlayers = players } } }
        end,
        FindAllOf = function(kind)
            eq(kind, "WBP_MainMenu_C")
            lookedUp = lookedUp + 1
            return { menu }
        end,
        ExecuteInGameThreadWithDelay = function(delay, fn) jobs[delay] = fn end,
        RegisterConsoleCommandHandler = function(id, fn) commands[id] = fn end,
        RegisterHook = function(_, fn) restart = fn end,
    }, { __index = _G })
    assert(loadfile("mods/MJOLNIRMapMenu/Scripts/main.lua", "t", env))()
    jobs[5000]()
    return jobs, commands, function(id)
        restart({ get = function()
            return {
                IsLocalController = function() return true end,
                Player = { ControllerId = id },
                GetWorld = function() return { GetFName = function() return name("Frontend") end } end,
            }
        end })
    end
end

local jobs, commands, restart = start(true)
local action = host.list()[1]
eq(action.label, "MAP SELECT")
eq(action.section, "solo")
host.host(true)
jobs[1000]()
jobs[120]()
eq(lookedUp, 0)
restart(1)
eq(jobs[3000], nil)
restart(0)
jobs[3000]()
eq(debugShown, 0)
eq(host.request(action.id, false), true)
jobs[120]()
jobs[120]()
eq(opened, 1)
eq(debugShown, 0)
-- A guest, popup or screen transition between click and dispatch cancels the action.
host.request(action.id, false)
players[2] = {}
jobs[120]()
eq(lookedUp, 1)
players[2] = nil
host.request(action.id, false)
popup = menu
jobs[120]()
popup = nil
host.request(action.id, false)
active = false
jobs[120]()
eq(opened, 1)
active = true
commands.mjolnir_menu_debug()
eq(debugShown, 1)

-- Older installs keep the original frontend entry point and manual commands.
jobs, commands, restart = start(false)
eq(jobs[1000], nil)
restart(1)
eq(jobs[3000], nil)
restart(0)
jobs[3000]()
eq(debugShown, 2)
commands.mjolnir_menu_open()
eq(opened, 2)
print(string.format("Map menu: %d checks passed", checks))
