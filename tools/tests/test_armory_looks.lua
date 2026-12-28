-- mods/MJOLNIRArmory/Scripts/looks.lua: the look document (docs/armory.md)
-- and the file of saved looks.
local F = dofile("tools/tests/test_armory_fakes.lua")
local Looks, json = dofile(F.SCRIPTS .. "looks.lua"), dofile(F.SCRIPTS .. "json.lua")
local eq, ok = F.eq, F.ok
local A, R = "Blam.Customization.MasterChief", "Blam.Customization.AssaultRifle"

local function read(path) local f = assert(io.open(path, "rb")) local s = f:read("*a") f:close() return s end
eq(read(F.SCRIPTS .. "json.lua"), read("mods/MJOLNIRLobby/Scripts/json.lua"), "json.lua is the Lobby's")
eq(read(F.SCRIPTS .. "class_lifetime.lua"), read("mods/MJOLNIRLobby/Scripts/class_lifetime.lua"), "class_lifetime.lua is the Lobby's")

-- Names.
for _, good in ipairs({ A, A .. ".Mkiv_001" }) do ok(Looks.isTag(good), good) end
for _, bad in ipairs({ "", "Blam.Customization", "Blam.Customization.", A .. ".", A .. ".a.b", "/Game/X", A .. ".a b", A .. ".\n",
    "blam.customization.X", "xBlam.Customization.X", A .. "." .. ("x"):rep(97) }) do
    eq(Looks.isTag(bad), false, bad)
end
eq(Looks.isTag(5), false) eq(Looks.objectOf(A .. ".Mkiv_001"), A)

-- The document in the contract, and its canonical text.
local text = '{"schema_version":1,"armor":{"set":"' .. A .. '.Mkiv_001","helmet":"' .. A .. '.Ship_003"},"weapons":{"'
    .. R .. '":"' .. R .. '.Classic_001"}}'
local doc = assert(Looks.parse(text, json))
eq(Looks.text(doc), '{"armor":{"helmet":"' .. A .. '.Ship_003","set":"' .. A .. '.Mkiv_001"},"schema_version":1,"weapons":{"'
    .. R .. '":"' .. R .. '.Classic_001"}}', "sorted keys, no spaces")
local own = Looks.validate({ schema_version = 1, armor = { set = A .. ".Mkiv_001", helmet = A .. ".MKIV_001" } })
eq(own.armor.helmet, nil, "the set's own helmet is left out, any case")
doc.armor.set = "changed"
eq(own.armor.set, A .. ".Mkiv_001", "a copy")

local function refused(d, why) eq(Looks.validate(d), nil, why) end
refused(nil, "nil") refused("x", "text") refused({}, "no version") refused({ schema_version = 1 }, "empty")
refused({ schema_version = 2, armor = { set = A } }, "newer")
refused({ schema_version = 1, armor = { set = A }, path = "/Game" }, "unknown key")
refused({ schema_version = 1, armor = { set = A, color = 1 } }, "unknown armor key")
refused({ schema_version = 1, armor = {} }, "no set")
refused({ schema_version = 1, armor = json.null }, "null armor")
refused({ schema_version = 1, armor = { set = A, helmet = 3 } }, "helmet kind")
refused({ schema_version = 1, weapons = { [R] = A .. ".Mkiv_001" } }, "another weapon's skin")
refused({ schema_version = 1, weapons = { [R] = R } }, "no skin")
refused({ schema_version = 1, weapons = { [R] = R .. ".A", [R:gsub("Rifle", "rifle")] = (R:gsub("Rifle", "rifle")) .. ".A" } }, "twice")
refused({ schema_version = 1, weapons = { R .. ".A" } }, "a list")
refused({ schema_version = 1, weapons = {} }, "no weapons")
local many = { schema_version = 1, weapons = {} }
for i = 1, 24 do many.weapons["Blam.Customization.W" .. i] = "Blam.Customization.W" .. i .. ".S" end
ok(Looks.validate(many), "24 weapons")
many.weapons["Blam.Customization.W25"] = "Blam.Customization.W25.S"
refused(many, "25 weapons")
eq(Looks.parse(("x"):rep(9000), json), nil, "too long") eq(Looks.parse("{", json), nil, "not JSON")

eq(Looks.quote('a"\\\n\1é'), '"a\\"\\\\\\n\\u0001é"')
eq(json.decode(Looks.quote('a"\\\n\1é')), 'a"\\\n\1é', "read back")
eq(Looks.cleanName("  a\nb  "), "a b") eq(Looks.cleanName(" \t"), nil) eq(Looks.cleanName("\255"), nil)
eq(utf8.len(Looks.cleanName(("é"):rep(80))), 60, "cut at characters")
eq(Looks.cleanName("\nÁguila de Martín, déjà\t"), "Águila de Martín, déjà")
eq(Looks.cleanName("déjà vu", 4), "déjà", "a multibyte letter at the name limit")

-- The file.
local PATH = "s\\MJOLNIRArmory.looks.json"
local function store(d, extra)
    local logs = {}
    local s = Looks.store({ path = PATH, json = json, io = d.io, os = d.os, log = function(t) logs[#logs + 1] = t end,
        mkdir = extra and extra.mkdir })
    s.load()
    return s, logs
end
local function look(n) return { schema_version = 1, armor = { set = A .. ".S" .. n } } end
local d = F.disk()
local s = store(d)
eq(#s.list, 0)
local first = assert(s.add("One", look(1)))
assert(s.add("Two", look(2)))
eq(s.list[1].name, "Two", "newest first") eq(d.files[PATH .. ".tmp"], nil, "no temporary file left")
eq(store(d).list[2].name, "One", "read again")
local again, twice = s.add("One again", look(1))
eq(again, first, "the same pieces are one look") eq(twice, true) eq(#s.list, 2) eq(first.name, "One again")
eq(s.add("", look(3)), nil) eq(s.add("x", { schema_version = 1 }), nil)
ok(s.shared(first.id, "ABCDEFGH")) eq(store(d).list[2].code, "ABCDEFGH")
ok(s.remember(A .. ".A", A .. ".B")) eq(store(d).mix.helmet, A .. ".B", "the mix is kept")
ok(s.remember()) eq(store(d).mix, nil)
ok(s.lend({ [A] = { skin = A .. ".A", over = A .. ".B" } })) eq(store(d).lent[A].skin, A .. ".A") eq(store(d).lent[A].over, A .. ".B")
local written = d.files[PATH] d.files[PATH] = "same" ok(s.lend({ [A] = { skin = A .. ".A", over = A .. ".B" } })) eq(d.files[PATH], "same", "no change, no write") d.files[PATH] = written
ok(s.lend({})) eq(next(store(d).lent), nil)

-- Damage: the last good copy serves, and the damaged file is kept.
d.files[PATH] = '{"schema_version":1,"looks":[{"na'
local s2, logs = store(d)
eq(#s2.list, 2, "from the copy") eq(#logs, 1) ok(d.files[PATH .. ".bad"], "set aside")
assert(s2.add("Three", look(3)))
eq(#store(d).list, 3)
d.files[PATH] = '{"schema_version":1,"looks":[{"name":"ok","look":{"schema_version":1,"armor":{"set":"' .. A
    .. '"}}},{"name":"bad","look":{"schema_version":1}},7,null]}'
eq(#store(d).list, 1, "good looks survive a bad one")
d.files = { [PATH] = "garbage" }
eq(#store(d).list, 0, "nothing to save")

-- A newer version's file is not written.
d.files = { [PATH] = '{"schema_version":2,"looks":[]}' }
s = store(d)
eq(s.add("x", look(1)), nil) eq(d.files[PATH], '{"schema_version":2,"looks":[]}')

-- A failed write changes neither the list nor the file.
d = F.disk() s = store(d) assert(s.add("Keep", look(1)))
local before = d.files[PATH]
for _, fault in ipairs({ "full", "torn" }) do
    d[fault] = true
    eq(s.add("No", look(2)), nil, fault) eq(#s.list, 1) eq(d.files[PATH], before, fault .. " keeps the file")
    eq(s.remove(1), false) eq(#s.list, 1)
    d[fault] = nil
end
d.full = true
local s3 = store(d, { mkdir = function() d.full = nil end })
ok(s3.add("Folder", look(5)), "the folder is made when missing")
for i = #s3.list + 1, 100 do assert(s3.add("n" .. i, look(100 + i))) end
eq(s3.add("over", look(999)), nil, "100 at most")
ok(s3.remove(s3.list[1].id)) eq(#store(d).list, 99)

do  -- A color of the player's own.
    local L = dofile("mods/MJOLNIRArmory/Scripts/looks.lua")
    local function doc(c) return { schema_version = 1, armor = { set = "Blam.Customization.A.B", color = c } } end
    F.eq(L.text(assert(L.validate(doc("#12ab9f")))), '{"armor":{"color":"#12ab9f","set":"Blam.Customization.A.B"},"schema_version":1}')
    for _, bad in ipairs({ "#12AB9F", "12ab9f", "#12ab9", "#12ab9ff", "red", 5, true, "#12ab9f\n" }) do F.eq(L.validate(doc(bad)), nil, tostring(bad)) end
    local disk = F.disk()
    local json = dofile("mods/MJOLNIRArmory/Scripts/json.lua")
    local function store() return L.store({ path = "l.json", json = json, io = disk.io, os = disk.os }) end
    local s = store() F.ok(s.tint("Blam.Customization.A.B", "#010203")) F.ok(s.tint("Blam.Customization.A.B", "#010203"))
    s = store() s.load() F.eq(s.paint.color, "#010203") F.eq(s.paint.set, "Blam.Customization.A.B")
    F.ok(s.tint("Blam.Customization.A.B", nil)) s = store() s.load() F.eq(s.paint, nil)
end
F.done("armory looks")
