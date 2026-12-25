# The MJOLNIR panel

With **MJOLNIRLobby 0.49.0**, mod actions share a panel at the bottom
right of the main menu. The game keeps its normal list of modes and
fireteam controls. The panel appears once shader loading finishes.

## Using the panel

| Action | Controller | Keyboard or mouse |
| --- | --- | --- |
| Enter the panel | Highlight **Firefight** or **Multiplayer** and press D-pad Right | Click a row or press **Ctrl+M** |
| Move and select | D-pad Up or Down, then **A** | Arrow keys and **Enter**, or click |
| Go back one level | **B** | **Escape** or click **Back** |
| Return to the selected mode | D-pad Left | Left arrow |
| Collapse or expand | Select the **MJOLNIR** heading | Click the heading |

The heading remembers its collapsed state during the session. **Ctrl+M**
also expands a collapsed panel. When focus is already inside, **Ctrl+M**
goes back one level. Shortcuts are registered only if available.

**Last multiplayer** shows the last finished match's map and game type
below the actions. It works for a host or a guest. The line disappears
when the panel is collapsed or needs the space for a notice. Selecting a
map in the lobby leaves the line unchanged. The game's campaign Resume
buttons still describe the campaign save.

For chat, text entry, Warfare and the sound mixer, see the
[controller and keyboard guide](controller_support.md).

- **Split Screen** supports [classic Multiplayer](split_screen.md#play-classic-multiplayer)
  and [Serverless Firefight](split_screen.md#play-local-firefight) on one PC.
  Choose the controls, layout and **Add Player 2**. When the panel shows
  **2/2**, start the selected mode. **Ctrl+Y** and **Ctrl+U** add and remove
  the guest. See the [setup guide](split_screen.md) for earlier versions
  and restrictions on online play.
- **Theater** opens MJOLNIR's saved-film browser when its UI and playback
  module are installed. The game's own Theater stays in the left column.
- **Mod Settings** controls extra MJOLNIR menu sounds and motion for this
  session. Native button feedback and vote timing still work. Use the
  [launcher's mod settings](mod_settings_api.md) for saved defaults.
- **Armory** opens the [armor, helmet and weapon skin editor](armory.md) when
  MJOLNIRArmory is installed. In a match, use **Pause → MJOLNIR Tools →
  Armory**. In the lobby, select your own name. If the entry reads **Update CE
  Runtime Pack**, the pack you have is older than the editor's screen.
- **Map Select** opens the game's map selector when MJOLNIRMapMenu 0.3.0
  is installed. The debug panel stays hidden when a guest joins.

Theater and Map Select return when Player 2 leaves. Mods can add actions
to the main page or Mod Settings. Use **Next Page** when there are more
than four entries.

## Add an action from a Lua mod

Use the [menu API](../mods/MJOLNIRLobby/Scripts/menu_api.lua) from the
installed Lobby mod. Call it on the game thread. Each mod owns its own
Lua state and handles its own UI. The panel passes a request for a named
action through UE4SS shared variables. Only plain strings are shared.

This example assumes your mod has the absolute path to the UE4SS Mods
directory in `modsDir` and a function named `openPresets`.

```lua
local id = "ExamplePresets.open"
local ok, menu = pcall(dofile, modsDir .. "/MJOLNIRLobby/Scripts/menu_api.lua")
if ok and type(menu) == "table" and menu.register(id, "PRESETS", "settings") then
    local function update()
        if menu.take(id) then openPresets() end
        ExecuteInGameThreadWithDelay(menu.visible() and 120 or 1000, update)
    end
    update()
end
```

Prefer your existing game-thread update loop when you have one. Register
once at startup. The panel can appear after registration. Check your
screen's prerequisites again when handling a request. For example,
[MJOLNIRMapMenu](../mods/MJOLNIRMapMenu/Scripts/main.lua) verifies that
one local player is at the active main menu with no popups.

| Function | Behavior |
| --- | --- |
| `register(id, label, section)` | Adds or updates one entry. Returns true on success. |
| `unregister(id)` | Removes the entry and any pending request. Call it when the action becomes unavailable. |
| `label(id)` | The label an action is registered with, or nil. For showing the same action outside the panel, where requests are not delivered. |
| `available()` | True once the panel host has reported in, including while it is away from the main menu. |
| `visible()` | True while the host is active at the main menu. |
| `take(id)` | Consumes a pending activation once. Repeated clicks before the next poll coalesce. Requests expire after two seconds and are discarded if consumed away from the menu. |

Use a namespaced ID such as `MyMod.action` with up to 64 ASCII letters,
digits, underscores, dots and hyphens. Keep labels short, with up to 24
UTF-8 characters on one line. The registry holds 32 actions, ordered by
ID within each section. Choose `menu` (the default), `settings` for
Mod Settings or `solo` for a main-page action that requires one local
player. Keep an alternate entry point for players using older Lobby builds.
