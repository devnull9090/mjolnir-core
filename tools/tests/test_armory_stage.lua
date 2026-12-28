-- mods/MJOLNIRArmory/Scripts/stage.lua: one figure, everything taken away
-- again, and a camera that draws only when something changed.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local A = F.ARMOR .. "."

local function make(options)
    options = options or {}
    local g = F.game()
    F.tables(g)
    g.actors, g.targets, g.captures, g.shown, g.body, g.head = {}, {}, 0, {}, nil, nil
    g.customizers = {}
    local function component(kind, extra)
        local c = F.object(kind, extra)
        return setmetatable(c, { __index = function(_, k)
            -- Every setter is accepted.
            if type(k) == "string" and (k:find("^Set") or k:find("^K2_")) then return function() end end
        end })
    end
    local classes = {}
    local function class(name) classes[name] = classes[name] or F.object(name) return classes[name] end
    local model = F.model({ "Default", "mkiv_001", "mkv_black_001", "og_001", "classic_red_001" }, { "Default", "mkiv_001", "MKV_Black_001" }, { og_001 = true })
    local customizer = model.component
    g.model = model
    function g.world.SpawnActor(_, cls)
        if options.failAt and #g.actors + 1 == options.failAt then return nil end
        local a = component("actor " .. cls.name)
        -- As the engine: UE4SS counts arguments, and what stands fixed in
        -- its place does not move until it is made movable.
        local fixed = cls.name == "StaticMeshActor" or cls.name == "SpotLight"
        local function mobility() fixed = false end
        local function one(...) assert(select("#", ...) == 1, "UFunction expected 2 parameters") end
        a.K2_SetActorLocationAndRotation = function(_, at, turned) if not fixed then a.at, a.turned = at, turned end end
        a.K2_GetActorRotation = function() return a.turned end
        a.K2_SetActorLocation = function(_, at) if not fixed then a.at = at end end
        a.K2_GetActorLocation = function() return a.at end
        a.StaticMeshComponent = component("static", { SetMobility = mobility, SetStaticMesh = function(_, ...) one(...) end,
            GetNumMaterials = function() return 1 end, GetMaterial = function() return g.resting end,
            SetVisibility = function(_, shown) a.hidden = not shown end, CreateDynamicMaterialInstance = function()
            return component("ink", { SetVectorParameterValue = function() end,
                SetScalarParameterValue = function(_, name, x) a.lit = a.lit or {} a.lit[name.s] = x end }) end })
        a.SkeletalMeshComponent = component("skeletal", { SetVisibility = function(_, shown) a.hidden = not shown end, GetMaterialIndex = function() return 0 end, GetNumMaterials = function() return 0 end })
        a.LightComponent = component("light", { SetMobility = mobility, SetLightingChannels = function(_, x, y, z) a.channels = { x, y, z } end })
        a.CaptureComponent2D = component("camera", { PostProcessSettings = {},
            ShowOnlyActorComponents = function(_, shown) g.shown[#g.shown + 1] = shown.name end,
            ClearShowOnlyComponents = function() g.shown = {} end, CaptureScene = function() g.captures = g.captures + 1 end,
            SetComponentTickInterval = function(self, s) self.every = s end })
        a.GetComponentByClass = function(_, ...)
            one(...)
            if cls.name ~= "rifle" then return customizer end
            local own = component("rifle customizer")
            own.SetActiveVariant = function(_, name) own.variant = name.s end
            g.customizers[a.name] = own
            return own
        end
        if cls.name == "figure" then model.spawned() end
        a.K2_GetComponentsByClass = function(_, ...)
            one(...)
            if cls.name == "figure" and not g.meshLate then return model.meshes() end
            return { F.ref(component("lead", { GetSkeletalMeshAsset = function() return not g.meshLate and F.object("mesh", { GetFName = function() return F.name("SK") end }) or nil end, GetNumMaterials = function() return 0 end, PlayAnimation = function() end })) }
        end
        a.AddComponentByClass = function() g.motor = component("motor", { SetTickableWhenPaused = function(self, yes) self.always = yes end }) return g.motor end
        a.GetActorBounds = function(_, _, o, e) o.Origin, e.BoxExtent = { X = a.at.X, Y = a.at.Y + 30, Z = a.at.Z + 4 }, a.turned and a.turned.Yaw % 180 == 135 and { X = 30, Y = 30, Z = 10 } or { X = 5, Y = 40, Z = 10 } end
        a.K2_DestroyActor = function(self) self.live = false end
        g.actors[#g.actors + 1] = a
        if cls.name == "camera" then g.camera = a end
        return a
    end
    local known = g.objects
    _G.StaticFindObject = function(path)
        if known[path] then return known[path] end
        local name = path:match("^/Script/Engine%.(%w+)$")
        if name then return class(name) end
    end
    known["/Script/BlamSynchronization.BlamMeshCustomizationComponent"] = class("customization")
    known["/Script/Engine.Default__KismetMathLibrary"] = F.object("math", { FindLookAtRotation = function() return {} end })
    known["/Script/Engine.Default__KismetRenderingLibrary"] = F.object("rendering", {
        CreateRenderTarget2D = function(_, _, w, h)
            local rt = F.object("target", { width = w, height = h })
            g.targets[#g.targets + 1] = rt
            return rt
        end,
        ReleaseRenderTarget2D = function(_, rt) rt.live = false end,
        ExportRenderTarget = function(_, _, rt, dir, file)
            if options.noExport then error("disk") end
            g.exported = { rt = rt, path = dir .. file }
        end,
    })
    for _, path in ipairs({ "/Engine/BasicShapes/Cube.Cube", "/Game/W/SK_A.SK_A", "/Game/W/SM_B.SM_B" }) do g.assets[path] = F.object(path) end
    if not options.noFigure then
        local figure = "/Game/Blueprints/Synchronization/Characters/Cinematics/BP_CINE_SpartansBipedActor.BP_CINE_SpartansBipedActor_C"
        g.assets[figure] = F.object("figure")
    end
    local rifle = "/Game/Blueprints/Synchronization/weapons/Cinematics/BP_CINE_AssaultRifleWeaponActor.BP_CINE_AssaultRifleWeaponActor_C"
    if options.rifle then g.assets[rifle] = F.object("rifle") end
    local p = F.parts(g)
    p.catalog.load()
    local Stage = dofile(F.SCRIPTS .. "stage.lua")
    local stage = Stage.new({ engine = p.engine, catalog = p.catalog, log = p.logger })
    function g.alive(list)
        local n = 0
        for _, o in ipairs(list) do if o.live then n = n + 1 end end
        return n
    end
    return stage, g, p.catalog, p
end

-- The rifle in hand wears the look's skin, and its own again without one.
do
    local held, h, catalog = make({ rifle = true })
    held.open()
    local gun = h.customizers["actor rifle"]
    ok(held.dress(catalog, catalog.item(A .. "Default"), nil, { ["Blam.Customization.AssaultRifle"] = { variant = "Og_001" } }))
    eq(gun.variant, "Og_001") h.run() eq(h.model.worn.body, "default", "the figure's own is apart from it")
    held.dress(catalog, catalog.item(A .. "Default")) eq(gun.variant, "Default")
    held.destroy()
end

-- Opening, twice.
local stage, g, cat = make({ rifle = true })
eq(stage.alive(), false) eq(stage.capture(), false, "nothing stands")
local rt = assert(stage.open())
eq(rt.width, 1920) ok(stage.alive())
local count = #g.actors
eq(stage.open(), rt, "one stage") eq(#g.actors, count)
local figures = 0
for _, a in ipairs(g.actors) do if a.name == "actor figure" then figures = figures + 1 end end
eq(figures, 1, "one figure") ok(g.model.awake, "in a paused game too")
for _, a in ipairs(g.actors) do ok(a.at ~= nil, a.name .. " stands where it was put") end

-- Dressing: a variant, a color's two parts, another set's helmet.
local lit = 0
for _, a in ipairs(g.actors) do if a.channels then lit = lit + 1 ok(a.channels[3] and not a.channels[1] and not a.channels[2], "a light apart from the map's") end end
ok(lit > 0)
local worn = g.model.worn
local function wears(body, head, why) g.run() eq(g.model.worn.body, body, why) eq(g.model.worn.head, head, why) end
ok(stage.dress(cat, cat.item(A .. "Mkiv_001"))) wears("mkiv_001", "mkiv_001")
ok(stage.dress(cat, cat.item(A .. "MKV_Black_001"))) wears("mkv_black_001", "mkv_black_001")
ok(stage.dress(cat, cat.item(A .. "MKV_Black_001"), cat.item(A .. "Mkiv_001"))) wears("mkv_black_001", "mkiv_001")
eq(stage.dress(cat, cat.item(A .. "Secret_001")), false, "a set the model does not have")
-- A color whose body and helmet are one piece: no head is left on it.
ok(stage.dress(cat, cat.item(A .. "Classic_Red_001"))) wears("classic_red_001", nil)
eq(stage.dress(cat, cat.item(A .. "Classic_Red_001"), cat.item(A .. "Mkiv_001")), false) wears("classic_red_001", nil)
-- A mix asked for on a figure still putting on its first armor, and back to
-- the set's own helmet; the same variant by name would change nothing.
stage.destroy() assert(stage.open())
ok(stage.dress(cat, cat.item(A .. "Mkiv_001"), cat.item(A .. "Default"))) wears("mkiv_001", "default", "a mix at once")
ok(stage.dress(cat, cat.item(A .. "Mkiv_001"))) wears("mkiv_001", "mkiv_001", "its own helmet again")
-- Quick browsing ends on the last choice, wherever the loads were.
for _, first in ipairs({ "Mkiv_001", "MKV_Black_001", "Classic_Red_001", "Default" }) do
    for _, last in ipairs({ "Mkiv_001", "MKV_Black_001", "Default" }) do
        for _, helmet in ipairs({ "Mkiv_001", "Default" }) do
            stage.dress(cat, cat.item(A .. first)) stage.dress(cat, cat.item(A .. last), cat.item(A .. helmet))
            wears(cat.permutation(cat.item(A .. last), { default = "default", mkiv_001 = "mkiv_001", mkv_black_001 = "mkv_black_001" }, "body"),
                helmet == "Mkiv_001" and "mkiv_001" or "default", first .. " then " .. last .. "/" .. helmet)
        end
    end
end
count = 0
for _, a in ipairs(g.actors) do if a.live then count = count + 1 end end
rt = stage.target()
eq(stage.hasHead(cat, cat.item(A .. "Mkiv_001")), true) eq(stage.hasHead(cat, cat.item(A .. "Og_001")), false)

-- One look per change and a few as its parts arrive, then none.
g.run() local before = g.captures
g.run() eq(g.captures, before, "still: no drawing")
stage.dress(cat, cat.item(A .. "Default"))
stage.dress(cat, cat.item(A .. "Mkiv_001"))
g.run() eq(g.captures, before + 8, "one each, the newer one's five looks, and one when it is on")
eq(#g.after, 0, "no timer left")

-- The camera runs every frame only while the figure turns.
local cam
for _, a in ipairs(g.actors) do if a.name == "actor SceneCapture2D" then cam = a.CaptureComponent2D end end
eq(cam.bCaptureEveryFrame, false)
ok(stage.spin(30)) eq(cam.bCaptureEveryFrame, true) eq(g.motor.RotationRate.Yaw, 30) ok(stage.spinning())
eq(stage.spin(30), false, "already so") eq(g.motor.always, true, "in a paused game too")
eq(cam.every, 0, "by hand: drawn with every frame") stage.spin(8) ok(cam.every > 0.02, "a slow turn is not") local motor = g.motor
stage.spin(0) eq(cam.bCaptureEveryFrame, false) eq(g.motor.RotationRate.Yaw, 0) eq(stage.spinning(), false)
stage.spin(8) eq(g.motor, motor, "one motor for the figure") stage.spin(0)

-- Zoom: there in a few steps, then nothing runs. A drag turns the figure and,
-- zoomed in, moves along it; it never leaves the figure.
local eye, body
for _, a in ipairs(g.actors) do
    if a.name == "actor SceneCapture2D" then eye = a elseif a.name == "actor figure" then body = a end
end
g.run() local far, facing = eye.at.X, body.turned.Yaw
ok(stage.drag(90, 0.5)) eq(body.turned.Yaw, facing + 90) eq(eye.at.Z, 60112, "up and down only when zoomed in") eq(cam.bCaptureEveryFrame, false)
ok(math.abs(body.at.X) < 0.01 and math.abs(body.at.Y) < 0.01, "about its own middle")
before = g.captures
stage.zoom(1) stage.zoom(5) eq(#g.after, 1, "one run of steps") g.run() eq(eye.at.X, 165) eq(eye.at.Z, 60176) eq(stage.zoomed(), 1)
ok(g.captures - before < 30, "a few steps") eq(#g.after, 0)
stage.drag(0, -10) eq(eye.at.Z, 60015, "the feet") stage.drag(0, 10) eq(eye.at.Z, 60195, "the head")
stage.dress(cat, cat.item(A .. "Mkiv_001")) g.run() eq(eye.at.X, 165, "a change of armor leaves the zoom")
stage.zoom(-1) g.run() eq(eye.at.X, far) eq(eye.at.Z, 60112) stage.zoom(1) g.run() eq(eye.at.Z, 60176, "in again, at the helmet")
stage.zoom(0) g.run() stage.spin(30) ok(stage.drag(-90, 0)) eq(stage.spinning(), false, "the hand stops the turn")

-- A weapon alone, and back to the figure.
eq(stage.weapon({}), false, "no meshes")
ok(stage.weapon({ skeletal = { { asset = "/Game/W/SK_A.SK_A", materials = {}, class = "/Game/X/BPC_TranslucentSkeletalMesh.C" } }, static = { { asset = "/Game/W/SM_B.SM_B", bone = "b" } } }))
eq(g.alive(g.actors), count + 2)
local gun = g.actors[#g.actors - 1]
eq(gun.hidden, true, "the camouflage shell is not drawn") eq(g.actors[#g.actors].hidden, nil)
eq(gun.at.Y, -30, "a weapon stands by its middle, not its grip") eq(gun.at.Z, 60000 + 100 - 4)
for _, name in ipairs(g.shown) do ok(name ~= "actor rifle" and name ~= "actor figure", "the figure's rifle is not in the weapon's picture") end
g.run() local away = eye.at.X stage.drag(45, 0) stage.zoom(1) g.run() ok(math.abs(eye.at.X - away / 2) < 0.01) stage.zoom(0) g.run()
eq(eye.at.X, away, "as far as before, however it is turned") stage.drag(-45, 0)
-- It turns about its middle, which is not its origin.
eq(stage.drag(180, 0.2), true) ok(math.abs(gun.at.Y - 30) < 0.01) ok(math.abs(gun.at.X) < 0.01) eq(gun.turned.Yaw, 270)
stage.spin(80)
ok(stage.dress(cat, cat.item(A .. "Default"))) eq(g.alive(g.actors), count, "the weapon is gone") eq(stage.spinning(), false)

-- A blade's material rests invisible: it is faded in. Others are left alone.
local function material(values)
    local list = {}
    for name, x in pairs(values) do list[#list + 1] = { ParameterInfo = { Name = F.name(name) }, ParameterValue = x } end
    return F.object("material", { ScalarParameterValues = list })
end
for _, case in ipairs({ { 0, 1 }, { 1, nil } }) do
    g.resting = material({ ["Final Opacity Mult"] = case[1], ["Energy Final Mult"] = 0, ["Refraction Bias"] = 0 })
    ok(stage.weapon({ static = { { asset = "/Game/W/SM_B.SM_B" } } }))
    local lit = g.actors[#g.actors].lit or {}
    eq(lit["Final Opacity Mult"], case[2]) eq(lit["Energy Final Mult"], case[2]) eq(lit["Refraction Bias"], nil)
end
g.resting = nil
ok(stage.dress(cat, cat.item(A .. "Default")))

-- A picture, at full size, on request; its target does not stay.
g.run()
local wrote
stage.picture("D\\", "a.png", function(yes) wrote = yes end)
eq(wrote, nil, "waits") eq(g.targets[#g.targets].width, 2560) eq(g.targets[#g.targets].height, 1440) eq(cam.TextureTarget, g.targets[#g.targets])
g.run()
eq(wrote, true) eq(g.exported.path, "D\\a.png") eq(g.exported.rt, g.targets[#g.targets]) eq(cam.TextureTarget, rt) eq(g.alive(g.targets), 1)
-- Called off, and another at once: the first one's end leaves the second alone.
wrote = nil
stage.picture("D\\", "x.png", function(yes) wrote = yes end) stage.dropPicture() eq(cam.TextureTarget, rt)
local second
stage.picture("D\\", "y.png", function(yes) second = yes end) local mine = g.targets[#g.targets] local seen
local export = cam.CaptureScene cam.CaptureScene = function(...) seen = seen or cam.TextureTarget return export(...) end
g.run() cam.CaptureScene = export
eq(wrote, false) eq(second, true) eq(seen, mine) eq(g.exported.path, "D\\y.png") eq(g.exported.rt, mine) eq(cam.TextureTarget, rt) eq(g.alive(g.targets), 1)
-- Closed while it waits.
stage.picture("D\\", "b.png", function(yes, why) wrote = why end)
stage.destroy()
g.run() eq(wrote, "The preview was closed.") eq(g.exported.path, "D\\y.png")
eq(g.alive(g.actors), 0, "every actor is taken away") eq(g.alive(g.targets), 0, "every target is freed")
stage.destroy() eq(stage.alive(), false)

-- As many pixels as the game's own picture, in the screen's shape.
for size, want in pairs({ [{ 3840, 2160 }] = 3840, [{ 5120, 1440 }] = 2560, [{ 1280, 1024 }] = 1280, [{ 7680, 4320 }] = 3840, [{ 640, 480 }] = 1280 }) do
    local s, h = make()
    h.objects["/Script/UMG.Default__WidgetLayoutLibrary"] = F.object("layout", { GetViewportSize = function() return { X = size[1], Y = size[2] } end })
    local made = s.open() eq(made.width, want) eq(made.height, want * 9 / 16) s.destroy()
end
stage, g, cat = make({ rifle = true })

-- Again after closing; then the world changes under it.
ok(stage.open()) stage.dress(cat, cat.item(A .. "Default"))
local old = g.world
g.world = F.object("World two", { SpawnActor = old.SpawnActor })
eq(stage.alive(), false) eq(stage.dress(cat, cat.item(A .. "Default")), false)
before = g.captures g.run() eq(g.captures, before, "no drawing in the world that went")
ok(stage.open()) eq(g.alive(g.targets), 1, "the old stage's target went")
stage.destroy()

-- Stopping half way leaves nothing, wherever it stops.
for at = 1, count do
    local s, h = make({ failAt = at })
    local view, why = s.open()
    if at < count then
        eq(view, nil, "fails at " .. at) ok(why) eq(h.alive(h.actors), 0, "left after " .. at) eq(h.alive(h.targets), 0)
    end
end
-- The body's mesh comes late: the pose and the rifle follow it.
do
    local s, h, c = make({ rifle = true })
    h.meshLate = true
    assert(s.open()) eq(#h.actors, count - 1, "no rifle yet")
    h.meshLate = false s.dress(c, c.item(A .. "Default")) h.run() eq(#h.actors, count)
end
local s2, g2 = make({ noFigure = true })
eq(s2.open(), nil) eq(g2.alive(g2.actors), 0) eq(g2.alive(g2.targets), 0)
local s3, g3, _, p3 = make({ noExport = true })
ok(s3.open(), "without the rifle")
local failed
s3.picture("D\\", "a.png", function(yes, why) failed = yes == false and why end)
g3.run() ok(failed) ok(#p3.log > 0) eq(g3.alive(g3.targets), 1)
-- A new figure has the default variant on, so asking for it changes nothing:
-- plain Mark V after a color, with nothing else between, is put on by parts.
do
    local fresh, g5, c5 = make()
    fresh.open() g5.run()
    ok(fresh.dress(c5, c5.item(A .. "MKV_Black_001"))) g5.run() eq(g5.model.worn.body, "mkv_black_001")
    ok(fresh.dress(c5, c5.item(A .. "Default"), c5.item(A .. "Mkiv_001"))) g5.run()
    eq(g5.model.worn.body, "default") eq(g5.model.worn.head, "mkiv_001")
end
-- A visor of bare mirror is made softer, whatever it is called; one with a
-- clear coat, or not quite all metal, is left as it is.
do
    local function instance(name, kind, values, parent)
        local list = {}
        for _, v in ipairs(values or {}) do
            list[#list + 1] = { ParameterInfo = { Name = F.name(v[1]), Association = 0, Index = v[2] }, ParameterValue = v[3] }
        end
        return F.object(name, { GetFName = function() return F.name(name) end, Parent = parent, ScalarParameterValues = list,
            GetClass = function() return F.object("class", { GetFName = function() return F.name(kind) end }) end })
    end
    local base = instance("base", "MaterialInstanceConstant", { { "Metallic", 2, 0.95 }, { "Roughness", 2, 0 }, { "Metallic", 5, 1 }, { "Roughness", 5, 0.05 },
        { "Clearcoat Roughness", 5, 1 }, { "Roughness", 3, 0.1 } }, instance("root", "Material"))
    local made
    local function softened(m)
        local set = {}
        made = 0
        local c = F.object("c", { GetNumMaterials = function() return 1 end, GetMaterial = function() return m end,
            CreateDynamicMaterialInstance = function(_, _, from) made = made + 1 m = instance("own", "MaterialInstanceDynamic", {}, from) m.SetScalarParameterValueByInfo = function(_, info, x)
                set[#set + 1] = info.Name.s .. info.Association .. info.Index .. "=" .. x end return m end })
        local soft = dofile(F.SCRIPTS .. "stage.lua").softener(dofile(F.SCRIPTS .. "engine.lua"))
        soft(c) soft(c)
        return table.concat(set, " ")
    end
    eq(softened(instance("Blue", "MaterialInstanceConstant", { { "Metallic", 3, 1 } }, base)), "Roughness03=0.65 Roughness03=0.65") eq(made, 1, "one instance")
    eq(softened(instance("Rough", "MaterialInstanceConstant", { { "Metallic", 3, 1 }, { "Roughness", 3, 0.6 } }, base)), "", "the nearest value counts") eq(made, 0)
    eq(softened(base), "")
end
do
    local previous = rawget(_G, "MJOLNIRLocale")
    _G.MJOLNIRLocale = dofile(F.SCRIPTS .. "Locale.lua").load("mods/MJOLNIRCore", "es-419")
    local failed, game = make({ noFigure = true })
    local image, reason = failed.open()
    eq(image, nil)
    eq(reason, "No se pudo crear la vista previa.")
    failed.picture("D\\", "none.png", function(_, message) reason = message end)
    eq(reason, "No hay una vista previa para capturar.")
    eq(game.alive(game.actors), 0)
    _G.MJOLNIRLocale = previous
end

F.done("armory stage")
