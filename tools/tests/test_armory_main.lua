-- mods/MJOLNIRArmory/Scripts/main.lua: when the screen opens and closes, and
-- that nothing keeps running or standing after it.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local MODS = "./mods/"
local PENDING = "MJOLNIRLobby\\native\\pending_look.txt"

local realOpen, realDofile, realRemove, realPrint, realTime, realClock =
    io.open, dofile, os.remove, print, os.time, os.clock
local priorLocale = rawget(_G, "MJOLNIRLocale")
local function restore()
    _G.MJOLNIRLocale = priorLocale
    io.open, os.remove, _G.print, os.time, os.clock, _G.dofile = realOpen, realRemove, realPrint, realTime, realClock, realDofile
end

local function make(options)
    options = options or {}
    local t = { log = {}, events = {}, pending = nil, now = 5000, clock = 0, view = nil, adopted = 0, released = 0, armed = 0 }
    local g = F.game()
    F.tables(g)
    t.g = g
    local stack = F.object("ContentStack", { WidgetList = {} })
    local layout = F.object("layout", { ContentStack = stack, IsInViewport = function() return true end })
    function stack.BP_AddWidget()
        if options.noPush then return nil end
        local w = F.object("Armory", { up = false })
        function w.IsActivated() return w.up end
        function w.DeactivateWidget()
            w.up = false
            for i, held in ipairs(stack.WidgetList) do if held == w then table.remove(stack.WidgetList, i) end end
        end
        stack.WidgetList[#stack.WidgetList + 1] = w
        t.widget, t.pushes = w, (t.pushes or 0) + 1
        return w
    end
    t.stack, t.layout = stack, layout
    local class = F.object("WBP_MJOLNIRArmory_C")
    if not options.noClass then g.assets["/Game/MJOLNIR/UI/WBP_MJOLNIRArmory.WBP_MJOLNIRArmory_C"] = class end
    -- What class_lifetime.lua keeps the class with.
    _G.EInternalObjectFlags, _G.EObjectFlags = { RootSet = 1 }, { RF_Transient = 1 }
    function g.engine.GetOuter() return F.object("Package /Engine/Transient") end
    _G.StaticConstructObject = function(cls)
        t.pinned = cls
        return F.object("pin", { IsA = function(_, c) return c == cls end, HasAnyInternalFlags = function() return true end })
    end
    t.hud = F.object("hud", { opacity = 1, IsInViewport = function() return true end })
    function t.hud.SetRenderOpacity(_, x) t.hud.opacity = x end
    local find = _G.FindAllOf
    _G.FindAllOf = function(name)
        if name == "WBP_MeteoriteUILayout_C" then t.walks = (t.walks or 0) + 1 return options.noLayout and {} or options.other and { options.other, layout } or { layout } end
        if name == "WBP_MJOLNIRKillFeed_C" then return { t.hud } end
        return find(name)
    end
    _G.ExecuteInGameThread = function(fn) g.after[#g.after + 1] = { ms = 0, fn = fn } end
    _G.RegisterHook = function(path, fn) t.hooks = (t.hooks or 0) + 1 t.hook, t.hookPath = fn, path end
    _G.RegisterConsoleCommandHandler = function(name, fn) eq(name, "mjolnir_armory") t.command = fn end

    local menu = { up = true, asked = false }
    function menu.register(id, label, section) t.label = label eq(id, "MJOLNIRArmory.open") eq(section, "menu") return true end
    function menu.visible() return menu.up end
    function menu.take() local a = menu.asked menu.asked = false return a end
    t.menu = menu
    local fake = {
        ["menu_api.lua"] = menu,
        ["games.lua"] = options.oldLobby and {} or { standalone = function() return { call = function() end } end },
        ["Controls.lua"] = { menu = function() return {} end, focusAnchor = function() end },
        ["PadKeyboard.lua"] = { new = function() return {} end },
        ["navigation.lua"] = { new = function(ui, pages, _, _, _, owner)
            ok(pages.armory) eq(owner, "armory")
            if options.oldLobby then return { event = function() error("older") end } end
            return { refresh = function() end, event = function(_, e) return e ~= "Blocked" end, escape = function() return false end,
                adopt = function(_, kind)
                    eq(kind, "armory")
                    ok(ui.polish and ui.polish.armBack, "navigation can arm the Back sound")
                    t.adopted = t.adopted + 1
                end,
                release = function() t.released = t.released + 1 end }
        end },
        ["ui_polish.lua"] = { new = function(d) return { adopt = function(w) d.navigate(w, "armory") end,
            onEvent = function(_, e) return e == "logo" end, armBack = function() t.armed = t.armed + 1 end } end },
        ["screen.lua"] = { new = function(d)
            ok(d.catalog and d.ownership and d.stage and d.hub and d.store)
            local v = { opened = {}, looks = {}, open = false }
            function v.open(w, key) if options.badOpen then error("bad") end v.up = true v.opened[#v.opened + 1] = key or false v.widget = w end
            function v.event(e) t.events[#t.events + 1] = e if e == "Boom" then error("boom") end end
            function v.close() t.closes = (t.closes or 0) + 1 v.up = false end
            function v.pause() t.pauses = (t.pauses or 0) + 1 end
            function v.resume() t.resumes = (t.resumes or 0) + 1 end
            function v.openLook(key) v.looks[#v.looks + 1] = key end
            function v.state() return v.up and "open" or "closed" end
            t.view = v
            return v
        end },
    }
    _G.dofile = function(path)
        path = path:gsub("\\", "/")
        local file = path:match("[^/]+$")
        if fake[file] then
            if options.noLobby and path:find("MJOLNIRLobby", 1, true) then error("no such file") end
            return fake[file]
        end
        return realDofile(path)
    end
    io.open = function(path, mode)
        if path:find(PENDING, 1, true) then
            t.reads = (t.reads or 0) + 1
            local text = t.pending
            return text and { read = function() return text end, close = function() end } or nil
        end
        if path:find("mjolnir-settings", 1, true) then
            return options.saved and { read = function() return options.saved end, close = function() end } or nil
        end
        return realOpen(path:gsub("\\", "/"), mode)
    end
    os.remove = function(path) if path:find(PENDING, 1, true) then t.pending = nil end return true end
    _G.print = function(s) t.log[#t.log + 1] = s end
    os.time = function() return t.now end
    os.clock = function() return t.clock end
    local loadlib = package.loadlib
    package.loadlib = function(_, name)
        if not options.saved then return nil end
        return function(...)
            if name == "mjolnir_helmet_set" then t.sent = { ... } end
            if name == "mjolnir_paint_set" and (...) then t.painted = { ... } end
            return true, "ok"
        end
    end
    if options.before then options.before(t, g) end
    realDofile(MODS .. "MJOLNIRArmory/Scripts/main.lua")
    package.loadlib = loadlib

    --- Let `ms` pass, running what falls due in order.
    function t.pass(ms)
        local till = (t.ms or 0) + ms
        while true do
            local at, pick
            for i, d in ipairs(g.after) do
                d.at = d.at or (t.ms or 0) + d.ms
                if d.at <= till and (not at or d.at < at) then at, pick = d.at, i end
            end
            if not pick then break end
            local d = table.remove(g.after, pick)
            t.ms = d.at
            t.now, t.clock = 5000 + t.ms // 1000, t.ms / 1000
            d.fn()
        end
        t.ms = till
        t.now, t.clock = 5000 + till // 1000, till / 1000
    end
    function t.send(event, from) t.hook(F.ref(from or t.widget), F.ref(F.name(event))) t.pass(1) end
    function t.said(text) return table.concat(t.log):find(text, 1, true) ~= nil end
    t.pass(5100)
    return t
end

-- The helmet of an earlier session is worn again, also by a player who is in
-- a match before the game knows what they own.
do
    local A, P = F.ARMOR .. ".", "Blam.CustomizationPackage."
    local h = make({
        saved = '{"schema_version":1,"looks":[],"mix":{"set":"' .. A .. 'Mkiv_001","helmet":"' .. A .. 'Ship_003"}}',
        before = function(at, game) at.menu.up = false game.wear(A .. "Mkiv_001") end,
    })
    eq(h.sent, nil, "not owned yet")
    h.g.owned[P .. "Mkiv"] = true
    h.g.owned[P .. "Ship3"] = true
    h.pass(8000) ok(h.sent, "sent during a match")
    h.sent = nil h.pass(20000) eq(h.sent, nil, "once")
    -- A reward still waited for (here the DLL is an older one) keeps no owned
    -- helmet back, and a player who signs in after minutes has theirs too.
    local late = make({
        saved = '{"schema_version":1,"looks":[],"lent":{"Blam.Customization.AssaultRifle":{"skin":"Blam.Customization.AssaultRifle.Twenty_001"}},'
            .. '"mix":{"set":"' .. A .. 'Mkiv_001","helmet":"' .. A .. 'Ship_003"}}',
        before = function(at, game) at.menu.up = false game.wear(A .. "Mkiv_001") end,
    })
    late.pass(200000) eq(late.sent, nil)
    late.g.owned[P .. "Mkiv"], late.g.owned[P .. "Ship3"] = true, true
    late.pass(65000) ok(late.sent, "sent, minutes later")
    -- A color alone is waited for as long.
    local dyed = make({
        saved = '{"schema_version":1,"looks":[],"paint":{"set":"' .. A .. 'MKV_Black_001","color":"#ff0000"}}',
        before = function(at, game) at.menu.up = false game.wear(A .. "MKV_Black_001") end,
    })
    dyed.pass(200000) eq(dyed.painted, nil, "that set is not theirs yet")
    dyed.g.owned[P .. "Black"] = true dyed.pass(65000) ok(dyed.painted, "colored, minutes later")
    dyed.painted = nil dyed.pass(130000) eq(dyed.painted, nil, "once")
end

-- Locale detection belongs on the game thread, each time the player
-- opens the screen. Its menu registration remains compatible with older lobbies.
do
    local language = "es-MX"
    local session = make({ before = function(_, game)
        game.objects["/Script/Engine.Default__KismetInternationalizationLibrary"] =
            F.object("Internationalization", { GetCurrentLanguage = function() return language end })
    end })
    eq(session.label, "ARMORY")
    session.menu.asked = true
    session.pass(200)
    local locale = _G.MJOLNIRLocale
    eq(locale.language, "es-419")
    local pages = dofile(F.SCRIPTS .. "pages.lua")
    local changes = 0
    pages.armory.hintsChanged = function() changes = changes + 1 end
    eq(pages.armory.hints(false)[1][2], "SELECCIONAR")
    pages.armory.hints(false)
    eq(changes, 1, "one layout per distinct set of controls")
    eq(pages.armory.hints(true)[3][2], "PESTAÑA")
    eq(pages.confirm.hints(true)[2][2], "CANCELAR")
    eq(changes, 3, "controller and modal each need new labels")
    session.command("", { "close" })
    session.pass(1)
    language = "en"
    session.command("", { "open" })
    session.pass(1)
    eq(locale.language, "en")
    eq(pages.armory.hints(false)[1][2], "SELECT")
    eq(changes, 4, "reload labels after a language change")
    restore()
end

-- The panel's row opens it; the event hook is made once.
local t = make()
eq(t.label, "ARMORY") eq(t.view, nil, "nothing is built before it is opened") eq(t.walks, nil, "no walk of the objects while idle")
t.menu.asked = true t.pass(200)
eq(t.hud.opacity, 0, "the match HUD does not cover it")
ok(t.pinned) eq(t.pushes, 1) eq(t.view.opened[1], false) eq(t.adopted, 1) eq(t.hookPath, "/Game/MJOLNIR/UI/WBP_MJOLNIRArmory.WBP_MJOLNIRArmory_C:MJ_Event")
t.widget.up = true t.pass(300)
t.send("TabHub") eq(t.events[1], "TabHub") t.send("logo") t.send("Blocked") eq(#t.events, 1) t.send("Cell1", F.object("another")) eq(#t.events, 1)
t.send("Boom") ok(t.said("boom")) eq(t.view.up, true, "an error leaves the screen up")
t.menu.asked = true t.pass(200) eq(t.pushes, 1, "one screen")
local walks = t.walks t.pass(5000) eq(t.walks, walks, "no walk while open")
-- Covered by the game's own page, then on top again.
t.widget.up = false t.pass(600) eq(t.pauses, 1) t.pass(3000) eq(t.pauses, 1) eq(t.closes, nil)
t.widget.up = true t.pass(600) eq(t.resumes, 1)
-- Back: the game takes it off its stack.
t.widget:DeactivateWidget() t.pass(600) eq(t.closes, 1) eq(t.hud.opacity, 1) eq(t.released, 1) ok(t.armed >= 1)
t.send("Equip") eq(#t.events, 2, "a late click does nothing")
t.pass(10000) eq(t.closes, 1) eq(#t.g.after, 1, "only the slow poll is left")
t.menu.asked = true t.pass(200) eq(t.pushes, 2) eq(t.hooks, 1) eq(t.adopted, 2)
-- The world goes.
t.widget.up = true t.pass(300) t.g.world = F.object("World two") t.pass(300) eq(t.closes, 2)
eq(#t.g.after, 1) restore()

-- The command.
t = make()
local function command(...) t.command("mjolnir_armory", { ... }) t.pass(1) end
command("state") ok(t.said("closed")) command() eq(t.pushes, 1) t.widget.up = true t.pass(300) command("state") ok(t.said("] open"))
command("close") eq(t.closes, 1) eq(#t.stack.WidgetList, 0) command("close") eq(t.closes, 1) command("what") ok(t.said("[open|close|state]"))
-- A push that never comes up does not wait for ever.
command("open") t.stack.WidgetList = {} t.pass(5000) eq(t.closes, 2) restore()

-- A look from the launcher, once, and only a fresh and well-formed one.
t = make()
local function link(text) t.pending = text t.pass(3000) end
link("look=ABCD-EFGH\nat=" .. t.now .. "\n") eq(t.pending, nil) eq(t.pushes, 1) eq(t.view.opened[1], "ABCD-EFGH")
t.widget.up = true t.pass(600) link("look=JKMN2345\nat=" .. t.now) eq(t.pushes, 1) eq(t.view.looks[1], "JKMN2345", "shown on the open screen")
t.widget:DeactivateWidget() t.pass(600)
link("look=ABCDEFGH\nat=" .. t.now - 700) eq(t.pushes, 1) ok(t.said("old look link")) eq(t.pending, nil)
link("look=../x\nat=" .. t.now) link("garbage") eq(t.pushes, 1) ok(t.said("malformed"))
t.menu.up = false local reads = t.reads link("look=ABCDEFGH\nat=" .. t.now) ok(t.pending, "waits for the main menu") eq(t.reads, reads) restore()

-- What can be missing.
t = make({ noClass = true }) t.menu.asked = true t.pass(200) eq(t.label, "UPDATE CE RUNTIME PACK") ok(t.said("Update the CE runtime pack")) eq(t.pushes, nil) restore()
t = make({ noLobby = true }) t.command("", {}) t.pass(1) eq(t.pushes, 1, "a mouse still works") eq(t.adopted, 0)
t.widget.up = true t.send("Cell1") eq(t.events[1], "Cell1") restore()
t = make({ oldLobby = true }) t.command("", {}) t.pass(1) eq(t.pushes, 1) ok(t.said("update MJOLNIR Lobby")) t.send("Cell1") eq(t.events[1], "Cell1") restore()
for _, o in ipairs({ "noPush", "noLayout", "badOpen" }) do
    t = make({ [o] = true }) t.command("", {}) t.pass(3000) ok(t.said("not opened"), o) eq(#t.g.after, 1, o) eq(#t.stack.WidgetList, 0)
    restore()
end

-- A match runs two UI layouts: it opens on the one with a menu up.
do
    local empty = F.object("other layout", { IsInViewport = function() return true end,
        ContentStack = F.object("empty", { WidgetList = {}, GetActiveWidget = function() end }) })
    t = make({ other = empty })
    local tools = F.object("tools list")
    t.stack.GetActiveWidget = function() return tools end
    t.command("", {}) t.pass(1) eq(t.pushes, 1, "over the pause menu's list") restore()
end

-- The rules of the house, over the source: no per-frame hook or loop, no
-- pack or map named as a condition, and room under Lua's 200 locals.
for _, name in ipairs({ "main", "engine", "catalog", "ownership", "looks", "stage", "wardrobe", "screen", "text_fit", "pages", "hub", "armory_api" }) do
    local f = assert(io.open(F.SCRIPTS .. name .. ".lua", "rb"))
    local source = f:read("*a") f:close()
    eq(source:find("LoopAsync", 1, true), nil, name) eq(source:gsub("SetTickableWhenPaused", ""):gsub("SetComponentTickInterval", ""):find("Tick", 1, true), nil, name)
    local locals = 0
    for line in ("\n" .. source):gmatch("\nlocal ([^\n=]+)") do for _ in line:gmatch("[%w_]+") do locals = locals + 1 end end
    ok(locals < 100, name .. " has " .. locals .. " locals at the top")
end
F.done("armory main")
