-- mods/MJOLNIRArmory/Scripts/armory_api.lua: the Armory for other mods'
-- scenes, with no screen open.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local A, R, P = F.ARMOR .. ".", "Blam.Customization.AssaultRifle.", "Blam.CustomizationPackage."

-- Loaded as from a Mods folder; the settings file lives in memory. Windows
-- separators in the mod's own paths are turned for other systems.
local disk = F.disk()
local realOpen, realDofile = io.open, dofile
local function open(path, mode)
    if path:find("mjolnir-settings", 1, true) then return disk.io.open(path, mode) end
    return realOpen(path:gsub("\\", "/"), mode)
end
local realRename, realRemove = os.rename, os.remove
io.open, os.rename, os.remove = open, disk.os.rename, disk.os.remove
_G.dofile = function(path) return realDofile((path:gsub("\\", "/"))) end
local g = F.game()
F.tables(g)
g.owned[P .. "Mkiv"] = true
local models = {}
local function actor(name)
    local m = F.model({ "default", "mkiv_001" }, { "default", "mkiv_001" })
    models[name] = m
    m.spawned()
    return F.object(name, { GetComponentByClass = function() return m.component end, K2_GetComponentsByClass = m.meshes })
end
g.objects["/Script/Engine.MeshComponent"] = F.object("MeshComponent")
g.objects["/Script/BlamSynchronization.BlamMeshCustomizationComponent"] = F.object("customization")

disk.files[".\\mjolnir-settings\\MJOLNIRArmory.looks.json"] = '{"schema_version":1,"looks":[{"name":"Águila de Martín","look":{"schema_version":1,"armor":{"set":"'
    .. A .. 'Mkiv_001","helmet":"' .. A .. 'Default"},"weapons":{"' .. R:sub(1, -2) .. '":"' .. R .. 'Classic_001"}}},'
    .. '{"name":"Locked","look":{"schema_version":1,"armor":{"set":"' .. A .. 'Ship_003"}}}]}'
local Api = dofile("./mods/MJOLNIRArmory/Scripts/armory_api.lua")
eq(Api.VERSION, 1)
local api = Api.new()
eq(#g.loads, 0, "nothing is read before it is asked for")

local looks = api.looks()
eq(#looks, 2) eq(looks[1].name, "Águila de Martín")
local look = assert(api.find("águila DE MARTÍN")) eq(api.find("nope"), nil)
local r = assert(api.resolve(look))
eq(r.set.tag, A .. "Mkiv_001") eq(r.helmet, nil) eq(#r.skipped, 2, "a helmet that needs the update, a skin that is locked")
eq(api.resolve({ schema_version = 1 }), nil) eq(api.resolve(nil), nil)
eq(api.parse('{"schema_version":1,"armor":{"set":"' .. A .. 'Default"}}').armor.set, A .. "Default") eq(api.parse("x"), nil)

local one, two = actor("one"), actor("two")
local yes, why, skipped = api.dress(one, look)
eq(yes, true, why) eq(#skipped, 2) eq(api.busy(one), true, "the parts are on their way") g.run() eq(api.busy(one), false) eq(api.busy(two), false) eq(api.busy(nil), false) eq(models.one.worn.body, "mkiv_001") eq(models.one.worn.head, "mkiv_001")
ok(api.dress(two, look)) g.run() eq(models.two.worn.body, "mkiv_001")
yes, why, skipped = api.dress(one, api.find("Locked"))
eq(yes, false) ok(why) eq(skipped[1].reason, "locked") g.run() eq(#models.one.calls, 1, "an unowned set dresses nobody")
-- What resolve() answers is not a look: items cannot be handed in.
eq(api.dress(one, { set = { tag = A .. "Ship_003", variant = "ship_003" }, weapons = {}, skipped = {} }), false) g.run() eq(#models.one.calls, 1)
one.live = false eq(api.dress(one, look), false) eq(api.dress(nil, look), false)

g.wear(A .. "Mkiv_001")
local worn = assert(api.worn())
eq(worn.set.tag, A .. "Mkiv_001") eq(worn.weapons[R:sub(1, -2)].tag, R .. "Default")
eq(#g.sets, 0, "nothing here equips") eq(g.saves, 0)
for name in pairs(api) do ok(not name:find("apply") and not name:find("equip") and not name:find("share"), name) end

io.open, os.rename, os.remove, _G.dofile = realOpen, realRename, realRemove, realDofile
F.done("armory api")
