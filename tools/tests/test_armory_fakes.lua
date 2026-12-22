-- The engine as MJOLNIRArmory sees it, for the test_armory_*.lua files:
-- the real modules over a fake StaticFindObject. Run by itself it does
-- nothing.
local F = {}
F.SCRIPTS = "mods/MJOLNIRArmory/Scripts/"
local B = "Blam.Customization."
F.ARMOR = B .. "MasterChief"

local checks = 0
function F.eq(got, want, label)
    checks = checks + 1
    if got ~= want then error((label or "value") .. ": " .. tostring(got) .. " ~= " .. tostring(want), 2) end
end
function F.ok(yes, label) F.eq(not not yes, true, label) end
function F.done(name) print(name .. ": " .. checks .. " checks passed") end

local nextAddress = 1000
--- An object: every method not given does nothing, and is recorded.
function F.object(name, fields)
    nextAddress = nextAddress + 16
    local o = fields or {}
    o.address, o.name, o.live, o.calls = nextAddress, name, true, {}
    function o:IsValid() return self.live end
    function o:GetAddress() return self.address end
    function o:GetFullName() return self.name end
    return o
end

function F.name(s) return { ToString = function() return s end, s = s } end
local function ref(v) return { get = function() return v end } end
F.ref = ref

--- A world with a player, the game's tables and its customization functions.
--- The game's customization component as measured in the game: parts arrive
--- after the call; a call before then drops them, though they count as worn;
--- a name that counts as worn already does nothing. A variant without a head
--- leaves the old one on, and only the permutation None takes it off. `worn`
--- is what is on.
function F.model(bodies, heads, headless)
    local self = { worn = {}, active = {}, calls = {} }
    local load
    local function start(parts)
        local mine = {}
        load = mine
        _G.ExecuteInGameThreadWithDelay(60, function()
            if load ~= mine then return end
            load = nil
            for region, name in pairs(parts) do self.worn[region] = name ~= "none" and name or nil end
        end)
    end
    self.component = F.object("customizer", {
        GetPermutationNames = function(_, region)
            local out = {}
            for i, n in ipairs(region.s == "Head" and heads or bodies) do out[i] = F.ref(F.name(n)) end
            return out
        end,
        SetActiveVariant = function(_, name, o)
            local n = name.s:lower()    -- names have no case
            self.calls[#self.calls + 1], o.SetResult = name.s, 0
            if self.active.variant == n then return end
            local head = not (headless or {})[n] and n or nil
            self.active = { variant = n, body = n, head = head or self.active.head }
            start({ body = n, head = head })
        end,
        SetActivePermutation = function(_, region, name, o)
            local r, n = region.s:lower(), name.s:lower()
            self.calls[#self.calls + 1], o.SetResult = region.s .. ":" .. name.s, 0
            if self.active[r] == n then return end
            self.active[r] = n
            start({ [r] = n })
        end,
    })
    --- The meshes on the actor; those of a set share the mesh, not the paint.
    function self.meshes()
        local out = {}
        for _, name in ipairs({ "bones", self.worn.body or false, self.worn.head or false }) do
            if name then
                out[#out + 1] = F.ref(F.object("mesh component", { GetSkeletalMeshAsset = function() return F.object("mesh", { GetFName = function() return F.name("SK") end }) end,
                    GetNumMaterials = function() return 1 end, SetLightingChannels = function() end, SetTickableWhenPaused = function() self.awake = true end, PlayAnimation = function() end,
                    SetPosition = function() end, SetPlayRate = function() end,
                    GetMaterial = function() return F.object("paint", { GetFName = function() return F.name(name) end }) end }))
            end
        end
        return out
    end
    function self.spawned() self.active = { variant = "default", body = "default", head = "default" } start({ body = "default", head = "default" }) end
    return self
end

function F.game()
    local g = { assets = {}, tables = {}, owned = {}, equipped = {}, forsale = {}, earnable = {}, sets = {}, saves = 0,
        after = {}, loads = {}, missing = {} }
    g.world = F.object("World /Game/Maps/Frontend")
    g.pc = F.object("PlayerController", { GetWorld = function() return g.world end })
    g.engine = F.object("GameEngine", { GameViewport = { GameInstance = { LocalPlayers = { { PlayerController = g.pc } } } } })
    _G.FName = F.name
    _G.FText = function(s) return F.name(s) end
    _G.FindFirstOf = function(class) return class == "GameEngine" and g.engine or nil end
    g.settings = { F.object("MeteoriteGameUserSettings /Script/Default__MeteoriteGameUserSettings"),
        F.object("MeteoriteGameUserSettings one"), F.object("MeteoriteGameUserSettings two") }
    for _, s in ipairs(g.settings) do s.ObjectCustomizationNames = {} end
    _G.FindAllOf = function(class) return class == "MeteoriteGameUserSettings" and g.settings or nil end

    -- What is equipped lives in one settings object, as in the game.
    local function entry(object)
        for i, t in ipairs(g.settings[3].ObjectCustomizationNames) do
            if t.TagName.s:sub(1, #object + 1) == object .. "." then return i, t end
        end
    end
    for _, s in ipairs(g.settings) do
        function s:AddOrReplaceCustomization(old, new)
            for i, t in ipairs(self.ObjectCustomizationNames) do
                if t.TagName.s == old.TagName.s then
                    table.remove(self.ObjectCustomizationNames, i)
                    if new.TagName.s ~= "None" then table.insert(self.ObjectCustomizationNames, i, new) end
                    return
                end
            end
        end
    end
    function g.wearing(object)
        local _, t = entry(object)
        return t and t.TagName.s
    end
    function g.wear(tag)
        local object = tag:match("^[^.]+%.[^.]+%.[^.]+")
        local i = entry(object)
        local list = g.settings[3].ObjectCustomizationNames
        list[i or #list + 1] = { TagName = F.name(tag) }
    end

    g.statics = F.object("MeteoriteUIStatics", {
        IsDLCPurchased = function(_, pc, name)
            assert(pc == g.pc, "the owning player asks")
            if g.failing then error("service down") end
            -- As the game answers: no package is no lock.
            return name.s == "None" or g.owned[name.s] == true
        end,
        IsPurchasableEntitlement = function(_, _, name) return g.forsale[name.s] == true end,
        GetChallengeMasteryRewardHeader = function(_, _, name, out)
            out.OutRewardHeader = F.name("A reward")
            return g.earnable[name.s] == true
        end,
        GetEquippedObjectSkin = function(_, _, tag) return { TagName = F.name(g.wearing(tag.TagName.s) or "None") } end,
        SetEquippedObjectSkin = function(_, _, tag)
            g.sets[#g.sets + 1] = tag.TagName.s
            if not g.stuck then g.wear(tag.TagName.s) end
        end,
        SaveEquippedSkinSelections = function(...)
            assert(select("#", ...) == 3 and (select(3, ...)) == nil, "a table here crashes the game")
            g.saves = g.saves + 1
        end,
        RequestWaypointEntitlements = function() g.refreshed = (g.refreshed or 0) + 1 end,
        ShowChallengeMasteryForEntitlement = function(_, _, name) g.challenge = name.s return g.earnable[name.s] == true end,
        ShowStore = function(_, _, name) g.store = name.s end,
    })

    local ksl = F.object("KismetSystemLibrary", {
        MakeSoftObjectPath = function(_, p) return p end, Conv_SoftObjPathToSoftObjRef = function(_, p) return p end,
        MakeSoftClassPath = function(_, p) return p end, Conv_SoftClassPathToSoftClassRef = function(_, p) return p end,
        Conv_SoftObjectReferenceToString = function(_, p) return p end,
        LoadAsset_Blocking = function(_, p) g.loads[#g.loads + 1] = p return g.assets[p] end,
        LoadClassAsset_Blocking = function(_, p) return g.assets[p] end,
    })
    local dtl = F.object("DataTableFunctionLibrary", {
        GetDataTableRowNames = function(_, dt, out) for i, r in ipairs(dt.rows) do out[i] = ref(F.name(r.row)) end end,
        GetDataTableColumnAsString = function(_, dt, name)
            local out = {}
            for i, r in ipairs(dt.rows) do
                if r[name.s] == nil then error("no such column") end
                out[i] = ref(F.name(r[name.s]))
            end
            return out
        end,
        GetDataTableColumnNames = function(_, dt)
            local out = {}
            for k in pairs(dt.rows[1]) do if k ~= "row" then out[#out + 1] = ref(F.name(k)) end end
            return out
        end,
    })
    local ktl = F.object("KismetTextLibrary", { TextFromStringTable = function(_, tbl, key)
        if key:find("missing") then return F.name("<MISSING STRING TABLE ENTRY>") end
        return F.name(tbl.s .. "/" .. key)
    end })
    g.objects = {
        ["/Script/Meteorite.Default__MeteoriteUIStatics"] = g.statics,
        ["/Script/Engine.Default__KismetSystemLibrary"] = ksl,
        ["/Script/Engine.Default__DataTableFunctionLibrary"] = dtl,
        ["/Script/Engine.Default__KismetTextLibrary"] = ktl,
    }
    _G.StaticFindObject = function(path) return g.objects[path] end
    _G.ExecuteInGameThreadWithDelay = function(ms, fn) g.after[#g.after + 1] = { ms = ms, fn = fn } end
    --- Run what was put off, `rounds` deep.
    function g.run(rounds)
        for _ = 1, rounds or 40 do
            local due = g.after
            if #due == 0 then return end
            g.after = {}
            for _, d in ipairs(due) do d.fn() end
        end
    end

    function g.table(path, rows)
        local dt = F.object("DataTable " .. path, { rows = rows })
        g.assets[path] = dt
        return dt
    end
    return g
end

local function none(t)
    local out = {}
    for _, k in ipairs({ "Helmet", "LeftShoulder", "RightShoulder", "Chest", "Wrist", "Utility", "Kneepads" }) do
        out[#out + 1] = k .. '="' .. (t and t[k] or "None") .. '"'
    end
    return "(" .. table.concat(out, ",") .. ")"
end

--- One row of a customization table, as the engine prints its columns.
function F.row(tag, package, variant, area, name)
    return {
        row = tag, CustomizationName = '(TagName="' .. tag .. '")',
        PackageName = '(TagName="' .. (package or "None") .. '")', bUsePerAreaPermutations = area and "True" or "False",
        ModelVariantName = variant or "", PerAreaSelections = none(area),
        UIName = 'LOCTABLE("Menus", "' .. (name or tag:match("[^.]+$")) .. '")',
        UIDescription = 'NSLOCTEXT("", "K", "It \\"works\\".")',
        UIPreviewImage = "/Game/UI/T_" .. tag:match("[^.]+$") .. ".T_" .. tag:match("[^.]+$"),
    }
end

--- The tables the tests share: three armor sets with colors, one that must
--- stay hidden, and two weapons.
function F.tables(g, options)
    options = options or {}
    local A, R, P = B .. "MasterChief.", B .. "AssaultRifle.", "Blam.CustomizationPackage."
    local chief = {
        F.row(A .. "Default", nil, "default"), F.row(A .. "Mkiv_001", P .. "Mkiv", "mkiv_001"),
        F.row(A .. "Ship_003", P .. "Ship3", "ship_003"), F.row(A .. "Secret_001", P .. "Secret", "secret_001"),
        F.row(A .. "MKV_Black_001", P .. "Black", nil, { Helmet = "mkv_black", Chest = "mkv_black" }),
        F.row(A .. "MKV_Blue_001", P .. "Blue", nil, { Helmet = "mkv_blue", Chest = "mkv_blue" }),
        F.row(A .. "Og_001", P .. "Og", "og_001"),
        F.row(A .. "Classic_Red_001", P .. "Classic", nil, { Helmet = "classic_red", Chest = "classic_red" }),
    }
    local rifle = { F.row(R .. "Default", nil, "default"), F.row(R .. "Classic_001", P .. "ArClassic", "classic_001"),
        F.row(R .. "Twenty_001", P .. "ArTwenty", "twenty_001") }
    local paths = {}
    for key, rows in pairs({ MasterChief = chief, AssaultRifle = rifle,
        BrutePlasmaRifle = { F.row(B .. "BrutePlasmaRifle.Brute", nil, "brute") } }) do
        paths[key] = "/Game/DataTables/DT_" .. key .. "Customization.DT_" .. key .. "Customization"
        g.table(paths[key], rows)
    end
    local index = {}
    -- As in the game, a Default row has no number.
    for i, r in ipairs(chief) do if i > 1 then index[r.row] = i - 1 end end
    for i, r in ipairs(rifle) do if i > 1 then index[r.row] = i - 1 end end
    g.globals = F.object("globals", {
        CustomizationDataTables = { ForEach = function(_, fn)
            if options.noMap then error("unhandled property") end
            for _, key in ipairs({ "AssaultRifle", "MasterChief", "BrutePlasmaRifle" }) do fn(ref("x"), ref(paths[key])) end
        end },
        CustomizationIndicesLookup = { ForEach = function(_, fn)
            for tag, i in pairs(index) do fn(ref({ TagName = F.name(tag) }), ref({ CustomizationIndex = tag:find("AssaultRifle", 1, true) and 1 or 0, SelectionIndex = i })) end
        end },
    })
    local name = "player_model_customization-player_model_customization_globals"
    g.assets["/Game/Tags/globals/" .. name .. "." .. name] = g.globals
    g.table("/Game/DataTables/DT_CustomizationGameplayTags.DT_CustomizationGameplayTags",
        { { row = R .. "Default" }, { row = R .. "Classic_001" }, { row = A .. "Default" }, { row = B .. "BrutePlasmaRifle.Brute" } })
    local INKS = { MKV_Blue_001 = "(R=0.000000,G=0.000000,B=0.800000,A=1.000000)" }
    local function color(skin, label, order, set)
        return { row = label, ArmorSet = '(TagName="' .. A .. (set or "Default") .. '")',
            Skin = "(DataTable=\"/Script/Engine.DataTable'" .. paths.MasterChief .. "'\",RowName=\"" .. A .. skin .. '")',
            DisplayName = 'LOCTABLE("Menus", "' .. label .. '")', SwatchColor = INKS[skin] or "(R=0.500000,G=0.250000,B=0.010330,A=1.000000)",
            SortOrder = tostring(order) }
    end
    g.table("/Game/UI/Frontend/Customization/Data/DT_ArmorColorChoices.DT_ArmorColorChoices",
        { color("MKV_Blue_001", "blue", 2), color("Default", "stock", 0), color("MKV_Black_001", "black", 1),
            color("Og_001", "og", 0, "Og_001"), color("Classic_Red_001", "red", 1, "Og_001") })
    local field = "Name_2_DAD153A64409165AF46830A99AA504F5"
    g.table("/Game/UI/Frontend/Customization/Data/DT_WeaponCategories.DT_WeaponCategories", {
        { row = "assault_rifle", [field] = 'NSLOCTEXT("", "9A6C", "Assault Rifle")' },
        { row = "brute_plasma_rifle", [field] = 'NSLOCTEXT("", "77", "Brute Plasma Rifle")' } })
end

--- The mod's modules over a fake game.
function F.parts(g, helmet)
    local p = { log = {} }
    local function log(s) p.log[#p.log + 1] = s end
    p.engine = dofile(F.SCRIPTS .. "engine.lua")
    p.json, p.Looks = dofile(F.SCRIPTS .. "json.lua"), dofile(F.SCRIPTS .. "looks.lua")
    p.catalog = dofile(F.SCRIPTS .. "catalog.lua").new({ engine = p.engine, log = log, meshes = function() return g.meshes end, extras = g.extras })
    p.paint = dofile("mods/MJOLNIRLevelLoader/Scripts/armor_paint.lua")
    p.ownership = dofile(F.SCRIPTS .. "ownership.lua").new({ engine = p.engine, catalog = p.catalog, helmet = helmet, log = log, paint = p.paint,
        tint = function(set, color) p.tinted = color and set .. color or nil end,
        remember = function(set, h) p.mix = set and h and { set = set, helmet = h } or nil end,
        lend = function(lent) p.lent = lent end })
    p.logger = log
    return p
end

--- Files in memory, with Windows' rename (it does not replace a file).
function F.disk()
    local d = { files = {} }
    d.io = { open = function(path, mode)
        if mode:find("r") then
            local text = d.files[path]
            return text and { read = function() return text end, close = function() return true end }
        end
        if d.full then return nil end
        local buffer = ""
        return { write = function(_, s) buffer = buffer .. s return true end,
            close = function() d.files[path] = d.torn and buffer:sub(1, 5) or buffer return true end }
    end }
    d.os = { time = function() return 1000 end, remove = function(p) local had = d.files[p] d.files[p] = nil return had ~= nil end,
        rename = function(a, b)
            if not d.files[a] or d.files[b] or d.locked == b then return nil end
            d.files[b], d.files[a] = d.files[a], nil
            return true
        end }
    return d
end

return F
