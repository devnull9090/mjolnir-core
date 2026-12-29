# Helmet exports of `mjolnir_map_registry.dll`

They let a player wear the helmet of one armor set with the body of another,
and carry that choice to every machine that has this DLL. A machine without it
shows the body's own set.

## How it travels

The simulation's player configuration lists (object, selection) pairs. The DLL
adds a second Spartan pair, `(0, donor)`, after the ones the game wrote. The
simulation sends the configuration at join and whenever it changes, and uses
only the first pair of an object. On each machine with the DLL, a second hook
puts the donor set's helmet on the player when the simulation dresses them.
The donor is sent only

- in a MJOLNIR match (`mjolnir_helmet_match`, which `MJOLNIRLevelLoader` calls
  before every map),
- while the player wears the body it was chosen for, and
- for the first local player. A second one on the same machine keeps the whole
  set they chose.

There is nothing to send, poll or repeat from Lua.

Two more things travel the same way:

- **A variant without a selection.** `127 - n` stands for variant `n` of the
  object's model, as a selection, a donor or a body. A third hook, on the
  function that looks a selection up, answers for those the simulation does not
  know. It works in films as well.
- **A color.** Three pairs of object 18, after everything else and only if they
  fit: red, green and blue, 0 to 127 each. The simulation accepts them and has no
  use for them. The dress hook notes the color of each player for Lua.

Selections are the second number of the pair that `CustomizationIndicesLookup`
gives for a gameplay tag; for a Spartan the first is 0.

## Loading

```lua
local fn, err = package.loadlib(dll, "mjolnir_helmet_ready")
```

`dll` is `MJOLNIRLevelLoader`'s `native\mjolnir_map_registry.dll`. Load that
file, not a copy: a second copy has its own state and refuses to install. An
older DLL has no such export, and `fn` is then nil. A call that returns nothing
could not be made; treat it as false and ask again later.

The DLL stays loaded for the life of the game. A Lua reload finds the hooks,
mask, donor and match as they were, so set or clear the donor on load.

Order: `mjolnir_helmet_allowed` first, at the start of every session and
whether or not the player mixes anything. Until it is called every
`mjolnir_helmet_set` is refused, and no other player's helmet shows here.
`MJOLNIRLevelLoader` installs the hooks when a match starts, so
`mjolnir_helmet_ready` is only for the UI, to know whether mixing works.

## Calls

| Call | Returns | Meaning |
| --- | --- | --- |
| `mjolnir_helmet_ready()` | `true, "ok"` or `false, why` | Installs the hooks on the first call that finds the simulation loaded. `why` is `the simulation is not loaded yet` when it is worth asking again; any other refusal lasts until the game restarts |
| `mjolnir_helmet_allowed(hex)` | `true, "ok"` or `false, why` | Which selections can be mixed, as body or as donor. Anything malformed empties the mask |
| `mjolnir_helmet_set(donor, body)` | `true, "ok"` or `false, why` | `donor`: the set the first local player's helmet comes from. `body`: the set it was chosen for. Both 0 to 127, both required, both in the mask, and different. Installs the hooks if needed. After a `false` there is no donor |
| `mjolnir_helmet_clear()` | `true` | No donor: the body's own helmet |
| `mjolnir_loadout_set(text)` | `true, "ok"` or `false, why` | Skins the first local player wears in MJOLNIR matches in place of the game's own: all of them at once, as `definition:selection:chosen` joined by single spaces, or `""` for none. `definition` is the first number of the tag's pair, 0 to 18. `chosen` is the selection the game's settings have now, or -1 when it has none: with another one in its place the skin is not sent. After a `false` there are none |
| `mjolnir_paint_set(color, body)` | `true, "ok"` or `false, why` | The first local player's armor color in MJOLNIR matches, `red << 14 \| green << 7 \| blue` with 7 bits each, sent while the set with selection `body` is worn. `nil` for none. After a `false` there is none |
| `mjolnir_paint_get(player)` | `color` or `nil` | The color simulation player 0 to 15 was last dressed with |
| `mjolnir_helmet_match(on)` | as `ready`; off always `true, "ok"` | For `MJOLNIRLevelLoader` only: whether the map about to load is a MJOLNIR match. On also installs the hooks |
| `mjolnir_helmet_get(player)` | `body, donor, worn` or `nil` | What simulation player 0 to 15 was last dressed from. `body` or `donor` is nil when there is none. `worn` is whether the donor's helmet went on. A slot keeps its last answer after the player leaves |
| `mjolnir_helmet_state()` | table | Below. Changes nothing |

### The mask

1 to 32 hex digits, the highest selections first and selection 0 in the lowest
bit. No `0x`, no spaces. `"2"` allows selection 1 only. Selection `n` is bit
`n % 4` of digit `n // 4`, counted from the right:

```lua
local digits = {}
for i = 1, 32 do digits[i] = 0 end
for n in pairs(mixable) do -- selection numbers, 0 to 127
    local at = 32 - n // 4
    digits[at] = digits[at] | 1 << n % 4
end
for i = 1, 32 do digits[i] = string.format("%x", digits[i]) end
allowed(table.concat(digits))
```

A selection belongs in it when Unreal has a head mesh of its own for it. Build
it from the mesh data, not from a list of numbers. Of the 76 shipped Spartan
selections, `og_001` and the `classic_*` ones have no separate head: as donor
they would leave the player without a helmet, as body with two.

The mask is also what lets this machine show other players' helmets. Set it
wherever a MJOLNIR match can start, even when the local player mixes nothing.

### State

| Field | Meaning |
| --- | --- |
| `state` | `waiting` (not installed yet), `installed`, `refused` (the simulation's code is as shipped), `inert` (one hook could not be placed or taken out, or something wrote over a hook since; whatever is left passes every call on, until the game restarts) |
| `why` | why it is not installed |
| `loadout`, `loadout_put` | how many skins `mjolnir_loadout_set` holds, and how many the last configuration got |
| `paint_put` | whether the color fitted the last configuration |
| `spare_picks` | how often a variant without a selection was looked up |
| `donor`, `body` | the donor and the set it was chosen for, -1 for none |
| `match` | in a MJOLNIR match: a donor is sent |
| `allowed` | how many selections the mask has |
| `team_game` | the legacy Classic armor override is active |
| `slots` | local user slots the game built a configuration for, one bit each |
| `builder_calls`, `sent` | configurations built, and those that got the donor |
| `dress_calls`, `applied` | players dressed, and those that got a donor's helmet |
| `last_send`, `last_dress` | what became of the last donor sent and the last pair received: `ok`, or why not |

## What the caller does

- Decide whether the player may wear a piece before `set`, each time a look is
  applied and again on load ([armory.md](../../docs/armory.md), "Rules"). These
  exports know numbers only.
- With a lent body, `body` is that body: the loadout is put on first.
- Clear the donor when a look without a different helmet is applied. Leaving a
  match needs no call.
- Equip the body and call `set(donor, body)` together, in either order: the
  donor waits for its body. If the player puts on another set in the game's
  own menu the donor is not sent, and it is back when they return to `body`.
- At most 18 pairs of the game's own fit beside a donor. With 19 the donor is
  not sent; 20 would make the other machines refuse the whole configuration. A
  color needs room for three.
- The legacy Classic override hides a sent donor. CU5 leaves that override
  off in team games so mixed helmets can show.

## Builds

`HaloSimulation_tag_release.dll` stamps `0x6b21bb78` (Steam) and `0x6b21bd9a`
(Game Pass), both CU5 1174353. Every function that is entered or called, or
that a layout or limit was read from, is compared with the shipped code first,
and `dress`'s one call must go to the simulation's own function or to this
DLL's team armour hook. On any difference nothing is changed.

## Tests

`build.ps1` runs `test-helmet.ps1` on the DLL it built, in CI too. CI does not
have the game: the runs on the shipped code need

```powershell
.\native\map_registry\build.ps1 -Simulation "<install>\Meteorite\Binaries\Win64\HaloSimulation_tag_release.dll"
```

on a machine that has it. Do this before every release that changes this DLL
and after every game update. The file is only read; its code runs mapped into
the test's own process, off the game.
