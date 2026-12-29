-- Read the preferred text language once per mod. Only a game-thread menu or
-- match boundary may ask Unreal for its current language. No hooks, language
-- writes, downloaded code or file reads from frame callbacks.
local sections = {
    "common", "mode", "medal", "ui", "menu", "profile", "theater",
    "lobby", "post", "hud", "chat", "warfare", "playback", "armory",
}

-- The HUD checks periodically for a language change. Cache the engine
-- library across maps, while still reading the current language each time.
local lib
local function gameLanguage()
    if not lib or not lib:IsValid() then
        lib = StaticFindObject("/Script/Engine.Default__KismetInternationalizationLibrary")
    end
    if not lib or not lib:IsValid() then return end
    local name = lib:GetCurrentLanguage()
    return type(name) == "string" and name or name:ToString()
end

local function normalized(id)
    if type(id) ~= "string" then return "" end
    return (id:gsub("_", "-"):lower())
end

-- Build an allow-list from the launcher's shipped selector. An exact locale
-- wins. A neutral language (es) or a regional sibling (es-MX) can use the
-- first variant offered for that language (es-419).
local function resolver(manifest)
    local exact, base = {}, {}
    for _, field in ipairs(manifest.settings or {}) do
        if field.key == "language" then
            for _, option in ipairs(field.options or {}) do
                local id = option.value
                if type(id) == "string" and id ~= "auto" and id:match("^%a+[%w%-]*$") then
                    local key = normalized(id)
                    local lang = key:match("^%a+")
                    exact[key] = id
                    base[lang] = base[lang] or id
                end
            end
        end
    end
    return function(id)
        local key = normalized(id)
        return exact[key] or base[key:match("^(%a+)%-[%w%-]+$") or key] or "en"
    end
end

return function(L, core, preference, detect)
    local Settings = dofile(core .. "/Scripts/ModSettings.lua")
    local function json(file)
        local f = io.open(core .. "/" .. file, "rb")
        if not f then return {} end
        local raw = f:read("*a")
        f:close()
        local ok, data = pcall(Settings.parseJson, raw)
        if ok and type(data) == "table" then return data end
        return {}
    end
    local resolve = resolver(json("mod.json"))
    if not preference then
        local saved = Settings.load("MJOLNIRCore", { language = "auto" },
            { scriptPath = core .. "/Scripts/Locale.lua" })
        preference = saved.language
    end

    local listeners = {}
    function L.onChange(fn) listeners[#listeners + 1] = fn end
    local function selectLanguage(id)
        local language = resolve(id)
        if L.language == language then return false end
        local messages = {}
        if language ~= "en" then
            for _, section in ipairs(sections) do
                local path = "Locales/" .. language .. "/" .. section .. ".json"
                for key, value in pairs(json(path)) do
                    if type(key) == "string" and key:sub(1, #section + 1) == section .. "." then
                        messages[key] = value
                    end
                end
            end
        end
        L.messages, L.language = messages, language
        for _, notify in ipairs(listeners) do notify(language) end
        return true
    end

    if preference == "auto" then
        function L.refresh()
            local ok, id = pcall(detect or gameLanguage)
            -- Loading and travel can briefly make the library unavailable.
            if ok and type(id) == "string" and id ~= "" then return selectLanguage(id) end
            return false
        end
    else
        selectLanguage(preference)
    end

    local ok, widgets = pcall(dofile, core .. "/Scripts/WidgetText.lua")
    if ok and type(widgets) == "function" then L.bind = widgets(L) end
end
