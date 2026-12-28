-- MJOLNIRHud's reason for a player's leaving (Scripts/leave.lua).
-- lua5.4 tools/tests/test_leave_reason.lua

local function eq(got, want, what)
    if got ~= want then error(what .. ": got " .. tostring(got) .. ", want " .. tostring(want), 2) end
end

local Leave = dofile("mods/MJOLNIRHud/Scripts/leave.lua")

local function line(name) return { lead = name } end

--- The held lines due at `t`, as "index:why" joined by spaces ("-" for none).
local function due(s, t)
    local out = {}
    for _, d in ipairs(Leave.due(s, t)) do out[#out + 1] = d.index .. ":" .. (d.why or "-") end
    return table.concat(out, " ")
end

-- The host ---------------------------------------------------------------------

do -- a notice before the game's quit: shown at once
    local s = Leave.new()
    Leave.hello(s, 1, "P1")
    Leave.notice(s, 1, "left", 100)
    Leave.quit(s, 1, 102, true, line("Arctic"), "P1")
    eq(due(s, 102), "1:left", "a notice that came first")
    eq(#s.held, 0, "nothing still held")
end

do -- the quit first, the notice a moment later
    local s = Leave.new()
    Leave.hello(s, 2, "P2")
    Leave.quit(s, 2, 50, true, line("Kat"), "P2")
    eq(due(s, 50), "", "held for the notice")
    Leave.notice(s, 2, "left", 51)
    eq(due(s, 51), "2:left", "the notice names the held quit")
end

do -- no notice from a client that sends them: lost connection
    local s = Leave.new()
    Leave.hello(s, 3, "P3")
    Leave.quit(s, 3, 10, true, line("Jun"), "P3")
    eq(due(s, 12.9), "", "still waiting")
    eq(due(s, 13), "3:lost", "the wait over")
end

do -- a client too old to send notices: the plain line
    local s = Leave.new()
    Leave.quit(s, 4, 10, true, line("Emile"), "P4")
    eq(due(s, 13), "4:-", "no reason for an old client")
end

do -- a stale notice does not name a later quit
    local s = Leave.new()
    Leave.hello(s, 5, "P5")
    Leave.notice(s, 5, "left", 0)
    Leave.quit(s, 5, 40, true, line("Noble"), "P5")
    eq(due(s, 40), "", "a notice 40 s old is not this quit's")
    eq(due(s, 43), "5:lost", "so it reads as lost")
end

do -- a kicked player's notice names the kick
    local s = Leave.new()
    Leave.hello(s, 6, "P6")
    local kick = Leave.kickWhy("MJOLNIR|kick|You were kicked by the host.|")
    Leave.notice(s, 6, Leave.parseNotice(Leave.noticeText(kick)), 20.5)
    Leave.quit(s, 6, 22, true, line("Carter"), "P6")
    eq(due(s, 22), "6:kicked", "kicked")
end

do -- a seat's record goes with its line: the next player there starts clean
    local s = Leave.new()
    Leave.hello(s, 7, "P7")
    Leave.notice(s, 7, "left", 1)
    Leave.quit(s, 7, 2, true, line("A"), "P7")
    eq(due(s, 2), "7:left", "the first player")
    Leave.quit(s, 7, 5, true, line("B"), "P7")
    eq(due(s, 8), "7:-", "the next one, who never said hello")
end

do -- lines come out in order, each when ready
    local s = Leave.new()
    Leave.hello(s, 1, "P1")
    Leave.hello(s, 2, "P2")
    Leave.quit(s, 1, 0, true, line("one"), "P1")
    Leave.quit(s, 2, 1, true, line("two"), "P2")
    Leave.notice(s, 2, "left", 1)
    eq(due(s, 1), "2:left", "the second is ready first")
    eq(due(s, 3), "1:lost", "then the first")
end

do -- a hello left on the seat by a join that never reached the game is not the next player's
    local s = Leave.new()
    Leave.hello(s, 1, "Arctic")
    Leave.quit(s, 1, 0, true, line("Old"), "OldHud")
    eq(due(s, 3), "1:-", "the next player in the seat never said hello")
end

-- The kick's text ---------------------------------------------------------------

eq(Leave.kickWhy("MJOLNIR|kick|You were banned by the host.|"), "banned", "a ban")
eq(Leave.kickWhy("MJOLNIR|kick|You are banned from this host's games.|"), "banned", "a banned player")
eq(Leave.kickWhy("MJOLNIR|kick|You were kicked by the host.|"), "kicked", "a kick")
eq(Leave.kickWhy("MJOLNIR|kick|You don't have Zanzibar, so the host started the game without you.|map"), "removed",
    "a missing map")
eq(Leave.kickWhy("MJOLNIR|chat|a|-|1|x|hi"), nil, "not a kick")
eq(Leave.kickWhy(nil), nil, "nothing")
eq(Leave.kickWhy("MJOLNIR|kick|opaque||banned|"), "banned", "the reason is separate from the text")
eq(Leave.kickWhy("MJOLNIR|kick|opaque|map|kicked|extra"), "kicked", "a new kick")
eq(Leave.kickWhy("MJOLNIR|kick|You were kicked.|map|removed|Banned"), "removed", "the explicit reason wins")
eq(Leave.kickWhy("MJOLNIR|kick|You were banned.|map|bad|kicked"), "banned", "unknown reasons fall back")

-- The leaving notice --------------------------------------------------------------

eq(Leave.noticeText(nil), "MJOLNIR|leaving", "a plain leave")
eq(Leave.noticeText(false), "MJOLNIR|leaving", "no kick")
eq(Leave.noticeText("banned"), "MJOLNIR|leaving|banned", "a ban")
eq(Leave.noticeText("lost"), "MJOLNIR|leaving", "not a kick")
eq(Leave.parseNotice("MJOLNIR|leaving"), "left", "plain")
eq(Leave.parseNotice("MJOLNIR|leaving|removed"), "removed", "removed")
eq(Leave.parseNotice("MJOLNIR|leaving|lost"), "left", "a client cannot claim a lost connection")
eq(Leave.parseNotice("MJOLNIR|leaves"), nil, "the hello")
eq(Leave.parseNotice("MJOLNIR|leavingX"), nil, "not a notice")
eq(Leave.parseNotice(nil), nil, "nothing")

-- The host's word ---------------------------------------------------------------

eq(Leave.encode(3, "lost"), "MJOLNIR|left|3|lost", "encoded")
do
    local index, why = Leave.decode("MJOLNIR|left|12|banned")
    eq(index, 12, "decoded seat")
    eq(why, "banned", "decoded reason")
end
eq(Leave.decode("MJOLNIR|left|3|exploded"), nil, "an unknown reason")
eq(Leave.decode("MJOLNIR|left|-1|lost"), nil, "no seat")
eq(Leave.decode("MJOLNIR|left|3|lost|more"), nil, "extra fields")
eq(Leave.decode("MJOLNIR|feed|kill,1,2,0,0,"), nil, "another message")

-- A client -----------------------------------------------------------------------

do -- the host's word before this client's own quit
    local s = Leave.new()
    Leave.heard(s, 1, "lost", 100)
    Leave.quit(s, 1, 101, false, line("Arctic"), "P1")
    eq(due(s, 101), "1:lost", "heard first")
end

do -- the host's word after the quit
    local s = Leave.new()
    Leave.quit(s, 2, 100, false, line("Kat"), "P2")
    eq(due(s, 103), "", "waiting for the host")
    Leave.heard(s, 2, "left", 103.5)
    eq(due(s, 103.5), "2:left", "heard after")
end

do -- an older host says nothing: the plain line after the wait
    local s = Leave.new()
    Leave.quit(s, 3, 100, false, line("Jun"), "P3")
    eq(due(s, 105.9), "", "still waiting")
    eq(due(s, 106), "3:-", "plain")
end

do -- a word long before this quit is someone else's
    local s = Leave.new()
    Leave.heard(s, 4, "kicked", 0)
    Leave.quit(s, 4, 60, false, line("Emile"), "P4")
    eq(due(s, 60), "", "a stale word")
    eq(due(s, 66), "4:-", "plain")
end

do -- a hello counts once
    local s = Leave.new()
    eq(Leave.hello(s, 1, "P1"), true, "the first hello")
    eq(Leave.hello(s, 1, "P1"), false, "the next")
    eq(Leave.hello(s, 1, "Q"), true, "another player in the seat")
    eq(Leave.hello(s, -1, "P"), false, "no seat")
    eq(Leave.hello(s, 2, nil), false, "no name")
end

-- Words and glyphs ----------------------------------------------------------------

eq(Leave.words("left"), "left the game", "left")
eq(Leave.words("lost"), "lost connection", "lost")
eq(Leave.words(nil), "left the game", "no reason")
eq(Leave.KICKS.removed, true, "a removal is the host's doing")
eq(Leave.KICKS.lost, nil, "a lost connection is not")

print("test_leave_reason: ok")
