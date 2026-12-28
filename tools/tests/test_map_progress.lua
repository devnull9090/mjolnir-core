-- The map transfer shown on a lobby button, from launcher bytes through
-- the optional fireteam snapshot to the UMG layers. No live map needed.
local root = "mods/MJOLNIRLobby/Scripts/"
local P = dofile(root .. "map_progress.lua")
local Names = dofile(root .. "team_picker.lua")
local checks = 0
local function eq(got, want, label)
    checks = checks + 1
    assert(got == want, ("%s: expected %s, got %s"):format(label or "value", tostring(want), tostring(got)))
end

-- Exercise install, poll and current with the launcher file and clock in memory.
local now, progress, poll = 100, nil, nil
local env = setmetatable({
    os = { clock = function() return now end, time = function() return now end, remove = function() end },
    io = { open = function(path)
        assert(path == "map_install_progress.json")
        if progress then return { read = function() return progress end, close = function() end } end
    end },
    package = { loadlib = function() return function() end end },
    ExecuteInGameThreadWithDelay = function(_, fn) poll = fn end,
}, { __index = _G })
local Live = assert(loadfile(root .. "maplive.lua", "t", env))()
Live.init({
    Json = dofile(root .. "json.lua"), nativeDir = "", log = function() end,
    Games = {
        put = function() return "test" end, claim = function() return "test" end,
        reply = function() return "ok" end,
        call = function(_, _, _, done)
            done(200, { maps = { { code = "BGL", release = { id = "abc", file_size = 1000 } } } })
        end,
    },
})
Live.refresh()
local latest
local function hear(event) latest = event end
local function sample(seconds, bytes, total)
    now = now + seconds
    progress = ('{"stage":"download","received":%d,"total":%s}'):format(bytes, total or "null")
    poll()
    eq(Live.current().event, latest, "last event survives a hidden download dialog")
    return latest
end
eq(Live.install("BGL", hear, "abc"), true)
eq(latest.stage, "start")
eq(sample(0, 0, 0).percent, 0, "empty progress with listing size")
eq(sample(1, 100).eta, nil, "warming up")
eq(sample(1, 200).percent, 20)
eq(latest.eta, 8, "two one-second samples")
eq(sample(1, 400).eta, 5, "smooth a burst")
eq(sample(5, 500).eta, nil, "stall forgets rate")
eq(sample(2, 700).eta, 3, "resume")
eq(sample(1, 10).eta, nil, "retry")
eq(sample(2, 210).eta, 8)
eq(sample(1, 300, 2000).eta, nil, "corrected total")
eq(latest.percent, 15)
eq(sample(2, 2100, 2000).percent, 100)
eq(latest.eta, nil, "no ETA past completion")
local function fail()
    progress = '{"stage":"error","message":"offline"}'
    poll()
    eq(Live.current(), nil, "failure clears the row")
    eq(latest.stage, "error")
end
fail()
eq(Live.install("BGL", hear, "def"), true)
eq(sample(1, 100).percent, nil, "another release's size cannot be used")
eq(latest.eta, nil)
eq(sample(1, 100, 400).percent, 25, "launcher total takes priority")
fail()

local mine, peer = "Local", "Δ, |:% Chair"
local roster = { { name = mine }, { name = peer }, { name = "Guest", guest = true }, { name = "Third" } }
local function report(pct, eta, stage) return P.report("BGL", stage or "download", pct, eta, now) end
local others = { [mine] = report(8, 30), [peer] = report("64", "38"), Guest = report(17),
    Third = report(0), Departed = report(21) }
local current = { code = "PRS", event = { stage = "download", percent = 42.8, eta = 62, at = now } }
local function rows(t, states, job) return P.rows(roster, mine, job, states or others, "BGL", t) end
local r = rows(now, nil, current)
eq(r[mine].pct, 42, "the local install wins over relayed data")
eq(r[mine].code, "PRS", "the host can fetch before choosing a map")
eq(r.Guest, nil, "no download on a second seat")
eq(r.Departed, nil)
eq(rows(now)[mine], nil, "a late echo cannot restart a finished transfer")
eq(P.label(r[peer]), "BGL  /  DOWNLOADING  64%   /   0:38 LEFT")
eq(P.label(r.Third), "BGL  /  DOWNLOADING  0%")
eq(P.remaining(3663), "   /   1:01:03 LEFT")
eq(P.label(report(nil)), "BGL  /  DOWNLOADING", "unknown total")
eq(P.label(report(nil, nil, "start")), "BGL  /  STARTING DOWNLOAD")
eq(report(100, 1).eta, nil)
eq(report(30, 36000).eta, nil)
eq(report(101, 3).pct, nil)
eq(report(-1, 3).eta, nil)
eq(report("?", 3).pct, nil)
eq(report(2, 2, "bogus"), nil)
eq(P.report("|X!", "download", 66, 70, now), nil)
eq(P.encode({}, Names), nil, "idle message has no field 8")
eq(next(P.decode(nil, Names, now)), nil, "older host")
eq(next(P.decode("Bad:ABC:error:1:3,Who:bad:download:1:3", Names, now)), nil)
local wire = P.encode(r, Names)
eq(wire:find("|", 1, true), nil, "no outer message delimiters")
local copy = P.decode(wire, Names, now)
eq(copy[peer].pct, 64, "escaped player name")
eq(copy[peer].eta, 38)
-- A Spanish peer reads the same compact wire report from an English host.
local spanish = { MJOLNIRLocale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "es-419") }
spanish._G = spanish
local Es = assert(loadfile(root .. "map_progress.lua", "t", setmetatable(spanish, { __index = _G })))()
eq(Es.label(Es.decode(wire, Names, now)[peer]), "BGL  /  DESCARGANDO  64%   /   RESTA 0:38")
eq(Es.label(rows(now + 5)[peer]), "BGL  /  EN ESPERA  64%")
eq(Es.encode(r, Names), wire)

-- Only the displayed error changes. The file, version, code, community
-- content and any diagnostics from a newer launcher remain unchanged.
local EsLive = assert(loadfile(root .. "maplive.lua", "t", spanish))()
local oldLauncher = "the MJOLNIR launcher is too old to install maps in game; update it and open it once"
eq(Live.errorText(oldLauncher), oldLauncher)
eq(EsLive.errorText(oldLauncher), "Para instalar mapas desde el juego, actualiza el iniciador de MJOLNIR y ábrelo una vez.")
eq(EsLive.errorText("another map is still installing"), "Aún se está instalando otro mapa.")
eq(EsLive.errorText("The hub has no map A12: HTTP 404"), "El mapa A12 no está en el Hub: HTTP 404")
eq(EsLive.errorText("the engine refused p/Peña%1.pak"), "el motor del juego rechazó p/Peña%1.pak")
eq(EsLive.errorText("future diagnostics {raw}%1"), "future diagnostics {raw}%1")
eq(EsLive.errorText("Level %1 already uses the map code ABC. Uninstall it first."),
    "Level %1 ya usa el código de mapa ABC. Desinstálalo primero.")
local restart = "Quit the game and start it again from the MJOLNIR launcher; the map will be ready."
local installed = "Mi Mapa is installed, but cannot load while the game is running: E_ACCESSDENIED " .. restart
eq(Live.errorText(installed), installed)
eq(EsLive.errorText(installed), "Se instaló Mi Mapa, pero no se puede cargar con el juego abierto: E_ACCESSDENIED " ..
    "Cierra el juego y vuelve a abrirlo desde el iniciador de MJOLNIR para usar el mapa.")
eq(EsLive.errorText("unknown " .. restart), "unknown " .. restart)
eq(EsLive.errorText("Mod ñ 2.0 needs a newer MJOLNIR launcher (it uses mods/2; this is launcher 3.0). " ..
    "Update the launcher, then try again."), "Mod ñ 2.0 requiere un iniciador de MJOLNIR más reciente para usar mods/2. " ..
    "Tienes la versión 3.0. Actualiza el iniciador y vuelve a intentarlo.")
eq(copy.Third.pct, 0)
eq(rows(now + 5)[peer].eta, nil)
eq(P.label(rows(now + 5)[peer]), "BGL  /  WAITING  64%")
local relay = P.decode(P.encode(rows(now + 5), Names), Names, now + 5)
eq(rows(now + 5, relay)[peer].stale, true, "re-broadcast is not fresh progress")
eq(rows(now + 20)[peer], nil, "silent peer expires")
eq(rows(now, { [peer] = P.report("PRS", "download", 50, 3, now) })[peer], nil, "previous map")
for _, stage in ipairs({ "prompt", "ready", "error", "declined" }) do
    eq(rows(now, { [peer] = report(75, 9, stage) })[peer], nil, stage)
end

-- A UOverlaySlot defaults to top/left. A border with no desired width
-- must explicitly fill both axes or only the percentage text is visible.
local id = 0
local W = {}
local function widget()
    id = id + 1
    return setmetatable({ id = id, children = {} }, { __index = W })
end
function W:IsValid() return true end
function W:GetAddress() return self.id end
function W:GetChildAt(n) return self.children[n + 1] end
function W:GetParent() return self.parent end
function W:SetPadding(p) self.pad = p end
function W:SetText(v) self.text = v end
function W:SetBrushColor(v) self.color = v end
function W:SetRenderScale(v) self.scale = v end
function W:SetRenderTransformPivot(v) self.pivot = v end
function W:SetVisibility(v) self.visible = v end
function W:SetHorizontalAlignment(v) self.h = v end
function W:SetVerticalAlignment(v) self.v = v end
function W:AddChildToOverlay(w)
    w.parent, w.slot = self, widget()
    w.slot.h, w.slot.v = 1, 1
    self.children[#self.children + 1] = w
    return w.slot
end
function W:SetContent(w) self.children = {}; return self:AddChildToOverlay(w) end
local function screen()
    local s, btn, inner, badge = widget(), widget(), widget(), widget()
    s.WidgetTree, s.FFAPlayerBadge0, s.FFAPlayerBtn0 = {}, badge, btn
    btn.WidgetStyle = { NormalPadding = { Left = 16, Top = 8, Right = 16, Bottom = 8 } }
    btn:SetContent(inner)
    inner:SetContent(badge)
    return s, btn, inner, badge
end
local ui = setmetatable({ StaticFindObject = tostring, StaticConstructObject = widget, FText = tostring }, { __index = _G })
local paint = assert(loadfile(root .. "map_progress.lua", "t", ui))()
local Card = assert(loadfile(root .. "player_card.lua", "t", ui))()
local s, btn, inner, badge = screen()
local errors = 0
local card = Card.new({ getLobby = function() return s end, progress = paint, playerText = dofile(root .. "player_text.lua"),
    log = function() errors = errors + 1 end })
local function show(st, guest)
    card.setRoster({ ["FFA:0"] = { name = mine, isHost = true, guest = guest, download = st } })
end
show()
eq(btn:GetChildAt(0), inner, "no overlay before a download")
show(report(0))
local layer = btn:GetChildAt(0)
local tint = layer:GetChildAt(0)
local line = tint:GetChildAt(0)
eq(layer.visible, 3, "profile button still receives pointer events")
eq(layer:GetChildAt(1), inner, "original content in front")
eq(tint.visible, 1, "empty at zero")
eq(tint.pivot.X, 0)
eq(tint.slot.h, 0)
eq(tint.slot.v, 0)
eq(tint.slot.pad.Left, -12, "fill through the button padding")
eq(tint.slot.pad.Top, -4)
eq(inner.slot.h, 0)
eq(inner.slot.v, 0)
eq(line.pivot.Y, 1)
eq(line.scale.Y < 0.1, true, "accent stays below the text")
show(report(64, 38))
eq(tint.visible, 3)
eq(tint.scale.X, 0.64)
eq(tint.scale.Y, 1)
eq(badge.text, P.label(r[peer]))
show(report(100))
eq(tint.scale.X, 1)
show(report(nil, nil, "installing"))
eq(badge.text, "BGL  /  INSTALLING")
eq(tint.scale.X, 1)
show(report(nil))
eq(tint.visible, 1, "no old fill if total is unknown")
show(report(22), true)
eq(badge.text, "P2")
eq(tint.visible, 1)
show()
eq(tint.visible, 1)
eq(badge.text, "HOST")
eq(btn:GetChildAt(0), layer, "one layer across refreshes")
s, btn, inner, badge = screen()
show(report(73))
eq(btn:GetChildAt(0):GetChildAt(0).scale.X, 0.73, "replacement lobby")
eq(tint.visible, 1, "retired row untouched")
eq(errors, 0)
s, btn, inner, badge = screen()
ui.StaticConstructObject = function() error("old widget") end
show(report(30))
show(report(31))
eq(errors, 1, "only one failed attach per screen")
eq(btn:GetChildAt(0), inner)
eq(badge.text, P.label(report(31)), "text-only fallback")
show()
eq(badge.text, "HOST")
print("Lobby map progress: " .. checks .. " checks passed")
