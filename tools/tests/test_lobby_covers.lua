-- MJOLNIR Lobby's map screenshots: main.lua's own Live.showCover over the
-- real maplive.lua, with a fake hub, disk and clock. A map whose screenshot
-- reached the hub after the game read the listing kept NO SCREENSHOT until
-- the game was restarted (2026-12-22).
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local function readAll(path)
    local f = assert(io.open(path, "rb"))
    local text = f:read("*a"):gsub("\r\n", "\n")
    f:close()
    return text
end
local main = readAll("mods/MJOLNIRLobby/Scripts/main.lua")
local from = assert(main:find("local coverTried = {}", 1, true), "main.lua has coverTried")
local to = assert(main:find("\n--- One line about a map from its hub listing", from, true), "and what follows showCover")
local source = main:sub(from, to)

--- A lobby of its own: its clock, files, hub answers and the requests made.
local function lobby()
    local L = { now = 1000, files = {}, requests = {}, maps = {}, hub = 200, media = {} }
    local textures = {}
    local env = setmetatable({
        io = { open = function(path, mode)
            if mode:find("r", 1, true) then
                local text = L.files[path]
                return text and { read = function() return text end, close = function() end } or nil
            end
            return { write = function(_, text) L.files[path] = text end, close = function() end }
        end },
        os = { time = function() return L.now end, clock = function() return L.now end, remove = function() end },
        StaticFindObject = function(name)
            if name == "/Script/Engine.Default__KismetRenderingLibrary" then
                return { IsValid = function() return true end, ImportFileAsTexture2D = function(_, _, path)
                    local t = { IsValid = function() return true end, picture = L.files[path] }
                    t.GetFullName = function() return "Texture2D " .. path .. L.files[path] end
                    textures[path .. L.files[path]] = t
                    return t
                end }
            end
            return textures[name]
        end,
    }, { __index = _G })
    local MapLive = assert(loadfile("mods/MJOLNIRLobby/Scripts/maplive.lua", "t", env))()
    local pending = {}
    MapLive.init({ log = function() end, loaderNative = "N\\", nativeDir = "L\\", mapsDir = "M",
        worldContext = function() return {} end,
        Games = { call = function(kind, path, _, done)
            L.requests[#L.requests + 1] = kind .. " " .. path
            pending[#pending + 1] = function()
                if kind == "GET" then
                    local maps = {}
                    for code, cover in pairs(L.maps) do
                        maps[#maps + 1] = { code = code, cover_url = cover and "/api/v1/media/" .. cover or nil }
                    end
                    return done(L.hub, L.hub == 200 and { maps = maps } or nil)
                end
                local id, file = path:match("^/media/(%S+) (%S+)$")
                if L.hub ~= 200 or not L.media[id] then return done(L.hub == 200 and 404 or L.hub) end
                L.files["M\\_covers\\" .. file] = L.media[id]
                done(200, { saved = true })
            end
        end } })
    --- Let the hub answer everything asked so far, and what that asks.
    function L.answer()
        while #pending > 0 do table.remove(pending, 1)() end
    end
    function L.asked()
        local n = #L.requests
        L.requests = {}
        return n
    end
    local Live = {}
    assert(load(source, "showCover", "t", setmetatable({ Live = Live, MapLive = MapLive,
        L = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english(),
        UI = { valid = function(w) return w ~= nil end }, VIS_SHOWN = 0, VIS_HIDDEN = 1,
        setText = function(block, text) block.text = text end }, { __index = _G })))()
    L.show, L.MapLive = Live.showCover, MapLive
    return L
end
local function screen()
    local image = {}
    function image.SetBrushFromTexture(_, tex) image.picture = tex.picture end
    function image.SetVisibility(_, v) image.shown = v == 0 end
    return { MapImage = image, MapImageNote = {} }
end

-- The screenshot arrives on the hub after the listing was read.
local L, s = lobby(), screen()
L.maps.MYS = false
L.show(s, "MYS")
eq(s.MapImageNote.text, "LOADING SCREENSHOT", "while the hub is asked")
L.answer()
eq(s.MapImageNote.text, "NO SCREENSHOT", "the hub has none")
eq(L.asked(), 1, "one listing")
L.maps.MYS, L.media["new-1"] = "new-1", "waterfall"
L.now = L.now + 60
for _ = 1, 20 do L.show(s, "MYS") end
L.answer()
eq(s.MapImageNote.text, "NO SCREENSHOT", "the listing in hand still stands")
eq(L.asked(), 0, "and redraws ask nothing")
L.now = L.now + 600
for _ = 1, 20 do L.show(s, "MYS") end
L.answer()
eq(s.MapImage.picture, "waterfall", "the expired listing is read again and the picture drawn")
eq(s.MapImage.shown, true, "shown")
eq(s.MapImageNote.text, "", "with no note")
eq(L.asked(), 2, "one listing and one download, whatever the redraws")

-- A cover the listing names is fetched without waiting for a new listing.
L, s = lobby(), screen()
L.maps.GRD, L.media["g-1"] = "g-1", "temple"
L.MapLive.refresh()
L.answer()
L.asked()
L.now = L.now + 5000
L.show(s, "GRD")
eq(L.requests[1], "FILE /media/g-1 GRD.jpg", "the known cover first")
L.answer()
eq(s.MapImage.picture, "temple", "drawn")

-- The cover named was replaced, and its file is gone from the hub.
L, s = lobby(), screen()
L.maps.GRD, L.media["g-2"] = "g-1", "new temple"
L.MapLive.refresh()
L.answer()
L.maps.GRD = "g-2"
L.now = L.now + 5000
L.asked()
L.show(s, "GRD")
L.answer()
eq(s.MapImage.picture, "new temple", "the new listing's cover")
-- One that cannot be downloaded at all ends, and says so.
L, s = lobby(), screen()
L.maps.GRD = "gone"
L.show(s, "GRD")
L.answer()
eq(s.MapImageNote.text, "NO SCREENSHOT", "a cover that is not there")
eq(L.asked(), 2, "asked for once")

-- A hub that stops answering is not asked on every draw.
L, s = lobby(), screen()
L.maps.MYS = false
L.show(s, "MYS")
L.answer()
L.asked()
L.hub, L.now = 503, L.now + 601
for _ = 1, 20 do
    L.show(s, "MYS")
    L.answer()
end
eq(s.MapImageNote.text, "NO SCREENSHOT", "the hub is down")
eq(L.asked(), 1, "asked once in that while")
L.hub, L.maps.MYS, L.media["new-1"], L.now = 200, "new-1", "waterfall", L.now + 31
L.show(s, "MYS")
L.answer()
eq(s.MapImage.picture, "waterfall", "and again when it is back")

-- An answer for a map the screen has left draws nothing on it.
L, s = lobby(), screen()
L.maps.GRD, L.maps.MYS, L.media["g-1"] = "g-1", false, "temple"
L.show(s, "GRD")
L.show(s, "MYS")
L.answer()
eq(s.MapImage.picture, nil, "not the last map's picture")
eq(s.MapImageNote.text, "NO SCREENSHOT", "but this map's note")
L.show(s, "GRD")
eq(s.MapImage.picture, "temple", "though it was kept")

-- The vote's rows share a screen, each with a field of its own.
L = lobby()
local vote = { VoteImage0 = screen().MapImage, VoteImage0Note = {}, VoteImage1 = screen().MapImage, VoteImage1Note = {} }
L.maps.GRD, L.maps.RVW, L.media["g-1"], L.media["r-1"] = "g-1", "r-1", "temple", "beach"
L.show(vote, "GRD", "VoteImage0")
L.show(vote, "RVW", "VoteImage1")
L.answer()
eq(vote.VoteImage0.picture, "temple", "the first row")
eq(vote.VoteImage1.picture, "beach", "the second row")

print("test_lobby_covers: " .. checks .. " checks passed")
