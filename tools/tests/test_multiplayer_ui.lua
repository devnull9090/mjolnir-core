-- Run from the repository root with Lua 5.4, or Python + lupa:
-- python -c "from lupa import LuaRuntime; LuaRuntime().execute(open('tools/tests/test_multiplayer_ui.lua').read())"
local model = dofile("mods/MJOLNIRHud/Scripts/scoreboard.lua")
local function eq(actual, expected, label)
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function player(index, team, kills, captures, deaths)
    return { index = index, team = team, kills = kills or 0, captures = captures or 0, deaths = deaths or 0 }
end

-- CTF groups by the reported team and orders by captures, not kills.
local players = { player(7, "Blue", 20, 0), player(4, "Red", 3, 2), player(1, "Red", 9, 1), player(0, nil, 1, 0) }
local rows = model.rows(players, model.modes.ctf, { Red = 3, Blue = 0 })
eq(#rows, 7)
eq(rows[1].team, "Red"); eq(rows[1].total, 3)
eq(rows[2].player.index, 4); eq(rows[3].player.index, 1)
eq(rows[4].team, "Blue"); eq(rows[6].team, "Unassigned")
eq(rows[7].player.index, 0)
-- A team row's kills and deaths are its players', those who left included,
-- as the team's score keeps what they earned (#495).
local quit = player(3, "Red", 5, 0, 4)
quit.left = true
quit.assists = 3
rows = model.rows({ player(4, "Red", 3, 0, 2), player(1, "Red", 9, 0, 1), player(7, "Blue", 20, 0, 6), quit },
    model.modes.team_slayer, { Red = 17, Blue = 20 })
eq(rows[1].team, "Red"); eq(rows[1].count, 2); eq(rows[1].kills, 17); eq(rows[1].deaths, 7)
eq(rows[4].team, "Blue"); eq(rows[4].kills, 20); eq(rows[4].deaths, 6)
eq(rows[1].assists, 3); eq(rows[4].assists, 0)
eq(#rows, 5)
-- Both empty teams remain legible. Unknown/non-player teams are never Red.
eq(#model.rows({}, model.modes.ctf, {}), 2)
eq(model.team("None"), nil); eq(model.team("Green"), nil)
-- Full rosters and uneven teams use all sixteen slots, not eight per team.
local full = {}
for i = 0, 15 do full[i] = player(i, i == 15 and nil or "Red", i) end
full[15].team = nil
rows = model.rows(full, model.modes.team_slayer, { Red = 120 })
eq(#rows, 19); eq(rows[1].count, 15); eq(rows[2].player.index, 14)
eq(rows[17].team, "Blue"); eq(rows[19].player.index, 15)
-- FFA has no team headings. Ties use kills, fewer deaths, then stable index.
rows = model.rows({ player(2, "Red", 3, 9, 2), player(1, "Blue", 3, 0, 1), player(0, nil, 3, 0, 1) }, model.modes.slayer)
eq(#rows, 3); eq(rows[1].player.index, 0); eq(rows[2].player.index, 1)
full[14].left = true
eq(#model.rows(full, model.modes.slayer), 15)

-- A lead is by the mode's score alone. Deaths break ties on the full
-- board, but must never choose a portrait for a shared lead.
do
    local match = { mode = model.modes.slayer, players = {}, teams = {} }
    local function check(score, leader)
        local summary = model.summary(match, 0)
        eq(summary.right, score, "highest active score")
        eq(summary.leaderIndex, leader, "sole leader")
    end
    check(0, nil)
    match.players[0] = player(0, nil, 0)
    check(0, nil)
    match.players[0].kills = -1
    match.players[1] = player(1, nil, -2)
    check(-1, 0)
    match.players[1].kills, match.players[1].deaths = -1, 3
    check(-1, nil)
    match.players[2] = player(2, nil, 5)
    check(5, 2)
    match.players[2].left = true
    check(-1, nil)
    -- A free-for-all biped may expose Red on only one machine.
    match.players[0].team = "Red"
    local output = model.results(match, 0, 1000)
    assert(not output:find("\tRed\t", 1, true), "FFA standings omit the biped's incidental side")
end

-- Drive the real HUD through its scheduled poll and incident hook using a
-- minimal reflected game. These tests assert visible results, not local helpers.
local FakeMedals = dofile("tools/tests/fake_medals.lua")
local GameMedals = dofile("tools/tests/fake_game_medals.lua")
local function runHUD(variant, client, variantFile, listing, identities, ui)
    ui = ui or {}
    local time, scheduled, held = 5, nil, true
    local written, commands, shared, printed = {}, {}, {}, ui.printed or {}
    -- Hooks by function path; the match log's files in memory, by path; what
    -- this machine asked its host over ServerExecRPC.
    local hooks, files, asked = {}, {}, {}
    -- The asks for the match so far (Scripts/standings.lua), kept apart.
    local standingsAsked = {}
    local function memfile(path, mode)
        if mode:match("^r") then
            local data = files[path]
            if not data then return nil end
            return { read = function() return data end, close = function() end }
        end
        if mode:match("^w") or not files[path] then files[path] = "" end
        return { write = function(_, ...)
            for _, v in ipairs({ ... }) do files[path] = files[path] .. tostring(v) end
            return true
        end, close = function() return true end }
    end
    local widgets, names, teams = {}, ui.names or { "Alpha", "Bravo", "Charlie" }, {}
    local focused
    local classPins = {}
    local transient = { IsValid = function() return true end,
        GetFullName = function() return "Package /Engine/Transient" end }
    -- A remote player's controller on the host: what it is sent, with the
    -- podium's clock by itself.
    local remote = { sent = {}, clock = {}, IsValid = function() return true end, GetAddress = function() return 4242 end,
        IsLocalController = function() return false end,
        Player = { IsValid = function() return true end }, PlayerState = { IsValid = function() return true end,
            GetPlayerName = function() return { ToString = function() return "Charlie" end } end } }
    remote.PlayerState.GetPlayerId = function() return ui.ids and ui.ids[3] or 263 end
    remote.PlayerState.BlamPlayerStateComponent = setmetatable({}, { __index = function() return ui.indices and ui.indices[3] or 2 end })
    remote.ClientMessage = function(_, msg, kind)
        local list = msg:find("^MJOLNIR|podium|") and remote.clock or remote.sent
        list[#list + 1] = kind .. " " .. msg
    end
    local function block()
        return setmetatable({ IsValid = function() return true end,
            SetText = function(self, v)
                self.text = v
                self.textWrites = (rawget(self, "textWrites") or 0) + 1
            end,
            SetClipping = function(self, v) self.clipping = v end,
            SetTextOverflowPolicy = function(self, v) self.overflow = v end,
            SetVisibility = function(self, v)
                self.visibility = v
                self.visibilityWrites = (rawget(self, "visibilityWrites") or 0) + 1
            end,
            GetVisibility = function(self) return rawget(self, "visibility") or 0 end,
            SetBrushColor = function(self, v) self.color = v end,
            SetColorAndOpacity = function(self, v) self.tint = v end,
            SetRenderOpacity = function(self, v) self.opacity = v end,
            SetRenderTranslation = function(self, v) self.translation = v end,
            ForceLayoutPrepass = function(self)
                self.measures = (rawget(self, "measures") or 0) + 1
            end,
            GetDesiredSize = function(self) return { X = rawget(self, "desiredWidth") or 0, Y = rawget(self, "desiredHeight") or 0 } end,
            SetRenderScale = function(self, v) self.scale = v end,
            SetRenderTransformPivot = function(self, v) self.pivot = v end,
            SetAnchorsInViewport = function(self, v) self.bounds = v end,
            SetOwningPlayer = function(self, v) self.owner = v end,
            GetOwningPlayer = function(self) return rawget(self, "owner") end,
            SetAnchors = function(self, v) self.anchors = v end,
            SetAlignment = function(self, v) self.alignment = v end,
            SetPosition = function(self, v) self.position = v end,
            SetWidthOverride = function(self, v) self.width = v end,
            SetHeightOverride = function(self, v) self.height = v end,
            SetBrushFromTexture = function(self, tex) self.brush = tex end,
            SetBrushFromSoftTexture = function(self, path, match)
                assert(ui.stream and not match)
                ui.stream[#ui.stream + 1] = { image = self, path = path }
            end,
            -- The weapon's brush: the game's icon material, made dynamic.
            SetBrushFromMaterial = function(self, m)
                self.brush = m
                self.mid = { params = {},
                    SetTextureParameterValue = function(mid, k, v) mid.params[k] = v end,
                    SetScalarParameterValue = function(mid, k, v) mid.params[k] = v end }
            end,
            GetDynamicMaterial = function(self) return self.mid end,
            SetFont = function(self, f) self.font = f end,
            GetText = function(self) return { ToString = function() return self.text or "" end } end,
            HasKeyboardFocus = function(self) return self == focused end,
            SetFocus = function(self) focused = self end,
            SetPadding = function(self, v) self.padding = v end,
            SetHorizontalAlignment = function(self, v) self.across = v end,
            AddToViewport = function(self, z) self.z = z end },
            { __index = function(t, k) local child = block(); rawset(t, k, child); return child end })
    end
    local function biped(index)
        -- Its unit is that player's: the board reads a stored biped's team
        -- only while it still is (#347).
        local unit = { IsValid = function() return true end, IsControlledByAnyPlayer = function() return true end,
            GetControllingPlayerDatumIndex = function() return index end }
        return { IsValid = function() return true end, GetAddress = function(self) return self end,
            GetComponentByClass = function() return unit end,
            K2_GetActorLocation = function() return { X = index * 100, Y = 1, Z = 2 } end,
            BlamGameTeam = { GetGameTeamString = function()
            return { ToString = function() return "EBlamMultiplayerTeam::" .. (teams[index] or "None") end }
        end } }
    end
    -- The world the controller is in (setWorld moves it); every class loaded.
    local worldName, loads = "World /Game/Levels/Halo1/Solo/DCN/DCN.DCN", {}
    local world = { GetFullName = function() return worldName end,
        AuthorityGameMode = { IsValid = function() return not client end },
        GameState = { PlayerArray = { ForEach = function(_, fn)
            for i, name in ipairs(names) do
                local ps = { BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = ui.indices and ui.indices[i] or i - 1 },
                    GetAddress = function() return ui.addresses and ui.addresses[i] or 1000 + i end,
                    GetPlayerId = function() return ui.ids and ui.ids[i] or 260 + i end,
                    PlayFabEntityId = ui.entities and ui.entities[i],
                    GetPlayerName = function() return { ToString = function() return name end } end,
                    GetPawn = function() return nil end }
                fn(i, { get = function() return ps end })
            end
        end } } }
    local pc = { IsValid = function() return not ui.nobody end, GetWorld = function() return world end,
        IsInputKeyDown = function() return held end,
        ServerExecRPC = function(_, msg)
            local list = msg:find("MJOLNIR|standings?|", 1, true) and standingsAsked or asked
            list[#list + 1] = msg
        end,
        PlayerState = { BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = ui.localSeat or 1 },
            GetPlayerName = function() return { ToString = function() return "Bravo" end } end } }
    remote.GetWorld = pc.GetWorld
    -- The game's own medal display, where a test has one (fake_game_medals.lua).
    local game = ui.native and GameMedals.new({ seat = ui.localSeat or 1, clock = function() return time end }) or nil
    if game then
        pc.MyHUD = game.hud
        world.GameState.GetComponentByClass = function(_, class) return class.handler and game.handler or nil end
    end
    local guestGame = game and ui.split and GameMedals.new({ seat = -1, clock = function() return time end }) or nil
    local locals = { { PlayerController = pc, ControllerId = 0 } }
    if ui.split then
        locals[2] = { ControllerId = 1, PlayerController = {
            IsValid = function() return true end, IsLocalController = function() return true end,
            IsInputKeyDown = function() return ui.guestHeld end, MyHUD = guestGame and guestGame.hud,
            PlayerState = { IsValid = function() return true end, GetAddress = function() return 1002 end,
                BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = -1 } },
        } }
    end
    local env, bots
    -- The chat's key binds (Scripts/chat.lua), by key name.
    local binds = {}
    -- The input modes the chat set (UI-only while typing).
    local modes = {}
    local pumps = { 0 }
    local medalExports = FakeMedals.new()
    env = setmetatable({ FText = function(v) return v end, FName = function(v) return v end,
        ModRef = { GetSharedVariable = function(_, key) return shared[key] end,
            SetSharedVariable = function(_, key, value) shared[key] = value end },
        EObjectFlags = { RF_Transient = 64 }, EInternalObjectFlags = { RootSet = 1073741824 },
        StaticConstructObject = function(cls, outer, name, flags, internal)
            assert(outer == transient and flags == 64 and internal == 1073741824)
            local pin = { IsValid = function() return true end,
                IsA = function(_, expected) return expected == cls end,
                HasAnyInternalFlags = function(_, expected) return expected == internal end }
            classPins["/Engine/Transient." .. name] = pin
            return pin
        end,
        Key = setmetatable({}, { __index = function(_, k) return k end }),
        -- MJOLNIRBlamConsole's native half: each pump counted. MJOLNIRLobby's
        -- medal exports are a stand-in over the real catalogue.
        package = { loadlib = function(dll, name)
            if name == "mjolnir_location" then return ui.location end
            if medalExports[name] then return medalExports[name] end
            if name == "mjolnir_helmet_get" and ui.armor then return dll:find("MJOLNIRLevelLoader", 1, true) and ui.armor or nil end
            return function() pumps[1] = pumps[1] + 1 end
        end },
        RegisterKeyBind = function(key, _, fn) binds[key] = fn end,
        -- The HUD's own modules run in this environment too, as in the game.
        dofile = function(path)
            assert(not (ui.lacks and path:find(ui.lacks, 1, true)), "cannot open " .. path)
            local module = assert(loadfile((path:gsub("\\", "/")), "t", env))()
            if (ui.split or ui.roster) and path:match("roster%.lua$") then
                module.new = function()
                    return { read = function() return ui.roster end }
                end
            end
            if path:match("bots%.lua$") then bots = module end
            if path:match("MJOLNIRCore/Scripts/ModSettings%.lua$") then
                module.load = function(_, defaults) return defaults end
            elseif path:match("ModSettings%.lua$") and ui.pve then
                module.load = function(id, defaults)
                    eq(id, "MJOLNIRHud")
                    eq(defaults.pve_feed, "off")
                    return module.merge(defaults, { values = { pve_feed = ui.pve } })
                end
            end
            if path:match("variant%.lua$") and ui.minutes then module.timeLimit = function() return ui.minutes end end
            if path:match("podium_stage%.lua$") and ui.podium then return ui.podium end
            if ui.podium and (path:match("hud_controls%.lua$") or path:match("Scripts\\markers%.lua$")) then
                local new, did = module.new, ui.podium.did
                module.new = function(...)
                    local made = new(...)
                    if made.follow then
                        local follow = made.follow
                        made.follow = function(...)
                            did.followed = (did.followed or 0) + 1
                            did.hidden, did.guest = select(4, ...), select(7, ...)
                            return follow(...)
                        end
                    else did.controls = made end
                    return made
                end
            end
            return module
        end,
        print = function(line) printed[#printed + 1] = tostring(line) end, os = { clock = function() return time end, time = function() return 1000 end,
            remove = function(path) files[path] = nil end },
        io = { open = function(path, mode)
            mode = mode or "r"
            local own = path:match("MJOLNIRHud[\\/]([%w_]+%.%w+)$")
            if own == "pve_check.json" then
                if ui.readonly then return nil end
                return memfile(path, mode)
            end
            if own and (own:match("^match_") or own:match("^claim_") or own:match("^chat_")) then
                return memfile(path, mode)
            end
            -- The Blam console's mailbox (slash commands): never the real file.
            if path:match("MJOLNIRBlamConsole[\\/]native[\\/]request%.txt$") then return memfile(path, mode) end
            if path:match("MJOLNIRLobby[\\/]listing%.txt$") then
                if listing and mode:match("^r") then
                    return { read = function() return listing .. "\n" end, close = function() end }
                end
                return nil
            end
            -- MJOLNIRLobby's roster of hub accounts (docs/player_identity.md).
            if path:match("MJOLNIRLobby[\\/]identities%.txt$") then
                if identities and mode:match("^r") then
                    return { read = function() return identities end, close = function() end }
                end
                return nil
            end
            if path:match("last_match.txt$") and mode == "w" then
                return { write = function(self, ...)
                    for _, v in ipairs({ ... }) do written[#written + 1] = v end
                    return self
                end, close = function() return not ui.writeFailed end }
            end
            if path:match("variants[\\/][%w_]+%.mglo$") then
                return variantFile and io.open(variantFile, "rb") or nil
            end
            -- A hub avatar MJOLNIRLobby has cached (docs/player_identity.md).
            local avatar = path:match("av_([%w%-]+)%.png$")
            if avatar and mode:match("^r") then
                if ui.pending and ui.pending[avatar] then return nil end
                return { read = function() return "png" end, close = function() end }
            end
            if path:match("running.txt$") then
                return { read = function() return "DCN\t" .. variant .. "\t" .. (ui.title or "Danger Canyon") end, close = function() end }
            end
            return io.open(path, mode)
        end },
        FindAllOf = function(class)
            if ui.lookup and (class == "WBP_NavpointWidgetPlayer_C" or class == "PlayerController") then
                ui.lookup.scanned = true
            end
            if class == "WBP_NavpointWidgetPlayer_C" then return ui.tags or {} end
            return class == "PlayerController" and not ui.alone and { remote } or {}
        end,
        FindFirstOf = function(class)
            if class ~= "GameEngine" then return nil end
            return { IsValid = function() return true end,
                GetOuter = function() return transient end,
                GameViewport = { GameInstance = { LocalPlayers = locals } } }
        end,
        RegisterHook = function(path, fn)
            if ui.noHook and path:find(ui.noHook, 1, true) then error("no such function") end
            hooks[path] = fn
        end,
        RegisterConsoleCommandHandler = function(name, fn) hooks[name] = fn end,
        NotifyOnNewObject = function(path, fn)
            hooks["new " .. path] = fn
            if path:find("WBP_HUD_Main", 1, true) then ui.newHud = fn end
        end,
        ExecuteInGameThread = function(fn) fn() end,
        ExecuteInGameThreadWithDelay = function(_, fn) scheduled = fn end,
        StaticFindObject = function(path)
            if ui.flow and path:find("^/Script/BlamEngine%.Blam%a+Subsystem:") then
                return { IsValid = function() return path:find(ui.flow .. ":", 1, true) ~= nil end }
            end
            if ui.lookup and (path == "/Script/Engine.PlayerController" or path:find("%.WBP_NavpointWidgetPlayer_C$")) then
                return { IsValid = function() return true end, path = path }
            end
            if ui.lookup and path:find("Default__GameplayStatics", 1, true) then
                return { IsValid = function() return true end, GetPlayerController = function() return pc end,
                    GetAllActorsOfClass = function(_, w, class, out)
                        assert(w == world and class.path == "/Script/Engine.PlayerController")
                        assert(not next(out), "out array must not retain the previous widget query")
                        ui.lookup.controllers = true
                        out[1] = { get = function() return remote end }
                    end }
            end
            if path:find("Default__KismetInternationalizationLibrary", 1, true) then
                return { IsValid = function() return true end, GetCurrentLanguage = function()
                    ui.languageReads = (ui.languageReads or 0) + 1
                    return ui.language or "en"
                end }
            end
            local native = game and game.object(path)
            if native then return native end
            if ui.podium and path:find("ReceiveTick", 1, true) then return { IsValid = function() return true end } end
            if ui.split and path:find("Default__GameMapsSettings", 1, true) then
                return { IsValid = function() return true end, bUseSplitscreen = true, TwoPlayerSplitscreenLayout = ui.layout }
            end
            if ui.split and path:find("Default__WidgetLayoutLibrary", 1, true) then
                return { GetViewportSize = function() return { X = 1920, Y = 1080 } end, GetViewportScale = function() return 0.5 end }
            end
            if path == "/Script/BlamSynchronization.BlamObjectSynchronizationComponent" then return { sync = true } end
            if path:find("Default__BP_Cradle_MainNumber_TextStyle_C", 1, true) then
                if not ui.ink then return nil end
                return { IsValid = function() return true end, Color = ui.ink }
            end
            if ui.loading and path:find("SubsystemBlueprintLibrary") then
                return { GetGameInstanceSubsystem = function()
                    ui.loading.lookups = (ui.loading.lookups or 0) + 1
                    return {
                        IsValid = function() return true end,
                        GetNonBlockingLoadScreenRefCount = function() return ui.loading.count end,
                        NonBlockingLoadScreenUWidget = { Get = function() return {
                            IsValid = function() return true end, IsInViewport = function() return true end,
                            IsVisible = function() return ui.loading.visible end,
                        } end },
                    }
                end }
            end
            if path:find("^/Engine/Transient%.MJOLNIR_UI_ClassPin_") then return classPins[path] end
            if path:find("GameplayStatics") then return { GetPlayerController = function() return pc end } end
            -- The feed's pictures: our glyphs, the game's silhouettes and
            -- icon material, its fonts.
            if ui.noUnitIcons and path:find("/UnitTypes/", 1, true) then return nil end
            if ui.noMedals and path:find("/Hud/Medals/", 1, true) then return nil end
            if ui.noGlyphs and path:find("/MJOLNIR/UI/Icons/", 1, true) then return nil end
            if path:find("^/Game/MJOLNIR/UI/Icons/") or path:find("^/Game/UI/Hud/") or path:find("^/Game/Fonts/") then
                return { IsValid = function() return true end, path = path,
                    Blueprint_GetSizeX = function() return 312 end, Blueprint_GetSizeY = function() return 112 end }
            end
            if path:find("KismetRenderingLibrary") then
                return { IsValid = function() return true end,
                    ImportFileAsTexture2D = function(_, _, file)
                        return { IsValid = function() return true end, file = file,
                            GetAddress = function() return file end, -- one for each account
                            GetFullName = function() return "Texture2D /Engine/Transient." .. file:match("(av_[%w%-]+)%.png$") end }
                    end }
            end
            if path:find("KismetSystemLibrary") then
                return { MakeSoftClassPath = function(_, p) return p end,
                    MakeSoftObjectPath = function(_, p) return p end,
                    Conv_SoftObjPathToSoftObjRef = function(_, p) return p end,
                    LoadAsset_Blocking = function(_, p)
                        if p:find("/Hud/Medals/", 1, true) then ui.blockedMedal = true end
                    end,
                    Conv_SoftClassPathToSoftClassRef = function(_, p) return p end,
                    LoadClassAsset_Blocking = function(_, p)
                        loads[#loads + 1] = p
                        return { IsValid = function() return true end, path = p }
                    end,
                    ExecuteConsoleCommand = function(_, _, command) commands[#commands + 1] = command end }
            end
            return { IsValid = ui.lookup and function() return true end,
                GetAllWidgetsOfClass = function(_, w, out, class, top)
                    assert(w == world and class.path:find("%.WBP_NavpointWidgetPlayer_C$") and top == false)
                    ui.lookup.tags = true
                    for i, widget in ipairs(ui.tags) do out[i] = { get = function() return widget end } end
                end,
                SetInputMode_UIOnlyEx = function(_, _, focus)
                    focused = focus
                    modes[#modes + 1] = focus and "ui" or "ui-nofocus"
                end,
                SetInputMode_GameOnly = function() focused = nil; modes[#modes + 1] = "game" end,
                Create = function(_, _, cls)
                local w = block()
                rawset(w, "classPath", type(cls) == "table" and rawget(cls, "path") or nil)
                -- Older UI containers predate the portrait, or even the feed rows.
                if #widgets == 0 and (ui.textFeed or ui.oldBars) then
                    local absent = { IsValid = function() return false end }
                    rawset(w, "ScoreLeaderAvatarBox", absent)
                    if ui.textFeed then rawset(w, "FeedEdge0", absent) end
                end
                if ui.flatBars then rawset(w, "ScoreLeftTip", { IsValid = function() return false end }) end
                if ui.oldBoard then rawset(w, "AssistsH", { IsValid = function() return false end }) end
                widgets[#widgets + 1] = w
                return w
            end }
        end }, { __index = _G })
    env._G = env -- each mod has its own ModRef
    assert(loadfile("mods/MJOLNIRHud/Scripts/main.lua", "t", env))()
    local function poll(seconds)
        time = time + (seconds or 1.1)
        if game then game.frame() end
        scheduled()
    end
    --- Raises an incident without polling; `damage` = { modifier, damage tag }.
    local function raise(name, cause, effect, value, damage)
        local incidentHook
        for path, fn in pairs(hooks) do
            if path:find("OnIncident_Event", 1, true) then incidentHook = fn end
        end
        damage = damage or {}
        incidentHook(nil, { get = function() return { Name = { ToString = function() return name end },
            CausePlayerAbsoluteIndex = cause, EffectPlayerAbsoluteIndex = effect, CustomValue = value,
            DamageReportingInfo = { Modifier = damage.modifier,
                Type = { TagName = { ToString = function() return damage.damage or "Blam.DamageReporting.Type.Invalid" end } } },
            -- A seated bot has a biped but no player index.
            CauseObjectActor = damage.attacker or (cause and cause >= 0 and biped(cause) or nil),
            EffectObjectActor = damage.victim or (effect and effect >= 0 and biped(effect) or nil) } end })
        if game then game.after(name, cause, hooks) end
    end
    local function incident(name, cause, effect, value, damage)
        raise(name, cause, effect, value, damage)
        poll()
    end
    --- Several incidents in one tick, as the game raises a kill's medals.
    local function burst(list)
        for _, i in ipairs(list) do raise(i[1], i[2], i[3], i[4], i[5]) end
        poll()
    end
    -- One setup step a tick (SetupBudget): the incident hook, the name tag
    -- watch, the feed, then the board, each on a tick of its own at the same
    -- moment.
    poll()
    scheduled()
    scheduled()
    scheduled()
    -- The feed and the board by their class: other parts of the HUD make
    -- widgets too, in an order that depends on the tick.
    if ui.split then poll(1.1) end
    local function made(name, owner)
        for _, w in ipairs(widgets) do
            if tostring(rawget(w, "classPath") or ""):find(name, 1, true) and (not owner or rawget(w, "owner") == owner) then return w end
        end
    end
    return { board = made("WBP_MJOLNIRScoreboard"), feed = made("WBP_MJOLNIRKillFeed"), teams = teams, incident = incident, poll = poll, burst = burst,
        guest = ui.split and made("WBP_MJOLNIRKillFeed", locals[2].PlayerController),
        -- Time passes without a poll (the per-frame animation's view).
        wait = function(seconds) time = time + seconds end,
        hold = function(v) held = v; poll() end,
        written = function() return table.concat(written) end, commands = commands, shared = shared,
        hooks = hooks, asked = asked, standingsAsked = standingsAsked, remote = remote, binds = binds, widgets = widgets, modes = modes, pumps = pumps,
        loads = loads, bots = bots, game = game, guestGame = guestGame, raise = raise,
        --- The game's report of a death on this PC, of its player or its second.
        die = function(killer, attackers, guest) (guest and guestGame or game).die(hooks, killer, attackers) end,
        setWorld = function(name) worldName = name end,
        --- How many lines of the mod's log have `text` in them.
        logged = function(text)
            local count = 0
            for _, line in ipairs(printed) do if line:find(text, 1, true) then count = count + 1 end end
            return count
        end,
        --- The match log's file whose name matches `pattern`, and its name.
        file = function(pattern)
            for path, data in pairs(files) do
                local name = path:match("([^\\/]+)$")
                if name:match(pattern) then return data, name end
            end
            return nil
        end }
end

-- CU5 gives Player 2 an invalid PlayerState index. The simulation's seat
-- may have a different number than the controller. Never claim a remote
-- player who happens to have the same user ID.
for layout = 0, 1 do
    local ui = { split = true, layout = layout, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0 }
    local h = runHUD("slayer", false, nil, nil, nil, ui)
    local a, b = h.feed, assert(h.guest)
    eq(a.bounds.Minimum.X, 0); eq(a.bounds.Minimum.Y, 0)
    eq(b.bounds.Maximum.X, 1); eq(b.bounds.Maximum.Y, 1)
    eq(a.bounds.Maximum.X, layout == 1 and 0.5 or 1); eq(a.bounds.Maximum.Y, layout == 1 and 1 or 0.5)
    eq(b.bounds.Minimum.X, layout == 1 and 0.5 or 0); eq(b.bounds.Minimum.Y, layout == 1 and 0 or 0.5)
    ui.roster = { seats = { [3] = { here = false, user = 1 }, [0] = { here = true, user = 0 } } }
    h.poll()
    eq(h.board.PlayerCount.text, "1 PLAYER")
    ui.roster.seats[5] = { here = true, user = 1 }
    h.poll()
    eq(h.board.PlayerCount.text, "2 PLAYERS")
    eq(a.Design.width, layout == 1 and 2560 or 5120); eq(b.Design.height, layout == 1 and 2880 or 1440)
    eq(a.ScoreLeftLabel.text, "P1"); eq(b.ScoreLeftLabel.text, "P2")
    h.hold(false)
    eq(a.MatchScore.visibility, 3); eq(b.MatchScore.visibility, 3)
    h.burst({ { "multikill_x2", 5, 0, 0 }, { "Kill", 5, 0, 0 }, { "death", 5, 0, 0 } })
    eq(a.ScoreLeftValue.text, "0"); eq(a.ScoreRightValue.text, "1")
    eq(b.ScoreLeftValue.text, "1"); eq(b.ScoreRightValue.text, "0")
    eq(b.CalloutTitle.text, "DOUBLE KILL"); eq(rawget(a.CalloutTitle, "text"), nil)
    local foundKill = false
    for i = 0, 3 do
        if a["FeedTail" .. i].text == "Bravo" then
            foundKill = true
            eq(a["FeedLead" .. i].tint.SpecifiedColor.B, 1)
            eq(a["FeedTail" .. i].tint.SpecifiedColor.B, 0.35)
            eq(b["FeedLead" .. i].tint.SpecifiedColor.B, 0.35)
            eq(b["FeedTail" .. i].tint.SpecifiedColor.B, 1)
        end
    end
    assert(foundKill, "each local feed displays the kill from that player's perspective")
    eq(a.RespawnBox.visibility, 3); eq(b.RespawnBox.visibility, 1)
    h.incident("respawn_final_tick", 0, -1, 0)
    h.burst({ { "death", -1, 5, 0 }, { "respawn_tick", 5, -1, 0 } })
    eq(a.RespawnBox.visibility, 1); eq(b.RespawnBox.visibility, 3)
    eq(b.Respawn.text, "3")
    h.incident("player_spawn", 5, -1, 0)
    eq(b.RespawnBox.visibility, 1)
    ui.guestHeld = true
    h.poll()
    eq(h.board.visibility, 3); eq(a.MatchScore.visibility, 1); eq(b.MatchScore.visibility, 1)
    eq(h.board.Name0.text, "Player 2"); eq(h.board.Marker0.text, "P2")
    h.incident("round_over", -1, -1, 0)
    assert(h.written():find("\tP2\n", 1, true)); assert(h.written():find("\tP1\n", 1, true))
    assert(not h.written():find("\nguest\t", 1, true), "a real player name cannot become a synthetic label")
    assert(h.written():find("\noutcome\tplayer\tPlayer 2\n", 1, true))
end
do
    local ui = { split = true, layout = 0, names = { "Bravo", "123" }, indices = { 0, -1 },
        language = "es-419", localSeat = 0, roster = { seats = { [0] = { here = true, user = 0 }, [5] = { here = true, user = 1 } } } }
    local es = runHUD("slayer", false, nil, nil, nil, ui)
    es.feed.RespawnLabel.desiredWidth = 2800
    es.guest.Callout.desiredWidth = 3600
    for i = 0, 6 do es.guest["FeedEdge" .. i].desiredWidth = 2240 end
    es.burst({ { "multikill_x2", 5, 0, 0 }, { "Kill", 5, 0, 0 }, { "death", 5, 0, 0 } })
    eq(es.board.Name0.text, "Jugador 2")
    eq(es.board.Marker0.text, "P2")
    eq(es.guest.CalloutTitle.text, "DOBLE BAJA")
    eq(es.feed.RespawnLabel.text, "REAPARECIENDO")
    eq(es.feed.RespawnLabel.scale.X, 0.5, "1.6x split countdown fits in 2240")
    assert(es.guest.Callout.scale.X * 3600 <= 2240.01, "even the first frame of the medal fits")
    eq(es.guest.FeedEdge0.scale.X, 0.5, "a long line clears the middle")
    local measures = es.guest.FeedEdge0.measures
    es.poll(0.1)
    eq(es.guest.FeedEdge0.measures, measures, "the row slides without remeasuring it")
    eq(es.guest.Callout.measures, 1)
    es.incident("round_over", -1, -1, 0)
    eq(es.board.Title.text, "GANA JUGADOR 2")
    es.feed.ScoreTargetLabel.text, es.guest.ScoreTargetLabel.text = "A", "A"
    local written = es.written()
    es.guest.Watermark.desiredWidth = 3000
    ui.language = "en"
    es.poll(2.1)
    eq(es.board.Title.text, "PLAYER 2 WINS")
    eq(es.feed.ScoreTargetLabel.text, "TO")
    eq(es.guest.ScoreTargetLabel.text, "TO")
    eq(es.guest.Watermark.scale.X, 0.8)
    eq(es.written(), written, "switching language never rewrites results")
    assert(es.written():find("\noutcome\tplayer\tPlayer 2\t2\n", 1, true), "the seat label stays local")
    assert(es.written():find("\tP2\nguest\t2\n", 1, true), "the lobby knows this name was generated")
end
print("Multiplayer UI: split-screen geometry, seats, scoring, medals, respawns and standings")

-- Timed objectives display simulation totals, ignoring duplicate/older snapshots.
for mode, event in pairs({ oddball = "ball_taken", koth = "hill_controlled", crazy_king = "hill_controlled",
    juggernaut = "ball_taken", stalker = "ball_taken", reverse_tag = "ball_taken", race = "final_lap",
    rally = "final_lap" }) do
    local timed = runHUD(mode)
    timed.incident(event, 1, -1, 7)
    eq(timed.feed.ScoreLeftValue.text, "7", mode .. " score")
    timed.incident(event, 1, -1, 7)
    timed.incident(event, 1, -1, 6)
    eq(timed.feed.ScoreLeftValue.text, "7", mode .. " duplicate/old snapshot")
    timed.incident(event, 1, -1, 8)
    eq(timed.feed.ScoreLeftValue.text, "8", mode .. " next second")
end

-- A family reads only its own snapshot: a health pack's or a stray incident
-- is not a score.
local wrong = runHUD("race")
wrong.incident("hill_controlled", 1, -1, 7)
wrong.incident("ball_taken", 1, -1, 7)
wrong.incident("lap_complete", 1, -1, 7)
eq(wrong.feed.ScoreLeftValue.text, "0", "another family's snapshot")
eq(wrong.board.ScoreH.text, "LAPS", "Race's board counts laps")
eq(runHUD("rally").board.ScoreH.text, "FLAGS", "Rally's counts flags")

-- Every variant has a row; its teams and limit are the variant's.
for id, want in pairs({ slayer = { "SLAYER", 25 }, team_slayer = { "TEAM SLAYER", 50, true }, ctf = { "CAPTURE THE FLAG", 3, true },
    oddball = { "ODDBALL", 120 }, team_oddball = { "TEAM ODDBALL", 120, true }, juggernaut = { "JUGGERNAUT", 15 },
    stalker = { "STALKER", 10 }, reverse_tag = { "REVERSE TAG", 120 },
    koth = { "KING OF THE HILL", 120 }, crazy_king = { "CRAZY KING", 120 }, team_koth = { "TEAM KING", 120, true },
    race = { "RACE", 3 }, team_race = { "TEAM RACE", 6, true }, rally = { "RALLY", 15 }, team_rally = { "TEAM RALLY", 15, true },
    forge = { "FORGE", 25 } }) do
    local row = model.modes[id]
    eq(row.title, want[1], id .. " title"); eq(row.toWin, want[2], id .. " limit"); eq(row.teams, want[3], id .. " teams")
end

-- Team objectives: a team's score is its players' sum, leavers included.
for mode, event in pairs({ team_koth = "hill_controlled", team_oddball = "ball_taken", team_race = "final_lap",
    team_rally = "final_lap" }) do
    local team = runHUD(mode)
    team.teams[0] = "Red"; team.teams[1] = "Blue"; team.teams[2] = "Red"
    for i = 0, 2 do team.incident("player_spawn", i, -1, 0) end
    team.incident(event, 0, -1, 4)
    team.incident(event, 2, -1, 3)
    team.incident(event, 1, -1, 5)
    eq(team.feed.ScoreLeftLabel.text, "RED", mode)
    eq(team.feed.ScoreLeftValue.text, "7", mode .. " red sum")
    eq(team.feed.ScoreRightValue.text, "5", mode .. " blue sum")
    team.incident("player_quit", 2, -1, 0)
    eq(team.feed.ScoreLeftValue.text, "7", mode .. " a leaver's score stays")
    team.incident("round_over", -1, -1, 0)
    assert(team.written():find("RED TEAM WINS", 1, true), mode .. " post game winner")
    assert(team.written():find(model.modes[mode].title, 1, true), mode .. " post game title")
    assert(team.written():find("team\tRed\t7", 1, true), mode .. " post game total")
end

-- Slayer's script takes a point for a suicide, and says nothing of it.
local selfish = runHUD("slayer")
selfish.incident("Kill", 1, 2, 0)
selfish.incident("Kill", 1, 2, 0)
selfish.incident("suicide", -1, 1, 0)
eq(selfish.feed.ScoreLeftValue.text, "1", "suicide costs a Slayer point")
local selfishTeam = runHUD("team_slayer")
selfishTeam.teams[1] = "Blue"; selfishTeam.teams[2] = "Red"
selfishTeam.incident("player_spawn", 1, -1, 0); selfishTeam.incident("player_spawn", 2, -1, 0)
selfishTeam.incident("Kill", 1, 2, 0)
selfishTeam.incident("Kill", 1, 2, 0)
selfishTeam.incident("suicide", -1, 1, 0)
eq(selfishTeam.feed.ScoreRightValue.text, "1", "and the team's")
local oddSelf = runHUD("oddball")
oddSelf.incident("ball_taken", 1, -1, 7)
oddSelf.incident("suicide", -1, 1, 0)
eq(oddSelf.feed.ScoreLeftValue.text, "7", "not elsewhere")

-- The Juggernaut's name reaches the feed once, however often it is resent.
-- Each of the family says it in its own words.
for mode, line in pairs({ juggernaut = "is the Juggernaut", stalker = "is the Stalker", reverse_tag = "is it" }) do
    local jugg = runHUD(mode)
    local function juggLines()
        local n = 0
        for _, w in pairs(jugg.feed) do
            if type(w) == "table" and rawget(w, "text") == line then n = n + 1 end
        end
        return n
    end
    jugg.incident("new_juggernaut", 2, -1, 1)
    eq(juggLines(), 1, mode .. ": the new holder")
    jugg.incident("new_juggernaut", 2, -1, 1)
    eq(juggLines(), 1, mode .. ": a resend")
end

for _, game in ipairs({
    { "neutral_bomb", "bomb_planted", "flag_scored", "PLANTS" },
    { "neutral_flag", "flag_scored", "bomb_planted", "CAPTURES" },
}) do
    local h = runHUD(game[1])
    h.teams[0], h.teams[1] = "Red", "Blue"
    h.incident("player_spawn", 0, -1, 0)
    h.incident("player_spawn", 1, -1, 0)
    h.incident(game[3], 1, -1, 0)
    h.incident(game[2], 1, -1, 8)
    eq(h.board.Score2.text, "0", "wrong incident or neutral owner does not score")
    h.incident(game[2], 1, -1, 0)
    eq(h.board.ScoreH.text, game[4])
    eq(h.board.Score2.text, "1")
    eq(h.board.Score3.text, "1", "blue carrier credited")
    h.incident(game[2], 0, -1, 1)
    eq(h.board.Score0.text, "1")
    eq(h.board.Score1.text, "1", "red carrier credited")
end

local ctf = runHUD("ctf")
eq(ctf.board.Name0.text, "RED TEAM  /  0 PLAYERS")
eq(ctf.board.Name2.text, "AWAITING ASSIGNMENT  /  3 PLAYERS")
ctf.teams[0] = "Red"; ctf.teams[1] = "Blue"
ctf.incident("player_spawn", 0, -1, 0); ctf.incident("player_spawn", 1, -1, 0)
ctf.incident("flag_scored", 1, -1, 0)
eq(ctf.board.ScoreH.text, "CAPTURES")
eq(ctf.board.Name2.text, "BLUE TEAM  /  1 PLAYER"); eq(ctf.board.Score2.text, "1")
eq(ctf.board.Name3.text, "Bravo"); eq(ctf.board.Marker3.text, "YOU")
eq(ctf.board.Score3.text, "1")
eq(ctf.feed.ScoreLeftValue.text, "0"); eq(ctf.feed.ScoreRightValue.text, "1")
eq(ctf.feed.ScoreRightLabel.text, "BLUE / YOU"); eq(ctf.feed.ScoreTarget.text, "3")
for _, side in ipairs({ "Left", "Right" }) do
    local prefix = "Score" .. side
    for i = 1, 2 do
        local tick = ctf.feed[prefix .. "Tick" .. i]
        eq(tick.visibility, 3)
        assert(math.abs(tick.translation.X - (i / 3 - 0.5) * 218) < 1e-6, "each division is one flag")
    end
    eq(ctf.feed[prefix .. "Tick3"].visibility, 1)
    eq(ctf.feed[prefix .. "Tick4"].visibility, 1)
end
ctf.incident("flag_scored", -1, -1, 99) -- invalid values cannot invent Red scores
eq(ctf.board.Score0.text, "0"); eq(ctf.board.Score2.text, "1")
ctf.hold(false); eq(ctf.board.visibility, 1); eq(ctf.feed.MatchScore.visibility, 3)
ctf.incident("flag_scored", 1, -1, 0)
eq(ctf.feed.ScoreRightValue.text, "2") -- updates while the big board is closed
ctf.hold(true); eq(ctf.board.visibility, 3); eq(ctf.feed.MatchScore.visibility, 1)
eq(ctf.board.Score2.text, "2")
-- Who is dead (#249): a death marks the row until that player spawns
-- again; the local player's own row says DEAD over YOU while it waits.
eq(ctf.board.Name1.text, "Alpha"); eq(ctf.board.Marker1.text, "")
ctf.incident("death", -1, 0, 0)
eq(ctf.board.Marker1.text, "DEAD")
eq(ctf.board.Name1.tint.SpecifiedColor.A, 0.45)
ctf.incident("death", -1, 1, 0)
eq(ctf.board.Marker3.text, "DEAD")
ctf.incident("player_spawn", 0, -1, 0)
eq(ctf.board.Marker1.text, ""); eq(ctf.board.Marker3.text, "DEAD")
ctf.incident("player_spawn", 1, -1, 0)
eq(ctf.board.Marker3.text, "YOU")
print("Multiplayer UI: the scoreboard marks the dead until they spawn")

local slayer = runHUD("team_slayer")
slayer.incident("player_spawn", 0, -1, 0) -- team arrives after the spawn
slayer.incident("Kill", 0, 1, 0)
slayer.teams[0] = "Red"; slayer.teams[1] = "Blue"
slayer.poll()
eq(slayer.board.ScoreH.text, "SCORE"); eq(slayer.board.Score0.text, "1")
eq(slayer.board.Score1.text, "1"); eq(slayer.board.Kills1.text, "1")
-- The team rows carry their players' kills and deaths (#495).
eq(slayer.board.Kills0.text, "1"); eq(slayer.board.Deaths0.text, "0")
-- An empty team shows its zeros rather than blanks.
eq(slayer.board.Name2.text, "BLUE TEAM  /  0 PLAYERS")
eq(slayer.board.Kills2.text, "0"); eq(slayer.board.Deaths2.text, "0")
slayer.teams[0] = "Blue"; slayer.incident("player_spawn", 0, -1, 0)
eq(slayer.board.Score0.text, "1") -- earned team point stays Red after a switch
slayer.incident("player_quit", 0, -1, 0)
eq(slayer.board.PlayerCount.text, "2 PLAYERS")
eq(slayer.board.Score0.text, "1") -- quitting cannot erase the team score
eq(slayer.feed.ScoreLeftValue.text, "1"); eq(slayer.feed.ScoreTarget.text, "50")

local ffa = runHUD("slayer")
ffa.incident("Kill", 2, 0, 0)
eq(ffa.board.Name0.text, "Charlie"); eq(ffa.board.Score0.text, "1")
eq(ffa.board.PlayerCount.text, "3 PLAYERS")
eq(ffa.feed.ScoreLeftLabel.text, "YOU"); eq(ffa.feed.ScoreRightLabel.text, "LEADER")
eq(ffa.feed.ScoreLeftValue.text, "0"); eq(ffa.feed.ScoreRightValue.text, "1")
do
    local name, row, points = ffa.board.Name0, ffa.board.Row0, ffa.feed.ScoreRightValue
    local names, shown, score = name.textWrites, row.visibilityWrites, points.textWrites
    ffa.poll(1.1)
    eq(name.textWrites, names, "a roster refresh skips unchanged names")
    eq(row.visibilityWrites, shown, "a roster refresh skips unchanged visibility")
    eq(points.textWrites, score, "the compact score waits for a change")
end
ffa.incident("player_quit", 2, -1, 0)
eq(ffa.feed.ScoreRightValue.text, "0") -- departed leaders are not the active leader
ffa.incident("player_rejoined", 2, -1, 0)
eq(ffa.feed.ScoreRightValue.text, "0", "the old PlayerState alone cannot confirm a return on the join tick")
ffa.poll(3.1)
eq(ffa.feed.ScoreRightValue.text, "1")
ffa.hold(false)
ffa.incident("Kill", 1, 2, 0) -- local player ties for the lead
eq(ffa.feed.ScoreLeftValue.text, "1"); eq(ffa.feed.ScoreRightValue.text, "1")
ffa.incident("Kill", 1, 2, 0) -- local player takes the lead
eq(ffa.feed.ScoreLeftValue.text, "2"); eq(ffa.feed.ScoreRightValue.text, "2")
eq(ffa.feed.ScoreTarget.text, "25")

-- Guests can rejoin in reverse order. The simulation announces the seats
-- while one PlayerState still has an invalid index or shares another's.
do
    local ui = { names = { "Alpha", "Bravo", "Charlie" }, indices = { 0, 1, 2 } }
    local ids = "Alpha\t0000-a\tA Hub\t0\nCharlie\t0000-c\tC Hub\t0\n"
    local h = runHUD("slayer", false, nil, "lobby-swap", ids, ui)
    h.incident("assist", 0, 1, 0)
    eq(h.board.Assists0.text, "1")
    h.burst({ { "player_quit", 0, -1, 0 }, { "player_quit", 2, -1, 0 } })
    ui.indices = { 2, 1, -1 }
    h.burst({ { "player_rejoined", 0, -1, 0 }, { "player_rejoined", 2, -1, 0 } })
    eq(h.board.Name0.text, "Player 1", "no previous name on an unresolved seat")
    eq(h.board.Avatar0.visibility, 2, "no previous avatar")
    eq(h.board.Name2.text, "A Hub", "the old player now has a new seat")
    ui.indices[3] = 2
    h.poll()
    eq(h.board.Name0.text, "Player 1", "a duplicate index cannot settle another seat")
    eq(h.board.Name2.text, "A Hub", "a second claimant cannot overwrite a settled seat")
    ui.indices[3] = 255
    h.poll()
    eq(h.board.PlayerCount.text, "3 PLAYERS", "an invalid seat cannot manufacture a row")
    ui.indices[3] = 0
    h.poll()
    eq(h.board.Name0.text, "C Hub", "new identity arrives")
    eq(h.board.Assists0.text, "0", "a reused seat starts fresh")
    assert(h.board.Avatar0.brush.file:find("av_0000%-c%.png$"), "the replacement's avatar")
    h.incident("round_over", -1, -1, 0)
    local record = assert(h.file("^match_%x+%.json$"))
    assert(record:find('"index":0,"name":"Charlie"', 1, true), record)
    assert(record:find('"index":2,"name":"Alpha"', 1, true), record)
end

do
    local ui = { names = { "Alpha", "Bravo", "Charlie" } }
    local h = runHUD("slayer", false, nil, nil, nil, ui)
    h.incident("Kill", 2, 0, 0)
    h.incident("player_quit", 2, -1, 0)
    ui.names[3] = ""
    h.incident("player_spawn", 2, -1, 0) -- before the join notice
    eq(h.board.Name2.text, "Player 3", "the spawn also invalidates the old name")
    eq(h.board.Score2.text, "0", "an unresolved seat cannot show its previous score")
    ui.names[3] = "Charlie"
    h.incident("player_rejoined", 2, -1, 0)
    eq(h.board.Name0.text, "Charlie")
    eq(h.board.Score0.text, "1", "a delayed same-player return keeps its score")
    h.incident("player_quit", 2, -1, 0)
    ui.names[3] = "Alpha"
    h.incident("player_spawn", 2, -1, 0)
    eq(h.board.Score0.text, "0", "a different player starts clean")
    eq(h.board.PlayerCount.text, "3 PLAYERS", "names do not identify unique seats")
end

-- A reused seat must never pair the old kills with the new name. The player
-- state, the simulation and the host's relay can change on different polls.
do
    local function scored()
        local ui = { names = { "Alpha", "Bravo", "Charlie" }, ids = { 261, 262, 263 } }
        local h = runHUD("slayer", false, nil, "lobby-reuse", nil, ui)
        for _ = 1, 8 do h.incident("Kill", 2, 0, 0) end
        h.burst({ { "death", 0, 2, 0 }, { "assist", 2, 0, 0 }, { "headshot_kill", 2, 0, 0 } })
        h.poll(6)
        eq(h.board.Score0.text, "8")
        eq(h.board.Name0.text, "Charlie")
        return h, ui
    end
    for _, path in ipairs({ "late state", "missed quit", "immediate", "same name", "before name", "kick", "one batch" }) do
        local h, ui = scored()
        if path == "kick" then h.incident("player_booted_player", 1, 2, 0)
        elseif path ~= "missed quit" and path ~= "one batch" then h.incident("player_quit", 2, -1, 0) end
        local name = path == "same name" and "Charlie" or "Delta"
        if path == "late state" then
            h.incident("player_rejoined", 2, -1, 0) -- still Charlie for this poll
        elseif path == "before name" then
            ui.names[3] = ""
            h.incident("player_spawn", 2, -1, 0)
            h.incident("Kill", 2, 1, 0)
        end
        ui.names[3] = name
        if path ~= "late state" then ui.ids[3] = 301 end
        if path == "one batch" then
            h.burst({ { "Kill", 2, 1, 0 }, { "headshot_kill", 2, 1, 0 }, { "player_quit", 2, -1, 0 },
                { "player_rejoined", 2, -1, 0 }, { "player_spawn", 2, -1, 0 } })
        elseif path == "late state" or path == "missed quit" then h.poll()
        else h.incident("player_joined", 2, -1, 0) end
        local n = path == "before name" and "1" or "0"
        eq(h.feed.ScoreRightValue.text, n, path .. " leader")
        local row = n == "1" and 0 or 2
        eq(h.board["Name" .. row].text, name, path)
        eq(h.board["Kills" .. row].text, n, path .. " kills")
        eq(h.board["Deaths" .. row].text, "0", path .. " deaths")
        eq(h.board["Assists" .. row].text, "0", path .. " assists")
        eq(h.board["Marker" .. row].text, "", path .. " life")
        h.incident("round_over", -1, -1, 0)
        local result = h.written()
        local player = assert(result:match("player\t" .. name .. "\t([^\n]+)"), result)
        eq(player, n .. "\t" .. n .. "\t0\t-\t0\t-\t-\t0", path .. " post-game")
        assert(not result:find("headshot_kill", 1, true), path .. " medals")
        for _, field in ipairs({ "series", "killsat" }) do
            local series = assert(result:match("player\t" .. name .. "\t.-\n" .. field .. "\t([^\n]+)"))
            eq(series:match("(%d+)$"), n, path .. " final " .. field)
            for v in series:gmatch("%-?%d+") do
                assert(v == "0" or v == n, path .. " " .. field .. " " .. series)
            end
        end
        local record = assert(h.file("^match_%x+%.json$"))
        assert(record:find('"index":2,"name":"' .. name .. '","team":null,"score":' .. n ..
            ',"kills":' .. n .. ',"assists":0,"deaths":0', 1, true), record)
    end
    local h, ui = scored()
    h.incident("round_over", -1, -1, 0)
    ui.names[3], ui.ids[3] = "Delta", 305
    h.poll()
    eq(h.board.Name0.text, "Charlie", "the frozen board ignores later lobby changes")
    eq(h.board.Score0.text, "8")
    assert(h.written():find("player\tCharlie\t8\t8\t", 1, true))

    local same = { names = { "Alpha", "Bravo", "Charlie" }, ids = { 261, 262, 263 },
        entities = { [3] = "0123456789ABCDEF" }, roster = { seats = { [2] = { salt = 9 } } } }
    h = runHUD("slayer", false, nil, "lobby-entity", nil, same)
    h.incident("Kill", 2, 1, 0)
    h.incident("player_quit", 2, -1, 0)
    same.ids[3], same.entities[3], same.roster.seats[2].salt = 270, nil, 10
    h.incident("player_rejoined", 2, -1, 0)
    eq(h.feed.ScoreRightValue.text, "0", "wait for the identity of the new connection")
    same.entities[3] = "0123456789abcdef"
    h.poll()
    eq(h.feed.ScoreRightValue.text, "1", "the same account returns")
    same.entities[3] = "789abcdef0123456"
    h.poll()
    eq(h.feed.ScoreRightValue.text, "0", "an identically named replacement")
    h.incident("round_over", -1, -1, 0)
    local logs = (h.written() .. assert(h.file("^match_%x+%.json$")) .. table.concat(h.remote.sent)):lower()
    assert(not logs:find("0123456789abcdef", 1, true) and not logs:find("789abcdef0123456", 1, true))

    -- The simulation can hand over the existing player record outright.
    -- Keep every visible field (even the allocation salt) the same. Only
    -- the options identifier changed, as reported by the native roster.
    for _, quit in ipairs({ true, false }) do
        local seat = { ownerRevision = 1, salt = 9 }
        local reused = { names = { "Alpha", "Bravo", "Charlie" }, roster = { seats = { [2] = seat } },
            indices = { 0, 1, 2 }, entities = { [3] = "aaaabbbb" } }
        h = runHUD("slayer", false, nil, "lobby-revision", nil, reused)
        for _ = 1, 8 do h.incident("Kill", 2, 0, 0) end
        if quit then
            h.incident("player_quit", 2, -1, 0)
            h.incident("player_rejoined", 2, -1, 0)
        else
            reused.indices[3] = 255 -- no unique PlayerState when ownership changes
        end
        seat.ownerRevision = 2
        h.poll()
        eq(h.feed.ScoreRightValue.text, "0", "the simulation changed the owner")
        reused.indices[3] = 2
        h.poll(4)
        eq(h.board.Name2.text, "Charlie")
        eq(h.board.Kills2.text, "0", "the old name cannot restore the old owner's score")
        h.incident("round_over", -1, -1, 0)
        assert(h.written():find("player\tCharlie\t0\t0\t0", 1, true), h.written())
    end
end

-- The join already has the new biped and team, but the PlayerState can
-- still show its previous owner through the next kill and hill update.
for _, path in ipairs({ "stale state", "between polls" }) do
    local ui = { names = { "Alpha", "Bravo", "Charlie" }, ids = { 261, 262, 263 } }
    local h = runHUD("team_koth", false, nil, "lobby-reuse", nil, ui)
    h.teams[0], h.teams[1], h.teams[2] = "Blue", "Red", "Red"
    for i = 0, 2 do h.incident("player_spawn", i, -1, 0) end
    for _ = 1, 8 do h.incident("Kill", 2, 0, 0) end
    h.incident("hill_controlled", 2, -1, 55)
    if path == "stale state" then
        h.incident("player_quit", 2, -1, 0)
        h.teams[2] = "Blue"
        h.incident("player_rejoined", 2, -1, 0)
        h.incident("Kill", 2, 1, 0)
        h.incident("hill_controlled", 2, -1, 3)
        ui.names[3], ui.ids[3] = "Delta", 266
        h.incident("player_spawn", 2, -1, 0)
    else
        -- No quit. All three incidents precede the next roster poll.
        ui.names[3], ui.ids[3], h.teams[2] = "Delta", 266, "Blue"
        h.raise("player_spawn", 2, -1, 0)
        h.raise("Kill", 2, 1, 0)
        h.raise("hill_controlled", 2, -1, 3)
        h.poll(0.1)
    end
    eq(h.board.Kills0.text, "8", "the Red header keeps the leaver's kills")
    eq(h.board.Kills2.text, "1", "the Blue header has the newcomer's kill")
    h.incident("round_over", -1, -1, 0)
    local out = h.written()
    assert(out:find("team\tRed\t55\nteam\tBlue\t3", 1, true), out)
    assert(out:find("player\tDelta\t3\t1\t0\tBlue", 1, true), out)
end

do
    -- A returning state can still report its old seat for one poll. When
    -- it moves, its first seat has no new PlayerState to replace its name.
    local ui = { indices = { 0, 1, 2 } }
    local h = runHUD("slayer", false, nil, nil, nil, ui)
    h.burst({ { "player_quit", 0, -1, 0 }, { "player_quit", 2, -1, 0 } })
    ui.indices[3] = -1
    h.burst({ { "player_rejoined", 0, -1, 0 }, { "player_rejoined", 2, -1, 0 } })
    ui.indices[1] = 2
    h.poll()
    eq(h.board.Name0.text, "Player 1", "a moved PlayerState vacates its previous index")
    eq(h.board.Name2.text, "Alpha", "the new index owns that state")
end

-- The respawn countdown clears even when the final tick and the spawn never
-- reach a fireteam client.
ffa.incident("death", -1, 1, 0)
eq(ffa.feed.RespawnBox.visibility, 3)
eq(ffa.feed.RespawnLabel.text, "RESPAWNING"); eq(ffa.feed.Respawn.text, "")
for _ = 1, 3 do ffa.incident("respawn_tick", 1, -1, 0) end
eq(ffa.feed.RespawnLabel.text, "RESPAWN IN"); eq(ffa.feed.Respawn.text, "1")
for _ = 1, 3 do ffa.poll() end
eq(ffa.feed.RespawnBox.visibility, 1)

-- The end of the match: the final standings on every machine, without Tab;
-- the results for the post-game screen; and, after the standings have been
-- up a while, the host's seamless travel back to the lobby.
ffa.incident("round_over", -1, -1, 0)
eq(ffa.board.visibility, 3)
eq(ffa.board.BoardLabel.text, "MULTIPLAYER  /  FINAL STANDINGS")
eq(ffa.board.Title.text, "BRAVO WINS")
eq(ffa.board.Subtitle.text, "SLAYER   /   DANGER CANYON")
eq(ffa.board.BoardHint.text, "RETURNING TO THE LOBBY")
local results = ffa.written()
eq(ffa.shared["MJOLNIR.postgame"], results:match("^[^\n]+"), "host marks only the completed report")
assert(results:find("^match\tDCN\tslayer\tDanger Canyon\tSLAYER\tBRAVO WINS\t1000\t%x+\n"), results)
assert(results:find("\nplayer\tBravo\t2\t2\t1\t%-\t1\t%-\t%-\t0\n"), results)
ffa.incident("Kill", 2, 1, 0) -- the round the game resets behind the standings does not score
eq(ffa.board.Score0.text, "2"); eq(ffa.board.Name0.text, "Bravo")
eq(#ffa.commands, 0)
for _ = 1, 7 do ffa.poll() end
eq(#ffa.commands, 1); eq(ffa.commands[1], "servertravel /Game/Levels/UI/Frontend/Frontend")
for _ = 1, 3 do ffa.poll() end
eq(#ffa.commands, 1) -- once

-- Two PCs can draw the same game differently. The match id and the
-- legacy first line must keep working on older lobbies on either PC.
do
    local spanish = runHUD("slayer", false, nil, nil, nil, { language = "es-MX" })
    eq(spanish.board.Title.text, "ASESINO")
    eq(spanish.board.Subtitle.text, "DANGER CANYON   /   25 BAJAS PARA GANAR")
    eq(spanish.board.PlayerCount.text, "3 JUGADORES")
    eq(spanish.feed.ScoreLeftLabel.text, "TÚ")
    eq(spanish.feed.ScoreRightLabel.text, "LÍDER")
    spanish.incident("death", -1, 1, 0)
    eq(spanish.feed.RespawnLabel.text, "REAPARECIENDO")
    spanish.incident("respawn_tick", 1, -1, 0)
    eq(spanish.feed.RespawnLabel.text, "REAPARICIÓN EN")
    spanish.incident("player_spawn", 1, -1, 0)
    spanish.incident("Kill", 1, 2, 0)
    spanish.incident("round_over", -1, -1, 0)
    eq(spanish.board.Title.text, "GANA BRAVO")
    eq(spanish.board.Subtitle.text, "ASESINO   /   DANGER CANYON")
    eq(spanish.board.BoardHint.text, "VOLVIENDO A LA SALA")
    local result = spanish.written()
    assert(result:find("^match\tDCN\tslayer\tDanger Canyon\tSLAYER\tBRAVO WINS\t1000\t%x+\noutcome\tplayer\tBravo\n"), result)
    eq(spanish.shared["MJOLNIR.postgame"], result:match("^[^\n]+"))

    local flags = runHUD("ctf", false, nil, nil, nil, { language = "es-419" })
    eq(flags.board.Title.text, "CAPTURAR LA BANDERA")
    local bomb = runHUD("neutral_bomb", false, nil, nil, nil, { language = "es-419" })
    eq(bomb.board.Title.text, "BOMBA NEUTRAL")
    eq(bomb.board.ScoreH.text, "BOMBAS")
    eq(flags.board.ScoreH.text, "CAPTURAS")
    flags.teams[1] = "Blue"
    flags.incident("player_spawn", 1, -1, 0)
    eq(flags.board.Name1.text, "EQUIPO AZUL  /  1 JUGADOR")
    eq(flags.feed.ScoreRightLabel.text, "AZUL / TÚ")
    flags.incident("flag_scored", 1, -1, 0)
    flags.incident("round_over", -1, -1, 0)
    eq(flags.board.Title.text, "GANA EL EQUIPO AZUL")
    assert(flags.written():find("\noutcome\tteam\tBlue\n", 1, true))
end

-- A native settings change while the scoreboard is held. Populate the
-- cooked labels that the mock widget normally leaves empty.
do
    local ui = { language = "en" }
    local h = runHUD("slayer", false, nil, nil, nil, ui)
    h.board.AssistsH.text, h.feed.ScoreTargetLabel.text = "ASSISTS", "TO"
    local reads = ui.languageReads
    ui.language = "es-CO"
    for _ = 1, 16 do h.poll(0.05) end
    eq(ui.languageReads, reads, "no language lookup per frame or per tick")
    eq(h.board.Title.text, "SLAYER")
    h.poll(1.3)
    eq(ui.languageReads, reads + 1)
    eq(h.board.Title.text, "ASESINO")
    eq(h.board.AssistsH.text, "ASIST.")
    eq(h.board.PlayerCount.text, "3 JUGADORES")
    eq(h.feed.ScoreTargetLabel.text, "A")
    eq(h.feed.ScoreLeftLabel.text, "TÚ")
    h.incident("death", -1, 1, 0)
    eq(h.feed.RespawnLabel.text, "REAPARECIENDO")
    ui.language = "en-US"
    h.poll(1.1)
    eq(h.feed.RespawnLabel.text, "RESPAWNING")
    eq(h.board.Title.text, "SLAYER")
    eq(h.board.AssistsH.text, "ASSISTS")
    eq(h.feed.ScoreTargetLabel.text, "TO")
    eq(h.feed.ScoreLeftLabel.text, "YOU")
end

-- Hub accounts (docs/player_identity.md): MJOLNIRLobby's roster puts the
-- hub name in place of the in-game one on the board and in the winner, and
-- the results carry the account for the post-game screen's reports.
local hub = runHUD("slayer", false, nil, nil, "Bravo\t0000-b\tbravo_hub\t3\nCharlie\t0000-c\tCharlie Hub\t0\n")
hub.incident("Kill", 2, 0, 0)
eq(hub.board.Name0.text, "Charlie Hub")
hub.incident("Kill", 1, 2, 0); hub.incident("Kill", 1, 2, 0)
eq(hub.board.Name0.text, "bravo_hub")
eq(rawget(hub.board.BoardTopRuleInk, "brush"), nil, "no picture while the match is on")
hub.incident("round_over", -1, -1, 0)
eq(hub.board.Title.text, "BRAVO_HUB WINS")
-- The winner's picture, left of the name, in the place of the board's old
-- accent line. Its slot gives its height back to the lines under it.
do
    local function face(h) return rawget(h.board.BoardTopRuleInk, "brush") end
    local frame, title = hub.board.BoardTopRule, hub.board.Title
    eq(face(hub):GetFullName(), "Texture2D /Engine/Transient.av_0000-b", "the winner's own picture")
    eq(frame.visibility, 3); eq(frame.width, 64); eq(frame.height, 64); eq(frame.Slot.across, 1)
    eq(frame.Slot.padding.Top + frame.height + frame.Slot.padding.Bottom, 0, "no line moves down")
    eq(title.Slot.padding.Left, 82, "the name stands clear of it")
    eq(hub.board.BoardTopRuleInk.color.A, 1)
    -- Nobody's picture: a player without a hub account, a draw, a team's win.
    local function ended(variant, list, identities, ui)
        local h = runHUD(variant, false, nil, nil, identities, ui)
        for _, i in ipairs(list) do h.incident(i[1], i[2], i[3], i[4] or 0) end
        h.incident("round_over", -1, -1, 0)
        return h
    end
    local ids = "Bravo\t0000-b\tbravo_hub\t3\nCharlie\t0000-c\tCharlie Hub\t0\n"
    local plain = ended("slayer", { { "Kill", 0, 2 } }, ids)
    eq(plain.board.Title.text, "ALPHA WINS"); eq(face(plain), nil); eq(rawget(plain.board.BoardTopRule, "visibility"), nil)
    local draw = ended("slayer", {}, ids)
    eq(draw.board.Title.text, "DRAW"); eq(face(draw), nil)
    local red = runHUD("team_slayer", false, nil, nil, ids)
    red.teams[1], red.teams[2] = "Red", "Blue"
    red.incident("Kill", 1, 2, 0)
    red.incident("round_over", -1, -1, 0)
    eq(red.board.Title.text, "RED TEAM WINS"); eq(face(red), nil)
    -- One that MJOLNIRLobby saves only now comes up on a later draw.
    local ui = { pending = { ["0000-b"] = true } }
    local late = ended("slayer", { { "Kill", 1, 2 } }, ids, ui)
    eq(late.board.Title.text, "BRAVO_HUB WINS"); eq(face(late), nil)
    ui.pending = nil
    late.poll()
    eq(face(late):GetFullName(), "Texture2D /Engine/Transient.av_0000-b")
    -- Another player in the winner's seat after the end.
    ui.indices = { 0, -1, 1 }
    for _ = 1, 3 do late.incident("player_quit", 1, -1, 0) end
    eq(late.board.Title.text, "BRAVO_HUB WINS")
    eq(face(late):GetFullName(), "Texture2D /Engine/Transient.av_0000-b", "still the winner's")
    -- A board without the line: the name stands alone and the rows are drawn.
    local old = runHUD("slayer", false, nil, nil, ids)
    rawset(old.board, "BoardTopRule", { IsValid = function() return false end })
    old.incident("Kill", 1, 2, 0)
    old.board.Name0.text = "" -- drawn again after the title
    old.incident("round_over", -1, -1, 0)
    eq(old.board.Title.text, "BRAVO_HUB WINS"); eq(old.board.Name0.text, "bravo_hub"); eq(rawget(old.board.Title.Slot, "padding"), nil)
end
local hubResults = hub.written()
-- A joiner's "joined" line names its hub account: at once when the account
-- is known, otherwise after a short wait for it, under the in-game name.
--- The feed row (0..6) showing `lead` ... `tail`, if one is up.
local function feedRow(h, lead, tail)
    for i = 0, 6 do
        local f = h.feed
        if f["FeedEdge" .. i].visibility == 3 and f["FeedLead" .. i].text == lead
            and (tail == nil or f["FeedTail" .. i].text == tail) then
            return i
        end
    end
    return nil
end
local function feedHas(h, lead, tail) return feedRow(h, lead, tail) ~= nil end
local function medalImage(image, asset)
    local name = "T_Medals_" .. asset
    eq(image.brush.path, "/Game/UI/Hud/Medals/Textures/" .. name .. "." .. name)
    eq(image.tint.R, 1); eq(image.tint.G, 1); eq(image.tint.B, 1); eq(image.tint.A, 1)
    eq(image.scale.X, 1)
end
do
    -- The two mods can be installed independently. The same name must
    -- have the same spelling in both, including a mix of alphabets.
    local function source(mod)
        local file = assert(io.open("mods/" .. mod .. "/Scripts/player_text.lua", "r"))
        local text = file:read("*a")
        file:close()
        return text
    end
    eq(source("MJOLNIRHud"), source("MJOLNIRLobby"), "player text helpers match")
    local text = dofile("mods/MJOLNIRHud/Scripts/player_text.lua")
    local mixed = "Élodie Жан 世界 한글 ツ é 🛡️"
    eq(text.display(mixed), mixed)
    eq(text.display("ℂ𝕣𝕖𝕨 𝑨𝓫𝔠 𝛂𝛀 𝟙𝟐𝟯"), "Crew Abc αΩ 123")
    eq(text.forHub(string.rep("界", 65)), string.rep("界", 64))
    eq(text.forHub(string.rep("𝘼", 33)), string.rep("𝘼", 32))
    eq(text.forHub(string.rep("a", 63) .. "𝘼"), string.rep("a", 63))

    local styled = "𝙁𝙞𝙧𝙚𝙏𝙚𝙖𝙢 ツ"
    local h = runHUD("slayer", false, nil, nil, "Charlie\t0000-c\t" .. styled .. "\t0\n",
        { names = { "雪", "Bravo", "Charlie" } })
    h.incident("Kill", 2, 0, 0)
    eq(h.board.Name0.text, "FireTeam ツ")
    eq(h.board.Name0.clipping, 1)
    assert(feedHas(h, "FireTeam ツ", "雪"))
    h.incident("round_over", -1, -1, 0)
    eq(h.board.Title.text, "FIRETEAM ツ WINS")
    eq(h.board.Title.overflow, 3)
    assert(h.written():find("0000-c\t" .. styled .. "\t", 1, true), "standings retain the raw hub name")

    -- A teammate's rewritten tag must still resolve to the original seat
    -- when an opponent's platform name looks just like the plain label.
    local tag = { IsValid = function() return true end, GetAddress = function() return 42 end,
        SetVisibility = function(self, v) self.visibility = v end,
        PlayerNameValue = { text = "Charlie", GetText = function(self) return self end,
            ToString = function(self) return self.text end, SetText = function(self, v) self.text = v end } }
    local lookup = {}
    local team = runHUD("team_slayer", false, nil, nil, "Charlie\t0000-c\t" .. styled .. "\t0\n",
        { names = { "FireTeam ツ", "Bravo", "Charlie" }, tags = { tag }, lookup = lookup })
    team.teams[0], team.teams[1], team.teams[2] = "Red", "Blue", "Blue"
    for i = 0, 2 do team.incident("player_spawn", i, -1, 0) end
    team.poll()
    eq(tag.PlayerNameValue.text, "FireTeam ツ")
    team.poll()
    eq(tag.visibility, 4, "still a teammate on the next tag sweep")
    assert(lookup.tags and lookup.controllers and not lookup.scanned, "seed the watches from the current world")
    -- The native co-op HUD can draw a tag for the host on the guest's
    -- side with the host as the widget owner. Opponents stay hidden.
    tag.PlayerNameValue.text = "Bravo"
    local duel = runHUD("ctf", false, nil, nil, nil, {
        split = true, layout = 1, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0, tags = { tag },
        roster = { seats = { [0] = { user = 0, here = true }, [1] = { user = 1, here = true } } },
    })
    duel.teams[0], duel.teams[1] = "Red", "Blue"
    duel.incident("player_spawn", 0, -1, 0)
    duel.incident("player_spawn", 1, -1, 0)
    duel.poll(1.1)
    eq(tag.visibility, 1, "P2 never sees an opposing P1 through walls")
end
local joins = runHUD("slayer", false, nil, nil, "Charlie\t0000-c\tCharlie Hub\t0\n")
joins.incident("player_joined", 2, -1, 0); joins.poll()
assert(feedHas(joins, "Charlie Hub", "joined the game"), "a known account joins at once")
joins.incident("player_joined", 0, -1, 0); joins.poll()
assert(not feedHas(joins, "Alpha", "joined the game"), "an unknown account waits")
for _ = 1, 8 do joins.poll() end
assert(feedHas(joins, "Alpha", "joined the game"), "then joins under its in-game name")
local joined = feedRow(joins, "Alpha", "joined the game")
assert(joins.feed["FeedGlyph" .. joined].brush.path:find("T_MJHud_Joined", 1, true), "the joined glyph")
assert(hubResults:find("\nplayer\tBravo\t2\t2\t0\t%-\t1\t0000%-b\tbravo_hub\t3\n"), hubResults)
assert(hubResults:find("\nplayer\tAlpha\t0\t0\t0\t%-\t0\t%-\t%-\t0\n"), hubResults)

-- The same incident ids select localized messages and medal names,
-- while glyphs, team ids, player names and the results file stay intact.
do
    local es = runHUD("slayer", false, nil, nil, nil, { language = "es" })
    es.burst({ { "multikill_x2", 1, 0, 0 }, { "Kill", 1, 0, 0 } })
    assert(feedHas(es, "Bravo", "Doble baja"))
    eq(es.feed.CalloutTitle.text, "DOBLE BAJA")
    es.incident("suicide", -1, 0, 0)
    assert(feedHas(es, "Alpha", "se suicidó"))
    es.incident("player_booted_player", 1, 2, 0)
    assert(feedHas(es, "Charlie", "fue expulsado"))
    es.incident("round_over", -1, -1, 0)
    assert(es.written():find("multikill_x2=1", 1, true))

    local flag = runHUD("ctf", false, nil, nil, nil, { language = "es-419" })
    flag.incident("flag_scored", 1, -1, 0)
    assert(feedHas(flag, "Bravo", "capturó la bandera roja"))
    flag.incident("flag_scored", -1, -1, 1)
    assert(feedHas(flag, "Equipo rojo", "capturó la bandera azul"))
    local stalker = runHUD("stalker", false, nil, nil, nil, { language = "es-419" })
    stalker.incident("new_juggernaut", 2, -1, 1)
    assert(feedHas(stalker, "Charlie", "es el Acechador"))
end

-- The kill feed's rows (Scripts/feed.lua, docs/multiplayer_hud.md). The local
-- player here is Bravo (index 1).
local DT = "Blam.DamageReporting.Type."
local kills = runHUD("slayer")
kills.incident("Kill", 2, 0, 0, { modifier = 1, damage = DT .. "SniperRifle" })
local r = feedRow(kills, "Charlie", "Alpha")
assert(r, "a kill line names the killer and the victim")
local f = kills.feed
-- The game's own silhouette, through the game's icon material, facing the victim.
assert(f["FeedWeapon" .. r].brush.path:find("MI_HUDCradleIcon", 1, true), "the game's icon material")
assert(f["FeedWeapon" .. r].mid.params.InputTexture.path:find("T_UI_SniperRifle_WeaponIcon", 1, true))
eq(f["FeedWeapon" .. r].scale.X, -1)
eq(f["FeedWeapon" .. r .. "Box"].visibility, 3); eq(f["FeedWeapon" .. r .. "Box"].width, 28 * 312 / 112)
assert(f["FeedMod" .. r].brush.path:find("T_MJHud_Headshot", 1, true), "a headshot glyph")
eq(f["FeedMod" .. r .. "Box"].visibility, 3)
eq(f["FeedEdge" .. r].color.A, 0) -- no rim: the line does not name the local player
-- A melee kill by the local player: our glyph in the weapon's place, no
-- modifier, and the gold rim.
kills.incident("Kill", 1, 2, 0, { modifier = 0, damage = DT .. "Melee" })
r = feedRow(kills, "Bravo", "Charlie")
assert(f["FeedWeapon" .. r].brush.path:find("T_MJHud_Melee", 1, true), "the melee glyph")
eq(f["FeedWeapon" .. r].scale.X, 1)
eq(f["FeedMod" .. r .. "Box"].visibility, 1)
assert(f["FeedEdge" .. r].color.A > 0.5, "the local player's line has a rim")
-- A weapon the game has no silhouette for is named instead.
kills.incident("Kill", 0, 2, 0, { damage = DT .. "FlameThrower" })
r = feedRow(kills, "Alpha", "Charlie")
eq(f["FeedNote" .. r].text, "Flame Thrower"); eq(f["FeedNote" .. r].visibility, 3)
-- Newest at the bottom: every row is stacked by its translation, once the
-- older ones have risen.
kills.poll()
eq(f["FeedEdge" .. r].translation.Y, 0)
eq(f["FeedEdge" .. feedRow(kills, "Bravo", "Charlie")].translation.Y, -48)
eq(f["FeedEdge" .. feedRow(kills, "Charlie", "Alpha")].translation.Y, -96)
-- A medal arrives before the kill that earned it, in the same tick; the feed
-- lists it after the kill, and the local player's comes up in the middle.
kills.burst({ { "multikill_x2", 1, 0, 0 }, { "Kill", 1, 0, 0, { damage = DT .. "AssaultRifle" } } })
local medalRow, killRow = feedRow(kills, "Bravo", "Double Kill"), feedRow(kills, "Bravo", "Alpha")
assert(medalRow and killRow, "the medal and the kill")
eq(f.Callout.visibility, 3); eq(f.CalloutTitle.text, "DOUBLE KILL")
medalImage(f.CalloutIcon, "Kills_DoubleKill")
medalImage(f["FeedGlyph" .. medalRow], "Kills_DoubleKill")
eq(f.CalloutIconBox.visibility, 3); eq(f["FeedGlyph" .. medalRow .. "Box"].visibility, 3)
kills.poll()
eq(f["FeedEdge" .. medalRow].translation.Y, 0); eq(f["FeedEdge" .. killRow].translation.Y, -48)
for _ = 1, 2 do kills.poll() end
eq(f.Callout.visibility, 1)
-- Lines leave after six seconds; past six on screen, the oldest goes at once.
for _ = 1, 6 do kills.poll() end
for i = 0, 6 do assert(f["FeedEdge" .. i].visibility ~= 3, "row " .. i .. " after its time") end
-- Against AI (#491): a Pelican Warfare wave's AI is no player (index -1).
-- A grenade into a squad gives no medal line and no callout (the kill lines
-- for an AI victim were never shown); every row expired just above.
kills.burst({ { "multikill_x2", 1, -1, 0 }, { "headshot_kill", 1, -1, 0 }, { "Kill", 1, -1, 0 },
    { "Kill", 1, -1, 0 } })
for i = 0, 6 do assert(f["FeedEdge" .. i].visibility ~= 3, "no line for AI kills: row " .. i) end
eq(f.Callout.visibility, 1)
local many = {}
for _ = 1, 8 do many[#many + 1] = { "Kill", 0, 2, 0, { damage = DT .. "Shotgun" } } end
kills.burst(many)
kills.poll() -- the oldest pushed out has finished leaving
local shown = 0
for i = 0, 6 do if f["FeedEdge" .. i].visibility == 3 then shown = shown + 1 end end
eq(shown, 6)
-- The score bar fills toward the score to win (25): Bravo, the local
-- player, has 2 kills.
eq(f.ScoreLeftValue.text, "2")
assert(math.abs(f.ScoreLeftFill.width - 218 * 2 / 25) < 1e-6, "the bar: " .. tostring(f.ScoreLeftFill.width))
assert(f.ScoreLeftTip.opacity > 0 and f.ScoreLeftTip.opacity < 1)
-- Deaths with no killer say what killed them.
kills.incident("death", -1, 2, 0, { damage = DT .. "FallingDamage" })
kills.poll()
r = feedRow(kills, "Charlie", "fell to their death")
assert(r and f["FeedGlyph" .. r].brush.path:find("T_MJHud_Fall", 1, true), "a fall")
print("Multiplayer UI: the kill feed's rows, glyphs, medals, callouts and score bars")

-- Hub avatars beside the names, as on the scoreboard: Charlie has a hub
-- account with a cached picture, Alpha none.
local faces = runHUD("slayer", false, nil, nil, "Charlie\t0000-c\tCharlie Hub\t0\n")
-- Start with the padding left by a previous capture in the same row.
for i = 0, 6 do faces.feed["FeedTail" .. i].Slot:SetPadding({ Left = 20 }) end
faces.incident("Kill", 2, 0, 0, { damage = DT .. "Shotgun" })
r = feedRow(faces, "Charlie Hub", "Alpha")
eq(faces.feed["FeedLeadAvatar" .. r .. "Box"].visibility, 3)
assert(faces.feed["FeedLeadAvatar" .. r].brush.file:find("av_0000%-c%.png$"), "Charlie's avatar")
eq(faces.feed["FeedTailAvatar" .. r .. "Box"].visibility, 1) -- Alpha has none
eq(faces.feed["FeedTail" .. r].Slot.padding.Left, 8, "normal gap after weapon")
-- A capture has no intervening weapon or victim portrait. The gap must be
-- visible even at half canvas size, with the account and picture intact.
for _, event in ipairs({
    { "en", "captured the Red flag" },
    { "es-419", "capturó la bandera roja" },
}) do
    local flags = runHUD("ctf", false, nil, nil, "Charlie\t0000-c\tCharlie Hub\t0\n", { language = event[1] })
    flags.incident("flag_scored", 2, -1, 0)
    local row = assert(feedRow(flags, "Charlie Hub", event[2]))
    eq(flags.feed["FeedLeadAvatar" .. row .. "Box"].visibility, 3)
    assert(flags.feed["FeedLeadAvatar" .. row].brush.file:find("av_0000%-c%.png$"))
    eq(flags.feed["FeedTail" .. row].Slot.padding.Left, 20, "gap before the localized action")
end
print("Multiplayer UI: hub avatars in the feed")

-- The compact score strip uses the same local cache, including on a lead
-- change that happens between two rounds of avatar downloads.
do
    faces.hold(false)
    local face = faces.feed.ScoreLeaderAvatarBox
    eq(face.visibility, 3)
    assert(faces.feed.ScoreLeaderAvatar.brush.file:find("av_0000%-c%.png$"), "the leader is Charlie")
    faces.incident("player_quit", 2, -1, 0)
    eq(face.visibility, 1, "departed leader")
    faces.incident("player_rejoined", 2, -1, 0)
    faces.poll(3.1)
    eq(face.visibility, 3, "leader returns")
    faces.hooks.mjolnir_feed_demo()
    faces.poll()
    eq(face.visibility, 1, "a real portrait never labels demo scores")
    faces.wait(15)
    faces.poll()
    eq(face.visibility, 3, "leader returns after the demo")
    faces.incident("Kill", 1, 0, 0)
    eq(face.visibility, 1, "shared lead")

    local accounts = "Bravo\t0000-b\tBravo Hub\t0\nCharlie\t0000-c\tCharlie Hub\t0\n"
    local pending = { ["0000-b"] = true }
    local ball = runHUD("oddball", false, nil, nil, accounts, { pending = pending })
    ball.hold(false)
    local strip = ball.feed
    eq(strip.ScoreLeaderAvatarBox.visibility, 1, "no leader at the start")
    eq(strip.ScoreLeftAccent.color.B, 1, "ice blue local bar")
    eq(strip.ScoreRightAccent.color.R, 1, "gold leader bar")
    ball.incident("Kill", 1, 0, 0)
    ball.incident("ball_taken", 2, -1, 7)
    eq(strip.ScoreRightValue.text, "7", "the objective determines the leader")
    eq(strip.ScoreLeaderAvatarBox.visibility, 3)
    assert(strip.ScoreLeaderAvatar.brush.file:find("av_0000%-c%.png$"))
    ball.incident("ball_taken", 1, -1, 8)
    eq(strip.ScoreLeaderAvatarBox.visibility, 1, "no stale picture while the new one is missing")
    pending["0000-b"] = nil
    ball.poll()
    eq(strip.ScoreLeaderAvatarBox.visibility, 3, "late avatar without a scoring event")
    local texture = strip.ScoreLeaderAvatar.brush
    assert(texture.file:find("av_0000%-b%.png$"), "local player now leads")
    ball.poll()
    eq(strip.ScoreLeaderAvatar.brush, texture, "an unchanged portrait stays bound")
    ball.incident("ball_taken", 0, -1, 9)
    eq(strip.ScoreLeaderAvatarBox.visibility, 1, "no account for the new leader")

    local team = runHUD("team_slayer", false, nil, nil, accounts)
    team.teams[1], team.teams[2] = "Blue", "Red"
    team.incident("player_spawn", 1, -1, 0)
    team.incident("player_spawn", 2, -1, 0)
    team.incident("Kill", 2, 1, 0)
    eq(team.feed.ScoreLeaderAvatarBox.visibility, 1, "teams have no leader picture")
    eq(team.feed.ScoreLeftAccent.color.G, 0.095, "red energy")
    eq(team.feed.ScoreRightAccent.color.G, 0.39, "blue energy")
    eq(team.feed.ScoreLeftLabel.tint.SpecifiedColor.G, 0.32, "lighter red label")
    eq(team.feed.ScoreRightLabel.tint.SpecifiedColor.G, 0.65, "lighter blue label")
    for i = 1, 4 do
        local tick = team.feed["ScoreRightTick" .. i]
        eq(tick.visibility, 3)
        assert(math.abs(tick.translation.X - (i / 5 - 0.5) * 218) < 1e-6, "five equal intervals")
    end
    eq(team.feed.ScoreRightLabel.text, "BLUE / YOU")
    eq(team.feed.MatchScore.Slot.position.Y, -44, "digits clear the lower visor seam")

    local timed = runHUD("ctf", false, nil, nil, nil, { minutes = 10 })
    timed.incident("player_spawn", 1, -1, 0)
    eq(timed.feed.MatchScore.Slot.position.Y, -44, "clock keeps the strip at the same inset")
    eq(timed.feed.MatchClock.visibility, 3)
    eq(timed.feed.MatchClock.translation.Y, 13, "clock clears the visor seam")
    eq(timed.feed.ScoreTargetLine.translation.Y, 18, "target sits in the gap between rails")
    eq(timed.feed.ScoreLeftTip.opacity, 0, "empty track has no moving edge")
    timed.hooks.mjolnir_feed_demo()
    timed.poll(2)
    eq(timed.feed.ScoreTarget.text, "25", "demo scores use their own target")
    eq(timed.feed.ScoreRightTick4.visibility, 3)
    timed.poll(15)
    eq(timed.feed.ScoreTarget.text, "3", "real goal returns after demo")
    eq(timed.feed.ScoreRightTick4.visibility, 1, "three flag divisions return")
    timed.incident("round_over", -1, -1, 0)
    eq(timed.feed.MatchClock.visibility, 1)
    eq(timed.feed.ScoreTargetLine.translation.Y, 0, "reset after a timed match")

    local forge = runHUD("forge")
    forge.hold(false)
    eq(forge.feed.MatchScore.visibility, 1, "Forge has no score strip")

    local loading = { count = 1, visible = false }
    local arriving = runHUD("slayer", true, nil, nil, nil, { loading = loading })
    arriving.hold(false)
    eq(arriving.feed.MatchScore.visibility, 1, "no strip during travel")
    loading.count, loading.visible = 0, true
    arriving.incident("player_spawn", 1, -1, 0)
    eq(arriving.feed.MatchScore.visibility, 1, "minimum loading time after spawn")
    loading.visible = false
    arriving.poll()
    eq(arriving.feed.MatchScore.visibility, 3, "visible as the loading screen clears")
    eq(loading.lookups, 1, "the loading screen is checked through one subsystem during travel")

    local ink = { R = 1, G = 0.45, B = 0.2, A = 1 }
    local tinted = runHUD("team_slayer", false, nil, nil, nil, { ink = ink })
    eq(tinted.feed.ScoreLeftValue.tint.SpecifiedColor.G, 0.45, "use the ammo counter's tint")
    eq(tinted.feed.ScoreTargetLabel.tint.SpecifiedColor.A, 0.84)
    eq(ink.A, 1, "leave the game's shared style alone")
    ink.G = 0.77
    tinted.poll()
    eq(tinted.feed.ScoreRightValue.tint.SpecifiedColor.G, 0.77, "follow a new visor preset")
    eq(tinted.feed.ScoreLeftAccent.color.G, 0.095, "a new preset keeps Red and Blue distinct")
    local flat = runHUD("slayer", false, nil, nil, accounts, { flatBars = true })
    eq(flat.feed.MatchScore.Slot.position.Y, -64, "earlier compact layout keeps its inset")
    flat.incident("Kill", 2, 0, 0)
    flat.poll()
    assert(math.abs(flat.feed.ScoreRightFill.width - 221 / 25) < 1e-6, "compact fallback uses the original inset")
    eq(flat.feed.ScoreLeaderAvatarBox.visibility, 3, "earlier compact package still gets the leader portrait")
    local wide = runHUD("slayer", false, nil, nil, accounts, { oldBars = true })
    local slot = wide.feed.MatchScore.Slot
    eq(slot.anchors.Minimum.Y, 1)
    eq(slot.anchors.Maximum.Y, 1)
    eq(slot.alignment.X, 0.5)
    eq(slot.alignment.Y, 1)
    local position = slot.position
    eq(position.Y, -64, "older bars above the build line")
    wide.incident("Kill", 2, 0, 0)
    wide.poll()
    eq(slot.position, position, "the older strip is moved only once")
    assert(math.abs(wide.feed.ScoreRightFill.width - 320 / 25) < 1e-6, "older bars retain full width")
    eq(rawget(wide.feed, "ScoreLeaderAvatar"), nil, "no portrait in the old UI")
end
print("Multiplayer UI: score strips, team colors and free-for-all leader portraits")

-- Fireteam clients (Scripts/relay.lua): the host sends the feed's incidents
-- to every remote player, one message per drain.
local Relay = dofile("mods/MJOLNIRHud/Scripts/relay.lua")
-- Medals are whatever the catalogue says (the HUD points this at the DLL).
local catalogue = FakeMedals.catalogue()
Relay.isMedal = function(name) return catalogue[name] ~= nil end
-- Keep spawn-state updates and objective ownership when merging game-mode work.
for _, name in ipairs({ "player_spawn", "ball_taken", "hill_controlled", "hill_moved" }) do
    local events = Relay.decode(Relay.encode({ { name = name, cause = 2, effect = -1, value = 1 } }), 7)
    assert(events and #events == 1, "missing relayed event: " .. name)
    eq(events[1].name, name); eq(events[1].cause, 2); eq(events[1].value, 1)
end
local wire = Relay.encode({ { name = "kill", cause = 2, effect = 0, value = 0, modifier = 1, damage = DT .. "SniperRifle" },
    { name = "respawn_tick", cause = 0 }, { name = "multikill_x2", cause = 2, effect = -1, value = 0 } })
eq(wire, "MJOLNIR|feed|kill,2,0,0,1,SniperRifle;multikill_x2,2,-1,0,0,")
local back = Relay.decode(wire, 7)
eq(#back, 2); eq(back[1].name, "kill"); eq(back[1].damage, "SniperRifle"); eq(back[1].modifier, 1)
eq(back[2].damage, nil); eq(back[2].relayed, true)
eq(Relay.decode("MJOLNIR|clock|30.0", 7), nil)
-- Every medal crosses, not only the multi-kills; a capture crosses as it
-- comes (it scores), a medal once settled.
eq(Relay.carried("sniper_headshot_kill"), true); eq(Relay.carried("technician_comm"), false)
eq(Relay.raw("flag_scored"), true); eq(Relay.raw("bomb_planted"), true); eq(Relay.raw("headshot_kill"), false)
-- A burst longer than one message is split, never cut short.
local burst = {}
for i = 1, Relay.MAX + 3 do burst[i] = { name = "kill", cause = i % 16, effect = 0, value = 0 } end
local parts = Relay.encodeAll(burst)
eq(#parts, 2)
eq(#Relay.decode(parts[1], 7) + #Relay.decode(parts[2], 7), Relay.MAX + 3)
-- The objectives' own incidents cross, with their values.
for _, name in ipairs({ "checkpoint_reached", "final_lap", "new_juggernaut" }) do
    local moved = Relay.decode(Relay.encode({ { name = name, cause = -1, effect = -1, value = 3 } }), 7)
    eq(moved[1].name, name); eq(moved[1].cause, -1); eq(moved[1].value, 3)
end
eq(Relay.carried("lap_complete"), false, "health packs stay on their machine")
local ranks = {}
eq(Relay.seen(ranks, { name = "checkpoint_reached", cause = 1, effect = -1, value = 1, at = 1 }), false)
eq(Relay.seen(ranks, { name = "checkpoint_reached", cause = 1, effect = -1, value = 2, at = 1.5, relayed = true }), false)
eq(Relay.seen(ranks, { name = "checkpoint_reached", cause = 1, effect = -1, value = 1, at = 1.6, relayed = true }), true)
-- One incident from two sources is taken once; two from one source are two.
local recent = {}
eq(Relay.seen(recent, { name = "kill", cause = 2, effect = 0, at = 10 }), false)
eq(Relay.seen(recent, { name = "kill", cause = 2, effect = 0, at = 10.6, relayed = true }), true)
eq(Relay.seen(recent, { name = "kill", cause = 2, effect = 0, at = 11 }), false)
eq(Relay.seen(recent, { name = "kill", cause = 2, effect = 0, at = 11.2 }), false)
eq(Relay.seen(recent, { name = "kill", cause = 2, effect = 0, at = 20, relayed = true }), false)
-- Over a lobby bot the own copy names nobody and stays a record of its own. The
-- host's copy takes its time, each own copy's once and the oldest first.
do
    local over = {}
    local function at(effect, t, relayed)
        local inc = { name = "assist", cause = 1, effect = effect, at = t, relayed = relayed }
        eq(Relay.seen(over, inc), false, "an assist at " .. t)
        return inc.ownAt
    end
    eq(at(-1, 10), nil); eq(at(-1, 10.4), nil)
    eq(at(100, 10.9, true), 10); eq(at(101, 11.2, true), 10.4)
    eq(at(102, 11.3, true), nil, "two own copies, three assists")
    eq(at(-1, 20), nil); eq(at(100, 22.6, true), nil, "too late to be the same")
    eq(at(-1, 30), nil); eq(at(100, 30.2, true), 30)
    eq(Relay.seen(over, { name = "assist", cause = 1, effect = -1, at = 30.3, relayed = true }), true,
        "and the own copy still stands for the host's word about nobody")
    eq(at(-1, 40), nil)
    eq(Relay.seen(over, { name = "assist", cause = 1, effect = -1, at = 40.2, relayed = true }), true, "over an AI")
    eq(at(100, 40.3, true), nil, "that own copy was not the bot's")
end
-- The host sends a kill, with what killed, to its fireteam.
local relayHost = runHUD("slayer")
for _ = 1, 3 do relayHost.poll() end -- the host finds its fireteam a few seconds in
relayHost.incident("Kill", 2, 0, 0, { modifier = 1, damage = DT .. "SniperRifle" })
local sent = relayHost.remote.sent[#relayHost.remote.sent]
assert(sent and sent:find("^MJOLNIR MJOLNIR|feed|kill,2,0,0,1,SniperRifle"), "the host's relay: " .. tostring(sent))
-- A client draws the line and counts the kill from the host's message alone,
-- and takes a kill it also had from its own handler once.
local function hear(h, text)
    h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
        { get = function() return { ToString = function() return text end } end },
        { get = function() return { ToString = function() return "MJOLNIR" end } end })
    h.poll()
end
-- Three seats, one kill. The sim's base assist drives the tally even if
-- a higher medal wins. The relay and the local copy describe one event.
do
    local host = runHUD("slayer")
    for _ = 1, 3 do host.poll() end
    host.burst({ { "assist", 1, 0, 0 }, { "kill", 2, 0, 0 } })
    eq(host.feed.CalloutTitle.text, "ASSIST")
    eq(host.board.Name2.text, "Bravo"); eq(host.board.Assists2.text, "1")
    eq(host.board.Score2.text, "0"); eq(host.board.Kills2.text, "0")
    local wire = table.concat(host.remote.sent, "\n")
    local _, count = wire:gsub("assist,1,0,", "")
    eq(count, 1, "one raw assist, no second relay after medal settlement")
    local guest = runHUD("slayer", true)
    hear(guest, "MJOLNIR|feed|assist,1,0,0,0,")
    guest.incident("assist", 1, 0, 0)
    eq(guest.board.Assists1.text, "1")
    guest.burst({ { "assist", 1, 2, 0 }, { "assist_5x", 1, 2, 0 }, { "assist_comm", 1, 2, 0 },
        { "assist", 1, -1, 0 }, { "assist", 1, 1, 0 }, { "assist", -1, 1, 0 } })
    eq(guest.board.Assists1.text, "2")
    local old = runHUD("slayer", false, nil, nil, nil, { oldBoard = true })
    old.incident("assist", 1, 2, 0)
    eq(old.board.KillsH.text, "K / A"); eq(old.board.Kills1.text, "0 / 1")
    host.incident("round_over", -1, -1, 0)
    assert(host.written():find("\nassists\t1\n", 1, true))
end
do
    local guest = runHUD("slayer", true)
    hear(guest, "MJOLNIR|bots|100=Ezra (bot);101=Jude (bot)")
    hear(guest, "MJOLNIR|feed|kill,100,101,0,0,")
    eq(guest.feed.ScoreRightLabel.text, "EZRA (BOT)")
    eq(guest.feed.ScoreLeaderAvatarBox.visibility, 1)
    local function marker()
        for i = 0, 4 do
            if guest.board["Name" .. i].text == "Jude (bot)" then return guest.board["Marker" .. i].text end
        end
    end
    eq(marker(), "DEAD", "bot killed")
    hear(guest, "MJOLNIR|feed|player_spawn,101,-1,0,0,")
    eq(marker(), "", "bot respawned")
    hear(guest, "MJOLNIR|feed|kill,101,100,0,0,;round_over,-1,-1,0,0,")
    eq(guest.feed.ScoreRightLabel.text, "LEADER", "no individual label at a tie")
    assert(guest.written():find("Jude %(bot%)\t1\t1\t1"), "winning bot point reaches the results")
end
do
    -- The simulation doesn't count AI kills for the limit. Run the real
    -- host threshold and forward its last packet without a native end.
    local seven = "tools/tests/fixtures/slayer_7.mglo"
    local host, guest = runHUD("slayer", false, seven), runHUD("slayer", true, seven)
    eq(host.feed.ScoreLeftTick1.visibility, 1, "no fractional score markers on an odd limit")
    eq(guest.feed.ScoreRightTick4.visibility, 1)
    for _ = 1, 4 do host.poll() end
    host.hooks.mjolnir_bots(nil, { "1" }, {})
    hear(guest, "MJOLNIR|bots|100=Ezra (bot)")
    for i = 1, 7 do
        if i == 7 then
            host.raise("Kill", 1, 100, 0)
            host.raise("multikill_x2", 1, 100, 0)
            host.poll(0.002) -- inside the DLL's ordinary 50 ms settlement window
        else
            host.incident("Kill", 1, 100, 0)
        end
        local message = host.remote.sent[#host.remote.sent]
        assert(message:find("|feed|kill,1,100", 1, true), message)
        if i < 7 then
            eq(host.written(), "")
        else
            assert(message:find(";multikill_x2,1,100,0,0,;round_over,-1,-1,0,0,", 1, true),
                "the final medal must precede the synthetic end")
        end
        hear(guest, message:gsub("^MJOLNIR ", ""))
    end
    for _, machine in ipairs({ host, guest }) do
        assert(machine.written():find("BRAVO WINS", 1, true))
        assert(machine.written():find("player\tBravo\t7\t7\t0", 1, true))
        assert(machine.written():find("medals\tmultikill_x2=1", 1, true), machine.written())
    end
    eq(#guest.commands, 0, "only the host travels after a bot win")
    eq(host.remote.clock[#host.remote.clock], "MJOLNIR MJOLNIR|podium|7.00|0|0", "it has no podium, and times theirs")
    host.poll(6.9)
    eq(#host.commands, 0)
    host.poll(0.2)
    eq(#host.commands, 1, "ordinary double keeps the seven second hold")
end
local joiner = runHUD("slayer", true)
hear(joiner, "MJOLNIR|feed|kill,2,0,0,1,SniperRifle;death,2,0,0,0,SniperRifle")
r = feedRow(joiner, "Charlie", "Alpha")
assert(r, "the relayed kill line")
assert(joiner.feed["FeedMod" .. r].brush.path:find("T_MJHud_Headshot", 1, true), "the relayed headshot")
eq(joiner.board.Name0.text, "Charlie"); eq(joiner.board.Kills0.text, "1")
joiner.burst({ { "Kill", 0, 2, 0 } })
hear(joiner, "MJOLNIR|feed|kill,0,2,0,0,")
local alphaKills = 0
for i = 0, 2 do if joiner.board["Name" .. i].text == "Alpha" then alphaKills = joiner.board["Kills" .. i].text end end
eq(alphaKills, "1") -- once, not twice
-- The host never takes its own relay back.
hear(relayHost, "MJOLNIR|feed|kill,2,0,0,0,")
local charlieKills = 0
for i = 0, 2 do if relayHost.board["Name" .. i].text == "Charlie" then charlieKills = relayHost.board["Kills" .. i].text end end
eq(charlieKills, "1")
print("Multiplayer UI: the feed's relay to fireteam clients")

-- A capture reaches a fireteam client three ways: its own handler, the host's
-- feed and the level loader's sound relay (a capture is a medal). It is one
-- capture: one line and one point, whatever order the copies come in. The
-- third copy used to slip past and count again (#486, #487: a joiner saw
-- "captured the Blue flag" twice and Red at 4 with TO WIN 3).
local function captureLines(h)
    local n = 0
    for i = 0, 6 do
        local tail = h.feed["FeedTail" .. i].text
        if h.feed["FeedEdge" .. i].visibility == 3 and tostring(tail):find("captured the", 1, true) then n = n + 1 end
    end
    return n
end
local COPY = {
    own = function(h) h.burst({ { "flag_scored", 1, -1, 0 } }) end,
    feed = function(h) hear(h, "MJOLNIR|feed|flag_scored,1,-1,0,0,") end,
    sound = function(h) hear(h, "MJOLNIR|event|flag_scored|1|0|-1") end,
}
local function ctfJoiner()
    local c = runHUD("ctf", true)
    c.teams[0] = "Red"; c.teams[1] = "Blue"
    c.incident("player_spawn", 0, -1, 0); c.incident("player_spawn", 1, -1, 0)
    return c
end
for _, order in ipairs({ { "own", "feed", "sound" }, { "own", "sound", "feed" }, { "feed", "own", "sound" },
    { "feed", "sound", "own" }, { "sound", "own", "feed" }, { "sound", "feed", "own" } }) do
    local c = ctfJoiner()
    for _, source in ipairs(order) do COPY[source](c) end
    local what = table.concat(order, ", ")
    eq(captureLines(c), 1, what)
    eq(c.feed.ScoreRightValue.text, "1", what)
    eq(c.board.Score2.text, "1", what)
end
-- Two real captures close together are two, even when the window splits
-- their copies: the first's record has aged out when the second's feed copy
-- comes, but the second's has not. At the moments a client saw them (the
-- harness moves 1.1 s a message, too slow for six copies in one window).
local seenAt = {}
local function seen(source, at)
    return Relay.seen(seenAt, { name = "flag_scored", cause = 1, effect = -1, at = at, source = source })
end
eq(seen("own", 0), false); eq(seen("own", 1.1), false)
eq(seen("feed", 2.2), true); eq(seen("feed", 3.3), true)
eq(seen("sound", 3.4), true, "the second capture's sound copy")
eq(seen("sound", 4.0), false, "a third sound copy is a third capture")
-- A joiner's own death and the host's kill line for it are one death, even
-- when the kill comes a round trip later at a distant host's ping: no
-- "Alpha died" before the kill line.
local far = runHUD("slayer", true)
far.burst({ { "death", -1, 0, 0 } })
hear(far, "MJOLNIR|feed|kill,2,0,0,0,;death,2,0,0,0,")
assert(feedRow(far, "Charlie", "Alpha"), "the kill line")
eq(feedRow(far, "Alpha", "died"), nil, "no second line for the same death")
-- A death with no kill at all still gets its line on a client, a little later.
local fell = runHUD("slayer", true)
fell.burst({ { "death", -1, 0, 0, { damage = DT .. "FallingDamage" } } })
fell.poll()
assert(feedRow(fell, "Alpha", "fell to their death"), "a client's fall")
print("Multiplayer UI: one capture or death from several sources counts once")

-- CU5 reports the kill before its medal. Both refer to the same biped with
-- player index -1. Processing the kill immediately retires that bot's seat.
do
    local match = runHUD("slayer")
    local body, alive = {}, true
    match.bots.active = function() return true end
    match.bots.seatOf = function(actor) if alive and actor == body then return match.bots.BASE end end
    match.bots.died = function() alive = false end
    match.burst({ { "Kill", 1, -1, 0, { victim = body } },
        { "multikill_x2", 1, -1, 0, { victim = body } },
        { "5_in_a_row", 1, -1, 0, { victim = body } },
        { "multikill_x3", 1, -1, 0, { victim = {} } } })
    assert(not alive, "bot was killed")
    match.incident("round_over", -1, -1, 0)
    local result = match.written()
    assert(result:find("multikill_x2=1") and result:find("5_in_a_row=1"), result)
    assert(not result:find("multikill_x3"), "no medal for unrelated AI")
end

-- Medals the DLL settles (Scripts/medals.lua): the local player's sniper headshot
-- comes up as SNIPER HEADSHOT, the plain headshot that came with it hidden;
-- it is the earner's callout, not a feed line; and it crosses to the
-- fireteam once settled, after the kill line.
local medalHost = runHUD("slayer")
for _ = 1, 3 do medalHost.poll() end
medalHost.burst({ { "headshot_kill", 1, 2, 0 }, { "sniper_headshot_kill", 1, 2, 0 }, { "revenge_kill", 1, 2, 0 },
    { "Kill", 1, 2, 0, { modifier = 1, damage = DT .. "SniperRifle" } } })
eq(medalHost.feed.Callout.visibility, 3); eq(medalHost.feed.CalloutTitle.text, "SNIPER HEADSHOT")
medalImage(medalHost.feed.CalloutIcon, "Style_SniperKill")
eq(feedRow(medalHost, "Bravo", "Sniper Headshot"), nil)
assert(feedRow(medalHost, "Bravo", "Charlie"), "the kill line")
local medalWire = medalHost.remote.sent[#medalHost.remote.sent]
assert(medalWire:find("|feed|kill,1,2,0,1,SniperRifle;sniper_headshot_kill,1,2,0,0,;revenge_kill,1,2,0,0,", 1, true),
    "the medals after the kill: " .. medalWire)
assert(not medalWire:find("[|;]headshot_kill,"), "the hidden headshot stays home: " .. medalWire)
-- A client shows a relayed feed medal as a line.
local medalJoiner = runHUD("slayer", true)
hear(medalJoiner, "MJOLNIR|feed|kill,2,0,0,0,;multikill_x2,2,0,0,0,")
assert(feedRow(medalJoiner, "Charlie", "Double Kill"), "the relayed Double Kill")
medalImage(medalJoiner.feed["FeedGlyph" .. feedRow(medalJoiner, "Charlie", "Double Kill")], "Kills_DoubleKill")
assert(medalJoiner.feed.Callout.visibility ~= 3, "another player's medal stays in the feed")

-- The game's own medal display (Scripts/native_medals.lua, with the stand-in
-- of fake_game_medals.lua): the local player's medals come up in the game's
-- row, each once, and nothing in the middle of the screen.
do
    local function native(variant, client, ui)
        ui = ui or {}
        ui.native = true
        local h = runHUD(variant, client, nil, nil, nil, ui)
        for _ = 1, 4 do h.poll() end
        return h, h.game
    end
    -- `awarded` by the game itself, and `handed` to its row by the HUD.
    local function row(h, want, why, awarded, handed)
        eq(table.concat(h.game.row(), " "), want, why)
        if awarded then
            eq(h.game.awarded, awarded, why .. ": awarded")
            eq(h.game.handles - h.game.awarded, handed or 0, why .. ": handed over")
        end
        assert(h.feed.Callout.visibility ~= 3, why .. ": nothing in the middle")
    end
    local function settle(h, list)
        for _, i in ipairs(list) do h.raise(i[1], i[2], i[3], i[4] or 0, i[5]) end
        for _ = 1, 2 do h.poll(0.1) end
    end

    -- Another player killed: the game awards and shows both itself. The feed,
    -- the relay and the counts are ours as before.
    local h, game = native("slayer")
    settle(h, { { "Kill", 1, 2 }, { "revenge_kill", 1, 2 }, { "multikill_x2", 1, 2 } })
    row(h, "revenge medal_multikill_2", "a kill's medals", 2)
    eq(table.concat(game.names(), " "), "revenge medal_multikill_2")
    assert(feedRow(h, "Bravo", "Double Kill"), "the feed line stays")
    local sent = h.remote.sent[#h.remote.sent]
    assert(sent:find("revenge_kill,1,2", 1, true) and sent:find("multikill_x2,1,2", 1, true), sent)
    -- Clear of the feed's sixth line, and of a seventh on its way out.
    eq(game.main.Medals_Panel.moved.Y, -160); eq(game.main.Firefight_Banner.moved.Y, -160)
    -- The same medal again is another medal; someone else's is not ours.
    settle(h, { { "revenge_kill", 1, 0 }, { "revenge_kill", 2, 0 } })
    row(h, "revenge medal_multikill_2 revenge", "again, and another player's", 3)
    -- Shut once the last one has gone, its neighbours never opened.
    for _, part in ipairs(game.children) do
        eq(part.vis == 4, part.name == "Medals_Panel" or part.name == "Firefight_Banner", part.name)
    end
    for _ = 1, 60 do h.poll(0.1) end
    row(h, "", "gone")
    eq(game.main.bMedalsVisible, false); eq(game.main.FirefightAlwaysVisibleSizeBox.vis, 1); eq(game.main.Firefight_Banner.vis, 1)

    -- The AI earns nobody a medal; a lobby bot is a player.
    h, game = native("slayer")
    local body, alive = {}, true
    h.bots.active = function() return true end
    h.bots.seatOf = function(actor) if alive and actor == body then return h.bots.BASE end end
    h.bots.died = function() alive = false end
    settle(h, { { "Kill", 1, -1, 0, { victim = {} } }, { "headshot_kill", 1, -1, 0, { victim = {} } } })
    row(h, "", "an AI", 0)
    settle(h, { { "Kill", 1, -1, 0, { victim = body } }, { "headshot_kill", 1, -1, 0, { victim = body } } })
    row(h, "headshot_kill", "a lobby bot", 1)
    -- An AI's death right after a player's in the same frame: its own answer.
    settle(h, { { "avenger", 1, 2 }, { "supercombine_kill", 1, -1, 0, { victim = {} } } })
    row(h, "headshot_kill avenger", "each incident its own answer", 2)

    -- The game also has sprees that our records do not count: none of those.
    -- For a beam rifle's it keeps the Sniper Spree back, which ours do count.
    h, game = native("slayer")
    settle(h, { { "rocket_5x", 1, 2 }, { "fuelrod_5x", 1, 2 } })
    row(h, "", "sprees not in our records", 0, 0)
    game.keeps.sniper_5x = true
    settle(h, { { "sniper_5x", 1, 2 }, { "beamrifle_5x", 1, 2 } })
    row(h, "medal_sniper_5", "a beam rifle spree", 0, 1)
    assert(feedRow(h, "Bravo", "Sniper Spree"))

    -- No victim: the game is not asked, our rules decide and the row gets it.
    h, game = native("ctf")
    settle(h, { { "flag_scored", 1, -1 } })
    row(h, "medal_ctf_flag_captured", "a capture", 0, 1)
    h, game = native("neutral_bomb")
    settle(h, { { "bomb_planted", 1, -1, 0 } })
    row(h, "medal_assault_bomb_planted", "a plant", 0, 1)
    assert(feedRow(h, "Bravo", "delivered the neutral bomb"))
    assert(not feedRow(h, "Bravo", "Bomb Planted"), "a plant has one scoring line")
    -- The VIP incident names a row the table does not have.
    h, game = native("slayer")
    settle(h, { { "vip_kill", 1, 2 } })
    row(h, "vip_player_kill_vip", "a VIP", 1, 1)
    -- No art for this one: not in the row. It keeps our symbol in the middle.
    settle(h, { { "inf_last_man", 1, 2 } })
    eq(table.concat(game.row(), " "), "vip_player_kill_vip"); eq(h.feed.CalloutTitle.text, "LAST MAN STANDING")

    -- A client: the host's relay and its own copy, in either order.
    h, game = native("slayer", true)
    settle(h, { { "Kill", 1, 2 }, { "multikill_x2", 1, 2 } })
    hear(h, "MJOLNIR|feed|multikill_x2,1,2,0,0,")
    row(h, "medal_multikill_2", "its own copy, then the relay", 1)
    h, game = native("slayer", true)
    hear(h, "MJOLNIR|feed|kill,1,2,0,0,;multikill_x2,1,2,0,0,")
    row(h, "medal_multikill_2", "the relay alone", 0, 1)
    settle(h, { { "Kill", 1, 2 }, { "multikill_x2", 1, 2 } })
    row(h, "medal_multikill_2", "the relay, then its own copy", 0, 1)
    -- A second apart they are still one medal, in either order.
    h, game = native("slayer", true)
    settle(h, { { "Kill", 1, 2 }, { "multikill_x2", 1, 2 } })
    h.poll(1)
    hear(h, "MJOLNIR|feed|multikill_x2,1,2,0,0,")
    row(h, "medal_multikill_2", "its own copy, the relay later", 1)
    h, game = native("slayer", true)
    hear(h, "MJOLNIR|feed|kill,1,2,0,0,;multikill_x2,1,2,0,0,")
    h.poll(1)
    settle(h, { { "Kill", 1, 2 }, { "multikill_x2", 1, 2 } })
    row(h, "medal_multikill_2", "the relay, its own copy later", 0, 1)
    -- The same victim twice is two medals: a matched pair is used up.
    h, game = native("slayer", true)
    settle(h, { { "Kill", 1, 2 }, { "headshot_kill", 1, 2 } })
    hear(h, "MJOLNIR|feed|kill,1,2,0,0,;headshot_kill,1,2,0,0,")
    hear(h, "MJOLNIR|feed|kill,1,2,0,0,;headshot_kill,1,2,0,0,")
    row(h, "headshot_kill headshot_kill", "a second one from the relay", 1, 1)
    -- And the same medal some seconds later is another medal.
    h, game = native("slayer", true)
    hear(h, "MJOLNIR|feed|kill,1,2,0,0,;headshot_kill,1,2,0,0,")
    for _ = 1, 60 do h.poll(0.1) end
    settle(h, { { "Kill", 1, 2 }, { "headshot_kill", 1, 2 } })
    row(h, "headshot_kill", "again, much later", 1, 1)
    -- The game shows an Assist beside its Assist Spree, our rules only the
    -- spree. The Assist left over does not stand in for the next one.
    h, game = native("slayer", true)
    settle(h, { { "assist", 1, 2 }, { "assist_5x", 1, 2 } })
    row(h, "assist assist_5", "an assist spree", 2, 0)
    for _ = 1, 10 do h.poll(0.1) end
    hear(h, "MJOLNIR|feed|assist,1,0,0,0,")
    row(h, "assist assist_5 assist", "the next assist", 2, 1)
    -- A bot's death reaches a client without its seat.
    h, game = native("slayer", true)
    settle(h, { { "headshot_kill", 1, -1, 0, { victim = {} } } })
    row(h, "", "an unnamed victim", 0)
    hear(h, "MJOLNIR|bots|100=Ezra (bot)")
    hear(h, "MJOLNIR|feed|headshot_kill,1,100,0,0,")
    row(h, "headshot_kill", "named by the host", 0, 1)
    -- Some medals count without a victim, so this PC takes its own copy over a
    -- bot, which names nobody. The host's names the bot: still one medal,
    -- whichever came first, and one count. The loader's sound relay names
    -- nobody either.
    for name, art in pairs({ emp_assist = "emp_assist", lifesaver = "lifesaver", highjack = "medal_vehicle_hijack" }) do
        for _, order in ipairs({ { "own", "feed", "sound" }, { "own", "sound", "feed" }, { "feed", "own", "sound" },
            { "feed", "sound", "own" }, { "sound", "own", "feed" }, { "sound", "feed", "own" } }) do
            h, game = native("slayer", true)
            hear(h, "MJOLNIR|bots|100=Ezra (bot);101=Jude (bot)")
            local function over(seat)
                for _, from in ipairs(order) do
                    if from == "own" then
                        h.raise(name, 1, -1, 0, { victim = {} })
                    else
                        h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
                            { get = function() return { ToString = function()
                                return from == "feed" and "MJOLNIR|feed|" .. name .. ",1," .. seat .. ",0,0,"
                                    or "MJOLNIR|event|" .. name .. "|1|0|-1"
                            end } end },
                            { get = function() return { ToString = function() return "MJOLNIR" end } end })
                    end
                    for _ = 1, 2 do h.poll(0.1) end
                end
            end
            local why = name .. ": " .. table.concat(order, ", ")
            over(100)
            row(h, art, why, 0, 1)
            over(101)
            row(h, art .. " " .. art, why .. ", and a second bot", 0, 2)
            h.raise("game_over", -1, -1, 0)
            for _ = 1, 3 do h.poll() end
            assert(h.written():find("medals\t" .. name .. "=2\n", 1, true), why .. ": " .. h.written())
        end
        -- Over two players they are two, though each came from one side only.
        h, game = native("slayer", true)
        settle(h, { { name, 1, 2 } })
        hear(h, "MJOLNIR|feed|" .. name .. ",1,0,0,0,")
        for _ = 1, 2 do h.poll(0.1) end
        row(h, art .. " " .. art, name .. ": two players", 1, 1)
    end
    -- A medal hides its Assist: a Wheelman, and an Assist Spree in our counts.
    -- Over a bot this PC has its own Wheelman at once and the rest from the
    -- host, up to 1.3 s later. The host sends the Assist as it comes and the
    -- others once settled, with it or a poll after.
    local function heard(h, text)
        h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
            { get = function() return { ToString = function() return "MJOLNIR|feed|" .. text end } end },
            { get = function() return { ToString = function() return "MJOLNIR" end } end })
    end
    for hiding, art in pairs({ driver_assist_gunner = "medal_driver_assist_gunner", assist_5x = "assist_5" }) do
        for _, lag in ipairs({ 0.1, 0.4, 0.6, 1.3 }) do
            for _, later in ipairs({ 0, 1 }) do
                h, game = native("slayer", true)
                hear(h, "MJOLNIR|bots|100=Ezra (bot)")
                local why = hiding .. ", " .. lag .. " s, " .. later .. " poll(s) apart"
                for _, name in ipairs({ "assist", hiding }) do h.raise(name, 1, -1, 0, { victim = {} }) end
                for _ = 1, math.floor(lag * 10 + 0.5) do h.poll(0.1) end
                heard(h, "assist,1,100,0,0,")
                for _ = 1, later do h.poll(0.1) end
                heard(h, hiding .. ",1,100,0,0,")
                for _ = 1, 6 do h.poll(0.1) end
                row(h, art, why, 0, 1)
                h.raise("game_over", -1, -1, 0)
                for _ = 1, 3 do h.poll() end
                assert(h.written():find("medals\t" .. hiding .. "=1\n", 1, true), why .. ": " .. h.written())
                assert(h.written():find("\nassists\t1\n", 1, true), why .. ": the tally is not a medal")
            end
        end
    end
    -- On its own the host's Assist comes up, once and also when this PC's own
    -- copy is the later one, and the last of a match counts.
    h, game = native("slayer", true)
    hear(h, "MJOLNIR|bots|100=Ezra (bot)")
    heard(h, "assist,1,100,0,0,")
    for _ = 1, 4 do h.poll(0.1) end
    row(h, "assist", "an Assist over a bot", 0, 1)
    h, game = native("slayer", true)
    heard(h, "assist,1,2,0,0,")
    h.poll(0.1)
    settle(h, { { "assist", 1, 2 } })
    for _ = 1, 4 do h.poll(0.1) end
    eq(#h.game.row(), 1, "the host's Assist, then its own copy")
    h, game = native("slayer", true)
    hear(h, "MJOLNIR|bots|100=Ezra (bot)")
    heard(h, "assist,1,100,0,0,;game_over,-1,-1,0,0,")
    for _ = 1, 3 do h.poll() end
    assert(h.written():find("medals\tassist=1\n", 1, true), "the last Assist: " .. h.written())
    -- And one that waited does not reach the next match.
    local exports = FakeMedals.new()
    local book = dofile("mods/MJOLNIRHud/Scripts/medals.lua").new("", function(_, name) return exports[name] end)
    eq(book.add({ name = "assist", cause = 1, effect = 2, at = 1 }), true)
    eq(#book.take(1.1), 1, "this PC's own does not wait")
    for _, over in ipairs({ false, true }) do
        eq(book.add({ name = "assist", cause = 1, effect = 100, at = 5, relayed = true }), true)
        eq(#book.take(5.2), 0, "waiting")
        if over then book.reset() end
        eq(#book.take(6), over and 0 or 1, over and "a new match" or "no longer")
    end

    -- Two players came back into each other's seats: the game still numbers
    -- this one 2, and the simulation has them in 3 (standings.lua). Their own
    -- medals come up; those of the player now in 2 do not.
    local seats = {}
    for i = 0, 3 do seats[i] = { index = i, here = i == 3, user = i == 3 and 0 or -1, alive = true } end
    h, game = native("slayer", true, { names = { "Alpha", "Charlie", "Bravo" }, indices = { 0, 3, 2 },
        localSeat = 2, roster = { seats = seats } })
    settle(h, { { "Kill", 3, 0 }, { "avenger", 3, 0 }, { "revenge_kill", 2, 0 } })
    row(h, "avenger", "a changed seat", 1, 1)

    -- No HUD, no medal: the game's switch and the player's own setting. What
    -- was up goes, and a medal earned meanwhile does not come up later.
    for _, how in ipairs({ "hud", "settings" }) do
        h, game = native("slayer")
        local set = how == "hud" and "bShowHUD" or "bHUDVisible"
        settle(h, { { "revenge_kill", 1, 2 } })
        row(h, "revenge", how, 1)
        game[how][set] = false
        h.poll(0.1)
        row(h, "", how .. " off", 1)
        settle(h, { { "avenger", 1, 2 } })
        eq(game.main.bMedalsVisible, false); eq(#game.names(), 0)
        game[how][set] = true
        for _ = 1, 2 do h.poll(0.1) end
        row(h, "", how .. " back")
        settle(h, { { "killjoy", 1, 2 } })
        row(h, "medal_player_kill_spreeplayer", how .. " on")
    end

    -- A new HUD mid-match comes shut; the next medal opens it.
    h, game = native("slayer")
    settle(h, { { "revenge_kill", 1, 2 } })
    game.newHud()
    h.poll(0.1)
    settle(h, { { "avenger", 1, 2 } })
    row(h, "avenger", "a new HUD")

    -- The HUD gone between two polls is left alone; ours stands in.
    h, game = native("ctf")
    h.raise("flag_scored", 1, -1, 0)
    game.leave()
    h.raise("revenge_kill", 1, 2, 0)
    eq(game.system.bMedalIncidentsEnabled, false, "no HUD to show it on")
    h.poll(0.1)
    eq(game.late, 0, "a HUD that has gone"); eq(h.feed.Callout.visibility, 3)
    -- So is the one of the world a guest has left with the end still queued:
    -- the award counts in the results, and nothing asks for the old HUD.
    h, game = native("ctf", true)
    settle(h, { { "revenge_kill", 1, 2 } })
    row(h, "revenge", "before the end", 1)
    h.raise("flag_scored", 1, -1, 0)
    h.raise("game_over", -1, -1, 0)
    game.leave()
    h.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend")
    h.poll()
    assert(h.written():find("flag_scored=1", 1, true), h.written())
    eq(game.asked, 0, "nothing of the old world"); eq(game.late, 0)

    -- More incidents than a poll takes: the dropped one earns nothing, as
    -- before, rather than a medal the counts do not have.
    h, game = native("slayer")
    for _ = 1, 63 do h.raise("respawn_tick", 0, -1, 0) end
    settle(h, { { "avenger", 1, 2 }, { "revenge_kill", 1, 2 } })
    row(h, "avenger", "a dropped incident", 1)

    -- The row did not take it (another build of the game): ours stands in.
    h, game = native("slayer")
    game.broken = true
    settle(h, { { "revenge_kill", 1, 2 } })
    eq(h.feed.Callout.visibility, 3); eq(h.feed.CalloutTitle.text, "REVENGE")

    -- Split screen keeps both players' own callouts.
    local ui = { native = true, split = true, layout = 0, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0 }
    h = runHUD("slayer", false, nil, nil, nil, ui)
    settle(h, { { "revenge_kill", 0, 5 } })
    eq(h.game.handles, 0); eq(#h.game.row(), 0); eq(h.feed.CalloutTitle.text, "REVENGE")

    -- After the end the counts are final, and so are the medals.
    h, game = native("slayer")
    settle(h, { { "revenge_kill", 1, 2 }, { "round_over", -1, -1 } })
    row(h, "revenge", "the last kill", 1)
    settle(h, { { "avenger", 1, 2 } })
    row(h, "revenge", "after the end", 1)

    -- Stock Firefight after our match: the switch is the game's again, and
    -- its medals for the AI come up as they always did.
    h, game = native("slayer")
    settle(h, { { "revenge_kill", 1, 2 } })
    h.setWorld("World /Game/Levels/Halo1/Solo/A10/A10.A10")
    game.newHud()
    game.stock = true
    h.poll(0.1)
    local main = game.main
    main.bMedalsVisible, main.Firefight_Banner.vis, main.FirefightAlwaysVisibleSizeBox.vis = true, 4, 4
    for _ = 1, 3 do h.poll() end
    h.raise("headshot_kill", 1, -1, 0, { victim = {} })
    eq(table.concat(game.row(), " "), "headshot_kill", "stock Firefight's own medal")
    eq(game.system.bMedalIncidentsEnabled, true); eq(main.Medals_Panel.moved, nil, "where the game put it")

    -- The previews go to the row as well.
    h, game = native("slayer")
    h.hooks.mjolnir_medal_demo(nil, { "hero" })
    h.poll(0.1)
    row(h, "survival_hero", "a preview", 0, 1)
    h, game = native("slayer")
    h.hooks.mjolnir_feed_demo()
    for _ = 1, 80 do h.poll(0.1); assert(h.feed.Callout.visibility ~= 3, "the feed demo") end
    assert(game.handles > 0, "the feed demo's medals are in the row")

    -- The chat makes room: over the row, over a name, a step for each more.
    h, game = native("slayer")
    local lines = {}
    for _, w in ipairs(h.widgets) do
        if tostring(rawget(w, "classPath") or ""):find("WBP_MJOLNIRChat", 1, true) then
            rawset(w.ChatPanel, "GetParent", function()
                return { SetRenderTranslation = function(_, v) lines[#lines + 1] = -v.Y end }
            end)
        end
    end
    local function rest() for _ = 1, 8 do h.poll(0.1) end return lines[#lines] end
    eq(rest(), nil, "nothing to make room for")
    settle(h, { { "revenge_kill", 1, 2 } })
    eq(rest(), 149, "over the name")
    settle(h, { { "avenger", 1, 2 }, { "killjoy", 1, 2 } })
    eq(rest(), 257, "over three names")
    for n = 2, #lines do assert(lines[n] >= lines[n - 1], "up without a dip") end
    game.main.Firefight_Banner.ClearBanners()
    eq(rest(), 74, "over the row alone")
    for _ = 1, 60 do h.poll(0.1) end
    eq(lines[#lines], 0, "and back")
    print("Multiplayer UI: the game's own medal row, once each: host, client, bots, hidden HUD, split screen")
end

-- The game's own "KILLED BY" panel (Scripts/native_deaths.lua) from the game's
-- own report of a death: what killed and how much is the game's, the names are
-- the kill feed's where this PC knows the seat.
do
    local SPARTAN = "BP_SpartansBipedActor_C"
    local ezra, jude = GameMedals.body(SPARTAN), GameMedals.body(SPARTAN)
    local function match(client, ui)
        ui = ui or {}
        ui.native = true
        local h = runHUD(ui.variant or "slayer", client, nil, nil, ui.identities, ui)
        for _ = 1, 5 do h.poll() end
        if not client then
            -- Two lobby bots, whose bodies the host knows.
            h.bots.begin = function(_, _, seat) seat(100, "Ezra (bot)"); seat(101, "Jude (bot)") end
            h.hooks.mjolnir_bots(nil, { "2" })
            h.bots.active = function() return true end
            h.bots.seatOf = function(actor) return actor == ezra and 100 or actor == jude and 101 or nil end
        end
        return h, h.game
    end
    --- A player's state. The account's name is not the one the feed has.
    local function player(index)
        return { IsValid = function() return true end, GetPlayerId = function() return 261 + index end,
            BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = index },
            GetPlayerName = function() return { ToString = function() return "account " .. index end } end }
    end
    local function by(who, body, shield)
        if type(who) == "number" then
            return { state = player(who), actor = GameMedals.body(SPARTAN), kind = 5, body = body or 1, shield = shield }
        end
        return { actor = who, kind = 4, body = body or 1, shield = shield }
    end
    local charlie = by(2)
    local function pass(h, seconds) for _ = 1, math.floor(seconds * 10 + 0.5) do h.poll(0.1) end end
    --- A death here as the game reports it: the panel's report, then the
    --- incident, which names a player or nobody (-1: an AI).
    local function die(h, killer, attackers, cause)
        h.die(killer, attackers)
        h.poll(0.15)
        h.raise("death", cause or -1, 1, 0)
        h.poll(0.1)
    end
    local function reads(h, killer, most, why)
        local a, b = h.game.panel()
        eq(a, killer, why .. ": killed by"); eq(b, most, why .. ": most damage")
        eq(h.game.crashes, 0, why .. ": empty handles")
    end
    local function picture(h) return h.game.hud.DeathInfoWidget.KilledByPanel.picture end

    -- Who it was. A lobby bot has a Marine's mind and a Spartan's body.
    local h, game = match()
    die(h, charlie, nil, 2)
    reads(h, "Charlie", nil, "a player")
    die(h, by(ezra))
    reads(h, "Ezra (bot)", nil, "a lobby bot"); eq(picture(h), "Spartan")
    die(h, by(GameMedals.body(SPARTAN)))
    reads(h, "Spartan", nil, "a Spartan in no seat"); eq(picture(h), "Spartan")
    die(h, by(GameMedals.body("BP_MarineBipedActor_C")))
    reads(h, "Marine", nil, "a Marine")
    die(h, { actor = GameMedals.body("BP_EliteBipedActor_C"), kind = 15, body = 1 })
    reads(h, "Elite", nil, "the Covenant")
    die(h, { kind = 4, body = 1 })
    reads(h, "Marine", nil, "a body that has gone")
    die(h, by(1), nil, 1)
    reads(h, "Bravo", nil, "their own grenade")
    die(h, by(9), nil, 9)
    reads(h, "account 9", nil, "a player the feed has no name for yet")
    -- Whoever did the most of it, where that was someone else: the first of
    -- two with as much, as the game picks.
    die(h, by(2, 0.3), { by(2, 0.3), by(jude, 0.7, 1) }, 2)
    reads(h, "Charlie", "Jude (bot)", "a bot did the most")
    die(h, by(jude, 0.3), { by(jude, 0.3), by(0, 0.4, 0.5), by(ezra, 0.4, 0.5) })
    reads(h, "Jude (bot)", "Alpha", "the first of two")
    die(h, by(2, 0.1), { by(2, 0.1), by(ezra, 0.5), by(jude, 0.3, 1) }, 2)
    reads(h, "Charlie", "Jude (bot)", "a shield counts as much as a body")
    die(h, by(2, 0.3), { by(2, 0.3), by(GameMedals.body(SPARTAN), 0.7) }, 2)
    reads(h, "Charlie", "Spartan", "one in no seat did the most")
    -- A bot that died first, whose body still lies there.
    h.bots.seatOf = function(actor) return actor == jude and 101 or nil end
    h.bots.ownerOf = function(actor) return actor == ezra and 100 or h.bots.seatOf(actor) end
    die(h, by(jude, 0.3), { by(jude, 0.3), by(ezra, 0.7) })
    reads(h, "Jude (bot)", "Ezra (bot)", "a dead bot did the most")
    -- The feed's name: the hub's, and a long one cut as the feed cuts it.
    h, game = match(false, { identities = "Alpha\t0000-a\tAlpha, First of the Morning\t0\nCharlie\t0000-c\tCharlie Hub\t0\n" })
    die(h, by(2, 0.3), { by(2, 0.3), by(0, 0.7) }, 2)
    reads(h, "Charlie Hub", "Alpha, First of the …", "names of the hub")

    -- It goes once the player is back, not while they are dead.
    h, game = match()
    die(h, charlie, nil, 2)
    pass(h, 4)
    reads(h, "Charlie", nil, "dead"); eq(game.closed, 0)
    h.raise("player_spawn", 1, -1, 0)
    pass(h, 0.5)
    reads(h, nil, nil, "back"); eq(game.closed, 1, "closed once")
    -- Back at once: up for two seconds, also for a second death right after.
    for _ = 1, 2 do
        die(h, charlie, nil, 2)
        h.raise("player_spawn", 1, -1, 0)
        pass(h, 1.4)
        reads(h, "Charlie", nil, "back at once")
    end
    pass(h, 1)
    reads(h, nil, nil, "two seconds on"); eq(game.closed, 2)
    -- The same after an AI, whose death has nobody's seat.
    die(h, by(GameMedals.body("BP_MarineBipedActor_C")))
    h.raise("player_spawn", 1, -1, 0)
    pass(h, 3)
    reads(h, nil, nil, "back from an AI's shot"); eq(game.closed, 3)
    -- A long wait: the game's own 8 seconds end it. So they do when the
    -- incident of this death never came, whatever the one before says.
    die(h, charlie, nil, 2)
    pass(h, 7)
    reads(h, "Charlie", nil, "a long wait")
    pass(h, 2)
    reads(h, nil, nil, "the game's own end"); eq(game.closed, 3)
    h.raise("player_spawn", 1, -1, 0)
    pass(h, 3)
    h.die(charlie)
    pass(h, 7)
    reads(h, "Charlie", nil, "no incident"); eq(game.closed, 3)

    -- No HUD, no panel: the game's switch and the player's own setting.
    for _, how in ipairs({ "hud", "settings" }) do
        h, game = match()
        local set = how == "hud" and "bShowHUD" or "bHUDVisible"
        die(h, charlie, nil, 2)
        game[how][set] = false
        pass(h, 0.5)
        reads(h, nil, nil, how .. " off")
        die(h, charlie, nil, 2)
        reads(h, nil, nil, how .. " still off")
        game[how][set] = true
        pass(h, 0.2)
        reads(h, nil, nil, how .. " back")
        die(h, by(ezra))
        reads(h, "Ezra (bot)", nil, how .. " on")
    end

    -- The standings close it, and nothing opens it over them.
    h, game = match()
    die(h, charlie, nil, 2)
    h.raise("round_over", -1, -1, 0)
    pass(h, 0.5)
    reads(h, nil, nil, "the standings"); eq(game.closed, 1)
    die(h, charlie, nil, 2)
    reads(h, nil, nil, "after the end")
    -- Nor in the moment between a Warfare match's end and its standings.
    h, game = match(false, { variant = "warfare" })
    die(h, charlie, nil, 2)
    reads(h, "Charlie", nil, "in Warfare")
    pass(h, 9)
    h.raise("round_over", -1, -1, 0)
    h.poll(0.1)
    die(h, charlie, nil, 2)
    reads(h, nil, nil, "Warfare is over")

    -- A new HUD has no panel; the next death opens one there.
    h, game = match()
    die(h, charlie, nil, 2)
    game.newHud()
    h.poll(0.1)
    reads(h, nil, nil, "a new HUD")
    die(h, by(ezra))
    reads(h, "Ezra (bot)", nil, "on the new HUD")
    -- The HUD gone between two polls, and then its world, are left alone.
    game.leave()
    h.poll(0.1)
    eq(game.late, 0, "a HUD that has gone")
    game.asked = 0
    h.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend")
    h.poll()
    eq(game.asked, 0, "nothing of the old world")

    -- Stock Firefight after our match has its own panel, as it always did.
    h, game = match()
    die(h, charlie, nil, 2)
    h.setWorld("World /Game/Levels/Halo1/Solo/A10/A10.A10")
    game.newHud()
    game.scoring = true
    pass(h, 0.5)
    h.die(by(ezra))
    pass(h, 7.5)
    reads(h, "Marine", nil, "stock Firefight"); eq(game.closed, 0)
    eq(h.logged("the game's panel:"), 0, "no error in the hook")

    -- The hook is tried again until the game has the function.
    local late = { noHook = "OnUnitAttackerDeathEvent" }
    h, game = match(false, late)
    die(h, charlie, nil, 2)
    reads(h, nil, nil, "no hook yet")
    late.noHook = nil
    for _ = 1, 2 do h.poll() end
    die(h, charlie, nil, 2)
    reads(h, "Charlie", nil, "hooked later")

    -- A joined PC. The game brings it the report, but only the host knows the
    -- bots' bodies: its relay of the death says which one it was.
    local spartan = by(GameMedals.body(SPARTAN))
    local function tell(text)
        h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
            { get = function() return { ToString = function() return "MJOLNIR|" .. text end } end },
            { get = function() return { ToString = function() return "MJOLNIR" end } end })
        h.poll(0.1)
    end
    h, game = match(true)
    die(h, by(0), nil, 0)
    reads(h, "Alpha", nil, "a player, on a joined PC")
    tell("bots|100=Ezra (bot);101=Jude (bot)")
    die(h, spartan)
    reads(h, "Spartan", nil, "before the host's word")
    tell("feed|death,100,1,0,0,")
    reads(h, "Ezra (bot)", nil, "the host's word")
    pass(h, 3)
    tell("feed|death,101,1,0,0,")
    h.die(spartan)
    reads(h, "Jude (bot)", nil, "the host's word came first")
    -- That word is used up, and it does not keep.
    pass(h, 1)
    h.die(spartan)
    reads(h, "Spartan", nil, "a word for the death before")
    pass(h, 3)
    tell("feed|death,101,1,0,0,")
    pass(h, 3)
    h.die(spartan)
    reads(h, "Spartan", nil, "an old word")
    -- Two deaths at once, and the words for both after the second.
    pass(h, 3)
    h.die(spartan); h.poll(0.5); h.die(spartan)
    tell("feed|death,100,1,0,0,")
    tell("feed|death,101,1,0,0,")
    reads(h, "Jude (bot)", nil, "the later of two")
    -- And the word for the second before its report.
    pass(h, 3)
    h.die(spartan)
    tell("feed|death,101,1,0,0,")
    tell("feed|death,100,1,0,0,")
    h.die(spartan)
    reads(h, "Ezra (bot)", nil, "two words, then the report")
    -- A player is named by the report alone, whatever word is about.
    pass(h, 3)
    h.die(spartan); h.poll(0.3); h.die(by(0))
    tell("feed|death,100,1,0,0,")
    reads(h, "Alpha", nil, "a bot's word after a player's report")
    pass(h, 3)
    tell("feed|death,100,1,0,0,")
    h.die(by(0))
    reads(h, "Alpha", nil, "a bot's word before a player's report")
    -- An AI in no seat stays what the game calls it.
    pass(h, 3)
    die(h, { actor = GameMedals.body("BP_EliteBipedActor_C"), kind = 15, body = 1 })
    tell("feed|death,-1,1,0,0,")
    reads(h, "Elite", nil, "the Covenant, on a joined PC")
    -- A team game: this PC looks the players' bodies up once, for their teams.
    -- The body the host had then is a bot's now, which is not the host. Its own
    -- player is known by their body, dead or not.
    for _, now in ipairs({ "a bot's", "its own player's" }) do
        local old, seat = GameMedals.body(SPARTAN), 0
        local unit = old.GetComponentByClass()
        unit.IsControlledByAnyPlayer = function() return seat ~= nil end
        unit.GetControllingPlayerDatumIndex = function() return seat or -1 end
        old.GetFName = function() return { ToString = function() return SPARTAN .. "_7" end } end
        h, game = match(true, { variant = "team_slayer" })
        h.hooks["new /Script/BlamSynchronization.BlamObjectActor"](old)
        pass(h, 3)
        tell("bots|R100=Ezra (bot);B101=Jude (bot)")
        tell("teams|0R;1B;2R")
        die(h, { actor = old, kind = 5, body = 1 }, nil, 0)
        reads(h, "Alpha", nil, "the host's body")
        pass(h, 9)
        seat = nil
        local own = now == "its own player's"
        if own then h.raise("player_spawn", 1, -1, 0, { attacker = old }) end
        pass(h, 1)
        local killer = { actor = old, kind = own and 5 or 4, body = 0.7, shield = 1 }
        h.die(killer, { killer })
        h.poll(0.1)
        reads(h, own and "Bravo" or "Spartan", nil, "the host's old body is " .. now)
        if not own then
            tell("feed|death,100,1,0,0,")
            reads(h, "Ezra (bot)", nil, "the host's word for the bot in it")
            pass(h, 3)
            h.die(spartan, { spartan, killer })
            tell("feed|death,101,1,0,0,")
            reads(h, "Jude (bot)", "Spartan", "the most damage by the bot in it")
        end
    end
    -- This PC can miss its own copy of a spawn and have the host's alone, which
    -- brings no body. The one from the life before is a bot's by now. With the
    -- own copy, before or after the host's, the new body is known.
    for _, order in ipairs({ { "host" }, { "host", "own" }, { "own", "host" } }) do
        local first, second = GameMedals.body(SPARTAN), GameMedals.body(SPARTAN)
        h, game = match(true)
        tell("bots|100=Ezra (bot);101=Jude (bot)")
        h.raise("player_spawn", 1, -1, 0, { attacker = first })
        tell("feed|player_spawn,1,-1,0,0,")
        pass(h, 5)
        h.raise("death", 0, 1, 0)
        tell("feed|death,0,1,0,0,")
        pass(h, 5)
        for _, from in ipairs(order) do
            if from == "own" then h.raise("player_spawn", 1, -1, 0, { attacker = second }) end
            if from == "host" then tell("feed|player_spawn,1,-1,0,0,") end
            pass(h, 0.2)
        end
        pass(h, 9)
        local why = "a spawn from " .. table.concat(order, ", ")
        local function killed(body, kind)
            local by = { actor = body, kind = kind, body = 1 }
            h.die(by, { by })
            h.poll(0.1)
        end
        if #order > 1 then
            killed(second, 5)
            reads(h, "Bravo", nil, why .. ": their own grenade")
            pass(h, 9)
        end
        killed(first, 4)
        reads(h, "Spartan", nil, why .. ": a bot in the old body")
        tell("feed|death,100,1,0,0,")
        reads(h, "Ezra (bot)", nil, why .. ": and the host's word")
    end
    -- The bots' names came after the death: the word waits for them.
    h, game = match(true)
    h.die(spartan)
    tell("feed|death,100,1,0,0,")
    reads(h, "Spartan", nil, "no names yet")
    tell("bots|100=Ezra (bot);101=Jude (bot)")
    reads(h, "Ezra (bot)", nil, "the names came")
    -- Two players came back into each other's seats, and the states still have
    -- the old numbers. The game goes by the number: for one of the two it brings
    -- the other's state, for the other none.
    h, game = match(true, { names = { "Alpha", "Bravo", "Charlie", "Delta" }, indices = { 0, 1, 3, -1 } })
    tell("seats|263=2;264=3")
    local function found(seat, body)
        local state
        h.remote.GetWorld().GameState.PlayerArray:ForEach(function(_, e)
            if e:get().BlamPlayerStateComponent.BlamAbsolutePlayerIndex == seat then state = e:get() end
        end)
        if state then state.IsValid = function() return true end end
        return { state = state, actor = GameMedals.body(SPARTAN, seat), kind = 5, body = body }
    end
    for _, two in ipairs({ { 3, 2, "Delta", "Charlie" }, { 2, 3, "Charlie", "Delta" } }) do
        h.die(found(two[1], 0.3), { found(two[1], 0.3), found(two[2], 0.7) })
        h.poll(0.1)
        reads(h, two[3], two[4], "changed seats")
        pass(h, 9)
    end

    -- Split screen: each player's own HUD, death and return.
    local seats = { [0] = { here = true, user = 0 }, [5] = { here = true, user = 1 } }
    h, game = match(false, { split = true, layout = 0, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0,
        roster = { seats = seats } })
    local guest = h.guestGame
    h.die(by(0, 0.3), { by(0, 0.3), by(jude, 1, 1) }, true)
    h.poll(0.15)
    h.raise("death", 0, 5, 0)
    pass(h, 3)
    reads(h, nil, nil, "the other player")
    local killer, most = guest.panel()
    eq(killer, "Bravo"); eq(most, "Jude (bot)")
    h.raise("player_spawn", 0, -1, 0)
    pass(h, 0.5)
    eq(guest.panel(), "Bravo", "the first player's spawn")
    h.raise("player_spawn", 5, -1, 0)
    pass(h, 0.5)
    eq(guest.panel(), nil, "back"); eq(guest.closed, 1); eq(guest.crashes, 0)
    -- The second player's state has no number, so the game reports their body
    -- alone: alive, and dead, with nobody in control of it.
    local body = GameMedals.body(SPARTAN)
    h.raise("player_spawn", 5, -1, 0, { attacker = body })
    h.poll(0.1)
    for _, actor in ipairs({ GameMedals.body(SPARTAN, 5), body }) do
        h.die(by(jude, 0.3), { by(jude, 0.3), { actor = actor, kind = 5, body = 0.7 } })
        h.poll(0.1)
        reads(h, "Jude (bot)", "Player 2", "the second player did the most")
        h.die({ actor = actor, kind = 5, body = 1 })
        h.poll(0.1)
        reads(h, "Player 2", nil, "the second player")
    end
    game.hud.bShowHUD = false
    pass(h, 0.5)
    h.die(by(0))
    h.poll(0.1)
    reads(h, nil, nil, "no HUD in split screen")

    -- Two parts reach the kill feed's lowest lines: it goes up for them, with
    -- the lines that fit, and comes back down.
    local function lines(feed)
        local lowest, count = nil, 0
        for i = 0, 6 do
            local edge = (feed or h.feed)["FeedEdge" .. i]
            if edge.visibility == 3 then
                count = count + 1
                lowest = math.max(lowest or -9999, edge.translation.Y)
            end
        end
        return lowest, count
    end
    local function fill() for _ = 1, 6 do h.raise("Kill", 0, 2, 0); h.poll(0.1) end pass(h, 0.6) end
    h, game = match()
    fill()
    local lowest, count = lines()
    eq(lowest, 0); eq(count, 6)
    h.die(by(2, 0.3), { by(2, 0.3), by(jude, 0.7, 1) })
    pass(h, 0.6)
    lowest, count = lines()
    eq(lowest, -107, "clear of two parts"); eq(count, 4, "the lines that fit")
    pass(h, 8)
    fill()
    lowest, count = lines()
    eq(lowest, 0, "back in its place"); eq(count, 6)
    h.die(charlie)
    h.poll(0); h.poll(0.1)
    eq(lines(), 0, "one part, before and after its first layout")
    pass(h, 0.5)
    lowest, count = lines()
    eq(lowest, 0, "one part is clear of it"); eq(count, 6)
    -- The player's text size makes the panel taller.
    game.textSize = 1.6
    h.poll(0.1)
    pass(h, 0.5)
    eq(lines(), -57, "one part in large text")
    -- Lines that have come to rest go up as well.
    h, game = match()
    h.raise("Kill", 0, 2, 0)
    pass(h, 2)
    h.die(by(2, 0.3), { by(2, 0.3), by(jude, 0.7, 1) })
    pass(h, 0.6)
    lowest, count = lines()
    eq(lowest, -107, "a line at rest"); eq(count, 1)
    -- It glides, up and down.
    h, game = match()
    h.raise("Kill", 0, 2, 0)
    h.poll(0.1)
    pass(h, 0.6)
    local function glides(from, to, why)
        local last, between = from, 0
        for _ = 1, 12 do
            h.poll(0.03)
            local y = lines()
            if y ~= from and y ~= to then between = between + 1 end
            assert((y - last) * (to - from) >= 0, why .. ": one way")
            last = y
        end
        eq(last, to, why); assert(between >= 3, why .. ": in steps, not at once")
    end
    die(h, by(2, 0.3), { by(2, 0.3), by(jude, 0.7, 1) }, 2)
    pass(h, 0.6)
    eq(lines(), -107)
    h.raise("player_spawn", 1, -1, 0)
    pass(h, 1.2)
    game.newHud()
    glides(-107, 0, "down")
    -- Split screen: the game's panel is larger there, and each player's feed
    -- makes room for their own. Side by side it has the room already.
    for layout = 0, 1 do
        h, game = match(false, { split = true, layout = layout, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0,
            roster = { seats = seats } })
        game.textSize, h.guestGame.textSize = 1.6, 1.6
        fill()
        h.die(by(2, 0.3), { by(2, 0.3), by(jude, 0.7, 1) }, true)
        pass(h, 0.6)
        eq(lines(), 0, "the other player's feed stays")
        lowest, count = lines(h.guest)
        eq(lowest, layout == 0 and -266 or 0, "two parts, layout " .. layout)
        eq(count, layout == 0 and 2 or 6, "their lines, layout " .. layout)
        h.die(charlie)
        pass(h, 0.6)
        eq(lines(), layout == 0 and -57 or 0, "one part, layout " .. layout)
        pass(h, 8)
        eq(lines(), nil); eq(lines(h.guest), nil)
        fill()
        eq(lines(), 0, "down again"); eq(lines(h.guest), 0)
    end
    print("Multiplayer UI: the game's own death panel: names, joined PCs, its end, hidden HUD, split screen, the feed above it")
end

-- The map's name on the game's own line under the motion tracker
-- (Scripts/map_line.lua). A place the game names is the game's.
do
    local function match(ui)
        ui = ui or {}
        ui.native = true
        local h = runHUD("slayer", false, nil, nil, nil, ui)
        for _ = 1, 4 do h.poll() end
        return h, h.game
    end
    local h, game = match()
    eq(game.place(), "DANGER CANYON"); eq(game.placed, 1, "written once")
    local line = game.main.MotionTracker.LocationText
    eq(line.Justification, 1, "map title centered under motion tracker")
    line.text = "Hangar Floor 2"
    for _ = 1, 3 do h.poll() end
    eq(game.place(), "HANGAR FLOOR 2"); eq(game.placed, 1)
    eq(line.Justification, 2, "authored location has its original alignment")
    line.text = ""
    h.poll()
    eq(game.place(), "DANGER CANYON", "after that place")
    eq(line.Justification, 1)
    game.newHud()
    h.poll()
    eq(game.place(), "DANGER CANYON", "on a new HUD")
    eq(game.main.MotionTracker.LocationText.Justification, 1)
    -- The game's own missions keep the line to themselves.
    h.setWorld("World /Game/Levels/Halo1/Solo/A10/A10.A10")
    game.newHud()
    for _ = 1, 3 do h.poll() end
    eq(game.place(), "", "a stock mission")
    -- No title, a long one, a HUD that has gone, and split screen.
    h, game = match({ title = "" })
    eq(game.place(), "DCN")
    h, game = match({ title = "The Silent Cartographer" })
    eq(game.place(), "THE SILENT CARTOGRAPHER", "the game's line fits it")
    h, game = match({ title = "Sanctuary at Dusk, Big Teams" })
    eq(game.place(), "SANCTUARY AT DUSK, BIG TEAMS", "28 characters")
    h, game = match({ title = "Sanctuary at Dusk, Big Map Remix" })
    eq(game.place(), "SANCTUARY AT DUSK, BIG MAP…", "cut, and no space left before the dots")
    h, game = match({ title = string.rep("é", 40) })
    eq(game.place(), string.rep("é", 27) .. "…", "whole letters")
    game.leave()
    for _ = 1, 2 do h.poll() end
    eq(game.late, 0, "a HUD that has gone")
    h, game = match({ split = true, layout = 0, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0 })
    eq(game.place(), "DANGER CANYON"); eq(h.guestGame.place(), "DANGER CANYON")
    local places = { [0] = "Upper Floor", [1] = "the lift" }
    h, game = match({ split = true, layout = 0, names = { "Bravo", "Player 2" }, indices = { 0, -1 },
        localSeat = 0, location = function(code, user)
            if code == "DCN" then return places[user], true end
        end })
    eq(game.place(), "UPPER FLOOR")
    eq(h.guestGame.place(), "THE LIFT")
    eq(game.main.MotionTracker.LocationText.Justification, 2, "location keeps native justification")
    eq(game.placed, 1, "unchanged place written once")
    places[0] = "Lower Floor"
    places[1] = nil
    h.poll()
    eq(game.place(), "LOWER FLOOR")
    eq(h.guestGame.place(), "DANGER CANYON", "guest left the objective")
    game.main.MotionTracker.LocationText.text = "Native"
    places[0] = "Upper Floor"
    h.poll()
    eq(game.place(), "NATIVE", "the game still wins")
    game.main.MotionTracker.LocationText.text = ""
    h.poll()
    eq(game.place(), "UPPER FLOOR", "back to imported text")
    game.newHud()
    h.poll()
    eq(game.place(), "UPPER FLOOR", "new HUD after respawn")
    places[0] = nil
    h.poll()
    eq(game.place(), "DANGER CANYON", "no live place")
    print("Multiplayer UI: the map's name under the motion tracker")
end

-- Missing stock art keeps the old tinted symbol. A missing symbol as
-- well closes both image slots without losing text or the award.
for _, noGlyphs in ipairs({ false, true }) do
    local h = runHUD("slayer", nil, nil, nil, nil, { noMedals = true, noGlyphs = noGlyphs })
    h.incident("multikill_x2", 1, 0, 0)
    local slot = "FeedGlyph" .. assert(feedRow(h, "Bravo", "Double Kill"))
    eq(h.feed.CalloutTitle.text, "DOUBLE KILL")
    eq(h.feed.CalloutIconBox.visibility, noGlyphs and 1 or 3)
    eq(h.feed[slot .. "Box"].visibility, noGlyphs and 1 or 3)
    if not noGlyphs then
        for _, image in ipairs({ h.feed[slot], h.feed.CalloutIcon }) do
            assert(image.brush.path:find("T_MJHud_Medal", 1, true))
            eq(image.tint.G, h.feed.CalloutTitle.tint.SpecifiedColor.G)
        end
    end
    h.incident("round_over", -1, -1, 0)
    assert(h.written():find("multikill_x2=1", 1, true))
end

-- One rocket earns several tiers. The DLL returns the best one first.
-- Keep the other player's line and the spree, and credit every earned tier.
do
    local volley = runHUD("slayer")
    for _ = 1, 3 do volley.poll() end
    volley.burst({ { "multikill_x2", 1, 0, 0 }, { "multikill_x3", 1, 2, 0 },
        { "10_in_a_row", 1, 0, 0 }, { "multikill_x4", 1, 0, 0 }, { "multikill_x2", 2, 1, 0 } })
    assert(feedRow(volley, "Bravo", "Overkill") and feedRow(volley, "Bravo", "Killing Frenzy"))
    assert(not feedRow(volley, "Bravo", "Double Kill") and not feedRow(volley, "Bravo", "Triple Kill"),
        "one multikill line per player in a burst")
    assert(feedRow(volley, "Charlie", "Double Kill"))
    eq(volley.feed.CalloutTitle.text, "OVERKILL")
    local sent = volley.remote.sent[#volley.remote.sent]
    for rank = 2, 4 do assert(sent:find("multikill_x" .. rank .. ",1,", 1, true), sent) end
    for _ = 1, 2 do volley.poll() end
    eq(volley.feed.CalloutTitle.text, "KILLING FRENZY", "no backwards countdown after Overkill")
    volley.burst({ { "multikill_x2", 1, 2, 0 } })
    assert(feedRow(volley, "Bravo", "Double Kill"), "a new burst still appears")
    volley.incident("round_over", -1, -1, 0)
    local row = volley.written():match("\nplayer\tBravo\t[^\n]*\nmedals([^\n]+)")
    assert(row and row:find("multikill_x2=2") and row:find("multikill_x3=1") and row:find("multikill_x4=1")
        and row:find("10_in_a_row=1"), row)
end

-- CU5 Team Slayer, two PCs. The DLL settled a rocket's last medal
-- one 100 ms poll after the others. Reuse the visible line and banner.
do
    local split = runHUD("team_slayer")
    split.burst({ { "multikill_x2", 1, 0, 0 }, { "multikill_x3", 1, 2, 0 }, { "5_in_a_row", 1, 0, 0 } })
    eq(split.feed.CalloutTitle.text, "TRIPLE KILL")
    local row = assert(feedRow(split, "Bravo", "Triple Kill"))
    medalImage(split.feed.CalloutIcon, "Kills_TripleKill")
    medalImage(split.feed["FeedGlyph" .. row], "Kills_TripleKill")
    split.raise("multikill_x4", 1, 0, 0)
    split.poll(0.10)
    eq(feedRow(split, "Bravo", "Overkill"), row, "upgrade the existing medal line")
    assert(not feedRow(split, "Bravo", "Triple Kill"))
    eq(split.feed.CalloutTitle.text, "OVERKILL")
    split.raise("multikill_x2", 1, 2, 0)
    split.poll(0.1)
    medalImage(split.feed.CalloutIcon, "Kills_Overkill")
    medalImage(split.feed["FeedGlyph" .. row], "Kills_Overkill")
    split.poll(1.6)
    eq(split.feed.CalloutTitle.text, "KILLING SPREE")
    medalImage(split.feed.CalloutIcon, "Spree_KillingSpree")
    split.incident("round_over", -1, -1, 0)
    for rank = 2, 4 do assert(split.written():find("multikill_x" .. rank .. (rank == 2 and "=2" or "=1"))) end
end

-- The last rocket landed just before the poll. No 50 ms wait remains
-- when a terminal message freezes the two scoreboards in that same poll.
for _, ending in ipairs({ "round_over", "game_over" }) do
    local host = runHUD("slayer")
    for _ = 1, 4 do host.poll() end
    host.raise("Kill", 1, 0, 0)
    for rank = 2, 4 do host.raise("multikill_x" .. rank, 1, 0, 0) end
    host.raise("10_in_a_row", 1, 0, 0)
    host.raise(ending, -1, -1, 0)
    host.poll(0.002)
    local sent = host.remote.sent[#host.remote.sent]
    assert(sent:find("multikill_x4,1,0,0,0,", 1, true) and sent:find(";" .. ending .. ",%-1,%-1,0,0,$"), sent)
    local guest = runHUD("slayer", true)
    hear(guest, sent:gsub("^MJOLNIR ", ""))
    for _, game in ipairs({ host, guest }) do
        local row = game.written():match("\nplayer\tBravo\t[^\n]*\nmedals([^\n]+)")
        assert(row and row:find("10_in_a_row=1"), game.written())
        for rank = 2, 4 do assert(row:find("multikill_x" .. rank .. "=1"), row) end
    end
    host.poll(7.1)
    eq(#host.commands, 0, "allow CU5's queued spree after Overkill")
    host.poll(3)
    eq(#host.commands, 1, "still travel with the fireteam")
end

-- The results carry each player's medals to the post-game screen: a line
-- after the player's, most earned first, and none for a player without any.
medalHost.burst({ { "headshot_kill", 1, 2, 0 }, { "multikill_x2", 1, 2, 0 },
    { "Kill", 1, 2, 0, { damage = DT .. "Pistol" } } })
medalHost.burst({ { "headshot_kill", 1, 0, 0 }, { "Kill", 1, 0, 0, { damage = DT .. "Pistol" } } })
medalHost.incident("round_over", -1, -1, 0)
local medalResults = medalHost.written()
assert(medalResults:find("\nplayer\tBravo\t[^\n]*\nmedals\theadshot_kill=2\tmultikill_x2=1\trevenge_kill=1\tsniper_headshot_kill=1\n"),
    medalResults)
-- And the match over time: each player's score and kills at evenly spaced
-- moments, and how long it ran.
local series = medalResults:match("\nplayer\tBravo\t[^\n]*\nmedals[^\n]*\nseries\t([%d,]+)\n")
assert(series, medalResults)
local points = {}
for v in series:gmatch("%d+") do points[#points + 1] = tonumber(v) end
eq(#points, 48); eq(points[#points], 3, "the last point is the final score")
for i = 2, #points do assert(points[i] >= points[i - 1], "a score never falls here") end
assert(medalResults:find("\nkillsat\t[%d,]+\n"), medalResults)
assert(medalResults:find("\nclock\t%d+\n$"), medalResults)
assert(not medalResults:find("\nplayer\tAlpha\t[^\n]*\nmedals"), "no line for a player with none")
print("Multiplayer UI: medals from the DLL: hidden, shown, relayed, and in the results")

-- Teams on a fireteam client come from the host (#347, #349). A client's own
-- reads of Unreal's team component show what each player record asked for:
-- past the second player the slot number, so seat 2 reads Green there.
local function rosters(h)
    local out = {}
    for _, m in ipairs(h.remote.sent) do
        if m:find("MJOLNIR|teams|", 1, true) then out[#out + 1] = m end
    end
    return out
end
local teamHost = runHUD("team_slayer")
teamHost.teams[0] = "Red"; teamHost.teams[1] = "Blue"; teamHost.teams[2] = "Red"
for i = 0, 2 do teamHost.incident("player_spawn", i, -1, 0) end
for _ = 1, 4 do teamHost.poll() end
local sentRosters = #rosters(teamHost)
eq(rosters(teamHost)[sentRosters], "MJOLNIR MJOLNIR|teams|0R;1B;2R", "the host's team roster")
for _ = 1, 3 do teamHost.poll() end
eq(#rosters(teamHost), sentRosters, "not sent again while it holds")
teamHost.teams[2] = "Blue"; teamHost.incident("player_spawn", 2, -1, 0)
for _ = 1, 2 do teamHost.poll() end
eq(rosters(teamHost)[sentRosters + 1], "MJOLNIR MJOLNIR|teams|0R;1B;2B", "and again when a team changes")
local function boardHas(h, text)
    for i = 0, 18 do
        if h.board["Row" .. i].visibility == 3 and h.board["Name" .. i].text == text then return true end
    end
    return false
end
local seated = runHUD("team_slayer", true)
seated.teams[0] = "Red"; seated.teams[1] = "Blue"; seated.teams[2] = "Green"
for i = 0, 2 do seated.incident("player_spawn", i, -1, 0) end
seated.hold(true)
assert(boardHas(seated, "AWAITING ASSIGNMENT  /  1 PLAYER"), "the client's own read leaves seat 2 unassigned")
hear(seated, "MJOLNIR|teams|0R;1B;2R")
seated.hold(true)
assert(boardHas(seated, "RED TEAM  /  2 PLAYERS"), "the host's roster puts seat 2 on Red")
assert(not boardHas(seated, "AWAITING ASSIGNMENT  /  1 PLAYER"), "and nobody waits")
seated.incident("player_spawn", 2, -1, 0)
for _ = 1, 2 do seated.poll() end
assert(boardHas(seated, "RED TEAM  /  2 PLAYERS"), "a later read of the component does not undo it")
-- The host takes no roster, its own included.
hear(teamHost, "MJOLNIR|teams|0B;1B;2B")
teamHost.hold(true)
assert(boardHas(teamHost, "RED TEAM  /  1 PLAYER"), "the host keeps its own reads")
print("Multiplayer UI: a fireteam client takes each seat's team from the host")

-- An older UI container (no feed rows): the lines go to its six text lines,
-- newest at the bottom, and the respawn countdown is one line again.
local old = runHUD("slayer", false, nil, nil, nil, { textFeed = true })
old.incident("Kill", 2, 0, 0, { modifier = 1, damage = DT .. "SniperRifle" })
eq(old.feed.Line5.text, "Charlie  [Sniper Rifle]  Alpha")
old.incident("player_quit", 0, -1, 0)
-- The host holds a quit's line up to 3 s for word of why (Scripts/leave.lua).
eq(old.feed.Line5.text, "Charlie  [Sniper Rifle]  Alpha")
for _ = 1, 3 do old.poll() end
eq(old.feed.Line5.text, "Alpha left the game"); eq(old.feed.Line4.text, "Charlie  [Sniper Rifle]  Alpha")
old.incident("death", -1, 1, 0)
eq(old.feed.Respawn.text, "Respawning")
old.incident("respawn_tick", 1, -1, 0)
eq(old.feed.Respawn.text, "Respawn in 3")
do
    local es = runHUD("slayer", false, nil, nil, nil, { language = "es-419", textFeed = true })
    es.incident("Kill", 2, 0, 0, { damage = DT .. "SniperRifle" })
    eq(es.feed.Line5.text, "Charlie  [Rifle de francotirador]  Alpha")
    es.incident("Kill", 1, 2, 0, { damage = DT .. "FlameThrower" })
    eq(es.feed.Line5.text, "Bravo  [Lanzallamas]  Charlie")
    es.incident("Kill", 0, 1, 0, { damage = DT .. "CustomLaser" })
    eq(es.feed.Line5.text, "Alpha  [Custom Laser]  Bravo", "unknown map-specific weapon")
    es.incident("death", -1, 1, 0)
    eq(es.feed.Respawn.text, "Reapareciendo")
    es.incident("respawn_tick", 1, -1, 0)
    eq(es.feed.Respawn.text, "Reaparición en 3")
end
print("Multiplayer UI: an older UI container gets a text feed")

-- The medal callout's queue (Scripts/anim.lua), stepped as the frame does:
-- a medal that arrives late in the one showing (a Killing Spree 2.1 s into
-- a Triple Kill) cuts it short and comes up itself, and both end (#242: the
-- cut pushed the end back on every frame and the Triple Kill stayed).
do
    local Anim = dofile("mods/MJOLNIRHud/Scripts/anim.lua")
    local bars = Anim.new()
    Anim.bar(bars, "Left", 0, 1)
    Anim.value(bars, "Right", 0, 1)
    assert(not Anim.busy(bars, 1), "initial scores are settled")
    Anim.bar(bars, "Left", .4, 2)
    Anim.value(bars, "Right", 5, 2.01)
    assert(Anim.busy(bars, 2.4), "a shorter pop must not end the bar early")
    Anim.bar(bars, "Left", .4, 2.44)
    assert(not Anim.busy(bars, 2 + Anim.BAR), "unchanged scores do not extend the animation")
    Anim.value(bars, "Right", 6, 3)
    assert(Anim.busy(bars, 3) and not Anim.busy(bars, 3 + Anim.POP))
    local s = Anim.new()
    local shown, last = {}, nil
    for step = 0, 1500 do
        local t = 5 + step / 100
        if step == 0 then Anim.callout(s, { title = "TRIPLE KILL" }, t) end
        if step == 210 then Anim.callout(s, { title = "KILLING SPREE" }, t) end
        Anim.nextCall(s, t)
        local c = Anim.callPose(s, t)
        if c and c.title ~= last then shown[#shown + 1] = { c.title, t } end
        last = c and c.title
    end
    eq(#shown, 2)
    eq(shown[2][1], "KILLING SPREE")
    assert(shown[2][2] <= 5 + Anim.CALL_HOLD + Anim.CALL_OUT + 0.01, "the spree waits no longer than the hold")
    eq(s.call, nil)
    eq(#s.calls, 0)
    -- A medal early in the one showing still cuts it to the quick time.
    s = Anim.new()
    Anim.callout(s, { title = "DOUBLE KILL" }, 0)
    Anim.callout(s, { title = "TRIPLE KILL" }, 0.2)
    assert(math.abs(s.call.endAt - (Anim.CALL_QUICK + Anim.CALL_OUT)) < 1e-9, "cut to the quick time")
end
print("Multiplayer UI: a medal late in a callout cuts it short, and both end")

-- The feed's model on its own: poses are a function of the time.
local Rows = dofile("mods/MJOLNIRHud/Scripts/feed.lua")
local state = Rows.new()
local a = Rows.push(state, { lead = "A" }, 10)
local x, y, alpha = Rows.pose(a, 10)
eq(alpha, 0); eq(x, -44); eq(y, 0)
x, y, alpha = Rows.pose(a, 10 + Rows.ENTER)
eq(alpha, 1); eq(x, 0)
local b = Rows.push(state, { lead = "B" }, 11)
eq(a.slot, 1); eq(b.slot, 0)
_, y = Rows.pose(a, 11); eq(y, 0)                        -- it starts where it was
_, y = Rows.pose(a, 11 + Rows.MOVE); eq(y, -Rows.STEP)   -- and rises a row
assert(Rows.busy(state, 11.1))
Rows.step(state, 10 + Rows.HOLD + Rows.EXIT)
eq(#state.entries, 1); eq(b.slot, 0)
state.hide, b.fresh = {}, false -- as Rows.draw leaves them
assert(not Rows.busy(state, 13))
-- The whole feed raised, eased from where it is; the lines past the room it
-- has left leave, one stays whatever the height.
do
    local up, drawn, bindings = Rows.new(), {}, 0
    local w = setmetatable({}, { __index = function(t, k)
        local part = setmetatable({}, { __index = function(_, name)
            if name == "IsValid" then return function() return true end end
            if name == "GetAddress" then return function() return k end end
            if name == "SetRenderTranslation" then
                bindings = bindings + 1
                return function(_, v) drawn[k] = v.Y end
            end
            return function() end
        end })
        rawset(t, k, part)
        return part
    end })
    local icons = { medalPath = function() end, glyph = function() end }
    for i = 1, 6 do Rows.push(up, {}, 20 + i / 100) end
    local newest = "FeedEdge" .. up.entries[6].row
    local function at(t) Rows.draw(up, w, t, icons) return drawn[newest] end
    eq(at(21), 0)
    local still = Rows.new()
    Rows.push(still, {}, 20).fresh = nil
    assert(not Rows.busy(still, 21), "at rest")
    Rows.lift(still, 107, 21)
    assert(Rows.busy(still, 21.1) and not Rows.busy(still, 21.5), "on its way, and there")
    Rows.lift(up, 107, 21)
    eq(at(21), 0, "from where it is")
    local half = at(21 + Rows.MOVE / 2)
    assert(half < 0 and half > -107, "moving")
    eq(at(21 + Rows.MOVE), -107)
    Rows.lift(up, 107, 21.5) -- the same height again is nothing new
    eq(at(21.5), -107)
    eq(#up.entries, 4, "the lines that fit")
    Rows.push(up, {}, 21.6)
    eq(at(21.6 + Rows.MOVE), -107 - Rows.STEP, "a new line under them")
    at(22)
    eq(#up.entries, 4)
    Rows.lift(up, 999, 22)
    at(22.5)
    eq(#up.entries, 1, "one line stays")
    local large = Rows.new() -- split screen
    large.scale = 1.4
    for i = 1, 6 do Rows.push(large, {}, 20 + i / 100) end
    Rows.lift(large, 266, 21)
    Rows.step(large, 22)
    eq(#large.entries, 2, "fewer of the larger lines")
    Rows.lift(up, 0, 22.5)
    newest = "FeedEdge" .. up.entries[1].row
    eq(at(22.5 + Rows.MOVE), 0, "back")
    for i = 1, 6 do Rows.push(up, {}, 23 + i / 100) end
    at(23.5)
    eq(#up.entries, 6, "room for six again")
    eq(bindings, Rows.ROWS, "each pooled row binds its translation setter once, including reuse")
    local fresh, updates = Rows.new(), {}
    local row = Rows.push(fresh, {}, 30).row
    local edge = "FeedEdge" .. row
    drawn[edge] = nil
    Rows.bindWidgets = function(root, fill)
        assert(root == edge and fill == "FeedRow" .. row)
        return 14
    end
    Rows.moveWidgets = function(...)
        updates[#updates + 1] = table.pack(...)
        if #updates == 1 then return true end
    end
    Rows.draw(fresh, w, 30, icons)
    Rows.draw(fresh, w, 30, icons)
    eq(#updates, 1, "unchanged feed pose sends no updates")
    eq(updates[1].n, 8); eq(updates[1][1], 14)
    eq(updates[1][2], -44); eq(updates[1][3], 0); eq(updates[1][4], 0)
    for i = 5, 8 do eq(type(updates[1][i]), "number") end
    eq(drawn[edge], nil, "a native write needs no Lua setter")
    eq(bindings, Rows.ROWS, "a native row skips all Lua setter lookups")
    Rows.draw(fresh, w, 30.1, icons)
    eq(drawn[edge], updates[2][3], "a retired row falls back in the same frame")
    Rows.draw(fresh, w, 30.2, icons)
    eq(#updates, 2, "do not reuse a retired row handle")
    eq(bindings, Rows.ROWS + 1, "bind Lua setters once on retirement")
    Rows.bindWidgets, Rows.moveWidgets = nil, nil
end
local Icons = dofile("mods/MJOLNIRHud/Scripts/hudicons.lua")
eq(Icons.forKill(DT .. "PlasmaGrenade", 4).mod, "Stuck")
eq(Icons.forKill(DT .. "Ghost", 3).mod, "Splatter")
eq(Icons.forKill(DT .. "WarthogDriver", 3).glyph, "Splatter"); eq(Icons.forKill(DT .. "WarthogDriver", 3).mod, nil)
eq(Icons.forKill(DT .. "MagnumPistol", 2).glyph, "Assassination")
eq(Icons.forKill(DT .. "Invalid", nil).glyph, "Skull")
print("Multiplayer UI: the feed's model and icon choices")

-- Check the installed texture paths against both independent inventories.
-- The columns up to the texture contain only identifiers and flag names.
do
    local textures, keys, ff = {}, {}, {}
    local catalogue = FakeMedals.catalogue()
    for line in io.lines("hub/public/firefight/cu5/hud-lookup.csv") do
        local key, asset = line:match("^medal,([%w_]+),[^,]*,([%w_]+)")
        if key then textures[key] = asset end
    end
    for line in io.lines("docs/re/medals.md") do
        local name, key = line:match("| `([%w_]+)` | `([%w_]+)`")
        if catalogue[name] then keys[name] = key end
    end
    for line in io.lines("hub/public/firefight/cu5/incidents.csv") do
        local name, key, asset = line:match("^[^,]+,%d+,([%w_]+),%d+,[^,]*,[^,]*,[^,]*,([%w_]+),([%w_]+),")
        if name then
            eq(keys[name] or key, key, name)
            eq(textures[key], asset, name)
            keys[name], ff[name] = key, true
        end
    end
    for name in pairs(catalogue) do assert(keys[name], "missing medal key: " .. name) end
    -- What the VIP incident names is in no table; the medal's own row is.
    eq(keys.vip_kill, "medal_vip_player_kill_vip"); eq(textures[keys.vip_kill], nil)
    keys.vip_kill = "vip_player_kill_vip"
    local m = runHUD("slayer")
    local icons, fallbacks, firefight, paths = 0, 0, 0, {}
    for name, key in pairs(keys) do
        local path, asset = Icons.medalPath(name), textures[key]
        m.hooks.mjolnir_medal_demo(nil, { name })
        m.poll(0.1)
        eq(m.feed.Callout.visibility, 3, name)
        if catalogue[name] then eq(m.feed.CalloutTitle.text, string.upper(catalogue[name].title)) end
        if not asset or asset == "T_Medals_Undefined" then
            assert(name == "inf_last_man" or name == "infection_survive")
            eq(path, nil, name); eq(Icons.medalRow(name), nil, name)
            assert(m.feed.CalloutIcon.brush.path:find("T_MJHud_" .. catalogue[name].glyph, 1, true))
            fallbacks = fallbacks + 1
        else
            eq(path, "/Game/UI/Hud/Medals/Textures/" .. asset, name); eq(Icons.medalRow(name), key, name)
            medalImage(m.feed.CalloutIcon, asset:sub(10))
            if ff[name] then firefight = firefight + 1 end
            if not paths[path] then paths[path] = true end
            icons = icons + 1
        end
        m.poll(2.6)
    end
    local unique = 0
    for _ in pairs(paths) do unique = unique + 1 end
    eq(icons, 110); eq(unique, 101); eq(fallbacks, 2); eq(firefight, 77)
    eq(Icons.medalPath("/Game/Unrelated"), nil); eq(Icons.medalRow("kill"), nil)
    m.hooks.mjolnir_medal_demo(nil, { "/Game/Unrelated" })
    m.poll(0.1)
    assert(m.feed.Callout.visibility ~= 3)
    m.hooks.mjolnir_medal_demo()
    m.poll(0.1)
    medalImage(m.feed.CalloutIcon, "Kills_Overkill")
    assert(feedHas(m, "You", "Overkill"))
    m.incident("round_over", -1, -1)
    assert(not m.written():find("multikill_x", 1, true), "preview does not count")
    for _, msg in ipairs(m.remote.sent) do assert(not msg:find("multikill_x", 1, true)) end
    print("Multiplayer UI: 112 medal previews including all 77 Firefight mappings and two fallbacks")
end

-- A reclaimed object must be loaded again. When the stock brush fails,
-- reuse the original tint and symbol, then clear the tint on the next medal.
do
    local m = runHUD("slayer")
    m.hooks.mjolnir_feed_demo()
    m.poll(1.1)
    local image = m.feed.CalloutIcon
    medalImage(image, "Kills_DoubleKill")
    local first = image.brush
    local small = m.feed["FeedGlyph" .. assert(feedRow(m, "Bravo", "Double Kill"))]
    eq(first, small.brush, "one cached texture for both sizes")
    first.IsValid = function() return false end
    m.poll(15)
    m.poll(3)
    m.hooks.mjolnir_medal_demo(nil, { "multikill_x2" })
    m.poll(0.1)
    medalImage(image, "Kills_DoubleKill")
    assert(first ~= image.brush)
    local setter = image.SetBrushFromTexture
    image.SetBrushFromTexture = function(self, tex)
        if tex.path:find("T_Medals_", 1, true) then error("brush unavailable") end
        setter(self, tex)
    end
    m.poll(3)
    m.hooks.mjolnir_medal_demo(nil, { "5_in_a_row" })
    m.poll(0.1)
    eq(m.feed.CalloutTitle.text, "KILLING SPREE")
    assert(image.brush.path:find("T_MJHud_Spree", 1, true))
    eq(image.tint.G, m.feed.CalloutTitle.tint.SpecifiedColor.G)
    m.poll(3)
    image.SetBrushFromTexture = setter
    m.hooks.mjolnir_medal_demo(nil, { "hero" })
    m.poll(0.1)
    medalImage(image, "Style_Hero")
end

-- Cold medal requests can finish out of order as the same title and
-- feed row move from Double to Triple. Never flash a stale badge.
do
    local ui = { noMedals = true, stream = {} }
    local m = runHUD("slayer", nil, nil, nil, nil, ui)
    m.raise("multikill_x2", 1, 0, 0)
    m.poll(0.1)
    local row = "FeedGlyph" .. assert(feedRow(m, "Bravo", "Double Kill"))
    local f = m.feed
    eq(#ui.stream, 2)
    eq(f.CalloutIconBox.visibility, 1); eq(f[row .. "Box"].visibility, 1)
    m.raise("multikill_x3", 1, 0, 0)
    m.poll(0.1)
    eq(f.CalloutTitle.text, "TRIPLE KILL")
    eq(#ui.stream, 4)
    local function finish(i, name)
        local request = ui.stream[i]
        assert(request.path:find("T_Medals_Kills_" .. name, 1, true))
        local texture = { path = request.path, IsValid = function() return true end,
            GetFullName = function() return "Texture2D " .. request.path end }
        request.image.Brush.ResourceObject, request.image.brush = texture, texture
    end
    finish(1, "DoubleKill"); finish(2, "DoubleKill")
    m.poll(0.1)
    eq(f.CalloutIconBox.visibility, 1); eq(f[row .. "Box"].visibility, 1)
    finish(3, "TripleKill"); finish(4, "TripleKill")
    m.poll(0.1)
    eq(f.CalloutIconBox.visibility, 3); eq(f[row .. "Box"].visibility, 3)
    medalImage(f.CalloutIcon, "Kills_TripleKill"); medalImage(f[row], "Kills_TripleKill")
    m.poll(4)
    m.hooks.mjolnir_medal_demo(nil, { "hero" })
    m.poll(0.1)
    eq(f.CalloutIconBox.visibility, 1)
    m.poll(0.7)
    eq(f.CalloutTitle.text, "HERO"); eq(f.CalloutIconBox.visibility, 3)
    assert(f.CalloutIcon.brush.path:find("T_MJHud_", 1, true))
    assert(not ui.blockedMedal, "a cold medal must not block the game thread")
end

-- A fireteam client shows the same standings and writes its own results,
-- but only the host travels.
local member = runHUD("ctf", true)
member.teams[0] = "Red"; member.teams[1] = "Blue"
member.incident("player_spawn", 0, -1, 0); member.incident("player_spawn", 1, -1, 0)
member.incident("flag_scored", 1, -1, 0)
member.incident("game_over", -1, -1, 0)
eq(member.board.Title.text, "BLUE TEAM WINS")
eq(member.shared["MJOLNIR.postgame"], member.written():match("^[^\n]+"), "client marks its local report")
do
    local host = runHUD("slayer")
    for _ = 1, 4 do host.poll() end
    host.burst({ { "Kill", 2, 0, 0 }, { "game_over", -1, -1, 0 } })
    local last = host.remote.sent[#host.remote.sent]
    assert(last:find("kill,2,0,0,0,;game_over,-1,-1,0,0,", 1, true), last)
    eq(#host.commands, 0, "give the guest a poll before travelling")
    host.poll()
    eq(#host.commands, 0, "do not cut off CU5's 1.25 second Game Over line")
    for _ = 1, 5 do host.poll(1) end
    eq(#host.commands, 0, "nor the guest's podium")
    host.poll(0.4)
    eq(#host.commands, 1, "still travel before the game's own return, 8 s after its end and not after our poll")
    local guest = runHUD("slayer", true)
    hear(guest, last:gsub("^MJOLNIR ", ""))
    assert(guest.written():find("CHARLIE WINS", 1, true))
    local first = guest.written()
    guest.incident("game_over", -1, -1, 0)
    eq(guest.written(), first, "native duplicate cannot rewrite the result")

    local menu = "World /Game/Levels/UI/Frontend/Frontend.Frontend"
    for _, ending in ipairs({ false, true }) do
        local late = runHUD("slayer", true)
        late.raise("Kill", 2, 0, 0)
        if ending then late.raise("game_over", -1, -1, 0) end
        late.setWorld(menu)
        late.poll()
        if ending then
            assert(late.written():find("CHARLIE WINS", 1, true), "saved the last kill on travel")
            eq(late.shared["MJOLNIR.postgame"], late.written():match("^[^\n]+"))
        else
            eq(late.written(), "", "ordinary departure is not a result")
            eq(late.shared["MJOLNIR.postgame"], "")
        end
        eq(#late.commands, 0)
    end
    local failed = runHUD("slayer", false, nil, nil, nil, { writeFailed = true })
    failed.incident("round_over", -1, -1, 0)
    eq(failed.shared["MJOLNIR.postgame"], "", "a failed save cannot claim the stock report")
    local forge = runHUD("forge")
    forge.incident("round_over", -1, -1, 0)
    eq(forge.shared["MJOLNIR.postgame"], "", "Forge has no competitive report")
end
assert(member.written():find("\nteam\tBlue\t1\n"))
for _ = 1, 10 do member.poll() end
eq(#member.commands, 0)

-- The match log (docs/match_stats.md). A private match is recorded and
-- thrown away: the final standings above left nothing queued.
assert(not ffa.file("^match_outbox%.txt$"), "a private match was queued")
assert(not ffa.file("^match_current%.txt$"), "a finished match is still current")

-- A public host's match: every incident in order, with where the cause's and
-- the effect's bipeds stood, queued for MJOLNIRLobby when it ends.
local pub = runHUD("slayer", false, nil, "lobby-1")
local current = pub.file("^match_current%.txt$")
assert(current and current:match("^%x+$"), "no match being recorded")
pub.incident("player_spawn", 0, -1, 0)
pub.incident("Kill", 2, 0, 0)
pub.incident("assist", 1, 0, 0)
pub.incident("respawn_tick", 0, -1, 0) -- the countdown is not kept
pub.incident("round_over", -1, -1, 0)
eq(pub.board.Title.text, "CHARLIE WINS") -- the HUD's own end is untouched
local outbox = pub.file("^match_outbox%.txt$")
local id = outbox and outbox:match("^match (%x+)\n$")
assert(id and #id == 32, "outbox: " .. tostring(outbox))
eq(id, current)
local record = pub.file("^match_" .. id .. "%.json$")
assert(record, "no record for " .. id)
for _, want in ipairs({
    '"host_match_id":"' .. id .. '"', '"lobby_id":"lobby-1"', '"map_code":"DCN"', '"game_type":"slayer"',
    '"team_game":false', '"score_to_win":25', '"started_at":1000', '"end_reason":"round_over"',
    '"host_index":1',
    '{"t_ms":0,"type":"player_spawn","cause":0,"effect":-1,"value":0,"cause_pos":[0.0,1.0,2.0]}',
    '"type":"kill","cause":2,"effect":0,"value":0,"cause_pos":[200.0,1.0,2.0],"effect_pos":[0.0,1.0,2.0]}',
    '"type":"round_over","cause":-1,"effect":-1,"value":0}',
    '"type":"assist","cause":1,"effect":0',
    '{"index":1,"name":"Bravo","team":null,"score":0,"kills":0,"assists":1,"deaths":0',
    '{"index":2,"name":"Charlie","team":null,"score":1,"kills":1,"assists":0,"deaths":0,"suicides":0,"captures":0,"left":false}',
}) do
    assert(record:find(want, 1, true), "record lacks " .. want .. "\n" .. record)
end
assert(not record:find("respawn_tick", 1, true), "the respawn countdown was recorded")
assert(not pub.file("^match_current%.txt$"), "a finished match is still current")

-- The host answers a client's question with the client's own seat, and says
-- nothing while the asker's index is not yet its own: a joiner reads index 0
-- (the host's) for a moment after the host seats it.
local host = runHUD("slayer", false, nil, "lobby-1")
local hostId = host.file("^match_current%.txt$")
local function ask(index, name)
    local sent = {}
    local asker = { IsValid = function() return true end,
        ClientMessage = function(_, msg, kind) sent[#sent + 1] = kind .. " " .. msg end,
        PlayerState = { BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = index },
            GetPlayerName = function() return { ToString = function() return name end } end } }
    host.hooks["/Script/Engine.PlayerController:ServerExecRPC"](
        { get = function() return asker end },
        { get = function() return { ToString = function() return "MJOLNIR|matchid" end } end })
    return sent
end
eq(#ask(0, "Charlie"), 0)     -- not yet seated: index 0 is someone else's
eq(#ask(1, "Bravo"), 0)       -- the host's own seat (LOCAL_PLAYER) is never handed out
eq(#ask(2, "Somebody"), 0)    -- a seat recorded under another name
eq(ask(2, "Charlie")[1], "MJOLNIR MJOLNIR|match|" .. hostId .. "|1|2|Charlie")

-- Why a player left (Scripts/leave.lua). On the host: a seat's hello, then
-- its notice or none, names the quit's line and goes to every client.
do
    local function from(index, name)
        return { IsValid = function() return true end, ClientMessage = function() end,
            PlayerState = { BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = index },
                GetPlayerName = function() return { ToString = function() return name end } end } }
    end
    local function rpc(h, pc, text)
        h.hooks["/Script/Engine.PlayerController:ServerExecRPC"](
            { get = function() return pc end },
            { get = function() return { ToString = function() return text end } end })
    end
    --- The host told its client this, in any order with the relayed quit.
    local function told(h, text)
        for _, m in ipairs(h.remote.sent) do if m == "MJOLNIR " .. text then return true end end
        return false
    end

    local lost = runHUD("slayer")
    for _ = 1, 3 do lost.poll() end -- the host finds its fireteam a few seconds in
    rpc(lost, from(2, "Charlie"), "MJOLNIR|leaves")
    lost.incident("player_quit", 2, -1, 0)
    assert(not feedHas(lost, "Charlie"), "the line waits for a notice")
    for _ = 1, 3 do lost.poll() end
    assert(feedHas(lost, "Charlie", "lost connection"), "no notice from a HUD that sends them")
    assert(told(lost, "MJOLNIR|left|2|lost"), "the host tells its clients")

    local left = runHUD("slayer")
    for _ = 1, 3 do left.poll() end
    rpc(left, from(2, "Charlie"), "MJOLNIR|leaves")
    rpc(left, from(2, "Charlie"), "MJOLNIR|leaving")
    left.incident("player_quit", 2, -1, 0)
    assert(feedHas(left, "Charlie", "left the game"), "a notice names the quit at once")
    assert(told(left, "MJOLNIR|left|2|left"), "and why")

    local kicked = runHUD("slayer")
    for _ = 1, 3 do kicked.poll() end
    rpc(kicked, from(2, "Charlie"), "MJOLNIR|leaves")
    rpc(kicked, from(2, "Charlie"), "MJOLNIR|leaving|kicked")
    kicked.incident("player_quit", 2, -1, 0)
    local row = feedRow(kicked, "Charlie", "was kicked")
    assert(row, "the kick's line")
    assert(kicked.feed["FeedGlyph" .. row].brush.path:find("T_MJHud_Kicked", 1, true), "with the kick's glyph")

    local unsettled = runHUD("slayer")
    for _ = 1, 3 do unsettled.poll() end
    rpc(unsettled, from(0, "Charlie"), "MJOLNIR|leaves") -- a joiner reads index 0 for a moment
    unsettled.incident("player_quit", 2, -1, 0)
    for _ = 1, 3 do unsettled.poll() end
    assert(feedHas(unsettled, "Charlie", "left the game"), "a hello from an unsettled seat counts for nothing")

    local after = runHUD("slayer")
    for _ = 1, 3 do after.poll() end
    rpc(after, from(2, "Charlie"), "MJOLNIR|leaves")
    after.incident("round_over", -1, -1, 0)
    after.incident("player_quit", 2, -1, 0)
    -- (No incident is handled once the match is over: the standings are final.)
    for _ = 1, 3 do after.poll() end
    assert(not told(after, "MJOLNIR|left|2|lost"), "and no lost connection for the post-game screen")
end

-- A client: the host's word names a line it holds, up to 6 s; it tells the
-- host as it leaves, naming a kick the host sent it.
do
    local function hearIt(h, text)
        h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
            { get = function() return { ToString = function() return text end } end },
            { get = function() return { ToString = function() return "MJOLNIR" end } end })
        h.poll()
    end
    local c = runHUD("slayer", true)
    hearIt(c, "MJOLNIR|feed|player_quit,2,-1,0,0,")
    assert(not feedHas(c, "Charlie"), "held for the host's word")
    hearIt(c, "MJOLNIR|left|2|lost")
    assert(feedHas(c, "Charlie", "lost connection"), "the host's word")
    hearIt(c, "MJOLNIR|feed|player_quit,0,-1,0,0,")
    for _ = 1, 4 do c.poll() end
    assert(not feedHas(c, "Alpha"), "still waiting")
    c.poll(); c.poll() -- 6.6 s after the quit
    assert(feedHas(c, "Alpha", "left the game"), "no word: the plain line")

    local leaver = runHUD("slayer", true)
    leaver.hooks["/Script/BlamEngine.BlamCampaignFlowGameSubsystem:EndCampaign"]()
    eq(leaver.asked[#leaver.asked], "MJOLNIR|leaving")
    hearIt(leaver, "MJOLNIR|kick|You were banned by the host.|")
    leaver.hooks["/Script/BlamEngine.BlamCampaignFlowGameSubsystem:LeaveGame"]()
    eq(leaver.asked[#leaver.asked], "MJOLNIR|leaving|banned")
    for _, version in ipairs({ "BlamGameFlowSubsystem", "BlamCampaignFlowGameSubsystem" }) do
        local current = runHUD("slayer", true, nil, nil, nil, { flow = version })
        local path = "/Script/BlamEngine." .. version
        local host = runHUD("slayer", false, nil, nil, nil, { flow = version })
        eq(host.hooks[path .. ":LeaveGame"], nil, "host does not send itself leave notices")
        current.hooks[path .. (version == "BlamGameFlowSubsystem" and ":EndGame" or ":EndCampaign")]()
        eq(current.asked[#current.asked], "MJOLNIR|leaving", "live quit hook " .. version)
        assert(current.hooks[path .. ":LeaveGame"])
        local other = version == "BlamGameFlowSubsystem" and "BlamCampaignFlowGameSubsystem" or "BlamGameFlowSubsystem"
        eq(current.hooks["/Script/BlamEngine." .. other .. ":LeaveGame"], nil, "skip missing hook")
    end
end

-- The host answers a client's question for the match id with nothing to
-- send while it records nothing; a client asks until it is told, then claims
-- the seat the host named, once.
local guest = runHUD("slayer", true)
for _ = 1, 3 do guest.poll() end
eq(guest.asked[1], "MJOLNIR|matchid")
local hexId = string.rep("ab", 16)
local function tell(text)
    guest.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
        { get = function() return { ToString = function() return text end } end },
        { get = function() return { ToString = function() return "MJOLNIR" end } end })
    guest.poll()
end
tell("MJOLNIR|match|" .. hexId .. "|0|1|Bravo") -- private: nothing to claim yet
assert(not guest.file("^claim_"), "claimed a seat in a private match")
tell("MJOLNIR|match|" .. hexId .. "|1|1|Bravo")
local claim, claimName = guest.file("^claim_")
eq(claimName, "claim_" .. hexId .. ".json")
eq(claim, '{"host_match_id":"' .. hexId .. '","player_index":1,"name":"Bravo"}')
eq(guest.file("^match_outbox%.txt$"), "claim " .. hexId .. "\n")
local askedBefore = #guest.asked
tell("MJOLNIR|match|" .. hexId .. "|1|1|Bravo")
for _ = 1, 20 do guest.poll() end
eq(guest.file("^match_outbox%.txt$"), "claim " .. hexId .. "\n") -- once
eq(#guest.asked, askedBefore + 1) -- no more questions, only the hello (Scripts/leave.lua)
eq(guest.asked[#guest.asked], "MJOLNIR|leaves")
print("Multiplayer UI: the match log records public matches with positions and claims seats")

-- A player who dropped out and came back: their own HUD starts from nothing,
-- asks, and has the host's standings on the board and in the results
-- (Scripts/standings.lua). They came back into the seat of another who had
-- left, and their player state still names their old one (2026-12-23).
do
    local function rosterOf(own, ...)
        local seats = {}
        for _, i in ipairs({ ... }) do seats[i] = { index = i, here = i == own, user = i == own and 0 or -1, alive = true } end
        return { tick = 1, count = select("#", ...), seats = seats }
    end
    local function hear(h, text)
        h.hooks["/Script/Engine.PlayerController:ClientMessage"](nil,
            { get = function() return { ToString = function() return text end } end },
            { get = function() return { ToString = function() return "MJOLNIR" end } end })
    end
    local function ask(h, text)
        h.hooks["/Script/Engine.PlayerController:ServerExecRPC"]({ get = function() return h.remote end },
            { get = function() return { ToString = function() return text end } end })
    end
    do
        -- A new player asks before the host's next roster refresh. An older
        -- reply in flight belongs to the previous owner of the same seat.
        local host = { names = { "Alpha", "Bravo", "Charlie" }, ids = { 261, 262, 263 },
            localSeat = 0, roster = rosterOf(0, 0, 1, 2) }
        local h = runHUD("slayer", false, nil, nil, nil, host)
        for _ = 1, 8 do h.incident("Kill", 2, 1, 0) end
        local function reply()
            local count, lines = #h.remote.sent, {}
            ask(h, "MJOLNIR|standings?|2")
            for i = count + 1, #h.remote.sent do
                local msg = h.remote.sent[i]:match("^MJOLNIR (MJOLNIR|s[et]a.*)$")
                if msg then lines[#lines + 1] = msg end
            end
            assert(#lines >= 4, "expected a full reply")
            return lines
        end
        local stale = reply()
        h.incident("player_quit", 2, -1, 0)
        h.poll(3)
        local sent = #h.remote.sent
        ask(h, "MJOLNIR|standings?|2")
        eq(#h.remote.sent, sent, "no scores while the requested seat still belongs to the leaver")
        h.incident("player_rejoined", 2, -1, 0)
        host.names[3], host.ids[3] = "Delta", 272
        local current = reply()
        local g = runHUD("slayer", true, nil, nil, nil, { names = host.names, ids = host.ids,
            localSeat = 2, roster = rosterOf(2, 0, 1, 2) })
        for _, message in ipairs(stale) do hear(g, message) end
        g.poll()
        eq(g.feed.ScoreLeftValue.text, "0", "old snapshot cannot give a newcomer eight kills")
        g.poll(3)
        eq(#g.standingsAsked, 2, "retry after refusing the stale set")
        for _, message in ipairs(current) do hear(g, message) end
        g.poll()
        g.poll(4)
        eq(#g.standingsAsked, 2, "the fresh reply settles the handoff")
        hear(g, "MJOLNIR|feed|round_over,-1,-1,0,0,")
        g.poll()
        h.incident("round_over", -1, -1, 0)
        for _, out in ipairs({ h.written(), g.written() }) do
            assert(out:find("player\tDelta\t0\t0\t0", 1, true), out)
            assert(not out:match("player\tDelta\t.-\nkillsat\t[^\n]*[1-9]"), out)
        end
    end
    -- Alpha 0 (the host), Bravo 1, Charlie 2, Delta 3.
    local hostUi = { names = { "Alpha", "Bravo", "Charlie", "Delta" }, indices = { 0, 1, 2, 3 }, localSeat = 0,
        roster = rosterOf(0, 0, 1, 2, 3) }
    local h = runHUD("slayer", false, nil, nil, nil, hostUi)
    for _ = 1, 4 do h.poll() end
    h.incident("Kill", 1, 0, 0); h.incident("death", 1, 0, 0)
    h.poll(3)
    h.incident("Kill", 1, 2, 0); h.incident("Kill", 3, 2, 0)
    -- Charlie and Delta drop; Charlie comes back into Delta's seat.
    h.incident("player_quit", 2, -1, 0); h.incident("player_quit", 3, -1, 0)
    table.remove(hostUi.names) -- the harness reads this same list
    h.poll(4)
    h.incident("player_rejoined", 3, -1, 0)
    for _ = 1, 3 do h.poll() end
    local guestUi = { names = { "Alpha", "Bravo", "Charlie" }, indices = { 0, 1, 2 }, localSeat = 2, roster = rosterOf(3, 0, 1, 2, 3) }
    local g = runHUD("slayer", true, nil, nil, nil, guestUi)
    eq(g.standingsAsked[1], "MJOLNIR|standings?|3")
    local from = #h.remote.sent
    ask(h, g.standingsAsked[1])
    local answered = 0
    for i = from + 1, #h.remote.sent do
        local text = h.remote.sent[i]:match("^MJOLNIR (MJOLNIR|s[et]a.*)$") -- seats, standings
        if text then answered = answered + 1; hear(g, text) end
    end
    assert(answered >= 4, "the host answers")
    h.poll()
    assert(h.remote.sent[#h.remote.sent]:find("MJOLNIR|seats|263=3", 1, true), "and tells every client the seat")
    local asks = #g.standingsAsked
    for _ = 1, 10 do g.poll() end
    eq(#g.standingsAsked, asks) -- answered: no more asks
    -- One more kill, from the feed; then the end, on both.
    hear(g, "MJOLNIR|feed|kill,3,1,0,0,;round_over,-1,-1,0,0,"); g.poll()
    h.incident("Kill", 3, 1, 0); h.incident("round_over", -1, -1, 0)
    for who, out in pairs({ host = h.written(), guest = g.written() }) do
        assert(out:find("player\tBravo\t2\t2\t", 1, true), who .. ": Bravo's kills from before\n" .. out)
        assert(out:find("player\tCharlie\t1\t1\t", 1, true), who .. ": Charlie is named in the new seat\n" .. out)
        assert(not out:find("Player %d"), who .. ": a seat without a name\n" .. out)
    end
    assert(g.written():find("player\tCharlie\t1\t1\t0\t-\t1", 1, true), "and is the guest's own row\n" .. g.written())
    print("Multiplayer UI: a returning player gets the match so far, in the right seat and by name")
end

-- Winners: a shared lead, or nobody scoring, is a draw.
local function match(mode, players, teams)
    return { mode = model.modes[mode], players = players, teams = teams or { [0] = 0, [1] = 0 }, teamKills = {},
        variant = mode }
end
eq(model.winner(match("slayer", { player(0, nil, 3), player(1, nil, 3) })), "DRAW")
eq(model.winner(match("slayer", { player(0, nil, 0) })), "DRAW")
eq(model.winner(match("ctf", {}, { [0] = 2, [1] = 2 })), "DRAW")
eq(model.winner(match("ctf", {}, { [0] = 3, [1] = 1 })), "RED TEAM WINS")
print("Multiplayer UI: grouping, full rosters, CTF, Team Slayer, delayed teams, switching, quitting, FFA, live score strip, final standings and results passed")

-- The score to win comes from the variant the simulation loads, not a
-- built-in number (fixtures written by `mjolnir megalo write`).
local Variant = dofile("mods/MJOLNIRHud/Scripts/variant.lua")
local function bytes(path)
    local f = assert(io.open(path, "rb"))
    local data = f:read("a")
    f:close()
    return data
end
eq(Variant.scoreToWin(bytes("tools/tests/fixtures/slayer_7.mglo")), 7)
eq(Variant.scoreToWin(bytes("tools/tests/fixtures/ctf_2.mglo")), 2)       -- a string table of labels
eq(Variant.scoreToWin(bytes("tools/tests/fixtures/tick_450.mglo")), 450)
eq(Variant.scoreToWin("not a variant"), nil)
eq(Variant.scoreToWin(nil), nil)
local seven = runHUD("slayer", false, "tools/tests/fixtures/slayer_7.mglo")
eq(seven.feed.ScoreTarget.text, "7")
seven.hold(true)
eq(seven.board.Subtitle.text, "DANGER CANYON   /   FIRST TO 7 KILLS")
print("Multiplayer UI: the score to win comes from the variant")

-- The build line names the game update and its changelist.
local BuildLine = dofile("mods/MJOLNIRHud/Scripts/buildline.lua")
eq(BuildLine.game("5.5.4-1121610+++Meteorite+Rel-i343-Meteorite-2607-CU4"), "CU4 1121610")
eq(BuildLine.game("5.5.4-1112544+++Meteorite+Rel-i343-Meteorite-2607-CU3"), "CU3 1112544")
eq(BuildLine.game("5.5.4-1200000+++Meteorite+Main"), "1200000")
eq(BuildLine.game(nil), nil)
print("Multiplayer UI: the build line")

-- Match chat (Scripts/chat.lua): the wire, the host's relay and record, and
-- a client's send.
local Chat = dofile("mods/MJOLNIRHud/Scripts/chat.lua")
eq(Chat.clean("  hi|there\n  you "), "hi/there you")
eq(Chat.clean(nil), "")
local accents = Chat.clean(string.rep("\195\169", 100)) -- 200 bytes of é
eq(#accents, 160); assert(accents:match("^[\195\169]+$") and #accents % 2 == 0, "cut on a character")
local cut = Chat.clean(string.rep("a", 159) .. "\195\169")
eq(#cut, 159) -- the half character goes
local ch, said = Chat.decodeSay(Chat.encodeSay("team", "gg"))
eq(ch, "team"); eq(said, "gg")
eq(Chat.decodeSay("MJOLNIR|say|a|   "), nil)
eq(Chat.decodeSay("MJOLNIR|matchid"), nil)
local line = Chat.decodeLine(Chat.encodeLine({ channel = "team", team = "Red", index = 2, name = "Char|lie", text = "go a|b" }))
eq(line.channel, "team"); eq(line.team, "Red"); eq(line.index, 2); eq(line.name, "Char/lie"); eq(line.text, "go a/b")
line = Chat.decodeLine(Chat.encodeLine({ channel = "all", index = -1, name = "", text = "note" }))
eq(line.team, nil); eq(line.index, nil); eq(line.name, "")
local seen = {}
for i = 1, 5 do eq(Chat.allow(seen, "x", i * 0.1), true) end
eq(Chat.allow(seen, "x", 0.6), false)
eq(Chat.allow(seen, "y", 0.6), true)
eq(Chat.allow(seen, "x", 7), true)
eq(Chat.encodeRecord("ab12", "BGL", 100, { { t_ms = 1500.4, index = 2, name = "C\"x", channel = "team", text = "hi", teamName = "red" } }),
    '{"host_match_id":"ab12","map_code":"BGL","started_at":100,"lines":[{"t_ms":1500,"index":2,"name":"C\\"x",'
    .. '"user_id":null,"display":null,"team":"red","channel":"team","text":"hi"}]}')

local function say(h, pc, text)
    h.hooks["/Script/Engine.PlayerController:ServerExecRPC"](
        { get = function() return pc end },
        { get = function() return { ToString = function() return text end } end })
end
--- The first T shows the chat rules; Enter agrees and opens the box the
--- player asked for, as `open` (a key bind) would have.
local function agreeFirst(h, open)
    open()
    local w = h.widgets[3]
    eq(w.ChatRules.visibility, 0)
    eq(w.ChatInputBar.visibility == 4, false) -- no box before agreeing
    h.wait(0.3)
    h.binds.RETURN()
    eq(w.ChatRules.visibility, 1)
    h.wait(0.3)
end
local function chatWidget(h)
    for _, w in ipairs(h.widgets) do if rawget(w, "ChatLine0") or rawget(w, "ChatInput") then return w end end
    return h.widgets[3]
end
do
    local ui = { language = "en" }
    local h = runHUD("team_slayer", false, nil, nil, nil, ui)
    for _ = 1, 4 do h.poll() end
    local w = chatWidget(h)
    eq(w.visibility, 1, "the held scoreboard covers the chat area")
    ui.language = "es-MX"
    h.poll(2.1)
    h.hold(false)
    eq(w.visibility, 4)
    assert(w.ChatText9.text:find("para el chat general", 1, true), "the current language when the hint returns")
    h.hold(true)
    eq(w.visibility, 1)
    h.binds.T()
    eq(w.visibility, 4, "a covered panel is visible before it takes keyboard focus")
    h.poll(0.1)
    eq(w.ChatRules.visibility, 0)
    eq(w.visibility, 4, "holding Tab must not hide an active agreement")
end
do
    local ui = { language = "en" }
    local h = runHUD("slayer", false, nil, nil, nil, ui)
    for _ = 1, 4 do h.poll() end -- allow chat to mount after the scoreboard
    h.binds.T()
    local w = chatWidget(h)
    eq(w.ChatRules.visibility, 0)
    w.ChatRules.desiredWidth, w.ChatRules.desiredHeight = 1176, 2688
    w.ChatRulesActions.desiredWidth = 2160
    w.ChatHint.desiredWidth, w.ChatLineBox9.desiredWidth = 1832, 1744
    ui.language = "es-419"
    h.poll(2.1)
    eq(w.ChatRules.visibility, 0)
    assert(w.ChatRulesBody.text:find("se registra", 1, true))
    eq(w.ChatRules.scale.X, 0.5, "a tall translated agreement stays within the screen")
    eq(w.ChatRulesActions.scale.X, 0.5)
    eq(w.ChatLineBox9.scale.X, 0.5, "a wide translated line fits inside the message border")
    assert(not h.file("^chat_rules%.txt$"))
    h.binds.RETURN()
    eq(w.ChatChannel.text, "TODOS")
    eq(w.ChatHint.scale.X, 0.5)
    w.ChatHint.desiredWidth = 720
    w.ChatInput.text = "Ánimo {name}"
    ui.language = "en"
    h.poll(2.1)
    eq(w.ChatChannel.text, "ALL")
    assert(w.ChatHint.text:find("SEND", 1, true))
    eq(w.ChatHint.scale.X, 1)
    eq(w.ChatInput.text, "Ánimo {name}", "do not touch the player's draft")
    eq(w.ChatInputBar.visibility, 4)
end

do
    local raw = "𝘼" .. string.rep("猫", 21) .. " ツ"
    local h = runHUD("slayer", false, nil, "lobby-1", "Charlie\t0000-c\t" .. raw .. "\t0\n")
    for _ = 1, 4 do h.poll() end
    say(h, h.remote, "MJOLNIR|say|a|hello")
    h.poll()
    eq(chatWidget(h).ChatName9.text, "A" .. string.rep("猫", 21) .. " ツ:")
    assert(h.remote.sent[#h.remote.sent]:find("|" .. raw .. "|hello", 1, true), "relay preserves styled name")
    for _ = 1, 6 do h.poll() end
    local record = h.file("^chat_%x+%.json$")
    assert(record and record:find('"display":"' .. raw .. '"', 1, true), "chat record keeps the full name")
end
-- The host (Bravo) relays a client's all chat to everyone and shows it, and
-- keeps it under the match's id.
local chatHost = runHUD("team_slayer", false, nil, "lobby-1", "Charlie\t0000-c\tCharlie Hub\t0\n")
chatHost.teams[1] = "Red"; chatHost.teams[2] = "Blue"
chatHost.incident("player_spawn", 1, -1, 0); chatHost.incident("player_spawn", 2, -1, 0)
for _ = 1, 4 do chatHost.poll() end
local before = #chatHost.remote.sent
say(chatHost, chatHost.remote, "MJOLNIR|say|a|hello  there")
chatHost.poll()
eq(chatHost.remote.sent[before + 1], "MJOLNIR MJOLNIR|chat|a|Blue|2|Charlie Hub|hello there")
local cw = chatWidget(chatHost)
eq(cw.ChatText9.text, "hello there"); eq(cw.ChatName9.text, "Charlie Hub:")
eq(cw.ChatLine9.visibility, 3)
-- The sender's hub avatar, as the feed draws it.
assert(cw.ChatAvatar9.brush and cw.ChatAvatar9.brush.file:find("av_0000%-c%.png$"), "the chat line's avatar")
eq(cw.ChatAvatar9Box.visibility, 3)
-- Team chat goes to the sender's team only: the host is Red.
say(chatHost, chatHost.remote, "MJOLNIR|say|t|blue only")
chatHost.poll()
eq(chatHost.remote.sent[#chatHost.remote.sent], "MJOLNIR MJOLNIR|chat|t|Blue|2|Charlie Hub|blue only")
eq(cw.ChatText9.text, "hello there")
-- Flooding: the sixth line in a few seconds is dropped, and the sender told.
for i = 1, 4 do say(chatHost, chatHost.remote, "MJOLNIR|say|a|spam " .. i) end
chatHost.poll()
local told = chatHost.remote.sent[#chatHost.remote.sent]
assert(told:find("slow down", 1, true), told)
for _ = 1, 6 do chatHost.poll() end
local chatId = chatHost.file("^match_current%.txt$")
local record = chatHost.file("^chat_" .. chatId .. "%.json$")
assert(record, "the host's chat record")
assert(record:find('"name":"Charlie","user_id":"0000-c","display":"Charlie Hub","team":"blue","channel":"all","text":"hello there"', 1, true), record)
assert(record:find('"channel":"team","text":"blue only"', 1, true), record)
assert(not record:find("spam 4", 1, true), "a dropped line was recorded")
-- The host's own line goes straight out, without the RPC. The first time,
-- the rules come first: Esc is "not now" and chat stays shut; Enter agrees,
-- once, remembered beside the mod.
chatHost.binds.T()
eq(cw.ChatRules.visibility, 0)
assert(cw.ChatRulesBody.text:find("recorded and logged to your player account", 1, true), cw.ChatRulesBody.text)
chatHost.wait(0.3)
chatHost.binds.ESCAPE()
eq(cw.ChatRules.visibility, 1); eq(chatHost.modes[#chatHost.modes], "game")
assert(not chatHost.file("^chat_rules%.txt$"), "declining was remembered")
chatHost.wait(0.3)
agreeFirst(chatHost, chatHost.binds.T)
eq(chatHost.file("^chat_rules%.txt$"), "1\n")
eq(cw.ChatInputBar.visibility, 4); eq(cw.ChatChannel.text, "ALL")
cw.ChatInput.text = "from the host"
chatHost.binds.RETURN()
eq(cw.ChatInputBar.visibility, 1)
eq(chatHost.remote.sent[#chatHost.remote.sent], "MJOLNIR MJOLNIR|chat|a|Red|1|Bravo|from the host")
print("Multiplayer UI: chat relayed, filtered by team, limited and recorded by the host")

-- A client sends over ServerExecRPC and draws what the host relays.
local chatClient = runHUD("slayer", true)
for _ = 1, 3 do chatClient.poll() end
agreeFirst(chatClient, chatClient.binds.Y) -- team chat in free for all is all chat
local ccw = chatWidget(chatClient)
eq(ccw.ChatChannel.text, "ALL")
eq(chatClient.modes[#chatClient.modes], "ui") -- the viewport ignores keys while typing
chatClient.binds.T() -- already open: nothing
ccw.ChatInput.text = "  hi all  "
chatClient.binds.RETURN()
eq(chatClient.asked[#chatClient.asked], "MJOLNIR|say|a|hi all")
eq(chatClient.modes[#chatClient.modes], "game")
chatClient.binds.RETURN() -- closed: nothing more
eq(chatClient.asked[#chatClient.asked], "MJOLNIR|say|a|hi all")
hear(chatClient, "MJOLNIR|chat|a|-|2|Charlie|hey")
eq(ccw.ChatText9.text, "hey"); eq(ccw.ChatName9.text, "Charlie:")
assert(not chatClient.file("^chat_%x+%.json$"), "a client recorded chat")
print("Multiplayer UI: a client's chat")

-- Slash commands (Scripts/commands.lua).
local Commands = dofile("mods/MJOLNIRHud/Scripts/commands.lua")
local cname, crest = Commands.parse("  /Kick  bob smith ")
eq(cname, "kick"); eq(crest, "bob smith")
eq(Commands.parse("hello /kick"), nil)
local function labels(list)
    local out = {}
    for _, i in ipairs(list) do out[#out + 1] = i.label end
    return table.concat(out, ",")
end
eq(labels(Commands.suggest("/", false)), "/help,/players,/mute <player>,/unmute <player>,/pve [grouped|all|check|save|off],/bench,/sounds,/suicide")
eq(labels(Commands.suggest("/k", true)), "/kick <player>")
eq(Commands.suggest("/k", true)[1].complete, "/kick ")
eq(labels(Commands.suggest("/k", false)), "") -- host commands are not offered to clients
eq(labels(Commands.suggest("/kick ch", true, { "Alpha", "Charlie Hub" })), "Charlie Hub")
eq(Commands.suggest("/kick ch", true, { "Alpha", "Charlie Hub" })[1].complete, "/kick Charlie Hub")
local roster = { { index = 0, name = "Alpha" }, { index = 1, name = "Bob" }, { index = 2, name = "Bobby" },
    { index = 3, name = "x9", display = "Charlie Hub" } }
eq(Commands.resolve(roster, "bob").index, 1)       -- exact beats a longer name
eq(Commands.resolve(roster, "char").index, 3)      -- the hub name counts
eq(Commands.resolve(roster, "X9").index, 3)        -- and the in-game one
local none, why = Commands.resolve(roster, "b")
eq(none, nil); assert(why:find("Bob, Bobby", 1, true), why)
local function runAs(who, text)
    local said = { kicked = {}, blam = {} }
    local cx = { isHost = who.here, players = function() return roster end,
        kick = function(n, ban) said.kicked[#said.kicked + 1] = (ban and "ban " or "kick ") .. n end,
        unban = function(n) said.unbanned = n end,
        blam = function(line) said.blam[#said.blam + 1] = line end,
        bench = function() said.benched = true; return { "Benching." } end,
        setBots = function(n, kind, level) said.bots, said.kind, said.level = n, kind, level; return n .. " bot(s)." end,
        setPublic = function(on) said.public = on end,
        botCount = function() return 2 end }
    said.answer = table.concat(Commands.run(cx, who, text), " | ")
    return said
end
local r = runAs({ here = true, index = 0 }, "/kick bob")
eq(r.kicked[1], "kick Bob"); eq(r.answer, "Kicked Bob.")
eq(runAs({ here = true, index = 0 }, "/ban char").kicked[1], "ban x9")
eq(runAs({ here = false, index = 2 }, "/kick bob").answer, "/kick is for the host.") -- never from a client
eq(#runAs({ here = false, index = 2 }, "/kick bob").kicked, 0)
eq(runAs({ here = true, index = 1 }, "/kick bob").answer, "You can't kick yourself.")
eq(runAs({ here = false, index = 2 }, "/suicide").blam[1], "(unit_kill (player_get 2))")
eq(runAs({ here = false }, "/suicide").answer, "You are not seated yet. Try again in a few seconds.")
eq(#runAs({ here = false }, "/suicide").blam, 0)
eq(runAs({ here = true, index = 0 }, "/slay bobby").blam[1], "(unit_kill (player_get 2))")
local tp = runAs({ here = true, index = 0 }, "/tp bobby")
eq(tp.blam[1], '(objects_attach (player_get 2) "" (player_get 0) "")')
eq(tp.blam[2], "(objects_detach (player_get 2) (player_get 0))")
eq(runAs({ here = true, index = 0 }, "/bring bobby").blam[1], '(objects_attach (player_get 0) "" (player_get 2) "")')
assert(runAs({ here = true, index = 0 }, "/nope").answer:find("Unknown command /nope", 1, true))
assert(runAs({ here = false, index = 2 }, "/help").answer:find("/suicide", 1, true))
assert(not runAs({ here = false, index = 2 }, "/help").answer:find("/kick", 1, true))
-- /bots is the host's: it sets this match's bots, and alone says how many.
local botsRun = runAs({ here = true, index = 0 }, "/bots 4")
eq(botsRun.bots, 4); eq(botsRun.answer, "4 bot(s).")
eq(runAs({ here = true, index = 0 }, "/bots").answer,
    "/bots <0-15> [spartans|elites|grunts|jackals|mixed] [normal|heroic|legendary]: 2 now.")
local lev = runAs({ here = true, index = 0 }, "/bots 4 spartans heroic")
eq(lev.kind, 0); eq(lev.level, 1)
eq(runAs({ here = true, index = 0 }, "/bots 4 leg").level, 2) -- a level alone, by prefix
eq(runAs({ here = true, index = 0 }, "/bots 6 eli").kind, 1) -- elites, by prefix
eq(runAs({ here = true, index = 0 }, "/bots 6").kind, nil)  -- the kind playing stays
eq(runAs({ here = true, index = 0 }, "/bots 6 dogs").answer, "/bots: no kind or level called 'dogs'.")
eq(runAs({ here = false, index = 2 }, "/bots 4").answer, "/bots is for the host.")
eq(runAs({ here = false, index = 2 }, "/bots 4").bots, nil)
-- /public and /private are the host's; the Lobby answers in chat, so they
-- say nothing themselves.
local pub = runAs({ here = true, index = 0 }, "/public")
eq(pub.public, true); eq(pub.answer, "")
eq(runAs({ here = true, index = 0 }, "/private").public, false)
eq(runAs({ here = false, index = 2 }, "/public").answer, "/public is for the host.")
eq(runAs({ here = false, index = 2 }, "/public").public, nil)
eq(labels(Commands.suggest("/p", true)), "/players,/pve [grouped|all|check|save|off],/public,/private")
eq(labels(Commands.suggest("/p", false)), "/players,/pve [grouped|all|check|save|off]")
-- /bench runs where it is typed, for anyone, host or not.
local benched = runAs({ here = false, index = 2 }, "/bench")
assert(benched.benched); eq(benched.answer, "Benching.")
print("Multiplayer UI: slash commands parse, suggest, resolve players and keep host commands to the host")

-- In a match: the host's own /kick reaches the Lobby; a client's /suicide
-- goes to the host, which kills that client's seat through the Blam mailbox.
local cmdHost = runHUD("slayer", false, nil, "lobby-1")
for _ = 1, 4 do cmdHost.poll() end
local hw = chatWidget(cmdHost)
agreeFirst(cmdHost, cmdHost.binds.T)
hw.ChatSugLine0.desiredWidth = 1768
hw.ChatInput.text = "/k"
cmdHost.poll()
eq(hw.ChatSugLine0.scale.X, 0.5)
cmdHost.poll()
eq(hw.ChatSugLine0.measures, 1, "unchanged suggestions are not measured every frame")
hw.ChatSugLine0.desiredWidth = 120
eq(hw.ChatSugName0.text, "/kick <player>"); eq(hw.ChatSuggest.visibility, 4)
cmdHost.binds.TAB()
eq(hw.ChatInput.text, "/kick ")
cmdHost.poll()
eq(hw.ChatSugLine0.scale.X, 1, "a shorter completion restores the ordinary size")
cmdHost.wait(0.3)
cmdHost.binds.TAB()
eq(hw.ChatInput.text, "/kick Alpha")
cmdHost.wait(0.3) -- past the binds' double-fire guard
cmdHost.binds.TAB() -- the next player
eq(hw.ChatInput.text, "/kick Charlie")
cmdHost.binds.RETURN()
eq(cmdHost.commands[#cmdHost.commands], "mjolnir_auto kick Charlie")
eq(hw.ChatSuggest.visibility, 1)
assert(not cmdHost.remote.sent[#cmdHost.remote.sent] or not cmdHost.remote.sent[#cmdHost.remote.sent]:find("/kick", 1, true),
    "a command was relayed as chat")
cmdHost.poll()
eq(hw.ChatText9.text, "Kicked Charlie.")
-- The remote controller is Charlie, index 2 in the mock's roster.
cmdHost.remote.PlayerState.BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = 2 }
local pumpsBefore = cmdHost.pumps[1]
say(cmdHost, cmdHost.remote, "MJOLNIR|cmd|/suicide")
cmdHost.poll()
eq(cmdHost.file("^request%.txt$"):match("\n(.*)\n$"), "(unit_kill (player_get 2))")
assert(cmdHost.pumps[1] > pumpsBefore, "the mailbox was not pumped")
-- A client that still reads the host's seat is told to wait, and nobody dies.
cmdHost.remote.PlayerState.BlamPlayerStateComponent = { BlamAbsolutePlayerIndex = 1 }
local sentBefore = #cmdHost.remote.sent
say(cmdHost, cmdHost.remote, "MJOLNIR|cmd|/suicide")
cmdHost.poll()
assert(cmdHost.remote.sent[sentBefore + 1]:find("not seated yet", 1, true), tostring(cmdHost.remote.sent[sentBefore + 1]))
-- A client's host command is refused.
say(cmdHost, cmdHost.remote, "MJOLNIR|cmd|/kick Bravo")
cmdHost.poll()
assert(cmdHost.remote.sent[#cmdHost.remote.sent]:find("is for the host", 1, true))
eq(cmdHost.commands[#cmdHost.commands], "mjolnir_auto kick Charlie")

local cmdClient = runHUD("slayer", true)
for _ = 1, 3 do cmdClient.poll() end
local cw2 = chatWidget(cmdClient)
agreeFirst(cmdClient, cmdClient.binds.T)
cw2.ChatInput.text = "/suicide"
cmdClient.binds.RETURN()
eq(cmdClient.asked[#cmdClient.asked], "MJOLNIR|cmd|/suicide")
cmdClient.wait(0.3)
cmdClient.binds.T()
cw2.ChatInput.text = "/kick Alpha"
cmdClient.wait(0.3)
cmdClient.binds.RETURN()
eq(cmdClient.asked[#cmdClient.asked], "MJOLNIR|cmd|/suicide") -- not sent: host only
cmdClient.poll()
eq(cw2.ChatText9.text, "/kick is for the host.")

-- Keep the in-game diagnostic window aligned with the saved-report reader.
do
    local pve = dofile("mods/MJOLNIRHud/Scripts/pve.lua")
    pve.init(dofile("mods/MJOLNIRHud/Scripts/hudicons.lua"))
    local function event(name)
        return { name = name, at = 123.456, cause = 0, effect = -1, damage = DT .. "AssaultRifle" }
    end
    local function burst(skip)
        local rows = { event("kill") }
        for _ = 1, skip or 0 do rows[#rows + 1] = event("multikill_x2") end
        for _, name in ipairs({ "kill_grunt", "kill_infantry_comm", "kill_enemy_infantry" }) do
            rows[#rows + 1] = event(name)
        end
        return rows
    end
    local rows = burst(7)
    rows[11].at = rows[1].at + 0.01
    eq(pve.signal(rows, 1), "grunt")
    rows[11].at = rows[1].at + 0.011
    eq(pve.signal(rows, 1), nil)
    eq(pve.signal(burst(8), 1), nil)
    for _, boundary in ipairs({ "kill", "death", "kill_betrayal", "suicide", "player_spawn", "game_over", "round_over" }) do
        rows = burst(1)
        rows[2].name = boundary
        eq(pve.signal(rows, 1), nil, boundary)
    end
    for field, value in pairs({ cause = 1, effect = 1, at = 123, modifier = 1, relayed = true, damage = DT .. "Melee" }) do
        rows = burst()
        rows[2][field] = value
        eq(pve.signal(rows, 1), nil, field)
    end
    rows = burst()
    rows[5] = event("kill_elite")
    eq(pve.signal(rows, 1), nil, "conflicting marker")
    rows[5].relayed = true
    eq(pve.signal(rows, 1), "grunt")
    for _, r in ipairs(rows) do r.damage = DT .. "Invalid" end
    eq(pve.signal(rows, 1), nil)
end

-- Personal AI observations go through the actual hook, seat resolution,
-- relay, grace period, rows and chat. No game or installed mod required.
do
    local function ai(family, address, datum, controlled)
        local unit = { IsValid = function() return true end,
            IsControlledByAnyPlayer = function() return controlled == true end }
        local sync = { IsValid = function() return true end, BlamObjectIndex = datum }
        return { IsValid = function() return true end, GetAddress = function() return address end,
            GetClass = function() return { GetFName = function() return { ToString = function()
                return "BP_" .. family .. "BipedActor_C"
            end } end } end, GetComponentByClass = function(_, cls) return cls.sync and sync or unit end }
    end
    local function command(h, arg, first)
        if first then agreeFirst(h, h.binds.T) else h.wait(0.3); h.binds.T(); h.wait(0.3) end
        local w = chatWidget(h)
        w.ChatInput.text = "/pve" .. arg
        h.binds.RETURN()
        h.poll(0.1)
        return w.ChatText9.text
    end
    local function shot(victim, modifier)
        return { victim = victim, damage = DT .. "SniperRifle", modifier = modifier or 1 }
    end

    -- Spanish summaries use the same /pve commands, body identities and
    -- saved family names, even for grouped kills and incoming damage.
    do
        local es = runHUD("slayer", false, nil, nil, nil, { pve = "grouped", language = "es-419" })
        for _ = 1, 4 do es.poll() end
        es.raise("Kill", 1, -1, 0, shot(ai("FloodElite", 4)))
        es.raise("Kill", 1, -1, 0, shot(ai("FloodElite", 5)))
        es.poll(0.1)
        assert(feedHas(es, "Tú", "Élite Flood x2"))
        eq(command(es, "", true), "Más frecuentes  Élite Flood x2  /  Rifle de francotirador x2")
        es.incident("death", -1, 1, 0, { attacker = ai("SentinelAggressor", 11), damage = DT .. "SentinelBeam" })
        assert(feedHas(es, "Centinela", "Tú"))
        eq(command(es, ""), "Última muerte por IA  Centinela con Rayo Centinela")
        assert(command(es, " check"):find("Sin cuerpo confirmado", 1, true))
        assert(command(es, " save"):find("MJOLNIRHud\\pve_check.json", 1, true))
        local record = assert(es.file("pve_check%.json"))
        local saved = assert(dofile("mods/MJOLNIRHud/Scripts/ModSettings.lua").parseJson(record))
        eq(saved.role, "host"); eq(saved.families[1].unit, "Flood Elite")
        eq(saved.families[1].kills, 2); eq(saved.deaths, 1)
        assert(not record:find("Élite", 1, true))
    end

    -- Each replay records a separate match. Verify its real ID before
    -- comparing the rest of the results and the entire relay byte for byte.
    local function finishReplay(h)
        local id = h.file("^match_current%.txt$")
        assert(id and #id == 32 and id:match("^%x+$"), "expected a recorded match")
        h.incident("round_over", -1, -1)
        local result, count = h.written():gsub("^(match\t[^\n]*\t)" .. id .. "\n", "%1<match id>\n", 1)
        eq(count, 1, "results include the current match ID")
        return result, table.concat(h.remote.sent, "\n")
    end

    -- A personal medal never changes the host's settled medals or fan-out.
    -- In recordings a headshot precedes Kill and the sniper award follows.
    local function medals(mode)
        local m = runHUD("slayer", false, nil, nil, nil, { pve = mode })
        for _ = 1, 4 do m.poll() end
        m.burst({
            { "headshot_kill", 1, -1, 0, shot() },
            { "headshot_comm", 1, -1, 0, shot() },
            { "Kill", 1, -1, 0, shot(ai("Elite", 400)) },
            { "multikill_x2", 1, -1, 0, shot() },
            { "sniper_headshot_kill", 1, -1, 0, shot() },
            { "sniper_headshot_kill", 1, -1, 0, shot() },
            { "Kill", 1, -1, 0, shot(ai("Elite", 401)) },
            { "multikill_x3", 1, -1, 0, shot() },
            { "survival_10_in_a_row", 1, -1, 0, shot() },
            { "10_in_a_row", 1, -1, 0, shot() },
        })
        assert(not feedHas(m, "You", "Double Kill"))
        assert(not feedHas(m, "You", "Killing Frenzy"))
        if mode == "off" then
            assert(not feedHas(m, "You") and m.feed.Callout.visibility ~= 3)
        else
            assert(feedHas(m, "You", mode == "grouped" and "Elite x2" or "Elite"))
            local row = assert(feedRow(m, "You", "Triple Kill"))
            eq(m.feed.CalloutTitle.text, "TRIPLE KILL")
            medalImage(m.feed.CalloutIcon, "Kills_TripleKill")
            medalImage(m.feed["FeedGlyph" .. row], "Kills_TripleKill")
            assert(feedHas(m, "You", "Killing Spree"))
        end
        m.poll(1.6)
        if mode ~= "off" then
            eq(m.feed.CalloutTitle.text, "KILLING SPREE")
            medalImage(m.feed.CalloutIcon, "Spree_KillingSpree")
        end
        m.poll(1.6)
        if mode ~= "off" then
            eq(m.feed.CalloutTitle.text, "SNIPER HEADSHOT")
            medalImage(m.feed.CalloutIcon, "Style_SniperKill")
        end
        m.poll(3)
        assert(m.feed.Callout.visibility ~= 3, "no duplicate or plain headshot")
        local result, relay = finishReplay(m)
        assert(not result:find("multikill_x", 1, true))
        assert(not result:find("sniper_headshot_kill", 1, true))
        return result, relay
    end
    do
        local baseline, messages = medals("off")
        for _, mode in ipairs({ "all", "grouped" }) do
            local result, relay = medals(mode)
            eq(result, baseline, "personal medals leave the results alone")
            eq(relay, messages, "personal medals stay on this machine")
        end
    end

    -- Where the game has its own medal row they go there, the best last: it
    -- never gives one for the AI itself.
    do
        local m = runHUD("slayer", false, nil, nil, nil, { pve = "all", native = true })
        for _ = 1, 4 do m.poll() end
        m.burst({ { "Kill", 1, -1, 0, shot(ai("Elite", 400)) }, { "multikill_x2", 1, -1, 0, shot() },
            { "headshot_kill", 1, -1, 0, shot() } })
        eq(table.concat(m.game.row(), " "), "headshot_kill medal_multikill_2")
        eq(m.game.handles, 2, "handed over, not awarded")
        assert(feedHas(m, "You", "Double Kill") and m.feed.Callout.visibility ~= 3)
    end

    do
        local m = runHUD("slayer", false, nil, nil, nil, { pve = "all" })
        for _ = 1, 4 do m.poll() end
        m.burst({ { "Kill", 1, -1, 0, shot(ai("Grunt", 405)) },
            { "multikill_x2", 1, -1, 0, shot() }, { "multikill_x4", 1, 2, 0, shot() } })
        assert(feedHas(m, "You", "Double Kill") and feedHas(m, "Bravo", "Overkill"))
        m.raise("Kill", 1, -1, 0, shot(ai("Grunt", 406)))
        m.raise("multikill_x3", 1, -1, 0, shot())
        m.poll(0.1)
        assert(not feedHas(m, "You", "Double Kill"))
        assert(feedHas(m, "You", "Triple Kill") and feedHas(m, "Bravo", "Overkill"))
        m.poll(1.5)
        eq(m.feed.CalloutTitle.text, "TRIPLE KILL")
        medalImage(m.feed.CalloutIcon, "Kills_TripleKill")
        m.incident("round_over", -1, -1)
        assert(m.written():find("medals\tmultikill_x4=1\n", 1, true))
    end

    do
        local m = runHUD("slayer", false, nil, nil, nil, { pve = "grouped" })
        for _ = 1, 4 do m.poll() end
        local function confirmNone()
            m.poll(0.1)
            assert(m.feed.Callout.visibility ~= 3, "unconfirmed award")
        end
        m.raise("headshot_kill", 1, -1, 0, shot())
        m.raise("Kill", 1, -1, 0, shot())
        m.raise("multikill_x2", 1, -1, 0, shot())
        confirmNone()
        local body = ai("Hunter", 410)
        m.raise("Kill", 1, -1, 0, shot(body))
        m.raise("multikill_x2", 0, -1, 0, shot()) -- wrong earner
        m.raise("sniper_headshot_kill", 1, -1, 0, shot(nil, 0)) -- wrong modifier
        m.raise("multikill_x2", 1, -1, 0, { damage = DT .. "Shotgun", modifier = 1 })
        m.wait(0.011)
        m.raise("sniper_headshot_kill", 1, -1, 0, shot()) -- missed the window
        confirmNone()
        m.raise("Kill", 1, -1, 0, shot(body)) -- same life
        m.raise("sniper_headshot_kill", 1, -1, 0, shot())
        confirmNone()
        m.raise("Kill", 1, -1, 0, shot(ai("Elite", 411)))
        m.raise("Kill", 1, -1, 0, shot(ai("Grunt", 412, 800, true)))
        m.raise("multikill_x3", 1, -1, 0, shot())
        confirmNone()
        m.raise("Kill", 1, -1, 0, shot(ai("Elite", 413)))
        m.raise("player_spawn", 1, -1, 0)
        m.raise("multikill_x4", 1, -1, 0, shot())
        confirmNone()
        m.raise("Kill", 1, -1, 0, shot(ai("Elite", 414)))
        for _ = 1, 10 do m.raise("hint", 1, -1, 0) end
        m.raise("multikill_x5", 1, -1, 0, shot())
        confirmNone()
        -- One address recycled for two distinct object generations.
        m.raise("Kill", 1, -1, 0, shot(ai("Elite", 416, 900)))
        m.raise("headshot_kill", 1, -1, 0, shot(ai("Elite", 416, 901)))
        confirmNone()
        -- Two references to the same simulation life.
        m.burst({ { "melee_kill", 1, -1, 0, shot(ai("Elite", 417, 902), 2) },
            { "assassination_kill", 1, -1, 0, shot(ai("Elite", 418, 902), 2) },
            { "Kill", 1, -1, 0, shot(ai("Elite", 419, 902), 2) } })
        eq(m.feed.CalloutTitle.text, "BEAT DOWN")
        m.poll(1.6)
        eq(m.feed.CalloutTitle.text, "BEAT DOWN")
        m.poll(1.1)
        assert(m.feed.Callout.visibility ~= 3)
        m.burst({ { "Kill", 1, -1, 0, shot(ai("Elite", 415)) }, { "sniper_5x", 1, -1, 0, shot() },
            { "beamrifle_5x", 1, -1, 0, shot() } })
        assert(not feedHas(m, "You", "Sniper Spree"))
        eq(m.feed.CalloutTitle.text, "BEAM RIFLE SPREE")
        medalImage(m.feed.CalloutIcon, "Style_BeamRifle")
        m.poll(3)
        m.incident("hero", 0, -1, 0)
        assert(m.feed.Callout.visibility ~= 3)
        m.incident("hero", 1, -1, 0)
        eq(m.feed.CalloutTitle.text, "HERO")
        medalImage(m.feed.CalloutIcon, "Style_Hero")
    end
    print("Multiplayer UI: local AI medals, boundaries, suppression and independent multikills")

    local h = runHUD("slayer")
    for _ = 1, 4 do h.poll() end
    local grunt = ai("Grunt", 10, 30)
    h.incident("Kill", 1, -1, 0, shot(grunt))
    assert(not feedHas(h, "You"), "off by default")
    assert(command(h, " grouped", true):find("0 kills", 1, true))
    local beforeCount = #h.remote.sent
    -- A remote command cannot turn the host's feature off or read its summary.
    say(h, h.remote, "MJOLNIR|cmd|/pve off")
    say(h, h.remote, "MJOLNIR|cmd|/pve")
    say(h, h.remote, "MJOLNIR|cmd|/pve check")
    say(h, h.remote, "MJOLNIR|cmd|/pve save")
    h.poll(0.1)
    eq(#h.remote.sent, beforeCount)
    eq(h.file("pve_check%.json"), nil)
    h.raise("Kill", 1, -1, 0, shot(grunt))
    h.raise("Kill", 1, -1, 0, shot(grunt)) -- same life
    h.raise("Kill", 1, -1, 0, shot(ai("Grunt", 10))) -- same life, datum no longer available
    h.raise("Kill", 1, -1, 0, shot(ai("Grunt", 10, 31))) -- reused address
    h.raise("Kill", 1, -1, 0, shot(ai("Grunt", 11))) -- no datum
    grunt.GetClass = function() error("actor accessed after capture") end
    h.poll(0.1)
    local f = assert(feedRow(h, "You", "Grunt x3"), "grouped all distinct victims")
    assert(h.feed["FeedTailAvatar" .. f].brush.path:find("T_UnitType_Grunt1", 1, true))
    eq(h.feed["FeedMod" .. f .. "Box"].visibility, 3)
    eq(h.feed["FeedWeapon" .. f .. "Box"].visibility, 3)
    h.raise("Kill", 1, -1, 0, shot(ai("Grunt", 14), 0)) -- modifier differs
    h.raise("Kill", 1, -1, 0, shot(ai("Elite", 15, 45, true))) -- human
    h.raise("Kill", 1, -1, 0, shot(ai("Unknown", 55)))
    h.raise("Kill", 1, -1, 0, shot({ IsValid = function() return false end }))
    h.raise("Kill", 0, -1, 0, shot(ai("Elite", 15))) -- somebody else
    h.raise("Kill", 1, -1, 0, shot(nil))
    h.raise("Kill", 1, -1, 0, shot(grunt)) -- failed actor read
    h.poll(0.1)
    assert(feedHas(h, "You", "Grunt") and not feedHas(h, "You", "Elite"))
    eq(command(h, ""), "Most frequent  Grunt x4  /  Sniper Rifle x4")
    assert(chatWidget(h).ChatText8.text:find("4 kills  /  3 headshots", 1, true))
    command(h, " check")
    local check = chatWidget(h)
    assert(check.ChatText5.text:find("4 kills counted", 1, true), check.ChatText5.text)
    assert(check.ChatText6.text:find("11 kills", 1, true), check.ChatText6.text)
    assert(check.ChatText7.text:find("2 missing body   1 unknown type   1 player   1 read errors", 1, true), check.ChatText7.text)
    assert(check.ChatText8.text:find("3 object IDs   3 address only   /   2 repeat kills", 1, true), check.ChatText8.text)
    for _, msg in ipairs(h.remote.sent) do
        assert(not msg:find("Grunt", 1, true) and not msg:find("/pve", 1, true), "personal data left the host")
    end
    h.incident("death", -1, 1, 0, { attacker = ai("Elite", 20), damage = DT .. "PlasmaRifle" })
    assert(feedHas(h, "Elite", "You") and not feedHas(h, "Bravo", "died"))
    eq(command(h, ""), "Last death to AI  Elite with Plasma Rifle")
    h.incident("round_over", -1, -1)
    local record = h.written()
    assert(record:find("\nplayer\tBravo\t0\t0\t1\t", 1, true), record)
    assert(not record:find("Grunt", 1, true) and not record:find("Elite", 1, true), record)
    for i = 0, 2 do
        if h.board["Name" .. i].text == "Bravo" then
            eq(h.board["Kills" .. i].text, "0")
            eq(h.board["Deaths" .. i].text, "1")
        end
    end

    local g = runHUD("slayer", true)
    for _ = 1, 4 do g.poll() end
    command(g, " all", true)
    for _, request in ipairs(g.asked) do assert(not request:find("/pve", 1, true)) end
    hear(g, "MJOLNIR|feed|kill,1,-1,0,1,SniperRifle;death,-1,1,0,0,Needler")
    assert(not feedHas(g, "You"), "a relay alone has no actor")
    g.raise("Kill", 1, -1, 0, shot(ai("Jackal", 52)))
    g.raise("Kill", 1, -1, 0, shot(ai("Jackal", 53)))
    g.raise("death", -1, 1, 0, { attacker = ai("Hunter", 54), damage = DT .. "Needler" })
    g.poll(0.1)
    assert(feedHas(g, "You", "Jackal") and not feedHas(g, "You", "Jackal x2"))
    g.poll(0.5)
    assert(feedHas(g, "Hunter", "You") and not feedHas(g, "Bravo", "died"), "relay-first death")
    local requests = #g.asked
    assert(command(g, " save"):find("Saved local", 1, true))
    eq(#g.asked, requests, "guest snapshot stays on this machine")
    local guestJson = assert(g.file("pve_check%.json"))
    local guestCheck = assert(dofile("mods/MJOLNIRHud/Scripts/ModSettings.lua").parseJson(guestJson))
    eq(guestCheck.deaths, 1)
    eq(guestCheck.role, "guest")
    command(g, " off")
    assert(command(g, " save"):find("feed off", 1, true))
    eq(g.file("pve_check%.json"), guestJson)
    assert(command(g, ""):find("feed off", 1, true))
    assert(command(g, " all"):find("0 kills", 1, true))
    for _ = 1, 65 do g.raise("unknown", -1, -1) end
    g.poll(0.1)
    assert(command(g, ""):find("Missed 1", 1, true))
    hear(g, "MJOLNIR|bots|100=Ezra (bot)")
    g.incident("Kill", 1, -1, 0, shot(ai("Brute", 67)))
    assert(not feedHas(g, "You", "Brute"), "guest with named bots cannot resolve a -1 copy")
    assert(command(g, ""):find("Paused.", 1, true))

    local joining = runHUD("slayer", true, nil, nil, nil, { localSeat = 0, pve = "grouped" })
    for _ = 1, 4 do joining.poll() end
    joining.incident("Kill", 0, -1, 0, shot(ai("Grunt", 68)))
    assert(not feedHas(joining, "You", "Grunt"))
    assert(command(joining, "", true):find("Waiting for your player seat", 1, true))

    -- The text survives a missing texture in either direction. A datum
    -- becoming available on a repeat should not add an extra victim.
    local plain = runHUD("slayer", false, nil, nil, nil, { noUnitIcons = true, pve = "grouped" })
    for _ = 1, 4 do plain.poll() end
    plain.raise("Kill", 1, -1, 0, shot(ai("FloodElite", 72)))
    plain.raise("Kill", 1, -1, 0, shot(ai("FloodElite", 72, 300)))
    plain.raise("Kill", 1, -1, 0, shot(ai("FloodElite", 72, 301)))
    plain.raise("death", -1, 1, 0, { attacker = ai("Hunter", 73) })
    plain.poll(0.6)
    local outgoing = assert(feedRow(plain, "You", "Flood Elite x2"))
    local incoming = assert(feedRow(plain, "Hunter", "You"))
    eq(plain.feed["FeedTailAvatar" .. outgoing .. "Box"].visibility, 1)
    eq(plain.feed["FeedLeadAvatar" .. incoming .. "Box"].visibility, 1)

    -- Distinct actors can point to one simulation object. Signed and
    -- unsigned spellings agree. The same slot with a new salt is a new life.
    local signals = runHUD("slayer", false, nil, nil, nil, { pve = "grouped" })
    for _ = 1, 4 do signals.poll() end
    signals.raise("Kill", 1, -1, 0, shot(ai("Grunt", 80, -2147483646)))
    signals.raise("Kill", 1, -1, 0, shot(ai("Grunt", 81, 0x80000002)))
    signals.raise("Kill", 1, -1, 0, shot(ai("Grunt", 81, 0x80010002)))
    for _, name in ipairs({ "kill_grunt", "kill_infantry_comm", "kill_enemy_infantry" }) do
        signals.raise(name, 1, -1, 0, shot(nil))
    end
    -- A valid chain without a body is diagnostic only.
    for _, name in ipairs({ "Kill", "kill_elite", "kill_enemy_leader", "kill_leader_comm" }) do
        signals.raise(name, 1, -1, 0, shot(nil))
    end
    signals.poll(0.05)
    assert(feedHas(signals, "You", "Grunt x2"))
    assert(not feedHas(signals, "You", "Elite"))
    local hints = command(signals, " check", true)
    assert(hints:find("1 Grunt   1 Elite   0 specialist   /   1 without", 1, true), hints)
    assert(chatWidget(signals).ChatText8.text:find("1 repeat kills", 1, true))
    -- Synthetic pairing only. The snapshot keeps the actor and the sequence
    -- independent. The hub test reads the same exact file as its input.
    signals.raise("Kill", 1, -1, 0, shot(ai("Hunter", 82, 32), 0))
    signals.raise("kill_enemy_specialist", 1, -1, 0, shot(nil, 0))
    signals.raise("kill_specialist_comm", 1, -1, 0, shot(nil, 0))
    signals.raise("Kill", 1, -1, 0, shot(ai("Elite", 83, 33)))
    for _, name in ipairs({ "kill_elite", "kill_enemy_leader", "kill_leader_comm" }) do
        signals.raise(name, 1, -1, 0, shot(nil))
    end
    signals.poll(0.05)
    eq(signals.file("pve_check%.json"), nil)
    assert(command(signals, " save"):find("Saved local", 1, true))
    local snapshot = assert(signals.file("pve_check%.json"))
    eq(snapshot, (bytes("hub/src/app/docs/firefight/check-example.json"):gsub("\r\n", "\n")), "HUD to hub contract")
    eq(signals.file("match_outbox%.txt"), nil)
    command(signals, " off")
    assert(command(signals, " check"):find("feed off", 1, true))
    command(signals, " all")
    assert(command(signals, " check"):find("0 Grunt   0 Elite", 1, true))
    assert(command(signals, " save"):find("Saved local", 1, true))
    assert(signals.file("pve_check%.json"):find('"families":[]', 1, true), "replaced with cleared totals")
    local readonly = runHUD("slayer", false, nil, nil, nil, { pve = "all", readonly = true })
    for _ = 1, 4 do readonly.poll() end
    readonly.incident("Kill", 1, -1, 0, shot(ai("Elite", 44)))
    assert(command(readonly, " save", true):find("Could not save", 1, true))
    assert(command(readonly, ""):find("Elite x1", 1, true))

    -- Compare the normal results and messages for identical matches with
    -- and without observation, including a registered bot with the same body.
    local function replay(mode)
        local game = runHUD("slayer", false, nil, nil, nil, { pve = mode })
        for _ = 1, 4 do game.poll() end
        local named, alive = ai("Grunt", 102), true
        game.bots.active = function() return true end
        game.bots.seatOf = function(actor) if alive and actor == named then return game.bots.BASE end end
        game.bots.died = function() alive = false end
        game.burst({
            { "Kill", 1, -1, 0, shot(named) },
            { "Kill", 1, -1, 0, shot(ai("Grunt", 103)) },
            { "Kill", 1, 2, 0, shot(nil) },
            { "death", 1, 2, 0 },
        })
        eq(alive, false)
        eq(feedHas(game, "You", "Grunt"), mode == "grouped")
        assert(not feedHas(game, "You", "Grunt x2"))
        game.raise("death", -1, 1, 0, { attacker = ai("Elite", 104) })
        game.raise("Kill", 0, 1, 0, shot(nil))
        game.poll(0.6)
        assert(feedHas(game, "Alpha", "Bravo") and not feedHas(game, "Elite", "You"))
        command(game, " check", true) -- advance both simulations by the same amount
        if mode == "grouped" then
            assert(chatWidget(game).ChatText6.text:find("1 bot events excluded", 1, true))
        end
        local result, relay = finishReplay(game)
        assert(result:find("\nplayer\tBravo\t2\t2\t1\t", 1, true), result)
        return result, relay
    end
    local off, offMessages = replay("off")
    local on, onMessages = replay("grouped")
    eq(on, off, "standings identical")
    eq(onMessages, offMessages, "relay identical")
    print("Multiplayer UI: local AI rows, death attribution, grouping, privacy and separate scoring")
end

-- An ordered chain can corroborate one kill. A marker, an adjacent victim
-- or a display relay cannot stand in for that chain. The lookahead is bounded.
do
    local inspect = dofile("mods/MJOLNIRHud/Scripts/pve.lua")
    inspect.init(Icons)
    local function event(name, patch)
        local e = { name = name, at = 1, cause = 3, effect = -1, damage = DT .. "FragGrenade", modifier = 0 }
        for k,v in pairs(patch or {}) do e[k] = v end
        return e
    end
    local function scan(patch, filler)
        local stream = { event("kill") }
        for _ = 1, filler or 0 do stream[#stream+1] = event("grenades_comm") end
        stream[#stream+1] = event("kill_enemy_specialist", patch)
        stream[#stream+1] = event("kill_specialist_comm", { at = 1.010 })
        return inspect.signal(stream, 1)
    end
    eq(scan({}, 8), "specialist")
    eq(scan({}, 9), nil)
    for _,bad in ipairs({{cause=1}, {effect=0}, {at=1.011}, {at=0.99}, {modifier=1}, {damage=DT.."Needler"}, {relayed=true}}) do
        eq(scan(bad), nil)
    end
    for _, name in ipairs({ "kill", "kill_betrayal", "player_spawn", "suicide", "death", "round_over", "game_over" }) do
        eq(inspect.signal({event("kill"),event(name),event("kill_enemy_specialist"),event("kill_specialist_comm")},1),nil)
    end
    local stream = {event("kill"), event("kill_elite"), event("kill_enemy_leader"), event("kill_leader_comm"),
        event("kill"), event("kill_grunt"), event("kill_infantry_comm"), event("kill_enemy_infantry")}
    eq(inspect.signal(stream,1),"elite")
    eq(inspect.signal(stream,5),"grunt")
    stream[9] = event("kill_elite")
    eq(inspect.signal(stream,5),nil,"conflicting markers")
    stream[1].cause = -1
    eq(inspect.signal(stream,1),nil,"no player cause")
end
print("Multiplayer UI: slash commands in a match, on the host and a client")

-- The widget classes load in the main menu, once a session, one a poll, after
-- the menu has had its 5 s: a blocking load at a match's start waits for the
-- map's own loads (977 ms on a host, 2026-12-02).
do
    local menu = runHUD("slayer")
    local before = #menu.loads
    menu.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend")
    for _ = 1, 4 do menu.poll() end -- 4.4 s in the menu
    eq(#menu.loads, before, "the menu's own loads go first")
    for _ = 1, 12 do menu.poll() end
    local loaded = {}
    for i = before + 1, #menu.loads do loaded[#loaded + 1] = menu.loads[i]:match("([%w_]+)_C$") end
    eq(table.concat(loaded, " "), "WBP_MJOLNIRKillFeed WBP_MJOLNIRScoreboard WBP_MJOLNIRChat WBP_MJOLNIRWarfareZones "
        .. "WBP_MJOLNIRTacticalMap WBP_MJOLNIRPodium", "each class once, in order")
    menu.setWorld("World /Game/Levels/Halo1/Solo/DCN/DCN.DCN")
    menu.poll()
    menu.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend")
    local after = #menu.loads
    for _ = 1, 12 do menu.poll() end
    eq(#menu.loads, after, "once a session")
end
-- The podium's stage follows them, and the log says how that went.
for said, stage in pairs({
    ["podium: stage loaded in the menu, 0 ms"] = { available = function() return true end, preload = function() return false end },
    ["podium: no stage in this runtime pack, 0 ms"] = { available = function() return false end,
        preload = function() return false, "no Deck" end },
    ["podium: the stage did not load in the menu: boom, 0 ms"] = { available = function() return true end,
        preload = function() return false, "boom" end },
}) do
    stage.new, stage.did = function() return { forget = function() end } end, {}
    local printed = {}
    local menu = runHUD("slayer", false, nil, nil, nil, { podium = stage, printed = printed })
    menu.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend")
    for _ = 1, 14 do menu.poll() end
    local lines = {}
    for _, line in ipairs(printed) do lines[#lines + 1] = line:match("podium: .*ms") end
    eq(table.concat(lines, "; "), said)
    -- And the command says the same in a match, where there is no podium yet.
    menu.setWorld("World /Game/Levels/Halo1/Solo/DCN/DCN.DCN")
    for _ = 1, 4 do menu.poll() end
    menu.hooks.mjolnir_podium(nil, {}, { Log = function() end })
    local line = printed[#printed]
    assert(line:find("no podium now", 1, true) and line:find(said:match("^podium: (.*), 0 ms$"), 1, true), line)
end
print("Multiplayer UI: the widget classes load in the main menu")

-- The podium at the end of a match, over a stand-in for its stage
-- (podium_stage.lua): the final standings wait for it and are on Tab, the
-- chat stays, and everyone who wants to go on may. test_podium.lua has the
-- rest of podium.lua; without a stage the end is as in the tests above.
do
    local function stage()
        local did = {}
        local self = { did = did }
        local function hud(shown) did.pc.MyHUD = { bShowHUD = shown } end
        self.new = function()
            return { build = function(pc, looks, tint) did.pc, did.looks, did.tint = pc, looks, tint did[#did + 1] = "build" end,
                step = function() return "ready" end, standing = function() return true end, hold = function() end,
                frame = function(pc, dark) did.viewed, did.dark = pc, dark if did[2] ~= 'cut' then did.before = dark end end,
                wide = function() return false end,
                cut = function() did[#did + 1] = "cut" hud(false) return true end,
                returnHud = function() did[#did + 1] = "hud" hud(true) end,
                restore = function() did[#did + 1] = "restore" hud(true) end,
                forget = function(pc) if did.pc then did[#did + 1], did.forgot = "forget", pc end end }
        end
        self.available = function() return true end
        self.preload = function() did.loads = (did.loads or 0) + 1 return did.loads < 3 end
        return self
    end
    local TICK = "/Game/Blueprints/BP_MeteoritePlayerController.BP_MeteoritePlayerController_C:ReceiveTick"
    local function overlay(h)
        for _, w in ipairs(h.widgets) do
            if tostring(rawget(w, "classPath")):find("WBP_MJOLNIRPodium", 1, true) then return w end
        end
    end
    --- A client's word reaches the host's machine.
    local function word(h, text)
        h.hooks["/Script/Engine.PlayerController:ServerExecRPC"]({ get = function() return h.remote end },
            { get = function() return { ToString = function() return text end } end })
    end
    local function ended(client, ui)
        local set = stage()
        ui = ui or {}
        ui.podium = set
        local h = runHUD("team_slayer", client, nil, nil, "Bravo\t0000-b\t𝐁ravo Hub\t0\n", ui)
        h.hold(false)
        h.teams[0], h.teams[1], h.teams[2] = "Red", "Blue", "Blue"
        for i = 0, 2 do h.incident("player_spawn", i, -1, 0) end
        for _ = 1, 4 do h.poll() end
        h.incident("Kill", 1, 0, 0)
        h.incident("round_over", -1, -1, 0)
        if client then hear(h, "MJOLNIR|podium|6.65|0|2") else word(h, "MJOLNIR|podium|here") end
        eq(table.concat(set.did, " "), "build"); eq(#set.did.looks, 3); eq(set.did.tint.B, 1, "the winners' color")
        eq(h.board.visibility, 1, "no standings yet")
        for _ = 1, 16 do h.poll(0.1) end
        eq(table.concat(set.did, " "), "build cut")
        local podium
        for _, w in ipairs(h.widgets) do
            if tostring(rawget(w, "classPath")):find("WBP_MJOLNIRPodium", 1, true) then podium = w end
        end
        eq(podium.Title.text, "BLUE TEAM VICTORY"); eq(podium.Name1.text, "Bravo Hub", "the hub name, in letters the font has"); eq(podium.Tag1.text, "1 KILL   0 DEATHS")
        assert(podium.Avatar1.brush.file:find("av_0000%-b%.png$"), "and the picture"); eq(podium.ChipText.text, "1 - 0")
        assert(podium.Title.font.FontObject.path:find("Font_NormativePro", 1, true))
        assert(podium.z < h.board.z, "under the scoreboard"); eq(set.did.followed, 1, "the markers go at the cut"); eq(set.did.hidden, true)
        eq(h.feed.visibility, 1, "the feed goes with the game's HUD"); eq(h.board.visibility, 1)
        for _ = 1, 8 do h.poll(0.1) end
        h.hold(true) h.poll(0.1)
        eq(h.board.visibility, 3, "the scoreboard is on Tab, HUD or not")
        return h, set.did, podium
    end
    do
        local ui = {}
        local h, did, podium = ended(false, ui)
        podium.FooterRow.desiredWidth = 2000
        ui.language = "es-419"
        h.poll(2.1)
        eq(podium.Title.text, "VICTORIA DEL EQUIPO AZUL")
        eq(podium.Name1.text, "Bravo Hub")
        eq(podium.Tag1.text, "1 BAJA   0 MUERTES")
        eq(podium.FooterRow.scale.X, 0.5)
        eq(podium.FooterRow.pivot.X, 0)
        eq(podium.Votes.text, "1 / 2")
        eq(table.concat(did, " "), "build cut", "keep the running camera and votes")
    end
    local host, did, podium = ended(false)
    local function sent() return host.remote.clock[#host.remote.clock] end
    assert(sent():find("^MJOLNIR MJOLNIR|podium|[%d.]+|1|2$"), sent())
    eq(podium.Votes.text, "1 / 2"); eq(#host.commands, 0)
    word(host, "MJOLNIR|podium|skip")
    host.poll(0.1)
    assert(sent():find("|2|2$"), sent())
    eq(#host.commands, 0, "it goes black first")
    host.poll(0.4)
    eq(#host.commands, 1); assert(host.commands[1]:find("servertravel", 1, true)); eq(did[#did], "hud")
    host.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend") host.poll()
    eq(did[#did], "forget", "nothing of the last map is touched"); eq(did.forgot, did.pc)
    for _ = 1, 20 do host.poll() end
    eq(did.loads, 3, "the stage loads in the menu, a piece a poll")
    -- The map goes and there is no player at first: once more when there is,
    -- for what the stage can only put back with one.
    local empty = { podium = stage() }
    host, did = runHUD("team_slayer", false, nil, nil, nil, empty), empty.podium.did
    host.hold(false) host.incident("round_over", -1, -1, 0)
    for _ = 1, 20 do host.poll(0.1) end
    eq(did[#did], "cut")
    empty.nobody = true host.poll()
    eq(did[#did], "forget"); eq(did.forgot, nil)
    empty.nobody = false host.setWorld("World /Game/Levels/UI/Frontend/Frontend.Frontend") host.poll()
    eq(did.forgot, did.pc)
    host = runHUD("team_slayer", false, nil, nil, nil, { podium = stage() })
    host.hold(false) host.incident("round_over", -1, -1, 0)
    for _ = 1, 40 do host.poll(0.1) end
    assert(sent():find("|0|1$"), "nobody waits for a client that has not said it has one: " .. sent())

    local guest, theirs = ended(true)
    eq(guest.asked[#guest.asked - 1], "MJOLNIR|podium|here"); eq(guest.asked[#guest.asked], "MJOLNIR|podium|skip")
    hear(guest, "MJOLNIR|podium|0.35|2|2")
    eq(theirs[#theirs], "hud"); eq(#guest.commands, 0, "the host does the travelling")

    -- Everyone in the armor they chose, team game or not. A seat has the last
    -- player's until its new one has been on the map: the default until then.
    local worn = stage()
    local late = runHUD("team_slayer", false, nil, nil, nil, { podium = worn, armor = function(seat) return 9 + seat, nil, false end })
    late.hold(false)
    late.teams[0], late.teams[1], late.teams[2] = "Red", "Blue", "Blue"
    for i = 0, 1 do late.incident("player_spawn", i, -1, 0) end
    for _ = 1, 4 do late.poll() end
    late.incident("Kill", 1, 0, 0)
    late.incident("round_over", -1, -1, 0)
    local looks = worn.did.looks
    eq(looks[1].body, "purple_001", "Bravo's"); eq(looks[2].body, "orange_001", "Alpha's")
    eq(looks[3].body, "default", "Charlie has not been on the map")

    -- A client that came in late has the host's tallies, but has not seen a
    -- player who has been dead since; one who only fell has been there.
    for _, back in ipairs({ false, true }) do
        worn = stage()
        late = runHUD("slayer", true, nil, nil, nil, { podium = worn, armor = function(seat) return 9 + seat, nil, false end })
        late.hold(false)
        for _, line in ipairs({ "begin|600.0|0|0|1|0.0", "p|0|5,5,0,4,0,0,-|0|", "p|1|-2,0,0,2,2,0,-|0|", "p|2|9,9,0,3,0,0,-|2|", "end|3" }) do
            hear(late, "MJOLNIR|standings|" .. line)
        end
        if back then hear(late, "MJOLNIR|feed|player_spawn,2,-1,0,0,") end
        late.incident("round_over", -1, -1, 0)
        looks = worn.did.looks
        eq(looks[1].body, back and "blue_001" or "default", "Charlie, dead as this one joined")
        eq(looks[2].body, "orange_001", "Alpha"); eq(looks[3].body, "purple_001", "Bravo, who only fell")
    end

    -- Unknown appearances use CU5's team Mark V sets even without the
    -- optional painter. A free-for-all still gets the model's default.
    local h
    for _, how in ipairs({ { "slayer" }, { "team_slayer" }, { "team_slayer", "armor_paint.lua" } }) do
        local bare = stage()
        h = runHUD(how[1], false, nil, nil, nil, { podium = bare, armor = function() end, lacks = how[2] })
        h.hold(false)
        h.teams[0], h.teams[1], h.teams[2] = "Red", "Blue", "Blue"
        for i = 0, 2 do h.incident("player_spawn", i, -1, 0) end
        h.incident("Kill", 1, 0, 0) h.incident("round_over", -1, -1, 0)
        for i, team in ipairs({ "Blue", "Red", "Blue" }) do
            local want = how[1] == "slayer" and "default" or "MKV_" .. team .. "_001"
            local look = bare.did.looks[i]
            eq(look.body, want, how[1])
            eq(look.head, want, how[1])
            eq(look.paint, nil, "the set supplies the color")
        end
    end

    -- Every frame: the view, the fades and the keys. The hint is for the
    -- device in hand, and the chat stays and keeps its keys to itself.
    local set = stage()
    h = runHUD("team_slayer", false, nil, nil, nil, { podium = set })
    h.hold(false)
    for i = 0, 2 do h.incident("player_spawn", i, -1, 0) end
    h.raise("round_over", -1, -1, 0)
    local frame = assert(h.hooks[TICK], "the frame hook")
    local function drawn() h.wait(0.01) frame({ get = function() return set.did.pc end }) end
    for _ = 1, 30 do if #set.did < 2 then h.poll(0.1) drawn() end end
    eq(table.concat(set.did, " "), "build cut"); eq(set.did.before, 1, "the camera is dark at the cut")
    word(h, "MJOLNIR|podium|here")
    drawn()
    local podium, dark = overlay(h), set.did.dark
    h.wait(0.05) drawn() drawn()
    eq(set.did.viewed, set.did.pc, "the stage sees the player's controller"); assert(set.did.dark < dark, "it fades with the frames")
    set.did.controls.pad = true h.poll(0.1)
    eq(podium.SkipKey.text, "A")
    set.did.controls.pad = false h.poll(0.7)
    h.binds.T() h.poll(0.1)
    eq(h.modes[#h.modes], "ui", "the chat opens")
    h.hold(true) h.poll(0.1)
    eq(podium.Votes.text, "0 / 2", "a key typed into the chat")
    local paused = assert(h.hooks["/Script/BlamEngine.BlamInputProcessorLocalPlayerSubsystem:SetUIActive"])
    for _, on in ipairs({ true, false }) do
        paused(nil, { get = function() return on end }) drawn()
        eq(podium.Root.opacity == 0, on, "nothing of ours lies over the pause menu")
    end

    -- A match that the game itself ended: gone before the game takes everyone
    -- to their own menus (8 s), whatever the announcer still has to say, with
    -- a podium or without.
    for _, mode in ipairs({ "team_slayer", "warfare" }) do
        for _, way in ipairs({ "shown", "none", "alone", "alone, none" }) do
            local set = stage()
            if way:find("none") then set.available = function() return false end end
            local fast = runHUD(mode, false, nil, nil, nil, { podium = set, alone = way:find("alone") ~= nil })
            fast.hold(false)
            for i = 0, 2 do fast.incident("player_spawn", i, -1, 0) end
            fast.raise("multikill_x4", 1, 0, 0)
            fast.raise("game_over", -1, -1, 0)
            local waited = 0
            while #fast.commands == 0 and waited < 12 do fast.poll(0.1) waited = waited + 0.1 end
            assert(waited > 7 and waited < 7.7, mode .. ", " .. way .. ": travels " .. waited .. " s after the game's own end")
        end
    end

    -- The game's HUD says VICTORY or DEFEAT at such an end, in its own way.
    -- That stays off in our matches, on every HUD the game makes, and only
    -- there.
    local ui, outro = { podium = stage() }, nil
    local function newHud()
        local function yes() return true end
        outro = 1
        ui.newHud({ IsValid = yes, IsInViewport = yes, WBP_MatchOutro = { SetRenderOpacity = function(_, o) outro = o end } })
    end
    local played = runHUD("team_slayer", false, nil, nil, nil, ui)
    for _ = 1, 2 do newHud() played.poll() eq(outro, 0) end
    played.setWorld("World /Game/Levels/Halo1/Solo/A30/A30.A30") played.poll()
    newHud() for _ = 1, 3 do played.poll() end
    eq(outro, 1, "a mission keeps it")

    -- Whoever has the HUD off gets no podium.
    local off, printed = stage(), {}
    h = runHUD("team_slayer", false, nil, nil, nil, { podium = off, printed = printed })
    h.hold(false)
    for i = 0, 2 do h.incident("player_spawn", i, -1, 0) end
    h.hooks.mjolnir_podium(nil, {}, { Log = function() end })
    for _ = 1, 80 do h.poll(0.1) end
    off.did.pc.MyHUD = { bShowHUD = false } h.poll(0.1) h.poll(0.1)
    h.hooks.mjolnir_podium(nil, {}, { Log = function() end })
    assert(printed[#printed]:find("no podium now .*: the menu had no time to load the stage"), "the log says why: " .. printed[#printed])
    h.incident("round_over", -1, -1, 0) h.poll(0.1)
    eq(table.concat(off.did, " "), "build cut restore", "only the demo's")
    h.hooks.mjolnir_podium(nil, {}, { Log = function() end })
    off.did.pc.MyHUD = { bShowHUD = true } h.poll(0.1) h.poll(0.1)
    h.hooks.mjolnir_podium(nil, {}, { Log = function() end })
    eq(table.concat(off.did, " "), "build cut restore", "no demo once the match is over")

    -- Tab held through the cut; the second player on this screen.
    local pair = { podium = stage(), split = true, layout = 0, names = { "Bravo", "Player 2" }, indices = { 0, -1 }, localSeat = 0,
        roster = { seats = { [0] = { here = true, user = 0 }, [5] = { here = true, user = 1 } } } }
    h = runHUD("slayer", false, nil, nil, nil, pair)
    h.poll() h.hold(false)
    h.incident("round_over", -1, -1, 0) word(h, "MJOLNIR|podium|here")
    h.hold(true)
    for _ = 1, 16 do h.poll(0.1) end
    eq(h.board.visibility, 3, "Tab is still down"); assert(pair.podium.did.guest, "the second player's markers go too")
    h.hold(false)
    for _ = 1, 8 do h.poll(0.1) end
    eq(overlay(h).Votes.text, "0 / 2")
    pair.guestHeld = true h.poll(0.1) h.poll(0.1)
    eq(overlay(h).Votes.text, "1 / 2", "the second player asks for this screen")

    -- The demo goes back to the match, and changes nothing in it.
    for _, client in ipairs({ false, true }) do
        local set = stage()
        local demo = runHUD("team_slayer", client, nil, nil, nil, { podium = set })
        demo.hold(false)
        for _ = 1, 4 do demo.poll() end
        demo.hooks.mjolnir_podium(nil, {}, { Log = function() end })
        for _ = 1, 80 do demo.poll(0.1) end
        eq(table.concat(set.did, " "), "build cut restore"); eq(#demo.commands, 0); eq(demo.written(), "")
        eq(demo.feed.visibility, 3, "the HUD is back")
    end
end
print("Multiplayer UI: the podium at the end of a match, on the host and a client")
