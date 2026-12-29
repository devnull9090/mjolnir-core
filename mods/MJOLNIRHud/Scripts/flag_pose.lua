-- CU5 has a closed-hand clip for a handle, but no two-handed flag carry.
-- Fit the equipped Spartan's arms once at pickup, as in warfare_grips.lua.
-- The hidden clip's socket drives the whole rig while walking. No per-frame
-- bone writes and no changes to the pawn's animation graph.
local FlagPose = {}
local COMPONENT, WORLD = 1, 0
local FINGERS = {"IndexFinger", "MiddleFinger", "RingFinger", "PinkyFinger", "ThumbFinger"}
local function vec(x,y,z) return { X=x, Y=y, Z=z } end
local function add(a,b,s) return vec(a.X+b.X*s, a.Y+b.Y*s, a.Z+b.Z*s) end
local function sub(a,b) return add(a,b,-1) end
local function unit(a)
    local size = math.sqrt(a.X*a.X+a.Y*a.Y+a.Z*a.Z)
    assert(size > 0.001, "degenerate flag axis")
    return vec(a.X/size,a.Y/size,a.Z/size)
end
local function cross(a,b)
    return vec(a.Y*b.Z-a.Z*b.Y, a.Z*b.X-a.X*b.Z, a.X*b.Y-a.Y*b.X)
end

-- Component-space centimetres, forward / right / up. Leave the reticle and
-- radar clear. Put the cloth seam a centimetre past the high hand.
local RIGHT, LEFT = vec(53,24,-15), vec(69,-21,-5.5)
local AXIS = unit(sub(LEFT, RIGHT))
local CLOTH = vec(0.75,0,1)
-- mesh_rewrite centres the bounds, including the asymmetric finial.
-- The tube runs through local X = -2.3 cm (gen_ce_level.py FLAG_MESH).
-- Offset the mesh pivot along the X axis of MakeRotFromZY so the tube
-- itself passes through the curled fingers of both hands.
local X = unit(cross(CLOTH, AXIS))
local Y = cross(AXIS, X)
-- The sword curl is narrowest at the little fingers. Seat the thicker
-- handle in the palm, clear of the first joint of each finger.
local SHAFT = add(add(add(LEFT, AXIS, 1), X, 0.3), Y, -1.45)
local ORIGIN = add(SHAFT, X, 2.3)
local SCALE = 3.0743 -- CE flag mesh's world scale (gen_ce_level.py)
local function gripFrame(left)
    local z = left and sub(RIGHT, LEFT) or sub(LEFT, RIGHT)
    z = unit(z)
    local x = unit(cross(vec(-1,0,0), z))
    local y = cross(z, x)
    local angle = math.rad(left and -78 or 74)
    local cos, sin = math.cos(angle), math.sin(angle)
    local u = add(vec(x.X*cos,x.Y*cos,x.Z*cos), y, sin)
    local v = add(vec(y.X*cos,y.Y*cos,y.Z*cos), x, -sin)
    -- Mirror the fingers of the closed right fist for the opposite hand.
    if left then u = vec(-u.X,-u.Y,-u.Z) end
    return { center=left and LEFT or RIGHT, x=u, y=v, z=z }
end
local FRAMES = { R=gripFrame(false), L=gripFrame(true) }

local function solve(mesh, side, hand, mathLib, animLib)
    local frame = FRAMES[side]
    local function goal(key)
        local h = hand[key]
        -- The pole is wider than the sword handle. Centre it in the curl.
        return add(add(add(frame.center,frame.x,h.X-0.25),frame.y,h.Y+1.55),frame.z,h.Z)
    end
    local function bone(key) return FName(key .. "_" .. side) end
    local function at(n) return mesh:GetBoneLocationByName(n,COMPONENT) end
    local function rotate(n,delta)
        local rotation = mesh:GetBoneTransformByName(n,COMPONENT).Rotation
        local q = mathLib:Multiply_QuatQuat(delta, rotation)
        mesh:SetBoneRotationByName(n,mathLib:Quat_Rotator(q),COMPONENT)
    end
    local function aim(n,child,direction)
        rotate(n,mathLib:Quat_FindBetweenVectors(sub(at(child),at(n)),direction))
    end
    local function palm(forward,across)
        return mathLib:Conv_RotatorToQuaternion(mathLib:MakeRotFromXY(forward,across))
    end

    local shoulder, elbow, wrist = bone("Shoulder"), bone("Elbow"), bone("Wrist")
    local start, target = at(shoulder), goal("Wrist")
    local bend = add(start,vec(0,side == "R" and 44 or -44,-46),1)
    local joint, tip = {}, {}
    animLib:K2_TwoBoneIK(start,at(elbow),at(wrist),bend,target,joint,tip,false,1,1)
    aim(shoulder,elbow,sub(joint,start))
    aim(elbow,wrist,sub(tip,at(elbow)))

    local from = palm(sub(at(bone("MiddleFinger1")),at(wrist)),
        sub(at(bone("IndexFinger1")),at(bone("PinkyFinger1"))))
    local to = palm(sub(goal("MiddleFinger1"),target),sub(goal("IndexFinger1"),goal("PinkyFinger1")))
    rotate(wrist,mathLib:Multiply_QuatQuat(to,mathLib:Quat_Inversed(from)))
    for _, finger in ipairs(FINGERS) do
        for i=1,3 do
            local a, b = finger..i, finger..(i+1)
            aim(bone(a),bone(b),sub(goal(b),goal(a)))
        end
    end
end

function FlagPose.new(resident)
    resident = resident or StaticFindObject
    local mathLib = resident("/Script/Engine.Default__KismetMathLibrary")
    local animLib = resident("/Script/AnimGraphRuntime.Default__KismetAnimationLibrary")
    local class = resident("/Script/Engine.PoseableMeshComponent")
    local socket, wrist = FName("PrimaryWeapon"), FName("Wrist_R")
    local self = { class=class }

    -- PlayAnimation queues evaluation. Wait for the hand to close around
    -- the socket before sampling, even if two HUD updates run in one frame.
    function self.ready(driver)
        local base = driver:GetSocketTransform(socket,WORLD)
        local p = mathLib:InverseTransformLocation(base,driver:GetSocketLocation(wrist))
        return (p.X-5.22)^2 + (p.Y-7.88)^2 + (p.Z-1.28)^2 < 1
    end

    function self.attach(pose, driver, pole)
        local base = driver:GetSocketTransform(socket,WORLD)
        local hand = {}
        local function sample(key)
            local n = FName(key.."_R")
            assert(driver:GetBoneIndex(n) >= 0, "missing flag grip bone " .. key)
            hand[key] = mathLib:InverseTransformLocation(base,driver:GetSocketLocation(n))
        end
        sample("Wrist")
        for _, finger in ipairs(FINGERS) do
            for i=1,4 do sample(finger..i) end
        end
        pose:CopyPoseFromSkeletalComponent(driver)
        solve(pose,"R",hand,mathLib,animLib)
        solve(pose,"L",hand,mathLib,animLib)

        -- The socket's world cache can still describe the *previous* pose
        -- this frame. Compute the offset in the just-solved grip directly.
        local grip = FName("Grip_R")
        assert(pose:DoesSocketExist(grip), "missing flag grip socket")
        local bone = pose:GetBoneTransformByName(grip,COMPONENT)
        local rotation = mathLib:MakeRotFromZY(AXIS,CLOTH)
        local offset = mathLib:InverseTransformLocation(bone,ORIGIN)
        local relative = mathLib:InverseTransformRotation(bone,rotation)
        assert(pole:K2_AttachToComponent(pose,grip,2,2,2,false) ~= false)
        pole:K2_SetRelativeLocationAndRotation(offset,relative,false,{},false)
        pole:SetRelativeScale3D(vec(SCALE,SCALE,SCALE))
        assert(pose:K2_AttachToComponent(driver,socket,1,1,1,false) ~= false)
    end
    return self
end

return FlagPose
