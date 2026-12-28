-- mods/MJOLNIRArmory/Scripts/screen.lua over the real catalog, ownership,
-- looks and hub modules: what each button does, and that nothing is
-- equipped until the player says so.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local A, R, P = F.ARMOR .. ".", "Blam.Customization.AssaultRifle.", "Blam.CustomizationPackage."
local RIFLE = R:sub(1, -2)
local ID = "0f0e0d0c-0000-4000-8000-00000000000"

local function widgets()
    local w = F.object("WBP_MJOLNIRArmory", { passes = 0 })
    function w:ForceLayoutPrepass() self.passes = self.passes + 1 end
    return setmetatable(w, { __index = function(t, key)
        if type(key) ~= "string" or not key:find("^%u") or key == "Flat" then return nil end
        local c = F.object(key, { text = "" })
        function c:SetText(v) self.text = v.s end
        function c:GetDesiredSize()
            self.reads = (self.reads or 0) + 1
            return { X = self.natural or utf8.len(self.text) * 12, Y = self.height or 60 }
        end
        function c:SetRenderTransformPivot(value) self.pivot = value end
        function c:SetRenderScale(value) self.scale = value end
        c.Slot = F.object("Slot", { SetSize = function(slot, size) slot.size = size end })
        function c:SetHintText(v) self.hint = v.s end
        function c:GetText() return F.name(self.text) end
        function c:SetVisibility(v) self.vis = v end
        function c:SetBrushFromSoftTexture(v) self.image = v end
        function c:SetBrushFromTexture(v) self.image = v.path end
        function c:SetBrushResourceObject(v) self.image = v end
        function c:SetWidthOverride(v) self.width = v end
        function c:SetColorAndOpacity(v) self.ink = v end
        function c:SetRenderOpacity(v) self.opacity = v end
        function c:SetValue(v) self.at = v end
        function c:GetValue() return self.at end
        function c:SetPosition() end
        function c:SetSize() end
        function c:AddChildToCanvas(child) self.child = child return c end
        rawset(t, key, c)
        return c
    end })
end

local function make(options)
    options = options or {}
    local g = F.game()
    F.tables(g)
    g.extras = options.extras
    g.owned[P .. "Mkiv"], g.owned[P .. "Black"], g.owned[P .. "ArClassic"] = true, true, true
    g.forsale[P .. "Ship3"], g.earnable[P .. "ArTwenty"], g.earnable[P .. "Og"], g.earnable[P .. "Blue"] = true, true, true, true
    g.wear(A .. "Mkiv_001")
    g.objects["/Script/UMG.Image"] = F.object("Image")
    g.objects["/Script/Engine.Default__KismetRenderingLibrary"] = F.object("rendering",
        { ImportFileAsTexture2D = function(_, _, path) return F.object("texture", { path = path }) end })
    _G.StaticConstructObject = function() return widgets().Image end
    local p = F.parts(g, options.helmet)
    local stage = { up = false, dressed = {}, spins = {} }
    function stage.open()
        if options.noStage then return nil, "The preview could not be built." end
        stage.up = true
        return "target"
    end
    function stage.alive() return stage.up end
    function stage.destroy() stage.up, stage.gone = false, (stage.gone or 0) + 1 end
    function stage.color(hex) stage.hue = hex end
    function stage.dress(_, set, helmet, _, hue)
        stage.set, stage.helmet, stage.hue = set, helmet, hue
        return stage.up and not options.flat
    end
    function stage.dropPicture() stage.dropped = (stage.dropped or 0) + 1 end
    function stage.hasHead(_, item) return item.tag ~= A .. "Og_001" and not item.tag:find("Classic_", 1, true) end
    function stage.weapon() return false end
    function stage.spin(rate) stage.turn = rate return true end
    function stage.face() stage.turn, stage.faced = 0, (stage.faced or 0) + 1 end
    function stage.zoom(to) stage.near = to end
    function stage.zoomed() return stage.near or 0 end
    function stage.drag(degrees, down) stage.drags = stage.drags or {} stage.drags[#stage.drags + 1] = { degrees, down } return stage.up end
    function stage.spinning() return (stage.turn or 0) ~= 0 end
    function stage.picture(_, file, done) stage.pictured = file ok(p.ownership.owns(stage.set), "a picture of what is not owned") if options.holdPicture then stage.taken = done return end if options.noPicture then done(false, "No.") else done(true) end end

    local asked, answers, held = {}, {}, {}
    local function call(method, path, body, done)
        asked[#asked + 1] = { method = method, path = path, body = body }
        if g.hold then held[#held + 1] = done return end
        local a = table.remove(answers, 1) or { 0 }
        done(a[1], a[2])
    end
    local hub = dofile(F.SCRIPTS .. "hub.lua").new({ looks = p.Looks, call = not options.noHub and call or nil,
        upload = function(path, _, done) asked[#asked + 1] = { method = "PUT", path = path } done(200) end,
        render = function(_, _, _, done) done(200) end, looksDir = function() return "L\\" end, coversDir = "C\\" })
    local disk, removed = F.disk(), {}
    local store = p.Looks.store({ path = "looks.json", json = p.json, io = disk.io, os = disk.os, log = p.logger })
    local screen = dofile(F.SCRIPTS .. "screen.lua").new({ engine = p.engine, catalog = p.catalog, ownership = p.ownership,
        stage = stage, hub = hub, looks = p.Looks, store = store, log = p.logger, paint = p.paint, os = { remove = function(path) removed[path] = true end } })
    local w = widgets()
    local t = { removed = removed, g = g, p = p, stage = stage, store = store, screen = screen, w = w, asked = asked, held = held, disk = disk }
    function t.with(...) for i = #asked, 1, -1 do asked[i] = nil end for i = #answers, 1, -1 do answers[i] = nil end
        for i, a in ipairs({ ... }) do answers[i] = a end end
    function t.press(...) for _, e in ipairs({ ... }) do screen.event(e) end end
    --- The cell showing a name.
    function t.cell(name)
        for i = 0, 23 do if w["Cell" .. i].vis == 0 and w["CellName" .. i].text == name then return "Cell" .. i end end
        error("no cell " .. name .. " on this page")
    end
    function t.lit(name) return w["CellPick" .. t.cell(name):match("%d+")].vis == 3 end
    function t.cells() local n = 0 for i = 0, 23 do if w["Cell" .. i].vis == 0 then n = n + 1 end end return n end
    if not options.closed then
        screen.open(w, options.key)
        t.with(table.unpack(options.answers or {}))
        g.run()
        eq(#p.log, 1, table.concat(p.log, "; ")) p.log[1] = nil    -- what was read
    end
    return t
end

-- Opening: the worn set is chosen, hidden rows are not listed.
local t = make()
local w, g = t.w, t.g
ok(t.screen.isOpen()) eq(w.Stage.image, "target")
eq(t.cells(), 5, "default, mkiv, ship, og, and the set the game's own list leaves out")
ok(t.lit("Menus/Mkiv_001")) eq(w.ItemState.text, "EQUIPPED") eq(t.stage.set.tag, A .. "Mkiv_001")
eq(w["CellMark1"].vis, 3) eq(w["CellLock" .. t.cell("Menus/Ship_003"):match("%d+")].vis, 3) eq(w.ColorPanel.vis, 1)
eq(w.WeaponBar.vis, 1) eq(w.HubBar.vis, 1) ok(w.Status.text:find("Team games", 1, true))

-- Choosing previews; it equips nothing.
t.press(t.cell("Menus/Default"))
eq(t.stage.set.tag, A .. "Default") eq(#g.sets, 0) eq(w.ColorPanel.vis, 0) eq(w.ItemState.text, "YOURS")
eq(w.Swatch2.vis, 0) eq(w.Swatch3.vis, 2) eq(w.SwatchFill2.opacity, 0.3, "a color not owned is dim") eq(w.SwatchFill1.opacity, 1)
t.press("Swatch1") eq(t.stage.set.tag, A .. "MKV_Black_001") eq(w.ColorName.text, "Menus/black") eq(w.SwatchMark1.vis, 3)
eq(w.SwatchFill1.ink.G, .25) eq(#g.sets, 0)

-- A locked set: seen on the figure like any other, with its own page and no EQUIP.
t.press(t.cell("Menus/Ship_003"))
eq(t.stage.set.tag, A .. "Ship_003") eq(w.Stage.vis, 3)
eq(w.ItemState.text, "LOCKED  -  FROM AN EDITION OR ADD-ON") eq(w.Equip.vis, 1) eq(w.GetItem.vis, 0)
t.press("GetItem") eq(g.store, P .. "Ship3")
t.press("Equip") eq(#g.sets, 0, "a locked set is never equipped") ok(w.Status.text:find("Ship_003: not yours yet", 1, true))
t.press(t.cell("Menus/Secret_001")) eq(t.stage.set.tag, A .. "Secret_001")
eq(w.ItemState.text, "LOCKED  -  NOT OFFERED IN THE GAME NOW") eq(w.Equip.vis, 1) eq(w.GetItem.vis, 1)
-- It stays in the draft: its own helmet, a skin and a saved look go with it.
t.press(t.cell("Menus/Ship_003"), "TabHelmet") eq(w.ItemState.text, "THE SET'S OWN HELMET  -  LOCKED") eq(w.Equip.vis, 1) eq(w.GetItem.vis, 0)
g.store = nil t.press("GetItem") eq(g.store, P .. "Ship3")
t.press("TabWeapons") t.press(t.cell("Menus/Twenty_001")) eq(w.Equip.vis, 1) t.press("Equip") eq(#g.sets, 0)
t.press("SaveLook") w.NameBox.text = "Wish" t.press("NameOk") eq(t.store.list[1].look.armor.set, A .. "Ship_003")
-- A picture for others has only what is theirs, and the draft comes back.
t.press("TabArmor", "ShareLook") eq(w.SharePanel.vis, 1) ok(w.Status.text:find("no piece of yours", 1, true))
t.press("TabWeapons") t.press(t.cell("Menus/Classic_001"), "TabArmor", "ShareLook") eq(t.stage.set.tag, A .. "Mkiv_001") t.press("ShareCancel") eq(t.stage.set.tag, A .. "Ship_003")
t.screen.close() eq(#g.sets, 0) eq(g.wearing(F.ARMOR), A .. "Mkiv_001")

-- A reward not earned can be put on for MJOLNIR matches, and says so.
do
    local put
    local r = make({ helmet = { set = function() return true end, clear = function() end, ready = function() return true end,
        loadout = function(text) put = text return true, "ok" end } })
    local x, y = r.w, r.g
    r.press(r.cell("Menus/Og_001")) eq(x.ItemState.text, "MJOLNIR MATCHES ONLY") eq(x.Equip.vis, 0) eq(x.GetItem.vis, 0, "and can still be earned")
    eq(x["CellLock" .. r.cell("Menus/Og_001"):match("%d+")].vis, 2)
    r.press("TabHelmet") eq(x.ItemState.text, "THE SET'S OWN HELMET  -  MJOLNIR MATCHES ONLY") r.press("TabArmor")
    r.press("Equip") eq(#y.sets, 0) eq(y.saves, 0) eq(put, "0:6:1") eq(x.Status.text, "Equipped. It shows in MJOLNIR matches only.")
    eq(x.ItemState.text, "EQUIPPED  -  MJOLNIR MATCHES ONLY") eq(x.EquipText.text, "EQUIPPED") eq(x["CellMark" .. r.cell("Menus/Og_001"):match("%d+")].vis, 3)
    r.screen.close() eq(put, "0:6:1", "Back keeps it") eq(y.wearing(F.ARMOR), A .. "Mkiv_001")
end

-- A helmet looked at and not to be had: said, and it does not cost the one worn.
do
    local last
    local r = make({ helmet = { set = function(n) last = n return true end, clear = function() last = "clear" end, ready = function() return true end } })
    local x = r.w
    r.g.owned[P .. "Mkiv"], r.g.owned[P .. "Black"] = true, true
    r.press("TabHelmet") r.press(r.cell("Menus/Default"), "Swatch1", "Equip") eq(last, 4) eq(x.EquipText.text, "EQUIPPED")
    r.press("Cell0") eq(x.EquipText.text, "EQUIP", "the set's own is not on") eq(x.CellMark0.vis, 2)
    r.press(r.cell("Menus/Ship_003"), "TabArmor") ok(x.ItemText.text:find("EQUIP leaves it out", 1, true))
    r.press("Equip") eq(last, 4, "the mix stays") ok(r.p.ownership.mixedHelmet())
    r.press(r.cell("Menus/Ship_003"), "TabHelmet") eq(x.CellLock0.vis, 3) eq(x.CellMark0.vis, 2)
end

-- Back without EQUIP puts back what was worn.
t = make() w, g = t.w, t.g
t.press(t.cell("Menus/Default"), "TabWeapons")
eq(w.WeaponName.text, "Assault Rifle") eq(w.WeaponBar.vis, 0) eq(w.ListTitle.text, "SKINS") eq(t.cells(), 3)
eq(w.CellMark0.vis, 3, "the default is what an untouched weapon has")
t.press(t.cell("Menus/Classic_001")) eq(#g.sets, 0) eq(w.Stage.vis, 2, "no 3D weapon: its picture")
t.press("WeaponNext") eq(w.WeaponName.text, "Brute Plasma Rifle") t.press("WeaponNext") eq(w.WeaponName.text, "Assault Rifle")
ok(t.lit("Menus/Classic_001"), "the choice is kept")
t.screen.close()
eq(#g.sets, 0) eq(g.saves, 0) eq(g.wearing(F.ARMOR), A .. "Mkiv_001") eq(g.wearing(RIFLE), nil, "nothing chosen stays so")
ok(t.stage.gone >= 1) eq(t.screen.isOpen(), false) t.screen.close() t.press("Equip") eq(#g.sets, 0) eq(t.screen.state(), "closed")

-- EQUIP on a tab takes that tab's piece only, saves, and Back keeps it.
t = make() w, g = t.w, t.g
t.press(t.cell("Menus/Default"), "TabWeapons", "Cell1", "Equip")
eq(g.wearing(RIFLE), R .. "Classic_001") eq(g.wearing(F.ARMOR), A .. "Mkiv_001") eq(g.saves, 1) eq(w.Status.text, "Equipped.")
eq(w.EquipText.text, "EQUIPPED") eq(w.CellMark1.vis, 3)
t.screen.close() eq(g.wearing(RIFLE), R .. "Classic_001") eq(g.saves, 1)

-- Helmets.
t = make() w, g = t.w, t.g
t.press("TabHelmet")
eq(w.CellName0.text, "SET'S OWN") eq(w.CellPick0.vis, 3) eq(w.CellPick1.vis, 2) ok(w.ItemText.text:find("needs an update", 1, true))
for i = 0, 23 do ok(w["Cell" .. i].vis ~= 0 or w["CellName" .. i].text ~= "Menus/Og_001", "a set without a head") end
t.press(t.cell("Menus/Default")) eq(t.stage.set.tag, A .. "Mkiv_001") eq(t.stage.helmet, nil, "shows what can be worn")
t.press("Equip") ok(w.Status.text:find("needs an update", 1, true)) eq(g.wearing(F.ARMOR), A .. "Mkiv_001")
local sent = {}
t = make({ helmet = { set = function(n) sent[#sent + 1] = n end, clear = function() sent[#sent + 1] = "clear" end, ready = function() return true end } }) w, g = t.w, t.g
t.press("TabHelmet") t.press(t.cell("Menus/Default"))
eq(t.stage.helmet.tag, A .. "MKV_Black_001", "the first of its colors that fits") t.press("Swatch0")
eq(t.stage.helmet.tag, A .. "MKV_Black_001", "one that does not is not put on: no number without extras.lua") ok(w.ItemText.text:find("one piece", 1, true)) eq(w.Equip.vis, 1)
eq(w.ItemState.text, "DOES NOT FIT MENUS/MKIV_001") eq(#sent, 0) t.press("Swatch1") eq(t.stage.helmet.tag, A .. "MKV_Black_001") eq(w.ItemText.text, 'It "works".')
t.press("Equip") eq(sent[#sent], 4) eq(w.EquipText.text, "EQUIPPED")
t.press("Cell0", "Equip") eq(sent[#sent], "clear") eq(t.stage.helmet, nil)
t.press("Cell1") t.screen.close() eq(sent[#sent], "clear", "a preview is not kept")

-- Saved looks.
t = make() w, g = t.w, t.g
t.press("SaveLook") eq(w.NamePanel.vis, 0) eq(w.NameBox.text, "Menus/Mkiv_001") eq(w.SharePanel.vis, 1)
w.NameBox.text = "First" t.press("NameOk") eq(w.NamePanel.vis, 1) eq(#t.store.list, 1)
t.press(t.cell("Menus/Default"), "SaveLook") eq(w.NamePanel.vis, 0) t.press("Cell1") eq(w.NamePanel.vis, 1, "a choice puts the panel away")
t.press("SaveLook", "NameCancel") eq(#t.store.list, 1)
t.press("Cell0", "TabLooks") eq(t.cells(), 1) eq(w.ApplyLook.vis, 1)
t.press("Cell0") eq(w.ItemName.text, "First") eq(t.stage.set.tag, A .. "Mkiv_001") eq(w.ItemState.text, "YOU CAN EQUIP EVERY PIECE") eq(#g.sets, 0)
g.wear(A .. "Default") t.press("ApplyLook") eq(g.wearing(F.ARMOR), A .. "Mkiv_001")
g.owned[P .. "Mkiv"] = nil t.press("Cell0") eq(w.ItemState.text, "1 PIECE YOU CANNOT EQUIP") ok(w.ItemText.text:find("not yours yet", 1, true))
local before = #g.sets t.press("ApplyLook") eq(#g.sets, before) ok(w.Status.text:find("Nothing was equipped", 1, true))
t.press("DeleteLook") eq(w.ConfirmPanel.vis, 0) t.press("Cell0", "ApplyLook") eq(w.ConfirmPanel.vis, 0, "the panel owns the screen")
t.press("ConfirmNo") eq(#t.store.list, 1) t.press("DeleteLook", "ConfirmYes") eq(#t.store.list, 0) eq(w.ListEmpty.vis, 3)

-- The hub.
local function row(n, name) return { id = ID .. n, name = name, code = "ABCDEFG" .. n, thumb_url = "/x?rev=a" .. n, like_count = 0 } end
local function full(n, name, look) local r = row(n, name) r.look = look return r end
local MIXED = { schema_version = 1, armor = { set = A .. "Ship_003" }, weapons = { [RIFLE] = R .. "Classic_001" } }
t = make() w, g = t.w, t.g
t.with({ 200, { looks = { row(2, "Two"), row(3, "Three") }, next_cursor = "n1" } }, { 200 }, { 200 })
t.press("TabHub") g.run()
eq(t.cells(), 2) eq(w.CellImage0Size.width, 142) eq(w.CellImage1.image, "C\\look_" .. ID .. "3_a3.jpg") eq(w.PageNext.vis, 0) eq(w.PagePrev.vis, 2)
t.with({ 200, full(2, "Two", MIXED) }, { 200 }) t.press("Cell0")
eq(w.ItemState.text, "1 PIECE YOU CANNOT EQUIP  -  ABCD-EFG2") eq(t.stage.set.tag, A .. "Ship_003", "the whole look is shown") eq(#g.sets, 0)
eq(w.CellImage0.image, "C\\look_" .. ID .. "2_a2.jpg", "the picture stays")
t.press("SaveLook") eq(#t.store.list, 1) ok(w.NamePanel.vis ~= 0)
t.press("ApplyLook") eq(g.wearing(RIFLE), R .. "Classic_001") eq(g.wearing(F.ARMOR), A .. "Mkiv_001") ok(w.Status.text:find("Ship_003: not yours yet", 1, true))
t.with({ 200, { looks = {} } }) t.press("PageNext") ok(t.asked[1].path:find("cursor=n1", 1, true)) eq(w.PagePrev.vis, 0) eq(w.PageNext.vis, 2)
t.with({ 200, { looks = {} } }) t.press("PagePrev") eq(t.asked[1].path:find("cursor", 1, true), nil)
t.with({ 200, { looks = {} } }) t.press("SortLiked") ok(t.asked[1].path:find("sort=liked", 1, true)) eq(w.SortLikedMark.vis, 3) eq(w.SortNewMark.vis, 2)
-- Typing waits for a pause; only the last text is sent.
t.with({ 200, { looks = {} } }) for _, s in ipairs({ "n", "ni", "night" }) do w.SearchBox.text = s t.press("SearchBox:changed") end
g.run() eq(#t.asked, 1) ok(t.asked[1].path:find("q=night", 1, true)) t.press("SearchBox:committed") g.run() eq(#t.asked, 1, "the same text again")
t.with({ 200, { looks = {} } }) w.SearchBox.text = "  Águila déjà  " t.press("SearchBox:committed") g.run()
ok(t.asked[1].path:find("q=%C3%81guila%20d%C3%A9j%C3%A0", 1, true), "encode all UTF-8 bytes of a look query")
-- A code opens its look at once; letters alone are searched for first.
t.with({ 200, full(4, "Four", MIXED) }) w.SearchBox.text = "abcd-efg4" t.press("SearchBox:committed") g.run()
eq(t.asked[1].path, "/looks/ABCDEFG4") eq(w.ItemName.text, "Four") eq(#g.sets, 1)
t.with({ 200, { looks = {} } }, { 404 }) w.SearchBox.text = "ABCDEFGH" t.press("SearchBox:committed") g.run() eq(t.asked[2].path, "/looks/ABCDEFGH")
eq(w.ListEmpty.text, "No looks found.")
t.with({ 0 }) w.SearchBox.text = "x" t.press("SearchBox:committed") g.run() eq(w.ListEmpty.text, "The Hub did not answer.")
-- A picture still on its way when the tab changes is not put on the new
-- tab's cells, and text typed just before does not bring the hub back.
do
    local hold = make() local ww = hold.w
    hold.with({ 200, { looks = { row(8, "Eight") } } }) hold.press("TabHub") eq(hold.asked[2].method, "FILE")
    hold.g.hold = true hold.press("SortLiked") hold.held[1](200, { looks = { row(9, "Nine") } }) eq(#hold.held, 2)
    ww.SearchBox.text = "ab" hold.press("SearchBox:changed", "TabArmor") local image = ww.CellImage0.image
    hold.held[2](200) hold.g.run() eq(ww.CellImage0.image, image) eq(ww.TabArmorMark.vis, 3) eq(#hold.held, 2)
end
-- Saving a hub look that is saved already keeps the player's own name.
do
    local mine = make()
    assert(mine.store.add("My name", MIXED))
    mine.with({ 200, { looks = { full(2, "Theirs", nil) } } }, { 200 }) mine.press("TabHub") mine.g.run()
    mine.with({ 200, full(2, "Theirs", MIXED) }) mine.press("Cell0", "SaveLook")
    eq(mine.w.Status.text, "Already in your looks.") eq(#mine.store.list, 1) eq(mine.store.list[1].name, "My name")
end
do  -- An empty answer that comes after the player left the page takes them nowhere.
    local late = make() late.with({ 200, { looks = {} } }) late.press("TabHub") late.g.run()
    late.g.hold = true late.w.SearchBox.text = "SPARTANS" late.press("SearchBox:committed") late.g.run() late.press("TabArmor")
    late.held[1](200, { looks = {} }) late.g.run() eq(late.w.TabArmorMark.vis, 3) eq(#late.held, 1)
end
-- A reply after closing changes nothing.
g.hold = true t.press("SortNew") t.screen.close() t.held[1](200, { looks = { row(2, "Late") } }) g.run() eq(#t.p.log, 0)

-- A look handed over by the launcher: shown, not equipped.
t = make({ key = "ABCD-EFG5", answers = { { 200, full(5, "Five", { schema_version = 1, armor = { set = A .. "Default" } }) } } }) w, g = t.w, t.g
eq(w.ItemName.text, "Five") eq(t.stage.set.tag, A .. "Default") eq(#g.sets, 0) t.screen.close() eq(g.wearing(F.ARMOR), A .. "Mkiv_001")
-- One that comes while the tables are still being read waits for them.
t = make({ closed = true }) t.screen.open(t.w) t.screen.openLook("ABCD-EFG5")
t.with({ 200, full(5, "Five", { schema_version = 1, armor = { set = A .. "Default" } }) }) t.g.run() eq(t.w.ItemName.text, "Five")
-- And one that comes over an open panel puts the panel away.
t.press("TabArmor", "SaveLook") eq(t.w.NamePanel.vis, 0) t.with({ 404 }) t.screen.openLook("ABCD-EFG6") eq(t.w.NamePanel.vis, 1)

-- Sharing says what becomes public first, and sends only owned pieces.
t = make() w, g = t.w, t.g
assert(t.store.add("Mine", MIXED))
t.press("TabLooks", "Cell0") t.with() t.press("ShareLook")
eq(#t.asked, 0, "nothing is sent yet") eq(w.SharePanel.vis, 0) eq(w.ShareName.text, "Mine") eq(w.ShareImage.image, "L\\armory_1_t.jpg") eq(w.SharePublicMark.vis, 3) eq(t.removed["L\\armory_1.png"], true)
ok(w.ShareText.text:find("your Hub name", 1, true)) ok(w.ShareText.text:find("Classic_001", 1, true)) eq(w.ShareText.text:find("Ship_003", 1, true), nil)
t.press("Cell0", "TabArmor", "Equip") eq(w.SharePanel.vis, 0) eq(#g.sets, 0)
t.press("ShareUnlisted") ok(w.ShareText.text:find("link or code", 1, true))
t.with({ 201, { id = ID .. 6, code = "ABCDEFG6" } }) t.press("SharePost")
eq(#t.asked, 3) eq(t.asked[1].body:find("Ship_003", 1, true), nil, "the locked set is not sent") ok(t.asked[1].body:find('"unlisted"', 1, true))
ok(w.ShareState.text:find("ABCD-EFG6", 1, true)) eq(w.ShareCancelText.text, "CLOSE") t.press("SharePost") eq(#t.asked, 3, "once")
eq(t.store.list[1].code, "ABCDEFG6") t.press("ShareCancel") eq(w.SharePanel.vis, 1)
ok(t.removed["L\\armory_1.jpg"] and t.removed["L\\armory_1_t.jpg"], "the pictures do not stay")
-- Put away while its picture is made: the next share has files of its own.
t = make({ holdPicture = true }) w = t.w
t.press("ShareLook") local first = t.stage.taken eq(w.ShareState.text, "Taking the picture...") t.press("SharePost") eq(#t.asked, 0)
t.press("ShareCancel", "ShareLook") eq(t.stage.pictured, "armory_2.png") first(true)
eq(t.removed["L\\armory_1.png"], true) eq(t.removed["L\\armory_2.png"], nil) eq(w.ShareState.text, "Taking the picture...")
t.stage.taken(true) eq(w.ShareImage.image, "L\\armory_2_t.jpg") ok(t.stage.dropped >= 1, "and the first is called off")
-- Covered meanwhile, the picture is still of what is shared, under its name.
t = make({ holdPicture = true }) w = t.w
t.press("TabWeapons") t.press(t.cell("Menus/Classic_001"), "TabArmor") t.press(t.cell("Menus/Ship_003"), "ShareLook")
eq(w.ShareName.text, "Menus/Classic_001") eq(t.stage.set.tag, A .. "Mkiv_001") t.screen.pause() t.screen.resume() eq(t.stage.set.tag, A .. "Mkiv_001")
t = make({ noPicture = true }) w = t.w
t.press("ShareLook") ok(w.ShareState.text:find("without a picture", 1, true)) eq(w.ShareText.text:find("this picture", 1, true), nil)
t.with({ 201, { id = ID .. 7, code = "ABCDEFG7" } }) t.press("SharePost") eq(#t.asked, 1)
t = make({ noHub = true }) t.press("ShareLook") ok(t.w.SharePanel.vis ~= 0) ok(t.w.Status.text:find("Lobby", 1, true))
t.press("TabHub") ok(t.w.ListEmpty.text:find("Lobby", 1, true))

-- Turning, tabs by shoulder, and coming back from the store.
t = make() w, g = t.w, t.g
eq(t.stage.turn, 8, "it turns slowly by itself") t.press("Cell1") eq(t.stage.turn, 8, "through a change")
t.press("Turn") eq(t.stage.turn, 0) t.press("Cell0") eq(t.stage.turn, 0, "stopped is stopped") t.press("Turn") eq(t.stage.turn, 8)
t.press("TurnLeft") eq(t.stage.turn, 80) t.press("Cell0") eq(t.stage.turn, 80) t.press("TurnStop") eq(t.stage.turn, 0) g.run() eq(t.stage.turn, 8, "and goes on after a while")
t.press("TurnGrab", "TurnDrop", "Turn") g.run() eq(t.stage.turn, 0, "F1 while it waits stops it") t.press("Turn") eq(t.stage.turn, 8)
t.press("TurnLeft", "TurnStop", "TurnRight") g.run() eq(t.stage.turn, -80, "a new turn is not ended by the last one's wait") t.press("TurnStop") g.run()
t.press("SaveLook") eq(t.stage.turn, 0, "still behind a panel") t.press("NameCancel") eq(t.stage.turn, 8)
local faced = t.stage.faced t.press("ShareLook") eq(t.stage.faced, faced + 1, "the picture is of its front") t.press("ShareCancel") eq(t.stage.turn, 8)
t.press("TurnLeft", "TurnStop", "ShareLook") eq(t.stage.faced, faced + 1, "or the way it was turned by hand") t.press("ShareCancel")
t.screen.pause() eq(t.stage.turn, 0) g.run() eq(t.stage.turn, 0, "not under another screen") t.screen.resume() eq(t.stage.turn, 8)
t.press("TabHelmet") eq(t.stage.faced, faced + 2, "a tab starts from the front") eq(t.stage.turn, 8) t.press("TabArmor")
t.press("NextTab") eq(w.TabHelmetMark.vis, 3) eq(w.TabArmorMark.vis, 2) t.press("PrevTab") eq(w.TabArmorMark.vis, 3)
eq(w["CellLock" .. t.cell("Menus/Ship_003"):match("%d+")].vis, 3) g.owned[P .. "Ship3"] = true t.screen.pause() t.screen.resume()
eq(w["CellLock" .. t.cell("Menus/Ship_003"):match("%d+")].vis, 2, "bought meanwhile")
-- A reward put on from the game's own page is not undone by Back.
t.screen.pause() g.wear(A .. "MKV_Black_001") t.screen.resume() eq(w.EquipText.text, "EQUIPPED") eq(t.stage.set.tag, A .. "MKV_Black_001")
t.press("Cell22", "Swatch9", "Nonsense", "Cell99", "NameOk", "SharePost", "ConfirmYes") eq(#t.p.log, 0)
t.screen.close() eq(g.wearing(F.ARMOR), A .. "MKV_Black_001")

-- The mouse: a drag turns, the wheel zooms, and nothing asks for the mouse
-- before the press or after the release.
t = make() w, g = t.w, t.g
local wheel, mouse, asks = w.Zoom, { X = 500, Y = 300 }, 0
wheel.at = 320
function wheel:GetScrollOffset() return self.at end
function wheel:GetScrollOffsetOfEnd() return 320 end
function wheel:SetScrollOffset(v) self.at = v end
function wheel:ScrollToEnd() self.at = 320 end
g.objects["/Script/UMG.Default__WidgetLayoutLibrary"] = F.object("layout", { GetViewportSize = function() return { X = 2000, Y = 1000 } end,
    GetViewportScale = function() return 0.5 end, GetMousePositionOnViewport = function() asks = asks + 1 return { X = mouse.X * 2, Y = mouse.Y * 2 } end })
local function step() local due = g.after g.after = {} for _, d in ipairs(due) do (type(d) == "table" and d.fn or d)() end end
t.press("TurnGrab") eq(t.stage.turn, 0, "the hand stops the turn") step() eq(t.stage.drags, nil, "not moved")
mouse.X, mouse.Y = 600, 350 step() eq(#t.stage.drags, 1) eq(t.stage.drags[1][1], -20) ok(math.abs(t.stage.drags[1][2] - 0.05) < 1e-9)
step() eq(#t.stage.drags, 1) t.press("TurnDrop") local had = asks step() step() eq(asks, had) eq(#g.after, 0, "nothing runs after the release")
eq(t.stage.turn, 8) t.press("TurnGrab", "TurnDrop", "TurnGrab") for _ = 1, 3 do step() end eq(t.stage.turn, 0, "held again") t.press("TurnDrop") g.run()
t.press("TurnGrab", "TabWeapons") had = asks g.run() eq(asks, had, "another tab lets go")
t.press("TurnGrab") t.screen.pause() had = asks g.run() eq(asks, had) t.screen.resume()
wheel.at = 80 t.press("Zoom:changed") eq(t.stage.near, 0.75)
t.press("TabHelmet") eq(t.stage.near, 0.8, "helmets are seen near") ok(math.abs(wheel.at - 64) < 0.01, "the wheel goes on from there")
t.press("TurnNear") eq(t.stage.near, 0) eq(wheel.at, 320) t.press("TurnNear") eq(t.stage.near, 0.8) t.press("TabArmor") eq(t.stage.near, 0)
-- Naming a look, the figure can still be turned; the name stays.
t.press("SaveLook") eq(w.NamePanel.vis, 0) t.press("TurnGrab", "TurnDrop", "Zoom:changed") eq(w.NamePanel.vis, 0) t.press("NameCancel")
t.press("TurnGrab", "SaveLook") had = asks g.run() eq(asks, had, "a panel takes the hand off the figure") t.press("NameCancel")
-- A look from a link is shown whole, whatever tab was open.
t.press("TabHelmet", "TurnGrab") eq(t.stage.near, 0.8) t.screen.openLook("ABCDEFG2") eq(t.stage.near, 0) had = asks g.run() eq(asks, had)
eq(#t.p.log, 0, table.concat(t.p.log, "; ")) t.press("TurnGrab") t.screen.close() g.run() eq(#g.after, 0)

-- No 3D preview: the pictures still serve.
t = make({ noStage = true }) eq(t.w.Status.text, "The preview could not be built.") eq(t.w.Stage.vis, 2) eq(t.cells(), 5)
local EXTRAS = { [F.ARMOR] = { default = 127, { variant = "stone_001", name = "Stone", code = 119, chest = "stone_001", helmet = "stone_001" } } }
-- What no table offers: listed last, worn in MJOLNIR matches.
do
    local put
    local x = make({ extras = EXTRAS, helmet = { set = function() return true end, clear = function() end, ready = function() return true end,
        loadout = function(text) put = text return true end } })
    eq(x.cell("Stone"), "Cell5") x.press("Cell5") eq(x.w.ItemState.text, "MJOLNIR MATCHES ONLY") eq(x.w.GetItem.vis, 1) eq(x.w.Equip.vis, 0)
    x.press("Equip") eq(put, "0:119:1") eq(#x.g.sets, 0) x.screen.close()
end
-- Helmets that do not go on the chosen set: last, faded, looked at only.
do
    local x = make({ extras = EXTRAS, helmet = { set = function() return true end, clear = function() end, ready = function() return true end } })
    x.p.catalog.setHeads({ default = "default", mkiv_001 = "mkiv_001", mkv_black_001 = "x", mkv_blue_001 = "x", og_001 = nil })
    x.press("TabHelmet") local ship = x.cell("Menus/Ship_003") eq(x.w[ship].opacity, 0.3) eq(x.w[x.cell("Menus/Default")].opacity, nil)
    ok(tonumber(ship:match("%d+")) > tonumber(x.cell("Menus/Default"):match("%d+")))
    x.press(ship) eq(x.w.Equip.vis, 1) eq(x.w.ItemState.text, "DOES NOT FIT MENUS/MKIV_001") ok(x.w.ItemText.text:find("one piece", 1, true))
    x.press("TabArmor") ok(x.w[x.cell("Menus/Ship_003")].opacity ~= 0.3, "only as a helmet") x.press(x.cell("Menus/Og_001"), "TabHelmet")
    eq(x.w[x.cell("Menus/Default")].opacity, 0.3, "a set that takes none") ok(x.w.ItemText.text:find("takes no other helmet", 1, true))
end
-- A color of the player's own.
do
    local color, under
    local x = make({ helmet = { set = function() return true end, clear = function() end, ready = function() return true end,
        loadout = function() return true end, paint = function(c, b) color, under = c, b return true end } })
    local y = x.w
    x.press(x.cell("Menus/Default")) eq(y.Swatch3.vis, 0, "after the game's own colors") eq(y.CustomPanel.vis, 1)
    y.HexName.natural, y.ColorTitle.natural, y.ColorName.natural = 264, 520, 600
    x.press("Swatch3") eq(y.CustomPanel.vis, 0) eq(y.ColorName.text, "CUSTOM") eq(y.SwatchMark3.vis, 3) eq(x.stage.set.tag, A .. "MKV_Black_001", "over the nearest one owned")
    x.g.run()
    eq(y.HexName.scale.X, 0.5, "label before the hex field")
    eq(y.ColorTitle.Slot.size.SizeRule, 1)
    eq(y.ColorTitle.scale.X, 0.5) eq(y.ColorName.scale.X, 0.5) eq(y.ColorName.pivot.X, 1)
    local reads = y.ColorTitle.reads
    eq(y.HexBox.text, x.stage.hue:upper()) eq(y.ItemName.text, "Menus/Default") eq(color, nil, "nothing is put on yet")
    y.HexBox.text = "00f" x.press("HexBox:changed") ok(x.stage.hue ~= "#0000ff") y.HexBox.text = "0000ff" x.press("HexBox:changed") eq(x.stage.hue, "#0000ff")
    eq(y.HueBar.at, 2 / 3) eq(y.SatBar.at, 1) eq(y.HexBox.text, "0000ff", "left as it was typed")
    x.g.run() -- this color makes UNLOCK INFO visible
    local before = y.passes
    y.LightBar.at = 0.5 x.press("LightBar:changed") eq(x.stage.hue, "#000080") eq(y.HexBox.text, "#000080")
    x.g.run()
    eq(y.passes, before, "dragging a slider without changing the controls needs no layout")
    x.press("LightBar:changed") eq(x.stage.hue, "#000080") for _ = 1, 30 do x.press("LightUp") end eq(x.stage.hue, "#0000ff")
    for _ = 1, 36 do x.press("HueUp") end eq(x.stage.hue:sub(1, 5), "#0000", "round once") for _ = 1, 40 do x.press("SatDown") end eq(x.stage.hue, "#ffffff")
    x.g.run()
    eq(y.ColorTitle.reads, reads, "color captions stay put even if UNLOCK INFO changes")
    y.HexBox.text = "#0000FF" x.press("HexBox:committed")
    x.press("Equip") eq(color, 127) eq(under, 5, "blue is the nearest, a reward") eq(y.EquipText.text, "EQUIPPED") x.press("HueUp") eq(y.EquipText.text, "EQUIP") eq(color, 127)
    x.press("HueDown") x.press("SaveLook") y.NameBox.text = "Blue" x.press("NameOk") eq(x.store.list[1].look.armor.color, "#0000ff")
    -- Another set has none; back, it is there again. One of the game's own ends it.
    x.press(x.cell("Menus/Mkiv_001")) eq(x.stage.hue, nil) eq(y.CustomPanel.vis, 1) x.press(x.cell("Menus/Default")) eq(x.stage.hue, "#0000ff")
    y.ColorTitle.natural, y.ColorName.natural = 260, 220
    x.press("Swatch1") x.g.run()
    eq(y.ColorTitle.Slot.size.SizeRule, 0, "shorter color names restore automatic sizing")
    eq(y.ColorTitle.scale.X, 1) eq(y.ColorName.scale.X, 1)
    eq(x.stage.hue, nil) eq(y.CustomPanel.vis, 1) eq(y.ColorName.text, "Menus/black") x.press("Equip") eq(color, nil)
    x.press("TabLooks", "Cell0") eq(x.stage.hue, "#0000ff") ok(y.ItemText.text:find("Color: #0000FF", 1, true)) x.press("ApplyLook") eq(color, 127)
    x.press("TabArmor") eq(y.CustomPanel.vis, 0) eq(y.EquipText.text, "EQUIPPED")
    -- Changed under the screen, as a color resumed late is: shown, unless the player is choosing another.
    x.screen.pause() x.p.ownership.apply({ schema_version = 1, armor = { set = A .. "MKV_Black_001", color = "#ff0000" } })
    x.screen.resume() eq(x.stage.hue, "#ff0000") eq(y.HueBar.at, 0) eq(y.EquipText.text, "EQUIPPED")
    x.press("HueUp") local mine = x.stage.hue x.screen.pause()
    x.p.ownership.apply({ schema_version = 1, armor = { set = A .. "MKV_Black_001", color = "#00ff00" } }) x.screen.resume() eq(x.stage.hue, mine)
    x.press("TabHelmet") eq(y.CustomPanel.vis, 1) eq(#x.p.log, 0, table.concat(x.p.log, ";"))
end
-- Closed while the tables are being read.
t = make({ closed = true }) t.screen.open(t.w) t.screen.close() t.g.run() eq(#t.g.sets, 0) eq(t.stage.up, false)
-- Existing UMG panels use automatic sizing. Simulate wide glyphs and
-- longer translations without touching any of the player's actual text.
do
    local original = rawget(_G, "MJOLNIRLocale")
    local long = "ASPECTOS PERSONALIZADOS DE LAS ARMAS DEL PELOTÓN"
    _G.MJOLNIRLocale = dofile(F.SCRIPTS .. "Locale.lua").english()
    _G.MJOLNIRLocale.messages["armory.tab.weapons"] = long
    local x = make({ closed = true })
    _G.MJOLNIRLocale = original
    local ui = x.w
    ui.TabLooksText.natural = 272
    ui.TabHubText.live = false -- stale handle from an earlier pack
    ui.Watermark.natural, ui.FooterBarRow.natural = 480, 3480
    ui.PagePrevText.natural, ui.PageNextText.natural, ui.PageText.natural = 298, 298, 580
    ui.SaveLookText.natural, ui.ShareLookText.natural = 496, 124
    x.screen.open(ui) x.g.run()
    eq(ui.TabWeaponsText.text, long)
    eq(ui.TabWeaponsText.scale.X, 136 / (utf8.len(long) * 12))
    eq(ui.TabLooksText.scale.X, 0.5) eq(ui.TabLooksText.pivot.X, 0.5)
    eq(ui.TabHubText.reads, nil)
    eq(ui.PageText.scale.X, 0.5)
    eq(ui.PagePrevText.scale.X, 0.5)
    eq(ui.PageNext.Slot.size.SizeRule, 1)
    eq(ui.SaveLookText.scale.X, 0.5) eq(ui.ShareLookText.scale.X, 1)
    eq(ui.FooterBarRow.scale.X, 0.5)
    local before = ui.passes
    ui.FooterBarRow.natural = 920
    x.screen.hintsChanged() x.screen.hintsChanged() x.g.run()
    eq(ui.passes, before + 1, "batch device changes")
    eq(ui.FooterBarRow.scale.X, 1)
    eq(ui.TabLooksText.reads, 1, "unchanged tabs need no layout")
    ui.SortNewText.natural, ui.SortLikedText.natural = 224, 224
    x.with({ 200, { looks = {} } })
    x.press("TabHub") x.g.run()
    eq(ui.SortNewText.scale.X, 0.5)
    eq(ui.SortLiked.Slot.size.SizeRule, 1, "keep the search field usable")
    before = ui.passes
    x.screen.hintsChanged() x.screen.close() x.g.run()
    eq(ui.passes, before, "discard a pending layout when its screen closes")
end

-- Local labels never replace typed text, game-owned names or armor ids.
do
    local original = rawget(_G, "MJOLNIRLocale")
    _G.MJOLNIRLocale = dofile(F.SCRIPTS .. "Locale.lua").load("mods/MJOLNIRCore", "es-419")
    local es = make()
    local ui = es.w
    eq(ui.Title.text, "ARMERÍA")
    eq(ui.Watermark.text, "MJOLNIR MULTIJUGADOR")
    eq(ui.HintAct0.text, "SELECCIONAR")
    eq(ui.HintAct1.text, "ATRÁS")
    eq(ui.TabWeaponsText.text, "ARMAS")
    eq(ui.ListTitle.text, "ARMADURAS")
    eq(ui.NameBox.hint, "NOMBRE DEL ESTILO")
    eq(ui.NameBox.text, "")
    eq(ui.SearchBox.hint, "BUSCAR ESTILOS")
    eq(ui.ConfirmYesText.text, "SÍ")
    eq(es.stage.set.tag, A .. "Mkiv_001")
    ok(es.lit("Menus/Mkiv_001"), "the game's own item name")
    eq(ui.ItemState.text, "EQUIPADO")
    es.press(es.cell("Menus/Ship_003"))
    eq(ui.ItemState.text, "BLOQUEADO  -  EDICIÓN O COMPLEMENTO")
    es.press("Equip")
    ok(ui.Status.text:find("aún no lo tienes", 1, true))
    eq(#es.g.sets, 0)
    es.press("TabLooks")
    eq(ui.ListTitle.text, "MIS ESTILOS")
    eq(ui.ListEmpty.text, "Aquí verás los estilos que guardes.")
    es.press("TabArmor")
    es.press(es.cell("Menus/Mkiv_001"))
    ui.NameTitle.natural = 1136
    es.press("SaveLook") es.g.run()
    eq(ui.NameTitle.scale.X, 0.5)
    local name = "Peña %1 {name}"
    ui.NameBox.text = name
    es.press("NameOk")
    eq(es.store.list[1].name, name)
    eq(ui.Status.text, "Se guardó como «Peña %1 {name}» en MIS ESTILOS.")
    es.press("TabLooks", "Cell0")
    eq(ui.ItemState.text, "PUEDES EQUIPAR TODAS LAS PIEZAS")
    ui.ConfirmYesText.natural, ui.ConfirmPanelFrame.height = 608, 2640
    es.press("DeleteLook") es.g.run()
    eq(ui.ConfirmYesText.scale.X, 0.5) eq(ui.ConfirmPanelFrame.scale.Y, 0.5)
    eq(ui.ConfirmText.text, "¿Quieres eliminar «Peña %1 {name}» de tus estilos?")
    ui.SharePostText.natural, ui.ShareCancelText.natural = 640, 400
    ui.ShareUnlistedText.natural, ui.SharePanelFrame.height = 488, 1650
    es.press("ConfirmNo", "ShareLook") es.g.run()
    eq(ui.ShareUnlistedText.scale.X, 0.5)
    eq(ui.SharePostText.scale.X, 0.5)
    eq(ui.ShareCancel.Slot.size.SizeRule, 1)
    eq(ui.SharePanelFrame.scale.Y, 0.8)
    eq(#es.asked, 0)
    ok(ui.ShareText.text:find("tu nombre en el Hub", 1, true))
    es.press("ShareUnlisted")
    ok(ui.ShareText.text:find("el enlace o el código", 1, true))
    es.with({ 201, { id = ID .. 9, code = "ABCDEFG9" } })
    ui.SharePanelFrame.height = 810
    es.press("SharePost") es.g.run()
    eq(ui.ShareCancelText.scale.X, 1, "completion releases the space for SHARE")
    eq(ui.ShareCancel.Slot.size.SizeRule, 0)
    eq(ui.SharePanelFrame.scale.Y, 1)
    eq(ui.ShareCancelText.text, "CERRAR")
    ok(ui.ShareState.text:find("ABCD-EFG9", 1, true))
    ok(es.asked[1].body:find('"unlisted"', 1, true))
    ok(es.asked[1].body:find(name, 1, true))
    eq(es.store.list[1].code, "ABCDEFG9")
    es.screen.close()
    _G.MJOLNIRLocale = original
end

F.done("armory screen")
