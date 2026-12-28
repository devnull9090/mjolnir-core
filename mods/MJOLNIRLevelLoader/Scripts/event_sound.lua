--- Prop deaths, door motion and switch presses. New Halo 2 groups carry
--- one playback record for the whole group or one per path. Keep the old
--- mix and ranges for packs with just paths and gain.
local serial = 0
local function attenuation(d, world, category, settings)
    if not settings and category == "ambient" then return nil end
    local class = d.findObject("/Script/Engine.SoundAttenuation")
    if not class then return nil end
    serial = serial + 1
    local att = StaticConstructObject(class, world, FName("MJOLNIR_" .. category .. "_shot_" .. serial))
    local a = att.Attenuation
    a.bAttenuate = true
    a.bSpatialize = true
    a.DistanceAlgorithm = 0
    a.AttenuationShape = 0
    a.AttenuationShapeExtents = { X = settings and settings.inner or 600.0, Y = 0, Z = 0 }
    a.FalloffDistance = settings and settings.falloff or 6000.0
    if settings and d.Current.soundDistance then
        d.Current.soundDistance(world, a, settings.inner, settings.falloff)
    end
    return att
end

local function play(d, category, group, at, machine)
    local paths = group.paths
    local index = math.random(#paths)
    local playback = group.playback
    local settings = playback and (playback[index] or playback[1])
    local volume = d.gameVolume and d.gameVolume(category) or 1.0
    if category == "ambient" and d.Current.mix then
        volume = volume * d.Current.mix.factor(group.source or paths[1])
    end
    if settings then
        volume = volume * settings.gain
    else
        volume = math.min(1.0, volume * (tonumber(group.gain) or 1.0) * 3.0)
    end
    if volume <= 0 then return false end
    local world = d.getWorld()
    if not world then return false end
    local statics = d.findObject("/Script/Engine.Default__GameplayStatics")
    local wave = d.resolveMesh(paths[index])
    if not (statics and wave) then return false end
    local att = attenuation(d, world, category, settings)
    if settings and not att then return false end
    local comp = statics:SpawnSoundAtLocation(world, wave, at, { Pitch = 0, Yaw = 0, Roll = 0 },
        volume, settings and settings.pitch or 1.0, 0.0, att, nil, true)
    if machine and d.Current.doors then d.Current.doors.attachSound(machine, comp) end
    return true
end

return function(d, category, group, at, machine)
    if type(group) ~= "table" or type(group.paths) ~= "table" or #group.paths == 0 or not at then
        return false
    end
    local ok, result = pcall(play, d, category, group, at, machine)
    if not ok then d.Log("one-shot sound: " .. tostring(result)) end
    return ok and result
end
