-- MJOLNIRHud's hill marker: lua5.4 tools/tests/test_hill_marker.lua
local Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua")

local function eq(got, want, what)
    if got ~= want then error(what .. ": got " .. tostring(got) .. ", want " .. tostring(want), 2) end
end

local hills = Hill.parse('{"modes": ["koth"], "koth_hills": [\n  [100.5, -200, 30, 800.0],\n  [1, 2, 3, 4]\n], "x": [[9, 9, 9, 9]]}')
eq(#hills, 2, "hills in the list")
eq(hills[1].x, 100.5, "first x")
eq(hills[2].r, 4, "second radius")
eq(#Hill.parse('{"modes": ["slayer"]}'), 0, "no hills")
eq(#Hill.parse(nil), 0, "no file")

local bounds = [=[{"koth_hills": [[100,200,300,600],[0,0,0,400]],
  "koth_bounds": [[1000,200,90,250,160],[0,0,0,250,0]],
  "race_flags": [[100,200,300,600],[0,0,0,400]]}]=]
local turned, round = table.unpack(Hill.parse(bounds))
eq(turned.hx, 1000, "box long axis")
eq(turned.hy, 200, "box short axis")
eq(round.hx, nil, "cylinder")
eq(Hill.parse(bounds, "race_flags")[1].hx, nil, "race stays circular")
eq(Hill.on(turned, { X = 100, Y = 1100, Z = 140 }), true, "inside the turned long edge")
eq(Hill.on(turned, { X = 500, Y = 200, Z = 300 }), false, "outside the short edge")
eq(Hill.on(turned, { X = 100, Y = 200, Z = -70 }), false, "head below the floor")
eq(Hill.on(turned, { X = 100, Y = 200, Z = 551 }), false, "over the ceiling")
eq(Hill.describe(turned, { X = 100, Y = 200, Z = 551 }, 0), "HILL BELOW", "height-aware marker")
local _, cornerMetres = Hill.bearing(turned, { X = 600, Y = 1600, Z = 300 }, 0)
eq(cornerMetres, 5, "distance to the nearest corner")
local edges = Hill.panels(turned)
eq(#edges <= 64, true, "box wall budget")
for i, edge in ipairs(edges) do
    local nextEdge = edges[i % #edges + 1]
    eq(math.abs(2 * edge.x - edge.cx - nextEdge.cx) < .001, true, "wall closes in X")
    eq(math.abs(2 * edge.y - edge.cy - nextEdge.cy) < .001, true, "wall closes in Y")
    local x, y = math.abs(edge.cx - 100), math.abs(edge.cy - 200)
    eq(math.abs(x - 200) < .001 or math.abs(y - 1000) < .001, true, "vertex on the boundary")
end

local hill = { x = 0, y = 0, z = 0, r = 500 }
eq(Hill.describe(hill, { X = -2500, Y = 0, Z = 0 }, 0, true), nil, "a marker on the screen says where it is")
eq(Hill.describe(hill, { X = 100, Y = 0, Z = 10 }, 0, true), "ON THE HILL", "but not that you are on it")
eq(Hill.describe(hill, { X = 100, Y = 0, Z = 900 }, 0, true), "HILL BELOW", "or under it")
eq(Hill.markerSpot({ x = 1, y = 2, z = 3, r = 4 }).z, 353, "the marker stands above the wall")
eq(Hill.describe(hill, { X = 100, Y = 0, Z = 10 }, 0), "ON THE HILL", "standing on it")
eq(Hill.describe(hill, { X = 100, Y = 0, Z = 900 }, 0), "HILL BELOW", "over it")
eq(Hill.describe(hill, { X = -2500, Y = 0, Z = 0 }, 0), "HILL 20 M AHEAD", "facing it")
eq(Hill.describe(hill, { X = -2500, Y = 0, Z = 0 }, 180), "HILL 20 M BEHIND", "back to it")
eq(Hill.describe(hill, { X = 0, Y = -2500, Z = 0 }, 0), "HILL 20 M RIGHT", "Unreal: +Y is to the right of +X")
eq(Hill.describe(hill, { X = 0, Y = 2500, Z = 0 }, 0), "HILL 20 M LEFT", "and -Y to the left")
eq(Hill.describe(hill, { X = -2500, Y = 0, Z = -1000 }, 0), "HILL 20 M AHEAD ABOVE", "a floor up")
local inside, metres, _, level = Hill.bearing(hill, { X = 120, Y = 0, Z = -900 }, 0)
eq(inside, true, "under the hill, inside its circle")
eq(metres, 0, "is no distance from its edge, never a negative one")
eq(level, " ABOVE", "and it is above")

-- The locale can change when a match starts, after these modules load.
-- Distance and contested state stay independent of the displayed text.
do
    local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return "es-MX" end)
    local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
    env._G = env
    local function hud(module)
        return assert(loadfile("mods/MJOLNIRHud/Scripts/" .. module .. ".lua", "t", env))()
    end
    local hillsEs, raceEs, wayEs, softEs = hud("hill"), hud("race"), hud("waypoint"), hud("soft_kill")
    local here, near = { X = 0, Y = 0, Z = 0 }, { X = 0, Y = -2500, Z = -900 }
    eq(hillsEs.describe(hill, here, 0), "ON THE HILL", "before detection")
    locale.refresh()
    eq(hillsEs.describe(hill, here, 0), "EN LA COLINA", "inside")
    eq(hillsEs.describe(hill, here, 0, true, "contested"), "COLINA EN DISPUTA", "contested")
    eq(hillsEs.describe(hill, near, 0), "COLINA A 20 M DERECHA ARRIBA", "directions")
    local on, dist, way, height = hillsEs.bearing(hill, near, 0)
    eq(wayEs.label(dist, height), "20 M ARRIBA", "elevation")
    eq(raceEs.flagLine(1, 3, false, on, dist, way, height), "BANDERA 2 DE 3, A 20 M DERECHA ARRIBA", "race")
    eq(raceEs.flagLine(1, 3, true, true, 0, way, ""), "BANDERA AQUÍ", "rally")
    eq(raceEs.lapLine(0, 3), "VUELTA 1 DE 3", "lap")
    eq(softEs.format(2.5), "VUELVE AL CAMPO DE BATALLA  2.5", "out-of-bounds timer")
end

local panels = Hill.panels({ x = 100, y = 200, z = 0, r = 800 })
eq(#panels, 34, "a panel about every 150 cm")
eq(math.floor(math.sqrt((panels[1].x - 100) ^ 2 + (panels[1].y - 200) ^ 2) + 0.5), 800, "on the circle")
eq(#Hill.panels({ x = 0, y = 0, z = 0, r = 100 }), 16, "a small hill stays round")
eq(#Hill.panels({ x = 0, y = 0, z = 0, r = 7800 }), 64, "the widest hill stays cheap")

eq(Hill.smooth({ 3, 0, 0, 0 })[2], 1, "smoothing averages neighbours")
eq(Hill.smooth({ 3, 0, 0, 0 })[4], 1, "and the ring closes")

local function at(x, z) return { X = x, Y = 0, Z = z or 0 } end
eq(Hill.holder(hill, {}), "empty", "nobody")
eq(Hill.holder(hill, { { at = at(900) } }), "empty", "outside")
eq(Hill.holder(hill, { { at = at(0, 900) } }), "empty", "a floor up")
eq(Hill.holder(hill, { { at = at(0), me = true } }), "you", "alone on it")
eq(Hill.holder(hill, { { at = at(0) }, { at = at(900), me = true } }), "other", "someone else")
eq(Hill.holder(hill, { { at = at(0) }, { at = at(100), me = true } }), "contested", "two in free for all")
eq(Hill.holder(hill, { { at = at(0), team = "Red" }, { at = at(100), team = "Red" } }), "Red", "one team")
eq(Hill.holder(hill, { { at = at(0), team = "Red" }, { at = at(100), team = "Blue" } }), "contested", "two teams")

local marker = Hill.new(function() return '"koth_hills": [[0,0,0,1],[5,5,5,1]]' end)
eq(marker.start("ABC"), 2, "start")
marker.moved(1)
eq(marker.live, 2, "second hill")
marker.moved(9)
eq(marker.live, 2, "a place past the list changes nothing")

-- Exercise the UE bridge boundary: pooled meshes must keep distinct wall and
-- beacon materials, including after a MID expires or an older pack is loaded.
local FIELD = "/Game/MJOLNIR/KOTH/M_KOTH_Field.M_KOTH_Field"
local BEACON = "/Game/MJOLNIR/KOTH/M_KOTH_Beacon.M_KOTH_Beacon"
local PLASMA = "/Game/MJOLNIR/CETrial/M_CE_Plasma.M_CE_Plasma"
local PLANE = "/Engine/BasicShapes/Plane.Plane"
local CYLINDER = "/Engine/BasicShapes/Cylinder.Cylinder"
local function object(fields)
    local o = fields or {}
    o.valid = true
    function o:IsValid() return self.valid end
    return o
end
local function noop() end
-- hill.lua keeps the libraries it finds and finds them again only once a kept
-- handle is no longer valid, so each scene's libraries end with the scene.
local libraries = {}
local function scene(available, failCreate)
    for _, library in ipairs(libraries) do library.valid = false end
    local s = { actors = {}, mids = {}, loads = 0, available = available }
    local system = object()
    function system:MakeSoftObjectPath(path) return path end
    function system:Conv_SoftObjPathToSoftObjRef(path) return path end
    function system:LoadAsset_Blocking(path)
        s.loads = s.loads + 1
        if available[path] then return object({ path = path }) end
    end
    function system:LineTraceSingle() end
    local materials = object()
    function materials:CreateDynamicMaterialInstance(_, master)
        if failCreate and failCreate[master.path] then return end
        local mid = object({ master = master.path, params = {} })
        function mid:SetVectorParameterValue(name, value) self.params[name] = value end
        s.mids[#s.mids + 1] = mid
        return mid
    end
    local widgets = object()
    function widgets:Create()
        local w = object({ WidgetTree = {} })
        w.AddToViewport, w.SetAnchorsInViewport, w.SetAlignmentInViewport = noop, noop, noop
        function w:SetVisibility(value) self.visibility = value end
        return w
    end
    local math_ = object({ MakeRotFromZX = function(_, z, x) return { z = z, x = x } end })
    local classes = {}
    libraries = { system, materials, widgets, math_ }
    _G.FName, _G.FText = function(x) return x end, function(x) return x end
    s.finds = 0
    _G.StaticFindObject = function(path)
        s.finds = s.finds + 1
        if path == "/Script/Engine.Default__KismetSystemLibrary" then return system end
        if path == "/Script/Engine.Default__KismetMaterialLibrary" then return materials end
        if path == "/Script/UMG.Default__WidgetBlueprintLibrary" then return widgets end
        if path == "/Script/Engine.Default__KismetMathLibrary" then return math_ end
        if not classes[path] then
            classes[path] = object({ path = path })
            libraries[#libraries + 1] = classes[path]
        end
        return classes[path]
    end
    _G.StaticConstructObject = function()
        local t = object()
        t.SetColorAndOpacity, t.SetShadowOffset, t.SetShadowColorAndOpacity = noop, noop, noop
        function t:SetJustification(mode) self.justification = mode end
        function t:SetText(value) self.text = value end
        return t
    end
    s.world = object()
    function s.world:SpawnActor()
        local comp = object()
        function comp:SetStaticMesh(mesh) self.mesh = mesh end
        function comp:SetCollisionEnabled(value) self.collision = value end
        function comp:SetCastShadow(value) self.shadows = value end
        function comp:SetMaterial(_, mid) self.material = mid end
        local actor = object({ StaticMeshComponent = comp })
        function actor:K2_SetActorLocation(value) self.location = value end
        function actor:K2_SetActorRotation(value) self.rotation = value end
        function actor:SetActorScale3D(value) self.scale = value end
        function actor:SetActorHiddenInGame(value) self.hidden = value end
        s.actors[#s.actors + 1] = actor
        return actor
    end
    local pawn = object()
    function pawn:K2_GetActorLocation() return { X = 0, Y = 0, Z = 0 } end
    s.pc = object({ Pawn = pawn })
    function s.pc:GetWorld() return s.world end
    function s.pc:GetControlRotation() return { Yaw = 0 } end
    s.marker = Hill.new(function() return '"koth_hills": [[0,0,0,500],[2000,3000,400,200]]' end)
    s.marker.start("ABC")
    return s
end
local function contested()
    return { { at = at(0), me = true }, { at = at(100) } }
end

local s = scene({ [FIELD] = true, [BEACON] = true, [PLANE] = true, [CYLINDER] = true })
local m = s.marker
m.tick(0, s.pc, false, contested)
eq(m.holographic, true, "dedicated materials selected")
eq(m.mid.master, FIELD, "boundary master")
eq(m.beaconMid.master, BEACON, "beacon master")
assert(m.mid ~= m.beaconMid, "the beacon has its own instance")
eq(m.parts[1].StaticMeshComponent.material, m.mid, "boundary binds its material")
eq(m.beacon.StaticMeshComponent.material, m.beaconMid, "beacon binds its material")
eq(m.anchor.StaticMeshComponent.material, m.beaconMid, "anchor shares beacon material")
eq(m.anchor.location.Z, 5, "anchor sits just above the ground")
eq(m.anchor.rotation.Pitch, 0, "anchor stays horizontal")
eq(m.anchor.StaticMeshComponent.collision, 0, "anchor never blocks gameplay")
eq(#s.actors, #m.parts + 2, "one beacon and one anchor accompany the boundary")
eq(m.mid.params.FieldState.R, 1, "contested reaches boundary shader")
eq(m.beaconMid.params.FieldState.R, 1, "contested reaches beacon shader")
eq(m.mid.params.PlasmaBrightness, nil, "dedicated shader owns its animated brightness")
eq(m.text.text, "HILL CONTESTED", "HUD remains consistent with contested state")
eq(m.text.justification, 1, "the text stays centered when the objective changes width")
eq(m.parts[1].StaticMeshComponent.collision, 0, "boundary never blocks gameplay")
local actorsBefore = #s.actors
local oldField, oldBeacon = m.mid, m.beaconMid
oldBeacon.valid = false
m.tick(1, s.pc, false, contested)
eq(#s.actors, actorsBefore, "recreating materials keeps pooled actors")
assert(m.mid ~= oldField and m.beaconMid ~= oldBeacon, "expired pair is recreated")
for _, actor in ipairs(m.parts) do
    eq(actor.StaticMeshComponent.material, m.mid, "every pooled boundary is rebound")
end
eq(m.beacon.StaticMeshComponent.material, m.beaconMid, "pooled beacon is rebound")
eq(m.anchor.StaticMeshComponent.material, m.beaconMid, "pooled anchor is rebound")
local oldAnchor = m.anchor
oldAnchor.valid = false
m.tick(1.25, s.pc, false, contested)
assert(m.anchor ~= oldAnchor, "an expired anchor is replaced without waiting for a hill move")
eq(#s.actors, actorsBefore + 1, "replacing the anchor leaves the other pooled actors intact")
actorsBefore = #s.actors
local findsBefore = s.finds
m.moved(1)
m.tick(2, s.pc, false)
eq(#s.actors, actorsBefore, "moving to a smaller hill reuses geometry")
-- Two lookups a panel made each move a 30-130 ms poll in a match.
eq(s.finds, findsBefore, "a hill move finds no library again")
eq(m.mid.params.FieldCenter.R, 2000, "field center moves")
eq(m.beaconMid.params.FieldCenter.B, 400, "beacon center moves")
eq(m.mid.params.FieldCenter.A, 200, "radius follows the active hill")
eq(m.anchor.location.X, 2000, "anchor follows the active hill")
eq(m.anchor.location.Z, 405, "anchor follows the active hill ground height")
eq(m.mid.params.FieldState.R, 0, "new empty hill clears contested state")
eq(m.parts[#m.parts].hidden, true, "surplus boundary panels are hidden")
m.tick(3, s.pc, true)
eq(m.beacon.hidden, true, "hidden HUD hides beacon")
eq(m.anchor.hidden, true, "hidden HUD hides anchor")
m.tick(4, s.pc, false)
eq(m.beacon.hidden, false, "unhiding restores pooled beacon")
eq(m.anchor.hidden, false, "unhiding restores pooled anchor")
eq(#s.actors, actorsBefore, "unhiding does not duplicate actors")

-- Partial installs and MID creation failures use a complete fallback pair.
for _, fail in ipairs({ "missing", "instance" }) do
    local available = { [FIELD] = true, [BEACON] = fail ~= "missing", [PLASMA] = true,
                        [PLANE] = true, [CYLINDER] = true }
    s = scene(available, fail == "instance" and { [BEACON] = true } or nil)
    m = s.marker
    m.tick(0, s.pc, false, contested)
    eq(m.holographic, false, fail .. ": old runtime fallback")
    eq(m.mid.master, PLASMA, fail .. ": boundary uses CE fallback")
    eq(m.beaconMid.master, PLASMA, fail .. ": beacon uses CE fallback")
    assert(m.mid ~= m.beaconMid, fail .. ": fallback instances are independent")
    eq(m.anchor, nil, "fallback does not expose a square plasma anchor")
    assert(m.mid.params.PlasmaBrightness.R < m.beaconMid.params.PlasmaBrightness.R,
           "fallback boundary is quieter than the beacon")
    local values = {}
    for tick = 1, 8 do
        m.tick(tick * 0.25, s.pc, false, contested)
        local brightness = m.mid.params.PlasmaBrightness.R
        assert(brightness > 0.3 and brightness < 0.6, "contested fallback remains restrained")
        values[string.format("%.4f", brightness)] = true
    end
    local count = 0
    for _ in pairs(values) do count = count + 1 end
    assert(count > 2, "fallback pulse has intermediate values, not a two-state flash")
end

s = scene({ [PLANE] = true, [CYLINDER] = true })
m = s.marker
m.tick(0, s.pc, false)
eq(#s.actors, 0, "missing materials skip geometry")
eq(m.text.text, "ON THE HILL", "missing materials retain HUD guidance")
local loadsBefore = s.loads
m.tick(1, s.pc, false)
eq(s.loads, loadsBefore, "missing assets are not reloaded every update")
s.available[FIELD], s.available[BEACON] = true, true
m.tick(3.5, s.pc, false)
eq(m.holographic, true, "a later available runtime recovers")
assert(#s.actors > 0, "retry draws recovered geometry")
s.pc.valid = false
m.tick(4, s.pc, false)
eq(m.beacon.hidden, true, "invalid controller safely hides the marker")
eq(m.anchor.hidden, true, "invalid controller safely hides the anchor")
s.pc.valid = true
m.tick(4.5, s.pc, false)
s.world.valid = false
m.tick(5, s.pc, false)
eq(m.beacon.hidden, true, "invalid world safely hides the marker")
eq(m.anchor.hidden, true, "invalid world safely hides the anchor")
eq(m.widget.visibility, 1, "invalid world keeps the HUD hidden")

-- A team game: teammates share the hill, and a fixed hill never moves.
eq(Hill.holder(hill, { { at = at(0), team = "Blue", me = true } }), "Blue", "a team's lone player")
eq(Hill.holder(hill, { { at = at(0), team = "Blue" }, { at = at(100), team = "Blue" }, { at = at(900), team = "Red" } }),
    "Blue", "teammates never contest, and an enemy outside changes nothing")

-- CE's reading of a contest, one constant away: everyone on the hill scores.
Hill.CONTESTED_HILL_SCORES = true
eq(Hill.holder(hill, { { at = at(0) }, { at = at(100), me = true } }), "you", "CE: nothing is contested")
eq(Hill.holder(hill, { { at = at(0) }, { at = at(100) } }), "other", "CE: without you")
Hill.CONTESTED_HILL_SCORES = false

-- A wall's first draw spreads over ticks (Hill.DRAW_BUDGET_S): with no time
-- to spare, each tick traces or places one panel, and the wall still
-- finishes, and counts as drawn only then.
do
    local budget = Hill.DRAW_BUDGET_S
    Hill.DRAW_BUDGET_S = 0
    local fresh = scene({ [FIELD] = true, [BEACON] = true, [PLANE] = true, [CYLINDER] = true })
    local mk = fresh.marker
    local ticks, most, last = 0, 0, 0
    repeat
        ticks = ticks + 1
        mk.tick(ticks * 0.1, fresh.pc, false, contested)
        local spawned = #fresh.actors - last
        if spawned > most then most = spawned end
        last = #fresh.actors
    until mk.drawn ~= nil or ticks > 500
    assert(mk.drawn ~= nil, "the wall finishes")
    assert(ticks > #mk.parts, "drawn over several ticks (" .. ticks .. " for " .. #mk.parts .. " panels)")
    assert(most <= 3, "at most one panel a tick, with the beacon and anchor at the end (" .. most .. ")")
    eq(#fresh.actors, #mk.parts + 2, "every panel, the beacon and the anchor")
    Hill.DRAW_BUDGET_S = budget
end

-- Race: the flag lines.
local Race = dofile("mods/MJOLNIRHud/Scripts/race.lua")
eq(Race.flagLine(2, 9, false, false, 42, "AHEAD", "", true), "FLAG 3 OF 9", "a marker takes the way out of the line")
eq(Race.flagLine(2, 9, true, false, 42, "AHEAD", "", true), nil, "and Rally's line had nothing else")
eq(Race.flagLine(2, 9, false, true, 0, "AHEAD", "", true), "FLAG 3 OF 9 HERE", "but not that you are there")
eq(Race.flagLine(2, 9, false, false, 42, "AHEAD", ""), "FLAG 3 OF 9, 42 M AHEAD", "a flag ahead")
eq(Race.flagLine(2, 9, false, true, 0, "AHEAD", ""), "FLAG 3 OF 9 HERE", "on the flag")
eq(Race.flagLine(2, 9, false, true, 0, "AHEAD", " BELOW"), "FLAG 3 OF 9 BELOW", "over the flag")
eq(Race.flagLine(2, 9, true, false, 7, "LEFT", " ABOVE"), "FLAG 7 M LEFT ABOVE", "Rally has no order")
eq(Race.lapLine(0, 3), "LAP 1 OF 3", "first lap")
eq(Race.lapLine(3, 3), "LAP 3 OF 3", "never past the last")
eq(Race.lapLine(4, 0), "LAP 5", "no limit")

local FLAGS = '"race_flags": [[0,0,0,500],[2000,0,0,300],[4000,0,0,300]], "koth_hills": [[9,9,9,9]]'
eq(#Race.parse(Hill, FLAGS), 3, "race_flags, not another list")
eq(Race.parse(Hill, FLAGS)[2].x, 2000, "in rank order")
eq(#Race.parse(Hill, '{"modes": ["slayer"]}'), 0, "a map with no flags")

local all = { [FIELD] = true, [BEACON] = true, [PLANE] = true, [CYLINDER] = true }
local function standAt(scene_, x)
    scene_.pc.Pawn.K2_GetActorLocation = function() return { X = x, Y = 0, Z = 0 } end
end
local function raceScene(rally)
    local scene_ = scene(all)
    local race = Race.new(Hill, function() return FLAGS end, rally)
    eq(race.start("ABC"), 3, "race start")
    return scene_, race
end

local rs, race = raceScene()
standAt(rs, -2500)
race.tick(0, rs.pc, false, 0, 3)
eq(race.text.text, "LAP 1 OF 3 / FLAG 1 OF 3, 20 M AHEAD", "the first flag")
eq(race.mid.params.FieldCenter.R, 0, "the ring stands on it")
eq(race.mid.params.FieldCenter.A, 500, "with the flag's radius")
race.checkpoint(1, 2, 0)
eq(race.rank, 0, "another racer's checkpoint is not ours")
race.checkpoint(0, 2, 0)
eq(race.rank, 2, "our next rank")
race.checkpoint(0, 9, 0)
eq(race.rank, 2, "a rank past the list changes nothing")
standAt(rs, 3000)
race.tick(1, rs.pc, false, 2, 3)
eq(race.text.text, "LAP 3 OF 3 / FLAG 3 OF 3, 7 M AHEAD", "the ring moved, and the lap count with the board")
eq(race.mid.params.FieldCenter.R, 4000, "the ring followed the rank")
eq(race.anchor.location.X, 4000, "so did the anchor")
standAt(rs, 4000)
race.tick(30, rs.pc, false, 2, 3)
eq(race.rank, 2, "once heard, only the script advances")
eq(race.text.text, "LAP 3 OF 3 / FLAG 3 OF 3 HERE", "standing on it")
rs.pc.Pawn.valid = false
race.tick(31, rs.pc, false, 2, 3)
eq(race.widget.visibility, 1, "no body, no line")
eq(race.beacon.hidden, false, "the flag stays up for a racer waiting to respawn")

-- The script silent: the local count takes over after the grace.
rs, race = raceScene()
standAt(rs, 0)
race.tick(0, rs.pc, false, 0, 3)
race.tick(3, rs.pc, false, 0, 3)
eq(race.rank, 0, "the script has a few seconds to speak")
race.tick(5, rs.pc, false, 0, 3)
eq(race.rank, 1, "then the pawn on the flag advances")
race.tick(6, rs.pc, false, 0, 3)
eq(race.rank, 1, "and only that flag counts")
standAt(rs, 2000); race.tick(7, rs.pc, false, 0, 3)
standAt(rs, 4000); race.tick(8, rs.pc, false, 0, 3)
eq(race.rank, 0, "past the last, back to the first")
eq(race.laps, 0, "not a lap until the first flag is touched")
standAt(rs, 0); race.tick(9, rs.pc, false, 0, 3)
eq(race.laps, 1, "a lap")
eq(race.rank, 1, "and on")
eq(race.text.text, "LAP 2 OF 3 / FLAG 2 OF 3, 17 M AHEAD", "the local lap count shows")
race.checkpoint(0, 0, 0)
eq(race.rank, 0, "a late incident takes over")
race.tick(40, rs.pc, false, 0, 3)
eq(race.rank, 0, "and the local count stops")

-- Rally: one live flag for all, from an incident with no player.
rs, race = raceScene(true)
standAt(rs, 2500)
race.tick(0, rs.pc, false, 0, 15)
race.checkpoint(-1, 2, 0)
race.tick(1, rs.pc, false, 0, 15)
eq(race.text.text, "FLAG 12 M AHEAD", "Rally's line")
standAt(rs, 4000)
race.tick(9, rs.pc, false, 0, 15)
eq(race.rank, 2, "touching it is the script's to judge")

-- Juggernaut: a beacon on whoever it is, read afresh each update.
local Juggernaut = dofile("mods/MJOLNIRHud/Scripts/juggernaut.lua")
local Board = dofile("mods/MJOLNIRHud/Scripts/scoreboard.lua")
local js = scene(all)
local jug = Juggernaut.new(Hill, Board.modes.juggernaut.holder)
local bodies = {}
local function list() return bodies end
jug.tick(0, js.pc, false, 0, list)
eq(jug.beacon, nil, "nobody is it")
eq(jug.named(2), true, "a new Juggernaut")
eq(jug.named(2), false, "a resend is not news")
jug.tick(1, js.pc, false, 0, list)
eq(jug.beacon, nil, "their body is gone, nothing to mark")
-- Their biped, which the beacon follows between updates (#351).
local body = { valid = true, at = { X = 100, Y = 200, Z = 300 } }
function body:IsValid() return self.valid end
function body:K2_GetActorLocation() return self.at end
bodies = { { index = 0, at = { X = 1, Y = 1, Z = 1 } }, { index = 2, at = { X = 100, Y = 200, Z = 300 }, actor = body } }
jug.tick(2, js.pc, false, 0, list)
eq(jug.beacon.location.X, 100, "the beacon stands on them")
eq(jug.beacon.location.Z, 300 + 150 + 3500, "from over their head up")
eq(jug.beacon.hidden, false, "shown")
eq(jug.beaconMid.params.FieldCenter.G, 200, "the shader follows")
eq(#jug.parts, 0, "no wall")
eq(jug.widget.visibility, 1, "no line for the others")
body.at = { X = 300, Y = 200, Z = 300 }
jug.frame(js.pc, 2.5)
eq(jug.beacon.location.X, 300, "every frame, between updates")
bodies[2].at = { X = 500, Y = 200, Z = 300 }
body.at = bodies[2].at
jug.tick(3, js.pc, false, 0, list)
eq(jug.beacon.location.X, 500, "and follows them")
body.valid = false
body.at = { X = 900, Y = 200, Z = 300 }
jug.frame(js.pc, 3.5)
eq(jug.beacon.location.X, 500, "a freed biped is never read")
-- From the simulation's roster (markers.lua's fromRoster): the place comes
-- from a function each frame, and nil stops following.
local place = { X = 600, Y = 200, Z = 300 }
local seatGone = false
bodies[2] = { index = 2, at = place, actor = function() if not seatGone then return place end end }
jug.tick(3.6, js.pc, false, 0, list)
eq(jug.beacon.location.X, 600, "the roster's place")
place = { X = 700, Y = 200, Z = 300 }
jug.frame(js.pc, 3.7)
eq(jug.beacon.location.X, 700, "a roster seat followed every frame")
seatGone = true
place = { X = 800, Y = 200, Z = 300 }
jug.frame(js.pc, 3.8)
eq(jug.beacon.location.X, 700, "a seat with no place stops the follow")
seatGone = false
jug.frame(js.pc, 3.9)
eq(jug.beacon.location.X, 700, "until the next update follows again")
bodies[2] = { index = 2, at = body.at, actor = body }
body.valid = true
local beacon = jug.beacon
beacon.valid = false
jug.tick(4, js.pc, false, 0, list)
assert(jug.beacon ~= beacon, "a freed beacon is replaced")
eq(jug.beacon.StaticMeshComponent.material, jug.beaconMid, "with its material")
jug.named(0)
jug.tick(5, js.pc, false, 0, list)
eq(jug.beacon.hidden, true, "a Juggernaut sees no beacon of their own")
eq(jug.text.text, "YOU ARE THE JUGGERNAUT", "and is told")
eq(jug.widget.visibility, 4, "the line shows")
jug.named(2)
jug.tick(6, js.pc, false, 0, list)
eq(jug.beacon.hidden, false, "the beacon is back on someone else")
eq(jug.named(-1), false, "a free slot is no one's news")
jug.tick(7, js.pc, false, 0, list)
eq(jug.beacon.hidden, true, "and hides the beacon")
eq(jug.widget.visibility, 1, "and the line")
jug.named(0)
jug.tick(7, js.pc, true, 0, list)
eq(jug.beacon.hidden, true, "a hidden HUD hides it")

-- Reverse Tag: the same beacon, its own line.
local tag = Juggernaut.new(Hill, Board.modes.reverse_tag.holder)
local here = { { index = 0, at = { X = 100, Y = 200, Z = 300 } } }
local function herePlayers() return here end
tag.named(0)
local ts = scene(all)
tag.tick(0, ts.pc, false, 1, herePlayers)
eq(tag.beacon.hidden, false, "whoever is it has a beacon for the others")
tag.tick(1, ts.pc, false, 0, herePlayers)
eq(tag.beacon.hidden, true, "and none of their own")
eq(tag.text.text, "YOU ARE IT", "and is told")

-- Stalker: nobody gets a beacon, seen from either side; only they read a line.
local hunted = Juggernaut.new(Hill, Board.modes.stalker.holder)
local hs = scene(all)
hunted.named(0)
hunted.tick(0, hs.pc, false, 1, herePlayers)
eq(hunted.beacon, nil, "no beacon on the Stalker for the others")
eq(hunted.widget.visibility, 1, "and no line")
hunted.tick(1, hs.pc, false, 0, herePlayers)
eq(hunted.beacon, nil, "none for the Stalker either")
eq(hunted.text.text, "YOU ARE THE STALKER", "who is told")
eq(hunted.widget.visibility, 4, "the line shows")
print("hill marker: ok")
