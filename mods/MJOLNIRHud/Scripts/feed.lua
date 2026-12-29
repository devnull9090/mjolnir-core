-- MJOLNIR HUD: the kill feed's rows (docs/multiplayer_hud.md).
--
-- Every line that reaches the feed (a kill, a suicide, a join, a medal ...)
-- is one entry pushed here. WBP_MJOLNIRKillFeed has a pool of ROWS rows, all
-- at one anchor; an entry borrows a row for its life and is stacked by its
-- render translation, newest at the bottom.
--
-- A row slides in from the left as it fades in, rises when a newer one
-- arrives, and fades out after HOLD seconds; when more than VISIBLE lines
-- are up, the oldest leaves at once. Every pose is a function of the time
-- alone, never of the frames between: the per-frame hook can run twice in a
-- frame (once per player controller) or not at all, and the poll draws the
-- same picture.
--
-- An entry: { lead, leadColor, leadAvatar, weapon (the game's texture path),
-- glyph, glyphColor, weaponGlyph, mod, modColor, tail, tailColor,
-- tailAvatar, note, accent, you (a gold rim: the line names the local
-- player), hold }. The avatars are textures (Scripts/hubnames.lua).

local Feed = {}

Feed.ROWS = 7          -- FeedEdge0..6
Feed.VISIBLE = 6
Feed.STEP = 48         -- a row's 40 plus its 2+2 rim, and a gap
Feed.HOLD = 6
Feed.ENTER = 0.28
Feed.EXIT = 0.5
Feed.FAST_EXIT = 0.18  -- the oldest, pushed out by a seventh line
Feed.MOVE = 0.24
Feed.FLASH = 0.8
-- A player's death waits for a kill or suicide to explain it. A fireteam
-- guest may hear the death locally a round trip before the host's kill.
-- With a host ~200 ms away that passed 0.4 s and drew both lines (#486).
Feed.DEATH_GRACE = 0.4
Feed.DEATH_GRACE_CLIENT = 1.5
local SLIDE_IN, SLIDE_OUT = 44, 28

local WEAPON_HEIGHT = 28
local GLYPH_SIZE = 26

-- ESlateVisibility
local SHOWN, COLLAPSED = 3, 1

local function clamp01(p)
    if p < 0 then return 0 elseif p > 1 then return 1 end
    return p
end

--- Ease out (cubic): fast, then settling.
function Feed.ease(p)
    p = clamp01(p)
    local q = 1 - p
    return 1 - q * q * q
end
local ease = Feed.ease

function Feed.new()
    local free = {}
    for i = 0, Feed.ROWS - 1 do free[#free + 1] = i end
    return { entries = {}, free = free, hide = {}, rows = {} }
end

local function yOf(e, t)
    local target = -e.slot * Feed.STEP
    if not e.moveAt then return target end
    local p = (t - e.moveAt) / Feed.MOVE
    if p >= 1 then return target end
    return e.moveFrom + (target - e.moveFrom) * ease(p)
end

--- Newest at the bottom: slot 0 is the newest entry.
local function relayout(state, t)
    local n = #state.entries
    for i, e in ipairs(state.entries) do
        local slot = n - i
        if e.slot == nil then
            e.slot = slot
        elseif e.slot ~= slot then
            e.moveFrom = yOf(e, t)
            e.moveAt = t
            e.slot = slot
        end
    end
end

--- How far the whole feed stands above its place (Feed.lift).
local function raised(state, t)
    local l = state.lifted
    if not l then return 0 end
    return l.from + (l.to - l.from) * ease((t - l.at) / Feed.MOVE)
end

--- Past the lines there is room for, the oldest still up starts to leave.
local function trim(state, t)
    local up = 0
    for i = #state.entries, 1, -1 do
        local o = state.entries[i]
        if t < o.leaveAt then
            up = up + 1
            if up > (state.room or Feed.VISIBLE) then
                o.leaveAt = t
                o.exit = Feed.FAST_EXIT
            end
        end
    end
end

--- Moves the feed up by `units` for what the game shows under it, or back down
--- (0). Its top stays about where it is, so it has room for fewer lines.
function Feed.lift(state, units, t)
    if units == (state.lifted and state.lifted.to or 0) then return end
    state.lifted = { from = raised(state, t), to = units, at = t }
    state.room = math.max(1, Feed.VISIBLE - math.floor(units / (Feed.STEP * (state.scale or 1)) + 0.5))
    trim(state, t)
end

local function release(state, index)
    local e = table.remove(state.entries, index)
    state.free[#state.free + 1] = e.row
    state.hide[#state.hide + 1] = e.row
end

--- Adds a line now (`t`). Returns the entry.
function Feed.push(state, e, t)
    -- No row left: the oldest goes at once.
    if #state.free == 0 then release(state, 1) end
    e.at = t
    e.leaveAt = t + (e.hold or Feed.HOLD)
    e.row = table.remove(state.free, 1)
    e.fresh = true
    state.entries[#state.entries + 1] = e
    trim(state, t)
    relayout(state, t)
    return e
end

--- Drops the lines that have finished leaving; the rest close up.
function Feed.step(state, t)
    local removed = false
    for i = #state.entries, 1, -1 do
        local e = state.entries[i]
        if t >= e.leaveAt + (e.exit or Feed.EXIT) then
            release(state, i)
            removed = true
        end
    end
    if removed then relayout(state, t) end
end

--- Where an entry is drawn: x, y (render translation), opacity, flash (1 when
--- it has just arrived, to 0).
function Feed.pose(e, t)
    local x, alpha = 0, 1
    local pin = (t - e.at) / Feed.ENTER
    if pin < 1 then
        local k = ease(pin)
        x, alpha = -SLIDE_IN * (1 - k), k
    end
    if t >= e.leaveAt then
        local p = clamp01((t - e.leaveAt) / (e.exit or Feed.EXIT))
        alpha = alpha * (1 - p)
        x = x - SLIDE_OUT * p * p
    end
    local flash = 1 - clamp01((t - e.at) / Feed.FLASH)
    return x, yOf(e, t), alpha, flash
end

--- Whether anything is moving: entering, rising, flashing or leaving.
function Feed.busy(state, t)
    if #state.hide > 0 or (state.lifted and t - state.lifted.at < Feed.MOVE) then return true end
    if #state.entries == 0 then return false end
    for _, e in ipairs(state.entries) do
        if e.fresh or e.badgeWait or t - e.at < Feed.FLASH or (e.moveAt and t - e.moveAt < Feed.MOVE) or t >= e.leaveAt then
            return true
        end
    end
    return false
end

--------------------------------------------------------------------------------
-- Drawing
--------------------------------------------------------------------------------

local CLEAR = { R = 1, G = 1, B = 1, A = 0 }
local RIM = { R = 1.0, G = 0.80, B = 0.35, A = 0.85 }
local FILL = { R = 0.012, G = 0.03, B = 0.045, A = 0.70 }
local FLASH_FILL = { R = 0.16, G = 0.30, B = 0.40, A = 0.88 }
local FLASH_YOU = { R = 0.40, G = 0.30, B = 0.08, A = 0.88 }
local ACCENT = { R = 0.46, G = 0.79, B = 0.94, A = 1 }
local WHITE = { R = 0.92, G = 0.95, B = 1, A = 1 }

local function invoke(w, method, ...)
    return w[method](w, ...)
end

local function call(w, method, ...)
    if not w then return false end
    return pcall(invoke, w, method, ...)
end

local function color(c)
    return { SpecifiedColor = c or WHITE, ColorUseRule = 0 }
end

local function text(w, value, c)
    local shown = value ~= nil and value ~= ""
    call(w, "SetVisibility", shown and SHOWN or COLLAPSED)
    if shown then
        call(w, "SetText", FText(value))
        call(w, "SetColorAndOpacity", color(c))
    end
end

local function textureOn(image, tex, tint)
    if not tex or not call(image, "SetBrushFromTexture", tex, false) then return false end
    call(image, "SetColorAndOpacity", tint or WHITE)
    call(image, "SetRenderScale", { X = 1, Y = 1 })
    return true
end

local function glyphOn(image, Icons, name, tint)
    return name and textureOn(image, Icons.glyph(name), tint)
end

-- Shared by the small feed badge and the centre callout. Both reuse
-- images, so clear the previous glyph's tint on a full-colour medal.
local UNTINTED = { R = 1, G = 1, B = 1, A = 1 }
function Feed.badge(image, Icons, entry, t)
    entry.badgeWait = nil
    if not image then return false end
    local path = entry.medal and Icons.medalPath(entry.medal)
    if path then
        local tex = Icons.load(path, true)
        if tex and textureOn(image, tex, UNTINTED) then return true end
        if not tex and Icons.stream(image, path) then
            call(image, "SetColorAndOpacity", UNTINTED)
            call(image, "SetRenderScale", { X = 1, Y = 1 })
            if Icons.bound(image, path) then return true end
            entry.badgeWait = { path = path, next = t + 0.025, deadline = t + 0.6 }
            return false
        end
    end
    return glyphOn(image, Icons, entry.glyph, entry.glyphColor or entry.color)
end

-- Only the current owner of a slot can reveal a streamed brush. Changing
-- tiers replaces the pending path. Retiring the entry stops the checks.
function Feed.finishBadge(slot, image, Icons, entry, t)
    local pending = entry.badgeWait
    if t < pending.next then return end
    local ready = Icons.bound(image, pending.path)
    if not ready and t < pending.deadline then
        pending.next = t + 0.05
        return
    end
    entry.badgeWait = nil
    if not ready then
        local tex = Icons.load(pending.path, true)
        ready = textureOn(image, tex, UNTINTED)
            or glyphOn(image, Icons, entry.glyph, entry.glyphColor or entry.color)
    end
    call(slot, "SetVisibility", ready and SHOWN or COLLAPSED)
end

--- The game's weapon silhouette on an Image, through the game's icon
--- material, mirrored to face the victim. Returns the texture's aspect.
local function weaponOn(image, Icons, path)
    local tex = Icons.load(path)
    local mi = Icons.material()
    if not (tex and mi) then return nil end
    call(image, "SetBrushFromMaterial", mi)
    local ok, mid = call(image, "GetDynamicMaterial")
    if not (ok and mid) then return nil end
    call(mid, "SetTextureParameterValue", FName("InputTexture"), tex)
    call(mid, "SetScalarParameterValue", FName("Empty"), 0)
    call(mid, "SetScalarParameterValue", FName("Equipped"), 1)
    call(image, "SetColorAndOpacity", { R = 1, G = 1, B = 1, A = 1 })
    call(image, "SetRenderScale", { X = -1, Y = 1 })
    return Icons.aspect(tex)
end

local function box(w, name, i)
    return w[name .. i .. "Box"], w[name .. i]
end

--- A player's hub avatar beside their name (round, from the widget's
--- brush); the slot closes up without one.
local function avatarOn(w, name, i, tex)
    local slot, image = box(w, name, i)
    if tex then call(image, "SetBrushFromTexture", tex, false) end
    call(slot, "SetVisibility", tex and SHOWN or COLLAPSED)
end

--- Writes an entry's content into row `i` of the feed widget `w`.
function Feed.paint(w, i, e, Icons, t)
    call(w["FeedEdge" .. i], "SetBrushColor", e.you and RIM or CLEAR)
    call(w["FeedAccent" .. i], "SetBrushColor", e.accent or ACCENT)

    local glyphBox, glyph = box(w, "FeedGlyph", i)
    local hasGlyph = Feed.badge(glyph, Icons, e, t)
    call(glyphBox, "SetVisibility", hasGlyph and SHOWN or COLLAPSED)

    avatarOn(w, "FeedLeadAvatar", i, e.lead and e.leadAvatar)
    text(w["FeedLead" .. i], e.lead, e.leadColor)

    local weaponBox, weapon = box(w, "FeedWeapon", i)
    local width = nil
    if e.weapon then
        local aspect = weaponOn(weapon, Icons, e.weapon)
        if aspect then width = WEAPON_HEIGHT * aspect end
    end
    if not width and e.weaponGlyph and glyphOn(weapon, Icons, e.weaponGlyph, e.weaponColor) then
        width = GLYPH_SIZE + 2
    end
    call(weaponBox, "SetVisibility", width and SHOWN or COLLAPSED)
    if width then
        call(weaponBox, "SetWidthOverride", width)
        call(weaponBox, "SetHeightOverride", e.weapon and WEAPON_HEIGHT or GLYPH_SIZE + 2)
    end

    local modBox, mod = box(w, "FeedMod", i)
    local hasMod = e.mod and glyphOn(mod, Icons, e.mod, e.modColor)
    call(modBox, "SetVisibility", hasMod and SHOWN or COLLAPSED)

    avatarOn(w, "FeedTailAvatar", i, e.tail and e.tailAvatar)
    local tail = w["FeedTail" .. i]
    -- With no icon between the two text blocks, leave a word space even
    -- at 720p. Restore the normal icon gap when the row is reused.
    local ok, valid = call(tail, "IsValid")
    if ok and valid and e.tail then
        local adjacent = e.lead and not (width or hasMod or e.tailAvatar)
        call(tail.Slot, "SetPadding", { Left = adjacent and 20 or 8, Top = 0, Right = 0, Bottom = 0 })
    end
    text(tail, e.tail, e.tailColor)
    text(w["FeedNote" .. i], e.note, e.noteColor)
end

-- A rebuilt feed starts with a fresh set of rows. Only resolve Lua
-- setters if the native binding is missing or gets retired.
local function bind(d)
    if d.edge:IsValid() and d.fill:IsValid() then
        d.motion = Feed.bindWidgets(d.edge:GetAddress(), d.fill:GetAddress())
    end
end

local function bindSetters(d)
    d.offset = {}
    d.move = d.edge.SetRenderTranslation
    d.fade = d.edge.SetRenderOpacity
    d.shade = d.fill.SetBrushColor
end

local function apply(d, x, y, alpha, c)
    if d.motion then
        if Feed.moveWidgets(d.motion, x, y, alpha, c and c.R, c and c.G, c and c.B, c and c.A) then return end
        if not (d.edge:IsValid() and d.fill:IsValid()) then return end
        d.motion = nil
    end
    if not d.offset then pcall(bindSetters, d) end
    if x then
        d.offset.X, d.offset.Y = x, y
        pcall(d.move, d.edge, d.offset)
    end
    if alpha then pcall(d.fade, d.edge, alpha) end
    if c then pcall(d.shade, d.fill, c) end
end

local function rowFor(state, widget, i)
    local d = state.rows[i]
    if not d then
        d = { edge = widget["FeedEdge" .. i], fill = widget["FeedRow" .. i], color = {} }
        if Feed.bindWidgets then pcall(bind, d) end
        state.rows[i] = d
    end
    d.x, d.y, d.alpha, d.flash = nil, nil, nil, nil
    return d
end

--- One frame: hides released rows, paints new ones, and poses every row
--- that is moving. `t` is now.
function Feed.draw(state, w, t, Icons, fit)
    if #state.entries == 0 and #state.hide == 0 then return end
    Feed.step(state, t)
    for i = #state.hide, 1, -1 do
        local row = state.hide[i]
        state.hide[i] = nil
        local taken = false
        for _, e in ipairs(state.entries) do
            if e.row == row then taken = true end
        end
        if not taken then call(w["FeedEdge" .. row], "SetVisibility", COLLAPSED) end
    end
    local up = raised(state, t)
    for _, e in ipairs(state.entries) do
        local changed = e.fresh
        if e.fresh then
            e.fresh = false
            Feed.paint(w, e.row, e, Icons, t)
            e.drawn = rowFor(state, w, e.row)
            call(e.drawn.edge, "SetVisibility", SHOWN)
        elseif e.badgeWait and t >= e.badgeWait.next then
            local slot, image = box(w, "FeedGlyph", e.row)
            Feed.finishBadge(slot, image, Icons, e, t)
            changed = not e.badgeWait
        end
        -- This 2560-unit canvas starts the feed 46 units in from the
        -- left. Keep long rows clear of the reticle, including in split.
        local d = e.drawn
        if changed and fit then fit.group(d.edge, 1120, 0, 1, state.scale) end
        local x, y, alpha, flash = Feed.pose(e, t)
        if state.scale then y = y * state.scale end
        y = y - up
        if d.x and math.abs(d.x - x) <= 0.05 and math.abs(d.y - y) <= 0.05 then
            x, y = nil, nil
        else
            d.x, d.y = x, y
        end
        if d.alpha and math.abs(d.alpha - alpha) <= 0.004 then
            alpha = nil
        else
            d.alpha = alpha
        end
        local c
        if d.flash ~= flash then
            local hot = e.you and FLASH_YOU or FLASH_FILL
            local k = flash * flash
            c = d.color
            c.R, c.G = FILL.R + (hot.R - FILL.R) * k, FILL.G + (hot.G - FILL.G) * k
            c.B, c.A = FILL.B + (hot.B - FILL.B) * k, FILL.A + (hot.A - FILL.A) * k
            d.flash = flash
        end
        if x or alpha or c then apply(d, x, y, alpha, c) end
    end
end

return Feed
