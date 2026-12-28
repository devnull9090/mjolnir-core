-- One guest on this PC. Unreal owns the views, input and travel. Work on the
-- game thread, from the frontend only. A third local player can hang a match
-- at spawn, and a guest added before a network join can strand the joiner.
-- See docs/fireteam_join_and_cap.md.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Split = {}

local MAPS = "/Script/EngineSettings.Default__GameMapsSettings"
local GAMEPLAY = "/Script/Engine.Default__GameplayStatics"

function Split.options(json, raw, mods, enabledFile, root)
    local ok, data = pcall(json.decode, raw or "")
    local v = ok and type(data) == "table" and type(data.values) == "table" and data.values or {}
    local stock = enabledFile == true
    for line in (mods or ""):gmatch("[^\r\n]+") do
        if line:lower():match("^%s*splitscreenmod%s*:%s*1%f[%D]") then stock = true end
    end
    -- CU5 on the Xbox app can have two menu seats but only one player
    -- in the match (#687). Keep guest removal and local play available.
    local xbox = (root or ""):lower():gsub("/", "\\"):find("\\binaries\\wingdk\\", 1, true)
    local options = {
        enabled = v.split_input ~= "off", keyboard = v.split_input == "keyboard",
        vertical = v.split_layout == "vertical", stock = stock,
    }
    if xbox then
        local function warning()
            options.warning = L("menu.xbox", "Player 2 may get a black screen in Xbox app multiplayer.")
        end
        warning()
        L.onChange(warning)
    end
    return options
end

function Split.new(ui, net, games, options)
    local self = { options = options }
    -- Never retain player controllers. CU5 replaces them (and sometimes
    -- the guest LocalPlayer itself) between the menu and the map.
    local saved, changing, countdown = nil, false, nil

    function self.count()
        local players = ui.localPlayers()
        return players and #players or 0
    end

    function self.active()
        return saved ~= nil or self.count() > 1
    end

    function self.onlineBlock()
        if self.active() then return L("menu.remove_online", "Remove Player 2 in SPLIT SCREEN before playing online.") end
    end

    function self.managed()
        return saved and saved.owned == true or false
    end

    function self.starting()
        countdown = os.clock()
    end

    local function route(on)
        if not on and not saved.routed then return true end
        local ok, why = games.splitPad(on)
        if not ok then
            ui.log("split screen: " .. tostring(why or "controller routing unavailable"))
            return false, L("menu.keyboard_unavailable", "Keyboard + gamepad is unavailable. Update MJOLNIR or use two controllers.")
        end
        saved.routed = on
        return true
    end

    local function restore()
        if not saved then return end
        route(false)
        local maps = StaticFindObject(MAPS)
        if not ui.valid(maps) then return end
        maps.bOffsetPlayerGamepadIds = saved.offset
        maps.TwoPlayerSplitscreenLayout = saved.layout
        maps.bUseSplitscreen = saved.split
        saved = nil
    end

    local function ready()
        if not options.enabled then return L("menu.split_disabled", "Split screen is off in MJOLNIRLobby settings.") end
        if options.stock then return L("menu.disable_stock", "Turn off UE4SS SplitScreenMod in mods.txt and restart to use MJOLNIR split screen.") end
        local pc = ui.playerController()
        if not ui.valid(pc) or pc:GetWorld():GetFName():ToString() ~= "Frontend" or not ui.startupReady() then
            return L("menu.sign_in", "Finish signing in and return to the main menu first.")
        end
        if countdown and os.clock() - countdown < 15 then return L("menu.countdown", "Wait for the countdown to finish.") end
        if ui.shadersCompiling() then return L("menu.shaders", "Wait for Loading Shaders to finish.") end
        if not net.isHost() then return L("menu.leave_fireteam", "Leave the online fireteam before adding a local player.") end
    end

    local function guest(players)
        if not players or #players ~= 2 then return end
        local first, second = players[1], players[2]
        local host, pc = first.PlayerController, second.PlayerController
        if not ui.valid(host) or not ui.valid(pc) or first.ControllerId ~= 0 or second.ControllerId ~= 1 then return end
        local id, hostId, player = ui.addressOf(pc), ui.addressOf(host), ui.addressOf(second)
        local owner = ui.addressOf(first)
        if id and hostId and id ~= hostId and player and player ~= 0 and owner and owner ~= player
            and pc:IsLocalController() and ui.addressOf(pc.Player) == player and ui.addressOf(host.Player) == owner then return pc end
    end

    local function partySize(pc)
        local ok, size = pcall(function() return #pc:GetWorld().GameState.PlayerArray end)
        if ok then return size end
    end

    -- The existing watch also runs in a match. Renew the controller route
    -- only for our two local seats. Pause it through travel, and restore
    -- viewport settings only once the menu confirms the guest is gone.
    function self.sync(frontend)
        if not frontend then countdown = nil end
        if not saved or changing then return end
        if frontend and self.count() == 1 then return restore() end
        if saved.owned and options.keyboard then
            local pc = guest(ui.localPlayers())
            route(pc ~= nil and net.isHost() and partySize(pc) == 2)
        end
    end

    function self.startError(mode)
        local n = self.count()
        if n > 2 then return L("menu.two_only", "Only two local players can start a match. Remove the extra players first.") end
        if n == 2 or saved then
            if mode.forge then return L("menu.no_forge", "Remove Player 2 before starting Forge.") end
            local pc = guest(ui.localPlayers())
            if not pc or not ui.valid(pc.PlayerState) then return L("menu.wait_lobby", "Wait for both local players to reach the lobby.") end
            if not net.isHost() or partySize(pc) ~= 2 then
                return L("menu.no_guests", "Split screen needs two local players and no online guests.")
            end
        end
    end

    function self.guestState()
        local pc = guest(ui.localPlayers())
        if pc and ui.valid(pc.PlayerState) then return ui.addressOf(pc.PlayerState) end
    end

    local function configure(maps)
        -- Unreal menus use the viewport offset. The simulation reads a
        -- separate copy of controller 1, handled by route().
        maps.bUseSplitscreen = true
        maps.bOffsetPlayerGamepadIds = options.keyboard
        maps.TwoPlayerSplitscreenLayout = options.vertical and 1 or 0
    end

    local function change(add)
        local why = ready()
        if why then return false, why end
        local players = ui.localPlayers()
        if not players then return false, L("menu.waiting_local", "Waiting for local players.") end
        local n = #players
        local gameplay = StaticFindObject(GAMEPLAY)
        if not ui.valid(gameplay) then return false, L("menu.local_unavailable", "Local players are unavailable in this build.") end
        if not add then
            if not saved then return false, L("menu.no_local_guest", "MJOLNIR has no local guest to remove.") end
            local pc = guest(players)
            if not pc or not saved.owned or ui.addressOf(players[1]) ~= saved.host then
                return false, L("menu.guest_unknown", "Could not identify Player 2. No player was removed.")
            end
            gameplay:RemovePlayer(pc, true)
            if self.count() ~= 1 then return false, L("menu.still_connected", "Player 2 is still connected. Try again in the main menu.") end
            restore()
            return true, L("menu.guest_left", "Player 2 left. The lobby is private.")
        end
        if n > 1 or saved then return false, L("menu.already_two", "There are already two local players.") end
        if n ~= 1 or players[1].ControllerId ~= 0 or not ui.addressOf(players[1]) then
            return false, L("menu.wait_controller", "Waiting for controller 1.")
        end
        local host = players[1].PlayerController
        if not ui.valid(host) or partySize(host) ~= 1 then
            return false, L("menu.empty_first", "Start with an empty fireteam. Split screen is local only.")
        end
        local maps = StaticFindObject(MAPS)
        if not ui.valid(maps) then return false, L("menu.split_unavailable", "Split-screen settings are unavailable in this build.") end
        saved = { host = ui.addressOf(players[1]), split = maps.bUseSplitscreen,
            offset = maps.bOffsetPlayerGamepadIds, layout = maps.TwoPlayerSplitscreenLayout }
        if options.keyboard then
            local ok, note = route(true)
            if not ok then return false, note end
        end
        configure(maps)
        local created = gameplay:CreatePlayer(host, 1, true)
        local pc = guest(ui.localPlayers())
        if not (pc and ui.valid(created) and ui.addressOf(pc) == ui.addressOf(created)) then
            return false, L("menu.cannot_add", "Could not add Player 2. Check the controllers and try again at the main menu.")
        end
        saved.owned = true
        pcall(function()
            local name = pc.PlayerState:GetPlayerName():ToString()
            if name == "" or name:match("^%d+$") then
                local label = host.PlayerState:GetPlayerName():ToString() == "Player 2" and "Guest 2" or "Player 2"
                host:GetWorld().AuthorityGameMode:ChangeName(pc, label, true)
            end
        end)
        return true, L("menu.guest_joined", "Player 2 joined. Choose Firefight or Multiplayer.")
    end

    function self.change(add)
        if changing then return false, L("menu.wait_change", "Wait for the previous player change.") end
        changing = true
        local ok, done, note = pcall(change, add)
        changing = false
        if saved and self.count() == 1 then
            pcall(restore)
        elseif saved and add and not saved.private then
            if not saved.owned then route(false) end
            -- Withdraw the listing and join code even if UE created a player
            -- but returned an invalid controller. Leave the lobby private.
            games.setPublic(false)
            saved.private = true
        end
        if not ok then
            ui.log("split screen: " .. tostring(done))
            return false, L("menu.cannot_change", "Could not change players. Return to the main menu and try again.")
        end
        return done, note
    end

    function self.toggle(key)
        local why = ready()
        if why then return false, why end
        if self.active() and not self.managed() then return false, L("menu.other_mod", "Another mod controls Player 2.") end
        local maps = saved and StaticFindObject(MAPS)
        if saved and not ui.valid(maps) then return false, L("menu.split_unavailable", "Split-screen settings are unavailable in this build.") end
        if saved and key == "keyboard" then
            local ok, note = route(not options.keyboard)
            if not ok then return false, note end
        end
        options[key] = not options[key]
        if maps then configure(maps) end
        return true
    end

    return self
end

return Split
