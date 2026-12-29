-- Class watches outlive matches. Old actors must never be queried again,
-- even if the same level is loaded twice or the new level has no props.
local Props = dofile("mods/MJOLNIRLevelLoader/Scripts/props.lua")
local watch, delayed, sweeps = nil, {}, 0
FName = tostring
NotifyOnNewObject = function(_, fn)
    assert(not watch, "registered a second watch")
    watch = fn
end
ExecuteInGameThreadWithDelay = function(_, fn) delayed[#delayed + 1] = fn end
FindAllOf = function() sweeps = sweeps + 1; return {} end
local level = { dress = { { actor_class = "/Game/Crate.Crate" } } }
local current = { worldName = "World A", level = level, dressGen = 0 }
local world = {}
local props = Props.new({ Current = current, getWorld = function() return world end, Log = function() end })
current.props = props
local file = assert(io.open("mods/MJOLNIRLevelLoader/Scripts/main.lua", "rb"))
local source = file:read("*a"):gsub("\r\n", "\n")
file:close()
local reset = assert(source:match("local function resetState%(%)\n.-\nend"))
local resetState = assert(load(reset .. "\nreturn resetState", "level reset", "t",
    { Current = current, Teams = { reset = function() end } }))()
local valid = true
local actor = {
    IsValid = function() assert(valid, "queried a previous world's actor"); return true end,
    GetFullName = function() return "Crate A:crate" end,
    bHidden = true,
}
props.tick()
watch(actor)
assert(#delayed == 3)
delayed[1]()
assert(props.pending["Crate A:crate"] == actor, "live retry should queue a hidden crate")
props.dressed.other = { actor = actor }
props.since.other = 1

valid = false
resetState()
watch(actor)
assert(#delayed == 3, "a watch must ignore objects made between worlds")
world, current.worldName, current.level = {}, "World B", {}
props.deaths()
assert(not next(props.pending) and not next(props.dressed) and not next(props.since))

-- Return to the same name. The class watch survives, its old retries do not.
resetState()
world, current.worldName, current.level = {}, "World A", level
props.tick()
assert(sweeps == 2, "same name still needs a fresh pool sweep")
delayed[2]()
delayed[3]()
watch({ IsValid = function() return true end, GetFullName = actor.GetFullName, bHidden = true })
assert(#delayed == 6)
delayed[4]()
assert(props.pending["Crate A:crate"], "the watch still dresses new actors")
print("test_props_travel: ok")
