-- Runtime state tracker for Halo CE AI encounters & squads (`level.ai_encounters`).
-- Tracks placed squads, living counts, team allegiances, squad migration, and
-- forwards Blam script commands through `ctx.Script.send` when connected.
local AiEncounters = {}

local state = {
    initialized = false,
    data = nil,
    ctx = nil,
    squadsByKey = {},
    squadList = {},
    allegiances = {},
}

local function fold(s)
    if type(s) ~= "string" then return "" end
    return (s:lower():gsub("^%s+", ""):gsub("%s+$", ""))
end

local function logMsg(msg)
    if state.ctx and type(state.ctx.Log) == "function" then
        pcall(state.ctx.Log, msg)
    end
end

local function sendLine(line)
    if type(line) ~= "string" or line == "" then return false end
    if state.ctx and state.ctx.Script and type(state.ctx.Script.send) == "function" then
        local ok, res = pcall(state.ctx.Script.send, { line })
        return ok and res == true
    end
    return false
end

local function addIndexKey(key, entry)
    local k = fold(key)
    if k == "" then return end
    local bucket = state.squadsByKey[k]
    if not bucket then
        bucket = {}
        state.squadsByKey[k] = bucket
    end
    for _, existing in ipairs(bucket) do
        if existing == entry then return end
    end
    bucket[#bucket + 1] = entry
end

local function resolveSquads(name)
    local k = fold(name)
    if k == "" then return {} end
    return state.squadsByKey[k] or {}
end

--- Reset all runtime AI encounter state.
function AiEncounters.reset()
    state.initialized = false
    state.data = nil
    state.squadsByKey = {}
    state.squadList = {}
    state.allegiances = {}
end

--- Initialize runtime encounter tracking from `level.ai_encounters` (`ue_cm`).
function AiEncounters.init(levelAi, ctx)
    AiEncounters.reset()
    state.ctx = ctx
    if type(levelAi) ~= "table" then return false end
    state.data = levelAi
    state.initialized = true

    local chars = type(levelAi.characters) == "table" and levelAi.characters or {}
    local squads = type(levelAi.squads) == "table" and levelAi.squads or {}
    for _, sq in ipairs(squads) do
        if type(sq) == "table" then
            local charMeta = (sq.character_index ~= nil) and chars[(tonumber(sq.character_index) or -1) + 1] or nil
            local entry = {
                index = sq.index,
                name = sq.name or "",
                zone_name = sq.zone_name or "",
                team = tonumber(sq.team) or 0,
                initial_count = math.max(0, math.floor(tonumber(sq.initial_count) or 0)),
                character_name = sq.character_name or "",
                biped_tag = type(charMeta) == "table" and charMeta.biped_tag or nil,
                weapon_tag = type(charMeta) == "table" and charMeta.weapon_tag or nil,
                spawn_points = type(sq.spawn_points) == "table" and sq.spawn_points or {},
                placed = false,
                alive = 0,
            }
            state.squadList[#state.squadList + 1] = entry
            addIndexKey(entry.name, entry)
            if entry.zone_name ~= "" then
                addIndexKey(entry.zone_name, entry)
                if entry.name ~= "" then
                    addIndexKey(entry.zone_name .. "/" .. entry.name, entry)
                end
            end
        end
    end
    logMsg(string.format("ai_encounters: initialized %d squad(s), %d character(s)", #state.squadList, #chars))
    return true
end

--- Returns the primary tracked squad descriptor matching `name` (`squad`, `encounter`, or `encounter/squad`).
function AiEncounters.getSquad(name)
    return resolveSquads(name)[1]
end

--- Places one squad or encounter (`ai_place`). Returns total actors placed.
function AiEncounters.place(name)
    local targets = resolveSquads(name)
    local total = 0
    for _, sq in ipairs(targets) do
        local count = sq.initial_count
        if count <= 0 and type(sq.spawn_points) == "table" then
            count = #sq.spawn_points
        end
        sq.placed = true
        sq.alive = count
        total = total + count
    end
    if type(name) == "string" and name ~= "" then
        sendLine(string.format("(ai_place %s %d)", name, math.max(1, total)))
    end
    return total
end

--- Kills or erases placed actors matching `name` (`ai_kill` / `ai_erase`).
function AiEncounters.kill(name, erase)
    local targets = resolveSquads(name)
    local killed = 0
    for _, sq in ipairs(targets) do
        killed = killed + sq.alive
        sq.alive = 0
        if erase then sq.placed = false end
    end
    if type(name) == "string" and name ~= "" then
        sendLine(string.format("(%s %s)", erase and "ai_erase" or "ai_kill", name))
    end
    return killed
end

--- Erases placed actors matching `name` (`ai_erase`).
function AiEncounters.erase(name)
    return AiEncounters.kill(name, true)
end

--- Returns live tracked actor count for `name`, or total across all squads when omitted.
function AiEncounters.livingCount(name)
    if type(name) == "string" and name ~= "" then
        local sum = 0
        for _, sq in ipairs(resolveSquads(name)) do
            sum = sum + (sq.alive or 0)
        end
        return sum
    end
    local total = 0
    for _, sq in ipairs(state.squadList) do
        total = total + (sq.alive or 0)
    end
    return total
end

--- Migrates alive actors from `fromName` into `toName` (`ai_migrate`).
function AiEncounters.migrate(fromName, toName)
    local src = resolveSquads(fromName)
    local dst = resolveSquads(toName)
    local moved = 0
    for _, sq in ipairs(src) do
        moved = moved + (sq.alive or 0)
        sq.alive = 0
    end
    if #dst > 0 and moved > 0 then
        dst[1].placed = true
        dst[1].alive = (dst[1].alive or 0) + moved
    end
    if type(fromName) == "string" and fromName ~= "" and type(toName) == "string" and toName ~= "" then
        sendLine(string.format("(ai_migrate %s %s)", fromName, toName))
    end
    return moved
end

--- Records a symmetric team allegiance (`ai_allegiance`).
function AiEncounters.setAllegiance(teamA, teamB)
    local a, b = fold(teamA), fold(teamB)
    if a == "" or b == "" then return false end
    state.allegiances[a] = state.allegiances[a] or {}
    state.allegiances[b] = state.allegiances[b] or {}
    state.allegiances[a][b] = true
    state.allegiances[b][a] = true
    sendLine(string.format("(ai_allegiance %s %s)", teamA, teamB))
    return true
end

function AiEncounters.status()
    local placedCount = 0
    for _, sq in ipairs(state.squadList) do
        if sq.placed then placedCount = placedCount + 1 end
    end
    return {
        initialized = state.initialized,
        squad_count = #state.squadList,
        placed_squads = placedCount,
        living_total = AiEncounters.livingCount(nil),
    }
end

return AiEncounters
