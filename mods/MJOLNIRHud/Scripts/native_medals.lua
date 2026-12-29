-- MJOLNIR HUD: the game's own medals in our matches (docs/firefight_hud.md).
--
-- CU5 shows a medal as a picture in a row at the left of the screen with its
-- name above, from the game's own table (DT_Medals). It does so in Firefight
-- and in scored missions only. In a Megalo match the medals stop at
-- BlamIncidentSubsystem.bMedalIncidentsEnabled, which the game sets again
-- every frame, and the row on the HUD is shut.
--
-- Here the game awards and draws them itself. Each incident reaches
-- OnIncident_Event first and its medal right after, if the switch is on:
-- `incident` runs between the two and answers for that one incident. Only the
-- local player's own get a yes: the row is theirs, and the game finds a
-- medal's owner by a number that can name another player (see `known`). It
-- has to be an award our records count, and a kill of the AI stays without
-- one, as in our own rules (native/lobby/medals_core.h); a lobby bot counts
-- as a player.
--
-- Some awards never come that way: one with no victim (a capture), a bot's
-- death as a client hears it, one only the host heard and relayed, a
-- preview. `show` hands those to the same row through the game's own
-- HandleMedal. An award comes up once, whichever way arrives first.
--
-- The row and its names are open only while they have something to show, and
-- the rest of what Firefight keeps in that part of the HUD stays shut. A line
-- the game itself sends there meanwhile ("NAME Left") comes up beside them.

local Native = {}

local PASS, COLLAPSED = 4, 1 -- ESlateVisibility: SelfHitTestInvisible, Collapsed
local HANDLER = "/Game/Blueprints/BPC_MeteoriteIncidentHandlerComponent.BPC_MeteoriteIncidentHandlerComponent_C"
local SUBSYSTEM = "/Script/BlamEngine.BlamIncidentSubsystem"

-- An award and the game's medal for it are matched this long (s). A host's
-- relay and a client's own copy of an incident come well within it.
Native.WINDOW = 3
-- The game puts the row where the kill feed's fifth and sixth lines are:
-- both parts go up by this much (the game's HUD is 2160 units high), clear
-- of six lines and of a seventh on its way out.
Native.RISE = 160
-- What the chat's lines leave free under them, in our own 1440 units: the
-- row alone, the row with one name, and each name above that.
Native.ROOM_ROW, Native.ROOM_NAME, Native.ROOM_NEXT = 74, 149, 54

local function isValid(o) return o:IsValid() end
local function valid(o)
    if not o then return false end
    local ok, v = pcall(isValid, o)
    return ok and v == true
end

--- deps: log; row(name), the DT_Medals row of a medal incident or nil;
--- ours(name), whether our records count it; bot(actor), the seat of the
--- lobby bot that has this body or nil.
function Native.new(deps)
    local self = {}
    local resident = deps.resident or StaticFindObject
    local main, handler, system, settings -- the game's objects, checked each poll
    local seat = nil           -- the local player's index, while the row can take medals
    local known = nil          -- the index the game itself has for them. The two part when players
                               -- drop out and come back into each other's seats (standings.lua).
    local hidden = false       -- the player has no HUD: no medal, and no callout either
    local open = false
    local room = 0
    local armed, nextTry = false, 0
    local given, handed = {}, {} -- { row, victim, at }: shown by the game itself, and by `show`
    local before, victim = 0, nil -- when `incident` said yes: how many the row held, and who fell
    local count = { given = 0, handed = 0 }
    local refused = {}

    --- Uses up the oldest entry for `row` over `fallen`; false when there is
    --- none. The victim makes it that award and no other: the game also shows
    --- some that our rules leave out (an Assist beside its Assist Spree).
    local function take(list, row, fallen)
        for i, e in ipairs(list) do
            if e.row == row and e.victim == fallen then
                table.remove(list, i)
                return true
            end
        end
        return false
    end

    local function prune(list, t)
        while list[1] and t - list[1].at > Native.WINDOW do table.remove(list, 1) end
    end

    local function held()
        return main.Medals_Panel.LayoutEntryBox:GetNumEntries()
    end

    --- The row and its names, as Firefight has them, a little higher. The
    --- rest of what Firefight keeps beside them stays shut.
    local function openRow()
        if open and main.bMedalsVisible then return end
        local row, names, layer = main.Medals_Panel, main.Firefight_Banner, main.FirefightAlwaysVisibleSizeBox
        local parts = layer:GetChildAt(0)
        local keep = { [row:GetAddress()] = true, [names:GetAddress()] = true }
        for i = 0, parts:GetChildrenCount() - 1 do
            local part = parts:GetChildAt(i)
            if not keep[part:GetAddress()] and part:GetVisibility() ~= COLLAPSED then part:SetVisibility(COLLAPSED) end
        end
        for _, part in ipairs({ row, names }) do part:SetRenderTranslation({ X = 0, Y = -Native.RISE }) end
        names:SetVisibility(PASS)
        layer:SetVisibility(PASS)
        main.bMedalsVisible = true
        open = true
    end

    --- Shut and emptied, as the game's ApplySurvivalHudVisibility does it.
    local function shutRow()
        open, room = false, 0
        main.bMedalsVisible = false
        main.Medals_Panel:ClearMedals()
        main.Firefight_Banner:ClearBanners()
        main.Firefight_Banner:SetVisibility(COLLAPSED)
        main.FirefightAlwaysVisibleSizeBox:SetVisibility(COLLAPSED)
    end

    --- The game's objects for this poll; false where it has no such row
    --- (an older game, or no HUD yet).
    local function find(pc)
        local owner = pc.MyHUD
        local hud = valid(owner) and owner.HudUserWidgetMain
        if not (valid(hud) and valid(hud.Medals_Panel) and valid(hud.Firefight_Banner)) then return false end
        -- A new HUD (a respawn can bring one) comes with its row shut.
        if not (valid(main) and main:GetAddress() == hud:GetAddress()) then open, room = false, 0 end
        main = hud
        if not valid(handler) then
            handler = pc:GetWorld().GameState:GetComponentByClass(resident(HANDLER))
        end
        if not valid(system) then
            system = resident("/Script/Engine.Default__SubsystemBlueprintLibrary")
                :GetGameInstanceSubsystem(pc, resident(SUBSYSTEM))
        end
        return valid(handler) and valid(system)
    end

    --- The player's own "show the HUD" setting, which the game's row follows.
    local function wanted()
        local ok, on = pcall(function()
            if not valid(settings) then
                settings = resident("/Script/Engine.Default__GameUserSettings"):GetGameUserSettings()
            end
            return settings.bHUDVisible
        end)
        return not (ok and on == false)
    end

    --- Each HUD poll in a match. `index` is the local player's absolute
    --- index, or nil while the row takes no medals: split screen, a player
    --- not seated yet, a finished match. `hide`: our HUD is hidden.
    function self.tick(pc, index, hide)
        local t = os.clock()
        prune(given, t)
        prune(handed, t)
        local ok, found = pcall(find, pc)
        if not (ok and found) then
            seat, open, room = nil, false, 0
            return
        end
        seat, known = index, index
        pcall(function()
            local i = pc.PlayerState.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
            if type(i) == "number" then known = i end
        end)
        hidden = hide or not wanted()
        if not open then return end
        local okRow, err = pcall(function()
            if hidden then return shutRow() end
            local names = #main.Firefight_Banner.ActiveBannerQueue
            if names > 0 then
                room = Native.ROOM_NAME + (names - 1) * Native.ROOM_NEXT
            elseif held() > 0 then
                room = Native.ROOM_ROW
            else
                shutRow()
            end
        end)
        if not okRow then
            open, room = false, 0
            deps.log("medals: the game's row: " .. tostring(err))
        end
    end

    --- Whether the player has no HUD: hidden, or off in their settings.
    function self.hidden()
        return hidden
    end

    --- How far the chat's lines are to stand above their place now.
    function self.room()
        return room
    end

    --- The game's own medals once they are in the row, one RegisterHook in a
    --- tick of its own (`budget`). The class is not loaded in the menu.
    function self.arm(budget)
        if armed or not seat or os.clock() < nextTry or not budget() then return end
        nextTry = os.clock() + 1
        armed = pcall(RegisterHook, HANDLER .. ":OnMedal_Event", function(_, medal)
            pcall(function()
                local m = medal:get()
                if seat == nil or m.EarningPlayerAbsoluteIndex ~= seat or held() <= before then return end
                before = held()
                count.given = count.given + 1
                given[#given + 1] = { row = string.lower(m.MedalName:ToString()), victim = victim, at = os.clock() }
            end)
        end)
        if armed then deps.log("medals: the game's own, in its row") end
    end

    --- From the incident hook, for every incident: whether the game may award
    --- a medal for this one. Its answer stands until the next incident or the
    --- next frame, so each one gets its own. Called with nothing for an
    --- incident the HUD drops. `body`: the victim's, for one with no index.
    function self.incident(name, cause, effect, body)
        if not (seat and armed) then return end
        pcall(function()
            local row = cause == seat and not hidden and name and deps.ours(name) and deps.row(name)
            local fallen = row and (type(effect) == "number" and effect >= 0 and effect or deps.bot(body))
            -- `show` had it first where the host's relay beat this copy. And
            -- the HUD can go between two polls.
            local allow = fallen and not take(handed, row, fallen) and valid(main) or false
            system.bMedalIncidentsEnabled = allow
            if allow then
                openRow()
                before, victim = held(), fallen
            end
        end)
    end

    --- Award `name` of player `who` over `fallen`: true when the game's row has
    --- it, given by the game or handed over now, or when there is no HUD to
    --- show it on. False leaves it to our own callout.
    function self.show(name, who, fallen)
        if seat == nil or who ~= seat then return false end
        if hidden then return true end
        local row = deps.row(name)
        if not row then return false end
        if take(given, row, fallen) then return true end
        local ok, taken = pcall(function()
            if not (valid(main) and valid(handler)) then return false end
            openRow()
            local had = held()
            handler:HandleMedal({ MedalName = FName(row), EarningPlayerAbsoluteIndex = known })
            return held() > had
        end)
        if ok and taken then
            count.handed = count.handed + 1
            handed[#handed + 1] = { row = row, victim = fallen, at = os.clock() }
            return true
        end
        if not refused[row] then
            refused[row] = true
            deps.log("medals: the game's row did not take " .. row .. (ok and "" or ": " .. tostring(taken)))
        end
        return false
    end

    --- A match starts or ends. The HUD goes with its world.
    function self.reset()
        if count.given + count.handed > 0 then
            deps.log(string.format("medals: %d awarded by the game, %d handed to its row", count.given, count.handed))
        end
        main, handler, seat, hidden, open, room = nil, nil, nil, false, false, 0
        given, handed, count, refused = {}, {}, { given = 0, handed = 0 }, {}
    end

    return self
end

return Native
