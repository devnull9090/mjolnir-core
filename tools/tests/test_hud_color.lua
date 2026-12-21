-- Run from the repository root with Lua 5.4, or Python + lupa:
--   lua5.4 tools/tests/test_hud_color.lua
--
-- Pure-Lua tests for mods/MJOLNIRHudColor/Scripts/palette.lua and main.lua:
-- sRGB <-> linear conversion, hex parsing, automatic palette derivation,
-- preset lookup/cycling, shipped-cyan classification, and HUD material rules.
-- Must load cleanly without UE4SS globals.

local Palette = dofile("mods/MJOLNIRHudColor/Scripts/palette.lua")

local function eq(actual, expected, label)
    assert(actual == expected,
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function near(actual, expected, eps, label)
    eps = eps or 0.002
    assert(math.abs(actual - expected) <= eps,
        string.format("%s: expected %.5f (+/- %.5f), got %.5f",
            label or "number", expected, eps, actual))
end

-- 1. sRGB <-> linear round-trip and exact endpoints.
near(Palette.srgbToLinear(0.0), 0.0, 1e-6, "sRGB 0 -> linear 0")
near(Palette.srgbToLinear(1.0), 1.0, 1e-6, "sRGB 1 -> linear 1")
near(Palette.linearToSrgb(0.0), 0.0, 1e-6, "linear 0 -> sRGB 0")
near(Palette.linearToSrgb(1.0), 1.0, 1e-6, "linear 1 -> sRGB 1")
near(Palette.srgbToLinear(0.5), 0.21404, 0.0005, "sRGB 0.5 -> linear ~0.214")
for _, v in ipairs({ 0.01, 0.04, 0.1, 0.25, 0.5, 0.75, 0.95 }) do
    near(Palette.linearToSrgb(Palette.srgbToLinear(v)), v, 0.0001, "round-trip " .. tostring(v))
end

-- 2. Hex parsing matches shipped MPC_MetUI_ColorLibrary values.
local metBlue = assert(Palette.parseHex("#57ABBB"))
near(metBlue.R, 0.0953, 0.003, "MET Blue R")
near(metBlue.G, 0.4072, 0.003, "MET Blue G")
near(metBlue.B, 0.4969, 0.003, "MET Blue B")
eq(metBlue.A, 1.0, "MET Blue alpha")
eq(Palette.toHex(metBlue), "#57ABBB", "toHex round-trip")

local shortHex = assert(Palette.parseHex("#f80"))
eq(Palette.toHex(shortHex), "#FF8800", "3-digit hex expansion")

local bareHex = assert(Palette.parseHex("38e07e"))
eq(Palette.toHex(bareHex), "#38E07E", "bare 6-digit hex without #")

local bad, err = Palette.parseHex("not-a-color")
eq(bad, nil, "invalid hex returns nil")
assert(type(err) == "string", "invalid hex returns error message")

local badLen = Palette.parseHex("#12345")
eq(badLen, nil, "5-digit hex rejected")

-- 3. Single-hex palette derivation preserves monotonic brightness ordering.
local orange = assert(Palette.fromHex("#FF6600"))
eq(orange.isDefault, false, "custom hex is not default")
assert(orange.dark.R < orange.primary.R, "dark darker than primary")
assert(orange.primary.R < orange.hud.R, "primary slightly darker than hud")
assert(orange.hud.G < orange.light.G, "light lifted toward white")
assert(orange.light.B < orange.pale.B, "pale lifted further toward white")

-- 4. Presets and cycling.
for _, name in ipairs(Palette.PRESET_ORDER) do
    local p = Palette.PRESETS[name]
    assert(p ~= nil, "preset exists: " .. name)
    for _, role in ipairs({ "dark", "primary", "hud", "light", "muted", "pale" }) do
        assert(type(p[role]) == "table", name .. " has role " .. role)
        assert(p[role].R >= 0 and p[role].R <= 1, name .. "." .. role .. ".R in [0,1]")
        assert(p[role].G >= 0 and p[role].G <= 1, name .. "." .. role .. ".G in [0,1]")
        assert(p[role].B >= 0 and p[role].B <= 1, name .. "." .. role .. ".B in [0,1]")
    end
end
eq(Palette.PRESETS.default.isDefault, true, "default preset marks isDefault")
eq(Palette.PRESETS.amber.isDefault, false, "amber preset is not default")

eq(Palette.resolve("AMBER"), Palette.PRESETS.amber, "case-insensitive preset lookup")
eq(Palette.resolve("  emerald  "), Palette.PRESETS.emerald, "trimmed preset lookup")
local resolvedHex = assert(Palette.resolve("#FF6600"))
eq(resolvedHex.name, "#FF6600", "hex resolution names itself")
local unknown = Palette.resolve("magenta_nope")
eq(unknown, nil, "unknown preset rejected")

eq(Palette.nextPresetName("amber"), "emerald", "cycle amber -> emerald")
eq(Palette.nextPresetName("default"), "amber", "cycle wraps default -> amber")
eq(Palette.nextPresetName("#FF6600"), "amber", "cycle from custom hex starts at first preset")

-- 5. Shipped cyan classifier against every live color measured in CU4.
local expectedRoles = {
    -- Dark teals
    { 0.0160, 0.1441, 0.1746, "dark",    "MET Base Alt" },
    { 0.0103, 0.0685, 0.0953, "dark",    "Cradle ColorA_SecondaryBase / Backdrop" },
    { 0.0356, 0.1306, 0.1545, "dark",    "Equipment Color_Backdrop" },
    { 0.0100, 0.0500, 0.0600, "dark",    "InteractPrompt GradientColor_Top" },
    -- Primary blues
    { 0.0953, 0.4072, 0.4969, "primary", "MET Blue / Shield Color / LightColor" },
    { 0.0941, 0.4078, 0.4980, "primary", "BP_MeteoriteButton_Rest_TextStyle" },
    { 0.0500, 0.2600, 0.3300, "primary", "Equipment ColorB_SecondaryStroke" },
    -- HUD cyans
    { 0.0844, 0.5583, 0.6867, "hud",     "MET HUD Blue / FrameColor / PrimaryBase" },
    { 0.0865, 0.5271, 0.6584, "hud",     "BP_Cradle_SecondaryNumber_TextStyle" },
    { 0.1046, 0.5841, 0.7305, "hud",     "MotionTracker EdgeColor" },
    { 0.0999, 0.5271, 0.5583, "hud",     "MotionTracker PlayerColor" },
    -- Light highlights
    { 0.3663, 0.8714, 1.0000, "light",   "MET Light Blue / Button_Focus" },
    { 0.3636, 0.8412, 0.9288, "light",   "BP_Cradle_MainNumber_TextStyle" },
    { 0.3763, 0.9734, 0.9301, "light",   "ShieldMeter HealthColor / Footer Color 1" },
    { 0.2159, 0.7758, 1.0000, "light",   "Cradle ColorB_PrimaryBase" },
    -- Muted teal-grays
    { 0.2889, 0.5692, 0.6406, "muted",   "MET Blue Gray" },
    { 0.1221, 0.3050, 0.2918, "muted",   "Footer Color 2" },
    -- Non-theme colors that MUST be skipped (nil)
    { 1.0000, 1.0000, 1.0000, nil,       "Pure white text / borders" },
    { 0.6910, 0.6910, 0.6910, nil,       "Gray version watermark" },
    { 0.0000, 0.0000, 0.0000, nil,       "Black" },
    { 0.6376, 0.0802, 0.0802, nil,       "Alert Red / FrameColor_Empty" },
    { 1.0000, 0.0000, 0.0000, nil,       "Dead Red" },
    { 1.0000, 0.3613, 0.3613, nil,       "Respawn warning red" },
    { 1.0000, 0.6724, 0.2270, nil,       "Alert Yellow" },
    { 0.0200, 0.7100, 0.1300, nil,       "Overshield green" },
    { 0.0000, 1.0000, 0.0000, nil,       "Friendly reticle green" },
}
for _, case in ipairs(expectedRoles) do
    eq(Palette.classifyShippedColor(case[1], case[2], case[3]), case[4], case[5])
end

-- 6. Alpha preservation helper.
local tinted = Palette.withAlpha(Palette.PRESETS.amber.primary, 0.5)
eq(tinted.A, 0.5, "withAlpha keeps explicit alpha")
eq(tinted.R, Palette.PRESETS.amber.primary.R, "withAlpha keeps RGB")

-- 7. HUD material rule matching.
assert(Palette.paramsForMaterial("/Game/UI/Hud/ShieldBar/MI_UI_HUD_ShieldMeter.MI_UI_HUD_ShieldMeter") ~= nil,
    "ShieldMeter matched")
assert(Palette.paramsForMaterial("MID_MI_HUDCradleFrame_Weapons_2147480845") ~= nil,
    "Weapon cradle frame matched")
assert(Palette.paramsForMaterial("MI_HUDCradleIcon_FragGrenade") ~= nil,
    "Grenade icon matched")
eq(Palette.paramsForMaterial("MI_MetUI_DamageIndicator"), nil,
    "Directional damage indicator excluded")
eq(Palette.paramsForMaterial("MI_KillMarker"), nil,
    "Kill marker excluded")

-- 8. Drive the real event handlers with a single live text style. The launcher
-- can change the preset before the next hook, independently of console choices.
local hooks, spawns, commands = {}, {}, {}
local binds, shared = {}, {}
local preset, scans, searches = "default", 0, 0
local style = {
    IsValid = function() return true end,
    IsA = function() return true end,
    GetFullName = function() return "/Game/UI/Hud/Example.Default__Example_C" end,
    Color = { R = 0.084, G = 0.553, B = 0.684, A = 0.63 },
}
local original = style.Color
local settings = dofile("mods/MJOLNIRHudColor/Scripts/ModSettings.lua")
settings.load = function(_, defaults)
    return settings.merge(defaults, { preset = preset }), preset
end
local env = setmetatable({
    ModRef = { GetSharedVariable = function(_, key) return shared[key] end,
        SetSharedVariable = function(_, key, value) shared[key] = value end },
    Key = { F5 = "F5" },
    RegisterKeyBind = function(k, _, fn) binds[k] = fn end,
    require = function(name) return assert(({ palette = Palette, ModSettings = settings })[name]) end,
    print = function() end,
    ExecuteInGameThread = function(fn) fn() end,
    ExecuteInGameThreadWithDelay = function(_, fn) fn() end,
    RegisterHook = function(path, fn) hooks[path:match(":(.+)$")] = fn end,
    NotifyOnNewObject = function(path, fn) spawns[path:match("%.([^%.]+)$")] = fn end,
    RegisterConsoleCommandHandler = function(name, fn) commands[name] = fn end,
    StaticFindObject = function() searches = searches + 1; return style end,
    FindFirstOf = function() searches = searches + 1 end,
    FindAllOf = function() searches = searches + 1; return {} end,
    ForEachUObject = function(fn) scans = scans + 1; fn(style) end,
}, { __index = _G })
env._G = env
function env.dofile(path)
    return assert(loadfile(path, "t", env))()
end
assert(loadfile("mods/MJOLNIRHudColor/Scripts/main.lua", "t", env))()
local function choose(name) commands.mjolnir_hud_color(nil, {name}) end
local function exerciseHud()
    hooks.ClientRestart()
    spawns.WBP_HUD_Main_C()
    hooks.OnGrenadeSwapAnimMiddlePoint()
    spawns.WBP_PauseMenu_C()
    hooks.BP_OnActivated()
end
exerciseHud()
choose("reload")
eq(scans, 0, "stock HUD never enumerates UObjects")
eq(searches, 0, "stock HUD never searches for assets or widgets")
choose("amber")
assert(style.Color.R ~= original.R, "live theme still recolors text")
eq(style.Color.A, original.A, "live theme preserves alpha")
local beforeSwap = scans
local beforeSearches = searches
hooks.OnGrenadeSwapAnimMiddlePoint()
eq(scans, beforeSwap, "grenade swap leaves text styles alone")
assert(searches > beforeSearches, "custom swap still refreshes materials")
local immediate, queued = env.ExecuteInGameThreadWithDelay, {}
env.ExecuteInGameThreadWithDelay = function(_, fn) queued[#queued + 1] = fn end
hooks.OnGrenadeSwapAnimMiddlePoint()
hooks.ClientRestart()
eq(#queued, 1, "swap and world updates share one callback")
queued[1]()
env.ExecuteInGameThreadWithDelay = immediate
eq(scans, beforeSwap + 1, "world update takes priority over a pending swap")
choose("default")
for _, key in ipairs({"R", "G", "B", "A"}) do
    eq(style.Color[key], original[key], "exact restoration of " .. key)
end
local restored = searches
exerciseHud()
eq(searches, restored, "restored HUD stays idle")
preset = "emerald"
hooks.OnGrenadeSwapAnimMiddlePoint()
assert(style.Color.R ~= original.R, "a settings change on a swap still updates the whole HUD")
preset = "default"
hooks.ClientRestart()
eq(style.Color.R, original.R, "launcher restores stock color")

eq(shared["MJOLNIR.controls.color"], "1", "pause menu can discover the color action")
shared["MJOLNIR.controls.owner"] = "chat"
binds.F5()
eq(style.Color.R, original.R, "typing keeps F5 from changing the HUD")
shared["MJOLNIR.controls.owner"] = ""
shared["MJOLNIR.controls.editing"] = "1"
binds.F5()
eq(style.Color.R, original.R, "F5 belongs to Forge Save Layout")
assert(commands.mjolnir_hud_color_cycle())
assert(style.Color.R ~= original.R, "pause action can still change color in Forge")
choose("default")
shared["MJOLNIR.controls.editing"] = ""
binds.F5()
assert(style.Color.R ~= original.R, "F5 works again when Forge releases it")

print("test_hud_color: all assertions passed")
