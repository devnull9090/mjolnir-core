-- MJOLNIR HUD: the game's motion tracker owns its place line. Fill it with
-- the imported label under this local player, or the map title in a gap.
-- Only replace a blank or a value this module wrote to the same widget.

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

local query
local seats = {}

function MapLine.bind(dll, loadlib)
    if loadlib then query = loadlib(dll, "mjolnir_location") end
end

function MapLine.reset()
    seats = {}
end

local function fill(pc, state, place)
    local hud = pc.MyHUD
    local main = valid(hud) and hud.HudUserWidgetMain
    local tracker = valid(main) and main.MotionTracker
    if not (valid(tracker) and valid(tracker.LocationText)) then return end
    local label = tracker.LocationText
    local address = label:GetAddress()
    if state.address ~= address then
        state.address, state.written, state.alignment = address, nil, label.Justification
    end
    local text = label:GetText():ToString()
    if text ~= "" and text ~= state.written then
        if state.written then label:SetJustification(state.alignment) end
        state.written = nil
        return
    end
    local wanted = place or state.title
    if text ~= wanted then
        tracker:SetLocationName(FText(wanted))
        state.written = wanted
    end
    -- A place uses the game's alignment. Only the map title is centered.
    local alignment = place and state.alignment or 1
    if label.Justification ~= alignment then label:SetJustification(alignment) end
end

--- A cheap native roster query on HUD ticks for maps with places. On other
--- maps keep the old one-second cadence. Only visit the widget on a change
--- or that same slow refresh (e.g. the game replaced the HUD on respawn).
function MapLine.tick(pc, match, seat, language, refresh)
    if not pc then seats[seat] = nil; return end
    local state = seats[seat]
    if not state then
        state = { title = cut(match.title ~= "" and match.title or match.code), code = match.code:upper() }
        seats[seat] = state
        refresh = true
    end
    if not refresh and not state.active then return end
    local place
    if query then
        local ok, value, active = pcall(query, state.code, seat - 1, language == "es-419")
        state.active = ok and active == true
        if state.active and type(value) == "string" and value ~= "" then place = value end
    end
    if refresh or state.place ~= place then
        state.place = place
        pcall(fill, pc, state, place)
    end
end

return MapLine
