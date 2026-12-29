-- One camera sample for all the objectives drawn by a local controller.
-- The HUD DLL can read UE's transform getters directly. Older DLLs and
-- actors without a usable weak reference use the bound Lua getters.
local View = {}

function View.new(path, load)
    local bind = load and load(path, "mjolnir_hud_bind")
    local read = bind and load(path, "mjolnir_hud_read")
    local first, second, current = {}, {}
    local self = {}

    -- ReceiveTick can run for several controllers at the same clock time.
    -- Only sample a camera when a marker actually needs one.
    function self.begin(guest)
        current = guest and second or first
        current.ready = false
    end

    function self.camera(pc)
        local v = current
        if v.ready then return v end
        local c = pc.PlayerCameraManager
        if not (c and c:IsValid()) then return end
        local id = c:GetAddress()
        if v.id ~= id then
            v.id, v.reader = id, read and bind(id)
            v.location, v.rotation, v.angle = nil, nil, nil
        end
        if v.reader then
            v.x, v.y, v.z, v.pitch, v.yaw, v.fov = read(v.reader)
            if v.x then v.ready = true return v end
            v.id, v.reader = nil, nil
        end
        if not v.location then
            v.location, v.rotation, v.angle = c.GetCameraLocation, c.GetCameraRotation, c.GetFOVAngle
        end
        local at, facing = v.location(c), v.rotation(c)
        v.x, v.y, v.z = at.X, at.Y, at.Z
        v.pitch, v.yaw, v.fov = facing.Pitch, facing.Yaw, v.angle(c)
        v.ready = true
        return v
    end

    -- A pooled flag can have an unresolvable weak pointer itself. Its
    -- root component can identify the current owner without keeping a
    -- borrowed actor pointer alive past this call.
    function self.track(field, actor)
        if not actor or type(actor) == "function" or not actor:IsValid() then
            field.targetId, field.reader, field.location = nil, nil, nil
            return
        end
        local id = actor:GetAddress()
        if id == field.targetId then return end
        field.targetId, field.reader, field.location = id, nil, actor.K2_GetActorLocation
        if read then
            local root = actor.RootComponent
            if root and root:IsValid() then field.reader = bind(root:GetAddress(), id) end
        end
    end

    function self.position(field, actor)
        if type(actor) == "function" then return actor() end
        if field.reader then
            local x, y, z = read(field.reader)
            if x then
                local at = field.at or {}
                at.X, at.Y, at.Z = x, y, z
                field.at = at
                return at
            end
            -- A replaced root or a recycled slot retires this target.
            -- Let the next objective poll verify it before reading again.
            field.targetId, field.reader, field.location = nil, nil, nil
            return
        end
        if actor:IsValid() and field.location then return field.location(actor) end
    end
    return self
end

return View
