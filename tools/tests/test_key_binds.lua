-- UE4SS calls a RegisterKeyBind callback on its own thread. An actor or
-- widget made there is never collected and keeps its level loaded; loading
-- that map again then crashes the game. So a bind's first statement must hand
-- the work to the game thread; only noting the time may come before it.
-- lua5.4 tools/tests/test_key_binds.lua [files...]   (default: every mod)

-- Files whose callback starts with plain Lua state and touches no engine
-- object: Enter noted for a game-thread tick, and Escape asking that page.
local RECORDS_ONLY = {
    ["mods/MJOLNIRLobby/Scripts/navigation.lua"] = true,
    ["mods/MJOLNIRLobby/Scripts/ui_polish.lua"] = true,
}
-- Keys that need not ask whether Unreal's console is open: the lobby's keys
-- go through Controls' Input:poll or are not letters, the Space fallback is
-- for old native builds only, and the console mod is the one opening it.
local NO_CONSOLE_CHECK = { MJOLNIRLobby = true, MJOLNIRLevelLoader = true }
local REACH = 6 -- lines from the bind to its hand-over

--- The bind's own lines: up to REACH more, ending where its indentation does.
local function call(lines, first)
    local indent = #lines[first]:match("^%s*")
    local last = first
    while last < #lines and last - first < REACH and #lines[last + 1]:match("^%s*") > indent do last = last + 1 end
    return table.concat(lines, "\n", first, last)
end

local function queuesFirst(text)
    local body = text:match("function%s*%(%s*%)(.*)$")
    if not body then return false end
    body = body:gsub("^%s*local%s+%w+%s*=%s*os%.clock%(%)", "")
        :gsub('^%s*if type%(ExecuteInGameThread%) == "function" then', "")
    return body:find("^%s*ExecuteInGameThread%s*%(") ~= nil
end

local function unqueued(source)
    local lines, bad = {}, {}
    for line in (source .. "\n"):gmatch("(.-)\r?\n") do lines[#lines + 1] = (line:gsub("%-%-.*$", "")) end
    -- RegisterKeyBind itself, and any local name given to it.
    local names = { "RegisterKeyBind", "RegisterKeyBindAsync" }
    for _, line in ipairs(lines) do
        local alias = line:match("local%s+([%w_]+)%s*=.*RegisterKeyBind%w*%s*$")
        if alias then names[#names + 1] = alias end
    end
    for i, line in ipairs(lines) do
        for _, name in ipairs(names) do
            local at = line:find("%f[%w_]" .. name .. "%s*%(") or line:find("pcall%(%s*" .. name .. "%s*,")
            if at then
                if not queuesFirst(call(lines, i):sub(at)) then bad[#bad + 1] = i end
                break
            end
        end
    end
    return bad
end

-- The check itself: it must see the bug it is here for.
assert(#unqueued("RegisterKeyBind(Key.F8, {}, function() toggle() end)") == 1)
assert(#unqueued("pcall(RegisterKeyBind, k, {}, fn) -- ExecuteInGameThread") == 1)
assert(#unqueued("RegisterKeyBind(k, {}, function() go() end)\nExecuteInGameThread(other)") == 1)
assert(#unqueued("RegisterKeyBind(k, {}, function() spawn(); ExecuteInGameThread(other) end)") == 1)
assert(#unqueued("local reg = RegisterKeyBind\nif reg then reg(k, {}, function() spawn() end) end") == 1)
assert(#unqueued("RegisterKeyBind(k, {}, function()\n local t = os.clock()\n ExecuteInGameThread(go)\nend)") == 0)
assert(#unqueued("RegisterKeyBind(k, {}, function()\n ExecuteInGameThread(toggle)\nend)") == 0)

local files = { table.unpack(arg) }
if #files == 0 then
    local list = assert(io.popen("git ls-files --cached --others --exclude-standard -- mods"))
    for path in list:lines() do if path:match("%.lua$") then files[#files + 1] = path end end
    list:close()
end
assert(#files > 0, "no Lua files found; run from the repository root")

local failed, seen = {}, 0
local binds, asks = {}, {}
for _, path in ipairs(files) do
    local f = io.open(path, "rb")
    if f then
        local source = f:read("a"); f:close()
        local mod = path:match("^mods/([^/]+)/")
        if mod and source:lower():find("controls.console()", 1, true) then asks[mod] = true end
        if source:find("RegisterKeyBind", 1, true) then
            if mod then binds[mod] = true end
            seen = seen + 1
            if not RECORDS_ONLY[path] then
                for _, line in ipairs(unqueued(source)) do failed[#failed + 1] = path .. ":" .. line end
            end
        end
    end
end
assert(#failed == 0, "key binds that act off the game thread:\n  " .. table.concat(failed, "\n  "))
if #arg == 0 then
    for mod in pairs(binds) do
        assert(asks[mod] or NO_CONSOLE_CHECK[mod], mod .. " acts on keys typed in the console; ask Controls.console()")
    end
end
print("key binds: " .. seen .. " file(s) ok")
