# Build Lock

**Current build:** `2026.12.15.1174353.4-Rel-i343-Meteorite-2611-CU5` (Steam `27436018`), Unreal Engine 5.5.4
**Locked:** 2026-12-17
**Lock file:** [`config/hce-build.lock.json`](../config/hce-build.lock.json)

Every finding in `docs/` is only true of the build it was measured on, and the game updates without
asking. Before CU3 each note restated its own hash, which meant eight places to update and eight
chances to miss one. This is the single place that answers "what am I running, and is it what the
notes describe".

---

## Headline hashes

| Artifact | Bytes | SHA-256 |
|:--|--:|:--|
| `HaloCampaignEvolved.exe` | 237,894,416 | `0A3419CF4E2BB0D68FD985E61C6254F806F36CACDEBEA3669C4EA7B629CB10F5` |
| `HaloSimulation_tag_release.dll` | 14,463,760 | `5A4F430A1514BD7A31EEC8CBEDC7C7C04CB0C87D30660A4342CFA603B5301DD2` |
| `PartyWin.dll` | 4,002,840 | `037CAFB5B3682A4EAB8D55A72ED79BBE8D2A73EAC524AD65377217AC67B9F222` |
| `PlayFabMultiplayerWin.dll` | 1,845,280 | `8991E3B9ED098FCF4430C790CC3ABEDC9080F7E567E907F258326B52DAF1A756` |
| `libHttpClient.Win32.dll` | 258,320 | `DC179A9574A9730AE4CB872633A5A14FB72BF03342C5B930C303DE1B7361DF42` |
| `start_protected_game.exe` | 3,946,736 | `E86F518B447A90790F8458BD7BE36BC42AE3CDAF723E6B9EFCDCEA3B544FD95C` |
| `EasyAntiCheat/EasyAntiCheat_EOS_Setup.exe` | 964,336 | `652761ED1FA44955FFDE4C3DAEB0654937F7CDEF7A3A05DDF509C2E707F46E0D` |
| `EasyAntiCheat/Settings.json` | 416 | `35C630ED81EDA9336BC0E1E21A27FD5FDA2380AAB003DFFA5AF2A59CD3628F6C` |

The tag-DLL hash selects a live-mode profile. Each profile in `crates/blam-live/src/tagtable.rs`
records the tag table and string-ID registry for one binary (see `tag_table_and_string_ids.md`).
For an unknown hash the tag reader can recover those globals with four code anchors
(`signatures/README.md`, "The tag module's anchors"). Earlier Xbox app and Steam builds
differed in their headers and signatures. This lock covers the Steam install only.

The lock file covers 290 distinct files, including the server archive, game binaries, Easy Anti-Cheat EOS files, all IoStore container sets
(`.utoc`/`.ucas`/`.pak`), and the bundled video. The total is `84,886,319,947` bytes (79.06 GiB).

**Not locked, on purpose:**

- `Binaries/Win64/ue4ss/` and `Content/Paks/LogicMods/` — what we installed, not what shipped.
- `*_P.pak`/`.ucas`/`.utoc` override containers — installed mods by the pak loader's own
  naming convention. One (`pakchunk990-MJOLNIRWORLD-Windows_P`) had leaked into the CU3 lock,
  which surfaced when the vanilla CU3 depot download matched all 252 shipped files and
  "missed" exactly the three we had installed ourselves.
- `Binaries/Win64/dwmapi.dll` — the UE4SS proxy. It sits next to the executable rather than inside
  `ue4ss/`, so it looks shipped and is not. A lock that differs between a modded and a vanilla
  install cannot answer the question it exists to answer.
- `*.dmp`, `*.log` — local residue.

---

## December 17 Steam update

The verified comparison is Steam `27077504` to `27436018` on CU5. The executable and simulation DLL have PE timestamps `0x0d7796c2` and `0x6b21bb78` respectively. The previous CU5 profile is still available.

- Both the object store and the installed game verified all 290 entries. There were 49 changed files. The old lock also contained a byte-identical local `LogoParade.mp4.skip` alongside the intro movie. We count the shipped movie once whether it is active, set aside by the launcher or renamed by the legacy skip option.
- The 12,428 tag payloads all passed structural validation. All 99 sampled tag groups round-tripped byte for byte. The schema diff found no changed group versions or struct edits. The scripting corpus matched after updating its build label. The console table contains 1,555 named functions and 229 globals. All 34 functions checked by the runtime test remain live.
- All eight native components built. Both test PCs reached solo Blood Gulch Slayer from the standard Multiplayer menu. A read-only live check located the Spartan biped through the new profile and read the shipped jump velocity of 2.3. We did not test every game mode or an updated Xbox app build.
- Four tag signatures resolved uniquely. The native pattern scan found 66 of 67 active patterns and no instruction-boundary errors. The optional view teardown trace also lacked a unique match on the preceding CU5 build. All five UI callback names resolved. All 7,369 chunks in 57 runtime packages read back at their declared sizes. The same 14 asset lookup warnings occurred on both builds.
- The optional `mjolnir live engine` diagnostics require an exact verified hash. The December 17 DLL has moved code and cannot use the original CU5 diagnostic offsets. Live tag reads remain available.
- In two private FIND GAMES trials, the guest received a PlayFab lobby handle and a direct Party link, then left the session while world startup was pending. Neither attempt established shared gameplay. See the [December 17 report](https://mjolnircore.com/blog/cu5-december-17-steam-update) for the observations and the request for a supported community mode.
- A third private join during shutdown testing ended the same way. The original host had aborted on close after two test sessions. With the Theater lifetime fix the host closed cleanly after the third join. Four subsequent solo runs returned to the lobby and exited normally.

### Shader loading on the test host

On the hotfix, the DirectX cache for the game fell from 55,503 entries to two early in a normal launch. A second trace with reduced warmup went from 27,323 entries to two. Both traces show the application version changing from `281474977885009` (low 32 bits `1174353`) to zero and back. The compiler ID stayed constant. This explains why a large cache on disk can coincide with a long shader screen. The traces do not identify who resets the version or prove how CU4 differed.

For development timing we launched solo Blood Gulch from the usual menu. With `r.ShaderPipelineCache.OnlyOpenUserCache=1` the repeat run reached a ready menu at 47 seconds and a first-person view by 126 seconds. With `r.PSOPrecaching=0` as well, two runs reached a ready menu in 40–42 seconds and showed gameplay by 65 seconds from launch. These are observed times including menu navigation. A pawn can exist while the shader screen still covers the world. Reducing precaching can cause first-use hitches. We restored the original settings after testing.

## What CU5 changed

CU5 ("Firefight Update", exe/sim build `2026.12.01.1171633.4-Rel-i343-Meteorite-2611-CU5`, sim PE timestamp `0x6b0f0a65`) shipped on **2026-12-15**:

- Added Easy Anti-Cheat (EOS) (`start_protected_game.exe`, `EasyAntiCheat/*`) and a dedicated server archive (`server.zip`) — see [`cu5_eac_and_readiness.md`](cu5_eac_and_readiness.md).
- Regenerated `defs/hce/*` (`tag-definitions.json`, `scripting.json`, `console.json`, `shipped_banks.json` with +3 Wwise banks) and updated `crates/blam-live` (`CU5` profile) and `crates/blam-cli` (`live engine` CU4+CU5 support, `uediff` `.locres` fix).
- `mjolnir uediff` (CU4 → CU5) measured non-`/Tags/` IoStore assets `92,899 -> 100,939` (+8,167 / -127 / 12,242 size-changed), legacy `.pak` assets `200,032 -> 200,623` (+595 / -4 / 81 changed), `ScriptObjects` `54,830 -> 56,366` (+1,599 / -63), and English `.locres` tables (`Game.locres`: +2,100/-26/~40; `Subtitles.locres`: +61).

## What CU4 changed (historical)

CU4 shipped on Steam on **2026-08-17** (its exe is stamped 2026-08-11, the build date).
Verifying the CU3 lock against it reported 49 changed files and none added or removed: the
host executable, the simulation DLL, 17 of the 31 container sets
(`global`, `pakchunk0`, and most level chunks), and a third-party sweep (nine `boost` DLLs,
`libHttpClient`, `OpenColorIO`, `tbb`, `CrashReportClient`).

CU3 was overwritten in place, but its depot manifest was still on Steam's CDN:
`tools/steam_depot_fetch.py` recovered it bit-for-bit (all 252 shipped files matched this
lock), both builds are snapshotted, and the CU3 → CU4 tag diff ran for real. See
[`game_update_pipeline.md`](game_update_pipeline.md) for the pipeline and what that diff
found.

---

## Using it

Regenerate after a game update, or verify an install against the committed lock:

```bash
python tools/build_lock.py "<install root>" --generated <date> -o config/hce-build.lock.json
```

```bash
python tools/build_lock.py "<install root>" --verify config/hce-build.lock.json
```

`--verify` reports the version mismatch first, then every changed and missing file, and exits
nonzero if the install is not the locked build. It always hashes every file the lock lists:
`--binaries-only` applies only when writing a lock. Without `--verify` it skips the 74 GiB
content pass and prints a binaries-only lock in a few seconds; its `version` and `host_sha256`
are usually all you need to answer "did the executable move":

```bash
python tools/build_lock.py "<install root>" --binaries-only
```

A snapshot (`HCE_SNAPSHOTS` can stand in for `--store`) hashes the same files once and produces
both the snapshot and the lock, so after an update prefer it to running the full pass twice:

```bash
python tools/game_snapshot.py --store D:/hce-snapshots snapshot "<install root>" --lock-out config/hce-build.lock.json
```

Paths are recorded relative to the install root, so two machines on the same build produce
identical locks.

---

## What has been re-verified on CU4

**Verified** on the CU4 binaries above (2026-08-18):

| Claim | Where |
|:--|:--|
| All four UE4SS AOB signatures resolve, and resolve *uniquely* | `tools/pe/aob_scan.py`, 4/4 |
| `FName::FName` at RVA `0x36fd000` | `signatures/FName_Constructor.lua` |
| `GUObjectArray` at RVA `0x379bfc0` | `signatures/GUObjectArray.lua` |
| `FUObjectHashTables::Get()` at VA `0x1436800b3` | `signatures/GUObjectHashTables.lua` |
| `ProcessLocalScriptFunction` at RVA `0x394e460` | `signatures/ProcessLocalScriptFunction.lua` |
| The tag corpus grew to 12,292 tags; 12,290 parse and pass every structural check | `mjolnir validate --all` |
| The 101-group sample re-serialises byte for byte | `mjolnir roundtrip` |
| The tag *definitions* are unchanged from CU2 — 101 groups, 1,779 structs, 13,250 fields, identical | `mjolnir defs`, corpus diff |
| The lock round-trips: 252 files hashed, snapshot verifies 252/252 | `game_snapshot.py verify` |
| CU3 recovered from the depot history hashes identical to its lock, 252/252 | `steam_depot_fetch.py`, manifest `457322918737678760` |

**Verified in the running game** (CU4, 2026-08-18):

| Claim | Evidence |
|:--|:--|
| All 13 mods load with zero Lua errors | `UE4SS.log` |
| The in-game bridge answers at the frontend and in-mission | `game_status` ping |
| Campaign resume works; mission A30 loads and plays | bridge world report |
| `blam-live` finds a loaded tag payload in memory and reads its live value | `mjolnir poke --locate-only`: spartans biped located, `jump velocity` reads 2.3 = shipped |

`defs/hce/tag-definitions.json` and `defs/hce/scripting.json` are regenerated from the CU4
containers and stamped CU4 — the first corpus regeneration since CU2, which also retires the
CU2-label caveat the previous revision of this note carried.

New tag content in CU4, per the CU3 → CU4 `tagdiff`: exactly one tag, the
`a10/unsc_cryo_capsule` animation graph. The oddly named
`Cinematics/020la_sword/.../jorge_turret` graph is present all the way back in vanilla CU2 —
it is launch-era content, not update content. The two tags the full validation could not parse
on 2026-08-18 failed identically on CU2, CU3 and CU4 — a long-standing decoder gap, not an update
regression. It was fixed on 2026-08-19 (`86f109dc`), and both now parse end to end (see the
pipeline note's known issues).

## What is still CU3-or-earlier-measured

These notes carry an older build stamp. Their sections dated 2026-08-19 and later were measured
on CU4; the undated body was **not** re-measured. Most
describe file formats, which move far less often than code addresses — and the CU4 corpus
validating 100% structurally is indirect evidence the container and tag layout notes still hold
— but nothing here should be cited as CU4-verified:

- [`halosimulation_tag_release.md`](halosimulation_tag_release.md) — offsets into the simulation
  DLL, which is a different binary on CU4. Most likely to have drifted. `blam-live` locating and
  reading a live payload correctly is evidence the *layout* assumptions held, not the offsets.
- [`multiplayer_investigation_notes.md`](multiplayer_investigation_notes.md) — the runtime
  reflection passes, session state captures and Ghidra results.
- The 13 root world package paths hardcoded in `mjolnir_maps` and `tools/mcp/game/game.mjs` were
  enumerated on CU3 and have not been re-enumerated, though A30 loading and playing on CU4 says
  the list is not entirely stale.
- [`tag_data_pipeline.md`](tag_data_pipeline.md), [`tag_body_format.md`](tag_body_format.md),
  [`iostore_packaging.md`](iostore_packaging.md) — container and tag layout.
- [`ue_texture_format.md`](ue_texture_format.md), [`wwise_audio_format.md`](wwise_audio_format.md),
  [`blam_script.md`](blam_script.md).
