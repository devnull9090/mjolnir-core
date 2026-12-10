-- Run from repository root with Lua 5.4:
--   lua tools/tests/test_scenario_scripts.lua
package.path = "mods/MJOLNIRLevelLoader/Scripts/?.lua;" .. package.path
local Triggers = require("triggers")
local ZoneSets = require("zonesets")
local ScenarioScripts = require("scenario_scripts")

local function eq(a, b, msg)
    assert(a == b, (msg or "value") .. ": expected " .. tostring(b) .. ", got " .. tostring(a))
end

local sentLines = {}
local loadedBsps = {}
local mockSnap = {
    { index = 0, name = "tv_door", is_kill = false, is_safe = false, kill_enabled = true, occupant_handles = {} },
}

-- Real ZoneSets state backed by zone_sets where zone 10 activates BSP 2.
ZoneSets.init({
    zone_sets = {
        bsps = { { index = 0 }, { index = 2 } },
        zone_sets = {
            { index = 0, name = "default", bsp_indices = { 0 } },
            { index = 10, name = "zone_b", bsp_indices = { 2 } },
        },
        initial_zone_set = 0,
    },
}, {
    loadBsp = function(b) loadedBsps[#loadedBsps + 1] = b end,
    unloadBsp = function() end,
})

local fakeWorldAddr = 0x1111
local current = {
    level = {
        scenario_scripts = {
            startup = {
                { action = "fade_in", r = 0, g = 0, b = 0, ticks = 30 },
                { action = "object_create", target = "chief_hog" },
            },
            on_volume_enter = {
                {
                    script = "open_gate",
                    volume = "tv_door",
                    once = true,
                    actions = {
                        { action = "device_set_power", target = "door_power", value = 1.0 },
                        { action = "device_set_position", target = "gate", value = 1.0 },
                        { action = "switch_bsp", bsp = 2 },
                    },
                },
            },
            on_volume_exit = {
                {
                    script = "close_gate",
                    volume = "tv_door",
                    once = false,
                    actions = {
                        { action = "device_set_position", target = "gate", value = 0.0 },
                    },
                },
            },
        },
    },
}

ScenarioScripts.init({
    Current = current,
    getWorld = function()
        if not fakeWorldAddr then return nil end
        return { GetAddress = function() return fakeWorldAddr end }
    end,
    Triggers = {
        snapshot = function() return mockSnap end,
        stepTransitions = Triggers.stepTransitions,
    },
    Script = {
        send = function(lines)
            for _, l in ipairs(lines) do sentLines[#sentLines + 1] = l end
            return true
        end,
    },
    ZoneSets = ZoneSets,
})

local c1 = ScenarioScripts.tick()
eq(c1, 2, "startup ran 2 actions")
eq(sentLines[1], "(fade_in 0 0 0 30)", "fade_in preserves args")
eq(sentLines[2], "(object_create chief_hog)", "object_create sent")
eq(ScenarioScripts.tick(), 0, "startup does not repeat")

-- Entering tv_door triggers real ZoneSets.activateBsp(2) -> switches to zone 10 (BSP 2).
mockSnap[1].occupant_handles = { 7 }
local c3 = ScenarioScripts.tick()
eq(c3, 3, "enter tv_door fired 3 actions")
eq(sentLines[3], "(device_set_power door_power 1)", "device_set_power line")
eq(sentLines[4], "(device_set_position gate 1)", "device_set_position line")
eq(loadedBsps[#loadedBsps], 2, "real ZoneSets.activateBsp resolved BSP 2 -> zone 10")
eq(ScenarioScripts.structureBspIndex(), 2, "switch_bsp 2 updates structureBspIndex")

-- When activateBsp fails (no matching BSP in zone_sets), fallback sends CU4 `(switch_zone_set bsp_9)`.
local fallbackOk = ScenarioScripts.dispatchAction({ action = "switch_bsp", bsp = 9 })
eq(fallbackOk, true, "unmatched BSP falls back to Script.send")
eq(sentLines[#sentLines], "(switch_zone_set bsp_9)", "fallback sent valid switch_zone_set CU4 line")
eq(ScenarioScripts.structureBspIndex(), 9, "fallback switch_bsp 9 updates structureBspIndex")

-- Exiting tv_door fires on_volume_exit.
mockSnap[1].occupant_handles = {}
local cExit = ScenarioScripts.tick()
eq(cExit, 1, "exit fired close_gate")
eq(sentLines[#sentLines], "(device_set_position gate 0)", "exit set gate 0")

-- Wave 3 HALOMAPS script actions & BSP tracking:
eq(ScenarioScripts.dispatchAction({ action = "sv_say", text = "Round start" }), true, "sv_say sends print")
eq(sentLines[#sentLines], '(print "Round start")', "sv_say formatted as print")
eq(ScenarioScripts.dispatchAction({ action = "object_set_collideable", target = "crate_1", value = false }), true, "object_set_collideable sends")
eq(sentLines[#sentLines], "(object_set_physics crate_1 false)", "object_set_collideable rewrites to object_set_physics")
eq(ScenarioScripts.dispatchAction({ action = "show_hud", value = false }), true, "show_hud sends chud_show")
eq(sentLines[#sentLines], "(chud_show false)", "show_hud formatted as chud_show")
eq(ScenarioScripts.dispatchAction({ action = "hud_set_objective_text", text = "obj_1" }), true, "hud_set_objective_text sends")
eq(sentLines[#sentLines], "(chud_show_screen_objective obj_1)", "hud_set_objective_text passes string_id unquoted")
eq(ScenarioScripts.dispatchAction({ action = "hud_set_help_text", text = "help_1" }), true, "hud_set_help_text sends")
eq(sentLines[#sentLines], "(hud_set_training_text help_1)", "hud_set_help_text formats hud_set_training_text")
eq(ScenarioScripts.dispatchAction({ action = "device_group_set", target = "grp_1", value = 1.0 }), true, "device_group_set sends")
eq(sentLines[#sentLines], "(device_group_set none grp_1 1)", "device_group_set formats 3-arg CU4 call")
eq(ScenarioScripts.dispatchAction({ action = "unit_set_desired_flashlight_state", value = true }), true, "flashlight sends")
eq(sentLines[#sentLines], "(unit_set_integrated_flashlight (unit (list_get (players) 0)) true)", "flashlight mapped")
eq(ScenarioScripts.dispatchAction({ action = "rider_ejection", value = false }), true, "rider_ejection sends")
eq(sentLines[#sentLines], "(set rider_ejection false)", "rider_ejection formatted")

-- Re-entering respects once=true.
mockSnap[1].occupant_handles = { 7 }
eq(ScenarioScripts.tick(), 0, "once=true prevents re-trigger")

fakeWorldAddr = nil
ScenarioScripts.tick()
fakeWorldAddr = 0x2222
mockSnap[1].occupant_handles = {}
eq(ScenarioScripts.tick(), 2, "new world runs startup again")

-- Startup-only script skips Triggers.snapshot after initial tick, plus profile lookup/dispatch.
local snapCount = 0
local startupOnly = {
    starting_profiles = { { name = "Assault-Start", primary_weapon = "assault_rifle" } },
    scenario_scripts = { startup = { { action = "player_add_equipment", profile = "assault_start" } } },
}
eq(ScenarioScripts.findProfile(startupOnly, "assault start").primary_weapon, "assault_rifle", "findProfile folds names")
ScenarioScripts.init({
    getWorld = function() return { GetAddress = function() return 0x3333 end } end,
    Current = { level = startupOnly },
    Triggers = {
        snapshot = function() snapCount = snapCount + 1; return {} end,
        stepTransitions = function() return {}, {} end,
    },
    Script = { send = function(lines) sentLines[#sentLines + 1] = lines[1]; return true end },
})
eq(ScenarioScripts.tick(), 1, "startup-only dispatches player_add_equipment")
eq(sentLines[#sentLines], "(player_add_equipment (unit (list_get (players) 0)) assault_start true)", "profile action line")
eq(ScenarioScripts.tick(), 0, "subsequent startup-only ticks exit early")
eq(snapCount, 0, "startup-only skips Triggers.snapshot completely")

-- Native spatial volume events dispatch rules without calling Triggers.snapshot().
local volSnapCalls, drainCalls = 0, 0
local pendingEvs = { { kind = "enter", volume = "bridge trigger", folded = "bridge_trigger", handle = 5 } }
local volLevel = {
    scenario_scripts = {
        on_volume_enter = {
            { volume = "Bridge Trigger", once = true, actions = { { action = "object_create", target = "hog_1" } } },
        },
    },
}
ScenarioScripts.init({
    getWorld = function() return { GetAddress = function() return 0x4444 end } end,
    Current = { level = volLevel },
    Triggers = { snapshot = function() volSnapCalls = volSnapCalls + 1; return {} end, stepTransitions = function() return {}, {} end },
    Spatial = {
        active = function() return true end,
        drainEvents = function() drainCalls = drainCalls + 1; local out = pendingEvs; pendingEvs = {}; return out end,
    },
    Script = { send = function(lines) sentLines[#sentLines + 1] = lines[1]; return true end },
})
eq(ScenarioScripts.tick(), 1, "native trigger event dispatches on_volume_enter action")
eq(sentLines[#sentLines], "(object_create hog_1)", "object_create dispatched from native trigger event")
eq(drainCalls, 1, "drained native events")
eq(volSnapCalls, 0, "skipped Triggers.snapshot when native spatial active")

-- Gen3 H3/Reach/H4 actions: switch_zone_set -> ZoneSets.activate, device_set_position_immediate, ai_place
local activatedZone
ScenarioScripts.reset()
local gen3Level = {
    scenario_scripts = {
        startup = {
            { action = "switch_zone_set", zone = "zs_boneyard" },
            { action = "device_set_position_immediate", target = "door_a", value = 1.0 },
            { action = "ai_place", target = "sq_elites" },
        },
    },
}
local gen3Sent = {}
local dispatched = ScenarioScripts.evaluate(gen3Level, {}, {
    ZoneSets = { activate = function(z) activatedZone = z; return { load = {}, unload = {} } end },
    Script = { send = function(lines) gen3Sent[#gen3Sent + 1] = lines[1]; return true end },
}, {})
eq(dispatched, 3, "dispatched all 3 Gen3 startup actions")
eq(activatedZone, "zs_boneyard", "switch_zone_set routed through ZoneSets.activate")
eq(gen3Sent[1], "(device_set_position_immediate door_a 1)", "device_set_position_immediate formatted cleanly")
eq(gen3Sent[2], "(ai_place sq_elites)", "ai_place formatted cleanly")

print("test_scenario_scripts: ok")
