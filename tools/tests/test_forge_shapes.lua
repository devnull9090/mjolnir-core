-- Run from the repository root with Lua 5.4.
-- Exercises mods/MJOLNIRForge/Scripts/shapes.lua transform math, exact 3D
-- Blam->Unreal basis alignment, team tints, actor pooling, failed-load caching,
-- material rebinding, and world-travel cleanup.
local checks = 0
local function eq(actual, expected, msg)
    checks = checks + 1
    assert(actual == expected, (msg and (msg .. ": ") or "") .. "expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function near(actual, expected, eps, msg)
    checks = checks + 1
    eps = eps or 1e-3
    assert(type(actual) == "number" and math.abs(actual - expected) <= eps,
        (msg and (msg .. ": ") or "") .. "expected ~" .. tostring(expected) .. ", got " .. tostring(actual))
end

local Shapes = assert(loadfile("mods/MJOLNIRForge/Scripts/shapes.lua"))()

-- Unreal Engine FRotationTranslationMatrix(Pitch, Yaw, Roll) forward, right, up rows.
local function ueMatrixFromRotator(rot)
    local p, y, r = math.rad(rot.Pitch), math.rad(rot.Yaw), math.rad(rot.Roll)
    local cp, sp = math.cos(p), math.sin(p)
    local cy, sy = math.cos(y), math.sin(y)
    local cr, sr = math.cos(r), math.sin(r)
    return {
        X = { cp * cy, cp * sy, sp },
        Y = { sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp },
        Z = { -(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp },
    }
end

-- Expected Unreal basis directly from Blam forge_basis_from_euler(y, p, r) with Y_u = -Y_b.
local function expectedUeBasis(yawDeg, pitchDeg, rollDeg)
    local yr, pr, rr = math.rad(yawDeg), math.rad(pitchDeg), math.rad(rollDeg)
    local sy, cy = math.sin(yr), math.cos(yr)
    local sp, cp = math.sin(pr), math.cos(pr)
    local sr, cr = math.sin(rr), math.cos(rr)
    local fx, fy, fz = cy * cp, cr * sy - cy * sp * sr, sr * sy + cy * sp * cr
    local ux, uy, uz = -sp, -cp * sr, cp * cr
    local X = { fx, -fy, fz }
    local Z = { ux, -uy, uz }
    local Y = {
        Z[2] * X[3] - Z[3] * X[2],
        Z[3] * X[1] - Z[1] * X[3],
        Z[1] * X[2] - Z[2] * X[1],
    }
    return { X = X, Y = Y, Z = Z }
end

-- 1. Hidden states return nil.
eq(Shapes.computeTransform(nil), nil)
eq(Shapes.computeTransform({ forge = "0", editing = "1", shape_type = "sphere", target_pos_wu = "0,0,0" }), nil)
eq(Shapes.computeTransform({ forge = "1", editing = "0", shape_type = "sphere", target_pos_wu = "0,0,0" }), nil)
eq(Shapes.computeTransform({ forge = "1", editing = "1", shape_type = "none", target_pos_wu = "0,0,0" }), nil)
eq(Shapes.computeTransform({ forge = "1", editing = "1", shape_type = "sphere" }), nil, "missing position")

-- 2. Full 3x3 Blam->Unreal rotation equivalence across general 3D angles & gimbal-lock poles.
for _, angles in ipairs({
    { 0, 0, 0 },
    { 90, 0, 0 },
    { 0, 30, 0 },
    { 0, 0, 45 },
    { 90, 30, 0 },
    { 35, -25, 50 },
    { -135, 60, -70 },
    { 0, 90, 0 },
    { 0, -90, 0 },
    { 45, 90, 30 },
}) do
    local rot, upU = Shapes.blamEulerToUnreal(angles[1], angles[2], angles[3])
    local got = ueMatrixFromRotator(rot)
    local exp = expectedUeBasis(angles[1], angles[2], angles[3])
    for _, axis in ipairs({ "X", "Y", "Z" }) do
        for k = 1, 3 do
            near(got[axis][k], exp[axis][k], 1e-4,
                string.format("angles(%g,%g,%g) %s[%d]", angles[1], angles[2], angles[3], axis, k))
        end
    end
    near(upU.X, exp.Z[1], 1e-4)
    near(upU.Y, exp.Z[2], 1e-4)
    near(upU.Z, exp.Z[3], 1e-4)
end

-- 3. Sphere: Blam Y flips to Unreal -Y; scale = 2*r*304.8/100.
do
    local tf = Shapes.computeTransform({
        forge = "1", editing = "1", shape_type = "sphere",
        target_pos_wu = "1.0,2.0,3.0", target_rot = "0,0,0",
        shape_w = "2.0", team = "red",
    })
    assert(tf)
    eq(tf.kind, "sphere")
    near(tf.location.X, 304.8)
    near(tf.location.Y, -609.6, 1e-3, "Blam +Y maps to Unreal -Y")
    near(tf.location.Z, 914.4)
    local expectedScale = (2.0 * 2.0 * 304.8) / 100.0
    near(tf.scale.X, expectedScale)
    near(tf.scale.Y, expectedScale)
    near(tf.scale.Z, expectedScale)
    eq(tf.color.para[1], 1.0)
end

-- 4. Cylinder: asymmetric top/bottom shifts center along +Z by (top - bottom) / 2.
do
    local tf = Shapes.computeTransform({
        forge = "1", editing = "1", shape_type = "cylinder",
        target_pos_wu = "0,0,1.0", target_rot = "45,0,0",
        shape_w = "1.5", shape_top = "3.0", shape_bot = "1.0", team = "blue",
    })
    assert(tf)
    eq(tf.kind, "cylinder")
    near(tf.location.Z, 609.6)
    near(tf.rotation.Yaw, -45.0, 1e-3, "Blam +yaw maps to Unreal -yaw")
    near(tf.scale.X, (2.0 * 1.5 * 304.8) / 100.0)
    near(tf.scale.Y, (2.0 * 1.5 * 304.8) / 100.0)
    near(tf.scale.Z, (4.0 * 304.8) / 100.0)
end

-- 5. Box with pitch = +90 deg (nose UP in Blam): up_blam = (-1, 0, 0), so
--    vertical (top - bottom)/2 offset shifts along -X in Unreal and Pitch = +90 deg!
do
    local tf = Shapes.computeTransform({
        forge = "1", editing = "1", shape_type = "box",
        target_pos_wu = "0,0,0", target_rot = "0,90,0",
        shape_w = "2.0", shape_l = "4.0", shape_top = "2.0", shape_bot = "0.0", team = "green",
    })
    assert(tf)
    eq(tf.kind, "box")
    near(tf.rotation.Pitch, 90.0)
    near(tf.location.X, -304.8)
    near(tf.location.Y, 0.0)
    near(tf.location.Z, 0.0)
    near(tf.scale.X, (2.0 * 304.8) / 100.0)
    near(tf.scale.Y, (4.0 * 304.8) / 100.0)
    near(tf.scale.Z, (2.0 * 304.8) / 100.0)
end

-- 6. Zero dimensions clamp cleanly to MIN_SCALE, and target_pos metres fallback works.
do
    local tf = Shapes.computeTransform({
        forge = "1", editing = "1", shape_type = "box",
        target_pos = "3.048,0,0", shape_w = "0", shape_l = "0", shape_top = "0", shape_bot = "0",
    })
    assert(tf)
    near(tf.location.X, 304.8)
    eq(tf.scale.X, Shapes.MIN_SCALE)
    eq(tf.scale.Y, Shapes.MIN_SCALE)
    eq(tf.scale.Z, Shapes.MIN_SCALE)
end

-- 7. All 10 team color keys resolve distinctly without nil.
for _, team in ipairs({ "red", "blue", "green", "orange", "purple", "gold", "brown", "pink", "neutral", "none", "unknown" }) do
    local c = Shapes.teamColor(team)
    assert(c and #c.para == 3 and #c.perp == 3, "color for " .. team)
    checks = checks + 1
end

-- 8. Pooling lifecycle, failed-load caching, MID rebinding, and world-transition safety.
do
    local curWorld = { id = "world_1", alive = true }
    local spawns, applies, hides, deadTouches, matCreates, rebinds = 0, 0, 0, 0, 0, 0
    local curMat = nil
    local failCylinder = true
    local adapter = {
        world = function() return curWorld end,
        worldKey = function(w) return w.id end,
        valid = function(o)
            if o and o.world and o.world ~= curWorld then deadTouches = deadTouches + 1; return false end
            return o ~= nil and o.alive ~= false
        end,
        createMaterial = function(w)
            matCreates = matCreates + 1
            curMat = { kind = "mid", world = w, alive = true }
            return curMat, "plasma"
        end,
        rebindMaterial = function(actor, mid)
            rebinds = rebinds + 1
            actor.mid = mid
        end,
        spawn = function(w, kind, mid)
            spawns = spawns + 1
            if kind == "cylinder" and failCylinder then return nil end
            return { kind = kind, world = w, alive = true, hidden = true, mid = mid }
        end,
        apply = function(actor, tf)
            applies = applies + 1
            actor.hidden = false
            actor.lastTf = tf
        end,
        hide = function(actor)
            if actor.world ~= curWorld then deadTouches = deadTouches + 1 end
            hides = hides + 1
            actor.hidden = true
        end,
    }
    local viz = Shapes.new(adapter)
    local sp = { forge = "1", editing = "1", shape_type = "sphere", target_pos_wu = "0,0,0", shape_w = "2" }
    local bx = { forge = "1", editing = "1", shape_type = "box", target_pos_wu = "1,0,0", shape_w = "2", shape_l = "2", shape_top = "2" }
    local cy = { forge = "1", editing = "1", shape_type = "cylinder", target_pos_wu = "0,0,0", shape_w = "2", shape_top = "2" }

    eq(viz:sync(sp, true), true)
    eq(spawns, 1); eq(applies, 1); eq(matCreates, 1)
    eq(viz:sync(sp, true), true)
    eq(spawns, 1); eq(applies, 2)

    -- Failed cylinder spawn is cached per world (doesn't retry LoadAsset_Blocking every tick).
    eq(viz:sync(cy, true), false)
    eq(spawns, 2)
    eq(viz:sync(cy, true), false)
    eq(spawns, 2, "failed kind cached for current world")

    -- Switching to box hides sphere and spawns box once.
    eq(viz:sync(bx, true), true)
    eq(spawns, 3)
    eq(viz.pool.sphere.hidden, true)
    eq(viz.pool.box.hidden, false)

    -- Invalidated MID is recreated and rebound onto pooled actors.
    curMat.alive = false
    eq(viz:sync(sp, true), true)
    eq(matCreates, 2)
    assert(rebinds >= 2, "rebound material onto pooled sphere and box")
    checks = checks + 1

    -- Preview disabled hides all actors.
    eq(viz:sync(sp, false), false)
    eq(viz.pool.sphere.hidden, true)

    -- Re-activate, then travel to world_2: departed world's actors are NEVER touched!
    eq(viz:sync(sp, true), true)
    curWorld = { id = "world_2", alive = true }
    failCylinder = false
    eq(viz:sync(cy, true), true, "world travel clears failed-kind cache")
    eq(deadTouches, 0, "departed world actors must never be touched")
end

print("Forge boundary shapes: " .. checks .. " checks passed")
