-- Real panel lifecycle and mixer with a cooked-widget stand-in and no files.
local now, keys, pad, nextTick, route, mouseEvent, changes = 1, 0, 0, nil, nil, nil, 0
local function noop() end
local function valid() return true end
local focus
local function widget()
    return {
        GetValue = function(self) return self.v end, SetValue = function(self, v) self.v = v end,
        SetText = function(self, s) self.label = s end, SetVisibility = function(self, n) self.visibility = n end,
        AddToViewport = noop, SetIsEnabled = noop, IsValid = valid,
        SetRenderOpacity = noop, SetNavigationRuleBase = function(_, _, rule) assert(rule == 3) end,
        AddChildToCanvas = function() return { SetSize = noop } end,
        HasKeyboardFocus = function(self) return focus == self end,
        SetFocus = function(self) focus = self end,
    }
end
local panel = setmetatable(widget(), { __index = function(self, k) self[k] = widget() return self[k] end })
local uiOnly, shared = false, {}
local lib = {
    IsValid = valid, LoadClassAsset_Blocking = function() return widget() end,
    MakeSoftClassPath = noop, Conv_SoftClassPathToSoftClassRef = noop, Create = function() return panel end,
    SetInputMode_UIOnlyEx = function(_, _, w) uiOnly, focus = true, w end, SetInputMode_GameOnly = function() uiOnly = false end,
}
local detected
local locale = dofile("mods/MJOLNIRCore/Scripts/Locale.lua").load("mods/MJOLNIRCore", "auto", function()
    return detected
end)
local env = setmetatable({
    MJOLNIRLocale = locale,
    ModRef = { GetSharedVariable = function(_, k) return shared[k] end, SetSharedVariable = function(_, k, v) shared[k] = v end },
    os = { getenv = noop, clock = function() return now end }, StaticFindObject = function() return lib end,
    StaticConstructObject = widget,
    FText = function(s) return s end, ExecuteInGameThreadWithDelay = function(_, fn) nextTick = fn end,
    ExecuteInGameThread = function(fn) fn() end,
    RegisterHook = function(_, fn) mouseEvent = fn end,
    package = { loadlib = function(_, name)
        assert(name == "mjolnir_ui_input")
        return function(r) route = r; return pad, keys, 0 end
    end },
}, { __index = _G })
env._G = env
function env.dofile(path) return assert(loadfile(path, "t", env))() end
local Mixer = env.dofile("mods/MJOLNIRLevelLoader/Scripts/mixer.lua")
local sounds = {}
for i = 1, 13 do sounds[i] = { source = "sound\\bed" .. i .. "\\audio" } end
local current = { worldName = "test", level = { environment = { sounds = { background = sounds } } } }
local pc = widget()
local mix = Mixer.new({
    mods = "mods", Current = current, split = function() return false end, Log = function(s) assert(not s:match("mix: .-%.lua:"), s) end,
    getPlayerController = function() return pc end, getCamera = noop, applyMix = function() changes = changes + 1 end,
    retainUIClass = function(_, cls) return cls end,
})
local function tick(p, k)
    pad, keys, now = p or 0, k or 0, now + .14
    local f = assert(nextTick)
    nextTick = nil
    f()
end
local function click(event)
    mouseEvent(nil, { get = function() return { ToString = function() return event end } end })
end
mix.show()
assert(mix.open and uiOnly and nextTick and route == 0)
assert(mix.anchor and focus == mix.anchor and focus ~= panel.Done, "no accidental footer activation")
assert(shared["MJOLNIR.controls.owner"] == "mixer")
assert(panel.Row0Name.label:find("^>") and panel.Hint.label:find("PGUP"))
tick(4)
assert(mix.levels["*"] == -1 and changes == 1 and panel.Hint.label:find("LB/RB"))
tick(4)
assert(changes == 1)
tick()
tick(0, 8)
assert(mix.levels["*"] == 0 and changes == 2)
tick(512)
assert(mix.page == 2 and mix.index == 1 and panel.Row2.visibility == 1)
tick(1)
assert(mix.index == 2, "wrap only visible sliders")
local key = mix.rows[2].item.key
panel.Row1Slider.v = 0
tick()
assert(mix.levels[key] == Mixer.MUTE)
tick(8)
assert(mix.levels[key] == Mixer.DB_MIN, "back from mute in one step")
tick(4)
assert(mix.levels[key] == Mixer.MUTE)
tick(16384)
assert(mix.confirm and mix.levels[key] == Mixer.MUTE)
tick()
tick(0, 16384)
assert(mix.confirm and mix.levels[key] == Mixer.MUTE, "F1 cannot confirm X")
tick()
tick(16384)
assert(mix.confirm and mix.levels[key] == Mixer.MUTE, "X cannot confirm F1")
tick()
tick(16384)
assert(not mix.confirm and next(mix.levels) == nil)
panel.Row1Slider.v = Mixer.toSlider(-5)
panel.Prev:SetFocus()
click("prev")
assert(focus == mix.anchor, "return focus after using mouse buttons")
assert(mix.page == 1 and mix.levels[key] == -5, "flush late drag before paging")
panel.Row0Slider.v = Mixer.toSlider(3)
tick(0, 8192)
assert(not mix.open and not uiOnly and not nextTick)
assert(mix.levels["*"] == 3, "save a final mouse change on Escape")
assert(shared["MJOLNIR.controls.owner"] == "")
click("next")
assert(mix.page == 1, "late callbacks cannot operate a closed mixer")
-- A locale change on reopen also updates the cached item list. Tag paths
-- and pending slider values are unchanged.
assert(panel.Title.label == "SOUNDS" and panel.Row0Name.label:find("ALL SOUNDS"))
detected = "es-419"
pc.bShowMouseCursor = true
mix.show()
assert(panel.Title.label == "SONIDOS" and panel.DoneLabel.label == "LISTO")
assert(panel.Row0Name.label:find("TODOS LOS SONIDOS") and panel.MapLine.label:find("13 SONIDOS"))
assert(panel.Row1Kind.label == "DE FONDO" and panel.Hint.label:find("RESTABLECER TODO"))
assert(mix.levels[key] == -5 and mix.levels["*"] == 3)
assert(Mixer.words(Mixer.MUTE) == "SILENCIO")
tick()
current.worldName = "new"
tick()
assert(not uiOnly and not mix.open and not nextTick)
assert(pc.bShowMouseCursor, "restore the previous cursor setting")
local source = "sound\\cue_ñ"
current.level = { environment = { sounds = {
    emitters = { { source = source }, { source = source } },
    details = { { source = source, period = { 4, 7 } } },
} } }
mix.show()
assert(panel.MapLine.label:find("1 SONIDO  /") and panel.Row1Name.label == "CUE Ñ")
assert(mix.rows[2].item.key == source and panel.Row1Kind.label == "2 LUGARES  /  INTERMITENTE, 4-7 S")
tick(16384)
assert(panel.Hint.label:find("PRESIONA X DE NUEVO"))
tick()
tick(8192)
assert(not mix.open and not uiOnly)
print("mixer: pad and keyboard navigation, repeat, mute, last page, reset, mouse, cancel and travel passed")
