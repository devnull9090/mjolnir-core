-- Run from the repository root with Lua 5.4, or Python + lupa:
-- python -c "from lupa import LuaRuntime; LuaRuntime(encoding=None).execute(open('tools/tests/test_teams.lua','rb').read())"
--
-- MJOLNIRLevelLoader's teams.lua (docs/game_modes.md 2.2 and 2.3): a flag's
-- team from its model variant, a player's team from the team component's
-- string, the enemy a first-person flag belongs to, the stand a flag at home
-- is pinned to, and where the blue flag's container is looked for. Loading
-- the module must not need UE4SS: nothing here defines its globals.
local Teams = dofile("mods/MJOLNIRLevelLoader/Scripts/teams.lua")

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- A flag's team is its tag's model variant: "blue" is blue, any other name
-- red, and no name yet (before the actor's first update) no team at all.
eq(Teams.flagTeam("blue"), "blue", "blue variant")
eq(Teams.flagTeam("default"), "red", "the red flag's variant")
eq(Teams.flagTeam("Blue"), "blue", "a name read back in another case")
eq(Teams.flagTeam("DEFAULT"), "red", "default in another case")
eq(Teams.flagTeam("red"), "red", "any other name")
eq(Teams.flagTeam(""), nil, "empty: not synced yet")
eq(Teams.flagTeam("None"), nil, "NAME_None: not synced yet")
eq(Teams.flagTeam("none"), nil, "none in another case")
eq(Teams.flagTeam(nil), nil, "no component")
eq(Teams.flagTeam(7), nil, "not a string")

-- The team component's string: the multiplayer half only.
eq(Teams.parseTeam("EBlamAllegianceTeam::None|EBlamMultiplayerTeam::Red"), "red", "red player")
eq(Teams.parseTeam("EBlamAllegianceTeam::None|EBlamMultiplayerTeam::Blue"), "blue", "blue player")
eq(Teams.parseTeam("EBlamAllegianceTeam::None|EBlamMultiplayerTeam::Green"), "green", "a third team")
eq(Teams.parseTeam("EBlamAllegianceTeam::Player|EBlamMultiplayerTeam::None"), nil, "on no team yet")
eq(Teams.parseTeam("EBlamAllegianceTeam::Player"), nil, "no multiplayer half")
eq(Teams.parseTeam(""), nil, "empty")
eq(Teams.parseTeam(nil), nil, "unreadable")

-- Only enemies pick a flag up, so the flag in first person is the enemy's.
eq(Teams.enemyOf("red"), "blue", "red carries blue")
eq(Teams.enemyOf("blue"), "red", "blue carries red")
eq(Teams.enemyOf("green"), nil, "no enemy outside two teams")
eq(Teams.enemyOf(nil), nil, "team unknown: no colour, not a default")

-- Stand teams as level files give them.
eq(Teams.standTeam("red"), "red", "named stand")
eq(Teams.standTeam("Blue"), "blue", "named stand in another case")
eq(Teams.standTeam(0), "red", "numbered stand 0")
eq(Teams.standTeam(1), "blue", "numbered stand 1")
eq(Teams.standTeam(2), nil, "no third stand")

-- A flag is pinned only by its own team's stand, within PIN_CM.
local stands = {
    { team = "red", pos = { 1000, 0, 100 }, yaw = 90 },
    { team = "blue", pos = { -1000, 0, 100 }, yaw = -90 },
}
eq(Teams.PIN_CM, 150, "pin radius")
eq(Teams.homeStand(stands, "red", { X = 1000, Y = 0, Z = 100 }), stands[1], "red flag on the red stand")
eq(Teams.homeStand(stands, "red", { X = 1100, Y = 50, Z = 120 }), stands[1], "red flag settled off its stand")
eq(Teams.homeStand(stands, "red", { X = 1149, Y = 0, Z = 100 }), stands[1], "just inside")
eq(Teams.homeStand(stands, "red", { X = 1151, Y = 0, Z = 100 }), nil, "just outside")
eq(Teams.homeStand(stands, "red", { X = 1000, Y = 0, Z = 260 }), nil, "above the stand counts in 3D")
eq(Teams.homeStand(stands, "red", { X = -1000, Y = 0, Z = 100 }), nil, "red flag dropped on the blue stand")
eq(Teams.homeStand(stands, "blue", { X = -990, Y = 10, Z = 100 }), stands[2], "blue flag home")
eq(Teams.homeStand(stands, "blue", { -990, 10, 100 }), stands[2], "a plain triple")
eq(Teams.homeStand(stands, nil, { X = 1000, Y = 0, Z = 100 }), nil, "no team, no stand")
eq(Teams.homeStand(stands, "red", { X = 1300, Y = 0, Z = 100 }, 400), stands[1], "a wider radius")
eq(Teams.homeStand(nil, "red", { X = 1000, Y = 0, Z = 100 }), nil, "no stands")
local numbered = { { team = 1, pos = { 0, 0, 0 } }, { team = 0, pos = { 50, 0, 0 } } }
eq(Teams.homeStand(numbered, "red", { X = 10, Y = 0, Z = 0 }), numbered[2], "a numbered stand, the flag's own")

-- The Paks folder from a mod's folder, for both store builds.
eq(Teams.paksDir("C:\\Games\\Halo Campaign Evolved\\Meteorite\\Binaries\\Win64\\ue4ss\\Mods\\MJOLNIRLevelLoader"),
    "C:\\Games\\Halo Campaign Evolved\\Meteorite\\Content\\Paks", "Steam layout")
eq(Teams.paksDir("D:\\XboxGames\\Halo- Campaign Evolved\\Content\\Meteorite\\binaries\\WinGDK\\ue4ss\\Mods\\MJOLNIRLobby"),
    "D:\\XboxGames\\Halo- Campaign Evolved\\Content\\Meteorite\\Content\\Paks", "Xbox layout, any case")
eq(Teams.paksDir("C:\\somewhere\\else"), nil, "not a game folder")
eq(Teams.paksDir(nil), nil, "no folder")

-- The launcher's hub state: the blue flag's container under its original
-- name, in a mod enabled in the active profile.
local stem = Teams.BLUE_FLAG_CONTAINER
eq(stem, "pakchunk990-MJOLNIRFLAGB_P", "the blue flag's container")
local function state(containers, enabled, active)
    return {
        active = active or "Default",
        profiles = {
            { name = "Default", entries = { { slug = "mjolnir-ce-runtime", enabled = enabled ~= false },
                { slug = "ce-blood-gulch", enabled = true } } },
            { name = "Other", entries = { { slug = "mjolnir-ce-runtime", enabled = true } } },
        },
        installed = {
            { slug = "ce-blood-gulch", containers = { "pakchunk990-MJOLNIRFLAGB_P_maps_only_in_name" } },
            { slug = "mjolnir-ce-runtime", containers = containers },
        },
    }
end
eq(Teams.hubMounts(state({ "pakchunk990-MJOLNIRFLAG_P", stem, "pakchunk990-MJOLNIRMOTL_P" }), stem), true,
    "a runtime pack with the blue flag")
eq(Teams.hubMounts(state({ "pakchunk990-MJOLNIRFLAG_P", "pakchunk990-MJOLNIRMOTL_P" }), stem), false,
    "a runtime pack from before the blue flag")
eq(Teams.hubMounts(state({ stem }, false), stem), false, "the runtime pack switched off")
eq(Teams.hubMounts(state({ stem }, false, "Other"), stem), true, "on in the active profile only")
eq(Teams.hubMounts(state({ stem }, true, "Missing"), stem), false, "no such profile: nothing mounts")
eq(Teams.hubMounts(state(nil), stem), false, "a record without its containers")
eq(Teams.hubMounts({}, stem), false, "an empty state")
eq(Teams.hubMounts(nil, stem), false, "no state")

-- The game types played by teams.
eq(Teams.TEAM_GAMES.ctf, true, "CTF is a team game")
eq(Teams.TEAM_GAMES.team_slayer, true, "Team Slayer is a team game")
eq(Teams.TEAM_GAMES.slayer, nil, "Slayer is not")
for _, id in ipairs({ "team_koth", "team_oddball", "team_race", "team_rally" }) do
    eq(Teams.TEAM_GAMES[id], true, id .. " is a team game")
end
for _, id in ipairs({ "koth", "crazy_king", "oddball", "juggernaut", "stalker", "reverse_tag", "race", "rally" }) do
    eq(Teams.TEAM_GAMES[id], nil, id .. " is not")
end

-- The flag cloth loop's pace (CLOTH_MS): once a second with no flags to wave
-- (a game type other than CTF or Assault), ten times a second while a CTF
-- game has no flag near and on screen. Waving ones need UE4SS.
FName = FName or function(s) return s end
do
    local ctf = { stands = {{team="blue", pos={0,0,0}}} }
    eq(Teams.standsForMode(ctf, "assault"), ctf.stands, "an old map keeps its flag stand")
    ctf.assault_stands = {{team="blue", pos={4100,0,0}}}
    local homes = Teams.standsForMode(ctf, "Assault")
    eq(Teams.homeStand(homes, "blue", {4100,0,5}, 50), homes[1], "blue objective pinned at the red pickup")
    eq(Teams.homeStand(homes, "blue", {0,0,5}, 50), nil, "no pin on the old base")
    eq(Teams.standsForMode(ctf, "ctf"), ctf.stands, "the CTF flag stays home")
    eq(Teams.standsForMode(ctf, "neutral_flag"), nil, "no stand fallback for a missing neutral point")
    ctf.neutral_flag = { pos={120,0,0}, yaw=45 }
    ctf.neutral_bomb = { pos={720,0,0}, yaw=90 }
    local shared = Teams.standsForMode(ctf, "neutral_flag")
    eq(Teams.homeStand(shared, "neutral", {120,0,0}), ctf.neutral_flag, "neutral flag at its return point")
    eq(Teams.homeStand(shared, "red", {120,0,0}), nil, "regular flag ignores a shared start")
    local bomb = Teams.standsForMode(ctf, "NEUTRAL_BOMB")
    eq(Teams.homeStand(bomb, "neutral", {720,0,0}), ctf.neutral_bomb, "neutral bomb at the other point")
    eq(Teams.homeStand(bomb, "neutral", {120,0,0}), nil, "shared origins are distinct")
end

local variantNow = "slayer"
Teams.init({
    Current = { level = { ctf = { flag = { mesh = "/Game/Flag" } } } },
    variant = function() return variantNow end,
    getPawn = function() return nil end,
})
Teams.reset()
eq(Teams.clothTick(), 1000, "cloth: no flags in Slayer, a second between passes")
variantNow = "ctf"
eq(Teams.clothTick(), 100, "cloth: CTF with no flag dressed yet only looks")
variantNow = "assault"
eq(Teams.clothTick(), 100, "cloth: Assault's bomb is a flag too")
for _, mode in ipairs({ "neutral_bomb", "neutral_flag" }) do
    variantNow = mode
    eq(Teams.clothTick(), 100, "watch the shared objective in " .. mode)
end
variantNow = "assault"
do
    local eye = { X=2, Y=-1, Z=189 }
    local me = { X=0, Y=0, Z=0 }
    local function valid() return true end
    local camera = { IsValid=valid, GetCameraLocation=function() return eye end }
    local pc = { IsValid=valid, PlayerCameraManager=camera }
    local player = { GetController=function() return pc end }
    local pole = { IsValid=valid, writes=0 }
    function pole:K2_GetComponentLocation() return { X=0, Y=0, Z=90 } end
    function pole:SetHiddenInGame(hidden, children)
        assert(children, "include the cloth")
        self.hidden, self.writes = hidden, self.writes+1
    end
    local home = { comp=pole, home={ pos={0,0,0} } }
    eq(Teams.standView(home,player,me), true, "watch a close stand while moving")
    eq(pole.hidden,true,"a flag returning at the eye cannot cover the screen")
    eye.X = 38
    Teams.standView(home,player,me)
    eq(pole.writes,1,"no flicker at the edge")
    eye.X = 53
    Teams.standView(home,player,me)
    eq(pole.hidden,false,"a short step restores the pole")
    eye.X,eye.Z = 0,310
    Teams.standView(home,player,me)
    eq(pole.hidden,false,"a camera on another floor is clear")
    eye.Z = 189
    Teams.standView(home,player,me)
    home.home = nil
    Teams.standView(home)
    eq(pole.hidden,false,"unpinning always releases the visibility change")
    eq(pole.writes,4,"only transitions touch the components")
end
Teams.init({ Current = { level = {} }, variant = function() return "ctf" end })
eq(Teams.clothTick(), 1000, "cloth: a level without a ctf block has no flags")

-- Use the lit surfaces only for the known pole and atlas.
do
    local flag = { mesh="/Game/MJOLNIR/CTF/SM_CE_Flag.SM_CE_Flag" }
    local atlas = { textures={ Base="/Game/MJOLNIR/CE/CTF/T_flag.T_flag" } }
    local list = { "blue", atlas, atlas }
    flag.materials = { blue=list }
    local available = false
    Teams.init({resolveMesh=function(path)
        assert(path:match("%.M_CE_PropLit$"))
        return available
    end})
    eq(Teams.flagMaterials(flag, "blue"), list, "old runtime keeps existing materials")
    available = true
    local lit = Teams.flagMaterials(flag, "blue")
    eq(lit[1], list[1], "keep the team's enamel")
    assert(lit[2].scalars.Metallic > lit[3].scalars.Metallic and lit[2].scalars.Roughness < lit[3].scalars.Roughness)
    eq(atlas.parent, nil, "level materials stay unchanged")
    flag.mesh = "/Game/CustomFlag"
    eq(Teams.flagMaterials(flag, "blue"), list, "custom meshes keep their materials")
end

do
    local dir = "C:\\Loader"
    local open, present, closed = io.open, true, false
    io.open = function(path, access)
        eq(path, dir .. "\\neutral_cloth.png", "use only the packaged neutral art")
        eq(access, "rb")
        if present then return {close=function() closed = true end} end
    end
    Teams.init({modDir=dir, resolveMesh=function() return true end})
    local shared, gpu = Teams.clothMaterial("neutral")
    eq(shared.textures.Base, dir .. "\\neutral_cloth.png")
    eq(closed and gpu, true, "the compass uses the normal waving cloth")
    present = false
    eq(Teams.clothMaterial("neutral").textures.Base, "/Engine/EngineResources/WhiteSquareTexture.WhiteSquareTexture")
    for _, team in ipairs({"red", "blue"}) do
        local path = Teams.clothMaterial(team).textures.Base
        assert(path:find("T_flag_cloth_" .. team, 1, true), "shared texture cannot replace " .. team)
    end
    io.open = open
end

-- The GPU-waved cloth's phase is Time * rate + offset (M_CE_FlagCloth). A
-- carrier speeding up changes the rate: the new offset keeps the phase where
-- it was at that moment, so the ripple does not jump.
local function near(a, b, label)
    local d = (a - b) % (2 * math.pi)
    assert(math.min(d, 2 * math.pi - d) < 1e-6, label .. ": " .. tostring(a) .. " vs " .. tostring(b))
end
for _, case in ipairs({ { 0.4, 3.2, 9.0, 0 }, { 5.9, 3.2, 4.65, 1234.567 }, { 1.0, 9.0, 3.2, 86400.25 } }) do
    local offset, from, to, t = case[1], case[2], case[3], case[4]
    local rebased = Teams.clothRebase(offset, from, to, t)
    near(t * to + rebased, t * from + offset, "cloth: rate " .. from .. " -> " .. to .. " at " .. t .. " s")
    assert(rebased >= 0 and rebased < 2 * math.pi, "cloth: the offset stays within one turn")
end
eq(Teams.clothRebase(1.5, 3.2, 3.2, 999), 1.5, "cloth: the same rate keeps the offset")
do
    local left = Teams.clothSwing(0,true,-900,0,0,0.25)
    local right = Teams.clothSwing(0,true,900,0,0,0.25)
    eq(left,-0.18,"cloth: first-person swing is bounded")
    eq(right,0.18,"cloth: first-person swing can reverse")
    eq(Teams.clothSwing(right,true,0,0,0,0.25),0,"cloth: stops trailing after a strafe")
    eq(Teams.clothSwing(0,false,900,0,0,0.25),math.pi/2,"cloth: world flag still trails the carrier")
end

-- Team armour hooks: armed one a tick, each against its Blueprint class
-- taken from a live actor (the biped watch's Spartans, the local pawn), never
-- looked up by path (~18 ms on PC 3 even when found); the Spartans already
-- there come from the watch, not an object walk.
do
    -- The classes' real paths: a hook stays in while its class is still that
    -- class by full name.
    local PATHS = {
        BP_SpartansBipedActor_C = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C",
        BP_MeteoritePawn_C = "/Game/Blueprints/BP_MeteoritePawn.BP_MeteoritePawn_C",
    }
    local function class(name)
        return { IsValid = function() return true end,
            GetFName = function() return { ToString = function() return name end } end,
            GetFullName = function() return "BlueprintGeneratedClass " .. PATHS[name] end }
    end
    local function actor(name, cls)
        return { IsValid = function() return true end, GetClass = function() return cls end,
            GetFullName = function() return name end, GetAddress = function() return #name end,
            GetWorld = function() return { GetAddress = function() return 7 end } end }
    end
    local spartanClass = class("BP_SpartansBipedActor_C")
    local spartan = actor("BP_SpartansBipedActor_C_1", spartanClass)
    local pawn = actor("BP_MeteoritePawn_C_1", class("BP_MeteoritePawn_C"))
    local registered, lookups, walks = {}, 0, 0
    local saved = { RegisterHook = RegisterHook, FindAllOf = FindAllOf, Log = Log }
    RegisterHook = function(path) registered[#registered + 1] = path end
    FindAllOf = function() walks = walks + 1; return {} end
    Log = function() end
    Teams.Bipeds = { of = function(name) return name == "BP_SpartansBipedActor_C" and { [1] = spartan } or {} end }
    Teams.init({
        Current = { furnished = true, level = { multiplayer = true } },
        variant = function() return "team_slayer" end,
        getPawn = function() return pawn end,
        getWorld = function() return { GetAddress = function() return 7 end } end,
        mayArm = function() return true end,
        findObject = function() lookups = lookups + 1 end,
        Log = function() end,
    })
    Teams.reset()
    for tick = 1, 4 do
        Teams.armorTick()
        eq(#registered, tick, "armour: one hook a tick (" .. tick .. ")")
    end
    Teams.armorTick()
    eq(#registered, 4, "armour: every hook in, none twice")
    eq(lookups, 0, "armour: no function looked up by path")
    eq(walks, 0, "armour: no object walk for the Spartans already there")

    -- A free-for-all: a player's own color goes on the armor whose material
    -- has a tint, a late mesh gets it too, and the next player to use the
    -- actor does not keep it.
    local Paint = dofile("mods/MJOLNIRLevelLoader/Scripts/armor_paint.lua")
    eq(Paint.pack("#ff0000"), 127 << 14) eq(Paint.pack("#0000FF"), 127) eq(Paint.pack("red"), nil) eq(Paint.pack("#ff00000"), nil)
    eq(Paint.tint(Paint.pack("#ffffff")).G, 4) eq(Paint.tint(0).R, 0) ok2 = Paint.tint(Paint.pack("#7f7f7f")).G assert(ok2 > 0.5 and ok2 < 0.65, "gray as the game has it") ok2 = nil
    for _, hex in ipairs({ "#000000", "#ffffff", "#12ab9f", "#8000ff", "#ff8001", "#777777" }) do
        eq(Paint.fromHsv(Paint.hsv(hex)), hex) eq(Paint.hex(Paint.color(hex)), hex)
    end
    FName = function(s) return { s = s, ToString = function() return s end } end
    local function material(name, kind, parent, tints)
        local m = { IsValid = function() return true end, GetFName = function() return FName(name) end, Parent = parent, VectorParameterValues = tints or {},
            GetClass = function() return { GetFName = function() return FName(kind) end } end }
        function m:SetVectorParameterValueByInfo(info, v) self.set = { info.Name.s, info.Association, info.Index, v.R, v.G, v.B } end
        return m
    end
    local root = material("M", "Material")
    local red = material("MI_Red", "MaterialInstanceConstant", material("MIP", "MaterialInstanceConstant", root, {
        { ParameterInfo = { Name = FName("Color Tint"), Association = 0, Index = 0 }, ParameterValue = { R = 9, G = 9, B = 9, A = 1 } },
        { ParameterInfo = { Name = FName("Color Tint"), Association = 1, Index = 0 }, ParameterValue = { R = 1, G = 2, B = 3, A = 1 } } }))
    local plain = material("MI_Other", "MaterialInstanceConstant", root)
    local function mesh(m)
        return { m = m, IsValid = function() return true end, GetNumMaterials = function() return 1 end, GetMaterial = function(c) return c.m end,
            SetMaterial = function(c, _, to) c.m = to end,
            CreateDynamicMaterialInstance = function(c, _, from, name) c.m = material(name.s, "MaterialInstanceDynamic", from) return c.m end }
    end
    local plate, helmet, arms = mesh(red), mesh(plain), mesh(red)
    local seat, given = 0x10003, { [3] = Paint.pack("#0000ff") }
    local variant = "slayer"
    spartan.BlamUnit = { GetControllingPlayerDatumIndex = function() return seat end }
    pawn.GetBlamObjectActor = function() return spartan end
    spartan.K2_GetComponentsByClass = function(_, c) return c == "Static" and { plate, helmet } or {} end
    pawn.K2_GetComponentsByClass = function(_, c) return c == "Skeletal" and { arms } or {} end
    Teams.colors(function(player) return given[player] end, Paint)
    Teams.init({ Current = { furnished = true, level = { multiplayer = true } }, variant = function() return variant end,
        getPawn = function() return pawn end, getWorld = function() return { GetAddress = function() return 7 end } end,
        mayArm = function() return true end, Log = function(s) error(s) end,
        findObject = function(path) return setmetatable({}, { __index = function(_, k) if k == "IsValid" then return function() return true end end end,
            __eq = function(_, o) return false end }) and (path:find("Static") and "Static" or path:find("Skeletal") and "Skeletal") or nil end })
    Teams.reset()
    -- Classes are kept as given; a string has no IsValid of its own.
    getmetatable("").__index.IsValid = function() return true end
    Teams.armorTick() Teams.armorTick()
    eq(table.concat(plate.m.set, " "), "Color Tint 1 0 0.0 0.0 4.0") eq(helmet.m, plain, "no tint, no paint") eq(arms.m.Parent, red, "the player's own view")
    local first = plate.m
    Teams.armorTick() eq(plate.m, first, "once") given[3] = Paint.pack("#ff0000") Teams.armorTick() eq(plate.m, first) eq(plate.m.set[4], 4)
    plate.m = red Teams.armorTick() eq(plate.m.set[4], 4, "a new mesh")
    seat = -1 given[3] = nil Teams.armorTick() eq(plate.m.set[4], 4, "a corpse keeps it")
    seat = 5 Teams.armorTick() eq(plate.m, red, "the next player's is its own") eq(arms.m, red)
    given[5] = 127 variant = "team_slayer" Teams.armorTick() eq(plate.m, red, "never in a team game")
    getmetatable("").__index.IsValid = nil
    Teams.Bipeds = nil
    RegisterHook, FindAllOf, Log = saved.RegisterHook, saved.FindAllOf, saved.Log
end

print("Teams: flag teams from model variants, player teams, the first-person flag's enemy, the pin "
    .. "rule, the Paks folder, the blue flag's container in the hub state, the flag cloth's pace and "
    .. "its GPU ripple's phase")
