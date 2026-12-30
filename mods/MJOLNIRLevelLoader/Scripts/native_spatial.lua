-- MJOLNIR Level Loader: Lua <-> native spatial bridge (mjolnir_lobby.dll)
--
-- Uploads the level's spatial definitions (kill floor, kill/safe/trigger
-- volumes, soft ceilings, zone-set seams, clusters, weather polyhedra) ONCE
-- per level/world to mjolnir_lobby.dll, where Blam's 60 Hz simulation thread
-- evaluates them against native simulation player/unit tables with zero UE4SS
-- reflection calls. Lua polls generation changes in ~0.5 us over lua_channel.h
-- and only acts when transitions, events, or cluster/zone changes occur.
--
-- Pure-Lua helpers work under stock Lua 5.4 in tools/tests/test_native_spatial.lua.

local NativeSpatial = {}

NativeSpatial.VERSION = 1
NativeSpatial.HEADER_BYTES = 39
NativeSpatial.SEATS = 16
NativeSpatial.HEADER_FORM = "<I2I2I4i4I2i4I4i4i4Bi4I2I2"
NativeSpatial.EVENT_FORM = "<I2BBI4"
NativeSpatial.OCC_FORM = "<I2I2"
NativeSpatial.U32_FORM = "<I4"
NativeSpatial.STALE_MS = 1500
NativeSpatial.CM_PER_WU = 304.8

local pack, unpack = string.pack, string.unpack -- luacheck: ignore 143

local VOL_KILL = 1
local VOL_SAFE = 2
local VOL_SOFT_KILL = 4
local VOL_KILL_ENABLED = 8
local VOL_TRIGGER = 16
local VOL_SAFE_BOUNDARY = 32

local function finite(n)
    return type(n) == "number" and n == n and n > -math.huge and n < math.huge
end

local function bit(flags, value)
    return math.floor(flags / value) % 2 == 1
end

local function foldName(name)
    return tostring(name or ""):gsub("[%c]", " "):sub(1, 63):lower():gsub("[%s%-]", "_")
end

local function cleanName(name)
    local s = tostring(name or ""):gsub("[%c]", " "):gsub("^%s+", ""):gsub("%s+$", "")
    if #s > 63 then s = s:sub(1, 63):gsub("%s+$", "") end
    return s
end

local function unpackVec3(v)
    if type(v) ~= "table" then return nil end
    local x = v.X or v.x or v[1]
    local y = v.Y or v.y or v[2]
    local z = v.Z or v.z or v[3]
    if not (finite(x) and finite(y) and finite(z)) then return nil end
    return x, y, z
end

local function vec3All(v)
    if type(v) ~= "table" then return nil end
    local x, y, z = v[1], v[2], v[3]
    if not (finite(x) and finite(y) and finite(z)) then return nil end
    return x, y, z
end

-- Older releases already contain the ordered hill markers. Key the
-- compatibility data by their entire layout (millimetres), so another
-- conversion of the same source on a shifted canvas cannot borrow it.
function NativeSpatial.layoutKey(level)
    if level.game ~= "halo2" or type(level.name) ~= "string" then return nil end
    local count, hash = 0, 2166136261
    for _, m in ipairs(level.markers or {}) do
        if m.type == "hill" then
            local x, y, z = unpackVec3(m.pos)
            if not x then return nil end
            local xyz = pack("<i4i4i4", math.floor(x*10 + .5), math.floor(y*10 + .5), math.floor(z*10 + .5))
            for i = 1, #xyz do hash = ((hash ~ xyz:byte(i)) * 16777619) & 0xffffffff end
            count = count + 1
        end
    end
    if count > 0 then return string.format("%s/%d/%08x", level.name, count, hash) end
end

local function legacyPlaces(level, catalog)
    local key = NativeSpatial.layoutKey(level)
    local rows = key and catalog[key]
    if not rows then return nil end
    local set = { names = {}, labels = {}, volumes = {}, territories = {} }
    for i, row in ipairs(rows) do
        set.names[i] = i
        set.labels[i] = { en = row[7], ["es-419"] = row[8] }
        set.territories[i] = { key = i, markers = { row }, radius = row[4], below = row[5], above = row[6] }
    end
    return set
end

-- Imported keys are scoped to their map. Send only resolved labels and
-- absolute geometry, once per world, independently of script triggers.
function NativeSpatial.locations(level, scenario, catalog)
    local set = level.blam and level.blam.named_locations
    if set == nil and catalog then set = legacyPlaces(level, catalog) end
    if not set then return "" end
    if #set.volumes == 0 and #(set.territories or {}) == 0 then return "" end
    assert(type(scenario) == "string" and scenario:match("^[%w_]+$") and #scenario < 32)
    local lines = { scenario:upper() }
    local ox, oy, oz = unpackVec3((level.canvas and level.canvas.origin) or level.origin or { 0, 0, 0 })
    local known = {}
    for i, key in ipairs(set.names) do
        assert(i <= 255)
        known[key] = true
    end
    local function label(s)
        assert(type(s) == "string" and s:find("%S") and #s < 128 and not s:find("%c"))
        return s
    end
    local function add(key, points, height, sink, radius)
        assert(known[key] and key ~= "" and #lines < 1 + 128 * 3)
        local text = set.labels[key]
        assert(finite(height) and finite(sink))
        local xy, low, high = {}, math.huge, -math.huge
        for _, p in ipairs(points) do
            local x, y, z = unpackVec3(p)
            xy[#xy + 1] = string.format("%.9g %.9g", ox + x, oy + y)
            low, high = math.min(low, z), math.max(high, z)
        end
        lines[#lines + 1] = string.format("%d %.9g %.9g %.9g ", #points, radius, oz + low - sink,
            oz + high + height) .. table.concat(xy, " ")
        lines[#lines + 1] = label(text.en)
        lines[#lines + 1] = label(text["es-419"] or text.en)
    end
    for _, v in ipairs(set.volumes) do
        assert(#v.points >= 3 and #v.points <= 32)
        add(v.key, v.points, v.height, v.sink, 0)
    end
    for _, t in ipairs(set.territories or {}) do
        assert(finite(t.radius) and t.radius > 0)
        add(t.key, { t.markers[1] }, t.above, t.below, t.radius)
    end
    return table.concat(lines, "\n")
end

local function resolveZoneGraph(level)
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

local function resolveClusterGraph(level)
    if type(level) ~= "table" then return nil end
    if type(level.cluster_graph) == "table" then return level.cluster_graph end
    if type(level.clusters) == "table" and (type(level.clusters.clusters) == "table"
        or type(level.clusters.weather_polyhedra) == "table") then
        return level.clusters
    end
    return nil
end

local function computeBspMask(zone)
    local seen = {}
    if type(zone.bsp_indices) == "table" then
        for _, idx in ipairs(zone.bsp_indices) do
            if finite(idx) and idx >= 0 and idx < 32 and math.floor(idx) == idx then
                seen[idx] = true
            end
        end
    end
    if finite(zone.bsp_mask) and zone.bsp_mask > 0 then
        local rem = math.floor(zone.bsp_mask)
        local b = 0
        while rem > 0 and b < 32 do
            if (rem % 2) == 1 then seen[b] = true end
            rem = math.floor(rem / 2)
            b = b + 1
        end
    end
    local mask = 0
    for b in pairs(seen) do
        mask = mask + (2 ^ b)
    end
    return math.floor(mask)
end

local function zoneExists(list, target)
    if target == nil then return false end
    for i, z in ipairs(list) do
        if type(z) == "table" then
            local idx = (z.index ~= nil) and math.floor(tonumber(z.index)) or i
            if idx == target then return true end
        end
    end
    return false
end

local function appendSortedKeys(dst, srcMap)
    for _, line in ipairs(srcMap) do
        dst[#dst + 1] = line
    end
end

-- Optional trailing arguments to spatial_set leave the text format intact.
-- Older DLLs ignore them. A missing height is nil, since translating the
-- map can put an enabled floor or ceiling exactly at zero.
local function flightLimits(level)
    local limits = level.game == "halo2" and level.flight_limits
    if type(limits) ~= "table" then return end
    local lo = finite(limits.floor) and limits.floor or nil
    local hi = finite(limits.ceiling) and limits.ceiling or nil
    if lo and hi and lo >= hi then return end
    local x, y, z = vec3All(limits.center)
    local r = x and finite(limits.radius) and limits.radius > 0 and limits.radius or nil
    if lo or hi or r then return { lo, hi, r, x, y, z } end
end

--- Serializes `level` into the `mjolnir-spatial 1` text payload plus slot metadata.
--- Returns `{ text, volMeta, wpolyMeta, flight, hasAny }`.
function NativeSpatial.serialize(level, scenarioCode, killFloorFn, activeZone)
    local volMeta = {}
    local wpolyMeta = {}
    if type(level) ~= "table" then
        return { text = "mjolnir-spatial 1\nend\n", volMeta = volMeta, wpolyMeta = wpolyMeta, hasAny = false }
    end

    local lines = { "mjolnir-spatial 1" }
    local hasAny = false

    local ox, oy, oz = unpackVec3(type(level.canvas) == "table" and level.canvas.origin or level.origin)
    if ox then
        lines[#lines + 1] = string.format("origin %.6g %.6g %.6g", ox, oy, oz)
    end

    local floorZ = type(killFloorFn) == "function" and killFloorFn(scenarioCode, level) or level.kill_floor
    if finite(floorZ) then
        lines[#lines + 1] = string.format("floor %.6g", floorZ)
        hasAny = true
    end

    -- Zone sets & seams (clamped to SPATIAL_MAX_ZONES=32, SPATIAL_MAX_SEAMS=128)
    local zgraph = resolveZoneGraph(level)
    if zgraph and type(zgraph.zone_sets) == "table" and #zgraph.zone_sets > 0 then
        local initZone = finite(activeZone) and math.floor(activeZone) or nil
        if initZone == nil or not zoneExists(zgraph.zone_sets, initZone) then
            local gInit = finite(zgraph.initial_zone_set) and math.floor(zgraph.initial_zone_set) or nil
            if gInit ~= nil and zoneExists(zgraph.zone_sets, gInit) then
                initZone = gInit
            else
                local first = zgraph.zone_sets[1]
                initZone = (type(first) == "table" and first.index ~= nil) and math.floor(tonumber(first.index)) or 1
            end
        end
        lines[#lines + 1] = string.format("init_zone %d", initZone)
        hasAny = true

        local zCount = 0
        for i, z in ipairs(zgraph.zone_sets) do
            if type(z) == "table" and zCount < 32 then
                local idx = (z.index ~= nil) and math.floor(tonumber(z.index)) or i
                lines[#lines + 1] = string.format("zone %d %u", idx, computeBspMask(z))
                zCount = zCount + 1
            end
        end

        if type(zgraph.seams) == "table" then
            local sCount = 0
            for i, s in ipairs(zgraph.seams) do
                if type(s) == "table" and sCount < 128 then
                    local bmin = s.bounds_min_cm or s.bounds_min
                    local bmax = s.bounds_max_cm or s.bounds_max
                    local mnX, mnY, mnZ = vec3All(bmin)
                    local mxX, mxY, mxZ = vec3All(bmax)
                    if mnX and mxX and finite(s.from_zone) and finite(s.to_zone) then
                        local idx = finite(s.index) and math.floor(s.index) or i
                        local bidir = (s.bidirectional == true or s.bidirectional == 1) and 1 or 0
                        local hyst = 0
                        if finite(s.hysteresis_cm) and s.hysteresis_cm > 0 then
                            hyst = s.hysteresis_cm
                        elseif finite(s.hysteresis) and s.hysteresis > 0 then
                            hyst = s.hysteresis
                        elseif finite(s.hysteresis_wu) and s.hysteresis_wu > 0 then
                            hyst = s.hysteresis_wu * NativeSpatial.CM_PER_WU
                        end
                        lines[#lines + 1] = string.format(
                            "seam %d %d %d %d %.6g %.6g %.6g %.6g %.6g %.6g %.6g",
                            idx, math.floor(s.from_zone), math.floor(s.to_zone), bidir, hyst,
                            mnX, mnY, mnZ, mxX, mxY, mxZ
                        )
                        sCount = sCount + 1
                    end
                end
            end
        end
    end

    -- Volumes: merge kill_volumes + trigger_volumes matching Triggers.snapshotFrom order & indexing.
    local vols = {}
    local seenVols = {}
    for listKind, list in ipairs({ level.kill_volumes, level.trigger_volumes }) do
        local isTrigList = (listKind == 2)
        if type(list) == "table" then
            for _, v in ipairs(list) do
                if type(v) == "table" then
                    local name = cleanName(v.name)
                    local key = foldName(name)
                    local existingSlot = (key ~= "") and seenVols[key] or nil
                    if existingSlot ~= nil then
                        if isTrigList then
                            vols[existingSlot + 1].isTrigger = true
                        end
                    elseif #vols < 256 then
                        local slot = #vols
                        if key ~= "" then seenVols[key] = slot end
                        vols[#vols + 1] = {
                            src = v,
                            slot = slot,
                            name = name,
                            folded = key,
                            isTrigger = isTrigList,
                        }
                    end
                end
            end
        end
    end

    local usedIdx = {}
    for _, item in ipairs(vols) do
        local nIdx = tonumber(item.src.index)
        if nIdx ~= nil then usedIdx[math.floor(nIdx)] = true end
    end
    local nextFree = 0
    local assignedExplicit = {}
    for idx1, item in ipairs(vols) do
        local v = item.src
        local volIndex = tonumber(v.index)
        if volIndex ~= nil then
            volIndex = math.floor(volIndex)
            if assignedExplicit[volIndex] then
                while usedIdx[nextFree] do nextFree = nextFree + 1 end
                volIndex = nextFree
                usedIdx[volIndex] = true
            else
                assignedExplicit[volIndex] = true
            end
        else
            while usedIdx[nextFree] do nextFree = nextFree + 1 end
            volIndex = nextFree
            usedIdx[volIndex] = true
        end

        local name = (item.name ~= "") and item.name or ("vol_" .. tostring(idx1 - 1))
        local folded = foldName(name)
        local flags = 0
        if v.is_kill == true then flags = flags + VOL_KILL end
        if v.is_safe == true or v.safe_boundary == true then flags = flags + VOL_SAFE end
        if v.soft_kill == true then flags = flags + VOL_SOFT_KILL end
        if v.kill_enabled ~= false then flags = flags + VOL_KILL_ENABLED end
        if item.isTrigger then flags = flags + VOL_TRIGGER end
        if v.safe_boundary == true then flags = flags + VOL_SAFE_BOUNDARY end

        local shape = v.shape or "box"
        local vx, vy, vz = vec3All(v.pos)
        local line = nil
        if vx then
            if shape == "sphere" then
                local r = tonumber(v.radius) or 0
                if finite(r) and r > 0 then
                    line = string.format("vol %d %d 1 %.6g %.6g %.6g %.6g %s",
                        volIndex, flags, vx, vy, vz, r, name)
                end
            elseif shape == "cylinder" then
                local r = tonumber(v.radius) or 0
                local top = tonumber(v.top) or 0
                local bot = tonumber(v.bottom) or 0
                if finite(r) and r > 0 and finite(top) and finite(bot) then
                    line = string.format("vol %d %d 2 %.6g %.6g %.6g %.6g %.6g %.6g %s",
                        volIndex, flags, vx, vy, vz, r, top, bot, name)
                end
            else
                local fx, fy, fz = vec3All(v.forward)
                local lx, ly, lz = vec3All(v.left)
                local ux, uy, uz = vec3All(v.up)
                local ex, ey, ez = vec3All(v.extents)
                if fx and lx and ux and ex then
                    line = string.format(
                        "vol %d %d 0 %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %s",
                        volIndex, flags, vx, vy, vz, fx, fy, fz, lx, ly, lz, ux, uy, uz, ex, ey, ez, name
                    )
                end
            end
        end

        if line then
            local slot = #volMeta
            lines[#lines + 1] = line
            volMeta[slot + 1] = {
                slot = slot,
                index = volIndex,
                name = name,
                folded = folded,
                is_kill = v.is_kill == true,
                is_safe = v.is_safe == true,
                kill_enabled = (v.kill_enabled ~= false),
            }
            hasAny = true
        end
    end

    -- Soft ceilings (shared plane budget 4096 + triangle-soup budget 2048)
    local planesBudget = 4096
    local trisBudget = 2048
    if type(level.soft_ceilings) == "table" then
        local cCount = 0
        for _, c in ipairs(level.soft_ceilings) do
            if type(c) == "table" and cCount < 64 then
                local kname = tostring(c.kind or "")
                local kind = (kname == "soft_kill") and 1 or ((kname == "slip_surface") and 2 or 0)
                local cname = cleanName(c.name)
                local rawTris = type(c.triangles) == "table" and c.triangles or nil
                local hasTris = rawTris ~= nil and #rawTris > 0
                local emitted = false
                if hasTris and trisBudget >= #rawTris then
                    local validTris = {}
                    for _, tr in ipairs(rawTris) do
                        local ok = type(tr) == "table" and #tr >= 13
                        if ok then
                            for k = 1, 13 do
                                if not finite(tr[k]) then
                                    ok = false
                                    break
                                end
                            end
                        end
                        if ok then
                            validTris[#validTris + 1] = string.format(
                                "tri %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g %.6g",
                                tr[1], tr[2], tr[3], tr[4], tr[5], tr[6],
                                tr[7], tr[8], tr[9], tr[10], tr[11], tr[12], tr[13]
                            )
                        else
                            validTris = nil
                            break
                        end
                    end
                    if validTris then
                        lines[#lines + 1] = string.format("ceiling %d 0 %s", kind, cname)
                        appendSortedKeys(lines, validTris)
                        trisBudget = trisBudget - #validTris
                        cCount = cCount + 1
                        hasAny = true
                        emitted = true
                    end
                end
                if not hasTris and not emitted and type(c.planes) == "table" and #c.planes > 0 and planesBudget >= #c.planes then
                    local validPlanes = {}
                    for _, q in ipairs(c.planes) do
                        if type(q) == "table" and finite(q[1]) and finite(q[2]) and finite(q[3]) and finite(q[4]) then
                            validPlanes[#validPlanes + 1] = string.format("plane %.6g %.6g %.6g %.6g", q[1], q[2], q[3], q[4])
                        else
                            validPlanes = nil
                            break
                        end
                    end
                    if validPlanes then
                        lines[#lines + 1] = string.format("ceiling %d %d %s", kind, #validPlanes, cname)
                        appendSortedKeys(lines, validPlanes)
                        planesBudget = planesBudget - #validPlanes
                        cCount = cCount + 1
                        hasAny = true
                    end
                end
            end
        end
    end

    -- Clusters & weather polyhedra
    local cgraph = resolveClusterGraph(level)
    if cgraph then
        if type(cgraph.clusters) == "table" then
            local clCount = 0
            for i, c in ipairs(cgraph.clusters) do
                if type(c) == "table" and clCount < 512 then
                    local mnX, mnY, mnZ = vec3All(c.bounds_min)
                    local mxX, mxY, mxZ = vec3All(c.bounds_max)
                    if mnX and mxX then
                        local idx = (c.index ~= nil) and math.floor(tonumber(c.index)) or i
                        local bsp = (c.bsp_index ~= nil) and math.floor(tonumber(c.bsp_index)) or -1
                        lines[#lines + 1] = string.format(
                            "cluster %d %d %.6g %.6g %.6g %.6g %.6g %.6g",
                            idx, bsp, mnX, mnY, mnZ, mxX, mxY, mxZ
                        )
                        clCount = clCount + 1
                        hasAny = true
                    end
                end
            end
        end

        if type(cgraph.weather_polyhedra) == "table" then
            local wpCount = 0
            for _, p in ipairs(cgraph.weather_polyhedra) do
                if type(p) == "table" and type(p.planes) == "table" and #p.planes > 0
                    and wpCount < 64 and planesBudget >= #p.planes then
                    local validPlanes = {}
                    for _, q in ipairs(p.planes) do
                        if type(q) == "table" and finite(q[1]) and finite(q[2]) and finite(q[3]) and finite(q[4]) then
                            validPlanes[#validPlanes + 1] = string.format("plane %.6g %.6g %.6g %.6g", q[1], q[2], q[3], q[4])
                        else
                            validPlanes = nil
                            break
                        end
                    end
                    if validPlanes then
                        wpCount = wpCount + 1
                        wpolyMeta[wpCount] = p
                        local bsp = (p.bsp_index ~= nil) and math.floor(tonumber(p.bsp_index)) or -1
                        local mnX, mnY, mnZ = vec3All(p.bounds_min)
                        local mxX, mxY, mxZ = vec3All(p.bounds_max)
                        local hasB = (mnX and mxX) and 1 or 0
                        if not hasB or hasB == 0 then
                            mnX, mnY, mnZ, mxX, mxY, mxZ = 0, 0, 0, 0, 0, 0
                        end
                        lines[#lines + 1] = string.format(
                            "wpoly %d %d %d %.6g %.6g %.6g %.6g %.6g %.6g %d",
                            wpCount, bsp, hasB, mnX, mnY, mnZ, mxX, mxY, mxZ, #validPlanes
                        )
                        appendSortedKeys(lines, validPlanes)
                        planesBudget = planesBudget - #validPlanes
                        hasAny = true
                    end
                end
            end
        end
    end

    lines[#lines + 1] = "end\n"
    local flight = flightLimits(level)
    return {
        text = table.concat(lines, "\n"),
        volMeta = volMeta,
        wpolyMeta = wpolyMeta,
        flight = flight,
        hasAny = hasAny or flight ~= nil,
    }
end

--- Decodes the little-endian binary payload emitted by `spatial_pack`.
function NativeSpatial.decode(packed)
    if type(packed) ~= "string" or #packed < NativeSpatial.HEADER_BYTES + NativeSpatial.SEATS * 4 then
        return nil, "truncated spatial payload"
    end
    local ver, flags, gen, tick, softRemDs, activeZone, activeBspMask, clusterIdx, clusterBsp,
        weatherMasked, wpolyIdx, evCount, occCount, pos = unpack(NativeSpatial.HEADER_FORM, packed)
    if ver ~= NativeSpatial.VERSION then
        return nil, "spatial version mismatch: " .. tostring(ver)
    end
    local expectedLen = NativeSpatial.HEADER_BYTES + NativeSpatial.SEATS * 4 + evCount * 8 + occCount * 4
    if #packed ~= expectedLen then
        return nil, string.format("spatial size %d ~= expected %d", #packed, expectedLen)
    end

    local seatUnits = {}
    for s = 0, NativeSpatial.SEATS - 1 do
        seatUnits[s], pos = unpack(NativeSpatial.U32_FORM, packed, pos)
    end

    local events = {}
    for i = 1, evCount do
        local slot, kind, seat, unit
        slot, kind, seat, unit, pos = unpack(NativeSpatial.EVENT_FORM, packed, pos)
        events[i] = { slot = slot, kind = kind, seat = seat, unit = unit }
    end

    local occBySlot = {}
    for _ = 1, occCount do
        local slot, mask
        slot, mask, pos = unpack(NativeSpatial.OCC_FORM, packed, pos)
        occBySlot[slot] = mask
    end

    return {
        generation = gen,
        tick = tick,
        hasZone = bit(flags, 1),
        activeZone = activeZone,
        activeBspMask = activeBspMask,
        hasCluster = bit(flags, 2),
        clusterIdx = clusterIdx,
        hasClusterBsp = bit(flags, 4),
        clusterBsp = clusterBsp,
        weatherMasked = bit(flags, 8) or (weatherMasked ~= 0),
        hasWpoly = bit(flags, 16),
        wpolyIdx = wpolyIdx,
        softKillRemaining = (softRemDs and softRemDs > 0) and (softRemDs / 10.0) or nil,
        seatUnits = seatUnits,
        events = events,
        occBySlot = occBySlot,
    }
end

--- Reconstructs `Triggers.snapshot()` output from decoded binary state & metadata.
function NativeSpatial.buildTriggersSnapshot(decoded, volMeta, overrides)
    local out = {}
    if type(decoded) ~= "table" or type(volMeta) ~= "table" then return out end
    local seatUnits = decoded.seatUnits or {}
    local occBySlot = decoded.occBySlot or {}
    local ovs = type(overrides) == "table" and overrides or nil

    for _, m in ipairs(volMeta) do
        local mask = occBySlot[m.slot] or 0
        local occ = {}
        local seen = {}
        if mask ~= 0 then
            for s = 0, NativeSpatial.SEATS - 1 do
                if bit(mask, 2 ^ s) then
                    local h = seatUnits[s]
                    if not h or h == 0 then h = s + 1 end
                    if not seen[h] then
                        seen[h] = true
                        occ[#occ + 1] = h
                    end
                end
            end
            table.sort(occ)
        end
        local ov = ovs and ovs[m.folded]
        local killEnabled
        if ov ~= nil then
            killEnabled = ov
        else
            killEnabled = m.kill_enabled
        end
        out[#out + 1] = {
            index = m.index,
            name = m.name,
            is_kill = m.is_kill == true,
            is_safe = m.is_safe == true,
            kill_enabled = killEnabled,
            occupant_handles = occ,
        }
    end
    return out
end

--- Reconstructs `Triggers.stepTransitions` events from decoded binary edge events.
function NativeSpatial.buildTriggerEvents(decoded, volMeta)
    local out = {}
    if type(decoded) ~= "table" or type(decoded.events) ~= "table" or type(volMeta) ~= "table" then
        return out
    end
    for _, ev in ipairs(decoded.events) do
        local m = volMeta[ev.slot + 1]
        if m then
            out[#out + 1] = {
                kind = (ev.kind == 2) and "exit" or "enter",
                volume = m.name,
                folded = m.folded,
                handle = (ev.unit and ev.unit ~= 0) and ev.unit or (ev.seat + 1),
            }
        end
    end
    return out
end

--- Creates a runtime bridge bound to `dllDir` (`MJOLNIRLobby\native\`).
function NativeSpatial.new(dllDir, loadlib, log, catalog)
    local self = {}
    local dll = dllDir and (dllDir .. "mjolnir_lobby.dll") or nil
    local fnSet, fnClear, fnOverride, fnSetZone, fnPoll, fnQuery
    local fnLocations
    local loaded
    local said = {}

    local st = {
        world = nil,
        level = nil,
        scenario = nil,
        isHost = nil,
        synced = false,
        failed = false,
        hasAny = false,
        active = false,
        lastGen = 0,
        volMeta = {},
        wpolyMeta = {},
        decoded = nil,
        pendingEvents = {},
    }

    local function sayOnce(why)
        if not log then return end
        local k = tostring(why)
        if not said[k] then
            said[k] = true
            log("native spatial: " .. k .. "; using Lua fallback")
        end
    end

    local function ensureLoaded()
        if loaded ~= nil then return loaded end
        loaded = false
        if not dll or type(loadlib) ~= "function" then
            sayOnce("missing dllDir or package.loadlib")
            return false
        end
        local s, err = loadlib(dll, "mjolnir_spatial_set")
        if not s then
            sayOnce("DLL has no mjolnir_spatial_set (" .. tostring(err) .. ")")
            return false
        end
        fnSet = s
        fnClear = loadlib(dll, "mjolnir_spatial_clear")
        fnOverride = loadlib(dll, "mjolnir_spatial_override")
        fnSetZone = loadlib(dll, "mjolnir_spatial_set_zone")
        fnPoll = loadlib(dll, "mjolnir_spatial_poll")
        fnQuery = loadlib(dll, "mjolnir_spatial_query_point")
        fnLocations = loadlib(dll, "mjolnir_locations_set")
        if not (fnClear and fnOverride and fnSetZone and fnPoll and fnQuery) then
            sayOnce("DLL missing one or more mjolnir_spatial_* exports")
            return false
        end
        loaded = true
        return true
    end

    function self.clear()
        st.world = nil
        st.level = nil
        st.scenario = nil
        st.isHost = nil
        st.synced = false
        st.failed = false
        st.hasAny = false
        st.active = false
        st.lastGen = 0
        st.volMeta = {}
        st.wpolyMeta = {}
        st.decoded = nil
        st.pendingEvents = {}
        if loaded and fnClear then pcall(fnClear) end
        if loaded and fnLocations then pcall(fnLocations, "") end
    end

    --- Syncs spatial data to native ONCE per (worldAddr, level, scenarioCode, isHost).
    function self.sync(worldAddr, level, scenarioCode, isHost, killFloorFn, activeZone)
        if not worldAddr or not level then
            if st.synced then self.clear() end
            return false
        end
        local hostFlag = isHost == true
        if st.synced and st.world == worldAddr and st.level == level
            and st.scenario == scenarioCode and st.isHost == hostFlag then
            return not st.failed
        end
        if not ensureLoaded() then return false end

        -- Optional export so a rolling upgrade leaves gameplay volumes intact.
        if fnLocations then
            local valid, text = pcall(NativeSpatial.locations, level, scenarioCode, catalog)
            local ok, accepted = pcall(fnLocations, valid and text or "")
            if not ok then pcall(fnLocations, "") end
            if log and not (valid and ok and accepted) then
                log("native spatial: skipped invalid named locations for " .. tostring(scenarioCode))
            end
        end
        local ser = NativeSpatial.serialize(level, scenarioCode, killFloorFn, activeZone)
        st.world = worldAddr
        st.level = level
        st.scenario = scenarioCode
        st.isHost = hostFlag
        st.volMeta = ser.volMeta
        st.wpolyMeta = ser.wpolyMeta
        st.hasAny = ser.hasAny
        st.lastGen = 0
        st.decoded = nil
        st.pendingEvents = {}
        st.active = false
        st.failed = false

        if not ser.hasAny then
            st.synced = true
            pcall(fnClear)
            return true
        end

        local ok, res, info
        if ser.flight then
            ok, res, info = pcall(fnSet, ser.text, hostFlag, table.unpack(ser.flight, 1, 6))
        else
            ok, res, info = pcall(fnSet, ser.text, hostFlag)
        end
        if ok and res == true then
            st.synced = true
            st.failed = false
            if log then log("native spatial: uploaded " .. tostring(info)) end
            return true
        end
        -- Latch sync as attempted for this (world, level, scenario, host) so a permanent
        -- upload error falls back cleanly instead of re-serializing every 250 ms.
        st.synced = true
        st.failed = true
        st.hasAny = false
        sayOnce("upload failed: " .. tostring(info or res))
        return false
    end

    --- Polls simulation state in ~0.5 us. Only decodes on generation change / new events.
    function self.poll()
        if not (st.synced and st.hasAny and loaded and fnPoll) then
            st.active = false
            return false
        end
        local ok, flag, val, payload = pcall(fnPoll, st.lastGen)
        if not ok or flag == nil then
            st.active = false
            return false
        end
        if flag == false then
            st.active = true
            st.lastGen = tonumber(val) or st.lastGen
            return true
        end
        local decoded, err = NativeSpatial.decode(payload)
        if not decoded then
            st.active = false
            sayOnce("decode failed: " .. tostring(err))
            return false
        end
        st.active = true
        st.lastGen = decoded.generation
        st.decoded = decoded
        if #decoded.events > 0 then
            local evs = NativeSpatial.buildTriggerEvents(decoded, st.volMeta)
            for _, ev in ipairs(evs) do
                if #st.pendingEvents < 256 then
                    st.pendingEvents[#st.pendingEvents + 1] = ev
                end
            end
        end
        return true
    end

    function self.active()
        return st.active == true and st.decoded ~= nil
    end

    function self.state()
        local d = st.decoded
        if not (st.active and d) then return nil end
        return {
            generation = d.generation,
            tick = d.tick,
            hasZone = d.hasZone,
            activeZone = d.activeZone,
            activeBspMask = d.activeBspMask,
            hasCluster = d.hasCluster,
            clusterIdx = d.hasCluster and d.clusterIdx or nil,
            clusterBsp = (d.hasCluster and d.hasClusterBsp) and d.clusterBsp or nil,
            weatherMasked = d.weatherMasked,
            wpoly = (d.hasWpoly and st.wpolyMeta[d.wpolyIdx]) or nil,
            softKillRemaining = d.softKillRemaining,
        }
    end

    function self.triggersSnapshot(overrides)
        if not (st.active and st.decoded) then return nil end
        return NativeSpatial.buildTriggersSnapshot(st.decoded, st.volMeta, overrides)
    end

    function self.drainEvents()
        local evs = st.pendingEvents
        st.pendingEvents = {}
        return evs
    end

    function self.override(folded, enabled)
        if loaded and fnOverride then
            return pcall(fnOverride, tostring(folded or ""), enabled == true)
        end
        return false
    end

    function self.setZone(zoneIdx)
        if loaded and fnSetZone and finite(zoneIdx) then
            return pcall(fnSetZone, math.floor(zoneIdx))
        end
        return false
    end

    function self.queryPoint(pos, bspMask)
        if not (loaded and fnQuery and st.synced and st.hasAny) then return nil end
        local x, y, z = unpackVec3(pos)
        if not x then return nil end
        local ok, cIdx, cBsp, masked, wpIdx = pcall(fnQuery, x, y, z, tonumber(bspMask) or 0)
        if not ok then return nil end
        return cIdx, cBsp, masked == true, (wpIdx and st.wpolyMeta[wpIdx]) or nil
    end

    return self
end

return NativeSpatial
