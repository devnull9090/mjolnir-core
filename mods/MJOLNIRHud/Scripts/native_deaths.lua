-- MJOLNIR HUD: the game's own "KILLED BY" panel in our matches
-- (docs/firefight_hud.md).
--
-- In Firefight a player who dies sees who killed them, with what and how much
-- of the damage it was, and under it who did the most when that was someone
-- else. MJOLNIRLobby makes the simulation report a death in our matches too
-- (native/lobby/death_report_core.h), and the game takes the report to that
-- player's own screen, on a joined PC as well. Its HUD opens the panel only
-- where the mission is scored, which our matches never are: the hook here runs
-- after it and opens the panel with the game's own function.
--
-- The game writes a player's account name there, and for the AI its kind. Ours
-- get the name the kill feed has for the seat, where this PC knows the seat:
-- each player's, a lobby bot's on the host, which knows their bodies, and on a
-- joined PC the bot that killed, once the host's relay says who it was. The
-- game's word stays for the rest.
--
-- The game leaves the panel up for 8 seconds. Our players are back sooner, and
-- it lies over their grenade counter: it goes once they are.

local Native = {}

local HUD = "/Game/Blueprints/BP_MeteoriteHUD.BP_MeteoriteHUD_C"
local SPARTAN, SPARTAN_KIND = "BP_SpartansBipedActor_C", 5 -- EBlamCampaignMetagameBucketType

-- The panel stays this long (s) however soon the player is back.
Native.HOLD = 2
-- The game's report and the `death` incident of one death come within this
-- (s), in either order on a joined PC.
Native.WAIT = 2
-- The room the game leaves over and under the panel, on its own HUD: 1.5 of its
-- units are one of ours.
Native.FOOT = 200
-- How far the kill feed's lower edge is above the foot of our canvas, as a part
-- of its height (build_mjolnir_ui.py), and the gap it keeps over the panel.
Native.FEED, Native.GAP = 0.21, 10

local function valid(o)
    local ok, v = pcall(function() return o:IsValid() end)
    return ok and v == true
end

--- deps: log; view(hud), the match state of the player whose HUD this is, nil
--- outside a match under way; hidden(), whether that player has no HUD;
--- body(actor), the seat of the player or lobby bot whose body it is or was;
--- name(seat), as the kill feed has it, nil while that is not known.
function Native.new(deps)
    local self = {}
    local armed, nextTry, failed = false, 0, false

    --- The seat of an attacker. The game picks the player's state by the number
    --- of their seat, so that number is right even in the state of somebody else:
    --- after two players came back into each other's seats, the states still have
    --- the old numbers (Scripts/standings.lua). It finds no state for a bot, nor
    --- for a player whose state has no number, as the second one on this PC can
    --- (Scripts/split_hud.lua): their body tells.
    local function seatOf(attacker)
        local state, body = attacker.DamageOwnerPlayerState, attacker.DamageOwnerActor
        local seat
        if valid(state) then seat = state.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
        elseif valid(body) then seat = deps.body(body) end
        return type(seat) == "number" and seat >= 0 and seat or nil
    end

    --- A lobby bot of the Spartan kind has a Marine's mind, and the game goes by
    --- the mind: it would say "Marine" and show one. (A player it knows by their
    --- state.)
    local function kind(attacker)
        local body = attacker.DamageOwnerActor
        if valid(body) and body:GetClass():GetFName():ToString() == SPARTAN then
            attacker.BucketType = SPARTAN_KIND
        end
    end

    local function write(part, seat)
        local name = seat and deps.name(seat)
        if name then part.KilledByNameTextBlock:SetText(FText(name)) end
    end

    --- The game's report of a death, on the HUD of the player who died.
    local function open(hud, report)
        local view = deps.view(hud)
        if not view then return end
        local t = os.clock()
        local killer, early = seatOf(report.KilledBy), view.killer
        local panel = { at = t, unnamed = killer == nil }
        if early and t - early.at <= Native.WAIT then killer, panel.heard = killer or early.seat, true end
        view.killed, view.killer = panel, nil
        if deps.hidden() then return end
        -- The game's own choice for the second part: the first of the
        -- attackers with the most damage.
        local most, amount = nil, 0
        report.DamagedBy:ForEach(function(_, entry)
            local attacker = entry:get()
            local damage = attacker.BodyDamageInflicted + attacker.ShieldDamageInflicted
            if damage > 0 then kind(attacker) end
            if damage > amount then most, amount = seatOf(attacker), damage end
        end)
        kind(report.KilledBy)
        hud:ShowDeathInfoWidget(report)
        local shown = hud.DeathInfoWidget
        if not valid(shown) then return end
        write(shown.KilledByPanel, killer)
        write(shown.MostDamagePanel, most)
    end

    --- One RegisterHook in a tick of its own (`budget`). The HUD's class is not
    --- loaded in the menu.
    function self.arm(budget)
        if armed or os.clock() < nextTry or not budget() then return end
        nextTry = os.clock() + 1
        armed = pcall(RegisterHook, HUD .. ":OnUnitAttackerDeathEvent", function(hud, report)
            local ok, err = pcall(function() open(hud:get(), report:get()) end)
            if not ok and not failed then
                failed = true
                deps.log("deaths: the game's panel: " .. tostring(err))
            end
        end)
        if armed then deps.log("deaths: the game's own panel") end
    end

    --- A `death` of this view's player, as the tallies take it, with the seat
    --- of who did it: the name of a killer that the report could not tell. It
    --- is kept for the report where it comes first.
    function self.heard(view, seat)
        if type(seat) ~= "number" or seat < 0 then return end
        local t, panel = os.clock(), view.killed
        if panel and t - panel.at <= Native.WAIT then
            if panel.unnamed then panel.seat = seat end
            if not panel.heard then
                panel.heard = true
                return
            end
        end
        view.killer = { seat = seat, at = t }
    end

    --- How far the kill feed has to go up for the panel, in our own units, on a
    --- canvas `tall` units high. The panel's size is the game's: it follows the
    --- player's text size, is larger in split screen, and 0 until its first
    --- layout.
    local function room(shown, tall)
        local top = (shown:GetDesiredSize().Y - Native.FOOT) / 1.5
        return math.max(0, math.ceil(top + Native.GAP - Native.FEED * tall))
    end

    --- Each HUD poll, for a player on this PC and their view of the match:
    --- writes a name that came after the panel, closes the panel (`shut`: at
    --- once), and says how far their kill feed has to go up meanwhile (`tall`:
    --- the height of our canvas).
    function self.tick(pc, view, shut, tall)
        local panel = view.killed
        if not panel then return 0 end
        local t = os.clock()
        local ok, up = pcall(function()
            local hud = pc.MyHUD
            local main = valid(hud) and hud.HudUserWidgetMain
            if not (valid(main) and main.DeathRecapHost:GetChildrenCount() > 0) then return nil end
            local shown = hud.DeathInfoWidget
            if not valid(shown) then return nil end
            write(shown.KilledByPanel, panel.seat)
            panel.seat = nil
            -- Back from this death, not from the one before.
            local back = not view.dead and view.diedAt and view.diedAt > panel.at - Native.WAIT
                and t - panel.at >= Native.HOLD
            if (back or shut or deps.hidden()) and not panel.closed then
                panel.closed = true
                shown:OnTimeout()
            end
            return room(shown, tall)
        end)
        if ok and up then return up end
        if t - panel.at > Native.WAIT then view.killed = nil end
        return 0
    end

    return self
end

return Native
