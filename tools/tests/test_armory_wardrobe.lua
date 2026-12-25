-- wardrobe.lua, which MJOLNIRArmory and MJOLNIRHud both ship: parts by name on
-- the cinematic Spartan, one call at a time. test_armory_stage.lua has the
-- Armory's use of it, with the items of its catalog.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local PARTS = dofile("tools/tests/fixtures/spartan_parts.lua")

-- One file in two mods. Line endings are the checkout's.
local function read(path)
    local f = assert(io.open(path, "rb"))
    local text = f:read("*a"):gsub("\r\n", "\n")
    f:close()
    return text
end
eq(read("mods/MJOLNIRHud/Scripts/wardrobe.lua"), read(F.SCRIPTS .. "wardrobe.lua"), "the HUD's wardrobe.lua is the Armory's")

local Wardrobe = dofile("mods/MJOLNIRHud/Scripts/wardrobe.lua")

--- A figure of the game's parts, and what dresses it. `o` goes to the
--- wardrobe. With `o.new` the figure has only just been made, and its first
--- armor is still on its way.
local function figure(o)
    o = o or {}
    local g = F.game()
    local headless = {}
    for _, name in ipairs(PARTS.body) do headless[name:lower()] = true end
    for _, name in ipairs(PARTS.head) do headless[name:lower()] = nil end
    local model = F.model(PARTS.body, PARTS.head, headless)
    local actor = F.object("figure", { GetComponentByClass = function() return model.component end,
        K2_GetComponentsByClass = function() return model.meshes() end })
    g.objects["/Script/BlamSynchronization.BlamMeshCustomizationComponent"] = F.object("customization")
    g.objects["/Script/Engine.MeshComponent"] = F.object("mesh component class")
    -- Only what the file says it needs of its engine.
    local whole = dofile(F.SCRIPTS .. "engine.lua")
    local engine = setmetatable({}, { __index = function(_, k) error("the engine has to offer " .. tostring(k) .. " too") end })
    for _, name in ipairs({ "object", "valid", "str", "after" }) do engine[name] = whole[name] end
    model.spawned()
    if not o.new then g.run() end
    local w = Wardrobe.new(engine, actor, o)
    local f = { g = g, model = model, actor = actor, engine = engine, w = w }
    function f.wears(body, head, why)
        g.run()
        eq(w.busy(), false, why) eq(#g.after, 0, why)
        eq(model.worn.body, body:lower(), why) eq(model.worn.head, head and head:lower(), why)
    end
    function f.asked() return table.concat(model.calls, " ") end
    return f
end

-- The parts it knows of are the model's, however they are written.
do
    local f = figure()
    eq(f.w.body.ship_001, "Ship_001") eq(f.w.head.og_001, nil) eq(f.w.busy(), false) eq(f.asked(), "")
end

-- A set is one call: the variant brings its body and its helmet.
do
    local f = figure()
    eq(f.w.wear({ variant = "ship_003", body = "Ship_003", head = "ship_003" }), true)
    eq(f.w.busy(), true) eq(f.model.worn.body, "default", "on its way")
    f.wears("Ship_003", "Ship_003") eq(f.asked(), "ship_003")
    -- The same again asks for nothing, in any case.
    ok(f.w.wear({ variant = "Ship_003", body = "SHIP_003", head = "Ship_003" }))
    eq(f.w.busy(), false) eq(#f.g.after, 0) eq(f.asked(), "ship_003")
end

-- One call at a time: the helmet of another set waits for the variant's parts.
do
    local f = figure()
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "Ship_003" }))
    eq(f.asked(), "mkiv_001", "the variant alone") eq(#f.g.after, 2, "its parts, and one look for them")
    f.wears("mkiv_001", "Ship_003") eq(f.asked(), "mkiv_001 Head:Ship_003")
    -- Its own helmet again: the variant is on, so only the part is asked for.
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "mkiv_001" }))
    f.wears("mkiv_001", "mkiv_001") eq(f.asked(), "mkiv_001 Head:Ship_003 Head:mkiv_001")
end

-- A second wish while the first is on its way: no call until the parts are
-- there, and then only the last wish counts.
do
    local f = figure()
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "mkiv_001" }))
    ok(f.w.wear({ variant = "wolf_001", body = "wolf_001", head = "wolf_001" }))
    ok(f.w.wear({ body = "MKV_Red_001", head = "hunter_001" }))
    eq(f.asked(), "mkiv_001", "nothing drops the parts on their way")
    f.wears("MKV_Red_001", "hunter_001") eq(f.asked(), "mkiv_001 Body:MKV_Red_001 Head:hunter_001")
end

-- Body and helmet in one piece: the variant leaves the old helmet on, and it
-- is taken off. A color of it goes over the variant.
do
    local f = figure()
    ok(f.w.wear({ variant = "og_001", body = "og_001" }))
    f.wears("og_001", nil) eq(f.asked(), "og_001 Head:None")
    ok(f.w.wear({ variant = "og_001", body = "Classic_Red_001" }))
    f.wears("Classic_Red_001", nil) eq(f.asked(), "og_001 Head:None Body:Classic_Red_001")
    -- And to armor with a helmet again.
    ok(f.w.wear({ body = "MKV_Blue_001", head = "MKV_Blue_001" })) f.wears("MKV_Blue_001", "MKV_Blue_001")
    f = figure()
    ok(f.w.wear({ variant = "og_001", body = "Classic_Red_001" }))
    f.wears("Classic_Red_001", nil) eq(f.asked(), "og_001 Body:Classic_Red_001 Head:None")
end

-- A figure just made is putting on its first armor: a wish waits for that,
-- and its default variant is on, so asking for it would change nothing.
do
    local f = figure({ new = true })
    eq(f.w.busy(), true)
    ok(f.w.wear({ variant = "mech_001", body = "mech_001", head = "mech_001" })) eq(f.asked(), "", "not yet")
    f.wears("mech_001", "mech_001") eq(f.asked(), "mech_001")
    f = figure()
    ok(f.w.wear({ body = "MKV_Red_001", head = "MKV_Red_001" })) f.wears("MKV_Red_001", "MKV_Red_001")
    ok(f.w.wear({ variant = "default", body = "default", head = "default" })) f.wears("default", "default")
    eq(f.asked(), "Body:MKV_Red_001 Head:MKV_Red_001 Body:default Head:default")
    -- Asked for just what is on its way, it says when that is there.
    local landed = 0
    f = figure({ new = true, landed = function() landed = landed + 1 end })
    ok(f.w.wear({ variant = "default", body = "default", head = "default" })) eq(landed, 0)
    f.wears("default", "default") eq(landed, 1) eq(f.asked(), "")
end

-- A variant whose own parts are not the ones of its name says so.
do
    local f = figure()
    local odd = f.model.component.SetActiveVariant
    f.model.component.SetActiveVariant = function(self, name, o)
        return odd(self, name.s == "special" and F.name("wolf_001") or name, o)
    end
    ok(f.w.wear({ variant = "special", variantBody = "wolf_001", variantHead = "wolf_001", body = "wolf_001", head = "wolf_001" }))
    f.wears("wolf_001", "wolf_001") eq(#f.model.calls, 1)
end

-- What the model does not have is refused, and what is on its way still lands.
do
    local f = figure()
    ok(f.w.wear({ variant = "wolf_001", body = "wolf_001", head = "wolf_001" }))
    for _, bad in ipairs({ {}, { variant = "wolf_001" }, { body = "nowhere_001", head = "wolf_001" }, { body = "mkiv_001", head = "nowhere_001" },
        { variant = "og_001", body = "og_001", head = "og_001" }, { body = "Classic_Red_001" } }) do
        eq(f.w.wear(bad), false, tostring(bad.body) .. "/" .. tostring(bad.head))
    end
    f.wears("wolf_001", "wolf_001") eq(f.asked(), "wolf_001")
end

-- `landed` once for a change, and not for one that changes nothing. `finish`
-- gets every mesh when the parts are on, and the color goes on with them.
do
    local landed, finished, painted = 0, 0, {}
    local paint = { component = function(_, color) painted[#painted + 1] = tostring(color) end }
    local f = figure({ landed = function() landed = landed + 1 end, finish = function() finished = finished + 1 end, paint = paint })
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "wolf_001" }))
    f.w.color(0) eq(#painted, 0, "with the parts, not before them") eq(finished, 0)
    f.wears("mkiv_001", "wolf_001")
    eq(landed, 1, "two calls, one change") eq(finished, 3) eq(table.concat(painted, " "), "0 0 0", "black is a color")
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "wolf_001" })) f.g.run() eq(landed, 1)
    painted = {}
    f.w.color(nil) eq(table.concat(painted, " "), "nil nil nil", "the armor's own again")
    f.w.color(nil) eq(#painted, 3, "with none on there is none to take off")
    f.w.paint() eq(#painted, 3)
end
do  -- Without any of them.
    local f = figure()
    f.w.color(5) f.w.paint()
    ok(f.w.wear({ body = "MKV_Red_001", head = "MKV_Red_001" })) f.wears("MKV_Red_001", "MKV_Red_001")
end

-- Parts that never come are not waited for longer than three seconds or so,
-- and a figure taken away is left alone.
do
    local f = figure()
    f.model.component.SetActiveVariant = function() end
    ok(f.w.wear({ variant = "wolf_001", body = "wolf_001", head = "wolf_001" }))
    f.g.run(49) eq(f.w.busy(), true) f.g.run(1) eq(f.w.busy(), false) eq(#f.g.after, 0)
    f = figure({ landed = function() error("nobody is there") end })
    ok(f.w.wear({ variant = "mkiv_001", body = "mkiv_001", head = "wolf_001" }))
    f.actor.live = false
    f.g.run() eq(f.w.busy(), false) eq(f.asked(), "mkiv_001")
end

-- Without the component there is nothing to dress, and that is said.
do
    local f = figure()
    f.g.objects["/Script/BlamSynchronization.BlamMeshCustomizationComponent"] = nil
    -- Another engine: this one remembers what it has found.
    local fine, why = pcall(Wardrobe.new, dofile(F.SCRIPTS .. "engine.lua"), f.actor)
    eq(fine, false) ok(tostring(why):find("no customization component", 1, true), why)
end

-- The Armory's own, Stage.wardrobe: it has colors as looks have them, and
-- tells its catalog which heads the model has.
do
    local Paint = dofile("mods/MJOLNIRLevelLoader/Scripts/armor_paint.lua")
    local f, heads, painted = figure(), nil, nil
    local w = dofile(F.SCRIPTS .. "stage.lua").wardrobe(f.engine, f.actor, { setHeads = function(names) heads = names end }, nil,
        { pack = Paint.pack, component = function(_, color) painted = color end })
    eq(heads, w.head) eq(heads.ship_001, "Ship_001")
    w.color("#ff8000") ok(painted) eq(painted, Paint.pack("#ff8000")) w.color(nil) eq(painted, nil)
end

-- Any armor after any other, with the second chosen at any moment of the
-- first, ends on the second.
do
    local list = { { variant = "default", body = "default", head = "default" }, { variant = "mkiv_001", body = "mkiv_001", head = "mkiv_001" },
        { variant = "ship_010", body = "Ship_010", head = "wolf_001" }, { body = "MKV_Red_001", head = "MKV_Red_001" },
        { body = "spi_red_001", head = "mkiv_001" }, { variant = "og_001", body = "og_001" }, { variant = "og_001", body = "Classic_Tan_001" } }
    for a, first in ipairs(list) do
        for b, last in ipairs(list) do
            for moment = 0, 6 do
                local f = figure({ new = moment == 0 })
                f.w.wear(first) f.g.run(moment) f.w.wear(last)
                f.wears(last.body, last.head, a .. " then " .. b .. " after " .. moment)
            end
        end
    end
end
F.done("armory wardrobe")
