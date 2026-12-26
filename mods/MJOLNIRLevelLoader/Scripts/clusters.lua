-- MJOLNIR Level Loader: BSP clusters, portals, sound environments & weather polyhedra (G1.4)
--
-- Evaluates BSP cluster containment, portal transitions, dynamic acoustic
-- reverb presets, and convex weather-polyhedron masking in Unreal centimetres
-- relative to `level.canvas.origin` (matching lifts.lua / kill_floor.lua).
--
-- Plain helpers (findCluster, reverbFor, weatherMasked, onTransition,
-- classifyReverb) run under stock Lua 5.4 in tools/tests/test_clusters.lua;
-- nothing touches UE4SS before init/tick.

local Clusters = {}

--- Unreal centimetres per Blam world unit.
Clusters.CM_PER_WU = 304.8

local function finite(n)
    return type(n) == "number" and n == n and n > -math.huge and n < math.huge
end

local function unpackVec3(v)
    if type(v) ~= "table" then return nil end
    local x = v.X or v.x or v[1]
    local y = v.Y or v.y or v[2]
    local z = v.Z or v.z or v[3]
    if not (finite(x) and finite(y) and finite(z)) then return nil end
    return x, y, z
end

local function originOffsets(origin)
    local ox, oy, oz = unpackVec3(origin)
    if not ox then return 0, 0, 0 end
    return ox, oy, oz
end

local function aabbContains(bmin, bmax, x, y, z)
    if type(bmin) ~= "table" or type(bmax) ~= "table" then return false end
    if not (finite(bmin[1]) and finite(bmin[2]) and finite(bmin[3])) then return false end
    if not (finite(bmax[1]) and finite(bmax[2]) and finite(bmax[3])) then return false end
    return x >= bmin[1] and x <= bmax[1]
        and y >= bmin[2] and y <= bmax[2]
        and z >= bmin[3] and z <= bmax[3]
end

local function aabbVolume(bmin, bmax)
    local dx = math.max(0, bmax[1] - bmin[1])
    local dy = math.max(0, bmax[2] - bmin[2])
    local dz = math.max(0, bmax[3] - bmin[3])
    return dx * dy * dz
end

local function hasExplicitIndices(list)
    for _, c in ipairs(list) do
        if type(c) == "table" and c.index ~= nil then return true end
    end
    return false
end

local function getCluster(clusterIdx, graph, bspIdx)
    if clusterIdx == nil or type(graph) ~= "table" or type(graph.clusters) ~= "table" then
        return nil
    end
    local explicit = hasExplicitIndices(graph.clusters)
    if explicit then
        for _, c in ipairs(graph.clusters) do
            if type(c) == "table" and c.index == clusterIdx
                and (bspIdx == nil or c.bsp_index == nil or c.bsp_index == bspIdx) then
                return c
            end
        end
        return nil
    end
    local c = graph.clusters[clusterIdx]
    return type(c) == "table" and c or nil
end

local PRESET_TIERS = {
    {
        preset = "cave",
        words = { cave = true, caves = true, cavern = true, caverns = true, tunnel = true, tunnels = true,
            grotto = true, underground = true, mine = true, mines = true },
    },
    {
        preset = "hallway",
        words = { hallway = true, hallways = true, hall = true, halls = true, corridor = true, corridors = true,
            passage = true, duct = true, ducts = true, shaft = true, stair = true, stairs = true, stairwell = true },
    },
    {
        preset = "metal",
        words = { metal = true, metallic = true, steel = true, hull = true, hangar = true, ship = true,
            reactor = true, engine = true, forerunner = true, covenant = true, cov = true, unsc = true },
    },
    {
        preset = "interior",
        words = { interior = true, interiors = true, indoor = true, indoors = true, room = true, rooms = true,
            bunker = true, base = true, chamber = true, lobby = true, office = true, building = true },
    },
    {
        preset = "exterior",
        words = { exterior = true, exteriors = true, outdoor = true, outdoors = true, outside = true,
            canyon = true, valley = true, field = true, cliff = true, courtyard = true, snow = true,
            beach = true, island = true, forest = true, desert = true },
    },
}

local PRESET_DEFAULTS = {
    cave = { wet_gain = 0.65, lowpass_cutoff_hz = 3200.0, decay_time_s = 2.6 },
    hallway = { wet_gain = 0.45, lowpass_cutoff_hz = 4800.0, decay_time_s = 1.4 },
    metal = { wet_gain = 0.50, lowpass_cutoff_hz = 6500.0, decay_time_s = 1.6 },
    interior = { wet_gain = 0.35, lowpass_cutoff_hz = 5200.0, decay_time_s = 1.1 },
    exterior = { wet_gain = 0.15, lowpass_cutoff_hz = 12000.0, decay_time_s = 0.6 },
    open = { wet_gain = 0.05, lowpass_cutoff_hz = 20000.0, decay_time_s = 0.25 },
}

--- Deterministic reverb preset classifier matching `blam_sbsp::clusters::classify_reverb_preset`.
function Clusters.classifyReverb(nameOrTag)
    if type(nameOrTag) ~= "string" or nameOrTag == "" then return "open" end
    local lower = string.lower(nameOrTag)
    local tokens = {}
    for tok in lower:gmatch("[a-z0-9]+") do
        tokens[#tokens + 1] = tok
    end
    for _, tier in ipairs(PRESET_TIERS) do
        for _, tok in ipairs(tokens) do
            if tier.words[tok] then return tier.preset end
        end
    end
    return "open"
end

--- Default acoustic parameters `{ wet_gain, lowpass_cutoff_hz, decay_time_s }` for a preset.
function Clusters.reverbPresetDefaults(preset)
    local d = PRESET_DEFAULTS[preset] or PRESET_DEFAULTS.open
    return {
        wet_gain = d.wet_gain,
        lowpass_cutoff_hz = d.lowpass_cutoff_hz,
        decay_time_s = d.decay_time_s,
    }
end

--- Finds the tightest (smallest-volume) cluster containing UE point `pos`
--- relative to `origin` (`{0, 0, 0}` by default). Optional `activeBsps`
--- restricts matching to loaded BSP indices when `c.bsp_index` is present.
function Clusters.findCluster(pos, graph, origin, activeBsps)
    if type(graph) ~= "table" or type(graph.clusters) ~= "table" then return nil end
    local px, py, pz = unpackVec3(pos)
    if not px then return nil end
    local ox, oy, oz = originOffsets(origin)
    local lx, ly, lz = px - ox, py - oy, pz - oz
    local allowed
    if type(activeBsps) == "table" and #activeBsps > 0 then
        allowed = {}
        for _, b in ipairs(activeBsps) do allowed[b] = true end
    end

    local bestIdx, bestBspIdx, bestVol = nil, nil, math.huge
    for i, c in ipairs(graph.clusters) do
        local bspOk = not allowed or c.bsp_index == nil or allowed[c.bsp_index] == true
        if bspOk and type(c) == "table" and aabbContains(c.bounds_min, c.bounds_max, lx, ly, lz) then
            local id = (c.index ~= nil) and c.index or i
            local bsp = c.bsp_index
            local vol = aabbVolume(c.bounds_min, c.bounds_max)
            if bestIdx == nil or vol < bestVol or (vol == bestVol and (id < bestIdx or (id == bestIdx and (bsp or 0) < (bestBspIdx or 0)))) then
                bestIdx, bestBspIdx, bestVol = id, bsp, vol
            end
        end
    end
    return bestIdx, bestBspIdx
end

local function clamp(v, lo, hi)
    if not finite(v) then return lo end
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

--- Maps a resolved reverb entry (preserving Blam `snde` fields when present)
--- onto UE5 `UReverbEffect` properties + `priority` / `volume`.
function Clusters.reverbEffectParams(reverb)
    if type(reverb) ~= "table" then return nil end
    local density = finite(reverb.density_norm) and reverb.density_norm
        or (finite(reverb.density) and (reverb.density > 1.0 and reverb.density / 100.0 or reverb.density) or 1.0)
    local diffusion = finite(reverb.diffusion_norm) and reverb.diffusion_norm
        or (finite(reverb.diffusion) and (reverb.diffusion > 1.0 and reverb.diffusion / 100.0 or reverb.diffusion) or 1.0)
    local gain = finite(reverb.gain) and reverb.gain or (reverb.wet_gain or 0.25)
    local gainHf = finite(reverb.gain_hf) and reverb.gain_hf
        or (finite(reverb.lowpass_cutoff_hz) and clamp((reverb.lowpass_cutoff_hz / 20000.0), 0.05, 1.0) or 0.6)
    local decay = finite(reverb.decay_time_s) and reverb.decay_time_s
        or (finite(reverb.decay_time) and reverb.decay_time or 1.49)
    local decayHf = finite(reverb.decay_hf_ratio) and reverb.decay_hf_ratio or 0.83
    local reflGain = finite(reverb.reflections_gain) and reverb.reflections_gain or 0.5
    local reflDelay = finite(reverb.reflections_delay) and reverb.reflections_delay or 0.02
    local lateGain = finite(reverb.late_gain) and reverb.late_gain or 1.0
    local lateDelay = finite(reverb.late_delay) and reverb.late_delay
        or (finite(reverb.reverb_delay) and reverb.reverb_delay or 0.011)
    return {
        Density = clamp(density, 0.0, 1.0),
        Diffusion = clamp(diffusion, 0.0, 1.0),
        Gain = clamp(gain, 0.0, 1.0),
        GainHF = clamp(gainHf, 0.0, 1.0),
        DecayTime = clamp(decay, 0.1, 20.0),
        DecayHFRatio = clamp(decayHf, 0.1, 2.0),
        ReflectionsGain = clamp(reflGain, 0.0, 3.16),
        ReflectionsDelay = clamp(reflDelay, 0.0, 0.3),
        LateGain = clamp(lateGain, 0.0, 10.0),
        LateDelay = clamp(lateDelay, 0.0, 0.1),
        AirAbsorptionGainHF = 0.994,
        Priority = finite(reverb.priority) and math.max(0.0, reverb.priority) or 1.0,
        Volume = clamp(finite(reverb.wet_gain) and reverb.wet_gain or gain, 0.0, 1.0),
    }
end

--- Resolves the acoustic sound environment / reverb preset table for `clusterIdx` (and optional `bspIdx`).
function Clusters.reverbFor(clusterIdx, graph, bspIdx)
    local c = getCluster(clusterIdx, graph, bspIdx)
    if not c then return nil end

    local senvName = type(c.sound_environment) == "string" and c.sound_environment or nil
    if senvName and type(graph.sound_environments) == "table" then
        local target = string.lower(senvName)
        for _, envEntry in ipairs(graph.sound_environments) do
            if type(envEntry) == "table" and type(envEntry.name) == "string"
                and string.lower(envEntry.name) == target then
                local preset = c.reverb_preset or envEntry.reverb_preset or Clusters.classifyReverb(envEntry.name)
                local defaults = Clusters.reverbPresetDefaults(preset)
                return {
                    name = envEntry.name,
                    reverb_preset = preset,
                    wet_gain = finite(envEntry.wet_gain) and envEntry.wet_gain or defaults.wet_gain,
                    lowpass_cutoff_hz = finite(envEntry.lowpass_cutoff_hz) and envEntry.lowpass_cutoff_hz
                        or defaults.lowpass_cutoff_hz,
                    decay_time_s = finite(envEntry.decay_time_s) and envEntry.decay_time_s
                        or (finite(envEntry.decay_time) and envEntry.decay_time or defaults.decay_time_s),
                    priority = finite(envEntry.priority) and envEntry.priority or 0,
                    density = envEntry.density,
                    density_norm = envEntry.density_norm,
                    diffusion = envEntry.diffusion,
                    diffusion_norm = envEntry.diffusion_norm,
                    gain = envEntry.gain,
                    gain_hf = envEntry.gain_hf,
                    decay_time = envEntry.decay_time,
                    decay_hf_ratio = envEntry.decay_hf_ratio,
                    reflections_gain = envEntry.reflections_gain,
                    reflections_delay = envEntry.reflections_delay,
                    late_gain = envEntry.late_gain,
                    late_delay = envEntry.late_delay,
                    reverb_delay = envEntry.reverb_delay,
                    hf_reference = envEntry.hf_reference,
                }
            end
        end
    end

    if senvName or type(c.reverb_preset) == "string" then
        local preset = type(c.reverb_preset) == "string" and Clusters.classifyReverb(c.reverb_preset)
            or Clusters.classifyReverb(senvName)
        if type(c.reverb_preset) == "string" and PRESET_DEFAULTS[c.reverb_preset] then
            preset = c.reverb_preset
        end
        local defaults = Clusters.reverbPresetDefaults(preset)
        return {
            name = senvName or c.reverb_preset or preset,
            reverb_preset = preset,
            wet_gain = defaults.wet_gain,
            lowpass_cutoff_hz = defaults.lowpass_cutoff_hz,
            decay_time_s = defaults.decay_time_s,
        }
    end
    return nil
end

--- Evaluates convex weather polyhedra (`planes` `[nx, ny, nz, d]` with `n.p + d <= 0` inside)
--- against UE point `pos` shifted by `origin` (matching `lifts.lua`).
--- Returns `(masked, polyhedron_or_nil)`.
function Clusters.weatherMasked(pos, graph, origin, activeBsps)
    if type(graph) ~= "table" or type(graph.weather_polyhedra) ~= "table" then
        return false, nil
    end
    local px, py, pz = unpackVec3(pos)
    if not px then return false, nil end
    local ox, oy, oz = originOffsets(origin)
    local lx, ly, lz = px - ox, py - oy, pz - oz
    local allowed
    if type(activeBsps) == "table" and #activeBsps > 0 then
        allowed = {}
        for _, b in ipairs(activeBsps) do allowed[b] = true end
    end

    for _, poly in ipairs(graph.weather_polyhedra) do
        local bspOk = not allowed or poly.bsp_index == nil or allowed[poly.bsp_index] == true
        if bspOk and type(poly) == "table" and type(poly.planes) == "table" and #poly.planes > 0 then
            local inBounds = true
            if poly.bounds_min ~= nil or poly.bounds_max ~= nil then
                inBounds = aabbContains(poly.bounds_min, poly.bounds_max, lx, ly, lz)
            end
            if inBounds then
                local inside = true
                for _, n in ipairs(poly.planes) do
                    if type(n) ~= "table" or not (finite(n[1]) and finite(n[2]) and finite(n[3]) and finite(n[4])) then
                        inside = false
                        break
                    end
                    if n[1] * lx + n[2] * ly + n[3] * lz + n[4] > 0 then
                        inside = false
                        break
                    end
                end
                if inside then return true, poly end
            end
        end
    end
    return false, nil
end

--- Computes cluster transition metadata when moving from `(prevIdx, prevBspIdx)` to `(nextIdx, nextBspIdx)`.
--- Returns nil when both index and BSP are unchanged.
function Clusters.onTransition(prevIdx, nextIdx, graph, prevBspIdx, nextBspIdx)
    if prevIdx == nextIdx and prevBspIdx == nextBspIdx then return nil end
    local portal, portalIdx = nil, nil
    local sameBsp = (prevBspIdx == nextBspIdx)
    if prevIdx ~= nil and nextIdx ~= nil and sameBsp and type(graph) == "table" and type(graph.portals) == "table" then
        for i, p in ipairs(graph.portals) do
            local pBspOk = p.bsp_index == nil or nextBspIdx == nil or p.bsp_index == nextBspIdx
            if type(p) == "table" and pBspOk and ((p.cluster_a == prevIdx and p.cluster_b == nextIdx)
                or (p.cluster_b == prevIdx and p.cluster_a == nextIdx)) then
                portal = p
                portalIdx = (p.index ~= nil) and p.index or i
                break
            end
        end
    end
    local nextCluster = getCluster(nextIdx, graph, nextBspIdx)
    return {
        from = prevIdx,
        from_bsp = prevBspIdx,
        to = nextIdx,
        to_bsp = nextBspIdx,
        connected = portal ~= nil,
        portal = portal,
        portal_index = portalIdx,
        reverb = Clusters.reverbFor(nextIdx, graph, nextBspIdx),
        weather = nextCluster and nextCluster.weather or nil,
    }
end

local env
local state = { world = nil, level = nil, cluster = nil, bsp = nil, weatherMasked = nil, reverb = nil }

local function hasClusterWeather(graph)
    if type(graph) ~= "table" or type(graph.clusters) ~= "table" then return false end
    for _, c in ipairs(graph.clusters) do
        if type(c) == "table" and type(c.weather) == "string" and c.weather ~= "" then
            return true
        end
    end
    return false
end

local function resetState(world, level)
    state.world = world
    state.level = level
    state.cluster = nil
    state.bsp = nil
    state.weatherMasked = nil
    state.reverb = nil
end

local function levelGraph(level)
    if type(level) ~= "table" then return nil end
    if type(level.cluster_graph) == "table" then return level.cluster_graph end
    if type(level.clusters) == "table" and (type(level.clusters.clusters) == "table"
        or type(level.clusters.weather_polyhedra) == "table") then
        return level.clusters
    end
    return nil
end

local function listenerLocation()
    if type(env.getCamera) == "function" then
        local ok, cam = pcall(env.getCamera)
        if ok and cam then return cam end
    end
    if type(env.getPlayerController) == "function" then
        local ok, loc = pcall(function()
            local pc = env.getPlayerController()
            local v = pc and pc.PlayerCameraManager and pc.PlayerCameraManager:GetCameraLocation()
            -- Copy the engine vector before passing it to Spatial.queryPoint.
            if v then return { X = v.X, Y = v.Y, Z = v.Z } end
        end)
        if ok and loc then return loc end
    end
    if type(env.getPawn) == "function" then
        local ok, loc = pcall(function()
            local pawn = env.getPawn()
            return pawn and pawn:K2_GetActorLocation()
        end)
        if ok and loc then return loc end
    end
    return nil
end

-- The simulation follows the player. Rain and snow follow the camera, so
-- a free camera can cross a roof or a portal without the player moving.
local function detachedCamera(hasWeather)
    if type(env.isFlycamActive) == "function" then return env.isFlycamActive() == true end
    if not hasWeather or type(env.getPlayerController) ~= "function" then return false end
    local ok, detached = pcall(function()
        local pc = env.getPlayerController()
        if not pc then return false end
        local view, pawn = pc:GetViewTarget(), pc.Pawn
        return view and view:IsValid() and pawn and pawn:IsValid() and view:GetAddress() ~= pawn:GetAddress()
    end)
    return ok and detached == true
end

--- `deps`: Log, getWorld, Current, getCamera / getPlayerController / getPawn,
--- and optional onReverbChange / onWeatherMaskChange callbacks.
function Clusters.init(deps)
    env = deps
    resetState(nil, nil)
end

--- UE4SS periodic tick updating active cluster, acoustic reverb transition, and weather mask.
function Clusters.tick()
    if not env then return end
    local okW, world = pcall(function() return env.getWorld and env.getWorld() end)
    local okA, address = pcall(function() return world and world:GetAddress() end)
    local level = env.Current and env.Current.level
    if not (okW and okA and address) then
        resetState(nil, nil)
        return
    end
    if address ~= state.world or level ~= state.level then
        resetState(address, level)
    end

    local graph = levelGraph(level)
    if not graph then return end
    if (type(graph.clusters) ~= "table" or #graph.clusters == 0)
        and (type(graph.weather_polyhedra) ~= "table" or #graph.weather_polyhedra == 0) then
        return
    end

    local origin = type(level.canvas) == "table" and level.canvas.origin or nil
    local activeBsps = type(env.getActiveBsps) == "function" and env.getActiveBsps() or nil
    local hasWx = hasClusterWeather(graph)
    if env.Current then env.Current.clusterHasWeatherMap = hasWx end

    local nextCluster, nextBsp, masked, poly
    local usedNative = false
    if env.Spatial and type(env.Spatial.active) == "function" and env.Spatial.active() then
        local flycam = detachedCamera(hasWx)
        if flycam and type(env.Spatial.queryPoint) == "function" then
            local pos = listenerLocation()
            if not pos then return end
            local bspMask = 0
            if type(activeBsps) == "table" then
                for _, b in ipairs(activeBsps) do
                    if finite(b) and b >= 0 and b < 32 then bspMask = bspMask + (2 ^ math.floor(b)) end
                end
            end
            local okQ, cIdx, cBsp, m, p = pcall(env.Spatial.queryPoint, pos, bspMask)
            if okQ and m ~= nil then
                nextCluster, nextBsp, masked, poly = cIdx, cBsp, m == true, p
                usedNative = true
            end
        elseif not flycam then
            local okS, st = pcall(env.Spatial.state)
            if okS and type(st) == "table" then
                nextCluster, nextBsp = st.clusterIdx, st.clusterBsp
                masked, poly = st.weatherMasked == true, st.wpoly
                usedNative = true
            end
        end
    end

    if not usedNative then
        local pos = listenerLocation()
        if not pos then return end
        nextCluster, nextBsp = Clusters.findCluster(pos, graph, origin, activeBsps)
        masked, poly = Clusters.weatherMasked(pos, graph, origin, activeBsps)
    end

    if nextCluster ~= state.cluster or nextBsp ~= state.bsp then
        local transition = Clusters.onTransition(state.cluster, nextCluster, graph, state.bsp, nextBsp)
        state.cluster = nextCluster
        state.bsp = nextBsp
        if transition then
            state.reverb = transition.reverb
            if env.Current then
                env.Current.cluster = nextCluster
                env.Current.clusterBsp = nextBsp
                env.Current.clusterWeather = transition.weather
                env.Current.reverbPreset = transition.reverb and transition.reverb.reverb_preset or nil
            end
            if env.Log then
                env.Log(string.format("clusters: %s -> %s (bsp=%s, portal=%s, reverb=%s)",
                    tostring(transition.from), tostring(transition.to),
                    tostring(nextBsp),
                    tostring(transition.connected),
                    tostring(transition.reverb and transition.reverb.reverb_preset or "none")))
            end
            if type(env.onReverbChange) == "function" then
                pcall(env.onReverbChange, transition.reverb, transition)
            end
        end
    end

    if masked ~= state.weatherMasked then
        state.weatherMasked = masked
        if env.Current then
            env.Current.clusterWeatherMasked = masked
        end
        if env.Log then
            env.Log(masked and ("clusters: weather masked by " .. tostring(poly and poly.name or "polyhedron"))
                or "clusters: weather unmasked")
        end
        if type(env.onWeatherMaskChange) == "function" then
            pcall(env.onWeatherMaskChange, masked, poly)
        end
    end
end

return Clusters
