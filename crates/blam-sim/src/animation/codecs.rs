//! All 10 compiled animation compression codecs (`dll+0xc79890`, stride `0x58`),
//! bit-exact quantized quaternion decompression (`0x3d74d0`, `0x3dca50`), and
//! tag schema enumerations (`animation_type`, `frame_info_type`, `ik_chain_event_usage`).

/// Number of compiled animation codecs (`0..=9`) in `dll+0xc79890`.
pub const ANIMATION_CODEC_COUNT: usize = 10;

/// Byte stride of each descriptor in `dll+0xc79890`.
pub const ANIMATION_CODEC_STRIDE: usize = 0x58;

/// Exact CU4 `1.0f / 32767.0f` constant (`0x8f2580`, `0x38000100`).
pub const INV_32767: f32 = f32::from_bits(0x3800_0100);

/// Exact CU4 `(1.0f / 32767.0f)^2` constant (`0x8f24e8`, `0x30800200`).
pub const INV_32767_SQ: f32 = f32::from_bits(0x3080_0200);

/// All 10 compiled animation codecs (`0..=9`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AnimationCodecType {
    NoCompression = 0,
    UncompressedStaticData = 1,
    UncompressedAnimatedData = 2,
    Quantized8ByteRotationOnly = 3,
    ByteKeyframeLightlyQuantized = 4,
    WordKeyframeLightlyQuantized = 5,
    ReverseByteKeyframeLightlyQuantized = 6,
    ReverseWordKeyframeLightlyQuantized = 7,
    BlendScreen = 8,
    Curve = 9,
}

impl AnimationCodecType {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::NoCompression),
            1 => Some(Self::UncompressedStaticData),
            2 => Some(Self::UncompressedAnimatedData),
            3 => Some(Self::Quantized8ByteRotationOnly),
            4 => Some(Self::ByteKeyframeLightlyQuantized),
            5 => Some(Self::WordKeyframeLightlyQuantized),
            6 => Some(Self::ReverseByteKeyframeLightlyQuantized),
            7 => Some(Self::ReverseWordKeyframeLightlyQuantized),
            8 => Some(Self::BlendScreen),
            9 => Some(Self::Curve),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static AnimationCodecSpec {
        &ANIMATION_CODEC_SPECS[self as usize]
    }
}

/// Verified CU4 descriptor for one `0x58`-byte animation codec entry (`dll+0xc79890`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimationCodecSpec {
    pub codec: AnimationCodecType,
    pub struct_rva: u32,
    pub name: &'static str,
    pub get_rotation_rva: Option<u32>,
    pub decompress_base_rva: Option<u32>,
    pub decompress_overlay_rva: Option<u32>,
    pub compress_rva: u32,
}

/// All 10 compiled animation codecs traced from `dll+0xc79890..0xc79c00`.
pub const ANIMATION_CODEC_SPECS: [AnimationCodecSpec; ANIMATION_CODEC_COUNT] = [
    AnimationCodecSpec { codec: AnimationCodecType::NoCompression, struct_rva: 0x00c7_9890, name: "_no_compression_codec", get_rotation_rva: None, decompress_base_rva: None, decompress_overlay_rva: None, compress_rva: 0x0001_e700 },
    AnimationCodecSpec { codec: AnimationCodecType::UncompressedStaticData, struct_rva: 0x00c7_98e8, name: "_uncompressed_static_data_codec", get_rotation_rva: Some(0x003d_74d0), decompress_base_rva: Some(0x003d_86e0), decompress_overlay_rva: Some(0x003d_86e0), compress_rva: 0x0001_e700 },
    AnimationCodecSpec { codec: AnimationCodecType::UncompressedAnimatedData, struct_rva: 0x00c7_9940, name: "_uncompressed_animated_data_codec", get_rotation_rva: Some(0x003d_bbc0), decompress_base_rva: Some(0x003d_88b0), decompress_overlay_rva: Some(0x003d_88b0), compress_rva: 0x0001_e700 },
    AnimationCodecSpec { codec: AnimationCodecType::Quantized8ByteRotationOnly, struct_rva: 0x00c7_9998, name: "_8byte_quantized_rotation_only_codec", get_rotation_rva: Some(0x003d_ca50), decompress_base_rva: Some(0x003d_89d0), decompress_overlay_rva: Some(0x003d_8bd0), compress_rva: 0x003d_bc40 },
    AnimationCodecSpec { codec: AnimationCodecType::ByteKeyframeLightlyQuantized, struct_rva: 0x00c7_99f0, name: "byte_keyframe_lightly_quantized", get_rotation_rva: Some(0x003d_e720), decompress_base_rva: Some(0x003d_9040), decompress_overlay_rva: Some(0x003d_9650), compress_rva: 0x003d_cb10 },
    AnimationCodecSpec { codec: AnimationCodecType::WordKeyframeLightlyQuantized, struct_rva: 0x00c7_9a48, name: "word_keyframe_lightly_quantized", get_rotation_rva: Some(0x003e_07e0), decompress_base_rva: Some(0x003d_9c80), decompress_overlay_rva: Some(0x003d_a290), compress_rva: 0x003d_ebb0 },
    AnimationCodecSpec { codec: AnimationCodecType::ReverseByteKeyframeLightlyQuantized, struct_rva: 0x00c7_9aa0, name: "reverse_byte_keyframe_lightly_quantized", get_rotation_rva: Some(0x003d_e720), decompress_base_rva: Some(0x003d_9040), decompress_overlay_rva: Some(0x003d_9650), compress_rva: 0x003d_d680 },
    AnimationCodecSpec { codec: AnimationCodecType::ReverseWordKeyframeLightlyQuantized, struct_rva: 0x00c7_9af8, name: "reverse_word_keyframe_lightly_quantized", get_rotation_rva: Some(0x003e_07e0), decompress_base_rva: Some(0x003d_9c80), decompress_overlay_rva: Some(0x003d_a290), compress_rva: 0x003d_f730 },
    AnimationCodecSpec { codec: AnimationCodecType::BlendScreen, struct_rva: 0x00c7_9b50, name: "_blend_screen_codec", get_rotation_rva: Some(0x003d_bbc0), decompress_base_rva: Some(0x003d_88b0), decompress_overlay_rva: Some(0x003d_a8c0), compress_rva: 0x003d_afb0 },
    AnimationCodecSpec { codec: AnimationCodecType::Curve, struct_rva: 0x00c7_9ba8, name: "_curve_codec", get_rotation_rva: Some(0x003b_43b0), decompress_base_rva: Some(0x003d_ac40), decompress_overlay_rva: Some(0x003d_ae00), compress_rva: 0x003b_3040 },
];

/// Exact clean-room model of Codec `1` (`0x3d74d0`) and Codec `3` (`0x3dca50`)
/// signed 16-bit quaternion decompression with unit normalization.
///
/// Returns `[0.0, 0.0, 0.0, 1.0]` only if all four inputs are zero (preventing NaN
/// in clean-room callers; note the retail DLL divides directly without a zero check).
pub fn decode_quantized_quaternion_i16(raw: [i16; 4]) -> [f32; 4] {
    let fx = raw[0] as f32;
    let fy = raw[1] as f32;
    let fz = raw[2] as f32;
    let fw = raw[3] as f32;
    let norm_sq = (fx * fx + fy * fy + fz * fz + fw * fw) * INV_32767_SQ;
    if norm_sq <= 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let norm = norm_sq.sqrt();
    [
        (fx * INV_32767) / norm,
        (fy * INV_32767) / norm,
        (fz * INV_32767) / norm,
        (fw * INV_32767) / norm,
    ]
}

/// Quantizes a unit quaternion `[x, y, z, w]` into 4 signed 16-bit components
/// (`round(c * 32767.0)` clamped to `[-32767, 32767]`, matching `docs/jmad_format.md`).
pub fn encode_quantized_quaternion_i16(quat: [f32; 4]) -> [i16; 4] {
    let len = (quat[0] * quat[0] + quat[1] * quat[1] + quat[2] * quat[2] + quat[3] * quat[3]).sqrt();
    let unit = if len > 0.0 {
        [quat[0] / len, quat[1] / len, quat[2] / len, quat[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let q = |v: f32| -> i16 { (v * 32767.0).round().clamp(-32767.0, 32767.0) as i16 };
    [q(unit[0]), q(unit[1]), q(unit[2]), q(unit[3])]
}

/// `animation_type_enum` (`dll+0xa0ddd0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AnimationType {
    None = 0,
    Base = 1,
    Overlay = 2,
    Replacement = 3,
}

/// `frame_info_type_enum` (`dll+0xa0df18`) describing per-frame root motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameInfoType {
    None = 0,
    DxDy = 1,
    DxDyDyaw = 2,
    DxDyDzDyaw = 3,
    DxDyDzDangleAxis = 4,
}

impl FrameInfoType {
    /// Per-frame byte stride of segment 4 root motion (`docs/jmad_format.md`).
    pub const fn bytes_per_frame(self) -> usize {
        match self {
            Self::None => 0,
            Self::DxDy => 8,
            Self::DxDyDyaw => 12,
            Self::DxDyDzDyaw => 16,
            Self::DxDyDzDangleAxis => 24,
        }
    }
}

/// `animation_ik_chain_event_usage` (`dll+0xa0c0e8`, 7 values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IkChainEventUsage {
    None = 0,
    World = 1,
    SelfUnit = 2,
    Parent = 3,
    PrimaryWeapon = 4,
    SecondaryWeapon = 5,
    Assassination = 6,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_table_has_10_evenly_spaced_entries() {
        assert_eq!(ANIMATION_CODEC_SPECS.len(), 10);
        for (i, spec) in ANIMATION_CODEC_SPECS.iter().enumerate() {
            assert_eq!(spec.codec as usize, i);
            assert_eq!(AnimationCodecType::from_u8(i as u8), Some(spec.codec));
            assert_eq!(
                spec.struct_rva,
                0x00c7_9890 + (i * ANIMATION_CODEC_STRIDE) as u32
            );
        }
        assert_eq!(AnimationCodecType::from_u8(10), None);
    }

    #[test]
    fn quantized_quaternion_roundtrip_and_unit_norm() {
        let id = decode_quantized_quaternion_i16([0, 0, 0, 32767]);
        assert!((id[3] - 1.0).abs() < 1e-6);

        let angle = std::f32::consts::FRAC_PI_3;
        let orig = [0.0, 0.0, (angle / 2.0).sin(), (angle / 2.0).cos()];
        let enc = encode_quantized_quaternion_i16(orig);
        let dec = decode_quantized_quaternion_i16(enc);
        let norm = (dec[0] * dec[0] + dec[1] * dec[1] + dec[2] * dec[2] + dec[3] * dec[3]).sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
        for i in 0..4 {
            assert!((dec[i] - orig[i]).abs() < 1e-4);
        }

        assert_eq!(FrameInfoType::DxDyDzDangleAxis.bytes_per_frame(), 24);
        assert_eq!(IkChainEventUsage::Assassination as u8, 6);
        assert_eq!(AnimationType::Overlay as u8, 2);
    }
}
