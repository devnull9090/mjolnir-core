-- mods/MJOLNIRArmory/Scripts/hub.lua: what is asked of the Hub, and what is
-- believed of its answers.
local F = dofile("tools/tests/test_armory_fakes.lua")
local Hub, Looks, json = dofile(F.SCRIPTS .. "hub.lua"), dofile(F.SCRIPTS .. "looks.lua"), dofile(F.SCRIPTS .. "json.lua")
local eq, ok = F.eq, F.ok
local ID = "0f0e0d0c-0000-4000-8000-000000000001"
local LOOK = { schema_version = 1, armor = { set = F.ARMOR .. ".Default" } }

eq(Hub.code("abcd-efgh"), "ABCDEFGH") eq(Hub.code(" ABCD EFGH "), "ABCDEFGH")
eq(Hub.code("https://example.test/looks/ABCD-EFGH"), "ABCDEFGH") eq(Hub.code("mjolnir://look/abcdefgh"), "ABCDEFGH")
for _, bad in ipairs({ "", "ABCDEFG", "ABCDEFGHJ", "ABCDEFG0", "ABCDEFGI", "ABCDEFGL", "ABCDEFG1", "ABCDEFGO", "ABCDEFG/" }) do
    eq(Hub.code(bad), nil, bad)
end
eq(Hub.code(5), nil) eq(Hub.showCode("ABCDEFGH"), "ABCD-EFGH")

local asked, answers
local function call(method, path, body, done)
    asked[#asked + 1] = { method = method, path = path, body = body }
    local a = table.remove(answers, 1) or { 0 }
    done(a[1], a[2])
end
local function upload(path, file, done)
    asked[#asked + 1] = { method = "PUT", path = path, file = file }
    local a = table.remove(answers, 1) or { 0 }
    done(a[1], a[2])
end
local hub = Hub.new({ looks = Looks, call = call, upload = upload, looksDir = function() return "D\\" end, coversDir = "C\\", modVersion = "0.1.0",
    render = function(_, _, _, done) done(table.unpack(answers[1])) end })
local function with(...) asked, answers = {}, { ... } end
local function row(extra)
    local r = { id = ID, name = " Night\nWatch ", code = "ABCDEFGH", like_count = 3, owner = { name = "Someone" },
        thumb_url = "/api/v1/looks/" .. ID .. "/image?variant=thumb&rev=ab12" }
    for k, v in pairs(extra or {}) do r[k] = v end
    return r
end

-- Lists.
local got, more
with({ 200, { looks = { row(), 7, row({ id = "../x" }), row({ name = 4 }), row({ thumb_url = "https://elsewhere/x?rev=../y", like_count = "9" }) },
    next_cursor = "c/1" } })
hub.list({ q = "a b&c", sort = "liked", cursor = "x=y" }, function(a, b) got, more = a, b end)
eq(asked[1].method, "GET") eq(asked[1].path, "/looks?limit=24&sort=liked&q=a%20b%26c&cursor=x%3Dy")
eq(#got, 2, "rows of the wrong kind are dropped") eq(got[1].name, "Night Watch") eq(got[1].rev, "ab12") eq(got[1].likes, 3)
eq(got[2].rev, nil) eq(got[2].likes, 0) eq(more, "c/1")
with({ 200, { looks = "no" } }) hub.list({}, function(a, b) got, more = a, b end) eq(got, nil) ok(more)
eq(asked[1].path, "/looks?limit=24&sort=newest")
for code, want in pairs({ [401] = "Sign in", [403] = "Sign in again", [404] = "no shared looks", [429] = "Wait", [0] = "did not answer", [500] = "500" }) do
    with({ code }) hub.list({}, function(a, b) got, more = a, b end)
    eq(got, nil) ok(more:find(want, 1, true), code .. ": " .. more)
end
eq(hub.explain(400, { message = "Too long.\n" }), "Too long.")

-- One look.
with({ 200, row({ look = LOOK }) })
hub.open("abcd-efgh", function(a, b) got, more = a, b end)
eq(asked[1].path, "/looks/ABCDEFGH") eq(got.look.armor.set, F.ARMOR .. ".Default") eq(asked[2].path, "/looks/" .. ID .. "/saved")
with({ 200, row({ look = { schema_version = 1, armor = { set = "/Game/Evil" } } }) })
hub.open(ID, function(a, b) got, more = a, b end) eq(got, nil) ok(more:find("cannot be shown")) eq(#asked, 1)
with() hub.open("../../me", function(a, b) got, more = a, b end) eq(got, nil) eq(#asked, 0, "a bad key is not sent")

-- Thumbnails: only this hub's own, once each.
with({ 200 })
hub.thumb({ id = ID, rev = "ab12" }, function(a) got = a end)
eq(got, "C\\look_" .. ID .. "_ab12.jpg") eq(asked[1].method, "FILE")
eq(asked[1].path, "/looks/" .. ID .. "/image?variant=thumb&rev=ab12 look_" .. ID .. "_ab12.jpg")
hub.thumb({ id = ID, rev = "ab12" }, function(a) got = a end) eq(#asked, 1) ok(got)
with({ 404 }) hub.open("QR85-EB9Z", function(_, w) got = w end) eq(got, "That look is not there, or it is private.")
with({ 404 }) hub.thumb({ id = ID, rev = "cd" }, function(a) got = a end) eq(got, nil)
hub.thumb({ id = ID }, function(a) got = a end) eq(got, nil) eq(#asked, 1)

-- Sharing.
local code, why, steps
local function share(name, doc, who, jpg)
    code, why, steps = nil, nil, 0
    hub.share(name, doc, who, jpg, jpg and "t.jpg", function() steps = steps + 1 end, function(a, b) code, why = a, b end)
end
with({ 201, { id = ID, code = "ABCDEFGH" } }, { 200 }, { 200 })
share("Night Watch", LOOK, "public", "f.jpg")
eq(code, "ABCDEFGH") eq(#asked, 3) eq(steps, 2)
local sent = json.decode(asked[1].body)
eq(sent.name, "Night Watch") eq(sent.visibility, "public") eq(sent.client_version, "0.1.0") eq(sent.look.armor.set, F.ARMOR .. ".Default")
eq(asked[2].path, "/looks/" .. ID .. "/image?variant=full") eq(asked[2].file, "f.jpg")
eq(asked[3].path, "/looks/" .. ID .. "/image?variant=thumb") eq(asked[3].file, "t.jpg")
with({ 201, { id = ID, code = "ABCDEFGH" } }) share("n", LOOK, "unlisted") eq(code, "ABCDEFGH") eq(#asked, 1, "no picture")
-- The same look again: renamed there, not made twice.
with({ 200, { id = ID, code = "ABCDEFGH", name = "Old", visibility = "unlisted" } }, { 200 }, { 200 }, { 200 })
share("New", LOOK, "public", "f.jpg") eq(code, "ABCDEFGH") eq(asked[2].method, "PATCH") eq(json.decode(asked[2].body).name, "New")
with({ 200, { id = ID, code = "ABCDEFGH", name = "New", visibility = "public" } }, { 200 }, { 200 })
share("New", LOOK, "public", "f.jpg") eq(#asked, 3)
with({ 201, { id = ID, code = "ABCDEFGH" } }, { 413 }) share("n", LOOK, "public", "f.jpg") eq(code, nil) ok(why:find("not its picture"))
with({ 201, { id = "x/y", code = "ABCDEFGH" } }) share("n", LOOK, "public", "f.jpg") eq(code, nil) eq(#asked, 1)
with() share(" ", LOOK, "public") eq(code, nil) share("n", {}, "public") eq(code, nil) share("n", LOOK, "private") eq(code, nil)
eq(#asked, 0, "nothing wrong is sent")
with({ 200 }) hub.prepare("a", "b", "c", function(yes) got = yes end) eq(got, true)

-- Without the Lobby.
local bare = Hub.new({ looks = Looks })
eq(bare.available(), false) eq(bare.canShare(), false)
bare.list({}, function(a, b) got, more = a, b end) eq(got, nil) ok(more:find("MJOLNIR Lobby"))
F.done("armory hub")
