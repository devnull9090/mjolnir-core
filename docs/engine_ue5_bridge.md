# UE5-to-Blam synchronization bridge

Part of the [engine reference](engine_reference.md). This page documents the
complete bi-directional ABI between Unreal Engine 5 (`HaloCampaignEvolved.exe`)
and the Blam simulation (`HaloSimulation_tag_release.dll`): how UE5 loads the
DLL via `CreateBlamEngineShell`, passes `BlamEngineStartupOptions`, pumps
lock-free commands into the 60 Hz simulation worker thread, registers all 3,170
HaloScript console commands into UE5's `IConsoleManager`, exposes all 47
`IBlamEngineHost` callbacks and 23 `FBlamEngineLauncher` sub-interfaces back to
Blam, and exchanges per-frame double-buffered world snapshots, audio, effects,
incidents, input, networking, and IoStore tag I/O. It supersedes the CU2
exploratory shell notes in
[halosimulation_tag_release.md](halosimulation_tag_release.md).

| | |
|---|---|
| Subsystem | `CreateBlamEngineShell`, Primary Shell interface (`0x7b0560`), Embedded Command Queue (`0x7b0610`), `RuntimeInstance` (`0x488` B, `0x7b0518` / `0x7b6940`), UE5 `FBlamEngineLauncher`, and the 47-slot `IBlamEngineHost` (`exe+0x0c1657b0`) |
| Tag data | Startup registration feeds all 137 tag groups (`0x9aa460`), 15 string-id namespaces (`0x81fca0`), and 12+ Blam object fourCCs into UE5; per-frame snapshots carry live tag handles and object/unit/camera/HUD state |
| Simulation code | `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/bridge/` (`rvas.rs`, `shell.rs`, `commands.rs`, `host.rs`), `native/blam_console/mjolnir_blam_console.c`, `native/lobby/mjolnir_lobby.c` |
| Tools | `cargo test -p blam-sim`, `mods/MJOLNIRBlamConsole`, `mods/MJOLNIRLobby` |
| Status | Full CU4 static trace of both sides of the ABI (`HaloSimulation_tag_release.dll` + `HaloCampaignEvolved.exe`): factory, startup struct, all 9 Primary Shell slots, all 9 Embedded Queue slots, Categories `0..=4` and all 17 Category-0 subtypes, all 47 `IBlamEngineHost` slots, all 23 `FBlamEngineLauncher` sub-interfaces, and the per-frame double-buffered snapshot pipeline; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Unreal Engine 5 drives `HaloSimulation_tag_release.dll` through a single
exported factory function, `CreateBlamEngineShell(IBlamEngineHost*, IBlamEngineShell**)`,
which establishes a strict two-way virtual-interface boundary **[traced]**.
Going **UE5 → Blam**, `FBlamEngineLauncher` initializes the shell root path,
starts a dedicated 60 Hz simulation worker thread (`dll+0x9e60`) with a 16-byte
`BlamEngineStartupOptions` struct (`run_mode = 2`), registers all 3,170
HaloScript console commands into UE5's `IConsoleManager`, and enqueues
asynchronous lifecycle, user, profile, console, viewport, and theater commands
into a 32-entry Win32 lock-free SLIST command queue drained each tick by
`Embedded[0]` (`dll+0xe670`) **[traced]**. Going **Blam → UE5**, every
simulation subsystem holds no direct Unreal headers; instead, it calls back
through the 47-slot `IBlamEngineHost` vtable (`exe+0x0c1657b0`) stored at
`[g_blam_engine_shell + 0x10]` — guarded on the tick hot-path by
`get_active_host_for_sync` (`dll+0x00cdc0`) — to acquire the cross-engine sync
lock, publish double-buffered per-frame object/unit/camera/HUD/lighting
snapshots (`dll+0x1af290` → `dll+0x00ce50`), dispatch Wwise audio, VFX, and
Megalo incidents, read raw input and profiles, open tags from UE5's IoStore
(`ITagIoHandler`), store checkpoints and saved films, and route multiplayer
networking through PlayFab **[traced]**.

## The tag data

The bridge itself is code-defined, not tag-authored, but three startup
metadata streams and one live reflection layer cross the ABI at boot and
runtime **[traced]**:

- **Tag group & string-id registration**: `Primary[2]` (`dll+0x7360`) walks all
  137 compiled tag groups (`0x9aa460` via `0x3b740`) and all 15 string-id
  namespaces (`0x81fca0` via `0x3bac0`) and pushes them to `Host[36]` (`+0x120`,
  stubbed to a no-op vtable `exe+0xc10e7d8` in shipping builds) **[traced]**.
- **Object type registration**: `0x3b820` pushes all 20 Blam engine type fourCCs
  — the 14 `g_object_type_definitions` (`bipd`, `vehi`, `weap`, `eqip`, `term`,
  `proj`, `scen`, `mach`, `ctrl`, `ssce`, `bloc`, `crea`, `gint`, `efsc`) plus 6
  auxiliary categories (`effe`, `snd!`, `lsnd`, `scmb`, `cine`, `drdf`) — to
  `Host[38]` (`+0x130`, `exe+0xc10fa18`) so UE5's actor spawner maps Blam classes
  to Unreal representation classes. See
  [World state, datum tables, and UE5 actor sync](engine_world_sync.md)
  **[traced]**.
- **Live tag reflection (`RuntimeInstance`)**: `Primary[2]` allocates a
  `0x488`-byte `RuntimeInstance` (`dll+0x9b00`) returned to
  `FBlamEngineLauncher + 0x1d0`, exposing `ITagDatabase` (`+0x10`, 24-slot
  vtable `dll+0x7b6940`, global mirror `dll+0xd72d68`) plus 72-slot
  (`dll+0x7b18f0`) and 58-slot (`dll+0x7b1b38`) live tag field/block reflection
  interfaces for UE5 tooling and asset inspectors **[traced]**.
- **Per-frame snapshots**: `dll+0x1af290` publishes live object handles, tag
  handles, transforms, animation states, weapon states, camera matrices, HUD
  state, and BSP/lighting batches into UE5's double-buffered synchronization
  buffers owned at `FBlamEngineLauncher + 0x50` and `+0x98` **[traced]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| Simulation DLL | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` (14,668,560 bytes, SHA-256 `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7`, Image base `0x180000000`) |
| Host EXE | `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` (230,866,704 bytes, SHA-256 `EB1DACA659207F2B5C8A6FD922917195AE9C8AE19E771E396E08906282A4B152`, Image base `0x140000000`) |
| Game build | CU4 (`config/hce-build.lock.json`, UE 5.5.4) |

Below, `dll+...` denotes an RVA into `HaloSimulation_tag_release.dll` and
`exe+...` denotes an RVA into `HaloCampaignEvolved.exe`.

### Code map

| Address | Role | Label |
|---|---|---|
| `dll+0x006980` | Export `CreateBlamEngineShell(IBlamEngineHost*, IBlamEngineShell**)`: allocates `0x5a0` B (32-byte aligned), stores host at `+0x10`, installs `0x7b0560` at `+0x00` and `0x7b0610` at `+0x140`, initializes 3 SLISTs (`+0x560/+0x570/+0x580`) and 32-entry event pool, stores singleton in `dll+0x2c40028`. | traced |
| `dll+0x7b0560` | Primary Shell vtable (9 slots `0..=8`): shutdown, init root path, startup (`0x7360`), stop worker, get embedded queue, `GetConsoleCommandList`, aux `shared_ptr`, debug callback registrar (no-op), CFG placeholder. | traced |
| `dll+0x7b0610` | Embedded Command Queue vtable (9 slots `0..=8`): `Embedded[0] = 0xe670` drains SLISTs each simulation tick; slots `1, 2, 4, 5` enqueue typed payloads (Categories `0, 1, 3, 4`). | traced |
| `dll+0x009e60` | Dedicated 60 Hz simulation worker thread (4 MiB stack): runs initialization, sets ready flag `dll+0xd72c1e`, executes `main_loop` (`dll+0x1af6e0`), runs shutdown (`dll+0x61f0`), and invokes `Host[3]` (`+0x18`) to signal exit. | traced |
| `dll+0x009b00` / `0x7b0518` | `RuntimeInstance` (`0x488` B, 9-slot outer vtable `0x7b0518`; embedded `ITagDatabase` at `+0x10`, 24-slot vtable `0x7b6940`, global mirror `0xd72d68`). | traced |
| `dll+0x00cdc0` | `get_active_host_for_sync()`: reads `g_blam_engine_shell` (`0x2c40028`) → `Host*` (`+0x10`) and calls `Host[16]` (`+0x80`, `IsSyncActive`); returns `Host*` only when UE5 sync is active (75 call sites across 66 functions). | traced |
| `dll+0x00ce40` | `get_host_context()`: unconditionally returns `[g_blam_engine_shell + 0x10]` when the shell exists (17 direct call sites, plus inline reads). | traced |
| `dll+0x1af290` / `0x00ce50` | Per-frame UE5 snapshot publish pipeline: acquires write buffer via `Host[29]` (`+0xe8`), writes input/render/objects/units (`0x11950`, `0x11d20` 13.7 KB, `0x1bf50`), camera/HUD (`Host[31] +0xf8` → `0x1abd0`), per-player state (`Host[21] +0xa8`), flushes VFX (`Host[23] +0xb8`), publishes world/lighting (`Host[26] +0xd0` → `0x19f90`/`0x1a2e0`), post-tick (`Host[44] +0x160`), and match state (`Host[45] +0x168` → `0x10420`). | traced |
| `dll+0x0110a0` | Thread profiler / Unreal Insights thread namer (`Host[46] +0x170`): registers 12 Blam worker names from table `dll+0x7b17a0` (`MAIN`, `ASYNC_0..2`, `NETWORK_RECEIVE`, `PROFILER`, `EVENT_LOGS`, `BLOCK_DETECT`, `job0..3`). | traced |
| `exe+0x7b20a70` / `0x7b20bf6` | `FBlamEngineLauncher::Initialize` (function entry `0x7b20a70`; shell-init body `0x7b20bf6`): constructs `IBlamEngineHost` (`exe+0x7b316b0`), loads `HaloSimulation_tag_release.dll`, invokes `CreateBlamEngineShell` and `Primary[1]`, instantiates sub-interfaces at `launcher + 0x30..+0x190`, and calls `exe+0x7b21cf0` and `exe+0x7b23810`. | traced |
| `exe+0x7b23810` | Post-init launcher startup: populates 16-byte `BlamEngineStartupOptions` (`run_mode = 2`), calls `Primary[2]`, receives `RuntimeInstance*` at `launcher + 0x1d0`, calls `Primary[5]` to register all 3,170 HaloScript commands in UE5 `IConsoleManager`, and calls `Primary[7]`. | traced |
| `exe+0x0c1657b0` | `IBlamEngineHost` vtable (47 slots, `0..=46`, offsets `+0x000..+0x170`). Note: `exe+0x0c1657a8` is an unrelated single-slot precursor; `0x0c1657b0` is the vptr installed by `exe+0x7b316b0`. | traced |
| `exe+0x7b24160` / `0x7b1d8e0` | Clean shutdown request and wait: transitions launcher state `+0x1a8` `0 → 1`, sets stop flag `[launcher+0x140]+0xa`, enqueues shell command `0/7`, and spins until `Host[3]` (`exe+0x7ba0e20`) atomically writes `2` to `[launcher+0x1a8]`. | traced |

### Shell factory and `BlamEngineStartupOptions`

`CreateBlamEngineShell` (`dll+0x6980`) allocates a `0x5a0`-byte object with
32-byte alignment, stores the UE5 `IBlamEngineHost*` at `+0x10`, installs the
Primary vtable (`dll+0x7b0560`) at `+0x00` and the Embedded Command Queue
vtable (`dll+0x7b0610`) at `+0x140`, initializes three Windows `SLIST_HEADER`
queues (`+0x560`, `+0x570`, `+0x580`) backed by a 32-entry reusable pool
(`+0x160..+0x560`), saves the global singleton pointer at `dll+0x2c40028`, and
returns `true` **[traced]**.

#### Primary Shell interface (`dll+0x7b0560`, 9 slots)

| Slot | Offset | RVA | Signature / behavior | Label |
|---:|---:|---:|---|---|
| 0 | `+0x00` | `0x007230` | `Shutdown()`: clears `[this+8]`, `[this+0x10]`, `[dll+0x2c40028]`, frees `0x5a0` B allocation. | traced |
| 1 | `+0x08` | `0x007280` | `InitializeRootPath(string_view*)`: copies root path into `[this+0x28..+0x127]`, normalizes `/` to `\` with trailing `\`, initializes build info (`0x6820` `"Aug 11 2026"`, `"blam_dll"`), sets `[this+8] = 1`. | traced |
| 2 | `+0x10` | `0x007360` | `Startup(const BlamEngineStartupOptions*, RuntimeInstance** out)`: validates `[this+0x18] == null` (else returns error `2`), sets `g_run_mode` (`0x97c144`), initializes string-id registry, tag instance/name/stream/resource tables, pushes tag groups (`0x3b740`), string-id namespaces (`0x3bac0`), and object types (`0x3b820`) to UE5, allocates `0x488`-byte `RuntimeInstance` (`0x9b00`) into `*out`, and spawns 60 Hz worker thread `0x9e60` (4 MiB stack), spinning until `0xd72c1e != 0`. | traced |
| 3 | `+0x18` | `0x0089f0` | `StopWorker(RuntimeInstance**)`: drains/destroys `RuntimeInstance`, joins worker thread handle `[this+0x20]` (`WaitForSingleObject(INFINITE)` + `CloseHandle`), clears `[this+0x18]`. | traced |
| 4 | `+0x20` | `0x006940` | `GetCommandQueue()`: returns `this + 0x140` (vtable `dll+0x7b0610`). | traced |
| 5 | `+0x28` | `0x008b00` | `GetConsoleCommandList(shared_ptr<vector<Entry_0x48>>* out)`: enumerates all `0xc62` (3,170) console entries — `1,475` external globals (`0x7ee540`) plus `1,695` HaloScript functions (`0x81ba20`) — formatting `<type>` signatures from `0x9aa1c0` into `0x48`-byte entries `{std::string name, std::string usage, bool active}`. `exe+0x7b23913` registers every entry in UE5's `IConsoleManager`. See [HaloScript VM and console runtime](engine_haloscript.md). | traced |
| 6 | `+0x30` | `0x009a00` | `CreateAuxList(shared_ptr* out)`: allocates empty `shared_ptr<vector>` with control block vtable `dll+0x7b04d8`. | traced |
| 7 | `+0x38` | `0x009a70` | `RegisterDebugCallbacks(fn0, fn1, fn2, fn3)`: accepts four `std::function` objects by value from `exe+0x7b24101`; in `tag_release` the body is compiled out and only destroys the four `std::function` arguments. | traced |
| 8 | `+0x40` | `0x006130` | CFG no-op (`ret`). | traced |

#### `BlamEngineStartupOptions` (16 bytes, passed to `Primary[2]`)

Recovered from the caller `exe+0x7b23853..0x7b23872` and callee `dll+0x739c..0x73d3` **[traced]**:

```c
struct BlamEngineStartupOptions {
    uint32_t run_mode;   // +0x00: 0 = unset, 1 -> g_run_mode=0 (tool/standalone),
                         //        2 -> g_run_mode=2 (UE5 host, shipped value at exe+0x7b23859),
                         //        other -> g_run_mode=1
    uint8_t  flags;      // +0x04: bit 0 = 1 (always set by exe+0x7b2386a),
                         //        bit 1 = (byte [exe+0xd4b530c] & 1)
    uint8_t  pad[3];     // +0x05..+0x07
    uint64_t reserved;   // +0x08: 0
};
```

#### `RuntimeInstance` (`0x488` bytes, `dll+0x7b0518` / `dll+0x7b6940`)

Returned through `Primary[2]`'s third parameter into `FBlamEngineLauncher + 0x1d0` **[traced]**:

- Outer vtable (`dll+0x7b0518`, 9 slots): `[0] 0x6950` returns `this + 0x10`
  (`ITagDatabase`), `[2] 0x9bb0` tag memory/stats query, `[3] 0x9bc0`
  `TagTryGetDefinition` (`0x2014f0`), `[4] 0x9be0` `TagGetName`, `[5] 0x9c10`
  `TagLoad` (`0x203000`), `[6] 0x9c20` `StringIdGetString` (`0x204b60`),
  `[7] 0x9c30` `StringIdRetrieve` (`0x205070`) **[traced]**.
- Inner `ITagDatabase` (`this + 0x10`, 24-slot vtable `dll+0x7b6940`, global
  mirror `dll+0xd72d68`) provides live tag enumeration and field/block
  reflection through two secondary vtables: 72-slot `dll+0x7b18f0` (tag field
  accessor) and 58-slot `dll+0x7b1b38` (tag block/struct accessor) **[traced]**.

### UE5 → Blam lock-free command queue (`dll+0x7b0610`)

UE5 never mutates simulation globals from the Unreal game thread. Instead, it
calls `Primary[4]` (`0x6940`) to obtain the embedded queue at `shell + 0x140`
and enqueues typed commands onto Win32 SLISTs. Once per simulation tick, the
worker thread calls `Embedded[0]` (`dll+0xe670`) to reverse and drain the queue
in FIFO order **[traced]**.

| Slot | Offset | RVA | Category | Role | Label |
|---:|---:|---:|---:|---|---|
| 0 | `+0x00` | `0x00e670` | Drain | Pops all pending SLIST nodes, dispatches Categories `0, 1, 3, 4`, returns nodes to 32-entry pool. Hooked by `MJOLNIRBlamConsole` to run commands on the simulation thread. | traced, live |
| 1 | `+0x08` | `0x00e140` | Cat `0` | Enqueues lifecycle / session / pause / checkpoint / load-map command (`subtypes 0x00..=0x10`). Hooked by `MJOLNIRLobby`. | traced, live |
| 2 | `+0x10` | `0x00e2a0` | Cat `1` | Enqueues local / online user identity & sign-in command (`subtypes 0..=3`). Hooked by `MJOLNIRLobby`. | traced, live |
| 3 | `+0x18` | `0x006130` | Cat `2` | No-op (`ret`). | traced |
| 4 | `+0x20` | `0x00e510` | Cat `3` | Enqueues profile sync, HaloScript/console execution, viewport resize, and atomic toggle (`subtypes 0..=4`). Hooked by `MJOLNIRLobby`. | traced, live |
| 5 | `+0x28` | `0x00e5f0` | Cat `4` | Enqueues Saved Film / Theater playback controls (`subtypes 0..=2`, gated on `0x20a730`). | traced |
| 6–8 | `+0x30..+0x40` | `0x00e100..` | Release | Pool/payload release thunks. | traced |

#### Category 0 subtypes (`dll+0xf460` jump table, 17 commands `0x00..=0x10`)

| Subtype | Handler RVA | Simulation action | Label |
|---:|---:|---|---|
| `0x00` | `0x00eb74` | Reset session / launch flow to state `1`. | traced, live |
| `0x01` | `0x00eb8f` | Calls `0x532a70` (session/lobby helper). | traced |
| `0x02` | `0x00eba0` | Game-save / quit-to-frontend reset path. | traced |
| `0x03` | `0x00ee09` | Pause simulation (`game_time + 2` bit 2 set). | traced |
| `0x04` | `0x00ee43` | Unpause simulation (`game_time + 2` bit 2 clear). | traced |
| `0x05` | `0x00ee81` | Soft-pause / slow-motion flag (`game_time + 2` bit 10 set). | traced |
| `0x06` | `0x00eeb8` | Clear soft-pause / slow-motion flag (`game_time + 2` bit 10 clear). | traced |
| `0x07` | `0x00eeef` | **Exit simulation loop**: sets `dll+0x1357023 = 1` when no game is active (`0x209a20`) or when `game_options.mode == 1` (Campaign). Shipped bug: drops exit in mode `2` (Multiplayer/Forge) unless patched at `dll+0xef18` (`mjolnir_map_registry.dll`). | traced, live |
| `0x08` | `0x00ef2a` | Quit / session event `0xa` notification. | traced |
| `0x09` | `0x00ef69` | Save checkpoint (`0x4ccf30(3)`). | traced |
| `0x0a` | `0x00ef9b` | Revert to last checkpoint (`0x4ccf30(2)`). | traced |
| `0x0b` | `0x00efc6` | **Load Map**: forwards `0x170`-byte payload (map path, difficulty, player count, `has_campaign_variant` at `+0x5a`, `CampaignVariantStorage` at `+0x5b`) to `dll+0x00f650`. | traced, live |
| `0x0c` | `0x00f226` | Unload current map and reset launch state to `1`. | traced |
| `0x0d` | `0x00f296` | Restart mission (`0x4ccf30(0xb)`). | traced |
| `0x0e` | `0x00f2bd` | Revert / restart variant (`0x4ccf30(0xc)`). | traced |
| `0x0f` | `0x00f313` | Pause match / session (`0x4eebb0(0)`). | traced |
| `0x10` | `0x00f38f` | Resume match / session (`0x4eebb0(1)`). | traced |

#### Categories 1, 3, and 4 subtypes

- **Category 1 (`0xe2a0`, user & identity)** **[traced]**:
  - `0`: Update local user display name.
  - `1`: Local user sign-in — generates an 8-byte random XUID into `0x172c1e0`
    and registers the local user (`0x4ce770`).
  - `2`: Local user sign-out / controller detach (`0x4ce9c0`).
  - `3`: Online user / PlayFab identity update (`0x4cf710`).
- **Category 3 (`0xe510`, profile, console, viewport)** **[traced]**:
  - `0`: Sync player profile and control bindings from `Host[30]` (`+0xf0`).
  - `1`: Execute HaloScript/console command **only when in-game** via
    `0x1f8710("shell_event", cmd, 1)`.
  - `2`: Execute HaloScript/console command **unconditionally** (even at the
    frontend) via `0x1f8710("shell_event", cmd, 1)`.
  - `3`: Update simulation viewport width, height, and aspect ratio
    (`0x2c3b078`, `0x2c3b07c`, `0xa29744`).
  - `4`: Atomic `xchg` flag at `0x97c180`.
- **Category 4 (`0xe5f0`, Saved Film / Theater, gated on `0x20a730`)** **[traced]**:
  - `0`: Set theater playback speed (`0x2149f0`, clamped to `[0.0, 3.0]` via `dll+0x8f2c54`).
  - `1`: Toggle pause / single-step (`0x215050` → `0x215af0`).
  - `2`: Seek to target film tick (`0x214d50` → `0x38a2e0` keyframe lookup → `dll+0x13d4420`). See [Saved Film and Theater engine](engine_theater.md).

### Blam → UE5 Host Interface (`IBlamEngineHost`, `exe+0x0c1657b0`, 47 slots)

`FBlamEngineLauncher::Initialize` (`exe+0x7b20bf6`) constructs an
`IBlamEngineHost` instance (`exe+0x7b316b0`, vtable `exe+0x0c1657b0`) holding
`FBlamEngineLauncher*` at `this + 0x40`, and populates 23 UE5 sub-interfaces at
`FBlamEngineLauncher + 0x30 .. +0x190`. Slots `0..=19` are direct
synchronization and lifecycle callbacks; slots `20..=46` are service locators
returning sub-interface pointers **[traced]**.

#### Slots `0..=19`: Synchronization lock and lifecycle callbacks

| Slot | Offset | EXE RVA | Blam callers | Role | Label |
|---:|---:|---:|---|---|---|
| 0 | `+0x000` | `0x7ba0b70` | `0x1af6e0`, `0x2034a0` | `AcquireSimulationLock`: takes the cross-engine Blam↔UE5 tick lock. | traced |
| 1 | `+0x008` | `0x7ba0bf0` | `0x1af990` | Wait / notify on `[this+0x68]` frame sync event. | traced |
| 2 | `+0x010` | `0x7ba0c60` | `0x1af6e0` | `ReleaseSimulationLock`: releases the cross-engine tick lock. | traced |
| 3 | `+0x018` | `0x7ba0e20` | `0x9e60`, `0x1a8c90` | `SignalWorkerExited`: atomically writes `2` into `[launcher + 0x1a8]` (`xchg`), unblocking `exe+0x7b1d8e0` on quit. | traced, live |
| 4–6 | `+0x020..+0x030` | `0x3532830` | — | Compiled-out no-ops (`ret`). | traced |
| 7 | `+0x038` | `0x7ba0e30` | `0x20d5d0` | Game-thread delegate notification on map-load begin (`GetBlamSubsys` `exe+0x7b30430`). | traced |
| 8 | `+0x040` | `0x7ba0f30` | — | Game-thread delegate notification (map/session event). | traced |
| 9 | `+0x048` | `0x7ba1030` | `0xfa10`, `0x20fcf0` | Game-thread delegate notification on load/error state transition. | traced |
| 10 | `+0x050` | `0x7ba12d0` | `0x206d70` | Game-thread delegate notification on `main_game_start`. | traced |
| 11 | `+0x058` | `0x7ba11e0` | `0xe670` | Game-thread delegate notification from command drain. | traced |
| 12 | `+0x060` | `0x7ba1130` | `0xe670`, `0x20d1b0` | Game-thread delegate notification on map unload / command ack. | traced |
| 13 | `+0x068` | `0x7ba1160` | `0x19bbd0` | Game-thread delegate notification during `scenario_load`. | traced |
| 14 | `+0x070` | `0x7ba11a0` | `0x201f30`, `0x20d5d0` | Game-thread delegate notification during tag/map load progress. | traced |
| 15 | `+0x078` | `0x7ba13a0` | `0xe670`, `0x20d1b0`, `0x47b5c0`..`0x55df50` (8 fns) | Session/lifecycle state change notification (skips event `edx == 2`). | traced |
| 16 | `+0x080` | `0x7ba14b0` | `0x00cdc0` | `IsSyncActive()`: atomic `lock cmpxchg` check on `[launcher + 0x1ac]`; gates all 75 sync-path callers of `dll+0x00cdc0`. | traced |
| 17 | `+0x088` | `0x7ba14d0` | `0x336450` | `GetSystemLocaleLcid()`: returns UE5 active culture/locale to Blam language selector. | traced |
| 18 | `+0x090` | `0x7ba1980` | — | `IsCurrentThreadHoldingLock()`: compares current thread ID with lock owner. | traced |
| 19 | `+0x098` | `0x3532830` | — | Compiled-out no-op (`ret`). | traced |

#### Slots `20..=46`: All 23 `FBlamEngineLauncher` sub-interface locators

| Slot | Offset | EXE RVA | Launcher field | Sub-interface vtable | Blam usage & subsystem | Label |
|---:|---:|---:|---|---|---|---|
| 20 | `+0x0a0` | `0x7ba1720` | `[launcher + 0x70] + 0x20` | — | **Audio (`BlamAudio` / Wwise)** — two-level dispatch across 32 call sites (`Host[20]->slot_0()` → 17 inner Wwise slots `+0x000..+0x0a0`). See [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md). | traced |
| 21 | `+0x0a8` | `0x7ba1740` | `[launcher + 0x50] + 0x1320` | — | **Per-Player Observer / FOV Snapshot Buffer** — receives `0x50`-byte orthonormal camera + profile-FOV snapshot per local player from `0x00cebc..0x00d093`. See [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md). | traced |
| 22 | `+0x0b0` | `0x7ba1820` | `launcher + 0xe0` | `exe+0xc14bc30` (2 slots) | **Input / Focus Bridge** — queried by `0x1a870` inside `0x00ce50`. | traced |
| 23 | `+0x0b8` | `0x7ba1750` | `launcher + 0x60` | — | **Effects / Particles / Megalo Incidents (`BlamEffect`)** — 15 called sub-vtable slots (`0, 2..=15` of 16) across 24 functions via `0xcdc0` (including `0x406560` Megalo incidents → `vtable[4] +0x20`, flushed at `0x1af3b7`). See [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md). | traced |
| 24 | `+0x0c0` | `0x7ba1760` | `launcher + 0x78` | `exe+0xc11b558` (47 slots) | **Virtualized Game/Content Filesystem** — 27 sites across 24 functions (`0x74df40..0x74fc20`, `mapinfo` `0x324400`, `.mglo` reader `0x3f8a00`). | traced, live |
| 25 | `+0x0c8` | `0x7ba1770` | `launcher + 0x88` | `exe+0xc11b558` (47 slots) | **Virtualized User/Profile Storage** — 7 functions (`preferences.dat`, `sf_history.blob`, `_%d.bin`). | traced |
| 26 | `+0x0d0` | `0x7ba1780` | `launcher + 0x98` | — | **World / BSP / Lighting Batch Snapshot** — published by `0x1af3d6` → `0x19f90` / `0x1a2e0`. | traced |
| 27 | `+0x0d8` | `0x7ba1790` | `launcher + 0xf0` | `exe+0xc150650` (4 slots) | **SaveGame / Checkpoint Storage** — 13 sites across 6 functions (`0x19d400`, `0x19d730`, `0x19df80`, `0x1ef7a0`, `0x2fbb90`). | traced |
| 28 | `+0x0e0` | `0x7ba17a0` | `launcher + 0x40` | — | **Checkpoint / World-Reset Sync Notifier** — 5 functions via `0xcdc0` (`0x19d400`, `0x19d730`, `0x19df80`, `0x1ad9f0`, `0x4fe580`). | traced |
| 29 | `+0x0e8` | `0x7ba17b0` | `launcher + 0x50` | — | **Per-Frame Double-Buffered State Snapshot Root** — `0x1af290` acquires write buffer, fills via `0x00ce50` (including all 20 object/unit/item/device/projectile slots in `0x11d20` and `+0xc0/+0xc8` in `0x1bf50`), and commits swap; consumed on UE5 side by `FBlamSyncDuringPhysicsTickFunction::ExecuteTick` (`exe+0x7b25450` → `exe+0x7a10340` `2048`-bit `TBlamDatumBitArray`). See [World state, datum tables, and UE5 actor sync](engine_world_sync.md). | traced |
| 30 | `+0x0f0` | `0x7ba17c0` | `launcher + 0xa8` | `exe+0xc14e600` (`0x268` B) | **Player Profile & Sensitivity** — `0xe670` (cmd `3/0`), `0x45edf0`, `0x46ec20`; `slot_0` (`exe+0x7a112e0`) copies `0x94` B settings for player `0..=3`. See [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md). | traced |
| 31 | `+0x0f8` | `0x7ba17f0` | `[launcher + 0x50] + 0x1330` | — | **Camera & HUD Snapshot Buffer** — written at `0x00cea8` → `0x1abd0`. See [Camera, observer, and director system](engine_camera_director.md). | traced |
| 32 | `+0x100` | `0x7ba1800` | `launcher + 0xc8` | `exe+0xc14b958` (6 slots) | **Raw Input / Mouse / Gamepad** — `0x1a870`, `0x1a8f20`; slot `1` (`exe+0x7b29220` `ReadInput`, `0x134` B block) is hooked by `mjolnir_flycam.c`. | traced, live |
| 33 | `+0x108` | `0x7ba1810` | `[launcher + 0xd8] + 0x28` | — | **Input & Control Settings / Bindings** — queried by `0x45edf0` (`slot 1 +0x08` for 21 gamepad + 30 KB/M bindings) and `0x1ed0d0`/`0x1ed320` (`player_invert_look_y`/`x` → `slot 3 +0x18` / `slot 4 +0x20`). See [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md). | traced |
| 34 | `+0x110` | `0x7ba17d0` | `launcher + 0xb8` | — | **Unpopulated / Reserved** — zeroed in `FBlamEngineLauncher` ctor (`exe+0x7b373e0`), never written in `Initialize` (`exe+0x7b20a70`), and has zero callers in `HaloSimulation_tag_release.dll`. | traced |
| 35 | `+0x118` | `0x7ba17e0` | `launcher + 0x100` | — | **Scenario / Location / Sound-Environment Notifier** — `0x1fd7a0` (`slot 0`), `0x1e35ef` (`slot 2`), `0x211830` (`slot 3`), `0x211a50` (`slot 4`), `0x19b10` (`slot 5`). See [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md). | traced |
| 36 | `+0x120` | `0x7ba1830` | `launcher + 0x110` | `exe+0xc10e7d8` (8 no-ops) | **Tag-Group & String-ID Namespace Registry** — called during `Primary[2]` (`0x7360` → `0x3b740`/`0x3bac0`) and `0x20d5d0`; no-op in shipping. | traced |
| 37 | `+0x128` | `0x7ba1840` | `launcher + 0x120` | `exe+0xc163720` (13 slots, IoStore) or `exe+0xc162248` (14 slots, loose) | **`ITagIoHandler`** — 30+ call sites across 19 functions (`0x40ebd0..0x410bc0`); opens, seeks, sizes, and reads packaged Blam tags from UE5 IoStore (or loose files when `-PakFile` is absent at `exe+0x7b2160f`). See [Level loading and tag runtime](engine_level_and_tags.md). | traced |
| 38 | `+0x130` | `0x7ba1850` | `launcher + 0x30` | `exe+0xc10fa18` (6 slots) | **Object Type Registry** — populated at startup by `0x3b820` with Blam object fourCCs. | traced |
| 39 | `+0x138` | `0x7ba1860` | `launcher + 0x140` | `exe+0xc15bc58` (4 slots) | **Frame Timing / Tick Pacing** — `0x1abe20`, `0x1ac6b0`; `[+0x0a]` also holds the shutdown stop flag set by `exe+0x7b24160`. | traced |
| 40 | `+0x140` | `0x7ba1870` | `exe+0x7b7dfc0() + 0x38` | — | **Map GUID / Scenario Path Registry** — `dll+0x101f0`, `0x32345e..0x323fc6` (resolves `DT_Scenarios` map GUIDs to scenario paths). | traced |
| 41 | `+0x148` | `0x7ba1890` | `launcher + 0x180` | `exe+0xc11b4b0` (15 slots, ctor `exe+0x7b32060`) | **PlayFab / Online Session & Network Transport** — 15 slots (`+0x00..+0x70`, `exe+0x7adbac0..0x7adc7a0`) including `IsPlayFabTransportActive` (`slot 12`) and `FHaloId(%016llX)` (`slot 5`); called by `0xf4b0`, `0x1c230`, `0x205cc0`, `0x4baf10`, `0x4d10c0..0x4d17d0`, `0x529520`. | traced |
| 42 | `+0x150` | `0x7ba1930` | `launcher + 0x190` | `exe+0xc14fbf8` (ctor `exe+0x7adc890`) | **Network Peer / Channel Address Resolver** — `0x4c2d80`. | traced |
| 43 | `+0x158` | `0x7ba1940` | `launcher + 0x130` | `exe+0xc14c340` (4 slots) | **Saved Film / Theater I/O (`/Script/BlamSavedFilm`)** — `0x214320`, `0x214960`, `0x4d7570` (`%s.film`); slots `1..=3` broadcast `OnSavedFilmOpenedForReadDelegate`, `OnSavedFilmOpenedForWriteDelegate`, and `OnSavedFilmClosedDelegate`. See [Saved Film and Theater engine](engine_theater.md). | traced |
| 44 | `+0x160` | `0x7ba1950` | `launcher + 0x150` | `exe+0xc14da00` (11 slots) | **Post-Tick / Telemetry Sync** — called at `0x1af4a6` after snapshot commit. | traced |
| 45 | `+0x168` | `0x7ba1960` | `launcher + 0x160` | `exe+0xc14f6d8` (64 slots, `UObject`-derived) | **Match / PGCR Telemetry & Match-End** — `slot 0` (`exe+0x7ba1a50`) consumes `0x1f7d8` B PGCR report from `dll+0x10420` (`3,115` B code); `slot 1` (`exe+0x7ba3480`) logs match completion ID from `dll+0x55df50`; slots `3..=63` are `UObject` virtuals. | traced |
| 46 | `+0x170` | `0x7ba1970` | `launcher + 0x170` | `exe+0xb138df8` | **Thread Profiler / Unreal Insights Namer** — called by `0x110a0` for 12 Blam threads (`0x7b17a0`). | traced |

### Per-frame synchronization loop (`dll+0x1af6e0` → `dll+0x1af290`)

On every 60 Hz tick inside `main_loop` (`dll+0x1af6e0`), the simulation worker
executes the following cross-engine sequence **[traced]**:

```text
1. Host[0] AcquireSimulationLock()
2. Embedded[0] (dll+0xe670): drain all queued UE5 -> Blam SLIST commands
3. Advance Blam simulation tick (physics, AI, Megalo/Sandbox, networking)
4. Publish snapshot (dll+0x1af290):
     host = get_active_host_for_sync()       // checks Host[16] IsSyncActive()
     if host != null:
       buf = host->Host[29]->BeginWrite()    // double-buffered state root
       write_frame_snapshot(host, buf):      // dll+0x00ce50
         read_input(host->Host[32], Host[22])       // 0x1a870
         publish_globals_and_render(buf)            // 0x11950
         publish_objects_and_units(buf)             // 0x11d20 (13.7 KB)
         publish_weapons_and_fx_state(buf)          // 0x1bf50
         publish_camera_and_hud(host->Host[31])     // 0x1abd0
         publish_local_players(host->Host[21])      // 0x00cebc..0x00d093
       host->Host[29]->EndWrite(buf)
       host->Host[23]->FlushEffects()               // 0x1af3b7
       publish_world_bsp_lighting(host->Host[26])   // 0x1af3d6 -> 0x19f90/0x1a2e0
       host->Host[44]->PostTick()                   // 0x1af4a6
       publish_match_state(host->Host[45])          // 0x1af4b9 -> 0x10420
5. Host[2] ReleaseSimulationLock()
6. Pace to next tick via Host[39] (0x1abe20 / 0x1ac6b0) and Host[1] (0x1af990)
```

## What a writer or hook must get right

1. **Preserve the two-argument `CreateBlamEngineShell` contract and `0x5a0` B
   32-byte-aligned layout** **[traced]**. Any wrapper DLL or hook intercepting
   shell creation must forward both `IBlamEngineHost*` and `outShell` and keep
   the Embedded Command Queue reachable at `shell + 0x140`.
2. **Always run simulation mutations on the simulation worker thread** **[traced, live]**.
   Because UE5's game thread and Blam's worker thread (`0x9e60`) run
   concurrently and synchronize through `Host[0]`/`Host[2]`, mods that call
   Blam functions directly must hook `Embedded[0]` (`0xe670`) or enqueue
   Category `3` subtype `2` (`0xe510`) commands rather than calling into Blam
   from the UE5 game thread.
3. **Category `3` subtype `2` vs subtype `1` for console commands** **[traced]**.
   Subtype `1` silently drops commands unless a map is loaded; subtype `2`
   executes HaloScript/console commands unconditionally (including at the
   frontend).
4. **Patch `dll+0xef18` when running non-Campaign modes** **[traced, live]**.
   Command `0/7` (`0xeeef`) ignores the UE5 quit request whenever
   `game_options.mode != 1`, causing `exe+0x7b1d8e0` to spin forever waiting
   for `Host[3]` (`[launcher + 0x1a8] == 2`).
5. **Account for the `Host[24]` closed-handle quirk** **[traced, live]**.
   UE5's virtualized game filesystem (`Host[24]`, `exe+0xc11b558`) resolves file
   size by open handle rather than path, unlike Blam's Win32 fallback. Calling
   size queries after closing a file handle fails under UE5 (the exact root
   cause of the `.mglo` loader bug fixed by `mjolnir_map_registry.dll`).

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/bridge/`:

- `rvas.rs`: verified CU4 RVAs for both `HaloSimulation_tag_release.dll` and
  `HaloCampaignEvolved.exe` (`CreateBlamEngineShell`, vtables, host slots,
  command handlers, snapshot writers, launcher offsets).
- `shell.rs`: `#[repr(C)]` `BlamEngineStartupOptions` (16 B), `RunMode`,
  Primary Shell (`0..=8`), Embedded Queue (`0..=8`), and `RuntimeInstance`
  slot catalogs, plus the 12-entry `ThreadProfilerSlot` table.
- `commands.rs`: strongly typed `CommandCategory` (`0..=4`), all 17
  `LifecycleCommand` (`0x00..=0x10`) variants, `UserCommand`, `ConsoleCommand`,
  `TheaterCommand`, and queue payload layouts (`LoadMapPayload` `0x170` B,
  `ViewportResizePayload` `8` B, `TheaterPayload`).
- `host.rs`: complete 47-slot `HostSlot` catalog (`0..=46`) with EXE RVAs,
  `FBlamEngineLauncher` field offsets, sub-interface vtables (`Host[30]`
  `0xc14e600`, `Host[41]` `0xc11b4b0`, `Host[42]` `0xc14fbf8`), `TagIoSlot`
  (`0..=12`, IoStore) + `LOOSE_TAG_IO_SLOTS` (`0..=13`, loose files),
  `UePlayerSettingsBlock` (`0x94` B), and `HOST35_SLOTS` (`0..=5`).
- `match_state.rs`: complete `Host[45]` (`exe+0xc14f6d8`) active slot table
  (`slot_0` `exe+0x7ba1a50`, `slot_1` `exe+0x7ba3480`), `MatchStateSnapshot`
  modeling the `0x1f7d8`-byte PGCR telemetry report (`MatchModeName`,
  `MatchDifficultyName`, `MatchEndReasonName`, `MatchNetworkKind`, 56-bit
  skull mask, 20 player stats, 84 damage sources, 38×8 AI carnage), and
  round-trip wire codec.
- `transport.rs`: all 15 traced slots of `Host[41]` PlayFab
  `IBlamOnlineSessionTransport` (`exe+0xc11b4b0`), `format_halo_id`
  (`"FHaloId(%016llX)"`), `swap_ipv4_u32`, and clean-room `OnlineTransportShim`
  trait + `LanTransportShim`.

Verify all layouts, slot tables, and cross-module RVA invariants with:

```powershell
cargo test -p blam-sim
```

## Open questions

None remaining for the CU4 `HaloSimulation_tag_release.dll` ↔ `HaloCampaignEvolved.exe` ABI surface; all previous open items (`Host[29]`/`BlamSynchronization` tick dispatch, `Host[34]`, `Host[41]` 15-slot PlayFab vtable, and `Host[45]` `0x1f7d8` B PGCR payload) are settled **[traced]** below and in [World state, datum tables, and UE5 actor sync](engine_world_sync.md).

## History

- **2026-12-12**: Settled all open questions on both sides of the CU4 ABI **[traced]**:
  - **`Host[45]` (`exe+0xc14f6d8`)**: traced `exe+0x7ba1a50` (`slot_0`,
    consuming the `0x1f7d8`-byte match/PGCR stats struct built by `dll+0x10420`
    — `3,115` B is the machine-code size of `0x10420`, not the struct size)
    and `exe+0x7ba3480` (`slot_1`, receiving `u64` match ID from `dll+0x55df50`);
    slots `3..=63` are inherited UE5 `UObject` virtuals **[traced]**.
  - **`Host[41]` (`exe+0x7b32060`, `exe+0xc11b4b0`)**: traced all 15 virtual
    slots (`+0x00..+0x70`, `exe+0x7adbac0..0x7adc7a0`) including
    `IsPlayFabTransportActive` (`slot 12`) and `FHaloId(%016llX)` formatting
    (`slot 5`), plus `Host[42]` (`exe+0xc14fbf8`) **[traced]**.
  - **`Host[34]` (`launcher + 0xb8`)**: confirmed `FBlamEngineLauncher` ctor
    (`exe+0x7b373e0`) zeroes `+0xb8` and `Initialize` (entry `exe+0x7b20a70`,
    shell-init `exe+0x7b20bf6`) never writes it — permanently `NULL` in shipping CU4 **[traced]**.
  - **`Host[29]` (`launcher + 0x50`) & `BlamSynchronization`**: traced
    `FBlamSyncDuringPhysicsTickFunction::ExecuteTick` (`exe+0x7b25450`) reading
    `launcher + 0x50` double-buffer flag (`+0x1309`) & TLS slot (`+0x1314`)
    into `exe+0x7a0bfe0` (`Host[23]`) and `exe+0x7a10340` (`2048`-bit datum
    array / `FBlamSynchronizationObjectCreationQueue`). Confirmed no dedicated
    `MonitorEditor` / `EditorGizmo` / `CursorImpact` UE5 actor classes exist
    **[traced]**.
  - Added `crates/blam-sim/src/bridge/match_state.rs`, `transport.rs`, and
    command payload models in `commands.rs`.
- **2026-12-05**: Corrected `Host[33]` (`+0x108`) from controller rumble to
  **Input & Control Settings / Bindings** (verified via `0x45edf0` and
  `0x1ed0d0`/`0x1ed320`), settled `Host[21]` (`0x50`-byte observer/FOV
  snapshot), documented two-level `Host[20]` Wwise dispatch and `Host[23]`
  (15 called slots of 16), and cross-linked
  [Audio (Wwise), visual effects, and rumble](engine_audio_effects.md) and
  [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md).
- **2026-12-05**: Corrected Category `4` subtype `2` (`0x214d50`) from camera
  mode to keyframe tick seek (`0x38a2e0` → `0x13d4420`), added all 20 `Host[38]`
  registrations, and cross-linked [World state, datum tables, and UE5 actor sync](engine_world_sync.md)
  and [Saved Film and Theater engine](engine_theater.md).
- **2026-12-05**: Full CU4 static trace of both `HaloSimulation_tag_release.dll`
  and `HaloCampaignEvolved.exe`; settled all open questions from
  [halosimulation_tag_release.md](halosimulation_tag_release.md) (startup
  options struct, `Primary[5]` `GetConsoleCommandList`, `Primary[7]`
  compiled-out callback registrar, all 47 `IBlamEngineHost` slots, all 23
  `FBlamEngineLauncher` sub-interfaces, all 17 Category-0 commands, and the
  double-buffered snapshot pipeline) and added `crates/blam-sim/src/bridge/`.
