-- Every armor set, helmet, color and weapon skin the installed game has,
-- read from its own customization tables each time the game runs: a skin the
-- game adds appears here without a new release of this mod.
--
-- The read is cut into steps of one table, so that opening the screen for
-- the first time does not hold a frame for all of them.
local L = rawget(_G, "MJOLNIRLocale")
    or dofile((debug.getinfo(1, "S").source:match("^@(.*[\\/])") or "") .. "Locale.lua").english()
local Catalog = {}

local GLOBALS = "/Game/Tags/globals/player_model_customization-player_model_customization_globals"
    .. ".player_model_customization-player_model_customization_globals"
local TAGS = "/Game/DataTables/DT_CustomizationGameplayTags.DT_CustomizationGameplayTags"
local COLORS = "/Game/UI/Frontend/Customization/Data/DT_ArmorColorChoices.DT_ArmorColorChoices"
local WEAPONS = "/Game/UI/Frontend/Customization/Data/DT_WeaponCategories.DT_WeaponCategories"
local TABLE_LIBRARY = "/Script/Engine.Default__DataTableFunctionLibrary"
local TEXT_LIBRARY = "/Script/Engine.Default__KismetTextLibrary"
local ARMOR = "Blam.Customization.MasterChief"

-- The game's weapon list names its rows as the tables do, except this one.
local CATEGORY = { rocketlauncher = "spnkr" }

-------------------------------------------------------------------------------
-- What a table's columns read as. The engine prints a property the way it
-- would export it, so each form is read for what it holds, and a form that is
-- not known reads as nothing.
-------------------------------------------------------------------------------

function Catalog.parseTag(s)
    if type(s) ~= "string" then return nil end
    local name = s:match('TagName%s*=%s*"([^"]*)"') or s:match("^%s*([%w_%.]*)%s*$")
    if name == "None" then return "" end
    return name
end

--- { Helmet = "mkv_black", ... } without the empty ones.
function Catalog.parseFields(s)
    local out = {}
    for key, quoted in (s or ""):gmatch('([%w_]+)%s*=%s*"([^"]*)"') do
        if quoted ~= "" and quoted ~= "None" then out[key] = quoted end
    end
    for key, plain in (s or ""):gmatch("([%w_]+)%s*=%s*([%w_%.%-]+)") do
        if plain ~= "None" and not out[key] then out[key] = plain end
    end
    return out
end

function Catalog.parseColor(s)
    local f = Catalog.parseFields(s)
    local r, g, b = tonumber(f.R), tonumber(f.G), tonumber(f.B)
    if not (r and g and b) then return nil end
    return { R = r, G = g, B = b, A = 1 }
end

--- An asset's object path, out of `Class'/Game/X.X'` or bare.
function Catalog.parsePath(s)
    local path = (s or ""):match("(/[%w_/%.%-]+)")
    if not path then return nil end
    if not path:find("%.[^/]+$") then path = path .. "." .. path:match("[^/]+$") end
    return path
end

local function unescape(s)
    return (s:gsub("\\(.)", function(c) return c == "n" and "\n" or c == "t" and "\t" or c end))
end

--- { table, key } for a string-table text, or plain text.
function Catalog.parseText(s)
    if type(s) ~= "string" then return nil end
    local tbl, key = s:match('^%s*LOCTABLE%(%s*"(.-)"%s*,%s*"(.-)"%s*%)')
    if tbl then return { table = tbl, key = key } end
    local source = s:match('^%s*NSLOCTEXT%(%s*".-"%s*,%s*".-"%s*,%s*"(.*)"%s*%)%s*$')
        or s:match('^%s*LOCTEXT%(%s*".-"%s*,%s*"(.*)"%s*%)%s*$')
        or s:match('^%s*INVTEXT%(%s*"(.*)"%s*%)%s*$')
    if source then return unescape(source) end
    return s
end

--- "Mkiv_001" as a last resort for a name: MKIV 001.
function Catalog.readable(leaf)
    return L.upper(leaf:gsub("([a-z])([A-Z])", "%1 %2"):gsub("_+", " "))
end

local function leafOf(tag) return tag:match("[^.]+$") end

-------------------------------------------------------------------------------

--- A linear color as the eye tells them apart (Oklab): lightness, and two
--- axes of hue. By plain red, green and blue a navy is nearest to purple.
local function eye(c)
    local l = (0.4122 * c.R + 0.5363 * c.G + 0.0515 * c.B) ^ (1 / 3)
    local m = (0.2119 * c.R + 0.6807 * c.G + 0.1074 * c.B) ^ (1 / 3)
    local s = (0.0883 * c.R + 0.2817 * c.G + 0.6300 * c.B) ^ (1 / 3)
    return 0.2105 * l + 0.7936 * m - 0.0041 * s, 1.9780 * l - 2.4286 * m + 0.4506 * s,
        0.0259 * l + 0.7828 * m - 0.8087 * s
end

--- deps: { engine, log, meshes, extras } where `meshes()` answers the decoded
--- meshes.json, or nil. It is asked once, when a weapon is first looked at.
--- `extras` is extras.lua: the variants no table offers.
function Catalog.new(deps)
    local engine, log = deps.engine, deps.log or function() end
    local self = {
        ARMOR = ARMOR,
        objects = {},      -- { tag, key, name, items }, armor first
        sets = {},         -- armor sets: { item, colors = { { item, name, color } } }
        ready = false,
        readable = Catalog.readable,
    }
    local byTag, byObject, selections, definitions = {}, {}, {}, {}
    local heads         -- the Spartan model's head parts, once a figure stood
    local steps, at = nil, 1
    local baked         -- meshes.json, false without one

    local function tables() return engine.object(TABLE_LIBRARY) end

    local function text(raw)
        local t = Catalog.parseText(raw)
        if type(t) ~= "table" then return t ~= "" and t or nil end
        local ok, s = pcall(function()
            return engine.str(engine.object(TEXT_LIBRARY):TextFromStringTable(FName(t.table), t.key))
        end)
        -- A key that is not in the table comes back as a placeholder.
        if ok and s and s ~= "" and not s:find("MISSING STRING TABLE", 1, true) then return s end
        return nil
    end

    --- A table's row names, and a reader of one of its columns: the strings,
    --- in row order, or nil when the column cannot be read.
    local function open(path)
        local dt = engine.load(path)
        if not dt then return nil end
        local lib, raw, rows = tables(), {}, {}
        lib:GetDataTableRowNames(dt, raw)
        for i = 1, #raw do rows[i] = engine.str(raw[i]) or "" end
        local function column(name)
            local ok, values = pcall(function()
                local list, out = lib:GetDataTableColumnAsString(dt, FName(name)), {}
                for i = 1, #list do out[i] = engine.str(list[i]) or "" end
                return out
            end)
            if ok and #values == #rows then return values end
            log("no column " .. name .. " in " .. (path:match("[^.]+$") or path))
        end
        return rows, column, dt
    end

    local function readObject(path)
        local rows, column = open(path)
        if not rows or #rows == 0 then return log("no table " .. path) end
        local names, packages = column("CustomizationName"), column("PackageName")
        if not (names and packages) then return end
        local variants, areas = column("ModelVariantName") or {}, column("PerAreaSelections") or {}
        local titles, notes = column("UIName") or {}, column("UIDescription") or {}
        local images = column("UIPreviewImage") or {}
        local object
        for i = 1, #rows do
            local name = Catalog.parseTag(names[i])
            local parent = name and name:match("^(Blam%.Customization%.[%w_]+)%.[%w_]+$")
            if parent and not byTag[name:lower()] then
                if not object then
                    object = { tag = parent, key = leafOf(parent), items = {} }
                    object.name = Catalog.readable(object.key)
                    byObject[parent:lower()] = object
                    self.objects[#self.objects + 1] = object
                end
                local area = Catalog.parseFields(areas[i])
                local variant = variants[i]
                local item = {
                    -- `row` says a table holds it. The package stays nil
                    -- when it could not be read, and then it is not owned.
                    row = true, tag = name, object = parent, package = Catalog.parseTag(packages[i]),
                    variant = variant and variant ~= "" and variant or nil,
                    helmet = area.Helmet, chest = area.Chest,
                    name = text(titles[i]) or Catalog.readable(leafOf(name)),
                    text = text(notes[i]) or "",
                    image = Catalog.parsePath(images[i]),
                }
                byTag[name:lower()] = item
                object.items[#object.items + 1] = item
            end
        end
    end

    -- The globals asset pairs each object with its table. The list of tag
    -- names gives the same tables by name if the map cannot be read.
    local function findTables()
        local paths, seen = {}, {}
        local function add(path)
            if path and not seen[path:lower()] then
                seen[path:lower()] = true
                paths[#paths + 1] = path
            end
        end
        local globals = engine.load(GLOBALS)
        pcall(function()
            local lib = engine.object("/Script/Engine.Default__KismetSystemLibrary")
            globals.CustomizationDataTables:ForEach(function(_, value)
                add(Catalog.parsePath(engine.str(lib:Conv_SoftObjectReferenceToString(value:get()))))
            end)
        end)
        if #paths == 0 then
            for _, row in ipairs(open(TAGS) or {}) do
                local key = row:match("^Blam%.Customization%.([%w_]+)%.")
                if key then add("/Game/DataTables/DT_" .. key .. "Customization.DT_" .. key .. "Customization") end
            end
            log("tables found by tag name: " .. #paths)
        end
        -- What each selection is called on the wire: the helmet's number.
        pcall(function()
            globals.CustomizationIndicesLookup:ForEach(function(key, value)
                local name = engine.str(key:get().TagName)
                if name then
                    local numbers = value:get()
                    selections[name:lower()], definitions[name:lower()] = numbers.SelectionIndex, numbers.CustomizationIndex
                end
            end)
        end)
        for i = #paths, 1, -1 do
            table.insert(steps, at + 1, function() readObject(paths[i]) end)
        end
    end

    -- What the models have and no table offers, last in each list, and the
    -- number a default goes by in MJOLNIR matches.
    local function addExtras()
        for tag, extra in pairs(deps.extras or {}) do
            local object = byObject[tag:lower()]
            local first = object and self.default(tag)
            if first then first.code = extra.default end
            for _, e in ipairs(object and extra or {}) do
                local name = object.tag .. "." .. e.variant
                if not byTag[name:lower()] then
                    local item = { row = true, extra = true, tag = name, object = object.tag, package = "", code = e.code,
                        variant = e.variant, helmet = e.helmet, chest = e.chest, name = e.name,
                        text = "In the game's files, and offered nowhere in the game." }
                    byTag[name:lower()] = item
                    object.items[#object.items + 1] = item
                end
            end
        end
    end

    local function readColors()
        local rows, column = open(COLORS)
        local sets, skins = rows and column("ArmorSet"), rows and column("Skin")
        local armor, grouped = byObject[ARMOR:lower()], {}
        if sets and skins then
            local names, inks = column("DisplayName") or {}, column("SwatchColor") or {}
            local orders = column("SortOrder") or {}
            for i = 1, #rows do
                local set = byTag[(Catalog.parseTag(sets[i]) or ""):lower()]
                local item = byTag[(Catalog.parseFields(skins[i]).RowName or ""):lower()]
                if set and item then
                    grouped[set] = grouped[set] or {}
                    local list = grouped[set]
                    list[#list + 1] = { item = item, name = text(names[i]) or item.name,
                        color = Catalog.parseColor(inks[i]), order = tonumber(orders[i]) or i }
                    item.set = set
                end
            end
        end
        for _, item in ipairs(armor and armor.items or {}) do
            local colors = grouped[item]
            if colors then
                table.sort(colors, function(a, b)
                    if a.order ~= b.order then return a.order < b.order end
                    return a.item.tag < b.item.tag
                end)
            end
            if colors or not item.set then self.sets[#self.sets + 1] = { item = item, colors = colors or {} } end
        end
    end

    local function readWeaponNames()
        local rows, column, dt = open(WEAPONS)
        if not rows then return end
        -- A Blueprint struct: its field's name carries a generated suffix.
        local field
        pcall(function()
            for _, raw in ipairs(tables():GetDataTableColumnNames(dt)) do
                local name = engine.str(raw)
                if name == "Name" or name and name:find("^Name_") then field = name end
            end
        end)
        local names = field and column(field) or column("Name_2_DAD153A64409165AF46830A99AA504F5")
        for i = 1, names and #rows or 0 do
            local key = rows[i]:lower():gsub("_", "")
            local object = byObject["blam.customization." .. (CATEGORY[key] or key)]
            if object then object.name = text(names[i]) or object.name end
        end
    end

    local function finish()
        table.sort(self.objects, function(a, b)
            if (a.tag == ARMOR) ~= (b.tag == ARMOR) then return a.tag == ARMOR end
            return L.lower(a.name) < L.lower(b.name)
        end)
        self.ready = #self.objects > 0
        log(string.format("catalog: %d objects, %d armor sets", #self.objects, #self.sets))
    end

    --- Read a little more. Returns true when there is nothing left to read.
    function self.step()
        if self.ready then return true end
        if not steps then steps, at = { findTables, addExtras, readColors, readWeaponNames, finish }, 1 end
        local ok, err = pcall(steps[at])
        if not ok then log("catalog: " .. tostring(err)) end
        at = at + 1
        if at <= #steps then return false end
        steps = nil
        return true
    end

    --- All of it at once, for callers without a screen to keep smooth.
    function self.load()
        while not self.step() do end
        return self.ready
    end

    function self.item(tag) return tag and byTag[tag:lower()] or nil end
    function self.object(tag) return tag and byObject[tag:lower()] or nil end

    --- What an object wears when nothing is chosen: its Default row, or the
    --- first row of a table that has none.
    function self.default(object)
        local o = self.object(object)
        return o and (self.item(o.tag .. ".Default") or o.items[1]) or nil
    end

    --- The game's own number for a selection, or nil.
    function self.selection(item)
        local n = item and selections[item.tag:lower()]
        return type(n) == "number" and math.floor(n) or nil
    end

    --- The number it goes over the network as in a MJOLNIR match, or nil. A
    --- default and what no table offers have one of ours.
    function self.code(item)
        return self.selection(item) or item and item.code or nil
    end

    --- The number of the object an item is for, beside its selection, or nil.
    function self.definition(item)
        local object = item and self.object(item.object)
        for _, other in ipairs(object and object.items or {}) do
            local n = definitions[other.tag:lower()]
            if type(n) == "number" then return math.floor(n) end
        end
    end

    --- The Spartan model's head permutations, as permutation() takes them.
    function self.setHeads(names) heads = names end

    --- Whether an item can be either half of a mixed set. A mix travels as
    --- two numbers and needs a body and a head that are apart: some sets are
    --- one piece.
    function self.mixes(item)
        if not self.code(item) then return false end
        return heads == nil or self.permutation(item, heads, "head") ~= nil
    end

    --- Whether a helmet goes on a set. If not, whose fault it is: "set" (it
    --- takes no other helmet) or "helmet" (it goes on no other set).
    function self.fits(set, helmet)
        if set == helmet then return true end
        if not self.mixes(set) then return false, "set" end
        if not self.mixes(helmet) then return false, "helmet" end
        return true
    end

    --- Whether a set's material has a tint, which a color of the player's own
    --- can go over: the game's armor colors have, the set they belong to not.
    function self.tinted(item)
        return item ~= nil and item.set ~= nil and item.set ~= item
    end

    --- Of the colors beside a set, the one nearest to a color of the
    --- player's own ({ R, G, B }) that `usable(item)` allows, or nil. It is
    --- what a machine without MJOLNIR shows in its place.
    function self.nearest(item, color, usable)
        local set, best, least = self.setOf(item), nil, math.huge
        local l, a, b = eye(color)
        for _, c in ipairs(set and set.colors or {}) do
            if c.color and self.tinted(c.item) and usable(c.item) then
                local cl, ca, cb = eye(c.color)
                local far = (cl - l) ^ 2 + (ca - a) ^ 2 + (cb - b) ^ 2
                if far < least then best, least = c.item, far end
            end
        end
        return best
    end

    --- The set a color belongs to, with its colors.
    function self.setOf(item)
        local anchor = item and (item.set or item)
        for _, set in ipairs(self.sets) do
            if set.item == anchor then return set end
        end
    end

    --- The permutation of a model region an item uses, spelled as the model
    --- does, or nil. `names` are the model's own, lower-cased to themselves.
    function self.permutation(item, names, region)
        local wanted = region == "head" and item.helmet or region == "body" and item.chest or item.variant
        if not wanted then return nil end
        wanted = wanted:lower()
        return names[wanted] or names[wanted .. "_001"]
    end

    --- The mesh parts of a weapon skin from the baked list, or nil.
    function self.meshes(item)
        if baked == nil then
            local ok, data = pcall(deps.meshes or error)
            baked = ok and type(data) == "table" and data.schema_version == 1 and data or false
        end
        local objects = baked and baked.objects
        local object = type(objects) == "table" and objects[item.object]
        local variants = type(object) == "table" and object.variants
        if type(variants) ~= "table" or not item.variant then return nil end
        for name, parts in pairs(variants) do
            if name:lower() == item.variant:lower() and type(parts) == "table" then return parts end
        end
    end

    return self
end

return Catalog
