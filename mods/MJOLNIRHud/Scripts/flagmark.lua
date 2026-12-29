-- MJOLNIR HUD: where the flags are, in Capture the Flag and Assault, and
-- Oddball's ball (FlagMark.ball), which is the same skull actor.
--
-- No Megalo waypoint reaches Unreal (docs/game_modes.md, B4), so as with the
-- hill this draws its own marker. Assault needs one most: its flag changes base,
-- and nothing else says where it went.
--
-- A flag is an actor of the skull's class, so a marker follows it home, dropped
-- or carried. The simulation hands one actor to the next flag when Assault swaps
-- sides, so its team is read from the actor on every update, never kept. Actors
-- are only held to read this moment's place, and each is checked before use: a
-- stored actor crashes once it is freed.
--
-- Assault also says who attacks and when the sides swap, in a line under the
-- score. Its clock lives in the script and no Megalo number reaches Unreal, so
-- this counts its own: a swap is the flag changing team, by capture or by the
-- clock, and a side lasts the variant's time. The host counts from the first
-- flag; a player who joined late has no such start, so theirs begins at the first
-- swap they see.

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local FlagMark = {}

local CLASS_PATH = "/Game/Weapons/Melee/Skull/Blueprints/BP_SkullActor.BP_SkullActor_C"
local CLASS = "BP_SkullActor_C"
local FP_CLASS = "BP_FP_SkullActor_C"
local FP_PATH = "/Game/Weapons/Melee/Skull/Blueprints/BP_FP_SkullActor.BP_FP_SkullActor_C"
local MESH_SYNC = { "/Script/BlamSynchronization.BlamMeshSynchronizationComponentBase",
    "/Script/BlamSynchronization.BlamMeshSynchronizationComponent",
    "/Script/BlamEngine.BlamMeshSynchronizationComponentBase" }

local EVERY = 0.2 -- seconds between updates
local HEIGHT_CM = 120 -- the badge, above the flag's origin
local CARRIED_CM = 220 -- leave the carrier's helmet clear of the distance label
local HAND_CM = 145 -- from a standing unit's origin to the carry attachment
local HELMET_GAP_CM = 145 -- height between the helmet and the badge anchor
local NEAR_CM = 300 -- this close there is nothing to point at, and a carrier stands on it
local PARKED_CM = 1 -- an actor no object uses waits at the origin

--- Red or Blue from a model variant's name (docs/game_modes.md, 2.2): the blue
--- flag's tag is variant `blue`, and the red one is `default`.
function FlagMark.teamOf(variant)
    if type(variant) ~= "string" or variant == "" or variant == "None" then return nil end
    return string.lower(variant) == "blue" and "Blue" or "Red"
end

--- Whether a place is the origin, where an unused actor waits.
function FlagMark.parked(at)
    return math.abs(at.X) < PARKED_CM and math.abs(at.Y) < PARKED_CM and math.abs(at.Z) < PARKED_CM
end

--- "3:42" for seconds left; a part second counts as a whole one.
function FlagMark.clock(seconds)
    local whole = math.max(0, math.ceil(seconds))
    return string.format("%d:%02d", math.floor(whole / 60), whole % 60)
end

--- Assault's line: the player's role against the defending team, and the time
--- to the next swap, either of which can be unknown. Nil when both are.
function FlagMark.sideLine(defender, mine, left)
    local role = mine and (mine == defender and L("hud.flag.defend", "DEFEND") or L("hud.flag.attack", "ATTACK")) or nil
    local clock = left and L("hud.flag.swap", "SIDES SWAP IN {time}", { time = FlagMark.clock(left) }) or nil
    if role and clock then return role .. "  /  " .. clock end
    return role or clock
end

-- Every flag actor since the mod started: the watch outlives a match, and an
-- actor of an old world fails its check and goes.
local actors, watching = {}, false
local watchingFP, fpRevision = false, 0

-- Keep the game's own weapon icon material, tint and layout. Watch the HUD
-- as it is created. Finding all weapon widgets mid-pickup cost 25 ms on CU5.
local recent, watchingHud, hudRevision = {}, false, 0
function FlagMark.watchHud(onHud)
    if watchingHud then return end
    watchingHud = pcall(NotifyOnNewObject, "/Game/UI/Hud/WBP_HUD_Main.WBP_HUD_Main_C",
        function(widget)
            recent[2], recent[1] = recent[1], widget
            hudRevision = hudRevision + 1
            if onHud then onHud(widget) end
        end)
end

local function valid(obj) return obj and obj:IsValid() end
local function resident(path) return (FlagMark.resident or StaticFindObject)(path) end

-- Both HUDs can arrive before the first frame, before their children have
-- owners. Keep each view's last match too, across the other seat's respawns.
local function hudPart(view, pc, name)
    local address = pc:GetAddress()
    local settled = true
    for i = 1, 3 do
        local hud = i == 3 and view.hud or recent[i]
        local part = valid(hud) and hud[name]
        local owner = valid(part) and part:GetOwningPlayer()
        if not valid(owner) then
            -- A new HUD can still be building its children. Keep looking
            -- on the next frame even if the previous HUD is still alive.
            if valid(hud) then settled = false end
        elseif owner:GetAddress() == address then
            view.hud = hud
            return part, settled, address
        end
    end
end

-- CU5 builds the action, key and hold meter before the weapon reaches
-- the cradle. Update just the visible flag prompt. The next interaction
-- repopulates both widgets. Keep the weapon's shared data asset intact.
local function pickupPrompt(view, pc, glyph, key, bomb, controller)
    -- Most frames have no interaction. Poll visibility at the original
    -- frame rate, but only resolve the owning widget on a change. Always
    -- verify its owner again before touching a visible prompt.
    local cached = view.prompt
    if cached and view.hudRevision == hudRevision and (controller or pc:GetAddress()) == view.promptOwner then
        if view.promptReader then
            -- A retired reader returns nil. Only a confirmed hidden
            -- prompt lets us skip finding the current HUD.
            if view.transforms.promptVisible(view.promptReader) == false then return end
        elseif valid(cached) and not view.visible(cached) then
            return
        end
    end
    view.prompt, view.promptReader = nil, nil
    local prompt, settled, address = hudPart(view, pc, "InteractPrompt")
    if not prompt then return end
    local visible = prompt.IsVisible
    if not visible(prompt) then
        if settled then
            view.prompt, view.promptOwner, view.hudRevision, view.visible = prompt, address, hudRevision, visible
            if view.transforms and view.transforms.bindPrompt then
                view.promptReader = view.transforms.bindPrompt(prompt:GetAddress(), address)
            end
        end
        return
    end
    local image = prompt.UpperPromptIcon_Image
    if not valid(image) or not image:IsVisible() then return end
    local material = prompt.PromptIconMaterialInstance
    local current = valid(material) and material:K2_GetTextureParameterValue(key)
    if not valid(current) or not valid(glyph) then return end
    -- The icon identifies the interaction in any base-game language.
    local marked = current:GetAddress() == glyph:GetAddress()
    if marked then
        if not view.promptLabel or view.promptLanguage == L.language then return end
    elseif current:GetFName():ToString() ~= "T_UI_SkullBase" then
        return
    end
    local label = prompt.InteractPromptTextBlock
    if not valid(label) then return end
    -- A language change may relabel only the same, untouched prompt.
    if marked and (view.promptLabel ~= label:GetAddress() or label:GetText():ToString() ~= view.promptText) then return end
    local text = bomb and L("hud.bomb.pickup", "PICK UP BOMB") or L("hud.flag.pickup", "PICK UP FLAG")
    label:SetText(FText(text))
    view.promptLabel, view.promptText, view.promptLanguage = label:GetAddress(), text, L.language
    if not marked then prompt:UpdatePromptIconImage(glyph) end
end

local function weaponIcon(view, glyph, key)
    local changed, skull
    return function(pc)
        if not pc then
            local material, original = changed, skull
            changed, skull = nil, nil
            if valid(material) and valid(original) and valid(glyph) then
                -- CU5 may already have switched to the next weapon.
                local shown = material:K2_GetTextureParameterValue(key)
                if valid(shown) and shown:GetAddress() == glyph:GetAddress() then
                    material:SetTextureParameterValue(key, original)
                end
            end
            return
        end
        local cradle = hudPart(view, pc, "WeaponCradle")
        if not cradle or not valid(glyph) then return end
        local material = cradle.PrimaryWeaponDynamicMaterial
        if not valid(material) then return end
        local current = material:K2_GetTextureParameterValue(key)
        if valid(current) and current:GetFName():ToString() == "T_UI_SkullBase" then
            material:SetTextureParameterValue(key, glyph)
            changed, skull = material, current
        end
    end
end

local function add(actor)
    local ok, name = pcall(function() return actor:GetFullName() end)
    if not ok or type(name) ~= "string" or name:find("Default__", 1, true) then return end
    local address = actor:GetAddress()
    -- The carrier's first-person copy stands at their camera: never a place.
    local fp = name:find(FP_CLASS, 1, true) ~= nil
    if fp then fpRevision = fpRevision + 1 end
    for _, known in ipairs(actors) do
        if known.address == address then
            known.actor, known.fp = actor, fp
            return
        end
    end
    actors[#actors + 1] = { actor = actor, address = address, fp = fp }
end

-- Flags and balls use the same pooled world actor. The HUD's native
-- ancestor watch sees it at creation even across Blueprint reloads.
-- Keep the scan for installs without that watch.
function FlagMark.observe(watch)
    if not watching then watching = watch(CLASS, add) end
end

local function watch()
    if watching then return end
    watching = pcall(NotifyOnNewObject, CLASS_PATH, add)
    if watching then
        for _, actor in ipairs(FindAllOf(CLASS) or {}) do add(actor) end
    end
end

--- The mesh synchronization class, found once and kept: StaticFindObject
--- costs about 1 ms, and this was one a flag (or the ball) every 0.2 s. When no
--- path resolves, it waits before trying the paths again.
local SYNC_RETRY_SECONDS = 5
local meshSync, syncRetryAt = nil, nil
local function syncClass()
    if meshSync and meshSync:IsValid() then return meshSync end
    meshSync = nil
    local t = os.clock()
    if syncRetryAt and t < syncRetryAt then return nil end
    for _, path in ipairs(MESH_SYNC) do
        local class = resident(path)
        if class and class:IsValid() then
            meshSync, syncRetryAt = class, nil
            return class
        end
    end
    syncRetryAt = t + SYNC_RETRY_SECONDS
    return nil
end

--- The model variant `actor` shows now, or nil.
local function variantOf(actor)
    local class = syncClass()
    if not class then return nil end
    for _, found in ipairs(actor:K2_GetComponentsByClass(class) or {}) do
        local c = type(found) == "userdata" and found.get and found:get() or found
        local ok, name = pcall(function() return c:GetVariantName():ToString() end)
        if ok then return name end
    end
    return nil
end

--- The simulation object an actor shows (BlamObjectSynchronizationComponent's
--- BlamObjectIndex) as an unsigned handle, or nil.
local OBJECT_SYNC = "/Script/BlamSynchronization.BlamObjectSynchronizationComponent"
local objectSync
local function objectOf(actor)
    local ok, index = pcall(function()
        if not (objectSync and objectSync:IsValid()) then objectSync = resident(OBJECT_SYNC) end
        return actor:GetComponentByClass(objectSync).BlamObjectIndex
    end)
    if ok and type(index) == "number" and index ~= -1 then return index % 4294967296 end
    return nil
end

--- The high half (salt) advances on allocation and wraps. Compare across
--- slots only for copies of the same objective. CU5 guests can keep both
--- actors hidden, and the older actor can be reused for the live object.
function FlagMark.newer(a, b, sameObjective)
    if not (a and b) or (not sameObjective and a % 65536 ~= b % 65536) then return false end
    local sa, sb = math.floor(a / 65536), math.floor(b / 65536)
    return sa ~= sb and (sa - sb) % 65536 < 32768
end

--- Live world objectives, excluding first-person copies. Assault and
--- Oddball have one objective. CTF has one per team. In all three, a
--- newer object in the same slot always replaces the previous one.
local function skullsNow(single)
    local found = {}
    for i = #actors, 1, -1 do
        local entry = actors[i]
        local actor = entry.actor
        if not actor:IsValid() then
            table.remove(actors, i)
        elseif not entry.fp then
            local at = actor:K2_GetActorLocation()
            if not FlagMark.parked(at) then
                found[#found + 1] = { actor = actor, at = at, object = objectOf(actor),
                    team = FlagMark.teamOf(variantOf(actor)) }
            end
        end
    end
    local out = {}
    for _, skull in ipairs(found) do
        local superseded = false
        for _, other in ipairs(found) do
            local same = single or (skull.team and skull.team == other.team)
            if FlagMark.newer(other.object, skull.object, same) then
                superseded = true
                break
            end
        end
        if not superseded then out[#out + 1] = skull end
    end
    return out
end

local function spot(skull)
    return { x = skull.at.X, y = skull.at.Y, z = skull.at.Z, r = NEAR_CM, actor = skull.actor }
end

local function flagsNow(oneFlag)
    local out = {}
    local chosen
    for _, skull in ipairs(skullsNow(oneFlag)) do
        -- Without usable handles prefer a visible copy. On the host even
        -- the live world actors can be hidden.
        local previous = oneFlag and chosen or out[skull.team]
        if skull.team and (not previous or (previous.actor.bHidden and not skull.actor.bHidden)) then
            if oneFlag then chosen = skull else out[skull.team] = spot(skull) end
        end
    end
    if chosen then out[chosen.team] = spot(chosen) end
    return out
end

-- The attachment tells us who has it even when a guest stops moving
-- the actor. Use the simulation for both distance and per-frame aim.
-- Loose objectives and clients without a roster still follow the actor.
local function locateCarrier(item, carrierByUnit)
    local ok, parent = pcall(function() return item.actor:GetAttachParentActor() end)
    item.carried = ok and parent ~= nil and parent:IsValid()
    if not (item.carried and carrierByUnit) then return end
    local unit = objectOf(parent)
    if not unit then return end
    local at, follow, mine = carrierByUnit(unit)
    if at then
        item.x, item.y, item.z = at.X, at.Y, at.Z
        item.follow, item.mine = follow, mine
    end
end

local function markObjective(Hill, field, pc, item, colour, icon, metres, level, now)
    local height = item.carried and CARRIED_CM or HEIGHT_CM
    if item.follow then height = height + HAND_CM end
    local target = { x = item.x, y = item.y, z = item.z + height,
        helmetGap = item.carried and HELMET_GAP_CM or nil }
    field.mark(pc, target, colour, icon, Hill.Waypoint and Hill.Waypoint.label(metres, level) or "", now)
    field.track(item.follow or item.actor, height)
end

local function watchGrip(grip)
    if grip and not watchingFP then watchingFP = pcall(NotifyOnNewObject, FP_PATH, add) end
end

-- Bind on the first local frame after pickup. The normal HUD update
-- handles late components, movement changes, drops and pooled reuse.
local function onPickup(grip, now, pc)
    if not grip then return end
    -- A notification can precede attachment. Let both seats check their
    -- own pawn once, regardless of which controller draws first.
    local spawned = (grip.fpRevision or 0) ~= fpRevision
    if spawned or grip.pending then
        grip.fpRevision = fpRevision
        grip.tick(now, pc, actors, spawned)
    end
end

--- The shared objective uses one model regardless of the carrier's team.
--- Never guess the target while a local player's team is still unknown.
function FlagMark.goalTeam(neutral, mine, flagTeam)
    if not neutral then return flagTeam end
    if mine ~= "Red" and mine ~= "Blue" then return nil end
    if neutral == "flag" then return mine end
    return mine == "Red" and "Blue" or "Red"
end

--- On a base with two posts lead the carrier to the nearer one.
local function nearestPost(posts, at)
    local best, distance
    for _, post in ipairs(posts or {}) do
        local d = (at.X - post.x)^2 + (at.Y - post.y)^2 + (at.Z - post.z)^2
        if not distance or d < distance then best, distance = post, d end
    end
    return best
end

--- One match's markers. Scripts/hill.lua gives the drawing. Only one-sided
--- Assault has a side clock. Shared objectives use the carrier's team.
function FlagMark.new(Hill, side, grip, carrierByUnit)
    local self = { next = 0, transforms = Hill.transforms }
    local bomb = side and side.neutral == "bomb"
    -- Already resident in the kill feed's palette. Never block on a load.
    local glyph = watchingHud and resident("/Game/MJOLNIR/UI/Icons/T_MJHud_Flag.T_MJHud_Flag")
    local key = valid(glyph) and FName("InputTexture")
    local icon = grip and key and weaponIcon(self, glyph, key)
    local fields = { Red = Hill.field("mjolnir_flag_red"), Blue = Hill.field("mjolnir_flag_blue") }
    local line = fields.Red -- one line, on either field
    watchGrip(grip)

    local function hideMarkers()
        for _, field in pairs(fields) do
            field.track(nil)
            field.unmark()
        end
        line.hideLine()
    end

    function self.hide()
        if grip then grip.stop() end
        if icon then pcall(icon, nil) end
        hideMarkers()
    end

    function self.frame(pc, now, address)
        onPickup(grip, now, pc)
        if key then pcall(pickupPrompt, self, pc, glyph, key, bomb, address) end
        for _, field in pairs(fields) do field.frame(pc, now) end
        if Hill.Waypoint and Hill.Waypoint.spaceFlags then
            Hill.Waypoint.spaceFlags(fields.Red.marker, fields.Blue.marker, now)
        end
    end

    -- Megalo stops on a solo pause. The HUD's normal clock keeps running
    -- while a player is in the host menu, so use world time for this line.
    local kismet
    local function gameSeconds(pc)
        local world = pc:GetWorld()
        if not valid(world) then return nil end
        if not valid(kismet) then kismet = resident("/Script/Engine.Default__KismetSystemLibrary") end
        if valid(kismet) then return kismet:GetGameTimeInSeconds(world) end
    end

    --- Assault's line. Only one flag is out, and its team defends. Between a
    --- flag going and the next being made there is none: keep what was said.
    local function sayRole(now, pc, flags, mine)
        local defender = flags.Red and "Red" or flags.Blue and "Blue" or nil
        local ok, t = pcall(gameSeconds, pc)
        if not ok or type(t) ~= "number" then t = nil end
        if defender and defender ~= self.defender then
            if self.defender or side.host then
                self.worldClock = t ~= nil
                self.swapAt = (t or now) + side.seconds
            end
            self.defender = defender
        end
        if not self.defender then return end
        -- Never subtract a wall clock from a world-time deadline. If the
        -- world is unavailable for a tick, the player's role still shows.
        if self.worldClock then now = t end
        local words = FlagMark.sideLine(self.defender, mine, self.swapAt and now and self.swapAt - now or nil)
        if words then
            line.ensureLine(pc)
            line.say(words)
        else
            line.hideLine()
        end
    end

    --- `mine` is the local player's team, Red or Blue, nil before it is known.
    function self.tick(now, pc, hidden, mine)
        if grip then grip.tick(now, pc, actors) end
        if icon then pcall(icon, grip.carrying and pc or nil) end
        if now < self.next then return end
        self.next = now + EVERY
        if hidden then return hideMarkers() end
        pcall(function()
            watch()
            local pawn = pc.Pawn
            local at = pawn and pawn:IsValid() and pawn:K2_GetActorLocation() or nil
            local flags = flagsNow(side ~= nil)
            if side and side.seconds then sayRole(now, pc, flags, mine) end
            for team, field in pairs(fields) do
                local flag = flags[team]
                local inside, metres, _, level = false, 0, nil, ""
                if flag and at then
                    locateCarrier(flag, carrierByUnit)
                    inside, metres, _, level = Hill.bearing(flag, at, 0)
                end
                local carrying = flag and (flag.mine or (grip and grip.carrying))
                local goalTeam = side and FlagMark.goalTeam(side.neutral, mine, team)
                local goal = carrying and at and goalTeam and side.posts and nearestPost(side.posts[goalTeam], at)
                if goal then
                    local _, distance, _, elevation = Hill.bearing(goal, at, 0)
                    local words = Hill.Waypoint and Hill.Waypoint.label(distance, elevation) or ""
                    field.track(nil)
                    local action = side.neutral == "flag" and L("hud.flag.return", "RETURN {distance}", { distance = words })
                        or L("hud.flag.plant", "PLANT {distance}", { distance = words })
                    local post = { x = goal.x, y = goal.y, z = goal.z + HEIGHT_CM, goal = true }
                    field.mark(pc, post, goalTeam, "Ctf", action, now)
                elseif flag and at and not (inside or flag.mine) then
                    local colour = side and side.neutral and "empty" or team
                    markObjective(Hill, field, pc, flag, colour, "Ctf", metres, level, now)
                else
                    field.track(nil)
                    field.unmark()
                end
            end
        end)
    end

    return self
end

--- Oddball's ball: one marker, on the ball loose (gold) or carried (the
--- carrier's colour: orange), and none on the carrier's own screen, where it
--- is in their hands. Nothing else says where the ball is: the variant's
--- waypoint never reaches Unreal (#352).
function FlagMark.ball(Hill, grip, carrierByUnit)
    local self = { next = 0 }
    local field = Hill.field("mjolnir_ball")
    watchGrip(grip)

    local function hideMarker()
        field.track(nil)
        field.unmark()
    end

    function self.hide()
        if grip then grip.stop() end
        hideMarker()
    end

    function self.frame(pc, now)
        onPickup(grip, now, pc)
        field.frame(pc, now)
    end

    --- The ball now, as { x, y, z, r, actor, carried }, or nil.
    function self.find()
        local skulls = skullsNow(true)
        local ball = skulls[1]
        if not ball then return nil end
        local out = spot(ball)
        locateCarrier(out, carrierByUnit)
        return out
    end

    function self.tick(now, pc, hidden)
        if grip then grip.tick(now, pc, actors) end
        if now < self.next then return end
        self.next = now + EVERY
        if hidden then return hideMarker() end
        pcall(function()
            watch()
            local pawn = pc.Pawn
            local at = pawn and pawn:IsValid() and pawn:K2_GetActorLocation() or nil
            local ball = self.find()
            local inside, metres, _, level = false, 0, nil, ""
            if ball and at then inside, metres, _, level = Hill.bearing(ball, at, 0) end
            if not (ball and at) or inside or ball.mine then return hideMarker() end
            markObjective(Hill, field, pc, ball, ball.carried and "other" or "empty", "Oddball", metres, level, now)
        end)
    end

    return self
end

return FlagMark
