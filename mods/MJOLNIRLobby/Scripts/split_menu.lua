-- The same CommonUI screen and game-thread actions from the main menu,
-- MULTIPLAYER and the UE4SS shortcuts. Works with existing UI containers.
return function(ui, split, env)
    local opts = split.options
    local entry, menuId, panel, panelFromLobby
    local addKey, removeKey
    local self = {}

    local function input()
        return opts.keyboard and "KEYBOARD + GAMEPAD" or "TWO CONTROLLERS"
    end

    local function layout()
        return opts.vertical and "SIDE BY SIDE" or "TOP AND BOTTOM"
    end

    function self.status()
        if opts.stock then return "LOCAL ONLY   /   UE4SS SPLITSCREENMOD IS ACTIVE" end
        if not split.managed() then return "LOCAL ONLY   /   EXTERNAL PLAYER 2" end
        return "LOCAL ONLY   /   " .. input() .. "   /   " .. layout() .. "   /   2 PLAYERS"
    end

    local function description()
        if opts.stock then
            return "UE4SS SplitScreenMod is active.\n\nSet SplitScreenMod : 0 in mods.txt and remove SplitScreenMod/Enabled.txt if present.\n\nRestart the game to use MJOLNIR split screen."
        end
        if split.active() and not split.managed() then
            return "Player 2 joined outside MJOLNIR. Remove the guest the same way they joined or restart the game to use this setup."
        end
        local shortcut = split.active() and (removeKey and "\n\nCtrl + U   /   Remove Player 2")
            or (not split.active() and addKey and "\n\nCtrl + Y   /   Add Player 2")
        return (opts.vertical and "P1   /   LEFT" or "P1   /   TOP")
            .. (opts.keyboard and "   /   Keyboard and mouse" or "   /   Controller 1")
            .. (opts.vertical and "\nP2   /   RIGHT" or "\nP2   /   BOTTOM")
            .. (opts.keyboard and "   /   Controller 1" or "   /   Controller 2")
            .. "\n\nSelect the controls or layout to change them.\n\nConnect controllers before you start.\nLocal matches are private."
            .. (shortcut or "")
    end

    local function menuLabel()
        return split.active() and "SPLIT SCREEN  2/2" or "SPLIT SCREEN"
    end

    local function refresh()
        if entry and ui.valid(entry.widget) then ui.label(entry, menuLabel()) end
        env.refreshLobby()
    end

    local function change(add, rec, fromLobby)
        if rec and not env.alive(rec.screen) then return end
        local ok, note = split.change(add)
        ui.log("split screen: " .. note)
        if not ok then
            if rec then ui.describe(rec, note) else env.note(note) end
            return
        end
        if rec then ui.pop(rec) end
        refresh()
        if add and not fromLobby then
            -- Pop the setup screen before asking the stack for the lobby.
            ExecuteInGameThreadWithDelay(250, function()
                if split.active() and env.inFrontend() and not env.alive(env.lobby()) then env.openLobby() end
            end)
        else
            env.note(add and self.status() or note)
        end
    end

    function self.open(fromLobby)
        if not opts.enabled or not env.inFrontend() or ui.shadersCompiling() then return end
        if panel and env.alive(panel.screen) then return end
        local active = split.active()
        local buttons, rec = {}, nil
        local function button(label, click, help)
            buttons[#buttons + 1] = { label = label, onClick = click, description = help }
        end
        if fromLobby and not active then
            button("INVITE FRIENDS", function()
                ui.pop(rec)
                ExecuteInGameThreadWithDelay(250, env.invite)
            end, "Invite online friends to your fireteam. For a second player on this PC, choose ADD PLAYER 2.")
        end
        local external = opts.stock or (active and not split.managed())
        if external then
            button("BACK", function() ui.pop(rec) end)
        elseif active then
            button(fromLobby and "BACK TO LOBBY" or "OPEN LOBBY", function()
                ui.pop(rec)
                if not fromLobby then ExecuteInGameThreadWithDelay(250, env.openLobby) end
            end)
        else
            button("ADD PLAYER 2", function() change(true, rec, fromLobby) end)
        end
        local function choice(key, label)
            local i = #buttons + 1
            button(label(), function()
                if not rec or not env.alive(rec.screen) then return end
                local ok, why = split.toggle(key)
                if not ok then ui.describe(rec, why) return end
                local b = rec.buttons[i]
                b.label = label()
                ui.label(b, b.label)
                ui.describe(rec, description())
            end)
        end
        if not external then
            choice("keyboard", input)
            choice("vertical", layout)
        end
        if active and not external then
            button("REMOVE PLAYER 2", function() change(false, rec, fromLobby) end,
                "Return to one player and restore your controller settings. Your game stays private.")
        end
        rec = ui.push({
            title = fromLobby and not active and "ADD PLAYERS" or "SPLIT SCREEN",
            subtitle = active and "LOCAL MULTIPLAYER  /  2 OF 2" or "LOCAL MULTIPLAYER  /  1 OF 2",
            description = description(), buttons = buttons,
        })
        panel, panelFromLobby = rec, fromLobby
        if rec and not active and not fromLobby then pcall(env.hideInvites, rec.screen) end
    end

    function self.inject(menu)
        if not opts.enabled or not ui.valid(menu) then return end
        if menuId == ui.addressOf(menu) and entry and ui.valid(entry.widget) then
            ui.label(entry, menuLabel())
            return
        end
        local b, why = ui.button(menu, menuLabel(), function() self.open(false) end)
        if not b then ui.log("split screen button: " .. tostring(why)) return end
        if not ui.valid(menu.MainButtonContainer) then return end
        menu.MainButtonContainer:AddChildToButtonContainer(b.widget)
        menuId, entry = ui.addressOf(menu), b
        ExecuteInGameThreadWithDelay(60, function()
            if b == entry and ui.valid(b.widget) then
                ui.label(b, menuLabel())
                b.widget:SetVisibility(0)
                ui.syncMainMenuShaderLock(menu)
            end
        end)
    end

    function self.style(style)
        if entry then ui.applyShaderLockStyle(entry.widget, style) end
    end

    if opts.enabled and not opts.stock then
        local function bind(key, add)
            local mods = { ModifierKey.CONTROL }
            if IsKeyBindRegistered and IsKeyBindRegistered(key, mods) then return end
            RegisterKeyBind(key, mods, function()
                ExecuteInGameThread(function()
                    if not env.inFrontend() then return end
                    local setup = panel and env.alive(panel.screen) and panel or nil
                    local lobby = env.alive(env.lobby())
                    if setup or lobby or env.alive(env.mainMenu()) then
                        if env.cardOpen() then return end
                        change(add, setup, lobby or (setup and panelFromLobby))
                    end
                end)
            end)
            return true
        end
        -- A UE4SS build without shortcut support still has the full menu.
        local ok, why = pcall(function()
            addKey = bind(Key.Y, true)
            removeKey = bind(Key.U, false)
        end)
        if not ok then ui.log("split screen shortcuts: " .. tostring(why)) end
    end
    return self
end
