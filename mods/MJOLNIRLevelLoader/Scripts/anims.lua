-- MJOLNIR Level Loader: runtime SkeletalMesh & AnimSequence playback.
--
-- Consumes `level.skinned_anims` (planned by tools/level/import_skinned_anims.py)
-- or skinned animated entries on the level, attaches cooked USkeletalMesh and
-- UAnimSequence assets to USkeletalMeshComponent instances, selects clips by
-- priority (`device:position`, `idle`, fallback), and dispatches frame events
-- (`Sound`, `Effect`, `LeftFoot`, `RightFoot`, `Dialogue`) across loop wraps.
--
-- Pure helpers (`plan`, `selectClip`, `eventsBetween`, `nextWait`) run under
-- stock Lua 5.4 without UE4SS (`tools/tests/test_anims.lua`).

local Anims = {}

Anims.NEAR_CM = 40
Anims.SCAN_S = 2
Anims.SCAN_MAX_S = 60
Anims.SCAN_TRIES = 8
Anims.DEFAULT_FPS = 30.0
Anims.EPS = 1e-9

local env = nil
local state = {
    level = nil,
    world = nil,
    entries = {},
    bound = {},
    lastTick = nil,
    scanned = 0,
    wait = Anims.SCAN_S,
    misses = 0,
    done = false,
}

local foundClasses = {}

local function findClass(path)
    local cached = foundClasses[path]
    if cached and cached:IsValid() then return cached end
    local getter = (env and env.findObject) or _G.StaticFindObject
    if type(getter) ~= "function" then return nil end
    local ok, obj = pcall(getter, path)
    if ok and obj then
        foundClasses[path] = obj
        return obj
    end
    return nil
end

local function inWorld(actor, worldName)
    if type(worldName) ~= "string" or worldName == "" then return true end
    local path = worldName:match("^%S+%s+(.+)$")
    if not path then return false end
    local ok, name = pcall(function() return actor:GetFullName() end)
    return ok and type(name) == "string" and name:find(path .. ":", 1, true) ~= nil
end

local function sortedKeys(tbl)
    local keys = {}
    for k in pairs(tbl) do
        if type(k) == "string" or type(k) == "number" then
            keys[#keys + 1] = k
        end
    end
    table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
    return keys
end

local function normalizePos(pos)
    if type(pos) ~= "table" then return nil end
    local x = tonumber(pos.X or pos.x or pos[1])
    local y = tonumber(pos.Y or pos.y or pos[2])
    local z = tonumber(pos.Z or pos.z or pos[3])
    if x and y and z then
        return { X = x, Y = y, Z = z }
    end
    return nil
end

local function normalizeClips(rawClips)
    if type(rawClips) ~= "table" then return {} end
    local out = {}
    local function addClip(c, fallbackName)
        if type(c) ~= "table" then return end
        local fps = tonumber(c.fps)
        if not fps or fps <= 0 then fps = Anims.DEFAULT_FPS end
        local frameCount = tonumber(c.frame_count) or 0
        local duration = tonumber(c.duration)
        if not duration or duration < 0 then
            duration = frameCount > 1 and ((frameCount - 1) / fps) or 0
        end
        local events = {}
        if type(c.events) == "table" then
            for _, ev in ipairs(c.events) do
                if type(ev) == "table" then
                    events[#events + 1] = ev
                end
            end
        end
        out[#out + 1] = {
            name = tostring(c.name or fallbackName or ("clip_" .. (#out + 1))),
            slug = c.slug,
            ue_asset = c.ue_asset,
            duration = duration,
            fps = fps,
            frame_count = frameCount,
            loop = c.loop == true,
            anim_type = tonumber(c.anim_type) or 0,
            events = events,
        }
    end
    if #rawClips > 0 then
        for _, c in ipairs(rawClips) do
            addClip(c, nil)
        end
    else
        for _, k in ipairs(sortedKeys(rawClips)) do
            addClip(rawClips[k], tostring(k))
        end
    end
    return out
end

local function collectEntry(entry, out, seen)
    if type(entry) ~= "table" then return end
    local skelMesh = entry.skeletal_mesh
    if type(skelMesh) ~= "string" or skelMesh == "" then
        if entry.skeletal and type(entry.mesh) == "string" and entry.mesh ~= "" then
            skelMesh = entry.mesh
        else
            return
        end
    end
    if type(entry.clips) ~= "table" then return end
    local clips = normalizeClips(entry.clips)
    if #clips == 0 then return end

    local id = entry.id or entry.decor_id or entry.asset or entry.gltf or skelMesh
    local dedupKey = tostring(id) .. "::" .. skelMesh
    if seen[dedupKey] then return end
    seen[dedupKey] = true

    out[#out + 1] = {
        id = id,
        decor_id = entry.decor_id,
        asset = entry.asset or entry.tag_path,
        gltf = entry.gltf,
        stem = entry.stem,
        skeletal_mesh = skelMesh,
        skeleton = type(entry.skeleton) == "string" and entry.skeleton or nil,
        actor_class = type(entry.actor_class) == "string" and entry.actor_class or nil,
        pos = normalizePos(entry.pos),
        materials = type(entry.materials) == "table" and entry.materials or nil,
        state = entry.state,
        initialState = entry.state,
        source = entry,
        clips = clips,
    }
end

--- Collect and normalize `level.skinned_anims` (and any skeletal animated
--- entries on `level.decor` / `level.devices`) safely without UE4SS.
function Anims.plan(level)
    if type(level) ~= "table" then return {} end
    local out, seen = {}, {}

    local src = level.skinned_anims
    if type(src) == "table" then
        if #src > 0 then
            for _, entry in ipairs(src) do
                collectEntry(entry, out, seen)
            end
        elseif type(src.assets) == "table" then
            for _, entry in ipairs(src.assets) do
                collectEntry(entry, out, seen)
            end
        else
            for _, k in ipairs(sortedKeys(src)) do
                collectEntry(src[k], out, seen)
            end
        end
    end

    for _, field in ipairs({ "devices", "decor" }) do
        local list = level[field]
        if type(list) == "table" then
            for _, entry in ipairs(list) do
                if type(entry) == "table" and (entry.skeletal or type(entry.skeletal_mesh) == "string") then
                    collectEntry(entry, out, seen)
                end
            end
        end
    end

    return out
end

--- Score a clip name by Blam animation priority:
--- `device:position` (0) -> `device:*` (1) -> `idle` (2/3) -> `move`/`stand` (4) -> fallback (5).
local function clipPriority(name, preferIdle)
    local low = tostring(name or ""):lower()
    if preferIdle then
        if low == "idle" then return 0 end
        if low:find("idle", 1, true) then return 1 end
        if low == "device:position" then return 2 end
        if low:sub(1, 7) == "device:" then return 3 end
        if low:find("move", 1, true) or low:find("stand", 1, true) then return 4 end
        return 5
    end
    if low == "device:position" then return 0 end
    if low:sub(1, 7) == "device:" then return 1 end
    if low == "idle" then return 2 end
    if low:find("idle", 1, true) then return 3 end
    if low:find("move", 1, true) or low:find("stand", 1, true) then return 4 end
    return 5
end

--- Select the active clip for `spec` given optional `state` (string clip name
--- or state table). Prioritizes `device:position`, `idle`, then fallback clip.
function Anims.selectClip(spec, animState)
    if type(spec) ~= "table" then return nil end
    local raw = spec.clips
    if type(raw) ~= "table" then
        if #spec > 0 then
            raw = spec
        else
            return nil
        end
    end
    local clips = normalizeClips(raw)
    if #clips == 0 then return nil end

    local requested = nil
    local preferIdle = false
    if type(animState) == "string" and animState ~= "" then
        requested = animState
    elseif type(animState) == "table" then
        if type(animState.clip) == "string" and animState.clip ~= "" then
            requested = animState.clip
        elseif type(animState.name) == "string" and animState.name ~= "" then
            requested = animState.name
        end
        preferIdle = (animState.idle == true or animState.prefer_idle == true or animState.mode == "idle")
    end

    if requested then
        local reqLow = requested:lower()
        for _, c in ipairs(clips) do
            if c.name == requested then return c end
        end
        for _, c in ipairs(clips) do
            if tostring(c.name):lower() == reqLow then return c end
        end
    end

    local best, bestScore = clips[1], clipPriority(clips[1].name, preferIdle)
    for i = 2, #clips do
        local c = clips[i]
        local p = clipPriority(c.name, preferIdle)
        if p < bestScore then
            best, bestScore = c, p
        end
    end
    return best
end

--- Return frame events on `clip` triggered in `(prevT, currT]`, handling exact
--- loop wrap-around (`currT < prevT` or `currT > duration`) in chronological order.
function Anims.eventsBetween(clip, prevT, currT, looping)
    if type(clip) ~= "table" or type(clip.events) ~= "table" or #clip.events == 0 then
        return {}
    end
    local curr = tonumber(currT)
    if not curr then return {} end
    local prev = tonumber(prevT)
    if prev == nil then prev = -1e-6 end

    local fps = tonumber(clip.fps)
    if not fps or fps <= 0 then fps = Anims.DEFAULT_FPS end
    local duration = tonumber(clip.duration) or 0
    if duration <= 0 then
        local fc = tonumber(clip.frame_count) or 0
        if fc > 1 then duration = (fc - 1) / fps end
    end

    local isLoop = looping == true and duration > 0
    if not isLoop then
        if curr <= prev + Anims.EPS then return {} end
        local hits = {}
        for idx, ev in ipairs(clip.events) do
            if type(ev) == "table" then
                local t = tonumber(ev.time_sec)
                if not t and tonumber(ev.frame) then
                    t = tonumber(ev.frame) / fps
                end
                if t and t > prev + Anims.EPS and t <= curr + Anims.EPS then
                    hits[#hits + 1] = { t = t, idx = idx, ev = ev }
                end
            end
        end
        table.sort(hits, function(a, b)
            if math.abs(a.t - b.t) > Anims.EPS then return a.t < b.t end
            return a.idx < b.idx
        end)
        local out = {}
        for i = 1, #hits do out[i] = hits[i].ev end
        return out
    end

    if math.abs(curr - prev) <= Anims.EPS then return {} end
    local currEff = curr
    if currEff < prev then
        local wraps = math.floor((prev - currEff) / duration) + 1
        currEff = currEff + wraps * duration
    end

    local hits = {}
    for idx, ev in ipairs(clip.events) do
        if type(ev) == "table" then
            local t = tonumber(ev.time_sec)
            if not t and tonumber(ev.frame) then
                t = tonumber(ev.frame) / fps
            end
            if t and t >= 0 and t <= duration + Anims.EPS then
                local k = math.max(0, math.floor((prev - t) / duration))
                local hitT = t + k * duration
                if hitT <= prev + Anims.EPS then
                    k = k + 1
                    hitT = t + k * duration
                end
                while hitT <= currEff + Anims.EPS do
                    hits[#hits + 1] = { t = hitT, idx = idx, ev = ev }
                    k = k + 1
                    hitT = t + k * duration
                end
            end
        end
    end

    table.sort(hits, function(a, b)
        if math.abs(a.t - b.t) > Anims.EPS then return a.t < b.t end
        return a.idx < b.idx
    end)
    local out = {}
    for i = 1, #hits do out[i] = hits[i].ev end
    return out
end

--- Scan backoff matching `devices.lua`.
function Anims.nextWait(wait, bound)
    if bound then return Anims.SCAN_S end
    return math.min((tonumber(wait) or Anims.SCAN_S) * 2, Anims.SCAN_MAX_S)
end

local function distanceL1(a, b)
    return math.abs(a.X - b.X) + math.abs(a.Y - b.Y) + math.abs(a.Z - b.Z)
end

local function findActorComponent(spec, scans)
    local actor = nil
    local actors = env.Current and env.Current.actors
    if type(actors) == "table" then
        local key = spec.decor_id or spec.id
        local cand = key and actors[key]
        if cand and cand:IsValid() then actor = cand end
    end

    if not actor and spec.actor_class and type(_G.FindAllOf) == "function" then
        scans[spec.actor_class] = scans[spec.actor_class] or _G.FindAllOf(spec.actor_class) or {}
        local best, bestDist = nil, math.huge
        for _, cand in ipairs(scans[spec.actor_class]) do
            if inWorld(cand, env.Current and env.Current.worldName) then
                if spec.pos then
                    local ok, loc = pcall(function() return cand:K2_GetActorLocation() end)
                    if ok and loc then
                        local d = distanceL1(loc, spec.pos)
                        if d < Anims.NEAR_CM and d < bestDist then
                            best, bestDist = cand, d
                        end
                    end
                else
                    best = cand
                    break
                end
            end
        end
        actor = best
    end

    if not actor then return nil, nil end
    local skClass = findClass("/Script/Engine.SkeletalMeshComponent")
    local comp = nil
    if skClass then
        local ok, comps = pcall(function() return actor:K2_GetComponentsByClass(skClass) end)
        if ok and type(comps) == "table" and comps[1] then
            local c = comps[1]
            comp = type(c.get) == "function" and c:get() or c
        end
        if not comp then
            local ok2, single = pcall(function() return actor:GetComponentByClass(skClass) end)
            if ok2 and single then comp = single end
        end
    end
    return actor, comp
end

local function attachAndPlay(spec, actor, comp)
    if not (comp and comp:IsValid()) then return nil end
    local skMesh = env.resolveMesh and env.resolveMesh(spec.skeletal_mesh)
    if not skMesh then return nil end

    local okSet = pcall(function() comp:SetSkeletalMeshAsset(skMesh) end)
    if not okSet then
        pcall(function() comp:SetSkeletalMesh(skMesh) end)
    end

    if spec.materials and env.applyMaterials and env.getWorld then
        pcall(env.applyMaterials, comp, spec.materials, env.getWorld(), spec.id)
    end

    local clip = Anims.selectClip(spec, spec.state)
    if clip and clip.ue_asset and env.resolveMesh then
        local animSeq = env.resolveMesh(clip.ue_asset)
        if animSeq then
            pcall(function() comp:SetAnimationMode(1) end)
            pcall(function() comp:PlayAnimation(animSeq, clip.loop == true) end)
        end
    end

    local devClass = findClass("/Script/BlamSynchronization.BlamDeviceComponent")
    local devComp = nil
    if devClass and actor then
        local ok, c = pcall(function() return actor:GetComponentByClass(devClass) end)
        if ok and c and c:IsValid() then devComp = c end
    end

    return {
        actor = actor,
        comp = comp,
        deviceComp = devComp,
        clip = clip,
        time = nil,
        lastState = spec.state,
    }
end

local function dispatchEvent(ev, bound, spec)
    if env.onEvent then
        pcall(env.onEvent, ev, bound, spec)
    end
    local kind = tostring(ev.kind or "")
    local isSound = (kind == "Sound" or kind == "sound" or kind == "LeftFoot" or kind == "left_foot"
        or kind == "RightFoot" or kind == "right_foot" or kind == "Dialogue" or kind == "dialogue")
    local isEffect = (kind == "Effect" or kind == "effect")

    local at = nil
    if bound.comp and bound.comp:IsValid() then
        local ok, loc = pcall(function() return bound.comp:K2_GetComponentLocation() end)
        if ok and loc then at = loc end
    end

    if isSound then
        local assetPath = ev.ue_asset or ev.wave or ev.tag_path
        if env.playSound then
            pcall(env.playSound, ev, at, bound, spec)
        elseif assetPath and env.resolveMesh and env.getWorld then
            local world = env.getWorld()
            local statics = findClass("/Script/Engine.Default__GameplayStatics")
            local wave = env.resolveMesh(assetPath)
            if world and statics and wave and at then
                local vol = env.gameVolume and env.gameVolume("ambient") or 1.0
                pcall(function()
                    statics:SpawnSoundAtLocation(world, wave, at, { Pitch = 0, Yaw = 0, Roll = 0 },
                        vol, 1.0, 0.0, nil, nil, true)
                end)
            end
        end
    elseif isEffect and env.spawnEffect then
        pcall(env.spawnEffect, ev, at, bound, spec)
    end
end

--- Advance runtime skeletal animations, bind pending actors, and dispatch frame events.
function Anims.tick(now)
    if not env then return end
    local tNow = tonumber(now) or os.clock()
    local level = env.Current and env.Current.level
    local worldName = env.Current and env.Current.worldName

    if level ~= state.level or worldName ~= state.world then
        state.level = level
        state.world = worldName
        state.entries = Anims.plan(level)
        state.bound = {}
        state.lastTick = tNow
        state.scanned = 0
        state.wait = Anims.SCAN_S
        state.misses = 0
        state.done = (#state.entries == 0)
    end

    if #state.entries == 0 then return end
    local dt = math.max(0.0, math.min(0.5, tNow - (state.lastTick or tNow)))
    state.lastTick = tNow

    -- Attempt to bind unbound entries with backoff.
    if not state.done and (state.scanned == 0 or (tNow - state.scanned) >= state.wait) then
        state.scanned = tNow
        local scans, left, newly = {}, 0, 0
        for i, spec in ipairs(state.entries) do
            if not state.bound[i] then
                left = left + 1
                local actor, comp = findActorComponent(spec, scans)
                if comp then
                    local ok, b = pcall(attachAndPlay, spec, actor, comp)
                    if ok and b then
                        state.bound[i] = b
                        left = left - 1
                        newly = newly + 1
                        if env.Log then
                            env.Log(string.format("anims: bound %s (%s)", tostring(spec.id), tostring(spec.skeletal_mesh)))
                        end
                    end
                end
            end
        end
        state.done = (left == 0)
        if not state.done then
            state.misses = newly > 0 and 0 or (state.misses + 1)
            state.wait = Anims.nextWait(state.wait, newly > 0)
            if state.misses >= Anims.SCAN_TRIES then
                state.done = true
                if env.Log then
                    env.Log(string.format("anims: stopped scanning after %d misses (%d unbound)", state.misses, left))
                end
            end
        end
    end

    -- Advance bound components & dispatch frame events.
    for i, spec in ipairs(state.entries) do
        local bound = state.bound[i]
        if bound and bound.comp and bound.comp:IsValid() then
            local curState = (spec.state ~= spec.initialState) and spec.state
                or (spec.source and spec.source.state or spec.state)
            if curState ~= bound.lastState then
                bound.lastState = curState
                local nextClip = Anims.selectClip(spec, curState)
                if nextClip and nextClip ~= bound.clip then
                    bound.clip = nextClip
                    bound.time = nil
                    if nextClip.ue_asset and env.resolveMesh then
                        local seq = env.resolveMesh(nextClip.ue_asset)
                        if seq then
                            pcall(function() bound.comp:PlayAnimation(seq, nextClip.loop == true) end)
                        end
                    end
                end
            end

            local clip = bound.clip
            if clip then
                local dur = tonumber(clip.duration) or 0.0
                local prevT = bound.time
                local currT = (prevT or 0.0) + dt
                local looping = clip.loop == true

                if bound.deviceComp and bound.deviceComp:IsValid() and clip.name == "device:position" and dur > 0 then
                    local okPos, frac = pcall(function() return bound.deviceComp:GetPositionFraction() end)
                    if okPos and type(frac) == "number" then
                        currT = math.max(0.0, math.min(dur, frac * dur))
                        pcall(function() bound.comp:SetPosition(currT, false) end)
                    end
                end

                if looping and dur > 0 and currT >= dur then
                    currT = currT % dur
                elseif not looping and dur > 0 and currT > dur then
                    currT = dur
                end

                local fired = Anims.eventsBetween(clip, prevT, currT, looping)
                for _, ev in ipairs(fired) do
                    dispatchEvent(ev, bound, spec)
                end
                bound.time = currT
            end
        end
    end
end

--- Initialize runtime dependencies (`Log`, `Current`, `findObject`,
--- `resolveMesh`, `applyMaterials`, `getWorld`, `gameVolume`, `onEvent`).
function Anims.init(deps)
    env = deps
    state = {
        level = nil,
        world = nil,
        entries = {},
        bound = {},
        lastTick = nil,
        scanned = 0,
        wait = Anims.SCAN_S,
        misses = 0,
        done = false,
    }
end

return Anims
