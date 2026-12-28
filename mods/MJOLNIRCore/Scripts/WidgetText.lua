-- UMG labels in the shipped widgets. Bind by field name so that a player's
-- name, a server title or the contents of a text box can never be mistaken
-- for a message. One entry may cover several fields on the same screen.
local function labels(L)
    return {
        lobby = {
            Subtitle = L("ui.custom_game", "CUSTOM GAME  /  MJOLNIR"),
            Title = L("ui.multiplayer", "MULTIPLAYER"),
            DiscordLabel = L("ui.discord", "JOIN THE DISCORD"),
            StartLabel = L("ui.start", "START GAME"),
            InviteLabel = L("ui.invite", "INVITE FRIENDS"),
            ChangeMapLabel = L("ui.change_map", "CHANGE MAP"),
            ["GameTypeLabel ModeKicker"] = L("ui.mode", "GAME TYPE"),
            ["GameSettingsLabel RulesKicker"] = L("ui.game_settings", "GAME SETTINGS"),
            ListingLabel = L("ui.private", "PRIVATE GAME"),
            ShareCaption = L("ui.share_link", "SHARE LINK"),
            ShareAction = L("ui.copy", "COPY"),
            MaxPlayersCaption = L("ui.max_players", "MAX PLAYERS"),
            FindGamesLabel = L("ui.find", "FIND GAMES"),
            TheaterLabel = L("ui.theater", "THEATER"),
            ["BackLabel HintAct2"] = L("ui.back", "BACK"),
            MapKicker = L("ui.map", "MAP"),
            ["MapTileChange ModeTileChange RulesChange"] = L("ui.change", "CHANGE"),
            RulesNone = L("ui.standard", "STANDARD RULES"),
            PlayersHeading = L("ui.players", "PLAYERS"),
            FFAHeading = L("ui.fireteam", "FIRETEAM"),
            RedHeading = L("ui.red_team", "RED TEAM"),
            BlueHeading = L("ui.blue_team", "BLUE TEAM"),
            UnassignedHeading = L("ui.unassigned", "AWAITING ASSIGNMENT"),
            HintAct0 = L("ui.select", "SELECT"),
            HintAct1 = L("ui.profile", "PLAYER PROFILE"),
            PlayerCardKicker = L("ui.service", "SPARTAN SERVICE RECORD"),
            PlayerCardStatsKicker = L("ui.career", "CAREER RECORD"),
            PlayerCardStatsNote = L("ui.loading", "LOADING..."),
            PlayerCardStat0Label = L("ui.matches", "MATCHES"),
            PlayerCardStat1Label = L("ui.win_rate", "WIN RATE"),
            PlayerCardStat2Label = L("ui.ratio", "K / D"),
            PlayerCardStat3Label = L("ui.top_weapon", "TOP WEAPON"),
            PlayerCardProfileLabel = L("ui.view_profile", "VIEW PROFILE"),
            PlayerCardReportLabel = L("ui.report", "REPORT PLAYER"),
            PlayerCardCloseLabel = L("ui.close", "CLOSE"),
            PlayerCardKickLabel = L("ui.kick", "KICK FROM LOBBY"),
            PlayerCardBanLabel = L("ui.ban", "BAN FROM MY GAMES"),
        },
        report = {
            ReportKicker = L("ui.report_player", "REPORT A PLAYER"),
            ReasonKicker = L("ui.reason", "WHY"),
            Reason0Label = L("ui.cheating", "CHEATING"),
            Reason1Label = L("ui.betrayal", "BETRAYING"),
            Reason2Label = L("ui.harassment", "HARASSMENT"),
            Reason3Label = L("ui.griefing", "GRIEFING / AFK"),
            Reason4Label = L("ui.quitting", "QUITTING"),
            Reason5Label = L("ui.name_avatar", "NAME OR AVATAR"),
            Reason6Label = L("ui.other", "OTHER"),
            DetailKicker = L("ui.what_happened", "WHAT HAPPENED"),
            ReportText = L("ui.report_hint", "Tell the moderators what happened (optional, up to 1000 characters)"),
            ReportSendLabel = L("ui.send_report", "SEND REPORT"),
            ReportCancelLabel = L("ui.cancel", "CANCEL"),
        },
        mapselect = {
            Subtitle = L("ui.custom_game", "CUSTOM GAME  /  MJOLNIR"),
            ["Title HintAct0"] = L("ui.select_map", "SELECT MAP"),
            SearchBox = L("ui.search_maps", "SEARCH MAPS"),
            SearchClearLabel = L("ui.clear", "CLEAR"),
            FilterGameCaption = L("ui.game", "GAME"),
            ["FilterGameValue FilterSourceValue FilterInstalledValue"] = L("ui.all", "ALL"),
            FilterSourceCaption = L("ui.source", "SOURCE"),
            FilterInstalledCaption = L("ui.show", "SHOW"),
            ListCount = L("ui.maps", "MAPS"),
            SelectLabel = L("ui.select", "SELECT"),
            ["BackLabel HintAct1"] = L("ui.back", "BACK"),
            Status = L("ui.confirm_map", "CHOOSE A MAP AND GAME TYPE   /   SELECT TO CONFIRM"),
        },
        gametype = {
            Subtitle = L("ui.custom_game", "CUSTOM GAME  /  MJOLNIR"),
            Title = L("ui.select_type", "SELECT GAME TYPE"),
            ListCount = L("ui.available", "AVAILABLE FOR THIS MAP"),
            ModeKicker = L("ui.mode", "GAME TYPE"),
            VariantKicker = L("ui.choose_variant", "CHOOSE A VARIANT"),
            MapKicker = L("ui.current_map", "CURRENT MAP"),
            MapHint = L("ui.map_hint", "Game types shown are available for this map."),
            ["SelectLabel HintAct0"] = L("ui.select", "SELECT"),
            ["BackLabel HintAct1"] = L("ui.back", "BACK"),
            Status = L("ui.confirm_type", "CHOOSE A GAME TYPE   /   SELECT TO CONFIRM"),
        },
        settings = {
            Subtitle = L("ui.custom_game", "CUSTOM GAME  /  MJOLNIR"),
            Title = L("ui.game_settings", "GAME SETTINGS"),
            ResetLabel = L("ui.reset", "RESET"),
            ["BackLabel HintAct1"] = L("ui.done", "DONE"),
            HintAct0 = L("ui.change", "CHANGE"),
        },
        findgames = {
            Subtitle = L("ui.multiplayer_sub", "MULTIPLAYER  /  MJOLNIR"),
            Title = L("ui.find", "FIND GAMES"),
            ["FilterTypeCaption HeadTypeLabel InfoTypeLabel"] = L("ui.mode_column", "GAME TYPE"),
            ["FilterTypeValue FilterMapValue"] = L("ui.all", "ALL"),
            ["FilterMapCaption HeadMapLabel InfoMapLabel"] = L("ui.map", "MAP"),
            FilterFullLabel = L("ui.hide_full", "HIDE FULL"),
            FilterMatchLabel = L("ui.hide_playing", "HIDE IN MATCH"),
            FilterHaveLabel = L("ui.my_maps", "MAPS I HAVE"),
            CodeBox = L("ui.code_hint", "JOIN WITH CODE"),
            ["CodeJoinLabel JoinLabel"] = L("ui.join", "JOIN"),
            ListCount = L("ui.public", "PUBLIC GAMES"),
            HeadNameLabel = L("ui.server", "SERVER"),
            HeadPlayersLabel = L("ui.players_column", "PLAYERS"),
            InfoPlayersLabel = L("ui.players", "PLAYERS"),
            ["HeadPingLabel InfoPingLabel"] = L("ui.ping", "PING"),
            HeadStateLabel = L("ui.status", "STATUS"),
            InfoRegionLabel = L("ui.region", "REGION"),
            InfoVersionLabel = L("ui.version", "VERSION"),
            QuickJoinLabel = L("ui.quick_join", "QUICK JOIN"),
            RefreshLabel = L("ui.refresh", "REFRESH"),
            ["BackLabel HintAct1"] = L("ui.back", "BACK"),
            HintAct0 = L("ui.join_game", "JOIN GAME"),
        },
        theater = {
            Subtitle = L("ui.films", "SAVED FILMS  /  MJOLNIR"),
            Title = L("ui.theater", "THEATER"),
            FilterAllLabel = L("ui.all_films", "ALL FILMS"),
            FilterMpLabel = L("ui.multiplayer", "MULTIPLAYER"),
            FilterForgeLabel = L("ui.forge", "FORGE"),
            FilterSharedLabel = L("ui.on_hub", "ON HUB"),
            ["FilterBookmarkedLabel StatBookmarksLabel"] = L("ui.bookmarks", "BOOKMARKS"),
            SearchBox = L("ui.search_films", "SEARCH MAP, FILE, DATE"),
            SearchClearLabel = L("ui.clear", "CLEAR"),
            RefreshLabel = L("ui.refresh", "REFRESH"),
            HeadMap = L("ui.head_map", "MAP / MODE / RECORDED"),
            HeadDuration = L("ui.length", "LENGTH"),
            HeadSize = L("ui.size", "SIZE"),
            HeadHub = L("ui.status", "STATUS"),
            StatDurationLabel = L("ui.duration", "DURATION"),
            StatSizeLabel = L("ui.file_size", "FILE SIZE"),
            StatTierLabel = L("ui.hub_tier", "HUB TIER"),
            StatPlayersLabel = L("ui.players", "PLAYERS"),
            StatFileLabel = L("ui.file_name", "FILE NAME"),
            ["PlayFilmLabel HintAct0"] = L("ui.play_film", "PLAY FILM"),
            ShareFilmLabel = L("ui.share_film", "SHARE TO HUB"),
            OpenHubLabel = L("ui.open_hub", "OPEN ON HUB"),
            ["BackLabel HintAct2"] = L("ui.back", "BACK"),
            HintAct1 = L("ui.share", "SHARE"),
        },
        postgame = {
            Subtitle = L("ui.custom_game", "CUSTOM GAME  /  MJOLNIR"),
            Title = L("ui.postgame", "POST-GAME"),
            ResultsKicker = L("ui.standings", "FINAL STANDINGS"),
            TabLabel0 = L("ui.overview", "OVERVIEW"),
            TabLabel1 = L("ui.scoreboard", "SCOREBOARD"),
            TabLabel2 = L("ui.timeline", "TIMELINE"),
            MineKicker = L("ui.your_medals", "YOUR MEDALS"),
            MedalsH = L("ui.medals", "MEDALS"),
            ResultsHint = L("ui.report_hint_player", "SELECT A PLAYER TO REPORT THEM"),
            ChartKicker = L("ui.score_chart", "SCORE OVER TIME"),
            BarsKicker = L("ui.kill_chart", "KILLS A MINUTE"),
            VoteKicker = L("ui.next", "NEXT GAME"),
            ["VoteTimer HintAct0"] = L("ui.vote", "VOTE"),
            ["VoteTagText0 VoteTagText1 VoteTagText2 VoteTagText3"] = L("ui.again", "PLAY AGAIN"),
            ["VoteMineText0 VoteMineText1 VoteMineText2 VoteMineText3"] = L("ui.your_vote", "YOUR VOTE"),
            ReplayKicker = L("ui.replay", "THEATER REPLAY"),
            ShareReplayLabel = L("ui.share_replay", "SHARE REPLAY"),
            StartLabel = L("ui.start_now", "START NOW"),
            ["LobbyLabel HintAct1"] = L("ui.lobby", "LOBBY"),
        },
        columns = {
            NameH = L("ui.player", "PLAYER"),
            ScoreH = L("ui.score", "SCORE"),
            KillsH = L("ui.kills", "KILLS"),
            AssistsH = L("ui.assists", "ASSISTS"),
            DeathsH = L("ui.deaths", "DEATHS"),
        },
        download = {
            Subtitle = L("ui.multiplayer_sub", "MULTIPLAYER  /  MJOLNIR"),
            Title = L("ui.download_map", "DOWNLOAD MAP"),
            Kicker = L("ui.missing_map", "MAP NOT INSTALLED"),
            InfoAuthorLabel = L("ui.author", "BY"),
            InfoRatingLabel = L("ui.rating", "RATING"),
            InfoDownloadsLabel = L("ui.downloads", "DOWNLOADS"),
            InfoSizeLabel = L("ui.download_size", "DOWNLOAD"),
            ["DownloadLabel HintAct0"] = L("ui.download", "DOWNLOAD"),
            InfoVersionLabel = L("ui.version", "VERSION"),
            InfoModesLabel = L("ui.game_types", "GAME TYPES"),
            ["CancelLabel HintAct1"] = L("ui.cancel", "CANCEL"),
            Status = L("ui.download_note", "MAPS COME FROM MJOLNIRCORE.COM, SIGNED BY THEIR AUTHORS AND CHECKED BEFORE THEY INSTALL"),
        },
        chat = {
            ["ChatTag0 ChatTag1 ChatTag2 ChatTag3 ChatTag4 ChatTag5 ChatTag6 ChatTag7 ChatTag8 ChatTag9"] = L("ui.team_tag", "[TEAM]"),
            ChatChannel = L("ui.all", "ALL"),
            ChatInput = L("ui.say", "Say something"),
            ChatRulesTitle = L("ui.rules", "MATCH CHAT IS MODERATED"),
            ChatRulesAcceptLabel = L("ui.agree", "I AGREE"),
            ChatRulesDeclineLabel = L("ui.not_now", "NOT NOW"),
        },
        feed = {
            RespawnLabel = L("ui.respawn", "RESPAWN IN"),
            ScoreLeftLabel = L("ui.red", "RED"),
            ScoreTargetLabel = L("ui.to", "TO"),
            ScoreRightLabel = L("ui.blue", "BLUE"),
        },
        scoreboard = {
            BoardLabel = L("ui.match_standings", "MULTIPLAYER  /  MATCH STANDINGS"),
            Title = L("ui.slayer", "SLAYER"),
            BoardHint = L("ui.release", "RELEASE TAB / VIEW TO RETURN"),
        },
        podium = {
            BrandSub = L("ui.summary", "MULTIPLAYER // POST-GAME SUMMARY"),
            Place1 = L("ui.first", "1ST"),
            Place2 = L("ui.second", "2ND"),
            Place3 = L("ui.third", "3RD"),
            SkipText = L("ui.continue", "CONTINUE"),
            ScoresText = L("ui.scoreboard", "SCOREBOARD"),
        },
        tactical = {
            Eyebrow = L("ui.operations", "UNSC  /  FIELD OPERATIONS"),
            Title = L("ui.tactical", "TACTICAL OVERVIEW"),
            Mode = L("ui.warfare", "PELICAN WARFARE"),
            ScoreTitle = L("ui.control", "CONTROL SCORE"),
            ObjectivesTitle = L("ui.sites", "CAPTURE SITES"),
            LegendTitle = L("ui.legend", "FIELD SYMBOLS"),
            LegendText0 = L("ui.friends", "YOU / TEAMMATES"),
            LegendText5 = L("ui.base", "TEAM BASE"),
            IntelNote = L("ui.vehicles", "FRIENDLY + AVAILABLE VEHICLES"),
        },
        warfare = {
            ["Zone0State Zone1State Zone2State"] = L("ui.neutral", "NEUTRAL"),
        },
    }
end

local hints = { SearchBox = true, CodeBox = true, ReportText = true, ChatInput = true }
local function set(screen, name, value, original, previous)
    local w = screen[name]
    if not w or not w:IsValid() then return end
    if hints[name] then
        w:SetHintText(FText(value))
        return
    end
    -- Dynamic painters can already own a field by the time a screen is
    -- adopted, e.g. the vote timer, selected filter or a controller hint.
    local current = w:GetText():ToString()
    if current == original or current == previous then w:SetText(FText(value)) end
end

return function(L)
    local original, active, previous
    L.onChange(function()
        previous, active = active or previous, nil
    end)
    return function(screen, kind)
        -- The cooked defaults are already English. On a runtime switch back
        -- to English we must also restore the previously translated labels.
        if L.language == "en" and not previous then return end
        original = original or labels(L.english())
        active = active or labels(L)
        local function bind(group)
            for fields, value in pairs(active[group] or {}) do
                local prior = previous and previous[group][fields]
                for name in fields:gmatch("%S+") do
                    -- A client with an older .pak can lack individual fields.
                    pcall(set, screen, name, value, original[group][fields], prior)
                end
            end
        end
        bind(kind)
        if kind == "lobby" or kind == "postgame" then bind("report") end
        if kind == "scoreboard" or kind == "postgame" then bind("columns") end
    end
end
