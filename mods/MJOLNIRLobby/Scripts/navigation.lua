-- The cooked screens use UButtons, not the CommonButtons in the main
-- menu. Slate can move their focus without painting it and CU5 sometimes
-- consumes Accept. Keep native movement and mouse clicks, fill in only
-- missing activation, previews, focus feedback and section shortcuts.
local locale = rawget(_G, "MJOLNIRLocale")
local L = locale or function(_, english) return english end
local Nav = {}
local FOCUSED = { R = .18, G = 1, B = 1, A = 1 }
local NORMAL = { R = 1, G = 1, B = 1, A = 1 }
local FIELDS = { mapselect = "SearchBox", theater = "SearchBox", findgames = "CodeBox", report = "ReportText" }
-- The panels drawn over a screen, topmost first: the widget that shows one,
-- its page, what Back sends, and the events it takes.
local REPORT = { widget = "Report", page = "report", back = "report_cancel", takes = { "^report_", "^reason:" } }
local MODALS = {
    lobby = { REPORT, { widget = "PlayerCard", page = "card", back = "pcard_dismiss", takes = { "^pcard_" } } },
    postgame = { REPORT },
}
local NONE = {}

-- The native reader remembers one press between menu frames. It runs on
-- the game's window thread and never enters Lua from UE4SS's input thread.
local presses = { "enter", "escape", "right_click", "corner", "add", "remove" }

-- A screen of another mod (MJOLNIRArmory) brings what differs from the
-- Lobby's own as fields of its page table, beside the groups:
--   field      the text box that Y goes to
--   modals     as MODALS above; `inline` leaves the rest of the screen usable
--   hints(pad) a list of { key, act }, over hintCount footer chips
--   keys       { key, down, up }: events for buttons with a use of their own
--   releases   a set of events that a box or a panel does not hold back
--   neighbors(key, pick)  the row up, down, left and right of one
-- A text row may have a `limit` in bytes.

local function child(screen, key)
    return screen[key]
end

local function visible(ui, widget)
    return ui.valid(widget) and widget:IsVisible() and widget:GetIsEnabled()
end

local function shown(ui, screen, key)
    local ok, widget = pcall(child, screen, key)
    return ok and visible(ui, widget)
end

local function put(ui, screen, key, value)
    local ok, w = pcall(child, screen, key)
    if ok and ui.valid(w) then w:SetText(FText(value)) end
end

local function hints(ui, screen, page, pad, own)
    if own and own.hints then
        local list = own.hints(pad)
        for i = 0, (own.hintCount or #list) - 1 do
            local hint = list[i + 1]
            put(ui, screen, "HintKey" .. i, hint and hint[1] or "")
            put(ui, screen, "HintAct" .. i, hint and hint[2] or "")
            local ok, chip = pcall(child, screen, "Hint" .. i)
            if ok and ui.valid(chip) then chip:SetVisibility(hint and 3 or 1) end
        end
        return
    end
    local extended = page == "lobby" or page == "theater"
    local edit = FIELDS[page] and pad
    put(ui, screen, "HintKey0", pad and "A" or "ENTER")
    put(ui, screen, "HintAct0", L("ui.select", "SELECT"))
    if extended then
        put(ui, screen, "HintKey1", page == "lobby" and (pad and "X" or "F1 / RMB") or (pad and "Y" or "PGUP / PGDN"))
        put(ui, screen, "HintAct1", page == "lobby" and L("ui.profile", "PLAYER PROFILE") or (pad and L("menu.search", "SEARCH") or L("menu.section", "SECTION")))
    elseif page == "card" or page == "report" then
        put(ui, screen, "HintKey2", "")
        put(ui, screen, "HintAct2", "")
    end
    local last = extended and 2 or 1
    put(ui, screen, "HintKey" .. last, pad and "B" or "ESC")
    local back = page == "download" and L("ui.cancel", "CANCEL") or page == "settings" and L("ui.done", "DONE") or page == "postgame" and L("ui.lobby", "LOBBY") or L("ui.back", "BACK")
    local sections = (pad and "LB/RB  " or "PGUP/PGDN  ") .. L("menu.section", "SECTION")
    if page == "theater" or page == "postgame" then
        sections = (pad and sections .. "     VIEW+X" or "F7") .. "  " .. L("menu.focus_share", "FOCUS SHARE")
    elseif page == "download" then sections = "" end
    if edit and page ~= "theater" then sections = "Y  " .. (page == "mapselect" and L("menu.search", "SEARCH") or L("menu.type", "TYPE")) .. "     " .. sections end
    put(ui, screen, "HintAct" .. last, back .. "          " .. sections)
end

-- Keep the object handles for one screen only. Visibility and enabled state
-- are checked again every time a row is reached, including its ancestors.
local function collect(ui, screen, groups)
    local entries = {}
    for _, group in ipairs(groups) do
        for _, spec in ipairs(group) do
            local ok, w = pcall(child, screen, spec.key)
            if ok and ui.valid(w) then
                local entry = { spec = spec, widget = w, i = #entries + 1 }
                if spec.parent then
                    local found, parent = pcall(child, screen, spec.parent)
                    if found and ui.valid(parent) then entry.parent = parent end
                end
                entries[#entries + 1] = entry
            end
        end
    end
    return entries
end

local function available(ui, entry)
    if not entry or not visible(ui, entry.widget) or (entry.parent and not visible(ui, entry.parent)) then return false end
    -- A joining player sees host-only tiles as HitTestInvisible.
    if entry.widget:GetVisibility() >= 3 then return false end
    local parent = entry.widget:GetParent()
    while ui.valid(parent) do
        if not parent:IsVisible() or not parent:GetIsEnabled() or parent:GetVisibility() == 3 then return false end
        parent = parent:GetParent()
    end
    return true
end

local function focused(ui, entry)
    return ui.valid(entry.widget) and (entry.widget:HasKeyboardFocus()
        or (entry.spec.text and entry.widget:HasFocusedDescendants()))
end

local function tint(ui, entry, on)
    if entry and not entry.spec.text and ui.valid(entry.widget) then
        entry.widget:SetColorAndOpacity(on and FOCUSED or NORMAL)
    end
end

local function neighbor(ui, entries, from, step, changeSection)
    local start = from and from.i or (step < 0 and 1 or 0)
    local column = from and from.spec.column or "Pick"
    for delta = 1, #entries do
        local entry = entries[(start - 1 + step * delta) % #entries + 1]
        if (not entry.spec.column or entry.spec.column == column)
            and (not changeSection or not from or entry.spec.section ~= from.spec.section)
            and available(ui, entry) then return entry end
    end
end

local function across(ui, entries, entry, step)
    -- Prev/Pick/Next are adjacent in the catalog. Stay on the same row
    -- even if an arrow is disabled or absent in an earlier UI package.
    local first, last = entry.i, entry.i
    local row = entry.spec.parent
    while entries[first-1] and entries[first-1].spec.parent == row do first = first - 1 end
    while entries[last+1] and entries[last+1].spec.parent == row do last = last + 1 end
    for delta = 1, last - first + 1 do
        local target = entries[first + (entry.i - first + delta * step) % (last - first + 1)]
        if available(ui, target) then return target end
    end
end

local function named(ui, entries, key)
    for _, entry in ipairs(entries) do
        if entry.spec.key == key and available(ui, entry) then return entry end
    end
end

local function link(ui, state, entry)
    local before = neighbor(ui, state.entries, entry, -1)
    local after = neighbor(ui, state.entries, entry, 1)
    state.targets = { up = before, down = after }
    if not (before and after) then return end
    if state.own.neighbors then
        local up, down, left, right = state.own.neighbors(entry.spec.key, state.pick)
        before, after = up or before, down or after
        state.targets = { up = before, down = after, left = left, right = right }
        -- With nowhere to go it stays: an earlier link may lead to a row
        -- that has gone since.
        entry.widget:SetNavigationRuleExplicit(0, (left or entry).widget)
        entry.widget:SetNavigationRuleExplicit(1, (right or entry).widget)
    end
    -- Up/down visit every enabled row, even when a refreshed list is
    -- empty. Leave other directions to Slate unless we have a specific target.
    local button = entry.widget
    button:SetNavigationRuleExplicit(2, before.widget)
    button:SetNavigationRuleExplicit(3, after.widget)
    if state.modal then
        state.targets.left, state.targets.right = before, after
        for _, dir in ipairs({ 0, 5 }) do button:SetNavigationRuleExplicit(dir, before.widget) end
        for _, dir in ipairs({ 1, 4 }) do button:SetNavigationRuleExplicit(dir, after.widget) end
    elseif not state.own.neighbors and (entry.spec.column or state.page == "lobby") then
        local left, right
        if entry.spec.column or entry.spec.parent == "MaxPlayersRow" or entry.spec.parent == "ShareRow" then
            left = across(ui, state.entries, entry, -1)
            right = across(ui, state.entries, entry, 1)
        elseif entry.spec.section == 1 then
            state.lastAction = entry.spec.key
            right = named(ui, state.entries, "MapTile")
        elseif entry.spec.key == "ModeTile" then
            left = named(ui, state.entries, "MapTile")
        elseif entry.spec.key == "MapTile" or entry.spec.key == "RulesButton" then
            left = named(ui, state.entries, state.lastAction) or named(ui, state.entries, "Start")
                or named(ui, state.entries, "Invite")
            if entry.spec.key == "MapTile" then right = named(ui, state.entries, "ModeTile") end
        end
        state.targets.left, state.targets.right = left, right
        if left then button:SetNavigationRuleExplicit(0, left.widget) end
        if right then button:SetNavigationRuleExplicit(1, right.widget) end
    end
end

--- `owner` names this instance to the other mods while its screens are up.
function Nav.new(ui, pages, input, keyboard, controls, owner)
    owner = owner or "lobby"
    local self, tracked = {}, {}
    local state, pumping, layout, transition, released
    local lastClick
    local read = ui.readPress
    -- Also used by the main-menu panel and split setup, which have their
    -- own focus loops. An older DLL keeps normal clicks and sampled keys.
    function self.shortcut(key)
        if not read then return false end
        if not IsKeyBindRegistered then return true end
        if not (Key and Key[key] and ModifierKey and ModifierKey.CONTROL) then return false end
        local ok, taken = pcall(IsKeyBindRegistered, Key[key], { ModifierKey.CONTROL })
        return ok and not taken
    end

    function self.press(id, active)
        if not read or not id then return end
        if active and controls and controls.console and controls.console() then
            read(id, false)
            return
        end
        return presses[read(id, active)]
    end

    local function reset()
        input:reset()
        if state then return self.press(state.id, false) end
    end

    local function backHandler()
        -- CommonUI's default Back pops the entire screen. An inline
        -- report, player card or keyboard needs to go away first.
        local nested = state.modal or state.edit ~= nil
        if nested and state.previousBack == nil then
            state.previousBack = state.screen.bIsBackHandler
            state.screen.bIsBackHandler = false
        elseif not nested and state.previousBack ~= nil and not input:down("b") then
            state.screen.bIsBackHandler = state.previousBack
            state.previousBack = nil
        end
    end

    local function changeFocus(entry)
        local was, s = state.focus, state.screen
        if was == entry then return end
        state.pending, state.targets = nil, nil
        input.accept = nil
        tint(ui, was, false)
        state.focus = entry
        if was and was.spec.leave and not was.widget:IsHovered() then s:MJ_Event(was.spec.leave) end
        if not entry then return end
        local spec = entry.spec
        tint(ui, entry, true)
        link(ui, state, entry)
        if spec.scroll then
            local ok, scroll = pcall(child, s, spec.scroll)
            if ok and ui.valid(scroll) then scroll:ScrollWidgetIntoView(entry.widget, false, 0, 0) end
        end
        if spec.preview and not entry.widget:IsHovered() then s:MJ_Event(spec.preview) end
        if not state.modal then state.restore = spec.key end
    end

    local function focus(entry)
        if not entry then return end
        entry.widget:SetFocus()
        changeFocus(entry)
    end

    -- Slate normally moves first. If it swallowed a direction, allow
    -- two samples for native focus to catch up before following our
    -- explicit link. Never race its own repeats or steal a text caret.
    local function move(now, entry, moved)
        local caret = entry.spec.text and input.direction and not input:padDown(input.direction)
        if input.changed or input:down("a") or input:down("b") or caret then
            state.pending, state.native = nil, nil
            return
        end
        if input.direction ~= state.native then state.native = nil end
        if moved then
            state.native = input.direction
            return
        end
        local pending = state.pending
        if pending and input.direction and input.direction ~= pending.dir then
            state.pending = nil
        elseif pending and now >= pending.at then
            state.pending = nil
            link(ui, state, entry)
            local target = state.targets[pending.dir]
            if target and target ~= entry then focus(target); return true end
        end
        if input.move and not state.native and state.targets and state.targets[input.move] then
            state.pending = { dir = input.move, at = now + .05 }
        end
    end

    local function byName(key)
        return named(ui, state.entries, key)
    end

    local function current(now)
        -- A stable focus needs only one Slate query between refreshes.
        -- Recheck its entire parent chain on input and before activation.
        if state.focus and focused(ui, state.focus) then
            if now and not state.relink and input.pad == 0 and input.keys == 0
                and not input.accept and now < (state.verifyAt or 0) then return state.focus end
            state.verifyAt = (now or 0) + .2
            if available(ui, state.focus) then return state.focus end
        end
        for _, e in ipairs(state.entries) do
            if focused(ui, e) and available(ui, e) then return e end
        end
    end

    local function finishEdit(cancel, useKeyboard)
        local edit = state.edit
        if not edit then return end
        keyboard:hide()
        if cancel and ui.valid(edit.field) then edit.field:SetText(FText(edit.original)) end
        state.edit = nil
        backHandler()
        reset()
        focus((useKeyboard and byName(edit.name)) or byName(edit.returnTo) or neighbor(ui, state.entries, nil, 1))
    end

    local function typeText(back)
        local edit = state.edit
        if back then return finishEdit(true) end
        -- Hand a draft back to the normal text box on mouse focus,
        -- physical Enter or disconnect. Never submit it in the handoff.
        if input.slot == -1 or (input:pressed("a") and not input:padDown("a"))
            or edit.field:HasKeyboardFocus() or edit.field:HasFocusedDescendants() then
            return finishEdit(false, true)
        end
        local draft = edit.field:GetText():ToString()
        local value, action = keyboard:edit(input, draft, edit.limit)
        if action == "done" then return finishEdit(false) end
        -- A pasted draft can already exceed the limit. Allow deletion without
        -- silently dropping the tail of the draft on an insertion.
        if value and edit.name == "ReportText" and #value > #draft
            and ui.playerText.forHub(value, ui.playerText.REPORT_LIMIT) ~= value then return end
        if value then edit.field:SetText(FText(value)) end
    end

    local function startEdit(name)
        local target = byName(name)
        if not target then return end
        local field = target.widget
        if name == "ReportText" and field.bIsReadOnly then return end
        state.edit = { name = name, field = field, original = field:GetText():ToString(),
            -- PadKeyboard takes bytes. One UTF-16 unit needs at most three
            -- UTF-8 bytes. The exact report limit is checked on insertion.
            limit = target.spec.limit or name == "ReportText" and ui.playerText.REPORT_LIMIT * 3 or 128,
            returnTo = state.focus and state.focus.spec.key }
        state.pending = nil
        backHandler()
        keyboard:show(state.screen, false, name == "ReportText")
        reset()
    end

    local function leave()
        -- CommonUI can pop the screen before our next sample. The native
        -- reader only needs its address to consume the final Back cue.
        local press = reset()
        if press == "escape" and not state.modal and not state.edit and ui.polish then ui.polish.onEscapeKey() end
        -- IsValid() can outlive the Slate tree. Once CommonUI switches
        -- screens, do not query or repaint anything on the old one.
        if state then
            state.tinted = state.focus and not state.focus.spec.text and state.focus.spec.key
            if state.edit then
                state.panel, keyboard.panel, keyboard.visible = keyboard.panel, nil, false
            end
            state.focus, state.screen, state.edit, state.page = nil, nil, nil, nil
            state.pending, state.native, state.targets, state.entries = nil, nil, nil, nil
            state.own, state.over, state.pick, state.held = nil, nil, nil, nil
        end
        state = nil
    end

    local function choosePage(page, over)
        local returning = state.page ~= nil
        tint(ui, state.focus, false)
        state.focus, state.page, state.modal = nil, page, page ~= state.kind
        state.own, state.over, state.pick = pages[page], over, byName
        state.pending, state.native = nil, nil
        state.entries = collect(ui, state.screen, pages[page])
        backHandler()
        reset()
        hints(ui, state.screen, page, state.pad, state.own)
        local selected = current()
        if not selected or (returning and not state.modal) or (state.pad and selected.spec.text) then
            local entry = not state.modal and byName(state.restore)
            focus(entry or neighbor(ui, state.entries, nil, 1))
        else
            changeFocus(selected)
        end
    end

    -- Whether the panel on top takes an event of its screen.
    local function takes(over, event)
        if over.inline or event == over.back then return true end
        for _, pattern in ipairs(over.takes or NONE) do
            if event:match(pattern) then return true end
        end
        if not over.takes then
            for _, entry in ipairs(state.entries) do
                if entry.spec.action == event then return true end
            end
        end
        return false
    end

    -- Called synchronously from MJ_Event, before the deferred click
    -- handler. A real UButton activation always wins over a sampled one.
    function self.event(screen, event)
        if not state or ui.addressOf(screen) ~= state.id then return true end
        if event:find("hover", 1, true) or event == "search" or event:find(":changed$") or event:find(":committed$") then
            return true
        end
        local main = pages[state.kind]
        if main and main.releases and main.releases[event] then return true end
        input.accept, lastClick, state.activated = nil, os.clock(), true
        if state.edit then return false end
        if state.over and not takes(state.over, event) then return false end
        state.pending = nil
        state.relink = true
        return true
    end

    -- A page's own buttons. One with an `up` event is held.
    local function pressedKey(s)
        for _, own in ipairs(state.own.keys) do
            if input:pressed(own.key) then
                if own.up then state.held = own end
                s:MJ_Event(own.down)
                return true
            end
        end
    end

    -- BP_AddWidget can return before its transition activates the new
    -- screen. Native submenus such as Friends can also cover a mounted
    -- lobby without destroying it. Do not sample input in either case.
    local function sample(now)
        if released or not ui.valid(layout) or not layout:IsInViewport() then return end
        local popup = layout.PopupsStack
        local top = layout.ContentStack:GetActiveWidget()
        local present = ui.valid(top)
        local active = present and tracked[ui.addressOf(top)]
        if not active or not top:IsActivated() then
            leave()
            for _, entry in pairs(tracked) do
                if entry.waiting and now < entry.waiting then return 50 end
            end
            -- The stack can be empty for a few frames during a pop. Its
            -- internal WidgetList contains widgets being torn down then.
            if not present or active then
                transition = transition or now + .5
                if now < transition then return 50 end
            elseif top:GetClass():GetFName():ToString() ~= "WBP_MainMenu_C" then
                return 150
            end
            return
        end
        active.waiting, transition = nil, nil
        if (ui.valid(popup) and ui.valid(popup:GetActiveWidget())) or not top:IsVisible() then
            reset()
            return 100
        end
        if state ~= active then
            leave()
            state, active.screen = active, top
            if ui.polish then ui.polish.armBack(top) end
            if state.tinted then
                local old = top[state.tinted]
                if ui.valid(old) then old:SetColorAndOpacity(NORMAL) end
                state.tinted = nil
            end
            if state.panel then
                keyboard.panel, state.panel = state.panel, nil
                keyboard:hide()
            end
        end
        local s = top
        local route = ui.split.managed() and (ui.split.options.keyboard and 2 or 1) or 0
        local held = input:down("a") or input:down("b")
        if not input:poll(now, route) then reset(); return 80 end
        local press = read and presses[read(state.id, true)]
        if input.changed then press = nil end
        local tap = press == "enter" and not state.activated and not held and not input:down("a") and not input:down("b")
            and not input.move and (not lastClick or now - lastClick > .1) and state.focus
        state.activated = nil
        local back = input:pressed("b") or (press == "escape" and not input:down("b"))
        if press == "escape" and not state.modal and not state.edit and ui.polish then ui.polish.onEscapeKey() end
        if state.previousBack ~= nil then backHandler() end
        if not state.page or now >= state.readDevice then
            state.readDevice = now + .15
            local pad = route ~= 2 and input:isPad(ui.playerController())
            local language = locale and locale.language
            if pad ~= state.pad or state.language ~= language then
                state.pad, state.language = pad, language
                if state.page then hints(ui, s, state.page, pad, state.own) end
            end
        end
        if state.held and not input:down(state.held.key) then
            local up = state.held.up
            state.held = nil
            s:MJ_Event(up)
        end
        if state.edit then typeText(back); return 30 end
        local page, over = state.kind, nil
        for _, modal in ipairs(pages[page].modals or MODALS[page] or NONE) do
            if shown(ui, s, modal.widget) then
                page, over = modal.page, modal
                break
            end
        end
        if state.page ~= page then choosePage(page, over); return 30 end
        if state.modal and back then
            s:MJ_Event(over.back)
            return 30
        end
        if page == "card" and input.voicePressed and input:voicePressed() then
            s:MJ_Event("pcard_voice")
            return 30
        end
        if state.kind == "lobby" and not back then
            if press == "right_click" and (page == "lobby" or page == "card") and ui.rightClick then
                if ui.rightClick(s) then input.accept = nil; return 30 end
            elseif page == "lobby" and (press == "add" or press == "remove") and ui.splitMenu then
                ui.splitMenu.press(press)
                return 30
            end
        end
        local previous, f = state.focus, current(now)
        if not f and (state.modal or state.focus or input.move or input:pressed("a")) then
            f = byName(state.restore) or neighbor(ui, state.entries, nil, 1)
            focus(f)
            input.accept = nil
            return 30
        else
            changeFocus(f)
        end
        if f and state.relink then link(ui, state, f); state.relink = nil end
        if f and move(now, f, previous ~= f) then return 30 end
        if (page == "theater" or page == "postgame") and
            (input:pressed("share") or (input:padDown("view") and input:padPressed("x"))) then
            -- Focus the action for confirmation. A shortcut must never
            -- upload a different film behind a text box or popup.
            focus(byName(page == "theater" and "ShareFilm" or "ShareReplay"))
        elseif input:padPressed("y") and (state.own.field or FIELDS[page]) then
            startEdit(state.own.field or FIELDS[page])
        elseif state.own.keys and pressedKey(s) then
            return 30
        elseif input:pressed("lb") or input:pressed("rb") then
            focus(neighbor(ui, state.entries, f, input:down("rb") and 1 or -1, true))
        elseif f and f.spec.text then
            input.accept = nil
            if input:padPressed("a") then startEdit(f.spec.key) end
        elseif f and input:pressed("x") and f.spec.action:find("^roster_click:") and available(ui, f) then
            s:MJ_Event(f.spec.action)
        else
            local native = f and f.widget:IsPressed()
            local quick = tap and tap == f and not native
            if (input:click(f, native) or quick) and available(ui, f) then
                s:MJ_Event(f.spec.key == "PlayerCardClose" and "pcard_activate_close" or f.spec.action)
            end
        end
        return 30
    end

    local function tick()
        local ok, delay = pcall(sample, os.clock())
        if ok and delay then return ExecuteInGameThreadWithDelay(delay, tick) end
        if not ok then ui.log("menu navigation: " .. tostring(delay)) end
        if state then pcall(leave) end
        if ui.polish then ui.polish.armBack(nil) end
        if controls then controls.capture(owner, false) end
        pumping, tracked, layout, transition = false, {}, nil, nil
    end

    --- Rows came or went without a click: link the focused one again.
    function self.refresh()
        if state then state.relink = true end
    end

    --- The mod's screens are closed. Without this the pump waits, slowly,
    --- for one of them to be on top again.
    function self.release()
        released = true
        tracked = {}
    end

    function self.adopt(screen, kind)
        if not pages[kind] or not ui.valid(screen) then return end
        released = false
        local id = ui.addressOf(screen)
        if not tracked[id] or tracked[id].kind ~= kind then
            tracked[id] = { id = id, kind = kind, waiting = os.clock() + 1 }
        end
        if not pumping then
            if controls then controls.capture(owner, true) end
            layout, pumping = ui.layout(), true
            ExecuteInGameThreadWithDelay(30, tick)
        end
    end
    return self
end

return Nav
