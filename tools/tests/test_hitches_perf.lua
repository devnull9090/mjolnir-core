-- Hitches logger buffering and work-variable throttling test.
local clockVal = 1.0
local openCount, writes, sharedGets, workStr = 0, {}, 0, ""

local function eq(a, b, msg)
    if a ~= b then
        error(string.format("%s: expected %s, got %s", msg or "mismatch", tostring(b), tostring(a)))
    end
end

local env = setmetatable({
    os = {
        clock = function() return clockVal end,
        date = function(fmt) return (fmt == "%H:%M:%S ") and "12:00:00 " or "== 2026-12-09 12:00:00 V4H ==" end,
        remove = function() end,
        rename = function() end,
    },
    io = {
        open = function(_, mode)
            if mode == "rb" then return nil end
            openCount = openCount + 1
            return {
                write = function(_, ...)
                    local parts = { ... }
                    writes[#writes + 1] = table.concat(parts)
                end,
                close = function() end,
            }
        end,
    },
    ModRef = {
        GetSharedVariable = function(_, key)
            if key == "MJOLNIR.work" then sharedGets = sharedGets + 1 end
            return workStr
        end,
        SetSharedVariable = function(_, key, val)
            if key == "MJOLNIR.work" then workStr = val end
        end,
    },
}, { __index = _G })
env._G = env

local Hitches = assert(loadfile("mods/MJOLNIRHud/Scripts/hitches.lua", "t", env))()
local logged = {}
Hitches.init({ log = function(m) logged[#logged + 1] = m end, file = "fake_hitches.log" })

local mockPawn = {
    IsValid = function() return true end,
    K2_GetActorLocation = function() return { X = 1000, Y = 500, Z = 100 } end,
}
local mockPc = {
    GetAddress = function() return 0xAAA end,
    Pawn = mockPawn,
    PlayerCameraManager = {
        GetCameraLocation = function() return { X = 1, Y = 2, Z = 3 } end,
        GetCameraRotation = function() return { Yaw = 45 } end,
    },
}
local wrappers = 0
local mockCtx = { get = function() wrappers = wrappers + 1 return mockPc end }

-- Entering world writes header synchronously once.
Hitches.poll(mockPc, "V4H")
eq(openCount, 1, "map entry flushes header once")
local getsBefore = sharedGets
local remote = { GetAddress = function() return 0xBBB end }
local primary, address, other = Hitches.frame({ get = function() return remote end }, clockVal)
assert(not primary and address == 0xBBB and other == remote, "share the wrapper without timing a remote tick")

-- 70 smooth 10 ms frames build the rolling median; GetSharedVariable only runs every 30 frames.
for _ = 1, 70 do
    clockVal = clockVal + 0.010
    primary, address, other = Hitches.frame(mockCtx, clockVal)
    assert(primary == mockPc and address == 0xAAA and not other)
end
eq(sharedGets - getsBefore, 2, "only periodic 30-frame work collections during smooth play")
eq(openCount, 1, "smooth frames do not touch hitches.log")

-- A 50 ms hitch attributes pending MJOLNIR.work and buffers the line without synchronous disk I/O.
workStr = string.format("%.3f|Hud|tick|12;", clockVal)
clockVal = clockVal + 0.050
Hitches.frame(mockCtx, clockVal)
eq(wrappers, 71, "the hitch's camera uses the same controller wrapper")
eq(openCount, 1, "hitch inside ReceiveTick does not synchronously open hitches.log")
assert(#logged >= 1 and logged[#logged]:find("Hud tick 12 ms", 1, true), "hitch attributes buffered loop work")

-- Poll within FLUSH_INTERVAL stays buffered; past FLUSH_INTERVAL flushes to disk once.
clockVal = clockVal + 0.5
Hitches.poll(mockPc, "V4H")
eq(openCount, 1, "poll inside 2s flush interval stays buffered")
clockVal = clockVal + 2.5
Hitches.poll(mockPc, "V4H")
eq(openCount, 2, "poll past 2s flush interval flushes buffered hitch lines")

-- World change flushes remaining summary lines immediately.
Hitches.poll(mockPc, "FRONTEND")
eq(openCount, 3, "leaving map flushes summary")

print("test_hitches_perf: ok")
