-- AI bots in a multiplayer match (docs/bots.md), run by the host's HUD.
--
-- A map baked with `blam.bots` carries one single-actor squad per bot,
-- `bot_0` .. `bot_<n-1>`, a zone of firing positions and AI pathfinding
-- (crates/blam-cli/src/level.rs). MJOLNIRLobby's DLL lets `ai_place` work in
-- a Megalo game (mjolnir_bots_enable), runs the script lines on the
-- simulation thread (mjolnir_sim_script) and, in a team game, gives the bots
-- a multiplayer team (mjolnir_bots_teams).
--
-- AI are not players: their incidents carry player index -1 and the AI
-- biped's actor. Each bot gets a seat of its own here, BOT_BASE + k, which
-- the HUD's scoreboard and feed treat like a player's. A bot is placed one
-- at a time, so the AI biped that appears next is the one just placed; the
-- actors come from a pool and are reused, so an actor is a bot only between
-- its placement and its death.

local Bots = {}

--- Bot seats start here, clear of the 16 player seats (the match log only
--- records seats 0-15).
Bots.BASE = 100
Bots.RESPAWN_SECONDS = 5
Bots.VERSION = 1
Bots.HEADER = 12
Bots.RECORD = 36
local unpack = string.unpack -- luacheck: ignore 143
--- How long a placement may take to show an actor before the squad is
--- taken not to exist on this map.
local PLACE_TIMEOUT = 4
local SCAN_SECONDS = 0.25

--- The AI bipeds a bot can be (the squads' characters) are Scripts/bipeds.lua's
--- CLASSES. Spartans are the players' own class: `isPlayer` keeps their bodies
--- out.

--- The body each kind of bot is placed in, so a placement that goes unseen
--- rescans that class alone. A map from before kinds (`bot_<k>`) can be any.
local KIND_CLASS = {
    spartan = "BP_SpartansBipedActor_C", elite = "BP_EliteBipedActor_C",
    grunt = "BP_GruntBipedActor_C", jackal = "BP_JackalBipedActor_C",
}

--- The kinds of bot a map baked with `blam.bots.types` offers, as the
--- host's BOT TYPE setting numbers them (MJOLNIRLobby settings.lua); MIXED
--- takes them in turn. A map baked before kinds has `bot_<k>` only, which
--- every kind falls back to.
Bots.KINDS = { "spartan", "elite", "grunt", "jackal" }
Bots.MIXED = #Bots.KINDS

--- The host's BOT DIFFICULTY: each level is a set of squads,
--- `<kind>_<level>_<k>`, playing that level's characters (their accuracy;
--- tools/level/build_bot_characters.sh). A map baked before levels has
--- `<kind>_<k>`, and one before kinds `bot_<k>`, which a slot falls back to.
Bots.LEVELS = { "normal", "heroic", "legendary" }
Bots.LEGENDARY = 2

Bots.NAMES = {
    "Joshua", "Avery", "Marcus", "Riley", "Elena", "Dominic", "Kara", "Tobias", "Nadia", "Victor",
    "Sienna", "Owen", "Lena", "Mateo", "Priya", "Caleb", "Iris", "Felix", "Hana", "Silas",
    "Maya", "Jonah", "Zara", "Wesley", "Tessa", "Adrian", "Noor", "Grant", "Leah", "Rafael",
    "Ivy", "Desmond", "Clara", "Hugo", "Mira", "Simon", "Freya", "Emmett", "June", "Nikolai",
    "Sasha", "Theo", "Alma", "Quinn", "Ronan", "Esme", "Malik", "Vera", "Dalton", "Rosa",
    "Kenji", "Lucia", "Brody", "Anya", "Cyrus", "Nell", "Isaac", "Dara", "Gideon", "Paloma",
    "Reid", "Talia", "Oscar", "Mina", "Jasper", "Rhea", "Ezra", "Ingrid", "Colt", "Yara",
    "Milo", "Selma", "Abel", "Kira", "Lionel", "Opal", "Ansel", "Greta", "Bruno", "Celeste",
    "Duncan", "Ada", "Fletcher", "Wren", "Harlan", "Lola", "Ivan", "Petra", "Jude", "Marisol",
    "Knox", "Elsa", "Rocco", "Thea", "Sterling", "Juno", "Vaughn", "Odette", "Beckett", "Saoirse",
}

--- In a team game each bot plays for a side: a campaign team its bots are
--- moved to (`ai_set_team`) and the multiplayer team that campaign team plays
--- for. MJOLNIRLobby's DLL reads the pairs from native\bot_teams.txt both ways:
--- an AI unit takes the multiplayer team of its campaign team, and a player
--- the campaign team of their multiplayer team, since an AI picks its enemies
--- by campaign teams alone (docs/re/ai_in_multiplayer.md "How an AI picks its
--- enemies"). Covenant is the squads' own team.
Bots.SIDES = {
    Red = { team = "covenant", campaign = 3, multiplayer = 0 },
    Blue = { team = "flood", campaign = 8, multiplayer = 1 },
}

local state = nil
local dllDir, mapsDir, levelsDir = nil, nil, nil
local enable, run, setTeams, put, botsSnapshot = nil, nil, nil, nil, nil
local nativeReaderOverride = nil
local scriptId = os.time() + 7000
local log = function() end
local Bipeds = nil

--- Unpacks the binary snapshot emitted by mjolnir_lobby.dll (`bots_core.h`).
function Bots.decodeNative(packed)
    if type(packed) ~= "string" or #packed < Bots.HEADER then return nil, "not a bots snapshot" end
    local version, size, count, _, tick = unpack("<I2I2I2I2i4", packed)
    if version ~= Bots.VERSION then return nil, "bots version " .. tostring(version) end
    if size < Bots.RECORD or count > 64 or #packed ~= Bots.HEADER + count * size then
        return nil, string.format("bots snapshot size %d invalid for %d x %d", #packed, count, size)
    end
    local units = {}
    local pos = Bots.HEADER + 1
    for i = 1, count do
        local handle, placedBy, flags, _, _, x, y, z, vx, vy, vz = unpack("<I4I4BBI2ffffff", packed, pos)
        units[i] = {
            handle = handle,
            placedBy = placedBy,
            flags = flags,
            alive = (flags % 2) == 1,
            seated = (math.floor(flags / 2) % 2) == 1,
            at = { x, y, z },
            velocity = { vx, vy, vz },
        }
        pos = pos + size
    end
    return { tick = tick, count = count, units = units }
end

function Bots.setNativeReaderForTest(fn)
    nativeReaderOverride = fn
end

function Bots.nativeUnits()
    return state and state.nativeUnits or nil
end

--- `modsDir`: ue4ss\Mods; MJOLNIRLobby's DLL sits in MJOLNIRLobby\native.
--- `bipeds`: Scripts/bipeds.lua, armed when the mod loaded.
function Bots.init(modsDir, logFn, bipeds)
    Bipeds = bipeds
    dllDir = modsDir .. "\\MJOLNIRLobby\\native\\"
    mapsDir = (modsDir:match("^(.*)\\[^\\]*$") or modsDir) .. "\\MJOLNIRMaps\\"
    levelsDir = modsDir .. "\\MJOLNIRLevelLoader\\levels\\"
    log = logFn or log
end

--- The bake's `bots.json` for a map, in Unreal cm: beside the level file,
--- in MJOLNIRMaps\<CODE>\ for a map pack and in MJOLNIRLevelLoader's levels\
--- for a test install (the launcher prunes MJOLNIRMaps of files no release
--- ships). `starts`: where the map's bot squads stand, by squad index (every
--- kind's squad `k` on start `k`). `areas`: each zone area's extent
--- `{ x0, y0, x1, y1 }`, and `tasks`: the areas (1-based) each task
--- `area_<k>` covers, at `tasks[k + 1]`; both nil for a map baked before
--- them. nil for a map baked before the file.
local function readBotsFile(code)
    if type(code) ~= "string" or code == "" then return nil end
    for _, path in ipairs({ mapsDir .. code .. "\\bots.json", levelsDir .. code .. ".bots.json" }) do
        local f = io.open(path, "rb")
        if f then
            local text = f:read("*a") or ""
            f:close()
            local starts = {}
            local list = text:match('"starts"%s*:%s*(%b[])') or ""
            local n = "([-%d.eE+]+)"
            local c = "%s*,%s*"
            for x, y, z in list:gmatch("%[%s*" .. n .. c .. n .. c .. n .. "%s*%]") do
                starts[#starts + 1] = { tonumber(x), tonumber(y), tonumber(z) }
            end
            if #starts > 0 then
                local areas, tasks = {}, {}
                local boxes = text:match('"areas"%s*:%s*(%b[])') or ""
                for x0, y0, x1, y1 in boxes:gmatch("%[%s*" .. n .. c .. n .. c .. n .. c .. n .. "%s*%]") do
                    areas[#areas + 1] = { tonumber(x0), tonumber(y0), tonumber(x1), tonumber(y1) }
                end
                local lists = (text:match('"tasks"%s*:%s*(%b[])') or ""):sub(2, -2)
                for members in lists:gmatch("%b[]") do
                    local task = {}
                    for a in members:gmatch("%d+") do task[#task + 1] = tonumber(a) + 1 end
                    tasks[#tasks + 1] = task
                end
                return { starts = starts, areas = #areas > 0 and areas or nil, tasks = #tasks > 0 and tasks or nil }
            end
        end
    end
    return nil
end

local function loadDll()
    if run ~= nil then return run ~= false end
    local ok = package and package.loadlib
    local dll = dllDir .. "mjolnir_lobby.dll"
    enable = ok and package.loadlib(dll, "mjolnir_bots_enable") or false
    run = ok and package.loadlib(dll, "mjolnir_sim_script") or false
    setTeams = ok and package.loadlib(dll, "mjolnir_bots_teams") or false
    put = ok and package.loadlib(dll, "mjolnir_request_put") or false
    botsSnapshot = ok and package.loadlib(dll, "mjolnir_bots_snapshot") or false
    return run ~= false
end

local function readNativeAi()
    local fn = nativeReaderOverride or botsSnapshot
    if not fn then return nil end
    local ok, packed = pcall(fn)
    if not ok or type(packed) ~= "string" then return nil end
    local snap = Bots.decodeNative(packed)
    return snap
end

--- Hands `text` to the DLL as its request file `file`: in memory
--- (mjolnir_request_put), or written beside it by a DLL without that export.
--- On a PC with Windows Defender's real-time scan, the DLL opening a file a
--- moment after Lua wrote it waited ~5 ms. `keep` serves every read until
--- the next hand.
local function hand(file, text, keep)
    if put then
        local ok, held = pcall(put, file, text, nil, keep and true or false)
        if ok and held == true then return true end
    end
    local f = io.open(dllDir .. file, "wb")
    if not f then return false end
    f:write(text)
    f:close()
    return true
end

--- Each side's campaign team plays for its multiplayer team (`on`), or the
--- DLL puts the simulation's own code back.
local function teamTable(on)
    if not (loadDll() and setTeams) then return false end
    local rows = {}
    if on then
        for _, side in pairs(Bots.SIDES) do rows[#rows + 1] = string.format("%d %d\n", side.campaign, side.multiplayer) end
    end
    if not hand("bot_teams.txt", table.concat(rows), true) then return false end
    pcall(setTeams)
    return true
end

--- Run script lines on the simulation thread (MJOLNIRLevelLoader's
--- sim_script.lua does the same; the DLL skips an id it has run).
local function script(lines)
    if not loadDll() then return false end
    scriptId = scriptId + 1
    if not hand("script.txt", tostring(scriptId) .. "\n" .. table.concat(lines, "\n") .. "\n") then return false end
    pcall(run)
    return true
end

local function address(actor)
    local ok, a = pcall(function() return actor:GetAddress() end)
    return ok and a or nil
end

--- Every AI biped actor there is comes from Scripts/bipeds.lua, which has
--- watched for them since the mod loaded: the pools a map makes as it loads
--- and any actor made later, so a match never walks the object array for them.
--- The pools were found with FindAllOf when bots started (about 160 ms for the
--- seven classes in a match), and a Spartan bot went unseen when no Spartan
--- existed yet to say where its class was (Forge on Yoyorast, 2026-11-07).

--- Whether an actor of a class that could hold this match's bots would arrive
--- unseen: only when the watch could not be armed. Then a scan finds it.
local function blind()
    return not Bipeds.armed()
end

--- Scans of the whole object array a match may spend when blind: about 23 ms
--- a class.
local MAX_RESCANS = 3

--- The classes a scan for slot `s`'s bot looks through: its kind's body, or,
--- for a map from before kinds, every class the map has pooled actors of
--- (every class when it has none).
local function classesFor(s)
    local kind = s and s.family and s.family:match("^(%a+)")
    if KIND_CLASS[kind] then return { KIND_CLASS[kind] } end
    local have = {}
    for _, class in ipairs(Bipeds.CLASSES) do
        if next(Bipeds.of(class)) ~= nil then have[#have + 1] = class end
    end
    return #have > 0 and have or Bipeds.CLASSES
end

--- The actors out of the pool at the last read (a pooled actor waits at the
--- origin), by address, each with its class's set. A scan reads these, and
--- reads every actor only of the classes a placement needs (`liveActors`).
local offOrigin = {}

--- How often a scan reads every pooled actor of every class anyway, in
--- seconds, in case one left the origin unread.
local FULL_SECONDS = 5

--- Read one kept actor: where it is when out of the pool. A gone actor leaves
--- its set.
local function read(set, at, a, out, where, outSets)
    local ok, l = pcall(function()
        if not a:IsValid() then return nil end
        return a:K2_GetActorLocation()
    end)
    if ok and l == nil then
        set[at] = nil
    elseif ok and math.abs(l.X) + math.abs(l.Y) >= 1 then
        out[at], where[at], outSets[at] = a, { l.X, l.Y, l.Z }, set
    end
end

--- Every AI biped out of the pool, and where each stands. Only the actors out
--- at the last read, and every actor of the classes in `full` (nil: none).
--- The step's every use of these is an actor out of the pool, but a placement
--- must see its bot's actor leave it: then its class is read in full. Reading
--- every pooled actor each scan was about 2,200 calls a second for Blood
--- Gulch's 271 bipeds, 13-14 ms/s of the HUD's tick (2026-11-08).
local function liveActors(full)
    local out, where, outSets = {}, {}, {}
    local whole = {}
    for _, class in ipairs(full or {}) do
        local set = Bipeds.of(class)
        if not whole[set] then
            whole[set] = true
            for at, a in pairs(set) do read(set, at, a, out, where, outSets) end
        end
    end
    for at, set in pairs(offOrigin) do
        local a = set[at]
        if a and not whole[set] then read(set, at, a, out, where, outSets) end
    end
    offOrigin = outSets
    return out, where
end

--- An erased AI leaves its actor where it stood, and the next placement may
--- take that actor: it then jumps to the spawn point.
local JUMP_CM = 400

local function jumped(from, to)
    if not (from and to) then return false end
    local dx, dy, dz = to[1] - from[1], to[2] - from[2], to[3] - from[3]
    return dx * dx + dy * dy + dz * dz > JUMP_CM * JUMP_CM
end

local function shuffled(list)
    local out = {}
    for i, v in ipairs(list) do out[i] = v end
    for i = #out, 2, -1 do
        local j = math.random(i)
        out[i], out[j] = out[j], out[i]
    end
    return out
end

--- Start `count` bots. `onSeat(index, name, side)` is told a bot's seat,
--- name and side ("Red" or "Blue" in a team game) each time it is placed:
--- on the floor, alive. `opts`:
---   kind, level  the host's BOT TYPE and BOT DIFFICULTY (Bots.KINDS, LEVELS)
---   isPlayer     isPlayer(address): whether an actor is a player's biped
---   teams        a team game: each bot plays for red or blue
---   onKill       onKill(killer, victim, death): a bot killed a bot, which
---                no incident reports; `death` is { by, actor, damage,
---                modifier }, the two actors and the incident's damage fields
---   map          the map's code, whose bots.json says where its squads stand
function Bots.begin(count, now, onSeat, opts)
    opts = opts or {}
    if not loadDll() then
        log("bots: MJOLNIRLobby's DLL is not there; no bots")
        return false
    end
    if enable then pcall(enable) end
    -- A free-for-all clears what a team game before it asked for.
    if not teamTable(opts.teams) and opts.teams then
        log("bots: MJOLNIRLobby's DLL cannot give bots a team; they fight both sides")
    end
    -- Actors of earlier maps go. Without the watch, the pools are found the old
    -- way, once.
    Bipeds.prune()
    if blind() then
        for _, class in ipairs(Bipeds.CLASSES) do Bipeds.scan(class) end
    end
    math.randomseed(os.time())
    local level = opts.level or Bots.LEGENDARY
    local map = readBotsFile(opts.map) or {}
    -- The first scan reads every actor.
    offOrigin = {}
    state = { slots = {}, onSeat = onSeat, onKill = opts.onKill or function() end, retired = {}, nextScan = 0,
        nextFull = 0, placing = nil, names = shuffled(Bots.NAMES), kind = opts.kind or 0,
        isPlayer = opts.isPlayer or function() return false end, teams = opts.teams and true or false,
        level = Bots.LEVELS[level + 1] or Bots.LEVELS[Bots.LEGENDARY + 1],
        starts = map.starts, areas = map.areas, tasks = map.tasks, began = now, rescans = 0 }
    Bots.resize(count, now)
    log(string.format("bots: %d bot(s) for this match%s; %s; %d biped actors known%s", count,
        opts.teams and ", on red and blue" or "",
        state.starts and string.format("each placed on the best of %d starts", #state.starts)
            or "no bots.json: each keeps its squad's start",
        Bipeds.count(), blind() and " (scanned: no watch)" or ""))
    return true
end

--- Change how many bots play, keeping the ones there are: new seats are
--- placed as usual, the last ones past `count` are erased from the world.
--- Returns the seats taken out, so their rows can leave the board.
function Bots.resize(count, now)
    if not state then return {} end
    local removed = {}
    local lines = {}
    while #state.slots > count do
        local s = table.remove(state.slots)
        if state.placing == s then state.placing = nil end
        if s.addr then state.retired[s.addr] = true end
        -- A dead bot's squad may be another bot's by now.
        if s.status == "alive" or s.status == "placing" then
            lines[#lines + 1] = string.format("(ai_erase %s)", s.squad)
        end
        if s.seated then removed[#removed + 1] = s.index end
    end
    for k = #state.slots, count - 1 do
        local kind = state.kind >= Bots.MIXED and Bots.KINDS[k % #Bots.KINDS + 1]
            or Bots.KINDS[state.kind + 1] or Bots.KINDS[1]
        -- A slot's squad is `<family>_<j>`: `j` is picked at each placement
        -- (pickSquad), `k` on a map without bots.json. Older maps name their
        -- squads `<kind>_<k>` (before levels) or `bot_<k>` (before kinds).
        local family = kind .. "_" .. state.level
        state.slots[#state.slots + 1] = {
            k = k, index = Bots.BASE + k, name = state.names[(k % #state.names) + 1] .. " (bot)",
            family = family, primary = family, j = k, squad = family .. "_" .. k,
            fallbacks = { kind, "bot" },
            status = "waiting", nextAt = now + 1 + (k - #state.slots) * 0.5,
        }
    end
    if #lines > 0 then script(lines) end
    return removed
end

--- How many bots this match has asked for.
function Bots.count()
    return state and #state.slots or 0
end

--- No more bots: every one placed is erased, and AI units have no
--- multiplayer team again.
function Bots.stop()
    if state then
        Bots.resize(0, 0)
        if state.teams then teamTable(false) end
    end
    state = nil
    offOrigin = {}
end

function Bots.active()
    return state ~= nil
end

function Bots.isBot(index)
    return type(index) == "number" and index >= Bots.BASE
end

local function slotOf(index)
    if not state or not Bots.isBot(index) then return nil end
    return state.slots[index - Bots.BASE + 1]
end

--- The bot seat an AI biped's actor holds, or nil.
function Bots.seatOf(actor)
    if not state or not actor then return nil end
    local at = address(actor)
    if not at then return nil end
    for _, s in ipairs(state.slots) do
        if s.status == "alive" and s.addr == at then return s.index end
    end
    return nil
end

--- The bot seat whose body an actor is, or was while that body lies there: a
--- death's report can name a bot that died first.
function Bots.ownerOf(actor)
    local seat = Bots.seatOf(actor)
    if seat or not state or not actor then return seat end
    local at = address(actor)
    -- A player may have it by now: the next scan sees it was in the pool.
    if not at or state.isPlayer(at) then return nil end
    seat = state.retired[at]
    return type(seat) == "number" and seat or nil
end

--- Off the floor until the respawn time has passed, as a player is. Its
--- body stays an actor of the pool's until a placement takes it again.
local function bury(s, now)
    if s.addr then state.retired[s.addr] = s.index end
    s.status, s.addr, s.actor, s.deadAt = "dead", nil, nil, nil
    s.nextAt = now + Bots.RESPAWN_SECONDS
end

--- A bot died (its `Kill` incident, or the HUD's own for a bot's kill).
function Bots.died(index, now)
    local s = slotOf(index)
    if not s or s.status ~= "alive" then return end
    bury(s, now)
end

--- How long a bot's death waits for a player's `Kill` to name it before it
--- is taken for one no incident reports (a fall, its own grenade).
local UNCLAIMED_SECONDS = 2

--- Whether a bot's unit is dead and, when the blow that killed it is the
--- last damage its actor took, who dealt it. The simulation reports no
--- incident when an AI kills an AI; the actor's blueprint keeps each hit's
--- aftermath (`Blam Aftermath Result`: the damage owner, the incident's
--- damage fields, and `bBodyDepleted` on the killing blow).
local function deathOf(actor)
    local okDead, dead = pcall(function() return actor.BlamObjectDamage:IsDead() end)
    if not (okDead and dead) then return nil end
    local death = { actor = actor }
    pcall(function()
        local r = actor["Blam Aftermath Result"]
        if not r.Flags.bBodyDepleted then return end
        death.by = r.DamageOwner.DamageOwnerObject
        death.modifier = r.DamageReportingInfo.Modifier
        death.damage = r.DamageReportingInfo.Type.TagName:ToString()
    end)
    return death
end

--- Bots dead with no incident to say so. Read before any is buried, so two
--- bots that kill each other in one scan both find their killer.
local function deaths(now, live)
    local found = {}
    for _, s in ipairs(state.slots) do
        if s.status == "alive" and live[s.addr] then
            local death = deathOf(s.actor)
            if death then found[#found + 1] = { slot = s, death = death } else s.deadAt = nil end
        end
    end
    local byAddress = {}
    for _, s in ipairs(state.slots) do
        if s.status == "alive" then byAddress[s.addr] = s end
    end
    for _, d in ipairs(found) do
        local s = d.slot
        s.deadAt = s.deadAt or now
        local killer = d.death.by and byAddress[address(d.death.by)]
        if killer and killer ~= s then
            pcall(state.onKill, killer.index, s.index, d.death)
            bury(s, now)
        elseif now - s.deadAt >= UNCLAIMED_SECONDS then
            bury(s, now)
        end
    end
end

--- AI stand at their firing positions until they see someone. A bot is
--- given somewhere to be every so often: mostly an enemy it is made aware
--- of, otherwise one of the map's areas (task `area_<k>`) to walk to
--- (level.rs bots_finish). An enemy human is hunted (task `hunt`, which
--- keeps near the players); an enemy bot, in a team game, is not a player,
--- so the bot walks to an area knowing where that bot is.
---
--- Each order wakes the bot's body first. A bot's physics can fall asleep
--- where it stands: its AI goes on thinking and taking orders, but the body
--- neither moves nor turns, even when shot, until something wakes it
--- (docs/bots.md "Why bots stand still"; seen for minutes on Blood Gulch).
Bots.AREAS = 16
local ROAM_MIN, ROAM_MAX = 8, 16
--- How often an order is a hunt (an enemy, wherever they are) rather than a
--- walk to a random area.
local HUNT_SHARE = 0.75
--- The most lines one round of orders sends: the DLL runs at most 16 lines a
--- tick, and a placement in the same step adds three.
local ROAM_LINES = 13

--- Someone for bot `s` to go after: a human player (as `player_get` counts
--- them) or, in a team game, a bot of the other side (its squad). A human
--- whose side is not known yet is no one's enemy in a team game.
local function pickEnemy(s, humans)
    local enemies = {}
    for _, h in ipairs(humans) do
        if not s.side or (h.team and h.team ~= s.side) then enemies[#enemies + 1] = { nth = h.nth } end
    end
    if s.side then
        for _, o in ipairs(state.slots) do
            if o.status == "alive" and o.side and o.side ~= s.side then enemies[#enemies + 1] = { squad = o.squad } end
        end
    end
    return #enemies > 0 and enemies[math.random(#enemies)] or nil
end

local function roam(now, humans)
    local lines = {}
    for _, s in ipairs(state.slots) do
        if s.status == "alive" and now >= (s.roamAt or 0) and #lines + 3 <= ROAM_LINES then
            s.roamAt = now + ROAM_MIN + math.random() * (ROAM_MAX - ROAM_MIN)
            local enemy = math.random() < HUNT_SHARE and pickEnemy(s, humans) or nil
            lines[#lines + 1] = string.format("(object_wake_physics (ai_get_unit %s))", s.squad)
            if enemy and enemy.nth then
                lines[#lines + 1] = string.format("(ai_set_task %s mjolnir_bots hunt)", s.squad)
                lines[#lines + 1] = string.format("(ai_magically_see_object %s (player_get %d))", s.squad, enemy.nth)
            else
                lines[#lines + 1] = string.format("(ai_set_task %s mjolnir_bots area_%d)", s.squad, math.random(Bots.AREAS) - 1)
                if enemy then lines[#lines + 1] = string.format("(ai_magically_see %s %s)", s.squad, enemy.squad) end
            end
        end
    end
    if #lines > 0 then script(lines) end
end

--- The side with fewer players, humans and bots; on a tie, the one with
--- fewer humans (a human plays better than a bot), else Blue.
local function chooseSide(humans)
    local all, people = { Red = 0, Blue = 0 }, { Red = 0, Blue = 0 }
    for _, h in ipairs(humans) do
        if all[h.team] then all[h.team], people[h.team] = all[h.team] + 1, people[h.team] + 1 end
    end
    for _, s in ipairs(state.slots) do
        if s.side then all[s.side] = all[s.side] + 1 end
    end
    if all.Red ~= all.Blue then return all.Red < all.Blue and "Red" or "Blue" end
    if people.Red ~= people.Blue then return people.Red < people.Blue and "Red" or "Blue" end
    return "Blue"
end

--- Where a bot comes in, from the map's bots.json (docs/bots.md "Where bots
--- spawn"). A side has no base of its own: a converted map's player spawns
--- are neutral, and a team game's first spawn lands at either end. So a bot
--- comes in where its side is, as the game's own respawns bring players in:
--- clear of its enemies, then near its side. In order:
---   1. a free squad of its kind (none another bot out holds);
---   2. never onto anyone (CROWD_CM);
---   3. with an enemy about: a start no enemy is within DANGER_CM of, or
---      failing that the ones farthest from the enemies (within SPREAD_CM);
---   4. with its side about, and enemies all clear: the starts nearest one of
---      its side (within NEAR_CM of the nearest);
---   5. with no one about at all, its own squad `k`, the bake's farthest-first
---      order; otherwise one of what is left at random.
local WU = 30.48 * 10
local CROWD_CM = 2 * WU
local DANGER_CM = 25 * WU
local SPREAD_CM = 10 * WU
local NEAR_CM = 8 * WU
--- The first bots wait this long for the humans' first spawn: placed before a
--- human is known, a bot could come in beside an enemy.
local HUMANS_WAIT = 5

local function position(actor)
    local ok, l = pcall(function()
        if not (actor and actor:IsValid()) then return nil end
        return actor:K2_GetActorLocation()
    end)
    return ok and l and { l.X, l.Y, l.Z } or nil
end

local function nearest(p, list)
    local best = math.huge
    for _, q in ipairs(list) do
        local dx, dy, dz = p[1] - q[1], p[2] - q[2], p[3] - q[3]
        best = math.min(best, dx * dx + dy * dy + dz * dz)
    end
    return math.sqrt(best)
end

local function filter(list, test)
    local out = {}
    for _, j in ipairs(list) do
        if test(j) then out[#out + 1] = j end
    end
    return out
end

--- The squad index slot `s` is placed on.
local function pickSquad(s, humans, at)
    local starts = state.starts
    if not starts or s.family ~= s.primary then return s.k end
    local taken = {}
    for _, o in ipairs(state.slots) do
        if o ~= s and o.family == s.family and (o.status == "alive" or o.status == "placing") then taken[o.j] = true end
    end
    local free = {}
    for j = 0, #starts - 1 do
        if not taken[j] and not (s.bad and s.bad[j]) then free[#free + 1] = j end
    end
    if #free == 0 then return nil end

    local everyone, enemies, friends = {}, {}, {}
    local function add(p, side)
        if not p then return end
        everyone[#everyone + 1] = p
        if not state.teams or (side and side ~= s.side) then
            enemies[#enemies + 1] = p
        elseif side then
            friends[#friends + 1] = p
        end
    end
    for _, h in ipairs(humans) do
        -- A human whose side is not known yet is no one's enemy or friend.
        if h.biped and not h.dead then add(position(h.biped), state.teams and h.team or nil) end
    end
    for _, o in ipairs(state.slots) do
        if o ~= s and o.status == "alive" then add(at[o.addr], o.side) end
    end
    if type(state.nativeUnits) == "table" and not state.teams then
        for _, u in ipairs(state.nativeUnits) do
            local dup = false
            for _, p in ipairs(everyone) do
                local dx, dy = p[1] - u.at[1], p[2] - u.at[2]
                if dx * dx + dy * dy < 2500 then dup = true; break end
            end
            if not dup then add(u.at, nil) end
        end
    end
    local function from(j, list) return nearest(starts[j + 1], list) end

    local picks = filter(free, function(j) return from(j, everyone) >= CROWD_CM end)
    if #picks == 0 then picks = free end
    local clear = true
    if #enemies > 0 then
        local safe = filter(picks, function(j) return from(j, enemies) >= DANGER_CM end)
        if #safe > 0 then
            picks = safe
        else
            clear = false
            local far = 0
            for _, j in ipairs(picks) do far = math.max(far, from(j, enemies)) end
            picks = filter(picks, function(j) return from(j, enemies) >= far - SPREAD_CM end)
        end
    end
    if clear and #friends > 0 then
        local close = math.huge
        for _, j in ipairs(picks) do close = math.min(close, from(j, friends)) end
        picks = filter(picks, function(j) return from(j, friends) <= close + NEAR_CM end)
    elseif #everyone == 0 then
        for _, j in ipairs(picks) do
            if j == s.k then return j end
        end
    end
    return picks[math.random(#picks)]
end

--- A bot that stays put is sent to an area that does not hold it, and if it
--- still stays put under that order it is placed again: a bot jammed (an
--- elite under a lintel), asleep, idle under its orders, or lost where the
--- simulation finds it on no sector (docs/bots.md "Bots frozen in place").
--- A bot that waits at a firing position or fights in one place walks off
--- when sent away; a stuck one cannot. Needs the areas from the map's
--- bots.json, which bakes write since 2026-10-31, the bakes that also lower
--- the copy of a map's collision that lost bots on Blood Gulch.
local STAY_SECONDS = 40
--- Wandering this near where it began counts as staying put: a lost bot
--- walks about the room it is in.
local STAY_CM = 6 * WU
--- How long the order sending a bot away has to get it moving.
local SEND_SECONDS = 15
--- How far outside an area's extent still counts as in it.
local AREA_SLACK_CM = 2 * WU

local function inTask(p, task)
    for _, a in ipairs(state.tasks[task + 1] or {}) do
        local box = state.areas[a]
        if box and p[1] >= box[1] - AREA_SLACK_CM and p[1] <= box[3] + AREA_SLACK_CM
            and p[2] >= box[2] - AREA_SLACK_CM and p[2] <= box[4] + AREA_SLACK_CM then
            return true
        end
    end
    return false
end

--- Send away, or place again, the first bot found staying put; true when a
--- line went to the simulation. Only a bot whose actor has been seen to move
--- since it was placed: a placement sometimes takes an actor that stays on
--- the start while the bot walks off (on Blood Gulch, 2026-10-31, six of the
--- first eight bots in one match), and placing that bot again only takes
--- another such actor (one bot five times in five minutes).
local function unstick(now, where)
    if not (state.areas and state.tasks) then return false end
    for _, s in ipairs(state.slots) do
        local p = s.status == "alive" and where[s.addr]
        local from = s.placedWhere
        if p and not s.moved and from then
            local dx, dy = p[1] - from[1], p[2] - from[2]
            s.moved = dx * dx + dy * dy > WU * WU
        end
        if p and s.moved then
            local dx, dy = p[1] - (s.stayAt or p)[1], p[2] - (s.stayAt or p)[2]
            if not s.stayAt or dx * dx + dy * dy > STAY_CM * STAY_CM then
                s.stayAt, s.stayFrom, s.sentTo = p, now, nil
            elseif s.sentTo and now - s.sentAt >= SEND_SECONDS then
                if inTask(p, s.sentTo) then
                    -- It got where it was sent.
                    s.stayAt, s.stayFrom, s.sentTo = p, now, nil
                else
                    log(string.format("bots: %s stayed %.0f s by (%.0f, %.0f), %.0f s of it sent to area_%d; placing it again",
                        s.name, now - s.stayFrom, p[1], p[2], now - s.sentAt, s.sentTo))
                    script({ string.format("(ai_erase %s)", s.squad) })
                    state.retired[s.addr] = true
                    s.status, s.addr, s.actor, s.deadAt, s.stayAt, s.sentTo = "waiting", nil, nil, nil, nil, nil
                    s.nextAt = now + 1
                    return true
                end
            elseif not s.sentTo and now - s.stayFrom >= STAY_SECONDS then
                local away = {}
                for k = 0, #state.tasks - 1 do
                    if not inTask(p, k) then away[#away + 1] = k end
                end
                if #away > 0 then
                    s.sentTo, s.sentAt = away[math.random(#away)], now
                    -- No roaming order until the send has had its time.
                    s.roamAt = now + SEND_SECONDS + 1
                    script({ string.format("(object_wake_physics (ai_get_unit %s))", s.squad),
                        string.format("(ai_set_task %s mjolnir_bots area_%d)", s.squad, s.sentTo) })
                    return true
                end
            end
        end
    end
    return false
end

local function step(now, humans, live, where)
    -- A retired actor that went back to the pool may be handed out again.
    for at in pairs(state.retired) do
        if not live[at] then state.retired[at] = nil end
    end
    local taken = {}
    for _, s in ipairs(state.slots) do
        if s.status == "alive" then
            if not live[s.addr] then
                -- Gone without a kill we saw (a fall out of the world).
                bury(s, now)
            else
                taken[s.addr] = true
            end
        end
    end
    deaths(now, live)
    if not state.placing then
        if unstick(now, where) then return end
        roam(now, humans)
    end
    local p = state.placing
    if p then
        for at, actor in pairs(live) do
            -- Out of the pool since the ai_place, or teleported (a jump between
            -- two scans no one runs) onto the spawn.
            local fresh = not p.before[at] and not state.retired[at]
            local teleported = p.before[at] and jumped(state.lastWhere and state.lastWhere[at], where[at])
            if not taken[at] and (fresh or teleported) and not state.isPlayer(at) then
                p.status, p.addr, p.actor = "alive", at, actor
                p.stayAt, p.sentTo, p.moved, p.placedWhere = nil, nil, false, where[at]
                -- Failed tries count toward one placement only.
                p.tries, p.bad = 0, nil
                -- A few seconds to look around where it spawned first.
                p.roamAt = now + 3 + math.random() * 4
                state.placing = nil
                p.seated = true
                pcall(state.onSeat, p.index, p.name, p.side)
                return
            end
        end
        if now - p.placedAt > PLACE_TIMEOUT then
            -- It may be standing there unseen: look before placing another.
            -- The next scan finds it new, if it came.
            if blind() and state.rescans < MAX_RESCANS and not p.rescanned then
                p.rescanned, state.rescans = true, state.rescans + 1
                for _, class in ipairs(classesFor(p)) do Bipeds.scan(class) end
                return
            end
            p.rescanned = nil
            p.tries = (p.tries or 0) + 1
            state.placing = nil
            if state.starts and p.family == p.primary then
                -- The map's bots.json lists this squad, so the map has it: another
                -- one next time. Should it have come after all, nothing would
                -- ever direct it, so it goes, unless it is someone else's now.
                local shared = false
                for _, o in ipairs(state.slots) do
                    if o ~= p and o.squad == p.squad and (o.status == "alive" or o.status == "placing") then shared = true end
                end
                if not shared then script({ string.format("(ai_erase %s)", p.squad) }) end
                p.bad = p.bad or {}
                p.bad[p.j] = true
                if p.tries >= 4 then
                    p.status = "missing"
                    log(string.format("bots: %s never appeared, nor three other squads", p.squad))
                else
                    p.status, p.nextAt = "waiting", now + 1
                end
            elseif p.tries >= 2 and #p.fallbacks > 0 then
                -- A map baked before levels (or kinds) names its squads so.
                p.family, p.tries, p.status, p.nextAt = table.remove(p.fallbacks, 1), 0, "waiting", now
            elseif p.tries >= 2 then
                p.status = "missing"
                log(string.format("bots: %s never appeared; this map has no such squad", p.squad))
            else
                p.status, p.nextAt = "waiting", now + 1
            end
        end
        return
    end
    -- The first bots wait for the humans' first spawn, for a few seconds.
    if state.starts and now - state.began < HUMANS_WAIT then
        for _, h in ipairs(humans) do
            if not h.biped and not h.dead then return end
        end
    end
    for _, s in ipairs(state.slots) do
        if (s.status == "waiting" or s.status == "dead") and now >= s.nextAt then
            -- A side is chosen when a bot is first placed, when the humans'
            -- sides are known, and kept for the match.
            if state.teams and not s.side then s.side = chooseSide(humans) end
            local j = pickSquad(s, humans, where)
            if not j then
                s.status = "missing"
                log(string.format("bots: no %s squad left for %s", s.family, s.name))
                return
            end
            s.j, s.squad = j, s.family .. "_" .. j
            if state.starts then
                local start = state.starts[j + 1]
                log(string.format("bots: %s%s comes in on %s at (%.0f, %.0f)", s.name,
                    s.side and (" (" .. s.side .. ")") or "", s.squad, start and start[1] or 0, start and start[2] or 0))
            end
            -- The squad's team before it is placed, which its new actor takes:
            -- placed covenant and moved after, a blue bot was red for a tick,
            -- and a blue Spartan could keep the red armour MJOLNIRLevelLoader
            -- tinted it as it appeared.
            local lines = {}
            if s.side then lines[1] = string.format("(ai_set_team %s %s)", s.squad, Bots.SIDES[s.side].team) end
            lines[#lines + 1] = string.format("(ai_place %s)", s.squad)
            -- Active wherever it is: AI far from every player otherwise idle, and
            -- a bot hunting across the map must not.
            lines[#lines + 1] = string.format("(ai_force_active %s true)", s.squad)
            if script(lines) then
                -- Whatever is out already is not this bot.
                s.status, s.placedAt, s.before = "placing", now, where
                state.placing = s
            end
            return
        end
    end
end

--- `humans`: the match's human players in seat order, each `{ nth, team,
--- biped, dead }`: `player_get <nth>` is that player (it counts the players
--- there are), `team` is "Red", "Blue" or nil, and `biped` their biped's actor
--- since they last spawned.
--- The classes a scan reads in full. A bot being placed: its own class, so
--- its actor is seen leaving the pool. Nothing else changes while it is
--- placed, so what the scan sees agrees with the actors out when it began
--- (`before`), which is how a placement tells its actor from the others. A
--- bot due to be placed: its class, so `before` holds every actor of it
--- already out. Otherwise every class every FULL_SECONDS, and none between.
local function fullClasses(now, nativeActive)
    local p = state.placing
    if p then return classesFor(p) end
    if now >= state.nextFull then
        state.nextFull = now + FULL_SECONDS
        if not nativeActive then return Bipeds.CLASSES end
    end
    local list = nil
    for _, s in ipairs(state.slots) do
        if (s.status == "waiting" or s.status == "dead") and now >= s.nextAt then
            list = list or {}
            for _, class in ipairs(classesFor(s)) do list[#list + 1] = class end
        end
    end
    return list
end

function Bots.tick(now, humans)
    if not state or now < state.nextScan then return end
    state.nextScan = now + SCAN_SECONDS
    local native = readNativeAi()
    state.nativeUnits = native and native.units or nil
    state.nativeTick = native and native.tick or nil
    local live, where = liveActors(fullClasses(now, native ~= nil))
    step(now, humans or {}, live, where)
    -- Where each actor stood this scan, for the next one's teleport test.
    if state then state.lastWhere = where end
end

--- The seats of every bot that has been placed, with their names and sides.
function Bots.seats()
    local out = {}
    if not state then return out end
    for _, s in ipairs(state.slots) do
        if s.seated then out[#out + 1] = { index = s.index, name = s.name, alive = s.status == "alive", side = s.side } end
    end
    return out
end

--- The kind of bot the host chose: `bot_type` in the game settings line
--- (an index into Bots.KINDS, or Bots.MIXED), Spartans without one.
function Bots.wantedKind(loaderDir)
    local f = io.open(loaderDir .. "\\variant_settings.txt", "rb")
    if not f then return 0 end
    local n = tonumber((f:read("*a") or ""):match("bot_type=(%d+)"))
    f:close()
    return math.min(n or 0, Bots.MIXED)
end

--- The difficulty the host chose: `bot_level` in the game settings line
--- (an index into Bots.LEVELS), Legendary without one.
function Bots.wantedLevel(loaderDir)
    local f = io.open(loaderDir .. "\\variant_settings.txt", "rb")
    if not f then return Bots.LEGENDARY end
    local n = tonumber((f:read("*a") or ""):match("bot_level=(%d+)"))
    f:close()
    return math.min(n or Bots.LEGENDARY, #Bots.LEVELS - 1)
end

--- How many bots the host asked for: `bots` in the game settings line
--- MJOLNIRLobby writes for the loader (variant_settings.txt), 0 without it.
function Bots.wanted(loaderDir)
    local f = io.open(loaderDir .. "\\variant_settings.txt", "rb")
    if not f then return 0 end
    local n = tonumber((f:read("*a") or ""):match("bots=(%d+)"))
    f:close()
    return math.min(n or 0, 15)
end

return Bots
