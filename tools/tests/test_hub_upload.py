"""Exercise mjolnir_hub_upload and mjolnir_look_render in the built Lobby DLL.

Run through native/lobby/test-looks.ps1 on Windows, which lays the DLL out as
it is installed, beside a stand-in for UE4SS.dll. The hub is a server in this
process and the launcher's key a made-up one: no account, game or outside
network is touched.
"""

import ctypes
import http.server
import json
import os
from pathlib import Path
import shutil
import struct
import sys
import threading
import time
import zlib

CHECKS = 0
KEY = "test-key-not-a-real-one"
MIB = 1024 * 1024


def check(got, want, label):
    global CHECKS
    CHECKS += 1
    if got != want:
        raise AssertionError(f"{label}: expected {want!r}, got {got!r}")


class Hub(http.server.BaseHTTPRequestHandler):
    seen = []
    elsewhere = 0

    def log_message(self, *args):
        pass

    def answer(self, status, body=b"{}", **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def handle_any(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        Hub.seen.append((self.command, self.path, dict(self.headers), body))
        if self.path.endswith("/moved"):
            self.answer(307, Location=f"http://127.0.0.1:{Hub.elsewhere}/api/v1/taken")
        elif self.path.endswith("/refused"):
            self.answer(413, b'{"error":"too_large"}')
        else:
            self.answer(200, json.dumps({"bytes": len(body)}).encode())

    do_GET = do_POST = do_PUT = handle_any


def serve():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Hub)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_port


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(width, height, noise=False, alpha=0):
    """An RGBA PNG, orange with a transparent alpha as a scene capture may
    leave it, or noise that will not compress."""
    row = bytes((220, 120, 40, alpha)) * width
    rows = b"".join(b"\0" + (os.urandom(width * 4) if noise else row) for _ in range(height))

    head = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


def jpeg_size(data):
    at = 2
    while data[at] == 0xFF:
        marker, length = data[at + 1], struct.unpack(">H", data[at + 2:at + 4])[0]
        if marker in (0xC0, 0xC1, 0xC2):
            height, width = struct.unpack(">HH", data[at + 5:at + 9])
            return width, height
        at += 2 + length
    raise AssertionError("no frame in the JPEG")


class Dll:
    """The exports, called through the stand-in's lua_State."""

    def __init__(self, ue4ss, lobby):
        self.fake = ctypes.CDLL(str(ue4ss))
        self.lobby = ctypes.CDLL(str(lobby))
        self.fake.fake_new.restype = ctypes.c_void_p
        self.fake.fake_str.restype = ctypes.c_void_p
        self.fake.fake_str.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.POINTER(ctypes.c_size_t)]
        for name in ("fake_free", "fake_push_nil"):
            getattr(self.fake, name).argtypes = [ctypes.c_void_p]
        self.fake.fake_push_str.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        for name in ("fake_kind", "fake_bool"):
            getattr(self.fake, name).argtypes = [ctypes.c_void_p, ctypes.c_int]
        self.serial = 0

    def call(self, name, *args):
        state = self.fake.fake_new()
        for arg in args:
            if arg is None:
                self.fake.fake_push_nil(state)
            else:
                self.fake.fake_push_str(state, arg.encode())
        export = getattr(self.lobby, name)
        export.argtypes = [ctypes.c_void_p]
        count = export(state)
        out = []
        for i in range(-count, 0):
            kind = self.fake.fake_kind(state, i)
            if kind == 1:
                out.append(bool(self.fake.fake_bool(state, i)))
            elif kind == 4:
                size = ctypes.c_size_t()
                text = self.fake.fake_str(state, i, ctypes.byref(size))
                out.append(ctypes.string_at(text, size.value).decode())
            else:
                out.append(None)
        self.fake.fake_free(state)
        return out

    def id(self):
        self.serial += 1
        return f"t{self.serial}"

    def reply(self, request_id, seconds=30):
        until = time.monotonic() + seconds
        while time.monotonic() < until:
            _, text = self.call("mjolnir_reply_take", f"hub_reply_{request_id}.txt")
            if text is not None:
                status, body = text.split("\n", 1)
                return int(status), json.loads(body)
            time.sleep(0.01)
        raise AssertionError(f"no reply to {request_id}")

    def upload(self, path, name):
        request_id = self.id()
        started = self.call("mjolnir_hub_upload", f"{request_id} PUT {path}", name)
        check(started, [True], f"upload of {name} under way")
        return self.reply(request_id)

    def render(self, source, full="full.jpg", thumb="thumb.jpg"):
        request_id = self.id()
        check(self.call("mjolnir_look_render", request_id, source, full, thumb), [True], f"render of {source} under way")
        return self.reply(request_id)


def main():
    root = Path(sys.argv[1]).resolve()
    appdata = root / "appdata"
    auth = appdata / "com.devnull9090.mjolnir-launcher" / "hub_auth.json"
    auth.parent.mkdir(parents=True, exist_ok=True)
    auth.write_text(json.dumps({"key": KEY}))
    port, Hub.elsewhere = serve(), serve()
    os.environ["APPDATA"] = str(appdata)
    os.environ["MJOLNIR_HUB_URL"] = f"http://127.0.0.1:{port}/api/v1"
    looks = root / "ue4ss" / "MJOLNIRMaps" / "_looks"
    shutil.rmtree(looks, ignore_errors=True)
    dll = Dll(root / "UE4SS.dll", root / "ue4ss" / "Mods" / "MJOLNIRLobby" / "native" / "mjolnir_lobby.dll")

    # The folder, made on the first ask, as one clean path.
    folder, = dll.call("mjolnir_looks_dir")
    check(os.path.normcase(folder), os.path.normcase(str(looks)) + "\\", "looks folder")
    check(looks.is_dir(), True, "looks folder made")

    # Refused before anything starts: names and routes that could leave the
    # folder or the hub, each while a real picture sits where it points.
    small = png(1280, 720)
    (looks / "ok.png").write_bytes(small)
    (looks.parent / "outside.png").write_bytes(small)
    (looks / "sub").mkdir()
    (looks / "sub" / "in.png").write_bytes(small)
    route = "/looks/abc/image?variant=full"
    for name in ("..\\outside.png", "../outside.png", str(looks / "ok.png"), "sub\\in.png", "sub/in.png", "/ok.png",
                 "ok.png:stream.png", ".png", ".ok.png", "a..png", "ok.txt", "ok", "", "ok.png ", "ok%2e.png",
                 "ok.png\n", "a" * 60 + ".png", "a" * 200 + ".png"):
        started = dll.call("mjolnir_hub_upload", f"{dll.id()} PUT {route}", name)
        check(started[0], None, f"upload name {name!r} refused")
        check(isinstance(started[1], str), True, f"why {name!r} was refused")
    for request in ("x1 POST " + route, "x1 PUT looks/abc/image", "x1 PUT //example.com/x", "x1 PUT http://example.com/x",
                    "x1 PUT /looks/../me", "x1 PUT /looks/a@b", "x1 PUT /looks/%2e%2e/me", "x1 PUT /looks\\a",
                    "x-1 PUT " + route, "../x PUT " + route, "x1 PUT", "x1 PUT " + route + " extra",
                    "x1 PUT " + route + "\nX-Extra: 1", "x1 PUT /" + "a" * 1100, "a" * 41 + " PUT " + route, ""):
        check(dll.call("mjolnir_hub_upload", request, "ok.png")[0], None, f"request {request[:40]!r} refused")
    check(dll.call("mjolnir_hub_upload")[0], None, "no arguments refused")
    check(dll.call("mjolnir_hub_upload", "x1 PUT " + route, None)[0], None, "no name refused")
    good = ("ok.png", "a.jpg", "b.jpg")
    for i, bad in ((0, "..\\outside.png"), (0, "ok.jpg"), (1, "..\\a.jpg"), (1, "a.png"), (2, "sub\\b.jpg"), (2, "A.JPG")):
        names = list(good)
        names[i] = bad
        check(dll.call("mjolnir_look_render", "x1", *names)[0], None, f"render name {bad!r} refused")
    check(dll.call("mjolnir_look_render", "../x", *good)[0], None, "render id refused")
    check(dll.call("mjolnir_look_render", "x1")[0], None, "render without names refused")

    # Refused once the file is looked at: nothing reaches the hub.
    (looks / "text.png").write_bytes(b"not a picture at all")
    (looks / "really.jpg").write_bytes(small)
    (looks / "short.png").write_bytes(b"\x89PNG")
    (looks / "cut.png").write_bytes(small[:-12])
    (looks / "lies.png").write_bytes(small[:8] + b"\xff\xff\xff\xf4IDAT" + small[16:])
    (looks / "empty.png").write_bytes(b"")
    (looks / "big.png").write_bytes(small + b"\0" * (4 * MIB + 1 - len(small)))
    (looks / "dir.png").mkdir()
    # A second name for a file elsewhere: links need a right most accounts do
    # not have, so this one runs where it can.
    try:
        (looks / "link.png").symlink_to(looks.parent / "outside.png")
        linked = ["link.png"]
    except OSError:
        linked = []
        print("  no right to make a link here: that case was not run")
    for name in ["text.png", "really.jpg", "short.png", "cut.png", "lies.png", "empty.png", "big.png", "dir.png", "missing.png"] + linked:
        status, body = dll.upload(route, name)
        check(status, 0, f"{name} not sent")
        check(isinstance(body.get("error"), str), True, f"why {name} was not sent")
    check(len(Hub.seen), 0, "nothing reached the hub")

    # Sent: the bytes as they are, their type and length, and the key.
    exact = small[:-12] + chunk(b"tEXt", b"x" * (4 * MIB - len(small) - 12)) + small[-12:]
    check(len(exact), 4 * MIB, "a picture of exactly the cap")
    (looks / "exact.png").write_bytes(exact)
    # The game pads an exported PNG with zeros; the hub refuses what follows
    # the last chunk, so it is not sent.
    (looks / "padded.png").write_bytes(small + b"\0" * 70000)
    for name, data in (("ok.png", small), ("exact.png", exact), ("padded.png", small)):
        Hub.seen.clear()
        check(dll.upload(route, name), (200, {"bytes": len(data)}), f"{name} answered")
        check(len(Hub.seen), 1, f"{name} sent once")
        method, path, headers, body = Hub.seen[0]
        check(method, "PUT", "method")
        check(path, "/api/v1" + route, "path below the hub API")
        check(headers.get("Content-Type"), "application/octet-stream", "content type")
        check(headers.get("Content-Length"), str(len(data)), "content length")
        check(headers.get("Authorization"), "Bearer " + KEY, "the launcher's key")
        check(body == data, True, f"{name} arrived whole")
    check(dll.upload("/looks/abc/refused", "ok.png"), (413, {"error": "too_large"}), "the hub's refusal passed on")

    # A redirect is not followed: the picture and the key stay with the hub.
    Hub.seen.clear()
    check(dll.upload("/looks/abc/moved", "ok.png")[0], 307, "redirect reported")
    check([seen[1] for seen in Hub.seen], ["/api/v1/looks/abc/moved"], "redirect not followed")

    # Signed out of the launcher: 401, and nothing sent.
    Hub.seen.clear()
    auth.unlink()
    check(dll.upload(route, "ok.png"), (401, {"error": "not_signed_in"}), "no sign-in")
    check(len(Hub.seen), 0, "no picture without a sign-in")
    # Other calls still go out without one, and as JSON.
    request_id = dll.id()
    check(dll.call("mjolnir_hub_send", f"{request_id} POST /looks\n" + '{"a":1}'), [True], "JSON call under way")
    check(dll.reply(request_id), (200, {"bytes": 7}), "JSON call answered")
    check(Hub.seen[0][2].get("Content-Type"), "application/json", "JSON content type")
    check(Hub.seen[0][2].get("Authorization"), None, "no key when signed out")
    check(Hub.seen[0][3], b'{"a":1}', "JSON body")
    auth.write_text(json.dumps({"key": KEY}))

    # An exported PNG to the hub's two JPEGs.
    for source, size in (((1280, 720), (1280, 720)), ((2560, 1440), (2560, 1440)), ((3840, 2160), (2560, 1440))):
        (looks / "shot.png").write_bytes(png(*source) + b"\0" * 70000)
        started = time.monotonic()
        status, made = dll.render("shot.png")
        took = time.monotonic() - started
        check(status, 200, f"{source} rendered ({made})")
        full, thumb = (looks / "full.jpg").read_bytes(), (looks / "thumb.jpg").read_bytes()
        check(jpeg_size(full), size, f"{source} picture size")
        check(jpeg_size(thumb), (640, 360), f"{source} thumbnail size")
        check(made, {"image": "full.jpg", "width": size[0], "height": size[1], "bytes": len(full), "quality": 90,
                     "thumb": "thumb.jpg", "thumb_width": 640, "thumb_height": 360, "thumb_bytes": len(thumb)},
              f"{source} reply")
        print(f"  {source[0]}x{source[1]}: {len(full)} + {len(thumb)} bytes in {took * 1000:.0f} ms")
    # Noise is the worst a picture can be: both files still fit the hub.
    (looks / "noise.png").write_bytes(png(2560, 1440, noise=True, alpha=255))
    status, made = dll.render("noise.png", "noise.jpg", "noise_thumb.jpg")
    check(status, 200, f"noise rendered ({made})")
    check(made["bytes"] <= 4 * MIB and made["thumb_bytes"] <= 200 * 1024, True, f"noise within the caps ({made})")
    print(f"  noise: quality {made['quality']}, {made['bytes']} + {made['thumb_bytes']} bytes")
    for name in ("full.jpg", "thumb.jpg", "noise.jpg"):
        check(dll.upload(route, name)[0], 200, f"{name} uploads")

    # Not a picture the hub would take, or not a whole one: no files left.
    (looks / "narrow.png").write_bytes(png(1280, 800))
    (looks / "tiny.png").write_bytes(png(640, 360))
    (looks / "huge.png").write_bytes(png(5120, 2880))
    for name in ("narrow.png", "tiny.png", "huge.png", "cut.png", "text.png", "missing.png"):
        status, body = dll.render(name, "none.jpg", "none_thumb.jpg")
        check(status, 0, f"{name} not rendered")
        check(isinstance(body.get("error"), str), True, f"why {name} was not rendered")
    # A thumbnail that cannot be saved takes the picture with it.
    (looks / "taken.jpg").mkdir()
    status, body = dll.render("ok.png", "none.jpg", "taken.jpg")
    check((status, isinstance(body.get("error"), str)), (0, True), "a blocked thumbnail is an error")
    check([p.name for p in looks.iterdir() if p.name.startswith("none") or p.suffix == ".part"], [], "nothing left behind")
    print(f"look pictures: {CHECKS} checks passed")


if __name__ == "__main__":
    main()
