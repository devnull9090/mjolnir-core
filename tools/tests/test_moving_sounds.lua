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

-- Use the same actor to exercise timed sounds. A read can be late on
-- join and must not backfill the skipped part of the cycle.
current.worldName = "World /Map.A"
current.level.environment.sounds = {}
d.eventSound = dofile("mods/MJOLNIRLevelLoader/Scripts/event_sound.lua")
d.Log = function(line) assert(not line:match("one%-shot sound"), line) end
local phase, available, plays, reads = 0.4, false, {}, 0
local lookups = 0
local device = setmetatable({ IsValid = function() return available end }, {
    __index = function(_, key)
        assert(key == "GetPositionFraction")
        lookups = lookups + 1
        return function() return phase end
    end,
})
function actor:GetComponentByClass()
    reads = reads + 1
    return device
end
local function cue(value, name, anchor)
    return { phase = value, machine = anchor, pos = { 9, 8, 7 }, group = { paths = { name } } }
end
spec.cyclic = true
spec.cues = { cue(0, "start"), cue(0.25, "hit", ref), cue(0.25, "extra"), cue(0.9, "end") }
function api:SpawnSoundAtLocation(world, wave, at)
    if wave == "hit" then
        assert(at.X == 596 and at.Y == 102 and at.Z == 29)
    else
        assert(at.X == 9 and at.Y == 8 and at.Z == 7)
    end
    plays[#plays + 1] = wave
    return component(wave)
end
doors = Doors.new(d)
current.doors = doors
local now = 10
local function sample(f, dt)
    phase, now = f, now + (dt or 0.05)
    assert(doors.tick(now) <= 50)
end
sample(0)
available = true
sample(0.4)
sample(0.4)
sample(0.8)
assert(#plays == 0 and reads == 2 and lookups == 1)
sample(0)
sample(0)
assert(table.concat(plays, ",") == "end")
sample(0.1)
sample(0.25)
assert(table.concat(plays, ",") == "end,start")
sample(0.3)
sample(0.3)
assert(table.concat(plays, ",") == "end,start,hit,extra")
assert(#calls == 3 and calls[3] == "hit")
sample(0.84) -- seek
sample(0.12, 3) -- missed a cycle
sample(nil)
sample(0.35)
assert(#plays == 4)
spec.cyclic = false
sample(0.25)
sample(0.1)
sample(0)
sample(0)
assert(table.concat(plays, ",") == "end,start,hit,extra,hit,extra,start")
assert(#calls == 4 and calls[4] == "hit")
current.worldName = "World /Map.B"
sample(0.45)
assert(#plays == 7)

-- Only authored slots receive a position input, including when all
-- materials are cooked into the mesh. A second slot has inverted travel.
local glows, dynamic = {}, 0
spec.parts[1].glow_slots = { { slot = 0, range = { 0, 1 } }, { slot = 2, range = { 1, 0 } } }
function part:GetMaterial(i) return "panel" .. i end
function part:CreateDynamicMaterialInstance(i, source, name)
    assert(name == "None" and source == "panel" .. i)
    dynamic = dynamic + 1
    return {
        IsValid = valid,
        SetScalarParameterValue = function(self, key, value)
            assert(key == "GlowInput")
            glows[#glows + 1] = { slot = i, value = value }
        end,
    }
end
spec.cues = nil
current.worldName = "World /Map.A"
sample(0.25)
sample(0.25)
sample(1)
sample(0)
assert(dynamic == 2 and #glows == 6)
for i, expected in ipairs({ 0.25, 0.75, 1, 0, 0, 1 }) do
    assert(glows[i].slot == (i % 2 == 1 and 0 or 2) and glows[i].value == expected)
end
-- The old component is gone, but the machine and both lights remain.
available = false
local samples = 0
device = { IsValid = valid, GetPositionFraction = function() samples = samples + 1 return 0.75 end }
spec.sounds = { open = {} }
sample(0.2)
assert(samples == 1, "glow and movement sound share a single live position")
assert(#glows == 8 and glows[7].value == 0.75 and glows[8].value == 0.25)
current.worldName = "World /Map.B"
doors.tick(now + 1)
assert(#glows == 8)
