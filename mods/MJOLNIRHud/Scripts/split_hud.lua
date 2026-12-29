-- One match and one tally, with independent widgets, animations and respawns.
-- Look up the controller afresh. The frontend's controllers do not survive
-- server travel, and in CU5 the guest can have a new LocalPlayer as well.
local Split = {}
local nativeHud = {}
local unhushed = {} -- those of them that hush() has yet to see to

-- Reuse the flag marker's HUD creation notification. No object-array
-- searches in a match. The newest two may arrive before the first tick.
function Split.remember(widget)
    nativeHud[2], nativeHud[1] = nativeHud[1], widget
    unhushed[2], unhushed[1] = unhushed[1], widget
end

-- When the game itself ends a match, its HUD writes VICTORY or DEFEAT over
-- the picture. It has no word for a draw and its own idea of the score, so
-- the podium could say another thing a second later. The game shows and hides
-- that widget by its visibility; nothing of the game's sets its opacity. Every
-- poll of a match calls this: a respawn can bring a new HUD.
function Split.hush()
    for i = 1, 2 do
        local hud = unhushed[i]
        if hud then
            local there = hud:IsValid()
            -- On the screen it has its parts.
            local ready = there and hud:IsInViewport()
            if ready or not there then unhushed[i] = nil end
            if ready then hud.WBP_MatchOutro:SetRenderOpacity(0) end
        end
    end
end

-- CU5 scales each player's native HUD to half size. In a side-by-side
-- viewport the translation is also halved, moving the reticle down and
-- right and putting ammo off-screen. Correct only that exact transform.
-- Never accumulate an offset or overwrite another HUD mod's layout.
function Split.align(root, width, height)
    local t = root.RenderTransform
    if t.Scale.X ~= 0.5 or t.Scale.Y ~= 0.5 then return end
    local offset = t.Translation
    if math.abs(offset.X + width / 8) < 1 and math.abs(offset.Y + height / 4) < 1 then
        root:SetRenderTranslation({ X = -width / 4, Y = -height / 2 })
    end
end

local function fitNative(pc, vertical)
    local layout = (Split.resident or StaticFindObject)("/Script/UMG.Default__WidgetLayoutLibrary")
    local size = layout:GetViewportSize(pc)
    if size.X <= 0 or size.Y <= 0 then return end
    if vertical then
        local scale = layout:GetViewportScale(pc)
        if scale > 0 then
            for _, hud in ipairs(nativeHud) do
                if hud:IsValid() and hud:IsInViewport() then
                    Split.align(hud.WidgetTree.RootWidget, size.X / scale, size.Y / scale)
                end
            end
        end
    end
    return size.X / size.Y * (vertical and 0.5 or 2)
end

--- The height of our canvas in a view of this aspect ratio: 2560 x 1440, with
--- the longer axis extended to fill the view.
function Split.height(aspect) return math.max(1440, 2560 / aspect) end

-- Called on the existing roster refresh, including when the window is
-- resized or the engine replaces a HUD after respawning.
function Split.fit(view, pc, first)
    local aspect = fitNative(pc, view.vertical)
    if not aspect or view.aspect == aspect then return end
    -- The design canvas normally letterboxes into a 16:9 rectangle.
    -- Extend its longer axis so the score stays at the foot of each view.
    for _, widget in ipairs({ first, view.widget }) do
        if widget:IsValid() and widget.Design and widget.Design:IsValid() then
            widget.Design:SetWidthOverride(math.max(2560, 1440 * aspect))
            widget.Design:SetHeightOverride(Split.height(aspect))
        end
    end
    if first and view.widget then view.aspect = aspect end
end

local function second(engine)
    local players = engine.GameViewport.GameInstance.LocalPlayers
    if #players == 2 and players[1].ControllerId == 0 and players[2].ControllerId == 1 then
        return players[2]
    end
end

function Split.bounds(vertical, guest)
    local start = guest and 0.5 or 0
    if vertical then return { x = start, y = 0, width = 0.5, height = 1 } end
    return { x = 0, y = start, width = 1, height = 0.5 }
end

local function layoutOf(engine)
    local ok, guest = pcall(second, engine)
    if not ok or not guest then return end
    local maps = (Split.resident or StaticFindObject)("/Script/EngineSettings.Default__GameMapsSettings")
    if not maps or not maps:IsValid() or not maps.bUseSplitscreen then return end
    return maps.TwoPlayerSplitscreenLayout == 1
end

-- Native CU5 Firefight has no LevelLoader match. Its two HUDs need the
-- same reticle correction without adding a classic feed or scoreboard.
function Split.firefight(engine, pc, code)
    if code and code:match("^SUR_") and layoutOf(engine) then fitNative(pc, true) end
end

function Split.new(engine, rows, anim)
    local vertical = layoutOf(engine)
    if vertical == nil then return end
    return {
        vertical = vertical, feed = rows.new(), anim = anim.new(),
        bounds = { [0] = Split.bounds(vertical, false), [1] = Split.bounds(vertical, true) },
    }
end

function Split.controller(engine)
    local ok, pc = pcall(function()
        local guest = second(engine)
        local controller = guest and guest.PlayerController
        if controller and controller:IsValid() and controller:IsLocalController() then return controller end
    end)
    if ok then return pc end
end

-- BlamAbsolutePlayerIndex can stay -1 for the *entire* match for the
-- second local controller. The simulation supplies the seat by local user.
-- Never assign a remote state or assume that controller ID == score index.
function Split.resolve(view, pc, roster, primary, limit)
    if not pc then return end
    local ps = pc.PlayerState
    if not ps or not ps:IsValid() then return end
    local address = ps:GetAddress()
    if not address or address == 0 then return end
    if view.address ~= address or view.index == nil then
        local index = ps.BlamPlayerStateComponent.BlamAbsolutePlayerIndex
        local function valid(i)
            return type(i) == "number" and i % 1 == 0 and i >= 0 and i < limit and i ~= primary
        end
        if not valid(index) then
            index = nil
            local snapshot = roster.read()
            for i, seat in pairs(snapshot and snapshot.seats or {}) do
                if seat.here and seat.user == 1 and valid(i) then
                    if index then return end
                    index = i
                end
            end
        end
        view.address, view.index = address, index
    end
    return address
end

-- The cooked HUD's outer scale box fits the viewport. Bound that box to
-- the player's half, including on resize. AddToPlayerScreen double-offsets
-- the second view on CU5. The board itself stays shared over both views.
function Split.place(view, widget, guest, rows, feed)
    local box = view.bounds[guest and 1 or 0]
    widget:SetAnchorsInViewport({
        Minimum = { X = box.x, Y = box.y },
        Maximum = { X = box.x + box.width, Y = box.y + box.height },
    })
    view.aspect = nil
    widget.MatchScore:SetRenderTransformPivot({ X = 0.5, Y = 1 })
    widget.MatchScore:SetRenderScale({ X = 1.7, Y = 1.7 })
    if not (widget.RespawnBox and widget.RespawnBox:IsValid()) then return end
    widget.RespawnBox:SetRenderScale({ X = 1.6, Y = 1.6 })
    feed.scale = 1.4
    for i = 0, rows.ROWS - 1 do
        local edge = widget["FeedEdge" .. i]
        edge:SetRenderTransformPivot({ X = 0, Y = 1 })
        edge:SetRenderScale({ X = feed.scale, Y = feed.scale })
    end
end

function Split.view(match, primary, index)
    if index == primary then return match end
    if index ~= nil and match.second and index == match.second.index then return match.second end
end

-- Rows own their paint state, including deferred icon loads. Only the
-- immutable content is shared. A personal AI incident belongs to P1.
function Split.push(rows, match, row, t, nameColor)
    if match.second and not row.personal then
        local copy = {}
        for key, value in pairs(row) do copy[key] = value end
        -- Each player sees their own name in gold in free-for-all. Team
        -- colours stay the same, but the rim still follows the local seat.
        if row.leadIndex then
            local viewer = match.second.index
            copy.you = viewer ~= nil and (row.leadIndex == viewer or row.tailIndex == viewer)
            copy.leadColor = nameColor(row.leadIndex, viewer)
            if row.tailIndex then
                copy.tailColor = nameColor(row.tailIndex, viewer)
                copy.accent = copy.leadColor
            end
        end
        if row.multiPlayer then row.mirror = copy end
        rows.push(match.second.feed, copy, t)
    end
    rows.push(match.feed, row, t)
end

return Split
