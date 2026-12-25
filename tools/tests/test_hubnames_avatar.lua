-- Run from the repository root with Lua 5.4, or Python + lupa.
-- HubNames.avatar (mods/MJOLNIRHud/Scripts/hubnames.lua): a kept texture is
-- reused; a collected one is imported again, never looked for by name (a
-- StaticFindObject that only misses, ~22 ms on a map); and one that another
-- account's avatar has replaced in memory is not taken for the old one.
local checks = 0
local function eq(actual, expected, label)
    checks = checks + 1
    assert(actual == expected, (label or "value") .. ": expected " .. tostring(expected) .. ", got " .. tostring(actual))
end

local covers = os.tmpname() .. "_covers"
local function texture(n)
    local t = { valid = true, n = n, at = 0x1000 + n }
    function t.GetAddress(self) return self.at end
    function t.IsValid(self) return self.valid end
    function t.Blueprint_GetSizeX() return 128 end
    function t.Blueprint_GetSizeY() return 128 end
    function t.GetFullName(self) return "Texture2D /Engine/Transient.Texture2D_" .. self.n end
    return t
end
local imports, finds = 0, {}
local library = {
    IsValid = function() return true end,
    ImportFileAsTexture2D = function(_, _, path)
        imports = imports + 1
        assert(path:find("av_abc%.png$") or path:find("av_def%.png$"), "the cached avatar file")
        return texture(imports)
    end,
}
local env = setmetatable({
    StaticFindObject = function(path)
        finds[#finds + 1] = path
        assert(path == "/Script/Engine.Default__KismetRenderingLibrary", "no lookup by texture name: " .. path)
        return library
    end,
}, { __index = _G })
local HubNames = assert(loadfile("mods/MJOLNIRHud/Scripts/hubnames.lua", "t", env))()

-- The avatar file the Lobby caches; HubNames.init takes the Mods folder.
local dir = covers .. "\\MJOLNIRMaps\\_covers\\"
local real = io.open
env.io = setmetatable({ open = function(path, mode)
    if path == dir .. "av_abc.png" or path == dir .. "av_def.png" then return { close = function() end } end
    return real(path, mode)
end }, { __index = io })
HubNames.init({ modsDir = covers .. "\\Mods" })

local world = {}
local first = HubNames.avatar("abc", world)
eq(imports, 1, "first use imports")
eq(HubNames.avatar("abc", world), first, "a kept texture is reused")
eq(imports, 1, "no import while kept")

first.valid = false -- collected once no feed line or board held it
local second = HubNames.avatar("abc", world)
eq(imports, 2, "a collected texture is imported again")
assert(second ~= first, "the new texture")
eq(#finds, 1, "the rendering library looked up once, nothing else")

-- A second account's avatar: both are kept.
local other = HubNames.avatar("def", world)
eq(imports, 3)
eq(HubNames.avatar("abc", world), second); eq(HubNames.avatar("def", world), other)
eq(imports, 3, "both kept")
-- The game collects the first and puts the next import in its memory, so the
-- old handle is good again, with the other account's picture.
second.valid = false
other.valid = false
local make = library.ImportFileAsTexture2D
library.ImportFileAsTexture2D = function(...)
    local t = make(...)
    t.at, second.valid = second.at, true
    return t
end
local moved = HubNames.avatar("def", world)
eq(imports, 4); eq(moved:GetAddress(), second:GetAddress(), "in the first one's memory")
library.ImportFileAsTexture2D = make
local third = HubNames.avatar("abc", world)
eq(imports, 5, "the first account's picture is imported again")
assert(third ~= second and third ~= moved, "its own picture")
eq(HubNames.avatar("def", world), moved, "the second account's stays"); eq(imports, 5)

eq(HubNames.avatar(nil, world), nil, "no account, no avatar")

-- The roster comes from the Lobby's shared variable, with no file opened.
local shared = { ["MJOLNIR.identities"] = "Chief\tabc-1\tJohn\t2\n" }
env.ModRef = { GetSharedVariable = function(_, key) return shared[key] end }
env._G = env -- the mods look ModRef up with rawget(_G, ...)
local opened = 0
env.io = setmetatable({ open = function(path, mode)
    opened = opened + 1
    return real(path, mode)
end }, { __index = io })
env.os = setmetatable({ clock = function() return 1000 end }, { __index = os })
local who = HubNames.of("Chief")
eq(who and who.name, "John", "hub name from the shared roster")
eq(who and who.reports, 2, "reports from the shared roster")
eq(opened, 0, "no identities file opened")
print("hub avatars: " .. checks .. " checks passed")
