-- MJOLNIR HUD: what a match marks in the world, by game type family: the hill
-- (Scripts/hill.lua), the next flag (Scripts/race.lua), the Juggernaut
-- (Scripts/juggernaut.lua), the flags and Oddball's ball (Scripts/flagmark.lua).
-- main.lua holds this one module, so its tick and handlers do not each carry
-- the five.

local Markers = {}

--- `deps`: Hill, Race, Juggernaut, FlagMark, Board, Waypoint (the modules), readLevel(map),
--- log(text), and Roster (Scripts/roster.lua's reader; optional).
function Markers.new(deps)
    local self = {}
    local bounds
    deps.Hill.bounds = function(pc) return bounds and bounds[pc.Player.ControllerId] end
    deps.Hill.Waypoint, deps.Hill.log, deps.Hill.fit = deps.Waypoint, deps.log, deps.fit
    deps.Hill.transforms = deps.transforms
    if deps.Waypoint then deps.Waypoint.resident = deps.resident end
    if deps.Instruments then deps.Instruments.resident = deps.resident end
    if deps.FlagMark then deps.FlagMark.resident = deps.resident end
    if deps.OddballGrip then deps.OddballGrip.resident = deps.resident end
    if deps.FlagMark and deps.FlagMark.watchHud then deps.FlagMark.watchHud(deps.onHud) end
    if deps.FlagMark and deps.FlagMark.observe and deps.observe then deps.FlagMark.observe(deps.observe) end
    function self.preload()
        if deps.OddballGrip then deps.OddballGrip.preload(deps.log) end
    end

    local roster = deps.Roster
    -- One follower a seat, made once: a marker that follows a player every
    -- frame calls it for their place (Hill's track).
    local followers = {}
    local function follower(index)
        local f = followers[index]
        if not f then
            f = function() return roster.at(index) end
            followers[index] = f
        end
        return f
    end

    -- A remote carrier's Unreal biped can stay at the pickup while their
    -- simulation unit moves. Match the whole handle, including its salt.
    local function carrierByUnit(unit, user)
        local r = roster and roster.read()
        if not r then return end
        for index, seat in pairs(r.seats) do
            if seat.alive and seat.unit == unit then
                return seat.at, follower(index), seat.here and seat.user == (user or 0)
            end
        end
    end

    local function guestCarrier(unit) return carrierByUnit(unit, 1) end

    local unitClass

    --- Where another player's body stands, and the actor it was read from:
    --- the biped their spawn named (main.lua's player_spawn), while it is
    --- still valid, they are alive, and it is still their unit (actors are
    --- pooled); nil when unknown. A seated player's biped actor hangs off the
    --- vehicle's but keeps the place they got in at, so their marker and
    --- beacon stayed there while they drove off (Blood Gulch, test copies,
    --- 2026-11-07, #348): then it is the vehicle's place, and the vehicle.
    local function bipedAt(p, index)
        local biped = p and not p.dead and p.biped
        if not biped then return nil end
        local at, body
        pcall(function()
            if not biped:IsValid() then return end
            unitClass = unitClass or (deps.resident or StaticFindObject)("/Script/BlamSynchronization.BlamUnitComponent")
            local unit = biped:GetComponentByClass(unitClass)
            if not (unit and unit:IsValid()) then return end
            local datum = unit:GetControllingPlayerDatumIndex()
            if type(datum) ~= "number" or datum == -1 or math.floor(datum % 65536) ~= index then return end
            local okP, parent = pcall(function() return biped:GetAttachParentActor() end)
            if okP and parent and parent:IsValid() then
                at, body = parent:K2_GetActorLocation(), parent
            else
                at, body = biped:K2_GetActorLocation(), biped
            end
        end)
        -- A rider's team marker follows the vehicle. Personal equipment
        -- needs the actual Spartan, including while the rider is seated.
        return at, at and body or nil, at and biped or nil
    end
    self.bipedAt = bipedAt

    --- Each player with a body: { index, at, team, me, actor }, `actor` the
    --- pawn or biped `at` was read from, for a marker that follows it every
    --- frame (checked before each use). Players, not AI: the
    --- scripts walk players, so bots neither hold a hill nor contest one. Every
    --- pawn is read here and now, never kept. Only this machine's own pawn
    --- follows its player: another player's sits at the world's origin here,
    --- or on a fireteam client is gone altogether (two PCs, 2026-11-07, which
    --- hid a contested hill and put a remote Juggernaut's marker at the
    --- origin), so they are read from their biped, and left out while it is
    --- unknown.
    --- playersOn's list from the simulation's roster (Scripts/roster.lua):
    --- every player alive, their place their unit's or, seated, their
    --- vehicle's; `actor` is a function that reads the seat's place again,
    --- for the markers that follow them every frame. Every peer reads its
    --- own simulation, so a remote player is where this machine's game has
    --- them, not where an actor was left.
    --- `me` is this machine's player: the seat its own game marks as local
    --- user 0, or the HUD's index (`me`) when no seat is marked. Two copies
    --- of the game on one PC read index 0 from every PlayerState (2026-11-09),
    --- so the index alone made a joiner take the host's seat for its own.
    local function fromRoster(match, r, me, user)
        local mine
        for index = 0, 15 do
            local seat = r.seats[index]
            if seat and seat.here and seat.user == (user or 0) then
                mine = index
                break
            end
        end
        if mine == nil then mine = me end
        local players = {}
        for index = 0, 15 do
            local seat = r.seats[index]
            if seat and seat.alive then
                local p = match.players[index]
                players[#players + 1] = {
                    index = index,
                    at = seat.at,
                    team = match.mode.teams and p and p.team or nil,
                    me = index == mine,
                    actor = follower(index),
                }
            end
        end
        return players
    end
    self.fromRoster = fromRoster

    local function playersOn(match, pc, myIndex, user)
        return function()
            local r = roster and roster.read()
            if r then return fromRoster(match, r, myIndex, user) end
            local players = {}
            local mine = pc.Pawn
            local myAddress = mine and mine:IsValid() and mine:GetAddress() or nil
            pc:GetWorld().GameState.PlayerArray:ForEach(function(_, element)
                local ps = element:get()
                local pawn = ps:GetPawn()
                local index = ps.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
                local p = match.players[index]
                local me = pawn and pawn:IsValid() and pawn:GetAddress() == myAddress
                local at, actor
                if me then
                    at, actor = pawn:K2_GetActorLocation(), pawn
                else
                    at, actor = bipedAt(p, index)
                end
                if at then
                    players[#players + 1] = {
                        index = index,
                        at = at,
                        team = match.mode.teams and p and p.team or nil,
                        me = me or false,
                        actor = actor,
                    }
                end
            end)
            return players
        end
    end

    --- The laps the local player's side has done: its own, or in a team game
    --- the team's, as the score to win counts them.
    local function lapsDone(match, me)
        local mine = match.players[me]
        if not mine then return 0 end
        if match.mode.teams then return deps.Board.totals(match)[mine.team] or 0 end
        return mine.objectiveScore or 0
    end

    local function objectiveSides(match)
        local mode = match.mode
        if mode.sideSeconds or mode.neutral then
            return { seconds = mode.sideSeconds, host = match.host, neutral = mode.neutral, posts = match.posts }
        end
    end

    local function made(match)
        local family = match.mode.family
        if family == "king" and not match.hill then
            match.hill = deps.Hill.new(deps.readLevel)
            deps.log("hill marker: " .. match.hill.start(match.code) .. " hill(s)")
        elseif family == "race" and not match.race then
            match.race = deps.Race.new(deps.Hill, deps.readLevel, match.mode.rally)
            deps.log("race marker: " .. match.race.start(match.code) .. " flag(s)")
        elseif family == "juggernaut" and not match.juggernaut then
            match.juggernaut = deps.Juggernaut.new(deps.Hill, match.mode.holder)
        elseif family == "ctf" and not match.flags then
            local side = objectiveSides(match)
            if side and deps.readLevel then
                local text = deps.readLevel(match.code)
                local prefix = side.neutral == "flag" and "neutral_flag_" or "assault_"
                match.posts = { Red = deps.Hill.parse(text, prefix .. "red"), Blue = deps.Hill.parse(text, prefix .. "blue") }
                side.posts = match.posts
            end
            match.grip = deps.OddballGrip and deps.FlagPose and deps.OddballGrip.new(deps.log, deps.FlagPose)
            match.flags = deps.FlagMark.new(deps.Hill, side, match.grip, carrierByUnit)
        elseif family == "oddball" and not match.ball then
            match.grip = deps.OddballGrip and deps.OddballGrip.new(deps.log)
            match.ball = deps.FlagMark.ball(deps.Hill, match.grip, carrierByUnit)
        elseif family == "warfare" and not match.warfare then
            match.warfare = deps.Warfare.new({ Hill = deps.Hill, readLevel = deps.readLevel,
                readSnapshot = deps.readWarfare, bipedAt = bipedAt, Canopy = deps.Canopy,
                Grips = deps.Grips, Input = deps.WarfareInput, Instruments = deps.Instruments,
                Countdown = deps.WarfareCountdown, Spectate = deps.WarfareSpectate, log = deps.log,
                Voice = deps.WarfareVoice, voiceIO = deps.voiceIO,
                controls = deps.flightControls, pumpFlight = deps.pumpFlight, blocked = deps.flightBlocked,
                gamepad = deps.gamepad, fit = deps.fit,
                requestJump = deps.warfareJump, onJump = deps.warfareJumped,
                onCanopy = deps.warfareCanopy, onStage = deps.warfareStage, onSite = deps.warfareSite })
            deps.log("warfare markers: " .. match.warfare.start(match.code) .. " site(s)")
        end
    end

    -- The second player needs their own distance, bearing, target and
    -- checkpoint. Share the parsed map, world meshes and equipment.
    local function makeGuest(match, view)
        if match.hill and not view.hill then
            view.hill = deps.Hill.new(deps.readLevel)
            view.hill.screenOnly, view.hill.hills, view.hill.live = true, match.hill.hills, match.hill.live
        elseif match.race and not view.race then
            view.race = deps.Race.new(deps.Hill, deps.readLevel, match.mode.rally)
            view.race.screenOnly, view.race.flags = true, match.race.flags
        elseif match.juggernaut and not view.juggernaut then
            view.juggernaut = deps.Juggernaut.new(deps.Hill, match.mode.holder)
            view.juggernaut.screenOnly, view.juggernaut.it = true, match.juggernaut.it
        elseif match.flags and not view.flags then
            -- First-person arms belong to the local pawn. A shared objective
            -- can be carried by either seat, independent of the other view.
            if match.mode.neutral and deps.OddballGrip and deps.FlagPose then
                view.grip = deps.OddballGrip.new(deps.log, deps.FlagPose)
            end
            view.flags = deps.FlagMark.new(deps.Hill, objectiveSides(match), view.grip, guestCarrier)
        elseif match.ball and not view.ball then
            view.ball = deps.FlagMark.ball(deps.Hill, nil, guestCarrier)
        end
    end

    local function tickView(match, view, now, pc, hidden, me, user)
        if view.hill then view.hill.tick(now, pc, hidden, playersOn(match, pc, me, user)) end
        if view.race then view.race.tick(now, pc, hidden, lapsDone(match, me), match.mode.toWin or 0) end
        if view.juggernaut then view.juggernaut.tick(now, pc, hidden, me, playersOn(match, pc, me, user)) end
        if view.flags or view.ball then
            local mine = match.players[me]
            -- The gloves belong to the carrier, regardless of the flag's colour.
            if view.grip and match.mode.teams and mine then view.grip.team = mine.team end
            if view.flags then view.flags.tick(now, pc, hidden, mine and mine.team) end
            if view.ball then view.ball.tick(now, pc, hidden) end
        end
    end

    function self.tick(match, now, pc, hidden, me, currentCode, guest)
        local view = match.second
        bounds = view and view.bounds
        made(match)
        tickView(match, match, now, pc, hidden, me, 0)
        if view and guest then
            makeGuest(match, view)
            tickView(match, view, now, guest, hidden, view.index, 1)
        end
        if match.warfare then return match.warfare.tick(match, now, pc, hidden, me, currentCode) end
    end

    --- The HUD went off or came back: the markers go with it, not at their next
    --- turn. (The Juggernaut's looks every time.) The same arguments as `tick`.
    function self.follow(match, ...)
        for _, view in ipairs({ match, match.second }) do
            for _, name in ipairs({ "hill", "race", "flags", "ball", "warfare" }) do
                if view[name] then view[name].next = 0 end
            end
        end
        return self.tick(match, ...)
    end

    --- A host gets a tick for every controller. Hitches supplies either
    --- the first local player or another controller, plus its address.
    --- Without timing, resolve the context here and check the seat.
    function self.frame(match, pc, now, ctx, address, other)
        local marker = match.hill or match.race or match.juggernaut or match.flags or match.ball or match.warfare
        if not marker then return end
        local primary = ctx and pc
        pc = pc or other or ctx:get()
        if not primary and not pc:IsLocalController() then return end
        local guest = match.second and not primary and pc.Player.ControllerId == 1
        if guest then
            local view = match.second
            marker = view.hill or view.race or view.juggernaut or view.flags or view.ball
        end
        if marker then
            if deps.transforms then deps.transforms.begin(guest, address) end
            marker.frame(pc, now, address)
        end
    end

    function self.hide(match)
        if match.second then self.hide(match.second) end
        for _, marker in ipairs({ match.hill or false, match.race or false, match.juggernaut or false,
            match.flags or false, match.ball or false, match.warfare or false }) do
            if marker then marker.hide() end
        end
    end

    --- What the markers know, as one line (`mjolnir_markers` logs it): the
    --- live hill or the Juggernaut, and where each player stands for them.
    function self.describe(match, pc, me)
        if not match then return "no match" end
        local parts = { "family " .. tostring(match.mode and match.mode.family) }
        if match.hill then parts[#parts + 1] = "hill " .. tostring(match.hill.live) end
        if match.juggernaut then parts[#parts + 1] = "it " .. tostring(match.juggernaut.it) end
        local r = roster and roster.read()
        parts[#parts + 1] = r and "from the simulation" or "from actors"
        if match.warfare then
            local s = match.warfare.snapshot
            parts[#parts + 1] = s and ("phase " .. s.phase .. "; instance " .. s.instance .. "; tick " .. s.tick) or "no live warfare snapshot"
        end
        local seen = {}
        for _, p in ipairs(playersOn(match, pc, me)()) do
            seen[p.index] = true
            parts[#parts + 1] = string.format("p%d%s at %.0f %.0f %.0f", p.index, p.me and " (me)" or "",
                p.at.X, p.at.Y, p.at.Z)
        end
        for index, p in pairs(match.players or {}) do
            if not seen[index] and p.name and not p.bot then
                parts[#parts + 1] = string.format("p%d unknown (%s%s)", index, p.dead and "dead" or "alive",
                    p.biped and ", stale biped" or ", no biped")
            end
        end
        return table.concat(parts, "; ")
    end

    --- An incident a marker reads. Returns true when someone new became the
    --- Juggernaut, for the feed.
    function self.incident(match, inc, me)
        if match.second then self.incident(match.second, inc, match.second.index) end
        if inc.name == "hill_moved" and match.hill then
            match.hill.moved(inc.value)
        elseif inc.name == "checkpoint_reached" and match.race then
            match.race.checkpoint(inc.cause, inc.value, me)
        elseif inc.name == "checkpoint_reached" and match.hill then
            -- A moving hill's silent resend on each spawn, for joiners.
            match.hill.moved(inc.value)
        elseif inc.name == "new_juggernaut" and match.juggernaut then
            return match.juggernaut.named(inc.cause)
        end
        return false
    end

    return self
end

return Markers
