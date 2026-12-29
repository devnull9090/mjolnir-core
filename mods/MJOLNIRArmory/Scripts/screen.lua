-- What the Armory screen shows and does (WBP_MJOLNIRArmory; the widgets are
-- listed in docs/custom_ui.md). Events come in through event(); everything
-- is drawn on a change, and nothing here runs on a clock.
--
-- Nothing is equipped before EQUIP or APPLY LOOK. Choosing a piece changes a
-- draft, and the preview shows all of it, locked pieces too. Only what
-- ownership.resolve() leaves of it can be equipped or shared.
local folder = debug.getinfo(1, "S").source:match("^@(.*[\\/])") or ""
local L = rawget(_G, "MJOLNIRLocale") or dofile(folder .. "Locale.lua").english()
local Fit = dofile(folder .. "text_fit.lua")
local Screen = {}

Screen.CELLS = 24
Screen.SWATCHES = 24
-- How much of a piece is left that does not go with the others.
Screen.OFF = 0.3
local TABS = { TabArmor = "armor", TabHelmet = "helmet", TabWeapons = "weapons", TabLooks = "looks", TabHub = "hub" }
local TAB_ORDER = { "TabArmor", "TabHelmet", "TabWeapons", "TabLooks", "TabHub" }
local TITLE = {
    armor = function() return L("armory.list.armor", "ARMOR SETS") end,
    helmet = function() return L("armory.list.helmet", "HELMETS") end,
    weapons = function() return L("armory.list.weapons", "SKINS") end,
    looks = function() return L("armory.tab.looks", "MY LOOKS") end,
    hub = function() return L("armory.list.hub", "LOOKS") end,
}
local VISIBLE, COLLAPSED, HIDDEN, INERT = 0, 1, 2, 3   -- ESlateVisibility
local PLAIN = { R = 1, G = 1, B = 1, A = 1 }
local CLEAR = "/Game/MJOLNIR/UI/Armory/T_MJArmory_Clear.T_MJArmory_Clear"
local SEARCH_DELAY = 450      -- ms after the last letter
local TURN_IDLE, TURN_HELD = 8, 80    -- degrees a second
local IDLE_BACK = 4000        -- ms after a hand has left the figure
local TURN_DRAG = 400         -- degrees for a drag across the whole picture
local DRAG_MS = 16
local CLOSE = 0.8             -- how near the helmets' own view is, 0..1
local STEPS = { Hue = 1 / 36, Sat = 0.05, Light = 0.05 }     -- of a color's three, a press

local REASON = {
    locked = function() return L("armory.reason.locked", "not yours yet") end,
    unknown = function() return L("armory.reason.unknown", "not in this version of the game") end,
    update = function() return L("armory.reason.update", "needs an update of MJOLNIR to mix helmets") end,
    fixed = function() return L("armory.reason.fixed", "cannot be worn with this set") end,
    failed = function() return L("armory.reason.failed", "could not be equipped") end,
    plain = function() return L("armory.reason.plain", "this armor takes no color of your own") end,
    room = function() return L("armory.reason.room", "too many weapon skins are on to send it as well") end,
}

--- deps: { engine, catalog, ownership, stage, hub, looks, store, paint, changed,
--- hasHints, log, os }. changed() is called when buttons may have come or gone.
function Screen.new(deps)
    local self = {}
    local engine, catalog, ownership = deps.engine, deps.catalog, deps.ownership
    local stage, hub, Looks, store = deps.stage, deps.hub, deps.looks, deps.store
    local paint = deps.paint
    local log, os = deps.log or function() end, deps.os or os
    local valid = engine.valid
    local changed = deps.changed or function() end

    local widget            -- the screen, while it is open
    local parts, drawn      -- its widgets by name; what each last showed
    local fit               -- queues only the affected section for layout
    local states            -- item -> how the player may have it, for drawing
    local v                 -- everything chosen since it was opened
    local epoch = 0         -- of one opening; a late reply for another is dropped
    local shares = 0        -- pictures taken; each has file names of its own
    local slow = true       -- the figure turns by itself; F1 stops it

    ---------------------------------------------------------------- widgets

    local function part(key)
        local w = parts[key]
        if w == nil then
            local ok, found = pcall(function() return widget[key] end)
            w = ok and valid(found) and found or false
            parts[key] = w
        end
        return w and valid(w) and w or nil
    end

    -- Draw only what differs: every call here crosses into the engine.
    local function put(key, value)
        value = value or ""
        if drawn[key .. ".text"] == value then return end
        local w = part(key)
        if w and pcall(function() w:SetText(FText(value)) end) then
            drawn[key .. ".text"] = value
            fit(key)
        end
    end

    -- Update the cooked captions once per opening. Input hints are
    -- separate from the text, including names entered by the player.
    local function hint(key, value)
        local w = part(key)
        if w then pcall(function() w:SetHintText(FText(value)) end) end
    end

    local function captions()
        put("Watermark", L("common.build", "MJOLNIR MULTIPLAYER"))
        -- Older installations without Lobby navigation keep the default
        -- keyboard hints. Otherwise pages.lua supplies per-device actions.
        if not deps.hasHints then
            put("HintAct0", L("armory.hint.select", "SELECT"))
            put("HintAct1", L("armory.hint.back", "BACK"))
        end
        put("Title", L("armory.title", "ARMORY"))
        put("Subtitle", L("armory.subtitle", "YOUR SPARTAN  /  MJOLNIR"))
        put("TabArmorText", L("armory.tab.armor", "ARMOR"))
        put("TabHelmetText", L("armory.tab.helmet", "HELMET"))
        put("TabWeaponsText", L("armory.tab.weapons", "WEAPONS"))
        put("TabLooksText", L("armory.tab.looks", "MY LOOKS"))
        put("TabHubText", L("armory.tab.hub", "HUB"))
        put("SortNewText", L("armory.sort.new", "NEWEST"))
        put("SortLikedText", L("armory.sort.liked", "LIKED"))
        put("PagePrevText", L("armory.previous", "PREVIOUS"))
        put("PageNextText", L("armory.next", "NEXT"))
        put("NameTitle", L("armory.name.title", "NAME THIS LOOK"))
        put("NameOkText", L("armory.save", "SAVE"))
        put("NameCancelText", L("armory.cancel", "CANCEL"))
        put("ApplyLookText", L("armory.apply", "APPLY LOOK"))
        put("SaveLookText", L("armory.save_look", "SAVE LOOK"))
        put("ShareLookText", L("armory.share", "SHARE"))
        put("DeleteLookText", L("armory.delete", "DELETE"))
        put("HueName", L("armory.color.hue", "HUE"))
        put("SatName", L("armory.color.saturation", "SATURATION"))
        put("LightName", L("armory.color.brightness", "BRIGHTNESS"))
        put("HexName", L("armory.color.code", "COLOR CODE"))
        put("SharePanelTitle", L("armory.share.title", "SHARE THIS LOOK ON THE HUB"))
        put("ShareNameTitle", L("armory.share.name", "NAME"))
        put("ShareWhoTitle", L("armory.share.who", "WHO CAN FIND IT"))
        put("SharePublicText", L("armory.share.public", "EVERYONE"))
        put("ShareUnlistedText", L("armory.share.unlisted", "ONLY WITH THE LINK"))
        put("SharePostText", L("armory.share", "SHARE"))
        put("ConfirmPanelTitle", L("armory.confirm.title", "ARE YOU SURE?"))
        put("ConfirmYesText", L("armory.yes", "YES"))
        put("ConfirmNoText", L("armory.no", "NO"))
        hint("SearchBox", L("armory.search", "SEARCH LOOKS"))
        local name = L("armory.name.hint", "LOOK NAME")
        hint("NameBox", name)
        hint("ShareName", name)
    end

    local function show(key, how)
        if drawn[key .. ".vis"] == how then return end
        local w = part(key)
        if w and pcall(function() w:SetVisibility(how) end) then
            drawn[key .. ".vis"] = how
            fit(key)
        end
    end

    --- The light on a chosen button: a widget of its own in the cooked screen,
    --- as a tint on these textured buttons does not show.
    local function light(key, chosen) show(key, chosen and INERT or HIDDEN) end

    --- A picture by asset path, streamed in by the engine; nil clears it.
    local function picture(key, path)
        path = path or CLEAR
        if drawn[key .. ".image"] == path then return end
        local w = part(key)
        if not w then return end
        local ok = pcall(function() w:SetBrushFromSoftTexture(engine.soft(path), false) end)
        drawn[key .. ".image"] = ok and path or nil
    end

    --- A picture from a file on disk. The brush keeps the texture alive.
    local function pictureFile(key, path)
        local w = part(key)
        if not w then return false end
        local ok = pcall(function()
            local lib = engine.object("/Script/Engine.Default__KismetRenderingLibrary")
            local texture = lib:ImportFileAsTexture2D(engine.world(), path)
            assert(valid(texture), "not a picture")
            w:SetBrushFromTexture(texture, false)
        end)
        drawn[key .. ".image"] = ok and path or nil
        return ok
    end

    local function status(text) put("Status", text) end

    local function typed(key)
        local w = part(key)
        local ok, text = pcall(function() return w:GetText():ToString() end)
        return ok and text or ""
    end

    -- The game's own 2:1 picture, in the room between the panels. The cooked
    -- screen has no widget for it: Stage fills the screen and would stretch it.
    local function flat(path)
        if path and not parts.Flat then
            local ok, made = pcall(function()
                local image = StaticConstructObject(engine.object("/Script/UMG.Image"), widget.WidgetTree)
                local slot = widget.Root:AddChildToCanvas(image)
                slot:SetPosition({ X = 900, Y = 480 })
                slot:SetSize({ X = 860, Y = 430 })
                return image
            end)
            parts.Flat = ok and valid(made) and made or false
        end
        -- Its own turn may have left it with its back to the camera.
        if path then if stage.spinning() then stage.face() else stage.spin(0) end end
        if parts.Flat then
            if path then picture("Flat", path) end
            show("Flat", path and INERT or HIDDEN)
        end
        show("Stage", path and HIDDEN or INERT)
    end

    --- Turn slowly while nobody holds the figure and it can be seen.
    local function idle()
        if not (v and v.ready) or v.grab or v.held or v.modal or v.paused or drawn["Stage.vis"] == HIDDEN then return end
        stage.spin(slow and TURN_IDLE or 0)
    end

    --- The same, once whoever turned the figure has had a look at it.
    local function idleSoon()
        v.rest = (v.rest or 0) + 1
        local mine, opened = v.rest, epoch
        engine.after(IDLE_BACK, function()
            if opened == epoch and mine == v.rest then idle() end
        end)
    end

    ---------------------------------------------------------------- choices

    local function stateOf(item)
        local s = states[item]
        if not s then
            s = ownership.state(item)
            states[item] = s
        end
        return s
    end

    local function usable(state) return state == "owned" or state == "lent" end

    local function same(a, b) return (a or ""):lower() == (b or ""):lower() end

    local function nameOf(tag)
        if not tag then return "" end
        local item = catalog.item(tag)
        return item and item.name or catalog.readable(tag:match("[^.]+$"))
    end

    --- The player's own color, if the chosen set can have one.
    local function ownColor()
        return v.color and catalog.tinted(catalog.item(v.set)) and v.color or nil
    end

    local function wornIn(object)
        return catalog.item(v.worn[object]) or catalog.default(object)
    end

    --- The draft as a look document. `what` limits it to one kind.
    local function document(what)
        local doc = { schema_version = 1 }
        if v.set and what ~= "weapons" then doc.armor = { set = v.set, helmet = v.helmet, color = ownColor() } end
        if what ~= "armor" then
            for object, skin in pairs(v.weapons) do
                doc.weapons = doc.weapons or {}
                doc.weapons[object] = skin
            end
        end
        return doc
    end

    --- A document of only what a resolved look holds.
    local function documentOf(r)
        local doc = { schema_version = 1 }
        if r.set then doc.armor = { set = r.set.tag, helmet = r.helmet and r.helmet.tag or nil, color = r.color } end
        for object, item in pairs(r.weapons) do
            doc.weapons = doc.weapons or {}
            doc.weapons[object] = item.tag
        end
        return doc
    end

    local function describeSkipped(skipped)
        local lines = {}
        for _, s in ipairs(skipped) do
            local name = s.piece == "color" and L("armory.color.yours", "Your color") or nameOf(s.tag)
            local reason = REASON[s.reason]
            lines[#lines + 1] = L("armory.skipped", "{name}: {reason}", { name = name, reason = reason and reason() or s.reason })
        end
        table.sort(lines)
        return lines
    end

    local function currentWeapon()
        return v.weaponObjects[v.weapon]
    end

    local function fixedHelmet()
        return L("armory.helmet.fixed", "{set} takes no other helmet. Choose another armor set to mix helmets.",
            { set = nameOf(v.set) })
    end

    --- Why a helmet cannot go on the chosen set, for the player, or nil.
    local function misfit(helmet)
        local set = catalog.item(v.set)
        if not (set and helmet) then return nil end
        local fits, whose = catalog.fits(set, helmet)
        if fits then return nil end
        if whose == "helmet" then
            return L("armory.helmet.one_piece", "{set} is one piece. Its helmet goes on no other armor.", { set = nameOf(helmet.tag) })
        end
        return fixedHelmet()
    end

    --- One cell per set that has anything to show, its colors as swatches.
    --- Helmets that do not go on the chosen set are `off`, and come last.
    local function setEntries(helmets)
        local entries, rest = {}, {}
        local current = catalog.item(helmets and (v.helmet or v.set) or v.set)
        for _, set in ipairs(catalog.sets) do
            local colors, face, owned, fits = {}, nil, false, false
            local group = #set.colors > 0 and set.colors or { { item = set.item, name = set.item.name } }
            for _, c in ipairs(group) do
                local state = stateOf(c.item)
                if state ~= "hidden" and (not helmets or not stage.alive() or stage.hasHead(catalog, c.item)) then
                    local off = helmets and misfit(c.item) ~= nil
                    colors[#colors + 1] = { item = c.item, name = c.name, color = c.color, state = state, off = off }
                    owned = owned or usable(state)
                    if not face or c.item == set.item or not off and not fits then face = c.item end
                    fits = fits or not off
                end
            end
            if face then
                for _, c in ipairs(colors) do
                    if c.item == current then face = c.item end
                end
                local list = fits and entries or rest
                list[#list + 1] = { item = face, name = set.item.name, image = face.image, colors = colors,
                    locked = not owned, off = not fits }
            end
        end
        return table.move(rest, 1, #rest, #entries + 1, entries)
    end

    local function entriesOf(tab)
        local entries = {}
        if tab == "armor" then return setEntries(false) end
        if tab == "helmet" then
            entries = setEntries(true)
            local set = catalog.item(v.set)
            table.insert(entries, 1, { own = true, name = L("armory.helmet.original", "SET'S OWN"), image = set and set.image,
                locked = set ~= nil and not usable(stateOf(set)) })
        elseif tab == "weapons" then
            local object = currentWeapon()
            for _, item in ipairs(object and object.items or {}) do
                local state = stateOf(item)
                if state ~= "hidden" then
                    entries[#entries + 1] = { item = item, name = item.name, image = item.image, locked = not usable(state) }
                end
            end
        elseif tab == "looks" then
            for _, record in ipairs(store.list) do
                local set = record.look.armor and catalog.item(record.look.armor.set)
                local _, skin = next(record.look.weapons or {})
                local face = set or catalog.item(skin)
                entries[#entries + 1] = { record = record, name = record.name, image = face and face.image }
            end
        elseif tab == "hub" then
            for _, look in ipairs(v.hub.looks) do entries[#entries + 1] = { look = look, name = look.name } end
        end
        return entries
    end

    local function isChosen(entry)
        if entry.record then return v.record == entry.record end
        if entry.look then return v.hub.chosen and v.hub.chosen.id == entry.look.id or false end
        if entry.own then return v.viewing == nil end
        if v.viewing == entry.item then return true end
        for _, c in ipairs(entry.colors or {}) do
            if c.item == v.viewing then return true end
        end
        return false
    end

    local function isWorn(entry)
        if v.tab == "helmet" then
            local worn = ownership.mixedHelmet()
            if entry.own then return worn == nil and catalog.item(v.set) == wornIn(catalog.ARMOR) end
            for _, c in ipairs(entry.colors) do
                if c.item == worn then return true end
            end
            return false
        end
        if not entry.item then return false end
        local worn = wornIn(entry.item.object)
        if entry.item == worn then return true end
        for _, c in ipairs(entry.colors or {}) do
            if c.item == worn then return true end
        end
        return false
    end

    ---------------------------------------------------------------- drawing

    local function pages() return math.max(1, math.ceil(#v.entries / Screen.CELLS)) end

    -- One picture at a time: each is a file fetched and then decoded on the
    -- game thread.
    local function thumbs(from)
        local mine, opened = v.thumbing, epoch
        local function load(i)
            if opened ~= epoch or mine ~= v.thumbing then return end
            local entry = v.shown[i]
            if not entry then return end
            if not (entry.look and entry.look.rev) then return load(i + 1) end
            local key = "CellImage" .. (i - 1)
            if entry.look.file and drawn[key .. ".image"] == entry.look.file then return load(i + 1) end
            hub.thumb(entry.look, function(path)
                if opened ~= epoch or mine ~= v.thumbing then return end
                if path and pictureFile(key, path) then entry.look.file = path end
                engine.after(30, function() load(i + 1) end)
            end)
        end
        load(from)
    end

    --- Whether colors of the player's own go with the colors shown.
    local function customizes(colors)
        return v.tab == "armor" and paint and ownership.colorsReady() and #colors < Screen.SWATCHES and catalog.tinted(colors[#colors].item)
            and part("CustomPanel") ~= nil
    end

    local function drawCustom(open)
        show("CustomPanel", open and VISIBLE or COLLAPSED)
        if not open then return end
        put("ColorName", L("armory.color.custom", "CUSTOM"))
        for i, key in ipairs({ "HueBar", "SatBar", "LightBar" }) do
            local bar, at = part(key), v.hsv[i]
            if bar and v.bars[key] ~= at then
                v.bars[key] = at
                pcall(function() bar:SetValue(at) end)
            end
        end
        local box = part("HexBox")
        if box and v.hex ~= v.color then
            v.hex = v.color
            pcall(function() box:SetText(FText(v.color:upper())) end)
        end
    end

    local function drawColors()
        local colors = v.colors
        local many = colors and #colors > 1
        show("ColorPanel", many and VISIBLE or COLLAPSED)
        if not many then return drawCustom(false) end
        local own = customizes(colors)
        put("ColorTitle", v.tab == "helmet" and L("armory.color.helmet", "HELMET COLOR") or L("armory.color.armor", "ARMOR COLOR"))
        local selectedName = ""
        for i = 0, Screen.SWATCHES - 1 do
            local c, key = colors[i + 1], "Swatch" .. i
            show(key, c and VISIBLE or HIDDEN)
            if c then
                local ink = part("SwatchFill" .. i)
                local at = "SwatchFill" .. i .. ".ink"
                local as = c.item.tag .. c.state .. tostring(c.off)
                if ink and drawn[at] ~= as then
                    drawn[at] = as
                    pcall(function()
                        ink:SetColorAndOpacity(c.color or PLAIN)
                        ink:SetRenderOpacity(usable(c.state) and not c.off and 1 or 0.3)
                    end)
                end
                local chosen = c.item == v.viewing and not (own and v.color)
                show("SwatchMark" .. i, chosen and INERT or HIDDEN)
                if chosen then selectedName = c.name end
            elseif own and i == #colors then
                -- The last one is the player's own.
                show(key, VISIBLE)
                local ink, hex, at = part("SwatchFill" .. i), v.color or v.lastColor, "SwatchFill" .. i .. ".ink"
                if ink and drawn[at] ~= (hex or "own") then
                    drawn[at] = hex or "own"
                    pcall(function()
                        ink:SetColorAndOpacity(hex and paint.color(hex) or PLAIN)
                        ink:SetRenderOpacity(1)
                    end)
                end
                show("SwatchMark" .. i, v.color and INERT or HIDDEN)
            end
        end
        -- Sliders can change each frame. Avoid clearing and rewriting
        -- the same color caption, which would request a layout each time.
        if not (own and v.color) then put("ColorName", selectedName) end
        drawCustom(own and v.color ~= nil)
    end

    local function drawList()
        for _, key in ipairs(TAB_ORDER) do
            local open = TABS[key] == v.tab
            light(key .. "Mark", open)
        end
        v.thumbing = (v.thumbing or 0) + 1     -- one on its way is for other cells
        v.entries = entriesOf(v.tab)
        local count = pages()
        v.page = math.min(math.max(v.page, 1), count)
        local first = (v.page - 1) * Screen.CELLS
        v.shown = {}
        for i = 0, Screen.CELLS - 1 do
            local entry, key = v.entries[first + i + 1], "Cell" .. i
            v.shown[i + 1] = entry
            show(key, entry and VISIBLE or HIDDEN)
            if entry then
                put("CellName" .. i, entry.name)
                local width = entry.look and 142 or 160
                if drawn[key .. ".width"] ~= width then
                    drawn[key .. ".width"] = width
                    local box = part("CellImage" .. i .. "Size")
                    if box then pcall(function() box:SetWidthOverride(width) end) end
                end
                local file = entry.look and entry.look.file
                if not file or drawn["CellImage" .. i .. ".image"] ~= file then picture("CellImage" .. i, entry.image) end
                local opacity = entry.off and Screen.OFF or 1
                if (drawn[key .. ".opacity"] or 1) ~= opacity then
                    drawn[key .. ".opacity"] = opacity
                    local box = part(key)
                    if box then pcall(function() box:SetRenderOpacity(opacity) end) end
                end
                show("CellLock" .. i, entry.locked and INERT or HIDDEN)
                show("CellMark" .. i, isWorn(entry) and INERT or HIDDEN)
                light("CellPick" .. i, isChosen(entry))
            end
        end
        local object = currentWeapon()
        put("ListTitle", TITLE[v.tab]())
        show("WeaponBar", v.tab == "weapons" and VISIBLE or COLLAPSED)
        put("WeaponName", object and object.name or "")
        show("HubBar", v.tab == "hub" and VISIBLE or COLLAPSED)
        light("SortNewMark", v.hub.sort == "newest")
        light("SortLikedMark", v.hub.sort == "liked")
        local remote = v.tab == "hub"
        local before = remote and #v.hub.cursors > 0 or not remote and v.page > 1
        local after = remote and v.hub.next ~= nil or not remote and v.page < count
        show("PagePrev", before and VISIBLE or HIDDEN)
        show("PageNext", after and VISIBLE or HIDDEN)
        local number = remote and #v.hub.cursors + 1 or v.page
        local page = ""
        if remote and (before or after) then
            page = L("armory.page", "PAGE {page}", { page = number })
        elseif not remote and count > 1 then
            page = L("armory.pages", "PAGE {page} OF {total}", { page = number, total = count })
        end
        put("PageText", page)
        local empty = #v.entries == 0 and (v.tab == "looks" and L("armory.list.saved", "Looks you save are listed here.")
            or remote and (v.hub.note or L("armory.list.none", "No looks found.")) or L("armory.list.empty", "Nothing to show."))
        put("ListEmpty", empty or "")
        show("ListEmpty", empty and INERT or COLLAPSED)
        changed()
        if remote then thumbs(1) end
    end

    local function piecesText(look)
        local lines = {}
        if look.armor then
            lines[1] = L("armory.piece.armor", "Armor: {name}", { name = nameOf(look.armor.set) })
            if look.armor.helmet then lines[2] = L("armory.piece.helmet", "Helmet: {name}", { name = nameOf(look.armor.helmet) }) end
            if look.armor.color then lines[#lines + 1] = L("armory.piece.color", "Color: {value}", { value = look.armor.color:upper() }) end
        end
        local skins = {}
        for object, skin in pairs(look.weapons or {}) do
            local o = catalog.object(object)
            skins[#skins + 1] = L("armory.piece.weapon", "{weapon}: {skin}",
                { weapon = o and o.name or nameOf(object), skin = nameOf(skin) })
        end
        table.sort(skins)
        for _, s in ipairs(skins) do lines[#lines + 1] = s end
        return lines
    end

    --- For a piece, its state; "look" for a whole look. One lent can be put
    --- on, and still be earned.
    local function drawButtons(kind, item)
        show("Equip", usable(kind) and VISIBLE or COLLAPSED)
        local source = kind == "lent" and item and ownership.source(item) or kind
        show("GetItem", (source == "earn" or source == "buy") and VISIBLE or COLLAPSED)
        put("GetItemText", L("armory.unlock", "UNLOCK INFO"))
        local look = kind == "look"
        show("ApplyLook", look and VISIBLE or COLLAPSED)
        local mine = v.tab ~= "looks" and v.tab ~= "hub"
        show("SaveLook", (mine or look and v.tab == "hub") and VISIBLE or COLLAPSED)
        show("ShareLook", (mine or look and v.tab == "looks") and VISIBLE or COLLAPSED)
        show("DeleteLook", look and v.tab == "looks" and VISIBLE or COLLAPSED)
    end

    --- The look chosen on MY LOOKS or the Hub, its name and who made it.
    local function chosenLook()
        if v.tab == "looks" and v.record then return v.record.look, v.record.name, v.record.code end
        local c = v.tab == "hub" and v.hub.chosen
        if c and c.look then return c.look, c.name, c.code, c.owner end
    end

    local function drawDetails()
        if v.tab == "looks" or v.tab == "hub" then
            v.colors = nil
            local look, name, code, owner = chosenLook()
            put("ItemName", name or (v.tab == "hub" and v.hub.chosen and v.hub.chosen.name) or "")
            if not look then
                put("ItemState", v.tab == "hub" and v.hub.chosen and L("armory.opening", "OPENING...") or "")
                put("ItemText", v.tab == "hub" and not v.hub.chosen
                    and L("armory.choose", "Choose a look to see it on your Spartan. Search takes a name or a look's code.") or "")
                drawButtons(nil)
            else
                local skipped = describeSkipped(v.resolved.skipped)
                local summary = #skipped == 0 and L("armory.available", "YOU CAN EQUIP EVERY PIECE")
                    or L.plural("armory.unavailable", #skipped, "{count} PIECE YOU CANNOT EQUIP", "{count} PIECES YOU CANNOT EQUIP")
                if owner then summary = summary .. "  -  " .. L("armory.owner", "BY {name}", { name = L.upper(owner) }) end
                put("ItemState", summary .. (code and "  -  " .. hub.showCode(code) or ""))
                put("ItemText", table.concat(#skipped > 0 and skipped or piecesText(look), "\n"))
                drawButtons("look")
            end
        elseif v.tab == "helmet" and not v.viewing then
            v.colors = nil
            put("ItemName", nameOf(v.set))
            local set = catalog.item(v.set)
            local state = set and stateOf(set) or "hidden"
            local label = L("armory.helmet.default", "THE SET'S OWN HELMET")
            if state == "lent" then label = label .. "  -  " .. L("armory.matches", "MJOLNIR MATCHES ONLY")
            elseif not usable(state) then label = label .. "  -  " .. L("armory.locked", "LOCKED") end
            put("ItemState", label)
            put("ItemText", "")
            put("EquipText", set == wornIn(catalog.ARMOR) and not ownership.mixedHelmet()
                and L("armory.equipped", "EQUIPPED") or L("armory.equip", "EQUIP"))
            drawButtons(state, set)
        else
            local item = v.viewing
            local state = item and stateOf(item) or "hidden"
            local worn = item and (v.tab == "helmet" and ownership.mixedHelmet() == item
                or v.tab ~= "helmet" and wornIn(item.object) == item
                and (v.tab ~= "armor" or ownership.color() == ownColor()))
            local own = v.tab == "armor" and ownColor()
            put("ItemName", item and (own and item.set or item).name or "")
            local equipped = L("armory.equipped", "EQUIPPED")
            put("ItemState", state == "owned" and (worn and equipped or L("armory.yours", "YOURS"))
                or state == "lent" and (worn and equipped .. "  -  " or "") .. L("armory.matches", "MJOLNIR MATCHES ONLY")
                or state == "earn" and L("armory.challenge", "LOCKED  -  A CHALLENGE REWARD")
                or state == "buy" and L("armory.edition", "LOCKED  -  FROM AN EDITION OR ADD-ON")
                or state == "locked" and L("armory.unavailable_now", "LOCKED  -  NOT OFFERED IN THE GAME NOW") or "")
            put("ItemText", own and L("armory.color.visible", "Your own color shows to everyone who has MJOLNIR. Without it they see {name}.",
                    { name = item.name })
                or item and item.extra and L("armory.extra", "In the game's files, and offered nowhere in the game.")
                or item and item.text or "")
            put("EquipText", worn and equipped or L("armory.equip", "EQUIP"))
            drawButtons(state, item)
            v.colors = nil
            for _, entry in ipairs(v.entries or {}) do
                for _, c in ipairs(entry.colors or {}) do
                    if c.item == item then v.colors = entry.colors end
                end
            end
        end
        local set, off = catalog.item(v.set), v.tab == "helmet" and misfit(v.viewing)
        if v.tab == "helmet" and not ownership.helmetsReady() then
            put("ItemText", L("armory.helmet.update", "Mixing helmets needs an update of MJOLNIR. Until then the set's own helmet shows."))
        elseif off then
            put("ItemState", L("armory.helmet.mismatch", "DOES NOT FIT {name}", { name = L.upper(nameOf(v.set)) }))
            put("ItemText", off)
            show("Equip", COLLAPSED)
        elseif v.tab == "helmet" and set and not catalog.mixes(set) then
            put("ItemText", fixedHelmet())
        elseif v.tab == "armor" and misfit(catalog.item(v.helmet)) then
            put("ItemText", L("armory.helmet.preview", "Shown with its own helmet. {reason}", { reason = misfit(catalog.item(v.helmet)) }))
        elseif (v.tab == "helmet" or v.tab == "armor") and v.helmet and not usable(stateOf(catalog.item(v.helmet))) then
            put("ItemText", L("armory.helmet.locked", "The helmet shown is not yours yet. EQUIP leaves it out."))
        end
        drawColors()
        changed()
    end

    --- Dress the figure in a resolved look, or show the set's own picture.
    local function dress(r)
        local set = r.set
        if not set then
            set = wornIn(catalog.ARMOR)
            if not ownership.wearable(set) then set = catalog.default(catalog.ARMOR) end
        end
        if set and stage.dress(catalog, set, r.helmet, r.weapons, r.color) then
            flat(nil)
            return true
        end
        flat(set and set.image or CLEAR)
        return false
    end

    local function drawPreview()
        if v.tab == "looks" or v.tab == "hub" then
            local look = chosenLook()
            if not look then
                dress(ownership.resolve(document(), true))
                return
            end
            v.resolved = ownership.resolve(look)     -- what drawDetails tells of
            dress(ownership.resolve(look, true))
            return
        end
        local item = v.viewing
        if v.tab == "weapons" then
            local meshes = item and catalog.meshes(item)
            if meshes and stage.weapon(meshes) then return flat(nil) end
            return flat(item and item.image or CLEAR)
        end
        dress(ownership.resolve(document(), true))
    end

    --- `preview` false leaves the figure as it is.
    local function draw(preview)
        if preview ~= false then drawPreview() end
        drawList()
        drawDetails()
        idle()
    end

    ---------------------------------------------------------------- actions

    local function readWorn()
        v.worn = {}
        local mixed = ownership.mixedHelmet()
        v.wornHelmet = mixed and mixed.tag or nil
        v.wornColor = paint and ownership.color() or nil
        for _, object in ipairs(catalog.objects) do v.worn[object.tag] = ownership.worn(object.tag) end
    end

    --- What the chosen tab starts on: the piece worn, or last picked.
    local function view()
        if v.tab == "armor" then v.viewing = catalog.item(v.set)
        elseif v.tab == "helmet" then v.viewing = catalog.item(v.helmet)
        elseif v.tab == "weapons" then
            local object = currentWeapon()
            v.viewing = object and (catalog.item(v.weapons[object.tag]) or catalog.default(object.tag))
        else v.viewing = nil end
    end

    local function pageOfChoice()
        for i, entry in ipairs(entriesOf(v.tab)) do
            if isChosen(entry) then return math.ceil(i / Screen.CELLS) end
        end
        return 1
    end

    --- Browse the hub: `cursor` nil for the first page.
    local function browse(cursor)
        local h = v.hub
        h.serial = h.serial + 1
        local mine, opened = h.serial, epoch
        h.looks, h.next, h.note, h.chosen, h.loaded = {}, nil, L("armory.list.loading_hub", "Loading..."), nil, true
        if v.tab == "hub" then draw(false) end
        hub.list({ q = h.query, sort = h.sort, cursor = cursor }, function(looks, more)
            if opened ~= epoch or mine ~= h.serial then return end
            if looks then h.looks, h.next, h.note = looks, more, nil
            else h.note = more end
            if v.tab == "hub" then draw(false) end
            -- A code can be letters alone, as a name can.
            if v.tab == "hub" and not v.modal and looks and #looks == 0 and hub.codeOf(h.query) and not h.tried then
                h.tried = true
                self.openLook(h.query, true)
            end
        end)
    end

    --- Zoom, and move the wheel's own place with it: rolling on goes on from
    --- here. The wheel turns a scroll box over the figure, whose end is all
    --- the way out.
    local function zoom(to)
        stage.zoom(to)
        local wheel = part("Zoom")
        if not wheel then return end
        pcall(function()
            if to <= 0 then wheel:ScrollToEnd() else wheel:SetScrollOffset((1 - to) * wheel:GetScrollOffsetOfEnd()) end
        end)
    end

    --- Open one look by its code or id, on the hub page.
    function self.openLook(key, quiet)
        if not v then return end
        if not v.ready then v.key = key return end     -- start() opens it
        if v.modal then self.dismiss() end
        local h = v.hub
        h.serial = h.serial + 1
        local mine, opened = h.serial, epoch
        if v.tab ~= "hub" then
            v.tab, v.page, v.grab = "hub", 1, nil
            stage.spin(0)
            zoom(0)
            view()
        end
        if not quiet then
            h.looks, h.next, h.cursors, h.note, h.chosen, h.loaded = {}, nil, {}, L("armory.list.opening", "Opening the look..."), nil, true
            draw(false)
        end
        hub.open(key, function(look, why)
            if opened ~= epoch or mine ~= h.serial then return end
            if look then
                h.looks, h.note, h.chosen = { look }, nil, look
                status(L("armory.shown", "Shown on your Spartan. Nothing is equipped until you apply it."))
            elseif not quiet then
                h.note = why
            end
            if v.tab == "hub" then draw(look ~= nil) end
        end)
    end

    local function search(text)
        local h = v.hub
        text = text:gsub("^[ \t-\r]+", ""):gsub("[ \t-\r]+$", "")
        if text == h.query then return end
        h.query, h.cursors, h.tried = text, {}, false
        -- A link, a dash or a digit: a code rather than a name.
        if hub.codeOf(text) and text:find("[%d%-/]") then return self.openLook(text) end
        browse(nil)
    end

    local function wheeled()
        local ok, at, last = pcall(function()
            local wheel = part("Zoom")
            return wheel:GetScrollOffset(), wheel:GetScrollOffsetOfEnd()
        end)
        if ok and last and last > 0 then stage.zoom(1 - at / last) end
    end

    --- The mouse went down on the figure. A widget tells of the press and
    --- the release, not of the way between with both directions, so the mouse
    --- is asked for its place until the release, and not a moment longer.
    local function grab()
        stage.spin(0)
        local wide, high = engine.viewport()
        local x, y = engine.mouse()
        if not (wide and x) then return end
        local mine = {}
        v.grab = mine
        local function follow()
            if not v or v.grab ~= mine then return end
            local nx, ny = engine.mouse()
            if nx and (nx ~= x or ny ~= y) then
                -- What faces the camera goes with the mouse.
                if not stage.drag((x - nx) / wide * TURN_DRAG, (ny - y) / high) then v.grab = nil return end
                x, y = nx, ny
            end
            engine.after(DRAG_MS, follow)
        end
        engine.after(DRAG_MS, follow)
    end

    local function openTab(tab)
        v.tab, v.page, v.grab = tab, 1, nil
        stage.face()
        zoom(tab == "helmet" and CLOSE or 0)
        status((tab == "armor" or tab == "helmet")
            and L("armory.team", "Team games keep your armor and helmet. A red or blue rim shows your team. Mark V also changes color.") or "")
        view()
        v.page = (tab == "looks" or tab == "hub") and 1 or pageOfChoice()
        if tab == "hub" and not v.hub.loaded then
            drawPreview()
            return browse(nil)
        end
        draw()
    end

    --- Put a color of the player's own on the chosen set: over the game's own
    --- color nearest to it, which is what others see without MJOLNIR.
    local function customize(hex)
        local set, color = catalog.item(v.set), paint.color(hex)
        local near = catalog.nearest(set, color, function(item) return usable(stateOf(item)) end)
            or catalog.nearest(set, color, function() return true end)
        if not near then return false end
        v.color, v.lastColor, v.set, v.viewing = hex, hex, near.tag, near
        return true
    end

    --- One of its three has moved, or it was typed. The parts stay on the
    --- figure: all colors of a set share them.
    local function recolor(hex)
        if hex == v.color or not customize(hex) then return end
        stage.color(hex)
        drawDetails()
    end

    local function mix(i, to)
        if not v.color then return end
        v.hsv[i] = math.max(0, math.min(1, to))
        recolor(paint.fromHsv(table.unpack(v.hsv)))
        drawColors()
    end

    local function ownSwatch()
        local hex = v.color or v.lastColor
        if not hex then
            for _, c in ipairs(v.colors) do
                if c.item == v.viewing and c.color then hex = paint.hex(c.color) end
            end
        end
        hex = hex or "#808080"
        v.hsv = { paint.hsv(hex) }
        if customize(hex) then draw() end
    end

    --- A bar of the color panel was moved, its button pressed, or a color
    --- typed. False for any other event.
    local function colorEvent(event)
        local bar = event:match("^(%a+)Bar:changed$")
        local way = event:match("^%a+Down$") and -1 or event:match("^%a+Up$") and 1
        local which = bar or way and event:gsub("%u%l+$", "")
        for i, name in ipairs({ "Hue", "Sat", "Light" }) do
            if which == name then
                if bar then
                    local ok, at = pcall(function() return part(name .. "Bar"):GetValue() end)
                    -- Set from here it tells of that too.
                    if ok and v.color and math.abs(at - v.hsv[i]) > 0.0005 then v.bars[name .. "Bar"] = at mix(i, at) end
                elseif v.color then
                    local to = v.hsv[i] + way * STEPS[name]
                    mix(i, name == "Hue" and to % 1 or to)
                end
                return true
            end
        end
        if event == "HexBox:changed" or event == "HexBox:committed" then
            local hex = typed("HexBox"):lower():match("^%s*#?(%x%x%x%x%x%x)%s*$")
            if hex and v.color and "#" .. hex ~= v.color then
                v.hex = "#" .. hex      -- what the box says already
                v.hsv = { paint.hsv(v.hex) }
                recolor(v.hex)
            end
            return true
        end
        return false
    end

    local function choose(item, entry)
        -- A set by its cell keeps the player's own color, if it can have one.
        if v.tab == "armor" then
            v.set = item.tag
            if entry and v.color and #(entry.colors or {}) > 1 and customize(v.color) then item = v.viewing
            elseif not entry then v.color = nil end
        end
        v.viewing = item
        if v.tab == "helmet" then
            -- One that does not fit is looked at, not chosen.
            if item and misfit(item) then return draw()
            elseif not item then v.helmet = nil
            else v.helmet = not same(item.tag, v.set) and item.tag or nil end
        elseif v.tab == "armor" then
            if same(v.helmet, v.set) then v.helmet = nil end
        else
            v.weapons[item.object] = item.tag
        end
        draw()
    end

    local function cell(i)
        local entry = v.shown[i + 1]
        if not entry then return end
        if entry.record then
            v.record = entry.record
            draw()
        elseif entry.look then
            local h = v.hub
            h.chosen, h.opening = entry.look, (h.opening or 0) + 1
            if entry.look.look then return draw() end
            local mine, opened = h.opening, epoch
            drawList()
            drawDetails()
            hub.open(entry.look.id, function(look, why)
                if opened ~= epoch or mine ~= h.opening then return end
                if look then entry.look.look = look.look end
                if h.chosen ~= entry.look then return end
                if not look then h.chosen = nil status(why) end
                if v.tab == "hub" then draw(look ~= nil) end
            end)
        else
            choose(entry.item, entry)
        end
    end

    local function applied(result)
        readWorn()
        v.before = ownership.snapshot()     -- Back keeps this from now on
        states = {}
        local lines = describeSkipped(result.skipped)
        local text = result.count > 0 and (result.saved and L("armory.apply.saved", "Equipped.")
            or L("armory.apply.unsaved", "Equipped, but the game did not save it."))
            or L("armory.apply.empty", "Nothing was equipped.")
        if result.borrowed > 0 then
            text = text .. " " .. (result.borrowed == result.count
                and L("armory.apply.match", "It shows in MJOLNIR matches only.")
                or L("armory.apply.borrowed", "Rewards you have not earned show in MJOLNIR matches only."))
        end
        if #lines > 0 then
            text = text .. " " .. L("armory.apply.skipped", "Left out: {pieces}.", { pieces = table.concat(lines, "; ") })
        end
        draw()
        status(text)
    end

    local function equip()
        if v.tab == "weapons" then
            local item = v.viewing
            if not item then return end
            applied(ownership.apply({ schema_version = 1, weapons = { [item.object] = item.tag } }))
        else
            applied(ownership.apply(document("armor")))
        end
    end

    -- A look applied becomes the draft too, so the other tabs go on from it.
    local function applyLook()
        local look = chosenLook()
        if not look then return end
        local r = ownership.resolve(look)
        if r.set then v.set, v.helmet, v.color = r.set.tag, r.helmet and r.helmet.tag or nil, r.color end
        if r.color then v.hsv = { paint.hsv(r.color) } end
        for object, item in pairs(r.weapons) do v.weapons[object] = item.tag end
        applied(ownership.apply(look))
    end

    local function modal(name)
        v.modal = name
        if name then    -- a held turn, and a hand on the figure, end here
            v.grab, v.held = nil, nil
            stage.spin(0)
        end
        show("NamePanel", name == "name" and VISIBLE or COLLAPSED)
        show("SharePanel", name == "share" and VISIBLE or COLLAPSED)
        show("ConfirmPanel", name == "confirm" and VISIBLE or COLLAPSED)
        idle()
    end

    local function write(key, text)
        local w = part(key)
        if w then pcall(function() w:SetText(FText(text)) end) end
    end

    local function saveLook()
        if v.tab == "hub" then
            local look, name = chosenLook()
            if not look then return end
            local record, why = store.add(name, look, true)
            if not record then return status(why) end
            return status(why == true and L("armory.save.existing", "Already in your looks.") or L("armory.save.saved", "Saved to MY LOOKS."))
        end
        write("NameBox", nameOf(v.set))
        modal("name")
    end

    local function nameOk()
        local record, why = store.add(typed("NameBox"), document())
        if not record then return status(why) end
        modal(nil)
        status(L("armory.save.named", "Saved to MY LOOKS as {name}.", { name = record.name }))
        if v.tab == "looks" then draw(false) end
    end

    ---------------------------------------------------------------- sharing

    local function dropFiles(s)
        local dir = hub.dir()
        if not dir or s.busy then return end
        for _, file in ipairs({ s.png, s.jpg, s.thumb }) do pcall(os.remove, dir .. file) end
    end

    local function drawShare()
        local s = v.share
        light("SharePublicMark", s.visibility == "public")
        light("ShareUnlistedMark", s.visibility == "unlisted")
        local details = s.picture == false and L("armory.share.details", "the name, your Hub name, and these pieces.")
            or L("armory.share.picture", "the name, this picture, your Hub name, and these pieces.")
        local reach = s.visibility == "public"
            and L("armory.share.anyone", "Anyone can find this on the Hub: {details}", { details = details })
            or L("armory.share.link", "Anyone with the link or code can open this: {details}", { details = details })
        put("ShareText", reach .. "\n\n" .. table.concat(piecesText(s.doc), "\n")
            .. (s.left > 0 and "\n\n" .. L("armory.share.skipped", "Pieces you cannot wear are left out.") or ""))
        show("SharePost", s.done and COLLAPSED or VISIBLE)
        put("ShareCancelText", s.done and L("armory.close", "CLOSE") or L("armory.cancel", "CANCEL"))
    end

    local function share()
        local look, name = chosenLook()
        local r = ownership.resolve(look or document())
        local doc = documentOf(r)
        if not Looks.validate(doc) then return status(L("armory.share.no_pieces", "There is no piece of yours in this look to share.")) end
        if not hub.available() then return status(L("armory.hub.install", "Install MJOLNIR Lobby to use the Hub.")) end
        -- Names of its own: a share put away while its picture is made
        -- cannot leave that picture on the next one.
        shares = shares + 1
        local base = "armory_" .. shares
        local s = { doc = doc, left = #r.skipped, visibility = "public",
            png = base .. ".png", jpg = base .. ".jpg", thumb = base .. "_t.jpg",
            record = v.tab == "looks" and v.record or nil }
        v.share = s
        picture("ShareImage", nil)
        local _, skin = next(r.weapons)
        write("ShareName", name or nameOf((r.set or skin).tag))
        -- Caught turning by itself, it could have its back to the picture.
        -- Turned by hand, it stands as the player wants it.
        if stage.spinning() then stage.face() end
        modal("share")
        drawShare()
        local opened = epoch
        local function current() return opened == epoch and v.share == s end
        local function without(why)
            s.picture = false
            put("ShareState", L("armory.share.without", "{reason} You can share without a picture.", { reason = why }))
            drawShare()
        end
        local dir = hub.canShare() and hub.dir()
        if not dir then return without(L("armory.share.upgrade", "Update MJOLNIR Lobby to share pictures.")) end
        if not dress(r) then return without(L("armory.share.no_preview", "This armor has no 3D preview.")) end
        put("ShareState", L("armory.share.capturing", "Taking the picture..."))
        stage.picture(dir, s.png, function(ok, why)
            if not current() then return dropFiles(s) end
            if not ok then return without(why) end
            hub.prepare(s.png, s.jpg, s.thumb, function(ready, reason)
                pcall(os.remove, dir .. s.png)
                if not current() then return dropFiles(s) end
                if not ready then return without(reason) end
                s.picture = true
                pictureFile("ShareImage", dir .. s.thumb)
                put("ShareState", "")
                drawShare()
            end)
        end)
    end

    local function post()
        local s = v.share
        if not s or s.busy or s.done then return end
        if s.picture == nil then return put("ShareState", L("armory.share.wait", "Wait for the picture.")) end
        s.busy = true
        local opened = epoch
        hub.share(typed("ShareName"), s.doc, s.visibility, s.picture and s.jpg or nil, s.picture and s.thumb or nil,
            function(text) if opened == epoch and v.share == s then put("ShareState", text) end end,
            function(code, why)
                s.busy = false
                if code and s.record then store.shared(s.record.id, code) end
                if opened ~= epoch or v.share ~= s then return dropFiles(s) end
                s.done = code ~= nil
                local state = code and L("armory.share.success", "Shared. Its code is {code}.", { code = hub.showCode(code) }) or why
                if code and s.picture then
                    state = state .. " " .. L("armory.share.approval", "The picture shows to others once it is approved.")
                end
                put("ShareState", state)
                drawShare()
            end)
    end

    --- Put away the open panel, as its own cancel does.
    function self.dismiss()
        local s = v.share
        v.share = nil
        stage.dropPicture()
        if s then dropFiles(s) end
        modal(nil)
    end

    local function closeShare()
        self.dismiss()
        draw()
    end

    ---------------------------------------------------------------- events

    local function page(step)
        if v.tab == "hub" then
            local h = v.hub
            if step > 0 and h.next then
                h.cursors[#h.cursors + 1] = h.next
            elseif step < 0 and #h.cursors > 0 then
                h.cursors[#h.cursors] = nil
            else
                return
            end
            return browse(h.cursors[#h.cursors])
        end
        v.page = math.min(math.max(v.page + step, 1), pages())
        drawList()
    end

    local function weapon(step)
        if #v.weaponObjects == 0 then return end
        v.weapon = (v.weapon - 1 + step) % #v.weaponObjects + 1
        view()
        v.page = pageOfChoice()
        draw()
    end

    local function sort(by)
        v.hub.sort, v.hub.cursors = by, {}
        browse(nil)
    end

    local actions = {
        PagePrev = function() page(-1) end,
        PageNext = function() page(1) end,
        PrevTab = function() self.turnTab(-1) end,
        NextTab = function() self.turnTab(1) end,
        WeaponPrev = function() weapon(-1) end,
        WeaponNext = function() weapon(1) end,
        SortNew = function() sort("newest") end,
        SortLiked = function() sort("liked") end,
        Equip = equip,
        ApplyLook = applyLook,
        GetItem = function()
            local item = v.viewing or v.tab == "helmet" and catalog.item(v.set)
            if item and not ownership.getItem(item) then status(L("armory.no_page", "The game has no page for this item.")) end
        end,
        SaveLook = saveLook,
        ShareLook = share,
        DeleteLook = function()
            if not v.record then return end
            put("ConfirmText", L("armory.delete.text", "Delete {name} from your looks?", { name = v.record.name }))
            modal("confirm")
        end,
        Turn = function()
            slow = not slow
            idle()
        end,
        TurnLeft = function() v.held = true stage.spin(TURN_HELD) end,
        TurnRight = function() v.held = true stage.spin(-TURN_HELD) end,
        TurnStop = function()
            v.held = nil
            stage.spin(0)
            idleSoon()
        end,
        TurnNear = function() zoom(stage.zoomed() < CLOSE / 2 and CLOSE or 0) end,
        TurnGrab = grab,
        TurnDrop = function()
            v.grab = nil
            idleSoon()
        end,
        ["Zoom:changed"] = wheeled,
    }
    local modals = {
        name = { NameOk = nameOk, NameCancel = function() modal(nil) end },
        share = {
            SharePublic = function() v.share.visibility = "public" drawShare() end,
            ShareUnlisted = function() v.share.visibility = "unlisted" drawShare() end,
            SharePost = post, ShareCancel = closeShare,
        },
        confirm = {
            ConfirmYes = function()
                local ok, why = store.remove(v.record.id)
                modal(nil)
                if ok then v.record = nil end
                draw(false)
                status(ok and L("armory.deleted", "Deleted.") or why)
            end,
            ConfirmNo = function() modal(nil) end,
        },
    }

    function self.turnTab(step)
        for i, key in ipairs(TAB_ORDER) do
            if TABS[key] == v.tab then return openTab(TABS[TAB_ORDER[(i - 1 + step) % #TAB_ORDER + 1]]) end
        end
    end

    --- One MJ_Event. Unknown ones do nothing.
    function self.event(event)
        if not v then return end
        if event == "SearchBox:changed" or event == "SearchBox:committed" then
            if v.tab ~= "hub" or not v.ready then return end
            v.typing = (v.typing or 0) + 1
            local mine, opened = v.typing, epoch
            engine.after(event:find("committed", 1, true) and 1 or SEARCH_DELAY, function()
                if opened == epoch and mine == v.typing and v.tab == "hub" then search(typed("SearchBox")) end
            end)
            return
        end
        if not v.ready then return end
        -- An open panel owns the screen, but for the name's: it is inline,
        -- so a choice elsewhere puts it away.
        local own = v.modal and modals[v.modal]
        local looking = event:find("^Turn") or event == "Zoom:changed"
        if own and not (v.modal == "name" and looking) then
            if own[event] then return own[event]() end
            if v.modal ~= "name" or event:find(":", 1, true) then return end
            modal(nil)
        end
        if TABS[event] then return openTab(TABS[event]) end
        local kind, i = event:match("^(%a+)(%d+)$")
        if kind == "Cell" then return cell(tonumber(i)) end
        if kind == "Swatch" then
            local c = v.colors and v.colors[tonumber(i) + 1]
            if c then choose(c.item)
            elseif v.colors and tonumber(i) == #v.colors and customizes(v.colors) then ownSwatch() end
            return
        end
        if actions[event] then return actions[event]() end
        if paint and v.tab == "armor" then colorEvent(event) end
    end

    ---------------------------------------------------------------- lifetime

    local function start()
        v.ready = true
        ownership.refresh()
        readWorn()
        v.before = ownership.snapshot()
        local set = wornIn(catalog.ARMOR)
        v.set = set and set.tag
        v.helmet, v.color = v.wornHelmet, v.wornColor
        if v.color then v.hsv = { paint.hsv(v.color) } end
        for _, object in ipairs(catalog.objects) do
            if object.tag ~= catalog.ARMOR then
                v.weaponObjects[#v.weaponObjects + 1] = object
                v.weapons[object.tag] = v.worn[object.tag]
            end
        end
        local rt, why = stage.open()
        local w = part("Stage")
        if rt and w then pcall(function() w:SetBrushResourceObject(rt) end) end
        openTab("armor")
        if not rt then status(why) end
        if v.key then self.openLook(v.key) end
    end

    --- Take over a pushed screen. `key`: a look to preview, by code or id.
    function self.open(screen, key)
        epoch = epoch + 1
        widget, parts, drawn, states = screen, {}, {}, {}
        local opened = epoch
        fit = Fit.new(engine, part, drawn, function(layout)
            engine.after(32, function()
                if opened == epoch and valid(widget) then layout(widget) end
            end)
        end)
        captions()
        v = { tab = "armor", page = 1, entries = {}, shown = {}, worn = {}, weapons = {}, weaponObjects = {},
            weapon = 1, key = key, bars = {}, hsv = { 0, 0, 0.5 },
            hub = { looks = {}, cursors = {}, sort = "newest", query = "", serial = 0 } }
        for i = 0, Screen.CELLS - 1 do show("Cell" .. i, HIDDEN) end
        show("ColorPanel", COLLAPSED)
        show("CustomPanel", COLLAPSED)
        drawButtons(nil)
        for _, button in ipairs({ "SaveLook", "ShareLook", "PagePrev", "PageNext" }) do show(button, HIDDEN) end
        put("ListEmpty", L("armory.list.loading", "Reading the game's armor and skins..."))
        show("ListEmpty", INERT)
        store.load()
        local function read()
            if opened ~= epoch then return end
            if not catalog.step() then return engine.after(16, read) end
            if not catalog.ready then
                put("ListEmpty", L("armory.list.failed", "The game's armor list could not be read."))
                return
            end
            start()
        end
        engine.after(16, read)
    end

    function self.isOpen() return v ~= nil end

    -- Navigation owns these labels and can switch devices at any time.
    function self.hintsChanged()
        if fit then fit("FooterBarRow") end
    end

    --- The screen is on top again: from the store or a challenge page, what
    --- is owned may have changed, and a reward may have been put on there. What
    --- the player chose on the game's own page is not for Back to undo.
    function self.resume()
        if v then v.paused = nil end
        if not (v and v.ready) then return end
        states = {}
        ownership.refresh()
        local was, helmet, color = v.worn, v.wornHelmet, v.wornColor
        readWorn()
        v.before = ownership.snapshot()
        local moved = false
        for object, tag in pairs(v.worn) do
            if not same(tag, was[object]) then
                if object ~= catalog.ARMOR then v.weapons[object] = tag else v.set = tag end
                moved = true
            end
        end
        if same(v.helmet, helmet) and not same(helmet, v.wornHelmet) then v.helmet, moved = v.wornHelmet, true end
        if v.color == color and color ~= v.wornColor then
            v.color, moved = v.wornColor, true
            if v.color then v.hsv = { paint.hsv(v.color) } end
        end
        if moved then view() end
        draw(v.share == nil)    -- a picture being taken is not of the draft
    end

    function self.pause()
        if v then v.grab, v.held, v.paused = nil, nil, true end
        stage.spin(0)
    end

    --- The screen has gone. What was worn when it opened, or last equipped
    --- here, is what stays.
    function self.close()
        if not v then return end
        epoch = epoch + 1
        local before = v.before
        if v.share then dropFiles(v.share) end
        widget, parts, drawn, fit, states, v = nil, nil, nil, nil, nil, nil
        stage.destroy()
        if before then
            local ok, err = pcall(ownership.restore, before)
            if not ok then log("restore: " .. tostring(err)) end
        end
    end

    function self.state()
        if not v then return "closed" end
        return string.format("open tab=%s page=%d set=%s helmet=%s preview=%s", v.tab, v.page, tostring(v.set),
            tostring(v.helmet), stage.alive() and "3d" or "2d")
    end

    return self
end

return Screen
