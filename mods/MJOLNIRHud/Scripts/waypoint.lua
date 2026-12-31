-- MJOLNIR HUD: a marker on the screen for a spot in the world.
--
-- No Megalo waypoint reaches Unreal (docs/game_modes.md, B4), so this draws its
-- own: a badge over the spot with its distance under it, which slides to the
-- edge of the screen and points the way to turn when the spot is out of view.
-- Lua places a game type icon and a rotating UI texture on a canvas.
-- Scripts/hill.lua holds one per marked thing.
--
-- `point` says what to mark a few times a second. `frame` moves the badge on
-- every frame, from the camera, so it stays on the spot while the player turns:
-- marker_view.lua reads the camera once for all of a local player's markers.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Waypoint = {}

local COLLAPSED = 1 -- ESlateVisibility
local VISIBLE_NO_HIT_TEST = 4
local ICON_ROOT = "/Game/MJOLNIR/UI/ModeIcons/T_MJMode_"
local POINTER_PATH = "/Game/MJOLNIR/UI/Chrome/T_MJChrome_WaypointArrow"
-- What an older UI container, without these two textures, draws instead.
local ICON_STAND_INS = { Juggernaut = "Slayer", Race = "Ctf" }
local WIDTH, HEIGHT = 420, 300 -- the widget, Slate units: about 0.36 of a pixel at 720p
local BADGE_Y = 110 -- the badge's centre, down from the widget's top
local BADGE, ICON, POINTER, ARROW_OFFSET = 88, 64, 52, 100
local MARGIN_X, MARGIN_Y = 0.05, 0.14
local SPLIT_MARGIN, SPLIT_SCALE = 0.08, 0.78
-- The arrow or distance extends another 6% below the badge. Leave the
-- bottom 10% for the visor, weapon and score, plus a little space.
local MARGIN_BOTTOM = 0.18
local CORNER_Y = 0.70 -- above the secondary weapon and grenade shortcuts
local SIZE_EVERY = 1 -- seconds between looks at the viewport's size
local CENTRE_FADE = 0.1 -- of the screen's height: a marker this near the crosshair fades
local FADED = 0.35
local PULSE_HZ = 1.5
local MOVE_PIXELS = 0.4
local MAX_ERRORS = 10
local BACKING = { R = 0, G = 0, B = 0, A = 0.55 }
local WHITE = { R = 1, G = 1, B = 1, A = 1 }

local ARROW = "\u{25B2}"
local WORDS_Y = 100 -- under the badge, or over it when the arrow points down
local CARRIER_MARGIN = (WORDS_Y + 65) / 2160 -- text height and space over the helmet

--- The words under the badge: `metres`, and `level` as Hill.bearing gives it.
--- In words, not an arrow: the arrow on the badge says which way to turn.
function Waypoint.label(metres, level)
    return L("hud.waypoint", "{metres} M{level}", { metres = metres, level = level or "" })
end

--- Put the words above a downward arrow and keep them off the grenade
--- and secondary-weapon readouts in the two lower corners.
function Waypoint.wordsOver(angle, spot)
    if angle ~= nil and math.abs(angle) > 120 then return true end
    if not spot or spot.y < spot.height * CORNER_Y - 0.01 then return false end
    -- The weapon and grenade readouts sit in the centred 16:9 area
    -- even when a horizontal split makes the view twice as wide.
    local hudWidth = math.min(spot.width, spot.height * 16 / 9)
    return math.abs(spot.x - spot.width / 2) >= hudWidth * 0.32
end

--- Where `target` { x, y, z } falls on a `width` by `height` screen, from a
--- camera `view` { x, y, z, pitch, yaw, fov }, degrees, fov across the width.
--- Fills `out` (x, y, seen, angle) and returns it. A spot inside the margins is
--- `seen`. Any other sits on the margin's edge, on the line from the screen's
--- centre towards it, with `angle` the way to turn: 0 up, 90 right. Behind the
--- camera, turning left or right is the answer, whatever the height, so that
--- line runs along the bottom.
function Waypoint.project(view, target, width, height, marginX, marginY, out, marginBottom)
    out = out or {}
    local yaw, pitch = math.rad(view.yaw), math.rad(view.pitch)
    local cy, sy, cp, sp = math.cos(yaw), math.sin(yaw), math.cos(pitch), math.sin(pitch)
    local dx, dy, dz = target.x - view.x, target.y - view.y, target.z - view.z
    local ahead = dx * cp * cy + dy * cp * sy + dz * sp
    local right = dy * cy - dx * sy
    local up = dz * cp - (dx * cy + dy * sy) * sp
    local halfW, halfH = width / 2, height / 2
    local limitX, limitY = halfW - marginX, halfH - marginY
    local ex, ey, scale
    if ahead > 1 then
        scale = halfW / math.tan(math.rad(view.fov) / 2)
        ex, ey = right / ahead * scale, -up / ahead * scale
    else
        ex, ey = right, math.max(-ahead, 1)
    end
    if ey > 0 and marginBottom then
        limitY = halfH - marginBottom
        if target.splitGoal and ex ~= 0 then
            -- In a horizontal split the weapon shortcut starts 72% down
            -- the view. Allow 10% for the PLANT or RETURN line and arrow.
            -- Clip along the bearing, above the readouts or between them.
            local gap = math.min(width, height * 16 / 9) * 0.20
            limitY = math.min(limitY, math.max(height * 0.12, gap * ey / math.abs(ex)))
        end
    end
    if ahead > 1 and math.abs(ex) <= limitX and math.abs(ey) <= limitY then
        -- A fixed world height loses its screen clearance with distance.
        -- Project the helmet too. Only lift a visible carrier's badge,
        -- leaving the bearing of off-screen arrows and the range intact.
        local gap = target.helmetGap
        if gap and ahead - gap * sp > 1 then
            local helmetY = -(up - gap * cp) * scale / (ahead - gap * sp)
            ey = math.max(marginY - halfH, math.min(ey, helmetY - height * CARRIER_MARGIN))
        end
        out.x, out.y, out.seen, out.angle = halfW + ex, halfH + ey, true, nil
        return out
    end
    -- A flag behind us can land directly on the weapon shortcut even
    -- with its caption above. Clip only off-screen arrows, on their
    -- original bearing. Visible targets retain their world position.
    if target.fullHud and ey > 0 and ex ~= 0 then
        local gap = math.min(width, height * 16 / 9) * 0.26
        limitY = math.min(limitY, math.max(height * (CORNER_Y - .5), gap * ey / math.abs(ex)))
    end
    local k = math.min(limitX / math.max(math.abs(ex), 1e-6), limitY / math.max(math.abs(ey), 1e-6))
    out.x, out.y, out.seen = halfW + ex * k, halfH + ey * k, false
    out.angle = math.deg(math.atan(ex, -ey))
    return out
end

--- How clear a marker at `x`, `y` should be: faded over the crosshair, so it
--- does not get in the way of aiming, and pulsing for a `pulse` at `now`.
function Waypoint.opacity(x, y, width, height, pulse, now)
    local dx, dy = x - width / 2, y - height / 2
    local near = height * CENTRE_FADE
    local alpha = dx * dx + dy * dy < near * near and FADED or 1
    if pulse then alpha = alpha * (0.7 + 0.3 * math.sin(now * 2 * math.pi * PULSE_HZ)) end
    return alpha
end

-- Two flags behind the player can project onto the same edge only a
-- few pixels apart. Slide the badges along that edge, preserving their
-- order and arrow bearings. Keep the pair inside the original margins.
local function spread(a, b, lo, hi, gap)
    if math.abs(a - b) >= gap then return 0, 0 end
    local first = math.max(lo, math.min(hi - gap, (a + b - gap) / 2))
    if a <= b then return first - a, first + gap - b end
    return first + gap - a, first - b
end

function Waypoint.spaceFlags(red, blue, now)
    local a, b = red and red.projected, blue and blue.projected
    local ax, ay, bx, by = 0, 0, 0, 0
    if a and b and a.at == now and b.at == now and not a.seen and not b.seen then
        local w, h = a.width, a.height
        -- Allow a three-digit distance with ABOVE or BELOW beside it.
        local horizontal = a.y <= h * MARGIN_Y + 0.01 or a.y >= h * (1 - MARGIN_BOTTOM) - 0.01
            or (a.fullHud and math.abs(a.y - h * CORNER_Y) < 0.01)
        if horizontal and math.abs(a.y - b.y) < 0.01 then
            ax, bx = spread(a.x, b.x, w * MARGIN_X, w * (1 - MARGIN_X), h * 0.18)
        elseif math.abs(a.x - b.x) < 0.01 then
            local edge = a.fullHud and math.abs(a.x - w / 2) > math.min(w, h * 16 / 9) * .26 + .01
            ay, by = spread(a.y, b.y, h * MARGIN_Y, h * (edge and CORNER_Y or 1 - MARGIN_BOTTOM), h * 0.14)
        end
    end
    if a and a.at == now then red.offset(ax, ay) end
    if b and b.at == now then blue.offset(bx, by) end
end

-- Resolve engine objects once and check each cached handle before use.
local found = {}
local function object(path)
    local o = found[path]
    if o and o:IsValid() then return o end
    o = (Waypoint.resident or StaticFindObject)(path)
    found[path] = o
    return o
end

-- GetViewportSize's out tables, made once and emptied before each call: UE4SS
-- keeps every table it writes an out parameter into, so a {} a call piled up.
local SIZE, SIZE_Y = {}, {}
local function emptied(t)
    for k in pairs(t) do t[k] = nil end
    return t
end

local function loadTexture(asset)
    local library = object("/Script/Engine.Default__KismetSystemLibrary")
    local ok, tex = pcall(function()
        local path = asset .. "." .. asset:match("[^/]+$")
        return library:LoadAsset_Blocking(library:Conv_SoftObjPathToSoftObjRef(library:MakeSoftObjectPath(path)))
    end)
    if ok and tex and tex:IsValid() then return tex end
end

local function child(canvas, tree, class, name, x, y, width, height)
    local w = StaticConstructObject(object("/Script/UMG." .. class), tree, FName(name))
    local slot = canvas:AddChildToCanvas(w)
    slot:SetAlignment({ X = 0.5, Y = 0.5 })
    slot:SetPosition({ X = x, Y = y })
    if width then
        slot:SetSize({ X = width, Y = height })
    else
        slot:SetAutoSize(true)
    end
    return w
end

local function text(canvas, tree, name, x, y, size)
    local t = child(canvas, tree, "TextBlock", name, x, y)
    t:SetColorAndOpacity({ SpecifiedColor = WHITE, ColorUseRule = 0 })
    t:SetShadowOffset({ X = 1.5, Y = 1.5 })
    t:SetShadowColorAndOpacity({ R = 0, G = 0, B = 0, A = 0.9 })
    -- Size the actual glyphs before AddToViewport, as in warfare_countdown.
    -- Never enlarge a rasterized distance label or fallback pointer.
    t.Font.Size = size
    return t
end

--- `log(text)` reports a marker that cannot be made or has stopped working.
function Waypoint.new(log, bounds, fit, transforms)
    local self = {}
    local widget, badge, icon, words, arrow, arrowImage, motion
    local target, label, colour, iconName, pulse
    local width, height, sizeAt = 0, 0, 0
    local margin = bounds and SPLIT_MARGIN or MARGIN_X
    local fittedWidth
    local originX, originY, screenHeight = 0, 0, 0
    local view, place = {}, { fullHud = not bounds }
    local offsetX, offsetY = 0, 0
    local shownX, shownY, shownAngle, shownAlpha, shown, shownOver
    local errors, failed = 0, false

    local function alive()
        return widget and widget:IsValid() and icon and icon:IsValid() and words and words:IsValid()
            and arrow and arrow:IsValid()
    end

    local function build(pc)
        local library = object("/Script/UMG.Default__WidgetBlueprintLibrary")
        local w = library:Create(pc, object("/Script/UMG.UserWidget"), pc)
        local tree = w.WidgetTree
        local canvas = StaticConstructObject(object("/Script/UMG.CanvasPanel"), tree, FName("MJOLNIRWaypoint"))
        tree.RootWidget = canvas
        local x = WIDTH / 2
        badge = child(canvas, tree, "Image", "MJOLNIRWaypointBadge", x, BADGE_Y, BADGE, BADGE)
        badge:SetColorAndOpacity(BACKING)
        badge:SetRenderTransformAngle(45)
        icon = child(canvas, tree, "Image", "MJOLNIRWaypointIcon", x, BADGE_Y, ICON, ICON)
        -- A rotated, enlarged text glyph magnifies the font atlas pixels.
        -- Draw the pointer at its final size and rotate about its centre.
        local pointer = loadTexture(POINTER_PATH)
        arrowImage = pointer ~= nil
        if arrowImage then
            arrow = child(canvas, tree, "Image", "MJOLNIRWaypointArrow", x, BADGE_Y, POINTER, POINTER)
            arrow:SetBrushFromTexture(pointer, false)
        else
            -- Older UI packages don't contain the pointer texture.
            arrow = text(canvas, tree, "MJOLNIRWaypointArrow", x, BADGE_Y, 86)
            arrow:SetText(FText(ARROW))
        end
        arrow:SetVisibility(COLLAPSED)
        words = text(canvas, tree, "MJOLNIRWaypointWords", x, BADGE_Y + WORDS_Y, 36)
        local font = object("/Game/Fonts/Font_Oxanium.Font_Oxanium")
        if font and font:IsValid() then
            local face = words.Font
            face.FontObject, face.TypefaceFontName, face.LetterSpacing = font, FName("Medium"), 67
        end
        if fit and fit.type then fit.type.prepare(words, "marker", 76) end
        w:AddToViewport(40)
        if bounds then
            w:SetOwningPlayer(pc)
            w:SetRenderTransformPivot({ X = 0.5, Y = BADGE_Y / HEIGHT })
            w:SetRenderScale({ X = SPLIT_SCALE, Y = SPLIT_SCALE })
        end
        w:SetDesiredSizeInViewport({ X = WIDTH, Y = HEIGHT })
        w:SetAlignmentInViewport({ X = 0.5, Y = BADGE_Y / HEIGHT })
        widget = w
        motion = transforms and transforms.bindWidgets and transforms.bindWidgets(
            w:GetAddress(), arrow:GetAddress(), words:GetAddress(), icon:GetAddress())
        offsetX, offsetY = 0, 0
        label, colour, iconName, shown, shownX, shownY, shownAngle, shownAlpha, shownOver =
            nil, nil, nil, nil, nil, nil, nil, nil, nil
    end

    local function showWidget(on)
        if on == shown or not (widget and widget:IsValid()) then return end
        shown = on
        widget:SetVisibility(on and VISIBLE_NO_HIT_TEST or COLLAPSED)
    end

    local function measure(pc, now)
        if now < sizeAt then return end
        sizeAt = now + SIZE_EVERY
        -- Both sizes come back in the first table.
        pc:GetViewportSize(emptied(SIZE), emptied(SIZE_Y))
        width, height = SIZE.SizeX or 0, SIZE.SizeY or 0
        screenHeight = height
        -- GetViewportSize reports the entire window on both controllers.
        -- Project and clamp in this view, then add the origin exactly once.
        if bounds then
            originX, originY = bounds.x * width, bounds.y * height
            width, height = bounds.width * width, bounds.height * height
        end
    end

    --- Hide, never remove: RemoveFromParent hung the game once.
    function self.hide()
        target = nil
        place.at = nil
        pcall(showWidget, false)
    end

    --- Mark `spot` { x, y, z }. `paint` is { R, G, B } for the icon, `name` an
    --- icon's (T_MJMode_<name>), `words` what goes under it, `flashing` for a
    --- marker that wants attention. False when no marker can be made, so the
    --- caller keeps its line of text.
    function self.point(pc, spot, paint, name, line, flashing, now)
        if failed then return false end
        local ok, err = pcall(function()
            if not alive() then build(pc) end
            measure(pc, now)
            if name ~= iconName then
                iconName = name
                local tex = loadTexture(ICON_ROOT .. name)
                    or (ICON_STAND_INS[name] and loadTexture(ICON_ROOT .. ICON_STAND_INS[name]))
                icon:SetVisibility(tex and VISIBLE_NO_HIT_TEST or COLLAPSED)
                if tex then icon:SetBrushFromTexture(tex, false) end
            end
            if paint ~= colour then
                colour = paint
                local tint = { R = paint[1], G = paint[2], B = paint[3], A = 1 }
                icon:SetColorAndOpacity(tint)
                arrow:SetColorAndOpacity(arrowImage and tint or { SpecifiedColor = tint, ColorUseRule = 0 })
            end
            if line ~= label then
                label, fittedWidth = line, nil
                words:SetText(FText(line))
            end
            if fit and screenHeight > 0 and width > 0 then
                -- Each word line is centered on its badge, even when that
                -- badge sits against an edge. Use the same 2160-high Slate
                -- space as offset() and undo the split widget's magnification.
                local side = margin * width * 2160 / screenHeight / (bounds and SPLIT_SCALE or 1)
                local budget = math.max(1, math.min(WIDTH, 2 * side) - 8)
                if budget ~= fittedWidth and fit.group(words, budget, 0.5, 0.5) then fittedWidth = budget end
            end
        end)
        if not ok then
            failed = true
            if log then log("waypoint off, the line stays: " .. tostring(err)) end
            return false
        end
        target = target or {}
        target.x, target.y, target.z = spot.x, spot.y, spot.z
        target.helmetGap = spot.helmetGap
        target.splitGoal = spot.goal and bounds and bounds.height < bounds.width
        target.fullHud = not bounds
        pulse = flashing
        return true
    end

    --- Move the spot of a marker already up, every frame for one that follows
    --- something: no widget work, and nothing when nothing is marked.
    function self.aim(x, y, z)
        if target then target.x, target.y, target.z = x, y, z end
    end

    -- The projected position is in pixels. Render translation uses the
    -- game's 2160-high Slate space. Only touch the widget if it moved.
    function self.offset(x, y)
        if math.abs(x - offsetX) <= MOVE_PIXELS and math.abs(y - offsetY) <= MOVE_PIXELS then return end
        widget:SetRenderTranslation({ X = x * 2160 / screenHeight, Y = y * 2160 / screenHeight })
        offsetX, offsetY = x, y
    end

    local function move(now)
        local spot = Waypoint.project(view, target, width, height, width * margin, height * MARGIN_Y,
            place, height * MARGIN_BOTTOM)
        spot.at, spot.width, spot.height = now, width, height
        local x, y, visibility, dx, dy, rotation, labelY, opacity
        if not shownX or math.abs(spot.x - shownX) > MOVE_PIXELS or math.abs(spot.y - shownY) > MOVE_PIXELS then
            shownX, shownY = spot.x, spot.y
            x, y = originX + spot.x, originY + spot.y
        end
        local angle = spot.angle
        if angle ~= shownAngle and (not angle or not shownAngle or math.abs(angle - shownAngle) > 1) then
            if not angle then
                visibility = COLLAPSED
            else
                if not shownAngle then visibility = VISIBLE_NO_HIT_TEST end
                local r = math.rad(angle)
                dx, dy, rotation = math.sin(r) * ARROW_OFFSET, -math.cos(r) * ARROW_OFFSET, angle
            end
            shownAngle = angle
        end
        -- Crossing a corner can move the label without changing bearing.
        local over = Waypoint.wordsOver(angle, spot)
        if over ~= shownOver then
            shownOver = over
            labelY = over and -2 * WORDS_Y or 0
        end
        local alpha = Waypoint.opacity(spot.x, spot.y, width, height, pulse, now)
        if not shownAlpha or math.abs(alpha - shownAlpha) > 0.02 then
            shownAlpha, opacity = alpha, alpha
        end
        -- The native call also checks all four weak references. On a
        -- retired slot, verify the live widgets before using Lua again.
        if motion then
            if transforms.moveWidgets(motion, x, y, opacity, visibility, dx, dy, rotation, labelY) then return true end
            motion = nil
            if not alive() then return false end
        end
        if x then widget:SetPositionInViewport({ X = x, Y = y }, true) end
        if visibility then arrow:SetVisibility(visibility) end
        if rotation then
            arrow:SetRenderTranslation({ X = dx, Y = dy })
            arrow:SetRenderTransformAngle(rotation)
        end
        if labelY then words:SetRenderTranslation({ X = 0, Y = labelY }) end
        if opacity then widget:SetRenderOpacity(opacity) end
        return true
    end

    local function placeMarker(pc, now)
        if not motion and not alive() then return end
        if transforms then
            view = transforms.camera(pc)
            if not view then return end
        else
            local camera = pc.PlayerCameraManager
            if not (camera and camera:IsValid()) then return end
            local at, facing = camera:GetCameraLocation(), camera:GetCameraRotation()
            view.x, view.y, view.z = at.X, at.Y, at.Z
            view.pitch, view.yaw, view.fov = facing.Pitch, facing.Yaw, camera:GetFOVAngle()
        end
        if not move(now) then place.at = nil return end
        self.projected = place
        showWidget(true)
    end

    --- Every frame, from the local player's controller.
    function self.frame(pc, now)
        if not target or failed or width == 0 or height == 0 then return end
        local ok, err = pcall(placeMarker, pc, now)
        if not ok then
            errors = errors + 1
            if errors >= MAX_ERRORS then
                failed = true
                self.hide()
                if log then log("waypoint off after repeated errors: " .. tostring(err)) end
            end
        end
    end

    return self
end

return Waypoint
