-- Real playback dispatcher and key edges. No film files, network, input
-- devices or native commands are used.
local root = "mods/MJOLNIRTheater/Scripts/"
local Playback = dofile(root .. "playback_controls.lua")
local Hud = dofile(root .. "hud.lua")
local Controls = dofile("mods/MJOLNIRCore/Scripts/Controls.lua")
local now, pad, keys, slot, pc, nextTick = 1, 0, 0, 0, {}
local commands, notices, bindings, shared, state = {}, {}, {}, {}, {}
local file, shown, canToast = [[D:\Films\My Film.film]], nil, true
local checks = 0
local function eq(a, b, label)
    checks = checks + 1
    assert(a == b, (label or "value") .. "  " .. tostring(a) .. " ~= " .. tostring(b))
end
os.clock = function() return now end
ModRef = {
    GetSharedVariable = function(_, key) return shared[key] end,
    SetSharedVariable = function(_, key, value) shared[key] = value end,
}
Key = {}
function RegisterKeyBind(key, _, fn) assert(not bindings[key]); bindings[key] = fn end
function ExecuteInGameThread(fn) fn() end
function ExecuteInGameThreadWithDelay(_, fn) assert(not nextTick); nextTick = fn end
function Controls.menu()
    return Controls.new(function(route, digitalOnly)
        eq(route, 0)
        assert(digitalOnly, "camera stick cannot change speed")
        if slot ~= nil then return pad, keys, slot end
    end)
end
function Controls.player() return pc, false end
local rendered
function Hud.render(_, _, visible, usePad) shown, rendered = visible, Hud.controlKeys(usePad) end
function Hud.toast(msg) notices[#notices + 1] = msg; return canToast end
local d = { state = state, controls = Controls, hud = Hud, log = error,
    send = function(cmd) commands[#commands + 1] = cmd end,
    film = function() return file end,
}
local playback = Playback.new(d)
playback.bind()
local function tick(p, k)
    now = now + .25
    pad, keys = p or 0, k or 0
    local fn = assert(nextTick)
    nextTick = nil
    fn()
end
local function press(p, k) tick(p, k); tick() end
local function key(v) now = now + .25; bindings[v]() end
local function sent(cmd) eq(table.remove(commands, 1), cmd); eq(#commands, 0) end
local function idle() eq(#commands, 0, "unexpected " .. tostring(commands[1])) end
local status = { play_state = "playing", film_name = "My Film.film", playback_active = true,
                 saved_film_mode = 1, speed = 1.5, live_camera_mode = 1 }
key(0x75)
key(0x50)
eq(bindings[0x76], nil, "never register global F7 with a foreground sampler")
playback.update({ saved_film_mode = 3, recording = true })
playback.update({ preview = true })
eq(nextTick, nil)
idle()
pad = 4096
playback.update(status)
eq(Controls.owner(), "theater")
tick(4096)
tick()
idle()
tick(4096)
tick(4096)
tick()
sent("pause")
eq(rendered[4], "A")
press(256); sent("prev_bookmark")
press(512); sent("next_bookmark")
press(1); sent("speed 2.00")
press(2); sent("speed 1.50")
press(32768); sent("camera 2")
press(16384); eq(shown, false)
press(16384); eq(shown, true)
key(0x20); sent("pause")
eq(rendered[4], "P / SPACE")
key(0xDB); sent("prev_bookmark")
key(0xDD); sent("next_bookmark")
key(0xBD); sent("speed 1.00")
key(0x6B); sent("speed 1.50")
key(0x75); sent("camera 3")
key(0x48); eq(shown, false)
key(0x48); eq(shown, true)
playback.pauseMenu(true)
eq(shown, false)
press(1); key(0x50); press(32 + 16384)
idle()
playback.pauseMenu(false)
eq(shown, true)
tick(4096); tick()
idle()
local share = 32 + 16384
tick(share); tick(share); tick(share); tick()
idle()
assert(notices[#notices]:match("AGAIN"))
slot = nil; tick()
slot = 0; tick()
press(share); idle()
file = [[D:\Films\Other.film]]
press(share); idle()
file = [[D:\Films\My Film.film]]
press(share); idle()
now = now + 5
press(share); idle()
press(share); sent([[share_playing "D:\Films\My Film.film"]])
tick(0, 65536); tick(0, 65536); tick(0, 65536); tick()
idle()
press(share); idle() -- one press from each device is not confirmation
press(0, 65536); idle()
press(0, 65536); sent([[share_playing "D:\Films\My Film.film"]])
file, status.film_name = [[D:\Films\Archive.FILMHCE]], "Archive.FILMHCE"
press(share); idle()
press(share); sent([[share_playing "D:\Films\Archive.FILMHCE"]])
file, status.film_name = [[D:\Films\Archive.filmhce.tmp]], "Archive.filmhce.tmp"
press(share); press(share); idle()
file, status.film_name = [[D:\Films\My Film.film]], "My Film.film"
canToast = false
press(share); press(share); idle()
canToast = true
press(share); idle()
playback.update(nil); tick()
eq(nextTick, nil)
eq(Controls.owner(), nil)
key(0x75); key(0x50); idle()
Controls.capture("chat", true)
playback.update(status)
press(4096); key(0x75); idle()
playback.update(nil); tick()
eq(Controls.owner(), "chat", "cannot release somebody else's input")
Controls.capture("chat", false)
-- Native-free gameplay input still follows the local Unreal controller.
FName = function(n) return n end
function pc:GetAddress() return 38 end
function pc:IsInputKeyDown(k) return self.down == k.KeyName end
slot = -1
playback.update(status)
pc.down = "Gamepad_FaceButton_Bottom"
tick(); sent("pause")
pc.down = nil
tick()
slot = nil
pc.down = "Gamepad_FaceButton_Top"
tick(); idle()
slot = -1
tick(); idle()
pc.down = nil
tick()
playback.pauseMenu(true)
playback.update(nil); tick()
eq(state.pauseMenuOpen, false, "leaving from Pause cannot strand input")
Controls.menu = function() return nil end
playback = Playback.new(d)
playback.update(status)
pc.down = "Gamepad_FaceButton_Top"
tick(); sent("camera 2")
pc.down = nil
tick()
pc.down = "F7"
tick(); tick(); tick(); idle()
pc.down = nil
tick()
pc.down = "F7"
tick(); sent([[share_playing "D:\Films\My Film.film"]])
pc.down = nil
playback.update(nil); tick()
eq(nextTick, nil)
print("Theater playback: " .. checks .. " checks passed")
