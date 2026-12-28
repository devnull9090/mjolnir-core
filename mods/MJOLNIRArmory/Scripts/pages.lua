-- Focus order for WBP_MJOLNIRArmory, in the form MJOLNIRLobby's
-- navigation.lua reads (menu_actions.lua is the same for its own screens).
-- An event is the button's own name.
local L = rawget(_G, "MJOLNIRLocale")
    or dofile((debug.getinfo(1, "S").source:match("^@(.*[\\/])") or "") .. "Locale.lua").english()
local pages = {}
local page, section

local function group(name)
    if name then page = {}; pages[name] = page end
    section = {}
    page[#page + 1] = section
end

local function button(key, parent)
    section[#section + 1] = { key = key, action = key, parent = parent, section = #page }
end

local function field(key, parent, limit)
    section[#section + 1] = { key = key, text = true, parent = parent, section = #page, limit = limit }
end

local COLUMNS, CELLS = 4, 24
local SWATCH_COLUMNS, SWATCHES = 8, 24
local TABS = { "TabArmor", "TabHelmet", "TabWeapons", "TabLooks", "TabHub" }
local HEAD = { "WeaponPrev", "WeaponNext", "SearchBox", "SortNew", "SortLiked" }
local PAGER = { "PagePrev", "PageNext" }
local MAIN = { "Equip", "GetItem", "ApplyLook" }
local STEPS = { "HueDown", "HueUp", "SatDown", "SatUp", "LightDown", "LightUp" }
local MORE = { "SaveLook", "ShareLook", "DeleteLook" }

group("armory")
for i = 0, CELLS - 1 do button("Cell" .. i) end
group()
for _, key in ipairs(MAIN) do button(key) end
for _, key in ipairs(MORE) do button(key) end
group()
for i = 0, SWATCHES - 1 do button("Swatch" .. i, "ColorPanel") end
group()
for _, key in ipairs(STEPS) do button(key, "CustomPanel") end
field("HexBox", "CustomPanel", 9)
group()
for _, key in ipairs(TABS) do button(key) end
group()
button("WeaponPrev", "WeaponBar")
button("WeaponNext", "WeaponBar")
field("SearchBox", "HubBar", 80)
button("SortNew", "HubBar")
button("SortLiked", "HubBar")
group()
for _, key in ipairs(PAGER) do button(key) end
group()
button("LogoButton")
section[1].action = "logo"

group("name")
field("NameBox", nil, 60)
button("NameOk")
button("NameCancel")

group("share")
field("ShareName", nil, 60)
button("SharePublic")
button("ShareUnlisted")
button("SharePost")
button("ShareCancel")

group("confirm")
button("ConfirmYes")
button("ConfirmNo")

-------------------------------------------------------------------------------
-- What navigation.lua asks a page for beyond its rows.
-------------------------------------------------------------------------------

local main = pages.armory
main.field = "SearchBox"
pages.name.field, pages.share.field = "NameBox", "ShareName"

-- Panels over the screen, topmost first: which widget shows it, its page,
-- and what Back sends. `inline` leaves the rest of the screen usable.
main.modals = {
    { widget = "ConfirmPanel", page = "confirm", back = "ConfirmNo" },
    { widget = "SharePanel", page = "share", back = "ShareCancel" },
    { widget = "NamePanel", page = "name", back = "NameCancel", inline = true },
}

-- The shoulders change tabs here, as in the game's own menus.
main.keys = {
    { key = "lb", down = "PrevTab" },
    { key = "rb", down = "NextTab" },
    { key = "x", down = "Turn" },
    { key = "lt", down = "TurnLeft", up = "TurnStop" },
    { key = "rt", down = "TurnRight", up = "TurnStop" },
    { key = "rs", down = "TurnNear" },
}

-- What ends something held: it arrives whatever is open by then.
main.releases = { TurnStop = true, TurnDrop = true }

-- Navigation only needs new hint tables when the language changes.
local function localizeHints()
    local selectAction = L("armory.hint.select", "SELECT")
    local back, cancel = L("armory.hint.back", "BACK"), L("armory.hint.cancel", "CANCEL")
    local tab, turn, zoom = L("armory.hint.tab", "TAB"), L("armory.hint.turn", "TURN"), L("armory.hint.zoom", "ZOOM")
    local keyboard = { { "ENTER", selectAction }, { "ESC", back }, { "PGUP / PGDN", tab },
        { L("armory.hint.drag", "DRAG"), turn }, { L("armory.hint.wheel", "WHEEL"), zoom } }
    local pad = { { "A", selectAction }, { "B", back }, { "LB / RB", tab }, { "LT / RT", turn }, { "RS", zoom },
        { "Y", L("armory.hint.search", "HUB SEARCH") } }
    local panelKeyboard = { { "ENTER", selectAction }, { "ESC", cancel } }
    local panelPad = { { "A", selectAction }, { "B", cancel }, { "Y", L("armory.hint.type", "TYPE") } }
    local last
    local function hints(list)
        if last ~= list and main.hintsChanged then main.hintsChanged() end
        last = list
        return list
    end
    main.hints = function(gamepad) return hints(gamepad and pad or keyboard) end
    main.hintCount = 6
    for _, name in ipairs({ "name", "share", "confirm" }) do
        pages[name].hints = function(gamepad) return hints(gamepad and panelPad or panelKeyboard) end
        pages[name].hintCount = 6
    end
end
localizeHints()
L.onChange(localizeHints)

--- The first of `keys` that can be reached now.
local function first(pick, keys)
    for _, key in ipairs(keys) do
        local entry = pick(key)
        if entry then return entry end
    end
end

-- The grid's row above and below, stopping at a gap's neighbours: the last
-- row may be short.
local function gridRow(pick, name, row, column, columns, count)
    if row < 0 or row * columns >= count then return nil end
    for c = column, 0, -1 do
        local entry = pick(name .. (row * columns + c))
        if entry then return entry end
    end
end

local function along(pick, keys, key, step)
    for i, k in ipairs(keys) do
        if k == key then
            for j = i + step, step > 0 and #keys or 1, step do
                local entry = pick(keys[j])
                if entry then return entry end
            end
        end
    end
end

local function has(keys, key)
    for _, k in ipairs(keys) do
        if k == key then return true end
    end
    return false
end

--- Where each direction goes from a row: up, down, left, right. `pick(key)`
--- answers a row that can be reached now. What is nil keeps the default.
function main.neighbors(key, pick)
    local tabs, head = function() return first(pick, TABS) end, function() return first(pick, HEAD) end
    local actions = function() return first(pick, MAIN) or first(pick, MORE) end
    local lastSwatch = function()
        for row = SWATCHES / SWATCH_COLUMNS - 1, 0, -1 do
            local entry = gridRow(pick, "Swatch", row, 0, SWATCH_COLUMNS, SWATCHES)
            if entry then return entry end
        end
    end
    local lastRow = function(column)
        for row = CELLS / COLUMNS - 1, 0, -1 do
            local entry = gridRow(pick, "Cell", row, column, COLUMNS, CELLS)
            if entry then return entry end
        end
    end
    local kind, n = key:match("^(%a+)(%d+)$")
    if kind == "Cell" then
        n = tonumber(n)
        local row, column = math.floor(n / COLUMNS), n % COLUMNS
        return gridRow(pick, "Cell", row - 1, column, COLUMNS, CELLS) or head() or tabs(),
            gridRow(pick, "Cell", row + 1, column, COLUMNS, CELLS) or first(pick, { "PageNext", "PagePrev" }) or tabs(),
            column > 0 and pick("Cell" .. (n - 1)) or nil,
            column < COLUMNS - 1 and pick("Cell" .. (n + 1)) or pick("Swatch0") or actions()
    elseif kind == "Swatch" then
        n = tonumber(n)
        local row, column = math.floor(n / SWATCH_COLUMNS), n % SWATCH_COLUMNS
        return gridRow(pick, "Swatch", row - 1, column, SWATCH_COLUMNS, SWATCHES) or tabs(),
            gridRow(pick, "Swatch", row + 1, column, SWATCH_COLUMNS, SWATCHES) or pick("HueDown") or actions(),
            column > 0 and pick("Swatch" .. (n - 1)) or pick("Cell3") or pick("Cell0"),
            column < SWATCH_COLUMNS - 1 and pick("Swatch" .. (n + 1)) or nil
    elseif key == "HexBox" or has(STEPS, key) then
        local at = #STEPS + 1
        for i, k in ipairs(STEPS) do if k == key then at = i end end
        local left = pick("Cell3") or pick("Cell0")
        if at > #STEPS then return pick("LightDown"), actions(), left, nil end
        return pick(STEPS[at - 2]) or lastSwatch(), pick(STEPS[at + 2]) or pick("HexBox"),
            at % 2 == 0 and pick(STEPS[at - 1]) or left, at % 2 == 1 and pick(STEPS[at + 1]) or nil
    elseif has(TABS, key) then
        return pick("PageNext") or pick("PagePrev") or lastRow(0), head() or pick("Cell0") or actions(),
            along(pick, TABS, key, -1), along(pick, TABS, key, 1) or pick("Swatch0") or actions()
    elseif has(HEAD, key) then
        return tabs(), pick("Cell0") or tabs(), along(pick, HEAD, key, -1), along(pick, HEAD, key, 1)
    elseif has(PAGER, key) then
        return lastRow(0), tabs(), along(pick, PAGER, key, -1), along(pick, PAGER, key, 1) or actions()
    elseif has(MAIN, key) then
        return pick("HexBox") or lastSwatch() or tabs(), first(pick, MORE) or tabs(), pick("Cell3") or pick("Cell0"), nil
    elseif has(MORE, key) then
        return first(pick, MAIN) or pick("Swatch0") or tabs(), tabs(),
            along(pick, MORE, key, -1) or pick("Cell3") or pick("Cell0"), along(pick, MORE, key, 1)
    end
end

return pages
