-- Draw inside WBP_MainMenu's existing Overlay. The menu owns every child:
-- the game stacks, animates, hides and destroys the panel with its parent.
-- CU5's menu works in 3840x2160 design units. Its bottom bar is 160 high.
-- Keep the panel independent of MainButtonContainer (including its order).
local View = {}
View.__index = View
local VISIBLE, COLLAPSED, PASS, CHILDREN = 0, 1, 3, 4
local LEFT, RIGHT, UP, DOWN = 0, 1, 2, 3
local WIDTH, HEIGHT = 936, 130
local HEADER = { R = 0.012, G = 0.043, B = 0.068, A = 0.96 }
local BODY = { R = 0.004, G = 0.017, B = 0.028, A = 0.94 }
local PRIMARY = { R = 0.016, G = 0.079, B = 0.118, A = 0.97 }
local RULE = { R = 0.034, G = 0.115, B = 0.153, A = 0.96 }
local CYAN = { R = 0.24, G = 0.81, B = 0.95, A = 1 }
local TEXT = { R = 0.79, G = 0.94, B = 1, A = 1 }
local WARN = { R = 1, G = 0.78, B = 0.35, A = 1 }

local function widget(view, class)
    local cls = view.classes[class]
    if not cls then
        cls = StaticFindObject("/Script/UMG." .. class)
        view.classes[class] = cls
    end
    local w = StaticConstructObject(cls, view.menu.WidgetTree)
    assert(view.ui.valid(w), "Cannot build " .. class)
    return w
end

local function padding(x, y)
    return { Left = x, Top = y, Right = x, Bottom = y }
end

local function box(view, color)
    local b = widget(view, "Border")
    b:SetPadding(padding(0, 0))
    b:SetBrushColor(color)
    b:SetVisibility(CHILDREN)
    return b
end

local function text(view, size, color, spacing)
    local t = widget(view, "TextBlock")
    t:SetVisibility(PASS)
    t:SetColorAndOpacity({ SpecifiedColor = color, ColorUseRule = 0 })
    local font = view.ui.polish.font("Oxanium")
    if view.ui.valid(font) then
        t:SetFont({ FontObject = font, TypefaceFontName = FName("Medium"), Size = size,
            LetterSpacing = spacing, SkewAmount = 0, OutlineSettings = { OutlineSize = 0 } })
    else
        local f = t.Font
        f.Size = size
        t:SetFont(f)
    end
    return t
end

local function caption(view, overlay, align, size, color, spacing)
    local t = text(view, size, color, spacing)
    local slot = overlay:AddChildToOverlay(t)
    slot:SetPadding(padding(88, 0))
    if align == 1 then
        -- Keep the right column clear even for a wide third-party label.
        t:SetClipping(1)
        t:SetTextOverflowPolicy(1)
        slot:SetHorizontalAlignment(0)
    else
        slot:SetHorizontalAlignment(align)
    end
    slot:SetVerticalAlignment(2)
    return t
end

-- Tiny line glyphs drawn in design units, independent of the installed
-- font's Unicode coverage and of which runtime UI pack is mounted.
local frame = { { 0, 0, 56, 4 }, { 0, 36, 56, 4 }, { 0, 4, 4, 32 }, { 52, 4, 4, 32 } }
local glyphs = {
    split = { frame[1], frame[2], frame[3], frame[4], { 4, 18, 48, 4 } },
    theater = { frame[1], frame[2], frame[3], frame[4], { 12, 4, 4, 32 }, { 40, 4, 4, 32 } },
    settings = { { 0, 1, 56, 4 }, { 0, 18, 56, 4 }, { 0, 35, 56, 4 },
        { 10, -3, 9, 12 }, { 37, 14, 9, 12 }, { 17, 31, 9, 12 } },
    mod = { { 4, 0, 19, 16 }, { 31, 0, 19, 16 }, { 4, 24, 19, 16 }, { 31, 24, 19, 16 } },
}

local function makeGlyph(view, layer)
    local canvas = widget(view, "CanvasPanel")
    local outer = layer:AddChildToOverlay(canvas)
    outer:SetPadding({ Left = 88, Top = 45, Right = 0, Bottom = 0 })
    canvas:SetVisibility(PASS)
    local strokes = {}
    for i = 1, 6 do
        local part = box(view, CYAN)
        strokes[i] = { part = part, slot = canvas:AddChildToCanvas(part) }
    end
    return function(id)
        local glyph = glyphs[id] or (id:sub(1, 4) == "mod:" and glyphs.mod)
        canvas:SetVisibility(glyph and PASS or COLLAPSED)
        if not glyph then return end
        for i, stroke in ipairs(strokes) do
            local xy = glyph[i]
            stroke.part:SetVisibility(xy and PASS or COLLAPSED)
            if xy then
                stroke.slot:SetPosition({ X = xy[1], Y = xy[2] })
                stroke.slot:SetSize({ X = xy[3], Y = xy[4] })
            end
        end
        return true
    end
end

local function addRow(view, index, b)
    local row = widget(view, "SizeBox")
    row:SetWidthOverride(WIDTH)
    row:SetHeightOverride(HEIGHT)
    local bg = box(view, BODY)
    local layer = widget(view, "Overlay")
    row:SetContent(bg)
    bg:SetContent(layer)
    -- The actual CommonButton covers the entire row. Its focus bracket,
    -- hover animation, sounds and accept handling are all the game's.
    layer:AddChildToOverlay(b.widget)
    local label = caption(view, layer, 1, index == 1 and 32 or 33, index == 1 and CYAN or TEXT, 110)
    local value = caption(view, layer, 3, 29, CYAN, 55)
    local slot = view.list:AddChildToVerticalBox(row)
    slot:SetPadding({ Left = 0, Right = 0, Top = 2, Bottom = 0 })
    row:SetVisibility(COLLAPSED)
    view.rows[index] = { box = row, bg = bg, b = b, label = label, value = value,
        glyph = index > 1 and index <= 5 and makeGlyph(view, layer) or nil }
end

-- Follow the same local player's active input device as the native footer.
-- CommonInput is optional on older builds. The menu still works without it.
local function inputFor(menu)
    local library = StaticFindObject("/Script/Engine.Default__SubsystemBlueprintLibrary")
    return library:GetLocalPlayerSubSystemFromPlayerController(menu:GetOwningPlayer(),
        StaticFindObject("/Script/CommonInput.CommonInputSubsystem"))
end

function View.new(ui, menu, activate)
    local root = menu.WidgetTree.RootWidget
    assert(ui.valid(root) and root:GetClass():GetFName():ToString() == "Overlay", "unexpected main menu overlay")
    local view = setmetatable({ ui = ui, menu = menu, rows = {}, classes = {} }, View)
    local ok, input = pcall(inputFor, menu)
    if ok and ui.valid(input) then view.input = input end
    view.panel = box(view, RULE)
    view.list = widget(view, "VerticalBox")
    view.list:SetVisibility(CHILDREN)
    view.panel:SetContent(view.list)
    local edge = widget(view, "SizeBox")
    edge:SetHeightOverride(4)
    edge:SetContent(box(view, CYAN))
    view.list:AddChildToVerticalBox(edge)
    -- Header, four entries and one page switch. Never allocate widgets
    -- during navigation, including when a mod registers during play.
    local specs = {}
    for i = 1, 6 do
        specs[i] = { label = "MJOLNIR " .. i, onClick = function() activate(view, i) end }
    end
    local buttons, why = ui.buttons(menu, specs)
    assert(buttons, why)
    for i, b in ipairs(buttons) do addRow(view, i, b) end
    view.note = box(view, BODY)
    view.message = text(view, 29, WARN, 20)
    view.message.WrapTextAt = WIDTH - 112
    view.note:SetContent(view.message)
    view.note:SetPadding(padding(56, 24))
    view.note:SetVisibility(COLLAPSED)
    view.list:AddChildToVerticalBox(view.note)
    local slot = root:AddChildToOverlay(view.panel)
    slot:SetHorizontalAlignment(3)
    slot:SetVerticalAlignment(3)
    slot:SetPadding({ Left = 0, Right = 216, Top = 0, Bottom = 232 })
    for _, row in ipairs(view.rows) do
        ui.label(row.b, "")
        row.b.widget:SetVisibility(VISIBLE)
    end
    return view
end

function View:release()
    for _, row in ipairs(self.rows) do self.ui.forgetButton(row.b) end
end

function View:show(visible)
    self.panel:SetVisibility(visible and CHILDREN or COLLAPSED)
end

function View:valid()
    if not self.ui.valid(self.menu) or not self.ui.valid(self.panel) then return false end
    local parent = self.panel:GetParent()
    return self.ui.valid(parent) and self.ui.addressOf(parent) == self.ui.addressOf(self.menu.WidgetTree.RootWidget)
end

function View:focus(index)
    local row = self.rows[index]
    if row and row.id then row.b.widget:SetFocus() end
end

function View:hasFocus()
    return self.panel:HasFocusedDescendants()
end

function View:gamepad()
    if not self.input or not self.ui.valid(self.input) then return false end
    local ok, device = pcall(function() return self.input:GetCurrentInputType() end)
    if not ok then self.input = nil end
    return device == 1
end

function View:remember()
    local b = self.menu.MainButtonContainer:GetSelectedButton()
    -- Without chunk 985 the injected Multiplayer button can hold real
    -- keyboard / pad focus while the native button group reports no selection.
    local mp = self.multiplayer
    if self.ui.valid(mp) and mp:HasAnyUserFocus() then b = mp end
    if self.ui.valid(b) and self.ui.addressOf(b) ~= self.ui.addressOf(self.previous) then
        self.previous = b
        for _, row in ipairs(self.rows) do row.b.widget:SetNavigationRuleExplicit(LEFT, b) end
    end
end

function View:restore()
    local b = self.previous
    if self.ui.valid(b) and b:IsVisible() and b:GetIsEnabled() then
        b:SetFocus()
    else
        self.menu.MainButtonContainer:SetInitialFocus(true)
    end
end

local function put(t, s)
    t:SetText(FText(s))
end

-- Use the normal main-menu focus group on the left. Upper entries still
-- navigate right into the fireteam. A hidden row is never a focus target.
function View:draw(rows, note, start, multiplayer, history)
    local changed = self.count ~= #rows or self.start ~= start
        or self.ui.addressOf(self.multiplayer) ~= self.ui.addressOf(multiplayer)
    local focused
    for i, row in ipairs(self.rows) do
        local spec = rows[i]
        local button = row.b.widget
        if row.id and button:HasAnyUserFocus() then focused = row.id end
        if spec then
            if row.labelText ~= spec.label then
                row.labelText = spec.label
                put(row.label, spec.label)
            end
            if row.valueText ~= spec.value then
                row.valueText = spec.value
                put(row.value, spec.value or "")
            end
            if row.id ~= spec.id then
                row.bg:SetBrushColor(i == 1 and HEADER or spec.primary and PRIMARY or BODY)
                local glyph = row.glyph and row.glyph(spec.id)
                row.label.Slot:SetPadding({ Left = glyph and 174 or 88, Top = 0, Right = 166, Bottom = 0 })
                row.box:SetVisibility(CHILDREN)
                changed = true
            end
            row.id = spec.id
        elseif row.id then
            row.box:SetVisibility(COLLAPSED)
            row.id = nil
            changed = true
        end
    end
    -- Share the non-interactive footer. A notice always takes precedence.
    if note ~= self.noteText or history ~= self.history then
        self.noteText, self.history = note, history
        if note or history then
            self.message:SetColorAndOpacity({ SpecifiedColor = note and WARN or TEXT, ColorUseRule = 0 })
            put(self.message, note or history)
        end
        self.note:SetVisibility((note or history) and PASS or COLLAPSED)
    end
    if not changed then return end
    self.count, self.start, self.multiplayer = #rows, start, multiplayer
    local nextFocus
    for i, spec in ipairs(rows) do
        local b = self.rows[i].b.widget
        b:SetNavigationRuleExplicit(UP, self.rows[i == 1 and #rows or i - 1].b.widget)
        b:SetNavigationRuleExplicit(DOWN, self.rows[i == #rows and 1 or i + 1].b.widget)
        if spec.id == focused then nextFocus = i end
    end
    local target = self.rows[start].b.widget
    local fire = self.menu.SurvivalButton
    if self.ui.valid(fire) then fire:SetNavigationRuleExplicit(RIGHT, target) end
    if self.ui.valid(multiplayer) then multiplayer:SetNavigationRuleExplicit(RIGHT, target) end
    if focused then self:focus(nextFocus or start) end
end

return View
