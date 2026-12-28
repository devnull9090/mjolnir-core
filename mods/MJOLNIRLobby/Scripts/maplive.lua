-- MJOLNIR Lobby: maps from the hub, while the game runs
-- (docs/live_map_install.md).
--
-- A map this PC does not have is installed without a restart, in four steps:
--
--   1. The MJOLNIR launcher installs it, run without a window by the native
--      half (`--install-map <CODE>`): the hub's hash, the platform and author
--      signatures, the same cache, state and file names as its Maps tab. It
--      reports to native\map_install_progress.json, which this polls.
--   2. Its new containers are mounted the way the engine mounts a chunk it
--      downloads (MJOLNIRLevelLoader's native half, mjolnir_mount_paks).
--   3. Its scenario is registered in memory: a DT_Scenarios row, a campaign
--      list entry and the frontend levels cache entry, the records the
--      registration container (pakchunk996) gives the maps it was cooked
--      with (mjolnir_scenario_add). The next launch cooks it in.
--   4. The menus see it at once: the launcher rewrote MJOLNIRMaps\maps.json,
--      which they read every time.
--
-- It also keeps the hub's map listings (title, author, rating, size, the
-- screenshot) for the menus, and each map's screenshot on disk in
-- MJOLNIRMaps\_covers, read into a texture when a screen shows it.

-- The launcher's replay helper also loads this file in its own Lua state.
-- It has no Lobby bootstrap, Core dependency or repository working directory.
local L = rawget(_G, "MJOLNIRLocale") or function(_, english, args)
    return (english:gsub("{([%w_]+)}", args or {}))
end
local MapLive = {}

local Json, Games, log, nativeDir, loaderNative, mapsDir, worldContext

local SCENARIOS = "/Game/Blueprints/Campaign/DT_Scenarios.DT_Scenarios"
local CAMPAIGN = "/Game/Blueprints/Campaign/DA_FirstPlayableCampaign.DA_FirstPlayableCampaign"
-- The shipped mission a live row is cloned from, as the cooked ones are
-- (blam_pack::scenario::register): its preview, insertion points and unlock tag.
local TEMPLATE = "B40"
local CATALOG_SECONDS = 600
local RETRY_SECONDS = 30
local POLL_MS = 200
local STALL_SECONDS = 120     -- no word from the launcher for this long: failed

local catalog = { byCode = {}, at = nil, loading = false, waiting = {} }
local fetching = {}            -- code -> callbacks waiting on its screenshot
local textures = {}            -- code -> { name = texture path, file = cover id }
local registered = {}          -- code -> true once its row is in this session
local job = nil                -- the install in flight
local releases = { byCode = {}, at = nil, text = nil }   -- MapLive.release's cache
local worlds = { byCode = {}, asked = {}, at = nil, failed = false }   -- MapLive.worlds' answers
local WORLD_SECONDS = 10

local function readFile(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local data = f:read("*a")
    f:close()
    return data
end

local function writeFile(path, text)
    local f = io.open(path, "wb")
    if not f then return false end
    f:write(text)
    f:close()
    return true
end

local function exists(path)
    local f = io.open(path, "rb")
    if f then f:close() end
    return f ~= nil
end

local function call(dll, name)
    local fn = package and package.loadlib and package.loadlib(dll, name)
    if not fn then return false, L("lobby.download.native", "the native half is not installed") end
    local ok, err = pcall(fn)
    if not ok then return false, tostring(err) end
    return true
end

--- One request to the map registry DLL: the reply text, or nil and why. The
--- request goes as an argument and the reply comes back (mjolnir_map_call);
--- a DLL without that export gets `request_file` and answers in
--- `reply_file`. On a PC with Windows Defender's real-time scan each of those
--- files waited ~5 ms when opened a moment after it was written.
local mapCall = nil
local function exchange(export, request_file, reply_file, request)
    local dll = loaderNative .. "mjolnir_map_registry.dll"
    if mapCall == nil then
        mapCall = package and package.loadlib and package.loadlib(dll, "mjolnir_map_call") or false
    end
    if mapCall then
        local ok, reply = pcall(mapCall, export, request)
        if ok and type(reply) == "string" then return reply end
    end
    if not writeFile(loaderNative .. request_file, request) then
        return nil, L("lobby.download.request", "cannot write the request")
    end
    os.remove(loaderNative .. reply_file)
    local ok, err = call(dll, export)
    if not ok then return nil, err end
    return readFile(loaderNative .. reply_file) or ("error " .. L("lobby.download.no_reply", "no reply"))
end

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v
end

-------------------------------------------------------------------------------
-- The hub's listings
-------------------------------------------------------------------------------

--- Fetch every published map's listing (GET /maps), at most once per
--- CATALOG_SECONDS unless `force`; done(ok) when it is in.
function MapLive.refresh(done, force)
    if done then catalog.waiting[#catalog.waiting + 1] = done end
    if catalog.loading then return end
    local fresh = catalog.at and os.time() - catalog.at < CATALOG_SECONDS
    -- A hub that did not answer is asked again in a while, not on every draw.
    local resting = catalog.tried and os.time() - catalog.tried < RETRY_SECONDS
    if not force and (fresh or resting) then
        local waiting = catalog.waiting
        catalog.waiting = {}
        for _, cb in ipairs(waiting) do pcall(cb, fresh and true or false) end
        return
    end
    catalog.loading = true
    catalog.tried = os.time()
    Games.call("GET", "/maps", nil, function(status, data)
        catalog.loading = false
        local ok = status == 200 and type(data) == "table" and type(data.maps) == "table"
        if ok then
            for _, m in ipairs(data.maps) do
                if type(m) == "table" and type(m.code) == "string" then catalog.byCode[m.code] = m end
            end
            catalog.at = os.time()
        end
        local waiting = catalog.waiting
        catalog.waiting = {}
        for _, cb in ipairs(waiting) do pcall(cb, ok) end
    end)
end

--- The listing already in hand for `code`, or nil.
function MapLive.cached(code)
    return code and catalog.byCode[code] or nil
end

--- Every listing in hand (empty until the first refresh answers), by code.
function MapLive.listings()
    local out = {}
    for _, m in pairs(catalog.byCode) do out[#out + 1] = m end
    table.sort(out, function(a, b) return a.code < b.code end)
    return out
end

--- A map's listing: done(listing) or done(nil, why).
function MapLive.info(code, done)
    local m = catalog.byCode[code]
    if m and catalog.at and os.time() - catalog.at < CATALOG_SECONDS then
        done(m)
        return
    end
    Games.call("GET", "/maps/" .. code, nil, function(status, data)
        if status == 200 and type(data) == "table" and data.code == code then
            catalog.byCode[code] = data
            done(data)
        elseif m then
            done(m)
        elseif status == 404 then
            done(nil, L("lobby.download.not_found", "The hub has no map {code}, so it cannot be downloaded.", { code = code }))
        else
            done(nil, Games.explain(status, data))
        end
    end)
end

-------------------------------------------------------------------------------
-- Screenshots
-------------------------------------------------------------------------------

local function coverFile(code) return mapsDir .. "\\_covers\\" .. code .. ".jpg" end
local function coverIdFile(code) return mapsDir .. "\\_covers\\" .. code .. ".id" end

local function mediaId(listing)
    local url = listing and listing.cover_url
    return type(url) == "string" and url:match("/media/([%w%-]+)") or nil
end

--- The map's screenshot as a file, fetched from the hub the first time and
--- again when the hub's cover changes: done(path) or done(nil). Without the
--- hub, whatever is on disk.
function MapLive.cover(code, done)
    if not code then return done(nil) end
    local path, id = coverFile(code), mediaId(catalog.byCode[code])
    local have = exists(path)
    local current = (readFile(coverIdFile(code)) or ""):match("[%w%-]+")
    if have and (not id or id == current) then return done(path) end
    if not id then return done(have and path or nil) end
    if fetching[code] then
        fetching[code][#fetching[code] + 1] = done
        return
    end
    fetching[code] = { done }
    Games.call("FILE", "/media/" .. id .. " " .. code .. ".jpg", nil, function(status, data)
        local saved = status == 200 and type(data) == "table" and data.saved == true
        if saved then
            writeFile(coverIdFile(code), id)
            textures[code] = nil
        elseif status ~= 200 then
            log("cover " .. code .. ": the hub answered " .. tostring(status))
        end
        local waiting = fetching[code] or {}
        fetching[code] = nil
        local result = (saved or have) and path or nil
        for _, cb in ipairs(waiting) do pcall(cb, result) end
    end)
end

--- True when the hub's listing names a different cover than the file on
--- disk: the screenshot was replaced on the hub after it was cached here.
--- The media id of the cover the hub's listing names, or nil.
function MapLive.coverId(code)
    return code and mediaId(catalog.byCode[code]) or nil
end

function MapLive.coverStale(code)
    local id = code and mediaId(catalog.byCode[code])
    if not id then return false end
    local current = (readFile(coverIdFile(code)) or ""):match("[%w%-]+")
    return id ~= current
end

--- The map's screenshot as a texture, read from the cached file. Kept by
--- name, never by reference: a transient texture no brush holds any more is
--- collected, and a stale handle would be read after it is freed.
function MapLive.texture(code)
    local path = code and coverFile(code)
    if not (path and exists(path)) then return nil end
    local id = readFile(coverIdFile(code)) or ""
    local known = textures[code]
    if known and known.file == id then
        local ok, tex = pcall(StaticFindObject, known.name)
        if ok and valid(tex) then return tex end
    end
    local krl = StaticFindObject("/Script/Engine.Default__KismetRenderingLibrary")
    local world = worldContext()
    if not (valid(krl) and world) then return nil end
    local ok, tex = pcall(function() return krl:ImportFileAsTexture2D(world, path) end)
    if not (ok and valid(tex)) then
        log("cover " .. code .. ": could not read " .. path)
        return nil
    end
    local okName, full = pcall(function() return tex:GetFullName() end)
    local name = okName and full and full:match("^%S+%s+(.+)$")
    if name then textures[code] = { name = name, file = id } end
    return tex
end

-------------------------------------------------------------------------------
-- Registering and mounting
-------------------------------------------------------------------------------

--- Give the running game `code`'s scenario records, unless its row is there
--- already (cooked into pakchunk996, or added earlier). true and "added" or
--- "present", or false and why.
function MapLive.register(code)
    if registered[code] then return true, "present" end
    local dt, da = StaticFindObject(SCENARIOS), StaticFindObject(CAMPAIGN)
    if not (valid(dt) and valid(da)) then
        return false, L("lobby.download.tables", "the campaign tables are not loaded")
    end
    local okA, request = pcall(function()
        return string.format("%x %x %s %s\n", dt:GetAddress(), da:GetAddress(), code, TEMPLATE)
    end)
    if not okA then return false, L("lobby.download.scenario", "cannot write the scenario request") end
    local answer, err = exchange("mjolnir_scenario_add", "scenario_request.txt", "scenario_reply.txt", request)
    if not answer then return false, err end
    local reply = answer:gsub("%s+$", "")
    if reply:match("^ok") then
        registered[code] = true
        if reply == "ok added" then
            log("map " .. code .. ": registered in memory")
            return true, "added"
        end
        return true, "present"
    end
    return false, reply:gsub("^error ", "")
end

--- Register every map in `codes` that is not registered yet: a map
--- installed in an earlier session and launched since without the launcher
--- (which cooks it in) has no cooked row. Returns how many were added, or
--- nil while the campaign tables are not loaded.
function MapLive.registerAll(codes)
    if not (valid(StaticFindObject(SCENARIOS)) and valid(StaticFindObject(CAMPAIGN))) then return nil end
    local added = 0
    for _, code in ipairs(codes) do
        local ok, how = MapLive.register(code)
        if not ok then
            log("map " .. code .. ": not registered (" .. tostring(how) .. ")")
        elseif how == "added" then
            added = added + 1
        end
    end
    return added
end

--- Where `code` is in this game's campaign list, or, with `index`, move it
--- there first: the index a fireteam's machines must agree on for the map to
--- start (mjolnir_scenario_place). The index, or nil and why.
function MapLive.place(code, index)
    local da = StaticFindObject(CAMPAIGN)
    if not valid(da) then return nil, L("lobby.download.campaign", "the campaign is not loaded") end
    local okA, request = pcall(function()
        return string.format("%x %s%s\n", da:GetAddress(), code, index and (" " .. tostring(math.floor(index))) or "")
    end)
    if not okA then return nil, L("lobby.download.place", "cannot write the place request") end
    local answer, err = exchange("mjolnir_scenario_place", "place_request.txt", "place_reply.txt", request)
    if not answer then return nil, err end
    local reply = answer:gsub("%s+$", "")
    local at = tonumber(reply:match("^ok (%d+)") or "")
    if at then return at end
    return nil, reply:gsub("^error ", "")
end

--- A fireteam client: put `code` where the host has it (`index`, from the
--- host's lobby or vote message), registering it first. Quiet unless it fails.
function MapLive.follow(code, index)
    index = tonumber(index)
    if not (code and index) then return end
    local ok, why = MapLive.register(code)
    if not ok then return log("map " .. code .. ": not registered (" .. tostring(why) .. ")") end
    local at, whyNot = MapLive.place(code, index)
    if at ~= index then log("map " .. code .. ": could not take the host's index " .. index .. " (" .. tostring(whyNot) .. ")") end
end

--- Unmount `paks` (the engine's relative .pak paths; one it never mounted
--- is no error): true, or false and why.
function MapLive.unmount(paks)
    if #paks == 0 then return true end
    local answer, err = exchange("mjolnir_unmount_paks", "unmount_request.txt", "unmount_reply.txt",
        table.concat(paks, "\n") .. "\n")
    if not answer then return false, err end
    local reply = answer:gsub("%s+$", "")
    if reply:match("^ok") then
        log("map update: " .. reply:gsub("^ok ", "") .. " container(s) of the old release unmounted")
        return true
    end
    return false, reply:gsub("^error ", "")
end

--- The hub release of `code` this PC has installed, from the launcher's
--- state: { id, version }, or nil (not from the hub, or no launcher state).
--- Read again at most every few seconds, and decoded only when its text has
--- changed: with 55 maps installed the file is 259 KB, and a decode took
--- ~19 ms and made 4.6 MB of garbage, every 6 s on a host
--- (docs/lua_native_audit.md).
function MapLive.release(code)
    if not releases.at or os.time() - releases.at > 5 then
        releases.at = os.time()
        local appdata = os.getenv("APPDATA")
        local text = appdata and readFile(appdata .. "\\com.devnull9090.mjolnir-launcher\\hub_state.json")
        if text ~= releases.text then
            releases.text = text
            releases.byCode = {}
            local ok, state = pcall(Json.decode, text or "")
            if ok and type(state) == "table" and type(state.installed) == "table" then
                for _, m in ipairs(state.installed) do
                    if type(m) == "table" and type(m.map_code) == "string" and type(m.release_id) == "string" then
                        releases.byCode[m.map_code] = { id = m.release_id, version = tostring(m.version or "?") }
                    end
                end
            end
        end
    end
    return code and releases.byCode[code] or nil
end

--- Whether this PC has `code` at another release than `wanted` (an id). An
--- unknown either side is no difference: a map not from the hub, or a host
--- from before releases were sent.
function MapLive.differs(code, wanted)
    if not (wanted and wanted ~= "") then return false end
    local mine = MapLive.release(code)
    return mine ~= nil and mine.id ~= wanted
end

--- Mount `paks` (the engine's relative .pak paths): true, or false and why.
function MapLive.mount(paks)
    if #paks == 0 then return true end
    local answer, err = exchange("mjolnir_mount_paks", "mount_request.txt", "mount_reply.txt",
        table.concat(paks, "\n") .. "\n")
    worlds.at = nil
    if not answer then return false, err end
    local reply = answer:gsub("%s+$", "")
    if reply:match("^ok") then return true end
    return false, reply:gsub("^error ", "")
end

--- Whether each map in `codes` has its world in a container this game
--- mounted: { [code] = true or false }, from the map registry's index of
--- every container in Paks, the lookup a start's travel takes. A map listed
--- in a maps.json without its containers (a leftover of `mjolnir level bake
--- --install-test`) starts a countdown that never travels: the host waits on
--- MISSION SELECT and the fireteam on STARTING THE NEXT GAME (two PCs,
--- 2026-11-07). nil when the native half cannot say: before MapLive.init, an
--- MJOLNIRLevelLoader from before mjolnir_worlds_known, or no index yet.
--- Asked again after WORLD_SECONDS, after a mount, for a code not asked
--- about yet, or when `fresh`; a native half that could not answer is asked
--- again only after WORLD_SECONDS (the lists ask several times a second).
function MapLive.worlds(codes, fresh)
    if not loaderNative then return nil end
    local due = fresh or not worlds.at or os.clock() - worlds.at > WORLD_SECONDS
    local names = {}
    for _, code in ipairs(codes) do
        if type(code) == "string" and code:match("^[%w_]+$") then
            names[#names + 1] = code
            if not worlds.asked[code] and not worlds.failed then due = true end
        end
    end
    if due and #names > 0 then
        worlds.at, worlds.failed = os.clock(), true
        do
            local answer, why = exchange("mjolnir_worlds_known", "world_request.txt", "world_reply.txt",
                table.concat(names, "\n") .. "\n")
            local reply = answer or ("error " .. tostring(why))
            if not reply:match("^ok") and not worlds.warned then
                worlds.warned = true
                log("map worlds: cannot check (" .. reply:gsub("^error ", ""):gsub("%s+$", "")
                    .. "), so every listed map is offered until it can")
            end
            if reply:match("^ok") then
                worlds.failed = false
                for _, name in ipairs(names) do worlds.asked[name] = true end
                for code, known in reply:gmatch("([%w_]+) ([01])") do
                    if known == "0" and worlds.byCode[code] ~= false then
                        log("map " .. code .. ": its world is in no container here, so it is not offered or started "
                            .. "(a maps.json entry without its map, such as a leftover of mjolnir level bake --install-test)")
                    end
                    worlds.byCode[code] = known == "1"
                end
            end
        end
    end
    if worlds.failed then return nil end
    local out = {}
    for _, code in ipairs(codes) do out[code] = worlds.byCode[code] end
    return out
end

-------------------------------------------------------------------------------
-- Installing
-------------------------------------------------------------------------------

-- Only translate the known replies from mjolnir_map_registry. Paths,
-- error details and any new diagnostics stay verbatim.
local function registryFailure(text)
    if text == "out of memory" then return L("lobby.join.memory", "out of memory") end
    if text == "not a map code" then return L("lobby.download.invalid_code", "not a map code") end
    if text == "this game build is not one MJOLNIR knows" then
        return L("lobby.download.build", "this game build is not one MJOLNIR knows")
    end
    if text == "this game build is not one MJOLNIR knows; maps cannot be mounted live" then
        return L("lobby.download.build_live", "this game build is not one MJOLNIR knows; maps cannot be mounted live")
    end
    if text == "the frontend levels subsystem is not up" then
        return L("lobby.download.registry_wait", "the frontend levels subsystem is not up")
    end
    if text == "the frontend levels subsystem did not take the row" then
        return L("lobby.download.registry_rejected", "the frontend levels subsystem did not take the row")
    end
    local pak = text:match("^the engine refused (.+)$")
    if pak then return L("lobby.download.refused", "the engine refused {file}", { file = pak }) end
    local fn = text:match("^(%a+Pak) is not bound$")
    if fn == "MountPak" or fn == "UnmountPak" then
        return L("lobby.download.unbound", "{functionName} is not bound", { functionName = fn })
    end
    local file = text:match("^no (%a+_request%.txt)$")
    if file == "mount_request.txt" or file == "unmount_request.txt" or file == "scenario_request.txt" then
        return L("lobby.download.no_file", "no {file}", { file = file })
    end
    return text
end

-- The launcher writes plain text in map_install_progress.json. Resolve these
-- messages at display time, leaving the progress data and logs unchanged.
function MapLive.errorText(reason)
    local text = tostring(reason)
    if text == "another map is still installing" then
        return L("lobby.download.busy", "another map is still installing")
    end
    if text == "the MJOLNIR launcher is too old to install maps in game; update it and open it once" then
        return L("lobby.download.launcher_old",
            "the MJOLNIR launcher is too old to install maps in game; update it and open it once")
    end
    if text == "could not start the MJOLNIR launcher" then
        return L("lobby.download.launcher_failed", "could not start the MJOLNIR launcher")
    end
    if text == "That release is not published" then
        return L("lobby.download.not_published", "That release is not published")
    end
    if text == "This mod has no published releases" then
        return L("lobby.download.no_release", "This mod has no published releases")
    end
    local status = text:match("^Download failed: (%d%d%d.*)$")
    if status then return L("lobby.download.http", "Download failed: {status}", { status = status }) end
    local code, detail = text:match("^The hub has no map ([A-Z0-9][A-Z0-9][A-Z0-9])(.*)$")
    if code and (detail == "" or detail:sub(1, 2) == ": ") then
        return L("lobby.download.no_map", "The hub has no map {code}", { code = code }) .. detail
    end
    code = text:match("^([A-Z0-9][A-Z0-9][A-Z0-9]) did not install$")
    if code then return L("lobby.download.install_incomplete", "{code} did not install", { code = code }) end
    local name = text:match("^(.+) must be installed or updated from the launcher, then restart the game%.$")
    if name then
        return L("lobby.download.use_launcher",
            "{name} must be installed or updated from the launcher, then restart the game.", { name = name })
    end
    local mod, features, version = text:match("^(.+) needs a newer MJOLNIR launcher %(it uses (.+); this is launcher (.-)%)%. Update the launcher, then try again%.$")
    if mod then
        return L("lobby.download.upgrade_launcher",
            "{mod} needs a newer MJOLNIR launcher (it uses {features}; this is launcher {version}). Update the launcher, then try again.",
            { mod = mod, features = features, version = version })
    end
    name, code = text:match("^(.+) already uses the map code ([A-Z0-9][A-Z0-9][A-Z0-9])%. Uninstall it first%.$")
    if name then
        return L("lobby.download.code_taken", "{name} already uses the map code {code}. Uninstall it first.",
            { name = name, code = code })
    end
    name, detail = text:match("^(.+) needs (.+) enabled%. Install that version in the launcher and restart the game%.$")
    if name then
        return L("lobby.download.require",
            "{name} needs {dependency} enabled. Install that version in the launcher and restart the game.",
            { name = name, dependency = detail })
    end
    name, detail = text:match("^(.+) needs (.+), but no published release matches$")
    if name then
        return L("lobby.download.dependency_missing", "{name} needs {dependency}, but no published release matches",
            { name = name, dependency = detail })
    end

    -- hub.rs appends RELAUNCH only after the files have been installed.
    local restart = "Quit the game and start it again from the MJOLNIR launcher; the map will be ready."
    if text:sub(-#restart - 1) == " " .. restart then
        local prefix = text:sub(1, -#restart - 2)
        local help = L("lobby.download.restart_ready",
            "Quit the game and start it again from the MJOLNIR launcher; the map will be ready.")
        name, detail = prefix:match("^(.+) is installed, but (.+) needs its assets restored first%.$")
        if name then
            return L("lobby.download.assets", "{name} is installed, but {dependency} needs its assets restored first.",
                { name = name, dependency = detail }) .. " " .. help
        end
        name, detail = prefix:match("^(.+) is installed, but (.+) already has files in the game%.$")
        if name then
            return L("lobby.download.conflict", "{name} is installed, but {dependency} already has files in the game.",
                { name = name, dependency = detail }) .. " " .. help
        end
        name, detail = prefix:match("^(.+) is installed, but cannot load while the game is running: (.+)$")
        if name then
            return L("lobby.download.live_failed", "{name} is installed, but cannot load while the game is running: {error}",
                { name = name, error = detail }) .. " " .. help
        end
    end
    return registryFailure(text)
end

--- The install in flight: { code, event } (the last event), or nil.
function MapLive.current()
    return job and { code = job.code, event = job.event } or nil
end

local function finish(event)
    local j = job
    job = nil
    if not j then return end
    j.event = event
    log(string.format("map install %s: %s%s", j.code, event.stage, event.message and (" (" .. event.message .. ")") or ""))
    for _, cb in ipairs(j.listeners) do pcall(cb, event) end
end

local function emit(event)
    if not job then return end
    job.event = event
    for _, cb in ipairs(job.listeners) do pcall(cb, event) end
end

-- Estimate from bytes on this transfer, before the network report rounds
-- to a whole percent. Smooth one-second samples and forget an old speed
-- after a stall, retry or size correction. Never include time spent in
-- the prompt or in signature checks and mounting.
function MapLive.download(transfer, received, total, now, stamp)
    received = math.max(0, received)
    local e = { stage = "download", received = received, total = total, at = stamp }
    if not total or total <= 0 then
        e.total = nil
        transfer.speed = nil
        return e
    end
    e.percent = math.min(100, received * 100.0 / total)
    local s = transfer.speed
    if not s or total ~= s.total or received < s.last or now - s.moved >= 5 or now < s.at then
        transfer.speed = { total = total, last = received, bytes = received, at = now, moved = now, start = now }
        return e
    end
    if received > s.last then
        s.moved, s.last = now, received
        local dt = now - s.at
        if dt >= 1 then
            local rate = (received - s.bytes) / dt
            s.rate = s.rate and (s.rate * 0.65 + rate * 0.35) or rate
            s.at, s.bytes = now, received
        end
    end
    if s.rate and s.rate > 0 and now - s.start >= 2 and received < total then
        local seconds = math.ceil((total - received) / s.rate)
        if seconds <= 35999 then e.eta = seconds end
    end
    return e
end

local function poll()
    if not job then return end
    local text = readFile(nativeDir .. "map_install_progress.json")
    local ok, p = false, nil
    if text and text ~= job.lastText then
        ok, p = pcall(Json.decode, text)
        job.lastText = text
        job.heard = os.time()
    end
    if ok and type(p) == "table" then
        if p.stage == "done" then
            emit({ stage = "installing", message = L("lobby.download.loading", "Loading the map") })
            local function list(t)
                local out = {}
                for _, path in ipairs(type(t) == "table" and t or {}) do
                    if type(path) == "string" then out[#out + 1] = path end
                end
                return out
            end
            -- An update: the previous release's containers out first, and
            -- whatever of it is still loaded collected, so the map's packages
            -- load from the new release.
            local old = list(p.unmount)
            if #old > 0 then
                local out, whyOut = MapLive.unmount(old)
                if not out then
                    return finish({ stage = "error", message = L("lobby.download.unload",
                        "The update installed, but the old release could not be unloaded now ({error}). It will be there after a restart.",
                        { error = registryFailure(tostring(whyOut)) }) })
                end
                pcall(function()
                    StaticFindObject("/Script/Engine.Default__KismetSystemLibrary"):CollectGarbage()
                end)
            end
            releases.at = nil
            local paks = list(p.mount)
            local mounted, why = MapLive.mount(paks)
            if not mounted then
                return finish({ stage = "error", message = L("lobby.download.load",
                    "The map installed, but could not be loaded now ({error}). It will be there after a restart.",
                    { error = registryFailure(tostring(why)) }) })
            end
            local reg, whyReg = MapLive.register(job.code)
            if not reg then
                return finish({ stage = "error", message = L("lobby.download.register",
                    "The map installed, but could not be registered now ({error}). It will be there after a restart.",
                    { error = registryFailure(tostring(whyReg)) }) })
            end
            return finish({ stage = "ready", version = p.version, release = p.release_id, updated = #old > 0 })
        elseif p.stage == "error" then
            return finish({ stage = "error", message = tostring(p.message
                or L("lobby.download.failed", "the install failed")) })
        elseif p.stage == "download" then
            -- The hub streams the archive without a length; its listing has one.
            local listing = catalog.byCode[job.code]
            local total = tonumber(p.total)
            if not total or total <= 0 then
                local release = listing and listing.release
                total = type(release) == "table" and (not job.release or job.release == release.id)
                    and tonumber(release.file_size) or nil
            end
            emit(MapLive.download(job, tonumber(p.received) or 0, total, os.clock(), os.time()))
        end
    end
    -- The launcher gone without a word, or silent for too long.
    if os.time() - (job.checked or 0) >= 1 then
        job.checked = os.time()
        local route = Games.claim("map_install_status.txt")
        call(nativeDir .. "mjolnir_lobby.dll", "mjolnir_map_install_status")
        local status = Games.reply("map_install_status.txt", route) or ""
        local code = status:match("^exited (%d+)")
        if code then
            -- Its last word may have landed after this poll read the file:
            -- an outcome there is the next poll's to act on.
            local last = readFile(nativeDir .. "map_install_progress.json") or ""
            if not (last:find('"stage":"done"', 1, true) or last:find('"stage":"error"', 1, true)) then
                return finish({ stage = "error", message = L("lobby.download.exit",
                    "The MJOLNIR launcher stopped (exit {code}).",
                    { code = code }) })
            end
        end
    end
    if os.time() - (job.heard or job.started) > STALL_SECONDS then
        return finish({ stage = "error", message = L("lobby.download.timeout",
            "No word from the MJOLNIR launcher for two minutes.") })
    end
    ExecuteInGameThreadWithDelay(POLL_MS, poll)
end

--- Install `code` from the hub. `onEvent` hears { stage = "download",
--- received, total, percent, eta, at } (total, percent and eta may be
--- unknown), { stage = "installing" }, then { stage = "ready" } or
--- { stage = "error", message }. A second call for the map already
--- installing joins it. Returns false and why when it cannot start.
function MapLive.install(code, onEvent, release)
    if job then
        if job.code ~= code then
            return false, L("lobby.download.other", "Another map ({code}) is downloading.", { code = job.code })
        end
        if release and job.release ~= release then
            return false, L("lobby.download.release", "Another release of {code} is downloading.", { code = code })
        end
        job.listeners[#job.listeners + 1] = onEvent
        if job.event then pcall(onEvent, job.event) end
        return true
    end
    if release and not release:match("^[%x%-]+$") then
        return false, L("lobby.download.bad_release", "not a release id")
    end
    local request = code .. (release and (" " .. release) or "")
    os.remove(nativeDir .. "map_install_reply.txt")
    local route = Games.put("map_install_request.txt", request, "map_install_reply.txt")
    if not route then return false, L("lobby.download.request", "cannot write the request") end
    os.remove(nativeDir .. "map_install_progress.json")
    local ok, err = call(nativeDir .. "mjolnir_lobby.dll", "mjolnir_map_install")
    if not ok then return false, err end
    local reply = (Games.reply("map_install_reply.txt", route)
        or ("error " .. L("lobby.download.no_reply", "no reply"))):gsub("%s+$", "")
    if not reply:match("^ok") then return false, (reply:gsub("^error ", "")) end
    job = { code = code, release = release, listeners = { onEvent }, started = os.time(), heard = os.time(),
        event = { stage = "start" } }
    log("map install " .. code .. (release and (" release " .. release) or "") .. ": started")
    pcall(onEvent, job.event)
    ExecuteInGameThreadWithDelay(POLL_MS, poll)
    return true
end

--- What a size in bytes reads as.
function MapLive.size(bytes)
    bytes = tonumber(bytes)
    if not bytes then return "?" end
    if bytes >= 1024 * 1024 then return string.format("%.1f MB", bytes / (1024 * 1024)) end
    return string.format("%d KB", math.max(1, math.floor(bytes / 1024 + 0.5)))
end

function MapLive.init(deps)
    Json, Games, log = deps.Json, deps.Games, deps.log
    nativeDir, loaderNative, mapsDir = deps.nativeDir, deps.loaderNative, deps.mapsDir
    worldContext = deps.worldContext
end

return MapLive
