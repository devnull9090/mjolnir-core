-- MJOLNIR corner menu, version 1. Each UE4SS mod has its own Lua state.
-- Share labels and activation requests only. A mod consumes its own request
-- from its existing game-thread update, and owns the lifetime of its screen.
local L = rawget(_G, "MJOLNIRLocale") or function(_, english) return english end
local Menu = {}
local KEY = "MJOLNIR.menu.v1"
local HOST = KEY .. ".host"
local LIMIT = 32

local function read(key)
    local mod = rawget(_G, "ModRef")
    if not mod then return nil end
    local ok, value = pcall(mod.GetSharedVariable, mod, key)
    if ok then return type(value) == "string" and value or "" end
    return nil
end

local function write(key, value)
    local mod = rawget(_G, "ModRef")
    return mod ~= nil and pcall(mod.SetSharedVariable, mod, key, value)
end

local function validId(id)
    return type(id) == "string" and #id <= 64 and id:match("^[%w_%-]+%.[%w_%.%-]+$") ~= nil
end

local function valid(id, label, section)
    if not validId(id) or (section ~= "menu" and section ~= "settings" and section ~= "solo") then return false end
    if type(label) ~= "string" or #label > 96 or label:find("[%z\1-\31\127]") or not label:find("[^ ]") then return false end
    local len = utf8.len(label)
    return len ~= nil and len <= 24
end

local function registrations()
    local entries, seen = {}, {}
    local data = read(KEY)
    if not data or #data > 8192 then return entries end
    for line in data:gmatch("[^\n]+") do
        local id, section, label = line:match("^([^\t]+)\t([^\t]+)\t([^\t]+)$")
        if valid(id, label, section) and not seen[id] then
            entries[#entries + 1] = { id = id, section = section, label = label }
            seen[id] = true
            if #entries == LIMIT then break end
        end
    end
    return entries
end

-- Keep shared registrations unchanged across mod states. Only translate
-- known first-party captions for display in the corner and pause menus.
function Menu.list()
    local entries = registrations()
    for _, entry in ipairs(entries) do
        if entry.id == "MJOLNIRArmory.open" then
            if entry.label == "ARMORY" then entry.label = L("menu.armory", "ARMORY")
            elseif entry.label == "UPDATE CE RUNTIME PACK" then
                entry.label = L("menu.update_pack", "UPDATE CE RUNTIME PACK")
            end
        end
    end
    return entries
end

--- The display label of an action, or nil. For a mod's entry
--- outside the panel, which cannot use request() (there is no host there).
function Menu.label(id)
    for _, entry in ipairs(Menu.list()) do
        if entry.id == id then return entry.label end
    end
end

local function replace(id, label, section)
    local lines = {}
    for _, entry in ipairs(registrations()) do
        if entry.id ~= id then
            lines[#lines + 1] = entry.id .. "\t" .. entry.section .. "\t" .. entry.label
        end
    end
    if label then
        if #lines >= LIMIT then return false, "Menu is full." end
        lines[#lines + 1] = id .. "\t" .. section .. "\t" .. label
    end
    table.sort(lines)
    return write(KEY, table.concat(lines, "\n"))
end

function Menu.register(id, label, section)
    section = section or "menu"
    if not valid(id, label, section) then return false, "Check the action ID, label and section." end
    return replace(id, label, section)
end

function Menu.unregister(id)
    if not validId(id) then return false end
    write(KEY .. "." .. id, "")
    return replace(id)
end

-- "away" still denotes an installed panel. Optional providers can keep
-- their old entry point if no compatible Lobby ever created one.
function Menu.host(visible)
    return write(HOST, visible and "ready" or "away")
end

function Menu.available()
    local state = read(HOST)
    return state == "ready" or state == "away"
end

function Menu.visible()
    return read(HOST) == "ready"
end

function Menu.request(id, paired)
    if not Menu.visible() then return false end
    for _, entry in ipairs(Menu.list()) do
        if entry.id == id and not (paired and entry.section == "solo") then
            return write(KEY .. "." .. id, tostring(os.time()))
        end
    end
    return false
end

function Menu.take(id)
    if not validId(id) then return false end
    local key = KEY .. "." .. id
    local stamp = tonumber(read(key))
    if not stamp or not write(key, "") then return false end
    local age = os.time() - stamp
    return age >= 0 and age <= 2 and Menu.visible()
end

return Menu
