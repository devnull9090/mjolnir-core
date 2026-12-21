-- MJOLNIR Forge: shared Halo Campaign Evolved visual theme, adaptive
-- Xbox/KB+M button glyph system, native Wwise UI audio player, and
-- pooled UMG widget builder helpers.
--
-- Pure data + glyph + audio logic works under stock Lua 5.4 (headless tests);
-- UMG widget builders run on the UE5 game thread without any cooked-pak
-- dependency (widgets are collapsed on hide, never removed from viewport).

local Theme = {}

Theme.COLLAPSED = 1
Theme.VISIBLE_NO_HIT_TEST = 3

--------------------------------------------------------------------------------
-- Halo VISR Military-Glass Color Palette
--------------------------------------------------------------------------------

Theme.C = {
    -- Surfaces
    cardBg         = { R = 0.022, G = 0.044, B = 0.076, A = 0.92 },
    cardBgDeep     = { R = 0.014, G = 0.028, B = 0.052, A = 0.95 },
    cardBorder     = { R = 0.34,  G = 0.76,  B = 0.96,  A = 0.42 },
    headerBg       = { R = 0.045, G = 0.095, B = 0.155, A = 0.90 },
    footerBg       = { R = 0.014, G = 0.030, B = 0.054, A = 0.92 },
    divider        = { R = 0.32,  G = 0.68,  B = 0.88,  A = 0.24 },

    -- Accents
    accent         = { R = 0.42,  G = 0.84,  B = 1.00,  A = 1.00 },
    accentSoft     = { R = 0.26,  G = 0.72,  B = 0.95,  A = 0.22 },
    accentBorder   = { R = 0.46,  G = 0.86,  B = 1.00,  A = 0.88 },
    good           = { R = 0.32,  G = 0.88,  B = 0.52,  A = 1.00 },
    goodSoft       = { R = 0.20,  G = 0.72,  B = 0.40,  A = 0.26 },
    gold           = { R = 1.00,  G = 0.76,  B = 0.26,  A = 1.00 },
    amberSoft      = { R = 0.95,  G = 0.56,  B = 0.12,  A = 0.28 },
    amberBorder    = { R = 1.00,  G = 0.74,  B = 0.24,  A = 0.95 },
    danger         = { R = 0.96,  G = 0.32,  B = 0.30,  A = 1.00 },
    dangerSoft     = { R = 0.88,  G = 0.22,  B = 0.22,  A = 0.26 },

    -- Row & tab states
    rowIdle        = { R = 0.00,  G = 0.00,  B = 0.00,  A = 0.00 },
    rowAlt         = { R = 0.06,  G = 0.11,  B = 0.18,  A = 0.25 },
    rowActive      = { R = 0.24,  G = 0.68,  B = 0.94,  A = 0.26 },
    rowActiveEdge  = { R = 0.45,  G = 0.86,  B = 1.00,  A = 0.85 },
    tabIdleBg      = { R = 0.05,  G = 0.10,  B = 0.16,  A = 0.78 },
    tabIdleBorder  = { R = 0.26,  G = 0.48,  B = 0.64,  A = 0.32 },
    tabActiveBg    = { R = 0.22,  G = 0.68,  B = 0.94,  A = 0.34 },
    tabActiveEdge  = { R = 0.46,  G = 0.88,  B = 1.00,  A = 0.96 },

    -- Pills & tracks
    pillOffBg      = { R = 0.10,  G = 0.16,  B = 0.24,  A = 0.92 },
    pillOffBorder  = { R = 0.32,  G = 0.46,  B = 0.58,  A = 0.45 },
    pillOnBg       = { R = 0.18,  G = 0.68,  B = 0.42,  A = 0.92 },
    pillOnBorder   = { R = 0.42,  G = 0.95,  B = 0.62,  A = 0.92 },
    trackBg        = { R = 0.07,  G = 0.13,  B = 0.20,  A = 0.96 },
    trackBorder    = { R = 0.24,  G = 0.46,  B = 0.64,  A = 0.42 },

    -- Text
    text           = { R = 0.93,  G = 0.97,  B = 1.00,  A = 1.00 },
    textSub        = { R = 0.66,  G = 0.82,  B = 0.92,  A = 1.00 },
    textDim        = { R = 0.42,  G = 0.56,  B = 0.66,  A = 1.00 },
    textDark       = { R = 0.04,  G = 0.08,  B = 0.12,  A = 1.00 },
    transparent    = { R = 0.00,  G = 0.00,  B = 0.00,  A = 0.00 },

    -- Xbox face button colors
    xboxA          = { R = 0.28,  G = 0.84,  B = 0.38,  A = 1.00 },
    xboxB          = { R = 0.94,  G = 0.28,  B = 0.26,  A = 1.00 },
    xboxX          = { R = 0.22,  G = 0.60,  B = 1.00,  A = 1.00 },
    xboxY          = { R = 0.98,  G = 0.82,  B = 0.16,  A = 1.00 },
    xboxShoulder   = { R = 0.14,  G = 0.22,  B = 0.32,  A = 0.96 },
    kbmCapBg       = { R = 0.09,  G = 0.17,  B = 0.26,  A = 0.96 },
    kbmCapBorder   = { R = 0.40,  G = 0.78,  B = 0.96,  A = 0.70 },
}

-- Halo team swatches keyed by team_id (-1..8) and lowercase name.
Theme.TEAM_COLORS = {
    [0]  = { R = 0.88, G = 0.20, B = 0.18, A = 1.0 }, -- Red
    [1]  = { R = 0.18, G = 0.48, B = 0.96, A = 1.0 }, -- Blue
    [2]  = { R = 0.22, G = 0.78, B = 0.34, A = 1.0 }, -- Green
    [3]  = { R = 0.96, G = 0.52, B = 0.14, A = 1.0 }, -- Orange
    [4]  = { R = 0.62, G = 0.30, B = 0.90, A = 1.0 }, -- Purple
    [5]  = { R = 0.96, G = 0.80, B = 0.18, A = 1.0 }, -- Gold
    [6]  = { R = 0.58, G = 0.36, B = 0.20, A = 1.0 }, -- Brown
    [7]  = { R = 0.94, G = 0.44, B = 0.74, A = 1.0 }, -- Pink
    [8]  = { R = 0.74, G = 0.80, B = 0.86, A = 1.0 }, -- Neutral
    [-1] = { R = 0.30, G = 0.36, B = 0.44, A = 1.0 }, -- None
}

Theme.PRIMARY_COLORS = {
    [-1] = { R = 0.54, G = 0.64, B = 0.74, A = 1.0 }, -- Default
    [0]  = { R = 0.88, G = 0.22, B = 0.20, A = 1.0 },
    [1]  = { R = 0.20, G = 0.52, B = 0.96, A = 1.0 },
    [2]  = { R = 0.24, G = 0.80, B = 0.38, A = 1.0 },
    [3]  = { R = 0.96, G = 0.54, B = 0.14, A = 1.0 },
    [4]  = { R = 0.64, G = 0.32, B = 0.92, A = 1.0 },
    [5]  = { R = 0.96, G = 0.82, B = 0.18, A = 1.0 },
    [6]  = { R = 0.92, G = 0.94, B = 0.98, A = 1.0 },
    [7]  = { R = 0.20, G = 0.24, B = 0.28, A = 1.0 },
}

function Theme.teamSwatch(teamId)
    return Theme.TEAM_COLORS[teamId] or Theme.TEAM_COLORS[8]
end

function Theme.colorSwatch(colorId)
    return Theme.PRIMARY_COLORS[colorId] or Theme.PRIMARY_COLORS[-1]
end

--------------------------------------------------------------------------------
-- Adaptive Xbox Controller + Keyboard/Mouse Glyph System
--------------------------------------------------------------------------------

local PRETTY_KEYS = {
    PAGE_UP = "PG UP", PAGE_DOWN = "PG DN", DEL = "DEL", INS = "INS", SPACE = "SPACE",
    LEFT_ARROW = "←", RIGHT_ARROW = "→", UP_ARROW = "↑", DOWN_ARROW = "↓",
    OEM_COMMA = ",", OEM_PERIOD = ".", OEM_MINUS = "-", OEM_PLUS = "=",
    RETURN = "ENTER", END = "END", TAB = "TAB",
}

function Theme.keyLabel(name)
    if not name or name == "" then return "?" end
    return PRETTY_KEYS[name] or (tostring(name):gsub("_", " "))
end

local function makeCap(label, bg, fg, border, isPill)
    return {
        label = label,
        bg = bg,
        fg = fg,
        border = border or Theme.C.kbmCapBorder,
        isPill = isPill == true,
    }
end

local function xboxCap(label)
    local C = Theme.C
    if label == "A" then return makeCap("A", C.xboxA, C.textDark, C.xboxA, true) end
    if label == "B" then return makeCap("B", C.xboxB, C.text, C.xboxB, true) end
    if label == "X" then return makeCap("X", C.xboxX, C.text, C.xboxX, true) end
    if label == "Y" then return makeCap("Y", C.xboxY, C.textDark, C.xboxY, true) end
    return makeCap(label, C.xboxShoulder, C.text, C.accentBorder, false)
end

local function kbmCap(label)
    return makeCap(label, Theme.C.kbmCapBg, Theme.C.text, Theme.C.kbmCapBorder, false)
end

local PAD_HYBRID_MAP = {
    toggle         = "D-PAD ↑",
    grab           = "RT",
    drop_fixed     = "LB+RT",
    rotate_3axis   = "LT+RS",
    rotate_roll    = "LT+LB/RB",
    duplicate      = "RB",
    delete         = "Y",
    push           = "RB",
    pull           = "LB",
    distance       = "LB / RB",
    physics        = "LB",
    grid           = "D-PAD ←",
    rotation_snap  = "D-PAD →",
    turn_left      = "D-PAD ←",
    turn_right     = "D-PAD →",
    reset_rotation = "RS",
    axes_mode      = "RS",
    create_menu    = "Y",
    inspector      = "X",
    tools          = "X",
    place          = "Y",
    channel        = "X",
    save           = "X",
    load           = "X",
    revert         = "X",
    ui_confirm     = "A",
    ui_cancel      = "B",
    ui_secondary   = "X",
    ui_alt         = "Y",
    ui_prev_tab    = "LB",
    ui_next_tab    = "RB",
    ui_tabs        = "LB / RB",
    ui_page        = "LT / RT",
    ui_nav         = "D-PAD",
    ui_adjust      = "← / →",
}

local PAD_REACH_MAP = {
    toggle         = "D-PAD ↑",
    grab           = "A",
    drop_fixed     = "LB+A",
    rotate_3axis   = "LT+RS",
    rotate_roll    = "LT+LB/RB",
    duplicate      = "RB",
    delete         = "Y",
    push           = "RB",
    pull           = "LB",
    distance       = "LB / RB",
    physics        = "LB",
    grid           = "D-PAD ←",
    rotation_snap  = "D-PAD →",
    turn_left      = "D-PAD ←",
    turn_right     = "D-PAD →",
    reset_rotation = "RS",
    axes_mode      = "RS",
    create_menu    = "B",
    inspector      = "X",
    tools          = "X",
    place          = "B",
    channel        = "X",
    save           = "X",
    load           = "X",
    revert         = "X",
    ui_confirm     = "A",
    ui_cancel      = "B",
    ui_secondary   = "X",
    ui_alt         = "Y",
    ui_prev_tab    = "LB",
    ui_next_tab    = "RB",
    ui_tabs        = "LB / RB",
    ui_page        = "LT / RT",
    ui_nav         = "D-PAD",
    ui_adjust      = "← / →",
}

--- Return a styled glyph descriptor `{ label, bg, fg, border, isPill }` for any
--- Forge action, adapting seamlessly between KB+M, Gamepad Hybrid, and Reach Classic.
function Theme.glyph(action, mode, preset, keys)
    keys = keys or {}
    if action == "ui_move" then
        return mode == "gamepad" and xboxCap("D-PAD") or kbmCap("↑↓←→")
    end
    if mode == "gamepad" then
        local map = (preset == "reach") and PAD_REACH_MAP or PAD_HYBRID_MAP
        local lbl = map[action] or string.upper(tostring(action))
        return xboxCap(lbl)
    end
    if action == "ui_confirm" then return kbmCap(Theme.keyLabel(keys.menu_confirm or "RETURN")) end
    if action == "ui_cancel" then return kbmCap(Theme.keyLabel(keys.menu_close or "END")) end
    if action == "ui_secondary" then return kbmCap(Theme.keyLabel(keys.menu or "M")) end
    if action == "ui_alt" then return kbmCap(Theme.keyLabel(keys.create_menu or "F1")) end
    if action == "ui_prev_tab" then return kbmCap(Theme.keyLabel(keys.nearer or "PAGE_DOWN")) end
    if action == "ui_next_tab" then return kbmCap(Theme.keyLabel(keys.farther or "PAGE_UP")) end
    if action == "ui_tabs" then
        return kbmCap(Theme.keyLabel(keys.nearer or "PAGE_DOWN") .. "/" .. Theme.keyLabel(keys.farther or "PAGE_UP"))
    end
    if action == "ui_page" then
        return kbmCap(Theme.keyLabel(keys.nearer or "PAGE_DOWN") .. "/" .. Theme.keyLabel(keys.farther or "PAGE_UP"))
    end
    if action == "ui_nav" then return kbmCap("↑/↓") end
    if action == "ui_adjust" then return kbmCap("←/→") end
    if action == "distance" then
        return kbmCap(Theme.keyLabel(keys.farther or "PAGE_UP") .. "/" .. Theme.keyLabel(keys.nearer or "PAGE_DOWN"))
    end
    if action == "create_menu" then return kbmCap(Theme.keyLabel(keys.create_menu or "F1")) end
    if action == "inspector" or action == "tools" then return kbmCap(Theme.keyLabel(keys.menu or "M")) end
    if action == "turn_left" then return kbmCap(Theme.keyLabel(keys.rotate_left or "OEM_COMMA")) end
    if action == "turn_right" then return kbmCap(Theme.keyLabel(keys.rotate_right or "OEM_PERIOD")) end
    return kbmCap(Theme.keyLabel(keys[action] or action))
end

--- Build footer prompt entries `{ glyph, text }` plus a clean plain-text string.
function Theme.footerPrompts(specs, mode, preset, keys)
    local items, parts = {}, {}
    for _, sp in ipairs(specs) do
        local g = Theme.glyph(sp.action, mode, preset, keys)
        items[#items + 1] = { glyph = g, text = sp.text }
        parts[#parts + 1] = "[" .. g.label .. "] " .. sp.text
    end
    return items, table.concat(parts, "   ")
end

--------------------------------------------------------------------------------
-- Native Halo Campaign Evolved Wwise UI Audio
--------------------------------------------------------------------------------

local NATIVE_UI_ROOT = "/Game/Audio/Audio_FI/UI/Menu/"
Theme.SOUNDS = {
    Nav      = NATIVE_UI_ROOT .. "UI_Button_Hovered.UI_Button_Hovered",
    Select   = NATIVE_UI_ROOT .. "UI_Button_Clicked.UI_Button_Clicked",
    Primary  = NATIVE_UI_ROOT .. "UI_Bound_Action.UI_Bound_Action",
    Back     = NATIVE_UI_ROOT .. "UI_Widget_Backed_Out.UI_Widget_Backed_Out",
    Tab      = NATIVE_UI_ROOT .. "UI_Toggle_On.UI_Toggle_On",
    Toggle   = NATIVE_UI_ROOT .. "UI_Toggle_On.UI_Toggle_On",
    StepUp   = NATIVE_UI_ROOT .. "UI_Slider_Increase.UI_Slider_Increase",
    StepDown = NATIVE_UI_ROOT .. "UI_Slider_Decrease.UI_Slider_Decrease",
    Open     = NATIVE_UI_ROOT .. "UI_Tree_Expand.UI_Tree_Expand",
    Denied   = NATIVE_UI_ROOT .. "UI_Navigation_Denied.UI_Navigation_Denied",
}

local NAV_DEBOUNCE = 0.035

--- Create a native Wwise UI audio player. Safe no-op in headless Lua 5.4 tests;
--- accepts optional `{ now, pc, playSound }` overrides for unit testing.
function Theme.createAudio(deps)
    deps = deps or {}
    local clock = deps.now or os.clock
    local pcFn = deps.pc
    local cache = {}
    local lastNav = -1

    local function valid(o)
        local ok, v = pcall(function() return o and o:IsValid() end)
        return ok and v == true
    end

    local function resolveSound(cue)
        local hit = cache[cue]
        if hit ~= nil then
            if hit == false or valid(hit) then return hit or nil end
        end
        local path = Theme.SOUNDS[cue]
        if not path then return nil end
        local ok, obj = pcall(function()
            if type(StaticFindObject) == "function" then
                local existing = StaticFindObject(path)
                if valid(existing) then return existing end
                local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
                if valid(ksl) then
                    return ksl:LoadAsset_Blocking(ksl:Conv_SoftObjPathToSoftObjRef(ksl:MakeSoftObjectPath(path)))
                end
            end
            return nil
        end)
        cache[cue] = (ok and valid(obj)) and obj or false
        return cache[cue] or nil
    end

    local player = {}
    function player.play(cue)
        if not cue then return false end
        local path = Theme.SOUNDS[cue]
        if not path then return false end
        if cue == "Nav" then
            local t = clock()
            if t - lastNav < NAV_DEBOUNCE then return false end
            lastNav = t
        end
        if deps.playSound then
            return deps.playSound(cue, path) ~= false
        end
        local snd = resolveSound(cue)
        if not snd then return false end
        local pc = pcFn and pcFn() or nil
        if not valid(pc) then
            local ok, found = pcall(function()
                local UEHelpers = require("UEHelpers")
                return UEHelpers.GetPlayerController()
            end)
            if ok and valid(found) then pc = found end
        end
        if not valid(pc) then return false end
        local ok = pcall(function() snd:Play(pc) end)
        return ok
    end

    return player
end

--------------------------------------------------------------------------------
-- Shipping-Verified Dynamic UMG Builders (Game Thread Only)
--------------------------------------------------------------------------------

local fontCache = {}
local texCache = {}

function Theme.valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v == true
end

function Theme.slate(c)
    return { SpecifiedColor = c, ColorUseRule = 0 }
end

function Theme.pad(l, t, r, b)
    return { Left = l or 0, Top = t or 0, Right = r or l or 0, Bottom = b or t or 0 }
end

function Theme.setVisible(w, on)
    if Theme.valid(w) then
        pcall(function() w:SetVisibility(on and Theme.VISIBLE_NO_HIT_TEST or Theme.COLLAPSED) end)
    end
end

function Theme.loadAsset(path, cacheTbl)
    cacheTbl = cacheTbl or texCache
    local full = path:find("%.") and path or (path .. "." .. path:match("([^/]+)$"))
    local hit = cacheTbl[full]
    if hit ~= nil then
        if hit == false or Theme.valid(hit) then return hit or nil end
    end
    local ok, obj = pcall(function()
        local ksl = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
        if not Theme.valid(ksl) then return nil end
        return ksl:LoadAsset_Blocking(ksl:Conv_SoftObjPathToSoftObjRef(ksl:MakeSoftObjectPath(full)))
    end)
    cacheTbl[full] = (ok and Theme.valid(obj)) and obj or false
    return cacheTbl[full] or nil
end

function Theme.loadFont(family)
    return Theme.loadAsset("/Game/Fonts/Font_" .. family, fontCache)
end

function Theme.anchorViewport(widget, zOrder, ax, ay, alignX, alignY, fallbackX, fallbackY)
    widget:AddToViewport(zOrder or 1020)
    local ok = pcall(function()
        widget:SetAnchorsInViewport({
            Minimum = { X = ax, Y = ay },
            Maximum = { X = ax, Y = ay },
        })
        widget:SetAlignmentInViewport({ X = alignX or 0, Y = alignY or 0 })
    end)
    if not ok then
        pcall(function() widget:SetPositionInViewport({ X = fallbackX or 40, Y = fallbackY or 220 }, false) end)
    end
end

--- Apply rounded-box + optional hairline border styling to a UMG Border in-place.
function Theme.styleBorder(border, bgColor, outlineColor, outlineWidth, radius)
    pcall(function()
        if bgColor then border:SetBrushColor(bgColor) end
        if radius or outlineColor or outlineWidth then
            local brush = border.Background
            brush.DrawAs = 4 -- RoundedBox
            if radius then
                brush.OutlineSettings.CornerRadii = { X = radius, Y = radius, Z = radius, W = radius }
                brush.OutlineSettings.RoundingType = 0
            end
            if outlineColor then
                brush.OutlineSettings.Color = Theme.slate(outlineColor)
            end
            if outlineWidth ~= nil then
                brush.OutlineSettings.Width = outlineWidth
            end
            border:SetBrush(brush)
        end
    end)
end

--- Create a stateful builder bound to one UserWidget's WidgetTree.
function Theme.builder(tree, prefix)
    local b = { tree = tree, prefix = prefix or "MJOLNIRForge", serial = 0 }

    function b:widget(cls, tag)
        self.serial = self.serial + 1
        return StaticConstructObject(
            StaticFindObject("/Script/UMG." .. cls),
            self.tree,
            FName(self.prefix .. (tag or cls) .. self.serial)
        )
    end

    function b:text(str, size, color, family, typeface, spacing)
        local t = self:widget("TextBlock", "Txt")
        t:SetText(FText(str or ""))
        t:SetColorAndOpacity(Theme.slate(color or Theme.C.text))
        t:SetShadowOffset({ X = 1.0, Y = 1.0 })
        t:SetShadowColorAndOpacity({ R = 0, G = 0, B = 0, A = 0.85 })
        local font = Theme.loadFont(family or "NormativePro")
        if font then
            pcall(function()
                t:SetFont({
                    FontObject = font,
                    TypefaceFontName = FName(typeface or "Medium"),
                    Size = size or 14,
                    LetterSpacing = spacing or 0,
                    SkewAmount = 0,
                    OutlineSettings = { OutlineSize = 0 },
                })
            end)
        else
            pcall(function()
                local f = t.Font
                f.Size = size or 14
                if typeface then f.TypefaceFontName = FName(typeface) end
                t:SetFont(f)
            end)
        end
        return t
    end

    function b:box(bgColor, padding, radius, outlineWidth, outlineColor)
        local br = self:widget("Border", "Box")
        br:SetBrushColor(bgColor or Theme.C.cardBg)
        if padding then pcall(function() br:SetPadding(padding) end) end
        if radius or outlineColor or outlineWidth then
            Theme.styleBorder(br, bgColor, outlineColor, outlineWidth or 0, radius or 0)
        end
        return br
    end

    function b:sized(child, width, height)
        local s = self:widget("SizeBox", "Sz")
        if width then pcall(function() s:SetWidthOverride(width) end) end
        if height then pcall(function() s:SetHeightOverride(height) end) end
        if child then s:SetContent(child) end
        return s
    end

    function b:divider(height, color)
        local bar = self:box(color or Theme.C.divider, Theme.pad(0, 0), nil, nil, nil)
        return self:sized(bar, nil, height or 1)
    end

    function b:pill(label, bgColor, fgColor, fontSize, padH, padV, radius, outlineColor)
        local box = self:box(
            bgColor or Theme.C.pillOffBg,
            Theme.pad(padH or 8, padV or 2, padH or 8, padV or 2),
            radius or 5,
            outlineColor and 1 or 0,
            outlineColor
        )
        local txt = self:text(label or "", fontSize or 11, fgColor or Theme.C.text, "Oxanium", "Bold", 70)
        pcall(function() txt:SetJustification(1) end)
        box:SetContent(txt)
        return { box = box, text = txt }
    end

    function b:progressBar(trackWidth, height, radius, trackColor, fillColor)
        local h = height or 6
        local r = radius or 3
        local track = self:box(trackColor or Theme.C.trackBg, Theme.pad(0, 0), r, 1, Theme.C.trackBorder)
        local hbox = self:widget("HorizontalBox", "BarH")
        local fill = self:box(fillColor or Theme.C.accent, Theme.pad(0, 0), r, 0, nil)
        local fillSize = self:sized(fill, 0, h)
        hbox:AddChildToHorizontalBox(fillSize)
        track:SetContent(hbox)
        local root = self:sized(track, trackWidth, h)
        local bar = { root = root, fill = fill, fillSize = fillSize, width = trackWidth }
        function bar:set(ratio, color)  -- luacheck: ignore 432
            local p = math.max(0, math.min(1, tonumber(ratio) or 0))
            local w = math.floor(self.width * p + 0.5)
            pcall(function() self.fillSize:SetWidthOverride(w) end)
            if color then pcall(function() self.fill:SetBrushColor(color) end) end
        end
        return bar
    end

    function b:addV(vbox, child, padding, hAlign)
        local slot = vbox:AddChildToVerticalBox(child)
        if padding then pcall(function() slot:SetPadding(padding) end) end
        if hAlign then pcall(function() slot:SetHorizontalAlignment(hAlign) end) end
        return slot
    end

    function b:addH(hbox, child, padding, vAlign)
        local slot = hbox:AddChildToHorizontalBox(child)
        pcall(function() slot:SetVerticalAlignment(vAlign or 2) end)
        if padding then pcall(function() slot:SetPadding(padding) end) end
        return slot
    end

    return b
end

return Theme
