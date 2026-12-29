-- lua5.4 tools/tests/test_marker_view.lua
local View = dofile("mods/MJOLNIRHud/Scripts/marker_view.lua")
local function object(id)
    local o = { id = id, valid = true }
    function o:IsValid() return self.valid end
    function o:GetAddress() assert(self.valid) return self.id end
    return o
end

local luaReads = 0
local function controller(id)
    local c = object(id)
    function c:GetCameraLocation()
        luaReads = luaReads + 1
        return { X = self.id, Y = -1, Z = 0 }
    end
    function c:GetCameraRotation() return { Pitch = self.id, Yaw = 45 } end
    function c:GetFOVAngle() return 70 + self.id end
    return { PlayerCameraManager = c }
end
local first, second = controller(1), controller(2)
local actor = object(12)
actor.RootComponent = object(13)
function actor:K2_GetActorLocation()
    assert(self.valid)
    luaReads = luaReads + 1
    return { X = self.id, Y = 0, Z = 1 }
end

local binds, reads, expired = 0, 0, false
local function bind(id, owner)
    if owner then assert(owner == 12 and id == 13) end
    binds = binds + 1
    if id ~= 4 then return id + 100 end
end
local function read(handle)
    reads = reads + 1
    if expired then return end
    if handle == 113 then return 0, 40, reads end
    return handle - 100, 0, -1, 2, 3, 90
end
local function load(path, name)
    assert(path == "test.dll")
    if name == "mjolnir_hud_bind" then return bind end
    if name == "mjolnir_hud_read" then return read end
end

-- A controller-bound camera avoids a Lua property access on steady
-- frames. The old camera can still be alive when the player swaps it.
do
    local manager = first.PlayerCameraManager
    local lookups, watches, samples = 0, 0, 0
    local pc = setmetatable({ GetAddress = function() return 41 end }, { __index = function(_, key)
        assert(key == "PlayerCameraManager")
        lookups = lookups + 1
        return manager
    end })
    local watched = View.new("test.dll", function(path, name)
        if name == "mjolnir_hud_bind_camera" then return function(id, owner)
            watches = watches + 1
            if owner == 41 then return id end
        end end
        if name == "mjolnir_hud_read" then return function(id)
            samples = samples + 1
            if id > 100 then return id - 100, 0, 0, 0, 0, 60 end
            if manager and manager.id == id then return id, 0, 0, 0, 0, 80 end
        end end
        if name == "mjolnir_hud_bind" then return function(id) return id + 100 end end
        return load(path, name)
    end)
    for _ = 1, 3 do
        watched.begin(false, 41)
        assert(watched.camera(pc).x == 1 and watched.camera(pc).fov == 80)
    end
    assert(lookups == 1 and watches == 1 and samples == 3)
    manager = second.PlayerCameraManager
    watched.begin(false)
    assert(watched.camera(pc).x == 2 and watches == 2 and lookups == 2)
    watched.begin(false, 42)
    assert(watched.camera(pc).fov == 60 and watches == 3, "a different controller must rebind even the same camera")
    manager = nil
    watched.begin(false, 42)
    assert(not watched.camera(pc))
end
local view = View.new("test.dll", load)
view.begin(false)
assert(binds == 0 and reads == 0, "a view without a visible marker does no transform work")
local a = view.camera(first)
assert(a.x == 1 and a.y == 0 and a.z == -1 and a.pitch == 2 and a.yaw == 3 and a.fov == 90)
assert(view.camera(first) == a and reads == 1 and binds == 1, "one camera for both flags")
view.begin(true)
local b = view.camera(second)
assert(b.x == 2 and a.x == 1 and reads == 2, "guests have their own sample")
view.begin(false)
assert(view.camera(first) == a and reads == 3 and binds == 2, "resample every tick, reuse the binding")
view.begin(false)
assert(view.camera(controller(3)).x == 3 and binds == 3, "a different camera rebinds")
expired = true
view.begin(false)
assert(view.camera(controller(3)).fov == 73 and luaReads == 1, "a retired camera can use the current manager")
expired = false
view.begin(false)
assert(view.camera(controller(3)).fov == 90 and binds == 4)
view.begin(false)
assert(view.camera(controller(4)).fov == 74, "a failed bind uses the engine getter")
local bad = controller(5)
bad.PlayerCameraManager.valid = false
view.begin(false)
assert(not view.camera(bad))

local field = {}
view.track(field, actor)
view.track(field, actor)
local pos = view.position(field, actor)
assert(pos.X == 0 and pos.Y == 40 and binds == 6)
local z = pos.Z
assert(view.position(field, actor) == pos and pos.Z > z, "reuse position storage but read fresh values")
expired = true
assert(not view.position(field, actor) and luaReads == 2 and not field.reader,
    "never retry a stale owner with the actor getter")
expired = false
view.track(field, actor)
assert(view.position(field, actor).X == 0 and binds == 7)
local function follower() return { X = 17 } end
view.track(field, follower)
assert(not field.reader and not field.location and view.position(field, follower).X == 17)
actor.RootComponent = nil
view.track(field, actor)
assert(view.position(field, actor).X == 12, "an actor without a root can use Lua")
view.track(field, nil)
assert(not field.location and not field.targetId)

-- Old installations might have no DLL, or only some exports.
do
    local exports = { mjolnir_hud_bind_widgets = bind, mjolnir_hud_bind_prompt = bind }
    local function partial(_, name) return exports[name] end
    local incomplete = View.new("partial.dll", partial)
    assert(not incomplete.bindWidgets and not incomplete.bindPrompt, "never bind without a reader or setter")
    exports.mjolnir_hud_move_widgets = read
    local motion = View.new("motion.dll", partial)
    assert(motion.bindWidgets == bind and motion.moveWidgets == read and not motion.bindPrompt,
        "widget updates work independently of the camera and prompt readers")
end
for _, loader in ipairs({ false, function() end, function(_, name)
    if name == "mjolnir_hud_bind" then return bind end
end }) do
    local fallback = View.new("old.dll", loader)
    fallback.begin(false)
    local before = luaReads
    local v = fallback.camera(first)
    assert(v.y == -1 and v.pitch == 1 and v.yaw == 45 and v.fov == 71)
    assert(fallback.camera(first) == v and luaReads == before + 1)
    actor.RootComponent = object(13)
    fallback.track(field, actor)
    assert(fallback.position(field, actor).X == 12)
    actor.valid = false
    assert(not fallback.position(field, actor))
    fallback.track(field, actor)
    assert(not field.targetId)
    actor.valid = true
end
print("Marker views: per-seat sampling, pooled targets, binding retirement and Lua fallback")
