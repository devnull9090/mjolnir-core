---
name: game-update-report
description: Run the full game-update pipeline after a Halo Campaign Evolved patch — verify what changed, snapshot the new build, diff tags & Unreal assets against the previous snapshot, re-port all 8 native DLLs and binary hooks, and draft the blog post + featured card. Use when the game has updated, when the user says "new game version", "the game updated", or asks what a patch changed.
---

# Game update report

The pipeline is documented in `docs/game_update_pipeline.md`. This skill is the run book. The
install root is `C:\Program Files (x86)\Steam\steamapps\common\Halo Campaign Evolved`, its Paks
directory is `<root>\Meteorite\Content\Paks`, and the snapshot store is `D:\hce-snapshots`
(override with `HCE_SNAPSHOTS`).

**The rule that makes the post trustworthy: every claim in it traces to a measurement this run
took.** No claim without a command behind it. Game bytes never leave the machine — the post
publishes names, counts and field values only.

## 0. Fast-Path One-Shot Gather (Day 0 Kickoff)

Build release `mjolnir.exe` + `mjolnir-sim-cabi`, then run the consolidated orchestrator into a scratch/output folder:

```powershell
cargo build --release -p blam-cli -p mjolnir-sim-cabi
python tools/diff/update_gather.py --out <scratch>/day0
```

`update_gather.py` automatically runs steps 1–4 below in sequence (snapshot + lock, `--clean` materialize of the previous build, `mjolnir tagdiff`, `mjolnir uediff`, `mjolnir defs` + `defs_diff.py`, `mjolnir console` + `console_diff.py`, `mjolnir validate --all`, `mjolnir roundtrip`, `pe_diff.py` on Exe & Sim DLL, `port_all.py`, and `unsupported.rs` pak-naming validation) and writes `<out>/update_digest.md`.

## 1. Confirm the update and Snapshot

```powershell
python tools/build_lock.py "<root>" --binaries-only
python tools/build_lock.py "<root>" --verify config/hce-build.lock.json
python tools/game_snapshot.py --store D:/hce-snapshots snapshot "<root>" --lock-out config/hce-build.lock.json --diff-against <old-version> --diff-json <scratch>/file_diff.json
python tools/game_snapshot.py --store D:/hce-snapshots verify <new-version>
```

Keep `--verify` and `file_diff.json` — the file-level delta is the post's opening telemetry.
Remember to `materialize --clean` the previous build when re-using `D:/hce-prev` so stale files from earlier runs never linger.

## 2. Diff Tags, Non-Tag UE Assets, Schemas, and Binaries

Both `mjolnir tagdiff` and `mjolnir uediff` automatically skip mod override containers (`*_P`, `*mjolnir*`) unless `--include-overrides` is passed:

1. **Blam tags (`.ubulk`):** `mjolnir tagdiff --paks-a D:/hce-prev/Meteorite/Content/Paks --paks-b "<paks>" --label-a <old> --label-b <new> --json <scratch>/tagdiff.json`
   - Distinguishes `substantive` changes from `cook_noise`, tracks node-budget truncation (`--max-nodes 500000`), and hashes + previews `unic`/`.hsc` `Scalar::Raw` blobs and `Value::Resource` payloads.
2. **Everything outside `/Tags/`:** `mjolnir uediff --paks-a D:/hce-prev/Meteorite/Content/Paks --paks-b "<paks>" --label-a <old> --label-b <new> --json <scratch>/uediff.json`
   - Categorizes added/removed/resized UE assets (`Maps`, `UI`, `Characters`, `Weapons`, `Audio`, `Movies`, `DataTables`, `Localization`, `Prototypes`), diffs legacy `.pak` + Wwise `.bnk` IDs, diffs `global.utoc` `ScriptObjects` (`/Script/...`), and diffs UE5 `.locres` localization strings.
3. **Tag Schema & HaloScript Vocabulary:**
   - `mjolnir defs --paks "<paks>" --out defs/hce/tag-definitions.json --build <new-version>`
   - `python tools/diff/defs_diff.py <old-defs.json> defs/hce/tag-definitions.json`
   - `mjolnir console --dll "<sim>" --out defs/hce/console.json --build <new-version>`
   - `python tools/diff/console_diff.py <old-console.json> defs/hce/console.json`
   - Check `runtime_critical_failures`: if any of the 34 critical HS functions were removed or stubbed in `HaloSimulation_tag_release.dll`, use `crates/mjolnir-sim-cabi` (`native/include/mjolnir_sim_cabi.h`) to route affected C DLL calls through clean-room `blam-sim`.
4. **PE Binaries (Exe & Sim DLL):**
   - `python tools/pe/pe_diff.py <old-pe> <new-pe> --json <scratch>/pe_diff.json --md <scratch>/pe_diff.md`
   - Inspects section size deltas, added/removed imports & exports, MSVC RTTI classes, and keyword-bucketed `.rdata`/`.data` strings (Firefight, Theater, Matchmaking, Achievements, etc.).

## 3. Re-Port & Verify All 8 Native DLLs + Signatures + Non-Tag Checklist

The 8 shipped native DLLs are `blam_console`, `map_registry`, `lobby`, `frame_times`, `forge`, `flycam`, `bridge`, and `theater`:

1. **Unified AOB + Prologue + RVA Porter:**
   ```powershell
   python tools/pe/port_all.py --old-exe "<old-exe>" --new-exe "<new-exe>" --old-sim "<old-sim>" --new-sim "<new-sim>" --json <scratch>/port_all.json --md <scratch>/port_all.md
   ```
   - Checks all `signatures/*.lua`, `crates/blam-live/src/{objects,names,tagtable}.rs`, `native/frame_times`, `native/flycam`, `native/test_input`, all `scans[]` + on-demand patterns in `native/lobby` (plus Capstone `*_STOLEN` prologue boundaries), and batch-ports `config/cu4_rva_manifest.json` (`map_registry`, `blam_console`, `forge`, `lobby`, `theater`, `native/include/blam_cu4_abi.h`, `blam-live`).
   - Also run `python tools/pe/aob_scan.py "<new-exe>" --verbose` (`4/4 signatures resolve uniquely`).
   - Note: `mjolnir_map_registry.c` now verifies both Exe and Sim DLL timestamps (`sim_timestamp_ok()`) before patching MGLO globals; update both Exe and Sim profile tables when porting!
   - Game Pass (Xbox App) binaries differ per build: capture a memory dump of the running Game Pass exe/dll (`docs/game_pass.md`) and run `port_all.py --dump` to generate the Xbox rows.
2. **Tag Reader & Engine Table:**
   - `mjolnir validate --all --verbose --paks "<paks>"` and `mjolnir roundtrip --paks "<paks>"`.
   - `mjolnir poke --locate-only` inside a live mission (`blam-live` `tagtable.rs` profile check).
3. **Non-Tag & Runtime Landmines (do not skip):**
   - **UE `.usmap` reflection:** `defs/ue/Meteorite-2607-CU3.usmap` is compiled into Launcher (`maps.rs`), Tag-Editor (`lib.rs`), and CLI (`main.rs`, `mesh.rs`). Re-dump `.usmap` if UE reflected classes/structs changed!
   - **Launcher Allowlist (`apps/launcher/src-tauri/src/unsupported.rs`):** Confirm `is_game_container` accepts every new shipped pak name so the launcher never quarantines official update paks.
   - **UE4SS AOB Cache (`apps/launcher/src-tauri/src/lib.rs`):** `launch_game()` automatically clears `ue4ss/cache` on exe size/mtime/PE timestamp change via `.mjolnir-exe-stamp`.
   - **Shipped Wwise Banks:** `cargo run --release -p ue-iostore --example pak_banks -- "<paks>" defs/hce/shipped_banks.json`.
   - **UE Override & K2Node Hooks (`mjolnir-ce-runtime`, `MJOLNIRLobby`, `MJOLNIRLevelLoader`, `MJOLNIRMapMenu`):** Re-verify cooked widget overrides (`pakchunk985-MJOLNIRMENU_P`, `pakchunk990-MJOLNIRMOTL_P`, `MJOLNIRSPARTAN_P`, `MJOLNIRFLUX_P`) and the 5 fragile `K2Node_CallFunction` hooks (`MJOLNIRLobby/Scripts/ui.lua:403`, `MJOLNIRLevelLoader/Scripts/teams.lua:1040-1043`, `MJOLNIRMapMenu/Scripts/main.lua:89`).

## 4. Update the Record & Draft the Blog Post + Card

- Update `config/hce-build.lock.json`, `docs/build_lock.md`, and `docs/game_update_pipeline.md` (do NOT log game updates in `changelog/`).
- Render the 1200x630 featured card:
  ```powershell
  python tools/blog/render_featured.py --html tools/blog/template-game-update.html --out hub/public/blog-images/<slug>/featured.jpg --write-html blog/featured/<slug>.html --var TITLE_MAIN="..." ...
  ```
- Draft `blog/<steam-ship-date>-<slug>.md` (per `blog/README.md`) and matching X thread in `blog/social/<slug>.x.txt`.
- Run `pnpm --dir hub sync` (and `pnpm --dir hub typecheck` if hub code changed) and verify `pnpm --dir hub sync:check` passes.
