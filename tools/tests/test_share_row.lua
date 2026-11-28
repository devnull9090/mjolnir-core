-- Run from the repository root with Lua 5.4:
--   lua5.4 tools/tests/test_share_row.lua
-- MJOLNIRLobby share.lua without Unreal: the lobby's share row (a public
-- game's SHARE LINK, a private game's hidden JOIN CODE with its eye) and
-- FIND GAMES' JOIN WITH CODE, against fake widgets and a fake games.lua.

local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function ok(value, label)
    checks = checks + 1
    assert(value, label or "expected a true value")
end

FText = function(s) return tostring(s or "") end

local Share = dofile("mods/MJOLNIRLobby/Scripts/share.lua")

-- The row's words, state by state.
local w = Share.words({ kind = "private", state = "none" }, false, nil, false)
eq(w.caption, "JOIN CODE", "a private game's caption")
eq(w.action, "GET CODE", "no code yet")
eq(w.dots, false, "nothing to hide yet")
eq(w.eye, false, "no eye without a code")
w = Share.words({ kind = "private", state = "pending" }, false, nil, true)
eq(w.action, "GETTING CODE", "being made")
w = Share.words({ kind = "private", state = "ready", code = "K7QF2M9X" }, false, nil, false)
eq(w.code, nil, "hidden until the eye")
eq(w.dots, true, "dots in its place")
eq(w.eye, true, "the eye")
eq(w.action, "COPY", "copy")
w = Share.words({ kind = "private", state = "ready", code = "K7QF2M9X" }, true, "copied", false)
eq(w.code, "K7QF2M9X", "shown")
eq(w.dots, false, "no dots while shown")
eq(w.action, "COPIED", "just copied")
w = Share.words({ kind = "private", state = "failed", why = "x" }, false, nil, false)
eq(w.action, "TRY AGAIN", "failed")
w = Share.words({ kind = "public", state = "ready", code = "PUBC2345" }, true, nil, false)
eq(w.caption, "SHARE LINK", "a public game's caption")
eq(w.code, nil, "a public game shows no code")
eq(w.dots, false, "and hides nothing")
eq(w.eye, false, "and has no eye")
eq(Share.words({ kind = "public", state = "pending" }, false, nil, false).action, "GETTING LINK", "public, pending")
eq(Share.words({ kind = "public", state = "ready" }, false, "failed", false).action, "FAILED", "clipboard busy")

-- Fake widgets.
local writes = 0
local function fakeWidget()
    local widget = { vis = 1, text = "", password = true, focused = false }
    function widget:IsValid() return true end
    function widget:SetVisibility(v) self.vis = v end
    function widget:SetText(s) self.text = tostring(s) end
    function widget:GetText() return { ToString = function() return self.text end } end
    function widget:SetIsPassword(v) self.password = v end
    function widget:HasKeyboardFocus() return self.focused end
    function widget:SetKeyboardFocus() self.focused = true end
    return widget
end
local function screen(names)
    local s = fakeWidget()
    for _, name in ipairs(names) do s[name] = fakeWidget() end
    return s
end
local LOBBY = { "ShareRow", "Share", "ShareCaption", "ShareValue", "ShareMask", "ShareAction", "ShareShow",
    "ShareEyeOpen", "ShareEyeShut", "Status" }
local FIND = { "CodeBar", "CodeBox", "CodeShow", "CodeEyeOpen", "CodeEyeShut", "CodeJoin", "Status" }
local lobby, find = screen(LOBBY), screen(FIND)
local shown = function(widget) return widget.vis == 0 end

-- A fake games.lua.
local state = { kind = "private", state = "none" }
local clipboard, clipboardWorks, invited, inviteWhy, lookups, answer = nil, true, 0, nil, {}, nil
local games = {
    share = function() return state end,
    invite = function(on)
        if not on then return true end
        if inviteWhy then return false, inviteWhy end
        invited = invited + 1
        state = { kind = "private", state = "pending" }
        return true
    end,
    copy = function(text)
        if not clipboardWorks then return false end
        clipboard = text
        return true
    end,
    parseCode = function(text)
        local s = tostring(text):upper():gsub("[%s%-]", "")
        s = s:match("([^/]*)$")
        return #s == 8 and s:match("^[A-HJKMNP-Z2-9]+$") and s or nil
    end,
    showCode = function(code) return code:sub(1, 4) .. "-" .. code:sub(5) end,
    find = function(key, done)
        lookups[#lookups + 1] = key
        answer = done
    end,
}
local time, logs, lobbyNotes, findNotes, shownGames, joined, sounds = 0, {}, {}, {}, {}, {}, {}
local theLobby, theFind = lobby, find
local found = {}
local share = Share.new({
    games = games,
    valid = function(x) return x ~= nil end,
    alive = function(x) return x ~= nil end,
    has = function(s, name) return s ~= nil and s[name] ~= nil end,
    setText = function(widget, text)
        writes = writes + 1
        widget:SetText(text)
    end,
    setShown = function(widget, on)
        writes = writes + 1
        widget:SetVisibility(on and 0 or 1)
    end,
    getLobby = function() return theLobby end,
    getFind = function() return theFind end,
    clock = function() return time end,
    log = function(line) logs[#logs + 1] = line end,
    lobbyNote = function(text) lobbyNotes[#lobbyNotes + 1] = text end,
    findNote = function(text) findNotes[#findNotes + 1] = text end,
    found = found,
    show = function(g) shownGames[#shownGames + 1] = g end,
    join = function(g) joined[#joined + 1] = g end,
    sound = function(cue) sounds[#sounds + 1] = cue end,
})
--- No widget, note or log line may hold `secret`.
local function onScreenNowhere(secret, label)
    for _, name in ipairs(LOBBY) do
        ok(not lobby[name].text:find(secret, 1, true), label .. ": in " .. name .. ": " .. lobby[name].text)
    end
    for _, line in ipairs(lobbyNotes) do ok(not line:find(secret, 1, true), label .. ": in a note") end
    for _, line in ipairs(logs) do ok(not line:find(secret, 1, true), label .. ": in the log") end
end

-- A dependency main.lua failed to hand over turns the module off, and says so.
do
    local said
    local off = Share.new({ games = games, log = function(line) said = line end })
    eq(off, nil, "no module without what it needs")
    ok(said and said:find("gave it no `valid`", 1, true), "and the log names the first one missing: " .. tostring(said))
end

-- A UI container from before the row: nothing is drawn, nothing fails.
theLobby = screen({ "Status" })
share.drawLobby()
share.copy()
share.toggleShow()
eq(writes, 0, "an older lobby is left alone")
theLobby = lobby
state = { kind = "private", state = "none" }
invited = 0

-- A private host who has not asked.
share.lobbyOpened()
share.drawLobby()
eq(shown(lobby.ShareRow), true, "the host sees the row")
eq(lobby.ShareCaption.text, "JOIN CODE", "caption")
eq(lobby.ShareAction.text, "GET CODE", "action")
eq(shown(lobby.ShareMask), false, "no dots without a code")
eq(shown(lobby.ShareShow), false, "no eye without a code")
eq(invited, 0, "drawing asks the hub for nothing")

-- Drawing again writes nothing: the lobby redraws every second.
local before = writes
share.drawLobby()
share.drawLobby()
eq(writes, before, "an unchanged row costs no widget writes")

-- The row is pressed: the code is made, and copied when it arrives.
share.copy()
eq(invited, 1, "the press asks for a code")
eq(lobby.ShareAction.text, "GETTING CODE", "while it is made")
eq(clipboard, nil, "nothing copied yet")
state = { kind = "private", state = "ready", code = "K7QF2M9X", link = "https://mjolnircore.com/join/K7QF2M9X" }
time = 1.2
share.drawLobby()
eq(clipboard, "https://mjolnircore.com/join/K7QF2M9X", "the link is copied once it exists")
eq(lobby.ShareAction.text, "COPIED", "and the row says so")
eq(shown(lobby.ShareMask), true, "the code is dots")
eq(shown(lobby.ShareValue), false, "its text is hidden")
eq(lobby.ShareValue.text, "", "and holds nothing")
eq(shown(lobby.ShareShow), true, "the eye is there")
eq(shown(lobby.ShareEyeOpen), true, "open: press to show")
eq(shown(lobby.ShareEyeShut), false, "not struck through")
onScreenNowhere("K7QF", "a hidden code")
time = 5
share.drawLobby()
eq(lobby.ShareAction.text, "COPY", "COPIED fades")

-- The eye shows it, and hides it again.
share.toggleShow()
eq(lobby.ShareValue.text, "K7QF-2M9X", "shown as people read it")
eq(shown(lobby.ShareValue), true, "on screen")
eq(shown(lobby.ShareCaption), false, "in the caption's place: both do not fit")
eq(shown(lobby.ShareMask), false, "no dots")
eq(shown(lobby.ShareEyeShut), true, "struck through: press to hide")
eq(shown(lobby.ShareEyeOpen), false, "not the open eye")
share.toggleShow()
eq(lobby.ShareValue.text, "", "hidden again, and gone from the widget")
eq(shown(lobby.ShareCaption), true, "the caption is back")
eq(shown(lobby.ShareMask), true, "dots again")

-- A new code is never shown because the old one was.
share.toggleShow()
state = { kind = "private", state = "ready", code = "ABCD2345", link = "https://mjolnircore.com/join/ABCD2345" }
share.drawLobby()
eq(lobby.ShareValue.text, "", "the new code starts hidden")
eq(shown(lobby.ShareMask), true, "as dots")
-- Nor when the lobby is opened again.
share.toggleShow()
eq(lobby.ShareValue.text, "ABCD-2345", "shown")
share.lobbyOpened()
share.drawLobby()
eq(lobby.ShareValue.text, "", "a reopened lobby hides it")

-- The eye pressed before there is a code: made, then shown, not copied.
state = { kind = "private", state = "none" }
clipboard = nil
share.lobbyOpened()
share.drawLobby()
share.toggleShow()
eq(invited, 2, "the eye asks for a code too")
state = { kind = "private", state = "ready", code = "EYES2345", link = "https://mjolnircore.com/join/EYES2345" }
share.drawLobby()
eq(lobby.ShareValue.text, "EYES-2345", "shown when it arrives")
eq(clipboard, nil, "and not copied")

-- Refused (the mod check): the footer says why, nothing is asked.
state = { kind = "private", state = "none" }
share.lobbyOpened()
inviteWhy = "Update your mods to play online."
share.copy()
eq(lobbyNotes[#lobbyNotes], "Update your mods to play online.", "the reason")
eq(invited, 2, "no code asked for")
inviteWhy = nil

-- A code that could not be made while a copy waited: the reason, once.
share.copy()
state = { kind = "private", state = "failed", why = "Sign in to the MJOLNIR launcher to make a join code." }
share.drawLobby()
eq(lobbyNotes[#lobbyNotes], "Sign in to the MJOLNIR launcher to make a join code.", "why it failed")
eq(lobby.ShareAction.text, "TRY AGAIN", "and how to go on")
local notes = #lobbyNotes
share.drawLobby()
eq(#lobbyNotes, notes, "said once")

-- A copy that waited too long is dropped: it must not fire minutes later.
state = { kind = "private", state = "none" }
share.lobbyOpened()
time = 100
share.copy()
time = 100 + Share.COPY_WAIT_SECONDS + 1
clipboard = nil
state = { kind = "private", state = "ready", code = "SKQW2345", link = "https://mjolnircore.com/join/SKQW2345" }
share.drawLobby()
eq(clipboard, nil, "a late code is not copied behind the host's back")

-- A public game: a link, nothing hidden, no eye.
state = { kind = "public", state = "ready", code = "PUBC2345", link = "https://mjolnircore.com/join/PUBC2345" }
share.lobbyOpened()
share.drawLobby()
eq(lobby.ShareCaption.text, "SHARE LINK", "caption")
eq(lobby.ShareAction.text, "COPY", "action")
eq(shown(lobby.ShareShow), false, "no eye")
eq(shown(lobby.ShareMask), false, "no dots")
eq(shown(lobby.ShareValue), false, "no code on a public row")
share.copy()
eq(clipboard, "https://mjolnircore.com/join/PUBC2345", "copied")
eq(lobby.ShareAction.text, "COPIED", "said")
ok(lobbyNotes[#lobbyNotes]:find("PASTE IT INTO DISCORD", 1, true), "what to do with it")
eq(sounds[#sounds], "Confirm", "the menu's confirm sound")
share.toggleShow()
eq(shown(lobby.ShareValue), false, "the eye does nothing for a public game")
-- The clipboard held by another program.
clipboardWorks = false
share.copy()
eq(lobby.ShareAction.text, "FAILED", "a copy that failed says so")
clipboardWorks = true
-- Still being listed: copied when the link arrives.
state = { kind = "public", state = "pending" }
share.lobbyOpened()
clipboard = nil
share.copy()
eq(lobby.ShareAction.text, "GETTING LINK", "waiting for the hub")
state = { kind = "public", state = "ready", code = "PUBC2346", link = "https://mjolnircore.com/join/PUBC2346" }
share.drawLobby()
eq(clipboard, "https://mjolnircore.com/join/PUBC2346", "copied when listed")

-- A guest of a private game has no row.
state = {}
share.drawLobby()
eq(shown(lobby.ShareRow), false, "nothing to share, no row")
eq(share.copyLabel(), nil, "and nothing for the host menu")
eq(share.copyNow(), false, "nothing to copy")

-- The HOST MENU in a match.
state = { kind = "public", state = "ready", code = "PUBC2345", link = "https://mjolnircore.com/join/PUBC2345" }
eq(share.copyLabel(), "COPY SHARE LINK", "a public match")
clipboard = nil
eq(share.copyNow(), true, "copied from the menu")
eq(clipboard, "https://mjolnircore.com/join/PUBC2345", "the link")
state = { kind = "private", state = "ready", code = "K7QF2M9X", link = "https://mjolnircore.com/join/K7QF2M9X" }
eq(share.copyLabel(), "COPY JOIN LINK", "a private match with a code")
state = { kind = "private", state = "none" }
eq(share.copyLabel(), nil, "a private match without one offers nothing")

-------------------------------------------------------------------------------
-- FIND GAMES: JOIN WITH CODE
-------------------------------------------------------------------------------

-- A UI container from before the bar.
theFind = screen({ "Status" })
share.findOpened()
share.joinTyped()
share.toggleTyped()
share.committed()
eq(#lookups, 0, "an older FIND GAMES is left alone")
theFind = find

share.findOpened()
eq(shown(find.CodeBar), true, "the bar is shown")
eq(find.CodeBox.password, true, "what is typed is hidden")
eq(shown(find.CodeEyeOpen), true, "open eye: press to show")
share.toggleTyped()
eq(find.CodeBox.password, false, "shown")
eq(shown(find.CodeEyeShut), true, "struck through")
share.toggleTyped()
eq(find.CodeBox.password, true, "hidden again")
share.toggleTyped()
share.findOpened()
eq(find.CodeBox.password, true, "a reopened screen hides it")

-- Nothing typed, then something that is not a code.
share.joinTyped()
ok(findNotes[#findNotes]:find("Type a join code", 1, true), "asked to type one")
find.CodeBox.text = "hello there"
share.joinTyped()
ok(findNotes[#findNotes]:find("not a join code", 1, true), "told it is not one")
eq(#lookups, 0, "and the hub is not asked")
eq(find.CodeBox.text, "hello there", "what they typed is left to correct")

-- A code: looked up, shown in the details, joined.
find.CodeBox.text = "k7qf-2m9x"
share.joinTyped()
eq(lookups[1], "k7qf-2m9x", "the hub is asked")
eq(find.CodeBox.text, "", "and the box is cleared at once")
ok(findNotes[#findNotes]:find("Looking for that game", 1, true), "while it looks")
find.CodeBox.text = "ABCD-2345"
share.joinTyped()
eq(#lookups, 1, "one lookup at a time")
local private = { id = "row-9", host = "friend", unlisted = true, map_code = "BGL" }
answer(private)
eq(found.byCode, private, "the details panel's game")
eq(shownGames[1], private, "shown")
eq(joined[1], private, "and joined through the screen's own join")
for _, line in ipairs(logs) do ok(not line:upper():find("K7QF", 1, true), "the code is not logged") end

-- No such game.
find.CodeBox.text = "ZZZZ-ZZZZ"
share.joinTyped()
answer(nil, "No game has that code. It may have ended.")
eq(findNotes[#findNotes], "No game has that code. It may have ended.", "why")
eq(#joined, 1, "nothing joined")

-- A link from the launcher: its own words when the game is gone.
share.joinKey("0b6f3c1e-9a2d-4c7e-8f10-2a3b4c5d6e7f", "That game has ended or is no longer listed.")
eq(#lookups, 2, "not a code in this fake: no lookup")
share.joinKey("PRVT2345", "That game has ended or is no longer listed.")
answer(nil, "No game has that code.")
eq(findNotes[#findNotes], "That game has ended or is no longer listed.", "a link's wording")

-- Enter joins; losing focus does not.
find.CodeBox.text = "PRVT2345"
find.CodeBox.focused = false
share.committed()
eq(#lookups, 3, "a commit from losing focus joins nothing")
find.CodeBox.focused = true
share.committed()
eq(#lookups, 4, "Enter joins")
-- The screen closed before the hub answered: nothing is joined into thin air.
theFind = nil
answer({ id = "row-late", host = "late" })
eq(#joined, 1, "an answer for a closed screen is dropped")

print("share row: " .. checks .. " checks passed")
