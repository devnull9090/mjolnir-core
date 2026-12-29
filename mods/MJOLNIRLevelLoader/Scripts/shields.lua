-- A third-person team rim and a short afterglow on a shield hit. CU5's
-- Spartan already has a translucent mesh, but the game hides it between
-- hits, switches its overlay for overshield and uses slot 0 for camouflage.
-- Leave all three alone. A single follower uses the same skinned asset and
-- animation leader. Its own material draws the rim, its overlay the pulse.
local Shields = {}

local ENERGY = "/Game/FX/Library/Sandbox/equipment/EnergyShield/MI_SpartanEnergyShield.MI_SpartanEnergyShield"
-- Stone has no translucent mesh. The standard shell uses the same skeleton.
local DEFAULT = "/Game/FX/Meshes/Equipment/EnergyShield/SK_Spartans_Shield_Default.SK_Spartans_Shield_Default"
local IDENTITY = {
    Rotation = { X = 0, Y = 0, Z = 0, W = 1 },
    Translation = { X = 0, Y = 0, Z = 0 },
    Scale3D = { X = 1, Y = 1, Z = 1 },
}
local TEAM = {
    red = { R = 2.5, G = 0.012, B = 0.035, A = 1 },
    blue = { R = 0.015, G = 0.42, B = 3.4, A = 1 },
}
local GOLD = { R = 2.65, G = 1.05, B = 0.075, A = 1 }
local OVER = { R = 0.015, G = 5.5, B = 2.2, A = 1 }

-- ShieldHealth is a material input. At 1 the edge vanishes. The real
-- vitality is only read, in the same units as BP_BaseBipedActor (1 = full).
function Shields.hit(vitality, overshield, depleted)
    if depleted then return GOLD, 1, 0.46 end
    if type(vitality) ~= "number" or vitality ~= vitality or vitality <= 0 then return end
    if overshield or vitality > 1 then return OVER, 0.93, 1.05 end
    local lost = 1 - vitality
    return GOLD, 0.42 + 0.53 * lost, 0.78 + 0.16 * lost
end

function Shields.fade(elapsed, duration)
    local t = math.max(0, math.min(1, (elapsed - 0.10) / (duration - 0.10)))
    return (1 - t) ^ 2 * (1 + 2 * t)
end

local function valid(o) return o and o:IsValid() end

-- The biped pool includes dozens of hidden, unassigned actors. Camouflage
-- and death each have an immediate event as well as this slow repair check.
function Shields.cloaked(a)
    return a.isActiveCamoActive or a.BlamUnit:IsActiveCamouflageActive()
end

local function owned(r)
    local c = r.shell
    if not (valid(c) and valid(r.actor)) then return false end
    local owner = c:GetOwner()
    return valid(owner) and owner:GetAddress() == r.actor:GetAddress()
end

function Shields.new(env)
    local self, active = {}, {}
    local health = FName("ShieldHealth")
    local expansion = FName("Shield Base WPO")
    local primary, secondary = FName("Shield Color Primary"), FName("Shield Color Secondary")
    local scheduled = false

    -- One native query covers the pool, death, camouflage and (on a hit)
    -- vitality. A false answer is authoritative. Only nil means the weak
    -- binding expired, in which case revalidate before touching the actor.
    local function sample(r, wantVitality)
        if r.reader then
            local shown, value = env.read(r.reader, wantVitality)
            if shown ~= nil then return shown, value end
            r.reader, r.damageComponent, r.unitComponent = nil, nil, nil
        end
        local a = r.actor
        if not valid(a) or a.GameplayCount <= 0 or a.bHidden or a.isActiveCamoActive then return false end
        local damage, unit = r.damageComponent, r.unitComponent
        if not (valid(damage) and valid(unit)) then
            if a:GetFullName() ~= r.key then return false end
            damage, unit = a.BlamObjectDamage, a.BlamUnit
            if not (valid(damage) and valid(unit)) then return false end
            if env.bind and env.read then
                r.reader = env.bind(a:GetAddress(), damage:GetAddress(), unit:GetAddress())
                if r.reader then
                    local shown, value = env.read(r.reader, wantVitality)
                    if shown ~= nil then return shown, value end
                    r.reader = nil
                end
            end
            -- Older DLL or unsupported build. Keep the native functions
            -- bound for this life instead of reflecting them on each step.
            r.damageComponent, r.unitComponent = damage, unit
            r.readVitality, r.dead, r.camo = damage.GetShieldVitality, damage.IsDead, unit.IsActiveCamouflageActive
        end
        if r.dead(damage) or r.camo(unit) then return false end
        return true, wantVitality and r.readVitality(damage) or nil
    end

    local function setup(m, offset, brightness)
        m:SetScalarParameterValue(FName("ShieldStateVisible"), 1)
        m:SetScalarParameterValue(FName("ShieldHealthVisibility"), 1)
        m:SetScalarParameterValue(FName("Shield Base Opacity"), 0.06)
        m:SetScalarParameterValue(expansion, offset)
        m:SetScalarParameterValue(FName("Shield Fresnel Brightness"), brightness)
        m:SetScalarParameterValue(health, 1)
    end

    local function stop(r)
        active[r] = nil
        if r.flashing then
            r.flashing = nil
            if owned(r) then r.shell:SetOverlayMaterial(nil) end
        end
    end

    function self.hide(r)
        stop(r)
        if owned(r) then
            if r.rimTeam and valid(r.rim) then r.rim:SetScalarParameterValue(health, 1) end
            r.shell:SetVisibility(false, false)
        end
        r.rimTeam = nil
    end

    function self.release(r)
        stop(r)
        if owned(r) then r.shell:K2_DestroyComponent(r.shell) end
        r.shell, r.rim, r.flash, r.rimTeam = nil, nil, nil, nil
        r.leader, r.flashColor, r.lastHealth = nil, nil, nil
    end

    -- Resolve on spawn or a regions change, never per animation frame.
    local function bind(r)
        local actor = r.actor
        local body = actor.body
        if not valid(body) then return false end
        local mesh = env.shieldMesh(actor) or env.resolveMesh(DEFAULT)
        if not valid(mesh) then return false end
        if not owned(r) or not valid(r.rim) then
            self.release(r)
            local parent, cls = env.resolveMesh(ENERGY), env.skeletal()
            if not (valid(parent) and cls) then return false end
            local c = actor:AddComponentByClass(cls, false, IDENTITY, false)
            if not valid(c) then return false end
            r.shell = c
            c:SetVisibility(false, false)
            c:SetCollisionEnabled(0)
            c:SetCastShadow(false)
            c:SetOwnerNoSee(true)
            c:SetSkeletalMeshAsset(mesh)
            r.rim = c:CreateDynamicMaterialInstance(0, parent, FName("MJ_TeamShield"))
            if not valid(r.rim) then self.release(r) return false end
            setup(r.rim, 1.85, 5)
        else
            local old = r.shell:GetSkeletalMeshAsset()
            if not valid(old) or old:GetAddress() ~= mesh:GetAddress() then
                r.shell:SetSkeletalMeshAsset(mesh)
                r.leader = nil
            end
        end
        if r.leader ~= body:GetAddress() then
            r.shell:SetLeaderPoseComponent(body, true, false)
            r.leader = body:GetAddress()
        end
        return true
    end

    -- No persistent outline in free-for-all. Until the first hit those
    -- actors need no component either.
    function self.sync(r, team, changed, hit)
        local color = TEAM[team]
        if not color and not hit and not active[r] then
            if r.rimTeam then self.hide(r) end
            if changed and r.shell then r.needsBind = true end
            return false
        end
        -- A pulse just sampled visibility and vitality together.
        if not hit and not sample(r) then
            if changed then r.needsBind = true end
            if r.rimTeam or active[r] then self.hide(r) end
            return false
        end
        -- While attached the overlay and its component are held by the
        -- actor. Repeated hits only need the new strength and start time.
        if hit and active[r] and team == r.rimTeam and not r.needsBind and valid(r.shell) then return true end
        if changed or r.needsBind or not owned(r) or not valid(r.rim) then
            if not bind(r) then return false end
            r.needsBind = nil
        end
        if team ~= r.rimTeam then
            if color then
                r.rim:SetVectorParameterValue(primary, color)
                r.rim:SetVectorParameterValue(secondary, color)
            end
            r.rim:SetScalarParameterValue(health, color and 0.18 or 1)
            r.rimTeam = color and team or nil
        end
        if not r.shell.bVisible then r.shell:SetVisibility(true, false) end
        return true
    end

    local function strength(r, value)
        if r.lastHealth ~= value then
            r.setHealth(r.flash, health, value)
            r.lastHealth = value
        end
    end

    -- The stock shader supplies the moving pattern but has no time input
    -- for the envelope. One short timer for all currently lit players.
    -- Another round into a player resets their clock, never adds a timer.
    local function step(r, now)
        local t = now and now - r.start
        if not sample(r) then self.hide(r) return end
        if not t or t < 0 or t >= r.duration or not valid(r.flash) then
            if r.rimTeam then stop(r) else self.hide(r) end
            return
        end
        if t > 0.10 then strength(r, 1 - r.peak * Shields.fade(t, r.duration)) end
    end

    local function tick()
        scheduled = false
        local now = env.time()
        for r in pairs(active) do
            if not pcall(step, r, now) then pcall(self.hide, r) end
        end
        if next(active) then
            scheduled = true
            ExecuteInGameThreadWithDelay(40, tick)
        end
    end

    function self.vitality(r)
        local _, value = sample(r, true)
        return value
    end

    function self.pulse(r, team, hit, now)
        local a = r.actor
        local vitality = self.vitality(r)
        if not vitality then
            if r.rimTeam or r.flashing then self.hide(r) end
            return
        end
        -- Allow for float rounding when adding several hits back to a
        -- normal full shield. The overshield can expire within the burst.
        local over = hit.wasOver or a.isOvershieldActive or vitality + hit.damage > 1.0001
        -- A second break shortly after the first can skip the dedicated
        -- event. Require actual shield loss to exclude health-only hits.
        local depleted = hit.depleted or (vitality == 0 and hit.damage > 0)
        local color, peak, duration = Shields.hit(vitality, over, depleted)
        if not color or not self.sync(r, team, false, true) then return end
        now = now or env.time()
        if not now then return end
        -- Detached overlays can be collected. A Lua handle alone cannot
        -- distinguish another player's material at a reused address.
        if not valid(r.flash) or (not r.flashing and r.flash:GetFullName() ~= r.flashName) then
            local kml = env.materials()
            if not kml then return end
            local m = kml:CreateDynamicMaterialInstance(r.shell, r.rim.Parent, FName("MJ_ShieldPulse"), 0)
            if not valid(m) then return end
            setup(m, 1.2, 5)
            r.flash, r.flashName, r.setHealth = m, m:GetFullName(), m.SetScalarParameterValue
            r.flashColor, r.lastHealth = nil, nil
        end
        if color ~= r.flashColor then
            r.flash:SetVectorParameterValue(primary, color)
            r.flash:SetVectorParameterValue(secondary, color)
            r.setHealth(r.flash, expansion, color == OVER and 2.6 or 1.2)
            r.flashColor = color
        end
        r.start, r.peak, r.duration = now, peak, duration
        strength(r, 1 - peak)
        if not r.flashing then r.shell:SetOverlayMaterial(r.flash) end
        active[r], r.flashing = true, true
        if not scheduled then
            scheduled = true
            ExecuteInGameThreadWithDelay(100, tick)
        end
    end

    return self
end

return Shields
