-- The game declares its type in CommonTextStyle defaults. Read each
-- resident style on first use. Never load a HUD package in a menu,
-- change a shared style or retain a transient game widget.
local Type = {}
local styles = {
    ammo = "Hud/Shared/BP_Cradle_MainNumber_TextStyle",
    location = "Hud/MotionTracker/Styles/BP_HUD_MotionTracker_TextStyle",
    timer = "Hud/Countdown/BP_CountdownTimer_Clock_TextStyle",
    countdown = "Hud/Countdown/BP_CountdownTimer_Header_TextStyle",
    prompt = "Hud/Tooltips/BP_Tooltip_InputAction_TextStyle",
    marker = "Shared/Styles/Text/Navpoints/BP_MetUI_Navpoints",
    objective = "Hud/Objectives/BP_ObjectiveTracker_Header_TextStyle",
    title = "Shared/Styles/Text/Header_2/BP_MetUI_Header2_LightBlue",
    heading = "Shared/Styles/Text/Sub_Header/BP_MetUI_Subheader_LightBlue",
    body = "Shared/Styles/Text/Body/BP_MetUI_Body_LightBlue",
    strong = "Shared/Styles/Text/Body_Bold/BP_MetUI_BodyBold_LightBlue",
    help = "Shared/Styles/BP_MeteoriteButton_Rest_Helpbar_TextStyle",
}
local cache = {}
local function valid(o) return o and o:IsValid() end

local function read(role)
    local asset = styles[role]
    if not asset then return end
    local path = "/Game/UI/" .. asset .. ".Default__" .. asset:match("[^/]+$") .. "_C"
    local object = StaticFindObject(path)
    if not valid(object) then return end
    local font = object.Font
    if not valid(font.FontObject) or font.Size <= 0 then return end
    local style = {
        object = object, class = object:GetClass(), size = font.Size,
        font = font.FontObject, face = font.TypefaceFontName, spacing = font.LetterSpacing,
        material = valid(font.FontMaterial) and font.FontMaterial or nil,
        mono = font.bForceMonospaced, width = font.MonospacedWidth,
    }
    if object.bUsesDropShadow then
        local off, shade = object.ShadowOffset, object.ShadowColor
        style.offset = { X = off.X, Y = off.Y }
        style.shade = { R = shade.R, G = shade.G, B = shade.B, A = shade.A }
    end
    return style
end

function Type.get(role)
    local hit = cache[role]
    if hit and valid(hit.object) then return hit end
    local ok, style = pcall(read, role)
    if ok then cache[role] = style; return style end
end

-- For cooked TextBlocks: use the widget's designed point size. Each
-- resizable label gets its own font value. A later fit must not resize
-- another name. Dense columns can limit tracking before shrinking text.
function Type.spec(style, size, tracking)
    return {
        FontObject = style.font, TypefaceFontName = style.face, Size = size,
        LetterSpacing = tracking and math.min(style.spacing, tracking) or style.spacing,
        FontMaterial = style.material, bForceMonospaced = style.mono, MonospacedWidth = style.width,
        SkewAmount = 0, OutlineSettings = { OutlineSize = 0 },
    }
end

function Type.shadow(block, style, size)
    if style and style.offset then
        local offset = style.offset
        if size and size < style.size and offset.Y > 1 then
            -- A subpixel shadow disappears on a small label over bright sand.
            local scale = math.max(.8, size / style.size)
            offset = { X = offset.X * scale, Y = offset.Y * scale }
        end
        block:SetShadowOffset(offset)
        block:SetShadowColorAndOpacity(style.shade)
    end
end

-- Cooked widgets already have their own sizes, colours, clipping and
-- button states. Change only the face unless an effect was requested.
function Type.apply(block, role, tracking, shadow)
    local style = Type.get(role)
    if not style or not valid(block) then return false end
    local size = block.Font.Size
    block:SetFont(Type.spec(style, size, tracking))
    if shadow then Type.shadow(block, Type.get(shadow), size) end
    return true
end

-- For dynamically created labels before AddToViewport, edit only the
-- new block's private Font. Avoid constructing a Slate struct in Lua.
local function prepare(block, role, tracking)
    local style = Type.get(role)
    if not style then return end
    local f = block.Font
    f.FontObject, f.TypefaceFontName = style.font, style.face
    f.LetterSpacing = tracking and math.min(style.spacing, tracking) or style.spacing
    f.bForceMonospaced, f.MonospacedWidth = style.mono, style.width
    f.OutlineSettings.OutlineSize = 0
    if style.material then f.FontMaterial = style.material end
    Type.shadow(block, style, f.Size)
end

function Type.prepare(block, role, tracking)
    pcall(prepare, block, role, tracking)
end

return Type
