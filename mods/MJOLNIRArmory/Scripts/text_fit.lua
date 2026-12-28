-- Sizes in build_armory's 2560 x 1440 design. Scale only the letters
-- inside a fixed button so its hit target and focus mark stay in place.
-- The cooked screen already wraps descriptions and clips grid names.
local Fit = {}
local COLLAPSED = 1
local MAIN = { "Equip", "GetItem", "ApplyLook" }
local LOOK = { "SaveLook", "ShareLook", "DeleteLook" }
local sections = {
    Title = "top", Watermark = "hints", FooterBarRow = "hints",
    PageText = "page", PagePrevText = "page", HubBar = "hub",
    ColorTitle = "color", ColorName = "color", ColorPanel = "color",
    CustomPanel = "custom", NamePanel = "name",
    ConfirmPanel = "confirm", ConfirmText = "confirm",
    SharePanel = "share", ShareText = "share", ShareState = "share", ShareCancelText = "share",
}
for _, row in ipairs({ MAIN, LOOK }) do
    for _, key in ipairs(row) do
        sections[key], sections[key .. "Text"] = "actions", "actions"
    end
end

function Fit.new(engine, part, drawn, schedule)
    local pending, weights, scales = {}, {}, {}

    -- part checks IsValid before we touch a native handle. A previous
    -- container can lack individual fields.
    local function measure(key, axis)
        local w = part(key)
        if w then
            local ok, n = pcall(function() return w:GetDesiredSize()[axis or "X"] end)
            if ok and type(n) == "number" and n > 0 then return n end
        end
        return 0
    end

    local function scale(key, ratio, pivot)
        local w = part(key)
        if not w or scales[key] == ratio then return end
        if pcall(function()
            w:SetRenderTransformPivot({ X = pivot, Y = 0.5 })
            w:SetRenderScale({ X = ratio, Y = ratio })
        end) then scales[key] = ratio end
    end

    local function fit(keys, limit, pivot, axis)
        for key in keys:gmatch("%S+") do
            local n = measure(key, axis)
            if n > 0 then scale(key, math.min(1, limit / n), pivot or 0) end
        end
    end

    -- Auto-sized children can consume the whole row even after their
    -- letters shrink. Switch to proportional fill only while necessary.
    local function fill(key, weight)
        local w = part(key)
        if not w or weights[key] == (weight or false) then return end
        pcall(function()
            local slot = w.Slot
            if not engine.valid(slot) then return end
            slot:SetSize({ SizeRule = weight and 1 or 0, Value = weight or 1 })
            weights[key] = weight or false
        end)
    end

    local function pair(left, right, width, inset, reserve)
        local hidden = drawn[left .. ".vis"] == COLLAPSED -- SHARE after posting
        local a, b = hidden and 0 or measure(left .. "Text"), measure(right .. "Text")
        local room = width - (hidden and 1 or 2) * inset - reserve
        local ratio = math.min(1, room / math.max(1, a + b))
        fill(left, ratio < 1 and (inset + a * ratio) / reserve or nil)
        fill(right, ratio < 1 and (inset + b * ratio) / reserve or nil)
        scale(left .. "Text", ratio, 0.5)
        scale(right .. "Text", ratio, 0.5)
    end

    local function actions(row, inset)
        local n = 0
        for _, key in ipairs(row) do
            if drawn[key .. ".vis"] ~= COLLAPSED then n = n + 1 end
        end
        for _, key in ipairs(row) do
            if drawn[key .. ".vis"] ~= COLLAPSED then fit(key .. "Text", 576 / n - inset, 0.5) end
        end
    end

    local function apply(widget)
        -- One prepass after a batch of captions and visibility changes.
        pcall(function() widget:ForceLayoutPrepass() end)
        if pending.top then
            fit("Title Subtitle", 1840)
            -- Five even tabs in a 740-unit panel with insets and dividers.
            fit("TabArmorText TabHelmetText TabWeaponsText TabLooksText TabHubText", 136, 0.5)
        end
        if pending.hints then
            fit("Watermark", 1000, 1)
            fit("FooterBarRow", 2220 - math.min(1000, measure("Watermark")))
        end
        if pending.page then
            fit("PageText", 290, 0.5)
            pair("PagePrev", "PageNext", 700, 48, math.min(306, 16 + measure("PageText")))
        end
        if pending.hub and drawn["HubBar.vis"] ~= COLLAPSED then
            pair("SortNew", "SortLiked", 520 - 16, 38, 204) -- leave the search field usable
        end
        if pending.actions then
            actions(MAIN, 56)
            actions(LOOK, 40)
        end
        if pending.color and drawn["ColorPanel.vis"] ~= COLLAPSED then
            local a, b = measure("ColorTitle"), measure("ColorName")
            local ratio = math.min(1, 560 / math.max(1, a + b))
            fill("ColorTitle", ratio < 1 and a / math.max(1, b) or nil)
            scale("ColorTitle", ratio, 0)
            scale("ColorName", ratio, 1)
        end
        if pending.custom and drawn["CustomPanel.vis"] ~= COLLAPSED then
            fit("HueName SatName LightName HexName", 132)
        end
        if pending.name and drawn["NamePanel.vis"] ~= COLLAPSED then
            fit("NameTitle", 568)
            fit("NameOkText NameCancelText", 248, 0.5)
        end
        if pending.confirm and drawn["ConfirmPanel.vis"] ~= COLLAPSED then
            fit("ConfirmPanelTitle", 752)
            fit("ConfirmYesText ConfirmNoText", 304, 0.5)
            fit("ConfirmPanelFrame", 1320, 0.5, "Y")
        end
        if pending.share and drawn["SharePanel.vis"] ~= COLLAPSED then
            -- 800-unit preview and a 40-unit gap on a 1400-unit card.
            fit("SharePanelTitle", 1392)
            fit("ShareNameTitle ShareWhoTitle", 552)
            fit("SharePublicText ShareUnlistedText", 244, 0.5)
            pair("SharePost", "ShareCancel", 1400 - 24, 104, 648)
            fit("SharePanelFrame", 1320, 0.5, "Y")
        end
        pending = {}
    end

    return function(key)
        local section = sections[key]
        if not section then return end
        local first = not next(pending)
        pending[section] = true
        if first then schedule(apply) end
    end
end

return Fit
