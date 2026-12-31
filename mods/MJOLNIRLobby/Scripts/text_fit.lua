-- Layout budgets are Slate units, after padding, in build_mjolnir_ui.py's
-- 2560 x 1440 design. Its outer ScaleBox fits this canvas to the viewport.
-- Measure with the active face and tracking. Never count bytes or change a
-- player's text to make a button fit. Only scale down, uniformly, and keep
-- the existing left, centre or right anchor (and the button's hit target).
local M = {}

local function measure(w, axis)
    return w:GetDesiredSize()[axis]
end

local function fit(w, limit, pivot, vertical)
    local size = measure(w, vertical and "Y" or "X")
    if size <= 0 or limit <= 0 then return end
    local scale = math.min(1, limit / size)
    if math.abs(w.RenderTransform.Scale.X - scale) < 0.0001 then return end
    w:SetRenderTransformPivot({ X = pivot or 0, Y = vertical and 0 or 0.5 })
    w:SetRenderScale({ X = scale, Y = scale })
end

-- Changing a slot invalidates layout. Leave the shipped auto/fill settings
-- alone unless the row needs to shrink or is returning to normal.
local function size(w, rule, value)
    local slot = w.Slot
    if slot.Size.SizeRule == rule and (rule == 0 or math.abs(slot.Size.Value - value) < 0.0001) then return end
    slot:SetSize({ SizeRule = rule, Value = value })
end

-- Private codes replace the caption when revealed. When masked, reserve the
-- exact width of the dots first. Allocate a share of the remaining space to
-- BOTH localized labels, so right-justified COPY cannot cover JOIN CODE.
local function share(s, valid)
    if not (valid(s.ShareCaption) and valid(s.ShareAction) and valid(s.ShareShow)
        and valid(s.ShareMask) and valid(s.ShareValue)) then return end
    local function width(w)
        return w:GetVisibility() == 1 and 0 or measure(w, "X")
    end
    local cap, action = s.ShareCaption, s.ShareAction
    local left, right = width(cap), width(action)
    if right <= 0 then return end
    local space = 412 - (width(s.ShareShow) > 0 and 78 or 0)
        - width(s.ShareMask) - width(s.ShareValue) - (left > 0 and 16 or 0)
    if space <= 0 then return end
    local overflow = left > 0 and left + right > space
    size(cap, overflow and 1 or 0, left / (left + right))
    size(action, 1, overflow and right / (left + right) or 1)
    local scale = math.min(1, space / (left + right))
    if left > 0 then fit(cap, left * scale, 0) end
    fit(action, right * scale, 1)
end

-- A fill label and its auto-sized value must share a single row. Giving the
-- label a fixed percentage would waste space on short numeric values.
local function setting(s, i, valid)
    local key = "Row" .. i
    local label, value = s[key .. "Label"], s[key .. "Value"]
    if not (valid(label) and valid(value) and valid(s[key .. "Prev"]) and valid(s[key .. "Next"])) then return end
    local space = 960 - measure(s[key .. "Prev"], "X") - measure(s[key .. "Next"], "X")
        - 12 - 48 - 24 -- side gaps, button insets, separation
    local a, b = measure(label, "X"), measure(value, "X")
    if a + b <= 0 or space <= 0 then return end
    local scale = math.min(1, space / (a + b))
    size(value, scale < 1 and 1 or 0, b / math.max(1, a))
    fit(label, a * scale, 0)
    fit(value, b * scale, 1)
end

-- A vote count can appear after the tile is first drawn. The emblem is
-- optional. Keep their actual space clear, then fit the map and mode to
-- the rest of the 432-unit cover. Older list-style votes have no mode.
local function voteTile(s, i, valid)
    local mode = s["VoteMode" .. i]
    if not valid(mode) then return end
    local function width(w)
        if not valid(w) or w:GetVisibility() == 1 then return 0 end
        return measure(w, "X")
    end
    local space = 432 - 30 - 10 - 6 - width(s["VoteCount" .. i]) -- band, count gap, gutter
    local emblem = width(s["VoteEmblemSize" .. i])
    if emblem > 0 then space = space - emblem - 14 end
    local label = s["Vote" .. i .. "Label"]
    if valid(label) then fit(label, space, 0) end
    fit(mode, space, 0)

    -- PLAY AGAIN and YOUR VOTE are overlaid at opposite corners.
    local tag, mine = s["VoteTag" .. i], s["VoteMine" .. i]
    local a, b = width(tag), width(mine)
    if a + b > 0 then
        local scale = math.min(1, (432 - 24 - 10) / (a + b))
        if a > 0 then fit(tag, a * scale, 0) end
        if b > 0 then fit(mine, b * scale, 1) end
    end
end

-- Older UI packages lack individual controls. A missing optional field
-- should never prevent the rest of a screen from adapting.
function M.apply(s, kind, valid)
    valid = valid or function(w) return w ~= nil end
    local function fields(names, limit, pivot, vertical)
        for key in names:gmatch("%S+") do
            pcall(function()
                local w = s[key]
                if valid(w) then fit(w, limit, pivot, vertical) end
            end)
        end
    end
    if kind == "profile" then
        fields("PlayerCardProfileLabel PlayerCardReportLabel PlayerCardCloseLabel", 252, 0.5)
        fields("PlayerCardVoiceLabel", 856, 0.5)
        fields("PlayerCardKickLabel PlayerCardBanLabel", 392, 0.5)
        fields("PlayerCardKicker PlayerCardStatsKicker PlayerCardStatsNote", 880)
        fields("PlayerCardStatus", 916)
        return
    elseif kind == "report" then
        fields("ReportKicker ReasonKicker DetailKicker ReportActions", 1176)
        return
    end

    fields("Title Subtitle", kind == "lobby" and 1600 or 1840)
    fields("Watermark", 1000, 1)
    fields("FooterBarRow", 1220)
    if kind == "lobby" then
        -- 470 less padding, border and hover glide. The secondary buttons'
        -- tracked semi-bold face can paint about 10% wider than its desired
        -- width at lower resolutions. Leave space for that difference.
        fields("StartLabel", 386)
        fields("InviteLabel ListingLabel ChangeMapLabel GameTypeLabel GameSettingsLabel"
            .. " FindGamesLabel TheaterLabel BackLabel", 350)
        fields("MaxPlayersInner", 250)
        pcall(share, s, valid)
        fields("PlayersHeading FFAHeading RedHeading BlueHeading UnassignedHeading", 600)
        fields("MapTileHead ModeTileHead", 366)
        fields("Card", 844, 0.5, true)
        fields("Roster", 844, 1, true)
    elseif kind == "settings" then
        fields("ModeLine", 2140)
        fields("Page0Label Page1Label Page2Label Page3Label Page4Label ResetLabel BackLabel", 276)
        fields("HelpTitle HelpValue", 694)
        for i = 0, 11 do pcall(setting, s, i, valid) end
        fields("Help", 882, 0, true)
    elseif kind == "mapselect" then
        fields("Filters ListCount", 676)
        fields("Actions", 1440)
        fields("ModeName ModeFormat", 524)
    elseif kind == "gametype" then
        fields("Actions", 1340)
    elseif kind == "findgames" then
        fields("Filters", 1512)
        fields("InfoMapLabel InfoTypeLabel InfoPlayersLabel InfoPingLabel InfoRegionLabel InfoVersionLabel", 180)
        fields("InfoMapValue InfoTypeValue InfoPlayersValue InfoPingValue InfoRegionValue InfoVersionValue", 446)
        fields("GameKicker GameHost", 422)
        fields("JoinLabel", 552, 0.5)
        fields("QuickJoinLabel RefreshLabel BackLabel", 166, 0.5)
        -- The title and compatibility warnings wrap. Reserve the footer,
        -- which begins at .884 of the 1440 design, and a 16-unit gutter.
        fields("Details", 875, 1, true)
    elseif kind == "postgame" then
        fields("ResultsKicker Summary Tabs MineKicker MineNote", 1156)
        -- The three podium cards have 18 units of padding on each side,
        -- with a separate portrait and gap in the first row.
        fields("PodPlace0 PodPlace1 PodPlace2", 262)
        fields("PodLine0 PodLine1 PodLine2 PodScore0 PodScore1 PodScore2", 336)
        for i = 0, 3 do
            fields("Best" .. i .. "Label Best" .. i .. "Value", 272)
            pcall(voteTile, s, i, valid)
        end
        -- After the marker and portrait, 1.5/12.5 of the table width is
        -- about 122 per stat. Leave each heading some room on both sides.
        fields("NameH", 384)
        fields("ScoreH KillsH AssistsH DeathsH MedalsH", 104, 0.5)
        fields("VoteKicker VoteTimer VoteTally", 776)
        fields("Results", 968, 0, true)
        fields("Vote", 968, 1, true)
    elseif kind == "download" then
        fields("InfoAuthorLabel InfoRatingLabel InfoDownloadsLabel InfoSizeLabel InfoVersionLabel InfoModesLabel", 208)
        fields("InfoAuthorValue InfoRatingValue InfoDownloadsValue InfoSizeValue InfoVersionValue InfoModesValue", 768)
        fields("Actions", 992)
        fields("Card", 896, 0, true)
    elseif kind == "theater" then
        fields("PlayFilmLabel", 756, 0.5)
        fields("DetailActions", 838)
    end
end

-- Coalesce the many label writes in a paint. SetText does not immediately
-- change GetDesiredSize. On first paint or a language change, wrapped text
-- settles only after Slate assigns its real width and lays out a second
-- time. Recheck once in those cases, without polling stable screens.
function M.new(valid, schedule)
    local pending, settling = {}, {}
    local function queue(jobs, screen, kind, delay)
        local queued = jobs[kind]
        jobs[kind] = screen
        if queued then return end
        local function afterLayout()
            local current = jobs[kind]
            jobs[kind] = nil
            if valid(current) then M.apply(current, kind, valid) end
        end
        if not schedule or not pcall(schedule, delay, afterLayout) then afterLayout() end
    end
    return function(screen, kind, refresh)
        if not kind or not valid(screen) then return end
        queue(pending, screen, kind, 32)
        if schedule and (refresh or settling[kind]) then queue(settling, screen, kind, 160) end
    end
end

return M
