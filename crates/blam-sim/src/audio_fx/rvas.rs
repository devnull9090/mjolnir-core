//! Verified CU4 RVAs for Wwise audio (`Host[20]`), sound environments
//! (`Host[35]`), visual effects (`Host[23]`), and rumble (`TLS+0x278`) across
//! `HaloSimulation_tag_release.dll` and `HaloCampaignEvolved.exe`.

/// Simulation DLL RVAs (`HaloSimulation_tag_release.dll`, base `0x1_8000_0000`).
pub mod dll {
    /// Sync host gate (`Host[16]` `IsSyncActive()`) gating all audio/FX host calls.
    pub const GET_ACTIVE_HOST_FOR_SYNC: u32 = 0x0000_cdc0;

    /// Core impulse sound entrypoint (`Host[20]->slot_0()` + net events `0x16..=0x18`).
    pub const SOUND_IMPULSE_START: u32 = 0x002d_42f0;
    /// `snd!` tag gate (bit 3, skip fraction, promotion).
    pub const SOUND_TAG_CAN_PLAY: u32 = 0x002d_af10;
    /// HS evaluator for `sound_impulse_start`.
    pub const HS_SOUND_IMPULSE_START: u32 = 0x001e_97f0;

    /// Networked host sound impulse senders (`0x16` attached; `0x17` 2D & `0x18` unattached 3D).
    pub const NET_SEND_SOUND_IMPULSE_ATTACHED: u32 = 0x0051_36e0;
    pub const NET_SEND_SOUND_IMPULSE_UNATTACHED: u32 = 0x0051_35c0;
    /// Client simulation event receive handlers (`0x16` attached, `0x17` 2D, `0x18` unattached 3D).
    pub const NET_RECV_SOUND_EVENT_16: u32 = 0x0058_38b0;
    pub const NET_RECV_SOUND_EVENT_17: u32 = 0x0058_39c0;
    pub const NET_RECV_SOUND_EVENT_18: u32 = 0x0058_3ab0;

    /// Visual effect & light TLS data-array constructors.
    pub const EFFECT_ARRAY_INIT: u32 = 0x0025_8ff5;
    pub const EFFECT_EVENT_ARRAY_INIT: u32 = 0x0025_90fe;
    pub const EFFECT_LOCATION_ARRAY_INIT: u32 = 0x0025_91ef;
    pub const LIGHTS_ARRAY_INIT: u32 = 0x0059_cc82;
    /// `effect_new` core pushing to `Host[23]` slot 7 (`+0x38`).
    pub const EFFECT_NEW_CORE: u32 = 0x002f_abb0;
    /// End-of-tick `Host[23]->FlushEffects()` (`slot 15`, `+0x78`).
    pub const FLUSH_EFFECTS_CALLSITE: u32 = 0x001a_f3b7;

    /// Rumble (`TLS+0x278`, `0x7ac` B = 4 × `0x1e8` B + header).
    pub const RUMBLE_INIT: u32 = 0x0033_c020;
    pub const RUMBLE_RESET: u32 = 0x0033_c0d0;
    pub const RUMBLE_UPDATE_A: u32 = 0x0033_cac0;
    pub const RUMBLE_UPDATE_B: u32 = 0x0033_ce50;
    /// Resolves `"XInputGetState"` (`0x1147908`) and `"XInputSetState"` (`0x11511a0`) from `[0x2c34598]`.
    pub const INPUT_XINPUT_INIT: u32 = 0x001a_8e20;
    /// Applies profile vibration/trigger gates (`0x171fea0`) and writes 4 `u16` channels to `0x182d182 + user*8`.
    pub const INPUT_SET_RUMBLE: u32 = 0x001a_9610;
    /// Mutes on pause/UI/cinematic gates and dispatches `XInputSetState(user, {low, high})`.
    pub const INPUT_FLUSH_RUMBLE: u32 = 0x001a_9750;
    /// Loaded XInput DLL module handle (`HMODULE`).
    pub const GLOBAL_XINPUT_MODULE: u32 = 0x02c3_4598;
    /// Resolved `XInputGetState` function pointer.
    pub const GLOBAL_XINPUT_GET_STATE: u32 = 0x0114_7908;
    /// Resolved `XInputSetState` function pointer called by `0x1a9831`.
    pub const GLOBAL_XINPUT_SET_STATE: u32 = 0x0115_11a0;
    /// Per-user 4-channel `u16` rumble staging table (`4 × 8` B: low, high, left trigger, right trigger).
    pub const GLOBAL_RUMBLE_OUTPUT_TABLE: u32 = 0x0182_d182;
    /// Global rumble suppression flag byte written by `HS[1327] input_suppress_rumble`.
    pub const GLOBAL_INPUT_SUPPRESS_RUMBLE: u32 = 0x0182_ccb5;
    pub const HS_INPUT_SUPPRESS_RUMBLE: u32 = 0x001e_ddb0;
    pub const HS_PLAYER_EFFECT_SET_MAX_RUMBLE: u32 = 0x001e_c800;
    pub const HS_PLAYER_EFFECT_SET_MAX_RUMBLE_FOR_PLAYER: u32 = 0x001e_cba0;

    /// Backed audio/FX HS globals.
    pub const GLOBAL_ENABLE_SOUND_TRANSMISSION: u32 = 0x02c3_4668;
    pub const GLOBAL_SOUND_NEW_OBSTRUCTION_COLLISION: u32 = 0x02c3_4669;
    pub const GLOBAL_SOUND_EXPENSIVE_OBSTRUCTION: u32 = 0x02c3_466a;
    pub const GLOBAL_SOUND_MULTITHREADED: u32 = 0x02c3_466b;
    pub const GLOBAL_EFFECTS_CORPSE_NONVIOLENT: u32 = 0x02c2_f0e4;
}

/// UE5 host executable RVAs (`HaloCampaignEvolved.exe`, base `0x1_4000_0000`).
pub mod exe {
    /// `IBlamEngineHost::Host[20]` (`BlamAudio`): `[launcher + 0x70] + 0x20`.
    pub const HOST_GET_AUDIO: u32 = 0x07ba_1720;
    /// `IBlamEngineHost::Host[23]` (`BlamEffect` / Incidents): `[launcher + 0x60]`.
    pub const HOST_GET_EFFECTS: u32 = 0x07ba_1750;
    /// `IBlamEngineHost::Host[35]` (`SoundEnvironment`): `[launcher + 0x100]`.
    pub const HOST_GET_SOUND_ENV: u32 = 0x07ba_17e0;

    /// `UHaloAudioPlayerRoleProviderComponent::GetFirstPersonUserIds` & helpers (`docs/re/client_sound_roles.md`).
    pub const AUDIO_ROLE_GET_FP_USER_IDS: u32 = 0x0753_5d30;
    pub const AUDIO_ROLE_HELPER_A: u32 = 0x0753_3650;
    pub const AUDIO_ROLE_HELPER_B: u32 = 0x0753_3770;
    /// `ABlamPawn` actor owner resolution & joiner audio bind.
    pub const BLAM_PAWN_OWNER_A: u32 = 0x07b1_6b40;
    pub const BLAM_PAWN_OWNER_B: u32 = 0x07b1_8410;
    pub const BLAM_PAWN_OWNER_C: u32 = 0x07b1_8450;
    pub const JOINER_AUDIO_BIND_A: u32 = 0x07b2_0690;
    pub const JOINER_AUDIO_BIND_B: u32 = 0x0754_4b80;
    pub const JOINER_AUDIO_DTOR: u32 = 0x0751_3a90;
}
