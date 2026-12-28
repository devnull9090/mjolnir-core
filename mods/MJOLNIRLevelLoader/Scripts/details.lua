--- Halo 2's detail sounds: the one-shots a looping sound plays at random
--- times (Zanzibar's shore waves, gulls, birds, horn and distant battle).
---
--- A level's `environment.sounds.details` (tools/level/gen_ce_level.py
--- ambient_sounds) lists each: its variants (`waves`), gain, the bounds of
--- the wait between plays (`period`, seconds), and either `pos` with
--- `inner`/`falloff` (cm) at its sound scenery, or a `listener` in its
--- background `set`. Older background entries have no offset or variation.
---
--- Why a loop: each play is a random variant after a random wait, which no
--- cooked asset of ours can say (a SoundCue's Random and Delay nodes would,
--- but this project cannot build SoundCue graphs from its editor scripts),
--- and Halo 2 places them by the tags, so they are known only at load. The
--- loop sleeps until the next play is due (seconds apart). On zoned
--- backgrounds it also checks the cached set when the mix can change.
local Details = {}

Details.MIN_WAIT_MS = 250
Details.IDLE_MS = 2000

local function sample(bounds)
    return bounds[1] + math.random() * (bounds[2] - bounds[1])
end

--- The game picks a world direction at play time. Leave the sound
--- there so that looking or walking away changes what the player hears.
local function offset(listener, cam)
    local r = sample(listener.distance)
    local near, far = listener.inner, listener.outer
    local gain = near / math.max(near, r)
    if near > far then
        -- A reversed ramp cannot be represented by a sphere's falloff.
        if r <= far then return nil, 0 end
        gain = gain * math.min(1, (r - far) / (near - far))
    elseif r >= far then
        return nil, 0
    end
    local yaw, elevation = sample(listener.yaw), sample(listener.elevation)
    local horizontal = r * math.cos(elevation)
    return { X = cam.X + horizontal * math.cos(yaw), Y = cam.Y + horizontal * math.sin(yaw),
             Z = cam.Z + r * math.sin(elevation) }, gain
end

--- deps: Log, Current, findObject, resolveMesh, getWorld, gameVolume,
--- getCamera.
function Details.new(d)
    local self = { list = nil, world = nil }

    local function build()
        local env = d.Current.level and d.Current.level.environment
        local list = type(env) == "table" and type(env.sounds) == "table" and env.sounds.details
        if type(list) ~= "table" then return {} end
        local origin = (d.Current.level.canvas or {}).origin or { 0, 0, 0 }
        local out, waves = {}, 0
        for _, s in ipairs(list) do
            -- Paths, each found when it plays: finding Zanzibar's 68 at once
            -- held the game thread 1.6 s.
            local variants = {}
            for _, w in ipairs(type(s.waves) == "table" and s.waves or {}) do
                if type(w) == "string" then variants[#variants + 1] = w end
            end
            if #variants > 0 then
                waves = waves + #variants
                local e = { waves = variants, gain = tonumber(s.gain) or 1.0, set = s.set, key = s.source or variants[1],
                    lo = (s.period and tonumber(s.period[1])) or 10.0, hi = (s.period and tonumber(s.period[2])) or 30.0 }
                if type(s.pos) == "table" then
                    e.at = { X = origin[1] + s.pos[1], Y = origin[2] + s.pos[2], Z = origin[3] + s.pos[3] }
                    e.machine = s.machine
                    e.cone = s.cone
                    e.inner, e.falloff = s.inner or 150.0, s.falloff or 600.0
                    e.reach = e.inner + e.falloff
                elseif type(s.listener) == "table" then
                    e.listener = s.listener
                    if e.set ~= nil then self.zoned = true end
                    if s.listener.distance then
                        e.inner, e.falloff = s.listener.inner, s.listener.outer - s.listener.inner
                    end
                end
                out[#out + 1] = e
            end
        end
        if #out > 0 then d.Log(string.format("detail sounds: %d, %d variant(s)", #out, waves)) end
        return out
    end

    --- Nothing made or found here is kept from Lua across plays: an object
    --- only Lua holds is freed by the next garbage collection and its handle
    --- then points at freed memory (a kept attenuation crashed the game on
    --- the first play, 2026-11-18). Waves go through resolveMesh each time,
    --- which checks its cached handle; the attenuation is made per play and
    --- held by the sound it plays, like the gears'.
    local function play(e, world, at, cam)
        if #e.waves == 0 then return end
        local volume = e.gain * (d.gameVolume and d.gameVolume("ambient") or 1.0)
            * (d.Current.mix and d.Current.mix.factor(e.key) or 1.0)
        if volume <= 0 then return end
        local listener, pitch, launchGain = e.listener, 1.0, 1.0
        if listener then
            if listener.distance then
                at, launchGain = offset(listener, cam)
                if not at then return end
            end
            if listener.pitch_cents then pitch = 2 ^ (sample(listener.pitch_cents) / 1200) end
            if listener.gain_range_db then volume = volume * 10 ^ (math.random() * listener.gain_range_db / 20) end
        end
        self.statics = self.statics or d.findObject("/Script/Engine.Default__GameplayStatics")
        self.attClass = self.attClass or d.findObject("/Script/Engine.SoundAttenuation")
        local k = math.random(#e.waves)
        local wave = d.resolveMesh(e.waves[k])
        if not wave then
            table.remove(e.waves, k)
            return
        end
        pcall(function()
            if at then
                self.plays = (self.plays or 0) + 1
                local att = StaticConstructObject(self.attClass, world, FName("MJOLNIR_DetailAtt_" .. self.plays))
                local a = att.Attenuation
                a.bAttenuate = not listener or e.falloff > 0
                a.bSpatialize = not (listener and listener.stereo)
                a.DistanceAlgorithm = 0
                a.AttenuationShape = 0
                a.AttenuationShapeExtents = { X = e.inner, Y = 0, Z = 0 }
                a.FalloffDistance = listener and math.max(0, e.falloff) or e.falloff
                -- The custom curve already includes the inverse term. Keep
                -- the launch gain only for a reversed ramp or a fallback.
                local native, rotation
                if d.Current.soundDistance then
                    native, rotation = d.Current.soundDistance(world, a, e.inner, e.falloff, nil, e.cone)
                end
                if not native then volume = volume * launchGain end
                local comp = self.statics:SpawnSoundAtLocation(world, wave, at, rotation or { Pitch = 0, Yaw = 0, Roll = 0 },
                    volume, pitch, 0.0, att, nil, true)
                if e.machine and comp then d.Current.doors.attachSound(e.machine, comp) end
            else
                self.statics:SpawnSound2D(world, wave, volume, pitch, 0.0, nil, false, true)
            end
        end)
    end

    local function inRange(cam, at, reach)
        return cam and ((cam.X - at.X) ^ 2 + (cam.Y - at.Y) ^ 2 + (cam.Z - at.Z) ^ 2) < reach * reach
    end

    -- The inexpensive range check saves a costly wave lookup, but in
    -- split screen another local listener may be close to this marker.
    -- Look only when a placed cue is due and the first camera misses it.
    local function otherCameras(world)
        local cameras = {}
        pcall(function()
            self.statics = self.statics or d.findObject("/Script/Engine.Default__GameplayStatics")
            for i = 1, self.statics:GetNumLocalPlayerControllers(world) - 1 do
                local cm = self.statics:GetPlayerCameraManager(world, i)
                if cm and cm:IsValid() then cameras[#cameras + 1] = cm:GetCameraLocation() end
            end
        end)
        return cameras
    end

    local function wait(now)
        -- A new set may need an immediate first play. Check only the
        -- cached set at the same pace as the background mix until then.
        local ms = math.max(Details.MIN_WAIT_MS, math.ceil((self.nextDue - now) * 1000))
        return self.zoned and math.min(500, ms) or ms
    end

    --- Play what is due and schedule its next. Returns the wait in ms.
    function self.tick(now)
        if not self.list or self.world ~= d.Current.worldName or self.level ~= d.Current.level then
            self.world, self.level, self.zoned, self.nextDue = d.Current.worldName, d.Current.level, false, now
            self.list = build()
        end
        if #self.list == 0 then return Details.IDLE_MS end
        if self.active == d.Current.soundSet and now < self.nextDue then return wait(now) end
        -- Travel can precede the loader's next world check. Leave due
        -- sounds untouched until the viewport matches this level again.
        local world = d.getWorld()
        if not world then return Details.IDLE_MS end
        self.active = d.Current.soundSet
        local cam = d.getCamera()
        local nextDue, others = math.huge, nil
        for _, e in ipairs(self.list) do
            if e.listener and e.set ~= nil and e.set ~= self.active then
                e.due = nil
            elseif e.listener and not cam then
                nextDue = math.min(nextDue, now + 0.5)
            elseif not e.due then
                e.due = e.listener and e.listener.immediate and now or now + e.lo + math.random() * (e.hi - e.lo)
            end
            if e.due and now >= e.due and (not e.listener or cam) then
                e.due = now + e.lo + math.random() * (e.hi - e.lo)
                local at = e.at
                if e.machine then
                    at = d.Current.doors and d.Current.doors.soundPosition(e.machine)
                    if not at then e.due = now + 1 end
                end
                local heard
                if e.at then
                    heard = at and inRange(cam, at, e.reach)
                    if not heard and at and self.level.game == "halo2" then
                        others = others or otherCameras(world)
                        for _, other in ipairs(others) do
                            if inRange(other, at, e.reach) then heard = true break end
                        end
                    end
                else
                    heard = e.set == nil or e.set == d.Current.soundSet
                end
                if heard then play(e, world, at, cam) end
            end
            if e.due and e.due < nextDue then nextDue = e.due end
        end
        self.nextDue = nextDue
        return wait(now)
    end

    return self
end

return Details
