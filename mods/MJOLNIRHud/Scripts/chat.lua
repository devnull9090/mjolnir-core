-- MJOLNIR HUD: match chat (docs/multiplayer_hud.md, "Chat").
--
-- T opens all chat, Y team chat (all chat in free for all), Home (the game's
-- own chat key, whose party chat never connects in our games) all chat.
-- ENTER sends, ESC cancels. While the box is open the player does not move:
-- the Blam simulation takes its keys from the game viewport, and a key the
-- text box does not use (W, Space, G...) bubbles up to it. The box puts the
-- game in UI-only input, which makes the viewport ignore input, as the
-- Unreal console does while it is open, and gives game input back when it
-- closes (two PCs, 2026-10-17). Neither the pause menu's SetUIActive gate
-- nor emptying GameInput's keyboard readings stopped it.
--
-- The host relays every line, so it can keep the record moderators read
-- when a player is reported (docs/player_identity.md):
--
--   client -> host   ServerExecRPC "MJOLNIR|say|<a|t>|<text>"; the sender
--                    is the controller the RPC came in on, never the text
--   host -> clients  ClientMessage "MJOLNIR|chat|<a|t>|<Red|Blue|->|<index>|<name>|<text>"
--                    to everyone, or only the sender's team for team chat
--
-- The host writes its record beside this mod as chat_<match id>.json and
-- names it in match_outbox.txt when the match ends; MJOLNIRLobby sends it
-- to the hub (POST /matches/chat). Private matches are recorded too: a
-- report cites the match id whether the game was listed or not.

local Chat = {}

Chat.SAY = "MJOLNIR|say|"
Chat.LINE = "MJOLNIR|chat|"
Chat.MAX_BYTES = 160
Chat.ROWS = 10            -- build_mjolnir_ui.py CHAT_ROWS
Chat.SHOW_SECONDS = 9     -- a line stays up this long with the box closed
Chat.FADE_SECONDS = 1.5
Chat.HISTORY = 40
Chat.RATE = { count = 5, seconds = 6 }   -- per sender, on the host
Chat.MAX_RECORD = 5000

-- Reserved negative seats tag system notices. Keep -1 for untyped lines,
-- and always send the English text that older clients will display.
local NOTICE = { rate = -2, wait = -3, failed = -4, host = -5, unknown = -6 }

local function noticeText(L, id)
    if id == NOTICE.rate then
        return L("chat.notice.rate", "(slow down: chat is limited to {lines} lines in {seconds} s)",
            { lines = Chat.RATE.count, seconds = Chat.RATE.seconds })
    end
    if id == NOTICE.wait then return L("chat.not_ready", "You are not seated yet. Try again in a few seconds.") end
    if id == NOTICE.failed then return L("chat.notice.failed", "That command failed.") end
    if id == NOTICE.host then return L("chat.notice.host", "This command is for the host.") end
    if id == NOTICE.unknown then return L("chat.notice.unknown", "Unknown command. Type /help for the list.") end
end

local L = rawget(_G, "MJOLNIRLocale") or dofile("mods/MJOLNIRCore/Scripts/Locale.lua").english()
local english = L.english()

local CLASS = "/Game/MJOLNIR/UI/WBP_MJOLNIRChat.WBP_MJOLNIRChat_C"

--- Consent records the policy version, independent of the language in
--- which it was read. Only a change to that policy asks the player again.
local RULES_VERSION = 1

local function rulesList()
    return table.concat({
        L("chat.rules.intro", "Keep it civil:"),
        "  -  " .. L("chat.rules.harassment", "No harassment, bullying, threats or hate speech: nothing aimed at anyone's race, ethnicity, religion, nationality, gender, sexuality or disability."),
        "  -  " .. L("chat.rules.content", "No slurs, sexual content, or graphic or violent content."),
        "  -  " .. L("chat.rules.spam", "No spam, flooding, scams or advertising."),
        "  -  " .. L("chat.rules.privacy", "No one's personal information, your own included."),
        "  -  " .. L("chat.rules.impersonation", "No impersonating other players, hosts or moderators."),
        "  -  " .. L("chat.rules.cheating", "No cheating, exploits or selling accounts."),
        L("chat.rules.outro", "Trash talk about the game is fine. Taking it out on a person is not."),
    }, "\n")
end

local SHOWN, HIDDEN, COLLAPSED, VISIBLE = 3, 2, 1, 0
local PASS = 4 -- SelfHitTestInvisible
local GREY = { R = 0.62, G = 0.74, B = 0.82, A = 1 }
local WHITE = { R = 1, G = 1, B = 1, A = 1 }
local ACCENT = { R = 0.46, G = 0.79, B = 0.94, A = 1 }

--------------------------------------------------------------------------------
-- Text and the wire (no engine calls: tools/tests/test_multiplayer_ui.lua)
--------------------------------------------------------------------------------

--- `text` fit to send: no control characters, no "|", trimmed, at most
--- MAX_BYTES on a character boundary. "" when nothing is left.
function Chat.clean(text)
    if type(text) ~= "string" then return "" end
    -- Lua character classes use the current code page on Windows. Match
    -- ASCII controls and spaces explicitly so UTF-8 bytes stay together.
    text = text:gsub("[%z\1-\32\127]+", " "):gsub("|", "/"):gsub("^ ", ""):gsub(" $", "")
    return L.clip(text, Chat.MAX_BYTES)
end

function Chat.encodeSay(channel, text)
    return Chat.SAY .. (channel == "team" and "t" or "a") .. "|" .. Chat.clean(text)
end

--- channel, text of a client's line; nil when `msg` is not one.
function Chat.decodeSay(msg)
    if type(msg) ~= "string" or msg:sub(1, #Chat.SAY) ~= Chat.SAY then return nil end
    local ch, text = msg:sub(#Chat.SAY + 1):match("^([at])|(.*)$")
    if not ch then return nil end
    text = Chat.clean(text)
    if text == "" then return nil end
    return ch == "t" and "team" or "all", text
end

function Chat.encodeLine(l)
    local name = tostring(l.name or "?"):gsub("[|%z\1-\31\127]", "/")
    local team = (l.team == "Red" or l.team == "Blue") and l.team or "-"
    return string.format("%s%s|%s|%d|%s|%s", Chat.LINE, l.channel == "team" and "t" or "a",
        team, tonumber(l.index) or -1, name, Chat.clean(l.text))
end

function Chat.encodeNotice(code)
    local id = assert(NOTICE[code])
    return Chat.encodeLine({ channel = "all", name = "", index = id, text = noticeText(english, id) })
end

local function sendNotice(pc, code)
    pcall(function() pc:ClientMessage(Chat.encodeNotice(code), FName("MJOLNIR"), 0) end)
end

function Chat.decodeLine(msg)
    if type(msg) ~= "string" or msg:sub(1, #Chat.LINE) ~= Chat.LINE then return nil end
    local ch, team, index, name, text = msg:sub(#Chat.LINE + 1):match("^([at])|([%a%-]+)|(%-?%d+)|([^|]*)|(.*)$")
    if not ch then return nil end
    index = tonumber(index)
    text = Chat.clean(text)
    if index < -1 and ch == "a" and team == "-" and name == "" then
        text = noticeText(L, index) or text
    end
    return { channel = ch == "t" and "team" or "all", team = (team == "Red" or team == "Blue") and team or nil,
        index = index >= 0 and index or nil, name = name, text = text }
end

--- Whether `who` may send another line at `t` (host): RATE.count lines in
--- any RATE.seconds. `seen` is the match's own table.
function Chat.allow(seen, who, t)
    local list = seen[who] or {}
    seen[who] = list
    for i = #list, 1, -1 do
        if t - list[i] >= Chat.RATE.seconds then table.remove(list, i) end
    end
    if #list >= Chat.RATE.count then return false end
    list[#list + 1] = t
    return true
end

local function jstr(s)
    return '"' .. tostring(s):gsub('[%z\1-\31\127"\\]', function(c)
        if c == '"' then return '\\"' end
        if c == "\\" then return "\\\\" end
        return string.format("\\u%04x", c:byte())
    end) .. '"'
end

local function jopt(s)
    if s == nil or s == "" then return "null" end
    return jstr(s)
end

--- The host's record as the hub's MatchChatLog.
function Chat.encodeRecord(id, code, startedAt, lines)
    local out = {}
    for _, l in ipairs(lines) do
        out[#out + 1] = "{" .. table.concat({
            '"t_ms":' .. string.format("%d", math.max(0, math.floor(l.t_ms or 0))),
            '"index":' .. string.format("%d", l.index or -1),
            '"name":' .. jstr(l.name or "?"),
            '"user_id":' .. jopt(l.userId),
            '"display":' .. jopt(l.display),
            '"team":' .. jopt(l.teamName),
            '"channel":' .. jstr(l.channel == "team" and "team" or "all"),
            '"text":' .. jstr(l.text),
        }, ",") .. "}"
    end
    return "{" .. table.concat({
        '"host_match_id":' .. jstr(id),
        '"map_code":' .. jopt(code),
        '"started_at":' .. string.format("%d", startedAt or 0),
        '"lines":[' .. table.concat(out, ",") .. "]",
    }, ",") .. "}"
end

--------------------------------------------------------------------------------
-- State
--------------------------------------------------------------------------------

local ctx = nil          -- Chat.init's deps
local Commands = nil     -- Scripts/commands.lua, loaded by Chat.init
local suggest = { text = nil, list = {}, tab = nil, shown = 0 } -- the slash command list under the box
local rules = { open = false, channel = nil, agreed = nil, hooked = false } -- the rules panel
local drawSuggestions     -- set below the slash commands; close() clears the list
local W = nil            -- the widget
local nextWidgetTry = 0
local open = nil         -- "all" | "team" while the box is open
local openedAt = 0
local openKey = nil      -- the letter that opened the box, swallowed if it lands in it
local lastKey = {}       -- key -> time, against a bind firing twice
local gameUI = false     -- the game's own SetUIActive, as last set: the pause menu is up
local gateHooked = false
local lines = {}         -- shown lines { name, text, color, team?, at, system? }
local inbox = {}         -- host lines for a client, from the RPC hook
local says = {}          -- client lines for the host, from the RPC hook
local record = nil       -- the host's { lines, seen, dirty, nextWrite, startedAt }
local hinted = false
local dirty = true
local nextDraw = 0
local rowState = {}      -- row -> what it shows now (draw)
local lift = { to = 0, now = 0, at = 0 } -- how far the lines and the box stand above their place

local function valid(o)
    local ok, v = pcall(function() return o and o:IsValid() end)
    return ok and v
end

local function setVisibility(w, v)
    pcall(function() w:SetVisibility(v) end)
end

local function setText(block, text)
    pcall(function() block:SetText(FText(text)) end)
end

--- The pause menu sets this gate when it opens and clears it when it
--- closes: the box stays shut while it is up.
local function gate()
    if gateHooked then return end
    gateHooked = pcall(RegisterHook, "/Script/BlamEngine.BlamInputProcessorLocalPlayerSubsystem:SetUIActive",
        function(_, b)
            local okB, v = pcall(function() return b:get() end)
            if okB then gameUI = v == true end
        end)
end

--- UI-only input with the box focused while typing, game input after.
--- Flushing drops keys held as the mode changes: W held when T opened the
--- box would otherwise walk on.
local function typing(on, focus)
    if Chat.controls then
        if on then Chat.controls.begin(ctx.split and ctx.split()) else Chat.controls.finish() end
    end
    if not on and gameUI then return end -- the pause menu now owns focus
    local pc = ctx.pc()
    if not pc then return end
    pcall(function()
        local wbl = (ctx.resident or StaticFindObject)("/Script/UMG.Default__WidgetBlueprintLibrary")
        if on then
            wbl:SetInputMode_UIOnlyEx(pc, focus, 0, true)
        else
            wbl:SetInputMode_GameOnly(pc, true)
        end
    end)
end

--------------------------------------------------------------------------------
-- The widget
--------------------------------------------------------------------------------

-- ChatSize has 920 units. The panel takes 8 on each side, the message
-- border another 12 + 16. Suggestions have 6 + 10 inset on each side.
local function fitLine(block, budget)
    if ctx.fit then ctx.fit.group(block, budget, 0, 0.5) end
end

local function ensureWidget()
    if valid(W) then return W end
    if ctx.now() < nextWidgetTry then return nil end
    nextWidgetTry = ctx.now() + 2
    W = ctx.createWidget(CLASS, 42)
    if not W then return nil end
    L.bind(W, "chat")
    setVisibility(W, PASS)
    lift.hidden = false
    local fonts = { NormativePro = ctx.font("NormativePro") or false, Oxanium = ctx.font("Oxanium") or false }
    local function face(block, family, typeface, spacing, role)
        if ctx.fit and ctx.fit.type then
            local ok, applied = pcall(ctx.fit.type.apply, block, role, spacing)
            if ok and applied then return end
        end
        local font = fonts[family]
        if not font then return end
        pcall(function()
            local size = block.Font.Size
            block:SetFont({ FontObject = font, TypefaceFontName = FName(typeface), Size = size,
                LetterSpacing = spacing or 0, SkewAmount = 0, OutlineSettings = { OutlineSize = 0 } })
        end)
    end
    for i = 0, Chat.ROWS - 1 do
        face(W["ChatName" .. i], "NormativePro", "Bold", 36, "strong")
        face(W["ChatText" .. i], "NormativePro", "Medium", 24, "body")
        face(W["ChatTag" .. i], "Oxanium", "SemiBold", 120, "heading")
    end
    face(W.ChatChannel, "Oxanium", "SemiBold", 160, "heading")
    face(W.ChatHint, "Oxanium", "Medium", 120, "help")
    rowState = {}
    dirty = true
    lift.now = 0
    ctx.log("chat widget up")
    return W
end

local function setHidden(hidden)
    if hidden ~= lift.hidden and valid(W) then
        setVisibility(W, hidden and COLLAPSED or PASS)
        lift.hidden = hidden
        if not hidden then dirty = true end
    end
end

--- Leave room for the game's medal row. The board occupies the same area
--- as longer chat lines. Hide the passive feed while it is covered, keeping
--- input and the agreement usable, and keep receiving messages as usual.
function Chat.layout(units, board)
    lift.to = units
    setHidden(ctx.hidden() or (board and not open and not rules.open) or false)
end

--- The lines and the box glide to where Chat.layout has them, most of the way
--- in a fifth of a second. Their stack has no name of its own on the widget.
local function glide(t)
    local step = math.min(t - lift.at, 0.1)
    lift.at = t
    if lift.now == lift.to or not valid(W) then return end
    local left = (lift.to - lift.now) * math.exp(-14 * step)
    lift.now = math.abs(left) < 0.5 and lift.to or lift.to - left
    pcall(function() W.ChatPanel:GetParent():SetRenderTranslation({ X = 0, Y = -lift.now }) end)
end

local function draw(t)
    -- Input and the panel glide still run every frame. The message stack
    -- wakes on a change, the start of a fade or a pending avatar retry.
    if not dirty and t < nextDraw then return end
    if not valid(W) then return end
    local wake, index = math.huge, #lines
    for i = Chat.ROWS - 1, 0, -1 do
        local l
        while index > 0 do
            local candidate = lines[index]
            index = index - 1
            if open or t < candidate.at + Chat.SHOW_SECONDS + Chat.FADE_SECONDS then
                l = candidate
                break
            end
        end
        local state = rowState[i] or {}
        rowState[i] = state
        if l then
            local changed = dirty or state.line ~= l
            if changed then
                state.line = l
                setText(W["ChatName" .. i], l.system and "" or (ctx.playerText.display(l.name) .. ":"))
                pcall(function() W["ChatName" .. i]:SetColorAndOpacity({ SpecifiedColor = l.color, ColorUseRule = 0 }) end)
                setText(W["ChatText" .. i], l.system and ctx.playerText.display(l.text) or l.text)
                pcall(function() W["ChatText" .. i]:SetColorAndOpacity({ SpecifiedColor = l.system and GREY or WHITE, ColorUseRule = 0 }) end)
                setVisibility(W["ChatTag" .. i], l.channel == "team" and SHOWN or COLLAPSED)
                setVisibility(W["ChatName" .. i], l.system and COLLAPSED or SHOWN)
                state.avatar, state.nextAvatar = false, nil
            end
            -- The sender's hub avatar, round, as the feed and the board show
            -- it. MJOLNIRLobby may cache the picture after the line arrives,
            -- so a row without one asks again, once a second, for a while.
            if not state.avatar and not l.system and t >= (state.nextAvatar or 0) and t - l.at < 15 then
                state.nextAvatar = t + 1
                local tex = ctx.avatar and ctx.avatar(l.index)
                if tex then
                    state.avatar, changed = true, true
                    pcall(function() W["ChatAvatar" .. i]:SetBrushFromTexture(tex, false) end)
                end
                setVisibility(W["ChatAvatar" .. i .. "Box"], tex and SHOWN or COLLAPSED)
            elseif l.system and state.avatar ~= nil then
                state.avatar = nil
                setVisibility(W["ChatAvatar" .. i .. "Box"], COLLAPSED)
            end
            if not l.system and not state.avatar and state.nextAvatar and state.nextAvatar < l.at + 15 then
                wake = math.min(wake, state.nextAvatar)
            end
            if state.shown ~= true then
                state.shown = true
                setVisibility(W["ChatLine" .. i], SHOWN)
            end
            if changed then fitLine(W["ChatLineBox" .. i], 872) end
            local alpha = 1
            if not open then
                local fade = l.at + Chat.SHOW_SECONDS
                wake = math.min(wake, fade)
                if t > fade then alpha = math.floor((1 - (t - fade) / Chat.FADE_SECONDS) * 50 + 0.5) / 50 end
            end
            if state.alpha ~= alpha then
                state.alpha = alpha
                pcall(function() W["ChatLine" .. i]:SetRenderOpacity(alpha) end)
            end
        elseif state.shown ~= false then
            state.shown, state.line, state.alpha = false, nil, nil
            setVisibility(W["ChatLine" .. i], COLLAPSED)
        end
    end
    dirty, nextDraw = false, wake
end

local function push(l)
    l.at = l.at or ctx.now()
    lines[#lines + 1] = l
    while #lines > Chat.HISTORY do table.remove(lines, 1) end
    dirty = true
end

--------------------------------------------------------------------------------
-- Opening, sending, closing
--------------------------------------------------------------------------------

local function close()
    if not open then return end
    open = nil
    drawSuggestions("")
    suggest.text, suggest.tab = nil, nil
    if valid(W) then
        pcall(function() W.ChatInput:SetText(FText("")) end)
        setVisibility(W.ChatInputBar, COLLAPSED)
        setVisibility(W.ChatHint, COLLAPSED)
        pcall(function() W.ChatPanel:SetBrushColor({ R = 0.005, G = 0.018, B = 0.03, A = 0.0 }) end)
    end
    typing(false)
    dirty = true
end
Chat.close = close

--------------------------------------------------------------------------------
-- The chat rules
--------------------------------------------------------------------------------

local function rulesFile()
    return ctx.dir .. "\\chat_rules.txt"
end

local function agreed()
    if rules.agreed == nil then
        local f = io.open(rulesFile(), "rb")
        local text = f and f:read("*a") or ""
        if f then f:close() end
        rules.agreed = tonumber(text:match("^%s*(%d+)")) == RULES_VERSION
    end
    return rules.agreed
end

local function cursor(on)
    pcall(function() ctx.pc().bShowMouseCursor = on end)
end

local function fitRules(w)
    if not ctx.fit then return end
    -- Body text wraps in the 1080-wide stack. Keep both buttons, their
    -- hit targets and the entire agreement on screen if it grows taller.
    fitLine(w.ChatRulesTitle, 1080)
    fitLine(w.ChatRulesActions, 1080)
    fitLine(w.ChatRulesKeys, 1080)
    ctx.fit.group(w.ChatRules, 2240, 0.5, 0.5, 1, 1344)
end

local openBox -- below: agreeing opens the box the player asked for
local lastHint
local function updateHint(w, force)
    local pad = Chat.controls and Chat.controls.available and Chat.controls.pad or false
    if not force and pad == lastHint then return end
    lastHint = pad
    if rules.open then
        setText(w.ChatRulesKeys, pad and L("chat.rules.pad", "A  SELECT      B  NOT NOW")
            or L("chat.rules.keys", "ENTER  SELECT      ESC  NOT NOW"))
        fitRules(w)
        -- Auto-wrap picks up its allotted width after the first paint.
        rules.measureAt = ctx.now() + 0.1
    elseif open then
        setText(w.ChatHint, pad and L("chat.hint.pad", "D-PAD  MOVE      A  TYPE      RB  SEND      B  CANCEL")
            or L("chat.hint.keys", "ENTER  SEND      ESC  CANCEL      /  COMMANDS      TAB  COMPLETE"))
        fitLine(w.ChatHint, 916)
    end
end

local function hideRules()
    if not rules.open then return end
    rules.open = false
    if valid(W) then setVisibility(W.ChatRules, COLLAPSED) end
    cursor(false)
end

local function agree()
    if not rules.open then return end
    local channel = rules.channel
    local f = io.open(rulesFile(), "wb")
    if f then
        f:write(tostring(RULES_VERSION), "\n")
        f:close()
    end
    rules.agreed = true
    hideRules()
    if Chat.controls then Chat.controls.finish() end
    ctx.log("chat: rules agreed")
    if not openBox(channel, nil) then typing(false) end
end

local function notNow()
    if not rules.open then return end
    hideRules()
    typing(false)
end

--- Clicks on the panel's buttons arrive through the widget's MJ_Event.
local function hookRules()
    if rules.hooked then return end
    rules.hooked = pcall(RegisterHook, CLASS .. ":MJ_Event", function(_, name)
        local okN, event = pcall(function() return name:get():ToString() end)
        if not okN then return end
        ExecuteInGameThread(function()
            if event == "chat_accept" then agree() elseif event == "chat_decline" then notNow() end
        end)
    end)
end

local function rulesText(w)
    setText(w.ChatRulesBody, L("chat.rules.body", "Everything said in match chat is recorded and logged to your player account. Public matches post their chat logs to the MJOLNIR hub with the match, and moderators read the chat when a player is reported."))
    setText(w.ChatRulesList, rulesList())
    setText(w.ChatRulesNote, L("chat.rules.note", "Breaking the rules can get you reported, kicked by the host, and banned from public matches. You can leave chat closed. Nothing you don't send is recorded."))
end

local function channelText(w, channel)
    setText(w.ChatChannel, channel == "team" and L("chat.channel.team", "TEAM") or L("chat.channel.all", "ALL"))
end

local function startHint(pad, teams)
    if pad then
        return teams and L("chat.start.pad_team", "View + D-pad Left to chat, Right for team chat")
            or L("chat.start.pad", "View + D-pad Left to chat")
    end
    return teams and L("chat.start.keys_team", "Press T to chat, Y for team chat")
        or L("chat.start.keys", "Press T to chat")
end

-- Changing languages must not reopen a modal, alter the draft, accept
-- rules, or replay the chat log. The next frame refreshes suggestions.
function Chat.refreshLanguage()
    if hinted then hinted.text = startHint(hinted.pad, hinted.teams) end
    if not valid(W) then return end
    L.bind(W, "chat")
    dirty = true -- a localized team tag can change an existing row's width
    if rules.open then rulesText(W) end
    if open then
        channelText(W, open)
        suggest.text, suggest.tab = nil, nil
    end
    updateHint(W, true)
end

local function showRules(w, channel)
    hookRules()
    rules.open, rules.channel = true, channel
    rulesText(w)
    setVisibility(w.ChatRules, VISIBLE)
    -- The panel takes the keyboard (Enter selects, Esc declines) and shows
    -- the mouse for its buttons; the viewport ignores both meanwhile.
    typing(true, w.ChatRulesAccept)
    updateHint(w, true)
    cursor(true)
end

openBox = function(channel, key)
    if Chat.inputActive() or not ctx.match() or ctx.hidden() then return end
    local w = ensureWidget()
    if not w then return end
    -- Slate can only give focus to a visible control. Opening from the
    -- scoreboard happens before the next HUD layout pass.
    setHidden(false)
    if not agreed() then
        showRules(w, channel)
        return
    end
    gate()
    if channel == "team" and not ctx.teams() then channel = "all" end
    open, openedAt, openKey = channel, ctx.now(), key
    pcall(function() w.ChatInput:SetText(FText("")) end)
    channelText(w, channel)
    pcall(function() w.ChatChannel:SetColorAndOpacity({ SpecifiedColor = channel == "team" and ctx.teamColor() or ACCENT, ColorUseRule = 0 }) end)
    setVisibility(w.ChatInputBar, PASS)
    setVisibility(w.ChatHint, SHOWN)
    pcall(function() w.ChatPanel:SetBrushColor({ R = 0.005, G = 0.018, B = 0.03, A = 0.55 }) end)
    typing(true, w.ChatInput)
    updateHint(w, true)
    pcall(function() w.ChatInput:SetKeyboardFocus() end)
    dirty = true
    return true
end

--- A line from someone on this machine, as the host takes it (`sender` is
--- the platform name, from the controller the line came in on).
local function hostTake(sender, channel, text, senderPc)
    if not record then return end
    local t = ctx.now()
    if not Chat.allow(record.seen, sender, t) then
        if senderPc then sendNotice(senderPc, "rate") end
        return
    end
    local seat = ctx.seatOf(sender) or {}
    if channel == "team" and not ctx.teams() then channel = "all" end
    local l = { channel = channel, team = seat.team, index = seat.index, name = seat.display or sender, text = text }
    if #record.lines < Chat.MAX_RECORD then
        record.lines[#record.lines + 1] = { t_ms = (t - record.startedAt) * 1000, index = seat.index or -1,
            name = ctx.playerText.forHub(sender), userId = seat.userId,
            display = seat.display and ctx.playerText.forHub(seat.display),
            teamName = seat.teamName, channel = channel, text = text }
        record.dirty = true
    end
    local msg = Chat.encodeLine(l)
    local kind = FName("MJOLNIR")
    for _, pc in ipairs(ctx.controllers()) do
        local okN, name = pcall(function() return pc.PlayerState:GetPlayerName():ToString() end)
        local to = okN and ctx.seatOf(name) or {}
        if channel == "all" or to.team == seat.team then
            pcall(function() pc:ClientMessage(msg, kind, 0) end)
        end
    end
    if channel == "all" or ctx.localTeam() == seat.team then
        Chat.show(l)
    end
end

local function send()
    if not open or not valid(W) then return end
    local okT, raw = pcall(function() return W.ChatInput:GetText():ToString() end)
    local channel = open
    close()
    local text = Chat.clean(okT and raw or "")
    if text == "" then return end
    if Commands and Commands.parse(text) then
        Chat.command(text)
        return
    end
    if ctx.isHost() then
        hostTake(ctx.localName() or "Host", channel, text, nil)
    else
        local pc = ctx.pc()
        if pc then pcall(function() pc:ServerExecRPC(Chat.encodeSay(channel, text)) end) end
    end
end

--------------------------------------------------------------------------------
-- Slash commands (Scripts/commands.lua)
--------------------------------------------------------------------------------

local function systemLine(text)
    push({ text = text, color = GREY, system = true })
end

--- What the commands may do, on this machine.
local function commandCx(isHost, remote)
    return {
        isHost = isHost, remote = remote,
        players = ctx.players,
        kick = function(name, ban) ctx.console("mjolnir_auto " .. (ban and "ban " or "kick ") .. name) end,
        unban = function(name) ctx.console("mjolnir_auto unban " .. name) end,
        -- The Lobby says how it went, in this chat (lobbyNotices).
        setPublic = function(on) ctx.console("mjolnir_auto public " .. (on and "on" or "off")) end,
        blam = function(line) Commands.queueBlam(line) end,
        setBots = ctx.setBots,
        botCount = ctx.botCount,
        -- A local summary must never be changed or read by an RPC.
        pve = not remote and ctx.pve or nil,
        voice = not remote and ctx.voice or nil,
        -- The result comes back a minute later, as system lines.
        bench = function() return ctx.bench(function(said) for _, l in ipairs(said) do systemLine(l) end end) end,
        -- The Level Loader opens it once the box has closed.
        sounds = function() ctx.console("mjolnir_sounds"); return {} end,
    }
end

--- A command on the host: from its own box (`pc` nil), or from a client's
--- RPC. The client's seat must be its own: a joiner reads index 0 (the
--- host's) for a few seconds after it is seated (docs/match_stats.md), and
--- /suicide on that index would kill the host.
local function hostCommand(sender, text, pc)
    local who = { name = sender, here = pc == nil }
    if who.here then
        who.index = ctx.localIndex()
    else
        if record and not Chat.allow(record.seen, "cmd:" .. sender, ctx.now()) then return end
        local seat = ctx.seatOf(sender)
        local okI, index = pcall(function() return pc.PlayerState.BlamPlayerStateComponent.BlamAbsolutePlayerIndex end)
        if seat and type(seat.index) == "number" and seat.index ~= ctx.localIndex() and okI and index == seat.index then
            who.index = seat.index
        end
    end
    local ok, answer, notice = pcall(Commands.run, commandCx(who.here, pc ~= nil), who, text)
    if not ok then
        ctx.log("chat command: " .. tostring(answer))
        if pc then return sendNotice(pc, "failed") end
        answer = { noticeText(L, NOTICE.failed) }
    end
    if pc and notice then return sendNotice(pc, notice) end
    for _, line in ipairs(answer) do
        if who.here then
            systemLine(line)
        else
            pcall(function() pc:ClientMessage(Chat.encodeLine({ channel = "all", name = "", index = -1, text = line }),
                FName("MJOLNIR"), 0) end)
        end
    end
end

--- A "/" line from this machine's box. Never chat: not relayed, not
--- recorded.
function Chat.command(text)
    local name = Commands.parse(text)
    local c = Commands.find(name)
    if ctx.isHost() then
        hostCommand(ctx.localName() or "Host", text, nil)
    elseif not c or c.here or c.who == "host" then
        -- Validate unknown and host-only commands through the same localized
        -- error path as the host. Never forward them or local actions.
        for _, line in ipairs(Commands.run(commandCx(false), { here = false }, text)) do systemLine(line) end
    else
        local pc = ctx.pc()
        if pc then pcall(function() pc:ServerExecRPC(Commands.PREFIX .. text) end) end
    end
end

--- The command list under the box, for the text typed so far.
drawSuggestions = function(text)
    if not (valid(W) and Commands) or text == suggest.text then return end
    suggest.text = text
    local names = {}
    -- Every command that names a player names someone else.
    for _, p in ipairs(ctx.players()) do
        if p.index ~= ctx.localIndex() then names[#names + 1] = p.display or p.name end
    end
    table.sort(names)
    -- Tab cycling keeps its list while the text is its own completion.
    if not (suggest.tab and suggest.tab.text == text) then
        suggest.list, suggest.tab = Commands.suggest(text or "", ctx.isHost(), names), nil
    end
    local list = suggest.list
    local n = math.min(#list, Commands.ROWS)
    if (n > 0) ~= (suggest.shown > 0) then setVisibility(W.ChatSuggest, n > 0 and PASS or COLLAPSED) end
    for i = 0, Commands.ROWS - 1 do
        local item = list[i + 1]
        if item then
            setText(W["ChatSugName" .. i], ctx.playerText.display(item.label))
            setText(W["ChatSugHelp" .. i], item.help or "")
            local on = suggest.tab and suggest.tab.i == i + 1
            pcall(function() W["ChatSugRow" .. i]:SetBrushColor(on and { R = 0.12, G = 0.32, B = 0.43, A = 0.9 }
                or { R = 0, G = 0, B = 0, A = 0 }) end)
            setVisibility(W["ChatSugRow" .. i], SHOWN)
            fitLine(W["ChatSugLine" .. i], 884)
        elseif i < suggest.shown then
            setVisibility(W["ChatSugRow" .. i], COLLAPSED)
        end
    end
    suggest.shown = n
end

--- Tab: complete the highlighted suggestion; again, the next one.
local function complete()
    if not (open and valid(W)) or #suggest.list == 0 then return end
    local tab = suggest.tab
    local i = tab and (tab.i % #suggest.list) + 1 or 1
    local text = suggest.list[i].complete
    -- "/kick " wants a player next: the players are the new list. A finished
    -- completion keeps its list, so Tab again moves to the next one.
    suggest.tab = text:sub(-1) ~= " " and { i = i, text = text } or nil
    pcall(function() W.ChatInput:SetText(FText(text)) end)
    suggest.text = nil
end

--- A line to show here (from the host, or the host's own).
function Chat.show(l)
    local color = ctx.colorOf(l.index, l.team)
    push({ name = l.name ~= "" and l.name or nil, index = l.index, text = l.text, color = color, channel = l.channel,
        system = (l.name == nil or l.name == "") })
end

--------------------------------------------------------------------------------
-- The RPC hooks call these (off the game thread's work: they only queue)
--------------------------------------------------------------------------------

--- ServerExecRPC on the host; true when `text` was a chat line or a
--- command.
function Chat.heardSay(pc, text)
    if type(text) ~= "string" then return false end
    local isSay = text:sub(1, #Chat.SAY) == Chat.SAY
    local isCmd = Commands ~= nil and text:sub(1, #Commands.PREFIX) == Commands.PREFIX
    if not (isSay or isCmd) then return false end
    if #says < 32 then says[#says + 1] = { pc = pc, text = text, cmd = isCmd } end
    return true
end

--- ClientMessage on a client; true when `text` was a chat line.
function Chat.heardLine(text)
    if type(text) ~= "string" or text:sub(1, #Chat.LINE) ~= Chat.LINE then return false end
    if #inbox < 32 then inbox[#inbox + 1] = text end
    return true
end

--------------------------------------------------------------------------------
-- Per poll and per frame
--------------------------------------------------------------------------------

local function writeRecord(force)
    if not (record and record.id) then return end
    if not force and (not record.dirty or ctx.now() < record.nextWrite) then return end
    record.dirty, record.nextWrite = false, ctx.now() + 5
    if #record.lines == 0 then return end
    local f = io.open(ctx.dir .. "\\chat_" .. record.id .. ".json", "wb")
    if not f then return end
    f:write(Chat.encodeRecord(record.id, record.code, record.startedUnix, record.lines))
    f:close()
end

local function noticeRevision(mod)
    return mod:GetSharedVariable("MJOLNIR.chatNotice")
end

--- The Lobby's word on this match's listing (/public, /private, its HOST
--- MENU), as system lines: its chat_notice.txt, "<unix time>\t<line>" a
--- line. Lines over 30 s old are another match's.
local function lobbyNotices()
    -- Check once on entry, then only after an append. Without a matching
    -- Lobby or shared variables, keep the original file polling protocol.
    local mod = rawget(_G, "ModRef")
    local revision
    if mod then
        local ok, value = pcall(noticeRevision, mod)
        if ok and type(value) == "string" and value ~= "" then
            if record.notice == value then return end
            revision = value
        end
    end
    local path = (ctx.dir:match("^(.*)\\[^\\]*$") or ctx.dir) .. "\\MJOLNIRLobby\\chat_notice.txt"
    local f, _, err = io.open(path, "rb")
    if not f then
        if err == 2 then record.notice = revision end -- ENOENT; retry other errors
        return
    end
    local text = f:read("*a")
    f:close()
    if not text then return end
    os.remove(path)
    record.notice = revision
    for at, line in text:gmatch("(%d+)\t([^\r\n]+)") do
        if os.time() - tonumber(at) <= 30 then systemLine(line) end
    end
end

--- Each HUD poll, in a match.
function Chat.tick(match)
    gate()
    if ctx.isHost() then
        if not record then
            record = { lines = {}, seen = {}, dirty = false, nextWrite = 0, startedAt = match.startedAt,
                startedUnix = os.time(), code = match.code }
        end
        record.id = record.id or ctx.matchId()
        local heard = says
        if #heard > 0 then says = {} end
        for _, s in ipairs(heard) do
            local okN, sender = pcall(function() return s.pc.PlayerState:GetPlayerName():ToString() end)
            if okN and sender and sender ~= "" then
                if s.cmd then
                    local text = Chat.clean(s.text:sub(#Commands.PREFIX + 1))
                    if Commands.parse(text) then hostCommand(sender, text, s.pc) end
                else
                    local channel, text = Chat.decodeSay(s.text)
                    if channel then hostTake(sender, channel, text, s.pc) end
                end
            end
        end
        if #inbox > 0 then inbox = {} end
        lobbyNotices()
        writeRecord(false)
        if Commands then
            -- First pump installs the console hook. Give it a setup poll
            -- of its own. An actual queued command can still run right away.
            if not record.consolePrepared and (not ctx.takeSetup or ctx.takeSetup()) then
                Commands.prepareBlam()
                record.consolePrepared = true
            end
            Commands.pumpBlam()
        end
    else
        if #says > 0 then says = {} end
        local heard = inbox
        if #heard > 0 then inbox = {} end
        for _, text in ipairs(heard) do
            local l = Chat.decodeLine(text)
            if l and l.text ~= "" then Chat.show(l) end
        end
    end
    if not hinted and not match.second then
        local pad = Chat.controls and Chat.controls.available and Chat.controls.pad
        local teams = ctx.teams()
        hinted = { text = startHint(pad, teams), color = GREY, system = true, pad = pad, teams = teams }
        push(hinted)
    end
    ensureWidget()
    -- The pause menu came up over the box (ESC opens it too): the box goes.
    if gameUI or ctx.hidden() or not valid(W) then
        if open then close() end
        if rules.open then notNow() end
    end
    if rules.open and rules.measureAt and ctx.now() >= rules.measureAt then
        fitRules(W)
        rules.measureAt = nil
    end
end

--- Each frame.
function Chat.frame(t)
    glide(t)
    if Chat.controls and (open or rules.open) and valid(W) then
        if gameUI or ctx.hidden() then
            if rules.open then notNow() else close() end
            return
        end
        local ok, action = pcall(Chat.controls.modal, t, W, rules.open)
        if not ok then
            ctx.log("chat controls: " .. tostring(action))
            action = "cancel"
        end
        if action == "cancel" then
            if rules.open then notNow() else close() end
        elseif action == "agree" then agree()
        elseif action == "done" then send()
        elseif action == "complete" then complete() end
        if open or rules.open then updateHint(W) end
    end
    if open and valid(W) then
        local okT, s = pcall(function() return W.ChatInput:GetText():ToString() end)
        if okT and s then
            -- The letter that opened the box arrives in it a moment later.
            -- Only when it is all there is, and only just after opening: the
            -- letter does not always arrive (the input mode changes under
            -- it), and then a quick first "t" of the message is the player's
            -- ("test" came out "est", 2026-10-17).
            if openKey and t - openedAt < 0.15 and s:lower() == openKey then
                pcall(function() W.ChatInput:SetText(FText("")) end)
                openKey = nil
            elseif openKey and (t - openedAt >= 0.15 or #s > 1) then
                openKey = nil
            elseif #s > Chat.MAX_BYTES then
                pcall(function() W.ChatInput:SetText(FText(Chat.clean(s))) end)
            end
            drawSuggestions(s)
        end
        -- Tab moves Slate's focus on from a text box: take it back.
        pcall(function()
            if not W.ChatInput:HasKeyboardFocus() then W.ChatInput:SetKeyboardFocus() end
        end)
    end
    draw(t)
end

--- The match is over or left: close the box, write and queue the record.
function Chat.finish()
    close()
    if rules.open then
        hideRules()
        typing(false)
    end
    if record then
        record.id = record.id or ctx.matchId()
        writeRecord(true)
        if record.id and #record.lines > 0 then
            ctx.queue("chat", record.id)
            ctx.log(string.format("chat: %d line(s) of %s queued for the hub", #record.lines, record.id))
        end
    end
    record, lines, inbox, says = nil, {}, {}, {}
    hinted = false
    if Chat.controls then Chat.controls.reset() end
    gameUI = false
    W, rowState = nil, {}
    lift.to, lift.now = 0, 0
    dirty = true
end

-- Shared read-only input gate for noninteractive HUD overlays. M must remain
-- ordinary text while chat/rules have focus, and must not open over pause UI.
function Chat.inputActive()
    return open ~= nil or rules.open == true or gameUI == true or (Chat.controls and Chat.controls.busy()) or false
end

--- Whether the game's pause menu is up.
function Chat.menuOpen() return gameUI == true end

--------------------------------------------------------------------------------
-- Keys
--------------------------------------------------------------------------------

local function once(key, fn)
    return function()
        local t = ctx.now()
        if lastKey[key] and t - lastKey[key] < 0.2 then return end
        lastKey[key] = t
        local ok, err = pcall(fn)
        if not ok then ctx.log("chat key: " .. tostring(err)) end
    end
end

--- deps: { dir, playerText, log, now, pc, createWidget, font, resident, takeSetup, match, isHost, teams,
--- teamColor, localTeam, localName, seatOf, colorOf, controllers, matchId,
--- queue, hidden, players, localIndex, console }.
function Chat.init(deps)
    ctx = deps
    -- Keep keyboard chat working through a partial Core/Lobby update.
    local ok, why = pcall(function()
        local mods = assert(deps.dir:match("^(.*)\\[^\\]*$"))
        local core = mods .. "\\MJOLNIRCore\\Scripts\\"
        local controls = dofile(core .. "Controls.lua")
        local keyboard = dofile(core .. "PadKeyboard.lua")
        local hud = dofile(deps.dir .. "\\Scripts\\hud_controls.lua")
        Chat.controls = hud.new(controls, keyboard.new(), controls.menu(mods), {
            blocked = Chat.inputActive, hidden = deps.hidden, maxBytes = Chat.MAX_BYTES,
            chat = openBox, mixer = function() deps.console("mjolnir_sounds") end,
        })
    end)
    if not ok then deps.log("controller chat unavailable: " .. tostring(why)) end
    local okC, loaded = pcall(dofile, deps.dir .. "\\Scripts\\commands.lua")
    if okC and type(loaded) == "table" then
        Commands = loaded
        Commands.initBlam(deps.dir:match("^(.*)\\[^\\]*$") or deps.dir)
    else
        deps.log("chat: slash commands not loaded: " .. tostring(loaded))
    end
    if not (Key and RegisterKeyBind) then return end
    -- UE4SS calls a bind on its own thread, and the box is a widget: a widget
    -- made there is never collected and keeps its level loaded. So a bind only
    -- queues. It fires whatever has focus, so each checks the box first.
    local binds = {
        { Key.T, once("T", function() openBox("all", "t") end) },
        { Key.Y, once("Y", function() openBox("team", "y") end) },
        { Key.HOME, once("HOME", function() openBox("all", nil) end) },
        { Key.RETURN, once("RETURN", function()
            if open then send()
            elseif rules.open then
                -- Losing focus (for example after Alt+Tab) isn't consent.
                if W.ChatRulesDecline:HasKeyboardFocus() then notNow()
                elseif W.ChatRulesAccept:HasKeyboardFocus() then agree()
                else W.ChatRulesDecline:SetFocus() end
            end
        end) },
        { Key.ESCAPE, once("ESCAPE", function() if open then close() elseif rules.open then notNow() end end) },
        { Key.TAB, once("TAB", function() if open then complete() end end) },
    }
    for _, b in ipairs(binds) do
        if b[1] then pcall(RegisterKeyBind, b[1], {}, function() ExecuteInGameThread(b[2]) end) end
    end
end

Chat.SHOWN, Chat.HIDDEN, Chat.VISIBLE = SHOWN, HIDDEN, VISIBLE

return Chat
