//! Lock-free UE5 → Blam command queue categories (`0..=4`) and subtypes
//! drained per tick by `Embedded[0]` (`dll+0x00e670`).

/// Top-level command categories dispatched by `Embedded[0]` (`dll+0x00e670`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CommandCategory {
    /// `Embedded[1]` (`0xe140`): session, lifecycle, pause, checkpoint, and load-map commands (`0x00..=0x10`).
    Lifecycle = 0,
    /// `Embedded[2]` (`0xe2a0`): local and online user identity / sign-in commands (`0..=3`).
    User = 1,
    /// `Embedded[3]` (`0x6130`): compiled-out no-op.
    ReservedNoop = 2,
    /// `Embedded[4]` (`0xe510`): profile sync, HaloScript/console execution, viewport resize, atomic toggle (`0..=4`).
    ConsoleAndProfile = 3,
    /// `Embedded[5]` (`0xe5f0`): Saved Film / Theater playback controls (`0..=2`).
    Theater = 4,
}

/// All 17 Category-0 lifecycle commands dispatched via jump table `dll+0x00f460`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LifecycleCommand {
    ResetSessionFlow = 0x00,
    SessionLobbyHelper = 0x01,
    SaveAndQuitReset = 0x02,
    PauseSimulation = 0x03,
    UnpauseSimulation = 0x04,
    EnableSoftPause = 0x05,
    DisableSoftPause = 0x06,
    RequestExitLoop = 0x07,
    NotifyQuitEvent = 0x08,
    SaveCheckpoint = 0x09,
    RevertCheckpoint = 0x0a,
    LoadMap = 0x0b,
    UnloadMap = 0x0c,
    RestartMission = 0x0d,
    RevertVariant = 0x0e,
    PauseMatch = 0x0f,
    ResumeMatch = 0x10,
}

impl LifecycleCommand {
    /// Converts a raw subtype byte (`0x00..=0x10`) to a [`LifecycleCommand`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x00 => Some(Self::ResetSessionFlow),
            0x01 => Some(Self::SessionLobbyHelper),
            0x02 => Some(Self::SaveAndQuitReset),
            0x03 => Some(Self::PauseSimulation),
            0x04 => Some(Self::UnpauseSimulation),
            0x05 => Some(Self::EnableSoftPause),
            0x06 => Some(Self::DisableSoftPause),
            0x07 => Some(Self::RequestExitLoop),
            0x08 => Some(Self::NotifyQuitEvent),
            0x09 => Some(Self::SaveCheckpoint),
            0x0a => Some(Self::RevertCheckpoint),
            0x0b => Some(Self::LoadMap),
            0x0c => Some(Self::UnloadMap),
            0x0d => Some(Self::RestartMission),
            0x0e => Some(Self::RevertVariant),
            0x0f => Some(Self::PauseMatch),
            0x10 => Some(Self::ResumeMatch),
            _ => None,
        }
    }

    /// Returns the CU4 jump-table entry spec for this command.
    pub const fn spec(self) -> &'static LifecycleCommandSpec {
        &LIFECYCLE_COMMANDS[self as usize]
    }
}

/// CU4 jump-table entry for one Category-0 lifecycle command (`dll+0x00f460`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifecycleCommandSpec {
    pub command: LifecycleCommand,
    pub subtype: u8,
    pub handler_rva: u32,
    pub summary: &'static str,
}

/// All 17 Category-0 command handlers traced from `dll+0x00f460`.
pub const LIFECYCLE_COMMANDS: [LifecycleCommandSpec; 17] = [
    LifecycleCommandSpec { command: LifecycleCommand::ResetSessionFlow, subtype: 0x00, handler_rva: 0x00eb74, summary: "Reset session / launch state to 1" },
    LifecycleCommandSpec { command: LifecycleCommand::SessionLobbyHelper, subtype: 0x01, handler_rva: 0x00eb8f, summary: "Call 0x532a70 session helper" },
    LifecycleCommandSpec { command: LifecycleCommand::SaveAndQuitReset, subtype: 0x02, handler_rva: 0x00eba0, summary: "Game-save / quit-to-frontend reset" },
    LifecycleCommandSpec { command: LifecycleCommand::PauseSimulation, subtype: 0x03, handler_rva: 0x00ee09, summary: "Set game_time+2 bit 2 (pause)" },
    LifecycleCommandSpec { command: LifecycleCommand::UnpauseSimulation, subtype: 0x04, handler_rva: 0x00ee43, summary: "Clear game_time+2 bit 2 (unpause)" },
    LifecycleCommandSpec { command: LifecycleCommand::EnableSoftPause, subtype: 0x05, handler_rva: 0x00ee81, summary: "Set game_time+2 bit 10 (soft-pause/slow-mo)" },
    LifecycleCommandSpec { command: LifecycleCommand::DisableSoftPause, subtype: 0x06, handler_rva: 0x00eeb8, summary: "Clear game_time+2 bit 10" },
    LifecycleCommandSpec { command: LifecycleCommand::RequestExitLoop, subtype: 0x07, handler_rva: 0x00eeef, summary: "Set 0x1357023=1 to exit simulation loop (gated on campaign mode in stock CU4)" },
    LifecycleCommandSpec { command: LifecycleCommand::NotifyQuitEvent, subtype: 0x08, handler_rva: 0x00ef2a, summary: "Emit quit / session event 0xa" },
    LifecycleCommandSpec { command: LifecycleCommand::SaveCheckpoint, subtype: 0x09, handler_rva: 0x00ef69, summary: "Save checkpoint (0x4ccf30(3))" },
    LifecycleCommandSpec { command: LifecycleCommand::RevertCheckpoint, subtype: 0x0a, handler_rva: 0x00ef9b, summary: "Revert checkpoint (0x4ccf30(2))" },
    LifecycleCommandSpec { command: LifecycleCommand::LoadMap, subtype: 0x0b, handler_rva: 0x00efc6, summary: "Load map via 0x00f650 (0x170-byte payload)" },
    LifecycleCommandSpec { command: LifecycleCommand::UnloadMap, subtype: 0x0c, handler_rva: 0x00f226, summary: "Unload map and reset launch state to 1" },
    LifecycleCommandSpec { command: LifecycleCommand::RestartMission, subtype: 0x0d, handler_rva: 0x00f296, summary: "Restart mission (0x4ccf30(0xb))" },
    LifecycleCommandSpec { command: LifecycleCommand::RevertVariant, subtype: 0x0e, handler_rva: 0x00f2bd, summary: "Revert / restart variant (0x4ccf30(0xc))" },
    LifecycleCommandSpec { command: LifecycleCommand::PauseMatch, subtype: 0x0f, handler_rva: 0x00f313, summary: "Pause match (0x4eebb0(0))" },
    LifecycleCommandSpec { command: LifecycleCommand::ResumeMatch, subtype: 0x10, handler_rva: 0x00f38f, summary: "Resume match (0x4eebb0(1))" },
];

/// Category-1 (`0xe2a0`) local and online user commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum UserCommand {
    UpdateUserName = 0,
    LocalUserSignIn = 1,
    LocalUserSignOut = 2,
    UpdateOnlineUser = 3,
}

/// Category-3 (`0xe510`) profile, console, and viewport commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ConsoleCommand {
    /// Sync player profile & control bindings from `Host[30]`.
    SyncProfile = 0,
    /// Execute HaloScript/console command only while in-game (`0x1f8710`).
    ExecuteInGameOnly = 1,
    /// Execute HaloScript/console command unconditionally (`0x1f8710`).
    ExecuteUnconditional = 2,
    /// Update viewport width, height, and aspect ratio (`0x2c3b078`/`0x2c3b07c`/`0xa29744`).
    SetViewport = 3,
    /// Atomic `xchg` flag at `dll+0x97c180`.
    ToggleAtomicFlag = 4,
}

/// Category-4 (`0xe5f0`) Saved Film / Theater playback commands (gated on `0x20a730`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TheaterCommand {
    /// Set theater playback speed (`0x2149f0`, clamped to `[0.0, 3.0]`).
    SetPlaybackSpeed = 0,
    /// Toggle pause / single-step (`0x215050` -> `0x215af0`).
    TogglePauseOrStep = 1,
    /// Seek to target film tick (`0x214d50` -> `0x38a2e0` keyframe lookup -> `0x13d4420`).
    SeekToTick = 2,
}

/// Size in bytes of the heap payload allocated by `Embedded[1]` (`dll+0x00e140`)
/// for Category `0 / 0x0b` (`LoadMap`).
pub const LOAD_MAP_PAYLOAD_BYTES: usize = 0x170;

/// Size in bytes of the heap payload allocated by `Embedded[2]` (`dll+0x00e2a0`)
/// for Category `1 / 1` (`LocalUserSignIn`) and `1 / 0` (`UpdateUserName`).
pub const USER_SIGN_IN_PAYLOAD_BYTES: usize = 0x138;
pub const USER_NAME_PAYLOAD_BYTES: usize = 0x130;
pub const USER_SIGNOUT_PAYLOAD_BYTES: usize = 0x30;

/// Size in bytes of the heap command string allocated by `Embedded[4]`
/// (`dll+0x00e510`) for Category `3 / 1` and `3 / 2`.
pub const CONSOLE_COMMAND_BUFFER_BYTES: usize = 0x100;

/// Clean-room representation of Category `0 / 0x0b` (`LoadMap`, `0x170` B)
/// traced across `dll+0x00e140` and `dll+0x00f650`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadMapPayload {
    pub scenario_path: String,
    pub aux_path: String,
    pub map_flags: u8,
    pub player_count: u32,
    pub difficulty: u8,
    pub game_mode_or_seed: u64,
    pub zone_or_mission_index: u16,
    pub has_campaign_variant: bool,
    pub scoring_enabled: bool,
}

/// Clean-room representation of Category `3 / 3` (`SetViewport`, `8` B) traced in
/// `dll+0x00e510` and `dll+0x00e670`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ViewportResizePayload {
    pub width: u32,
    pub height: u32,
}

impl ViewportResizePayload {
    pub const fn aspect_ratio(&self) -> f32 {
        if self.height == 0 {
            16.0 / 9.0
        } else {
            self.width as f32 / self.height as f32
        }
    }
}

/// Clean-room representation of Category `4` (`Theater`, `dll+0x00e5f0` / `dll+0x00e670`)
/// payload word.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TheaterPayload {
    Speed(f32),
    TogglePauseOrStep,
    SeekTick(u32),
}

/// Models the exact stock CU4 gate in Category `0/7` (`dll+0x00eeef`, branch
/// at `dll+0x00ef18`): when a game is in progress (`in_game == true`), the
/// unpatched DLL only sets `g_simulation_should_exit` (`0x1357023`) when
/// `game_options.mode == 1` (Campaign). Non-Campaign modes (mode `2`,
/// Multiplayer/Forge) hang on exit unless `0x00ef18` is patched.
pub const fn allows_quit_in_stock_cu4(in_game: bool, game_options_mode: u8) -> bool {
    !in_game || game_options_mode == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_commands_table_complete() {
        assert_eq!(LIFECYCLE_COMMANDS.len(), 17);
        for (i, spec) in LIFECYCLE_COMMANDS.iter().enumerate() {
            assert_eq!(spec.subtype as usize, i);
            assert_eq!(LifecycleCommand::from_u8(spec.subtype), Some(spec.command));
            assert_eq!(spec.command.spec().handler_rva, spec.handler_rva);
        }
        assert_eq!(LifecycleCommand::from_u8(0x11), None);
    }

    #[test]
    fn stock_cu4_quit_gate_matches_trace() {
        assert!(allows_quit_in_stock_cu4(false, 0));
        assert!(allows_quit_in_stock_cu4(false, 2));
        assert!(allows_quit_in_stock_cu4(true, 1));
        assert!(!allows_quit_in_stock_cu4(true, 2));
    }
}
