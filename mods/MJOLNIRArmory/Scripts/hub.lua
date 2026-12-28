-- Shared looks on the MJOLNIR Hub (hub/src/lib/api/looks.ts), over the
-- Lobby's hub calls (native/lobby/hub_exports.md). The launcher's sign-in
-- stays inside that DLL; nothing here sees it.
--
-- Everything the hub answers with is read as untrusted: only fields of the
-- expected kind are taken, and a look goes through Looks.validate.
local L = rawget(_G, "MJOLNIRLocale")
    or dofile((debug.getinfo(1, "S").source:match("^@(.*[\\/])") or "") .. "Locale.lua").english()
local Hub = {}

Hub.PAGE = 24
local CODE = "^[ABCDEFGHJKMNPQRSTUVWXYZ23456789]+$"

--- A share code out of what was typed or pasted (a link's last part too), or
--- nil. Codes are 8 letters and digits, shown with a dash.
function Hub.code(text)
    if type(text) ~= "string" or #text > 200 then return nil end
    text = text:match("/looks?/([%w%-]+)/*%s*$") or text
    text = text:upper():gsub("[%s%-]", "")
    return #text == 8 and text:find(CODE) and text or nil
end

function Hub.showCode(code) return code:sub(1, 4) .. "-" .. code:sub(5) end

local function encodeQuery(s)
    return (s:gsub("[^A-Za-z0-9%-_%.~]", function(c) return string.format("%%%02X", c:byte()) end))
end

local function id(s) return type(s) == "string" and #s <= 40 and s:find("^[%x%-]+$") ~= nil and s or nil end

--- deps: { looks, call, upload, render, looksDir, modVersion }; the calls
--- are missing when the Lobby mod is not installed or is an older one.
function Hub.new(deps)
    local self = {}
    local Looks = deps.looks

    self.codeOf, self.showCode = Hub.code, Hub.showCode
    function self.available() return deps.call ~= nil end
    function self.canShare() return deps.upload ~= nil and deps.render ~= nil and self.dir() ~= nil end
    function self.dir() return deps.looksDir and deps.looksDir() or nil end

    --- Use the Hub's stable error code where one exists. Preserve the
    --- sanitized server explanation for errors a newer Hub may add.
    function self.explain(status, data, picture)
        local code = type(data) == "table" and data.error
        if status == 401 then return L("armory.hub.sign_in", "Sign in to the Hub in the MJOLNIR launcher first.") end
        if status == 403 then return L("armory.hub.reauth", "Sign in again in the MJOLNIR launcher to share looks.") end
        if status == 404 then return L("armory.hub.missing", "That look is not there, or it is private.") end
        if status == 429 then return L("armory.hub.busy", "Too many requests. Wait a minute and try again.") end
        if data == nil and status == 0 then return L("armory.hub.timeout", "The Hub did not answer.") end
        if code == "private_metadata" then
            return picture and L("armory.hub.image_privacy", "Export an upright sRGB picture without metadata or embedded profiles.")
                or L("armory.hub.privacy", "Remove personal details and local file paths before sharing this look.")
        end
        if code == "bad_cursor" then return L("armory.hub.cursor", "Refresh the list of looks and try again.") end
        if code == "too_many" then return L("armory.hub.full", "You reached the Hub's look limit. Delete one first.") end
        if code == "duplicate" then return L("armory.hub.duplicate", "Another of your looks has these pieces.") end
        if code == "changed" then return L("armory.hub.changed", "The look changed while its picture was sent. Send it again.") end
        if code == "unsupported_type" then return L("armory.hub.type", "Only PNG and JPEG are accepted.") end
        if code == "too_large" then return L("armory.hub.large", "The picture is too large.") end
        if code == "bad_dimensions" then
            return picture == "thumb" and L("armory.hub.thumb_size", "The thumbnail must be 640x360.")
                or L("armory.hub.size", "The picture must be 16:9, from 1280x720 to 2560x1440.")
        end
        local why = type(data) == "table" and (data.message or status == 0 and data.error)
        why = type(why) == "string" and Looks.cleanName(why, 160)
        if why then return why end
        return status == 0 and L("armory.hub.offline", "The Hub cannot be reached.")
            or L("armory.hub.status", "The Hub answered {status}.", { status = status })
    end

    local function summary(d)
        if type(d) ~= "table" or not id(d.id) then return nil end
        local name = Looks.cleanName(d.name)
        if not name then return nil end
        local look = { id = d.id, name = name, code = Hub.code(d.code),
            likes = type(d.like_count) == "number" and math.floor(d.like_count) or 0,
            owner = type(d.owner) == "table" and Looks.cleanName(d.owner.name, 40) or nil }
        -- thumb_url is hub-relative: only its rev is taken from it.
        local rev = type(d.thumb_url) == "string" and d.thumb_url:match("[?&]rev=(%w+)$")
        look.rev = rev and #rev <= 16 and rev or nil
        return look
    end

    local function request(method, path, body, done)
        if not deps.call then return done(0, { error = L("armory.hub.install", "Install MJOLNIR Lobby to use the Hub.") }) end
        deps.call(method, path, body, done)
    end

    --- A page of public looks: done(looks, nextCursor) or done(nil, why).
    --- `query`: { q, sort, cursor }. The hub lists a text search newest first.
    function self.list(query, done)
        local path = "/looks?limit=" .. Hub.PAGE .. "&sort=" .. (query.sort == "liked" and "liked" or "newest")
        if query.q and query.q ~= "" then path = path .. "&q=" .. encodeQuery(query.q) end
        if query.cursor then path = path .. "&cursor=" .. encodeQuery(query.cursor) end
        request("GET", path, nil, function(status, data)
            if status ~= 200 or type(data) ~= "table" or type(data.looks) ~= "table" then
                -- No list at all: a hub from before looks.
                return done(nil, status == 404 and L("armory.hub.empty", "The Hub has no shared looks yet.") or self.explain(status, data))
            end
            local looks = {}
            for _, d in ipairs(data.looks) do
                if #looks < Hub.PAGE then looks[#looks + 1] = summary(d) end
            end
            local cursor = type(data.next_cursor) == "string" and #data.next_cursor <= 400 and data.next_cursor or nil
            done(looks, cursor)
        end)
    end

    --- One look with its pieces, by code or id: done(look) or done(nil, why).
    --- An opened look is counted once a day by the hub.
    function self.open(key, done)
        key = Hub.code(key) or id(key)
        if not key then return done(nil, L("armory.hub.code", "That is not a look's code.")) end
        request("GET", "/looks/" .. key, nil, function(status, data)
            if status == 429 and type(data) == "table" and data.error == "rate_limited" then
                return done(nil, L("armory.hub.codes", "Too many wrong codes. Try again in an hour."))
            end
            local look = status == 200 and summary(data)
            if not look then return done(nil, self.explain(status, data)) end
            local doc, why = Looks.validate(data.look)
            if not doc then return done(nil, L("armory.hub.invalid", "This look cannot be shown: {reason}.", { reason = why })) end
            look.look = doc
            request("POST", "/looks/" .. look.id .. "/saved", nil, function() end)
            done(look)
        end)
    end

    --- Fetch a look's thumbnail: done(path) or done(nil). It is kept by its
    --- revision, so an unchanged one is not fetched again.
    local cached = {}
    function self.thumb(look, done)
        if not (look.rev and deps.coversDir) then return done(nil) end
        local file = "look_" .. look.id .. "_" .. look.rev .. ".jpg"
        if cached[file] then return done(deps.coversDir .. file) end
        request("FILE", "/looks/" .. look.id .. "/image?variant=thumb&rev=" .. look.rev .. " " .. file, nil,
            function(status)
                cached[file] = status == 200 or nil
                done(status == 200 and deps.coversDir .. file or nil)
            end)
    end

    --- Turn the exported PNG into what the hub takes: done(true) or
    --- done(false, why).
    function self.prepare(png, jpg, thumb, done)
        if not deps.render then return done(false, L("armory.hub.update", "Update MJOLNIR Lobby to share looks.")) end
        deps.render(png, jpg, thumb, function(status, data)
            if status == 200 then return done(true) end
            done(false, L("armory.hub.prepare", "The picture could not be prepared. {reason}", { reason = self.explain(status, data) }))
        end)
    end

    --- Share a look: its name, pieces and two pictures, or none when `jpg` is
    --- nil. `visibility` is "public" or "unlisted". step(text) says what is happening. Sending the
    --- same look again finds the one already there, so a share that stopped
    --- half way is taken up by pressing SHARE again.
    --- done(code) or done(nil, why).
    function self.share(name, doc, visibility, jpg, thumb, step, done)
        name = Looks.cleanName(name)
        if not name then return done(nil, L("armory.save.need_name", "Give the look a name.")) end
        local look, bad = Looks.validate(doc)
        if not look then return done(nil, L("armory.hub.share_invalid", "This look cannot be shared: {reason}.", { reason = bad })) end
        if visibility ~= "public" and visibility ~= "unlisted" then return done(nil, L("armory.hub.visibility", "Choose who can find it.")) end

        local function pictures(made)
            if not jpg then return done(made.code) end
            local path = "/looks/" .. made.id .. "/image?variant="
            local function failed(status, data, variant)
                return done(nil, L("armory.hub.upload", "The look was saved, but not its picture. {reason}",
                    { reason = self.explain(status, data, variant) }))
            end
            step(L("armory.hub.sending_picture", "Sending the picture..."))
            deps.upload(path .. "full", jpg, function(status, data)
                if status ~= 200 then return failed(status, data, "full") end
                deps.upload(path .. "thumb", thumb, function(statusT, dataT)
                    if statusT ~= 200 then return failed(statusT, dataT, "thumb") end
                    done(made.code)
                end)
            end)
        end

        step(L("armory.hub.sending", "Sending the look..."))
        local body = Looks.encode({ name = name, visibility = visibility, look = look, client_version = deps.modVersion })
        request("POST", "/looks", body, function(status, data)
            local made = (status == 200 or status == 201) and type(data) == "table" and id(data.id)
                and { id = data.id, code = Hub.code(data.code) }
            if not (made and made.code) then return done(nil, self.explain(status, data)) end
            if status == 201 or (data.name == name and data.visibility == visibility) then return pictures(made) end
            -- Already saved by this account, under another name or reach.
            request("PATCH", "/looks/" .. made.id, Looks.encode({ name = name, visibility = visibility }), function(s2, d2)
                if s2 ~= 200 then return done(nil, self.explain(s2, d2)) end
                pictures(made)
            end)
        end)
    end

    return self
end

return Hub
