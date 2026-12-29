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
local point = object("PointLightComponent")
local static, pose = object("StaticMeshComponent"), object("PoseableMeshComponent")
local swordIdle, swordWalk = object("sword idle",{Skeleton=skeleton}), object("sword moving",{Skeleton=skeleton})
local finds, loads, created = 0, 0, 0
local package = object("transient")
function package:GetFullName() return "Package /Engine/Transient" end
local engine = object("engine")
function engine:GetOuter() return package end
local engineSearches = 0
function FindFirstOf(label)
    assert(label=="GameEngine")
    engineSearches = engineSearches + 1
    return engine
end
local assets, pins = {}, {}
local library = object("library")
function library:Conv_SoftObjectReferenceToObject(path)
    finds = finds + 1
    return pins[path] or assets[path]
end
function library:MakeSoftObjectPath(path) return path end
function library:Conv_SoftObjPathToSoftObjRef(path) return path end
function library:LoadAsset_Blocking(path)
    loads = loads + 1
    if not path:find("/Weapons/",1,true) then
        local name = path:match("%.([^.]+)$")
        assert(path:match("/" .. name .. "%." .. name .. "$"))
        assets[path] = object(name, { Skeleton=name == "SK_SpartansFP_Default" and skeleton or nil })
    elseif path:find("EnergySword",1,true) then
        assets[path] = path:match("_idle$") and swordIdle or swordWalk
    else
        assets[path] = path:match("_idle$") and idle or walk
    end
    return assets[path]
end
EInternalObjectFlags = { RootSet=1 }
EObjectFlags = { RF_Transient=2 }
function StaticConstructObject(c, outer, key, flags, internal)
    assert((c==class or c==static) and outer==package and flags==2 and internal==1)
    local pin = object(key, { AnimationData={} })
    function pin:IsA(t) return t==c end
    function pin:SetSkinnedAssetAndUpdate(m) assert(c==class); self.mesh=m end
    function pin:GetSkinnedAsset() return self.mesh end
    function pin:SetStaticMesh(m) assert(c==static); self.StaticMesh=m end
    function pin:SetMaterial(i,m) self[i]=m end
    function pin:GetMaterial(i) return self[i] end
    function pin:HasAnyInternalFlags(t) return t==internal end
    pins["/Engine/Transient." .. key] = pin
    created = created + 1
    return pin
end
function StaticFindObject(path)
    finds = finds + 1
    if path:match("^/Game/Characters/SpartansFP/Weapons/Melee/") then return assets[path] end
    if path == "/Script/Engine.PointLightComponent" then return point end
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
local function channels(c)
    function c:SetLightingChannels(a,b,d)
        self.LightingChannels = {bChannel0=a,bChannel1=b,bChannel2=d}
    end
    c:SetLightingChannels(true,false,false)
    return c
end
local face = channels(object("face", {StaticMesh=object("SM_Skull"), parent=body, GetAttachParent=body.GetAttachParent}))
local otherSkull = channels(object("another", {StaticMesh=object("SM_Skull"), parent=root, GetAttachParent=body.GetAttachParent}))
function fp:K2_GetComponentsByClass(c) assert(c==static); return { face, otherSkull } end

local light, failLight
local function addLight()
    assert(not light or light.gone, "a second light")
    light = channels(object("fill"))
    light.SetVisibility, light.K2_AttachToComponent = source.SetVisibility, body.K2_AttachToComponent
    light.K2_SetRelativeLocationAndRotation = body.K2_SetRelativeLocationAndRotation
    for _, k in ipairs({"CastShadows","IndirectLightingIntensity","AffectTranslucentLighting","VolumetricScatteringIntensity",
        "InverseExposureBlend","Intensity","AttenuationRadius","SourceRadius","LightColor","SpecularScale"}) do
        light["Set"..k] = function(self,v) self[k]=v end
    end
    if failLight then function light:SetVisibility(v) if v then error("no fill") end end end
    function light:K2_DestroyComponent() assert(not self.gone); self.gone=true end
    return light
end
local function isolated()
    assert(light and light.visible and light:IsValid() and light.parent==source)
    local l = light.LightingChannels
    assert(not l.bChannel0 and not l.bChannel1 and l.bChannel2)
    assert(not light.CastShadows and light.IndirectLightingIntensity==0 and not light.AffectTranslucentLighting)
    assert(light.VolumetricScatteringIntensity==0 and light.InverseExposureBlend==1 and light.Intensity>0)
    assert(not otherSkull.LightingChannels.bChannel2)
end
local copy, plates, originals, brokenPlate = nil, {}, {}
function pawn:K2_GetComponentsByClass(c) assert(c==static); return originals end
function pawn:AddComponentByClass(c)
    if c==point then return addLight() end
    assert(c == class or c == pose or c == static)
    count = count + 1
    local made = channels(object("animated"))
    if c==static then plates[#plates+1]=made else copy=made end
    local copy = made
    function copy:SetVisibility(v) self.visible=v end
    function copy:SetCollisionEnabled(n) assert(n==0) end
    function copy:SetCastShadow(v) assert(not v) end
    function copy:SetOnlyOwnerSee(v) assert(v) end
    function copy:SetFirstPersonPrimitiveType(v) assert(v==1) end
    function copy:SetSkinnedAssetAndUpdate(m) self.mesh=m end
    function copy:GetSkinnedAsset() return self.mesh end
    function copy:SetStaticMesh(m) self.StaticMesh=m; return m.label~=brokenPlate end
    function copy:SetMaterial(i,m) assert(i==0); self.material=m end
    function copy:K2_AttachToComponent(p,s,a,b,d)
        assert(a==2 and b==2 and d==2)
        self.parent, self.socket = p, s
        if c==static then return self.StaticMesh.label=="SM_SpartansFP_"..s.."_Default" end
        return p==source and s=="None"
    end
    function copy:DoesSocketExist(s) return s=="PrimaryWeapon" or s:match("_[LR]$")~=nil end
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
do
    -- A direct CTF join uses the same resident resolver for the flag
    -- pose, component classes and both clips, even when a clip is absent.
    local direct = dofile("mods/MJOLNIRHud/Scripts/oddball_grip.lua")
    local poseModule = dofile("mods/MJOLNIRHud/Scripts/flag_pose.lua")
    local before, clips = finds, 0
    local classes = {
        ["/Script/Engine.SkeletalMeshComponent"] = class,
        ["/Script/Engine.StaticMeshComponent"] = static,
        ["/Script/Engine.PointLightComponent"] = point,
        ["/Script/Engine.PoseableMeshComponent"] = pose,
        ["/Script/Engine.Default__KismetMathLibrary"] = library,
        ["/Script/AnimGraphRuntime.Default__KismetAnimationLibrary"] = library,
    }
    direct.resident = function(path)
        if path:find("/EnergySword/", 1, true) then clips = clips + 1 return nil end
        local result = assert(classes[path], path)
        classes[path] = nil
        return result
    end
    direct.new(nil, poseModule)
    assert(not next(classes) and clips == 2 and finds == before and loads == 0,
        "flag setup must not scan all objects or load a package")
end
assert(Grip.preload())
assert(Grip.preload())
assert(loads==13 and created==11, "preloading reuses all animation and armour pins")
assert(engineSearches==1, "one engine search for all pins")
local set = pins["/Engine/Transient.MJOLNIR_Grip_Arms"]
assert(set.mesh.label=="SK_SpartansFP_Default" and set[0].label=="MI_Chief_Armor_Red" and set[1].label=="MI_Chief_Armor_Blue")
for _, side in ipairs({"L","R"}) do
    for _, part in ipairs({"Wrist","ElbowPart2","ShoulderArmor"}) do
        local socket = part.."_"..side
        assert(pins["/Engine/Transient.MJOLNIR_Grip_"..socket].StaticMesh.label=="SM_SpartansFP_"..socket.."_Default")
    end
end
assert(pins["/Engine/Transient.MJOLNIR_Flag_Pin_idle"].AnimationData.AnimToPlay==swordIdle)
assert(pins["/Engine/Transient.MJOLNIR_Flag_Pin_moving"].AnimationData.AnimToPlay==swordWalk)
assert(pins["/Engine/Transient.MJOLNIR_Oddball_Pin_idle"].AnimationData.AnimToPlay==idle)
assert(pins["/Engine/Transient.MJOLNIR_Oddball_Pin_moving"].AnimationData.AnimToPlay==walk)
local grip = Grip.new(function() warnings=warnings+1 end)
local function restored()
    assert(source.visible and body.parent==root and body.socket=="None")
    assert(body.RelativeLocation.X==1 and body.RelativeRotation.Roll==4)
    assert(count==destroyed and (not light or light.gone))
    assert(not face.LightingChannels.bChannel2)
end
fp.owner = other
grip.tick(0,pc,actors)
fp.owner = pawn
fp.pos = { X=540, Y=220, Z=10 }
grip.tick(.1,pc,actors)
assert(count==0, "remote pickups and a functioning native grip are left alone")
fp.pos = eye
grip.tick(.2,pc,actors)
assert(not source.visible and copy.visible and copy.clip==idle and copy.mesh==mesh and copy.material=="equipped")
isolated()
assert(face.LightingChannels.bChannel2 and copy.LightingChannels.bChannel2)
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
assert(loads==13 and count==4, "a lost clip never forces a blocking load on pickup")
restored()

-- LevelLoader dresses the same first-person actor with a pole and cloth.
-- Simulate a late dress, a pending animation, and a pooled pickup.
local function part(label, parent)
    local c = object(label, { StaticMesh=object(label), FirstPersonPrimitiveType=0, visible=true, parent=parent })
    c.GetAttachParent, c.IsVisible, c.SetVisibility = body.GetAttachParent, source.IsVisible, source.SetVisibility
    function c:SetFirstPersonPrimitiveType(v) self.FirstPersonPrimitiveType=v end
    return channels(c)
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
    return dressed and { strip, unrelated, pole, face, otherSkull } or {}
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
    assert(not pole.LightingChannels.bChannel2, "restore the pole's lighting on drop")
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
assert(pole.LightingChannels.bChannel2 and not strip.LightingChannels.bChannel2, "light only the pole with the gloves")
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
-- The team uniform drives both grip types with the same detailed set.
-- Only the visible hands wear the plates, even on the two-mesh flag.
idle.gone = false
mesh.label = "SK_SpartansFP_MkV_Classic"
local function dressedHands(mat)
    isolated()
    assert(copy.LightingChannels.bChannel2 and copy.LightingChannels.bChannel0)
    assert(copy.mesh==set.mesh and copy.material==mat and copy.visible and not source.visible)
    local sockets, live = {}, 0
    for _, c in ipairs(plates) do
        if c:IsValid() then
            assert(c.LightingChannels.bChannel2 and c.LightingChannels.bChannel0)
            assert(c.parent==copy and c.visible and c.material==mat and not sockets[c.socket])
            sockets[c.socket], live = true, live+1
        end
    end
    assert(live==6, "one plate at each socket on the visible rig")
end
grip.team = "Red"
grip.tick(90,pc,actors)
dressedHands(set[0])
assert(body.parent==copy and copy.clip==idle)
local before, checks = count, finds
grip.tick(90.15,pc,actors)
assert(count==before and finds==checks, "no per-frame armour rebuild")
grip.team = "Blue"
grip.tick(91,pc,actors)
dressedHands(set[1])
grip.stop()
restored()

flag.team = "Blue"
flag.tick(92,pc,actors)
dressedHands(set[1])
assert(not face.LightingChannels.bChannel2 and not driver.LightingChannels.bChannel2)
assert(driver.mesh==set.mesh and driver.material==set[1] and pole.parent==copy)
fp.bHidden = true
flag.tick(93,pc,actors)
fp.bHidden = false
reset()

-- A partial plate failure must unwind the pole and the two temporary
-- components, then bind with the equipped mesh in the very same update.
brokenPlate = "SM_SpartansFP_ElbowPart2_R_Default"
flag.tick(94,pc,actors)
assert(pole.parent==copy and copy.visible and copy.mesh==mesh and copy.material=="equipped")
assert(count==destroyed+2 and warnings==3 and not flag.pending)
flag.stop()
brokenPlate = nil
reset()

-- A missing asset or incompatible skeleton keeps the working animation.
set.mesh.Skeleton = object("other skeleton")
grip.tick(95,pc,actors)
assert(body.parent==copy and copy.mesh==mesh and copy.visible and count==destroyed+1)
grip.stop()
set.mesh.Skeleton = skeleton
restored()
set[1].gone = true
grip.tick(96,pc,actors)
assert(body.parent==copy and copy.mesh==mesh and copy.material=="equipped")
grip.stop()
set[1].gone = false
restored()

-- An equipped, non-Classic set keeps its own material and socket offsets.
-- Never take hidden pieces, another component's gear or unrelated statics.
mesh.label = "SK_SpartansFP_Default"
local function equipped(key, parent, hidden, cls)
    local c = part(key, parent)
    function c:GetClass() return object(cls or "BPC_FP_StaticMesh_C") end
    function c:GetAttachSocketName() return self.socket end
    c.socket, c.bHiddenInGame = key, hidden
    function c:K2_AttachToComponent(p, s, a,b,d)
        assert(s==key and a==0 and b==0 and d==0)
        self.parent=p
        return true
    end
    originals[#originals+1] = c
    return c
end
local wrist = equipped("Wrist_L",source)
local right = equipped("Wrist_R",source)
local hidden = equipped("ElbowPart2_L",source,true)
local remote = equipped("ElbowPart2_R",other)
local unrelatedPart = equipped("ShoulderArmor_L",source,false,"Other_C")
right:SetLightingChannels(false,true,true)
grip.team = nil
grip.tick(97,pc,actors)
assert(wrist.parent==copy and right.parent==copy and copy.material=="equipped" and copy.mesh==mesh)
assert(wrist.LightingChannels.bChannel2 and face.LightingChannels.bChannel2 and not hidden.LightingChannels.bChannel2)
assert(hidden.parent==source and remote.parent==other and unrelatedPart.parent==source)
right.parent = other
grip.stop()
assert(wrist.parent==source and right.parent==other and wrist:IsValid() and right:IsValid())
restored()
assert(not wrist.LightingChannels.bChannel2 and right.LightingChannels.bChannel2 and right.LightingChannels.bChannel1)
failLight = true
grip.tick(98,pc,actors)
assert(body.parent==copy and copy.visible and light.gone, "failure after setting lighting channels preserves the grip")
assert(not wrist.LightingChannels.bChannel2 and not face.LightingChannels.bChannel2)
grip.stop()
restored()
assert(loads==13, "a pickup never loads armour or animation assets")

-- The two original grips survive even if a future update removes part
-- of the optional armour. A later menu pass can recover the complete set.
failLight = false
local fresh = dofile("mods/MJOLNIRHud/Scripts/oddball_grip.lua")
local oldLoad = library.LoadAsset_Blocking
local missing = pins["/Engine/Transient.MJOLNIR_Grip_ShoulderArmor_R"].StaticMesh
missing.gone = true
local missingLoads = 0
function library:LoadAsset_Blocking(path)
    assert(path:find(missing.label, 1, true))
    missingLoads = missingLoads+1
    return nil
end
assert(fresh.preload() and missingLoads==1)
mesh.label = "SK_SpartansFP_MkV_Classic"
local direct = fresh.new()
direct.team = "Red"
direct.tick(99,pc,actors)
assert(body.parent==copy and copy.mesh==mesh and copy.material=="equipped" and missingLoads==1)
direct.stop()
restored()
missing.gone, library.LoadAsset_Blocking = false, oldLoad
assert(fresh.preload() and created==11 and loads==13)
local recovered = fresh.new()
recovered.team = "Red"
local originalSocket, originalPosition, originalRotation = body.socket, body.RelativeLocation, body.RelativeRotation
recovered.tick(100,pc,actors)
dressedHands(set[0])
-- Simulate the game reclaiming the weapon before the next HUD update.
body.parent = other
recovered.tick(100.1,pc,actors)
assert(body.parent==other and source.visible and light.gone and count==destroyed)
assert(not face.LightingChannels.bChannel2)

-- A new CU5 pickup has its animated root two frames before SM_Skull.
-- Start the grip at once and stop checking the actor after the handoff.
body.parent = root
body.socket, body.RelativeLocation, body.RelativeRotation = originalSocket, originalPosition, originalRotation
local faceReady, scansForFace = false, 0
function fp:K2_GetComponentsByClass(c)
    assert(c==static)
    scansForFace = scansForFace+1
    return faceReady and {otherSkull, face} or {otherSkull}
end
recovered.tick(101,pc,actors,true)
dressedHands(set[0])
assert(recovered.pending and body.parent==copy and not face.LightingChannels.bChannel2)
local initialArm = copy
recovered.tick(101.016,pc,actors)
faceReady = true
recovered.tick(101.032,pc,actors)
assert(not recovered.pending and face.LightingChannels.bChannel2 and not otherSkull.LightingChannels.bChannel2)
recovered.tick(101.4,pc,actors)
assert(scansForFace==3 and copy==initialArm and loads==13)
recovered.stop()
assert(not face.LightingChannels.bChannel2 and light.gone)
faceReady = false
recovered.tick(102,pc,actors,true)
recovered.tick(102.4,pc,actors)
assert(not recovered.pending and body.parent==copy and copy.visible, "missing surface never stalls the grip")
recovered.tick(103,pc,actors)
assert(scansForFace==5)
recovered.stop()
assert(source.visible and light.gone and count==destroyed)

-- A drop before the surface is ready cancels the lookup. Even if the
-- same actor is reused straight away it should light only the new grip.
recovered.tick(104,pc,actors,true)
assert(recovered.pending and scansForFace==6)
local released, oldLight = copy, light
fp.bHidden = true
recovered.tick(104.016,pc,actors)
assert(not recovered.pending and released.gone and oldLight.gone and source.visible)
faceReady = true
recovered.tick(104.032,pc,actors)
assert(scansForFace==6 and not face.LightingChannels.bChannel2)
fp.bHidden = false
recovered.tick(104.048,pc,actors,true)
assert(not recovered.pending and scansForFace==7 and face.LightingChannels.bChannel2)
assert(copy~=released and light~=oldLight)
recovered.stop()
assert(not face.LightingChannels.bChannel2 and light.gone and count==destroyed)

-- The notification can arrive before CU5 attaches the new actor to
-- the local pawn. Keep the fast path through the first usable frame.
fp.owner = nil
recovered.tick(105,pc,actors,true)
assert(recovered.pending and source.visible and count==destroyed)
fp.owner = pawn
recovered.tick(105.008,pc,actors)
assert(body.parent==copy and not recovered.pending and face.LightingChannels.bChannel2)
recovered.stop()
restored()
fp.owner = other
recovered.tick(106,pc,actors,true)
recovered.tick(106.21,pc,actors)
assert(not recovered.pending and source.visible and count==destroyed, "an unrelated actor expires")
print("Objective grips: team gloves, native plates, movement, pose, fallback and release passed")
