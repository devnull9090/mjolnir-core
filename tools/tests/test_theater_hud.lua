-- Standalone unit tests for MJOLNIR Theater HUD presentation & JSON parser.
-- Runs under Lua / LuaJIT: lua tools/tests/test_theater_hud.lua

local Hud = dofile("mods/MJOLNIRTheater/Scripts/hud.lua")

local function eq(a, b, msg)
    if a ~= b then
        error(string.format("%s: expected %s, got %s", msg or "assert", tostring(b), tostring(a)), 2)
    end
end

eq(Hud.formatTime(0), "0:00", "zero ms")
eq(Hud.formatTime(42500), "0:42", "42.5s")
eq(Hud.formatTime(185000), "3:05", "3m05s")

eq(Hud.cameraLabel(3), "FIRST PERSON", "first person camera")
eq(Hud.cameraLabel(2), "FLYING", "flying camera")
eq(Hud.cameraLabel(7), "AUTHORED", "authored camera")
eq(Hud.cameraLabel(999), "FLYING", "fallback camera")

eq(Hud.scrubRatio(0, 1000), 0.0, "scrub zero")
eq(Hud.scrubRatio(500, 1000), 0.5, "scrub half")
eq(Hud.scrubRatio(1500, 1000), 1.0, "scrub clamped")

local tier, sz, sub = Hud.tierSummary({
    last_decision = "auto_upload",
    upload_state = "uploaded",
    raw_bytes = 8 * 1024 * 1024,
    compressed_bytes = 2 * 1024 * 1024,
})
eq(tier, "AUTO-ATTACHED ON HUB", "auto uploaded tier")
eq(sz, "8.00 MiB -> 2.00 MiB gz", "compression formatting")
eq(sub, "UPLOADED TO MATCH PAGE", "sub text")

local tier2 = Hud.tierSummary({
    last_decision = "optional_manual_share",
    upload_state = "ready_for_optional_share",
    compressed_bytes = 6 * 1024 * 1024,
})
eq(tier2, "OPTIONAL SHARE (4-24 MIB)", "optional share tier")

local tier3 = Hud.tierSummary({
    last_decision = "too_large_for_hub",
    upload_state = "local_only:too_large",
    compressed_bytes = 28 * 1024 * 1024,
})
eq(tier3, "LOCAL ONLY (> 24 MIB)", "local only tier")

local json = [[
{"sim_resolved":true,"timestamp":"0x69cd2a21","film_open":true,"recording":false,"tick":2550,"speed":1.500,"paused":false,"seeking":false,"camera_mode":1,"film_name":"match_bgl.film","raw_bytes":4194304,"compressed_bytes":1048576,"bookmarks":2,"last_decision":"auto_upload","upload_state":"uploaded","last_replay_id":"rep-1","recent_bookmarks":[{"t_ms":20000,"tick":1200,"kind":"kill","label":"First Strike","player_index":0},{"t_ms":42500,"tick":2550,"kind":"medal","label":"Double Kill","player_index":0}]}
]]

local parsed = Hud.parseStatusJson(json)
assert(parsed, "status json parsed")
eq(parsed.film_open, true, "film_open")
eq(parsed.tick, 2550, "tick")
eq(parsed.camera_mode, 1, "camera_mode")
eq(parsed.film_name, "match_bgl.film", "film_name")
eq(parsed.compressed_bytes, 1048576, "compressed_bytes")
eq(#parsed.recent_bookmarks, 2, "bookmark count")
eq(parsed.recent_bookmarks[2].label, "Double Kill", "bookmark label")

local marks = Hud.bookmarkSlotPositions(parsed.recent_bookmarks, 5100, 1000)
eq(#marks, 2, "2 slots")
eq(marks[2].x, 500, "halfway mark position")
eq(marks[2].kind, "medal", "medal kind")

local line = Hud.buildFallbackLine(parsed, 5100)
assert(line:find("ORBITING", 1, true), "fallback line contains camera mode")

-- Escaped quotes inside bookmark labels & nil-safety checks
local escJson = [[
{"sim_resolved":true,"film_open":true,"tick":600,"camera_mode":2,"bookmarks":1,"recent_bookmarks":[{"t_ms":10000,"tick":600,"kind":"kill","label":"Quick \"Shot\" {wow}","player_index":0}]}
]]
local escParsed = Hud.parseStatusJson(escJson)
assert(escParsed and #escParsed.recent_bookmarks == 1, "escaped bookmark parsed")
eq(escParsed.recent_bookmarks[1].label, 'Quick "Shot" {wow}', "unescaped label matches")

local nilTier = Hud.tierSummary(nil)
eq(nilTier, "SAVED FILM", "nil status safe")
local _, playSize = Hud.tierSummary({ playback_active = true, recording = true, film_open = true })
eq(playSize, "PLAYBACK ACTIVE", "playback active badge overrides recording label")
assert(Hud.buildFallbackLine(nil, 0):find("[THEATER]", 1, true), "nil fallback safe")

-- Live match recording must never auto-show the Theater playback overlay
eq(Hud.shouldShow({ film_open = true, match_recording_active = true, saved_film_mode = 3 }, true), false, "suppress HUD during live recording flag")
eq(Hud.shouldShow({ film_open = true, match_recording_active = false, saved_film_mode = 3 }, true), false, "suppress HUD during saved_film_mode == 3")
eq(Hud.shouldShow({ film_open = false, playback_active = false, saved_film_mode = 0 }, true), false, "suppress HUD when saved_film_mode == 0")
eq(Hud.shouldShow({ film_open = true, match_recording_active = false, saved_film_mode = 0 }, true), false, "suppress HUD when saved_film_mode == 0 even if file open")
eq(Hud.shouldShow({ film_open = true, match_recording_active = false, saved_film_mode = 1 }, true), true, "show HUD during LocalPlayback")
eq(Hud.shouldShow({ film_open = false, playback_active = true, saved_film_mode = 2 }, true), true, "show HUD when playback_active true")
eq(Hud.shouldShow({ film_open = true, match_recording_active = false, saved_film_mode = 1 }, false), false, "hide HUD when toggled off with H")
eq(Hud.shouldShow({ film_open = false, preview = true }, true), true, "allow explicit preview override")

local playJson = [[
{"sim_resolved":true,"film_open":true,"playback_active":true,"saved_film_mode":1,"tick":600,"total_ticks":5273,"paused":false,"revert_ended":false,"play_state":"playing","last_replay_url":"https://mjolnircore.com/replays/rep-42"}
]]
local playParsed = Hud.parseStatusJson(playJson)
assert(playParsed, "playback status json parsed")
eq(playParsed.playback_active, true, "playback_active parsed")
eq(playParsed.total_ticks, 5273, "total_ticks parsed")
eq(playParsed.play_state, "playing", "play_state parsed")
eq(playParsed.last_replay_url, "https://mjolnircore.com/replays/rep-42", "last_replay_url parsed")

-- The translated HUD receives native identifiers unchanged.
local core = "mods/MJOLNIRCore"
local locale = dofile(core .. "/Scripts/Locale.lua").load(core, "es-419")
local env = setmetatable({ MJOLNIRLocale = locale }, { __index = _G })
env._G = env
local function script(name)
    local file = assert(loadfile("mods/MJOLNIRTheater/Scripts/" .. name .. ".lua", "t", env))
    if setfenv then setfenv(file, env) end
    return file()
end
local es = script("hud")
local replay = es.parseStatusJson(json)
eq(replay.upload_state, "uploaded")
eq(replay.recent_bookmarks[2].label, "Double Kill")
eq(es.cameraLabel(replay.camera_mode), "ORBITAL")
local attached, size, state = es.tierSummary(replay)
assert(attached:find("ADJUNTA") and size == select(2, Hud.tierSummary(replay)) and state:find("SUBIDA"))
assert(es.buildFallbackLine(replay, 5100):find("[REPETICIONES] ORBITAL", 1, true))
eq(select(3, es.tierSummary({ last_decision = "auto_upload", upload_state = "uploading" })), "SUBIENDO")
eq(select(3, es.tierSummary({ upload_state = "local_only:too_large" })), "GUARDADA EN BLAMDATA\\AUTOSAVE")
assert(es.shareFailure("open_failed"):find("ABRIR LA REPETICIÓN"))
assert(es.shareFailure("invalid_archive"):find("NO VÁLIDO"))
assert(es.shareFailure("put_413"):find("HTTP 413"))
assert(es.shareFailure("post_0"):find("ERROR DE CONEXIÓN"))
assert(es.shareFailure("other_error"):find("OTHER_ERROR"))

-- Exercise the overlay and dispatcher together. Captions and filenames
-- containing format tokens must survive display and the two-press confirmation.
local function yes() return true end
local function noop() end
local function identity(s) return s end
local panel = setmetatable({ IsValid = yes, AddToViewport = noop, SetVisibility = noop }, {
    __index = function(self, name)
        local block = {
            IsValid = yes, SetText = function(field, value) field.text = value end, SetVisibility = noop,
            ForceLayoutPrepass = function(field) field.passes = (field.passes or 0) + 1 end,
            GetDesiredSize = function(field) return { X = field.width or 120, Y = field.height or 50 } end,
            SetRenderTransformPivot = function(field, pivot) field.pivot = pivot end,
            SetRenderScale = function(field, scale) field.scale = scale end,
            SetBrushColor = noop, SetColorAndOpacity = noop, SetWidthOverride = noop, Slot = { SetPosition = noop },
        }
        self[name] = block
        return block
    end,
})
env.FName, env.FText = identity, identity
env.StaticFindObject = function()
    return {
        MakeSoftClassPath = noop, Conv_SoftClassPathToSoftClassRef = noop,
        LoadClassAsset_Blocking = function() return { IsValid = yes } end,
        Create = function() return panel end,
    }
end
es.init({ pc = function() return { IsValid = yes } end })
panel.ControlBar.width, panel.Toast.width = 3000, 4800
panel.ScrubPanel.height = 300
panel.TheaterBadgeCard.width, panel.ReplayStatusCard.width = 2360, 2360
local film = "Ñandú %1 {count}.film"
local path = "D:\\Films\\" .. film
local caption = "Mi jugada %1 {film}"
local playing = {
    film_name = film, playback_active = true, play_state = "playing", tick = 60, total_ticks = 600,
    bookmarks = 1, recent_bookmarks = { { kind = "medal", label = caption, tick = 50 } },
    live_camera_mode = 0, speed = 1.5,
}
assert(es.render(playing, 600, true, false))
eq(panel.TheaterTitle.text, "REPETICIONES")
eq(panel.FilmMeta.text, film .. "  |  1 MOMENTO DESTACADO")
eq(panel.FilmSubtitle.text, "REPRODUCIENDO  •  1.50x  •  CÁMARA: SEGUIMIENTO")
eq(panel.Control3Act.text, "PAUSAR")
eq(panel.Control3Key.text, "P / ESPACIO")
eq(panel.BookmarkNow.text, caption)
eq(panel.TheaterBadgeCard.scale.X, 0.5)
eq(panel.TheaterBadgeCard.pivot.X, 0)
eq(panel.ReplayStatusCard.scale.X, 0.5)
eq(panel.ReplayStatusCard.pivot.X, 1)
eq(panel.ControlBar.scale.X, 0.8)
eq(panel.ControlBar.scale.Y, 0.8)
eq(panel.ScrubPanel.scale.Y, 0.5)
eq(panel.ScrubPanel.pivot.Y, 1)
assert(es.render(playing, 600, true, false))
eq(panel.ControlBar.passes, 1, "unchanged controls are measured only once")
eq(panel.ScrubPanel.passes, 1)
playing.tick = 70
assert(es.render(playing, 600, true, false))
eq(panel.ControlBar.passes, 1)
eq(panel.TheaterBadgeCard.passes, 1)
eq(panel.ScrubPanel.passes, 2, "only the timeline changed")
playing.recent_bookmarks = { { kind = "objective", tick = 60, label = "bomb_planted" } }
assert(es.render(playing, 600, true, false))
eq(panel.BookmarkNow.text, "BOMBA COLOCADA")
playing.recent_bookmarks[1].kind = "medal"
assert(es.render(playing, 600, true, false))
eq(panel.BookmarkNow.text, "bomb_planted", "only the typed objective is translated")
panel.ControlBar.width, panel.ScrubPanel.height = 1800, 110
local noLabel = es.parseStatusJson([[{"recent_bookmarks":[{"kind":"medal","tick":60}]}]])
playing.recent_bookmarks, playing.play_state = noLabel.recent_bookmarks, "idle"
assert(es.render(playing, 600, true, false))
eq(panel.BookmarkNow.text, "MOMENTO DESTACADO")
eq(panel.PlayState.text, "REPRODUCIENDO")
playing.recent_bookmarks[1].label, playing.play_state = "Highlight", "playing"
assert(es.render(playing, 600, true, false))
eq(panel.BookmarkNow.text, "Highlight", "an actual caption must never be translated as the fallback")
playing.bookmarks, playing.paused = 2, true
playing.recent_bookmarks[2] = { kind = "medal", label = "double_kill", tick = 60 }
assert(es.render(playing, 600, true, true))
eq(panel.PlayState.text, "EN PAUSA")
eq(panel.Control3Act.text, "REANUDAR")
eq(panel.Control5Key.text, "VISTA + X")
eq(panel.Control5Act.text, "COMPARTIR")
eq(panel.ControlBar.scale.X, 1, "shorter gamepad hints restore the normal size")
eq(panel.ScrubPanel.scale.Y, 1)
eq(panel.BookmarkNow.text, "DOBLE BAJA")
eq(playing.recent_bookmarks[2].label, "double_kill")
eq(panel.FilmMeta.text, film .. "  |  2 MOMENTOS DESTACADOS")
local sent = {}
local playback = script("playback_controls").new({
    state = {}, hud = es, film = function() return path end,
    send = function(command) sent[#sent + 1] = command end,
})
playback.update(playing)
playback.press("share", true, 10)
eq(#sent, 0)
assert(panel.ToastText.text:find("VISTA + X", 1, true))
assert(panel.ToastText.text:find("PÚBLICA") and panel.ToastText.text:find("NOMBRES E ID"))
eq(panel.Toast.scale.X, 0.5, "the entire public-sharing warning fits on screen")
panel.Toast.width = 420
playback.press("share", true, 11)
eq(panel.Toast.scale.X, 1)
eq(sent[1], 'share_playing "' .. path .. '"')
assert(panel.ToastText.text:find("COMPARTIENDO"))
playback.press("camera", true, 12)
eq(sent[2], "camera 1")
eq(panel.ToastText.text, "CÁMARA  ORBITAL")

print("test_theater_hud: all assertions passed")
