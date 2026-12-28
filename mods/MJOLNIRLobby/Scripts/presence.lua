-- A small, game-side publisher. Only this module writes Discord's activity;
-- MJOLNIRHud publishes a fresh, session-bound snapshot of its own Lua state.
local Presence = {}
local MODES = { slayer = "Slayer", team_slayer = "Team Slayer", ctf = "Capture the Flag", assault = "Assault",
    neutral_flag = "Neutral Flag", neutral_bomb = "Neutral Bomb",
    koth = "King", crazy_king = "Crazy King", team_koth = "Team King",
    oddball = "Oddball", team_oddball = "Team Oddball", juggernaut = "Juggernaut",
    stalker = "Stalker", reverse_tag = "Reverse Tag",
    race = "Race", team_race = "Team Race", rally = "Rally", team_rally = "Team Rally", forge = "Forge" }
local context, nativeDir, hudFile, session, Json, log, nativeUpdate, nativeSet
-- Optional image keys (native\discord_assets.json, absent by default), read
-- again every ASSETS_SECONDS instead of each second.
local ASSETS_SECONDS = 30
local assets, assetsAt = nil, nil

function Presence.registerModes(descriptors)
    for id, descriptor in pairs(descriptors or {}) do MODES[id] = descriptor.title or descriptor.name end
end

local function text(value, limit)
    local s = tostring(value or ""):gsub("[%z\1-\31\127]", " ")
    local parts, size, i = {}, 0, 1
    -- LuaJIT has no utf8 library. Walk complete UTF-8 sequences so neither a
    -- Discord byte limit nor the snapshot writer's bound splits a codepoint.
    -- Invalid input bytes are dropped rather than sending invalid JSON text.
    while i <= #s do
        local lead = s:byte(i)
        local width = lead < 0x80 and 1 or (lead >= 0xC2 and lead <= 0xDF and 2)
            or (lead >= 0xE0 and lead <= 0xEF and 3) or (lead >= 0xF0 and lead <= 0xF4 and 4) or 0
        local valid = width > 0 and i + width - 1 <= #s
        for offset = 1, width - 1 do
            local b = s:byte(i + offset)
            if not b or b < 0x80 or b > 0xBF then valid = false end
        end
        local second = s:byte(i + 1)
        if valid and width >= 3 and ((lead == 0xE0 and second < 0xA0)
            or (lead == 0xED and second > 0x9F) or (lead == 0xF0 and second < 0x90)
            or (lead == 0xF4 and second > 0x8F)) then valid = false end
        if valid then
            if size + width > limit then break end
            parts[#parts + 1] = s:sub(i, i + width - 1)
            size, i = size + width, i + width
        else
            i = i + 1
        end
    end
    return table.concat(parts)
end

local function read(path, limit)
    local f = io.open(path, "rb")
    if not f then return nil end
    local raw = f:read(limit + 1)
    f:close()
    return raw and #raw <= limit and raw or nil
end

function Presence.snapshot(raw, expectedSession, now)
    if type(raw) ~= "string" or #raw > 2048 then return nil end
    local s = {}
    for key, value in raw:gmatch("([a-z_]+)=([^\r\n]*)") do s[key] = value end
    local at, started = tonumber(s.at), tonumber(s.started)
    if s.session ~= expectedSession or not at or at > now + 2 or now - at > 4
        or s.active ~= "1" or not s.code or #s.code > 24 or not s.code:match("^[A-Z0-9_]+$") then return nil end
    s.kills, s.deaths = tonumber(s.kills), tonumber(s.deaths)
    if not s.kills or not s.deaths or s.kills < 0 or s.deaths < 0
        or s.kills > 1000000 or s.deaths > 1000000 or s.kills % 1 ~= 0 or s.deaths % 1 ~= 0 then return nil end
    s.title, s.mode = text(s.title or s.code, 120), text(s.mode or "Multiplayer", 40)
    s.started = started and started > 0 and started <= now and math.floor(started) or nil
    s.players, s.over = tonumber(s.players), s.over == "1"
    return s
end

function Presence.activity(info, hud, public)
    info = info or {}
    local activity = { name = "MJOLNIR Core", type = 0, instance = true }
    if hud and not info.frontend and info.world_code == hud.code then
        activity.details = text((hud.title ~= "" and hud.title or hud.code) .. " | "
            .. (MODES[hud.mode] or hud.mode or "Multiplayer"), 120)
        activity.state = (hud.over and "Match finished | " or "")
            .. string.format("%d kills | %d deaths (observed)", hud.kills, hud.deaths)
        if hud.started and not hud.over then activity.timestamps = { start = hud.started } end
    elseif info.frontend then
        if info.lobby and info.map_title then
            activity.details = text(info.map_title .. " | " .. (MODES[info.mode] or info.mode or "Multiplayer"), 120)
            activity.state = info.postgame and "Post-game lobby" or "In multiplayer lobby"
        else
            activity.details, activity.state = "Main menu", "Choosing a game"
        end
    else
        activity.details, activity.state = "In game", "Loading or playing"
    end
    -- An old HUD snapshot can never make a finished or loading game joinable.
    if public then
        activity.party = { id = "mjolnir:" .. public.id, size = { public.players, public.maxPlayers } }
        if public.joinable and (info.frontend or (hud and not hud.over and info.world_code == hud.code)) then
            activity.secrets = { join = "mjolnir:v1:" .. public.id }
            activity.supported_platforms = { "desktop" }
        end
    end
    return activity
end

-- Stable key ordering avoids spurious updates in the native deduplicator.
function Presence.encode(value)
    if value == nil then return "null" end
    if type(value) == "string" then
        return '"' .. value:gsub('[%z\1-\31\127"\\]', function(c) return string.format("\\u%04x", c:byte()) end) .. '"'
    end
    if type(value) ~= "table" then return tostring(value) end
    local parts = {}
    if #value > 0 then
        for _, v in ipairs(value) do parts[#parts + 1] = Presence.encode(v) end
        return "[" .. table.concat(parts, ",") .. "]"
    end
    local keys = {}
    for k in pairs(value) do keys[#keys + 1] = k end
    table.sort(keys)
    for _, k in ipairs(keys) do parts[#parts + 1] = Presence.encode(k) .. ":" .. Presence.encode(value[k]) end
    return "{" .. table.concat(parts, ",") .. "}"
end

function Presence.context(fn) context = fn end

--- MJOLNIRHud's snapshot: its UE4SS shared variable (Scripts/presence_snapshot.lua),
--- or the file an older HUD writes. Opening the file each second, right after
--- the HUD rewrote it, waited ~5 ms on Windows Defender's scan.
local HUD_SHARED_KEY = "MJOLNIR.discord_match"
--- This launch's session marker, for MJOLNIRHud (Scripts/presence_snapshot.lua).
Presence.SESSION_KEY = "MJOLNIR.discord_session"
local function getShared(modRef, key) return modRef:GetSharedVariable(key) end
local function hudSnapshot()
    local modRef = rawget(_G, "ModRef")
    if modRef then
        local ok, shared = pcall(getShared, modRef, HUD_SHARED_KEY)
        if ok and type(shared) == "string" and shared ~= "" then return shared end
    end
    return read(hudFile, 2048)
end

--- Hands the activity to the lobby DLL: as an argument (mjolnir_discord_set),
--- or through discord_activity.json for a DLL without that export. Opening
--- the file in the DLL a moment after writing it waited ~5 ms each second on
--- Windows Defender's scan.
local function hand(raw)
    local dll = nativeDir .. "mjolnir_lobby.dll"
    if nativeSet == nil then
        nativeSet = package and package.loadlib and package.loadlib(dll, "mjolnir_discord_set") or false
    end
    if nativeSet then
        local ok, kept = pcall(nativeSet, raw)
        if ok and kept then return end
    end
    local out = io.open(nativeDir .. "discord_activity.json", "wb")
    if not out then return end
    local written, closed = out:write(raw), out:close()
    if not written or not closed then return end
    if not nativeUpdate then
        nativeUpdate = package and package.loadlib and package.loadlib(dll, "mjolnir_discord_update")
    end
    if nativeUpdate then nativeUpdate() end
end

function Presence.init(deps)
    nativeDir = deps.modDir .. "\\native\\"
    hudFile = deps.modDir .. "\\..\\MJOLNIRHud\\discord_match.txt"
    Json, log = deps.json, deps.log
    local reportSlow = deps.reportSlow or function() end
    -- The marker prevents a previous process's snapshot being reused even if
    -- the player restarts the game within the freshness window.
    session = tostring(os.time()) .. "-" .. tostring({}):gsub("[^%w]", "")
    local f = io.open(nativeDir .. "discord_session.txt", "wb")
    if f then f:write(session); f:close() end
    local modRef = rawget(_G, "ModRef")
    if modRef then pcall(modRef.SetSharedVariable, modRef, Presence.SESSION_KEY, session) end
    local function publish()
        local info, public
        if context then info, public = context() end
        local hud = Presence.snapshot(hudSnapshot(), session, os.time())
        local activity = Presence.activity(info, hud, public)
        -- Optional configured image keys or external images; absent by default.
        local at = os.clock()
        if not assetsAt or at - assetsAt >= ASSETS_SECONDS then
            assetsAt = at
            local ok, decoded = pcall(Json.decode, read(nativeDir .. "discord_assets.json", 2048) or "")
            assets = ok and type(decoded) == "table" and decoded or nil
        end
        if assets then
            local key = hud and hud.code:lower() or "default"
            local image = assets[key] or assets.default
            if type(image) == "string" and #image > 0 and #image <= 256 then
                activity.assets = { large_image = image, large_text = text(hud and hud.title or "MJOLNIR Core", 120) }
            end
        end
        local raw = Presence.encode(activity)
        if #raw > 4095 then raw = "null" end
        hand(raw)
    end
    local function loop()
        local started = os.clock()
        local ok, err = pcall(publish)
        if not ok then log("Discord presence: " .. tostring(err)) end
        pcall(reportSlow, "presence", started)
        ExecuteInGameThreadWithDelay(1000, loop)
    end
    -- Connect before the frontend is signed in; Discord holds a cold-launch
    -- Join callback only briefly. Its request waits in the usual menu queue.
    ExecuteInGameThreadWithDelay(100, loop)
end

return Presence
