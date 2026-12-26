-- Check the actual arguments passed to Unreal for both loaders and older packs.
local play = dofile("mods/MJOLNIRLevelLoader/Scripts/event_sound.lua")
local Doors = dofile("mods/MJOLNIRLevelLoader/Scripts/doors.lua")
local sent, ids = {}, {}
local world, source = {}, { X = 0, Y = 1, Z = 4 }
local volume, available = 0.5, true
local statics = {}
function statics:SpawnSoundAtLocation(w, wave, at, rotation, gain, pitch, start, att, concurrency, destroy)
    assert(w == world and destroy and start == 0 and concurrency == nil)
    sent[#sent + 1] = { path = wave, loc = at, gain = gain, pitch = pitch, att = att and att.Attenuation }
end
FName = function(v) return v end
StaticConstructObject = function(class, w, name)
    assert(class == "att" and w == world and not ids[name])
    ids[name] = true
    return { Attenuation = {} }
end
local d = {
    Log = function(v) assert(not v:find("one%-shot sound"), v) end,
    findObject = function(path)
        if path:find("SoundAttenuation") then return available and "att" end
        if path:find("GameplayStatics") then return statics end
        return path
    end,
    eventSound = play, getWorld = function() return world end, resolveMesh = function(v) return v end,
    gameVolume = function(k) assert(k == "ambient" or k == "gameplay") return volume end,
    Current = { mix = { factor = function(key) assert(key == "switch") return 0.25 end } },
}
local function path(name)
    return { paths = { name }, source = "switch", gain = 0.4, playback = {
        { inner = 3048, falloff = 12192, pitch = 1.25, gain = 0.8 },
    } }
end
local p = path("a")
p.paths[2] = "b"
p.playback[2] = { inner = 2438.4, falloff = 34137.6, pitch = 0.8, gain = 0.25 }
local random = math.random
math.random = function(n) return n end
assert(play(d, "gameplay", p, source))
local s = sent[1]
assert(s.path == "b" and s.gain == 0.125 and s.pitch == 0.8 and s.loc == source)
assert(s.att.AttenuationShapeExtents.X == 2438.4 and s.att.FalloffDistance == 34137.6)
assert(s.att.bAttenuate and s.att.bSpatialize and s.att.DistanceAlgorithm == 0)
p.playback[2] = nil
assert(play(d, "ambient", p, source))
s = sent[2]
assert(s.path == "b" and s.gain == 0.1 and s.pitch == 1.25)
assert(s.att.AttenuationShapeExtents.X == 3048 and s.att.FalloffDistance == 12192)
available = false
assert(not play(d, "ambient", p, source), "never broadcast if local attenuation failed")
available = true
volume = 0
assert(not play(d, "gameplay", p, source))
volume = 0.5
p.playback = nil
p.gain = 0.5
assert(play(d, "ambient", p, source))
assert(sent[3].gain == 0.1875 and not sent[3].att)
assert(play(d, "gameplay", p, source))
assert(sent[4].gain == 0.75 and sent[4].att.AttenuationShapeExtents.X == 600 and sent[4].att.FalloffDistance == 6000)
math.random = random

-- Opening and closing only play once at each new transition or endpoint.
local function yes() return true end
local pos = 0
local comp = { IsValid = yes, GetPositionFraction = function() return pos end }
local a = {
    IsValid = yes, GetFullName = function() return "Machine /Map.Test:PersistentLevel.Switch" end,
    GetClass = function() return { GetFName = function() return { ToString = function() return "Door" end } end } end,
    GetComponentByClass = function() return comp end, K2_GetComponentsByClass = function() return {} end,
}
local spec = { machines = { { class = "Door" } }, parts = {}, at_cm = { 1, 2, 3 },
    sounds = { open = path("open"), opened = path("opened"), close = path("close"), closed = path("closed") } }
d.getBlamObjects = function() return { a } end
d.Current.worldName, d.Current.level = "World /Map.Test", { doors = { spec } }
local doors = Doors.new(d)
for i, step in ipairs({ 0, 0.1, 0.8, 1, 1, 0.9, 0.5, 0.01, 0, 0 }) do
    pos = step
    doors.tick(i)
end
assert(#sent == 8)
for i, event in ipairs({ "open", "opened", "close", "closed" }) do
    local msg = sent[4 + i]
    assert(msg.path == event and msg.loc.X == 1 and msg.loc.Y == 2 and msg.loc.Z == 3)
end
