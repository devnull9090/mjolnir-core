-- MJOLNIR HUD: medals, decided by MJOLNIRLobby's DLL (native/lobby/
-- medals_core.h has the catalogue and the rules, docs/re/medals.md where they
-- come from) and taken through its exports without files (lua_channel.h).
--
-- The HUD hands every incident it takes to `add` (anything not a medal is
-- refused there) and asks `take` once a drain for what to show: each award
-- with its title, glyph, colour and whether it is a feed line for everyone
-- or a callout for the earner only. A sniper headshot's plain headshot and
-- the like are already gone, and one kill's medals come best first.
--
-- Personal AI presentation is separate. It can reuse the DLL's labels
-- but never submits an AI as a player, or changes the settled awards.

local Medals = {}

Medals.HIDDEN, Medals.CALLOUT, Medals.FEED = 0, 1, 2
-- A medal waits this long (s) for one that hides it, arriving a moment after.
Medals.HOLD = 0.05

--- The host sends an assist as it comes, and a medal that hides it (Assist
--- Spree) once settled, a poll later. So a client hands the host's assist to
--- the DLL this much later (s).
Medals.ASSIST_WAIT = 0.3

-- mjolnir_medal_info returns the native class and rank after visibility.
local MULTIKILL, SPREE, SPECIAL, ROLE_SPREE, FINESSE, CIRCUMSTANCE = 0, 1, 3, 4, 5, 6

-- CU5 names outside the multiplayer catalogue. These are display labels
-- only. The incident itself must arrive, even for the numbered sprees.
local extra = {}
local titles = { "Killing Spree", "Killing Frenzy", "Running Riot", "Rampage",
    "Untouchable", "Invincible", "Inconceivable", "Unfrigginbelievable" }
for rank, n in ipairs({ 10, 20, 30, 40, 50, 100, 500, 1000 }) do
    extra["survival_" .. n .. "_in_a_row"] = { title = titles[rank], glyph = "Spree", colour = "spree",
        show = Medals.FEED, class = SPREE, rank = rank }
end
for name, title in pairs({ rocket_5x = "Rocket Spree", fuelrod_5x = "Fuel Rod Spree",
    beamrifle_5x = "Beam Rifle Spree" }) do
    extra[name] = { title = title, glyph = "Spree", colour = "spree", show = Medals.FEED, class = ROLE_SPREE, rank = 1 }
end
extra.hero = { title = "Hero", glyph = "Medal", colour = "medal", show = Medals.FEED, class = SPECIAL, rank = 1 }

--- The awards in `packed` (medals_pack's lines), as
--- { name, cause, effect, title, glyph, colour, show }.
function Medals.decode(packed)
    local out = {}
    if type(packed) ~= "string" then return out end
    for line in packed:gmatch("[^\n]+") do
        local name, cause, effect, title, glyph, colour, show =
            line:match("^([%w_]+)|(-?%d+)|(-?%d+)|([^|]+)|(%w+)|(%w+)|(%d)$")
        if name then
            out[#out + 1] = { name = name, cause = tonumber(cause), effect = tonumber(effect), title = title,
                glyph = glyph, colour = colour, show = tonumber(show) }
        end
    end
    return out
end

--- Medals over the DLL at `dll`; `loadlib` is package.loadlib (a stand-in in
--- tests), `log` a line logger.
function Medals.new(dll, loadlib, log)
    local self = {}
    local fns, loaded
    local known = {}
    log = log or function() end

    local function load()
        if loaded ~= nil then return loaded end
        loaded = false
        if not loadlib then
            log("medals: none (this Lua has no package.loadlib)")
            return false
        end
        fns = {}
        for _, name in ipairs({ "mjolnir_medal_info", "mjolnir_medal_incident", "mjolnir_medals_take",
            "mjolnir_medals_reset" }) do
            local fn, err = loadlib(dll, name)
            if not fn then
                log("medals: none (MJOLNIRLobby's DLL has no " .. name .. ": " .. tostring(err) .. ")")
                return false
            end
            fns[name] = fn
        end
        loaded = true
        return true
    end

    --- { title, glyph, colour, show, class, rank } for medal incident `name`; nil for
    --- anything else. Asked once per name.
    function self.info(name)
        if type(name) ~= "string" then return nil end
        local cached = known[name]
        if cached ~= nil then return cached or nil end
        if not load() then return nil end
        local ok, title, glyph, colour, show, class, rank, victimless = pcall(fns.mjolnir_medal_info, name)
        local info = ok and title and { title = title, glyph = glyph, colour = colour, show = show,
            class = class, rank = rank, victimless = victimless == true } or false
        known[name] = info
        return info or nil
    end

    --- Whether incident `name` is a medal.
    function self.known(name)
        return self.info(name) ~= nil
    end

    --- Whether medal `name` counts when it names no victim (MEDALS_NO_VICTIM
    --- in medals_core.h). An older DLL does not say.
    function self.victimless(name)
        local info = self.info(name)
        return info ~= nil and info.victimless
    end

    -- Called only for local incidents the DLL declined. Restrict the
    -- multiplayer catalogue to kill styles, sprees and multikills.
    function self.personalInfo(name)
        if extra[name] then return extra[name] end
        local info = self.info(name)
        if not info or info.show == Medals.HIDDEN or not info.class or not info.rank then return end
        if info.class == MULTIKILL or info.class == SPREE or info.class == FINESSE or info.class == CIRCUMSTANCE
            or name == "first_blood" or name == "headshot_kill" or name == "supercombine_kill"
            or name == "avenger" then return info end
        if info.class == ROLE_SPREE and not name:match("^assist_") and not name:match("^infection_")
            and not name:match("^zombie_") then return info end
    end

    local assists = {} -- the host's, waiting (ASSIST_WAIT)

    local function hand(inc)
        local ok, taken = pcall(fns.mjolnir_medal_incident, inc.name, inc.cause or -1, inc.effect or -1,
            inc.ownAt or inc.at or 0)
        return ok and taken == true
    end

    --- Hands incident `inc` ({ name, cause, effect, at, ownAt }) over; true
    --- when it was a medal.
    function self.add(inc)
        if not (inc and self.known(inc.name)) then return false end
        if inc.relayed and inc.name == "assist" then
            assists[#assists + 1] = inc
            return true
        end
        return hand(inc)
    end

    --- At the end there will be no next poll. Settle the whole final
    --- batch now, still applying the DLL's ordering and suppression.
    function self.take(t, final)
        if not load() then return {} end
        local waiting = {}
        for _, inc in ipairs(assists) do
            if final or t - inc.at >= Medals.ASSIST_WAIT then hand(inc) else waiting[#waiting + 1] = inc end
        end
        assists = waiting
        local ok, packed = pcall(fns.mjolnir_medals_take, t, final and 0 or Medals.HOLD)
        if not ok then return {} end
        return Medals.decode(packed)
    end

    --- A new match: nothing held from the last.
    function self.reset()
        assists = {}
        if load() then pcall(fns.mjolnir_medals_reset) end
    end

    return self
end

return Medals
