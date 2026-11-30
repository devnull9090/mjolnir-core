# Mod Settings API (Launcher, Lua, and Native)

**Goal:** expose user-configurable settings (color pickers, dropdowns, toggles, sliders, text inputs) for any code mod in the MJOLNIR Launcher's **My Mods** view, and read those values from UE4SS Lua or a native C DLL
**Reference implementation:** [`mods/MJOLNIRHudColor`](../mods/MJOLNIRHudColor/)

Instead of asking players to edit Lua files or remember console commands, any code mod can declare a `"settings"` schema in its `mod.json`. The launcher automatically renders a **Settings** panel on that mod's card in **My Mods**, validates input, and writes a flat JSON file that both Lua mods and native C DLLs can read without extra dependencies.

---

## Architecture and storage layout

User settings are stored **outside** `ue4ss/Mods/<ModId>/`:

```text
<game_binaries>/ue4ss/mjolnir-settings/<ModId>.json
```

Where `<game_binaries>` is `Meteorite/Binaries/Win64` on Steam and `Meteorite/Binaries/WinGDK` on Xbox Game Pass.

Keeping user settings outside the mod's install directory enforces two invariants:

1. **Signed mod integrity stays intact.** The launcher verifies every installed code mod's `tree_digest` against its Ed25519-signed release manifest. Writing user config inside `ue4ss/Mods/<ModId>/` would immediately mark the mod as `modified`.
2. **Mod updates never wipe player choices.** Updating or reinstalling `<ModId>` replaces `ue4ss/Mods/<ModId>/` while leaving `ue4ss/mjolnir-settings/<ModId>.json` untouched.

### On-disk JSON format

Every settings file uses a flat, primitive-only JSON object:

```json
{
  "schema_version": 1,
  "values": {
    "preset": "custom",
    "custom_color": "#00FF88",
    "recolor_menus": true,
    "enable_hotkey": true
  }
}
```

- `schema_version` is currently `1`.
- `values` maps each setting `id` to a JSON primitive (`string`, `boolean`, or `number` — never nested objects or arrays).
- The launcher writes atomically via a `.tmp` file and rename ([`apps/launcher/src-tauri/src/mod_settings.rs`](../apps/launcher/src-tauri/src/mod_settings.rs)).

---

## 1. Declaring `"settings"` in `mod.json`

Add a top-level `"settings"` array to your mod's `mod.json`. Here is [`mods/MJOLNIRHudColor/mod.json`](../mods/MJOLNIRHudColor/mod.json):

```json
{
  "version": "0.1.0",
  "summary": "Recolor Halo Campaign Evolved's menus and in-game HUD at runtime with presets or any hex color",
  "category": "tweaks",
  "slug": "mjolnir-hud-color",
  "settings": [
    {
      "id": "preset",
      "type": "select",
      "label": "Theme preset",
      "description": "Choose a built-in HUD/menu color theme, pick Custom for any hex color, or Default to keep the shipped Halo cyan.",
      "section": "Appearance",
      "default": "amber",
      "options": [
        { "value": "amber", "label": "Amber (Classic Gold)" },
        { "value": "emerald", "label": "Emerald (Tactical Green)" },
        { "value": "crimson", "label": "Crimson (Red)" },
        { "value": "violet", "label": "Violet (Purple)" },
        { "value": "white", "label": "White (Monochrome)" },
        { "value": "custom", "label": "Custom hex color..." },
        { "value": "default", "label": "Default (Shipped Cyan)" }
      ]
    },
    {
      "id": "custom_color",
      "type": "color",
      "label": "Custom base color",
      "description": "Any #RRGGBB hex color. A full 6-shade palette (base, accent, highlight, muted, deep) is derived automatically.",
      "section": "Appearance",
      "default": "#FF8C19",
      "visible_when": { "field": "preset", "equals": "custom" }
    },
    {
      "id": "recolor_menus",
      "type": "boolean",
      "label": "Recolor menus",
      "description": "Also apply the theme to the main menu, pause menu, and frontend screens. Turn off to recolor only the in-game HUD.",
      "section": "Behavior",
      "default": true
    },
    {
      "id": "enable_hotkey",
      "type": "boolean",
      "label": "Enable F5 preset cycling",
      "description": "Allow pressing F5 in-game to cycle through built-in presets on the fly.",
      "section": "Behavior",
      "default": true
    }
  ]
}
```

### Supported field types

| `type` | JSON value | Launcher control | Type-specific properties & validation |
|---|---|---|---|
| `"color"` | `"#RRGGBB"` string | Color swatch picker + hex input | Normalized to uppercase `#RRGGBB` (`#RGB` expands to `#RRGGBB`) |
| `"select"` | `string` | Dropdown select | `options`: array of `{ "value": string, "label": string }`; value must match an option |
| `"boolean"` | `boolean` | Toggle switch | — |
| `"number"` | `number` | Range slider (when `min` & `max` are set) + numeric input | Optional `min`, `max`, `step`; finite numbers clamped to `[min, max]` |
| `"string"` | `string` | Text input | Optional `placeholder`, `max_length` (defaults to 256) |

### Common field properties

- **`id`** *(required)*: alphanumeric + `_` / `-` identifier matching what your mod reads.
- **`type`** *(required)*: one of `"color"`, `"select"`, `"boolean"`, `"number"`, `"string"`.
- **`label`** *(required)*: human-readable label displayed in the launcher.
- **`default`** *(required)*: default primitive value matching `type`.
- **`description`** *(optional)*: helper text displayed beneath the control.
- **`section`** *(optional)*: groups related settings under a shared heading in the panel.
- **`visible_when`** *(optional)*: `{ "field": "<other_id>", "equals": <primitive> }` — hides the control in the launcher unless `<other_id>` currently equals that value.

### Launcher components and Tauri commands

The launcher UI is completely schema-driven — mod authors never need to edit launcher code to add settings for a new mod:

- **Rust backend** ([`apps/launcher/src-tauri/src/mod_settings.rs`](../apps/launcher/src-tauri/src/mod_settings.rs)): exposes `get_mod_settings`, `save_mod_settings`, and `reset_mod_settings`, validates `mod_id` against path traversal, normalizes every value against the schema, and sets `has_settings: true` on `ModEntry` whenever a mod's `mod.json` declares a non-empty `"settings"` array.
- **React components** ([`apps/launcher/src/components/mod-settings/`](../apps/launcher/src/components/mod-settings/)): `ModSettingsPanel.tsx` and `SettingControl.tsx` render the collapsible **Settings** panel directly on any script mod card in **My Mods** ([`Library.tsx`](../apps/launcher/src/components/Library.tsx)), with per-field reset, **Reset defaults**, and **Save changes**.

---

## 2. Reading settings in UE4SS Lua mods

The canonical zero-dependency Lua helper lives at [`mods/MJOLNIRCore/Scripts/ModSettings.lua`](../mods/MJOLNIRCore/Scripts/ModSettings.lua).

Because UE4SS's `require()` searches a mod's own `Scripts/` folder (and `ue4ss/Mods/shared/`), **not** sibling mod folders, each Lua mod that uses settings ships a byte-identical copy of `ModSettings.lua` in its own `Scripts/` directory. [`tools/tests/test_mod_settings.lua`](../tools/tests/test_mod_settings.lua) verifies parity in CI so copies never drift.

### Basic usage

```lua
local ModSettings = require("ModSettings")

local SETTING_DEFAULTS = {
    preset        = "amber",
    custom_color  = "#FF8C19",
    recolor_menus = true,
    enable_hotkey = true,
}

local lastRaw = nil
local settings = {}

local function syncSettings()
    local loaded, raw = ModSettings.load("MyModName", SETTING_DEFAULTS)
    if raw == lastRaw and next(settings) ~= nil then
        return false -- unchanged on disk
    end
    lastRaw = raw
    settings = loaded
    return true
end
```

### API summary (`ModSettings.lua`)

- `ModSettings.load(modId, defaults, opts)` → `values, rawText, resolvedPath`
  - Resolves `<game_binaries>/ue4ss/mjolnir-settings/<modId>.json` automatically on both Steam (`Win64`) and Xbox Game Pass (`WinGDK`) using the script's own path via `debug.getinfo`.
  - Parses the JSON without external dependencies, merges only keys present in `defaults` whose runtime type matches (`type(v) == type(default)`), and falls back cleanly to `defaults` if the file is missing, empty, or corrupt.
  - Returns the raw file string as `rawText` (or `""` if no file exists) so mods can detect on-disk edits cheaply without clobbering runtime overrides.
- `ModSettings.configPath(modId, scriptPath)` → resolved path string (or `nil`).
- `ModSettings.ue4ssRoot(scriptPath)` → `<game_binaries>\ue4ss` root string (or `nil`).
- `ModSettings.parseJson(text)` → decoded Lua value (or `nil, err`).
- `ModSettings.merge(defaults, parsed)` → new table with defaults merged.

### Keep it event-driven (no polling loops)

Do **not** poll the settings file on a tick or timer loop. Re-check `ModSettings.load` only at natural lifecycle boundaries — startup, `PlayerController:ClientRestart`, menu/HUD open hooks, and an optional console `reload` command (e.g. `mjolnir_hud_color reload`). That way, players can even change a setting in the launcher while the game is running and pick it up on the next screen transition or console reload with zero per-frame overhead.

> **PR capability checklist:** Because `ModSettings.lua` reads `<ue4ss>/mjolnir-settings/<ModId>.json` via `io.open`, remember to check the **File I/O** capability box and note read-only settings loading in your code-mod pull request ([`contributing_code_mods.md`](contributing_code_mods.md)).

---

## 3. Reading settings in native C DLL mods

Native C mods can include the header-only C99/C11 library [`native/include/mjolnir_mod_settings.h`](../native/include/mjolnir_mod_settings.h). It has zero external dependencies (standard C library + optional `Windows.h` for `GetModuleFileNameA`) and compiles cleanly under MSVC `/W4 /WX`.

### Usage in a native DLL

```c
#include <windows.h>
#include "../include/mjolnir_mod_settings.h"

static void load_my_mod_settings(void) {
    char path[MAX_PATH];
    if (!mjolnir_settings_path_from_address(
            (const void *)&load_my_mod_settings,
            "MJOLNIRHudColor",
            path,
            sizeof(path))) {
        return;
    }

    MjolnirModSettings cfg;
    if (mjolnir_settings_load_file(&cfg, path)) {
        const char *preset = mjolnir_settings_get_string(&cfg, "preset", "amber");
        int recolor_menus = mjolnir_settings_get_bool(&cfg, "recolor_menus", 1);

        float r = 1.0f, g = 0.55f, b = 0.10f;
        if (mjolnir_settings_get_color_linear(&cfg, "custom_color", &r, &g, &b)) {
            /* r, g, b are UE5 linear-light RGB ready for FLinearColor */
        }
        (void)preset;
        (void)recolor_menus;
    }
    mjolnir_settings_free(&cfg);
}
```

### C API overview

| Function | Purpose |
|---|---|
| `mjolnir_settings_path_from_address(addr, mod_id, out, cap)` | Resolves `<ue4ss>\mjolnir-settings\<mod_id>.json` from any function/static address inside your DLL (handles `ue4ss/Mods/<Mod>/native/*.dll` and `ue4ss/Mods/<Mod>/*.dll`) |
| `mjolnir_settings_path_from_dll_path(dll_path, mod_id, out, cap)` | Pure path-string version of the resolver (testable without Windows module lookup) |
| `mjolnir_settings_path_from_exe(mod_id, out, cap)` | Resolves via the host game executable's directory (`<game_binaries>\ue4ss\mjolnir-settings\<mod_id>.json`) |
| `mjolnir_settings_load_file(&cfg, path)` / `mjolnir_settings_parse(&cfg, json)` | Initializes `cfg` and loads/parses `{ "schema_version": 1, "values": { ... } }` |
| `mjolnir_settings_get_string` / `get_bool` / `get_number` | Type-safe value getters with caller-supplied defaults |
| `mjolnir_settings_get_color_rgb(&cfg, key, &r, &g, &b)` | Parses `#RRGGBB` / `#RGB` into 8-bit sRGB channels (`0..255`) |
| `mjolnir_settings_get_color_linear(&cfg, key, &r, &g, &b)` | Parses `#RRGGBB` / `#RGB` and converts directly to linear-light RGB (`0.0..1.0`) for UE5 `FLinearColor` |
| `mjolnir_settings_free(&cfg)` | Releases all memory allocated by the parsed settings table |

Unit tests live in [`native/include/test_mod_settings.c`](../native/include/test_mod_settings.c) and run in CI via [`native/include/test-mod-settings.ps1`](../native/include/test-mod-settings.ps1).

---

## Testing your mod's settings locally

1. Add your `"settings"` array to `mods/<YourMod>/mod.json`.
2. Add your mod to `tools/tests/test_mod_settings.lua` if you ship a copy of `ModSettings.lua`, and run:
   ```powershell
   lua tools/tests/test_mod_settings.lua
   ```
3. Run the launcher in dev mode (`cd apps/launcher && pnpm tauri dev`), open **My Mods**, click **Settings** on your mod's card, and confirm your controls render, save to `ue4ss/mjolnir-settings/<YourMod>.json`, and reload cleanly in-game.
