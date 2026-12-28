--- Halo 2's radial fade. Unreal gives a custom curve the fraction x of
--- the way from the inner radius to the silent edge. At that distance the
--- linear ramp is 1 - x and inner / distance is 1 / (1 + ratio * x).
--- Bind the product once. Unreal evaluates it for the closest listener.
local Distance = {}

local function keys(ratio)
    -- Equal steps in log distance put more keys near the steep end.
    -- Cubic interpolation with the analytic slopes stays within 0.001 dB
    -- down to -80 dB on the multiplayer maps. Keep the two ends exact.
    local span = math.log(1 + ratio)
    local count = math.max(6, math.min(96, math.ceil(12 * span)))
    local out = {}
    for i = 0, count do
        local x = i == count and 1 or (math.exp(span * i / count) - 1) / ratio
        local d = 1 + ratio * x
        local slope = -(1 + ratio) / (d * d)
        out[i + 1] = {
            Time = x, Value = (1 - x) / d, InterpMode = 2, TangentMode = 1, TangentWeightMode = 0,
            ArriveTangent = slope, LeaveTangent = slope, ArriveTangentWeight = 0, LeaveTangentWeight = 0,
        }
    end
    return out
end

function Distance.new(findObject, log)
    local class, disabled
    local shapes = {}

    local function bind(world, a, ratio, batch)
        if not class then
            local path = "/Script/Engine.CurveFloat"
            class = assert(findObject(path), "missing CurveFloat")
            assert(class:GetFullName():sub(-#path) == path, "unexpected curve class")
        end
        -- The batch lives just for spawnSounds. Across calls only the
        -- native class and Lua key tables are safe to hold. Every later
        -- one-shot gets a fresh curve owned by its attenuation settings.
        local curve = batch and batch[ratio]
        if not curve then
            curve = StaticConstructObject(class, world)
            assert(curve and curve:IsValid(), "could not create CurveFloat")
            local shape = shapes[ratio] or keys(ratio)
            shapes[ratio] = shape
            curve.FloatCurve.Keys = shape
            assert(#curve.FloatCurve.Keys == #shape and curve:GetFloatValue(0) == 1
                and math.abs(curve:GetFloatValue(0.5) - 1 / (2 + ratio)) < 0.0001
                and curve:GetFloatValue(1.25) == 0, "curve readback failed")
            if batch then batch[ratio] = curve end
        end
        a.CustomAttenuationCurve.ExternalCurve = curve
        local held = a.CustomAttenuationCurve.ExternalCurve
        assert(held and held:IsValid() and held:GetAddress() == curve:GetAddress(), "curve not bound")
        a.DistanceAlgorithm = 5  -- Custom, only after a successful readback.
        assert(a.DistanceAlgorithm == 5, "custom attenuation unavailable")
    end

    return function(world, a, inner, falloff, batch)
        -- Unreal clamps the length of a ramp to at least a centimetre.
        if disabled or not (type(inner) == "number" and inner > 0
            and type(falloff) == "number" and falloff >= 1) then return false end
        local ratio = falloff / inner
        if not (ratio > 0 and ratio < math.huge) then return false end
        local ok, reason = pcall(bind, world, a, ratio, batch)
        if not ok then
            disabled = true
            log("Halo 2 sound: keeping linear attenuation for this level: " .. tostring(reason))
        end
        return ok
    end
end

return Distance
