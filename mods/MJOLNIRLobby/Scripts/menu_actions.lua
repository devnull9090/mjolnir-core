-- Focus order and existing MJ_Event names in build_mjolnir_ui.py.
-- A section is a useful destination for LB/RB or Page Up/Down. Within a
-- section Slate moves focus. Include the container that hides a row when
-- the button itself stays Visible (older UI packages omit some controls).
local pages = {}
local page, section
local function group(name)
    if name then page = {}; pages[name] = page end
    section = {}
    page[#page + 1] = section
end

local function button(key, action, parent, preview, leave, scroll)
    section[#section + 1] = {
        key = key, action = action or key:lower(), parent = parent,
        preview = preview, leave = leave, scroll = scroll, section = #page,
    }
    return section[#section]
end

local function field(key)
    section[#section + 1] = { key = key, text = true, section = #page }
end

local function list(key, count, action, hover, scroll, parent)
    for i = 0, count - 1 do
        button(key .. i, action .. ":" .. i, parent and parent .. i,
            hover and hover .. "hover:" .. i, hover and hover .. "unhover:" .. i, scroll)
    end
end

group("lobby")
button("Start")
button("Invite")
button("ChangeMap")
button("GameType")
button("GameSettings")
button("Listing")
button("Share", "share_copy", "ShareRow")
button("ShareShow", "share_show", "ShareRow")
button("MaxPlayersDown", "maxdown", "MaxPlayersRow")
button("MaxPlayers", nil, "MaxPlayersRow")
button("MaxPlayersUp", "maxup", "MaxPlayersRow")
button("FindGames")
button("Theater")
button("Back")
group()
button("MapTile", "changemap")
button("ModeTile", "gametype")
button("RulesButton", "gamesettings")
group()
for _, side in ipairs({ "FFA", "Red", "Blue", "Unassigned" }) do
    for i = 0, 15 do
        local id = side .. ":" .. i
        button(side .. "PlayerBtn" .. i, "roster_click:" .. id, side .. "PlayerRow" .. i,
            nil, nil, "RosterScroll")
    end
end
group()
button("Discord")
button("LogoButton", "logo")

group("card")
button("PlayerCardProfile", "pcard_profile")
button("PlayerCardReport", "pcard_report")
button("PlayerCardClose", "pcard_close")
group()
button("PlayerCardVoice", "pcard_voice")
group()
button("PlayerCardKick", "pcard_kick", "PlayerCardHostActions")
button("PlayerCardBan", "pcard_ban", "PlayerCardHostActions")

group("report")
list("Reason", 7, "reason")
group()
field("ReportText")
button("ReportSend", "report_send")
button("ReportCancel", "report_cancel")

group("mapselect")
list("Map", 80, "map", "", "MapList")
group()
list("Mode", 7, "mode", "mode")
group()
list("Variant", 5, "variant", "v")
group()
button("Select")
button("Back")
group()
field("SearchBox")
button("SearchClear", "search_clear")
for _, key in ipairs({ "Game", "Source", "Installed" }) do button("Filter" .. key, "filter:" .. key:lower()) end

group("gametype")
list("Mode", 7, "mode", "")
group()
list("Variant", 5, "variant", "v")
group()
button("Select")
button("Back")

group("settings")
list("Page", 5, "page")
button("Reset")
button("Back")
group()
for i = 0, 11 do
    local row = "Row" .. i
    local hover = "hover:" .. i
    button(row .. "Prev", "prev:" .. i, row, hover).column = "Prev"
    button(row .. "Pick", "row:" .. i, row, hover).column = "Pick"
    button(row .. "Next", "next:" .. i, row, hover).column = "Next"
end

group("findgames")
list("Game", 40, "game", "", "GameList")
group()
button("Join")
button("QuickJoin")
button("Refresh")
button("Back")
group()
field("CodeBox")
button("CodeShow", "code_show", "CodeBar")
button("CodeJoin", "code_join", "CodeBar")
group()
for _, key in ipairs({ "Type", "Map", "Full", "Match", "Have" }) do button("Filter" .. key, "filter:" .. key:lower()) end
group()
for _, key in ipairs({ "Name", "Map", "Type", "Players", "Ping", "State" }) do button("Head" .. key, "sort:" .. key:lower()) end

group("theater")
list("FilmRow", 48, "film", "film_", "FilmScroll")
group()
button("PlayFilm", "play")
button("ShareFilm", "share")
button("OpenHub", "open_hub")
button("Back")
group()
for _, key in ipairs({ "All", "Mp", "Forge", "Shared", "Bookmarked" }) do button("Filter" .. key, "filter:" .. key:lower()) end
group()
field("SearchBox")
button("SearchClear", "search_clear")
button("Refresh")

group("postgame")
list("Vote", 4, "vote", nil, nil, "VoteRow")
group()
list("Tab", 3, "tab")
group()
list("RowButton", 18, "row", nil, "Rows", "Row")
group()
button("ShareReplay", "share_replay")
button("Start")
button("Lobby")

group("download")
button("Download")
button("Cancel")

for _, name in ipairs({ "mapselect", "gametype", "settings", "findgames", "theater", "postgame", "download" }) do
    page = pages[name]
    group()
    button("LogoButton", "logo")
end
return pages
