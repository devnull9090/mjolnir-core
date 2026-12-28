-- The victory podium (mods/MJOLNIRHud/Scripts/podium.lua): who stands on it,
-- what is written, when it comes and goes, and who may cut it short, with no
-- game. Run from the repository root.
_G.FName = function(s) return s end
_G.FText = function(s) return s end

local Podium = dofile("mods/MJOLNIRHud/Scripts/podium.lua")
local Scoreboard = dofile("mods/MJOLNIRHud/Scripts/scoreboard.lua")
local Lobby = dofile("mods/MJOLNIRLobby/Scripts/postgame.lua")

local checks = 0
local function eq(got, want, label)
    checks = checks + 1
    if got ~= want then error((label or "value") .. ": " .. tostring(got) .. " ~= " .. tostring(want), 2) end
end

--------------------------------------------------------------------------------
-- Who
--------------------------------------------------------------------------------

local function player(index, name, kills, deaths, more)
    local p = { index = index, name = name, kills = kills, deaths = deaths, assists = 0 }
    for k, v in pairs(more or {}) do p[k] = v end
    return p
end
local function names(list)
    local out = {}
    for i, p in ipairs(list) do out[i] = p.name end
    return table.concat(out, " ")
end
local function byKills(p) return p.kills end

eq(names(Podium.places({ [0] = player(0, "a", 3, 1), [2] = player(2, "b", 9, 4), [5] = player(5, "c", 5, 0),
    [7] = player(7, "d", 1, 0) }, byKills)), "b c a", "the best three, best first")
eq(names(Podium.places({ [0] = player(0, "gone", 30, 1, { left = true }), [1] = player(1, "here", 2, 1) }, byKills)),
    "here", "without those who left")
eq(names(Podium.places({ [0] = player(0, "z", 5, 2), [1] = player(1, "y", 5, 1), [2] = player(2, "x", 5, 2) }, byKills)),
    "y x z", "fewer deaths, then the name")
eq(#Podium.places({}, byKills), 0)

-- The three are the lobby's three, for any scores, ties and all: it reads
-- them from the results this HUD writes.
math.randomseed(20261224)
for _ = 1, 300 do
    local mode = Scoreboard.modes[({ "slayer", "team_slayer", "ctf", "koth" })[math.random(4)]]
    local players, count = {}, math.random(0, 9)
    for i = 0, count - 1 do
        players[i] = player(i, math.random(6) > 1 and string.char(96 + math.random(26)) .. i or nil, math.random(0, 4), math.random(0, 3), {
            captures = math.random(0, 2), objectiveScore = math.random(0, 3), left = math.random(6) == 1 or nil,
            team = math.random(2) == 1 and "Red" or "Blue" })
    end
    local match = { players = players, mode = mode, teams = { [0] = 0, [1] = 0 }, teamKills = {}, startedAt = 0, variant = "x" }
    local read = { players = {} }
    for line in Scoreboard.results(match, 0, 0, "-"):gmatch("[^\n]+") do
        local name, score, kills, deaths = line:match("^player\t([^\t]*)\t([^\t]*)\t([^\t]*)\t([^\t]*)")
        if name then read.players[#read.players + 1] = { name = name, score = score, kills = kills, deaths = deaths } end
    end
    local theirs, ours = Lobby.podium(read), Podium.places(players, function(p) return Scoreboard.score(p, mode) end)
    for place = 1, 3 do
        eq(ours[place] and (ours[place].name or "Player " .. ours[place].index + 1), theirs[place] and theirs[place].name, "place " .. place)
    end
end

--------------------------------------------------------------------------------
-- What is written
--------------------------------------------------------------------------------

local slayer, team = Scoreboard.modes.slayer, Scoreboard.modes.team_slayer
-- An opaque legacy headline cannot drive score order or stage colour.
local red = { kind = "team", value = "Red", legacy = "GANA EL EQUIPO ROJO" }
local blue = { kind = "team", value = "Blue", legacy = "another language" }
local draw = { kind = "draw", legacy = "DRAW" }
local covenant = { kind = "special", value = "covenant", legacy = "THE COVENANT WIN" }
local function won(name)
    return { kind = "player", value = name, legacy = name .. " WINS" }
end
local w = Podium.words(team, "Blood Gulch", blue, { Red = 42, Blue = 50 }, 12)
eq(w.title, "BLUE TEAM VICTORY"); eq(w.side, "Blue"); eq(w.chip, "50 - 42", "the winners' score first")
eq(w.sub, "TEAM SLAYER  •  MATCH COMPLETE"); eq(w.kind, "BLOOD GULCH")
w = Podium.words(team, "Blood Gulch", red, { Red = 50, Blue = 7 }, 12)
eq(w.title, "RED TEAM VICTORY"); eq(w.side, "Red"); eq(w.chip, "50 - 7")
w = Podium.words(team, nil, draw, { Red = 3, Blue = 3 }, 2)
eq(w.title, "DRAW"); eq(w.side, nil); eq(w.chip, "3 - 3"); eq(w.kind, "")
w = Podium.words(slayer, "Hang 'Em High", won("rosa"), {}, 25)
eq(w.title, "ROSA WINS"); eq(w.side, nil); eq(w.chip, "25 KILLS")
eq(Podium.words(slayer, "x", won("BLUE TEAM"), {}, 1).title, "BLUE TEAM WINS", "a player's name is not a team")
eq(Podium.side(slayer, won("BLUE TEAM")), nil); eq(Podium.side(team, red), "Red"); eq(Podium.side(team, draw), nil)
eq(Podium.words(slayer, "x", won("rosa"), {}, 1).chip, "1 KILL")
eq(Podium.words(team, "x", covenant, { Red = 3, Blue = 9 }, 1).chip, "", "neither team's victory")
eq(Podium.tally(player(0, "a", 25, 1), slayer, 25), "25 KILLS   1 DEATH")
eq(Podium.tally(player(0, "a", 7, 1), Scoreboard.modes.ctf, 1), "1 CAPTURE   7 KILLS")
eq(Podium.tally(player(0, "a", 7, 2), { teamOnlyScore = true, stat = "objectiveScore", unit = "points" }, 0), "7 KILLS   2 DEATHS")

local function spanishPodium()
    local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "es-419")
    local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
    env._G = env
    return assert(loadfile("mods/MJOLNIRHud/Scripts/podium.lua", "t", env))()
end

-- Each machine renders the same outcome in its own language.
do
    local es = spanishPodium()
    local words = es.words(team, "Cañón", blue, { Blue = 7, Red = 3 }, 7, "team_slayer")
    eq(words.title, "VICTORIA DEL EQUIPO AZUL")
    eq(words.side, "Blue"); eq(words.chip, "7 - 3")
    eq(words.kind, "CAÑÓN"); eq(words.sub, "ASESINO POR EQUIPOS  •  FIN DE LA PARTIDA")
    eq(es.words(slayer, "x", won("íñigo"), {}, 1, "slayer").title, "GANA ÍÑIGO")
    eq(es.words(team, "x", draw, {}, 0, "team_slayer").title, "EMPATE")
    eq(es.words(team, "x", covenant, {}, 0, "warfare").title, "GANA EL COVENANT")
    eq(es.tally(player(0, "a", 1, 2), slayer, 1), "1 BAJA   2 MUERTES")
    eq(es.tally(player(0, "a", 3, 0), Scoreboard.modes.race, 1), "1 VUELTA   3 BAJAS")
end

-- Keep the shared marker in the legacy format. Even a player name that
-- looks like a team result is still a player, preserved in its own field.
do
    local m = { mode = Scoreboard.modes.ctf, variant = "ctf", title = "Blood Gulch", code = "BGL",
        teams = { [0] = 3, [1] = 1 }, players = {} }
    local function result()
        return Scoreboard.results(m, 0, 123, "a1")
    end
    eq(result():match("^[^\n]+"), "match\tBGL\tctf\tBlood Gulch\tCAPTURE THE FLAG\tRED TEAM WINS\t123\ta1")
    eq(result():match("\noutcome\t([^\n]+)"), "team\tRed")
    m.teams[1] = 3
    eq(result():match("\noutcome\t([^\n]+)"), "draw")
    m.winnerId, m.winnerTitle = "covenant", "THE COVENANT WIN"
    eq(result():match("\noutcome\t([^\n]+)"), "special\tcovenant")
    m.winnerId, m.winnerTitle = nil, nil
    m.mode, m.variant = slayer, "slayer"
    m.players[0] = player(0, "BLUE TEAM", 5, 0, { userId = "b" })
    eq(result():match("\noutcome\t([^\n]+)"), "player\tBLUE TEAM")
    m.players[0].display = "Íñigo\t✪\n"
    local winner = Scoreboard.outcome(m)
    eq(winner.value, "Íñigo\t✪\n"); eq(winner.userId, "b")
    eq(result():match("\noutcome\t([^\n]+)"), "player\tÍñigo ✪ ")
end

-- Between machines.
eq(Podium.encode(4.256, 1, 3), "MJOLNIR|podium|4.26|1|3"); eq(Podium.encode(-1, 0, 1), "MJOLNIR|podium|0.00|0|1")
local left, want, all = Podium.decode("MJOLNIR|podium|4.26|1|3")
eq(left, 4.26); eq(want, 1); eq(all, 3)
eq(Podium.decode("MJOLNIR|podium|skip"), nil); eq(Podium.decode("MJOLNIR|feed|kill,1,2"), nil)

-- The game's own way out of a one-round match begins 8 s after its end.
assert(Podium.LENGTH < Podium.LIMIT and Podium.LIMIT + 0.1 < 8)
assert(Podium.LATEST + Podium.STANDINGS < Podium.LENGTH)

--------------------------------------------------------------------------------
-- From the end of a match to the lobby
--------------------------------------------------------------------------------

local function object(fields)
    local o = fields or {}
    o.live = true
    function o:IsValid() return self.live end
    return o
end

local HUE = { Red = { R = 1, G = 0.32, B = 0.28, A = 1 }, Blue = { R = 0.3, G = 0.65, B = 1, A = 1 } }
--- What a color of the art mostly is.
local function mostly(c)
    assert(c.A == 1 and c.R <= 1 and c.G <= 1 and c.B <= 1)
    if c.R > 2 * c.B and c.G > 2 * c.B then return "gold" end
    return c.R > 2 * c.G and c.R > 2 * c.B and "red" or c.B > 1.5 * c.G and c.B > 2 * c.R and "blue" or "?"
end

--- A widget whose blocks are made as they are asked for, and remember.
--- `lacks`: one this pack does not have, and `unknown` one that even asking
--- for is an error.
local function widget(lacks, unknown)
    local blocks = {}
    local self = object({ blocks = blocks })
    function self:SetVisibility(v) self.visibility = v end
    local function there(b)
        self.haunted = self.haunted or not self.live
        assert(b.live, "a block this pack lacks")
    end
    return setmetatable(self, { __index = function(_, name)
        if blocks[name] == nil and name == "haunted" then return nil end
        assert(name ~= unknown, "no such block")
        local b = blocks[name] or object({ Font = { Size = 20 }, Brush = { ResourceObject = object({ name = "nobody" }) } })
        blocks[name] = b
        if name == lacks then b.live = false end
        function b:SetText(t) self.text = t end
        function b:SetVisibility(v) self.visibility = v end
        function b:SetRenderOpacity(v) there(self) self.opacity = v end
        function b:SetRenderTranslation(v) there(self) self.at = { X = v.X, Y = v.Y } end
        function b:SetColorAndOpacity(v) self.color = v end
        function b:SetBrushFromTexture(v) self.picture = v end
        function b:SetPercent(v) there(self) self.percent = v end
        function b:SetFont(v) self.font = v end
        return b
    end })
end

--- A machine with a match that has just ended, and the clock.
local function machine(options)
    options = options or {}
    local m = { t = 100, down = {}, log = {}, said = {}, told = {}, others = {}, stage = { calls = {}, ready = 3 } }
    local stage = m.stage
    local function call(name) stage.calls[#stage.calls + 1] = name end
    function stage.build(pc, looks, tint) assert(pc == m.pc) stage.looks, stage.tint, stage.steps = looks, tint, 0 call("build") end
    function stage.step()
        stage.steps = stage.steps + 1
        m.t = m.t + (stage.takes or 0)
        if stage.broken then stage.restore() return "failed" end
        return stage.steps >= stage.ready and "ready" or "working"
    end
    function stage.standing() return stage.stands == true end
    function stage.wide() return options.wide == true end
    function stage.cut()
        call("cut")
        eq(stage.dark, 1, "the cut is made in the dark"); eq(m.widget.blocks.Fade.opacity, 1, "and nothing is over it")
        return not stage.blind
    end
    function stage.hold() stage.held = (stage.held or 0) + 1 end
    function stage.frame(pc, dark) stage.viewed, stage.dark = pc, dark end
    function stage.returnHud() call("hud") end
    function stage.restore() call("restore") end
    function stage.forget() call("forget") end
    m.pc = object({ IsInputKeyDown = function(_, key) m.asked = (m.asked or 0) + 1 return m.down[key.KeyName] == true end })
    m.ctx = { get = function() return m.pc end }
    m.match = { variant = options.variant or "team_slayer", title = "Blood Gulch", code = "BGL", mode = options.mode or team,
        host = options.host ~= false, startedAt = 0, teamKills = {}, teams = { [0] = 42, [1] = 50 },
        players = options.players or { [0] = player(0, "rosa", 20, 4, { team = "Blue", display = "Rosa of the Hub", userId = 7 }),
            [1] = player(1, "kai", 12, 9, { team = "Red" }), [2] = player(2, "Bot", 3, 9, { team = "Blue", bot = true }) } }
    m.match.over = { at = m.t, outcome = options.outcome or blue,
        native = options.native and m.t - (options.heardLate or 0) or nil }
    m.hud = true
    m.podium = (options.module or Podium).new({
        stage = stage, available = function() return m.lacking ~= true end,
        create = function() m.created = (m.created or 0) + 1 if m.created > (options.late or 0) then m.widget = widget(options.lacks, options.unknown) return m.widget end end,
        font = function(family) return family end, display = function(s) return s end,
        playerName = Scoreboard.playerName,
        avatar = function(p) return p.userId and object({ name = "picture " .. p.userId }) or nil end,
        look = function(p) if m.unreadable then error("no armor") end return p.index == 0 and { key = "own" } or nil end,
        color = function(t) return HUE[t] end,
        score = function(p) return Scoreboard.score(p, m.match.mode) end,
        outcome = function() return draw end, totals = function() return { Red = 42, Blue = 50 } end,
        controller = function() return m.pc end, guest = function() return m.guest end, hudShown = function() return m.hud end,
        blocked = function() return m.typing == true or m.menu == true end, menu = function() return m.menu == true end, pad = function() return m.pad == true end,
        others = function() return m.others end,
        say = function(s) m.said[#m.said + 1] = s end, tell = function(s) m.told[#m.told + 1] = s end,
        now = function() return m.t end, log = function(s) m.log[#m.log + 1] = s end,
    })
    --- As main.lua: frames at 50 a second, a tick with every fifth, and the
    --- travel when it is due.
    local frames = 0
    function m.run(seconds, each)
        for _ = 1, math.floor(seconds * 50 + 0.5) do
            m.t, frames = m.t + 0.02, frames + 1
            m.podium.view(m.ctx)
            m.podium.frame(m.t)
            -- On a wide screen the overlay's own black ends before the sides.
            if m.podium.busy() and (m.widget and m.widget.blocks.Fade.opacity or 0) > 0 then
                eq(stage.dark > 0.9, true, "the camera is dark first")
            end
            if frames % 5 == 0 then
                m.podium.tick(m.t)
                if m.match.travelAt and m.t >= m.match.travelAt then
                    m.match.travelAt, m.travelled = nil, m.t
                    m.podium.travel()
                end
            end
            if each then each() end
        end
    end
    function m.begin(seconds)
        -- As finishMatch: the final standings' time, which the podium replaces.
        if m.match.host and not options.hold then
            m.match.travelAt = math.min(math.max(m.t + (options.native and 2 or 7), m.match.announcerUntil or 0), Podium.latest(m.match))
        end
        local on = m.podium.begin(m.match)
        if seconds then m.run(seconds) end
        return on
    end
    function m.text(name) local b = m.widget.blocks[name] return b and b.text end
    function m.did() return table.concat(stage.calls, " ") end
    return m
end

do
    local es = spanishPodium()
    local client = machine({ module = es })
    client.pad = true
    client.begin(1.6)
    eq(client.text("Title"), "VICTORIA DEL EQUIPO AZUL")
    eq(client.text("SkipText"), "CONTINUAR")
    eq(client.text("ScoresKey"), "VISTA")
end

-- The host alone, no key pressed.
local m = machine()
eq(m.begin(), true); eq(m.podium.busy(), true); eq(m.podium.up(), false)
eq(mostly(m.stage.tint), mostly(HUE.Blue), "the band is the winners'")
assert(m.stage.tint.R < HUE.Blue.R and m.stage.tint.G < HUE.Blue.G, "and deeper than their words")
eq(#m.stage.looks, 3); eq(m.stage.looks[1].key, "own"); eq(m.stage.looks[2], false, "nobody knows what they wear")
m.run(0.9)
eq(m.did(), "build", "the last moment of the match stays")
eq(m.widget.blocks.Root.opacity, 0); eq(m.widget.blocks.Fade.opacity, 0, "and nothing covers it")
eq(m.stage.viewed, nil, "the view is still the player's")
local seen = {}
local PARTS = { "Brand", "Header", "Plate1", "Plate2", "Plate3", "Footer" }
m.run(0.6, function()
    if not m.podium.up() then return end
    seen[#seen + 1] = m.stage.dark
    if #seen == 2 then
        local blocks = m.widget.blocks
        for _, part in ipairs(PARTS) do eq(blocks[part].opacity, 0, part .. " comes in after the cut") end
        assert(blocks.Brand.at.X < 0 and blocks.Brand.at.Y == 0, "the emblem from the left")
        assert(blocks.Header.at.Y < 0 and blocks.Plate1.at.Y > 0 and blocks.Plate1.at.X == 0, "the rest from above and below")
    end
end)
eq(m.did(), "build cut"); eq(m.podium.up(), true); eq(m.stage.viewed, m.pc)
eq(m.widget.blocks.Root.opacity, 1, "the overlay is on screen")
eq(m.text("Over"), "RETURNING TO THE LOBBY"); eq(m.text("Sub"), "TEAM SLAYER  •  MATCH COMPLETE"); eq(m.widget.blocks.Chip.visibility, 3)
eq(m.text("Tag2"), "12 KILLS   9 DEATHS"); eq(m.widget.blocks.Title.font.FontObject, "NormativePro"); eq(m.widget.blocks.Title.font.Size, 20)
eq(mostly(m.widget.blocks.Line1.color), "blue"); eq(mostly(m.widget.blocks.Line2.color), "red"); eq(mostly(m.widget.blocks.ChipBack.color), "blue")
assert(m.widget.blocks.ChipText.color.SpecifiedColor.G > 0.5, "light words on the chip")
eq(seen[1], 1, "the stage comes out of the black")
for i = 2, #seen do assert(seen[i] <= seen[i - 1], "and nothing flickers") end
assert(#seen > 5 and seen[4] > 0 and seen[4] < 1, "a fade, not a jump")
eq(m.text("Title"), "BLUE TEAM VICTORY"); eq(m.text("ChipText"), "50 - 42"); eq(m.text("BrandKind"), "BLOOD GULCH")
eq(m.text("Name1"), "Rosa of the Hub", "the hub name"); eq(m.text("Name2"), "kai"); eq(m.text("Tag1"), "20 KILLS   4 DEATHS")
eq(m.widget.blocks.Avatar1.picture.name, "picture 7"); eq(m.widget.blocks.Avatar2.picture.name, "nobody", "the pack's own picture")
eq(mostly(m.widget.blocks.PlateArt2.color), "red"); eq(mostly(m.widget.blocks.PlateArt1.color), "blue")
eq(mostly(m.widget.blocks.TitleFrame.color), "blue"); eq(m.widget.blocks.ChipText.color.SpecifiedColor.B, 1)
eq(m.widget.blocks.Votes.visibility, 1, "nobody to wait for"); eq(m.text("SkipText"), "CONTINUE"); eq(m.text("SkipKey"), "ENTER")
eq(m.text("Count"), "5")
m.run(1.2)
eq(m.stage.dark, 0); eq(m.widget.blocks.Fade.opacity, 0)
for _, part in ipairs(PARTS) do
    local b = m.widget.blocks[part]
    eq(b.opacity, 1, part); eq(b.at.X, 0, part); eq(b.at.Y, 0, part)
end
eq(m.text("Count"), "4")
assert(math.abs(m.widget.blocks.CountBar.percent - (100 + Podium.LENGTH - Podium.LEAVE - m.t) / Podium.SHOWN) < 0.03, "the bar goes with it")
m.pad = true m.run(0.1)
eq(m.text("SkipKey"), "A"); eq(m.text("ScoresKey"), "VIEW")
local dark, cover, words, fading
m.run(4.2, function()
    if not m.travelled then dark, cover = m.stage.dark, m.widget.blocks.Fade.opacity end
    if dark > 0 and dark < 1 then
        -- The camera gets it a frame later, and as light, not as the eye has it.
        assert(words < 1 and math.abs(1 - dark - words ^ 2.2) < 1e-6, "the overlay goes with the picture")
        fading = (fading or 0) + 1
    end
    words = m.widget.blocks.Root.opacity
end)
assert(fading > 10, "and not at once")
assert(m.travelled and math.abs(m.travelled - 100 - Podium.LENGTH) < 0.11, "the lobby, on time")
eq(dark, 1, "all black by then"); eq(cover, 1)
eq(m.stage.dark, 1, "and it stays black"); eq(m.widget.blocks.Fade.opacity, 1)
eq(m.did(), "build cut hud", "the game's HUD is handed back under it"); eq(m.podium.up(), true, "the chat stays until the map goes")
assert(m.stage.held > 30, "the stage is looked after all the time")
m.podium.forget()
eq(m.podium.busy(), false); eq(m.did(), "build cut hud forget")
eq(#m.told > 0, true)
-- The next map has a widget of its own.
m.match.over = { outcome = blue } m.begin(1.5)
eq(m.created, 2, "not the widget of the last map"); eq(m.podium.up(), true)
eq(m.podium.begin(m.match, true), false, "one at a time")

-- A widget that is lost before anyone saw it: the next one has it all too.
m = machine() m.begin(0.3)
m.widget.live = false m.run(1.2)
eq(m.created, 2); eq(m.text("Title"), "BLUE TEAM VICTORY"); eq(m.podium.up(), true)

-- The host alone goes on at once, with a fresh press and not before.
m = machine() m.begin(0.5)
m.down.SpaceBar = true
m.run(2.5)
eq(m.travelled, nil, "held since the match: not a press")
m.down.SpaceBar = nil m.run(0.1) m.down.Enter = true m.run(0.1) m.down.Enter = nil
m.run(0.6)
assert(m.travelled and m.travelled < 104.1, "a press is enough")
m = machine() m.begin(1.5)
m.down.Enter = true m.run(0.1) m.down.Enter = nil m.run(1)
eq(m.travelled, nil, "too soon after the cut")
m.typing = true m.down.Enter = true m.run(0.3) m.typing = false m.run(0.6)
eq(m.travelled, nil, "the Enter that sent a chat line"); eq(m.widget.blocks.Root.opacity, 1)
m.down.Enter = nil m.run(0.1) m.menu = true m.run(0.1)
eq(m.widget.blocks.Root.opacity, 0, "nothing lies over the pause menu"); eq(m.stage.dark, 0)
m.down.Enter = true m.run(0.3) m.menu = false m.run(0.6)
eq(m.travelled, nil, "the Enter that closed it"); eq(m.widget.blocks.Root.opacity, 1)
m.podium.forget()
m = machine() m.begin(2.2)
m.asked = 0 m.run(1)
assert(m.asked > 50 and m.asked < 100, "three keys, not at every frame: " .. m.asked)
m.down.SpaceBar = true m.run(0.2)
eq(m.text("SkipText"), "CONTINUE", "there is nobody to wait for") m.run(0.4)
assert(m.travelled and m.travelled < 103.9, "Space too")

-- Two on one screen: either of them, and it counts once.
m = machine() m.guest = object({ IsInputKeyDown = function(_, key) return m.second == key.KeyName end }) m.begin(2.2)
eq(m.widget.blocks.Votes.visibility, 1)
m.second = "Gamepad_FaceButton_Bottom" m.run(0.6)
assert(m.travelled and m.travelled < 102.9, "the second player's press")

-- A host with two guests: all three have to want it.
m = machine() m.others = { 11, 12 } m.begin(2.2)
eq(m.text("Votes"), "0 / 3"); eq(m.widget.blocks.Votes.visibility, 3)
eq(m.told[1]:match("|0|3$"), "|0|3")
eq(#m.told, 3, "as the match ends, and again every second")
assert(m.told[1]:find("|6.65|", 1, true), "what is left, not a time of this machine's clock")
assert(math.abs(Podium.decode(m.told[3]) - Podium.LENGTH + 2) < 0.21, m.told[3])
m.down.Gamepad_FaceButton_Bottom = true m.run(0.2)
eq(m.text("Votes"), "1 / 3"); eq(m.text("SkipText"), "WAITING FOR THE OTHERS")
m.podium.said(12, false) m.podium.said(11, true) m.podium.said(11, true) m.podium.said(11, false) m.podium.said(nil, true)
machine().podium.said(11, true) -- with no podium up it is for nobody
m.run(2)
eq(m.text("Votes"), "2 / 3", "a vote each"); eq(m.told[#m.told]:match("|2|3$"), "|2|3"); eq(m.travelled, nil)
m.others = { 11 } m.run(0.6)
assert(m.travelled, "the one they waited for has left")
eq(Podium.decode(m.told[#m.told]), Podium.LEAVE, "everyone goes black together")
eq(m.widget.blocks.Fade.opacity, 1)
eq(#m.said, 0, "a host asks itself")
local tells = #m.told m.run(2.5)
eq(#m.told, tells, "and has no more to say once it left")

-- One of them has no podium, so nobody waits for that player for long. The
-- other's is up, and they do wait for this one.
m = machine() m.others = { 11, 12 } m.begin(2.2) m.podium.said(11, false)
m.down.Enter = true m.run(0.9)
eq(m.text("Votes"), "1 / 3", "it may still come")
m.run(0.3)
eq(m.text("Votes"), "1 / 2"); eq(m.told[#m.told]:match("|1|2$"), "|1|2", "and the others hear of it")
m.run(1) eq(m.travelled, nil)
m.podium.said(12, false) m.run(0.2)
eq(m.text("Votes"), "1 / 3", "late, but here")
m.podium.said(12, true) m.podium.said(11, true) m.run(0.6)
assert(m.travelled and m.travelled < 105.5, "all of them")
m = machine() m.others = { 12 } m.begin(2.2)
m.down.Enter = true m.run(0.2) eq(m.travelled, nil)
m.run(1.5)
assert(m.travelled and math.abs(m.travelled - 100 - Podium.ABSENT - Podium.LEAVE) < 0.21, "alone with one who has none")

-- A guest: the host's clock, one word to it, and black until the map goes.
m = machine({ host = false }) m.begin()
eq(m.podium.heard("MJOLNIR|podium|11.50|0|2"), true) m.run(2.2)
eq(#m.told, 0)
eq(m.text("Count"), "5", "the host has time, so the count waits"); eq(m.text("Votes"), "0 / 2")
m.down.Enter = true m.run(0.5)
eq(table.concat(m.said, " "), "MJOLNIR|podium|here MJOLNIR|podium|skip", "each of them once")
eq(m.podium.heard("MJOLNIR|podium|0.35|2|2"), true); m.run(0.5)
eq(m.widget.blocks.Fade.opacity, 1); eq(m.stage.dark, 1); eq(m.did(), "build cut hud", "the game's HUD is back, under the black")
m.run(4)
eq(m.did(), "build cut hud restore", "a host that never came"); eq(m.podium.busy(), false)
eq(m.widget.visibility, 1); eq(m.widget.blocks.Fade.opacity, 0)
eq(m.podium.heard("MJOLNIR|podium|1.00|0|1"), true, "taken, with nothing up")

--- A host and a guest, whose messages arrive at once unless `lost()`.
local function pair(options, lost)
    local host, guest = machine(options), machine({ host = false, wide = options and options.wide })
    host.others = { 11 }
    local heard, said = 0, 0
    local function pass()
        while heard < #host.told do
            heard = heard + 1
            if not (lost and lost(host.t)) then guest.podium.heard(host.told[heard]) end
        end
        while said < #guest.said do
            said = said + 1
            host.podium.said(11, guest.said[said] == Podium.SKIP)
        end
    end
    return host, guest, pass, function(seconds)
        for _ = 1, math.floor(seconds * 50 + 0.5) do
            host.run(0.02) pass() guest.run(0.02)
            if host.travelled then return end
        end
    end
end

-- Both count alike, and a guest who presses waits for the host.
local host, guest, pass, both = pair()
host.begin() pass() guest.begin()
both(3)
eq(guest.podium.up(), true); eq(guest.text("Count"), host.text("Count")); eq(guest.text("Votes"), "0 / 2")
guest.down.Enter = true both(0.3) guest.down.Enter = nil
eq(guest.text("Votes"), "1 / 2"); eq(guest.text("SkipText"), "WAITING FOR THE OTHERS"); eq(host.text("Votes"), "1 / 2")
both(10)
eq(guest.stage.dark, 1, "black as the host leaves"); assert(math.abs(host.travelled - 100 - Podium.LENGTH) < 0.11)

-- What the host says again comes a little late: nothing goes back for it.
m = machine({ host = false }) m.begin()
m.podium.heard("MJOLNIR|podium|6.65|0|2")
local last, black = 9, 0
for tick = 1, 345 do
    if tick % 3 == 0 then m.podium.heard(string.format("MJOLNIR|podium|%.2f|0|2", 106.65 - m.t + (tick % 2) * 0.06)) end
    m.run(0.02)
    local count = m.widget and tonumber(m.text("Count"))
    if count then
        assert(count <= last, "the count goes down") last = count
        if m.t > 106.2 then assert(m.stage.dark >= black, "and the picture darker") black = m.stage.dark end
    end
end
eq(last, 1); eq(black, 1)

-- The host's first word reaches a guest before the end of the match does, and
-- is not for the match after it.
m = machine({ host = false })
m.podium.heard("MJOLNIR|podium|6.65|0|2") m.run(0.6) m.begin(2.2)
eq(m.podium.up(), true, "it is remembered"); eq(m.text("Votes"), "0 / 2")
m = machine({ host = false })
m.podium.heard("MJOLNIR|podium|6.65|0|2") m.podium.forget() m.begin(2.2)
eq(m.podium.busy(), false, "that was the last match's")

-- One that hung as the match ended, and missed the first words: right again
-- within a second.
host, guest, pass, both = pair(nil, function(t) return t < 102.5 end)
host.begin() pass() both(2.4) guest.begin()
both(1.6)
eq(guest.podium.up(), true); eq(guest.text("Count"), host.text("Count")); eq(guest.text("Votes"), "0 / 2")
both(10)
eq(guest.stage.dark, 1)

-- A host with an older mod says nothing, and has the standings: here too.
m = machine({ host = false }) m.begin(1.4)
eq(m.podium.busy(), true) m.run(0.4)
eq(m.podium.busy(), false); eq(m.did(), "build restore", "and never went black"); assert(m.log[1]:find("the host has none"))

-- A host without a podium of its own keeps the time for the others, and asks nobody.
for _, native in ipairs({ false, true }) do
    host, guest, pass, both = pair({ native = native })
    host.lacking = true
    eq(host.begin(), false); eq(host.podium.busy(), false, "the final standings"); eq(host.did(), "")
    pass() guest.begin() both(2.5)
    eq(guest.podium.up(), true); eq(guest.widget.blocks.Skip.visibility, 1); eq(guest.widget.blocks.Votes.visibility, 1)
    guest.down.Enter = true both(10)
    assert(math.abs(host.travelled - 100 - Podium.LENGTH) < 0.11, "their whole time"); eq(guest.stage.dark, 1); eq(host.did(), "hud")
    eq(host.stage.held, nil, "there is no stage to look after"); eq(host.stage.viewed, nil)
end
-- Nor does one whose stage fails take it from them.
host, guest, pass, both = pair({ native = true })
host.stage.blind = true
host.begin() pass() guest.begin() both(3)
eq(host.podium.busy(), false); eq(host.podium.up(), false); eq(guest.podium.up(), true); eq(guest.widget.blocks.Skip.visibility, 1)
host.stage.viewed = nil host.down.Enter = true both(0.3)
eq(host.stage.viewed, nil, "nor a camera to keep dark"); eq(guest.text("Votes"), "", "nor a vote to cast")
both(10)
assert(math.abs(host.travelled - 100 - Podium.LENGTH) < 0.11)

-- The announcer finishes first, but not past the game's own way out.
m = machine() m.match.announcerUntil = 109.5 m.begin()
eq(m.match.travelAt, 109.5)
m = machine({ native = true }) m.match.announcerUntil = 109.5 m.begin()
eq(m.match.travelAt, 100 + Podium.LIMIT)
m = machine({ native = true }) m.begin()
eq(m.match.travelAt, 100 + Podium.LENGTH, "longer than the two seconds the standings had")
m = machine({ native = true, heardLate = 1.5 }) m.begin()
eq(m.match.travelAt, 98.5 + Podium.LIMIT, "Warfare waits for its last score before it starts on one")
-- Nor is it later than that when something goes wrong, whatever that is and
-- whenever it does, for a host alone and for one with others.
eq(Podium.latest({}), math.huge, "an end of our own has no such limit"); eq(Podium.latest({ over = { native = 5 } }), 5 + Podium.LIMIT)
for _, others in ipairs({ {}, { 7 } }) do
    for _, late in ipairs({ 0, 1.5 }) do
        local latest = 100 - late + Podium.LIMIT
        for _, wrong in ipairs({ "nothing", "lacking", "broken", "slow", "blind", 1.5, 3, 5, 6, 6.6, 7 }) do
            m = machine({ native = true, heardLate = late }) m.others, m.match.announcerUntil = others, 110.1
            m.lacking, m.stage.broken, m.stage.blind = wrong == "lacking", wrong == "broken", wrong == "blind"
            if wrong == "slow" then m.stage.ready = 1000 end
            if type(wrong) == "number" then m.stage.hold = function() if m.t >= 100 + wrong then error("gone") end end end
            m.begin(9)
            assert(m.travelled and m.travelled < latest + 0.11, wrong .. ": left at " .. tostring(m.travelled))
            assert(m.travelled > latest - 0.01, wrong .. ": the announcer has what time there is, but left at " .. m.travelled)
        end
        m = machine({ native = true, heardLate = late }) m.others = others
        m.stage.hold = function() if m.t >= 105.5 then error("gone") end end
        m.begin(9)
        assert(m.travelled < latest + 0.11, "nor for the standings that come up so late")
    end
end

-- What cannot be shown is the standings, with time to read them.
m = machine() m.stage.broken = true m.begin(0.3)
eq(m.podium.busy(), false); assert(m.log[1]:find("final standings")); eq(m.match.travelAt, 107, "the time they always had")
m = machine({ native = true }) m.stage.broken = true m.begin(0.3)
assert(m.match.travelAt >= 102 and m.match.travelAt < 102.2, "here too")
m = machine({ native = true }) m.stage.ready = 1000 m.begin(3)
assert(m.match.travelAt > 104.5 and m.match.travelAt < 105, "the time it took is made good")
m = machine() m.stage.ready = 1000 m.begin(3)
eq(m.podium.busy(), false, "never ready"); assert(m.match.travelAt >= 100 + Podium.LATEST + Podium.STANDINGS)
m = machine() m.stage.ready, m.stage.stands = 1000, true m.begin(3.2)
eq(m.podium.up(), true, "there, if not all dressed")
m = machine() m.stage.blind = true m.begin(2)
eq(m.podium.busy(), false); eq(m.did(), "build cut restore")
m = machine() m.stage.hold = function() error("gone") end m.begin(2)
eq(m.podium.busy(), false, "an error costs the podium and no more"); eq(m.did(), "build cut restore"); assert(m.log[#m.log]:find("final standings"))
m = machine() m.unreadable = true
eq(m.begin(), false, "one as it starts, too"); eq(m.podium.busy(), false); eq(m.match.travelAt, 107); assert(m.log[#m.log]:find("no armor.*final standings"))
m = machine() m.stage.hold = function() error("gone") end m.stage.restore = m.stage.hold m.begin(10)
eq(m.podium.busy(), false, "even when nothing can be put back"); assert(m.travelled, "and the lobby after it")
m = machine() m.stage.forget = function() error("no controller") end m.begin(2)
m.podium.forget()
eq(m.podium.busy(), false, "nor does it keep the next map from starting"); assert(m.log[#m.log]:find("no controller"))
m = machine() m.stage.returnHud = function() error("gone") end m.begin(10)
assert(m.travelled and math.abs(m.travelled - 100 - Podium.LENGTH) < 0.11, "the host leaves all the same"); assert(m.log[#m.log]:find("gone"))
for _, piece in ipairs({ { 0.001, 3 }, { 0.013, 1 } }) do
    m = machine() m.stage.ready, m.stage.takes = 100, piece[1] m.begin()
    m.podium.tick(m.t)
    eq(m.stage.steps, piece[2], "pieces of " .. piece[1] .. " s in one tick")
end
-- A guest's own trouble costs it the picture and nothing else. It has no time
-- to keep, and its host asks the others alone, unless that podium had been up:
-- then nobody can cut the time short.
for label, trouble in pairs({
    broken = function(x) x.stage.broken = true end, never = function(x) x.stage.ready = 1000 end,
    blind = function(x) x.stage.blind = true end, gone = function(x) x.stage.hold = function() error("gone") end end,
    pack = function(x) x.lacking = true end,
}) do
    host, guest, pass, both = pair() trouble(guest)
    host.begin() pass() guest.begin() both(3.5)
    eq(guest.podium.busy(), false, label); eq(guest.podium.up(), false, label); eq(guest.match.travelAt, nil, label)
    eq(guest.stage.viewed ~= nil and not guest.did():find("restore$"), false, label .. ": the view is the player's")
    eq(host.podium.up(), true, label); eq(host.travelled, nil, label)
    host.down.Enter = true both(1.5)
    eq(host.travelled ~= nil, label ~= "gone", label)
    both(2)
    assert(host.travelled < 100 + Podium.LENGTH + 0.11, label)
end
-- A pack without one of the blocks, and a widget that goes in the middle of it.
for _, pack in ipairs({ { lacks = "CountBar" }, { unknown = "CountBar" }, { unknown = "Tag2" } }) do
    m = machine(pack) m.begin(2.5)
    eq(m.podium.up(), true); eq(m.widget.blocks.Root.opacity, 1); eq(m.text("Count"), "4")
end
m = machine() m.begin(1.8)
m.widget.live = false m.run(1)
eq(m.podium.up(), true, "the picture stays"); eq(m.widget.haunted, false, "and nothing of the widget is touched")
m = machine({ late = 1000 }) m.begin(3)
eq(m.podium.busy(), false, "no widget in this pack")
eq(m.did(), "build restore", "and no picture without words")
m = machine() m.stage.build = function() error("no world") end
eq(m.begin(), false); eq(m.podium.busy(), false); eq(m.did(), "restore")

-- The emblem's panel runs off the screen, unless that is wider than the overlay.
for _, wide in ipairs({ false, true }) do
    m = machine({ wide = wide }) m.begin(0.5)
    eq(m.widget.blocks.BrandPanel.visibility == 1, wide); eq(m.widget.blocks.BrandPanelWide.visibility == 1, not wide)
end

-- Where there is none.
for label, change in pairs({
    forge = function(x) x.match.variant = "forge" end, theater = function(x) x.match.variant = "theater" end,
    leaving = function(x) x.match.leaving = true end,
    pack = function(x) x.lacking = true end, filming = function(x) x.hud = false end,
    nobody = function(x) x.match.players = {} end, controller = function(x) x.pc = nil end,
}) do
    m = machine() change(m)
    eq(m.begin(), false, label); eq(m.did(), "", label); eq(m.match.travelAt, 107, label .. ": the standings' own time")
end

-- hold_match.txt: the match stays, so the podium goes back to it.
m = machine({ hold = true }) m.begin(Podium.LENGTH - 0.2)
eq(m.widget.blocks.Fade.opacity, 0, "nothing to go black for"); eq(m.stage.dark, 0)
m.run(0.4)
eq(m.did(), "build cut restore"); eq(m.podium.busy(), false)

-- The match ends in the middle of a demo: now it is the real one.
m = machine() m.match.over = nil m.podium.begin(m.match, true) m.run(3)
eq(m.text("Title"), "DRAW")
m.match.over = { at = m.t, outcome = red }
eq(m.begin(), true); m.run(2)
eq(m.text("Title"), "RED TEAM VICTORY"); eq(m.did(), "build cut restore build cut"); eq(m.created, 1)
m.run(10)
assert(m.travelled, "and the lobby after it")

-- A demo is this machine's own: it tells nobody, and follows nobody.
m = machine() m.others, m.match.over = { 11 }, nil m.podium.begin(m.match, true) m.run(3)
eq(m.podium.up(), true); eq(#m.told, 0)
m = machine({ host = false }) m.match.over = nil m.podium.begin(m.match, true) m.run(2.5)
m.podium.heard("MJOLNIR|podium|0.10|1|1") m.run(0.4)
eq(m.podium.up(), true); eq(m.widget.blocks.Fade.opacity, 0, "the end has not reached this machine yet")

-- The demo, on any machine, and again with the same widget.
m = machine({ host = false }) m.match.over = nil
eq(m.podium.begin(m.match, true), true); m.run(2.3)
eq(m.text("Title"), "DRAW", "as it stands")
m.down.Enter = true m.run(0.3) m.down.Enter = nil
eq(m.did(), "build cut restore"); eq(#m.said, 0); eq(m.widget.blocks.Avatar1.picture.name, "picture 7")
m.match.players[0].userId = nil m.match.over = { outcome = red }
eq(m.podium.begin(m.match, true), true); m.run(2)
eq(m.podium.up(), true); eq(m.created, 1); eq(m.widget.visibility, 3)
eq(m.widget.blocks.Avatar1.picture.name, "nobody", "not the picture that was there"); eq(mostly(m.widget.blocks.TitleFrame.color), "red")
m.podium.finish() m.match.over = nil
eq(m.podium.begin(m.match, true), true); m.run(1)
eq(mostly(m.widget.blocks.TitleFrame.color), "blue", "nobody's, not the last winners'")

-- One player, one plate.
m = machine({ players = { [0] = player(0, "solo", 1, 0) }, mode = slayer, outcome = won("SOLO") }) m.begin(1.5)
eq(m.widget.blocks.Plate1.visibility, 3); eq(m.widget.blocks.Plate2.visibility, 1); eq(m.widget.blocks.Plate3.visibility, 1)
eq(m.stage.tint, nil); eq(#m.stage.looks, 1); eq(mostly(m.widget.blocks.TitleFrame.color), "gold", "the first place's")

-- Without teams: gold, silver and bronze, and the first one's score.
m = machine({ mode = slayer, outcome = won("ROSA") }) m.begin(1.5)
eq(m.text("ChipText"), "20 KILLS")
local gold, silver, bronze = m.widget.blocks.Line1.color, m.widget.blocks.Line2.color, m.widget.blocks.Line3.color
eq(mostly(gold), "gold"); assert(silver.B > silver.R, "silver"); assert(bronze.R > 2 * bronze.B and bronze.G < gold.G, "bronze")
m = machine({ outcome = covenant }) m.begin(1.5)
eq(m.widget.blocks.Chip.visibility, 1, "no score that says something else")

print("podium: " .. checks .. " checks passed")
