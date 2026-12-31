-- Sizes in the 2560 x 1440 HUD canvas from build_mjolnir_ui.py. The outer
-- ScaleBox already handles resolution, aspect ratio and each split viewport.
-- Slate knows the actual glyph advances, including fallback glyphs and
-- tracking. Cached geometry can be zero in the first frame after a change.
local Fit = {}
Fit.__index = Fit

-- UE4SS returns a truthy placeholder for some missing UMG fields.
-- Check the handle before looking up properties or calling native methods.
local function valid(widget) return widget and widget:IsValid() end

local function measure(widget)
    if not valid(widget) then return end
    widget:ForceLayoutPrepass()
    local size = widget:GetDesiredSize()
    return size.X, size.Y
end

local function dimensions(widget)
    local ok, width, height = pcall(measure, widget)
    if ok and type(width) == "number" and width > 0 and width < math.huge then return width, height end
end

function Fit.width(widget)
    local width = dimensions(widget)
    return width
end

-- For an auto-sized row, keep all its pieces together and shrink about
-- its anchor. Always start at the normal scale when a row gets reused.
function Fit.scale(widget, budget, normal, heightBudget)
    local width, height = dimensions(widget)
    if not width then return end
    local scale = math.min(normal or 1, budget / width)
    if heightBudget and type(height) == "number" and height > 0 and height < math.huge then
        scale = math.min(scale, heightBudget / height)
    end
    return scale
end

function Fit.group(widget, budget, x, y, normal, heightBudget)
    local scale = Fit.scale(widget, budget, normal, heightBudget)
    if not scale then return end
    pcall(function()
        widget:SetRenderTransformPivot({ X = x, Y = y })
        widget:SetRenderScale({ X = scale, Y = scale })
    end)
    return scale
end

-- Tactical-map captions are left-aligned, each in a fixed CanvasPanelSlot.
-- Read the slot from the mounted pack so its map and legend always agree.
function Fit.slot(widget)
    local ok, width = pcall(function()
        if valid(widget) and valid(widget.Slot) then return widget.Slot:GetSize().X end
    end)
    if ok and type(width) == "number" and width > 4 then
        return Fit.group(widget, width - 4, 0, 0.5)
    end
end

-- Runtime-built objective lines and countdowns sit directly in the
-- viewport, outside the cooked HUD's 2560 x 1440 ScaleBox.
local layout
local function screen(pc)
    if not valid(pc) then return end
    if not valid(layout) then
        layout = StaticFindObject("/Script/UMG.Default__WidgetLayoutLibrary")
        if not valid(layout) then return end
    end
    local pixels = layout:GetViewportSize(pc).X
    local scale = layout:GetViewportScale(pc)
    if pixels > 0 and scale > 0 then return pixels / scale end
end

function Fit.viewport(pc, bounds)
    local ok, width = pcall(screen, pc)
    if ok and width then return width * 0.9 * (bounds and bounds.width or 1) end
end

local function widthOf(w, name, fallback)
    local ok, size = pcall(function()
        local box = w[name]
        if valid(box) then return box.WidthOverride end
    end)
    return ok and type(size) == "number" and size > 0 and size or fallback
end

-- Fixed columns need a change of font size, not a render transform:
-- Slate ellipsizes a TextBlock against its layout *before* painting it.
local function style(self, w, key, role, font, native, shadow)
    local block = w[key]
    if not valid(block) then return end
    local size = block.Font.Size
    if type(size) ~= "number" or size <= 0 then return end
    local spec = native and Fit.type.spec(native, size, role[4]) or
        { FontObject = font, TypefaceFontName = FName(role[3]), Size = size,
            LetterSpacing = role[4], SkewAmount = 0, OutlineSettings = { OutlineSize = 0 } }
    block:SetFont(spec)
    if self.limits[key] then self.fields[key] = { base = size, spec = spec } end
    if shadow then Fit.type.shadow(block, shadow, size) end
    if native and role[8] then
        local paint = Fit.type.get(role[8])
        if paint then
            -- SetColorAndOpacity takes an FSlateColor. Pass plain channels,
            -- never a borrowed UScriptStruct as a nested Lua field.
            local c = paint.object.Color
            block:SetColorAndOpacity({ SpecifiedColor = { R = c.R, G = c.G, B = c.B, A = 1 }, ColorUseRule = 0 })
        end
    end
end

local function setup(w, icons, roles, count, limits)
    local self = setmetatable({ limits = limits, fields = {} }, Fit)
    local fonts = {}
    for _, role in ipairs(roles) do
        local name, family, rows = role[1], role[2], role[5]
        local native = Fit.type and role[6] and Fit.type.get(role[6])
        local shadow = Fit.type and role[7] and Fit.type.get(role[7]) or native
        if not native and fonts[family] == nil then fonts[family] = icons.font(family) or false end
        if native or fonts[family] then
            for i = 0, (rows and count or 1) - 1 do
                local key = rows and name .. i or name
                pcall(style, self, w, key, role, fonts[family], native, shadow)
            end
        end
    end
    -- Older containers may lack a field or use the stock face. Keep the
    -- clipping boundary local to the column even if resizing is unavailable.
    for key in pairs(limits) do
        pcall(function()
            local block = w[key]
            if not valid(block) then return end
            block:SetClipping(1) -- ClipToBounds
            block:SetTextOverflowPolicy(key == "Title" and 3 or 1) -- middle / end
        end)
    end
    return self
end

local function resize(field, w, key, budget)
    local block = w[key]
    if not valid(block) then return end
    local value = block:GetText():ToString()
    if value == field.value and budget == field.budget then return end
    local spec = field.spec
    if spec.Size ~= field.base then
        spec.Size = field.base
        block:SetFont(spec)
    end
    if value ~= "" then
        local width = Fit.width(block)
        if not width then return end
        if width > budget then
            -- Leave a little room for pixel rounding. Stop at a readable size
            -- and let local ellipsis handle exceptionally long names.
            local minimum = math.max(12, math.ceil(field.base * 0.65))
            spec.Size = math.min(field.base, math.max(minimum, math.floor(field.base * budget * 0.96 / width)))
            block:SetFont(spec)
        end
    end
    field.value, field.budget = value, budget
end

function Fit:label(w, key, budget)
    local field = self.fields[key]
    if field then pcall(resize, field, w, key, budget or self.limits[key]) end
end

function Fit.board(w, icons, roles, rows)
    local width = widthOf(w, "Size", 1540)
    local marker = widthOf(w, "MarkerSizeH", 66)
    local avatar = widthOf(w, "AvatarSizeH", 36)
    -- Header and rows each have 32 units of inset, plus a 14-unit gap
    -- after the avatar. Name gets 5 shares and each statistic gets 1.5.
    local share = (width - 32 - marker - avatar - 14) / (5 + 4 * 1.5)
    local stat = math.floor(share * 1.5) - 10
    local limits = {
        NameH = math.floor(share * 5) - 10, ScoreH = stat, KillsH = stat, AssistsH = stat, DeathsH = stat,
        BoardLabel = width, Title = width, Subtitle = width,
        PlayerCount = width / 4 - 8, BoardHint = width * 3 / 4 - 8,
    }
    for i = 0, rows - 1 do
        limits["Marker" .. i] = marker - 4
        limits["Name" .. i] = limits.NameH
    end
    -- The count's existing Fill slot and this one share the footer.
    -- An auto-width controller hint could otherwise push the count out.
    pcall(function()
        if not (valid(w.BoardHint) and valid(w.BoardHint.Slot)) then return end
        w.BoardHint:SetJustification(2) -- right
        w.BoardHint.Slot:SetSize({ Value = 3, SizeRule = 1 }) -- Fill
    end)
    return setup(w, icons, roles, rows, limits)
end

function Fit:standings(w, count, final)
    -- BoardPin.face reserves 64 + 18 for the winner's portrait.
    self:label(w, "Title", self.limits.Title - (final and 82 or 0))
    for _, key in ipairs({ "BoardLabel", "Subtitle", "NameH", "ScoreH", "KillsH", "AssistsH", "DeathsH", "PlayerCount", "BoardHint" }) do
        self:label(w, key)
    end
    for i = 0, count - 1 do
        self:label(w, "Marker" .. i)
        self:label(w, "Name" .. i)
    end
end

function Fit.feed(w, icons, roles, rows)
    local limits = {
        ScoreLeftLabel = widthOf(w, "ScoreLeftSize", 224),
        ScoreRightLabel = widthOf(w, "ScoreRightSize", 224),
    }
    local self = setup(w, icons, roles, rows, limits)
    self.mid = widthOf(w, "ScoreMidSize", 128)
    return self
end

function Fit:score(w, avatar, goal)
    for _, side in ipairs({ "Left", "Right" }) do
        local key = "Score" .. side .. "Label"
        local digits = Fit.width(w["Score" .. side .. "Value"])
        if digits then
            -- 6 + 10 padding, 36 + 10 portrait, and half of the 35%
            -- score pop on each side of the digits.
            local portrait = side == "Right" and avatar and 46 or 0
            self:label(w, key, self.limits[key] - 16 - portrait - digits * 1.175)
        end
    end
    if self.goal ~= goal and Fit.group(w.ScoreTargetLine, self.mid - 4, 0.5, 0.5) then self.goal = goal end
end

return Fit
