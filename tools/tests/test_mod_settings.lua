-- Run from the repository root with Lua 5.4, or Python + lupa:
--   lua5.4 tools/tests/test_mod_settings.lua
--
-- Pure-Lua unit tests for the shared ModSettings reader:
--   - Steam Win64 and Xbox WinGDK path resolution
--   - RFC 8259 JSON parser (strings, escapes, numbers, booleans, arrays, objects)
--   - Type-safe merge over defaults (missing file, corrupt JSON, wrong types)
--   - Disk loading and raw-text change detection
--   - Byte-identical parity between canonical MJOLNIRCore and MJOLNIRHudColor copies
--   - Sanity check on mods/MJOLNIRHudColor/mod.json settings schema

local ModSettings = dofile("mods/MJOLNIRCore/Scripts/ModSettings.lua")

local function eq(actual, expected, label)
    assert(actual == expected,
        (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function readAll(path)
    local f = assert(io.open(path, "rb"), "could not open " .. path)
    local data = f:read("*a")
    f:close()
    return data
end

-- 1. Self-contained copies of ModSettings.lua must stay byte-identical.
local coreCopy = readAll("mods/MJOLNIRCore/Scripts/ModSettings.lua")
local hudCopy = readAll("mods/MJOLNIRHudColor/Scripts/ModSettings.lua")
eq(hudCopy, coreCopy, "MJOLNIRHudColor/Scripts/ModSettings.lua matches MJOLNIRCore canonical copy")
eq(readAll("mods/MJOLNIRHud/Scripts/ModSettings.lua"), coreCopy, "MJOLNIRHud shares the canonical settings reader")
local feed = assert(ModSettings.parseJson(readAll("mods/MJOLNIRHud/mod.json"))).settings[1]
local language = assert(ModSettings.parseJson(readAll("mods/MJOLNIRCore/mod.json"))).settings[1]
eq(language.key, "language")
eq(language.type, "select")
eq(language.default, "auto")
eq(language.options[1].value, "auto")
eq(language.options[2].value, "en")
eq(language.options[3].value, "es-419")
eq(ModSettings.merge({ language = "auto" }, { values = { language = "es-419" } }).language, "es-419")
eq(feed.key, "pve_feed")
eq(feed.type, "select")
eq(feed.default, "off")
eq(feed.options[1].value .. "," .. feed.options[2].value .. "," .. feed.options[3].value, "off,grouped,all")

-- 2. Path resolution for both Steam Win64 and Xbox WinGDK.
eq(
    ModSettings.ue4ssRoot("@C:\\Program Files (x86)\\Steam\\steamapps\\common\\Halo Campaign Evolved\\Meteorite\\Binaries\\Win64\\ue4ss\\Mods\\MJOLNIRHudColor\\Scripts\\main.lua"),
    "C:\\Program Files (x86)\\Steam\\steamapps\\common\\Halo Campaign Evolved\\Meteorite\\Binaries\\Win64\\ue4ss",
    "Steam Win64 ue4ssRoot"
)
eq(
    ModSettings.configPath("MJOLNIRHudColor", "@D:/XboxGames/Halo/Content/Meteorite/Binaries/WinGDK/ue4ss/Mods/MJOLNIRHudColor/Scripts/main.lua"),
    "D:\\XboxGames\\Halo\\Content\\Meteorite\\Binaries\\WinGDK\\ue4ss\\mjolnir-settings\\MJOLNIRHudColor.json",
    "Xbox WinGDK configPath"
)
eq(ModSettings.configPath("../escape", "@C:\\ue4ss\\Mods\\A\\Scripts\\main.lua"), nil, "reject path traversal mod id")
eq(ModSettings.ue4ssRoot("@C:\\somewhere\\else\\main.lua"), nil, "non-Mods path returns nil")

-- 3. JSON parser coverage (including BOM, escapes, unicode, negatives, floats, arrays, objects).
local parsed = assert(ModSettings.parseJson(
    '\239\187\191{\n' ..
    '  "schema_version": 1,\n' ..
    '  "values": {\n' ..
    '    "preset": "custom",\n' ..
    '    "custom_color": "#00FF88",\n' ..
    '    "recolor_menus": false,\n' ..
    '    "speed": 2.5,\n' ..
    '    "offset": -12,\n' ..
    '    "label": "hi \\"there\\" \\\\ \\u0041",\n' ..
    '    "ignored_null": null,\n' ..
    '    "list": [1, true, "x"]\n' ..
    '  }\n' ..
    '}\n'
))
eq(parsed.schema_version, 1, "schema_version")
eq(parsed.values.preset, "custom", "string value")
eq(parsed.values.custom_color, "#00FF88", "color value")
eq(parsed.values.recolor_menus, false, "boolean false preserved")
eq(parsed.values.speed, 2.5, "float value")
eq(parsed.values.offset, -12, "negative int value")
eq(parsed.values.label, 'hi "there" \\ A', "escaped string + \\u0041")
eq(parsed.values.list[2], true, "array boolean")

local badJson, err = ModSettings.parseJson('{ "broken": ')
eq(badJson, nil, "broken JSON returns nil")
assert(type(err) == "string", "broken JSON returns error string")

-- 4. Type-safe merge over defaults (mismatched types fall back safely).
local defaults = {
    preset = "amber",
    custom_color = "#F5A623",
    recolor_menus = true,
    scale = 1.0,
}
local merged = ModSettings.merge(defaults, {
    schema_version = 1,
    values = {
        preset = "emerald",
        custom_color = 12345,       -- wrong type -> keep default
        recolor_menus = false,      -- valid false -> override default true
        scale = "not-a-number",     -- wrong type -> keep default
        extra_ignored = "ignored",
    },
})
eq(merged.preset, "emerald", "valid string overrides default")
eq(merged.custom_color, "#F5A623", "wrong type falls back to default")
eq(merged.recolor_menus, false, "false boolean overrides true default")
eq(merged.scale, 1.0, "wrong number type falls back to default")
eq(merged.extra_ignored, nil, "undeclared extra keys ignored when defaults given")

-- 5. Disk load: missing file returns defaults + empty raw string; real file returns values + raw.
local missingCfg, missingRaw = ModSettings.load("MJOLNIRHudColor", defaults, {
    path = "definitely_missing_mjolnir_settings_test.json",
})
eq(missingCfg.preset, "amber", "missing file uses defaults")
eq(missingRaw, "", "missing file raw is empty")

local tmpPath = os.tmpname()
local wf = assert(io.open(tmpPath, "wb"))
wf:write('{"schema_version":1,"values":{"preset":"custom","custom_color":"#FF44AA","recolor_menus":false}}\n')
wf:close()

local loadedCfg, loadedRaw = ModSettings.load("MJOLNIRHudColor", defaults, { path = tmpPath })
os.remove(tmpPath)
eq(loadedCfg.preset, "custom", "loaded preset from file")
eq(loadedCfg.custom_color, "#FF44AA", "loaded custom_color from file")
eq(loadedCfg.recolor_menus, false, "loaded recolor_menus from file")
eq(loadedCfg.scale, 1.0, "omitted key keeps default")
assert(#loadedRaw > 0, "loaded raw text non-empty for change detection")

-- 6. Validate mods/MJOLNIRHudColor/mod.json parses cleanly and declares its settings schema.
local hudManifest = assert(ModSettings.parseJson(readAll("mods/MJOLNIRHudColor/mod.json")))
assert(type(hudManifest.settings) == "table" and #hudManifest.settings == 4, "MJOLNIRHudColor declares 4 settings")
eq(hudManifest.settings[1].key, "preset", "first setting is preset")
eq(hudManifest.settings[2].key, "custom_color", "second setting is custom_color")
eq(hudManifest.settings[2].type, "color", "custom_color is a color picker")
eq(hudManifest.settings[2].visible_when.key, "preset", "custom_color conditional on preset")
eq(hudManifest.settings[2].visible_when.equals, "custom", "custom_color visible when preset == custom")

print("test_mod_settings: all assertions passed")
