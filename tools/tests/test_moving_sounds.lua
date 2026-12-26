-- A looping emitter and intermittent details should stay on the part's
-- socket. Include a late-streamed part and a world change.
local Doors = dofile("mods/MJOLNIRLevelLoader/Scripts/doors.lua")
local Details = dofile("mods/MJOLNIRLevelLoader/Scripts/details.lua")
local function valid() return true end
local function named(name)
    return { IsValid = valid, GetFName = function() return { ToString = function() return name end } end }
end
local update = 0
local parent = {
    IsValid = valid,
    GetSocketTransform = function(self, socket, space)
        assert(socket == "Spinner" and space == 0)
        return { X = update, Y = 100, Z = 30 }
    end,
}
local part = {
    IsValid = valid, IsVisible = valid, SetVisibility = function() end,
    GetAttachParent = function() return parent end,
    GetAttachSocketName = function() return "Spinner" end,
}
local actor = {
    IsValid = valid, GetClass = function() return named("Fan") end,
    GetFullName = function() return "Machine /Map.A:PersistentLevel.Fan" end,
    K2_GetComponentsByClass = function() return { { get = function() return part end } } end,
}
local calls, hit = {}, {}
local function component(tag)
    local attached = false
    return {
        IsValid = valid,
        K2_AttachToComponent = function(self, p, socket, loc, rot, scale, weld)
            assert(not attached and p == parent and socket == "Spinner")
            assert(loc == 1 and rot == 1 and scale == 1 and not weld)
            attached = true
            return true
        end,
        K2_SetRelativeLocation = function(self, v, sweep, result, teleport)
            assert(attached and v.X == 2 and v.Y == 4 and v.Z == -1 and not sweep and result == hit and not teleport)
            calls[#calls + 1] = tag
        end,
    }
end
local ref = { class = "Fan", offset = { 2, 4, -1 } }
local spec = { machines = { { class = "Fan" } }, parts = { { mesh = "/Game/Blade.Blade", materials = {} } } }
local sounds = {
    emitters = { { machine = ref }, { machine = { class = "Other" } } },
    details = { { machine = ref, pos = { 0, 0, 0 }, period = { 1, 1 }, inner = 10, falloff = 10, waves = { "a" } } },
}
local current = { worldName = "World /Map.A",
    level = { doors = { spec }, environment = { sounds = sounds } },
    actors = { __snd1 = component("loop"), __snd2 = component("other") },
    emptyHit = function() return hit end,
}
local api = {}
function api:TransformLocation(xf, p)
    -- The socket is turned a quarter turn.
    return { X = xf.X - p.Y, Y = xf.Y + p.X, Z = xf.Z + p.Z }
end
function api:SpawnSoundAtLocation(world, wave, at)
    assert(at.X == 596 and at.Y == 102 and at.Z == 29 and wave == "a")
    return component("detail")
end
FName = function(s) return s end
StaticConstructObject = function() return { Attenuation = {} } end
local d = {
    Current = current, getWorld = function() return current.worldName end,
    getCamera = function() return { X = 600, Y = 100, Z = 29 } end,
    getBlamObjects = function() return { actor } end, resolveMesh = function(path) return path end,
    Log = function() end, findObject = function() return api end, applyMaterials = function() end,
}
local doors, details = Doors.new(d), Details.new(d)
current.doors = doors
doors.tick(1)
details.tick(1)
details.tick(2)
assert(#calls == 0, "wait for a real socket")
part.StaticMesh = named("Blade")
doors.tick(3)
doors.tick(4)
details.tick(4)
assert(#calls == 1 and calls[1] == "loop", "a distant detail stays quiet")
update = 600
details.tick(5)
assert(#calls == 2 and calls[2] == "detail", "a nearby moving detail follows its socket")
current.worldName = "World /Map.B"
assert(doors.soundPosition(ref) == nil, "no previous world actor reads")
assert(not doors.attachSound(ref, component("stale")))
details.tick(6)
details.tick(7)
assert(#calls == 2)
