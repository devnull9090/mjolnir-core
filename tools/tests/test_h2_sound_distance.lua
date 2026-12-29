-- Check the custom Unreal keys independently with cubic Hermite basis
-- functions. The stub never computes an inverse-distance gain itself.
local Distance = dofile("mods/MJOLNIRLevelLoader/Scripts/sound_distance.lua")
local Details = dofile("mods/MJOLNIRLevelLoader/Scripts/details.lua")
local event = dofile("mods/MJOLNIRLevelLoader/Scripts/event_sound.lua")
local world, api, errors = {}, {}, {}
local function find(path)
    assert(path ~= "/Script/Engine.CurveFloat", "no external curve may outlive its world")
    return api
end
local function log(text) errors[#errors + 1] = text end
local function valid() return true end
local function evaluate(keys, x)
    if x <= keys[1].Time then return keys[1].Value end
    for i = 2, #keys do
        local a, b = keys[i - 1], keys[i]
        if x <= b.Time then
            local dt = b.Time - a.Time
            local t = (x - a.Time) / dt
            if a.InterpMode == 0 then return a.Value + (b.Value - a.Value) * t end
            if a.InterpMode == 1 then return x < b.Time and a.Value or b.Value end
            assert(a.InterpMode == 2 and a.TangentMode == 1 and a.TangentWeightMode == 0)
            return (1 - t)^2 * ((1 + 2*t) * a.Value + t * dt * a.LeaveTangent)
                + t^2 * ((3 - 2*t) * b.Value + (t - 1) * dt * b.ArriveTangent)
        end
    end
    return keys[#keys].Value
end
-- Reflection copies the keys into each attenuation struct. Model Unreal's
-- float fields and make accidental writes to an external curve fail.
local function settings(corrupt)
    local keys
    local data = setmetatable({}, {
        __index = function(_, k) if k == "Keys" then return keys end end,
        __newindex = function(_, k, shape)
            assert(k == "Keys")
            keys = {}
            for i, source in ipairs(shape) do
                local key = {}
                for name, value in pairs(source) do
                    key[name] = string.unpack("<f", string.pack("<f", value))
                end
                keys[i] = key
            end
            if corrupt then corrupt(keys) end
        end,
    })
    local curve = setmetatable({ EditorCurveData = data }, {
        __newindex = function() error("external curve reference") end,
    })
    return { DistanceAlgorithm = 0, AttenuationShapeExtents = { X = 100 }, CustomAttenuationCurve = curve }
end
local function inline(a)
    assert(a.CustomAttenuationCurve.ExternalCurve == nil)
    return assert(a.CustomAttenuationCurve.EditorCurveData.Keys)
end
FName = function(s) return s end
StaticConstructObject = function(c, w)
    assert(w == world and c == api, "only a sound attenuation object is needed")
    return { Attenuation = settings() }
end

local bind = Distance.new(log)
for _, ratio in ipairs({ 0.105, 1, 2, 4.5, 14, 48.968 }) do
    local a = settings()
    assert(bind(a, 100, 100 * ratio))
    local curve = inline(a)
    assert(a.DistanceAlgorithm == 5 and evaluate(curve, 0) == 1 and evaluate(curve, 1) == 0)
    local last = 1
    for i = 1, 10000 do
        local x = i / 10000
        local expected, got = (1 - x) / (1 + ratio * x), evaluate(curve, x)
        assert(got >= 0 and got <= last and math.abs(expected - got) < 0.00001)
        if expected >= 0.0001 then assert(math.abs(20 * math.log(got / expected, 10)) < 0.001) end
        last = got
    end
end
local first, second = settings(), settings()
assert(bind(first, 300, 600) and bind(second, 100, 200))
assert(inline(first) ~= inline(second), "each component owns its key array")
inline(first)[1].Value = 0
assert(evaluate(inline(second), 0) == 1, "one component cannot mutate another")
assert(not bind(settings(), 0, 500) and not bind(settings(), 20, -1))
assert(not bind(settings(), 100, math.huge) and not bind(settings(), nil, nil))
assert(#errors == 0)

local sent, reads = {}, 0
function api:GetNumLocalPlayerControllers(w) assert(w == world) return 2 end
function api:GetPlayerCameraManager(w, i)
    assert(w == world and i == 1)
    reads = reads + 1
    return { IsValid = valid, GetCameraLocation = function() return { X = 500, Y = 0, Z = 0 } end }
end
function api:SpawnSoundAtLocation(_, wave, at, rotation, volume, pitch, _, att)
    sent[#sent + 1] = { wave = wave, at = at, volume = volume, pitch = pitch, a = att.Attenuation, rot = rotation }
end
local function positioned(wave, inner, outer)
    return { waves = { wave }, period = { 10, 10 }, listener = { immediate = true, distance = { 200, 200 },
        inner = inner, outer = outer, yaw = { 0, 0 }, elevation = { 0, 0 } } }
end
local list = { positioned("bird", 100, 300), positioned("reverse", 300, 100),
    { waves = { "marker" }, period = { 1, 1 }, pos = { 500, 0, 0 }, inner = 100, falloff = 200,
      cone = { pitch = 12, yaw = -65, inner = 89, outer = 90, gain = 0.2 } },
    { waves = { "outside" }, period = { 1, 1 }, pos = { 801, 0, 0 }, inner = 100, falloff = 200 } }
local current = { soundDistance = bind, level = { game = "halo2", environment = { sounds = { details = list } } } }
local d = { Current = current, Log = function() end, findObject = find, resolveMesh = function(w) return w end,
    getWorld = function() return world end, getCamera = function() return { X = 0, Y = 0, Z = 0 } end }
local player = Details.new(d)
player.tick(0)
assert(reads == 0 and #sent == 2)
assert(sent[1].wave == "bird" and sent[1].at.X == 200 and sent[1].volume == 1, "no second inverse gain")
assert(math.abs(evaluate(inline(sent[1].a), 0.5) - 0.25) < 0.00001)
assert(sent[2].wave == "reverse" and not sent[2].a.bAttenuate and sent[2].volume == 0.5)
player.tick(1)
assert(reads == 1 and #sent == 3 and sent[3].wave == "marker" and sent[3].a.DistanceAlgorithm == 5)
assert(sent[3].rot.Pitch == 12 and sent[3].rot.Yaw == -65 and sent[3].a.AttenuationShape == 3)
assert(inline(sent[1].a) ~= inline(sent[3].a), "one-shots own independent key arrays")
local group = { paths = { "switch" }, playback = { { gain = 0.3, pitch = 1.2, inner = 100, falloff = 200 } } }
assert(event(d, "ambient", group, sent[1].at))
assert(sent[4].a.DistanceAlgorithm == 5 and sent[4].volume == 0.3 and sent[4].pitch == 1.2)
assert(#errors == 0)

-- A broken reflection binding must leave the linear fallback and the
-- launch gain intact. Stop trying for this level and warn only once.
local failed = Distance.new(log)
local a = settings()
a.CustomAttenuationCurve = setmetatable({}, { __newindex = function() end })
assert(not failed(a, 100, 200) and a.DistanceAlgorithm == 0)
current.soundDistance = failed
Details.new(d).tick(0)
assert(sent[5].volume == 0.5 and sent[5].a.DistanceAlgorithm == 0)
assert(#errors == 1)

-- A cone uses one curve twice. Distinct angles and outer gains cannot
-- accidentally reuse an omnidirectional voice with the same distances.
local function aimed(inner, outer, gain)
    local s = settings()
    local c = { pitch = -43, yaw = 112, inner = inner, outer = outer, gain = gain }
    local ok, rot = bind(s, 100, 200, c)
    assert(ok and rot.Pitch == -43 and rot.Yaw == 112 and rot.Roll == 0)
    local e = s.AttenuationShapeExtents
    assert(s.AttenuationShape == 3 and e.X == 100 and e.Y == 181 and e.Z == 1)
    local curve = inline(s)
    assert(curve[1].Time == -181 and math.abs(evaluate(curve, 0.5) - 0.25) < 0.00001)
    return function(angle) return evaluate(curve, (angle - e.Y) / e.Z) end
end
local fade = aimed(89, 90, 0.125)
assert(fade(0) == 1 and fade(89) == 1 and fade(89.5) == 0.5625 and fade(180) == 0.125)
local cut = aimed(90, 90, 0.001)
assert(cut(89.999) == 1 and math.abs(cut(90) - 0.001) < 1e-8 and cut(180) == cut(90))
assert(aimed(90, 120, 0.75)(105) == 0.875 and aimed(90, 120, 0.5)(105) == 0.75)
local broken = settings()
setmetatable(broken, { __newindex = function(t, k, v) if k ~= "AttenuationShape" then rawset(t, k, v) end end })
assert(bind(broken, 100, 200, list[3].cone))
assert(broken.DistanceAlgorithm == 5 and inline(broken)[1].Time == 0)
assert(#errors == 2, "failed cone uses spherical attenuation")

-- Missing, truncated and partially written keys leave the linear fallback
-- selected. Exercise every field the native binding checks on readback.
local function rejects(corrupt)
    local linear = settings(corrupt)
    local before = #errors
    local bad = Distance.new(log)
    assert(not bad(linear, 100, 200) and linear.DistanceAlgorithm == 0)
    assert(not bad(settings(), 100, 200) and #errors == before + 1)
end
rejects(function(keys) table.remove(keys) end)
for _, field in ipairs({ "Time", "Value", "ArriveTangent", "LeaveTangent", "InterpMode" }) do
    rejects(function(keys) keys[1][field] = keys[1][field] + 1 end)
end
print("OK Halo 2 native sound distance")
