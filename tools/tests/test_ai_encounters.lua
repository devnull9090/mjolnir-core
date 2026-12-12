-- Run from repository root with Lua 5.4:
--   lua tools/tests/test_ai_encounters.lua
package.path = "mods/MJOLNIRLevelLoader/Scripts/?.lua;" .. package.path
local AiEncounters = require("ai_encounters")
local ScenarioScripts = require("scenario_scripts")

local function eq(a, b, msg)
    assert(a == b, (msg or "value") .. ": expected " .. tostring(b) .. ", got " .. tostring(a))
end

local sentLines = {}
local levelAi = {
    characters = {
        { index = 0, tag_path = "characters\\grunt\\grunt_major", display_name = "grunt_major", biped_tag = "characters\\grunt\\grunt_mp", weapon_tag = "weapons\\plasma pistol\\plasma pistol" },
        { index = 1, tag_path = "characters\\elite\\elite_minor", display_name = "elite_minor", biped_tag = "characters\\elite\\elite_mp", weapon_tag = "weapons\\plasma rifle\\plasma rifle" },
    },
    squads = {
        { index = 0, name = "grunts_a", zone_name = "wave1", team = 3, initial_count = 4, character_index = 0, character_name = "grunt_major", spawn_points = { { 0, 0, 0 } } },
        { index = 1, name = "elites_a", zone_name = "wave1", team = 3, initial_count = 2, character_index = 1, character_name = "elite_minor", spawn_points = { { 100, 0, 0 } } },
        { index = 2, name = "reserve", zone_name = "wave2", team = 3, initial_count = 3, character_index = 1, character_name = "elite_minor", spawn_points = {} },
    },
}

assert(AiEncounters.init(levelAi, {
    Script = {
        send = function(lines)
            for _, l in ipairs(lines) do sentLines[#sentLines + 1] = l end
            return true
        end,
    },
}))

local sq = AiEncounters.getSquad("wave1/grunts_a")
assert(sq ~= nil, "encounter/squad lookup works")
eq(sq.biped_tag, "characters\\grunt\\grunt_mp", "character biped_tag linked")
eq(AiEncounters.livingCount(), 0, "no squads living before placement")

-- Place encounter via ScenarioScripts action dispatch
local mockSnap = { { index = 0, name = "tv_wave1", occupant_handles = { 1 } } }
ScenarioScripts.init({
    Current = {
        level = {
            ai_encounters = levelAi,
            scenario_scripts = {
                on_volume_enter = {
                    {
                        script = "spawn_w1",
                        volume = "tv_wave1",
                        once = true,
                        actions = {
                            { action = "ai_place", target = "wave1/grunts_a" },
                            { action = "ai_allegiance", team_a = "covenant", team_b = "flood" },
                        },
                    },
                },
            },
        },
    },
    getWorld = function() return { GetAddress = function() return 0x4242 end } end,
    Triggers = {
        snapshot = function() return mockSnap end,
        stepTransitions = function() return {}, { { kind = "enter", volume = "tv_wave1", folded = "tv_wave1" } } end,
    },
    Script = { send = function(lines) for _, l in ipairs(lines) do sentLines[#sentLines + 1] = l end; return true end },
    AiEncounters = AiEncounters,
})

eq(ScenarioScripts.tick(), 2, "ScenarioScripts dispatched ai_place + ai_allegiance")
eq(AiEncounters.livingCount("wave1/grunts_a"), 4, "4 grunts living after ai_place")
eq(sentLines[1], "(ai_place wave1/grunts_a 4)", "forwarded ai_place Blam command with CU4 count")
eq(sentLines[2], "(ai_allegiance covenant flood)", "forwarded ai_allegiance Blam command")

-- Place full encounter and test migrate + kill/erase + reset
eq(AiEncounters.place("wave1/elites_a"), 2, "placed 2 elites")
eq(AiEncounters.livingCount("wave1"), 6, "wave1 total living = 6")
eq(AiEncounters.migrate("wave1/elites_a", "wave2/reserve"), 2, "migrated 2 elites to wave2/reserve")
eq(AiEncounters.livingCount("wave1/elites_a"), 0, "source squad living count cleared on migrate")
eq(AiEncounters.livingCount("wave2/reserve"), 2, "target squad received migrated actors")

eq(AiEncounters.kill("wave1/grunts_a"), 4, "ai_kill killed 4 grunts")
eq(AiEncounters.livingCount(), 2, "only migrated reserve remains alive")
AiEncounters.erase("wave2/reserve")
eq(AiEncounters.livingCount(), 0, "ai_erase cleared remaining actors")

AiEncounters.reset()
eq(AiEncounters.status().squad_count, 0, "reset cleared squads")
print("test_ai_encounters: ok")
