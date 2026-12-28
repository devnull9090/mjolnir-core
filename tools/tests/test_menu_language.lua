-- Rendering follows the local game without changing menu IDs or the labels
-- that mods persist in the shared registry.
local dir = "mods/MJOLNIRLobby/Scripts/"
local code = "en"
local L = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function() return code end)
local registry = {}
local env = setmetatable({
    MJOLNIRLocale = L,
    ModRef = {
        GetSharedVariable = function(_, key) return registry[key] end,
        SetSharedVariable = function(_, key, value) registry[key] = value end,
    },
}, { __index = _G })
env._G = env
local function module(name) return assert(loadfile(dir .. name .. ".lua", "t", env))() end
local Menu, Corner, Tools = module("menu_api"), module("corner_menu"), module("pause_tools")
local Split, json, build = module("splitscreen"), module("json"), module("buildline")
local history = { variant = "slayer", title = "¡José! 100%", modeTitle = "SLAYER", endedAt = 100 }
local options = Split.options(json, "", nil, false, "game/Binaries/WinGDK/ue4ss")
local split = { options = options, managed = function() return true end }
local view = module("split_menu")({ log = function() end }, split, {})
assert(Menu.register("MJOLNIRArmory.open", "ARMORY"))
assert(Menu.label("MJOLNIRArmory.open") == "ARMORY")
assert(Corner.lastMultiplayer(history, 110) == "LAST MULTIPLAYER\n¡José! 100%   /   SLAYER")
assert(options.warning:find("black screen"))
assert(build.text("mods"):find("MJOLNIR MULTIPLAYER"))
code = "es-ES"
assert(L.refresh())
assert(options.warning:find("pantalla"))
assert(view.status():find("SOLO LOCAL"))
assert(Menu.label("MJOLNIRArmory.open") == "ARMERÍA")
assert(Menu.register("ThirdParty.open", "ARMORY"))
assert(Menu.label("ThirdParty.open") == "ARMORY")
assert(not registry["MJOLNIR.menu.v1"]:find("ARMERÍA"))
assert(Corner.lastMultiplayer(history, 110) == "ÚLTIMA PARTIDA\n¡José! 100%   /   ASESINO")
assert(build.text("mods"):find("MJOLNIR MULTIJUGADOR"))
local actions = Tools.actions({ feature = function(id) return id == "mixer" end, owner = function() end })
assert(actions[1].command == "mjolnir_sounds" and actions[1].label == "MEZCLADOR DE AUDIO")
code = "en"
assert(L.refresh() and Menu.label("MJOLNIRArmory.open") == "ARMORY")
assert(options.warning:find("black screen") and build.text("mods"):find("MJOLNIR MULTIPLAYER"))
print("OK: main and pause menus, third-party labels, split screen and game-language changes")
