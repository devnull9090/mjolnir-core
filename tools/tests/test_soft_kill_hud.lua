-- Run from repository root via Lua 5.4 or Python + lupa:
--   python -c "from lupa import LuaRuntime; LuaRuntime(encoding=None).execute(open('tools/tests/test_soft_kill_hud.lua','rb').read())"
local SoftKill = dofile("mods/MJOLNIRHud/Scripts/soft_kill.lua")

local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

-- Pure format & color threshold helpers
eq(SoftKill.format(8.4), "RETURN TO BATTLEFIELD  8.4", "format 8.4s")
eq(SoftKill.format(-2.0), "RETURN TO BATTLEFIELD  0.0", "negative clamps to 0.0")
local amber = SoftKill.color(4.0)
assert(amber.R == 1.0 and amber.G > 0.5 and amber.B < 0.3, "amber tint above 3.0s")
local red = SoftKill.color(3.0)
assert(red.R == 1.0 and red.G < 0.3 and red.B < 0.3, "urgent red tint at <= 3.0s")

-- Idle ticks create zero UMG widgets; active ticks lazily create one widget, update text/color only on change,
-- collapse on clear/hudHidden, and gracefully no-op when DLL is absent.
local dsVal = 0
local buildCount, textSets, colorSets, visCalls = 0, 0, 0, {}
local lastTextVal, lastColorVal
local pixels, measured, zoom = 1000, 0
StaticFindObject = function() return {
    IsValid = function() return true end,
    GetViewportSize = function() return { X = pixels } end,
    GetViewportScale = function() return 0.5 end,
} end
local mockApi = {
    fit = dofile("mods/MJOLNIRHud/Scripts/text_fit.lua"),
    toFText = function(s) return { __ftext = s } end,
    build = function(_)
        buildCount = buildCount + 1
        local w = {
            IsValid = function() return true end,
            SetVisibility = function(_, v) visCalls[#visCalls + 1] = v end,
        }
        local t = {
            IsValid = function() return true end,
            SetText = function(_, v) textSets = textSets + 1; lastTextVal = v.__ftext end,
            SetRenderScale = function(_, v) zoom = v.X end,
            SetRenderTransformPivot = function() end,
            ForceLayoutPrepass = function() measured = measured + 1 end,
            GetDesiredSize = function() return { X = 3600 } end,
            SetColorAndOpacity = function(_, c) colorSets = colorSets + 1; lastColorVal = c.SpecifiedColor end,
        }
        return w, t
    end,
}
local mockPc = { IsValid = function() return true end }

local banner = SoftKill.new("mjolnir_lobby.dll", function(_, sym)
    eq(sym, "mjolnir_spatial_soft_kill", "requested export symbol")
    return function() return dsVal end
end, function() end, mockApi)

eq(banner.tick(mockPc, false), false, "idle returns false")
eq(buildCount, 0, "idle creates zero widgets")

dsVal = 84
eq(banner.tick(mockPc, false), true, "active countdown shows banner")
eq(buildCount, 1, "creates one widget on first active tick")
eq(lastTextVal, "RETURN TO BATTLEFIELD  8.4", "renders 8.4s banner text")
eq(textSets, 1, "one text update")
eq(colorSets, 1, "one color update")
eq(visCalls[#visCalls], SoftKill.VISIBLE_NO_HIT_TEST, "shows non-hit-test visible")
assert(lastColorVal.G > 0.5, "amber color at 8.4s")

-- Duplicate same decisecond triggers no redundant SetText/SetColorAndOpacity
eq(banner.tick(mockPc, false), true)
eq(textSets, 1, "unchanged text skipped")
eq(colorSets, 1, "unchanged urgency color skipped")
eq(measured, 1, "no second measurement for the same warning")
eq(zoom, 0.5)
pixels = 2000
eq(banner.tick(mockPc, false), true)
eq(zoom, 1, "refit on resize without rewriting the countdown")
eq(textSets, 1)

-- Crossing <= 3.0s flips to crimson
dsVal = 25
eq(banner.tick(mockPc, false), true)
eq(lastTextVal, "RETURN TO BATTLEFIELD  2.5", "updates text at 2.5s")
eq(textSets, 2, "second text update")
eq(colorSets, 2, "updates color to crimson at <= 3.0s")
assert(lastColorVal.G < 0.3, "crimson color at 2.5s")

-- Returning inside playspace collapses widget without recreating
dsVal = 0
eq(banner.tick(mockPc, false), false, "returning to playspace hides banner")
eq(visCalls[#visCalls], SoftKill.COLLAPSED, "collapses via ESlateVisibility.Collapsed")
eq(buildCount, 1, "still only one widget constructed")

-- Re-entering countdown when HUD hidden stays collapsed
dsVal = 50
eq(banner.tick(mockPc, true), false, "hudHidden suppresses banner")
eq(banner.tick(mockPc, false), true, "hud visible re-shows banner")
eq(lastTextVal, "RETURN TO BATTLEFIELD  5.0", "resumed text updated")
banner.hide()
eq(visCalls[#visCalls], SoftKill.COLLAPSED, "explicit hide collapses widget")

-- Missing DLL logs once and falls back gracefully
local logs = {}
local missing = SoftKill.new("missing.dll", function() return nil, "not found" end, function(m) logs[#logs + 1] = m end, mockApi)
eq(missing.poll(), nil, "missing dll returns nil")
eq(missing.tick(mockPc, false), false, "missing dll tick returns false")
eq(#logs, 1, "missing dll warning logged once")

-- Verify main.lua declares Log before constructing SoftKillBanner
local mf = assert(io.open("mods/MJOLNIRHud/Scripts/main.lua", "rb"))
local mainSrc = mf:read("*a")
mf:close()
local logPos = assert(mainSrc:find("local function Log(", 1, true), "main.lua defines Log")
local skPos = assert(mainSrc:find("local SoftKillBanner", 1, true), "main.lua defines SoftKillBanner")
assert(skPos > logPos, "SoftKillBanner must be initialized after Log")

print("test_soft_kill_hud: ok")
