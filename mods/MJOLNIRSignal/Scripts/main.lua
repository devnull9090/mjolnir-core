-- Local opt-in demo. No dependency on the developer bridge or its input driver.
local path = debug.getinfo(1, "S").source:match("^@(.+[\\/])")
local mods = path .. "../../"
local signal = dofile(path .. "signal.lua")
signal.standin = dofile(path .. "standin.lua")
local hasControls, controls = pcall(dofile, mods .. "MJOLNIRCore/Scripts/Controls.lua")
if hasControls then
    signal.controls = controls
    controls.feature("signal", true)
end
local help = 'mjolnir_signal play [standard|amber] [a|b] [look="Saved Look"] | looks | status | skip | stop'

-- UE4SS splits its own list of words at every space, inside quotes too, so
-- the words come from the whole line. Quotes may open anywhere in a word.
local function words(line)
    local out, word, quoted = {}, nil, false
    for c in line:gmatch(".") do
        if c == '"' then
            quoted, word = not quoted, word or ""
        elseif c:find("%s") and not quoted then
            out[#out + 1], word = word, nil
        else
            word = (word or "") .. c
        end
    end
    out[#out + 1] = word
    return not quoted and out or nil
end

-- What follows "play": the look by its name wherever it stands, the rest in order.
local function options(list)
    local rest, look = {}, nil
    for i = 2, #list do
        local value = list[i]:match("^[Ll][Oo][Oo][Kk]=(.*)$")
        if not value then
            rest[#rest + 1] = list[i]
        elseif look or not value:find("%S") then
            return nil, 'name one look: look="Night Watch"'
        else
            look = value
        end
    end
    local finish = (rest[1] or "standard"):lower()
    if look and (#rest > 2 or finish ~= "standard" and finish ~= "amber") then
        return nil, 'choose standard or amber, then a or b. A name with spaces needs quotes: look="Night Watch"'
    end
    return rest, look
end

local function command(verb, output, appearance, take, look)
    local ok, reply = pcall(function()
        if verb == "play" then
            if hasControls and (controls.owner() or controls.feature("editing")) then
                return "close the active tool or leave Forge first"
            end
            return signal.play(mods, appearance, take, look)
        end
        if verb == "looks" then return signal.looks() end
        if verb == "status" then return signal.status() end
        if verb == "skip" then return signal.skip() end
        if verb == "stop" then return signal.stop() end
        return help
    end)
    for _, text in ipairs(type(reply) == "table" and reply or { reply }) do
        local line = (ok and "" or "error | ") .. tostring(text)
        print("[MJOLNIR Signal] " .. line .. "\n")
        if output then pcall(function() output:Log("Signal | " .. line) end) end
    end
end

RegisterConsoleCommandHandler("mjolnir_signal", function(full, args, output)
    local list = words(type(full) == "string" and full or table.concat(args or {}, " "))
    if list and list[1] and list[1]:lower() == "mjolnir_signal" then table.remove(list, 1) end
    local rest, look
    if list then rest, look = options(list) else look = "close the quote after the look's name" end
    if rest then
        command((list[1] or ""):lower(), output, rest[1], rest[2], look)
    else
        print("[MJOLNIR Signal] not started | " .. look .. "\n")
        if output then pcall(function() output:Log("Signal | not started | " .. look) end) end
    end
    return true
end)

-- UE4SS calls a key bind on its own thread. A take spawns actors, and one
-- spawned there is never collected and keeps its level loaded.
local function press(...)
    if not (hasControls and controls.console()) then command("play", nil, ...) end
end
if RegisterKeyBind and Key and ModifierKey then
    local ctrl = { ModifierKey.CONTROL }
    if not IsKeyBindRegistered or not IsKeyBindRegistered(Key.F10, ctrl) then
        RegisterKeyBind(Key.F10, ctrl, function() ExecuteInGameThread(function() press() end) end)
    end
    local shift = { ModifierKey.SHIFT }
    if not IsKeyBindRegistered or not IsKeyBindRegistered(Key.F10, shift) then
        RegisterKeyBind(Key.F10, shift, function()
            ExecuteInGameThread(function() press("amber", "b") end)
        end)
    end
end
if signal.interrupted() then ExecuteInGameThread(signal.recover) end
print("[MJOLNIR Signal] Ready | " .. help .. "\n")
