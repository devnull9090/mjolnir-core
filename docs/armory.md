# Armory: looks for Spartans and weapons

The Armory is MJOLNIR's full-screen editor for a player's look: armor set,
helmet, armor color and the skin of every weapon. Looks can be saved, and
shared on the Hub with a rendered picture.

This page is the contract between its parts. Measured on CU5 build 1174353.

## Opening it

| From | How |
| --- | --- |
| Main menu | **ARMORY** in the [MJOLNIR panel](mod_menu.md) |
| Lobby | Select your own name, then **ARMORY** on your player card |
| A match | **Pause → MJOLNIR Tools → ARMORY** |
| A link | `mjolnir://look/<code>`, or the look's page on the Hub |
| Console | `mjolnir_armory [open, close or state]` |

The entries show only while the mod is installed and on. Back returns to the
screen it was opened from: in a match, the tools list over the pause menu. The
pause entry is for one local player, since the screen, and a mixed helmet, are
the first player's.

The panel's own request works only at the main menu ([mod_menu.md](mod_menu.md)),
so the lobby and the pause menu read the Armory's entry there for its label and
run the console command. The lobby's cooked screen has no spare button in its
menu column. The player card's kick and ban row is never used on your own card,
and holds the button there.

## Looking around the figure

| | Mouse and keyboard | Controller |
| --- | --- | --- |
| Turn | Drag the figure | Hold **LT** or **RT** |
| Stop or start the slow turn | **F1** | **X** |
| Zoom | Mouse wheel | Click the right stick: near, and back |
| Look along it, zoomed in | Drag up or down | |

Whatever is shown turns slowly by itself, 8 degrees a second. It waits while you
hold it and goes on four seconds after you let go. An engine component turns it,
and the preview is then drawn 30 times a second; standing still, only when
something changes. It has as many pixels as the game itself shows, up to
3840x2160.

The Helmet tab starts near the helmet; every other tab shows the whole figure.
A shared picture shows the front, or the way you turned the figure if it stands
still.

## What the engine gives us

- A choice is a gameplay tag (`Blam.Customization.<Object>.<Skin>`) in
  `BlamGameUserSettings.ObjectCustomizationNames`, one per object.
- The game turns each tag into a pair of small numbers (object definition,
  selection) from `player_model_customization_globals`. Those pairs are part of
  the simulation's player configuration, so they reach every machine at join and
  on a change, in a match too. Nothing of ours is involved.
- A Spartan has two regions, `body` and `head`. A shipped set names both. Armor
  colors are separate sets, not a tint.
- Equipping changes the living body a few seconds later, without a respawn, on
  the player's own machine. On another machine the simulation has the new look
  as soon, but the model keeps the old one until the player's next spawn.
  Shipped armor does the same (two copies, 2026-12-22).
- 76 armor sets have a number. **Default** has none: the game sends nothing for
  it. In a MJOLNIR match it has one of ours, so that it can be mixed (see
  "Variants without a number").
- 57 of the 76 have a helmet that is a mesh of its own. The other 19 (`Og_001`
  and the 18 `Classic_*` sets) are one piece, and can neither lend a helmet nor
  take one.

## Rules

1. **Ownership is the game's answer.** `MeteoriteUIStatics:IsDLCPurchased(pc,
   PackageName)` is asked for every piece, body and helmet separately, each time
   a look is applied, and only what it says yes to is written to the game's
   settings.
2. **Rewards are for everyone in MJOLNIR matches.** A challenge reward or
   Halo Waypoint unlock the player has not earned can be equipped all the same,
   marked **MJOLNIR MATCHES ONLY**. It is not unlocked: the campaign and the
   game's own menus do not have it. See "Lent rewards". Pieces that come with an
   edition or add-on (the Foundry and Alpha Halo packs) are not lent. Variants
   the game offers nowhere are lent to everyone.
3. **Everything can be looked at.** The preview shows every piece in the game's
   tables, on the figure, and a draft or a saved look can hold locked ones.
   EQUIP, APPLY LOOK, a shared look and its picture take the resolved look: what
   the player can wear. They name what was left out.
4. **A look is untrusted input.** It holds tag names only: no paths, no indices,
   no code. Unknown names are dropped and reported.
5. **Nothing is saved or shared without a press.** Closing the editor without
   Equip puts back what was equipped when it opened.

## Look document, version 1

```json
{
  "schema_version": 1,
  "armor": {
    "set": "Blam.Customization.MasterChief.MKV_Blue_001",
    "helmet": "Blam.Customization.MasterChief.Ship_003",
    "color": "#1240ff"
  },
  "weapons": {
    "Blam.Customization.AssaultRifle": "Blam.Customization.AssaultRifle.Og_001"
  }
}
```

- `armor` and `weapons` are both optional; at least one entry is required.
  A look without `weapons` leaves the weapon skins alone.
- `helmet` is optional and means "the helmet of that set". Leave it out when it
  is the set's own. Between two sets that cannot mix, it is a valid look and
  the set's own helmet shows.
- `color` is optional: the player's own color over the set's, `#rrggbb` in lower
  case. On a set that takes none it is a valid look and is left out.
- Names match `^Blam\.Customization\.[A-Za-z0-9_]+(\.[A-Za-z0-9_]+)?$`, at most
  96 characters. A weapon's skin must be a child of its key. At most 24 weapons.
- Unknown keys are refused. The canonical form has sorted keys, no spaces and
  is at most 8 KiB.

## Parts

| Part | Where | Job |
| --- | --- | --- |
| Catalog | `mjolnir customization` in `crates/blam-cli`, `crates/ue-asset` | Reads the tables, the globals tag and the mesh lists from the game; writes the catalog the editor and the Hub read; checks a look |
| Editor | `mods/MJOLNIRArmory`, `WBP_MJOLNIRArmory` in chunk 984 | Browse, preview, equip, save, share, download |
| Pictures | `mjolnir_look_render` and `mjolnir_hub_upload` in `native/lobby` ([hub_exports.md](../native/lobby/hub_exports.md)) | Makes the picture and its thumbnail from an exported render, and sends them from one fixed folder to the Hub |
| Helmet sync | `native/map_registry` ([helmet_exports.md](../native/map_registry/helmet_exports.md)) | Carries a helmet that differs from the set to every MJOLNIR machine |
| Hub | `hub/src/lib/api/looks.ts`, `/looks` | Store, search, moderate and show looks |
| Launcher | `mjolnir://look/<code>` | Leaves the code in `MJOLNIRLobby\native\pending_look.txt`; the Armory opens the look, previewed and not equipped |
| Other mods | `armory_api.lua` in `mods/MJOLNIRArmory/Scripts` | Dresses a cinematic Spartan in a saved look, from what the player can wear. It equips nothing |

## Lent rewards

- `mjolnir_loadout_set` ([helmet_exports.md](../native/map_registry/helmet_exports.md))
  puts the reward's number in the place of the game's own in the player's
  configuration, in a MJOLNIR match only. The pair is the simulation's own kind,
  so every machine shows it without any code of ours.
- It is worn over the skin the game has equipped. Equip another one in the
  game's own menu and that shows instead; go back and the reward is on again.
- The game's settings, profile and unlocks are not touched. The choice is kept in
  `MJOLNIRArmory.looks.json` and made again at the start of each session.

## What the game has beyond this

Read from the models and tables of build 1174353. A Spartan has two regions,
body and head, and a weapon has one: there are no separate shoulders, visors,
gloves or attachments. No table lists skins for vehicles, grenades or equipment.

A few variants exist in the models without a table row, a name or a number:
`stone_001` (Spartan, Needler), `dev_001`, `gold_001`, `green_001`, `orange_001`
and `yatala_001` (assault rifle), `stanchion` (sniper rifle) and `noblade`
(energy sword). The five of the assault rifle have the default's meshes and
materials, so there is nothing to choose. The other four are in the Armory, last
in their lists. `ship_002` to `ship_008` are assault rifle parts that no variant
uses. `mjolnir customization catalog` lists all of them as `hidden`.

## Variants without a number

- They travel as a pair of the simulation's own kind whose selection is
  `127 - n`, where `n` is the variant's place in the object's model. No shipped
  selection is near that. The native half answers for such a number with the
  variant itself, so the simulation dresses it like any other.
- A machine without MJOLNIR finds no such selection and shows the default.
- They are worn like a lent reward: in MJOLNIR matches only, and never written
  to the game's settings.
- `mods/MJOLNIRArmory/Scripts/extras.lua` lists them. It is generated: run
  `mjolnir customization extras` after a game update, with `helmet-mask`,
  `armor-parts`, `meshes` and `hub-names`. It leaves out what looks like a
  piece the game offers.

## Custom colors

- The preview softens one thing. The visor of the Mark V colors is a layer of
  bare metal with almost no roughness, a mirror: with no world around it to
  reflect, it showed the stage's lights as a glare. `Wardrobe.softener`
  (`wardrobe.lua`) raises the roughness of any such layer, on the preview's own
  figure and on [the podium's](multiplayer_postgame.md#the-podium), never on a
  player's.
- The game's Mark V and Mark V Classic colors are one material each with a tint.
  **CUSTOM**, after the game's own swatches, puts any color over that tint. No
  other set has a material that takes one, and weapons have none.
- Under a custom color the player wears the shipped color nearest to it. That is
  what a machine without MJOLNIR shows.
- The color travels in the player's configuration as three pairs of object 18,
  which the game does not have: 7 bits each of red, green and blue. It is sent
  only in a MJOLNIR match and only with the set it was made for, so it is there
  at join, for late joiners and in films, without any message of ours.
- The configuration holds 19 pairs. With 16 weapon skins on, or 15 and another
  set's helmet, there is no room for a color, and EQUIP says so.
- MJOLNIRLevelLoader paints each player (`teams.lua`, `armor_paint.lua`) on the
  game's own events for a body that starts and for meshes that change. In a team
  game the team's color is shown.
- A helmet of another set takes the color only if its material has the same tint.

## Mixed helmets

- Both sets need a body and a head that are apart. On the HELMET tab, helmets
  that do not go on the chosen set are faded and listed last. They can be looked
  at, and the panel says why they do not fit.
- The simulation's player configuration is a list of (object, selection) pairs
  and uses the first pair of each object. The helmet travels as a second
  Spartan pair after the game's own, `(0, donor)`, where the donor is the set
  the helmet comes from. There is no message of ours.
- It is sent only in a MJOLNIR match, and only while the player wears the body
  it was chosen for. Put on another set in the game's own menu and it stays
  home; go back to that body and it is sent again.
- A machine with MJOLNIR shows the mixed helmet. One without shows the body's
  own.
- Every machine has to know which sets can mix, the ones whose player mixes
  nothing included. MJOLNIRLevelLoader gives the native half that mask at
  startup, from `Scripts/helmet_mask.lua`. The file is generated from the
  game's meshes: run `mjolnir customization helmet-mask` after a game update
  that adds armor.
- The game saves the set and knows no helmet apart from it. The Armory keeps
  the mix in `ue4ss/mjolnir-settings/MJOLNIRArmory.looks.json`, beside the saved
  looks, and sends it again at the start of each session if the same set is
  still worn.

## Shared looks

A look is shared as **public** (listed) or **unlisted** (by its link or
eight-character code only). Sharing needs a launcher sign-in whose key has the
`looks:write` scope; a player who paired before that scope existed signs in
again.

| Upload | Size | At most |
| --- | --- | --- |
| Picture | exactly 16:9, 1280x720 to 2560x1440 | 4 MiB |
| Thumbnail | exactly 640x360 | 512 KiB |

Both are PNG or JPEG. The game's side sends JPEG and holds its own thumbnail to
200 KiB. The name and the pieces publish at once; the pictures wait for a
moderator, and until then only their owner and the moderators see them.
Replacing a look's pieces removes its pictures. An account can keep 100 looks.

## Team games

On the Firefight update (CU5), you keep your armor, helmet and weapon skins.
Mark V and Mark V Classic wear the game's red or blue finish for the match.
Other sets keep their own finish. A thin red or blue rim shows which team a
Spartan is on. Your saved look stays the same, including your personal color
on [the podium](multiplayer_postgame.md#the-podium).

A hit on a Spartan's shield flashes gold. The weaker the shield, the stronger
the flash. A turquoise flash marks an overshield hit. These cues also work
in free-for-all, where there is no team rim. They leave damage, shield
capacity and recharge unchanged. CU4 still uses the Classic team armor.
