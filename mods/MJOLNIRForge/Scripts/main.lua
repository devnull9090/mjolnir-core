-- MJOLNIR Forge: Halo Reach's Forge, still inside the simulation, driven from
-- the keyboard (docs/re/forge_engine.md).
--
-- A FORGE game (MJOLNIRLobby's game type of that name) starts the map under
-- the simulation's sandbox engine. There, each player can turn into the
-- Monitor, fly, and grab, move, duplicate and delete the map's objects: the
-- engine does all of it, through the requests a Reach Forge session sent.
-- Nothing in this game binds the controls that send them, so this mod does:
--
--   * native\mjolnir_forge.dll (native/forge) hooks a routine the sandbox
--     engine runs every tick and turns each command below into the engine's
--     own request, on the simulation's thread;
--   * this script binds the keys, and shows what the editor is doing in a
--     small panel while a Forge game runs.
--
-- Keys (defaults; keys.txt next to this mod overrides them, one
-- `action=KEY` per line, KEY a UE4SS Key name such as B or PAGE_UP):
--
--   B          toggle: the Monitor, and back to your Spartan
--   V          grab: pick up what the cursor is on, or drop what you hold
--   N          duplicate: copy the target at the cursor (needs a palette entry)
--   Delete     delete: the target (what you hold, else what you aim at)
--   Page Down / Page Up   nearer / farther: pull a held object in, or push it out
--   Insert     place: a new object from the palette, at the cursor, held
--   Left / Right   the palette's previous / next category
--   Up / Down      the previous / next object in the category
--   F5         save: this map's layout, to layouts\<MAP>.mvar (the old one
--              goes to layouts\history)
--   F6         load: the saved layout, replacing the objects on the map now;
--              with none saved, the newest one in history comes back
--   F2         revert, on a second press: the map's own layout (the saved
--              one goes to history)
--   K / L      the target's team (neutral, red, blue) / Megalo label
--   J / O      the target's respawn time / spawn order
--   P          the target teleporter's channel (sender and receiver must match)
--   , / .      turn what you carry, or place next, left / right
--   F3         physics: cycle the target's Normal / Fixed / Phased mode
--   F4         grid: cycle position snapping (off, 0.25, 0.5, 1, 2, 4 metres)
--   F10        rotation_snap: cycle angle snapping (off, 90, 45, 30, 15, 5 degrees)
--              With snapping off, comma / period still turn by 22.5 degrees.
--
-- A map with a saved layout starts every game with it, Forge or not (the DLL
-- swaps it in where the engine builds the map's objects).
--
-- The Monitor moves with the game's own controls. A key typed into match
-- chat is ignored here, and the DLL drops a command the simulation did not
-- act on within 0.75 s (the pause menu stops it ticking).

pcall(collectgarbage, "generational")

local function modDirectory()
    local source = debug.getinfo(1, "S").source or ""
    local root = source:gsub("^@", ""):gsub("/", "\\")
    for _ = 1, 2 do
        root = root:match("^(.*)\\[^\\]*$") or root
    end
    return root .. "\\"
end

local MOD = modDirectory()
local hasControls, Controls = pcall(dofile, MOD .. "..\\MJOLNIRCore\\Scripts\\Controls.lua")
if not hasControls then Controls = nil end
local DLL = MOD .. "native\\mjolnir_forge.dll"
local STATE = MOD .. "native\\forge_state.txt"
local PALETTE = MOD .. "native\\forge_palette.txt"
local LABELS_FILE = MOD .. "native\\forge_labels.txt"
local STATUS = MOD .. "native\\status.txt"
local KEYS_FILE = MOD .. "keys.txt"
local PACK_INVENTORY = MOD .. "..\\..\\MJOLNIRForgePacks\\installed.json"
local Hud
local Theme
local Menu
local Telemetry
local Browser
local Shapes

local POLL_MS = 100
local IDLE_POLL_MS = 500
local OVERLAY_POLL_MS = 33
local idleAsyncTicks = 0

-- Keys the Blam keyboard preset leaves free (read in game through
-- BlamInputMapper:GetKeyForAction, 2026-10-24): G and C throw grenades, Z
-- and X zoom, E, Q, F and R are taken too.
local DEFAULT_KEYS = {
    toggle = "B",
    grab = "V",
    duplicate = "N",
    delete = "DEL",
    nearer = "PAGE_DOWN",
    farther = "PAGE_UP",
    place = "INS",
    prev_category = "LEFT_ARROW",
    next_category = "RIGHT_ARROW",
    prev_item = "UP_ARROW",
    next_item = "DOWN_ARROW",
    -- HOME opens MJOLNIRHud's chat; F7-F9 are MJOLNIRFlyCam's.
    save = "F5",
    load = "F6",
    revert = "F2",
    -- T and Y are MJOLNIRHud's chat keys.
    team = "K",
    label = "L",
    respawn = "J",
    order = "O",
    channel = "P",
    rotate_left = "OEM_COMMA",
    rotate_right = "OEM_PERIOD",
    physics = "F3",
    grid = "F4",
    rotation_snap = "F10",
    axes_mode = "OEM_MINUS",
    drop_fixed = "OEM_PLUS",
    create_menu = "F1",
    menu = "M",
    menu_confirm = "RETURN",
    menu_close = "END",
}

local LABELS = {
    toggle = "Monitor",
    grab = "grab / drop",
    duplicate = "duplicate",
    delete = "delete",
    nearer = "nearer",
    farther = "farther",
    place = "place",
    prev_category = "category",
    next_category = "category",
    prev_item = "object",
    next_item = "object",
    save = "save layout",
    load = "load layout",
    revert = "map's own layout",
    team = "team",
    label = "label",
    respawn = "respawn",
    order = "spawn order",
    channel = "teleporter channel",
    rotate_left = "turn left",
    rotate_right = "turn right",
    physics = "physics mode",
    grid = "position grid",
    rotation_snap = "rotation snap",
    axes_mode = "rotation axes",
    drop_fixed = "drop fixed",
    create_menu = "create menu",
    menu = "inspector",
}

local ORDER = { "toggle", "grab", "duplicate", "delete", "nearer", "farther", "place",
    "prev_category", "next_category", "prev_item", "next_item", "save", "load", "revert",
    "team", "label", "respawn", "order", "channel", "rotate_left", "rotate_right",
    "physics", "grid", "rotation_snap", "axes_mode", "drop_fixed" }

local UI_ORDER = { "create_menu", "menu", "menu_confirm", "menu_close" }

-- Updating Lua before the DLL must not disable the existing editor. Older
-- snapshots omit these fields, so the HUD keeps its original controls.
local OPTIONAL_ACTIONS = {
    physics = true, grid = true, rotation_snap = true,
    axes_mode = true, drop_fixed = true,
}

local V2_EXPORTS = {
    "api_v2", "set_property", "set_shape", "set_quota", "set_transform",
    "nudge_transform", "reset_rotation", "megalo_triggers", "new_round",
    "delete_all_type", "delete_all_palette", "set_variant", "select_palette",
    "get_labels", "set_ui_capture", "poll_ui_events", "set_pad_preset", "notify_kbm",
}

local function log(text)
    print("[MJOLNIR Forge] " .. tostring(text) .. "\n")
end

-- Report game-thread work through the same bounded channel as the other
-- mods. Otherwise the hitch log misleadingly says "none of our timed loops"
-- when a Forge light scan or HUD update stalls a frame.
local function reportWork(name, started)
    local took = os.clock() - started
    if took < 0.001 then return end
    pcall(function()
        local mod = rawget(_G, "ModRef")
        local work = mod:GetSharedVariable("MJOLNIR.work")
        work = type(work) == "string" and work or ""
        if #work < 4000 then
            mod:SetSharedVariable("MJOLNIR.work",
                string.format("%s%.3f|Forge|%s|%.0f;", work, started, name, took * 1000))
        end
    end)
end

local function readFile(path, limit)
    local f = io.open(path, "rb")
    if not f then return nil end
    local text = f:read(limit or "a")
    f:close()
    return text
end

--------------------------------------------------------------------------------
-- The native half
--------------------------------------------------------------------------------

local native = {}

local function loadNative()
    if native.pump then return true end
    if not (package and package.loadlib) then
        log("this Lua has no package.loadlib; the native half cannot load")
        return false
    end
    local loaded = {}
    local names = { "open", "pump" }
    for _, action in ipairs(ORDER) do names[#names + 1] = action end
    for _, name in ipairs(names) do
        local f, err = package.loadlib(DLL, "mjolnir_forge_" .. name)
        if not f then
            if OPTIONAL_ACTIONS[name] then
                log(name .. " needs an updated native Forge DLL")
            else
                log("cannot load " .. DLL .. ": " .. tostring(err))
                return false
            end
        end
        loaded[name] = f
    end
    for _, name in ipairs(V2_EXPORTS) do
        local f = package.loadlib(DLL, "mjolnir_forge_" .. name)
        if f then loaded[name] = f end
    end
    native = loaded
    return true
end

--------------------------------------------------------------------------------
-- Keys
--------------------------------------------------------------------------------

local function keyNames()
    local keys = {}
    for action, name in pairs(DEFAULT_KEYS) do keys[action] = name end
    for line in (readFile(KEYS_FILE) or ""):gmatch("[^\r\n]+") do
        local action, name = line:match("^%s*([%w_]+)%s*=%s*([%w_]+)%s*$")
        if action and DEFAULT_KEYS[action] then keys[action] = string.upper(name) end
    end
    return keys
end

-- MJOLNIRHud's chat box: a key typed there is not a Forge command.
local chat = { widget = nil, nextFind = 0 }

local function activeChat(w)
    local ok, active = pcall(function()
        if not (w and w:IsValid()) then return false end
        local name = w:GetFName():ToString()
        return not name:find("^Default__") and not name:find("^MJOLNIR_UI_ClassPin_") and w:IsInViewport()
    end)
    return ok and active
end

local function typingInChat()
    local w = chat.widget
    if not activeChat(w) then
        chat.widget = nil
        if os.clock() < chat.nextFind then return false end
        chat.nextFind = os.clock() + 2
        for _, candidate in ipairs(FindAllOf("WBP_MJOLNIRChat_C") or {}) do
            if activeChat(candidate) then
                w, chat.widget = candidate, candidate
                break
            end
        end
        if not chat.widget then return false end
    end
    local ok, focused = pcall(function() return w.ChatInput:HasKeyboardFocus() end)
    return ok and focused == true
end

-- A bind can fire twice for one press.
local lastPress = {}
local latestState = {}
local latestLabels = {}
local palette = {}
local menuDirty = false
local paused = false

local function blocked()
    local owner = Controls and Controls.owner()
    return paused or (owner ~= nil and owner ~= "forge")
end

-- Publish keyboard opens and pause transitions immediately. Otherwise
-- XInput can still edit the world until the next HUD refresh.
local lastUiCapture, lastSuspended = false, false
local function syncCapture(active, suspended)
    if active == nil then active = latestState.forge == "1" and latestState.player ~= "-1" end
    if suspended == nil then suspended = active and blocked() end
    local overlay = (Menu and Menu:isOpen()) or (Browser and Browser:isOpen()) or false
    local capture = active and overlay and not suspended
    if Controls and capture ~= lastUiCapture then Controls.capture("forge", capture) end
    if native.set_ui_capture and (capture or suspended or lastUiCapture or lastSuspended) then
        pcall(native.set_ui_capture, capture, suspended)
    end
    lastUiCapture, lastSuspended = capture, suspended
    return overlay
end

local MENU_ROUTE = {
    prev_item = "up",
    next_item = "down",
    prev_category = "left",
    next_category = "right",
    nearer = "prev_tab",
    farther = "next_tab",
}

local BROWSER_ROUTE = {
    prev_item = "up",
    next_item = "down",
    prev_category = "left",
    next_category = "right",
    nearer = "page_down",
    farther = "page_up",
}

local function routeOverlayEvent(ev)
    if ev == "open_create" or ev == "toggle_create" then
        if Menu and Menu:isOpen() then Menu:close(true) end
        if Browser then
            if ev == "toggle_create" and Browser:isOpen() then Browser:close()
            else Browser:open(latestState, palette) end
            menuDirty = true
        end
        return true
    elseif ev == "open_inspector" or ev == "toggle_inspector" or ev == "open_tools" then
        if Browser and Browser:isOpen() then Browser:close(true) end
        if Menu then
            if ev == "toggle_inspector" and Menu:isOpen() then
                Menu:close()
            else
                Menu:open(ev == "open_tools" and "TOOLS" or "PROPERTIES")
            end
            menuDirty = true
        end
        return true
    end
    if Browser and Browser:isOpen() then
        local res = Browser:handleInput(ev, latestState, palette, native)
        if res == "open_inspector" and Menu then
            Menu:open("PROPERTIES")
            menuDirty = true
            return true
        elseif res then
            menuDirty = true
            return true
        end
    elseif Menu and Menu:isOpen() then
        local res = Menu:handleInput(ev, latestState, latestLabels, palette, native)
        if res == "open_browser" and Browser then
            Browser:open(latestState, palette)
            menuDirty = true
            return true
        elseif res then
            menuDirty = true
            return true
        end
    end
    return false
end

local function bind(action, keyName)
    local key = Key and Key[keyName]
    if not key then
        log("no UE4SS key named " .. tostring(keyName) .. " for " .. action)
        return false
    end
    local function press(now)
        if latestState.forge ~= "1" or latestState.player == "-1" or blocked() then return end
        if Controls and Controls.console() then return end
        if lastPress[action] and now - lastPress[action] < 0.2 then return end
        lastPress[action] = now
        if (not Controls or not rawget(_G, "ModRef")) and typingInChat() then return end
        if native.notify_kbm then pcall(native.notify_kbm) end
        if action == "create_menu" and Browser then
            if not Browser:isOpen() and Menu and Menu:isOpen() then Menu:close(true) end
            if Browser:handleInput("toggle", latestState, palette, native) then menuDirty = true end
            syncCapture()
            return
        elseif action == "menu" and Menu then
            if not Menu:isOpen() and Browser and Browser:isOpen() then Browser:close(true) end
            if Menu:handleInput("toggle", latestState, latestLabels, palette, native) then menuDirty = true end
            syncCapture()
            return
        elseif action == "menu_confirm" or action == "menu_close" then
            routeOverlayEvent(action == "menu_confirm" and "confirm" or "close")
            syncCapture()
            return
        elseif Browser and Browser:isOpen() and BROWSER_ROUTE[action] then
            if routeOverlayEvent(BROWSER_ROUTE[action]) then return end
            return
        elseif Menu and Menu:isOpen() and MENU_ROUTE[action] then
            if routeOverlayEvent(MENU_ROUTE[action]) then return end
            return
        end
        if (Menu and Menu:isOpen()) or (Browser and Browser:isOpen()) then return end
        if native[action] then pcall(native[action]) end
    end
    -- UE4SS calls a bind on its own thread, where touching engine objects is
    -- unsafe: note the time there, act on the game's thread.
    local ok = pcall(RegisterKeyBind, key, {}, function()
        local at = os.clock()
        ExecuteInGameThread(function() press(at) end)
    end)
    if not ok then log("could not bind " .. keyName .. " to " .. action) end
    return ok
end

--------------------------------------------------------------------------------
-- The panel: a UMG text block made from Lua (the one route to the screen in
-- this Shipping build), hidden, never removed (removing one hung the game).
--------------------------------------------------------------------------------

local PANEL_X, PANEL_Y = 40, 360
local PANEL_SCALE = 1.2
local VISIBLE_NO_HIT_TEST = 3
local COLLAPSED = 1

local panel = { widget = nil, text = nil, shown = nil }

local function panelWidget()
    local w, t = panel.widget, panel.text
    if w and t and w:IsValid() and t:IsValid() then
        if not w:IsInViewport() then
            pcall(function()
                w:AddToViewport(1000)
                w:SetPositionInViewport({ X = PANEL_X, Y = PANEL_Y }, false)
            end)
        end
        if w:IsInViewport() then return w, t end
    end
    w, t = nil, nil
    local built = pcall(function()
        local UEHelpers = require("UEHelpers")
        local pc = UEHelpers.GetPlayerController()
        if not pc or not pc:IsValid() then error("no player controller") end
        local library = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
        w = library:Create(pc, StaticFindObject("/Script/UMG.UserWidget"), pc)
        local tree = w.WidgetTree
        t = StaticConstructObject(StaticFindObject("/Script/UMG.TextBlock"), tree, FName("MJOLNIRForgeText"))
        tree.RootWidget = t
        t:SetColorAndOpacity({ SpecifiedColor = { R = 0.55, G = 0.85, B = 1, A = 1 }, ColorUseRule = 0 })
        t:SetShadowOffset({ X = 1.5, Y = 1.5 })
        t:SetShadowColorAndOpacity({ R = 0, G = 0, B = 0, A = 0.9 })
        t:SetRenderTransformPivot({ X = 0, Y = 0 })
        t:SetRenderScale({ X = PANEL_SCALE, Y = PANEL_SCALE })
        w:AddToViewport(1000)
        w:SetPositionInViewport({ X = PANEL_X, Y = PANEL_Y }, false)
    end)
    if not built or not w or not w:IsValid() then return nil end
    panel.widget, panel.text = w, t
    return w, t
end

-- Game thread only.
local function showPanel(text)
    if text == panel.shown then return end
    if not text then
        if panel.widget and panel.widget:IsValid() then
            pcall(function() panel.widget:SetVisibility(COLLAPSED) end)
        end
        panel.shown = nil
        return
    end
    local w, t = panelWidget()
    if not w then return end
    local ok = pcall(function()
        t:SetText(FText(text))
        w:SetVisibility(VISIBLE_NO_HIT_TEST)
    end)
    if ok then panel.shown = text end
end

--------------------------------------------------------------------------------
-- The editor's state, from the DLL
--------------------------------------------------------------------------------

local function parseState(text)
    local s = {}
    for k, v in (text or ""):gmatch("([%w_]+)=([^\r\n]*)") do s[k] = v end
    return s
end

-- forge_palette.txt: one row per palette entry, in the DLL's order.
local function parsePalette(text)
    return Hud.parsePalette(text)
end

-- The selected row of `palette` (rows from parsePalette) for state `s`.
local function selectedRow(s, palette)  -- luacheck: ignore 431
    local i = tonumber(s.selected or "")
    return i and palette[i + 1] or nil
end

local function describe(s, keys, palette)  -- luacheck: ignore 431
    if s.forge ~= "1" or s.player == "-1" then return nil end
    local hint = {}
    local pad = s.input_mode == "gamepad"
    if pad then
        if s.editing ~= "1" then
            hint[1] = "[D-PAD ↑] Monitor   [D-PAD ↓] Tools"
        else
            local holding = s.held and s.held ~= "ffffffff"
            local aiming = s.cursor and s.cursor ~= "ffffffff"
            hint[1] = "[D-PAD ↑] Spartan"
            if holding or aiming then
                hint[2] = (s.pad_preset == "reach" and "[A]" or "[RT]") .. (holding and " Drop" or " Pick up")
                if s.rotating ~= "1" then hint[3] = "[Y] Delete" end
            end
        end
    elseif s.editing == "1" then
        for _, action in ipairs(ORDER) do
            if not action:find("^prev_") and not action:find("^next_") then
                hint[#hint + 1] = string.format("[%s] %s", keys[action], action == "toggle" and "Spartan" or LABELS[action])
            end
        end
        hint[#hint + 1] = string.format("[%s] %s", keys.create_menu, LABELS.create_menu)
        hint[#hint + 1] = string.format("[%s] %s", keys.menu, LABELS.menu)
    else
        hint[1] = string.format("[%s] %s", keys.toggle, LABELS.toggle)
        hint[2] = string.format("[%s] %s", keys.menu, LABELS.menu)
    end
    local lines = { "FORGE" .. (s.editing == "1" and " - MONITOR" or ""), table.concat(hint, "   ") }
    if s.editing == "1" then
        if s.held and s.held ~= "ffffffff" then
            lines[#lines + 1] = string.format("Holding: %s  (%s m)", Hud.prettyName(s.held_tag, s.held_path), s.distance or "?")
        elseif s.cursor and s.cursor ~= "ffffffff" then
            lines[#lines + 1] = "Aiming at: " .. Hud.prettyName(s.cursor_tag, s.cursor_path)
        else
            lines[#lines + 1] = "Aiming at: nothing"
        end
        if s.team then
            lines[#lines + 1] = string.format("Team %s  label %s  respawn %s s  spawn order %s",
                s.team, s.label ~= "" and s.label or "none", s.respawn or "?", s.order or "?")
        end
        if s.channel then lines[#lines + 1] = "Teleporter channel: " .. s.channel .. (pad and "" or "  [" .. keys.channel .. "] change") end
        local settings = Hud.editSettings(s, keys)
        if settings ~= "" then lines[#lines + 1] = settings end
        local physics = Hud.physicsName(s.physics)
        if physics then lines[#lines + 1] = "Physics: " .. physics .. (pad and "" or "  [" .. keys.physics .. "] change") end
        local row = selectedRow(s, palette)
        if row and not pad then
            lines[#lines + 1] = string.format("Palette: %s%s%s  [%s/%s] object  [%s/%s] category",
                Hud.paletteCategory(row) .. " · " .. Hud.paletteName(row), row.maximum > 0 and string.format(" %d/%d", row.placed, row.maximum) or "",
                row.placeable and "" or " (cannot place)", keys.prev_item, keys.next_item,
                keys.prev_category, keys.next_category)
        end
        local budget = tonumber(s.budget or "") or 0
        if budget > 0 then
            lines[#lines + 1] = string.format("Budget: $%s of $%d", s.spent or "0", budget)
        end
    end
    if s.last and s.last ~= "" then lines[#lines + 1] = s.last end
    return table.concat(lines, "\n")
end

--------------------------------------------------------------------------------
-- Start
--------------------------------------------------------------------------------

local keys = keyNames()
local bound = 0
for _, action in ipairs(ORDER) do
    if bind(action, keys[action]) then bound = bound + 1 end
end
for _, action in ipairs(UI_ORDER) do
    bind(action, keys[action])
end

-- The HUD (Scripts/hud.lua, WBP_MJOLNIRForge), with the text panel above as
-- its stand-in when the HUD's container is not installed.
Hud = dofile(MOD .. "Scripts\\hud.lua")
local function getPc()
    local ok, pc = pcall(function() return require("UEHelpers").GetPlayerController() end)
    return (ok and pc and pc:IsValid()) and pc or nil
end
local themeOk, ThemeMod = pcall(dofile, MOD .. "Scripts\\ui_theme.lua")
if themeOk and type(ThemeMod) == "table" then Theme = ThemeMod end
local uiAudio = Theme and Theme.createAudio and Theme.createAudio({ pc = getPc }) or nil
local pendingAudio = {}
-- Asset loads and HaloUISoundBase:Play belong on the game thread. Queue cues
-- and play them on the persistent gameThreadTick.
local deferredAudio = uiAudio and {
    play = function(cue)
        if cue and #pendingAudio < 8 then
            pendingAudio[#pendingAudio + 1] = cue
        end
    end,
} or nil
local menuOk, MenuMod = pcall(dofile, MOD .. "Scripts\\menu.lua")
if menuOk and type(MenuMod) == "table" and type(MenuMod.new) == "function" then
    Menu = MenuMod.new({ log = log, theme = Theme, audio = deferredAudio })
    if type(MenuMod.newTelemetry) == "function" then
        Telemetry = MenuMod.newTelemetry({ log = log, theme = Theme })
    end
end
local browserOk, BrowserMod = pcall(dofile, MOD .. "Scripts\\browser.lua")
if browserOk and type(BrowserMod) == "table" and type(BrowserMod.new) == "function" then
    Browser = BrowserMod.new({ log = log, theme = Theme, hud = Hud, audio = deferredAudio })
end
local shapesOk, ShapesMod = pcall(dofile, MOD .. "Scripts\\shapes.lua")
if shapesOk and type(ShapesMod) == "table" and type(ShapesMod.new) == "function" then
    Shapes = ShapesMod.new(nil, log)
end
local retainUIClass = dofile(MOD .. "Scripts\\class_lifetime.lua").new({ "WBP_MJOLNIRForge" }, log)
Hud.init({
    log = log,
    retainClass = retainUIClass,
    pc = getPc,
})

-- Reuse the level loader's data-only JSON parser; a missing/corrupt inventory
-- simply leaves ordinary tag-derived labels. Never execute catalog contents.
local jsonOk, Json = pcall(dofile, MOD .. "..\\MJOLNIRLevelLoader\\Scripts\\json.lua")
local Lights = dofile(MOD .. "Scripts\\lights.lua").new()
local surfaceData
if jsonOk and type(Json) == "table" and type(Json.decode) == "function" then
    local ok, value = pcall(Json.decode, readFile(MOD .. "Scripts\\material_profiles.json", 65536) or "")
    if ok then surfaceData = value end
end
local Materials = dofile(MOD .. "Scripts\\materials.lua").new(surfaceData)
local lastPackInventory = false
local function setPackInventory(inventory)
    Hud.setPackInventory(inventory)
    Lights:setInventory(inventory)
    Materials:setInventory(inventory)
end
local function refreshPackInventory()
    local raw = readFile(PACK_INVENTORY, 4 * 1024 * 1024 + 1)
    if raw == lastPackInventory then return end
    lastPackInventory = raw
    if not raw then setPackInventory(nil); return end
    if not jsonOk or type(Json) ~= "table" or type(Json.decode) ~= "function" or #raw > 4 * 1024 * 1024 then
        setPackInventory(nil)
        return
    end
    local ok, inventory = pcall(Json.decode, raw)
    setPackInventory(ok and inventory or nil)
    if not ok then log("Forge pack labels unavailable: invalid installed.json") end
end
refreshPackInventory()

-- The map's title, from MJOLNIRLevelLoader's running.txt ("CODE\tforge\tTitle").
local function mapTitle()
    local raw = readFile(MOD .. "..\\MJOLNIRLevelLoader\\running.txt")
    local code, title = (raw or ""):match("^([^\t]*)\t[^\t]*\t([^\r\n]*)")
    if not code then return "" end
    return string.upper(title ~= "" and title or code)
end

-- Game thread only.
local lastLayoutNotice, layoutWarning = nil, nil
local warningGeneration = 0
local lastDrawn = false
local lastTitle = ""
local lastBrowserShown = false
local wasActive = false
local function render(s, title, palette)  -- luacheck: ignore 431
    lastTitle = title or lastTitle
    local identity = s.layout_id or s.layout
    if identity ~= lastLayoutNotice then
        lastLayoutNotice = identity
        layoutWarning = Hud.layoutWarning(s.layout)
        warningGeneration = warningGeneration + 1
        if layoutWarning then
            local generation = warningGeneration
            log(layoutWarning:gsub("\n", "; "))
            -- The existing text panel also works outside Forge, where the
            -- Forge widget is hidden. Show each startup refusal once.
            ExecuteInGameThreadWithDelay(10000, function()
                if warningGeneration == generation then
                    layoutWarning = nil
                    showPanel(nil)
                end
            end)
        end
    end
    local browserShown = Browser and Browser:isOpen() or false
    local menuShown = Menu and Menu:isOpen() or false
    local overlayOpen = browserShown or menuShown
    lastBrowserShown = browserShown
    local drawn = Hud.render(s, keys, title, palette, selectedRow(s, palette), browserShown)
    lastDrawn = drawn
    showPanel(layoutWarning or (not drawn and not overlayOpen and describe(s, keys, palette) or nil))
    if Browser then pcall(Browser.sync, Browser, s, palette, keys) end
    if Menu then pcall(Menu.sync, Menu, s, latestLabels, palette, keys) end
    if Telemetry then pcall(Telemetry.sync, Telemetry, s, overlayOpen) end
    if Shapes then pcall(Shapes.sync, Shapes, s, not Menu or Menu:isShapePreviewEnabled()) end
end

local lastStatus = nil
local lastState = false
local paletteVersion = nil
local labelsVersion = nil
local lightTicks, lightsDue, lightError = 0, false, false
local materialError = false
local pendingRender, renderError = nil, false

local lastRenderKey = nil
local function renderStateKey(s)
    return table.concat({
        tostring(s.forge), tostring(s.player), tostring(s.editing), tostring(s.held),
        tostring(s.held_tag), tostring(s.cursor), tostring(s.cursor_tag), tostring(s.distance),
        tostring(s.team), tostring(s.label), tostring(s.respawn), tostring(s.order),
        tostring(s.channel), tostring(s.physics), tostring(s.selected), tostring(s.grid),
        tostring(s.rotation_snap), tostring(s.axes_mode), tostring(s.drop_fixed),
        tostring(s.budget), tostring(s.spent), tostring(s.last), tostring(s.layout_id), tostring(s.layout),
        tostring(s.palette_version), tostring(s.labels_version), tostring(s.input_mode), tostring(s.pad_preset), tostring(s.rotating),
    }, "|")
end

-- Retain one game-thread callback for the lifetime of the mod. Repeatedly
-- registering ExecuteInGameThread work from LoopAsync can invalidate a
-- UE4SS Lua registry ref and remove its shared engine-tick hook (also
-- reproduced by tools/remote/audio-probe.lua). A mailbox coalesces snapshots
-- while the game thread is busy; neither HUD updates nor lamp scans backlog.
local function gameThreadTick()
    local activeForge = latestState.forge == "1" and latestState.player ~= "-1"
    if Controls and wasActive ~= activeForge then Controls.feature("editing", activeForge) end
    wasActive = activeForge
    local suspended = activeForge and blocked()
    if native.poll_ui_events and activeForge then
        local okEv, evs = pcall(native.poll_ui_events)
        if not suspended and okEv and type(evs) == "table" and #evs > 0 then
            for i = 1, #evs do
                routeOverlayEvent(evs[i])
            end
        end
    end
    local nextRender = pendingRender
    pendingRender = nil
    if nextRender then
        menuDirty = false
        local started = os.clock()
        local ok, err = pcall(render, nextRender.state, nextRender.title, nextRender.palette)
        if not ok and not renderError then log("HUD: " .. tostring(err)) end
        renderError = not ok
        if not ok and not pendingRender then pendingRender = nextRender end
        reportWork("HUD", started)
    elseif menuDirty then
        menuDirty = false
        local browserShown = Browser and Browser:isOpen() or false
        local menuShown = Menu and Menu:isOpen() or false
        local overlayOpen = browserShown or menuShown
        if browserShown ~= lastBrowserShown then
            lastBrowserShown = browserShown
            pcall(Hud.render, latestState, keys, lastTitle, palette, selectedRow(latestState, palette), browserShown)
        end
        showPanel(layoutWarning or (not lastDrawn and not overlayOpen and describe(latestState, keys, palette) or nil))
        if Browser then pcall(Browser.sync, Browser, latestState, palette, keys) end
        if Menu then pcall(Menu.sync, Menu, latestState, latestLabels, palette, keys) end
        if Telemetry then pcall(Telemetry.sync, Telemetry, latestState, overlayOpen) end
        if Shapes then pcall(Shapes.sync, Shapes, latestState, not Menu or Menu:isShapePreviewEnabled()) end
    end
    local overlayActive = syncCapture(activeForge, suspended)
    if uiAudio and #pendingAudio > 0 then
        local cues = pendingAudio
        pendingAudio = {}
        for i = 1, #cues do
            pcall(uiAudio.play, cues[i])
        end
    end
    if lightsDue then
        lightsDue = false
        local started = os.clock()
        local ok, err = pcall(Lights.tick, Lights)
        if not ok and not lightError then log("pack lights: " .. tostring(err)) end
        lightError = not ok
        reportWork("pack lights", started)
        started = os.clock()
        ok, err = pcall(Materials.tick, Materials)
        if not ok and not materialError then log("pack surfaces: " .. tostring(err)) end
        materialError = not ok
        reportWork("pack surfaces", started)
    end
    local delay = overlayActive and OVERLAY_POLL_MS or (latestState.forge == "1" and POLL_MS or IDLE_POLL_MS)
    ExecuteInGameThreadWithDelay(delay, gameThreadTick)
end

ExecuteInGameThreadWithDelay(5000, function()
    if not loadNative() then return end
    pcall(native.open)
    if Controls then Controls.onPause(function(on)
        paused = on
        syncCapture()
    end) end
    ExecuteInGameThreadWithDelay(POLL_MS, gameThreadTick)
    LoopAsync(POLL_MS, function()
        local activeForge = latestState.forge == "1"
        if not activeForge and lastState ~= false then
            idleAsyncTicks = idleAsyncTicks + 1
            if idleAsyncTicks < 5 then
                return false
            end
            idleAsyncTicks = 0
        else
            idleAsyncTicks = 0
        end
        -- Lamp actors also exist in Slayer and after saved-layout startup;
        -- they do not depend on the Forge editor producing a new snapshot.
        lightTicks = lightTicks + 1
        local lightPeriod = activeForge and 5 or 10
        if lightTicks >= lightPeriod and not lightsDue then
            lightTicks, lightsDue = 0, true
            refreshPackInventory()
        end
        pcall(native.pump)
        local status = readFile(STATUS)
        if status and status ~= lastStatus then
            lastStatus = status
            log("native: " .. status)
        end
        -- The HUD changes only when the editor's state does. Publish data
        -- for the persistent game-thread callback, not a new Lua closure.
        local raw = readFile(STATE) or ""
        if raw ~= lastState then
            lastState = raw
            local s = parseState(raw)
            latestState = s
            local title = s.forge == "1" and mapTitle() or ""
            if s.palette_version and s.palette_version ~= paletteVersion then
                paletteVersion = s.palette_version
                refreshPackInventory()
                palette = parsePalette(readFile(PALETTE))
            end
            if s.labels_version and s.labels_version ~= labelsVersion then
                labelsVersion = s.labels_version
                if menuOk and MenuMod and MenuMod.parseLabels then
                    latestLabels = MenuMod.parseLabels(readFile(LABELS_FILE))
                end
            end
            local rk = renderStateKey(s)
            if rk ~= lastRenderKey or (s.forge == "1" and s.editing == "1") then
                lastRenderKey = rk
                pendingRender = { state = s, title = title, palette = palette }
            end
        end
        return false
    end)
end)

log(string.format("loaded, %d of %d keys bound (toggle %s); FORGE games are started from MULTIPLAYER",
    bound, #ORDER, keys.toggle))
