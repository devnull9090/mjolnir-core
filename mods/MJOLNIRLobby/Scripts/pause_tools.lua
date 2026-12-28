-- Multiplayer has no campaign Restart Mission. Put local tools in that
-- slot, leaving Host Menu and all native actions in their own slots.
local L = rawget(_G, "MJOLNIRLocale") or function(_, english) return english end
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
            add(L("menu.skip_scene", "SKIP SCENE"), L("menu.skip_scene_help", "Skip this scene and continue Signal."), "mjolnir_signal skip")
        end
        add(L("menu.stop", "STOP SIGNAL"), L("menu.stop_help", "Return to your match now."), "mjolnir_signal stop")
        return actions
    end
    local owner = c.owner()
    if owner == "flycam" then
        add(L("menu.exit_flycam", "EXIT FLYCAM"), L("menu.exit_flycam_help", "Return to your player."), "mjolnir_camera off")
        add(L("menu.toggle_hud", "TOGGLE HUD"), L("menu.toggle_hud_help", "Show or hide the in-game HUD."), "mjolnir_camera hud")
        return actions
    end
    -- The Armory lies over this list, and may hold the input for a moment
    -- after Back.
    if owner and owner ~= "armory" then return actions end
    if armory and not paired then
        add(armory, L("menu.armory_help", "Choose your armor, helmet and weapon skins. Back returns here."), "mjolnir_armory open")
        actions[#actions].over = true
    end
    if c.feature("mixer") then
        add(L("menu.mixer", "SOUND MIXER"), L("menu.mixer_help", "Change this map's sound levels on your device."), "mjolnir_sounds")
    end
    if c.feature("color") then
        add(L("menu.next_color", "NEXT HUD COLOR"), L("menu.next_color_help", "Cycle your local HUD color preset."), "mjolnir_hud_color_cycle")
    end
    if c.feature("flycam") and not paired then
        add(L("menu.flycam", "FLYCAM"), L("menu.flycam_help", "Fly with the sticks and triggers or WASD and mouse. View or Tab shows saved shots. B or F8 exits."), "mjolnir_camera on")
        add(L("menu.toggle_hud", "TOGGLE HUD"), L("menu.toggle_hud_help", "Show or hide the in-game HUD."), "mjolnir_camera hud")
        if privateSolo and c.feature("signal") then
            add(L("menu.signal", "PLAY SIGNAL"), L("menu.signal_help", "Start the local Signal demo. Walk to the drone after the opening scene."), "mjolnir_signal play")
            add(L("menu.amber", "PLAY SIGNAL IN AMBER"), L("menu.amber_help", "Start the alternate Signal demo."), "mjolnir_signal play amber b")
        end
    end
    return actions
end

function Tools.new(ui, c, env)
    local self = {}
    local current, entry, gate
    local last      -- the pause menu that came up last, whichever player's
    c.onPause(function(active) gate = active end)

    local function primary(menu)
        if not ui.split.active() then return true end
        local owner = menu:GetOwningPlayer()
        return ui.valid(owner) and ui.addressOf(owner) == ui.addressOf(ui.playerController())
    end

    local function actions()
        return Tools.actions(c, ui.split.active(), env.privateSolo(), env.armory and env.armory())
    end

    --- `step`, to be run until it returns nothing: what it still waits for is
    --- tried again in 50 ms, ten times. A tool that never starts looks like
    --- #635 to the player, so the log names it and what it waited for.
    local function patient(what, step)
        local tries = 0
        local function try()
            local waits = step()
            if not waits then return end
            tries = tries + 1
            if tries < 10 then return ExecuteInGameThreadWithDelay(50, try) end
            ui.log("pause tools: gave up on " .. what .. ", " .. waits)
        end
        return try
    end

    --- Back to the match: the screen over the pause menu has been closed, and
    --- the menu goes too once it is on top again. CommonUI unwinds one screen
    --- at a time.
    local function resume(menu, what, live, after)
        ExecuteInGameThreadWithDelay(60, patient(what, function()
            if not live() or not ui.valid(menu) then return end
            if not menu:IsActivated() then return "the pause menu did not come back" end
            -- The pause screen is four widgets, and its background keeps the
            -- game in menu input until it is removed. Closing this one alone
            -- locked the player out (#635). RESUME removes all four.
            menu:ResumeGame()
            if after then ExecuteInGameThreadWithDelay(100, after) end
        end))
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
        local function ours() return live() and current == menu end
        ui.pop(screen)
        -- Never start a tool over a different screen, during travel or with
        -- UI-only input.
        resume(menu, cmd, ours, patient(cmd, function()
            if not ours() then return end
            if gate or (ui.valid(menu) and menu:IsActivated()) then return "a menu still has the input" end
            for _, a in ipairs(actions()) do
                if a.command == cmd then
                    env.run(pc, cmd)
                    break
                end
            end
        end))
    end

    --- For HOST MENU, which has closed its own screen: the pause menu goes too.
    function self.resume(what)
        if last then resume(last, what, env.match) end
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
            layout = menu:GetOuter():GetOuter(), title = L("menu.tools", "MJOLNIR TOOLS"), subtitle = L("menu.local_settings", "LOCAL SETTINGS"),
            description = L("menu.tool_help", "Choose a tool to resume the match and use it."), buttons = buttons,
        })
    end

    function self.adopt(menu)
        last = menu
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
                    local button = ui.button(menu, L("menu.tools", "MJOLNIR TOOLS"), open)
                    if not button then return end
                    container:ReplaceButtonContainerChildAt(i, button.widget)
                    entry = button
                    break
                end
            end
        end
        if entry then
            ui.label(entry, L("menu.tools", "MJOLNIR TOOLS"))
            entry.widget:SetVisibility(available and 0 or 1)
        end
    end
    return self
end

return Tools
