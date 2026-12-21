-- Controller side of the existing camera tick. Sticks are radial: the
-- center stays still, diagonals keep their direction and speed. Buttons
-- use edges so a long press never saves twice or repeats an undo.
local Fly = {}
local BUTTONS = { "view", "a", "b", "x", "y", "ls", "rs", "lb", "rb", "left", "right", "up", "down" }

function Fly.stick(x, y, dead)
    local len = math.sqrt(x * x + y * y)
    if len <= dead then return 0, 0 end
    local scale = math.min(1, (len - dead) / (1 - dead)) / len
    return x * scale, y * scale
end

local function trigger(value)
    return math.max(0, math.min(1, (value - .1) / .9))
end

local function look(value)
    return value * math.abs(value)
end

function Fly.new(c, mods, max)
    local input = c.menu(mods) or c.new()
    local self = { slot = 1, pad = false }
    local nextDevice, chord, arm, controller, waitRelease = 0
    local motion = {}

    function self.reset()
        input:reset()
        arm, chord, nextDevice, waitRelease = nil, nil, 0, false
    end

    -- Also works when the Lobby and its pause menu aren't installed.
    -- Require View to start a deliberate hold, never attach mid-press.
    function self.start(pc, now, blocked)
        if not pc or blocked then chord = nil return end
        local id = pc:GetAddress()
        if id ~= controller then controller, chord = id, nil end
        if not c.down(pc, "view") then chord = false return end
        if not c.down(pc, "rs") then chord = false return end
        if chord == false then chord = now end
        if chord and now - chord >= .5 then
            chord = nil
            self.pad = true
            return true
        end
    end

    function self.confirm(now, map, previous)
        if previous and (not arm or arm.slot ~= self.slot or arm.map ~= map
            or arm.previous ~= previous or now > arm.untilTime) then
            arm = { slot = self.slot, map = map, previous = previous, untilTime = now + 3 }
            return false
        end
        arm = nil
        return true
    end

    function self.frame(pc, now, panel)
        if not input:gameplay(now, pc, BUTTONS, 0) then self.reset() return end
        if input.changed then arm, waitRelease = nil, input.pad ~= 0 end
        if waitRelease then
            if input.pad ~= 0 then return end
            waitRelease = false
        end
        if now >= nextDevice then
            nextDevice = now + .2
            self.pad = input:isPad(pc)
        end
        local x, y = Fly.stick(c.axis(pc, "LeftX"), c.axis(pc, "LeftY"), .21)
        local rx, ry = Fly.stick(c.axis(pc, "RightX"), c.axis(pc, "RightY"), .24)
        local up = trigger(c.axis(pc, "RightTriggerAxis")) - trigger(c.axis(pc, "LeftTriggerAxis"))
        local active = x ~= 0 or y ~= 0 or rx ~= 0 or ry ~= 0 or up ~= 0
        if active or input.pad ~= 0 then self.pad = true end
        motion.fwd, motion.right, motion.up = y, x, up
        motion.yaw, motion.pitch = 180 * look(rx), 120 * look(ry)
        motion.fast, motion.slow = not panel and input:padDown("rb"), not panel and input:padDown("lb")
        motion.zoom = not panel and ((input:padDown("x") and 1 or 0) - (input:padDown("a") and 1 or 0)) or 0

        local action
        if input:padPressed("b") then action = panel and "close" or "exit"
        elseif input:padPressed("view") then action = panel and "close" or "open"
        elseif panel then
            local dir = input.move
            if dir and input:padDown(dir) then
                local step = dir == "up" and -1 or dir == "down" and 1 or dir == "left" and -10 or 10
                self.slot = (self.slot + step - 1) % max + 1
                action = "move"
            elseif input:padPressed("x") then action = "save"
            elseif input:padPressed("a") then action = "go"
            elseif input:padPressed("y") then action = "fly"
            elseif input:padPressed("lb") then action = "undo"
            elseif input:padPressed("rb") then action = "redo" end
        elseif input:padPressed("y") then action = "hud"
        elseif input:padPressed("ls") then action = "snap"
        elseif input:padPressed("rs") then action = "reset"
        elseif input:padPressed("left") then action = "prev"
        elseif input:padPressed("right") then action = "next"
        elseif input.move and input:padDown(input.move) then
            if input.move == "up" then action = "faster"
            elseif input.move == "down" then action = "slower" end
        end
        if action and action ~= "save" then arm = nil end
        if action == "open" or action == "close" then waitRelease = true end
        return motion, action
    end
    return self
end

return Fly
