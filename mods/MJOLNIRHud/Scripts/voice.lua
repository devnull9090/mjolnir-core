-- Active fireteam speakers. Party owns the call and supplies both talking
-- indicators. The DLL never receives display names and no voice data goes
-- over the text chat relay, to the match log or to the Hub.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Voice = {}
local OFF, TEAM, FFA, SHARED, MENU = 0, 1, 2, 3, 4 -- native/lobby/voice_core.h
local modes = { [OFF] = "stock", [TEAM] = "teams", [FFA] = "free-for-all", [SHARED] = "all" }

local function endpoints(ps)
    local net = ps.BlamNetworkPlayerStateComponent
    return net.BlamNetworkInChannelEndpointId, net.BlamNetworkOutOfBandEndpointId
end

local function endpoint(n)
    if type(n) == "number" and n > 0 and n < 65535 and n % 1 == 0 then return n end
    return 0
end

local function entity(ps)
    if ps.bHasPlayFabEntityId == false then return end
    local value = ps.PlayFabEntityId
    return type(value) == "string" and value or value:ToString()
end

local function playerEntity(ps)
    local ok, id = pcall(entity, ps)
    if ok and type(id) == "string" and #id <= 64 and id:match("^%x+$") then return id end
end

-- These are local arguments to package.loadlib, never network messages.
-- No fallback to matching by name, or assuming the host occupies slot 0.
local function binding(ps, index, id)
    local got, a, b = pcall(endpoints, ps)
    return string.format("%X%04X%04X%s;", index, got and endpoint(a) or 0, got and endpoint(b) or 0, id or "")
end

function Voice.binding(ps, index)
    return binding(ps, index, playerEntity(ps))
end

-- Only shared waiting states are public. Opening a personal menu, dying,
-- or losing a position sample cannot open the opposing team's microphones.
function Voice.mode(match, frontend)
    if not match then return frontend and MENU or OFF end
    if match.over or match.leaving or match.mode.family == "forge" then return SHARED end
    local warfare = match.warfare and match.warfare.snapshot
    if match.mode.family == "warfare" and warfare and (warfare.phase == 0 or warfare.phase == 3) then return SHARED end
    -- The native reader keeps pre-spawn waiting shared and latches
    -- the first live seat for a late joiner who missed the incident.
    return match.mode.teams and TEAM or FFA
end

local function has(mask, seat)
    return math.floor(mask / 2 ^ seat) % 2 == 1
end

local function present(p)
    return p and not (p.left or p.arriving or p.bot) and p.name and p.name ~= ""
end

-- Rows stay in seat order while several people speak. Shared names need
-- an extra identifier even if only one of their owners is talking.
function Voice.labels(players, display)
    local names, counts = {}, {}
    for i = 0, 15 do
        local p = players[i]
        if present(p) then
            local name = display(p.display or p.name):gsub("[%c]", " ")
            names[i], counts[name] = name, (counts[name] or 0) + 1
        end
    end
    for i, name in pairs(names) do
        if counts[name] > 1 then names[i] = name .. "  #" .. (i + 1) end
    end
    return names
end

function Voice.rows(players, mine, team, nearby, all, display, avatar, pc)
    local rows, names = {}, Voice.labels(players, display)
    for i = 0, 15 do
        local channel = has(mine, i) and "self" or has(team, i) and "team"
            or has(nearby, i) and "nearby" or has(all, i) and "all"
        local name = names[i]
        if name and channel then
            -- Use the same trusted, locally cached picture as the board.
            -- A failed read must never hide the name or keep an old face.
            local id, portrait = players[i].userId, nil
            if id and avatar then
                local ok, texture = pcall(avatar, id, pc)
                if ok then portrait = texture end
            end
            rows[#rows + 1] = { name = name, channel = channel, avatar = portrait }
        end
    end
    return rows
end

-- Frontend PlayerStates commonly have neither an entity nor Blam endpoints.
-- The game's own fireteam rows have a talking indicator and an exact
-- PlayerState pointer, including rows added by MJOLNIRLobby past four.
local function menuState(pc, hub, mutes, bindMenu)
    local players, bindings, byAddress, i = {}, {}, {}, 0
    local names = {}
    local mine = pc.PlayerState:GetAddress()
    local mineMask, blocked = 0, 0
    pc:GetWorld().GameState.PlayerArray:ForEach(function(_, element)
        local ps = element:get()
        if i >= 16 or not ps:IsValid() then return end
        local name = ps:GetPlayerName():ToString()
        local account = hub(name)
        local address = ps:GetAddress()
        players[i] = { name = name, display = account and account.name, userId = account and account.id,
            address = address, mine = address == mine }
        names[name] = (names[name] or 0) + 1
        byAddress[address] = players[i]
        bindings[#bindings + 1] = Voice.binding(ps, i)
        i = i + 1
    end)
    if mutes then mutes.refresh(nil, byAddress) end
    for seat, p in pairs(players) do
        if names[p.name] > 1 then p.duplicate, p.display, p.userId = true, nil, nil end
        if p.mine then mineMask = 2 ^ seat
        elseif mutes and mutes.blocked(p) then blocked = blocked + 2 ^ seat end
    end
    if bindMenu then
        local args = { mineMask, blocked }
        for j = 0, i - 1 do args[#args + 1] = players[j].address end
        bindMenu(table.unpack(args))
    end
    return players, table.concat(bindings), blocked
end

function Voice.new(deps)
    local self = {}
    local native = deps.loadlib and deps.loadlib(deps.dll, "mjolnir_voice")
    local bindMenu = native and deps.loadlib(deps.dll, "mjolnir_voice_menu")
    local status = native and deps.loadlib(deps.dll, "mjolnir_voice_status")
    local links, menu, refresh, lastMode = {}, nil, 0, OFF
    local preview, warned, dirty, muted = 0, false, true, 0
    local last, oldMine, oldTeam, oldNear, oldAll, oldBoard
    local view, mutes = deps.view, deps.mutes

    -- The board must show the same seat suffix as the active speaker,
    -- including when two different names render as the same text.
    function self.labels(players)
        return Voice.labels(players, deps.display)
    end

    function self.changed()
        dirty, last = true, nil
    end

    -- Reuse refreshNames' unique host-corrected seats. Conflicts get
    -- no binding. Return the same confirmed identities for local score
    -- ownership, even with an older DLL that has no voice support.
    function self.bind(states)
        local entities = {}
        links = {}
        for index, ps in pairs(states) do
            if ps then
                local id = playerEntity(ps)
                if id then entities[index] = id:lower() end
                if native then links[index] = binding(ps, index, id) end
            end
        end
        self.changed()
        return entities
    end

    function self.reset(destination)
        -- OFF releases the mix, including known blocks. Keep the same
        -- live Party controls through travel, with no borrowed seats.
        -- Losing the world pointer alone must never open a live channel.
        local mode = OFF
        if destination and lastMode ~= OFF then
            mode = destination == "loading" and lastMode ~= MENU and lastMode or SHARED
        end
        if native then pcall(native, mode, "", 0, false, 0) end
        links, menu, refresh, lastMode = {}, nil, 0, mode
        preview, dirty, last, muted = 0, true, nil, 0
        if mutes then mutes.reset() end
        view.reset()
    end

    function self.command(arg)
        if arg == "preview" then
            preview, last = deps.now() + 10, nil
            return "Voice HUD preview for 10 seconds (no audio)"
        end
        if status then
            local mode, locals, remotes, mapped, audible, blocked, errors, here, rows = status()
            if mode then
                return string.format("Voice: %s, %d/%d local and %d/%d remote matched, %d audible, %d blocked/unresolved, %d errors%s",
                    modes[mode], here, locals, mapped, remotes, audible, blocked, errors, rows and ", native menu" or "")
            end
        end
        return "Voice: stock fireteam (Party bridge unavailable)"
    end

    local function tick(pc, match, frontend, hidden, board)
        local t = deps.now()
        local mode = Voice.mode(match, frontend)
        if mode == OFF then
            if lastMode ~= OFF then self.reset() end
            return
        end
        local players, dead, wire = match and match.players, 0, nil
        if players then
            if menu then menu, dirty, last = nil, true, nil end
            if dirty then
                if mutes then mutes.refresh(players) end
                local ids = {}
                muted = 0
                for i = 0, 15 do
                    local p = players[i]
                    if present(p) and links[i] then
                        ids[#ids + 1] = links[i]
                        if p.dead then dead = dead + 2 ^ i end
                        if mutes and mutes.blocked(p) then muted = muted + 2 ^ i end
                    else
                        links[i] = nil
                    end
                end
                wire, dirty = table.concat(ids), false
            end
        else
            if not menu or t >= refresh then
                local ok, list, ids, mask = pcall(menuState, pc, deps.hub, mutes, bindMenu)
                if not ok and bindMenu then pcall(bindMenu, 0, 0) end
                menu, wire, refresh = ok and list or {}, ok and ids or "", t + 1
                muted, last = mask or 0, nil
            end
            players = menu
        end
        lastMode = mode
        local mine, team, nearby, all
        if native then
            mine, team, nearby, all = native(mode, wire, dead, match and match.voiceStarted or false, muted)
        end
        if not mine then mine, team, nearby, all = 0, 0, 0, 0 end
        if not pc or hidden or (preview <= t and mine + team + nearby + all == 0) then
            if last ~= false then view.hide(); last = false end
            return
        end
        view.settle()
        if board ~= oldBoard then last, oldBoard = nil, board end
        if preview > t then
            if last ~= "preview" then
                local avatar
                if deps.avatar then
                    pcall(function()
                        local account = deps.hub(pc.PlayerState:GetPlayerName():ToString())
                        if account then avatar = deps.avatar(account.id, pc) end
                    end)
                end
                view.draw(pc, { { channel = "self", name = "Finch", avatar = avatar }, { channel = "team", name = "Atlas" },
                    { channel = "nearby", name = "Copper Canyon" }, { channel = "all", name = "Night Shift" } }, frontend, board)
                last = "preview"
            end
            return
        end
        if last ~= L.language or mine ~= oldMine or team ~= oldTeam or nearby ~= oldNear or all ~= oldAll then
            view.draw(pc, Voice.rows(players, mine, team, nearby, all, deps.display, deps.avatar, pc), frontend, board)
            last, oldMine, oldTeam, oldNear, oldAll = L.language, mine, team, nearby, all
        end
    end

    function self.tick(...)
        local ok, err = pcall(tick, ...)
        if not ok then
            pcall(view.hide)
            last = nil
            if not warned then deps.log("voice: " .. tostring(err)); warned = true end
        end
    end
    return self
end

return Voice
