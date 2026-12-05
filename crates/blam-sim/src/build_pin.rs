//! Binary build pins for `HaloSimulation_tag_release.dll` and the matching UE5
//! host `HaloCampaignEvolved.exe`.
//!
//! Every simulation DLL RVA in [`crate::sandbox::rvas`],
//! [`crate::multiplayer::rvas`], [`crate::replication::rvas`],
//! [`crate::bridge::rvas::dll`], [`crate::runtime::rvas`],
//! [`crate::megalo::rvas`], [`crate::world::rvas`], [`crate::survival::rvas`],
//! [`crate::theater::rvas::dll`], [`crate::camera::rvas::dll`],
//! [`crate::haloscript::rvas`], [`crate::combat::rvas`], [`crate::physics::rvas`],
//! [`crate::audio_fx::rvas::dll`], [`crate::chud::rvas::dll`],
//! [`crate::animation::rvas`], and [`crate::ai::rvas`] is relative to
//! [`CU4`] (`0x1_8000_0000`). Every host executable RVA in
//! [`crate::bridge::rvas::exe`], [`crate::theater::rvas::exe`],
//! [`crate::camera::rvas::exe`], [`crate::audio_fx::rvas::exe`], and
//! [`crate::chud::rvas::exe`] is relative to [`CU4_HOST_EXE`] (`0x1_4000_0000`).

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

/// Halo: Campaign Evolved CU4 simulation DLL (`config/hce-build.lock.json`).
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

/// Matching UE5 host executable for Halo: Campaign Evolved CU4
/// (`config/hce-build.lock.json`, UE 5.5.4).
pub const CU4_HOST_EXE: BuildPin = BuildPin {
    label: "CU4",
    rel_path: "Meteorite/Binaries/Win64/HaloCampaignEvolved.exe",
    size_bytes: 230_866_704,
    sha256_hex: "EB1DACA659207F2B5C8A6FD922917195AE9C8AE19E771E396E08906282A4B152",
    md5_hex: "",
    pe_timestamp_steam: 0,
    pe_timestamp_gamepass: 0,
    image_base: 0x1_4000_0000,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cu4_va_math() {
        assert_eq!(CU4.va(0x4074c0), 0x1_8040_74c0);
        assert_eq!(CU4.size_bytes, 14_668_560);
        assert_eq!(CU4_HOST_EXE.va(0x0c16_57b0), 0x1_4c16_57b0);
        assert_eq!(CU4_HOST_EXE.size_bytes, 230_866_704);
    }
}
