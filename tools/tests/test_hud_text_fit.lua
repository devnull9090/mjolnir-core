-- Real slot budgets from build_mjolnir_ui.py, with a mock Slate pre-pass.
-- Width intentionally follows the glyphs, not character or byte counts.
local Fit = dofile("mods/MJOLNIRHud/Scripts/text_fit.lua")
local checks = 0
local function eq(got, want)
    checks = checks + 1
    assert(got == want, ("check %d: %s ~= %s"):format(checks, tostring(got), tostring(want)))
end

FName = function(value) return value end
local function valid() return true end
local function block(size, value)
    local b = { IsValid = valid, Font = { Size = size }, value = value, calls = 0, Slot = { IsValid = valid } }
    function b:SetFont(spec) self.Font = spec end
    function b:SetClipping(mode) self.clipping = mode end
    function b:SetTextOverflowPolicy(mode) self.overflow = mode end
    function b:SetJustification(mode) self.justify = mode end
    function b.Slot:SetSize(spec) self.size = spec end
    function b:SetRenderTransformPivot(pivot) self.pivot = pivot end
    function b:SetRenderScale(scale) self.scale = scale end
    function b:GetText() return { ToString = function() return self.value end } end
    function b:ForceLayoutPrepass()
        self.calls = self.calls + 1
        local units = 0
        for _, code in utf8.codes(self.value) do
            units = units + (code == 73 and 0.3 or code > 255 and 1.2 or 0.9)
        end
        self.width = units * self.Font.Size
    end
    function b:GetDesiredSize() return { X = self.width or 0 } end
    return b
end
local icons = { font = function(name) return name end }
local function roles(...)
    local result = {}
    for _, key in ipairs({ ... }) do
        result[#result + 1] = { key, "Face", "Bold", 80, key == "Marker" or key == "Name" }
    end
    return result
end

local w = {
    Size = { IsValid = valid, WidthOverride = 1540 }, MarkerSizeH = { IsValid = valid, WidthOverride = 66 }, AvatarSizeH = { IsValid = valid, WidthOverride = 36 },
    BoardHint = block(17, string.rep("SELECCIONAR ", 7)), PlayerCount = block(17, "16 JUGADORES"),
    AssistsH = block(18, "ASISTENCIAS"), KillsH = block(18, "BAJAS"), ScoreH = block(18, "SCORE"),
    Title = block(44, string.rep("Á", 38)), Marker0 = block(16, "DEAD"), Name0 = block(26, string.rep("猫", 26)),
}
local board = Fit.board(w, icons, roles("BoardHint", "PlayerCount", "AssistsH", "KillsH", "ScoreH",
    "Title", "Marker", "Name"), 19)
board:standings(w, 1, true)
eq(w.BoardHint.Slot.size.SizeRule, 1)
eq(w.BoardHint.Slot.size.Value, 3)
eq(w.BoardHint.justify, 2)
eq(Fit.width(w.BoardHint) <= 1540 * 0.75 - 8, true)
eq(w.PlayerCount.Font.Size, 17)
eq(Fit.width(w.Title) <= 1540 - 82, true)
eq(w.Title.overflow, 3)
eq(w.Name0.value, string.rep("猫", 26))
eq(Fit.width(w.Name0) <= board.limits.NameH, true)
eq(w.Marker0.clipping, 1)
eq(board.limits.Marker0, 62)
eq(board.limits.AssistsH, 179)
eq(w.AssistsH.overflow, 1)
eq(w.KillsH.Font.Size, 18)
eq(w.ScoreH.Font.Size, 18)
w.ScoreH.value = string.rep("W", 14)
board:standings(w, 1, false)
eq(w.ScoreH.Font.Size < 18, true)
eq(Fit.width(w.ScoreH) <= board.limits.ScoreH, true)
local passes = w.ScoreH.calls
board:standings(w, 1, false)
eq(w.ScoreH.calls, passes) -- No measuring unchanged fields.
w.ScoreH.value = string.rep("I", 14)
w.Name0.value = "Blanco"
board:standings(w, 1, false)
eq(w.ScoreH.Font.Size, 18)
eq(w.Name0.Font.Size, 26)
w.Marker0.value = string.rep("MULTIJUGADOR", 5)
board:standings(w, 1, false)
eq(w.Marker0.Font.Size, 12)
eq(w.Marker0.overflow, 1)

local strip = {
    ScoreLeftSize = { IsValid = valid, WidthOverride = 224 }, ScoreMidSize = { IsValid = valid, WidthOverride = 128 },
    ScoreLeftValue = block(31, "20"), ScoreRightValue = block(31, "19"),
    ScoreLeftLabel = block(17, "TÚ"), ScoreRightLabel = block(17, "LÍDER AZUL"),
    ScoreTargetLine = block(16, "PUNTOS PARA GANAR 25"),
}
local feed = Fit.feed(strip, icons, roles("ScoreLeftLabel", "ScoreRightLabel"), 7)
feed:score(strip, false, 25)
eq(strip.ScoreLeftLabel.Font.Size, 17)
eq(strip.ScoreLeftLabel.Font.OutlineSettings.OutlineSize, 0)
local before = strip.ScoreRightLabel.Font.Size
feed:score(strip, true, 25)
eq(strip.ScoreRightLabel.Font.Size < before, true)
eq(strip.ScoreRightLabel.clipping, 1)
eq(strip.ScoreTargetLine.width * strip.ScoreTargetLine.scale.X <= 124, true)
eq(strip.ScoreTargetLine.scale.Y, strip.ScoreTargetLine.scale.X)
eq(strip.ScoreTargetLine.calls, 1)
strip.ScoreRightLabel.value = "AZUL"
strip.ScoreTargetLine.value = "A 5"
feed:score(strip, false, 5)
eq(strip.ScoreRightLabel.Font.Size, 17)
eq(strip.ScoreTargetLine.scale.X, 1)

-- Reused rows keep their left edge and restore split-screen magnification.
local row = block(22, string.rep("ANUNCIO ", 12))
Fit.group(row, 1070, 0, 1, 1.4)
eq(row.pivot.X, 0)
eq(row.pivot.Y, 1)
eq(row.width * row.scale.X <= 1070, true)
row.value = "DEMO"
Fit.group(row, 1070, 0, 1, 1.4)
eq(row.scale.X, 1.4)

-- Old packs with missing fields or no custom face still clip locally.
local old = { ScoreH = block(18, "PUNTOS") }
Fit.board(old, { font = function() end }, roles("ScoreH", "AssistsH"), 19):standings(old, 4, false)
eq(old.ScoreH.clipping, 1)
eq(old.ScoreH.overflow, 1)
eq(Fit.width({}), nil)
eq(Fit.width(nil), nil)
-- Invalid UE4SS handles can be truthy. A Lua error handler cannot
-- protect a native call on one, so record even attempted access.
local touched = 0
local missing = setmetatable({ IsValid = function() return false end }, { __index = function()
    touched = touched + 1
    error("native placeholder")
end })
eq(Fit.group(missing, 120, 0, 1), nil)
eq(Fit.slot(missing), nil)
eq(Fit.viewport(missing), nil)
local legacy = { Size = missing, ScoreH = missing, BoardHint = missing }
Fit.board(legacy, icons, roles("ScoreH", "BoardHint"), 19):standings(legacy, 3, false)
w.Name0 = missing
board:standings(w, 1, true)
eq(touched, 0)

-- Runtime-built labels use DPI-corrected viewport dimensions, excluding
-- the adjacent seat. A window resize changes the available space.
local pixels = 1600
local layout = { IsValid = valid, GetViewportSize = function() return { X = pixels } end,
    GetViewportScale = function() return 0.5 end }
StaticFindObject = function() return layout end
local pc = { IsValid = valid }
eq(Fit.viewport(pc), 2880)
eq(Fit.viewport(pc, { width = 0.5 }), 1440)
pixels = 1280
eq(Fit.viewport(pc, { width = 0.5 }), 1152)

-- The objective line is centered in one player's half of the screen.
local Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua")
Hill.fit, Hill.bounds = Fit, function() return { width = 0.5 } end
FText = function(s) return s end
local line = Hill.field("example")
line.widget = { IsValid = valid, SetVisibility = function() end }
line.text = block(22, "")
function line.text:SetText(value) self.value = value end
local caption = string.rep("CAPTURANDO ", 10)
line.ensureLine(pc)
line.say(caption)
eq(line.text.width * line.text.scale.X * 0.8 <= 1152.001, true)
line.say(caption)
eq(line.text.calls, 1)
pixels = 2560
line.ensureLine(pc)
line.say(caption)
eq(line.text.scale.X, 1)

print(("HUD text budgets, shrink, clipping and restoration: %d checks passed"):format(checks))
