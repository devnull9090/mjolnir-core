-- Presentation model, independent of Unreal. Teams are reported by the
-- simulation, never guessed from player order or alternating player indices.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Board = {}

-- One row per variant id. `family` is what the variants of an engine share
-- (the hill, the ball, the flags); `snapshot` is the incident that carries a
-- player's absolute score, for the stat `objectiveScore`
-- (crates/blam-megalo/src/objectives.rs); `suicidePenalty` says the script takes
-- a point for a suicide; `rally` is one live flag for everyone. The `juggernaut`
-- family's `holder` says what the one who holds the role reads (`line`), what
-- the feed says of them (`feed`), and `unseen` that nobody gets a beacon on
-- them, because the mode hides them (Scripts/juggernaut.lua).
local function timed(title, family, snapshot, teams)
    return { title = title, toWin = 120, unit = "seconds", stat = "objectiveScore", family = family,
        snapshot = snapshot, teams = teams }
end
local function flags(title, toWin, unit, teams, rally)
    return { title = title, toWin = toWin, unit = unit, stat = "objectiveScore", family = "race",
        snapshot = "final_lap", teams = teams, rally = rally }
end

Board.modes = {
    slayer = { title = "SLAYER", toWin = 25, unit = "kills", stat = "kills", family = "slayer", suicidePenalty = true },
    team_slayer = { title = "TEAM SLAYER", toWin = 50, unit = "kills", stat = "kills", teams = true,
        family = "slayer", suicidePenalty = true },
    ctf = { title = "CAPTURE THE FLAG", toWin = 3, unit = "captures", stat = "captures", teams = true, family = "ctf" },
    assault = { title = "ASSAULT", toWin = 3, unit = "captures", stat = "captures", teams = true, family = "ctf",
        sideSeconds = 300 },
    neutral_flag = { title = "NEUTRAL FLAG", toWin = 3, unit = "captures", stat = "captures", teams = true,
        family = "ctf", neutral = "flag" },
    neutral_bomb = { title = "NEUTRAL BOMB", toWin = 3, unit = "plants", stat = "captures", teams = true,
        scoreHeading = "PLANTS", family = "ctf", neutral = "bomb" },
    oddball = timed("ODDBALL", "oddball", "ball_taken"),
    team_oddball = timed("TEAM ODDBALL", "oddball", "ball_taken", true),
    juggernaut = { title = "JUGGERNAUT", toWin = 15, unit = "points", stat = "objectiveScore", family = "juggernaut",
        snapshot = "ball_taken", holder = {
            line = function() return L("hud.holder.juggernaut", "YOU ARE THE JUGGERNAUT") end,
            feed = function() return L("hud.feed.juggernaut", "is the Juggernaut") end,
        } },
    stalker = { title = "STALKER", toWin = 10, unit = "points", stat = "objectiveScore", family = "juggernaut",
        snapshot = "ball_taken", holder = {
            line = function() return L("hud.holder.stalker", "YOU ARE THE STALKER") end,
            feed = function() return L("hud.feed.stalker", "is the Stalker") end,
            unseen = true,
        } },
    reverse_tag = { title = "REVERSE TAG", toWin = 120, unit = "seconds", stat = "objectiveScore", family = "juggernaut",
        snapshot = "ball_taken", holder = {
            line = function() return L("hud.holder.reverse_tag", "YOU ARE IT") end,
            feed = function() return L("hud.feed.reverse_tag", "is it") end,
        } },
    koth = timed("KING OF THE HILL", "king", "hill_controlled"),
    crazy_king = timed("CRAZY KING", "king", "hill_controlled"),
    team_koth = timed("TEAM KING", "king", "hill_controlled", true),
    race = flags("RACE", 3, "laps"),
    team_race = flags("TEAM RACE", 6, "laps", true),
    rally = flags("RALLY", 15, "flags", nil, true),
    team_rally = flags("TEAM RALLY", 15, "flags", true, true),
    forge = { title = "FORGE", toWin = 25, unit = "kills", stat = "kills", family = "forge" },
}

-- Extra bundled modes carry their presentation alongside the lobby/loader
-- descriptor, rather than another parallel hard-coded variant list.
function Board.registerModes(descriptors)
    for id, descriptor in pairs(descriptors or {}) do
        if descriptor.toWin and descriptor.stat and descriptor.family then
            local mode = {}
            for k, v in pairs(descriptor) do mode[k] = v end
            mode.title = L.upper(descriptor.title or descriptor.name or id)
            Board.modes[id] = mode
        end
    end
end

function Board.team(value)
    if value == "Red" or value == "Blue" then return value end
    return nil
end

function Board.score(player, mode)
    if mode.teamOnlyScore then return 0 end
    return player[mode.stat or "kills"] or 0
end

function Board.totals(match)
    local mode = match.mode or Board.modes[match.variant]
    if mode and mode.authoritativeTeams then
        return { Red = match.teams[0] or 0, Blue = match.teams[1] or 0 }
    end
    if mode and mode.teams and mode.stat == "objectiveScore" then
        -- A team's score is the sum of its players', as the simulation adds it
        -- up. Those who left keep their row until the seat is reused,
        -- when their points move into the team's departed total.
        local departed = match.departed or {}
        local totals = { Red = departed.Red and departed.Red.objectiveScore or 0,
            Blue = departed.Blue and departed.Blue.objectiveScore or 0 }
        for _, player in pairs(match.players) do
            local team = Board.team(player.team)
            if team then totals[team] = totals[team] + (player.objectiveScore or 0) end
        end
        return totals
    end
    if match.variant ~= "team_slayer" then
        return { Red = match.teams[0] or 0, Blue = match.teams[1] or 0 }
    end
    local totals = { Red = 0, Blue = 0 }
    for _, kill in ipairs(match.teamKills) do
        -- Resolve delayed assignment once; a later switch or quit must not
        -- transfer or erase an earned team point.
        if not kill.team then
            local player = kill.earner or match.players[kill.player]
            kill.team = player and Board.team(player.team)
            if kill.team then kill.earner = nil end
        end
        if totals[kill.team] then totals[kill.team] = totals[kill.team] + (kill.points or 1) end
    end
    return totals
end

-- Mode descriptors and player records also go into results and relays.
-- Translate the labels only when drawing the HUD on this machine.
function Board.heading(mode)
    if mode.scoreHeading == "CONTROL" then return L("hud.control", "CONTROL") end
    if mode.scoreHeading == "PLANTS" then return L("hud.plants", "PLANTS") end
    if mode.scoreHeading then return mode.scoreHeading end
    if mode.stat == "captures" then return L("hud.captures", "CAPTURES") end
    if mode.family == "race" then
        return mode.rally and L("hud.flags", "FLAGS") or L("hud.laps", "LAPS")
    end
    return L("hud.score", "SCORE")
end

function Board.goal(mode)
    local n, unit = mode.toWin, mode.unit
    if unit == "kills" then return L.plural("hud.goal.kills", n, "FIRST TO {count} KILL", "FIRST TO {count} KILLS") end
    if unit == "points" then return L.plural("hud.goal.points", n, "FIRST TO {count} POINT", "FIRST TO {count} POINTS") end
    if unit == "captures" then return L.plural("hud.goal.captures", n, "FIRST TO {count} CAPTURE", "FIRST TO {count} CAPTURES") end
    if unit == "plants" then return L.plural("hud.goal.plants", n, "FIRST TO {count} PLANT", "FIRST TO {count} PLANTS") end
    if unit == "seconds" then return L.plural("hud.goal.seconds", n, "FIRST TO {count} SECOND", "FIRST TO {count} SECONDS") end
    if unit == "laps" then return L.plural("hud.goal.laps", n, "FIRST TO {count} LAP", "FIRST TO {count} LAPS") end
    if unit == "flags" then return L.plural("hud.goal.flags", n, "FIRST TO {count} FLAG", "FIRST TO {count} FLAGS") end
    if unit == "control" then return L.plural("hud.goal.control", n, "FIRST TO {count} CONTROL", "FIRST TO {count} CONTROL") end
    return L("hud.goal.custom", "FIRST TO {count} {unit}", { count = n, unit = L.upper(unit) })
end

function Board.players(count)
    return L.plural("hud.players", count, "{count} PLAYER", "{count} PLAYERS")
end

function Board.teamHeading(team)
    if team == "Red" then return L("hud.red_team", "RED TEAM") end
    if team == "Blue" then return L("hud.blue_team", "BLUE TEAM") end
    return L("hud.unassigned", "AWAITING ASSIGNMENT")
end

function Board.teamFeed(team)
    return team == "Red" and L("hud.feed.red_team", "Red team") or L("hud.feed.blue_team", "Blue team")
end

function Board.playerName(p)
    if not p.guestNumber and (p.display or p.name) then return p.display or p.name end
    return L("hud.player", "Player {number}", { number = p.guestNumber or p.index + 1 })
end

function Board.summary(match, localPlayer, opponent)
    local mine = match.players[localPlayer]
    if mine and mine.left then mine = nil end
    if match.mode.teams then
        local totals = Board.totals(match)
        return { left = totals.Red, right = totals.Blue,
            leftLabel = mine and mine.team == "Red" and L("hud.red_you", "RED / YOU") or L("hud.red", "RED"),
            rightLabel = mine and mine.team == "Blue" and L("hud.blue_you", "BLUE / YOU") or L("hud.blue", "BLUE"),
            leftTeam = "Red", rightTeam = "Blue" }
    end
    -- The board sorts ties for display, but a shared lead belongs to no
    -- single portrait. A suicide can leave even the highest score negative.
    local best, leader
    local duel = opponent ~= nil and match.players[opponent] and not match.players[opponent].left
    for _, player in pairs(match.players) do
        if not player.left then
            if player.index ~= localPlayer and player.index ~= opponent then duel = false end
            local score = Board.score(player, match.mode)
            if best == nil or score > best then
                best, leader = score, player.index
            elseif score == best then
                leader = nil
            end
        end
    end
    -- In a local duel a leader bar can show the same player's score
    -- twice. Both players need to see the other score, even in a tie.
    if duel and mine then
        local guest = match.second and match.second.index == localPlayer
        return { left = Board.score(mine, match.mode), right = Board.score(match.players[opponent], match.mode),
            leftLabel = guest and "P2" or "P1", rightLabel = guest and "P1" or "P2" }
    end
    return { left = mine and Board.score(mine, match.mode) or 0, right = best or 0,
        leaderIndex = best ~= 0 and leader or nil,
        leftLabel = L("hud.you", "YOU"), rightLabel = L("hud.leader", "LEADER") }
end

function Board.rows(players, mode, totals, departed)
    local sorted = {}
    for _, player in pairs(players) do
        if not player.left then sorted[#sorted + 1] = player end
    end
    table.sort(sorted, function(a, b)
        local sa, sb = Board.score(a, mode), Board.score(b, mode)
        if sa ~= sb then return sa > sb end
        if a.kills ~= b.kills then return a.kills > b.kills end
        if a.deaths ~= b.deaths then return a.deaths < b.deaths end
        return a.index < b.index
    end)
    local rows = {}
    if not mode.teams then
        for _, p in ipairs(sorted) do rows[#rows + 1] = { player = p } end
        return rows
    end
    -- A team row's kills, assists and deaths are its players' (#495), with those who
    -- left still counted, as the team's score keeps what they earned.
    local kills, assists, deaths = {}, {}, {}
    for side, past in pairs(departed or {}) do
        kills[side], assists[side], deaths[side] = past.kills, past.assists, past.deaths
    end
    for _, p in pairs(players) do
        local team = Board.team(p.team) or "Unassigned"
        kills[team] = (kills[team] or 0) + (p.kills or 0)
        assists[team] = (assists[team] or 0) + (p.assists or 0)
        deaths[team] = (deaths[team] or 0) + (p.deaths or 0)
    end
    for _, team in ipairs({ "Red", "Blue", "Unassigned" }) do
        local members = {}
        for _, p in ipairs(sorted) do
            if (Board.team(p.team) or "Unassigned") == team then members[#members + 1] = p end
        end
        if team ~= "Unassigned" or #members > 0 then
            rows[#rows + 1] = { team = team, count = #members,
                total = team ~= "Unassigned" and ((totals or {})[team] or 0) or nil,
                kills = kills[team] or 0, assists = assists[team] or 0, deaths = deaths[team] or 0 }
            for _, p in ipairs(members) do rows[#rows + 1] = { player = p } end
        end
    end
    return rows
end

--- A frozen outcome travels from the scores to the podium and post-game.
--- Keep the original English headline for older readers of the results
--- header. Nobody has to infer a team, tie or player from those words.
function Board.outcome(match)
    -- A result the scores cannot show (Pelican Warfare's Covenant win).
    if match.winnerTitle then return { kind = "special", value = match.winnerId, legacy = match.winnerTitle } end
    if match.mode.teams then
        local totals = Board.totals(match)
        if totals.Red == totals.Blue then return { kind = "draw", legacy = "DRAW" } end
        local team = totals.Red > totals.Blue and "Red" or "Blue"
        return { kind = "team", value = team, legacy = string.upper(team) .. " TEAM WINS" }
    end
    local rows = Board.rows(match.players, match.mode)
    local first, second = rows[1] and rows[1].player, rows[2] and rows[2].player
    if not first or Board.score(first, match.mode) == 0
        or (second and Board.score(second, match.mode) == Board.score(first, match.mode)) then
        return { kind = "draw", legacy = "DRAW" }
    end
    local name = first.display or first.name or ("Player " .. tostring(first.index + 1))
    -- The guest's local seat label can differ from the name in the report.
    return { kind = "player", value = name, localName = Board.playerName(first), guestNumber = first.guestNumber,
        legacy = L.upper(name) .. " WINS", userId = first.userId }, first
end

--- Legacy headline and winning player for callers that still use this API.
function Board.winner(match)
    local outcome, champion = Board.outcome(match)
    return outcome.legacy, champion
end

local function field(value)
    return (tostring(value == nil and "" or value):gsub("[\t\r\n]", " "))
end

--- The finished match as tab-separated lines, for the post-game screen on
--- the menu (MJOLNIRLobby reads them back):
---   match  <code> <variant> <title> <mode title> <winner> <ended at> <match id or ->
---   outcome <team|player|draw|special> [<Red|Blue|player name|special id>] [<guest number>]
---   team   <Red|Blue> <total>
---   player <name> <score> <kills> <deaths> <team or -> <1 if local>
---          <hub account id or -> <hub name or -> <reports>
---   guest  <number> for a synthetic split-screen guest label only
---   medals <incident>=<count> ...   the player just above's, most earned
---          first, by the medal's incident name (MJOLNIRLobby's DLL has its
---          title and glyph); only when they earned any
---   series <score>,<score>,...      the player just above's score at evenly
---          spaced moments from the start to the end (Board.POINTS at most)
---   killsat <kills>,<kills>,...     and their kills at the same moments
---   clock  <seconds>                how long the match ran, once, last
--- An older MJOLNIRLobby skips the lines it does not know.
--- Players in standing order. The name is the in-game one; the account is
--- the hub's (docs/player_identity.md), which the post-game screen shows and
--- reports cite, with the match id.
--- A player's medals as { { name, count } } (the medal's incident name),
--- most earned first, then by name.
function Board.medals(p)
    local out = {}
    for name, count in pairs(p.medals or {}) do out[#out + 1] = { name = name, count = count } end
    table.sort(out, function(a, b)
        if a.count ~= b.count then return a.count > b.count end
        return a.name < b.name
    end)
    return out
end

--- The match over time, for the post-game charts: every STEP seconds each
--- player's score and kills so far. POINTS of them reach the results.
Board.STEP = 5
Board.POINTS = 48
Board.SAMPLES = 720 -- an hour; a longer match keeps every other sample

--- Takes a sample at `t` (seconds on the HUD's clock) when one is due, or
--- now when `force` (the end of the match).
function Board.sample(match, t, force)
    match.samples = match.samples or {}
    local samples = match.samples
    local last = samples[#samples]
    if not force and last and t - last.t < Board.STEP then return false end
    local score, kills = {}, {}
    for index, p in pairs(match.players) do
        local key = p.historyKey or index
        score[key] = Board.score(p, match.mode)
        kills[key] = p.kills or 0
    end
    samples[#samples + 1] = { t = t, score = score, kills = kills }
    if #samples > Board.SAMPLES then
        local kept = {}
        for i = 1, #samples, 2 do kept[#kept + 1] = samples[i] end
        match.samples = kept
    end
    return true
end

--- Player `index`'s `what` ("score" or "kills") at `points` evenly spaced
--- moments from the match's start to its last sample, each the latest sample
--- at or before that moment (0 before the first, and before they joined).
function Board.series(match, index, what, points)
    local samples = match.samples or {}
    local out = {}
    if #samples == 0 then return out end
    local first = match.startedAt or samples[1].t
    local span = math.max(samples[#samples].t - first, 1e-6)
    local p = match.players[index]
    local key = p and p.historyKey or index
    local at = 1
    for i = 1, points do
        local t = first + span * i / points
        while at < #samples and samples[at + 1].t <= t + 1e-6 do at = at + 1 end
        out[i] = samples[at].t <= t + 1e-6 and (samples[at][what][key] or 0) or 0
    end
    return out
end

function Board.results(match, localPlayer, endedAt, matchId)
    local outcome = match.over and match.over.outcome or Board.outcome(match)
    local lines = { table.concat({ "match", field(match.code), field(match.variant), field(match.title),
        field(match.mode.title), field(outcome.legacy), field(endedAt), field(matchId or "-") }, "\t") }
    lines[#lines + 1] = table.concat({ "outcome", outcome.kind, outcome.value and field(outcome.value),
        outcome.guestNumber and field(outcome.guestNumber) }, "\t")
    if match.mode.teams then
        local totals = Board.totals(match)
        for _, team in ipairs({ "Red", "Blue" }) do
            lines[#lines + 1] = table.concat({ "team", team, field(totals[team]) }, "\t")
        end
    end
    for _, row in ipairs(Board.rows(match.players, match.mode, Board.totals(match))) do
        local p = row.player
        if p then
            local seat = match.second and (p.index == localPlayer and "P1" or p.index == match.second.index and "P2")
            lines[#lines + 1] = table.concat({ "player", field(p.name or ("Player " .. tostring(p.index + 1))),
                field(Board.score(p, match.mode)), field(p.kills), field(p.deaths),
                field(match.mode.teams and Board.team(p.team) or "-"), p.index == localPlayer and "1" or "0",
                field(p.userId or "-"), field(p.display or "-"), field(p.reports or 0), seat or nil }, "\t")
            -- Supplemental lines leave the player row readable by older
            -- lobbies. A real user named "Player 2" gets no guest label.
            if p.guestNumber then lines[#lines + 1] = "guest\t" .. field(p.guestNumber) end
            if (p.assists or 0) > 0 then lines[#lines + 1] = "assists\t" .. field(p.assists) end
            local medals = Board.medals(p)
            if #medals > 0 then
                local parts = { "medals" }
                for _, m in ipairs(medals) do parts[#parts + 1] = field(m.name) .. "=" .. tostring(m.count) end
                lines[#lines + 1] = table.concat(parts, "\t")
            end
            if match.samples and #match.samples > 1 then
                lines[#lines + 1] = "series\t" .. table.concat(Board.series(match, p.index, "score", Board.POINTS), ",")
                lines[#lines + 1] = "killsat\t" .. table.concat(Board.series(match, p.index, "kills", Board.POINTS), ",")
            end
        end
    end
    if match.samples and #match.samples > 1 then
        local first = match.startedAt or match.samples[1].t
        lines[#lines + 1] = "clock\t" .. tostring(math.floor(match.samples[#match.samples].t - first + 0.5))
    end
    return table.concat(lines, "\n") .. "\n"
end

return Board
