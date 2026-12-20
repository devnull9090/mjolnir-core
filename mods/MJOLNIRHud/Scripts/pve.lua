-- Personal observations in MJOLNIR matches. No seats, points, medals, files
-- or messages to the host. The only inputs are local Kill and death incidents.
-- See docs/firefight_feed.md for the evidence and the limitations.
local Pve = {}

-- Exact synchronization classes. The actor tells us a family, never the rank,
-- team or character tag. Suffixes name CU5's DT_HudData_UnitTypes textures.
local UNITS = {
    Grunt = { "Grunt", "Grunt1" },
    Elite = { "Elite", "Elite1" },
    Jackal = { "Jackal", "Jackal1" },
    Brute = { "Brute", "Brute1" },
    Hunter = { "Hunter", "Hunter" },
    MaleMarine = { "Marine", "Marine" },
    FemaleMarine = { "Marine", "Marine" },
    FloodCarrier = { "Flood carrier", "Flood1" },
    FloodElite = { "Flood Elite", "Flood2" },
    FloodCombatHuman = { "Flood human", "Flood4" },
    FloodTank = { "Flood tank", "Flood5" },
    SentinelAggressor = { "Sentinel", "Sentinel" },
}
UNITS.H5Elite, UNITS.H5Jackal, UNITS.BruteChieftain = UNITS.Elite, UNITS.Jackal, UNITS.Brute

local UNIT_DIR = "/Game/UI/Hud/DeathRecap/Textures/UnitTypes/T_UnitType_"
local GROUP_SECONDS, REPEAT_SECONDS, HISTORY = 0.8, 0.5, 64
local icons, colors, you

function Pve.init(catalogue, palette, localColor)
    icons, colors, you = catalogue, palette, localColor
end

function Pve.new(mode)
    if mode ~= "grouped" and mode ~= "all" then return nil end
    return { mode = mode, kills = 0, headshots = 0, deaths = 0, dropped = 0,
        units = {}, weapons = {}, recent = {}, cursor = 1, token = {} }
end

-- A joining guest can briefly read the host's seat. Guests with named
-- bots cannot disambiguate those local -1 copies from encounter AI.
local function paused(match, seat, known)
    if not known or (not match.host and seat == 0) then
        return "Waiting for your player seat before counting AI."
    end
    if not match.host and match.botsHeard then
        return "Paused. Guests cannot distinguish named bots from encounter AI in this match."
    end
end

function Pve.enabled(match, seat, known)
    return match and match.pve and not match.over and not match.leaving and not paused(match, seat, known)
end

-- Capture plain values during the hook. No actor survives in the snapshot.
-- Bot seats are resolved later, for the whole batch, before observe().
function Pve.capture(state, inc, seat, unitOf)
    local actor
    if inc.name == "kill" and inc.cause == seat and inc.effect == -1 then
        actor = inc.victimBiped
    elseif inc.name == "death" and inc.cause == -1 and inc.effect == seat then
        actor = inc.biped
    end
    if not (actor and actor:IsValid()) then return end
    local family = actor:GetClass():GetFName():ToString():match("^BP_(%w+)BipedActor_C$")
    local unit = UNITS[family]
    if not unit then return end
    local component = unitOf(actor)
    if not (component and component:IsValid() and component:IsControlledByAnyPlayer() == false) then return end
    -- Prefer a full object datum (including its generation) where exposed.
    -- A pooled actor address is useful only for a very short duplicate window.
    local address = actor:GetAddress()
    if type(address) ~= "number" or address == 0 then return end
    local ok, datum = pcall(function() return component:GetObjectDatumIndex() end)
    if not ok or type(datum) ~= "number" or datum == -1 or datum == 0xffffffff then datum = nil end
    inc.pve = { unit = unit, address = address, datum = datum, token = state.token }
end

local function repeated(state, hit, at)
    for _, prior in ipairs(state.recent) do
        if at >= prior.at and at - prior.at <= REPEAT_SECONDS and prior.address == hit.address
            and (not prior.datum or not hit.datum or prior.datum == hit.datum) then
            -- The component can lose its datum between two reports. Keep the
            -- best identity in case a different life arrives at this address.
            prior.datum = prior.datum or hit.datum
            return true
        end
    end
    state.recent[state.cursor] = { address = hit.address, datum = hit.datum, at = at }
    state.cursor = state.cursor % HISTORY + 1
    return false
end

local function row(hit, incoming)
    local shown = icons.forKill(hit.damage, hit.modifier)
    local icon = icons.load(UNIT_DIR .. hit.unit[2])
    return {
        lead = incoming and hit.unit[1] or "You", leadColor = incoming and colors.name or you,
        leadAvatar = incoming and icon or nil, weapon = shown.weapon, weaponGlyph = shown.glyph,
        mod = shown.mod, modColor = shown.mod == "Headshot" and colors.headshot or nil,
        tail = incoming and "You" or hit.unit[1], tailColor = incoming and you or colors.name,
        tailAvatar = not incoming and icon or nil, note = shown.note, noteColor = colors.words,
        label = hit.label, accent = incoming and colors.kicked or you, you = true,
    }
end

-- A relayed death can arrive first. Attach the local explanation to the
-- existing pending death, even if the tally already took the relay. Give
-- player kills, suicides and seated bots their usual time to explain it.
function Pve.observe(match, hit, inc, seat, grace)
    local state = match.pve
    if not state or not hit or hit.token ~= state.token or inc.relayed then return end
    hit.damage, hit.modifier = inc.damage, inc.modifier
    hit.label = icons.label(icons.damageType(inc.damage))
    if inc.name == "death" and inc.effect == seat and inc.cause == -1 then
        for i = #match.deaths, 1, -1 do
            local d = match.deaths[i]
            if d.victim == seat and d.cause == -1 and not d.pve and math.abs(inc.at - d.at) <= grace then
                d.pve = hit
                break
            end
        end
        return
    end
    if inc.name ~= "kill" or inc.cause ~= seat or inc.effect ~= -1 or repeated(state, hit, inc.at) then return end
    local name, weapon = hit.unit[1], hit.label or "Unknown"
    state.kills = state.kills + 1
    state.units[name] = (state.units[name] or 0) + 1
    state.weapons[weapon] = (state.weapons[weapon] or 0) + 1
    if hit.modifier == 1 then state.headshots = state.headshots + 1 end

    -- Only fold consecutive, equivalent kills. Never hide a new weapon,
    -- modifier, species, or a player line interleaved with a grenade burst.
    local newest = match.feed.entries[#match.feed.entries]
    local group = newest and newest.pveGroup
    if group and group.token ~= state.token then group = nil end
    if state.mode == "grouped" and group and group.unit == hit.unit and group.damage == hit.damage
        and group.modifier == hit.modifier and inc.at >= group.at and inc.at - group.at <= GROUP_SECONDS
        and inc.at < newest.leaveAt then
        group.count = group.count + 1
        newest.tail = name .. " x" .. group.count
        newest.fresh = true
        return
    end
    local entry = row(hit, false)
    if state.mode == "grouped" then
        entry.pveGroup = { unit = hit.unit, damage = hit.damage, modifier = hit.modifier,
            count = 1, at = inc.at, token = state.token }
    end
    return entry
end

function Pve.death(state, hit)
    state.deaths = state.deaths + 1
    state.last = hit.unit[1] .. (hit.label and " with " .. hit.label or "")
    return row(hit, true)
end

local function most(counts)
    local best, n = nil, 0
    for key, count in pairs(counts) do
        if count > n or (count == n and key < best) then best, n = key, count end
    end
    return best and (best .. " x" .. n) or "none"
end

function Pve.command(match, arg, seat, known)
    if not match then return { "Join a MJOLNIR match to use /pve." } end
    if arg == "off" then
        match.pve = nil
        return { "Personal AI feed off. Local totals cleared." }
    end
    if arg == "grouped" or arg == "all" then
        match.pve = match.pve or Pve.new(arg)
        match.pve.mode = arg
    elseif arg ~= "" then
        return { "Use /pve, /pve grouped, /pve all or /pve off." }
    end
    local s = match.pve
    if not s then return { "Personal AI feed off. Try /pve grouped or /pve all for this match." } end
    local lines = { string.format("AI observed (%s)  %d kills  /  %d headshots  /  %d deaths",
        s.mode, s.kills, s.headshots, s.deaths) }
    if s.kills > 0 then lines[#lines + 1] = "Most frequent  " .. most(s.units) .. "  /  " .. most(s.weapons) end
    if s.last then lines[#lines + 1] = "Last death to AI  " .. s.last end
    if s.dropped > 0 then lines[#lines + 1] = "HUD queue full. Missed " .. s.dropped .. " incidents of all kinds." end
    if not match.over and not match.leaving then lines[#lines + 1] = paused(match, seat, known) end
    return lines
end

return Pve
