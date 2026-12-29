--- Halo 2 machines that move in parts (Zanzibar's house gate, Triplicate's
--- garage gates and trains: any machine a map's tags make one).
---
--- The simulation moves them and Unreal draws them; this module only dresses
--- them. A level's `doors` (tools/level/h2_physics_props.py doors.json, or
--- gen_ce_level.py --doors, from the map's own tags: crate::h2::door,
--- h2_door_machines.py) name each placement's `machines`: device machines of
--- the simulation's own, one a node, whose root turns and slides exactly as
--- the node does and carries its collision. Each machine's actor is its own
--- Blueprint (B40's elevator cloned, h2_door_machines.write_actors) wearing
--- the node's part meshes on its moving bone, so Unreal moves the part with
--- no script, for every player, a joiner included.
---
--- What runs here: once a machine's actor exists, its mesh components get
--- their materials (the parts' `materials`, the level's material lists); the
--- door's control (B40's switch panel at Halo 2's keypad) has its components
--- hidden; and Halo 2's door sounds play as a door starts and finishes
--- opening and closing. The simulation plays a device's sounds through Wwise events our
--- converted sounds do not have, so one machine is watched, at 4 Hz while
--- the door stands and 10 Hz while it moves: two bound calls a look.
--- Whether `actor` belongs to the world named `worldName` (a world's
--- GetFullName, "World /Game/.../CNT/CNT.CNT"). Right after a map change
--- FindAllOf still returns the last map's actors, being destroyed but not
--- yet freed; reading one (its location, its components) crashed the game
--- in UE4SS going from Zanzibar to Containment (2026-11-18), whose gate
--- panels are found the moment the map is dressed.
local function inWorld(actor, worldName)
    local path = type(worldName) == "string" and worldName:match("^%S+%s+(.+)$")
    if not path then return false end
    local ok, name = pcall(function() return actor:IsValid() and actor:GetFullName() or nil end)
    return ok and type(name) == "string" and name:find(path .. ":", 1, true) ~= nil
end

local Doors = {}

Doors.SCAN_S = 2.0
Doors.SCAN_TRIES = 30
Doors.NEAR_CM = 40
Doors.CONTROL_CLASS = "BP_FR_ControlPanel_C"
Doors.ACTOR_CLASS = "BlamObjectActor"
Doors.IDLE_MS = 250
Doors.MOVING_MS = 100
Doors.CUE_MS = 50
Doors.QUIET_MS = 2000

--- deps: Log, Current, findObject, resolveMesh, getWorld, gameVolume,
--- applyMaterials. findObject is a StaticFindObject every call (~1-20 ms):
--- each lookup here is made once and kept.
function Doors.new(d)
    local self = { doors = nil, world = nil }

    local function build()
        local list = d.Current.level and d.Current.level.doors
        if type(list) ~= "table" then return {} end
        local out = {}
        for _, spec in ipairs(list) do
            local door = { spec = spec, machines = {}, tries = 0, seek = -100,
                last = 0.0, target = 0.0, started = false }
            -- A part's materials by its mesh's name (the actor's components
            -- carry the meshes the Blueprint lists).
            local byMesh = {}
            for _, part in ipairs(spec.parts or {}) do
                local leaf = tostring(part.mesh or ""):match("%.([^%.]+)$")
                if leaf then byMesh[leaf] = part end
            end
            for _, m in ipairs(spec.machines or {}) do
                local t = m.travel_cm or { 0, 0, 0 }
                door.machines[#door.machines + 1] = { spec = m, byMesh = byMesh,
                    travel = math.sqrt(t[1] * t[1] + t[2] * t[2] + t[3] * t[3]) }
            end
            out[#out + 1] = door
        end
        return out
    end

    --- Play one of a sound group's waves at `at`; whether it played.
    local function sound(group, at)
        return at and d.eventSound(d, "ambient", group, { X = at[1], Y = at[2], Z = at[3] }) or false
    end

    --- The door's control: B40's switch panel stands at Halo 2's keypad (the
    --- simulation's control a player presses); the keypad's own mesh is
    --- decor, so the panel's components (its meshes and sparks) are hidden,
    --- its device left working. The actor's own hidden flag is reset by the
    --- game; the components' stay.
    local function hide_control(door, scans)
        local c = door.spec.sim_control and door.spec.sim_control.at_cm
        if not c then return end
        if not door.panel and (door.panel_tries or 0) < 15 then
            door.panel_tries = (door.panel_tries or 0) + 1
            self.sceneClass = self.sceneClass or d.findObject("/Script/Engine.SceneComponent")
            scans[Doors.CONTROL_CLASS] = scans[Doors.CONTROL_CLASS] or FindAllOf(Doors.CONTROL_CLASS) or {}
            for _, a in ipairs(scans[Doors.CONTROL_CLASS]) do
                local ok, l = false, nil
                if inWorld(a, d.Current.worldName) then
                    ok, l = pcall(function() return a:K2_GetActorLocation() end)
                end
                if ok and l and math.abs(l.X - c[1]) + math.abs(l.Y - c[2]) + math.abs(l.Z - c[3]) < Doors.NEAR_CM then
                    door.panel = {}
                    pcall(function()
                        for _, comp in ipairs(a:K2_GetComponentsByClass(self.sceneClass)) do
                            door.panel[#door.panel + 1] = comp:get()
                        end
                    end)
                end
            end
        end
        for _, comp in ipairs(door.panel or {}) do
            pcall(function() comp:SetHiddenInGame(true, false) end)
        end
    end

    --- The machine actors in play, by class name: one scan of the Blam
    --- object actors a tick, shared by every door.
    local function actorsByClass(scans)
        if scans.byClass then return scans.byClass end
        local byClass = {}
        local raw = type(d.getBlamObjects) == "function" and d.getBlamObjects(Doors.ACTOR_CLASS) or nil
        if not raw or #raw == 0 then raw = FindAllOf(Doors.ACTOR_CLASS) or {} end
        for _, a in ipairs(raw) do
            if inWorld(a, d.Current.worldName) then
                local ok, name = pcall(function() return a:GetClass():GetFName():ToString() end)
                if ok and name then byClass[name] = a end
            end
        end
        scans.byClass = byClass
        return byClass
    end

    --- Dress a machine's actor: each mesh component its part's materials.
    --- Returns how many it dressed, and whether a component's mesh had not
    --- streamed in yet (the machine is then looked at again).
    local function dress(m, actor)
        self.meshClass = self.meshClass or d.findObject("/Script/Engine.StaticMeshComponent")
        local world = d.getWorld()
        local n, waiting = 0, false
        m.glows = nil
        pcall(function()
            for _, c in ipairs(actor:K2_GetComponentsByClass(self.meshClass)) do
                local comp = c:get()
                -- Right after a map change a part's mesh may not have
                -- streamed in: StaticMesh is then a null object, and reading
                -- its name crashed the game (Zanzibar, then Containment,
                -- 2026-11-18).
                local mesh = comp.StaticMesh
                local ready = mesh and mesh:IsValid()
                if not ready then waiting = true end
                local leaf = ready and mesh:GetFName():ToString()
                local part = leaf and m.byMesh[leaf]
                if part and type(part.materials) == "table" then
                    d.applyMaterials(comp, part.materials, world, part.id)
                    for _, slot in ipairs(part.glow_slots or {}) do
                        m.glows = m.glows or {}
                        m.glows[#m.glows + 1] = { comp = comp, slot = slot.slot, range = slot.range }
                    end
                    -- Its own bounds, not the skeleton's: the elevator
                    -- Blueprint the machines are cloned from culls its mesh
                    -- by its parent's, and a Halo 2 part stands far from its
                    -- machine's origin (Containment's gate door 28 m), so the
                    -- door blinked out whenever that distant box left the
                    -- view or went behind a wall (2026-11-17). The cooked
                    -- clones of every map would need rewriting to fix it at
                    -- the source; this runs once a part. The visibility
                    -- round trip makes the renderer take the new bounds.
                    comp.bUseAttachParentBound = false
                    local shown = comp:IsVisible()
                    comp:SetVisibility(not shown, false)
                    comp:SetVisibility(shown, false)
                    n = n + 1
                    m.part = m.part or comp
                end
            end
        end)
        return n, waiting
    end

    -- A machine's part is already attached to the bone driven by the
    -- simulation. Use the same parent and socket with the marker's offset
    -- in that frame, even when the first pose we see is mid-journey.
    local function attachFlares(m)
        if not (m.spec.flares and m.part and m.part:IsValid()) then return end
        local parent = m.part:GetAttachParent()
        if not (parent and parent:IsValid()) then return end
        local socket = m.part:GetAttachSocketName()
        for _, item in ipairs(m.spec.flares) do
            local actor, err = d.spawnDecorItem(d.getWorld(), { 0, 0, 0 }, item)
            if actor then
                local ok, attached = pcall(function()
                    return actor:K2_AttachToComponent(parent, socket, 0, 0, 1, false)
                end)
                if ok and attached then
                    d.Current.actors[item.id] = actor
                else
                    actor:K2_DestroyActor()
                    err = "could not attach to the moving part"
                end
            end
            if err then d.Log("door: " .. tostring(item.id) .. ": " .. tostring(err)) end
        end
    end

    -- A part and its light and sound markers share an attachment socket.
    -- Let Unreal move the sound, including when we join mid-animation.
    local function socketFor(ref)
        if self.world ~= d.Current.worldName then return end
        local m = self.parts[ref.class]
        if not (m and inWorld(m.actor, self.world) and m.part and m.part:IsValid()) then return end
        local parent = m.part:GetAttachParent()
        if not (parent and parent:IsValid()) then return end
        local p = ref.offset
        return parent, m.part:GetAttachSocketName(), { X = p[1], Y = p[2], Z = p[3] }
    end

    -- Intermittent sounds check the listener's distance at play time.
    function self.soundPosition(ref)
        local ok, at = pcall(function()
            local parent, socket, offset = socketFor(ref)
            if not parent then return end
            self.mathLib = self.mathLib or d.findObject("/Script/Engine.Default__KismetMathLibrary")
            return self.mathLib:TransformLocation(parent:GetSocketTransform(socket, 0), offset)
        end)
        return ok and at or nil
    end

    function self.attachSound(ref, comp)
        local ok, attached = pcall(function()
            local parent, socket, offset = socketFor(ref)
            if not (parent and comp and comp:IsValid()) then return false end
            if comp:K2_AttachToComponent(parent, socket, 1, 1, 1, false) == false then return false end
            comp:K2_SetRelativeLocation(offset, false, d.Current.emptyHit(), false)
            return true
        end)
        return ok and attached
    end

    local function attachLoops(m)
        if not m.part then return end
        self.parts[m.spec.class] = m
        local env = d.Current.level.environment
        local sounds = env and env.sounds
        for i, s in ipairs(sounds and sounds.emitters or {}) do
            if s.machine and s.machine.class == m.spec.class then
                local comp = d.Current.actors["__snd" .. i]
                if comp and not self.attachSound(s.machine, comp) then
                    d.Log("door: could not attach sound to " .. tostring(m.spec.class))
                end
            end
        end
    end

    -- Cooked instances can be shared by many gates. Give just the
    -- slots with position inputs their own dynamic instances.
    local function bindGlows(door, m)
        for _, g in ipairs(m.glows or {}) do
            local ok, mid = pcall(function()
                return g.comp:CreateDynamicMaterialInstance(g.slot, g.comp:GetMaterial(g.slot), FName("None"))
            end)
            if ok and mid and mid:IsValid() then
                self.glowInput = self.glowInput or FName("GlowInput")
                door.glows = door.glows or {}
                door.glows[#door.glows + 1] = { material = mid, range = g.range }
                door.lastGlow = nil
            else
                d.Log("door: unable to bind light on " .. m.spec.class)
            end
        end
    end

    --- Find and dress each machine's actor, once.
    local function setup(door, now, scans)
        door.seek, door.tries = now, door.tries + 1
        hide_control(door, scans)
        local byClass = actorsByClass(scans)
        local found, meshes, dressed = 0, 0, 0
        for _, m in ipairs(door.machines) do
            if not (m.actor and m.actor:IsValid()) then
                m.actor, m.part, m.dressed = byClass[m.spec.class], nil, false
                m.device, m.readFraction = nil, nil
            end
            local a = m.actor
            if a and a:IsValid() then
                found = found + 1
                if not m.dressed then
                    local waiting
                    m.meshes, waiting = dress(m, a)
                    m.dressed = not waiting
                    m.at = a.K2_GetActorLocation
                    m.partAt = m.part and m.part.K2_GetComponentLocation
                    if m.dressed then
                        attachFlares(m)
                        attachLoops(m)
                        if m.glows then bindGlows(door, m) end
                    end
                end
                meshes = meshes + (m.meshes or 0)
                if m.dressed then dressed = dressed + 1 end
            end
        end
        if found ~= door.logged_found or meshes ~= door.logged_meshes then
            door.logged_found, door.logged_meshes = found, meshes
            d.Log(string.format("door: %d of %d machine actor(s), %d part mesh(es) dressed", found,
                #door.machines, meshes))
        end
        -- Done once every actor is dressed and the control's panel found:
        -- each scan of the Blam actors is ~25 ms.
        local panel = not door.spec.sim_control or door.panel ~= nil
        if (dressed >= #door.machines and panel) or door.tries >= Doors.SCAN_TRIES then
            door.done = true
            if found < #door.machines then
                d.Log("door: gave up on " .. (#door.machines - found) .. " machine actor(s)")
            end
        end
        -- The machine that travels furthest, wearing a part, tells when the
        -- door moves; purely rotating/hinged doors (`travel == 0`) watch the
        -- first valid machine actor via its BlamDeviceComponent or rotation.
        for _, m in ipairs(door.machines) do
            if m.partAt and m.travel > 0 and (not door.watch or m.travel > door.watch.travel) then door.watch = m end
        end
        if not door.watch then
            for _, m in ipairs(door.machines) do
                if m.actor and m.actor:IsValid() then
                    door.watch = m
                    break
                end
            end
        end
    end

    -- A gear can return to the same spot several times in one cycle.
    -- Sample the simulation's position even when its mesh isn't drawn.
    local function readFraction(m)
        if not (m.device and m.device:IsValid()) then
            self.devClass = self.devClass or d.findObject("/Script/BlamSynchronization.BlamDeviceComponent")
            if not self.devClass then return end
            m.device = m.actor:GetComponentByClass(self.devClass)
            if not (m.device and m.device:IsValid()) then return end
            m.readFraction = m.device.GetPositionFraction
        end
        return tonumber(m.readFraction(m.device))
    end

    local function fraction(m)
        if not (m and m.actor and m.actor:IsValid()) then return end
        local ok, value = pcall(readFraction, m)
        if ok and value and value == value then return math.max(0.0, math.min(1.0, value)) end
        m.device, m.readFraction = nil, nil
    end

    local function updateGlows(door, pos)
        if not pos or pos == door.lastGlow then return end
        door.lastGlow = pos
        for _, g in ipairs(door.glows) do
            local range = g.range
            if g.material:IsValid() then
                g.material:SetScalarParameterValue(self.glowInput, range[1] + pos * (range[2] - range[1]))
            end
        end
    end

    -- The lower frame is included, the upper excluded, in either
    -- direction. Frame zero fires on departure, never while resting.
    local function playRange(door, lo, hi)
        for _, cue in ipairs(door.spec.cues) do
            if cue.phase >= lo and cue.phase < hi then
                local ref, p = cue.machine, cue.pos
                local at = ref and self.soundPosition(ref) or { X = p[1], Y = p[2], Z = p[3] }
                d.eventSound(d, "ambient", cue.group, at, ref)
            end
        end
    end

    local function cues(door, now, pos)
        local prev, last = door.phase, door.sample
        door.phase, door.sample = pos, now
        -- Establish a fresh baseline on join, after a gap or a seek.
        if not (pos and prev) or pos == prev or now - last > 0.5 then return end
        if door.spec.cyclic and pos < prev then
            if prev - pos > 0.5 then
                playRange(door, prev, 1)
                playRange(door, 0, pos)
            end
        elseif math.abs(pos - prev) < 0.5 then
            playRange(door, math.min(prev, pos), math.max(prev, pos))
        end
    end

    --- 0 closed .. 1 open, from the watched machine: its part's offset from
    --- where it stood when first read (at rest: a level loads closed). A
    --- machine the player cannot see is hidden by the game and posed again
    --- once seen, so this reads still while unseen; its sounds are unheard
    --- then anyway.
    local function progress(door, sampled)
        local m = door.watch
        if not (m and m.actor and m.actor:IsValid()) then return nil end
        if m.travel > 0 and m.partAt then
            local oa, a = pcall(m.at, m.actor)
            local op, p = pcall(m.partAt, m.part)
            if not (oa and op and a and p) then return nil end
            local x, y, z = p.X - a.X, p.Y - a.Y, p.Z - a.Z
            door.rest = door.rest or { x, y, z }
            local r = door.rest
            return math.max(0.0, math.min(1.0, math.sqrt((x - r[1]) ^ 2 + (y - r[2]) ^ 2 + (z - r[3]) ^ 2) / m.travel))
        end
        local frac = sampled or fraction(m)
        if frac then return frac end
        local op, rot = pcall(function() return m.part and m.part:K2_GetComponentRotation() or m.actor:K2_GetActorRotation() end)
        if op and rot then
            local yaw = tonumber(rot.Yaw) or 0
            door.restYaw = door.restYaw or yaw
            local diff = math.abs(((yaw - door.restYaw + 180) % 360) - 180)
            return math.max(0.0, math.min(1.0, diff / 90.0))
        end
        return nil
    end

    --- Set up what is not yet and play the doors' sounds. Returns how long
    --- to wait before the next call, in ms.
    function self.tick(now)
        if self.world ~= d.Current.worldName then
            self.world, self.doors, self.parts = d.Current.worldName, build(), {}
        end
        local wait = Doors.QUIET_MS
        local scans
        for _, door in ipairs(self.doors or {}) do
            if not door.done and now - door.seek >= Doors.SCAN_S then
                scans = scans or {}
                setup(door, now, scans)
            end
            if not door.done then
                wait = math.min(wait, Doors.SCAN_S * 1000)
            end
            local pos
            if door.spec.cues or door.glows then
                pos = fraction(door.watch)
                if door.glows then updateGlows(door, pos) end
                if door.spec.cues then cues(door, now, pos) end
                wait = math.min(wait, Doors.CUE_MS)
            end
            local snd = door.spec.sounds
            local s = snd and next(snd) and progress(door, pos)
            if s then
                local was = door.target
                if s > door.last + 0.002 then
                    door.target = 1.0
                elseif s < door.last - 0.002 then
                    door.target = 0.0
                end
                if door.target ~= was and door.started then
                    local ok1 = sound(snd.press, door.spec.control_cm)
                    local ok2 = sound(door.target > 0.5 and snd.open or (snd.close or snd.open), door.spec.at_cm)
                    d.Log(string.format("door: %s (press sound %s, %s sound %s)",
                        door.target > 0.5 and "opening" or "closing", tostring(ok1),
                        door.target > 0.5 and "open" or "close", tostring(ok2)))
                end
                if door.started and door.last < 0.98 and s >= 0.98 then
                    d.Log("door: open (opened sound " .. tostring(sound(snd.opened, door.spec.at_cm)) .. ")")
                elseif door.started and door.last > 0.02 and s <= 0.02 and snd.closed and snd.closed.playback then
                    d.Log("door: closed (closed sound " .. tostring(sound(snd.closed, door.spec.at_cm)) .. ")")
                end
                local moving = math.abs(s - door.last) > 0.0005
                door.started, door.last = true, s
                wait = math.min(wait, moving and Doors.MOVING_MS or Doors.IDLE_MS)
            end
        end
        return wait
    end

    return self
end

return Doors
