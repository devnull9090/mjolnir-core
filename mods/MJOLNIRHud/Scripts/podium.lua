-- The victory podium (docs/multiplayer_postgame.md, "The podium"): when a
-- match ends, its best three players stand on a deck in space for a few
-- seconds, each over a nameplate, under who won. Then the host takes everyone
-- to the lobby. This module decides who stands there, what is written and when
-- each thing happens; podium_stage.lua has the picture behind it.
--
-- Every machine shows its own. Whether there is one, and when to leave, is the
-- host's to say: it tells the others how long is left and how many want to go
-- on (Podium.encode), and everyone counts with it. Without that word, from a
-- host with an older mod, and whenever something goes wrong on a machine, the
-- final standings come up instead, as before. A host without a podium of its
-- own still keeps the time for the others.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Podium = {}

-- Seconds. The match's last moment stays on screen for BEAT; the stage is
-- built meanwhile. At LATEST it is shown as it is if everyone at least stands
-- there, else not at all. Nor is one whose host has said nothing by WORD.
Podium.BEAT, Podium.WORD, Podium.LATEST = 1.0, 1.6, 2.6
-- To black, and up again on the stage; to black before the lobby.
Podium.CUT, Podium.REVEAL, Podium.LEAVE = 0.2, 0.45, 0.35
-- What the countdown counts from.
Podium.SHOWN = 5
-- From the end of the match to the lobby. A match that the game itself ended
-- it takes to the menu too, each player to their own: 8 s after its end the
-- picture stops for a second, and then it goes.
Podium.LENGTH = Podium.BEAT + Podium.CUT + 0.1 + Podium.SHOWN + Podium.LEAVE
Podium.LIMIT = 7.5
-- When the final standings have to step in, they stay at least this long, or
-- their own time if that is shorter.
Podium.STANDINGS = 3
-- A host that does not take us along: back to the match after this long.
Podium.PATIENCE = 4
-- A press in the heat of the last fight is not meant for the podium.
Podium.GUARD = 0.6
-- The host says it all again this often: a machine that hung as the match
-- ended may have missed it, or heard it late.
Podium.AGAIN = 1
-- A machine that has not said by now that its podium is up has none: an older
-- mod or runtime pack, or its HUD is off. Nobody waits for its player.
Podium.ABSENT = Podium.LATEST + Podium.CUT + 0.4

local KEYS = { "Enter", "SpaceBar", "Gamepad_FaceButton_Bottom" }
local SAMPLE = 0.025

Podium.HERE, Podium.SKIP = "MJOLNIR|podium|here", "MJOLNIR|podium|skip"
local NOT_HERE = { forge = true, theater = true }

--- When the host leaves at the latest, with a podium or without.
function Podium.latest(match)
    local native = match.over and match.over.native
    return native and native + Podium.LIMIT or math.huge
end

--------------------------------------------------------------------------------
-- Who, and what is written
--------------------------------------------------------------------------------

local function nameOf(p) return p.name or ("Player " .. tostring(p.index + 1)) end

--- The best three, best first, by score, then kills, then fewer deaths:
--- across both teams in a team game, and without those who left. The lobby's
--- post-game screen has the same three (MJOLNIRLobby postgame.lua `podium`).
function Podium.places(players, score)
    local list = {}
    for _, p in pairs(players) do
        if not p.left then list[#list + 1] = p end
    end
    table.sort(list, function(a, b)
        local sa, sb = score(a), score(b)
        if sa ~= sb then return sa > sb end
        if a.kills ~= b.kills then return a.kills > b.kills end
        if a.deaths ~= b.deaths then return a.deaths < b.deaths end
        if nameOf(a) ~= nameOf(b) then return nameOf(a) < nameOf(b) end
        return a.index < b.index
    end)
    return { list[1], list[2], list[3] }
end

local function counted(n, unit)
    if unit == "kills" then return L.plural("hud.tally.kills", n, "{count} KILL", "{count} KILLS") end
    if unit == "deaths" then return L.plural("hud.tally.deaths", n, "{count} DEATH", "{count} DEATHS") end
    if unit == "captures" then return L.plural("hud.tally.captures", n, "{count} CAPTURE", "{count} CAPTURES") end
    if unit == "plants" then return L.plural("hud.tally.plants", n, "{count} PLANT", "{count} PLANTS") end
    if unit == "points" then return L.plural("hud.tally.points", n, "{count} POINT", "{count} POINTS") end
    if unit == "seconds" then return L.plural("hud.tally.seconds", n, "{count} SECOND", "{count} SECONDS") end
    if unit == "laps" then return L.plural("hud.tally.laps", n, "{count} LAP", "{count} LAPS") end
    if unit == "flags" then return L.plural("hud.tally.flags", n, "{count} FLAG", "{count} FLAGS") end
    return tostring(n) .. " " .. L.upper(unit)
end

--- What a player did, for their nameplate: the score in what the game type
--- counts, and beside it the kills when those are not the score.
function Podium.tally(p, mode, score)
    if mode.teamOnlyScore or mode.stat == "kills" then
        return counted(p.kills, "kills") .. "   " .. counted(p.deaths, "deaths")
    end
    return counted(score, mode.unit) .. "   " .. counted(p.kills, "kills")
end

--- The team id drives the stage colour and score order independently of the headline.
function Podium.side(mode, outcome)
    return mode.teams and outcome.kind == "team" and outcome.value or nil
end

--- What stands over the picture. The mode and totals are the scoreboard's.
function Podium.words(mode, map, outcome, totals, best, variant)
    local side = Podium.side(mode, outcome)
    local name = outcome.guestNumber and L("hud.player", "Player {number}", { number = outcome.guestNumber })
        or outcome.localName or outcome.value
    local chip = ""
    if mode.teams and (side or outcome.kind == "draw") then
        local other = side == "Red" and "Blue" or "Red"
        chip = string.format("%d - %d", totals[side or "Blue"] or 0, totals[other] or 0)
    elseif not mode.teams and best then
        chip = counted(best, mode.unit)
    end
    return {
        over = L("hud.returning", "RETURNING TO THE LOBBY"),
        title = side == "Red" and L("hud.victory.red", "RED TEAM VICTORY")
            or side == "Blue" and L("hud.victory.blue", "BLUE TEAM VICTORY")
            or L.winner(outcome.kind, name, outcome.legacy),
        sub = L("hud.complete", "{mode}  •  MATCH COMPLETE", { mode = L.mode(variant, mode.title) }),
        chip = chip,
        kind = L.upper(map or ""),
        side = side,
    }
end

--------------------------------------------------------------------------------
-- Between machines
--------------------------------------------------------------------------------
-- MJOLNIR|podium|<seconds>|<want>|<all>    the host: there is one, how long is
--                                          left, and how many of the players
--                                          want to go on (<all> 0: it has none
--                                          itself, and nobody is asked)
-- MJOLNIR|podium|here                      a client's is up (ServerExecRPC)
-- MJOLNIR|podium|skip                      its player wants to go on

function Podium.encode(left, want, all)
    return string.format("MJOLNIR|podium|%.2f|%d|%d", math.max(0, left), want, all)
end

function Podium.decode(text)
    local left, want, all = text:match("^MJOLNIR|podium|([%d%.]+)|(%d+)|(%d+)$")
    left = tonumber(left)
    if not left then return nil end
    return left, tonumber(want), tonumber(all)
end

--------------------------------------------------------------------------------
-- What it looks like
--------------------------------------------------------------------------------

local COLLAPSED, SHOWN = 1, 3       -- ESlateVisibility: HitTestInvisible
-- Free for all: the places' own colors on the nameplates, and the winner's
-- over them. A draw between teams is nobody's: the widget's own blue.
local METAL = {
    { R = 1, G = 0.74, B = 0.29, A = 1 }, { R = 0.74, G = 0.82, B = 0.9, A = 1 }, { R = 0.86, G = 0.5, B = 0.26, A = 1 },
}
local NOBODY = { R = 0.32, G = 0.7, B = 1, A = 1 }
-- The parts of WBP_MJOLNIRPodium (build_mjolnir_ui.py), as they come in after
-- the cut: when, and from how far off, in the design's 2560 x 1440.
local ENTER = {
    { "Brand", 0.10, -46, 0 }, { "Header", 0.15, 0, -18 },
    { "Plate3", 0.28, 0, 22 }, { "Plate2", 0.38, 0, 22 }, { "Plate1", 0.50, 0, 22 },
    { "Footer", 0.65, 0, 12 },
}
local ENTER_SECONDS = 0.35
local ENTERED = 0.65 + ENTER_SECONDS

-- The game's own faces at the sizes the widget was built with, as for the
-- rest of the HUD (main.lua, FONT_ROLES): block, family, face, spacing. Slate
-- cuts the spacing to whole pixels a letter, so a small one is none at all.
local FONTS = {
    { "BrandTitle", "Oxanium", "ExtraBold", 82 }, { "BrandSub", "NormativePro", "Medium", 0 }, { "BrandKind", "NormativePro", "Medium", 0 },
    { "Over", "NormativePro", "Medium", 0 }, { "Title", "NormativePro", "Bold", 26 },
    { "Sub", "NormativePro", "Medium", 0 }, { "ChipText", "NormativePro", "Medium", 0 },
    { "SkipText", "NormativePro", "Medium", 0 }, { "Votes", "NormativePro", "Medium", 0 }, { "Count", "Oxanium", "Bold", 0 },
    { "ScoresText", "NormativePro", "Medium", 0 }, { "SkipKey", "NormativePro", "Bold", 0 }, { "ScoresKey", "NormativePro", "Bold", 0 },
}
for i = 1, 3 do
    FONTS[#FONTS + 1] = { "Place" .. i, "NormativePro", "Medium", 0 }
    FONTS[#FONTS + 1] = { "Tag" .. i, "NormativePro", "Regular", 0 }
    FONTS[#FONTS + 1] = { "Name" .. i, "NormativePro", "Bold", 0 }
end

--- The HUD's colors are for words, and light. The art is white with its shape
--- in the alpha, and takes them deeper: `power` 1.8 for the frame, the chip
--- and the lines, 2.6 for the plates, 1.4 for the band behind the figures.
local function deep(c, power, share)
    local function channel(v) return math.min(1, v ^ power * (share or 1)) end
    return { R = channel(c.R), G = channel(c.G), B = channel(c.B), A = 1 }
end

local function ease(p)
    p = math.max(0, math.min(1, p))
    return 1 - (1 - p) ^ 3
end

--- A camera's fade works on light, a widget's on the finished picture: how
--- much light goes for a picture that is `fade` of the way to black.
local function dimmed(fade) return 1 - (1 - fade) ^ 2.2 end

--------------------------------------------------------------------------------
-- One podium
--------------------------------------------------------------------------------

--- deps: {
---     stage             podium_stage.lua's Stage.new
---     available()       whether there can be a stage at all
---     create()          the widget, or nil to be asked again a tick later
---     font(family)      a font asset
---     display(name)     a name as the game's faces can write it
---     playerName(p)     a player's display name, including localized seat labels
---     avatar(p)         a player's hub picture, or nil
---     look(p)           their armor (spartan_looks.lua), or nil
---     color(team)       a team's color
---     score(p), outcome(match), totals(match)   the scoreboard's
---     controller()      the local player's controller
---     guest()           the second local player's, or nil
---     hudShown()        whether the game's HUD is on
---     blocked()         whether chat or a menu has the keys
---     menu()            whether it is the game's pause menu
---     pad()             whether a controller was used last
---     others()          on the host, the ids of the other machines' players
---     say(text)         to the host; tell(text)  from the host to all others
---     now(), log(text) }
function Podium.new(deps)
    local self = {}
    local run       -- the podium there is, or nil
    local word      -- on a client, what the host said last of this match

    local function alive(w) return w:IsValid() end
    local function valid(w)
        if not w then return false end
        local ok, v = pcall(alive, w)
        return ok and v == true
    end

    -- A pack a little older or newer than this script may lack a block.
    local function with(name, fn)
        local w = run.widget
        if not valid(w) then return end
        pcall(function()
            local block = w[name]
            if block:IsValid() then fn(block) end
        end)
    end
    local function text(name, words) with(name, function(b) b:SetText(FText(words)) end) end
    local function shown(name, on) with(name, function(b) b:SetVisibility(on and SHOWN or COLLAPSED) end) end
    local function opacity(name, value) with(name, function(b) b:SetRenderOpacity(value) end) end
    local function tint(name, color) with(name, function(b) b:SetColorAndOpacity(color) end) end
    local function ink(name, color)
        with(name, function(b) b:SetColorAndOpacity({ SpecifiedColor = color, ColorUseRule = 0 }) end)
    end

    --- What moves does so every frame: the blocks and the functions for it are
    --- looked up once, as each time leaves garbage for Lua's collector.
    local function bound(name, what)
        local set
        with(name, function(b) set = { b, b[what] } end)
        return set
    end
    local function move(set, value) if set then pcall(set[2], set[1], value) end end
    local NOTHING = {}
    local function bind()
        run.fades, run.slides, run.bar = {}, {}, bound("CountBar", "SetPercent")
        for _, name in ipairs({ "Fade", "Root" }) do run.fades[name] = bound(name, "SetRenderOpacity") end
        for _, part in ipairs(ENTER) do
            local name = part[1]
            run.fades[name], run.slides[name] = bound(name, "SetRenderOpacity"), bound(name, "SetRenderTranslation")
        end
    end

    local function fonts()
        local faces = {}
        for _, role in ipairs(FONTS) do
            local family = role[2]
            if faces[family] == nil then faces[family] = deps.font(family) or false end
            if faces[family] then
                with(role[1], function(b)
                    if deps.fit and deps.fit.type then
                        local face = role[1] == "Count" and "ammo" or family == "Oxanium" and "heading"
                            or role[3] == "Bold" and "strong" or "body"
                        if deps.fit.type.apply(b, face, family == "Oxanium" and 120 or 36) then return end
                    end
                    b:SetFont({ FontObject = faces[family], TypefaceFontName = FName(role[3]), Size = b.Font.Size,
                        LetterSpacing = role[4], SkewAmount = 0, OutlineSettings = { OutlineSize = 0 } })
                end)
            end
        end
    end

    local function hints()
        local pad = deps.pad() == true
        if run.pad == pad then return end
        run.pad, run.footerDirty = pad, true
        text("SkipKey", pad and "A" or L("hud.key.enter", "ENTER"))
        text("ScoresKey", pad and L("hud.key.view", "VIEW") or L("hud.key.tab", "TAB"))
    end

    local function votes()
        if run.asks ~= (run.all ~= 0) then
            run.asks, run.footerDirty = run.all ~= 0, true
            shown("Skip", run.asks)
        end
        local all = run.all or 1
        local line = all > 1 and string.format("%d / %d", run.want or 0, all) or ""
        local ask = run.mine and all > 1 and L("hud.waiting", "WAITING FOR THE OTHERS") or L("hud.continue", "CONTINUE")
        if line ~= run.votesLine then
            run.votesLine, run.footerDirty = line, true
            text("Votes", line)
            shown("Votes", line ~= "")
        end
        if ask ~= run.askLine then
            run.askLine, run.footerDirty = ask, true
            text("SkipText", ask)
        end
    end

    local function captions()
        local match, mode = run.match, run.match.mode
        local best = run.places[1]
        local words = Podium.words(mode, match.title or match.code, run.outcome, deps.totals(match),
            best and deps.score(best), match.variant)
        text("BrandKind", words.kind)
        text("Over", words.over)
        text("Title", deps.display(words.title))
        text("Sub", words.sub)
        text("ChipText", words.chip)
        shown("Chip", words.chip ~= "")
        for i, p in ipairs(run.places) do
            text("Name" .. i, deps.display(deps.playerName(p)))
            text("Tag" .. i, Podium.tally(p, mode, deps.score(p)))
        end
        return words.side
    end

    function self.refreshLanguage()
        if valid(self.widget) then L.bind(self.widget, "podium") end
        if not (run and run.filled and valid(run.widget)) then return end
        captions()
        run.pad = nil
        hints()
        votes()
    end

    --- The scores are final by now. Set up the pictures and animations once.
    local function fill()
        local mode = run.match.mode
        fonts()
        local side = captions()
        local ours = side and deps.color(side) or mode.teams and NOBODY or METAL[1]
        tint("TitleFrame", deep(ours, 1.8))
        tint("ChipBack", deep(ours, 1.8))
        ink("ChipText", deep(ours, 0.75))
        for i = 1, 3 do
            local p = run.places[i]
            shown("Plate" .. i, p ~= nil)
            if p then
                local color = mode.teams and deps.color(p.team) or METAL[i]
                tint("PlateArt" .. i, deep(color, 2.6, 0.9))
                tint("Line" .. i, deep(color, 1.8))
                local picture = deps.avatar(p) or self.blank
                if picture then with("Avatar" .. i, function(b) b:SetBrushFromTexture(picture, false) end) end
            end
        end
        -- Wider than the overlay, the panel ends in a fade and not in a cut.
        with("BrandPanelWide", function(b)
            local wide = deps.stage.wide()
            b:SetVisibility(wide and SHOWN or COLLAPSED)
            shown("BrandPanel", not wide)
        end)
        opacity("Fade", 0)
        opacity("Root", 0)
        hints()
        votes()
        bind()
    end

    ----------------------------------------------------------------------------

    --- Off the screen. The widget stays for the next one of this match, as
    --- removing one has crashed this game (Scripts/warfare_countdown.lua).
    local function hide()
        if run and valid(run.widget) then
            opacity("Fade", 0)
            run.widget:SetVisibility(COLLAPSED)
        end
    end

    --- Whether this machine keeps the time for others: the host of a match
    --- that is to be left. Only a host has `travelAt`.
    local function timekeeper(match) return match.travelAt ~= nil and #deps.others() > 0 end

    --- It cannot be shown: the final standings, and time to read them. The
    --- others may have theirs up, and their time.
    local function giveUp(why)
        deps.log("podium: " .. why .. ": the final standings instead")
        deps.stage.restore()
        hide()
        local match, theirs, t = run.match, run.standings, deps.now()
        if match.travelAt and theirs then
            match.travelAt = math.max(theirs, math.min(theirs + t - run.at, t + Podium.STANDINGS))
            match.travelAt = math.min(match.travelAt, Podium.latest(match))
            if timekeeper(match) then
                match.travelAt = math.max(match.travelAt, run.ends)
                run.phase, run.since = "timing", nil
                return
            end
        end
        run = nil
    end

    --- Whether everyone is leaving after this. On the host `match.travelAt`
    --- says when, and main.lua travels then. Without it (`hold_match.txt`)
    --- the match stays, as it does after the demo.
    local function leaving()
        return not run.demo and (run.travelled or run.match.travelAt ~= nil or not run.match.host)
    end

    --- On the host: who wants to go on, of those who can. All of them, and it
    --- is over.
    local function countVotes(t)
        local match = run.match
        local want, all = 0, 0
        if run.phase ~= "timing" then
            want, all = run.mine and 1 or 0, 1
            for _, id in ipairs(deps.others()) do
                local vote = run.votes[id]
                if vote ~= nil or t < run.at + Podium.ABSENT then all = all + 1 end
                if vote then want = want + 1 end
            end
            local soon = t + Podium.LEAVE
            if want >= all and match.travelAt and match.travelAt > soon then
                match.travelAt = soon
                deps.log("podium: everyone wants to go on")
            end
        end
        run.ends = match.travelAt or run.ends
        if want == run.want and all == run.all and run.ends == run.told and t < run.again then return end
        run.want, run.all, run.told, run.again = want, all, run.ends, t + Podium.AGAIN
        deps.tell(Podium.encode(run.ends - t, want, all))
    end

    --- On a client: the host's clock, and its count.
    local function follow() run.ends, run.want, run.all = word.ends, word.want, word.all end

    --- An error costs the podium and no more: the match still has to end.
    local function careful(fn, ...)
        local ok, result = pcall(fn, ...)
        if ok then return result end
        if not (run and pcall(giveUp, tostring(result))) then
            run = nil
            deps.log("podium: " .. tostring(result))
        end
        return false
    end

    local function start(match, demo)
        if run and run.demo and not demo then self.finish() end
        if run or match.leaving or NOT_HERE[match.variant] then return false end
        local pc = deps.controller()
        if not valid(pc) then return false end
        local places = Podium.places(match.players, deps.score)
        if #places == 0 then return false end
        -- Whoever turned the HUD off is filming or taking pictures.
        local here = deps.available() and deps.hudShown()
        if not here and (demo or not timekeeper(match)) then return false end
        local at = deps.now()
        run = { match = match, demo = demo, at = at, phase = here and "building" or "timing", places = places, votes = {},
            outcome = match.over and match.over.outcome or deps.outcome(match), widget = self.widget }
        run.ends = at + Podium.LENGTH
        if match.travelAt and not demo then
            run.standings = match.travelAt
            match.travelAt = math.min(math.max(run.ends, match.announcerUntil or 0), Podium.latest(match))
        end
        if not demo then
            if match.host then countVotes(at)
            elseif word then follow() end
        end
        if not here then return false end
        local looks = {}
        for i, p in ipairs(places) do looks[i] = deps.look(p) or false end
        local side = Podium.side(match.mode, run.outcome)
        local ok, err = pcall(deps.stage.build, pc, looks, side and deep(deps.color(side), 1.4) or nil)
        if not ok then giveUp(tostring(err)) end
        return ok
    end

    --- The match has ended: start on its podium. The host leaves when it is
    --- over, or once the announcer has finished. False when this machine shows
    --- none: then nothing has changed, but on a host that keeps the time for
    --- others. `demo` shows the match as it stands, and goes back to it.
    function self.begin(match, demo) return careful(start, match, demo) end

    local function build(t)
        if not valid(run.widget) then
            run.widget = deps.create()
            if valid(run.widget) then L.bind(run.widget, "podium") end
            self.widget = run.widget
            run.filled = false
            -- The picture of whoever has none, for when the widget is used again.
            self.blank = nil
            with("Avatar1", function(b)
                local picture = b.Brush.ResourceObject
                if valid(picture) then self.blank = picture end
            end)
        end
        if valid(run.widget) and not run.filled then
            run.filled = true
            run.widget:SetVisibility(SHOWN)
            fill()
        end
        -- Several small pieces a tick, and no more once they took a while.
        local state
        local began = deps.now()
        for _ = 1, 3 do
            state = deps.stage.step()
            if state ~= "working" or deps.now() - began > 0.012 then break end
        end
        local took = deps.now() - began
        run.work, run.longest = (run.work or 0) + took, math.max(run.longest or 0, took)
        if state == "failed" then return giveUp("no stage") end
        local since = t - run.at
        if since < Podium.BEAT then return end
        if not (run.demo or run.match.host or run.all) then
            if since >= Podium.WORD then giveUp("the host has none") end
            return
        end
        if run.filled and (state == "ready" or since >= Podium.LATEST and deps.stage.standing()) then
            run.phase, run.since = "closing", t
        elseif since >= Podium.LATEST then
            giveUp("not ready in time")
        end
    end

    local function cut(t)
        if not deps.stage.cut() then return giveUp("no view of the stage") end
        run.phase, run.since = "shown", t
        if not (run.demo or run.match.host) then deps.say(Podium.HERE) end
        deps.log(string.format("podium: shown %.1f s after the end; the stage took %.0f ms, %.0f ms of it at once",
            t - run.at, run.work * 1000, run.longest * 1000))
    end

    local function advance(t)
        if run.match.host and not run.demo and not run.travelled then countVotes(t) end
        if run.phase == "timing" then return end
        if run.phase == "building" then return build(t) end
        if run.phase == "closing" then
            if run.black then cut(t) end
            return
        end
        deps.stage.hold()
        if run.demo then
            if run.mine then run.ends = math.min(run.ends, t) end
        elseif run.mine and not run.match.host and not run.said then
            run.said = true
            deps.say(Podium.SKIP)
        end
        hints()
        votes()
        if leaving() and not run.travelled and t >= run.ends then self.travel() end
        -- Back to the match: at once when it was to stay, else when the host
        -- has had its time to take everyone along.
        if t >= run.ends + (leaving() and Podium.PATIENCE or 0) then
            deps.log("podium: over, and the match is still here")
            self.finish()
        end
    end

    --- Ten times a second.
    function self.tick(t) if run then careful(advance, t) end end

    local pressed = {}
    local function keyDown(pc)
        if not pc then return false end
        local ask = pc.IsInputKeyDown
        for i, name in ipairs(KEYS) do
            pressed[i] = pressed[i] or { KeyName = FName(name) }
            local ok, down = pcall(ask, pc, pressed[i])
            if ok and down then return true end
        end
        return false
    end

    --- A key counts from the moment it goes down on the podium: one still held
    --- from the match, or that closed the chat, does not.
    local function sample(t)
        if run.mine or t < (run.nextSample or 0) then return end
        run.nextSample = t + SAMPLE
        if t - run.since < Podium.GUARD or deps.blocked() then
            run.armed = false
            return
        end
        local down = keyDown(deps.controller()) or keyDown(deps.guest())
        if down and run.armed then run.mine = true end
        run.armed = not down
    end

    local offset = { X = 0, Y = 0 }
    local function enter(since)
        if run.entered then return end
        run.entered = since >= ENTERED
        for _, part in ipairs(ENTER) do
            local e = ease((since - part[2]) / ENTER_SECONDS)
            offset.X, offset.Y = part[3] * (1 - e), part[4] * (1 - e)
            move(run.fades[part[1]], e)
            move(run.slides[part[1]], offset)
        end
    end

    --- It never goes back, nor does the fade at the end: what the host tells
    --- again comes a little earlier or later each time.
    local function countdown(t)
        local left = math.max(0, math.min(Podium.SHOWN, run.ends - Podium.LEAVE - t))
        local number = math.max(1, math.ceil(left))
        if number < (run.number or math.huge) then
            run.number, run.footerDirty = number, true
            text("Count", tostring(number))
        end
        if run.footerDirty and deps.fit then
            -- FooterRow starts at x=156 and its shade ends at x=1180.
            with("FooterRow", function(b) deps.fit.group(b, 1000, 0, 0.5) end)
            run.footerDirty = false
        end
        move(run.bar, left / Podium.SHOWN)
    end

    --- Every frame, with the context of the player controller that ticks,
    --- before it is drawn.
    function self.view(ctx)
        if run and run.since then deps.stage.frame(ctx:get(), run.dark or 0) end
    end

    --- Every frame: the black, the parts coming in, the countdown, the keys.
    --- The camera darkens the picture and view() passes that on. `Fade` is for
    --- what else is over it, and only while the picture is black: it reaches
    --- no further than 16:9.
    function self.frame(t)
        if not (run and run.since) then return end
        if not valid(run.widget) then run.fades, run.slides, run.bar = NOTHING, NOTHING, nil end
        local since = t - run.since
        if run.phase == "closing" then
            local gone = 2 * since / Podium.CUT
            run.dark = dimmed(math.min(1, gone))
            move(run.fades.Fade, math.max(0, math.min(1, gone - 1)))
            run.black = gone >= 2
            return
        end
        enter(since)
        countdown(t)
        sample(t)
        local out = math.max(run.out or 0, leaving() and math.min(1, (t - run.ends + Podium.LEAVE) / Podium.LEAVE) or 0)
        run.out, run.dark = out, dimmed(math.max(out, 1 - ease(since / Podium.REVEAL)))
        local cover = out == 1 and 1 or 0
        if cover ~= run.cover then
            run.cover = cover
            move(run.fades.Fade, cover)
        end
        -- The game's own menu lies under all this.
        local words = deps.menu() and 0 or 1 - out
        if words ~= run.words then
            run.words = words
            move(run.fades.Root, words)
        end
    end

    ----------------------------------------------------------------------------

    --- Whether a podium is coming, shown or leaving: the final standings wait.
    function self.busy() return run ~= nil and run.phase ~= "timing" end

    --- Whether it has the screen: chat and the scoreboard may still be shown
    --- over it, though it has turned the HUD off.
    function self.up() return run ~= nil and run.phase == "shown" end

    --- Everyone leaves now, whatever becomes of this. It is all black, and
    --- what of the game's own outlives the map goes on as it was.
    function self.travel()
        if not run or run.travelled then return end
        run.travelled = true
        local ok, err = pcall(deps.stage.returnHud)
        if not ok then deps.log("podium: " .. tostring(err)) end
    end

    --- A line from the host. True when it was the podium's. It can come before
    --- this machine has the end of the match.
    function self.heard(line)
        local left, want, all = Podium.decode(line)
        if not left then return false end
        word = { ends = deps.now() + left, want = want, all = all }
        if run and not run.demo then follow() end
        return true
    end

    --- On the host, the word of the player with this id: their podium is up,
    --- or they want to go on (`skip`).
    function self.said(id, skip)
        if run and id ~= nil then run.votes[id] = skip or run.votes[id] or false end
    end

    --- Back to the match, with everything as it was.
    function self.finish()
        if not run then return end
        deps.stage.restore()
        hide()
        run = nil
    end

    --- The map is gone, and all of this with it: nothing may be touched.
    function self.forget()
        run, word, self.widget, self.blank = nil, nil, nil, nil
        careful(deps.stage.forget, deps.controller())
    end

    return self
end

return Podium
