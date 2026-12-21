-- Local opt-in demo. No dependency on the developer bridge or its input driver.
local path = debug.getinfo(1, "S").source:match("^@(.+[\\/])")
local mods = path .. "../../"
local signal = dofile(path .. "signal.lua")
local hasControls, controls = pcall(dofile, mods .. "MJOLNIRCore/Scripts/Controls.lua")
if hasControls then
    signal.controls = controls
    controls.feature("signal", true)
end
local help = "mjolnir_signal play [standard|amber] [a|b] | status | skip | stop"

local function command(verb, output, appearance, take)
    local ok, reply = pcall(function()
        if verb == "play" then
            if hasControls and (controls.owner() or controls.feature("editing")) then
                return "close the active tool or leave Forge first"
            end
            return signal.play(mods, appearance, take)
        end
        if verb == "status" then return signal.status() end
        if verb == "skip" then return signal.skip() end
        if verb == "stop" then return signal.stop() end
        return help
    end)
    local line = (ok and "" or "error | ") .. tostring(reply)
    print("[MJOLNIR Signal] " .. line .. "\n")
    if output then pcall(function() output:Log("Signal | " .. line) end) end
end

RegisterConsoleCommandHandler("mjolnir_signal", function(_, args, output)
    command((args[1] or ""):lower(), output, args[2], args[3])
    return true
end)

if RegisterKeyBind and Key and ModifierKey then
    local ctrl = { ModifierKey.CONTROL }
    if not IsKeyBindRegistered or not IsKeyBindRegistered(Key.F10, ctrl) then
        RegisterKeyBind(Key.F10, ctrl, function() command("play") end)
    end
    local shift = { ModifierKey.SHIFT }
    if not IsKeyBindRegistered or not IsKeyBindRegistered(Key.F10, shift) then
        RegisterKeyBind(Key.F10, shift, function() command("play", nil, "amber", "b") end)
    end
end
print("[MJOLNIR Signal] Ready | " .. help .. "\n")
