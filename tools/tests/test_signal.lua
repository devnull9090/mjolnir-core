-- Run with Lua 5.4. Check runtime role selection and the pre-camera lobby gate.
local folder = "mods/MJOLNIRSignal/Scripts/"
local cast = dofile(folder .. "cast.lua")
local function role(name, a)
    return { Name = { ToString = function() return name end }, Guid = { A = a, B = 2, C = 3, D = 4 } }
end
local roles = { role("Relay", 1), role("Player", 2) }
local actor = {
    GetSequence = function() return { MovieScene = { Possessables = roles } } end,
    AddBinding = function(self, id, performer, allowAsset)
        assert(id.SequenceID == 0 and id.ResolveParentIndex == -1)
        assert(allowAsset == false)
        self.bound = { id.Guid.A, performer }
    end,
}
local body = {}
cast.bind(actor, "Player", body)
assert(actor.bound[1] == 2 and actor.bound[2] == body)
roles[2] = role("Player", 32)
cast.bind(actor, "Player", body)
assert(actor.bound[1] == 32, "a new editor GUID must work")
assert(not pcall(cast.bind, actor, "Absent", body))
roles[3] = role("Player", 33)
assert(not pcall(cast.bind, actor, "Player", body), "ambiguous performer accepted")

local function object(fields)
    fields = fields or {}
    function fields:IsValid() return true end
    function fields:GetAddress() return self end
    return fields
end
local world = object({
    GameState = { PlayerArray = { {} } }, AuthorityGameMode = object(),
    GetFName = function() return { ToString = function() return "BGL" end } end,
})
local pc = object({ Pawn = object(), GetWorld = function() return world end })
local players = { { PlayerController = pc } }
local engine = object({ GameViewport = { GameInstance = { LocalPlayers = players } } })
local commands, delayed, tick, hooks, calls = {}, nil, nil, 0, 0
local lib = object({
    ExecuteConsoleCommand = function(_, _, command) commands[#commands + 1] = command end,
})
local frame = object()
local reply, hints = {}, {}
local env = setmetatable({
    FindFirstOf = function() return engine end,
    StaticFindObject = function(path) return path:find("ReceiveTick") and frame or lib end,
    ExecuteInGameThreadWithDelay = function(_, callback) delayed = callback end,
    RegisterHook = function(_, callback) tick, hooks = callback, hooks + 1 return hooks end,
    os = { time = function() return 1000 end },
    io = { open = function(path, mode)
        assert(path == "Mods/MJOLNIRLobby/native/auto_state.txt" and mode == "r")
        local i = 0
        return { lines = function() return function() i = i + 1 return reply[i] end end,
            close = function() end }
    end },
    dofile = function(path)
        if path == folder .. "cue.lua" then
            return { hide = function() end, show = function(_, _, hint) hints[#hints + 1] = hint end }
        end
        assert(path == folder .. "cast.lua")
        return { localSpartan = function() calls = calls + 1 error("reached casting") end }
    end,
    print = function() end,
}, { __index = _G })
local signal = assert(loadfile(folder .. "signal.lua", "t", env))()
local flags = {}
signal.controls = {
    feature = function(name, value) flags[name] = value end,
    owner = function() return nil end,
}
local function start()
    assert(signal.play("Mods/"):match("starting"))
    assert(flags.signalLive and not flags.cutscene)
    tick({ get = function() return pc end })
end
assert(signal.play("Mods/", "unknown"):match("choose standard"))
assert(signal.play("Mods/", "amber", "c"):match("choose take"))
assert(#commands == 0)
start()
assert(signal.play("Mods/"):match("already running"))
local first = delayed
signal.stop()
assert(not flags.signalLive and not flags.cutscene)
start()
first()
assert(signal.status():match("starting"), "stale callback cancelled the next run")
assert(flags.signalLive)
local function respond(lines)
    reply = lines
    delayed()
    assert(signal.status():find("error |", 1, true))
    assert(not flags.signalLive and not flags.cutscene, "failed start left camera tools blocked")
end
respond({ "at=1000", "frontend=0", "world=BGL", "public=1", "players=1" })
assert(hints[1] == "Host private Slayer alone")
for _, bad in ipairs({ "at=999", "frontend=1", "world=OTHER", "public=1", "players=2" }) do
    start()
    respond({ "at=1000", "frontend=0", "world=BGL", "public=0", "players=1", bad })
end
local private = { "at=1000", "frontend=0", "world=BGL", "public=0", "players=1" }
players[2] = {}
start()
respond(private)
players[2] = nil
world.GameState.PlayerArray[2] = {}
start()
respond(private)
world.GameState.PlayerArray[2] = nil
assert(calls == 0)
start()
respond(private)
assert(calls == 1 and hooks == 1)
for _, cmd in ipairs(commands) do assert(cmd == "mjolnir_auto state", "locked camera too early") end
print("Signal role rebinding, cancellation and solo lobby checks passed")
