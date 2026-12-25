-- Puts armor on a BP_CINE_SpartansBipedActor, the game's own cinematic
-- Spartan: MJOLNIRArmory films one (stage.lua), and MJOLNIRHud stands three on
-- the victory podium. Neither mod needs the other installed, so both ship
-- this file, and tools/tests/test_armory_wardrobe.lua keeps the copies the
-- same.
--
-- It takes parts by the names the model has for them. Who may wear what, and
-- what a player chose, is for the caller to know.
--
-- `engine` is the caller's, and has to offer
--     object(path)     a loaded object by its path, or nil
--     valid(o)         whether an object is still there; false for nil
--     str(x)           the text of an FName, or of an array's element that
--                      holds one (ask the element with get() first), or nil
--     after(ms, fn)    fn called once on the game thread, that much later
-- as the Armory's engine.lua does. FName is UE4SS's own. Everything here is
-- for the game thread.
local Wardrobe = {}

-- How often to look whether a figure's new parts are on it, and how long to
-- wait for them. They usually take one look; from a cold disk, longer.
local LOOK, LOOKS = 60, 50
-- A visor that is one bare mirror (the game's Mark V colors) shows the lights
-- in front of it as white discs, however weak: a figure far above the map has
-- no world to reflect. With this roughness it is a gold visor again. The
-- other visors have a clear coat, or are less than all metal, and are right
-- as they are.
local MIRROR, SOFT = 0.2, 0.65

--- What dresses one figure. All of `opts` may be left out:
---     landed()     called each time the figure is complete after a change
---     paint        armor_paint.lua, for a color of the player's own
---     finish(c)    gets each mesh component when the parts of a change are
---                  on it (Wardrobe.softener makes one)
---
--- The engine loads a change's parts after the call. A second call before
--- they are on the figure drops them, yet they count as worn from then on, so
--- that asking for them again does nothing. So there is one call at a time,
--- and the next goes out once the parts of the last are there.
---
--- `body` and `head` of what is returned are the model's permutations of
--- those regions, lower-cased to its own spelling.
function Wardrobe.new(engine, actor, opts)
    opts = opts or {}
    local landed, paint, finish = opts.landed, opts.paint, opts.finish
    -- An assert that is a call's last argument stands in its own parentheses:
    -- it returns its message too, and UE4SS refuses an argument too many.
    local mesh = actor:GetComponentByClass((assert(
        engine.object("/Script/BlamSynchronization.BlamMeshCustomizationComponent"), "no customization component")))
    assert(engine.valid(mesh), "the Spartan cannot be dressed")
    local out = {}      -- UE4SS keeps every out-parameter table it is given
    local function cleared()
        for k in pairs(out) do out[k] = nil end
        return out
    end
    --- The names of a region's permutations, lower-cased to themselves.
    local function permutations(region)
        local names = {}
        for _, raw in ipairs(mesh:GetPermutationNames(FName(region), cleared())) do
            local name = engine.str(raw)
            if name then names[name:lower()] = name end
        end
        return names
    end
    local self = { body = permutations("Body"), head = permutations("Head") }

    --- What the figure is made of now, and of how many meshes. Sets that
    --- share their meshes differ in their materials.
    local function parts()
        local seen, count = {}, 0
        for _, raw in ipairs(actor:K2_GetComponentsByClass((assert(engine.object("/Script/Engine.MeshComponent"))))) do
            local c = raw.get and raw:get() or raw
            local okM, asset = pcall(function()
                local m
                pcall(function() m = c:GetSkeletalMeshAsset() end)
                if not engine.valid(m) then m = c.StaticMesh end
                return engine.valid(m) and engine.str(m:GetFName()) or nil
            end)
            if okM and asset then
                count = count + 1
                seen[#seen + 1] = asset
                for i = 0, c:GetNumMaterials() - 1 do
                    local m = c:GetMaterial(i)
                    seen[#seen + 1] = engine.valid(m) and engine.str(m:GetFName()) or "-"
                end
            end
        end
        return table.concat(seen, " "), count
    end

    -- What was last asked of the model, by permutation; what it should wear.
    -- A new figure has the default variant on, body and helmet: asked for that
    -- variant again, the engine does nothing, whatever parts came since.
    local on, want = { variant = "default", body = self.body.default, head = self.head.default }, nil
    local waiting, before, looks = false, nil, 0

    --- The next call toward what is wanted: variant, body and head to be on
    --- afterwards, or nil when all of it is.
    local function step()
        if want.variant and on.variant ~= want.variant:lower() then
            -- A variant whose body and helmet are one piece names no head,
            -- and the one worn before stays on.
            return "variant", want.variant, want.variantBody, want.variantHead or on.head
        elseif on.body ~= want.body then
            return "Body", want.body, want.body, on.head
        elseif want.head and on.head ~= want.head then
            return "Head", want.head, on.body, want.head
        elseif on.head and not want.head then
            return "Head", "None", on.body, nil
        end
    end

    local color, colored    -- the player's own, packed; whether one is on

    --- Put the color on what is there, or take it off. The materials of new
    --- parts can come after the parts, so it is safe to ask again.
    function self.paint()
        if waiting then return end
        local painting = paint and (color ~= nil or colored)
        if not (painting or finish) then return end
        for _, raw in ipairs(actor:K2_GetComponentsByClass((assert(engine.object("/Script/Engine.MeshComponent"))))) do
            local c = raw.get and raw:get() or raw
            if engine.valid(c) and painting then paint.component(c, color) end
            if engine.valid(c) and finish then finish(c) end
        end
        if painting then colored = color ~= nil end
    end

    --- The color for what is worn, as Paint.pack (armor_paint.lua) and
    --- mjolnir_paint_get have it, or nil for the armor's own. It goes on at
    --- once, or with the parts that are on their way.
    function self.color(packed)
        color = packed
        self.paint()
    end

    local look
    local function advance()
        local kind, name, body, head = nil, nil, nil, nil
        if want then kind, name, body, head = step() end
        if not kind then return end
        before, looks, waiting = parts(), 0, true
        local o = cleared()
        if kind == "variant" then
            mesh:SetActiveVariant(FName(name), o)
            on.variant = name:lower()
        else
            mesh:SetActivePermutation(FName(kind), FName(name), o)
        end
        on.body, on.head = body, head
        engine.after(LOOK, look)
    end

    function look()
        if not (engine.valid(actor) and engine.valid(mesh)) then waiting = false return end
        looks = looks + 1
        local okP, now = pcall(parts)
        if looks < LOOKS and not (okP and now ~= before) then return engine.after(LOOK, look) end
        waiting = false
        pcall(advance)
        if not waiting then pcall(self.paint) end
        if want and not waiting and landed then landed() end
    end

    --- The model's spelling of a permutation, or nil when it has none.
    local function spelled(names, name) return name and names[name:lower()] or nil end

    --- Put an armor on, by the model's names in any case:
    ---     body       a permutation of the region Body
    ---     head       one of the region Head, the variant's own or another.
    ---                None when body and helmet are one piece: it takes off
    ---                the helmet that is on
    ---     variant    the model variant the armor belongs to, asked for
    ---                first. Its own two parts are the ones of its name,
    ---                unless variantBody and variantHead say others
    --- An armor color is two permutations and no variant. False when the
    --- model lacks a part, and nothing changes then; else the parts arrive in
    --- their own time (busy, landed). With nothing to change, and nothing on
    --- its way, landed is not called.
    function self.wear(armor)
        local body, head = spelled(self.body, armor.body), spelled(self.head, armor.head)
        if not body or armor.head and not head or not (head or armor.variant) then return false end
        want = { body = body, head = head, variant = armor.variant,
            variantBody = spelled(self.body, armor.variantBody or armor.variant),
            variantHead = spelled(self.head, armor.variantHead or armor.variant) }
        if not waiting then advance() end
        return true
    end

    --- Whether parts are still on their way.
    function self.busy() return waiting end

    -- A new figure is already putting on its first armor.
    local _, count = parts()
    if count < 2 then
        before, waiting = parts(), true
        looks = LOOKS - 10      -- an actor without any is not waited for long
        engine.after(LOOK, look)
    end
    return self
end

--- Finds a material's mirrors: the layers of plain metal with next to no
--- roughness and no clear coat over it, as the parameters to soften. The
--- nearest instance that sets a value has it.
local function mirrors(engine, m)
    local layers = {}
    for _ = 1, 8 do
        if not engine.valid(m) or engine.str(m:GetClass():GetFName()) == "Material" then break end
        local values = m.ScalarParameterValues
        for i = 1, #values do
            local info = values[i].ParameterInfo
            local name = engine.str(info.Name)
            if name == "Metallic" or name == "Roughness" or name == "Clearcoat Roughness" then
                local key = info.Association .. "/" .. info.Index
                local layer = layers[key] or { association = info.Association, index = info.Index }
                layers[key] = layer
                if layer[name] == nil then layer[name] = values[i].ParameterValue end
            end
        end
        m = m.Parent
    end
    local found = {}
    for _, l in pairs(layers) do
        if (l.Metallic or 0) >= 0.99 and (l.Roughness or 1) < MIRROR and not l["Clearcoat Roughness"] then
            found[#found + 1] = l
        end
    end
    return found
end

--- What softens the mirrors on a mesh component, for a scene lit from close
--- by: `finish` of Wardrobe.new.
function Wardrobe.softener(engine)
    local known = {}    -- by the material's name; most have none
    return function(c)
        for i = 0, c:GetNumMaterials() - 1 do
            local m = c:GetMaterial(i)
            if engine.valid(m) then
                local dynamic = engine.str(m:GetClass():GetFName()) == "MaterialInstanceDynamic"
                local base = dynamic and m.Parent or m
                local name = engine.valid(base) and engine.str(base:GetFName()) or ""
                known[name] = known[name] or mirrors(engine, base)
                if #known[name] > 0 and not dynamic then
                    m = c:CreateDynamicMaterialInstance(i, m, FName("MJ_ArmoryVisor"))
                end
                for _, l in ipairs(known[name]) do
                    m:SetScalarParameterValueByInfo(
                        { Name = FName("Roughness"), Association = l.association, Index = l.index }, SOFT)
                end
            end
        end
    end
end

return Wardrobe
