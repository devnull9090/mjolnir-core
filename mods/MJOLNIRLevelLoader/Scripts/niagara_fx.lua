-- Parametric UE5 Niagara VFX runtime module for MJOLNIRLevelLoader.
-- Pure Lua 5.4 module with zero hard UE4SS/UE5 global dependencies so offline
-- tests (`lua tools/tests/test_niagara_fx.lua`) validate every path deterministically.

local NiagaraFx = {}

NiagaraFx.TEMPLATES = {
    NS_CE_Waterfall = "/Game/MJOLNIR/VFX/NS_CE_Waterfall.NS_CE_Waterfall",
    NS_CE_Steam = "/Game/MJOLNIR/VFX/NS_CE_Steam.NS_CE_Steam",
    NS_CE_Sparks = "/Game/MJOLNIR/VFX/NS_CE_Sparks.NS_CE_Sparks",
    NS_CE_TeleporterBeam = "/Game/MJOLNIR/VFX/NS_CE_TeleporterBeam.NS_CE_TeleporterBeam",
    NS_CE_EnergyRibbon = "/Game/MJOLNIR/VFX/NS_CE_EnergyRibbon.NS_CE_EnergyRibbon",
    NS_CE_LensFlare = "/Game/MJOLNIR/VFX/NS_CE_LensFlare.NS_CE_LensFlare",
    NS_CE_Explosion = "/Game/MJOLNIR/VFX/NS_CE_Explosion.NS_CE_Explosion",
}

local function isFinite(n)
    return type(n) == "number" and n == n and math.abs(n) < math.huge
end

local function clamp(n, lo, hi)
    if not isFinite(n) then return lo end
    if n < lo then return lo end
    if n > hi then return hi end
    return n
end

local function isVec3(v)
    if type(v) ~= "table" then return false end
    if v.X ~= nil and v.Y ~= nil and v.Z ~= nil then
        return isFinite(v.X) and isFinite(v.Y) and isFinite(v.Z)
    end
    return #v == 3 and isFinite(v[1]) and isFinite(v[2]) and isFinite(v[3])
end

local function toVecTable(v)
    if v.X ~= nil then
        return { X = v.X, Y = v.Y, Z = v.Z }
    end
    return { X = v[1], Y = v[2], Z = v[3] }
end

local function toRotTable(r)
    if type(r) ~= "table" then
        return { Pitch = 0.0, Yaw = 0.0, Roll = 0.0 }
    end
    if r.Pitch ~= nil then
        return {
            Pitch = isFinite(r.Pitch) and r.Pitch or 0.0,
            Yaw = isFinite(r.Yaw) and r.Yaw or 0.0,
            Roll = isFinite(r.Roll) and r.Roll or 0.0,
        }
    end
    return {
        Pitch = isFinite(r[1]) and r[1] or 0.0,
        Yaw = isFinite(r[2]) and r[2] or 0.0,
        Roll = isFinite(r[3]) and r[3] or 0.0,
    }
end

local function isValidAssetPath(path)
    return type(path) == "string"
        and path:match("^/Game/[%w_/%.-]+$") ~= nil
        and not path:find("..", 1, true)
end

--- Resolve template asset path from `spec.system_asset` or `spec.template`.
function NiagaraFx.resolveAsset(spec)
    if type(spec) ~= "table" then return nil end
    if type(spec.template) == "string" and NiagaraFx.TEMPLATES[spec.template] then
        if spec.system_asset == nil or spec.system_asset == NiagaraFx.TEMPLATES[spec.template] then
            return NiagaraFx.TEMPLATES[spec.template]
        end
    end
    if isValidAssetPath(spec.system_asset) then
        return spec.system_asset
    end
    if type(spec.template) == "string" then
        return NiagaraFx.TEMPLATES[spec.template]
    end
    return nil
end

--- Validate a Niagara emitter spawn spec before spawning.
function NiagaraFx.validateSpec(spec)
    if type(spec) ~= "table" then
        return false, "spec must be a table"
    end
    local asset = NiagaraFx.resolveAsset(spec)
    if not asset then
        return false, "unknown or invalid Niagara template/asset"
    end
    local pos = spec.position_cm or spec.position
    if not isVec3(pos) then
        return false, "invalid position_cm"
    end
    if spec.scale ~= nil and not isVec3(spec.scale) then
        return false, "invalid scale"
    end
    if spec.params ~= nil then
        if type(spec.params) ~= "table" then
            return false, "params must be a table"
        end
        for _, key in ipairs({ "SpawnRate", "Lifetime", "SpriteScale", "VelocityScale", "EmissiveBoost" }) do
            local val = spec.params[key]
            if val ~= nil and (not isFinite(val) or val < 0) then
                return false, "invalid parameter " .. key
            end
        end
        if spec.params.Color ~= nil then
            local c = spec.params.Color
            if type(c) ~= "table" or #c < 3 then
                return false, "invalid Color parameter"
            end
            for i = 1, math.min(#c, 4) do
                if not isFinite(c[i]) or c[i] < 0 then
                    return false, "non-finite or negative Color channel"
                end
            end
        end
    end
    return true, nil
end

local function toFName(name)
    if FName ~= nil then
        local ok, res = pcall(FName, name)
        if ok and res ~= nil then
            return res
        end
    end
    return name
end

--- Apply scalar, linear color, vector, and texture parameters onto a spawned Niagara component.
function NiagaraFx.applyParameters(component, params, scale, spriteTexture)
    if not component or (type(params) ~= "table" and spriteTexture == nil) then return 0 end
    if component.IsValid and not component:IsValid() then return 0 end
    local applied = 0
    params = type(params) == "table" and params or {}

    local floatKeys = {
        { key = "SpawnRate", user = "User.SpawnRate", lo = 0.0, hi = 5000.0 },
        { key = "Lifetime", user = "User.Lifetime", lo = 0.05, hi = 60.0 },
        { key = "SpriteScale", user = "User.SpriteScale", lo = 0.05, hi = 100.0 },
        { key = "VelocityScale", user = "User.VelocityScale", lo = 0.0, hi = 100.0 },
        { key = "EmissiveBoost", user = "User.EmissiveBoost", lo = 0.0, hi = 100.0 },
    }
    for _, item in ipairs(floatKeys) do
        local v = params[item.key]
        if isFinite(v) and component.SetVariableFloat then
            local val = clamp(v, item.lo, item.hi)
            local ok = pcall(function() component:SetVariableFloat(toFName(item.user), val) end)
            if ok then applied = applied + 1 end
        end
    end

    if type(params.Color) == "table" and #params.Color >= 3 and component.SetVariableLinearColor then
        local c = params.Color
        local rgba = {
            R = clamp(c[1], 0.0, 100.0),
            G = clamp(c[2], 0.0, 100.0),
            B = clamp(c[3], 0.0, 100.0),
            A = clamp(c[4] or 1.0, 0.0, 1.0),
        }
        local ok = pcall(function() component:SetVariableLinearColor(toFName("User.Color"), rgba) end)
        if ok then applied = applied + 1 end
    end

    if scale ~= nil and isVec3(scale) and component.SetVariableVec3 then
        local svec = toVecTable(scale)
        local ok = pcall(function() component:SetVariableVec3(toFName("User.Scale"), svec) end)
        if ok then applied = applied + 1 end
    end

    local tex = spriteTexture or params.SpriteTexture
    if tex ~= nil and component.SetVariableTexture then
        local ok = pcall(function() component:SetVariableTexture(toFName("User.SpriteTexture"), tex) end)
        if ok then applied = applied + 1 end
    end

    return applied
end

NiagaraFx.MAX_EMITTERS_PER_MAP = 48

-- H2 v1 exports only world-placed, looping object attachments as steam.
-- Later manifests must opt in. A custom asset may play quite differently.
local function loopingSteam(game, schema, spec)
    if game ~= "halo2" or spec.tag_class ~= "effe" or spec.template ~= "NS_CE_Steam"
        or spec.system_asset ~= NiagaraFx.TEMPLATES.NS_CE_Steam then return false end
    return spec.looping == true or (spec.looping == nil and schema == "mjolnir-niagara-vfx-v1")
end

local function worldAddress(world)
    return world:GetAddress()
end

--- Spawn validated Niagara emitters via `api` (`LoadAsset` + `SpawnSystemAtLocation`),
--- deduplicating colocated templates and enforcing `MAX_EMITTERS_PER_MAP`,
--- returning `{ spawned = {...}, skipped = {...} }`.
function NiagaraFx.spawnEmitters(world, specs, api, game, schema)
    local out = { spawned = {}, skipped = {} }
    if type(specs) ~= "table" then return out end
    if type(api) ~= "table" or not api.SpawnSystemAtLocation then
        for i, spec in ipairs(specs) do
            out.skipped[#out.skipped + 1] = {
                index = i,
                id = type(spec) == "table" and spec.id or nil,
                reason = "missing SpawnSystemAtLocation API",
            }
        end
        return out
    end

    local seen = {}
    local cap = NiagaraFx.MAX_EMITTERS_PER_MAP
    for i, spec in ipairs(specs) do
        if #out.spawned >= cap then
            out.skipped[#out.skipped + 1] = {
                index = i,
                id = type(spec) == "table" and spec.id or nil,
                reason = "emitter cap reached",
            }
        else
            local ok, err = NiagaraFx.validateSpec(spec)
            if not ok then
                out.skipped[#out.skipped + 1] = {
                    index = i,
                    id = type(spec) == "table" and spec.id or nil,
                    reason = err,
                }
            else
                local assetPath = NiagaraFx.resolveAsset(spec)
                local pos = toVecTable(spec.position_cm or spec.position)
                local key = string.format("%s@%.0f,%.0f,%.0f", assetPath, pos.X, pos.Y, pos.Z)
                if seen[key] then
                    out.skipped[#out.skipped + 1] = {
                        index = i,
                        id = spec.id,
                        reason = "duplicate colocated emitter",
                    }
                else
                    seen[key] = true
                    local system = assetPath
                    if api.LoadAsset then
                        system = api.LoadAsset(assetPath)
                    end
                    if not system then
                        out.skipped[#out.skipped + 1] = {
                            index = i,
                            id = spec.id,
                            reason = "failed to load asset " .. tostring(assetPath),
                        }
                    else
                        local rot = toRotTable(spec.rotation_deg or spec.rotation)
                        local scale = spec.scale and toVecTable(spec.scale) or { X = 1.0, Y = 1.0, Z = 1.0 }
                        local comp = api.SpawnSystemAtLocation(world, system, pos, rot, scale, false, true)
                        if comp and (not comp.IsValid or comp:IsValid()) then
                            local tex = nil
                            if isValidAssetPath(spec.sprite_texture) and api.LoadAsset then
                                local okT, loaded = pcall(api.LoadAsset, spec.sprite_texture)
                                if okT then tex = loaded end
                            end
                            NiagaraFx.applyParameters(comp, spec.params, scale, tex)
                            local handle = {
                                id = spec.id or ("emitter_" .. i),
                                template = spec.template,
                                asset = assetPath,
                                component = comp,
                            }
                            out.spawned[#out.spawned + 1] = handle
                            if loopingSteam(game, schema, spec) then
                                out.steam = out.steam or {}
                                out.steam[#out.steam + 1] = handle
                            end
                        else
                            out.skipped[#out.skipped + 1] = {
                                index = i,
                                id = spec.id,
                                reason = "SpawnSystemAtLocation returned nil",
                            }
                        end
                    end
                end
            end
        end
    end
    if out.steam then
        local ok, address = pcall(worldAddress, world)
        if ok and address and address ~= 0 then
            out.owner = address
        else
            out.steam = nil
        end
    end
    return out
end

-- A new world can reuse a scenario name. Check the current world before
-- touching even IsValid on any component left behind by the previous one.
local function ownsComponents(handles, world)
    if not handles.owner then return true end
    local ok, address = pcall(worldAddress, world)
    if ok and address == handles.owner then return true end
    handles.steam, handles.spawned = nil, {}
    return false
end

local function checkSteam(handle)
    local comp = handle.component
    if not comp:IsValid() then return false end
    local active = comp:IsActive()
    if active == true then
        handle.restarting = nil
        return true
    end
    -- A restart must show activity at the next poll. Retire an unresponsive
    -- component instead of activating it again every tick.
    if active ~= false or handle.restarting then return false end
    handle.restarting = true
    return comp:Activate(true) ~= false
end

--- The existing world tick drives these few handles. The native steam
--- finishes after several seconds even with auto-destroy disabled.
function NiagaraFx.tickSteam(handles, world)
    local steam = handles.steam
    if not steam or not ownsComponents(handles, world) then return end
    for i = #steam, 1, -1 do
        local ok, keep = pcall(checkSteam, steam[i])
        if not ok or not keep then
            steam[i] = steam[#steam]
            steam[#steam] = nil
        end
    end
    if #steam == 0 then handles.steam = nil end
end

local function release(comp)
    if comp.IsValid and not comp:IsValid() then return false end
    if comp.Deactivate then pcall(function() comp:Deactivate() end) end
    if comp.K2_DestroyComponent then
        pcall(function() comp:K2_DestroyComponent(comp) end)
    elseif comp.DestroyComponent then
        pcall(function() comp:DestroyComponent() end)
    end
    return true
end

--- Cleanly deactivate/destroy all spawned Niagara handles.
function NiagaraFx.cleanup(handles, world)
    if type(handles) ~= "table" then return 0 end
    handles.steam = nil
    if not ownsComponents(handles, world) then return 0 end
    local count = 0
    local list = handles.spawned or handles
    for i = #list, 1, -1 do
        local item = list[i]
        local comp = type(item) == "table" and (item.component or item) or nil
        if comp then
            local ok, released = pcall(release, comp)
            if ok and released then count = count + 1 end
        end
        list[i] = nil
    end
    return count
end

return NiagaraFx
