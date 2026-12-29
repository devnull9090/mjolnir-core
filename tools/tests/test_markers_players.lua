-- MJOLNIRHud's markers: where another player stands. lua5.4 tools/tests/test_markers_players.lua
--
-- On a two-PC match each machine's own pawn follows its player, and another
-- player's pawn sits at the world's origin. The hill (contested, held by
-- another) and the Juggernaut's marker read other players from the biped their
-- spawn named instead, only while it is valid and still theirs.

local function eq(got, want, what)
    if got ~= want then error(what .. ": got " .. tostring(got) .. ", want " .. tostring(want), 2) end
end

StaticFindObject = function() return "BlamUnitComponent" end

local function biped(x, controller, valid)
    local unit = {
        IsValid = function() return true end,
        GetControllingPlayerDatumIndex = function() return controller end,
    }
    return {
        IsValid = function() return valid ~= false end,
        GetComponentByClass = function(_, class)
            assert(class == "BlamUnitComponent", "asks for the unit component")
            return unit
        end,
        K2_GetActorLocation = function() return { X = x, Y = 0, Z = 0 } end,
    }
end

local Markers = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({ Hill = {} })
local at = Markers.bipedAt

eq(at(nil, 1), nil, "a player the HUD doesn't know")
eq(at({}, 1), nil, "no spawn seen yet")
eq(at({ biped = biped(500, 0x00ab0001) }, 1).X, 500, "their biped")
eq(at({ biped = biped(500, 1) }, 1).X, 500, "a datum with no salt")
eq(at({ biped = biped(500, 0x00ab0002) }, 1), nil, "a pooled actor now someone else's")
eq(at({ biped = biped(500, -1) }, 1), nil, "a body nobody controls")
eq(at({ biped = biped(500, 0x00ab0001, false) }, 1), nil, "a freed actor")
eq(at({ biped = biped(500, 0x00ab0001), dead = true }, 1), nil, "a dead player")

-- A handle whose reads throw is unknown, not an error.
local broken = { IsValid = function() error("freed") end }
eq(at({ biped = broken }, 1), nil, "a read that throws")

-- Seated: the biped hangs off the vehicle but keeps the place they got in at
-- (#348), so the place is the vehicle's, and the vehicle is what to follow.
local seated = biped(500, 0x00ab0001)
local warthog = { IsValid = function() return true end, K2_GetActorLocation = function() return { X = 9000, Y = 0, Z = 0 } end }
seated.GetAttachParentActor = function() return warthog end
local place, body = at({ biped = seated }, 1)
eq(place.X, 9000, "a seated player is where the vehicle is")
eq(body, warthog, "and the vehicle is followed")
local walker = biped(500, 0x00ab0001)
walker.GetAttachParentActor = function() return nil end
place, body = at({ biped = walker }, 1)
eq(place.X, 500, "on foot, their own place")
eq(body, walker, "and their biped")

-- From the simulation's roster (Scripts/roster.lua): every player alive, in
-- seat order, at their unit's or vehicle's place; nobody dead; `me` by the
-- local player's index; team only in a team game; `actor` reads the seat
-- again for the markers that follow every frame.
local asked = {}
local fakeRoster = { at = function(index) asked[#asked + 1] = index; return { X = index * 10, Y = 0, Z = 0 } end }
local withRoster = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({ Hill = {}, Roster = fakeRoster })
local r = { seats = {
    [5] = { alive = true, at = { X = 500, Y = 1, Z = 2 } },
    [0] = { alive = true, at = { X = 0, Y = 0, Z = 0 } },
    [3] = { alive = false, at = { X = 300, Y = 0, Z = 0 } },
} }
local match = { mode = { teams = true }, players = { [0] = { team = "red" }, [5] = { team = "blue" } } }
local list = withRoster.fromRoster(match, r, 5)
eq(#list, 2, "two alive")
eq(list[1].index, 0, "in seat order")
eq(list[2].index, 5, "then the next")
eq(list[2].me, true, "the local player by index")
eq(list[1].me, false, "another")
eq(list[2].at.X, 500, "their place")
eq(list[2].team, "blue", "their team")
eq(list[2].actor().X, 50, "the follower reads their seat")
eq(asked[1], 5, "by index")
eq(list[2].actor, withRoster.fromRoster(match, r, 5)[2].actor, "one follower a seat, made once")
match.mode.teams = false
eq(withRoster.fromRoster(match, r, 5)[2].team, nil, "no team in free for all")
eq(#withRoster.fromRoster(match, { seats = {} }, 0), 0, "nobody")

-- `me` is the seat this machine's game marks as local user 0, whatever index
-- the HUD read: a joiner whose PlayerStates all said 0 (two copies on one PC)
-- took the host's seat 0 for its own.
local joiner = { seats = {
    [0] = { alive = true, here = false, user = -1, at = { X = 0, Y = 0, Z = 0 } },
    [1] = { alive = true, here = true, user = 0, at = { X = 100, Y = 0, Z = 0 } },
} }
list = withRoster.fromRoster(match, joiner, 0)
eq(list[1].me, false, "the host's seat is not the joiner's")
eq(list[2].me, true, "the joiner's own seat, by its local user")
-- A splitscreen player (local user 1) is this machine's but not the HUD's player.
local split = { seats = {
    [0] = { alive = true, here = true, user = 1, at = { X = 0, Y = 0, Z = 0 } },
    [2] = { alive = true, here = true, user = 0, at = { X = 0, Y = 0, Z = 0 } },
} }
list = withRoster.fromRoster(match, split, 0)
eq(list[1].me, false, "local user 1 is not me")
eq(list[2].me, true, "local user 0 is")
-- No seat marked local (no users map): the HUD's index.
local unmarked = { seats = { [3] = { alive = true, at = { X = 0, Y = 0, Z = 0 } } } }
eq(withRoster.fromRoster(match, unmarked, 3)[1].me, true, "the index when no seat is marked")

-- One read for both Assault views, each with its own role clock.
do
    local views, reads = {}, 0
    local marks = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({
        Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua"),
        readLevel = function(code)
            eq(code, "TST", "Assault map")
            reads = reads + 1
            return '{"ctf":{"assault_red":[[1,2,3,4],[5,6,7,8]],"assault_blue":[[-1,-2,-3,4]]}}'
        end,
        FlagMark = { new = function(_, side)
            views[#views+1] = side
            return { tick = function() end }
        end },
    })
    local round = { code="TST", mode={ family="ctf", teams=true, sideSeconds=300 },
        players={ [0]={team="Red"}, [1]={team="Blue"} }, second={index=1} }
    for i = 1, 3 do marks.tick(round, i, {}, false, 0, "TST", {}) end
    eq(reads, 1, "read both teams' posts only once")
    eq(#views, 2, "two local markers")
    eq(views[1].posts, views[2].posts, "guest gets the same posts")
    eq(views[1].posts.Red[2].x, 5, "alternate red post")
    eq(views[2].posts.Blue[1].z, -3, "blue post")
end

-- Both views use the same neutral rules, with no Assault swap timer.
for _, neutral in ipairs({ "flag", "bomb" }) do
    local views, grips, reads = {}, {}, 0
    local marks = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({
        Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua"),
        readLevel = function()
            reads = reads + 1
            return '{"ctf":{"assault_red":[[3,0,0,2]],"assault_blue":[[4,0,0,2]],'
                .. '"neutral_flag_red":[[5,0,0,1]],"neutral_flag_blue":[[6,0,0,1]]}}'
        end,
        FlagPose = {},
        OddballGrip = { new = function() return {} end },
        FlagMark = { new = function(_, side, grip)
            grips[#views + 1] = grip
            views[#views + 1] = side
            return { tick = function() end }
        end },
    })
    local round = { code="TST", mode={ family="ctf", teams=true, neutral=neutral },
        players={ [0]={team="Red"}, [1]={team="Blue"} }, second={index=1} }
    for i = 1, 3 do marks.tick(round, i, {}, false, 0, "TST", {}) end
    eq(#views, 2, "two neutral markers")
    assert(grips[1] and grips[2] and grips[1] ~= grips[2], "two independent local grips")
    eq(grips[1].team, "Red", "primary carrier's gloves")
    eq(grips[2].team, "Blue", "guest carrier's gloves")
    eq(reads, 1, "neutral site information read once")
    eq(views[1].posts, views[2].posts, "shared parsed posts")
    for _, side in ipairs(views) do
        eq(side.neutral, neutral, "neutral variant retained per view")
        eq(side.seconds, nil, "no timed side change")
        eq(side.posts.Red[1].x, neutral == "flag" and 5 or 3, "correct red goal")
        eq(side.posts.Blue[1].x, neutral == "flag" and 6 or 4, "correct blue goal")
    end
end

-- The carrier's local seat can change as the roster fills in. Use the
-- carrier's team for either objective, and no team in free-for-all.
local function objective()
    return { tick = function() end }
end
local objectives = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({
    Hill = {}, FlagPose = {}, FlagMark = { new=objective, ball=objective },
    OddballGrip = { new=function() return {} end },
})
for _, family in ipairs({ "ctf", "oddball" }) do
    local round = { mode={ family=family, teams=true }, players={ [0]={team="Red"}, [4]={team="Blue"} } }
    objectives.tick(round, 0, nil, false, 0)
    eq(round.grip.team, "Red", family .. " host gloves")
    objectives.tick(round, 1, nil, false, 4)
    eq(round.grip.team, "Blue", family .. " guest gloves")
end
local free = { mode={ family="oddball", teams=false }, players={ [0]={team="Red"} } }
objectives.tick(free, 0, nil, false, 0)
eq(free.grip.team, nil, "free-for-all keeps the equipped armour")

-- The two cameras must never alternately move the same waypoint. Both
-- receive hill changes, while only the first marker draws the world mesh.
do
    local reads, frames = 0, {}
    local hill = { new = function()
        local m = { tick = function() end, hide = function() end }
        m.start = function()
            reads = reads + 1
            m.hills, m.live = { {}, {} }, 1
            return 2
        end
        m.frame = function(pc) frames[pc.Player.ControllerId] = m end
        m.moved = function(index) m.live = index + 1 end
        return m
    end }
    local pair = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({ Hill = hill, log = function() end })
    local playing = { mode = { family = "king" }, players = {}, second = { index = 5, bounds = { [0] = "top", [1] = "bottom" } } }
    local function pc(id) return { Player = { ControllerId = id }, IsLocalController = function() return true end } end
    local a, b = pc(0), pc(1)
    pair.tick(playing, 0, a, false, 0, "BGL", b)
    eq(reads, 1); eq(playing.hill.hills, playing.second.hill.hills)
    eq(playing.second.hill.screenOnly, true)
    eq(hill.bounds(a), "top"); eq(hill.bounds(b), "bottom")
    pair.incident(playing, { name = "hill_moved", value = 1 }, 0)
    pair.frame(playing, b, 1); pair.frame(playing, a, 1)
    eq(frames[0], playing.hill); eq(frames[1], playing.second.hill)
    eq(frames[0].live, 2); eq(frames[1].live, 2)
    local ctx = { get = function() error("controller was already resolved") end }
    frames = {}
    pair.frame(playing, nil, 2, ctx, 27, { IsLocalController = function() return false end })
    eq(next(frames), nil, "remote controllers never move local markers")
    pair.frame(playing, nil, 2, ctx, 26, b)
    pair.frame(playing, a, 2, ctx, 25)
    eq(frames[0], playing.hill); eq(frames[1], playing.second.hill)
    pair.hide(playing)
end

-- The HUD goes off between two turns of a marker: it goes at once, for both
-- players of a split screen.
do
    local function paced()
        local m = { next = 0, start = function() return 1 end }
        m.tick = function(now, _, hidden)
            if now >= m.next then m.next, m.hidden = now + 10, hidden end
        end
        return m
    end
    local function warfare()
        local m = paced()
        local tick = m.tick
        m.tick = function(_, ...) return tick(...) end
        return m
    end
    local kinds = { Hill = { new = paced }, Race = { new = paced }, FlagMark = { new = paced, ball = paced },
        Warfare = { new = warfare }, log = function() end }
    for family, name in pairs({ king = "hill", race = "race", ctf = "flags", oddball = "ball", warfare = "warfare" }) do
        local all = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new(kinds)
        local game = { mode = { family = family }, players = {}, second = { index = 1 } }
        local views = family == "warfare" and { game } or { game, game.second }
        all.tick(game, 0, {}, false, 0, "PWR", {})
        all.tick(game, 1, {}, true, 0, "PWR", {})
        for _, view in ipairs(views) do eq(view[name].hidden, false, family .. ": not its turn yet") end
        all.follow(game, 1, {}, true, 0, "PWR", {})
        for i, view in ipairs(views) do eq(view[name].hidden, true, family .. ": player " .. i .. "'s goes with the HUD") end
    end
end

print("ok")
