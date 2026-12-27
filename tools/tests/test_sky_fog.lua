-- MJOLNIRLevelLoader's `environment.sky_fog`: the height fog over a sky.
-- A CE sky with no model and Backwash's swamp are covered whole; a Halo 2
-- sky with a thin fog of its own (Tombstone, 0.15) shows through it.
local path = arg and arg[1] or "mods/MJOLNIRLevelLoader/Scripts/main.lua"
local f = assert(io.open(path, "rb"))
local source = f:read("*a"):gsub("\r\n", "\n")
f:close()
local text = assert(source:match("\n(    local skyFog = env%.sky_fog\n.-\n    end\n)    %-%- `environment%.haze`"), "sky fog not found")

local function fog(level)
    local set, placed = {}, 0
    local component = setmetatable({}, { __index = function(_, name)
        return function(_, value) set[name] = value end
    end })
    local env = setmetatable({
        env = { sky_fog = level }, high = { X = 0, Y = 0, Z = 0 }, k = 1.0, MOBILITY_MOVABLE = 2,
        Current = { emptyHit = function() end },
        place = function(name, class, _, setup)
            assert(name == "__sky_fog" and class == "/Script/Engine.ExponentialHeightFog")
            placed = placed + 1
            setup({ Component = component, K2_SetActorLocation = function() end })
        end,
    }, { __index = _G })
    assert(load(text, "=sky_fog", "t", env))()
    return placed == 1 and set
end

local backwash = fog({ color = { 0.03689, 0.03689, 0.01096 }, start = 6096.0 })
assert(backwash.SetFogMaxOpacity == 1.0 and backwash.SetStartDistance == 6096.0, "a whole fog hides the sky")
local tombstone = fog({ color = { 0.930112, 0.701102, 0.337163 }, start = 150000.0, max_opacity = 0.15 })
assert(tombstone.SetFogMaxOpacity == 0.15 and tombstone.SetStartDistance == 150000.0, "a thin one lets it through")
assert(tombstone.SetFogDensity == backwash.SetFogDensity, "and is as dense, so it is even past its start")
assert(not fog(nil), "no fog, no actor")

-- Exercise the loader's material loop for a dome, a fixed background
-- and ordinary geometry, including mixed material lists.
local loop = assert(source:match("\n(        for _, m in ipairs%(type%(item%.materials%).-\n        end)\n    end%)"),
    "sky capture loop not found")
local function checkCapture(follow, expected)
    local comp = { bVisibleInReflectionCaptures = true, bVisibleInRealTimeSkyCaptures = true }
    local item = { materials = { "ordinary", {}, { scalars = { SkyFollow = follow } } } }
    local env = setmetatable({ comp = comp, item = item }, { __index = _G })
    assert(load(loop, "sky capture", "t", env))()
    assert(comp.bVisibleInReflectionCaptures == expected)
    assert(comp.bVisibleInRealTimeSkyCaptures == expected)
end
checkCapture(1, false)
checkCapture(-3, false)
checkCapture(0, true)
checkCapture(nil, true)

print("test_sky_fog: ok")
