-- Opening the console must hand it the keyboard, on the game thread, and
-- leave a menu its cursor. Runs the mod against a made-up engine.
local binds, later, calls = {}, {}, {}
local gameThread = false
local function yes() return true end
local console = { IsValid = yes, MJConsoleState = 0 }
local level = "Guardian"
local pc = { IsValid = yes, bShowMouseCursor = false, GetFullName = function() return level end }
local engine = { IsValid = yes, GameViewport = { ViewportConsole = console, IsValid = yes,
    GameInstance = { LocalPlayers = { { PlayerController = pc } } } } }
local lib = {}
function lib:SetInputMode_GameOnly(who, flush)
    assert(gameThread and who == pc and flush == false)
    calls[#calls + 1] = "game"
end
function lib:SetInputMode_GameAndUIEx(who, widget, lock, hide)
    assert(gameThread and who == pc and widget == nil and lock == 0 and hide == false)
    calls[#calls + 1] = "cursor"
end
package.preload.UEHelpers = function() return { GetEngine = function() return engine end } end
Key = { OEM_THREE = 192, OEM_EIGHT = 223 }
PropertyTypes = { IntProperty = "int" }
local declared
RegisterCustomProperty = function(p) declared = p end
RegisterKeyBind = function(key, _, fn) binds[key] = fn end
ExecuteInGameThread = function(fn) gameThread = true fn() gameThread = false end
ExecuteInGameThreadWithDelay = function(ms, fn) later[#later + 1] = { ms, fn } end
FindFirstOf = function() return engine end
StaticFindObject = function(path) if path:find("WidgetBlueprintLibrary") then return lib end end
FName = function(name) return { GetComparisonIndex = function() return ({ Typing = 11, Open = 12 })[name] end } end
print = function() end

dofile("mods/MJOLNIRConsoleEnabler/Scripts/main.lua")
assert(declared.Name == "MJConsoleState" and declared.BelongsToClass == "/Script/Engine.Console")
assert(binds[192] and binds[223], "both places the key can be")
later = {}
local function press(key, state, cursor)
    calls, console.MJConsoleState, pc.bShowMouseCursor = {}, state, cursor
    binds[key]()
    assert(#calls == 0 and #later == 1 and later[1][1] > 0, "look once the engine has seen the press too")
    gameThread = true
    table.remove(later)[2]()
    gameThread = false
    return table.concat(calls, " ")
end
local function wait()
    assert(#later == 1 and later[1][1] >= 500, "one slow look while the console is open")
    table.remove(later)[2]()
end
local function close()
    console.MJConsoleState = 0
    wait()
    assert(#later == 0, "nothing runs while the console is closed")
end
assert(press(192, 11, false) == "game")
wait()
assert(console.MJConsoleState == 11, "it stays open in its own level")
close()
assert(press(223, 12, false) == "game")
close()
assert(press(192, 11, true) == "game cursor", "a menu keeps its cursor")
close()
assert(press(192, 0, false) == "" and #later == 0, "closing changes nothing")

press(192, 12, false)
local player = engine.GameViewport.GameInstance.LocalPlayers[1]
player.PlayerController = nil
wait()
assert(console.MJConsoleState == 12, "between levels there is no player to compare")
player.PlayerController, level = pc, "Frontend"
wait()
assert(console.MJConsoleState == 0 and #later == 0, "the next level starts with it closed")
io.write("console enabler: keyboard, cursor, thread, closing, level change passed\n")
