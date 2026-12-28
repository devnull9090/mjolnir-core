-- mods/MJOLNIRArmory/Scripts/catalog.lua: the game's customization tables,
-- read in the forms the engine prints them.
local F = dofile("tools/tests/test_armory_fakes.lua")
local Catalog = dofile(F.SCRIPTS .. "catalog.lua")
local eq, ok = F.eq, F.ok
local A, R = F.ARMOR .. ".", "Blam.Customization.AssaultRifle."

-- Column forms.
eq(Catalog.parseTag('(TagName="A.B")'), "A.B") eq(Catalog.parseTag("A.B"), "A.B")
eq(Catalog.parseTag('(TagName="None")'), "") eq(Catalog.parseTag("None"), "") eq(Catalog.parseTag('(TagName="")'), "")
eq(Catalog.parseTag("(Something=3)"), nil, "an unknown form is no answer") eq(Catalog.parseTag(nil), nil)
local area = Catalog.parseFields('(Helmet="mkv_black",LeftShoulder="None",Chest=mkv_red,Wrist=None)')
eq(area.Helmet, "mkv_black") eq(area.Chest, "mkv_red") eq(area.LeftShoulder, nil) eq(area.Wrist, nil)
local ink = Catalog.parseColor("(R=0.5,G=0.25,B=-0.0,A=1)")
eq(ink.R, .5) eq(ink.G, .25) eq(Catalog.parseColor("red"), nil)
eq(Catalog.parsePath("Texture2D'/Game/UI/T_A.T_A'"), "/Game/UI/T_A.T_A") eq(Catalog.parsePath("/Game/UI/T_A"), "/Game/UI/T_A.T_A")
eq(Catalog.parsePath("None"), nil)
local id = "player_model_customization-player_model"
eq(Catalog.parsePath("/Game/Tags/globals/" .. id .. "." .. id), "/Game/Tags/globals/" .. id .. "." .. id)
eq(Catalog.parseText('LOCTABLE("Menus", "a_b")').key, "a_b")
eq(Catalog.parseText('NSLOCTEXT("", "K", "It \\"works\\".")'), 'It "works".') eq(Catalog.parseText('INVTEXT("x")'), "x")
eq(Catalog.parseText("Plain"), "Plain") eq(Catalog.readable("Mkiv_001"), "MKIV 001")
eq(Catalog.readable("CañónAzul_Águila"), "CAÑÓN AZUL ÁGUILA")

local function read(options)
    local g = F.game()
    F.tables(g, options)
    if options and options.before then options.before(g) end
    local p = F.parts(g)
    return p.catalog, g, p
end

local c, g = read()
local steps = 0
repeat steps = steps + 1 until c.step()
ok(steps >= 7, "one table a step") ok(c.ready)
eq(c.step(), true, "read once")
eq(#c.objects, 3) eq(c.objects[1].tag, F.ARMOR, "armor first") eq(c.objects[2].name, "Assault Rifle") eq(c.objects[3].name, "Brute Plasma Rifle")
local black = c.item(A .. "mkv_black_001")
eq(black.tag, A .. "MKV_Black_001", "any case") eq(black.helmet, "mkv_black") eq(black.variant, nil)
eq(black.package, "Blam.CustomizationPackage.Black") eq(black.name, "Menus/MKV_Black_001") eq(black.text, 'It "works".')
eq(black.image, "/Game/UI/T_MKV_Black_001.T_MKV_Black_001")
eq(c.item(A .. "Default").package, "", "a base item has an empty package") eq(c.item(A .. "Nope"), nil) eq(c.item(nil), nil)

-- Colors stand under their set, in the game's order.
eq(#c.sets, 5, "colors are not sets of their own")
local stock = c.setOf(black)
eq(stock.item, c.item(A .. "Default")) eq(#stock.colors, 3)
eq(stock.colors[1].name, "Menus/stock") eq(stock.colors[2].item, black) eq(stock.colors[2].color.G, .25)
eq(#c.setOf(c.item(A .. "Mkiv_001")).colors, 0)

eq(c.default(F.ARMOR), c.item(A .. "Default"))
eq(c.default("Blam.Customization.BrutePlasmaRifle").tag, "Blam.Customization.BrutePlasmaRifle.Brute", "a table without a Default row")
eq(c.default("Blam.Customization.Nope"), nil)
eq(c.selection(c.item(A .. "Mkiv_001")), 1) eq(c.selection(nil), nil)

-- What can be half of a mix: a piece with a number and a head of its own.
eq(c.mixes(c.item(A .. "Mkiv_001")), true) eq(c.mixes(c.item(A .. "Default")), false, "a default has no number") eq(c.mixes(nil), false)
eq(c.mixes(c.item(A .. "Og_001")), true, "not known before a figure stood")
c.setHeads({ ["mkiv_001"] = "mkiv_001" })
eq(c.mixes(c.item(A .. "Og_001")), false) eq(c.mixes(c.item(A .. "Mkiv_001")), true)

-- Model parts.
local heads = { ["mkv_black_001"] = "mkv_black_001", ["mkiv_001"] = "Mkiv_001" }
eq(c.permutation(black, heads, "head"), "mkv_black_001", "a helmet selection's part")
eq(c.permutation(c.item(A .. "Mkiv_001"), heads, "head"), "Mkiv_001", "spelled as the model does")
eq(c.permutation(c.item(A .. "Og_001"), heads, "head"), nil)

-- Weapon meshes come from an optional file.
eq(c.meshes(c.item(R .. "Classic_001")), nil, "no file")
local parts = { skeletal = {} }
local c1 = read({ before = function(game) game.meshes = { schema_version = 1,
    objects = { ["Blam.Customization.AssaultRifle"] = { variants = { Classic_001 = parts } } } } end })
c1.load()
eq(c1.meshes(c1.item(R .. "Classic_001")), parts) eq(c1.meshes(c1.item(R .. "Default")), nil) eq(c1.meshes(black), nil)
local c2 = read({ before = function(game) game.meshes = { schema_version = 9, objects = {} } end })
c2.load() eq(c2.meshes(c2.item(R .. "Default")), nil, "another version is left alone")

-- Without the map, the same tables are found by name.
local c3 = read({ noMap = true })
ok(c3.load()) eq(#c3.objects, 3) eq(#c3.sets, 5)
-- A new row in the game's table is a new item, with no list of ours.
local c4 = read({ before = function(game)
    table.insert(game.assets["/Game/DataTables/DT_AssaultRifleCustomization.DT_AssaultRifleCustomization"].rows,
        F.row(R .. "Brandnew_001", "Blam.CustomizationPackage.New", "brandnew_001"))
end })
c4.load() ok(c4.item(R .. "Brandnew_001"))
-- An unreadable package column makes a table's items unavailable, not free.
local c5, _, p5 = read({ before = function(game)
    for _, row in ipairs(game.assets["/Game/DataTables/DT_AssaultRifleCustomization.DT_AssaultRifleCustomization"].rows) do
        row.PackageName = "(Changed=1)"
    end
end })
c5.load() eq(c5.item(R .. "Default").package, nil) eq(p5.ownership.owns(c5.item(R .. "Default")), false)
-- Nothing readable: not ready, and the next try starts over.
local c6, g6 = read({ before = function(game) game.kept, game.assets = game.assets, {} end })
eq(c6.load(), false) g6.assets = g6.kept eq(c6.load(), true) eq(#c6.objects, 3)
eq(g.pc.live, true)

-- What no table offers, and the numbers of our own: extras.lua.
do
    local h = F.game() F.tables(h)
    h.extras = { [F.ARMOR] = { default = 127, { variant = "stone_001", name = "Stone", code = 119, chest = "stone_001", helmet = "stone_001" },
        { variant = "Mkiv_001", name = "The game has it now", code = 118 } },
        ["Blam.Customization.AssaultRifle"] = { default = 127 }, ["Blam.Customization.Gone"] = { default = 127, { variant = "x", code = 126 } } }
    local c = F.parts(h).catalog c.load()
    local A2 = F.ARMOR .. "."
    local stone, stock, mkiv = c.item(A2 .. "stone_001"), c.item(A2 .. "Default"), c.item(A2 .. "Mkiv_001")
    F.eq(stone.name, "Stone") F.eq(stone.extra, true) F.eq(c.code(stone), 119) F.eq(c.selection(stone), nil) F.eq(c.definition(stone), 0)
    F.eq(c.code(stock), 127) F.eq(c.selection(stock), nil) F.eq(c.definition(stock), 0) F.eq(c.code(mkiv), 1) F.eq(mkiv.extra, nil, "a row of the game's own wins")
    F.eq(c.sets[#c.sets].item, stone, "listed last") F.eq(c.code(nil), nil)
    F.ok(c.mixes(stock)) F.ok(c.fits(stock, stone)) F.eq(c.definition(c.item("Blam.Customization.AssaultRifle.Default")), 1)
    -- Colors: the ones beside a set have a tint, the set itself not.
    local black, blue = c.item(A2 .. "MKV_Black_001"), c.item(A2 .. "MKV_Blue_001")
    F.eq(c.tinted(stock), false) F.eq(c.tinted(mkiv), false) F.eq(c.tinted(black), true) F.eq(c.tinted(nil), false)
    local function all() return true end
    F.eq(c.nearest(stock, { R = 0, G = 0, B = 1 }, all), blue) F.eq(c.nearest(blue, { R = 1, G = 0, B = 0 }, all), black)
    F.eq(c.nearest(stock, { R = 0, G = 0, B = 1 }, function(i) return i ~= blue end), black, "of those that can be worn") F.eq(c.nearest(mkiv, { R = 0, G = 0, B = 1 }, all), nil)
    -- Which helmets go on which set, and whose fault it is.
    c.setHeads({ default = "default", mkiv_001 = "mkiv_001" })
    local og = c.item(A2 .. "Og_001")
    F.eq(c.fits(mkiv, stock), true) F.eq(c.fits(og, og), true) F.eq(select(2, c.fits(og, mkiv)), "set") F.eq(select(2, c.fits(mkiv, og)), "helmet")
end
F.done("armory catalog")
