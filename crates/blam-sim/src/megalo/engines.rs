//! Complete CU4 four-engine table (`Sandbox`, `Megalo`, `Campaign`, `Survival`)
//! and full 114-slot vtable comparison matrix.

use super::rvas::engines as rva;

/// Total vtable slots in the two multiplayer engines (`Sandbox` and `Megalo`).
pub const ENGINE_VTABLE_SLOT_COUNT: usize = 114;

/// Metadata for one of the four shipped game engines in `g_game_engines` (`0xbd5210`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameEngineSpec {
    pub index: u8,
    pub name: &'static str,
    pub singleton_rva: u32,
    pub vtable_rva: u32,
    pub slot_count: usize,
    pub variant_size: usize,
}

/// All four game engines present in CU4 `HaloSimulation_tag_release.dll`.
pub const GAME_ENGINE_SPECS: [GameEngineSpec; 4] = [
    GameEngineSpec {
        index: 1,
        name: "sandbox",
        singleton_rva: rva::SANDBOX_ENGINE_SINGLETON,
        vtable_rva: rva::SANDBOX_ENGINE_VTABLE,
        slot_count: 114,
        variant_size: rva::SANDBOX_VARIANT_SIZE,
    },
    GameEngineSpec {
        index: 2,
        name: "megalo",
        singleton_rva: rva::MEGALO_ENGINE_SINGLETON,
        vtable_rva: rva::MEGALO_ENGINE_VTABLE,
        slot_count: 114,
        variant_size: rva::MEGALO_VARIANT_SIZE,
    },
    GameEngineSpec {
        index: 3,
        name: "campaign",
        singleton_rva: rva::CAMPAIGN_ENGINE_SINGLETON,
        vtable_rva: rva::CAMPAIGN_ENGINE_VTABLE,
        slot_count: 112,
        variant_size: rva::CAMPAIGN_VARIANT_SIZE,
    },
    GameEngineSpec {
        index: 4,
        name: "survival",
        singleton_rva: rva::SURVIVAL_ENGINE_SINGLETON,
        vtable_rva: rva::SURVIVAL_ENGINE_VTABLE,
        slot_count: 112,
        variant_size: rva::SURVIVAL_VARIANT_SIZE,
    },
];

/// Cross-engine relationship for a single vtable slot across all four engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineSlotRelation {
    /// Identical handler across Sandbox, Megalo, Campaign, and Survival (43 slots).
    AllEqual,
    /// Sandbox and Megalo share one multiplayer handler; Campaign/Survival differ (39 slots).
    MpShared,
    /// Sandbox overrides Megalo while Campaign and Survival share one handler (16 slots).
    SandboxOverride,
    /// Distinct per-engine specialization across the hierarchy (16 slots).
    Distinct,
}

/// One row of the 114-slot cross-engine vtable comparison matrix.
/// `campaign` and `survival` are `0` for MP-only slots `112` and `113`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineVtableSlot {
    pub slot: usize,
    pub sandbox: u32,
    pub megalo: u32,
    pub campaign: u32,
    pub survival: u32,
}

impl EngineVtableSlot {
    pub const fn vtable_offset(&self) -> usize {
        self.slot * 8
    }

    pub const fn relation(&self) -> EngineSlotRelation {
        if self.sandbox == self.megalo
            && self.megalo == self.campaign
            && self.campaign == self.survival
        {
            EngineSlotRelation::AllEqual
        } else if self.sandbox == self.megalo {
            EngineSlotRelation::MpShared
        } else if self.campaign == self.survival && self.slot < 112 {
            EngineSlotRelation::SandboxOverride
        } else {
            EngineSlotRelation::Distinct
        }
    }
}

/// Complete 114-slot CU4 vtable matrix across Sandbox (`0x85d740`), Megalo
/// (`0x85dae8`), Campaign (`0x855b48`), and Survival (`0x845388`).
pub const ENGINE_VTABLE_MATRIX: [EngineVtableSlot; ENGINE_VTABLE_SLOT_COUNT] = [
    EngineVtableSlot { slot: 0, sandbox: 0x006970, megalo: 0x047d60, campaign: 0x0a91c0, survival: 0x034870 },
    EngineVtableSlot { slot: 1, sandbox: 0x2ae2a0, megalo: 0x2ae2a0, campaign: 0x2ae2a0, survival: 0x2ae2a0 },
    EngineVtableSlot { slot: 2, sandbox: 0x3ef690, megalo: 0x3ef690, campaign: 0x3ef690, survival: 0x3ef690 },
    EngineVtableSlot { slot: 3, sandbox: 0x3ef8f0, megalo: 0x3ef8f0, campaign: 0x3ef8f0, survival: 0x3ef8f0 },
    EngineVtableSlot { slot: 4, sandbox: 0x3044e0, megalo: 0x400660, campaign: 0x006130, survival: 0x29f7c0 },
    EngineVtableSlot { slot: 5, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 6, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 7, sandbox: 0x067550, megalo: 0x3ef910, campaign: 0x3ef910, survival: 0x3ef910 },
    EngineVtableSlot { slot: 8, sandbox: 0x300ce0, megalo: 0x3fd550, campaign: 0x2c2330, survival: 0x29ea50 },
    EngineVtableSlot { slot: 9, sandbox: 0x300cb0, megalo: 0x3fd710, campaign: 0x2c23f0, survival: 0x29ead0 },
    EngineVtableSlot { slot: 10, sandbox: 0x300f60, megalo: 0x3fd740, campaign: 0x006130, survival: 0x29eae0 },
    EngineVtableSlot { slot: 11, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 12, sandbox: 0x067550, megalo: 0x067550, campaign: 0x3efa20, survival: 0x3efa20 },
    EngineVtableSlot { slot: 13, sandbox: 0x3fd980, megalo: 0x3fd980, campaign: 0x3efae0, survival: 0x3efae0 },
    EngineVtableSlot { slot: 14, sandbox: 0x3fee00, megalo: 0x3fee00, campaign: 0x006130, survival: 0x29ed10 },
    EngineVtableSlot { slot: 15, sandbox: 0x006130, megalo: 0x3f0260, campaign: 0x3f0260, survival: 0x3f0260 },
    EngineVtableSlot { slot: 16, sandbox: 0x301230, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 17, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x29ed60 },
    EngineVtableSlot { slot: 18, sandbox: 0x3fecb0, megalo: 0x3fecb0, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 19, sandbox: 0x303010, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 20, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 21, sandbox: 0x301130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 22, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 23, sandbox: 0x301110, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 24, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 25, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 26, sandbox: 0x3ff760, megalo: 0x3ff760, campaign: 0x3f0270, survival: 0x3f0270 },
    EngineVtableSlot { slot: 27, sandbox: 0x400330, megalo: 0x400330, campaign: 0x3f0430, survival: 0x3f0430 },
    EngineVtableSlot { slot: 28, sandbox: 0x3ffeb0, megalo: 0x3ffeb0, campaign: 0x3f0830, survival: 0x3f0830 },
    EngineVtableSlot { slot: 29, sandbox: 0x303060, megalo: 0x3fdad0, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 30, sandbox: 0x302260, megalo: 0x3f09b0, campaign: 0x006130, survival: 0x29ed90 },
    EngineVtableSlot { slot: 31, sandbox: 0x3f0ca0, megalo: 0x3f0ca0, campaign: 0x2c24a0, survival: 0x3f0ca0 },
    EngineVtableSlot { slot: 32, sandbox: 0x303f10, megalo: 0x3ff1b0, campaign: 0x006130, survival: 0x29edf0 },
    EngineVtableSlot { slot: 33, sandbox: 0x006130, megalo: 0x006130, campaign: 0x2c2ab0, survival: 0x29f3e0 },
    EngineVtableSlot { slot: 34, sandbox: 0x3f0f80, megalo: 0x3f0f80, campaign: 0x3f0f80, survival: 0x3f0f80 },
    EngineVtableSlot { slot: 35, sandbox: 0x401b90, megalo: 0x401b90, campaign: 0x01e700, survival: 0x067550 },
    EngineVtableSlot { slot: 36, sandbox: 0x3f0f90, megalo: 0x3f0f90, campaign: 0x3f0f90, survival: 0x3f0f90 },
    EngineVtableSlot { slot: 37, sandbox: 0x3f0fa0, megalo: 0x3f0fa0, campaign: 0x3f0fa0, survival: 0x3f0fa0 },
    EngineVtableSlot { slot: 38, sandbox: 0x3f0fb0, megalo: 0x3f0fb0, campaign: 0x3f0fb0, survival: 0x3f0fb0 },
    EngineVtableSlot { slot: 39, sandbox: 0x304470, megalo: 0x401c00, campaign: 0x3f1210, survival: 0x3f1210 },
    EngineVtableSlot { slot: 40, sandbox: 0x401d70, megalo: 0x401d70, campaign: 0x2c2b70, survival: 0x01e700 },
    EngineVtableSlot { slot: 41, sandbox: 0x401cd0, megalo: 0x401cd0, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 42, sandbox: 0x2fe470, megalo: 0x4011d0, campaign: 0x2c2400, survival: 0x01e700 },
    EngineVtableSlot { slot: 43, sandbox: 0x2fe5f0, megalo: 0x401300, campaign: 0x2c2420, survival: 0x01e700 },
    EngineVtableSlot { slot: 44, sandbox: 0x067550, megalo: 0x067550, campaign: 0x2c2430, survival: 0x067550 },
    EngineVtableSlot { slot: 45, sandbox: 0x3f1040, megalo: 0x3f1040, campaign: 0x3f1040, survival: 0x3f1040 },
    EngineVtableSlot { slot: 46, sandbox: 0x3f1110, megalo: 0x3f1110, campaign: 0x3f1110, survival: 0x3f1110 },
    EngineVtableSlot { slot: 47, sandbox: 0x009c40, megalo: 0x009c40, campaign: 0x009c40, survival: 0x009c40 },
    EngineVtableSlot { slot: 48, sandbox: 0x3f11e0, megalo: 0x3f11e0, campaign: 0x3f11e0, survival: 0x3f11e0 },
    EngineVtableSlot { slot: 49, sandbox: 0x401420, megalo: 0x401420, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 50, sandbox: 0x300a90, megalo: 0x401470, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 51, sandbox: 0x401930, megalo: 0x401930, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 52, sandbox: 0x401a30, megalo: 0x401a30, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 53, sandbox: 0x3fee90, megalo: 0x3fee90, campaign: 0x3f0fe0, survival: 0x29fbd0 },
    EngineVtableSlot { slot: 54, sandbox: 0x3fef50, megalo: 0x3fef50, campaign: 0x3f11f0, survival: 0x3f11f0 },
    EngineVtableSlot { slot: 55, sandbox: 0x3ff050, megalo: 0x3ff050, campaign: 0x3f1200, survival: 0x3f1200 },
    EngineVtableSlot { slot: 56, sandbox: 0x303760, megalo: 0x3f1650, campaign: 0x3f1650, survival: 0x3f1650 },
    EngineVtableSlot { slot: 57, sandbox: 0x067550, megalo: 0x067550, campaign: 0x067550, survival: 0x067550 },
    EngineVtableSlot { slot: 58, sandbox: 0x3fe900, megalo: 0x3fe900, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 59, sandbox: 0x3febf0, megalo: 0x3febf0, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 60, sandbox: 0x009c40, megalo: 0x009c40, campaign: 0x009c40, survival: 0x009c40 },
    EngineVtableSlot { slot: 61, sandbox: 0x3fe940, megalo: 0x3fe940, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 62, sandbox: 0x3046e0, megalo: 0x3fea10, campaign: 0x3f1290, survival: 0x29f990 },
    EngineVtableSlot { slot: 63, sandbox: 0x3fe9a0, megalo: 0x3fe9a0, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 64, sandbox: 0x304930, megalo: 0x3fe6a0, campaign: 0x3f14d0, survival: 0x3f14d0 },
    EngineVtableSlot { slot: 65, sandbox: 0x067550, megalo: 0x067550, campaign: 0x067550, survival: 0x067550 },
    EngineVtableSlot { slot: 66, sandbox: 0x304670, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 67, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 68, sandbox: 0x3f1630, megalo: 0x3f1630, campaign: 0x3f1630, survival: 0x3f1630 },
    EngineVtableSlot { slot: 69, sandbox: 0x3f1640, megalo: 0x3f1640, campaign: 0x3f1640, survival: 0x3f1640 },
    EngineVtableSlot { slot: 70, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 71, sandbox: 0x067550, megalo: 0x067550, campaign: 0x2c2c30, survival: 0x29f6b0 },
    EngineVtableSlot { slot: 72, sandbox: 0x2feeb0, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 73, sandbox: 0x300b80, megalo: 0x01e700, campaign: 0x01e700, survival: 0x29f750 },
    EngineVtableSlot { slot: 74, sandbox: 0x300c70, megalo: 0x067550, campaign: 0x067550, survival: 0x067550 },
    EngineVtableSlot { slot: 75, sandbox: 0x303750, megalo: 0x303750, campaign: 0x303750, survival: 0x29f740 },
    EngineVtableSlot { slot: 76, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 77, sandbox: 0x006960, megalo: 0x006970, campaign: 0x0a91c0, survival: 0x047d60 },
    EngineVtableSlot { slot: 78, sandbox: 0x4031c0, megalo: 0x4031c0, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 79, sandbox: 0x304190, megalo: 0x403260, campaign: 0x3f2f80, survival: 0x3f2f80 },
    EngineVtableSlot { slot: 80, sandbox: 0x402a80, megalo: 0x402a80, campaign: 0x3f2fe0, survival: 0x3f2fe0 },
    EngineVtableSlot { slot: 81, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 82, sandbox: 0x404370, megalo: 0x404370, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 83, sandbox: 0x3f3070, megalo: 0x3f3070, campaign: 0x3f3070, survival: 0x3f3070 },
    EngineVtableSlot { slot: 84, sandbox: 0x3f3120, megalo: 0x3f3120, campaign: 0x3f3120, survival: 0x3f3120 },
    EngineVtableSlot { slot: 85, sandbox: 0x3f3b40, megalo: 0x3f3b40, campaign: 0x3f3b40, survival: 0x3f3b40 },
    EngineVtableSlot { slot: 86, sandbox: 0x303770, megalo: 0x401e20, campaign: 0x2c2c90, survival: 0x29fc30 },
    EngineVtableSlot { slot: 87, sandbox: 0x303920, megalo: 0x401ee0, campaign: 0x2c2ce0, survival: 0x29fc70 },
    EngineVtableSlot { slot: 88, sandbox: 0x303bd0, megalo: 0x4022b0, campaign: 0x2c2d90, survival: 0x29fee0 },
    EngineVtableSlot { slot: 89, sandbox: 0x4024f0, megalo: 0x4024f0, campaign: 0x3f1ca0, survival: 0x3f1ca0 },
    EngineVtableSlot { slot: 90, sandbox: 0x402650, megalo: 0x402650, campaign: 0x3f1e90, survival: 0x3f1e90 },
    EngineVtableSlot { slot: 91, sandbox: 0x402860, megalo: 0x402860, campaign: 0x3f27a0, survival: 0x3f27a0 },
    EngineVtableSlot { slot: 92, sandbox: 0x006960, megalo: 0x006960, campaign: 0x006960, survival: 0x006960 },
    EngineVtableSlot { slot: 93, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 94, sandbox: 0x3f1660, megalo: 0x3f1660, campaign: 0x3f1660, survival: 0x3f1660 },
    EngineVtableSlot { slot: 95, sandbox: 0x067550, megalo: 0x067550, campaign: 0x067550, survival: 0x067550 },
    EngineVtableSlot { slot: 96, sandbox: 0x009c40, megalo: 0x009c40, campaign: 0x009c40, survival: 0x009c40 },
    EngineVtableSlot { slot: 97, sandbox: 0x3f17a0, megalo: 0x3f17a0, campaign: 0x3f17a0, survival: 0x3f17a0 },
    EngineVtableSlot { slot: 98, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 99, sandbox: 0x047d60, megalo: 0x047d60, campaign: 0x047d60, survival: 0x047d60 },
    EngineVtableSlot { slot: 100, sandbox: 0x067550, megalo: 0x067550, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 101, sandbox: 0x01e700, megalo: 0x01e700, campaign: 0x067550, survival: 0x067550 },
    EngineVtableSlot { slot: 102, sandbox: 0x067550, megalo: 0x067550, campaign: 0x01e700, survival: 0x067550 },
    EngineVtableSlot { slot: 103, sandbox: 0x01e700, megalo: 0x067550, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 104, sandbox: 0x067550, megalo: 0x067550, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 105, sandbox: 0x067550, megalo: 0x067550, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 106, sandbox: 0x067550, megalo: 0x067550, campaign: 0x01e700, survival: 0x01e700 },
    EngineVtableSlot { slot: 107, sandbox: 0x3f4100, megalo: 0x3f4100, campaign: 0x3f4100, survival: 0x3f4100 },
    EngineVtableSlot { slot: 108, sandbox: 0x006130, megalo: 0x006130, campaign: 0x006130, survival: 0x006130 },
    EngineVtableSlot { slot: 109, sandbox: 0x3f1870, megalo: 0x3f1870, campaign: 0x3f1870, survival: 0x3f1870 },
    EngineVtableSlot { slot: 110, sandbox: 0x3f1940, megalo: 0x3f1940, campaign: 0x3f1940, survival: 0x3f1940 },
    EngineVtableSlot { slot: 111, sandbox: 0x3f41a0, megalo: 0x3f41a0, campaign: 0x3f41a0, survival: 0x3f41a0 },
    EngineVtableSlot { slot: 112, sandbox: 0x400c50, megalo: 0x400c50, campaign: 0x000000, survival: 0x000000 },
    EngineVtableSlot { slot: 113, sandbox: 0x3036f0, megalo: 0x3fe520, campaign: 0x000000, survival: 0x000000 },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_engine_vtable_matrix_counts_match_cu4() {
        assert_eq!(ENGINE_VTABLE_MATRIX.len(), 114);
        let (mut eq, mut mp, mut sb, mut dist) = (0usize, 0usize, 0usize, 0usize);
        for (i, row) in ENGINE_VTABLE_MATRIX.iter().enumerate() {
            assert_eq!(row.slot, i);
            assert_eq!(row.vtable_offset(), i * 8);
            match row.relation() {
                EngineSlotRelation::AllEqual => eq += 1,
                EngineSlotRelation::MpShared => mp += 1,
                EngineSlotRelation::SandboxOverride => sb += 1,
                EngineSlotRelation::Distinct => dist += 1,
            }
        }
        assert_eq!(eq, 43);
        assert_eq!(mp, 39);
        assert_eq!(sb, 16);
        assert_eq!(dist, 16);
        assert_eq!(sb + dist, 32); // Exact match with docs/engine_forge.md
        assert_eq!(ENGINE_VTABLE_MATRIX[99].sandbox, rva::SHARED_GET_SIM_PROTOCOL_DISTRIBUTED);
        assert_eq!(ENGINE_VTABLE_MATRIX[99].relation(), EngineSlotRelation::AllEqual);
    }
}
