-- Run from the repo root with Lua 5.4. Exercise the real team hooks with
-- a pooled biped, a split-screen pawn and the parts the CU5 game supplies.
local Teams = dofile("mods/MJOLNIRLevelLoader/Scripts/teams.lua")
local Shields = dofile("mods/MJOLNIRLevelLoader/Scripts/shields.lua")

local function eq(got, want, note)
    assert(got == want, (note or "value") .. " expected " .. tostring(want) .. ", got " .. tostring(got))
end

local gold, high, short = Shields.hit(1)
local _, low, long = Shields.hit(0.1)
local over, bright, duration = Shields.hit(1.2)
local pop, max, brief = Shields.hit(0, true, true)
assert(high < low and low < max and short < long and brief < short)
assert(gold == pop and over ~= gold and bright > high and duration > long)
eq(Shields.hit(0.9, true), over)
eq(Shields.hit(0), nil)
eq(Shields.hit(nil), nil)
eq(Shields.hit(0/0), nil)
eq(Shields.fade(0.1, short), 1)
eq(Shields.fade(short, short), 0)
assert(Shields.fade(0.2, short) > Shields.fade(0.5, short))

local function finish(variant, side, slot, name)
    local s, path = Teams.teamFinish(variant, side)
    eq(s, slot, variant)
    assert(path:find("/OG_Color/" .. name .. "." .. name, 1, true))
end
finish("Default", "red", "MI_Chief_Armor", "MI_Chief_Armor_Red")
finish("None", "blue", "MI_Chief_Armor", "MI_Chief_Armor_Blue")
finish("MKV_Gray_001", "red", "MI_Chief_Armor", "MI_Chief_Armor_Red")
finish("og_001", "blue", "MkV_Classic", "MI_Spartans_MkV_Classic_ColorTint_Blue")
finish("Classic_CYAN_001", "red", "MkV_Classic", "MI_Spartans_MkV_Classic_ColorTint_Red")
eq(Teams.teamFinish("Ship_001", "red"), nil)
eq(Teams.teamFinish("default", "green"), nil)

local now, jobs, hooks = 0, {}, {}
function FName(s) return { ToString = function() return s end } end
function ExecuteInGameThreadWithDelay(ms, fn)
    jobs[#jobs + 1] = { at = now + ms, run = fn }
end
function ExecuteInGameThread(fn) ExecuteInGameThreadWithDelay(0, fn) end
local function advance(ms)
    local to = now + ms
    while true do
        table.sort(jobs, function(a, b) return a.at < b.at end)
        if not jobs[1] or jobs[1].at > to then break end
        now = jobs[1].at
        table.remove(jobs, 1).run()
    end
    now = to
end
function RegisterHook(path, fn)
    local key = path:match(":([^:]+)$")
    assert(not hooks[key], "duplicate hook")
    hooks[key] = fn
end
local function fire(name, a, delta)
    assert(hooks[name], name)({ get = function() return a end }, delta and { get = function() return delta end })
end

local function object(name)
    local o = { name = name }
    function o:IsValid() return not self.gone end
    function o:GetFullName() return self.name end
    function o:GetFName() return FName(self.name:match("[^./]+$")) end
    function o:GetAddress() return self end
    return o
end
local function mid(name, parent)
    local m = object(name:ToString())
    m.Parent = parent
    function m:SetScalarParameterValue(key, v) self[key:ToString()] = v end
    function m:SetVectorParameterValue(key, v)
        self.vectors = (self.vectors or 0) + 1
        self[key:ToString()] = v
    end
    return m
end
local world, env, mode = object("World"), {}, "team_slayer"
local assets = {}
local function asset(path)
    if not assets[path] then assets[path] = object(path) end
    return assets[path]
end
asset("/Script/Engine.Default__KismetSystemLibrary").GetGameTimeInSeconds = function() return now / 1000 end
asset("/Script/Engine.Default__KismetMaterialLibrary").CreateDynamicMaterialInstance =
    function(_, _, parent, name) return mid(name, parent) end

local function actor(name)
    local a = object(name)
    a.skeletal, a.static = {}, {}
    function a:GetWorld() return world end
    function a:GetClass() return asset("/Game/Blueprints/BP_MeteoritePawn.BP_MeteoritePawn_C") end
    function a:K2_GetComponentsByClass(cls)
        if cls == asset("/Script/Engine.SkeletalMeshComponent") then return self.skeletal end
        return self.static
    end
    return a
end
local function part(a, class, mat, slot)
    local c = object(class)
    c.mat, c.mesh = mat, object(class .. "_asset")
    function c:GetClass() return asset(class) end
    function c:GetOwner() return a end
    function c:GetMaterialIndex(key) return key:ToString() == slot and 1 or -1 end
    function c:GetMaterial(i) eq(i, 1) return self.mat end
    function c:SetMaterial(i, value) eq(i, 1) self.mat = value end
    function c:GetSkeletalMeshAsset() return self.mesh end
    local list = class:find("Static") and a.static or a.skeletal
    list[#list + 1] = c
    return c
end
local function biped(name, side, variant)
    local a = actor(name)
    a.body, a.GameplayCount, a.vitality = object("leader"), 1, 1
    a.variant, a.side, a.created = variant, side, 0
    a.BlamMeshSynchronization = { GetVariantName = function() return FName(a.variant) end }
    a.BlamGameTeam = { GetGameTeamString = function() return FName("EBlamMultiplayerTeam::" .. a.side) end }
    a.BlamUnit = object(name .. "_unit")
    function a.BlamUnit:IsActiveCamouflageActive() return a.camo end
    a.BlamObjectDamage = object(name .. "_damage")
    function a.BlamObjectDamage:IsDead() return a.dead end
    function a.BlamObjectDamage:GetShieldVitality() return a.vitality end
    function a:AddComponentByClass(cls)
        eq(cls, asset("/Script/Engine.SkeletalMeshComponent"))
        self.created = self.created + 1
        local c = part(self, "SkeletalMeshComponent")
        self.shell = c
        function c:SetVisibility(v) self.bVisible = v end
        function c:SetCollisionEnabled(v) eq(v, 0) end
        function c:SetCastShadow(v) eq(v, false) end
        function c:SetOwnerNoSee(v) eq(v, true) end
        function c:SetSkeletalMeshAsset(v) self.mesh = v end
        function c:SetLeaderPoseComponent(v) eq(v, a.body) end
        function c:CreateDynamicMaterialInstance(i, parent, id)
            eq(i, 0)
            self.rim = mid(id, parent)
            return self.rim
        end
        function c:SetOverlayMaterial(v) self.overlay = v end
        function c:K2_DestroyComponent() self.gone = true end
        return c
    end
    return a
end

-- The native reader may authoritatively hide a biped, or lose its weak
-- binding. Only an unavailable reader permits another lookup through Lua.
do
    local b = biped("native", "Red", "stone_001")
    local r = { actor = b, key = b:GetFullName() }
    local bindings, state = 0, "visible"
    local reader = Shields.new({
        bind = function(owner, damage, unit)
            eq(owner, b)
            eq(damage, b.BlamObjectDamage)
            eq(unit, b.BlamUnit)
            bindings = bindings + 1
            if state ~= "unsupported" then return bindings end
        end,
        read = function(id, vitality)
            eq(vitality, true)
            if id == 1 and state == "expired" or state == "unsupported" or state == "unavailable" then return end
            if state == "hidden" then return false end
            return true, 1.25
        end,
    })
    eq(reader.vitality(r), 1.25, "native vitality")
    state = "hidden"
    eq(reader.vitality(r), nil, "hidden never falls through to visible Lua state")
    eq(bindings, 1)
    state = "expired"
    eq(reader.vitality(r), 1.25, "expired slot rebound")
    eq(bindings, 2)
    state, b.name = "unsupported", "reused"
    eq(reader.vitality(r), nil, "slot now belongs to another actor")
    eq(bindings, 2)
    b.name = r.key
    eq(reader.vitality(r), 1, "missing binding falls back")
    b.vitality = 0.3
    eq(reader.vitality(r), 0.3)
    eq(bindings, 3, "fallback reused for this life")
    state = "unavailable"
    eq(reader.vitality({ actor = b, key = r.key }), 0.3, "initial read unavailable")
    eq(bindings, 4)
end

local a, stone = biped("guest", "Blue", "None"), biped("host", "Red", "stone_001")
local dormant = biped("unused", "Blue", "stone_001")
dormant.GameplayCount = 0
local teamReads = 0
function dormant.BlamGameTeam:GetGameTeamString()
    teamReads = teamReads + 1
    return FName("EBlamMultiplayerTeam::Blue")
end
local pawn, original = actor("pawn"), asset("MI_Chief_Armor")
function pawn:GetBlamObjectActor() return a end
local body = part(a, "BPC_SkeletalMesh_C", original, original.name)
local plate = part(a, "BPC_StaticMesh_C", original, original.name)
local helmet = part(a, "BPC_StaticMesh_C", asset("Special"), original.name)
local arms = part(pawn, "BPC_FP_SkeletalMesh_C", original, original.name)
local shadow = part(pawn, "BPC_FP_ShadowSkeletalMesh_C", original, original.name)
local stock = part(a, "BPC_TranslucentSkeletalMesh_C", asset("stock"))
local other = part(stone, "BPC_SkeletalMesh_C", original, original.name)
function FindAllOf() return { a, stone, dormant } end
env.Current = { furnished = true, level = { multiplayer = true }, world = world }
env.variant = function() return mode end
env.getPawn = function(i) if not i or i == 2 then return pawn end end
env.findObject, env.resolveMesh, env.shields = asset, asset, Shields
env.mayArm = function() return true end
env.Log = function(s) assert(s:find("hooked", 1, true), s) end
Teams.init(env)
Teams.cu5 = true
for _ = 1, 12 do Teams.armorTick() end
local c = a.shell
eq(c.mesh, stock.mesh)
eq(stock.mat, asset("stock"))
eq(body.mat:GetFName():ToString(), "MI_Chief_Armor_Blue")
eq(arms.mat, body.mat)
eq(plate.mat, body.mat)
eq(shadow.mat, original)
eq(helmet.mat, asset("Special"))
eq(other.mat, original)
assert(stone.shell.mesh.name:find("SK_Spartans_Shield_Default"))
assert(c.bVisible and c.rim["Shield Color Primary"].B > 1)
assert(stone.shell.bVisible and stone.shell.rim["Shield Color Primary"].R > 1)
eq(pawn.shell, nil)
eq(#jobs, 0)
eq(teamReads, 0, "inactive pool skipped")
eq(dormant.shell, nil)
dormant.GameplayCount = 1
Teams.armorTick()
assert(teamReads > 0 and dormant.shell.bVisible, "silent reuse picked up")
dormant.GameplayCount = 0
Teams.armorTick()
eq(dormant.shell.bVisible, false)

local hit, depleted = "HandleShieldDamage", "Async_ShieldDepleted"
fire(hit, a)
fire(hit, a)
eq(#jobs, 1, "burst coalesced")
table.remove(jobs, 1).run() -- UE4SS dispatching before the world clock advances
eq(c.overlay, nil)
a.vitality = 0.2
advance(25)
local pulse = c.overlay
local _, peak = Shields.hit(a.vitality)
eq(pulse.ShieldHealth, 1 - peak, "post-hit reading")
eq(pulse["Shield Color Primary"], gold)
advance(350)
assert(pulse.ShieldHealth > 1 - peak and pulse.ShieldHealth < 1)
a.vitality = 1.05
fire(hit, a)
a.vitality = 0.9
fire(hit, stone)
eq(#jobs, 2, "the two targets share one pending dispatch plus the existing fade")
advance(40)
eq(c.overlay, pulse)
eq(pulse["Shield Color Primary"], over, "crossed the overshield boundary")
eq(#jobs, 1, "one fade timer for both players")
-- Sometimes CU5 has already applied the damage when the hook fires.
a.vitality = 0.94
fire(hit, a, 0.12142857)
advance(40)
eq(pulse["Shield Color Primary"], over, "late overshield event")
eq(pulse.vectors, 4, "two colors written once each to both parameters")
eq(c.rim.vectors, 2, "no repeated team color writes")
a.vitality = 0.82
fire(hit, a, 0.12)
advance(40)
eq(pulse["Shield Color Primary"], gold, "ordinary hit after overshield")
a.vitality = 0.78
fire(hit, a, 0.12)
fire(hit, a, 0.12)
advance(40)
eq(pulse["Shield Color Primary"], over, "late overshield burst")
a.vitality = 0.75714290
fire(hit, a, 0.12142857)
fire(hit, a, 0.12142857)
advance(40)
eq(pulse["Shield Color Primary"], gold, "float rounding from full shield")
fire(depleted, a)
fire(hit, a)
a.vitality = 0
advance(40)
eq(pulse.ShieldHealth, 0)
eq(pulse["Shield Color Primary"], gold)
advance(1200)
eq(c.overlay, nil)
eq(#jobs, 0)
eq(a.created, 1)
assert(c.bVisible)
fire(hit, a)
advance(60)
eq(c.overlay, nil, "health only")
fire(hit, a, 0.03)
advance(50)
eq(c.overlay, pulse, "break without a separate depletion event")
eq(pulse.ShieldHealth, 0)
advance(550)
eq(c.overlay, nil, "break ends quickly")

a.vitality = 1
pulse.name = "MJ_ShieldPulse_2" -- the old slot now holds a different overlay
fire(hit, a)
advance(40)
assert(c.overlay and c.overlay ~= pulse)
a.bHidden = true
advance(150)
eq(c.overlay, nil)
eq(c.bVisible, false)
a.bHidden = false
Teams.armorTick()
eq(c.bVisible, true)
fire(hit, a)
a.camo = true
local masked = asset("MI_Chief_Armor_Blue_Masked")
body.mat = masked
fire("BndEvt__MasteryArmor_CamoChanged", a)
advance(100)
Teams.armorTick()
eq(body.mat, masked)
eq(c.overlay, nil)
eq(c.bVisible, false)
a.camo, body.mat = false, plate.mat
fire("BndEvt__MasteryArmor_CamoChanged", a)
advance(1)
eq(c.bVisible, true)
fire(hit, a)
advance(50)
a.dead = true
fire("HandleDeath", a)
eq(c.overlay, nil)
eq(c.bVisible, false)
a.GameplayCount = 0
fire("BP_OnGameplayEnd", a)
Teams.armorTick()
eq(c.bVisible, false)
a.dead, a.side, a.GameplayCount = false, "Red", 1
stock.mesh = object("different shell")
fire("BP_OnGameplayStart", a)
advance(600)
eq(c.mesh, stock.mesh)
eq(a.created, 1)
eq(body.mat:GetFName():ToString(), "MI_Chief_Armor_Red")
assert(c.rim["Shield Color Primary"].R > 1)
body.mat = original
Teams.armorTick()
eq(body.mat, plate.mat, "late mesh apply")
a.variant = "ship_001"
Teams.armorTick()
eq(plate.mat, original)
eq(body.mat, original)
eq(c.bVisible, true)

-- Classic has its own slot and no plates. Keep both its geometry and the
-- personal color the game put back on a subsequent regions change.
local classic = asset("MI_Spartans_MkV_Classic")
local classicBody = part(a, "BPC_SkeletalMesh_C", classic, "MkV_Classic")
a.variant = "og_001"
Teams.armorTick()
eq(classicBody.mat:GetFName():ToString(), "MI_Spartans_MkV_Classic_ColorTint_Red")
eq(plate.mat, original)
classicBody.mat = asset("new finish")
mode = "slayer"
Teams.armorTick()
eq(classicBody.mat, asset("new finish"))
eq(c.bVisible, false)
eq(stone.shell.bVisible, false, "no previous team rim on an unpainted set")
fire(hit, a)
advance(40)
assert(c.bVisible and c.overlay)
eq(c.rim.ShieldHealth, 1, "no slot-based FFA outline")
advance(1000)
eq(c.bVisible, false)
fire(hit, a)
fire("BP_OnGameplayStart", stone)
Teams.reset()
advance(1500)
assert(c.gone and stone.shell.gone)
eq(a.created, 1, "no stale callback after travel")
eq(stone.created, 1)
eq(#jobs, 0)
for _, special in ipairs({ "forge", "theater" }) do
    mode = special
    fire(hit, a)
    eq(#jobs, 0, special)
end
mode = "slayer"
env.Current.level.multiplayer = false
fire(hit, a)
eq(#jobs, 0, "no campaign changes")
print("Shield hits, team finishes, camouflage, pooling, split-screen and travel passed")
