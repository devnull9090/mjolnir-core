-- Multiplayer has no campaign Restart Mission. Put local tools in that
-- slot, leaving Host Menu and all native actions in their own slots.
local Tools = {}

-- `armory` is the label MJOLNIRArmory gave its entry in the MJOLNIR panel, nil
-- without that mod. It is for one player: its screen and its helmets are the
-- first one's.
function Tools.actions(c, paired, privateSolo, armory)
    local actions = {}
    local function add(label, description, command)
        actions[#actions + 1] = { label = label, description = description, command = command }
    end
    if c.feature("signalLive") then
        if c.feature("cutscene") then
            add("SKIP SCENE", "Skip this scene and continue Signal.", "mjolnir_signal skip")
        end
        add("STOP SIGNAL", "Return to your match now.", "mjolnir_signal stop")
        return actions
    end
    local owner = c.owner()
    if owner == "flycam" then
        add("EXIT FLYCAM", "Return to your player.", "mjolnir_camera off")
        add("TOGGLE HUD", "Show or hide the in-game HUD.", "mjolnir_camera hud")
        return actions
    end
    -- The Armory lies over this list, and may hold the input for a moment
    -- after Back.
    if owner and owner ~= "armory" then return actions end
    if armory and not paired then
        add(armory, "Choose your armor, helmet and weapon skins. Back returns here.", "mjolnir_armory open")
        actions[#actions].over = true
    end
    if c.feature("mixer") then
        add("SOUND MIXER", "Change this map's sound levels on your device.", "mjolnir_sounds")
    end
    if c.feature("color") then
        add("NEXT HUD COLOR", "Cycle your local HUD color preset.", "mjolnir_hud_color_cycle")
    end
    if c.feature("flycam") and not paired then
        add("FLYCAM", "Fly with the sticks and triggers or WASD and mouse. View or Tab shows saved shots. B or F8 exits.", "mjolnir_camera on")
        add("TOGGLE HUD", "Show or hide the in-game HUD.", "mjolnir_camera hud")
        if privateSolo and c.feature("signal") then
            add("PLAY SIGNAL", "Start the local Signal demo. Walk to the drone after the opening scene.", "mjolnir_signal play")
            add("PLAY SIGNAL IN AMBER", "Start the alternate Signal demo.", "mjolnir_signal play amber b")
        end
    end
    return actions
end

function Tools.new(ui, c, env)
    local self = {}
    local current, entry, gate
    c.onPause(function(active) gate = active end)

    local function primary(menu)
        if not ui.split.active() then return true end
        local owner = menu:GetOwningPlayer()
        return ui.valid(owner) and ui.addressOf(owner) == ui.addressOf(ui.playerController())
    end

    local function actions()
        return Tools.actions(c, ui.split.active(), env.privateSolo(), env.armory and env.armory())
    end

    local function run(menu, screen, cmd)
        local pc = ui.playerController()
        if not ui.valid(pc) or not ui.valid(menu) or not primary(menu) then return end
        local world = ui.addressOf(pc:GetWorld())
        local function live()
            return ui.valid(pc) and ui.addressOf(pc) == ui.addressOf(ui.playerController()) and
                (not ui.valid(menu) or primary(menu)) and
                world and world == ui.addressOf(pc:GetWorld()) and env.match()
        end
        ui.pop(screen)
        -- Unwind CommonUI one screen at a time. Never start a tool over
        -- a different screen, during travel or with UI-only input.
        local tries = 0
        -- A tool that never starts looks like #635 to the player, so the log
        -- names the tool and what it waited for.
        local function again(step, reason)
            tries = tries + 1
            if tries < 10 then return ExecuteInGameThreadWithDelay(50, step) end
            ui.log("pause tools: gave up on " .. cmd .. ", " .. reason)
        end
        local function resume()
            if not live() or not ui.valid(menu) or current ~= menu then return end
            if not menu:IsActivated() then return again(resume, "the pause menu did not come back") end
            -- The pause screen is four widgets, and its background keeps the
            -- game in menu input until it is removed. Closing this one alone
            -- locked the player out (#635). RESUME removes all four.
            menu:ResumeGame()
            tries = 0
            local function launch()
                if not live() or current ~= menu then return end
                if gate or (ui.valid(menu) and menu:IsActivated()) then
                    return again(launch, "a menu still has the input")
                end
                for _, a in ipairs(actions()) do
                    if a.command == cmd then
                        env.run(pc, cmd)
                        break
                    end
                end
            end
            ExecuteInGameThreadWithDelay(100, launch)
        end
        ExecuteInGameThreadWithDelay(60, resume)
    end

    -- A full screen of its own opens over this one, as the host menu's lists
    -- do: the game's menu keeps the input all along, and Back comes here.
    local function runOver(menu, cmd)
        local pc = ui.playerController()
        if not ui.valid(pc) or not ui.valid(menu) or not primary(menu) or not env.match() then return end
        for _, a in ipairs(actions()) do
            if a.command == cmd then return env.run(pc, cmd) end
        end
    end

    local function open()
        local menu, screen = current, nil
        if not ui.valid(menu) or not menu:IsActivated() or not primary(menu) or not env.match() then return end
        local buttons = {}
        local picked = false
        for _, option in ipairs(actions()) do
            local cmd = option.command
            buttons[#buttons + 1] = { label = option.label, description = option.description, onClick = function()
                if picked or not screen then return end
                if option.over then return runOver(menu, cmd) end
                picked = true
                run(menu, screen, cmd)
            end }
        end
        if #buttons == 0 then return end
        screen = ui.push({
            layout = menu:GetOuter():GetOuter(), title = "MJOLNIR TOOLS", subtitle = "LOCAL SETTINGS",
            description = "Choose a tool to resume the match and use it.", buttons = buttons,
        })
    end

    function self.adopt(menu)
        if not primary(menu) then return end
        local same = ui.addressOf(current) == ui.addressOf(menu)
        if not same then
            if entry then ui.forgetButton(entry) end
            current, entry = menu, nil
        end
        local available = #actions() > 0
        if not entry or not ui.valid(entry.widget) then
            if not available then return end
            local container = menu.PauseButtonContainer
            local restart = ui.addressOf(menu.RestartMissionButton)
            if not restart then return end
            for i = 0, container:GetChildrenCount() - 1 do
                if ui.addressOf(container:GetChildAt(i)) == restart then
                    local button = ui.button(menu, "MJOLNIR TOOLS", open)
                    if not button then return end
                    container:ReplaceButtonContainerChildAt(i, button.widget)
                    entry = button
                    break
                end
            end
        end
        if entry then
            ui.label(entry, "MJOLNIR TOOLS")
            entry.widget:SetVisibility(available and 0 or 1)
        end
    end
    return self
end

return Tools
