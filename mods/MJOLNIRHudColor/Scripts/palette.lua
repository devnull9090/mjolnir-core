-- MJOLNIR HUD Color: pure-Lua color math, presets, hex parsing, and shipped
-- cyan classification.
--
-- Kept free of UE4SS globals so tools/tests/test_hud_color.lua can test every
-- conversion and classification rule under plain Lua 5.4.
--
-- Unreal Engine 5 FLinearColor values are linear-light RGB (not sRGB), while
-- hex strings (#RRGGBB) are sRGB. Converting sRGB -> linear keeps chosen hex
-- colors visually accurate instead of washed out in UMG and UI materials.

local M = {}

local function clamp01(v)
    if v < 0 then return 0 end
    if v > 1 then return 1 end
    return v
end

--- IEC 61966-2-1 sRGB [0, 1] -> linear [0, 1].
function M.srgbToLinear(c)
    c = clamp01(c)
    if c <= 0.04045 then
        return c / 12.92
    end
    return ((c + 0.055) / 1.055) ^ 2.4
end

--- IEC 61966-2-1 linear [0, 1] -> sRGB [0, 1].
function M.linearToSrgb(c)
    c = clamp01(c)
    if c <= 0.0031308 then
        return c * 12.92
    end
    return 1.055 * (c ^ (1.0 / 2.4)) - 0.055
end

--- Parse "#RRGGBB", "RRGGBB", or "#RGB" into a linear RGBA table.
--- Returns nil, err on invalid input.
function M.parseHex(hex)
    if type(hex) ~= "string" then
        return nil, "expected hex color string"
    end
    local s = hex:match("^%s*#?(%x+)%s*$")
    if not s then
        return nil, "invalid hex color: " .. tostring(hex)
    end
    local r, g, b
    if #s == 6 then
        r = tonumber(s:sub(1, 2), 16) / 255.0
        g = tonumber(s:sub(3, 4), 16) / 255.0
        b = tonumber(s:sub(5, 6), 16) / 255.0
    elseif #s == 3 then
        r = tonumber(s:sub(1, 1) .. s:sub(1, 1), 16) / 255.0
        g = tonumber(s:sub(2, 2) .. s:sub(2, 2), 16) / 255.0
        b = tonumber(s:sub(3, 3) .. s:sub(3, 3), 16) / 255.0
    else
        return nil, "hex color must be 3 or 6 hex digits: " .. tostring(hex)
    end
    return {
        R = M.srgbToLinear(r),
        G = M.srgbToLinear(g),
        B = M.srgbToLinear(b),
        A = 1.0,
    }
end

--- Format a linear RGB table as uppercase "#RRGGBB".
function M.toHex(col)
    local r = math.floor(M.linearToSrgb(col.R or 0) * 255 + 0.5)
    local g = math.floor(M.linearToSrgb(col.G or 0) * 255 + 0.5)
    local b = math.floor(M.linearToSrgb(col.B or 0) * 255 + 0.5)
    return string.format("#%02X%02X%02X", r, g, b)
end

local function scaleLinear(col, factor)
    return {
        R = clamp01(col.R * factor),
        G = clamp01(col.G * factor),
        B = clamp01(col.B * factor),
        A = 1.0,
    }
end

local function lerpLinear(a, b, t)
    return {
        R = clamp01(a.R + (b.R - a.R) * t),
        G = clamp01(a.G + (b.G - a.G) * t),
        B = clamp01(a.B + (b.B - a.B) * t),
        A = 1.0,
    }
end

local WHITE = { R = 1.0, G = 1.0, B = 1.0, A = 1.0 }

--- Copy a color table with an explicit alpha (preserving widget/style opacity).
function M.withAlpha(col, alpha)
    return {
        R = col.R,
        G = col.G,
        B = col.B,
        A = alpha ~= nil and alpha or (col.A or 1.0),
    }
end

--- Derive a complete 6-role UI/HUD palette from a single sRGB hex color.
--- Roles mirror MPC_MetUI_ColorLibrary and the CommonTextStyle tiers:
---   dark    - MET Base Alt, backdrops, dark frame gradients
---   primary - MET Blue, rest menu buttons, shield meter body
---   hud     - MET HUD Blue, weapon/grenade cradle frames & base icons, radar edge
---   light   - MET Light Blue, focus text, main ammo numbers, icon strokes, health bar
---   muted   - MET Blue Gray, Footer Color 2, subtle dividers
---   pale    - White Blue highlight tint in MPC_HaloUI_ColorLibrary
function M.fromHex(hex, name)
    local base, err = M.parseHex(hex)
    if not base then
        return nil, err
    end
    local primary = scaleLinear(base, 0.78)
    local hud = base
    local light = lerpLinear(base, WHITE, 0.42)
    local dark = scaleLinear(base, 0.24)
    local muted = lerpLinear(scaleLinear(base, 0.65), { R = 0.35, G = 0.35, B = 0.35, A = 1.0 }, 0.32)
    local pale = lerpLinear(base, WHITE, 0.68)
    return {
        name = name or M.toHex(base),
        isDefault = false,
        dark = dark,
        primary = primary,
        hud = hud,
        light = light,
        muted = muted,
        pale = pale,
    }
end

local function makePreset(name, spec)
    local function mustHex(h)
        local c = assert(M.parseHex(h))
        return c
    end
    local light = mustHex(spec.light)
    return {
        name = name,
        isDefault = spec.isDefault == true,
        dark = mustHex(spec.dark),
        primary = mustHex(spec.primary),
        hud = mustHex(spec.hud),
        light = light,
        muted = mustHex(spec.muted),
        pale = spec.pale and mustHex(spec.pale) or lerpLinear(light, WHITE, 0.45),
    }
end

--- Ordered preset names for cycling via F5 or `mjolnir_hud_color_cycle`.
M.PRESET_ORDER = {
    "amber",
    "emerald",
    "crimson",
    "violet",
    "white",
    "default",
}

--- Built-in themes. "default" matches the exact shipped HCE cyan values measured
--- from MPC_MetUI_ColorLibrary (CU4) and triggers exact-original restoration.
M.PRESETS = {
    default = {
        name = "default",
        isDefault = true,
        dark = { R = 0.0160, G = 0.1441, B = 0.1746, A = 1.0 },
        primary = { R = 0.0953, G = 0.4072, B = 0.4969, A = 1.0 },
        hud = { R = 0.0844, G = 0.5583, B = 0.6867, A = 1.0 },
        light = { R = 0.3663, G = 0.8714, B = 1.0000, A = 1.0 },
        muted = { R = 0.2889, G = 0.5692, B = 0.6406, A = 1.0 },
        pale = { R = 0.5841, G = 0.8388, B = 1.0000, A = 1.0 },
    },
    amber = makePreset("amber", {
        dark = "#5E3208",
        primary = "#D98A22",
        hud = "#F5A623",
        light = "#FFE08A",
        muted = "#BA9158",
    }),
    emerald = makePreset("emerald", {
        dark = "#0F522B",
        primary = "#2BB865",
        hud = "#38E07E",
        light = "#A8FFD0",
        muted = "#6BA884",
    }),
    crimson = makePreset("crimson", {
        dark = "#5C1212",
        primary = "#CF3636",
        hud = "#F24444",
        light = "#FFA8A8",
        muted = "#B56E6E",
    }),
    violet = makePreset("violet", {
        dark = "#381866",
        primary = "#8D52E0",
        hud = "#A86BFF",
        light = "#E0C7FF",
        muted = "#9B82BF",
    }),
    white = makePreset("white", {
        dark = "#38424A",
        primary = "#A8B8C4",
        hud = "#D2E0EA",
        light = "#FFFFFF",
        muted = "#8B9AA6",
    }),
}

--- Resolve a preset name (case-insensitive) or hex string ("#FF6600") to a theme.
function M.resolve(spec)
    if type(spec) ~= "string" then
        return nil, "theme must be a preset name or #RRGGBB hex color"
    end
    local trimmed = spec:match("^%s*(.-)%s*$")
    if trimmed == "" then
        return nil, "empty theme"
    end
    local key = trimmed:lower()
    if M.PRESETS[key] then
        return M.PRESETS[key]
    end
    if trimmed:sub(1, 1) == "#" or (#trimmed == 6 and trimmed:match("^%x+$")) then
        return M.fromHex(trimmed)
    end
    return nil, "unknown preset '" .. trimmed .. "' (try: " .. table.concat(M.PRESET_ORDER, ", ") .. ", or #RRGGBB)"
end

--- Return the next preset name in PRESET_ORDER after `currentName`.
function M.nextPresetName(currentName)
    local cur = type(currentName) == "string" and currentName:lower() or ""
    for i, name in ipairs(M.PRESET_ORDER) do
        if name == cur then
            return M.PRESET_ORDER[(i % #M.PRESET_ORDER) + 1]
        end
    end
    return M.PRESET_ORDER[1]
end

--- Classify a shipped linear-RGB color into a theme role, or nil if it is NOT
--- part of the shipped cyan/blue UI palette (white text, gray labels, black
--- shadows, red warnings/damage, yellow alerts, green overshield/friendlies).
---
--- Thresholds were verified against every live CommonTextStyle CDO, HUD MID,
--- and MPC_MetUI_ColorLibrary entry in Halo Campaign Evolved CU4.
function M.classifyShippedColor(r, g, b)
    if type(r) ~= "number" or type(g) ~= "number" or type(b) ~= "number" then
        return nil
    end
    local peak = g > b and g or b
    if peak < 0.03 then
        return nil
    end
    if (peak - r) < 0.015 then
        return nil
    end
    if g <= r * 1.4 or b <= r * 1.4 then
        return nil
    end
    if b < g * 0.85 then
        return nil
    end

    if peak >= 0.75 then
        return "light"
    end
    if peak <= 0.22 then
        return "dark"
    end
    if (r / peak) >= 0.35 then
        return "muted"
    end
    if peak >= 0.54 then
        return "hud"
    end
    return "primary"
end

--- MPC_MetUI_ColorLibrary parameters mapped to theme roles.
--- Alert Red, Alert Yellow, and Dead Red are deliberately excluded.
M.METUI_MPC_PARAMS = {
    { param = "MET Base Alt", role = "dark" },
    { param = "MET Blue", role = "primary" },
    { param = "MET HUD Blue", role = "hud" },
    { param = "MET Light Blue", role = "light" },
    { param = "Footer Color 1", role = "light" },
    { param = "Footer Color 2", role = "muted" },
    { param = "MET Blue Gray", role = "muted" },
}

--- MPC_HaloUI_ColorLibrary blue accent parameters mapped to theme roles.
--- Neutral black, white, and gray parameters are deliberately excluded.
M.HALOUI_MPC_PARAMS = {
    { param = "Light Blue", role = "light" },
    { param = "Gray Blue", role = "muted" },
    { param = "White Blue", role = "pale" },
}

--- Vector parameter names inspected on per-widget in-game HUD materials.
--- Only parameters whose original shipped linear RGB classifies as cyan are
--- overwritten, so white/red/green overrides (overshield, low-ammo red,
--- infinite-ammo white) are never disturbed.
M.HUD_MATERIAL_RULES = {
    {
        match = "MI_UI_HUD_ShieldMeter",
        params = { "Shield Color", "LightColor", "HealthColor" },
    },
    {
        match = "MI_HUDCradleFrame",
        params = { "FrameColor" },
    },
    {
        match = "MI_ObjectiveTrackerFrame",
        params = { "FrameColor" },
    },
    {
        match = "MI_HUDCradleIcon",
        params = {
            "ColorA_PrimaryBase",
            "ColorA_PrimaryStroke",
            "ColorA_SecondaryBase",
            "ColorA_SecondaryStroke",
            "ColorA_CooldownStroke",
            "ColorB_PrimaryBase",
            "ColorB_PrimaryStroke",
            "ColorB_SecondaryBase",
            "ColorB_SecondaryStroke",
            "ColorB_CooldownStroke",
            "Color_Backdrop",
        },
    },
    {
        match = "MI_EquipmentCradleIcon",
        params = {
            "ColorA_PrimaryBase",
            "ColorA_PrimaryStroke",
            "ColorA_SecondaryBase",
            "ColorA_SecondaryStroke",
            "ColorA_CooldownStroke",
            "ColorB_PrimaryBase",
            "ColorB_PrimaryStroke",
            "ColorB_SecondaryBase",
            "ColorB_SecondaryStroke",
            "ColorB_CooldownStroke",
            "Color_Backdrop",
        },
    },
    {
        match = "MI_HUDCradleAmmo",
        params = {
            "ColorA_PrimaryBase",
            "ColorA_PrimaryStroke",
            "ColorA_SecondaryBase",
            "ColorA_SecondaryStroke",
            "ColorB_PrimaryStroke",
            "ColorB_SecondaryStroke",
        },
    },
    {
        match = "MI_MotionTracker_Base",
        params = { "EdgeColor", "PlayerColor" },
    },
    {
        match = "MI_HoldPrompt",
        params = { "ColorA" },
    },
    {
        match = "MI_InteractPromptFrame",
        params = { "GradientColor_Top", "GradientColor_Bottom" },
    },
}

--- Return the parameter list for a HUD material name, or nil if unrelated.
function M.paramsForMaterial(materialName)
    if type(materialName) ~= "string" then
        return nil
    end
    for _, rule in ipairs(M.HUD_MATERIAL_RULES) do
        if materialName:find(rule.match, 1, true) then
            return rule.params
        end
    end
    return nil
end

return M
