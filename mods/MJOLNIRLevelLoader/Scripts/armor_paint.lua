-- MJOLNIR custom armor colors (docs/armory.md, "Custom colors").
--
-- The game's colored armors are one material each with a tint of its own. A
-- player's color goes over that tint, on a dynamic instance of the material
-- the armor has: a part without such a tint stays as it is. teams.lua paints
-- the players of a match with this, the Armory its preview.
--
-- On the wire a color is 21 bits, 7 each of red, green and blue
-- (mjolnir_paint_set, native/map_registry/helmet_exports.md).
local Paint = {}

Paint.NAME = "MJ_ArmorPaint"
-- What the shipped tints reach: White is 4, 4, 4. Against their swatches the
-- darker ones are raised less, a dark one about twice: this fits all 18.
Paint.GAIN, Paint.CURVE = 4, 0.25
-- The tint of the Mark V colors, and of the Mark V Classic ones: a parameter
-- of one of the material's layers, by EMaterialParameterAssociation (0 a
-- layer's, 1 a blend's) and index.
local TINTS = { ["Color Tint"] = { Association = 1, Index = 0 }, ["Armor Color"] = { Association = 0, Index = 0 } }
local DEEPEST = 8

--- 21 bits for "#rrggbb", or nil.
function Paint.pack(hex)
    local r, g, b = tostring(hex):match("^#(%x%x)(%x%x)(%x%x)$")
    if not r then return nil end
    local function seven(s) return (tonumber(s, 16) * 127 + 127) // 255 end
    return seven(r) << 14 | seven(g) << 7 | seven(b)
end

local function linear(c)
    return c <= 0.04045 and c / 12.92 or ((c + 0.055) / 1.055) ^ 2.4
end

--- The color "#rrggbb" stands for, as the engine takes colors; and back.
function Paint.color(hex)
    local r, g, b = hex:match("^#(%x%x)(%x%x)(%x%x)$")
    local function part(s) return linear(tonumber(s, 16) / 255) end
    return { R = part(r), G = part(g), B = part(b), A = 1 }
end

function Paint.hex(color)
    local function part(c)
        c = math.max(0, math.min(1, c))
        return math.floor((c <= 0.0031308 and c * 12.92 or 1.055 * c ^ (1 / 2.4) - 0.055) * 255 + 0.5)
    end
    return string.format("#%02x%02x%02x", part(color.R), part(color.G), part(color.B))
end

--- Hue, saturation and brightness, each 0 to 1, and back.
function Paint.hsv(hex)
    local r, g, b = hex:match("^#(%x%x)(%x%x)(%x%x)$")
    r, g, b = tonumber(r, 16) / 255, tonumber(g, 16) / 255, tonumber(b, 16) / 255
    local most, least = math.max(r, g, b), math.min(r, g, b)
    local span, h = most - least, 0
    if span > 0 then
        h = most == r and (g - b) / span or most == g and (b - r) / span + 2 or (r - g) / span + 4
    end
    return h / 6 % 1, most > 0 and span / most or 0, most
end

function Paint.fromHsv(h, s, v)
    local function part(n)
        local k = (n + h * 6) % 6
        return math.floor((v - v * s * math.max(0, math.min(k, 4 - k, 1))) * 255 + 0.5)
    end
    return string.format("#%02x%02x%02x", part(5), part(3), part(1))
end

--- The tint for 21 bits, as every machine shows it.
function Paint.tint(packed)
    local function part(shift) return linear((packed >> shift & 127) / 127) end
    local r, g, b = part(14), part(7), part(0)
    local gain = Paint.GAIN * math.max(r, g, b) ^ Paint.CURVE
    return { R = r * gain, G = g * gain, B = b * gain, A = 1 }
end

local function valid(o) return o ~= nil and o:IsValid() end
local function kind(m) return m:GetClass():GetFName():ToString() end

--- A material's tint parameter and the value it has, or nil. Read from the
--- instances' own values: a cooked material tells of its parameters nowhere
--- else.
local function find(m)
    for _ = 1, DEEPEST do
        if not valid(m) or kind(m) == "Material" then return nil end
        local values = m.VectorParameterValues
        for i = 1, #values do
            local info = values[i].ParameterInfo
            local name = info.Name:ToString()
            local tint = TINTS[name]
            if tint and info.Association == tint.Association and info.Index == tint.Index then
                local v = values[i].ParameterValue
                return { Name = FName(name), Association = tint.Association, Index = tint.Index },
                    { R = v.R, G = v.G, B = v.B, A = v.A }
            end
        end
        m = m.Parent
    end
end

local function ours(m) return m:GetFName():ToString():find("^" .. Paint.NAME) ~= nil end

--- Give one mesh component a color (21 bits), or its own again (nil).
--- Returns how many of its materials have a tint.
function Paint.component(c, packed)
    local count = 0
    for i = 0, c:GetNumMaterials() - 1 do
        local m = c:GetMaterial(i)
        if valid(m) then
            local dynamic = kind(m) == "MaterialInstanceDynamic"
            local param, own = find(dynamic and m.Parent or m)
            if param then
                count = count + 1
                if packed then
                    if not dynamic then m = c:CreateDynamicMaterialInstance(i, m, FName(Paint.NAME)) end
                    m:SetVectorParameterValueByInfo(param, Paint.tint(packed))
                elseif dynamic and ours(m) then
                    c:SetMaterial(i, m.Parent)
                elseif dynamic then
                    m:SetVectorParameterValueByInfo(param, own)
                end
            end
        end
    end
    return count
end

--- Whether a component still wears a color given to it.
function Paint.on(c)
    for i = 0, c:GetNumMaterials() - 1 do
        local m = c:GetMaterial(i)
        if valid(m) and ours(m) then return true end
    end
    return false
end

return Paint
