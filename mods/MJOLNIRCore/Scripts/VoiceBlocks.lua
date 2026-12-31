-- Rare, explicit user changes and the Lobby's asynchronous Hub sync.
-- Both Lua states use this module on the game thread. The Party pump
-- gets only a seat mask. No names, voice activity, IDs or choices are
-- broadcast to the fireteam or included in the match log.
local Blocks = {}
local KEY = "MJOLNIR.voiceBlocks"
local MENU = "MJOLNIR.voiceLobbyMutes"
local PATH = "/players/voice-blocks"

local function valid(id)
    return type(id) == "string" and #id == 36 and id:match("^%x%x%x%x%x%x%x%x%-%x%x%x%x%-%x%x%x%x%-%x%x%x%x%-%x%x%x%x%x%x%x%x%x%x%x%x$") ~= nil
end

-- A local copy for restarts and lost responses. Only the signed-in
-- listener's file is opened. "+" and "-" are unacknowledged decisions.
local function file(owner)
    local root = os.getenv("LOCALAPPDATA")
    return root and root .. "\\Meteorite\\Saved\\mjolnir_voice_" .. owner .. ".txt"
end

local function read(owner)
    local path = file(owner)
    local f = path and io.open(path, "rb")
    if not f then return "" end
    local data = f:read("a")
    f:close()
    return data
end

local function save(owner, data)
    local path = file(owner)
    local f = path and io.open(path, "wb")
    if not f then return end
    f:write(data)
    f:close()
end

local function decode(data)
    if type(data) ~= "string" then return nil, {} end
    local owner = data:match("^([%x%-]+)\n")
    local rows = {}
    if valid(owner) then
        for state, id in data:gmatch("\n([+=%-])([%x%-]+)") do
            if valid(id) and id ~= owner then rows[id] = state end
        end
        return owner, rows
    end
    return nil, rows
end

local function encode(owner, rows)
    local lines = {}
    for id, state in pairs(rows) do lines[#lines + 1] = state .. id end
    table.sort(lines)
    return owner .. "\n" .. table.concat(lines, "\n")
end

function Blocks.new(mod, storage)
    local self = {}
    local owner, rows, last = nil, {}, nil
    local active, retry, refresh, busy = nil, 0, 0, nil
    local transient, previous = {}, nil
    storage = storage or { read = read, save = save }

    function self.refresh()
        if not mod then return end
        local ok, data = pcall(mod.GetSharedVariable, mod, KEY)
        if not ok or type(data) ~= "string" then return end
        if data == last then return end
        last = data
        owner, rows = decode(data)
    end

    -- A lobby visitor with no unique linked profile can still be muted.
    -- Pass only live PlayerState addresses between the two local scripts.
    -- These are forgotten on departure or travel and never reach disk.
    local function shareLobby()
        local keys = {}
        for address in pairs(transient) do keys[#keys + 1] = tostring(address) end
        previous = table.concat(keys, " ")
        mod:SetSharedVariable(MENU, previous)
    end

    function self.lobbyRefresh(present)
        if not mod then return end
        local ok, data = pcall(mod.GetSharedVariable, mod, MENU)
        if ok and type(data) == "string" and data ~= previous then
            transient, previous = {}, data
            for address in data:gmatch("%d+") do transient[tonumber(address)] = true end
        end
        if not present then return end
        local changed = false
        for address in pairs(transient) do
            if not present[address] then transient[address], changed = nil, true end
        end
        if changed then shareLobby() end
    end

    function self.lobbyMuted(address) return transient[address] == true end

    function self.lobbySet(address, muted)
        if not mod or type(address) ~= "number" or address <= 0 then return false end
        self.lobbyRefresh()
        transient[address] = muted or nil
        shareLobby()
        return true
    end

    local function publish(persist)
        last = owner and encode(owner, rows) or ""
        mod:SetSharedVariable(KEY, last)
        if persist and owner then pcall(storage.save, owner, last) end
    end

    function self.available(id)
        return owner ~= nil and valid(id) and id ~= owner
    end

    function self.blocked(id)
        return rows[id] == "+" or rows[id] == "="
    end

    function self.set(id, blocked)
        self.refresh()
        if not self.available(id) then return false end
        -- An explicit /unmute can beat the first GET on a new PC. Record
        -- that decision even if we have not seen the remote block yet.
        if self.blocked(id) ~= blocked or (not blocked and rows[id] == nil) then
            rows[id] = blocked and "+" or "-"
            publish(true)
        end
        return true
    end

    -- Only Lobby drives this, once per identity poll. Serialize writes.
    -- A late GET or POST cannot undo a newer click or change a new account.
    function self.sync(account, call, now)
        if not mod then return end
        local id = account and account.id
        if not valid(id) then id = nil end
        self.refresh()
        if active ~= id or owner ~= id then
            active, busy, retry, refresh = id, nil, 0, 0
            local ok, data = false, nil
            if id then ok, data = pcall(storage.read, id) end
            local listener, cached = decode(ok and data or "")
            owner, rows = id, listener == id and cached or {}
            publish(false)
        end
        if not id or busy or now < retry then return end
        local subject, state
        for target, value in pairs(rows) do
            if value ~= "=" then subject, state = target, value; break end
        end
        if not subject and now < refresh then return end
        local pending = {}
        busy = pending
        local function done(status, data)
            if pending ~= busy then return end
            busy = nil
            self.refresh()
            if owner ~= id then return end
            if subject and status == 404 and type(data) == "table" and data.error == "subject_not_found" then
                -- Only discard a deleted target. A generic 404 can mean a
                -- Hub that has not shipped the voice route yet.
                if rows[subject] == state then rows[subject] = nil; publish(true) end
                return
            end
            if status ~= 200 or type(data) ~= "table" then
                retry = now + (status == 429 and 90 or 20)
                return
            end
            if subject then
                if data.blocked ~= (state == "+") then retry = now + 20; return end
                if rows[subject] == state then
                    rows[subject] = state == "+" and "=" or nil
                    publish(true)
                end
            elseif data.listener_id == id and type(data.subjects) == "table" then
                local fetched = {}
                for _, target in ipairs(data.subjects) do
                    if valid(target) and target ~= id then fetched[target] = "=" end
                end
                for target, value in pairs(rows) do
                    if value ~= "=" then fetched[target] = value end
                end
                if encode(id, fetched) ~= last then rows = fetched; publish(true) end
                refresh = now + 300
            else
                retry = now + 20
            end
        end
        local body = subject and { listener_id = id, subject_id = subject, blocked = state == "+" } or nil
        local ok = pcall(call, subject and "POST" or "GET", PATH, body, done)
        if not ok then done(0) end
    end

    return self
end

return Blocks
