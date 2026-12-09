-- Run from repository root with Lua 5.4:
--   lua tools/tests/test_triggers.lua
package.path = "mods/MJOLNIRLevelLoader/Scripts/?.lua;" .. package.path
local KillFloor = require("kill_floor")
local Triggers = require("triggers")

local function eq(a, b, msg)
    assert(a == b, (msg or "value") .. ": expected " .. tostring(b) .. ", got " .. tostring(a))
end

local eventsPublished = {}
Triggers.init({
    Current = {},
    KillFloor = KillFloor,
    publishShared = function(enc) eventsPublished[#eventsPublished + 1] = enc end,
})

local origin = { 100.0, -200.0, 50.0 }
-- Real kill_volumes emitted by staged_kill_volumes have no explicit .index,
-- while trigger_volumes start at index = 0. Merged indices must never collide.
local level = {
    canvas = { origin = origin },
    kill_volumes = {
        {
            name = "Kill Sharks",
            shape = "box",
            pos = { 0, 0, -500 },
            forward = { 1, 0, 0 },
            left = { 0, 1, 0 },
            up = { 0, 0, 1 },
            extents = { 200, 200, 200 },
            is_kill = true,
        },
    },
    trigger_volumes = {
        -- Duplicate folded name ("kill_sharks") must be skipped in favor of kill_volumes entry.
        {
            index = 0,
            name = "kill_sharks",
            shape = "box",
            pos = { 9999, 9999, 9999 },
            forward = { 1, 0, 0 },
            left = { 0, 1, 0 },
            up = { 0, 0, 1 },
            extents = { 10, 10, 10 },
            is_kill = false,
        },
        {
            index = 1,
            name = "tv_bridge",
            shape = "box",
            pos = { 1000, 0, 0 },
            forward = { 1, 0, 0 },
            left = { 0, 1, 0 },
            up = { 0, 0, 1 },
            extents = { 300, 300, 300 },
            is_kill = false,
            is_safe = false,
        },
    },
}

local actorsInBridge = {
    { handle = 42, pos = { X = 1150, Y = -200, Z = 150 } },
}
local snap1 = Triggers.snapshotFrom(level, actorsInBridge, KillFloor.insideVolume)
eq(#snap1, 2, "merged deduplicated volumes count")
eq(snap1[1].name, "Kill Sharks", "kill volume preserved first")
eq(snap1[1].is_kill, true, "kill volume flag")
eq(snap1[2].name, "tv_bridge", "non-kill trigger volume included")
assert(snap1[1].index ~= snap1[2].index, "merged trigger indices must be unique")
eq(#snap1[2].occupant_handles, 1, "actor 42 detected inside tv_bridge")

-- Override lookup is case/space-folded ("TV Bridge" -> "tv_bridge") and cleared on reset().
Triggers.onEvent("TV Bridge", false)
assert(#eventsPublished == 1, "onEvent published snapshot")
local snapOv = Triggers.snapshotFrom(level, actorsInBridge, KillFloor.insideVolume)
eq(snapOv[2].kill_enabled, false, "folded override matches tv_bridge")
Triggers.reset()
local snapReset = Triggers.snapshotFrom(level, actorsInBridge, KillFloor.insideVolume)
eq(snapReset[2].kill_enabled, true, "reset clears stale overrides across world transitions")

local occ, evs = Triggers.stepTransitions({}, snap1)
eq(#evs, 1, "one enter event")
eq(evs[1].kind, "enter", "enter kind")
eq(evs[1].volume, "tv_bridge", "enter volume name")
eq(evs[1].handle, 42, "enter handle")

local actorsInKill = {
    { handle = 42, pos = { X = 150, Y = -100, Z = -350 } },
}
local snap2 = Triggers.snapshotFrom(level, actorsInKill, KillFloor.insideVolume)
local occ2, evs2 = Triggers.stepTransitions(occ, snap2)
eq(#evs2, 2, "one enter and one exit event")
local sawEnterKill, sawExitBridge = false, false
for _, e in ipairs(evs2) do
    if e.kind == "enter" and e.folded == "kill_sharks" and e.handle == 42 then sawEnterKill = true end
    if e.kind == "exit" and e.folded == "tv_bridge" and e.handle == 42 then sawExitBridge = true end
end
assert(sawEnterKill, "enter kill_sharks detected")
assert(sawExitBridge, "exit tv_bridge detected")
assert(occ2["kill_sharks"][42] == true and occ2["tv_bridge"][42] == nil, "occupancy map updated")

print("test_triggers: ok")
