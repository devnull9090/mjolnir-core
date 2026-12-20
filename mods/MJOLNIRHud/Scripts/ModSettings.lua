-- MJOLNIR Mod Settings: shared UE4SS Lua reader for per-mod user config files.
--
-- The MJOLNIR Launcher reads each mod's optional `"settings"` schema from
-- `mods/<ModId>/mod.json`, renders controls in My Mods, and saves values to:
--
--     <ue4ss>\mjolnir-settings\<ModId>.json
--
-- Keeping user values outside `ue4ss\Mods\<ModId>\` preserves Ed25519 signed
-- tree hashes and survives mod updates.
--
-- Canonical copy: mods/MJOLNIRCore/Scripts/ModSettings.lua
-- Self-contained copies (kept byte-identical by tools/tests/test_mod_settings.lua):
--   - mods/MJOLNIRHudColor/Scripts/ModSettings.lua
--
-- Pure Lua (5.2 / 5.4 / LuaJIT) with zero UE4SS globals so every helper runs
-- directly in tools/tests/test_mod_settings.lua.

local M = {}

-------------------------------------------------------------------------------
-- Path resolution (Steam Win64 and Xbox WinGDK)
-------------------------------------------------------------------------------

--- Derive `<game_binaries>\ue4ss` from any script path inside
--- `<ue4ss>\Mods\<ModId>\Scripts\...`. Returns nil if the path does not match.
function M.ue4ssRoot(scriptPath)
    if type(scriptPath) ~= "string" or scriptPath == "" then
        return nil
    end
    local norm = scriptPath:gsub("^@", ""):gsub("/", "\\")
    local lower = norm:lower()
    local pos = lower:find("\\mods\\", 1, true)
    if not pos or pos <= 1 then
        return nil
    end
    return norm:sub(1, pos - 1)
end

--- Absolute path to `<ue4ss>\mjolnir-settings\<modId>.json`.
--- If `scriptPath` is omitted, uses the caller's source file via `debug.getinfo`.
function M.configPath(modId, scriptPath)
    if type(modId) ~= "string" or not modId:match("^[%w_%-]+$") then
        return nil
    end
    local src = scriptPath
    if not src and debug and debug.getinfo then
        local info = debug.getinfo(2, "S")
        src = info and info.source or nil
        -- If called through M.load, step up one more frame to reach the mod's script.
        if src and src:lower():find("modsettings%.lua$") then
            local caller = debug.getinfo(3, "S")
            if caller and caller.source then
                src = caller.source
            end
        end
    end
    local root = M.ue4ssRoot(src)
    if not root then
        return nil
    end
    return root .. "\\mjolnir-settings\\" .. modId .. ".json"
end

-------------------------------------------------------------------------------
-- Minimal, strict RFC 8259 JSON parser (no external dependencies)
-------------------------------------------------------------------------------

local ESCAPES = {
    ['"'] = '"',
    ["\\"] = "\\",
    ["/"] = "/",
    b = "\b",
    f = "\f",
    n = "\n",
    r = "\r",
    t = "\t",
}

local function utf8Char(cp)
    if cp < 0x80 then
        return string.char(cp)
    elseif cp < 0x800 then
        return string.char(0xC0 + math.floor(cp / 0x40), 0x80 + (cp % 0x40))
    else
        return string.char(
            0xE0 + math.floor(cp / 0x1000),
            0x80 + (math.floor(cp / 0x40) % 0x40),
            0x80 + (cp % 0x40)
        )
    end
end

local function skipWs(s, i)
    local _, nxt = s:find("^[ \t\r\n]*", i)
    return (nxt or (i - 1)) + 1
end

local parseValue

local function parseString(s, i)
    i = i + 1 -- skip opening quote
    local out = {}
    local len = #s
    while i <= len do
        local ch = s:sub(i, i)
        if ch == '"' then
            return table.concat(out), i + 1
        elseif ch == "\\" then
            i = i + 1
            if i > len then
                return nil, "unterminated escape"
            end
            local esc = s:sub(i, i)
            if esc == "u" then
                local hex = s:sub(i + 1, i + 4)
                if not hex:match("^%x%x%x%x$") then
                    return nil, "invalid \\u escape"
                end
                out[#out + 1] = utf8Char(tonumber(hex, 16))
                i = i + 5
            elseif ESCAPES[esc] then
                out[#out + 1] = ESCAPES[esc]
                i = i + 1
            else
                return nil, "unknown escape \\" .. esc
            end
        else
            out[#out + 1] = ch
            i = i + 1
        end
    end
    return nil, "unterminated string"
end

local function parseNumber(s, i)
    local _, last = s:find("^%-?%d+%.?%d*[eE]?[%+%-]?%d*", i)
    if not last then
        return nil, "invalid number"
    end
    local num = tonumber(s:sub(i, last))
    if not num then
        return nil, "invalid number"
    end
    return num, last + 1
end

local function parseArray(s, i)
    i = skipWs(s, i + 1)
    local arr = {}
    if s:sub(i, i) == "]" then
        return arr, i + 1
    end
    while i <= #s do
        local val, nxt = parseValue(s, i)
        if nxt == nil then
            return nil, val
        end
        arr[#arr + 1] = val
        i = skipWs(s, nxt)
        local sep = s:sub(i, i)
        if sep == "]" then
            return arr, i + 1
        elseif sep ~= "," then
            return nil, "expected ',' or ']' in array"
        end
        i = skipWs(s, i + 1)
    end
    return nil, "unterminated array"
end

local function parseObject(s, i)
    i = skipWs(s, i + 1)
    local obj = {}
    if s:sub(i, i) == "}" then
        return obj, i + 1
    end
    while i <= #s do
        if s:sub(i, i) ~= '"' then
            return nil, "expected object key string"
        end
        local key, afterKey = parseString(s, i)
        if type(afterKey) ~= "number" then
            return nil, key
        end
        i = skipWs(s, afterKey)
        if s:sub(i, i) ~= ":" then
            return nil, "expected ':' after key"
        end
        i = skipWs(s, i + 1)
        local val, nxt = parseValue(s, i)
        if type(nxt) ~= "number" then
            return nil, val
        end
        obj[key] = val
        i = skipWs(s, nxt)
        local sep = s:sub(i, i)
        if sep == "}" then
            return obj, i + 1
        elseif sep ~= "," then
            return nil, "expected ',' or '}' in object"
        end
        i = skipWs(s, i + 1)
    end
    return nil, "unterminated object"
end

parseValue = function(s, i)
    i = skipWs(s, i)
    local ch = s:sub(i, i)
    if ch == '"' then
        return parseString(s, i)
    elseif ch == "{" then
        return parseObject(s, i)
    elseif ch == "[" then
        return parseArray(s, i)
    elseif ch == "-" or (ch >= "0" and ch <= "9") then
        return parseNumber(s, i)
    elseif s:sub(i, i + 3) == "true" then
        return true, i + 4
    elseif s:sub(i, i + 4) == "false" then
        return false, i + 5
    elseif s:sub(i, i + 3) == "null" then
        return nil, i + 4
    end
    return nil, "unexpected token at position " .. tostring(i)
end

--- Parse a JSON string into a Lua value. Returns value on success, or nil, err.
function M.parseJson(text)
    if type(text) ~= "string" then
        return nil, "expected string"
    end
    -- Strip optional UTF-8 BOM.
    if text:sub(1, 3) == "\239\187\191" then
        text = text:sub(4)
    end
    local val, nxt = parseValue(text, 1)
    if type(nxt) ~= "number" then
        return nil, tostring(val or nxt)
    end
    nxt = skipWs(text, nxt)
    if nxt <= #text then
        return nil, "trailing characters after JSON value"
    end
    return val
end

-------------------------------------------------------------------------------
-- Type-safe merge and file loading
-------------------------------------------------------------------------------

--- Merge stored JSON values over `defaults`, keeping each key's expected Lua
--- type so a corrupt or mismatched file never breaks a mod at runtime.
function M.merge(defaults, parsed)
    local out = {}
    if type(defaults) == "table" then
        for k, v in pairs(defaults) do
            out[k] = v
        end
    end
    if type(parsed) ~= "table" then
        return out
    end
    local source = type(parsed.values) == "table" and parsed.values or parsed
    if type(defaults) == "table" then
        for k, defVal in pairs(defaults) do
            local candidate = source[k]
            if candidate ~= nil and type(candidate) == type(defVal) then
                out[k] = candidate
            end
        end
    else
        for k, v in pairs(source) do
            local t = type(v)
            if t == "string" or t == "number" or t == "boolean" then
                out[k] = v
            end
        end
    end
    return out
end

--- Load a mod's saved settings from `<ue4ss>\mjolnir-settings\<modId>.json`
--- and merge them over `defaults`.
---
--- Returns `(values, rawText, resolvedPath)`:
---   - `values` is always a safe table containing at least every key in `defaults`.
---   - `rawText` is the exact file bytes (or `""` if no file exists), useful for
---     cheap change detection on menu/world hooks without per-frame polling.
function M.load(modId, defaults, opts)
    local path = (opts and opts.path) or M.configPath(modId, opts and opts.scriptPath)
    local raw = ""
    if path and io and io.open then
        local f = io.open(path, "rb")
        if f then
            raw = f:read("*a") or ""
            f:close()
        end
    end
    if raw == "" then
        return M.merge(defaults, nil), "", path
    end
    local parsed = M.parseJson(raw)
    return M.merge(defaults, parsed), raw, path
end

return M
