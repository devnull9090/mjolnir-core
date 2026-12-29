-- MJOLNIR Level Loader: team colours (docs/game_modes.md, 2.2 and 2.3)
--
-- The simulation knows every object's team, and draws it through change
-- colours that never reach Unreal. What does reach Unreal is an object's
-- model variant and, for a player's biped, the multiplayer half of its team
-- component (docs/game_modes.md 2.1). This module colours by those two:
--
-- Capture the Flag. Each team's flag is a tag of its own
-- (tools/level/build_ctf_flag.sh): objects\weapons\multiplayer\flag\flag,
-- model variant "default", is red, and flag\flag_blue, variant "blue", is
-- blue, and the CTF variant makes each stand's flag of its team's type. The
-- flag actor's mesh synchronization component names the variant
-- (GetVariantName), so a flag's colour is read off the actor, never guessed
-- from stands or incidents (every such guess had a path to the wrong colour,
-- docs/game_modes.md 2.2). The flag in first person is the enemy of the local
-- player's team: only enemies may pick a flag up.
--
-- CU5 keeps the player's armour. The two Mark V sets use the game's team
-- finishes. All sets get a team rim and brief shield hits (shields.lua).
-- CU4 still needs the native Classic override and the original Lua fallback.
-- Spawns and mesh changes drive both paths. A check every 1.5 s covers a
-- pooled actor reused without a mesh event.
--
-- Split out of main.lua, whose main chunk is at Lua's 200 locals. Nothing
-- here touches UE4SS before Teams.init, so tools/tests/test_teams.lua runs
-- the plain helpers under stock Lua.

local Teams = {}

--------------------------------------------------------------------------------
-- Plain helpers (tools/tests/test_teams.lua)
--------------------------------------------------------------------------------

--- The game types played by teams (MJOLNIRLobby's modes.lua with `teams`).
Teams.TEAM_GAMES = { ctf = true, assault = true, team_slayer = true, team_koth = true, team_oddball = true,
    team_race = true, team_rally = true, neutral_flag = true, neutral_bomb = true }

local NEUTRAL = { neutral_flag = true, neutral_bomb = true }

--- A flag lying within this of its own team's stand is at home, and is drawn
--- exactly on the stand: the flag object settles a little off it and turned
--- (Gephyrophobia). The old 4 m caught an enemy flag dropped beside a stand.
Teams.PIN_CM = 150

--- The CE runtime pack's container with the blue flag tag
--- (tools/level/build_ctf_flag.sh). On a PC without it, a CTF variant that
--- names the blue flag's object type is wiped whole by the simulation (sim
--- 0x409c40 -> 0x40a310): no flags and no captures.
Teams.BLUE_FLAG_CONTAINER = "pakchunk990-MJOLNIRFLAGB_P"

--- The native team-armour switch as main.lua last set it (loadMegaloSwitch):
--- "on", "off", or "missing" (a native DLL without it), for
--- mjolnir_level_status.
Teams.native = "missing"

local NUMBERED = { [0] = "red", [1] = "blue" }
local ENEMY = { red = "blue", blue = "red" }

--- A flag's team from its model variant: "blue" is blue, any other name (the
--- red flag's "default") is red, and nothing ("" or None, before the actor's
--- first update) is nil, never a guess. Compared case-blind, as Unreal
--- compares names: a name reads back as it was first registered.
function Teams.flagTeam(variant)
    if type(variant) ~= "string" then return nil end
    local v = variant:lower()
    if v == "" or v == "none" then return nil end
    return v == "blue" and "blue" or "red"
end

--- "red", "blue", ... from GetGameTeamString
--- ("EBlamAllegianceTeam::None|EBlamMultiplayerTeam::Red"): the multiplayer
--- half, the team a player is on in a Megalo game, where the allegiance half
--- is None for everyone. Nil for None or anything unreadable.
function Teams.parseTeam(text)
    if type(text) ~= "string" then return nil end
    local team = text:match("EBlamMultiplayerTeam::(%a+)")
    if not team or team == "None" then return nil end
    return team:lower()
end

--- The other team of a two-team game; nil for anything else.
function Teams.enemyOf(team)
    return ENEMY[team]
end

--- A stand's team as the level file gives it ("red", or 0 and 1 in older
--- files).
function Teams.standTeam(team)
    if type(team) == "string" then return team:lower() end
    return NUMBERED[team]
end

--- An Assault objective still wears the defender's colour, even when
--- the map puts its home at the attacking team's pickup.
function Teams.standsForMode(ctf, mode)
    mode = string.lower(tostring(mode))
    if NEUTRAL[mode] then
        local home = ctf[mode]
        if type(home) ~= "table" then return nil end
        return { home }
    end
    if mode == "assault" and type(ctf.assault_stands) == "table" then
        return ctf.assault_stands
    end
    return ctf.stands
end

--- The stand of `team` (the level's `ctf.stands`) within `radius` cm of `at`
--- ({ X, Y, Z } as Unreal gives a location, or { x, y, z }), or nil. Only the
--- flag's own stand counts: a red flag dropped by the blue stand is not home.
function Teams.homeStand(stands, team, at, radius)
    if type(stands) ~= "table" or not team or type(at) ~= "table" then return nil end
    local x, y, z = at.X or at[1], at.Y or at[2], at.Z or at[3]
    if not (x and y and z) then return nil end
    local reach = (radius or Teams.PIN_CM) ^ 2
    for _, s in ipairs(stands) do
        local p = type(s) == "table" and s.pos
        if type(p) == "table" and (Teams.standTeam(s.team) == team or (s.team == nil and team == "neutral")) then
            local dx, dy, dz = x - p[1], y - p[2], z - p[3]
            if dx * dx + dy * dy + dz * dz <= reach then return s end
        end
    end
    return nil
end

--- The game's Paks folder from a mod's folder: the mods live in
--- <root>\Meteorite\Binaries\<Win64 or WinGDK>\ue4ss\Mods\<mod>, the
--- containers in <root>\Meteorite\Content\Paks. Nil if the path says neither.
function Teams.paksDir(modDir)
    if type(modDir) ~= "string" then return nil end
    local at = modDir:lower():find("\\binaries\\", 1, true)
    if not at then return nil end
    return modDir:sub(1, at - 1) .. "\\Content\\Paks"
end

--- Whether the launcher's hub state (hub_state.json, decoded) mounts the
--- container `stem`: an installed mod that lists it, enabled in the active
--- profile. The launcher copies each hub container into Paks under a
--- load-order name of its own (pakchunk9NN-MJOLNIRHUB-<slug>-<j>_P), so on
--- a hub install the original name is only in this record.
function Teams.hubMounts(state, stem)
    if type(state) ~= "table" or type(state.installed) ~= "table" then return false end
    local enabled = {}
    for _, p in ipairs(type(state.profiles) == "table" and state.profiles or {}) do
        if type(p) == "table" and p.name == state.active and type(p.entries) == "table" then
            for _, e in ipairs(p.entries) do
                if type(e) == "table" and e.enabled == true and e.slug ~= nil then enabled[e.slug] = true end
            end
        end
    end
    for _, m in ipairs(state.installed) do
        if type(m) == "table" and enabled[m.slug] and type(m.containers) == "table" then
            for _, c in ipairs(m.containers) do
                if c == stem then return true end
            end
        end
    end
    return false
end

--- Whether this PC mounts the container `stem`: its stub .pak in Paks under
--- its own name (a manual install, or a build script's --install), or a hub
--- mod that carries it (hubMounts). `decode` is a JSON decoder.
function Teams.containerInstalled(stem, modDir, decode)
    local paks = Teams.paksDir(modDir)
    local f = paks and io.open(paks .. "\\" .. stem .. ".pak", "rb")
    if f then
        f:close()
        return true
    end
    local appdata = os.getenv("APPDATA")
    f = appdata and io.open(appdata .. "\\com.devnull9090.mjolnir-launcher\\hub_state.json", "rb")
    if not f then return false end
    local text = f:read("*a")
    f:close()
    local ok, state = pcall(decode, text)
    return ok and Teams.hubMounts(state, stem)
end

--------------------------------------------------------------------------------
-- In the game
--------------------------------------------------------------------------------

-- main.lua's helpers and state, from Teams.init.
local env = nil

local function Log(msg)
    if env then env.Log(msg) end
end

local MOBILITY_MOVABLE = 2
local COLLISION_NONE = 0

--- Classes by path, each looked up once a world (a lookup is ~1 ms, too
--- much for the loops) and kept while valid; false for one that did not
--- resolve, so it is not looked up again until the next world.
local Classes = {}

--- The first of `paths` that resolves.
local function classOf(paths)
    local key = paths[1]
    local known = Classes[key]
    if known == false then return nil end
    if known and known:IsValid() then return known end
    for _, path in ipairs(paths) do
        local found = env.findObject(path)
        if found then
            if path ~= key then Log("team colours: " .. key .. " is " .. path) end
            Classes[key] = found
            return found
        end
    end
    Classes[key] = false
    Log("team colours: no class " .. key)
    return nil
end

local SKELETAL = { "/Script/Engine.SkeletalMeshComponent" }
local STATIC = { "/Script/Engine.StaticMeshComponent" }
local MATERIALS = { "/Script/Engine.Default__KismetMaterialLibrary" }
local ACTOR_COMPONENT = { "/Script/Engine.ActorComponent" }
-- The two Blam synchronization components every synced actor has. Their
-- module is read off the exe's string table (the names lie among
-- BlamSynchronization's classes, beside BlamObjectActor and
-- BlamPlayerStateComponent); BlamEngine is the one other place they could be.
-- The concrete mesh component's path is certain: the skull's and the
-- Spartan's cooked packages import it by the hash of exactly that path.
local MESH_SYNC = { "/Script/BlamSynchronization.BlamMeshSynchronizationComponentBase",
    "/Script/BlamSynchronization.BlamMeshSynchronizationComponent",
    "/Script/BlamEngine.BlamMeshSynchronizationComponentBase" }
local OBJECT_SYNC = { "/Script/BlamSynchronization.BlamObjectSynchronizationComponent",
    "/Script/BlamEngine.BlamObjectSynchronizationComponent" }

--- `actor`'s components of a class (one of `paths`).
local function components(actor, paths)
    local cls = classOf(paths)
    if not cls then return {} end
    local out = {}
    for _, c in ipairs(actor:K2_GetComponentsByClass(cls) or {}) do
        if type(c) == "userdata" and c.get then c = c:get() end
        out[#out + 1] = c
    end
    return out
end

local function classNameOf(object)
    return object:GetClass():GetFName():ToString()
end

--- The model variant the simulation gave `actor`'s object, as its mesh
--- synchronization component has it (GetVariantName, exe 0x79f2210: the
--- name the mesh state's first word carries, exe 0x7a20850); nil if the
--- actor has no such component.
local function variantOf(actor)
    for _, c in ipairs(components(actor, MESH_SYNC)) do
        local ok, name = pcall(function() return c:GetVariantName():ToString() end)
        if ok and type(name) == "string" then return name end
    end
    return nil
end

--- `actor`'s tag index, object index and parent object index
--- (BlamObjectSynchronizationComponent), for the log: the two flag types
--- have different tag indices, which cross-checks the variant.
local function indicesOf(actor)
    for _, c in ipairs(components(actor, OBJECT_SYNC)) do
        local ok, tag, object, parent = pcall(function()
            return c.BlamTagDefinitionIndex, c.BlamObjectIndex, c.ParentObjectIndex
        end)
        if ok then return tag, object, parent end
    end
    return nil
end

--- The team of a unit's actor (a Spartan biped), from its team component's
--- multiplayer half; nil before the simulation has put it on one.
local function teamOf(actor)
    local ok, text = pcall(function() return actor.BlamGameTeam:GetGameTeamString():ToString() end)
    return ok and Teams.parseTeam(text) or nil
end

--- The team of the player a pawn is: the unit it drives
--- (ABlamPawn::GetBlamObjectActor, exe 0x7b0b0a0, the actor of its unit
--- datum) and that unit's team. Never the nearest biped's: in a melee, a
--- vehicle or a death that was an enemy or a corpse. Nil while the pawn has
--- no unit (dead, not spawned yet) or the unit no team.
local function pawnTeam(pawn)
    local ok, unit = pcall(function() return pawn:GetBlamObjectActor() end)
    if not (ok and unit and unit:IsValid()) then return nil end
    return teamOf(unit)
end

--- A line said once a world (`key` names it).
local Said = {}
local function sayOnce(key, msg)
    if Said[key] then return end
    Said[key] = true
    Log(msg)
end

--------------------------------------------------------------------------------
-- Capture the Flag flags
--------------------------------------------------------------------------------

--- The flag borrows the oddball's actor, since nothing ships for it
--- (tools/level/build_ctf_flag.sh): each flag that turns up is a skull, and
--- gets CE's flag mesh in its team's colours instead. The first-person one
--- is a subclass.
local SKULL_ACTOR_CLASS_PATH = "/Game/Weapons/Melee/Skull/Blueprints/BP_SkullActor.BP_SkullActor_C"
local FLAG_ACTOR_CLASS = "BP_SkullActor_C"
local FP_FLAG_ACTOR_CLASS = "BP_FP_SkullActor_C"

--- The skull's ghostly fire (BP_SkullEffect) and its whispering, which is
--- the actor's own audio component (HaloAudioTracking): removing the effect
--- alone left the whisper playing. The game makes the effect again as the
--- flag is picked up and dropped, so it is removed again then, from the
--- first-person actor too.
local SKULL_PARTS = { "BP_SkullEffect", "HaloAudioTracking" }

--- Fallback for a carrier without the HUD's Spartan grip. The HUD attaches
--- just this pole and cloth to the hand and restores this transform on drop.
--- Relative to the actor, X is forward, Y up and Z left.
local FP_FLAG = { pos = { 65, -42, -28 }, rot = { -10, -20, 60 }, scale = 0.7 }

local Flags = {
    -- Each flag actor seen, by full name (UE4SS handles to one actor never
    -- compare equal): { actor, name, fp, comp (our mesh), team (the colours
    -- it wears), home (the stand it is pinned to), waiting (a first dress
    -- still retrying) }.
    known = {},
    -- The entry pinned on each team's stand.
    homes = {},
    -- Teams whose flag the incidents say is away from home (grabbed, until
    -- it is reset, recovered or scored): never pinned meanwhile, so a flag
    -- just grabbed off its own stand is not drawn back on it. Only placement
    -- follows incidents; colours never do.
    away = {},
    -- Every skull actor the watch has seen (main.lua's track/liveIn).
    skulls = {},
    watched = false,
    sweeps = 0,
}

--- The level's `ctf` block while a CTF game runs on it. Every converted map
--- has the block, and Oddball's ball is the same skull actor: on a map that
--- offers both (TST) the ball was dressed as a flag.
function Teams.ctfLevel()
    local level = env and env.Current.level
    local ctf = type(level) == "table" and level.ctf
    if type(ctf) ~= "table" or type(ctf.flag) ~= "table" then return nil end
    local variant = string.lower(tostring(env.variant()))
    if variant ~= "ctf" and variant ~= "assault" and not NEUTRAL[variant] then return nil end
    return ctf
end

--- The flag's cloth. CE draws it from the flag tag (`weapons\flag\flag`), not
--- the weapon's model, which is only the pole and its finial: a 16 x 13-cell
--- sheet of 0.025 wu cells (1.22 x 0.99 m) hung from the pole's `flag top`
--- marker, in the team's shader (`flag_red`, `flags_blue` bitmaps), and
--- simulates it as cloth. Here it is `strips` two-sided planes on CE's
--- environment master, each showing its slice of the texture (the master's
--- BaseXform: u scale and offset), chained edge to edge out from the pole so
--- the flag can bend (Teams.clothTick waves it). The texture is the CE
--- runtime pack's (`cooked`, chunk 981, from tools/level/build_ce_runtime.sh),
--- else a PNG under the loader's folder (`textures`; tools/level/
--- ce_flag_cloth.py writes them from the player's own CE maps); without
--- either the flag has no cloth.
--- Lengths are in the flag mesh's own units (it is scaled 3.0743): `width`
--- and `height` 1.22 x 0.99 m, the attached edge at `edge` on the pole, its
--- vertical centre at `z`, just under the finial. Found by eye on Blood
--- Gulch (2026-10-24).
--- Six strips, not eight: each strip is a component move every pass, and a
--- move costs the game thread ~60 us of transform and render update
--- (docs/lua_native_audit.md). Six still read as a ripple.
--- With `wave_master` (the CE runtime pack's chunk 966, unreal/
--- MJOLNIRMaterials/Scripts/build_flag_cloth.py) the GPU waves the cloth:
--- the strips are laid out straight once and its World Position Offset bends
--- them from the material's Time, the same chain Teams.clothTick builds
--- here; Lua only hands it ClothWave while a carried flag's motion changes
--- it. Its strips' bounds are scaled by `bounds_scale`, as the wave carries
--- them off their rest places. Without that master (an older runtime pack)
--- Lua moves the strips.
local CLOTH = {
    mesh = "/Engine/BasicShapes/Plane.Plane",
    strips = 6,
    width = 39.7,
    height = 32.2,
    edge = { 0, -1.05 },
    z = 21.6,
    textures = "ctf\\flag_cloth_%s.png",
    cooked = "/Game/MJOLNIR/H2/T_flag_cloth_%s.T_flag_cloth_%s",
    master = "/Game/MJOLNIR/CE/M_CE_EnvironmentMaskedTwoSided.M_CE_EnvironmentMaskedTwoSided",
    wave_master = "/Game/MJOLNIR/Cloth/M_CE_FlagCloth.M_CE_FlagCloth",
    bounds_scale = 4,
}

--- How the cloth moves. At rest it streams out from the pole with a slow
--- ripple (`idle` radians at the free edge, `idle_rate` rad/s); carried, it
--- swings round to trail behind its motion (`swing` per second towards
--- there) and ripples harder and faster with speed, up to `run` radians and
--- `run_rate` at `fast` cm/s. A crest travels `crest` radians across the
--- sheet (0.85 a strip when it had eight).
--- Flags further than `near` cm from the local player are left as they
--- are, and so are flags not drawn in the last `seen` seconds (off screen
--- or behind a wall): every strip moved is a component move, and the
--- ripple cannot be made out from across the map.
local WAVE = { idle = 0.32, idle_rate = 3.2, run = 0.6, run_rate = 9.0, fast = 700, swing = 4.0, crest = 6.8,
    near = 5000, seen = 0.25 }

--- How long the cloth loop waits before its next pass, in ms. It ran every
--- 33 ms on every map, 30-35 ms of the game thread a second in CTF on Chill
--- Out (MJOLNIRHud hitch log, 2026-11-08). A flag that moves (carried, or
--- the one in first person) still waves 30 times a second, so its trail
--- swings round smoothly; a flag at rest ripples slowly and needs 15.
--- With flags on the map but none near and on screen, a pass only looks;
--- with no flags (no CTF or Assault game) it waits a second. With the GPU
--- master (CLOTH.wave_master) a flag waves by itself, seen or not, so the
--- loop only watches for one near that moves, every `gpu_rest` ms.
local CLOTH_MS = { moving = 33, rest = 66, unseen = 100, gpu_rest = 200, none = 1000 }

-- White enamel on a neutral pole. Also a fallback for a source install
-- without the packaged compass cloth (scripts/neutral-cloth.mjs).
local WHITE = "/Engine/EngineResources/WhiteSquareTexture.WhiteSquareTexture"

--- The cloth's material spec for `team`, or nil with neither texture, and
--- whether it is the GPU-waved master.
function Teams.clothMaterial(team)
    local base = string.format(CLOTH.cooked, team, team)
    if team == "neutral" then
        local file = env.modDir and env.modDir .. "\\neutral_cloth.png"
        local f = file and io.open(file, "rb")
        base = f and file or WHITE
        if f then f:close() end
    elseif not env.resolveMesh(base) then
        base = string.format(CLOTH.textures, team)
        local f = env.modDir and io.open(env.modDir .. "\\" .. base, "rb")
        if not f then return nil end
        f:close()
    end
    local gpu = env.resolveMesh(CLOTH.wave_master) ~= nil
    return { parent = gpu and CLOTH.wave_master or CLOTH.master, textures = { Base = base },
        scalars = { HasLightmap = 0.0, HasPrimary = 0.0, HasSecondary = 0.0, HasMicro = 0.0, HasBump = 0.0,
            HasSelfIllum = 0.0 } }, gpu
end

--- Hide the skull's own meshes, all but ours (`mine`: the flag mesh, and its
--- cloth). The game shows them again (the skull came back at the foot of the
--- flag after it was dressed), so this runs whenever the skull's parts are
--- removed.
local function hideSkull(actor, mine)
    if not mine then
        local entry = Flags.known[actor:GetFullName()]
        mine = { entry and entry.comp }
        for _, s in ipairs(entry and entry.cloth or {}) do mine[#mine + 1] = s end
    end
    env.hideAllBut(actor, mine)
end

--- Lay `entry`'s cloth strips out along the pole's bend: strip k turned
--- `angles[k]` radians about the pole from straight out, each starting
--- where the last ends, so the sheet stays whole.
--- The location and rotation layCloth hands each strip, filled in afresh
--- every time: a new pair of tables per strip, 30 times a second, made the
--- collector stop the cloth loop for 8-15 ms every 20-40 s (2026-10-24).
local STRIP_AT = { X = 0, Y = 0, Z = 0 }
local STRIP_ROT = { Pitch = 0, Yaw = 0, Roll = 90 }

local function layCloth(entry, angles)
    local w = CLOTH.width / CLOTH.strips
    local x, y = CLOTH.edge[1], CLOTH.edge[2]
    for k, strip in ipairs(entry.cloth) do
        local a = angles[k] or 0
        local dx, dy = -math.sin(a), math.cos(a)
        STRIP_AT.X, STRIP_AT.Y, STRIP_AT.Z = x + dx * w / 2, y + dy * w / 2, CLOTH.z
        STRIP_ROT.Yaw = 90 + math.deg(a)
        strip:K2_SetRelativeLocationAndRotation(STRIP_AT, STRIP_ROT, false, env.Current.emptyHit(), false)
        x, y = x + dx * w, y + dy * w
    end
end

--- ClothWave's name and the colour handed with it, made once: a new table
--- per strip each time would be garbage (STRIP_AT).
local WaveParam = { name = nil, value = { R = 0, G = 0, B = 0, A = 0 } }

local function setWaveOn(mid)
    mid:SetVectorParameterValue(WaveParam.name, WaveParam.value)
end

--- Hand `entry`'s wave (swing, amp, rate, phase offset: M_CE_FlagCloth's
--- ClothWave) to its strips' materials when it has moved enough to see, or
--- when `force`d. A set is a parameter on a material instance, not a
--- component move.
local function sendWave(entry, force)
    local wave, mids = entry.wave, entry.mids
    if not (wave and mids) then return end
    local sent = wave.sent
    if not force and sent and math.abs(sent[1] - wave.swing) < 0.02 and sent[2] == wave.amp
        and sent[3] == wave.rate and sent[4] == wave.offset then
        return
    end
    WaveParam.name = WaveParam.name or FName("ClothWave")
    local v = WaveParam.value
    v.R, v.G, v.B, v.A = wave.swing, wave.amp, wave.rate, wave.offset
    for _, mid in ipairs(mids) do pcall(setWaveOn, mid) end
    sent = sent or {}
    sent[1], sent[2], sent[3], sent[4] = wave.swing, wave.amp, wave.rate, wave.offset
    wave.sent = sent
end

--- The world's clock in seconds: the materials' Time (as main.lua's pulses
--- read it), or nil.
local Clock = { ksl = nil }
local function gameTime()
    local world = env.Current.world or env.getWorld()
    if not (world and world:IsValid()) then return nil end
    local ksl = Clock.ksl
    if not (ksl and ksl:IsValid()) then
        ksl = env.findObject("/Script/Engine.Default__KismetSystemLibrary")
        Clock.ksl = ksl
        Clock.read = ksl and ksl.GetGameTimeInSeconds
    end
    return Clock.read and Clock.read(ksl, world)
end

--- The phase offset that keeps a GPU-waved ripple going on from where it is
--- at time `t` when its rate changes from `from` to `to`: the material's
--- phase is Time * rate + offset, so the offset takes up the change instead
--- of the ripple jumping. Kept within one turn.
function Teams.clothRebase(offset, from, to, t)
    return (offset + t * (from - to)) % (2 * math.pi)
end

--- A new ripple rate for a GPU-waved flag (Teams.clothRebase).
local function setRate(wave, rate)
    if wave.rate == rate then return end
    local t = gameTime()
    if t then wave.offset = Teams.clothRebase(wave.offset, wave.rate, rate, t) end
    wave.rate = rate
end

--- Hang the cloth on `comp` (an entry's flag mesh) in `team`'s colours, or
--- recolour the one already there. Returns the strips, or nil without the
--- texture (said once).
local function attachCloth(world, entry, comp, team)
    local material, gpu = Teams.clothMaterial(team)
    if not material then
        sayOnce("nocloth", "CTF: no " .. string.format(CLOTH.textures, team)
            .. " in the loader's folder: flags have no cloth (tools/level/ce_flag_cloth.py)")
        return nil
    end
    local strips = entry.cloth
    if not (strips and strips[1] and strips[1]:IsValid()) then
        local plane = env.resolveMesh(CLOTH.mesh)
        if not plane then return nil end
        strips = {}
        for _ = 1, CLOTH.strips do
            local s = entry.actor:AddComponentByClass(classOf(STATIC), false, {
                Rotation = { X = 0, Y = 0, Z = 0, W = 1 },
                Translation = { X = 0, Y = 0, Z = 0 },
                Scale3D = { X = 1, Y = 1, Z = 1 },
            }, false)
            if not (s and s:IsValid()) then return nil end
            s.Mobility = MOBILITY_MOVABLE
            s:SetStaticMesh(plane)
            s:SetCollisionEnabled(COLLISION_NONE)
            s:SetCastShadow(false)
            -- CU5 sometimes hides only the carrier's world pole on a
            -- guest. Each cloth strip needs its own visibility rule or a
            -- second banner can swing into the first-person camera.
            if not entry.fp then s:SetOwnerNoSee(true) end
            s:K2_AttachToComponent(comp, FName("None"), 0, 0, 0, false)
            -- The plane is 100 units square: one strip's width, the height.
            s:SetRelativeScale3D({ X = CLOTH.width / CLOTH.strips / 100, Y = CLOTH.height / 100, Z = 1 })
            strips[#strips + 1] = s
        end
        entry.cloth = strips
        entry.wave = { t = 0, swing = 0 }
        layCloth(entry, {})
    end
    local wave = entry.wave
    wave.gpu = gpu
    if gpu and not wave.rate then
        -- At rest, each flag at its own phase: two in view don't ripple in step.
        wave.amp, wave.rate, wave.offset = WAVE.idle, WAVE.idle_rate, math.random() * 2 * math.pi
    end
    local mids = {}
    for k, s in ipairs(strips) do
        env.applyMaterials(s, { material }, world, "flag_cloth_" .. team)
        pcall(function()
            local mid = s:GetMaterial(0)
            mid:SetVectorParameterValue(FName("BaseXform"),
                { R = 1 / CLOTH.strips, G = 1, B = (k - 1) / CLOTH.strips, A = 0 })
            mids[#mids + 1] = mid
        end)
        if gpu then pcall(function() s:SetBoundsScale(CLOTH.bounds_scale) end) end
        s:SetHiddenInGame(false, false)
        s:SetVisibility(true, false)
    end
    entry.mids = gpu and mids or nil
    if gpu then sendWave(entry, true) end
    return strips
end

--- The shortest turn from angle `a` to `b`, in radians.
local function turn(a, b)
    return (b - a + math.pi) % (2 * math.pi) - math.pi
end

--- World flags trail freely. On the local hand a full turn can wrap the
--- cloth across the reticle and leave it there after a strafe. Keep the
--- ripple, limit the deflection and let it settle as the carrier stops.
function Teams.clothSwing(swing, firstPerson, vx, vy, yaw, dt)
    local lx = -vx * math.cos(yaw) - vy * math.sin(yaw)
    if firstPerson then
        local want = 0.18 * math.max(-1, math.min(1, -lx / WAVE.fast))
        return swing + (want - swing) * math.min(1, dt * WAVE.swing)
    end
    local ly = vx * math.sin(yaw) - vy * math.cos(yaw)
    local want = math.atan(-lx, ly)
    return swing + turn(swing, want) * math.min(1, dt * WAVE.swing)
end

--- Whether `strip` was drawn in the last WAVE.seen seconds (a pcall
--- target, so the check makes no closure a pass).
local function wasDrawn(strip)
    return strip:WasRecentlyRendered(WAVE.seen)
end

--- Whether a flag's cloth is on screen: either end of the sheet drawn
--- lately (the caller has checked that the first strip is valid). Without
--- the engine's answer (the call failed on a valid strip: said once a
--- world) every flag counts as drawn, as before the check.
local DrawnCheck = { works = true }
local function clothDrawn(strips)
    if not DrawnCheck.works then return true end
    local ok, seen = pcall(wasDrawn, strips[1])
    local last = strips[#strips]
    if ok and not seen and last ~= strips[1] and last:IsValid() then ok, seen = pcall(wasDrawn, last) end
    if ok then return seen == true end
    DrawnCheck.works = false
    Log("CTF: WasRecentlyRendered failed (" .. tostring(seen) .. "): flag cloth waves on screen or not")
    return true
end

--- A score or side swap can put the stand straight through the camera.
--- Hide only our pinned pole and cloth, locally. Check the camera at the
--- moving cloth rate near a stand, with a little margin on the way out.
function Teams.standView(entry, pawn, me)
    local pole = entry.comp
    if not (pole and pole:IsValid()) then return false end
    local pos = entry.home and entry.home.pos
    local near = me and pos and (me.X-pos[1])^2 + (me.Y-pos[2])^2 < 300^2
        and math.abs(me.Z-pos[3]) < 400
    local hide = false
    if near then
        local pc = pawn:GetController()
        local camera = pc and pc:IsValid() and pc.PlayerCameraManager
        if camera and camera:IsValid() then
            local eye, at = camera:GetCameraLocation(), pole:K2_GetComponentLocation()
            local radius = entry.atEye and 50 or 35
            hide = (eye.X-at.X)^2 + (eye.Y-at.Y)^2 < radius^2 and math.abs(eye.Z-at.Z) < 200
        end
    end
    if hide ~= (entry.atEye or false) then
        pole:SetHiddenInGame(hide, true)
        entry.atEye = hide
    end
    return near
end

--- Wave every dressed flag's cloth (MJOLNIRLevelLoader's flag cloth loop).
--- Each flag's speed comes from its actor's travel since the last pass,
--- turned into the flag mesh's own frame, so a carried flag streams out
--- behind its carrier whichever way they face. Returns how long the loop
--- waits before the next pass (CLOTH_MS), in ms.
function Teams.clothTick()
    if not (env and Teams.ctfLevel()) then return CLOTH_MS.none end
    local now = os.clock()
    local pawn = env.getPawn()
    local me = pawn and pawn:IsValid() and pawn:K2_GetActorLocation()
    local wait, gpu = CLOTH_MS.unseen, false
    for _, home in pairs(Flags.homes) do
        if Teams.standView(home, pawn, me) then wait = CLOTH_MS.moving end
    end
    for _, entry in pairs(Flags.known) do
        local strips, comp = entry.cloth, entry.comp
        local at = strips and strips[1] and comp and entry.actor:IsValid() and comp:IsValid() and strips[1]:IsValid()
            and entry.actor:K2_GetActorLocation()
        local near = at and (entry.fp or not me
            or (at.X - me.X) ^ 2 + (at.Y - me.Y) ^ 2 + (at.Z - me.Z) ^ 2 < WAVE.near * WAVE.near)
        gpu = gpu or (entry.wave ~= nil and entry.wave.gpu == true)
        -- The flag in first person too: held, it is drawn before the camera;
        -- after a score or a drop its actor lingers at the origin for ~35 s,
        -- unseen, and is not waved (CHL, 2026-11-08). The GPU waves a flag
        -- whether it is seen or not: there the check would only cost.
        if near and (entry.wave.gpu or clothDrawn(strips)) then
            local wave = entry.wave
            -- Up to a quarter second: the GPU rest pace is 200 ms.
            local dt = math.min(0.25, math.max(0.001, now - (wave.at or now - 0.033)))
            wave.at = now
            local vx, vy = 0, 0
            if wave.x then vx, vy = (at.X - wave.x) / dt, (at.Y - wave.y) / dt end
            wave.x, wave.y = at.X, at.Y
            local speed = math.sqrt(vx * vx + vy * vy)
            local f = math.min(1, speed / WAVE.fast)
            -- The GPU waves a flag at rest by itself (CLOTH.wave_master):
            -- only a moving one needs the loop at 30 Hz, for its trail.
            if speed > 60 or (entry.fp and not wave.gpu) then
                wait = CLOTH_MS.moving
            elseif wait > CLOTH_MS.rest and not wave.gpu then
                wait = CLOTH_MS.rest
            end
            if speed > 60 or (entry.fp and math.abs(wave.swing) > 0.001) then
                -- The way the flag trails, in the mesh's frame, where 0 is
                -- straight out along +Y.
                local yaw = math.rad(comp:K2_GetComponentRotation().Yaw)
                wave.swing = Teams.clothSwing(wave.swing, entry.fp, vx, vy, yaw, dt)
            end
            if wave.gpu then
                -- Ripple and rate in quarter steps of speed, so a carrier's
                -- every stride is not a new rate; sendWave hands over only
                -- what changed.
                local q = math.floor(f * 4 + 0.5) / 4
                wave.amp = WAVE.idle + (WAVE.run - WAVE.idle) * q
                setRate(wave, WAVE.idle_rate + (WAVE.run_rate - WAVE.idle_rate) * q)
                sendWave(entry)
            else
                local amp = WAVE.idle + (WAVE.run - WAVE.idle) * f
                wave.t = wave.t + dt * (WAVE.idle_rate + (WAVE.run_rate - WAVE.idle_rate) * f)
                wave.angles = wave.angles or {}
                local angles, n = wave.angles, CLOTH.strips
                for k = 1, n do
                    angles[k] = wave.swing + amp * (k / n) * math.sin(wave.t - k * WAVE.crest / n)
                end
                layCloth(entry, angles)
            end
        elseif entry.wave then
            -- Out of sight: start its speed afresh when it comes back.
            entry.wave.x = nil
        end
    end
    if gpu and wait == CLOTH_MS.unseen then wait = CLOTH_MS.gpu_rest end
    return wait
end

local function quenchSkull(actor)
    hideSkull(actor)
    for _, c in ipairs(components(actor, ACTOR_COMPONENT)) do
        pcall(function()
            local name = c:GetFullName()
            for _, part in ipairs(SKULL_PARTS) do
                if name:find(part, 1, true) then
                    c:Deactivate()
                    c:K2_DestroyComponent(c)
                end
            end
        end)
    end
end

-- Maps already in circulation name the same atlas for bright metal and
-- the handle. Light those two surfaces where the flag is now, including
-- the carrier's fill light. Leave the team enamel and custom flags alone.
local POLE_LIT = "/Game/MJOLNIR/CETrial/M_CE_PropLit.M_CE_PropLit"
local POLE_ATLAS = "/Game/MJOLNIR/CE/CTF/T_flag.T_flag"
function Teams.flagMaterials(flag, team)
    local list = type(flag.materials) == "table" and flag.materials[team]
    if team == "neutral" and not list and type(flag.materials) == "table" then
        local red = flag.materials.red
        if type(red) == "table" and type(red[1]) == "table" then
            list = { { parent = red[1].parent, textures = { Base = WHITE }, scalars = red[1].scalars }, red[2], red[3] }
        end
    end
    if flag.mesh ~= "/Game/MJOLNIR/CTF/SM_CE_Flag.SM_CE_Flag" or type(list) ~= "table"
        or #list ~= 3 then return list end
    for i = 2, 3 do
        local spec = list[i]
        if type(spec) ~= "table" or not spec.textures or spec.textures.Base ~= POLE_ATLAS then return list end
    end
    if not env.resolveMesh(POLE_LIT) then return list end
    return {
        list[1],
        { parent = POLE_LIT, textures = list[2].textures,
            scalars = { AlbedoGain = 1.22, Metallic = 0.78, Roughness = 0.31 } },
        { parent = POLE_LIT, textures = list[3].textures,
            scalars = { AlbedoGain = 0.52, Metallic = 0.35, Roughness = 0.51 } },
    }
end

--- Put CE's flag mesh on a skull actor, at `pos` (cm), `rot` (pitch, yaw,
--- roll) and `scale` relative to it, in `team`'s colours. The skull's own
--- meshes go (quenchSkull hides them, now and whenever the game shows them
--- again); the actor, which follows the flag, stays.
local function attachFlagMesh(world, entry, ctf, team, pos, rot, scale)
    local flag, actor = ctf.flag, entry.actor
    local mesh = env.resolveMesh(flag.mesh)
    if not mesh then error("mesh not found: " .. tostring(flag.mesh)) end
    local comp = actor:AddComponentByClass(classOf(STATIC), false, {
        Rotation = { X = 0, Y = 0, Z = 0, W = 1 },
        Translation = { X = 0, Y = 0, Z = 0 },
        Scale3D = { X = 1, Y = 1, Z = 1 },
    }, false)
    if not (comp and comp:IsValid()) then error("no mesh component") end
    comp.Mobility = MOBILITY_MOVABLE
    comp:SetStaticMesh(mesh)
    comp:SetCollisionEnabled(COLLISION_NONE)
    if not entry.fp then comp:SetOwnerNoSee(true) end
    comp:K2_SetRelativeLocationAndRotation({ X = pos[1], Y = pos[2], Z = pos[3] },
        { Pitch = rot[1], Yaw = rot[2], Roll = rot[3] }, false, env.Current.emptyHit(), false)
    comp:SetRelativeScale3D({ X = scale, Y = scale, Z = scale })
    entry.cloth = nil
    local keep = { comp }
    for _, s in ipairs(attachCloth(world, entry, comp, team) or {}) do keep[#keep + 1] = s end
    hideSkull(actor, keep)
    local materials = Teams.flagMaterials(flag, team)
    local applied, failed = env.applyMaterials(comp, materials, world, "flag_" .. team)
    Log(string.format("CTF: %s flag dressed%s (%d material(s), %d failed)", team,
        entry.fp and " in first person" or "", applied, failed))
    return comp
end

--- Take `entry` off every stand it is recorded on.
local function release(entry)
    for team, home in pairs(Flags.homes) do
        if home == entry then Flags.homes[team] = nil end
    end
end

--- Picked up (or no longer by its stand), a flag follows its actor again.
local function unpin(entry, flag)
    release(entry)
    local was = entry.home
    entry.home = nil
    local comp = entry.comp
    if not (was and comp and comp:IsValid()) then return end
    if entry.atEye then Teams.standView(entry) end
    local p = type(flag) == "table" and flag.pos or { 0, 0, 0 }
    comp:SetAbsolute(false, false, false)
    comp:K2_SetRelativeLocationAndRotation({ X = p[1], Y = p[2], Z = p[3] },
        { Pitch = 0, Yaw = 0, Roll = 0 }, false, env.Current.emptyHit(), false)
end

--- A flag at home is drawn exactly on its stand, facing the stand's way.
local function pin(entry, flag, stand)
    local other = Flags.homes[entry.team]
    if other and other ~= entry then unpin(other, flag) end
    release(entry)
    local p, yaw = flag.pos or { 0, 0, 0 }, math.rad(stand.yaw or 0)
    entry.comp:SetAbsolute(true, true, false)
    entry.comp:K2_SetWorldLocationAndRotation({
        X = stand.pos[1] + p[1] * math.cos(yaw) - p[2] * math.sin(yaw),
        Y = stand.pos[2] + p[1] * math.sin(yaw) + p[2] * math.cos(yaw),
        Z = stand.pos[3] + p[3],
    }, { Pitch = 0, Yaw = stand.yaw or 0, Roll = 0 }, false, env.Current.emptyHit(), false)
    entry.home = stand
    Flags.homes[entry.team] = entry
    local pawn = env.getPawn()
    Teams.standView(entry, pawn, pawn and pawn:IsValid() and pawn:K2_GetActorLocation())
end

--- Whether a flag hangs off another actor (a carrier).
local function attached(actor)
    local ok, parent = pcall(function() return actor:GetAttachParentActor() end)
    return ok and parent ~= nil and parent:IsValid()
end

--- Pin a world flag that lies by its own team's stand, loose and with its
--- team's flag not away; let any other follow its actor.
local function placeFlag(entry, ctf)
    local comp = entry.comp
    if entry.fp or not (comp and comp:IsValid()) then return end
    local stand = nil
    if not Flags.away[entry.team] and not attached(entry.actor) then
        local homes = Teams.standsForMode(ctf, env.variant())
        stand = Teams.homeStand(homes, entry.team, entry.actor:K2_GetActorLocation(), Teams.PIN_CM)
    end
    if stand and entry.home ~= stand then
        pin(entry, ctf.flag, stand)
    elseif not stand and entry.home then
        unpin(entry, ctf.flag)
    end
end

--- The team a flag actor's colours should be, and what it was read from:
--- a world flag's model variant; for the flag in first person, the enemy of
--- the local player's team.
local function flagTeamOf(entry)
    local mode = string.lower(tostring(env.variant()))
    if NEUTRAL[mode] then return "neutral", mode end
    if entry.fp then
        local pawn = env.getPawn()
        local own = pawn and pawnTeam(pawn)
        return Teams.enemyOf(own), own
    end
    local variant = variantOf(entry.actor)
    return Teams.flagTeam(variant), variant
end

--- What the user's test reads: the variant beside the tag index, which
--- differs between the two flag types.
local function describe(entry, team, read)
    if entry.fp then
        return string.format("CTF: %s: first-person flag is %s (the local player is on %s; its own variant %q)",
            entry.name, team, tostring(read), tostring(variantOf(entry.actor)))
    end
    local tag, object, parent = indicesOf(entry.actor)
    return string.format("CTF: %s: variant %q, tag index %s, object %s, parent %s: %s",
        entry.name, tostring(read), tostring(tag), tostring(object), tostring(parent), team)
end

--- Dress a flag actor in its team's colours, or recolour it if its team
--- reads differently now (an actor the game reused), and place it. `tries`
--- (a first dress) retries every 100 ms while the team cannot be read yet:
--- a world flag's variant arrives with its first update, normally within
--- the 50 ms the watch waits; the local player's team after their spawn.
--- After 2 s the flag is left as the skull it is drawn by, and logged,
--- rather than given a guessed colour; the sweep reads it again. The skull
--- is put out only once the flag mesh is on, so a flag whose team cannot be
--- read is still seen and carried.
local function dress(entry, tries)
    local actor = entry.actor
    if not actor:IsValid() then return end
    local ctf, world = Teams.ctfLevel(), env.getWorld()
    if not (ctf and world) then return end
    local team, read = flagTeamOf(entry)
    if not team then
        if tries and tries < 20 then
            entry.waiting = true
            ExecuteInGameThreadWithDelay(100, function()
                local ok, err = pcall(dress, entry, tries + 1)
                if not ok then
                    entry.waiting = false
                    Log("CTF flag: " .. tostring(err))
                end
            end)
            return
        end
        entry.waiting = false
        if not entry.unreadSaid then
            entry.unreadSaid = true
            if entry.fp then
                Log(string.format("CTF: %s: the local player's team cannot be read (%s); the flag in first person waits",
                    entry.name, tostring(read)))
            else
                local tag, object = indicesOf(actor)
                Log(string.format("CTF: %s: no model variant after 2 s (%q, tag index %s, object %s); left as the skull",
                    entry.name, tostring(read), tostring(tag), tostring(object)))
            end
        end
        return
    end
    entry.waiting = false
    local comp = entry.comp
    if not (comp and comp:IsValid()) then
        local f = entry.fp and FP_FLAG or { pos = ctf.flag.pos or { 0, 0, 0 }, rot = { 0, 0, 0 }, scale = ctf.flag.scale or 1.0 }
        release(entry)
        entry.home, entry.atEye = nil, nil
        entry.comp = attachFlagMesh(world, entry, ctf, team, f.pos, f.rot, f.scale)
        entry.team = team
        pcall(quenchSkull, actor)
        Log(describe(entry, team, read))
    elseif entry.team ~= team then
        env.applyMaterials(comp, Teams.flagMaterials(ctf.flag, team), world, "flag_" .. team)
        attachCloth(world, entry, comp, team)
        Log(describe(entry, team, read) .. " (was " .. tostring(entry.team) .. ": recoloured)")
        release(entry)
        entry.team = team
    end
    placeFlag(entry, ctf)
end

local function forget(key, entry)
    release(entry)
    Flags.known[key] = nil
end

--- Whether `entry` wears its flag mesh, so its skull may be put out.
local function dressed(entry)
    return entry ~= nil and entry.comp ~= nil and entry.comp:IsValid()
end

--- Take in a flag actor not known yet, and quench a dressed one's skull.
local function handleSkull(actor)
    if not actor:IsValid() then return end
    local key = actor:GetFullName()
    local entry = Flags.known[key]
    -- A name the game used again (a new actor where a destroyed one was) is
    -- a new flag; the comp check in dress re-dresses a reused one.
    if entry and entry.actor:IsValid() then
        if dressed(entry) then pcall(quenchSkull, actor) end
        return
    end
    if entry then release(entry) end
    local class = classNameOf(actor)
    if class ~= FLAG_ACTOR_CLASS and class ~= FP_FLAG_ACTOR_CLASS then return end
    entry = { actor = actor, name = key:match("([^%.:]+)$") or key, fp = class == FP_FLAG_ACTOR_CLASS }
    Flags.known[key] = entry
    dress(entry, 0)
end

--- Every skull actor the game makes from now on (a flag made, and maybe
--- picked up or dropped, and the first-person one) is handled as it
--- appears, once its components exist. A FindAllOf covers those made
--- before, once, as the watch is armed.
local function watchSkulls()
    if Flags.watched or not env.mayArm("skulls") then return end
    Flags.watched = pcall(NotifyOnNewObject, SKULL_ACTOR_CLASS_PATH, function(actor)
        env.track(Flags.skulls, actor)
        ExecuteInGameThreadWithDelay(50, function()
            if not Teams.ctfLevel() then return end
            local ok, err = pcall(handleSkull, actor)
            if not ok then Log("CTF flag: " .. tostring(err)) end
        end)
        -- The effect and its sound start a little after the actor.
        for _, ms in ipairs({ 500, 2000 }) do
            ExecuteInGameThreadWithDelay(ms, function()
                if Teams.ctfLevel() and actor:IsValid() and dressed(Flags.known[actor:GetFullName()]) then
                    pcall(quenchSkull, actor)
                end
            end)
        end
    end)
    if Flags.watched then
        for _, actor in ipairs(FindAllOf(FLAG_ACTOR_CLASS) or {}) do env.track(Flags.skulls, actor) end
        Log("CTF: watching for flag actors")
    end
end

--- Each known flag: quenched (the skull's effect comes back as a flag changes
--- hands), its team read again and repaired, its place checked.
local function refreshFlags()
    for key, entry in pairs(Flags.known) do
        if not entry.actor:IsValid() then
            forget(key, entry)
        else
            if dressed(entry) then pcall(quenchSkull, entry.actor) end
            if not entry.waiting then
                local ok, err = pcall(dress, entry)
                if not ok then Log("CTF flag: " .. tostring(err)) end
            end
        end
    end
end

--- MJOLNIRLevelLoader's 1.5 s loop on a CTF level: arms the watch, and every
--- other pass takes in any skull the watch's own handling missed and
--- refreshes every flag. The sweep was a FindAllOf once: at 0.3 s, twice a
--- pass, the game stuttered, and at 3 s it still cost a 20 ms frame.
function Teams.flagTick()
    if not (env and env.Current.furnished and Teams.ctfLevel()) then return end
    watchSkulls()
    Flags.sweeps = Flags.sweeps + 1
    if Flags.sweeps % 2 == 0 then return end
    for _, actor in ipairs(env.liveIn(Flags.skulls)) do
        local ok, err = pcall(handleSkull, actor)
        if not ok then Log("CTF flag: " .. tostring(err)) end
    end
    refreshFlags()
end

--- A new round resets in place, on the same world: every flag is made again
--- at its stand.
local function roundReset()
    local flag = Teams.ctfLevel() and Teams.ctfLevel().flag
    for _, entry in pairs(Flags.known) do
        if entry.home then pcall(unpin, entry, flag) end
    end
    Flags.homes, Flags.away = {}, {}
end

--- An incident, as the loader plays it (main.lua's playEvent). A flag's
--- incident carries the flag's team as its value (CTF's TEAM_INDEX, 0 red,
--- 1 blue): a grab takes that team's flag off its stand at once, and any
--- flag incident is the cue to look at the flags again 200 ms on. `round_over`
--- starts the next round.
function Teams.onIncident(name, value)
    if type(name) ~= "string" then return end
    if name == "round_over" then
        roundReset()
        return
    end
    if name == "bomb_planted" and env and env.variant and env.variant() == "neutral_bomb" then
        name = "flag_scored"
    end
    if not name:find("^flag_") or not Teams.ctfLevel() then return end
    local team = NEUTRAL[string.lower(tostring(env.variant()))] and "neutral" or NUMBERED[value]
    if team and name == "flag_grabbed" then
        Flags.away[team] = true
        local home = Flags.homes[team]
        if home then pcall(unpin, home, Teams.ctfLevel().flag) end
    elseif team and (name == "flag_reset" or name == "flag_recovered" or name == "flag_scored") then
        Flags.away[team] = nil
    end
    ExecuteInGameThreadWithDelay(200, function()
        if Teams.ctfLevel() then refreshFlags() end
    end)
end

--- Whether this PC has the blue flag's container (asked once a session).
function Teams.blueFlagInstalled()
    if Teams.blueFlag == nil then
        local ok, found = pcall(Teams.containerInstalled, Teams.BLUE_FLAG_CONTAINER, env and env.modDir, env and env.decode)
        Teams.blueFlag = ok and found == true
    end
    return Teams.blueFlag
end

--------------------------------------------------------------------------------
-- Team armour
--------------------------------------------------------------------------------

--- The Spartan's Mk V Classic armour material has one colour (`Armor
--- Color`, Master Chief's olive) whatever team the simulation puts the
--- player on, though the biped's team component knows it.
local ARMOR = {
    red = { R = 1.0, G = 0.0, B = 0.0, A = 1 },
    blue = { R = 0.03, G = 0.15, B = 1.0, A = 1 },
}
-- The colour the armour shows is `Armor Color` with association 0 (a layer
-- parameter, EMaterialParameterAssociation::LayerParameter) at index 0,
-- which only the by-info setter reaches: the plain setter writes index -1,
-- which this layered material never reads, and changed nothing on screen.
-- Found by giving each association and index its own colour (2026-10-01).
-- Made in init: an FName needs UE4SS.
local ARMOR_COLOR = nil

local SPARTAN_CLASS_PATH = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C"
local PAWN_CLASS_PATH = "/Game/Blueprints/BP_MeteoritePawn.BP_MeteoritePawn_C"

--- The game's own events, all Blueprint functions with bytecode of their
--- own (`mjolnir ue disasm`: each stores its parameters and enters the
--- ubergraph). A hook on a native function with parameters crashed UE4SS;
--- these are safe. Each fires once a spawn or a mesh apply.
local HOOKS = {
    -- An actor starts standing for a biped: a spawn, or a pooled actor
    -- reused (exe 0x7a19690), which raises no mesh event when the armour is
    -- the same.
    { SPARTAN_CLASS_PATH .. ":BP_OnGameplayStart", "start" },
    -- The mesh synchronization has applied meshes and materials (raised
    -- last, exe 0x7a26040). The node keeps the Elite Blueprint's name it was
    -- copied from.
    { SPARTAN_CLASS_PATH .. ":BndEvt__BP_EliteBipedActor_BlamMeshSynchronization_K2Node_ComponentBoundEvent_4_OnRegionsChanged__DelegateSignature", "biped" },
    -- The same for the local player's own arms and legs.
    { PAWN_CLASS_PATH .. ":BndEvt__BP_MeteoritePawn_ArmsMeshSynchronizationComponent_K2Node_ComponentBoundEvent_1_OnRegionsChanged__DelegateSignature", "pawn" },
    { PAWN_CLASS_PATH .. ":BndEvt__BP_MeteoritePawn_LegsMeshSynchronizationComponent_K2Node_ComponentBoundEvent_0_OnRegionsChanged__DelegateSignature", "pawn" },
}

-- The Spartan's hit handler supplies the shield damage in the same units
-- as vitality. Its later Async_ShieldDamage event only has a hit counter.
local CU5_HOOKS = {
    { SPARTAN_CLASS_PATH .. ":HandleShieldDamage", "hit" },
    { SPARTAN_CLASS_PATH .. ":Async_ShieldDepleted", "break" },
    { SPARTAN_CLASS_PATH .. ":BndEvt__MasteryArmor_CamoChanged", "camo" },
    { SPARTAN_CLASS_PATH .. ":HandleDeath", "dead" },
    { SPARTAN_CLASS_PATH .. ":BP_OnGameplayEnd", "end" },
}
for _, hook in ipairs(HOOKS) do CU5_HOOKS[#CU5_HOOKS + 1] = hook end
local shields

local function shieldGame()
    local level = env and env.Current.level
    if not (Teams.cu5 and shields and type(level) == "table" and level.multiplayer == true) then return false end
    local mode = env.variant()
    return mode ~= nil and mode ~= "forge" and mode ~= "theater"
end

--- Each mesh component's class names its role, the same whatever armour
--- the simulation chose, and the role names the Mk V mesh; `armor` roles
--- also take the team colour. The shields keep their own material (an empty
--- or camo shell, the same for every armour).
local MKV = "/Game/Characters/Spartans/MkV_Classic/"
local MKV_FP = "/Game/Characters/SpartansFP/MkV_Classic/"
local MKV_ARMOR = MKV .. "Materials/MI_Spartans_MkV_Classic.MI_Spartans_MkV_Classic"
local BIPED_ROLES = {
    BPC_SkeletalMesh_C = { mesh = MKV .. "Mesh/SK_Spartans_MkV_Classic.SK_Spartans_MkV_Classic", armor = true },
    BPC_TranslucentSkeletalMesh_C = { mesh = MKV .. "Mesh/SK_Spartans_MkV_Classic_Shield.SK_Spartans_MkV_Classic_Shield" },
}
-- The local player's own view: first-person arms and their shield, the legs
-- seen looking down and their shield, and the body that casts its shadow.
local PAWN_ROLES = {
    BPC_FP_SkeletalMesh_C = { mesh = MKV_FP .. "Mesh/SK_SpartansFP_MkV_Classic.SK_SpartansFP_MkV_Classic", armor = true },
    BPC_FP_TranslucentSkeletalMesh_C = { mesh = MKV_FP .. "Mesh/SK_SpartansFP_MkV_Classic_Shield.SK_SpartansFP_MkV_Classic_Shield" },
    BPC_PAWN_SkeletalMesh_C = { mesh = MKV .. "Mesh/SK_Spartans_MkV_Classic_Legs.SK_Spartans_MkV_Classic_Legs", armor = true },
    BPC_FP_ShadowSkeletalMesh_C = {
        mesh = MKV .. "Mesh/SK_Spartans_MkV_Classic_NonNanite_Shadow.SK_Spartans_MkV_Classic_NonNanite_Shadow",
        armor = true,
    },
    BPC_TranslucentSkeletalMesh_C = { mesh = MKV .. "Mesh/SK_Spartans_MkV_Classic_ShieldLegs.SK_Spartans_MkV_Classic_ShieldLegs" },
}
--- The static plates and helmet. Only the CU4 Classic fallback hides them.
local PLATES = { BPC_StaticMesh_C = true, BPC_FP_StaticMesh_C = true, BPC_PAWN_StaticMesh_C = true }

local Armor = {
    -- Bipeds and pawns seen, by full name: { actor, pawn, team (the colour
    -- it wears), body (its armour mesh), pending }.
    records = {},
    -- Hook path -> the function hooked (hooked again once it is gone;
    -- never removed).
    hooks = {},
    -- Components hidden here, by full name: only these are ever shown again
    -- (the shadow body is hidden by the game and must stay so).
    hidden = {},
    seeded = false,
}

--- A skeletal mesh component's mesh, through its getter. The `SkeletalMesh`
--- property is UE 5.1's deprecated mirror of `SkinnedAsset` (both are in the
--- game's reflection), which a mesh set at run time need not update: read
--- alone, every armour mesh could come back empty and nothing be dressed.
local function meshOf(c)
    for _, read in ipairs({
        function() return c:GetSkeletalMeshAsset() end,
        function() return c.SkinnedAsset end,
        function() return c.SkeletalMesh end,
    }) do
        local ok, mesh = pcall(read)
        if ok and mesh and mesh:IsValid() then return mesh end
    end
    return nil
end

--- Lone Wolf's and Spartan's cloth and MkIV's thighs: second meshes of a
--- role, which no Mk V has.
local function extraPart(meshName)
    return meshName:find("_Cloth", 1, true) ~= nil or meshName:find("Thigh", 1, true) ~= nil
end

local function hidePart(c)
    c:SetHiddenInGame(true, false)
    c:SetVisibility(false, false)
    Armor.hidden[c:GetFullName()] = true
end

local function showPart(c)
    local key = c:GetFullName()
    if not Armor.hidden[key] then return end
    Armor.hidden[key] = nil
    c:SetHiddenInGame(false, false)
    c:SetVisibility(true, false)
end

--- Dress `actor`'s Spartan meshes (`roles`) for a team: the main mesh of each
--- role in Mk V Classic, swapped when the simulation chose another armour;
--- any second mesh of a role, and the plain-class MkIV thighs, hidden; every
--- plate and helmet hidden; the armour tinted `color` on an MJOLNIR instance
--- of the Mk V material. The biped's own plain `body` component is the
--- animation leader, never drawn, and never touched; nor is a component
--- with no mesh. Returns how many armour meshes were tinted, the first
--- foreign mesh swapped (nil if none), and the first armour mesh.
local function dressMeshes(actor, roles, color)
    local kept, armour, swapped = {}, {}, nil
    for _, c in ipairs(components(actor, SKELETAL)) do
        local cls = classNameOf(c)
        local current = meshOf(c)
        local meshName = current and current:GetFName():ToString() or ""
        local role = meshName ~= "" and roles[cls] or nil
        if role and not kept[cls] and not extraPart(meshName) then
            kept[cls] = true
            local mk5 = env.resolveMesh(role.mesh)
            if mk5 then
                if not (current and current:IsValid() and current:GetFullName() == mk5:GetFullName()) then
                    c:SetSkeletalMeshAsset(mk5)
                    swapped = swapped or meshName
                end
                showPart(c)
                if role.armor then armour[#armour + 1] = c end
            end
        elseif role or (cls == "SkeletalMeshComponent" and meshName:find("Thigh", 1, true)) then
            hidePart(c)
        end
    end
    for _, c in ipairs(components(actor, STATIC)) do
        if PLATES[classNameOf(c)] then hidePart(c) end
    end
    local base = #armour > 0 and env.resolveMesh(MKV_ARMOR)
    local tinted = 0
    for _, c in ipairs(armour) do
        local mat = c:GetMaterial(0)
        local matName = mat and mat:IsValid() and mat:GetFName():ToString() or ""
        if not matName:find("^MJ_TeamArmor") then
            mat = base and c:CreateDynamicMaterialInstance(0, base, FName("MJ_TeamArmor"))
        end
        if mat and mat:IsValid() then
            mat:SetVectorParameterValueByInfo(ARMOR_COLOR, color)
            tinted = tinted + 1
        end
    end
    return tinted, swapped, armour[1]
end

local function recordTeam(r)
    if r.pawn then return pawnTeam(r.actor) end
    return teamOf(r.actor)
end

-- CU5's colour swaps name these slots on the body, plates, arms and legs.
-- Some special sets share individual plates with Chief. Check the whole
-- variant first so a custom set never receives a patchwork coating.
local FINISH = { red = "Red", blue = "Blue" }
function Teams.teamFinish(variant, team)
    if not FINISH[team] or type(variant) ~= "string" then return end
    local v = variant:lower()
    local slot, dir, name
    -- A split-screen guest with no appearance reports None even in play.
    if v == "default" or v == "none" or v:match("^mkv_%a+_001$") then
        slot, dir, name = "MI_Chief_Armor", "/Game/Characters/Spartans/Default/", "MI_Chief_Armor_"
    elseif v == "og_001" or v:match("^classic_%a+_001$") then
        slot, dir, name = "MkV_Classic", MKV, "MI_Spartans_MkV_Classic_ColorTint_"
    else
        return
    end
    name = name .. FINISH[team]
    return slot, dir .. "Materials/OG_Color/" .. name .. "." .. name
end

local function unitOf(r)
    if r.pawn then return r.actor:GetBlamObjectActor() end
    return r.actor
end

local function suit(r)
    local a = unitOf(r)
    if a and a:IsValid() then return a.BlamMeshSynchronization:GetVariantName():ToString() end
end

local function sameObject(a, b)
    return a and b and a:IsValid() and b:IsValid() and a:GetAddress() == b:GetAddress()
end

-- A new regions apply may already have replaced our finish. Restore only
-- our own overrides on parts that still belong to this actor.
local function undoFinish(r)
    for _, p in ipairs(r.parts or {}) do
        local c = p.component
        if c:IsValid() and sameObject(c:GetOwner(), r.actor) and sameObject(c:GetMaterial(p.index), r.finish) then
            local old = p.original
            c:SetMaterial(p.index, old:IsValid() and old:GetFullName() == p.name and old or nil)
        end
    end
    r.parts, r.finish, r.team, r.body, r.variant = nil, nil, nil, nil, nil
end

local function applyFinish(r, team)
    undoFinish(r)
    local variant = suit(r)
    r.team, r.variant = team, variant
    local slot, path = Teams.teamFinish(variant, team)
    if not path then return end
    local mat = env.resolveMesh(path)
    if not mat then return end
    r.finish, r.parts = mat, {}
    local name = FName(slot)
    local function paint(c)
        local idx = c:GetMaterialIndex(name)
        if idx < 0 then return end
        local old = c:GetMaterial(idx)
        if not (old and old:IsValid()) then return end
        -- During the dissolve the game may already have switched this
        -- part to its masked material, before the biped flag changes.
        local original = old:GetFName():ToString()
        if original:find("_Masked", 1, true) then return end
        if slot == "MI_Chief_Armor" and original ~= slot and not old:GetFullName():find("/OG_Color/", 1, true) then return end
        if not r.body then r.body, r.slot = c, idx end
        if not sameObject(old, mat) then
            r.parts[#r.parts + 1] = { component = c, index = idx, original = old, name = old:GetFullName() }
            c:SetMaterial(idx, mat)
        end
    end
    local roles = r.pawn and PAWN_ROLES or BIPED_ROLES
    for _, c in ipairs(components(r.actor, SKELETAL)) do
        local cls = classNameOf(c)
        if roles[cls] and roles[cls].armor and cls ~= "BPC_FP_ShadowSkeletalMesh_C" then paint(c) end
    end
    for _, c in ipairs(components(r.actor, STATIC)) do
        if PLATES[classNameOf(c)] then paint(c) end
    end
end

--- Tint a recorded biped or pawn for its team; false while it has none.
local function tint(r)
    local actor = r.actor
    if not (actor and actor:IsValid() and Teams.teamGame()) then return false end
    local team = recordTeam(r)
    local color = team and ARMOR[team]
    if not color then
        undoFinish(r)
        r.team = nil
        return false
    end
    if Teams.cu5 then
        applyFinish(r, team)
        return r.body ~= nil
    end
    local tinted, swapped, body = dressMeshes(actor, r.pawn and PAWN_ROLES or BIPED_ROLES, color)
    r.team, r.body = tinted > 0 and team or nil, body
    -- Which way the armour came, once a world each, for the user's test.
    if swapped then
        r.swapped = true
        sayOnce("swapped", string.format("team colours: %s wore %s: swapped to Mk V Classic here, plates and helmet "
            .. "hidden (the native team-armour switch is off or missing)", r.name, swapped))
    elseif tinted > 0 and not r.swapped then
        sayOnce("native", "team colours: " .. r.name .. " came in Mk V Classic from the simulation; tinted " .. team)
    elseif tinted == 0 then
        -- Normal for a moment while a mesh loads; every Spartan staying
        -- olive with only this line means no armour mesh was read at all.
        sayOnce("untinted", "team colours: " .. r.name .. " on " .. team .. " has no armour mesh to tint yet")
    end
    return tinted > 0
end

--- A late mesh apply can put the personal finish back. On CU5, check
--- the actual named slot. CU4 uses our Classic material instance.
local function intact(r)
    local body = r.body
    if Teams.cu5 then
        return r.variant == suit(r) and (not r.finish or
            (body and body:IsValid() and sameObject(body:GetMaterial(r.slot), r.finish)))
    end
    if not (body and body:IsValid()) then return false end
    local ok, good = pcall(function()
        local mesh, mat = meshOf(body), body:GetMaterial(0)
        return mesh ~= nil and mesh:GetFName():ToString():find("MkV_Classic", 1, true) ~= nil
            and mat:IsValid() and mat:GetFName():ToString():find("^MJ_TeamArmor") ~= nil
    end)
    return ok and good == true
end

-- A color of the player's own (docs/armory.md, "Custom colors"), outside team
-- games: it came with the player's appearance, and the native half read it
-- as the simulation dressed them.
local Colors = { get = nil, paint = nil, on = false }

--- The simulation player a biped or the local pawn stands for, or nil.
local function seatOf(r)
    local ok, seat = pcall(function()
        local unit = r.actor
        if r.pawn then unit = unit:GetBlamObjectActor() end
        if not (unit and unit:IsValid()) then return -1 end
        return unit.BlamUnit:GetControllingPlayerDatumIndex()
    end)
    if not ok or type(seat) ~= "number" or seat == -1 or seat == 0xffffffff then return nil end
    return seat & 0xffff
end

--- Whether a player here has a color, or had one in this world: an actor
--- used again still wears it.
local function colorGame()
    local level = env and env.Current.level
    if not (Colors.get and Colors.paint and type(level) == "table" and level.multiplayer == true) then return false end
    if Teams.teamGame() then return false end
    for player = 0, 15 do
        if Colors.on then break end
        Colors.on = Colors.get(player) ~= nil
    end
    return Colors.on
end

--- Paint a recorded biped or pawn in its player's color, or take the last
--- player's off it. A body nobody drives, a corpse, keeps its own.
local function color(r)
    local actor = r.actor
    if not (actor and actor:IsValid()) then return end
    local seat = seatOf(r)
    if not seat then return end
    local packed = Colors.get(seat)
    if not packed and not r.color then return end
    local body, count = nil, 0
    for _, paths in ipairs({ SKELETAL, STATIC }) do
        for _, c in ipairs(components(actor, paths)) do
            local n = c:IsValid() and Colors.paint.component(c, packed) or 0
            count = count + n
            if n > 0 and not body then body = c end
        end
    end
    -- With no part that takes it yet, the next event or tick asks again.
    r.color, r.body = count > 0 and packed or nil, body
end

--- Whether a record has to be painted: another color, or new parts on it.
local function recolored(r)
    local seat = seatOf(r)
    if not seat then return false end
    local packed = Colors.get(seat)
    if packed ~= r.color then return true end
    if not packed then return false end
    local ok, on = pcall(function() return r.body:IsValid() and Colors.paint.on(r.body) end)
    return not (ok and on)
end

--- `get`: mjolnir_paint_get; `paint`: armor_paint.lua.
function Teams.colors(get, paint) Colors.get, Colors.paint = get, paint end

--- The record of a biped or pawn, made on first sight.
local function record(actor, isPawn)
    local ok, key = pcall(function() return actor:GetFullName() end)
    if not ok or type(key) ~= "string" or key:find("Default__", 1, true) then return nil end
    local r = Armor.records[key]
    if not r then
        r = { pawn = isPawn, key = key, name = key:match("([^%.:]+)$") or key }
        Armor.records[key] = r
    end
    r.actor = actor
    return r
end

local function dye(r)
    if Armor.records[r.key] ~= r or not r.actor:IsValid() then return end
    -- CU5 maps each shipped finish to a masked counterpart during camo.
    -- A repair here would put opaque armour back onto an invisible player.
    if shieldGame() then
        local a = unitOf(r)
        if a and a:IsValid() and env.shields.cloaked(a) then
            if not r.pawn then shields.hide(r) end
            return
        end
    end
    if Teams.teamGame() then
        tint(r)
    else
        if r.team then undoFinish(r) end
        if Colors.get and Colors.paint then color(r) end
    end
    if shieldGame() and not r.pawn then shields.sync(r, r.team, true) end
end

local function confirmSpawn(r)
    if Armor.records[r.key] ~= r or not r.actor:IsValid() then return end
    -- A normal CU5 spawn already received its finish and pose leader on
    -- the first event. Don't remove and repaint every plate half a second later.
    if Teams.cu5 and r.rimTeam and r.rimTeam == recordTeam(r) and intact(r) then return end
    dye(r)
end

--- Tint on the next tick (out of the hook), and for a new biped again 0.5 s
--- on: its team or player may arrive after the event.
local function queueTint(r, again)
    if r.pending then return end
    r.pending = true
    ExecuteInGameThread(function()
        r.pending = false
        local ok, err = pcall(dye, r)
        if not ok then Log("team colours: " .. tostring(err)) end
    end)
    if again then
        ExecuteInGameThreadWithDelay(500, function()
            local ok, err = pcall(confirmSpawn, r)
            if not ok then Log("team colours: " .. tostring(err)) end
        end)
    end
end

-- One dispatch for every Spartan hit this frame. The records own their
-- scratch state, so a burst creates no timers, closures or tables per shot.
local pendingHits, queued = {}, false
local function dispatchHits()
    queued = false
    if not next(pendingHits) then return end
    local now, fx, teams = gameTime(), shieldGame(), Teams.teamGame()
    for r, hit in pairs(pendingHits) do
        -- At low frame rates UE4SS can run even a delayed callback in
        -- the event frame. Yield once more if the world clock hasn't moved.
        if fx and hit.stamp and hit.stamp == now then
            hit.stamp = nil
        else
            pendingHits[r] = nil
            if fx and Armor.records[r.key] == r and r.actor:IsValid() then
                local team = teams and (r.rimTeam or recordTeam(r)) or nil
                local ok, err = pcall(shields.pulse, r, team, hit, now)
                if not ok then sayOnce("shield", "shield hit: " .. tostring(err)) end
            end
        end
    end
    if next(pendingHits) then
        queued = true
        ExecuteInGameThreadWithDelay(15, dispatchHits)
    end
end

-- CU5 can publish vitality either side of the event. Sum the damage
-- so even a late event can identify the last overshield hit.
local function queuePulse(r, depleted, damage)
    local hit = pendingHits[r]
    if hit then
        hit.depleted = hit.depleted or depleted
        hit.damage = hit.damage + damage
        return
    end
    hit = r.hit or {}
    hit.stamp, hit.depleted, hit.damage = gameTime(), depleted, damage
    hit.wasOver = (shields.vitality(r) or 0) > 1
    r.hit, pendingHits[r] = hit, hit
    if not queued then
        queued = true
        ExecuteInGameThreadWithDelay(20, dispatchHits)
    end
end

--- Hide a shell immediately on death, pool return or camouflage. Recheck
--- the actual camouflage state after the event, including on exit.
local function onHook(kind, ctx, arg)
    local fx = shieldGame()
    if not fx and kind ~= "start" and kind ~= "biped" and kind ~= "pawn" then return end
    if not (fx or Teams.teamGame() or colorGame()) then return end
    local ok, actor = pcall(function() return ctx:get() end)
    if not (ok and actor and actor:IsValid()) then return end
    local r = record(actor, kind == "pawn")
    if not r then return end
    if fx and (kind == "hit" or kind == "break") then
        return queuePulse(r, kind == "break", kind == "hit" and arg and arg:get() or 0)
    end
    if fx and (kind == "camo" or kind == "start" or kind == "dead" or kind == "end") then
        pendingHits[r] = nil
        if kind == "start" or kind == "end" then
            r.reader, r.unitComponent, r.damageComponent = nil, nil, nil
        end
        pcall(shields.hide, r)
        if kind == "dead" or kind == "end" then return end
    end
    queueTint(r, kind == "start")
end

--- Whether a hook is still in: the object it was armed against (the
--- function, or its Blueprint class) is valid, and is still that object by
--- name, since a collected object's slot can hold another. A level change can
--- collect a Blueprint, and a hook on the old one never fires again.
local function hooked(path)
    local held = Armor.hooks[path]
    if held == nil then return false end
    local want = path
    local ok, name = pcall(function() return held:IsValid() and held:GetFullName() end)
    if ok and type(name) == "string" and name:sub(-#want) == want then return true end
    want = path:match("^(.-):") or path
    return ok and type(name) == "string" and name:sub(-#want) == want
end

--- A hook's Blueprint class while it is loaded, or nil: the Spartan one from
--- any Spartan the biped watch has seen (Teams.Bipeds), the pawn's from the
--- local pawn. Got from a live actor, so no lookup by path: on PC 3 a
--- Blueprint path takes ~18 ms to find even when it is there, and ~22 ms to
--- miss (2026-11-25). false without the watch (no MJOLNIRHud): the caller
--- then finds the function by path, as before.
local function hookClass(kind)
    local actor
    if kind == "pawn" then
        actor = env.getPawn()
    else
        local watch = Teams.Bipeds
        if not watch then return false end
        for _, a in pairs(watch.of("BP_SpartansBipedActor_C")) do
            -- Checked before use: a stored actor crashes the game once freed.
            local ok, alive = pcall(function() return a:IsValid() end)
            if ok and alive then actor = a break end
        end
    end
    local ok, cls, name = pcall(function()
        local c = actor and actor:GetClass()
        return c, c and c:GetFName():ToString()
    end)
    local want = kind == "pawn" and "BP_MeteoritePawn_C" or "BP_SpartansBipedActor_C"
    if ok and name == want then return cls end
    return nil
end

--- RegisterHook raises while the Blueprint is not loaded (not at the main
--- menu, where the mod starts), so the hooks are armed in a map, once their
--- Blueprint is loaded (hookClass), one a tick. All four in one tick, each
--- with its own lookup by path, then the Spartan seed's FindAllOf, made a
--- 104-107 ms frame at a Blood Gulch start (2026-11-25). A hook whose
--- Blueprint is gone is armed again, as MJOLNIRHud does its frame hook.
--- Hooks are never removed.
local function armHooks(hooks)
    for _, h in ipairs(hooks) do
        local path, kind = h[1], h[2]
        if not hooked(path) then
            -- nil while not loaded: the next hook may be.
            local cls = hookClass(kind)
            if cls ~= nil and env.mayArm("team hook " .. path) then
                -- Without the watch, the function by path, as before.
                local held = cls or env.findObject(path)
                if held and pcall(RegisterHook, path, function(ctx, arg) onHook(kind, ctx, arg) end) then
                    Armor.hooks[path] = held
                    Log("team colours: hooked " .. path:match("([^%.]+)$"))
                end
                return true
            end
        end
    end
end

--- The Spartans already in this world when the hooks went in: from the
--- biped watch, which saw each one made (no object walk), or one FindAllOf
--- (~22-30 ms on PWR) without it.
local function existingSpartans()
    local watch = Teams.Bipeds
    if not watch then return FindAllOf("BP_SpartansBipedActor_C") or {} end
    local world = env.getWorld()
    local okW, here = pcall(function() return world and world:GetAddress() end)
    local out = {}
    for at, actor in pairs(watch.of("BP_SpartansBipedActor_C")) do
        -- Checked before use: a stored actor crashes the game once freed.
        local ok, same = pcall(function()
            return actor:IsValid() and actor:GetWorld():GetAddress() == here
        end)
        if ok and same then
            out[#out + 1] = actor
        elseif not (ok and actor:IsValid()) then
            watch.of("BP_SpartansBipedActor_C")[at] = nil
        end
    end
    if not okW then return {} end
    return out
end

function Teams.teamGame()
    local level = env and env.Current.level
    return type(level) == "table" and level.multiplayer == true
        and Teams.TEAM_GAMES[string.lower(tostring(env.variant()))] == true
end

local function repair(r, team, fx)
    -- A map preallocates dozens of unused Spartans. One property is enough
    -- to skip their team, variant, materials and camouflage checks. Still
    -- recognize silent pool reuse on the next pass.
    if fx and not r.pawn and (r.actor.GameplayCount <= 0 or r.actor.bHidden) then
        if r.rimTeam or r.flashing then shields.hide(r) end
        return
    end
    if team then
        local side = recordTeam(r)
        if side ~= r.team or (side and not intact(r)) then
            dye(r)
        elseif fx and not r.pawn and (side or r.rimTeam) then
            shields.sync(r, side, false)
        end
    elseif r.team or (Colors.get and recolored(r)) then
        dye(r)
    end
end

--- Space the initial lookups across frames. Once armed, the normal 1.5 s
--- loop repairs a team change, late mesh apply or silent actor reuse.
--- Free-for-all with no custom paint needs only the damage events.
function Teams.armorTick()
    if not (env and env.Current.furnished) then return end
    local team, fx = Teams.teamGame(), shieldGame()
    local paint = team or colorGame()
    if not (paint or fx) then return end
    if armHooks(fx and CU5_HOOKS or HOOKS) and fx then return 75 end
    if not paint and not Armor.seeded then return end
    -- A split-screen guest can already have arms and legs by the time
    -- their first regions event is hooked.
    for i = 1, fx and 2 or 1 do
        local pawn = env.getPawn(i)
        if pawn then record(pawn, true) end
    end
    if not Armor.seeded and hooked(HOOKS[1][1]) then
        Armor.seeded = true
        for _, actor in ipairs(existingSpartans()) do record(actor, false) end
        return fx and 75 or nil
    end
    for key, r in pairs(Armor.records) do
        if not (r.actor and r.actor:IsValid()) then
            Armor.records[key] = nil
        elseif not r.pending then
            local ok, err = pcall(repair, r, team, fx)
            if not ok then Log("team colours: " .. tostring(err)) end
        end
    end
end

--------------------------------------------------------------------------------
-- Set-up and state
--------------------------------------------------------------------------------

--- `deps`: main.lua's Log, findObject, resolveMesh, applyMaterials,
--- hideAllBut, getPawn, getWorld, track, liveIn and mayArm; Current; `variant`,
--- a function returning the running game type; modDir; decode (JSON).
function Teams.init(deps)
    env = deps
    ARMOR_COLOR = { Name = FName("Armor Color"), Association = 0, Index = 0 }
    shields = env.shields and env.shields.new({
        time = gameTime, resolveMesh = env.resolveMesh,
        bind = env.bindShield, read = env.readShield,
        skeletal = function() return classOf(SKELETAL) end,
        materials = function() return classOf(MATERIALS) end,
        shieldMesh = function(actor)
            for _, c in ipairs(components(actor, SKELETAL)) do
                if classNameOf(c) == "BPC_TranslucentSkeletalMesh_C" then return meshOf(c) end
            end
        end,
    })
end

--- A new world: nothing of the last one's flags or Spartans carries over.
function Teams.reset()
    pendingHits, queued = {}, false
    for _, r in pairs(Armor.records) do
        if r.shell and shields then pcall(shields.release, r) end
        if r.parts then pcall(undoFinish, r) end
    end
    Flags.known, Flags.homes, Flags.away = {}, {}, {}
    DrawnCheck.works = true
    Armor.records, Armor.hidden, Armor.seeded = {}, {}, false
    Classes, Said, Colors.on = {}, {}, false
end

--- For mjolnir_level_status.
function Teams.status()
    local hooks, records, tinted, flags = 0, 0, 0, 0
    local list = shieldGame() and CU5_HOOKS or HOOKS
    for _, h in ipairs(list) do
        if hooked(h[1]) then hooks = hooks + 1 end
    end
    for _, r in pairs(Armor.records) do
        records = records + 1
        if r.team and r.body then tinted = tinted + 1 end
    end
    for _ in pairs(Flags.known) do flags = flags + 1 end
    local homes = {}
    for team in pairs(Flags.homes) do homes[#homes + 1] = team end
    table.sort(homes)
    Log(string.format("team colours: %s game, native switch %s, %d/%d hook(s), %d Spartan(s) and pawn(s) seen, %d tinted",
        Teams.teamGame() and "team" or "not a team", tostring(Teams.native), hooks, #list, records, tinted))
    if Teams.ctfLevel() then
        Log(string.format("CTF: %d flag actor(s) known, at home: %s; blue flag container %s", flags,
            #homes > 0 and table.concat(homes, ", ") or "none", Teams.blueFlagInstalled() and "installed" or "MISSING"))
    end
end

return Teams
