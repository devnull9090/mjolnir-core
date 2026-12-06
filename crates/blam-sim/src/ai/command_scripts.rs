//! Clean-room Rust model of Halo: Campaign Evolved's command-script (`TLS+0x88`)
//! 4-channel `cs_atom` queue (`0x08e7a0`, `0x7d5080`, `0x1ec`-byte `cs_script_data`).
//!
//! Traced directly from CU4 `HaloSimulation_tag_release.dll`:
//! - `cs_script_data` stride is `0x1ec` bytes (`TLS+0x88`): `+0x0c` HS thread index,
//!   `+0x10` next script index, `+0x14` active byte, `+0x15` abort flag, and four
//!   parallel `0x2c`-byte `cs_atom` channel slots at `+0x24 + channel * 0x2c`
//!   (`+0x24`, `+0x50`, `+0x7c`, `+0xa8`).
//! - `0x7d5080` stores `33` (`0..=0x20`) 12-byte descriptors `{ opcode, channel, lock }`.
//! - `0x08e7a0` (`cs_push_atom`) validates `opcode <= 0x20`, maps it to channel `0..=3`,
//!   zeroes the 40-byte payload, sets `status = -1`, `flags = 3` (blocking) or `1`
//!   (non-blocking), and stores `opcode`.

use super::behaviors::AI_COMBAT_STATUS_ALERT;

/// Exact byte stride of one `cs_script_data` record inside `TLS+0x88` (`command scripts`).
pub const CS_SCRIPT_DATA_SIZE: usize = 0x1ec;

/// Byte size of one `cs_atom` channel slot (`0x08e7f5`: `imul rcx, rax, 0x2c`).
pub const CS_ATOM_SLOT_SIZE: usize = 0x2c;

/// Byte offset of channel 0's `cs_atom` slot inside `cs_script_data` (`0x08e837`).
pub const CS_ATOM_CHANNELS_OFFSET: usize = 0x24;

/// Number of parallel `cs_atom` execution channels per command script (`0..=3`).
pub const CS_ATOM_CHANNEL_COUNT: usize = 4;

/// Total `cs_atom` opcodes validated by `cs_push_atom` (`0x08e7b8`: `cmp r10w, 0x20; ja`).
pub const CS_ATOM_OPCODE_COUNT: usize = 33;

/// `cs_atom.flags` value written by `0x08e7a0` for non-blocking atoms (`r8b == 0`).
pub const CS_ATOM_FLAG_ACTIVE: u8 = 0x01;

/// `cs_atom.flags` value written by `0x08e7a0` for blocking atoms (`r8b != 0`).
pub const CS_ATOM_FLAG_BLOCKING: u8 = 0x03;

/// Maximum exact integer tick count representable with unit decrement in `f32` (`2^24` ticks ~ 77.6 hours at 60 Hz).
pub const MAX_CS_DURATION_TICKS_F32: f32 = 16_777_216.0;

/// Exact byte offsets inside one `0x1ec`-byte `cs_script_data` datum (`TLS+0x88`).
pub mod cs_script_offsets {
    /// Owning HaloScript thread index (`i32`, tested in `0x1d54db`).
    pub const HS_THREAD_INDEX: usize = 0x00c;
    /// Next queued command script datum index on this actor (`i32`, `-1` terminator).
    pub const NEXT_SCRIPT_INDEX: usize = 0x010;
    /// Active/running flag byte (`0x1d5523`).
    pub const ACTIVE: usize = 0x014;
    /// Aborted flag byte (`0x08e8f6`).
    pub const ABORTED: usize = 0x015;
    /// Channel 0 (`Movement` / body / primary action) `cs_atom` slot (`0x2c` B).
    pub const CHANNEL_MOVEMENT: usize = 0x024;
    /// Channel 1 (`Combat` / aim / posture / grenade / melee) `cs_atom` slot (`0x2c` B).
    pub const CHANNEL_COMBAT: usize = 0x050;
    /// Channel 2 (`Vocal` / sound / dialogue) `cs_atom` slot (`0x2c` B).
    pub const CHANNEL_VOCAL: usize = 0x07c;
    /// Channel 3 (`Pause` / meta sleep) `cs_atom` slot (`0x2c` B).
    pub const CHANNEL_PAUSE: usize = 0x0a8;
    /// Spline attachment datum index written by `cs_attach_to_spline` (`0x1d28fa`).
    pub const SPLINE_INDEX: usize = 0x1e8;
}

/// The 4 parallel command-script atom channels defined by `0x7d5080`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CsAtomChannel {
    /// Channel 0 (`+0x24`): locomotion, flight, jumping, approach, custom animation, turret.
    Movement = 0,
    /// Channel 1 (`+0x50`): grenades, equipment, actions, death, melee/smash.
    Combat = 1,
    /// Channel 2 (`+0x7c`): vocalizations and sound playback.
    Vocal = 2,
    /// Channel 3 (`+0xa8`): script pause / wait.
    Pause = 3,
}

impl CsAtomChannel {
    /// Converts a raw channel integer (`0..=3`) into a [`CsAtomChannel`].
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Movement),
            1 => Some(Self::Combat),
            2 => Some(Self::Vocal),
            3 => Some(Self::Pause),
            _ => None,
        }
    }

    /// Byte offset of this channel's `0x2c`-byte `cs_atom` slot inside `cs_script_data`.
    pub const fn byte_offset(self) -> usize {
        CS_ATOM_CHANNELS_OFFSET + (self as usize) * CS_ATOM_SLOT_SIZE
    }
}

/// Metadata entry matching one 12-byte record in CU4 `0x7d5080`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsAtomSpec {
    pub opcode: u8,
    pub channel: CsAtomChannel,
    /// Third `i32` in `0x7d5080` (`1` for atoms taking movement/posture hold).
    pub movement_lock: bool,
    /// Primary HaloScript `cs_*` evaluator name verified to emit this opcode (`None` if untraced).
    pub hs_name: Option<&'static str>,
}

/// Complete 33-entry `cs_atom` table verified directly from CU4 `0x7d5080` and `0x1d0210..0x1df090`.
pub const CS_ATOM_SPECS: [CsAtomSpec; CS_ATOM_OPCODE_COUNT] = [
    CsAtomSpec { opcode: 0x00, channel: CsAtomChannel::Pause, movement_lock: true, hs_name: Some("cs_pause") },
    CsAtomSpec { opcode: 0x01, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_go_to") },
    CsAtomSpec { opcode: 0x02, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_go_by") },
    CsAtomSpec { opcode: 0x03, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_go_to_and_face") },
    CsAtomSpec { opcode: 0x04, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_go_to_and_posture") },
    CsAtomSpec { opcode: 0x05, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_move_in_direction") },
    CsAtomSpec { opcode: 0x06, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_move_towards") },
    CsAtomSpec { opcode: 0x07, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_move_towards_point") },
    CsAtomSpec { opcode: 0x08, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_grenade") },
    CsAtomSpec { opcode: 0x09, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_use_equipment") },
    CsAtomSpec { opcode: 0x0a, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_go_to_vehicle") },
    CsAtomSpec { opcode: 0x0b, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_jump") },
    CsAtomSpec { opcode: 0x0c, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_jump_to_point") },
    CsAtomSpec { opcode: 0x0d, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: None },
    CsAtomSpec { opcode: 0x0e, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_action") },
    CsAtomSpec { opcode: 0x0f, channel: CsAtomChannel::Vocal, movement_lock: false, hs_name: Some("cs_vocalize") },
    CsAtomSpec { opcode: 0x10, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_die") },
    CsAtomSpec { opcode: 0x11, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: None },
    CsAtomSpec { opcode: 0x12, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_fly_to") },
    CsAtomSpec { opcode: 0x13, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_fly_by") },
    CsAtomSpec { opcode: 0x14, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_fly_to_and_face") },
    CsAtomSpec { opcode: 0x15, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_fly_to_object_marker") },
    CsAtomSpec { opcode: 0x16, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: None },
    CsAtomSpec { opcode: 0x17, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_approach") },
    CsAtomSpec { opcode: 0x18, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_deploy_turret") },
    CsAtomSpec { opcode: 0x19, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: Some("cs_custom_animation") },
    CsAtomSpec { opcode: 0x1a, channel: CsAtomChannel::Vocal, movement_lock: false, hs_name: Some("cs_play_sound") },
    CsAtomSpec { opcode: 0x1b, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_melee_direction") },
    CsAtomSpec { opcode: 0x1c, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: Some("cs_smash_direction") },
    CsAtomSpec { opcode: 0x1d, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_swarm_to") },
    CsAtomSpec { opcode: 0x1e, channel: CsAtomChannel::Movement, movement_lock: true, hs_name: Some("cs_swarm_from") },
    CsAtomSpec { opcode: 0x1f, channel: CsAtomChannel::Movement, movement_lock: false, hs_name: None },
    CsAtomSpec { opcode: 0x20, channel: CsAtomChannel::Combat, movement_lock: false, hs_name: None },
];

/// Returns the CU4 [`CsAtomSpec`] for `opcode` (`0..=32`), or `None` if out of range.
pub const fn cs_atom_spec(opcode: u8) -> Option<&'static CsAtomSpec> {
    if (opcode as usize) < CS_ATOM_OPCODE_COUNT {
        Some(&CS_ATOM_SPECS[opcode as usize])
    } else {
        None
    }
}

/// Exact `0x2c`-byte binary layout of one `cs_atom` slot inside `cs_script_data` (`0x08e7a0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct CsAtomSlot {
    /// Atom opcode (`0..=0x20`).
    pub opcode: u8,
    /// Bit `0` = active (`0x01`); bit `1` = blocking (`0x02`), so blocking writes `0x03`.
    pub flags: u8,
    /// Execution status / tick countdown (`-1` on fresh push).
    pub status: i16,
    /// Zero-initialized 40-byte per-opcode parameter payload (`+0x04..+0x2c`).
    pub payload: [u8; 40],
}

impl Default for CsAtomSlot {
    fn default() -> Self {
        Self {
            opcode: 0,
            flags: 0,
            status: 0,
            payload: [0u8; 40],
        }
    }
}

impl CsAtomSlot {
    /// Returns `true` when this channel slot holds an active atom (`flags & 1 != 0`).
    pub const fn is_active(&self) -> bool {
        (self.flags & CS_ATOM_FLAG_ACTIVE) != 0
    }

    /// Returns `true` when this channel slot blocks the owning HaloScript thread (`flags == 3`).
    pub const fn is_blocking(&self) -> bool {
        (self.flags & CS_ATOM_FLAG_BLOCKING) == CS_ATOM_FLAG_BLOCKING
    }

    /// Reads the leading `f32` duration/timer payload (`payload[0..4]`, written by `0x142991`).
    pub fn duration_ticks_f32(&self) -> f32 {
        f32::from_le_bytes([
            self.payload[0],
            self.payload[1],
            self.payload[2],
            self.payload[3],
        ])
    }

    /// Writes the leading `f32` duration/timer payload (`payload[0..4]`), clamped to
    /// `[0.0, MAX_CS_DURATION_TICKS_F32]` so `f32` unit decrement can never ULP-stall.
    pub fn set_duration_ticks_f32(&mut self, ticks: f32) {
        let safe = if ticks.is_finite() && ticks > 0.0 {
            ticks.min(MAX_CS_DURATION_TICKS_F32)
        } else {
            0.0
        };
        self.payload[0..4].copy_from_slice(&safe.to_le_bytes());
    }
}

/// Abort policy flags configured by `cs_abort_on_*` HaloScript functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CsAbortPolicy {
    pub abort_on_alert: bool,
    pub abort_on_damage: bool,
    pub abort_on_vehicle_exit: bool,
    /// Minimum combat status level that aborts the script (`None` = disabled).
    pub abort_on_combat_status: Option<u8>,
}

/// Executable clean-room model of one actor's active command script (`0x1ec`-byte `cs_script_data`).
#[derive(Debug, Clone, PartialEq)]
pub struct CommandScriptState {
    pub hs_thread_index: i32,
    pub active: bool,
    pub aborted: bool,
    pub abort_policy: CsAbortPolicy,
    /// Four parallel `cs_atom` channels (`0` Movement, `1` Combat, `2` Vocal, `3` Pause).
    pub channels: [CsAtomSlot; CS_ATOM_CHANNEL_COUNT],
    /// Tracks whether each active channel uses a timed countdown (`duration_ticks: Some(_)`),
    /// distinguishing `Some(0)` (finishes on next tick) from untimed `None` atoms.
    channel_timed: [bool; CS_ATOM_CHANNEL_COUNT],
}

impl CommandScriptState {
    /// Creates an active command script bound to `hs_thread_index`.
    pub fn new(hs_thread_index: i32) -> Self {
        Self {
            hs_thread_index,
            active: true,
            aborted: false,
            abort_policy: CsAbortPolicy::default(),
            channels: [CsAtomSlot::default(); CS_ATOM_CHANNEL_COUNT],
            channel_timed: [false; CS_ATOM_CHANNEL_COUNT],
        }
    }

    /// Mirrors `cs_push_atom` (`0x08e7a0`): validates `opcode <= 0x20`, maps it to its
    /// CU4 channel (`0..=3`), resets the 40-byte payload, sets `status = -1`, and marks
    /// `flags = 0x03` (blocking) or `0x01` (non-blocking).
    ///
    /// Returns the assigned [`CsAtomChannel`] on success, or `None` if `opcode > 0x20`
    /// or the script is inactive/aborted.
    pub fn push_atom(
        &mut self,
        opcode: u8,
        blocking: bool,
        duration_ticks: Option<u16>,
    ) -> Option<CsAtomChannel> {
        if !self.active || self.aborted {
            return None;
        }
        let spec = cs_atom_spec(opcode)?;
        let ch = spec.channel as usize;
        let slot = &mut self.channels[ch];
        *slot = CsAtomSlot {
            opcode,
            flags: if blocking {
                CS_ATOM_FLAG_BLOCKING
            } else {
                CS_ATOM_FLAG_ACTIVE
            },
            status: -1,
            payload: [0u8; 40],
        };
        if let Some(ticks) = duration_ticks {
            slot.set_duration_ticks_f32(ticks as f32);
            self.channel_timed[ch] = true;
        } else {
            self.channel_timed[ch] = false;
        }
        Some(spec.channel)
    }

    /// Returns `true` if any active channel holds a blocking atom (`flags == 0x03`).
    pub fn is_thread_blocked(&self) -> bool {
        self.active && !self.aborted && self.channels.iter().any(CsAtomSlot::is_blocking)
    }

    /// Returns `true` if any channel currently holds an active atom.
    pub fn has_active_atom(&self) -> bool {
        self.active && !self.aborted && self.channels.iter().any(CsAtomSlot::is_active)
    }

    /// Evaluates `cs_abort_on_*` triggers; if triggered, aborts the script and clears
    /// all 4 channel slots. `abort_on_alert` triggers at `combat_status >= AI_COMBAT_STATUS_ALERT`
    /// (`2`), matching [`super::behaviors::select_top_level_behavior`].
    pub fn check_abort(&mut self, took_damage: bool, combat_status: u8, exited_vehicle: bool) -> bool {
        if !self.active || self.aborted {
            return self.aborted;
        }
        let hit_alert = self.abort_policy.abort_on_alert && combat_status >= AI_COMBAT_STATUS_ALERT;
        let hit_damage = self.abort_policy.abort_on_damage && took_damage;
        let hit_vehicle = self.abort_policy.abort_on_vehicle_exit && exited_vehicle;
        let hit_status = self
            .abort_policy
            .abort_on_combat_status
            .is_some_and(|min_cs| combat_status >= min_cs);
        if hit_alert || hit_damage || hit_vehicle || hit_status {
            self.aborted = true;
            self.active = false;
            self.channels = [CsAtomSlot::default(); CS_ATOM_CHANNEL_COUNT];
            self.channel_timed = [false; CS_ATOM_CHANNEL_COUNT];
            return true;
        }
        false
    }

    /// Advances all 4 active atom channels by one simulation tick (`1/60 s`).
    ///
    /// Timed atoms (pushed with `duration_ticks: Some(_)`, including `Some(0)`)
    /// decrement by `1.0` tick and clear when reaching `<= 0.0` (or if a corrupted
    /// non-finite duration was written directly into `payload[0..4]`). Returns the
    /// number of channels that completed on this tick.
    pub fn tick(&mut self) -> usize {
        if !self.active || self.aborted {
            return 0;
        }
        let mut completed = 0usize;
        for (ch, slot) in self.channels.iter_mut().enumerate() {
            if !slot.is_active() {
                self.channel_timed[ch] = false;
                continue;
            }
            if slot.status < 0 {
                slot.status = 0;
            }
            if self.channel_timed[ch] {
                let rem = slot.duration_ticks_f32();
                if !rem.is_finite() || rem <= 1.0 {
                    *slot = CsAtomSlot::default();
                    self.channel_timed[ch] = false;
                    completed += 1;
                } else {
                    let capped = rem.min(MAX_CS_DURATION_TICKS_F32);
                    let next = ((capped as f64) - 1.0).max(0.0) as f32;
                    slot.set_duration_ticks_f32(next);
                }
            }
        }
        completed
    }

    /// Explicitly finishes the atom on `channel` (for arrival/completion callbacks).
    /// Returns `false` if the script is inactive/aborted or `channel` has no active atom.
    pub fn complete_channel(&mut self, channel: CsAtomChannel) -> bool {
        if !self.active || self.aborted {
            return false;
        }
        let ch = channel as usize;
        let slot = &mut self.channels[ch];
        if slot.is_active() {
            *slot = CsAtomSlot::default();
            self.channel_timed[ch] = false;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn cs_atom_slot_and_table_match_cu4_0x7d5080() {
        assert_eq!(size_of::<CsAtomSlot>(), CS_ATOM_SLOT_SIZE);
        assert_eq!(offset_of!(CsAtomSlot, opcode), 0x00);
        assert_eq!(offset_of!(CsAtomSlot, flags), 0x01);
        assert_eq!(offset_of!(CsAtomSlot, status), 0x02);
        assert_eq!(offset_of!(CsAtomSlot, payload), 0x04);
        assert_eq!(CS_ATOM_SPECS.len(), CS_ATOM_OPCODE_COUNT);
        assert_eq!(CsAtomChannel::Movement.byte_offset(), cs_script_offsets::CHANNEL_MOVEMENT);
        assert_eq!(CsAtomChannel::Combat.byte_offset(), cs_script_offsets::CHANNEL_COMBAT);
        assert_eq!(CsAtomChannel::Vocal.byte_offset(), cs_script_offsets::CHANNEL_VOCAL);
        assert_eq!(CsAtomChannel::Pause.byte_offset(), cs_script_offsets::CHANNEL_PAUSE);
        for (i, spec) in CS_ATOM_SPECS.iter().enumerate() {
            assert_eq!(spec.opcode as usize, i);
        }
        assert_eq!(cs_atom_spec(0x00).unwrap().channel, CsAtomChannel::Pause);
        assert_eq!(cs_atom_spec(0x01).unwrap().channel, CsAtomChannel::Movement);
        assert_eq!(cs_atom_spec(0x08).unwrap().channel, CsAtomChannel::Combat);
        assert_eq!(cs_atom_spec(0x1a).unwrap().channel, CsAtomChannel::Vocal);
        assert!(cs_atom_spec(0x21).is_none());
    }

    #[test]
    fn parallel_channels_block_tick_zero_duration_and_abort() {
        let mut cs = CommandScriptState::new(42);
        cs.abort_policy.abort_on_damage = true;

        // Zero-tick timed atom (cs_pause 0) finishes cleanly on the first tick instead of deadlocking.
        assert_eq!(cs.push_atom(0x00, true, Some(0)), Some(CsAtomChannel::Pause));
        assert!(cs.is_thread_blocked());
        assert_eq!(cs.tick(), 1);
        assert!(!cs.is_thread_blocked());

        // Corrupted NaN duration on a timed channel clears safely on tick.
        assert_eq!(cs.push_atom(0x00, true, Some(5)), Some(CsAtomChannel::Pause));
        cs.channels[3].payload[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(cs.tick(), 1);
        assert!(!cs.is_thread_blocked());

        // Huge finite duration is capped so it strictly decreases every tick.
        assert_eq!(cs.push_atom(0x00, true, Some(10)), Some(CsAtomChannel::Pause));
        cs.channels[3].payload[0..4].copy_from_slice(&1e12_f32.to_le_bytes());
        assert_eq!(cs.tick(), 0);
        assert!(cs.channels[3].duration_ticks_f32() < MAX_CS_DURATION_TICKS_F32);
        assert!(cs.complete_channel(CsAtomChannel::Pause));

        // Movement (ch 0) + Vocal (ch 2) run concurrently without clobbering each other.
        assert_eq!(cs.push_atom(0x01, true, None), Some(CsAtomChannel::Movement));
        assert_eq!(cs.push_atom(0x1a, false, Some(2)), Some(CsAtomChannel::Vocal));
        assert!(cs.is_thread_blocked());
        assert_eq!(cs.channels[0].flags, CS_ATOM_FLAG_BLOCKING);
        assert_eq!(cs.channels[2].flags, CS_ATOM_FLAG_ACTIVE);

        assert_eq!(cs.tick(), 0);
        assert_eq!(cs.tick(), 1);
        assert!(!cs.channels[2].is_active());
        assert!(cs.is_thread_blocked());

        assert!(cs.complete_channel(CsAtomChannel::Movement));
        assert!(!cs.is_thread_blocked());

        // Damage triggers abort_on_damage; inactive script rejects push_atom & complete_channel.
        assert_eq!(cs.push_atom(0x00, true, Some(30)), Some(CsAtomChannel::Pause));
        assert!(cs.check_abort(true, 1, false));
        assert!(!cs.active);
        assert!(!cs.has_active_atom());
        assert_eq!(cs.push_atom(0x01, true, None), None);
        assert!(!cs.complete_channel(CsAtomChannel::Pause));
    }
}
