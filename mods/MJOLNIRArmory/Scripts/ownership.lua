-- What the player owns and can wear, and the only calls in this mod that
-- change either (docs/armory.md, "Rules").
--
-- A piece they own is equipped in the game. A reward they have not earned is
-- lent: worn in MJOLNIR matches, through the native half, and never written
-- to the game's settings. What came with an edition is not lent.
--
-- Owned is the game's own answer, asked again for every piece on every
-- change: the body, the helmet and each weapon skin by itself. A piece the
-- customization tables do not hold, or whose package cannot be read, is not
-- available. An error is a no.
local Ownership = {}

local STATICS = "/Script/Meteorite.Default__MeteoriteUIStatics"
local MASTERY_HUB = "/Game/UI/Frontend/Challenges/Widgets/WBP_ChallengeMasteryHub.WBP_ChallengeMasteryHub_C"
local SETTINGS = "MeteoriteGameUserSettings"
-- Rewards from outside the game, which it cannot say anything about itself.
local WAYPOINT = "^Blam%.CustomizationPackage%.WaypointUnlock_"

--- deps: { engine, catalog, helmet, remember, log }. `helmet` holds the
--- native calls { set, clear, ready } that carry a helmet other than the
--- set's; any of them may be missing. set(donor, body) takes both numbers and
--- the donor waits for that body; which sets can be mixed, LevelLoader says. remember(set, helmet) keeps the tags of
--- a mix for the next session, remember() forgets it. helmet.loadout(text) puts
--- on what is lent, and lend(map) keeps it. helmet.paint(color, body) puts a
--- color of the player's own on, as Paint.pack (armor_paint.lua) has it, and
--- tint(set, color) keeps it.
function Ownership.new(deps)
    local self = {}
    local engine, catalog = deps.engine, deps.catalog
    local helmet, log = deps.helmet or {}, deps.log or function() end
    local out = {}   -- UE4SS keeps every out-parameter table it is given

    local function statics() return engine.object(STATICS) end
    local function tag(name) return { TagName = FName(name) } end

    local function call(lib, name, ...) return lib[name](lib, ...) end

    --- Call one of the game's customization functions; nil on any failure.
    local function ask(name, ...)
        local lib = statics()
        if not lib then return nil end
        local ok, answer = pcall(call, lib, name, ...)
        if ok then return answer end
        log(name .. ": " .. tostring(answer))
        return nil
    end

    --- Whether the player owns a catalog item now. An item with no package is
    --- the base game's, which only its table row can say.
    function self.owns(item)
        if type(item) ~= "table" or item.row ~= true or item.extra or type(item.package) ~= "string" then return false end
        local pc = engine.playerController()
        if not pc then return false end
        if item.package == "" or item.package == "None" then return true end
        return ask("IsDLCPurchased", pc, FName(item.package)) == true
    end

    local function earned(item, pc)
        for k in pairs(out) do out[k] = nil end
        return ask("GetChallengeMasteryRewardHeader", pc, FName(item.package), out) == true
    end

    --- Where the game says a piece not owned comes from: "earn" (a challenge
    --- reward), "buy" (an edition or add-on), "locked" (it tells of no way),
    --- or "hidden": nothing the tables hold, or no player to ask for.
    function self.source(item)
        local pc = engine.playerController()
        if not pc or type(item) ~= "table" or item.row ~= true or type(item.package) ~= "string" or item.package == "" then
            return "hidden"
        end
        if earned(item, pc) then return "earn" end
        if ask("IsPurchasableEntitlement", pc, FName(item.package)) == true then return "buy" end
        return "locked"
    end

    -- What the game itself never offers is nobody's: all can wear it.
    local function lends(item, source)
        return helmet.loadout ~= nil and catalog.code(item) ~= nil and catalog.definition(item) ~= nil
            and (item.extra == true or source == "earn" or source == "locked" and item.package:find(WAYPOINT) ~= nil)
    end

    --- "owned", "lent" (for MJOLNIR matches), or its source.
    function self.state(item)
        if self.owns(item) then return "owned" end
        local source = self.source(item)
        return lends(item, source) and "lent" or source
    end

    --- Whether the player can wear it at all.
    function self.wearable(item)
        return self.owns(item) or lends(item, self.source(item))
    end

    --- Ask the service again for what has been earned.
    function self.refresh()
        local pc = engine.playerController()
        if pc then ask("RequestWaypointEntitlements", pc) end
    end

    --- The game's own way to earn or buy an item.
    function self.getItem(item)
        local state = not self.owns(item) and self.source(item)
        if state ~= "earn" and state ~= "buy" then return false end
        local pc = engine.playerController()
        local shown = false
        pcall(function()
            local ksl = engine.object("/Script/Engine.Default__KismetSystemLibrary")
            local class = ksl:Conv_SoftClassPathToSoftClassRef(ksl:MakeSoftClassPath(MASTERY_HUB))
            shown = statics():ShowChallengeMasteryForEntitlement(pc, FName(item.package), class) == true
        end)
        if shown then return true end
        local lib = statics()
        return lib ~= nil and pcall(call, lib, "ShowStore", pc, FName(item.package))
    end

    --- The skin tag an object wears, or nil when none is chosen.
    function self.equipped(object)
        local pc = engine.playerController()
        local answer = pc and ask("GetEquippedObjectSkin", pc, tag(object))
        local ok, name = pcall(function() return answer.TagName:ToString() end)
        if not ok or name == "" or name == "None" then return nil end
        return name
    end

    local lent = {}      -- by object: { item, over }, over the skin tag the game had
    local kept = {}         -- from an earlier session, not to be had yet
    local pending = false   -- the native half has not taken them yet

    --- The skin tag an object wears in MJOLNIR matches. One lent is on while
    --- the game's own choice is still the one it was picked over.
    function self.worn(object)
        local own = self.equipped(object)
        local l = lent[object]
        if l and (own or ""):lower() == (l.over or ""):lower() then return l.item.tag end
        return own
    end

    -- "ready", or "waiting" while the simulation is not loaded; nil when the
    -- native half is missing or does not know this build of the game.
    local function helmetState()
        if not (helmet.set and helmet.clear and helmet.ready) then return nil end
        local ok, yes, why = pcall(helmet.ready)
        if ok and (yes == true or yes == 1) then return "ready" end
        return ok and type(why) == "string" and why:find("not loaded yet", 1, true) and "waiting" or nil
    end

    --- Whether a helmet that is not the set's can be shown to others.
    function self.helmetsReady()
        return helmetState() ~= nil
    end

    local function skip(list, piece, name, reason)
        list[#list + 1] = { piece = piece, tag = name, reason = reason }
    end

    --- What a look comes to for this player: { set, helmet, color, weapons, skipped }
    --- holding catalog items they can wear, which is what apply() equips and a
    --- shared picture shows. A set that is skipped leaves the one now worn.
    --- `preview` keeps what is not theirs: for looking at, never to equip.
    function self.resolve(look, preview)
        local r = { weapons = {}, skipped = {} }
        local function take(name, piece, object)
            local item = catalog.item(name)
            if not item or (object and item.object:lower() ~= object:lower()) then
                skip(r.skipped, piece, name, "unknown")
            elseif not (preview or self.wearable(item)) then
                skip(r.skipped, piece, name, "locked")
            else
                return item
            end
        end
        if look.armor then
            r.set = take(look.armor.set, "armor", catalog.ARMOR)
            if look.armor.helmet then
                local item = take(look.armor.helmet, "helmet", catalog.ARMOR)
                if item and not self.helmetsReady() then
                    skip(r.skipped, "helmet", look.armor.helmet, "update")
                else
                    r.helmet = item
                end
            end
            local under = not r.set and r.helmet ~= nil
            if under then
                local worn = catalog.item(self.worn(catalog.ARMOR)) or catalog.default(catalog.ARMOR)
                r.set = self.wearable(worn) and worn or nil
                if not r.set then r.helmet = nil end
            end
            if r.set and r.helmet == r.set then r.helmet = nil end
            if r.helmet and not catalog.fits(r.set, r.helmet) then
                skip(r.skipped, "helmet", r.helmet.tag, "fixed")
                r.helmet = nil
                if under then r.set = nil end   -- it was there for the helmet
            end
            local color = look.armor.color
            if under and r.set then
                r.color = self.color()  -- the armor stays on as it is
            elseif color and not (r.set and catalog.tinted(r.set)) then
                if r.set then skip(r.skipped, "color", color, "plain") end
            elseif color and not (preview or helmet.paint) then
                skip(r.skipped, "color", color, "update")
            else
                r.color = color
            end
        end
        for object, skin in pairs(look.weapons or {}) do
            local item = take(skin, "weapon", object)
            if item then r.weapons[item.object] = item end
        end
        return r
    end

    -- The one place that equips. Asks again, however the item got here.
    local function equip(item)
        if not self.owns(item) then return false end
        local worn = self.equipped(item.object)
        if worn and worn:lower() == item.tag:lower() then return true end
        local pc, lib = engine.playerController(), statics()
        if not (pc and lib) then return false end
        local ok, err = pcall(call, lib, "SetEquippedObjectSkin", pc, tag(item.tag))
        if not ok then
            log("equip " .. item.tag .. ": " .. tostring(err))
            return false
        end
        -- The game may keep no entry for a default: it has no number.
        worn = self.equipped(item.object)
        if worn then return worn:lower() == item.tag:lower() end
        return item == catalog.default(item.object)
    end

    local mixed, body    -- the helmet this session wears over its set's own
    local unsent, tries  -- the same one, while the simulation has not taken it

    -- Tell the native half all that is lent. While the simulation is not
    -- loaded it takes nothing, and retry() asks again.
    local function sendLent()
        if not helmet.loadout then return end
        -- With no player to ask for, every answer is no: ask again later.
        if next(lent) and not engine.playerController() then pending = true return end
        local list, short = {}, false
        for _, l in pairs(lent) do
            local over = catalog.item(l.over)
            if self.wearable(l.item) then
                list[#list + 1] = string.format("%d:%d:%d", catalog.definition(l.item), catalog.code(l.item),
                    over and catalog.selection(over) or -1)
            else
                short = true
            end
        end
        -- The game sends nothing for a default, and a helmet needs a body.
        if mixed and body and not lent[catalog.ARMOR] and not catalog.selection(body) and catalog.code(body) then
            list[#list + 1] = string.format("%d:%d:-1", catalog.definition(body), catalog.code(body))
        end
        table.sort(list)
        local ok, took = pcall(helmet.loadout, table.concat(list, " "))
        pending = short or #list > 0 and not (ok and took == true)
    end

    -- Lend an item, or with nil take back what is lent for an object.
    local function lend(object, item)
        if not item and not (lent[object] or kept[object]) then return end
        lent[object] = item and { item = item, over = self.equipped(object) } or nil
        kept[object] = nil
        sendLent()
        local keep = {}
        for tag_, l in pairs(kept) do keep[tag_] = l end
        for tag_, l in pairs(lent) do keep[tag_] = { skin = l.item.tag, over = l.over } end
        if deps.lend then pcall(deps.lend, keep) end
    end

    -- Put an item on, in the game or for MJOLNIR matches. Returns whether it
    -- is on, and whether the game has something to save.
    local function putOn(item)
        if self.owns(item) then
            local before = self.equipped(item.object)
            if not equip(item) then return false end
            lend(item.object, nil)
            return true, before ~= self.equipped(item.object)
        end
        if not self.wearable(item) then return false end
        lend(item.object, item)
        return true, false
    end

    --- Wear again what was lent in an earlier session (store.lent). False
    --- while the game does not say yet that it can be, and whether it is the
    --- armor that is waited for.
    function self.wearLent(saved)
        local all = true
        kept = {}
        for object, l in pairs(saved or {}) do
            local item = catalog.item(l.skin)
            if item and item.object == object and not lent[object] then
                if self.wearable(item) then lent[object] = { item = item, over = l.over }
                else kept[object], all = l, false end
            end
        end
        sendLent()      -- with none, the native half forgets what a reload left
        return all, kept[catalog.ARMOR] ~= nil
    end

    -- The two numbers of a mix, asked for again before every send.
    local function send(item, set)
        local donor = self.wearable(item) and catalog.code(item)
        local under = self.wearable(set) and catalog.code(set)
        if not (donor and under) then
            pcall(helmet.clear)
            return false
        end
        local ok, sent = pcall(helmet.set, donor, under)
        return ok and sent ~= false
    end

    local picks = 0     -- helmets chosen, or taken off, by the player
    --- The armor's tag. The game says "Default" for one put on, and nothing
    --- at all from the next session on.
    local function armorWorn()
        local default = catalog.default(catalog.ARMOR)
        return self.worn(catalog.ARMOR) or default and default.tag
    end

    local function wearHelmet(item)
        picks = picks + 1
        local took = true
        unsent = nil
        if item then
            local set = catalog.item(armorWorn())
            if not (self.wearable(item) and set and self.helmetsReady()) then return false end
            if helmetState() == "waiting" then unsent, tries = item, 0
            else took = send(item, set) end
            -- After a refusal the native half carries no helmet at all.
            mixed, body = took and item or nil, set
        else
            if helmet.clear and not pcall(helmet.clear) then return false end
            mixed = nil
        end
        sendLent()
        if deps.remember then
            pcall(deps.remember, mixed and armorWorn(), mixed and mixed.tag)
        end
        return took
    end

    --- Wear the mix of an earlier session again, if its set is still worn
    --- and the helmet still owned. Without one (nil too) the native half
    --- forgets its helmet, which it keeps when the mods are loaded again.
    --- False also while the game does not answer yet for what is owned.
    function self.wearSaved(mix)
        if mixed then return false end
        local worn = mix and armorWorn()
        local item = worn and worn:lower() == mix.set:lower() and catalog.item(mix.helmet)
        if not (item and item.object == catalog.ARMOR and self.wearable(item) and catalog.code(item)) then
            if helmet.clear then pcall(helmet.clear) end
            return false
        end
        mixed, body, unsent, tries = item, catalog.item(worn), item, 0
        sendLent()
        self.retry()
        return true
    end

    local color, coat       -- the player's own color, and the set it is on
    local uncolored = false -- the native half has not taken it yet

    local function sendColor()
        local packed = color and deps.paint.pack(color)
        local under = packed and self.wearable(coat) and catalog.code(coat)
        local ok, took = pcall(helmet.paint, under and packed or nil, under or nil)
        uncolored = packed ~= nil and not (under and ok and took == true)
        return not uncolored
    end

    local function wearColor(hex, set)
        if not (helmet.paint and deps.paint) then return hex == nil end
        color, coat = hex, set
        local took = sendColor()
        if not took and helmetState() ~= "waiting" then color = nil end
        if deps.tint then pcall(deps.tint, color and set.tag, color) end
        return color == hex
    end

    --- Whether a color of the player's own can be shown to others.
    function self.colorsReady() return helmet.paint ~= nil and deps.paint ~= nil and helmetState() ~= nil end

    --- The color of the player's own that is worn, or nil. One put on a set
    --- since taken off in the game's own menu is not.
    function self.color()
        local worn = color and self.worn(catalog.ARMOR)
        return worn and worn:lower() == coat.tag:lower() and color or nil
    end

    --- Wear the color of an earlier session again, if its set is still worn.
    --- False while it cannot be told.
    function self.wearColor(paint)
        if color or not (helmet.paint and deps.paint) then return color ~= nil end
        local worn = paint and self.worn(catalog.ARMOR)
        local item = worn and worn:lower() == paint.set:lower() and catalog.item(worn)
        if item and catalog.tinted(item) and self.wearable(item) then
            color, coat = paint.color, item
        end
        sendColor()
        return color ~= nil
    end

    --- Send a helmet chosen before the simulation was loaded, or before it
    --- was told which helmets there are. Costs nothing with none waiting.
    function self.retry()
        if pending and helmetState() == "ready" then sendLent() end
        if uncolored and helmetState() == "ready" then sendColor() end
        if not unsent or helmetState() ~= "ready" then return end
        if send(unsent, body) then unsent = nil return end
        tries = tries + 1
        if tries >= 60 then mixed, unsent = nil, nil end
    end

    --- The helmet worn over the set's own this session, or nil. One chosen
    --- for a set since taken off in the game's own menu is not worn.
    function self.mixedHelmet()
        local worn = mixed and armorWorn()
        return worn and worn:lower() == body.tag:lower() and mixed or nil
    end

    -- The delegate parameter is left unbound, as the game's own screen does.
    -- Unbound is nil: UE4SS crashes the game on a table without its fields.
    local function save()
        local pc, lib = engine.playerController(), statics()
        if not (pc and lib) then return false end
        local ok, err = pcall(call, lib, "SaveEquippedSkinSelections", pc, nil)
        if not ok then log("save: " .. tostring(err)) end
        return ok
    end

    -- The game sends 19 choices at most, and a color takes three.
    local function room()
        local count = mixed and 1 or 0
        for _, object in ipairs(catalog.objects) do
            local item = catalog.item(self.worn(object.tag))
            if item and (item.extra or catalog.selection(item)) then count = count + 1 end
        end
        return count + 3 <= 19
    end

    --- Put on what the player can wear of a look. Returns what was left out,
    --- how many pieces are on, how many of them for MJOLNIR matches only, and
    --- whether the game took the save of the others.
    function self.apply(look)
        local r = self.resolve(look)
        local count, borrowed, saves = 0, 0, false
        local function put(item)
            local on, changed = putOn(item)
            if not on then return false end
            count, saves = count + 1, saves or changed
            if not self.owns(item) then borrowed = borrowed + 1 end
            return true
        end
        for _, item in pairs(r.weapons) do
            if not put(item) then skip(r.skipped, "weapon", item.tag, "failed") end
        end
        if look.armor and r.set then
            local was = self.worn(catalog.ARMOR)
            if put(r.set) then
                -- A helmet left out is no reason to take off the one worn.
                local keeps = look.armor.helmet and not r.helmet and mixed ~= nil
                    and (was or ""):lower() == r.set.tag:lower()
                if not keeps and not wearHelmet(r.helmet) and r.helmet then
                    skip(r.skipped, "helmet", r.helmet.tag, "failed")
                end
                if r.color and not room() then
                    skip(r.skipped, "color", r.color, "room")
                    r.color = nil
                end
                if not wearColor(r.color, r.set) then skip(r.skipped, "color", r.color, "failed") end
            else
                skip(r.skipped, "armor", r.set.tag, "failed")
            end
        elseif self.color() and not room() then
            -- The color stays chosen, for when a skin comes off again.
            skip(r.skipped, "color", self.color(), "room")
        end
        return { count = count, borrowed = borrowed, skipped = r.skipped,
            saved = count > 0 and (count == borrowed and not saves or save()) }
    end

    --- What every object wears now, "nothing chosen" included.
    function self.snapshot()
        local s = { skins = {}, helmet = self.mixedHelmet(), picks = picks }
        for _, object in ipairs(catalog.objects) do s.skins[object.tag] = self.equipped(object.tag) or false end
        return s
    end

    -- Back to "nothing chosen": the settings object that holds the entry
    -- drops it. Four are loaded, and only one of them has it.
    local function clear(current)
        for _, settings in ipairs(FindAllOf(SETTINGS) or {}) do
            local ok, name = pcall(function() return settings:GetFullName() end)
            if ok and not name:find("Default__", 1, true) then
                local names = settings.ObjectCustomizationNames
                for i = 1, #names do
                    if names[i].TagName:ToString():lower() == current:lower() then
                        settings:AddOrReplaceCustomization(tag(current), tag("None"))
                        return true
                    end
                end
            end
        end
        return false
    end

    --- Put back exactly what a snapshot holds. Touches only what differs,
    --- which is nothing unless a change was made and not kept.
    function self.restore(s)
        local changed = false
        for object, was in pairs(s.skins) do
            local now = self.equipped(object)
            if (now or ""):lower() ~= (was or ""):lower() then
                if was then
                    local item = catalog.item(was)
                    if equip(item) then changed = true end
                else
                    local ok, err = pcall(clear, now)
                    if ok and err then changed = true
                    elseif not ok then log("restore " .. object .. ": " .. tostring(err)) end
                end
            end
        end
        -- An earlier session's helmet may have come back since (wearSaved):
        -- nobody chose it here, so it is not undone.
        if picks ~= s.picks and self.mixedHelmet() ~= s.helmet and wearHelmet(s.helmet) then changed = true end
        if changed then save() end
        return changed
    end

    return self
end

return Ownership
