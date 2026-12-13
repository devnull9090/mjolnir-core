# Replication and transport: messages, channels, views, entities and events

Part of the [engine reference](engine_reference.md). This page documents the
complete wire protocol and simulation replication stack inside
`HaloSimulation_tag_release.dll`: all 48 network message types, out-of-band vs
in-channel dispatch, network channels and adaptive congestion control,
simulation view types/modes/fatal errors, the distributed replication
scheduler, all 30 simulation entities, all 71 simulation events, and client
input / interpolation. For session life-cycle, matchmaking, and player caps,
see [Multiplayer](engine_multiplayer.md). For live `fireteam.log` diagnostics,
see [Network drops](engine_network_drops.md).

| | |
|---|---|
| Subsystem | Network message gateway, `c_network_channel`, adaptive congestion controller, `c_simulation_world`, `c_simulation_view`, `c_simulation_distributed_view`, `c_replication_entity_manager`, `c_replication_event_manager`, `c_replication_control_view`, and `c_game_results_replicator` |
| Tag data | `s_simulation_interpolation_definition`, `s_simulation_single_domain_interpolation_configuration`, `s_simulation_single_domain_velocity_bumps_configuration`, `simulation_globals_block`, `simulation_runtime_block` |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/replication/` (`rvas.rs`, `messages.rs`, `drops.rs`, `entities.rs`, `events.rs`, `engine.rs`, `motion.rs`, `biped_codec.rs`, `vehicle_codec.rs`, `game_engine_codec.rs`), `native/lobby/mjolnir_lobby.c` |
| Tools | `cargo test -p blam-sim`, `fireteam.log` |
| Status | Full CU4 static trace of all 48 messages, both dispatchers, all channel close reasons (`0..18`), all 5 congestion states, all 5 view types, all 6 view modes, all view kill reasons (`0..15`), all 30 entity vtables, and all 71 event vtables; clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every packet between two machines travels over PlayFab Party into either the
**out-of-band message gateway** (`0x52fa90`, handling connection handshake,
session join/leave, election, time sync, and end-game) or one of **34
reliable/ordered `c_network_channel` links** (`0x1808` bytes each, dispatched
by `0x4c7d00`) regulated by a 5-state adaptive congestion controller (`stable`,
`initial`, `fast`, `slow`, `balance`) **[traced]**. During a match,
`c_simulation_world` attaches a `c_simulation_view` to each remote peer's
channel (`type 3` on a client looking at the host; `type 4` on the host looking
at each client) **[traced, live]**. Each distributed view runs a
`c_replication_scheduler` multiplexing **three scheduler clients** —
**entities** (`0x600` = 1,536 entity slots across **30 entity types** `0..29`),
**events** (**71 event types** `0..70`), and **player control/prediction** (16
player motion + feedback slots) — alongside a **game-results replicator**
(message `40`, 49,336 bytes) **[traced]**.

## The tag data

Client-side smoothing of replicated objects is driven by
`s_simulation_interpolation_definition` blocks referenced from
`simulation_globals_block` (`0x8c0130..0x8c0400`) **[traced]**:

- Per-class default interpolation profiles exist for `vehicle`, `biped`,
  `crate`, `creature`, `projectile`, `item`, `ragdoll`, and `object`
  (`0x8c0158..0x8c0388`) **[traced]**.
- Each domain uses `s_simulation_single_domain_interpolation_configuration`
  (blend rates, warp thresholds, client ignore tolerance, coming-to-rest
  behavior) and `s_simulation_single_domain_velocity_bumps_configuration`
  (`velocity_min` in WU/deg per second, `velocity_scale` fraction of delta
  converted into a velocity bump) **[traced]**.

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
| `0x4c3423`–`0x4c457b` | Registers all 48 network message types into `[0x2c3cec0]` (stride `0x40`, `0xc00` B). | traced |
| `0x52fa90` | Out-of-band message gateway receiver (jump tables `0x531838` / `0x5317f0` for IDs `0..=43`). | traced |
| `0x5318f0` | Sends one network message `(gateway, address, msg_type, size, data)`. | traced |
| `0x4c7d00` | In-channel reliable message dispatcher (jump table `0x4cbf80` for IDs `2..=47`). | traced |
| `0x4cfe10` / `0x4cfa80` | `c_network_channel::close(channel, reason)` (16 callers) and channel idle/timeout check. | traced |
| `0x527cb0` / `0x8c2ec0` | Adaptive bandwidth / congestion controller update and 5-state name table (`stable`, `initial`, `fast`, `slow`, `balance`). | traced |
| `0x4f6820` / `0x50bd70` | `c_simulation_distributed_view` constructor and `initialize` — binds entity view (`+0x2c8`, vtable `0x8c0738`), event view (`+0x93e0`, vtable `0x8c0628`), control view (`+0x9420`, vtable `0x8c0670`), and game-results replicator (`+0xa3d8`). | traced |
| `0x50c560` / `0x50c770` / `0x50d050` | `c_simulation_view::update` (reasons `9`, `10`, `11`, `15`), `set_mode` (monotonic mode ladder `0..5` + `5->4` drop), and `kill` (reasons `6`, `7` from `view-establishment`). | traced |
| `0x4fcc20` / `0x4fae7b` / `0x546ef0` | World drop `5 -> 4` on all host→client views (`type 2` or `4`); world inactivity check (`inactive/total >= 0.25`, `< 150 s` drops `5->4`, `>= 150 s` boots via `0x546ef0`). | traced |
| `0x547be0` | Client host-change handler — tears down client→host views (`type 1` or `3`, mask `0xa`) with view kill reason `12` (`authority_changed`). | traced |
| `0x4d6a20`–`0x4d6ea0` | `simulation_type_collection_initialize`: registers all 30 entity singletons (`+0x00..+0xe8`) and all 71 event singletons (`+0x110..+0x340`). | traced |
| `0x5415d0..0x543ea0` | `c_replication_entity_manager_view` vtable (`0x8c0738`, 1,536 entity slots). | traced |
| `0x544a50..0x545d00` | `c_replication_event_manager_view` vtable (`0x8c0628`; sets fatal error `+0x11` = `+0x93f1` on alloc/decode failure at `0x544feb`). | traced |
| `0x548fb0..0x54a240` | `c_replication_control_view` vtable (`0x8c0670`; 16 × `0x4c` B player motion + 16 × `0x9c` B prediction slots). | traced |

### Complete 48-message network protocol (`0..=47`)

Registered in `[0x2c3cec0]` (`0x4c3423`–`0x4c457b`). Every message is routed
through out-of-band (`0x52fa90`), in-channel (`0x4c7d00`), both, or unused in
release (`46`, `47`) **[traced]**:

| ID | Name | Min–Max B | Enc / Dec RVA | OOB (`0x52fa90`) | Channel (`0x4c7d00`) | Role |
|---|---|---|---|---|---|---|
| `0` | `connect-request` | 16 | `0x532ff0` / `0x5330c0` | `0x52fcf8` | — | Initiate channel handshake |
| `1` | `connect-refuse` | 8 | `0x533120` / `0x5331d0` | `0x5316d9` | — | Reject channel (closes channel with reason `5`) |
| `2` | `connect-establish` | 8 | `0x533220` / `0x5332d0` | `0x531745` | `0x4cbc86` | Complete channel establishment |
| `3` | `connect-closed` | 12 | `0x533320` / `0x533410` | `0x531771` | — | Notify peer of channel close (carries peer ID, local ID, close reason) |
| `4` | `join-request` | 912 | `0x533480` / `0x533860` | `0x5303f3` | — | Request admission to host session |
| `5` | `peer-connect` | 24 | `0x533c00` / `0x533c80` | `0x530aad` | — | Connect joining peer |
| `6` | `join-abort` | 24 | `0x533cf0` / `0x533d70` | `0x530c04` | — | Cancel in-flight join |
| `7` | `join-refuse` | 12 | `0x533de0` / `0x533e60` | `0x530e1d` | — | Refuse session join with reason code |
| `8` | `leave-session` | 8 | `0x533eb0` / `0x533ec0` | `0x53167f` | `0x4c7d2a` | Peer voluntarily leaving session |
| `9` | `leave-acknowledge` | 8 | `0x533eb0` / `0x533ec0` | `0x530ed4` | — | Host acknowledgement of leave |
| `10` | `session-disband` | 8 | `0x533eb0` / `0x533f00` | `0x530f38` | `0x4c7d98` | Host disbanding session |
| `11` | `session-boot` | 10 | `0x533f40` / `0x533fc0` | `0x530f56` | `0x4c7e06` | Host booting peer from session |
| `12` | `host-handoff` | 18 | `0x534020` / `0x5340a0` | — | `0x4c7e74` | Host migration: direct new host to take over |
| `13` | `peer-handoff` | 18 | `0x534020` / `0x5340a0` | — | `0x4c7f9f` | Host migration: direct peer to reconnect to new host |
| `14` | `host-transition` | 16 | `0x534110` / `0x534150` | — | `0x4c80b3` | Host migration transition announcement |
| `15` | `host-reestablish` | 44 | `0x5341b0` / `0x534260` | `0x53110e` | `0x4c813f` | New host claiming session |
| `16` | `host-decline` | 20 | `0x5342f0` / `0x5343f0` | — | `0x4c81c2` | Candidate declining host role |
| `17` | `peer-reestablish` | 8 | `0x533eb0` / `0x533f00` | — | `0x4c825d` | Peer re-attaching after migration |
| `18` | `peer-establish` | 8 | `0x533eb0` / `0x533f00` | — | `0x4c830f` | Peer establishment confirmation |
| `19` | `election` | 228 | `0x534480` / `0x5345c0` | `0x530f74` | `0x4c8490` | Host-migration election ballot & connectivity scores |
| `20` | `election-refuse` | 24 | `0x5346a0` / `0x534770` | `0x530f92` | `0x4c84fe` | Reject election proposal |
| `21` | `time-synchronize` | 28 | `0x5349f0` / `0x534b50` | `0x530fb0` | — | Session clock synchronization (`cmp 0x534c20`) |
| `22` | `membership-update` | 8464 | `0x534c40` / `0x5359f0` | — | `0x4c856c` | Authoritative 17-peer / 16-player membership delta |
| `23` | `peer-properties` | 296 | `0x535ea0` / `0x535f40` | — | `0x4c8c18` | Peer machine status, map-load %, connectivity mask |
| `24` | `delegate-leadership` | 16 | `0x536020` / `0x536060` | — | `0x4c8d00` | Transfer party leader role |
| `25` | `boot-machine` | 18 | `0x5360c0` / `0x536140` | — | `0x4c8dba` | Leader request to boot a peer machine |
| `26` | `player-add` | 136 | `0x5361b0` / `0x5362d0` | — | `0x4c8e82` | Peer request to add local/split-screen player |
| `27` | `player-refuse` | 24 | `0x536390` / `0x536470` | — | `0x4c8ea7` | Host refusal of `player-add` |
| `28` | `player-remove` | 9 | `0x5364f0` / `0x536570` | — | `0x4c8f58` | Remove player from session membership |
| `29` | `player-properties` | 136 | `0x5365d0` / `0x536760` | — | `0x4c900c` | Player profile, team, armor/appearance (`cmp 0x536880`) |
| `30` | `parameters-update` | 6176 | `0x536930` / `0x536bf0` | — | `0x4c90fe` | Host → peers update of one or more of the 37 session parameters (`cmp 0x536f50`) |
| `31` | `parameters-request` | 6168 | `0x537010` / `0x5370f0` | — | `0x4c919d` | Peer/leader → host parameter change request (`cmp 0x5371c0`) |
| `32` | `security` | 56 | `0x534800` / `0x534940` | — | `0x4c934f` | Session security payload |
| `33` | `view-establishment` | 100 | `0x537260` / `0x537590` | — | `0x4c9578` | Simulation view mode/ID handshake (`0..5`) |
| `34` | `player-acknowledge` | 136 | `0x5376f0` / `0x5377b0` | — | `0x4c982d` | Peer acknowledgement of active player bitmask (mismatch kills view with reason `8`) |
| `35` | `synchronous-update` | 43872 | `0x5379a0` / `0x537ab0` | — | `0x4c99a2` | Lockstep simulation tick frame (`cmp 0x537bd0`, `disp 0x537f50`) |
| `36` | `synchronous-playback-control` | 12 | `0x537f90` / `0x5380c0` | — | `0x4c9a18` | Saved-film / Theater playback transport (speed, seek, pause) |
| `37` | `synchronous-actions` | 720 | `0x538150` / `0x538270` | — | `0x4c9b57` | Lockstep client input actions (`cmp 0x5383c0`) |
| `38` | `synchronous-acknowledge` | 4 | `0x538450` / `0x538490` | — | `0x4c9b79` | Lockstep tick acknowledgement |
| `39` | `synchronous-join-catchup` | 32 | `0x5384e0` / `0x538690` | — | `0x4c9bc1` | Lockstep join catch-up (`cmp 0x538790`, `disp 0x538820`) |
| `40` | `game-results` | 49336 | `0x538880` / `0x5388d0` | — | `0x4c9cba` | Incremental & final match statistics (`cmp 0x538980`) |
| `41` | `update-queue-element` | 4–65536 | `0x537840` / `0x5378a0` | — | `0x4cbc9a` | Variable-length simulation update queue block |
| `42` | `game-state-save` | 4 | `0x537920` / `0x537960` | — | `0x4cbbb8` | Co-op / simulation checkpoint save trigger |
| `43` | `end-game` | 8 | `0x533eb0` / `0x533ec0` | `0x53169d` | — | Out-of-band end-game signal |
| `44` | `update-queue-element` (stub) | 0 | `0x006130` / `0x067550` | — | `0x4cbc62` | Flags `0x2` (zero-size queue marker/flush) |
| `45` | `incident-payload` | 716 | `0x538990` / `0x538b00` | — | `0x4cba50` | Medal / telemetry incident payload |
| `46` | `test` | 8 | `0x538bc0` / `0x538c70` | — | — | Debug/test message (ignored in release) |
| `47` | `test_force_host_machine_name` | 65 | `0x538cc0` / `0x538d70` | — | — | Debug host override (ignored in release) |

### Channels, congestion control and close reasons (`0..=18`)

The network observer (`0x174fa40`) owns **34 (`0x22`) channels** at `0x174faa0`
(stride `0x1808`, initialized by `0x5215d0`). Channel state lives at `+0x10cc`
(`5` = connected) and close reason at `+0x10d0` **[traced]**. An adaptive
congestion controller (`0x527cb0`, string table `0x8c2ec0`) switches among five
states — **`0` `stable`**, **`1` `initial`**, **`2` `fast`**, **`3` `slow`**,
**`4` `balance`** — bounded by `g_network_configuration` (`1536` kbps default,
`4096` kbps max) **[traced]**.

All 16 callers of `c_network_channel::close` (`0x4cfe10`) map every active
close reason in CU4 **[traced]**:

| Reason | Meaning | Where Set (CU4 RVA) |
|---|---|---|
| `0` | Normal teardown / release | `0x522b2e`, `0x523847`, `0x5220a7`, `0x5221a2`, `0x522777`, `0x522a22` |
| `3` | Local shutdown / channel dispose | `0x4c6155`, `0x4c6178` (`network_dispose` `0x4c5d60`), `0x4cff16` |
| `4` | Connect timeout | `0x4d0c40` (host retries every ~3 s) |
| `5` | Connect refused by peer | `0x53172d` (`connect-refuse` handler in `0x52fa90`) |
| `6` | Connect re-initiated | Suppresses `connect-closed` inside `0x4cfe10` itself |
| `7` | Setup / establish timeout | `0x4cfb05` (idle check `0x4cfa80`) |
| `9` | Peer unreachable | `0x4cfdd7` (unreachable flag `+0x1250`) |
| `10` | Peer closed channel (`connect-closed`) | `0x5317a2` (`connect-closed` handler in `0x52fa90`) |
| `11`, `12` | Underlying connection lost / timed out | `0x4cfba6` (reason read from connection `+0x680`) |
| `13` | Observer addresses / QoS probes exhausted | `0x521bcc` (all 3 observer address slots invalid) |
| `14` | Observer owner released channel | `0x4cc21c`, `0x4c5f48`, `0x52190f`, `0x5230a5` |
| `15` | Observer reset during connecting state | `0x522203` (observer state `3` in `0x5220f0`) |
| `16` | Observer inactivity timeout | `0x4cc331` (`0x4cc0a0`: exceeded `[cfg+0xa4..+0xb0]` with no owner) |
| `17` | Client closing old host channel on host loss / migration | `0x4c0a07` (`0x4c0970`: client sees host disconnect or migration trigger) |
| `18` | Peer closing old host channel on managed-session change | `0x4bfc02` (`0x4bfa70`: `peer_established` detects managed-session flag `0x10`) |

### Simulation views: types, modes, fatal errors and world drops

`c_simulation_world` keeps up to 16 `c_simulation_view*` pointers at
`world + 0x88`. Each view stores its **type** at `+0x04`, **fatal kill reason**
at `+0x3c`, **mode** at `+0x40`, **establishment ID** at `+0x44`, **last closed
ID** at `+0x48`, **rejected ID** at `+0x4c`, **channel** at `+0x58`, and its
**`c_simulation_distributed_view*`** at `+0x10` **[traced]**.

**All 5 view types (`view + 0x04`)** **[traced]**:

| Type | Name | Protocol | Direction |
|---|---|---|---|
| `0` | `none` | — | Inactive |
| `1` | `synchronous_to_remote_authority` | Synchronous (`1`) | Client → Host |
| `2` | `synchronous_to_remote_client` | Synchronous (`1`) | Host → Client |
| `3` | `distributed_to_remote_authority` | Distributed (`2`) | Client → Host |
| `4` | `distributed_to_remote_client` | Distributed (`2`) | Host → Client |

**All 6 view modes (`view + 0x40`) and `0x50c770` transition rules** **[traced]**:

`0` `none` (dead) · `1` `unestablished` · `2` `connected` · `3` `joining` ·
`4` `joined` (receiving baseline state) · `5` `established` (in-game).

- Transitions to `0` or `1` require `id == -1`.
- Transition to `2` requires `id >= 0 && id != rejected_id (+0x4c)`.
- World stall recovery allows `5 -> 4` with the same valid `id`.
- Every other transition (`2->3`, `3->4`, `4->5`) must keep the same `id`
  (`!= rejected_id`) and advance strictly by `+1`; any illegal transition kills
  the view with reason **`7`** **[traced]**.

**`c_simulation_distributed_view` (`view + 0x10`) subobjects & all view kill reasons (`view + 0x3c`)** **[traced]**:

`0x50bd70` wires three `c_replication_scheduler_client` objects plus the
game-results replicator into each distributed view:

- `+0x02c8` (`vtable 0x8c0738`, scheduler slot `1`): `c_replication_entity_manager_view` — tracks **`0x600` (1,536)** entity slots (`0x18` B each at `+0x308`), fatal flag at **`+0x2da`** (**reason `9`**).
- `+0x93e0` (`vtable 0x8c0628`, scheduler slot `0`): `c_replication_event_manager_view` — event packet tracker (sets fatal flag at `+0x11` = **`+0x93f1`** on heap exhaustion at `0x544feb`, **reason `10`**).
- `+0x9420` (`vtable 0x8c0670`, scheduler slot `2`): `c_replication_control_view` — **16** player motion slots (`0x4c` B each at `+0x94a8`) + **16** prediction/feedback slots (`0x9c` B each at `+0x9968`).
- `+0xa3d8`: `c_game_results_replicator` — sends `game-results` (msg `40`), fatal flag at **`+0xa3e0`** (**reason `11`**).

Exhaustive enumeration of all 20 callers of `0x50c770` and all 5 callers of
`0x50d050` proves that **only 9 non-zero kill reasons exist in CU4** (reasons
`2`, `3`, `4`, `5`, `13`, `14` have zero writers) **[traced]**:

| Reason | Name | Where Set (CU4 RVA) |
|---|---|---|
| `0` | `none` | Normal teardown (`0x50c28c`) |
| `1` | `channel_closed` | `0x4dc2b7` (channel close callback) |
| `6` | `peer_dropped_view` | `0x4c96ac`, `0x4c979f` (`view-establishment` with mode 0 or mismatched establishment) |
| `7` | `invalid_establishment` | `0x4c967b`, `0x4c96ef`, `0x4c980e`, `0x4f796a`, `0x4fc057`, `0x4fc0b1`, `0x4fc210`, `0x4fc291`, `0x50c802` |
| `8` | `player_acknowledge_mismatch` | `0x4c9989` (remote ack bitmask missing an active player) |
| `9` | `entity_replication_fatal_error` | `0x50c598` (`dv + 0x2da != 0`, `c_replication_entity_manager_view`) |
| `10` | `event_replication_fatal_error` | `0x50c5ba` (`dv + 0x93f1 != 0`, `c_replication_event_manager_view`, set at `0x544feb`) |
| `11` | `game_results_replication_fatal_error` | `0x50c5dc` (`dv + 0xa3e0 != 0`, `c_game_results_replicator`) |
| `12` | `authority_changed` | `0x547d5e` (`0x547be0`: client tears down type `1`/`3` view when host changes) |
| `15` | `synchronous_catchup_failed` | `0x50c755` (`0x50c715`: synchronous view `1`/`2` in mode `4` failed `0x50dbc0`) |

**World drop `5 -> 4` (`0x4fcc20`)** drops every host→client view (`type 2` or
`4`) from `established (5)` back to `joined (4)` from exactly four call sites
**[traced]**: round/game reset (`0x20cab6`), checkpoint/map reset (`0x2ad84a`),
simulation world reset (`0x4d970c`), and the **inactivity check** (`0x4faf07`):

```text
// 0x4fae7b..0x4faf0c [traced]
inactive_fraction = (float)inactive_machines / (float)total_machines
if inactive_fraction - 0.25f > -0.0001f:   // >= 25% of machines inactive (0x1252bdc = 0.25)
    elapsed_ms = world.inactive_ms + (now - world.active_start_time)
    if elapsed_ms >= 150_000:              // 0x1252bd8 = 150,000 ms (2.5 min)
        boot_inactive_machines(world, inactive_mask)   // 0x546ef0 -> 0x4bf6f0
    else:
        drop_world_to_joining(world)                   // 0x4fcc20 (5 -> 4)
```

In a 5–7 player lobby, **2 inactive machines = 28.6% >= 25%**, which crosses
`0x1252bdc` immediately **[traced]**.

### Complete 30 simulation entities (`0..=29`)

Every entity type is backed by a 27-slot `c_simulation_entity_definition`
vtable (`+0x00` `type`, `+0x08` `name`, `+0x10` `state_size`, `+0x18`
`creation_size`, `+0x20` `dirty_flag_count`, `+0x28` `initial_mask`, `+0x30`
`required_for_view_activation`, `+0x38` `is_object`, `+0x40` `build_creation`,
`+0x48` `build_baseline`, `+0x50` `creation_min_bits`, `+0x58` `creation_encode`,
`+0x60` `creation_decode`, `+0x68` `state_encode`, `+0x70` `state_decode`,
`+0x78` `create_internal`, `+0x80` `build_update`, `+0x88` `delete_internal`,
`+0x90` `promote_to_authority`, `+0x98/+0xa0` debug noops, `+0xa8`
`apply_update_or_demote`, `+0xb0` `calculate_priority`, `+0xb8..+0xd0` deletion
lifecycle) **[traced]**. Entities `0..=17` are non-object/global entities
(`slot 7 = 0x01e700` false); entities `18..=29` are world objects (`slot 7 = 0x067550`
true) **[traced]**:

| ID | Name | Kind | Vtable | State B | Create B | Dirty Flags | State Enc / Dec | Promote (`slot 18`) |
|---|---|---|---|---|---|---|---|---|
| `0` | `sandbox-engine-globals` | global | `0x8c2f00` | 692 | 0 | 48 | `0x56ec10` / `0x56f300` | `0x56eb20` |
| `1` | `custom-engine-globals` | global | `0x8c2ff0` | 552 | 0 | 44 | `0x56f520` / `0x56fbc0` | `0x56f4d0` |
| `2` | `survival-engine-globals` | global | `0x8c30e0` | 320 | 0 | 41 | `0x56ffb0` / `0x5702b0` | — |
| `3` | `campaign-engine-globals` | global | `0x8c31d0` | 168 | 0 | 39 | `0x570510` / `0x570670` | — |
| `4` | `game-engine-player` | global | `0x8c3b10` | 352 | 2 | 32 | `0x570de0` / `0x573100` | `0x570ce0` |
| `5` | `game-engine-megalo-team` | global | `0x8c3c00` | 116 | 1 | 3 | `0x576980` / `0x576e70` | `0x576820` |
| `6` | `game-engine-statborg` | global | `0x8c3cf0` | 8 | 4 | 4 | `0x577680` / `0x5778b0` | — |
| `7` | `breakable-surface-group` | global | `0x8c3f08` | 8 | 4 | 1 | `0x5781a0` / `0x578330` | — |
| `8` | `map-variant` | global | `0x8c3fe0` | 1680 | 4 | 63 | `0x5797f0` / `0x579ee0` | — |
| `9` | `game-ai` | global | `0x8c40c0` | 584 | 0 | 49 | `0x57b770` / `0x57c030` | — |
| `10` | `debug-globals` | global | `0x8c4b68` | 324 | 0 | 33 | `0x584bc0` / `0x5855b0` | — |
| `11` | `game-campaign-metagame` | global | `0x8c41e0` | 192 | 0 | 32 | `0x57d260` / `0x57d420` | `0x57caa0` |
| `12` | `game-chud-scripting-global` | global | `0x8c4360` | 216 | 0 | 23 | `0x57e4c0` / `0x57f3c0` | — |
| `13` | `game-chud-scripting-player` | global | `0x8c4460` | 448 | 4 | 16 | `0x580620` / `0x580b80` | `0x57fc10` |
| `14` | `game-cinematic` | global | `0x8c4548` | 28 | 0 | 4 | `0x581300` / `0x581890` | — |
| `15` | `user-interface-objective-globals` | global | `0x8c4648` | 168 | 0 | 22 | `0x582400` / `0x582b10` | — |
| `16` | `sound-scripted-loop` | global | `0x8c47b8` | 4 | 16 | 1 | `0x583520` / `0x5836f0` | `0x583310` |
| `17` | `device-group` | global | `0x8c4a80` | 8 | 8 | 2 | `0x5845c0` / `0x584910` | — |
| `18` | `mover` | object | `0x8be038` | 1056 | 20 | 23 | `0x54e140` / `0x54e150` | `0x54de30` |
| `19` | `unit` | object | `0x8bdf18` | 1240 | 20 | 27 | `0x54c0d0` / `0x54c0e0` | `0x54bd80` |
| `20` | `biped` | object | `0x8bddf8` | 1592 | 104 | 64 | `0x4e6b70` / `0x4e8e10` | `0x4e68d0` |
| `21` | `creature` | object | `0x8c4c40` | 1104 | 20 | 24 | `0x5868e0` / `0x586ad0` | `0x54de30` |
| `22` | `item` | object | `0x8c2a18` | 1040 | 20 | 22 | `0x5870d0` / `0x5870e0` | `0x54de30` |
| `23` | `generic` | object | `0x8c4f18` | 1456 | 20 | 21 | `0x588020` / `0x5883f0` | `0x54de30` |
| `24` | `generic-garbage` | object | `0x8c4e00` | 1456 | 20 | 21 | `0x588020` / `0x5883f0` | `0x54de30` |
| `25` | `vehicle` | object | `0x8c5138` | 1312 | 20 | 33 | `0x58a080` / `0x58b0e0` | `0x589ff0` |
| `26` | `projectile` | object | `0x8c55d8` | 1040 | 64 | 21 | `0x58c710` / `0x58c920` | `0x58c4f0` |
| `27` | `weapon` | object | `0x8c2b30` | 1052 | 36 | 23 | `0x550e40` / `0x551220` | `0x550c50` |
| `28` | `device` | object | `0x8c57c0` | 1128 | 36 | 30 | `0x590050` / `0x5916d0` | `0x58fe90` |
| `29` | `equipment` | object | `0x8c2c48` | 1060 | 20 | 27 | `0x5583c0` / `0x559020` | `0x557fc0` |

### Complete 71 simulation events (`0..=70`)

Every event type is backed by a 15-slot `c_simulation_event_definition` vtable
(`+0x00` `type`, `+0x08` `name`, `+0x10` `payload_size`, `+0x18`
`entity_ref_count`, `+0x20` `reference_delays_entity_deletion`, `+0x28`
`can_be_generated`, `+0x30` `calculate_relevance`, `+0x38` `ref_mask`, `+0x40`
`ref_property`, `+0x48` `encode`, `+0x50` `decode`, `+0x58` `dispose`, `+0x60`
`perform`, `+0x68` `source_player`, `+0x70` `spatial_entity`) **[traced]**:

| ID | Hex | Name | Vtable | Size B | Refs | Delays Del | Enc / Dec | Perform |
|---|---|---|---|---|---|---|---|---|
| `0` | `0x00` | `damage_aftermath` | `0x8c5908` | 80 | 2 | no | `0x591f70` / `0x592700` | `0x592be0` |
| `1` | `0x01` | `damage_section_response` | `0x8c5980` | 16 | 1 | **yes** | `0x592f70` / `0x593090` | `0x593110` |
| `2` | `0x02` | `breakable_surface_break` | `0x8c3e18` | 40 | 0 | no | `0x577aa0` / `0x577bc0` | `0x577c80` |
| `3` | `0x03` | `breakable_surface_damage_aoe` | `0x8c3e90` | 20 | 0 | no | `0x577e00` / `0x577ed0` | `0x577fa0` |
| `4` | `0x04` | `projectile_attached` | `0x8c53f8` | 28 | 2 | no | `0x58cf10` / `0x58cf20` | `0x58cf40` |
| `5` | `0x05` | `projectile_detonate` | `0x8c5308` | 76 | 2 | **yes** | `0x58d000` / `0x58d2f0` | `0x58d6a0` |
| `6` | `0x06` | `projectile_impact_effect` | `0x8c5380` | 56 | 0 | no | `0x58da10` / `0x58dcb0` | `0x58df20` |
| `7` | `0x07` | `projectile_object_impact_effect` | `0x8c54e8` | 68 | 1 | no | `0x58e600` / `0x58e610` | `0x58e870` |
| `8` | `0x08` | `biped_board_vehicle` | `0x8bdcc8` | 4 | 2 | no | `0x4ea3b0` / `0x4ea3f0` | `0x4eaf10` |
| `9` | `0x09` | `biped_pickup` | `0x8bd980` | 12 | 1 | no | `0x4edd90` / `0x4ede20` | `0x4eded0` |
| `10` | `0x0a` | `weapon_effect` | `0x8c2998` | 16 | 0 | no | `0x556400` / `0x556470` | `0x006130` |
| `11` | `0x0b` | `weapon_empty_click` | `0x8c28a8` | 12 | 1 | no | `0x5564d0` / `0x5565b0` | `0x556740` |
| `12` | `0x0c` | `biped_melee_clang` | `0x8bd9f8` | 36 | 0 | no | `0x4ed860` / `0x4ed910` | `0x4edaf0` |
| `13` | `0x0d` | `player_account_balance_notification` | `0x8c3648` | 8 | 0 | no | `0x575310` / `0x575380` | `0x5753f0` |
| `14` | `0x0e` | `incident` | `0x8c5bc8` | 44 | 2 | no | `0x596a70` / `0x596a80` | `0x596aa0` |
| `15` | `0x0f` | `player_money_grant` | `0x8c3558` | 8 | 0 | no | `0x575210` / `0x575280` | `0x006130` |
| `16` | `0x10` | `unit_zoom` | `0x8bd548` | 4 | 1 | no | `0x4ee9b0` / `0x4ee9f0` | `0x4eea20` |
| `17` | `0x11` | `game_campaign_metagame_points_awarded` | `0x8c42b8` | 12 | 0 | no | `0x57d540` / `0x57d650` | `0x57d6b0` |
| `18` | `0x12` | `scenery_animation` | `0x8c4d88` | 12 | 1 | no | `0x588a90` / `0x588c20` | `0x588db0` |
| `19` | `0x13` | `mover_action` | `0x8c23b0` | 76 | 1 | no | `0x54f170` / `0x54f900` | `0x54fe30` |
| `20` | `0x14` | `mover_stance` | `0x8c2338` | 12 | 1 | no | `0x54ff20` / `0x550030` | `0x550090` |
| `21` | `0x15` | `unit_speech` | `0x8c2298` | 16 | 1 | no | `0x54d4b0` / `0x54d5f0` | `0x54d690` |
| `22` | `0x16` | `scripted_sound_start` | `0x8c49f8` | 16 | 1 | no | `0x583780` / `0x583810` | `0x5838b0` |
| `23` | `0x17` | `scripted_sound_start_non_positional` | `0x8c4908` | 12 | 0 | no | `0x583900` / `0x583940` | `0x5839c0` |
| `24` | `0x18` | `scripted_sound_start_unattached` | `0x8c4980` | 52 | 0 | no | `0x583a00` / `0x583a40` | `0x583ab0` |
| `25` | `0x19` | `scripted_sound_stop` | `0x8c4890` | 4 | 0 | no | `0x583b00` / `0x583b20` | `0x583c80` |
| `26` | `0x1a` | `player_control_action_test_reset` | `0x8c3828` | 2 | 0 | no | `0x575ac0` / `0x575b00` | `0x575b30` |
| `27` | `0x1b` | `player_control_scale_input` | `0x8c3918` | 12 | 0 | no | `0x575b90` / `0x575d10` | `0x575dc0` |
| `28` | `0x1c` | `player_control_lock_gaze` | `0x8c36c0` | 20 | 0 | no | `0x575e30` / `0x575f20` | `0x575fb0` |
| `29` | `0x1d` | `game_hud_banner_message` | `0x8c5a30` | 4 | 0 | no | `0x593520` / `0x593530` | `0x593550` |
| `30` | `0x1e` | `megalo_chud_message` | `0x8c0e30` | 32 | 0 | no | `0x515900` / `0x515c00` | `0x515d50` |
| `31` | `0x1f` | `authority_ignored_predicted_position` | `0x8c37b0` | 0 | 1 | no | `0x006130` / `0x067550` | `0x576030` |
| `32` | `0x20` | `game_show_scripted_training` | `0x8c5aa8` | 4 | 0 | no | `0x58b810` / `0x58b850` | `0x593560` |
| `33` | `0x21` | `biped_exit_vehicle` | `0x8bda70` | 8 | 2 | no | `0x4ea6b0` / `0x4ea750` | `0x4ea790` |
| `34` | `0x22` | `device_touch` | `0x8c5748` | 0 | 2 | **yes** | `0x006130` / `0x067550` | `0x591dc0` |
| `35` | `0x23` | `biped_debug_teleport` | `0x8bd638` | 12 | 1 | no | `0x4ee7e0` / `0x4ee800` | `0x006130` |
| `36` | `0x24` | `biped_assassinate` | `0x8bdb60` | 116 | 2 | no | `0x4ea8b0` / `0x4eaa50` | `0x4eab00` |
| `37` | `0x25` | `biped_equipment_activation` | `0x8bd4d0` | 20 | 1 | no | `0x4ee370` / `0x4ee490` | `0x4ee670` |
| `38` | `0x26` | `request_weapon_fire` | `0x8c26c8` | 944 | 1 | no | `0x5529c0` / `0x553060` | `0x553840` |
| `39` | `0x27` | `action_weapon_fire` | `0x8c25d8` | 944 | 1 | no | `0x553e30` / `0x5545c0` | `0x553840` |
| `40` | `0x28` | `weapon_reload` | `0x8c2650` | 4 | 1 | no | `0x554fb0` / `0x5550d0` | `0x5552d0` |
| `41` | `0x29` | `biped_throw_initiate` | `0x8bd818` | 8 | 1 | no | `0x4eb380` / `0x4eb470` | `0x4eb640` |
| `42` | `0x2a` | `biped_melee_initiate` | `0x8bd728` | 8 | 2 | no | `0x4ed2a0` / `0x4ed370` | `0x4ed510` |
| `43` | `0x2b` | `vehicle_trick` | `0x8c50b8` | 4 | 1 | no | `0x58b810` / `0x58b850` | `0x58b870` |
| `44` | `0x2c` | `biped_dodge` | `0x8bd5c0` | 16 | 1 | no | `0x4ee840` / `0x4ee920` | `0x4ee970` |
| `45` | `0x2d` | `weapon_pickup` | `0x8c2560` | 8 | 2 | no | `0x555e40` / `0x555f30` | `0x555fc0` |
| `46` | `0x2e` | `weapon_put_away` | `0x8c24e8` | 8 | 1 | no | `0x555990` / `0x5559d0` | `0x555ce0` |
| `47` | `0x2f` | `weapon_drop` | `0x8c2920` | 8 | 1 | no | `0x555990` / `0x5559d0` | `0x555b70` |
| `48` | `0x30` | `weapon_trade` | `0x8c2830` | 0 | 2 | no | `0x006130` / `0x067550` | `0x5569e0` |
| `49` | `0x31` | `weapon_tether_request` | `0x8c2740` | 8 | 1 | no | `0x556b20` / `0x556b90` | `0x556d20` |
| `50` | `0x32` | `weapon_power_request` | `0x8c27b8` | 12 | 1 | no | `0x556e70` / `0x556f90` | `0x557170` |
| `51` | `0x33` | `vehicle_flip` | `0x8c5040` | 0 | 2 | no | `0x006130` / `0x067550` | `0x58b690` |
| `52` | `0x34` | `biped_throw_release` | `0x8bd7a0` | 64 | 1 | no | `0x4eb8d0` / `0x4eba70` | `0x4ebd20` |
| `53` | `0x35` | `biped_melee_damage` | `0x8bd6b0` | 76 | 2 | no | `0x4ec470` / `0x4ec8b0` | `0x4ed1f0` |
| `54` | `0x36` | `biped_enter_vehicle` | `0x8bdae8` | 4 | 2 | no | `0x4ea3b0` / `0x4ea3f0` | `0x4ea410` |
| `55` | `0x37` | `biped_vehicle_evict` | `0x8bdc50` | 0 | 2 | no | `0x006130` / `0x067550` | `0x4eb1e0` |
| `56` | `0x38` | `biped_seat_switch` | `0x8bdbd8` | 0 | 1 | no | `0x006130` / `0x067550` | `0x4eb2f0` |
| `57` | `0x39` | `game_engine_request_boot_player` | `0x8c5b50` | 12 | 0 | no | `0x5966f0` / `0x596800` | `0x596850` |
| `58` | `0x3a` | `request_projectile_attach` | `0x8c5560` | 96 | 2 | no | `0x58ec10` / `0x58ec50` | `0x58ec90` |
| `59` | `0x3b` | `biped_pickup_item_request` | `0x8bd908` | 2 | 2 | no | `0x4ee080` / `0x4ee130` | `0x4ee170` |
| `60` | `0x3c` | `projectile_supercombine_request` | `0x8c5470` | 4 | 1 | no | `0x58e900` / `0x58e920` | `0x58ea80` |
| `61` | `0x3d` | `object_refresh` | `0x8c0800` | 4 | 1 | no | `0x006130` / `0x067550` | `0x50a280` |
| `62` | `0x3e` | `player_editor_request` | `0x8c3a08` | 64 | 1 | no | `0x5745f0` / `0x574600` | `0x574620` |
| `63` | `0x3f` | `player_purchase_request` | `0x8c3990` | 12 | 0 | no | `0x574f00` / `0x574f80` | `0x575000` |
| `64` | `0x40` | `player_loadout_request` | `0x8c3a80` | 8 | 0 | no | `0x5750a0` / `0x575110` | `0x575160` |
| `65` | `0x41` | `biped_laser_designation` | `0x8bd890` | 1 | 1 | no | `0x4ee2c0` / `0x4ee300` | `0x4ee320` |
| `66` | `0x42` | `player_set_respawn_target_transform` | `0x8c35d0` | 28 | 0 | no | `0x575490` / `0x5754e0` | `0x575560` |
| `67` | `0x43` | `player_set_orbiting_camera_target` | `0x8c3468` | 12 | 0 | no | `0x575640` / `0x5756b0` | `0x575730` |
| `68` | `0x44` | `player_call_for_help_request` | `0x8c34e0` | 2 | 0 | no | `0x575840` / `0x575850` | `0x006130` |
| `69` | `0x45` | `player_force_base_respawn` | `0x8c38a0` | 2 | 0 | no | `0x575840` / `0x575850` | `0x575940` |
| `70` | `0x46` | `insert_saved_film_marker` | `0x8c3738` | 36 | 0 | no | `0x5760c0` / `0x576180` | `0x576250` |

### Control-view `0x4c`-byte player motion bitstream (`0x549330` / `0x564ee0`)

`c_replication_control_view` (`0x549330` write / `0x549bc0` → `0x564ee0` read)
packs one `0x4c`-byte `s_player_motion` record per active player (`player_index`
4 bits) using CU4's MSB-first bitstream **[traced]**:

| Offset | Field | Wire bits | Quantization / validation (`0x4de6d0`, `0x5122c0`, `0x564ee0`, `0x565133..0x5651de`) |
|---|---|---|---|
| `+0x00` | `control_context` | 1 bit | `0` or `1`; must be `<= 1` |
| `+0x04` | `control_context_identifier` | optional 2 or 4 bits | Present only when `control_context == 1` (`4` bits when `game_options.mode == 3 && 0x2b5520() == 1`, else `2` bits); `0xff` when `0` |
| `+0x08..+0x0f` | `throttle.x`, `throttle.y` | 5 + 5 bits (`0x4de6d0` / `0x5122c0`) | `0` → `-1.0`, `15` → exact `0.0`, `30` → `+1.0`, `1..=29` → `(c-1)*0x3d8d3dcb + 0xbf772c23`; rejects `NaN`/`Inf` or `|v| > 1.0` |
| `+0x10`, `+0x14` | `primary_trigger`, `secondary_trigger` | 1-bit flag + optional 5 bits | `0` → `0.0`, `31` → `1.0`, `1..=30` → `((c-1) + 0.5) * 0x3d088889` (`1/30`) |
| `+0x18` | `facing_angle` | 1-bit flag + optional 12 bits | `0..=4095` → `c * 0x3ac90fdb + 0xc049034a` (`[-pi, +pi]`) |
| `+0x1c` | `motion_flags` | 1-bit flag + optional 4 or 6 bits | `6` bits in extended MP (`0x3f`), else `4` bits (`0x0f`); rejects bits `0xc0` |
| `+0x1d..+0x26` | `action_flags[4]`, `selected_item`, `weapon_slot_a/b` | 1-bit present + 4×1b + 3b (`-1..=6`) + optional 1b/2b slots | Slots `0..=3` or `0xff`; `0x5651ce` rejects `slot_a == slot_b` when `!= 0xff` |
| `+0x28..+0x4c` | `s_aim_assist_targeting_result` (`0x5651f0` / `0x5654f0`) | 1-bit present + 2b `aim_type` (`1`/`2`) + entity index + optional 5b `model_target` + 4b+4b strengths | `1..=14` → `((c-1) + 0.5) * 0x3d924925` (`1/14`) or world-space point (`0x3e2140`) |

### Inherited entity bit-schemas: `unit`, `biped`, `vehicle`, and game-engine entities

CU4 entity state encoders compose via strict parent-before-child tail calls, each
masking down the dirty bitmask and prepending section-skip bits at sorted group
boundaries **[traced]**:

1. **`unit` (`entity 19`, flags `23..=26`, `0x420..0x4d8` B, `0x54c520` / `0x54cfd0`)** **[traced]**:
   - Flag `23` (`0x17`, `0x4dd6d0`/`0x4dde40`): AI preset tag (`4b` index into `0x8bd2e0` table or `32b` raw datum), 17-bit compressed `control_flags` word, `3 × 5b` throttle axes (`encode_throttle_5bit`), optional `2 × 1b` crouch/boost flags, `3 × 19b` unit vectors (`0x3f57d0`), optional `3 × 16b` gaze world position, and `5b` trigger level.
   - Flag `24` (`0x18`, `0x512060`/`0x5120d0`): `weapon_set_selection` (`3b` `(desired_set + 1)`, `2 ×` optional `2b` weapon slots with `slot_a != slot_b` validation).
   - Flag `25` (`0x19`): sync action (`1b` active, `5b` type, `1b` is_flag + optional `jmad` tag, opt `32b` object datum, `28b` entity ref, optional `12b` log-quantized origin time, optional `11b` log-quantized duration).
   - Flag `26` (`0x1a`): animation baseline (`opt 3b` state A + `11b` state B + `12b` `[0.0, 1.0]` fraction when `state_b >= 0`).
2. **`biped` (`entity 20`, flags `27..=63`, `1592` B, `0x4e6b70` / `0x4e8e10`)** **[traced]**:
   - Delegates `0..=26` to `unit` (`0x4d8` B) and partitions `28..=63` with **6 section-skip boundaries** `[28, 33, 38, 43, 48, 52]`.
   - Flag `27`: 23-bit polar aiming direction (`12b` elevation + `11b` azimuth, validated unit norm error `< 0.001`).
   - Flags `28..=47`: 4 weapon state slots (`5` flags each: `9b` counter, `11b` rounds, `7b+1b` heat, `7b+2×1b` battery, `15b+4b+19b` firing vector).
   - Flags `48..=51`: 4 weapon inventory entries (`weap` tag, opt `6b` backpack slot, `11b` rounds, `weapon_set_selection`).
   - Flags `52..=63`: grenades (`2 × 8b >= 0`), control context (`2b` or `4b` in Survival MP), zoom (`3b` biased), 3 linked entity refs (`55..=57`), boolean (`58`), vehicle/turret mount (`59`), 7-bit action mode with variant `13`/`14`/`29`/`30` payloads (`60`), booleans/nibble/tail (`61..=63`).
3. **`vehicle` (`entity 25`, flags `27..=32`, `1312` B, `0x58a080` / `0x58b0e0`)** **[traced]**:
   - Delegates `0..=26` to `unit` (`0x4d8` B) and uses **2 section-skip boundaries** `[27, 29]`.
   - Flag `27`: 2 entity refs, optional seat/trick block (`9b` seat, `2 × 16b` `[0, 250]` speeds, `12b` `[0, 10]` turn rate), `1b` active flag; Flag `28`: tether entity ref; Flags `29..=31`: `3 × 1b`; Flag `32`: `7b` width `<= 64` + two `n`-bit seat masks.
4. **Game-engine entities (`custom` `552` B `0x56f520`, `sandbox` `692` B `0x56ec10`, `player` `352` B `0x570de0`)** **[traced]**:
   - `custom-engine-globals` extends the base engine state (`0xa0` B, flags `0..=37` at `0x593890`) with Megalo global variable groups (`38..=39`) and 4 HUD widgets (`40..=43`, section skip at `40`).
   - `sandbox-engine-globals` appends flags `44..=47` (`16b` masks in `44`/`46`, **16** per-player held-object entity refs in `45`, `1b` in `47`) — confirming full 16-player replication slots.
   - `game-engine-player` (`flags 0..=31`) uses **6 section-skip boundaries** `[0, 2, 8, 17, 24, 29]` covering player role/status, 5 trait blocks (`2..=6`), killer/target player refs (`11`, `19`), Megalo per-player variable groups (`24..=25`), HUD tokens (`26..=28`), world position/orientation (`29..=30`), and waypoint/scale (`31`).

## What a writer must get right

1. **Keep replicated entity count within `0x600` (1,536).** Every
   `c_replication_entity_manager_view` allocates a fixed 1,536-slot table
   (`0x50bfb0`, `0x4f685b`); spawning more replicated objects than available
   entity slots stalls creation or triggers view kill reason `9`.
2. **Respect entity dirty-flag widths (`1..64` bits).** `biped` uses all 64
   flags and `map-variant` uses 63 (`31 × 21` Forge entries — see
   [Forge](engine_forge.md)); setting bits above `dirty_flag_count` corrupts
   baseline encoding.
3. **Never inject client-only mutations on objects replicated from host.**
   Host state updates overwrite client state, and player-input mismatches trigger
   `authority_ignored_predicted_position` (event `31`) corrections; use the
   designated request events (e.g., `62` `player_editor_request`, `64`
   `player_loadout_request`) on clients.
4. **Account for the 25% inactivity drop threshold.** Because `0x1252bdc` is
   `0.25`, any spike that stalls 2 clients in a 5–7 player match drops all
   host→client views `5 -> 4` immediately via `0x4fcc20`.

## Our implementation and how to run it

`crates/blam-sim/src/replication/` provides a clean-room, build-pinned Rust
model of CU4's transport and replication layer:

- `rvas.rs` — verified CU4 RVAs for message dispatch, channels, views,
  congestion states, and scheduler client vtables.
- `messages.rs` — `NetworkMessageType` (`0..=47`), `NETWORK_MESSAGES` catalog,
  and `ConnectClosedMessage` bitstream codec.
- `drops.rs` — `ChannelCloseReason`, `SimulationViewType`, `SimulationViewMode`,
  `ViewKillReason`, `CongestionState`, `SimulationViewStateMachine` (`0x50c770`),
  and `evaluate_world_inactivity` (`0x4fae7b..0x4faf0c`).
- `entities.rs` — `SimulationEntityType` (`0..=29`) and `SIMULATION_ENTITIES`
  catalog.
- `events.rs` — `SimulationEventType` (`0..=70`) and `SIMULATION_EVENTS`
  catalog.
- `engine.rs` — executable MSB-first bit-packed `ReplicationPacket` codec,
  `ReplicatedEntityDelta`, `ReplicatedSimEvent` (`0x00`, `0x16..=0x18`, `0x3e`),
  and `ReplicationViewSession` driving `SimulationViewStateMachine`,
  `evaluate_world_inactivity`, and Host↔Client `SimulationWorld` synchronization.
- `motion.rs` — `c_replication_control_view` `0x4c`-byte `PlayerMotionUpdate`
  & `ControlViewMotionEnvelope` MSB-first bitstream codec with bit-exact CU4
  quantizers (`0x4de6d0` 5-bit throttle, `0x5122c0`/`0x564faa` 5-bit triggers,
  `0x564fee` 12-bit facing angle, `0x565698` 4-bit aim strengths) and
  `0x564ee0`/`0x565133..0x5651de` validation (with the optional `0x3e2140`
  world-space point and `0x9c`-byte `0x565800` feedback body modeled as
  presence flags), plus `reconcile_predicted_position` emitting event `31`
  (`AuthorityIgnoredPredictedPosition`).
- `biped_codec.rs`, `vehicle_codec.rs`, `game_engine_codec.rs` — bit-schema
  codecs for `unit` (`flags 23..=26`), `biped` (`27..=63`), `vehicle` (`27..=32`),
  `custom-engine-globals` (`38..=43`), `sandbox-engine-globals` (`44..=47`), and
  `game-engine-player` (`0..=31`) with exact section-skip framing and field validation.

Run the tests with:

```powershell
cargo test -p blam-sim
```

## Open questions

None for `unit`, `biped`, `vehicle`, `custom-engine-globals`, `sandbox-engine-globals`, or `game-engine-player` extension bit-schemas; all section boundaries and field widths are traced **[traced]**. Base `mover` (`0..=22`, `0x54e4a0`) and shared engine base (`0..=37`, `0x593890`) remain summarized via their child codecs if needed for low-level object telemetry **[traced]**.

## History

- **2026-12-12:** Settled inherited entity bit-schemas for `unit` (`0x54c520`),
  `biped` (`0x4e6b70`), `vehicle` (`0x58a080`), `custom-engine-globals` (`0x56f520`),
  `sandbox-engine-globals` (`0x56ec10`, confirming 16 per-player held-object slots),
  and `game-engine-player` (`0x570de0`) in `biped_codec.rs`, `vehicle_codec.rs`,
  and `game_engine_codec.rs` **[traced]**.

- **2026-12-05 (update 2):** Settled `c_replication_control_view`'s `0x4c`-byte
  player motion bitstream (`0x549330`, `0x549bc0`, `0x564ee0`, `0x4de6d0`,
  `0x5122c0`, `0x5654f0`) and implemented the CU4 motion quantizer/field codec
  and prediction snapback helper in `crates/blam-sim/src/replication/motion.rs`.
- **2026-12-05 (update):** Added executable MSB-first bit-packed
  `ReplicationPacket` codec and `ReplicationViewSession` Host↔Client world
  synchronizer in `crates/blam-sim/src/replication/engine.rs`.
- **2026-12-05:** Initial CU4 reference article written from full static trace
  of `HaloSimulation_tag_release.dll` (`0x4c3423..0x4c457b`, `0x52fa90`,
  `0x4c7d00`, `0x4cfe10`, `0x50bd70..0x50d050`, `0x4fae7b..0x4fcc20`,
  `0x547be0`, `0x4d6a20..0x4d6ea0`, and all 101 entity/event vtables). Modeled
  in `crates/blam-sim/src/replication/`.
