-- MJOLNIRLevelLoader's match_stamp.lua: lua tools/tests/test_match_stamp.lua
local MatchStamp = dofile("mods/MJOLNIRLevelLoader/Scripts/match_stamp.lua")
local decode = dofile("mods/MJOLNIRLobby/Scripts/json.lua").decode

local function write(path, text)
    local f = assert(io.open(path, "wb"))
    f:write(text)
    f:close()
end

assert(MatchStamp.line("BGL", "slayer", "a=1;b=2\n") == "BGL\tslayer\ta=1;b=2\n")
assert(MatchStamp.line("BGL", "slayer", nil) == "BGL\tslayer\t\n")

local good = '{"v":1,"map":"BGL","game_type":"team_slayer","settings":"trait.primary_weapon=11;sprint=0"}'
local stamp = assert(MatchStamp.parse(good, "bgl", decode))
assert(stamp.game_type == "team_slayer" and stamp.settings == "trait.primary_weapon=11;sprint=0")
assert(not MatchStamp.parse(good, "ZAN", decode), "another map's stamp")
for _, bad in ipairs({
    "", "{", "[]", "3",
    '{"v":2,"map":"BGL","game_type":"slayer","settings":""}',
    '{"v":1,"map":"BGL","game_type":"..\\\\x","settings":""}',
    '{"v":1,"map":"BGL","game_type":"slayer","settings":"a=1\\n"}',
    '{"v":1,"map":"BGL","game_type":"slayer"}',
    good .. string.rep(" ", 3000),
}) do
    assert(not MatchStamp.parse(bad, "BGL", decode), bad:sub(1, 60))
end

-- Beside the film, then after a shared film's end marker, then neither.
local film = os.tmpname()
write(film, "_blf" .. string.rep("\0x", 4000))
assert(not MatchStamp.load(film, "BGL", decode))
write(film, "_blf" .. string.rep("\0x", 4000) .. "\n#MJOLNIR-MATCH " .. good .. "\n")
assert(MatchStamp.load(film, "BGL", decode).game_type == "team_slayer")
write(film .. ".match.json", '{"v":1,"map":"BGL","game_type":"ctf","settings":""}')
assert(MatchStamp.load(film, "BGL", decode).game_type == "ctf", "the file beside it wins")
os.remove(film .. ".match.json")
os.remove(film)
assert(not MatchStamp.load(film, "BGL", decode))

print("test_match_stamp: all assertions passed")
