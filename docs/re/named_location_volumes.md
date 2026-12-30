# Place names beside the motion tracker

Reach and Halo 2 Anniversary supply the outlines, vertical limits, ordered
name list and localized text for HUD callouts. Original Halo 2 supplies
smaller, named Territories objectives. The converter imports both. The HUD
keeps the map title where no place applies.

Measured on MCC PC `2025.08.16.178512.1-Release` and
[Campaign Evolved CU5](../build_lock.md). Live checks on CU5 build 1174353
covered all five Lockout callouts and both floors of Powerhouse.

## What the installed maps contain

The scan covered 150 scenario caches, excluding shared resources and menus.
Counts below describe these files. No ODST scenario caches were available.

| Source | Maps | Evidence | Conversion policy |
|---|---:|---|---|
| Halo CE | 19 | No `locs` tags and zero ordinary trigger volumes in the MP scenarios | Map title unless a level author supplies regions |
| Halo 2 | 25 | 269 type-10 flags in 118 groups. Every group resolves to English | Callouts inside the actual Territories areas |
| Halo 3 | 27 | No `locs` or map location string list found. 182 ordinary triggers | Map title or authored regions |
| Reach | 42 | 750 volumes on 30 MP and Firefight maps. The other 12 have none | Import native volumes |
| Halo 2 Anniversary MP | 10 | 70 volumes on seven maps. The three Forge skyboxes have none | Import native volumes |
| Halo 4 | 27 | Eight volumes with five keys on `ca_gore_valley`, no matching English text or `locs`. One empty record on `wraparound` | Keep unresolved data for inspection and skip it at bake time |

**Beachhead.** The local `ff50_park.map` has 15 volumes and 14 names,
including Terrace, Bridge and Lagoon. Two volumes use Garage. The Sapien
example's `ff50_park_landing_pad` is absent from this cache. Other string
lists contain “Landing Pad”, but the map has no corresponding volume.
An editor scenario and a compiled cache can differ.

**Lockout.** Halo 2's 11 markers define five areas called “the lift”,
“the walkway”, “the roof”, “the center room” and “the cliff room”.
Only 9 of its 66 player starts fall inside those areas. Across all 25 maps,
215 of 2,557 start positions pass the same test. These counts describe
only the sampled points. At their original XYZ coordinates, none of
Lockout's 66 starts or 11 markers are inside the seven
volumes of its Anniversary remake, Lockdown. Copying remake coordinates
requires an independently verified alignment.

**Halo 3.** Blackout's `garbage_br_tower_hi` and Valhalla's `butterfly1`
are examples of why using trigger names as HUD text would be misleading.
Object placement names, spawn labels and BSP names also lack evidence of
authored HUD boundaries.

## Reproduce the source scan

Set `$mcc` to the MCC install directory. Run the
[read-only probe](../../crates/blam-cache/examples/named_locations.rs)
from the workspace root with one or more MCC scenario files.

```powershell
cargo run --locked -p blam-cache --example named_locations -- `
    "$mcc\haloreach\maps\ff50_park.map" `
    "$mcc\halo2\h2_maps_win64_dx11\lockout.map" `
    "$mcc\groundhog\maps\ca_lockout.map"
```

The probe emits a JSON line per map.
Volume and point arrays retain tag order. Coordinates and lengths are in
source world units. Each point holds XYZ and both normal angles.
`name_index` is the zero-based index in the map's `location_names`.
Missing text or indices remain null. Halo 2 has a separate `territories`
array. CE and Halo 3 report control counts, with ordinary trigger names on
Halo 3.

### Source fields

Offsets below are relative to the named root in the decoded MCC image.
Use the game's pointer and string-ID resolvers.

| Source | Scenario geometry | Scenario lookup |
|---|---|---|
| Reach | `scnr + 0x2D4` | `scnr + 0x7F4` → `locs` |
| H2A and Halo 4 | `scnr + 0x37C` | `scnr + 0x844` → `locs` |
| Halo 2 | `scnr + 0x118` netgame flags | `scnr + 0x3A0` → `unic` |

On Reach and Gen 4, each 24-byte volume holds a block of 20-byte points
at +0, height at +12, signed sink at +16 and a string ID at +20. The
`locs` root holds an ordered block of string IDs at +0 and a `unic` reference
at +12. Resolve each language's range at `unic + 0x2C + 4 * index`
(`u16 first, u16 count`). At `matg + 0x18 + 0x50 * index` each descriptor supplies
count, byte size, index pointer and text pointer. Add the localization
section mask to both pointers with 32-bit wrapping. The index consists of
(string ID, byte offset) pairs into NUL-terminated UTF-8. Display text has
to come from the list. Sword Base's `swordbase_collider` is “Yellow Lift”
and `swordbase_attic` is “Storage”.

Halo 2's 32-byte flag rows carry XYZ at +0, type at +16 and identifier
at +20. Group type 10 by identifier in placement order. Join a group's
`ge_territories_territory_<id>` key to the range at `unic + 0x10 + 4 * index`.
The descriptor is at `u32(header + 0x2E4) + 8 + 0x1C * index` in the
decompressed image and uses file offsets. Matching by array position would pick up unrelated
or unused entries on maps such as Beaver Creek.

Language 0 is English. For `es-419`, prefer Latin American Spanish (5) on
Reach and Gen 4, then Spanish (4) on all three formats. A missing translation
uses the same key's English text. The reader keeps the lookup local to the map.

The MCC Halo 2 Territories initializer (DLL RVA `0x7AE330`) accepts up to
eight flags per group. The first supplies the center. The others enlarge
the radius to the greatest horizontal distance, with a minimum of 1.
The lower reach is at least 0.1 and extends to the lowest marker. The
upper reach is at least 0.9 and includes 0.8 above the highest additional
marker. These are objective cylinders. Any conversion of their circular
footprints to scenario polygons is an approximation.

## How Campaign Evolved chooses the text

All 56 installed MJOLNIR map registrations matched a baked scenario with
an empty named-volume block and a null location globals reference. The ten
shipped scenarios under `survival/` have 185 volumes and all ten reference
`locs`. Backshore is a useful control with 20 volumes and 19 keys.

The [CU5 definitions](../../defs/hce/tag-definitions.json) and the installed
simulation agree on the layout. Addresses below are build-specific RVAs.

1. The simulation (`0x2BF100`) checks named area objects first, then
   searches `scnr.named location volumes` at +0x2A4 in order (`0x4101E0`).
   The first containing volume wins. The separate `scenario location name
   triggers` block was empty in all 80 inspected scenarios.
2. Containment (`0x40FF70`) uses a nonzero XY winding number
   (`0x2DAA50`) and the inclusive range from minimum point Z minus sink
   to maximum point Z plus height.
   Keep every vertex Z and the sign of sink. Of the 820 resolved volumes,
   793 have varying vertex heights and two have negative sink.
3. The location string ID is looked up in the ordered list referenced by
   `scnr.location name globals` at +0x664 (`0x2BEFF0`). A missing list
   entry can select slot zero. An unmatched position returns no location.
   Validate the entire join before emitting a volume.
4. The HUD update (`0x22685`) maps the index back to an ID. The Unreal
   host reads it at +0xB8 of the HUD data, resolves text (EXE
   `0x804A03E`, `0x7C854E0`) and broadcasts a change (`0x804A538`).
   `WBP_MotionTracker` binds `ChangedPlayerRespawnLocationDelegate` to
   `OnLocationChanged`, then calls `SetLocationName`.

All ten stock `locs` have a null `location name string list`. The host
loads `UI/Strings/BlamStrings.csv` and the localized `BlamStrings` entries
in `Game.locres`. For example, `backshore_forest` displays “Backshore
Forest”. Of 185 stock volumes, 184 match both their list and the CSV.
The exception is a `location_name` placeholder on `sur_c10_night`.

Each of the ten survival scenario packages also names its
`-location_name_globals_definition` asset in both
`CookedAssetsReferencedByTag` and the cooked dependency bundle.
Backshore's location asset is beside the scenario's `_Generated_` folder.
Its class is `BlamLocationNameGlobalsDefinitionTagDataAsset`.

**Why the map carries text.** None of the 532 distinct
volume keys used across Reach and H2A matched a key in the installed
`BlamStrings.csv` or its English localization. A Blam string ID and a
localized Unreal entry are separate requirements. The
[registry snapshot](../../crates/blam-live/src/stringid.rs) covers one CU4
mission, so absence there alone proves little. The
[tag loader tests](../iostore_packaging.md) show that an unknown string
ID can cause rejection of a whole tag.

### A repeatable overlap check

Use Reach Powerhouse (`30_settlement`), X 124.10, Y 226.76 in source world
units. The numbers here are one-based volume positions. These predictions
assume the scenario lookup with no overriding named area object.

```powershell
cargo run --locked -p blam-cache --example named_locations -- `
    --at 124.10 226.76 41.40 "$mcc\haloreach\maps\30_settlement.map"
```

`--at X Y Z` returns only the overlapping volumes in source order or the
containing Halo 2 objectives. An empty array indicates a gap. CE and Halo 3
still report only the controls. The probe does not simulate object overrides,
variant filtering or the HUD.

| Z | Containing volumes, in source order | First match |
|---:|---|---|
| 40.60 | 30, 37 | Powerhouse 1st Floor |
| 41.40 | 29, 30, 37 | Powerhouse 2nd Floor |
| 42.60 | 29, 37 | Powerhouse 2nd Floor |

Volume 37 is “Out of Bounds”. Sorting by key or merging same-name polygons
would risk changing the winner. Keep the original point order too. One
Observation Deck outline on Condemned even crosses itself in XY.

## Conversion and playback

1. [Cache readers](../../crates/blam-cache/src/locations.rs) follow the
   scenario references. `mjolnir cache locations <map>` prints the map identity,
   source regions and translations as JSON without staging art. Normal staging
   carries the same `named_locations` through placement and the staged IR.
2. [Level generation](../../tools/level/gen_ce_level.py) keeps regions with a
   matching name and English label. It translates each position with the BSP,
   reflects Y, and converts distances to centimetres. It preserves the two
   normal angles, signed sink, repeated keys and unused slots. See the
   [level format](../level_format.md#blamnamed_locations).
3. [The baker](../../crates/blam-cli/src/level/locations.rs) checks every
   used key, position and vertical range. Standalone maps with polygons can
   use native scenario volumes when **all** slots are known from shipped
   location tags and the host text matches the supplied labels. It builds a
   separate `locs` asset for the map, links the scenario and adds the asset
   to both preload lists. A missing string table, a foreign key, a different
   translation or an H2 cylinder keeps the entire set in `level.json`.
   Keeping the set together preserves overlap order. No global strings change.
4. [LevelLoader](../../mods/MJOLNIRLevelLoader/Scripts/native_spatial.lua)
   adds the canvas origin and sends the rows once on world sync, separately
   from triggers and kill volumes. [Native lookup](../../native/lobby/locations_core.h)
   reads the local player's current simulation position from the existing
   roster. It checks Z and XY in Unreal cm, reversing the Y comparisons so
   shared edges behave as they do in source space. H2 uses the circular
   footprint directly.
5. [The HUD](../../mods/MJOLNIRHud/Scripts/map_line.lua) checks each local
   player on its existing tick. It changes the game's tracker text when the
   label changes and rechecks the widget on the slow roster refresh. A label
   supplied by the game takes precedence. Gaps, a missing player position
   and older runtimes fall back to the title. Travel clears the table and
   a scenario code mismatch prevents stale lookups.

## Updating older conversions

The signed Level Loader includes the [118 calculated cylinders](../../mods/MJOLNIRLevelLoader/Scripts/legacy_territories.lua)
for the 25 Halo 2 maps published before Code Mods 0.93.0. The loader matches
the source game and scenario, the number of hill markers and a checksum of
all their XYZ positions in order, rounded to millimetres. This detects a
changed layout without relying on a map title or install code. The lookup
happens once on world sync. An explicit `blam.named_locations` block,
including one with empty arrays, takes precedence. Nothing writes to an
installed map, and its existing multiplayer identity stays intact.

To reproduce the compatibility table, pass one backfilled level per layout
to [the generator](../../tools/level/legacy_territories.lua) from the repository
root using Lua 5.4. It checks the compact rows against the full native upload
and emits the table on stdout. New releases should embed their own data.

Use a matching CLI, LevelLoader, Lobby DLL and HUD build. New conversions
pick up places automatically when staged again. For an older map, create a
copy of its level file from the same source cache.

```powershell
python tools/level/add_named_locations.py .\old.level.json `
    "$mcc\halo2\h2_maps_win64_dx11\lockout.map" --out .\updated.level.json
mjolnir level validate .\updated.level.json
```

Use `--cli <path>` to select a local build. Supply the original
`--transform <map>.sbsp.transform.json` for shifted conversions and for
maps without retained hill markers. The helper checks the map identity,
compares all available hill markers and refuses to overwrite authored places
or an existing output. With no resolved regions it writes nothing.

You can also save the JSON from `cache locations` and reuse it with the
standalone Python helper on a machine without the CLI. The export stays in
source coordinates. Both inputs go through the same alignment checks.

```powershell
mjolnir cache locations "$mcc\haloreach\maps\30_settlement.map" |
    Set-Content -Encoding utf8 .\haloreach--30_settlement.json
python tools/level/add_named_locations.py .\old.level.json `
    .\haloreach--30_settlement.json --out .\updated.level.json
```

Use `level validate` on bake inputs. Remastered files can already have
[post-bake fields](../level_format.md#keys-a-converted-map-adds) such as
`landscape`. Leave those fields intact and use the normal `map pack`
process, which checks the callouts separately. Existing installed packs
do not acquire a new level file until updated.

## Offline verification

The source scan produced 820 resolved polygons and 118 territory cylinders
on 62 maps. The loader and native lookup agreed with a separate source-space
calculation at 14,135 sampled positions, including 1,397 gaps. A two-seat
HUD harness checked both floors above, respawn, language selection, stock
overrides and travel. Standalone scenario readback covered Lockout,
Powerhouse, Lockdown, a stock-key control and a mismatched-label control.

## Live verification on Lockout

The local backfill retained the geometry and registration of all 26 installed
Halo 2 level files, including a second copy of Headlong. All 124 territory
centers resolved in both languages when read back from disk.

On Lockout (`LOK`) the live English tracker and native roster lookup agreed
at every stop below. These are player positions in Unreal cm. Each stop was
reached through ordinary movement, including a ride up the gravity lift.

| Player XYZ | Tracker text |
|---|---|
| −2611, −2612, −3684 | THE WALKWAY |
| −2685, −1746, −3460 | LOCKOUT |
| −533, 391, −3170 | THE CENTER ROOM |
| −452, −2119, −2469 | THE LIFT |
| 1191, 2198, −2652 | THE CLIFF ROOM |
| 2529, 438, −1799 | THE ROOF |

The lower lift pad shows the title. Approach the bridge from the upper
landing to see the lift name. Leaving an area restored the centered title.
Spanish was checked through the running lookup. Split screen and changing
languages on the widget still need live checks.

## Live verification on Powerhouse

Reach's `30_settlement` supplied 37 volumes using 22 distinct labels. The
local test used `PWH` because `PWR` already belonged to Pelican Warfare.
Powerhouse and Anniversary's Lockdown both passed `level validate`. Removing
the block and backfilling from saved source data reproduced the fresh
conversion on each map. The Lockdown check was offline.

In a private solo Slayer match, the player walked from the shed to the
powerhouse and up its curved stairs. The tracker and native lookup agreed
at all of these positions in source world units. The last column lists
the matching volumes in tag order, numbered from one.

| Player XYZ | Tracker text | Volumes |
|---|---|---|
| 128.663, 249.065, 39.700 | CONCRETE PATH | 17, 33, 37 |
| 130.214, 246.361, 39.700 | SHED | 5, 37 |
| 124.074, 226.822, 40.100 | POWERHOUSE 1ST FLOOR | 30, 37 |
| 123.174, 224.089, 41.050 | POWERHOUSE 1ST FLOOR | 30, 37 |
| 122.700, 224.145, 41.334 | POWERHOUSE 2ND FLOOR | 29, 30, 37 |
| 124.088, 226.835, 41.606 | POWERHOUSE 2ND FLOOR | 29, 37 |

At the top of the stairs the second-floor row won while both floors and
the large out-of-bounds volume contained the player. Above and below the
central pipes, the two samples differed by 5.9 cm horizontally and 4.59 m
vertically. The running Spanish lookup returned “Central eléctrica (1ª
planta)” and “Central eléctrica (2ª planta)”.
