# Halo Campaign Evolved CU5 Firefight Update: Full Patch Breakdown, Real Numbers, and Hidden Discoveries

**Author:** MJOLNIR Core
**Summary:** Our complete guide to Halo Campaign Evolved's CU5 Firefight Update: everything in the December 15 patch notes, the exact numbers behind the gameplay balance pass, plus what shipped unannounced — a 2.83 GB dedicated server, multiplayer .mglo modes, and EasyAntiCheat.
**Tags:** game-update, cu5, tag-data
**Image:** /blog-images/cu5-firefight-under-the-hood/featured.jpg

> **Live Update (Dec 15, 2026):** **Launcher `v0.29.0` and Mods `v0.69.0` are live** for CU5 solo custom maps, Slayer, Forge, and Theater via `-noeac` (with automatic EAC set-aside protection). **Online modded multiplayer is currently blocked** by CU5's Easy Anti-Cheat (`ProtectedMultiplayerDisabled`), and our testing of `server.zip` confirmed that `MeteoriteServer-Win64-Shipping.exe` cannot be self-hosted locally without unshipped Azure MPS credentials and mandatory EOS Anti-Cheat Server. We will never bypass EAC and are awaiting a response from Halo Studios on an MCC-style Anti-Cheat Disabled custom-game option.

Halo: Campaign Evolved's **CU5 Firefight Update** (`2026.12.01.1171633.4-Rel-i343-Meteorite-2611-CU5`, Steam BuildID **27077504**) launched on **December 15, 2026**. Official update sizes come in at **27.3 GB on Steam** (`27.30 GiB` / `29.31 GB` decimal, bringing the Steam install to **84.91 GB** on disk), **27.24 GB** on Xbox Series X|S, **10.25 GB** on PlayStation 5, and **30.9 GB** on Microsoft Store / Xbox app PC.

You may also have noticed the warning that **mid-mission saved progress resets** when installing CU5 (while your unlocked Missions and Rally Points stay intact). Unlike [CU3](/blog/cu3-in-the-rear-view) and [CU4](/blog/cu4-under-the-hood), which kept the game's Blam tag schema completely frozen and only added one tag each, CU5 is the **first full engine and schema overhaul since launch** — reorganizing how HUD data, customization, Firefight waves, Theater films, and object blocks live in memory.

Below is everything you need to know in one place: the official Firefight Update release notes, the **exact tag numbers** behind Halo Studios' "several gameplay elements have been updated" bullet list, and the **huge unannounced discoveries** we pulled out of the files — including a full `2.83 GB` Windows dedicated server, client-side multiplayer `.mglo` modes, and EasyAntiCheat.

## What's officially new in the Firefight Update

- **Firefight returns (with matchmaking & Custom Games):** Play solo or 4-player online co-op (plus 2-player console split-screen) with cross-play matchmaking powered by Match Composer, dedicated servers, and private up-to-4-player Custom Games. It launches with **10 maps** (*Ziggurat*, *Touchdown*, *Cesspool*, *Deliverance*, *Backwater*, *Salvation*, *High Roads*, *Convict*, *Zero Four*, and *Plague Ship*), **9 modes** (*Classic*, *Unlimited*, *Fiestafight*, *Sniperfight*, *Floodfight*, *Covenantfight*, *Gruntpocalypse*, *Sacristanfight*, and *Rocketfight*), and **3 new enemy variants** (*Floodified Zealot*, *Feral Jackal*, and *Vanguard Carrier*).
- **Theater Mode for Campaign and Firefight:** Watch full replays of Campaign missions and Firefight matches, switch player perspectives, fly a free camera, and save clips — a huge step forward following [what we've been building around Theater replays](/blog/theater-match-replays).
- **Campaign Scoring & Service Record:** Toggle Campaign Scoring right from the Skull selection screen to chase Par Score and Par Time milestones across **57 new Firefight & Campaign achievements**. A new **Profile → Service Record** hub tracks career Overview, Mode Records, Map Records, and earned Medals — and lets you inspect any fireteam member's Service Record too.
- **33 Firefight Challenges & Free Log-In Rewards:** Complete Firefight challenges to unlock armor styles, color swaps, and weapon styles. On top of that, anyone who logs in on or after December 15 immediately unlocks **Mark IV** across all Campaign missions and Firefight plus **9 free armor styles**: *Heroic Mascot*, *Ignition*, *Ember*, *Hidden Blade*, *Heroic Portent*, *Sandstone Ancient*, *Damascus Prototype*, *Shadowfrost*, and *Recompilation*.
- **New PC Video Settings (Dynamic Resolution & Multi-Frame Generation):** Under *Settings → Video → Advanced*, a new **Dynamic** Upscaling Quality option scales between **50% and 75%** of your base resolution in real time to hit a Minimum Frame Rate target. Multi-Frame Generation expands to **DLSS up to 6x** (RTX 40-series or newer), **XeSS up to 4x** on Intel Arc Alchemist+ (**2x** on non-Intel GPUs), and **FSR 2x** on all GPUs (TSR does not support Frame Generation), alongside sharper HUD rendering under DLSS Frame Generation.
- **Co-Op Marking, Quality-of-Life & Major Networking Fixes:** Press D-pad down (controller) or middle mouse button (mouse & keyboard) to ping enemies and locations in Campaign and Firefight. You also get an incoming HUD grenade warning indicator, unused equipment drops on death, updated firing sounds for the Battle Rifle / Sniper / Magnum, stronger Active Camo stealth, Black Eye Skull shield regen on Flood Infection Form melees, closer-range explosives from Rocket Flood and Fuel Rod Elites, in-game PGCR player reporting, and a long list of co-op/AI fixes (faster AI decision sync and non-host networking, PS5 multi-enemy animation optimizations, Pelican non-host landing gear collision, Ghost damage accuracy, Flood and Marine 3-round Battle Rifle bursts, Fuel Rod reload-cancel and enemy ROF fixes, machinima camera ground collision, Perspective Skull flashlight orientation, and controller Auto Look Centering).

## The official balance patch — by the exact numbers

Most Halo patch notes stay qualitative (*"turns faster"*, *"aim lower"*, *"increased headshot damage"*). Because we diffed every one of the **12,728 Blam tags** between CU4 and CU5, we can put the real numbers behind those changes — plus a few stealth adjustments the patch notes left out.

| Patch Note Change | Exact CU4 → CU5 Value in Blam Tags |
|:--|:--|
| **Warthog turret aims lower** | `warthog_chaingun-vehicle` pitch limit lowered **`-20.0° → -25.5°`** (`-0.349066 → -0.445059 rad`). Stealth bonus: `warthog_chaingun-model` `maximum vitality` jumped **`500 → 50,000`** (`100×`). |
| **Wraith agility & passenger turret buffs** | Passenger turret bolt damage **`8 → 10`** (`+25%`), max spread tightened **`1.25° → 1.00°`** (`0.021817 → 0.017453 rad`), accuracy & ROF deceleration doubled (`1 → 2`), heat recovery threshold `0.01 → 0.25`. Chassis reverse speed **`1.5 → 2.0`** (`+33%`), left/right slide **`1.75 → 2.0`**, slide accel **`3 → 4`**, and hover antigrav height/strength raised across points 2–5. |
| **Brutes take more headshot damage** | `brute-model` `damage sections[1]` transfer amount raised **`3 → 5`** (`+67%`), with `brute-biped` melee impact audio updated to `melee_impact`. |
| **Faster Rocket Launcher & Needle Rifle ready/reload** | Rocket Launcher `allow interruption` moved **9 frames earlier** on reloads (`frame 100 → 91`) and **6 frames earlier** on ready (`frame 26 → 20`). Needle Rifle gained an `allow_interrupt` event at **frame 15**. |
| **Destructible Spirit Dropship turrets** | `tuning_fork_turret` gained a new `"destroyed"` model permutation, `kills object` destruction response with `cannon_destroyed` VFX, and a **125-point** Campaign Scoring bucket. |
| **Hunter melee hitbox & damage rebalance** | *Charge melee:* radius `(1.25, 1.25) → (0.8, 1.0)`, inner cone **`45° → 25°`**, damage lower bound **`70 → 45`**, knockback **`1.5 → 1.0`**. *Left swipe:* AOE core **`1.0 → 0.5`**, radius `(1.0, 1.0) → (0.8, 1.0)`, cone `45° → 25°`, lower damage **`30 → 20`**. *Right swipe:* tighter hitbox (`0.75 → 0.4` core, `45° → 25°`), **stealth buffed** `10 / (20, 30)` → **`20 / (40, 40)`**. |
| **Elite melee kick alignment (and hitbox/damage cut)** | `elite_melee` cones **cut in half** (`90° → 45°` inner, `110° → 55°` outer), radius tightened **`(0.7, 0.85) → (0.5, 0.75)`**, and lower damage reduced **`45 → 35`**. |
| **Campaign Scoring & Firefight values** | Heroic multiplier **`1.25× → 2.0×`**, Legendary **`1.5× → 4.0×`**, multikill window **`1.5s → 3.0s`**, assists pay **`0.4`** (`0.3` damage threshold, `6` kill credit cutoff), Ghosts **`150 → 200`** pts, Infection Forms **`0 → 1`** pt, `+3` medals (`medal_rocket_5`, `medal_fuelrod_5`, `medal_beamrifle_5`), Skulls `17 → 56`, co-op respawn cooldown **`2s → 0s`**. |

A few of the co-op fixes also show up cleanly in the tags: the Pelican landing-gear fix adds a brand-new **`pelican-simulation_interpolation`** tag, the Jackal close-range retreat fix swaps **`cower → proximity_retreat`** in `jackal_sniper-style`, and `skull_globals` switches third-person aim overrides from `use observer aim line (0)` to **`use deterministic camera aim line (1)`** so 1P/3P swapping and Theater replays stay deterministic.

## What wasn't in the patch notes: our biggest discoveries

Once we cracked open the diff between CU4 and CU5, several major additions jumped out that aren't mentioned anywhere in the December 15 announcement.

### 1. A full `2.83 GB` dedicated server (`server.zip`) shipped in the install root

Sitting right alongside the game's folders in the Steam install directory is **`server.zip`**: **`2,827,764,676 B` (`2.83 GB`) compressed** and **`3,789,402,687 B` (`3.79 GB`) uncompressed**, across **278 entries**.

Inside it is almost the entire Windows dedicated server stack and diagnostic build package:
- **`MeteoriteServer-Win64-Shipping.exe`** (`177,350,928 B` / `177 MB`), `HaloSimulation_tag_release.dll`, `EOSSDK-Win64-Shipping.dll`, `PlayFabMultiplayerWin.dll`, and `PartyWin.dll`.
- **15 dedicated-server container sets** (`pakchunk0-WindowsServer` through `pakchunk600-WindowsServer`, led by a `1.65 GB` `pakchunk0-WindowsServer.ucas`).
- **`Build/Diagnostics/*` and `Build/Config/*`:** `DevelopmentAssetRegistryStaged.bin` (`227.2 MB`), `DevelopmentAssetRegistry.bin` (`222.9 MB`), `scriptobjects.bin`, `AllChunksInfo.csv`, `packagestore.manifest`, `Set-GameConfig.ps1`, `DedicatedServerSettings-Windows.template.ini`, `HaloOnlineServices.template.ini` (`RETAIL` / `CERT` / `DEV`), and configuration templates for Windows, WinGDK, Xbox Series X|S, and PS5.

**Update — what we found testing `server.zip` locally:** Initially, seeing a shipped Windows dedicated server binary (`MeteoriteServer-Win64-Shipping.exe`) raised hopes that CU5's own server stack could host community multiplayer sessions. After staging the runtime locally and tracing startup in `MeteoriteServer-Win64-Shipping.exe` (`ReleaseShippingServerWindowsServer`, CL `@1171633`), we confirmed it hits three built-in Shipping walls:

- **PlayFab GSDK (`rc = 3`):** Without `-noGSDK -nogsdk`, the GSDK module aborts in `~0.23s` expecting the Azure PlayFab Multiplayer Servers (MPS) container agent and `GSDK_CONFIG_FILE`.
- **Mandatory EOS Anti-Cheat Server + unshipped Azure MPS secret (`rc = 1`):** Passing `-noGSDK -nogsdk` skips GSDK init cleanly (`0x4013620`), but at `~1.05s`, `UMeteoriteAntiCheatSubsystem::Initialize` (`0x4d1e2b0`) calls `FMeteoriteAntiCheatManager::Initialize(bIsServer = true)` (`0x4d1da90`, hardcoded at `0x4d1e431`). Unlike the client branch (`0x4d1dee3`), **the dedicated server branch never checks `-noeac`**. It unconditionally loads `[EOSSDK.Platform.MeteoriteServer]` and looks up the environment variable `PF_MPS_SECRET_EosServerClientSecretBase64UrlEncoded` (`0x4b4d628`) — an Azure MPS-only production secret intentionally omitted from `DedicatedServerSettings-Windows.template.ini` and not shipped in `server.zip`. When missing, the server immediately exits via `RequestExitWithStatus(Force=true, ReturnCode=1)` (`0x4d1e4ad`) before `HaloSimulation_tag_release.dll` even loads.
- **Shipping build gate + client-side EAC enforcement:** Local allocation in `MeteoriteDedicatedServer` (`0x4ce8a90..0x4ce9d2e`) explicitly enforces `"Local allocation requires a non-farm Development server, bounded manifest and -nogsdk."` (and PlayFab entity authentication via `PFMultiplayerSetEntityToken` at `0x4d227b2`), whereas `server.zip` ships a `Shipping` binary. Even if a custom host were listening on UDP, the CU5 client (`HaloCampaignEvolved.exe` `0x804f210..0x804f590`) enforces `ProtectedMultiplayerDisabled` on **every** `NM_Client` connection over `GameNetDriver` whenever `-noeac` is active.

In short, `server.zip` appears to be an Azure MPS production dedicated-server package accidentally included in the Steam depot rather than a self-hostable community server.

### 2. Official multiplayer modes (`.mglo`) and native Megalo plumbing

Even outside `server.zip`, both the server archive and the normal Steam client install now include compiled Megalo gametype binaries at `Meteorite/Binaries/BlamData/maps/megalo/`:
- **`ctf.mglo`** (`14,173 B`)
- **`oddball.mglo`** (`10,046 B`)
- **`slayer.mglo`** (`8,666 B`)

Under the hood, Unreal picked up native C++ classes wiring Blam Megalo variants directly into the engine — `BlamGameEngineMegaloVariant` (`GetBasePlayerTraits`, `SetBasePlayerTraits`, `GetFlags`, `SetFlags`), `BlamBLFFileGameVariant`, `/Game/Blueprints/GameMode/DA_BuiltInGameVariants`, and a server-authoritative **`mp.Launch <UELevelPath> <ScenarioName> [GametypeName=slayer]`** command. Alongside `-PlayFabManagedMatchmaking` and `Blam.DS.Status`, the binaries even contain separate `"matchmaking#game is fully managed by the matchmaking service and dedicated host"` and **`"public custom game#game is partially managed by the user, and partially by a dedicated host"`** session descriptions, plus `"Placeholder for TU1/advanced Megalo settings."` strings.

While `server.zip` itself cannot be self-hosted locally, this native Megalo and custom-game plumbing shows how Halo Studios is structuring classic multiplayer modes inside the engine.

### 3. EasyAntiCheat (EOS) arrived quietly on PC — and enforces protected multiplayer

Unmentioned in the December 15 patch notes, CU5 adds **Easy Anti-Cheat (EOS)** to the shipped Windows client:
- **`start_protected_game.exe`** (`3,946,736 B`) in the root folder, plus `EasyAntiCheat/EasyAntiCheat_EOS_Setup.exe`, `Settings.json`, `Certificates/*`, and `Build/Config/anticheat_integritytool.cfg` (`max_active_game_instances = 1`).
- **`MeteoriteAntiCheat.uplugin`** and **`/Script/MeteoriteAntiCheat`** (`UMeteoriteAntiCheatSubsystem`, `UMeteoriteAntiCheatChannel`, `ESessionLeaveReason::AntiCheatBoot`).
- **Strict file-integrity rules:** `anticheat_integritytool.cfg` only exempts non-code/asset extensions (`.txt`, `.log`, `.ini`, `.jpg`, `.png`, etc.). `.dll`, `.pak`, `.utoc`, `.ucas`, and `.sig` are **not** excluded — so launching through `start_protected_game.exe` (Steam / Xbox app) with `dwmapi.dll`, `ue4ss/`, or `*_P` mod packs still inside the install directory risks an EAC violation.
- **What actually happens under `-noeac`:** Direct-launching `HaloCampaignEvolved.exe -noeac` (with `SteamAppId=2806050` / `SteamGameId=2806050` so `steam_api64.dll` signs in instead of hitting `LOGIN FAILED — Error code: Alpha`) lets solo modded Campaign, custom maps, Slayer, Forge, and Theater run cleanly with zero crashes. However, whenever a `-noeac` client joins **any** multiplayer session as `NM_Client` over `GameNetDriver` (`0x804f210..0x804f590` — PlayFab P2P, dedicated server, or direct IP), `UMeteoriteAntiCheatChannel` automatically returns the client to the main menu within ~2 seconds (`ProtectedMultiplayerDisabled`: *"Protected multiplayer is unavailable because Easy Anti-Cheat was disabled with -noeac."* / `ESessionLeaveReason::AntiCheatBoot`). Launching the EXE without `-noeac` outside `start_protected_game.exe` triggers `ProtectedLauncherRequiredInGame` (*"Easy Anti-Cheat is unavailable. Close the game and relaunch it through the game launcher."*).

Online Firefight matchmaking clearly needs anti-cheat protection. Just to be completely clear on our stance: **MJOLNIR Core will never bypass or tamper with EasyAntiCheat.** With our launcher's EAC safety guard keeping modded files cleanly set aside for Steam/Game Pass online play, modded CU5 sessions currently run solo/locally via `-noeac`, while **online modded multiplayer is on hold until we hear back from Halo Studios** on whether an MCC-style "Anti-Cheat Disabled" private/custom-game option can be supported for the modding community.

### 4. Hidden Firefight mechanics, customization setups & cut dev assets

- **King of the Hill, Banes, and Boons in HaloScript:** CU5 added **`15`** new King of the Hill HaloScript functions (`survival_mode_king_of_the_hill_enable` and 14 `survival_mode_*hill*` control/query functions), alongside `survival_mode_scenario_banes_enable`, `survival_mode_scenario_boons_enable`, `survival_mode_free_respawns_enable`, and `ai_set_resurrection_squad`.
- **Weapon & armor customization foundation:** Nine new weapon customization DataTables landed (`DT_BeamRifleCustomization`, `DT_BrutePlasmaRifleCustomization`, `DT_NeedleRifleCustomization`, `DT_PlasmaPistolCustomization`, `DT_PlasmaRifleCustomization`, `DT_SentinelBeamCustomization`, `DT_ShotgunCustomization`, `DT_SMGCustomization`, and `DT_SpikerCustomization`) alongside `6,324` new customization/mastery Unreal assets — and inside `player_model_customization_globals`, `chest selections` grew **`26 → 40`** while swapping old Halo: Reach placeholder names (`emile`, `carter`, `player_kelly`, `kat`) for proper Mark V sets.
- **Cut Forerunner Constructor Sentinel dev assets removed:** Among the `127` removed IoStore assets, CU5 scrubbed leftover `Developers/pawolmarans/Dev/` Forerunner Constructor Sentinel work-in-progress files (`SM_For_SentinelConstructor_01_Closed_Dev`, `M_Creature_ContructorSentinel_Dev`, `NS_ConstructionSentinel_Destroyed`) and experimental `NDC_*` Niagara DataChannel test assets.
- **Theater `.filmhce` snippet APIs:** `/Script/BlamSavedFilm` adds `BlamSavedFilmBlueprintLibrary` snippet recording and timeline marker APIs (`StartRecordingSnippet`, `StopRecordingSnippet`, `SaveSnippet`, `InsertFilmMarker`, `SeekToMarker`), plus `.filmhce`, `sf_camera.blob`, and `UHudDataAssetSavedFilmState`.

### 5. Live CU5 findings: `.mglo` bitstream shifts, shader pre-loading & UI notes

- **CU5 changed the Megalo `.mglo` bitstream format:** Disassembly of `HaloSimulation_tag_release.dll` (and live memory verification on CU5) pinned down two exact bitstream layout changes between CU4 and CU5: `content_header` (`0x3a08f0`) shrank content kind from `4` to `3` bits and dropped `map_id`, both author ASCII strings, and the description; and `PlayerTraits` (`0x221f50`) inserted two new `2`-bit offense fields right after `weapon_pickup`. Inside `HaloCampaignEvolved.exe`, `load_map` also gained a CU5 `case 2` campaign-struct Megalo override gate at `+0xfe20` (now patched as an 8th site alongside `map_registry.dll`), and `mjolnir_map_registry.dll` now transcodes validated CU4 `.mglo` files into CU5 format in memory on the fly so community maps and variants keep one shared format across CU4 and CU5.
- **Main menu shader pre-load lock & persistent cache:** CU5 ships a `4.93 MB` pre-cached pipeline library (`Meteorite_PCD3D_SM6.stable.upipelinecache`, `IncludeAllPrecachedPSOs = 1`, `[AdvancedShaderDelivery]`) and grays out menu options until `MeteoriteInstallPSOProgressSubsystem.PSOProgress` finishes reaching `0`. Note that user-side `.upipelinecache` writes flush on clean exits (killed or crashed runs re-run shader pre-loading on startup). MJOLNIR Lobby's injected `MULTIPLAYER` and `MJOLNIR THEATER` buttons now respect the same shader-lock state cleanly.
- **Known shipped CU5 `WBP_Roster` Mission Select glitch:** If you open `PLAY CO-OP -> Start Campaign` and see a white box / empty mission list, that is a shipped CU5 `WBP_Roster` UI bug (present even with zero mods loaded). Using `CAMPAIGN -> NEW GAME -> MISSION SELECT` renders all `65` campaign missions normally.

## MJOLNIR Core compatibility status

If you run MJOLNIR Core mods or tooling, here is where CU5 support stands after live testing:

- **Ported & Released on CU5 (Solo via `-noeac` — Launcher `v0.29.0` & Mods `v0.69.0`):**
  - Core definition tables (`defs/hce/tag-definitions.json`, `scripting.json`, `console.json`, and `shipped_banks.json` covering `169` shipped Wwise banks) are updated; `mjolnir` parses **`12,430 / 12,430` (`100.0%`)** CU5 tags and round-trips **`99 / 99`** (`27,866,214 B`) byte-for-byte.
  - **`blam-live`** (`string_id` + shifted object-model offset `+0x54 → +0x40`), **`blam-cli`** (`live engine` with `+0xfe20` gate + `uediff` `.locres`), and **`blam-megalo`** (CU4→CU5 `.mglo` transcoder) are updated and unit-tested (`101` tests across `blam-megalo` / C ABI, `102` tests in `blam-cli`).
  - Native DLLs (`mjolnir_map_registry.dll` with `8` CU5 engine sites + CU5 team armor hook, `mjolnir_lobby.dll`, `mjolnir_forge.dll`, `mjolnir_flycam.dll`, `mjolnir_blam_console.dll`, `mjolnir_theater.dll`) and Lua mods (`BlamGameFlowSubsystem`, menu/HUD/LevelLoader updates) are ported and **verified live on CU5** in solo Blood Gulch Slayer (`engine index 2: Megalo`, live HUD/radar/scripts) and Blood Gulch Forge (`engine index 1: sandbox`) with `0` crashes under `-noeac`.
  - **Launcher EAC Protection (`v0.29.0`):** Automatically sets aside conflicting mod files outside the install root before protected Steam/Game Pass launches and configures `-noeac` + `SteamAppId=2806050` for direct local `.exe` modded launches.
- **Currently Blocked (Awaiting Response from Halo Studios):**
  - **Modded online multiplayer:** Blocked across all `GameNetDriver` client joins by CU5's `UMeteoriteAntiCheatChannel` (`ProtectedMultiplayerDisabled` kicks `-noeac` clients back to the main menu within ~2 seconds).
  - **Local dedicated server hosting (`server.zip`):** Confirmed non-hostable locally — `MeteoriteServer-Win64-Shipping.exe` requires unshipped Azure MPS secret `PF_MPS_SECRET_EosServerClientSecretBase64UrlEncoded`, unconditionally initializes EOS Anti-Cheat Server without checking `-noeac`, and gates local allocation to Development builds.
  - **Our stance:** We will not bypass Easy Anti-Cheat. We are reaching out to Halo Studios to ask for an official MCC-style "Anti-Cheat Disabled" private/custom-game mode so modded multiplayer can safely coexist alongside EAC-protected Firefight matchmaking.

---

## Under the hood: the developer & data breakdown

For engineers, mod authors, and reverse engineers who want the raw measurements behind everything above, here is the complete CU4 → CU5 telemetry diff.

### Release telemetry at a glance

| Surface | CU4 (`2607-CU4`) | CU5 (`2611-CU5`) | Delta |
|:--|:--|:--|:--|
| Steam download / disk size | — | `27.30 GiB` (`29.31 GB`) | `84.91 GB` total on disk (`291` snapshot files, `291 ok / 0 bad`) |
| Shipped client file diff | — | `291` files checked | **`41` added, `2` removed, `74` changed** |
| `HaloCampaignEvolved.exe` | `230,866,704 B` | `237,887,248 B` | **`+7,020,544 B`** (`+7.02 MB`; `+5.05 MB` `.text`, `+1.64 MB` `.rdata`) |
| Exe strings (`.rdata`/`.data`) | `184,169` | `191,731` | **`+9,384`** added, `-1,822` removed |
| `HaloSimulation_tag_release.dll` | `14,668,560 B` | `14,463,760 B` | **`-204,800 B`** (`-204.8 KB`; `.data` `-543 KB` virt) |
| Sim DLL strings | `26,357` | `24,816` | `+245` added, **`-1,786`** stripped (legacy CHUD & debug) |
| Blam tags (`mjolnir tagdiff`) | `12,292` | `12,430` (`12,728` union) | **`436` added, `298` removed, `1,775` changed** (`1,369` substantive, `406` cook noise, `10,219` identical) |
| Non-tag UE IoStore assets | `92,899` | `100,939` | **`+8,167`** added, `-127` removed, `12,242` resized |
| World Partition cells | `14,450` | `14,615` | `+165` |
| Legacy `.pak` entries | `200,032` | `200,623` | `+595` added, `-4` removed, `81` resized (`+3` Wwise banks; `169` total banks) |
| `ScriptObjects` (`/Script/...`) | `54,830` | `56,366` | **`+1,599`** added (`+674` PlayFab, `+617` Meteorite, `+69` BlamEngine, `+58` BlamTagPythonAPI, `+31` BlamGlue, `+22` BlamSavedFilm), `-63` removed |
| Blam tag groups | `101` | `99` | **`+4`** added, **`-6`** removed, `27` edited, `0` version bumps |
| HaloScript vocabulary | `1,551` fn / `260` globals | `1,555` fn / `231` globals | `+30` / `-26` fn (`1,316` shifted); `+6` / `-35` globals |

### First Blam tag schema & memory layout overhaul

Through CU3 and CU4, the Blam tag schema never moved (`101` groups, `1,779` structs, `13,250` fields). CU5 reshapes both tag definitions and live sim memory layouts:

- **Legacy CHUD stripped (`-6` groups, `-285` tags):** Removed `chud_animation_definition`, `chud_definition`, `chud_widget_animation_data_template`, `chud_widget_placement_data_template`, `chud_widget_render_data_template`, and `chud_widget_state_data_template` (`180` animation defs, `62` chud defs, and `43` widget templates — making up `285` of the `298` removed tags). `chud_globals_definition` shrank `356 → 56 B` (`-107` fields), `chud_skin_info_block_struct` shrank `1,188 → 92 B` (`-79` fields), and `HaloSimulation_tag_release.dll` stripped the legacy CHUD shader table (`00: really simple shader` through `19: dir damage apply`). HUD state now lives in Unreal UI assets (`UHudDataAssetSurvivalState`, `UHudDataAssetSavedFilmState`).
- **`+4` new tag groups:** `loadout_globals_definition`, `location_name_globals_definition`, `mark_navpoint_globals`, and `mark_navpoint_object_properties` (paired with `mark_navpoint_debug_player` and `mark_navpoint_rate_limiting_enabled` console globals).
- **Struct & runtime layout changes:** `game_engine_settings_definition` grew `41,765 → 75,393 B` (`2,972` diffs, `player traits` `10 → 13`, survival variant/round/bonus-wave/set blocks expanded). `survival_mode_globals` grew `112 → 124 B` (`56` `skull incidents`), `globals` expanded `campaign_metagame_globals_block` (`56 → 64 B`), and `scenario` grew `campaign_metagame_scenario_block` (`16 → 28 B`) and `scenario_profiles_block` (`120 → 140 B`). At runtime inside `blam-live`, **`object_block_struct` shrank `332 → 316 B`** (shifting the `model` tagref offset from `+0x54` to **`+0x40`**), and the **`string_id` hash table shrank** (`1,046,528 → 614,400` buckets, `523,264 → 307,200` max entries, `2,678 → 2,663` builtins).
- **Remaining non-CHUD tag removals (`13`):** `-1` `brutes-wave_template`, `-2` `shield_impact` (`spartan_1p`, `spartan_3p`), `-1` `plasma_rifle_red` `model_animation_graph`, `-4` `effect` (Hunter melee / Spirit cannon), and `-5` Spirit `hull_cannon_arm` garbage tags.

### Packaging, PE imports, localization & HaloScript shifts

- **Container & asset additions:** `pakchunk600-Windows.{pak,ucas,utoc}` adds an **`833.1 MB`** (`833,130,064 B` `.ucas`) Firefight chunk container; `8` Survival `.umap` maps (`Sur_A30`, `Sur_B30`, `Sur_C10_Night`, `Sur_C45`, `Sur_E10`, `Sur_E20`, `Sur_E30`, `Sur_PlagueShip`), `+122` `squad_template` tags across Covenant, Flood, Forerunner, and Sacristan folders, and `+3` formations (`combat_wedge`, `points`, `spawn_linear`) ship alongside `857` new `scoring_achievements` JSON predicates inside the EXE (including `FloodPure`, `Sacristan`, `Ops Grunts with Plasma Pistols on Salvation`, and `DA_ChallengeMasteryCatalog`).
- **PE & SDK deltas:** `HaloCampaignEvolved.exe` gained imports from `crypt32.dll` (`+5`), `ncrypt.dll` (`+2`), `partywin.dll` (`+5`), and `playfabmultiplayerwin.dll` (`+3`), while dropping `58` `NVSDK_NGX_*` exports. FidelityFX DLLs moved from `Engine/Plugins/Halo.External/FSR4/...` to `Engine/Plugins/Halo.External/FSR/...` alongside the newly added `amd_fidelityfx_loader_dx12.dll`.
- **Network & localization:** Added `Meteorite/Binaries/Win64/MeteoriteNetworkCompatibility.json` (`{"Generation": 1, "AliasRetentionHours": 24}`). All `13` `Game.locres` and `Subtitles.locres` tables grew in `.pak` (e.g. `en/Game.locres` `756,750 → 905,056 B`, `+19.6%`; `en/Subtitles.locres` `172,433 → 178,215 B`).
- **HaloScript opcode shifts:** `1,316` functions shifted opcode indices (`cheat_all_weapons` `333 → 332`, `cheat_all_vehicles` `334 → 333`, `drop_safe` `339 → 338`). Anyone hardcoding HaloScript opcodes should re-read from the updated CU5 `defs/hce/scripting.json`.

### The timeline so far

| | Launch (CU2) → CU3 | CU3 → CU4 | CU4 → CU5 |
|:--|:--|:--|:--|
| Shipped | July 29 | August 17 | December 15 |
| Tags added | `1` (`c40` Banshee door graph) | `1` (`A10` cryo capsule graph) | **`436`** (Firefight, Flood/Sacristan AI, Pelican interp, etc.) |
| Tags removed | `0` | `0` | **`298`** (`285` legacy `chud_*` + `13` others) |
| Tags changed | `375` | `358` | **`1,775`** (`1,369` substantive, `406` cook noise) |
| Tag schema | Frozen (`101` groups) | Frozen (`101` groups) | **First overhaul (`101 → 99` groups, `27` edited)** |
| The headline | B40 encounter rework | AI firing-pattern rebalance | Firefight, Theater, `server.zip`, native Megalo, & EAC |

### How this post was made

Before CU5 landed, we locked and materialized a full local snapshot of CU4 (`D:\hce-prev`) from our content-addressed archive (`291` verified files). Once Build `27077504` went live on Steam, our pipeline snapshotted CU5, diffed every file, PE section/import, IoStore/Pak entry, `ScriptObject`, Blam schema definition, HaloScript opcode table, and all `12,728` Blam tags — and cross-referenced those measurements directly against the December 15 patch notes.
