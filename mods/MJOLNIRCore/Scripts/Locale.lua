-- English defaults live at the call sites. Each UE4SS mod has a separate Lua
-- state, and Lobby and HUD can update before Core. Keep this small fallback
-- identical in all consumer packages (tools/tests/test_locale.lua).
local Locale = {}

-- Lua's bytewise upper/lower depend on the process locale. A Windows
-- code page can change UTF-8 lead bytes (or even ASCII i). Map ASCII and
-- supported Latin pairs explicitly, leaving other sequences untouched.
local upper, lower = {}, {}
for i = string.byte("A"), string.byte("Z") do
    local a, b = string.char(i + 32), string.char(i)
    upper[a], lower[b] = b, a
end
for a, b in ("áÁéÉíÍóÓúÚüÜñÑàÀèÈìÌòÒùÙâÂêÊîÎôÔûÛäÄëËïÏöÖãÃõÕçÇ"):gmatch("(..)(..)") do
    upper[a], lower[b] = b, a
end

local function render(text, args, count)
    if not args and count == nil then return text end
    -- A function replacement keeps e.g. a player's literal %1 and {name}
    -- intact. Values are never processed as a second template.
    return (text:gsub("{([%w_]+)}", function(key)
        if key == "count" and count ~= nil then return tostring(count) end
        if args and args[key] ~= nil then return tostring(args[key]) end
    end))
end

function Locale.english()
    local L = { language = "en", messages = {} }
    setmetatable(L, { __call = function(_, key, fallback, args)
        local value = L.messages[key]
        return render(type(value) == "string" and value or fallback, args)
    end })
    L.english = Locale.english
    function L.upper(text) return (text:gsub("[a-z]", upper):gsub("\195[\128-\191]", upper)) end
    function L.lower(text) return (text:gsub("[A-Z]", lower):gsub("\195[\128-\191]", lower)) end
    function L.clip(text, limit)
        if #text <= limit then return text end
        local n = math.max(0, limit)
        while n > 0 and text:byte(n + 1) >= 128 and text:byte(n + 1) < 192 do n = n - 1 end
        return text:sub(1, n)
    end
    function L.plural(key, count, one, other, args)
        local forms = L.messages[key]
        local single = tonumber(count) == 1
        local text = type(forms) == "table" and forms[single and "one" or "other"]
        return render(type(text) == "string" and text or (single and one or other), args, count)
    end
    function L.mode(id, fallback, form)
        local key = "mode." .. tostring(id)
        if form == "short" then key = key .. ".short" end
        return L(key, fallback)
    end
    function L.medal(incident, fallback)
        return L("medal." .. tostring(incident), fallback)
    end
    function L.winner(kind, value, legacy)
        if kind == "team" then
            if value == "Red" then return L("common.red_wins", "RED TEAM WINS") end
            if value == "Blue" then return L("common.blue_wins", "BLUE TEAM WINS") end
        elseif kind == "player" and value then
            return L("common.player_wins", "{player} WINS", { player = L.upper(value) })
        elseif kind == "draw" then return L("common.draw", "DRAW")
        elseif kind == "special" and value == "covenant" then return L("common.covenant_wins", "THE COVENANT WIN") end
        return legacy
    end
    function L.bind() end
    function L.onChange() end
    function L.refresh() return false end
    return L
end

function Locale.load(core, preference, detect)
    local L = Locale.english()
    local ok, configure = pcall(dofile, core .. "/Scripts/Language.lua")
    if ok and type(configure) == "function" then configure(L, core, preference, detect) end
    return L
end

function Locale.install(dir)
    local mods = dir:gsub("\\", "/"):match("^(.*)/[^/]+$") or "."
    local L = Locale.load(mods .. "/MJOLNIRCore")
    rawset(_G, "MJOLNIRLocale", L)
    return L
end

return Locale
