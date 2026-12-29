-- The viewport can switch worlds before the next loader tick. Run the
-- actual ambient polls in that gap, with an overdue shot and slider change.
local dir = "mods/MJOLNIRLevelLoader/Scripts/"
local f = assert(io.open(dir .. "main.lua", "rb"))
local source = f:read("*a"):gsub("\r\n", "\n")
f:close()
local function section(pattern) return assert(source:match(pattern)) end
local script = table.concat({
    section("function Current%.liveWorld%(%)\n.-\nend"),
    section("function Effects%.fluxWorld%(%)\n.-\nend"),
    section("local function spawnDecor%(world%)\n.-\nend"),
    section("local function syncVolumes%(%)\n.-\nend"),
    section('every%(100, "moving sounds", function%(%)\n.-\n    end%)'),
    section('local function details%(%)\n.-every%(500, "detail sounds", function%(%)\n.-\n    end, true%)'),
    section("function Teams%.pollSpatial%(%)\n.-\n    end"),
    section("Teams%.Clusters%.init%(%{.-\n    %}%)"),
    "return spawnDecor, syncVolumes",
}, "\n")

local function world(addr, name)
    return { GetAddress = function() return addr end, GetFullName = function() return name end }
end

local function check(game)
    local shots = {
        { waves = { "placed" }, pos = { 0, 0, 0 }, machine = 1, period = { 1, 1 } },
        { waves = { "background" }, set = 0, period = { 1, 1 } },
    }
    local level = { game = game, environment = { sounds = { details = shots } } }
    local live, now, calls, polls = world(71, "map"), 0, {}, {}
    local function record(k) calls[#calls + 1] = k end
    local function position() record("position"); return { X = 0, Y = 0, Z = 0 } end
    local component = {
        IsValid = function() record("valid"); return true end,
        SetVolumeMultiplier = function() record("volume") end,
        K2_SetWorldLocation = function() record("move") end,
    }
    local zero = { 0, 0, 0 }
    local current = {
        worldName = "map", level = level, dressGen = 0, soundSet = 0,
        doors = { soundPosition = position, attachSound = function() end },
        emptyHit = function() return {} end,
        volumed = { { comp = component, volume = 1, mix = 1, category = "ambient", gain = 1 } },
        movingSounds = { { comp = component, pos = zero, pivot = zero, t0 = zero, t1 = zero,
                           period = 0, position = 0, s0 = 1, s1 = 1 } },
    }
    local function play(_, w, wave) record(w == live and wave or "wrong world") end
    local api = { SpawnSoundAtLocation = play, SpawnSound2D = play,
        ActivateReverbEffect = function(_, w) record(w == live and "reverb" or "wrong world") end }
    local env = setmetatable({
        Teams = { Clusters = dofile(dir .. "clusters.lua"), Spatial = {
            sync = function(address, data)
                if not address then record("clear"); return false end
                assert(address == 71 and data == level)
                record("sync")
                return true
            end,
            poll = function() record("poll") end,
        } },
        isHostWorld = function() return true end,
        Current = current, Effects = {}, MOD_DIR = dir, Log = function() end,
        Dress = { queue = function() end, run = function() end },
        every = function(_, name, fn) polls[name] = fn end, os = { clock = function() return now end },
        getWorld = function() return live end, gameVolume = function() return 0.5 end,
        getPlayerController = function() return { PlayerCameraManager = { GetCameraLocation = position } } end,
        KismetSystem = { GetGameTimeInSeconds = function() record("clock"); return now end },
        resolveMesh = function(id) record("wave"); return id end, findObject = function() return api end,
        FName = function(v) return v end, StaticConstructObject = function() return { Attenuation = {} } end,
    }, { __index = _G })
    env.dofile = function() return assert(loadfile(dir .. "details.lua", "t", env))() end
    local dress, volume = assert(load(script, "sound polls", "t", env))()
    dress(live)
    current.furnished = true
    assert(current.liveWorld() == live and not env.Effects.fluxWorld())
    polls["detail sounds"]()
    assert(#calls == 1 and calls[1] == "position")
    calls, now = {}, 2
    -- A saved UE handle must never be queried, even for IsValid.
    current.world = setmetatable({}, { __index = function() error("read old world") end })
    local function poll(w)
        live = w
        env.Teams.pollSpatial()
        volume()
        polls["moving sounds"]()
        polls["detail sounds"]()
    end
    poll(nil)
    poll(world(72, "other"))
    poll(world(72, "map"))   -- a fresh copy of the same map
    poll(world(71, "other")) -- recycled address
    assert(table.concat(calls, ",") == "clear,clear,clear,clear",
        tostring(game) .. " stale level: " .. table.concat(calls, ","))
    calls = {}
    -- A temporary gap must not consume the shot, volume change or move.
    poll(world(71, "map"))
    assert(table.concat(calls, ",") ==
        "sync,poll,valid,volume,clock,valid,move,position,position,wave,placed,wave,background")

    -- The camera can already be in the menu while the old cluster graph
    -- and its two saved reverb objects still belong to the last map.
    level.cluster_graph = { clusters = { {
        index = 0, bounds_min = { -100, -100, -100 }, bounds_max = { 100, 100, 100 },
        sound_environment = "exterior_canyon",
    } } }
    local eff = { IsValid = function() record("effect"); return true end }
    current.reverbPool = { eff, eff }
    calls = {}
    env.Teams.Clusters.tick()
    assert(calls[1] == "position" and calls[#calls] == "reverb", table.concat(calls, ","))
    calls = {}
    for _, w in ipairs({world(72, "menu"), world(72, "map"), world(71, "menu")}) do
        live = w
        env.Teams.Clusters.tick()
    end
    assert(#calls == 0, "stale cluster update: " .. table.concat(calls, ","))
    live = world(71, "map")
    env.Teams.Clusters.tick()
    assert(calls[1] == "position" and calls[#calls] == "reverb")
end

check(nil) -- older levels
check("halo1")
check("halo2")
check("halo3")
print("OK ambient sound travel")
