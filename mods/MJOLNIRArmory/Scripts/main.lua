-- MJOLNIR Armory (docs/armory.md)
--
-- Armor, helmets and weapon skins on a live preview, looks saved on this PC,
-- and looks shared on the Hub. This file opens and closes the screen and
-- passes its events on; screen.lua is what it does.
--
-- Commands:
--   mjolnir_armory [open|close|state]
--
-- Lua runs here on events, and in three slow polls that nothing in the engine
-- or the simulation can replace: the panel's request arrives through a UE4SS
-- shared variable, which raises no event; the launcher's look arrives as a
-- file; and a screen popped by the game's own Back, or lost with its world,
-- tells Lua nothing. They run at 0.12 to 2 s and allocate nothing.

pcall(collectgarbage, "generational")

local CLASS = "/Game/MJOLNIR/UI/WBP_MJOLNIRArmory.WBP_MJOLNIRArmory_C"
local ACTION = "MJOLNIRArmory.open"
local WATCH_MS = 250            -- while the screen is open
local PENDING_TTL = 600         -- seconds a look from the launcher waits

local function log(text) print("[MJOLNIR Armory] " .. tostring(text) .. "\n") end

local folder = debug.getinfo(1, "S").source:gsub("^@", ""):match("^(.*[\\/])") or ""
local L = dofile(folder .. "Locale.lua").install(folder:gsub("[\\/][Ss]cripts[\\/]$", ""))
local parts = dofile(folder .. "armory_api.lua").parts(log)
local engine, paths = parts.engine, parts.paths
local valid = engine.valid
assert(paths, "MJOLNIRArmory must run from a Mods folder")

local lobby = paths.mods .. "\\MJOLNIRLobby\\"
local core = paths.mods .. "\\MJOLNIRCore\\Scripts\\"
local retain = dofile(folder .. "class_lifetime.lua").new({ "WBP_MJOLNIRArmory" }, log)

local screen, screenId, worldId, active      -- the pushed widget
local stack, openedAt                        -- the menu stack that holds it, since when
local view, polish, navigation               -- made on the first opening
local menu, hooked

local function try(name, fn, ...)
    local ok, a, b = pcall(fn, ...)
    if ok then return a, b end
    log(name .. ": " .. tostring(a))
end

-------------------------------------------------------------------------------
-- What the first opening makes
-------------------------------------------------------------------------------

local function makeView()
    local stage = parts.Stage.new({ engine = engine, catalog = parts.catalog, log = log, paint = parts.paint })
    local calls = try("hub", function()
        local standalone = dofile(lobby .. "Scripts\\games.lua").standalone
        return standalone and standalone("a", dofile(lobby .. "Scripts\\json.lua"))
    end) or {}
    local version = try("version", function()
        local f = assert(io.open(paths.mod .. "\\mod.json", "rb"))
        local text = f:read("*a")
        f:close()
        return parts.json.decode(text).version
    end)
    local hub = dofile(folder .. "hub.lua").new({
        looks = parts.Looks, call = calls.call, upload = calls.upload, render = calls.render,
        looksDir = calls.looksDir, coversDir = paths.root .. "\\MJOLNIRMaps\\_covers\\", modVersion = version,
    })
    view = dofile(folder .. "screen.lua").new({ engine = engine, catalog = parts.catalog, ownership = parts.ownership,
        stage = stage, hub = hub, looks = parts.Looks, store = parts.store, log = log, paint = parts.paint,
        hasHints = navigation ~= nil and polish ~= nil,
        changed = function() if navigation then navigation.refresh() end end })
end

-- Focus, controller and key hints, and the menus' fonts and sounds, are the
-- Lobby's. Without them the screen still works with a mouse.
local function makeControls()
    local ui = { valid = valid, addressOf = engine.addressOf, playerController = engine.playerController,
        layout = engine.layout, log = log, split = { managed = function() return false end, options = {} } }
    navigation = try("controls", function()
        local controls = dofile(core .. "Controls.lua")
        local input = assert(controls.menu(paths.mods), "no menu input")
        ui.readPress = package.loadlib(lobby .. "native\\mjolnir_lobby.dll", "mjolnir_menu_press")
        local pages = dofile(folder .. "pages.lua")
        pages.armory.hintsChanged = function() if view then view.hintsChanged() end end
        local made = dofile(lobby .. "Scripts\\navigation.lua").new(ui, pages, input,
            dofile(core .. "PadKeyboard.lua").new(controls.focusAnchor), controls, "armory")
        assert(made.refresh and made.release, "update MJOLNIR Lobby")
        return made
    end)
    polish = try("fonts and sounds", function()
        return dofile(lobby .. "Scripts\\ui_polish.lua").new({
            valid = valid, playerController = engine.playerController, log = log,
            navigate = function(widget, kind)
                if navigation and kind then navigation.adopt(widget, kind) end
            end,
            -- Older Lobby versions still ask whether an inline panel owns Back.
            escape = function() return navigation and navigation.escape and navigation.escape() end,
        })
    end)
    ui.polish = polish
end

local function onEvent(source, event)
    if not (screen and engine.addressOf(source) == screenId) then return end
    if navigation and not navigation.event(source, event) then return end
    -- Off the click: changing screens inside a button's handler is not safe.
    ExecuteInGameThread(function()
        if not (screen and engine.addressOf(source) == screenId) then return end
        if polish and try("polish", polish.onEvent, screen, event, "armory") then return end
        try("event " .. event, view.event, event)
    end)
end

-------------------------------------------------------------------------------
-- Opening and closing
-------------------------------------------------------------------------------

-- The match HUD is drawn above every screen: its score bar would cover this
-- one's key hints. Opacity, because the HUD's own code sets the visibility.
local faded = {}
local function fadeHud()
    for _, w in ipairs(FindAllOf("WBP_MJOLNIRKillFeed_C") or {}) do
        pcall(function()
            if w:IsValid() and w:IsInViewport() == true then
                w:SetRenderOpacity(0)
                faded[#faded + 1] = w
            end
        end)
    end
end

local function showHud()
    for i = #faded, 1, -1 do
        local w = faded[i]
        faded[i] = nil
        pcall(function() if w:IsValid() then w:SetRenderOpacity(1) end end)
    end
end

local function closed()
    showHud()
    screen, screenId, worldId, active, stack = nil, nil, nil, nil, nil
    if polish then try("polish", polish.armBack, nil) end
    if navigation then navigation.release() end
    try("close", view.close)
end

--- Whether the game's stack still holds the screen: under another one, it
--- does; after Back, it does not.
local function stacked()
    local ok, held = pcall(function()
        local list = stack.WidgetList
        for i = 1, #list do
            if list[i]:GetAddress() == screenId then return true end
        end
        return false
    end)
    return ok and held
end

local readPending

local function watch()
    if not screen then return end
    local ok, up = pcall(function() return screen:IsValid() and screen:IsActivated() end)
    if not ok or engine.addressOf(engine.world()) ~= worldId then return closed() end
    if up and not active then
        if active == false then try("resume", view.resume) end
        active = true
    elseif not up and (active ~= nil or os.clock() - openedAt > 2) then
        -- A push takes a moment to activate; after that, not active is
        -- either covered or gone.
        if not valid(screen) or not stacked() then return closed() end
        if active then try("pause", view.pause) end
        active = false
    end
    readPending()
    engine.after(WATCH_MS, watch)
end

--- Open the screen, on a look when `key` (a share code) names one.
local function open(key)
    if screen then
        if key then try("look", view.openLook, key) end
        return true
    end
    -- Look up the game language on the game thread, including a
    -- subsequent opening after changing it in the game's own settings.
    L.refresh()
    local layout, class = engine.layout(), engine.loadClass(CLASS)
    if not layout then return false, "no menu to open it on" end
    class = class and retain(CLASS, class)
    if not class then
        if menu then menu.register(ACTION, "UPDATE CE RUNTIME PACK", "menu") end
        return false, "the Armory screen is not installed. Update the CE runtime pack"
    end
    if not view then
        makeControls()
        makeView()
    end
    if not hooked then
        hooked = pcall(RegisterHook, CLASS .. ":MJ_Event", function(self, name)
            local ok, event = pcall(function() return name:get():ToString() end)
            if ok then try("event", onEvent, self:get(), event) end
        end)
        if not hooked then return false, "its buttons could not be connected" end
    end
    local ok, pushed = pcall(function() return layout.ContentStack:BP_AddWidget(class) end)
    if not (ok and valid(pushed)) then return false, "the game did not open it" end
    screen, screenId, worldId, active = pushed, engine.addressOf(pushed), engine.addressOf(engine.world()), nil
    stack, openedAt = layout.ContentStack, os.clock()
    if polish then try("polish", polish.adopt, screen, CLASS) end
    if not try("open", function() view.open(screen, key) return true end) then
        pcall(function() pushed:DeactivateWidget() end)
        closed()
        return false, "it could not start"
    end
    try("hud", fadeHud)
    engine.after(WATCH_MS, watch)
    return true
end

-- An error here must not end the poll that called.
local function openAndSay(key)
    local ok, opened, why = pcall(open, key)
    if not (ok and opened) then log("not opened: " .. tostring(ok and why or opened)) end
end

local function close()
    if not screen then return end
    local widget = screen
    closed()
    pcall(function() widget:DeactivateWidget() end)
end

-------------------------------------------------------------------------------
-- A look from the launcher: a mjolnir://look/<code> link leaves
-- MJOLNIRLobby\native\pending_look.txt, key=value lines `look` and `at`
-- (unix seconds). Read once and deleted. The look is shown, not equipped.
-------------------------------------------------------------------------------

local PENDING = lobby .. "native\\pending_look.txt"
local nextRead = 0
function readPending()
    local now = os.time()
    if now < nextRead then return end
    nextRead = now + 2
    local f = io.open(PENDING, "rb")
    if not f then return end
    local text = f:read(512) or ""
    f:close()
    os.remove(PENDING)
    local code, at = text:match("look=([%w%-]+)"), tonumber(text:match("at=(%d+)"))
    if not (code and #code <= 40 and at) then return log("ignored a malformed look link") end
    if math.abs(now - at) > PENDING_TTL then return log("dropped an old look link") end
    log("showing the look a link named")
    openAndSay(code)
end

-- The game saves the set but knows no helmet apart from it: a mixed one is
-- sent again once a session, if the set it was worn with still is. The game
-- hears late what the player has earned, so a no is asked again: often at
-- first, then once a minute, for a player who signs in late.
local resumes, resumeAt = 24, 0
local function resumeHelmet()
    if not resumes or os.time() < resumeAt then return end
    resumes, resumeAt = math.max(resumes - 1, 0), os.time() + (resumes > 0 and 5 or 60)
    -- Once: a reload gives the looks new ids, which an open screen holds.
    if not parts.store.loaded then parts.store.load() end
    local mix = parts.ownership.helmetsReady() and parts.store.mix
    local paint = parts.store.paint
    if not mix and not paint and not next(parts.store.lent) then
        resumes = nil
        parts.ownership.wearLent(nil)
        parts.ownership.wearColor(nil)
        return parts.ownership.wearSaved(nil)
    end
    local function read()
        if not parts.catalog.step() then return engine.after(16, read) end
        -- Lent armor first: a helmet goes with the body that is worn.
        local all, armorWaits = false, true
        try("rewards", function() all, armorWaits = parts.ownership.wearLent(parts.store.lent) end)
        local head = not mix or parts.ownership.mixedHelmet() ~= nil
        if not mix then try("helmet", parts.ownership.wearSaved, nil)
        elseif not head and not armorWaits then head = try("helmet", parts.ownership.wearSaved, mix) end
        local tint = not paint
        if not armorWaits then tint = try("color", parts.ownership.wearColor, paint) or tint end
        if not (all and head and tint) then return end
        resumes = nil
        if screen and active then try("resume", view.resume) end
    end
    read()
end

local function poll()
    -- In a match too: a player who joins one at once has it from the next spawn.
    try("helmet", resumeHelmet)
    if menu and menu.visible() then
        if menu.take(ACTION) then
            openAndSay()
        elseif not screen then
            readPending()
        end
        return engine.after(120, poll)
    end
    try("helmet", parts.ownership.retry)
    engine.after(1000, poll)
end

local function initialize()
    menu = try("menu", dofile, lobby .. "Scripts\\menu_api.lua")
    if menu then menu.register(ACTION, "ARMORY", "menu") end
    RegisterConsoleCommandHandler("mjolnir_armory", function(_, args)
        local what = args and args[1] and args[1]:lower() or "open"
        ExecuteInGameThread(function()
            if what == "close" then close()
            elseif what == "state" then log(view and view.state() or "closed")
            elseif what == "open" then
                openAndSay()
            else log("mjolnir_armory [open|close|state]") end
        end)
        return true
    end)
    poll()
    log("ready. ARMORY in the MJOLNIR panel, or mjolnir_armory")
end

ExecuteInGameThreadWithDelay(5000, initialize)
