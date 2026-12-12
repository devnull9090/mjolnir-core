//! `cached object render states` (`TLS+0x218`, `0x1e8` × 1,024, `0x455e24`)
//! and the `0x20`-byte `jmad` animation codec block header (`docs/jmad_format.md`).

/// TLS offset of `cached object render states` (`0x455e24`).
pub const CACHED_RENDER_STATE_TLS_OFFSET: usize = 0x218;

/// Exact byte stride of one cached object render state (`0x455ed0`).
pub const CACHED_RENDER_STATE_ENTRY_SIZE: usize = 0x1e8;

/// Maximum cached object render states (`0x455ec9`: `0x400` = 1,024).
pub const CACHED_RENDER_STATE_MAX_COUNT: usize = 1024;

/// Exact byte size of a `jmad` codec block header (`0x3d74ec`, `0x3dca5c`).
pub const ANIMATION_CODEC_HEADER_SIZE: usize = 0x20;

/// Exact `0x20`-byte header opening every `jmad` codec block (`docs/jmad_format.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct AnimationCodecHeader {
    /// `+0x00`: Codec ID (`0..=9`, [`super::AnimationCodecType`]).
    pub codec: u8,
    /// `+0x01`: Number of rotating nodes.
    pub rotated_node_count: u8,
    /// `+0x02`: Number of translating nodes.
    pub translated_node_count: u8,
    /// `+0x03`: Number of scaling nodes.
    pub scaled_node_count: u8,
    /// `+0x04`: Codec error/playback float 0.
    pub error_value: f32,
    /// `+0x08`: Codec error/playback float 1.
    pub compression_rate: f32,
    /// `+0x0c`: Byte offset from block start to translation track data.
    pub translation_data_offset: u32,
    /// `+0x10`: Byte offset from block start to scale track data.
    pub scale_data_offset: u32,
    /// `+0x14`: Byte stride per node of rotation data (read by `0x3dca5c`).
    pub rotation_stride_bytes: u32,
    /// `+0x18`: Byte stride per node of translation data.
    pub translation_stride_bytes: u32,
    /// `+0x1c`: Byte stride per node of scale data.
    pub scale_stride_bytes: u32,
}

/// Summary of `cached object render states` TLS allocation (`0x455e24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedRenderStateConfig {
    pub tls_offset: usize,
    pub entry_size: usize,
    pub max_count: usize,
}

impl Default for CachedRenderStateConfig {
    fn default() -> Self {
        Self {
            tls_offset: CACHED_RENDER_STATE_TLS_OFFSET,
            entry_size: CACHED_RENDER_STATE_ENTRY_SIZE,
            max_count: CACHED_RENDER_STATE_MAX_COUNT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn animation_codec_header_exact_0x20_layout() {
        assert_eq!(size_of::<AnimationCodecHeader>(), ANIMATION_CODEC_HEADER_SIZE);
        assert_eq!(offset_of!(AnimationCodecHeader, codec), 0x00);
        assert_eq!(offset_of!(AnimationCodecHeader, rotated_node_count), 0x01);
        assert_eq!(offset_of!(AnimationCodecHeader, translation_data_offset), 0x0c);
        assert_eq!(offset_of!(AnimationCodecHeader, scale_data_offset), 0x10);
        assert_eq!(offset_of!(AnimationCodecHeader, rotation_stride_bytes), 0x14);
        assert_eq!(offset_of!(AnimationCodecHeader, scale_stride_bytes), 0x1c);

        let cfg = CachedRenderStateConfig::default();
        assert_eq!(cfg.entry_size * cfg.max_count, 0x7a000);
    }
}
