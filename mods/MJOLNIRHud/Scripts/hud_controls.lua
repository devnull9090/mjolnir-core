-- View alone remains the normal hold-to-show scoreboard. Only the primary
-- local player can start chat, open the shared map or edit local settings.
-- Use the existing HUD frame, and only sample directions while View is held.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Hud = {}
local function direction(pc, down, reader)
    if down(pc, "up", reader) then return "up" end
    if down(pc, "down", reader) then return "down" end
    if down(pc, "left", reader) then return "left" end
    if down(pc, "right", reader) then return "right" end
end

function Hud.new(controls, keyboard, input, deps)
    local self = { pad = false, used = false, available = input ~= nil }
    local last, nextDevice = nil, 0
    local device = controls.new()
    local board = input and input.read and input.voicePressed and controls.new(input.read)
    local boardRoute

    function self.reset()
        nextDevice, last, self.used = 0, nil, false
        if input then input:reset() end
        if board then board:reset(); boardRoute = nil end
    end

    -- Use the foreground native key sample only while the primary board
    -- is visible. D-pad shortcuts keep their usual chat/map/mixer actions.
    function self.voiceKey(t, match, shown)
        if not board then return end
        local route = shown and not controls.owner() and (boardRoute or controls.route(match.second ~= nil))
        if not route or not board:poll(t, route, true) then
            if boardRoute then board:reset(); boardRoute = nil end
            return
        end
        boardRoute = route
        if board:pressed("up") and not board:padDown("up") then return "previous" end
        if board:pressed("down") and not board:padDown("down") then return "next" end
        if boardRoute ~= 2 then
            if board:padPressed("lb") then return "previous" end
            if board:padPressed("rb") then return "next" end
            if board:padPressed("y") then return "toggle" end
        end
        if board:pressed("voice") then return "toggle" end
    end

    self.voiceAvailable = board ~= nil

    function self.hint(match, guest)
        if guest then return L("chat.board.guest", "P2     RELEASE VIEW TO RETURN") end
        if not self.pad then
            local team = match.mode.teams and ("     " .. L("chat.board.team_key", "Y  TEAM")) or ""
            local map = match.variant == "warfare" and ("     " .. L("chat.board.map_key", "M  MAP")) or ""
            return L("chat.board.chat_key", "T  CHAT") .. team .. map .. "     " .. L("chat.board.release_key", "RELEASE TAB TO RETURN")
        end
        if not input then return L("chat.board.release_pad", "RELEASE VIEW TO RETURN") end
        local team = match.mode.teams and ("   " .. L("chat.board.team_pad", "RIGHT  TEAM")) or ""
        local map = match.variant == "warfare" and ("   " .. L("chat.board.map_pad", "UP  MAP")) or ""
        local mixer = controls.feature("mixer") and ("   " .. L("chat.board.mixer_pad", "DOWN  MIXER")) or ""
        return L("chat.board.chat_pad", "VIEW + D-PAD   /   LEFT  CHAT") .. team .. map .. mixer
    end

    function self.frame(t, pc, match, map, reader)
        if not pc then return end
        if t >= nextDevice then
            self.pad = device:isPad(pc)
            nextDevice = t + .2
        end
        if not input or match.variant == "theater" then return end
        if not controls.down(pc, "view", reader) then
            last, self.used = false, false
            return
        end
        if match.over then return end
        if deps.blocked() or deps.hidden() then
            last = nil
            return
        end
        -- The guest pad reports its own View in keyboard + pad games.
        if match.second and controls.route(true) == 2 then return end
        self.pad, device.gamepad = true, true
        local dir = direction(pc, controls.down, reader)
        local pressed = dir and last == false
        last = dir or false
        if not pressed then return end
        if dir == "up" and match.variant == "warfare" and map then
            map.toggle()
        elseif dir == "down" then
            if map and map.open then map.cycleZoom()
            elseif controls.feature("mixer") then deps.mixer()
            else return end
        elseif dir == "left" or dir == "right" then
            if map and map.open then map.close() end
            deps.chat(dir == "left" and "all" or "team")
        else
            return
        end
        self.used = true
    end

    -- InputMode_UIOnlyEx stops the game and the UE key state together.
    -- Focused buttons can still deliver native clicks. Invoke the same
    -- guarded handlers for a pad press the UI didn't handle.
    function self.begin(split)
        controls.capture("chat", true)
        self.route = controls.route(split)
        self.rulesFocus = nil
        if self.route == 2 then self.pad = false end
        if input then input:reset() end
    end

    function self.finish()
        controls.capture("chat", false)
        if keyboard then keyboard:hide() end
        if input then input:reset() end
    end

    function self.busy()
        return controls.owner() ~= nil or controls.console()
    end

    function self.modal(t, w, rules)
        if not input or not input:poll(t, self.route) then return end
        if input:padPressed("b") then return "cancel" end
        if input.pad ~= 0 then self.pad = true end
        if input.keys ~= 0 or self.route == 2 then self.pad = false end
        if rules then
            local yes, no = w.ChatRulesAccept, w.ChatRulesDecline
            if input.move == "right" or input.move == "down" then no:SetFocus()
            elseif input.move == "left" or input.move == "up" then yes:SetFocus() end
            local focus = no:HasKeyboardFocus() and "cancel" or yes:HasKeyboardFocus() and "agree" or nil
            if not focus and self.pad then
                no:SetFocus()
                input.accept = nil
                return
            end
            if self.rulesFocus ~= focus then
                self.rulesFocus = focus
                local selected = { R = .22, G = 1, B = 1, A = 1 }
                local normal = { R = 1, G = 1, B = 1, A = 1 }
                yes:SetColorAndOpacity(focus == "agree" and selected or normal)
                no:SetColorAndOpacity(focus == "cancel" and selected or normal)
            end
            local target = focus == "agree" and yes or no
            if input:click(focus, focus and target:IsPressed()) then return focus end
            return
        end
        if self.pad then
            keyboard:show(w, true)
            local box = w.ChatInput
            local value, action = keyboard:edit(input, box:GetText():ToString(), deps.maxBytes)
            if value then box:SetText(FText(value)) end
            return action
        end
        keyboard:hide()
    end
    return self
end
return Hud
