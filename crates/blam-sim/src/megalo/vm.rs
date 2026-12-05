//! Megalo bytecode VM tables (106 actions, 17 conditions, 6 trigger execution
//! modes, 7 entry points) and the 28-byte UE5 incident payload (`0x406560`).

use super::rvas::vm as rva;

/// Total 1-based action opcodes accepted by `0x399110` (`1..=106`).
pub const MEGALO_ACTION_COUNT: usize = 106;

/// Total 1-based condition opcodes accepted by `0x39e640` (`1..=17`).
pub const MEGALO_CONDITION_COUNT: usize = 17;

/// The 6 compiled-out / empty 1-based Megalo action opcodes jumping to `0x39bbe4`.
pub const MEGALO_EMPTY_ACTION_IDS: [u8; 6] = [18, 26, 32, 88, 102, 103];

/// Descriptor for one Megalo action opcode (`1..=106`, jump table `0x39bc3c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MegaloActionSpec {
    /// 1-based opcode stored at `[action + 0x10]`.
    pub opcode: u8,
    /// CU4 handler RVA from jump table `0x39bc3c[opcode - 1]`.
    pub handler_rva: u32,
    /// `true` if the opcode jumps to the shared empty no-op target (`0x39bbe4`).
    pub is_noop: bool,
    /// `true` for the MCC/HCE-era extensions (`99..=106`).
    pub is_mcc_extension: bool,
    /// Short name for traced notable/extension actions (empty for standard Reach ops).
    pub note: &'static str,
}

const fn act(opcode: u8, handler_rva: u32) -> MegaloActionSpec {
    MegaloActionSpec {
        opcode,
        handler_rva,
        is_noop: handler_rva == rva::ACTION_NOOP_TARGET,
        is_mcc_extension: opcode >= 99,
        note: "",
    }
}

const fn act_named(opcode: u8, handler_rva: u32, note: &'static str) -> MegaloActionSpec {
    MegaloActionSpec {
        opcode,
        handler_rva,
        is_noop: handler_rva == rva::ACTION_NOOP_TARGET,
        is_mcc_extension: opcode >= 99,
        note,
    }
}

/// All 106 CU4 Megalo action handlers (`1..=106`) traced verbatim from `0x39bc3c`.
pub const MEGALO_ACTIONS: [MegaloActionSpec; MEGALO_ACTION_COUNT] = [
    act(1, 0x39917d),
    act(2, 0x399187),
    act(3, 0x399191),
    act(4, 0x399209),
    act(5, 0x399231),
    act(6, 0x39928c),
    act(7, 0x3992ae),
    act(8, 0x3992d0),
    act(9, 0x399379),
    act(10, 0x399383),
    act(11, 0x39938d),
    act(12, 0x399404),
    act(13, 0x399426),
    act(14, 0x399457),
    act(15, 0x39949a),
    act(16, 0x3994de),
    act(17, 0x3994e8),
    act_named(18, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act(19, 0x39950c),
    act(20, 0x3995b7),
    act_named(21, 0x3996fc, "end_round"),
    act(22, 0x399710),
    act(23, 0x39976f),
    act(24, 0x399779),
    act(25, 0x3997f7),
    act_named(26, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act(27, 0x39984a),
    act(28, 0x3999bc),
    act(29, 0x399a57),
    act(30, 0x399ae1),
    act(31, 0x399b71),
    act_named(32, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act(33, 0x399c01),
    act(34, 0x399c0b),
    act(35, 0x399c25),
    act(36, 0x399c90),
    act(37, 0x399cb4),
    act(38, 0x399d0b),
    act(39, 0x399d4f),
    act(40, 0x399dce),
    act(41, 0x399e8c),
    act(42, 0x399f3c),
    act(43, 0x39a009),
    act(44, 0x39a082),
    act(45, 0x39a0d0),
    act(46, 0x39a0da),
    act(47, 0x39a14e),
    act(48, 0x39a1c2),
    act(49, 0x39a23e),
    act(50, 0x39a2a0),
    act(51, 0x39a329),
    act(52, 0x39a3c3),
    act(53, 0x39a40c),
    act(54, 0x39a4d4),
    act(55, 0x39a542),
    act(56, 0x39a620),
    act(57, 0x39a6b6),
    act(58, 0x39a749),
    act(59, 0x39a7db),
    act(60, 0x39a8b7),
    act(61, 0x39a8c1),
    act(62, 0x39a9c8),
    act(63, 0x39aa1a),
    act(64, 0x39aa4a),
    act(65, 0x39abc1),
    act(66, 0x39abcb),
    act(67, 0x39ac5f),
    act(68, 0x39ad6c),
    act(69, 0x39aece),
    act(70, 0x39af07),
    act(71, 0x39afc5),
    act(72, 0x39b017),
    act(73, 0x39b0d5),
    act(74, 0x39b131),
    act(75, 0x39b262),
    act(76, 0x39b278),
    act(77, 0x39b297),
    act(78, 0x39b2a1),
    act(79, 0x39b2da),
    act(80, 0x39b3cf),
    act(81, 0x39b48d),
    act(82, 0x39b497),
    act(83, 0x39b508),
    act(84, 0x39b5ee),
    act(85, 0x39b678),
    act(86, 0x39b6ea),
    act(87, 0x39b79e),
    act_named(88, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act(89, 0x39b7a8),
    act(90, 0x39b7f7),
    act(91, 0x39b83c),
    act(92, 0x39b846),
    act(93, 0x39b850),
    act(94, 0x39b85a),
    act(95, 0x39b8fa),
    act(96, 0x39b904),
    act(97, 0x39b90e),
    act(98, 0x39b943),
    act_named(99, 0x39b965, "inline_trigger"),
    act_named(100, 0x39b97e, "hs_execute_script"),
    act_named(101, 0x39ba03, "player_button_pressed"),
    act_named(102, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act_named(103, rva::ACTION_NOOP_TARGET, "empty_noop"),
    act_named(104, 0x39bb21, "player_set_spawn_vehicle"),
    act_named(105, 0x39bb3f, "team_set_spawn_vehicle"),
    act_named(106, 0x39bbcc, "object_set_hidden"),
];

/// Descriptor for one Megalo condition opcode (`1..=17`, jump table `0x39ecf4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MegaloConditionSpec {
    pub opcode: u8,
    pub handler_rva: u32,
    pub name: &'static str,
}

/// All 17 CU4 Megalo conditions (`1..=17`) traced verbatim from `0x39ecf4`.
pub const MEGALO_CONDITIONS: [MegaloConditionSpec; MEGALO_CONDITION_COUNT] = [
    MegaloConditionSpec { opcode: 1, handler_rva: 0x39e685, name: "compare" },
    MegaloConditionSpec { opcode: 2, handler_rva: 0x39e695, name: "object_in_boundary" },
    MegaloConditionSpec { opcode: 3, handler_rva: 0x39e80f, name: "player_killer_type" },
    MegaloConditionSpec { opcode: 4, handler_rva: 0x39e8ac, name: "team_has_alliance_status" },
    MegaloConditionSpec { opcode: 5, handler_rva: 0x39e910, name: "timer_is_zero" },
    MegaloConditionSpec { opcode: 6, handler_rva: 0x39e945, name: "object_is_of_type" },
    MegaloConditionSpec { opcode: 7, handler_rva: 0x39e9ab, name: "team_has_players" },
    MegaloConditionSpec { opcode: 8, handler_rva: 0x39ea21, name: "object_is_out_of_bounds" },
    MegaloConditionSpec { opcode: 9, handler_rva: 0x39ea31, name: "player_is_fireteam_leader" },
    MegaloConditionSpec { opcode: 10, handler_rva: 0x39ea3e, name: "player_assisted_kill_of" },
    MegaloConditionSpec { opcode: 11, handler_rva: 0x39ead3, name: "object_has_label" },
    MegaloConditionSpec { opcode: 12, handler_rva: 0x39eb54, name: "player_is_not_respawning" },
    MegaloConditionSpec { opcode: 13, handler_rva: 0x39ebb1, name: "equipment_in_use" },
    MegaloConditionSpec { opcode: 14, handler_rva: 0x39ec23, name: "player_is_spartan" },
    MegaloConditionSpec { opcode: 15, handler_rva: 0x39ec46, name: "player_is_elite" },
    MegaloConditionSpec { opcode: 16, handler_rva: 0x39ec66, name: "player_is_monitor" },
    MegaloConditionSpec { opcode: 17, handler_rva: 0x39ec84, name: "in_forge_mode" },
];

/// All 6 live trigger execution modes (`0..=5`) in `0x39ed40` (jump table `0x39f120`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TriggerExecutionMode {
    Normal = 0,
    ForEachPlayer = 1,
    ForEachPlayerRandomly = 2,
    ForEachTeam = 3,
    ForEachObject = 4,
    ForEachObjectWithLabel = 5,
}

impl TriggerExecutionMode {
    pub const fn handler_rva(self) -> u32 {
        match self {
            Self::Normal => 0x39ef25,
            Self::ForEachPlayer => 0x39ed79,
            Self::ForEachPlayerRandomly => 0x39ee0b,
            Self::ForEachTeam => 0x39efe5,
            Self::ForEachObject => 0x39ef32,
            Self::ForEachObjectWithLabel => 0x39f03b,
        }
    }

    /// Offset inside game-engine globals (`TLS+0x38`) where the runner stores
    /// the current iteration handle (`+0x1bc` object, `+0x1c0` player, `+0x1c4` team).
    pub const fn tls_cursor_offset(self) -> Option<usize> {
        match self {
            Self::Normal => None,
            Self::ForEachPlayer | Self::ForEachPlayerRandomly => Some(0x1c0),
            Self::ForEachTeam => Some(0x1c4),
            Self::ForEachObject | Self::ForEachObjectWithLabel => Some(0x1bc),
        }
    }
}

/// The 7 Megalo script entry points dispatched by `0x404530`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MegaloEntryPoint {
    Init = 0,
    LocalInit = 1,
    HostMigration = 2,
    DoubleHostMigration = 3,
    ObjectDeath = 4,
    Local = 5,
    Pregame = 6,
}

impl MegaloEntryPoint {
    /// Byte offset of this entry point's 12-byte trigger header inside the
    /// Megalo script struct (`script + 8 + entry_idx * 12`, `0x404568..0x40457d`).
    pub const fn script_header_offset(self) -> usize {
        8 + (self as usize) * 12
    }
}

/// 28-byte incident payload constructed by `0x406560` and passed to UE5 via
/// `Host[23]` (`+0xb8`, `BlamEffect`) → `vtable[4]` (`+0x20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct BlamIncidentPayload {
    pub incident_string_id: u32,
    pub cause_player_index: i32,
    pub cause_object_handle: u32,
    pub effect_player_index: i32,
    pub effect_object_handle: u32,
    pub value: i32,
    pub flags: u16,
    pub cause_team: u8,
    pub effect_team: u8,
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;

    #[test]
    fn megalo_actions_and_conditions_match_cu4() {
        assert_eq!(MEGALO_ACTIONS.len(), 106);
        let mut empty_ids = Vec::new();
        for (i, a) in MEGALO_ACTIONS.iter().enumerate() {
            assert_eq!(a.opcode as usize, i + 1);
            assert_ne!(a.handler_rva, 0);
            if a.is_noop {
                empty_ids.push(a.opcode);
            }
        }
        assert_eq!(empty_ids.as_slice(), &MEGALO_EMPTY_ACTION_IDS);
        assert_eq!(MEGALO_ACTIONS.iter().filter(|a| !a.is_noop).count(), 100);
        assert_eq!(MEGALO_ACTIONS[99].note, "hs_execute_script");
        assert_eq!(MEGALO_ACTIONS[103].note, "player_set_spawn_vehicle");
        assert_eq!(MEGALO_ACTIONS[105].note, "object_set_hidden");

        assert_eq!(MEGALO_CONDITIONS.len(), 17);
        for (i, c) in MEGALO_CONDITIONS.iter().enumerate() {
            assert_eq!(c.opcode as usize, i + 1);
        }
        assert_eq!(MEGALO_CONDITIONS[16].name, "in_forge_mode");
    }

    #[test]
    fn incident_payload_layout_matches_406560() {
        assert_eq!(size_of::<BlamIncidentPayload>(), 28);
        assert_eq!(offset_of!(BlamIncidentPayload, incident_string_id), 0x00);
        assert_eq!(offset_of!(BlamIncidentPayload, cause_player_index), 0x04);
        assert_eq!(offset_of!(BlamIncidentPayload, cause_object_handle), 0x08);
        assert_eq!(offset_of!(BlamIncidentPayload, effect_player_index), 0x0c);
        assert_eq!(offset_of!(BlamIncidentPayload, effect_object_handle), 0x10);
        assert_eq!(offset_of!(BlamIncidentPayload, value), 0x14);
        assert_eq!(offset_of!(BlamIncidentPayload, flags), 0x18);
        assert_eq!(offset_of!(BlamIncidentPayload, cause_team), 0x1a);
        assert_eq!(offset_of!(BlamIncidentPayload, effect_team), 0x1b);
    }

    #[test]
    fn trigger_modes_and_entry_point_offsets() {
        assert_eq!(TriggerExecutionMode::Normal.handler_rva(), 0x39ef25);
        assert_eq!(TriggerExecutionMode::ForEachPlayer.tls_cursor_offset(), Some(0x1c0));
        assert_eq!(TriggerExecutionMode::ForEachTeam.tls_cursor_offset(), Some(0x1c4));
        assert_eq!(TriggerExecutionMode::ForEachObjectWithLabel.tls_cursor_offset(), Some(0x1bc));
        assert_eq!(MegaloEntryPoint::Init.script_header_offset(), 8);
        assert_eq!(MegaloEntryPoint::Pregame.script_header_offset(), 80);
    }
}
