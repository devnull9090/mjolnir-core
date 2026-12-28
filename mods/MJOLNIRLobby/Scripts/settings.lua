-- MJOLNIR Lobby: the host's game settings (docs/host_game_settings.md).
--
-- What CE's EDIT GAMETYPES pages let a host change, limited to what has
-- been seen working in game: each option names the variant fields it sets
-- (MJOLNIRLevelLoader's variant_settings.lua patches them in), its choices
-- in CE's own steps, and the help line the settings screen shows. The
-- choices are kept per game type only where CE kept them (the score to
-- win); everything else carries over between game types, as in CE.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Settings = {}
local descriptors = {}
local MAP_GRENADES, MAP_POWERUPS, MAP_DEFAULT = 1, 8, 31
local WEAPON_MAP = 254
local JUMP_ORIGINAL = 100
local VEHICLE_CUSTOM = 8
local WARFARE, SCORES, TEAM, VEHICLE_TYPES

function Settings.registerModes(modes)
    for id, mode in pairs(modes or {}) do descriptors[id] = mode end
end

local function choices(values, text)
    local out = {}
    for _, v in ipairs(values) do out[#out + 1] = { value = v, text = text(v) } end
    return out
end

-- Rebuild the display choices when the game language is available or changes.
-- The persisted values and the wire format always use the same numeric IDs.
function Settings.localize()
    -- A bundled mode may supply fixed rules from the loader. Keep its numeric
    -- choices untouched and only replace the presentation in this Lua state.
    WARFARE = {
        score = {
            label = L("lobby.settings.warfare.control", "CONTROL TO WIN"),
            help = L("lobby.settings.warfare.control_help",
                "Each uncontested owned site gives one team control point per second."),
        },
        time_limit = {
            text = L("lobby.settings.warfare.time", "20 MINUTES OF COMBAT"),
            help = L("lobby.settings.warfare.time_help",
                "The combat clock begins after insertion. The highest control score wins at the limit."),
        },
        respawn = {
            text = L.plural("lobby.settings.seconds", 5, "{count} SECOND", "{count} SECONDS"),
            help = L("lobby.settings.warfare.respawn_help", "Respawn at your permanent team base after five seconds."),
        },
        suicide_penalty = {
            text = L("lobby.settings.no_penalty", "NONE"),
            help = L("lobby.settings.warfare.penalty_help", "All deaths use the same five-second respawn."),
        },
    }

    Settings.PAGES = {
        L("lobby.settings.page.game", "GAME"),
        L("lobby.settings.page.players", "PLAYERS"),
        L("lobby.settings.page.items", "ITEMS"),
        L("lobby.settings.page.red", "RED VEHICLES"), L("lobby.settings.page.blue", "BLUE VEHICLES"),
    }

    local function duration(n)
        return L.plural("lobby.settings.seconds", n, "{count} SECOND", "{count} SECONDS")
    end
    local function seconds(n) return n == 0 and L("lobby.settings.instant", "INSTANT") or duration(n) end
    local function penalty(n) return n == 0 and L("lobby.settings.no_penalty", "NONE") or duration(n) end
    local function minutes(n)
        return n == 0 and L("lobby.settings.none", "NONE")
            or L.plural("lobby.settings.minutes", n, "{count} MINUTE", "{count} MINUTES")
    end
    local function yesNo(v) return v == 1 and L("lobby.settings.yes", "YES") or L("lobby.settings.no", "NO") end
    local function onOff(v) return v == 1 and L("lobby.settings.on", "ON") or L("lobby.settings.off", "OFF") end

    -- Scores to win, per game type (CE's steps); the default is what the
    -- installed variant was written with.
    SCORES = {
        slayer = { label = L("lobby.settings.kills", "KILLS TO WIN"), values = { 5, 10, 15, 25, 50 }, default = 25,
            help = L("lobby.settings.help.slayer", "The first player to this many kills wins.") },
        team_slayer = { label = L("lobby.settings.kills", "KILLS TO WIN"), values = { 10, 25, 50, 75, 100 }, default = 50,
            help = L("lobby.settings.help.team_slayer", "The first team to this many kills wins.") },
        ctf = { label = L("lobby.settings.captures", "CAPTURES TO WIN"), values = { 1, 3, 5, 10, 15 }, default = 3,
            help = L("lobby.settings.help.ctf", "The first team to capture the enemy flag this many times wins.") },
        assault = { label = L("lobby.settings.captures", "CAPTURES TO WIN"), values = { 1, 3, 5, 10, 15 }, default = 3,
            help = L("lobby.settings.help.assault", "The first team to capture the flag this many times wins.") },
        neutral_flag = { label = L("lobby.settings.captures", "CAPTURES TO WIN"), values = { 1, 3, 5, 10, 15 }, default = 3,
            help = L("lobby.settings.help.neutral_flag", "Take the shared flag to your return post this many times to win.") },
        neutral_bomb = { label = L("lobby.settings.plants", "PLANTS TO WIN"), values = { 1, 3, 5, 10, 15 }, default = 3,
            help = L("lobby.settings.help.neutral_bomb", "Deliver the shared objective to an enemy bomb site this many times to win.") },
    }

    -- Starting weapons: the values of the variant's primary and secondary weapon
    -- traits. A weapon is its place in the game's multiplayer weapon list (the
    -- multiplayer globals' object type list; `trait_weapons` in
    -- defs/level/palette-map.json, which tools/tests/test_game_settings.lua
    -- holds this table to), 254 leaves the weapon to the map's starting profile
    -- and 255 is no weapon (docs/re/megalo_engine.md, "What a player spawns
    -- holding"). The two weapons of the list that no level places are left out.
    local WEAPON_NONE = 255
    Settings.WEAPONS = {
        { value = 0, type = "assault_rifle", text = L("lobby.settings.weapon.assault_rifle", "ASSAULT RIFLE") },
        { value = 1, type = "battle_rifle", text = L("lobby.settings.weapon.battle_rifle", "BATTLE RIFLE") },
        { value = 2, type = "smg", text = L("lobby.settings.weapon.smg", "SMG") },
        { value = 3, type = "magnum", text = L("lobby.settings.weapon.magnum", "MAGNUM") },
        { value = 4, type = "sniper_rifle", text = L("lobby.settings.weapon.sniper_rifle", "SNIPER RIFLE") },
        { value = 5, type = "shotgun", text = L("lobby.settings.weapon.shotgun", "SHOTGUN") },
        { value = 6, type = "rocket_launcher", text = L("lobby.settings.weapon.rocket_launcher", "ROCKET LAUNCHER") },
        { value = 7, type = "plasma_rifle", text = L("lobby.settings.weapon.plasma_rifle", "PLASMA RIFLE") },
        { value = 8, type = "plasma_rifle_red", text = L("lobby.settings.weapon.plasma_rifle_red", "BRUTE PLASMA RIFLE") },
        { value = 9, type = "plasma_pistol", text = L("lobby.settings.weapon.plasma_pistol", "PLASMA PISTOL") },
        { value = 10, type = "needler", text = L("lobby.settings.weapon.needler", "NEEDLER") },
        { value = 11, type = "needle_rifle", text = L("lobby.settings.weapon.needle_rifle", "NEEDLE RIFLE") },
        { value = 13, type = "fuel_rod_gun", text = L("lobby.settings.weapon.fuel_rod_gun", "FUEL ROD GUN") },
        { value = 14, type = "beam_rifle", text = L("lobby.settings.weapon.beam_rifle", "BEAM RIFLE") },
        { value = 15, type = "energy_sword", text = L("lobby.settings.weapon.energy_sword", "ENERGY SWORD") },
        { value = 16, type = "sentinel_gun", text = L("lobby.settings.weapon.sentinel_gun", "SENTINEL BEAM") },
    }

    --- MAP DEFAULT, NONE, then every weapon.
    local function weaponChoices()
        local out = {
            { value = WEAPON_MAP, text = L("lobby.settings.weapon.map", "MAP DEFAULT") },
            { value = WEAPON_NONE, text = L("lobby.settings.weapon.none", "NONE") },
        }
        for _, w in ipairs(Settings.WEAPONS) do out[#out + 1] = { value = w.value, text = w.text } end
        return out
    end

    -- JUMP HEIGHT, as the variant's jump trait: percent of the shipped speed.
    local JUMP_HALO_3 = 134

    Settings.OPTIONS = {
        {
            id = "score", page = 1,
            -- label, choices, default and help come from SCORES per game type.
        },
        {
            id = "time_limit", page = 1, label = L("lobby.settings.time_limit", "TIME LIMIT"),
            choices = choices({ 0, 5, 10, 15, 20, 25, 30, 45 }, minutes), default = 0,
            help = L("lobby.settings.help.time_limit", "The round ends when the time runs out; the highest score wins."),
        },
        {
            id = "respawn", page = 2, label = L("lobby.settings.respawn", "RESPAWN TIME"),
            choices = choices({ 0, 5, 10, 15 }, seconds), default = 5,
            help = L("lobby.settings.help.respawn", "How long a player waits to spawn again after dying."),
        },
        {
            id = "suicide_penalty", page = 2, label = L("lobby.settings.suicide_penalty", "SUICIDE PENALTY"),
            choices = choices({ 0, 5, 10, 15 }, penalty), default = 5,
            help = L("lobby.settings.help.suicide_penalty", "Added to the respawn time after a player kills themselves."),
        },
        {
            id = "shields", page = 2, label = L("lobby.settings.shields", "SHIELDS"),
            choices = choices({ 1, 0 }, onOff), default = 1,
            help = L("lobby.settings.help.shields", "With shields off, every player has only their health."),
        },
        {
            -- Sprint is an equipment tag the globals tag gives every player
            -- (a player representation's intrinsic equipment), not a variant
            -- field: `sprint=0` rides the settings line and MJOLNIRLobby's DLL
            -- takes that reference out for the match on every machine. (The
            -- variant's "ability usage" trait stops sprint too, and with it a
            -- carried overshield or active camouflage.)
            id = "sprint", page = 2, label = L("lobby.settings.sprint", "SPRINT"),
            choices = choices({ 1, 0 }, onOff), default = 1,
            help = L("lobby.settings.help.sprint",
                "With sprint off, nobody can sprint: every player has Halo 1's one running speed."),
        },
        {
            -- The engine's jump trait, a percent of the jump's speed (2.3 world
            -- units a second here). 134 gives Halo 2's and Halo 3's 3.08.
            id = "jump_height", page = 2, label = L("lobby.settings.jump_height", "JUMP HEIGHT"),
            choices = choices({ JUMP_HALO_3, JUMP_ORIGINAL }, function(v)
                return v == JUMP_ORIGINAL and L("lobby.settings.jump_original", "ORIGINAL") or "HALO 3"
            end), default = JUMP_HALO_3,
            help = L("lobby.settings.help.jump_height",
                "HALO 3: jump as high as in Halo 2 and Halo 3. ORIGINAL: this game's own lower jump."),
        },
        {
            id = "invisible", page = 2, label = L("lobby.settings.invisible", "INVISIBLE PLAYERS"),
            choices = choices({ 0, 1 }, yesNo), default = 0,
            help = L("lobby.settings.help.invisible", "Every player is permanently camouflaged."),
        },
        {
            -- AI bots (docs/bots.md), on maps baked with bot squads; MJOLNIRHud
            -- reads `bots` from the settings line on the host.
            id = "bots", page = 2, label = L("lobby.settings.bots", "BOTS"),
            choices = choices({ 0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 15 }, function(n)
                return n == 0 and L("lobby.settings.none", "NONE") or tostring(n)
            end),
            default = 0,
            help = L("lobby.settings.help.bots",
                "AI players that join the match, on maps built for them. They do not take a player's seat."),
        },
        {
            -- MJOLNIRHud's Bots.KINDS, in order, then MIXED.
            id = "bot_type", page = 2, label = L("lobby.settings.bot_type", "BOT TYPE"),
            choices = choices({ 0, 1, 2, 3, 4 }, function(n)
                return ({
                    L("lobby.settings.bot.spartans", "SPARTANS"),
                    L("lobby.settings.bot.elites", "ELITES"),
                    L("lobby.settings.bot.grunts", "GRUNTS"),
                    L("lobby.settings.bot.jackals", "JACKALS"), L("lobby.settings.bot.mixed", "MIXED"),
                })[n + 1]
            end),
            default = 0,
            help = L("lobby.settings.help.bot_type", "What the bots are. MIXED brings every kind in turn."),
        },
        {
            -- MJOLNIRHud's Bots.LEVELS, in order.
            id = "bot_level", page = 2, label = L("lobby.settings.bot_level", "BOT DIFFICULTY"),
            choices = choices({ 0, 1, 2 }, function(n)
                return ({
                    L("lobby.settings.bot.normal", "NORMAL"),
                    L("lobby.settings.bot.heroic", "HEROIC"),
                    L("lobby.settings.bot.legendary", "LEGENDARY")
                })[n + 1]
            end),
            default = 2,
            help = L("lobby.settings.help.bot_level", "How well the bots aim, as on the campaign's difficulties."),
        },
        {
            -- CE's STARTING EQUIPMENT. CUSTOM is the kit the map's own tags give
            -- each game type, which CE's standard game types play; GENERIC is
            -- the one kit its Pro game types hand out on every map (the level's
            -- `generic_equipment`; MJOLNIRLevelLoader writes it into the variant).
            id = "start_equipment", page = 3, label = L("lobby.settings.start_equipment", "STARTING EQUIPMENT"),
            choices = choices({ 0, 1 }, function(v)
                return v == 1 and L("lobby.settings.generic", "GENERIC") or L("lobby.settings.custom", "CUSTOM")
            end), default = 0,
            help = L("lobby.settings.help.start_equipment",
                "CUSTOM: the weapons the map's designers gave each game type. GENERIC: an assault rifle, a pistol and grenades on every Halo 1 map; a Halo 2 map keeps its own."),
        },
        {
            -- Halo 2's starting weapons: either one named by the host in place
            -- of the map's. MJOLNIRLevelLoader writes the map's kit into the
            -- variant first and the host's line after it, so a named weapon
            -- wins over CUSTOM and GENERIC alike.
            -- `card`: the lobby card's shorter label, so a weapon's name fits
            -- beside it in the card's narrow column (#494).
            id = "primary_weapon", page = 3, label = L("lobby.settings.primary_weapon", "PRIMARY WEAPON"),
                card = L("lobby.settings.primary", "PRIMARY"),
            choices = weaponChoices(), default = WEAPON_MAP,
            help = L("lobby.settings.help.primary_weapon",
                "The weapon every player spawns holding. MAP DEFAULT: the map's own starting weapon."),
        },
        {
            id = "secondary_weapon", page = 3, label = L("lobby.settings.secondary_weapon", "SECONDARY WEAPON"),
                card = L("lobby.settings.secondary", "SECONDARY"),
            choices = weaponChoices(), default = WEAPON_MAP,
            help = L("lobby.settings.help.secondary_weapon",
                "The second weapon every player spawns with. MAP DEFAULT: the map's own, which on many maps is none."),
        },
        {
            id = "grenades", page = 3, label = L("lobby.settings.grenades", "GRENADES ON MAP"),
            choices = choices({ 1, 0 }, yesNo), default = 1,
            help = L("lobby.settings.help.grenades",
                "Whether the map's grenade pickups appear. Players still spawn with grenades."),
        },
        {
            id = "powerups", page = 3, label = L("lobby.settings.powerups", "POWERUPS ON MAP"),
            choices = choices({ 1, 0 }, yesNo), default = 1,
            help = L("lobby.settings.help.powerups", "Whether the map's overshield and active camouflage appear."),
        },
    }

    -- CE's vehicle sets, one per team (MJOLNIRLevelLoader's vehicle_sets.lua
    -- places them; the settings line carries `vehicles.<team>=<set>` and, for a
    -- custom set, `vehicles.<team>.<type>=<count>`). The map's own vehicles for
    -- the game type are DEFAULT; a one-type set places every one of that type the
    -- map allows in the game type; CUSTOM places up to a count of each.
    VEHICLE_TYPES = {
        { "warthog", L("lobby.settings.vehicle.warthog", "WARTHOGS") },
        { "ghost", L("lobby.settings.vehicle.ghost", "GHOSTS") },
        { "scorpion", L("lobby.settings.vehicle.scorpion", "SCORPIONS") },
        { "rwarthog", L("lobby.settings.vehicle.rwarthog", "ROCKET WARTHOGS") },
        { "banshee", L("lobby.settings.vehicle.banshee", "BANSHEES") },
        { "turret", L("lobby.settings.vehicle.turret", "GUN TURRETS") },
    }
    local VEHICLE_SETS = { L("lobby.settings.default", "DEFAULT"), L("lobby.settings.none", "NONE") }
    for _, vehicle in ipairs(VEHICLE_TYPES) do VEHICLE_SETS[#VEHICLE_SETS + 1] = vehicle[2] end
    VEHICLE_SETS[VEHICLE_CUSTOM + 1] = L("lobby.settings.custom", "CUSTOM")
    TEAM = { red = L("lobby.settings.red", "RED"), blue = L("lobby.settings.blue", "BLUE") }
    for page, team in ipairs({ "red", "blue" }) do
        local name = TEAM[team]
        Settings.OPTIONS[#Settings.OPTIONS + 1] = {
            id = "vehicles." .. team, page = 3 + page, label = L("lobby.settings.vehicle_set", "VEHICLE SET"),
            choices = choices({ 0, 1, 2, 3, 4, 5, 6, 7, 8 }, function(v) return VEHICLE_SETS[v + 1] end), default = 0,
            help = L("lobby.settings.help.vehicles",
                "The vehicles on {team}'s side. DEFAULT is the map's own for the game type, as in CE; CUSTOM sets a count of each type.",
                { team = name }),
        }
        for _, t in ipairs(VEHICLE_TYPES) do
            Settings.OPTIONS[#Settings.OPTIONS + 1] = {
                id = "vehicles." .. team .. "." .. t[1], page = 3 + page, label = t[2],
                team = team,   -- shown only while the team's set is CUSTOM
                choices = choices({ 0, 1, 2, 3, 4 }, tostring), default = 0,   -- CE's 0-4
                help = L("lobby.settings.help.vehicle_count",
                    "With a CUSTOM set: how many {vehicles} {team} gets, up to as many as the map has for the game type.",
                    { team = name, vehicles = L.lower(t[2]) }),
            }
        end
    end
end
Settings.localize()

--- The option `id` as shown for game type `mode` (the score depends on it),
--- or nil when it does not apply to that game type.
function Settings.option(id, mode)
    for _, o in ipairs(Settings.OPTIONS) do
        if o.id == id then
            local fixed = ((descriptors[mode] or {}).fixedOptions or {})[id]
            if fixed then
                local words = (mode == "warfare" and WARFARE[id]) or fixed
                return { id = id, key = "fixed." .. mode .. "." .. id, page = o.page,
                    label = words.label or fixed.label or o.label, help = words.help or fixed.help or o.help,
                    choices = { { value = fixed.value, text = words.text or fixed.text or tostring(fixed.value) } },
                    default = fixed.value }
            end
            if id ~= "score" then return o end
            local s = SCORES[mode]
            if not s then return nil end
            return { id = "score", key = "score." .. mode, page = 1, label = s.label,
                choices = choices(s.values, tostring), default = s.default, help = s.help }
        end
    end
    return nil
end

--- Whether `opt` is on screen: a custom vehicle count only while its
--- team's set is CUSTOM.
local function shown(opt)
    if not opt.team then return true end
    return Settings.value(Settings.option("vehicles." .. opt.team)) == VEHICLE_CUSTOM
end

--- The options on `page` (1-based) for game type `mode`, in order.
function Settings.page(page, mode)
    local out = {}
    for _, o in ipairs(Settings.OPTIONS) do
        local opt = Settings.option(o.id, mode)
        if opt and opt.page == page and shown(opt) then out[#out + 1] = opt end
    end
    return out
end

local values = {}

local function keyOf(opt) return opt.key or opt.id end

--- The chosen value of `opt` (its default until changed).
function Settings.value(opt)
    local v = values[keyOf(opt)]
    for _, c in ipairs(opt.choices) do
        if c.value == v then return v end
    end
    return opt.default
end

function Settings.text(opt)
    local v = Settings.value(opt)
    for _, c in ipairs(opt.choices) do
        if c.value == v then return c.text end
    end
    return tostring(v)
end

--- Step `opt` to its next (`delta` 1) or previous (-1) choice, wrapping.
function Settings.step(opt, delta)
    local v = Settings.value(opt)
    local n = #opt.choices
    for i, c in ipairs(opt.choices) do
        if c.value == v then
            values[keyOf(opt)] = opt.choices[(i - 1 + delta) % n + 1].value
            return
        end
    end
end

--- Every option back to its default.
function Settings.reset()
    values = {}
end

--- The choices as saved text, one `key=value` per line.
function Settings.save()
    local keys = {}
    for k in pairs(values) do keys[#keys + 1] = k end
    table.sort(keys)
    local lines = {}
    for _, k in ipairs(keys) do lines[#lines + 1] = k .. "=" .. tostring(values[k]) end
    return table.concat(lines, "\n") .. "\n"
end

function Settings.load(text)
    values = {}
    for k, v in tostring(text or ""):gmatch("([%w_%.]+)=(%d+)") do values[k] = tonumber(v) end
end

--- The variant fields as the line MJOLNIRLevelLoader patches in
--- (`key=value;...`, sorted), with a score to win for every game type
--- (`score.<mode>`): the loader takes the one for the game it stages, so
--- the line stays right when a post-game vote changes the game type. Every
--- field is written, so the line alone decides the rules on every machine.
function Settings.variantLine()
    local f = {}
    for mode in pairs(SCORES) do
        f["score." .. mode] = Settings.value(Settings.option("score", mode))
    end
    f.time_limit = Settings.value(Settings.option("time_limit"))
    f.respawn_seconds = Settings.value(Settings.option("respawn"))
    f.suicide_seconds = Settings.value(Settings.option("suicide_penalty"))
    -- Reach's shield multiplier: 1 is none, 0 leaves the biped's own.
    f["trait.shields"] = Settings.value(Settings.option("shields")) == 1 and 0 or 1
    -- Written only when off, as `kit` is: a loader from before the key
    -- refuses a line that carries it, and no key means sprint as shipped.
    if Settings.value(Settings.option("sprint")) == 0 then f.sprint = 0 end
    -- Always written: a line without it, such as an older film's or an older
    -- host's, means the original jump. Not a score: loaders from before the
    -- setting drop `score.` keys and refuse a line with any other new one
    -- (VariantSettings.forMode).
    f["score.jump_height"] = Settings.value(Settings.option("jump_height"))
    -- Reach's active camo: 4 kept a player camouflaged in testing.
    f["trait.camo"] = Settings.value(Settings.option("invisible")) == 1 and 4 or 0
    local map = MAP_DEFAULT
    if Settings.value(Settings.option("grenades")) == 0 then map = map - MAP_GRENADES end
    if Settings.value(Settings.option("powerups")) == 0 then map = map - MAP_POWERUPS end
    f.map_flags = map
    f.bots = Settings.value(Settings.option("bots"))
    f.bot_type = Settings.value(Settings.option("bot_type"))
    f.bot_level = Settings.value(Settings.option("bot_level"))
    -- Written only when GENERIC: a loader from before the key refuses a
    -- line that carries it, and CUSTOM is what a line without it means.
    if Settings.value(Settings.option("start_equipment")) == 1 then f.kit = 1 end
    -- A named starting weapon is the variant's own trait value. MAP DEFAULT
    -- writes nothing: the map's kit, or GENERIC's, then stands.
    for _, slot in ipairs({ "primary_weapon", "secondary_weapon" }) do
        local weapon = Settings.value(Settings.option(slot))
        if weapon ~= WEAPON_MAP then f["trait." .. slot] = weapon end
    end
    -- Each team's vehicle set, and its counts when it is CUSTOM.
    for _, team in ipairs({ "red", "blue" }) do
        local set = Settings.value(Settings.option("vehicles." .. team))
        f["vehicles." .. team] = set
        if set == VEHICLE_CUSTOM then
            for _, t in ipairs(VEHICLE_TYPES) do
                local key = "vehicles." .. team .. "." .. t[1]
                f[key] = Settings.value(Settings.option(key))
            end
        end
    end
    local keys = {}
    for k in pairs(f) do keys[#keys + 1] = k end
    table.sort(keys)
    local parts = {}
    for _, k in ipairs(keys) do parts[#parts + 1] = k .. "=" .. tostring(f[k]) end
    return table.concat(parts, ";")
end

--- The settings away from their defaults for game type `mode`, as
--- "LABEL: VALUE" lines (the lobby card's rules), with an option's shorter
--- `card` label where it has one. A team's vehicles are named with the team
--- (RED VEHICLES, BLUE GHOSTS), since both pages use the same labels.
function Settings.changes(mode)
    local out = {}
    for _, o in ipairs(Settings.OPTIONS) do
        local opt = Settings.option(o.id, mode)
        if opt and shown(opt) and Settings.value(opt) ~= opt.default then
            local team = opt.team or opt.id:match("^vehicles%.(%a+)$")
            local label = team and L("lobby.settings.team_vehicles", "{team} {vehicles}",
                { team = TEAM[team], vehicles = opt.team and opt.label or L("lobby.settings.vehicles", "VEHICLES") })
                or opt.card or opt.label
            out[#out + 1] = label .. ": " .. Settings.text(opt)
        end
    end
    return out
end

--- The rules a variant line sets, read back as "LABEL: VALUE" lines away
--- from the defaults: what a fireteam client shows of its host's settings.
function Settings.describe(line, mode)
    local saved = values
    values = {}
    local f = {}
    for k, v in tostring(line or ""):gmatch("([%w_%.]+)=(%d+)") do f[k] = tonumber(v) end
    for k, v in pairs(f) do
        if k:sub(1, 6) == "score." then values[k] = v end
    end
    values.time_limit = f.time_limit
    values.respawn = f.respawn_seconds
    values.suicide_penalty = f.suicide_seconds
    values.bots = f.bots
    values.bot_type = f.bot_type
    values.bot_level = f.bot_level
    values.start_equipment = f.kit == 1 and 1 or 0
    values.primary_weapon = f["trait.primary_weapon"]
    values.secondary_weapon = f["trait.secondary_weapon"]
    if f["trait.shields"] then values.shields = f["trait.shields"] == 1 and 0 or 1 end
    values.sprint = f.sprint == 0 and 0 or 1
    if next(f) then values.jump_height = f["score.jump_height"] or JUMP_ORIGINAL end
    if f["trait.camo"] then values.invisible = f["trait.camo"] ~= 0 and 1 or 0 end
    if f.map_flags then
        values.grenades = math.floor(f.map_flags / MAP_GRENADES) % 2
        values.powerups = math.floor(f.map_flags / MAP_POWERUPS) % 2
    end
    for k, v in pairs(f) do
        if k:sub(1, 9) == "vehicles." then values[k] = v end
    end
    local out = Settings.changes(mode)
    values = saved
    return out
end

return Settings
