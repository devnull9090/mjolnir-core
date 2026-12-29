-- mods/MJOLNIRHud/Scripts/spartan_looks.lua: from the numbers a player's
-- appearance carries to the parts of the Spartan's model, over the generated
-- armor_parts.lua, and those parts on a figure (wardrobe.lua).
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local HUD = "mods/MJOLNIRHud/Scripts/"
local Looks, NUMBERS = dofile(HUD .. "spartan_looks.lua"), dofile(HUD .. "armor_parts.lua")
local PARTS = dofile("tools/tests/fixtures/spartan_parts.lua")

--- Looks over a DLL whose players are `seats`: each what mjolnir_helmet_get
--- returns, and `paint`. `o.without` names the exports an older one lacks.
local function looks(seats, o)
    o = o or {}
    local s = { log = {}, loaded = 0 }
    local exports = {
        mjolnir_helmet_get = function(player)
            if o.broken then error("access violation") end
            local seat = seats[player]
            if not seat then return nil end
            return table.unpack(seat, 1, seat.n or 3)
        end,
        mjolnir_paint_get = function(player) return seats[player] and seats[player].paint or nil end,
    }
    local function loadlib(dll, name)
        eq(dll, "loader.dll") ok(exports[name], name)
        s.loaded = s.loaded + 1
        if (o.without or {})[name] then return nil, "The specified procedure could not be found.", "init" end
        return exports[name]
    end
    s.looks = Looks.new({ dll = "loader.dll", loadlib = not o.noLoadlib and loadlib or nil,
        numbers = o.numbers or not o.noNumbers and NUMBERS or nil, log = function(line) s.log[#s.log + 1] = line end })
    return s
end

local function text(look)
    if look == nil then return "nil" end
    return table.concat({ look.variant or "-", look.body, look.head or "-", look.paint or "-" }, " ")
end

--- What a player with this appearance looks like.
local function shown(body, donor, worn, paint) return text(looks({ [3] = { body, donor, worn, paint = paint } }).looks.of(3)) end

-- The default, and the forms that say so: nothing sent, its own number, and a
-- number that is no armor.
local DEFAULT = "default default default -"
eq(text(looks({}).looks.default), DEFAULT)
eq(text(looks({}).looks.uniform("Red")), "- MKV_Red_001 MKV_Red_001 -")
eq(text(looks({}).looks.uniform("Blue")), "- MKV_Blue_001 MKV_Blue_001 -")
eq(text(looks({}).looks.uniform(nil)), DEFAULT)
eq(shown(nil, nil, false), DEFAULT, "dressed, and chose nothing")
eq(shown(127, nil, false), DEFAULT)
for _, number in ipairs({ 76, 88, 128, 255, -1, 1.5, "1" }) do eq(shown(number, nil, false), DEFAULT, "armor " .. tostring(number)) end
eq(shown(80, 3, false, 9), DEFAULT, "nor does anything go with it")
eq(shown(nil, 3, false, 9), DEFAULT)

-- Not known: never dressed, no such seat, a call that could not be made.
do
    local s = looks({ [0] = { 1, nil, false }, [1] = { n = 0 }, [2] = { n = 1 } })
    eq(text(s.looks.of(0)), "mkiv_001 mkiv_001 mkiv_001 -")
    for _, player in ipairs({ 1, 2, 9, 16, -1, "0" }) do eq(s.looks.of(player), nil, "seat " .. tostring(player)) end
    eq(s.looks.of(nil), nil) eq(#s.log, 0)
    eq(s.loaded, 2, "each export is asked for once")
end

-- A set, a color of one, one in one piece, and a variant without a number.
eq(shown(13, nil, false), "ship_003 Ship_003 Ship_003 -")
eq(shown(51, nil, false), "- MKV_Red_001 MKV_Red_001 -")
eq(shown(0, nil, false), "og_001 og_001 - -")
eq(shown(69, nil, false), "og_001 Classic_Red_001 - -")
eq(shown(119, nil, false), "stone_001 stone_001 stone_001 -")
eq(shown(126, nil, false), "mkiv_001 mkiv_001 mkiv_001 -", "127 - n is variant n of the model")

-- Another set's helmet, whether or not the match shows it (in a team game it
-- does not); and none on or from what is in one piece.
eq(shown(1, 13, true), "mkiv_001 mkiv_001 Ship_003 -")
eq(shown(1, 13, false), "mkiv_001 mkiv_001 Ship_003 -", "chosen, and not shown")
eq(shown(51, 119, true), "- MKV_Red_001 stone_001 -") eq(shown(127, 1, true), "default default mkiv_001 -")
eq(shown(1, 127, true), "mkiv_001 mkiv_001 default -") eq(shown(1, 1, false), "mkiv_001 mkiv_001 mkiv_001 -")
for _, donor in ipairs({ 0, 69, 122, 125, 80, 200 }) do eq(shown(1, donor, false), "mkiv_001 mkiv_001 mkiv_001 -", "a helmet from " .. donor) end
eq(shown(0, 1, false), "og_001 og_001 - -") eq(shown(69, 1, false), "og_001 Classic_Red_001 - -")
eq(shown(126, 13, false), "mkiv_001 mkiv_001 mkiv_001 -", "the match refuses it too")

-- A color of the player's own; black is one.
eq(shown(51, nil, false, 0x1fffff), "- MKV_Red_001 MKV_Red_001 2097151") eq(shown(51, 1, false, 0), "- MKV_Red_001 mkiv_001 0")

-- The key tells two looks apart, and only those.
do
    local seats = { [0] = { nil, nil, false }, [1] = { 127, nil, false }, [2] = { 1, nil, false }, [3] = { 126, nil, false }, [4] = { 1, 13, true },
        [5] = { 1, 13, false }, [6] = { 51, nil, false }, [7] = { 51, nil, false, paint = 0 }, [8] = { 51, nil, false, paint = 7 }, [9] = { 0, nil, false } }
    local s, byKey, byText, count = looks(seats).looks, {}, {}, 0
    for player = 0, 9 do
        local look = s.of(player)
        eq(type(look.key), "string") eq(byKey[look.key] or text(look), text(look)) eq(byText[text(look)] or look.key, look.key)
        if not byKey[look.key] then count = count + 1 end
        byKey[look.key], byText[text(look)] = text(look), look.key
    end
    eq(count, 7) eq(s.of(0).key, s.default.key)
end

-- An older DLL, none, or no numbers: never an error, and said once.
do
    local s = looks({ [0] = { 1, 13, true, paint = 5 } }, { without = { mjolnir_paint_get = true } })
    eq(text(s.looks.of(0)), "mkiv_001 mkiv_001 Ship_003 -", "from before there were colors") s.looks.of(0)
    eq(#s.log, 1) ok(s.log[1]:find("mjolnir_paint_get", 1, true)) eq(s.loaded, 2)
    for _, o in ipairs({ { without = { mjolnir_helmet_get = true } }, { noLoadlib = true } }) do
        s = looks({ [0] = { 1, nil, false } }, o)
        eq(s.looks.of(0), nil) eq(s.looks.of(1), nil) eq(#s.log, 1) ok(s.log[1]:find("mjolnir_helmet_get", 1, true))
        eq(text(s.looks.default), DEFAULT)
    end
    s = looks({ [0] = { 1, nil, false } }, { broken = true }) eq(s.looks.of(0), nil)
    for _, o in ipairs({ { noNumbers = true }, { numbers = "cannot open armor_parts.lua" }, { numbers = {} } }) do
        s = looks({ [0] = { 1, 2, true } }, o)
        eq(s.looks.default, nil) eq(s.looks.of(0), nil)
    end
    s = looks({ [0] = { 80, nil, false } }) s.looks.of(0) s.looks.of(0) eq(#s.log, 1, "one line for a number it does not know")
    eq(Looks.new({}).of(0), nil, "nothing given at all")
end

-- The table is made from the game, and nobody has the game here: it has to
-- agree with what is made from the same data for the DLL and the Armory.
do
    local mask, extras = dofile("mods/MJOLNIRLevelLoader/Scripts/helmet_mask.lua"), dofile(F.SCRIPTS .. "extras.lua")[F.ARMOR]
    local function allowed(n)
        local digit = tonumber(mask:sub(#mask - n // 4, #mask - n // 4), 16)
        return digit ~= nil and digit >> n % 4 & 1 == 1
    end
    local count = 0
    for n = 0, 127 do
        local row = NUMBERS[n]
        eq(row ~= nil and row.mixes == true, allowed(n), "armor " .. n .. " and the helmet mask")
        if row then count = count + 1 end
        if row and row.mixes then ok(row.head, "a helmet to give") end
    end
    eq(count, 76 + 39, "every selection, and every variant of the model")
    for n = 0, 75 do ok(NUMBERS[n], "selection " .. n) end
    eq(NUMBERS.default, extras.default)
    for _, extra in ipairs(extras) do
        local row = NUMBERS[extra.code]
        eq(row.variant, extra.variant) eq(row.body, extra.chest) eq(row.head, extra.helmet)
    end
end

-- Every number, on a figure with the parts the game's has: after any other,
-- and with a helmet from another set where it takes one.
do
    local headless, g = {}, F.game()
    for _, name in ipairs(PARTS.body) do headless[name:lower()] = true end
    for _, name in ipairs(PARTS.head) do headless[name:lower()] = nil end
    local function upper(names) local out = {} for i, n in ipairs(names) do out[i] = n:upper() end return out end
    -- A name's letters are written as the running game first met them.
    for _, parts in ipairs({ PARTS, { body = upper(PARTS.body), head = upper(PARTS.head) } }) do
        local model = F.model(parts.body, parts.head, headless)
        local actor = F.object("figure", { GetComponentByClass = function() return model.component end,
            K2_GetComponentsByClass = function() return model.meshes() end })
        g.objects["/Script/BlamSynchronization.BlamMeshCustomizationComponent"] = F.object("customization")
        g.objects["/Script/Engine.MeshComponent"] = F.object("mesh component class")
        model.spawned() g.run()
        local wardrobe = dofile(HUD .. "wardrobe.lua").new(dofile(F.SCRIPTS .. "engine.lua"), actor)
        local dressed = 0
        local function dress(body, donor)
            local look = looks({ [0] = { body, donor, false } }).looks.of(0)
            local before = #model.calls
            eq(wardrobe.wear(look), true, "the model has " .. text(look))
            g.run(12)
            eq(wardrobe.busy(), false, text(look)) eq(#g.after, 0, "nothing waited for in vain: " .. text(look))
            eq(model.worn.body, look.body:lower()) eq(model.worn.head, look.head and look.head:lower())
            ok(#model.calls - before <= 3, "at most the variant, the body and the helmet")
            dressed = dressed + 1
        end
        for n = 0, 127 do
            if NUMBERS[n] then
                dress(n)
                dress(n, 119) dress(n)
                dress((n * 37 + 11) % 76)
            end
        end
        eq(dressed, 115 * 4)
    end
end
F.done("spartan looks")
