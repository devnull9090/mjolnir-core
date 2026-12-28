-- Halo 2 rooms often overlap in all three axes. The original collision
-- leaves disambiguate them, including silent rooms. The game's canvas
-- has its own clusters and Unreal owns the actual listener position.
local Rooms = {}
local unpack = string.unpack -- luacheck: ignore 143

--- Decode once at sound setup. Each hex pair is one byte. A node is
--- (plane u16, back i16, front i16), a plane four little-endian floats.
function Rooms.decode(bsp)
    if type(bsp) ~= "table" or type(bsp.origin) ~= "table" then return nil end
    for i = 1, 3 do
        if type(bsp.origin[i]) ~= "number" then return nil end
    end
    local function valid(s, stride, limit)
        return type(s) == "string" and #s > 0 and #s <= stride * limit
            and #s % stride == 0 and not s:find("[^0-9a-f]")
    end
    if not valid(bsp.nodes, 12, 32767) or not valid(bsp.planes, 32, 65536) then return nil end
    local bytes = {}
    for i = 0, 255 do bytes[string.format("%02x", i)] = string.char(i) end
    return { origin = bsp.origin, nodes = bsp.nodes:gsub("..", bytes), planes = bsp.planes:gsub("..", bytes) }
end

local function lookup(zones, bsp, x, y, z)
    -- Undo the canvas translation in cm, then restore Halo axes and units.
    local o = bsp.origin
    x, y, z = (x - o[1]) / 304.8, (o[2] - y) / 304.8, (z - o[3]) / 304.8
    local node = 1
    -- Cap the walk even for a cyclic tree in a hand-edited level.
    for _ = 1, 128 do
        if 6 * node > #bsp.nodes then return nil end
        local plane, back, front = unpack("<I2i2i2", bsp.nodes, 6 * node - 5)
        if 16 * (plane + 1) > #bsp.planes then return nil end
        local a, b, c, d = unpack("<ffff", bsp.planes, 16 * plane + 1)
        local side = x * a + y * b + z * c - d
        if side ~= side or math.abs(side) == math.huge then return nil end
        node = side >= 0 and front or back
        if node == 0 then return nil end
        if node < 0 then return zones[-node] end
    end
end

--- Older packs, a camera in solid space and missing cluster records all
--- keep the previous nearest-box rule, with the smaller box winning ties.
function Rooms.at(zones, bsp, x, y, z)
    if bsp then
        local zone = lookup(zones, bsp, x, y, z)
        if zone then return zone end
    end
    local best, bestSize, selected = math.huge, math.huge, nil
    for _, zone in ipairs(zones) do
        local lo, hi = zone.min, zone.max
        local dx = math.max(lo[1] - x, 0, x - hi[1])
        local dy = math.max(lo[2] - y, 0, y - hi[2])
        local dz = math.max(lo[3] - z, 0, z - hi[3])
        local d = dx * dx + dy * dy + dz * dz
        local size = math.max(hi[1] - lo[1], 1) * math.max(hi[2] - lo[2], 1) * math.max(hi[3] - lo[3], 1)
        if d < best or (d == best and size < bestSize) then
            best, bestSize, selected = d, size, zone
        end
    end
    return selected
end

return Rooms
