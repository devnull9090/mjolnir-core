-- MJOLNIR HUD Color
--
-- Reference UE4SS Lua mod demonstrating BOTH:
--   1. Recoloring Halo Campaign Evolved's Unreal Engine 5 menus and in-game HUD
--      at runtime without touching Blam CHUD tags or recooking Unreal assets.
--   2. Consuming per-mod settings configured in the MJOLNIR Launcher via
--      ModSettings (`ue4ss/mjolnir-settings/MJOLNIRHudColor.json`, declared by
--      the `"settings"` schema in `mod.json`).
--
-- In-game controls:
--   F5                                 cycle built-in presets (when enabled)
--   mjolnir_hud_color <preset|#RRGGBB> switch live in the UE console
--   mjolnir_hud_color reload           re-read launcher settings from disk
--   mjolnir_hud_color_cycle            cycle to the next preset
--
-- Event-driven only (CLAUDE.md, "Lua last"): no per-frame polling loop. Colors
-- are applied once at startup, on world load (ClientRestart), when the HUD or
-- menu activates, and on grenade swap.

local Palette = require("palette")
local ModSettings = require("ModSettings")
local hasControls, Controls = pcall(function()
    local path = debug.getinfo(1, "S").source:match("^@(.+[\\/])")
    return dofile(path .. "../../MJOLNIRCore/Scripts/Controls.lua")
end)
if not hasControls then Controls = nil end

local MOD_ID = "MJOLNIRHudColor"

local SETTING_DEFAULTS = {
    preset = "amber",
    custom_color = "#F5A623",
    recolor_menus = true,
    enable_hotkey = true,
}

local METUI_MPC_PATH = "/Game/UI/Shared/Material_Parameter_Collections/MPC_MetUI_ColorLibrary.MPC_MetUI_ColorLibrary"
local HALOUI_MPC_PATH = "/HaloUI/Assets/MPCs/MPC_HaloUI_ColorLibrary.MPC_HaloUI_ColorLibrary"

local CLASS_MAIN_MENU = "/Game/UI/Frontend/MainMenu/Widgets/WBP_MainMenu.WBP_MainMenu_C"
local CLASS_PAUSE_MENU = "/Game/UI/InGame/PauseMenu/WBP_PauseMenu.WBP_PauseMenu_C"
local CLASS_HUD_MAIN = "/Game/UI/Hud/WBP_HUD_Main.WBP_HUD_Main_C"
local HOOK_CLIENT_RESTART = "/Script/Engine.PlayerController:ClientRestart"
local HOOK_MAIN_MENU = CLASS_MAIN_MENU .. ":BP_OnActivated"
local HOOK_PAUSE_MENU = CLASS_PAUSE_MENU .. ":BP_OnActivated"
local HOOK_GRENADE_SWAP =
    "/Game/UI/Hud/GrenadeCradle/WBP_GrenadeCradle.WBP_GrenadeCradle_C:OnGrenadeSwapAnimMiddlePoint"

local settings = ModSettings.merge(SETTING_DEFAULTS, nil)
local lastConfigRaw = nil
local activeTheme = Palette.PRESETS.amber

-- Cached engine handles (re-resolved only if invalid).
local cache = {
    kml = nil,
    ksl = nil,
    ctsClass = nil,
    metMpc = nil,
    haloMpc = nil,
}

-- Snapshot of original shipped linear RGBA per object so switching back to
-- "default" restores exact originals without restarting the game.
local origMpcParams = {}  -- [slot .. ":" .. param] = { R,G,B,A }
local origTextStyles = {} -- [fullName] = { role = string, orig = {R,G,B,A} }
local origMidParams = {}  -- [midFullName .. ":" .. param] = { role = string, orig = {R,G,B,A} }
local origImageTint = {}  -- [imgFullName] = { role = string, orig = {R,G,B,A} }
local origBrushTint = {}  -- [imgFullName] = { role = string, orig = {R,G,B,A} }

local hooksRegistered = false
local pendingReason = nil
local hasOverrides = false
local lateHooks = {}
local lastHudTag = nil

local function log(msg)
    print("[MJOLNIR HUD Color] " .. tostring(msg) .. "\n")
end

local function valid(obj)
    return obj ~= nil and obj:IsValid()
end

local function themeFromSettings(cfg)
    local spec = cfg.preset
    if type(spec) == "string" and spec:lower() == "custom" then
        spec = cfg.custom_color
    end
    local theme = Palette.resolve(spec)
    return theme or Palette.PRESETS.amber
end

--- Re-read `ue4ss/mjolnir-settings/MJOLNIRHudColor.json`.
--- Only updates `activeTheme` when `force` is true or the file contents changed
--- on disk, so in-game `F5` / console choices stay active until the user saves
--- a new configuration in the launcher.
local function syncSettingsFromDisk(force)
    local loaded, raw = ModSettings.load(MOD_ID, SETTING_DEFAULTS)
    local changed = force or (lastConfigRaw == nil) or (raw ~= lastConfigRaw)
    lastConfigRaw = raw
    settings = loaded
    if changed then
        activeTheme = themeFromSettings(settings)
    end
    return changed
end

local function cachedFind(slot, path)
    if valid(cache[slot]) then
        return cache[slot]
    end
    local obj = StaticFindObject(path)
    if valid(obj) then
        cache[slot] = obj
        return obj
    end
    return nil
end

local function loadAsset(slot, path)
    local obj = cachedFind(slot, path)
    if obj then
        return obj
    end
    local ksl = cachedFind("ksl", "/Script/Engine.Default__KismetSystemLibrary")
    if not ksl then
        return nil
    end
    local ok, loaded = pcall(function()
        local softPath = ksl:MakeSoftObjectPath(path)
        local softRef = ksl:Conv_SoftObjPathToSoftObjRef(softPath)
        return ksl:LoadAsset_Blocking(softRef)
    end)
    if ok and valid(loaded) then
        cache[slot] = loaded
        return loaded
    end
    return nil
end

local function getWorld()
    local pc = FindFirstOf("PlayerController")
    if valid(pc) then
        local ok, world = pcall(function() return pc:GetWorld() end)
        if ok and valid(world) then
            return world
        end
    end
    return nil
end

local function isInGameplayWorld()
    local world = getWorld()
    if not world then
        return false
    end
    local ok, fn = pcall(function() return world:GetFullName() end)
    return ok and type(fn) == "string" and fn:find("/Frontend/", 1, true) == nil
end

local function pickColor(theme, role, orig)
    if theme.isDefault and orig then
        return Palette.withAlpha(orig, orig.A)
    end
    local col = theme[role]
    if not col then
        return nil
    end
    return Palette.withAlpha(col, orig and orig.A or 1.0)
end

-------------------------------------------------------------------------------
-- Layer 1: Material Parameter Collections (46+ UI and HUD materials at once)
-------------------------------------------------------------------------------

local function applyMpcs(theme)
    local world = getWorld()
    local kml = cachedFind("kml", "/Script/Engine.Default__KismetMaterialLibrary")
    if not (world and kml) then
        return 0
    end

    -- When recolor_menus is off, keep the Frontend world's MPC at shipped cyan.
    local effective = (settings.recolor_menus or isInGameplayWorld()) and theme or Palette.PRESETS.default

    local updated = 0
    local function applyOne(slot, path, entries)
        local mpc = loadAsset(slot, path)
        if not mpc then
            return
        end
        for _, entry in ipairs(entries) do
            local key = slot .. ":" .. entry.param
            local orig = origMpcParams[key]
            if not orig then
                local okGet, cur = pcall(function()
                    return kml:GetVectorParameterValue(world, mpc, FName(entry.param))
                end)
                if okGet and cur then
                    orig = { R = cur.R, G = cur.G, B = cur.B, A = cur.A or 1.0 }
                    origMpcParams[key] = orig
                end
            end
            local col = pickColor(effective, entry.role, orig)
            if col then
                local ok = pcall(function()
                    kml:SetVectorParameterValue(world, mpc, FName(entry.param), col)
                end)
                if ok then
                    updated = updated + 1
                end
            end
        end
    end

    applyOne("metMpc", METUI_MPC_PATH, Palette.METUI_MPC_PARAMS)
    applyOne("haloMpc", HALOUI_MPC_PATH, Palette.HALOUI_MPC_PARAMS)
    return updated
end

-------------------------------------------------------------------------------
-- Layer 2: CommonTextStyle Blueprint CDOs + live CommonTextBlocks
-------------------------------------------------------------------------------

local function applyTextStyles(theme)
    local ctsClass = cachedFind("ctsClass", "/Script/CommonUI.CommonTextStyle")
    if not ctsClass then
        return 0
    end

    local touchedClasses = {}
    local updated = 0

    ForEachUObject(function(obj)
        if not (valid(obj) and obj:IsA(ctsClass)) then
            return
        end
        local okName, fullName = pcall(function() return obj:GetFullName() end)
        if not (okName and fullName) then
            return
        end

        local record = origTextStyles[fullName]
        if not record then
            local okCol, col = pcall(function() return obj.Color end)
            if not (okCol and col) then
                return
            end
            local role = Palette.classifyShippedColor(col.R, col.G, col.B)
            if not role then
                return
            end
            record = {
                role = role,
                orig = { R = col.R, G = col.G, B = col.B, A = col.A or 1.0 },
            }
            origTextStyles[fullName] = record
        end

        local isHudStyle = fullName:find("/UI/Hud/", 1, true) ~= nil
        local effective = (settings.recolor_menus or isHudStyle) and theme or Palette.PRESETS.default
        local target = pickColor(effective, record.role, record.orig)
        if not target then
            return
        end

        local okSet = pcall(function()
            obj.Color = target
        end)
        if okSet then
            updated = updated + 1
            local okCls, cls = pcall(function() return obj:GetClass() end)
            if okCls and valid(cls) then
                local okClsName, clsName = pcall(function() return cls:GetFullName() end)
                if okClsName and clsName then
                    touchedClasses[clsName] = true
                end
            end
        end
    end)

    -- Refresh already-constructed CommonTextBlocks so visible screens update live.
    local blocks = FindAllOf("CommonTextBlock")
    if blocks then
        for _, tb in ipairs(blocks) do
            if valid(tb) then
                pcall(function()
                    local style = tb.Style
                    if valid(style) and touchedClasses[style:GetFullName()] then
                        tb:SetStyle(style)
                    end
                end)
            end
        end
    end

    return updated
end

-------------------------------------------------------------------------------
-- Layer 3: Per-widget in-game HUD Dynamic Material Instances
-------------------------------------------------------------------------------

local function applyMidParams(mid, materialName, theme)
    local params = Palette.paramsForMaterial(materialName)
    if not params then
        return 0
    end
    local okName, midName = pcall(function() return mid:GetFullName() end)
    if not (okName and midName) then
        return 0
    end

    local updated = 0
    for _, paramName in ipairs(params) do
        local key = midName .. ":" .. paramName
        local record = origMidParams[key]
        if not record then
            local okGet, cur = pcall(function()
                return mid:K2_GetVectorParameterValue(FName(paramName))
            end)
            if okGet and cur then
                local role = Palette.classifyShippedColor(cur.R, cur.G, cur.B)
                if role then
                    record = {
                        role = role,
                        orig = { R = cur.R, G = cur.G, B = cur.B, A = cur.A or 1.0 },
                    }
                    origMidParams[key] = record
                end
            end
        end
        if record then
            local target = pickColor(theme, record.role, record.orig)
            if target then
                local okSet = pcall(function()
                    mid:SetVectorParameterValue(FName(paramName), target)
                end)
                if okSet then
                    updated = updated + 1
                end
            end
        end
    end
    return updated
end

-------------------------------------------------------------------------------
-- Layer 3 + 4: Live HUD / Menu UImage materials and direct widget tints
-------------------------------------------------------------------------------

local function isLiveInstance(fullName)
    -- Only mutate runtime instances in /Engine/Transient, never cooked templates
    -- under /Game/...:WidgetTree.
    return type(fullName) == "string" and fullName:find("/Engine/Transient.", 1, true) ~= nil
end

local function applyImagesAndHudMaterials(theme)
    local images = FindAllOf("Image")
    if not images then
        return 0, 0
    end

    local midParamsUpdated = 0
    local tintsUpdated = 0
    local visitedMids = {}

    for _, img in ipairs(images) do
        if valid(img) then
            local okName, imgName = pcall(function() return img:GetFullName() end)
            if okName and isLiveInstance(imgName) then
                local isHudWidget = imgName:find("WBP_HUD_Main_C_", 1, true) ~= nil

                -- Layer 3: in-game HUD material instances (promoting static HUD
                -- MaterialInstanceConstants to per-widget MIDs on first touch).
                if isHudWidget then
                    pcall(function()
                        local res = img.Brush.ResourceObject
                        if not valid(res) then
                            return
                        end
                        local resName = res:GetFullName()
                        if Palette.paramsForMaterial(resName) then
                            local dyn = img:GetDynamicMaterial()
                            if valid(dyn) then
                                local dynName = dyn:GetFullName()
                                if not visitedMids[dynName] then
                                    visitedMids[dynName] = true
                                    midParamsUpdated = midParamsUpdated + applyMidParams(dyn, resName, theme)
                                end
                            end
                        end
                    end)
                end

                local effective = (settings.recolor_menus or isHudWidget) and theme or Palette.PRESETS.default

                -- Layer 4a: direct Image.ColorAndOpacity tints (e.g. SquadLeaderIcon,
                -- VoiceIcon, WarningIcon, Countdown brackets/dashes).
                local recTint = origImageTint[imgName]
                if not recTint then
                    local okCol, col = pcall(function() return img.ColorAndOpacity end)
                    if okCol and col then
                        local role = Palette.classifyShippedColor(col.R, col.G, col.B)
                        if role then
                            recTint = {
                                role = role,
                                orig = { R = col.R, G = col.G, B = col.B, A = col.A or 1.0 },
                            }
                            origImageTint[imgName] = recTint
                        end
                    end
                end
                if recTint then
                    local target = pickColor(effective, recTint.role, recTint.orig)
                    if target then
                        local okSet = pcall(function() img:SetColorAndOpacity(target) end)
                        if okSet then
                            tintsUpdated = tintsUpdated + 1
                        end
                    end
                end

                -- Layer 4b: Brush.TintColor (e.g. InfiniteAmmoIcon).
                local recBrush = origBrushTint[imgName]
                if not recBrush then
                    local okCol, col = pcall(function() return img.Brush.TintColor.SpecifiedColor end)
                    if okCol and col then
                        local role = Palette.classifyShippedColor(col.R, col.G, col.B)
                        if role then
                            recBrush = {
                                role = role,
                                orig = { R = col.R, G = col.G, B = col.B, A = col.A or 1.0 },
                            }
                            origBrushTint[imgName] = recBrush
                        end
                    end
                end
                if recBrush then
                    local target = pickColor(effective, recBrush.role, recBrush.orig)
                    if target then
                        local okSet = pcall(function()
                            img.Brush.TintColor.SpecifiedColor = target
                        end)
                        if okSet then
                            tintsUpdated = tintsUpdated + 1
                        end
                    end
                end
            end
        end
    end

    -- Also catch HUD dynamic materials owned by non-Image widgets (e.g.
    -- HaloUIBorder HoldProgressBorder -> MID_MI_HoldPrompt).
    local mids = FindAllOf("MaterialInstanceDynamic")
    if mids then
        for _, dyn in ipairs(mids) do
            if valid(dyn) then
                local okName, dynName = pcall(function() return dyn:GetFullName() end)
                if okName and isLiveInstance(dynName)
                    and dynName:find("WBP_HUD_Main_C_", 1, true)
                    and not visitedMids[dynName] then
                    visitedMids[dynName] = true
                    midParamsUpdated = midParamsUpdated + applyMidParams(dyn, dynName, theme)
                end
            end
        end
    end

    return midParamsUpdated, tintsUpdated
end

local function applyTheme(theme, reason, settingsChanged)
    activeTheme = theme
    -- The shipped palette is already on every new widget. Only visit the
    -- object array when we actually have a previous theme to restore.
    if theme.isDefault and not hasOverrides then
        return
    end

    -- Swapping grenades replaces the icon materials, not the world's MPCs
    -- or text styles. A newly saved preset still needs the full pass.
    local iconsOnly = reason == "grenade_swap" and not settingsChanged
        and hasOverrides and not theme.isDefault
    local mpcCount, styleCount = 0, 0
    if not iconsOnly then
        mpcCount = applyMpcs(theme)
        styleCount = applyTextStyles(theme)
    end
    local midCount, imgCount = applyImagesAndHudMaterials(theme)
    hasOverrides = not theme.isDefault
    log(string.format("Applied '%s' (%s): mpc=%d styles=%d hudParams=%d imgTints=%d",
        theme.name, reason or "manual", mpcCount, styleCount, midCount, imgCount))
end

local function scheduleApply(delayMs, reason)
    if pendingReason then
        -- Never let a queued icon refresh swallow a full menu/world refresh.
        if pendingReason == "grenade_swap" then pendingReason = reason end
        return
    end
    pendingReason = reason
    ExecuteInGameThreadWithDelay(delayMs, function()
        local pending = pendingReason
        pendingReason = nil
        local changed = syncSettingsFromDisk(false)
        applyTheme(activeTheme, pending, changed)
    end)
end

local function registerOnceHook(path, reason, delayMs)
    if lateHooks[path] then
        return true
    end
    local ok = pcall(function()
        RegisterHook(path, function()
            scheduleApply(delayMs, reason)
        end)
    end)
    if ok then
        lateHooks[path] = true
    end
    return ok
end

local function watchBlueprintClass(classPath, activateHook, reason, delayMs, onReady)
    -- If already loaded (e.g. script reload), attach the function hook now.
    if activateHook then
        registerOnceHook(activateHook, reason, delayMs)
    end
    -- NotifyOnNewObject succeeds even before the Blueprint package has loaded.
    pcall(function()
        NotifyOnNewObject(classPath, function(obj)
            ExecuteInGameThreadWithDelay(delayMs, function()
                if onReady then
                    onReady(obj)
                end
                if activateHook then
                    registerOnceHook(activateHook, reason, delayMs)
                end
                syncSettingsFromDisk(false)
                applyTheme(activeTheme, reason)
            end)
        end)
    end)
end

local function setThemeFromSpec(spec)
    if type(spec) == "string" and spec:lower() == "reload" then
        syncSettingsFromDisk(true)
        applyTheme(activeTheme, "reload")
        return true
    end
    local theme, err = Palette.resolve(spec)
    if not theme then
        log(err)
        return false
    end
    applyTheme(theme, "command")
    return true
end

local function cyclePreset()
    local nextName = Palette.nextPresetName(activeTheme.name)
    setThemeFromSpec(nextName)
end

local function pruneStaleHudSnapshots(newHudTag)
    -- Only remove snapshots from a previous WBP_HUD_Main_C_<id> after a new
    -- mission HUD replaces it; never wipe the currently active HUD's originals.
    if not newHudTag or newHudTag == lastHudTag then
        return
    end
    local oldTag = lastHudTag
    lastHudTag = newHudTag
    if not oldTag then
        return
    end
    for _, tbl in ipairs({ origMidParams, origImageTint, origBrushTint }) do
        for k in pairs(tbl) do
            if k:find(oldTag, 1, true) then
                tbl[k] = nil
            end
        end
    end
end

local function registerHooks()
    if hooksRegistered then
        return
    end
    hooksRegistered = true

    -- Re-apply on every world transition (Frontend <-> Campaign <-> Multiplayer)
    -- because UE5 creates a fresh MaterialParameterCollectionInstance per UWorld.
    -- /Script/Engine is always loaded at startup.
    registerOnceHook(HOOK_CLIENT_RESTART, "world", 350)

    -- Watch Blueprint UI/HUD classes with NotifyOnNewObject so hooks bind
    -- cleanly even when those packages load long after startup.
    watchBlueprintClass(CLASS_MAIN_MENU, HOOK_MAIN_MENU, "main_menu", 150)
    watchBlueprintClass(CLASS_PAUSE_MENU, HOOK_PAUSE_MENU, "pause_menu", 150)
    watchBlueprintClass(CLASS_HUD_MAIN, nil, "hud_spawn", 250, function(obj)
        local hudTag = nil
        if valid(obj) then
            local ok, fn = pcall(function() return obj:GetFullName() end)
            if ok and type(fn) == "string" then
                hudTag = fn:match("WBP_HUD_Main_C_%d+")
            end
        end
        pruneStaleHudSnapshots(hudTag)
        -- WBP_GrenadeCradle loads with WBP_HUD_Main; hook swaps now.
        registerOnceHook(HOOK_GRENADE_SWAP, "grenade_swap", 50)
    end)

    -- Hotkey: F5 cycles built-in presets when enabled in launcher settings
    -- (F6-F9 belong to MJOLNIRFlyCam).
    pcall(function()
        if Key and Key.F5 and RegisterKeyBind then
            RegisterKeyBind(Key.F5, {}, function()
                ExecuteInGameThread(function()
                    -- Forge owns F5 for Save Layout. The pause menu can
                    -- still cycle colors there without saving a layout.
                    local taken = Controls and (Controls.console() or Controls.owner() or Controls.feature("editing"))
                    if settings.enable_hotkey and not taken then
                        cyclePreset()
                    end
                end)
            end)
        end
    end)

    -- Console commands for live experimentation and config reload.
    pcall(function()
        RegisterConsoleCommandHandler("mjolnir_hud_color", function(full, params, ar)
            local arg = (params and params[1]) or (type(full) == "string" and full:match("^%S+%s+(%S+)"))
            if not arg or arg == "" then
                local msg = string.format(
                    "Active theme: '%s' (recolor_menus=%s, f5=%s). "
                        .. "Usage: mjolnir_hud_color <preset|#RRGGBB|reload> | Presets: %s",
                    activeTheme.name,
                    tostring(settings.recolor_menus),
                    tostring(settings.enable_hotkey),
                    table.concat(Palette.PRESET_ORDER, ", "))
                log(msg)
                if ar then pcall(function() ar:Log(msg) end) end
                return true
            end
            ExecuteInGameThread(function()
                setThemeFromSpec(arg)
            end)
            return true
        end)
    end)

    pcall(function()
        RegisterConsoleCommandHandler("mjolnir_hud_color_cycle", function()
            ExecuteInGameThread(cyclePreset)
            return true
        end)
        if Controls then Controls.feature("color", true) end
    end)
end

syncSettingsFromDisk(true)

ExecuteInGameThreadWithDelay(2000, function()
    registerHooks()
    syncSettingsFromDisk(false)
    applyTheme(activeTheme, "startup")
end)

log(
    "Loaded (theme: "
        .. activeTheme.name
        .. "; configure in launcher My Mods -> Settings, F5 to cycle, "
        .. "or `mjolnir_hud_color <preset|#RRGGBB|reload>`)."
)
