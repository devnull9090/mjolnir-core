# Multiplayer: sessions, life-cycle, matchmaking and host migration

Part of the [engine reference](engine_reference.md). This page documents the
multiplayer session layer inside `HaloSimulation_tag_release.dll`: how the
simulation initializes its network stack, manages session state and membership,
replicates all 37 session parameters, drives the 9-state life-cycle machine,
validates match starts and per-mode player caps, handles matchmaking and Custom
Games Browser (CGB) flags, executes host migration and Join-In-Progress (JIP),
and bridges to the Unreal Engine 5 / PlayFab shell. For wire transport,
channels, simulation views, drop reasons, and the 30 entity / 71 event
replication tables, see [Replication and transport](engine_replication.md) and
[Network drops](engine_network_drops.md).

| | |
|---|---|
| Subsystem | Network session manager, `c_network_session`, `c_network_session_membership`, `c_network_session_parameters`, `c_life_cycle_state_manager`, `g_network_configuration`, and the UE5 shell network bridge |
| Tag data | `simulation_globals_block` (`s_simulation_globals_definition`), `simulation_runtime_block` (`s_simulation_runtime_globals_definition`), and per-engine `game_engine_simulation_dependency_flags` (`sandbox`, `megalo`, `campaign`, `survival`) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/multiplayer/` (`rvas.rs`, `session.rs`, `parameters.rs`, `lifecycle.rs`), `native/lobby/mjolnir_lobby.c` |
| Tools | `cargo test -p blam-sim`, `fireteam.log` |
| Status | Full CU4 static trace of session state machine, membership layout, all 37 session parameters, all 9 life-cycle handlers, matchmaking/CGB audit, all 22 game-start errors, per-mode player caps, simulation-protocol selection, and host migration; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Inside `HaloSimulation_tag_release.dll`, multiplayer is built on an
MCC-derived Reach networking stack that separates **session coordination**
from **in-match simulation** **[traced]**. Two `c_network_session` instances
(`squad` and `group`, `0x5b9e8` bytes each) track up to **17 peers** and
**16 players**, synchronize **37 typed session parameters** from host to
clients, and run a **12-state session machine** that includes full host
handoff, election, and speculative migration **[traced]**. Above the sessions
sits a **9-state life-cycle manager** (`none`, `pre-game`, `start-game`,
`in-game`, `end-game-write-stats`, `leaving`, `joining`, `host_disconnected`,
`between-game`) **[traced]**. Bungie's legacy client-side hopper matchmaking
life-cycle states are absent in CU4; matchmaking and Custom Games Browser
coordination are owned externally by the UE5 / PlayFab shell and passed into
the simulation through dedicated session parameters and the shell callback
interface **[traced]**. Crucially, **all four shipped game engines** — Sandbox
(Forge), Custom (Megalo), Campaign, and Survival (Firefight) — select the
**Distributed (`2`)** simulation protocol in CU4 rather than Reach's legacy
lockstep Synchronous (`1`) protocol **[traced]**.

## The tag data

Multiplayer runtime rules are mostly code-driven (`g_network_configuration`),
but the simulation reads three tag structures for replication defaults and
per-engine dependencies **[traced]**:

- `simulation_globals_block` (`s_simulation_globals_definition`) — default
  interpolation profiles per object class (`vehicle`, `biped`, `crate`,
  `creature`, `projectile`, `item`, `ragdoll`, `object`).
- `simulation_runtime_block` (`s_simulation_runtime_globals_definition`) —
  per-engine simulation dependency bitmasks (`sandbox`, `megalo`, `campaign`,
  `survival`) using `game_engine_simulation_dependency_flags`.
- Game variant (`0xfc08` bytes max inside session parameter `19`) and map
  variant (`0x29488` bytes buffer inside session parameter `20`) — determine
  the active game engine (`1` Sandbox, `2` Megalo/Custom, `3` Campaign, `4`
  Survival), maximum team count, and map compatibility checks during
  pre-game validation **[traced]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` |
| Game build | CU4 (`config/hce-build.lock.json`) |
| Size | 14,668,560 bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` |
| Image base | `0x180000000` (all addresses below are RVAs) |

### Code map

| RVA | Role | Label |
|---|---|---|
| `0x4c3423`–`0x4c5d50` | `network_initialize`: registers all 48 messages (`0xc00` B), initializes 34 (`0x22`) channels (`0x1808` B each), registers all 37 session parameter codecs (`0xb90` B), initializes both `c_network_session` instances (`0x5b9e8` B stride), and registers all 9 life-cycle handlers into `c_life_cycle_state_manager` (`0xca3428`). | traced |
| `0x4f21e0` / `0x4f4200` | `network_configuration_initialize`: populates `g_network_configuration` (`0x12525e0..0x1254000`), including bandwidth caps (`1536` / `4096` kbps), per-mode caps (`0x1252a64 = 4` net co-op, `0x1252a68 = 8` Forge), and world inactivity thresholds (`0x1252bdc = 0.25`, `0x1252bd8 = 150000` ms). | traced |
| `0x4baf10` | `c_network_session::initialize(session, index)`: binds observer, session manager, UE5 platform session interface (`[0x2c40028]+0x10` slot `+0x148`), membership (`+0x30`), and parameters (`+0x40f0`). | traced |
| `0x4bc900` | `c_network_session::idle`: 12-state session update loop (jump table `0x4bd7a4` for active states `1..10`). | traced |
| `0x00df10` / `0x00df70` | `c_network_session::is_host()` (states `6..=9`) and `is_client()` helpers. | traced |
| `0x4b7bc0` | `c_network_session::is_established()` (jump table `0x4b7c34`: states `4..=10` return true). | traced |
| `0x516a50` | `c_network_session_membership::initialize`: clears up to 17 peer slots (`0x128` B each) and 16 player slots (`0xb0` B each, 4 local users per peer). | traced |
| `0x51b640` | `c_network_session_parameters::initialize`: binds all 37 parameter objects, offsets, and change-request policies inside the `0x57228`-byte parameter block. | traced |
| `0x5594b0` | `c_life_cycle_state_manager::update`: copies `matchmaking-messaging` on clients, commits pending state changes via `0x5597e0`, and ticks the active handler. | traced |
| `0x559770` | `c_life_cycle_state_manager::request_state_change(mgr, state, entry_data_size)`: queues every life-cycle transition (10 call sites across the handlers). | traced |
| `0x55a2a0`–`0x55b206` | `c_life_cycle_state_handler_pre_game::get_game_start_status`: evaluates all 22 game-start error codes (`1..=22`, strings at `0x8c0d18`) and enforces all per-mode player caps. | traced |
| `0x4c1f20` | Sets the `game-variant` and `simulation-protocol` session parameters; queries `g_game_engines[type]->vtable[+0x318]()`. | traced |
| `0x047d60` | `vtable[+0x318]` shared by all four game engines (`Sandbox`, `Custom/Megalo`, `Campaign`, `Survival`): `mov eax, 2; ret` (always selects Distributed). | traced |
| `0x52bb70` / `0x52c760` / `0x52cd60` / `0x52d010` | Speculative migration, `host_handoff`, `host_reestablish`, and `election` state-machine handlers. | traced |
| `0x00e670` | UE5 shell ↔ simulation lock-free command queue drain run on simulation ticks. | traced |

### Global network layout and `g_network_configuration`

`network_initialize` (`0x4c3423`–`0x4c5d50`) builds the entire networking stack
in one linear pass **[traced]**:

1. Allocates and fills the **48-entry message type table** (`[0x2c3cec0]`,
   stride `0x40`, total `0xc00` bytes).
2. Initializes **34 (`0x22`) `c_network_channel` slots** (`0x1808` bytes each,
   via `0x5215d0`) inside the network observer at `0x174fa40 + 0x60` (`0x174faa0`)
   — enough for 17 peers across both sessions.
3. Initializes two bandwidth/rate trackers (`0x1782bb0` and `0x2c54500`).
4. Registers all **37 session parameter wire codecs** (`[0x2c3ce98]`, stride
   `0x50`, total `0xb90` bytes).
5. Initializes **two `c_network_session` objects** (`[0x2c3cea0]` + `0` and
   `+ 0x5b9e8`) via `0x4baf10` — session `0` (`squad`) and session `1`
   (`group`).
6. Initializes `c_life_cycle_state_manager` (`0xca3428`) and registers all **9
   life-cycle state handler singletons** (`0xca34d0..0xca3768`) into
   `manager + 0x08 .. +0x48`.

In `tag_release` builds, every `net_*` and `saved_film_*` entry in the
HaloScript console globals table (`0x9a17b0..0x9a3f70` — including
`net_maximum_player_count`, `net_maximum_machine_count`,
`net_bandwidth_per_channel`, `net_rate_server`, `net_rate_client`,
`net_distributed_always`, `net_distributed_never`, and `net_never_timeout`)
has its variable pointer compiled out to `NULL` **[traced]**. Runtime limits
instead live in `g_network_configuration` (`0x12525e0..0x1254000`), populated
at startup by `0x4f21e0` and `0x4f4200` **[traced]**:

| Address | Offset from `0x12525e0` | Type | CU4 Default | Role | Label |
|---|---|---|---|---|---|
| `0x12525e0` | `+0x0000` | `u32` | `1536` (`0x600`) | Default bandwidth estimate in kbps (`<< 10` = 1,572,864 bps in `0x527d60`) | traced |
| `0x12525e4` | `+0x0004` | `u32` | `4096` (`0x1000`) | Maximum bandwidth ceiling in kbps | traced |
| `0x1252a64` | `+0x0484` | `u32` | `4` | `max_network_coop_players` (checked at `0x55aafe` for `too many for net coop`) | traced |
| `0x1252a68` | `+0x0488` | `u32` | `8` | `max_forge_players` (checked at `0x55aa17` for `too many players in forge`, and in `in-game` at `0x55c835` / `0x55df0a`) | traced |
| `0x1252bcc` | `+0x05ec` | `u32` | `45000` | Simulation stall / join timer (45 s) | traced |
| `0x1252bd0` | `+0x05f0` | `u32` | `30000` | Simulation join timeout (30 s) | traced |
| `0x1252bd4` | `+0x05f4` | `u32` | `135000` | Inactivity warning window (135 s) | traced |
| `0x1252bd8` | `+0x05f8` | `u32` | `150000` | World inactivity boot threshold (150 s; checked at `0x4faeed` before calling `0x546ef0`) | traced |
| `0x1252bdc` | `+0x05fc` | `f32` | `0.25` | World inactivity fraction threshold (checked at `0x4fae95`: `inactive / total >= 0.25`) | traced |
| `0x1252be0` | `+0x0600` | `f32` | `0.50` | Secondary inactivity / quorum ratio | traced |
| `0x1252bf0` | `+0x0610` | `u32` | `180000` | Extended simulation inactivity limit (180 s) | traced |

### `c_network_session`: 12-state machine and membership layout

Each `c_network_session` (`0x5b9e8` bytes = 375,272 bytes) holds **[traced]**:

| Offset | Size | Member |
|---|---|---|
| `+0x0020` | `4` | `session_index` (`0` = squad, `1` = group) |
| `+0x0024` | `4` | `session_class` (`1` = online/squad by default) |
| `+0x0028` | `4` | `session_type` (`0` = none, `1` = local/offline, `2` = system link / online) |
| `+0x0030` | `0x40b0` | `c_network_session_membership` (active + transmitted snapshots; `+0x3e04` = local peer index, `+0x40` = host peer index, `+0x58` = peer count, `+0x5c` = 17-bit peer valid mask, `+0x60` = `m_peers[17]` × `0x128` B, `+0x1408` = player count, `+0x140c` = 16-bit player valid mask, `+0x1410` = `m_players[16]` × `0xb0` B) |
| `+0x40e8` | `8` | Platform session interface pointer obtained from UE5 shell `[0x2c40028]+0x10` vtable `+0x148` |
| `+0x40f0` | `0x57228` | `c_network_session_parameters` (37 parameter objects + pointer table at `+0x57238..+0x57358`) |
| `+0x5b318` | `8` | Self pointer; `+0x5b320` = observer pointer |
| `+0x5b460` | `4` | `m_local_state` (`e_network_session_state`, values `0..=11`) |
| `+0x5b848` | `4` | Managed session index into platform managed-session table (`0x1254420`, stride `0x488`) |

Inside `c_network_session_membership`, each peer (`0x128` bytes, up to **17
peers** indexed `0..16`, `0x1ffff` mask) stores its map-load status (`+0x10c`
relative to session peer entry), connectivity bitmask across all 17 peers
(`+0x150`), player count (`+0x110` in peer = `+0x170` relative to session), and
four local split-screen player indices (`+0x114..+0x123`). Each player (`0xb0`
bytes, up to **16 players** indexed `0..15`, `0xffff` mask) stores its owning
`peer_index` (`+0x0c`), `peer_user_index` (`+0x10`, `0..=3`), and team index
(`+0x88` in player = `+0x14b8` from session) **[traced]**.

`m_local_state` (`+0x5b460`) has **12 states (`0..=11`)**, verified from
`c_network_session::idle` (`0x4bc900`, jump table `0x4bd7a4`), `is_established`
(`0x4b7bc0`, jump table `0x4b7c34`), `is_host` (`0x00df10`), and `0x52bbfe`
**[traced]**:

| ID | State | Established (`0x4b7bc0`) | Host (`0x00df10`) | Idle handler (`0x4bd7a4`) | Role |
|---|---|---|---|---|---|
| `0` | `none` | no | no | early exit (`0x4bc913`) | Inactive session |
| `1` | `peer_creating` | no | no | `0x4bc9e0` (`0x5293d0`) | Waiting for platform managed-session creation |
| `2` | `peer_joining` | no | no | `0x52c310` | Sending `join-request` and waiting for `membership-update` |
| `3` | `peer_join_abort` | no | no | `0x4bcacf` | Aborting an in-flight join (`join-abort`) |
| `4` | `peer_established` | **yes** | no | `0x4bfa70` | Connected client; monitors host channel and managed-session changes |
| `5` | `peer_leaving` | **yes** | no | `0x52c5c0` | Sending `leave-session`, awaiting `leave-acknowledge` |
| `6` | `host_established` | **yes** | **yes** | `0x4bcec5` | Active host processing joins, membership, and parameter updates |
| `7` | `host_disband` | **yes** | **yes** | `0x4bcbd3` | Broadcasting `session-disband` and tearing down membership/parameters |
| `8` | `host_handoff` | **yes** | **yes** | `0x52c760` | Transferring host authority to chosen successor (`host-handoff` / `peer-handoff`) |
| `9` | `host_reestablish` | **yes** | **yes** | `0x52cd60` | Re-establishing host session after migration (`host-reestablish`) |
| `10` | `election` | **yes** | no | `0x52d010` | Running host-migration election (`election` / `election-refuse`) |
| `11` | `dead` | no | no | cleared (`0x52bbfe`) | Terminal failure state before reset to `none` |

### All 37 session parameters (`0..=36`)

Registered on the wire at `0x4c4912..0x4c56f1` (`[0x2c3ce98]`, stride `0x50`)
and bound inside each session at `0x51b640` (`session + 0x40f0`). Access policy
flags at parameter `+0x18` / `+0x1c` govern whether only the host (`host`),
party leader (`leader`), or any peer (`peer`) may send a `parameters-request`
(message `31`) **[traced]**:

| ID | Internal / Wire Name | Param Offset | Upd Size | Req Size | Update Enc / Dec | Access | Purpose |
|---|---|---|---|---|---|---|---|
| `0` | `session-size` | `+0x00000` | 8 | 8 | `0x5268a0` / `0x526950` | host (reset on migrate) | Active max player/machine limits |
| `1` | `life-cycle` | `+0x00098` | 8 | 8 | `0x526a80` / `0x526b30` | host | Authoritative life-cycle state (`0..8`) + sequence |
| `2` | `privacy-mode` | `+0x00130` | 4 | 4 | `0x525f50` / `0x526070` | leader | Open / friends / invite / closed privacy mode |
| `3` | `ui-game-mode` | `+0x001c0` | 4 | 4 | `0x4c1470` / `0x4c14b0` | leader | Lobby mode (`1` Campaign, `2` Theater, `3` MP, `4` Forge, `5` Menu, `6` Survival) |
| `4` | `start-mode` | `+0x021c0` | 4 | 4 | `0x525be0` / `0x525c20` | leader | Launch mode (normal / restart / quick start) |
| `5` | `end-game` | `+0x558a8` | 1 | 1 | `0x525e40` / `0x525e70` | leader | Host end-game trigger flag |
| `6` | `map` | `+0x00250` | 152 | 152 | `0x524fd0` / `0x525070` | leader | Selected scenario campaign ID, map ID, and map path/hash |
| `7` | `initial-participants` | `+0x00408` | 2936 | 2936 | `0x525190` / `0x525430` | host | 17-peer mask + 16-player initial roster snapshot (`0xb0` B each) |
| `8` | `game-instance` | `+0x01b80` | 8 | 8 | `0x5259e0` / `0x5259f0` | leader | 64-bit unique match instance identifier |
| `9` | `random-seed` | `+0x01c18` | 4 | 4 | `0x525a30` / `0x525a70` | host | Deterministic match RNG seed |
| `10` | `language` | `+0x01ca8` | 4 | 4 | `0x525ac0` / `0x525b00` | host | Session localization language enum |
| `11` | `determinism-version` | `+0x01d38` | 4 | 4 | `0x525b50` / `0x525b90` | host | Simulation determinism compatibility version |
| `12` | `simulation-protocol` | `+0x01dc8` | 4 | 4 | `0x525be0` / `0x525c20` | leader | `0` Local, `1` Synchronous, `2` Distributed (always `2` online in CU4) |
| `13` | `campaign-difficulty` | `+0x01e58` | 4 | 4 | `0x4c1470` / `0x525c70` | leader | Campaign / Survival difficulty (`0..3`) |
| `14` | `active-skulls` | `+0x01ee8` | 8 | 8 | `0x525cd0` / `0x525d10` | leader | Primary + secondary skull bitmasks |
| `15` | `campaign-metagame-scoring` | `+0x01f80` | 4 | 4 | `0x525be0` / `0x525d60` | leader | Campaign scoring mode (off / team / FFA) |
| `16` | `campaign-insertion_point` | `+0x02010` | 2 | 2 | `0x525db0` / `0x525df0` | leader | Rally / insertion point index |
| `17` | `is-custom-games-browser` | `+0x020a0` | 1 | 1 | `0x525e40` / `0x525e70` | leader | MCC Custom Games Browser session flag (`0x4c2b00`) |
| `18` | `custom-games-browser-minimum-desired-player-count` (`minimum-desired-player-count`) | `+0x02130` | 1 | 1 | `0x525ec0` / `0x525f00` | leader | CGB minimum desired players (`0x4c2c20`) |
| `19` | `game-variant` | `+0x02250` | 536 | 536 | `0x56e350` / `0x56e520` | leader | Chunked `c_game_variant` transfer (`0xfc08` B buffer, req `0x56e620`/`0x56e630`) |
| `20` | `map-variant` | `+0x2bb58` | 536 | 536 | `0x56e350` / `0x56e520` | leader | Chunked `c_map_variant` transfer (`0x29488` B buffer, req `0x56e620`/`0x56e630`) |
| `21` | `saved-film` | `+0x54fe0` | 548 | 548 | `0x56e640` / `0x56e930` | leader | Chunked Theater saved-film header/metadata |
| `22` | `game-start-status` | `+0x554b0` | 12 | 12 | `0x5249a0` / `0x524ad0` | host | Start state + error code (`0..22`) + offending player mask + map load % |
| `23` | `countdown-timer` | `+0x55550` | 24 | 24 | `0x524e10` / `0x524f30` | peer | Pre-game countdown state and delayed-start timer |
| `24` | `requested-remote-join-data` | `+0x55608` | 64 | 64 | `0x526460` / `0x5266c0` | leader | Pending remote session join ticket (`0x4f0680`) |
| `25` | `remote-join-data` | `+0x55710` | 64 | 64 | `0x526460` / `0x5266c0` | host | Approved remote join handoff data (`0x4f0680`) |
| `26` | `matchmaking-host-selected` (`host-selected`) | `+0x55818` | 1 | 1 | `0x525e40` / `0x525e70` | host | External matchmaking host-selected flag (read in `pre-game`/`start-game`) |
| `27` | `matchmaking-messaging` | `+0x55a58` | 12 | 12 | `0x526cc0` / `0x526db0` | host | External matchmaking status payload (copied into `c_life_cycle_state_manager+0x9c` in `0x5594b0`) |
| `28` | `synchronous-out-of-sync` | `+0x559c8` | 2 | 2 | `0x5260f0` / `0x526180` | peer | Lockstep desync notification (`0x4da250`, `0x4f8fa0`) |
| `29` | `request-campaign-quit` | `+0x55af8` | 8 | 8 | `0x5261e0` / `0x5262a0` | peer | Co-op campaign quit request (`0x4c2cb0`) |
| `30` | `synchronous-halt-state` | `+0x55b90` | 76 | 76 | `0x526300` / `0x5263e0` | host | Synchronous lockstep stall/halt state (`0x4fccb0`) |
| `31` | `speculative_migration` (`speculative-migration`) | `+0x55cb0` | 8 | 8 | `0x526c90` / `0x526ca0` | host | Pre-selected backup host peer for fast migration (`0x52bb70`, `0x52c760`) |
| `32` | `scoreboard_quality` (`scoreboard-quality`) | `+0x55d48` | 64 | 64 | `0x528820` / `0x528910` | host | Per-player connection quality bars (16 players) |
| `33` | `map-variant-fileshare` | `+0x55e50` | 1032 | 1032 | `0x5326a0` / `0x532700` | leader | Fileshare metadata for custom map variant |
| `34` | `game-variant-fileshare` | `+0x566e8` | 1032 | 1032 | `0x5326a0` / `0x532700` | leader | Fileshare metadata for custom game variant |
| `35` | `restart-game` | `+0x55938` | 1 | 1 | `0x525e40` / `0x525e70` | leader | Match restart trigger flag |
| `36` | `network_quality` | `+0x56f80` | 272 | 20 | `0x528450` / `0x528600` | peer (2/2) | Per-peer latency/loss quality reports (req `0x528740`/`0x5287b0`, 20 B) |

### The 9-state life-cycle machine (`c_life_cycle_state_manager`)

`c_life_cycle_state_manager` (`0xca3428`) stores **exactly 9 state handlers**
(`m_handlers[0..=8]` at `+0x08..+0x48`), each with a 6-slot vtable:
`+0x00 update()`, `+0x08 update_transitions()`, `+0x10 enter()`, `+0x18 exit()`,
`+0x20 get_state_string()`, `+0x28 dispose()` (`0x6130` noop) **[traced]**:

| ID | State | Singleton | Vtable | `update` | `transitions` | `enter` | `exit` | Outgoing transitions (`0x559770`) |
|---|---|---|---|---|---|---|---|---|
| `0` | `none` | `0xca34d0` | `0x8be1d0` | `0x559a10` | `0x006970` | `0x559ad0` | `0x006130` | `-> 1 (pre-game)` |
| `1` | `pre-game` | `0xca3518` | `0x8be200` | `0x559b40` | `0x55a010` | `0x55a1d0` | `0x55a250` | `-> 2 (start-game)`, `-> 8 (between-game)` |
| `2` | `start-game` | `0xca3570` | `0x8be320` | `0x55b2c0` | `0x55c5d0` | `0x55c680` | `0x006130` | `-> 3 (in-game)` |
| `3` | `in-game` | `0xca35c0` | `0x8be350` | `0x55c730` | `0x55dde0` | `0x55dec0` | `0x55df50` | `-> 4 (end-game-write-stats)` |
| `4` | `end-game-write-stats` | `0xca3678` | `0x8be2f0` | `0x55f610` | `0x55fad0` | `0x55fb80` | `0x55fbf0` | `-> 1 (pre-game)` |
| `5` | `leaving` | `0xca36c8` | `0x8be260` | `0x55fc50` | `0x55fd00` | `0x55fd70` | `0x55fbf0` | `-> 0 (none)` |
| `6` | `joining` | `0xca3718` | `0x8be290` | `0x55fdf0` | `0x55ffc0` | `0x560020` | `0x006130` | `-> 1 (pre-game)` |
| `7` | `host_disconnected` | `0xca3768` | `0x8be230` | `0x006130` | `0x006970` | `0x006130` | `0x006130` | External reset / leave only |
| `8` | `between-game` | `0xca3628` | `0x8be2c0` | `0x55f140` | `0x55f360` | `0x55f470` | `0x55f520` | `-> 2 (start-game)`, `-> 4 (end-game-write-stats)` |

### Matchmaking, Custom Games Browser, Theater and `simulation-protocol` audit

Tracing every string, vtable, and session parameter reference settles what
shipped inside CU4's simulation DLL **[traced]**:

1. **Legacy Reach hopper matchmaking was removed.** There are zero life-cycle
   handlers for `matchmaking_start`, `matchmaking_find_match`,
   `matchmaking_assemble_match`, `matchmaking_arbitration`,
   `matchmaking_prepare_map`, or map voting/veto, and zero code xrefs to
   `prop_hopper_id` (`0x82a2f0`) or `game_matchmaking_flags_definition`
   (`0x895138`) **[traced]**. This matches MCC's architecture where an external
   service (here PlayFab Multiplayer / UE5 `UBlamOnlineSessionSubsystem`)
   handles lobby discovery and matchmaking.
2. **MCC external matchmaking and CGB hooks remain live.** Four parameters —
   `17` (`is-custom-games-browser`), `18`
   (`custom-games-browser-minimum-desired-player-count`), `26`
   (`matchmaking-host-selected`), and `27` (`matchmaking-messaging`) — plus
   `24`/`25` (`remote-join-data`) are still actively wired into `c_network_session`
   and `c_life_cycle_state_manager` (`0x4c2b00`, `0x4c2c20`, `0x4f0680`,
   `0x5594b0`, `0x559b40`, `0x55b2c0`) **[traced]**.
3. **All four game engines run Distributed (`2`) in CU4.** When a game variant
   is selected on a networked session (`0x4c1f20`), the simulation calls
   `g_game_engines[engine_type]->vtable[+0x318]()` to choose
   `simulation-protocol` (`0` Local, `1` Synchronous, `2` Distributed):

   ```text
   // 0x4c1f81..0x4c1fb7 [traced]
   if session.session_type == LOCAL || game_variant == NULL:
       protocol = 0   // Local
   else if game_variant.engine_type in 1..=4:
       protocol = g_game_engines[engine_type]->vtable[+0x318]()
   else:
       protocol = 2   // Distributed
   ```

   Inspecting `g_game_engines` (`0xbd5210`):
   - `1` **Sandbox / Forge** (`0xbd52d0`, vtable `0x85d740`) → `+0x318 = 0x047d60` → **`2` (Distributed)**
   - `2` **Custom / Megalo** (`0xc7a7b8`, vtable `0x85dae8`) → `+0x318 = 0x047d60` → **`2` (Distributed)**
   - `3` **Campaign** (`0x9cbdc0`, vtable `0x855b48`) → `+0x318 = 0x047d60` → **`2` (Distributed)**
   - `4` **Survival / Firefight** (`0x9b1f78`, vtable `0x845388`) → `+0x318 = 0x047d60` → **`2` (Distributed)**

   Unlike Xbox 360 / MCC Halo: Reach — where Campaign and Firefight ran
   lockstep Synchronous (`1`) — CU4 runs **every networked mode on the
   Distributed client/host replication architecture** **[traced]**. That
   eliminates co-op lockstep input latency and allows mid-game Join-In-Progress
   in Campaign and Survival too. The synchronous protocol messages (`35..39`)
   and synchronous view types (`1`, `2`) remain compiled in only for
   Theater / Saved Film playback and legacy paths **[traced]**.
4. **Theater / Saved Films:** `saved-film` (parameter `21`), `saved_film_*`
   commands, `insert_saved_film_marker` (event `70`), and Theater pre-game
   validation checks remain in the simulation DLL, with Theater hard-capped at
   **1 player** (`0x55a55b`) **[traced]**.

### All 22 game-start errors and per-mode player caps (`0x55a2a0`)

`c_life_cycle_state_handler_pre_game::get_game_start_status` (`0x55a2a0`–`0x55b206`)
produces a 1-based error code `1..=22` (`0` = no error) indexed into the
22-entry string pointer table at `0x8c0d18` (loaded via `[image_base + err*8 + 0x8c0d10]`
at `0x55b102`) **[traced]**:

| Code | String (`0x8c0d18[code-1]`) | Condition / Cap in `0x55a2a0` | Label |
|---|---|---|---|
| `1` | `no map selected` | `map` parameter missing or map ID invalid (`0x55b027`) | traced |
| `2` | `no game selected` | `game-variant` missing or mismatched with `ui-game-mode` (`0x55afba`) | traced |
| `3` | `map load failure` | Any peer reported map load status `1` (failed) (`0x55ad60`) | traced |
| `4` | `map load precaching` | Any peer still loading map (`0x55ad6f`, min % across peers) | traced |
| `5` | `invalid film selected` | Theater film header invalid or failed `0x45b160` (`0x55a817`) | traced |
| `6` | `no film selected` | Theater mode with null/empty `saved-film` (`0x55a821`) | traced |
| `7` | `too many teams` | Distinct active player teams `> variant.max_teams` (default 16) (`0x55aa02`) | traced |
| `8` | `all observers` | No active non-observer players | inferred |
| `9` | `too many for local coop` | Any peer has `> 4` local players (`peer+0x170 > 4`, `0x55a69a` / `0x55aa7a`) | traced |
| `10` | `too many for net coop` | Campaign (`ui-game-mode == 1`) `m_player_count > [0x1252a64]` (**4**) (`0x55aafe`) | traced |
| `11` | `incompatible for net coop` | Network co-op compatibility check `0x4f12c0` / `0x5178b0` failed (`0x55ab44`) | traced |
| `12` | `multiplayer split screen` | Split-screen disallowed in current online lobby | inferred |
| `13` | `no live in live lobby` | Live-required lobby contains non-Live profile | inferred |
| `14` | `theater too many players` | Theater (`ui-game-mode == 2`) `m_player_count > 1` (`0x55a55b`) | traced |
| `15` | `theater must have hard drive` | Peer lacks storage required for Theater film | inferred |
| `16` | `theater leader must be host` | Theater session leader peer != host peer (`0x55a608`) | traced |
| `17` | `theater all not compatible` | Peer film compatibility version range excludes film version (`0x55a809`) | traced |
| `18` | `too many players in forge` | Forge (`ui-game-mode == 4`) `m_player_count > [0x1252a68]` (**8**) (`0x55aa17`) | traced |
| `19` | `user content not permitted` | User-generated content restricted on a participant | inferred |
| `20` | `controller not attached` | Active local player has detached controller | inferred |
| `21` | `survival too any players` | Survival (`ui-game-mode == 6`) `m_player_count > 8` (`0x55ab16`) | traced |
| `22` | `map and game incompatible` | Map variant / scenario incompatible with game variant (`0x55b11f`, `0x55b12b`) | traced |

Summary of CU4 simulation player ceilings **[traced]**:

| Mode (`ui-game-mode`) | Simulation Cap | Where Enforced |
|---|---|---|
| Custom Games / Multiplayer (`3`) | **16** | `c_network_session_membership` 16-player array (`0x516a50`) and simulation `players` table (`16 × 0x4b0`) |
| Forge / Sandbox (`4`) | **8** | `g_network_configuration[0x1252a68]` (`0x55aa17`, `0x55c835`, `0x55df0a`) |
| Survival / Firefight (`6`) | **8** | Literal `cmp r11d, 8` at `0x55ab16` |
| Campaign Co-op (`1`) | **4** | `g_network_configuration[0x1252a64]` (`0x55aafe`) and local split-screen `cmp 4` (`0x55aa7a`) |
| Theater (`2`) | **1** | Literal `cmp [r14+0x1408], 1` at `0x55a55b` |

### Join-In-Progress (JIP), host migration and UE5 shell bridge

- **Join-In-Progress:** Because all four engines run Distributed (`2`), a
  client joining a match in `in-game (3)` establishes a `distributed_to_remote_authority`
  view (`type 3`) while the host creates a `distributed_to_remote_client` view
  (`type 4`), climbs modes `1 -> 2 -> 3 -> 4 -> 5` via `view-establishment`
  (message `33`) and `player-acknowledge` (message `34`), and receives baseline
  creation state for all replicated entities (`0..29`) **[traced, live]**.
- **Host Migration:** The full Reach migration stack is compiled in:
  `speculative-migration` (param `31`) continuously designates a backup host;
  graceful transfer moves the host through `host_handoff (8)` (`0x52c760`) and
  `host_reestablish (9)` (`0x52cd60`) using messages `12..18`; ungraceful host
  loss triggers client channel close reason `17` (`0x4c0970`), view kill reason
  `12` (`authority_changed`, `0x547d5e`), and `election (10)` (`0x52d010`)
  using messages `19..20` **[traced]**. However, PlayFab lobbies are created
  with owner migration disabled (`docs/fireteam_join_and_cap.md`), so in live
  PlayFab sessions host departure typically tears down the match rather than
  completing an election **[live, inferred]**.
- **UE5 Shell ↔ Simulation Network Bridge:** The simulation communicates with
  the UE5 host executable through `[0x2c40028]+0x10` (shell interface vtable
  slots `+0x78`, `+0xb8`, `+0x148` session platform hooks, `+0x150`, `+0x158`,
  `+0x168`) and drains lock-free shell command queues every tick in `0x00e670`
  **[traced]**.

## What a writer must get right

1. **Never exceed 16 players or 17 peers.** The membership bitmasks (`0xffff`
   players, `0x1ffff` peers) and the 16-slot `players` data array (`0x4b0` B
   stride) are hard structural ceilings across `c_network_session_membership`
   and `c_simulation_world`.
2. **Respect per-mode caps unless patched in `g_network_configuration`.**
   Raising PlayFab / Unreal `MaxPlayers` to 16 unlocks Custom Games, but
   Campaign co-op still checks `[0x1252a64] = 4` (`0x55aafe`), Forge checks
   `[0x1252a68] = 8` (`0x55aa17`), and Survival checks literal `8`
   (`0x55ab16`).
3. **Do not try to set `net_*` console globals in `tag_release`.** Every
   `net_*` entry in `0x9a3d60..0x9a3f70` has `ptr = NULL`; tune live values in
   `g_network_configuration` (`0x12525e0..0x1254000`) instead.
4. **Match `ui-game-mode` to `game-variant.engine_type`.** `0x55af8c..0x55afba`
   rejects mismatched pairs with error `2` (`no game selected`): `1` Campaign
   expects engine `3`, `3` MP expects engine `2`, `4` Forge expects engine `1`,
   and `6` Survival expects engine `4`.

## Our implementation and how to run it

`crates/blam-sim/src/multiplayer/` provides a clean-room, build-pinned Rust
model of CU4's multiplayer layer:

- `rvas.rs` — all verified CU4 RVAs for initialization, sessions, life-cycle
  vtables, `g_network_configuration`, and validation routines.
- `session.rs` — `SessionState` (`0..=11`), `UiGameMode`, `SimulationProtocol`,
  `GameStartError` (`1..=22`), `NetworkConfigDefaults`, and `validate_game_start`.
- `parameters.rs` — complete 37-entry `SESSION_PARAMETERS` catalog (`0..=36`).
- `lifecycle.rs` — `LifeCycleState` (`0..=8`) and `LifeCycleStateMachine`
  enforcing the exact traced transition graph.

Run the unit tests with:

```powershell
cargo test -p blam-sim
```

## Open questions

| Question | Why it matters | How to settle it |
|---|---|---|
| **Can Forge support > 8 players if `g_network_configuration[0x1252a68]` is raised to 16? [settled]** | `g_network_configuration` (`0x1252a68`) is read by `0x55aa17` (`0x55c730`/`0x55dec0` check `+0x1252a5f`/`+0x1252a66`); every core Forge/Sandbox structure (`sandbox-engine-globals` flag `45` = `16 × 8` B held-object slots + 16-bit masks in `44`/`46`, `players` TLS `16 × 0x4b0` B, `sandbox` TLS `0x2b4` B, 651 entries `0x32eee0`) already allocates 16 slots **[traced]**. | Scaling past 8 players hits no 8-player Forge array cap; the only active scaling bounds are 4 local split-screen cameras (`0..4`) and the `0.25` inactivity threshold (`4` inactive machines out of 16) **[traced]**. |
| Can live host migration succeed if PlayFab lobby owner migration is enabled? | The simulation's full `host_handoff` / `election` / `speculative-migration` code (`0x52c760`, `0x52d010`) and entity promotion vtable slots (`slot 18`) are intact in CU4. **[traced]** | Enable PlayFab lobby owner migration on a 3-machine test and disconnect the host mid-match while logging `c_network_session.m_local_state` and `fireteam.log`. **[inferred]** |
| What exact commands does the UE5 shell enqueue into `0x00e670`'s lock-free queues (`+0x420` / `+0x430`)? | Maps the remaining UE5 → simulation control surface for lobby mods. **[traced]** | Trace all `case` branches inside `0x00e767..0x00f444`. **[traced]** |

## History

- **2026-12-12:** Settled the Forge >8-player capacity audit (`0x1252a68`,
  `0x55aa17`, `+0x1252a5f`/`+0x1252a66`, 16-slot Forge/player tables, `0.25`
  inactivity threshold, 4 local camera slots) **[traced]**.
- **2026-12-05:** Initial CU4 reference article written from full static trace
  of `HaloSimulation_tag_release.dll` (`0x4c3423..0x4c5d50`, `0x4f21e0`,
  `0x4f4200`, `0x4bc900`, `0x516a50`, `0x51b640`, `0x5594b0..0x560020`,
  `0x4c1f20`), settling the CU4 matchmaking status, per-engine Distributed
  protocol discovery, and per-mode player caps (`0x1252a64 = 4`,
  `0x1252a68 = 8`, Survival `8`, Theater `1`, MP `16`). Modeled in
  `crates/blam-sim/src/multiplayer/` **[traced]**.
