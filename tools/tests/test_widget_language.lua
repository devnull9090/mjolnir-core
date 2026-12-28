-- Exercise the shared UMG binding with fields from new and old widget packs.
local core = "mods/MJOLNIRCore"
local Locale = dofile(core .. "/Scripts/Locale.lua")
local language = "es-MX"
local L = Locale.load(core, "auto", function() return language end)

function FText(value)
    return { ToString = function() return value end }
end

local function field(text)
    return {
        text = text, IsValid = function() return true end,
        GetText = function(self) return FText(self.text) end,
        SetText = function(self, value) self.text = value:ToString() end,
        SetHintText = function(self, value) self.hint = value:ToString() end,
    }
end

local lobby = {
    Title = field("MULTIPLAYER"), StartLabel = field("READY"),
    ReportText = field("¡José %1!"), Reason0Label = field("CHEATING"),
    PlayerCardName = field("MULTIPLAYER"), BackLabel = field("BACK"),
    Subtitle = { IsValid = function() error("stale widget") end },
}
local post = {
    Title = field("POST-GAME"), VoteTimer = field("00:18"), KillsH = field("KILLS"),
    Reason0Label = field("CHEATING"), VoteMineText3 = field("YOUR VOTE"),
}
local search = { SearchBox = field("Río"), SelectLabel = field("SELECT") }
local download = { InfoSizeLabel = field("DOWNLOAD"), DownloadLabel = field("DOWNLOAD") }
local chat = { ChatInput = field("¡Sí!"), ChatRulesAcceptLabel = field("I AGREE") }
L.bind(lobby, "lobby")
assert(lobby.Title.text == "MULTIPLAYER")
assert(L.refresh())
for _ = 1, 2 do
    L.bind(lobby, "lobby")
    L.bind(post, "postgame")
    L.bind(search, "mapselect")
    L.bind(download, "download")
    assert(download.InfoSizeLabel.text == "TAMAÑO" and download.DownloadLabel.text == "DESCARGAR")
    L.bind(chat, "chat")
    assert(lobby.Title.text == "MULTIJUGADOR" and lobby.BackLabel.text == "ATRÁS")
    assert(lobby.PlayerCardName.text == "MULTIPLAYER" and lobby.StartLabel.text == "READY")
    assert(lobby.ReportText.text == "¡José %1!" and lobby.ReportText.hint:find("Describe"))
    assert(lobby.Reason0Label.text == "TRAMPAS" and post.Reason0Label.text == "TRAMPAS")
    assert(post.Title.text == "RESULTADOS" and post.VoteTimer.text == "00:18")
    assert(post.KillsH.text == "BAJAS" and post.VoteMineText3.text == "TU VOTO")
    assert(search.SearchBox.hint == "BUSCAR MAPAS" and search.SearchBox.text == "Río")
    assert(search.SelectLabel.text == "SELECCIONAR")
    assert(chat.ChatInput.hint == "Escribe un mensaje" and chat.ChatInput.text == "¡Sí!")
    assert(chat.ChatRulesAcceptLabel.text == "ACEPTO")
end

language = "en"
assert(L.refresh())
L.bind(search, "mapselect")
L.bind(post, "postgame")
assert(search.SearchBox.hint == "SEARCH MAPS" and search.SearchBox.text == "Río")
assert(search.SelectLabel.text == "SELECT" and post.VoteTimer.text == "00:18")
assert(post.Title.text == "POST-GAME" and post.KillsH.text == "KILLS")
print("OK: UMG labels, editable fields, shared groups and live language changes")
