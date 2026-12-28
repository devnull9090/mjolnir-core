-- Run from the repository root with lua5.4. Widths use the UMG design canvas.
local Fit = dofile("mods/MJOLNIRLobby/Scripts/text_fit.lua")
local checks = 0
local function eq(actual, expected)
    checks = checks + 1
    if type(expected) == "number" and type(actual) == "number" and math.abs(actual - expected) < 0.001 then return end
    assert(actual == expected, tostring(actual) .. " ~= " .. tostring(expected))
end

local function widget(x, y)
    return {
        RenderTransform = { Scale = { X = 1, Y = 1 } }, width = x, height = y or 44, writes = 0,
        GetDesiredSize = function(w) return { X = w.width, Y = w.height } end,
        SetRenderScale = function(w, v) w.RenderTransform.Scale = v; w.writes = w.writes + 1 end,
        SetRenderTransformPivot = function(w, v) w.pivot = v end,
        GetVisibility = function(w) return w.visibility or 0 end,
        Slot = {
            Size = { SizeRule = 0, Value = 1 },
            SetSize = function(slot, v) slot.Size = v end,
        },
    }
end
local function width(w) return w.width * w.RenderTransform.Scale.X end

-- Real measurements for INVITAR / 2 JUGADORES, max players, then a longer
-- translation and a narrower label with the same character count.
local s = {
    InviteLabel = widget(420.2), MaxPlayersInner = widget(294.4),
    StartLabel = widget(340), MenuSize = widget(470),
    ShareCaption = widget(300), ShareAction = widget(190), ShareShow = widget(78),
    ShareMask = widget(82), ShareValue = widget(182),
}
s.ShareValue.visibility = 1
Fit.apply(s, "lobby")
eq(width(s.InviteLabel), 350)
eq(width(s.MaxPlayersInner), 250)
eq(s.InviteLabel.pivot.X, 0)
eq(s.StartLabel.writes, 0)
eq(s.MenuSize.writes, 0)
eq(width(s.ShareCaption) + width(s.ShareAction) + 82 + 16, 334)
eq(s.ShareCaption.Slot.Size.SizeRule, 1)
eq(s.ShareCaption.Slot.Size.Value + s.ShareAction.Slot.Size.Value, 1)
eq(s.ShareAction.pivot.X, 1)
s.InviteLabel.width = 672
Fit.apply(s, "lobby")
eq(width(s.InviteLabel), 350)
Fit.apply(s, "lobby")
eq(s.InviteLabel.writes, 2)
s.InviteLabel.width = 180
s.ShareCaption.visibility, s.ShareMask.visibility, s.ShareValue.visibility = 1, 1, 0
Fit.apply(s, "lobby")
eq(width(s.InviteLabel), 180)
eq(width(s.ShareAction) + 182, 334)
eq(s.ShareCaption.Slot.Size.SizeRule, 0)
eq(s.ShareValue.writes, 0)
s.ShareCaption.width, s.ShareAction.width = 104, 99
s.ShareCaption.visibility, s.ShareValue.visibility = 0, 1
Fit.apply(s, "lobby")
eq(width(s.ShareCaption), 104)
eq(width(s.ShareAction), 99)

-- A settings value can exceed its share regardless of the label's length.
s = { Row0Prev = widget(64), Row0Next = widget(64), Row0Label = widget(365), Row0Value = widget(540),
    Page4Label = widget(432) }
Fit.apply(s, "settings")
eq(width(s.Row0Label) + width(s.Row0Value), 960 - 128 - 12 - 48 - 24)
eq(s.Row0Value.Slot.Size.SizeRule, 1)
eq(width(s.Page4Label), 276)
s.Row0Value.width = 39
Fit.apply(s, "settings")
eq(s.Row0Value.Slot.Size.SizeRule, 0)
eq(width(s.Row0Label), 365)
eq(width(s.Row0Value), 39)

-- A wrapped server name and two compatibility warnings, measured live.
s = { Details = widget(704, 1115.6), Filters = widget(1844), QuickJoinLabel = widget(199.4) }
Fit.apply(s, "findgames")
eq(s.Details.RenderTransform.Scale.Y * s.Details.height, 875)
eq(s.Details.pivot.X, 1)
eq(s.Details.pivot.Y, 0)
eq(width(s.Filters), 1512)
eq(width(s.QuickJoinLabel), 166)
s.Details.height = 810
Fit.apply(s, "findgames")
eq(s.Details.RenderTransform.Scale.X, 1)

-- A locale switch or a newer paint replaces a pending job. Retired screens
-- and fields absent from older packages stay untouched.
local callbacks = {}
local reflow = Fit.new(function(screen) return screen and not screen.retired end,
    function(_, callback) callbacks[#callbacks + 1] = callback end)
local first = { Vote = widget(964, 1250) }
local nextScreen = { Vote = widget(964, 1250), Results = widget(1224, 1300), Tabs = widget(1300),
    DeathsH = widget(111), MedalsH = widget(127) }
reflow(first, "postgame")
reflow(nextScreen, "postgame")
reflow(nextScreen, "postgame")
eq(#callbacks, 1)
eq(nextScreen.Vote.writes, 0)
callbacks[1]()
eq(first.Vote.writes, 0)
eq(nextScreen.Vote.pivot.X, 1)
eq(nextScreen.Results.pivot.X, 0)
eq(nextScreen.Vote.RenderTransform.Scale.Y * 1250, 968)
eq(width(nextScreen.DeathsH), 104)
eq(width(nextScreen.MedalsH), 104)
eq(nextScreen.MedalsH.pivot.X, 0.5)
local cards = {
    PodLine0 = widget(459), PodPlace1 = widget(340), PodScore2 = widget(208),
    Best2Label = widget(322), Vote0Label = widget(400), VoteMode0 = widget(350),
    VoteEmblemSize0 = widget(54), VoteCount0 = widget(52),
    VoteTag0 = widget(258), VoteMine0 = widget(194),
}
Fit.apply(cards, "postgame")
eq(width(cards.PodLine0), 336)
eq(width(cards.PodPlace1), 262)
eq(width(cards.PodScore2), 208)
eq(width(cards.Best2Label), 272)
eq(width(cards.Vote0Label), 266)
eq(width(cards.VoteMode0), 266)
eq(width(cards.VoteTag0) + width(cards.VoteMine0), 398)
eq(cards.VoteMine0.pivot.X, 1)
cards.VoteCount0.width, cards.VoteMine0.visibility = 0, 1
Fit.apply(cards, "postgame")
eq(width(cards.VoteMode0), 318)
eq(width(cards.VoteTag0), 258)
cards.VoteEmblemSize0.visibility = 1
Fit.apply(cards, "postgame")
eq(width(cards.VoteMode0), 350)
eq(width(cards.Vote0Label), 386)
local download = { InfoModesValue = widget(812), InfoModesLabel = widget(238), Card = widget(2264, 925) }
Fit.apply(download, "download")
eq(width(download.InfoModesValue), 768)
eq(width(download.InfoModesLabel), 208)
eq(download.Card.RenderTransform.Scale.Y * 925, 896)
eq(width(nextScreen.Tabs), 1156)
reflow(first, "postgame")
first.retired = true
callbacks[2]()
eq(first.Vote.writes, 0)
local missing = { retired = true, GetDesiredSize = function() first.readMissing = true end }
reflow({ Title = missing, Page0Label = missing, Row0Label = missing, Row0Value = missing }, "settings")
callbacks[3]()
eq(first.readMissing, nil)
-- At 4:3 a long two-line vote heading adds a line only after the initial
-- layout pass. Correct the panel height even if the clock is the only update.
local wrapped = { Vote = widget(964, 987), PodLine0 = widget(586) }
reflow(wrapped, "postgame", true)
reflow(wrapped, "postgame", true)
reflow(wrapped, "postgame")
eq(#callbacks, 5)
callbacks[4]()
eq(wrapped.Vote.RenderTransform.Scale.Y * 987, 968)
wrapped.Vote.height, wrapped.PodLine0.width = 1067, 555
callbacks[5]()
eq(wrapped.Vote.RenderTransform.Scale.Y * 1067, 968)
eq(width(wrapped.PodLine0), 336)
eq(#callbacks, 5)
reflow(wrapped, "postgame", true)
callbacks[6]()
wrapped.retired, wrapped.Vote.height = true, 1200
callbacks[7]()
eq(wrapped.Vote.RenderTransform.Scale.Y * 1067, 968)
print("Menu text fitting: " .. checks .. " checks passed")
