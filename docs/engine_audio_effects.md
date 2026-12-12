# Audio (Wwise), visual effects, and rumble

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` triggers Wwise audio through the two-level
`Host[20]` (`BlamAudio`) interface and replicates multiplayer impulse sounds
over simulation events `0x16..=0x18`, updates sound environments via `Host[35]`,
allocates and flushes visual effects (`effe`, `TLS+0x90`) and lights (`TLS+0x178`)
through the 15 called slots (`0, 2..=15`) of the 16-slot `Host[23]` (`BlamEffect`)
interface, and computes local controller rumble in the `0x7ac`-byte `TLS+0x278`
rumble block. It formalizes [re/client_sound_roles.md](re/client_sound_roles.md)
and pairs with [UE5-to-Blam synchronization bridge](engine_ue5_bridge.md) and
[CHUD, medals, incidents, and player profiles](engine_chud_profiles.md).

| | |
|---|---|
| Subsystem | `Host[20]` `BlamAudio` (`+0xa0`, 32 `0x00cdc0` sites: 30 inner Wwise slot calls across 17 slots + 2 pointer-caching helpers), `sound_impulse_start` (`0x2d42f0`), net sound events `0x16..=0x18`, `Host[35]` sound environments (`+0x118`, 5 slots), `Host[23]` `BlamEffect` (`+0xb8`, 15 called slots across 16-slot vtable), `effect` TLS arrays (`0x258ff5`), and `rumble` (`TLS+0x278`, `0x33c020..0x33d1ff`) |
| Tag data | `snd!` (sound), `lsnd` (looping sound), `snde` (sound environment), `effe` (effect), `ligh` (light), `rmbl` / `drdf` (damage response / rumble) |
| Simulation code | `HaloSimulation_tag_release.dll` & `HaloCampaignEvolved.exe`, CU4 (build pins below) |
| Our code | `crates/blam-sim/src/audio_fx/` (`rvas.rs`, `audio.rs`, `effects.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of the two-level `Host[20]` Wwise dispatch (32 `0x00cdc0` sites / 17 live inner slots), `sound_impulse_start` + net events `0x16..=0x18`, UE5 first-person audio role RVAs, all 15 called `Host[23]` sub-vtable slots (`0, 2..=15`, slot `1` uncalled), all 5 `Host[35]` slots, `effect`/`effect event`/`effect location`/`lights` TLS arrays, `rumble` (`TLS+0x278`), and the audio/FX/rumble HaloScript audit (84 live, 11 stubbed); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

`HaloSimulation_tag_release.dll` runs no local audio mixer or particle renderer
of its own; instead, it evaluates Blam tags (`snd!`, `lsnd`, `effe`, `ligh`,
`drdf`) and forwards events across three `IBlamEngineHost` bridges gated by
`0x00cdc0` (`Host[16]` `IsSyncActive`) **[traced]**. Audio uses a **two-level
interface**: `Host[20]` (`exe+0x7ba1720` → `[launcher+0x70]+0x20`) returns a
wrapper whose `slot_0()` hands back the active Wwise sound system, invoked
across **17 live slots (`+0x000..+0x0a0`)** for attached 3D (`+0x18`),
positional 3D (`+0x28`), 2D (`+0x30`), stop (`+0x38`), CHUD audio
(`+0x50/+0x58`), and per-tick updates (`+0x10/+0xa0`), while UE5 selects
first-person vs third-person Wwise states through
`UHaloAudioPlayerRoleProviderComponent` **[traced, live]**. Visual effects live
in three Blam data arrays (`effect` 920, `effect event` 1,800, `effect
location` 1,380) and stream across **15 called `Host[23]` slots** (`0, 2..=15`
of the 16-slot vtable, flushed each frame at `0x1af3b7`), while controller
rumble accumulates locally in a `0x7ac`-byte `TLS+0x278` block (`4 × 0x1e8` B
per local controller) gated by global suppression byte `dll+0x182ccb5`
**[traced]**.

## The tag data

- **Sound tags (`snd!`, `lsnd`, `snde`)**: `0x2daf10` checks `snd!` tag flags
  (bit `3`), skip fraction, and promotion rules before `sound_impulse_start`
  (`0x2d42f0`) emits to Wwise or replicates over the network **[traced, live]**.
  `Host[38]` (`0x3b820`) registers `snd!` (category `2`, UE5 ID `0x0e`) and
  `lsnd` (category `3`, UE5 ID `0x0f`) with Unreal Engine **[traced]**.
- **Effect and light tags (`effe`, `ligh`, `drdf`)**: `Host[38]` registers
  `effe` (category `1`, UE5 ID `0x0d`) and `drdf` (category `6`, UE5 ID `0x13`)
  **[traced]**. `drdf` (`damage_response_definition`) drives screen flash,
  camera shake, and controller rumble envelopes evaluated by `0x33ce50`
  **[traced]**.

## How the simulation uses it

### Build pins

| | Simulation DLL | UE5 Host Executable |
|---|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` | `Meteorite/Binaries/Win64/HaloCampaignEvolved.exe` |
| Game build | CU4 (`config/hce-build.lock.json`) | CU4 (`config/hce-build.lock.json`, UE 5.5.4) |
| Size | 14,668,560 bytes | 230,866,704 bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` | `EB1DACA659207F2B5C8A6FD922917195AE9C8AE19E771E396E08906282A4B152` |
| Image base | `0x180000000` | `0x140000000` |

### Code map

| Binary + RVA | Role | Label |
|---|---|---|
| `dll+0x000cdc0` | `get_active_host_for_sync()`: checks `Host[16]` `IsSyncActive()`; gates all 32 `Host[20]` audio calls, 24 `Host[23]` effect calls, and 4 of the 5 `Host[35]` sound-environment calls (`0x1fd7a0` calls slot `0` directly). | traced |
| `dll+0x02d42f0` | `sound_impulse_start`: evaluates `0x2daf10` (`snd!` gate/promotion), stops/plays through `Host[20]->slot_0()` slots `+0x18` / `+0x28` / `+0x38`, and on network hosts emits simulation events `0x16`/`0x17`/`0x18`. | traced, live |
| `dll+0x02daf10` | `sound_tag_can_play`: checks `snd!` tag availability, flag bit `3`, skip fraction, and channel promotion. | traced |
| `dll+0x05136e0` / `0x05135c0` | Networked impulse-sound emitters sending simulation events `0x16` (`ScriptedSoundStart`, object-attached 3D via `0x5136e0`), `0x17` (`ScriptedSoundStartNonPositional`, non-positional / 2D via `0x5135c0`), and `0x18` (`ScriptedSoundStartUnattached`, unattached positional 3D via `0x5135c0`) when `game_options+0x11 == 5 && +0x1da == 0`. | traced, live |
| `dll+0x05838b0` / `0x05839c0` / `0x0583ab0` | Client receive handlers for simulation sound events `0x16` (object-attached), `0x17` (non-positional / 2D), and `0x18` (unattached positional 3D). | traced, live |
| `dll+0x0258ff5` / `0x02590fe` / `0x02591ef` | Constructs `effect` (`TLS+0x90`, `0xb0` × 920), `effect event` (`0x14` × 1,800), and `effect location` (`0x4c` × 1,380). | traced |
| `dll+0x02fabb0` | `effect_new` runtime core: allocates `effect` datum and notifies `Host[23]` slot `7` (`+0x38`). | traced |
| `dll+0x01af3b7` | Per-frame `Host[23]->FlushEffects()` (`slot 15`, `+0x78`) inside `publish_frame_snapshot` (`0x1af290`). | traced |
| `dll+0x033c020` / `0x033c0d0` | Allocates and resets `rumble` (`TLS+0x278`, `0x7ac` B = 4 local players × `0x1e8` B + header). | traced |
| `dll+0x033cac0` / `0x033ce50` | Per-tick rumble reset/evaluator stepping up to 8 `0x38`-byte slots per user in `TLS+0x278` and quantizing 4 motor curves to packed `u16` channels. | traced |
| `dll+0x01a8e20` | Resolves `"XInputGetState"` (`dll+0x1147908`) and `"XInputSetState"` (`dll+0x11511a0`) via `GetProcAddress` on loaded XInput module handle `dll+0x2c34598`. | traced |
| `dll+0x01a9610` | `input_set_rumble`: applies `c_player_profile_interface` (`0x171fea0`) haptic bytes `+0x20` (`+0x08+0x18` disable vibration), `+0x1f` (`+0x08+0x17` disable impulse triggers), and `+0x1c` (`+0x08+0x14` swap triggers) and stages 4 `u16` channels into `dll+0x182d182 + user*8`. | traced |
| `dll+0x01a9750` | `input_flush_rumble`: mutes on pause/UI/cinematic/suppression gates (`dll+0x182ccb5`, `TLS+0x60`, `TLS+0x98`, `0x210450`) and dispatches `{ low_grip, high_grip }` directly to `XInputSetState` (`[dll+0x11511a0]`). | traced |
| `dll+0x01eddb0` | `HS[1327] input_suppress_rumble(bool)`: writes global suppression flag `dll+0x182ccb5`. | traced |
| `dll+0x01ec800` / `0x01ecba0` | `HS[1252] player_effect_set_max_rumble` / `HS[1257] player_effect_set_max_rumble_for_player`. | traced |
| `exe+0x7ba1720` | `IBlamEngineHost::Host[20]` (`BlamAudio` locator): returns `[launcher + 0x70] + 0x20` (or `null`). | traced |
| `exe+0x7ba1750` | `IBlamEngineHost::Host[23]` (`BlamEffect` / Incidents locator): returns `[launcher + 0x60]`. | traced |
| `exe+0x7ba17e0` | `IBlamEngineHost::Host[35]` (`SoundEnvironment` locator): returns `[launcher + 0x100]`. | traced |
| `exe+0x7535d30` / `0x7533650` / `0x7533770` | UE5 `UHaloAudioPlayerRoleProviderComponent::GetFirstPersonUserIds`: resolves which `ABlamPawn` receives first-person Wwise mixes. | traced, live |
| `exe+0x7b16b40` / `0x7b18410` / `0x7b18450` | UE5 `ABlamPawn` owner/player-index getters used by the audio role provider. | traced, live |
| `exe+0x7b20690` / `0x7544b80` / `0x7513a90` | UE5 joiner audio bind/registration and destructor (`docs/re/client_sound_roles.md`). | traced, live |

### `Host[20]` (`BlamAudio`) two-level Wwise interface (17 live inner slots)

Across the **32** `0x00cdc0`-gated `Host[20]` (`+0xa0`) call sites, **30**
immediately invoke `wwise = blam_audio->slot_0()` and dispatch into one of 17
traced inner Wwise vtable slots below, while the remaining **2** sites
(`0x200330` and `0x2f8970`) acquire a spinlock and return/cache the
`blam_audio->slot_0()` pointer for downstream callers **[traced]**:

| Inner slot | Offset | Call sites | Blam caller RVAs | Traced role |
|---:|---:|---:|---|---|
| 0 | `+0x000` | 1 | `0x2f97d0` | Sound-system reset / teardown |
| 2 | `+0x010` | 1 | `0x1ae530@0x1aeda0` | Per-frame Wwise update tick |
| 3 | `+0x018` | 2 | `0x2d42f0@0x2d452e`, `0x2f8a40` | Play attached 3D impulse sound |
| 4 | `+0x020` | 1 | `0x2f8f50` | Play looping / attached sound |
| 5 | `+0x028` | 4 | `0x2d42f0@0x2d485b`, `0x2525f0`, `0x2f8bc0`, `0x2f9050` | Play positional 3D sound |
| 6 | `+0x030` | 3 | `0x2f9170`, `0x2f9240`, `0x3ef3f0` | Play 2D / UI / Megalo sound |
| 7 | `+0x038` | 3 | `0x2d42f0@0x2d439e`, `0x2d4b10`, `0x2f9370` | Stop sound / channel |
| 8 | `+0x040` | 2 | `0x2d5150`, `0x2f9480` | Update looping sound parameters |
| 9 | `+0x048` | 2 | `0x2d5260`, `0x5a2920` | Update object emitter / pitch / gain |
| 10 | `+0x050` | 1 | `0x469630@0x4696af` | CHUD / HUD sound start |
| 11 | `+0x058` | 1 | `0x469630@0x46974b` | CHUD / HUD sound stop / update |
| 12 | `+0x060` | 1 | `0x2f9550` | Dialogue / impulse control |
| 13 | `+0x068` | 1 | `0x2f9600` | Sound class / category gain |
| 14 | `+0x070` | 3 | `0x2525f0` (×2), `0x2f96a0` | Listener / reverb / obstruction update |
| 15 | `+0x078` | 1 | `0x2f9720` | Music / ambience state update |
| 16 | `+0x080` | 2 | `0x25c920`, `0x25c9c0` | Effect-attached sound emitter |
| 20 | `+0x0a0` | 1 | `0x1ae530@0x1aed58` | Pre-tick audio frame sync |

### `Host[23]` (`BlamEffect` and incidents) vtable map (15 called slots across 16-slot vtable)

`Host[23]` (`+0xb8`) exposes 16 slots (`0..=15`); Blam calls 15 of them
(`0, 2..=15`; slot `1` `+0x008` has zero CU4 call sites) to stream both visual
effects and HUD/incident notifications to UE5 **[traced]**:

| Slot | Offset | Blam callers | Traced role |
|---:|---:|---|---|
| 0 | `+0x000` | `0x47402e`, `0x47421a`, `0x47547d`, `0x475570` | CHUD HUD/message event push |
| 2 | `+0x010` | `0x345a24` | Screen / fade / cinematic overlay event |
| 3 | `+0x018` | `0x19ce0`, `0x46be00`, `0x46dfad`, `0x46e123` | CHUD widget/reticle/navpoint notification |
| 4 | `+0x020` | `0x406560` | **Megalo / medal incident notification** (28-byte payload + `[TLS+0x228]+0x10`) |
| 5 | `+0x028` | `0x19dc0` | World / screen effect state notification |
| 6 | `+0x030` | `0x676e6d` | Object impact / damage effect notification |
| 7 | `+0x038` | `0x2fabb0` | Spawn `effe` visual effect |
| 8 | `+0x040` | `0x19e40` | Stop / expire visual effect |
| 9 | `+0x048` | `0x4805fe` | Decal / persistent surface effect |
| 10 | `+0x050` | `0x2122f0` | Weather / atmospheric effect update |
| 11 | `+0x058` | `0x19ea0`, `0x467950` | Screen effect / post-process / HUD flash |
| 12 | `+0x060` | `0x19d400` | Checkpoint / revert effect reset |
| 13 | `+0x068` | `0x2f93f0` | Effect-linked audio/VFX handle sync |
| 14 | `+0x070` | `0x19f20`, `0x264f27` | Effect location / marker transform update |
| 15 | `+0x078` | `0x1af290@0x1af366`, `@0x1af3b7` | `FlushEffects()`: commits queued VFX/incident batch at end of tick |

### `Host[35]` (`SoundEnvironment` / Scenario notifier) slots

Four of the five traced `Host[35]` slots (`2..=5`) pass through `0x00cdc0`;
slot `0` (`0x1fd7a0`) queries the host pointer directly **[traced]**:

| Slot | Offset | Blam caller | Traced role |
|---:|---:|---|---|
| 0 | `+0x000` | `0x1fd7a0` | Scenario / zone-set notification (direct host lookup) |
| 2 | `+0x010` | `0x1e35ef` | Sound-environment / cinematic ambience transition (`0x00cdc0`) |
| 3 | `+0x018` | `0x211830` | Active BSP cluster / `snde` environment update (`0x00cdc0`) |
| 4 | `+0x020` | `0x211a50` | Sound-environment reset / clear (`0x00cdc0`) |
| 5 | `+0x028` | `0x19b10` | Location / reverb zone notification (`0x00cdc0`) |

### Effect, light, and rumble TLS structures

All five visual-effect, light, and rumble runtime structures traced on CU4 **[traced]**:

| Name | Element size | Max count | TLS slot / scope | Constructor |
|---|---:|---:|---|---:|
| `effect` | `0xb0` (176 B) | 920 (`0x398`) | `TLS+0x090` | `0x258ff5` |
| `effect event` | `0x14` (20 B) | 1,800 (`0x708`) | gamestate | `0x2590fe` |
| `effect location` | `0x4c` (76 B) | 1,380 (`0x564`) | gamestate | `0x2591ef` |
| `lights` | `0xbc` (188 B) | 600 (`0x258`) | `TLS+0x178` | `0x59cc82` |
| `rumble` | `0x7ac` (4 × `0x1e8` + hdr) | 4 local controllers | `TLS+0x278` | `0x33c020` |

### Impulse sound, effect flush, and rumble suppression behavior

The core audio, effect, and rumble dispatch paths execute as follows **[traced, live]**:

```text
fn sound_impulse_start(sound_tag, object_handle, position, scale): // 0x2d42f0
    if !sound_tag_can_play(sound_tag):                             // 0x2daf10
        return                                                     // checks flag bit 3, skip fraction, promotion
    if host = get_active_host_for_sync():                          // 0x00cdc0 -> Host[16]
        wwise = host->Host[20]()->slot_0()                         // two-level BlamAudio dereference
        if object_handle != NONE:
            wwise->vtable[+0x18](sound_tag, object_handle, scale)  // attached 3D impulse
        else if position != NONE:
            wwise->vtable[+0x28](sound_tag, position, scale)       // positional 3D impulse
        else:
            wwise->vtable[+0x30](sound_tag, scale)                 // non-positional 2D impulse
    if game_options.protocol == 5 && game_options.film_mode == 0:  // networked host, not Theater
        if object_handle != NONE:
            emit_sim_event(0x16, object_handle, sound_tag)         // 0x5136e0 (ScriptedSoundStart)
        else if position == NONE:
            emit_sim_event(0x17, sound_tag)                        // 0x5135c0 (NonPositional 2D)
        else:
            emit_sim_event(0x18, position, sound_tag)              // 0x5135c0 (Unattached 3D)

fn frame_effects_and_rumble_step():
    // Effect spawns (0x2fabb0) allocate into TLS+0x90 (effect, max 920) and push Host[23]->slot_7 (+0x38)
    // End of tick (0x1af290 @ 0x1af3b7): host->Host[23]()->vtable[+0x78]()  // FlushEffects()
    // Rumble pipeline:
    //   1. 0x33ce50 sums 8 x 0x38-byte slots per user in TLS+0x278 (4 x 0x1e8 B) -> 4 packed u16 channels
    //   2. 0x1a9610 applies profile (0x171fea0) +0x20/+0x1f/+0x1c gates -> writes dll+0x182d182 + user*8
    //   3. 0x1a9750 mutes on pause/UI/cinematic/0x182ccb5 -> calls XInputSetState([dll+0x11511a0]) with {low, high}
```

> [!NOTE]
> Earlier bridge notes tentatively labeled `Host[33]` (`+0x108`) as controller
> rumble. Full disassembly of `0x1ed0d0` (`HS[1271] player_invert_look_y`),
> `0x1ed320` (`HS[1272] player_invert_look_x`), and `0x45edf0` (`profile_sync`)
> proves **`Host[33]` is the UE5 Input & Control Settings / Bindings
> interface**, not rumble **[traced]**. See
> [CHUD, medals, incidents, and player profiles](engine_chud_profiles.md).

### HaloScript audit (audio, effects, and rumble)

- **84 live / 11 stubbed functions**: `effect_new*`, `sound_impulse_start`
  (`0x1e97f0`), `fade_in`/`fade_out`, `weather_animate*`,
  `cinematic_scripting_*_screen_effect`, `player_effect_set_max_rumble*`
  (`0x1ec800`/`0x1ecba0`), and `input_suppress_rumble` (`0x1eddb0`) are **live**;
  editor/debug sound commands (`sound_impulse_start_editor`,
  `sound_looping_start_editor`, `sound_class_show_channel`,
  `sound_impulse_start_naked`) are **stubbed** at `0x1b2430` **[traced]**.
- **9 backed / 64 unbacked globals**: `enable_sound_transmission` (`0x2c34668`),
  `sound_enable_new_obstruction_collision` (`0x2c34669`),
  `sound_enable_expensive_obstruction` (`0x2c3466a`),
  `debug_sound_enable_multithreaded` (`0x2c3466b`), `debug_sound_listeners`
  (`0x2c3466c`), `prune_global_material_effects` (`0x2c34998`),
  `g_ignore_material_effect_default_max_distance` (`0x2c34d5a`),
  `prune_global_dialog_sounds` (`0x2c3e269`), and `effects_corpse_nonviolent`
  (`0x2c2f0e4`) are **backed** **[traced]**.

## What a writer or hook must get right

1. **Respect the two-level `Host[20]` dereference** **[traced]**. Hooking
   `Host[20]` (`+0xa0`) intercepts only the locator; individual play/stop/RTPC
   calls execute through `Host[20]->slot_0()->vtable[+0x18..+0xa0]`.
2. **Expect multiplayer impulse sounds on simulation events `0x16..=0x18`**
   **[traced, live]**. On a networked host (`game_options+0x11 == 5` and not in
   Saved Film playback `+0x1da == 0`), `sound_impulse_start` (`0x2d42f0`)
   replicates impulses to clients through `0x5136e0`/`0x5135c0`; UE5 clients
   still need valid `ABlamPawn` ownership (`exe+0x7b20690`) so
   `GetFirstPersonUserIds` (`exe+0x7535d30`) plays first-person mixes locally.
3. **Never confuse `Host[33]` with rumble** **[traced]**. Rumble suppression is
   controlled by `dll+0x182ccb5` and the `TLS+0x278` (`0x7ac` B) table, whereas
   `Host[33]` manages gamepad/keyboard control bindings and look-axis inversion.
4. **Always pair `Host[23]` effect emissions with `FlushEffects()` (`slot 15`)**
   **[traced]**. UE5 batches VFX and incident events until `0x1af3b7` flushes
   the frame's queue after the `Host[29]` snapshot swap.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/audio_fx/`:

- `rvas.rs`: verified CU4 DLL and EXE RVAs for `Host[20]`/`Host[23]`/`Host[35]`,
  `sound_impulse_start`, network sound events `0x16..=0x18`, UE5 audio role
  providers, `effect` TLS constructors, `rumble` (`TLS+0x278`), and the direct
  XInput output path (`0x1a8e20` `GetProcAddress("XInputSetState")` ->
  `0x11511a0`, `0x1a9610` `input_set_rumble`, `0x1a9750` `input_flush_rumble`,
  and `0x182d182` 4-channel `u16` staging table).
- `audio.rs`: complete 17-entry `WWISE_INNER_SLOTS` catalog, `SoundEventKind`
  (`0x16`/`0x17`/`0x18`), `should_replicate_sound_impulse`, and 5-entry
  `HOST35_SOUND_ENV_SLOTS`.
- `effects.rs`: complete 15-entry `HOST23_EFFECT_SLOTS` catalog,
  `EFFECT_ARRAY_SPECS` (`effect`, `effect event`, `effect location`, `lights`),
  `RumbleMotorOutput` (`4 × u16`), `RumbleProfileGate`, and `RumbleState`
  (`0x33ce50` `u16` quantization + `0x1a9610` profile vibration/impulse/swap
  gates + `0x1a9750` pause/cinematic mute gate).

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Exact `Host[20]` inner Wwise slot signatures for slots `12..=16`**: we
  mapped all 17 called vtable offsets and their Blam caller functions, not every
  parameter struct layout passed into slots `+0x60..+0x80`. *Why it matters:*
  driving custom Wwise RTPCs directly from native mods. *How to settle:*
  disassemble `0x2f9550`, `0x2f9600`, `0x2f96a0`, and `0x2f9720`.

## History

- **2026-12-05 (update)**: Settled the rumble output bridge **[traced]**:
  `HaloSimulation_tag_release.dll` does not route rumble through UE5 `Host[32]`
  or `Host[33]`; instead `0x1a8e20` resolves `"XInputGetState"` (`0x1147908`)
  and `"XInputSetState"` (`0x11511a0`) directly via `GetProcAddress` on handle
  `0x2c34598`, `0x33ce50` evaluates 4 rumble curves into packed `u16` channels,
  `0x1a9610` applies `c_player_profile_interface` (`0x171fea0`) haptic bytes
  `+0x20` (`+0x08 + 0x18`, disable vibration), `+0x1f` (`+0x08 + 0x17`, disable
  impulse triggers), and `+0x1c` (`+0x08 + 0x14`, swap triggers) into
  `0x182d182 + user*8`, and `0x1a9750` flushes `{ low, high }` to
  `XInputSetState` when not paused/muted; updated `audio_fx::effects`.
- **2026-12-05**: Full CU4 static trace of `Host[20]` two-level Wwise dispatch
  (32 `0x00cdc0` sites: 30 calls across 17 inner slots + 2 caching helpers),
  network sound events `0x16..=0x18`, UE5 first-person audio role RVAs, all 15
  called `Host[23]` slots (`0, 2..=15` of 16), all 5 `Host[35]` slots,
  `effect`/`lights`/`rumble` (`TLS+0x278`) arrays, and audio/FX/rumble HS audit;
  corrected `Host[33]` identification; added `crates/blam-sim/src/audio_fx/`.
