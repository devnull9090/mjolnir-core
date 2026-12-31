-- MJOLNIR HUD: native-backed "Return to Battlefield" soft-kill warning banner.
--
-- Polls `mjolnir_spatial_soft_kill()` from `mjolnir_lobby.dll` (zero actor
-- walks, zero temp files, single shared SRWLock read of `local_soft_rem_ds`),
-- lazily constructs a zero-asset UMG UserWidget + TextBlock only when an
-- out-of-bounds countdown is active, updates text/color only on change, and
-- collapses cleanly (`ESlateVisibility.Collapsed`) without RemoveFromParent.
--
-- Pure-Lua helpers run under stock Lua / lupa in tools/tests/test_soft_kill_hud.lua.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local SoftKill = {}

SoftKill.COLLAPSED = 1
SoftKill.VISIBLE_NO_HIT_TEST = 4
SoftKill.URGENT_SECONDS = 3.0

--- Formats the countdown banner string cleanly (`RETURN TO BATTLEFIELD  8.4`).
function SoftKill.format(seconds)
    local s = tonumber(seconds) or 0.0
    if s < 0.0 or s ~= s then s = 0.0 end
    return L("hud.return", "RETURN TO BATTLEFIELD  {time}", { time = string.format("%.1f", s) })
end

--- Linear RGBA tint: amber above 3.0s, urgent crimson at <= 3.0s.
function SoftKill.color(seconds)
    local s = tonumber(seconds) or 0.0
    if s <= SoftKill.URGENT_SECONDS then
        return { R = 1.0, G = 0.18, B = 0.18, A = 1.0 }
    end
    return { R = 1.0, G = 0.72, B = 0.12, A = 1.0 }
end

local function isValid(obj)
    if obj == nil then return false end
    if type(obj.IsValid) ~= "function" then return true end
    local ok, valid = pcall(obj.IsValid, obj)
    return ok and valid == true
end

local function defaultBuild(pc, resident, fit)
    local find = resident or StaticFindObject
    if type(find) ~= "function" or type(StaticConstructObject) ~= "function" then
        return nil, nil
    end
    local library = find("/Script/UMG.Default__WidgetBlueprintLibrary")
    local userWidgetClass = find("/Script/UMG.UserWidget")
    local textBlockClass = find("/Script/UMG.TextBlock")
    if not (library and userWidgetClass and textBlockClass) then
        return nil, nil
    end
    local w = library:Create(pc, userWidgetClass, pc)
    if not w then return nil, nil end
    local tree = w.WidgetTree
    if not tree then return nil, nil end
    local name = type(FName) == "function" and FName("MJOLNIRSoftKillText") or "MJOLNIRSoftKillText"
    local t = StaticConstructObject(textBlockClass, tree, name)
    if not t then return nil, nil end
    tree.RootWidget = t
    t:SetShadowOffset({ X = 1.5, Y = 1.5 })
    t:SetShadowColorAndOpacity({ R = 0.0, G = 0.0, B = 0.0, A = 0.9 })
    if fit and fit.type then fit.type.prepare(t, "countdown") end
    w:AddToViewport(44)
    w:SetAnchorsInViewport({ Minimum = { X = 0.5, Y = 0.22 }, Maximum = { X = 0.5, Y = 0.22 } })
    w:SetAlignmentInViewport({ X = 0.5, Y = 0.0 })
    return w, t
end

--- Create a banner controller reading `mjolnir_spatial_soft_kill` from `dllPath`.
function SoftKill.new(dllPath, loadlib, log, widgetApi)
    local self = {}
    local fnPoll, tried, warned = nil, false, false
    local fit = type(widgetApi) == "table" and widgetApi.fit
    local state = {
        widget = nil,
        text = nil,
        lastText = nil,
        lastUrgent = nil,
        visible = false,
    }

    local function toFText(str)
        if type(widgetApi) == "table" and type(widgetApi.toFText) == "function" then
            return widgetApi.toFText(str)
        end
        if type(FText) == "function" then
            return FText(str)
        end
        return str
    end

    local function buildWidget(pc)
        if type(widgetApi) == "table" and type(widgetApi.build) == "function" then
            return widgetApi.build(pc)
        end
        return defaultBuild(pc, type(widgetApi) == "table" and widgetApi.resident, fit)
    end

    function self.poll()
        if not tried then
            tried = true
            if dllPath and type(loadlib) == "function" then
                local fn, err = loadlib(dllPath, "mjolnir_spatial_soft_kill")
                if type(fn) == "function" then
                    fnPoll = fn
                elseif type(log) == "function" and not warned then
                    warned = true
                    log("soft kill banner: " .. tostring(err))
                end
            end
        end
        if not fnPoll then return nil end
        local ok, ds = pcall(fnPoll)
        if not ok or type(ds) ~= "number" or ds <= 0 then
            return nil
        end
        return ds / 10.0
    end

    function self.hide()
        if state.visible and isValid(state.widget) then
            pcall(function() state.widget:SetVisibility(SoftKill.COLLAPSED) end)
        end
        state.visible = false
    end

    function self.tick(pc, hudHidden)
        local secs = (not hudHidden) and self.poll() or nil
        if secs == nil then
            self.hide()
            return false
        end
        if not isValid(pc) then
            self.hide()
            return false
        end
        if not (isValid(state.widget) and isValid(state.text)) then
            if isValid(state.widget) then
                pcall(function() state.widget:SetVisibility(SoftKill.COLLAPSED) end)
                if type(state.widget.RemoveFromParent) == "function" then
                    pcall(function() state.widget:RemoveFromParent() end)
                end
            end
            local okW, w, t = pcall(buildWidget, pc)
            if not okW or not (w and t) then
                return false
            end
            state.widget = w
            state.text = t
            state.lastText = nil
            state.lastUrgent = nil
            state.visible = false
        end
        local msg = SoftKill.format(secs)
        local urgent = secs <= SoftKill.URGENT_SECONDS
        if msg ~= state.lastText then
            state.lastText, state.fitted = msg, nil
            pcall(function() state.text:SetText(toFText(msg)) end)
        end
        if urgent ~= state.lastUrgent then
            state.lastUrgent = urgent
            local col = SoftKill.color(secs)
            pcall(function()
                state.text:SetColorAndOpacity({ SpecifiedColor = col, ColorUseRule = 0 })
            end)
        end
        if not state.visible then
            state.visible = true
            pcall(function() state.widget:SetVisibility(SoftKill.VISIBLE_NO_HIT_TEST) end)
        end
        local width = fit and fit.viewport(pc)
        if width and width ~= state.fitted and fit.group(state.text, width, 0.5, 0.5) then
            state.fitted = width
        end
        return true
    end

    return self
end

return SoftKill
