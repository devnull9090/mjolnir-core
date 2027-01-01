-- MJOLNIR Bridge
--
-- A remote control for the running game.
--
-- Everything the other MJOLNIR mods do has to be typed at the in-game console
-- by a person sitting in front of the game. That makes any experiment needing
-- more than a couple of steps -- load a level, spawn a weapon, read a value,
-- compare it against what the packer wrote -- slow and easy to get wrong.
--
-- This mod turns those steps into something a tool outside the process can
-- drive. A client sends a request over the named pipe native\mjolnir_bridge.dll
-- serves (its name is in status.txt, "pipe <name>"); the mod runs it on the
-- game thread and the answer goes back the same way. UE4SS's Lua has no pipes
-- or sockets, so the DLL's thread holds the request until the bridge's async
-- loop takes it from memory.
--
-- Without the DLL, or for a client that predates the pipe, the transport is
-- files: request.txt in, response.txt out. That costs a disk round trip and a
-- poll on each side per call, and on a PC with Windows Defender's real-time
-- scan each read of a file just rewritten waits for the scan. With the pipe up
-- request.txt is still watched every 100 ms, as before, for clients that have
-- not moved to the pipe; that read is on the async thread, never the game's.
--
-- Wire format, both directions (LF only, body length in bytes so a body can
-- contain anything at all, including the header delimiter):
--
--     mjolnir-bridge 1
--     id 42
--     op lua              (requests only)
--     ok 1                (responses only)
--     bytes 17
--     --
--     print("hello")
--
-- Operations:
--   ping      -> current state, and proof the game thread is answering
--   console   -> run a UE console command through the local PlayerController
--   ui        -> read live game widgets or invoke an enabled button by name
--   lua       -> compile and run Lua on the game thread, return what it printed
--
-- `lua` is the one that matters. Tag values, ammo counts and pawn state are all
-- reachable by reflection but not through any fixed command, so the useful
-- shape is an eval, not a menu of verbs. The sandbox persists between requests,
-- so a helper defined in one call is still there in the next.

local PROTOCOL = 1

--------------------------------------------------------------------------------
-- Paths
--------------------------------------------------------------------------------

--- Absolute path to the bridge directory, derived from this script's location.
---
--- Relative paths would depend on the process working directory, which is the
--- executable's folder rather than UE4SS's, and is not something a mod should
--- have to assume. `debug.getinfo` gives the one path that is always right.
local function bridgeDirectory()
    local source = debug.getinfo(1, "S").source or ""
    local path = source:gsub("^@", ""):gsub("/", "\\")
    -- <ue4ss>\Mods\MJOLNIRBridge\Scripts\main.lua -> <ue4ss>
    local root = path
    for _ = 1, 4 do
        root = root:match("^(.*)\\[^\\]*$") or root
    end
    return root .. "\\mjolnir-bridge\\"
end

local DIR = bridgeDirectory()
local REQUEST = DIR .. "request.txt"
local RESPONSE = DIR .. "response.txt"
local STATUS = DIR .. "status.txt"

--------------------------------------------------------------------------------
-- The named pipe (native/bridge/mjolnir_bridge.c)
--------------------------------------------------------------------------------

--- { name, take, reply } once the DLL serves the pipe, else nil.
local Pipe = (function()
    local load = package and package.loadlib
    if not load then return nil end
    -- <ue4ss>\mjolnir-bridge\ -> <ue4ss>\Mods\MJOLNIRBridge\native\mjolnir_bridge.dll
    local dll = DIR:gsub("mjolnir%-bridge\\$", "") .. "Mods\\MJOLNIRBridge\\native\\mjolnir_bridge.dll"
    local listen = load(dll, "mjolnir_bridge_listen")
    local take = load(dll, "mjolnir_bridge_take")
    local reply = load(dll, "mjolnir_bridge_reply")
    local window_pos = load(dll, "mjolnir_bridge_window_pos")
    local capture = load(dll, "mjolnir_bridge_capture")
    if not (listen and take and reply) then return nil end
    local ok, name = pcall(listen)
    if not ok or type(name) ~= "string" then return nil end
    return { name = name, take = take, reply = reply, window_pos = window_pos, capture = capture }
end)()

-- Request latency is the poll. A check of the pipe is one C call that returns
-- nil and allocates nothing while no request waits, on UE4SS's async thread,
-- not the game's: so 25 ms. request.txt stays at 100 ms, as before, and the
-- status heartbeat at about a second.
local POLL_MS = Pipe and 25 or 100
local SECOND = math.floor(1000 / POLL_MS)
local FILE_EVERY = math.floor((Pipe and 1000 or 100) / POLL_MS)

--------------------------------------------------------------------------------
-- Wire format
--------------------------------------------------------------------------------

local function readFile(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local text = f:read("a")
    f:close()
    return text
end

--- Parse a message, or nil if it is not completely written yet.
---
--- The writer is another process, so a read can land mid-write. A short body is
--- how that shows up, and returning nil just means "try again next poll".
local function parseMessage(text)
    if not text then return nil end
    local headers, pos = {}, 1
    while true do
        local newline = text:find("\n", pos, true)
        if not newline then return nil end
        local line = text:sub(pos, newline - 1)
        pos = newline + 1
        if line == "--" then break end
        local key, value = line:match("^(%S+)%s*(.-)%s*$")
        if key then headers[key] = value end
    end
    local body = text:sub(pos)
    local want = tonumber(headers.bytes or "0") or 0
    if #body < want then return nil end
    return headers, body:sub(1, want)
end

local function encodeMessage(headers, body)
    body = body or ""
    local parts = { "mjolnir-bridge ", tostring(PROTOCOL), "\n" }
    for _, pair in ipairs(headers) do
        parts[#parts + 1] = pair[1] .. " " .. tostring(pair[2]) .. "\n"
    end
    parts[#parts + 1] = "bytes " .. tostring(#body) .. "\n--\n"
    parts[#parts + 1] = body
    return table.concat(parts)
end

local function writeMessage(path, headers, body)
    local f = io.open(path, "wb")
    if not f then return false end
    f:write(encodeMessage(headers, body))
    f:close()
    return true
end

--------------------------------------------------------------------------------
-- Reflection helpers, exposed to `lua` requests as `mj`
--------------------------------------------------------------------------------

local function safeName(object)
    if object == nil then return nil end
    local ok, name = pcall(function() return object:GetFullName() end)
    if ok and name then return name end
    return nil
end

local function describe(value)
    if value == nil then return "nil" end
    local kind = type(value)
    if kind == "string" or kind == "number" or kind == "boolean" then
        return tostring(value)
    end
    return safeName(value) or tostring(value)
end

--- The first local player's controller, read through the engine: a few
--- property reads, where FindAllOf("PlayerController") walks every object in
--- the game, ~20 ms on a converted map (200,000 objects, 2026-10-02).
--- After a world change FindFirstOf can still return the previous world's
--- controller, valid until garbage collection but no longer viewing anything;
--- the engine's local player always has the live one.
local Engine = nil
local function playerController()
    if not (Engine and Engine:IsValid()) then
        Engine = FindFirstOf("GameEngine")
        if not (Engine and Engine:IsValid()) then return nil end
    end
    local ok, pc = pcall(function()
        return Engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
    end)
    if ok and pc and pc:IsValid() then return pc end
    return nil
end

local function playerPawn()
    local controller = playerController()
    if not controller then return nil end
    local ok, pawn = pcall(function() return controller.Pawn end)
    if ok and pawn and pawn:IsValid() then return pawn end
    return nil
end

local function currentWorld()
    local controller = playerController()
    if controller then
        local ok, world = pcall(function() return controller:GetWorld() end)
        if ok and world and world:IsValid() then return world end
    end
    local okHelper, helpers = pcall(require, "UEHelpers")
    if okHelper and helpers and helpers.GetWorld then
        local ok, world = pcall(helpers.GetWorld)
        if ok and world and world:IsValid() then return world end
    end
    return nil
end

--- Every readable property of an object and its parent classes.
---
--- Returned as a table rather than printed so a caller can pick one value out
--- instead of parsing a dump. The class walk matters: what looks like a field
--- on a weapon is usually declared on a shared base.
local function properties(object)
    local values = {}
    if object == nil then return values end
    local okClass, class = pcall(function() return object:GetClass() end)
    if not okClass or not class or not class:IsValid() then return values end
    while class and class:IsValid() do
        pcall(function()
            class:ForEachProperty(function(property)
                local okName, name = pcall(function()
                    return property:GetFName():ToString()
                end)
                if not okName or not name or values[name] ~= nil then return end
                local okValue, value = pcall(function()
                    return object:GetPropertyValue(name)
                end)
                values[name] = okValue and describe(value) or "<unreadable>"
            end)
        end)
        local okSuper, super = pcall(function() return class:GetSuperStruct() end)
        class = (okSuper and super and super:IsValid()) and super or nil
    end
    return values
end

local function runConsole(command)
    command = (command or ""):gsub("^%s+", ""):gsub("%s+$", "")
    if command == "" then return false, "empty command" end

    local controller = playerController()
    if not controller then
        return false, "no live PlayerController -- the game is probably still at the menu"
    end

    local ok, err = pcall(function() controller:ConsoleCommand(command, true) end)
    if ok then return true, "dispatched: " .. command end

    local fallbackOk, fallbackErr = pcall(function()
        local library = StaticFindObject("/Script/Engine.Default__KismetSystemLibrary")
        local world = controller:GetWorld()
        if not library or not world or not world:IsValid() then
            error("KismetSystemLibrary or live World unavailable")
        end
        library:ExecuteConsoleCommand(world, command, controller)
    end)
    if fallbackOk then return true, "dispatched via Kismet fallback: " .. command end

    return false, string.format("dispatch failed: %s | fallback: %s",
        tostring(err), tostring(fallbackErr))
end

--------------------------------------------------------------------------------
-- Sandbox for `lua` requests
--------------------------------------------------------------------------------

local realPrint = print

local sandbox = {}
sandbox.mj = {
    pc = playerController,
    pawn = playerPawn,
    world = currentWorld,
    props = properties,
    name = safeName,
    describe = describe,
    console = runConsole,
    find = function(className)
        local ok, objects = pcall(FindAllOf, className)
        return (ok and objects) or {}
    end,
}
setmetatable(sandbox, { __index = _G })

local function runLua(source)
    local output = {}
    sandbox.print = function(...)
        local parts = {}
        for i = 1, select("#", ...) do
            parts[#parts + 1] = tostring((select(i, ...)))
        end
        local line = table.concat(parts, "\t")
        output[#output + 1] = line
        realPrint(line .. "\n")
    end

    local chunk, compileError = load(source, "@mjolnir-bridge", "t", sandbox)
    if not chunk then
        return false, "compile error: " .. tostring(compileError)
    end

    local results = table.pack(pcall(chunk))
    if not results[1] then
        output[#output + 1] = "error: " .. tostring(results[2])
        return false, table.concat(output, "\n")
    end
    for i = 2, results.n do
        output[#output + 1] = "= " .. describe(results[i])
    end
    return true, table.concat(output, "\n")
end

--------------------------------------------------------------------------------
-- State, refreshed on the game thread and reported by the poll thread
--------------------------------------------------------------------------------

local state = {
    refreshed = 0,
    world = "?",
    pawn = "?",
    controller = "no",
}
local refreshInFlight = false

local function refreshState()
    refreshInFlight = false
    state.refreshed = os.time()
    local world = currentWorld()
    state.world = world and (safeName(world) or "?") or "none"
    local pawn = playerPawn()
    state.pawn = pawn and (safeName(pawn) or "?") or "none"
    state.controller = playerController() and "yes" or "no"
end

local served = 0
-- The id of the request.txt request last taken. A pipe request never moves
-- it: request.txt keeps the last file request after it is answered, and
-- comparing it with `served` replayed that old request after every pipe
-- call (a stale "mjolnir_auto public on" relisted a private game,
-- 2026-11-25).
local fileServed = 0
local pending = nil
local polls = 0

--- Human-readable state, and the answer to a `ping`.
---
--- `refreshed` is the load-bearing field: it is stamped on the game thread, so
--- a value far behind `now` means the game is hung or loading, which is not
--- something the poll thread could tell you on its own.
local function statusText()
    return table.concat({
        "protocol " .. PROTOCOL,
        "now " .. os.time(),
        "refreshed " .. state.refreshed,
        "polls " .. polls,
        "served " .. served,
        "controller " .. state.controller,
        "world " .. state.world,
        "pawn " .. state.pawn,
        "pipe " .. (Pipe and Pipe.name or "none"),
    }, "\n")
end

local lastStatusWrite, lastStatusKey = 0, nil
local function writeStatus(force)
    local nowSec = os.time()
    local key = table.concat({
        served, state.controller, state.world, state.pawn, Pipe and Pipe.name or "none",
    }, "|")
    if not force and lastStatusKey == key and nowSec - lastStatusWrite < 5 then
        return
    end
    lastStatusKey = key
    lastStatusWrite = nowSec
    writeMessage(STATUS, { { "id", served } }, statusText())
end

--------------------------------------------------------------------------------
-- Request handling
--------------------------------------------------------------------------------

--- Where an answer goes: response.txt, or back down the pipe to the client
--- that asked (`serial` names it to the DLL).
local function fileResponder(headers, body) writeMessage(RESPONSE, headers, body) end
local function pipeResponder(serial)
    return function(headers, body)
        local message = encodeMessage(headers, body)
        local ok, kept, retry = pcall(Pipe.reply, serial, message)
        -- Too big for the DLL's buffer, which has grown to fit: once more.
        if ok and not kept and retry then pcall(Pipe.reply, serial, message) end
    end
end

local gameUI
local function serve(id, op, payload, respond)
    local ok, body
    if op == "ping" then
        refreshState()
        ok, body = true, statusText()
    elseif op == "console" then
        ok, body = runConsole(payload)
    elseif op == "lua" then
        ok, body = runLua(payload)
    elseif op == "ui" then
        if not gameUI then
            local root = DIR:gsub("mjolnir%-bridge\\$", "")
            gameUI = dofile(root .. "Mods\\MJOLNIRBridge\\Scripts\\game_ui.lua")
        end
        ok, body = gameUI(payload, playerController(), runConsole)
    elseif op == "window" then
        if not (Pipe and Pipe.window_pos) then
            ok, body = false, "mjolnir_bridge.dll does not export mjolnir_bridge_window_pos"
        else
            local screen, slot, cw, ch, top = (payload or ""):match("^(%S+)%s+(%S+)%s+(%d+)%s+(%d+)%s+(%d+)")
            local res = Pipe.window_pos(screen or "secondary", slot or "right", tonumber(cw) or 1906, tonumber(ch) or 1072, tonumber(top) or 300)
            ok, body = (type(res) == "string" and res:find('"ok":true', 1, true) ~= nil), tostring(res or "")
        end
    elseif op == "capture" then
        if not (Pipe and Pipe.capture) then
            ok, body = false, "mjolnir_bridge.dll does not export mjolnir_bridge_capture"
        else
            local outPath = (payload or ""):match("^%d%s+(.+)$")
            outPath = outPath or (DIR .. "capture.bmp")
            -- Older clients request a desktop fallback. Never capture anything
            -- beyond the game's own window, even if the background frame is blank.
            local res = Pipe.capture(outPath, 1)
            ok, body = (type(res) == "string" and res:find('"ok":true', 1, true) ~= nil), tostring(res or "")
        end
    else
        ok, body = false, "unknown op: " .. tostring(op)
    end

    respond({ { "id", id }, { "ok", ok and 1 or 0 } }, body)
    served = id
    pending = nil
end

local function serveSafely(id, op, payload, respond)
    local ok, err = pcall(serve, id, op, payload, respond)
    if not ok then
        -- Never leave `pending` set: one bad request would wedge the bridge for
        -- the rest of the session, and the caller would only see a timeout.
        pcall(respond, { { "id", id }, { "ok", 0 } }, "bridge error: " .. tostring(err))
        served = id
        pending = nil
    end
end

--- A request waiting on the pipe, handed to the game thread.
local function takeFromPipe()
    local ok, text, serial = pcall(Pipe.take)
    if not ok or not text then return end
    local respond = pipeResponder(serial)
    local headers, body = parseMessage(text)
    local id = headers and tonumber(headers.id or "")
    if not id then
        respond({ { "id", 0 }, { "ok", 0 } }, "bridge error: a malformed request")
        return
    end
    pending = id
    local op = headers.op or "ping"
    ExecuteInGameThread(function() serveSafely(id, op, body, respond) end)
end

--- Ignore whatever request file is lying around from a previous session.
---
--- Without this, the last command of the last run executes on startup, which is
--- both surprising and, if it was a level travel, disruptive.
local function adoptExistingRequest()
    local headers = parseMessage(readFile(REQUEST))
    local id = headers and tonumber(headers.id or "")
    if id then served, fileServed = id, id end
end

local function start()
    adoptExistingRequest()
    writeStatus(true)

    LoopAsync(POLL_MS, function()
        polls = polls + 1

        if not pending and Pipe then takeFromPipe() end

        if not pending and polls % FILE_EVERY == 0 then
            local headers, body = parseMessage(readFile(REQUEST))
            if headers then
                local id = tonumber(headers.id or "")
                if id and id ~= fileServed then
                    fileServed = id
                    pending = id
                    local op = headers.op or "ping"
                    ExecuteInGameThread(function() serveSafely(id, op, body, fileResponder) end)
                end
            end
        end

        if polls % SECOND == 0 then
            if not refreshInFlight then
                refreshInFlight = true
                ExecuteInGameThread(refreshState)
            end
            writeStatus()
        end

        return false
    end)
end

RegisterConsoleCommandHandler("mjolnir_bridge", function()
    ExecuteInGameThread(function()
        refreshState()
        realPrint("[MJOLNIR Bridge] " .. DIR .. "\n")
        realPrint(statusText() .. "\n")
    end)
    return true
end)

start()
realPrint("[MJOLNIR Bridge] listening in " .. DIR .. (Pipe and (" and on " .. Pipe.name) or "") .. "\n")
