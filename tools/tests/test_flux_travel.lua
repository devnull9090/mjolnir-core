-- Run the actual Flux timers with a fake viewport. UE handles kept alive
-- here make even a single call after travel observable, without a crash.
local file = assert(io.open(arg[1] or "mods/MJOLNIRLevelLoader/Scripts/main.lua", "rb"))
local source = file:read("*a"):gsub("\r\n", "\n")
file:close()
local section = assert(source:match("\n(Effects%.FLUX_DOMAIN = .-)\n%-%-%- CE's placed lights"))

local function world(address, name)
    return { GetAddress = function() return address end, GetFullName = function() return name end }
end

local function fixture()
    local level = {
        flux = { coast = { floor = { ground = { 0 } } }, ground = { "ground" } },
        decor = { { id = "ground", capture_only = true } },
    }
    local queue, effects = {}, {}
    local current = { worldName = "map", worldAddress = 71, level = level, dressGen = 4, actors = {} }
    local state = { current = current, effects = effects, live = world(71, "map"), calls = 0, dry = false }
    local function touch() state.calls = state.calls + 1 end
    local material = {
        K2_GetVectorParameterValue = function() return { R=0, G=0, B=40, A=20 } end,
        SetVectorParameterValue = function(_, _, v) touch(); state.rect = v.B end,
    }
    local ground = {
        IsValid = function() touch(); return true end,
        SetActorHiddenInGame = function(_, value) touch(); state.hidden = value end,
        StaticMeshComponent = {
            GetNumMaterials = function() return 1 end,
            GetMaterial = function() return material end,
            SetMaterial = function(_, _, m) touch(); state.restored = m == material end,
        },
    }
    current.actors.ground = ground
    local env = setmetatable({
        Current = current, Effects = effects, TRIAL_MASTERS = "",
        getWorld = function() return state.live end,
        findObject = function() return {} end,
        resolveMesh = function() return {} end,
        FName = function(s) return s end,
        Log = function(line) assert(not line:find("attempt to"), line) end,
        ExecuteInGameThreadWithDelay = function(time, fn)
            queue[#queue + 1] = { time, fn }
        end,
    }, { __index = _G })
    assert(load(section, "water", "t", env))()
    function effects.fluxCoast()
        touch()
        current.actors.__flux_coast = { IsValid = ground.IsValid, RebuildAll = touch }
        return "test coast"
    end
    function effects.coastDry() touch(); return state.dry end
    function state.run(time)
        local pair = assert(table.remove(queue, 1), "missing callback")
        assert(pair[1] == time, tostring(pair[1]))
        pair[2]()
    end
    function state.noMoreCalls(time)
        local before = state.calls
        state.run(time)
        assert(state.calls == before, "callback touched old water after travel")
        assert(#queue == 0, "stale callback scheduled more work")
    end
    effects.flux(state.live)
    return state
end

-- Successful capture restores the original material, cut and visibility.
local f = fixture()
f.run(300)
assert(f.rect == 1 and f.restored == false)
f.run(3000)
assert(f.rect == 40 and f.hidden and f.restored)

-- The watcher can lag behind travel. The address or name alone can repeat.
for _, leave in ipairs({
    function(s) s.live = nil end,
    function(s) s.live = world(72, "map") end,
    function(s) s.live = world(71, "menu") end,
    function(s) s.current.level = nil; s.current.actors = {} end,
    function(s) s.current.dressGen = 5 end,
}) do
    f = fixture()
    f.run(300)
    leave(f)
    f.noMoreCalls(3000)
    f = fixture()
    leave(f)
    f.noMoreCalls(300)
    f = fixture()
    f.run(300)
    f.dry = true
    f.run(3000)
    leave(f)
    f.noMoreCalls(2000)
    f = fixture()
    f.run(300)
    f.run(3000)
    assert(f.effects.fluxRecapture() == "ground captured again")
    leave(f)
    f.noMoreCalls(3000)
    f = fixture()
    f.run(300)
    f.run(3000)
    f.effects.fluxAPI().delay(60000, function() error("stale river primer") end)
    leave(f)
    f.noMoreCalls(60000)
end

-- A new UE wrapper for the same live world must still complete a retry.
f = fixture()
f.run(300)
f.dry = true
f.run(3000)
assert(f.restored == false)
f.live = world(71, "map")
f.dry = false
f.run(2000)
assert(f.rect == 40 and f.hidden and f.restored)
print("water travel callbacks ok")
