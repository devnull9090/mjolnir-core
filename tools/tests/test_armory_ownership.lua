-- mods/MJOLNIRArmory/Scripts/ownership.lua: every route to the game's
-- setters asks the game whether each piece is owned, and Back puts back
-- exactly what was worn.
local F = dofile("tools/tests/test_armory_fakes.lua")
local eq, ok = F.eq, F.ok
local A, R, B = F.ARMOR .. ".", "Blam.Customization.AssaultRifle.", "Blam.Customization.BrutePlasmaRifle."
local P = "Blam.CustomizationPackage."

local function make(helmet)
    local g = F.game()
    F.tables(g)
    local p = F.parts(g, helmet)
    p.catalog.load()
    g.owned[P .. "Mkiv"], g.owned[P .. "ArClassic"] = true, true
    return g, p.ownership, p.catalog, p
end
local function look(set, helmet, weapons)
    return { schema_version = 1, armor = set and { set = set, helmet = helmet } or nil, weapons = weapons }
end
local function reasons(list)
    local out = {}
    for _, s in ipairs(list) do out[#out + 1] = s.piece .. ":" .. (s.tag:match("[^.]+$")) .. ":" .. s.reason end
    table.sort(out)
    return table.concat(out, " ")
end

local g, own, cat = make()
local function item(tag) return cat.item(tag) end

-- Owned is the game's answer, and only for a real row.
ok(own.owns(item(A .. "Default")), "the base set") ok(own.owns(item(A .. "Mkiv_001")))
eq(own.owns(item(A .. "Ship_003")), false) eq(own.owns(nil), false) eq(own.owns("x"), false)
eq(own.owns({ tag = A .. "Secret_001", package = "" }), false, "an item no table holds")
eq(own.owns({ row = true, tag = A .. "x" }), false, "a package that was not read")
g.failing = true eq(own.owns(item(A .. "Mkiv_001")), false, "an error is a no") g.failing = nil
local pc = g.engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
pc.live = false eq(own.owns(item(A .. "Default")), false, "no player, no answer") pc.live = true

g.forsale[P .. "Ship3"], g.earnable[P .. "Black"] = true, true
eq(own.state(item(A .. "Mkiv_001")), "owned") eq(own.state(item(A .. "Ship_003")), "buy")
eq(own.state(item(A .. "MKV_Black_001")), "earn") eq(own.state(item(A .. "Secret_001")), "locked", "no way to get it that the game tells of")
eq(own.state(nil), "hidden")

-- The game's own way to get a piece, never for one that is hidden or owned.
eq(own.getItem(item(A .. "Secret_001")), false) eq(own.getItem(item(A .. "Mkiv_001")), false) eq(g.store, nil)
ok(own.getItem(item(A .. "MKV_Black_001"))) eq(g.challenge, P .. "Black") eq(g.store, nil)
ok(own.getItem(item(A .. "Ship_003"))) eq(g.store, P .. "Ship3")

-- Resolving drops what is unknown, locked or in the wrong place.
local r = own.resolve(look(A .. "Mkiv_001", A .. "Ship_003", { [R:sub(1, -2)] = R .. "Twenty_001",
    ["Blam.Customization.Nope"] = "Blam.Customization.Nope.X", [B:sub(1, -2)] = B .. "Brute" }))
eq(r.set, item(A .. "Mkiv_001")) eq(r.helmet, nil) eq(r.weapons[B:sub(1, -2)], item(B .. "Brute"))
eq(reasons(r.skipped), "helmet:Ship_003:locked weapon:Twenty_001:locked weapon:X:unknown")
eq(own.resolve(look(R .. "Classic_001")).set, nil, "a rifle skin is not armor")
eq(#g.sets, 0, "resolving changes nothing")

-- Applying: the owned part, saved, with the rest named.
local result = own.apply(look(A .. "Mkiv_001", nil, { [R:sub(1, -2)] = R .. "Classic_001", [B:sub(1, -2)] = B .. "Brute" }))
eq(result.count, 3) eq(result.saved, true) eq(#result.skipped, 0) eq(g.saves, 1)
eq(g.wearing(F.ARMOR), A .. "Mkiv_001") eq(g.wearing(R:sub(1, -2)), R .. "Classic_001")
local calls = #g.sets
result = own.apply(look(A .. "Ship_003", nil, { [R:sub(1, -2)] = R .. "Twenty_001" }))
eq(result.count, 0) eq(#g.sets, calls, "a locked look equips nothing") eq(result.saved, false) eq(g.saves, 1)
own.apply(look(A .. "mkiv_001")) eq(#g.sets, calls, "worn already")

-- Owned at first, lost before the press: asked again.
g.owned[P .. "ArTwenty"] = true
ok(own.resolve(look(nil, nil, { [R:sub(1, -2)] = R .. "Twenty_001" })).weapons[R:sub(1, -2)])
g.owned[P .. "ArTwenty"] = nil
own.apply(look(nil, nil, { [R:sub(1, -2)] = R .. "Twenty_001" }))
eq(g.wearing(R:sub(1, -2)), R .. "Classic_001")

-- No unowned item reaches the setter by any route, whatever is asked for.
for _, set in ipairs(cat.objects[1].items) do
    for _, head in ipairs(cat.objects[1].items) do
        own.apply(look(set.tag, head.tag, { [R:sub(1, -2)] = R .. "Twenty_001" }))
    end
end
for _, tag in ipairs(g.sets) do ok(own.owns(item(tag)), "equipped but not owned: " .. tag) end

-- A mixed helmet without the native half: the set's own, and it is said.
local g2, own2, _, p2 = make()
g2.owned[P .. "Ship3"] = true
result = own2.apply(look(A .. "Mkiv_001", A .. "Ship_003"))
eq(reasons(result.skipped), "helmet:Ship_003:update") eq(g2.wearing(F.ARMOR), A .. "Mkiv_001") eq(own2.helmetsReady(), false)
eq(own2.mixedHelmet(), nil) eq(p2.mix, nil)

-- With it.
local sent, ready = {}, true
-- As the DLL: a donor without the body it is for is refused.
local native = { set = function(n, under)
    if type(under) ~= "number" or under == n then return false, "the body is not a selection from 0 to 127" end
    sent[#sent + 1], sent.body = n, under
    return true, "ok"
end, clear = function() sent[#sent + 1] = "clear" end, ready = function() return ready end }
local g3, own3, cat3, p3 = make(native)
result = own3.apply(look(A .. "Mkiv_001", A .. "Ship_003"))
eq(reasons(result.skipped), "helmet:Ship_003:locked", "the helmet's own package") eq(sent[1], "clear")
g3.owned[P .. "Ship3"] = true
result = own3.apply(look(A .. "Mkiv_001", A .. "Ship_003"))
eq(#result.skipped, 0) eq(sent[2], 2, "the helmet's number") eq(sent.body, cat3.selection(cat3.item(A .. "Mkiv_001")), "and its body's") eq(own3.mixedHelmet(), cat3.item(A .. "Ship_003"))
eq(p3.mix.set .. p3.mix.helmet, A .. "Mkiv_001" .. A .. "Ship_003")
-- A locked set leaves the one worn, under an owned helmet.
r = own3.resolve(look(A .. "Og_001", A .. "Ship_003"))
eq(r.set, cat3.item(A .. "Mkiv_001")) eq(r.helmet, cat3.item(A .. "Ship_003")) eq(reasons(r.skipped), "armor:Og_001:locked")
r = own3.resolve(look(A .. "Og_001")) eq(r.set, nil)
own3.apply(look(A .. "Mkiv_001")) eq(sent[#sent], "clear", "back to the set's own") eq(p3.mix, nil)
-- A mix that cannot travel is not shown and not sent.
r = own3.resolve(look(A .. "Default", A .. "Ship_003")) eq(r.helmet, nil, "a default body has no number") eq(reasons(r.skipped), "helmet:Ship_003:fixed")
r = own3.resolve(look(A .. "Ship_003", A .. "Default")) eq(r.helmet, nil) eq(reasons(r.skipped), "helmet:Default:fixed")
g3.owned[P .. "Og"] = true cat3.setHeads({ mkiv_001 = "mkiv_001", ship_003 = "ship_003" })
r = own3.resolve(look(A .. "Og_001", A .. "Ship_003")) eq(r.set, cat3.item(A .. "Og_001")) eq(r.helmet, nil, "one piece: two helmets otherwise")
g3.owned[P .. "Og"] = nil
own3.apply(look(nil, nil, { [R:sub(1, -2)] = R .. "Classic_001" })) eq(#sent, 3, "a weapon look leaves the helmet")
ready = false eq(own3.helmetsReady(), false) ready = true
-- Next session.
eq(own3.wearSaved({ set = A .. "Default", helmet = A .. "Ship_003" }), false, "another set is worn now")
sent[#sent + 1] = 2 eq(own3.wearSaved(nil), false) eq(sent[#sent], "clear", "one left over from before a reload")
ok(own3.wearSaved({ set = A .. "Mkiv_001", helmet = A .. "Ship_003" })) eq(sent[#sent], 2)
own3.apply(look(A .. "Mkiv_001")) g3.owned[P .. "Ship3"] = nil
eq(own3.wearSaved({ set = A .. "Mkiv_001", helmet = A .. "Ship_003" }), false, "no longer owned") eq(sent[#sent], "clear")

-- Rewards not earned: worn in MJOLNIR matches, never written to the game.
do
    local text, up = nil, true
    local function lender() return { clear = function() end, ready = function() return up, "the simulation is not loaded yet" end,
        set = function(n, under) return type(under) == "number" and n ~= under end,
        loadout = function(s) if not up and s ~= "" then return false, "the simulation is not loaded yet" end text = s return true, "ok" end } end
    local g8, own8, cat8, p8 = make(lender())
    local RIFLE = R:sub(1, -2)
    g8.earnable[P .. "Og"], g8.earnable[P .. "ArTwenty"], g8.forsale[P .. "Ship3"] = true, true, true
    g8.wear(A .. "Mkiv_001") local before = #g8.sets
    local og = cat8.item(A .. "Og_001")
    eq(own8.state(og), "lent") eq(own8.source(og), "earn") eq(own8.owns(og), false) ok(own8.wearable(og))
    for _, name in ipairs({ "Ship_003", "Secret_001" }) do
        eq(own8.wearable(cat8.item(A .. name)), false, name .. ": from an edition, or nobody can say")
        eq(own8.apply(look(A .. name)).count, 0)
    end
    eq(text, nil)
    local res = own8.apply(look(A .. "Og_001", nil, { [RIFLE] = R .. "Twenty_001" }))
    eq(res.count, 2) eq(res.borrowed, 2) eq(res.saved, true) eq(#g8.sets, before) eq(g8.saves, 0)
    eq(text, "0:6:1 1:2:-1", "over the set worn; the rifle had none") eq(own8.worn(F.ARMOR), og.tag) eq(own8.equipped(F.ARMOR), A .. "Mkiv_001")
    eq(p8.lent[F.ARMOR].skin, og.tag) eq(p8.lent[F.ARMOR].over, A .. "Mkiv_001") eq(p8.lent[RIFLE].over, nil)
    -- Another set in the game's own menu shows instead, until the old one is back.
    g8.owned[P .. "Black"] = true g8.wear(A .. "MKV_Black_001") eq(own8.worn(F.ARMOR), A .. "MKV_Black_001") g8.wear(A .. "Mkiv_001") eq(own8.worn(F.ARMOR), og.tag)
    -- An owned piece takes its place, the same one as under it too.
    own8.apply(look(A .. "Mkiv_001")) eq(text, "1:2:-1") eq(own8.worn(F.ARMOR), A .. "Mkiv_001") eq(p8.lent[F.ARMOR], nil)
    -- As a helmet, over an owned set and over a lent one.
    g8.earnable[P .. "Blue"] = true
    eq(#own8.apply(look(A .. "Mkiv_001", A .. "MKV_Blue_001")).skipped, 0) eq(own8.mixedHelmet(), cat8.item(A .. "MKV_Blue_001"))
    eq(#own8.apply(look(A .. "Og_001", A .. "MKV_Blue_001")).skipped, 0) eq(own8.mixedHelmet(), cat8.item(A .. "MKV_Blue_001")) eq(p8.mix.set, og.tag)
    -- The next session: asked again while the game does not know yet, and
    -- what is still waited for is not forgotten by a new choice.
    local saved = p8.lent
    up = false
    local g9, own9, _, p9 = make(lender()) g9.wear(A .. "Mkiv_001") g9.earnable[P .. "Og"] = true text = nil
    eq(own9.wearLent(saved), false, "the rifle's reward is not known yet") eq(own9.worn(F.ARMOR), og.tag) eq(text, nil)
    own9.retry() eq(text, nil) up = true own9.retry() eq(text, "0:6:1")
    own9.apply(look(A .. "Mkiv_001")) eq(text, "") eq(p9.lent[RIFLE].skin, R .. "Twenty_001") eq(p9.lent[F.ARMOR], nil)
    g9.earnable[P .. "ArTwenty"] = true eq(own9.wearLent(p9.lent), true) eq(text, "1:2:-1")
    text = "left" eq(make(lender()) and select(2, make(lender())).wearLent(nil), true) eq(text, "", "one left over from before a reload")
    -- A moment with nobody to ask is not a no: they go on after it.
    text = nil up = false own9.apply(look(A .. "Og_001")) up = true
    local pc = g9.engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController
    g9.engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController = nil own9.retry() eq(text, nil)
    g9.engine.GameViewport.GameInstance.LocalPlayers[1].PlayerController = pc own9.retry() eq(text, "0:6:1 1:2:-1")
    -- The same for one the game says no about for a while.
    up = false own9.apply(look(A .. "Og_001")) up = true g9.earnable[P .. "Og"] = nil own9.retry() eq(text, "1:2:-1")
    g9.earnable[P .. "Og"] = true own9.retry() eq(text, "0:6:1 1:2:-1")
    -- Armor waited for is told apart from a weapon.
    local g12, own12 = make(lender()) g12.earnable[P .. "Og"] = true
    local all, armor = own12.wearLent({ [RIFLE] = { skin = R .. "Twenty_001" }, [F.ARMOR] = { skin = A .. "Og_001" } }) eq(all, false) eq(armor, false)
    g12.earnable[P .. "Og"] = nil all, armor = select(2, make(lender())).wearLent({ [F.ARMOR] = { skin = A .. "Og_001" } }) eq(all, false) eq(armor, true)
    -- A Waypoint reward the game knows nothing of, and an older native half.
    local way = cat8.item(A .. "Secret_001") local was = way.package
    way.package = P .. "WaypointUnlock_secret_001" eq(own8.state(way), "lent") way.package = was
    local g10, own10, cat10 = make({ clear = function() end, ready = function() return true end, set = function() return true end })
    g10.earnable[P .. "Og"] = true eq(own10.state(cat10.item(A .. "Og_001")), "earn") eq(own10.apply(look(A .. "Og_001")).count, 0)
end

-- A locked set under a helmet it cannot have: nothing is on, nothing comes off.
do
    local g11, own11, cat11 = make({ clear = function() end, ready = function() return true end, set = function() return true end })
    g11.owned[P .. "Black"] = true g11.wear(A .. "Mkiv_001") own11.apply(look(A .. "Mkiv_001", A .. "MKV_Black_001")) ok(own11.mixedHelmet())
    local res = own11.apply(look(A .. "Ship_003", A .. "Default")) eq(res.count, 0) ok(own11.mixedHelmet()) eq(own11.resolve(look(A .. "Ship_003", A .. "Default")).set, nil)
end

-- Chosen before the simulation is loaded: kept, and sent once it is.
do
    local up, why, refuse, got = false, "the simulation is not loaded yet", false, {}
    local g5, own5, cat5, p5 = make({ clear = function() end, ready = function() return up, why end,
        set = function(n, under) assert(type(under) == "number") got[#got + 1] = n if refuse then return false, "the donor cannot be mixed" end return true, "ok" end })
    g5.owned[P .. "Ship3"] = true
    local mix = look(A .. "Mkiv_001", A .. "Ship_003")
    eq(#own5.apply(mix).skipped, 0) eq(#got, 0) eq(own5.mixedHelmet(), cat5.item(A .. "Ship_003")) ok(p5.mix)
    own5.retry() eq(#got, 0) up = true own5.retry() eq(got[1], 2) own5.retry() eq(#got, 1, "once")
    refuse = true
    eq(reasons(own5.apply(mix).skipped), "helmet:Ship_003:failed") eq(own5.mixedHelmet(), nil, "a refusal clears the old one") eq(p5.mix, nil)
    eq(own5.wearSaved({ set = A .. "Mkiv_001", helmet = A .. "Ship_003" }), true)
    for _ = 1, 100 do own5.retry() end
    ok(#got < 70, "gives up") eq(own5.mixedHelmet(), nil)
    up, why = false, "no addresses for simulation 00000000" eq(own5.helmetsReady(), false)
end

-- Another set put on in the game's own menu takes the mix off with it.
do
    local g6, own6, cat6 = make({ clear = function() end, ready = function() return true end, set = function(_, under) return type(under) == "number" end })
    g6.owned[P .. "Ship3"] = true
    own6.apply(look(A .. "Mkiv_001", A .. "Ship_003")) ok(own6.mixedHelmet())
    own6.apply(look(A .. "Default")) eq(own6.mixedHelmet(), nil)
end

-- A helmet from an earlier session that comes back between a screen's
-- opening and its closing stays, and stays remembered.
do
    local g7, own7, cat7, p7 = make({ clear = function() end, ready = function() return true end, set = function() return true, "ok" end })
    g7.owned[P .. "Ship3"] = true g7.wear(A .. "Mkiv_001")
    local opened = own7.snapshot()
    p7.mix = "kept"
    ok(own7.wearSaved({ set = A .. "Mkiv_001", helmet = A .. "Ship_003" }))
    eq(own7.restore(opened), false) eq(own7.mixedHelmet(), cat7.item(A .. "Ship_003")) eq(p7.mix, "kept")
    -- One the player took off here does come back.
    opened = own7.snapshot() own7.apply(look(A .. "Mkiv_001")) eq(own7.mixedHelmet(), nil)
    own7.restore(opened) eq(own7.mixedHelmet(), cat7.item(A .. "Ship_003"))
end

-- Back: exactly what was worn, "nothing chosen" included, one save, and
-- nothing touched when nothing changed.
local g4, own4 = make(native)
g4.wear(A .. "Mkiv_001")
local before = own4.snapshot()
eq(before.skins[F.ARMOR], A .. "Mkiv_001") eq(before.skins[R:sub(1, -2)], false)
eq(own4.restore(before), false) eq(#g4.sets, 0) eq(g4.saves, 0)
own4.apply(look(A .. "Default", nil, { [R:sub(1, -2)] = R .. "Classic_001" }))
eq(own4.restore(before), true)
eq(g4.wearing(F.ARMOR), A .. "Mkiv_001") eq(g4.wearing(R:sub(1, -2)), nil, "nothing chosen again")
eq(#g4.settings[2].ObjectCustomizationNames, 0) eq(#g4.settings[3].ObjectCustomizationNames, 1) eq(g4.saves, 2)
g4.owned[P .. "Mkiv"] = nil
own4.apply(look(A .. "Default")) own4.restore(before)
eq(g4.wearing(F.ARMOR), A .. "Default", "a piece no longer owned is not put back")

-- The game that does not take a piece is not said to wear it.
do
    local g6, own6 = make(native)
    g6.stuck = true
    result = own6.apply(look(A .. "Mkiv_001", nil, { [R:sub(1, -2)] = R .. "Default" }))
    eq(reasons(result.skipped), "armor:Mkiv_001:failed") eq(result.count, 1, "a default may leave no entry")
end

-- The policy, over the source: one file calls the game's customization
-- functions, and only these.
local allowed = { IsDLCPurchased = true, IsPurchasableEntitlement = true, GetChallengeMasteryRewardHeader = true,
    RequestWaypointEntitlements = true, ShowChallengeMasteryForEntitlement = true, ShowStore = true,
    GetEquippedObjectSkin = true, SetEquippedObjectSkin = true, SaveEquippedSkinSelections = true }
local setters = 0
for _, name in ipairs({ "main", "engine", "catalog", "ownership", "looks", "stage", "wardrobe", "screen", "pages", "hub", "armory_api" }) do
    local f = assert(io.open(F.SCRIPTS .. name .. ".lua", "rb"))
    local source = f:read("*a")
    f:close()
    if name == "ownership" then
        for fn in source:gmatch('ask%("(%w+)"') do ok(allowed[fn], fn) end
        for fn in source:gmatch('call, lib, "(%w+)"') do ok(allowed[fn], fn) end
        for fn in source:gmatch("statics%(%):(%w+)") do ok(allowed[fn], fn) end
        for _ in source:gmatch('"SetEquippedObjectSkin"') do setters = setters + 1 end
    else
        eq(source:find("MeteoriteUIStatics", 1, true), nil, name)
        eq(source:find("EquippedObjectSkin", 1, true), nil, name)
        eq(source:find("AddOrReplaceCustomization", 1, true), nil, name)
    end
end
eq(setters, 1, "one call equips")

do  -- What no table offers, the default under another helmet, and a color.
    local g = F.game() F.tables(g)
    g.extras = { [F.ARMOR] = { default = 127, { variant = "stone_001", name = "Stone", code = 119, chest = "stone_001", helmet = "stone_001" } } }
    g.owned["Blam.CustomizationPackage.Mkiv"] = true g.owned["Blam.CustomizationPackage.Black"] = true
    local put, donor, body, color, under, up = nil, nil, nil, nil, nil, true
    local p = F.parts(g, { set = function(d, b) donor, body = d, b return true end, clear = function() donor, body = nil, nil end,
        ready = function() if up then return true end return false, "the simulation is not loaded yet" end,
        loadout = function(text) put = text return true end, paint = function(c, b) color, under = c, b return up end })
    p.catalog.load()
    local A, o = F.ARMOR .. ".", p.ownership
    local function wear(set, helmet, c) return o.apply({ schema_version = 1, armor = { set = A .. set, helmet = helmet and A .. helmet, color = c } }) end
    F.eq(o.owns(p.catalog.item(A .. "stone_001")), false) F.eq(o.state(p.catalog.item(A .. "stone_001")), "lent")
    F.eq(wear("stone_001").borrowed, 1) F.eq(put, "0:119:-1") F.eq(#g.sets, 0, "never written to the game")
    F.eq(o.worn(F.ARMOR), A .. "stone_001") F.eq(o.getItem(p.catalog.item(A .. "stone_001")), false)
    wear("Default", "Mkiv_001") F.eq(put, "0:127:-1") F.eq(donor, 1) F.eq(body, 127) F.eq(o.mixedHelmet().tag, A .. "Mkiv_001")
    -- After a restart the game says nothing is chosen, which is the default.
    do
        local wearing = g.wearing g.wearing = function() return nil end put, donor = nil, nil
        local again = F.parts(g, { set = function(d, b) donor, body = d, b return true end, clear = function() donor = nil end,
            ready = function() return true end, loadout = function(text) put = text return true end })
        again.catalog.load()
        F.eq(again.ownership.wearSaved({ set = A .. "Default", helmet = A .. "Mkiv_001" }), true)
        F.eq(donor, 1) F.eq(body, 127) F.eq(put, "0:127:-1") F.eq(again.ownership.mixedHelmet().tag, A .. "Mkiv_001")
        g.wearing = wearing
    end
    wear("Mkiv_001", "Default") F.eq(put, "") F.eq(donor, 127) F.eq(body, 1)
    wear("Default") F.eq(put, "") F.eq(donor, nil)
    -- The color goes with the set it is on, and only one with a tint.
    local r = wear("MKV_Black_001", nil, "#ff0000") F.eq(#r.skipped, 0) F.eq(color, 127 << 14) F.eq(under, 4) F.eq(o.color(), "#ff0000") F.ok(p.tinted)
    g.wear(A .. "Mkiv_001") F.eq(o.color(), nil, "another set from the game's own menu") g.wear(A .. "MKV_Black_001")
    r = wear("Mkiv_001", nil, "#ff0000") F.eq(r.skipped[1].reason, "plain") F.eq(r.count, 1) F.eq(color, nil) F.eq(p.tinted, nil)
    F.eq(o.wearColor({ set = A .. "MKV_Black_001", color = "#00ff00" }), false, "that set is not on")
    g.wear(A .. "MKV_Black_001") up = false F.ok(o.wearColor({ set = A .. "MKV_Black_001", color = "#00ff00" })) up, color = true, nil
    o.retry() F.eq(color, 127 << 7, "sent once the simulation is there") color = nil o.retry() F.eq(color, nil, "once")
    F.eq(o.resolve({ schema_version = 1, armor = { set = A .. "MKV_Black_001", color = "#00ff00" } }).color, "#00ff00")
    -- A look whose armor is locked but whose helmet fits: the armor stays on, in its color.
    color = nil wear("MKV_Black_001", nil, "#ff0000")
    r = wear("MKV_Blue_001", "Mkiv_001", "#00ff00") F.eq(r.skipped[1].reason, "locked") F.eq(o.mixedHelmet().tag, A .. "Mkiv_001")
    F.eq(o.color(), "#ff0000") F.eq(color, 127 << 14) F.eq(under, 4)
    -- One weapon skin too many is said, and the color stays chosen.
    do
        local all, rifle = p.catalog.objects, nil
        for _, object in ipairs(all) do if object.tag:find("AssaultRifle", 1, true) then rifle = object end end
        local R = rifle.tag .. "." g.owned["Blam.CustomizationPackage.ArTwenty"] = true
        local function skins(n) p.catalog.objects = { p.catalog.item(A .. "Default") and all[1].tag == F.ARMOR and all[1] or { tag = F.ARMOR } } for _ = 1, n do table.insert(p.catalog.objects, rifle) end
            return o.apply({ schema_version = 1, weapons = { [rifle.tag] = R .. "Twenty_001" } }) end
        r = skins(14) F.eq(#r.skipped, 0, "armor, helmet, 14 skins and a color are 19")
        r = skins(15) F.eq(r.skipped[1].piece, "color") F.eq(r.skipped[1].reason, "room") F.eq(o.color(), "#ff0000")
        p.catalog.objects = all
    end
    -- Without the native half: said, and nothing else is lost.
    local q = F.parts(g) q.catalog.load()
    r = q.ownership.resolve({ schema_version = 1, armor = { set = A .. "MKV_Black_001", color = "#00ff00" } })
    F.eq(r.skipped[1].reason, "update") F.eq(r.color, nil) F.ok(r.set) F.eq(q.ownership.state(q.catalog.item(A .. "stone_001")), "hidden")
end
F.done("armory ownership")
