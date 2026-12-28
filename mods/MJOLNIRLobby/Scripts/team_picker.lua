-- MJOLNIR Lobby: who is on which team in a team game's lobby (#516).
--
-- The host keeps the list. Everyone in the fireteam is on red or blue from
-- the moment they appear in the lobby: a newcomer joins the smaller team, a
-- player can switch, and the host can move anyone. The list goes to the
-- fireteam with the host's lobby message (and again with "starting"), and
-- each machine hands its own team to native\mjolnir_lobby.dll
-- (mjolnir_team_want), which sends it to the host as the player's desired
-- team as the match's session forms. The host's players list keeps it
-- (teams_core.h), so the match starts on the teams the lobby showed.
--
-- A player placed by the lobby, not by a choice, may be moved again to keep
-- the teams even when someone leaves; a choice (theirs or the host's) stays,
-- and a choice never moves anyone else: two players can share a team.
-- Names are the players' own (PlayerState) names: what the lobby's
-- messages name their sender by.

local Teams = {}

Teams.RED, Teams.BLUE = 0, 1
Teams.GROUPS = { [0] = "Red", [1] = "Blue" }

--- A name made safe for a message field: only ASCII letters, digits and
--- %XX. Locale-dependent %w can leave part of a UTF-8 character unescaped.
function Teams.escape(name)
    return (tostring(name):gsub("[^A-Za-z0-9]", function(c) return string.format("%%%02X", c:byte()) end))
end

function Teams.unescape(text)
    return (tostring(text):gsub("%%(%x%x)", function(h) return string.char(tonumber(h, 16)) end))
end

--- The list as one message field: "<team><name>,<team><name>...", in the
--- order the players came in.
function Teams.encode(players)
    local parts = {}
    for _, p in ipairs(players) do parts[#parts + 1] = tostring(p.team) .. Teams.escape(p.name) end
    return table.concat(parts, ",")
end

--- The host's field back as a list ({ name, team } each); entries that are
--- not a team and a name are skipped.
function Teams.decode(text)
    local out = {}
    for item in tostring(text or ""):gmatch("[^,]+") do
        local team, name = tonumber(item:sub(1, 1)), Teams.unescape(item:sub(2))
        if (team == Teams.RED or team == Teams.BLUE) and name ~= "" then
            out[#out + 1] = { name = name, team = team }
        end
    end
    return out
end

function Teams.new(deps)
    deps = deps or {}
    local log = deps.log or function() end
    local self = {}
    local players = {}      -- in the order they came in: { name, team, chosen }
    local followed = false  -- a fireteam client has the host's list
    local applied = { team = nil, state = nil }

    local function find(name)
        for i, p in ipairs(players) do
            if p.name == name then return p, i end
        end
        return nil
    end

    local function counts()
        local n = { [0] = 0, [1] = 0 }
        for _, p in ipairs(players) do n[p.team] = n[p.team] + 1 end
        return n
    end

    --- The host: the list follows the fireteam's names. Newcomers join the
    --- smaller team (red on a tie). When players have left, placed players
    --- move, the latest first, until the teams are within one of each other
    --- or only chosen players are left on the bigger one. true when
    --- anything changed.
    function self.sync(names)
        local here, changed, left = {}, false, false
        for _, name in ipairs(names) do here[name] = true end
        for i = #players, 1, -1 do
            if not here[players[i].name] then
                table.remove(players, i)
                changed, left = true, true
            end
        end
        for _, name in ipairs(names) do
            if not find(name) then
                local n = counts()
                players[#players + 1] = { name = name, team = n[1] < n[0] and Teams.BLUE or Teams.RED, chosen = false }
                changed = true
            end
        end
        while left do
            local n = counts()
            local big = n[0] - n[1] >= 2 and 0 or (n[1] - n[0] >= 2 and 1 or nil)
            if not big then break end
            local moved = false
            for i = #players, 1, -1 do
                local p = players[i]
                if p.team == big and not p.chosen then
                    p.team = 1 - big
                    moved, changed = true, true
                    break
                end
            end
            if not moved then break end
        end
        return changed
    end

    --- The host: `name` chose `team` (or the host moved them). true when it
    --- changed anything.
    function self.choose(name, team)
        local p = find(name)
        if not p or (team ~= Teams.RED and team ~= Teams.BLUE) then return false end
        local changed = p.team ~= team or not p.chosen
        p.team, p.chosen = team, true
        return changed
    end

    --- A fireteam client: the host's list, as its lobby message carries it.
    function self.follow(text)
        local before = Teams.encode(players)
        players = Teams.decode(text)
        followed = true
        return Teams.encode(players) ~= before
    end

    --- Whether this machine has a list to show: the host always, a client
    --- once its host sent one (a host from before #516 sends none).
    function self.active(host)
        return host or followed
    end

    function self.teamOf(name)
        local p = find(name)
        return p and p.team or nil
    end

    --- "Red" or "Blue", the lobby's roster groups; nil when not listed.
    function self.group(name)
        local team = self.teamOf(name)
        return team and Teams.GROUPS[team] or nil
    end

    function self.encoded()
        return Teams.encode(players)
    end

    function self.list()
        return players
    end

    --- Hand this machine's team to the native half: its own team while it
    --- has a list (`listed`), none otherwise; the native half sends it only
    --- into a team game. Asked again when the team changes, while the native
    --- half is not yet on, and always with `force`: each match's start, as
    --- the native half drops the team once a match runs (a join in progress
    --- asks for none). Returns the native state.
    function self.apply(mine, listed, force)
        local team = listed and mine and self.teamOf(mine) or -1
        if not force and team == applied.team and applied.state == "on" then return applied.state end
        local state = deps.want and deps.want(team) or "no native half"
        if team ~= applied.team or state ~= applied.state then
            log(string.format("teams: this machine's lobby team is %s (%s)",
                team == Teams.RED and "red" or (team == Teams.BLUE and "blue" or "none"), tostring(state)))
        end
        applied.team, applied.state = team, state
        return state
    end

    --- Leaving the fireteam: no list, and no team asked for.
    function self.forget()
        players, followed = {}, false
        self.apply(nil, false)
    end

    return self
end

return Teams
