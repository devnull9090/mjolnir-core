-- A resident CommonTextStyle is a shared game object. Reflowing a label
-- must only mutate that label's own font. Run without UE or a game install.
local Type = dofile("mods/MJOLNIRCore/Scripts/HudType.lua")
local checks = 0
local function eq(a, b, why)
    checks = checks + 1
    assert(a == b, ("%s: %s ~= %s"):format(why, tostring(a), tostring(b)))
end
local function valid(self) return not self.retired end
local font, material = { IsValid = valid }, { IsValid = valid }
local function cdo(size, mono, offset)
    return {
        IsValid = valid, GetClass = function() return "StyleClass" end,
        Font = { FontObject = font, TypefaceFontName = "Medium", Size = size, LetterSpacing = 67,
            bForceMonospaced = mono, MonospacedWidth = .75, FontMaterial = material,
            OutlineSettings = {OutlineSize = 0} },
        bUsesDropShadow = offset ~= nil, ShadowOffset = {X = offset, Y = offset},
        ShadowColor = { R = 0, G = 0, B = 0, A = .85 },
    }
end
local ammo = "/Game/UI/Hud/Shared/BP_Cradle_MainNumber_TextStyle.Default__BP_Cradle_MainNumber_TextStyle_C"
local location = "/Game/UI/Hud/MotionTracker/Styles/BP_HUD_MotionTracker_TextStyle.Default__BP_HUD_MotionTracker_TextStyle_C"
local objects = { [ammo] = cdo(37.5, true, .75), [location] = cdo(30, false) }
local finds = 0
function StaticFindObject(path)
    finds = finds + 1
    return objects[path]
end
local numbers = Type.get("ammo")
eq(numbers.class, "StyleClass", "use CommonTextStyle class")
eq(Type.get("ammo"), numbers, "reuse a valid class default")
eq(finds, 1, "one resident lookup")
eq(numbers.font, font, "native font object")
eq(numbers.face, "Medium", "native face")
eq(numbers.material, material, "visor material")
eq(numbers.mono, true, "fixed digit advance")
eq(numbers.width, .75, "advance width")
local words = Type.get("location")
eq(words.mono, false, "proportional labels")
eq(words.offset, nil, "location shadow disabled")
local a, b = Type.spec(numbers, 16, 32), Type.spec(numbers, 19, 95)
eq(a.LetterSpacing, 32, "limit tracking in dense cells")
eq(b.LetterSpacing, 67, "never spread beyond original")
a.Size, a.OutlineSettings.OutlineSize = 1, 1
eq(b.Size, 19, "independent sizes")
eq(b.OutlineSettings.OutlineSize, 0, "independent outline")
eq(numbers.object.Font.Size, 37.5, "untouched original size")
local label = {
    IsValid = valid, Font = { Size = 17, OutlineSettings = { OutlineSize = 1 } },
    SetShadowOffset = function(self, value) self.offset = value end,
    SetShadowColorAndOpacity = function(self, value) self.shade = value end,
    SetFont = function(self, value) self.Font = value end,
}
Type.prepare(label, "location")
eq(label.Font.Size, 17, "dynamic label keeps layout")
eq(label.Font.bForceMonospaced, false, "dynamic proportional name")
eq(label.Font.OutlineSettings.OutlineSize, 0, "remove old border")
eq(label.Font.FontMaterial, material, "use game's shader")
eq(Type.apply(label, "location", nil, "ammo"), true, "apply cross-role shadow")
eq(label.offset.Y, .75, "keep short shadow")
eq(label.shade.A, .85, "keep opacity")
numbers.object.ShadowColor.A = .3
eq(label.shade.A, .85, "no borrowed color struct")
numbers.object.retired = true
objects[ammo] = cdo(27, true, 2)
local fresh = Type.get("ammo")
eq(fresh.object, objects[ammo], "re-resolve after travel")
Type.shadow(label, fresh, 14)
eq(label.offset.Y, 1.6, "small shadow stays legible")
eq(fresh.offset.Y, 2, "scaling leaves cached shadow untouched")
eq(Type.apply(label, "prompt"), false, "missing style preserves fallback")
eq(label.Font.Size, 17, "fallback retains layout")
label.retired = true
eq(Type.apply(label, "ammo"), false, "retired widget skipped")
eq(Type.get("unknown"), nil, "unknown role")
print(("HUD type: %d checks passed"):format(checks))
