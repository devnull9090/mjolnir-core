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

print("Warfare Spanish HUD and protocol checks passed")
