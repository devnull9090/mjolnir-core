# CU5 Easy Anti-Cheat, Dedicated Server & Readiness Matrix

**Build:** `2026.12.01.1171633.4-Rel-i343-Meteorite-2611-CU5` (Steam), Unreal Engine 5.5.4
**Date:** 2026-12-15
**Scope:** This matrix records the original December 15 CU5 release. For Steam build `27436018`, see the [December 17 test results](build_lock.md#december-17-steam-update) and [current lock](../config/hce-build.lock.json).

CU5 ("Firefight Update") introduced Easy Anti-Cheat (EOS), bundled a dedicated server archive (`server.zip`), expanded the simulation DLL's engine/session layer to support Firefight (`4`), and refactored `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe` offsets. This note documents the EAC PC setup, non-secret `MeteoriteServer-Win64-Shipping.exe` observations, and the component-by-component CU5 readiness matrix.

---

## 1. Easy Anti-Cheat (EOS) on PC

### Shipped footprint & integrity rules

CU5 ships Easy Anti-Cheat for Epic Online Services at the install root:

| Artifact | Bytes | Role |
|:--|--:|:--|
| `start_protected_game.exe` | 3,946,736 | EAC EOS bootstrapper launched by Steam / Store |
| `EasyAntiCheat/EasyAntiCheat_EOS_Setup.exe` | 964,336 | Service installer/repair utility |
| `EasyAntiCheat/Settings.json` | 416 | Points EAC at `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` (`wait_for_game_process_exit: false`) |
| `EasyAntiCheat/Certificates/*` | — | `base.bin`, `base.cer`, `runtime.conf` |
| `EasyAntiCheat/SplashScreen.png` | 881,072 | Bootstrapper splash |

Inside `server.zip`, `Build/Config/anticheat_integritytool.cfg` (`version = 2`, `exclude_size_threshold = 0`, `ignore_files_without_extension = false`, `max_active_game_instances = 1`) defines what EAC hashes and checks:

- `exclude_paths` only excludes `EasyAntiCheat\Certificates\base.*`, `EasyAntiCheat\Licenses`, `EasyAntiCheat\Localization`, `logs`, `screenshots`, and `updates`.
- `exclude_extensions` excludes only non-code/non-asset extensions (`.bak`, `.bat`, `.bmp`, `.cfg`, `.db`, `.ico`, `.inf`, `.ini`, `.jpg`, `.last`, `.log`, `.manifest`, `.mdb`, `.pdb`, `.png`, `.pubkey`, `.txt`, `.vdf`, `.mp4`, `.xml`).
- **Crucial consequence:** `.dll`, `.pak`, `.utoc`, `.ucas`, and `.sig` are **not** excluded. Leaving `dwmapi.dll`, `ue4ss/`, `mjolnir_*.dll`, or `*_P` mod containers inside the install directory when launching through `start_protected_game.exe` (Steam / Game Pass) risks an EAC integrity violation.

### Engine subsystems & `-noeac`

Inspecting `MeteoriteServer-Win64-Shipping.exe` (in memory, non-secret strings only) shows the UE side of the integration:

- Module `/Script/MeteoriteAntiCheat`: `UMeteoriteAntiCheatSubsystem`, `UMeteoriteAntiCheatChannel`, `EMeteoriteAntiCheatPlatform`, `Misc.AnticheatProvider`, `bAntiCheatProtected`.
- Official CLI switch `-noeac`: `"is unavailable because Easy Anti-Cheat was disabled with -noeac."` — online/protected matchmaking features refuse to run when EAC is disabled.

### Launcher EAC safety guard

[`apps/launcher/src-tauri/src/eac.rs`](../apps/launcher/src-tauri/src/eac.rs) and [`apps/launcher/src-tauri/src/lib.rs`](../apps/launcher/src-tauri/src/lib.rs) implement a pre-launch guard:

1. **Detection (`detect_eac_status`)** checks for `start_protected_game.exe`, `EasyAntiCheat/Settings.json` or the CU5 Firefight chunk `Meteorite/Content/Paks/pakchunk600-Windows.ucas`, then scans `Meteorite/Binaries/Win64` and `Meteorite/Binaries/WinGDK` (`dwmapi.dll`, `dwmapi.dll.disabled`, `xinput1_3.dll`, `xinput1_3.dll.disabled`, `UE4SS.dll`, `ue4ss/`, `mjolnir_*.dll`) plus `Meteorite/Content/Paks` (MJOLNIR & unsupported `.pak`/`.utoc`/`.ucas`/`.sig` containers) and any non-empty in-install `MJOLNIR-set-aside/` folder.
2. **Launch method (`LaunchContext`)** takes the copy of the game from the saved store, then decides from that copy's folder. With mods in it, the game's own exe starts with `-noeac` on either store. With none, or with mods set aside, the store's protected start runs. A hand-picked EXE always gets `-noeac`, and the protected bootstrapper `start_protected_game.exe` is rejected. For Steam, the launcher [starts the client if needed and waits for sign-in](../apps/launcher/src-tauri/src/steam.rs), then sets `SteamAppId=2806050` and `SteamGameId=2806050` for the game. The Xbox app's exe starts [inside its package](game_pass.md). `check_launch_safety` still guards every protected start. Use **Restore Mods** on Home to bring back files set aside for protected play.
3. **Stale CU4 registration guard (`maps::sync`):** If the game build fingerprint changed (e.g. CU4 -> CU5) and rebuilding `pakchunk996-MJOLNIRREG_P` fails, any stale launcher-owned `pakchunk996-MJOLNIRREG_P.*` files are removed before launch so UE5 does not fatally crash at startup (`DT_Scenarios: Bad name index`). Installed custom maps instead register in memory via `mjolnir_map_registry.dll`.
4. **Atomic set-aside & restore (`set_aside_all_for_online` / `restore_all_from_online`):** Moves conflicting mod files via same-volume `fs::rename` (with cross-device fallback) into `<install_parent>/.mjolnir-eac-set-aside/<timestamp>/`, persisted in `eac_set_aside.json` before moving, and restores them without clobbering existing destinations.

---

## 2. `server.zip` & `MeteoriteServer-Win64-Shipping.exe` Findings

> **Note:** Only non-secret structural observations and engine strings are recorded here. Credential, certificate, and service endpoint files in `server.zip` (`Identity.json`, `Crypto.json`, `GeneratedHaloOnlineServices*.ini`) are intentionally excluded.

### Non-secret bundle contents

- **Binaries:** `Meteorite/Binaries/Win64/MeteoriteServer-Win64-Shipping.exe` (177,350,928 bytes), `HaloSimulation_tag_release.dll` (14,463,760 bytes — identical byte size to client CU5), `PartyWin.dll`, `PlayFabMultiplayerWin.dll`, `libHttpClient.Win32.dll`, `boost_*`, `tbb*.dll`, `DirectML.dll`, `D3D12Core.dll`.
- **Compatibility & variants:** `Meteorite/Binaries/Win64/MeteoriteNetworkCompatibility.json` (`"Generation": 1`, `"AliasRetentionHours": 24`), `Meteorite/Binaries/BlamData/maps/megalo/{ctf,oddball,slayer}.mglo` (shipped Megalo variants!).
- **Server cooked content:** `global.{ucas,utoc}` plus `pakchunk*-WindowsServer.{pak,ucas,utoc}` for chunks `0`, `115`, `130`, `150`, `230`, `240`, `310`, `320`, `345`, `420`, `440`, `510`, `520`, `530`, `600`.
- **Build stamp:** `component-content-ReleaseShippingServerWindowsServer.json` reports `2026.12.01.1171633.4-Rel-i343-Meteorite-2611-CU5` (`@1171633`).
- **Config template:** `Build/Config/DedicatedServerSettings-Windows.template.ini` wires `/Script/HaloServicesApi.MpsDsEntraAppConfig` (only used when running in PlayFab GSDK) and `[EOSSDK.Platform.MeteoriteServer]` (`bIsServer=true`).

### Non-secret CLI flags & subsystems observed in `MeteoriteServer-Win64-Shipping.exe`

- **Local / non-GSDK launch pattern** (observed as format strings inside the binary):
  ```text
  -nosteam -nogsdk -DedicatedServerCustomId=%s -DedicatedServerDisplayName=%s -DedicatedServerPublicIP=%s -DedicatedServerPort=%d -Port=%d -DedicatedServerMaxMembers=4 -DedicatedServerPublicLobby=true
  ```
- **Additional server / map / session flags:** `-DedicatedServerCustomGame=`, `-DedicatedServerBuildCompatibilityId=`, `-ServerPort`, `-Port=`, `-SteamConnectIP=`, `-SteamServerName=`, `-noeac`, `-nogsdk`, `-nosteam`, `-server`, `-game`, `-authoritative`, `-map=`, `-scenario`, `-mode`, `-BlamExperience=`, `-HaloSessionJoin=`, `-HaloSessionSet=`.
- **Console commands & subsystems:**
  - `mp.Launch <UELevelPath> <ScenarioName> [GametypeName=slayer]` ("sized to fit the 128 character ServerExec limit")
  - `HaloSession.Join <MyKey>` / `HaloSession.Set <MyKey>` (`UHaloSessionAdvertisementSubsystem`)
  - `UBlamExperienceManager` (`/Script/BlamExperience`), `/Script/BlamEngine/BlamGameFlowSubsystem`, `/Script/BlamEngine/BlamBuiltInGameVariantsDataAsset`, `/Script/AESGCMHandlerComponent`, `PlayFabGSDK`.
- **Hosting modes:** Strings distinguish `CustomGameHostingDedicatedServer` from `CustomGameHostingServerless` (Firefight serverless countdown CVars `Meteorite.Firefight.ServerlessStartCountdownSeconds` and `ServerlessNextMatchSeconds`).

### Open questions for MJOLNIR Core multiplayer

1. **Local dedicated server without PlayFab GSDK:** Can `MeteoriteServer-Win64-Shipping.exe` boot and accept local/LAN clients with `-nosteam -nogsdk -noeac -DedicatedServerPort=... -Port=...` without Halo Services / Entra credentials (`MpsDsEntraAppConfig`), or does `UMeteoriteAntiCheatSubsystem` / `HaloServicesApi` gate player join even with `-nogsdk`?
2. **Custom content & `WindowsServer` containers:** How do custom IoStore containers cooked for client (`*_P`) mount on `MeteoriteServer-Win64-Shipping.exe`, and how does `mp.Launch` resolve custom maps and `.mglo` variants (e.g., `BlamBuiltInGameVariantsDataAsset` vs `HotReload/*.mglo`)?
3. **Packet encryption & session advertisement:** Does `/Script/AESGCMHandlerComponent` (`EAESGCMNetResult`, newly added in CU5 `ScriptObjects`) require session-derived keys for `UHaloSessionAdvertisementSubsystem` (`-HaloSessionJoin=` / `-HaloSessionSet=`), or can unencrypted / local sockets connect?
4. **Serverless Firefight vs Megalo custom games:** How does `CustomGameHostingServerless` differ at the `BlamGameFlowSubsystem` / session state machine level from `CustomGameHostingDedicatedServer`, and can MJOLNIR Lobby piggyback on CU5's native `BlamBLFFileGameVariant` + `[rbx+0x5b]` engine selector (`0/1/2/3/4`)?

---

## 3. CU5 Readiness Matrix

| Component | Status | What changed / verified for CU5 | Remaining verification |
|:--|:--|:--|:--|
| `config/hce-build.lock.json` | **Updated** | Locked to `2026.12.01.1171633.4-Rel-i343-Meteorite-2611-CU5` (291 files, 84,936,859,597 bytes). | Live Steam/Game Pass parity check if Game Pass ships separately. |
| `defs/hce/*` | **Updated** | Regenerated `tag-definitions.json`, `scripting.json`, `console.json`, and `shipped_banks.json` (+3 Wwise banks) for CU5. | Verify `string-ids.json` live capture once in-game. |
| `crates/blam-live` | **Updated & tested** | Added `CU5` profile (`31DC9017…8B2C`), updated `string_id_storage` anchor & `world.rs` shield offset; `cargo test -p blam-live`: 55 passed, 0 failed (2 ignored live-process tests). | Run ignored live-process tests (`discover_name_pool`, `walk_live_object_table`) against running CU5. |
| `crates/blam-cli` (`live engine`) | **Updated & tested** | [`live.rs`](../crates/blam-cli/src/live.rs) refactored into `EngineOffsets` (`ENGINE_CU4` + `ENGINE_CU5`): CU5 `ENGINE_TABLE=0xba2460`, `ENGINES[4]`, `LAUNCH_ENGINE_MOV=0xfdff` (`ba 03 00 00 00`), `MAP_VARIANT_GATE` 32-bit mask `0x80060be0 -> 0x80020be0` (`0x55c686`, `0x4699cf`) + options `je` `0x56090f` (`74 34 -> 74 37`), `MAP_VARIANT_RESET` `0x29c7d2` (`74 36 -> eb 36`). Unit tests pass. | Smoke-test `mjolnir live engine` against running CU5 process (`-noeac` / direct exe). |
| `crates/blam-cli` (`uediff`) | **Fixed & tested** | Fixed `LOCRES_MAGIC` little-endian `FGuid` bytes in [`uediff.rs`](../crates/blam-cli/src/uediff.rs) + v1/v3 unit tests; CU4→CU5 `uediff` diffs 2 English `.locres` tables (`Game.locres`: +2,100/-26/~40; `Subtitles.locres`: +61). | None for offline diffing. |
| `crates/blam-cli` (overall) | **Tested & built** | `cargo test -p blam-cli`: 102 unit + 1 `sim_six_engines` + 2 `wave3_live_sync` passed (0 failed, 1 MCC ignored); `cargo build --release -p blam-cli` succeeded. | Live-game CLI subcommands (`live status`, `poke`, `live engine`). |
| `crates/ue-iostore` & `crates/blam-tag` | **Updated** | Updated for CU5 container/tag diffing (`pak_banks`, `lib.rs`, `pak.rs`, `diff.rs`, `view.rs`). | Full `mjolnir validate --all` on CU5 corpus. |
| `native/*` (`blam_console`, `bridge`, `flycam`, `forge`, `frame_times`, `lobby`, `map_registry`, `test_input`, `theater`, `mjolnir_sim_cabi`) | **Ported, compiled & tested** | Ported Steam CU5 (`0x8b756d3e` / `0x6b0f0a65`) RVAs, structs, and signatures across all native modules (`lifts`/`forge_doors`/`warfare` runtime headers + `forge` `scenario_palettes=0x228u` fix). All 9 MSVC builds + `test_input` + 14 `forge` suites + `theater_core` + all 11 `lobby` test suites pass; `port_all.py` resolves `67/67` CU4 and `65/67` CU5 patterns uniquely (only non-blocking `SCAN_PAWN_BEGIN_PLAY` & inlined `SCAN_VIEW_KILL` remain CU4-only in `mjolnir_lobby.c`). | Live-verify all hooks inside a running CU5 game session. |
| `mods/*` (`MJOLNIRBlamConsole`, `Discovery`, `Hud`, `LevelLoader`, `Lobby`, `MapMenu`, `Multiplayer`) | **Updated & tested** | Regenerated `defs.lua` for CU5, ported `BlamCampaignFlowGameSubsystem` → `BlamGameFlowSubsystem` (`SetAndStartGame` scenario moved arg 3 → arg 4) with CU4 fallback, verified all 7 cooked Blueprint delegates unchanged, and passed all `67/67` CI Lua unit tests (`luacheck` 0 warnings/0 errors). | Load all mods in running CU5 (`UE4SS.log` zero-error check + match start/quit). |
| `apps/launcher` | **Updated & tested** | Added [`eac.rs`](../apps/launcher/src-tauri/src/eac.rs) EAC set-aside/restore outside the install root & launch safety guard (`launch_method != "exe"` blocked when unsafe), updated `lib.rs`, `unsupported.rs`, `Home.tsx`, `PreflightProvider.tsx`, `preflight.ts`. `cargo test`: `143 passed, 0 failed` (`9 ignored`); `tsc --noEmit`: 0 errors. | End-to-end UI + Steam launch smoke test on CU5 install. |
