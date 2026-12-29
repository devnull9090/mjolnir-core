-- MJOLNIR HUD: the pictures the kill feed draws (docs/multiplayer_hud.md).
--
-- Weapons are the game's own silhouettes, the ones its weapon cradle shows
-- (ui/Hud/WeaponCradle, ui/Hud/GrenadeCradle). They are channel-packed masks,
-- so they are drawn through the game's own icon material
-- (M_HUDCradleIcon, by way of a frag grenade's instance), with the mask as
-- its InputTexture: the cyan of the game's HUD.
--
-- Medals use the full-colour textures from CU5's DT_Medals. For missing
-- images and other events use MJOLNIR's own glyphs, white, tinted per line:
-- T_MJHud_<Name> in /Game/MJOLNIR/UI/Icons (tools/ue/draw_hud_icons.py),
-- cooked with WBP_MJOLNIRKillFeed into chunk 984.
--
-- The catalogue is plain data; the loaders need the game.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Icons = {}

local WEAPON_DIR = "/Game/UI/Hud/WeaponCradle/Textures/"
local GRENADE_DIR = "/Game/UI/Hud/GrenadeCradle/Textures/"
local MEDAL_DIR = "/Game/UI/Hud/Medals/Textures/"
local GLYPH_DIR = "/Game/MJOLNIR/UI/Icons/"
local ICON_MATERIAL = "/Game/UI/Hud/GrenadeCradle/Materials/MI_HUDCradleIcon_FragGrenade"
local FONT_DIR = "/Game/Fonts/"

--- Blam.DamageReporting.Type.<name> -> the game's silhouette for it.
Icons.WEAPONS = {
    AssaultRifle = WEAPON_DIR .. "T_UI_AssaultRifle_WeaponIcon",
    BattleRifle = WEAPON_DIR .. "T_UI_BattleRifle_WeaponIcon",
    BeamRifle = WEAPON_DIR .. "T_UI_BeamRifle_WeaponIcon",
    EnergyBlade = WEAPON_DIR .. "T_UI_EnergySword_WeaponIcon",
    PlasmaCannon = WEAPON_DIR .. "T_UI_FuelRod_WeaponIcon",
    FlakCannon = WEAPON_DIR .. "T_UI_FuelRod_WeaponIcon",
    MagnumPistol = WEAPON_DIR .. "T_UI_Pistol_WeaponIcon",
    NeedleRifle = WEAPON_DIR .. "T_UI_NeedleRifle_WeaponIcon",
    Needler = WEAPON_DIR .. "T_UI_Needler_WeaponIcon",
    PlasmaPistol = WEAPON_DIR .. "T_UI_PlasmaPistol_WeaponIcon",
    PlasmaRifle = WEAPON_DIR .. "T_UI_PlasmaRifleIcon",
    PlasmaRepeater = WEAPON_DIR .. "T_UI_PlasmaRifleIcon",
    RocketLauncher = WEAPON_DIR .. "T_UI_SPNKR_WeaponIcon",
    SentinelBeam = WEAPON_DIR .. "T_UI_SentinelBeam_WeaponIcon",
    Shotgun = WEAPON_DIR .. "T_UI_Shotgun_WeaponIcon",
    Smg = WEAPON_DIR .. "T_UI_SMG_WeaponIcon",
    SniperRifle = WEAPON_DIR .. "T_UI_SniperRifle_WeaponIcon",
    SpikeRifle = WEAPON_DIR .. "T_UI_SpikerRifle_WeaponIcon",
    FragGrenade = GRENADE_DIR .. "T_UI_FragGrenade_WeaponIcon",
    PlasmaGrenade = GRENADE_DIR .. "T_UI_PlasmaGrenade_WeaponIcon",
    Ghost = WEAPON_DIR .. "T_UI_Ghost_WeaponIcon",
    Banshee = WEAPON_DIR .. "T_UI_BansheeDualCannon_WeaponIcon",
    BansheeBomb = WEAPON_DIR .. "T_UI_BansheeBomb_WeaponIcon",
    Scorpion = WEAPON_DIR .. "T_IU_ScorpionMainGun_Icon",
    ScorpionGunner = WEAPON_DIR .. "T_UI_ScorpionTurret_Icon",
    Tank = WEAPON_DIR .. "T_IU_ScorpionMainGun_Icon",
    ShadeTurret = WEAPON_DIR .. "T_UI_ShadeTurret_Icon",
    PlasmaTurret = WEAPON_DIR .. "T_UI_ShadeTurret_Icon",
    WarthogGunner = WEAPON_DIR .. "T_UI_WarthogTurret_Icon",
    WarthogGunnerGauss = WEAPON_DIR .. "T_UI_WarthogTurret_Icon",
    WarthogGunnerRocket = WEAPON_DIR .. "T_UI_WarthogTurret_Icon",
    HumanTurret = WEAPON_DIR .. "T_UI_WarthogTurret_Icon",
    Wraith = WEAPON_DIR .. "T_UI_WraithMainGun_Icon",
    WraithAntiInfantry = WEAPON_DIR .. "T_UI_WraithTurret_Icon",
    Seraph = WEAPON_DIR .. "T_UI_SeraphTurret_Icon",
}

--- Damage with no silhouette of the game's: one of our glyphs in the
--- weapon's place.
Icons.DAMAGE_GLYPHS = {
    Melee = "Melee",
    FallingDamage = "Fall",
    KnownGuardians = "Guardians",
    Teleporter = "Telefrag",
    Explosion = "Explosion",
    BombExplosion = "Explosion",
    BirthdayPartyExplosion = "Explosion",
    CollisionDamage = "Splatter",
    WarthogDriver = "Splatter",
    Mongoose = "Splatter",
    Flag = "Flag",
}

-- EBlamDamageReportingModifier
local HEADSHOT, SILENT_MELEE, COLLISION, ATTACHED, ASSASSINATION = 1, 2, 3, 4, 5

--- The glyph a modifier adds after the weapon.
Icons.MODIFIERS = { [HEADSHOT] = "Headshot", [COLLISION] = "Splatter", [ATTACHED] = "Stuck" }

--- "Blam.DamageReporting.Type.AssaultRifle" -> "AssaultRifle"; nil for the
--- Invalid type an incident without damage carries.
function Icons.damageType(tag)
    local tail = type(tag) == "string" and tag:match("([%w_]+)$")
    if not tail or tail == "Invalid" or tail == "None" then return nil end
    return tail
end

-- CU5 damage ids (blam-sim/bridge/match_state.rs) also cover events
-- without silhouettes. Keep ids for relays and local totals. Only these
-- labels reach the text feed, fallback notes and /pve statistics.
local LABELS = {
    KnownGuardians = function() return L("hud.damage.known_guardians", "Known Guardians") end,
    Scripting = function() return L("hud.damage.scripting", "Scripting") end,
    AISuicide = function() return L("hud.damage.ai_suicide", "AI Suicide") end,
    MagnumPistol = function() return L("hud.damage.magnum_pistol", "Magnum Pistol") end,
    AssaultRifle = function() return L("hud.damage.assault_rifle", "Assault Rifle") end,
    Marksman_rifle = function() return L("hud.damage.marksman_rifle", "Marksman Rifle") end,
    Shotgun = function() return L("hud.damage.shotgun", "Shotgun") end,
    SniperRifle = function() return L("hud.damage.sniper_rifle", "Sniper Rifle") end,
    RocketLauncher = function() return L("hud.damage.rocket_launcher", "Rocket Launcher") end,
    SpartanLaser = function() return L("hud.damage.spartan_laser", "Spartan Laser") end,
    FragGrenade = function() return L("hud.damage.frag_grenade", "Frag Grenade") end,
    GrenadeLauncher = function() return L("hud.damage.grenade_launcher", "Grenade Launcher") end,
    PlasmaPistol = function() return L("hud.damage.plasma_pistol", "Plasma Pistol") end,
    Needler = function() return L("hud.damage.needler", "Needler") end,
    PlasmaRifle = function() return L("hud.damage.plasma_rifle", "Plasma Rifle") end,
    PlasmaRepeater = function() return L("hud.damage.plasma_repeater", "Plasma Repeater") end,
    NeedleRifle = function() return L("hud.damage.needle_rifle", "Needle Rifle") end,
    SpikeRifle = function() return L("hud.damage.spike_rifle", "Spike Rifle") end,
    PlasmaLauncher = function() return L("hud.damage.plasma_launcher", "Plasma Launcher") end,
    GravityHammer = function() return L("hud.damage.gravity_hammer", "Gravity Hammer") end,
    EnergyBlade = function() return L("hud.damage.energy_blade", "Energy Blade") end,
    PlasmaGrenade = function() return L("hud.damage.plasma_grenade", "Plasma Grenade") end,
    PlasmaShot = function() return L("hud.damage.plasma_shot", "Plasma Shot") end,
    Ghost = function() return L("hud.damage.ghost", "Ghost") end,
    RevenantDriver = function() return L("hud.damage.revenant_driver", "Revenant Driver") end,
    RevenantGunner = function() return L("hud.damage.revenant_gunner", "Revenant Gunner") end,
    Wraith = function() return L("hud.damage.wraith", "Wraith") end,
    WraithAntiinfantry = function() return L("hud.damage.wraith_anti_infantry", "Wraith Anti-Infantry") end,
    Banshee = function() return L("hud.damage.banshee", "Banshee") end,
    BansheeBomb = function() return L("hud.damage.banshee_bomb", "Banshee Bomb") end,
    Seraph = function() return L("hud.damage.seraph", "Seraph") end,
    Mongoose = function() return L("hud.damage.mongoose", "Mongoose") end,
    WarthogDriver = function() return L("hud.damage.warthog_driver", "Warthog Driver") end,
    WarthogGunner = function() return L("hud.damage.warthog_gunner", "Warthog Gunner") end,
    WarthogGunnerGauss = function() return L("hud.damage.warthog_gunner_gauss", "Warthog Gunner Gauss") end,
    WarthogGunnerRocket = function() return L("hud.damage.warthog_gunner_rocket", "Warthog Gunner Rocket") end,
    Scorpion = function() return L("hud.damage.scorpion", "Scorpion") end,
    ScorpionGunner = function() return L("hud.damage.scorpion_gunner", "Scorpion Gunner") end,
    FalconDriver = function() return L("hud.damage.falcon_driver", "Falcon Driver") end,
    FalconGunner = function() return L("hud.damage.falcon_gunner", "Falcon Gunner") end,
    FallingDamage = function() return L("hud.damage.falling_damage", "Falling Damage") end,
    CollisionDamage = function() return L("hud.damage.collision_damage", "Collision Damage") end,
    Melee = function() return L("hud.damage.melee", "Melee") end,
    Explosion = function() return L("hud.damage.explosion", "Explosion") end,
    BirthdayPartyExplosion = function() return L("hud.damage.birthday_party_explosion", "Birthday Party Explosion") end,
    Flag = function() return L("hud.damage.flag", "Flag") end,
    Bomb = function() return L("hud.damage.bomb", "Bomb") end,
    BombExplosion = function() return L("hud.damage.bomb_explosion", "Bomb Explosion") end,
    Ball = function() return L("hud.damage.ball", "Ball") end,
    Teleporter = function() return L("hud.damage.teleporter", "Teleporter") end,
    TransferDamage = function() return L("hud.damage.transfer_damage", "Transfer Damage") end,
    ArmorLockCrush = function() return L("hud.damage.armor_lock_crush", "Armor Lock Crush") end,
    Airstrike = function() return L("hud.damage.airstrike", "Airstrike") end,
    HumanTurret = function() return L("hud.damage.human_turret", "Human Turret") end,
    PlasmaCannon = function() return L("hud.damage.plasma_cannon", "Plasma Cannon") end,
    PlasmaMortar = function() return L("hud.damage.plasma_mortar", "Plasma Mortar") end,
    PlasmaTurret = function() return L("hud.damage.plasma_turret", "Plasma Turret") end,
    ShadeTurret = function() return L("hud.damage.shade_turret", "Shade Turret") end,
    Excavator = function() return L("hud.damage.excavator", "Excavator") end,
    Smg = function() return L("hud.damage.smg", "SMG") end,
    BattleRifle = function() return L("hud.damage.battle_rifle", "Battle Rifle") end,
    Carbine = function() return L("hud.damage.carbine", "Carbine") end,
    BeamRifle = function() return L("hud.damage.beam_rifle", "Beam Rifle") end,
    FlakCannon = function() return L("hud.damage.flak_cannon", "Flak Cannon") end,
    MissleLauncher = function() return L("hud.damage.missile_launcher", "Missile Launcher") end,
    BruteShot = function() return L("hud.damage.brute_shot", "Brute Shot") end,
    FlameThrower = function() return L("hud.damage.flame_thrower", "Flame Thrower") end,
    SentinalGun = function() return L("hud.damage.sentinel_gun", "Sentinel Gun") end,
    ClaymoreGrenade = function() return L("hud.damage.claymore_grenade", "Claymore Grenade") end,
    FirebombGrenade = function() return L("hud.damage.firebomb_grenade", "Firebomb Grenade") end,
    ElephantTurret = function() return L("hud.damage.elephant_turret", "Elephant Turret") end,
    SpectreDriver = function() return L("hud.damage.spectre_driver", "Spectre Driver") end,
    SpectreGunner = function() return L("hud.damage.spectre_gunner", "Spectre Gunner") end,
    Tank = function() return L("hud.damage.tank", "Tank") end,
    Chopper = function() return L("hud.damage.chopper", "Chopper") end,
    Hornet = function() return L("hud.damage.hornet", "Hornet") end,
    Mantis = function() return L("hud.damage.mantis", "Mantis") end,
    Mauler = function() return L("hud.damage.mauler", "Mauler") end,
    SentinelBeam = function() return L("hud.damage.sentinel_beam", "Sentinel Beam") end,
    SentinelRPG = function() return L("hud.damage.sentinel_rpg", "Sentinel RPG") end,
    ProximityMine = function() return L("hud.damage.proximity_mine", "Proximity Mine") end,
    Forklift = function() return L("hud.damage.forklift", "Forklift") end,
    Sabre = function() return L("hud.damage.sabre", "Sabre") end,
    Unknown = function() return L("hud.damage.unknown", "Unknown") end,
}
-- The simulation's spelling can differ from the damage tag's.
LABELS.WraithAntiInfantry = LABELS.WraithAntiinfantry
LABELS.MissileLauncher = LABELS.MissleLauncher
LABELS.SentinelGun = LABELS.SentinalGun
LABELS.MarksmanRifle = LABELS.Marksman_rifle

--- Custom damage types still get their readable tag in every language.
function Icons.label(kind)
    if not kind then return nil end
    if LABELS[kind] then return LABELS[kind]() end
    return (kind:gsub("(%l)(%u)", "%1 %2"):gsub("_", " "))
end

--- What a kill line shows between the names: { weapon = texture path (the
--- game's), glyph = our glyph in the weapon's place, mod = our glyph after
--- it, note = the weapon's name when there is no picture for it }.
function Icons.forKill(damageTag, modifier)
    local kind = Icons.damageType(damageTag)
    local shown = {}
    if modifier == SILENT_MELEE or modifier == ASSASSINATION then
        shown.glyph = "Assassination"
    elseif kind and Icons.WEAPONS[kind] then
        shown.weapon = Icons.WEAPONS[kind]
    elseif kind and Icons.DAMAGE_GLYPHS[kind] then
        shown.glyph = Icons.DAMAGE_GLYPHS[kind]
    elseif kind then
        shown.note = Icons.label(kind)
    end
    shown.mod = Icons.MODIFIERS[modifier]
    -- A splatter by a vehicle with no silhouette already shows the splat.
    if shown.mod == "Splatter" and shown.glyph == "Splatter" then shown.mod = nil end
    if not (shown.weapon or shown.glyph or shown.note) then
        shown.glyph = shown.mod or "Skull"
        if shown.glyph == shown.mod then shown.mod = nil end
    end
    return shown
end

--------------------------------------------------------------------------------
-- Loading (in the game)
--------------------------------------------------------------------------------

local missing = {}     -- object path -> true once a load failed
local found = {}       -- object path -> the object, while it is valid

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v == true
end

--- "/Game/A/B/T_X" -> "/Game/A/B/T_X.T_X".
local function objectPath(path)
    if path:find("%.") then return path end
    return path .. "." .. path:match("([^/]+)$")
end

local systemLibrary
function Icons.system()
    if not valid(systemLibrary) then
        systemLibrary = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
    end
    return systemLibrary
end

-- Let Unreal resolve a soft reference against resident objects. A missing
-- medal can take tens of milliseconds to rule out with StaticFindObject.
-- A normal miss must go straight to the image's asynchronous stream.
local function resolve(full)
    local k = Icons.system()
    local ref = k:Conv_SoftObjPathToSoftObjRef(k:MakeSoftObjectPath(full))
    return k:Conv_SoftObjectReferenceToObject(ref)
end

--- Resolve a full path without loading a package. Only use the slow
--- UE4SS search if the engine lacks the soft reference binding.
function Icons.resident(full)
    -- The split layout and dynamically built instruments use the same
    -- handful of native classes and defaults over and over. Never pin a
    -- world, a transient widget or a missing path in this cache.
    local native = full:sub(1, 8) == "/Script/"
    local cached = native and found[full]
    if cached and valid(cached) then return cached end
    local ok, obj = pcall(resolve, full)
    if not ok then ok, obj = pcall(StaticFindObject, full) end
    if native and ok and valid(obj) then found[full] = obj end
    if ok then return obj end
end

local function load(full)
    local k = Icons.system()
    return k:LoadAsset_Blocking(k:Conv_SoftObjPathToSoftObjRef(k:MakeSoftObjectPath(full)))
end

--- The asset at `path`, loaded once. The object found is kept and checked
--- with IsValid before each use: StaticFindObject by path costs ~2 ms in
--- UE4SS (19 ms the first time), and a feed line needs half a dozen, so
--- finding them every time held the game thread 50-80 ms per kill (two
--- PCs, 2026-10-17). An object no brush holds may still be collected; it is
--- then found, or loaded, again.
function Icons.load(path, residentOnly)
    local full = objectPath(path)
    local hit = found[full]
    if hit and valid(hit) then return hit end
    if missing[full] then return nil end
    local obj = Icons.resident(full)
    if valid(obj) then
        found[full] = obj
        return obj
    end
    if residentOnly then return nil end
    local ok
    ok, obj = pcall(load, full)
    if ok and valid(obj) then
        found[full] = obj
        return obj
    end
    missing[full] = true
    return nil
end

-- A first medal can arrive in ReceiveTick. Never block that hook on a
-- cold package. Use the same UImage streaming request as WBP_Medals_Entry.
function Icons.stream(image, path)
    local ok = pcall(function()
        local k = Icons.system()
        image:SetBrushFromSoftTexture(k:Conv_SoftObjPathToSoftObjRef(k:MakeSoftObjectPath(objectPath(path))), false)
    end)
    return ok
end

-- Check the brush, not just the request. A recycled UImage can still
-- hold the previous medal until Unreal completes the load.
function Icons.bound(image, path)
    local ok, resource = pcall(function() return image.Brush.ResourceObject end)
    if ok and valid(resource) then
        local read, name = pcall(function() return resource:GetFullName() end)
        local full = objectPath(path)
        if read and name and name:sub(-#full) == full then
            found[full] = resource
            return true
        end
    end
    return false
end

-- Incident -> texture asset and DT_Medals row, the row the medal has in
-- game_incident / survival_game_incident (plus the four older laser
-- awards in docs/re/medals.md). Never construct a path from event text.
-- The VIP incident names a row the table does not have; its art and name
-- are in vip_player_kill_vip. The two Infection survival awards have rows
-- with no art (Undefined), so they are not here.
local MEDALS = {
    ["10_in_a_row"] = { "T_Medals_Spree_KillingFrenzy", "medal_kill_spree_10" },
    ["15_in_a_row"] = { "T_Medals_Spree_RunningRiot", "medal_kill_spree_15" },
    ["20_in_a_row"] = { "T_Medals_Spree_Rampage", "medal_kill_spree_20" },
    ["25_in_a_row"] = { "T_Medals_Spree_Untouchable", "medal_kill_spree_25" },
    ["30_in_a_row"] = { "T_Medals_Spree_Invincible", "medal_kill_spree_30" },
    ["35_in_a_row"] = { "T_Medals_Spree_Inconceivable", "medal_kill_spree_35" },
    ["40_in_a_row"] = { "T_Medals_Legendary_Unfrigginbelievable", "medal_kill_spree_40" },
    ["5_in_a_row"] = { "T_Medals_Spree_KillingSpree", "medal_kill_spree_5" },
    ["assassination_kill"] = { "T_Medals_Style_BeatDown", "medal_bashbehind_kill" },
    ["assist"] = { "T_Medals_Style_Assist", "assist" },
    ["assist_10x"] = { "T_Medals_Spree_Sidekick", "assist_10" },
    ["assist_15x"] = { "T_Medals_Spree_SecondGunman", "assist_15" },
    ["assist_5x"] = { "T_Medals_Spree_AssistSpree", "assist_5" },
    ["avenger"] = { "T_Medals_Style_Avenger", "avenger" },
    ["ball_carrier_kill"] = { "T_Medals_Objective_OddballKill", "medal_oddball_player_kill_oddball" },
    ["beamrifle_5x"] = { "T_Medals_Style_BeamRifle", "medal_beamrifle_5" },
    ["bomb_carrier_kill"] = { "T_Medals_Objective_KilledBombCarrier", "medal_assault_player_kill_carrier" },
    ["bomb_planted"] = { "T_Medals_Objective_BombPlanted", "medal_assault_bomb_planted" },
    ["close_call"] = { "T_Medals_Style_CloseCall", "berserker" },
    ["driver_assist_gunner"] = { "T_Medals_Style_Wheelman", "medal_driver_assist_gunner" },
    ["emp_assist"] = { "T_Medals_Style_EMPBlast", "emp_assist" },
    ["extermination"] = { "T_Medals_Legendary_Extermination", "medal_extermination" },
    ["finishing_move_kill"] = { "T_Medals_Style_Assassin", "assassination" },
    ["firebird"] = { "T_Medals_Style_Firebird", "firebird" },
    ["first_blood"] = { "T_Medals_Style_FirstStrike", "first_blood" },
    ["flag_scored"] = { "T_Medals_Objective_FlagScore", "medal_ctf_flag_captured" },
    ["flagcarrier_kill"] = { "T_Medals_Objective_KilledFlagCarrier", "medal_ctf_flag_player_kill_carrier" },
    ["fuelrod_5x"] = { "T_Medals_Style_FuelRod", "medal_fuelrod_5" },
    ["gravity_hammer_10x"] = { "T_Medals_Spree_DreamCrusher", "hammer_kill_10x" },
    ["gravity_hammer_15x"] = { "T_Medals_Spree_WreckingCrew", "medal_hammerkill_15" },
    ["gravity_hammer_5x"] = { "T_Medals_Spree_HammerSpree", "hammer_kill_5x" },
    ["headshot_kill"] = { "T_Medals_Style_Headshot", "headshot_kill" },
    ["hero"] = { "T_Medals_Style_Hero", "survival_hero" },
    ["highjack"] = { "T_Medals_Style_Highjack", "medal_vehicle_hijack" },
    ["infection_10x"] = { "T_Medals_Objective_HellsJanitor", "medal_zombie_10" },
    ["infection_15x"] = { "T_Medals_Objective_HellJumper", "medal_zombie_15" },
    ["infection_5x"] = { "T_Medals_Objective_ZombieKillingSpree", "medal_zombie_5" },
    ["juggernaut_10x"] = { "T_Medals_Objective_Unstoppable", "medal_juggernaut_10" },
    ["juggernaut_15x"] = { "T_Medals_Objective_NeverDie", "medal_juggernaut_15" },
    ["juggernaut_5x"] = { "T_Medals_Objective_JuggernautSpree", "medal_juggernaut_5" },
    ["juggernaut_kill"] = { "T_Medals_Objective_KilledJuggernaut", "medal_juggernaut_player_kill_juggernaut" },
    ["kill_from_the_grave"] = { "T_Medals_Style_KillFromTheGrave", "medal_deadplayer_kill_player" },
    ["kill_with_flag"] = { "T_Medals_Objective_FlagKill", "medal_ctf_flag_carrier_kill_player" },
    ["kill_with_oddball"] = { "T_Medals_Objective_OddballKill", "medal_oddball_carrier_kill_player" },
    ["killjoy"] = { "T_Medals_Style_Killjoy", "medal_player_kill_spreeplayer" },
    ["koth_spree"] = { "T_Medals_Objective_HailToTheKing", "medal_koth_5" },
    ["laser_10x"] = { "T_Medals_Spree_RedMenace", "laser_10" },
    ["laser_15x"] = { "T_Medals_Spree_Sunburst", "laser_15" },
    ["laser_5x"] = { "T_Medals_Spree_LaserSpree", "laser_5" },
    ["laser_kill"] = { "T_Medals_Style_LaserKill", "medal_spartanlaser_kill" },
    ["lifesaver"] = { "T_Medals_Style_Protector", "lifesaver" },
    ["melee_kill"] = { "T_Medals_Style_Pummel", "medal_bash_kill" },
    ["multikill_x10"] = { "T_Medals_Legendary_Killionaire", "medal_multikill_10" },
    ["multikill_x2"] = { "T_Medals_Kills_DoubleKill", "medal_multikill_2" },
    ["multikill_x3"] = { "T_Medals_Kills_TripleKill", "medal_multikill_3" },
    ["multikill_x4"] = { "T_Medals_Kills_Overkill", "medal_multikill_4" },
    ["multikill_x5"] = { "T_Medals_Kills_Killtacular", "medal_multikill_5" },
    ["multikill_x6"] = { "T_Medals_Kills_Killtrocity", "medal_multikill_6" },
    ["multikill_x7"] = { "T_Medals_Kills_Killmanjaro", "medal_multikill_7" },
    ["multikill_x8"] = { "T_Medals_Kills_Killtastrophe", "medal_multikill_8" },
    ["multikill_x9"] = { "T_Medals_Kills_Killpocalypse", "medal_multikill_9" },
    ["opportunist_kill"] = { "T_Medals_Style_ReloadThis", "opportunist" },
    ["perfection"] = { "T_Medals_Legendary_Perfection", "medal_perfection" },
    ["pull_kill"] = { "T_Medals_Style_Pull", "pull_kill" },
    ["revenge_kill"] = { "T_Medals_Style_Revenge", "revenge" },
    ["rocket_5x"] = { "T_Medals_Style_Rocket", "medal_rocket_5" },
    ["second_wind"] = { "T_Medals_Style_Rejection", "second_wind" },
    ["shotgun_10x"] = { "T_Medals_Spree_OpenSeason", "medal_shotgun_10" },
    ["shotgun_15x"] = { "T_Medals_Spree_BuckWild", "medal_shotgun_15" },
    ["shotgun_5x"] = { "T_Medals_Spree_ShotgunSpree", "medal_shotgun_5" },
    ["shotgun_kill_sword"] = { "T_Medals_Style_Bulltrue", "medal_shotgun_kill_sword" },
    ["showstopper"] = { "T_Medals_Style_Showstopper", "showstopper" },
    ["skullamanjaro"] = { "T_Medals_Legendary_Skullamanjaro", "skullamanjaro" },
    ["skyjack"] = { "T_Medals_Style_Skyjack", "medal_aircraft_hijack" },
    ["sniper_10x"] = { "T_Medals_Spree_SharpShooter", "medal_sniper_10" },
    ["sniper_15x"] = { "T_Medals_Spree_BeTheBullet", "medal_sniper_15" },
    ["sniper_5x"] = { "T_Medals_Spree_SniperSpree", "medal_sniper_5" },
    ["sniper_headshot_kill"] = { "T_Medals_Style_SniperKill", "medal_sniper_kill" },
    ["splatter_10x"] = { "T_Medals_Spree_VehicularManslaughter", "medal_splatter_10" },
    ["splatter_15x"] = { "T_Medals_Spree_SundayDriver", "medal_splatter_15" },
    ["splatter_5x"] = { "T_Medals_Spree_SplatterSpree", "medal_splatter_5" },
    ["splatter_kill"] = { "T_Medals_Style_Splatter", "medal_vehicle_impact_kill" },
    ["sprinting_kill"] = { "T_Medals_Style_Headcase", "sprinting_kill" },
    ["sticky_grenade_10x"] = { "T_Medals_Spree_StickyFingers", "sticky_grenade_10x" },
    ["sticky_grenade_15x"] = { "T_Medals_Spree_Corrected", "medal_sticky_15" },
    ["sticky_grenade_5x"] = { "T_Medals_Spree_StickSpree", "sticky_grenade_5x" },
    ["sticky_grenade_kill"] = { "T_Medals_Style_GrenadeStick", "medal_stickygrenade_kill" },
    ["supercombine_kill"] = { "T_Medals_Style_NeedleKill", "supercombine_kill" },
    ["survival_1000_in_a_row"] = { "T_Medals_Legendary_Unfrigginbelievable", "ff_medal_kill_spree_1000" },
    ["survival_100_in_a_row"] = { "T_Medals_Spree_Invincible", "ff_medal_kill_spree_100" },
    ["survival_10_in_a_row"] = { "T_Medals_Spree_KillingSpree", "ff_medal_kill_spree_10" },
    ["survival_20_in_a_row"] = { "T_Medals_Spree_KillingFrenzy", "ff_medal_kill_spree_20" },
    ["survival_30_in_a_row"] = { "T_Medals_Spree_RunningRiot", "ff_medal_kill_spree_30" },
    ["survival_40_in_a_row"] = { "T_Medals_Spree_Rampage", "ff_medal_kill_spree_40" },
    ["survival_500_in_a_row"] = { "T_Medals_Spree_Inconceivable", "ff_medal_kill_spree_500" },
    ["survival_50_in_a_row"] = { "T_Medals_Spree_Untouchable", "ff_medal_kill_spree_50" },
    ["sword_10x"] = { "T_Medals_Spree_SliceNDice", "medal_sword_10" },
    ["sword_15x"] = { "T_Medals_Spree_CuttingCrew", "medal_sword_15" },
    ["sword_5x"] = { "T_Medals_Spree_SwordSpree", "medal_sword_5" },
    ["vip_kill"] = { "T_Medals_Objective_KilledVIP", "vip_player_kill_vip" },
    ["wheelman_10x"] = { "T_Medals_Spree_RoadHog", "wheelman_10" },
    ["wheelman_15x"] = { "T_Medals_Spree_RoadRage", "wheelman_15" },
    ["wheelman_5x"] = { "T_Medals_Spree_WheelmanSpree", "wheelman_5" },
    ["wingman_10x"] = { "T_Medals_Spree_Wingman", "wingman_10x" },
    ["wingman_15x"] = { "T_Medals_Spree_Broseidon", "wingman_15x" },
    ["wingman_5x"] = { "T_Medals_Spree_SpawnSpree", "wingman_5x" },
    ["yoink"] = { "T_Medals_Style_Yoink", "yoink" },
    ["zombie_kill_10x"] = { "T_Medals_Objective_Undying", "medal_survivor_10" },
    ["zombie_kill_15x"] = { "T_Medals_Objective_Ironman", "medal_survivor_15" },
    ["zombie_kill_5x"] = { "T_Medals_Objective_Survivor", "medal_survivor_5" },
}

function Icons.medalPath(name)
    local medal = MEDALS[name]
    return medal and MEDAL_DIR .. medal[1]
end

--- The DT_Medals row of medal incident `name`: what the game's own medal
--- display takes (Scripts/native_medals.lua). Nil for anything without one.
function Icons.medalRow(name)
    local medal = MEDALS[name]
    return medal and medal[2]
end

function Icons.glyph(name)
    return name and Icons.load(GLYPH_DIR .. "T_MJHud_" .. name) or nil
end

--- The game's icon material, for a weapon Image's brush.
function Icons.material()
    return Icons.load(ICON_MATERIAL)
end

--- A texture's width over its height (the weapon silhouettes are wide).
function Icons.aspect(tex)
    local ok, w, h = pcall(function() return tex:Blueprint_GetSizeX(), tex:Blueprint_GetSizeY() end)
    if ok and type(w) == "number" and type(h) == "number" and h > 0 then return w / h end
    return 1
end

--- The game's fonts: Oxanium (the menus' squared face) and Normative Pro.
function Icons.font(name)
    return Icons.load(FONT_DIR .. "Font_" .. name)
end

return Icons
