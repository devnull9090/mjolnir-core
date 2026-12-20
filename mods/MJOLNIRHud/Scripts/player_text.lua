-- Identical in MJOLNIRHud and MJOLNIRLobby, which ship independently.
-- Keep display fallbacks out of roster keys, messages and saved results.
local Text = {}

-- CU5's menu faces cover many scripts, but lack the mathematical alphabets
-- used for styled Discord names. Each style repeats the same alphabet.
-- The older Letterlike Symbols fill holes in the Latin ranges.
local letters = {
    ["ℂ"]="C", ["ℊ"]="g", ["ℋ"]="H", ["ℌ"]="H", ["ℍ"]="H", ["ℎ"]="h",
    ["ℐ"]="I", ["ℑ"]="I", ["ℒ"]="L", ["ℕ"]="N", ["ℙ"]="P", ["ℚ"]="Q",
    ["ℛ"]="R", ["ℜ"]="R", ["ℝ"]="R", ["ℤ"]="Z", ["ℨ"]="Z", ["ℬ"]="B",
    ["ℭ"]="C", ["ℯ"]="e", ["ℰ"]="E", ["ℱ"]="F", ["ℳ"]="M", ["ℴ"]="o",
}
local latin = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
local greek = {}
for letter in ("ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΘΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂εθκφρπ"):gmatch("[^\128-\191][\128-\191]*") do
    greek[#greek + 1] = letter
end

local function plain(char)
    -- U+1D400..U+1D7FF share the first two UTF-8 bytes (F0 9D).
    local a, b = char:byte(3, 4)
    local cp = 0x1D400 + (a - 0x90) * 64 + (b - 0x80)
    if cp < 0x1D6A4 then
        local i = (cp - 0x1D400) % #latin + 1
        return latin:sub(i, i)
    elseif cp == 0x1D6A4 then return "ı"
    elseif cp == 0x1D6A5 then return "ȷ"
    elseif cp >= 0x1D6A8 and cp < 0x1D7CA then return greek[(cp - 0x1D6A8) % #greek + 1]
    elseif cp == 0x1D7CA then return "Ϝ"
    elseif cp == 0x1D7CB then return "ϝ"
    elseif cp >= 0x1D7CE then return tostring((cp - 0x1D7CE) % 10) end
end

function Text.display(name)
    if type(name) ~= "string" then return name end
    if name:find("\226\132", 1, true) then name = name:gsub("\226\132[\128-\191]", letters) end
    if name:find("\240\157", 1, true) then name = name:gsub("\240\157[\144-\159][\128-\191]", plain) end
    return name
end

-- Hub player-name limits count UTF-16 code units. A byte slice could cut
-- a valid name short or leave a partial UTF-8 character in the request.
function Text.forHub(name)
    if #name <= 64 then return name end
    local units = 0
    for at in name:gmatch("()[^\128-\191]") do
        units = units + (name:byte(at) >= 0xF0 and 2 or 1)
        if units > 64 then return name:sub(1, at - 1) end
    end
    return name
end

return Text
