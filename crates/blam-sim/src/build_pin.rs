//! Binary build pin for `HaloSimulation_tag_release.dll`.
//!
//! Every RVA in [`crate::sandbox::rvas`], [`crate::multiplayer::rvas`], and
//! [`crate::replication::rvas`] is relative to [`CU4::IMAGE_BASE`] on the CU4
//! simulation DLL described below. When a game update ships, update the pin and
//! re-locate functions using the update anchors in `docs/engine_forge.md`,
//! `docs/engine_multiplayer.md`, and `docs/engine_replication.md`.

/// Metadata pinning the exact simulation binary that all RVAs were traced on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildPin {
    pub label: &'static str,
    pub rel_path: &'static str,
    pub size_bytes: u64,
    pub sha256_hex: &'static str,
    pub md5_hex: &'static str,
    pub pe_timestamp_steam: u32,
    pub pe_timestamp_gamepass: u32,
    pub image_base: u64,
}

impl BuildPin {
    /// Converts a relative virtual address (RVA) into a virtual address using
    /// the binary's preferred image base.
    pub const fn va(&self, rva: u32) -> u64 {
        self.image_base + rva as u64
    }
}

/// Halo: Campaign Evolved CU4 (`config/hce-build.lock.json`).
pub const CU4: BuildPin = BuildPin {
    label: "CU4",
    rel_path: "Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll",
    size_bytes: 14_668_560,
    sha256_hex: "C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7",
    md5_hex: "E42F3F342CA816CA3A24AA0DEDA5581E",
    pe_timestamp_steam: 0x6a7a_740a,
    pe_timestamp_gamepass: 0x6a7a_741d,
    image_base: 0x1_8000_0000,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cu4_va_math() {
        assert_eq!(CU4.va(0x4074c0), 0x1_8040_74c0);
        assert_eq!(CU4.size_bytes, 14_668_560);
    }
}
