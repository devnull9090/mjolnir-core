-- A single, non-interactive UMG layer. No new cooked UI pack is needed.
-- Allocate rows on demand, keep them for the world, and change only the
-- labels that actually changed. The waveform denotes speech, not level.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local View = {}
local VISIBLE, HIDDEN = 3, 1
local WIDTH, HEIGHT = 372, 42
local GAME_TOP, GAME_BOTTOM = .31, .74
local COLUMN = WIDTH + 18
local CYAN = { R = .363642, G = .841195, B = .928819, A = 1 }
local GLASS = { R = .006, G = .023, B = .046, A = .09 }
local SHADE = { R = 0, G = 0, B = 0, A = .85 }
local colors = {
    self = { R = .34, G = 1, B = .74, A = 1 },
    team = { R = .26, G = .81, B = 1, A = 1 },
    nearby = { R = 1, G = .62, B = .2, A = 1 },
    all = { R = .71, G = .81, B = 1, A = 1 },
}

local function label(channel)
    if channel == "self" then return L("hud.you", "YOU") end
    if channel == "team" then return L("hud.voice.team", "TEAM") end
    if channel == "nearby" then return L("hud.voice.nearby", "NEARBY") end
    return L("hud.voice.all", "ALL")
end

local function valid(widget) return widget and widget:IsValid() end

-- The sidearm icon starts just below 75% of the screen. Take space
-- out of the gaps before shrinking a busy list. Never overlap the
-- 36-unit portraits. Width and height here are in Slate units.
function View.layout(count, width, height, menu, beside)
    local scale = math.min(width / 1920, height / 1080)
    if beside then scale = math.min(scale, width * .157 / WIDTH) end
    local columns = menu and count > 5 and 2 or 1
    if columns == 2 then scale = math.min(scale, width * .33 / (COLUMN + WIDTH)) end
    local limit = height * (menu and .18 or GAME_BOTTOM - GAME_TOP) / math.ceil(count / columns)
    local step = math.max(38, math.min(HEIGHT, math.floor(limit / scale)))
    return math.min(scale, limit / step), step, columns
end

function View.shorten(value, keep)
    local length = utf8.len(value)
    if not length or length <= keep then return value end
    local tail = math.max(3, math.floor(keep * .4))
    local head = value:sub(1, utf8.offset(value, keep - tail + 1) - 1)
    return head:gsub("%s+$", "") .. "…" .. value:sub(utf8.offset(value, -tail)):gsub("^%s+", "")
end

function View.new(icons, fit)
    local self, rows = {}, {}
    local widget, tree, canvas, showing, owner, inMenu, measuring, besideBoard
    local textClass, style, unit, ink, shadow
    local find = icons.resident
    local function child(parent, kind, name, x, y, w, h)
        local class = type(kind) == "string" and find("/Script/UMG." .. kind) or kind
        local item = StaticConstructObject(class, tree, FName(name))
        local slot = parent:AddChildToCanvas(item)
        slot:SetPosition({ X = x, Y = y })
        if w then slot:SetSize({ X = w, Y = h }) else slot:SetAutoSize(true) end
        return item
    end

    -- Use the motion tracker's proportional lettering. Only the ammo
    -- digits are monospaced. Keep the native point size so a SetStyle
    -- refresh can't undo layout, then scale about the line's centre.
    local function text(parent, name, x, pivot, caps)
        local item = child(parent, textClass, name, x, 19)
        item.Slot:SetAlignment({ X = pivot, Y = .5 })
        if style then
            item:SetStyle(style.class)
        else
            local font = icons.font("Oxanium")
            if valid(font) then
                item:SetFont({ FontObject = font, TypefaceFontName = FName("Medium"),
                    Size = unit, LetterSpacing = 67, SkewAmount = 0, OutlineSettings = { OutlineSize = 0 } })
            else
                item.Font.Size = unit
            end
        end
        if caps then item:SetTextTransformPolicy(2) end
        return item
    end

    -- Same circular brush as the kill feed. SetBrushFromTexture keeps
    -- Slate's draw type and outline when the picture arrives.
    local function round(image)
        local brush = image.Brush
        brush.DrawAs = 4 -- RoundedBox
        brush.OutlineSettings.RoundingType = 1 -- HalfHeightRadius
        brush.OutlineSettings.Width = 1.5
        brush.OutlineSettings.Color = { SpecifiedColor = { R = .78, G = .95, B = 1, A = .65 }, ColorUseRule = 0 }
        image:SetBrush(brush)
    end

    local function addRow(i, x, y)
        local key = "MJVoice" .. i
        local strip = child(canvas, "CanvasPanel", key, x, y, WIDTH, HEIGHT)
        child(strip, "Image", key .. "Back", 62, 1, WIDTH - 62, 36):SetColorAndOpacity(GLASS)
        local portrait = child(strip, "Image", key .. "Avatar", 0, 1, 36, 36)
        local disc = child(strip, "Image", key .. "Disc", 0, 1, 36, 36)
        pcall(round, portrait)
        pcall(round, disc)
        disc:SetColorAndOpacity({ R = .012, G = .044, B = .075, A = .78 })
        local initial = text(strip, key .. "Initial", 18, .5, true)
        initial:SetRenderTransformPivot({ X = .5, Y = .5 })
        initial:SetRenderScale({ X = 17 / unit, Y = 17 / unit })
        local bars = {}
        for j, h in ipairs({ 9, 19, 13, 6 }) do
            local barY = 19 - h / 2
            child(strip, "Image", key .. "Shadow" .. j, 39 + j * 5, barY + 1, 3, h):SetColorAndOpacity(SHADE)
            bars[j] = child(strip, "Image", key .. "Bar" .. j, 38 + j * 5, barY, 3, h)
        end
        local row = { strip = strip, x = x, y = y, bars = bars, portrait = portrait, disc = disc, initial = initial,
            name = text(strip, key .. "Name", 71, 0, false), scope = text(strip, key .. "Scope", 366, 1, true) }
        row.scope:SetRenderOpacity(.88)
        rows[i] = row
        return row
    end

    function self.hide()
        if showing and valid(widget) then widget:SetVisibility(HIDDEN) end
        showing, measuring = false, nil
    end

    -- CU5's CommonTextBlock clips the tail even with MiddleEllipsis.
    -- Only for an overlong, newly changed name, use Slate's measured
    -- advance to keep both ends (including a duplicate's seat number).
    local function fitName(row, width)
        local scale = fit.group(row.name, width, 0, .5, 19 / unit, 35)
        if not row.fresh or not scale then return end
        row.fresh = false
        local minimum = 14 / unit
        if scale >= minimum then return end
        local n = utf8.len(row.value)
        if not n then return end
        local keep = n
        while scale and scale < minimum and keep > 6 do
            keep = math.max(6, math.floor(keep * scale / minimum) - 1)
            row.name:SetText(FText(View.shorten(row.value, keep)))
            scale = fit.group(row.name, width, 0, .5, 19 / unit, 35)
        end
    end

    -- The first prepass can use fallback glyph metrics until Slate has
    -- painted this face once. Allow room for that frame, then fit against
    -- the actual advances on the next HUD tick.
    function self.settle()
        if not measuring or not showing then return end
        for i = 1, measuring do
            fitName(rows[i], 188)
            fit.group(rows[i].scope, 89, 1, .5, 16 / unit, 29)
        end
        measuring = nil
    end

    function self.reset()
        self.hide()
        if valid(widget) then widget:RemoveFromParent() end
        widget, tree, canvas, owner, rows = nil, nil, nil, nil, {}
        textClass, style, ink, shadow = nil, nil, nil, nil
    end

    local function build(pc, menu)
        self.reset()
        owner, inMenu = pc:GetAddress(), menu
        besideBoard = false
        textClass = find("/Script/HaloUI.HaloUITextBlock")
        style = fit.type and fit.type.get(menu and "help" or "location")
        shadow = fit.type and fit.type.get("prompt")
        if not valid(textClass) or not style then textClass, style = "TextBlock", nil end
        unit = style and style.size or 30
        local lib = find("/Script/UMG.Default__WidgetBlueprintLibrary")
        widget = lib:Create(pc, find("/Script/UMG.UserWidget"), pc)
        tree = widget.WidgetTree
        canvas = StaticConstructObject(find("/Script/UMG.CanvasPanel"), tree, FName("MJVoice"))
        tree.RootWidget = canvas
        widget:SetVisibility(HIDDEN)
        widget:AddToViewport(menu and 5000 or 48)
        widget:SetPositionInViewport({ X = 0, Y = 0 }, false)
        -- Use the header gap between the screen title and the fireteam.
        -- Keep the service record, voting buttons and footer unobstructed.
        local anchor = menu and { X = .543, Y = .105 } or { X = .952, Y = GAME_TOP }
        local pivot = menu and { X = .5, Y = .5 } or { X = 1, Y = 0 }
        widget:SetAnchorsInViewport({ Minimum = anchor, Maximum = anchor })
        widget:SetAlignmentInViewport(pivot)
        widget:SetRenderTransformPivot(pivot)
    end

    -- 50% opacity works on the location line. Use the brighter ammo
    -- colour and short shadow on small speaker names over moving terrain.
    local function palette(menu)
        local paint = fit.type and fit.type.get(menu and "heading" or "ammo")
        local c = paint and paint.object.Color or CYAN
        if ink and ink.R == c.R and ink.G == c.G and ink.B == c.B then return end
        ink = { R = c.R, G = c.G, B = c.B, A = 1 }
    end

    local function tint(item)
        item:SetColorAndOpacity({ SpecifiedColor = ink, ColorUseRule = 0 })
        if shadow then fit.type.shadow(item, shadow); return end
        item:SetShadowOffset({ X = .75, Y = .75 })
        item:SetShadowColorAndOpacity(SHADE)
    end

    function self.draw(pc, speakers, menu, board)
        if #speakers == 0 then self.hide(); return end
        if not valid(widget) or owner ~= pc:GetAddress() or inMenu ~= menu then build(pc, menu) end
        local layout = find("/Script/UMG.Default__WidgetLayoutLibrary")
        local size, dpi = layout:GetViewportSize(pc), layout:GetViewportScale(pc)
        if dpi <= 0 or size.X <= 0 or size.Y <= 0 then self.hide(); return end
        -- Leave the scoreboard's last column clear. Reuse the same rows
        -- on Tab down/up, even if a speaker talks across the transition.
        local beside = board == true and not menu
        local scale, step, columns = View.layout(#speakers, size.X / dpi, size.Y / dpi, menu, beside)
        if beside ~= besideBoard then
            local anchor = { X = beside and .982 or .952, Y = GAME_TOP }
            widget:SetAnchorsInViewport({ Minimum = anchor, Maximum = anchor })
            besideBoard = beside
        end
        -- SetDesiredSizeInViewport resets our right anchor on this build.
        -- Let the canvas take its size from the fixed-size row slots.
        widget:SetRenderScale({ X = scale, Y = scale })
        palette(menu)
        for i, speaker in ipairs(speakers) do
            local x, y = ((i - 1) % columns) * COLUMN, math.floor((i - 1) / columns) * step
            local row = rows[i] or addRow(i, x, y)
            if row.x ~= x or row.y ~= y then
                row.strip.Slot:SetPosition({ X = x, Y = y })
                row.x, row.y = x, y
            end
            row.strip:SetVisibility(VISIBLE)
            if row.ink ~= ink then
                tint(row.name)
                tint(row.initial)
                tint(row.scope)
                row.ink = ink
            end
            local scope = label(speaker.channel)
            if row.channel ~= speaker.channel or row.caption ~= scope then
                local color = colors[speaker.channel]
                for _, bar in ipairs(row.bars) do bar:SetColorAndOpacity(color) end
                row.scope:SetText(FText(scope))
                fit.group(row.scope, 83, 1, .5, 16 / unit, 29)
                measuring = #speakers
                row.channel, row.caption = speaker.channel, scope
            end
            if row.value ~= speaker.name then
                row.name:SetText(FText(speaker.name))
                local first = speaker.name:match("^%s*([^\128-\191][\128-\191]*)") or "?"
                row.initial:SetText(FText(first:upper()))
                fit.group(row.name, 170, 0, .5, 19 / unit, 35)
                measuring = #speakers
                row.value, row.fresh = speaker.name, true
            end
            if row.avatar ~= speaker.avatar or row.hasAvatar == nil then
                local shown = valid(speaker.avatar) and pcall(function() row.portrait:SetBrushFromTexture(speaker.avatar, false) end)
                row.hasAvatar, row.avatar = shown == true, shown and speaker.avatar or nil
                row.portrait:SetVisibility(shown and VISIBLE or HIDDEN)
                row.disc:SetVisibility(shown and HIDDEN or VISIBLE)
                row.initial:SetVisibility(shown and HIDDEN or VISIBLE)
            end
        end
        for i = #speakers + 1, #rows do rows[i].strip:SetVisibility(HIDDEN) end
        widget:SetVisibility(VISIBLE)
        showing = true
    end
    return self
end

return View
