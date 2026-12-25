-- MJOLNIR Level Loader: which sheet of glass a break names
--
-- The game's break effect says where glass broke, not which sheet. A level
-- lists its sheets (`breakables`, from tools/level/split_breakable_glass.py):
-- mesh slots and a box, in Unreal centimetres. A window Halo 2 cut into
-- shards also lists each shard's polygons (`panes`): neighbours touch and
-- interlock, so their boxes overlap and only the polygons tell them apart.
--
-- Pure helpers, under stock Lua in tools/tests/test_glass.lua.

local Glass = {}

--- Centimetres around a sheet's box: a melee or a body touches off its plane.
Glass.PAD = 30.0
--- A break names a point on the glass that broke: the spot that was hit, or
--- the middle of the nearest polygon (HaloSimulation 0x25a030, read from its
--- code, not yet from a log). In case it is ever the middle of the whole shard,
--- a point this near one counts as that: five of Headlong's shards bend round
--- a neighbour that covers their middle. No two shards of a map have middles
--- within half a metre.
Glass.MIDDLE = 1.0
--- Chips are thrown every this many centimetres of a shard, or closer.
Glass.CHIPS = 60.0

local function sub(a, b) return { a[1] - b[1], a[2] - b[2], a[3] - b[3] } end
local function dot(a, b) return a[1] * b[1] + a[2] * b[2] + a[3] * b[3] end
local function cross(a, b)
    return { a[2] * b[3] - a[3] * b[2], a[3] * b[1] - a[1] * b[3], a[1] * b[2] - a[2] * b[1] }
end

--- The square of the distance from `p` to a flat convex polygon.
function Glass.toPane(p, pane)
    local n = { 0, 0, 0 }
    for i = 2, #pane - 1 do
        local c = cross(sub(pane[i], pane[1]), sub(pane[i + 1], pane[1]))
        n = { n[1] + c[1], n[2] + c[2], n[3] + c[3] }
    end
    local within, best = dot(n, n) > 0, math.huge
    for i, a in ipairs(pane) do
        local along, off = sub(pane[i % #pane + 1], a), sub(p, a)
        if dot(cross(along, off), n) < 0 then within = false end
        local t = math.max(0, math.min(1, dot(off, along) / math.max(dot(along, along), 1e-9)))
        local d = { off[1] - t * along[1], off[2] - t * along[2], off[3] - t * along[3] }
        best = math.min(best, dot(d, d))
    end
    if not within then return best end
    local h = dot(sub(p, pane[1]), n)
    return h * h / dot(n, n)
end

--- The sheet that broke at `p` ({x, y, z}), and its key in `broken`: of those
--- whose padded box holds the point, the nearest. `again`: this point has
--- already named a sheet in this pass. Each shard of a blast names a point on
--- its own glass, so two name the same one only on an edge they share, and the
--- next shard out is meant, not the same one. The key is the sheet's own, not
--- its mesh's: one with slots on both meshes of a level is listed on each.
function Glass.pick(decor, p, broken, again)
    local best, bestKey, bestD
    for _, item in ipairs(decor or {}) do
        for _, s in ipairs(type(item) == "table" and type(item.breakables) == "table" and item.breakables or {}) do
            local lo, hi = s.min, s.max
            local near = type(lo) == "table" and type(hi) == "table"
            for i = 1, 3 do near = near and p[i] >= lo[i] - Glass.PAD and p[i] <= hi[i] + Glass.PAD end
            if near then
                local key = tostring(s.sheet) .. "/" .. tostring(s.instance) .. "/" .. tostring(s.set)
                local off = sub({ (lo[1] + hi[1]) / 2, (lo[2] + hi[2]) / 2, (lo[3] + hi[3]) / 2 }, p)
                local d = dot(off, off)
                if type(s.panes) == "table" then
                    if again and broken[key] then
                        d = math.huge
                    elseif d > Glass.MIDDLE * Glass.MIDDLE then
                        d = math.huge
                        for _, pane in ipairs(s.panes) do d = math.min(d, Glass.toPane(p, pane)) end
                    else
                        d = -1
                    end
                end
                if d < (bestD or math.huge) then best, bestKey, bestD = s, key, d end
            end
        end
    end
    return best, bestKey
end

--- Every piece of `sheet`: {index, item, slots}. The opaque and the see-through
--- parts of a level are meshes of their own, and a sheet can have slots on both.
function Glass.pieces(decor, sheet)
    local out = {}
    for index, item in ipairs(decor or {}) do
        for _, s in ipairs(type(item) == "table" and type(item.breakables) == "table" and item.breakables or {}) do
            if s.sheet == sheet.sheet and s.instance == sheet.instance and s.set == sheet.set then
                out[#out + 1] = { index = index, item = item, slots = s.slots or {} }
            end
        end
    end
    return out
end

--- Where a sheet throws its chips: a grid over the two long axes of its box,
--- three by three. A small shard throws fewer, and so does each of the
--- `breaks` shards one blast clears: together they throw 64 at the most.
function Glass.chips(sheet, breaks)
    local lo, hi = sheet.min, sheet.max
    local thin = 1
    for i = 2, 3 do if hi[i] - lo[i] < hi[thin] - lo[thin] then thin = i end end
    local u, v = thin == 1 and 2 or 1, thin == 3 and 2 or 3
    breaks = breaks or 1
    local most = breaks <= 2 and 3 or breaks <= 8 and 2 or 1
    local function count(axis)
        if type(sheet.panes) ~= "table" then return 3 end
        return math.max(1, math.min(most, math.ceil((hi[axis] - lo[axis]) / Glass.CHIPS)))
    end
    local out = {}
    for a = 1, count(u) do
        for b = 1, count(v) do
            local p = {}
            p[thin] = (lo[thin] + hi[thin]) / 2
            p[u] = lo[u] + (hi[u] - lo[u]) * (a - 0.5) / count(u)
            p[v] = lo[v] + (hi[v] - lo[v]) * (b - 0.5) / count(v)
            out[#out + 1] = p
        end
    end
    return out
end

return Glass
