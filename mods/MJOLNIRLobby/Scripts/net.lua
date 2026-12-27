-- MJOLNIR Lobby: messages between the host and its fireteam.
--
-- Two of the engine's own PlayerController RPCs carry them, so no new
-- replicated class is needed (docs/multiplayer_postgame.md):
--
--   client -> host   ServerExecRPC(Msg). Its body is compiled out of a
--                    Shipping build, so it does nothing; the host's hook
--                    reads Msg, and `self` is the sender's controller.
--   host -> client   ClientMessage(S, Type, MsgLifeTime) with Type
--                    "MJOLNIR". The engine prints a message only for the
--                    types None and Say, so ours stays off screen; the
--                    client's hook reads S.
--
-- A message is "MJOLNIR|<verb>|<field>|<field>...". The host handles its
-- own messages directly, and sends to itself through ServerExecRPC like any
-- client, so one handler serves both.

local Net = {}

local PREFIX = "MJOLNIR|"
local TYPE = "MJOLNIR"
local handlers = {}
local hooked = false
-- The log notes each verb's traffic when it starts or changes, not every
-- message: the vote is sent every second.
local lastReceived, lastSent = {}, {}
local log = function(msg) print("[MJOLNIR Lobby] " .. tostring(msg) .. "\n") end

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v
end

local function isLocal(pc)
    local ok, yes = pcall(function() return pc:IsLocalController() end)
    return ok and yes
end

--- The local player's controller, read through the engine (its first local
--- player): a few property reads, where FindAllOf("PlayerController") walks
--- every object in the game, ~19 ms on a converted map. Net.isHost ran that
--- walk for every message either hook saw, the level loader's relayed event
--- sounds included (playtest, 2026-10-03).
local Engine = nil
local function localController()
    if not valid(Engine) then
        Engine = FindFirstOf("GameEngine")
        if not valid(Engine) then return nil end
    end
    local ok, pc = pcall(function()
        return Engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
    end)
    if ok and valid(pc) then return pc end
    return nil
end

--- This machine runs the game the fireteam plays: the frontend's or the
--- map's game mode exists only on the host (and on a player alone).
function Net.isHost()
    local ok, yes = pcall(function()
        local pc = localController()
        return pc ~= nil and pc:GetWorld().AuthorityGameMode:IsValid()
    end)
    return ok and yes == true
end

--- Whether `text` is one of our messages with a handler here. Checked before
--- anything else in the hooks: the same message type carries the level
--- loader's event sounds and the HUD's match questions, which are not ours.
local function handled(text)
    if type(text) ~= "string" or text:sub(1, #PREFIX) ~= PREFIX then return false end
    local verb = text:sub(#PREFIX + 1):match("^([^|]*)")
    return verb ~= nil and handlers[verb] ~= nil
end

local function compose(verb, ...)
    local parts = { verb }
    for _, field in ipairs({ ... }) do
        parts[#parts + 1] = (tostring(field == nil and "" or field):gsub("[|\r\n]", "/"))
    end
    return PREFIX .. table.concat(parts, "|")
end

--- A connection's controller identity. Capture only its key before leaving
--- the RPC. Names may be shared or reused by players who rejoin.
function Net.controllerKey(pc)
    local ok, address = pcall(function() return pc:GetAddress() end)
    if ok and address then return tostring(address) end
end

local function dispatch(text, sender, controllerKey)
    if type(text) ~= "string" or text:sub(1, #PREFIX) ~= PREFIX then return end
    local fields = {}
    for field in (text:sub(#PREFIX + 1) .. "|"):gmatch("([^|]*)|") do fields[#fields + 1] = field end
    local verb = table.remove(fields, 1)
    local handler = handlers[verb]
    if not handler then return end
    local now = os.clock()
    if not lastReceived[verb] or now - lastReceived[verb] > 30 then
        log("messages: " .. tostring(verb) .. " received" .. (sender and (" from " .. sender) or " from the host"))
    end
    lastReceived[verb] = now
    -- Off the RPC: screens must not be pushed from inside the call.
    ExecuteInGameThread(function()
        local ok, err = pcall(handler, fields, sender, controllerKey)
        if not ok then log("message " .. tostring(verb) .. ": " .. tostring(err)) end
    end)
end

--- Handle `verb`: fn(fields, sender, controllerKey), sender being the player's name for a
--- message to the host, nil for one from the host.
function Net.on(verb, fn)
    handlers[verb] = fn
end

function Net.hook()
    if hooked then return true end
    hooked = pcall(function()
        RegisterHook("/Script/Engine.PlayerController:ServerExecRPC", function(self, msg)
            local okM, text = pcall(function() return msg:get():ToString() end)
            if not okM or not handled(text) or not Net.isHost() then return end
            local sender, key = "?", nil
            pcall(function()
                local pc = self:get()
                key = Net.controllerKey(pc)
                sender = pc.PlayerState:GetPlayerName():ToString()
            end)
            dispatch(text, sender, key)
        end)
        RegisterHook("/Script/Engine.PlayerController:ClientMessage", function(_, s, kind)
            local okK, name = pcall(function() return kind:get():ToString() end)
            if not okK or name ~= TYPE then return end
            local okS, text = pcall(function() return s:get():ToString() end)
            if okS and handled(text) and not Net.isHost() then dispatch(text, nil) end
        end)
    end)
    if not hooked then log("messages: could not hook the controller RPCs") end
    return hooked
end

--- To the host (from the host too).
function Net.toHost(verb, ...)
    local msg = compose(verb, ...)
    local pc = localController()
    if pc then pcall(function() pc:ServerExecRPC(msg) end) end
end

--- To one client's controller (on the host); true when sent.
function Net.toClient(pc, verb, ...)
    local msg = compose(verb, ...)
    local ok = pcall(function()
        if not (valid(pc) and not isLocal(pc) and valid(pc.Player) and valid(pc.PlayerState)) then error("not connected") end
        pc:ClientMessage(msg, FName(TYPE), 0)
    end)
    return ok
end

--- Whether `pc` is a connected client's controller: not this machine's own,
--- with a connection and a player state. A controller left over from the
--- previous world has neither, and a client RPC on one with no connection
--- would run here, on the host.
local function connected(pc)
    local ok, yes = pcall(function()
        return valid(pc) and not isLocal(pc) and valid(pc.Player) and valid(pc.PlayerState)
    end)
    return ok and yes == true
end

--- The world's players, from its game state: a key made of their player
--- states' addresses, which changes when anyone joins or leaves or the world
--- changes, and whether it lists anyone besides this machine's own local
--- players. nil when the game state cannot be read. Reading the array is
--- safe; PlayerState:GetOwner() on its entries crashed the host inside
--- UE4SS (2026-10-03), so the controllers themselves still come from
--- FindAllOf.
local function roster()
    local ok, key, count = pcall(function()
        local pc = localController()
        if not pc then error("no local controller") end
        local addresses = {}
        pc:GetWorld().GameState.PlayerArray:ForEach(function(_, element)
            addresses[#addresses + 1] = tostring(element:get():GetAddress())
        end)
        table.sort(addresses)
        return table.concat(addresses, ","), #addresses
    end)
    if not ok or type(key) ~= "string" then return nil end
    local okL, locals = pcall(function() return #Engine.GameViewport.GameInstance.LocalPlayers end)
    return key, not (okL and type(locals) == "number" and count <= locals)
end

--- Every connected fireteam client's controller (on the host).
---
--- FindAllOf("PlayerController") walks every object in the game, ~20 ms on a
--- converted map. Each send used to walk, and the host's public-session
--- message every 5 s made a 50-70 ms frame every 5.1 s on every host, with
--- clients or alone (docs/lua_native_audit.md). The walk's result is kept
--- until the world's players change (roster's key), so a joiner is found at
--- the next send, and nothing is walked while the host is alone. When the
--- game state cannot be read, a message the host repeats (`repeated`: the
--- post-game vote, every second, #232) reuses a walk up to
--- CONTROLLERS_SECONDS old, and any other walks again.
Net.CONTROLLERS_SECONDS = 2
Net.REPEATED = { vote = true, lobby = true }
local controllers = { list = {}, at = -100, key = nil }

function Net.clients(repeated)
    local key, others = roster()
    if key and not others then return {} end
    if key then
        if key ~= controllers.key then
            controllers.list, controllers.at, controllers.key = FindAllOf("PlayerController") or {}, os.clock(), key
        end
    elseif not repeated or os.clock() - controllers.at >= Net.CONTROLLERS_SECONDS then
        controllers.list, controllers.at, controllers.key = FindAllOf("PlayerController") or {}, os.clock(), nil
    end
    local out = {}
    for _, pc in ipairs(controllers.list) do
        if connected(pc) then out[#out + 1] = pc end
    end
    return out
end

--- To every connected fireteam client.
function Net.toClients(verb, ...)
    local msg = compose(verb, ...)
    local sent = 0
    for _, pc in ipairs(Net.clients(Net.REPEATED[verb])) do
        if pcall(function() pc:ClientMessage(msg, FName(TYPE), 0) end) then sent = sent + 1 end
    end
    if lastSent[verb] ~= sent then
        lastSent[verb] = sent
        log(string.format("messages: %s to %d client(s)", verb, sent))
    end
    return sent
end

return Net
