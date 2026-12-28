# Translating MJOLNIR

English (`en`) and Latin American Spanish (`es-419`) are included. The game and
the launcher have separate language settings. A player can run the launcher in
Spanish and play in English, or the other way around.

| Where | Automatic selection | Change it manually |
| --- | --- | --- |
| Launcher | Windows display language, with the browser language as a fallback | **Launcher settings → Launch → Launcher language**. Changes immediately and persists locally. |
| Game | Halo's current text language, read from Unreal | **My Mods → Mod settings → MJOLNIRCore → In-game language**. Install the mod first, then save and restart Halo. |

En español, usa **Ajustes del iniciador → Inicio → Idioma del iniciador** o
**Mis mods → Ajustes de mods → MJOLNIRCore → Idioma del juego**. Guarda los
ajustes del mod y reinicia Halo si cambiaste el idioma del juego.

Automatic selection looks for an exact language tag and then the first
registered variant of the same language. For example, `es`, `es-MX` and
`es-ES` currently use `es-419`. Unknown languages and missing messages fall
back to English. In automatic mode, the in-game UI checks for changes on the
game thread as menus and matches run. Neither setting changes Halo's language,
voice acting, matchmaking or the language other players see.

## Fix a translation

Edit the UTF-8 JSON file for the affected screen. A translation change only
needs the corresponding catalog. You can contribute to either one independently.

* [In-game text](../../mods/MJOLNIRCore/Locales/es-419) includes `ui.json` for
  menu labels, `lobby.json`, `hud.json`, `post.json` for results and voting,
  `mode.json`, `medal.json`, `chat.json` and the other multiplayer screens.
* [Launcher text](../../apps/launcher/src/i18n/es-419) includes `shell.json` for
  navigation and preferences, `fields.json` for built-in mod settings and
  files for the launcher pages and shared controls.

Keep the keys on the left. Translate the values on the right. For example,
these entries come from the game catalogs.

```json
{
  "common.player_wins": "GANA {player}",
  "post.kills": {
    "one": "{count} BAJA",
    "other": "{count} BAJAS"
  }
}
```

* Keep each message in its original file. The part before the first dot
  identifies the file. Keep every placeholder, including its spelling and
  number of uses. Move it within the sentence as needed. The UI substitutes
  the values once, so a player called `{player}` or `100%` displays literally.
* Keep `one` and `other` for every count message. The game uses `one` for 1
  and `other` otherwise. The launcher uses the selected language's
  `Intl.PluralRules`, which may also select `zero`, `two`, `few` or `many`.
  Add those forms to the launcher pack as needed, using the placeholders
  from `other`. The launcher uses `other` for an omitted extra form.
* Keep controller glyphs, command names, key bindings and technical identifiers
  intact. Use plain text. Preserve intentional line breaks (`\n`) and spacing
  between controller prompts. The on-screen keyboard's `common.keyboard_extra`
  row holds exactly ten Unicode characters.
* Prefer a short, familiar term in a button or column heading. Try the longest
  label with a long player name and a full scoreboard. Check accents in
  capitals, menus, text entry and the post-game timeline.

## Start a new language

Run commands from the repository root. Choose a unique language tag such as
`fr` or `pt-BR` and the language's name as its speakers write it. Use the same
tag in both catalogs when contributing both.

### Game

Python 3 and its standard library are enough to generate and check a pack.
For example, to start a French translation, run

```sh
python tools/localization/catalog.py init fr "Français"
```

This creates `mods/MJOLNIRCore/Locales/fr/` from the English source messages
and adds a choice in [MJOLNIRCore/mod.json](../../mods/MJOLNIRCore/mod.json).
Translate the generated files, then run

```sh
python tools/localization/catalog.py check
python tools/tests/test_language_packs.py
```

To compare an existing translation with the latest English, use
`python tools/localization/catalog.py export PATH_TO_NEW_DIRECTORY`. This leaves
the registered languages alone.

### Launcher

Use Node.js 22 and pnpm. From the repository root, run

```sh
pnpm --dir apps/launcher install --frozen-lockfile
pnpm --dir apps/launcher locales init fr "Français"
```

Translate the new files under `apps/launcher/src/i18n/fr/`. The generator
adds the language to [languages.json](../../apps/launcher/src/i18n/languages.json).
The launcher bundles the JSON and builds its selector from that list.
Check the result with

```sh
pnpm --dir apps/launcher locales check
pnpm --dir apps/launcher test:locales
pnpm --dir apps/launcher build
pnpm --dir apps/launcher test:ui languages.spec.ts
```

The UI tests use Edge on Windows. On other systems, install the browser
with `pnpm --dir apps/launcher exec playwright install chromium` first.

Use `pnpm --dir apps/launcher locales export PATH_TO_NEW_DIRECTORY` for a
fresh English reference. Relative paths for this command start in
`apps/launcher`.

Both generators refuse to overwrite an existing pack. The checks catch
duplicate keys, missing and extra entries, changed placeholders, empty
strings and incomplete plural forms. The initial English template passes
structural checks too, so review any English left in the files before
submitting them.

## Verify and contribute

1. Select the new language manually. Check small and large windows. In the
   launcher, try **Ctrl+K**, settings, updates and a confirmation dialog.
   The [launcher tests](../../apps/launcher/README.md#tests) use simulated
   data and cover English and Spanish.
2. For a game pack, follow the [development setup](../../README.md#installation)
   with a matching build of the mods. Test the lobby, server list, settings,
   a private match, scoreboard, podium, results and voting. Switch back to
   English and check that labels return to their normal size. Try a narrow
   aspect ratio as well as widescreen.
3. Open a pull request with the translated files and any changed registry.
   Follow the [code mod guide](../../docs/contributing_code_mods.md#versioning)
   for game changes, including a version bump for each changed mod. Mention
   what you tested and any screens that still need review. Leave generated
   English references and local settings out of the change.

## Adding new UI text

English lives next to the code that displays it. Use a stable message ID and
literal English. Keep game IDs, network values, persisted data, user text,
map titles, file paths and diagnostics separate from the translated label.

```lua
L("ui.back", "BACK")
L("common.player_wins", "{player} WINS", { player = name })
L.plural("post.kills", kills, "{count} KILL", "{count} KILLS")
```

Use the existing `L` for the mod. Bind fixed widget labels by field name in
[WidgetText.lua](../../mods/MJOLNIRCore/Scripts/WidgetText.lua) and reserve
space for long labels in the screen's layout. New game sections also go in
[Language.lua](../../mods/MJOLNIRCore/Scripts/Language.lua). Each UE4SS mod
has its own Lua state. The copies of `Scripts/Locale.lua` provide the same
English fallback during staggered updates. The locale tests check they agree.

```tsx
t("shell.language", "Launcher language")
```

For the launcher, use `t` for text, `plural` for counts and `rich` for
sentences containing React elements such as links. Give the extractor literal
keys and English strings. Translate at render time so the current screen can
switch languages. Add each new message to all registered packs. Run the
catalog check and the relevant layout tests.

The current fonts, capital mapping and controller keyboard have been
exercised with English and Spanish. Other scripts may need additional glyphs,
case handling, text direction or input support. More complex in-game plural
rules require changes to the Lua runtime and game catalog checks.
