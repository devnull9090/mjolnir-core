-- Signal | A small, single-player Level Sequence director for MJOLNIR.
-- All object access, including delayed checks, stays on UE's game thread.
local script = debug.getinfo(1, "S").source:match("^@(.+[\\/])")
local cue = dofile(script .. "cue.lua")
local cast = dofile(script .. "cast.lua")
local Signal = {}
local root = "/Game/MJOLNIR/Director/Signal/"
local distance, radius, vertical = 670, 285, 190  -- cm, relative to the player's start
local active, last = nil, "idle"

local function valid(obj)
    return obj and obj:IsValid()
end

local function same(a, b)
    return valid(a) and valid(b) and a:GetAddress() == b:GetAddress()
end

local function name(obj)
    return obj:GetFName():ToString()
end

local function log(message)
    print("[MJOLNIR Signal] " .. message .. "\n")
end

local function requireObject(obj, where)
    assert(valid(obj), where .. " unavailable")
    return obj
end

local function find(path)
    return requireObject(StaticFindObject(path), path)
end

local function controller(engine)
    return engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
end

local function runCommand(s, cmd)
    s.kismet:ExecuteConsoleCommand(s.world, cmd, s.pc)
end

-- Refresh the lobby reply on demand. Only accept a fresh private, one-player host.
local function checkSession(s)
    s.hint = "Host private Slayer alone"
    assert(valid(s.world.AuthorityGameMode) and #s.world.GameState.PlayerArray == 1
        and #s.engine.GameViewport.GameInstance.LocalPlayers == 1,
        "host a private match alone before playing Signal")
    local f = assert(io.open(s.mods .. "MJOLNIRLobby/native/auto_state.txt", "r"), "MJOLNIRLobby is required")
    local state = {}
    for line in f:lines() do
        local key, value = line:match("^(%w+)=(.+)")
        if key then state[key] = value end
    end
    f:close()
    assert(tonumber(state.at or "0") >= s.requested and state.frontend == "0" and state.world == name(s.world)
        and state.public == "0" and state.players == "1", "start a private MJOLNIR match alone")
    s.hint = nil
end

local function now(s)
    return s.kismet:GetGameTimeInSeconds(s.world)
end

local function elapsed(s)
    return now(s) - s.started
end

local function change(s, phase, reason)
    s.phase = phase
    s.entered = elapsed(s)
    last = string.format("%06.2fs %s | %s", s.entered, phase, reason)
    log(last)
end

local function spawn(s, class)
    local cls = type(class) == "string" and find(class) or class
    local a = s.world:SpawnActor(cls, s.location, s.rotation)
    s.actors[#s.actors + 1] = requireObject(a, name(cls))
    return a
end

local function asset(s, leaf, suffix)
    local path = root .. leaf .. "." .. leaf .. (suffix or "")
    local k = s.kismet
    s.hint = "Enable Signal Scenes and restart"
    local loaded = requireObject(k:LoadAsset_Blocking(
        k:Conv_SoftObjPathToSoftObjRef(k:MakeSoftObjectPath(path))), path .. " (Signal Scenes)")
    s.hint = nil
    return loaded
end

local function scene(s, suffix)
    local seq = asset(s, "LS_" .. suffix .. (s.take == "b" and "_B" or ""))
    if suffix ~= "Standby" then
        -- Only our two original SoundWaves use this audio mix. Respect the game sliders.
        local wave = asset(s, "S_" .. suffix)
        s.cues[#s.cues + 1] = { wave = wave, original = wave.Volume }
        wave.Volume = wave.Volume * s.volume
    end
    local actor = spawn(s, "/Script/LevelSequence.LevelSequenceActor")
    actor.bOverrideInstanceData = true
    actor.DefaultInstanceData.TransformOriginActor = s.anchor
    actor:SetSequence(seq)
    local binding = cast.bind(actor, "Relay", s.hero)
    local participant
    if suffix ~= "Standby" then
        participant = cast.bind(actor, "Player", s.avatar.actor)
    end
    local player = requireObject(actor:GetSequencePlayer(), suffix)
    local duration = player:GetDuration()
    local frames = duration.Time.FrameNumber.Value
    local rate = duration.Rate.Numerator / duration.Rate.Denominator
    assert(frames > 0 and rate > 0, "empty sequence " .. suffix)
    -- Hold the last frame for the handoff. Stop releases its camera and spawnables.
    player.PlaybackSettings.bPauseAtEnd = suffix ~= "Standby"
    return { binding = binding, participant = participant, player = player, frames = frames, duration = frames / rate }
end

local function unlock(s)
    if s.locked then
        runCommand(s, "mjolnir_camera off")
        s.locked = false
    end
end

local function finish(s, phase, reason)
    if s ~= active then return last end
    active = nil  -- invalidate queued callbacks, even when the next run starts immediately
    if Signal.controls then
        Signal.controls.feature("cutscene", false)
        Signal.controls.feature("signalLive", false)
    end
    local errors = {}
    local function attempt(fn)
        local ok, why = pcall(fn)
        if not ok then errors[#errors + 1] = tostring(why) end
    end
    local live = false
    attempt(cue.hide)
    if valid(s.engine) and valid(s.world) then
        attempt(function() live = same(controller(s.engine):GetWorld(), s.world) end)
    end
    if live then
        attempt(function()
            if s.playing and valid(s.playing.player) then s.playing.player:Stop() end
        end)
        attempt(function() unlock(s) end)
        for i = #s.actors, 1, -1 do
            attempt(function()
                local actor = s.actors[i]
                if valid(actor) then actor:K2_DestroyActor() end
            end)
        end
        attempt(function()
            if s.started then s.entered = elapsed(s) end
        end)
        if phase == "done" and #errors == 0 then attempt(function() cue.show(s.pc) end) end
        -- Use fixed text here. A raw error can include a developer's local paths.
        if phase == "error" and s.hint and valid(s.pc) then
            attempt(function() cue.show(s.pc, nil, s.hint) end)
        end
    end
    for _, sound in ipairs(s.cues) do
        attempt(function()
            if valid(sound.wave) then sound.wave.Volume = sound.original end
        end)
    end
    -- On travel the retiring world owns the actors and FlyCam clears its old controller.
    if #errors > 0 then
        phase, reason = "error", reason .. " / cleanup: " .. table.concat(errors, " / ")
    end
    last = string.format("%06.2fs %s | %s", s.entered or 0, phase, reason)
    log(last)
    return last
end

local function distanceToRelay(s)
    local p = s.pawn:K2_GetActorLocation()
    local dx, dy = p.X - s.location.X, p.Y - s.location.Y
    return math.sqrt(dx * dx + dy * dy), math.abs(p.Z - s.baseZ)
end

-- The relay is 6.7 m away. Even a modest grade can bury it at the far
-- end or crop the player's head at departure. Use a short vertical trace
-- at its mark, limited to the playable height band. A missed trace leaves
-- the original horizontal staging intact on maps without trace geometry.
local function grade(s)
    local x, y = s.location.X, s.location.Y
    local hit, clear = {}, { R = 0, G = 0, B = 0, A = 0 }
    s.kismet:LineTraceSingle(s.world, { X = x, Y = y, Z = s.baseZ + vertical + 40 },
        { X = x, Y = y, Z = s.baseZ - vertical - 40 }, 0, false, {}, 0, hit, true, clear, clear, 0)
    if hit.bBlockingHit and hit.ImpactNormal.Z > 0.6 then
        local rise = hit.Location.Z - s.baseZ
        if math.abs(rise) <= vertical then return rise end
    end
    return 0
end

local function film(s, phase, shot, reason)
    assert(same(s.pc:GetViewTarget(), s.pawn), "return to first person first")
    if valid(s.pc.MyHUD) then assert(s.pc.MyHUD.bShowHUD, "enable the HUD first") end
    cue.hide()
    s.hint = "Enable FlyCam 1.4 or later"
    if Signal.controls then Signal.controls.feature("cutscene", true) end
    runCommand(s, "mjolnir_camera body show")
    runCommand(s, "mjolnir_camera on")
    s.locked = true
    local camera = s.pc:GetViewTarget()
    assert(valid(camera) and camera:IsA(find("/Script/Engine.CameraActor")),
        "MJOLNIRFlyCam did not acquire the camera")
    local file = assert(io.open(s.mods .. "MJOLNIRFlyCam/native/flycam_status.txt", "r"),
        "FlyCam lock unavailable")
    local status = file:read("*l")
    file:close()
    assert(status and status:match("^ok locked"), "FlyCam did not lock player input")
    s.hint = nil
    if s.playing then s.playing.player:Stop() end
    if phase == "outro" then
        -- Level the orbit and face the final approach. A small difference
        -- in floor height is normal. Reframe at the cut on larger steps.
        local p = s.pawn:K2_GetActorLocation()
        local yaw = math.deg(math.atan(s.location.Y - p.Y, s.location.X - p.X))
        local rotation = { Pitch = 0, Yaw = yaw, Roll = 0 }
        local delta = p.Z - s.baseZ - s.rise
        s.location.Z = s.location.Z + delta - math.max(-25, math.min(25, delta))
        assert(s.anchor:K2_SetActorLocationAndRotation(s.location, rotation, false, {}, true),
            "could not orient the departure")
    end
    s.playing = shot
    change(s, phase, reason)
    shot.player:Play()
    assert(shot.player:IsPlaying(), "sequence did not start")
end

local function advance(s, reason)
    if s.phase == "outro" then
        return finish(s, "done", reason)
    end
    s.playing.player:Stop()
    unlock(s)
    if Signal.controls then Signal.controls.feature("cutscene", false) end
    s.playing = s.idle
    s.idle.player:PlayLooping(-1)
    change(s, "gameplay", reason .. " / walk to the drone")
    local d = distanceToRelay(s)
    s.armed = d > radius
    cue.show(s.pc, d)
end

local function tick(s)
    local pc = controller(s.engine)
    if not same(pc, s.pc) or not same(pc:GetWorld(), s.world) or not same(pc.Pawn, s.pawn)
        or #s.world.GameState.PlayerArray ~= 1 then
        return finish(s, "stopped", "player or world changed")
    end
    if not cast.current(s.avatar) then
        return finish(s, "stopped", "local Spartan changed")
    end
    local age = elapsed(s) - s.entered
    local shot = s.playing
    if not shot.checked and age > 0.12 then
        cast.check(shot.player, shot.binding, s.hero, "Relay")
        if shot.participant then
            cast.check(shot.player, shot.participant, s.avatar.actor, "Player")
            s.appearance = cast.appearance(s.avatar)
            log(s.phase .. " Player | " .. name(s.avatar.actor) .. " / " .. s.appearance)
        end
        shot.checked = true
        log(s.phase .. " role | " .. name(s.hero))
    end
    if s.phase == "gameplay" then
        assert(shot.player:IsPlaying(), "hover stopped unexpectedly")
        if age < 0.25 then return end  -- allow FlyCam's return blend to settle
        assert(same(pc:GetViewTarget(), s.pawn), "first person view changed")
        local d, dz = distanceToRelay(s)
        local decimetres = math.floor(d / 10 + 0.5)
        if decimetres ~= s.lastDistance then
            cue.distance(d)
            s.lastDistance = decimetres
        end
        if d > radius then s.armed = true end
        if s.armed and d <= radius and dz <= vertical and not (Signal.controls and Signal.controls.owner()) then
            film(s, "outro", s.outro, string.format("entered radius at %.1f cm", d))
        end
        return
    end
    local frame = shot.player:GetCurrentTime().Time.FrameNumber.Value
    if not shot.player:IsPlaying() then
        assert(frame >= shot.frames - 1, "sequence interrupted")
        assert(shot.cut, "no active Sequencer camera")
        return advance(s, string.format("reached frame %d", frame))
    end
    local lens = shot.player:GetActiveCameraComponent()
    if valid(lens) and same(lens:GetOwner(), pc:GetViewTarget()) then
        if not shot.cut then log(s.phase .. " camera cut | " .. name(lens:GetOwner())) end
        shot.cut = true
    elseif age > 0.4 then
        error("lost sequence camera")
    end
    assert(age <= shot.duration + 2, "sequence stalled")
end

-- Follow the same local Blueprint frame event as the HUD and FlyCam. Do
-- not queue a fresh delayed closure for every step. A discarded EngineTick
-- callback must not strand a paused sequence with FlyCam still locked.
local framePath = "/Game/Blueprints/BP_MeteoritePlayerController.BP_MeteoritePlayerController_C:ReceiveTick"
local frameFunction

local function onFrame(s, context)
    local pc = controller(s.engine)
    if not same(pc, s.pc) then return finish(s, "stopped", "controller changed") end
    if not same(context:get(), pc) then return end
    if s.phase == "starting" then
        s.receivingFrames = true
        return
    end
    local time = now(s)
    if time < (s.nextPoll or 0) then return end
    s.nextPoll = time + (s.phase == "gameplay" and 0.05 or 0.02)
    tick(s)
end

local function receiveFrame(context)
    local s = active
    if not s then return end
    local ok, err = pcall(onFrame, s, context)
    if not ok then finish(s, "error", tostring(err)) end
end

local function armFrames()
    -- One listener per loaded function. Leave it inert while idle. Level
    -- travel can collect the function, at which point a new one is needed.
    local fn = find(framePath)
    if same(frameFunction, fn) then return end
    assert(RegisterHook(framePath, receiveFrame), "could not observe local controller frames")
    frameFunction = fn
end

local function begin(s)
    assert(same(controller(s.engine), s.pc) and same(s.pc:GetWorld(), s.world)
        and same(s.pc.Pawn, s.pawn), "player or level changed before intro")
    checkSession(s)
    assert(s.receivingFrames, "local controller has not ticked, try again after spawning")
    -- Borrow this actor. It must never enter the list of actors we destroy.
    s.avatar = cast.localSpartan(s.pc)
    local cm = s.pc.PlayerCameraManager
    local p = cm:GetCameraLocation()
    local yaw = cm:GetCameraRotation().Yaw
    local radians = math.rad(yaw)
    s.location = { X = p.X + distance * math.cos(radians), Y = p.Y + distance * math.sin(radians), Z = p.Z - 28 }
    s.baseZ = s.pawn:K2_GetActorLocation().Z
    s.rise = grade(s)
    s.location.Z = s.location.Z + s.rise
    s.rotation = { Pitch = math.deg(math.atan(s.rise, distance)), Yaw = yaw, Roll = 0 }
    log(string.format("staging | rise %.1f cm / pitch %.1f deg", s.rise, s.rotation.Pitch))
    s.anchor = spawn(s, "/Script/Engine.TargetPoint")
    assert(s.anchor:K2_SetActorLocationAndRotation(s.location, s.rotation, false, {}, true),
        "could not place transform origin")
    s.hero = spawn(s, asset(s, "BP_Relay", "_C"))
    cast.dress(s.hero, asset(s, "Relay"), s.amber)
    local settings = find("/Script/Engine.Default__GameUserSettings"):GetGameUserSettings()
    s.volume = math.max(0, math.min(1, settings.VolumeMaster * settings.VolumeSFXAmbient))
    -- Keep all three asset references owned by the world through an arbitrarily long wait.
    s.intro = scene(s, "Arrival")
    s.idle = scene(s, "Standby")
    s.outro = scene(s, "Departure")
    s.started = now(s)
    film(s, "intro", s.intro, name(s.world) .. " / " .. (s.amber and "amber" or "standard") .. " / take " .. s.take)
end

function Signal.play(mods, variant, take)
    if active then
        local s = active
        local ok, current = pcall(function()
            return same(controller(s.engine), s.pc) and same(s.pc:GetWorld(), s.world)
        end)
        if not ok or not current then finish(s, "stopped", "left previous match") end
    end
    if active then return "already running | " .. active.phase end
    variant = (variant or "standard"):lower()
    take = (take or "a"):lower()
    if variant ~= "standard" and variant ~= "amber" then return "choose standard or amber" end
    if take ~= "a" and take ~= "b" then return "choose take a or b" end
    local s = { actors = {}, cues = {}, mods = mods, phase = "starting", amber = variant == "amber", take = take }
    active = s
    if Signal.controls then Signal.controls.feature("signalLive", true) end
    local ok, err = pcall(function()
        s.engine = requireObject(FindFirstOf("GameEngine"), "engine")
        s.pc = requireObject(controller(s.engine), "local controller")
        s.pawn = requireObject(s.pc.Pawn, "local player")
        s.world = requireObject(s.pc:GetWorld(), "world")
        s.kismet = find("/Script/Engine.Default__KismetSystemLibrary")
        cue.hide()
        armFrames()
        -- The lobby writes its response on the following game-thread turn.
        s.requested = os.time()
        runCommand(s, "mjolnir_auto state")
        last = "starting | checking private match"
        ExecuteInGameThreadWithDelay(350, function()
            if active ~= s then return end
            local ready, why = pcall(begin, s)
            if not ready then finish(s, "error", tostring(why)) end
        end)
    end)
    if not ok then return finish(s, "error", tostring(err)) end
    return last
end

function Signal.stop()
    if active then return finish(active, "stopped", "by request") end
    return last
end

function Signal.skip()
    local s = active
    if not s or (s.phase ~= "intro" and s.phase ~= "outro") then return "no cutscene to skip" end
    local ok, err = pcall(advance, s, "skipped")
    if not ok then return finish(s, "error", tostring(err)) end
    return last
end

function Signal.status()
    local s = active
    if not s or not s.playing then return last end
    return string.format("%06.2fs %s | frame %d/%d | %.1f cm | Player %s",
        elapsed(s), s.phase, s.playing.player:GetCurrentTime().Time.FrameNumber.Value,
        s.playing.frames, distanceToRelay(s), s.appearance or "pending")
end

return Signal
