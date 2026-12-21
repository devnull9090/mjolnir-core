-- Lua 5.4. Exercise the corner's state, focus and cross-mod contract without UE4SS.
local dir = "mods/MJOLNIRLobby/Scripts/"
local Corner = dofile(dir .. "corner_menu.lua")
local View = dofile(dir .. "corner_view.lua")
local panel = dofile(dir .. "menu_api.lua")
local provider = dofile(dir .. "menu_api.lua")
local checks = 0
local function eq(actual, expected, context)
    checks = checks + 1
    assert(actual == expected, (context or "unexpected value") .. ": wanted "
        .. tostring(expected) .. ", got " .. tostring(actual))
end

-- Two copies of the API. No hooks or tables should have to cross Lua states.
eq(provider.register("Maps.open", "MAP SELECT"), false)
eq(#panel.list(), 0)
local shared = {}
ModRef = {
    GetSharedVariable = function(_, key) return shared[key] end,
    SetSharedVariable = function(_, key, value) assert(type(value) == "string") shared[key] = value end,
}
for _, bad in ipairs({
    { "open", "OPEN" }, { "A.\tcommand", "TAB" }, { "A.b", " " },
    { "A.b", "bad\nrow" }, { "A.b", "\255" }, { "A.b", "settings", "any" },
    { "A.b", string.rep("a", 25) }, { string.rep("a", 63) .. ".b", "A" },
}) do
    eq(provider.register(table.unpack(bad)), false)
end
eq(provider.register("Maps.open", string.rep("é", 24)), true)
eq(provider.register("Maps.open", "MAP SELECT", "solo"), true)
eq(#panel.list(), 1)
eq(panel.available(), false)
eq(panel.request("Maps.open"), false, "inactive")
panel.host(true)
eq(provider.available(), true)
eq(panel.request("Maps.open", true), false, "solo only")
eq(panel.request("Maps.open", false), true)
eq(panel.request("Maps.open", false), true)
eq(provider.take("Other.action"), false)
eq(provider.take("Maps.open"), true)
eq(provider.take("Maps.open"), false, "consume only once")
shared["MJOLNIR.menu.v1.Maps.open"] = tostring(os.time() - 3)
eq(provider.take("Maps.open"), false, "expired")
panel.request("Maps.open", false)
panel.host(false)
eq(provider.available(), true, "host still installed")
eq(provider.take("Maps.open"), false, "screen changed")
panel.host(true)
eq(provider.take("Maps.open"), false, "no replay on return")
panel.request("Maps.open")
provider.unregister("Maps.open")
eq(provider.take("Maps.open"), false)
eq(panel.request("Maps.open"), false)
for i = 1, 32 do eq(provider.register("Example." .. i, "ACTION"), true) end
eq(provider.register("Example.extra", "EXTRA"), false)
eq(provider.register("Example.32", "REPLACED"), true)
eq(#panel.list(), 32)
shared["MJOLNIR.menu.v1"] = "bad line\nA.b\tmenu\tGOOD\nA.b\tmenu\tDUPLICATE\nBAD\tmenu\tbad"
eq(#panel.list(), 1)
eq(panel.list()[1].label, "GOOD")
shared = {}
provider.register("Maps.open", "MAP SELECT", "solo")
provider.register("Example.configure", "COLOURS", "settings")

local hotkey, busy, pad, paired, stock, down, blocked, theater = nil, false, false, false, false, false, false, true
local opened, conflicts, requests = 0, 0, 0
local ticks, logs, effects = {}, {}, { sounds = true, motion = true }
Key, ModifierKey = { M = "M" }, { CONTROL = "CTRL" }
function IsKeyBindRegistered() return busy end
function RegisterKeyBind(key, mods, fn)
    eq(key, "M")
    eq(mods[1], "CTRL")
    hotkey = fn
end
function ExecuteInGameThread(fn) fn() end
function ExecuteInGameThreadWithDelay(_, fn) ticks[#ticks + 1] = fn end
local function step()
    local jobs = ticks
    ticks = {}
    for _, fn in ipairs(jobs) do fn() end
end
local menu, view, built = {}, nil, 0
local options = { enabled = true, keyboard = false, vertical = false }
local ui = {
    valid = function(obj) return obj ~= nil and not obj.invalid end,
    addressOf = function(obj) return obj end,
    shadersCompiling = function() return blocked end,
    log = function(s) logs[#logs + 1] = s end,
    split = {
        options = options,
        active = function() return paired end,
        managed = function() return paired and not stock end,
        toggle = function(key) options[key] = not options[key] return true end,
    },
    splitMenu = {
        shortcut = function(add) return add and "CTRL+Y" or "CTRL+U" end,
        change = function(add)
            requests = requests + 1
            if stock then return false, "Wait for the host." end
            paired = add
            return true
        end,
        open = function(fromLobby) eq(fromLobby, false) conflicts = conflicts + 1 end,
    },
    polish = {
        sound = function(cue) eq(cue, "Back") end,
        effect = function(key, set)
            if set ~= nil then effects[key] = set end
            return effects[key]
        end,
    },
}
local env = {
    ready = function(m) return m == menu and not m.popup end,
    back = function(keyboard) eq(keyboard, paired and not stock and options.keyboard) return down end,
    theaterAvailable = function() return theater end,
    theater = function() opened = opened + 1 return true end,
    multiplayer = function(m) return m.mp end,
}
local fake = {}
function fake.new(_, m, activate)
    built = built + 1
    if m.unsupported then error("no overlay") end
    local v = { menu = m, visible = true, activate = activate }
    function v:show(show) self.visible = show end
    function v:valid() return not self.released end
    function v:release() self.released = true end
    function v:gamepad() return pad end
    function v:hasFocus() return self.selected ~= nil end
    function v:remember() self.previous = m.mode end
    function v:restore() self.selected, m.mode = nil, self.previous end
    function v:focus(index) self.selected = assert(self.rows[index]).id end
    function v:draw(rows, note, first)
        assert(#rows <= 6 and rows[first])
        self.rows, self.note, self.first = rows, note, first
    end
    view = v
    return v
end
local function entry(id)
    for index, row in ipairs(view.rows) do if row.id == id then return row, index end end
end
local function press(id)
    local _, index = entry(id)
    assert(index, "missing " .. id)
    view:focus(index)
    view:activate(index)
end
local c = Corner.new(ui, fake, panel, env)
menu.mode = "Firefight"
c.sync(menu, true)
eq(built, 0, "leave shader progress unobstructed")
eq(panel.visible(), false)
hotkey()
eq(built, 0, "locked")
c.sync(menu, false)
eq(view.visible, true)
c.sync(menu, true)
eq(view.visible, false, "busy again")
press("split")
eq(entry("add"), nil)
view.selected = nil
c.sync(menu, false)
step()
eq(built, 1)
eq(view.visible, true)
eq(#ticks, 1, "one focus watcher")
eq(entry("split").value, "1 / 2")
eq(entry("fold").value, "CTRL+M   -")
eq(entry("mod:Maps.open").label, "MAP SELECT")
eq(entry("mod:Example.configure"), nil)
press("theater")
eq(opened, 1)
press("split")
eq(view.selected, "add")
eq(entry("add").value, "CTRL+Y")
pad = true
step()
eq(entry("back").value, "[B] BACK")
eq(entry("add").value, "[A]")
press("keyboard")
press("vertical")
eq(options.keyboard and options.vertical, true)
stock = true
press("add")
eq(view.note, "Wait for the host.")
eq(view.selected, "add")
stock = false
press("add")
eq(menu.mode, "Firefight")
eq(view.selected, nil)
eq(entry("split").value, "2 / 2")
eq(entry("theater"), nil)
eq(entry("mod:Maps.open"), nil)
press("fold")
eq(#view.rows, 1)
eq(entry("fold").value, "2 / 2   +")
press("fold")
press("split")
eq(view.selected, "keyboard", "avoid accidental removal")
step()
down = true
step()
eq(view.selected, "split")
step()
eq(view.selected, "split", "held Back")
down = false
step()
down = true
step()
eq(view.selected, nil, "restore mode")
down = false
step()
menu.mode = "Multiplayer"
hotkey()
press("split")
press("remove")
eq(menu.mode, "Multiplayer")
eq(entry("split").value, "1 / 2")
eq(requests, 3)
press("settings")
press("sounds")
press("motion")
eq(effects.sounds or effects.motion, false)
eq(entry("motion").value, "OFF")
press("mod:Example.configure")
eq(provider.take("Example.configure"), true)
eq(view.selected, nil)
press("mod:Maps.open")
eq(provider.take("Maps.open"), true)
provider.unregister("Maps.open")
press("mod:Maps.open")
eq(view.note, "This mod action is no longer available.")
options.stock = true
press("split")
options.stock = false
paired, stock = true, true
press("split")
eq(conflicts, 2, "show external guest help")
paired, stock = false, false
for i = 1, 6 do provider.register("Test." .. i, "MOD " .. i) end
c.sync(menu, false)
eq(#view.rows, 6)
eq(entry("more").value, "1 / 3")
press("more")
eq(entry("more").value, "2 / 3")
press("more")
eq(entry("mod:Test.6").label, "MOD 6")
for i = 1, 6 do provider.unregister("Test." .. i) end
c.sync(menu, false)
eq(entry("more"), nil)
theater, options.enabled = false, false
c.sync(menu, false)
eq(#view.rows, 2)
eq(entry("theater"), nil)
eq(entry("split"), nil)
menu.popup = true
press("settings")
eq(entry("sounds"), nil)
step()
eq(#ticks, 0)
eq(panel.visible(), false)
menu.popup = false
c.sync(menu, false)
eq(panel.visible(), true)
local old = view
menu = {}
c.sync(menu, false)
old:activate(2)
eq(entry("sounds"), nil)
eq(old.released, true)
step()
eq(#ticks, 1, "previous main menu stopped")
eq(#logs, 2, "only successful attach messages")
menu = { unsupported = true }
c.sync(menu, false)
c.sync(menu, false)
eq(built, 3, "no repeated construction on unsupported menu")
eq(panel.visible(), false)
busy, hotkey, pad = true, nil, false
menu = {}
c = Corner.new(ui, fake, panel, env)
c.sync(menu, false)
eq(hotkey, nil)
eq(entry("fold").value, "-", "no unbound shortcut advertised")

-- The fallback Multiplayer isn't always represented in the game's button group.
local target, restored
local mp = {
    HasAnyUserFocus = function() return true end,
    IsVisible = function() return true end,
    GetIsEnabled = function() return true end,
    SetFocus = function() restored = true end,
}
local v = setmetatable({
    menu = { MainButtonContainer = { GetSelectedButton = function() return nil end } },
    ui = ui, multiplayer = mp,
    rows = { { b = { widget = { SetNavigationRuleExplicit = function(_, _, b) target = b end } } } },
}, View)
v:remember()
eq(target, mp, "Left goes to Multiplayer")
v:restore()
eq(restored, true)
eq(v:gamepad(), false)
v.input = { GetCurrentInputType = function() return 1 end }
eq(v:gamepad(), true)
print(string.format("MJOLNIR corner: %d checks passed", checks))
