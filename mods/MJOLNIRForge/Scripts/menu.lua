-- MJOLNIR Forge: revamped visual in-game Forge Inspector, Tools Menu &
-- Live 3-Axis Pose Telemetry Pill.
--
-- Dynamically constructs pooled, rounded military-glass UMG overlays on first
-- open (no cooked-pak dependency; collapses on hide, never removed from
-- viewport). All state, navigation, value clamping, confirmation guards,
-- visual row metadata (swatches, toggles, progress bars), telemetry formatting
-- and native dispatch live in pure Lua so everything can be unit-tested under
-- stock Lua 5.4.

local Menu = {}

Menu.METRES_PER_WU = 3.048
Menu.MAX_SHAPE_WU = 200.0
Menu.CONFIRM_SECONDS = 4.0

Menu.TABS = { "PROPERTIES", "SHAPE", "COORDS", "QUOTAS", "TOOLS" }

local TEAMS = {
    { id = 8,  name = "Neutral" },
    { id = 0,  name = "Red" },
    { id = 1,  name = "Blue" },
    { id = 2,  name = "Green" },
    { id = 3,  name = "Orange" },
    { id = 4,  name = "Purple" },
    { id = 5,  name = "Gold" },
    { id = 6,  name = "Brown" },
    { id = 7,  name = "Pink" },
    { id = -1, name = "None" },
}

local RESPAWN_PRESETS = { 0, 1, 3, 5, 10, 15, 20, 30, 45, 60, 90, 120, 150, 180, 210, 240, 255 }
local PHYSICS_NAMES = { [0] = "Normal", [1] = "Fixed", [2] = "Phased" }
local PHYSICS_BY_NAME = { normal = 0, fixed = 1, phased = 2 }
local SYMMETRY_NAMES = { [0] = "Both", [1] = "Symmetric", [2] = "Asymmetric" }
local SYMMETRY_BY_NAME = { both = 0, symmetric = 1, asymmetric = 2 }
local SHAPE_NAMES = { [0] = "None", [1] = "Sphere", [2] = "Cylinder", [3] = "Box" }
local SHAPE_BY_NAME = { none = 0, sphere = 1, cylinder = 2, box = 3 }
local SHAPE_STEPS_M = { 0.25, 0.5, 1.0, 2.0, 5.0, 10.0 }
local POS_STEPS_M = { 0.05, 0.25, 0.5, 1.0, 2.0, 5.0 }
local ANG_STEPS_DEG = { 1, 5, 15, 30, 45, 90 }
local CHANNEL_NAMES = {
    [0] = "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
    "india", "juliet", "kilo", "lima", "mike", "november", "oscar", "papa",
    "quebec", "romeo", "sierra", "tango", "uniform", "victor", "whiskey", "xray",
    "yankee", "zulu", "26", "27", "28", "29", "30", "31",
}
local INVULN_NAMES = { [0] = "Unchanged", [1] = "Normal", [2] = "Invulnerable" }
-- Exact CU4 movement_speed enum (megalo_cu4.json: 0..17).
local SPEED_LABELS = {
    [0] = "Unchanged", [1] = "0%", [2] = "25%", [3] = "50%", [4] = "75%",
    [5] = "90%", [6] = "100%", [7] = "110%", [8] = "120%", [9] = "130%",
    [10] = "140%", [11] = "150%", [12] = "160%", [13] = "170%", [14] = "180%",
    [15] = "190%", [16] = "200%", [17] = "300%",
}
local SPEED_CHOICES = {
    { id = 0,  name = "Unchanged" },
    { id = 3,  name = "50%" },
    { id = 4,  name = "75%" },
    { id = 6,  name = "100%" },
    { id = 8,  name = "120%" },
    { id = 9,  name = "130%" },
    { id = 11, name = "150%" },
    { id = 16, name = "200%" },
    { id = 17, name = "300%" },
}
local RADAR_NAMES = { [0] = "Unchanged", [1] = "Off", [2] = "Allies", [3] = "Normal", [4] = "Enhanced" }

local VISIBLE_NO_HIT_TEST = 3
local COLLAPSED = 1
local MENU_ANCHOR_X, MENU_ANCHOR_Y = 0.022, 0.155
local CARD_SCALE = 1.36
local TELE_SCALE = 1.32
local MAX_VISIBLE_ROWS = 12
local PAGE_STEP = 4
local CARD_W = 600
local LABEL_COL_W = 264
local BAR_W = 72

local function num(v, fallback)
    local n = tonumber(v)
    if n == nil or n ~= n then return fallback end
    return n
end

local function clamp(v, lo, hi)
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

local function stepListIndex(list, curId, dir, field)
    local idx = 1
    for i, item in ipairs(list) do
        local key = field and item[field] or item
        if key == curId then idx = i; break end
    end
    idx = ((idx - 1 + dir) % #list) + 1
    return list[idx]
end

local function stepSorted(presets, cur, dir)
    if dir > 0 then
        for _, v in ipairs(presets) do
            if v > cur then return v end
        end
        return presets[1]
    else
        for i = #presets, 1, -1 do
            if presets[i] < cur then return presets[i] end
        end
        return presets[#presets]
    end
end

local function parseTriple(str)
    if type(str) ~= "string" then return 0, 0, 0 end
    local a, b, c = str:match("^%s*([%-%d%.eE+]+)%s*,%s*([%-%d%.eE+]+)%s*,%s*([%-%d%.eE+]+)%s*$")
    return tonumber(a) or 0, tonumber(b) or 0, tonumber(c) or 0
end

local function hasBit(mask, bit)
    return (math.floor(mask) // (2 ^ bit)) % 2 == 1
end

local function teamName(id)
    for _, t in ipairs(TEAMS) do
        if t.id == id then return t.name end
    end
    return tostring(id)
end

local function speedName(id)
    return SPEED_LABELS[id] or ("Code " .. tostring(id))
end

local function prettyTag(tag)
    if not tag or tag == "" then return "Object" end
    tag = tag:match("([^\\/]+)$") or tag
    return (tag:gsub("[_%-]", " "):gsub("(%a)([%w]*)", function(a, b) return string.upper(a) .. b end))
end

--------------------------------------------------------------------------------
-- Revamped Pooled Visual UMG Adapter (Game Thread Only)
--------------------------------------------------------------------------------

local function defaultUiAdapter(Theme, logFn)
    local widget, ui = nil, nil
    local lastKey = nil

    local function inViewport(w)
        local ok, v = pcall(function() return w:IsInViewport() end)
        return ok and v == true
    end

    local function ensureWidget()
        if not Theme then return nil, nil end
        if Theme.valid(widget) and ui and Theme.valid(ui.title) then
            if not inViewport(widget) then
                pcall(Theme.anchorViewport, widget, 1020, MENU_ANCHOR_X, MENU_ANCHOR_Y, 0, 0, 44, 210)
            end
            if inViewport(widget) then return widget, ui end
        end
        local built, err = pcall(function()
            local UEHelpers = require("UEHelpers")
            local pc = UEHelpers.GetPlayerController()
            if not Theme.valid(pc) then error("no player controller") end
            local wbl = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
            local w = wbl:Create(pc, StaticFindObject("/Script/UMG.UserWidget"), pc)
            local tree = w.WidgetTree
            local b = Theme.builder(tree, "MJOLNIRForgeInsp")
            local C = Theme.C

            local card = b:box(C.cardBg, Theme.pad(16, 14, 16, 12), 12, 1.5, C.cardBorder)
            local rootSize = b:sized(card, CARD_W, nil)
            local vbox = b:widget("VerticalBox", "RootV")
            card:SetContent(vbox)

            -- Header strip: title + mode pill + input pill
            local hdr = b:widget("HorizontalBox", "Hdr")
            local title = b:text("FORGE INSPECTOR", 18, C.accent, "Oxanium", "Bold", 180)
            local modePill = b:pill("MONITOR", C.accentSoft, C.accent, 10, 8, 2, 5, C.accentBorder)
            local inputPill = b:pill("KB+M", C.pillOffBg, C.textSub, 10, 8, 2, 5, C.pillOffBorder)
            b:addH(hdr, b:sized(title, 260), Theme.pad(0, 0, 8, 0))
            b:addH(hdr, modePill.box, Theme.pad(0, 0, 6, 0))
            b:addH(hdr, inputPill.box)
            b:addV(vbox, hdr, Theme.pad(0, 0, 0, 8))

            -- 5 illuminated tab pills
            local tabRow = b:widget("HorizontalBox", "Tabs")
            local tabs = {}
            for i, name in ipairs(Menu.TABS) do
                local pill = b:pill(name, C.tabIdleBg, C.textSub, 11, 10, 4, 6, C.tabIdleBorder)
                b:addH(tabRow, pill.box, Theme.pad(0, 0, 6, 0))
                tabs[i] = pill
            end
            b:addV(vbox, tabRow, Theme.pad(0, 0, 0, 8))

            -- Target status bar
            local targetBox = b:box(C.cardBgDeep, Theme.pad(10, 6, 10, 6), 6, 1, C.divider)
            local targetH = b:widget("HorizontalBox", "TgtH")
            local targetDot = b:box(C.accent, Theme.pad(0, 0), 4, 0, nil)
            local targetText = b:text("", 13, C.textSub, "NormativePro", "Bold", 10)
            b:addH(targetH, b:sized(targetDot, 8, 8), Theme.pad(0, 0, 8, 0))
            b:addH(targetH, targetText)
            targetBox:SetContent(targetH)
            b:addV(vbox, targetBox, Theme.pad(0, 0, 0, 8))

            -- 12 pooled row containers with swatch + progress bar + toggle pill + value
            local rows = {}
            for i = 1, MAX_VISIBLE_ROWS do
                local rbox = b:box(C.rowIdle, Theme.pad(8, 5, 10, 5), 6, 0, C.transparent)
                local rh = b:widget("HorizontalBox", "RowH")
                rbox:SetContent(rh)

                local bar = b:box(C.transparent, Theme.pad(0, 0), 2, 0, nil)
                b:addH(rh, b:sized(bar, 3, 18), Theme.pad(0, 0, 9, 0))

                local lbl = b:text("", 14, C.text, "NormativePro", "Medium", 10)
                b:addH(rh, b:sized(lbl, LABEL_COL_W), Theme.pad(0, 0, 8, 0))

                local rightH = b:widget("HorizontalBox", "ValH")
                local swatch = b:box(C.accent, Theme.pad(0, 0), 4, 1, C.text)
                local swatchWrap = b:sized(swatch, 14, 14)
                b:addH(rightH, swatchWrap, Theme.pad(0, 0, 8, 0))

                local pbar = b:progressBar(BAR_W, 6, 3, C.trackBg, C.accent)
                b:addH(rightH, pbar.root, Theme.pad(0, 0, 8, 0))

                local togglePill = b:pill("OFF", C.pillOffBg, C.textSub, 10, 9, 2, 8, C.pillOffBorder)
                b:addH(rightH, togglePill.box, Theme.pad(0, 0, 6, 0))

                local val = b:text("", 14, C.accent, "NormativePro", "Bold", 10)
                b:addH(rightH, val)

                b:addH(rh, rightH)
                b:addV(vbox, rbox, Theme.pad(0, 1, 0, 1))
                rows[i] = {
                    box = rbox, bar = bar, label = lbl,
                    swatch = swatch, swatchWrap = swatchWrap,
                    pbar = pbar, togglePill = togglePill, value = val,
                }
            end

            local scrollHint = b:text("", 11, C.textDim, "Oxanium", "Bold", 60)
            b:addV(vbox, scrollHint, Theme.pad(6, 4, 0, 6))

            -- Footer pill prompt bar
            local footerCard = b:box(C.footerBg, Theme.pad(10, 6, 10, 6), 6, 1, C.divider)
            local footerH = b:widget("HorizontalBox", "FooterH")
            footerCard:SetContent(footerH)
            local footerSlots = {}
            for i = 1, 5 do
                local slotH = b:widget("HorizontalBox", "FSlot")
                local cap = b:pill("", C.kbmCapBg, C.text, 10, 6, 2, 4, C.kbmCapBorder)
                local act = b:text("", 10, C.textSub, "Oxanium", "Bold", 60)
                b:addH(slotH, cap.box, Theme.pad(0, 0, 5, 0))
                b:addH(slotH, act, Theme.pad(0, 0, 10, 0))
                b:addH(footerH, slotH)
                footerSlots[i] = { root = slotH, cap = cap, act = act }
            end
            b:addV(vbox, footerCard, Theme.pad(0, 4, 0, 0))

            pcall(function()
                rootSize:SetRenderTransformPivot({ X = 0, Y = 0 })
                rootSize:SetRenderScale({ X = CARD_SCALE, Y = CARD_SCALE })
            end)
            tree.RootWidget = rootSize
            Theme.anchorViewport(w, 1020, MENU_ANCHOR_X, MENU_ANCHOR_Y, 0, 0, 44, 210)
            widget = w
            ui = {
                title = title, modePill = modePill, inputPill = inputPill,
                tabs = tabs, targetDot = targetDot, targetText = targetText,
                rows = rows, scrollHint = scrollHint, footerSlots = footerSlots,
            }
        end)
        if not built then
            if logFn then logFn("inspector UI: " .. tostring(err)) end
            return nil, nil
        end
        return widget, ui
    end

    return {
        show = function(text, view)
            if not (Theme and view and view.richRows) then return false end
            local key = text .. "|" .. tostring(view.inputBadge) .. "|" .. tostring(view.modeBadge)
            if key == lastKey and Theme.valid(widget) then return true end
            local w, u = ensureWidget()
            if not (w and u) then return false end
            local C = Theme.C
            local ok = pcall(function()
                u.modePill.text:SetText(FText(view.modeBadge))
                local isMon = view.modeBadge == "MONITOR"
                Theme.styleBorder(u.modePill.box, isMon and C.accentSoft or C.pillOffBg,
                    isMon and C.accentBorder or C.pillOffBorder, 1, 5)
                u.modePill.text:SetColorAndOpacity(Theme.slate(isMon and C.accent or C.textSub))

                u.inputPill.text:SetText(FText(view.inputBadge))
                local isPad = view.inputMode == "gamepad"
                Theme.styleBorder(u.inputPill.box, isPad and C.goodSoft or C.pillOffBg,
                    isPad and C.good or C.pillOffBorder, 1, 5)
                u.inputPill.text:SetColorAndOpacity(Theme.slate(isPad and C.good or C.textSub))

                for i = 1, #Menu.TABS do
                    local pill = u.tabs[i]
                    local active = i == view.activeTabIndex
                    Theme.styleBorder(
                        pill.box,
                        active and C.tabActiveBg or C.tabIdleBg,
                        active and C.tabActiveEdge or C.tabIdleBorder,
                        active and 1.5 or 1,
                        6
                    )
                    pill.text:SetColorAndOpacity(Theme.slate(active and C.text or C.textSub))
                end

                u.targetText:SetText(FText(view.target))
                local dotCol = view.targetKind == "holding" and C.good
                    or (view.targetKind == "aiming" and C.accent or C.textDim)
                u.targetDot:SetBrushColor(dotCol)
                u.targetText:SetColorAndOpacity(Theme.slate(view.targetKind == "none" and C.textDim or C.text))

                for i = 1, MAX_VISIBLE_ROWS do
                    local r = view.richRows[i]
                    local slot = u.rows[i]
                    if r then
                        slot.label:SetText(FText(r.label))
                        if r.armed then
                            Theme.styleBorder(slot.box, C.amberSoft, C.amberBorder, 1.5, 6)
                            slot.bar:SetBrushColor(C.gold)
                            slot.label:SetColorAndOpacity(Theme.slate(C.text))
                        elseif r.selected then
                            Theme.styleBorder(slot.box, C.rowActive, C.rowActiveEdge, 1.2, 6)
                            slot.bar:SetBrushColor(C.accent)
                            slot.label:SetColorAndOpacity(Theme.slate(C.text))
                        else
                            local bg = (i % 2 == 0) and C.rowAlt or C.rowIdle
                            Theme.styleBorder(slot.box, bg, C.transparent, 0, 6)
                            slot.bar:SetBrushColor(C.transparent)
                            slot.label:SetColorAndOpacity(Theme.slate(r.enabled and C.textSub or C.textDim))
                        end

                        if r.swatch then
                            Theme.styleBorder(slot.swatch, r.swatch, C.text, 1, 4)
                            Theme.setVisible(slot.swatchWrap, true)
                        else
                            Theme.setVisible(slot.swatchWrap, false)
                        end

                        if r.progress ~= nil then
                            local barCol = C.accent
                            if r.progressWarn and r.progress >= 0.99 then barCol = C.danger
                            elseif r.progressWarn and r.progress >= 0.85 then barCol = C.gold end
                            slot.pbar:set(r.progress, barCol)
                            Theme.setVisible(slot.pbar.root, true)
                        else
                            Theme.setVisible(slot.pbar.root, false)
                        end

                        if r.toggleState ~= nil and not r.armed then
                            local on = r.toggleState == true
                            slot.togglePill.text:SetText(FText(string.upper(r.rawValue or (on and "ON" or "OFF"))))
                            Theme.styleBorder(slot.togglePill.box, on and C.pillOnBg or C.pillOffBg,
                                on and C.pillOnBorder or C.pillOffBorder, 1, 8)
                            slot.togglePill.text:SetColorAndOpacity(Theme.slate(on and C.textDark or C.textSub))
                            Theme.setVisible(slot.togglePill.box, true)
                            Theme.setVisible(slot.value, false)
                        else
                            Theme.setVisible(slot.togglePill.box, false)
                            slot.value:SetText(FText(r.displayValue or ""))
                            local vCol = r.armed and C.gold
                                or (not r.enabled and r.kind ~= "info" and C.textDim)
                                or (r.kind == "action" or r.kind == "confirm") and C.gold
                                or (r.selected and C.text or C.accent)
                            slot.value:SetColorAndOpacity(Theme.slate(vCol))
                            Theme.setVisible(slot.value, r.displayValue ~= nil and r.displayValue ~= "")
                        end

                        slot.box:SetRenderOpacity((r.enabled or r.kind == "info") and 1.0 or 0.45)
                        Theme.setVisible(slot.box, true)
                    else
                        Theme.setVisible(slot.box, false)
                    end
                end

                if view.scrollText and view.scrollText ~= "" then
                    u.scrollHint:SetText(FText(view.scrollText))
                    Theme.setVisible(u.scrollHint, true)
                else
                    Theme.setVisible(u.scrollHint, false)
                end

                for i = 1, 5 do
                    local p = view.footerPrompts and view.footerPrompts[i] or nil
                    local slot = u.footerSlots[i]
                    if p then
                        slot.cap.text:SetText(FText(p.glyph.label))
                        slot.cap.text:SetColorAndOpacity(Theme.slate(p.glyph.fg))
                        Theme.styleBorder(slot.cap.box, p.glyph.bg, p.glyph.border, 1, p.glyph.isPill and 9 or 4)
                        slot.act:SetText(FText(p.text))
                        Theme.setVisible(slot.root, true)
                    else
                        Theme.setVisible(slot.root, false)
                    end
                end

                w:SetVisibility(VISIBLE_NO_HIT_TEST)
            end)
            if ok then lastKey = key end
            return ok
        end,
        hide = function()
            if Theme and Theme.valid(widget) then
                pcall(function() widget:SetVisibility(COLLAPSED) end)
            end
            lastKey = nil
        end,
    }
end

--- Parse forge_labels.txt (one label name per line, 0-based index -> 1-based Lua table).
function Menu.parseLabels(text)
    local out = {}
    if type(text) ~= "string" or text == "" then return out end
    local body = text:gsub("\r?\n$", "")
    for line in (body .. "\n"):gmatch("([^\r\n]*)\r?\n") do
        if #out < 256 then
            out[#out + 1] = line
        end
    end
    return out
end

function Menu.new(opts)
    opts = opts or {}
    local clock = opts.now or os.clock
    local Theme = opts.theme
    local audio = opts.audio
    local ui = opts.ui or defaultUiAdapter(Theme, opts.log)
    local self = {
        openState = false,
        tabIndex = 1,
        rowIndex = 1,
        shapeStepIdx = 3, -- 1.0 m
        posStepIdx = 2,   -- 0.25 m
        angStepIdx = 3,   -- 15 deg
        shapePreview = true,
        matchLabelOnDelete = true,
        confirmId = nil,
        confirmUntil = 0,
        lastNotice = nil,
    }

    local function play(cue)
        if audio and audio.play then pcall(audio.play, cue) end
    end

    local function clearConfirm()
        self.confirmId = nil
        self.confirmUntil = 0
    end

    local function armOrRunConfirm(id, fn)
        local now = clock()
        if self.confirmId == id and now <= self.confirmUntil then
            clearConfirm()
            fn()
            play("Primary")
            return true
        end
        self.confirmId = id
        self.confirmUntil = now + Menu.CONFIRM_SECONDS
        play("Select")
        return false
    end

    function self:isOpen()  -- luacheck: ignore 431
        return self.openState
    end

    function self:isShapePreviewEnabled()  -- luacheck: ignore 431
        return self.shapePreview
    end

    function self:activeTab()  -- luacheck: ignore 431
        return Menu.TABS[self.tabIndex]
    end

    function self:open(tabName)  -- luacheck: ignore 431
        if tabName then
            for i, t in ipairs(Menu.TABS) do
                if t == tabName then self.tabIndex = i; break end
            end
        end
        self.openState = true
        clearConfirm()
        play("Open")
    end

    function self:close(silent)  -- luacheck: ignore 431
        -- Never touch UMG widgets here: close() may run off the game thread
        -- from RegisterKeyBind; sync() hides the widget on the game thread.
        local was = self.openState
        self.openState = false
        clearConfirm()
        if was and not silent then play("Back") end
    end

    function self:toggle()  -- luacheck: ignore 431
        if self.openState then self:close() else self:open() end
    end

    function self:setTab(index)  -- luacheck: ignore 431
        local nextIdx = ((index - 1) % #Menu.TABS) + 1
        if nextIdx ~= self.tabIndex then
            self.tabIndex = nextIdx
            self.rowIndex = 1
            clearConfirm()
            play("Tab")
        end
    end

    local function callSetProp(native, field, value, legacyAction)
        if native and native.set_property then
            native.set_property(field, value)
            return true
        elseif legacyAction and native and native[legacyAction] then
            native[legacyAction]()
            return true
        end
        return false
    end

    function self:buildRows(state, labels, palette)  -- luacheck: ignore 431
        state = state or {}
        labels = labels or {}
        palette = palette or {}
        local tab = self:activeTab()
        local editing = state.editing == "1"
        local hasTarget = editing and ((state.held and state.held ~= "ffffffff") or (state.cursor and state.cursor ~= "ffffffff"))
        local hasProps = hasTarget and state.team ~= nil
        local isHost = state.is_client ~= "1"
        local isPad = state.input_mode == "gamepad"
        local actionCap = isPad and "[A]" or "[ENTER]"
        local confirmCap = isPad and "[A x2]" or "[ENTER x2]"
        local monitorHint = isPad and "D-PAD ↑" or "B"
        local rows = {}

        if tab == "PROPERTIES" then
            if not hasProps then
                rows[#rows + 1] = {
                    id = "no_target",
                    label = editing and "Aim at or hold a Forge object" or ("Switch to Monitor mode [" .. monitorHint .. "] to inspect objects"),
                    value = "",
                    enabled = false,
                    kind = "info",
                }
                return rows
            end

            local phys = PHYSICS_BY_NAME[state.physics or "normal"] or 0
            rows[#rows + 1] = {
                id = "physics",
                label = "Physics",
                value = PHYSICS_NAMES[phys] or "Normal",
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    local nxt = (phys + dir) % 3
                    callSetProp(native, "physics", nxt, "physics")
                end,
            }

            local teamId = num(state.team_id, nil)
            if teamId == nil then
                for _, t in ipairs(TEAMS) do
                    if string.lower(t.name) == string.lower(state.team or "neutral") then teamId = t.id; break end
                end
                if teamId == nil then teamId = 8 end
            end
            rows[#rows + 1] = {
                id = "team",
                label = "Team",
                value = teamName(teamId),
                swatch = Theme and Theme.teamSwatch and Theme.teamSwatch(teamId) or nil,
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    local chosen = stepListIndex(TEAMS, teamId, dir, "id")
                    callSetProp(native, "team", chosen.id, "team")
                end,
            }

            local labelId = num(state.label_id, -1)
            local labelText = "None"
            if labelId >= 0 then
                local fromList = labels[labelId + 1]
                local shown = (fromList and fromList ~= "") and fromList or (state.label and state.label ~= "" and state.label or "(unnamed)")
                labelText = string.format("%s (#%d)", shown, labelId)
            end
            local labelCount = math.max(#labels, num(state.label_count, 0))
            rows[#rows + 1] = {
                id = "label",
                label = "Megalo Label",
                value = labelText,
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    if labelCount <= 0 then
                        callSetProp(native, "label", -1, "label")
                        return
                    end
                    local span = labelCount + 1
                    local pos = (labelId + 1 + dir) % span
                    callSetProp(native, "label", pos - 1, "label")
                end,
            }

            local respawn = clamp(math.floor(num(state.respawn, 0)), 0, 255)
            rows[#rows + 1] = {
                id = "respawn",
                label = "Respawn Time",
                value = respawn == 0 and "Default (0 s)" or (respawn .. " s"),
                progress = respawn / 255,
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    local nxt = stepSorted(RESPAWN_PRESETS, respawn, dir)
                    callSetProp(native, "respawn", nxt, "respawn")
                end,
                activate = function(_, native)
                    callSetProp(native, "respawn", 0, "respawn")
                end,
            }

            local order = clamp(math.floor(num(state.order, 0)), -128, 127)
            rows[#rows + 1] = {
                id = "order",
                label = "Spawn Order",
                value = tostring(order),
                enabled = true,
                kind = "number",
                adjust = function(dir, _, native)
                    callSetProp(native, "order", clamp(order + dir, -128, 127), "order")
                end,
                activate = function(_, native)
                    callSetProp(native, "order", 0, "order")
                end,
            }

            local color = clamp(math.floor(num(state.color, -1)), -1, 7)
            rows[#rows + 1] = {
                id = "color",
                label = "Primary Color",
                value = color < 0 and "Default" or ("Color " .. color),
                swatch = Theme and Theme.colorSwatch and Theme.colorSwatch(color) or nil,
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    local nxt = ((color + 1 + dir) % 9) - 1
                    callSetProp(native, "color", nxt)
                end,
            }

            local sym = SYMMETRY_BY_NAME[state.symmetry or "both"] or 0
            rows[#rows + 1] = {
                id = "symmetry",
                label = "Symmetry",
                value = SYMMETRY_NAMES[sym] or "Both",
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    callSetProp(native, "symmetry", (sym + dir) % 3)
                end,
            }

            local function addBoolRow(id, label, fieldName, curOn)
                rows[#rows + 1] = {
                    id = id,
                    label = label,
                    value = curOn and "Yes" or "No",
                    toggleState = curOn == true,
                    enabled = true,
                    kind = "toggle",
                    adjust = function(_, _, native)
                        callSetProp(native, fieldName, curOn and 0 or 1)
                    end,
                    activate = function(_, native)
                        callSetProp(native, fieldName, curOn and 0 or 1)
                    end,
                }
            end

            addBoolRow("place_at_start", "Place at Start", "place_at_start", state.place_at_start ~= "0")
            addBoolRow("game_specific", "Game-Specific", "game_specific", state.game_specific == "1")
            addBoolRow("unique_spawn", "Unique Spawn", "unique_spawn", state.unique_spawn == "1")
            addBoolRow("shortcut", "Shortcut Object", "shortcut", state.shortcut == "1")

            local mpType = math.floor(num(state.mp_type, 0))
            if mpType == 1 then
                local clips = clamp(math.floor(num(state.spare_clips, 0)), 0, 255)
                rows[#rows + 1] = {
                    id = "spare_clips",
                    label = "Spare Clips",
                    value = tostring(clips),
                    progress = math.min(1, clips / 10),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        callSetProp(native, "spare_clips", clamp(clips + dir, 0, 255))
                    end,
                }
            elseif mpType >= 12 and mpType <= 14 then
                local chId = clamp(math.floor(num(state.channel_id, 0)), 0, 31)
                rows[#rows + 1] = {
                    id = "channel",
                    label = "Teleporter Channel",
                    value = string.upper(state.channel or CHANNEL_NAMES[chId] or tostring(chId)),
                    enabled = true,
                    kind = "choice",
                    adjust = function(dir, _, native)
                        callSetProp(native, "channel", (chId + dir) % 32, "channel")
                    end,
                }
                local passMask = math.floor(num(state.tp_pass, 0))
                local passFlags = {
                    { id = "tp_players", bit = 0, label = "Allow Players",       allowed = not hasBit(passMask, 0) },
                    { id = "tp_light",   bit = 1, label = "Allow Light Vehicles", allowed = hasBit(passMask, 1) },
                    { id = "tp_heavy",   bit = 2, label = "Allow Heavy Vehicles", allowed = hasBit(passMask, 2) },
                    { id = "tp_flying",  bit = 3, label = "Allow Flying",        allowed = hasBit(passMask, 3) },
                    { id = "tp_proj",    bit = 4, label = "Allow Projectiles",   allowed = hasBit(passMask, 4) },
                }
                for _, pf in ipairs(passFlags) do
                    rows[#rows + 1] = {
                        id = pf.id,
                        label = pf.label,
                        value = pf.allowed and "Yes" or "No",
                        toggleState = pf.allowed == true,
                        enabled = true,
                        kind = "toggle",
                        adjust = function(_, _, native)
                            callSetProp(native, "tp_pass_toggle", pf.bit)
                        end,
                        activate = function(_, native)
                            callSetProp(native, "tp_pass_toggle", pf.bit)
                        end,
                    }
                end
            elseif mpType == 19 then
                local loc = clamp(math.floor(num(state.location_name, -1)), -1, 254)
                rows[#rows + 1] = {
                    id = "location",
                    label = "Location Index",
                    value = loc < 0 and "None" or tostring(loc),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        callSetProp(native, "location", clamp(loc + dir, -1, 254))
                    end,
                    activate = function(_, native)
                        callSetProp(native, "location", -1)
                    end,
                }
            end

        elseif tab == "SHAPE" then
            if not hasProps then
                rows[#rows + 1] = {
                    id = "no_target",
                    label = editing and "Aim at or hold a Forge object" or ("Switch to Monitor mode [" .. monitorHint .. "] to edit shapes"),
                    value = "",
                    enabled = false,
                    kind = "info",
                }
                return rows
            end

            local stype = SHAPE_BY_NAME[state.shape_type or "none"] or 0
            local w = clamp(num(state.shape_w, 0), 0, Menu.MAX_SHAPE_WU)
            local l = clamp(num(state.shape_l, 0), 0, Menu.MAX_SHAPE_WU)
            local top = clamp(num(state.shape_top, 0), 0, Menu.MAX_SHAPE_WU)
            local bot = clamp(num(state.shape_bot, 0), 0, Menu.MAX_SHAPE_WU)
            local stepM = SHAPE_STEPS_M[self.shapeStepIdx]
            local stepWu = stepM / Menu.METRES_PER_WU

            local function applyShape(native, ty, nw, nl, ntop, nbot)
                if native and native.set_shape then
                    native.set_shape(ty, clamp(nw, 0, Menu.MAX_SHAPE_WU), clamp(nl, 0, Menu.MAX_SHAPE_WU),
                        clamp(ntop, 0, Menu.MAX_SHAPE_WU), clamp(nbot, 0, Menu.MAX_SHAPE_WU))
                end
            end

            rows[#rows + 1] = {
                id = "shape_type",
                label = "Boundary Shape",
                value = SHAPE_NAMES[stype] or "None",
                enabled = true,
                kind = "choice",
                adjust = function(dir, _, native)
                    local nxt = (stype + dir) % 4
                    local nw, nl, ntop, nbot = w, l, top, bot
                    if nxt ~= 0 and nw <= 0.01 then nw = 2.0 end
                    if nxt == 3 and nl <= 0.01 then nl = 2.0 end
                    if (nxt == 2 or nxt == 3) and ntop <= 0.01 and nbot <= 0.01 then ntop = 2.0 end
                    applyShape(native, nxt, nw, nl, ntop, nbot)
                end,
            }

            if stype >= 1 then
                rows[#rows + 1] = {
                    id = "shape_w",
                    label = stype == 3 and "Width" or "Radius",
                    value = string.format("%.2f m", w * Menu.METRES_PER_WU),
                    progress = math.min(1, (w * Menu.METRES_PER_WU) / 50.0),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        applyShape(native, stype, w + dir * stepWu, l, top, bot)
                    end,
                }
            end
            if stype == 3 then
                rows[#rows + 1] = {
                    id = "shape_l",
                    label = "Length",
                    value = string.format("%.2f m", l * Menu.METRES_PER_WU),
                    progress = math.min(1, (l * Menu.METRES_PER_WU) / 50.0),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        applyShape(native, stype, w, l + dir * stepWu, top, bot)
                    end,
                }
            end
            if stype == 2 or stype == 3 then
                rows[#rows + 1] = {
                    id = "shape_top",
                    label = "Top Height",
                    value = string.format("%.2f m", top * Menu.METRES_PER_WU),
                    progress = math.min(1, (top * Menu.METRES_PER_WU) / 30.0),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        applyShape(native, stype, w, l, top + dir * stepWu, bot)
                    end,
                }
                rows[#rows + 1] = {
                    id = "shape_bot",
                    label = "Bottom Depth",
                    value = string.format("%.2f m", bot * Menu.METRES_PER_WU),
                    progress = math.min(1, (bot * Menu.METRES_PER_WU) / 30.0),
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        applyShape(native, stype, w, l, top, bot + dir * stepWu)
                    end,
                }
            end

            rows[#rows + 1] = {
                id = "shape_step",
                label = "Size Step",
                value = string.format("%g m", stepM),
                enabled = true,
                kind = "choice",
                adjust = function(dir)
                    self.shapeStepIdx = ((self.shapeStepIdx - 1 + dir) % #SHAPE_STEPS_M) + 1
                end,
            }
            rows[#rows + 1] = {
                id = "shape_preview",
                label = "Boundary Preview",
                value = self.shapePreview and "On" or "Off",
                toggleState = self.shapePreview == true,
                enabled = true,
                kind = "toggle",
                adjust = function() self.shapePreview = not self.shapePreview end,
                activate = function() self.shapePreview = not self.shapePreview end,
            }
            rows[#rows + 1] = {
                id = "shape_clear",
                label = "Clear Shape",
                value = actionCap,
                enabled = stype ~= 0,
                kind = "action",
                activate = function(_, native)
                    applyShape(native, 0, 0, 0, 0, 0)
                end,
            }

        elseif tab == "COORDS" then
            local px, py, pz = parseTriple(state.target_pos)
            local yaw, pitch, roll = parseTriple(state.target_rot)
            local pStepM = POS_STEPS_M[self.posStepIdx]
            local pStepWu = pStepM / Menu.METRES_PER_WU
            local aStep = ANG_STEPS_DEG[self.angStepIdx]
            local canPose = hasTarget and state.target_pos ~= nil
            local isCarriedMarker = state.held == "fffffffe"
            local canMovePos = canPose and not isCarriedMarker

            local function nudge(native, dx, dy, dz, dyaw, dpitch, droll)
                if native and native.nudge_transform then
                    native.nudge_transform(dx, dy, dz, dyaw, dpitch, droll, -1)
                end
            end

            local function setAbsTransform(native, xWu, yWu, zWu, yDeg, pDeg, rDeg, mask)
                if native and native.set_transform then
                    native.set_transform(xWu, yWu, zWu, yDeg, pDeg, rDeg, mask)
                end
            end

            local function snapAxisM(valM, step)
                return math.floor(valM / step + 0.5) * step
            end

            local xWu, yWu, zWu
            if state.target_pos_wu then
                xWu, yWu, zWu = parseTriple(state.target_pos_wu)
            else
                xWu, yWu, zWu = px / Menu.METRES_PER_WU, py / Menu.METRES_PER_WU, pz / Menu.METRES_PER_WU
            end
            rows[#rows + 1] = {
                id = "pos_x",
                label = "Pos X",
                value = canPose and string.format("%.2f m", px) or "—",
                enabled = canMovePos,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, dir * pStepWu, 0, 0, 0, 0, 0) end,
                activate = function(_, native)
                    setAbsTransform(native, snapAxisM(px, pStepM) / Menu.METRES_PER_WU, yWu, zWu, yaw, pitch, roll, 1)
                end,
            }
            rows[#rows + 1] = {
                id = "pos_y",
                label = "Pos Y",
                value = canPose and string.format("%.2f m", py) or "—",
                enabled = canMovePos,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, 0, dir * pStepWu, 0, 0, 0, 0) end,
                activate = function(_, native)
                    setAbsTransform(native, xWu, snapAxisM(py, pStepM) / Menu.METRES_PER_WU, zWu, yaw, pitch, roll, 1)
                end,
            }
            rows[#rows + 1] = {
                id = "pos_z",
                label = "Pos Z",
                value = canPose and string.format("%.2f m", pz) or "—",
                enabled = canMovePos,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, 0, 0, dir * pStepWu, 0, 0, 0) end,
                activate = function(_, native)
                    setAbsTransform(native, xWu, yWu, snapAxisM(pz, pStepM) / Menu.METRES_PER_WU, yaw, pitch, roll, 1)
                end,
            }
            local function fmtDeg(d)
                if math.abs(d) < 0.05 then d = 0 end
                return string.format("%.1f°", d)
            end
            rows[#rows + 1] = {
                id = "rot_yaw",
                label = "Yaw",
                value = canPose and fmtDeg(yaw) or "—",
                enabled = canPose,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, 0, 0, 0, dir * aStep, 0, 0) end,
                activate = function(_, native)
                    setAbsTransform(native, xWu, yWu, zWu, 0, pitch, roll, 2)
                end,
            }
            rows[#rows + 1] = {
                id = "rot_pitch",
                label = "Pitch",
                value = canPose and fmtDeg(pitch) or "—",
                enabled = canPose,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, 0, 0, 0, 0, dir * aStep, 0) end,
                activate = function(_, native)
                    setAbsTransform(native, xWu, yWu, zWu, yaw, 0, roll, 2)
                end,
            }
            rows[#rows + 1] = {
                id = "rot_roll",
                label = "Roll",
                value = canPose and fmtDeg(roll) or "—",
                enabled = canPose,
                kind = "number",
                adjust = function(dir, _, native) nudge(native, 0, 0, 0, 0, 0, dir * aStep) end,
                activate = function(_, native)
                    setAbsTransform(native, xWu, yWu, zWu, yaw, pitch, 0, 2)
                end,
            }
            rows[#rows + 1] = {
                id = "pos_step",
                label = "Position Step",
                value = string.format("%g m", pStepM),
                enabled = true,
                kind = "choice",
                adjust = function(dir)
                    self.posStepIdx = ((self.posStepIdx - 1 + dir) % #POS_STEPS_M) + 1
                end,
            }
            rows[#rows + 1] = {
                id = "ang_step",
                label = "Angle Step",
                value = string.format("%d°", aStep),
                enabled = true,
                kind = "choice",
                adjust = function(dir)
                    self.angStepIdx = ((self.angStepIdx - 1 + dir) % #ANG_STEPS_DEG) + 1
                end,
            }
            local localAxes = state.axes_mode == "local"
            rows[#rows + 1] = {
                id = "axes_mode",
                label = "Rotation Axes",
                value = localAxes and "Local" or "Global",
                toggleState = localAxes,
                enabled = editing,
                kind = "toggle",
                adjust = function(_, _, native)
                    if native and native.axes_mode then native.axes_mode(localAxes and 0 or 1) end
                end,
                activate = function(_, native)
                    if native and native.axes_mode then native.axes_mode(localAxes and 0 or 1) end
                end,
            }
            local snapVal = num(state.rotation_snap, 0)
            rows[#rows + 1] = {
                id = "rotation_snap",
                label = "Rotation Snap",
                value = snapVal == 0 and "Off" or (snapVal .. "°"),
                enabled = editing,
                kind = "action",
                adjust = function(_, _, native) if native and native.rotation_snap then native.rotation_snap() end end,
                activate = function(_, native) if native and native.rotation_snap then native.rotation_snap() end end,
            }
            local gridVal = num(state.grid_m, 0)
            rows[#rows + 1] = {
                id = "grid",
                label = "Position Grid",
                value = gridVal == 0 and "Off" or string.format("%g m", gridVal),
                enabled = editing,
                kind = "action",
                adjust = function(_, _, native) if native and native.grid then native.grid() end end,
                activate = function(_, native) if native and native.grid then native.grid() end end,
            }
            rows[#rows + 1] = {
                id = "reset_rotation",
                label = "Reset Rotation",
                value = actionCap,
                enabled = canPose,
                kind = "action",
                activate = function(_, native)
                    if native and native.reset_rotation then native.reset_rotation() end
                end,
            }
            local holding = editing and state.held ~= nil and state.held ~= "ffffffff"
            rows[#rows + 1] = {
                id = "drop_fixed",
                label = "Drop Frozen (Fixed)",
                value = actionCap,
                enabled = holding,
                kind = "action",
                activate = function(_, native)
                    if native and native.drop_fixed then native.drop_fixed() end
                end,
            }

        elseif tab == "QUOTAS" then
            local hasQuota = editing and state.target_flat ~= nil and num(state.target_flat, -1) >= 0
            local qmin = clamp(math.floor(num(state.quota_min, 0)), 0, 255)
            local qmax = clamp(math.floor(num(state.quota_max, 0)), 0, 255)
            local placed = clamp(math.floor(num(state.quota_placed, 0)), 0, 255)
            local limit = math.max(0, math.floor(num(state.quota_limit, 0)))
            local price = math.max(0, math.floor(num(state.quota_price, 0)))
            local maxUpper = limit > 0 and math.min(limit, 255) or 255

            if not hasQuota then
                rows[#rows + 1] = {
                    id = "no_quota",
                    label = editing and "Aim at or hold a placed object for quotas" or ("Switch to Monitor mode [" .. monitorHint .. "] to edit quotas"),
                    value = "",
                    enabled = false,
                    kind = "info",
                }
            else
                rows[#rows + 1] = {
                    id = "quota_min",
                    label = "Run-Time Minimum",
                    value = tostring(qmin),
                    progress = placed > 0 and (qmin / placed) or 0,
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        local nxt = clamp(qmin + dir, 0, placed)
                        if native and native.set_quota then native.set_quota(nxt, qmax) end
                    end,
                }
                rows[#rows + 1] = {
                    id = "quota_max",
                    label = "Run-Time Maximum",
                    value = tostring(qmax),
                    progress = maxUpper > 0 and (qmax / maxUpper) or 0,
                    enabled = true,
                    kind = "number",
                    adjust = function(dir, _, native)
                        local nxt = clamp(qmax + dir, placed, maxUpper)
                        if native and native.set_quota then native.set_quota(qmin, nxt) end
                    end,
                }
                rows[#rows + 1] = {
                    id = "quota_placed",
                    label = "Placed / Palette Limit",
                    value = limit > 0 and string.format("%d / %d", placed, limit) or string.format("%d / Unlimited", placed),
                    progress = limit > 0 and clamp(placed / limit, 0, 1) or nil,
                    progressWarn = limit > 0,
                    enabled = false,
                    kind = "info",
                }
                rows[#rows + 1] = {
                    id = "quota_price",
                    label = "Unit Cost",
                    value = "$" .. tostring(price),
                    enabled = false,
                    kind = "info",
                }
                local tv = num(state.target_variant, -1)
                if tv >= 0 then
                    rows[#rows + 1] = {
                        id = "quota_variant",
                        label = "Object Variant",
                        value = "#" .. tostring(tv + 1),
                        enabled = false,
                        kind = "info",
                    }
                end
            end
            local budget = math.floor(num(state.budget, 0))
            local spent = math.floor(num(state.spent, 0))
            rows[#rows + 1] = {
                id = "map_budget",
                label = "Map Budget",
                value = budget > 0 and string.format("$%d / $%d", spent, budget) or "Unlimited",
                progress = budget > 0 and clamp(spent / budget, 0, 1) or nil,
                progressWarn = budget > 0,
                enabled = false,
                kind = "info",
            }

        elseif tab == "TOOLS" then
            local isReach = state.pad_preset == "reach"
            rows[#rows + 1] = {
                id = "pad_preset",
                label = "Controller Layout",
                value = isReach and "Reach Classic" or "Hybrid",
                enabled = true,
                kind = "choice",
                adjust = function(_, _, native)
                    if native and native.set_pad_preset then
                        native.set_pad_preset(isReach and 0 or 1)
                    end
                end,
                activate = function(_, native)
                    if native and native.set_pad_preset then
                        native.set_pad_preset(isReach and 0 or 1)
                    end
                end,
            }
            rows[#rows + 1] = {
                id = "delete_match_label",
                label = "Delete All: Match Label",
                value = self.matchLabelOnDelete and "Yes" or "No",
                toggleState = self.matchLabelOnDelete == true,
                enabled = true,
                kind = "toggle",
                adjust = function() self.matchLabelOnDelete = not self.matchLabelOnDelete end,
                activate = function() self.matchLabelOnDelete = not self.matchLabelOnDelete end,
            }
            rows[#rows + 1] = {
                id = "delete_all_type",
                label = "Delete All of Target Type",
                value = confirmCap,
                enabled = hasTarget,
                kind = "confirm",
                activate = function(_, native)
                    armOrRunConfirm("delete_all_type", function()
                        if native and native.delete_all_type then native.delete_all_type(self.matchLabelOnDelete) end
                    end)
                end,
            }
            local selIdx = num(state.selected, -1)
            local selRow = selIdx >= 0 and palette[selIdx + 1] or nil
            local catSuffix = selRow and selRow.group and (" (" .. string.upper(selRow.group) .. ")") or ""
            rows[#rows + 1] = {
                id = "delete_all_palette",
                label = "Delete All in Category" .. catSuffix,
                value = confirmCap,
                enabled = editing and #palette > 0,
                kind = "confirm",
                activate = function(_, native)
                    armOrRunConfirm("delete_all_palette", function()
                        if native and native.delete_all_palette then native.delete_all_palette(-1) end
                    end)
                end,
            }
            rows[#rows + 1] = {
                id = "new_round",
                label = "Start New Round",
                value = confirmCap,
                enabled = true,
                kind = "confirm",
                activate = function(_, native)
                    armOrRunConfirm("new_round", function()
                        if native and native.new_round then native.new_round() end
                    end)
                end,
            }
            local megaloOn = state.megalo_triggers == "1"
            rows[#rows + 1] = {
                id = "megalo_triggers",
                label = "Live Megalo Scripts (Test)",
                value = megaloOn and "On" or "Off",
                toggleState = megaloOn,
                enabled = editing,
                kind = "toggle",
                adjust = function(_, _, native)
                    if native and native.megalo_triggers then native.megalo_triggers(megaloOn and 0 or 1) end
                end,
                activate = function(_, native)
                    if native and native.megalo_triggers then native.megalo_triggers(megaloOn and 0 or 1) end
                end,
            }

            local varValid = state.var_valid == "1" and isHost
            local editMode = math.floor(num(state.var_edit_mode, 0))
            rows[#rows + 1] = {
                id = "var_edit_mode",
                label = "Edit Mode (Host)",
                value = editMode == 1 and "Leader Only" or "All Players",
                toggleState = editMode == 1,
                enabled = varValid,
                kind = "toggle",
                adjust = function(_, _, native)
                    if native and native.set_variant then native.set_variant("edit_mode", editMode == 1 and 0 or 1) end
                end,
                activate = function(_, native)
                    if native and native.set_variant then native.set_variant("edit_mode", editMode == 1 and 0 or 1) end
                end,
            }
            local varRespawn = clamp(math.floor(num(state.var_respawn, 5)), 0, 60)
            rows[#rows + 1] = {
                id = "var_respawn",
                label = "Monitor Respawn (Host)",
                value = varRespawn .. " s",
                progress = varRespawn / 60,
                enabled = varValid,
                kind = "number",
                adjust = function(dir, _, native)
                    local nxt = clamp(varRespawn + dir * 5, 0, 60)
                    if native and native.set_variant then native.set_variant("respawn_time", nxt) end
                end,
            }
            local openVoice = state.var_open_voice == "1"
            rows[#rows + 1] = {
                id = "var_open_voice",
                label = "Open Channel Voice (Host)",
                value = openVoice and "On" or "Off",
                toggleState = openVoice,
                enabled = varValid,
                kind = "toggle",
                adjust = function(_, _, native)
                    if native and native.set_variant then native.set_variant("open_voice", openVoice and 0 or 1) end
                end,
                activate = function(_, native)
                    if native and native.set_variant then native.set_variant("open_voice", openVoice and 0 or 1) end
                end,
            }
            local reqAll = state.var_requires_all == "1"
            rows[#rows + 1] = {
                id = "var_requires_all",
                label = "Require All Objects (Host)",
                value = reqAll and "On" or "Off",
                toggleState = reqAll,
                enabled = varValid,
                kind = "toggle",
                adjust = function(_, _, native)
                    if native and native.set_variant then native.set_variant("requires_all", reqAll and 0 or 1) end
                end,
                activate = function(_, native)
                    if native and native.set_variant then native.set_variant("requires_all", reqAll and 0 or 1) end
                end,
            }
            local invuln = clamp(math.floor(num(state.var_editor_invuln, 0)), 0, 2)
            rows[#rows + 1] = {
                id = "var_editor_invuln",
                label = "Monitor Invulnerable (Host)",
                value = INVULN_NAMES[invuln] or "Unchanged",
                enabled = varValid,
                kind = "choice",
                adjust = function(dir, _, native)
                    if native and native.set_variant then native.set_variant("editor_invuln", (invuln + dir) % 3) end
                end,
            }
            local spd = math.floor(num(state.var_editor_speed, 0))
            rows[#rows + 1] = {
                id = "var_editor_speed",
                label = "Monitor Speed (Host)",
                value = speedName(spd),
                enabled = varValid,
                kind = "choice",
                adjust = function(dir, _, native)
                    local chosen = stepListIndex(SPEED_CHOICES, spd, dir, "id")
                    if native and native.set_variant then native.set_variant("editor_speed", chosen.id) end
                end,
            }
            local radar = clamp(math.floor(num(state.var_editor_radar, 0)), 0, 4)
            rows[#rows + 1] = {
                id = "var_editor_radar",
                label = "Monitor Radar (Host)",
                value = RADAR_NAMES[radar] or "Unchanged",
                enabled = varValid,
                kind = "choice",
                adjust = function(dir, _, native)
                    if native and native.set_variant then native.set_variant("editor_radar", (radar + dir) % 5) end
                end,
            }
            rows[#rows + 1] = {
                id = "save_layout",
                label = "Save Layout",
                value = actionCap,
                enabled = isHost,
                kind = "action",
                activate = function(_, native) if native and native.save then native.save() end end,
            }
            rows[#rows + 1] = {
                id = "load_layout",
                label = "Load Saved Layout",
                value = actionCap,
                enabled = isHost,
                kind = "action",
                activate = function(_, native) if native and native.load then native.load() end end,
            }
            rows[#rows + 1] = {
                id = "revert_layout",
                label = "Revert to Map's Own Layout",
                value = confirmCap,
                enabled = isHost,
                kind = "confirm",
                activate = function(_, native)
                    armOrRunConfirm("revert_layout", function()
                        if native and native.revert then
                            if native.api_v2 then native.revert(true)
                            else native.revert() end
                        end
                    end)
                end,
            }
        end

        return rows
    end

    function self:handleInput(action, state, labels, palette, native)  -- luacheck: ignore 431
        if action == "toggle" then
            if state and state.forge == "1" and state.player ~= "-1" then
                self:toggle()
                return true
            end
            return false
        end
        if not self.openState then return false end
        if action == "close" or action == "cancel" or action == "back" then
            self:close()
            return true
        end
        if action == "alt" or action == "tertiary" then
            self:close(true)
            play("Tab")
            return "open_browser"
        end
        if action == "prev_tab" then
            self:setTab(self.tabIndex - 1)
            return true
        end
        if action == "next_tab" then
            self:setTab(self.tabIndex + 1)
            return true
        end

        local rows = self:buildRows(state, labels, palette)
        if #rows == 0 then return true end
        self.rowIndex = clamp(self.rowIndex, 1, #rows)

        if action == "up" then
            self.rowIndex = ((self.rowIndex - 2) % #rows) + 1
            clearConfirm()
            play("Nav")
            return true
        elseif action == "down" then
            self.rowIndex = (self.rowIndex % #rows) + 1
            clearConfirm()
            play("Nav")
            return true
        elseif action == "page_up" then
            self.rowIndex = clamp(self.rowIndex - PAGE_STEP, 1, #rows)
            clearConfirm()
            play("Nav")
            return true
        elseif action == "page_down" then
            self.rowIndex = clamp(self.rowIndex + PAGE_STEP, 1, #rows)
            clearConfirm()
            play("Nav")
            return true
        elseif action == "left" or action == "right" then
            local row = rows[self.rowIndex]
            if row and row.enabled and row.adjust then
                clearConfirm()
                local dir = action == "right" and 1 or -1
                row.adjust(dir, state, native)
                play(row.kind == "toggle" and "Toggle" or (dir > 0 and "StepUp" or "StepDown"))
            else
                play("Denied")
            end
            return true
        elseif action == "confirm" or action == "secondary" then
            local row = rows[self.rowIndex]
            if row and row.enabled then
                if row.activate then
                    row.activate(state, native)
                    if row.kind == "toggle" then play("Toggle")
                    elseif row.kind ~= "confirm" then play("Select") end
                elseif action == "confirm" and row.adjust then
                    row.adjust(1, state, native)
                    play(row.kind == "toggle" and "Toggle" or "StepUp")
                else
                    play("Denied")
                end
            else
                play("Denied")
            end
            return true
        end
        return false
    end

    function self:buildView(state, labels, palette, keys)  -- luacheck: ignore 431
        state = state or {}
        keys = keys or {}
        local rows = self:buildRows(state, labels, palette)
        if #rows > 0 then
            self.rowIndex = clamp(self.rowIndex, 1, #rows)
        else
            self.rowIndex = 1
        end

        local mode = state.input_mode == "gamepad" and "gamepad" or "kbm"
        local preset = state.pad_preset == "reach" and "reach" or "hybrid"
        local inputBadge = mode == "gamepad"
            and (preset == "reach" and "PAD · REACH" or "PAD · HYBRID")
            or "KB+M"
        local modeBadge = state.editing == "1" and "MONITOR" or "SPARTAN"

        local tabs = {}
        for i, name in ipairs(Menu.TABS) do
            tabs[#tabs + 1] = (i == self.tabIndex) and ("[" .. name .. "]") or (" " .. name .. " ")
        end

        local targetKind = "none"
        local targetLine = "Target: none"
        if state.held and state.held ~= "ffffffff" then
            targetKind = "holding"
            targetLine = "Holding: " .. prettyTag(state.held_tag or "object")
        elseif state.cursor and state.cursor ~= "ffffffff" then
            targetKind = "aiming"
            targetLine = "Aiming: " .. prettyTag(state.cursor_tag or "object")
        end
        if state.mp_type_name and state.mp_type_name ~= "" and state.team ~= nil then
            targetLine = targetLine .. "  (" .. state.mp_type_name .. ")"
        end

        local header = "FORGE INSPECTOR  —  " .. modeBadge
        local tabStr = table.concat(tabs, "  ")
        local footerSpecs = {
            { action = "ui_move",     text = "ROW / VALUE" },
            { action = "ui_tabs",     text = "TAB" },
            { action = "ui_alt",      text = "CREATE" },
            { action = "ui_confirm",  text = "APPLY" },
            { action = "ui_cancel",   text = "CLOSE" },
        }
        local footerPrompts, footer
        if Theme and Theme.footerPrompts then
            footerPrompts, footer = Theme.footerPrompts(footerSpecs, mode, preset, keys)
        else
            footer = string.format("[↑/↓] Row  [←/→] Value  [PG DN/UP] Tab  [ENTER] Apply  [%s] Close",
                keys.menu or "M")
        end

        local now = clock()
        if self.confirmId and now > self.confirmUntil then
            clearConfirm()
        end

        local startIdx = 1
        if #rows > MAX_VISIBLE_ROWS then
            startIdx = clamp(self.rowIndex - math.floor(MAX_VISIBLE_ROWS / 2), 1, #rows - MAX_VISIBLE_ROWS + 1)
        end
        local endIdx = math.min(#rows, startIdx + MAX_VISIBLE_ROWS - 1)

        local confirmHint = mode == "gamepad" and "[CONFIRM? PRESS A AGAIN]" or "[CONFIRM? PRESS ENTER AGAIN]"
        local lblLines, valLines, flatLines, richRows = {}, {}, { header, tabStr, targetLine, string.rep("─", 54) }, {}
        for i = startIdx, endIdx do
            local r = rows[i]
            local selected = i == self.rowIndex
            local armed = r.id == self.confirmId and now <= self.confirmUntil
            local cursor = selected and "▸ " or "  "
            local val = r.value or ""
            if armed then
                val = confirmHint
            elseif not r.enabled and r.kind ~= "info" then
                val = val .. "  (n/a)"
            elseif r.kind == "choice" or r.kind == "number" or r.kind == "toggle" then
                val = "< " .. val .. " >"
            end
            lblLines[#lblLines + 1] = cursor .. r.label
            valLines[#valLines + 1] = val
            if val ~= "" then
                flatLines[#flatLines + 1] = string.format("%s%-29s %s", cursor, r.label, val)
            else
                flatLines[#flatLines + 1] = cursor .. r.label
            end
            richRows[#richRows + 1] = {
                id = r.id,
                label = r.label,
                rawValue = r.value,
                displayValue = val,
                kind = r.kind,
                enabled = r.enabled,
                selected = selected,
                armed = armed,
                swatch = r.swatch,
                progress = r.progress,
                progressWarn = r.progressWarn,
                toggleState = r.toggleState,
            }
        end
        local scrollText = ""
        local above = startIdx - 1
        local below = #rows - endIdx
        if above > 0 or below > 0 then
            local parts = {}
            if above > 0 then parts[#parts + 1] = "▲ " .. above .. " more" end
            if below > 0 then parts[#parts + 1] = "▼ " .. below .. " more" end
            scrollText = table.concat(parts, "   ·   ")
        end

        flatLines[#flatLines + 1] = string.rep("─", 54)
        flatLines[#flatLines + 1] = footer

        return {
            header = header,
            modeBadge = modeBadge,
            inputMode = mode,
            inputBadge = inputBadge,
            activeTabIndex = self.tabIndex,
            tabs = tabStr,
            target = targetLine,
            targetKind = targetKind,
            labels = table.concat(lblLines, "\n"),
            values = table.concat(valLines, "\n"),
            richRows = richRows,
            scrollText = scrollText,
            footer = footer,
            footerPrompts = footerPrompts,
        }, flatLines
    end

    function self:formatLines(state, labels, palette, keys)  -- luacheck: ignore 431
        local _, flatLines = self:buildView(state, labels, palette, keys)
        return flatLines
    end

    function self:sync(state, labels, palette, keys)  -- luacheck: ignore 431
        state = state or {}
        if state.forge ~= "1" or state.player == "-1" then
            if self.openState then self:close(true) end
            ui.hide()
            return false
        end
        if not self.openState then
            ui.hide()
            return false
        end
        local view, flatLines = self:buildView(state, labels, palette, keys)
        return ui.show(table.concat(flatLines, "\n"), view)
    end

    return self
end

--------------------------------------------------------------------------------
-- Live 3-Axis Pose & Rotation Telemetry Pill
--------------------------------------------------------------------------------

function Menu.newTelemetry(opts)
    opts = opts or {}
    local Theme = opts.theme
    local logFn = opts.log
    local ui = opts.ui

    local widget, parts, lastKey = nil, nil, nil

    local function inViewport(w)
        local ok, v = pcall(function() return w:IsInViewport() end)
        return ok and v == true
    end

    local function ensureWidget()
        if not Theme then return nil, nil end
        if Theme.valid(widget) and parts and Theme.valid(parts.pose) then
            if not inViewport(widget) then
                pcall(Theme.anchorViewport, widget, 1015, 0.5, 0.65, 0.5, 0, 680, 680)
            end
            if inViewport(widget) then return widget, parts end
        end
        local built, err = pcall(function()
            local UEHelpers = require("UEHelpers")
            local pc = UEHelpers.GetPlayerController()
            if not Theme.valid(pc) then error("no player controller") end
            local wbl = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
            local w = wbl:Create(pc, StaticFindObject("/Script/UMG.UserWidget"), pc)
            local tree = w.WidgetTree
            local b = Theme.builder(tree, "MJOLNIRForgeTele")
            local C = Theme.C

            local card = b:box(C.cardBg, Theme.pad(14, 8, 14, 8), 10, 1.2, C.cardBorder)
            local vbox = b:widget("VerticalBox", "V")
            card:SetContent(vbox)

            local topH = b:widget("HorizontalBox", "Top")
            local badge = b:pill("HOLDING", C.goodSoft, C.good, 10, 8, 2, 5, C.good)
            local pose = b:text("", 12, C.text, "Oxanium", "Bold", 50)
            local meta = b:pill("GLOBAL", C.pillOffBg, C.accent, 10, 7, 2, 5, C.pillOffBorder)
            b:addH(topH, badge.box, Theme.pad(0, 0, 10, 0))
            b:addH(topH, pose, Theme.pad(0, 0, 10, 0))
            b:addH(topH, meta.box)
            b:addV(vbox, topH)

            local hint = b:text("", 10, C.textSub, "Oxanium", "Bold", 60)
            pcall(function() hint:SetJustification(1) end)
            b:addV(vbox, hint, Theme.pad(0, 4, 0, 0))

            pcall(function()
                card:SetRenderTransformPivot({ X = 0.5, Y = 0 })
                card:SetRenderScale({ X = TELE_SCALE, Y = TELE_SCALE })
            end)
            tree.RootWidget = card
            Theme.anchorViewport(w, 1015, 0.5, 0.65, 0.5, 0, 680, 680)
            widget = w
            parts = { card = card, badge = badge, pose = pose, meta = meta, hint = hint }
        end)
        if not built then
            if logFn then logFn("telemetry UI: " .. tostring(err)) end
            return nil, nil
        end
        return widget, parts
    end

    local tele = {}

    function tele:buildView(state, overlayOpen)
        state = state or {}
        local editing = state.forge == "1" and state.player ~= "-1" and state.editing == "1"
        local holding = editing and state.held ~= nil and state.held ~= "ffffffff"
        if not (holding and state.target_pos and not overlayOpen) then
            return nil
        end
        local px, py, pz = parseTriple(state.target_pos)
        local yaw, pitch, roll = parseTriple(state.target_rot)
        if math.abs(yaw) < 0.05 then yaw = 0 end
        if math.abs(pitch) < 0.05 then pitch = 0 end
        if math.abs(roll) < 0.05 then roll = 0 end
        local rotating = state.rotating == "1"
        local axes = state.axes_mode == "local" and "LOCAL" or "GLOBAL"
        local snap = num(state.rotation_snap, 0)
        local grid = num(state.grid_m, 0)
        local metaParts = { axes }
        if snap > 0 then metaParts[#metaParts + 1] = string.format("%d°", snap) end
        if grid > 0 then metaParts[#metaParts + 1] = string.format("%gm", grid) end
        local poseText = string.format("X %.2f  Y %.2f  Z %.2f m   |   Y %.1f°  P %.1f°  R %.1f°",
            px, py, pz, yaw, pitch, roll)
        local hintText = ""
        if rotating then
            hintText = "[RS] YAW / PITCH   ·   [LB / RB] ROLL   ·   [RS CLICK] RESET"
        elseif state.input_mode == "gamepad" then
            hintText = "[LT + RS] 3-AXIS ROTATE   ·   [LB / RB] DISTANCE   ·   [LB + "
                .. (state.pad_preset == "reach" and "A" or "RT") .. "] DROP FIXED"
        end
        return {
            rotating = rotating,
            badge = rotating and "ROTATING" or "HOLDING",
            pose = poseText,
            meta = table.concat(metaParts, " · "),
            hint = hintText,
        }
    end

    function tele:sync(state, overlayOpen)
        local view = self:buildView(state, overlayOpen)
        if not view then
            if ui then ui.hide()
            elseif Theme and Theme.valid(widget) then pcall(function() widget:SetVisibility(COLLAPSED) end) end
            lastKey = nil
            return false
        end
        local key = view.badge .. "|" .. view.pose .. "|" .. view.meta .. "|" .. view.hint
        if ui then
            return ui.show(key, view)
        end
        if key == lastKey and Theme and Theme.valid(widget) then return true end
        local w, p = ensureWidget()
        if not (w and p) then return false end
        local C = Theme.C
        local ok = pcall(function()
            p.badge.text:SetText(FText(view.badge))
            Theme.styleBorder(p.card, C.cardBg, view.rotating and C.accentBorder or C.cardBorder, view.rotating and 1.6 or 1.2, 10)
            Theme.styleBorder(p.badge.box, view.rotating and C.accentSoft or C.goodSoft,
                view.rotating and C.accentBorder or C.good, 1, 5)
            p.badge.text:SetColorAndOpacity(Theme.slate(view.rotating and C.accent or C.good))
            p.pose:SetText(FText(view.pose))
            p.meta.text:SetText(FText(view.meta))
            if view.hint ~= "" then
                p.hint:SetText(FText(view.hint))
                Theme.setVisible(p.hint, true)
            else
                Theme.setVisible(p.hint, false)
            end
            w:SetVisibility(VISIBLE_NO_HIT_TEST)
        end)
        if ok then lastKey = key end
        return ok
    end

    return tele
end

return Menu
