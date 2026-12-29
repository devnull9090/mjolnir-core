-- lua5.4 tools/tests/test_hud_assets.lua
local path = "/Game/UI/Hud/Medals/Textures/T_New"
local full = path .. ".T_New"
local k, texture = {}, nil
local resolutions, searches, loads, streamed = 0, 0, 0, 0
local function object()
    return { valid = true, IsValid = function(self) return self.valid end }
end
function k:IsValid() return true end
function k:MakeSoftObjectPath(p) assert(p == full) return p end
function k:Conv_SoftObjPathToSoftObjRef(p) return p end
function k:Conv_SoftObjectReferenceToObject(p)
    assert(p == full)
    resolutions = resolutions + 1
    return texture
end
function k:LoadAsset_Blocking(p)
    assert(p == full)
    loads = loads + 1
    texture = object()
    return texture
end
local function icons()
    local env = setmetatable({ StaticFindObject = function(p)
        if p == "/Script/Engine.Default__KismetSystemLibrary" then return k end
        searches = searches + 1
        assert(p == full)
        return texture
    end }, { __index = _G })
    return assert(loadfile("mods/MJOLNIRHud/Scripts/hudicons.lua", "t", env))()
end
local hud = icons()
assert(not hud.load(path, true))
assert(resolutions == 1 and searches == 0 and loads == 0, "a cold medal never walks the object array")
assert(hud.stream({ SetBrushFromSoftTexture = function(_, ref, resize)
    assert(ref == full and resize == false)
    streamed = streamed + 1
end }, path))
assert(streamed == 1 and loads == 0)
texture = object()
assert(hud.load(path, true) == texture and hud.load(full, true) == texture and resolutions == 2,
    "retry after streaming, then reuse the resident texture")
texture.valid = false
local replaced = hud.load(path)
assert(replaced.valid and replaced == texture and loads == 1 and searches == 0,
    "a normal asset can reload after collection")
do
    local name = "/Script/UMG.CanvasPanel"
    local oldPath, oldObject = k.MakeSoftObjectPath, k.Conv_SoftObjectReferenceToObject
    local calls, cls = 0, object()
    k.MakeSoftObjectPath = function(_, p) return p end
    k.Conv_SoftObjectReferenceToObject = function(_, p)
        assert(p == name)
        calls = calls + 1
        return cls
    end
    assert(hud.resident(name) == cls and hud.resident(name) == cls and calls == 1)
    cls.valid = false
    cls = object()
    assert(hud.resident(name) == cls and calls == 2, "refresh an invalid class")
    k.MakeSoftObjectPath, k.Conv_SoftObjectReferenceToObject = oldPath, oldObject
end
k.Conv_SoftObjectReferenceToObject = nil
assert(icons().load(path, true) == replaced and searches == 1 and loads == 1,
    "an older engine binding can use the original lookup")
print("HUD assets: resident hits, cold misses, asynchronous retry, invalidation and older engine fallback")
