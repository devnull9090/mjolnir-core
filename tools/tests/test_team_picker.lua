-- Run from the repository root with Lua 5.4:
--   lua5.4 tools/tests/test_team_picker.lua
-- MJOLNIRLobby's team_picker.lua (#516): the host's list of who is on which team,
-- the field it travels in, and the team each machine hands the native half.

local checks = 0
local function check(ok, msg)
    checks = checks + 1
    assert(ok, "FAIL (" .. checks .. "): " .. tostring(msg))
end

local Teams = dofile("mods/MJOLNIRLobby/Scripts/team_picker.lua")

local function names(list)
    local out = {}
    for _, p in ipairs(list) do out[#out + 1] = p.name .. "=" .. p.team end
    return table.concat(out, " ")
end

-- The field: names are escaped so a comma, a pipe or a slash cannot split it.
local field = Teams.encode({ { name = "devnull9090", team = 0 }, { name = "A, B|C/D é", team = 1 } })
check(not field:find("|", 1, true) and select(2, field:gsub(",", "")) == 1, "one comma, no pipes: " .. field)
check(Teams.escape("Álex Martín") == "%C3%81lex%20Mart%C3%ADn", "UTF-8 is escaped byte for byte")
local back = Teams.decode(field)
check(#back == 2 and back[1].name == "devnull9090" and back[1].team == 0, "first entry back")
check(back[2].name == "A, B|C/D é" and back[2].team == 1, "an awkward name back")
check(#Teams.decode("") == 0 and #Teams.decode(nil) == 0, "nothing in, nothing out")
check(#Teams.decode("2x,9y,,0,1ok") == 1, "only red/blue with a name")

-- The host: newcomers join the smaller team, red on a tie.
local wanted = {}
local host = Teams.new({ want = function(team) wanted[#wanted + 1] = team; return "on" end })
check(host.sync({ "host" }) == true, "the host appears")
check(host.sync({ "host", "b", "c", "d" }) == true, "three join")
check(names(host.list()) == "host=0 b=1 c=0 d=1", "red, blue, red, blue: " .. names(host.list()))
check(host.sync({ "host", "b", "c", "d" }) == false, "the same fireteam changes nothing")
check(host.group("b") == "Blue" and host.group("host") == "Red" and host.group("nobody") == nil, "groups")

-- Choices stay; the host can move anyone.
check(host.choose("b", 0) == true and host.teamOf("b") == 0, "b chose red")
check(host.choose("b", 0) == false, "choosing it again changes nothing")
check(host.choose("nobody", 1) == false and host.choose("c", 5) == false, "unknown players and teams refused")
-- A choice moves nobody else: red is host, b (chosen), c; blue is d.
host.sync({ "host", "b", "c", "d" })
check(names(host.list()) == "host=0 b=0 c=0 d=1", "3-1 after a choice stays: " .. names(host.list()))
-- Two players can share a team (the two-PC case: the joiner joins the host).
local pair = Teams.new({})
pair.sync({ "host", "joiner" })
pair.choose("joiner", 0)
pair.sync({ "host", "joiner" })
check(pair.teamOf("host") == 0 and pair.teamOf("joiner") == 0, "the joiner joins the host's team")

-- Someone leaving: placed players move, the latest first, to even it out.
-- red: host, b (chosen), c; blue: d. d leaves: 3-0, so c (placed) moves.
host.sync({ "host", "b", "c" })
check(names(host.list()) == "host=0 b=0 c=1", "c moved when d left: " .. names(host.list()))
host.sync({ "host", "b", "c", "d" })
check(host.teamOf("d") == 1, "d back: the smaller team, blue (2-1)")
-- Chosen ones stay.
host.choose("c", 1)
host.choose("d", 1)
-- red: host, b (chosen); blue: c, d (chosen). b leaves: 1-2 is within one.
host.sync({ "host", "c", "d" })
check(names(host.list()) == "host=0 c=1 d=1", "1-2 stays: " .. names(host.list()))
host.sync({ "host", "c", "d", "e", "f" })
check(names(host.list()) == "host=0 c=1 d=1 e=0 f=0", "newcomers fill red: " .. names(host.list()))
host.choose("e", 1)
host.choose("f", 1)
host.sync({ "host", "c", "d", "e", "f" })
check(host.teamOf("host") == 0 and host.teamOf("f") == 1, "four chose blue: nobody chosen is moved")
host.sync({ "host", "c", "d", "e", "f", "g" })
check(host.teamOf("g") == 0, "a newcomer joins the smaller team")

-- A client follows the host's list.
local client = Teams.new({ want = function(team) wanted[#wanted + 1] = team; return "on" end })
check(client.active(false) == false, "a client has no list before its host sends one")
check(client.follow(host.encoded()) == true and client.active(false) == true, "then it has")
check(client.teamOf("e") == 1 and client.follow(host.encoded()) == false, "same list, no change")

-- The native half: this machine's team while it has a list, none otherwise,
-- and an unchanged team is not sent again.
wanted = {}
check(client.apply("e", true) == "on" and wanted[1] == 1, "e is blue")
client.apply("e", true)
check(#wanted == 1, "not sent again")
client.apply("e", false)
check(wanted[2] == -1, "no list: no team (the native half also sends none outside a team game)")
client.apply("nobody", true)
check(#wanted == 2, "not in the list: still none, not sent again")
-- While the native half is not on, it is asked again.
local state = "code search not finished"
local tries = 0
local early = Teams.new({ want = function() tries = tries + 1; return state end })
early.follow("0me")
early.apply("me", true)
early.apply("me", true)
check(tries == 2, "asked again while not on")
state = "on"
early.apply("me", true)
early.apply("me", true)
check(tries == 3, "then once")
-- Each start hands the team over again (`force`): the native half drops it
-- once a match runs, so an unchanged team would otherwise never be resent.
early.apply("me", true, true)
check(tries == 4, "a start resends an unchanged team")

-- Leaving the fireteam forgets the list and asks for no team.
client.apply("e", true)
wanted = {}
client.forget()
check(client.active(false) == false and client.teamOf("e") == nil and wanted[1] == -1, "forget")

print(string.format("Teams: %d checks passed", checks))
