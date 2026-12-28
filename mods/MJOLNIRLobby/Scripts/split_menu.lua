-- Player actions shared by the main menu corner, the lobby's CommonUI
-- screen and the Ctrl shortcuts. The caller keeps its own navigation.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
return function(ui, split, env)
    local opts = split.options
    local panel, panelFromLobby
    local nav = opts.enabled and not opts.stock and ui.navigation
    local addKey, removeKey = nav and nav.shortcut("Y"), nav and nav.shortcut("U")
    local self = {}

    function self.shortcut(add)
        if add then return addKey and "CTRL+Y" or "+" end
        return removeKey and "CTRL+U" or "-"
    end

    local function input()
        return opts.keyboard and L("menu.keyboard_full", "KEYBOARD + GAMEPAD") or L("menu.two_pads", "TWO CONTROLLERS")
    end

    local function layout()
        return opts.vertical and L("menu.vertical", "SIDE BY SIDE") or L("menu.horizontal", "TOP AND BOTTOM")
    end

    function self.status()
        if opts.stock then return L("menu.stock", "LOCAL ONLY   /   UE4SS SPLITSCREENMOD IS ACTIVE") end
        if not split.managed() then return L("menu.external", "LOCAL ONLY   /   EXTERNAL PLAYER 2") end
        if opts.warning then return L("menu.warning", "LOCAL ONLY   /   {warning}", { warning = opts.warning }) end
        return L("menu.local", "LOCAL ONLY   /   {input}   /   {layout}   /   2 PLAYERS",
            { input = input(), layout = layout() })
    end

    local function description()
        if opts.stock then
            return L("menu.disable_help", "UE4SS SplitScreenMod is active.\n\nSet SplitScreenMod : 0 in mods.txt and remove SplitScreenMod/Enabled.txt if present.\n\nRestart the game to use MJOLNIR split screen.")
        end
        if split.active() and not split.managed() then
            return L("menu.external_help", "Player 2 joined outside MJOLNIR. Remove the guest the same way they joined or restart the game to use this setup.")
        end
        local shortcut = split.active() and (removeKey and L("menu.remove_hint", "\n\nCtrl + U   /   Remove Player 2"))
            or (not split.active() and addKey and L("menu.add_hint", "\n\nCtrl + Y   /   Add Player 2"))
        return (opts.warning and opts.warning .. "\n\n" or "")
            .. (opts.vertical and L("menu.left", "P1   /   LEFT") or L("menu.top", "P1   /   TOP"))
            .. (opts.keyboard and L("menu.keyboard_mouse", "   /   Keyboard and mouse") or L("menu.controller_1", "   /   Controller 1"))
            .. (opts.vertical and L("menu.right", "\nP2   /   RIGHT") or L("menu.bottom", "\nP2   /   BOTTOM"))
            .. (opts.keyboard and L("menu.controller_1", "   /   Controller 1") or L("menu.controller_2", "   /   Controller 2"))
            .. L("menu.split_help", "\n\nSelect the controls or layout to change them.\nConnect controllers before you start.\nLocal matches are private.")
            .. L("menu.firefight_help", "\n\nFor local Firefight, return to the main menu.\nChoose Firefight, Create Match, then Serverless.")
            .. (shortcut or "")
    end

    -- In the cooked lobby CU5 moves keyboard focus with the D-pad but
    -- leaves the buttons unlit and consumes Accept. Use the mouse actions
    -- for this screen only. CommonUI already handles Back and the setup.
    local watching, lastScreen, lastKey
    local actions = {
        Start = "start", Invite = "invite", ChangeMap = "changemap", GameType = "gametype",
        GameSettings = "gamesettings", Back = "back",
        MapTile = "changemap", ModeTile = "gametype", RulesButton = "gamesettings",
    }
    local function highlight(button, on)
        if not ui.valid(button) then return end
        button:SetColorAndOpacity({ R = on and 0.1 or 1, G = 1, B = 1, A = 1 })
        button:SetRenderTranslation({ X = on and 16 or 0, Y = 0 })
    end

    function self.watchLobby(screen)
        if watching == screen or not split.managed() or not env.alive(screen) then return end
        watching = screen
        local id = ui.addressOf(screen)
        local focus, wasDown, pressed
        local resume = id == lastScreen and lastKey or "Start"
        local function sample()
            if not split.managed() or not env.alive(screen) or not screen:IsVisible() then return end
            local current
            local card = env.cardOpen()
            -- Closing a setup screen can leave the lobby without a focused
            -- child. Restore it once on return, never during navigation.
            if resume and not card and not screen:HasFocusedDescendants() then
                local button = screen[resume]
                if ui.valid(button) and button:IsVisible() and button:GetIsEnabled() then button:SetFocus() end
            end
            resume = nil
            if not card and screen:HasFocusedDescendants() then
                for key in pairs(actions) do
                    local button = screen[key]
                    if ui.valid(button) and button:HasKeyboardFocus() and button:IsVisible()
                        and button:GetIsEnabled() then current = key break end
                end
            end
            if current ~= focus then
                if focus then highlight(screen[focus], false) end
                if current then
                    highlight(screen[current], true)
                    lastScreen, lastKey = id, current
                end
                focus, pressed = current, nil
            end
            local down = env.accept(opts.keyboard)
            -- Ignore an input held when entering this screen, and cancel
            -- on focus change, a native button press or a disconnected pad.
            if down == nil or not focus or screen[focus]:IsPressed() then
                pressed = nil
            elseif down and wasDown == false then
                pressed = true
            elseif not down and pressed then
                pressed = nil
                screen:MJ_Event(actions[focus])
            end
            wasDown = down
            return true
        end
        local function tick()
            if watching ~= screen then return end
            local ok, more = pcall(sample)
            if ok and more then return ExecuteInGameThreadWithDelay(32, tick) end
            watching = nil
            if focus and ui.valid(screen) then pcall(highlight, screen[focus], false) end
            if not ok then ui.log("split screen lobby: " .. tostring(more)) end
        end
        ExecuteInGameThreadWithDelay(32, tick)
    end

    function self.change(add)
        local ok, note = split.change(add)
        ui.log("split screen: " .. note)
        if ok then env.refreshLobby() end
        return ok, note
    end

    local function change(add, rec, fromLobby)
        if rec and not env.alive(rec.screen) then return end
        local ok, note = self.change(add)
        if not ok then
            if rec then ui.describe(rec, note)
            elseif fromLobby then env.note(note)
            else env.mainChanged(note) end
            return
        end
        if rec then ui.pop(rec) end
        if fromLobby then env.note(add and self.status() or note) else env.mainChanged() end
    end

    function self.press(key)
        local add = key == "add"
        if not ((add and addKey) or (key == "remove" and removeKey)) then return end
        if not env.inFrontend() or ui.shadersCompiling() or env.cardOpen() then return end
        local setup = panel and env.alive(panel.screen) and panel or nil
        local lobby = env.alive(env.lobby())
        if setup or lobby or env.mainReady() then
            change(add, setup, lobby or (setup and panelFromLobby))
        end
    end

    -- Setup uses a stock CommonUI screen, outside the lobby and corner
    -- focus loops. Sample its two shortcuts only while it is on top.
    local function watchSetup(rec)
        local id = ui.addressOf(rec.screen)
        local waiting = os.clock() + 1
        local function sample()
            if panel ~= rec or not ui.valid(rec.screen) then return end
            -- BP_AddWidget can return before activation. A popup can
            -- also cover the panel while it stays activated.
            if not env.alive(rec.screen) then return waiting and os.clock() < waiting end
            waiting = nil
            if not ui.menuReady(rec.screen) then nav.press(id, false); return true end
            local key = nav.press(id, true)
            if key then self.press(key) end
            return true
        end
        local function tick()
            local ok, more = pcall(sample)
            if ok and more then return ExecuteInGameThreadWithDelay(40, tick) end
            nav.press(id, false)
            if not ok then ui.log("split screen shortcuts: " .. tostring(more)) end
        end
        ExecuteInGameThreadWithDelay(40, tick)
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
            button(L("ui.invite", "INVITE FRIENDS"), function()
                ui.pop(rec)
                ExecuteInGameThreadWithDelay(250, env.invite)
            end, L("menu.invite_help", "Invite online friends to your fireteam. For a second player on this PC, choose ADD PLAYER 2."))
        end
        local external = opts.stock or (active and not split.managed())
        if external then
            button(L("ui.back", "BACK"), function() ui.pop(rec) end)
        elseif active then
            button(fromLobby and L("menu.back_lobby", "BACK TO LOBBY") or L("menu.open_lobby", "OPEN LOBBY"), function()
                ui.pop(rec)
                if not fromLobby then ExecuteInGameThreadWithDelay(250, env.openLobby) end
            end)
        else
            button(L("menu.add", "ADD PLAYER 2"), function() change(true, rec, fromLobby) end)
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
            button(L("menu.remove", "REMOVE PLAYER 2"), function() change(false, rec, fromLobby) end,
                L("menu.remove_help", "Return to one player and restore your controller settings. Your game stays private."))
        end
        rec = ui.push({
            title = fromLobby and not active and L("menu.add_players", "ADD PLAYERS") or L("menu.split", "SPLIT SCREEN"),
            subtitle = active and L("menu.two", "LOCAL MULTIPLAYER  /  2 OF 2") or L("menu.one", "LOCAL MULTIPLAYER  /  1 OF 2"),
            description = description(), buttons = buttons,
        })
        panel, panelFromLobby = rec, fromLobby
        if rec and not active and not fromLobby then pcall(env.hideInvites, rec.screen) end
        if rec and (addKey or removeKey) then watchSetup(rec) end
    end
    return self
end
