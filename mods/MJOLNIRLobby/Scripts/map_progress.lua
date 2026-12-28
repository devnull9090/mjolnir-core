-- Map transfers in the lobby. A client reports only its own transfer.
-- Host → guests is a display-only snapshot, independent of the start gate.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Progress = { STALE_AFTER = 5 }
local ACTIVE = { start = true, download = true, installing = true }

local function integer(value, low, high)
    local n = tonumber(value)
    if n and n >= low and n <= high then return math.floor(n) end
end

function Progress.report(code, stage, percent, eta, now)
    if type(code) ~= "string" or not code:match("^[A-Z0-9][A-Z0-9][A-Z0-9]$") then return end
    if not (ACTIVE[stage] or stage == "ready" or stage == "prompt" or stage == "declined" or stage == "error") then
        return
    end
    local pct = stage == "download" and integer(percent, 0, 100) or nil
    return { code = code, stage = stage, at = now, pct = pct,
        eta = pct and pct < 100 and integer(eta, 1, 35999) or nil }
end

-- The launcher is authoritative for this seat, even when the download
-- screen is hidden or a host is fetching a map before selecting it.
function Progress.rows(roster, mine, current, others, code, now)
    local rows = {}
    for _, p in ipairs(roster) do
        if not p.guest then
            local st = others[p.name]
            if p.name == mine then
                local e = current and current.event
                if e then
                    st = Progress.report(current.code, e.stage, e.percent, e.eta, e.at or now)
                else
                    st = nil
                end
            elseif st and (st.code ~= code or now - st.at >= 20) then
                st = nil
            end
            if st and ACTIVE[st.stage] then
                local stale = st.stale or now - st.at >= Progress.STALE_AFTER
                rows[p.name] = { code = st.code, stage = st.stage, pct = st.pct,
                    eta = not stale and st.eta or nil, stale = stale }
            end
        end
    end
    return rows
end

-- Field 8 of the existing lobby message. Use the same escaped PlayerState
-- names as team assignment. No account ids, byte counts or local paths.
function Progress.encode(rows, names)
    if not names or not next(rows) then return end
    local parts = {}
    for name, st in pairs(rows) do
        -- ETA is always positive. Zero means the host has stopped receiving
        -- samples, so a repeated snapshot must not make an old report fresh.
        parts[#parts + 1] = table.concat({ names.escape(name), st.code, st.stage,
            st.pct or "", st.stale and 0 or st.eta or "" }, ":")
    end
    table.sort(parts)
    return table.concat(parts, ",")
end

function Progress.decode(text, names, now)
    local rows = {}
    if not names then return rows end
    for item in (text or ""):gmatch("[^,]+") do
        local name, code, stage, pct, eta = item:match("^([%w%%]+):(%w+):(%a+):(%d*):(%d*)$")
        if name and ACTIVE[stage] then
            local st = Progress.report(code, stage, pct, eta, now)
            if st then
                st.stale = eta == "0"
                rows[names.unescape(name)] = st
            end
        end
    end
    return rows
end

function Progress.remaining(seconds)
    if not seconds then return "" end
    local h, m, s = math.floor(seconds / 3600), math.floor(seconds / 60) % 60, seconds % 60
    local time = h > 0 and string.format("%d:%02d:%02d", h, m, s) or string.format("%d:%02d", m, s)
    return "   /   " .. L("lobby.download.left", "{time} LEFT", { time = time })
end

function Progress.label(st)
    local prefix = st.code .. "  /  "
    if st.stage == "installing" then return prefix .. L("lobby.download.installing", "INSTALLING") end
    if st.stage == "start" then return prefix .. L("lobby.download.starting", "STARTING DOWNLOAD") end
    local value = st.pct and ("  " .. st.pct .. "%") or ""
    if st.stale then return prefix .. L("lobby.download.waiting", "WAITING") .. value end
    return prefix .. L("lobby.download.downloading", "DOWNLOADING") .. value .. Progress.remaining(st.eta)
end

-- Wrap only the non-interactive content. The original button, controller
-- focus, click events and profile hit target all stay in place. The panel
-- owns the children, so this works on the installed UI without a recook.
local function attach(screen, button, inner)
    local function make(class)
        local w = StaticConstructObject(StaticFindObject("/Script/UMG." .. class), screen.WidgetTree)
        w:SetVisibility(3) -- HitTestInvisible
        return w
    end
    local pad = { Left = 0, Right = 0, Top = 0, Bottom = 0 }
    local layer, tint = make("Overlay"), make("Border")
    tint:SetPadding(pad)
    tint:SetBrushColor({ R = 0.003, G = 0.14, B = 0.24, A = 0.86 })
    tint:SetRenderTransformPivot({ X = 0, Y = 0.5 })
    -- Scale a narrow accent from the bottom edge, independently of the
    -- row height. UBorder fills its child's slot on the live menu.
    local line = make("Border")
    line:SetPadding(pad)
    line:SetBrushColor({ R = 0.16, G = 0.89, B = 1, A = 1 })
    line:SetRenderTransformPivot({ X = 0, Y = 1 })
    line:SetRenderScale({ X = 1, Y = 0.065 })
    tint:SetContent(line)
    -- Overlay slots default to top left. A border with no natural width
    -- would otherwise be zero pixels wide at *every* percentage.
    local function stretch(child)
        local slot = layer:AddChildToOverlay(child)
        slot:SetHorizontalAlignment(0)
        slot:SetVerticalAlignment(0)
        return slot
    end
    -- Extend through the button's content padding, just inside its outline.
    local p = button.WidgetStyle.NormalPadding
    stretch(tint):SetPadding({ Left = 4 - p.Left, Right = 4 - p.Right, Top = 4 - p.Top, Bottom = 4 - p.Bottom })
    local function putBack(content)
        local slot = button:SetContent(content)
        slot:SetPadding(pad)
        slot:SetHorizontalAlignment(0) -- Fill
    end
    local ok, err = pcall(function()
        stretch(inner)
        putBack(layer)
    end)
    if not ok then
        putBack(inner)
        error(err)
    end
    return layer
end

-- Only save an address per slot. Resolve the panel via this frame's live
-- button so a replacement lobby can never write to a retired widget.
function Progress.paint(screen, button, badge, st, previous)
    local layer = button:GetChildAt(0)
    if layer:GetAddress() ~= previous then
        if not st or badge:GetParent():GetAddress() ~= layer:GetAddress() then return end
        layer = attach(screen, button, layer)
    end
    local tint = layer:GetChildAt(0)
    local pct = st and (st.stage == "installing" and 100 or st.pct)
    tint:SetVisibility(pct and pct > 0 and 3 or 1)
    if pct and pct > 0 then tint:SetRenderScale({ X = pct / 100, Y = 1 }) end
    return layer:GetAddress()
end

return Progress
