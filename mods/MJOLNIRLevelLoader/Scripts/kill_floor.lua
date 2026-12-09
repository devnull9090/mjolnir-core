-- MJOLNIR Level Loader: kill floors (#234)
--
-- Halo CE's pits kill through the engine's falling death. Our multiplayer
-- matches run under Reach's Megalo game engine, which has none (Reach maps
-- use kill volumes), and a converted map carries no kill volumes: on
-- Gephyrophobia a 110 m fall from the bridge lands a player alive on the
-- canyon floor (2026-10-24, flung off the bridge from Blam script).
--
-- A kill floor is a height below which a player dies, as a kill volume
-- spanning the whole map would. The host checks its Spartans twice a second
-- and kills, through a Blam script line (sim_script.lua), any whose biped is below
-- the floor; the death is the engine's own, so respawns, the kill feed and
-- the scores follow as for any death. Floors are per map: the table below,
-- or "kill_floor" (Unreal centimetres) in a level's JSON, which wins.
--
-- Plain helpers (KillFloor.floorFor, KillFloor.below) run under stock Lua in
-- tools/tests/test_kill_floor.lua; nothing touches UE4SS before init.

local KillFloor = {}

--- Floors by map code, in Unreal centimetres. Gephyrophobia: its lowest
--- playable spot is the hill under the bridge at -6192 and the canyon floor
--- is at -7657, so a fall dies a few metres above the floor.
KillFloor.FLOORS = {
    GPH = -7000,
}

--- How long a player stays marked as killed before another kill is sent
--- (the biped may lie below the floor until it is taken away).
KillFloor.RETRY_SECONDS = 3

--- Reach / Halo 4 soft-kill out-of-bounds return-to-battlefield countdown.
KillFloor.SOFT_KILL_SECONDS = 10.0

--- The floor for a map: the level's own "kill_floor" (a number), else the
--- table's, else nil.
function KillFloor.floorFor(code, level)
    if type(level) == "table" and type(level.kill_floor) == "number" then return level.kill_floor end
    if type(code) ~= "string" then return nil end
    return KillFloor.FLOORS[string.upper(code)]
end

--- Whether a height is below a floor (nil floor: never).
function KillFloor.below(z, floor)
    return type(z) == "number" and type(floor) == "number" and z < floor
end

--- Whether a UE point ({X, Y, Z} or {x, y, z}) lies inside an oriented box
--- emitted by gen_ce_level.py `staged_kill_volumes` (relative to `origin`,
--- defaulting to `{0, 0, 0}` as in lifts.lua).
function KillFloor.insideBox(pos, box, origin)
    if type(pos) ~= "table" or type(box) ~= "table" then return false end
    local px = pos.X or pos[1]
    local py = pos.Y or pos[2]
    local pz = pos.Z or pos[3]
    local o, f, l, u, e = box.pos, box.forward, box.left, box.up, box.extents
    if type(px) ~= "number" or type(py) ~= "number" or type(pz) ~= "number" then return false end
    if type(o) ~= "table" or type(f) ~= "table" or type(l) ~= "table" or type(u) ~= "table" or type(e) ~= "table" then
        return false
    end
    local ox = type(origin) == "table" and (origin.X or origin[1]) or 0
    local oy = type(origin) == "table" and (origin.Y or origin[2]) or 0
    local oz = type(origin) == "table" and (origin.Z or origin[3]) or 0
    local dx, dy, dz = px - (o[1] + ox), py - (o[2] + oy), pz - (o[3] + oz)
    local pf = dx * f[1] + dy * f[2] + dz * f[3]
    local pl = dx * l[1] + dy * l[2] + dz * l[3]
    local pu = dx * u[1] + dy * u[2] + dz * u[3]
    return pf >= 0 and pf <= e[1] and pl >= 0 and pl <= e[2] and pu >= 0 and pu <= e[3]
end

--- Whether a UE point lies inside any staged kill/safe volume (`box`, `cylinder`, `sphere`).
function KillFloor.insideVolume(pos, vol, origin)
    if type(pos) ~= "table" or type(vol) ~= "table" then return false end
    local shape = vol.shape or "box"
    if shape == "box" then
        return KillFloor.insideBox(pos, vol, origin)
    end
    local px = pos.X or pos[1]
    local py = pos.Y or pos[2]
    local pz = pos.Z or pos[3]
    local o = vol.pos
    if type(px) ~= "number" or type(py) ~= "number" or type(pz) ~= "number" or type(o) ~= "table" then
        return false
    end
    local ox = type(origin) == "table" and (origin.X or origin[1]) or 0
    local oy = type(origin) == "table" and (origin.Y or origin[2]) or 0
    local oz = type(origin) == "table" and (origin.Z or origin[3]) or 0
    local dx, dy, dz = px - (o[1] + ox), py - (o[2] + oy), pz - (o[3] + oz)
    local r = tonumber(vol.radius) or 0
    if r <= 0 then return false end
    if shape == "sphere" then
        return (dx * dx + dy * dy + dz * dz) <= (r * r)
    elseif shape == "cylinder" then
        local top = tonumber(vol.top) or 0
        local bot = tonumber(vol.bottom) or 0
        return (dx * dx + dy * dy) <= (r * r) and dz >= -bot and dz <= top
    end
    return false
end

--- Whether `level` defines safe volumes (`is_safe` / `safe_boundary`) and whether `pos` lies inside one.
function KillFloor.inSafeVolume(pos, level)
    local vols = type(level) == "table" and level.kill_volumes or nil
    if type(vols) ~= "table" or #vols == 0 then
        return false, false, false
    end
    local origin = type(level) == "table" and type(level.canvas) == "table" and level.canvas.origin or nil
    local hasSafe, insideSafe, hasBoundarySafe = false, false, false
    for _, v in ipairs(vols) do
        if type(v) == "table" and (v.is_safe or v.safe_boundary) then
            hasSafe = true
            if v.safe_boundary then
                hasBoundarySafe = true
            end
            if KillFloor.insideVolume(pos, v, origin) then
                insideSafe = true
            end
        end
    end
    return hasSafe, insideSafe, hasBoundarySafe
end

--- Whether a player position should be killed by either scalar `kill_floor`,
--- staged `kill_volumes`, or leaving an opt-in `safe_boundary` (`safe_boundary = true`).
--- Returns `kill, reason, isSoft`.
function KillFloor.shouldKill(pos, code, level)
    local z = type(pos) == "table" and (pos.Z or pos[3]) or nil
    local floor = KillFloor.floorFor(code, level)
    if KillFloor.below(z, floor) then
        return true, string.format("fell below %d cm", floor), false
    end
    local vols = type(level) == "table" and level.kill_volumes or nil
    if type(vols) ~= "table" or #vols == 0 then
        return false, nil, false
    end
    local origin = type(level) == "table" and type(level.canvas) == "table" and level.canvas.origin or nil
    local _, insideSafe, hasBoundarySafe = KillFloor.inSafeVolume(pos, level)
    if insideSafe then
        return false, nil, false
    end
    for _, v in ipairs(vols) do
        if type(v) == "table" and v.is_kill and v.kill_enabled ~= false and KillFloor.insideVolume(pos, v, origin) then
            return true, "entered kill volume " .. tostring(v.name or ""), v.soft_kill == true
        end
    end
    if hasBoundarySafe then
        return true, "outside safe zone", true
    end
    return false, nil, false
end

local function pointTriDistSq(px, py, pz, tr)
    local ax, ay, az = tr[1], tr[2], tr[3]
    local bx, by, bz = tr[4], tr[5], tr[6]
    local cx, cy, cz = tr[7], tr[8], tr[9]
    local abx, aby, abz = bx - ax, by - ay, bz - az
    local acx, acy, acz = cx - ax, cy - ay, cz - az
    local apx, apy, apz = px - ax, py - ay, pz - az
    local d1 = abx * apx + aby * apy + abz * apz
    local d2 = acx * apx + acy * apy + acz * apz
    local qx, qy, qz
    if d1 <= 0 and d2 <= 0 then
        qx, qy, qz = ax, ay, az
    else
        local bpx, bpy, bpz = px - bx, py - by, pz - bz
        local d3 = abx * bpx + aby * bpy + abz * bpz
        local d4 = acx * bpx + acy * bpy + acz * bpz
        if d3 >= 0 and d4 <= d3 then
            qx, qy, qz = bx, by, bz
        else
            local vc = d1 * d4 - d3 * d2
            if vc <= 0 and d1 >= 0 and d3 <= 0 and (d1 - d3) > 0 then
                local v = d1 / (d1 - d3)
                qx, qy, qz = ax + v * abx, ay + v * aby, az + v * abz
            else
                local cpx, cpy, cpz = px - cx, py - cy, pz - cz
                local d5 = abx * cpx + aby * cpy + abz * cpz
                local d6 = acx * cpx + acy * cpy + acz * cpz
                if d6 >= 0 and d5 <= d6 then
                    qx, qy, qz = cx, cy, cz
                else
                    local vb = d5 * d2 - d1 * d6
                    if vb <= 0 and d2 >= 0 and d6 <= 0 and (d2 - d6) > 0 then
                        local w = d2 / (d2 - d6)
                        qx, qy, qz = ax + w * acx, ay + w * acy, az + w * acz
                    else
                        local va = d3 * d6 - d5 * d4
                        local edge = (d4 - d3) + (d5 - d6)
                        if va <= 0 and (d4 - d3) >= 0 and (d5 - d6) >= 0 and edge > 0 then
                            local w = (d4 - d3) / edge
                            qx, qy, qz = bx + w * (cx - bx), by + w * (cy - by), bz + w * (cz - bz)
                        else
                            local denom = 1.0 / (va + vb + vc)
                            local v = vb * denom
                            local w = vc * denom
                            qx, qy, qz = ax + abx * v + acx * w, ay + aby * v + acy * w, az + abz * v + acz * w
                        end
                    end
                end
            end
        end
    end
    local dx, dy, dz = px - qx, py - qy, pz - qz
    return dx * dx + dy * dy + dz * dz
end

local function ceilingNormal(nx, ny, nz, kind)
    if kind == "slip_surface" then
        local gx, gy, gz = nz * nx, nz * ny, nz * nz - 1.0
        local glen = math.sqrt(gx * gx + gy * gy + gz * gz)
        if glen > 1e-3 then
            local bx = 0.65 * nx + 0.35 * (gx / glen)
            local by = 0.65 * ny + 0.35 * (gy / glen)
            local bz = 0.65 * nz + 0.35 * (gz / glen)
            local blen = math.sqrt(bx * bx + by * by + bz * bz)
            if blen > 1e-4 then
                return bx / blen, by / blen, bz / blen
            end
        end
    end
    return nx, ny, nz
end

--- Evaluate `level.soft_ceilings` against `pos` (UE cm). Supports triangle-soup
--- barriers (`triangles`) as well as convex half-space `planes`.
--- Returns `kind, name, pushVec` pushing along `+n` across the shallowest plane.
function KillFloor.checkSoftCeilings(pos, level)
    local ceilings = type(level) == "table" and level.soft_ceilings or nil
    if type(pos) ~= "table" or type(ceilings) ~= "table" or #ceilings == 0 then
        return nil, nil, nil
    end
    local px = pos.X or pos[1]
    local py = pos.Y or pos[2]
    local pz = pos.Z or pos[3]
    if type(px) ~= "number" or type(py) ~= "number" or type(pz) ~= "number" then
        return nil, nil, nil
    end
    local origin = type(level) == "table" and type(level.canvas) == "table" and level.canvas.origin or nil
    local ox = type(origin) == "table" and (origin.X or origin[1]) or 0
    local oy = type(origin) == "table" and (origin.Y or origin[2]) or 0
    local oz = type(origin) == "table" and (origin.Z or origin[3]) or 0
    local rx, ry, rz = px - ox, py - oy, pz - oz

    for _, c in ipairs(ceilings) do
        local kind = tostring((type(c) == "table" and c.kind) or "soft_ceiling")
        local tris = type(c) == "table" and c.triangles or nil
        if type(tris) == "table" and #tris > 0 then
            local bestDist, bestTri = nil, nil
            for _, tr in ipairs(tris) do
                if type(tr) == "table" and #tr >= 13 then
                    local nx, ny, nz, d = tr[10], tr[11], tr[12], tr[13]
                    local sd = nx * rx + ny * ry + nz * rz - d
                    if sd <= 0.0 and sd >= -300.0 then
                        local qx, qy, qz = rx - nx * sd, ry - ny * sd, rz - nz * sd
                        if pointTriDistSq(qx, qy, qz, tr) <= 3600.0 then
                            if not bestDist or sd > bestDist then
                                bestDist, bestTri = sd, tr
                            end
                        end
                    end
                end
            end
            if bestTri then
                local push = math.max(0.0, math.min(-bestDist + 2.0, 150.0))
                local pnx, pny, pnz = ceilingNormal(bestTri[10], bestTri[11], bestTri[12], kind)
                return kind, tostring(c.name or ""), { pnx * push, pny * push, pnz * push }
            end
        else
            local planes = type(c) == "table" and c.planes or nil
            if type(planes) == "table" and #planes > 0 then
                local allBlocked, bestDist, bestPlane = true, nil, nil
                for _, q in ipairs(planes) do
                    if type(q) == "table" and #q >= 4 then
                        local sd = q[1] * rx + q[2] * ry + q[3] * rz - q[4]
                        if sd > 0 then
                            allBlocked = false
                            break
                        end
                        if not bestDist or sd > bestDist then
                            bestDist, bestPlane = sd, q
                        end
                    else
                        allBlocked = false
                        break
                    end
                end
                if allBlocked and bestPlane then
                    local push = math.max(0.0, math.min(-bestDist + 2.0, 150.0))
                    local pnx, pny, pnz = ceilingNormal(bestPlane[1], bestPlane[2], bestPlane[3], kind)
                    return kind, tostring(c.name or ""), { pnx * push, pny * push, pnz * push }
                end
            end
        end
    end
    return nil, nil, nil
end

local env
local state = { world = nil, seeded = false, watched = false, unitClass = nil, bipeds = {}, killed = {}, softSince = {} }

local SPARTAN = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C"

local function remember(actor)
    local ok, key = pcall(function() return actor:GetAddress() end)
    if ok and key then state.bipeds[key] = actor end
end

--- The Blam player index controlling a biped, or nil. Only a unit a player
--- still controls counts: a body left below the floor must never send
--- (unit_kill (player_get N)), which would kill that player's next spawn.
local function playerOf(actor)
    local index
    pcall(function()
        if state.unitClass == nil and type(StaticFindObject) == "function" then
            state.unitClass = StaticFindObject("/Script/BlamSynchronization.BlamUnitComponent") or false
        end
        local cls = state.unitClass ~= false and state.unitClass or nil
        if not cls then return end
        local unit = actor:GetComponentByClass(cls)
        if not unit:IsControlledByAnyPlayer() then return end
        local datum = unit:GetControllingPlayerDatumIndex()
        if type(datum) == "number" and datum ~= -1 then index = math.floor(datum % 65536) end
    end)
    return index
end

local function newWorld(world)
    state.world = world
    state.seeded = false
    state.unitClass = nil
    state.bipeds = {}
    state.killed = {}
    state.softSince = {}
end

--- MJOLNIRLevelLoader's half-second loop.
function KillFloor.tick()
    if not env then return end
    if env.Spatial and type(env.Spatial.active) == "function" and env.Spatial.active() then
        return
    end
    local world = env.getWorld()
    if not world then return end
    -- Two UE4SS handles on one UObject never compare equal: compare addresses.
    local okA, address = pcall(function() return world:GetAddress() end)
    if not okA then return end
    if address ~= state.world then newWorld(address) end
    local floor = KillFloor.floorFor(env.Current.scenario, env.Current.level)
    local vols = type(env.Current.level) == "table" and env.Current.level.kill_volumes or nil
    local ceils = type(env.Current.level) == "table" and env.Current.level.soft_ceilings or nil
    if (not floor and (type(vols) ~= "table" or #vols == 0) and (type(ceils) ~= "table" or #ceils == 0))
        or not env.isHost() then
        return
    end
    local rawBipeds = nil
    if type(env.getBipeds) == "function" then
        local okB, b = pcall(env.getBipeds)
        if okB and type(b) == "table" then rawBipeds = b end
    end
    if not rawBipeds then
        if not state.watched and type(NotifyOnNewObject) == "function" then
            state.watched = pcall(NotifyOnNewObject, SPARTAN, remember)
        end
        if not state.seeded and type(FindAllOf) == "function" then
            state.seeded = true
            for _, actor in ipairs(FindAllOf("BP_SpartansBipedActor_C") or {}) do remember(actor) end
        end
        rawBipeds = state.bipeds
    end
    local now = os.clock()
    for key, actor in pairs(rawBipeds) do
        if not (actor and actor:IsValid()) then
            if rawBipeds == state.bipeds then state.bipeds[key] = nil end
            state.softSince[key] = nil
        else
            local okL, at = pcall(function() return actor:K2_GetActorLocation() end)
            if okL and at then
                local kill, reason, isSoft = KillFloor.shouldKill(at, env.Current.scenario, env.Current.level)
                local _, insideSafe = KillFloor.inSafeVolume(at, env.Current.level)
                local scKind, scName, scPush = KillFloor.checkSoftCeilings(at, env.Current.level)
                if (scKind == "soft_ceiling" or scKind == "slip_surface") and scPush then
                    pcall(function()
                        actor:K2_SetActorLocation({
                            X = at.X + scPush[1],
                            Y = at.Y + scPush[2],
                            Z = at.Z + scPush[3],
                        }, true, {}, false)
                    end)
                elseif not kill and not insideSafe and scKind == "soft_kill" then
                    kill, reason, isSoft = true, "entered soft_kill ceiling " .. tostring(scName or ""), true
                end
                if not kill then
                    state.softSince[key] = nil
                elseif isSoft then
                    local since = state.softSince[key]
                    if not since then
                        state.softSince[key] = now
                    elseif now - since >= KillFloor.SOFT_KILL_SECONDS
                        and now - (state.killed[key] or -100) >= KillFloor.RETRY_SECONDS then
                        local index = playerOf(actor)
                        if index and now - (state.killed[index] or -100) >= KillFloor.RETRY_SECONDS then
                            state.killed[index] = now
                            state.killed[key] = now
                            state.softSince[key] = nil
                            if env.Script.send(string.format("(unit_kill (player_get %d))", index)) then
                                env.Log(string.format("kill floor: player %d (%s after %.0fs) on %s", index,
                                    tostring(reason or "soft_kill"), KillFloor.SOFT_KILL_SECONDS,
                                    tostring(env.Current.scenario)))
                            end
                        end
                    end
                elseif now - (state.killed[key] or -100) >= KillFloor.RETRY_SECONDS then
                    local index = playerOf(actor)
                    if index and now - (state.killed[index] or -100) >= KillFloor.RETRY_SECONDS then
                        state.killed[index] = now
                        state.killed[key] = now
                        if env.Script.send(string.format("(unit_kill (player_get %d))", index)) then
                            env.Log(string.format("kill floor: player %d (%s) on %s", index,
                                tostring(reason or "kill_floor"), tostring(env.Current.scenario)))
                        end
                    end
                end
            end
        end
    end
end

--- `deps`: Log, getWorld, isHost, Current, Script (sim_script.lua).
function KillFloor.init(deps)
    env = deps
end

return KillFloor
