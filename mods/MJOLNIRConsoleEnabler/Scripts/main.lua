-- MJOLNIR Console Enabler Mod (Minimal)
-- Enables Unreal Engine developer console for Halo Campaign Evolved
-- Designed to work without HookManager to avoid performance overhead

local UEHelpers = require("UEHelpers")

local WasConsoleCreated = false

-- The game opens the console on Tilde and Tab. Tab is the multiplayer
-- scoreboard (MJOLNIRHud), as in Halo CE on PC, so the console keeps Tilde
-- only. The console reads InputSettings' ConsoleKeys at each key press.
local function FreeTab()
    local ok, moved = pcall(function()
        local settings = StaticFindObject("/Script/Engine.Default__InputSettings")
        local n = 0
        settings.ConsoleKeys:ForEach(function(_, element)
            local key = element:get()
            if key.KeyName:ToString() == "Tab" then
                key.KeyName = FName("Tilde")
                n = n + 1
            end
        end)
        return n
    end)
    if ok and moved and moved > 0 then
        print("[MJOLNIR ConsoleEnabler] Console key: Tilde only (Tab is the scoreboard)\n")
    end
end

local function TryEnableConsole()
    local ok, result = pcall(function()
        local Engine = UEHelpers.GetEngine()
        if not Engine or not Engine:IsValid() then return false end

        local GameViewport = Engine.GameViewport
        if not GameViewport or not GameViewport:IsValid() then return false end

        local ConsoleClass = StaticFindObject("/Script/Engine.Console")
        if not ConsoleClass or not ConsoleClass:IsValid() then return false end

        if not GameViewport.ViewportConsole or not GameViewport.ViewportConsole:IsValid() then
            local CreatedConsole = StaticConstructObject(ConsoleClass, GameViewport)
            if CreatedConsole and CreatedConsole:IsValid() then
                GameViewport.ViewportConsole = CreatedConsole
                WasConsoleCreated = true
                print("[MJOLNIR ConsoleEnabler] SUCCESS: Console created & attached!\n")
                return true
            end
        else
            WasConsoleCreated = true
            print("[MJOLNIR ConsoleEnabler] SUCCESS: Console already exists.\n")
            return true
        end
        return false
    end)
    return ok and result
end

-- Unreal's console keeps its state in a plain C++ FName, 0x70 past the
-- reflected HistoryBuffer (CU5). Declaring it here lets every mod ask
-- MJOLNIRCore's Controls.console() whether the console has the keyboard.
pcall(function()
    RegisterCustomProperty({
        Name = "MJConsoleState",
        Type = PropertyTypes.IntProperty,
        BelongsToClass = "/Script/Engine.Console",
        OffsetInternal = { Property = "HistoryBuffer", RelativeOffset = 0x70 },
    })
end)

local here = (debug.getinfo(1, "S").source or ""):gsub("^@", ""):gsub("\\", "/")
local mods = here:match("^(.*)/[^/]+/[Ss]cripts/[^/]+$") or ".."
local hasControls, Controls = pcall(dofile, mods .. "/MJOLNIRCore/Scripts/Controls.lua")

-- During play the console opens without the keyboard: letters, Enter and even
-- the keys that close it go nowhere. Giving the viewport the game's input
-- mode again puts them through. Over a menu the cursor has to stay as well.
--
-- The next level's screens take the keyboard away again, which would leave
-- the console and the menu under it both deaf. So it closes with its level.
-- The engine reports neither, hence a look twice a second while it is open.
local openedIn
local function CloseWithLevel()
    if not Controls.console() then openedIn = nil return end
    local pc = Controls.player()
    if pc and pc:GetFullName() ~= openedIn then
        UEHelpers.GetEngine().GameViewport.ViewportConsole.MJConsoleState = 0
        openedIn = nil
        return
    end
    ExecuteInGameThreadWithDelay(500, function()
        if not pcall(CloseWithLevel) then openedIn = nil end
    end)
end

local function GiveKeyboard()
    if not Controls.console() then return end
    local pc = Controls.player()
    if not pc then return end
    if not openedIn then
        openedIn = pc:GetFullName()
        CloseWithLevel()
    end
    local lib = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
    local cursor = pc.bShowMouseCursor
    lib:SetInputMode_GameOnly(pc, false)
    if cursor then lib:SetInputMode_GameAndUIEx(pc, nil, 0, false, false) end
end

-- The bind and the engine see the same press, in either order, so look a
-- moment later. The console key is OEM_THREE, or OEM_EIGHT on UK keyboards.
if hasControls and RegisterKeyBind and Key then
    for _, key in ipairs({ Key.OEM_THREE, Key.OEM_EIGHT }) do
        pcall(RegisterKeyBind, key, {}, function()
            ExecuteInGameThread(function()
                ExecuteInGameThreadWithDelay(50, function() pcall(GiveKeyboard) end)
            end)
        end)
    end
end

local function RetryLoop()
    FreeTab()
    if not WasConsoleCreated then
        if not TryEnableConsole() then
            ExecuteInGameThreadWithDelay(2000, RetryLoop)
        end
    end
end

-- Start retry loop with 2 second intervals
-- No RegisterHook needed - works without HookManager
ExecuteInGameThreadWithDelay(3000, RetryLoop)
print("[MJOLNIR ConsoleEnabler] Module loaded - waiting for viewport...\n")
