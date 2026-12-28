-- Exercise the loader's native fades with two sets that share one wave,
-- including a room with no loop and a map in the older level format.
local file = assert(io.open("mods/MJOLNIRLevelLoader/Scripts/main.lua"))
local source = file:read("*a")
file:close()
local rooms = dofile("mods/MJOLNIRLevelLoader/Scripts/sound_rooms.lua")
local cam = { X = 101, Y = 1, Z = 1 }
local current = { liveWorld = function() return true end,
                  level = { canvas = { origin = { 100, 0, 0 } }, environment = {} },
                  actors = {}, volumed = {}, movingSounds = {} }
local sounds = {
    zones = {
        { min = { 0, 0, 0 }, max = { 10, 5, 5 }, set = 0, fade = 2, levels = { 1, 1 } },
        { min = { 10, 0, 0 }, max = { 20, 5, 5 }, set = 0, fade = 0.5, levels = { 0.4, 0 } },
        { min = { 20, 0, 0 }, max = { 30, 5, 5 }, set = 1, fade = 2, levels = { 0.75 } },
        { min = { 30, 0, 0 }, max = { 40, 5, 5 }, set = -1, fade = 1, levels = {} },
    },
    background = {
        { wave = "wind", set = 0, source = "windy", gain = 0.5, track = 1, voice = 1, peak = 1 },
        { wave = "rain", set = 0, source = "windy", gain = 0.25, track = 2 },
        { wave = "wind", set = 1, source = "shelter", gain = 1, track = 1, voice = 1, peak = 1 },
    },
}
current.level.environment.sounds = sounds
current.mix = { factor = function(key) return key == "shelter" and 0.5 or 1 end }
local spawned, slider = {}, 1
local gs = {}
function gs:CreateSound2D(_, wave, volume)
    assert(not spawned[wave.id], "duplicate wave " .. wave.id)
    local comp = { calls = 0, volume = volume, target = 0, starts = 0, playing = false }
    function comp:IsValid() return true end
    function comp:IsPlaying() return self.playing end
    function comp:FadeIn(t, target)
        assert(not self.playing and target > 0)
        self.playing, self.starts = true, self.starts + 1
        self.fade, self.target = t, target
    end
    function comp:AdjustVolume(t, target)
        assert(self.playing, "AdjustVolume cannot restart a stopped loop")
        self.playing = target > 0
        self.calls, self.fade, self.target = self.calls + 1, t, target
    end
    function comp:SetVolumeMultiplier(level) self.volume = level end
    spawned[wave.id] = comp
    return comp
end
local env = setmetatable({
    SoundRooms = rooms,
    Current = current, Log = function() end,
    getPlayerController = function()
        return { PlayerCameraManager = { GetCameraLocation = function() return cam end } }
    end,
    gameVolume = function() return slider end,
    resolveMesh = function(id) return { id = id } end,
    findObject = function() return gs end,
}, { __index = _G })
local function loaderFunction(name)
    local fn = assert(source:match("local function " .. name .. "(%([^\n]*%)[\r]?\n.-\nend)"))
    return assert(load("return function" .. fn, name, "t", env))()
end
local spawn, update = loaderFunction("spawnSounds"), loaderFunction("syncVolumes")
spawn({})
local wind, rain = spawned.wind, spawned.rain
assert(#current.volumed == 2 and wind.target == 0 and rain.target == 0)
update()
assert(wind.target == 0.5 and rain.target == 1 and wind.fade == 2)
cam.X = 115
update()
assert(current.soundSet == 0 and wind.target == 0.2 and rain.target == 0 and wind.fade == 0.5)
local calls = wind.calls
slider = 0.8
update()
assert(wind.volume == 0.8 and wind.calls == calls)
cam.X = 125
update()
assert(wind.volume == 0.4 and wind.target == 0.75 and rain.target == 0)
cam.X = 135
update()
assert(current.soundSet == -1 and wind.target == 0 and rain.target == 0)
cam.X = 105
update()
assert(wind.volume == 0.8 and wind.target == 0.5 and rain.target == 1)
assert(wind.starts == 2 and rain.starts == 2)
-- A fast reversal can leave the previous native fade completing a tick later.
wind.playing = false
update()
assert(wind.starts == 3 and rain.starts == 2)
slider = 0
update()
assert(wind.volume == 0 and rain.volume == 0)
slider = 1
update()
assert(wind.volume == 1 and rain.volume == 0.25 and wind.starts == 3)

-- The BSP can disagree with every box at a portal. Include both the
-- world's origin and the staged map translation. A point on the plane
-- takes the front child, and Unreal's +Y is Halo's -Y.
local function hex(bytes)
    return (bytes:gsub(".", function(c) return string.format("%02x", c:byte()) end))
end
local function node(i, back, front)
    return hex(string.pack("<I2i2i2", i, back, front))
end
local function plane(a, b, c, d)
    return hex(string.pack("<ffff", a, b, c, d))
end
local origin = { 5, 1, 1 }
local planes = plane(0, 1, 0, 0) .. plane(1, 0, 0, 0)
sounds.room_bsp = { origin = origin, planes = planes, nodes = node(0, -3, 2) .. node(1, -4, -2) }
current.volumed, spawned = {}, {}
spawn({})
assert(current.roomBsp and current.roomBsp.nodes)
update()
assert(current.soundSet == 0 and spawned.wind.target == 0.2 and spawned.rain.target == 0)
cam.Y = 2
update()
assert(current.soundSet == 1 and spawned.wind.target == 0.75)
cam.X, cam.Y = 104, 1
update()
assert(current.soundSet == -1 and not spawned.wind.playing)

-- A fractional plane offset remains in world units. A solid, invalid
-- edge or cycle must always return to the tightest/nearest box.
local function query(nodes, p)
    local tree = rooms.decode({ origin = origin, nodes = nodes, planes = p or planes })
    return rooms.at(sounds.zones, tree, 5, 1, 1)
end
local first = sounds.zones[1]
assert(query(node(0, -2, -3), plane(0, 1, 0, 0.25)) == sounds.zones[2])
for _, target in ipairs({ 0, -5, 1, 2 }) do
    assert(query(node(0, -2, target)) == first)
end
assert(query(node(2, -2, -3)) == first)
assert(query(node(0, -2, -3), plane(0, 1, 0, 0 / 0)) == first)
assert(query("0000") == first and query("zzzzzzzzzzzz") == first)
assert(query(node(0, -2, -3), "00") == first)
local nested = { { min = { 0, 0, 0 }, max = { 50, 50, 50 } }, first }
assert(rooms.at(nested, nil, 2, 3, 4) == first and rooms.at(nested, nil, 70, 2, 2) == nested[1])

sounds.room_bsp, cam.X = nil, 105
current.volumed, spawned = {}, {}
sounds.zones = { { min = { 0, 0, 0 }, max = { 10, 5, 5 }, set = 0 } }
sounds.background = { { wave = "old", set = 0 }, { wave = "elsewhere", set = 1 } }
spawn({})
assert(not current.roomBsp)
update()
assert(spawned.old.target == 1 and spawned.old.fade == 1 and spawned.elsewhere.target == 0)
cam.X = 115
sounds.zones[2] = { min = { 10, 0, 0 }, max = { 20, 5, 5 }, set = 1 }
update()
assert(not spawned.old.playing and spawned.elsewhere.playing)
cam.X = 105
update()
assert(spawned.old.starts == 2 and not spawned.elsewhere.playing)
current.volumed, spawned = {}, {}
function gs:SpawnSound2D(...)
    local comp = self:CreateSound2D(...)
    comp.playing = true
    return comp
end
sounds.zones = {}
spawn({})
update()
assert(spawned.old.playing and spawned.elsewhere.playing)
-- A detail can be the only sound in its set. Its first play still needs
-- the room selection even when no continuous voice was created.
current.volumed, current.details, current.soundSet = {}, { zoned = true }, nil
sounds.zones = { { min = { 0, 0, 0 }, max = { 10, 5, 5 }, set = 0 } }
update()
assert(current.soundSet == 0)

-- Only Halo 2 creates a distance binder. One batch covers this load's
-- emitters, and a subsequent map cannot inherit that batch or binder.
local batch, bound = nil, 0
env.MOD_DIR = "loader"
env.dofile = function(path)
    assert(path == "loader\\Scripts\\sound_distance.lua")
    return { new = function()
        return function(_, a, inner, falloff, curves, cone)
            assert(a.DistanceAlgorithm == 0 and inner == 100 and falloff == 200)
            assert(curves and (not batch or batch == curves))
            batch, bound = curves, bound + 1
            a.DistanceAlgorithm = 5
            return true, { Yaw = cone.yaw, Pitch = 0, Roll = 0 }
        end
    end }
end
env.FName = function(name) return name end
env.StaticConstructObject = function() return { Attenuation = {} } end
local algorithms = {}
function gs:SpawnSoundAtLocation(_, _, _, rotation, _, _, _, att)
    assert(rotation.Yaw == (current.level.game == "halo2" and 125 or 0))
    algorithms[#algorithms + 1] = att.Attenuation.DistanceAlgorithm
    return { IsValid = function() return true end }
end
local entry = { pos = { 0, 0, 0 }, wave = "hum", inner = 100, falloff = 200, cone = { yaw = 125 } }
sounds.background, sounds.emitters = {}, { entry, entry }
current.level.game = "halo2"
spawn({})
current.level.game = "halo3"
spawn({})
assert(bound == 2 and not current.soundDistance)
assert(table.concat(algorithms) == "5500")
print("OK Halo 2 sound zones")
