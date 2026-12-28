-- Controller text entry for desktop builds without a platform keyboard.
-- Keep normal UMG edit boxes as the source of truth so typing, paste,
-- filtering, validation and chat moderation follow the same paths.
local Keyboard = {}
Keyboard.__index = Keyboard
local L = rawget(_G, "MJOLNIRLocale") or dofile((debug.getinfo(1, "S").source:sub(2):gsub("[^/\\]+$", "Locale.lua"))).english()
-- Keep accented letters available to players typing in both languages.
-- A language pack can supply a different row of ten Unicode characters.
local ROWS = { "1234567890", "qwertyuiop", "asdfghjkl/", "zxcvbnm.,?", "-_:'!@#+&=" }
local WIDTH = 10
local function extraRow()
    local extra = {}
    for ch in L("common.keyboard_extra", "áéíóúüñ¿¡%"):gmatch("[^\128-\191][\128-\191]*") do
        extra[#extra + 1] = ch
    end
    return extra
end
local IDLE = { R = .032, G = .105, B = .155, A = 1 }
local SELECTED = { R = .12, G = .44, B = .62, A = 1 }
local TEXT = { SpecifiedColor = { R = .90, G = .97, B = 1, A = 1 }, ColorUseRule = 0 }

function Keyboard.new(makeAnchor)
    return setmetatable({ row = 2, col = 1, caps = false, panels = {}, makeAnchor = makeAnchor, extra = extraRow() }, Keyboard)
end

function Keyboard:letter(row, col)
    row, col = row or self.row, col or self.col
    local c = ROWS[row] and ROWS[row]:sub(col, col) or self.extra[col] or " "
    return self.caps and L.upper(c) or c
end

-- Returns a replacement string or a named action, never both. No repeat
-- on insert, delete or submit. Erase one UTF-8 character, not one byte.
function Keyboard:edit(input, value, maxBytes)
    if input:padPressed("b") then return nil, "cancel" end
    if input:padPressed("rb") then return nil, "done" end
    if input:padPressed("lb") then return nil, "complete" end
    if input:padPressed("x") then return (value:gsub("[^\128-\191][\128-\191]*$", "")) end
    if input:padPressed("ls") then self.caps = not self.caps end
    local move = input.move
    if move and input:padDown(move) then
        if move == "up" then self.row = (self.row - 2) % (#ROWS + 1) + 1
        elseif move == "down" then self.row = self.row % (#ROWS + 1) + 1
        elseif move == "left" then self.col = (self.col - 2) % WIDTH + 1
        else self.col = self.col % WIDTH + 1 end
        self:paint()
        return
    end
    self:paint()
    if #value < maxBytes then
        if input:padPressed("y") then return value .. " " end
        if input:padPressed("a") then
            local letter = self:letter()
            if #value + #letter <= maxBytes then return value .. letter end
        end
    end
end

-- The cooked screens all have a 2560x1440 Root. Build once inside that
-- canvas and update only the two changed cells when the highlight moves.
local function build(screen)
    local tree = screen.WidgetTree
    local classes = {}
    local function make(name)
        classes[name] = classes[name] or StaticFindObject("/Script/UMG." .. name)
        return StaticConstructObject(classes[name], tree)
    end
    local function place(panel, w, x, y, width, height)
        local slot = panel:AddChildToCanvas(w)
        slot:SetPosition({ X = x, Y = y })
        slot:SetSize({ X = width, Y = height })
        return slot
    end
    local function text(size)
        local t = make("TextBlock")
        local font = t.Font
        font.Size = size
        t:SetFont(font)
        t:SetJustification(1)
        t:SetColorAndOpacity(TEXT)
        return t
    end
    local frame = make("Border")
    frame:SetVisibility(1)
    frame:SetBrushColor({ R = .003, G = .014, B = .027, A = .98 })
    frame:SetPadding({ Left = 0, Top = 0, Right = 0, Bottom = 0 })
    local canvas = make("CanvasPanel")
    frame:SetContent(canvas)
    local cells = {}
    for i = 1, (#ROWS + 1) * WIDTH do
        local box, label = make("Border"), text(29)
        box:SetBrushColor(IDLE)
        box:SetContent(label)
        box:SetVerticalAlignment(2)
        place(canvas, box, 24 + (i - 1) % WIDTH * 115, 22 + math.floor((i - 1) / WIDTH) * 76, 109, 70)
        cells[i] = { box = box, label = label }
    end
    local hint = text(18)
    place(canvas, hint, 12, 492, 1168, 46)
    local slot = place(screen.Root, frame, 684, 804, 1192, 540)
    slot:SetZOrder(110)
    return { screen = screen, frame = frame, slot = slot, cells = cells, hint = hint }
end

function Keyboard:paint()
    local panel = self.panel
    if not panel then return end
    if self.caps ~= panel.lastCaps then
        for i, cell in ipairs(panel.cells) do
            local col = (i - 1) % WIDTH + 1
            cell.label:SetText(FText(self:letter(math.floor((i - 1) / WIDTH) + 1, col)))
        end
        panel.lastCaps = self.caps
    end
    local index = (self.row - 1) * WIDTH + self.col
    if index == panel.painted then return end
    if panel.painted then panel.cells[panel.painted].box:SetBrushColor(IDLE) end
    panel.cells[index].box:SetBrushColor(SELECTED)
    panel.painted = index
end

function Keyboard:show(screen, chat, above)
    if self.panel and self.panel.screen == screen and self.visible and self.panel.frame:IsValid() then return end
    -- A lobby can remain mounted while the player searches other
    -- screens. Reuse its grid on return and forget destroyed screens.
    self:hide()
    for id, old in pairs(self.panels) do
        if not old.screen:IsValid() or not old.frame:IsValid() then self.panels[id] = nil end
    end
    local id = screen:GetAddress()
    local panel = self.panels[id] or build(screen)
    self.panels[id], self.panel = panel, panel
    -- The report box sits below center. Keep its last lines visible.
    -- Search, join codes and chat sit above the lower keyboard position.
    panel.slot:SetPosition({ X = 684, Y = above and 64 or 804 })
    if panel.language ~= L.language then
        self.extra, panel.language, panel.lastCaps = extraRow(), L.language, nil
    end
    panel.hint:SetText(FText(chat
        and L("common.keyboard_chat", "A  TYPE     X  ERASE     Y  SPACE     LS  CAPS     LB  COMPLETE     RB  SEND     B  CANCEL")
        or L("common.keyboard_edit", "A  TYPE     X  ERASE     Y  SPACE     LS  CAPS     RB  DONE     B  BACK     ENTER  KEYBOARD")))
    self:paint()
    panel.frame:SetVisibility(3)
    self.visible = true
    if not chat then
        panel.anchor = panel.anchor or self.makeAnchor(screen)
        panel.anchor:SetVisibility(0)
        panel.anchor:SetFocus()
    end
end

function Keyboard:hide()
    local panel = self.panel
    if panel then
        if panel.frame:IsValid() then panel.frame:SetVisibility(1) end
        if panel.anchor and panel.anchor:IsValid() then panel.anchor:SetVisibility(1) end
    end
    self.visible, self.panel = false, nil
end

return Keyboard
