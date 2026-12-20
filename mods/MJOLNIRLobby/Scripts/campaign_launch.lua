-- Shared by the in-game Lobby and the launcher's standalone replay helper.
-- Attach these functions to the caller's own UI module in its Lua state.
return function(UI)
    local CAMPAIGN_MODE = 0      -- E_CampaignMode: the campaign's scenario list and save slot
    local DIFFICULTY_NORMAL = 1

    -- The controller and campaign helpers already exist at PRESS ENTER TO START.
    -- Starting then travels to the UE world but never starts its Blam mission.
    -- Observe the stock main menu once, after its login/profile initialization.
    -- Keep that observation behind our screens and during post-game voting, but
    -- clear it if the stock title screen is activated again (for example logout).
    function UI.startupReady()
        local title = UI.liveWidget("WBP_TitleMenu_C", function(w)
            return w:IsVisible() and w:IsActivated()
        end)
        if UI.valid(title) then
            UI.startupComplete = false
            return false
        end
        local menu = UI.liveWidget("WBP_MainMenu_C", function(w) return w:IsVisible() end)
        if UI.valid(menu) then UI.startupComplete = true end
        return UI.startupComplete == true
    end

    --- True while CU5's GPU shader / PSO precompilation is still running on the
    --- main menu, plus the remaining count when readable.
    function UI.shadersCompiling()
        local okSub, remaining = pcall(function()
            local sub = FindFirstOf("MeteoriteInstallPSOProgressSubsystem")
            if not UI.valid(sub) then return nil end
            return tonumber(sub.PSOProgress)
        end)
        if okSub and remaining and remaining > 0 then
            return true, remaining
        end
        local menu = UI.liveWidget("WBP_MainMenu_C", function(w) return w:IsVisible() end)
        if UI.valid(menu) then
            local okBusy, busy = pcall(function()
                local out = {}
                menu:ArePSOsOrInstallBusy(out)
                return out.NewParam == true
            end)
            if okBusy and busy then
                return true, nil
            end
        end
        return false, 0
    end

    UI.GM_HELPERS = "/Game/UI/Frontend/GameModeMenus/BPFL_GameModeMenuHelpers.Default__BPFL_GameModeMenuHelpers_C"
    UI.GM_HELPERS_CLASS = "/Game/UI/Frontend/GameModeMenus/BPFL_GameModeMenuHelpers.BPFL_GameModeMenuHelpers_C"
    UI.CAMPAIGN_DA = "/Game/Blueprints/Campaign/DA_FirstPlayableCampaign.DA_FirstPlayableCampaign"

    --- Prepare CU5 GameModeSetup (BP_CampaignSetup) or CU4 CampaignSetup without
    --- pushing interactive UI screens.
    function UI.prepareCampaignLaunch(pc, helpers, table_, mapCode, slot)
        local gm = StaticFindObject(UI.GM_HELPERS)
        if not UI.valid(gm) and UI.ensureClass then
            UI.ensureClass(UI.GM_HELPERS_CLASS)
            gm = StaticFindObject(UI.GM_HELPERS)
        end
        local row = FName(mapCode)
        if UI.valid(gm) and gm.SetCampaignMode ~= nil then
            local gmOut = {}
            local okMode = pcall(function() gm:SetCampaignMode(pc, CAMPAIGN_MODE, pc, gmOut) end)
            local gmSetup = okMode and gmOut.CampaignSetup or nil
            if UI.valid(gmSetup) then
                local daOut = {}
                pcall(function() gmSetup:GetCampaignDataAssetForMode(daOut) end)
                local da = daOut.CampaignDataAsset
                if not UI.valid(da) then da = StaticFindObject(UI.CAMPAIGN_DA) end
                if not UI.valid(da) then return false, "no campaign data asset" end
                local okFields, errFields = pcall(function()
                    gmSetup.CampaignDataAsset = da
                    gmSetup.Difficulty = DIFFICULTY_NORMAL
                    gmSetup.InsertionPoint = slot or 0
                    gmSetup.IsLASO = false
                    gmSetup.ScoringEnabled = false
                    gmSetup.ScenarioRow.ScenarioName = mapCode
                end)
                if not okFields then
                    return false, "could not prepare campaign setup: " .. tostring(errFields)
                end
                pcall(function()
                    helpers:SetClientLobbyMission(table_, row, pc)
                    helpers:SetClientLobbyDifficulty(DIFFICULTY_NORMAL, pc)
                end)
                local clOut = {}
                local okCL = pcall(function() gmSetup:CanLoadLevel(clOut) end)
                if okCL and clOut.CanLoad == false then
                    return false, "engine refused to load " .. tostring(mapCode)
                end
                return true, { cu5 = true, gm = gm, setup = gmSetup, pc = pc }
            end
        end

        helpers:SetCampaignMode(pc, CAMPAIGN_MODE, pc)
        local out = {}
        helpers:GetCampaignSetup(pc, pc, out)
        local setup = out.CampaignSetup
        if not UI.valid(setup) then return false, "no campaign setup" end
        helpers:SelectedMission(pc, setup, table_, row, pc, {})
        helpers:SelectedDifficulty(pc, setup, DIFFICULTY_NORMAL, pc)
        helpers:SelectedInsertionPoint(pc, setup, slot or 0, pc)
        helpers:SetClientLobbyMission(table_, row, pc)
        helpers:SetClientLobbyDifficulty(DIFFICULTY_NORMAL, pc)
        return true, { cu5 = false, helpers = helpers, setup = setup, pc = pc }
    end

    function UI.beginCampaignCountdown(launch)
        if launch.cu5 then
            launch.gm:StartCountdown(launch.pc, launch.pc)
        else
            launch.helpers:StartCountdown(launch.setup, launch.pc)
        end
    end
end
