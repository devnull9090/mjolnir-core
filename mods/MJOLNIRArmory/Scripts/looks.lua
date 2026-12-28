-- The look document, version 1 (docs/armory.md), and the looks saved on this
-- PC. A document holds tag names only and is untrusted wherever it is from:
-- validate() returns a clean copy or nothing.
local L = rawget(_G, "MJOLNIRLocale")
    or dofile((debug.getinfo(1, "S").source:match("^@(.*[\\/])") or "") .. "Locale.lua").english()
local Looks = {}

Looks.VERSION = 1
Looks.MAX_BYTES = 8 * 1024
Looks.MAX_WEAPONS = 24
Looks.MAX_NAME = 60     -- characters
Looks.MAX_SAVED = 100
local MAX_TAG = 96
local MAX_FILE = 2 * 1024 * 1024

--- Blam.Customization.<Object> or Blam.Customization.<Object>.<Skin>.
function Looks.isTag(name)
    if type(name) ~= "string" or #name > MAX_TAG then return false end
    local rest = name:match("^Blam%.Customization%.(.+)$")
    return rest ~= nil and (rest:find("^[A-Za-z0-9_]+$") ~= nil or rest:find("^[A-Za-z0-9_]+%.[A-Za-z0-9_]+$") ~= nil)
end

--- The object a tag dresses: its first three parts.
function Looks.objectOf(tag)
    return tag:match("^[^.]+%.[^.]+%.[^.]+")
end

local function onlyKeys(t, allowed)
    for k in pairs(t) do
        if type(k) ~= "string" or not allowed[k] then return tostring(k) end
    end
end

local ROOT_KEYS = { schema_version = true, armor = true, weapons = true }
local ARMOR_KEYS = { set = true, helmet = true, color = true }

--- A color as a look holds it, "#rrggbb" in lower case, or nil.
function Looks.color(text)
    return type(text) == "string" and text:lower():match("^#%x%x%x%x%x%x$") or nil
end

--- A clean copy of a decoded document, or nil and why not.
function Looks.validate(doc)
    if type(doc) ~= "table" then return nil, L("armory.validation.invalid", "not a look") end
    if doc.schema_version ~= Looks.VERSION then return nil, L("armory.validation.version", "not a version 1 look") end
    local extra = onlyKeys(doc, ROOT_KEYS)
    if extra then return nil, L("armory.validation.field", "unknown field {field}", { field = L.clip(extra, 40) }) end
    local out, count = { schema_version = Looks.VERSION }, 0
    if doc.armor ~= nil then
        if type(doc.armor) ~= "table" then return nil, L("armory.validation.armor", "armor is not an object") end
        extra = onlyKeys(doc.armor, ARMOR_KEYS)
        if extra then return nil, L("armory.validation.armor_field", "unknown armor field {field}", { field = L.clip(extra, 40) }) end
        local set, helmet = doc.armor.set, doc.armor.helmet
        if not Looks.isTag(set) then return nil, L("armory.validation.set", "armor.set is not a customization name") end
        if helmet ~= nil and not Looks.isTag(helmet) then return nil, L("armory.validation.helmet", "armor.helmet is not a customization name") end
        -- Tag names are not case sensitive. The set's own helmet goes unsaid.
        if helmet and helmet:lower() == set:lower() then helmet = nil end
        local color = doc.armor.color
        if color ~= nil and Looks.color(color) ~= color then return nil, L("armory.validation.color", "armor.color is not a color") end
        out.armor = { set = set, helmet = helmet, color = color }
        count = 1
    end
    if doc.weapons ~= nil then
        if type(doc.weapons) ~= "table" then return nil, L("armory.validation.weapons", "weapons is not an object") end
        local seen, n = {}, 0
        for object, skin in pairs(doc.weapons) do
            if not Looks.isTag(object) or not Looks.isTag(skin) then return nil, L("armory.validation.weapon", "a weapon is not a customization name") end
            if skin:sub(1, #object + 1) ~= object .. "." then return nil, L("armory.validation.skin", "a skin belongs to another weapon") end
            if seen[object:lower()] then return nil, L("armory.validation.duplicate", "a weapon is named twice") end
            seen[object:lower()], n = true, n + 1
            if n > Looks.MAX_WEAPONS then return nil, L("armory.validation.many", "too many weapons") end
            out.weapons = out.weapons or {}
            out.weapons[object] = skin
        end
        count = count + n
    end
    if count == 0 then return nil, L("armory.validation.empty", "the look is empty") end
    if #Looks.encode(out) > Looks.MAX_BYTES then return nil, L("armory.validation.large", "the look is too large") end
    return out
end

-- One pattern, no formatting per plain character. DEL and up is UTF-8.
local ESCAPE = { ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t" }
function Looks.quote(s)
    return '"' .. s:gsub('[\0-\31"\\]', function(c)
        return ESCAPE[c] or string.format("\\u%04x", c:byte())
    end) .. '"'
end

--- JSON with sorted keys and no spaces: the same value is the same text.
--- Strings, numbers, booleans, objects, and arrays marked by `n`.
function Looks.encode(v)
    if type(v) == "string" then return Looks.quote(v) end
    if type(v) == "number" then return string.format(v % 1 == 0 and "%d" or "%.17g", v) end
    if type(v) == "boolean" then return tostring(v) end
    assert(type(v) == "table", "cannot encode a " .. type(v))
    local parts = {}
    if v.n then
        for i = 1, v.n do parts[i] = Looks.encode(v[i]) end
        return "[" .. table.concat(parts, ",") .. "]"
    end
    local keys = {}
    for k in pairs(v) do keys[#keys + 1] = k end
    table.sort(keys)
    for i, k in ipairs(keys) do parts[i] = Looks.quote(k) .. ":" .. Looks.encode(v[k]) end
    return "{" .. table.concat(parts, ",") .. "}"
end

--- A document's canonical JSON text.
function Looks.text(doc) return Looks.encode(doc) end

--- A document from JSON text, or nil and why not.
function Looks.parse(text, json)
    if type(text) ~= "string" or #text > Looks.MAX_BYTES then return nil, L("armory.validation.large", "the look is too large") end
    local ok, doc = pcall(json.decode, text)
    if not ok then return nil, L("armory.validation.json", "not JSON") end
    return Looks.validate(doc)
end

--- A name that can be shown: no control characters, no outer spaces, at most
--- `max` characters. nil when nothing is left.
function Looks.cleanName(name, max)
    if type(name) ~= "string" then return nil end
    -- Windows %c and %s include UTF-8 continuation bytes used by saved names.
    name = name:gsub("[%z\1-\31\127]", " "):gsub("^ +", ""):gsub(" +$", "")
    if name == "" or not utf8.len(name) then return nil end
    local over = utf8.offset(name, (max or Looks.MAX_NAME) + 1)
    if over then name = name:sub(1, over - 1):gsub(" +$", "") end
    return name
end

-------------------------------------------------------------------------------
-- The saved looks: one file outside the mod's folder, which updates replace.
-------------------------------------------------------------------------------

local function readAll(io, path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local text = f:read("*a")
    f:close()
    return text
end

--- deps: { path, json, log, mkdir, io, os } (io and os for tests).
--- `mkdir()` makes the file's folder, which a PC may not have yet.
function Looks.store(deps)
    local store = { list = {} }
    local io, os, log = deps.io or io, deps.os or os, deps.log or function() end
    local path, nextId = deps.path, 1

    local function decode(text)
        if not text or #text > MAX_FILE then return nil end
        local ok, data = pcall(deps.json.decode, text)
        if not ok or type(data) ~= "table" or type(data.schema_version) ~= "number" or type(data.looks) ~= "table" then
            return nil
        end
        return data
    end

    local function adopt(data)
        local dropped = 0
        for _, r in ipairs(data.looks) do
            local look = type(r) == "table" and Looks.validate(r.look)
            local name = type(r) == "table" and Looks.cleanName(r.name)
            if look and name and #store.list < Looks.MAX_SAVED then
                local record = { id = nextId, name = name, look = look, at = type(r.at) == "number" and r.at or 0 }
                if type(r.code) == "string" and r.code:find("^%w+$") and #r.code <= 16 then record.code = r.code end
                store.list[#store.list + 1], nextId = record, nextId + 1
            else
                dropped = dropped + 1
            end
        end
        if dropped > 0 then log(dropped .. " damaged saved look(s) left out") end
    end

    --- Read the file, or its last good copy. A damaged file is set aside,
    --- never overwritten; one from a newer version is left alone entirely.
    function store.load()
        store.loaded = true
        store.list, store.mix, store.paint, store.lent, store.readOnly, nextId = {}, nil, nil, {}, false, 1
        local text = readAll(io, path)
        local data = decode(text)
        if text and not data then
            os.remove(path .. ".bad")
            os.rename(path, path .. ".bad")
            log("the saved looks were damaged; kept as " .. path:match("[^\\/]+$") .. ".bad")
        end
        if not data then data = decode(readAll(io, path .. ".bak")) end
        if not data then return store.list end
        if data.schema_version > Looks.VERSION then
            store.readOnly = true
            log("the saved looks were written by a newer Armory; not changed")
        end
        adopt(data)
        local mix = Looks.validate({ schema_version = Looks.VERSION, armor = data.mix })
        store.mix = mix and mix.armor.helmet and mix.armor or nil
        local paint = Looks.validate({ schema_version = Looks.VERSION, armor = data.paint })
        store.paint = paint and paint.armor.color and { set = paint.armor.set, color = paint.armor.color } or nil
        for object, l in pairs(type(data.lent) == "table" and data.lent or {}) do
            if Looks.isTag(object) and type(l) == "table" and Looks.isTag(l.skin)
                and (l.over == nil or Looks.isTag(l.over)) then
                store.lent[object] = { skin = l.skin, over = l.over }
            end
        end
        return store.list
    end

    local function save()
        if store.readOnly then return false, L("armory.save.newer", "Your looks were saved by a newer Armory. Update the mod.") end
        local out = { n = #store.list }
        for i, r in ipairs(store.list) do
            out[i] = { name = r.name, look = r.look, at = r.at, code = r.code }
        end
        local text = Looks.encode({ schema_version = Looks.VERSION, looks = out, mix = store.mix, paint = store.paint,
            lent = next(store.lent or {}) and store.lent or nil })
        local tmp = path .. ".tmp"
        local f = io.open(tmp, "wb")
        if not f and deps.mkdir and pcall(deps.mkdir) then f = io.open(tmp, "wb") end
        if not f then return false, L("armory.save.settings", "The settings folder cannot be written.") end
        local wrote = f:write(text)
        local closed = f:close()
        if not (wrote and closed and readAll(io, tmp) == text) then
            os.remove(tmp)
            return false, L("armory.save.disk", "The look could not be written to disk.")
        end
        -- Windows does not rename over a file. At every step one of the
        -- file and its .bak is whole.
        local had = readAll(io, path) ~= nil
        if had then
            os.remove(path .. ".bak")
            os.rename(path, path .. ".bak")
        end
        if not os.rename(tmp, path) then
            if had then os.rename(path .. ".bak", path) end
            os.remove(tmp)
            return false, L("armory.save.disk", "The look could not be written to disk.")
        end
        return true
    end

    function store.find(id)
        for i, r in ipairs(store.list) do
            if r.id == id then return r, i end
        end
    end

    --- Save a look under a name. The same pieces again rename the look they
    --- are saved under, unless `keep`. Returns the record, or nil and why not.
    function store.add(name, doc, keep)
        if not store.loaded then store.load() end
        name = Looks.cleanName(name)
        if not name then return nil, L("armory.save.need_name", "Give the look a name.") end
        local look, why = Looks.validate(doc)
        if not look then return nil, L("armory.save.invalid", "This look cannot be saved: {reason}.", { reason = why }) end
        local text = Looks.text(look)
        for _, r in ipairs(store.list) do
            if Looks.text(r.look) == text then
                if keep then return r, true end
                local was = r.name
                r.name = name
                local ok, err = save()
                if ok then return r, true end
                r.name = was
                return nil, err
            end
        end
        if #store.list >= Looks.MAX_SAVED then return nil, L("armory.save.full", "You have {limit} looks. Delete one first.", { limit = Looks.MAX_SAVED }) end
        local record = { id = nextId, name = name, look = look, at = os.time() }
        table.insert(store.list, 1, record)
        local ok, err = save()
        if not ok then
            table.remove(store.list, 1)
            return nil, err
        end
        nextId = nextId + 1
        return record
    end

    function store.remove(id)
        local r, i = store.find(id)
        if not r then return false, L("armory.save.gone", "That look is gone.") end
        table.remove(store.list, i)
        local ok, err = save()
        if not ok then table.insert(store.list, i, r) end
        return ok, err
    end

    --- Keep the set and the other set's helmet worn with it, or forget them.
    --- Writes only a change.
    function store.remember(set, helmet)
        if not store.loaded then store.load() end
        local now = store.mix
        if (now and now.set) == (set or nil) and (now and now.helmet) == (helmet or nil) then return true end
        store.mix = set and helmet and { set = set, helmet = helmet } or nil
        return save()
    end

    --- Keep the color worn over a set, or forget it. Writes only a change.
    function store.tint(set, color)
        if not store.loaded then store.load() end
        local now = store.paint
        if (now and now.set) == (color and set or nil) and (now and now.color) == color then return true end
        store.paint = color and { set = set, color = color } or nil
        return save()
    end

    --- Keep the skins worn in MJOLNIR matches only: by object, { skin, over },
    --- `over` being the one the game had for it. Writes only a change.
    function store.lend(lent)
        if not store.loaded then store.load() end
        local differ = false
        for _, pair in ipairs({ { lent, store.lent }, { store.lent, lent } }) do
            for object, l in pairs(pair[1]) do
                local other = pair[2][object]
                differ = differ or not other or other.skin ~= l.skin or other.over ~= l.over
            end
        end
        if not differ then return true end
        store.lent = lent
        return save()
    end

    --- Remember the hub code a look was shared under.
    function store.shared(id, code)
        local r = store.find(id)
        if not r then return false end
        r.code = code
        return save()
    end

    return store
end

return Looks
