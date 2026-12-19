-- Exercise the production grip without UE4SS. Only the first-person
-- render child may change parent. The live actor remains on the pawn.
local Grip = dofile("mods/MJOLNIRHud/Scripts/oddball_grip.lua")
local serial = 0
local function object(label, fields)
    serial = serial + 1
    local o = fields or {}
    o.id, o.label = serial, label
    function o:GetAddress() return self.id end
    function o:IsValid() return not self.gone end
    function o:GetFName() return { ToString = function() return self.label end } end
    return o
end
local skeleton = object("SKEL_SpartansFP")
local idle = object("idle", {Skeleton=skeleton})
local walk = object("moving", {Skeleton=skeleton})
local class = object("SkeletalMeshComponent")
local static, pose = object("StaticMeshComponent"), object("PoseableMeshComponent")
local swordIdle, swordWalk = object("sword idle",{Skeleton=skeleton}), object("sword moving",{Skeleton=skeleton})
local finds, loads, created = 0, 0, 0
local package = object("transient")
function package:GetFullName() return "Package /Engine/Transient" end
local engine = object("engine")
function engine:GetOuter() return package end
function FindFirstOf(label) assert(label=="GameEngine"); return engine end
local assets, pins = {}, {}
local library = object("library")
function library:MakeSoftObjectPath(path) return path end
function library:Conv_SoftObjPathToSoftObjRef(path) return path end
function library:LoadAsset_Blocking(path)
    loads = loads + 1
    if path:find("EnergySword",1,true) then
        assets[path] = path:match("_idle$") and swordIdle or swordWalk
    else
        assets[path] = path:match("_idle$") and idle or walk
    end
    return assets[path]
end
EInternalObjectFlags = { RootSet=1 }
EObjectFlags = { RF_Transient=2 }
function StaticConstructObject(c, outer, key, flags, internal)
    assert(c==class and outer==package and flags==2 and internal==1)
    local pin = object(key, { AnimationData={} })
    function pin:IsA(t) return t==class end
    function pin:HasAnyInternalFlags(t) return t==internal end
    pins["/Engine/Transient." .. key] = pin
    created = created + 1
    return pin
end
function StaticFindObject(path)
    finds = finds + 1
    if path:match("^/Engine/Transient%.") then return pins[path] end
    if path:match("^/Game/Characters/SpartansFP/Weapons/Melee/") then return assets[path] end
    if path == "/Script/Engine.StaticMeshComponent" then return static end
    if path == "/Script/Engine.Default__KismetSystemLibrary" then return library end
    assert(path == "/Script/Engine.SkeletalMeshComponent")
    return class
end
function FName(n) return n end

local pawn, other = object("pawn"), object("remote")
local pc = { Pawn=pawn, IsLocalController=function() return true end }
local x, count, destroyed, warnings = 0, 0, 0, 0
function pawn:GetVelocity() return {X=0,Y=0,Z=0} end
function pawn:K2_GetActorLocation() return {X=x,Y=0,Z=0} end
local mesh = object("gloves", { Skeleton=skeleton })
local source = object("arms", { FirstPersonPrimitiveType=1, visible=true })
local sourceClass = object("BPC_FP_SkeletalMesh_C")
local eye = { X=500, Y=200, Z=12 }
function source:GetClass() return sourceClass end
function source:GetOwner() return pawn end
function source:GetSkinnedAsset() return mesh end
function source:GetNumMaterials() return 1 end
function source:GetMaterial() return "equipped" end
function source:IsVisible() return self.visible end
function source:SetVisibility(value, children) assert(not children); self.visible=value end
function source:K2_GetComponentLocation() return eye end
local root = object("root", { RelativeRotation={Pitch=0,Yaw=-90,Roll=0} })
function root:GetAttachParent() return source end
local skull = object("SK_Skull")
local body = object("Default", { parent=root, socket="None", RelativeLocation={X=1,Y=2,Z=3},
    RelativeRotation={Pitch=2,Yaw=3,Roll=4}, RelativeScale3D={X=1,Y=1,Z=1} })
function body:GetSkinnedAsset() return skull end
function body:GetAttachParent() return self.parent end
function body:GetAttachSocketName() return self.socket end
function body:K2_AttachToComponent(parent, socket)
    self.parent, self.socket = parent, socket
    return true
end
function body:K2_SetRelativeLocationAndRotation(at, rot)
    if self.fail and self.parent ~= root then error("test attachment failure") end
    self.RelativeLocation, self.RelativeRotation = at, rot
end
function body:SetRelativeScale3D(scale) self.RelativeScale3D = scale end
local fp = object("FP skull", { RootComponent=root, owner=pawn, pos=eye })
function fp:GetAttachParentActor() return self.owner end
function fp:K2_GetActorLocation() return self.pos end
function fp:GetComponentByClass(c) assert(c==class); return body end
local actors = { {fp=false, actor=object("world")}, {fp=true, actor=fp} }
local copy
function pawn:AddComponentByClass(c)
    assert(c == class or c == pose)
    count = count + 1
    copy = object("animated")
    function copy:SetVisibility(v) self.visible=v end
    function copy:SetCollisionEnabled(n) assert(n==0) end
    function copy:SetCastShadow(v) assert(not v) end
    function copy:SetOnlyOwnerSee(v) assert(v) end
    function copy:SetFirstPersonPrimitiveType(v) assert(v==1) end
    function copy:SetSkinnedAssetAndUpdate(m) assert(m==mesh) end
    function copy:SetMaterial(i,m) assert(i==0 and m=="equipped") end
    function copy:K2_AttachToComponent(p,s) return p==source and s=="None" end
    function copy:DoesSocketExist(s) return s=="PrimaryWeapon" end
    function copy:PlayAnimation(a,loop) assert(loop); self.clip=a end
    function copy:IsPlaying() return self.clip ~= nil end
    function copy:K2_DestroyComponent()
        assert(not self.gone and body.parent~=self)
        self.gone=true
        destroyed=destroyed+1
    end
    return copy
end
-- A direct join without the menu must never flush the async loader in the
-- frame hook. The settled frontend retains one pair of clips per grip.
Grip.new().tick(0, pc, actors)
assert(count==0 and loads==0)
assert(Grip.preload())
assert(Grip.preload())
assert(loads==4 and created==4, "preloading reuses the pins")
assert(pins["/Engine/Transient.MJOLNIR_Flag_Pin_idle"].AnimationData.AnimToPlay==swordIdle)
assert(pins["/Engine/Transient.MJOLNIR_Flag_Pin_moving"].AnimationData.AnimToPlay==swordWalk)
assert(pins["/Engine/Transient.MJOLNIR_Oddball_Pin_idle"].AnimationData.AnimToPlay==idle)
assert(pins["/Engine/Transient.MJOLNIR_Oddball_Pin_moving"].AnimationData.AnimToPlay==walk)
local grip = Grip.new(function() warnings=warnings+1 end)
local function restored()
    assert(source.visible and body.parent==root and body.socket=="None")
    assert(body.RelativeLocation.X==1 and body.RelativeRotation.Roll==4)
    assert(count==destroyed)
end
fp.owner = other
grip.tick(0,pc,actors)
fp.owner = pawn
fp.pos = { X=540, Y=220, Z=10 }
grip.tick(.1,pc,actors)
assert(count==0, "remote pickups and a functioning native grip are left alone")
fp.pos = eye
grip.tick(.2,pc,actors)
assert(not source.visible and copy.visible and copy.clip==idle)
assert(body.parent==copy and body.socket=="PrimaryWeapon" and body.RelativeRotation.Yaw==-90)
local lookups = finds
x = 10
grip.tick(.3,pc,actors)
assert(copy.clip==walk, "Blam can move the pawn with zero engine velocity")
grip.tick(.301,pc,actors)
assert(copy.clip==walk, "two samples in the same frame keep the pose")
x = 13
grip.tick(.4,pc,actors)
assert(copy.clip==walk, "speed hysteresis")
grip.tick(.5,pc,actors)
assert(copy.clip==idle and count==1 and finds==lookups, "no per-tick spawning or asset searches")
x = 12000
grip.tick(.55,pc,actors)
assert(copy.clip==idle, "teleporting does not start a step")
fp.bHidden = true
grip.tick(.6,pc,actors)
restored()
fp.bHidden = false
grip.tick(.7,pc,actors)
assert(count==2, "pooled pickup")
fp.gone = true
grip.tick(.8,pc,actors)
restored()
fp.gone = false
body.fail = true
grip.tick(1,pc,actors)
restored()
grip.tick(2,pc,actors)
assert(count==3 and warnings==1, "failed attachment unwinds and backs off")
body.fail = false
grip.tick(4,pc,actors)
assert(count==4 and body.parent==copy)
grip.stop()
grip.stop()
restored()
idle.gone = true
grip.tick(75, pc, actors)
assert(loads==4 and count==4, "a lost clip never forces a blocking load on pickup")
restored()

-- LevelLoader dresses the same first-person actor with a pole and cloth.
-- Simulate a late dress, a pending animation, and a pooled pickup.
local function part(label, parent)
    local c = object(label, { StaticMesh=object(label), FirstPersonPrimitiveType=0, visible=true, parent=parent })
    c.GetAttachParent, c.IsVisible, c.SetVisibility = body.GetAttachParent, source.IsVisible, source.SetVisibility
    function c:SetFirstPersonPrimitiveType(v) self.FirstPersonPrimitiveType=v end
    return c
end
local pole = part("SM_CE_Flag",root)
local strip, unrelated = part("Plane",pole), part("Plane",root)
pole.socket, pole.RelativeLocation, pole.RelativeRotation = "None", {X=65,Y=-42,Z=-28}, {Pitch=-10,Yaw=-20,Roll=60}
pole.RelativeScale3D = {X=.7,Y=.7,Z=.7}
pole.GetAttachSocketName, pole.K2_AttachToComponent = body.GetAttachSocketName, body.K2_AttachToComponent
pole.K2_SetRelativeLocationAndRotation, pole.SetRelativeScale3D = body.K2_SetRelativeLocationAndRotation, body.SetRelativeScale3D
local dressed, ready, fail, solves, scans = false, false, false, 0, 0
function fp:K2_GetComponentsByClass(c)
    assert(c==static)
    scans=scans+1
    return dressed and { strip, unrelated, pole } or {}
end
local driver
local solver = { class=pose, ready=function() return ready end }
function solver.attach(hands, anim, meshPart)
    assert(anim.clip==swordIdle and meshPart==pole and not anim.visible)
    driver, solves = anim, solves+1
    meshPart:K2_AttachToComponent(hands,"Grip_R")
    meshPart:SetRelativeScale3D({X=3.0743,Y=3.0743,Z=3.0743})
    if fail then error("test pose failure") end
end
local flag = Grip.new(function() warnings=warnings+1 end,{new=function() return solver end})
body.visible, body.IsVisible, body.SetVisibility = true, source.IsVisible, source.SetVisibility
local function reset()
    restored()
    assert(not flag.pending and pole.parent==root and pole.socket=="None" and pole.RelativeScale3D.Z==.7)
    assert(pole.visible and strip.visible and pole.FirstPersonPrimitiveType==0 and strip.FirstPersonPrimitiveType==0)
    assert(unrelated.visible and unrelated.FirstPersonPrimitiveType==0)
end
fp.owner = other
flag.tick(80,pc,actors)
assert(scans==0 and not flag.carrying, "remote flag is untouched")
fp.owner = pawn
flag.tick(80.1,pc,actors,true)
assert(flag.carrying and not body.visible,"hide the bare skull while the local flag is being dressed")
flag.tick(80.4,pc,actors)
assert(body.visible and not flag.pending,"a missing flag mesh leaves the underlying objective visible")
flag.tick(81,pc,actors,true)
assert(flag.pending and count==4 and not body.visible)
body.visible = true
flag.tick(81.02,pc,actors)
assert(flag.pending and not body.visible,"the game can reshow the skull one frame after equip")
body.bHiddenInGame = true
dressed = true
flag.tick(81.05,pc,actors)
assert(flag.pending and not pole.visible and not strip.visible and unrelated.visible and source.visible)
fp.bHidden = true
flag.tick(81.06,pc,actors)
reset()
assert(not flag.carrying,"the hidden weapon is no longer held")
assert(not body.visible,"the loader owns the hidden skull after dressing")
fp.bHidden = false
flag.tick(82,pc,actors)
assert(flag.pending)
ready = true
flag.tick(82.01,pc,actors)
assert(not flag.pending and pole.parent==copy and pole.socket=="Grip_R" and copy.visible and not source.visible)
assert(pole.visible and strip.visible and pole.FirstPersonPrimitiveType==1 and strip.FirstPersonPrimitiveType==1)
assert(unrelated.FirstPersonPrimitiveType==0 and unrelated.visible)
local bound = scans
x = x+10
flag.tick(82.11,pc,actors)
assert(driver.clip==swordWalk and solves==1 and scans==bound, "walk drives the pose without solving it again")
flag.stop()
reset()
ready = false
flag.tick(83,pc,actors)
flag.tick(83.5,pc,actors)
reset()
assert(warnings==2, "an unevaluated animation returns the fallback pole")
ready, fail = true, true
flag.tick(86,pc,actors)
reset()
fail = false
flag.tick(89,pc,actors)
assert(pole.parent==copy and not source.visible, "retry binds the pooled flag")
flag.stop()
reset()
print("Objective grips: retained clips, late dress, two-hand binding, motion, recovery and release passed")
