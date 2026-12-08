-- MJOLNIR Level Loader: trigger volume snapshot & event bridge (`sim_sync.mjs`)
--
-- Exposes `Triggers.snapshot()` and `Triggers.onEvent(volumeName, inside)`
-- matching the schema expected by `tools/mcp/game/sim_sync.mjs` and
-- `crates/blam-sim/src/bridge/live_sync.rs`. Pure logic helpers work without
-- UE4SS so stock Lua tests can validate snapshot building directly.

local Triggers = {}

local env
local state = { overrides = {}, lastEvents = {} }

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

function Triggers.init(deps)
    env = deps
    state.overrides = {}
    state.lastEvents = {}
end

function Triggers.onEvent(volumeName, inside)
    local key = tostring(volumeName or "")
    local flag = inside == true
    state.overrides[key] = flag
    state.lastEvents[#state.lastEvents + 1] = { name = key, inside = flag }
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
    local vols = level.kill_volumes or level.trigger_volumes
    if type(vols) ~= "table" then return out end
    local origin = type(level.canvas) == "table" and level.canvas.origin or nil
    local check = insideFn or (env and env.KillFloor and env.KillFloor.insideVolume)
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
            local ov = state.overrides[name]
            out[#out + 1] = {
                index = tonumber(v.index) or (idx - 1),
                name = name,
                is_kill = v.is_kill == true,
                is_safe = v.is_safe == true,
                kill_enabled = (ov ~= nil) and ov or (v.kill_enabled ~= false),
                occupant_handles = occ,
            }
        end
    end
    return out
end

function Triggers.snapshot()
    if not env or not env.Current then return {} end
    local actors = {}
    if type(FindAllOf) == "function" then
        local unitClass = env.findObject and (env.findObject("/Script/BlamSynchronization.BlamObjectComponent")
            or env.findObject("/Script/BlamSynchronization.BlamUnitComponent"))
        for i, act in ipairs(FindAllOf("BP_SpartansBipedActor_C") or {}) do
            if act and act:IsValid() then
                local okL, at = pcall(function() return act:K2_GetActorLocation() end)
                if okL and at then
                    local h = safeDatum(act, unitClass)
                    actors[#actors + 1] = {
                        handle = (h ~= 0) and h or i,
                        pos = at,
                    }
                end
            end
        end
    end
    local check = env.KillFloor and env.KillFloor.insideVolume
    return Triggers.snapshotFrom(env.Current.level, actors, check)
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
