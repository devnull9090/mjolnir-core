-- mods/MJOLNIRSignal: a scene played in a saved look by a stand-in. The real
-- main.lua, signal.lua, cast.lua and standin.lua, and the real Armory API, over
-- an engine as strict as UE4SS: arguments are counted, a string is not an
-- FName, a vector is a table, and a dead object errors.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local A, P = F.ARMOR .. ".", "Blam.CustomizationPackage."
local RIFLE = "Blam.Customization.AssaultRifle"
local FOLDER = "game/ue4ss/Mods/MJOLNIRSignal/Scripts/"
local FIGURE = "/Game/Blueprints/Synchronization/Characters/Cinematics/BP_CINE_SpartansBipedActor.BP_CINE_SpartansBipedActor_C"
local GUN = "/Game/Blueprints/Synchronization/weapons/Cinematics/BP_CINE_AssaultRifleWeaponActor.BP_CINE_AssaultRifleWeaponActor_C"
local POSE = "/Game/Characters/Spartan/Animations/A_Spartans_combat_rifle_idle_2_crouch_idle.A_Spartans_combat_rifle_idle_2_crouch_idle"
local ROOT = "/Game/MJOLNIR/Director/Signal/"
local LOOKS = "game\\ue4ss\\mjolnir-settings\\MJOLNIRArmory.looks.json"

-- Each parameter by kind; UE4SS refuses one too many and crashes on some of
-- the wrong kind.
local CHECK = {
    string = function(v) return type(v) == "string" end,
    name = function(v) return type(v) == "table" and type(v.s) == "string" end,
    number = function(v) return type(v) == "number" end,
    bool = function(v) return type(v) == "boolean" end,
    object = function(v) return type(v) == "table" and v.address ~= nil and v.live end,
    vector = function(v) return type(v) == "table" and v.X and v.Y and v.Z and not v.struct end,
    rotator = function(v) return type(v) == "table" and v.Pitch and v.Yaw and v.Roll and not v.struct end,
    out = function(v) return type(v) == "table" and v.address == nil end,
}
local function fn(name, kinds, body)
    return function(self, ...)
        assert(self and self.live ~= false, name .. " on a dead object")
        assert(select("#", ...) == #kinds, name .. ": expected " .. #kinds .. " parameters, got " .. select("#", ...))
        for i, kind in ipairs(kinds) do assert(CHECK[kind]((select(i, ...))), name .. ": parameter " .. i .. " is no " .. kind) end
        return body(self, ...)
    end
end
local function struct(t) t.struct = true return t end
local PLACE = { "vector", "rotator", "bool", "out", "bool" }

-- options: noArmory, oldArmory, looks (JSON), first, variant, helmet (ms until
-- each kind of armor is on), helmets (helmet sync is installed), controls (the
-- real Controls.lua), never, noFigure, noRifle, noPose, onlyDefault, shared, failOn.
local function make(options)
    options = options or {}
    local g = F.game()
    F.tables(g)
    g.owned[P .. "Mkiv"], g.owned[P .. "ArClassic"], g.owned[P .. "Og"] = true, true, true
    g.actors, g.commands, g.printed, g.shared, g.hidden, g.time = {}, {}, {}, options.shared or {}, false, 0
    -- Timers run in the order they are due, on a clock that only they move.
    g.clock = 0
    function g.queue(ms, callback) g.after[#g.after + 1] = { ms = ms, at = g.clock + ms, fn = callback } end
    function g.run(ms)
        local stop = g.clock + (ms or 100000)
        while true do
            local first
            for i, d in ipairs(g.after) do if d.at <= stop and (not first or d.at < g.after[first].at) then first = i end end
            if not first then break end
            local due = table.remove(g.after, first)
            g.clock = due.at
            due.fn()
        end
        if ms then g.clock = stop end
    end
    local serial = 0
    local base = g.objects
    local mesh = F.object("mesh")
    mesh.GetFName = function() return F.name("SK_Spartans_MKIV") end
    local function class(path)
        if not base[path] then
            base[path] = F.object("class " .. path)
            base[path].GetFName = function() return F.name(path:match("[^.]+$")) end
        end
        return base[path]
    end
    for _, n in ipairs({ "LevelSequence.LevelSequenceActor", "Engine.TargetPoint", "Engine.CameraActor", "Engine.PointLight", "Engine.SkeletalMeshComponent",
        "Engine.StaticMeshComponent", "Engine.MeshComponent", "BlamSynchronization.BlamMeshCustomizationComponent", "BlamSynchronization.BlamUnitComponent",
        "BlamSynchronization.BlamObjectSynchronizationComponent", "BlamSynchronization.BlamMeshSynchronizationComponent" }) do class("/Script/" .. n) end
    local spartanPath = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C"
    class(spartanPath)

    -- What a light was told, by setter.
    local function lamp()
        local c = F.object("light")
        c.told = {}
        for name, kinds in pairs({ SetMobility = { "number" }, SetCastShadows = { "bool" }, SetLightingChannels = { "bool", "bool", "bool" },
            SetIntensityUnits = { "number" }, SetIntensity = { "number" }, SetAttenuationRadius = { "number" }, SetSourceRadius = { "number" },
            SetIndirectLightingIntensity = { "number" }, SetVolumetricScatteringIntensity = { "number" } }) do
            c[name] = fn(name, kinds, function(self, ...) self.told[name] = { ... } end)
        end
        return c
    end
    local function actor(cls, at)
        serial = serial + 1
        local short = cls.name:match("[^.]+$")
        local a = F.object(short .. " /Game/Maps/BGL.BGL:PersistentLevel." .. short .. "_" .. serial)
        a.class, a.at, a.yaw, a.bHidden = cls.name, at, 0, false
        a.GetFName = function() return F.name(short .. "_" .. serial) end
        a.GetClass = function() return cls end
        a.IsA = fn("IsA", { "object" }, function(_, c) return c == cls end)
        a.K2_GetActorLocation = fn("K2_GetActorLocation", {}, function(self) return struct({ X = self.at.X, Y = self.at.Y, Z = self.at.Z }) end)
        a.K2_GetActorRotation = fn("K2_GetActorRotation", {}, function(self) return struct({ Pitch = 3, Yaw = self.yaw, Roll = 2 }) end)
        a.K2_SetActorLocationAndRotation = fn("K2_SetActorLocationAndRotation", PLACE, function(self, to, r) self.at, self.yaw = to, r.Yaw return true end)
        a.SetActorHiddenInGame = fn("SetActorHiddenInGame", { "bool" }, function(self, yes) self.bHidden = yes end)
        a.K2_SetActorLocation = fn("K2_SetActorLocation", { "vector", "bool", "out", "bool" }, function(self, to) self.at = to return true end)
        if short == "PointLight" then a.LightComponent = lamp() end
        a.K2_DestroyActor = fn("K2_DestroyActor", {}, function(self) self.live = false end)
        g.actors[#g.actors + 1] = a
        return a
    end
    local function component(cls, fields)
        local c = F.object("component " .. cls, fields)
        c.GetClass = function() return { GetFName = function() return F.name(cls) end } end
        return c
    end

    -- The live player: its mesh is not drawn unless FlyCam shows it.
    g.world.name = "World /Game/Maps/BGL.BGL"
    g.world.GetFName = function() return F.name("BGL") end
    g.world.GameState, g.world.AuthorityGameMode = { PlayerArray = { {} } }, F.object("mode")
    g.world.SpawnActor = fn("SpawnActor", { "object", "vector", "rotator" }, function(_, cls, at)
        if options.failOn and cls.name:find(options.failOn, 1, true) then return nil end
        local a = actor(cls, at)
        if g.dress[cls.name] then g.dress[cls.name](a) end
        return a
    end)
    local find = _G.FindAllOf
    g.suns = {}
    _G.FindAllOf = function(cls) if cls == "DirectionalLight" then return #g.suns > 0 and g.suns or nil end return find(cls) end
    for i, bright in ipairs(options.suns or { 3000 }) do
        g.suns[i] = F.object("sun " .. i, { K2_GetActorRotation = function() return struct({ Pitch = -40, Yaw = 170 * i, Roll = 0 }) end,
            LightComponent = F.object("sunlight", { Intensity = bright, IsVisible = function() return true end }) })
    end
    g.live = actor(class(spartanPath), { X = 10, Y = 20, Z = 30 })
    g.live.yaw = 40
    local unit = F.object("unit", { IsControlledByAnyPlayer = function() return true end, GetControllingPlayerDatumIndex = function() return 65536 end })
    g.sync = F.object("sync", { BlamObjectIndex = 77 })
    local liveMesh = component("BPC_SkeletalMesh_C", { bHiddenInGame = false,
        IsVisible = function() return g.flycam and not g.bodyHide end, GetSkeletalMeshAsset = function() return mesh end })
    g.live.GetComponentByClass = fn("GetComponentByClass", { "object" }, function(_, c)
        return c.name:find("BlamUnit") and unit or c.name:find("ObjectSync") and g.sync
            or F.object("variant", { GetVariantName = function() return F.name("default") end })
    end)
    g.live.K2_GetComponentsByClass = fn("K2_GetComponentsByClass", { "object" }, function() return { F.ref(liveMesh) } end)
    g.pawn = F.object("pawn", { K2_GetActorLocation = function() return struct({ X = 10, Y = 20, Z = 30 }) end })
    g.pc.Pawn, g.pc.PlayerState = g.pawn, { BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = 0 } }
    g.pc.PlayerCameraManager = { GetCameraLocation = function() return struct({ X = 10, Y = 20, Z = 190 }) end,
        GetCameraRotation = function() return struct({ Pitch = 0, Yaw = 40, Roll = 0 }) end }
    g.target = g.pawn
    g.pc.GetViewTarget = function() return g.target end
    g.pc.SetViewTargetWithBlend = fn("SetViewTargetWithBlend", { "object", "number", "number", "number", "bool" }, function(_, to) g.target = to end)
    g.pc.MyHUD = F.object("hud", { bShowHUD = true })
    base["/Script/Engine.Default__GameplayStatics"] = F.object("statics", {
        GetAllActorsOfClass = fn("GetAllActorsOfClass", { "object", "object", "out" }, function(_, _, _, out) out[1] = F.ref(g.live) end) })
    base["/Script/Engine.Default__GameUserSettings"] = F.object("settings", { GetGameUserSettings = function() return { VolumeMaster = 1, VolumeSFXAmbient = 0.5 } end })
    local frame = "/Game/Blueprints/BP_MeteoritePlayerController.BP_MeteoritePlayerController_C:ReceiveTick"
    base[frame] = F.object("frame")

    -- What makes each spawned actor what it is.
    g.dress = {}
    -- Parts land some time after they were asked for, each kind in its own.
    -- As in the game: a call before the last parts are on drops them, though
    -- they count as worn, and a name that counts as worn does nothing.
    local function meshName(name) return F.object(name, { GetFName = function() return F.name(name) end }) end
    local takes = { first = options.first or 200, variant = options.variant or 300, helmet = options.helmet or 300 }
    g.dress["class " .. FIGURE] = function(a)
        g.figure, g.worn = a, {}
        local active, load = { variant = "default", Body = "default", Head = "default" }, nil
        local function start(ms, parts)
            local mine = {}
            load = mine
            g.queue(ms, function()
                if load ~= mine then return end
                for region, name in pairs(parts) do g.worn[region] = name end
            end)
        end
        start(takes.first, { Body = "default", Head = "default" })
        g.lead = component("SkeletalMeshComponent", { IsVisible = function() return true end,
            GetSkeletalMeshAsset = fn("GetSkeletalMeshAsset", {}, function()
                return not options.never and mesh or nil
            end),
            PlayAnimation = fn("PlayAnimation", { "object", "bool" }, function(_, anim, loop) g.posed = { anim.name, loop } end),
            GetNumMaterials = function() return 0 end, SetLightingChannels = function() end,
            SetPosition = fn("SetPosition", { "number", "bool" }, function(_, t) g.posed[3] = t end),
            SetPlayRate = fn("SetPlayRate", { "number" }, function(_, r) g.posed[4] = r end) })
        a.HelmetLightsParent = F.object("lamps", { SetVisibility = fn("SetVisibility", { "bool", "bool" }, function(_, on, deep) g.lamps = { on, deep } end) })
        a.K2_GetComponentsByClass = fn("K2_GetComponentsByClass", { "object" }, function(_, c)
            if c.name:find("Skeletal") then return { F.ref(g.lead) } end
            local out = {}
            if c.name:find("%.MeshComponent") then out[1] = F.ref(g.lead) end
            for _, region in ipairs({ "Body", "Head" }) do
                local on = g.worn[region]
                if on and not (options.onlyDefault or options.never) then
                    out[#out + 1] = F.ref(component("BPC_StaticMesh_C", { GetNumMaterials = function() return 0 end, SetLightingChannels = function() end,
                        StaticMesh = meshName("SM_" .. region .. "_" .. on) }))
                end
            end
            return out
        end)
        a.GetComponentByClass = fn("GetComponentByClass", { "object" }, function()
            return F.object("customizer", {
                GetPermutationNames = fn("GetPermutationNames", { "name", "out" }, function()
                    if options.noVariant then return { F.ref(F.name("default")) } end
                    return { F.ref(F.name("default")), F.ref(F.name("mkiv_001")), F.ref(F.name("og_001")) }
                end),
                SetActiveVariant = fn("SetActiveVariant", { "name", "out" }, function(_, v, o)
                    g.wears, o.SetResult = v.s, 0
                    local n = v.s:lower()
                    if active.variant == n then return end
                    active = { variant = n, Body = n, Head = n }
                    start(takes.variant, { Body = n, Head = n })
                end),
                SetActivePermutation = fn("SetActivePermutation", { "name", "name", "out" }, function(_, region, v, o)
                    o.SetResult = 0
                    if active[region.s] == v.s then return end
                    active[region.s] = v.s
                    start(takes.helmet, { [region.s] = v.s })
                end),
            })
        end)
    end
    g.dress["class " .. GUN] = function(a)
        g.gun = a
        a.K2_GetComponentsByClass = fn("K2_GetComponentsByClass", { "object" }, function() return {} end)
        a.K2_AttachToComponent = fn("K2_AttachToComponent", { "object", "name", "number", "number", "number", "bool" },
            function(_, to, bone) g.held = { to, bone.s } end)
        a.GetComponentByClass = fn("GetComponentByClass", { "object" }, function()
            return F.object("gun customizer", { SetActiveVariant = fn("SetActiveVariant", { "name", "out" }, function(_, v) g.gunWears = v.s end) })
        end)
    end
    g.films = {}
    g.dress["class /Script/LevelSequence.LevelSequenceActor"] = function(a)
        a.DefaultInstanceData, a.bound = {}, {}
        local film = { actor = a, frame = 0, playing = false }
        g.films[#g.films + 1] = film
        if g.worn then film.body, film.head = g.worn.Body, g.worn.Head end
        a.SetSequence = fn("SetSequence", { "object" }, function(_, seq) film.seq = seq end)
        a.GetSequence = function() return film.seq end
        a.AddBinding = function(_, id, who, template) assert(template == false) a.bound[id.Guid.A] = who end
        film.camera = actor(class("/Script/Engine.CameraActor"), { X = 0, Y = 0, Z = 0 })
        local player = F.object("player", { PlaybackSettings = {},
            GetDuration = function() return { Time = { FrameNumber = { Value = 30 } }, Rate = { Numerator = 30, Denominator = 1 } } end,
            GetCurrentTime = function() return { Time = { FrameNumber = { Value = film.frame } } } end,
            Play = function() film.playing, film.frame, g.target = true, 0, film.camera end,
            PlayLooping = function() film.playing = true end,
            Stop = function() film.playing = false end, IsPlaying = function() return film.playing end,
            GetBoundObjects = function(_, id) return { F.ref(a.bound[id.Guid.A]) } end,
            GetActiveCameraComponent = function() return F.object("lens", { GetOwner = function() return film.camera end }) end })
        a.GetSequencePlayer = function() return player end
    end
    g.dress["class " .. ROOT .. "BP_Relay.BP_Relay_C"] = function(a)
        a.SkeletalMeshComponent = { SetSkeletalMeshAsset = function() end, SetCollisionEnabled = function() end,
            GetMaterial = function() return "ink" end, SetMaterial = function() end }
    end
    local function role(name, id) return { Name = { ToString = function() return name end }, Guid = { A = id, B = 0, C = 0, D = 0 } } end
    for _, leaf in ipairs({ "LS_Arrival", "LS_Standby", "LS_Departure", "LS_Arrival_B", "LS_Standby_B", "LS_Departure_B", "S_Arrival", "S_Departure", "Relay", "BP_Relay" }) do
        local path = ROOT .. leaf .. "." .. leaf .. (leaf == "BP_Relay" and "_C" or "")
        local asset = leaf == "BP_Relay" and class(path) or F.object(path)
        asset.MovieScene = { Possessables = leaf:find("LS_Standby") and { role("Relay", 1) } or { role("Relay", 1), role("Player", 2) } }
        asset.Volume = 1
        g.assets[path] = asset
    end
    if not options.noFigure then g.assets[FIGURE] = class(FIGURE) end
    if not options.noRifle then g.assets[GUN] = class(GUN) end
    if not options.noPose then g.assets[POSE] = F.object(POSE) end

    local ksl = base["/Script/Engine.Default__KismetSystemLibrary"]
    for _, name in ipairs({ "MakeSoftObjectPath", "MakeSoftClassPath" }) do ksl[name] = fn(name, { "string" }, function(_, p) return p end) end
    ksl.GetGameTimeInSeconds = function() return g.time end
    ksl.LineTraceSingle = function() end
    -- FlyCam as far as a scene knows it. One that was loaded again has no
    -- command for a while, and does not start over another tool.
    ksl.ExecuteConsoleCommand = fn("ExecuteConsoleCommand", { "object", "string", "object" }, function(_, _, cmd)
        g.commands[#g.commands + 1] = cmd
        if g.deaf then return end
        local owner = g.shared["MJOLNIR.controls.owner"] or ""
        if cmd == "mjolnir_camera body hide" then g.bodyHide = true
        elseif cmd == "mjolnir_camera body show" then g.bodyHide = false
            ok(not (g.flycam and options.look), "the live body is not shown while the film's camera is up")
        elseif cmd == "mjolnir_camera on" and owner == "" then
            g.flycam, g.target = true, actor(class("/Script/Engine.CameraActor"), { X = 0, Y = 0, Z = 0 })
            g.pc.MyHUD.bShowHUD = false
            if options.controls then g.shared["MJOLNIR.controls.owner"] = "flycam" end
        elseif cmd == "mjolnir_camera off" and g.flycam then
            g.flycam, g.target, g.pc.MyHUD.bShowHUD = false, g.pawn, true
            if owner == "flycam" then g.shared["MJOLNIR.controls.owner"] = "" end
        end
    end)

    local disk = F.disk()
    disk.files[LOOKS] = options.looks or '{"schema_version":1,"looks":['
        .. '{"name":"Night Watch","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Mkiv_001"},"weapons":{"' .. RIFLE .. '":"' .. RIFLE .. '.Classic_001"}}},'
        .. '{"name":"Locked","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Ship_003"}}},'
        .. '{"name":"Mixed","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Mkiv_001","helmet":"' .. A .. 'Og_001"}}},'
        .. '{"name":"Hat","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Ship_003","helmet":"' .. A .. 'Og_001"}}},'
        .. '{"name":"Half","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Mkiv_001","helmet":"' .. A .. 'Ship_003"}}},'
        .. '{"name":"The \\"Ace\\"","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Mkiv_001"}}},'
        .. '{"name":"Guns","look":{"schema_version":1,"weapons":{"' .. RIFLE .. '":"' .. RIFLE .. '.Classic_001"}}}]}'
    g.disk, g.opened = disk, {}
    local env
    local function text(lines)
        return { lines = function() local i = 0 return function() i = i + 1 return lines[i] end end,
            read = function() return lines[1] end, close = function() end }
    end
    env = setmetatable({
        io = { open = function(path, mode)
            g.opened[#g.opened + 1] = path
            if path:find("mjolnir-settings", 1, true) then return disk.io.open(path, mode) end
            if path:find("auto_state") then return text({ "at=1000", "frontend=0", "world=BGL", "public=0", "players=1" }) end
            if path:find("flycam_status") then return text({ "ok locked" }) end
            if options.noArmory and path:find("Armory") then return nil end
            return io.open((path:gsub("\\", "/"):gsub("^game/ue4ss/Mods/", "mods/")), mode)
        end },
        os = setmetatable({ time = function() return 1000 end, remove = disk.os.remove, rename = disk.os.rename }, { __index = os }),
        package = { loadlib = options.helmets and function() return function() return true end end or nil },
        print = function(line) g.printed[#g.printed + 1] = line end,
        ModRef = { SetSharedVariable = function(_, key, value)
            assert(type(value) == "string")
            g.shared[key] = value
        end, GetSharedVariable = function(_, key) return g.shared[key] end },
        RegisterHook = function(_, callback) g.tick = callback return 1 end,
        RegisterConsoleCommandHandler = function(_, callback) g.console = callback end,
        ExecuteInGameThread = function(callback) callback() end,
        -- The one long wait is for after the film: kept apart from the short ones.
        ExecuteInGameThreadWithDelay = function(ms, callback)
            assert(type(ms) == "number" and ms % 1 == 0 and type(callback) == "function")
            if ms > 3000 then g.guard = callback return end
            g.queue(ms, callback)
        end,
    }, { __index = _G })
    env._G = env
    -- The scripts load under the path the game gives them: getinfo's source.
    env.dofile = function(path)
        local file = path:gsub("\\", "/"):gsub("^game/ue4ss/Mods/", "mods/")
        if file:find("cue.lua", 1, true) then
            return { hide = function() end, distance = function() end, show = function(_, _, hint) g.cue = hint or "shown" end }
        end
        if file:find("Controls.lua", 1, true) and not options.controls then error("not installed") end
        local f = assert(io.open(file, "rb"))
        local code = f:read("*a")
        f:close()
        if options.oldArmory and file:find("armory_api", 1, true) then code = code:gsub("VERSION = 1", "VERSION = 9") end
        local made = assert(load(code, "@" .. path, "t", env))()
        if options.busy and file:find("armory_api", 1, true) then
            local new = made.new
            made.new = function(...)
                local api = new(...)
                g.asked = 0
                api.busy = function(a) assert(a == g.figure) g.asked = g.asked + 1 return g.asked <= options.busy end
                return api
            end
        end
        return made
    end
    g.env = env
    function g.load()
        local real = _G.StaticFindObject
        _G.StaticFindObject = function(path)
            assert(type(path) == "string", "a path is a string")
            local found = real(path)
            if found then return found end
            for _, a in ipairs(g.actors) do if a.live and a.name:match("^%S+ (.+)$") == path then return a end end
        end
        env.dofile(FOLDER .. "main.lua")
    end
    function g.say(line)
        local from, args = #g.printed + 1, {}
        for w in line:gmatch("%S+") do args[#args + 1] = w end
        table.remove(args, 1)
        g.console(line, args, nil)
        return table.concat(g.printed, "", from)
    end
    --- Frames of the controller, until `phase` or at most `n`.
    function g.frames(n)
        for _ = 1, n do
            g.time = g.time + 0.1
            for i, f in ipairs(g.films) do
                if f.playing then
                    f.frame = f.frame + 3
                    if i ~= 2 and f.frame >= 30 then f.playing, f.frame = false, 29 end
                end
            end
            g.tick({ get = function() return g.pc end })
        end
    end
    function g.begin(line)
        local reply = g.say(line)
        if g.tick then g.frames(1) end
        g.run()
        return reply
    end
    function g.alive(cls)
        local n = 0
        for _, a in ipairs(g.actors) do if a.live and a.class:find(cls, 1, true) then n = n + 1 end end
        return n
    end
    function g.said(what) return table.concat(g.printed):find(what, 1, true) ~= nil end
    function g.sent(cmd)
        local n = 0
        for _, c in ipairs(g.commands) do if c == cmd then n = n + 1 end end
        return n
    end
    g.load()
    return g
end

local PLAY = 'mjolnir_signal play look="Night Watch"'
-- Nothing of a scene is left, whatever ended it.
local function clean(g, label)
    eq(g.alive("CINE"), 0, label .. ": the stand-in and its rifle") eq(g.alive("LevelSequenceActor"), 0, label .. ": sequences")
    eq(g.alive("Relay"), 0, label .. ": the drone") eq(g.bodyHide or false, false, label .. ": FlyCam shows the body again")
    eq(g.flycam or false, false, label .. ": camera") eq(g.live.bHidden, false, label) eq(g.live.live, true, label .. ": the live body stays")
    eq(g.shared["MJOLNIRSignal.stage"] or "", "", label .. ": nothing noted") eq(#g.sets, 0, label .. ": nothing equipped") eq(g.saves, 0, label)
end

-- A whole scene.
do
    local g = make({ look = true })
    ok(not table.concat(g.opened):find("Armory"), "the Armory is not read before it is asked for")
    ok(g.say(PLAY):find("starting"))
    for _, path in ipairs(g.opened) do ok(not path:find("Armory", 1, true) or not path:find("..", 1, true), "a path the Armory can place: " .. path) end
    g.frames(1)
    g.run(700)
    eq(g.wears, "mkiv_001") eq(g.lamps[1], false, "no lamps at the player's head") g.lamps = nil eq(g.figure.bHidden, true, "hidden while it loads") eq(#g.films, 0, "no scene yet") eq(g.sent("mjolnir_camera on"), 0)
    ok(g.shared["MJOLNIRSignal.stage"]:find("BP_CINE_SpartansBipedActor_C /Game/Maps/BGL", 1, true), "noted for the next Lua state")
    g.run()
    eq(#g.films, 3) eq(g.films[1].playing, true) eq(g.films[1].body, "mkiv_001", "the armor was on before the first film was made")
    eq(g.films[1].actor.bound[2], g.figure, "the stand-in has the role") eq(g.films[3].actor.bound[2], g.figure)
    eq(g.posed[1], POSE) eq(g.posed[2], false) eq(g.posed[3], 0) eq(g.posed[4], 0)
    eq(g.held[1], g.lead) eq(g.held[2], "primary_weapon") eq(g.gunWears, "classic_001")
    eq(g.figure.bHidden, false) eq(g.gun.bHidden, false) eq(g.lamps[1], false) eq(g.lamps[2], true)
    eq(g.figure.at.X, 10) eq(g.figure.at.Z, 30) eq(g.figure.yaw, 40, "faces as the player does")
    eq(g.commands[2], "mjolnir_camera body hide", "before the camera") eq(g.commands[3], "mjolnir_camera on")
    g.frames(5)
    ok(g.said('Player | BP_CINE_SpartansBipedActor_C_') and g.said('"Night Watch" / SK_Spartans_MKIV')) ok(not g.said("drawn too"))
    ok(g.say("mjolnir_signal status"):find("Night Watch"))
    ok(g.say(PLAY):find("already running"))
    -- The walk: nobody stands in the player's view, and the body is its own.
    ok(g.say("mjolnir_signal skip"):find("gameplay"))
    eq(g.figure.bHidden, true) eq(g.gun.bHidden, true) eq(g.bodyHide, false) eq(g.flycam, false) eq(g.target, g.pawn)
    -- It ends somewhere else, and the closing film starts there.
    g.live.at, g.live.yaw = { X = 300, Y = 50, Z = 35 }, -10
    g.frames(5)
    local relay = g.films[1].actor.DefaultInstanceData.TransformOriginActor.at
    g.pawn.K2_GetActorLocation = function() return struct({ X = relay.X, Y = relay.Y + 100, Z = 35 }) end
    g.frames(4)
    ok(g.say("mjolnir_signal status"):find("outro"))
    eq(g.figure.bHidden, false) eq(g.figure.at.X, 300) eq(g.figure.yaw, -10) eq(g.bodyHide, true)
    g.frames(12)
    ok(g.say("mjolnir_signal status"):find("done"), g.printed[#g.printed]) clean(g, "finished")
    eq(g.cue, "shown")
    -- And again, with the same Armory.
    ok(g.begin('mjolnir_signal play look="night watch"'):find("starting")) eq(g.films[4].playing, true) eq(g.alive("CINE"), 2)
end

-- The stand-in's own light: across from the sun, on it alone, gone with it.
do
    local function lights(g)
        local out = {}
        for _, a in ipairs(g.actors) do if a.live and a.class:find("PointLight", 1, true) then out[#out + 1] = a end end
        return out
    end
    local function make2(suns)
        local g = make({ look = true, suns = suns })
        g.begin(PLAY) g.frames(3)
        return g
    end
    local g = make2()
    local l = lights(g)
    eq(#l, 2)
    for _, a in ipairs(l) do
        local t = a.LightComponent.told
        eq(a.bHidden, false) eq(t.SetCastShadows[1], false) eq(t.SetIndirectLightingIntensity[1], 0)
        eq(t.SetLightingChannels[1], false) eq(t.SetLightingChannels[2], false) eq(t.SetLightingChannels[3], true)
        ok(math.abs(t.SetIntensity[1] - 3000 * 0.1 * 9) < 0.01, "a tenth of the sun, where the figure stands")
        ok(a.at.X < g.figure.at.X, "on the side the sun shines toward")
    end
    g.say("mjolnir_signal skip")
    eq(l[1].bHidden, true, "off for the walk")
    g.say("mjolnir_signal stop") eq(#lights(g), 0, "lights are taken away") clean(g, "lights")
    g = make2({ 10, 500 }) ok(math.abs(lights(g)[1].LightComponent.told.SetIntensity[1] - 450) < 0.01, "the brightest sun counts")
    g = make2({}) eq(#lights(g), 0, "no sun, no fill") eq(g.films[1].playing, true)
end

-- Every other way out, from the opening film.
local function film()
    local g = make({ look = true })
    g.begin(PLAY) g.frames(3)
    eq(g.films[1].playing, true) eq(g.alive("CINE"), 2)
    return g
end
do
    local g = film() g.say("mjolnir_signal stop") clean(g, "stopped")
    g = film() g.sync.BlamObjectIndex = 78 g.frames(1) ok(g.said("local Spartan changed")) clean(g, "another body")
    g = film() g.films[1].playing = false g.frames(1) ok(g.said("sequence interrupted")) clean(g, "an error")
    g = film() g.figure.live = false g.frames(1) ok(g.said("stand-in unavailable")) clean(g, "stand-in lost")
    -- Another map: its actors went with the old one, and FlyCam's setting is put back from the new.
    g = film()
    local old, pc = g.world, g.pc
    g.world = F.object("World two", { SpawnActor = old.SpawnActor })
    g.pc = F.object("PlayerController two", { GetWorld = function() return g.world end, Pawn = g.pawn })
    g.engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController = g.pc
    pc.live = false
    local destroyed = g.alive("CINE")
    g.frames(1)
    ok(g.said("controller changed")) eq(g.alive("CINE"), destroyed, "actors of another world are not touched")
    eq(g.bodyHide, false) eq(g.shared["MJOLNIRSignal.stage"], "")
    -- The same when no frame comes any more: the guard looks once.
    g = film()
    g.world, old = F.object("World two"), g.world
    g.guard() ok(g.said("the film was interrupted")) eq(g.bodyHide, false) eq(g.shared["MJOLNIRSignal.stage"], "")
    eq(g.alive("CINE"), 2, "not touched") ok(old)
    -- And it leaves alone a scene that went on.
    g = film() g.say("mjolnir_signal skip") g.guard() ok(g.say("mjolnir_signal status"):find("gameplay"))
end

-- Stopped while the armor loads: the late checks do nothing.
do
    local g = make({ look = true, variant = 2900 })
    g.say(PLAY) g.frames(1) g.run(1000)
    eq(g.alive("CINE"), 1) g.say("mjolnir_signal stop") clean(g, "stopped early")
    g.run() eq(#g.films, 0) eq(#g.after, 0, "no timer left")
end

-- However slow the armor is, up to the three seconds that the Armory waits for
-- each part, no film starts before the last of it is on.
for _, slow in ipairs({ { 200, 2300, 100 }, { 700, 2500, 100 }, { 700, 2900, 100 }, { 500, 2900, 2900 }, { 100, 100, 2900 }, { 50, 50, 50 } }) do
    local label = table.concat(slow, "/")
    local g = make({ look = true, helmets = true, first = slow[1], variant = slow[2], helmet = slow[3] })
    g.begin(PLAY)
    eq(g.films[1].body, "mkiv_001", label) eq(g.films[1].head, "mkiv_001", label) g.say("mjolnir_signal stop") clean(g, label)
    g = make({ look = true, helmets = true, first = slow[1], variant = slow[2], helmet = slow[3] })
    g.begin("mjolnir_signal play look=mixed")
    eq(g.films[1].body, "mkiv_001", label) eq(g.films[1].head, "og_001", label .. " helmet") ok(not g.said("without"), table.concat(g.printed))
end

-- Another tool is opened while the armor loads: FlyCam would not start over it.
do
    local OWNER = "MJOLNIR.controls.owner"
    for _, key in ipairs({ OWNER, "MJOLNIR.controls.editing" }) do
        local g = make({ look = true, controls = true })
        g.say(PLAY) g.frames(1) g.run(700)
        g.shared[key] = key == OWNER and "armory" or "1"
        g.run(6000) eq(#g.films, 0, "waits") eq(g.sent("mjolnir_camera on"), 0) eq(g.alive("CINE"), 2)
        g.shared[key] = ""
        g.run(300) eq(g.films[1].playing, true, "and goes on") eq(g.shared[OWNER], "flycam")
        g.say("mjolnir_signal stop") clean(g, "went on")
        g = make({ look = true, controls = true })
        g.say(PLAY) g.frames(1) g.run(700)
        g.shared[key] = key == OWNER and "armory" or "1"
        g.run() eq(#g.films, 0) ok(g.said("another tool is open")) eq(g.cue, "Close the active tool or leave Forge first")
        eq(g.sent("mjolnir_camera on"), 0) eq(g.shared[key], key == OWNER and "armory" or "1", "still the other tool's") clean(g, "open tool")
    end
end

-- The scene ends while a map loads and there is no controller: FlyCam's setting
-- goes back when there is one.
do
    local g = film()
    local players, slot = g.engine.GameViewport.GameInstance.LocalPlayers, nil
    slot, players[1] = players[1], nil
    g.guard() ok(g.said("the film was interrupted")) eq(g.bodyHide, true)
    g.run(7000) eq(g.bodyHide, true) eq(#g.after, 1, "one timer")
    players[1], g.flycam = slot, false     -- which FlyCam lost with the old map
    g.run(3000) eq(g.bodyHide, false) eq(#g.after, 0, "and then none")
    -- It gives up in the end, and leaves a new film's setting alone.
    g = film() players = g.engine.GameViewport.GameInstance.LocalPlayers
    slot, players[1] = players[1], nil
    g.guard() g.run() eq(#g.after, 0, "not for ever")
    g = film() players = g.engine.GameViewport.GameInstance.LocalPlayers
    slot, players[1] = players[1], nil
    g.guard() players[1] = slot
    local late = table.remove(g.after)
    g.target, g.flycam, g.pc.MyHUD.bShowHUD = g.pawn, false, true
    g.begin(PLAY) eq(g.films[4].playing, true)
    late.fn() eq(g.bodyHide, true, "the new film hides it") eq(#g.after, 0)
    g.say("mjolnir_signal stop") eq(g.bodyHide, false)
end

-- The mods are loaded again in the middle of a film.
do
    local g = film()
    local other = g.env     -- its loader; main.lua makes a new state with it
    local note = g.shared["MJOLNIRSignal.stage"]
    ok(note:find("BP_CINE_AssaultRifle", 1, true), "the rifle is noted too")
    other.dofile(FOLDER .. "main.lua")
    clean(g, "loaded again") ok(g.said("cleared"))
    -- FlyCam was loaded again as well: it answers nothing yet and knows of no
    -- camera. What the last state left shut is open again, look or no look.
    for _, line in ipairs({ PLAY, "mjolnir_signal play" }) do
        g = make({ look = line == PLAY, controls = true })
        g.begin(line) g.frames(3)
        eq(g.shared["MJOLNIR.controls.signalLive"], "1") eq(g.shared["MJOLNIR.controls.cutscene"], "1")
        eq(g.shared["MJOLNIR.controls.owner"], "flycam") ok(g.target ~= g.pawn) eq(g.pc.MyHUD.bShowHUD, false)
        g.deaf, g.flycam, g.bodyHide = true, false, false
        g.env.dofile(FOLDER .. "main.lua")
        clean(g, "both loaded again") eq(g.target, g.pawn, "first person") eq(g.pc.MyHUD.bShowHUD, true)
        for _, key in ipairs({ "signalLive", "cutscene", "owner" }) do eq(g.shared["MJOLNIR.controls." .. key], "", key) end
        g.deaf = false
        g.begin(line) eq(g.films[4].playing, true, "and it plays again") g.say("mjolnir_signal stop")
    end
    -- On the walk the view is the player's, and another tool may be open.
    g = make({ look = true, controls = true })
    g.begin(PLAY) g.frames(3) g.say("mjolnir_signal skip")
    g.shared["MJOLNIR.controls.owner"] = "chat"
    g.pc.SetViewTargetWithBlend = function() error("nothing to put back") end
    g.env.dofile(FOLDER .. "main.lua")
    clean(g, "loaded on the walk") eq(g.shared["MJOLNIR.controls.owner"], "chat") eq(g.shared["MJOLNIR.controls.signalLive"], "")
    ok(not g.said("not restored"))
    -- A name that now belongs to something else is left alone.
    g = make({ look = true, shared = { ["MJOLNIRSignal.stage"] = "Other_C /Game/Maps/BGL.BGL:PersistentLevel.BP_SpartansBipedActor_C_1" } })
    eq(g.live.live, true) eq(g.shared["MJOLNIRSignal.stage"], "")
end

-- Refusals: said at once, nothing spawned, no camera, no lobby request.
local function refused(options, line, says)
    options.look = true
    local g = make(options)
    local before = #g.actors
    local reply = g.say(line)
    ok(reply:find(says, 1, true), says .. " in: " .. reply) ok(reply:find("not started", 1, true), reply)
    eq(#g.actors, before) eq(#g.commands, 0) eq(#g.after, 0) clean(g, says)
    return g
end
refused({ noArmory = true }, PLAY, "install MJOLNIRArmory")
refused({ oldArmory = true }, PLAY, "update MJOLNIRArmory")
refused({}, 'mjolnir_signal play look="Day Watch"', 'no saved look is called "Day Watch"')
refused({}, "mjolnir_signal play look=locked", 'you own no armor in the look "Locked" (armor not owned)')
refused({}, "mjolnir_signal play look=guns", 'you own no armor in the look "Guns"')
refused({}, "mjolnir_signal play look=Night Watch", "needs quotes")
refused({}, "mjolnir_signal play amber b Watch look=Night", "needs quotes")
refused({}, 'mjolnir_signal play look="Night Watch', "close the quote")
refused({}, "mjolnir_signal play look=", "name one look")
refused({}, "mjolnir_signal play look=a look=b", "name one look")

-- Found out only on the stage: no film, everything gone, and a word on screen.
local function failed(options, says)
    options.look = true
    local g = make(options)
    g.begin(PLAY)
    ok(g.said(says), says .. " in: " .. table.concat(g.printed)) eq(#g.films, 0) eq(g.sent("mjolnir_camera on"), 0)
    eq(g.cue, "This look could not be staged") clean(g, says)
end
failed({ never = true }, "did not load")
failed({ noFigure = true }, "BP_CINE_SpartansBipedActor_C unavailable")
failed({ failOn = "BP_CINE_Spartans" }, "unavailable")
failed({ noVariant = true }, "the model has no such armor")
failed({ noPose = true }, "has no pose")

-- Without a rifle, or with a body that does not say it is the armor's, it plays.
do
    local g = make({ look = true, noRifle = true })
    g.begin(PLAY) ok(g.said("without a rifle")) eq(g.films[1].playing, true) g.say("mjolnir_signal stop") clean(g, "no rifle")
    g = make({ look = true, onlyDefault = true })
    g.begin(PLAY) eq(g.films[1].playing, true) g.say("mjolnir_signal stop") clean(g, "only a body")
    -- An Armory that says when the parts are there is believed.
    g = make({ look = true, busy = 10 })
    g.begin(PLAY) eq(g.films[1].playing, true) ok(g.asked > 10, "asked until it said so")
    -- A helmet that is not owned is left out, and said.
    g = make({ look = true })
    ok(g.begin("mjolnir_signal play look=half"):find('without helmet not owned', 1, true), "in the reply") ok(not g.said('look "Half" without | helmet not owned')) eq(g.films[1].playing, true)
    -- Locked armor with a helmet that is owned: the helmet, on what is worn.
    g = make({ look = true, helmets = true })
    g.wear(A .. "Mkiv_001")
    ok(g.begin("mjolnir_signal play look=hat"):find("without armor not owned", 1, true))
    eq(g.films[1].body, "mkiv_001") eq(g.films[1].head, "og_001")
end

-- The words of the command.
do
    local g = make({ look = true })
    local list = g.say("mjolnir_signal looks")
    ok(list:find('look="Night Watch"', 1, true)) ok(list:find('look="The Ace"', 1, true), "typed as it is shown")
    g.begin('MJOLNIR_SIGNAL Play "Look=the ace" AMBER b') ok(g.said('amber / take b / look "The "Ace""'))
    g = make({ look = true, looks = '{"schema_version":1,"looks":[]}' })
    ok(g.say("mjolnir_signal looks"):find("no saved looks", 1, true))
    g = make({ look = true, noArmory = true }) ok(g.say("mjolnir_signal looks"):find("install MJOLNIRArmory", 1, true))
    ok(g.say("mjolnir_signal"):find("look=", 1, true), "help")
end

-- Without a look nothing changed: the live body plays, shown by FlyCam.
do
    local g = make({ noArmory = true })
    g.begin("mjolnir_signal play") eq(g.alive("CINE"), 0) eq(g.films[1].actor.bound[2], g.live)
    eq(g.commands[2], "mjolnir_camera body show") eq(g.sent("mjolnir_camera body hide"), 0)
    g.frames(3) ok(g.said("default / SK_Spartans_MKIV")) g.say("mjolnir_signal stop")
    eq(g.sent("mjolnir_camera body show"), 1) clean(g, "no look")
    ok(not table.concat(g.opened):find("Armory"), "the Armory is not needed")
end
F.done("signal look")
