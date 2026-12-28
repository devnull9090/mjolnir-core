-- A stand-in for the parts of the game's own HUD that our matches use, for
-- Lua tests of Scripts/native_medals.lua, native_deaths.lua and map_line.lua:
-- the incident subsystem's switch, the handler component's HandleMedal, the
-- medal row and its names, the "KILLED BY" panel, and the line under the
-- motion tracker. It does what the cooked functions do (docs/firefight_hud.md):
--   * the engine sets the switch again every frame (off in a Megalo match);
--     a medal's event follows its incident's only while it is on;
--   * HandleMedal wants a row that DT_Medals has and the local player's index;
--   * PostMedalMessage adds to the row only while bMedalsVisible is set, and
--     the banner drops a name while it is not visible;
--   * a medal stays 4 s, a name 5 s, at most three names at a time;
--   * a death's report reaches the HUD of the player who died, and the HUD
--     opens its panel only where the mission is scored (`die`);
--   * the panel has a player by the account and anyone else by kind, a second
--     part for whoever did the most damage, if that is half a bar or more and
--     not what the killer did, and goes after 8 s or on OnTimeout, fading;
--   * an empty handle takes IsValid and GetAddress: other calls end the game;
--   * a world that goes takes its HUD and its handler along (`leave`).
--
--   local Game = dofile("tools/tests/fake_game_medals.lua")
--   local game = Game.new({ seat = 1, clock = function() return time end })

local Game = {}

Game.HANDLER = "/Game/Blueprints/BPC_MeteoriteIncidentHandlerComponent.BPC_MeteoriteIncidentHandlerComponent_C"
Game.HUD = "/Game/Blueprints/BP_MeteoriteHUD.BP_MeteoriteHUD_C"
--- What the game calls an attacker who is no player (DT_HudData_UnitTypes).
Game.KINDS = { [1] = "Grunt", [2] = "Jackal", [4] = "Marine", [5] = "Spartan", [15] = "Elite" }
--- The panel's life and its fade (s), and its height with one part and two.
Game.LIFE, Game.FADE, Game.ONE, Game.TWO = 8, 0.25, 202, 398

--- An actor of the class `name`. `seat`: the player in control of it, nil for
--- an AI's or a dead player's.
function Game.body(name, seat)
    local unit = { IsValid = function() return true end, IsControlledByAnyPlayer = function() return seat ~= nil end,
        GetControllingPlayerDatumIndex = function() return seat or -1 end }
    return { IsValid = function() return true end, GetAddress = function(self) return self end,
        GetComponentByClass = function() return unit end,
        GetClass = function() return { GetFName = function() return { ToString = function() return name end } end } end }
end

--- DT_Medals' rows (the hub's copy) and the row each medal incident names
--- (docs/re/medals.md and the Firefight incidents).
local function tables()
    local rows, named = {}, {}
    for line in io.lines("hub/public/firefight/cu5/hud-lookup.csv") do
        local key, art = line:match("^medal,([%w_]+),[^,]*,([%w_]+)")
        if key then rows[key] = art end
    end
    for line in io.lines("docs/re/medals.md") do
        local name, key = line:match("| `([%w_]+)` | `([%w_]+)`")
        if name then named[name] = key end
    end
    for line in io.lines("hub/public/firefight/cu5/incidents.csv") do
        local name, key = line:match("^[^,]+,%d+,([%w_]+),%d+,[^,]*,[^,]*,[^,]*,([%w_]+),[%w_]+,")
        if name then named[name] = key end
    end
    return rows, named
end
Game.ROWS, Game.NAMED = tables()

--- One count for every HUD: two players' objects never share an address.
local addresses = 0

function Game.new(opts)
    -- handles: calls of HandleMedal; awarded: those the game made itself.
    -- keeps: incidents whose medal it keeps back for a better one.
    -- Once the world has gone, asked: checks whether its objects are still
    -- there; late: any other use of them, which can crash the game.
    -- crashes: calls on an empty handle. closed: OnTimeout from the mod.
    -- placed: SetLocationName from the mod. textSize: 1 is the default.
    local g = { seat = opts.seat, handles = 0, awarded = 0, keeps = {}, asked = 0, late = 0, crashes = 0,
        closed = 0, placed = 0, textSize = 1 }
    local clock = opts.clock
    local function valid()
        if g.gone then g.asked = g.asked + 1 end
        return not g.gone
    end
    local function use(fn)
        return function(...)
            if g.gone then g.late = g.late + 1 end
            return fn(...)
        end
    end
    function g.leave() g.gone = true end
    local function part(name, vis)
        addresses = addresses + 1
        local at = 9000 + addresses
        return { name = name, vis = vis, IsValid = valid,
            GetAddress = use(function() return at end),
            GetVisibility = use(function(self) return self.vis end),
            SetVisibility = use(function(self, v) self.vis = v end),
            SetRenderTranslation = use(function(self, v) self.moved = v end) }
    end
    --- An empty handle, as an unset object property gives one.
    local function none()
        return setmetatable({ IsValid = function() return false end, GetAddress = function() return 0 end },
            { __index = function(_, key)
                g.crashes = g.crashes + 1
                error("an empty handle's " .. tostring(key))
            end })
    end
    --- A struct has the fields it has.
    local function struct(fields)
        local function unknown(_, key) error("no such field: " .. tostring(key)) end
        return setmetatable(fields, { __index = unknown, __newindex = unknown })
    end
    local function textBlock(text)
        return { text = text, IsValid = valid, SetText = use(function(self, v) self.text = v end),
            GetText = use(function(self)
                local shown = self.text
                return { ToString = function() return shown end }
            end) }
    end
    --- What is on screen: nothing in a HUD that has its panel no more.
    local panel
    local function up()
        return panel and panel.main == g.main and clock() < panel.ends + Game.FADE and panel or nil
    end
    --- WBP_DeathRecap_Panel, as UpdateDeathInfo fills it from a report.
    local function newPanel(report)
        local function damage(a) return a.BodyDamageInflicted + a.ShieldDamageInflicted end
        local function entry(a)
            local e, state = part("WBP_DeathRecap_Entry", 4), a.DamageOwnerPlayerState
            local kind = Game.KINDS[a.BucketType] or "Not Found"
            e.KilledByNameTextBlock = textBlock(state:IsValid() and state:GetPlayerName():ToString() or kind)
            e.picture = state:IsValid() and "Spartan" or kind
            return e
        end
        local w = part("WBP_DeathRecap_Panel", 4)
        w.main, w.at, w.ends = g.main, clock(), clock() + Game.LIFE
        w.KilledByPanel = entry(report.KilledBy)
        local most, amount = nil, 0
        report.DamagedBy:ForEach(function(_, e)
            if damage(e:get()) > amount then most, amount = e:get(), damage(e:get()) end
        end)
        w.MostDamagePanel = most and entry(most) or part("WBP_DeathRecap_Entry", 1)
        w.MostDamagePanel.KilledByNameTextBlock = w.MostDamagePanel.KilledByNameTextBlock or textBlock("")
        if amount < 0.5 or amount == damage(report.KilledBy) then w.MostDamagePanel.vis = 1 end
        w.OnTimeout = use(function(self)
            g.closed = g.closed + 1
            self.ends = clock()
        end)
        -- Nothing before its first layout; then with the room on both sides.
        w.GetDesiredSize = use(function(self)
            if clock() == self.at then return { X = 0, Y = 0 } end
            return { X = 1153, Y = 400 + (self.MostDamagePanel.vis == 1 and Game.ONE or Game.TWO) * g.textSize }
        end)
        return w
    end
    --- What the player reads on it: the killer, and whoever did the most.
    function g.panel()
        local w = up()
        if not w then return nil end
        return w.KilledByPanel.KilledByNameTextBlock.text,
            w.MostDamagePanel.vis ~= 1 and w.MostDamagePanel.KilledByNameTextBlock.text or nil
    end
    --- The game's report of this player's death, to their HUD and then to the
    --- mod's hook on it (`hooks`, by function path). An attacker: { state,
    --- actor, kind, body, shield }. Always four of them, the rest empty.
    function g.die(hooks, killer, attackers)
        local function attacker(a)
            return struct({ DamageOwnerPlayerState = a.state or none(), DamageOwnerActor = a.actor or none(),
                BucketType = a.kind or 255, BodyDamageInflicted = a.body or 0, ShieldDamageInflicted = a.shield or 0 })
        end
        local list = {}
        for i = 1, 4 do list[i] = attacker((attackers or { killer })[i] or {}) end
        local report = struct({ KilledBy = attacker(killer), DamagedBy = { ForEach = function(_, fn)
            for i, a in ipairs(list) do fn(i, { get = function() return a end }) end
        end } })
        if g.scoring then g.hud:ShowDeathInfoWidget(report) end
        local hook = hooks[Game.HUD .. ":OnUnitAttackerDeathEvent"]
        if hook then hook({ get = function() return g.hud end }, { get = function() return report end }) end
    end
    --- The line under the motion tracker, in the capitals the game gives it.
    function g.place()
        -- Only simulate ASCII casing here. A Windows C locale can uppercase
        -- individual bytes inside UTF-8 letters and the final ellipsis.
        return (g.main.MotionTracker.LocationText.text:gsub("[a-z]", function(c)
            return string.char(c:byte() - 32)
        end))
    end
    --- A HUD as the game makes it: the whole Firefight layer shut, no panel,
    --- and no place named.
    function g.newHud()
        local medals, names = {}, {}
        local function live(list, seconds)
            for i = #list, 1, -1 do if clock() - list[i].at >= seconds then table.remove(list, i) end end
            return list
        end
        local row, banner = part("Medals_Panel", 4), part("Firefight_Banner", 1)
        row.LayoutEntryBox = { GetNumEntries = use(function() return #live(medals, 4) end) }
        row.ClearMedals = function() for i = #medals, 1, -1 do medals[i] = nil end end
        banner.ClearBanners = function() for i = #names, 1, -1 do names[i] = nil end end
        local children = { part("Firefight_MainPanel", 1), row, part("Firefight_LoadoutPrompt", 4), banner,
            part("Firefight_Warmup", 4) }
        local container = part("FirefightAlwaysVisibleContainer", 4)
        container.GetChildrenCount = function() return #children end
        container.GetChildAt = function(_, i) return children[i + 1] end
        local layer = part("FirefightAlwaysVisibleSizeBox", 1)
        layer.GetChildAt = function() return container end
        local main = part("WBP_HUD_Main", 4)
        main.bMedalsVisible = false
        main.Medals_Panel, main.Firefight_Banner, main.FirefightAlwaysVisibleSizeBox = row, banner, layer
        main.DeathRecapHost = part("DeathRecapHost", 4)
        main.DeathRecapHost.GetChildrenCount = use(function() return up() and 1 or 0 end)
        main.MotionTracker = part("WBP_MotionTracker", 4)
        main.MotionTracker.LocationText = textBlock("")
        local location = main.MotionTracker.LocationText
        location.Justification = 2
        function location:GetAddress() return self end
        function location:SetJustification(mode) self.Justification = mode end
        main.MotionTracker.SetLocationName = use(function(self, v)
            g.placed = g.placed + 1
            self.LocationText.text = v
        end)
        g.main, g.children = main, children
        g.hud.HudUserWidgetMain, g.hud.DeathInfoWidget = main, none()
        --- What the player sees: nothing while the layer is shut.
        g.row = function()
            local out = {}
            if layer.vis ~= 4 then return out end
            for _, m in ipairs(live(medals, 4)) do out[#out + 1] = m.row end
            return out
        end
        g.names = function()
            local out = {}
            if layer.vis ~= 4 or banner.vis ~= 4 then return out end
            for _, n in ipairs(live(names, 5)) do out[#out + 1] = n.row end
            return out
        end
        setmetatable(banner, { __index = function(_, key)
            if key == "ActiveBannerQueue" then return live(names, 5) end
        end })
        g.post = function(name)
            if main.bMedalsVisible then medals[#medals + 1] = { row = name, at = clock() } end
            if banner.vis == 4 then
                names[#names + 1] = { row = name, at = clock() }
                if #names > 3 then table.remove(names, 1) end
            end
        end
    end
    -- Its two objects are read from the HUD each time, as in the game.
    local held = { HudUserWidgetMain = true, DeathInfoWidget = true }
    g.hud = setmetatable(part("BP_MeteoriteHUD", 4), {
        __index = function(_, key)
            if g.gone then g.late = g.late + 1 end
            return held[key]
        end,
        __newindex = function(hud, key, v)
            if held[key] ~= nil then held[key] = v else rawset(hud, key, v) end
        end,
    })
    g.hud.bShowHUD = true
    g.hud.ShowDeathInfoWidget = use(function(self, report)
        panel = newPanel(report)
        self.DeathInfoWidget = panel
    end)
    g.newHud()
    g.system = { bMedalIncidentsEnabled = false, IsValid = function() return true end }
    g.handler = { IsValid = valid, HandleMedal = use(function(_, medal)
        g.handles = g.handles + 1
        if g.broken then return end
        if medal.EarningPlayerAbsoluteIndex ~= g.seat or not Game.ROWS[medal.MedalName] then return end
        g.post(medal.MedalName)
    end) }
    g.settings = { bHUDVisible = true, IsValid = function() return true end }
    --- The engine's next frame: on in stock Firefight, off in a Megalo match.
    function g.frame() g.system.bMedalIncidentsEnabled = g.stock == true end
    --- What follows an incident's own event: its medal's, while the switch
    --- is on. `hooks` are the mod's, by function path.
    function g.after(name, cause, hooks)
        local row = Game.NAMED[string.lower(name)]
        if not row or not g.system.bMedalIncidentsEnabled or g.keeps[name] then return end
        local medal = { MedalName = row, EarningPlayerAbsoluteIndex = cause }
        g.awarded = g.awarded + 1
        g.handler:HandleMedal(medal)
        medal.MedalName = { ToString = function() return row end }
        local hook = hooks[Game.HANDLER .. ":OnMedal_Event"]
        if hook then hook(nil, { get = function() return medal end }) end
    end
    --- The objects the mod looks up by path; nil for any other.
    function g.object(path)
        if path == Game.HANDLER then return { handler = true } end
        if path == "/Script/BlamEngine.BlamIncidentSubsystem" then return { subsystem = true } end
        if path:find("Default__SubsystemBlueprintLibrary", 1, true) then
            return { GetGameInstanceSubsystem = function(_, _, class) return class.subsystem and g.system or nil end }
        end
        if path:find("Default__GameUserSettings", 1, true) then
            return { GetGameUserSettings = function() return g.settings end }
        end
        return nil
    end
    return g
end

return Game
