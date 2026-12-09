-- MJOLNIR Level Loader: Multi-BSP & zone-set streaming (G1.2)
--
-- Evaluates structure BSP bitmasks, seam trigger volumes with hysteresis,
-- and load/unload diffs in Unreal centimetres relative to `level.canvas.origin`
-- (matching `clusters.lua` / `lifts.lua`).
--
-- Pure-Lua helpers (activeBspsForZone, findSeam, evaluateTransition,
-- diffBspSets, stepPlayer, state) run under stock Lua 5.4 in
-- `tools/tests/test_zonesets.lua`; UE4SS streaming calls are pcall-guarded and
-- never touch UE4SS globals unless init/tick/applyZoneSet are invoked in-game.

local ZoneSets = {}

--- Unreal centimetres per Blam world unit.
ZoneSets.CM_PER_WU = 304.8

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

local function aabbContains(bmin, bmax, x, y, z, margin)
    if type(bmin) ~= "table" or type(bmax) ~= "table" then return false end
    if not (finite(bmin[1]) and finite(bmin[2]) and finite(bmin[3])) then return false end
    if not (finite(bmax[1]) and finite(bmax[2]) and finite(bmax[3])) then return false end
    if not (finite(x) and finite(y) and finite(z)) then return false end
    local m = (finite(margin) and margin > 0) and margin or 0
    return x >= (bmin[1] - m) and x <= (bmax[1] + m)
        and y >= (bmin[2] - m) and y <= (bmax[2] + m)
        and z >= (bmin[3] - m) and z <= (bmax[3] + m)
end

local function hasExplicitIndices(list)
    for _, item in ipairs(list) do
        if type(item) == "table" and item.index ~= nil then return true end
    end
    return false
end

local function getZone(zoneIdx, graph)
    if zoneIdx == nil or type(graph) ~= "table" or type(graph.zone_sets) ~= "table" then
        return nil
    end
    if hasExplicitIndices(graph.zone_sets) then
        for _, z in ipairs(graph.zone_sets) do
            if type(z) == "table" and z.index == zoneIdx then return z end
        end
        return nil
    end
    local z = graph.zone_sets[zoneIdx]
    return type(z) == "table" and z or nil
end

local function getBsp(bspIdx, graph)
    if bspIdx == nil or type(graph) ~= "table" or type(graph.bsps) ~= "table" then
        return nil
    end
    if hasExplicitIndices(graph.bsps) then
        for _, b in ipairs(graph.bsps) do
            if type(b) == "table" and b.index == bspIdx then return b end
        end
        return nil
    end
    local b = graph.bsps[bspIdx]
    return type(b) == "table" and b or nil
end

local function copyArray(arr)
    local out = {}
    if type(arr) ~= "table" then return out end
    for i = 1, #arr do
        out[i] = arr[i]
    end
    return out
end

local function seamHysteresisCm(seam)
    if type(seam) ~= "table" then return 0 end
    if finite(seam.hysteresis_cm) then
        return math.max(0, seam.hysteresis_cm)
    end
    if finite(seam.hysteresis) then
        return math.max(0, seam.hysteresis)
    end
    if finite(seam.hysteresis_wu) then
        return math.max(0, seam.hysteresis_wu * ZoneSets.CM_PER_WU)
    end
    return 0
end

--- Returns sorted, deduplicated active BSP indices for `zoneIdx`.
function ZoneSets.activeBspsForZone(zoneIdx, graph)
    local z = getZone(zoneIdx, graph)
    if not z then return {} end

    local seen = {}
    if type(z.bsp_indices) == "table" then
        for _, idx in ipairs(z.bsp_indices) do
            if finite(idx) and idx >= 0 and math.floor(idx) == idx then
                seen[idx] = true
            end
        end
    end

    if finite(z.bsp_mask) and z.bsp_mask > 0 then
        local rem = math.floor(z.bsp_mask)
        local bit = 0
        while rem > 0 and bit < 53 do
            if (rem % 2) == 1 then
                seen[bit] = true
            end
            rem = math.floor(rem / 2)
            bit = bit + 1
        end
    end

    local out = {}
    for idx in pairs(seen) do
        out[#out + 1] = idx
    end
    table.sort(out)
    return out
end

--- Computes `{ load = {...}, unload = {...} }` (sorted ascending) between two BSP lists.
function ZoneSets.diffBspSets(fromBsps, toBsps)
    local fromSet, toSet = {}, {}
    if type(fromBsps) == "table" then
        for _, idx in ipairs(fromBsps) do
            if finite(idx) then fromSet[idx] = true end
        end
    end
    if type(toBsps) == "table" then
        for _, idx in ipairs(toBsps) do
            if finite(idx) then toSet[idx] = true end
        end
    end

    local load, unload = {}, {}
    for idx in pairs(toSet) do
        if not fromSet[idx] then load[#load + 1] = idx end
    end
    for idx in pairs(fromSet) do
        if not toSet[idx] then unload[#unload + 1] = idx end
    end
    table.sort(load)
    table.sort(unload)
    return { load = load, unload = unload }
end

--- Finds the first seam volume containing `pos` (in UE cm relative to `origin`).
--- If `currentZone` is given, prefers seams whose `from_zone == currentZone`.
local function seamBounds(seam)
    local bmin = seam.bounds_min_cm or seam.bounds_min
    local bmax = seam.bounds_max_cm or seam.bounds_max
    return bmin, bmax
end

function ZoneSets.findSeam(pos, graph, origin, currentZone)
    if type(graph) ~= "table" or type(graph.seams) ~= "table" then return nil end
    local px, py, pz = unpackVec3(pos)
    if not px then return nil end
    local ox, oy, oz = originOffsets(origin)
    local lx, ly, lz = px - ox, py - oy, pz - oz

    for i, seam in ipairs(graph.seams) do
        if type(seam) == "table" then
            local zoneOk = (currentZone == nil) or (seam.from_zone == currentZone)
            local bmin, bmax = seamBounds(seam)
            if zoneOk and aabbContains(bmin, bmax, lx, ly, lz, 0) then
                return seam, (seam.index ~= nil) and seam.index or i
            end
        end
    end
    return nil
end

--- Evaluates whether `pos` in `currentZone` triggers a seam transition with
--- hysteresis suppression (`bounds_min - hysteresis .. bounds_max + hysteresis`
--- keeps `currentZone` active against bouncing back to `from_zone` while near
--- a seam already crossed).
function ZoneSets.evaluateTransition(currentZone, pos, graph, origin, latchedSeams)
    if currentZone == nil or type(graph) ~= "table" or type(graph.seams) ~= "table" then
        return nil
    end
    if not getZone(currentZone, graph) then return nil end
    local px, py, pz = unpackVec3(pos)
    if not px then return nil end
    local ox, oy, oz = originOffsets(origin)
    local lx, ly, lz = px - ox, py - oy, pz - oz

    for i, seam in ipairs(graph.seams) do
        if type(seam) == "table" and not (type(latchedSeams) == "table" and latchedSeams[i]) then
            local target = nil
            if seam.from_zone == currentZone and seam.to_zone ~= currentZone then
                target = seam.to_zone
            elseif seam.bidirectional and seam.to_zone == currentZone and seam.from_zone ~= currentZone then
                target = seam.from_zone
            end
            if target ~= nil and getZone(target, graph) ~= nil then
                local bmin, bmax = seamBounds(seam)
                if aabbContains(bmin, bmax, lx, ly, lz, 0) then
                    local suppressed = false
                    for j, back in ipairs(graph.seams) do
                        if j ~= i and type(back) == "table" then
                            local bh = seamHysteresisCm(back)
                            local bbmin, bbmax = seamBounds(back)
                            if back.to_zone == currentZone and back.from_zone == target
                                and aabbContains(bbmin, bbmax, lx, ly, lz, bh) then
                                suppressed = true
                                break
                            end
                            if back.bidirectional and back.from_zone == currentZone and back.to_zone == target
                                and aabbContains(bbmin, bbmax, lx, ly, lz, bh) then
                                suppressed = true
                                break
                            end
                        end
                    end
                    if not suppressed then
                        local fromBsps = ZoneSets.activeBspsForZone(currentZone, graph)
                        local toBsps = ZoneSets.activeBspsForZone(target, graph)
                        local diff = ZoneSets.diffBspSets(fromBsps, toBsps)
                        return {
                            from_zone = currentZone,
                            to_zone = target,
                            seam_name = seam.name or "",
                            seam_index = seam.index,
                            _seamSlot = i,
                            load_bsps = diff.load,
                            unload_bsps = diff.unload,
                        }
                    end
                end
            end
        end
    end

    return nil
end

local runtime = {
    initialized = false,
    level = nil,
    ctx = nil,
    graph = nil,
    origin = nil,
    activeZone = nil,
    activeBsps = {},
    bspActors = {},
    latchedSeams = {},
    lastTransition = nil,
    transitions = 0,
}

local function resolveGraph(level)
    if type(level) ~= "table" then return nil end
    if type(level.zone_sets) == "table" and (type(level.zone_sets.zone_sets) == "table"
        or type(level.zone_sets.seams) == "table") then
        return level.zone_sets
    end
    if type(level.zonesets) == "table" then return level.zonesets end
    if type(level.zone_set_graph) == "table" then return level.zone_set_graph end
    if type(level.seams) == "table" and type(level.zone_sets) == "table" then return level end
    return nil
end

local EMPTY_LATENT = {}

local function isValidUeObj(obj)
    if not obj then return false end
    if type(obj.IsValid) == "function" then
        local ok, valid = pcall(function() return obj:IsValid() end)
        return ok and valid == true
    end
    return true
end

local function collectDecorTargets(bsp)
    local out, seen = {}, {}
    local function add(v)
        if type(v) == "string" and v ~= "" and not seen[v] then
            seen[v] = true
            out[#out + 1] = v
        end
    end
    if type(bsp.decor_meshes) == "table" then
        for _, m in ipairs(bsp.decor_meshes) do add(m) end
    end
    add(bsp.decor_mesh)
    return out
end

local function matchesTarget(haystack, needle)
    if type(haystack) ~= "string" or type(needle) ~= "string" or needle == "" then
        return false
    end
    local pos = 1
    while true do
        local s, e = haystack:find(needle, pos, true)
        if not s then return false end
        local before = (s > 1) and haystack:sub(s - 1, s - 1) or ""
        local after = haystack:sub(e + 1, e + 1)
        if (before == "" or before:match("[^%w]") ~= nil)
            and (after == "" or after:match("[^%w]") ~= nil) then
            return true
        end
        pos = e + 1
    end
end

local function actorMatchesTargets(act, targets)
    if not isValidUeObj(act) then return false end
    local okComp, comp = pcall(function() return act.StaticMeshComponent end)
    if okComp and isValidUeObj(comp) then
        local okSm, sm = pcall(function() return comp.StaticMesh end)
        if okSm and isValidUeObj(sm) and type(sm.GetFullName) == "function" then
            local okFull, full = pcall(function() return sm:GetFullName() end)
            if okFull and type(full) == "string" then
                for _, t in ipairs(targets) do
                    if matchesTarget(full, t) then return true end
                end
            end
        end
    end
    if type(act.GetFullName) == "function" then
        local okAct, actFull = pcall(function() return act:GetFullName() end)
        if okAct and type(actFull) == "string" then
            for _, t in ipairs(targets) do
                if matchesTarget(actFull, t) then return true end
            end
        end
    end
    return false
end

local function streamBspUe4ss(bspIdx, load, graph, ctx)
    local bsp = getBsp(bspIdx, graph)
    if not bsp then return end
    if type(ctx) == "table" and type(ctx.setBspVisible) == "function" then
        pcall(ctx.setBspVisible, bspIdx, load == true, bsp)
    end
    local meshPath = bsp.world_mesh
    if type(meshPath) == "string" and meshPath ~= "" then
        if type(ctx) ~= "table" or type(ctx.getWorld) ~= "function" then return end
        pcall(function()
            if type(StaticFindObject) ~= "function" or type(FName) ~= "function" then return end
            local world = ctx.getWorld()
            local gs = StaticFindObject("/Script/Engine.Default__GameplayStatics")
            if not (isValidUeObj(world) and isValidUeObj(gs)) then return end
            if load then
                gs:LoadStreamLevel(world, FName(meshPath), true, false, EMPTY_LATENT)
            else
                gs:UnloadStreamLevel(world, FName(meshPath), EMPTY_LATENT, false)
            end
        end)
        return
    end
    local targets = collectDecorTargets(bsp)
    if #targets > 0 then
        local cached = runtime.bspActors[bspIdx]
        local validCache = {}
        if type(cached) == "table" then
            for _, act in ipairs(cached) do
                if isValidUeObj(act) and type(act.SetActorHiddenInGame) == "function" then
                    validCache[#validCache + 1] = act
                end
            end
        end
        if #validCache > 0 then
            for _, act in ipairs(validCache) do
                pcall(function() act:SetActorHiddenInGame(not load) end)
            end
            runtime.bspActors[bspIdx] = validCache
            return
        end

        local matched = {}
        if type(ctx) == "table" and type(ctx.getDecorActors) == "function" then
            local okD, decorActors = pcall(ctx.getDecorActors)
            if okD and type(decorActors) == "table" then
                for _, act in pairs(decorActors) do
                    if actorMatchesTargets(act, targets) and type(act.SetActorHiddenInGame) == "function" then
                        matched[#matched + 1] = act
                    end
                end
            end
        end
        if #matched == 0 and type(FindAllOf) == "function" then
            pcall(function()
                for _, act in ipairs(FindAllOf("StaticMeshActor") or {}) do
                    if actorMatchesTargets(act, targets) and type(act.SetActorHiddenInGame) == "function" then
                        matched[#matched + 1] = act
                    end
                end
            end)
        end
        if #matched > 0 then
            runtime.bspActors[bspIdx] = matched
            for _, act in ipairs(matched) do
                pcall(function() act:SetActorHiddenInGame(not load) end)
            end
        end
    end
end

--- Returns a snapshot of the active streaming state.
function ZoneSets.state()
    return {
        initialized = runtime.initialized,
        activeZone = runtime.activeZone,
        activeBsps = copyArray(runtime.activeBsps),
        lastTransition = runtime.lastTransition,
        transitions = runtime.transitions,
    }
end

--- Applies `zoneIdx`, loading new BSPs and unloading inactive BSPs via `ctx`
--- callbacks (`loadBsp`, `unloadBsp`, `onZoneChange`, `Log`) or guarded UE4SS streaming.
function ZoneSets.applyZoneSet(zoneIdx, graphOpt, ctxOpt, fromNative)
    local graph = graphOpt or runtime.graph
    local ctx = ctxOpt or runtime.ctx
    if not graph or not getZone(zoneIdx, graph) then
        return nil
    end

    local nextBsps = ZoneSets.activeBspsForZone(zoneIdx, graph)
    local diff = ZoneSets.diffBspSets(runtime.activeBsps, nextBsps)
    local prevZone = runtime.activeZone

    runtime.activeZone = zoneIdx
    runtime.activeBsps = nextBsps
    runtime.latchedSeams = {}
    if not fromNative and type(ctx) == "table" and ctx.Spatial and type(ctx.Spatial.setZone) == "function" then
        pcall(ctx.Spatial.setZone, zoneIdx)
    end

    if type(ctx) == "table" then
        for _, bspIdx in ipairs(diff.unload) do
            if type(ctx.unloadBsp) == "function" then
                pcall(ctx.unloadBsp, bspIdx, getBsp(bspIdx, graph))
            else
                streamBspUe4ss(bspIdx, false, graph, ctx)
            end
        end
        for _, bspIdx in ipairs(diff.load) do
            if type(ctx.loadBsp) == "function" then
                pcall(ctx.loadBsp, bspIdx, getBsp(bspIdx, graph))
            else
                streamBspUe4ss(bspIdx, true, graph, ctx)
            end
        end
        if type(ctx.Log) == "function" then
            pcall(ctx.Log, string.format("zonesets: %s -> %s (load=%d, unload=%d)",
                tostring(prevZone), tostring(zoneIdx), #diff.load, #diff.unload))
        end
        if type(ctx.onZoneChange) == "function" then
            pcall(ctx.onZoneChange, zoneIdx, diff, ZoneSets.state())
        end
    end

    return diff
end

--- Activates a zone set by numeric index or zone name.
function ZoneSets.activate(zoneNameOrIdx, graphOpt, ctxOpt)
    if type(zoneNameOrIdx) == "number" then
        return ZoneSets.applyZoneSet(zoneNameOrIdx, graphOpt, ctxOpt)
    end
    if type(zoneNameOrIdx) ~= "string" or zoneNameOrIdx == "" then
        return nil
    end
    local graph = graphOpt or runtime.graph
    if type(graph) ~= "table" or type(graph.zone_sets) ~= "table" then
        return nil
    end
    for i, z in ipairs(graph.zone_sets) do
        if type(z) == "table" and z.name == zoneNameOrIdx then
            local idx = (z.index ~= nil) and z.index or i
            return ZoneSets.applyZoneSet(idx, graph, ctxOpt)
        end
    end
    return nil
end

--- Activates the first zone set whose `bsp_indices` contains `bspIdx`.
--- Returns `true` when switched, or `false` when no matching zone set exists.
function ZoneSets.activateBsp(bspIdx, graphOpt, ctxOpt)
    if type(bspIdx) ~= "number" then return false end
    local graph = graphOpt or runtime.graph
    if type(graph) ~= "table" or type(graph.zone_sets) ~= "table" then
        return false
    end
    for i, z in ipairs(graph.zone_sets) do
        if type(z) == "table" and type(z.bsp_indices) == "table" then
            for _, b in ipairs(z.bsp_indices) do
                if b == bspIdx then
                    local idx = (z.index ~= nil) and z.index or i
                    return ZoneSets.applyZoneSet(idx, graph, ctxOpt) ~= nil
                end
            end
        end
    end
    return false
end

--- Steps the player position against the active zone graph, applying any
--- triggered seam transition and returning the transition table (or nil).
function ZoneSets.stepPlayer(playerPos, graphOpt, originOpt)
    local graph = graphOpt or runtime.graph
    local origin = originOpt or runtime.origin
    if not graph or runtime.activeZone == nil then return nil end

    local px, py, pz = unpackVec3(playerPos)
    if px and type(graph.seams) == "table" then
        local ox, oy, oz = originOffsets(origin)
        local lx, ly, lz = px - ox, py - oy, pz - oz
        for k in pairs(runtime.latchedSeams) do
            local s = graph.seams[k]
            if type(s) ~= "table" then
                runtime.latchedSeams[k] = nil
            else
                local bmin, bmax = seamBounds(s)
                if not aabbContains(bmin, bmax, lx, ly, lz, seamHysteresisCm(s)) then
                    runtime.latchedSeams[k] = nil
                end
            end
        end
    end

    local tr = ZoneSets.evaluateTransition(runtime.activeZone, playerPos, graph, origin, runtime.latchedSeams)
    if not tr then return nil end

    local seamSlot = tr._seamSlot
    ZoneSets.applyZoneSet(tr.to_zone, graph, runtime.ctx)
    if seamSlot then runtime.latchedSeams[seamSlot] = true end
    runtime.lastTransition = tr
    runtime.transitions = runtime.transitions + 1
    return tr
end

--- Initializes zone-set streaming for `level` and optional context `ctx`.
function ZoneSets.init(level, ctx)
    ZoneSets.cleanup()
    local graph = resolveGraph(level)
    local origin = (type(level) == "table" and type(level.canvas) == "table" and level.canvas.origin)
        or (type(level) == "table" and level.origin)
        or nil

    runtime.initialized = true
    runtime.level = level
    runtime.ctx = ctx
    runtime.graph = graph
    runtime.origin = origin
    runtime.transitions = 0

    if graph and type(graph.zone_sets) == "table" and #graph.zone_sets > 0 then
        local initZone = graph.initial_zone_set
        if initZone == nil or not getZone(initZone, graph) then
            local first = graph.zone_sets[1]
            initZone = (type(first) == "table" and first.index ~= nil) and first.index or 1
        end
        ZoneSets.applyZoneSet(initZone, graph, ctx)
        -- Hide/unload every BSP outside `initial_zone_set` right after initial apply
        -- (`diffBspSets({}, nextBsps)` produces an empty `unload` set).
        if type(graph.bsps) == "table" and type(ctx) == "table" then
            local activeSet = {}
            for _, id in ipairs(runtime.activeBsps) do activeSet[id] = true end
            for _, bsp in ipairs(graph.bsps) do
                local idx = type(bsp) == "table" and tonumber(bsp.index) or nil
                if idx ~= nil then
                    idx = math.floor(idx)
                    if not activeSet[idx] then
                        if type(ctx.unloadBsp) == "function" then
                            pcall(ctx.unloadBsp, idx, bsp)
                        else
                            streamBspUe4ss(idx, false, graph, ctx)
                        end
                    end
                end
            end
        end
    end

    return runtime.activeZone
end

local function resolvePlayerPos(playerPos, ctx)
    if playerPos ~= nil then return playerPos end
    if type(ctx) ~= "table" then return nil end
    if type(ctx.getPlayerPos) == "function" then
        local ok, pos = pcall(ctx.getPlayerPos)
        if ok and pos then return pos end
    end
    if type(ctx.getPawn) == "function" then
        local ok, pos = pcall(function()
            local pawn = ctx.getPawn()
            return pawn and pawn:K2_GetActorLocation()
        end)
        if ok and pos then return pos end
    end
    return nil
end

--- Periodic tick evaluating `playerPos` (or querying `ctx` / native spatial) for seam transitions.
function ZoneSets.tick(playerPos)
    if not runtime.initialized or not runtime.graph then return nil end
    if type(runtime.graph.seams) ~= "table" or #runtime.graph.seams == 0 then
        return nil
    end
    local ctx = runtime.ctx
    if playerPos == nil and type(ctx) == "table" and ctx.Spatial
        and type(ctx.Spatial.active) == "function" and ctx.Spatial.active() then
        local okS, st = pcall(ctx.Spatial.state)
        if okS and type(st) == "table" and st.hasZone and st.activeZone ~= nil then
            if st.activeZone ~= runtime.activeZone and getZone(st.activeZone, runtime.graph) then
                local fromZone = runtime.activeZone
                local diff = ZoneSets.applyZoneSet(st.activeZone, runtime.graph, ctx, true)
                if diff then
                    local tr = {
                        from_zone = fromZone,
                        to_zone = st.activeZone,
                        seam_name = "",
                        load_bsps = diff.load,
                        unload_bsps = diff.unload,
                    }
                    runtime.lastTransition = tr
                    runtime.transitions = runtime.transitions + 1
                    return tr
                end
            end
            return nil
        end
    end
    local pos = resolvePlayerPos(playerPos, ctx)
    if not pos then return nil end
    return ZoneSets.stepPlayer(pos, runtime.graph, runtime.origin)
end

--- Unloads active BSPs (if callback provided) and resets all runtime state.
function ZoneSets.cleanup()
    if type(runtime.ctx) == "table" then
        for _, bspIdx in ipairs(runtime.activeBsps) do
            if type(runtime.ctx.unloadBsp) == "function" then
                pcall(runtime.ctx.unloadBsp, bspIdx, getBsp(bspIdx, runtime.graph))
            else
                streamBspUe4ss(bspIdx, false, runtime.graph, runtime.ctx)
            end
        end
    end
    runtime.initialized = false
    runtime.level = nil
    runtime.ctx = nil
    runtime.graph = nil
    runtime.origin = nil
    runtime.activeZone = nil
    runtime.activeBsps = {}
    runtime.bspActors = {}
    runtime.latchedSeams = {}
    runtime.lastTransition = nil
    runtime.transitions = 0
end

return ZoneSets
