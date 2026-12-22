-- Unreal lookups shared by this mod's modules. Nothing here loops or hooks.
local Engine = {}

function Engine.valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v == true
end
local valid = Engine.valid

--- Two handles of one object never compare equal; their addresses do.
function Engine.addressOf(o)
    local ok, a = pcall(function() return o:GetAddress() end)
    return ok and a or nil
end

--- The string of an FName, FText or FString, held directly or as an array
--- element (which has to be asked for its value first).
function Engine.str(x)
    if type(x) == "string" then return x end
    local ok, s = pcall(function()
        local v = x
        if type(v) == "userdata" or type(v) == "table" then
            local okG, inner = pcall(function() return v:get() end)
            if okG and inner ~= nil then v = inner end
        end
        return type(v) == "string" and v or v:ToString()
    end)
    return ok and type(s) == "string" and s or nil
end

--- A native object by path: class defaults and classes, which stay loaded.
local found = {}
function Engine.object(path)
    local o = found[path]
    if not valid(o) then
        o = StaticFindObject(path)
        found[path] = o
    end
    return valid(o) and o or nil
end

local function system() return Engine.object("/Script/Engine.Default__KismetSystemLibrary") end

--- A soft reference to an asset, which loads nothing.
function Engine.soft(path)
    local lib = system()
    return lib:Conv_SoftObjPathToSoftObjRef(lib:MakeSoftObjectPath(path))
end

--- An asset by object path, loaded if need be. StaticFindObject by path
--- walks the object table (~20 ms); this does not.
function Engine.load(path)
    local ok, o = pcall(function() return system():LoadAsset_Blocking(Engine.soft(path)) end)
    return ok and valid(o) and o or nil
end

function Engine.loadClass(path)
    local ok, c = pcall(function()
        local lib = system()
        return lib:LoadClassAsset_Blocking(lib:Conv_SoftClassPathToSoftClassRef(lib:MakeSoftClassPath(path)))
    end)
    return ok and valid(c) and c or nil
end

local game
function Engine.playerController()
    if not valid(game) then game = FindFirstOf("GameEngine") end
    local ok, pc = pcall(function() return game.GameViewport.GameInstance.LocalPlayers[1].PlayerController end)
    return ok and valid(pc) and pc or nil
end

function Engine.world()
    local ok, w = pcall(function() return Engine.playerController():GetWorld() end)
    return ok and valid(w) and w or nil
end

--- The UI layout in the viewport. A match can have two, and the pause menu is
--- on one of them: the one with a menu up. Walks every object: only on opening.
function Engine.layout()
    local first
    for _, w in ipairs(FindAllOf("WBP_MeteoriteUILayout_C") or {}) do
        local ok, up = pcall(function() return w:IsValid() and w:IsInViewport() end)
        if ok and up then
            local asked, top = pcall(function() return w.ContentStack:GetActiveWidget() end)
            if asked and valid(top) then return w end
            first = first or w
        end
    end
    return first
end

local function layoutLibrary() return Engine.object("/Script/UMG.Default__WidgetLayoutLibrary") end

--- The game picture's width and height in pixels, or nil.
function Engine.viewport()
    local ok, x, y = pcall(function()
        local size = layoutLibrary():GetViewportSize(Engine.world())
        return size.X, size.Y
    end)
    if ok and x and x > 0 and y > 0 then return x, y end
end

--- Where the mouse is, in pixels of the game picture, or nil.
function Engine.mouse()
    local ok, x, y = pcall(function()
        local lib, world = layoutLibrary(), Engine.world()
        local at, scale = lib:GetMousePositionOnViewport(world), lib:GetViewportScale(world)
        return at.X * scale, at.Y * scale
    end)
    if ok and x then return x, y end
end

function Engine.after(ms, fn) ExecuteInGameThreadWithDelay(ms, fn) end

--- Where this file runs from: { mod, mods, root }, root being `ue4ss`.
function Engine.paths(source)
    local file = tostring(source or debug.getinfo(1, "S").source):gsub("^@", ""):gsub("/", "\\")
    local mod = file:match("^(.*)\\[Ss]cripts\\[^\\]+$")
    local mods = mod and mod:match("^(.*)\\[^\\]+$")
    local root = mods and mods:match("^(.*)\\[^\\]+$")
    if not root then return nil end
    return { mod = mod, mods = mods, root = root }
end

return Engine
