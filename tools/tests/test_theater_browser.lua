-- Standalone unit tests for MJOLNIR Theater Browser (`WBP_MJOLNIRTheaterBrowser` logic).
-- Runs under Lua / LuaJIT: lua tools/tests/test_theater_browser.lua

local TB = dofile("mods/MJOLNIRLobby/Scripts/theater_browser.lua")

local function eq(a, b, msg)
    if a ~= b then
        error(string.format("%s: expected %s, got %s", msg or "assert", tostring(b), tostring(a)), 2)
    end
end

local sampleJson = [[
{
  "count": 3,
  "films": [
    {
      "film_name": "asq_megalo--1_bgl_1005cce0_dist-server_6B1DEFB7.film",
      "path": "C:\\Users\\will\\AppData\\Local\\Meteorite\\Saved\\BlamData\\autosave\\asq_megalo--1_bgl_1005cce0_dist-server_6B1DEFB7.film",
      "bytes": 377824,
      "valid": true,
      "map_code": "BGL",
      "game_type": "Slayer",
      "tick_count": 5273,
      "tick_rate": 60,
      "duration_ms": 87883,
      "engine_index": 2,
      "recorded": " on bgl, Saturday December 12, 2026 03:15:00",
      "players": ["SpartanA", "SpartanB"],
      "player_count": 2,
      "bookmarks": 0,
      "replay_id": "",
      "replay_url": ""
    },
    {
      "film_name": "forge_zan_clip.film",
      "path": "C:\\films\\forge_zan_clip.film",
      "bytes": 1572864,
      "valid": true,
      "map_code": "ZAN",
      "game_type": "Forge",
      "tick_count": 10800,
      "tick_rate": 60,
      "duration_ms": 180000,
      "engine_index": 3,
      "recorded": "Saturday December 12, 2026 04:00:00",
      "players": ["BuilderOne"],
      "player_count": 1,
      "bookmarks": 3,
      "replay_id": "rep-zan-1",
      "replay_url": "https://mjolnircore.com/replays/rep-zan-1"
    },
    {
      "film_name": "broken.film",
      "path": "C:\\films\\broken.film",
      "bytes": 64,
      "valid": false,
      "map_code": "",
      "game_type": "",
      "tick_count": 0,
      "tick_rate": 60,
      "duration_ms": 0,
      "engine_index": 0,
      "recorded": "",
      "players": [],
      "player_count": 0,
      "bookmarks": 0,
      "replay_id": "",
      "replay_url": ""
    }
  ]
}
]]

local films = TB.parseFilmsJson(sampleJson)
eq(#films, 3, "parsed 3 films")
eq(films[1].map_code, "BGL", "film 1 map_code")
eq(films[1].tick_count, 5273, "film 1 tick_count")
eq(#films[1].players, 2, "film 1 player count")
eq(films[1].players[2], "SpartanB", "film 1 second player")
eq(films[2].replay_url, "https://mjolnircore.com/replays/rep-zan-1", "film 2 replay_url")

local maps = {
    { code = "BGL", title = "Blood Gulch (Classic CE)" },
    { code = "ZAN", title = "Zanzibar" },
}
eq(TB.resolveMapTitle("BGL", maps), "BLOOD GULCH", "resolveMapTitle strips Classic CE")
eq(TB.resolveMapTitle("XYZ", maps), "XYZ", "resolveMapTitle fallback")

eq(TB.formatDuration(0), "0:00", "0s")
eq(TB.formatDuration(87883), "1:27", "87.8s")
eq(TB.formatDuration(3665000), "1:01:05", "1h 1m 5s")

eq(TB.formatBytes(377824), "369.0 KiB", "KiB formatting")
eq(TB.formatBytes(1572864), "1.50 MiB", "MiB formatting")
eq(TB.formatRecorded(" on bgl, Saturday December 12, 2026 03:15:00"), "SATURDAY DECEMBER 12, 2026 03:15:00", "recorded strips leading 'on map,'")

eq(#TB.filterFilms(films, "all", "", maps), 3, "all filter")
eq(#TB.filterFilms(films, "mp", "", maps), 1, "mp filter")
eq(#TB.filterFilms(films, "forge", "", maps), 1, "forge filter")
eq(#TB.filterFilms(films, "shared", "", maps), 1, "shared filter")
eq(#TB.filterFilms(films, "bookmarked", "", maps), 1, "bookmarked filter")

local searched = TB.filterFilms(films, "all", "gulch spartanb", maps)
eq(#searched, 1, "multi-token map+player search")
eq(searched[1].map_code, "BGL", "search hit")

local row1 = TB.rowModel(films[1], maps)
eq(row1.code, "BGL", "row1 code")
eq(row1.title, "BLOOD GULCH  /  SLAYER", "row1 title")
eq(row1.badge, "LOCAL", "row1 badge")

local row2 = TB.rowModel(films[2], maps)
eq(row2.badge, "ON HUB", "row2 shared badge")

local row3 = TB.rowModel(films[3], maps)
eq(row3.badge, "INVALID", "row3 invalid badge")

local tierShared = TB.tierInfo(films[2])
eq(tierShared, "ON MJOLNIR HUB", "tierInfo shared")

print("test_theater_browser: all assertions passed")
