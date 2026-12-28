-- Exercise the same snapshots with localized UI and unchanged protocol IDs.
local core = "mods/MJOLNIRCore"
local L = dofile(core .. "/Scripts/Locale.lua").load(core, "es-419")
assert(L.language == "es-419")
local function identity(s) return s end
local function yes() return true end
local function noop() end
local env = setmetatable({ MJOLNIRLocale = L, FName = identity, FText = identity }, { __index = _G })
env._G = env
local function script(name)
    return assert(loadfile("mods/MJOLNIRHud/Scripts/" .. name .. ".lua", "t", env))()
end

local Warfare, Countdown, Zones = script("warfare"), script("warfare_countdown"), script("warfare_zones")
local player = {}
local s = { phase = 0, globals = { 0, 0, Warfare.RULES, -1, -1 }, connected = 1,
    players = { [0] = player }, score = { 7, 12 } }
assert(Warfare.describe(nil):find("GUERRA DE PELICANS"))
assert(Warfare.describe(s, 0):find("1 JUGADOR CONECTADO"))
s.connected, s.globals[4] = 3, 62
assert(Warfare.describe(s, 0):find("DESPLIEGUE EN 1:02  /  3 JUGADORES CONECTADOS"))
s.phase, s.insertion_seconds, s.elapsed_ticks, s.rate = 1, 60, 37 * 60, 60
player.stage = 2
assert(Warfare.describe(s, 0):find("ESPACIO PARA SALTAR"))
assert(Warfare.describe(s, 0, "F") == "INSERCIÓN  /  F PARA SALTAR  /  ZONAS DISPONIBLES EN 0:23")
assert(Countdown.view(s, 5, 4) == "DESPLIEGA")
player.stage = 3
assert(Warfare.describe(s, 0, "A"):find("A PARA ABRIR EL PARACAÍDAS"))
s.phase, player.stage, s.globals[4] = 2, 0, 37
assert(Countdown.view(s, 5, 0, 4) == "CAPTURA")
assert(Warfare.describe(s, 0) == "TIEMPO DE PARTIDA 0:37")
s.reinforcement, player.stage = { interval = 60, flight = 30 }, 2
assert(Warfare.describe(s, 0, "X"):find("0:23  /  X: SALTA AHORA"))
player.stage, s.globals[5] = 0, 12
s.sites = { { owner = 3 }, { owner = 3 }, { owner = 3 } }
assert(Warfare.describe(s, 0):find("RECUPERA UNA EN 0:12"))
s.phase, s.globals[5] = 3, 0
assert(Warfare.describe(s, 0):find("OPERACIÓN FALLIDA"))
s.sites[2].owner = 2
assert(Warfare.describe(s, 0):find("ROJO 7  :  12 AZUL"))

assert(Zones.look({ owner = 1 }).state == "ROJO")
assert(Zones.look({ owner = 2 }).state == "AZUL")
assert(Zones.look({ owner = 0, blue = true }).state == "CAPTURANDO")
assert(Zones.look({ owner = 2, red = true }).state == "NEUTRALIZANDO")
local contested = Zones.look({ owner = 1, red = true, blue = true, progress = 8 })
assert(contested.contested and contested.state == "EN DISPUTA" and contested.fill == .5)
assert(Zones.look({ owner = 2, covenant = true }).state == "BAJO ATAQUE")
assert(Zones.look({ owner = 3, blue = true }).state == "DESPEJANDO")

local Input, Flight = script("warfare_input"), script("warfare_instruments")
local jump, brake = Input.new().labels(0)
assert(jump == "ESPACIO" and brake == "MAYÚS")
local motion = { vx = -3, vy = 4, vz = -12, brake = true }
local speed, sink, bearing, height, direction = Flight.readout(motion, 82)
assert(speed == "47" and sink == "12" and bearing == "323° NO" and height == "82" and direction == "DESCENSO")
assert(select(3, Flight.readout({ vx = -10, vy = 0, vz = 1 })) == "270° O")
local Fit = script("text_fit")
local blocks = {}
local function widget()
    local item = { IsValid = yes, WidgetTree = {}, AddChildToCanvas = function() return widget() end,
        SetText = function(self, text) self.text = text end,
        SetRenderScale = function(self, scale) self.scale = scale.X end,
        ForceLayoutPrepass = function(self) self.passes = (rawget(self, "passes") or 0) + 1 end,
        GetDesiredSize = function(self)
            return { X = rawget(self, "width") or 20 * utf8.len(rawget(self, "text") or "") }
        end,
        GetSize = function(self) return { X = rawget(self, "width") } end,
        SetColorAndOpacity = function(self, color) self.color = color.SpecifiedColor end }
    return setmetatable(item, { __index = function() return noop end })
end
env.StaticFindObject = function() return { Create = widget } end
env.StaticConstructObject = function(_, _, name)
    blocks[name] = widget()
    return blocks[name]
end
local panel, pc = Flight.new(Fit), { GetAddress = function() return 8 end }
assert(panel.update(pc, 4, motion, 82, jump, brake, 72))
assert(blocks.Mode.text == "FRENANDO" and blocks.Track.text == "RUMBO  323° NO")
assert(blocks.Control.text:find("MAYÚS") and blocks.Opens.text == "ZONAS EN   1:12")
assert(blocks.Track.scale * blocks.Track:GetDesiredSize().X <= 175.001)
assert(blocks.Mode.scale == 1.18)
local amber = blocks.Mode.color
-- The tint follows the input state even if a translation uses the same label.
local glide = L.messages["warfare.flight.glide"]
L.messages["warfare.flight.glide"] = blocks.Mode.text
motion.brake = false
assert(panel.update(pc, 4, motion, 82, jump, brake, 72))
assert(blocks.Mode.text == "FRENANDO" and blocks.Mode.color ~= amber)
L.messages["warfare.flight.glide"] = glide
assert(panel.update(pc, 3, motion, 77, "RB"))
assert(blocks.Mode.text == "CAÍDA LIBRE" and blocks.Control.text == "RB  ABRIR PARACAÍDAS")
assert(blocks.Mode.scale * blocks.Mode:GetDesiredSize().X <= 205.001)
assert(blocks.Control.scale * blocks.Control:GetDesiredSize().X <= 390.001)
assert(panel.update(pc, 4, motion, 77, "RB"))
assert(blocks.Mode.scale == 1.18, "a shorter flight mode restores the normal magnification")

local Map = script("tactical_map")
local tick, pad = 1, false
local match = { code = "PWR", variant = "warfare", players = {},
    warfare = { snapshot = { instance = "144" } } }
local fields = setmetatable({ IsValid = yes, SetVisibility = noop }, { __index = function(self, name)
    local part = widget()
    part.Slot = widget()
    self[name] = part
    return part
end })
env.StaticFindObject = function()
    return { MakeSoftObjectPath = noop, Conv_SoftObjPathToSoftObjRef = noop, LoadAsset_Blocking = widget }
end
local function read()
    return string.format([[warfare-map 1
ready 1
status 2
instance 144
tick %d
sampled_ms %d
layout 3
team 0
local_index 0
local_user 0
phase 2
score 10 20
bounds -1000 -1000 1000 1000
marker self 65536 0 0 0 90
marker capture 0 1 -55 0 0
marker base 0 0 45 10 0
marker player 65538 0 10 10 90
end 4
]], tick, tick * 1000)
end
fields.CloseHint.Slot.width, fields.Label3.Slot.width = 720, 240
local map = Map.new({
    fit = Fit,
    now = function() return tick end, match = function() return match end, hidden = noop, blocked = noop,
    localIndex = function() return 0 end, createWidget = function() return fields end,
    gamepad = function() return pad end, displayName = identity, read = read, pump = noop,
})
map.toggle()
map.tick()
assert(fields.RedScore.text == "ROJO  --" and fields.Site0.text == "A   /   EN ESPERA")
assert(fields.CloseHint.text:find("CERRAR MAPA") and fields.Scale.text:find("NORTE ARRIBA"))
tick = 2
map.tick()
assert(fields.LiveStatus.text == "TELEMETRÍA EN VIVO" and fields.TeamStatus.text == "EQUIPO ROJO")
assert(fields.RedScore.text == "ROJO  010" and fields.BlueScore.text == "AZUL  020")
assert(fields.Site0.text == "A   /   AZUL" and fields.Position.text == "SECTOR C3  /  0, 0 M")
assert(fields.Label0.text == "TÚ" and fields.Label2.text == "BASE ROJA" and fields.Label3.text == "COMPAÑERO")
local hint = L.messages["warfare.map.close_pad"]
L.messages["warfare.map.close_pad"] = hint .. string.rep("   EQUIPO", 8)
tick, pad = 3, true
match.players[2] = { name = "ROJO {score} Ñ" }
map.cycleZoom()
map.tick()
assert(fields.Label3.text == "ROJO {score} Ñ")
assert(fields.CloseHint.text:find("VISTA") and fields.Scale.text == "SEGUIR 2x  /  1000 M DE ANCHO")

assert(fields.CloseHint.scale * fields.CloseHint:GetDesiredSize().X <= 716.001)
assert(fields.Label3.scale * fields.Label3:GetDesiredSize().X <= 236.001)
L.messages["warfare.map.close_pad"] = hint
tick, pad = 4, false
match.players[2] = { name = "Ñ" }
map.tick()
assert(fields.Label3.text == "Ñ" and fields.Label3.scale == 1)
assert(fields.CloseHint.passes == 3, "only the two changes of input device remeasure the hint")

local tiles = Zones.new({ fit = Fit, createWidget = function() return fields end })
fields.Zone0Head.width = 680
s.phase = 2
tiles.tick(s, nil, nil, false, 5)
assert(fields.Zone0Head.scale == 0.5)
fields.Zone0Head.width, s.sites[1].owner = 120, 1
tiles.tick(s, nil, nil, false, 6)
assert(fields.Zone0Head.scale == 1 and fields.Zone0State.text == "ROJO")

print("Warfare Spanish HUD and protocol checks passed")
