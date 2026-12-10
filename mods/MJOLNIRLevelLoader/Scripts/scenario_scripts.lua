-- MJOLNIR Level Loader: Declarative H1/H2/H3 scenario script bridge (Wave 2)
--
-- Executes safe declarative actions emitted by `gen_ce_level.py` (`level.scenario_scripts`):
-- - `startup`: one-shot initialization actions per loaded (world, level)
-- - `on_volume_enter` / `on_volume_exit`: trigger-volume edge rules from `Triggers.stepTransitions`
--
-- Pure Lua helpers (`dispatchAction`, `evaluate`, `init`, `reset`, `tick`) run
-- under stock Lua 5.4 in `tools/tests/test_scenario_scripts.lua` without UE4SS.

local ScenarioScripts = {}

local env
local state = {
    world = nil,
    level = nil,
    ranStartup = false,
    prevOcc = {},
    firedOnce = {},
    bspIndex = 0,
    riderEjection = true,
}

local function fold(s)
    return tostring(s or ""):lower():gsub("[%s%-]", "_")
end

function ScenarioScripts.reset()
    state.world = nil
    state.level = nil
    state.ranStartup = false
    state.prevOcc = {}
    state.firedOnce = {}
    state.bspIndex = 0
    state.riderEjection = true
end

function ScenarioScripts.structureBspIndex()
    return state.bspIndex or 0
end

function ScenarioScripts.init(deps)
    env = deps
    ScenarioScripts.reset()
end

local function formatStringId(raw)
    local s = tostring(raw or "")
    if s:match("^[A-Za-z_][A-Za-z0-9_]*$") then
        return s
    end
    return string.format('"%s"', s:gsub('"', '\\"'))
end

local function formatActionLine(act)
    if type(act) ~= "table" or type(act.action) ~= "string" then return nil end
    local a = act.action
    if a == "fade_in" then
        local r = tonumber(act.r) or 0
        local g = tonumber(act.g) or 0
        local b = tonumber(act.b) or 0
        local ticks = math.floor(tonumber(act.ticks) or 15)
        return string.format("(fade_in %g %g %g %d)", r, g, b, ticks)
    elseif a == "device_set_position" and type(act.target) == "string" and act.target ~= "" then
        local v = tonumber(act.value) or 1.0
        return string.format("(device_set_position %s %g)", act.target, v)
    elseif a == "device_set_position_immediate" and type(act.target) == "string" and act.target ~= "" then
        local v = tonumber(act.value) or 1.0
        return string.format("(device_set_position_immediate %s %g)", act.target, v)
    elseif a == "device_set_power" and type(act.target) == "string" and act.target ~= "" then
        local v = tonumber(act.value) or 1.0
        return string.format("(device_set_power %s %g)", act.target, v)
    elseif a == "object_create" and type(act.target) == "string" and act.target ~= "" then
        return string.format("(object_create %s)", act.target)
    elseif a == "ai_place" and type(act.target) == "string" and act.target ~= "" then
        return string.format("(ai_place %s)", act.target)
    elseif (a == "ai_kill" or a == "ai_erase") and type(act.target) == "string" and act.target ~= "" then
        return string.format("(%s %s)", a, act.target)
    elseif a == "ai_allegiance" and type(act.team_a) == "string" and type(act.team_b) == "string" then
        return string.format("(ai_allegiance %s %s)", act.team_a, act.team_b)
    elseif a == "ai_migrate" and type(act.from) == "string" and type(act.to) == "string" then
        return string.format("(ai_migrate %s %s)", act.from, act.to)
    elseif a == "player_add_equipment" and type(act.profile or act.target) == "string" then
        local prof = act.profile or act.target
        if prof ~= "" then
            return string.format("(player_add_equipment (unit (list_get (players) 0)) %s true)", prof)
        end
    elseif a == "switch_bsp" and tonumber(act.bsp) ~= nil then
        local bsp = math.floor(tonumber(act.bsp))
        local zname = (bsp <= 0) and "default" or string.format("bsp_%d", bsp)
        return string.format("(switch_zone_set %s)", zname)
    elseif a == "switch_zone_set" and act.zone ~= nil and tostring(act.zone) ~= "" then
        return string.format("(switch_zone_set %s)", tostring(act.zone))
    elseif (a == "sv_say" or a == "print") and type(act.text) == "string" and act.text ~= "" then
        return string.format('(print "%s")', act.text:gsub('"', '\\"'))
    elseif a == "hud_set_objective_text" and type(act.text) == "string" and act.text ~= "" then
        return string.format("(chud_show_screen_objective %s)", formatStringId(act.text))
    elseif a == "hud_set_help_text" and type(act.text) == "string" and act.text ~= "" then
        return string.format("(hud_set_training_text %s)", formatStringId(act.text))
    elseif a == "show_hud" then
        return string.format("(chud_show %s)", act.value == false and "false" or "true")
    elseif a == "object_set_collideable" and type(act.target) == "string" and act.target ~= "" then
        return string.format("(object_set_physics %s %s)", act.target, act.value == false and "false" or "true")
    elseif a == "device_group_set" and type(act.target) == "string" and act.target ~= "" then
        return string.format("(device_group_set none %s %g)", act.target, tonumber(act.value) or 1.0)
    elseif a == "unit_set_desired_flashlight_state" then
        local unit = (type(act.target) == "string" and act.target ~= "") and act.target or "(unit (list_get (players) 0))"
        return string.format("(unit_set_integrated_flashlight %s %s)", unit, act.value == false and "false" or "true")
    elseif a == "rider_ejection" then
        return string.format("(set rider_ejection %s)", act.value == false and "false" or "true")
    end
    return nil
end

--- Finds a named profile in `level.starting_profiles` using 1-to-1 Blam name folding.
function ScenarioScripts.findProfile(level, profileName)
    if type(level) ~= "table" or type(level.starting_profiles) ~= "table" then return nil end
    local want = fold(profileName)
    if want == "" then return nil end
    for _, prof in ipairs(level.starting_profiles) do
        if type(prof) == "table" and fold(prof.name) == want then
            return prof
        end
    end
    return nil
end

--- Executes a single declarative action via `ZoneSets.activateBsp` or `Script.send`.
function ScenarioScripts.dispatchAction(act, deps)
    deps = deps or env
    if type(act) ~= "table" or type(act.action) ~= "string" then return false end
    if act.action == "switch_bsp" and tonumber(act.bsp) ~= nil then
        local bsp = math.floor(tonumber(act.bsp))
        if deps and deps.ZoneSets and type(deps.ZoneSets.activateBsp) == "function" then
            local ok, res = pcall(deps.ZoneSets.activateBsp, bsp)
            if ok and res == true then
                state.bspIndex = bsp
                return true
            end
        end
    elseif act.action == "switch_zone_set" and act.zone ~= nil then
        local target = tonumber(act.zone) or tostring(act.zone)
        if target ~= "" and deps and deps.ZoneSets and type(deps.ZoneSets.activate) == "function" then
            local ok, res = pcall(deps.ZoneSets.activate, target)
            if ok and res ~= nil then
                if type(target) == "number" then state.bspIndex = math.floor(target) end
                return true
            end
        end
    elseif act.action == "ai_place" and type(act.target) == "string" and act.target ~= "" then
        if deps and deps.AiEncounters and type(deps.AiEncounters.place) == "function" then
            pcall(deps.AiEncounters.place, act.target)
            return true
        end
    elseif (act.action == "ai_kill" or act.action == "ai_erase") and type(act.target) == "string" and act.target ~= "" then
        if deps and deps.AiEncounters and type(deps.AiEncounters.kill) == "function" then
            pcall(deps.AiEncounters.kill, act.target, act.action == "ai_erase")
            return true
        end
    elseif act.action == "ai_allegiance" and type(act.team_a) == "string" and type(act.team_b) == "string" then
        if deps and deps.AiEncounters and type(deps.AiEncounters.setAllegiance) == "function" then
            pcall(deps.AiEncounters.setAllegiance, act.team_a, act.team_b)
            return true
        end
    elseif act.action == "ai_migrate" and type(act.from) == "string" and type(act.to) == "string" then
        if deps and deps.AiEncounters and type(deps.AiEncounters.migrate) == "function" then
            pcall(deps.AiEncounters.migrate, act.from, act.to)
            return true
        end
    elseif act.action == "rider_ejection" then
        state.riderEjection = (act.value ~= false)
    elseif (act.action == "sv_say" or act.action == "print") and type(act.text) == "string" and act.text ~= "" then
        if deps and type(deps.Toast) == "function" then
            pcall(deps.Toast, act.text)
        end
    end
    local line = formatActionLine(act)
    if line and deps and deps.Script and type(deps.Script.send) == "function" then
        local ok, res = pcall(deps.Script.send, { line })
        if ok and res == true then
            if act.action == "switch_bsp" and tonumber(act.bsp) ~= nil then
                state.bspIndex = math.floor(tonumber(act.bsp))
            end
            return true
        end
        return false
    end
    return false
end

--- Evaluates `startup` (if not yet run in `st`) and any `on_volume_enter` / `on_volume_exit`
--- rules matching `events`. Returns count of dispatched actions.
function ScenarioScripts.evaluate(level, events, deps, st)
    deps = deps or env
    st = st or state
    local sc = type(level) == "table" and level.scenario_scripts
    if type(sc) ~= "table" then return 0 end

    local sent = 0
    if not st.ranStartup then
        st.ranStartup = true
        for _, act in ipairs(type(sc.startup) == "table" and sc.startup or {}) do
            if ScenarioScripts.dispatchAction(act, deps) then
                sent = sent + 1
            end
        end
    end

    if type(events) == "table" and #events > 0 then
        local fired = st.firedOnce
        for _, ev in ipairs(events) do
            if type(ev) == "table" then
                local listKey = (ev.kind == "exit") and "on_volume_exit" or "on_volume_enter"
                local rules = type(sc[listKey]) == "table" and sc[listKey] or {}
                local evFold = fold(ev.folded or ev.volume)
                for idx, rule in ipairs(rules) do
                    if type(rule) == "table" and fold(rule.volume) == evFold then
                        local onceKey = listKey .. ":" .. tostring(rule.script or idx) .. ":" .. evFold
                        if not (rule.once and fired[onceKey]) then
                            if rule.once then fired[onceKey] = true end
                            for _, act in ipairs(type(rule.actions) == "table" and rule.actions or {}) do
                                if ScenarioScripts.dispatchAction(act, deps) then
                                    sent = sent + 1
                                end
                            end
                        end
                    end
                end
            end
        end
    end
    return sent
end

function ScenarioScripts.tick()
    if not env or not env.Current then return 0, false end
    local level = env.Current.level
    if type(level) ~= "table" or type(level.scenario_scripts) ~= "table" then return 0, false end
    local sc = level.scenario_scripts
    local hasVolumeRules = (type(sc.on_volume_enter) == "table" and #sc.on_volume_enter > 0)
        or (type(sc.on_volume_exit) == "table" and #sc.on_volume_exit > 0)
    if state.ranStartup and state.level == level and not hasVolumeRules then
        return 0, false
    end
    local okW, world = pcall(function() return env.getWorld and env.getWorld() end)
    local okA, address = pcall(function() return world and world:GetAddress() end)
    if not (okW and okA and address) then
        ScenarioScripts.reset()
        return 0, false
    end
    if address ~= state.world or level ~= state.level then
        ScenarioScripts.reset()
        state.world = address
        state.level = level
    end

    if state.ranStartup and not hasVolumeRules then
        return 0, false
    end

    local events = {}
    if hasVolumeRules then
        if env.Spatial and type(env.Spatial.active) == "function" and env.Spatial.active() then
            local okE, trEvents = pcall(env.Spatial.drainEvents)
            if okE and type(trEvents) == "table" then events = trEvents end
        elseif env.Triggers and type(env.Triggers.snapshot) == "function"
            and type(env.Triggers.stepTransitions) == "function" then
            local okS, snap = pcall(env.Triggers.snapshot)
            if okS and type(snap) == "table" then
                local nextMap, trEvents = env.Triggers.stepTransitions(state.prevOcc, snap)
                state.prevOcc = nextMap
                events = trEvents or {}
            end
        end
    end
    return ScenarioScripts.evaluate(level, events, env, state), hasVolumeRules
end

return ScenarioScripts
