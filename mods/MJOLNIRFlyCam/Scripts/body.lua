-- Which third-person body belongs to a pawn. Pure: actors in, actor out.
local Body = {}

Body.REACH = 300    -- cm, summed over the axes: how far to look
-- How far a body already found may be and still be the pawn's: the two share
-- a place. Any wider and a corpse beside the respawn point is kept.
Body.SAME = 50

function Body.near(a, b, limit)
    return a and b and math.abs(a.X - b.X) + math.abs(a.Y - b.Y) + math.abs(a.Z - b.Z) < limit
end

--- Where to look for the pawn's biped: the pawn itself, which the game keeps
--- on it. Not its shadow proxy: only some armor sets have that mesh, and
--- without it (Stone) the body was never found and stayed hidden.
function Body.anchor(pawn)
    local ok, at = pcall(function() return pawn:K2_GetActorLocation() end)
    return ok and at or nil
end

--- The biped nearest `at`, within reach, or nil. By place alone: asking every
--- biped for its owner has crashed the game inside UE4SS.
function Body.nearest(actors, at)
    local best, bestD = nil, Body.REACH
    for _, a in ipairs(actors) do
        pcall(function()
            if not a:IsValid() or not a:GetClass():GetFName():ToString():find("Biped") then return end
            local l = a:K2_GetActorLocation()
            local d = math.abs(l.X - at.X) + math.abs(l.Y - at.Y) + math.abs(l.Z - at.Z)
            if d < bestD then best, bestD = a, d end
        end)
    end
    return best
end

return Body
