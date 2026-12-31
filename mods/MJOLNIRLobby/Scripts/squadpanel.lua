-- MJOLNIR Lobby: the game's fireteam panel past four players.
--
-- The panel at the top right of the main menu (WBP_SquadWidget) lists
-- MeteoriteSquadLobbyViewModel.SquadMembers, which always holds exactly four
-- slots: the players first, then blank INVITE + rows. A fifth player is in
-- the game but never gets a row, and the header reads "n/4". The panel's
-- blueprint rebuilds its list on BackingDataChanged and writes the header in
-- UpdateHeader. After either, and on the lobby's poll, this gives every
-- player in the game state a row, keeps one INVITE + row while there is room
-- and writes the real limit in the header.
--
-- A player the view model left out gets a MeteoritePlayerViewModel of our
-- own: name, platform and player state are all the row widget reads, and its
-- player menu acts on that player state (docs/fireteam_join_and_cap.md).
--
-- Each player row shows the player's hub account in place of their Steam or
-- Xbox name once MJOLNIRLobby knows it (SquadPanel.names,
-- docs/player_identity.md). The game's view model rewrites its rows' names
-- every few seconds, and each row widget writes its NameText again in
-- OnBackingDataChanged, so the row's text is set after that, every time; the
-- view model and the list are left as they are.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local SquadPanel = {}

local WIDGET = "/Game/UI/Shared/Widgets/Squad/WBP_SquadWidget.WBP_SquadWidget_C"
local ROW_WIDGET = "/Game/UI/Shared/Widgets/Squad/WBP_SquadPlayerListViewItem.WBP_SquadPlayerListViewItem_C"
local PLAYER_VIEW_MODEL = "/Script/Meteorite.MeteoritePlayerViewModel"
local ITEM = "/Script/Meteorite.MeteoriteSquadLobbyViewItemData"
local ROW_PLAYER, ROW_BLANK = 0, 2

local ours = {}       -- list item address -> true, for the rows added here
local hooked = false
local hubName = nil   -- fn(in-game name) -> hub name or nil

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v
end

local function addressOf(o)
    local ok, a = pcall(function() return o:GetAddress() end)
    return ok and a or nil
end

local function nameOf(ps)
    local ok, n = pcall(function() return ps:GetPlayerName():ToString() end)
    return ok and n or nil
end

--- A player row widget's name: the hub account of its player, once known.
local function nameRow(entry)
    if not hubName then return end
    pcall(function()
        local ps = entry.SquadLobbyViewItemData.PlayerViewModel.PlayerState
        local hub = hubName(nameOf(ps) or "")
        if hub and entry.NameText:GetText():ToString() ~= hub then entry.NameText:SetText(FText(hub)) end
    end)
end

--- The panel on screen. FindFirstOf returns the class default, whose
--- sub-widgets are null; the live one is outered to the transient package.
--- The panel and its view model are kept with the world they were found in
--- (SquadPanel.worldAddress, from main.lua): FindAllOf and FindFirstOf each
--- walk every object, ~20 ms, and the refresh ran every 1.5 s on every menu
--- (#232). Without a world to compare (the tests) nothing is kept.
local kept = nil

-- Leaving a fireteam can replace the client lobby with the main layout
-- in the same world. The old squad widget stays valid until collection.
-- Check its owning screen, since the panel itself can be hidden for setup.
local function activePanel(widget)
    if not valid(widget) then return false end
    local ok, active = pcall(function()
        local tree = widget:GetOuter()
        local screen = valid(tree) and tree:GetOuter()
        return valid(screen) and screen:IsActivated()
    end)
    return ok and active
end

local function liveWidget()
    for _, w in ipairs(FindAllOf("WBP_SquadWidget_C") or {}) do
        if valid(w) and w:GetFullName():find("/Engine/Transient", 1, true) and activePanel(w) then return w end
    end
    return nil
end

local function widgetAndModel()
    local world = SquadPanel.worldAddress and SquadPanel.worldAddress()
    if kept and world and kept.world == world and activePanel(kept.widget) and valid(kept.vm) then
        return kept.widget, kept.vm
    end
    kept = nil
    local widget = liveWidget()
    if not widget then return nil end
    local vm = FindFirstOf("MeteoriteSquadLobbyViewModel")
    if valid(vm) and world then kept = { widget = widget, vm = vm, world = world } end
    return widget, vm
end

local function players(widget)
    local out = {}
    pcall(function()
        widget:GetWorld().GameState.PlayerArray:ForEach(function(_, e)
            local ps = e:get()
            if valid(ps) then out[#out + 1] = ps end
        end)
    end)
    return out
end

-- A row's widget class travels with its item, in a native field the view
-- model fills in; the list's EntryWidgetClass is only the fallback for an
-- item without one, read whenever the list gets round to building the row.
-- So a player row is constructed from one of the view model's own player
-- items as its template, which carries the class, and the fallback is held
-- at the blank class for the INVITE + rows built here.

local function addPlayerRow(list, vm, ps, template, platform)
    local pvm = StaticConstructObject(StaticFindObject(PLAYER_VIEW_MODEL), vm)
    pvm.DisplayName = nameOf(ps) or "?"
    pvm.PlayerState = ps
    pvm.bIsLeader = false
    if platform then pvm.PlatformType = platform end
    local item = StaticConstructObject(StaticFindObject(ITEM), list, FName("None"), 0, 0, false, false, template)
    item.FireteamRowType = ROW_PLAYER
    item.PlayerViewModel = pvm
    item.MuteDelegateBoundPlayerViewModel = pvm
    list:AddItem(item)
    ours[addressOf(item)] = true
    return pvm
end

local function addBlankRow(list, vm)
    local item = StaticConstructObject(StaticFindObject(ITEM), list)
    item.FireteamRowType = ROW_BLANK
    list.EntryWidgetClass = vm.BlankWidgetClass
    list:AddItem(item)
    ours[addressOf(item)] = true
end

-- The online invite panel belongs to the layout behind the local setup
-- screen. Leave it alone in ADD PLAYERS, where online invites are useful.
-- Back can close setup without going through one of our buttons, so use
-- the existing panel refresh to restore the same widget's visibility.
local hidden
function SquadPanel.hideInvites(screen)
    local widget = widgetAndModel()
    if not widget or not valid(screen) then return end
    local id = addressOf(widget)
    local visibility = hidden and hidden.id == id and hidden.visibility or widget:GetVisibility()
    hidden = { screen = screen, id = id, visibility = visibility }
    widget:SetVisibility(1)
end

--- Bring the panel up to date with the game state, for a fireteam of `size`.
function SquadPanel.refresh(size)
    local widget, vm = widgetAndModel()
    if not (widget and valid(vm)) then return end
    if hidden then
        if hidden.id == addressOf(widget) then
            if valid(hidden.screen) and hidden.screen:IsActivated() then return end
            if widget:GetVisibility() == 1 then widget:SetVisibility(hidden.visibility) end
        end
        hidden = nil
    end
    local list = widget.SquadListView
    if not valid(list) then return end
    local everyone = players(widget)
    if #everyone == 0 then return end
    local present = {}
    for _, ps in ipairs(everyone) do present[addressOf(ps)] = true end

    -- The rows as they stand. Player rows count by player state and by name
    -- (the view model's player state can be a previous world's). The view
    -- model's rows come first; ours go when their player has left or the
    -- view model shows that player itself.
    local rows = {}
    local models = SquadPanel.voice and {}
    for i = 0, list:GetNumItems() - 1 do
        local item = list:GetItemAt(i)
        if valid(item) then
            local row = { item = item, mine = ours[addressOf(item)], kind = item.FireteamRowType }
            if row.kind == ROW_PLAYER then
                local pvm = item.PlayerViewModel
                local ps = valid(pvm) and pvm.PlayerState
                row.key = valid(ps) and addressOf(ps) or nil
                if models and row.key and (not row.mine or not models[row.key]) then
                    models[row.key] = addressOf(pvm)
                end
                pcall(function() row.name = pvm.DisplayName:ToString() end)
                pcall(function() row.platform = pvm.PlatformType end)
            end
            rows[#rows + 1] = row
        end
    end
    local shown, shownName, blanks, stale, removeBlanks, template, platform = {}, {}, 0, {}, {}, nil, nil
    for _, row in ipairs(rows) do
        if row.kind == ROW_PLAYER and not row.mine then
            if row.key then shown[row.key] = true end
            if row.name then shownName[row.name] = true end
            template, platform = template or row.item, platform or row.platform
        end
    end
    for _, row in ipairs(rows) do
        if row.kind == ROW_PLAYER and row.mine then
            if row.key and present[row.key] and not shown[row.key] and not shownName[row.name or ""] then
                shown[row.key] = true
                if row.name then shownName[row.name] = true end
            else
                stale[#stale + 1] = row.item
            end
        elseif row.kind == ROW_BLANK then
            blanks = blanks + 1
            if row.mine or #everyone >= size then removeBlanks[#removeBlanks + 1] = row.item end
        end
    end

    local missing = {}
    for _, ps in ipairs(everyone) do
        if not shown[addressOf(ps)] and not shownName[nameOf(ps) or ""] then missing[#missing + 1] = ps end
    end
    if not template then missing = {} end
    for _, item in ipairs(stale) do
        list:RemoveItem(item)
        ours[addressOf(item)] = nil
    end
    -- INVITE + stays last. The game's own four-seat list can have blank
    -- invite rows even when a two-seat local party is full.
    if #missing > 0 or #everyone >= size then
        for _, item in ipairs(removeBlanks) do
            list:RemoveItem(item)
            ours[addressOf(item)] = nil
            blanks = blanks - 1
        end
    end
    for _, ps in ipairs(missing) do
        local pvm = addPlayerRow(list, vm, ps, template, platform)
        if models then models[addressOf(ps)] = addressOf(pvm) end
    end
    if blanks == 0 and #everyone < size then addBlankRow(list, vm) end

    -- Share only these already-enumerated live rows with the native HUD
    -- reader. No separate search through all UObjects for voice chat.
    if models then
        local args = {}
        for ps, model in pairs(models) do
            if present[ps] then args[#args + 1], args[#args + 2] = ps, model end
        end
        pcall(SquadPanel.voice, table.unpack(args))
    end

    pcall(function()
        local entries = list:GetDisplayedEntryWidgets()
        for i = 1, #entries do nameRow(entries[i]:get()) end
    end)

    local text = L("menu.fireteam_count", "Fireteam {count}/{max}", { count = #everyone, max = size })
    pcall(function()
        if widget.FireteamHeader:GetText():ToString() ~= text then widget.FireteamHeader:SetText(FText(text)) end
    end)
end

--- Where a player's hub name comes from: fn(in-game name) -> name or nil.
function SquadPanel.names(fn)
    hubName = fn
end

--- Refresh after the panel's own rebuild and header update. The blueprint
--- class loads with the main menu, and RegisterHook on a blueprint class that
--- is not loaded fails silently, so this waits for it. `size` is a number, or
--- a function asked at each refresh (the host's MAX PLAYERS can change).
function SquadPanel.hook(size)
    if hooked or not valid(StaticFindObject(WIDGET)) then return end
    hooked = true
    local function later()
        ExecuteInGameThreadWithDelay(50, function()
            pcall(SquadPanel.refresh, type(size) == "function" and size() or size)
        end)
    end
    for _, fn in ipairs({ "BackingDataChanged", "UpdateHeader" }) do
        pcall(function() RegisterHook(WIDGET .. ":" .. fn, later) end)
    end
    -- A row writes its own name here; ours goes on after.
    for _, fn in ipairs({ "OnBackingDataChanged", "OnListItemObjectSet" }) do
        pcall(function()
            RegisterHook(ROW_WIDGET .. ":" .. fn, function(self)
                local entry = self:get()
                ExecuteInGameThreadWithDelay(0, function() if valid(entry) then nameRow(entry) end end)
            end)
        end)
    end
end

return SquadPanel
