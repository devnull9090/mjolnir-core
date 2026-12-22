# Hub calls from another mod

`mjolnir_lobby.dll` talks to the hub for every MJOLNIR mod. The launcher's key
stays inside it: Lua hands over a request and gets back a status and a body. A
mod with its own Lua state (MJOLNIRArmory) can use it without anything from
MJOLNIRLobby's state, and with the Lobby mod switched off, as long as its folder
is installed.

## The short way

```lua
local lobby = modsDir .. "\\MJOLNIRLobby\\Scripts\\"
local Hub = dofile(lobby .. "games.lua").standalone("a", dofile(lobby .. "json.lua"))

Hub.call("GET", "/looks?limit=12", nil, function(status, data) end)
Hub.call("POST", "/looks", jsonText, function(status, data) end)
Hub.call("FILE", "/looks/<id>/image?variant=thumb&rev=<rev> <name>.jpg", nil, done)

local dir = Hub.looksDir()                       -- export the PNG here
Hub.render("shot.png", "shot.jpg", "shot_t.jpg", function(status, made) end)
Hub.upload("/looks/<id>/image?variant=full", "shot.jpg", function(status, data) end)
```

- `standalone(prefix, json)` runs none of the Lobby's own work: no hook, loop
  or listing starts. The prefix (1 to 8 letters, not `g`) keeps this mod's
  replies apart from others' in the one mailbox, so use one per mod.
- Call from the game thread. `done` runs there too, and may run before the call
  returns when the request is refused.
- `status` is the hub's, or 0 with `data.error` when the call never got an
  answer. `data` is nil when nothing came back in time: 20 s for `call`, 30 s
  for `render`, 130 s for `upload`. `upload` gives 401 without a launcher
  sign-in and sends nothing.
- A `FILE` call saves into `MJOLNIRMaps\_covers\`, not the looks folder. Keep
  the name under 64 characters: a longer one is cut, not refused.
- An older Lobby has no `standalone`: test for it before calling.

## The exports

Load each once with `package.loadlib(<Mods>\MJOLNIRLobby\native\mjolnir_lobby.dll,
name)`; every state gets the same loaded DLL.

| Export | Arguments | Returns |
| --- | --- | --- |
| `mjolnir_hub_send` | `"<id> <METHOD> <path>\n<json>"` | `true`, or nil when it is too long |
| `mjolnir_hub_upload` | `"<id> PUT <path>"`, file name | `true`, or nil and why |
| `mjolnir_look_render` | id, source `.png`, picture `.jpg`, thumbnail `.jpg` | `true`, or nil and why |
| `mjolnir_looks_dir` | none | the folder, made if need be |
| `mjolnir_reply_take` | `"hub_reply_<id>.txt"` | `true` and the reply, nil while there is none |

An id is 1 to 39 letters and digits. A reply is `<status>\n<body>`, is handed
over once, and is dropped after 60 seconds.

## What an upload may send

- A file in `MJOLNIRMaps\_looks\`, by plain name. Separators, `..`, colons,
  links and other extensions are refused.
- A PNG or JPEG by its signature, which must match its extension, of 1 byte to
  4 MiB. A PNG must be whole, and is sent without what follows its last chunk:
  the game pads its exports with zeros, which the hub refuses.
- To the hub only: the path is a route below its API, and a redirect is
  reported, not followed. The body is raw `application/octet-stream`.

## What a render makes

From a whole 16:9 PNG of 1280x720 to 3840x2160, on a worker thread:

- the picture, at its own size, or 2560x1440 when larger, at most 4 MiB;
- the thumbnail, 640x360, at most 200 KiB.

Both are JPEG at quality 90, lower only when needed to fit. Alpha is dropped,
not blended. The PNG is left for the caller to remove. The reply's body is
`{image, width, height, bytes, quality, thumb, thumb_width, thumb_height,
thumb_bytes}`, or `{error}` with status 0.

Tests: `native/lobby/test-looks.ps1` after `build.ps1`, and
`tools/tests/test_games_memory.lua`.
