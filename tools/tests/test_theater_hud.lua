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

print("test_theater_hud: all assertions passed")
