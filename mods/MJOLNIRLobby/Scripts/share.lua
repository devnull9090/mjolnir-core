-- MJOLNIR Lobby: the lobby's share row and FIND GAMES' JOIN WITH CODE
-- (docs/multiplayer_servers.md, "Share links and join codes").
--
-- The lobby (WBP_MJOLNIRLobby in a UI container that has `ShareRow`):
--
--   a public game    SHARE LINK                 COPY
--   a private game   JOIN CODE    ****-****     COPY    [eye]
--
-- COPY puts the game's share page, mjolnircore.com/join/<code>, on the
-- clipboard: a link Discord makes clickable, whose page hands the join to
-- the launcher. A private game's code stays hidden until its host presses
-- the eye, because people stream their lobbies; copying never shows it.
-- Nothing about a private game reaches the hub until its host first presses
-- the row or the eye (games.lua, Games.invite).
--
-- FIND GAMES (`CodeBar`): a box for a code or a pasted link, hidden as it is
-- typed, and JOIN. A link from the launcher that is not in the list (a
-- private game) comes the same way: the hub looks the game up, and the
-- screen's own join takes it from there, so a missing map, a full game and
-- another version are handled as for any join.
--
-- The row is drawn with the lobby (once a second while it is up), so every
-- write is skipped unless its value changed. No code or link is ever logged.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local M = {}

M.COPIED_SECONDS = 2.5      -- how long COPY reads COPIED
M.COPY_WAIT_SECONDS = 20    -- a copy asked for before the code exists waits this long for it
M.MASK_DOTS = 8             -- the cooked row's `ShareDot<i>`: a code's eight characters

--- The row's words for what Games.share() returns. Pure, for the tests:
--- caption, the code to show (nil keeps it hidden), action, and whether the
--- dots and the eye are shown. A code on show takes the caption's place:
--- the menu is not wide enough for both and COPY (build_mjolnir_ui.py,
--- share_row).
---   revealed   the host pressed the eye
---   flash      "copied", "failed" or nil: a copy made in the last seconds
---   waiting    a copy is waiting for the code
function M.words(share, revealed, flash, waiting)
    local private = share.kind == "private"
    local out = { dots = false, eye = false }
    out.caption = private and L("lobby.share.code", "JOIN CODE") or L("lobby.share.link", "SHARE LINK")
    if share.state == "ready" then
        out.action = flash == "copied" and L("lobby.share.copied", "COPIED")
            or flash == "failed" and L("lobby.share.failed", "FAILED") or L("lobby.share.copy", "COPY")
        if private then
            out.eye = true
            out.code = revealed and share.code or nil
            out.dots = not out.code
        end
    elseif share.state == "pending" or (share.state == "failed" and waiting) then
        out.action = private and L("lobby.share.getting_code", "GETTING CODE") or
            L("lobby.share.getting_link", "GETTING LINK")
    elseif share.state == "failed" then
        out.action = L("lobby.share.retry", "TRY AGAIN")
    else
        out.action = L("lobby.share.get", "GET CODE")
    end
    return out
end

--- Everything M.new needs from main.lua. One missing (a function scoped
--- where main.lua could not see it, say) turns the whole module off with a
--- line in the log, where it would otherwise fail on a player's click:
--- tools/tests/test_lobby_startup.lua holds main.lua to this list.
M.DEPS = { "games", "valid", "alive", "has", "setText", "setShown", "getLobby", "getFind", "clock", "log",
    "lobbyNote", "findNote", "found", "show", "join" }

--- deps: {
---   games       games.lua's module (share, invite, copy, find, parseCode, showCode)
---   valid, alive, has          widget checks (UI.valid, alive, Pick.has)
---   setText, setShown          main.lua's
---   getLobby, getFind          the screens, or nil
---   clock       seconds, monotonic (os.clock)
---   log
---   lobbyNote(text)            a line for the lobby's footer
---   findNote(text)             a line for FIND GAMES' footer
---   found       FIND GAMES' state table: `byCode` is the game a code led to
---   show(game), join(game)     FIND GAMES' details panel and its join
---   sound(cue)                 the menu's sounds, optional
--- }
function M.new(deps)
    for _, name in ipairs(M.DEPS) do
        if deps[name] == nil then
            if deps.log then deps.log("share.lua: main.lua gave it no `" .. name .. "`; share links and join codes are off") end
            return nil
        end
    end
    local self = {}
    local games = deps.games
    local revealed = false        -- a private code is on screen
    local revealedCode = nil      -- the code it was pressed for: a new code starts hidden
    local flash, flashAt = nil, 0
    local copyWanted = nil        -- clock time a copy was asked for with no code yet
    local showWanted = false      -- the eye was pressed with no code yet
    local typedShown = false      -- FIND GAMES' box shows what is typed
    local looking = false
    local drawn = {}              -- what was last written, by widget and property

    local function now() return deps.clock() end

    --- Write `value` to the lobby widget `name` only when it changed.
    local function put(lobby, name, kind, value)
        local key = name .. kind
        if drawn[key] == value and drawn.screen == lobby then return end
        drawn[key] = value
        local w = lobby[name]
        if kind == "text" then
            deps.setText(w, value)
        else
            deps.setShown(w, value)
        end
    end

    local function sound(cue)
        if deps.sound then pcall(deps.sound, cue) end
    end

    local function copy(share)
        local done = share.link ~= nil and games.copy(share.link)
        flash, flashAt = done and "copied" or "failed", now()
        copyWanted = nil
        if done then
            deps.lobbyNote(share.kind == "private"
                and L("lobby.share.copied_join", "JOIN LINK COPIED   /   PASTE IT TO THE PLAYERS YOU WANT IN YOUR GAME")
                or L("lobby.share.copied_link", "SHARE LINK COPIED   /   PASTE IT INTO DISCORD"))
            sound("Confirm")
        else
            deps.lobbyNote(L("lobby.share.busy", "COULD NOT COPY THE LINK: THE CLIPBOARD IS BUSY. TRY AGAIN."))
        end
        return done
    end

    --- The lobby's share row, from the lobby's own draw.
    function self.drawLobby()
        local lobby = deps.getLobby()
        if not (deps.valid(lobby) and deps.has(lobby, "ShareRow")) then return end
        if drawn.screen ~= lobby then drawn = { screen = lobby } end
        local share = games.share()
        if not share.kind then
            put(lobby, "ShareRow", "shown", false)
            return
        end
        local t = now()
        if flash and t - flashAt > M.COPIED_SECONDS then flash = nil end
        if copyWanted and t - copyWanted > M.COPY_WAIT_SECONDS then copyWanted = nil end
        if share.state == "ready" then
            -- What was asked for before the code existed.
            if showWanted then
                showWanted, revealed, revealedCode = false, true, share.code
            end
            if copyWanted then copy(share) end
        elseif share.state == "failed" and (copyWanted or showWanted) and share.why then
            copyWanted, showWanted = nil, false
            deps.lobbyNote(share.why)
        end
        -- A new code is hidden again: the eye was pressed for the old one.
        if revealed and share.code ~= revealedCode then revealed, revealedCode = false, nil end
        if share.kind ~= "private" then revealed, revealedCode, showWanted = false, nil, false end
        local words = M.words(share, revealed, flash, copyWanted ~= nil or showWanted)
        put(lobby, "ShareRow", "shown", true)
        put(lobby, "ShareCaption", "text", words.caption)
        put(lobby, "ShareCaption", "shown", words.code == nil)
        put(lobby, "ShareAction", "text", words.action)
        put(lobby, "ShareValue", "text", words.code and games.showCode(words.code) or "")
        put(lobby, "ShareValue", "shown", words.code ~= nil)
        put(lobby, "ShareMask", "shown", words.dots)
        put(lobby, "ShareShow", "shown", words.eye)
        -- The eye as it is while the code is hidden; struck through while it shows.
        put(lobby, "ShareEyeOpen", "shown", not revealed)
        put(lobby, "ShareEyeShut", "shown", revealed)
    end

    --- The lobby was opened: a code shown the last time is hidden again.
    function self.lobbyOpened()
        revealed, revealedCode, showWanted, copyWanted, flash = false, nil, false, nil, nil
        drawn = {}
    end

    --- The row was pressed: copy the link, making the code first when a
    --- private host has none yet.
    function self.copy()
        local share = games.share()
        if not share.kind then return end
        if share.state == "ready" then
            copy(share)
        elseif share.kind == "private" and (share.state == "none" or share.state == "failed") then
            local asked, why = games.invite(true)
            if asked then
                copyWanted = now()
                deps.lobbyNote(L("lobby.share.making", "MAKING A JOIN CODE..."))
            else
                deps.lobbyNote(why or L("lobby.share.unavailable", "Could not make a join code."))
            end
        elseif share.state == "pending" then
            copyWanted = now()
        elseif share.why then
            deps.lobbyNote(share.why)
        end
        self.drawLobby()
    end

    --- The eye was pressed: show or hide a private game's code, making it
    --- first when there is none yet.
    function self.toggleShow()
        local share = games.share()
        if share.kind ~= "private" then return end
        if share.state == "ready" then
            revealed = not revealed
            revealedCode = revealed and share.code or nil
        elseif share.state == "none" or share.state == "failed" then
            local asked, why = games.invite(true)
            if asked then
                showWanted = true
                deps.lobbyNote(L("lobby.share.making", "MAKING A JOIN CODE..."))
            else
                deps.lobbyNote(why or L("lobby.share.unavailable", "Could not make a join code."))
            end
        else
            showWanted = not showWanted
        end
        self.drawLobby()
    end

    --- For the HOST MENU in a match: copy the link of a game that has one.
    --- true when it is on the clipboard.
    function self.copyNow()
        local share = games.share()
        return share.state == "ready" and share.link ~= nil and games.copy(share.link)
    end

    --- The copy action for a private or public game, when this game has a link to
    --- copy now, else nil.
    function self.copyLabel()
        local share = games.share()
        if share.state ~= "ready" or not share.link then return nil end
        return share.kind == "private" and L("lobby.share.copy_join", "COPY JOIN LINK") or
            L("lobby.share.copy_link", "COPY SHARE LINK")
    end

    ---------------------------------------------------------------------------
    -- FIND GAMES: JOIN WITH CODE
    ---------------------------------------------------------------------------

    local function setTypedShown(find, shown)
        typedShown = shown
        pcall(function() find.CodeBox:SetIsPassword(not shown) end)
        deps.setShown(find.CodeEyeOpen, not shown)
        deps.setShown(find.CodeEyeShut, shown)
    end

    --- FIND GAMES opened: the code bar, empty and hiding what is typed.
    function self.findOpened()
        local find = deps.getFind()
        if not (deps.valid(find) and deps.has(find, "CodeBar")) then return end
        looking = false
        deps.setShown(find.CodeBar, true)
        pcall(function() find.CodeBox:SetText(FText("")) end)
        setTypedShown(find, false)
    end

    --- The box's eye: show or hide what is typed.
    function self.toggleTyped()
        local find = deps.getFind()
        if not (deps.valid(find) and deps.has(find, "CodeBar")) then return end
        setTypedShown(find, not typedShown)
    end

    --- Look `key` up (a code, a link or a lobby id) and join the game it
    --- leads to. `gone`: what to say when there is none (a link's wording).
    function self.joinKey(key, gone)
        local find = deps.getFind()
        if not deps.alive(find) or looking then return end
        if not games.parseCode(key) then
            deps.findNote(L("lobby.share.invalid", "That is not a join code. One looks like K7QF-2M9X."))
            return
        end
        looking = true
        deps.findNote(L("lobby.share.looking", "Looking for that game..."))
        games.find(key, function(lobby, why)
            looking = false
            if not deps.alive(deps.getFind()) then return end
            if not lobby then
                deps.findNote(gone or why or L("lobby.share.gone", "No game has that code."))
                return
            end
            deps.log("join code: found " .. tostring(lobby.host) .. "'s "
                .. (lobby.unlisted and "private" or "public") .. " game")
            -- The details panel shows it, though the list may not have it,
            -- and JOIN there joins it again should this try fail.
            deps.found.byCode = lobby
            deps.show(lobby)
            deps.join(lobby)
        end)
    end

    --- JOIN beside the box.
    function self.joinTyped()
        local find = deps.getFind()
        if not (deps.valid(find) and deps.has(find, "CodeBar")) then return end
        local ok, text = pcall(function() return find.CodeBox:GetText():ToString() end)
        text = ok and text or ""
        if not text:find("%S") then
            deps.findNote(L("lobby.share.hint", "Type a join code, or paste a share link, then JOIN."))
            pcall(function() find.CodeBox:SetKeyboardFocus() end)
            return
        end
        if games.parseCode(text) then
            -- Taken: the box does not keep a code on screen or in memory.
            pcall(function() find.CodeBox:SetText(FText("")) end)
        end
        self.joinKey(text)
    end

    --- The box committed its text: Enter joins. Losing focus commits too,
    --- and must not (the player may be reaching for the eye).
    function self.committed()
        local find = deps.getFind()
        if not (deps.valid(find) and deps.has(find, "CodeBar")) then return end
        local ok, focused = pcall(function() return find.CodeBox:HasKeyboardFocus() end)
        if ok and focused then self.joinTyped() end
    end

    return self
end

return M
