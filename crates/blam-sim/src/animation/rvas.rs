//! Verified CU4 RVAs for animation codecs (`0xc79890`), pose evaluation,
//! quantized/curve decoders, and `cached object render states` (`TLS+0x218`)
//! in `HaloSimulation_tag_release.dll` (image base `0x1_8000_0000`).

/// Animation codec dispatch table (`g_animation_codecs[10]`, stride `0x58`).
pub const ANIMATION_CODEC_TABLE: u32 = 0x00c7_9890;

/// Pose evaluator calling codec slots `+0x38` (base) and `+0x40` (overlay).
pub const ANIMATION_POSE_EVALUATE: u32 = 0x003b_8120;

/// Codec `1` (`_uncompressed_static_data_codec`) rotation getter.
pub const CODEC1_GET_ROTATION: u32 = 0x003d_74d0;
/// Codec `3` (`_8byte_quantized_rotation_only_codec`) rotation getter.
pub const CODEC3_GET_ROTATION: u32 = 0x003d_ca50;
/// Codec `9` (`_curve_codec`) compressor/decoder (`4,822` B) and rotation getter.
pub const CODEC9_CURVE_COMPRESS: u32 = 0x003b_3040;
pub const CODEC9_GET_ROTATION: u32 = 0x003b_43b0;
/// Codec compressor dispatcher calling codec slot `+0x48`.
pub const ANIMATION_CODEC_COMPRESS_DISPATCH: u32 = 0x003d_75d0;

/// Exact float constants `1.0f / 32767.0f` (`0x38000100`) and `(1.0f / 32767.0f)^2` (`0x30800200`).
pub const CONST_INV_32767: u32 = 0x008f_2580;
pub const CONST_INV_32767_SQ: u32 = 0x008f_24e8;

/// Tag enum string tables (`animation_type`, `frame_info_type`, `ik_chain_event_usage`).
pub const ENUM_ANIMATION_TYPE: u32 = 0x00a0_ddd0;
pub const ENUM_FRAME_INFO_TYPE: u32 = 0x00a0_df18;
pub const ENUM_IK_CHAIN_EVENT_USAGE: u32 = 0x00a0_c0e8;

/// Cache-file resource backend initializer (`"resource codecs"`).
pub const RESOURCE_BACKEND_INIT: u32 = 0x0043_1820;

/// `cached object render states` (`TLS+0x218`, `0x1e8` × 1,024) constructor.
pub const CACHED_RENDER_STATES_INIT: u32 = 0x0045_5e24;
