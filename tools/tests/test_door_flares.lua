-- A moving part can first appear after the machine has started moving.
local Doors = dofile("mods/MJOLNIRLevelLoader/Scripts/doors.lua")
local function valid() return true end
local function named(s)
    return { IsValid = valid, GetFName = function()
        return { ToString = function() return s end }
    end }
end
local parent = { IsValid = valid }
local part = {
    IsValid = valid, IsVisible = valid, SetVisibility = function() end,
    GetAttachParent = function() return parent end,
    GetAttachSocketName = function() return "Root" end,
}
local a = {
    IsValid = valid, GetClass = function() return named("Train") end,
    GetFullName = function() return "Train /Map.Test:PersistentLevel.Train" end,
    K2_GetComponentsByClass = function() return { { get = function() return part end } } end,
}
local car = { class = "Train", flares = { { id = "front" }, { id = "failed" } } }
local spec = { parts = { { mesh = "/Game/Train.Car", materials = {} } }, machines = { car } }
local current = { worldName = "World /Map.Test", level = { doors = { spec } }, actors = {} }
local created, removed = 0, 0
local instance = Doors.new({
    Current = current, getWorld = function() return current.worldName end,
    getBlamObjects = function() return { a } end,
    Log = function() end, findObject = valid, applyMaterials = function() end,
    spawnDecorItem = function(world, origin, item)
        assert(world == current.worldName and origin[1] == 0 and origin[2] == 0 and origin[3] == 0)
        created = created + 1
        return {
            K2_AttachToComponent = function(_, p, socket, loc, rot, scale, weld)
                assert(p == parent and socket == "Root" and loc == 0 and rot == 0 and scale == 1 and not weld)
                return item.id == "front"
            end,
            K2_DestroyActor = function() removed = removed + 1 end,
        }
    end,
})
instance.tick(1)
assert(created == 0, "wait for the mesh to load")
part.StaticMesh = named("Car")
instance.tick(4)
instance.tick(7)
assert(created == 2 and removed == 1, "one attempt per part, no floating actors")
assert(current.actors.front and not current.actors.failed)
