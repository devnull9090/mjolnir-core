-- Check the custom Unreal keys independently with cubic Hermite basis
-- functions. The stub never computes an inverse-distance gain itself.
local Distance = dofile("mods/MJOLNIRLevelLoader/Scripts/sound_distance.lua")
local Details = dofile("mods/MJOLNIRLevelLoader/Scripts/details.lua")
local event = dofile("mods/MJOLNIRLevelLoader/Scripts/event_sound.lua")
local world, api, curves, errors = {}, {}, {}, {}
local class = { GetFullName = function() return "Class /Script/Engine.CurveFloat" end }
local function find(path)
    if path == "/Script/Engine.CurveFloat" then return class end
    return api
end
local function log(text) errors[#errors + 1] = text end
local function valid() return true end
local function evaluate(self, x)
    local keys = self.FloatCurve.Keys
    if x <= keys[1].Time then return keys[1].Value end
    for i = 2, #keys do
        local a, b = keys[i - 1], keys[i]
        if x <= b.Time then
            assert(a.InterpMode == 2 and a.TangentMode == 1 and a.TangentWeightMode == 0)
            local dt = b.Time - a.Time
            local t = (x - a.Time) / dt
            return (1 - t)^2 * ((1 + 2*t) * a.Value + t * dt * a.LeaveTangent)
                + t^2 * ((3 - 2*t) * b.Value + (t - 1) * dt * b.ArriveTangent)
        end
    end
    return keys[#keys].Value
end
local function settings() return { DistanceAlgorithm = 0, CustomAttenuationCurve = {} } end
FName = function(s) return s end
StaticConstructObject = function(c, w)
    assert(w == world)
    if c == api then return { Attenuation = settings() } end
    assert(c == class)
    local curve = { FloatCurve = {}, GetFloatValue = evaluate, IsValid = valid, GetAddress = function(self) return self end }
    curves[#curves + 1] = curve
    return curve
end

local bind, batch = Distance.new(find, log), {}
for _, ratio in ipairs({ 0.105, 1, 2, 4.5, 14, 48.968 }) do
    local a = settings()
    assert(bind(world, a, 100, 100 * ratio, batch))
    local curve = a.CustomAttenuationCurve.ExternalCurve
    assert(a.DistanceAlgorithm == 5 and curve:GetFloatValue(0) == 1 and curve:GetFloatValue(1) == 0)
    local last = 1
    for i = 1, 10000 do
        local x = i / 10000
        local expected, got = (1 - x) / (1 + ratio * x), curve:GetFloatValue(x)
        assert(got >= 0 and got <= last and math.abs(expected - got) < 0.00001)
        if expected >= 0.0001 then assert(math.abs(20 * math.log(got / expected, 10)) < 0.001) end
        last = got
    end
end
assert(bind(world, settings(), 300, 600, batch) and #curves == 6, "same shape in batch")
assert(not bind(world, settings(), 0, 500) and not bind(world, settings(), 20, -1))
assert(not bind(world, settings(), 100, math.huge) and not bind(world, settings(), nil, nil))
assert(#errors == 0)

local sent, reads = {}, 0
function api:GetNumLocalPlayerControllers(w) assert(w == world) return 2 end
function api:GetPlayerCameraManager(w, i)
    assert(w == world and i == 1)
    reads = reads + 1
    return { IsValid = valid, GetCameraLocation = function() return { X = 500, Y = 0, Z = 0 } end }
end
function api:SpawnSoundAtLocation(_, wave, at, _, volume, pitch, _, att)
    sent[#sent + 1] = { wave = wave, at = at, volume = volume, pitch = pitch, a = att.Attenuation }
end
local function positioned(wave, inner, outer)
    return { waves = { wave }, period = { 10, 10 }, listener = { immediate = true, distance = { 200, 200 },
        inner = inner, outer = outer, yaw = { 0, 0 }, elevation = { 0, 0 } } }
end
local list = { positioned("bird", 100, 300), positioned("reverse", 300, 100),
    { waves = { "marker" }, period = { 1, 1 }, pos = { 500, 0, 0 }, inner = 100, falloff = 200 },
    { waves = { "outside" }, period = { 1, 1 }, pos = { 801, 0, 0 }, inner = 100, falloff = 200 } }
local current = { soundDistance = bind, level = { game = "halo2", environment = { sounds = { details = list } } } }
local d = { Current = current, Log = function() end, findObject = find, resolveMesh = function(w) return w end,
    getWorld = function() return world end, getCamera = function() return { X = 0, Y = 0, Z = 0 } end }
local player = Details.new(d)
player.tick(0)
assert(reads == 0 and #sent == 2)
assert(sent[1].wave == "bird" and sent[1].at.X == 200 and sent[1].volume == 1, "no second inverse gain")
assert(math.abs(sent[1].a.CustomAttenuationCurve.ExternalCurve:GetFloatValue(0.5) - 0.25) < 0.00001)
assert(sent[2].wave == "reverse" and not sent[2].a.bAttenuate and sent[2].volume == 0.5)
player.tick(1)
assert(reads == 1 and #sent == 3 and sent[3].wave == "marker" and sent[3].a.DistanceAlgorithm == 5)
assert(#curves == 8, "one-shots cannot retain a curve from a previous play")
local group = { paths = { "switch" }, playback = { { gain = 0.3, pitch = 1.2, inner = 100, falloff = 200 } } }
assert(event(d, "ambient", group, sent[1].at))
assert(sent[4].a.DistanceAlgorithm == 5 and sent[4].volume == 0.3 and sent[4].pitch == 1.2 and #curves == 9)
assert(#errors == 0)

-- A broken reflection binding must leave the linear fallback and the
-- launch gain intact. Stop trying for this level and warn only once.
local failed = Distance.new(find, log)
local a = settings()
a.CustomAttenuationCurve = setmetatable({}, { __newindex = function() end })
assert(not failed(world, a, 100, 200) and a.DistanceAlgorithm == 0)
current.soundDistance = failed
Details.new(d).tick(0)
assert(sent[5].volume == 0.5 and sent[5].a.DistanceAlgorithm == 0)
assert(#errors == 1 and #curves == 10)
local badClass = Distance.new(function() return { GetFullName = function() return "wrong" end } end, log)
assert(not badClass(world, settings(), 100, 200) and #curves == 10)
local badKeys = Distance.new(find, log)
evaluate = function() return 1 end
local linear = settings()
assert(not badKeys(world, linear, 100, 200) and linear.DistanceAlgorithm == 0)
assert(#errors == 3 and #curves == 11)
print("OK Halo 2 native sound distance")
