-- Run from repository root. No Unreal process or player's settings needed.
local core = "mods/MJOLNIRCore"
local Locale = dofile(core .. "/Scripts/Locale.lua")
local n = 0
local function eq(got, want)
    n = n + 1
    assert(got == want, tostring(got) .. " ~= " .. tostring(want))
end
local function read(path)
    local f = assert(io.open(path, "rb"))
    local bytes = f:read("*a")
    f:close()
    return bytes
end
for _, mod in ipairs({ "MJOLNIRHud", "MJOLNIRLobby", "MJOLNIRLevelLoader", "MJOLNIRTheater", "MJOLNIRArmory" }) do
    eq(read(core .. "/Scripts/Locale.lua"), read("mods/" .. mod .. "/Scripts/Locale.lua"))
end

local L = Locale.english()
eq(L.language, "en")
eq(L.upper("¡sí! Pingüino, cañón, Íñigo, François Π"), "¡SÍ! PINGÜINO, CAÑÓN, ÍÑIGO, FRANÇOIS Π")
eq(L.lower("ÁÉÍÓÚÜÑ-123.🤖"), "áéíóúüñ-123.🤖")
-- Reproduce the host process' Windows C library locale where supported.
-- On other platforms exercise the same round trip under the current one.
local previous = os.setlocale(nil, "ctype")
if previous then os.setlocale("English_United States.1252", "ctype") end
local folded = L.lower("PEÑA SÁBADO ÍÑIGO 日本語")
local title = L.upper("peña sábado íñigo 日本語")
if previous then os.setlocale(previous, "ctype") end
eq(folded, "peña sábado íñigo 日本語")
eq(title, "PEÑA SÁBADO ÍÑIGO 日本語")
eq(L.clip("año", 2), "a")
eq(L.clip("año", 3), "añ")
eq(L.clip("😄", 0), "")
eq(L.clip("😄", 3), "")
eq(L.clip("😄", 4), "😄")
eq(L.clip("😄", 5), "😄")
eq(L.winner("player", "Peña {player}%1"), "PEÑA {PLAYER}%1 WINS")
eq(L("test.label", "{name} - {name}", { name = "12%{name}" }), "12%{name} - 12%{name}")
eq(L.plural("test.players", 1, "{count} player", "{count} players"), "1 player")
eq(L.plural("test.players", 0, "{count} player", "{count} players"), "0 players")
eq(L.plural("test.players", 2, "{count} player", "{count} players"), "2 players")
eq(L.refresh(), false)
eq(Locale.load("mods/no_such_core", "es-419").language, "en")

local spanish = Locale.load(core, "es-419")
eq(spanish.language, "es-419")
eq(spanish.winner("team", "Red"), "GANA EL EQUIPO ROJO")
eq(spanish.winner("team", "Blue"), "GANA EL EQUIPO AZUL")
eq(spanish.winner("player", "Íñigo"), "GANA ÍÑIGO")
eq(spanish.winner("special", "covenant"), "GANA EL COVENANT")
eq(spanish.winner("draw"), "EMPATE")
eq(spanish.winner("team", "other", "legacy"), "legacy")
eq(spanish.winner(nil, nil, "OLD RESULT"), "OLD RESULT")
eq(spanish.mode("ctf", "CAPTURE THE FLAG"), "CAPTURAR LA BANDERA")
eq(spanish.mode("ctf", "CTF", "short"), "CTF")
eq(spanish.mode("custom_variant", "My Game"), "My Game")
eq(spanish.medal("multikill_x2", "Double Kill"), "Doble baja")
eq(spanish.medal("survival_20_in_a_row", "Killing Frenzy"), "Frenesí")
eq(spanish.medal("flag_scored", "Flag Capture"), "Bandera capturada")
eq(spanish.medal("custom_award", "My Award"), "My Award")
eq(spanish("missing", "Hello, {name}", { name = "José" }), "Hello, José")
spanish.messages["test.plural"] = { one = "{name} y {count} más", other = "{count} más con {name}" }
eq(spanish.plural("test.plural", 1, "one", "many", { name = "A" }), "A y 1 más")
eq(spanish.plural("test.plural", 2, "one", "many", { name = "B" }), "2 más con B")
eq(spanish("test.plural", "type mismatch"), "type mismatch")
eq(spanish.english().language, "en")
eq(L.winner("draw"), "DRAW") -- two independent clients
eq(Locale.load(core, "../es-419").language, "en")
eq(Locale.load(core, "unsupported").language, "en")

-- Automatic mode only talks to Unreal on a game-thread refresh. Treat the
-- UI language separately from audio, Steam and the regional number format.
local calls, reads, language, changes = 0, 0, "es_MX", 0
local generation = 1
local previous = StaticFindObject
StaticFindObject = function(path)
    eq(path, "/Script/Engine.Default__KismetInternationalizationLibrary")
    calls = calls + 1
    local current = generation
    return {
        IsValid = function() return current == generation end,
        GetCurrentLanguage = function()
            eq(current, generation)
            reads = reads + 1
            if not language then error("travel") end
            return { ToString = function() return language end }
        end
    }
end
local auto = Locale.load(core, "auto")
auto.onChange(function(id) eq(auto.language, id) changes = changes + 1 end)
eq(calls, 0)
eq(auto.refresh(), true)
eq(auto.language, "es-419")
eq(auto.winner("draw"), "EMPATE")
language = "ES-es"
eq(auto.refresh(), false)
language = "es"
eq(auto.refresh(), false)
language = nil
eq(auto.refresh(), false)
eq(auto.language, "es-419")
language = "en-GB"
eq(auto.refresh(), true)
eq(auto.winner("draw"), "DRAW")
eq(changes, 2)
eq(spanish.refresh(), false)
eq(spanish.winner("draw"), "EMPATE")
eq(Locale.load(core, "en").refresh(), false)
eq(reads, 5)
eq(calls, 1) -- same library, live language on each automatic refresh
generation = generation + 1
language = "es"
eq(auto.refresh(), true)
eq(calls, 2) -- reacquire a stale library after travel
eq(reads, 6)
eq(auto.winner("draw"), "EMPATE")
StaticFindObject = previous
print(("Language selection, English fallback and Spanish formatting: %d checks passed"):format(n))
