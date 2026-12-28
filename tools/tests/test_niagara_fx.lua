-- Offline pure Lua 5.4 coverage: lua tools/tests/test_niagara_fx.lua
local NiagaraFx = dofile("mods/MJOLNIRLevelLoader/Scripts/niagara_fx.lua")

local presets = {
    "NS_CE_Waterfall",
    "NS_CE_Steam",
    "NS_CE_Sparks",
    "NS_CE_TeleporterBeam",
    "NS_CE_EnergyRibbon",
    "NS_CE_LensFlare",
    "NS_CE_Explosion",
}

for _, preset in ipairs(presets) do
    assert(NiagaraFx.TEMPLATES[preset], "missing preset " .. preset)
end

local function makeMockApi()
    local calls = { loaded = {}, spawned = {} }
    local api = {}
    function api.LoadAsset(path)
        calls.loaded[#calls.loaded + 1] = path
        return { asset = path }
    end
    function api.SpawnSystemAtLocation(world, system, pos, rot, scale, autoDestroy, autoActivate)
        local comp = {
            world = world,
            system = system,
            pos = pos,
            rot = rot,
            scale = scale,
            autoDestroy = autoDestroy,
            autoActivate = autoActivate,
            floats = {},
            colors = {},
            vecs = {},
            destroyed = false,
            deactivated = false,
        }
        function comp:SetVariableFloat(name, value) self.floats[name] = value end
        function comp:SetVariableLinearColor(name, value) self.colors[name] = value end
        function comp:SetVariableVec3(name, value) self.vecs[name] = value end
        function comp:Deactivate() self.deactivated = true end
        function comp:DestroyComponent() self.destroyed = true end
        calls.spawned[#calls.spawned + 1] = comp
        return comp
    end
    return api, calls
end

-- Build specs for all 7 canonical templates
local specs = {}
for i, preset in ipairs(presets) do
    specs[#specs + 1] = {
        id = "fx_" .. i,
        template = preset,
        position_cm = { i * 100.0, -50.0, 250.0 },
        rotation_deg = { 0.0, i * 15.0, 0.0 },
        scale = { 1.0, 1.0, 1.5 },
        params = {
            Color = { 0.3, 0.7, 1.0, 0.9 },
            SpawnRate = 40.0 + i,
            Lifetime = 1.5,
            SpriteScale = 1.25,
            VelocityScale = 1.4,
            EmissiveBoost = 3.0,
        },
    }
end

-- Invalid specs must be rejected cleanly without throwing
local badNaN = {
    id = "bad_nan",
    template = "NS_CE_Steam",
    position_cm = { 0 / 0, 0, 0 },
}
local badPath = {
    id = "bad_path",
    system_asset = "/Game/MJOLNIR/VFX/../../Evil",
    position_cm = { 0, 0, 0 },
}
local badNegParam = {
    id = "bad_rate",
    template = "NS_CE_Sparks",
    position_cm = { 10, 20, 30 },
    params = { SpawnRate = -5.0 },
}

assert(not NiagaraFx.validateSpec(badNaN))
assert(not NiagaraFx.validateSpec(badPath))
assert(not NiagaraFx.validateSpec(badNegParam))

local allSpecs = {}
for _, s in ipairs(specs) do allSpecs[#allSpecs + 1] = s end
allSpecs[#allSpecs + 1] = badNaN
allSpecs[#allSpecs + 1] = badPath
allSpecs[#allSpecs + 1] = badNegParam

local api, calls = makeMockApi()
local result = NiagaraFx.spawnEmitters({ name = "MockWorld" }, allSpecs, api)
assert(#result.spawned == #presets, "expected all 7 presets spawned")
assert(#result.skipped == 3, "expected 3 invalid specs skipped")
assert(#calls.loaded == #presets)

local first = result.spawned[1].component
assert(first.floats["User.SpawnRate"] == 41.0)
assert(first.floats["User.Lifetime"] == 1.5)
assert(first.floats["User.SpriteScale"] == 1.25)
assert(first.floats["User.VelocityScale"] == 1.4)
assert(first.floats["User.EmissiveBoost"] == 3.0)
assert(math.abs(first.colors["User.Color"].B - 1.0) < 1e-6)
assert(first.vecs["User.Scale"].Z == 1.5)

local cleaned = NiagaraFx.cleanup(result)
assert(cleaned == #presets)
assert(first.deactivated and first.destroyed)

local staleTouched = false
local staleHandles = {
    spawned = {
        {
            component = {
                IsValid = function() return false end,
                Deactivate = function() staleTouched = true end,
                K2_DestroyComponent = function() staleTouched = true end,
            },
        },
    },
}
assert(NiagaraFx.cleanup(staleHandles) == 0)
assert(not staleTouched, "stale invalid handle must not be touched")

-- Dedup + MAX_EMITTERS_PER_MAP (48) enforcement
local manySpecs = {}
for k = 1, 60 do
    manySpecs[#manySpecs + 1] = {
        id = "cap_" .. k,
        template = "NS_CE_Sparks",
        position_cm = { k * 100.0, 0.0, 0.0 },
    }
end
-- Colocated duplicate at k=1 position
manySpecs[#manySpecs + 1] = {
    id = "dup_1",
    template = "NS_CE_Sparks",
    position_cm = { 100.0, 0.0, 0.0 },
}
local capApi = makeMockApi()
local capRes = NiagaraFx.spawnEmitters({ name = "MockWorld" }, manySpecs, capApi)
assert(#capRes.spawned == NiagaraFx.MAX_EMITTERS_PER_MAP, "expected 48 emitter cap")
assert(#capRes.skipped == (61 - NiagaraFx.MAX_EMITTERS_PER_MAP), "expected 13 skipped")

-- UE4SS FName wrapping (callable table/userdata, not only function) & invalid component guard
local fnameSeen = {}
_G.FName = setmetatable({}, { __call = function(_, s) return { __fname = s } end })
local fnameComp = {
    IsValid = function() return true end,
    SetVariableFloat = function(_, k, v) fnameSeen[#fnameSeen + 1] = { "f", k, v } end,
    SetVariableLinearColor = function(_, k, v) fnameSeen[#fnameSeen + 1] = { "c", k, v } end,
    SetVariableVec3 = function(_, k, v) fnameSeen[#fnameSeen + 1] = { "v", k, v } end,
}
local fnameApplied = NiagaraFx.applyParameters(fnameComp, {
    SpawnRate = 12.0,
    Color = { 0.2, 0.4, 0.8, 1.0 },
}, { 2.0, 2.0, 2.0 })
_G.FName = nil
assert(fnameApplied == 3, "expected 3 FName-wrapped parameters applied")
assert(type(fnameSeen[1][2]) == "table" and fnameSeen[1][2].__fname == "User.SpawnRate")
assert(type(fnameSeen[2][2]) == "table" and fnameSeen[2][2].__fname == "User.Color")
assert(type(fnameSeen[3][2]) == "table" and fnameSeen[3][2].__fname == "User.Scale")
assert(NiagaraFx.applyParameters({ IsValid = function() return false end }, { SpawnRate = 1.0 }, nil) == 0)

-- Lexical scoping & 200-local guard on MJOLNIRLevelLoader main.lua
local mainChunk, loadErr = loadfile("mods/MJOLNIRLevelLoader/Scripts/main.lua")
assert(mainChunk ~= nil, "main.lua failed Lua 5.4 loadfile: " .. tostring(loadErr))
local mainSrc = assert(io.open("mods/MJOLNIRLevelLoader/Scripts/main.lua", "rb")):read("*a"):gsub("\r\n", "\n")
local declPos = mainSrc:find("\nlocal Effects\n", 1, true)
local clearPos = mainSrc:find("\nlocal function clearActors%(%)")
assert(declPos and clearPos and declPos < clearPos, "local Effects must be forward-declared before clearActors()")
assert(not mainSrc:find("\nlocal Effects%s*="), "main.lua must not shadow forward-declared local Effects")

-- Sprite texture binding via User.SpriteTexture when sprite_texture is a /Game/ asset path
local texBound
local texApi = makeMockApi()
local origSpawn = texApi.SpawnSystemAtLocation
texApi.SpawnSystemAtLocation = function(w, sys, pos, rot, scale, autoDestroy, autoActivate)
    local comp = origSpawn(w, sys, pos, rot, scale, autoDestroy, autoActivate)
    comp.SetVariableTexture = function(_, k, v)
        if k == "User.SpriteTexture" then texBound = v end
    end
    return comp
end
local texRes = NiagaraFx.spawnEmitters({ name = "MockWorld" }, {
    {
        id = "tex_1",
        template = "NS_CE_TeleporterBeam",
        position_cm = { 10, 20, 30 },
        sprite_texture = "/Game/MJOLNIR/VFX/T_Mancannon.T_Mancannon",
        params = { SpawnRate = 10.0 },
    },
}, texApi)
assert(#texRes.spawned == 1)
assert(type(texBound) == "table" and texBound.asset == "/Game/MJOLNIR/VFX/T_Mancannon.T_Mancannon", "User.SpriteTexture bound from loaded sprite_texture asset")

-- Simulate the end of the native steam burst. Each poll runs on the
-- existing 1.5 s world tick. No new spawn or load is needed for a restart.
local world = { GetAddress = function() return 123 end }
local schema = "mjolnir-niagara-vfx-v1"
local function steamSpec(x)
    return {
        template = "NS_CE_Steam", system_asset = NiagaraFx.TEMPLATES.NS_CE_Steam,
        tag_class = "effe", position_cm = { x, 0, 0 },
    }
end

local function spawn(game, revision, emitters, owner)
    local backend, observed = makeMockApi()
    local handles = NiagaraFx.spawnEmitters(owner or world, emitters, backend, game, revision)
    for _, c in ipairs(observed.spawned) do
        c.active, c.checks, c.activations = true, 0, 0
        function c:IsValid() return not self.destroyed end
        function c:IsActive()
            self.checks = self.checks + 1
            return self.active
        end
        function c:Activate(reset)
            self.activations = self.activations + 1
            self.reset = reset
            self.active = true
        end
    end
    return handles, observed.spawned[1], observed
end

local steam, vent, observed = spawn("halo2", schema, { steamSpec(1), steamSpec(1), steamSpec(2) })
assert(#steam.steam == 2 and #steam.skipped == 1)
local other = observed.spawned[2]
for tick = 1, 18 do
    if tick % 3 == 0 then vent.active = false end
    NiagaraFx.tickSteam(steam, world)
    assert(vent.activations == math.floor(tick / 3) and vent.active)
    assert(other.activations == 0, "an active vent must keep playing")
end
assert(vent.reset and vent.checks == 18 and #observed.spawned == 2 and #observed.loaded == 2)
assert(NiagaraFx.cleanup(steam, world) == 2 and other.destroyed and vent.destroyed)
NiagaraFx.tickSteam(steam, world)
assert(vent.checks == 18 and NiagaraFx.cleanup(steam, world) == 0)

-- Ordinary one-shots, custom assets and other games stay out of the poll.
local function untracked(game, revision, spec, owner)
    local handles, c = spawn(game, revision, { spec }, owner)
    c.active = false
    NiagaraFx.tickSteam(handles, world)
    assert(not handles.steam and c.checks == 0 and c.activations == 0)
end
for _, game in ipairs({ "halo1", "halo3", "haloreach", "halo4", "halo2a" }) do
    untracked(game, schema, steamSpec(1))
end
untracked("halo2", schema, steamSpec(1), {}) -- No world identity
untracked("halo2", nil, steamSpec(1))
untracked("halo2", "next", steamSpec(1))
local custom = steamSpec(1)
custom.system_asset = "/Game/Other/Vent.Vent"
untracked("halo2", schema, custom)
for _, template in ipairs({ "NS_CE_Sparks", "NS_CE_Waterfall" }) do
    local native = steamSpec(1)
    native.template, native.system_asset = template, NiagaraFx.TEMPLATES[template]
    untracked("halo2", schema, native)
end
local particle = steamSpec(1)
particle.tag_class = "prt3"
untracked("halo2", schema, particle)
local explicit = steamSpec(1)
explicit.looping = false
untracked("halo2", schema, explicit)
explicit.looping = true
local opted, optedVent = spawn("halo2", "next", { explicit })
optedVent.active = false
NiagaraFx.tickSteam(opted, world)
assert(optedVent.activations == 1)

-- One failed activation ends polling for that handle. A dying component
-- must not prevent sibling cleanup.
local failing, _, f = spawn("halo2", schema, {
    steamSpec(1), steamSpec(2), steamSpec(3), steamSpec(4), steamSpec(5), steamSpec(6),
})
local stuck, throws, stale, refused, unreadable, healthy = table.unpack(f.spawned)
for _, c in ipairs(f.spawned) do c.active = false end
function stuck:Activate() self.activations = self.activations + 1 end
function throws:Activate() self.activations = self.activations + 1; error("stopped") end
function stale:IsValid() self.checks = self.checks + 1; error("gone") end
function refused:Activate() self.activations = self.activations + 1; return false end
function unreadable:IsActive() self.checks = self.checks + 1; return nil end
for _ = 1, 50 do NiagaraFx.tickSteam(failing, world) end
assert(stuck.activations == 1 and stuck.checks == 2)
assert(throws.activations == 1 and throws.checks == 1)
assert(stale.checks == 1 and stale.activations == 0)
assert(refused.activations == 1 and refused.checks == 1)
assert(unreadable.activations == 0 and unreadable.checks == 1)
assert(#failing.steam == 1 and healthy.activations == 1 and healthy.checks == 50)
assert(NiagaraFx.cleanup(failing, world) == 5 and healthy.destroyed and stuck.destroyed)
local invalid, expired = spawn("halo2", schema, { steamSpec(1) })
expired.destroyed = true
NiagaraFx.tickSteam(invalid, world)
assert(not invalid.steam and expired.checks == 0 and expired.activations == 0)

-- Even IsValid must not be called on the old world's handles after travel.
local replacement = { GetAddress = function() return 456 end }
for _, tickFirst in ipairs({ true, false }) do
    local old, saved = spawn("halo2", schema, { steamSpec(1) })
    function saved:IsValid() self.touched = true; return true end
    if tickFirst then NiagaraFx.tickSteam(old, replacement) end
    assert(NiagaraFx.cleanup(old, replacement) == 0)
    NiagaraFx.tickSteam(old, world)
    assert(not saved.touched and not old.steam and #old.spawned == 0)
end

-- Run the loader's real spawn and tick functions against a fake viewport.
-- Check the toggle and furnishing gates, including a missing world.
do
    local effects = { on = true, NiagaraFx = NiagaraFx }
    local current = {
        worldName = "map", furnished = true, tryFade = function() end,
        level = { game = "halo2", niagara_fx = { schema = schema, emitters = { steamSpec(1) } } },
    }
    local live, starts = world, 0
    function world:GetFullName() return "map" end
    local component = { active = false }
    function component:IsValid() return true end
    function component:IsActive() return self.active end
    function component:Activate(reset) self.active = reset end
    function component:K2_DestroyComponent() self.destroyed = true end
    local library = {}
    function library:SpawnSystemAtLocation()
        starts = starts + 1
        return component
    end
    local env = setmetatable({
        Current = current, Effects = effects, getWorld = function() return live end,
        findObject = function() return library end, resolveMesh = function(asset) return asset end,
        hookBreakables = function() end, Log = function() end,
    }, { __index = _G })
    local place = assert(mainSrc:match("\n(function Effects%.niagara%(world%).-\nend)\n"))
    local poll = assert(mainSrc:match("\n(local function tick%(%).-\nend)\n"))
    local tick = assert(load(place .. "\n" .. poll .. "\nreturn tick", "steam", "t", env))()
    effects.niagara(world)
    effects.on = false
    tick()
    effects.on, current.dressing = true, true
    tick()
    current.dressing, live = false, nil
    tick()
    assert(not component.active)
    live = world
    tick()
    assert(component.active and starts == 1)
    effects.on = false
    effects.niagara(world)
    assert(component.destroyed and not current.niagaraHandles and starts == 1)
end

print("test_niagara_fx: ok")
