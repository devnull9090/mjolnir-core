-- Run from the repository root with Lua 5.4.
-- Exercises mods/MJOLNIRForge/Scripts/ui_theme.lua and browser.lua without a
-- game or UObject cache.
local checks = 0
local function eq(actual, expected, msg)
    checks = checks + 1
    assert(actual == expected, (msg and (msg .. ": ") or "") .. "expected " .. tostring(expected) .. ", got " .. tostring(actual))
end
local function near(actual, expected, eps, msg)
    checks = checks + 1
    eps = eps or 1e-4
    assert(type(actual) == "number" and math.abs(actual - expected) <= eps,
        (msg and (msg .. ": ") or "") .. "expected ~" .. tostring(expected) .. ", got " .. tostring(actual))
end
local function contains(text, part)
    checks = checks + 1
    assert(type(text) == "string" and text:find(part, 1, true), "missing '" .. tostring(part) .. "' in:\n" .. tostring(text))
end

local Theme = assert(loadfile("mods/MJOLNIRForge/Scripts/ui_theme.lua"))()
local Hud = assert(loadfile("mods/MJOLNIRForge/Scripts/hud.lua"))()
local Browser = assert(loadfile("mods/MJOLNIRForge/Scripts/browser.lua"))()

-- 1. Theme color swatches & adaptive glyphs (KB+M, Gamepad Hybrid, Gamepad Reach).
do
    eq(Theme.teamSwatch(0), Theme.TEAM_COLORS[0], "Red team swatch")
    eq(Theme.teamSwatch(8), Theme.TEAM_COLORS[8], "Neutral team swatch")
    eq(Theme.teamSwatch(99), Theme.TEAM_COLORS[8], "Fallback neutral swatch")
    eq(Theme.colorSwatch(-1), Theme.PRIMARY_COLORS[-1], "Default primary swatch")
    eq(Theme.colorSwatch(3), Theme.PRIMARY_COLORS[3], "Orange primary swatch")

    local gGrabKbm = Theme.glyph("grab", "kbm", "hybrid", { grab = "V" })
    eq(gGrabKbm.label, "V")
    eq(gGrabKbm.isPill, false)

    local gGrabHyb = Theme.glyph("grab", "gamepad", "hybrid")
    eq(gGrabHyb.label, "RT")
    eq(gGrabHyb.isPill, false)

    local gGrabReach = Theme.glyph("grab", "gamepad", "reach")
    eq(gGrabReach.label, "A")
    eq(gGrabReach.isPill, true)
    eq(gGrabReach.bg, Theme.C.xboxA, "Xbox A pill is green")

    local gCreateHyb = Theme.glyph("create_menu", "gamepad", "hybrid")
    eq(gCreateHyb.label, "Y")
    eq(gCreateHyb.bg, Theme.C.xboxY, "Xbox Y pill is amber")

    local gCreateReach = Theme.glyph("create_menu", "gamepad", "reach")
    eq(gCreateReach.label, "B")
    eq(gCreateReach.bg, Theme.C.xboxB, "Xbox B pill is red")

    local gInsp = Theme.glyph("inspector", "gamepad", "hybrid")
    eq(gInsp.label, "X")
    eq(gInsp.bg, Theme.C.xboxX, "Xbox X pill is blue")

    local prompts, str = Theme.footerPrompts({
        { action = "ui_confirm", text = "PLACE" },
        { action = "ui_cancel", text = "CLOSE" },
    }, "gamepad", "hybrid")
    eq(#prompts, 2)
    eq(prompts[1].glyph.label, "A")
    eq(prompts[2].glyph.label, "B")
    contains(str, "[A] PLACE")
    contains(str, "[B] CLOSE")
end

-- 2. Theme Wwise audio player: plays native cues & debounces rapid Nav ticks.
do
    local now = 1.0
    local played = {}
    local audio = Theme.createAudio({
        now = function() return now end,
        playSound = function(cue, path)
            played[#played + 1] = { cue = cue, path = path }
            return true
        end,
    })
    eq(audio.play("Open"), true)
    contains(played[#played].path, "UI_Tree_Expand")
    eq(audio.play("Nav"), true)
    now = now + 0.01 -- within 35ms debounce
    eq(audio.play("Nav"), false, "rapid Nav debounced")
    now = now + 0.05
    eq(audio.play("Nav"), true, "Nav fires after debounce")
    eq(audio.play("NonExistentCue"), false)
end

-- 3. Browser category grouping, multi-variant naming, navigation, paging, atomic select+place, audio cues.
do
    local palette = {
        { palette = 0, entry = 0, group = "weap", tag = "assault_rifle", placeable = true, placed = 1, maximum = 8, price = 10, variant = 0 },
        { palette = 0, entry = 1, group = "weap", tag = "sniper_rifle",  placeable = true, placed = 0, maximum = 2, price = 25, variant = 0 },
        { palette = 0, entry = 1, group = "weap", tag = "sniper_rifle",  placeable = false, placed = 2, maximum = 2, price = 25, variant = 1 },
        { palette = 0, entry = 2, group = "weap", tag = "shotgun",       placeable = true, placed = 1, maximum = 4, price = 15, variant = 0 },
        { palette = 0, entry = 3, group = "weap", tag = "energy_sword",  placeable = true, placed = 0, maximum = 1, price = 40, variant = 0 },
        { palette = 0, entry = 4, group = "weap", tag = "rocket_launcher", placeable = true, placed = 0, maximum = 1, price = 50, variant = 0 },
        { palette = 0, entry = 5, group = "weap", tag = "magnum",        placeable = true, placed = 2, maximum = 0, price = 0, variant = 0 },
        { palette = 1, entry = 0, group = "vehi", tag = "warthog",       placeable = true, placed = 1, maximum = 4, price = 100, variant = 0 },
        { palette = 1, entry = 1, group = "vehi", tag = "ghost",         placeable = true, placed = 0, maximum = 4, price = 75, variant = 0 },
    }
    local cats = Browser.buildCategories(palette, Hud)
    eq(#cats, 2, "2 categories: WEAPONS and VEHICLES")
    eq(cats[1].label, "WEAPONS")
    eq(#cats[1].items, 7)
    eq(cats[1].items[3].name, "Sniper Rifle #2", "variant 1 renders #2")
    eq(cats[1].items[3].dllIndex, 2, "0-based DLL index preserved")
    eq(cats[1].items[7].priceText, "FREE")
    eq(cats[2].label, "VEHICLES")
    eq(cats[2].items[1].dllIndex, 7)

    local cues = {}
    local calls = {}
    local uiState = { visible = false, view = nil, hides = 0 }
    local native = {
        select_palette = function(idx, placeNow)
            calls[#calls + 1] = { idx = idx, placeNow = placeNow }
        end,
    }
    local browser = Browser.new({
        theme = Theme,
        hud = Hud,
        audio = { play = function(c) cues[#cues + 1] = c end },
        ui = {
            show = function(_, view) uiState.visible = true; uiState.view = view; return true end,
            hide = function() uiState.visible = false; uiState.hides = uiState.hides + 1 end,
        },
    })

    local state = { forge = "1", player = "0", editing = "1", selected = "7", budget = "1000", spent = "350",
        input_mode = "gamepad", pad_preset = "hybrid" }

    -- Opening syncs to state.selected (index 7 = Warthog in VEHICLES!).
    eq(browser:handleInput("toggle", state, palette, native), true)
    eq(browser:isOpen(), true)
    eq(cues[#cues], "Open")
    local cat, item = browser:currentSelection(palette)
    eq(cat.label, "VEHICLES")
    eq(item.name, "Warthog")

    -- Next category wraps VEHICLES -> WEAPONS, selects dllIndex 0 without placing.
    eq(browser:handleInput("next_tab", state, palette, native), true)
    eq(cues[#cues], "Tab")
    eq(calls[#calls].idx, 0)
    eq(calls[#calls].placeNow, false)

    -- Page down jumps +5 items (1 -> 6 = Rocket Launcher, dllIndex 5).
    eq(browser:handleInput("page_down", state, palette, native), true)
    eq(calls[#calls].idx, 5)
    eq(calls[#calls].placeNow, false)

    -- Up moves to Energy Sword (5 -> 4, dllIndex 4), then view checks budget ratio + gamepad footer.
    eq(browser:handleInput("up", state, palette, native), true)
    eq(calls[#calls].idx, 4)
    eq(browser:sync(state, palette), true)
    eq(uiState.visible, true)
    near(uiState.view.budgetRatio, 0.35, 1e-4)
    eq(uiState.view.inputBadge, "PAD · HYBRID")
    eq(uiState.view.footerPrompts[1].glyph.label, "A")
    eq(uiState.view.footerPrompts[1].text, "PLACE")

    -- Confirming an unplaceable item (index 2, Sniper Rifle #2) is denied and stays open!
    browser.itemIndex = 3
    eq(browser:handleInput("confirm", state, palette, native), "denied")
    eq(cues[#cues], "Denied")
    eq(browser:isOpen(), true)

    -- Confirming in Spartan mode is denied and stays open!
    browser.itemIndex = 1
    local spartanState = { forge = "1", player = "0", editing = "0", selected = "0", budget = "1000", spent = "350" }
    eq(browser:handleInput("confirm", spartanState, palette, native), "denied")
    eq(cues[#cues], "Denied")
    eq(browser:isOpen(), true)

    -- Confirming a placeable item in Monitor mode sends atomic select_palette(0, true) and closes!
    eq(browser:handleInput("confirm", state, palette, native), "placed")
    eq(calls[#calls].idx, 0)
    eq(calls[#calls].placeNow, true, "atomic select+place")
    eq(cues[#cues], "Primary")
    eq(browser:isOpen(), false)

    -- Secondary (X) closes silently and returns "open_inspector" for seamless flip.
    browser:open(state, palette)
    eq(browser:handleInput("secondary", state, palette, native), "open_inspector")
    eq(browser:isOpen(), false)

    -- Leaving Forge auto-closes and collapses UMG widget on sync().
    browser:open(state, palette)
    eq(browser:sync({ forge = "0", player = "-1" }, palette), false)
    eq(browser:isOpen(), false)
    eq(uiState.visible, false)
end

print("Forge object browser & theme: " .. checks .. " checks passed")
