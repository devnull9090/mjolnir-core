-- The Armory without its screen, for other mods (Director scenes) and for
-- main.lua, which builds on the same parts.
--
--     local Armory = dofile(modsDir .. "\\MJOLNIRArmory\\Scripts\\armory_api.lua").new()
--     for _, saved in ipairs(Armory.looks()) do print(saved.name) end
--     Armory.dress(actor, Armory.find("Night Watch"))
--
-- Call on the game thread. The first call that needs the game's armor list
-- reads all of it (a few tens of milliseconds): call load() at a quiet time
-- first. A look is resolved to what the player owns every time it is used;
-- nothing here equips, saves or shares.
local Api = { VERSION = 1 }

local HERE = debug.getinfo(1, "S").source
local L = rawget(_G, "MJOLNIRLocale")
    or dofile((HERE:match("^@(.*[\\/])") or "") .. "Locale.lua").english()

--- The parts both this API and the screen use. `log` takes one string.
function Api.parts(log)
    local folder = HERE:gsub("^@", ""):match("^(.*[\\/])") or ""
    local function load(name) return dofile(folder .. name .. ".lua") end
    local p = { log = log or function() end, folder = folder }
    p.engine, p.json, p.Looks, p.Stage = load("engine"), load("json"), load("looks"), load("stage")
    p.paths = p.engine.paths(HERE)

    p.catalog = load("catalog").new({ engine = p.engine, log = p.log, meshes = function()
        local f = io.open(folder .. "meshes.json", "rb")
        if not f then return nil end
        local text = f:read("*a")
        f:close()
        return p.json.decode(text)
    end, extras = load("extras") })

    -- A helmet other than the set's travels through the map registry DLL
    -- (docs/armory.md, "Helmet sync"). One without these is an older build.
    local helmet = {}
    if p.paths and package and package.loadlib then
        local dll = p.paths.mods .. "\\MJOLNIRLevelLoader\\native\\mjolnir_map_registry.dll"
        for _, name in ipairs({ "set", "clear", "ready" }) do
            local ok, fn = pcall(package.loadlib, dll, "mjolnir_helmet_" .. name)
            helmet[name] = ok and fn or nil
        end
        local ok, fn = pcall(package.loadlib, dll, "mjolnir_loadout_set")
        helmet.loadout = ok and fn or nil
        -- The Level Loader paints the players of a match with the same file.
        local okP, paint = pcall(dofile, p.paths.mods .. "\\MJOLNIRLevelLoader\\Scripts\\armor_paint.lua")
        p.paint = okP and paint or nil
        ok, fn = pcall(package.loadlib, dll, "mjolnir_paint_set")
        helmet.paint = ok and p.paint and fn or nil
    end
    local settings = p.paths and p.paths.root .. "\\mjolnir-settings" or "."
    p.store = p.Looks.store({ path = settings .. "\\MJOLNIRArmory.looks.json", json = p.json, log = p.log,
        -- Lua cannot make a folder; the engine does, to export into it.
        mkdir = function()
            local lib, world = p.engine.object("/Script/Engine.Default__KismetRenderingLibrary"), p.engine.world()
            local rt = lib:CreateRenderTarget2D(world, 8, 8, 2, { R = 0, G = 0, B = 0, A = 1 }, false, false)
            lib:ExportRenderTarget(world, rt, settings, "armory_folder.png")
            lib:ReleaseRenderTarget2D(rt)
            os.remove(settings .. "\\armory_folder.png")
        end })
    p.ownership = load("ownership").new({ engine = p.engine, catalog = p.catalog, helmet = helmet, log = p.log,
        remember = p.store.remember, lend = p.store.lend, tint = p.store.tint, paint = p.paint })
    return p
end

--- An instance of its own: keep it. Pass `parts` to share main.lua's.
function Api.new(log, parts)
    local self = {}
    local p = parts or Api.parts(log)
    local dressed = {}      -- actor address -> { actor, wardrobe }

    --- Read the game's armor list. True once there is one.
    function self.load() return p.catalog.ready or p.catalog.load() end

    --- The looks saved on this PC: { { name, look, code }, ... }, newest first.
    function self.looks()
        local out = {}
        for i, r in ipairs(p.store.load()) do out[i] = { name = r.name, look = r.look, code = r.code } end
        return out
    end

    --- A saved look's document by name (any case), or nil.
    function self.find(name)
        local wanted = L.lower(tostring(name))
        for _, r in ipairs(p.store.load()) do
            if L.lower(r.name) == wanted then return r.look end
        end
    end

    --- A look document from JSON text, or nil and why not.
    function self.parse(text) return p.Looks.parse(text, p.json) end

    --- What the player can wear of a look: { set, helmet, color, weapons, skipped }, or
    --- nil and why not. `set`, `helmet` and the weapons are catalog items
    --- { tag, name, variant, ... }; skipped is { { piece, tag, reason } }.
    function self.resolve(look)
        local doc, why = p.Looks.validate(look)
        if not doc then return nil, why end
        if not self.load() then return nil, "the game's armor list could not be read" end
        return p.ownership.resolve(doc)
    end

    --- What the player wears now, in the form resolve() answers.
    function self.worn()
        if not self.load() then return nil, "the game's armor list could not be read" end
        local r = { weapons = {}, skipped = {} }
        for _, object in ipairs(p.catalog.objects) do
            local item = p.catalog.item(p.ownership.worn(object.tag)) or p.catalog.default(object.tag)
            if item and p.ownership.wearable(item) then
                if object.tag == p.catalog.ARMOR then r.set = item else r.weapons[object.tag] = item end
            end
        end
        r.helmet = r.set and p.ownership.helmetsReady() and p.ownership.mixedHelmet() or nil
        r.color = r.set and p.ownership.color() or nil
        return r
    end

    --- Dress a BP_CINE_SpartansBipedActor in a look document. The look is
    --- resolved again here, so an item cannot be passed in past that. A look
    --- without armor the player can wear leaves the actor as it is.
    --- True, or false and why not; then what was left out.
    function self.dress(actor, look)
        if not p.engine.valid(actor) then return false, "no actor" end
        if not self.load() then return false, "the game's armor list could not be read" end
        -- First, so that resolve() knows which helmets the model has.
        local ok, wardrobe = pcall(function()
            local id = p.engine.addressOf(actor)
            local kept = dressed[id]
            if not (kept and kept.name == actor:GetFullName()) then
                for k, d in pairs(dressed) do
                    if not p.engine.valid(d.actor) then dressed[k] = nil end
                end
                kept = { actor = actor, name = actor:GetFullName(), wardrobe = p.Stage.wardrobe(p.engine, actor, p.catalog, nil, p.paint) }
                dressed[id] = kept
            end
            return kept.wardrobe
        end)
        if not ok then return false, tostring(wardrobe) end
        local r, why = self.resolve(look)
        if not r then return false, why end
        if not r.set then return false, "no armor you can wear in this look", r.skipped end
        local dressedIt, fits = pcall(wardrobe.dress, p.catalog, r.set, r.helmet)
        if not dressedIt then return false, tostring(fits), r.skipped end
        pcall(wardrobe.color, fits and r.color or nil)
        if not fits then return false, "the model has no such armor", r.skipped end
        return true, nil, r.skipped
    end

    --- Whether armor asked for with dress() is still on its way. The game
    --- loads the parts, so they go on a little after dress() has returned.
    function self.busy(actor)
        if not p.engine.valid(actor) then return false end
        local kept = dressed[p.engine.addressOf(actor)]
        return kept ~= nil and kept.name == actor:GetFullName() and kept.wardrobe.busy()
    end

    return self
end

return Api
