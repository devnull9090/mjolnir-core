-- On-demand reads and button actions for a game without a desktop window.
-- Use the live widgets, not last_match.txt. A guest arriving during a vote
-- can have an unrelated result on disk. Never keep a widget across travel.
local screens = {
    scoreboard = "WBP_MJOLNIRScoreboard_C", postgame = "WBP_MJOLNIRPostGame_C",
    lobby = "WBP_MJOLNIRLobby_C", chat = "WBP_MJOLNIRChat_C",
    title = "WBP_TitleMenu_C", menu = "WBP_CampaignMenu_C", dialog = "WBP_MeteoriteDefaultDialog_C",
}

-- Each action is the button, the cooked event string and (where needed)
-- the container whose visibility actually controls the button.
local controls = {
    postgame = {
        overview = { "Tab0", "tab:0", "Tabs" },
        scoreboard = { "Tab1", "tab:1", "Tabs" },
        timeline = { "Tab2", "tab:2", "Tabs" },
        lobby = { "Lobby", "lobby" }, start = { "Start", "start" },
    },
    lobby = { start = { "Start", "start" }, back = { "Back", "back" } },
    chat = { decline = { "ChatRulesDecline", "chat_decline", "ChatRules" } },
}
for i = 0, 3 do
    controls.postgame["vote" .. (i + 1)] = { "Vote" .. i, "vote:" .. i, "VoteRow" .. i }
end

local function visible(w)
    return w and w:IsValid() and w:IsVisible()
end

local function find(screen, pc, class)
    local world = pc:GetWorld():GetAddress()
    local found
    for _, w in ipairs(FindAllOf(class or screens[screen]) or {}) do
        local ok, active = pcall(function()
            if not visible(w) then return false end
            local owner = w:GetOwningPlayer()
            if owner:GetAddress() ~= pc:GetAddress() or owner:GetWorld():GetAddress() ~= world then return false end
            if screen == "scoreboard" or screen == "chat" then return w:IsInViewport() end
            return w:IsActivated()
        end)
        if ok and active then
            if found then return nil, "multiple active " .. screen .. " widgets" end
            found = w
        end
    end
    -- Injected update prompts live on a campaign menu above the stock one.
    -- Only fall through if there is no such prompt, never on ambiguity.
    if not found and screen == "menu" and not class then return find(screen, pc, "WBP_MainMenu_C") end
    return found
end

local function text(w)
    if not (w and w:IsValid()) then return "" end
    return (w:GetText():ToString():gsub("[\r\n\t]", " "))
end

local function enabled(button)
    return visible(button) and button:GetIsEnabled()
end

local function available(w, spec)
    return (not spec[3] or visible(w[spec[3]])) and enabled(w[spec[1]])
end

local function standings(w, lines, postgame)
    local keys = { "Marker", "Name", "Score", "Kills", "Assists", "Deaths" }
    if postgame then keys[#keys + 1] = "Medals" end
    lines[#lines + 1] = "row\t" .. table.concat(keys, "\t")
    -- 16 players and two team headings. The HUD also has an unassigned heading.
    for i = 0, (postgame and 17 or 18) do
        if visible(w["Row" .. i]) then
            local row = { tostring(i) }
            for _, key in ipairs(keys) do row[#row + 1] = text(w[key .. i]) end
            lines[#lines + 1] = table.concat(row, "\t")
        end
    end
end

-- Only an exact, unique visible label can activate a stock button. A changed
-- or translated prompt must be read again. Never assume what "button 1" does.
local function stock(w, screen, action, label)
    local lines, match = { "screen\t" .. screen }, nil
    local canBack = false
    local pending = 0
    if screen == "menu" and w:GetClass():GetFName():ToString() == "WBP_MainMenu_C" then
        -- Stock buttons can look enabled while Halo still ignores their clicks.
        local shaders = FindFirstOf("MeteoriteInstallPSOProgressSubsystem")
        if shaders and shaders:IsValid() then pending = tonumber(shaders.PSOProgress) or 0 end
        if pending > 0 then lines[#lines + 1] = "shaders\t" .. pending end
    end
    local function inspect(button)
        if not enabled(button) then return end
        if button.IsInteractionEnabled and not button:IsInteractionEnabled() then return end
        if button.GetLocked and button:GetLocked() then return end
        if screen == "menu" then
            local name = button:GetFName():ToString()
            -- The update prompt reuses the campaign class. Do not deactivate
            -- a prompt or the root menu with a generic back command.
            if name == "NewGameButton" or name == "AdditionalMissionsButton" then canBack = true end
        end
        local caption = text(button.NameText)
        if caption == "" then return end
        lines[#lines + 1] = "button\t" .. caption
        if caption == label then
            if match then error("ambiguous button label") end
            match = button
        end
    end
    if screen == "dialog" then
        lines[#lines + 1] = "message\t" .. text(w.Message)
        for i = 1, 3 do inspect(w["Button" .. i]) end
    else
        local group = w.MainButtonContainer
        if not visible(group) then return false, "menu buttons unavailable" end
        for i = 0, group:GetChildrenCount() - 1 do inspect(group:GetChildAt(i)) end
    end
    if action == "read" then
        if canBack then lines[#lines + 1] = "actions\tback" end
        return true, table.concat(lines, "\n")
    end
    if action == "back" then
        if not canBack then return false, "back unavailable on this menu" end
        if not w:BP_OnHandleBackAction() and w:IsActivated() then w:DeactivateWidget() end
        return true, "sent menu back"
    end
    if pending > 0 then return false, "waiting for shaders: " .. pending end
    if not match then return false, "no enabled button with that label" end
    -- MJOLNIR's injected buttons ignore a synthetic click unless this
    -- controller has the button selected. Move only the game's UMG selection.
    if screen == "menu" then
        match:SetUserFocus(w:GetOwningPlayer())
        if not (match:HasAnyUserFocus() or match:HasFocusedDescendants()) then
            return false, "the game could not select that button"
        end
    end
    match:HandleButtonClicked()
    return true, "sent press to " .. label
end

-- Payload is one line: screen, action, optional exact button label (tabs).
return function(payload, pc, console)
    local screen, action, suffix = payload:match("^(%w+)\t(%w+)([^\r\n]*)$")
    if not screens[screen] then return false, "unknown screen" end
    if not (pc and pc:IsValid()) then return false, "no local controller" end
    if screen == "scoreboard" and (action == "show" or action == "hide") and suffix == "" then
        if not console then return false, "scoreboard command unavailable" end
        return console("mjolnir_scoreboard " .. (action == "show" and "on" or "off"))
    end
    local w, why = find(screen, pc)
    if not w then return false, why or ("no active " .. screen .. " widget") end
    if screen == "title" then
        local ready = w.IsInteractive and not w.IsLoginInProgress
        if suffix ~= "" then return false, "unexpected button label" end
        if action == "read" then return true, "screen\ttitle\nactions\t" .. (ready and "start" or "") end
        if action ~= "start" or not ready then return false, "title screen is not ready" end
        w:BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature(nil)
        return true, "sent title start"
    end
    if screen == "menu" or screen == "dialog" then
        if action == "read" and suffix == "" then return stock(w, screen, action) end
        local label = suffix:match("^\t([^\t]+)$")
        local back = screen == "menu" and action == "back" and suffix == ""
        if not back and (action ~= "press" or not label or not label:find("%S")) then
            return false, "expected a supported action and an exact label for press"
        end
        if screen == "menu" then
            local dialog, err = find("dialog", pc)
            if dialog or err then return false, "inspect the active dialog first" end
        end
        return stock(w, screen, action, label)
    end
    if suffix ~= "" then return false, "unexpected button label" end
    local buttons = controls[screen] or {}
    if action ~= "read" then
        local spec = buttons[action]
        if not spec or not available(w, spec) then return false, "unknown or unavailable action " .. action end
        w:MJ_Event(spec[2])
        return true, "pressed " .. screen .. " " .. action
    end
    local actions = screen == "scoreboard" and { "hide" } or {}
    for key, spec in pairs(buttons) do
        if available(w, spec) then actions[#actions + 1] = key end
    end
    table.sort(actions)
    local lines = { "screen\t" .. screen, "actions\t" .. table.concat(actions, " ") }
    if screen == "postgame" then
        lines[#lines + 1] = "winner\t" .. text(w.Winner)
        lines[#lines + 1] = "summary\t" .. text(w.Summary)
        lines[#lines + 1] = "timer\t" .. text(w.VoteTimer)
        if visible(w.PageOverview) then
            for i = 0, 2 do
                if visible(w["Pod" .. i]) then
                    lines[#lines + 1] = table.concat({ "podium", text(w["PodPlace" .. i]),
                        text(w["PodName" .. i]), text(w["PodScore" .. i]), text(w["PodLine" .. i]) }, "\t")
                end
            end
        end
    end
    if screen == "scoreboard" or (screen == "postgame" and visible(w.PageBoard)) then
        standings(w, lines, screen == "postgame")
    end
    return true, table.concat(lines, "\n")
end
