-- One instance per screen, held by that mod's Lua state. Gameplay uses
-- Unreal's local player input. UI-only screens need the foreground sample
-- from MJOLNIRLobby because Slate no longer forwards keys to the pawn.
local Controls = {}
local Input = {}
Input.__index = Input
local masks = {
    up = 1, down = 2, left = 4, right = 8, start = 16, view = 32, ls = 64, rs = 128,
    lb = 256, rb = 512, lt = 1024, rt = 2048, a = 4096, b = 8192, x = 16384, y = 32768, share = 65536,
    voice = 131072, -- V, only on the keyboard
}

local function has(n, key)
    local bit = masks[key]
    return n % (2 * bit) >= bit
end

-- Route 0 allows a lone pad in a higher slot. In split screen 1 restricts
-- interaction to pad zero and 2 leaves the only controller to the guest.
function Controls.route(split)
    if not split then return 0 end
    local maps = StaticFindObject("/Script/EngineSettings.Default__GameMapsSettings")
    if maps and maps:IsValid() and maps.bUseSplitscreen then
        return maps.bOffsetPlayerGamepadIds and 2 or 1
    end
    return 1
end

local engine
local function viewport()
    if not engine or not engine:IsValid() then engine = FindFirstOf("GameEngine") end
    return engine.GameViewport
end

-- True while Unreal's console takes the keyboard. MJOLNIRConsoleEnabler
-- makes the console and declares MJConsoleState on its class, the engine's
-- own state name as a number. Anything but the two open states is closed,
-- so a build that moves the field only loses this check.
-- Ask it where a key press arrives, never where a command runs: the console
-- is still open while it runs what was typed.
local openStates
function Controls.console()
    local ok, state = pcall(function() return viewport().ViewportConsole.MJConsoleState end)
    if not ok or type(state) ~= "number" or state == 0 then return false end
    if not openStates then
        openStates = {}
        for _, name in ipairs({ "Typing", "Open" }) do openStates[FName(name):GetComparisonIndex()] = true end
    end
    return openStates[state] == true
end

function Controls.new(read)
    return setmetatable({ read = read, pad = 0, keys = 0, oldPad = 0, oldKeys = 0 }, Input)
end

function Controls.menu(mods)
    if not (package and package.loadlib) then return end
    local read = package.loadlib(mods .. "/MJOLNIRLobby/native/mjolnir_lobby.dll", "mjolnir_ui_input")
    if read then return Controls.new(read) end
end

-- A raw-input overlay needs a focusable Slate widget with no actions.
-- Otherwise A or Enter can press a button under a keyboard or slider,
-- and a direction can navigate the footer while changing the selection.
function Controls.focusAnchor(screen)
    local button = StaticConstructObject(StaticFindObject("/Script/UMG.Button"), screen.WidgetTree)
    local slot = screen.Root:AddChildToCanvas(button)
    slot:SetSize({ X = 1, Y = 1 })
    button:SetRenderOpacity(0)
    for dir = 0, 5 do button:SetNavigationRuleBase(dir, 3) end -- EUINavigationRule::Stop
    return button
end

function Input:reset()
    self.pad, self.keys, self.oldPad, self.oldKeys = 0, 0, 0, 0
    self.slot, self.direction, self.nextRepeat, self.move = nil, nil, nil, nil
    self.accept = nil
end

-- No edge on the first sample, reconnect, or return from another app.
-- Reset the repeat clock too, including a stick held on entry.
function Input:step(now, pad, keys, slot)
    if not pad then self:reset() return false end
    local changed = self.slot ~= slot
    self.oldPad = changed and pad or self.pad
    self.oldKeys = changed and keys or self.keys
    self.pad, self.keys, self.slot, self.changed = pad, keys, slot, changed
    if slot == -1 or (keys ~= 0 and keys ~= self.oldKeys) then
        self.gamepad = false
    elseif pad ~= 0 and pad ~= self.oldPad then
        self.gamepad = true
    end
    local dir = self:down("up") and "up" or self:down("down") and "down"
        or self:down("left") and "left" or self:down("right") and "right" or nil
    self.move = nil
    if changed or dir ~= self.direction then
        self.direction, self.nextRepeat = dir, nil
        if dir and not changed then
            self.move, self.nextRepeat = dir, now + 0.36
        end
    elseif self.nextRepeat and now >= self.nextRepeat then
        self.move, self.nextRepeat = dir, now + 0.105
    end
    return true
end

-- The sampler reads keys below Unreal, so it also sees what is typed in the
-- console. Enter there must not press the button behind it.
function Input:poll(now, route, digitalOnly)
    if Controls.console() then return self:step(now, nil) end
    return self:step(now, self.read(route or 0, digitalOnly == true))
end

-- Gameplay input always follows the local controller through UE's own
-- routing. Cache the key structs, not the controller across world travel.
local names = {
    up = "DPad_Up", down = "DPad_Down", left = "DPad_Left", right = "DPad_Right",
    a = "FaceButton_Bottom", b = "FaceButton_Right", x = "FaceButton_Left", y = "FaceButton_Top",
    lb = "LeftShoulder", rb = "RightShoulder", lt = "LeftTrigger", rt = "RightTrigger",
    ls = "LeftThumbstick", rs = "RightThumbstick", view = "Special_Left", start = "Special_Right",
}
local keys = {}
local function gamepadKey(name)
    if not keys[name] then keys[name] = { KeyName = FName("Gamepad_" .. (names[name] or name)) } end
    return keys[name]
end

function Controls.down(pc, name, reader)
    return (reader or pc.IsInputKeyDown)(pc, gamepadKey(name))
end

function Controls.axis(pc, name)
    return pc:GetInputAnalogKeyState(gamepadKey(name)) or 0
end

function Input:sample(now, pc, buttons, keyboard)
    if not pc then self:reset() return false end
    local mask = 0
    for _, name in ipairs(buttons) do
        if Controls.down(pc, name) then mask = mask + masks[name] end
    end
    return self:step(now, mask, keyboard or 0, pc:GetAddress())
end

-- Free camera and replay mode still receive UE input. A pad can be
-- available to Unreal without being exposed as a Windows XInput slot.
-- A missing foreground sample is different from a missing controller.
local shareKey
function Input:gameplay(now, pc, buttons, route, share)
    if Controls.console() then return self:step(now, nil) end
    local keyboard = 0
    if self.read then
        local pad, keysDown, slot = self.read(route or 0, true)
        if not pad or slot ~= -1 or route == 2 then return self:step(now, pad, keysDown, slot) end
        keyboard = keysDown
    elseif share and pc then
        shareKey = shareKey or { KeyName = FName("F7") }
        if pc:IsInputKeyDown(shareKey) then keyboard = masks.share end
    end
    if route == 2 then return self:step(now, 0, keyboard, -1) end
    return self:sample(now, pc, buttons, keyboard)
end

local function primary()
    local players = viewport().GameInstance.LocalPlayers
    local pc = players[1].PlayerController
    if pc and pc:IsValid() then return pc, #players > 1 end
end

function Controls.player()
    local ok, pc, split = pcall(primary)
    if ok then return pc, split end
end

function Input:down(key)
    return has(self.pad, key) or has(self.keys, key)
end

function Input:pressed(key)
    return self:down(key) and not (has(self.oldPad, key) or has(self.oldKeys, key))
end

function Input:padPressed(key)
    return has(self.pad, key) and not has(self.oldPad, key)
end

function Input:voicePressed()
    return self:pressed("voice") or self:padPressed("y")
end

function Input:padDown(key)
    return has(self.pad, key)
end

-- CU5 moves focus on UMG buttons but can consume Accept. Complete a
-- missing click only on release over the very same enabled button.
-- A real button press or an observed MJ_Event cancels the fallback.
function Input:click(target, native)
    if self.changed or native or not target or self:down("b") then
        self.accept = nil
    elseif self:pressed("a") then
        self.accept = target
    elseif self.accept ~= target then
        self.accept = nil
    elseif not self:down("a") then
        self.accept = nil
        return true
    end
    return false
end

-- Last active device, including mouse movement. Cache the subsystem per
-- local controller, not across worlds. Older builds still get button hints.
local function device(input, pc)
    local id = pc:GetAddress()
    if id ~= input.controller then
        input.controller, input.common = id, nil
        local lib = StaticFindObject("/Script/Engine.Default__SubsystemBlueprintLibrary")
        input.common = lib:GetLocalPlayerSubSystemFromPlayerController(pc,
            StaticFindObject("/Script/CommonInput.CommonInputSubsystem"))
    end
    if input.common and input.common:IsValid() then return input.common:GetCurrentInputType() == 1 end
end

function Input:isPad(pc)
    if pc then
        local ok, pad = pcall(device, self, pc)
        if ok and pad ~= nil then self.gamepad = pad end
    end
    return self.gamepad == true
end

-- UserWidget focus belongs to one modal at a time. Synchronous keyboard
-- callbacks fire even while typing and Forge reads XInput independently.
-- Share only the owner name. Never pass a UObject across mod states.
local OWNER = "MJOLNIR.controls.owner"
-- Only expose installed tools. The menu owns a fixed list of local
-- commands. Other Lua states can advertise capabilities, never code.
function Controls.feature(name, enabled)
    local mod = rawget(_G, "ModRef")
    if not mod then return false end
    local id = "MJOLNIR.controls." .. name
    if enabled ~= nil then
        return pcall(mod.SetSharedVariable, mod, id, enabled and "1" or "")
    end
    local ok, value = pcall(mod.GetSharedVariable, mod, id)
    return ok and value == "1"
end

function Controls.owner()
    local mod = rawget(_G, "ModRef")
    if not mod then return end
    local ok, value = pcall(mod.GetSharedVariable, mod, OWNER)
    if ok and type(value) == "string" and value ~= "" then return value end
end

function Controls.capture(name, on)
    local mod = rawget(_G, "ModRef")
    if not mod then return true end
    local owner = Controls.owner()
    if owner and owner ~= name then return false end
    if not on and not owner then return true end
    return pcall(mod.SetSharedVariable, mod, OWNER, on and name or "")
end

-- The engine can pause simulation without pausing a multiplayer match.
-- Listen for the actual menu gate instead of inferring it from time.
function Controls.onPause(callback)
    return pcall(RegisterHook, "/Script/BlamEngine.BlamInputProcessorLocalPlayerSubsystem:SetUIActive",
        function(_, active)
            local ok, value = pcall(function() return active:get() end)
            if ok then callback(value == true) end
        end)
end

return Controls
