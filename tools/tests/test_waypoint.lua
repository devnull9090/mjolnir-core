-- Run from the repository root with Lua 5.4.
-- The screen marker's maths, and its failure routes through a fake widget.
local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function near(actual, expected, label, tolerance)
    assert(math.abs(actual - expected) <= (tolerance or 0.01),
        (label or "value") .. ": expected about " .. tostring(expected) .. ", got " .. tostring(actual))
end

local Waypoint = dofile("mods/MJOLNIRHud/Scripts/waypoint.lua")

local W, H, MX, MY = 1280, 720, 64, 100
local function view(yaw, pitch, fov)
    return { x = 0, y = 0, z = 0, pitch = pitch or 0, yaw = yaw or 0, fov = fov or 85 }
end
local function project(camera, x, y, z)
    return Waypoint.project(camera, { x = x, y = y, z = z }, W, H, MX, MY)
end

-- Straight ahead is the middle of the screen, whichever way the camera faces.
local p = project(view(), 3000, 0, 0)
eq(p.seen, true, "ahead is seen")
near(p.x, 640, "ahead is centred")
near(p.y, 360, "at eye level")
eq(p.angle, nil, "and needs no arrow")
p = project(view(90), 0, 3000, 0)
eq(p.seen, true, "yaw turns the view")
near(p.x, 640, "and the spot stays centred")

-- The numbers the game gave: a spot 3000 ahead and 600 right at 85 degrees,
-- which its own ProjectWorldLocationToScreen put at x 778.7.
p = project(view(), 3000, 600, 0)
near(p.x, 779.7, "matches the game's projection", 1.5)
p = project(view(), 3000, -600, 0)
near(p.x, 500.3, "left is left", 1.5)
p = project(view(), 3000, 0, 300)
assert(p.y < 360, "above is up the screen")
p = project(view(0, 30), 3000, 0, 3000 * math.tan(math.rad(30)))
near(p.x, 640, "looking up at it")
near(p.y, 360, "centres it")

-- A narrower field of view (a scope) spreads the same spot further out.
assert(project(view(0, 0, 40), 3000, 600, 0).x > project(view(), 3000, 600, 0).x, "zooming moves it out")

-- Off screen it sits on the margin and points the way to turn.
p = project(view(), 3000, 9000, 0)
eq(p.seen, false, "far right is not seen")
near(p.x, W - MX, "it rests on the right margin")
near(p.angle, 90, "and points right")
p = project(view(), 3000, -9000, 0)
near(p.x, MX, "the left margin")
near(p.angle, -90, "points left")
p = project(view(), 3000, 0, 9000)
near(p.y, MY, "the top margin")
near(p.angle, 0, "points up")
p = project(view(), 3000, 0, -9000)
near(p.y, H - MY, "the bottom margin")
near(math.abs(p.angle), 180, "points down")

-- Behind the camera the answer is left or right, whatever the height.
p = project(view(), -3000, 0, 0)
eq(p.seen, false, "behind is not seen")
near(p.y, H - MY, "dead behind rests on the bottom")
near(math.abs(p.angle), 180, "and points down")
p = project(view(), -3000, 0, 5000)
near(p.y, H - MY, "above and behind does not point up")
p = project(view(), -1000, 6000, 0)
near(p.x, W - MX, "behind to the right goes right", 1)
assert(p.angle > 90 and p.angle < 180, "and leans back")
p = project(view(), -1000, -6000, 0)
near(p.x, MX, "behind to the left goes left", 1)
assert(p.angle < -90 and p.angle > -180, "and leans back")

-- Crossing the edge of the camera's plane does not throw it across the screen.
local before, after = project(view(), 2, 6000, 0), project(view(), -2, 6000, 0)
eq(before.x, after.x, "ahead and behind meet at the side")

-- Whatever it is given, a marker stays inside the margins.
for yaw = -180, 180, 15 do
    for z = -9000, 9000, 3000 do
        p = project(view(yaw, 20), 4000, 1500, z)
        assert(p.x >= MX - 0.01 and p.x <= W - MX + 0.01 and p.y >= MY - 0.01 and p.y <= H - MY + 0.01,
            "inside the margins at yaw " .. yaw .. ", z " .. z)
    end
end
local out = {}
eq(Waypoint.project(view(), { x = 3000, y = 0, z = 0 }, W, H, MX, MY, out), out, "fills the table it is given")

-- The distance under a carried badge must not cover the player's head.
-- Keep the world anchor when it already has room, even through a scope.
do
    local function carried(camera, x, y, z)
        return Waypoint.project(camera, { x = x, y = y, z = z, helmetGap = 145 }, W, H, MX, MY)
    end
    for _, distance in ipairs({ 950, 1900, 2800, 7000, 25000 }) do
        local raised = carried(view(), distance, 0, 175)
        local head = project(view(), distance, 0, 30)
        assert(raised.seen and head.y - raised.y >= 54.99, "clear of the helmet at " .. distance)
        near(raised.x, head.x, "still over the carrier")
    end
    local slope = view(0, 12)
    local head = project(slope, 8000, 500, 1700)
    near(carried(slope, 8000, 500, 1845).y, head.y - 55, "uphill carrier")
    local zoom = view(0, 0, 35)
    near(carried(zoom, 2400, 0, 175).y, project(zoom, 2400, 0, 175).y, "no extra lift when zoomed")
    near(carried(view(), 10000, 0, 3350).y, MY, "the top safe margin still holds")
    local side = carried(view(), 3000, 8500, 175)
    local plain = project(view(), 3000, 8500, 175)
    near(side.angle, plain.angle, "same off-screen direction")
    near(side.y, plain.y, "same edge position")
end

-- The lower inset applies before the on-screen test as well as behind
-- the camera. The upper and side margins stay where they were.
for _, h in ipairs({ 720, 1080, 1440, 2160 }) do
    local w, inset = h * 16 / 9, h * 0.18
    local function mark(x, y, z)
        return Waypoint.project(view(), { x = x, y = y, z = z }, w, h, w * 0.05, h * 0.14, out, inset)
    end
    near(mark(-1, 0, 0).y, h - inset, "behind, clear of the score")
    near(mark(3000, 0, -1050).y, h - inset, "low, clear of the score")
    eq(out.seen, false, "below the visible area")
    eq(mark(3000, 0, -900).seen, true, "visible above the inset")
    near(mark(3000, 0, 9000).y, h * 0.14, "same top margin")
    near(mark(3000, 9000, 0).x, w * 0.95, "same side margin")
    local function full(x, y, z)
        return Waypoint.project(view(), { x = x, y = y, z = z, fullHud = true }, w, h, w * .05, h * .14, out, inset)
    end
    local bearing = mark(-1200, 3000, 0).angle
    near(full(-1200, 3000, 0).y, h * .70, "behind, clear of the secondary weapon")
    near(out.angle, bearing, "clipping retains the turn direction")
    near(full(-1200, -3000, 0).y, h * .70, "behind, clear of grenades")
    near(full(-1200, 0, 0).y, h - inset, "centre is still clear")
    eq(full(3000, 1900, -810).seen, true, "visible flag stays on its target")
end

-- Two off-screen flags at the same edge keep both distances legible.
do
    local function at(x, y)
        local projected = { x = x, y = y, at = 10, width = 1920, height = 1080 }
        return { projected = projected, offset = function(dx, dy)
            projected.left, projected.top = x + dx, y + dy
        end }
    end
    local a, b = at(995, 885.6), at(1050, 885.6)
    Waypoint.spaceFlags(a, b, 10)
    near(b.projected.left - a.projected.left, 194.4, "two distances behind the player")
    near(a.projected.top, 885.6, "still above the score")
    a.projected.seen = true
    Waypoint.spaceFlags(a, b, 10)
    near(a.projected.left, 995, "back on its flag in view")
    near(b.projected.left, 1050, "remaining flag follows its own bearing")
    a, b = at(1790, 151.2), at(1760, 151.2)
    Waypoint.spaceFlags(a, b, 10)
    near(a.projected.left, 1824, "stays inside the right margin")
    assert(a.projected.left > b.projected.left, "keep marker order")
    a, b = at(96, 420), at(96, 420)
    Waypoint.spaceFlags(a, b, 10)
    near(a.projected.left, 96, "coincident flags stay on their side")
    near(b.projected.top - a.projected.top, 151.2, "vertically separated")
    a.projected.at = nil
    Waypoint.spaceFlags(a, b, 10)
    near(b.projected.top, 420, "gone flag makes room")
    a, b = at(1824, 756), at(1805, 756)
    a.projected.fullHud, b.projected.fullHud = true, true
    Waypoint.spaceFlags(a, b, 10)
    near(a.projected.left - b.projected.left, 194.4, "share the corner without overlap")
    a, b = at(1824, 734), at(1824, 735)
    a.projected.fullHud, b.projected.fullHud = true, true
    Waypoint.spaceFlags(a, b, 10)
    near(b.projected.top, 756, "spacing stays above the weapon")
end

-- What goes under the badge.
eq(Waypoint.label(145, ""), "145 M", "distance")
eq(Waypoint.label(145, " ABOVE"), "145 M ABOVE", "and up")
eq(Waypoint.label(0, " BELOW"), "0 M BELOW", "or down")

-- An arrow pointing down would land on the words, so they move over the badge.
eq(Waypoint.wordsOver(180), true, "straight down")
eq(Waypoint.wordsOver(-150), true, "down and left")
eq(Waypoint.wordsOver(90), false, "right is clear")
eq(Waypoint.wordsOver(0), false, "up is clear")
eq(Waypoint.wordsOver(nil), false, "no arrow, no need")
do
    local corner = { x = 1824, y = 780, width = 1920, height = 1080 }
    eq(Waypoint.wordsOver(105.7, corner), true, "above the secondary weapon shortcut on Blood Gulch")
    corner.x = 96
    eq(Waypoint.wordsOver(nil, corner), true, "also protect the grenade readout for a visible flag")
    corner.y = 400
    eq(Waypoint.wordsOver(-90, corner), false, "back below the badge once clear of the corner")

    -- A horizontal split keeps the readouts near the middle of each
    -- half-height view. A long direction can otherwise cover the grenade
    -- count or weapon shortcut even a quarter of the way across.
    local split = { x = 480, y = 438, width = 1920, height = 540 }
    eq(Waypoint.wordsOver(-110, split), true, "PLANT above the guest grenade count")
    split.x = 1440
    eq(Waypoint.wordsOver(nil, split), true, "RETURN above the guest weapon readout")
    split.x = 960
    eq(Waypoint.wordsOver(nil, split), false, "centre stays below")
    split.x, split.y = 480, 245
    eq(Waypoint.wordsOver(nil, split), false, "upper markers are unaffected")
end

-- Over the crosshair it fades, and a flashing one never vanishes.
eq(Waypoint.opacity(640, 360, W, H, false, 0), 0.35, "faded over the crosshair")
eq(Waypoint.opacity(100, 100, W, H, false, 0), 1, "clear elsewhere")
for now = 0, 2, 0.05 do
    local alpha = Waypoint.opacity(100, 100, W, H, true, now)
    assert(alpha >= 0.39 and alpha <= 1, "a pulse stays visible")
end

-- A marker that cannot be made says so once and reports false: the caller keeps
-- its text line.
StaticFindObject = function() error("no such class") end
local logged = {}
local marker = Waypoint.new(function(line) logged[#logged + 1] = line end)
local pc = {}
eq(marker.point(pc, { x = 0, y = 0, z = 0 }, { 1, 1, 1 }, "Koth", "1 M", false, 0), false, "no widget, no marker")
eq(marker.point(pc, { x = 0, y = 0, z = 0 }, { 1, 1, 1 }, "Koth", "1 M", false, 0), false, "and it does not try again")
eq(#logged, 1, "said once")
marker.frame(pc, 0)
marker.hide()

-- Drive the actual widget from visible flag to off-screen and back.
-- The texture and the older text fallback take different colour types.
local function exercisePointer(hasArt)
    local parts = {}
    local screenX, widgetScale
    local function noop() end
    local function valid() return true end
    FName, FText = tostring, tostring
    local lib = {
        IsValid = valid,
        Create = function()
            screenX, widgetScale = nil, 1
            return { WidgetTree = {}, IsValid = valid, GetAddress = function() return "widget" end,
                AddToViewport = noop, SetDesiredSizeInViewport = noop,
                SetAlignmentInViewport = noop, SetVisibility = noop, SetRenderOpacity = noop,
                SetOwningPlayer = noop, SetRenderTransformPivot = noop,
                SetRenderScale = function(_, scale) widgetScale = scale.X end,
                SetPositionInViewport = function(_, pos) screenX = pos.X end }
        end,
        MakeSoftObjectPath = function(_, path) return path end,
        Conv_SoftObjPathToSoftObjRef = function(_, path) return path end,
        LoadAsset_Blocking = function(_, path)
            if not hasArt and path:find("WaypointArrow", 1, true) then return nil end
            return { IsValid = valid, path = path }
        end,
    }
    StaticFindObject = function(path)
        if path:find("Library", 1, true) then return lib end
        return { IsValid = valid, path = path }
    end
    StaticConstructObject = function(cls, _, name)
        local w = { class = cls.path, Font = {}, IsValid = valid, AddChildToCanvas = function(_, item) return item end }
        function w:GetAddress() return name end
        function w:ForceLayoutPrepass() end
        function w:GetDesiredSize() return { X = rawget(self, "desired") or 0 } end
        parts[name] = w
        return setmetatable(w, { __index = function(_, method)
            assert(method:match("^Set"), method)
            return function(self, value) self[method:sub(4)] = value end
        end })
    end
    local controller = {
        GetViewportSize = function(_, t) t.SizeX, t.SizeY = 1920, 1080 end,
        PlayerCameraManager = { IsValid = valid, GetFOVAngle = function() return 85 end,
            GetCameraLocation = function() return { X = 0, Y = 0, Z = 0 } end,
            GetCameraRotation = function() return { Pitch = 0, Yaw = 0 } end },
    }
    -- Each game process caches the two Blueprint libraries it looks up.
    local fit = dofile("mods/MJOLNIRHud/Scripts/text_fit.lua")
    do
        local updates = {}
        local transforms = {
            camera = function() return { x = 0, y = 0, z = 0, pitch = 0, yaw = 0, fov = 85 } end,
            bindWidgets = function(root, arrow, words, icon)
                assert(root == "widget" and arrow == "MJOLNIRWaypointArrow")
                assert(words == "MJOLNIRWaypointWords" and icon == "MJOLNIRWaypointIcon")
                return 17
            end,
            moveWidgets = function(...)
                updates[#updates + 1] = table.pack(...)
                if #updates < 3 then return true end
            end,
        }
        local mark = dofile("mods/MJOLNIRHud/Scripts/waypoint.lua").new(error, nil, fit, transforms)
        assert(mark.point(controller, { x = 3000, y = 0, z = 0 }, { 1, 1, 1 }, "Ctf", "10 M", false, 0))
        mark.frame(controller, 0)
        mark.frame(controller, .01)
        eq(updates[1].n, 9); eq(updates[1][1], 17)
        near(updates[1][2], 960); near(updates[1][3], 540)
        eq(updates[1][9], 0, "start with the default label offset")
        eq(screenX, nil, "native success skips Lua writes")
        for i = 2, 9 do eq(updates[2][i], nil, "stationary marker sends no change") end
        mark.aim(0, 1000, 0)
        mark.frame(controller, .02)
        eq(updates[3][5], 4)
        near(updates[3][8], parts.MJOLNIRWaypointArrow.RenderTransformAngle)
        near(updates[3][2], screenX, "retired binding applies that frame through Lua")
        mark.frame(controller, .03)
        eq(#updates, 3, "no call through a retired slot")
    end
    local flag = dofile("mods/MJOLNIRHud/Scripts/waypoint.lua").new(error, nil, fit)
    eq(flag.point(controller, { x = 3000, y = 0, z = 0 }, { 1, 0.3, 0.2 }, "Ctf", "10 M", false, 0), true)
    local arrow = parts.MJOLNIRWaypointArrow
    flag.frame(controller, 0)
    eq(arrow.Visibility, 1, "no arrow on a visible flag")
    eq(parts.MJOLNIRWaypointIcon.BrushFromTexture.path, "/Game/MJOLNIR/UI/ModeIcons/T_MJMode_Ctf.T_MJMode_Ctf")
    eq(parts.MJOLNIRWaypointWords.Font.Size, 36)
    eq(parts.MJOLNIRWaypointWords.Font.TypefaceFontName, "Medium")
    eq(rawget(parts.MJOLNIRWaypointWords, "RenderScale"), nil)
    eq(rawget(arrow, "RenderScale"), nil, "no text magnification")
    if hasArt then
        eq(arrow.class, "/Script/UMG.Image")
        eq(arrow.BrushFromTexture.path, "/Game/MJOLNIR/UI/Chrome/T_MJChrome_WaypointArrow.T_MJChrome_WaypointArrow")
        eq(arrow.ColorAndOpacity.G, 0.3)
        eq(arrow.Size.X, arrow.Size.Y, "square rotation box")
    else
        eq(arrow.class, "/Script/UMG.TextBlock")
        eq(arrow.Font.Size, 86)
        eq(arrow.ColorAndOpacity.SpecifiedColor.G, 0.3)
    end
    flag.aim(3000, 10000, 0)
    flag.frame(controller, 1)
    eq(arrow.Visibility, 4)
    near(arrow.RenderTransformAngle, 90, "points right")
    flag.aim(-3000, -3000, 0)
    flag.frame(controller, 2)
    near(arrow.RenderTransformAngle, -135, "points down and left")
    assert(parts.MJOLNIRWaypointWords.RenderTranslation.Y < 0)
    flag.aim(3000, 0, 0)
    flag.frame(controller, 3)
    eq(arrow.Visibility, 1, "back in view")
    local function setGap(gap)
        flag.point(controller, { x = 7000, y = 0, z = 145, helmetGap = gap }, { 1, 0.3, 0.2 },
            "Ctf", "67 M", false, 4)
        flag.aim(8000, 0, 145)
        flag.frame(controller, 4)
        return flag.projected.y
    end
    near(setGap(145), 540 - 82.5, "following the carrier retains clearance")
    assert(setGap(nil) > 510, "drop clears the carry offset on the reused widget")
    local words = parts.MJOLNIRWaypointWords
    words.desired = 752
    assert(flag.point(controller, { x = 0, y = 5000, z = 0 }, { 1, 1, 1 }, "Ctf", "123 M  POR ENCIMA DE TI", false, 5))
    near(words.RenderScale.X, 0.5, "both halves of the caption clear the edge")
    words.desired = 100
    assert(flag.point(controller, { x = 0, y = 1000, z = 0 }, { 1, 1, 1 }, "Ctf", "10 M", false, 6))
    near(words.RenderScale.X, 1, "a shorter label recovers its ordinary size")

    -- Measure the actual line under the badge, including the split widget's
    -- scale. The right seat starts halfway across the full viewport.
    for _, bounds in ipairs({ false, { x = 0.5, y = 0, width = 0.5, height = 1 },
                              { x = 0, y = 0.5, width = 1, height = 0.5 } }) do
        local mark = dofile("mods/MJOLNIRHud/Scripts/waypoint.lua").new(error, bounds, fit)
        local left, width = bounds and bounds.x * 1920 or 0, bounds and bounds.width * 1920 or 1920
        assert(mark.point(controller, { x = 100, y = 0, z = 0 }, { 1, 1, 1 }, "Ctf", "1 M", false, 0))
        local caption = parts.MJOLNIRWaypointWords
        -- At these two bearings on Turf even moving the caption above
        -- the badge could put PLANT on a weapon shortcut or grenade count.
        local height = bounds and bounds.height * 1080 or 1080
        local function delivery(y, goal)
            local post = { x = -1000, y = y, z = 0, goal = goal }
            assert(mark.point(controller, post, { 1, 1, 1 }, "Ctf", "PLANT 70 M", false, 0))
            mark.frame(controller, 0)
            return mark.projected
        end
        for _, y in ipairs({ -2700, 2700 }) do
            local spot = delivery(y, true)
            if height == 540 then
                assert(spot.y <= height * 0.65, "direction clears both split HUD readouts")
                near((spot.x - width / 2) / (spot.y - height / 2), y / 1000, "same bearing")
                near(delivery(y, nil).y, height * 0.82, "drop restores the loose flag margin")
            elseif not bounds then
                near(spot.y, height * .7, "full view clears the lower readouts")
                near((spot.x - width / 2) / (spot.y - height / 2), y / 1000, "same full-view bearing")
                near(delivery(y, nil).y, height * .7, "loose flag also clears the weapon")
            else
                near(spot.x, y < 0 and width * .08 or width * .92, "vertical split side margin")
            end
        end
        near(delivery(0, true).y, height * 0.82, "straight behind still fits between readouts")
        for _, y in ipairs({ -9000, 9000 }) do
            local line = y < 0 and "RETURN 123 M ABOVE" or "REGRESA 123 M ARRIBA"
            caption.desired = y < 0 and 580 or 752
            assert(mark.point(controller, { x = 3000, y = y, z = 0 }, { 1, 1, 1 }, "Ctf", line, false, 1))
            mark.frame(controller, 1)
            local half = caption.desired * caption.RenderScale.X * widgetScale * (1080 / 2160) / 2
            assert(y < 0 and screenX < left + width / 4 or y > 0 and screenX > left + 3 * width / 4)
            assert(screenX - half >= left and screenX + half <= left + width, line .. " crosses its viewport")
        end
    end
end
exercisePointer(true)
exercisePointer(false)

print("Waypoint: projection, edges, behind the camera, labels, fading and failure passed")
