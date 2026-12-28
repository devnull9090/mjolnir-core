--- Halo 2's radial fade. Unreal gives a custom curve the fraction x of
--- the way from the inner radius to the silent edge. At that distance the
--- linear ramp is 1 - x and inner / distance is 1 / (1 + ratio * x).
--- Bind the product once. Unreal evaluates it for the closest listener.
local Distance = {}

-- Unreal 5.5 evaluates the same custom curve twice for a cone, once for
-- distance and once for (angle in degrees - Y) / Z, then multiplies. It
-- clamps the output. Y = 181 and Z = 1 put all angles in [-181, -1],
-- clear of the radial [0, 1] ramp, including the point directly behind.
local ANGLE_ORIGIN = 181

local function validCone(c)
    return type(c) == "table" and type(c.pitch) == "number" and math.abs(c.pitch) <= 90
        and type(c.yaw) == "number" and math.abs(c.yaw) <= 180
        and type(c.inner) == "number" and type(c.outer) == "number" and type(c.gain) == "number"
        and c.inner > 0 and c.inner <= c.outer and c.outer <= 180 and c.gain >= 0 and c.gain < 1
end

local function keys(ratio, cone)
    local out = {}
    local function add(x, gain, mode, slope)
        out[#out + 1] = {
            Time = x, Value = gain, InterpMode = mode, TangentMode = 1, TangentWeightMode = 0,
            ArriveTangent = slope, LeaveTangent = slope, ArriveTangentWeight = 0, LeaveTangentWeight = 0,
        }
    end
    if cone then
        if cone.inner == cone.outer then
            add(-ANGLE_ORIGIN, 1, 1, 0) -- constant up to the cutoff
        else
            add(-ANGLE_ORIGIN, 1, 0, 0)
            add(cone.inner - ANGLE_ORIGIN, 1, 0, 0) -- linear in amplitude
        end
        add(cone.outer - ANGLE_ORIGIN, cone.gain, 1, 0)
    end
    -- Equal steps in log distance put more keys near the steep end.
    -- Cubic interpolation with the analytic slopes stays within 0.001 dB
    -- down to -80 dB on the multiplayer maps. Keep the two ends exact.
    local span = math.log(1 + ratio)
    local count = math.max(6, math.min(96, math.ceil(12 * span)))
    for i = 0, count do
        local x = i == count and 1 or (math.exp(span * i / count) - 1) / ratio
        local d = 1 + ratio * x
        local slope = -(1 + ratio) / (d * d)
        add(x, (1 - x) / d, 2, slope)
    end
    return out
end

function Distance.new(findObject, log)
    local class, disabled, noCones
    local shapes = {}

    local function bind(world, a, ratio, batch, cone)
        if not class then
            local path = "/Script/Engine.CurveFloat"
            local found = assert(findObject(path), "missing CurveFloat")
            assert(found:GetFullName():sub(-#path) == path, "unexpected curve class")
            class = found
        end
        -- The batch lives just for spawnSounds. Across calls only the
        -- native class and Lua key tables are safe to hold. Every later
        -- one-shot gets a fresh curve owned by its attenuation settings.
        local id = cone and table.concat({ ratio, cone.inner, cone.outer, cone.gain }, "/") or ratio
        local curve = batch and batch[id]
        if not curve then
            curve = StaticConstructObject(class, world)
            assert(curve and curve:IsValid(), "could not create CurveFloat")
            local shape = shapes[id] or keys(ratio, cone)
            shapes[id] = shape
            curve.FloatCurve.Keys = shape
            assert(#curve.FloatCurve.Keys == #shape and curve:GetFloatValue(0) == 1
                and math.abs(curve:GetFloatValue(0.5) - 1 / (2 + ratio)) < 0.0001
                and curve:GetFloatValue(1.25) == 0, "curve readback failed")
            if cone then
                assert(curve:GetFloatValue(-ANGLE_ORIGIN) == 1
                    and math.abs(curve:GetFloatValue(-1) - cone.gain) < 0.00001, "cone readback failed")
            end
            if batch then batch[id] = curve end
        end
        a.CustomAttenuationCurve.ExternalCurve = curve
        local held = a.CustomAttenuationCurve.ExternalCurve
        assert(held and held:IsValid() and held:GetAddress() == curve:GetAddress(), "curve not bound")
        a.DistanceAlgorithm = 5  -- Custom, only after a successful readback.
        assert(a.DistanceAlgorithm == 5, "custom attenuation unavailable")
        if cone then
            a.AttenuationShapeExtents = { X = a.AttenuationShapeExtents.X, Y = ANGLE_ORIGIN, Z = 1 }
            a.AttenuationShape = 3
            assert(a.AttenuationShape == 3 and a.AttenuationShapeExtents.Y == ANGLE_ORIGIN, "cone unavailable")
            return { Pitch = cone.pitch, Yaw = cone.yaw, Roll = 0 }
        end
    end

    return function(world, a, inner, falloff, batch, cone)
        -- Unreal clamps the length of a ramp to at least a centimetre.
        if disabled or not (type(inner) == "number" and inner > 0
            and type(falloff) == "number" and falloff >= 1) then return false end
        local ratio = falloff / inner
        if not (ratio > 0 and ratio < math.huge) then return false end
        if not noCones and validCone(cone) then
            local ok, rotation = pcall(bind, world, a, ratio, batch, cone)
            if ok then return true, rotation end
            noCones = true
            log("Halo 2 sound: keeping spherical attenuation for this level: " .. tostring(rotation))
            a.AttenuationShape, a.DistanceAlgorithm = 0, 0
            a.AttenuationShapeExtents = { X = inner, Y = 0, Z = 0 }
        end
        local ok, reason = pcall(bind, world, a, ratio, batch)
        if not ok then
            disabled = true
            log("Halo 2 sound: keeping linear attenuation for this level: " .. tostring(reason))
        end
        return ok
    end
end

return Distance
