-- MJOLNIRHud's flag marker: lua5.4 tools/tests/test_flag_marker.lua
local function eq(got, want, what)
    if got ~= want then error(what .. ": got " .. tostring(got) .. ", want " .. tostring(want), 2) end
end

-- The game, as much of it as the module reads.
local nextAddress = 0
local function actor(x, y, z, variant)
    nextAddress = nextAddress + 1
    local self = { place = { X = x, Y = y, Z = z }, variant = variant, valid = true, address = nextAddress }
    local component = { GetVariantName = function() return { ToString = function() return self.variant end } end }
    function self:IsValid() return self.valid end
    function self:GetAddress() return self.address end
    function self:GetFullName() return "BP_SkullActor_C /Game/Levels/X.X:PersistentLevel.BP_SkullActor_C_" .. self.address end
    function self:K2_GetActorLocation() return self.place end
    function self:K2_GetComponentsByClass() return { component } end
    return self
end

local world, notify = {}, nil
_G.FindAllOf = function() return world end
_G.NotifyOnNewObject = function(_, fn) notify = fn end
-- Each lookup counted: the classes are found once, never per flag or update.
local finds = 0
_G.StaticFindObject = function()
    finds = finds + 1
    return { IsValid = function() return true end }
end

local language = "en"
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return language end)
local function localizedFlags()
    local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
    env._G = env
    return assert(loadfile("mods/MJOLNIRHud/Scripts/flagmark.lua", "t", env))()
end
local FlagMark = localizedFlags()
eq(FlagMark.goalTeam(nil, "Blue", "Red"), "Red", "Assault targets the defender")
eq(FlagMark.goalTeam("flag", "Blue", "Red"), "Blue", "blue brings the flag home")
eq(FlagMark.goalTeam("flag", "Red", "Blue"), "Red", "red brings the flag home")
eq(FlagMark.goalTeam("bomb", "Blue", "Blue"), "Red", "blue takes the bomb to red")
eq(FlagMark.goalTeam("bomb", "Red", "Red"), "Blue", "red takes the bomb to blue")
eq(FlagMark.goalTeam("bomb", nil, "Red"), nil, "wait for the carrier team")

-- Hill's drawing, recorded.
local marks = {}
local Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua")
Hill.Waypoint = { label = function(metres, level) return metres .. " M" .. (level or "") end }
Hill.field = function(name)
    local team = name:find("red", 1, true) and "Red" or "Blue"
    return {
        marker = team,
        mark = function(_, spot, holder, icon, words)
            marks[team] = { spot = spot, holder = holder, icon = icon, words = words }
            return true
        end,
        unmark = function() marks[team] = nil end,
        -- What the marker follows between updates (#348).
        track = function(actor, up) marks.tracked = marks.tracked or {}; marks.tracked[team] = actor and { actor, up } end,
        frame = function() marks.framed = (marks.framed or 0) + 1 end,
        ensureLine = function() end,
        say = function(words) marks.line = words end,
        hideLine = function() marks.line = nil end,
    }
end

local pawn = { IsValid = function() return true end, K2_GetActorLocation = function() return { X = 0, Y = 0, Z = 0 } end }
local pc = { Pawn = pawn }

eq(FlagMark.teamOf("Blue"), "Blue", "the blue tag's variant")
eq(FlagMark.teamOf("blue"), "Blue", "whatever its case")
eq(FlagMark.teamOf("Default"), "Red", "the red tag's is default")
eq(FlagMark.teamOf(nil), nil, "no variant, no team")
eq(FlagMark.teamOf("None"), nil, "nor an unset one")
eq(FlagMark.parked({ X = 0, Y = 0, Z = 0 }), true, "an unused actor waits at the origin")
eq(FlagMark.parked({ X = 3414, Y = -6818, Z = -14863 }), false, "a flag on a stand does not")

local clock = 0
local function tick(mark, hidden)
    clock = clock + 1
    mark.tick(clock, pc, hidden)
end

-- A flag made before the watch, as a first CTF game can be.
local blue = actor(5000, 0, 0, "Blue")
world = { blue }
FlagMark.observe(function() return false end) -- a missing native watch still seeds existing flags
local mark = FlagMark.new(Hill)
tick(mark)
assert(marks.Blue, "a flag already out is found")
eq(marks.Red, nil, "and only the one that is out")
eq(marks.Blue.holder, "Blue", "the marker takes the flag's team")
eq(marks.Blue.icon, "Ctf", "and the flag icon")
eq(marks.Blue.spot.z, 120, "the badge stands above the flag")
eq(marks.Blue.words, "47 M", "with the distance to its edge")

-- Assault's swap: the same actor, the other flag, the other stand.
blue.variant, blue.place = "Default", { X = -5000, Y = 0, Z = 0 }
tick(mark)
assert(marks.Red, "the actor reused for the next flag is read again")
eq(marks.Blue, nil, "and the old flag's marker goes")
eq(marks.Red.spot.x, -5000, "the marker is on the new stand")

-- CTF: both flags, one made after the watch started.
local other = actor(7000, 0, 0, "Blue")
notify(other)
tick(mark)
assert(marks.Red and marks.Blue, "both flags have markers")
eq(marks.Blue.spot.x, 7000, "each its own")
notify(other)
tick(mark)
assert(marks.Blue, "an actor reported twice is one flag")

-- A guest can keep a second, hidden copy of the same flag at its stand
-- after a capture allocated a different slot. Host actors can all be hidden.
local ghost = actor(18000,0,0,"Blue")
ghost.bHidden = true
notify(ghost)
tick(mark)
eq(marks.Blue.spot.x,7000,"a hidden stand does not replace a visible flag")
other.bHidden, ghost.valid = true, false
tick(mark)
eq(marks.Blue.spot.x,7000,"keep the only host copy even when hidden")
other.bHidden = false
other.GetAttachParentActor = function() return pawn end
tick(mark)
eq(marks.Blue.spot.z,220,"a carried flag's label clears the helmet")
eq(marks.tracked.Blue[2],220,"follow at the same height")
other.GetAttachParentActor = nil
tick(mark)
eq(marks.Blue.spot.z,120,"drop restores the stand height")

-- A flag on top of the player: carried, or being stood on.
other.place = { X = 100, Y = 0, Z = 0 }
tick(mark)
eq(marks.Blue, nil, "nothing to point at this close")
other.place = { X = 7000, Y = 0, Z = 0 }
tick(mark)
assert(marks.Blue, "and it comes back")

-- An actor no object uses waits at the origin.
other.place = { X = 0, Y = 0, Z = 0 }
tick(mark)
eq(marks.Blue, nil, "an unused actor marks nothing")
other.place = { X = 7000, Y = 0, Z = 0 }
tick(mark)

-- A freed actor is dropped, never read.
other.valid = false
other.K2_GetActorLocation = function() error("read a freed actor") end
tick(mark)
eq(marks.Blue, nil, "a freed flag's marker goes")
assert(marks.Red, "and the other stays")

-- Only one look per EVERY.
local reads = 0
local real = blue.K2_GetActorLocation
blue.K2_GetActorLocation = function(self) reads = reads + 1; return real(self) end
clock = clock + 1
mark.tick(clock, pc)
mark.tick(clock + 0.05, pc)
eq(reads, 1, "a marker updates five times a second, not every frame")
blue.K2_GetActorLocation = real

-- The HUD hidden.
tick(mark, true)
eq(marks.Red, nil, "a hidden HUD hides the markers")

-- A dead player has no pawn to measure from.
pc.Pawn = nil
tick(mark)
eq(marks.Red, nil, "no pawn, no markers, and no error")
pc.Pawn = pawn
tick(mark)
assert(marks.Red, "back with the next spawn")

Hill.Waypoint.spaceFlags = function(red, blue, at)
    eq(red, "Red")
    eq(blue, "Blue")
    eq(at, clock)
    eq(marks.framed, 2, "project both flags before checking the space")
    marks.spaced = true
end
mark.frame(pc, clock)
Hill.Waypoint.spaceFlags = nil
eq(marks.spaced, true)
eq(marks.framed, 2, "every frame reaches both markers")

eq(marks.line, nil, "plain CTF has no line")

-- Assault's line.
eq(FlagMark.clock(222), "3:42", "minutes and seconds")
eq(FlagMark.clock(61.2), "1:02", "a part second counts")
eq(FlagMark.clock(-3), "0:00", "never below nothing")
eq(FlagMark.sideLine("Blue", "Red", 222), "ATTACK  /  SIDES SWAP IN 3:42", "the other team defends")
eq(FlagMark.sideLine("Blue", "Blue", 222), "DEFEND  /  SIDES SWAP IN 3:42", "your team defends")
eq(FlagMark.sideLine("Blue", nil, 60), "SIDES SWAP IN 1:00", "before your team is known")
eq(FlagMark.sideLine("Blue", "Red", nil), "ATTACK", "before the clock is known")
eq(FlagMark.sideLine("Blue", nil, nil), nil, "neither")

local function assault(host)
    marks = {}
    clock = 1000
    blue.variant, blue.place = "Blue", { X = 5000, Y = 0, Z = 0 }
    return FlagMark.new(Hill, { seconds = 300, host = host })
end
local function at(mark, seconds, mine)
    clock = 1000 + seconds
    mark.tick(clock, pc, false, mine)
end

mark = assault(true)
at(mark, 0, "Red")
eq(marks.line, "ATTACK  /  SIDES SWAP IN 5:00", "the host counts from the first flag")
at(mark, 100, "Red")
eq(marks.line, "ATTACK  /  SIDES SWAP IN 3:20", "and down")
-- A capture swaps early, and a full clock starts.
blue.variant = "Default"
at(mark, 120, "Red")
eq(marks.line, "DEFEND  /  SIDES SWAP IN 5:00", "the flag changing team is a swap")
-- Between two flags, nothing changes.
blue.valid = false
at(mark, 130, "Red")
eq(marks.line, "DEFEND  /  SIDES SWAP IN 4:50", "the clock runs on while no flag is out")
blue.valid = true
notify(blue)
at(mark, 140, "Red")
eq(marks.line, "DEFEND  /  SIDES SWAP IN 4:40", "and the same team's flag is no swap")

-- A solo pause stops the simulation. A running network world keeps time
-- even if the local player is looking at a menu.
do
    local find, seconds = StaticFindObject, 12
    local level = { IsValid=function() return true end }
    pc.GetWorld = function() return level end
    StaticFindObject = function(path)
        if path ~= "/Script/Engine.Default__KismetSystemLibrary" then return find(path) end
        return { IsValid=function() return true end, GetGameTimeInSeconds=function() return seconds end }
    end
    mark = assault(true)
    at(mark, 0, "Red")
    seconds = 32
    at(mark, 20, "Red")
    at(mark, 140, "Red")
    eq(marks.line, "ATTACK  /  SIDES SWAP IN 4:40", "a solo pause does not spend the side clock")
    seconds = nil
    at(mark, 141, "Red")
    eq(marks.line, "ATTACK", "no clock mixing while the world is unavailable")
    seconds = 42
    at(mark, 150, "Red")
    eq(marks.line, "ATTACK  /  SIDES SWAP IN 4:30", "time resumes with play")
    blue.variant = "Default"
    at(mark, 170, "Red")
    eq(marks.line, "DEFEND  /  SIDES SWAP IN 5:00", "an actual swap still resets world time")
    pc.GetWorld, StaticFindObject = nil, find
end

-- A player who joined late has no start to count from.
mark = assault(false)
at(mark, 0, "Blue")
eq(marks.line, "DEFEND", "a joiner sees the role and no guess at the time")
blue.variant = "Default"
at(mark, 50, "Blue")
eq(marks.line, "ATTACK  /  SIDES SWAP IN 5:00", "and the clock from the first swap")

tick(mark, true)
eq(marks.line, nil, "a hidden HUD hides the line")

-- Carrying hides the marker over your own head. An authored Assault
-- map can use it to show the nearest defending post instead.
do
    local posts = { Red = {{x=2500,y=0,z=0,r=200},{x=-1200,y=0,z=0,r=200}}, Blue = {{x=4800,y=0,z=0,r=200}} }
    local parent = actor()
    function parent:GetComponentByClass() return { BlamObjectIndex=81 } end
    local was, mine = blue.GetAttachParentActor, true
    function blue:GetAttachParentActor() return parent end
    local carrier = function(index)
        if index == 81 then return { X=3400,Y=0,Z=0 }, parent, mine end
    end
    local armed = FlagMark.new(Hill, {seconds=300, host=true, posts=posts}, nil, carrier)
    at(armed, 61, "Blue")
    eq(marks.Red.spot.x, -1200, "nearer of the two red posts")
    eq(marks.Red.words, "PLANT 10 M", "distance to the edge of the plant zone")
    eq(marks.tracked.Red, nil, "a static post stops following the carrier")
    blue.variant = "Blue"
    at(armed, 62, "Red")
    eq(marks.Blue.spot.x, 4800, "the other post after a side swap")
    mine = false
    at(armed, 63, "Blue")
    eq(marks.Blue.spot.x, 3400, "the other player sees the carrier")
    eq(marks.tracked.Blue[1], parent, "moving marker follows the player again")
    blue.GetAttachParentActor = was
    at(armed, 64, "Red")
    eq(marks.Blue.spot.x, 5000, "a drop shows the objective")
    armed.hide()
    blue.variant = "Default"
    function blue:GetAttachParentActor() return parent end
    mine = true
    local flag = FlagMark.new(Hill, { neutral="flag", posts=posts }, nil, carrier)
    at(flag, 65, "Blue")
    eq(marks.Red.spot.x, 4800, "the shared model leads blue home")
    eq(marks.Red.holder, "Blue", "the carrier's own goal colour")
    eq(marks.Red.words, "RETURN 46 M", "flag return prompt")
    eq(marks.Red.spot.goal, true, "reserve room for the return direction")
    eq(marks.line, nil, "no side clock")
    local bomb = FlagMark.new(Hill, { neutral="bomb", posts=posts }, nil, carrier)
    at(bomb, 66, "Blue")
    eq(marks.Red.spot.x, -1200, "the same carrier takes a bomb to the nearest enemy post")
    eq(marks.Red.words, "PLANT 10 M", "bomb delivery prompt")
    eq(marks.Red.spot.goal, true, "reserve room for the plant direction")
    language = "es-MX"
    assert(locale.refresh())
    at(flag, 68, "Blue")
    eq(marks.Red.words, "REGRESA 46 M", "the return instruction follows the HUD language")
    at(bomb, 69, "Blue")
    eq(marks.Red.words, "COLOCAR 10 M", "the plant instruction follows the HUD language")
    language = "en"
    assert(locale.refresh())
    mine = false
    at(bomb, 70, "Red")
    eq(marks.Red.holder, "empty", "other players see a neutral marker")
    eq(marks.Red.spot.x, 3400, "neutral marker follows carrier")
    eq(marks.Red.spot.goal, nil, "the carrier is not a delivery post")
    blue.GetAttachParentActor = was
    bomb.hide()
end

-- Handles: the salt (high half) counts up as a slot is reused, and wraps.
eq(FlagMark.newer(0xe3660094, 0xe3650094), true, "a later object in the same slot")
eq(FlagMark.newer(0xe3650094, 0xe3660094), false, "not an earlier one")
eq(FlagMark.newer(0xe3660095, 0xe3650094), false, "nor one in another slot")
eq(FlagMark.newer(0x00010094, 0xffff0094), true, "the salt wraps")
eq(FlagMark.newer(nil, 0xe3650094), false, "an actor with no handle is no later object")

-- A fireteam client can keep a deleted flag's actor where it last stood, with
-- its colour, while the next flag takes the same slot (Assault, two PCs).
local function handled(a, index)
    local sync = { BlamObjectIndex = index }
    a.GetComponentByClass = function() return sync end
    return a
end
world = {}
mark = assault(false)
local leftover = handled(blue, -479919980) -- 0xe3650094: Blue's flag, captured
leftover.variant, leftover.place = "Blue", { X = 3368, Y = -6834, Z = -14625 }
local live = handled(actor(-521, -6818, -14829, "Default"), -479854444) -- 0xe3660094
notify(live)
at(mark, 0, "Blue")
assert(marks.Red, "the live flag is marked")
eq(marks.Blue, nil, "and the leftover in its slot is not")
eq(marks.line, "ATTACK", "so the role is read from the live flag")
-- Between updates the marker follows the flag's actor (#348).
eq(marks.tracked.Red[1], live, "the marker follows the live flag")

-- CU5 guest after the second Assault capture on Blood Gulch. Both actors
-- were hidden at Blue base. The old Red flag had a different slot and
-- was actually the more recently created Unreal actor.
live.bHidden, leftover.bHidden = true, true
handled(live, 0xe2d2005f)
handled(leftover, 0xe2d30054)
at(mark, 8, "Blue")
eq(marks.Red, nil, "a different slot cannot keep the last Assault flag alive")
eq(marks.tracked.Blue[1], leftover, "the replacement can reuse an older actor")
eq(marks.line, "DEFEND  /  SIDES SWAP IN 5:00", "both clients see the side swap")
handled(live, 0xe2d4005f)
at(mark, 19, "Blue")
eq(marks.Blue, nil, "the next side swap can alternate back")
eq(marks.line, "ATTACK  /  SIDES SWAP IN 5:00", "the timer restarts on the next swap")
eq(FlagMark.newer(0x00010054, 0xffff005f, true), true, "Assault salts wrap across slots")
local twoFlags = FlagMark.new(Hill)
tick(twoFlags)
assert(marks.Red and marks.Blue, "the same two slots in normal CTF are independent")
local oldRed = handled(actor(-20000, 0, 0, "Default"), 0xe2d1005d)
oldRed.bHidden = true
notify(oldRed)
tick(twoFlags)
eq(marks.tracked.Red[1], live, "CTF ignores a second hidden stand for the same team")
eq(marks.tracked.Blue[1], leftover, "the other team's older flag remains live")
oldRed.valid = false

-- CU5 Blood Gulch, guest watching a remote pickup. Both the biped and
-- the flag Unreal draws stayed at the stand when the carrier moved away.
local seat = { unit = 0xe2c80059, alive = true, here = false, user = -1, at = { X = 12000, Y = 0, Z = 70 } }
local snapshot = { seats = { [4] = seat } }
local reads = 0
local roster = {
    read = function() reads = reads + 1; return snapshot end,
    at = function(index) eq(index, 4, "the actual carrier seat"); return seat.at end,
}
local function matchMarkers(family, module)
    local deps = { Hill = Hill, Waypoint = Hill.Waypoint, Roster = roster,
        FlagMark = { new = module.new, ball = module.ball } }
    local markers = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new(deps)
    local match = { mode = { family = family }, players = {} }
    return function()
        clock = clock + 1
        markers.tick(match, clock, pc, false, 0)
    end, function(hidden)
        markers.follow(match, clock, pc, hidden, 0)
    end
end
local checkCtf, hudIs = matchMarkers("ctf", FlagMark)
checkCtf()
eq(reads, 0, "loose flags never need the roster")
local parent = handled(actor(5000, 0, 0), seat.unit - 4294967296)
function live:GetAttachParentActor() return parent end
checkCtf()
eq(marks.Red.words, "117 M", "range from the simulation, even with a signed parent handle")
eq(marks.Red.spot.z, 70 + 145 + 220, "badge above the carried flag")
eq(marks.Red.spot.helmetGap, 145, "carrier clearance for the projected label")
eq(marks.tracked.Blue[1], leftover, "the other flag still tracks its stand")
local follow = marks.tracked.Red[1]
seat.at.X = 12500
eq(follow().X, 12500, "the marker moves between updates")
eq(reads, 1, "frame tracking needs no new full roster")
seat.here, seat.user = true, 0
checkCtf()
eq(marks.Red, nil, "no marker on our own carry even during position disagreement")
seat.user = 1
checkCtf()
eq(marks.tracked.Red[1], follow, "another local player is still shown")
seat.here, seat.user, seat.alive = false, -1, false
checkCtf()
eq(marks.tracked.Red[1], live, "a dead seat is no longer followed")
seat.alive = true
handled(parent, seat.unit - 65536)
checkCtf()
eq(marks.tracked.Red[1], live, "a reused slot with a different salt cannot redirect a flag")
handled(parent, seat.unit)
snapshot = nil
checkCtf()
eq(marks.tracked.Red[1], live, "the actor remains a fallback without a roster")
snapshot = { seats = { [4] = seat } }
live.GetAttachParentActor = nil
checkCtf()
eq(marks.tracked.Red[1], live, "a dropped flag is tracked directly")
eq(marks.tracked.Red[2], 120, "normal height on drop")
eq(marks.Red.spot.helmetGap, nil, "no carrier clearance on a stand")
-- The HUD goes off (the podium's cut, F7) between two updates, and comes back.
hudIs(true)
eq(marks.Red, nil, "the markers go with it"); eq(marks.Blue, nil)
hudIs(false)
eq(marks.tracked.Red[1], live, "and come back with it")

-- Oddball's ball (#352), on a module of its own: the actor list is the
-- module's. The carrier's first-person copy, at their camera, is never it.
local Ball = dofile("mods/MJOLNIRHud/Scripts/flagmark.lua")
local ball = actor(5000, 0, 0, "Default")
local fp = actor(9000, 0, 0, "Default")
function fp:GetFullName() return "BP_FP_SkullActor_C /Game/Levels/X.X:PersistentLevel.BP_FP_SkullActor_C_" .. self.address end
world = { fp, ball }
marks = {}
local stops, held, updates = 0, nil, 0
local bm = Ball.ball(Hill, {
    tick = function(_, controller, actors)
        eq(controller, pc, "local grip controller")
        updates = updates + 1
        for _, entry in ipairs(actors) do if entry.fp then held = entry.actor end end
    end,
    stop = function() stops = stops + 1 end,
})
tick(bm)
bm.frame(pc, clock)
eq(held, fp, "only the first-person copy is offered as the grip")
local beforeFrame = updates
bm.frame(pc, clock)
eq(updates, beforeFrame, "ordinary frames never poll the grip")
assert(marks.Blue, "the ball is marked")
eq(marks.Blue.icon, "Oddball", "with the Oddball icon")
eq(marks.Blue.holder, "empty", "loose: gold")
eq(marks.Blue.spot.x, 5000, "on the ball, not the first-person copy")
eq(marks.tracked.Blue[1], ball, "and followed between updates")
local carrier = { IsValid = function() return true end }
function ball:GetAttachParentActor() return carrier end
tick(bm)
eq(marks.Blue.holder, "other", "carried by someone else")
ball.place = { X = 50, Y = 0, Z = 0 }
tick(bm)
eq(marks.Blue, nil, "none on the carrier's own screen")
eq(marks.tracked.Blue, nil, "and nothing followed")
local checkBall = matchMarkers("oddball", Ball)
handled(carrier, seat.unit)
-- The guest retained the former loose ball in another slot. At pickup
-- both actors were hidden and the older notification held the live ball.
local former = handled(actor(10600, 0, 900, "Default"), 0xe2ce005d)
handled(ball, 0xe2cf0054)
former.bHidden, ball.bHidden = true, true
notify(former)
checkBall()
eq(marks.Blue.words, "122 M", "a carried ball left behind locally tracks its carrier")
eq(marks.Blue.spot.z, seat.at.Z + 145 + 220, "ball clears the helmet like the flag")
eq(marks.Blue.spot.helmetGap, 145, "the carried ball has the same projection clearance")
eq(marks.tracked.Blue[1]().X, seat.at.X, "ball follows the same seat every frame")
handled(former, 0xe2d1005e)
checkBall()
eq(marks.tracked.Blue[1], former, "the new drop replaces the previous carry")
eq(marks.Blue.holder, "empty", "a dropped ball returns to gold")
handled(ball, 0xe2d7005f)
seat.here, seat.user = true, 0
checkBall()
eq(marks.Blue, nil, "no stale marker when the local player recovers the drop")
seat.here, seat.user = false, -1
former.valid = false
ball.GetAttachParentActor = nil
checkBall()
eq(marks.Blue, nil, "the dropped ball is nearby again")
tick(bm, true)
eq(stops, 0, "hiding the local marker or HUD does not remove the hands")
ball.valid = false
tick(bm)
eq(marks.Blue, nil, "a gone ball leaves only its first-person copy, which is no ball")
bm.hide()
eq(stops, 1, "end of match releases the grip")

-- CTF waits just long enough for the pole and the driver's first pose.
local ctfGrip = { pending=false, stop=function() stops=stops+1 end }
function ctfGrip.tick(_,controller,actors,spawned)
    eq(controller,pc,"CTF grip controller")
    updates=updates+1
    ctfGrip.pending=spawned
end
local ctf = Ball.new(Hill,nil,ctfGrip)
notify(fp)
beforeFrame=updates
ctf.frame(pc,clock)
ctf.frame(pc,clock+.01)
ctf.frame(pc,clock+.02)
eq(updates,beforeFrame+2,"CTF visits the pending frame and then stops")
tick(ctf,true)
eq(stops,1,"hiding CTF markers does not remove the hands")
ctf.hide()
eq(stops,2,"CTF teardown releases the hands")

-- A new first-person actor may belong to either local controller. Neither
-- seat can consume the other seat's first frame, even on a pooled pickup.
do
    local seen = { 0, 0 }
    local function seat(i)
        return Ball.new(Hill, { neutral = "flag" }, {
            tick = function(_, _, _, spawned)
                assert(spawned)
                seen[i] = seen[i] + 1
            end,
        })
    end
    local a, b = seat(1), seat(2)
    notify(fp)
    a.frame(pc, clock)
    b.frame(pc, clock)
    b.frame(pc, clock + 0.01)
    notify(fp)
    b.frame(pc, clock + 0.02)
    a.frame(pc, clock + 0.02)
    a.frame(pc, clock + 0.03)
    eq(seen[1], 2, "one check per pickup on the primary view")
    eq(seen[2], 2, "one check per pickup on the guest view")
end

-- One mesh class and one object class for every update above, for each of the
-- two loads of the module (flags, then the ball): a lookup a flag every 0.2 s
-- cost about 20 ms a second in a match.
eq(finds, 4, "classes are looked up once a module")

-- The native ancestor watch was armed before the map loaded. A matching
-- object is enough, even when neither a Blueprint watch nor a scan works.
do
    local flags, added, scans = localizedFlags(), nil, 0
    local before, previous = _G.FindAllOf, notify
    _G.FindAllOf = function() scans = scans + 1 return {} end
    flags.observe(function(name, callback)
        eq(name, "BP_SkullActor_C", "only the world pickup")
        added = callback
        return true
    end)
    local obj = actor(4900, 0, 0, "Blue")
    added(obj)
    local live = flags.new(Hill)
    tick(live)
    eq(marks.Blue.spot.x, 4900, "pre-match actor from the shared watch")
    obj.valid = false
    added(actor(6600, 0, 0, "Default"))
    tick(live)
    eq(marks.Blue, nil, "retired actor is gone")
    eq(marks.Red.spot.x, 6600, "replacement comes through the same watch")
    eq(scans, 0, "no global scan")
    eq(notify, previous, "no extra Blueprint watch")
    _G.FindAllOf = before
end

-- CU5 uses the skull's weapon icon for the flag. Only touch our own
-- primary material and never put the skull back over the next weapon.
do
    local function texture(name)
        local t = actor(0, 0, 0)
        function t:GetFName() return { ToString = function() return name end } end
        return t
    end
    local skull, glyph, rifle = texture("T_UI_SkullBase"), texture("T_MJHud_Flag"), texture("rifle")
    local material, hud, localPlayer = actor(), actor(), actor()
    local owner, writes = actor(), 0
    pc.GetAddress = function() return localPlayer.address end
    hud.WeaponCradle = actor()
    hud.WeaponCradle.GetOwningPlayer = function() return owner end
    hud.WeaponCradle.PrimaryWeaponDynamicMaterial = material
    material.input = skull
    function material:K2_GetTextureParameterValue(key)
        assert(key == "InputTexture")
        return self.input
    end
    function material:SetTextureParameterValue(key, value)
        assert(key == "InputTexture")
        self.input, writes = value, writes + 1
    end
    _G.FName = function(key) return key end
    local get = _G.StaticFindObject
    _G.StaticFindObject = function(path)
        if path:match("%.T_MJHud_Flag$") then return glyph end
        return get(path)
    end
    Ball.watchHud()
    notify(hud)
    local flags = Ball.new(Hill, nil, ctfGrip)
    -- The pickup prompt appears before the grip. CU5 fills the same widgets
    -- for each new item, including a previously dropped flag.
    local prompt, label, image, mid = actor(), actor(), actor(), actor()
    hud.InteractPrompt = prompt
    prompt.InteractPromptTextBlock, prompt.UpperPromptIcon_Image = label, image
    prompt.PromptIconMaterialInstance = mid
    prompt.GetOwningPlayer = hud.WeaponCradle.GetOwningPlayer
    prompt.IsVisible, image.IsVisible = function() return true end, function() return true end
    mid.input, mid.K2_GetTextureParameterValue = skull, material.K2_GetTextureParameterValue
    local oldText, changes = _G.FText, 0
    _G.FText = function(s) return s end
    label.text = "PICK UP SKULL"
    function label:GetText() return { ToString=function() return self.text end } end
    function label:SetText(text) self.text = text end
    function prompt:UpdatePromptIconImage(texture)
        mid.input, changes = texture, changes + 1
    end
    flags.frame(pc, clock)
    eq(changes, 0, "ignore another player's interaction")
    owner = localPlayer
    bm.frame(pc, clock)
    eq(label.text, "PICK UP SKULL", "Oddball keeps the skull prompt")
    eq(mid.input, skull, "Oddball keeps the skull icon")
    flags.frame(pc, clock)
    eq(label.text, "PICK UP FLAG", "local prompt before pickup")
    eq(mid.input, glyph, "the local prompt uses the flag")
    flags.frame(pc, clock)
    eq(changes, 1, "a prompt already showing the flag needs no update")
    local ownerChecks, visible = 0, false
    prompt.GetOwningPlayer = function() ownerChecks = ownerChecks + 1 return owner end
    prompt.IsVisible = function() return visible end
    local quiet = Ball.new(Hill)
    mid.input, label.text = skull, "SKULL"
    for _ = 1, 20 do quiet.frame(pc, clock) end
    eq(ownerChecks, 1, "a hidden prompt is bound once")
    eq(label.text, "SKULL", "leave the hidden prompt alone")
    visible, owner = true, actor()
    quiet.frame(pc, clock)
    eq(label.text, "SKULL", "check ownership before touching a newly visible prompt")
    owner = localPlayer
    quiet.frame(pc, clock)
    eq(label.text, "PICK UP FLAG", "first visible frame for the right controller")
    do
        local binds, reads, expired = 0, 0, false
        Hill.transforms = {
            bindPrompt = function(id, address)
                assert(id == prompt:GetAddress() and address == pc:GetAddress())
                binds = binds + 1
                return 41
            end,
            promptVisible = function(id)
                eq(id, 41)
                reads = reads + 1
                if not expired then return visible end
            end,
        }
        local native = Ball.new(Hill)
        Hill.transforms = nil
        visible, ownerChecks, mid.input, label.text = false, 0, skull, "SKULL"
        for _ = 1, 10 do native.frame(pc, clock, pc:GetAddress()) end
        eq(binds, 1); eq(reads, 9); eq(ownerChecks, 1)
        expired = true
        native.frame(pc, clock)
        eq(binds, 2, "retired prompt reacquired on the same frame")
        expired, visible, owner = false, true, actor()
        native.frame(pc, clock)
        eq(label.text, "SKULL", "a native visibility change still requires the right owner")
        owner = localPlayer
        native.frame(pc, clock)
        eq(label.text, "PICK UP FLAG")
    end
    prompt.GetOwningPlayer = hud.WeaponCradle.GetOwningPlayer
    mid.input, label.text = rifle, "PICK UP RIFLE"
    flags.frame(pc, clock)
    eq(label.text, "PICK UP RIFLE", "next interaction keeps its text")
    eq(mid.input, rifle, "next interaction keeps its icon")
    mid.input, label.text = skull, "PICK UP SKULL"
    local assault = Ball.new(Hill, {seconds=60})
    assault.frame(pc, clock)
    eq(mid.input, glyph, "Assault uses the flag even without a grip")
    eq(label.text, "PICK UP FLAG", "a repeated pickup gets its own label")
    mid.input, label.text = skull, "RECOGER CRÁNEO"
    Ball.new(Hill, {neutral="bomb"}).frame(pc, clock)
    eq(label.text, "PICK UP BOMB", "the prompt uses the HUD language, independent of the game")
    mid.input, label.text = skull, "SKULL"
    Ball.new(Hill, {neutral="flag"}).frame(pc, clock)
    eq(label.text, "PICK UP FLAG", "a flag match after a bomb clears its prompt")

    language = "es-419"
    assert(locale.refresh())
    local es = localizedFlags()
    eq(es.sideLine("Blue", "Red", 222), "ATACA  /  CAMBIO DE LADO EN 3:42", "side and clock")
    eq(es.sideLine("Red", "Red", nil), "DEFIENDE", "role")
    local seen = 0
    es.watchHud(function() seen = seen + 1 end)
    notify(hud)
    mid.input, label.text = skull, "RECOGER CRÁNEO"
    es.new(Hill, { seconds = 60 }).frame(pc, clock)
    eq(label.text, "RECOGER BANDERA", "the icon identifies the prompt even on a non-English game")
    eq(mid.input, glyph, "same flag asset in both languages")

    -- Both HUDs can be constructed before either controller's first frame.
    local guest = actor()
    local function replaceGuest()
        local root, p, text, icon = actor(), actor(), actor(), actor()
        notify(root) -- the child and its owner arrive after the notification
        root.InteractPrompt = p
        p.GetOwningPlayer = function() return guest end
        p.InteractPromptTextBlock, p.UpperPromptIcon_Image = text, image
        p.IsVisible, p.PromptIconMaterialInstance = prompt.IsVisible, icon
        icon.input, icon.K2_GetTextureParameterValue = skull, material.K2_GetTextureParameterValue
        text.text, text.GetText, text.SetText = "SKULL", label.GetText, label.SetText
        function p:UpdatePromptIconImage(t) icon.input = t end
        return text, icon
    end
    local guestText, guestIcon = replaceGuest()
    local one, two = es.new(Hill, { neutral = "bomb" }), es.new(Hill, { neutral = "bomb" })
    mid.input, label.text = skull, "SKULL"
    one.frame(pc, clock)
    eq(label.text, "RECOGER BOMBA", "seat one still has a prompt after seat two arrives")
    eq(guestText.text, "SKULL", "seat one never rewrites seat two's prompt")
    two.frame(guest, clock)
    eq(guestText.text, "RECOGER BOMBA", "seat two gets its own prompt without a grip")
    eq(guestIcon.input, glyph, "seat two gets its own icon")
    local written = changes
    language = "en"
    assert(locale.refresh())
    one.frame(pc, clock)
    eq(label.text, "PICK UP BOMB", "live language change updates an already visible prompt")
    eq(changes, written, "relabeling leaves the icon alone")
    guestText.text = "PICK UP RIFLE"
    two.frame(guest, clock)
    eq(guestText.text, "PICK UP RIFLE", "a new action wins even before its icon changes")
    local oldGuest, newGuest = replaceGuest(), replaceGuest()
    two.frame(guest, clock)
    eq(oldGuest.text, "SKULL", "an older HUD for the same owner is ignored")
    eq(newGuest.text, "PICK UP BOMB", "the respawned guest gets the new prompt")
    mid.input, label.text = skull, "SKULL"
    one.frame(pc, clock)
    eq(label.text, "PICK UP BOMB", "guest respawns cannot evict the first seat")
    eq(seen, 4, "the native HUD observer still receives every replacement")
    -- Do not pin the previous hidden prompt while the new HUD is waiting
    -- for its child to be attached. No further notification is sent.
    local latest, ready = actor(), false
    visible = false
    one.frame(pc, clock)
    notify(latest)
    one.frame(pc, clock)
    local replacement = actor()
    latest.InteractPrompt = replacement
    replacement.GetOwningPlayer = function() if ready then return localPlayer end end
    replacement.IsVisible = function() return true end
    replacement.InteractPromptTextBlock, replacement.UpperPromptIcon_Image = label, image
    replacement.PromptIconMaterialInstance, replacement.UpdatePromptIconImage = mid, prompt.UpdatePromptIconImage
    mid.input, label.text = skull, "SKULL"
    one.frame(pc, clock)
    eq(label.text, "SKULL", "no owner yet")
    ready = true
    one.frame(pc, clock)
    eq(label.text, "PICK UP BOMB", "new child takes over on the first owned frame")
    _G.FText, owner = oldText, actor()
    ctfGrip.carrying = true
    tick(flags)
    eq(writes, 0, "ignore another controller's cradle")
    owner = localPlayer
    tick(flags)
    eq(material.input, glyph, "local flag replaces the placeholder")
    tick(flags)
    eq(writes, 1, "unchanged material needs no writes")
    material.input = rifle
    ctfGrip.carrying = false
    tick(flags)
    eq(material.input, rifle, "drop preserves the weapon CU5 already restored")
    material.input, ctfGrip.carrying = skull, true
    tick(flags)
    eq(material.input, glyph, "next pickup replaces the placeholder again")
    flags.hide()
    eq(material.input, skull, "teardown restores a live override")
    tick(bm)
    eq(material.input, skull, "no glyph change in Oddball")
    _G.StaticFindObject = get
end

print("Flag marker: teams from the variant, Assault's reused actor, both CTF flags, carried and unused flags, freed actors, Assault's role and clock, Oddball's ball")
