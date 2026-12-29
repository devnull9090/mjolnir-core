-- MJOLNIRLevelLoader's multiplayer switch tells the helmet hooks when a
-- MJOLNIR match starts and when anything else does (native/map_registry/
-- helmet_exports.md): the donor may be sent in our matches only, and every
-- machine that shows one needs the hooks.
local path = arg and arg[1] or "mods/MJOLNIRLevelLoader/Scripts/main.lua"
local f = assert(io.open(path, "rb"))
local source = f:read("*a"):gsub("\r\n", "\n")
f:close()
local text = assert(source:match("\n(local function loadMegaloSwitch%(%).-\nend)\n"), "loadMegaloSwitch not found")

local function arm(missing, cu4)
    local calls, hooks, files = {}, {}, {}
    local function nothing() end
    local env = setmetatable({
        MOD_DIR = "mod", Log = nothing, every = nothing, RegisterConsoleCommandHandler = nothing,
        GAME_TYPE_SLOTS = { [0] = "slayer", [5] = "forge" },
        readFile = function(name) return files[name] end,
        multiplayerLevel = function(code) return code and code:find("^MJ") and { title = code, variant = "slayer" } end,
        RegisterHook = function(name, fn)
            if cu4 and name:find(":SetAndStartGame", 1, true) then error("CU4") end
            hooks[name:match("[^:]+$")] = fn
        end,
        os = { remove = function(name) files[name] = nil end, clock = os.clock },
        io = { open = function() return nil end },
        Json = { decode = nothing }, VehicleSets = {},
        VariantSettings = dofile("mods/MJOLNIRLevelLoader/Scripts/variant_settings.lua"),
        Teams = { TEAM_GAMES = { team_slayer = true }, colors = function(get, paint) files.colors = type(get) .. " " .. paint end, warfare = { init = nothing, select = nothing },
            Script = { call = function() return true end } },
        dofile = function(name) return name == "mod\\Scripts\\helmet_mask.lua" and "3f" or name == "mod\\Scripts\\armor_paint.lua" and "painter"
            or name == "mod\\Scripts\\match_stamp.lua" and dofile("mods/MJOLNIRLevelLoader/Scripts/match_stamp.lua") end,
        package = { loadlib = function(_, name)
            if missing and name:find("helmet", 1, true) then return nil end
            return function(value)
                if name:find("helmet", 1, true) then
                    calls[#calls + 1] = name:match("[^_]+$") .. (value == nil and "" or " " .. tostring(value))
                    return true, "ok"
                elseif name:find("mjolnir_team_armor_", 1, true) then
                    files.override = name:match("[^_]+$")
                elseif name == "mjolnir_megalo_on" or name == "mjolnir_megalo_off" or name == "mjolnir_forge_on" then
                    calls[#calls + 1] = name:match("mjolnir_(.+)")
                end
            end
        end },
    }, { __index = _G })
    assert(load(text .. "\nloadMegaloSwitch()", "=loadMegaloSwitch", "t", env))()
    local function value(v) return { get = function() return { ToString = function() return v end } end } end
    return {
        files = files,
        host = function(code)
            if cu4 then hooks.SetAndBeginCampaign(nil, nil, value(code))
            else hooks.SetAndStartGame(nil, nil, nil, value(code)) end
        end,
        travel = function(url) hooks.ClientTravelInternal(nil, value(url)) end,
        said = function()
            local out = table.concat(calls, ", ")
            for i = #calls, 1, -1 do calls[i] = nil end
            return out
        end,
    }
end

local checks = 0
local function is(got, want)
    checks = checks + 1
    if got ~= want then error(("%q, not %q"):format(tostring(got), tostring(want)), 2) end
end

local game = arm()
is(game.files.colors, "function painter")                  -- and the colors players gave their armor
is(game.said(), "allowed 3f")                              -- once, for everyone, before any match
game.host("MJ01")
is(game.said(), "match true, megalo_on")
game.travel("/Game/Menu")                                  -- back at the menu
is(game.said(), "match false")
game.travel("/Game/X?ScenarioName=MJ02?InsertionPointIndex=0") -- a client in the host's fireteam
is(game.said(), "match true, megalo_on")
game.host("A10")                                           -- the campaign, a match before it
is(game.said(), "match false, megalo_off")
game.travel("/Game/X?ScenarioName=MJ03?InsertionPointIndex=5")
is(game.said(), "match true, forge_on")
game.files["mod\\pending_theater.txt"] = "MJ01\t2\tfilm\tslayer" -- a film: shown, not sent
game.host("MJ01")
is(game.said(), "match false, ready, megalo_on")

-- A DLL without the exports: the switch works as before.
game = arm(true)
game.host("MJ01")
is(game.said(), "megalo_on")
game.travel("/Game/Menu")
is(game.said(), "")

-- Firefight keeps the chosen set and donor. Only CU4 forces Classic.
for _, cu4 in ipairs({ false, true }) do
    game = arm(false, cu4)
    game.files["mod\\pending_variant.txt"] = "team_slayer"
    game.host("MJ01")
    is(game.files.override, cu4 and "on" or "off")
    game.travel("/Game/Menu")
    is(game.files.override, "off")
end

print("level loader helmets: " .. checks .. " checks passed")
