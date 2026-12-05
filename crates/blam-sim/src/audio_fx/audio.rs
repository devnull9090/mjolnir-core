//! Two-level `Host[20]` (`BlamAudio` / Wwise) inner vtable catalog, networked
//! impulse sound events (`0x16..=0x18`), and `Host[35]` sound-environment slots.

/// `game_options+0x11` protocol value indicating a live networked host (`docs/re/client_sound_roles.md`).
pub const NETWORKED_HOST_PROTOCOL_ID: u8 = 5;

/// Total live inner Wwise interface vtable slots traced across 30 direct calls
/// (plus 2 pointer-caching helpers at `0x200330` and `0x2f8970` = 32 `Host[20]` sites).
pub const WWISE_INNER_SLOT_COUNT: usize = 17;

/// Descriptor for one inner vtable slot invoked on `Host[20]->slot_0()` (Wwise sound system).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WwiseInnerSlot {
    pub slot: usize,
    pub vtable_offset: usize,
    pub call_site_count: usize,
    pub primary_caller_rva: u32,
    pub role: &'static str,
}

/// All 17 live inner Wwise interface slots traced on CU4.
pub const WWISE_INNER_SLOTS: [WwiseInnerSlot; WWISE_INNER_SLOT_COUNT] = [
    WwiseInnerSlot { slot: 0, vtable_offset: 0x000, call_site_count: 1, primary_caller_rva: 0x002f_97d0, role: "Sound-system reset / teardown" },
    WwiseInnerSlot { slot: 2, vtable_offset: 0x010, call_site_count: 1, primary_caller_rva: 0x001a_e530, role: "Per-frame Wwise update tick" },
    WwiseInnerSlot { slot: 3, vtable_offset: 0x018, call_site_count: 2, primary_caller_rva: 0x002d_42f0, role: "Play attached 3D impulse sound" },
    WwiseInnerSlot { slot: 4, vtable_offset: 0x020, call_site_count: 1, primary_caller_rva: 0x002f_8f50, role: "Play looping / attached sound" },
    WwiseInnerSlot { slot: 5, vtable_offset: 0x028, call_site_count: 4, primary_caller_rva: 0x002d_42f0, role: "Play positional 3D sound" },
    WwiseInnerSlot { slot: 6, vtable_offset: 0x030, call_site_count: 3, primary_caller_rva: 0x002f_9170, role: "Play 2D / UI / Megalo sound" },
    WwiseInnerSlot { slot: 7, vtable_offset: 0x038, call_site_count: 3, primary_caller_rva: 0x002d_42f0, role: "Stop sound / channel" },
    WwiseInnerSlot { slot: 8, vtable_offset: 0x040, call_site_count: 2, primary_caller_rva: 0x002d_5150, role: "Update looping sound parameters" },
    WwiseInnerSlot { slot: 9, vtable_offset: 0x048, call_site_count: 2, primary_caller_rva: 0x002d_5260, role: "Update object emitter / pitch / gain" },
    WwiseInnerSlot { slot: 10, vtable_offset: 0x050, call_site_count: 1, primary_caller_rva: 0x0046_9630, role: "CHUD / HUD sound start" },
    WwiseInnerSlot { slot: 11, vtable_offset: 0x058, call_site_count: 1, primary_caller_rva: 0x0046_9630, role: "CHUD / HUD sound stop / update" },
    WwiseInnerSlot { slot: 12, vtable_offset: 0x060, call_site_count: 1, primary_caller_rva: 0x002f_9550, role: "Dialogue / impulse control" },
    WwiseInnerSlot { slot: 13, vtable_offset: 0x068, call_site_count: 1, primary_caller_rva: 0x002f_9600, role: "Sound class / category gain" },
    WwiseInnerSlot { slot: 14, vtable_offset: 0x070, call_site_count: 3, primary_caller_rva: 0x0025_25f0, role: "Listener / reverb / obstruction update" },
    WwiseInnerSlot { slot: 15, vtable_offset: 0x078, call_site_count: 1, primary_caller_rva: 0x002f_9720, role: "Music / ambience state update" },
    WwiseInnerSlot { slot: 16, vtable_offset: 0x080, call_site_count: 2, primary_caller_rva: 0x0025_c920, role: "Effect-attached sound emitter" },
    WwiseInnerSlot { slot: 20, vtable_offset: 0x0a0, call_site_count: 1, primary_caller_rva: 0x001a_e530, role: "Pre-tick audio frame sync" },
];

/// Network simulation event IDs replicated by `sound_impulse_start` (`0x2d42f0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SoundEventKind {
    /// Simulation event `0x16` (`ScriptedSoundStart`, `recv 0x5838b0`): object-attached 3D impulse sound (`0x5136e0`).
    ObjectAttached = 0x16,
    /// Simulation event `0x17` (`ScriptedSoundStartNonPositional`, `recv 0x5839c0`): non-positional / 2D impulse sound (`0x5135c0`).
    NonSpatialized2D = 0x17,
    /// Simulation event `0x18` (`ScriptedSoundStartUnattached`, `recv 0x583ab0`): unattached world-position 3D impulse sound (`0x5135c0`).
    Positional = 0x18,
}

impl SoundEventKind {
    pub const fn from_event_id(id: u8) -> Option<Self> {
        match id {
            0x16 => Some(Self::ObjectAttached),
            0x17 => Some(Self::NonSpatialized2D),
            0x18 => Some(Self::Positional),
            _ => None,
        }
    }
}

/// Evaluates `sound_impulse_start`'s networked-host replication gate:
/// replicates via sim events `0x16..=0x18` only when `game_options+0x11 == 5`
/// (networked host) and `game_options+0x1da == 0` (not playing a Saved Film).
pub const fn should_replicate_sound_impulse(
    game_options_protocol: u8,
    saved_film_playback_mode: u8,
) -> bool {
    game_options_protocol == NETWORKED_HOST_PROTOCOL_ID && saved_film_playback_mode == 0
}

/// Descriptor for one `Host[35]` (`SoundEnvironment` / Scenario notifier) slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host35SoundEnvSlot {
    pub slot: usize,
    pub vtable_offset: usize,
    pub caller_rva: u32,
    pub role: &'static str,
}

/// All 5 traced `Host[35]` (`+0x118`) sub-vtable slots.
pub const HOST35_SOUND_ENV_SLOTS: [Host35SoundEnvSlot; 5] = [
    Host35SoundEnvSlot { slot: 0, vtable_offset: 0x000, caller_rva: 0x001f_d7a0, role: "Scenario / zone-set notification" },
    Host35SoundEnvSlot { slot: 2, vtable_offset: 0x010, caller_rva: 0x001e_35ef, role: "Sound-environment / cinematic ambience transition" },
    Host35SoundEnvSlot { slot: 3, vtable_offset: 0x018, caller_rva: 0x0021_1830, role: "Active BSP cluster / snde environment update" },
    Host35SoundEnvSlot { slot: 4, vtable_offset: 0x020, caller_rva: 0x0021_1a50, role: "Sound-environment reset / clear" },
    Host35SoundEnvSlot { slot: 5, vtable_offset: 0x028, caller_rva: 0x0001_9b10, role: "Location / reverb zone notification" },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wwise_inner_slots_aligned_and_ordered() {
        assert_eq!(WWISE_INNER_SLOTS.len(), 17);
        let mut prev_slot = None;
        for s in &WWISE_INNER_SLOTS {
            assert_eq!(s.vtable_offset, s.slot * 8);
            if let Some(p) = prev_slot {
                assert!(s.slot > p);
            }
            prev_slot = Some(s.slot);
        }
        assert!(should_replicate_sound_impulse(5, 0));
        assert!(!should_replicate_sound_impulse(5, 2));
        assert!(!should_replicate_sound_impulse(1, 0));
        assert_eq!(SoundEventKind::from_event_id(0x16), Some(SoundEventKind::ObjectAttached));
        assert_eq!(SoundEventKind::from_event_id(0x17), Some(SoundEventKind::NonSpatialized2D));
        assert_eq!(SoundEventKind::from_event_id(0x18), Some(SoundEventKind::Positional));
        assert_eq!(SoundEventKind::from_event_id(0x19), None);
    }

    #[test]
    fn host35_slots_aligned() {
        for s in &HOST35_SOUND_ENV_SLOTS {
            assert_eq!(s.vtable_offset, s.slot * 8);
        }
    }
}
