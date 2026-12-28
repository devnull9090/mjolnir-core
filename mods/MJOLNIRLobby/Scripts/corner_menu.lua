-- A small panel attached to the main menu. All actions, including hotkeys,
-- re-check the live menu, so a popup, travel or a different screen wins.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Corner = {}
local PAGE_SIZE = 4

-- Only a finished HUD match is history. The lobby's saved selection can
-- change without playing, and the game's Resume panel belongs to campaign.
local function caption(value, limit)
    if type(value) ~= "string" then return nil end
    value = value:gsub("[%z\1-\32\127]+", " "):match("^ *(.-) *$")
    local length = utf8.len(value)
    if not length or length == 0 then return nil end
    if length > limit then return value:sub(1, utf8.offset(value, limit) - 1) .. "…" end
    return value
end

function Corner.lastMultiplayer(r, now)
    if not r or not r.endedAt or r.endedAt <= 0 or r.endedAt > now then return nil end
    if not r.variant or r.variant == "" or r.variant == "forge" or r.variant == "theater" then return nil end
    local map = caption(r.title, 32) or caption(r.code, 8)
    local mode = caption(L.mode(r.variant, r.modeTitle), 24)
    if map and mode then return L("menu.last_game", "LAST MULTIPLAYER\n{map}   /   {mode}", { map = map, mode = mode }) end
end

function Corner.new(ui, viewClass, api, env)
    local self = {}
    local split, opts = ui.split, ui.split.options
    local view, watching, failedMenu, gamepad, lastMultiplayer, lastLanguage
    local page, number, folded = "menu", 1, false
    local items, first, note, locked = {}, 1
    local nav = ui.navigation
    local shortcut = nav and nav.shortcut("M")

    local function active()
        return not locked and view and view:valid() and env.ready(view.menu)
    end

    local function reset()
        page, number, note = "menu", 1, nil
    end

    local function row(id, label, value, primary)
        return { id = id, label = label, value = value, primary = primary }
    end

    local function options(guest)
        local entries = {}
        if page == "settings" then
            entries[1] = row("sounds", L("menu.sounds", "MENU SOUNDS"), ui.polish.effect("sounds") and L("menu.on", "ON") or L("menu.off", "OFF"))
            entries[2] = row("motion", L("menu.motion", "MENU MOTION"), ui.polish.effect("motion") and L("menu.on", "ON") or L("menu.off", "OFF"))
        else
            if opts.enabled then
                entries[1] = row("split", L("menu.split", "SPLIT SCREEN"), guest and "2 / 2" or "1 / 2")
            end
            if not guest and env.theaterAvailable() then
                entries[#entries + 1] = row("theater", L("ui.theater", "THEATER"), ">")
            end
            entries[#entries + 1] = row("settings", L("menu.mods", "MOD SETTINGS"), ">")
        end
        for _, mod in ipairs(api.list()) do
            if mod.section == page or (mod.section == "solo" and page == "menu" and not guest) then
                entries[#entries + 1] = row("mod:" .. mod.id, mod.label, ">")
            end
        end
        return entries
    end

    local function compose()
        local guest = split.active()
        local backHint = (gamepad and "[B] " or "< ") .. L("ui.back", "BACK")
        if page == "split" then
            return {
                row("back", L("menu.split", "SPLIT SCREEN"), backHint),
                row("keyboard", L("menu.controls", "CONTROLS"), opts.keyboard and L("menu.keyboard_pad", "KEYBOARD + PAD") or L("menu.two_pads", "TWO CONTROLLERS")),
                row("vertical", L("menu.layout", "LAYOUT"), opts.vertical and L("menu.vertical", "SIDE BY SIDE") or L("menu.horizontal", "TOP AND BOTTOM")),
                guest and row("remove", L("menu.remove", "REMOVE PLAYER 2"), gamepad and "[A]" or ui.splitMenu.shortcut(false))
                    or row("add", L("menu.add", "ADD PLAYER 2"), gamepad and "[A]" or ui.splitMenu.shortcut(true), true),
            }, guest and 2 or 4
        end
        local settings = page == "settings"
        local hint = folded and guest and "2 / 2   " or gamepad and (folded and L("menu.expand", "EXPAND") or L("menu.collapse", "COLLAPSE")) .. "   "
            or shortcut and "CTRL+M   " or ""
        local rows = { settings and row("back", L("menu.mods", "MOD SETTINGS"), backHint)
            or row("fold", "MJOLNIR", hint .. (folded and "+" or "-")) }
        if folded then return rows, 1 end
        local entries = options(guest)
        local pages = math.ceil(#entries / PAGE_SIZE)
        number = math.min(number, pages)
        for i = (number - 1) * PAGE_SIZE + 1, math.min(number * PAGE_SIZE, #entries) do
            rows[#rows + 1] = entries[i]
        end
        if pages > 1 then rows[#rows + 1] = row("more", L("menu.next_page", "NEXT PAGE"), number .. " / " .. pages) end
        return rows, 2
    end

    local function draw()
        items, first = compose()
        local message = note or (page == "split" and opts.warning)
            or (page == "settings" and L("menu.session", "MJOLNIR menus   /   This session") or nil)
        local history = page == "menu" and not folded and not message and lastMultiplayer or nil
        view:draw(items, message, first, env.multiplayer(view.menu), history)
    end

    local function back()
        if page == "menu" then
            note = nil
            draw()
            view:restore()
        else
            local from = page
            reset()
            draw()
            for i, spec in ipairs(items) do
                if spec.id == from then view:focus(i) break end
            end
        end
        ui.polish.sound("Back")
    end

    -- Shortcut changes and the visible Add / Remove row land on the
    -- selected mode. Never push the classic lobby over a Firefight choice.
    function self.changed(errorText)
        if not active() then return end
        reset()
        note = errorText
        if note then folded = false end
        draw()
        if not note then view:restore() end
    end

    local function activate(owner, index)
        if owner ~= view or not active() or not items[index] then return end
        local id = items[index].id
        if ui.shadersCompiling() then return end
        note = nil
        if id == "back" then return back() end
        if id == "fold" then
            folded = not folded
            number = 1
        elseif id == "more" then
            number = number % math.ceil(#options(split.active()) / PAGE_SIZE) + 1
        elseif id == "split" or id == "settings" then
            if id == "split" and (opts.stock or (split.active() and not split.managed())) then
                return ui.splitMenu.open(false)
            end
            page, number = id, 1
        elseif id == "theater" then
            if not split.active() and env.theaterAvailable() then
                if env.theater() then return end
                note = L("menu.theater_error", "Could not open Theater. Check the MJOLNIR Theater installation.")
            end
        elseif id == "add" or id == "remove" then
            local ok, why = ui.splitMenu.change(id == "add")
            if ok then return self.changed() end
            note = why
        elseif id == "keyboard" or id == "vertical" then
            local ok, why = split.toggle(id)
            if not ok then note = why end
        elseif id == "sounds" or id == "motion" then
            ui.polish.effect(id, not ui.polish.effect(id))
        elseif id:sub(1, 4) == "mod:" then
            if api.request(id:sub(5), split.active()) then
                reset()
                draw()
                view:restore()
                return
            end
            note = L("menu.action_unavailable", "This mod action is no longer available.")
        end
        draw()
        for i, spec in ipairs(items) do
            if spec.id == id and id ~= "more" and id ~= "fold" then view:focus(i) return end
        end
        view:focus(first)
    end

    local function toggle()
        if view:hasFocus() then return back() end
        view:remember()
        folded = false
        reset()
        draw()
        view:focus(first)
    end

    -- CommonUI handles movement and accept. It forgets the selected
    -- main button as soon as focus crosses to another group, and Back
    -- is unbound on this screen. Only sample Back while the corner has
    -- focus. No controller polling under another screen or during play.
    local function stopWatching()
        if watching and nav then nav.press(ui.addressOf(view.menu), false) end
        watching = nil
        api.host(false)
    end

    local function watch()
        if watching then return end
        local owner, previous, focused = view, nil, false
        local id = ui.addressOf(owner.menu)
        api.host(true)
        local function sample()
            if not active() then return end
            local press = nav and nav.press(id, true)
            if shortcut and press == "corner" then toggle()
            elseif press == "add" or press == "remove" then ui.splitMenu.press(press) end
            local pad = owner:gamepad()
            if pad ~= gamepad then
                gamepad = pad
                draw()
            end
            if owner:hasFocus() then
                local managed = split.managed()
                local down = env.back(managed and opts.keyboard, managed)
                if down and previous == false then back() end
                previous, focused = down, true
                return 32
            end
            owner:remember()
            if focused and (page ~= "menu" or note) then reset() draw() end
            previous, focused = nil, false
            return 40
        end
        local function tick()
            if watching ~= tick then return end
            local ok, delay = pcall(sample)
            if ok and delay then return ExecuteInGameThreadWithDelay(delay, tick) end
            stopWatching()
            if not ok then ui.log("corner focus: " .. tostring(delay)) end
        end
        watching = tick
        tick()
    end

    -- Driven by the existing menu watch, activation and shader callbacks.
    function self.sync(menu, compiling)
        if not ui.valid(menu) or not env.ready(menu) then return end
        -- The shader and install progress bar occupies this same corner.
        -- Do not construct a panel over it, or leave an existing one active.
        if compiling then
            if not locked then
                locked = true
                stopWatching()
                if view and view:valid() then view:show(false) end
            end
            return
        end
        if not view or not view:valid() or ui.addressOf(view.menu) ~= ui.addressOf(menu) then
            if failedMenu and ui.valid(failedMenu) and ui.addressOf(menu) == ui.addressOf(failedMenu) then return end
            if view then
                stopWatching()
                view:release()
            end
            view = nil
            local ok, built = pcall(viewClass.new, ui, menu, activate)
            if not ok then
                failedMenu = menu
                ui.log("corner menu unavailable: " .. tostring(built))
                return
            end
            view, failedMenu = built, nil
            ui.log("MJOLNIR corner attached")
        end
        if locked then view:show(true) end
        locked = false
        if not watching or lastLanguage ~= L.language then
            lastLanguage = L.language
            reset()
            gamepad = view:gamepad()
            -- Once per return to the menu. No disk reads in the focus loop.
            local ok, result = pcall(env.lastMatch)
            lastMultiplayer = ok and Corner.lastMultiplayer(result, os.time()) or nil
        end
        draw()
        watch()
    end

    return self
end

return Corner
