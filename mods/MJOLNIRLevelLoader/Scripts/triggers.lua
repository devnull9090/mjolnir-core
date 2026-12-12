-- MJOLNIR Level Loader: trigger volume snapshot & event bridge (`sim_sync.mjs`)
--
-- Exposes `Triggers.snapshot()` and `Triggers.onEvent(volumeName, inside)`
-- matching the schema expected by `tools/mcp/game/sim_sync.mjs` and
-- `crates/blam-sim/src/bridge/live_sync.rs`. Pure logic helpers work without
-- UE4SS so stock Lua tests can validate snapshot building directly.

local Triggers = {}

local SPARTAN_PATH = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C"
local SPARTAN_CLASS = "BP_SpartansBipedActor_C"

local env
local state = { overrides = {}, lastEvents = {}, unitClass = nil, world = nil, seeded = false, watched = false, bipeds = {} }

local function safeDatum(actor, unitClass)
    local handle = 0
    if actor and type(actor.GetComponentByClass) == "function" and unitClass then
        local okC, comp = pcall(function() return actor:GetComponentByClass(unitClass) end)
        if okC and comp then
            local okD, d = pcall(function()
                if type(comp.GetObjectDatumIndex) == "function" then return comp:GetObjectDatumIndex() end
                if type(comp.GetControllingPlayerDatumIndex) == "function" then return comp:GetControllingPlayerDatumIndex() end
                return comp.DatumIndex or comp.ObjectDatumIndex
            end)
            if okD and type(d) == "number" then
                handle = math.floor(d)
            end
        end
    end
    return handle
end

local function foldName(name)
    return tostring(name or ""):lower():gsub("[%s%-]", "_")
end

local function rememberBiped(actor)
    if not (actor and actor.IsValid and actor:IsValid()) then return end
    local okA, addr = pcall(function() return actor:GetAddress() end)
    state.bipeds[(okA and addr) or tostring(actor)] = actor
end

function Triggers.reset()
    state.overrides = {}
    state.lastEvents = {}
    state.unitClass = nil
    state.world = nil
    state.seeded = false
    state.bipeds = {}
end

function Triggers.init(deps)
    env = deps
    Triggers.reset()
end

function Triggers.onEvent(volumeName, inside)
    local raw = tostring(volumeName or "")
    local key = foldName(raw)
    local flag = inside == true
    state.overrides[key] = flag
    if env and env.Spatial and type(env.Spatial.override) == "function" then
        pcall(env.Spatial.override, key, flag)
    end
    state.lastEvents[#state.lastEvents + 1] = { name = raw, folded = key, inside = flag }
    if #state.lastEvents > 64 then
        table.remove(state.lastEvents, 1)
    end
    if env and type(env.publishShared) == "function" then
        pcall(env.publishShared, Triggers.snapshotEncoded())
    end
    return true
end

function Triggers.snapshotFrom(level, actors, insideFn)
    local out = {}
    if type(level) ~= "table" then return out end
    local vols = {}
    local seenVols = {}
    for _, list in ipairs({ level.kill_volumes, level.trigger_volumes }) do
        if type(list) == "table" then
            for _, v in ipairs(list) do
                if type(v) == "table" then
                    local key = foldName(v.name)
                    if key == "" or not seenVols[key] then
                        if key ~= "" then seenVols[key] = true end
                        vols[#vols + 1] = v
                    end
                end
            end
        end
    end
    if #vols == 0 then return out end
    local origin = type(level.canvas) == "table" and level.canvas.origin or nil
    local check = insideFn or (env and env.KillFloor and env.KillFloor.insideVolume)
    local usedIdx = {}
    for _, v in ipairs(vols) do
        if type(v) == "table" and tonumber(v.index) ~= nil then
            usedIdx[math.floor(tonumber(v.index))] = true
        end
    end
    local nextFree = 0
    local assignedExplicit = {}
    for idx, v in ipairs(vols) do
        if type(v) == "table" then
            local occ = {}
            local seen = {}
            if type(actors) == "table" and type(check) == "function" then
                for _, item in ipairs(actors) do
                    local pos = type(item) == "table" and (item.pos or item.position) or nil
                    local h = type(item) == "table" and tonumber(item.handle) or nil
                    if pos and h and not seen[h] and check(pos, v, origin) then
                        seen[h] = true
                        occ[#occ + 1] = math.floor(h)
                    end
                end
            end
            table.sort(occ)
            local name = tostring(v.name or ("vol_" .. tostring(idx - 1)))
            local folded = foldName(name)
            local ov = state.overrides[folded]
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
            local killEnabled
            if ov ~= nil then
                killEnabled = ov
            else
                killEnabled = (v.kill_enabled ~= false)
            end
            out[#out + 1] = {
                index = volIndex,
                name = name,
                is_kill = v.is_kill == true,
                is_safe = v.is_safe == true,
                kill_enabled = killEnabled,
                occupant_handles = occ,
            }
        end
    end
    return out
end

function Triggers.snapshot()
    if not env or not env.Current then return {} end
    local level = env.Current.level
    if type(level) ~= "table" then return {} end
    local hasKill = type(level.kill_volumes) == "table" and #level.kill_volumes > 0
    local hasTrig = type(level.trigger_volumes) == "table" and #level.trigger_volumes > 0
    if not (hasKill or hasTrig) then return {} end

    if env.Spatial and type(env.Spatial.active) == "function" and env.Spatial.active() then
        local okN, snap = pcall(env.Spatial.triggersSnapshot, state.overrides)
        if okN and type(snap) == "table" then return snap end
    end

    if state.unitClass == nil and type(env.findObject) == "function" then
        state.unitClass = env.findObject("/Script/BlamSynchronization.BlamObjectComponent")
            or env.findObject("/Script/BlamSynchronization.BlamUnitComponent")
            or false
    end
    local unitClass = state.unitClass ~= false and state.unitClass or nil

    local rawBipeds = nil
    if type(env.getBipeds) == "function" then
        local okB, b = pcall(env.getBipeds)
        if okB and type(b) == "table" then
            rawBipeds = b
        end
    end
    if not rawBipeds then
        local okW, w = pcall(function() return env.getWorld and env.getWorld() end)
        local okA, addr = pcall(function() return okW and w and w:GetAddress() end)
        local worldAddr = okA and addr or nil
        if worldAddr ~= state.world then
            state.world = worldAddr
            state.seeded = false
            state.bipeds = {}
        end
        if not state.watched and type(NotifyOnNewObject) == "function" then
            state.watched = pcall(NotifyOnNewObject, SPARTAN_PATH, rememberBiped)
        end
        if not state.seeded and type(FindAllOf) == "function" then
            state.seeded = true
            for _, act in ipairs(FindAllOf(SPARTAN_CLASS) or {}) do rememberBiped(act) end
        end
        rawBipeds = state.bipeds
    end

    local actors = {}
    local idx = 0
    for k, act in pairs(rawBipeds) do
        if act and type(act.IsValid) == "function" and act:IsValid() then
            idx = idx + 1
            local okL, at = pcall(function() return act:K2_GetActorLocation() end)
            if okL and at then
                local h = safeDatum(act, unitClass)
                actors[#actors + 1] = {
                    handle = (h ~= 0) and h or idx,
                    pos = at,
                }
            end
        elseif rawBipeds == state.bipeds then
            state.bipeds[k] = nil
        end
    end
    local check = env.KillFloor and env.KillFloor.insideVolume
    return Triggers.snapshotFrom(level, actors, check)
end

--- Compares `prevMap` (`{ [foldedName] = { [handle] = true } }`) against a fresh
--- `Triggers.snapshot()` / `snapshotFrom()` array, returning `(nextMap, events)`.
--- Events are `{ kind = "enter" | "exit", volume = name, folded = key, handle = h }`.
function Triggers.stepTransitions(prevMap, snapshot)
    local prev = type(prevMap) == "table" and prevMap or {}
    local nextMap = {}
    local events = {}
    if type(snapshot) == "table" then
        for _, tr in ipairs(snapshot) do
            if type(tr) == "table" then
                local vname = tostring(tr.name or "")
                local key = foldName(vname)
                if key ~= "" then
                    local curSet = {}
                    local oldSet = type(prev[key]) == "table" and prev[key] or {}
                    for _, h in ipairs(tr.occupant_handles or {}) do
                        local hn = math.floor(tonumber(h) or 0)
                        curSet[hn] = true
                        if not oldSet[hn] then
                            events[#events + 1] = {
                                kind = "enter",
                                volume = vname,
                                folded = key,
                                handle = hn,
                            }
                        end
                    end
                    for oh, _ in pairs(oldSet) do
                        if not curSet[oh] then
                            events[#events + 1] = {
                                kind = "exit",
                                volume = vname,
                                folded = key,
                                handle = oh,
                            }
                        end
                    end
                    nextMap[key] = curSet
                end
            end
        end
    end
    return nextMap, events
end

function Triggers.snapshotEncoded()
    local items = Triggers.snapshot()
    local rows = {}
    for _, tr in ipairs(items) do
        local name = tostring(tr.name or ""):gsub("\\", "\\\\"):gsub('"', '\\"'):gsub("[\r\n]+", " ")
        local occ = {}
        for _, h in ipairs(tr.occupant_handles or {}) do
            occ[#occ + 1] = tostring(math.floor(tonumber(h) or 0))
        end
        rows[#rows + 1] = string.format(
            '{"index":%d,"name":"%s","is_kill":%s,"is_safe":%s,"kill_enabled":%s,"occupant_handles":[%s]}',
            math.floor(tonumber(tr.index) or 0), name,
            tr.is_kill and "true" or "false",
            tr.is_safe and "true" or "false",
            (tr.kill_enabled ~= false) and "true" or "false",
            table.concat(occ, ",")
        )
    end
    return "[" .. table.concat(rows, ",") .. "]"
end

return Triggers
