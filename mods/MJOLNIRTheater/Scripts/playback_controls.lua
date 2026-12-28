-- Match keyboard and controller playback actions. Keep the sampler alive
-- only while a real film is playing (including a paused film).
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Playback = {}
local SPEEDS = { 0.25, 0.5, 1.0, 1.5, 2.0, 3.0 }
local CAMERAS = { 3, 0, 1, 2 }
local BUTTONS = { "view", "lb", "rb", "up", "down", "a", "x", "y" }
local bindings = {
    { "OPEN_BRACKET", 0xDB, "prev" }, { "CLOSE_BRACKET", 0xDD, "next" },
    { nil, 0xBD, "slower" }, { nil, 0xBB, "faster" },
    { "SUBTRACT", 0x6D, "slower" }, { "ADD", 0x6B, "faster" },
    { "P", 0x50, "pause" }, { "SPACE_BAR", 0x20, "pause" },
    { "F6", 0x75, "camera" }, { "H", 0x48, "hide" },
}

local function index(options, value, fallback)
    for i, n in ipairs(options) do if n == value then return i end end
    return fallback
end

local function action(input)
    if input:padDown("view") then return input:padPressed("x") and "share" or nil end
    if input:padPressed("lb") then return "prev" end
    if input:padPressed("rb") then return "next" end
    if input:padPressed("up") then return "faster" end
    if input:padPressed("down") then return "slower" end
    if input:padPressed("a") then return "pause" end
    if input:padPressed("y") then return "camera" end
    if input:padPressed("x") then return "hide" end
end

function Playback.new(d)
    local state, controls, hud = d.state, d.controls, d.hud
    local input = controls and (controls.menu(d.mods) or controls.new())
    local status, armed, running, nextDevice, lastAction, lastAt
    local self = {}
    local function reset()
        if input then input:reset() end
        armed, lastAction, nextDevice = nil, nil, 0
    end
    local function available()
        if not (state.playbackActive and status) or state.pauseMenuOpen then return false end
        local owner = controls and controls.owner()
        return not owner or owner == "theater"
    end
    local function render()
        if status then hud.render(status, state.totalTicks, state.hudVisible and not state.pauseMenuOpen, state.pad) end
    end

    local function share(now, pad)
        -- A previous match ID or last recording can point at a different
        -- replay. Confirm only the same active, named local film twice.
        local path = d.film()
        local name = path and path:match("([^/\\]+)$")
        local film = name and name:lower()
        if not film or name ~= status.film_name or not (film:match(".+%.film$") or film:match(".+%.filmhce$")) or
            path:find('["\r\n]') or status.play_state ~= "playing" then
            armed = nil
            hud.toast(L("playback.share.choose", "CHOOSE A SAVED FILM IN THE THEATER BROWSER TO SHARE"), 3)
            return
        end
        state.hudVisible = true
        render()
        if armed and now <= armed.expires and armed.path == path and armed.pad == pad then
            armed = nil
            d.send('share_playing "' .. path .. '"')
            hud.toast(L("playback.share.start", "SHARING SAVED FILM TO HUB..."), 3)
            return
        end
        armed = nil
        local message = L("playback.share.confirm", "{key} AGAIN TO SHARE PUBLICLY WITH PLAYER NAMES AND IDS",
            { key = pad and L("playback.key.share", "VIEW + X") or "F7" })
        if hud.toast(message, 4) then armed = { path = path, pad = pad, expires = now + 4 } end
    end

    function self.press(which, pad, now)
        if not available() then reset() return end
        if lastAction == which and now - lastAt < .18 then return end
        lastAction, lastAt = which, now
        if which ~= "share" then armed = nil end
        if state.pad ~= pad then state.pad = pad; render() end
        if which == "prev" or which == "next" then
            d.send(which .. "_bookmark")
        elseif which == "slower" or which == "faster" then
            local at = state.speedIndex + (which == "faster" and 1 or -1)
            if not SPEEDS[at] then return end
            state.speedIndex = at
            d.send(string.format("speed %.2f", SPEEDS[at]))
        elseif which == "pause" then
            d.send("pause")
        elseif which == "camera" then
            state.cameraIndex = state.cameraIndex % #CAMERAS + 1
            local mode = CAMERAS[state.cameraIndex]
            d.send("camera " .. mode)
            hud.toast(L("playback.camera.changed", "CAMERA  {mode}", { mode = hud.cameraLabel(mode) }), 2)
        elseif which == "hide" then
            state.hudVisible = not state.hudVisible
            render()
        elseif which == "share" then
            share(now, pad)
        end
    end

    local function sample()
        if not available() then reset() return end
        local now = os.clock()
        local pc, split = controls.player()
        if not pc then reset() return end
        -- Stick movement in the flying camera must not change speed.
        local route = controls.route(split)
        if not input:gameplay(now, pc, BUTTONS, route, true) then reset() return end
        if input.changed then armed = nil end
        if input:pressed("share") then
            self.press("share", false, now)
        else
            local which = action(input)
            if which then self.press(which, true, now) end
        end
        if now >= nextDevice then
            nextDevice = now + .2
            local pad = route ~= 2 and input:isPad(pc)
            if pad ~= state.pad then state.pad = pad; render() end
        end
    end

    local function tick()
        if not state.playbackActive then running = false return end
        local ok, err = pcall(sample)
        if not ok then
            reset()
            if not self.failed then d.log("playback controls: " .. tostring(err)) end
        end
        self.failed = not ok
        ExecuteInGameThreadWithDelay(state.pauseMenuOpen and 100 or 25, tick)
    end

    function self.update(st)
        local active = hud.shouldShow(st, true) and not st.preview
        local wasActive = state.playbackActive
        state.playbackActive = active
        if not active then
            if wasActive then
                if controls then controls.capture("theater", false) end
                reset()
                status, state.pauseMenuOpen = nil, false
            end
            return
        end
        if not wasActive or not status or st.film_name ~= status.film_name then
            L.refresh()
            reset()
            state.hudVisible = true
            state.speedIndex = index(SPEEDS, st.speed, 3)
            state.cameraIndex = index(CAMERAS, st.live_camera_mode, index(CAMERAS, st.camera_mode, 1))
        end
        status = st
        if controls and not controls.owner() then controls.capture("theater", true) end
        if input and not running then
            running = true
            tick()
        end
    end

    function self.pauseMenu(on)
        state.pauseMenuOpen = on
        reset()
        if state.playbackActive then render() end
    end

    function self.bind()
        if not RegisterKeyBind or not Key then return end
        for _, spec in ipairs(bindings) do
            local which = spec[3]
            -- F7 is sampled with the pad. Keyboard auto-repeat must
            -- never satisfy both presses of a confirmation.
            pcall(RegisterKeyBind, (spec[1] and Key[spec[1]]) or spec[2], {}, function()
                -- UE4SS's own thread: note the time, act on the game's.
                local at = os.clock()
                ExecuteInGameThread(function()
                    if not (controls and controls.console()) then self.press(which, false, at) end
                end)
            end)
        end
    end
    return self
end

return Playback
