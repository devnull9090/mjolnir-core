//! Clean-room Rust model of Halo: Campaign Evolved's animation graph (`jmad`),
//! all 10 compiled compression codecs (`0xc79890`, stride `0x58`), bit-exact
//! quantized quaternion decompression (`0x3d74d0`, `0x3dca50`), IK / root
//! movement enums, and `cached object render states` (`TLS+0x218`).
//!
//! Every constant, RVA, and algorithm matches `docs/engine_animation.md` (CU4).

pub mod codecs;
pub mod render_state;
pub mod rvas;

pub use codecs::{
    decode_quantized_quaternion_i16, encode_quantized_quaternion_i16, AnimationCodecSpec,
    AnimationCodecType, AnimationType, FrameInfoType, IkChainEventUsage, ANIMATION_CODEC_COUNT,
    ANIMATION_CODEC_SPECS, ANIMATION_CODEC_STRIDE, INV_32767, INV_32767_SQ,
};
pub use render_state::{
    AnimationCodecHeader, CachedRenderStateConfig, ANIMATION_CODEC_HEADER_SIZE,
    CACHED_RENDER_STATE_ENTRY_SIZE, CACHED_RENDER_STATE_MAX_COUNT, CACHED_RENDER_STATE_TLS_OFFSET,
};
