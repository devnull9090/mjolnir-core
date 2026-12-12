-- MJOLNIR Forge: Halo Reach-style Create / Object Browser.
--
-- Dynamically constructs a pooled, rounded military-glass UMG card on first
-- open (no cooked-pak dependency; collapses on hide, never removed from
-- viewport). All category grouping, navigation, quota/budget display, and
-- atomic select+place dispatch live in pure Lua so the full browser can be
-- unit-tested under stock Lua 5.4.

local Browser = {}

Browser.MAX_VISIBLE_ROWS = 10
Browser.MAX_VISIBLE_TABS = 5
Browser.PAGE_STEP = 5

local ANCHOR_X, ANCHOR_Y = 0.022, 0.155
local CARD_SCALE = 1.38
local CARD_W = 596
local ROW_NAME_W = 344
local ROW_QUOTA_W = 78
local ROW_PRICE_W = 64
local BUDGET_BAR_W = 200

local FALLBACK_SHELVES = {
    weap = "WEAPONS", vehi = "VEHICLES", scen = "SCENERY", eqip = "EQUIPMENT",
    bipd = "CHARACTERS", mach = "MACHINES", ctrl = "CONTROLS", bloc = "CRATES",
}

local function clamp(v, lo, hi)
    if v < lo then return lo end
    if v > hi then return hi end
    return v
end

local function num(v, fallback)
    local n = tonumber(v)
    if n == nil or n ~= n then return fallback end
    return n
end

local function prettyTag(tag)
    if not tag or tag == "" then return "Object" end
    tag = tag:match("([^\\/]+)$") or tag
    return (tag:gsub("[_%-]", " "):gsub("(%a)([%w]*)", function(a, b) return string.upper(a) .. b end))
end

--- Group palette rows into ordered browse categories matching the DLL's
--- `(palette, group)` boundaries while preserving each item's 0-based DLL index.
function Browser.buildCategories(palette, hudMod)
    palette = palette or {}
    local cats = {}
    local byKey = {}
    for i, row in ipairs(palette) do
        local label = (hudMod and hudMod.paletteCategory and hudMod.paletteCategory(row))
            or FALLBACK_SHELVES[row.group or ""] or string.upper(row.group or "OBJECTS")
        local key = tostring(row.palette or 0) .. ":" .. tostring(row.group or "") .. ":" .. label
        local cat = byKey[key]
        if not cat then
            cat = { key = key, label = label, items = {} }
            byKey[key] = cat
            cats[#cats + 1] = cat
        end
        local name = (hudMod and hudMod.paletteName and hudMod.paletteName(row)) or prettyTag(row.tag)
        local maximum = row.maximum or 0
        local placed = row.placed or 0
        local price = row.price or 0
        local quotaText = maximum > 0 and string.format("%d/%d", placed, maximum) or string.format("%d / ∞", placed)
        local priceText = price > 0 and ("$" .. tostring(price)) or "FREE"
        cat.items[#cat.items + 1] = {
            dllIndex = i - 1,
            row = row,
            name = name,
            quotaText = quotaText,
            priceText = priceText,
            placeable = row.placeable == true,
            placed = placed,
            maximum = maximum,
            price = price,
            variant = row.variant or 0,
            quota_min = row.quota_min or 0,
            quota_max = row.quota_max or 0,
        }
    end
    return cats
end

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
                pcall(Theme.anchorViewport, widget, 1025, ANCHOR_X, ANCHOR_Y, 0, 0, 44, 210)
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
            local b = Theme.builder(tree, "MJOLNIRForgeCreate")
            local C = Theme.C

            local card = b:box(C.cardBg, Theme.pad(16, 14, 16, 12), 12, 1.5, C.cardBorder)
            local rootSize = b:sized(card, CARD_W, nil)
            local vbox = b:widget("VerticalBox", "RootV")
            card:SetContent(vbox)

            -- Header row: title + item counter + input mode pill
            local hdr = b:widget("HorizontalBox", "Hdr")
            local title = b:text("CREATE OBJECT", 18, C.accent, "Oxanium", "Bold", 180)
            local catCount = b:text("", 12, C.textSub, "Oxanium", "Bold", 80)
            local modePill = b:pill("KB+M", C.pillOffBg, C.textSub, 10, 8, 2, 5, C.pillOffBorder)
            b:addH(hdr, b:sized(title, 230), Theme.pad(0, 0, 8, 0))
            b:addH(hdr, b:sized(catCount, 175), Theme.pad(0, 0, 8, 0))
            b:addH(hdr, modePill.box, Theme.pad(0, 0, 0, 0))
            b:addV(vbox, hdr, Theme.pad(0, 0, 0, 8))

            -- Category tab strip
            local tabRow = b:widget("HorizontalBox", "Tabs")
            local leftArrow = b:text("‹", 15, C.accent, "Oxanium", "Bold", 0)
            b:addH(tabRow, b:sized(leftArrow, 14), Theme.pad(0, 0, 4, 0))
            local tabs = {}
            for i = 1, Browser.MAX_VISIBLE_TABS do
                local pill = b:pill("", C.tabIdleBg, C.textSub, 11, 9, 4, 6, C.tabIdleBorder)
                b:addH(tabRow, pill.box, Theme.pad(0, 0, 5, 0))
                tabs[i] = pill
            end
            local rightArrow = b:text("›", 15, C.accent, "Oxanium", "Bold", 0)
            b:addH(tabRow, b:sized(rightArrow, 14), Theme.pad(2, 0, 0, 0))
            b:addV(vbox, tabRow, Theme.pad(0, 0, 0, 8))

            b:addV(vbox, b:divider(1, C.divider), Theme.pad(0, 0, 0, 8))

            -- Column subheaders
            local colHdr = b:widget("HorizontalBox", "ColHdr")
            b:addH(colHdr, b:sized(b:text("OBJECT", 10, C.textDim, "Oxanium", "Bold", 120), ROW_NAME_W + 18))
            b:addH(colHdr, b:sized(b:text("PLACED", 10, C.textDim, "Oxanium", "Bold", 100), ROW_QUOTA_W), Theme.pad(4, 0, 4, 0))
            b:addH(colHdr, b:sized(b:text("COST", 10, C.textDim, "Oxanium", "Bold", 100), ROW_PRICE_W))
            b:addV(vbox, colHdr, Theme.pad(6, 0, 6, 4))

            -- 10 pooled item rows
            local rows = {}
            for i = 1, Browser.MAX_VISIBLE_ROWS do
                local rbox = b:box(C.rowIdle, Theme.pad(8, 5, 8, 5), 6, 0, C.transparent)
                local rh = b:widget("HorizontalBox", "RowH")
                rbox:SetContent(rh)
                local bar = b:box(C.transparent, Theme.pad(0, 0), 2, 0, nil)
                b:addH(rh, b:sized(bar, 3, 18), Theme.pad(0, 0, 9, 0))
                local name = b:text("", 14, C.text, "NormativePro", "Bold", 10)
                b:addH(rh, b:sized(name, ROW_NAME_W), Theme.pad(0, 0, 6, 0))
                local quota = b:text("", 12, C.textSub, "Oxanium", "Bold", 40)
                b:addH(rh, b:sized(quota, ROW_QUOTA_W), Theme.pad(0, 0, 6, 0))
                local pricePill = b:pill("", C.pillOffBg, C.accent, 11, 7, 2, 4, C.pillOffBorder)
                b:addH(rh, b:sized(pricePill.box, ROW_PRICE_W))
                b:addV(vbox, rbox, Theme.pad(0, 1, 0, 1))
                rows[i] = { box = rbox, bar = bar, name = name, quota = quota, price = pricePill }
            end

            local scrollHint = b:text("", 11, C.textDim, "Oxanium", "Bold", 60)
            b:addV(vbox, scrollHint, Theme.pad(6, 4, 0, 6))

            -- Selected detail + Map Budget inset card
            local detailCard = b:box(C.cardBgDeep, Theme.pad(12, 9, 12, 9), 8, 1, C.divider)
            local detailH = b:widget("HorizontalBox", "DetailH")
            detailCard:SetContent(detailH)

            local detailLeft = b:widget("VerticalBox", "DetailL")
            local detailName = b:text("", 14, C.text, "NormativePro", "Bold", 10)
            local detailStatus = b:text("", 11, C.good, "Oxanium", "Bold", 80)
            b:addV(detailLeft, detailName, Theme.pad(0, 0, 0, 2))
            b:addV(detailLeft, detailStatus)
            b:addH(detailH, b:sized(detailLeft, 280), Theme.pad(0, 0, 12, 0))

            local detailRight = b:widget("VerticalBox", "DetailR")
            local budgetLabel = b:text("MAP BUDGET", 11, C.textSub, "Oxanium", "Bold", 80)
            local budgetBar = b:progressBar(BUDGET_BAR_W, 7, 3, C.trackBg, C.accent)
            b:addV(detailRight, budgetLabel, Theme.pad(0, 0, 0, 5))
            b:addV(detailRight, budgetBar.root)
            b:addH(detailH, detailRight)
            b:addV(vbox, detailCard, Theme.pad(0, 2, 0, 8))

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
                b:addH(slotH, act, Theme.pad(0, 0, 12, 0))
                b:addH(footerH, slotH)
                footerSlots[i] = { root = slotH, cap = cap, act = act }
            end
            b:addV(vbox, footerCard)

            pcall(function()
                rootSize:SetRenderTransformPivot({ X = 0, Y = 0 })
                rootSize:SetRenderScale({ X = CARD_SCALE, Y = CARD_SCALE })
            end)
            tree.RootWidget = rootSize
            Theme.anchorViewport(w, 1025, ANCHOR_X, ANCHOR_Y, 0, 0, 44, 210)
            widget = w
            ui = {
                title = title, catCount = catCount, modePill = modePill,
                leftArrow = leftArrow, rightArrow = rightArrow, tabs = tabs,
                rows = rows, scrollHint = scrollHint,
                detailName = detailName, detailStatus = detailStatus,
                budgetLabel = budgetLabel, budgetBar = budgetBar,
                footerSlots = footerSlots,
            }
        end)
        if not built then
            if logFn then logFn("browser UI: " .. tostring(err)) end
            return nil, nil
        end
        return widget, ui
    end

    return {
        show = function(renderKey, view)
            if renderKey == lastKey and Theme and Theme.valid(widget) then return true end
            local w, u = ensureWidget()
            if not (w and u) then return false end
            local C = Theme.C
            local ok = pcall(function()
                u.title:SetText(FText(view.header))
                u.catCount:SetText(FText(view.catSummary))
                u.modePill.text:SetText(FText(view.inputBadge))
                local isPad = view.inputMode == "gamepad"
                Theme.styleBorder(u.modePill.box, isPad and C.accentSoft or C.pillOffBg,
                    isPad and C.accentBorder or C.pillOffBorder, 1, 5)
                u.modePill.text:SetColorAndOpacity(Theme.slate(isPad and C.accent or C.textSub))

                Theme.setVisible(u.leftArrow, view.hasMoreTabsLeft)
                Theme.setVisible(u.rightArrow, view.hasMoreTabsRight)
                for i = 1, Browser.MAX_VISIBLE_TABS do
                    local tabSpec = view.tabs[i]
                    local pill = u.tabs[i]
                    if tabSpec then
                        pill.text:SetText(FText(tabSpec.label))
                        Theme.styleBorder(
                            pill.box,
                            tabSpec.active and C.tabActiveBg or C.tabIdleBg,
                            tabSpec.active and C.tabActiveEdge or C.tabIdleBorder,
                            tabSpec.active and 1.5 or 1,
                            6
                        )
                        pill.text:SetColorAndOpacity(Theme.slate(tabSpec.active and C.text or C.textSub))
                        Theme.setVisible(pill.box, true)
                    else
                        Theme.setVisible(pill.box, false)
                    end
                end

                for i = 1, Browser.MAX_VISIBLE_ROWS do
                    local r = view.rows[i]
                    local slot = u.rows[i]
                    if r then
                        slot.name:SetText(FText(r.name))
                        slot.quota:SetText(FText(r.quotaText))
                        slot.price.text:SetText(FText(r.priceText))
                        if r.selected then
                            Theme.styleBorder(slot.box, C.rowActive, C.rowActiveEdge, 1.2, 6)
                            slot.bar:SetBrushColor(r.placeable and C.accent or C.gold)
                            slot.name:SetColorAndOpacity(Theme.slate(C.text))
                        else
                            local bg = (i % 2 == 0) and C.rowAlt or C.rowIdle
                            Theme.styleBorder(slot.box, bg, C.transparent, 0, 6)
                            slot.bar:SetBrushColor(C.transparent)
                            slot.name:SetColorAndOpacity(Theme.slate(r.placeable and C.textSub or C.textDim))
                        end
                        slot.quota:SetColorAndOpacity(Theme.slate(r.placeable and C.textSub or C.textDim))
                        local pColor = r.placeable and (r.price > 0 and C.gold or C.good) or C.textDim
                        slot.price.text:SetColorAndOpacity(Theme.slate(pColor))
                        slot.box:SetRenderOpacity(r.placeable and 1.0 or 0.48)
                        Theme.setVisible(slot.box, true)
                    else
                        Theme.setVisible(slot.box, false)
                    end
                end

                if view.scrollText ~= "" then
                    u.scrollHint:SetText(FText(view.scrollText))
                    Theme.setVisible(u.scrollHint, true)
                else
                    Theme.setVisible(u.scrollHint, false)
                end

                u.detailName:SetText(FText(view.detailName))
                u.detailStatus:SetText(FText(view.detailStatus))
                u.detailStatus:SetColorAndOpacity(Theme.slate(view.detailOk and C.good or C.gold))
                u.budgetLabel:SetText(FText(view.budgetText))
                local bColor = C.accent
                if view.budgetRatio >= 0.99 then bColor = C.danger
                elseif view.budgetRatio >= 0.85 then bColor = C.gold end
                u.budgetBar:set(view.budgetRatio, bColor)

                for i = 1, 5 do
                    local p = view.footerPrompts[i]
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

                w:SetVisibility(Theme.VISIBLE_NO_HIT_TEST)
            end)
            if ok then lastKey = renderKey end
            return ok
        end,
        hide = function()
            if Theme and Theme.valid(widget) then
                pcall(function() widget:SetVisibility(Theme.COLLAPSED) end)
            end
            lastKey = nil
        end,
    }
end

function Browser.new(opts)
    opts = opts or {}
    local Theme = opts.theme
    local hudMod = opts.hud
    local audio = opts.audio
    local ui = opts.ui or defaultUiAdapter(Theme, opts.log)

    local self = {
        openState = false,
        catIndex = 1,
        itemIndex = 1,
    }

    local function play(cue)
        if audio and audio.play then pcall(audio.play, cue) end
    end

    local function syncFromSelected(state, palette)
        local cats = Browser.buildCategories(palette, hudMod)
        if #cats == 0 then
            self.catIndex, self.itemIndex = 1, 1
            return cats
        end
        local sel = num(state and state.selected, -1)
        if sel >= 0 then
            for ci, cat in ipairs(cats) do
                for ii, item in ipairs(cat.items) do
                    if item.dllIndex == sel then
                        self.catIndex = ci
                        self.itemIndex = ii
                        return cats
                    end
                end
            end
        end
        self.catIndex = clamp(self.catIndex, 1, #cats)
        self.itemIndex = clamp(self.itemIndex, 1, #cats[self.catIndex].items)
        return cats
    end

    function self:isOpen()  -- luacheck: ignore 431
        return self.openState
    end

    function self:open(state, palette)  -- luacheck: ignore 431
        syncFromSelected(state, palette)
        self.openState = true
        play("Open")
    end

    function self:close(silent)  -- luacheck: ignore 431
        -- Never touch UMG widgets here: close() may run off the game thread
        -- from RegisterKeyBind; sync() collapses the widget on the game thread.
        local was = self.openState
        self.openState = false
        if was and not silent then play("Back") end
    end

    function self:toggle(state, palette)  -- luacheck: ignore 431
        if self.openState then self:close() else self:open(state, palette) end
    end

    function self:currentSelection(palette)  -- luacheck: ignore 431
        local cats = Browser.buildCategories(palette, hudMod)
        if #cats == 0 then return nil, nil, cats end
        self.catIndex = clamp(self.catIndex, 1, #cats)
        local cat = cats[self.catIndex]
        self.itemIndex = clamp(self.itemIndex, 1, #cat.items)
        return cat, cat.items[self.itemIndex], cats
    end

    local function notifySelect(native, item, placeNow, state)
        if not (native and item) then return false end
        if native.select_palette then
            native.select_palette(item.dllIndex, placeNow == true)
            return true
        elseif placeNow and native.place and num(state and state.selected, -1) == item.dllIndex then
            native.place()
            return true
        end
        return false
    end

    function self:handleInput(action, state, palette, native)  -- luacheck: ignore 431
        state = state or {}
        if action == "toggle" then
            if state.forge == "1" and state.player ~= "-1" then
                self:toggle(state, palette)
                return true
            end
            return false
        end
        if not self.openState then return false end

        if action == "close" or action == "cancel" or action == "back" then
            self:close()
            return true
        end
        if action == "secondary" then
            self:close(true)
            play("Tab")
            return "open_inspector"
        end

        local cat, item, cats = self:currentSelection(palette)
        if #cats == 0 then
            if action == "confirm" then play("Denied") end
            return true
        end

        if action == "up" then
            self.itemIndex = ((self.itemIndex - 2) % #cat.items) + 1
            play("Nav")
            notifySelect(native, cat.items[self.itemIndex], false, state)
            return true
        elseif action == "down" then
            self.itemIndex = (self.itemIndex % #cat.items) + 1
            play("Nav")
            notifySelect(native, cat.items[self.itemIndex], false, state)
            return true
        elseif action == "page_up" then
            self.itemIndex = clamp(self.itemIndex - Browser.PAGE_STEP, 1, #cat.items)
            play("Nav")
            notifySelect(native, cat.items[self.itemIndex], false, state)
            return true
        elseif action == "page_down" then
            self.itemIndex = clamp(self.itemIndex + Browser.PAGE_STEP, 1, #cat.items)
            play("Nav")
            notifySelect(native, cat.items[self.itemIndex], false, state)
            return true
        elseif action == "left" or action == "prev_tab" then
            self.catIndex = ((self.catIndex - 2) % #cats) + 1
            self.itemIndex = 1
            play("Tab")
            notifySelect(native, cats[self.catIndex].items[1], false, state)
            return true
        elseif action == "right" or action == "next_tab" then
            self.catIndex = (self.catIndex % #cats) + 1
            self.itemIndex = 1
            play("Tab")
            notifySelect(native, cats[self.catIndex].items[1], false, state)
            return true
        elseif action == "confirm" then
            local editing = state.editing == "1"
            if editing and item and item.placeable and notifySelect(native, item, true, state) then
                play("Primary")
                self:close(true)
                return "placed"
            else
                play("Denied")
                return "denied"
            end
        end
        return false
    end

    function self:buildView(state, palette, keys)  -- luacheck: ignore 431
        state = state or {}
        keys = keys or {}
        local cat, item, cats = self:currentSelection(palette)
        local mode = state.input_mode == "gamepad" and "gamepad" or "kbm"
        local preset = state.pad_preset == "reach" and "reach" or "hybrid"
        local inputBadge = mode == "gamepad"
            and (preset == "reach" and "PAD · REACH" or "PAD · HYBRID")
            or "KB+M"

        local tabStart = 1
        if #cats > Browser.MAX_VISIBLE_TABS then
            tabStart = clamp(self.catIndex - math.floor(Browser.MAX_VISIBLE_TABS / 2),
                1, #cats - Browser.MAX_VISIBLE_TABS + 1)
        end
        local tabEnd = math.min(#cats, tabStart + Browser.MAX_VISIBLE_TABS - 1)
        local tabs = {}
        local tabStrings = {}
        for i = tabStart, tabEnd do
            local active = i == self.catIndex
            tabs[#tabs + 1] = { label = cats[i].label, active = active }
            tabStrings[#tabStrings + 1] = active and ("[" .. cats[i].label .. "]") or cats[i].label
        end

        local rows = {}
        local flatLines = { "CREATE OBJECT", table.concat(tabStrings, "  ") }
        local scrollText = ""
        if cat and #cat.items > 0 then
            local total = #cat.items
            local rowStart = 1
            if total > Browser.MAX_VISIBLE_ROWS then
                rowStart = clamp(self.itemIndex - math.floor(Browser.MAX_VISIBLE_ROWS / 2),
                    1, total - Browser.MAX_VISIBLE_ROWS + 1)
            end
            local rowEnd = math.min(total, rowStart + Browser.MAX_VISIBLE_ROWS - 1)
            for i = rowStart, rowEnd do
                local it = cat.items[i]
                local selected = i == self.itemIndex
                rows[#rows + 1] = {
                    name = it.name,
                    quotaText = it.quotaText,
                    priceText = it.priceText,
                    placeable = it.placeable,
                    price = it.price,
                    selected = selected,
                    dllIndex = it.dllIndex,
                }
                flatLines[#flatLines + 1] = string.format("%s%-28s %8s %6s%s",
                    selected and "▸ " or "  ", it.name, it.quotaText, it.priceText,
                    it.placeable and "" or " (locked)")
            end
            local above = rowStart - 1
            local below = total - rowEnd
            if above > 0 or below > 0 then
                local parts = {}
                if above > 0 then parts[#parts + 1] = "▲ " .. above .. " more" end
                if below > 0 then parts[#parts + 1] = "▼ " .. below .. " more" end
                scrollText = table.concat(parts, "   ·   ")
            end
        else
            rows[1] = {
                name = "This map has no Forge palette entries",
                quotaText = "", priceText = "—", placeable = false, price = 0, selected = false,
            }
            flatLines[#flatLines + 1] = "  This map has no Forge palette entries"
        end

        local editing = state.editing == "1"
        local detailName = item and (item.name .. "  ·  " .. (cat and cat.label or "")) or "No Object Selected"
        local detailOk, detailStatus = false, "NO PALETTE AVAILABLE"
        if item then
            if not editing then
                detailOk, detailStatus = false, "SWITCH TO MONITOR MODE TO PLACE"
            elseif item.placeable then
                detailOk, detailStatus = true, "READY TO PLACE"
            else
                detailOk, detailStatus = false, "QUOTA OR MAP BUDGET FULL"
            end
        end

        local budget = math.floor(num(state.budget, 0))
        local spent = math.floor(num(state.spent, 0))
        local budgetText = budget > 0 and string.format("BUDGET  $%d / $%d", spent, budget) or "BUDGET  UNLIMITED"
        local budgetRatio = budget > 0 and clamp(spent / budget, 0, 1) or 0

        local footerSpecs = {
            { action = "ui_confirm",   text = "PLACE" },
            { action = mode == "gamepad" and "ui_tabs" or "ui_adjust", text = "CATEGORY" },
            { action = "ui_page",      text = "PAGE" },
            { action = "ui_secondary", text = "INSPECTOR" },
            { action = "ui_cancel",    text = "CLOSE" },
        }
        local footerPrompts, footerText = {}, ""  -- luacheck: ignore 311
        if Theme and Theme.footerPrompts then
            footerPrompts, footerText = Theme.footerPrompts(footerSpecs, mode, preset, keys)
        else
            footerText = "[ENTER] PLACE   [←/→] CATEGORY   [PG DN/UP] PAGE   [M] INSPECTOR   [END] CLOSE"
        end
        flatLines[#flatLines + 1] = budgetText .. "  |  " .. detailStatus
        flatLines[#flatLines + 1] = footerText

        local catSummary = cat and string.format("%s  (%d/%d)", cat.label, self.itemIndex, #cat.items) or "EMPTY"
        return {
            header = "CREATE OBJECT",
            catSummary = catSummary,
            inputMode = mode,
            inputBadge = inputBadge,
            tabs = tabs,
            hasMoreTabsLeft = tabStart > 1,
            hasMoreTabsRight = tabEnd < #cats,
            rows = rows,
            scrollText = scrollText,
            detailName = detailName,
            detailStatus = detailStatus,
            detailOk = detailOk,
            budgetText = budgetText,
            budgetRatio = budgetRatio,
            footerPrompts = footerPrompts,
            footerText = footerText,
        }, flatLines
    end

    function self:sync(state, palette, keys)  -- luacheck: ignore 431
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
        local view, flatLines = self:buildView(state, palette, keys)
        local key = table.concat(flatLines, "\n") .. "|" .. view.inputBadge .. "|" .. tostring(view.budgetRatio)
        return ui.show(key, view)
    end

    return self
end

return Browser
