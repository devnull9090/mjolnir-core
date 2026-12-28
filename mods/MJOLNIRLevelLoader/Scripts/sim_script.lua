-- MJOLNIR Level Loader: Blam script lines for the simulation.
--
-- MJOLNIRLobby's DLL, which every player has, runs them on the simulation
-- thread while a game is running (native\script.txt, then
-- mjolnir_sim_script; in memory with mjolnir_request_put). One counter for
-- every caller (kill_floor.lua): the DLL skips a request whose id it has
-- already run. Script.request hands the DLL any other request file the same
-- way (lifts.lua's phantoms).

local Script = {}

local dir
-- package.loadlib's function for each export asked for, false once it is
-- known missing (an older DLL, or none).
local exports = {}
-- From the clock, so a reloaded loader does not start on the last id the DLL
-- ran (it compares each file's id with that one alone).
local id = os.time()

--- `modDir`: MJOLNIRLevelLoader's folder; MJOLNIRLobby sits beside it.
function Script.init(modDir)
    dir = modDir:gsub("[\\/]MJOLNIRLevelLoader[\\/]?$", "") .. "\\MJOLNIRLobby\\native\\"
end

function Script.dir()
    return dir
end

local function export(name)
    if not dir then return false end
    if exports[name] == nil then
        exports[name] = package and package.loadlib and package.loadlib(dir .. "mjolnir_lobby.dll", name) or false
    end
    return exports[name]
end

--- Check for an optional request format before handing any data to the DLL.
function Script.supports(name)
    return type(export(name)) == "function"
end

--- Hands `text` to the DLL as its request file `file`: in memory
--- (mjolnir_request_put), or written to native\`file` by a DLL without that
--- export. On a PC with Windows Defender's real-time scan, the DLL opening a
--- file a moment after Lua wrote it waited ~5 ms, at every kill floor and
--- lift. `keep` serves every read until the next hand. True once it is
--- there either way.
function Script.hand(file, text, keep)
    local put = export("mjolnir_request_put")
    if put then
        local ok, held = pcall(put, file, text, nil, keep and true or false)
        if ok and held == true then return true end
    end
    if not dir then return false end
    local f = io.open(dir .. file, "wb")
    if not f then return false end
    f:write(text)
    f:close()
    return true
end

--- Hand `text` to the DLL as `file` and call its `name` export to read it.
--- False when MJOLNIRLobby's DLL, or that export, is not there.
function Script.request(file, name, text)
    local run = export(name)
    if not run then return false end
    if not Script.hand(file, text) then return false end
    pcall(run)
    return true
end

--- Call the DLL's `name` export, which takes nothing. False when
--- MJOLNIRLobby's DLL, or that export, is not there.
function Script.call(name)
    local run = export(name)
    if not run then return false end
    pcall(run)
    return true
end

--- Run one line, or a list of lines (16 at most), in the simulation. False
--- when MJOLNIRLobby's DLL is not there.
function Script.send(lines)
    local run = export("mjolnir_sim_script")
    if not run then return false end
    if type(lines) == "string" then lines = { lines } end
    id = id + 1
    if not Script.hand("script.txt", tostring(id) .. "\n" .. table.concat(lines, "\n") .. "\n") then return false end
    pcall(run)
    return true
end

return Script
