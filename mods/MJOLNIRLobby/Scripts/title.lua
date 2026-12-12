-- MJOLNIR Lobby: from launch straight to the main menu, past PRESS ENTER TO
-- START.
--
-- The title screen (WBP_TitleMenu_C) waits for a key, and its start button
-- is the whole sign-in: the button's click event logs the player in (and, on
-- a first launch, links their Microsoft account with a device code), loads
-- their settings and opens the main menu. So the button is pressed for the
-- player, once, the moment the screen takes input. Everything the sign-in
-- shows still shows: its spinner, the account link, and a sign-in failure,
-- whose popup waits for the player as before. Only the first press of a run
-- is made: after a failure, or a sign-out that brings the title back, the
-- player presses start themselves. Hosting still waits for the main menu
-- (UI.startupReady in main.lua): the press only starts the sign-in.
--
-- "Ready" is the screen's own state: activated and on screen, IsInteractive
-- set (the screen sets it once it takes input, and clears it while a sign-in
-- runs), no sign-in in progress, and no popup over it.
--
-- Turned off by "Skip the title screen" in the launcher's settings for this
-- mod (mod.json; saved to <ue4ss>\mjolnir-settings\MJOLNIRLobby.json).
--
-- Why Lua (CLAUDE.md, "Lua last"): the title screen is a cooked frontend
-- Blueprint, and nothing in the simulation, the engine's settings or our
-- baked data decides whether it waits for a key. This is setup only: one
-- notification for the widget being made (it is made once a run, often
-- before the mods load), two hooks on its own Blueprint functions, which the
-- game calls a few times a run, and one press. Once pressed, each returns
-- at once. No loop and no timer.

local Title = {}

Title.CLASS = "/Game/UI/Frontend/TitleMenu/Widgets/WBP_TitleMenu.WBP_TitleMenu_C"
Title.CLASS_NAME = "WBP_TitleMenu_C"
Title.SETTING = "skip_title_screen"
-- The screen's own functions that end in a state the press may follow: its
-- activation, and the one that makes it take input.
Title.READY_EVENTS = { "BP_OnActivated", "SetIsInteractive" }

local log = function() end
local pressed = false
local hooked = false

local function valid(o)
    local ok, yes = pcall(function() return o ~= nil and o:IsValid() end)
    return ok and yes == true
end

--- The settings file says to keep the title screen. A missing or unreadable
--- file is the default: skip it.
function Title.enabled(path, json)
    local f = path and io.open(path, "rb")
    if not f then return true end
    local raw = f:read("*a")
    f:close()
    local ok, t = pcall(json.decode, raw or "")
    if ok and type(t) == "table" and type(t.values) == "table" and t.values[Title.SETTING] == false then
        return false
    end
    return true
end

--- A popup up over the title, from the UI layout it sits in.
local function popupUp(w)
    local layout = w.OwningLayout
    if not valid(layout) then
        -- The layout's widget tree holds the title: tree, then layout.
        layout = w:GetOuter()
        layout = valid(layout) and layout:GetOuter() or nil
    end
    if not valid(layout) then return false end
    local ok, stack = pcall(function() return layout.PopupsStack end)
    if not (ok and valid(stack)) then return false end
    return valid(stack:GetActiveWidget())
end

--- The screen takes input and nothing is in its way.
function Title.ready(w)
    if not valid(w) then return false end
    local ok, yes = pcall(function()
        return w:IsActivated() and w:IsVisible() and w.IsInteractive == true
            and w.IsLoginInProgress ~= true and not popupUp(w)
    end)
    return ok and yes == true
end

local function check(w)
    if pressed or not Title.ready(w) then return end
    pressed = true
    local ok, err = pcall(function()
        w:BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature(nil)
    end)
    if ok then
        log("title screen: pressed start (to keep the title screen, turn off Skip the title screen "
            .. "in MJOLNIRLobby's settings in the MJOLNIR launcher)")
    else
        log("title screen: could not press start: " .. tostring(err))
    end
end

--- The hooks need the class loaded: once a title exists, it is.
local function hook()
    if hooked then return end
    hooked = true
    for _, fn in ipairs(Title.READY_EVENTS) do
        -- The parameters are never read: the check reads the widget itself,
        -- a frame later, once the function that called this one is done.
        local ok, err = pcall(RegisterHook, Title.CLASS .. ":" .. fn, function(self)
            if pressed then return end
            local w = self:get()
            ExecuteInGameThread(function() check(w) end)
        end)
        if not ok then log("title screen: " .. fn .. " not hooked: " .. tostring(err)) end
    end
end

--- Arm at module load. `env`: { log, json, settingsPath }.
function Title.start(env)
    log = env.log or log
    if not Title.enabled(env.settingsPath, env.json) then
        log("title screen: kept (Skip the title screen is off in MJOLNIRLobby's settings)")
        return false
    end
    -- A title made from now on (the class need not be loaded yet).
    local watching = pcall(NotifyOnNewObject, Title.CLASS, function(w)
        if pressed then return end
        ExecuteInGameThread(function()
            hook()
            check(w)
        end)
    end)
    if not watching then log("title screen: cannot watch for the title menu") end
    -- One made before the mods loaded, ready or not.
    ExecuteInGameThread(function()
        if pressed then return end
        local made = FindAllOf(Title.CLASS_NAME)
        if not made or #made == 0 then return end
        hook()
        for _, w in ipairs(made) do check(w) end
    end)
    return true
end

return Title
