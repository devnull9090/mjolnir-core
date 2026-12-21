-- Choose a root-level Sequencer role by its *possessable* name at runtime.
-- The editor generates new GUIDs on every cook. Never put one in a config file.
local Cast = {}

local function bindingId(seq, role)
    local actors = seq.MovieScene.Possessables
    local id
    for i = 1, #actors do
        local object = actors[i]
        if object.Name:ToString() == role then
            assert(not id, "ambiguous role " .. role)
            local g = object.Guid
            id = {
                Guid = { A = g.A, B = g.B, C = g.C, D = g.D },
                SequenceID = 0,
                ResolveParentIndex = -1, -- fixed ID in this root sequence
            }
        end
    end
    return assert(id, "missing role " .. role)
end

function Cast.bind(actor, role, performer)
    local id = bindingId(actor:GetSequence(), role)
    -- Suppress the asset's template. The caller owns this actor across shots.
    actor:AddBinding(id, performer, false)
    return id
end

function Cast.check(player, binding, performer, role)
    local bound = player:GetBoundObjects(binding)
    assert(#bound == 1 and performer:IsValid() and bound[1]:get():GetAddress() == performer:GetAddress(),
        "the sequence lost its " .. role .. " binding")
end

-- The pawn owns the first-person rig. Its separate world biped owns the
-- equipped body, modular plates, helmet, cloth, coatings and held weapon.
-- Pooled and AI bipeds can be very close. Require the local player's seat
-- and retain the full object datum so a reused actor cannot stand in for it.
local spartan = "/Game/_Prototypes/SynchronizationTestContent/TestActor/BP_SpartansBipedActor.BP_SpartansBipedActor_C"
local function component(kind)
    return StaticFindObject("/Script/BlamSynchronization.Blam" .. kind .. "Component")
end

local function controls(unit, seat)
    if not unit:IsValid() or not unit:IsControlledByAnyPlayer() then return false end
    local datum = unit:GetControllingPlayerDatumIndex()
    return type(datum) == "number" and datum ~= -1 and datum % 65536 == seat
end

function Cast.localSpartan(pc)
    local seat = pc.PlayerState.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
    assert(type(seat) == "number" and seat >= 0, "local player is still loading")
    local cls = StaticFindObject(spartan)
    assert(cls and cls:IsValid(), "no Spartan class in this map")
    local actors = {}
    local gs = StaticFindObject("/Script/Engine.Default__GameplayStatics")
    gs:GetAllActorsOfClass(pc:GetWorld(), cls, actors)
    local unitClass, avatar = component("Unit"), nil
    for _, ref in ipairs(actors) do
        local actor = ref:get()
        local unit = actor:GetComponentByClass(unitClass)
        if controls(unit, seat) then
            assert(not avatar, "ambiguous local Spartan")
            local sync = actor:GetComponentByClass(component("ObjectSynchronization"))
            local index = sync.BlamObjectIndex
            assert(type(index) == "number" and index % 4294967296 ~= 4294967295, "no live player object")
            avatar = { actor = actor, seat = seat, unit = unit, sync = sync, index = index }
        end
    end
    return assert(avatar, "wait for your Spartan to spawn on foot")
end

function Cast.current(avatar)
    return avatar.actor:IsValid() and avatar.sync:IsValid() and avatar.sync.BlamObjectIndex == avatar.index
        and controls(avatar.unit, avatar.seat)
end

-- Verify that FlyCam revealed this actor, not its own shadow substitute.
-- Read from current components again for each shot, never from a profile.
function Cast.appearance(avatar)
    local actor = avatar.actor
    local mesh = actor:GetComponentByClass(component("MeshSynchronization"))
    local variant = mesh:GetVariantName():ToString()
    local classes = StaticFindObject("/Script/Engine.SkeletalMeshComponent")
    for _, ref in ipairs(actor:K2_GetComponentsByClass(classes)) do
        local c = ref:get()
        if c:GetClass():GetFName():ToString() == "BPC_SkeletalMesh_C" and c:IsVisible()
            and not c.bHiddenInGame and c:GetSkeletalMeshAsset():IsValid() then
            return variant .. " / " .. c:GetSkeletalMeshAsset():GetFName():ToString()
        end
    end
    error("local Spartan body is not visible")
end

function Cast.dress(hero, mesh, amber)
    local skin = hero.SkeletalMeshComponent
    skin:SetSkeletalMeshAsset(mesh)
    skin:SetCollisionEnabled(0)
    if amber then
        -- Reuse the same skeleton and swap the livery and optics on this instance.
        local shell, tips, glow = skin:GetMaterial(0), skin:GetMaterial(2), skin:GetMaterial(5)
        skin:SetMaterial(0, tips)
        skin:SetMaterial(2, shell)
        skin:SetMaterial(3, glow)
    end
end

return Cast
