# CHUD, medals, incidents, and player profiles

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` manages the CHUD runtime (`TLS+0x528`,
`TLS+0x428`, `TLS+0x458`, `TLS+0x160`), packs the `0x50`-byte per-local-player
observer/FOV snapshot over `Host[21]` (`0x00cebc..0x00d093`, settling the open
question from [World state, datum tables, and UE5 actor sync](engine_world_sync.md)),
evaluates medals and incidents (`ingd`/`gmeg`/`igpd`, `0x406560..0x406fe0`),
and synchronizes local player profiles, sensitivity, look inversion, key
bindings, and `preferences.dat` across `Host[30]`, `Host[33]`, and `Host[25]`.
It formalizes [re/medals.md](re/medals.md) and pairs with
[UE5-to-Blam synchronization bridge](engine_ue5_bridge.md) and
[Megalo and custom game engine](engine_megalo.md).

| | |
|---|---|
| Subsystem | CHUD widget/user TLS blocks (`0x4682b0`), `Host[21]` observer/FOV snapshot (`0x00cebc..0x00d093`), incident & medal engine (`0x406560..0x406fe0`, `TLS+0x498`), `c_player_profile_interface[4]` (`0x171fea0`, stride `0x16c`), `Host[30]`/`Host[33]` profile & controls sync (`0x45edf0`, `0x1ed0d0`, `0x1ed320`), and `preferences.dat` (`0x1a87b1`, `Host[25]`) |
| Tag data | `chdt` (CHUD definition), `chgd` (CHUD globals), `ingd` (`incident_globals_definition`, 418 incidents / 100 MP medals), `gmeg` (`game_medal_globals`, 116 medals across 7 classes), `igpd` (`incident_global_properties_definition`) |
| Simulation code | `HaloSimulation_tag_release.dll` & `HaloCampaignEvolved.exe`, CU4 (build pins below) |
| Our code | `crates/blam-sim/src/chud/` (`rvas.rs`, `hud.rs`, `incidents.rs`, `profiles.rs`) |
| Tools | `cargo test -p blam-sim` |
| Status | Full CU4 static trace of all CHUD TLS blocks, exact `0x50`-byte `Host[21]` snapshot layout + `observer_get_default_fov_radians` (`0x233be0`), the full incident/medal pipeline (`0x406560`, `0x4066bf`, `0x406b00`, `0x406ee0`, 4-slot FIFO medal queue), `c_player_profile_interface` (`0x171fea0`, `0x16c` B × 4), `Host[30]`/`Host[33]` binding & inversion sync, `preferences.dat`, and the CHUD/medal/profile HaloScript audit (107 live, 24 stubbed); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

`HaloSimulation_tag_release.dll` keeps its full Reach-era CHUD state alive in
TLS (`chud widgets[0..3]`, `0xcb10` B global data, `0x43400` B user data, and
`0x13eef8` B draw globals) while forwarding presentation to UE5 through three
narrow channels: `Host[31]` (`0x1abd0`) for camera/HUD state, `Host[21]`
(`0x00cebc..0x00d093`) for a `0x50`-byte per-local-player orthonormal camera
and profile-adjusted FOV snapshot built from `TLS+0x4e8` (`observer globals`,
stride `0x410` B), and `Host[23]` slots `0`, `3`, `4`, `11` for HUD messages
and **unconditional incident/medal delivery** (`0x406560` → 28-byte payload)
**[traced]**. After delivering every incident to UE5, Blam runs its own mode-
and team-filtered medal response loop (`0x4066bf` → `0x406b00` → `0x406ee0`)
into a 4-slot FIFO HUD banner queue (`5.0` s display window) **[traced]**.
Local controller profiles live in four `0x16c`-byte records at `dll+0x171fea0`,
synced from UE5 through `Host[30]` (sensitivity × `0.01`, FOV, preferences),
`Host[33]` (21 gamepad bindings, 30 keyboard/mouse bindings, X/Y look
inversion), and `Host[25]` (`preferences.dat`) **[traced]**.

## The tag data

- **Incident and medal tags (`globals/`, measured on CU4 in [re/medals.md](re/medals.md))**:
  - **`incident_globals_definition` (`ingd`)**: **418** incident definitions
    (including **100** multiplayer medal incidents), each holding response
    blocks (`0x1c` = 28 B stride) with mode bitmask (`+0x00`: bit 0 Campaign
    `mode == 1`, bit 1 Firefight/Survival `mode == 2` with `flag0 | flag1`,
    bit 2 Multiplayer `mode == 3`), skull/difficulty flags (`+0x01`),
    player-count gate (`+0x03`), accumulator value (`+0x04`), audience response
    (`+0x08`), and medal index (`+0x0c`) **[traced, data]**.
  - **`game_medal_globals` (`gmeg`)**: **116** medals grouped into **7 medal
    classes**: `0: special`, `1: role spree`, `2: spree`, `3: multikill`,
    `4: objectives`, `5: circumstance`, `6: finesse` **[data]**.
  - **`incident_global_properties_definition` (`igpd`)**: global tuning
    constants — MP multikill window **`4.0` s**, Campaign/Firefight multikill
    window **`1.5` s**, low-health threshold **`0.3`**, lifesaver damage
    threshold **`1.7`**, avenger dead-time window **`2.0` s** **[data]**.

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
| `dll+0x04682b0` | `chud_initialize` (1,456 B): allocates `chud widgets[0..3]` (`TLS+0x528..+0x540`), persistent global data (`TLS+0x428`, `0xcb10` B), persistent user data (`TLS+0x458`, `0x43400` B), and `chud draw user globals` (`TLS+0x160`, `0x13eef8` B). | traced |
| `dll+0x046be00` / `0x046ec20` | Large CHUD update (`4,077` B) and per-user HUD/control state pass (`4,242` B, reads `TLS+0x4f8` stride `0x52d8` / sub-stride `0x2908`, queries `Host[30]`). | traced |
| `dll+0x000cebc` | `Host[21]` per-local-player observer/FOV snapshot loop inside `write_frame_snapshot` (`0x00ce50`): packs `0x50` B snapshot from `TLS+0x4e8` (stride `0x410` B) and calls `Host[21]->slot_0`. | traced |
| `dll+0x0257250` | `matrix3x3_orthonormalize`: Gram-Schmidt orthonormalizes forward & up vectors (epsilon `1e-4` at `0x8f259c`) and derives left = up × forward. | traced |
| `dll+0x0233be0` | `observer_get_default_fov_radians(use_profile)`: returns user FOV in radians from `0x171fea8+0x84` (fallback `78.0°` = `1.3613568 rad` at `0x9e56a0`/`0x8f2ae8`), validated to `[1.0°, 150.0°]` (`0x8f26c8..0x8f2c40`). | traced |
| `dll+0x0406560` | `incident_notify_and_process`: packs the 28-byte incident struct (`[rbp-0x58..rbp-0x3c]`) and unconditionally calls `Host[23]->slot_4 (+0x20)` with `[TLS+0x228]+0x10`, then enters `0x4066bf`. | traced, live |
| `dll+0x04066bf` | `incident_process_responses` (1,059 B): walks `ingd` response blocks (`0x1c` B), updates `TLS+0x498` accumulators, resolves 5-way audience (`0x406ee0`), and pushes active medals to the 4-slot FIFO queue (`0x467630`, `5.0` s duration `0x8f2cd8`). | traced |
| `dll+0x0406b00` | `incident_check_mode_and_difficulty`: evaluates `ingd` response mode bitmask (`+0x00` bits `0/1/2` for Campaign `mode==1` / Survival `mode==2` with `flag0\|flag1` / Multiplayer `mode==3`), difficulty/skull mask (`+0x01`, `0xa74980`), and active player count (`+0x03`). | traced |
| `dll+0x0406ee0` | `incident_get_audience_response`: resolves player relationship `0..=4` (cause player, cause team, effect player, effect team, other) using `player_datum+0xad` (team). | traced |
| `dll+0x0407210` | `incident_dispatch_audience`: emits per-player announcer audio and HUD feed text for the audience role returned by `0x406ee0`. | traced |
| `dll+0x171fea0` | `g_player_profiles[4]`: 4 local `c_player_profile_interface` records (`stride 0x16c` = 364 B each; global fallback at `0x1720510` when bit `0x8000` is set; validated by `0x45cd50`). | traced |
| `dll+0x045edf0` | `player_profile_sync` (2,392 B): pulls 21 gamepad bindings (`0x7b0688..0x7b069d`, via `Host[33]->slot_1 +0x08` mapped through `0x7b0750`), 30 KB/M bindings (`0x7b0668..0x7b0686`, via `0x010090`), and profile sensitivity (`Host[30]->slot_0`, scaled by `0.01f` `0x8f2694`). | traced |
| `dll+0x01ed0d0` / `0x01ed320` | `HS[1271] player_invert_look_y` (profile bit `0` → `Host[33]->slot_3 +0x18`) & `HS[1272] player_invert_look_x` (profile bit `18` → `Host[33]->slot_4 +0x20`), both gated on `game_options+0x1da == 0` (non-Theater). | traced |
| `dll+0x01a87b1` | `preferences_storage_path`: builds `<user_dir>\preferences.dat` (`0x7e27f8`) and dispatches async storage I/O through `Host[25]` (`0x32aa50` / `0x047d70`). | traced |
| `exe+0x7ba1740` | `Host[21]` locator: returns `[launcher + 0x50] + 0x1320`. | traced |
| `exe+0x7ba17c0` | `Host[30]` locator (`PlayerProfile`): returns `[launcher + 0xa8]` (vtable `exe+0xc14e600`, `slot_0` `exe+0x7a112e0`). | traced |
| `exe+0x7ba1810` | `Host[33]` locator (`Input/Control Settings`): returns `[launcher + 0xd8] + 0x28`. | traced |

### CHUD TLS structures (`0x4682b0`)

All six CHUD and incident TLS runtime structures traced on CU4 **[traced]**:

| Name | Size / stride | Max count | TLS offset | Purpose |
|---|---:|---:|---:|---|
| `chud widgets[0..3]` | `0x0020` B (32 B) | 128 (`0x80`) × 4 | `TLS+0x528..+0x540` | Per-viewport active CHUD widgets (`0x1080` B total each) |
| `chud persistent global data` | `0xcb10` B (51,984 B) | singleton | `TLS+0x428` | Global CHUD script/timer/medal state |
| `chud persistent user data` | `0x43400` B (275,456 B) | 4 local users | `TLS+0x458` | Per-user persistent HUD state |
| `chud draw user globals` | `0x13eef8` B (1,306,360 B) | 4 local users | `TLS+0x160` | Per-user CHUD render scratch & message queues |
| `chud control / HUD user block` | `0x52d8` B stride (`0x2908` sub) | 4 local users | `TLS+0x4f8` | Queried by `0x46ec20` alongside `Host[30]` |
| `incident accumulators` | `0x0008` B × 16 | 16 players | `TLS+0x498` | Per-player incident flags, counter (`+0x04`), expiry tick (`+0x06`) |

### Settled: `Host[21]` per-local-player snapshot (`0x00cebc..0x00d093`)

This resolves the open question in [World state, datum tables, and UE5 actor
sync](engine_world_sync.md). The `0x410`-byte stride in `0x00cf0c` is the
**source** per-user record in `TLS+0x4e8` (`observer globals`); the **output**
passed to `Host[21]->slot_0(this, &snap, local_player_idx)` is a packed
`0x50`-byte camera/observer transform and FOV record **[traced]**:

```text
struct s_observer_host_snapshot { // stack [rbp-0x39 .. rbp+0x17], 0x50 bytes
    +0x00: f32      scale;             // 1.0f (0x8f2a7c)
    +0x04: [f32; 9] basis_3x3;         // Gram-Schmidt orthonormalized (forward, left, up) via 0x257250
                                       //   sourced from observer +0x17c..+0x190
    +0x28: [f32; 3] position;          // observer +0x154..+0x15c
    +0x34: [f32; 3] focus_or_velocity; // observer +0x164..+0x16c
    +0x40: f32      vertical_fov_rad;  // observer +0x194
    +0x44: f32      depth_or_focus;    // observer +0x1c0
    +0x48: f32      fov_ratio;         // vertical_fov_rad / observer_get_default_fov_radians(true)
    +0x4c: u8       perspective_mode;  // from [TLS+0x148 + slot*12 + 0x6b4]: 0 -> 1, 1 -> 2, else 0
    +0x4d: [u8; 3]  _pad;
}
```

### Incident delivery and 4-slot medal FIFO (`0x406560` → `0x4066bf`)

The incident delivery and CHUD medal FIFO pipeline executes as follows **[traced, live]**:

```text
fn incident_notify_and_process(incident_id, flags_ptr, ctx):
    // 1. Unconditional delivery to UE5 Host[23]->slot_4 (+0x20)
    //    (Mode gates and 'Hides' suppression do NOT filter UE5 delivery!)
    if host = get_active_host_for_sync():
        payload = pack_28b_incident(incident_id, ctx)
        sim_time = *([TLS+0x228] + 0x10)
        host->Host[23]()->vtable[4](payload, sim_time)

    // 2. Blam CHUD / medal response loop (0x4066bf)
    for response in ingd_definition.responses:        // stride 0x1c
        if !incident_check_mode_and_difficulty(response): continue  // 0x406b00
        if response.accumulator != 0 and ctx.cause_player < 16:
            update TLS+0x498[cause_player] with igpd+0x28 timeout ticks
        if response.audience_valid:
            for player in active_players:
                rel = incident_get_audience_response(player, ctx)   // 0x406ee0: 0..=4
                if rel != null: incident_dispatch_audience(player, rel) // 0x407210
        if response.medal_index >= 0 and !(flags & 0x10):
            if mode == Campaign and (!game_options.scoring_enabled or hud_suppressed):
                skip
            queue = get_player_medal_fifo(ctx.cause_player)         // 4 slots x 0x14 B (0x467630)
            if full: shift slots [1..4] -> [0..3]                   // FIFO eviction
            push { active: 1, medal_id, start_tick, duration_ticks: ticks(5.0f), flags: 0 }
```

### HaloScript audit (CHUD, medals, and player profiles)

- **107 live / 24 stubbed functions**: `chud_show*` (`0x1ea7a0..0x1eaeb0`),
  `chud_fade_*_for_player` (`0x1eafb0..0x1eb190`), `chud_bonus_round_*_timer`
  (`0x1e8540..0x1e86c0`), `survival_mode_award_hero_medal` (`0x1e82e0`),
  `survival_mode_incident_new` (`0x1e84c0`), `hud_show_training_text`
  (`0x1ea580`), `objectives_hud_*` (`0x1ed8f0..0x1edd60`), `objectives_menu_*`
  (`0x1ed570..0x1ed8a0`), and `player_invert_look_x`/`y` (`0x1ed320`/`0x1ed0d0`)
  are **live**; `chud_post_message`, `chud_post_medal`,
  `player_profile_clear_to_default_values`, `incidents_force_*` (7 commands),
  and profiler commands are **stubbed** at `0x1b2430` **[traced]**.
- **5 backed / 17 unbacked globals**: the 5 `chud_debug_highlight_object*`
  globals (`0xa342d8..0xa342e8`) are backed; `chud_enabled`, `chud_debug_*`,
  and `player_training_disable` are unbacked (`nullptr`) **[traced]**.

## What a writer or hook must get right

1. **UE5 sees every incident regardless of `ingd` mode gates** **[traced, live]**.
   `0x406560` calls `Host[23]->slot_4` *before* `0x406b00` checks Campaign /
   MP / Firefight bitmasks or Campaign scoring flags. Custom UE5 medal widgets
   must filter mode/suppression rules themselves (matching `docs/re/medals.md`).
2. **Preserve the `0x50`-byte `Host[21]` snapshot layout and orthonormal basis**
   **[traced]**. `0x00cebc..0x00d082` derives `fov_ratio` against
   `observer_get_default_fov_radians(true)` (`0x233be0`), which honors the
   player's profile FOV (`0x171fea8+0x84`) in single-screen play and falls back
   to `78.0°` in split-screen (`[TLS+0x118]+0xb4 >= 2`) or when outside
   `[1.0°, 150.0°]`.
3. **Profile sensitivity is scaled by `0.01f` and look inversion is blocked
   during Theater playback** **[traced]**. `0x45edf0` multiplies raw `Host[30]`
   sensitivity floats by `0.01f` (`0x8f2694`), and `0x1ed0d0`/`0x1ed320` early-
   return whenever `game_options+0x1da != 0` (Saved Film mode).
4. **Blam's CHUD medal FIFO holds at most 4 simultaneous banners** **[traced]**.
   Pushing a 5th medal within the `5.0`-second window evicts slot `0` and shifts
   slots `1..=3` down by one `0x14`-byte entry.

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/chud/`:

- `rvas.rs`: verified CU4 DLL and EXE RVAs for CHUD init/update, `Host[21]`
  snapshot & FOV math, incident/medal dispatch, `g_player_profiles[4]`,
  `Host[30]`/`Host[33]` profile sync, and `preferences.dat`.
- `hud.rs`: `#[repr(C)]` `ObserverHostSnapshot` (`0x50` B), `ChudTlsSpec`
  catalog, `orthonormalize_basis` (matching `0x257250`),
  `resolve_default_fov_radians` (matching `0x233be0`), and `map_perspective_mode`.
- `incidents.rs`: all 7 `MedalClass` variants, `IncidentGlobalProperties`
  (CU4 defaults), `IncidentModeFlags`, `IncidentAudienceRole` (`0..=4`),
  `#[repr(C)]` `MedalBannerEntry` (`0x14` B), and `MedalBannerQueue` (exact
  4-slot FIFO eviction & 5.0 s duration).
- `profiles.rs`: `PlayerProfileConfig` (`0x16c` B stride, 4 local controllers,
  FOV, sensitivity × `0.01`, look-inversion bits `0` & `18` with Theater gate,
  haptic profile offsets `+0x1c` swap triggers / `+0x1f` disable impulse
  triggers / `+0x20` disable grip vibration read by `0x1a9610` **[traced]**,
  21 gamepad + 30 KB/M binding counts).

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Complete field layout of the `0x16c`-byte `c_player_profile_interface`
  record (`0x171fea0`)**: we traced the header/validity bytes (`+0x00`), user
  index (`+0x04`), flags dword (`+0x08`: bit `0` invert Y, bit `15` global
  fallback, bit `18` invert X), haptic bytes (`+0x1c` = `+0x08 + 0x14` swap
  triggers, `+0x1f` = `+0x08 + 0x17` disable impulse triggers, `+0x20` =
  `+0x08 + 0x18` disable grip vibration, read by `0x1a9610` **[traced]**), and
  FOV float (`+0x8c` = `+0x08 + 0x84`), not every button-preset and emblem field
  inside `+0x21..+0x16b`. *Why it matters:* reading/writing full Spartan customization
  and button presets from live tools. *How to settle:* inspect `0x45cd50` and
  `0x45dd30` callers over `0x171fea0`.

*(Settled 2026-12-12 **[traced]**)*: **`Host[30]->slot_0` `0x94`-byte settings struct (`dll+0x00f5b0` / `exe+0x7b31c60` / `exe+0x7a112e0`)**: `exe+0x7b31c60` allocates a `4 × 0x94` B array (`0x268` B) initialized identically to `dll+0x00f5b0` (`+0x00` base scalar `2.2f`, `+0x04/+0x08` look sensitivity X/Y `1.0f`, `+0x18` `100.0f`, `+0x28` preset `0x0404`, `+0x2c/+0x30` raw sensitivity `12.0f`, `+0x34` `5`, `+0x6c/+0x70` FOV `78.0f`, `+0x90` valid `1`), copied per local player via `vmovups` in `exe+0x7a112e0` and modeled as `UePlayerSettingsBlock` in `crates/blam-sim/src/bridge/host.rs`.

## History

- **2026-12-12**: Settled the `0x94`-byte `Host[30]->slot_0` player settings
  struct (`dll+0x00f5b0`, `exe+0x7b31c60`, `exe+0x7a112e0`) and modeled
  `UePlayerSettingsBlock` in `crates/blam-sim/src/bridge/host.rs` **[traced]**.

- **2026-12-05 (update)**: Added traced `c_player_profile_interface` haptic
  preference offsets (`+0x1c` = `+0x08 + 0x14` swap triggers, `+0x1f` =
  `+0x08 + 0x17` disable impulse triggers, `+0x20` = `+0x08 + 0x18` disable
  vibration, read by `input_set_rumble` `0x1a9610`) **[traced]** to
  `chud::profiles`.
- **2026-12-05**: Full CU4 static trace of CHUD TLS blocks (`0x4682b0`),
  `Host[21]` `0x50`-byte observer/FOV snapshot (`0x00cebc..0x00d093`, settling
  the `docs/engine_world_sync.md` open question), `observer_get_default_fov_radians`
  (`0x233be0`), the full incident/medal pipeline (`0x406560..0x406fe0`),
  `g_player_profiles[4]` (`0x171fea0`), `Host[30]`/`Host[33]`/`Host[25]` sync,
  and CHUD/medal/profile HS audit; added `crates/blam-sim/src/chud/`.
