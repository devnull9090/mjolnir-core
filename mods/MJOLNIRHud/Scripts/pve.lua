-- Personal observations in MJOLNIR matches. No seats, points, medal
-- credit or messages to the host. Only local Kill and death incidents
-- count. Named awards can be displayed. Enemy hints are diagnostics only.
-- See docs/firefight_feed.md for the evidence and the limitations.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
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

-- Keep the family names above as the stable keys in pve_check.json.
-- The aliases (H5Elite, FemaleMarine, etc.) share one label and total.
local function unitLabel(name)
    if name == "Grunt" then return L("hud.ai.grunt", "Grunt") end
    if name == "Elite" then return L("hud.ai.elite", "Elite") end
    if name == "Jackal" then return L("hud.ai.jackal", "Jackal") end
    if name == "Brute" then return L("hud.ai.brute", "Brute") end
    if name == "Hunter" then return L("hud.ai.hunter", "Hunter") end
    if name == "Marine" then return L("hud.ai.marine", "Marine") end
    if name == "Flood carrier" then return L("hud.ai.flood_carrier", "Flood carrier") end
    if name == "Flood Elite" then return L("hud.ai.flood_elite", "Flood Elite") end
    if name == "Flood human" then return L("hud.ai.flood_human", "Flood human") end
    if name == "Flood tank" then return L("hud.ai.flood_tank", "Flood tank") end
    if name == "Sentinel" then return L("hud.ai.sentinel", "Sentinel") end
    return name
end

local function counted(label, n)
    return L("hud.ai.counted", "{label} x{count}", { label = label, count = n })
end

local UNIT_DIR = "/Game/UI/Hud/DeathRecap/Textures/UnitTypes/T_UnitType_"
local GROUP_SECONDS, REPEAT_SECONDS, HISTORY = 0.8, 0.5, 64
local icons, colors, you, directory

function Pve.init(catalogue, palette, localColor, modDir)
    icons, colors, you, directory = catalogue, palette, localColor, modDir
end

function Pve.new(mode)
    if mode ~= "grouped" and mode ~= "all" then return nil end
    return { mode = mode, kills = 0, headshots = 0, deaths = 0, dropped = 0,
        check = { kill = 0, death = 0, bot = 0, absent = 0, unknown = 0, controlled = 0, unreadable = 0,
            handles = 0, addresses = 0, duplicates = 0, grunt = 0, elite = 0, specialist = 0, withoutBody = 0 },
        units = {}, hints = {}, weapons = {}, recent = {}, cursor = 1, token = {} }
end

-- A joining guest can briefly read the host's seat. Guests with named
-- bots cannot disambiguate those local -1 copies from encounter AI.
local function paused(match, seat, known)
    if not known or (not match.host and seat == 0) then
        return "seat"
    end
    if not match.host and match.botsHeard then
        return "bots"
    end
end

function Pve.enabled(match, seat, known)
    return match and match.pve and not match.over and not match.leaving and not paused(match, seat, known)
end

-- Capture plain values during the hook. No actor survives in the snapshot.
-- Bot seats are resolved later, for the whole batch, before observe().
function Pve.capture(state, inc, seat, bipeds)
    local actor
    if inc.name == "kill" and inc.cause == seat and inc.effect == -1 then
        actor = inc.victimBiped
    elseif inc.name == "death" and inc.cause == -1 and inc.effect == seat then
        actor = inc.biped
    elseif inc.cause == seat and inc.effect == -1 and icons.medalPath(inc.name) then
        -- A medal may carry the victim as well. Capture its identity while
        -- valid so it can veto a nearby kill of a different life. A medal
        -- without a body still needs a separately confirmed Kill (except Hero).
        local event = { token = state.token, medal = true }
        actor = inc.victimBiped
        if actor and actor:IsValid() then
            event.address, event.datum = actor:GetAddress(), bipeds.objectIndex(actor)
        end
        inc.pve = event
        return
    else
        return
    end
    -- The hook protects this call. If a reflected read fails, this reason
    -- survives and the ordinary incident still goes through every listener.
    local hit = { token = state.token, miss = "unreadable" }
    inc.pve = hit
    if not (actor and actor:IsValid()) then hit.miss = "absent"; return end
    local family = actor:GetClass():GetFName():ToString():match("^BP_(%w+)BipedActor_C$")
    local unit = UNITS[family]
    if not unit then hit.miss = "unknown"; return end
    local component = bipeds.unitOf(actor)
    if not (component and component:IsValid()) then return end
    local player = component:IsControlledByAnyPlayer()
    if player == true then hit.miss = "controlled"; return end
    if player ~= false then return end
    local address = actor:GetAddress()
    if type(address) ~= "number" or address == 0 then return end
    hit.unit, hit.address, hit.datum = unit, address, bipeds.objectIndex(actor)
    hit.miss = nil
end

local function sameLife(a, b)
    if a.datum and b.datum then return a.datum == b.datum end
    return a.address == b.address
end

local function repeated(state, hit, at)
    for _, prior in ipairs(state.recent) do
        if at >= prior.at and at - prior.at <= REPEAT_SECONDS and sameLife(prior, hit) then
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

-- Observed in the public Pelican Warfare and CTF recordings described in
-- docs/firefight_match_review.md. Do not infer an actor, a life or points from these
-- hints. Multiple victims can share one millisecond, weapon and modifier.
local chains = {
    kill_grunt = { kind = "grunt", "kill_grunt", "kill_infantry_comm", "kill_enemy_infantry" },
    kill_elite = { kind = "elite", "kill_elite", "kill_enemy_leader", "kill_leader_comm" },
    kill_enemy_specialist = { kind = "specialist", "kill_enemy_specialist", "kill_specialist_comm" },
}
local boundary = { kill = true, death = true, suicide = true, kill_betrayal = true,
    player_spawn = true, game_over = true, round_over = true }

-- Headshot and melee can precede Kill. Multikills and sprees follow it.
-- Use the nearest matching life in this drain only. Stop at each intervening
-- life, even one that lacked a body or turned out to be a seated bot.
local function earningKill(batch, index, kills, event)
    local award = batch[index]
    if not icons.damageType(award.damage) then return end
    local best
    for step = -1, 1, 2 do
        for distance = 1, 10 do
            local j = index + step * distance
            local hit = batch[j]
            if not hit or math.abs(hit.at - award.at) > 0.010001 then break end
            if boundary[hit.name] then
                if hit.name == "kill" and hit.cause == award.cause and hit.effect == -1
                    and hit.damage == award.damage and (hit.modifier or 0) == (award.modifier or 0) then
                    -- A shared weapon and timestamp cannot distinguish
                    -- an accepted life from a rejected one. Leave it out.
                    if not kills[j] then return end
                    if (not event.address or sameLife(kills[j], event))
                        and (not best or distance < math.abs(index - best)) then best = j end
                end
                break
            end
        end
    end
    return best
end

-- Only real named medal incidents make it here. Never infer a medal
-- from a HUD row, a damage modifier, a kill count or a diagnostic chain.
local hiddenBy = { headshot_kill = "sniper_headshot_kill", melee_kill = "assassination_kill",
    sniper_5x = "beamrifle_5x" }
function Pve.awards(batch, personal)
    local earned, out = {}, {}
    for i, inc in ipairs(batch) do
        local event = personal.candidates[i]
        if event then
            local k = inc.name == "hero" and 0 or earningKill(batch, i, personal.kills, event)
            if k then
                local group = earned[k] or { awards = {} }
                earned[k] = group
                if not group.awards[inc.name] then
                    local info = event.info
                    group.awards[inc.name] = { name = inc.name, cause = inc.cause, title = info.title, glyph = info.glyph,
                        colour = info.colour, show = info.show, class = info.class, rank = info.rank, index = i }
                    if inc.name:match("^survival_%d+_in_a_row$") then group.survival = true end
                end
            end
        end
    end
    for _, group in pairs(earned) do
        for name, a in pairs(group.awards) do
            if not group.awards[hiddenBy[name]]
                and not (group.survival and name:match("^%d+_in_a_row$")) then out[#out + 1] = a end
        end
    end
    table.sort(out, function(a, b)
        if a.class ~= b.class then return a.class < b.class end
        if a.rank ~= b.rank then return a.rank > b.rank end
        return a.index < b.index
    end)
    return out
end

-- Diagnostic window only. No timers, cross-batch guesses or second queue.
-- The hub's incident review applies the same limits to a saved report.
function Pve.signal(batch, i)
    local kill = batch[i]
    if kill.relayed or kill.name ~= "kill" or kill.effect ~= -1 or type(kill.cause) ~= "number"
        or kill.cause < 0 or kill.cause > 15 or not icons.damageType(kill.damage) then return end
    local chain, step = nil, 0
    for j = i + 1, math.min(i + 10, #batch) do
        local m = batch[j]
        -- Allow one microsecond of floating point slack when subtracting seconds.
        if type(m.at) ~= "number" or type(m.name) ~= "string" or m.at < kill.at
            or m.at - kill.at > 0.010001 or boundary[m.name] then break end
        if not m.relayed and m.cause == kill.cause and m.effect == -1 and m.damage == kill.damage
            and (m.modifier or 0) == (kill.modifier or 0) and m.name:sub(1, 5) == "kill_" then
            chain = chain or chains[m.name]
            step = step + 1
            if not chain or chain[step] ~= m.name then return end
        end
    end
    if chain and step == #chain then return chain.kind end
end

local function row(hit, incoming)
    local shown = icons.forKill(hit.damage, hit.modifier)
    local icon = icons.load(UNIT_DIR .. hit.unit[2])
    local unit, me = unitLabel(hit.unit[1]), L("hud.feed.personal", "You")
    return {
        lead = incoming and unit or me, leadColor = incoming and colors.name or you,
        leadAvatar = incoming and icon or nil, weapon = shown.weapon, weaponGlyph = shown.glyph,
        mod = shown.mod, modColor = shown.mod == "Headshot" and colors.headshot or nil,
        tail = incoming and me or unit, tailColor = incoming and you or colors.name,
        tailAvatar = not incoming and icon or nil, note = shown.note, noteColor = colors.words,
        label = icons.label(hit.weapon), accent = incoming and colors.kicked or you, you = true,
    }
end

-- A relayed death can arrive first. Attach the local explanation to the
-- existing pending death, even if the tally already took the relay. Give
-- player kills, suicides and seated bots their usual time to explain it.
function Pve.observe(match, hit, inc, seat, grace, batch, index)
    local state = match.pve
    if not state or not hit or hit.token ~= state.token or inc.relayed then return end
    local check = state.check
    if (inc.name == "kill" and inc.cause ~= seat) or (inc.name == "death" and inc.effect ~= seat) then return end
    if inc.cause ~= -1 and inc.effect ~= -1 then check.bot = check.bot + 1; return end
    check[inc.name] = check[inc.name] + 1
    local kind = inc.name == "kill" and Pve.signal(batch, index)
    if kind then
        check[kind] = check[kind] + 1
        if hit.miss then check.withoutBody = check.withoutBody + 1 end
    end
    if hit.miss then check[hit.miss] = check[hit.miss] + 1; return end
    if hit.datum then check.handles = check.handles + 1 else check.addresses = check.addresses + 1 end
    hit.damage, hit.modifier = inc.damage, inc.modifier
    hit.weapon = icons.damageType(inc.damage)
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
    if inc.name ~= "kill" or inc.cause ~= seat or inc.effect ~= -1 then return end
    if repeated(state, hit, inc.at) then check.duplicates = check.duplicates + 1; return end
    local name, weapon = hit.unit[1], hit.weapon or "Unknown"
    state.kills = state.kills + 1
    state.units[name] = (state.units[name] or 0) + 1
    if kind then
        local counts = state.hints[name] or {}
        counts[kind] = (counts[kind] or 0) + 1
        state.hints[name] = counts
    end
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
        newest.tail = counted(unitLabel(name), group.count)
        newest.fresh = true
        return nil, true
    end
    local entry = row(hit, false)
    if state.mode == "grouped" then
        entry.pveGroup = { unit = hit.unit, damage = hit.damage, modifier = hit.modifier,
            count = 1, at = inc.at, token = state.token }
    end
    return entry, true
end

local function diagnostics(s, host)
    local d = s.check
    local role = host and L("hud.ai.host", "host") or L("hud.ai.guest", "guest")
    return {
        L("hud.ai.check", "Local AI check ({role})   {kills} kills counted   {deaths} deaths",
            { role = role, kills = s.kills, deaths = s.deaths }),
        L("hud.ai.unseated", "Unseated events   {kills} kills   {deaths} deaths   /   {bots} bot events excluded",
            { kills = d.kill, deaths = d.death, bots = d.bot }),
        L("hud.ai.skipped", "Skipped   {absent} missing body   {unknown} unknown type   {players} player   {errors} read errors",
            { absent = d.absent, unknown = d.unknown, players = d.controlled, errors = d.unreadable }),
        L("hud.ai.reads", "Body reads   {ids} object IDs   {addresses} address only   /   {duplicates} repeat kills",
            { ids = d.handles, addresses = d.addresses, duplicates = d.duplicates }),
        L("hud.ai.hints", "Hints   {grunt} Grunt   {elite} Elite   {specialist} specialist   /   {missing} without a verified body",
            { grunt = d.grunt, elite = d.elite, specialist = d.specialist, missing = d.withoutBody }),
    }
end

-- Construct a new document from a fixed list of counters and the names in
-- UNITS. Never serialize the observer itself (it holds object identities).
-- This file is local, outside the match and claim outboxes. No auto-save.
local function save(s, host)
    local fields, families = {}, {}
    for _, key in ipairs({ "kill", "death", "bot", "absent", "unknown", "controlled", "unreadable",
        "handles", "addresses", "duplicates", "grunt", "elite", "specialist", "withoutBody" }) do
        fields[#fields + 1] = string.format('"%s":%d', key, s.check[key])
    end
    for name, kills in pairs(s.units) do
        local h = s.hints[name] or {}
        families[#families + 1] = string.format('{"unit":"%s","kills":%d,"grunt":%d,"elite":%d,"specialist":%d}',
            name, kills, h.grunt or 0, h.elite or 0, h.specialist or 0)
    end
    table.sort(families)
    local data = string.format('{"format":"mjolnir-pve-check-v1","role":"%s","kills":%d,"headshots":%d,"deaths":%d,"dropped":%d,\n"check":{%s},\n"families":[%s]}\n',
        host and "host" or "guest", s.kills, s.headshots, s.deaths, s.dropped,
        table.concat(fields, ","), table.concat(families, ",\n"))
    local file = io.open(directory .. "\\pve_check.json", "wb")
    if not file then return false end
    local written = file:write(data)
    return file:close() and written
end

function Pve.death(state, hit)
    state.deaths = state.deaths + 1
    state.last = { unit = hit.unit[1], weapon = hit.weapon }
    return row(hit, true)
end

local function most(counts, label)
    local best, n = nil, 0
    for key, count in pairs(counts) do
        if count > n or (count == n and key < best) then best, n = key, count end
    end
    return best and counted(label(best), n) or L("hud.ai.none", "none")
end

function Pve.command(match, arg, seat, known)
    if not match then return { L("hud.ai.join", "Join a MJOLNIR match to use /pve.") } end
    if arg == "off" then
        match.pve = nil
        return { L("hud.ai.off", "Personal AI feed off. Local totals cleared.") }
    end
    if arg == "grouped" or arg == "all" then
        match.pve = match.pve or Pve.new(arg)
        match.pve.mode = arg
    elseif arg ~= "" and arg ~= "check" and arg ~= "save" then
        return { L("hud.ai.help", "Use /pve, /pve check, /pve save, /pve grouped, /pve all or /pve off.") }
    end
    local s = match.pve
    if not s then return { L("hud.ai.disabled", "Personal AI feed off. Try /pve grouped or /pve all for this match.") } end
    if arg == "save" then
        local ok, written = pcall(save, s, match.host)
        if not ok or not written then
            return { L("hud.ai.save_failed", "Could not save pve_check.json. Your counts are still available.") }
        end
        return { L("hud.ai.saved", "Saved local totals to MJOLNIRHud\\pve_check.json. Open it in Match review.") }
    end
    local lines
    if arg == "check" then
        lines = diagnostics(s, match.host)
    else
        local mode = s.mode == "grouped" and L("hud.ai.grouped", "grouped") or L("hud.ai.all", "all")
        lines = { L("hud.ai.summary", "AI observed ({mode})  {kills} kills  /  {headshots} headshots  /  {deaths} deaths",
            { mode = mode, kills = s.kills, headshots = s.headshots, deaths = s.deaths }) }
        if s.kills > 0 then
            lines[#lines + 1] = L("hud.ai.frequent", "Most frequent  {unit}  /  {weapon}",
                { unit = most(s.units, unitLabel), weapon = most(s.weapons, icons.label) })
        end
        if s.last then
            local unit = unitLabel(s.last.unit)
            lines[#lines + 1] = s.last.weapon and L("hud.ai.last_weapon", "Last death to AI  {unit} with {weapon}",
                { unit = unit, weapon = icons.label(s.last.weapon) }) or L("hud.ai.last", "Last death to AI  {unit}", { unit = unit })
        end
    end
    if s.dropped > 0 then
        lines[#lines + 1] = L.plural("hud.ai.dropped", s.dropped, "HUD queue full. Missed {count} incident.",
            "HUD queue full. Missed {count} incidents of all kinds.")
    end
    if not match.over and not match.leaving then
        local why = paused(match, seat, known)
        if why == "seat" then
            lines[#lines + 1] = L("hud.ai.waiting", "Waiting for your player seat before counting AI.")
        elseif why == "bots" then
            lines[#lines + 1] = L("hud.ai.paused", "Paused. Guests cannot distinguish named bots from encounter AI in this match.")
        end
    end
    return lines
end

return Pve
