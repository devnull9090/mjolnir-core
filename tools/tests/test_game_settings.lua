-- Run from the repository root with Lua 5.4, or Python + lupa:
-- python -c "from lupa import LuaRuntime; LuaRuntime().execute(open('tools/tests/test_game_settings.lua').read())"
--
-- MJOLNIRLobby's settings.lua (the host's GAME SETTINGS) and the line it
-- hands MJOLNIRLevelLoader: every line it can make must patch cleanly into
-- the variants the Rust writer makes.
local language = "en"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return language end)
local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
env._G = env
local Settings = assert(loadfile("mods/MJOLNIRLobby/Scripts/settings.lua", "t", env))()
locale.onChange(Settings.localize)
local VariantSettings = dofile("mods/MJOLNIRLevelLoader/Scripts/variant_settings.lua")

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function read(path)
    local f = assert(io.open(path, "rb"), path)
    local data = f:read("a")
    f:close()
    return data
end

-- Defaults: the rules MJOLNIR's variants have always had.
eq(Settings.variantLine(),
    "bot_level=2;bot_type=0;bots=0;map_flags=31;respawn_seconds=5;score.assault=3;score.ctf=3;score.jump_height=134;"
        .. "score.neutral_bomb=3;score.neutral_flag=3;score.slayer=25;score.team_slayer=50;suicide_seconds=5;"
        .. "time_limit=0;trait.camo=0;trait.shields=0;vehicles.blue=0;vehicles.red=0",
    "defaults")
-- The loader keeps the score of the game type it stages.
local forCtf = VariantSettings.forMode(VariantSettings.parse(Settings.variantLine()), "ctf")
eq(forCtf.score, 3, "CTF's score for a CTF variant")
eq(forCtf["score.slayer"], nil, "other game types' scores dropped")
for _, id in ipairs({ "neutral_flag", "neutral_bomb" }) do
    local option = Settings.option("score", id)
    Settings.step(option, 1)
    local rules = VariantSettings.parse(Settings.variantLine())
    eq(VariantSettings.forMode(rules, id).score, 5, id .. " score override")
    eq(VariantSettings.forMode(rules, "ctf").score, 3, "CTF keeps its own target")
    eq(VariantSettings.forMode(rules, "assault").score, 3, "Assault keeps its own target")
    Settings.step(option, -1)
end
eq(#Settings.changes("slayer"), 0, "no changes at the defaults")
-- A variant without a score row keeps its file's score, and every field still
-- patches: nothing in the line is keyed to the first six game types.
for _, id in ipairs({ "crazy_king", "team_koth", "team_oddball", "juggernaut", "stalker", "reverse_tag", "race", "team_race",
    "rally", "team_rally" }) do
    local forVariant = VariantSettings.forMode(VariantSettings.parse(Settings.variantLine()), id)
    eq(forVariant.score, nil, id .. " keeps its own score")
    eq(Settings.option("score", id), nil, id .. " has no score row")
    eq(forVariant.time_limit, 0, id .. " takes the host's time limit")
    eq(#Settings.changes(id), 0, id .. ": no changes at the defaults")
end
eq(Settings.option("score", "oddball"), nil, "no score option for a game type without one")
-- Bots: on the PLAYERS page, carried for MJOLNIRHud, never a variant field.
eq(Settings.option("bots").page, 2, "BOTS on the PLAYERS page")
eq(forCtf.bots, nil, "the loader drops bots")
eq(forCtf.bot_type, nil, "and the bot type")
eq(forCtf.bot_level, nil, "and the bot difficulty")
eq(Settings.text(Settings.option("bot_level")), "LEGENDARY", "Legendary bots by default")
eq(Settings.text(Settings.option("bot_type")), "SPARTANS", "Spartans by default")

-- Stepping wraps both ways.
local score = Settings.option("score", "slayer")
Settings.step(score, 1)
eq(Settings.value(score), 50, "25 -> 50")
Settings.step(score, 1)
eq(Settings.value(score), 5, "50 wraps to 5")
Settings.step(score, -1)
eq(Settings.value(score), 50, "5 back to 50")
-- The score is per game type; CTF keeps its own.
eq(Settings.value(Settings.option("score", "ctf")), 3, "CTF's score untouched")

for _, id in ipairs({ "time_limit", "shields", "invisible", "grenades", "powerups" }) do
    Settings.step(Settings.option(id), 1)
end
Settings.step(Settings.option("respawn"), -1)
local line = Settings.variantLine()
eq(line, "bot_level=2;bot_type=0;bots=0;map_flags=22;respawn_seconds=0;score.assault=3;score.ctf=3;score.jump_height=134;"
        .. "score.neutral_bomb=3;score.neutral_flag=3;score.slayer=50;score.team_slayer=50;suicide_seconds=5;"
    .. "time_limit=5;trait.camo=4;trait.shields=1;vehicles.blue=0;vehicles.red=0", "changed line")
eq(table.concat(Settings.changes("slayer"), "|"),
    "KILLS TO WIN: 50|TIME LIMIT: 5 MINUTES|RESPAWN TIME: INSTANT|SHIELDS: OFF|INVISIBLE PLAYERS: YES|"
        .. "GRENADES ON MAP: NO|POWERUPS ON MAP: NO", "the lobby card's rules")

-- A client reads the same rules back from the line alone.
local saved = Settings.save()
eq(table.concat(Settings.describe(line, "slayer"), "|"), table.concat(Settings.changes("slayer"), "|"), "describe(line)")
Settings.reset()
eq(#Settings.changes("slayer"), 0, "reset")
Settings.load(saved)
eq(Settings.variantLine(), line, "save and load")

-- STARTING EQUIPMENT: CUSTOM (the map's kit) writes nothing, so a line from
-- before the option still means it; GENERIC writes `kit=1`, which the loader
-- takes out of the variant's fields and a client reads back.
do
    Settings.reset()
    local opt = Settings.option("start_equipment")
    eq(Settings.text(opt), "CUSTOM", "the map's kit by default")
    assert(not Settings.variantLine():find("kit=", 1, true), "CUSTOM writes no key")
    Settings.step(opt, 1)
    eq(Settings.text(opt), "GENERIC", "stepped to GENERIC")
    local generic = Settings.variantLine()
    assert((";" .. generic .. ";"):find(";kit=1;", 1, true), "GENERIC writes kit=1: " .. generic)
    eq(table.concat(Settings.changes("slayer"), "|"), "STARTING EQUIPMENT: GENERIC", "the lobby card names it")
    local kept = Settings.save()
    Settings.reset()
    eq(table.concat(Settings.describe(generic, "slayer"), "|"), "STARTING EQUIPMENT: GENERIC", "a client reads it back")
    Settings.load(kept)
    eq(Settings.variantLine(), generic, "GENERIC saves and loads")
    Settings.reset()
end

-- JUMP HEIGHT: Halo 3's by default and always on the line; a line without it
-- (an older film's or host's) means the original jump.
do
    Settings.reset()
    local opt = Settings.option("jump_height")
    eq(opt.page, 2, "JUMP HEIGHT on the PLAYERS page")
    eq(Settings.text(opt), "HALO 3", "Halo 3's jump by default")
    local base = read("tools/tests/fixtures/settings/slayer_default.mglo")
    eq(VariantSettings.get(base, "trait.jump_height"), 100, "a shipped variant changes nothing by itself")
    local function staged(line)
        return assert(VariantSettings.apply(base, VariantSettings.forMode(VariantSettings.parse(line), "slayer")))
    end
    local line = Settings.variantLine()
    eq(VariantSettings.get(staged(line), "trait.jump_height"), 134, "the default line")
    eq(#Settings.describe(line, "slayer"), 0, "the default is no change")
    local old = line:gsub("score%.jump_height=%d+;?", "")
    eq(VariantSettings.get(staged(old), "trait.jump_height"), 100, "a line from before the setting")
    eq(table.concat(Settings.describe(old, "slayer"), "|"), "JUMP HEIGHT: ORIGINAL", "and a client says so")
    Settings.step(opt, 1)
    eq(VariantSettings.get(staged(Settings.variantLine()), "trait.jump_height"), 100, "ORIGINAL")
    eq(table.concat(Settings.changes("slayer"), "|"), "JUMP HEIGHT: ORIGINAL", "the lobby card names it")
    Settings.reset()
end

-- SPRINT: ON writes nothing, so a line from before the option still means
-- it; OFF writes `sprint=0`, which the loader keeps out of the variant's
-- fields (it is the globals tag's, not the variant's) and turns into the
-- call MJOLNIRLobby's DLL takes. A client reads it back from the line.
do
    Settings.reset()
    local opt = Settings.option("sprint")
    eq(opt.page, 2, "SPRINT on the PLAYERS page")
    eq(Settings.text(opt), "ON", "sprint on by default")
    assert(not Settings.variantLine():find("sprint", 1, true), "ON writes no key")
    eq(VariantSettings.sprintExport(VariantSettings.parse(Settings.variantLine())), "mjolnir_sprint_on", "ON's call")
    eq(VariantSettings.sprintExport(nil), "mjolnir_sprint_on", "no settings at all leave sprint on")
    Settings.step(opt, 1)
    eq(Settings.text(opt), "OFF", "stepped to OFF")
    local off = Settings.variantLine()
    assert((";" .. off .. ";"):find(";sprint=0;", 1, true), "OFF writes sprint=0: " .. off)
    eq(table.concat(Settings.changes("slayer"), "|"), "SPRINT: OFF", "the lobby card names it")
    local parsed = VariantSettings.parse(off)
    eq(VariantSettings.sprintExport(parsed), "mjolnir_sprint_off", "OFF's call")
    for _, id in ipairs({ "slayer", "ctf", "team_slayer", "koth", "oddball", "race" }) do
        local fields = VariantSettings.forMode(parsed, id)
        eq(fields.sprint, nil, id .. ": sprint is no variant field")
        assert(VariantSettings.apply(read("tools/tests/fixtures/settings/slayer_default.mglo"), fields),
            id .. ": the rest of the line still patches")
    end
    local kept = Settings.save()
    Settings.reset()
    eq(table.concat(Settings.describe(off, "slayer"), "|"), "SPRINT: OFF", "a client reads it back")
    eq(#Settings.describe(Settings.variantLine(), "slayer"), 0, "and reads ON from a line without the key")
    Settings.load(kept)
    eq(Settings.variantLine(), off, "OFF saves and loads")
    Settings.reset()
end

-- PRIMARY and SECONDARY WEAPON: MAP DEFAULT writes nothing, so the map's kit
-- stands and a line from before the options means the same. A named weapon
-- is the variant's own trait value, which the loader writes after the kit.
do
    Settings.reset()
    local primary, secondary = Settings.option("primary_weapon"), Settings.option("secondary_weapon")
    eq(primary.page, 3, "PRIMARY WEAPON on the ITEMS page")
    eq(Settings.text(primary), "MAP DEFAULT", "the map's primary by default")
    eq(Settings.text(secondary), "MAP DEFAULT", "the map's secondary by default")
    assert(not Settings.variantLine():find("_weapon", 1, true), "MAP DEFAULT writes no key")
    Settings.step(primary, 1)
    eq(Settings.text(primary), "NONE", "then NONE")
    assert((";" .. Settings.variantLine() .. ";"):find(";trait.primary_weapon=255;", 1, true), "NONE is 255")
    Settings.step(primary, 1)
    Settings.step(primary, 1)
    eq(Settings.text(primary), "BATTLE RIFLE", "then the weapons in the game's order")
    Settings.step(secondary, -1)
    eq(Settings.text(secondary), "SENTINEL BEAM", "back from MAP DEFAULT is the last weapon")
    local named = Settings.variantLine()
    assert((";" .. named .. ";"):find(";trait.primary_weapon=1;", 1, true), "the battle rifle's place: " .. named)
    assert((";" .. named .. ";"):find(";trait.secondary_weapon=16;", 1, true), "the sentinel beam's place: " .. named)
    -- The card's shorter labels, so the weapon fits its narrow column (#494).
    eq(table.concat(Settings.changes("slayer"), "|"), "PRIMARY: BATTLE RIFLE|SECONDARY: SENTINEL BEAM",
        "the lobby card names both")
    eq(primary.label, "PRIMARY WEAPON", "the settings screen keeps the full label")
    local kept = Settings.save()
    Settings.reset()
    eq(table.concat(Settings.describe(named, "slayer"), "|"),
        "PRIMARY: BATTLE RIFLE|SECONDARY: SENTINEL BEAM", "a client reads them back")
    Settings.load(kept)
    eq(Settings.variantLine(), named, "named weapons save and load")
    -- The loader hands both to the variant as fields.
    local fields = VariantSettings.forMode(VariantSettings.parse(named), "slayer")
    eq(fields["trait.primary_weapon"], 1, "the loader keeps the primary")
    eq(fields["trait.secondary_weapon"], 16, "and the secondary")
    Settings.reset()

    -- Each weapon's value is its place in the game's multiplayer weapon list.
    local list = {}
    local array = read("defs/level/palette-map.json"):match('"trait_weapons":%s*%[(.-)%]')
    for name in assert(array, "trait_weapons in palette-map.json"):gmatch('"([%w_]+)"') do list[#list + 1] = name end
    assert(#list >= #Settings.WEAPONS, "the game's weapon list")
    local seen = {}
    for _, w in ipairs(Settings.WEAPONS) do
        eq(list[w.value + 1], w.type, w.text .. "'s place in the weapon list")
        assert(not seen[w.value], w.text .. " listed twice")
        seen[w.value] = true
    end
end

-- Vehicle sets: a team's counts show, count and travel only while its set
-- is CUSTOM, and a client reads them back.
Settings.reset()
eq(#Settings.page(4, "slayer"), 1, "red's page: the set alone")
local red = Settings.option("vehicles.red")
for _ = 1, 8 do Settings.step(red, 1) end
eq(Settings.text(red), "CUSTOM", "eight steps to CUSTOM")
eq(#Settings.page(4, "slayer"), 7, "red's page: the set and six counts")
eq(#Settings.page(5, "slayer"), 1, "blue's page untouched")
Settings.step(Settings.option("vehicles.red.ghost"), 1)
Settings.step(Settings.option("vehicles.red.ghost"), 1)
Settings.step(Settings.option("vehicles.blue"), 1)
local vline = Settings.variantLine()
assert(vline:find("vehicles.red=8", 1, true) and vline:find("vehicles.red.ghost=2", 1, true)
    and vline:find("vehicles.red.warthog=0", 1, true) and vline:find("vehicles.blue=1", 1, true)
    and not vline:find("vehicles.blue.", 1, true), "vehicle keys in the line: " .. vline)
eq(table.concat(Settings.changes("slayer"), "|"), "RED VEHICLES: CUSTOM|RED GHOSTS: 2|BLUE VEHICLES: NONE",
    "vehicle changes, named with their team")
eq(table.concat(Settings.describe(vline, "slayer"), "|"), table.concat(Settings.changes("slayer"), "|"),
    "describe(vehicle line)")
-- A host language switch only changes the presentation. Clients describe
-- the same serialized settings in their own language, including team order.
local saved = Settings.save()
language = "es-419"
locale.refresh()
eq(Settings.option("score", "neutral_flag").label, "CAPTURAS PARA GANAR")
eq(Settings.option("score", "neutral_bomb").label, "BOMBAS PARA GANAR")
eq(Settings.value(Settings.option("score", "neutral_bomb")), 3)
eq(Settings.variantLine(), vline)
eq(Settings.save(), saved)
eq(table.concat(Settings.changes("slayer"), "|"), "VEHÍCULOS (ROJO): PERSONALIZADO|GHOSTS (ROJO): 2|VEHÍCULOS (AZUL): NINGUNO")
eq(table.concat(Settings.describe(vline, "slayer"), "|"), table.concat(Settings.changes("slayer"), "|"))
eq(Settings.option("time_limit", "slayer").label, "TIEMPO LÍMITE")
language = "en"
locale.refresh()
eq(Settings.variantLine(), vline)
eq(table.concat(Settings.changes("slayer"), "|"), "RED VEHICLES: CUSTOM|RED GHOSTS: 2|BLUE VEHICLES: NONE")
Settings.reset()

-- Every line patches into the real variants, at every choice of every option.
local variants = {
    slayer = read("tools/tests/fixtures/settings/slayer_default.mglo"),
    ctf = read("tools/tests/fixtures/settings/ctf_default.mglo"),
}
for mode, bytes in pairs(variants) do
    for _, o in ipairs(Settings.OPTIONS) do
        local opt = Settings.option(o.id, mode)
        for _ = 1, #opt.choices do
            Settings.step(opt, 1)
            local settings = VariantSettings.forMode(VariantSettings.parse(Settings.variantLine()), mode)
            local patched, err = VariantSettings.apply(bytes, settings)
            assert(patched, mode .. " " .. opt.label .. " " .. Settings.text(opt) .. ": " .. tostring(err))
        end
    end
end

print("Game settings: defaults, stepping, per-mode scores, save/load, describe and every choice patch cleanly")
