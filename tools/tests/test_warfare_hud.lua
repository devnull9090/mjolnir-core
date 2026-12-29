-- lua tools/tests/test_warfare_hud.lua
local Warfare = dofile("mods/MJOLNIRHud/Scripts/warfare.lua")
local Board = dofile("mods/MJOLNIRHud/Scripts/scoreboard.lua")
Board.registerModes(dofile("mods/MJOLNIRLevelLoader/Scripts/mode_descriptors.lua"))
local function eq(a, b, what) assert(a == b, (what or "value") .. ": " .. tostring(a) .. " ~= " .. tostring(b)) end
local function sample(tick, phase, red, blue, instance, stage)
    return string.format("warfare-state 3\nreinforcement 60 30\nready 1\nstatus 2\nhost 1\ninstance %s\ntick %d\nsampled_ms %d\nlayout 3\ninsertion_seconds 60\nphase %d\nelapsed_ticks 60\nrate 60\nconnected 2\nscore %d %d\nowner 1 0 2\nglobals %d 60 20571 %d 2 100 0 %d %d 1 0 2\nplayer 0 0 %d 0 -10.500 20.250 100.000 305397761\n",
        instance or "18446744073709551614", tick, 10000 + tick * 16, phase or 2, red or 17, blue or 9,
        phase or 2, (phase or 2) == 1 and 60 or 10, red or 17, blue or 9, stage or 0)
end

local parsed = assert(Warfare.parse(sample(100)))
-- Moving zones: the chosen candidate rides above the packed state.
local moved = Warfare.site(2 + 16 * 20 + 3 * 1024)
eq(moved.candidate, 3); eq(moved.owner, 2); eq(moved.progress, 3)
eq(Warfare.site(1).candidate, 0, "a classic value has candidate 0")
local spots = Warfare.candidates('{"warfare": {"protocol": 20569, "capture_candidates": [[[1, 2, 3], [4, 5, 6]], [], [[7.5, -8, 9e1]]]}}')
eq(#spots[1], 2); eq(#spots[2], 0); eq(spots[3][1].x, 7.5); eq(spots[3][1].z, 90)
eq(#Warfare.candidates("{}")[1], 0, "no candidates on a classic map")
eq(parsed.reinforcement.interval, 60, "wave timing parsed"); eq(parsed.reinforcement.flight, 30)
eq(Warfare.parse(sample(100):gsub("reinforcement 60 30", "reinforcement 30 60")), nil, "a flight longer than its interval")
eq(Warfare.parse(sample(100):gsub("reinforcement 60 30", "reinforcement 60")), nil, "torn wave timing")
local Flight=dofile("mods/MJOLNIRHud/Scripts/warfare_instruments.lua")
local airborneSample=sample(100,1,0,0,"123",4).."flight 0 -3 4 -12 1 -0.53\nclearance 0 82.37\n"
local airborne=assert(Warfare.parse(airborneSample))
local speed,sink,track,height,label=Flight.readout(airborne.flight[0],airborne.clearance[0])
eq(speed,"47","3-D speed from native m/s to km/h"); eq(sink,"12");eq(label,"SINK")
eq(track,"323° NW");eq(height,"82");eq(airborne.flight[0].brake,true);eq(airborne.flight[0].steer,-.53)
eq(select(3,Flight.readout({vx=1,vy=0,vz=0})),"090° E","native X east matches the tactical grid")
eq(select(3,Flight.readout({vx=0,vy=-5,vz=2})),"180° S")
eq(select(3,Flight.readout({vx=0,vy=0,vz=-35})),"—","vertical fall has no horizontal bearing")
eq(select(5,Flight.readout({vx=0,vy=1,vz=3})),"CLIMB")
eq(Flight.readout(nil,nil),"—","missing instrument data is not zero")
for _,row in ipairs({"flight 0 -3 4 -12 1 0\n","flight 1 1e999 2 3 0 0\n",
    "flight 1 2 3 4 3 0\n","flight 1 2 3 4 1 -2\n","clearance 0 50\n","clearance 1 -20\n"}) do
    eq(Warfare.parse(airborneSample..row),nil,"bad or duplicate flight observation")
end
eq(parsed.instance, "18446744073709551614", "uint64 identity kept exact")
eq(parsed.score[1], 17); eq(parsed.players[0].x, -10.5)
eq(assert(Warfare.parse(sample(100) .. "ordinal 0 0\n")).ordinals[0], 0, "optional HS ordinal metadata")
eq(Warfare.parse(sample(100):sub(1, -2)), nil, "partial last line")
eq(Warfare.parse(sample(100):gsub("owner 1 0 2", "owner 2 0 2")), nil, "torn score/owner mirrors")
eq(Warfare.parse(sample(100):gsub("20571", "20570")), nil, "old variant")
-- Match clock and the Covenant's defeat clock (slot 4 from combat on).
eq(Warfare.matchClock(parsed), 10, "combat seconds so far")
eq(Warfare.describe(parsed, 0), "MATCH TIME 0:10")
eq(Warfare.defeatIn(parsed), nil, "teams hold zones: no defeat clock")
local function held(phase, left)
    local text = sample(100, phase):gsub("connected 2", "connected " .. left):gsub("owner 1 0 2", "owner 3 3 3")
    text = text:gsub("(globals %d+ 60 20571 %d+) 2 100 0 (%d+ %d+) 1 0 2", "%1 " .. left .. " 100 0 %2 3 3 3")
    return assert(Warfare.parse(text))
end
local losing = held(2, 42)
eq(Warfare.defeatIn(losing), 42, "seconds left while the Covenant hold all three")
eq(Warfare.describe(losing, 0), "THE COVENANT HOLD EVERY ZONE  /  RETAKE ONE IN 0:42 OR LOSE THE ISLAND")
eq(Warfare.covenantWon(losing), false)
eq(Warfare.defeatIn(held(2, -1)), nil, "rule off")
local lost = held(3, 0)
eq(Warfare.covenantWon(lost), true, "phase 3 at 0 with every zone theirs")
eq(Warfare.describe(lost, 0), "OPERATION FAILED  /  THE COVENANT HOLD EVERY ZONE")
eq(Warfare.covenantWon(held(3, 5)), false, "ended some other way")
local wonMatch = { winnerTitle = "THE COVENANT WIN", mode = { teams = true } }
eq(Board.winner(wonMatch), "THE COVENANT WIN", "a title the scores cannot show")
eq(Warfare.parse(sample(100):gsub("layout 3", "layout 2")), nil, "old map layout")
eq(Warfare.parse(sample(100):gsub("warfare%-state 3", "warfare-state 2")), nil, "old snapshot format")
eq(Warfare.parse(sample(100):gsub("phase 2", "phase 4")), nil, "invalid phase")
eq(Warfare.parse(sample(100) .. "ready 1\n"), nil, "duplicate field")
eq(Warfare.parse(sample(100):gsub("player 0 0 0", "player 16 0 0")), nil, "bounded player index")
eq(Warfare.parse(sample(100):gsub("100.000", "nan", 1)), nil, "invalid position")

local raw, reads, fields = sample(100), 0, {}
local Hill = dofile("mods/MJOLNIRHud/Scripts/hill.lua")
local fakeHill = { parse = Hill.parse, markerSpot = Hill.markerSpot }
fakeHill.field = function(name)
    local field = { name = name, draws = 0 }
    field.hide = function() field.hidden = true end
    field.worldOf = function() return {} end
    field.ensureLine = function() end
    field.say = function(text) field.line = text end
    field.hideLine = function() field.line = nil; field.lineHidden = true end
    field.draw = function(_, _, key, spot) field.draws = field.draws + 1; field.drawn = key; field.spot = spot; field.hidden = false end
    field.paint = function(colour) field.colour = colour end
    field.mark = function(_, _, _, _, text) field.label = text end
    field.frame = function() end
    fields[#fields + 1] = field
    return field
end
local sites = {}
local hud = Warfare.new({ Hill = fakeHill,
    onSite = function(i, owner, previous, site) sites[#sites + 1] = { i, owner, previous, site } end,
    readSnapshot = function() reads = reads + 1; return raw end,
    readLevel = function() return '{"koth_hills":[[-9000,-3000,40,1000],[0,0,40,1000],[9000,3000,40,1000]]}' end,
})
eq(hud.start("PWR"), 3)
local match = { code = "PWR", variant = "warfare", mode = Board.modes.warfare,
    teams = { [0] = 0, [1] = 0 }, players = {
        [0] = { index = 0, team = "Red", kills = 99, deaths = 0, objectiveScore = 999 },
        [1] = { index = 1, team = "Blue", kills = 50, deaths = 0, objectiveScore = 888 },
    } }
local function tick(t, code, hidden) return hud.tick(match, t, {}, hidden, 0, code or "PWR") end
eq(tick(0), false, "disk sample alone never trusted")
eq(match.teams[0], 0)
tick(.25); eq(reads, 1, "500ms file cadence")
tick(.5); eq(hud.snapshot, nil, "identical old file cannot qualify")
raw = sample(130); eq(tick(1), true, "advancing native sample accepted")
eq(match.teams[0], 17); eq(match.teams[1], 9)
eq(Board.totals(match).Red, 17, "kills and player objective incidents cannot inflate control")
eq(Board.score(match.players[0], match.mode), 0, "control is a team score")
eq(Board.summary(match, 0).left, 17)
eq(Board.winner(match), "RED TEAM WINS")
eq(fields[1].colour, "Red"); eq(fields[2].colour, "empty"); eq(fields[3].colour, "Blue")
eq(fields[1].spot.x, -9000, "authored coordinates used unchanged")
eq(fields[1].draws + fields[2].draws + fields[3].draws, 1, "one new zone wall a tick (each spawns and traces its panels)")
eq(fields[2].spot, nil, "the second zone waits a tick")
eq(fields[3].label, "C  /  BLUE")
eq(fields[4].line, "MATCH TIME 0:10   /   M: MAP", "in combat the zone tiles say who holds what; the line keeps the clock")
eq(#sites, 0, "the first accepted combat sample is a baseline, never a capture")
tick(3.5); eq(hud.snapshot, nil, "stopped live tick expires")
eq(fields[1].hidden, true, "expired objective fields hidden")
eq(match.teams[0], 17, "stale data never rewinds accepted scores")
raw = sample(160, 2, 30, 12, "123"); tick(4)
eq(hud.snapshot, nil, "new instance must qualify again")
raw = sample(190, 2, 30, 12, "123"); tick(4.5)
eq(hud.snapshot.instance, "123"); eq(match.teams[0], 30)
raw = sample(220, 3, 500, 400, "123"); tick(5)
eq(Board.totals(match).Blue, 400)
tick(10); eq(hud.snapshot.phase, 3, "verified final score survives stopped postgame ticks")
eq(hud.accept(assert(Warfare.parse(sample(250, 0, 0, 0, "123"))), 10.25), false,
    "engine's pre-travel round reset cannot replace this instance's terminal result")
eq(hud.snapshot.score[1], 500)
eq(Board.winner(match), "RED TEAM WINS")
local result = Board.results(match, 0, 0)
assert(result:find("team\tRed\t500", 1, true))
tick(10.5, "BGL"); eq(hud.snapshot, nil, "world mismatch discards snapshot")
eq(fields[1].hidden, true)
raw = sample(250, 2, 300, 400, "456"); tick(11)
raw = sample(280, 2, 300, 400, "456"); tick(11.5)
eq(match.teams[0], 300)
raw = raw:gsub("ready 1", "ready 0"):gsub("status 2", "status 0")
tick(12); eq(hud.snapshot, nil, "native close immediately invalidates presentation")

for stage, hint in pairs({ [1] = "BOARDING", [2] = "SPACE TO JUMP", [3] = "SPACE TO DEPLOY",
    [4] = "PARACHUTE DEPLOYED", [6] = "DEPLOYMENT UNAVAILABLE", [7] = "EXITING" }) do
    assert(Warfare.describe(assert(Warfare.parse(sample(300, 1, 0, 0, "456", stage))), 0):find(hint, 1, true))
end
-- Packed site state (blam-megalo SiteState): owner, presence and stepped progress.
do
    local function packed(owner, red, blue, progress)
        return owner + 4 * ((red and 1 or 0) + 2 * (blue and 1 or 0)) + 16 * (progress + Warfare.PROGRESS_STEPS + 1)
    end
    local site = Warfare.site(packed(1, true, true, 5))
    eq(site.owner, 1); eq(site.red, true); eq(site.blue, true); eq(site.progress, 5)
    eq(Warfare.site(2).progress, nil, "a plain owner value carries no progress")
    eq(Warfare.site(packed(0, false, true, -16)).progress, -16)
    local function withSites(tick, a, b, c, owners)
        return sample(tick, 2, 30, 12, "777"):gsub("owner 1 0 2", "owner " .. owners)
            :gsub("1 0 2\nplayer", a .. " " .. b .. " " .. c .. "\nplayer")
    end
    local text = withSites(400, packed(1, false, false, 16), packed(0, true, false, 8), packed(2, false, false, -16), "1 0 2")
    local s = assert(Warfare.parse(text))
    eq(s.sites[2].progress, 8); eq(s.sites[2].red, true); eq(s.sites[1].owner, 1)
    eq(Warfare.parse(withSites(400, packed(2, false, false, 16), 0, 2, "1 0 2")), nil, "packed owner must mirror owner line")
    eq(Warfare.parse(withSites(400, 1 + 16 * 55, 0, 2, "1 0 2")), nil, "progress beyond the steps")
    -- A site changing hands between two accepted samples is one feed event.
    sites = {}
    raw = withSites(430, packed(1, false, false, 16), packed(0, true, false, 8), packed(2, false, false, -16), "1 0 2"); tick(20)
    raw = withSites(460, packed(1, false, false, 16), packed(0, true, false, 12), packed(2, false, false, -16), "1 0 2"); tick(20.5)
    eq(#sites, 0, "progress alone is not a capture")
    raw = withSites(490, packed(1, false, false, 16), packed(1, true, false, 16), packed(2, false, false, -16), "1 1 2"); tick(21)
    eq(#sites, 1); eq(sites[1][1], 2); eq(sites[1][2], 1); eq(sites[1][3], 0)
    raw = withSites(520, packed(1, false, false, 16), packed(0, false, true, 0), packed(2, false, false, -16), "1 0 2"); tick(21.5)
    eq(#sites, 2); eq(sites[2][2], 0); eq(sites[2][3], 1); eq(sites[2][4].blue, true, "neutralized with blue standing in it")
    -- The tiles' wording.
    local Zones = dofile("mods/MJOLNIRHud/Scripts/warfare_zones.lua")
    eq(Zones.look(Warfare.site(packed(0, false, false, 0))).state, "NEUTRAL")
    eq(Zones.look(Warfare.site(packed(0, true, false, 6))).state, "CAPTURING")
    eq(Zones.look(Warfare.site(packed(2, true, false, -10))).state, "NEUTRALIZING")
    eq(Zones.look(Warfare.site(packed(1, true, true, 16))).state, "CONTESTED")
    eq(Zones.look(Warfare.site(packed(1, true, false, 16))).state, "RED")
    eq(Zones.look(Warfare.site(packed(2, false, false, -16))).fill, 1)
    eq(Zones.look(Warfare.site(packed(0, true, false, 4))).fill, 0.25)
    eq(Zones.look(Warfare.site(packed(0, false, false, 0)), true).rim.R, 1, "gold rim where the local player stands")
    -- The Covenant (owner 3; the same vectors as warfare.rs and test_warfare.c).
    local held = Warfare.site(3 + 16 * (34 + 16) + 2 * 1024 + 8192)
    eq(held.owner, 3); eq(held.candidate, 2); eq(held.covenant, true); eq(held.covenantProgress, 16); eq(held.progress, 0)
    local taking = Warfare.site(16 * (34 + 3))
    eq(taking.owner, 0); eq(taking.covenant, false); eq(taking.covenantProgress, 3)
    eq(Zones.look(held).state, "COVENANT"); eq(Zones.look(held).fill, 1)
    eq(Zones.look(Warfare.site(16 * (34 + 4) + 8192)).state, "OVERRUN")
    eq(Zones.look(Warfare.site(16 * (34 + 4) + 8192)).fill, 0.25)
    eq(Zones.look(Warfare.site(packed(1, false, false, 8) + 8192)).state, "UNDER ATTACK")
    eq(Zones.look(Warfare.site(packed(1, true, false, 16) + 8192)).state, "CONTESTED", "red and the Covenant both in it")
    eq(Zones.look(Warfare.site(3 + 16 * (34 + 10) + 4)).state, "CLEARING", "red alone on a Covenant site")
    -- A snapshot with a Covenant site parses, and the owner line may say 3.
    local cov = assert(Warfare.parse(withSites(550, packed(1, false, false, 16), 3 + 16 * 50 + 8192, packed(2, false, false, -16), "1 3 2")))
    eq(cov.sites[2].owner, 3); eq(cov.sites[2].covenant, true)
    eq(Warfare.parse(withSites(550, packed(1, false, false, 16), 16 * 60, 2, "1 0 2")), nil, "Covenant progress beyond the steps")
    hud.snapshot, hud.next, hud.seenOwners = nil, 0, nil   -- the poll test below starts its own clock
end
-- Native WF_WAITING (8): respawned at home while the Pelican cannot be boarded.
local waiting = assert(Warfare.parse(sample(100, 2, 0, 0, "9", 8)), "stage 8 parses")
eq(waiting.players[0].stage, 8)
eq(Warfare.describe(waiting, 0), "WAITING FOR YOUR PELICAN  /  IT LEAVES IN 0:50  /  MOVE TO PLAY FROM BASE")
eq(Warfare.parse(sample(100, 2, 0, 0, "9", 9)), nil, "no stage past 8")
print("Warfare HUD: strict parser, freshness/instance/map guards, authoritative totals, capture fields and insertion hints passed")

-- Build and tick the actual runtime-composed panel with a small UMG double.
do
    local created, frames={},{}
    local function new(name)
        local w={IsValid=function() return true end}
        function w:SetText(t) self.value=t end
        function w:SetVisibility(v) self.visibility=v end
        function w:AddChildToCanvas() return new() end
        setmetatable(w,{__index=function() return function() end end})
        if name then created[name]=w end
        return w
    end
    local oldFind,oldConstruct,oldName,oldText=StaticFindObject,StaticConstructObject,FName,FText
    StaticFindObject=function(path)
        if path:find("Default__WidgetBlueprintLibrary",1,true) then
            return {Create=function()
                local w=new();w.WidgetTree={};frames[#frames+1]=w;return w
            end}
        end
        return path
    end
    FName=function(name) return name end;FText=FName
    StaticConstructObject=function(_,_,name) return new(name) end
    local pc={GetAddress=function() return 25 end,
        PlayerCameraManager={IsValid=function() return true end,GetCameraLocation=function() return {X=10,Y=20,Z=30} end}}
    local projection=true
    function pc:GetViewportSize(size) size.SizeX,size.SizeY=1280,720 end
    function pc:ProjectWorldLocationToScreen(world,pixel)
        eq(world.X,-290);eq(world.Y,-380,"Blam north is UE -Y");eq(world.Z,-1170)
        pixel.X,pixel.Y=780,430
        return projection
    end
    local panel=Flight.new()
    assert(panel.update(pc,4,airborne.flight[0],82,"SPACE","SHIFT"))
    eq(created.Speed.value,"47");eq(created.Mode.value,"BRAKING");eq(created.Track.value,"TRK  323° NW")
    eq(frames[1].visibility,3)
    panel.frame(pc,1)
    eq(frames[2].visibility,3,"flight path drawn at visible measured trajectory")
    local camera = pc.PlayerCameraManager
    pc.PlayerCameraManager = nil
    panel.frame(pc,1.05,{camera=function(controller)
        eq(controller,pc)
        return {x=10,y=20,z=30}
    end})
    eq(frames[2].visibility,3,"flight path shares the objective camera")
    pc.PlayerCameraManager = camera
    projection=false;panel.frame(pc,1.1);eq(frames[2].visibility,1)
    panel.update(pc,3,nil,nil,"U","L3")
    eq(created.Mode.value,"FREEFALL");eq(created.Speed.value,"—");eq(created.Control.value,"U  DEPLOY")
    panel.hide();eq(frames[1].visibility,1);eq(#frames,2,"widgets reused throughout drop")
    StaticFindObject,StaticConstructObject,FName,FText=oldFind,oldConstruct,oldName,oldText
end

-- Exercise the actual HUD poll from the installation under test. The merged
-- release once called Markers.tick with only five arguments. Module-level
-- parser and lifecycle checks still passed, but each tick cleared the rig.
do
    local f = assert(io.open("mods/MJOLNIRHud/Scripts/main.lua", "rb"))
    local main = f:read("*a"):gsub("\r\n", "\n")
    f:close()
    local tickSource = assert(main:match("(local function tick%(%)\n.-\nend)\n"))
    local stamp, activeCode = 10, "PWR"
    local world = {}
    local pc = { GetWorld = function() return world end }
    local stop = {}
    local function noop() end
    local dispatch = dofile("mods/MJOLNIRHud/Scripts/markers.lua").new({Hill={}})
    local fixture = {
        code="PWR", variant="warfare", mode={family="warfare"}, teams={[0]=0,[1]=0},
        players={}, warfare=hud,
    }
    local env = setmetatable({
        playerController=function() return pc end, scenarioOf=function() return activeCode end,
        Hitches={poll=noop}, lastWorld=activeCode, Match=fixture,
        hookIncidents=noop, armTagWatch=noop, ensureWidgets=noop, Split={ hush=noop }, ensureFrameHook=noop,
        ScoreStrip={ refreshLanguage=function(t) eq(t, stamp, "language check uses the poll clock") end },
        refreshLocalPlayer=noop, isHostWorld=function() return false end,
        findBipeds=noop, Markers=dispatch, now=function() return stamp end,
        HudHidden=true, LOCAL_PLAYER=0, boardDirty=false, Bots={tick=noop}, SetupBudget={ tick = 0, spent = -1 }, Steps={ mark = noop, reset = noop }, Standings={ tick = noop },
        -- The first roster refresh immediately after objective dispatch marks
        -- the end of this test's portion of the full game-thread poll.
        syncBotNames=function() error(stop) end,
    }, {__index=_G})
    local poll = assert(load(tickSource .. "\nreturn tick", "@staged HUD poll", "t", env))()
    local function pollAt(t, tck, map)
        stamp, activeCode = t, map
        env.lastWorld = map
        fixture.nextBotRoster = 0
        raw = sample(tck, 2, 30, 12, "833444", 4)
        local ok, err = pcall(poll)
        assert(not ok and err == stop, tostring(err))
    end
    pollAt(13, 300, "PWR")
    pollAt(13.5, 330, "PWR")
    eq(fixture.warfare.snapshot and fixture.warfare.snapshot.instance, "833444", "poll forwards actual PWR world")
    eq(fixture.warfare.snapshot.players[0].stage, 4, "presentation receives the gliding rider")
    eq(env.boardDirty, true, "changed native score invalidates the normal scoreboard")
    pollAt(14, 360, "BGL")
    eq(fixture.warfare.snapshot, nil, "poll supplies actual world on travel")
end

local descriptors = dofile("mods/MJOLNIRLevelLoader/Scripts/mode_descriptors.lua")
local Settings = dofile("mods/MJOLNIRLobby/Scripts/settings.lua")
local Variants = dofile("mods/MJOLNIRLevelLoader/Scripts/variant_settings.lua")
Settings.registerModes(descriptors)
Settings.load("respawn=15\nsuicide_penalty=15\ntime_limit=5\nscore.warfare=25\n")
eq(Settings.value(Settings.option("respawn", "warfare")), 5, "persisted Slayer respawn cannot change Warfare")
eq(Settings.text(Settings.option("score", "warfare")), "500")
eq(Settings.text(Settings.option("time_limit", "warfare")), "20 MINUTES OF COMBAT")
eq(Settings.value(Settings.option("respawn", "slayer")), 15, "other modes keep their host settings")
local applied = Variants.forMode({ score = 25, ["score.warfare"] = 10, time_limit = 5,
    respawn_seconds = 15, suicide_seconds = 15, betrayal_seconds = 15, lives = 1, team_lives = 1, respawn_growth = 3 },
    "warfare", descriptors.warfare)
eq(applied.score, nil, "generated variant and native script retain the same score threshold")
eq(applied.time_limit, 0); eq(applied.respawn_seconds, 5); eq(applied.suicide_seconds, 0)
eq(applied.betrayal_seconds, 0); eq(applied.lives, 0); eq(applied.team_lives, 0); eq(applied.respawn_growth, 0)
eq(applied.team_scoring, nil, "no team scoring transformation")
print("Warfare settings: descriptor options and structural rules survive incompatible persisted settings")

-- Remote parachute relay, host-to-client cosmetic stage broadcast, and fallback sink-rate inference.
do
    local announced, stagesSent, seenRemote = {}, {}, {}
    local rawSnap
    local canopySpy = {
        new = function()
            return {
                tick = function(_, s, _, _, rc)
                    if s and rc and rc[1] then seenRemote[#seenRemote + 1] = rc[1].heard and "heard" or "inferred" end
                end,
                hide = function() end,
            }
        end,
    }
    local w = Warfare.new({
        Hill = { parse = function() return {{x=0,y=0,z=0},{x=1,y=0,z=0},{x=2,y=0,z=0}} end,
                 field = function() return { hide = function() end } end },
        readLevel = function() return "" end,
        readSnapshot = function() return rawSnap end,
        bipedAt = function() end,
        Canopy = canopySpy,
        onCanopy = function(idx) announced[#announced + 1] = idx end,
        onStage = function(idx, st) stagesSent[#stagesSent + 1] = idx .. ":" .. st end,
    })
    w.start("PWR")
    local function mk(tick, ms, p0stage, p1stage, p1z)
        return table.concat({
            "warfare-state 3", "ready 1", "status 2", "host 1", "instance 77",
            "tick " .. tick, "sampled_ms " .. ms, "layout 3", "insertion_seconds 60",
            "phase 1", "elapsed_ticks 100", "rate 60", "connected 2", "score 0 0", "owner 0 0 0",
            "globals 1 100 20571 60 2 0 0 0 0 0 0 0",
            "player 0 0 " .. p0stage .. " 0 0 0 400 101",
            "player 1 1 " .. p1stage .. " -1 10 0 " .. p1z .. " 202",
        }, "\n") .. "\n"
    end
    local match = { code = "PWR", variant = "warfare", teams = { [0] = 0, [1] = 0 }, players = {} }
    local function step(t, tick, ms, p0s, p1s, p1z)
        rawSnap = mk(tick, ms, p0s, p1s, p1z)
        w.tick(match, t, {}, true, 0, "PWR")
    end
    step(1.0, 60, 1000, 3, 3, 500)
    step(1.6, 96, 1600, 4, 3, 480)
    eq(#announced, 1, "local canopy deploy announces once")
    eq(announced[1], 0)
    eq(stagesSent[1], "0:4", "host broadcasts own canopy stage to clients")
    eq(stagesSent[2], "1:3", "host broadcasts remote falling stage to clients")
    step(2.2, 132, 2200, 4, 3, 455)
    eq(#announced, 1, "does not re-announce same descent")
    w.remoteCanopy(1)
    step(2.8, 168, 2800, 4, 3, 445)
    eq(seenRemote[#seenRemote], "heard", "relayed remote canopy reaches canopy renderer immediately")
    eq(stagesSent[#stagesSent], "1:4", "host broadcasts remote canopy open to other clients")
    -- Landing clears remote canopy; a second descent without relay infers canopy from slow sink past 2.2 s.
    step(3.4, 204, 3400, 5, 5, 40)
    seenRemote = {}
    step(4.0, 240, 4000, 0, 3, 500)
    step(4.6, 276, 4600, 0, 3, 490)
    step(5.2, 312, 5200, 0, 3, 470) -- freefall: 33 m/s
    step(5.8, 348, 5800, 0, 3, 445) -- freefall: 42 m/s
    eq(#seenRemote, 0, "fast freefall must not trigger canopy inference")
    step(6.4, 384, 6400, 0, 3, 435) -- slow #1 (16.7 m/s, 2.4 s in)
    eq(#seenRemote, 0, "needs two consecutive slow samples")
    step(7.0, 420, 7000, 0, 3, 425) -- slow #2 (16.7 m/s, 3.0 s in)
    eq(seenRemote[#seenRemote], "inferred", "sustained slow sink infers open canopy for un-updated peers")
    -- Client retains host-replicated stage even though native remote stage stays 0.
    local clientSeen = nil
    local cw = Warfare.new({
        Hill = { parse = function() return {{x=0,y=0,z=0},{x=1,y=0,z=0},{x=2,y=0,z=0}} end,
                 field = function() return { hide = function() end } end },
        readLevel = function() return "" end,
        readSnapshot = function() return rawSnap end,
        bipedAt = function() end,
        Canopy = { new = function() return { tick = function(_, s, _, _, rc)
            if s and rc and rc[0] then clientSeen = rc[0].stage end
        end, hide = function() end } end },
    })
    cw.start("PWR")
    local function mkClient(tick, ms, p0unit)
        return table.concat({
            "warfare-state 3", "ready 1", "status 2", "host 0", "instance 88",
            "tick " .. tick, "sampled_ms " .. ms, "layout 3", "insertion_seconds 60",
            "phase 1", "elapsed_ticks 100", "rate 60", "connected 2", "score 0 0", "owner 0 0 0",
            "globals 1 100 20571 60 2 0 0 0 0 0 0 0",
            "player 0 0 0 -1 0 0 400 " .. p0unit,
            "player 1 1 2 0 10 0 400 202",
        }, "\n") .. "\n"
    end
    rawSnap = mkClient(60, 1000, 101); cw.tick(match, 1.0, {}, true, 1, "PWR")
    rawSnap = mkClient(96, 1600, 101); cw.tick(match, 1.6, {}, true, 1, "PWR")
    cw.remoteStage(0, 4)
    rawSnap = mkClient(132, 2200, 101); cw.tick(match, 2.2, {}, true, 1, "PWR")
    eq(clientSeen, 4, "client keeps host-replicated canopy stage despite native stage 0")
    clientSeen = nil
    rawSnap = mkClient(168, 2800, 999); cw.tick(match, 2.8, {}, true, 1, "PWR")
    eq(clientSeen, nil, "client clears replicated stage when remote unit respawns")
    print("Warfare remote canopy: local announcement, host stage broadcast, client retention and sink-rate fallback passed")
end
