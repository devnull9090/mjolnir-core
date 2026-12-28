-- MJOLNIR HUD: the map's name under the motion tracker (docs/multiplayer_hud.md).
--
-- The game has a line there for the place the player is in ("HANGAR FLOOR 2"),
-- which it reads from the scenario's named places. None of our maps has any, so
-- in our matches the game leaves the line empty, and the map's name goes there.
-- Only an empty line is filled: a place the game does name writes over it, and
-- once the player has left that place the name comes back.

local MapLine = {}

local function valid(o)
    local ok, v = pcall(function() return o:IsValid() end)
    return ok and v == true
end

-- The game's widget never cuts a text, it draws a long one smaller: 23
-- characters ("The Silent Cartographer") at about two thirds of the size, 35 at
-- less than half. A map's title on the hub can have 80.
local LONGEST = 28

local function cut(name)
    local chars = {}
    for ch in name:gmatch("[%z\1-\127\194-\244][\128-\191]*") do
        chars[#chars + 1] = ch
        if #chars > LONGEST then return table.concat(chars, "", 1, LONGEST - 1):gsub("[ \t-\r]+$", "") .. "…" end
    end
    return name
end

-- Remember only the address and style for each seat. The game can replace
-- its HUD on respawn or overwrite the map title with a named location.
local centered = {}

--- Once a second in a match, for each local player's controller. The game's
--- own widget makes the capitals, fits the text to the line and gives it the
--- HUD's colour. A new HUD (a respawn can bring one) starts with an empty line.
function MapLine.fill(pc, name, seat)
    seat = seat or 1
    pcall(function()
        local hud = pc.MyHUD
        local main = valid(hud) and hud.HudUserWidgetMain
        local tracker = valid(main) and main.MotionTracker
        if not (valid(tracker) and valid(tracker.LocationText)) then return end
        local label = tracker.LocationText
        local text = label:GetText():ToString()
        local prior = centered[seat]
        if prior and prior.address ~= label:GetAddress() then
            prior, centered[seat] = nil, nil
        end
        if text == "" then
            local title = cut(name)
            tracker:SetLocationName(FText(title))
            centered[seat] = { address = label:GetAddress(), title = title,
                alignment = prior and prior.alignment or label.Justification }
            label:SetJustification(1)
        elseif prior and text ~= prior.title then
            label:SetJustification(prior.alignment)
            centered[seat] = nil
        end
    end)
end

return MapLine
