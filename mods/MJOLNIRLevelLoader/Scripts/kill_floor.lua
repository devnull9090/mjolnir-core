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

--- Whether a player position should be killed by either scalar `kill_floor`
--- or staged `kill_volumes` (`is_kill` volumes and enclosing `is_safe` arenas).
function KillFloor.shouldKill(pos, code, level)
    local z = type(pos) == "table" and (pos.Z or pos[3]) or nil
    local floor = KillFloor.floorFor(code, level)
    if KillFloor.below(z, floor) then
        return true, string.format("fell below %d cm", floor)
    end
    local vols = type(level) == "table" and level.kill_volumes or nil
    if type(vols) ~= "table" or #vols == 0 then
        return false, nil
    end
    local origin = type(level) == "table" and type(level.canvas) == "table" and level.canvas.origin or nil
    local hasSafe, insideSafe = false, false
    for _, v in ipairs(vols) do
        if type(v) == "table" then
            if v.is_kill and KillFloor.insideBox(pos, v, origin) then
                return true, "entered kill volume " .. tostring(v.name or "")
            end
            if v.is_safe then
                hasSafe = true
                if KillFloor.insideBox(pos, v, origin) then
                    insideSafe = true
                end
            end
        end
    end
    if hasSafe and not insideSafe then
        return true, "left safe volumes"
    end
    return false, nil
end

local env
local state = { world = nil, seeded = false, bipeds = {}, killed = {}, watched = false }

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
        local cls = StaticFindObject("/Script/BlamSynchronization.BlamUnitComponent")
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
    state.bipeds = {}
    state.killed = {}
end

--- MJOLNIRLevelLoader's half-second loop.
function KillFloor.tick()
    if not env then return end
    local world = env.getWorld()
    if not world then return end
    -- Two UE4SS handles on one UObject never compare equal: compare addresses.
    local okA, address = pcall(function() return world:GetAddress() end)
    if not okA then return end
    if address ~= state.world then newWorld(address) end
    local floor = KillFloor.floorFor(env.Current.scenario, env.Current.level)
    local vols = type(env.Current.level) == "table" and env.Current.level.kill_volumes or nil
    if (not floor and (type(vols) ~= "table" or #vols == 0)) or not env.isHost() then return end
    if not state.watched then
        state.watched = pcall(NotifyOnNewObject, SPARTAN, remember)
    end
    if not state.seeded then
        state.seeded = true
        for _, actor in ipairs(FindAllOf("BP_SpartansBipedActor_C") or {}) do remember(actor) end
    end
    local now = os.clock()
    for key, actor in pairs(state.bipeds) do
        if not (actor and actor:IsValid()) then
            state.bipeds[key] = nil
        else
            local okL, at = pcall(function() return actor:K2_GetActorLocation() end)
            if okL and at then
                local kill, reason = KillFloor.shouldKill(at, env.Current.scenario, env.Current.level)
                if kill and now - (state.killed[key] or -100) >= KillFloor.RETRY_SECONDS then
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
