-- Listener-only controls. The native mixer takes a mask when names
-- change. Only a deliberate choice can change a saved preference.
local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local Controls = {}

local function eligible(match, p, mine)
    return mine ~= nil and p and p.index ~= mine and not (match.second and p.index == match.second.index)
        and not (p.left or p.bot or p.arriving or p.guestNumber)
        and p.stateAddress and p.stateAddress ~= 0 and p.name and p.name ~= ""
end

function Controls.new(pref, changed)
    local self = {}
    local order, selected, session, duplicates = {}, nil, {}, {}

    function self.close()
        order, selected = {}, nil
    end

    function self.reset()
        self.close()
        session, duplicates = {}, {}
        if pref then pref.lobbyRefresh({}) end
    end

    function self.refresh(players, lobby)
        if pref then pref.refresh() end
        -- The identity roster is keyed by platform name. If it collides,
        -- allow a local mute by PlayerState only, never an account write.
        local seen, present = {}, {}
        duplicates = {}
        for _, p in pairs(players or {}) do
            if p.name and not (p.left or p.bot or p.arriving) then
                if seen[p.name] then duplicates[p.name] = true end
                seen[p.name] = true
                if p.stateAddress then present[p.stateAddress] = p.name end
            end
        end
        for address, name in pairs(session) do
            if present[address] ~= name then session[address] = nil end
        end
        if pref and lobby then pref.lobbyRefresh(lobby) end
    end

    function self.persistent(p)
        return pref and not p.duplicate and not duplicates[p.name] and pref.available(p.userId)
    end

    function self.blocked(p)
        if p.address and pref and pref.lobbyMuted(p.address) then return true end
        if p.stateAddress and session[p.stateAddress] == p.name then return true end
        return self.persistent(p) and pref.blocked(p.userId) or false
    end

    function self.set(match, index, mine, on)
        local p = match and match.players[index]
        if not p or not eligible(match, p, mine) then
            return L("hud.voice.unavailable", "Choose another connected player.")
        end
        self.refresh(match.players)
        local saved = self.persistent(p) and pref.set(p.userId, on)
        session[p.stateAddress] = (not saved and on) and p.name or nil
        changed()
        local args = { player = p.display or p.name }
        if not on then return L("hud.voice.unmuted", "Unmuted {player}.", args) end
        if saved then return L("hud.voice.blocked", "Blocked {player}'s voice across games.", args) end
        return L("hud.voice.temporary", "Muted {player} for this match.", args)
    end

    -- Keep the focus on a person across score changes. Drop it if a slot
    -- changes owner, even between the board paint and the next input.
    function self.focused(p)
        return selected and p and p.index == selected.index and p.stateAddress == selected.address
            and p.name == selected.name and p.userId == selected.id
    end

    function self.roster(rows, match, mine)
        order = {}
        local kept
        for _, row in ipairs(rows) do
            local p = row.player
            if eligible(match, p, mine) then
                order[#order + 1] = { index = p.index, name = p.name, address = p.stateAddress, id = p.userId }
                if self.focused(p) then kept = order[#order] end
            end
        end
        selected = kept
    end

    function self.input(action, match, mine)
        if #order == 0 or not action then return false end
        if action == "toggle" then
            local p = selected and match.players[selected.index]
            if not self.focused(p) or not eligible(match, p, mine) then selected = nil; return true end
            self.set(match, p.index, mine, not self.blocked(p))
        else
            local step = action == "next" and 1 or -1
            local pos = step == 1 and 0 or 1
            for i, row in ipairs(order) do if row == selected then pos = i; break end end
            selected = order[(pos - 1 + step) % #order + 1]
        end
        return true
    end

    function self.hint(match, pad, original)
        if #order == 0 then return original end
        local keys = pad and "LB/RB" or L("hud.voice.arrows", "UP/DOWN")
        local p = selected and match.players[selected.index]
        if not self.focused(p) then
            return original .. "    " .. L("hud.voice.select", "{keys}  VOICE", {keys = keys})
        end
        local action = self.blocked(p) and L("hud.voice.unmute", "UNMUTE")
            or self.persistent(p) and L("hud.voice.block", "BLOCK VOICE ACROSS GAMES")
            or L("hud.voice.mute", "MUTE THIS MATCH")
        return L("hud.voice.choose", "{keys}  SELECT", {keys = keys}) .. "     " .. (pad and "Y" or "V") .. "  " .. action
    end
    return self
end
return Controls
