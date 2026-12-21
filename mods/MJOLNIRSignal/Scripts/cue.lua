-- A small objective using stock UMG. One widget per world, hidden between runs.
local Cue = {}
local root, owner, panel, title, task, range, generation
local function color(r, g, b)
    return { R = r, G = g, B = b, A = 1 }
end

local cyan = color(.12, .77, 1)
local amber = color(1, .57, .09)
local white = color(.95, .97, 1)

local function build(pc)
    local lib = StaticFindObject("/Script/UMG.Default__WidgetBlueprintLibrary")
    root = lib:Create(pc, StaticFindObject("/Script/UMG.UserWidget"), pc)
    local tree = root.WidgetTree
    local function widget(cls, id)
        return StaticConstructObject(StaticFindObject("/Script/UMG." .. cls), tree, FName("Signal" .. id))
    end
    local function label(id, size, tint)
        local text = widget("TextBlock", id)
        local font = text.Font
        font.TypefaceFontName, font.Size = FName("Bold"), size
        text:SetFont(font)
        text:SetColorAndOpacity({ SpecifiedColor = tint, ColorUseRule = 0 })
        text:SetShadowOffset({ X = 1, Y = 1 })
        text:SetShadowColorAndOpacity({ R = 0, G = 0, B = 0, A = .5 })
        return text
    end
    local canvas = widget("CanvasPanel", "Canvas")
    tree.RootWidget = canvas
    panel = widget("Border", "Accent")
    panel:SetPadding({ Left = 7, Right = 0, Top = 0, Bottom = 0 })
    local slot = canvas:AddChildToCanvas(panel)
    slot:SetAutoSize(true)
    slot:SetPosition({ X = 135, Y = 158 })
    local backing = widget("Border", "Background")
    backing:SetBrushColor({ R = .008, G = .023, B = .04, A = .91 })
    backing:SetPadding({ Left = 38, Top = 22, Right = 38, Bottom = 25 })
    panel:SetContent(backing)
    local lines = widget("VerticalBox", "Text")
    backing:SetContent(lines)
    title, task, range = label("Title", 26, amber), label("Task", 39, white), label("Range", 34, cyan)
    lines:AddChildToVerticalBox(title)
    local row = widget("HorizontalBox", "Row")
    lines:AddChildToVerticalBox(row):SetPadding({ Top = 6 })
    row:AddChildToHorizontalBox(task)
    local r = row:AddChildToHorizontalBox(range)
    r:SetVerticalAlignment(2)
    r:SetPadding({ Left = 44 })
    root:SetVisibility(1)
    root:AddToViewport(83)
    owner = pc:GetWorld():GetAddress()
end

function Cue.hide()
    generation = {}  -- don't let a previous completion timer hide the next objective
    if root and root:IsValid() then root:SetVisibility(1) end
end

function Cue.distance(cm)
    range:SetText(FText(string.format("%.1f m", cm / 100)))
end

function Cue.show(pc, cm, problem)
    Cue.hide()
    if owner ~= pc:GetWorld():GetAddress() or not (root and root:IsValid()) then build(pc) end
    if not root:IsInViewport() then root:AddToViewport(83) end
    local accent = (cm or problem) and amber or cyan
    panel:SetBrushColor(accent)
    title:SetColorAndOpacity({ SpecifiedColor = accent, ColorUseRule = 0 })
    local caption = problem and "CHECK SETUP" or (cm and "OBJECTIVE" or "COMPLETE")
    title:SetText(FText("SIGNAL    /    " .. caption))
    task:SetText(FText(problem or (cm and "Approach the drone" or "Relay launched")))
    range:SetVisibility(cm and 3 or 1)
    if cm then
        Cue.distance(cm)
    else
        local id = generation
        ExecuteInGameThreadWithDelay(problem and 5000 or 2800, function()
            if generation == id then Cue.hide() end
        end)
    end
    root:SetVisibility(3) -- hit-test invisible
end

return Cue
