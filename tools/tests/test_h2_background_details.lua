-- The first play belongs to the active set. Distances are from the
-- camera in world space, independent of the canvas origin.
local Details = dofile("mods/MJOLNIRLevelLoader/Scripts/details.lua")
local details = {
    { waves = { "wind" }, gain = 2, period = { 10, 10 }, set = 0,
      listener = { immediate = true, pitch_cents = { -500, -1200 }, gain_range_db = -6,
                   yaw = { 0, -math.pi }, elevation = { 0, math.pi / 3 }, distance = { 200, 400 },
                   inner = 500, outer = 600 } },
    { waves = { "delayed" }, period = { 2, 2 }, set = 0, listener = { immediate = false } },
    { waves = { "stereo" }, period = { 10, 10 }, set = 1,
      listener = { immediate = true, stereo = true, pitch_cents = { 300, 300 },
                   yaw = { 0, 0 }, elevation = { 0, 0 }, distance = { 350, 650 },
                   inner = 400, outer = 500 } },
}
local current = { worldName = "first", level = { canvas = { origin = { 500, 500, 500 } },
                  environment = { sounds = { details = details } } } }
local mix, slider = 0.25, 0.5
current.mix = { factor = function(key) return key == "wind" and mix or 1 end }
local cam, reads, resolves, calls = nil, 0, 0, {}
local api = {}
function api:SpawnSoundAtLocation(_, wave, at, _, volume, pitch, _, att)
    calls[#calls + 1] = { wave = wave, at = at, volume = volume, pitch = pitch, att = att.Attenuation }
end
function api:SpawnSound2D(_, wave, volume, pitch)
    calls[#calls + 1] = { wave = wave, volume = volume, pitch = pitch }
end
FName = function(name) return name end
StaticConstructObject = function() return { Attenuation = {} } end
local player = Details.new({
    Current = current, getWorld = function() return current.worldName end,
    getCamera = function() reads = reads + 1 return cam end,
    gameVolume = function(category) assert(category == "ambient") return slider end,
    resolveMesh = function(id) resolves = resolves + 1 return id end,
    Log = function() end, findObject = function() return api end,
})
local function close(actual, expected)
    assert(math.abs(actual - expected) < 1e-6, actual .. " vs " .. expected)
end
local random, fraction = math.random, 0.5
math.random = function(n) return n and 1 or fraction end
assert(player.tick(0) == 500 and #calls == 0)
current.soundSet = 0
player.tick(0.5)
assert(#calls == 0, "wait for a camera")
cam = { X = 10, Y = 100, Z = 300 }
player.tick(1)
assert(#calls == 1 and calls[1].wave == "wind")
local first = calls[1]
close(first.at.X, 10)
close(first.at.Y, 100 - math.sqrt(3) * 150)
close(first.at.Z, 450)
close(first.pitch, 2 ^ (-850 / 1200))
close(first.volume, 2 * slider * mix * 10 ^ (-3 / 20))
assert(first.att.bSpatialize and first.att.bAttenuate)
assert(first.att.AttenuationShapeExtents.X == 500 and first.att.FalloffDistance == 100)
local initial = reads
player.tick(1.5)
player.tick(2)
assert(#calls == 1 and reads == initial, "no camera reads before the next play")
player.tick(3)
assert(#calls == 2 and calls[2].wave == "delayed" and not calls[2].at and calls[2].pitch == 1)
current.soundSet = 1
player.tick(3.5)
assert(#calls == 2 and resolves == 2, "an offset at the outer edge is silent")
current.soundSet = -1
player.tick(4)
fraction = 0.25
current.soundSet = 1
player.tick(4.5)
local stereo = calls[3]
assert(stereo.wave == "stereo" and not stereo.att.bSpatialize and stereo.att.bAttenuate)
close(stereo.at.X, cam.X + 425)
close(stereo.volume, slider * 400 / 425)
close(stereo.pitch, 2 ^ (300 / 1200))
current.soundSet = 0
cam.X, mix = 30, 0
player.tick(5)
assert(#calls == 3 and resolves == 3, "the mixer muted wind")
mix, slider = 1, 0
player.tick(7)
assert(#calls == 3, "the ambient slider muted the delayed sound")
slider = 1
current.soundSet = -1
player.tick(7.5)
current.soundSet = 0
player.tick(8)
assert(#calls == 4 and calls[4].wave == "wind")
close(calls[4].pitch, 2 ^ (-675 / 1200))
close(calls[4].volume, 2 * 10 ^ (-1.5 / 20))
close(calls[4].at.X, 30 + 250 * math.cos(math.pi / 12) * math.cos(-math.pi / 4))
close(first.at.X, 10)
-- Replacing the level in the same world must discard the previous deadlines.
local old = { waves = { "legacy" }, period = { 6, 6 }, set = 0 }
current.level = { environment = { sounds = { details = { old } } } }
assert(player.tick(9) == 6000 and #calls == 4)
player.tick(15)
assert(#calls == 5 and calls[5].wave == "legacy" and not calls[5].at and calls[5].pitch == 1)
math.random = random
print("OK Halo 2 background details")
