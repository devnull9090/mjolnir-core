//! Clean-room Rust model of Halo: Campaign Evolved's Wwise audio (`Host[20]`,
//! two-level 17-slot inner interface, net sound events `0x16..=0x18`), sound
//! environments (`Host[35]`), visual effects (`Host[23]`, `effect` TLS arrays),
//! and local controller rumble (`TLS+0x278`, `0x7ac` B).
//!
//! Every constant and RVA matches `docs/engine_audio_effects.md` (CU4).

pub mod audio;
pub mod effects;
pub mod rvas;

pub use audio::{
    should_replicate_sound_impulse, Host35SoundEnvSlot, SoundEventKind, WwiseInnerSlot,
    HOST35_SOUND_ENV_SLOTS, NETWORKED_HOST_PROTOCOL_ID, WWISE_INNER_SLOTS, WWISE_INNER_SLOT_COUNT,
};
pub use effects::{
    EffectArraySpec, Host23EffectSlot, RumbleMotorOutput, RumbleProfileGate, RumbleState,
    EFFECT_ARRAY_SPECS, HOST23_EFFECT_SLOTS, RUMBLE_CONTROLLER_STRIDE, RUMBLE_MAX_CONTROLLERS,
    RUMBLE_TLS_OFFSET, RUMBLE_TOTAL_SIZE,
};
