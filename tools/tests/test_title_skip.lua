-- MJOLNIRLobby's title screen skip (Scripts/title.lua) without a game: one
-- press, only when the screen is ready, through each way the title can come
-- up, and none when the player's settings keep the title screen.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local PRESS = "BndEvt__WBP_TitleMenu_WBP_MeteoriteStandaloneButtonDefault_K2Node_ComponentBoundEvent_1_CommonButtonBaseClicked__DelegateSignature"

local function object(fields)
    fields = fields or {}
    local o = { alive = true }
    for k, v in pairs(fields) do o[k] = v end
    o.IsValid = function(self) return self.alive end
    return o
end

local function stack(active) return object({ GetActiveWidget = function() return active or object({ alive = false }) end }) end

local function title(state)
    local w = object({ activated = state.activated, visible = state.visible, IsInteractive = state.interactive,
        IsLoginInProgress = state.login or false, presses = 0 })
    w.IsActivated = function(self) return self.activated end
    w.IsVisible = function(self) return self.visible end
    w.OwningLayout = object({ PopupsStack = stack(state.popup) })
    w.GetOuter = function() return object({ alive = false }) end
    w[PRESS] = function(self, arg)
        assert(arg == nil, "the click event takes no widget")
        self.presses = self.presses + 1
        self.IsLoginInProgress = true
        self.IsInteractive = false
    end
    return w
end

--- A fresh copy of the module and a fake UE4SS around it.
local function load(made, settings)
    local env = { queued = {}, hooks = {}, notify = nil, lines = {}, made = made or {} }
    local G = setmetatable({
        ExecuteInGameThread = function(fn) env.queued[#env.queued + 1] = fn end,
        RegisterHook = function(name, fn) env.hooks[name] = fn end,
        NotifyOnNewObject = function(class, fn) env.notify = { class = class, fn = fn } end,
        FindAllOf = function(name) return name == "WBP_TitleMenu_C" and env.made or nil end,
        io = { open = function(path)
            if path ~= "settings.json" or not settings then return nil end
            return { read = function() return settings end, close = function() end }
        end },
    }, { __index = _G })
    env.Title = assert(loadfile("mods/MJOLNIRLobby/Scripts/title.lua", "t", G))()
    env.run = function()
        while #env.queued > 0 do table.remove(env.queued, 1)() end
    end
    env.fire = function(fn, w)
        env.hooks[env.Title.CLASS .. ":" .. fn]({ get = function() return w end })
        env.run()
    end
    local json = dofile("mods/MJOLNIRLobby/Scripts/json.lua")
    env.started = env.Title.start({ log = function(s) env.lines[#env.lines + 1] = s end, json = json,
        settingsPath = "settings.json" })
    return env
end

local READY = { activated = true, visible = true, interactive = true }

-- Up and ready before the mods load (PC 1, 2026-12-02): pressed at once.
do
    local w = title(READY)
    local env = load({ title({ activated = false, visible = false, interactive = false }), w })
    eq(env.started, true, "armed")
    eq(env.notify.class, env.Title.CLASS, "watches the Blueprint class")
    env.run()
    eq(w.presses, 1, "ready title pressed")
    eq(env.lines[1]:find("pressed start", 1, true) ~= nil, true, "says so")
    -- The sign-in's own calls never press again.
    w.IsLoginInProgress, w.IsInteractive = false, true
    env.fire("SetIsInteractive", w)
    env.fire("BP_OnActivated", w)
    env.notify.fn(title(READY))
    env.run()
    eq(w.presses, 1, "one press a run")
end

-- Up but not taking input yet: the press waits for the screen's own call.
do
    local w = title({ activated = true, visible = true, interactive = false })
    local env = load({ w })
    env.run()
    eq(w.presses, 0, "not interactive: no press")
    eq(env.hooks[env.Title.CLASS .. ":SetIsInteractive"] ~= nil, true, "hooked")
    env.fire("SetIsInteractive", w)
    eq(w.presses, 0, "still not interactive")
    w.IsInteractive = true
    env.fire("SetIsInteractive", w)
    eq(w.presses, 1, "pressed once it takes input")
end

-- Made after the mods load: the class is not loaded at first, no hooks.
do
    local env = load({})
    env.run()
    eq(next(env.hooks), nil, "no hooks before a title exists")
    local w = title({ activated = false, visible = false, interactive = false })
    env.notify.fn(w)
    env.run()
    eq(env.hooks[env.Title.CLASS .. ":BP_OnActivated"] ~= nil, true, "hooked once made")
    eq(w.presses, 0, "just made: no press")
    w.IsInteractive = true
    env.fire("SetIsInteractive", w)
    eq(w.presses, 0, "interactive but not activated")
    w.activated, w.visible = true, true
    env.fire("BP_OnActivated", w)
    eq(w.presses, 1, "pressed on activation")
end

-- What the player has to see stays.
for label, state in pairs({
    ["sign-in running"] = { activated = true, visible = true, interactive = true, login = true },
    ["popup over the title"] = { activated = true, visible = true, interactive = true, popup = object() },
    ["hidden"] = { activated = true, visible = false, interactive = true },
}) do
    local w = title(state)
    local env = load({ w })
    env.run()
    eq(w.presses, 0, label .. ": no press")
end
do
    local w = title(READY)
    w.alive = false
    local env = load({ w })
    env.run()
    eq(w.presses, 0, "a freed title is never touched")
end

-- The launcher's setting.
do
    local w = title(READY)
    local env = load({ w }, '{"schema_version":1,"values":{"skip_title_screen":false}}')
    eq(env.started, false, "kept by the setting")
    eq(env.notify, nil, "nothing armed")
    env.run()
    eq(w.presses, 0, "no press")
    eq(env.lines[1]:find("kept", 1, true) ~= nil, true, "says so")
end
for _, raw in ipairs({ '{"schema_version":1,"values":{"skip_title_screen":true}}', '{"values":{}}', "not json" }) do
    local w = title(READY)
    local env = load({ w }, raw)
    env.run()
    eq(w.presses, 1, "skipped by default: " .. raw)
end

print("Title screen skip: " .. checks .. " checks passed")
